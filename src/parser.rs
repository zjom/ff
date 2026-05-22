use crate::ast::*;
use anyhow::{Result, anyhow};
use lazy_static::lazy_static;
use pest::Parser;
use pest::iterators::Pair;
use pest::pratt_parser::{Assoc, Op, PrattParser};
use rug::{Integer, Rational};

#[derive(pest_derive::Parser)]
#[grammar = "ff.pest"]
pub struct FFParser;

lazy_static! {
    static ref PRATT: PrattParser<Rule> = PrattParser::new()
        .op(Op::infix(Rule::logical_or, Assoc::Left) | Op::infix(Rule::custom_op_or, Assoc::Left))
        .op(Op::infix(Rule::logical_and, Assoc::Left) | Op::infix(Rule::custom_op_and, Assoc::Left))
        .op(Op::infix(Rule::eq, Assoc::Left)
            | Op::infix(Rule::ne, Assoc::Left)
            | Op::infix(Rule::custom_op_comp, Assoc::Left))
        .op(Op::infix(Rule::lt, Assoc::Left)
            | Op::infix(Rule::le, Assoc::Left)
            | Op::infix(Rule::gt, Assoc::Left)
            | Op::infix(Rule::ge, Assoc::Left)
            | Op::infix(Rule::match_op, Assoc::Left)
            | Op::infix(Rule::not_match, Assoc::Left))
        .op(Op::infix(Rule::custom_op_cat, Assoc::Right) | Op::infix(Rule::cons_op, Assoc::Right))
        .op(Op::infix(Rule::add, Assoc::Left)
            | Op::infix(Rule::subtract, Assoc::Left)
            | Op::infix(Rule::custom_op_add, Assoc::Left))
        .op(Op::infix(Rule::multiply, Assoc::Left)
            | Op::infix(Rule::divide, Assoc::Left)
            | Op::infix(Rule::modulo, Assoc::Left)
            | Op::infix(Rule::custom_op_mult, Assoc::Left))
        .op(Op::infix(Rule::power, Assoc::Right) | Op::infix(Rule::custom_op_pow, Assoc::Right))
        .op(Op::prefix(Rule::neg) | Op::prefix(Rule::logical_not) | Op::prefix(Rule::custom_prefix))
        .op(Op::postfix(Rule::call_args)
            | Op::postfix(Rule::dot_access)
            | Op::postfix(Rule::juxt_arg));
}

pub fn parse(input: &str) -> Result<Program> {
    let mut pairs = FFParser::parse(Rule::program, input)?;
    let program = pairs.next().ok_or_else(|| anyhow!("empty parse tree"))?;
    build_program(program)
}

fn build_program(pair: Pair<Rule>) -> Result<Program> {
    let mut statements = Vec::new();
    for inner in pair.into_inner() {
        match inner.as_rule() {
            Rule::assignment => statements.push(Statement::Assignment(build_assignment(inner)?)),
            Rule::export_stmt => statements.push(Statement::Export(build_export(inner)?)),
            Rule::expr => statements.push(Statement::Expr(build_expr(inner)?)),
            Rule::EOI => {}
            r => return Err(anyhow!("unexpected rule in program: {:?}", r)),
        }
    }
    Ok(Program { statements })
}

fn build_export(pair: Pair<Rule>) -> Result<ExportKind> {
    let inner = pair
        .into_inner()
        .next()
        .ok_or_else(|| anyhow!("missing export form"))?;
    match inner.as_rule() {
        Rule::export_all => Ok(ExportKind::All),
        Rule::export_names => Ok(ExportKind::Names(
            inner
                .into_inner()
                .map(|p| {
                    let inner = p
                        .into_inner()
                        .next()
                        .ok_or_else(|| anyhow!("empty export name"))?;
                    Ok(match inner.as_rule() {
                        Rule::op_paren => inner
                            .into_inner()
                            .next()
                            .ok_or_else(|| anyhow!("empty op_paren"))?
                            .as_str()
                            .to_string(),
                        _ => inner.as_str().to_string(),
                    })
                })
                .collect::<Result<_>>()?,
        )),
        r => Err(anyhow!("unexpected export form: {:?}", r)),
    }
}

fn build_assignment(pair: Pair<Rule>) -> Result<Assignment> {
    let mut inner = pair.into_inner();
    let pattern = build_pattern(inner.next().ok_or_else(|| anyhow!("missing pattern"))?)?;
    let _assign = inner.next();
    let value = build_expr(inner.next().ok_or_else(|| anyhow!("missing value"))?)?;
    Ok(Assignment { pattern, value })
}

fn build_pattern(pair: Pair<Rule>) -> Result<Pattern> {
    match pair.as_rule() {
        Rule::pattern_cons => {
            // `cons_op` is non-silent (the Pratt parser needs to see it in
            // expression position); strip it here so we only fold the atoms.
            // Right-assoc: `a :: b :: rest` becomes Cons(a, Cons(b, rest)).
            let atoms: Vec<Pattern> = pair
                .into_inner()
                .filter(|p| p.as_rule() != Rule::cons_op)
                .map(build_pattern)
                .collect::<Result<_>>()?;
            let mut iter = atoms.into_iter().rev();
            let mut acc = iter.next().ok_or_else(|| anyhow!("empty pattern_cons"))?;
            for head in iter {
                acc = Pattern::Cons {
                    head: Box::new(head),
                    tail: Box::new(acc),
                };
            }
            Ok(acc)
        }
        Rule::wildcard => Ok(Pattern::Wildcard),
        Rule::ident => Ok(Pattern::Ident(pair.as_str().to_string())),
        Rule::number => Ok(Pattern::Number(parse_number(pair.as_str())?)),
        Rule::string => Ok(Pattern::String(unquote(pair.as_str()))),
        Rule::char => Ok(Pattern::Char(unquote_char(pair.as_str())?)),
        Rule::bool => Ok(Pattern::Bool(pair.as_str() == "true")),
        Rule::atom => Ok(Pattern::Atom(pair.as_str()[1..].to_string())),
        Rule::pattern_list => Ok(Pattern::List(
            pair.into_inner()
                .map(build_pattern_item)
                .collect::<Result<_>>()?,
        )),
        Rule::pattern_unit => Ok(Pattern::Unit),
        Rule::pattern_object => {
            let mut entries = Vec::new();
            for entry in pair.into_inner() {
                let mut inner = entry.into_inner();
                let first = inner.next().ok_or_else(|| anyhow!("empty object entry"))?;
                match first.as_rule() {
                    Rule::ident => {
                        // `{name}` shorthand desugars to `{:name: name}` —
                        // binds the matched value under the same identifier.
                        let name = first.as_str().to_string();
                        entries.push((Expr::Atom(name.clone()), Pattern::Ident(name)));
                    }
                    Rule::expr => {
                        let key = build_expr(first)?;
                        let val = build_pattern(
                            inner
                                .next()
                                .ok_or_else(|| anyhow!("missing Object value"))?,
                        )?;
                        entries.push((key, val));
                    }
                    r => return Err(anyhow!("unexpected object entry: {:?}", r)),
                }
            }
            Ok(Pattern::Object(entries))
        }
        Rule::pattern_set => Ok(Pattern::Set(
            pair.into_inner()
                .map(build_pattern)
                .collect::<Result<_>>()?,
        )),
        Rule::op_paren => {
            let name = pair
                .into_inner()
                .next()
                .ok_or_else(|| anyhow!("empty op_paren"))?;
            Ok(Pattern::Ident(name.as_str().to_string()))
        }
        r => Err(anyhow!("unexpected pattern rule: {:?}", r)),
    }
}

fn build_pattern_item(pair: Pair<Rule>) -> Result<PatternItem> {
    match pair.as_rule() {
        Rule::pattern_rest => {
            let name = pair.into_inner().next().map(|p| p.as_str().to_string());
            Ok(PatternItem::Rest(name))
        }
        _ => Ok(PatternItem::Pattern(build_pattern(pair)?)),
    }
}

fn build_expr(pair: Pair<Rule>) -> Result<Expr> {
    PRATT
        .map_primary(build_primary)
        .map_prefix(|op, rhs| {
            let unary = match op.as_rule() {
                Rule::neg => UnaryOp::Neg,
                Rule::logical_not => UnaryOp::Not,
                Rule::custom_prefix => {
                    return Ok(Expr::Call {
                        callee: Box::new(Expr::Ident(op.as_str().to_string())),
                        args: vec![rhs?],
                    });
                }
                r => return Err(anyhow!("unexpected prefix: {:?}", r)),
            };
            Ok(Expr::Unary {
                op: unary,
                operand: Box::new(rhs?),
            })
        })
        .map_postfix(|lhs, op| match op.as_rule() {
            Rule::call_args => {
                let args = op
                    .into_inner()
                    .map(build_expr)
                    .collect::<Result<Vec<_>>>()?;
                Ok(curry_call(lhs?, args))
            }
            Rule::dot_access => {
                let inner = op.into_inner().next().ok_or_else(|| anyhow!("empty dot"))?;
                let key = match inner.as_rule() {
                    Rule::dot_index => AccessKey::Index(inner.as_str().parse()?),
                    Rule::ident => AccessKey::Name(inner.as_str().to_string()),
                    r => return Err(anyhow!("unexpected dot key: {:?}", r)),
                };
                Ok(Expr::Access {
                    target: Box::new(lhs?),
                    key,
                })
            }
            Rule::juxt_arg => {
                let mut inner = op.into_inner();
                let primary = inner
                    .next()
                    .ok_or_else(|| anyhow!("empty juxt_arg"))?;
                let mut arg = build_primary(primary)?;
                for dot in inner {
                    let key_inner = dot
                        .into_inner()
                        .next()
                        .ok_or_else(|| anyhow!("empty dot"))?;
                    let key = match key_inner.as_rule() {
                        Rule::dot_index => AccessKey::Index(key_inner.as_str().parse()?),
                        Rule::ident => AccessKey::Name(key_inner.as_str().to_string()),
                        r => return Err(anyhow!("unexpected dot key: {:?}", r)),
                    };
                    arg = Expr::Access {
                        target: Box::new(arg),
                        key,
                    };
                }
                Ok(Expr::Call {
                    callee: Box::new(lhs?),
                    args: vec![arg],
                })
            }
            r => Err(anyhow!("unexpected postfix: {:?}", r)),
        })
        .map_infix(|lhs, op, rhs| {
            let binop = match op.as_rule() {
                Rule::logical_and => BinaryOp::And,
                Rule::logical_or => BinaryOp::Or,
                Rule::cons_op => BinaryOp::Cons,
                // Every other built-in infix operator is a regular variable
                // bound in the prelude: `a OP b` desugars to `(OP)(a)(b)`,
                // identical to how user-defined custom operators are handled.
                Rule::power
                | Rule::multiply
                | Rule::divide
                | Rule::modulo
                | Rule::add
                | Rule::subtract
                | Rule::eq
                | Rule::ne
                | Rule::lt
                | Rule::le
                | Rule::gt
                | Rule::ge
                | Rule::match_op
                | Rule::not_match
                | Rule::custom_op_pow
                | Rule::custom_op_mult
                | Rule::custom_op_add
                | Rule::custom_op_cat
                | Rule::custom_op_comp
                | Rule::custom_op_and
                | Rule::custom_op_or => {
                    let name = Expr::Ident(op.as_str().to_string());
                    return Ok(Expr::Call {
                        callee: Box::new(Expr::Call {
                            callee: Box::new(name),
                            args: vec![lhs?],
                        }),
                        args: vec![rhs?],
                    });
                }
                r => return Err(anyhow!("unexpected infix: {:?}", r)),
            };
            Ok(Expr::Binary {
                op: binop,
                lhs: Box::new(lhs?),
                rhs: Box::new(rhs?),
            })
        })
        .parse(pair.into_inner())
}

fn build_range(pair: Pair<Rule>) -> Result<Expr> {
    let kind = pair.as_rule();
    let mut inner = pair.into_inner();
    let start = build_expr(inner.next().ok_or_else(|| anyhow!("missing Range start"))?)?;
    match kind {
        Rule::range_open => Ok(Expr::Range {
            start: Box::new(start),
            end: None,
            inclusive: false,
        }),
        Rule::range_excl | Rule::range_incl => {
            let end = build_expr(inner.next().ok_or_else(|| anyhow!("missing Range end"))?)?;
            Ok(Expr::Range {
                start: Box::new(start),
                end: Some(Box::new(end)),
                inclusive: kind == Rule::range_incl,
            })
        }
        r => Err(anyhow!("unexpected Range form: {:?}", r)),
    }
}

fn build_primary(pair: Pair<Rule>) -> Result<Expr> {
    match pair.as_rule() {
        Rule::number => Ok(Expr::Number(parse_number(pair.as_str())?)),
        Rule::string => Ok(Expr::String(unquote(pair.as_str()))),
        Rule::char => Ok(Expr::Char(unquote_char(pair.as_str())?)),
        Rule::bool => Ok(Expr::Bool(pair.as_str() == "true")),
        Rule::atom => Ok(Expr::Atom(pair.as_str()[1..].to_string())),
        Rule::ident => Ok(Expr::Ident(pair.as_str().to_string())),
        Rule::op_paren => {
            let name = pair
                .into_inner()
                .next()
                .ok_or_else(|| anyhow!("empty op_paren"))?;
            Ok(Expr::Ident(name.as_str().to_string()))
        }
        Rule::list => {
            let mut inner = pair.into_inner().peekable();
            if let Some(first) = inner.peek()
                && matches!(
                    first.as_rule(),
                    Rule::range_incl | Rule::range_excl | Rule::range_open
                )
            {
                return build_range(inner.next().unwrap());
            }
            Ok(Expr::List(inner.map(build_expr).collect::<Result<_>>()?))
        }
        Rule::unit => Ok(Expr::Unit),
        Rule::object => {
            let mut entries = Vec::new();
            for entry in pair.into_inner() {
                let mut inner = entry.into_inner();
                let k = build_expr(inner.next().ok_or_else(|| anyhow!("missing Object key"))?)?;
                let v = build_expr(
                    inner
                        .next()
                        .ok_or_else(|| anyhow!("missing Object value"))?,
                )?;
                entries.push((k, v));
            }
            Ok(Expr::Object(entries))
        }
        Rule::set => Ok(Expr::Set(
            pair.into_inner().map(build_expr).collect::<Result<_>>()?,
        )),
        Rule::scope => {
            let stmts = pair
                .into_inner()
                .map(|p| match p.as_rule() {
                    Rule::assignment => Ok(Statement::Assignment(build_assignment(p)?)),
                    Rule::export_stmt => Ok(Statement::Export(build_export(p)?)),
                    Rule::expr => Ok(Statement::Expr(build_expr(p)?)),
                    r => Err(anyhow!("unexpected rule in scope: {:?}", r)),
                })
                .collect::<Result<_>>()?;
            Ok(Expr::Scope(stmts))
        }
        Rule::import_expr => {
            let path = pair
                .into_inner()
                .next()
                .ok_or_else(|| anyhow!("missing import path"))?;
            Ok(Expr::Import(Box::new(build_primary(path)?)))
        }
        Rule::function => {
            let mut inner = pair.into_inner();
            let params_pair = inner.next().ok_or_else(|| anyhow!("missing params"))?;
            let body_pair = inner.next().ok_or_else(|| anyhow!("missing body"))?;
            let params: Vec<Pattern> = params_pair
                .into_inner()
                .map(build_pattern)
                .collect::<Result<_>>()?;
            Ok(curry_function(params, build_expr(body_pair)?))
        }
        Rule::if_expr => {
            let mut inner = pair.into_inner();
            let cond = Box::new(build_expr(inner.next().unwrap())?);
            let then_branch = Box::new(build_expr(inner.next().unwrap())?);
            let else_branch = Box::new(build_expr(inner.next().unwrap())?);
            Ok(Expr::If {
                cond,
                then_branch,
                else_branch,
            })
        }
        Rule::match_expr => {
            let mut iter = pair.into_inner().peekable();
            let scrutinee_expr = if iter.peek().map(|p| p.as_rule()) == Some(Rule::expr) {
                Some(build_expr(iter.next().unwrap())?)
            } else {
                None
            };
            let arms = iter
                .map(|arm| {
                    let mut p = arm.into_inner();
                    let pattern = build_pattern(p.next().unwrap())?;
                    let mut next = p.next().unwrap();
                    let guard = if next.as_rule() == Rule::match_guard {
                        let g = build_expr(next.into_inner().next().unwrap())?;
                        next = p.next().unwrap();
                        Some(g)
                    } else {
                        None
                    };
                    let body = build_expr(next)?;
                    Ok(MatchArm {
                        pattern,
                        guard,
                        body,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            match scrutinee_expr {
                Some(s) => Ok(Expr::Match {
                    scrutinee: Box::new(s),
                    arms,
                }),
                None => {
                    // Match without a scrutinee desugars to a 1-arg function.
                    // `$match$` is not a valid user ident so it can't collide.
                    let param = "$match$".to_string();
                    Ok(Expr::Function {
                        params: vec![Pattern::Ident(param.clone())],
                        body: Box::new(Expr::Match {
                            scrutinee: Box::new(Expr::Ident(param)),
                            arms,
                        }),
                    })
                }
            }
        }
        Rule::expr => build_expr(pair),
        r => Err(anyhow!("unexpected primary: {:?}", r)),
    }
}

// Decode a single-quoted char literal — the grammar already restricts the body
// to either one Unicode codepoint or one backslash-escape, so we only need to
// translate the recognized escape sequences.
fn unquote_char(s: &str) -> Result<char> {
    let inner = &s[1..s.len() - 1];
    let mut chars = inner.chars();
    let first = chars
        .next()
        .ok_or_else(|| anyhow!("empty char literal"))?;
    let c = if first == '\\' {
        match chars.next() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('0') => '\0',
            Some('\\') => '\\',
            Some('\'') => '\'',
            Some('"') => '"',
            Some(other) => return Err(anyhow!("invalid char escape: \\{}", other)),
            None => return Err(anyhow!("dangling escape in char literal")),
        }
    } else {
        first
    };
    if chars.next().is_some() {
        return Err(anyhow!("char literal must contain exactly one character"));
    }
    Ok(c)
}

fn unquote(s: &str) -> String {
    let inner = &s[1..s.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

// The grammar guarantees `ASCII_DIGIT+ ("." ASCII_DIGIT*)?`, so the integer
// part is always present; the fractional part may be empty (e.g. "3.").
fn parse_number(s: &str) -> Result<Rational> {
    match s.find('.') {
        None => Ok(Rational::from(Integer::from_str_radix(s, 10)?)),
        Some(dot) => {
            let int_part = &s[..dot];
            let frac_part = &s[dot + 1..];
            let combined = format!("{}{}", int_part, frac_part);
            let num = Integer::from_str_radix(&combined, 10)?;
            let mut den = Integer::from(1);
            for _ in 0..frac_part.len() {
                den *= 10u32;
            }
            Ok(Rational::from((num, den)))
        }
    }
}

// Multi-param `(x, y, z) => body` desugars to `(x) => (y) => (z) => body`.
// Zero-param functions are preserved as-is.
fn curry_function(params: Vec<Pattern>, body: Expr) -> Expr {
    if params.len() <= 1 {
        return Expr::Function {
            params,
            body: Box::new(body),
        };
    }
    let mut acc = body;
    for p in params.into_iter().rev() {
        acc = Expr::Function {
            params: vec![p],
            body: Box::new(acc),
        };
    }
    acc
}

// Multi-arg `f(a, b, c)` desugars to `f(a)(b)(c)`. Zero-arg calls `f()`
// remain a single call so zero-param functions still fire.
fn curry_call(callee: Expr, args: Vec<Expr>) -> Expr {
    if args.is_empty() {
        return Expr::Call {
            callee: Box::new(callee),
            args,
        };
    }
    let mut acc = callee;
    for a in args {
        acc = Expr::Call {
            callee: Box::new(acc),
            args: vec![a],
        };
    }
    acc
}
