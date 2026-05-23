pub mod display;
pub mod error;
pub mod infer;
pub mod modules;
pub mod prelude_types;
pub mod type_ast;
pub mod unify;

pub use display::{pretty_scheme, pretty_type};
pub use error::TypeError;
pub use infer::Inferer;
pub use type_ast::{Row, RowTail, RowVarId, Scheme, TyVarId, Type};
pub use unify::Table;

use crate::ast::Program;

/// Type-check a parsed program. Returns the inferred type of the program's
/// final expression (or Unit if there's no trailing expression).
pub fn check(program: &Program) -> Result<Type, TypeError> {
    let mut inferer = Inferer::new();
    inferer.infer_program(program)
}
