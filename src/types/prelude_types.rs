//! Hand-written type schemes for the Rust-native prelude functions in
//! `src/prelude/global.rs`. Stdlib.ff-defined functions are inferred from
//! their source in PR 5; for now we stub the most-used ones (`map`,
//! `filter`, `|>`, `@<`, `@>`) here so user programs that depend on the
//! prelude can still type-check.

use crate::types::type_ast::{Row, RowTail, Scheme, TyVarId, Type};

/// Helper: scheme `forall a. body` where `body` is constructed with the
/// given closure receiving the singleton type var.
fn forall1(build: impl FnOnce(Type) -> Type) -> Scheme {
    let v = TyVarId(0);
    let body = build(Type::Var(v));
    Scheme {
        ty_vars: vec![v],
        row_vars: vec![],
        body,
    }
}

fn forall2(build: impl FnOnce(Type, Type) -> Type) -> Scheme {
    let a = TyVarId(0);
    let b = TyVarId(1);
    let body = build(Type::Var(a), Type::Var(b));
    Scheme {
        ty_vars: vec![a, b],
        row_vars: vec![],
        body,
    }
}

fn forall3(build: impl FnOnce(Type, Type, Type) -> Type) -> Scheme {
    let a = TyVarId(0);
    let b = TyVarId(1);
    let c = TyVarId(2);
    let body = build(Type::Var(a), Type::Var(b), Type::Var(c));
    Scheme {
        ty_vars: vec![a, b, c],
        row_vars: vec![],
        body,
    }
}

fn arrow(a: Type, b: Type) -> Type {
    Type::Function(Box::new(a), Box::new(b))
}

/// Returns all base schemes that should be loaded into a fresh type env
/// before inference begins. These mirror the natives registered by
/// `crate::prelude::global::members()` plus stubs for the most-used
/// `stdlib.ff` exports.
pub fn base_schemes() -> Vec<(String, Scheme)> {
    let mut v = Vec::new();

    // arithmetic — Number -> Number -> Number
    for op in ["+", "-", "*", "/", "%", "**"] {
        v.push((
            op.to_string(),
            Scheme::mono(arrow(Type::Number, arrow(Type::Number, Type::Number))),
        ));
    }

    // comparison — Number-only in v1. Real prelude also handles strings;
    // documented limitation, lossy on purpose.
    for op in ["<", "<=", ">", ">="] {
        v.push((
            op.to_string(),
            Scheme::mono(arrow(Type::Number, arrow(Type::Number, Type::Bool))),
        ));
    }

    // substring match — String -> String -> Bool
    for op in ["~", "!~"] {
        v.push((
            op.to_string(),
            Scheme::mono(arrow(Type::String, arrow(Type::String, Type::Bool))),
        ));
    }

    // equality — forall a. a -> a -> Bool
    for op in ["==", "!="] {
        v.push((
            op.to_string(),
            forall1(|a| arrow(a.clone(), arrow(a, Type::Bool))),
        ));
    }

    // cons (`::` as a curried function — distinct from the AST-level
    // Binary::Cons) — forall a. a -> List a -> List a
    v.push((
        "::".to_string(),
        forall1(|a| arrow(a.clone(), arrow(Type::List(Box::new(a.clone())), Type::List(Box::new(a))))),
    ));

    // print/println — forall a. a -> Unit
    v.push(("print".to_string(), forall1(|a| arrow(a, Type::Unit))));
    v.push(("println".to_string(), forall1(|a| arrow(a, Type::Unit))));

    // typeof — forall a. a -> String
    v.push(("typeof".to_string(), forall1(|a| arrow(a, Type::String))));

    // panic — String -> a (returns "anything" since it diverges)
    v.push(("panic".to_string(), forall1(|a| arrow(Type::String, a))));

    // default — forall a. a -> a (lossy but sound)
    v.push(("default".to_string(), forall1(|a| arrow(a.clone(), a))));

    // -------- stubs for stdlib.ff exports ---------------------------------

    // pipe: forall a b. a -> (a -> b) -> b
    v.push((
        "|>".to_string(),
        forall2(|a, b| arrow(a.clone(), arrow(arrow(a, b.clone()), b))),
    ));

    // left compose: forall a b c. (b -> c) -> (a -> b) -> (a -> c)
    v.push((
        "@<".to_string(),
        forall3(|a, b, c| arrow(arrow(b.clone(), c.clone()), arrow(arrow(a.clone(), b), arrow(a, c)))),
    ));

    // right compose: forall a b c. (a -> b) -> (b -> c) -> (a -> c)
    v.push((
        "@>".to_string(),
        forall3(|a, b, c| arrow(arrow(a.clone(), b.clone()), arrow(arrow(b, c.clone()), arrow(a, c)))),
    ));

    // map: forall a b. (a -> b) -> List a -> List b
    v.push((
        "map".to_string(),
        forall2(|a, b| {
            arrow(
                arrow(a.clone(), b.clone()),
                arrow(Type::List(Box::new(a)), Type::List(Box::new(b))),
            )
        }),
    ));

    // filter: forall a. (a -> Bool) -> List a -> List a
    v.push((
        "filter".to_string(),
        forall1(|a| {
            arrow(
                arrow(a.clone(), Type::Bool),
                arrow(Type::List(Box::new(a.clone())), Type::List(Box::new(a))),
            )
        }),
    ));

    // reduce: forall a b. (b -> a -> b) -> b -> List a -> b
    v.push((
        "reduce".to_string(),
        forall2(|a, b| {
            arrow(
                arrow(b.clone(), arrow(a.clone(), b.clone())),
                arrow(b.clone(), arrow(Type::List(Box::new(a)), b)),
            )
        }),
    ));

    // fold: forall a b. (a -> b -> b) -> b -> List a -> b
    v.push((
        "fold".to_string(),
        forall2(|a, b| {
            arrow(
                arrow(a.clone(), arrow(b.clone(), b.clone())),
                arrow(b.clone(), arrow(Type::List(Box::new(a)), b)),
            )
        }),
    ));

    // take, take_while, rev — all forall a. ... List a
    v.push((
        "take".to_string(),
        forall1(|a| {
            arrow(
                Type::Number,
                arrow(Type::List(Box::new(a.clone())), Type::List(Box::new(a))),
            )
        }),
    ));
    v.push((
        "take_while".to_string(),
        forall1(|a| {
            arrow(
                arrow(a.clone(), Type::Bool),
                arrow(Type::List(Box::new(a.clone())), Type::List(Box::new(a))),
            )
        }),
    ));
    v.push((
        "rev".to_string(),
        forall1(|a| arrow(Type::List(Box::new(a.clone())), Type::List(Box::new(a)))),
    ));

    // each: forall a. (a -> Unit) -> List a -> Unit
    v.push((
        "each".to_string(),
        forall1(|a| {
            arrow(
                arrow(a.clone(), Type::Unit),
                arrow(Type::List(Box::new(a)), Type::Unit),
            )
        }),
    ));

    // assert: forall a. a -> a  (loose v1; the real assert is more nuanced)
    v.push((
        "assert".to_string(),
        forall1(|a| arrow(a.clone(), a)),
    ));

    // `none` — appears as both pattern and value in stdlib.ff. Treat as a
    // polymorphic empty list for v1 (it's used as the "empty" base case in
    // `map`, `filter`, etc.). PR 3 will refine this once match-pattern
    // inference is in place.
    v.push((
        "none".to_string(),
        forall1(|a| Type::List(Box::new(a))),
    ));

    // Imported modules — open object rows so any field access typechecks.
    // A bound row var on each scheme means each `use` site gets its own
    // fresh row, accumulating known fields per use. A real module registry
    // (later PR) will close these into concrete field sets.
    use crate::types::type_ast::RowVarId;
    for module in [
        "Object", "Actor", "String", "IO", "Json", "Http", "Env", "Fs", "List",
    ] {
        let rv = RowVarId(0);
        v.push((
            module.to_string(),
            Scheme {
                ty_vars: vec![],
                row_vars: vec![rv],
                body: Type::Object(Row {
                    fields: Default::default(),
                    tail: RowTail::Var(rv),
                }),
            },
        ));
    }

    v
}
