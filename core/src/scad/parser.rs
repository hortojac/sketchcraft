//! Parsing OpenSCAD tokens into the [`ast`] (#815). Recursive descent, with a depth guard so deeply nested source (a
//! script could nest thousands of brackets) can't overflow the stack. `include`/`use` are refused here: a script has no
//! files to pull in.

use super::ast::*;
use super::lexer::{lex, Tok, Token};
use std::rc::Rc;

pub struct ParseError {
    pub message: String,
    pub line: usize,
}

/// The statements of a whole OpenSCAD file.
pub fn parse(src: &str) -> Result<Vec<Stmt>, ParseError> {
    let toks = lex(src).map_err(|e| ParseError { message: e.message, line: e.line })?;
    let mut p = Parser { toks, pos: 0, depth: 0 };
    let mut out = Vec::new();
    while !p.eof() {
        out.push(p.stmt()?);
    }
    Ok(out)
}

const MAX_DEPTH: usize = 400;

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn eof(&self) -> bool {
        self.pos >= self.toks.len()
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }
    fn peek2(&self) -> Option<&Tok> {
        self.toks.get(self.pos + 1).map(|t| &t.tok)
    }
    fn line(&self) -> usize {
        self.toks.get(self.pos).or_else(|| self.toks.last()).map(|t| t.line).unwrap_or(1)
    }
    fn err<T>(&self, message: impl Into<String>) -> Result<T, ParseError> {
        Err(ParseError { message: message.into(), line: self.line() })
    }
    /// Does the next token match `t` (by variant, for the payload-free punctuation tokens used here)?
    fn check(&self, t: &Tok) -> bool {
        self.peek().is_some_and(|x| std::mem::discriminant(x) == std::mem::discriminant(t))
    }
    fn eat(&mut self, t: Tok) -> bool {
        if self.check(&t) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, t: Tok, what: &str) -> Result<(), ParseError> {
        if self.eat(t) {
            Ok(())
        } else {
            self.err(format!("expected {what}"))
        }
    }
    fn ident(&mut self) -> Result<Rc<str>, ParseError> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(s)
            }
            _ => self.err("expected a name"),
        }
    }
    fn ident_is(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(id)) if id.as_ref() == s)
    }

    // ---- statements ----

    fn stmt(&mut self) -> Result<Stmt, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("this script nests too deeply");
        }
        let r = self.stmt_inner();
        self.depth -= 1;
        r
    }

    fn stmt_inner(&mut self) -> Result<Stmt, ParseError> {
        // a modifier (`*`, `!`, `#`, `%`) prefixes a module call
        let modifier = match self.peek() {
            Some(Tok::Star) => Some(Modifier::Disable),
            Some(Tok::Not) => Some(Modifier::ShowOnly),
            Some(Tok::Hash) => Some(Modifier::Highlight),
            Some(Tok::Percent) => Some(Modifier::Background),
            _ => None,
        };
        if let Some(m) = modifier {
            self.pos += 1;
            return self.call_stmt(m);
        }
        match self.peek() {
            Some(Tok::Semi) => {
                self.pos += 1;
                Ok(Stmt::Empty)
            }
            Some(Tok::LBrace) => {
                // a bare block is a new scope whose children are unioned
                let body = self.block()?;
                Ok(Stmt::Let { binds: vec![], body })
            }
            Some(Tok::Ident(id)) => {
                let id = id.clone();
                match id.as_ref() {
                    "module" => self.module_def(),
                    "function" => self.function_def(),
                    "if" => self.if_stmt(),
                    "for" => self.for_stmt(),
                    "let" => self.let_stmt(),
                    "include" | "use" => self.err("include and use need files, which a script can't reach"),
                    _ => {
                        // assignment (`name = ...;`) or a module call (`name(...) ...`)
                        if matches!(self.peek2(), Some(Tok::Assign)) {
                            self.pos += 2; // name =
                            let value = self.expr()?;
                            self.expect(Tok::Semi, "';' after an assignment")?;
                            Ok(Stmt::Assign { name: id, value })
                        } else {
                            self.call_stmt(Modifier::None)
                        }
                    }
                }
            }
            _ => self.err("expected a statement"),
        }
    }

    /// A module call `name(args)` with its children (a `;`, a single statement, or a `{...}` block). `name` is the next
    /// token.
    fn call_stmt(&mut self, modifier: Modifier) -> Result<Stmt, ParseError> {
        let name = self.ident()?;
        if !self.check(&Tok::LParen) {
            return self.err("expected '(' after a module name");
        }
        let args = self.args()?;
        let children = self.children()?;
        Ok(Stmt::Call { modifier, name, args, children })
    }

    /// What follows a module call: nothing (`;`), one statement, or a block.
    fn children(&mut self) -> Result<Rc<Vec<Stmt>>, ParseError> {
        if self.eat(Tok::Semi) {
            return Ok(Rc::new(vec![]));
        }
        self.stmt_as_block()
    }

    /// One statement as a list: a `{...}` gives its statements, anything else a one-item list. A bare block (parsed as a
    /// scope with no bindings) is unwrapped to its statements.
    fn stmt_as_block(&mut self) -> Result<Rc<Vec<Stmt>>, ParseError> {
        if self.check(&Tok::LBrace) {
            return self.block();
        }
        let s = self.stmt()?;
        match s {
            Stmt::Let { binds, body } if binds.is_empty() => Ok(body),
            other => Ok(Rc::new(vec![other])),
        }
    }

    fn block(&mut self) -> Result<Rc<Vec<Stmt>>, ParseError> {
        self.expect(Tok::LBrace, "'{'")?;
        let mut out = Vec::new();
        while !self.check(&Tok::RBrace) {
            if self.eof() {
                return self.err("a '{' block is never closed");
            }
            out.push(self.stmt()?);
        }
        self.expect(Tok::RBrace, "'}'")?;
        Ok(Rc::new(out))
    }

    fn module_def(&mut self) -> Result<Stmt, ParseError> {
        self.pos += 1; // module
        let name = self.ident()?;
        let params = self.params()?;
        let body = self.stmt_as_block()?;
        Ok(Stmt::Module { name, params, body })
    }

    fn function_def(&mut self) -> Result<Stmt, ParseError> {
        self.pos += 1; // function
        let name = self.ident()?;
        let params = self.params()?;
        self.expect(Tok::Assign, "'=' in a function definition")?;
        let body = self.expr()?;
        self.expect(Tok::Semi, "';' after a function definition")?;
        Ok(Stmt::Function { name, params, body })
    }

    fn if_stmt(&mut self) -> Result<Stmt, ParseError> {
        self.pos += 1; // if
        self.expect(Tok::LParen, "'(' after if")?;
        let cond = self.expr()?;
        self.expect(Tok::RParen, "')'")?;
        let then = self.stmt_as_block()?;
        let otherwise = if self.ident_is("else") {
            self.pos += 1;
            self.stmt_as_block()?
        } else {
            Rc::new(vec![])
        };
        Ok(Stmt::If { cond, then, otherwise })
    }

    fn for_stmt(&mut self) -> Result<Stmt, ParseError> {
        self.pos += 1; // for
        self.expect(Tok::LParen, "'(' after for")?;
        let init = self.bind_list()?;
        if self.eat(Tok::Semi) {
            let cond = self.expr()?;
            self.expect(Tok::Semi, "';' in a C-style for")?;
            let next = self.bind_list()?;
            self.expect(Tok::RParen, "')'")?;
            let body = self.stmt_as_block()?;
            Ok(Stmt::CFor { init, cond, next, body })
        } else {
            self.expect(Tok::RParen, "')'")?;
            let body = self.stmt_as_block()?;
            Ok(Stmt::For { binds: init, body })
        }
    }

    fn let_stmt(&mut self) -> Result<Stmt, ParseError> {
        self.pos += 1; // let
        self.expect(Tok::LParen, "'(' after let")?;
        let binds = self.bind_list()?;
        self.expect(Tok::RParen, "')'")?;
        let body = self.stmt_as_block()?;
        Ok(Stmt::Let { binds, body })
    }

    /// A comma-separated list of `name = expr`, stopping before `)` or `;`. May be empty.
    fn bind_list(&mut self) -> Result<Vec<(Rc<str>, Expr)>, ParseError> {
        let mut out = Vec::new();
        if self.check(&Tok::RParen) || self.check(&Tok::Semi) {
            return Ok(out);
        }
        loop {
            let name = self.ident()?;
            self.expect(Tok::Assign, "'=' in a binding")?;
            let value = self.expr()?;
            out.push((name, value));
            if !self.eat(Tok::Comma) {
                break;
            }
            if self.check(&Tok::RParen) || self.check(&Tok::Semi) {
                break; // trailing comma
            }
        }
        Ok(out)
    }

    /// `(` param, ... `)` where a param is `name` or `name = default`.
    fn params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(Tok::LParen, "'('")?;
        let mut out = Vec::new();
        while !self.check(&Tok::RParen) {
            let name = self.ident()?;
            let default = if self.eat(Tok::Assign) { Some(self.expr()?) } else { None };
            out.push(Param { name, default });
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "')'")?;
        Ok(out)
    }

    /// `(` arg, ... `)` where an arg is `expr` or `name = expr`.
    fn args(&mut self) -> Result<Vec<Arg>, ParseError> {
        self.expect(Tok::LParen, "'('")?;
        let mut out = Vec::new();
        while !self.check(&Tok::RParen) {
            let name = if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.peek2(), Some(Tok::Assign)) {
                let n = self.ident()?;
                self.pos += 1; // =
                Some(n)
            } else {
                None
            };
            let value = self.expr()?;
            out.push(Arg { name, value });
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "')'")?;
        Ok(out)
    }

    // ---- expressions ----

    fn expr(&mut self) -> Result<Expr, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("this expression nests too deeply");
        }
        let r = self.ternary();
        self.depth -= 1;
        r
    }

    fn ternary(&mut self) -> Result<Expr, ParseError> {
        let cond = self.or()?;
        if self.eat(Tok::Question) {
            let yes = self.ternary()?;
            self.expect(Tok::Colon, "':' in a ?: expression")?;
            let no = self.ternary()?;
            Ok(Expr::Ternary { cond: Box::new(cond), yes: Box::new(yes), no: Box::new(no) })
        } else {
            Ok(cond)
        }
    }

    fn or(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.and()?;
        while self.eat(Tok::Or) {
            e = Expr::Binary(Bin::Or, Box::new(e), Box::new(self.and()?));
        }
        Ok(e)
    }
    fn and(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.equality()?;
        while self.eat(Tok::And) {
            e = Expr::Binary(Bin::And, Box::new(e), Box::new(self.equality()?));
        }
        Ok(e)
    }
    fn equality(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.compare()?;
        loop {
            let op = match self.peek() {
                Some(Tok::EqEq) => Bin::Eq,
                Some(Tok::Ne) => Bin::Ne,
                _ => break,
            };
            self.pos += 1;
            e = Expr::Binary(op, Box::new(e), Box::new(self.compare()?));
        }
        Ok(e)
    }
    fn compare(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.add()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Lt) => Bin::Lt,
                Some(Tok::Le) => Bin::Le,
                Some(Tok::Gt) => Bin::Gt,
                Some(Tok::Ge) => Bin::Ge,
                _ => break,
            };
            self.pos += 1;
            e = Expr::Binary(op, Box::new(e), Box::new(self.add()?));
        }
        Ok(e)
    }
    fn add(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => Bin::Add,
                Some(Tok::Minus) => Bin::Sub,
                _ => break,
            };
            self.pos += 1;
            e = Expr::Binary(op, Box::new(e), Box::new(self.mul()?));
        }
        Ok(e)
    }
    fn mul(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => Bin::Mul,
                Some(Tok::Slash) => Bin::Div,
                Some(Tok::Percent) => Bin::Mod,
                _ => break,
            };
            self.pos += 1;
            e = Expr::Binary(op, Box::new(e), Box::new(self.unary()?));
        }
        Ok(e)
    }
    fn unary(&mut self) -> Result<Expr, ParseError> {
        let op = match self.peek() {
            Some(Tok::Minus) => Some(Un::Neg),
            Some(Tok::Plus) => Some(Un::Pos),
            Some(Tok::Not) => Some(Un::Not),
            _ => None,
        };
        if let Some(op) = op {
            self.pos += 1;
            Ok(Expr::Unary(op, Box::new(self.unary()?)))
        } else {
            self.power()
        }
    }
    fn power(&mut self) -> Result<Expr, ParseError> {
        let base = self.postfix()?;
        if self.eat(Tok::Caret) {
            let exp = self.unary()?;
            Ok(Expr::Binary(Bin::Pow, Box::new(base), Box::new(exp)))
        } else {
            Ok(base)
        }
    }
    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                Some(Tok::LBracket) => {
                    self.pos += 1;
                    let at = self.expr()?;
                    self.expect(Tok::RBracket, "']'")?;
                    e = Expr::Index { on: Box::new(e), at: Box::new(at) };
                }
                Some(Tok::Dot) => {
                    self.pos += 1;
                    let comp = self.ident()?;
                    let i = match comp.as_ref() {
                        "x" => 0.0,
                        "y" => 1.0,
                        "z" => 2.0,
                        _ => return self.err("only .x, .y and .z name a component"),
                    };
                    e = Expr::Index { on: Box::new(e), at: Box::new(Expr::Lit(Value::Num(i))) };
                }
                Some(Tok::LParen) => {
                    let args = self.args()?;
                    e = Expr::CallExpr { on: Box::new(e), args };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        match self.peek() {
            Some(Tok::Num(n)) => {
                let n = *n;
                self.pos += 1;
                Ok(Expr::Lit(Value::Num(n)))
            }
            Some(Tok::Str(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(Expr::Lit(Value::Str(s)))
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let e = self.expr()?;
                self.expect(Tok::RParen, "')'")?;
                Ok(e)
            }
            Some(Tok::LBracket) => {
                self.pos += 1;
                self.bracket_body()
            }
            Some(Tok::Ident(id)) => {
                let id = id.clone();
                self.pos += 1;
                match id.as_ref() {
                    "true" => Ok(Expr::Lit(Value::Bool(true))),
                    "false" => Ok(Expr::Lit(Value::Bool(false))),
                    "undef" => Ok(Expr::Lit(Value::Undef)),
                    "let" => {
                        self.expect(Tok::LParen, "'(' after let")?;
                        let binds = self.bind_list()?;
                        self.expect(Tok::RParen, "')'")?;
                        let body = self.expr()?;
                        Ok(Expr::Let { binds, body: Box::new(body) })
                    }
                    "function" => {
                        let params = self.params()?;
                        let body = self.expr()?;
                        Ok(Expr::Lambda { params, body: Box::new(body) })
                    }
                    "echo" => {
                        let args = self.args()?;
                        let body = self.expr()?;
                        Ok(Expr::Echo { args, body: Box::new(body) })
                    }
                    "assert" => {
                        let args = self.args()?;
                        let body = self.expr()?;
                        Ok(Expr::Assert { args, body: Box::new(body) })
                    }
                    _ => {
                        if self.check(&Tok::LParen) {
                            let args = self.args()?;
                            Ok(Expr::Call { name: id, args })
                        } else {
                            Ok(Expr::Var(id))
                        }
                    }
                }
            }
            _ => self.err("expected a value"),
        }
    }

    /// Inside `[...]` (the `[` already eaten): an empty vector, a range (`a:b` / `a:s:b`), a plain vector, or a list
    /// comprehension.
    fn bracket_body(&mut self) -> Result<Expr, ParseError> {
        if self.eat(Tok::RBracket) {
            return Ok(Expr::Vector(vec![]));
        }
        let first = self.comp_elem()?;
        // range: a single element followed by ':'
        if let Comp::Elem(start) = &first {
            if self.eat(Tok::Colon) {
                let a = self.expr()?;
                if self.eat(Tok::Colon) {
                    let b = self.expr()?;
                    self.expect(Tok::RBracket, "']'")?;
                    return Ok(Expr::RangeExpr { start: Box::new(start.clone()), step: Some(Box::new(a)), end: Box::new(b) });
                }
                self.expect(Tok::RBracket, "']'")?;
                return Ok(Expr::RangeExpr { start: Box::new(start.clone()), step: None, end: Box::new(a) });
            }
        }
        let mut parts = vec![first];
        while self.eat(Tok::Comma) {
            if self.check(&Tok::RBracket) {
                break; // trailing comma
            }
            parts.push(self.comp_elem()?);
        }
        self.expect(Tok::RBracket, "']'")?;
        if parts.iter().all(|p| matches!(p, Comp::Elem(_))) {
            Ok(Expr::Vector(parts.into_iter().map(|p| if let Comp::Elem(e) = p { e } else { unreachable!() }).collect()))
        } else {
            Ok(Expr::ListComp(Box::new(Comp::Seq(parts))))
        }
    }

    /// One list-comprehension element: a generator (`for`/`let`/`if`/`each`) wrapping a rest, or a plain expression.
    fn comp_elem(&mut self) -> Result<Comp, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("this list builds too deeply");
        }
        let r = self.comp_elem_inner();
        self.depth -= 1;
        r
    }

    fn comp_elem_inner(&mut self) -> Result<Comp, ParseError> {
        if self.ident_is("for") {
            self.pos += 1;
            self.expect(Tok::LParen, "'(' after for")?;
            let init = self.bind_list()?;
            if self.eat(Tok::Semi) {
                let cond = self.expr()?;
                self.expect(Tok::Semi, "';' in a C-style for")?;
                let next = self.bind_list()?;
                self.expect(Tok::RParen, "')'")?;
                let rest = self.comp_elem()?;
                return Ok(Comp::CFor { init, cond, next, rest: Box::new(rest) });
            }
            self.expect(Tok::RParen, "')'")?;
            let rest = self.comp_elem()?;
            return Ok(Comp::For { binds: init, rest: Box::new(rest) });
        }
        if self.ident_is("let") {
            self.pos += 1;
            self.expect(Tok::LParen, "'(' after let")?;
            let binds = self.bind_list()?;
            self.expect(Tok::RParen, "')'")?;
            let rest = self.comp_elem()?;
            return Ok(Comp::Let { binds, rest: Box::new(rest) });
        }
        if self.ident_is("if") {
            self.pos += 1;
            self.expect(Tok::LParen, "'(' after if")?;
            let cond = self.expr()?;
            self.expect(Tok::RParen, "')'")?;
            let then = self.comp_elem()?;
            let otherwise = if self.ident_is("else") {
                self.pos += 1;
                Some(Box::new(self.comp_elem()?))
            } else {
                None
            };
            return Ok(Comp::If { cond, then: Box::new(then), otherwise });
        }
        if self.ident_is("each") {
            self.pos += 1;
            return Ok(Comp::Each(self.expr()?));
        }
        Ok(Comp::Elem(self.expr()?))
    }
}
