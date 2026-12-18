//! Evaluating an OpenSCAD syntax tree to geometry (#815). Two layers, woven together: expressions give [`Value`]s, and
//! statements (module calls) give [`Shape`]s. Variables are hoisted and last-wins within a scope (OpenSCAD's rule:
//! `a = b; b = 2;` makes `a` 2), evaluated lazily so order doesn't matter. A budget caps how much a script may do, so a
//! runaway loop or recursion stops with an error rather than hanging the app.

use super::ast::*;
use super::geom::{self, Shape};
use super::parser::parse;
use crate::csg::{Op, Poly};
use anyhow::{bail, Result};
use glam::{DMat4, DVec2, DVec3, DVec4};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// The result of running a script: the solid it built (ready for `csg::to_group`) and the lines it echoed.
pub struct Run {
    pub polys: Vec<Poly>,
    pub echoes: Vec<String>,
}

/// Parse and run `src`, with `overrides` replacing the values of top-level parameters (the Scripts sliders/fields).
pub fn run(src: &str, overrides: &serde_json::Map<String, serde_json::Value>) -> Result<Run> {
    let stmts = parse(src).map_err(|e| anyhow::anyhow!("@{}@{}", e.line, e.message))?;
    let stmts = Rc::new(stmts);
    let ctx = Ctx { echoes: RefCell::new(Vec::new()), budget: Cell::new(40_000_000), depth: Cell::new(0) };
    let root = Scope::build(&ctx, stmts.clone(), None);
    for (k, v) in overrides {
        if let Some(val) = json_to_value(v) {
            root.vars.borrow_mut().insert(Rc::from(k.as_str()), Binding::Done(val));
        }
    }
    let shape = eval_block(&ctx, &root, &stmts, &[])?;
    let polys = finalize(shape)?;
    Ok(Run { polys, echoes: ctx.echoes.into_inner() })
}

/// The run-wide state: the echo log, the work budget, and the current call depth.
struct Ctx {
    echoes: RefCell<Vec<String>>,
    budget: Cell<u64>,
    depth: Cell<usize>,
}

impl Ctx {
    fn spend(&self, n: u64) -> Result<()> {
        let left = self.budget.get().saturating_sub(n);
        self.budget.set(left);
        if left == 0 {
            bail!("this script is doing too much and was stopped");
        }
        Ok(())
    }
    fn enter(&self) -> Result<Depth<'_>> {
        let d = self.depth.get() + 1;
        if d > 2000 {
            bail!("this script calls too deeply and was stopped");
        }
        self.depth.set(d);
        Ok(Depth(self))
    }
}
struct Depth<'a>(&'a Ctx);
impl Drop for Depth<'_> {
    fn drop(&mut self) {
        self.0.depth.set(self.0.depth.get() - 1);
    }
}

// ---- scopes ----

enum Binding {
    Pending(Expr),
    Busy,
    Done(Value),
}

struct UserFn {
    params: Vec<Param>,
    body: Expr,
    def: RefCell<Weak<Scope>>,
}
struct UserMod {
    params: Vec<Param>,
    body: Rc<Vec<Stmt>>,
    def: RefCell<Weak<Scope>>,
}

struct Scope {
    vars: RefCell<HashMap<Rc<str>, Binding>>,
    funcs: HashMap<Rc<str>, Rc<UserFn>>,
    modules: HashMap<Rc<str>, Rc<UserMod>>,
    parent: Option<Rc<Scope>>,
}

impl Scope {
    /// Build a scope for a statement list: hoist its assignments (last wins), functions and modules, then point the
    /// functions and modules back at this scope so they close over it.
    fn build(_ctx: &Ctx, stmts: Rc<Vec<Stmt>>, parent: Option<Rc<Scope>>) -> Rc<Scope> {
        let mut vars: HashMap<Rc<str>, Binding> = HashMap::new();
        let mut funcs: HashMap<Rc<str>, Rc<UserFn>> = HashMap::new();
        let mut modules: HashMap<Rc<str>, Rc<UserMod>> = HashMap::new();
        for s in stmts.iter() {
            match s {
                Stmt::Assign { name, value } => {
                    vars.insert(name.clone(), Binding::Pending(value.clone()));
                }
                Stmt::Function { name, params, body } => {
                    funcs.insert(name.clone(), Rc::new(UserFn { params: params.clone(), body: body.clone(), def: RefCell::new(Weak::new()) }));
                }
                Stmt::Module { name, params, body } => {
                    modules.insert(name.clone(), Rc::new(UserMod { params: params.clone(), body: body.clone(), def: RefCell::new(Weak::new()) }));
                }
                _ => {}
            }
        }
        if parent.is_none() {
            seed_specials(&mut vars);
        }
        let scope = Rc::new(Scope { vars: RefCell::new(vars), funcs, modules, parent });
        let weak = Rc::downgrade(&scope);
        for f in scope.funcs.values() {
            *f.def.borrow_mut() = weak.clone();
        }
        for m in scope.modules.values() {
            *m.def.borrow_mut() = weak.clone();
        }
        scope
    }

    /// A scope with nothing hoisted (for call frames, `let` and `for`), so bindings are added one at a time.
    fn child(parent: Rc<Scope>) -> Rc<Scope> {
        Rc::new(Scope { vars: RefCell::new(HashMap::new()), funcs: HashMap::new(), modules: HashMap::new(), parent: Some(parent) })
    }

    fn set(&self, name: Rc<str>, v: Value) {
        self.vars.borrow_mut().insert(name, Binding::Done(v));
    }

    /// The value of `name`, walking out through enclosing scopes; a lazy binding is evaluated on first use (a cycle
    /// resolves to `undef`), an unknown name is `undef`.
    fn get(self: &Rc<Self>, ctx: &Ctx, name: &str) -> Result<Value> {
        let pending = {
            let vars = self.vars.borrow();
            match vars.get(name) {
                Some(Binding::Done(v)) => return Ok(v.clone()),
                Some(Binding::Busy) => return Ok(Value::Undef),
                Some(Binding::Pending(_)) => true,
                None => false,
            }
        };
        if pending {
            let expr = {
                let mut vars = self.vars.borrow_mut();
                let b = vars.insert(name.into(), Binding::Busy);
                match b {
                    Some(Binding::Pending(e)) => e,
                    _ => return Ok(Value::Undef),
                }
            };
            let v = eval_expr(ctx, self, &expr)?;
            self.vars.borrow_mut().insert(name.into(), Binding::Done(v.clone()));
            return Ok(v);
        }
        match &self.parent {
            Some(p) => p.get(ctx, name),
            None => Ok(Value::Undef),
        }
    }

    fn find_fn(&self, name: &str) -> Option<Rc<UserFn>> {
        self.funcs.get(name).cloned().or_else(|| self.parent.as_ref().and_then(|p| p.find_fn(name)))
    }
    fn find_mod(&self, name: &str) -> Option<Rc<UserMod>> {
        self.modules.get(name).cloned().or_else(|| self.parent.as_ref().and_then(|p| p.find_mod(name)))
    }
}

fn seed_specials(vars: &mut HashMap<Rc<str>, Binding>) {
    for (k, v) in [("$fn", 0.0), ("$fa", 12.0), ("$fs", 2.0), ("$t", 0.0), ("$children", 0.0)] {
        vars.entry(Rc::from(k)).or_insert(Binding::Done(Value::Num(v)));
    }
    vars.entry(Rc::from("$preview")).or_insert(Binding::Done(Value::Bool(true)));
    vars.entry(Rc::from("PI")).or_insert(Binding::Done(Value::Num(std::f64::consts::PI)));
}

// ---- values ----

fn truthy(v: &Value) -> bool {
    match v {
        Value::Undef => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::Vec(v) => !v.is_empty(),
        Value::Range { .. } | Value::Func(_) => true,
    }
}

fn as_num(v: &Value) -> Option<f64> {
    match v {
        Value::Num(n) => Some(*n),
        _ => None,
    }
}

fn to_vec3(v: &Value, fill: f64) -> Option<DVec3> {
    match v {
        Value::Num(n) => Some(DVec3::splat(*n)),
        Value::Vec(items) => {
            let g = |i: usize| items.get(i).and_then(as_num).unwrap_or(fill);
            Some(DVec3::new(g(0), g(1), g(2)))
        }
        _ => None,
    }
}

fn to_vec2(v: &Value) -> Option<DVec2> {
    match v {
        Value::Num(n) => Some(DVec2::splat(*n)),
        Value::Vec(items) => {
            let g = |i: usize| items.get(i).and_then(as_num).unwrap_or(0.0);
            Some(DVec2::new(g(0), g(1)))
        }
        _ => None,
    }
}

/// OpenSCAD's text form of a value (for `str()` and `echo`).
fn show(v: &Value) -> String {
    match v {
        Value::Undef => "undef".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => num_str(*n),
        Value::Str(s) => s.to_string(),
        Value::Range { start, step, end } => format!("[{} : {} : {}]", num_str(*start), num_str(*step), num_str(*end)),
        Value::Func(_) => "function(...)".into(),
        Value::Vec(items) => {
            let inner: Vec<String> = items.iter().map(show).collect();
            format!("[{}]", inner.join(", "))
        }
    }
}

fn num_str(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if !n.is_finite() {
        return if n.is_nan() { "nan".into() } else if n > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    let s = format!("{n:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn json_to_value(j: &serde_json::Value) -> Option<Value> {
    match j {
        serde_json::Value::Bool(b) => Some(Value::Bool(*b)),
        serde_json::Value::Number(n) => n.as_f64().map(Value::Num),
        serde_json::Value::String(s) => Some(Value::Str(Rc::from(s.as_str()))),
        serde_json::Value::Array(a) => {
            let items: Option<Vec<Value>> = a.iter().map(json_to_value).collect();
            items.map(|v| Value::Vec(Rc::new(v)))
        }
        _ => None,
    }
}

// ---- expression evaluation ----

fn eval_expr(ctx: &Ctx, scope: &Rc<Scope>, e: &Expr) -> Result<Value> {
    ctx.spend(1)?;
    match e {
        Expr::Lit(v) => Ok(v.clone()),
        Expr::Var(name) => scope.get(ctx, name),
        Expr::Vector(items) => {
            let vals: Result<Vec<Value>> = items.iter().map(|x| eval_expr(ctx, scope, x)).collect();
            Ok(Value::Vec(Rc::new(vals?)))
        }
        Expr::RangeExpr { start, step, end } => {
            let s = as_num(&eval_expr(ctx, scope, start)?).unwrap_or(0.0);
            let e2 = as_num(&eval_expr(ctx, scope, end)?).unwrap_or(0.0);
            let st = match step {
                Some(x) => as_num(&eval_expr(ctx, scope, x)?).unwrap_or(1.0),
                None => 1.0,
            };
            Ok(Value::Range { start: s, step: st, end: e2 })
        }
        Expr::Unary(op, x) => {
            let v = eval_expr(ctx, scope, x)?;
            Ok(match op {
                Un::Not => Value::Bool(!truthy(&v)),
                Un::Pos => v,
                Un::Neg => match v {
                    Value::Num(n) => Value::Num(-n),
                    Value::Vec(items) => Value::Vec(Rc::new(items.iter().map(|x| if let Value::Num(n) = x { Value::Num(-n) } else { Value::Undef }).collect())),
                    _ => Value::Undef,
                },
            })
        }
        Expr::Binary(op, a, b) => eval_binary(ctx, scope, *op, a, b),
        Expr::Ternary { cond, yes, no } => {
            if truthy(&eval_expr(ctx, scope, cond)?) {
                eval_expr(ctx, scope, yes)
            } else {
                eval_expr(ctx, scope, no)
            }
        }
        Expr::Index { on, at } => {
            let base = eval_expr(ctx, scope, on)?;
            let idx = eval_expr(ctx, scope, at)?;
            Ok(index(&base, &idx))
        }
        Expr::Call { name, args } => eval_call(ctx, scope, name, args),
        Expr::CallExpr { on, args } => {
            let f = eval_expr(ctx, scope, on)?;
            match f {
                Value::Func(c) => call_closure(ctx, scope, &c, args),
                _ => bail!("that value can't be called like a function"),
            }
        }
        Expr::Let { binds, body } => {
            let inner = bind_sequential(ctx, scope, binds)?;
            eval_expr(ctx, &inner, body)
        }
        Expr::Lambda { params, body } => {
            let captured = capture_free(ctx, scope, body, params)?;
            Ok(Value::Func(Rc::new(Closure { params: params.clone(), body: (**body).clone(), captured })))
        }
        Expr::ListComp(c) => {
            let mut out = Vec::new();
            run_comp(ctx, scope, c, &mut out)?;
            Ok(Value::Vec(Rc::new(out)))
        }
        Expr::Assert { args, body } => {
            do_assert(ctx, scope, args)?;
            eval_expr(ctx, scope, body)
        }
        Expr::Echo { args, body } => {
            do_echo(ctx, scope, args)?;
            eval_expr(ctx, scope, body)
        }
    }
}

fn eval_binary(ctx: &Ctx, scope: &Rc<Scope>, op: Bin, a: &Expr, b: &Expr) -> Result<Value> {
    // short-circuit logicals
    if op == Bin::And {
        return Ok(Value::Bool(truthy(&eval_expr(ctx, scope, a)?) && truthy(&eval_expr(ctx, scope, b)?)));
    }
    if op == Bin::Or {
        return Ok(Value::Bool(truthy(&eval_expr(ctx, scope, a)?) || truthy(&eval_expr(ctx, scope, b)?)));
    }
    let x = eval_expr(ctx, scope, a)?;
    let y = eval_expr(ctx, scope, b)?;
    Ok(match op {
        Bin::Eq => Value::Bool(equal(&x, &y)),
        Bin::Ne => Value::Bool(!equal(&x, &y)),
        Bin::Lt | Bin::Le | Bin::Gt | Bin::Ge => {
            match (as_num(&x), as_num(&y)) {
                (Some(l), Some(r)) => Value::Bool(match op {
                    Bin::Lt => l < r,
                    Bin::Le => l <= r,
                    Bin::Gt => l > r,
                    _ => l >= r,
                }),
                _ => Value::Undef,
            }
        }
        Bin::Add => numeric(&x, &y, |l, r| l + r).unwrap_or_else(|| concat_or_undef(&x, &y)),
        Bin::Sub => numeric(&x, &y, |l, r| l - r).unwrap_or(Value::Undef),
        Bin::Mul => mul(&x, &y),
        Bin::Div => div(&x, &y),
        Bin::Mod => match (as_num(&x), as_num(&y)) {
            (Some(l), Some(r)) => Value::Num(l % r),
            _ => Value::Undef,
        },
        Bin::Pow => match (as_num(&x), as_num(&y)) {
            (Some(l), Some(r)) => Value::Num(l.powf(r)),
            _ => Value::Undef,
        },
        Bin::And | Bin::Or => unreachable!(),
    })
}

/// Element-wise numeric op for two numbers or two equal-length vectors.
fn numeric(x: &Value, y: &Value, f: impl Fn(f64, f64) -> f64 + Copy) -> Option<Value> {
    match (x, y) {
        (Value::Num(l), Value::Num(r)) => Some(Value::Num(f(*l, *r))),
        (Value::Vec(l), Value::Vec(r)) if l.len() == r.len() => {
            let items: Option<Vec<Value>> = l.iter().zip(r.iter()).map(|(a, b)| numeric(a, b, f)).collect();
            items.map(|v| Value::Vec(Rc::new(v)))
        }
        _ => None,
    }
}

fn concat_or_undef(_x: &Value, _y: &Value) -> Value {
    Value::Undef
}

fn mul(x: &Value, y: &Value) -> Value {
    match (x, y) {
        (Value::Num(l), Value::Num(r)) => Value::Num(l * r),
        (Value::Num(s), Value::Vec(v)) | (Value::Vec(v), Value::Num(s)) => {
            Value::Vec(Rc::new(v.iter().map(|a| if let Value::Num(n) = a { Value::Num(n * s) } else { Value::Undef }).collect()))
        }
        (Value::Vec(l), Value::Vec(r)) if l.len() == r.len() => {
            // dot product when both are numeric vectors
            let mut sum = 0.0;
            for (a, b) in l.iter().zip(r.iter()) {
                match (as_num(a), as_num(b)) {
                    (Some(p), Some(q)) => sum += p * q,
                    _ => return Value::Undef,
                }
            }
            Value::Num(sum)
        }
        _ => Value::Undef,
    }
}

fn div(x: &Value, y: &Value) -> Value {
    match (x, y) {
        (Value::Num(l), Value::Num(r)) => Value::Num(l / r),
        (Value::Vec(v), Value::Num(s)) => Value::Vec(Rc::new(v.iter().map(|a| if let Value::Num(n) = a { Value::Num(n / s) } else { Value::Undef }).collect())),
        _ => Value::Undef,
    }
}

fn equal(x: &Value, y: &Value) -> bool {
    match (x, y) {
        (Value::Undef, Value::Undef) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Num(a), Value::Num(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Vec(a), Value::Vec(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(p, q)| equal(p, q)),
        _ => false,
    }
}

fn index(base: &Value, idx: &Value) -> Value {
    match base {
        Value::Vec(items) => match as_num(idx) {
            Some(n) if n >= 0.0 => items.get(n as usize).cloned().unwrap_or(Value::Undef),
            _ => Value::Undef,
        },
        Value::Str(s) => match as_num(idx) {
            Some(n) if n >= 0.0 => s.chars().nth(n as usize).map(|c| Value::Str(Rc::from(c.to_string().as_str()))).unwrap_or(Value::Undef),
            _ => Value::Undef,
        },
        _ => Value::Undef,
    }
}

/// `let`/`for` bindings in order, each visible to the next, over a fresh child scope.
fn bind_sequential(ctx: &Ctx, scope: &Rc<Scope>, binds: &[(Rc<str>, Expr)]) -> Result<Rc<Scope>> {
    let inner = Scope::child(scope.clone());
    for (name, e) in binds {
        let v = eval_expr(ctx, &inner, e)?;
        inner.set(name.clone(), v);
    }
    Ok(inner)
}

/// Snapshot the variables a lambda body uses that aren't its own parameters, so the function value can be called later.
fn capture_free(ctx: &Ctx, scope: &Rc<Scope>, body: &Expr, params: &[Param]) -> Result<Vec<(Rc<str>, Value)>> {
    let mut names = Vec::new();
    collect_vars(body, &mut names);
    let own: Vec<&str> = params.iter().map(|p| p.name.as_ref()).collect();
    let mut out = Vec::new();
    for n in names {
        if own.contains(&n.as_ref()) || out.iter().any(|(k, _): &(Rc<str>, Value)| *k == n) {
            continue;
        }
        let v = scope.get(ctx, &n)?;
        if !matches!(v, Value::Undef) {
            out.push((n, v));
        }
    }
    Ok(out)
}

fn collect_vars(e: &Expr, out: &mut Vec<Rc<str>>) {
    match e {
        Expr::Var(n) => out.push(n.clone()),
        Expr::Lit(_) => {}
        Expr::Vector(xs) => xs.iter().for_each(|x| collect_vars(x, out)),
        Expr::RangeExpr { start, step, end } => {
            collect_vars(start, out);
            if let Some(s) = step {
                collect_vars(s, out);
            }
            collect_vars(end, out);
        }
        Expr::Unary(_, x) => collect_vars(x, out),
        Expr::Binary(_, a, b) => {
            collect_vars(a, out);
            collect_vars(b, out);
        }
        Expr::Ternary { cond, yes, no } => {
            collect_vars(cond, out);
            collect_vars(yes, out);
            collect_vars(no, out);
        }
        Expr::Index { on, at } => {
            collect_vars(on, out);
            collect_vars(at, out);
        }
        Expr::Call { args, .. } | Expr::CallExpr { args, .. } => args.iter().for_each(|a| collect_vars(&a.value, out)),
        Expr::Let { binds, body } => {
            binds.iter().for_each(|(_, e)| collect_vars(e, out));
            collect_vars(body, out);
        }
        Expr::Lambda { body, .. } => collect_vars(body, out),
        Expr::ListComp(_) => {}
        Expr::Assert { args, body } | Expr::Echo { args, body } => {
            args.iter().for_each(|a| collect_vars(&a.value, out));
            collect_vars(body, out);
        }
    }
}

// ---- function calls ----

fn eval_call(ctx: &Ctx, scope: &Rc<Scope>, name: &str, args: &[Arg]) -> Result<Value> {
    if let Some(f) = scope.find_fn(name) {
        let _d = ctx.enter()?;
        let def = f.def.borrow().upgrade().unwrap_or_else(|| scope.clone());
        let frame = Scope::child(def);
        apply_args(ctx, scope, &frame, &f.params, args)?;
        return eval_expr(ctx, &frame, &f.body);
    }
    if let Some(v) = builtin_fn(ctx, scope, name, args)? {
        return Ok(v);
    }
    // a variable holding a function value?
    if let Value::Func(c) = scope.get(ctx, name)? {
        return call_closure(ctx, scope, &c, args);
    }
    bail!("there is no function called {name}")
}

fn call_closure(ctx: &Ctx, scope: &Rc<Scope>, c: &Closure, args: &[Arg]) -> Result<Value> {
    let _d = ctx.enter()?;
    // a closure sees its captured variables; named functions resolve against the current scope's roots
    let base = Scope::child(scope.clone());
    for (k, v) in &c.captured {
        base.set(k.clone(), v.clone());
    }
    let frame = Scope::child(base);
    apply_args(ctx, scope, &frame, &c.params, args)?;
    eval_expr(ctx, &frame, &c.body)
}

/// Evaluate call arguments in the caller's scope and bind them to `params` in `frame` (positional first, named override,
/// then defaults — defaults may use earlier parameters).
fn apply_args(ctx: &Ctx, caller: &Rc<Scope>, frame: &Rc<Scope>, params: &[Param], args: &[Arg]) -> Result<()> {
    let mut positional = Vec::new();
    let mut named: HashMap<Rc<str>, Value> = HashMap::new();
    for a in args {
        let v = eval_expr(ctx, caller, &a.value)?;
        match &a.name {
            Some(n) => {
                named.insert(n.clone(), v);
            }
            None => positional.push(v),
        }
    }
    for (i, p) in params.iter().enumerate() {
        let v = if let Some(v) = named.remove(&p.name) {
            v
        } else if let Some(v) = positional.get(i) {
            v.clone()
        } else if let Some(d) = &p.default {
            eval_expr(ctx, frame, d)?
        } else {
            Value::Undef
        };
        frame.set(p.name.clone(), v);
    }
    Ok(())
}

// ---- list comprehensions ----

fn run_comp(ctx: &Ctx, scope: &Rc<Scope>, c: &Comp, out: &mut Vec<Value>) -> Result<()> {
    ctx.spend(1)?;
    match c {
        Comp::Elem(e) => out.push(eval_expr(ctx, scope, e)?),
        Comp::Each(e) => match eval_expr(ctx, scope, e)? {
            Value::Vec(items) => out.extend(items.iter().cloned()),
            Value::Range { start, step, end } => each_range(ctx, start, step, end, |v| out.push(v))?,
            other => out.push(other),
        },
        Comp::Seq(parts) => {
            for p in parts {
                run_comp(ctx, scope, p, out)?;
            }
        }
        Comp::If { cond, then, otherwise } => {
            if truthy(&eval_expr(ctx, scope, cond)?) {
                run_comp(ctx, scope, then, out)?;
            } else if let Some(o) = otherwise {
                run_comp(ctx, scope, o, out)?;
            }
        }
        Comp::Let { binds, rest } => {
            let inner = bind_sequential(ctx, scope, binds)?;
            run_comp(ctx, &inner, rest, out)?;
        }
        Comp::For { binds, rest } => {
            for_product(ctx, scope, binds, &mut |s| run_comp(ctx, s, rest, out))?;
        }
        Comp::CFor { init, cond, next, rest } => {
            c_for(ctx, scope, init, cond, next, &mut |s| run_comp(ctx, s, rest, out))?;
        }
    }
    Ok(())
}

fn each_range(ctx: &Ctx, start: f64, step: f64, end: f64, mut f: impl FnMut(Value)) -> Result<()> {
    for v in range_values(start, step, end) {
        ctx.spend(1)?;
        f(Value::Num(v));
    }
    Ok(())
}

/// The values a `[start:step:end]` range takes, capped so a huge or degenerate range can't fill memory.
fn range_values(start: f64, step: f64, end: f64) -> Vec<f64> {
    let mut out = Vec::new();
    if step == 0.0 || !step.is_finite() || !start.is_finite() || !end.is_finite() {
        return out;
    }
    let count = ((end - start) / step).floor();
    if count < 0.0 {
        return out;
    }
    let n = (count as usize).min(10_000_000);
    for i in 0..=n {
        out.push(start + step * i as f64);
    }
    out
}

/// Nested `for` over several bindings: the cartesian product, each combination offered to `f`.
fn for_product(ctx: &Ctx, scope: &Rc<Scope>, binds: &[(Rc<str>, Expr)], f: &mut dyn FnMut(&Rc<Scope>) -> Result<()>) -> Result<()> {
    fn go(ctx: &Ctx, scope: &Rc<Scope>, binds: &[(Rc<str>, Expr)], i: usize, f: &mut dyn FnMut(&Rc<Scope>) -> Result<()>) -> Result<()> {
        if i == binds.len() {
            return f(scope);
        }
        let (name, e) = &binds[i];
        let v = eval_expr(ctx, scope, e)?;
        let values: Vec<Value> = match v {
            Value::Range { start, step, end } => range_values(start, step, end).into_iter().map(Value::Num).collect(),
            Value::Vec(items) => items.iter().cloned().collect(),
            other => vec![other],
        };
        for val in values {
            ctx.spend(1)?;
            let inner = Scope::child(scope.clone());
            inner.set(name.clone(), val);
            go(ctx, &inner, binds, i + 1, f)?;
        }
        Ok(())
    }
    go(ctx, scope, binds, 0, f)
}

fn c_for(ctx: &Ctx, scope: &Rc<Scope>, init: &[(Rc<str>, Expr)], cond: &Expr, next: &[(Rc<str>, Expr)], f: &mut dyn FnMut(&Rc<Scope>) -> Result<()>) -> Result<()> {
    let mut cur = bind_sequential(ctx, scope, init)?;
    let mut guard = 0u64;
    while truthy(&eval_expr(ctx, &cur, cond)?) {
        ctx.spend(1)?;
        guard += 1;
        if guard > 10_000_000 {
            bail!("a for loop ran too many times and was stopped");
        }
        f(&cur)?;
        // next: evaluate updates against the current scope, then rebind in a fresh child
        let updates: Result<Vec<(Rc<str>, Value)>> = next.iter().map(|(n, e)| Ok((n.clone(), eval_expr(ctx, &cur, e)?))).collect();
        let fresh = Scope::child(scope.clone());
        // carry the loop variables forward
        for (n, _) in init {
            fresh.set(n.clone(), cur.get(ctx, n)?);
        }
        for (n, v) in updates? {
            fresh.set(n, v);
        }
        cur = fresh;
    }
    Ok(())
}

// ---- builtin functions ----

fn builtin_fn(ctx: &Ctx, scope: &Rc<Scope>, name: &str, args: &[Arg]) -> Result<Option<Value>> {
    // all builtin function arguments are positional
    let mut vals = Vec::with_capacity(args.len());
    for a in args {
        vals.push(eval_expr(ctx, scope, &a.value)?);
    }
    let n0 = vals.first().and_then(as_num);
    let one = |f: fn(f64) -> f64| n0.map(|x| Value::Num(f(x))).unwrap_or(Value::Undef);
    let v = match name {
        "abs" => one(f64::abs),
        "sign" => one(f64::signum),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        "round" => one(f64::round),
        "sqrt" => one(f64::sqrt),
        "ln" => one(f64::ln),
        "exp" => one(f64::exp),
        "log" => one(f64::log10),
        "sin" => one(|x| x.to_radians().sin()),
        "cos" => one(|x| x.to_radians().cos()),
        "tan" => one(|x| x.to_radians().tan()),
        "asin" => one(|x| x.asin().to_degrees()),
        "acos" => one(|x| x.acos().to_degrees()),
        "atan" => one(|x| x.atan().to_degrees()),
        "atan2" => match (n0, vals.get(1).and_then(as_num)) {
            (Some(y), Some(x)) => Value::Num(y.atan2(x).to_degrees()),
            _ => Value::Undef,
        },
        "pow" => match (n0, vals.get(1).and_then(as_num)) {
            (Some(b), Some(e)) => Value::Num(b.powf(e)),
            _ => Value::Undef,
        },
        "min" => fold_num(&vals, f64::min),
        "max" => fold_num(&vals, f64::max),
        "norm" => match vals.first() {
            Some(Value::Vec(v)) => Value::Num(v.iter().filter_map(as_num).map(|x| x * x).sum::<f64>().sqrt()),
            _ => Value::Undef,
        },
        "cross" => match (vals.first().and_then(|v| to_vec3(v, 0.0)), vals.get(1).and_then(|v| to_vec3(v, 0.0))) {
            (Some(a), Some(b)) => {
                let c = a.cross(b);
                Value::Vec(Rc::new(vec![Value::Num(c.x), Value::Num(c.y), Value::Num(c.z)]))
            }
            _ => Value::Undef,
        },
        "len" => match vals.first() {
            Some(Value::Vec(v)) => Value::Num(v.len() as f64),
            Some(Value::Str(s)) => Value::Num(s.chars().count() as f64),
            _ => Value::Undef,
        },
        "concat" => {
            let mut out = Vec::new();
            for v in &vals {
                match v {
                    Value::Vec(items) => out.extend(items.iter().cloned()),
                    Value::Range { start, step, end } => out.extend(range_values(*start, *step, *end).into_iter().map(Value::Num)),
                    other => out.push(other.clone()),
                }
            }
            Value::Vec(Rc::new(out))
        }
        "str" => Value::Str(Rc::from(vals.iter().map(show).collect::<String>().as_str())),
        "chr" => {
            let mut s = String::new();
            for v in &vals {
                match v {
                    Value::Num(n) => s.extend(char::from_u32(*n as u32)),
                    Value::Vec(items) => items.iter().filter_map(as_num).for_each(|n| s.extend(char::from_u32(n as u32))),
                    _ => {}
                }
            }
            Value::Str(Rc::from(s.as_str()))
        }
        "ord" => match vals.first() {
            Some(Value::Str(s)) => s.chars().next().map(|c| Value::Num(c as u32 as f64)).unwrap_or(Value::Undef),
            _ => Value::Undef,
        },
        "is_undef" => Value::Bool(matches!(vals.first(), Some(Value::Undef) | None)),
        "is_bool" => Value::Bool(matches!(vals.first(), Some(Value::Bool(_)))),
        "is_num" => Value::Bool(matches!(vals.first(), Some(Value::Num(_)))),
        "is_string" => Value::Bool(matches!(vals.first(), Some(Value::Str(_)))),
        "is_list" => Value::Bool(matches!(vals.first(), Some(Value::Vec(_)))),
        "is_function" => Value::Bool(matches!(vals.first(), Some(Value::Func(_)))),
        "version" => Value::Vec(Rc::new(vec![Value::Num(2021.0), Value::Num(1.0), Value::Num(0.0)])),
        "version_num" => Value::Num(20210100.0),
        _ => return Ok(None),
    };
    Ok(Some(v))
}

fn fold_num(vals: &[Value], f: fn(f64, f64) -> f64) -> Value {
    let nums: Vec<f64> = match vals {
        [Value::Vec(v)] => v.iter().filter_map(as_num).collect(),
        _ => vals.iter().filter_map(as_num).collect(),
    };
    match nums.split_first() {
        Some((first, rest)) => Value::Num(rest.iter().fold(*first, |a, &b| f(a, b))),
        None => Value::Undef,
    }
}

// ---- statements → geometry ----

/// A statement list as one shape: the union of what its statements build (its assignments, functions and modules are
/// already hoisted into `scope`).
fn eval_block(ctx: &Ctx, scope: &Rc<Scope>, stmts: &[Stmt], children: &[Shape]) -> Result<Shape> {
    let parts = child_shapes(ctx, scope, stmts, children)?;
    geom::combine(Op::Union, parts)
}

/// Each statement's shape (not yet unioned), for an operator that needs them apart (difference, intersection, hull…).
fn child_shapes(ctx: &Ctx, scope: &Rc<Scope>, stmts: &[Stmt], children: &[Shape]) -> Result<Vec<Shape>> {
    let mut out = Vec::new();
    for s in stmts {
        let shape = eval_stmt(ctx, scope, s, children)?;
        if !shape.is_empty() {
            out.push(shape);
        }
    }
    Ok(out)
}

fn eval_stmt(ctx: &Ctx, scope: &Rc<Scope>, s: &Stmt, children: &[Shape]) -> Result<Shape> {
    ctx.spend(1)?;
    match s {
        Stmt::Assign { .. } | Stmt::Module { .. } | Stmt::Function { .. } | Stmt::Empty => Ok(Shape::Empty),
        Stmt::Echo(args) => {
            do_echo(ctx, scope, args)?;
            Ok(Shape::Empty)
        }
        Stmt::Assert(args) => {
            do_assert(ctx, scope, args)?;
            Ok(Shape::Empty)
        }
        Stmt::If { cond, then, otherwise } => {
            if truthy(&eval_expr(ctx, scope, cond)?) {
                eval_block(ctx, &Scope::build(ctx, then.clone(), Some(scope.clone())), then, children)
            } else {
                eval_block(ctx, &Scope::build(ctx, otherwise.clone(), Some(scope.clone())), otherwise, children)
            }
        }
        Stmt::For { binds, body } => {
            let mut parts = Vec::new();
            for_product(ctx, scope, binds, &mut |s| {
                let sc = Scope::build(ctx, body.clone(), Some(s.clone()));
                parts.push(eval_block(ctx, &sc, body, children)?);
                Ok(())
            })?;
            geom::combine(Op::Union, parts)
        }
        Stmt::CFor { init, cond, next, body } => {
            let mut parts = Vec::new();
            c_for(ctx, scope, init, cond, next, &mut |s| {
                let sc = Scope::build(ctx, body.clone(), Some(s.clone()));
                parts.push(eval_block(ctx, &sc, body, children)?);
                Ok(())
            })?;
            geom::combine(Op::Union, parts)
        }
        Stmt::Let { binds, body } => {
            let inner = bind_sequential(ctx, scope, binds)?;
            let sc = Scope::build(ctx, body.clone(), Some(inner));
            eval_block(ctx, &sc, body, children)
        }
        Stmt::Call { modifier, name, args, children: kids } => {
            match modifier {
                Modifier::Disable | Modifier::Background => return Ok(Shape::Empty),
                _ => {}
            }
            eval_module(ctx, scope, name, args, kids, children)
        }
    }
}

/// A module call: a user module, a geometry builtin, or one of the control-like builtins (`children`,
/// `intersection_for`). `kids` are this call's child statements; `children` are the children of the enclosing user
/// module, for `children()`.
fn eval_module(ctx: &Ctx, scope: &Rc<Scope>, name: &str, args: &[Arg], kids: &Rc<Vec<Stmt>>, children: &[Shape]) -> Result<Shape> {
    // user module?
    if let Some(m) = scope.find_mod(name) {
        let _d = ctx.enter()?;
        let def = m.def.borrow().upgrade().unwrap_or_else(|| scope.clone());
        let frame = Scope::child(def);
        apply_args(ctx, scope, &frame, &m.params, args)?;
        // the children this module may call children() with: evaluated in the caller's scope
        let kid_shapes = child_shapes(ctx, scope, kids, children)?;
        frame.set(Rc::from("$children"), Value::Num(kid_shapes.len() as f64));
        let body_scope = Scope::build(ctx, m.body.clone(), Some(frame));
        return eval_block(ctx, &body_scope, &m.body, &kid_shapes);
    }

    // a reader for builtin arguments (positional + named)
    let a = Args::eval(ctx, scope, args)?;
    let kid = |ctx: &Ctx| -> Result<Vec<Shape>> { child_shapes(ctx, scope, kids, children) };
    let specials = Specials::read(ctx, scope, &a)?;

    match name {
        // CSG
        "union" => geom::combine(Op::Union, kid(ctx)?),
        "difference" => geom::combine(Op::Subtract, kid(ctx)?),
        "intersection" => geom::combine(Op::Intersect, kid(ctx)?),
        "group" | "render" => geom::combine(Op::Union, kid(ctx)?),
        "children" => pick_children(&a, children),
        "intersection_for" => intersection_for(ctx, scope, args, kids, children),

        // transforms
        "translate" => Ok(geom::transform(geom::combine(Op::Union, kid(ctx)?)?, DMat4::from_translation(a.vec3("v", 0, DVec3::ZERO)))),
        "scale" => Ok(geom::transform(geom::combine(Op::Union, kid(ctx)?)?, DMat4::from_scale(a.vec3("v", 0, DVec3::ONE)))),
        "rotate" => Ok(geom::transform(geom::combine(Op::Union, kid(ctx)?)?, a.rotation())),
        "mirror" => Ok(geom::transform(geom::combine(Op::Union, kid(ctx)?)?, mirror_matrix(a.vec3("v", 0, DVec3::X)))),
        "multmatrix" => Ok(geom::transform(geom::combine(Op::Union, kid(ctx)?)?, a.matrix())),
        "color" => geom::combine(Op::Union, kid(ctx)?), // colour doesn't change the geometry
        "hull" => scad_hull(kid(ctx)?),
        "rotate_extrude" => {
            let flat = match geom::combine(Op::Union, kid(ctx)?)? {
                Shape::Flat(f) => f,
                Shape::Empty => return Ok(Shape::Empty),
                Shape::Solid(_) => bail!("rotate_extrude needs a 2D shape as its child"),
            };
            let radius = flat.iter().flat_map(|p| p.outer.iter()).fold(0.0_f64, |m, p| m.max(p.x));
            Ok(Shape::Solid(geom::rotate_extrude(&flat, a.num("angle", 0, 360.0), specials.fragments(radius))?))
        }
        "projection" => {
            if a.bool("cut", false) {
                bail!("projection(cut = true) isn't supported yet (coming in a later update)");
            }
            match geom::combine(Op::Union, kid(ctx)?)? {
                Shape::Solid(p) => Ok(Shape::Flat(geom::project(&p))),
                Shape::Flat(f) => Ok(Shape::Flat(f)),
                Shape::Empty => Ok(Shape::Empty),
            }
        }
        "offset" => {
            let flat = match geom::combine(Op::Union, kid(ctx)?)? {
                Shape::Flat(f) => f,
                Shape::Empty => return Ok(Shape::Empty),
                Shape::Solid(_) => bail!("offset works on 2D shapes"),
            };
            if a.get("delta").is_some() || a.get("chamfer").is_some() {
                bail!("offset(delta = ...) isn't supported yet (coming in a later update); use offset(r = ...)");
            }
            let r = a.num("r", 0, 0.0);
            Ok(Shape::Flat(geom::offset(&flat, r, specials.fragments(r.abs()))))
        }
        "text" => {
            let s = match a.by("text", 0) {
                Some(Value::Str(s)) => s.to_string(),
                _ => return Ok(Shape::Empty),
            };
            let flat = geom::text(&s, a.num("size", 1, 10.0), &a.string("halign", usize::MAX, "left"), &a.string("valign", usize::MAX, "baseline"), a.num("spacing", usize::MAX, 1.0), specials.fragments(a.num("size", 1, 10.0)));
            if flat.is_empty() {
                Ok(Shape::Empty)
            } else {
                Ok(Shape::Flat(flat))
            }
        }
        "minkowski" => {
            let kids: Vec<Shape> = kid(ctx)?.into_iter().filter(|s| !matches!(s, Shape::Empty)).collect();
            let mut it = kids.into_iter();
            match it.next() {
                None => Ok(Shape::Empty),
                Some(first) => it.try_fold(first, |acc, b| geom::minkowski(&acc, &b)),
            }
        }
        "resize" | "surface" => {
            bail!("{name} isn't supported yet (coming in a later update)")
        }

        // 3D primitives
        "cube" => {
            let s = a.vec3("size", 0, DVec3::ONE);
            Ok(Shape::Solid(geom::cube(s, a.bool("center", false))))
        }
        "sphere" => {
            let r = a.radius(1.0);
            Ok(Shape::Solid(geom::sphere(r, specials.fragments(r))))
        }
        "cylinder" => {
            let h = a.num("h", 0, 1.0);
            let (r1, r2) = a.cone_radii();
            let seg = specials.fragments(r1.max(r2));
            Ok(Shape::Solid(geom::cylinder(h, r1, r2, seg, a.bool("center", false))))
        }
        "polyhedron" => {
            let points = a.points3("points")?;
            let faces = a.index_lists("faces").or_else(|| a.index_lists("triangles")).unwrap_or_default();
            Ok(Shape::Solid(geom::polyhedron(&points, &faces)?))
        }

        // 2D primitives
        "square" => Ok(Shape::Flat(geom::square(a.vec2("size", 0, DVec2::ONE), a.bool("center", false)))),
        "circle" => {
            let r = a.radius(1.0);
            Ok(Shape::Flat(geom::circle(r, specials.fragments(r))))
        }
        "polygon" => {
            let pts = a.points2("points")?;
            let paths = a.index_lists("paths");
            Ok(Shape::Flat(geom::polygon(&pts, paths.as_deref())?))
        }

        // extrusion
        "linear_extrude" => {
            let flat = match geom::combine(Op::Union, kid(ctx)?)? {
                Shape::Flat(f) => f,
                Shape::Empty => return Ok(Shape::Empty),
                Shape::Solid(_) => bail!("linear_extrude needs a 2D shape as its child"),
            };
            let h = a.num("height", 0, 1.0);
            let slices = a.num("slices", usize::MAX, 0.0).max(0.0) as usize;
            let slices = if slices == 0 { (a.num("twist", usize::MAX, 0.0).abs() / 2.0).ceil().max(1.0) as usize } else { slices };
            let scale = match a.get("scale") {
                Some(v) => to_vec2(v).unwrap_or(DVec2::ONE),
                None => DVec2::ONE,
            };
            Ok(Shape::Solid(geom::linear_extrude(&flat, h, a.bool("center", false), a.num("twist", usize::MAX, 0.0), slices.max(1), scale)?))
        }

        other => bail!("there is no module called {other}"),
    }
}

fn pick_children(a: &Args, children: &[Shape]) -> Result<Shape> {
    match a.positional.first() {
        None => geom::combine(Op::Union, children.to_vec()),
        Some(Value::Num(n)) => Ok(children.get(*n as usize).cloned().unwrap_or(Shape::Empty)),
        Some(Value::Vec(idx)) => {
            let picks: Vec<Shape> = idx.iter().filter_map(as_num).filter_map(|i| children.get(i as usize).cloned()).collect();
            geom::combine(Op::Union, picks)
        }
        Some(Value::Range { start, step, end }) => {
            let picks: Vec<Shape> = range_values(*start, *step, *end).into_iter().filter_map(|i| children.get(i as usize).cloned()).collect();
            geom::combine(Op::Union, picks)
        }
        _ => geom::combine(Op::Union, children.to_vec()),
    }
}

/// OpenSCAD `hull`: the convex hull of every child's points. All-2D children give a 2D hull; any solid among them makes
/// it 3D (2D children lie on z = 0).
fn scad_hull(kids: Vec<Shape>) -> Result<Shape> {
    let kids: Vec<Shape> = kids.into_iter().filter(|s| !matches!(s, Shape::Empty)).collect();
    if kids.is_empty() {
        return Ok(Shape::Empty);
    }
    if kids.iter().all(|s| matches!(s, Shape::Flat(_))) {
        let mut pts: Vec<DVec2> = Vec::new();
        for s in &kids {
            if let Shape::Flat(f) = s {
                for poly in f {
                    pts.extend(&poly.outer);
                    for h in &poly.holes {
                        pts.extend(h);
                    }
                }
            }
        }
        let h = geom::hull_2d(&pts);
        if h.len() < 3 {
            return Ok(Shape::Empty);
        }
        Ok(Shape::Flat(vec![geom::Poly2 { outer: h, holes: vec![] }]))
    } else {
        let pts: Vec<DVec3> = kids.iter().flat_map(geom::points_of).collect();
        Ok(Shape::Solid(geom::hull_3d(&pts)?))
    }
}

fn intersection_for(ctx: &Ctx, scope: &Rc<Scope>, args: &[Arg], kids: &Rc<Vec<Stmt>>, children: &[Shape]) -> Result<Shape> {
    let binds: Vec<(Rc<str>, Expr)> = args.iter().filter_map(|a| a.name.clone().map(|n| (n, a.value.clone()))).collect();
    let mut parts = Vec::new();
    for_product(ctx, scope, &binds, &mut |s| {
        let sc = Scope::build(ctx, kids.clone(), Some(s.clone()));
        parts.push(eval_block(ctx, &sc, kids, children)?);
        Ok(())
    })?;
    geom::combine(Op::Intersect, parts)
}

// ---- echo / assert ----

fn do_echo(ctx: &Ctx, scope: &Rc<Scope>, args: &[Arg]) -> Result<()> {
    let mut parts = Vec::new();
    for a in args {
        let v = eval_expr(ctx, scope, &a.value)?;
        parts.push(match &a.name {
            Some(n) => format!("{n} = {}", show(&v)),
            None => show(&v),
        });
    }
    let line = format!("ECHO: {}", parts.join(", "));
    let mut log = ctx.echoes.borrow_mut();
    if log.len() < 1000 {
        log.push(line);
    }
    Ok(())
}

fn do_assert(ctx: &Ctx, scope: &Rc<Scope>, args: &[Arg]) -> Result<()> {
    let cond = args.first().map(|a| eval_expr(ctx, scope, &a.value)).transpose()?;
    if !cond.as_ref().map(truthy).unwrap_or(false) {
        let msg = args.iter().find(|a| a.name.as_deref() == Some("message")).or_else(|| args.get(1));
        let text = match msg {
            Some(a) => show(&eval_expr(ctx, scope, &a.value)?),
            None => "assertion failed".into(),
        };
        bail!("{text}");
    }
    Ok(())
}

// ---- the final solid ----

fn finalize(shape: Shape) -> Result<Vec<Poly>> {
    match shape {
        Shape::Empty => bail!("the script made nothing to show"),
        Shape::Solid(p) if p.is_empty() => bail!("the script made nothing to show"),
        Shape::Solid(p) => Ok(p),
        Shape::Flat(flat) => {
            // a 2D result is shown as flat faces at z = 0
            let mut out = Vec::new();
            for poly in &flat {
                let outer: Vec<DVec3> = poly.outer.iter().map(|p| DVec3::new(p.x, p.y, 0.0)).collect();
                let holes: Vec<Vec<DVec3>> = poly.holes.iter().map(|h| h.iter().map(|p| DVec3::new(p.x, p.y, 0.0)).collect()).collect();
                for tri in crate::geom::triangulate(&outer, &holes, DVec3::Z) {
                    out.extend(Poly::new(tri.to_vec(), None));
                }
            }
            if out.is_empty() {
                bail!("the script made nothing to show");
            }
            Ok(out)
        }
    }
}

// ---- builtin argument reader ----

/// The evaluated arguments of a builtin module call: positional values in order, and named values by name.
struct Args {
    positional: Vec<Value>,
    named: HashMap<Rc<str>, Value>,
}

impl Args {
    fn eval(ctx: &Ctx, scope: &Rc<Scope>, args: &[Arg]) -> Result<Args> {
        let mut positional = Vec::new();
        let mut named = HashMap::new();
        for a in args {
            let v = eval_expr(ctx, scope, &a.value)?;
            match &a.name {
                Some(n) => {
                    named.insert(n.clone(), v);
                }
                None => positional.push(v),
            }
        }
        Ok(Args { positional, named })
    }

    /// A value by name, else by positional index (`usize::MAX` means "named only").
    fn by(&self, name: &str, pos: usize) -> Option<&Value> {
        self.named.get(name).or_else(|| self.positional.get(pos))
    }
    fn get(&self, name: &str) -> Option<&Value> {
        self.named.get(name)
    }
    fn num(&self, name: &str, pos: usize, default: f64) -> f64 {
        self.by(name, pos).and_then(as_num).unwrap_or(default)
    }
    fn bool(&self, name: &str, default: bool) -> bool {
        self.named.get(name).map(truthy).unwrap_or(default)
    }
    fn string(&self, name: &str, pos: usize, default: &'static str) -> String {
        match self.by(name, pos) {
            Some(Value::Str(s)) => s.to_string(),
            _ => default.to_string(),
        }
    }
    fn vec3(&self, name: &str, pos: usize, default: DVec3) -> DVec3 {
        self.by(name, pos).and_then(|v| to_vec3(v, if name == "size" { default.x } else { 0.0 })).unwrap_or(default)
    }
    fn vec2(&self, name: &str, pos: usize, default: DVec2) -> DVec2 {
        self.by(name, pos).and_then(to_vec2).unwrap_or(default)
    }

    /// `r` (or positional 0), or `d`/2 when given.
    fn radius(&self, default: f64) -> f64 {
        if let Some(d) = self.named.get("d").and_then(as_num) {
            return d / 2.0;
        }
        self.by("r", 0).and_then(as_num).unwrap_or(default)
    }

    /// A cylinder's `(r1, r2)` from r/d, r1/r2, d1/d2.
    fn cone_radii(&self) -> (f64, f64) {
        let base = self.radius(1.0);
        let r1 = self.named.get("d1").and_then(as_num).map(|d| d / 2.0).or_else(|| self.named.get("r1").and_then(as_num)).unwrap_or(base);
        let r2 = self.named.get("d2").and_then(as_num).map(|d| d / 2.0).or_else(|| self.named.get("r2").and_then(as_num)).unwrap_or(base);
        (r1, r2)
    }

    fn rotation(&self) -> DMat4 {
        // rotate(a) scalar about z; rotate([x,y,z]); rotate(a, v) about an axis
        let a = self.by("a", 0);
        let axis = self.by("v", 1).and_then(|v| to_vec3(v, 0.0));
        match (a, axis) {
            (Some(Value::Num(deg)), Some(v)) if v.length() > 1e-12 => DMat4::from_axis_angle(v.normalize(), deg.to_radians()),
            (Some(Value::Num(deg)), _) => DMat4::from_rotation_z(deg.to_radians()),
            (Some(v), _) => {
                let e = to_vec3(v, 0.0).unwrap_or(DVec3::ZERO);
                DMat4::from_rotation_z(e.z.to_radians()) * DMat4::from_rotation_y(e.y.to_radians()) * DMat4::from_rotation_x(e.x.to_radians())
            }
            _ => DMat4::IDENTITY,
        }
    }

    fn matrix(&self) -> DMat4 {
        // multmatrix(m): m is up to four rows of up to four numbers, row-major
        let rows = match self.by("m", 0) {
            Some(Value::Vec(r)) => r,
            _ => return DMat4::IDENTITY,
        };
        let row = |i: usize| -> DVec4 {
            match rows.get(i) {
                Some(Value::Vec(c)) => {
                    let g = |j: usize| c.get(j).and_then(as_num).unwrap_or(if i == j { 1.0 } else { 0.0 });
                    DVec4::new(g(0), g(1), g(2), g(3))
                }
                _ => DVec4::new(if i == 0 { 1.0 } else { 0.0 }, if i == 1 { 1.0 } else { 0.0 }, if i == 2 { 1.0 } else { 0.0 }, if i == 3 { 1.0 } else { 0.0 }),
            }
        };
        // rows are (r0, r1, r2, r3); glam DMat4::from_cols takes columns, so transpose
        DMat4::from_cols(row(0), row(1), row(2), row(3)).transpose()
    }

    fn points3(&self, name: &str) -> Result<Vec<DVec3>> {
        match self.named.get(name).or_else(|| self.positional.first()) {
            Some(Value::Vec(v)) => Ok(v.iter().map(|p| to_vec3(p, 0.0).unwrap_or(DVec3::ZERO)).collect()),
            _ => bail!("{name} must be a list of points"),
        }
    }
    fn points2(&self, name: &str) -> Result<Vec<DVec2>> {
        match self.named.get(name).or_else(|| self.positional.first()) {
            Some(Value::Vec(v)) => Ok(v.iter().map(|p| to_vec2(p).unwrap_or(DVec2::ZERO)).collect()),
            _ => bail!("{name} must be a list of points"),
        }
    }
    fn index_lists(&self, name: &str) -> Option<Vec<Vec<usize>>> {
        match self.named.get(name) {
            Some(Value::Vec(v)) => Some(
                v.iter()
                    .map(|loop_| match loop_ {
                        Value::Vec(idx) => idx.iter().filter_map(as_num).map(|n| n as usize).collect(),
                        _ => Vec::new(),
                    })
                    .collect(),
            ),
            _ => None,
        }
    }
}

fn mirror_matrix(v: DVec3) -> DMat4 {
    let n = if v.length() > 1e-12 { v.normalize() } else { return DMat4::IDENTITY };
    // reflection across the plane through the origin with normal n: I - 2 n nᵀ
    let col = |e: DVec3| e - 2.0 * n.dot(e) * n;
    DMat4::from_cols(col(DVec3::X).extend(0.0), col(DVec3::Y).extend(0.0), col(DVec3::Z).extend(0.0), DVec4::W)
}

/// The resolution special variables at a call site.
struct Specials {
    fa: f64,
    fs: f64,
    fnum: f64,
}
impl Specials {
    fn read(ctx: &Ctx, scope: &Rc<Scope>, a: &Args) -> Result<Specials> {
        // a $fn/$fa/$fs given right on the call wins over the one in scope
        let at = |name: &str, fallback: f64| -> Result<f64> {
            Ok(a.named.get(name).and_then(as_num).unwrap_or(as_num(&scope.get(ctx, name)?).unwrap_or(fallback)))
        };
        Ok(Specials { fa: at("$fa", 12.0)?, fs: at("$fs", 2.0)?, fnum: at("$fn", 0.0)? })
    }
    fn fragments(&self, r: f64) -> usize {
        geom::fragments(self.fa, self.fs, self.fnum, r)
    }
}
