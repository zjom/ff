//! Type schemes for the built-in modules (`Object`, `List`, `String`, ...).
//!
//! Each module's scheme has a body of `Object { ...closed row of member
//! types... }`. The scheme's bound type/row variables cover every fresh
//! var used across all members, so that each access to a module field
//! gets its own polymorphic instantiation.
//!
//! Field types are exact where the runtime contract is clear (e.g.
//! `String.len : String -> Number`), and use polymorphic placeholders
//! when the runtime's return shape is dynamic (e.g. `Json.parse`).

use std::collections::BTreeMap;

use crate::types::type_ast::{Row, RowTail, RowVarId, Scheme, TyVarId, Type};

/// Constructs module schemes with locally-unique bound var IDs.
struct Builder {
    next_ty: u32,
    next_row: u32,
    ty_vars: Vec<TyVarId>,
    row_vars: Vec<RowVarId>,
}

impl Builder {
    fn new() -> Self {
        Builder {
            next_ty: 0,
            next_row: 0,
            ty_vars: Vec::new(),
            row_vars: Vec::new(),
        }
    }
    fn ty(&mut self) -> Type {
        let id = TyVarId(self.next_ty);
        self.next_ty += 1;
        self.ty_vars.push(id);
        Type::Var(id)
    }
    fn row(&mut self) -> RowVarId {
        let id = RowVarId(self.next_row);
        self.next_row += 1;
        self.row_vars.push(id);
        id
    }
    fn build(self, fields: BTreeMap<String, Type>) -> Scheme {
        Scheme {
            ty_vars: self.ty_vars,
            row_vars: self.row_vars,
            body: Type::Object(Row {
                fields,
                tail: RowTail::Closed,
            }),
        }
    }
}

fn arrow(a: Type, b: Type) -> Type {
    Type::Function(Box::new(a), Box::new(b))
}
fn list(t: Type) -> Type {
    Type::List(Box::new(t))
}
fn open_obj(rv: RowVarId) -> Type {
    Type::Object(Row {
        fields: BTreeMap::new(),
        tail: RowTail::Var(rv),
    })
}

/// All built-in module schemes, keyed by module name as it appears in
/// `import "X"`. The same set is also exposed as identifiers in the
/// prelude env (Object, List, String, IO, etc.).
pub fn module_schemes() -> Vec<(String, Scheme)> {
    vec![
        ("Object".to_string(), object_module()),
        ("List".to_string(), list_module()),
        ("String".to_string(), string_module()),
        ("Io".to_string(), io_module()),
        ("Json".to_string(), json_module()),
        ("Http".to_string(), http_module()),
        ("Env".to_string(), env_module()),
        ("Fs".to_string(), fs_module()),
        ("Actor".to_string(), actor_module()),
    ]
}

fn object_module() -> Scheme {
    // Object members operate on opaque Object values whose key/value
    // types aren't expressible in the row system (since Object also
    // covers non-atom-keyed maps at runtime). All members are
    // polymorphic in key and value type.
    let mut b = Builder::new();
    let mut f = BTreeMap::new();

    // get : ∀k v r. k -> Object{|r} -> v   (returns Unit if missing — lossy)
    {
        let k = b.ty();
        let v = b.ty();
        let r = b.row();
        f.insert("get".into(), arrow(k, arrow(open_obj(r), v)));
    }
    // put : ∀k v r. k -> v -> Object{|r} -> Object{|r}
    {
        let k = b.ty();
        let v = b.ty();
        let r = b.row();
        f.insert(
            "put".into(),
            arrow(k, arrow(v, arrow(open_obj(r), open_obj(r)))),
        );
    }
    // keys : ∀k r. Object{|r} -> List k
    {
        let k = b.ty();
        let r = b.row();
        f.insert("keys".into(), arrow(open_obj(r), list(k)));
    }
    // values : ∀v r. Object{|r} -> List v
    {
        let v = b.ty();
        let r = b.row();
        f.insert("values".into(), arrow(open_obj(r), list(v)));
    }
    b.build(f)
}

fn list_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();

    // force : ∀a. List a -> List a
    {
        let a = b.ty();
        f.insert("force".into(), arrow(list(a.clone()), list(a)));
    }
    // len : ∀a. List a -> Number
    {
        let a = b.ty();
        f.insert("len".into(), arrow(list(a), Type::Number));
    }
    // head : ∀a. List a -> a   (runtime returns Unit if empty — lossy)
    {
        let a = b.ty();
        f.insert("head".into(), arrow(list(a.clone()), a));
    }
    // tail : ∀a. List a -> List a   (runtime returns Unit if empty — lossy)
    {
        let a = b.ty();
        f.insert("tail".into(), arrow(list(a.clone()), list(a)));
    }
    // last : ∀a. List a -> a
    {
        let a = b.ty();
        f.insert("last".into(), arrow(list(a.clone()), a));
    }
    // nth : ∀a. Number -> List a -> a
    {
        let a = b.ty();
        f.insert(
            "nth".into(),
            arrow(Type::Number, arrow(list(a.clone()), a)),
        );
    }
    // is_empty : ∀a. List a -> Bool
    {
        let a = b.ty();
        f.insert("is_empty".into(), arrow(list(a), Type::Bool));
    }
    // contains : ∀a. a -> List a -> Bool
    {
        let a = b.ty();
        f.insert(
            "contains".into(),
            arrow(a.clone(), arrow(list(a), Type::Bool)),
        );
    }
    // index_of : ∀a. a -> List a -> Number   (Unit on miss — lossy)
    {
        let a = b.ty();
        f.insert(
            "index_of".into(),
            arrow(a.clone(), arrow(list(a), Type::Number)),
        );
    }
    // reverse : ∀a. List a -> List a
    {
        let a = b.ty();
        f.insert("reverse".into(), arrow(list(a.clone()), list(a)));
    }
    // concat : ∀a. List a -> List a -> List a
    {
        let a = b.ty();
        f.insert(
            "concat".into(),
            arrow(list(a.clone()), arrow(list(a.clone()), list(a))),
        );
    }
    // flatten : ∀a. List (List a) -> List a
    {
        let a = b.ty();
        f.insert("flatten".into(), arrow(list(list(a.clone())), list(a)));
    }
    // zip : ∀a b c. List a -> List b -> List c
    // (precise type would need tuples; caller's destructuring drives c)
    {
        let a = b.ty();
        let bb = b.ty();
        let c = b.ty();
        f.insert("zip".into(), arrow(list(a), arrow(list(bb), list(c))));
    }
    // drop : ∀a. Number -> List a -> List a
    {
        let a = b.ty();
        f.insert(
            "drop".into(),
            arrow(Type::Number, arrow(list(a.clone()), list(a))),
        );
    }
    // take : ∀a. Number -> List a -> List a
    {
        let a = b.ty();
        f.insert(
            "take".into(),
            arrow(Type::Number, arrow(list(a.clone()), list(a))),
        );
    }
    b.build(f)
}

fn string_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();

    // of : ∀a. a -> String
    {
        let a = b.ty();
        f.insert("of".into(), arrow(a, Type::String));
    }
    // format : ∀a. String -> List a -> String
    {
        let a = b.ty();
        f.insert(
            "format".into(),
            arrow(Type::String, arrow(list(a), Type::String)),
        );
    }
    f.insert("len".into(), arrow(Type::String, Type::Number));
    f.insert("upper".into(), arrow(Type::String, Type::String));
    f.insert("lower".into(), arrow(Type::String, Type::String));
    f.insert("trim".into(), arrow(Type::String, Type::String));
    f.insert("trim_start".into(), arrow(Type::String, Type::String));
    f.insert("trim_end".into(), arrow(Type::String, Type::String));
    f.insert(
        "contains".into(),
        arrow(Type::String, arrow(Type::String, Type::Bool)),
    );
    f.insert(
        "starts_with".into(),
        arrow(Type::String, arrow(Type::String, Type::Bool)),
    );
    f.insert(
        "ends_with".into(),
        arrow(Type::String, arrow(Type::String, Type::Bool)),
    );
    f.insert(
        "replace".into(),
        arrow(
            Type::String,
            arrow(Type::String, arrow(Type::String, Type::String)),
        ),
    );
    f.insert(
        "split".into(),
        arrow(Type::String, arrow(Type::String, list(Type::String))),
    );
    f.insert(
        "split_at".into(),
        arrow(Type::Number, arrow(Type::String, list(Type::String))),
    );
    f.insert(
        "lines".into(),
        arrow(Type::String, list(Type::String)),
    );
    f.insert(
        "join".into(),
        arrow(Type::String, arrow(list(Type::String), Type::String)),
    );
    f.insert(
        "chars".into(),
        arrow(Type::String, list(Type::Char)),
    );
    // from_chars accepts list of chars / cons-spine / string — loosely typed
    {
        let a = b.ty();
        f.insert("from_chars".into(), arrow(a, Type::String));
    }
    f.insert(
        "repeat".into(),
        arrow(Type::Number, arrow(Type::String, Type::String)),
    );
    f.insert("reverse".into(), arrow(Type::String, Type::String));
    f.insert(
        "slice".into(),
        arrow(
            Type::Number,
            arrow(Type::Number, arrow(Type::String, Type::String)),
        ),
    );
    f.insert(
        "index_of".into(),
        arrow(Type::String, arrow(Type::String, Type::Number)),
    );
    // parse_int / parse_float return [:ok, n] | [:error, e] — lossy polymorphic
    {
        let a = b.ty();
        f.insert("parse_int".into(), arrow(Type::String, a));
    }
    {
        let a = b.ty();
        f.insert("parse_float".into(), arrow(Type::String, a));
    }
    b.build(f)
}

fn io_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // stdin/stdout/stderr : Unit -> Object{|r}  (returns a stream object)
    for name in ["stdin", "stdout", "stderr"] {
        let r = b.row();
        f.insert(name.into(), arrow(Type::Unit, open_obj(r)));
    }
    b.build(f)
}

fn json_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // parse : ∀a. String -> a   (returns [:ok, value] | [:error, e])
    {
        let a = b.ty();
        f.insert("parse".into(), arrow(Type::String, a));
    }
    // stringify : ∀a. a -> String
    {
        let a = b.ty();
        f.insert("stringify".into(), arrow(a, Type::String));
    }
    {
        let a = b.ty();
        f.insert("stringify_pretty".into(), arrow(a, Type::String));
    }
    b.build(f)
}

fn http_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // All requests return [:ok, response] | [:error, e] — lossy
    for name in ["get", "delete", "head"] {
        let a = b.ty();
        f.insert(name.into(), arrow(Type::String, a));
    }
    for name in ["post", "put", "patch"] {
        let a = b.ty();
        f.insert(
            name.into(),
            arrow(Type::String, arrow(Type::String, a)),
        );
    }
    // request : ∀opts a r. Object{|r} -> a   (caller passes an opts record)
    {
        let a = b.ty();
        let r = b.row();
        f.insert("request".into(), arrow(open_obj(r), a));
    }
    b.build(f)
}

fn env_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // args : Unit -> List String
    f.insert(
        "args".into(),
        arrow(Type::Unit, list(Type::String)),
    );
    // vars : Unit -> Object{|r}
    {
        let r = b.row();
        f.insert("vars".into(), arrow(Type::Unit, open_obj(r)));
    }
    // var : ∀a. String -> a   ([:ok, v] | [:error, e])
    {
        let a = b.ty();
        f.insert("var".into(), arrow(Type::String, a));
    }
    b.build(f)
}

fn fs_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // open : ∀r. String -> Object{|r}   (file handle object)
    {
        let r = b.row();
        f.insert("open".into(), arrow(Type::String, open_obj(r)));
    }
    // exists : ∀a. String -> a   ([:ok, bool] | [:error, e])
    {
        let a = b.ty();
        f.insert("exists".into(), arrow(Type::String, a));
    }
    // read_dir : ∀a. String -> a   ([:ok, stream] | [:error, e])
    {
        let a = b.ty();
        f.insert("read_dir".into(), arrow(Type::String, a));
    }
    b.build(f)
}

fn actor_module() -> Scheme {
    let mut b = Builder::new();
    let mut f = BTreeMap::new();
    // spawn : ∀a b. a -> b   ([:ok, pid] | [:error, str])
    {
        let a = b.ty();
        let bb = b.ty();
        f.insert("spawn".into(), arrow(a, bb));
    }
    // notify : ∀a. Pid -> a -> Unit
    {
        let a = b.ty();
        f.insert("notify".into(), arrow(Type::Pid, arrow(a, Type::Unit)));
    }
    // request : ∀a b. Pid -> a -> b   ([:ok, reply] | [:error, str/atom])
    {
        let a = b.ty();
        let bb = b.ty();
        f.insert("request".into(), arrow(Type::Pid, arrow(a, bb)));
    }
    // self : ∀a. Unit -> a   ([:ok, pid] | [:error, atom])
    {
        let a = b.ty();
        f.insert("self".into(), arrow(Type::Unit, a));
    }
    // alive : Pid -> Bool
    f.insert("alive".into(), arrow(Type::Pid, Type::Bool));
    // stop : Pid -> Unit
    f.insert("stop".into(), arrow(Type::Pid, Type::Unit));
    // run_until_idle : Unit -> Unit
    f.insert(
        "run_until_idle".into(),
        arrow(Type::Unit, Type::Unit),
    );
    b.build(f)
}

/// Look up a module scheme by name (used by `Expr::Import` inference).
pub fn lookup(name: &str) -> Option<Scheme> {
    for (k, scheme) in module_schemes() {
        if k == name {
            return Some(scheme);
        }
    }
    None
}
