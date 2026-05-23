mod common;
use common::{eval, eval_err, parse_err};

// ---- literals --------------------------------------------------------------

#[test]
fn char_literal_basic() {
    assert_eq!(eval("'a'"), "'a'");
    assert_eq!(eval("'Z'"), "'Z'");
    assert_eq!(eval("'1'"), "'1'");
    assert_eq!(eval("' '"), "' '");
}

#[test]
fn char_literal_utf8() {
    // Multi-byte codepoints are first-class.
    assert_eq!(eval("'é'"), "'é'");
    assert_eq!(eval("'漢'"), "'漢'");
}

#[test]
fn char_literal_escapes() {
    assert_eq!(eval(r"'\n'"), r"'\n'");
    assert_eq!(eval(r"'\t'"), r"'\t'");
    assert_eq!(eval(r"'\\'"), r"'\\'");
    assert_eq!(eval(r"'\''"), r"'\''");
}

#[test]
fn char_typeof_is_char() {
    assert_eq!(eval("typeof('a')"), ":char");
}

// ---- equality --------------------------------------------------------------

#[test]
fn char_equality() {
    assert_eq!(eval("'a' == 'a'"), "true");
    assert_eq!(eval("'a' == 'b'"), "false");
    // Chars and 1-char strings are distinct types.
    assert_eq!(eval(r#"'a' == "a""#), "false");
}

// ---- pattern matching ------------------------------------------------------

#[test]
fn char_pattern_literal_arm() {
    let src = r#"
        first_letter = match
          'a' -> :a,
          'b' -> :b,
          _   -> :other
        first_letter('a')
    "#;
    assert_eq!(eval(src), ":a");
}

#[test]
fn cons_on_string_yields_char_head() {
    assert_eq!(eval(r#"h :: _ = "hello"; h"#), "'h'");
}

#[test]
fn cons_pattern_with_char_literal_head() {
    let src = r#"
        starts_with_h = match
          'h' :: _ -> true,
          _        -> false
        starts_with_h("hello")
    "#;
    assert_eq!(eval(src), "true");
}

// ---- :: operator -----------------------------------------------------------

#[test]
fn cons_char_with_string_yields_string() {
    assert_eq!(eval(r#"'a' :: "bc""#), r#""abc""#);
}

#[test]
fn cons_string_with_char_yields_string() {
    assert_eq!(eval(r#""ab" :: 'c'"#), r#""abc""#);
}

#[test]
fn cons_char_with_char_yields_string() {
    assert_eq!(eval("'a' :: 'b'"), r#""ab""#);
}

#[test]
fn cons_char_with_list_yields_list() {
    assert_eq!(eval("'a' :: ['b', 'c']"), "['a', 'b', 'c']");
}

// ---- String.chars ----------------------------------------------------------

#[test]
fn string_chars_returns_chars() {
    let src = r#"
        String = import "String"
        String.chars("abc")
    "#;
    assert_eq!(eval(src), "['a', 'b', 'c']");
}

// ---- error paths -----------------------------------------------------------

#[test]
fn empty_char_literal_is_parse_error() {
    let _ = parse_err("''");
}

#[test]
fn multi_char_literal_is_parse_error() {
    let _ = parse_err("'ab'");
}

#[test]
fn char_int_arithmetic_is_type_error() {
    // `+` is number-only; chars don't auto-promote.
    let msg = eval_err("'a' + 1");
    assert!(msg.contains("int*int"), "got: {}", msg);
}
