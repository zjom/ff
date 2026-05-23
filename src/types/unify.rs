use std::collections::BTreeMap;

use ena::unify::InPlaceUnificationTable;

use crate::types::error::TypeError;
use crate::types::type_ast::{Row, RowTail, RowVarId, RowVarValue, TyVarId, TyVarValue, Type};

/// The unification state — owns the union-find tables for both type and row
/// variables. Created once per inference run; passed around mutably to
/// `unify`, `resolve`, and friends.
pub struct Table {
    ty: InPlaceUnificationTable<TyVarId>,
    row: InPlaceUnificationTable<RowVarId>,
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

impl Table {
    pub fn new() -> Self {
        Table {
            ty: InPlaceUnificationTable::new(),
            row: InPlaceUnificationTable::new(),
        }
    }

    pub fn fresh_ty(&mut self) -> TyVarId {
        self.ty.new_key(TyVarValue::Unknown)
    }

    pub fn fresh_row(&mut self) -> RowVarId {
        self.row.new_key(RowVarValue::Unknown)
    }

    pub fn fresh_ty_type(&mut self) -> Type {
        Type::Var(self.fresh_ty())
    }

    pub fn find_ty(&mut self, v: TyVarId) -> TyVarId {
        self.ty.find(v)
    }

    pub fn find_row(&mut self, v: RowVarId) -> RowVarId {
        self.row.find(v)
    }

    pub fn ty_value(&mut self, v: TyVarId) -> TyVarValue {
        self.ty.probe_value(v)
    }

    pub fn row_value(&mut self, v: RowVarId) -> RowVarValue {
        self.row.probe_value(v)
    }

    /// Walk one level: if `t` is a `Var` resolved to a concrete type, return
    /// that. Otherwise return `t` unchanged. Does not recurse into children
    /// — use `zonk` for full resolution.
    pub fn shallow(&mut self, t: &Type) -> Type {
        match t {
            Type::Var(v) => match self.ty.probe_value(*v) {
                TyVarValue::Known(inner) => self.shallow(&inner),
                TyVarValue::Unknown => Type::Var(self.ty.find(*v)),
            },
            _ => t.clone(),
        }
    }

    /// Fully resolve a type — recursively substituting any known variables.
    pub fn zonk(&mut self, t: &Type) -> Type {
        let t = self.shallow(t);
        match t {
            Type::List(inner) => Type::List(Box::new(self.zonk(&inner))),
            Type::Set(inner) => Type::Set(Box::new(self.zonk(&inner))),
            Type::Function(a, b) => {
                Type::Function(Box::new(self.zonk(&a)), Box::new(self.zonk(&b)))
            }
            Type::Object(row) => Type::Object(self.zonk_row(&row)),
            Type::Variant(row) => Type::Variant(self.zonk_row(&row)),
            other => other,
        }
    }

    pub fn zonk_row(&mut self, row: &Row) -> Row {
        let fields = row
            .fields
            .iter()
            .map(|(k, v)| (k.clone(), self.zonk(v)))
            .collect();
        let tail = self.resolve_row_tail(&row.tail);
        // If tail is a known row, merge it in.
        match tail {
            RowTail::Var(v) => match self.row.probe_value(v) {
                RowVarValue::Known(extra) => {
                    let extra = self.zonk_row(&extra);
                    let mut merged: BTreeMap<String, Type> = fields;
                    for (k, t) in extra.fields {
                        merged.entry(k).or_insert(t);
                    }
                    Row {
                        fields: merged,
                        tail: extra.tail,
                    }
                }
                RowVarValue::Unknown => Row {
                    fields,
                    tail: RowTail::Var(self.row.find(v)),
                },
            },
            RowTail::Closed => Row {
                fields,
                tail: RowTail::Closed,
            },
        }
    }

    fn resolve_row_tail(&mut self, tail: &RowTail) -> RowTail {
        match tail {
            RowTail::Closed => RowTail::Closed,
            RowTail::Var(v) => RowTail::Var(self.row.find(*v)),
        }
    }

    /// Unify two types. On success, the union-find tables are updated to
    /// reflect the equality. On failure, returns a `TypeError`.
    pub fn unify(&mut self, a: &Type, b: &Type) -> Result<(), TypeError> {
        let a = self.shallow(a);
        let b = self.shallow(b);
        match (a, b) {
            (Type::Var(x), Type::Var(y)) => {
                self.ty.union(x, y);
                Ok(())
            }
            (Type::Var(v), other) | (other, Type::Var(v)) => {
                if self.occurs_ty(v, &other) {
                    return Err(TypeError::OccursType {
                        var: v.0,
                        ty: other,
                    });
                }
                self.ty.union_value(v, TyVarValue::Known(other));
                Ok(())
            }
            (Type::Number, Type::Number)
            | (Type::String, Type::String)
            | (Type::Char, Type::Char)
            | (Type::Bool, Type::Bool)
            | (Type::Unit, Type::Unit)
            | (Type::Pid, Type::Pid)
            | (Type::Range, Type::Range) => Ok(()),
            (Type::List(x), Type::List(y)) => self.unify(&x, &y),
            (Type::Set(x), Type::Set(y)) => self.unify(&x, &y),
            (Type::Function(a1, a2), Type::Function(b1, b2)) => {
                self.unify(&a1, &b1)?;
                self.unify(&a2, &b2)
            }
            (Type::Object(r1), Type::Object(r2)) => self.unify_rows(&r1, &r2),
            (Type::Variant(r1), Type::Variant(r2)) => self.unify_rows(&r1, &r2),
            (x, y) => Err(TypeError::Mismatch {
                expected: x,
                got: y,
            }),
        }
    }

    /// Standard row unification with "fresh tail" trick.
    ///
    /// Splits the two rows into shared and unique fields. Shared fields
    /// unify pointwise. For unique fields, the other row's tail must be open
    /// (a row var) and is solved to a row containing those fields plus a
    /// fresh tail. Both original tails end up sharing the new tail variable.
    pub fn unify_rows(&mut self, a: &Row, b: &Row) -> Result<(), TypeError> {
        // Resolve tails first so we always work with the freshest view.
        let a = self.shallow_row(a);
        let b = self.shallow_row(b);

        let keys_a: std::collections::BTreeSet<_> = a.fields.keys().cloned().collect();
        let keys_b: std::collections::BTreeSet<_> = b.fields.keys().cloned().collect();
        let common: Vec<_> = keys_a.intersection(&keys_b).cloned().collect();
        let only_a: Vec<_> = keys_a.difference(&keys_b).cloned().collect();
        let only_b: Vec<_> = keys_b.difference(&keys_a).cloned().collect();

        for k in &common {
            let ta = a.fields.get(k).unwrap().clone();
            let tb = b.fields.get(k).unwrap().clone();
            self.unify(&ta, &tb)?;
        }

        // Construct extension rows: fields in `a` that aren't in `b` must be
        // absorbed by `b`'s tail (and vice versa).
        let ext_for_b: BTreeMap<String, Type> = only_a
            .iter()
            .map(|k| (k.clone(), a.fields[k].clone()))
            .collect();
        let ext_for_a: BTreeMap<String, Type> = only_b
            .iter()
            .map(|k| (k.clone(), b.fields[k].clone()))
            .collect();

        match (a.tail, b.tail) {
            (RowTail::Closed, RowTail::Closed) => {
                if ext_for_a.is_empty() && ext_for_b.is_empty() {
                    Ok(())
                } else {
                    let extra: Vec<String> = ext_for_a.keys().chain(ext_for_b.keys()).cloned().collect();
                    Err(TypeError::RowMismatch(format!(
                        "closed rows differ in fields: {}",
                        extra.join(", ")
                    )))
                }
            }
            (RowTail::Var(va), RowTail::Closed) => {
                if !ext_for_b.is_empty() {
                    return Err(TypeError::RowMismatch(format!(
                        "fields {} not present in closed row",
                        ext_for_b
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
                let solved = Row {
                    fields: ext_for_a,
                    tail: RowTail::Closed,
                };
                if self.occurs_row(va, &solved) {
                    return Err(TypeError::OccursRow {
                        var: va.0,
                        row: format!("{:?}", solved.fields.keys().collect::<Vec<_>>()),
                    });
                }
                self.row.union_value(va, RowVarValue::Known(solved));
                Ok(())
            }
            (RowTail::Closed, RowTail::Var(vb)) => {
                if !ext_for_a.is_empty() {
                    return Err(TypeError::RowMismatch(format!(
                        "fields {} not present in closed row",
                        ext_for_a
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
                let solved = Row {
                    fields: ext_for_b,
                    tail: RowTail::Closed,
                };
                if self.occurs_row(vb, &solved) {
                    return Err(TypeError::OccursRow {
                        var: vb.0,
                        row: format!("{:?}", solved.fields.keys().collect::<Vec<_>>()),
                    });
                }
                self.row.union_value(vb, RowVarValue::Known(solved));
                Ok(())
            }
            (RowTail::Var(va), RowTail::Var(vb)) => {
                if ext_for_a.is_empty() && ext_for_b.is_empty() {
                    self.row.union(va, vb);
                    Ok(())
                } else {
                    let fresh = self.fresh_row();
                    let solve_a = Row {
                        fields: ext_for_a,
                        tail: RowTail::Var(fresh),
                    };
                    let solve_b = Row {
                        fields: ext_for_b,
                        tail: RowTail::Var(fresh),
                    };
                    if self.occurs_row(va, &solve_a) {
                        return Err(TypeError::OccursRow {
                            var: va.0,
                            row: "<row>".into(),
                        });
                    }
                    if self.occurs_row(vb, &solve_b) {
                        return Err(TypeError::OccursRow {
                            var: vb.0,
                            row: "<row>".into(),
                        });
                    }
                    self.row.union_value(va, RowVarValue::Known(solve_a));
                    self.row.union_value(vb, RowVarValue::Known(solve_b));
                    Ok(())
                }
            }
        }
    }

    /// Shallow row resolution: if the tail is a known row variable, splice
    /// its fields/tail in. Loops until the tail is either Closed or an
    /// unknown variable.
    pub fn shallow_row(&mut self, row: &Row) -> Row {
        let mut fields = row.fields.clone();
        let mut tail = self.resolve_row_tail(&row.tail);
        loop {
            match tail {
                RowTail::Closed => return Row { fields, tail },
                RowTail::Var(v) => match self.row.probe_value(v) {
                    RowVarValue::Known(extra) => {
                        for (k, t) in extra.fields {
                            // Earlier fields win — fields explicit in the
                            // outer row shadow any from the unified tail.
                            fields.entry(k).or_insert(t);
                        }
                        tail = self.resolve_row_tail(&extra.tail);
                    }
                    RowVarValue::Unknown => return Row { fields, tail },
                },
            }
        }
    }

    fn occurs_ty(&mut self, v: TyVarId, t: &Type) -> bool {
        let t = self.shallow(t);
        match t {
            Type::Var(u) => self.ty.find(u) == self.ty.find(v),
            Type::List(inner) | Type::Set(inner) => self.occurs_ty(v, &inner),
            Type::Function(a, b) => self.occurs_ty(v, &a) || self.occurs_ty(v, &b),
            Type::Object(row) | Type::Variant(row) => self.occurs_ty_row(v, &row),
            _ => false,
        }
    }

    fn occurs_ty_row(&mut self, v: TyVarId, row: &Row) -> bool {
        for t in row.fields.values() {
            if self.occurs_ty(v, t) {
                return true;
            }
        }
        false
    }

    fn occurs_row(&mut self, v: RowVarId, row: &Row) -> bool {
        // Walk through any known tails too.
        let mut cur_tail = self.resolve_row_tail(&row.tail);
        for t in row.fields.values() {
            if self.occurs_row_in_type(v, t) {
                return true;
            }
        }
        loop {
            match cur_tail {
                RowTail::Closed => return false,
                RowTail::Var(u) => {
                    if self.row.find(u) == self.row.find(v) {
                        return true;
                    }
                    match self.row.probe_value(u) {
                        RowVarValue::Known(extra) => {
                            for t in extra.fields.values() {
                                if self.occurs_row_in_type(v, t) {
                                    return true;
                                }
                            }
                            cur_tail = self.resolve_row_tail(&extra.tail);
                        }
                        RowVarValue::Unknown => return false,
                    }
                }
            }
        }
    }

    fn occurs_row_in_type(&mut self, v: RowVarId, t: &Type) -> bool {
        let t = self.shallow(t);
        match t {
            Type::List(inner) | Type::Set(inner) => self.occurs_row_in_type(v, &inner),
            Type::Function(a, b) => {
                self.occurs_row_in_type(v, &a) || self.occurs_row_in_type(v, &b)
            }
            Type::Object(row) | Type::Variant(row) => self.occurs_row(v, &row),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Table {
        Table::new()
    }

    #[test]
    fn primitives_equal() {
        let mut tbl = t();
        assert!(tbl.unify(&Type::Number, &Type::Number).is_ok());
        assert!(tbl.unify(&Type::Bool, &Type::Bool).is_ok());
    }

    #[test]
    fn primitive_mismatch_errors() {
        let mut tbl = t();
        let err = tbl.unify(&Type::Number, &Type::String);
        assert!(err.is_err(), "expected Mismatch error");
    }

    #[test]
    fn var_binds_to_concrete() {
        let mut tbl = t();
        let v = tbl.fresh_ty_type();
        tbl.unify(&v, &Type::Number).unwrap();
        assert_eq!(tbl.zonk(&v), Type::Number);
    }

    #[test]
    fn two_vars_share_concrete() {
        let mut tbl = t();
        let a = tbl.fresh_ty_type();
        let b = tbl.fresh_ty_type();
        tbl.unify(&a, &b).unwrap();
        tbl.unify(&b, &Type::String).unwrap();
        assert_eq!(tbl.zonk(&a), Type::String);
        assert_eq!(tbl.zonk(&b), Type::String);
    }

    #[test]
    fn function_arrows() {
        let mut tbl = t();
        let a = tbl.fresh_ty_type();
        let f1 = Type::Function(Box::new(a.clone()), Box::new(Type::Bool));
        let f2 = Type::Function(Box::new(Type::Number), Box::new(Type::Bool));
        tbl.unify(&f1, &f2).unwrap();
        assert_eq!(tbl.zonk(&a), Type::Number);
    }

    #[test]
    fn list_nesting() {
        let mut tbl = t();
        let a = tbl.fresh_ty_type();
        let l1 = Type::List(Box::new(Type::List(Box::new(a.clone()))));
        let l2 = Type::List(Box::new(Type::List(Box::new(Type::Bool))));
        tbl.unify(&l1, &l2).unwrap();
        assert_eq!(tbl.zonk(&a), Type::Bool);
    }

    #[test]
    fn occurs_check_type() {
        let mut tbl = t();
        let a_id = tbl.fresh_ty();
        let a = Type::Var(a_id);
        // a ~ List a
        let result = tbl.unify(&a, &Type::List(Box::new(a.clone())));
        assert!(result.is_err(), "occurs check should fail");
    }

    #[test]
    fn rows_commutative() {
        let mut tbl = t();
        let mut r1 = Row::empty_closed();
        r1.fields.insert("a".into(), Type::Number);
        r1.fields.insert("b".into(), Type::String);
        let mut r2 = Row::empty_closed();
        r2.fields.insert("b".into(), Type::String);
        r2.fields.insert("a".into(), Type::Number);
        tbl.unify(&Type::Object(r1), &Type::Object(r2)).unwrap();
    }

    #[test]
    fn closed_row_rejects_extra_field() {
        let mut tbl = t();
        let mut r1 = Row::empty_closed();
        r1.fields.insert("a".into(), Type::Number);
        let mut r2 = Row::empty_closed();
        r2.fields.insert("a".into(), Type::Number);
        r2.fields.insert("b".into(), Type::String);
        let result = tbl.unify(&Type::Object(r1), &Type::Object(r2));
        assert!(result.is_err());
    }

    #[test]
    fn open_row_absorbs_extra_field() {
        let mut tbl = t();
        let mut r1 = Row::empty_closed();
        r1.fields.insert("a".into(), Type::Number);
        r1.fields.insert("b".into(), Type::String);
        let rv = tbl.fresh_row();
        let mut r2 = Row::empty_open(rv);
        r2.fields.insert("a".into(), Type::Number);
        tbl.unify(&Type::Object(r1), &Type::Object(r2)).unwrap();
        // r2's row var must have absorbed `b: String`.
        let resolved = tbl.zonk_row(&Row::empty_open(rv));
        assert_eq!(resolved.fields.get("b"), Some(&Type::String));
    }

    #[test]
    fn two_open_rows_share_tail() {
        let mut tbl = t();
        let va = tbl.fresh_row();
        let mut r1 = Row::empty_open(va);
        r1.fields.insert("a".into(), Type::Number);
        let r1_clone = r1.clone();
        let vb = tbl.fresh_row();
        let mut r2 = Row::empty_open(vb);
        r2.fields.insert("b".into(), Type::String);
        let r2_clone = r2.clone();
        tbl.unify(&Type::Object(r1), &Type::Object(r2)).unwrap();
        // After unification, the original rows resolved through their tails
        // must each contain both fields.
        let z1 = tbl.zonk_row(&r1_clone);
        assert_eq!(z1.fields.get("a"), Some(&Type::Number));
        assert_eq!(z1.fields.get("b"), Some(&Type::String));
        let z2 = tbl.zonk_row(&r2_clone);
        assert_eq!(z2.fields.get("a"), Some(&Type::Number));
        assert_eq!(z2.fields.get("b"), Some(&Type::String));
    }

    #[test]
    fn variant_rows_unify() {
        let mut tbl = t();
        let va = tbl.fresh_row();
        let mut r1 = Row::empty_open(va);
        r1.fields.insert("ok".into(), Type::Unit);
        let vb = tbl.fresh_row();
        let mut r2 = Row::empty_open(vb);
        r2.fields.insert("err".into(), Type::Unit);
        tbl.unify(&Type::Variant(r1), &Type::Variant(r2)).unwrap();
    }

    #[test]
    fn row_field_type_mismatch() {
        let mut tbl = t();
        let mut r1 = Row::empty_closed();
        r1.fields.insert("a".into(), Type::Number);
        let mut r2 = Row::empty_closed();
        r2.fields.insert("a".into(), Type::String);
        let result = tbl.unify(&Type::Object(r1), &Type::Object(r2));
        assert!(result.is_err());
    }
}
