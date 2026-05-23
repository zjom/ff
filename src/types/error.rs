use thiserror::Error;

use crate::types::type_ast::{Row, Type};

#[derive(Debug, Error, Clone)]
pub enum TypeError {
    #[error("type mismatch: expected {expected}, got {got}")]
    Mismatch { expected: Type, got: Type },

    #[error("row mismatch: {0}")]
    RowMismatch(String),

    #[error("occurs check failed: variable t{var} occurs in {ty}")]
    OccursType { var: u32, ty: Type },

    #[error("occurs check failed: row variable r{var} occurs in row {row}")]
    OccursRow { var: u32, row: String },

    #[error("undefined variable `{0}`")]
    Undefined(String),

    #[error("missing field `{field}` on object {obj}")]
    MissingField { field: String, obj: Row },

    #[error("{0}")]
    Other(String),
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> = self
            .fields
            .iter()
            .map(|(k, t)| format!("{}: {}", k, t))
            .collect();
        if let crate::types::type_ast::RowTail::Var(v) = self.tail {
            parts.push(format!("| r{}", v.0));
        }
        write!(f, "{{{}}}", parts.join(", "))
    }
}
