//! The OpenSCAD syntax tree (#815). OpenSCAD is two languages woven together: an expression language of numbers,
//! booleans, strings, vectors and ranges, and a declarative language of *module calls* that build and combine geometry.
//! A whole file is a list of [`Stmt`]; evaluating it yields a tree of geometry (see `eval` and `geom`).

use std::rc::Rc;

/// A literal or computed value. Vectors double as points, matrices (vectors of vectors) and lists; `Range` is OpenSCAD's
/// `[start:end]` / `[start:step:end]`. `Undef` is the result of anything undefined, and poisons arithmetic to `Undef`.
#[derive(Clone, Debug)]
pub enum Value {
    Undef,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    Vec(Rc<Vec<Value>>),
    Range { start: f64, step: f64, end: f64 },
    /// a function held in a variable (`function(x) x + 1`), with the scope it closed over
    Func(Rc<Closure>),
}

/// A `function` literal or definition: its parameters (with optional defaults) and its body expression.
#[derive(Clone, Debug)]
pub struct Closure {
    pub params: Vec<Param>,
    pub body: Expr,
    /// variables captured where the function literal was written (empty for a top-level named function)
    pub captured: Vec<(Rc<str>, Value)>,
}

/// A parameter of a module or function: a name, and the default expression used when the call does not give it.
#[derive(Clone, Debug)]
pub struct Param {
    pub name: Rc<str>,
    pub default: Option<Expr>,
}

/// An argument at a call site: positional (`name` is `None`) or named (`f(x = 1)`).
#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<Rc<str>>,
    pub value: Expr,
}

/// A binary operator. `%` is modulo; `^` is power (right-associative in OpenSCAD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

/// A unary operator: `-x`, `+x`, `!x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Un {
    Neg,
    Pos,
    Not,
}

/// An expression.
#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Value),
    /// a variable or special variable (`$fn`); the name keeps its leading `$`
    Var(Rc<str>),
    Vector(Vec<Expr>),
    /// `[start : end]` or `[start : step : end]`
    RangeExpr { start: Box<Expr>, step: Option<Box<Expr>>, end: Box<Expr> },
    Unary(Un, Box<Expr>),
    Binary(Bin, Box<Expr>, Box<Expr>),
    /// `cond ? yes : no`
    Ternary { cond: Box<Expr>, yes: Box<Expr>, no: Box<Expr> },
    /// `v[i]` — index a vector/string, or `.x`/`.y`/`.z` (lowered to index 0/1/2)
    Index { on: Box<Expr>, at: Box<Expr> },
    /// a function call by name: `sin(x)`, `len(v)`, a user function, or a variable holding a function
    Call { name: Rc<str>, args: Vec<Arg> },
    /// calling the result of an expression: `f()(x)` or `(function(x) x)(2)`
    CallExpr { on: Box<Expr>, args: Vec<Arg> },
    /// `let(a = 1, b = 2) body` — bindings visible only inside `body`
    Let { binds: Vec<(Rc<str>, Expr)>, body: Box<Expr> },
    /// `function(params) body`
    Lambda { params: Vec<Param>, body: Box<Expr> },
    /// `[ for(...) ... ]`, `[ each v ]`, nested — a list built by comprehension
    ListComp(Box<Comp>),
    /// `assert(cond, msg) value` and `echo(...) value`: evaluate the side effect, then the trailing expression
    Assert { args: Vec<Arg>, body: Box<Expr> },
    Echo { args: Vec<Arg>, body: Box<Expr> },
}

/// The pieces a list comprehension is made of. A comprehension is a tree: generators (`for`, `let`, `if`, `each`) wrap an
/// element expression, and `for` may itself contain more generators.
#[derive(Clone, Debug)]
pub enum Comp {
    /// one element: the expression's value
    Elem(Expr),
    /// `each e`: splice every item of `e` in
    Each(Expr),
    /// `for(a = range, b = range) rest`
    For { binds: Vec<(Rc<str>, Expr)>, rest: Box<Comp> },
    /// C-style `for(init; cond; next) rest`
    CFor { init: Vec<(Rc<str>, Expr)>, cond: Expr, next: Vec<(Rc<str>, Expr)>, rest: Box<Comp> },
    /// `let(a = ...) rest`
    Let { binds: Vec<(Rc<str>, Expr)>, rest: Box<Comp> },
    /// `if(cond) rest` or `if(cond) rest else other`
    If { cond: Expr, then: Box<Comp>, otherwise: Option<Box<Comp>> },
    /// two comprehension parts side by side (`[ a, for(...) b ]`)
    Seq(Vec<Comp>),
}

/// A statement: the declarative layer. A file is a `Vec<Stmt>`; a module body is too.
#[derive(Clone, Debug)]
pub enum Stmt {
    /// `name = expr;` — a variable binding (OpenSCAD bindings are not ordered: the last one in a scope wins)
    Assign { name: Rc<str>, value: Expr },
    /// `module name(params) body`
    Module { name: Rc<str>, params: Vec<Param>, body: Rc<Vec<Stmt>> },
    /// `function name(params) = expr;`
    Function { name: Rc<str>, params: Vec<Param>, body: Expr },
    /// a module call that builds geometry, e.g. `translate([1,0,0]) cube(2);`, with its child statements
    Call { modifier: Modifier, name: Rc<str>, args: Vec<Arg>, children: Rc<Vec<Stmt>> },
    /// `if(cond) {...} else {...}` in the statement layer
    If { cond: Expr, then: Rc<Vec<Stmt>>, otherwise: Rc<Vec<Stmt>> },
    /// `for(a = range) {...}` in the statement layer
    For { binds: Vec<(Rc<str>, Expr)>, body: Rc<Vec<Stmt>> },
    /// C-style `for(init; cond; next) {...}`
    CFor { init: Vec<(Rc<str>, Expr)>, cond: Expr, next: Vec<(Rc<str>, Expr)>, body: Rc<Vec<Stmt>> },
    /// `let(a = ...) {...}`
    Let { binds: Vec<(Rc<str>, Expr)>, body: Rc<Vec<Stmt>> },
    /// `echo(...)` / `assert(...)` as a statement (side effect, no geometry)
    Echo(Vec<Arg>),
    Assert(Vec<Arg>),
    /// a lone `;`
    Empty,
}

/// The one-character modifier before a module call: `*` disable, `!` show only this, `#` highlight, `%` background
/// (drawn but not part of the result). Only `*` and `!` change the geometry; `#` and `%` are honoured as best as the
/// engine can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Modifier {
    #[default]
    None,
    Disable,
    ShowOnly,
    Highlight,
    Background,
}
