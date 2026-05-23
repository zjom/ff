use f2::interpreter::Scope;
use f2::parser::parse;
use f2::types::Inferer;
use f2::{prelude, types};

fn infer(src: &str) -> String {
    let prog = parse(src).unwrap_or_else(|e| panic!("parse failed: {}\n{}", e, src));
    let ty = types::check(&prog).unwrap_or_else(|e| panic!("type check failed: {}\n{}", e, src));
    format!("{}", ty)
}

fn infer_err(src: &str) -> String {
    let prog = parse(src).unwrap_or_else(|e| panic!("parse failed: {}\n{}", e, src));
    match types::check(&prog) {
        Ok(t) => panic!(
            "expected type error, got type {}\n--- source ---\n{}",
            t, src
        ),
        Err(e) => e.to_string(),
    }
}

#[test]
fn number_literal() {
    assert_eq!(infer("42"), "Int");
}

#[test]
fn float_literal() {
    assert_eq!(infer("42.0"), "Float");
    assert_eq!(infer("42."), "Float");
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
    assert_eq!(infer("1 + 2 * 3"), "Int");
}

#[test]
fn arithmetic_mismatch_errors() {
    let err = infer_err("1 + \"a\"");
    assert!(
        err.contains("type mismatch") || err.contains("Int") || err.contains("String"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn if_branches_must_match() {
    let err = infer_err("if true then 1 else \"x\"");
    assert!(err.contains("mismatch") || err.contains("Int") || err.contains("String"));
}

#[test]
fn if_branches_match() {
    assert_eq!(infer("if true then 1 else 2"), "Int");
}

#[test]
fn lambda_increment() {
    // x => x + 1 :: Int -> Int
    assert_eq!(infer("x => x + 1"), "Int -> Int");
}

#[test]
fn lambda_application() {
    assert_eq!(infer("(x => x + 1)(5)"), "Int");
}

#[test]
fn lambda_application_type_error() {
    let err = infer_err("(x => x + 1)(\"a\")");
    assert!(err.contains("mismatch") || err.contains("Int"));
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
        "Int"
    );
}

#[test]
fn list_homogeneous() {
    assert_eq!(infer("[1, 2, 3]"), "List Int");
}

#[test]
fn list_heterogeneous_errors() {
    let err = infer_err("[1, \"two\"]");
    assert!(
        err.contains("mismatch") || err.contains("Int") || err.contains("String"),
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
        "List Int"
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
    assert_eq!(infer("1 :: [2, 3]"), "List Int");
}

#[test]
fn cons_type_error() {
    // Int into List String should fail under PR 2's monomorphic ::
    let err = infer_err("1 :: [\"a\"]");
    assert!(err.contains("mismatch") || err.contains("Int") || err.contains("String"));
}

#[test]
fn range_is_list_of_number() {
    // Range syntax is `[a..b]`; the parser builds a List around the Range.
    // Since collections containing a Range parse as a list, we end up
    // checking the inner range expression — which our inferer types as
    // `Range`. The wrapping list folds in via the existing list path.
    let out = infer("[1..10]");
    assert!(
        out.contains("Range") || out.contains("List"),
        "got: {}",
        out
    );
}

#[test]
fn zero_arg_function() {
    assert_eq!(infer("() => 42"), "Unit -> Int");
}

#[test]
fn zero_arg_call() {
    assert_eq!(infer("(() => 42)()"), "Int");
}

#[test]
fn unary_neg_requires_number() {
    let err = infer_err("-true");
    assert!(err.contains("mismatch") || err.contains("Int") || err.contains("Bool"));
}

#[test]
fn unary_not_requires_bool() {
    let err = infer_err("!1");
    assert!(err.contains("mismatch") || err.contains("Int") || err.contains("Bool"));
}

// ---- PR 3: match + patterns ------------------------------------------------

#[test]
fn match_with_literal_arms() {
    assert_eq!(
        infer(
            "x = 1
             match x
               1 -> \"one\",
               2 -> \"two\",
               _ -> \"other\""
        ),
        "String"
    );
}

#[test]
fn match_arm_body_mismatch_errors() {
    let err = infer_err(
        "x = 1
         match x
           1 -> \"one\",
           _ -> 0",
    );
    assert!(
        err.contains("mismatch") || err.contains("Int") || err.contains("String"),
        "got: {}",
        err
    );
}

#[test]
fn match_scrutinee_pattern_mismatch_errors() {
    // Scrutinee is Int; pattern says String.
    let err = infer_err(
        "x = 1
         match x
           \"a\" -> 1,
           _ -> 2",
    );
    assert!(err.contains("mismatch"), "got: {}", err);
}

#[test]
fn destructuring_list_assignment() {
    // [a, b] = [1, 2] binds a, b: Int
    assert_eq!(
        infer(
            "[a, b] = [1, 2]
             a + b"
        ),
        "Int"
    );
}

#[test]
fn destructuring_list_type_mismatch() {
    let err = infer_err(
        "[a, b] = [1, 2]
         a + \"x\"",
    );
    assert!(err.contains("mismatch") || err.contains("Int") || err.contains("String"));
}

#[test]
fn cons_pattern_in_match() {
    // Match a list with `head :: tail` binds head:α and tail:List α.
    assert_eq!(
        infer(
            "xs = [1, 2, 3]
             match xs
               h :: _ -> h,
               _ -> 0"
        ),
        "Int"
    );
}

#[test]
fn rest_pattern_binds_list_tail() {
    assert_eq!(
        infer(
            "[a, ..rest] = [1, 2, 3]
             rest"
        ),
        "List Int"
    );
}

#[test]
fn atom_patterns_in_match() {
    // Bare atom in a match arm — the scrutinee becomes a Variant row that
    // includes :ok and :err. The result type is Int.
    assert_eq!(
        infer(
            "x = :ok
             match x
               :ok -> 1,
               :err -> 2"
        ),
        "Int"
    );
}

#[test]
fn match_with_guard() {
    // Guard must be Bool; body type carries through.
    assert_eq!(
        infer(
            "x = 5
             match x
               n if n > 0 -> \"positive\",
               _ -> \"non-positive\""
        ),
        "String"
    );
}

#[test]
fn match_guard_non_bool_errors() {
    let err = infer_err(
        "x = 1
         match x
           n if n + 1 -> \"x\",
           _ -> \"y\"",
    );
    assert!(err.contains("mismatch") || err.contains("Bool") || err.contains("Int"));
}

#[test]
fn nested_pattern_destructuring() {
    // Pattern `[[a, b], c]` matches a List (List Int) and binds parts.
    assert_eq!(
        infer(
            "[[a, b], c] = [[1, 2], [3, 4]]
             a + b + c.0"
        ),
        "Int"
    );
}

#[test]
fn function_with_destructuring_param() {
    // (x :: rest) => x  — input must be a List, output is element type.
    assert_eq!(infer("(x :: _) => x"), "List t0 -> t0");
}

#[test]
fn map_polymorphic_via_prelude_stub() {
    // map's scheme in the prelude is `forall a b. (a -> b) -> List a -> List b`.
    // Confirm it works at two types.
    assert_eq!(infer("map(x => x + 1, [1, 2, 3])"), "List Int");
}

#[test]
fn map_used_at_two_types() {
    assert_eq!(
        infer(
            "f = x => x
             a = map(f, [1, 2])
             b = map(f, [\"a\", \"b\"])
             a"
        ),
        "List Int"
    );
}

#[test]
fn pipe_into_map() {
    assert_eq!(infer("[1, 2, 3] |> map(x => x + 1)"), "List Int");
}

// ---- PR 4: objects + row types ---------------------------------------------

#[test]
fn object_literal_with_atom_keys() {
    // `{:name: "x", :age: 1}` infers a closed Object row.
    let ty = infer("{:name: \"x\", :age: 1}");
    assert!(ty.contains("name: String"), "got: {}", ty);
    assert!(ty.contains("age: Int"), "got: {}", ty);
}

#[test]
fn object_access_returns_field_type() {
    assert_eq!(
        infer(
            "obj = {:name: \"x\", :age: 1}
             obj.name"
        ),
        "String"
    );
    assert_eq!(
        infer(
            "obj = {:name: \"x\", :age: 1}
             obj.age"
        ),
        "Int"
    );
}

#[test]
fn object_access_missing_field_errors() {
    let err = infer_err(
        "obj = {:name: \"x\"}
         obj.age",
    );
    assert!(
        err.contains("row")
            || err.contains("age")
            || err.contains("missing")
            || err.contains("mismatch"),
        "got: {}",
        err
    );
}

#[test]
fn object_access_field_type_propagates() {
    // Use the inferred field type in further computation.
    assert_eq!(
        infer(
            "obj = {:n: 5}
             obj.n + 1"
        ),
        "Int"
    );
}

#[test]
fn list_index_access() {
    assert_eq!(
        infer(
            "xs = [10, 20, 30]
             xs.0"
        ),
        "Int"
    );
}

#[test]
fn object_pattern_destructures_atom_keys() {
    // n: String, a: Int after destructuring.
    assert_eq!(
        infer(
            "{:name: n, :age: a} = {:name: \"x\", :age: 1}
             a + 1"
        ),
        "Int"
    );
}

#[test]
fn object_pattern_destructured_string_type() {
    assert_eq!(
        infer(
            "{:name: n} = {:name: \"x\", :age: 1}
             n"
        ),
        "String"
    );
}

#[test]
fn object_pattern_is_open() {
    // Pattern lists only `name`; matching against an object with extra
    // fields is fine because object patterns default to open.
    assert_eq!(
        infer(
            "{:name: n} = {:name: \"x\", :age: 1}
             n"
        ),
        "String"
    );
}

#[test]
fn function_takes_object_param() {
    // The function's parameter row constrains the caller's argument.
    assert_eq!(
        infer(
            "f = obj => obj.x + 1
             f({:x: 5})"
        ),
        "Int"
    );
}

#[test]
fn function_object_param_field_mismatch() {
    let err = infer_err(
        "f = obj => obj.x + 1
         f({:x: \"hi\"})",
    );
    assert!(
        err.contains("mismatch") || err.contains("Int") || err.contains("String"),
        "got: {}",
        err
    );
}

// ---- PR 5: stdlib functions via prelude stubs ------------------------------
// Source-level inference of stdlib.ff doesn't fit strict HM (it uses an
// identifier pattern as a polymorphic empty-list alias and a polymorphic
// `::` across List/String). The hand-written schemes in `prelude_types.rs`
// give users the polymorphic types they expect; these tests pin them down.

#[test]
fn reduce_over_numbers() {
    assert_eq!(infer("reduce((a, b) => a + b, 0, [1, 2, 3])"), "Int");
}

#[test]
fn fold_over_numbers() {
    assert_eq!(infer("fold((a, b) => a + b, 0, [1, 2, 3])"), "Int");
}

#[test]
fn filter_over_numbers() {
    assert_eq!(infer("filter(x => x > 0, [-1, 0, 1, 2])"), "List Int");
}

#[test]
fn take_returns_list() {
    assert_eq!(infer("take(2, [1, 2, 3, 4])"), "List Int");
}

#[test]
fn rev_returns_same_list_type() {
    assert_eq!(infer("rev([1, 2, 3])"), "List Int");
}

#[test]
fn pipe_chain() {
    // [1,2,3] |> map(...) |> filter(...) |> reduce(...)
    assert_eq!(
        infer("[1, 2, 3] |> map(x => x * 2) |> filter(x => x > 2) |> reduce((a, b) => a + b, 0)"),
        "Int"
    );
}

#[test]
fn compose_then_apply() {
    assert_eq!(
        infer(
            "inc    = x => x + 1
             double = x => x * 2
             f = inc @> double
             f(3)"
        ),
        "Int"
    );
}

// ---- PR 6: pretty-printer --------------------------------------------------

#[test]
fn pretty_renames_vars_to_letters() {
    use f2::types::{check, pretty_type};
    let prog = f2::parser::parse("x => x").unwrap();
    let ty = check(&prog).unwrap();
    assert_eq!(pretty_type(&ty), "a -> a");
}

#[test]
fn pretty_function_argument_grouping() {
    use f2::types::{check, pretty_type};
    let prog = f2::parser::parse("f = (g, x) => g(x); f").unwrap();
    let ty = check(&prog).unwrap();
    // First param is a function — should be parenthesized in the arrow.
    let s = pretty_type(&ty);
    assert!(
        s.contains("("),
        "expected parens around function arg: {}",
        s
    );
}

#[test]
fn pretty_object_row() {
    use f2::types::{check, pretty_type};
    let prog = f2::parser::parse("{:name: \"x\", :age: 1}").unwrap();
    let ty = check(&prog).unwrap();
    let s = pretty_type(&ty);
    assert!(
        s.contains("name: String") && s.contains("age: Int"),
        "got: {}",
        s
    );
}

// ---- Module registry -------------------------------------------------------

#[test]
fn string_upper_typechecks() {
    assert_eq!(infer("String.upper(\"hi\")"), "String");
}

#[test]
fn string_upper_rejects_number() {
    let err = infer_err("String.upper(42)");
    assert!(
        err.contains("String") || err.contains("Int"),
        "got: {}",
        err
    );
}

#[test]
fn string_len_returns_number() {
    assert_eq!(infer("String.len(\"hello\")"), "Int");
}

#[test]
fn string_split_returns_list_string() {
    assert_eq!(infer("String.split(\",\", \"a,b,c\")"), "List String");
}

#[test]
fn list_head_polymorphic() {
    // Each access to List.head should fresh-instantiate. Two calls at
    // different element types must both type-check.
    assert_eq!(
        infer(
            "a = List.head([1, 2, 3])
             b = List.head([\"a\", \"b\"])
             a + 1"
        ),
        "Int"
    );
}

#[test]
fn list_head_rejects_string_input() {
    let err = infer_err("List.head(\"hi\")");
    assert!(
        err.contains("List") || err.contains("String"),
        "got: {}",
        err
    );
}

#[test]
fn list_concat_threads_element_type() {
    assert_eq!(infer("List.concat([1, 2], [3, 4])"), "List Int");
}

#[test]
fn list_concat_mismatched_elements_errors() {
    let err = infer_err("List.concat([1, 2], [\"a\", \"b\"])");
    assert!(
        err.contains("Int") || err.contains("String"),
        "got: {}",
        err
    );
}

#[test]
fn list_len_returns_number() {
    assert_eq!(infer("List.len([1, 2, 3])"), "Int");
}

#[test]
fn list_is_empty_returns_bool() {
    assert_eq!(infer("List.is_empty([1, 2, 3])"), "Bool");
}

#[test]
fn import_known_module_uses_registry() {
    // `Object = import "Object"` should make Object.get / Object.put typed.
    assert_eq!(
        infer(
            "M = import \"List\"
             M.len([1, 2, 3])"
        ),
        "Int"
    );
}

#[test]
fn import_unknown_module_is_open_object() {
    // Unknown imports fall back to fresh open object; any field access works.
    let ty = infer("(import \"./foo.ff\").bar");
    // Just needs to type-check (returns a fresh var).
    assert!(!ty.is_empty());
}

#[test]
fn json_parse_polymorphic_in_result() {
    // Json.parse : String -> a. Caller decides the result shape; the
    // inferred type is just a type variable.
    let ty = infer(
        "x = Json.parse(\"{}\")
         x",
    );
    assert!(ty.starts_with('t'), "expected a type variable, got: {}", ty);
}

#[test]
fn json_parse_constrained_by_use() {
    // When the result is forced into a numeric context, parse's `a` is
    // constrained to Int.
    assert_eq!(infer("Json.parse(\"42\") + 1"), "Int");
}

#[test]
fn io_stdout_returns_object() {
    let env = Scope::new();
    prelude::install(&env);

    // Persistent type-checker env, parallel to the runtime env. Built
    // once with the prelude schemes; assignments grow it across lines.
    let mut inferer = Inferer::new();

    // IO.stdout() returns an object — accessing fields on it should work.
    let ty = inferer.infer_program(&parse("Io.stdout").unwrap()).unwrap();
    let ty = format!("{}", ty);
    assert!(ty.contains("{") || ty.contains("|"), "got: {}", ty);
}
