use std::collections::HashSet;

use crate::ast::{AccessKey, BinaryOp, Expr, Pattern, PatternItem, Program, Statement, UnaryOp};
use crate::types::error::TypeError;
use crate::types::prelude_types;
use crate::types::type_ast::{
    Row, RowTail, RowVarId, RowVarValue, Scheme, TyVarId, TyVarValue, Type,
};
use crate::types::unify::Table;

/// Type-checker state. Owns the unification table and a stack-based env of
/// `(name, Scheme)` bindings — shadowing is the natural consequence of
/// scanning from the top of the stack downward.
pub struct Inferer {
    pub table: Table,
    env: Vec<(String, Scheme)>,
}

impl Default for Inferer {
    fn default() -> Self {
        Self::new()
    }
}

impl Inferer {
    pub fn new() -> Self {
        let mut inf = Inferer {
            table: Table::new(),
            env: Vec::new(),
        };
        for (name, scheme) in prelude_types::base_schemes() {
            inf.env.push((name, scheme));
        }
        inf
    }

    /// Snapshot of env length, so blocks (and REPL `:t` queries) can pop
    /// back to it.
    pub fn mark(&self) -> usize {
        self.env.len()
    }

    pub fn restore(&mut self, mark: usize) {
        self.env.truncate(mark);
    }

    fn bind(&mut self, name: String, scheme: Scheme) {
        self.env.push((name, scheme));
    }

    fn lookup(&self, name: &str) -> Option<&Scheme> {
        self.env
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, s)| s)
    }

    /// Infer a whole program. Returns the type of the last expression
    /// (or Unit if no expression-yielding statement).
    pub fn infer_program(&mut self, p: &Program) -> Result<Type, TypeError> {
        let mut last = Type::Unit;
        for stmt in &p.statements {
            last = self.infer_stmt(stmt)?;
        }
        Ok(self.table.zonk(&last))
    }

    fn infer_stmt(&mut self, s: &Statement) -> Result<Type, TypeError> {
        match s {
            Statement::Expr(e) => self.infer_expr(e),
            Statement::Assignment(a) => {
                self.infer_assignment(&a.pattern, &a.value)?;
                Ok(Type::Unit)
            }
            Statement::Export(_) => Ok(Type::Unit),
        }
    }

    /// Assignment binds a pattern. For Ident patterns we support full
    /// recursive let with generalization: bind the name to a fresh
    /// monomorphic var *before* inferring the RHS, then unify and
    /// generalize.
    ///
    /// Other pattern kinds (destructuring) are deferred to PR 3.
    fn infer_assignment(&mut self, pat: &Pattern, value: &Expr) -> Result<(), TypeError> {
        match pat {
            Pattern::Ident(name) => {
                // Recursive let: push a mono binding so the RHS can refer
                // to itself, infer, then POP before generalizing so the
                // mono binding doesn't capture the body's type vars as
                // "env free vars" (which would prevent quantification).
                let fresh = self.table.fresh_ty_type();
                self.bind(name.clone(), Scheme::mono(fresh.clone()));
                let rhs = self.infer_expr(value)?;
                self.table.unify(&fresh, &rhs)?;
                self.env.pop();
                let zonked = self.table.zonk(&fresh);
                let scheme = self.generalize(zonked);
                self.bind(name.clone(), scheme);
                Ok(())
            }
            Pattern::Wildcard => {
                self.infer_expr(value)?;
                Ok(())
            }
            // Destructuring assignments: infer the RHS and unify against
            // the pattern's inferred type so destructured names get the
            // right types. Object patterns still use the loose stub
            // (PR 4 wires row inference).
            other => {
                let rhs_ty = self.infer_expr(value)?;
                let pat_ty = self.bind_pattern(other)?;
                self.table.unify(&pat_ty, &rhs_ty)?;
                Ok(())
            }
        }
    }

    /// PR 2 stub: walk a destructuring pattern and bind each Ident inside
    /// to a fresh type var. Not sound, but unblocks existing tests that
    /// use destructuring assignments. PR 3 replaces this with real
    /// pattern-type inference.
    fn bind_destructuring_pattern_loose(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                let v = self.table.fresh_ty_type();
                self.bind(name.clone(), Scheme::mono(v));
            }
            Pattern::List(items) => {
                for it in items {
                    if let crate::ast::PatternItem::Pattern(p) = it {
                        self.bind_destructuring_pattern_loose(p);
                    } else if let crate::ast::PatternItem::Rest(Some(name)) = it {
                        let v = self.table.fresh_ty_type();
                        self.bind(name.clone(), Scheme::mono(v));
                    }
                }
            }
            Pattern::Object(pairs) => {
                for (_, p) in pairs {
                    self.bind_destructuring_pattern_loose(p);
                }
            }
            Pattern::Set(items) => {
                for p in items {
                    self.bind_destructuring_pattern_loose(p);
                }
            }
            Pattern::Cons { head, tail } => {
                self.bind_destructuring_pattern_loose(head);
                self.bind_destructuring_pattern_loose(tail);
            }
            _ => {}
        }
    }

    fn infer_expr(&mut self, e: &Expr) -> Result<Type, TypeError> {
        match e {
            Expr::Unit => Ok(Type::Unit),
            Expr::Number(_) => Ok(Type::Number),
            Expr::String(_) => Ok(Type::String),
            Expr::Char(_) => Ok(Type::Char),
            Expr::Bool(_) => Ok(Type::Bool),
            Expr::Atom(name) => {
                // An atom literal has type `Variant({name: Unit | r})` with
                // an open tail — additional tags can be introduced by union
                // with other atoms in `match` arms.
                let row_var = self.table.fresh_row();
                let mut row = Row::empty_open(row_var);
                row.fields.insert(name.clone(), Type::Unit);
                Ok(Type::Variant(row))
            }
            Expr::Ident(name) => {
                // Permissive in PR 2: identifiers introduced via cross-file
                // imports or by stdlib.ff aren't in the type env yet, so
                // give them a fresh var rather than erroring. PR 5 wires
                // stdlib inference and PR 4 wires the module registry —
                // this clause becomes a real Undefined error then.
                match self.lookup(name) {
                    Some(scheme) => {
                        let scheme = scheme.clone();
                        Ok(self.instantiate(&scheme))
                    }
                    None => Ok(self.table.fresh_ty_type()),
                }
            }
            Expr::List(items) => {
                let elem = self.table.fresh_ty_type();
                for it in items {
                    let ity = self.infer_expr(it)?;
                    self.table.unify(&elem, &ity)?;
                }
                Ok(Type::List(Box::new(elem)))
            }
            Expr::Set(items) => {
                let elem = self.table.fresh_ty_type();
                for it in items {
                    let ity = self.infer_expr(it)?;
                    self.table.unify(&elem, &ity)?;
                }
                Ok(Type::Set(Box::new(elem)))
            }
            Expr::Range { start, end, .. } => {
                let s = self.infer_expr(start)?;
                self.table.unify(&s, &Type::Number)?;
                if let Some(e) = end {
                    let et = self.infer_expr(e)?;
                    self.table.unify(&et, &Type::Number)?;
                }
                Ok(Type::Range)
            }
            Expr::Function { param, body } => {
                let mark = self.mark();
                let param_ty = match param {
                    None => Type::Unit,
                    Some(p) => self.bind_pattern(p)?,
                };
                let body_ty = self.infer_expr(body)?;
                self.restore(mark);
                Ok(Type::Function(Box::new(param_ty), Box::new(body_ty)))
            }
            Expr::Call { callee, args } => {
                let callee_ty = self.infer_expr(callee)?;
                if args.is_empty() {
                    // Zero-arg call `f()`: callee must be `Unit -> r`.
                    let r = self.table.fresh_ty_type();
                    let expected =
                        Type::Function(Box::new(Type::Unit), Box::new(r.clone()));
                    self.table.unify(&callee_ty, &expected)?;
                    return Ok(r);
                }
                // Parser desugars multi-arg calls to chains of unary calls,
                // so `args` is usually a 1-element vec, but iterate anyway.
                let mut acc = callee_ty;
                for arg in args {
                    let a_ty = self.infer_expr(arg)?;
                    let r = self.table.fresh_ty_type();
                    let expected =
                        Type::Function(Box::new(a_ty), Box::new(r.clone()));
                    self.table.unify(&acc, &expected)?;
                    acc = r;
                }
                Ok(acc)
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.infer_expr(cond)?;
                self.table.unify(&c, &Type::Bool)?;
                let t = self.infer_expr(then_branch)?;
                let el = self.infer_expr(else_branch)?;
                self.table.unify(&t, &el)?;
                Ok(t)
            }
            Expr::Unary { op, operand } => {
                let ot = self.infer_expr(operand)?;
                match op {
                    UnaryOp::Neg => {
                        self.table.unify(&ot, &Type::Number)?;
                        Ok(Type::Number)
                    }
                    UnaryOp::Not => {
                        self.table.unify(&ot, &Type::Bool)?;
                        Ok(Type::Bool)
                    }
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let lt = self.infer_expr(lhs)?;
                let rt = self.infer_expr(rhs)?;
                match op {
                    BinaryOp::And | BinaryOp::Or => {
                        self.table.unify(&lt, &Type::Bool)?;
                        self.table.unify(&rt, &Type::Bool)?;
                        Ok(Type::Bool)
                    }
                    BinaryOp::Cons => {
                        // Monomorphic over List in v1.
                        // `head :: tail` where tail: List a, head: a, result: List a.
                        let elem = self.table.fresh_ty_type();
                        self.table.unify(&lt, &elem)?;
                        self.table.unify(&rt, &Type::List(Box::new(elem.clone())))?;
                        Ok(Type::List(Box::new(elem)))
                    }
                }
            }
            Expr::Scope(stmts) => {
                let mark = self.mark();
                let mut last = Type::Unit;
                for s in stmts {
                    last = self.infer_stmt(s)?;
                }
                self.restore(mark);
                Ok(last)
            }
            Expr::Import(target) => {
                // If the target is a string literal naming a known module,
                // return that module's scheme (instantiated). Otherwise,
                // fall back to an open object row — user-defined imports
                // are parsed and run at runtime; statically we know
                // nothing about their shape.
                if let Expr::String(name) = target.as_ref() {
                    if let Some(scheme) = crate::types::modules::lookup(name) {
                        return Ok(self.instantiate(&scheme));
                    }
                }
                let rv = self.table.fresh_row();
                Ok(Type::Object(Row::empty_open(rv)))
            }
            Expr::Match { scrutinee, arms } => {
                let scrutinee_ty = self.infer_expr(scrutinee)?;
                // The result type is unified across all arm bodies.
                let result_ty = self.table.fresh_ty_type();
                for arm in arms {
                    let mark = self.mark();
                    let pat_ty = self.bind_pattern(&arm.pattern)?;
                    self.table.unify(&pat_ty, &scrutinee_ty)?;
                    if let Some(g) = &arm.guard {
                        let g_ty = self.infer_expr(g)?;
                        self.table.unify(&g_ty, &Type::Bool)?;
                    }
                    let body_ty = self.infer_expr(&arm.body)?;
                    self.table.unify(&result_ty, &body_ty)?;
                    self.restore(mark);
                }
                Ok(result_ty)
            }
            Expr::Object(pairs) => {
                // Atom-keyed objects become closed row records. Objects
                // with non-atom keys (numbers, strings, computed) aren't
                // expressible in the row type system; we walk them for
                // type-checking the values and return a fresh var.
                let mut all_atom_keys = true;
                let mut row = Row::empty_closed();
                for (k, v) in pairs {
                    if let Expr::Atom(name) = k {
                        let vty = self.infer_expr(v)?;
                        row.fields.insert(name.clone(), vty);
                    } else {
                        all_atom_keys = false;
                        self.infer_expr(k)?;
                        self.infer_expr(v)?;
                    }
                }
                if all_atom_keys && !pairs.is_empty() {
                    Ok(Type::Object(row))
                } else if pairs.is_empty() {
                    // Empty object literal: open row so it unifies with
                    // anything (matches `{}` as a generic empty).
                    let rv = self.table.fresh_row();
                    Ok(Type::Object(Row::empty_open(rv)))
                } else {
                    Ok(self.table.fresh_ty_type())
                }
            }
            Expr::Access { target, key } => {
                let target_ty = self.infer_expr(target)?;
                match key {
                    AccessKey::Index(_) => {
                        let elem = self.table.fresh_ty_type();
                        let list_ty = Type::List(Box::new(elem.clone()));
                        self.table.unify(&target_ty, &list_ty)?;
                        Ok(elem)
                    }
                    AccessKey::Name(name) => {
                        let field = self.table.fresh_ty_type();
                        let rv = self.table.fresh_row();
                        let mut row = Row::empty_open(rv);
                        row.fields.insert(name.clone(), field.clone());
                        let obj_ty = Type::Object(row);
                        self.table.unify(&target_ty, &obj_ty)?;
                        Ok(field)
                    }
                }
            }
        }
    }

    /// Type a pattern in a binding context (function param, assignment,
    /// match arm). Returns the inferred type of the value being matched;
    /// pattern bindings are pushed onto the env as a side-effect.
    fn bind_pattern(&mut self, p: &Pattern) -> Result<Type, TypeError> {
        match p {
            Pattern::Wildcard => Ok(self.table.fresh_ty_type()),
            Pattern::Unit => Ok(Type::Unit),
            Pattern::Ident(name) => {
                let v = self.table.fresh_ty_type();
                self.bind(name.clone(), Scheme::mono(v.clone()));
                Ok(v)
            }
            Pattern::Number(_) => Ok(Type::Number),
            Pattern::String(_) => Ok(Type::String),
            Pattern::Char(_) => Ok(Type::Char),
            Pattern::Bool(_) => Ok(Type::Bool),
            Pattern::Atom(name) => {
                let rv = self.table.fresh_row();
                let mut row = Row::empty_open(rv);
                row.fields.insert(name.clone(), Type::Unit);
                Ok(Type::Variant(row))
            }
            Pattern::List(items) => {
                let elem = self.table.fresh_ty_type();
                for it in items {
                    match it {
                        PatternItem::Pattern(p) => {
                            let ty = self.bind_pattern(p)?;
                            self.table.unify(&elem, &ty)?;
                        }
                        PatternItem::Rest(name_opt) => {
                            if let Some(name) = name_opt {
                                let list_ty = Type::List(Box::new(elem.clone()));
                                self.bind(name.clone(), Scheme::mono(list_ty));
                            }
                        }
                    }
                }
                Ok(Type::List(Box::new(elem)))
            }
            Pattern::Set(items) => {
                let elem = self.table.fresh_ty_type();
                for p in items {
                    let ty = self.bind_pattern(p)?;
                    self.table.unify(&elem, &ty)?;
                }
                Ok(Type::Set(Box::new(elem)))
            }
            Pattern::Cons { head, tail } => {
                // v1: monomorphic over List. `head :: tail` matches a
                // List a; head: a, tail: List a, result: List a.
                let elem = self.table.fresh_ty_type();
                let head_ty = self.bind_pattern(head)?;
                self.table.unify(&head_ty, &elem)?;
                let list_ty = Type::List(Box::new(elem.clone()));
                let tail_ty = self.bind_pattern(tail)?;
                self.table.unify(&tail_ty, &list_ty)?;
                Ok(list_ty)
            }
            Pattern::Object(pairs) => {
                // Object patterns are OPEN by default — listed fields must
                // exist; unlisted fields are allowed. Each listed key must
                // be an atom; non-atom keys fall back to loose binding.
                let rv = self.table.fresh_row();
                let mut row = Row::empty_open(rv);
                let mut all_atom_keys = true;
                for (key_expr, sub_pat) in pairs {
                    if let Expr::Atom(name) = key_expr {
                        let p_ty = self.bind_pattern(sub_pat)?;
                        row.fields.insert(name.clone(), p_ty);
                    } else {
                        all_atom_keys = false;
                        self.infer_expr(key_expr)?;
                        self.bind_destructuring_pattern_loose(sub_pat);
                    }
                }
                if all_atom_keys {
                    Ok(Type::Object(row))
                } else {
                    Ok(self.table.fresh_ty_type())
                }
            }
        }
    }

    // -------------------------------------------------------------------
    // Generalization / instantiation
    // -------------------------------------------------------------------

    fn instantiate(&mut self, scheme: &Scheme) -> Type {
        let mut ty_subst: std::collections::HashMap<TyVarId, Type> = Default::default();
        for v in &scheme.ty_vars {
            ty_subst.insert(*v, self.table.fresh_ty_type());
        }
        let mut row_subst: std::collections::HashMap<RowVarId, RowVarId> = Default::default();
        for v in &scheme.row_vars {
            row_subst.insert(*v, self.table.fresh_row());
        }
        subst_type(&scheme.body, &ty_subst, &row_subst)
    }

    fn generalize(&mut self, body: Type) -> Scheme {
        let body = self.table.zonk(&body);
        let mut body_tys = HashSet::new();
        let mut body_rows = HashSet::new();
        // The body being generalized was just inferred — every Var in it is
        // a real ena key. No skip set needed.
        collect_unbound(
            &mut self.table,
            &body,
            &mut body_tys,
            &mut body_rows,
            &HashSet::new(),
            &HashSet::new(),
        );

        let mut env_tys = HashSet::new();
        let mut env_rows = HashSet::new();
        // Snapshot env so we don't hold &self across &mut self.table.
        // Each scheme body may contain placeholder bound-var ids that are
        // NOT registered in ena — skip them per-scheme so we never call
        // `find_ty` on them (which would panic).
        let env_snapshot: Vec<(Vec<TyVarId>, Vec<RowVarId>, Type)> = self
            .env
            .iter()
            .map(|(_, s)| (s.ty_vars.clone(), s.row_vars.clone(), s.body.clone()))
            .collect();
        for (skip_tys, skip_rows, body) in &env_snapshot {
            let skip_ty_set: HashSet<TyVarId> = skip_tys.iter().copied().collect();
            let skip_row_set: HashSet<RowVarId> = skip_rows.iter().copied().collect();
            collect_unbound(
                &mut self.table,
                body,
                &mut env_tys,
                &mut env_rows,
                &skip_ty_set,
                &skip_row_set,
            );
        }

        let ty_vars: Vec<TyVarId> = body_tys.difference(&env_tys).copied().collect();
        let row_vars: Vec<RowVarId> = body_rows.difference(&env_rows).copied().collect();

        Scheme {
            ty_vars,
            row_vars,
            body,
        }
    }
}

/// Collect unbound type vars and row vars by walking a type. `skip_tys`
/// and `skip_rows` are bound-var ids that should NOT be probed in the
/// union-find table (this matters for scheme-body walks where bound vars
/// are placeholder ids that were never registered with `fresh_ty` — calling
/// `find_ty` on them would panic).
fn collect_unbound(
    table: &mut Table,
    t: &Type,
    tys: &mut HashSet<TyVarId>,
    rows: &mut HashSet<RowVarId>,
    skip_tys: &HashSet<TyVarId>,
    skip_rows: &HashSet<RowVarId>,
) {
    // Only `shallow` if we know we're dealing with real ena keys. For
    // potentially-placeholder bound vars, peek first.
    if let Type::Var(v) = t {
        if skip_tys.contains(v) {
            return;
        }
    }
    let t = table.shallow(t);
    match t {
        Type::Var(v) => {
            if skip_tys.contains(&v) {
                return;
            }
            let root = table.find_ty(v);
            if matches!(table.ty_value(root), TyVarValue::Unknown) {
                tys.insert(root);
            }
        }
        Type::List(inner) | Type::Set(inner) => {
            collect_unbound(table, &inner, tys, rows, skip_tys, skip_rows)
        }
        Type::Function(a, b) => {
            collect_unbound(table, &a, tys, rows, skip_tys, skip_rows);
            collect_unbound(table, &b, tys, rows, skip_tys, skip_rows);
        }
        Type::Object(row) | Type::Variant(row) => {
            collect_unbound_row(table, &row, tys, rows, skip_tys, skip_rows)
        }
        _ => {}
    }
}

fn collect_unbound_row(
    table: &mut Table,
    row: &Row,
    tys: &mut HashSet<TyVarId>,
    rows: &mut HashSet<RowVarId>,
    skip_tys: &HashSet<TyVarId>,
    skip_rows: &HashSet<RowVarId>,
) {
    // Walk fields without touching ena for the row's own tail until we've
    // confirmed it's not a skip.
    if let RowTail::Var(v) = &row.tail {
        if skip_rows.contains(v) {
            for t in row.fields.values() {
                collect_unbound(table, t, tys, rows, skip_tys, skip_rows);
            }
            return;
        }
    }
    let row = table.shallow_row(row);
    for t in row.fields.values() {
        collect_unbound(table, t, tys, rows, skip_tys, skip_rows);
    }
    if let RowTail::Var(v) = row.tail {
        if skip_rows.contains(&v) {
            return;
        }
        let root = table.find_row(v);
        if matches!(table.row_value(root), RowVarValue::Unknown) {
            rows.insert(root);
        }
    }
}

fn subst_type(
    t: &Type,
    ty_subst: &std::collections::HashMap<TyVarId, Type>,
    row_subst: &std::collections::HashMap<RowVarId, RowVarId>,
) -> Type {
    match t {
        Type::Var(v) => ty_subst.get(v).cloned().unwrap_or(Type::Var(*v)),
        Type::List(inner) => Type::List(Box::new(subst_type(inner, ty_subst, row_subst))),
        Type::Set(inner) => Type::Set(Box::new(subst_type(inner, ty_subst, row_subst))),
        Type::Function(a, b) => Type::Function(
            Box::new(subst_type(a, ty_subst, row_subst)),
            Box::new(subst_type(b, ty_subst, row_subst)),
        ),
        Type::Object(row) => Type::Object(subst_row(row, ty_subst, row_subst)),
        Type::Variant(row) => Type::Variant(subst_row(row, ty_subst, row_subst)),
        _ => t.clone(),
    }
}

fn subst_row(
    row: &Row,
    ty_subst: &std::collections::HashMap<TyVarId, Type>,
    row_subst: &std::collections::HashMap<RowVarId, RowVarId>,
) -> Row {
    let fields = row
        .fields
        .iter()
        .map(|(k, v)| (k.clone(), subst_type(v, ty_subst, row_subst)))
        .collect();
    let tail = match &row.tail {
        RowTail::Closed => RowTail::Closed,
        RowTail::Var(v) => RowTail::Var(row_subst.get(v).copied().unwrap_or(*v)),
    };
    Row { fields, tail }
}
