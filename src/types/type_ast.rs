use ena::unify::{NoError, UnifyKey, UnifyValue};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TyVarId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RowVarId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Var(TyVarId),
    Int,
    Float,
    String,
    Char,
    Bool,
    Unit,
    Pid,
    Range,
    List(Box<Type>),
    Set(Box<Type>),
    Function(Box<Type>, Box<Type>),
    Object(Row),
    Variant(Row),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub fields: BTreeMap<String, Type>,
    pub tail: RowTail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowTail {
    Closed,
    Var(RowVarId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub ty_vars: Vec<TyVarId>,
    pub row_vars: Vec<RowVarId>,
    pub body: Type,
}

impl Row {
    pub fn empty_closed() -> Self {
        Row {
            fields: BTreeMap::new(),
            tail: RowTail::Closed,
        }
    }
    pub fn empty_open(v: RowVarId) -> Self {
        Row {
            fields: BTreeMap::new(),
            tail: RowTail::Var(v),
        }
    }
}

impl Scheme {
    pub fn mono(body: Type) -> Self {
        Scheme {
            ty_vars: vec![],
            row_vars: vec![],
            body,
        }
    }
}

// ena unification keys -----------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TyVarValue {
    Unknown,
    Known(Type),
}

impl UnifyKey for TyVarId {
    type Value = TyVarValue;
    fn index(&self) -> u32 {
        self.0
    }
    fn from_index(u: u32) -> Self {
        TyVarId(u)
    }
    fn tag() -> &'static str {
        "TyVarId"
    }
}

impl UnifyValue for TyVarValue {
    type Error = NoError;
    fn unify_values(a: &Self, b: &Self) -> Result<Self, NoError> {
        match (a, b) {
            (TyVarValue::Unknown, TyVarValue::Unknown) => Ok(TyVarValue::Unknown),
            (TyVarValue::Known(t), TyVarValue::Unknown)
            | (TyVarValue::Unknown, TyVarValue::Known(t)) => Ok(TyVarValue::Known(t.clone())),
            // Two known values: caller must have already reconciled them via unify().
            // Return either; equality is guaranteed by the caller.
            (TyVarValue::Known(t), TyVarValue::Known(_)) => Ok(TyVarValue::Known(t.clone())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowVarValue {
    Unknown,
    Known(Row),
}

impl UnifyKey for RowVarId {
    type Value = RowVarValue;
    fn index(&self) -> u32 {
        self.0
    }
    fn from_index(u: u32) -> Self {
        RowVarId(u)
    }
    fn tag() -> &'static str {
        "RowVarId"
    }
}

impl UnifyValue for RowVarValue {
    type Error = NoError;
    fn unify_values(a: &Self, b: &Self) -> Result<Self, NoError> {
        match (a, b) {
            (RowVarValue::Unknown, RowVarValue::Unknown) => Ok(RowVarValue::Unknown),
            (RowVarValue::Known(r), RowVarValue::Unknown)
            | (RowVarValue::Unknown, RowVarValue::Known(r)) => Ok(RowVarValue::Known(r.clone())),
            (RowVarValue::Known(r), RowVarValue::Known(_)) => Ok(RowVarValue::Known(r.clone())),
        }
    }
}

// Plain Display: produces a human-readable form. Type-var names are raw
// indices here; a nicer pretty-printer (greek letters, generalized name
// reuse) lives in display.rs once it's added.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Var(v) => write!(f, "t{}", v.0),
            Type::Int => write!(f, "Int"),
            Type::Float => write!(f, "Float"),
            Type::String => write!(f, "String"),
            Type::Char => write!(f, "Char"),
            Type::Bool => write!(f, "Bool"),
            Type::Unit => write!(f, "Unit"),
            Type::Pid => write!(f, "Pid"),
            Type::Range => write!(f, "Range"),
            Type::List(t) => write!(f, "List {}", parenthesize(t)),
            Type::Set(t) => write!(f, "Set {}", parenthesize(t)),
            Type::Function(a, b) => {
                if matches!(**a, Type::Function(..)) {
                    write!(f, "({}) -> {}", a, b)
                } else {
                    write!(f, "{} -> {}", a, b)
                }
            }
            Type::Object(row) => write!(f, "{{{}}}", row_inner(row)),
            Type::Variant(row) => write!(f, "[|{}|]", row_inner(row)),
        }
    }
}

fn parenthesize(t: &Type) -> String {
    match t {
        Type::Function(..) | Type::List(..) | Type::Set(..) => format!("({})", t),
        _ => format!("{}", t),
    }
}

fn row_inner(row: &Row) -> String {
    let mut parts: Vec<String> = row
        .fields
        .iter()
        .map(|(k, t)| format!("{}: {}", k, t))
        .collect();
    if let RowTail::Var(v) = row.tail {
        parts.push(format!("| r{}", v.0));
    }
    parts.join(", ")
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ty_vars.is_empty() && self.row_vars.is_empty() {
            return write!(f, "{}", self.body);
        }
        write!(f, "forall")?;
        for v in &self.ty_vars {
            write!(f, " t{}", v.0)?;
        }
        for v in &self.row_vars {
            write!(f, " r{}", v.0)?;
        }
        write!(f, ". {}", self.body)
    }
}
