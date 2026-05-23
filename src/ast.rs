#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub statements: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Assignment(Assignment),
    Export(ExportKind),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExportKind {
    All,
    Names(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    pub pattern: Pattern,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Unit,
    Float(f64),
    Int(i64),
    String(String),
    // `'c'` — a single UTF-8 character. Strings are sequences of these.
    Char(char),
    Bool(bool),
    // `:name` — Elixir-style atom. Self-evaluating; equal by name.
    Atom(String),
    Ident(String),
    List(Vec<Expr>),
    Object(Vec<(Expr, Expr)>),
    Set(Vec<Expr>),
    Function {
        param: Option<Pattern>,
        body: Box<Expr>,
    },
    If {
        cond: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Range {
        start: Box<Expr>,
        end: Option<Box<Expr>>,
        inclusive: bool,
    },
    Import(Box<Expr>),
    Scope(Vec<Statement>),
    Access {
        target: Box<Expr>,
        key: AccessKey,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Wildcard,
    Unit,
    Ident(String),
    Int(i64),
    Float(f64),
    String(String),
    Char(char),
    Bool(bool),
    Atom(String),
    List(Vec<PatternItem>),
    Object(Vec<(Expr, Pattern)>),
    Set(Vec<Pattern>),
    // `head ++ tail`. Type-polymorphic destructuring: splits off the first
    // element of any value the `++` operator can build (list, string, set,
    // yes). Right-associative — `a ++ b ++ rest` nests as `Cons(a, Cons(b, rest))`.
    Cons {
        head: Box<Pattern>,
        tail: Box<Pattern>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternItem {
    Pattern(Pattern),
    Rest(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessKey {
    Index(usize),
    // `object.foo` — atom-key lookup on objects.
    Name(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    // Only the three operators with non-strict semantics survive as dedicated
    // AST nodes. `&&` / `||` short-circuit on the lhs; `::` captures the rhs
    // as a thunk so recursive stdlib builders like `f(x) :: map(f, rest)`
    // don't force their tail until pattern-matched. Every other infix
    // operator (`+`, `-`, `==`, ...) is a regular variable bound in the
    // prelude — the parser desugars `a OP b` to `(OP)(a)(b)`.
    And,
    Or,
    Cons,
}
