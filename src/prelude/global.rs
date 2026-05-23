use im::{HashMap, HashSet, Vector};
use std::sync::Arc;

use crate::interpreter::{RuntimeError, RuntimeResult, Value, ctx_of, type_name};
use crate::{members, native};

members! {
    "",
    "::" => native!(2, |_env, args| {
        match (args[0].clone(), args[1].clone()) {
            (v, Value::List(mut xs)) => {
                xs.push_front(v);
                Ok(Value::List(xs))
            }

            (Value::String(left), Value::String(right)) => {
                Ok(Value::String(format!("{}{}", left, right).into()))
            }
            // Char ↔ string: a string is a sequence of chars, so the natural
            // result of `'a' :: "bc"` is the string `"abc"`. Char :: Char
            // and String :: Char follow the same rule.
            (Value::Char(c), Value::String(s)) => {
                let mut buf = String::with_capacity(c.len_utf8() + s.len());
                buf.push(c);
                buf.push_str(&s);
                Ok(Value::String(buf.into()))
            }
            (Value::String(s), Value::Char(c)) => {
                let mut buf = String::with_capacity(s.len() + c.len_utf8());
                buf.push_str(&s);
                buf.push(c);
                Ok(Value::String(buf.into()))
            }
            (Value::Char(a), Value::Char(b)) => {
                let mut buf = String::with_capacity(a.len_utf8() + b.len_utf8());
                buf.push(a);
                buf.push(b);
                Ok(Value::String(buf.into()))
            }

            (v, Value::Set(mut xs)) => {
                xs.insert(v);
                Ok(Value::Set(xs))
            }
            (Value::List(kvs), Value::Object(mut xs)) => {
                if kvs.len() == 2 {
                    let (key, value) = (kvs[0].clone(), kvs[1].clone());
                    xs.insert(key, value);
                    Ok(Value::Object(xs))
                } else {
                    Err(RuntimeError::UnsupportedOperation(
                        "can only cons a 2-element list with an object".into(),
                    ))
                }
            }

            (left, right) => Err(RuntimeError::UnsupportedOperation(format!(
                "cannot cons {} with {}",
                left, right
            ))),
        }
    }),

    // ---- arithmetic --------------------------------------------------------
    // All arithmetic ops are number-only. String concatenation lives on `::`
    // (which already handles `string :: string`); `+` is reserved for numbers
    // so the operator stays type-clean.
    "+" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a+b)),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a+b)),
            _ => Err(RuntimeError::NativeTypeError {
                native: "+",
                expected: "float*float or int*int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),
    "-" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a-b)),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a-b)),
            _ => Err(RuntimeError::NativeTypeError {
                native: "-",
                expected: "float,float or int,int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),
    "*" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a*b)),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a*b)),
            _ => Err(RuntimeError::NativeTypeError {
                native: "*",
                expected: "float,float or int,int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),
    "/" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => {
                 if b!=&0 {
                    Ok(Value::Int(a/b))
                } else {
                    Err(RuntimeError::DivisionByZero)
                }
            },
            (Value::Float(a), Value::Float(b)) => {
                 if b!=&0f64  {
                    Ok(Value::Float(a/b))
                } else {
                    Err(RuntimeError::DivisionByZero)
                }
            },
            _ => Err(RuntimeError::NativeTypeError {
                native: "/",
                expected: "float,float or int,int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),
    "%" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => {
                 if b!=&0 {
                    Ok(Value::Int(a%b))
                } else {
                    Err(RuntimeError::ModuloByZero)
                }
            },
            (Value::Float(a), Value::Float(b)) => {
                 if b!=&0f64  {
                    Ok(Value::Float(a/b))
                } else {
                    Err(RuntimeError::ModuloByZero)
                }
            },
            _ => Err(RuntimeError::NativeTypeError {
                native: "%",
                expected: "float,float or int,int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),
    "**" => native!(2, |_env, args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.pow(*b as u32))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powi(*b as i32))),
            _ => Err(RuntimeError::NativeTypeError {
                native: "**",
                expected: "float,float or int,int",
                got: format!("{}, {}", type_name(&args[0]), type_name(&args[1])),
            })
        }
    }),

    // ---- equality / comparison --------------------------------------------
    "==" => native!(2, |_env, args| Ok(Value::Bool(args[0] == args[1]))),
    "!=" => native!(2, |_env, args| Ok(Value::Bool(args[0] != args[1]))),
    "<" => native!(2, |_env, args| ord_cmp("<", &args[0], &args[1], |o| o == std::cmp::Ordering::Less)),
    "<=" => native!(2, |_env, args| ord_cmp("<=", &args[0], &args[1], |o| o != std::cmp::Ordering::Greater)),
    ">" => native!(2, |_env, args| ord_cmp(">", &args[0], &args[1], |o| o == std::cmp::Ordering::Greater)),
    ">=" => native!(2, |_env, args| ord_cmp(">=", &args[0], &args[1], |o| o != std::cmp::Ordering::Less)),

    // ---- substring match --------------------------------------------------
    "~" => native!(2, |_env, args| {
        let (a, b) = str_pair("~", &args[0], &args[1])?;
        Ok(Value::Bool(a.contains(b.as_ref())))
    }),
    "!~" => native!(2, |_env, args| {
        let (a, b) = str_pair("!~", &args[0], &args[1])?;
        Ok(Value::Bool(!a.contains(b.as_ref())))
    }),
    print => native!(1, |env, args| {
        let s = &args[0].to_string();
        let ctx = ctx_of(env);
        if ctx.is_interactive {
            writeln!(ctx_of(env).out.lock().unwrap(), "{}", s)?;
        } else {
            write!(ctx_of(env).out.lock().unwrap(), "{}", s)?;
        }
        Ok(Value::Unit)
    }),
    println => native!(1, |env, args| {
        let s = &args[0].to_string();
        writeln!(ctx_of(env).out.lock().unwrap(), "{}", s)?;
        Ok(Value::Unit)
    }),
    "typeof" => native!(1, |_env, args| {
        Ok(Value::Atom(type_name(&args[0]).into()))
    }),
    panic => native!(1, |_env, args| {
        Err(RuntimeError::Panic(args[0].to_string()))
    }),
    default => native!(1, |_env, args| {
        Ok(match &args[0] {
            Value::Unit => Value::Unit,
            Value::Int(_) => Value::Int(0),
            Value::Float(_) => Value::Float(0f64),
            Value::String(_) => Value::String("".into()),
            Value::Char(_) => Value::Char('\0'),
            Value::Bool(_) => Value::Bool(false),
            Value::List(_) => Value::List(Vector::new()),
            Value::Object(_) => Value::Object(HashMap::new()),
            Value::Set(_) => Value::Set(HashSet::new()),
            Value::Range { .. } => Value::Range {
                start: 0,
                end: Some(0),
                inclusive: false,
            },
            // A lazy cons cell behaves like a list view; the natural empty is
            // just the empty list.
            Value::Cons { .. } => Value::List(Vector::new()),
            v @ Value::Atom(_)
            | v @ Value::Native { .. }
            | v @ Value::Function { .. }
            | v @ Value::Pid(_) => {
                let t = type_name(v);
                return Err(RuntimeError::UnsupportedOperation(format!(
                    "default is not supported for {},{},{}",
                    t, t, t
                )));
            }
        })
    }),
}

fn str_pair<'a>(
    native: &'static str,
    a: &'a Value,
    b: &'a Value,
) -> crate::interpreter::RuntimeResult<(&'a Arc<str>, &'a Arc<str>)> {
    let (av, bv) = (str(native, a)?, str(native, b)?);
    Ok((av, bv))
}
fn str<'a>(native: &'static str, x: &'a Value) -> RuntimeResult<&'a Arc<str>> {
    let Value::String(s) = x else {
        return Err(RuntimeError::NativeTypeError {
            native,
            expected: "string",
            got: type_name(x).into(),
        });
    };

    Ok(s)
}

// `<`, `<=`, `>`, `>=` work for numbers and strings; reject everything else
// with a type error mentioning the operator.
fn ord_cmp(
    native: &'static str,
    a: &Value,
    b: &Value,
    pick: impl Fn(std::cmp::Ordering) -> bool,
) -> crate::interpreter::RuntimeResult<Value> {
    let ordering = match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.total_cmp(y),
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::String(x), Value::String(y)) => x.cmp(y),
        _ => {
            return Err(RuntimeError::NativeTypeError {
                native,
                expected: "two numbers or two strings",
                got: type_name(a).into(),
            });
        }
    };
    Ok(Value::Bool(pick(ordering)))
}
