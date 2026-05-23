//! Pretty-printing for types and schemes. Renames `t0`, `t1`, ... to short
//! readable names (`a`, `b`, `c`, ...) and renders row variables similarly
//! (`r0` -> `r`, `r1` -> `s`, ...).

use std::collections::HashMap;

use crate::types::type_ast::{Row, RowTail, RowVarId, Scheme, TyVarId, Type};

const TY_NAMES: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
];
const ROW_NAMES: &[&str] = &["r", "s", "t", "u", "v", "w"];

struct Names {
    ty: HashMap<TyVarId, String>,
    row: HashMap<RowVarId, String>,
}

impl Names {
    fn new() -> Self {
        Names {
            ty: HashMap::new(),
            row: HashMap::new(),
        }
    }
    fn ty(&mut self, v: TyVarId) -> String {
        if let Some(n) = self.ty.get(&v) {
            return n.clone();
        }
        let idx = self.ty.len();
        let name = TY_NAMES
            .get(idx)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("t{}", idx));
        self.ty.insert(v, name.clone());
        name
    }
    fn row(&mut self, v: RowVarId) -> String {
        if let Some(n) = self.row.get(&v) {
            return n.clone();
        }
        let idx = self.row.len();
        let name = ROW_NAMES
            .get(idx)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("r{}", idx));
        self.row.insert(v, name.clone());
        name
    }
}

pub fn pretty_type(ty: &Type) -> String {
    let mut names = Names::new();
    render_ty(ty, &mut names, false)
}

pub fn pretty_scheme(s: &Scheme) -> String {
    let mut names = Names::new();
    // Pre-seed names for bound vars so they appear in the forall prefix in
    // the same order as the body uses them.
    for v in &s.ty_vars {
        names.ty(*v);
    }
    for v in &s.row_vars {
        names.row(*v);
    }
    let body = render_ty(&s.body, &mut names, false);
    if s.ty_vars.is_empty() && s.row_vars.is_empty() {
        return body;
    }
    let mut prefix = String::from("forall");
    for v in &s.ty_vars {
        prefix.push(' ');
        prefix.push_str(names.ty(*v).as_str());
    }
    for v in &s.row_vars {
        prefix.push(' ');
        prefix.push_str(names.row(*v).as_str());
    }
    format!("{}. {}", prefix, body)
}

fn render_ty(ty: &Type, names: &mut Names, in_arg: bool) -> String {
    match ty {
        Type::Var(v) => names.ty(*v),
        Type::Int => "Int".into(),
        Type::Float => "Float".into(),
        Type::String => "String".into(),
        Type::Char => "Char".into(),
        Type::Bool => "Bool".into(),
        Type::Unit => "Unit".into(),
        Type::Pid => "Pid".into(),
        Type::Range => "Range".into(),
        Type::List(inner) => format!("List {}", render_paren(inner, names)),
        Type::Set(inner) => format!("Set {}", render_paren(inner, names)),
        Type::Function(a, b) => {
            let s = format!(
                "{} -> {}",
                render_paren(a, names),
                render_ty(b, names, false)
            );
            if in_arg { format!("({})", s) } else { s }
        }
        Type::Object(row) => format!("{{{}}}", render_row(row, names)),
        Type::Variant(row) => format!("[|{}|]", render_row(row, names)),
    }
}

fn render_paren(ty: &Type, names: &mut Names) -> String {
    match ty {
        Type::Function(..) | Type::List(..) | Type::Set(..) => {
            format!("({})", render_ty(ty, names, true))
        }
        _ => render_ty(ty, names, false),
    }
}

fn render_row(row: &Row, names: &mut Names) -> String {
    let mut parts: Vec<String> = row
        .fields
        .iter()
        .map(|(k, t)| format!("{}: {}", k, render_ty(t, names, false)))
        .collect();
    if let RowTail::Var(v) = row.tail {
        parts.push(format!("| {}", names.row(v)));
    }
    parts.join(", ")
}
