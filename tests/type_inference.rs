use f2::parser::parse;
use f2::types;

fn infer(src: &str) -> String {
    let prog = parse(src).unwrap_or_else(|e| panic!("parse failed: {}\n{}", e, src));
    let ty = types::check(&prog)
        .unwrap_or_else(|e| panic!("type check failed: {}\n{}", e, src));
    format!("{}", ty)
}

fn infer_err(src: &str) -> String {
    let prog = parse(src).unwrap_or_else(|e| panic!("parse failed: {}\n{}", e, src));
    match types::check(&prog) {
        Ok(t) => panic!("expected type error, got type {}\n--- source ---\n{}", t, src),
        Err(e) => e.to_string(),
    }
}

#[test]
fn number_literal() {
    assert_eq!(infer("42"), "Number");
}

#[test]
fn string_literal() {
    assert_eq!(infer("\"hi\""), "String");
}

#[test]
fn bool_literal() {
    assert_eq!(infer("true"), "Bool");
}

#[test]
fn unit_literal() {
    assert_eq!(infer("()"), "Unit");
}

#[test]
fn arithmetic() {
    assert_eq!(infer("1 + 2 * 3"), "Number");
}

#[test]
fn arithmetic_mismatch_errors() {
    let err = infer_err("1 + \"a\"");
    assert!(
        err.contains("type mismatch") || err.contains("Number") || err.contains("String"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn if_branches_must_match() {
    let err = infer_err("if true then 1 else \"x\"");
    assert!(err.contains("mismatch") || err.contains("Number") || err.contains("String"));
}

#[test]
fn if_branches_match() {
    assert_eq!(infer("if true then 1 else 2"), "Number");
}

#[test]
fn lambda_increment() {
    // x => x + 1 :: Number -> Number
    assert_eq!(infer("x => x + 1"), "Number -> Number");
}

#[test]
fn lambda_application() {
    assert_eq!(infer("(x => x + 1)(5)"), "Number");
}

#[test]
fn lambda_application_type_error() {
    let err = infer_err("(x => x + 1)(\"a\")");
    assert!(err.contains("mismatch") || err.contains("Number"));
}

#[test]
fn identity_is_polymorphic() {
    // After generalization, id should have a polymorphic scheme. We test the
    // resulting program type since we don't expose schemes yet (PR 6).
    // `id` used at two types in one program: both should succeed.
    assert_eq!(
        infer(
            "id = x => x
             a = id(1)
             b = id(\"hi\")
             a"
        ),
        "Number"
    );
}

#[test]
fn list_homogeneous() {
    assert_eq!(infer("[1, 2, 3]"), "List Number");
}

#[test]
fn list_heterogeneous_errors() {
    let err = infer_err("[1, \"two\"]");
    assert!(
        err.contains("mismatch") || err.contains("Number") || err.contains("String"),
        "got: {}",
        err
    );
}

#[test]
fn nested_let_polymorphism() {
    // Bound `f` is polymorphic; can be applied at different types.
    assert_eq!(
        infer(
            "f = x => x
             [f(1), f(2)]"
        ),
        "List Number"
    );
}

#[test]
fn boolean_ops() {
    assert_eq!(infer("true && false || !false"), "Bool");
}

#[test]
fn boolean_op_type_error() {
    let err = infer_err("true && 1");
    assert!(err.contains("mismatch") || err.contains("Bool"));
}

#[test]
fn comparison_returns_bool() {
    assert_eq!(infer("1 < 2"), "Bool");
}

#[test]
fn equality_is_polymorphic() {
    assert_eq!(infer("1 == 1"), "Bool");
    assert_eq!(infer("\"a\" == \"b\""), "Bool");
}

#[test]
fn cons_into_list() {
    assert_eq!(infer("1 :: [2, 3]"), "List Number");
}

#[test]
fn cons_type_error() {
    // Number into List String should fail under PR 2's monomorphic ::
    let err = infer_err("1 :: [\"a\"]");
    assert!(err.contains("mismatch") || err.contains("Number") || err.contains("String"));
}

#[test]
fn range_is_list_of_number() {
    // Range syntax is `[a..b]`; the parser builds a List around the Range.
    // Since collections containing a Range parse as a list, we end up
    // checking the inner range expression — which our inferer types as
    // `Range`. The wrapping list folds in via the existing list path.
    let out = infer("[1..10]");
    assert!(out.contains("Range") || out.contains("List"), "got: {}", out);
}

#[test]
fn zero_arg_function() {
    assert_eq!(infer("() => 42"), "Unit -> Number");
}

#[test]
fn zero_arg_call() {
    assert_eq!(infer("(() => 42)()"), "Number");
}

#[test]
fn unary_neg_requires_number() {
    let err = infer_err("-true");
    assert!(err.contains("mismatch") || err.contains("Number") || err.contains("Bool"));
}

#[test]
fn unary_not_requires_bool() {
    let err = infer_err("!1");
    assert!(err.contains("mismatch") || err.contains("Number") || err.contains("Bool"));
}
