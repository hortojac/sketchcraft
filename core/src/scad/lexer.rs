//! Turning OpenSCAD source into tokens (#815). Each token keeps the 1-based line it started on, so a parse or run error
//! can point at it (the Scripts pane underlines that line).

use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(Rc<str>),
    Num(f64),
    Str(Rc<str>),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Semi,
    Comma,
    Colon,
    Dot,
    Assign,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Not,
    Hash,
    Lt,
    Le,
    Gt,
    Ge,
    EqEq,
    Ne,
    And,
    Or,
    Question,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub line: usize,
}

/// A lexing error: a message and the line it happened on.
pub struct LexError {
    pub message: String,
    pub line: usize,
}

/// Tokens of `src`, or the first lexing error. The input is scanned by bytes but every `char` is kept whole in strings
/// and identifiers, so non-ASCII in a string survives.
pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    let mut out = Vec::new();
    let err = |message: String, line: usize| Err(LexError { message, line });

    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                line += 1;
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                // line comment
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                // block comment (not nested, as in OpenSCAD)
                let start = line;
                i += 2;
                loop {
                    if i + 1 >= b.len() {
                        return err("a /* comment is never closed".into(), start);
                    }
                    if b[i] == b'*' && b[i + 1] == b'/' {
                        i += 2;
                        break;
                    }
                    if b[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            b'"' => {
                let start = line;
                let mut s = String::new();
                i += 1;
                loop {
                    if i >= b.len() {
                        return err("a string is never closed".into(), start);
                    }
                    match b[i] {
                        b'"' => {
                            i += 1;
                            break;
                        }
                        b'\\' => {
                            i += 1;
                            match b.get(i) {
                                Some(b'"') => s.push('"'),
                                Some(b'\\') => s.push('\\'),
                                Some(b'n') => s.push('\n'),
                                Some(b't') => s.push('\t'),
                                Some(b'r') => s.push('\r'),
                                Some(b'u') => {
                                    // \uXXXX
                                    let hex = src.get(i + 1..i + 5).filter(|h| h.len() == 4);
                                    match hex.and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
                                        Some(ch) => {
                                            s.push(ch);
                                            i += 4;
                                        }
                                        None => return err("a \\u escape needs four hex digits".into(), line),
                                    }
                                }
                                _ => return err("a string has a stray backslash".into(), line),
                            }
                            i += 1;
                        }
                        b'\n' => {
                            line += 1;
                            s.push('\n');
                            i += 1;
                        }
                        _ => {
                            // copy one whole UTF-8 char
                            let ch_len = utf8_len(b[i]);
                            let end = (i + ch_len).min(b.len());
                            s.push_str(&src[i..end]);
                            i = end;
                        }
                    }
                }
                out.push(Token { tok: Tok::Str(Rc::from(s.as_str())), line: start });
            }
            b'0'..=b'9' | b'.' if c != b'.' || b.get(i + 1).is_some_and(|d| d.is_ascii_digit()) => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i < b.len() && b[i] == b'.' {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                    i += 1;
                    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                        i += 1;
                    }
                    if !(i < b.len() && b[i].is_ascii_digit()) {
                        return err("a number's exponent has no digits".into(), line);
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                match src[start..i].parse::<f64>() {
                    Ok(n) => out.push(Token { tok: Tok::Num(n), line }),
                    Err(_) => return err(format!("'{}' is not a number", &src[start..i]), line),
                }
            }
            b'$' | b'_' | b'a'..=b'z' | b'A'..=b'Z' => {
                let start = i;
                if b[i] == b'$' {
                    i += 1;
                }
                while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
                    i += 1;
                }
                out.push(Token { tok: Tok::Ident(Rc::from(&src[start..i])), line });
            }
            _ => {
                let two = src.get(i..i + 2);
                let (tok, len) = match two {
                    Some("<=") => (Tok::Le, 2),
                    Some(">=") => (Tok::Ge, 2),
                    Some("==") => (Tok::EqEq, 2),
                    Some("!=") => (Tok::Ne, 2),
                    Some("&&") => (Tok::And, 2),
                    Some("||") => (Tok::Or, 2),
                    _ => {
                        let t = match c {
                            b'(' => Tok::LParen,
                            b')' => Tok::RParen,
                            b'[' => Tok::LBracket,
                            b']' => Tok::RBracket,
                            b'{' => Tok::LBrace,
                            b'}' => Tok::RBrace,
                            b';' => Tok::Semi,
                            b',' => Tok::Comma,
                            b':' => Tok::Colon,
                            b'.' => Tok::Dot,
                            b'=' => Tok::Assign,
                            b'+' => Tok::Plus,
                            b'-' => Tok::Minus,
                            b'*' => Tok::Star,
                            b'/' => Tok::Slash,
                            b'%' => Tok::Percent,
                            b'^' => Tok::Caret,
                            b'!' => Tok::Not,
                            b'#' => Tok::Hash,
                            b'<' => Tok::Lt,
                            b'>' => Tok::Gt,
                            b'?' => Tok::Question,
                            other => return err(format!("'{}' has no meaning here", other as char), line),
                        };
                        (t, 1)
                    }
                };
                out.push(Token { tok, line });
                i += len;
            }
        }
    }
    Ok(out)
}

/// The byte length of a UTF-8 character from its first byte.
fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}
