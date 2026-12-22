use fust_diagnostics::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Literals
    Int(i64),
    Float(String),
    Str(String),
    Ident(String),

    // Keywords
    Fn,
    Let,
    Mut,
    Inout,
    Struct,
    Enum,
    Match,
    Impl,
    Trait,
    SelfKw,
    Copy,
    Extern,
    Mod,
    If,
    Else,
    While,
    For,
    In,
    Loop,
    Break,
    Continue,
    Return,
    Become,
    Arena,
    True,
    False,
    Pub,

    // Punctuation & Operators
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    ColonColon,
    Semi,
    Dot,
    DotDot,
    Arrow,
    FatArrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    EqEq,
    Bang,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,

    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, Vec<Diagnostic>> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut tokens = Vec::new();
    let mut errors = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Line comment
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Nested block comment
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                errors.push(Diagnostic::error(
                    "unterminated block comment",
                    Span::new(start, bytes.len()),
                ));
            }
            continue;
        }

        // String literal
        if b == b'"' {
            let start = i;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if c == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    match bytes[i] {
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        other => {
                            errors.push(Diagnostic::error(
                                format!("unknown escape sequence '\\{}'", other as char),
                                Span::new(i - 1, i + 1),
                            ));
                        }
                    }
                    i += 1;
                    continue;
                }
                let ch = source[i..].chars().next().unwrap();
                s.push(ch);
                i += ch.len_utf8();
            }
            if !closed {
                errors.push(Diagnostic::error(
                    "unterminated string literal",
                    Span::new(start, bytes.len()),
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Str(s),
                span: Span::new(start, i),
            });
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            let mut num = String::new();
            let mut is_float = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_digit() {
                    num.push(c as char);
                    i += 1;
                } else if c == b'_' {
                    i += 1;
                } else if c == b'.'
                    && !is_float
                    && i + 1 < bytes.len()
                    && bytes[i + 1].is_ascii_digit()
                {
                    is_float = true;
                    num.push('.');
                    i += 1;
                } else {
                    break;
                }
            }
            let span = Span::new(start, i);
            if is_float {
                tokens.push(Token {
                    kind: TokenKind::Float(num),
                    span,
                });
            } else {
                match num.parse::<i64>() {
                    Ok(v) => tokens.push(Token {
                        kind: TokenKind::Int(v),
                        span,
                    }),
                    Err(_) => errors.push(Diagnostic::error("integer literal out of range", span)),
                }
            }
            continue;
        }

        // Identifier / Keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &source[start..i];
            let kind = match word {
                "fn" => TokenKind::Fn,
                "let" => TokenKind::Let,
                "mut" => TokenKind::Mut,
                "inout" => TokenKind::Inout,
                "struct" => TokenKind::Struct,
                "enum" => TokenKind::Enum,
                "match" => TokenKind::Match,
                "impl" => TokenKind::Impl,
                "trait" => TokenKind::Trait,
                "self" => TokenKind::SelfKw,
                "copy" => TokenKind::Copy,
                "extern" => TokenKind::Extern,
                "mod" => TokenKind::Mod,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "loop" => TokenKind::Loop,
                "break" => TokenKind::Break,
                "continue" => TokenKind::Continue,
                "return" => TokenKind::Return,
                "become" => TokenKind::Become,
                "arena" => TokenKind::Arena,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                "pub" => TokenKind::Pub,
                _ => TokenKind::Ident(word.to_string()),
            };
            tokens.push(Token {
                kind,
                span: Span::new(start, i),
            });
            continue;
        }

        // Two-char & single-char punctuation
        let start = i;
        let next = bytes.get(i + 1).copied();
        let (kind, len) = match (b, next) {
            (b'-', Some(b'>')) => (TokenKind::Arrow, 2),
            (b'=', Some(b'>')) => (TokenKind::FatArrow, 2),
            (b':', Some(b':')) => (TokenKind::ColonColon, 2),
            (b'.', Some(b'.')) => (TokenKind::DotDot, 2),
            (b'=', Some(b'=')) => (TokenKind::EqEq, 2),
            (b'!', Some(b'=')) => (TokenKind::BangEq, 2),
            (b'<', Some(b'=')) => (TokenKind::LtEq, 2),
            (b'>', Some(b'=')) => (TokenKind::GtEq, 2),
            (b'&', Some(b'&')) => (TokenKind::AndAnd, 2),
            (b'|', Some(b'|')) => (TokenKind::OrOr, 2),
            (b'(', _) => (TokenKind::LParen, 1),
            (b')', _) => (TokenKind::RParen, 1),
            (b'{', _) => (TokenKind::LBrace, 1),
            (b'}', _) => (TokenKind::RBrace, 1),
            (b'[', _) => (TokenKind::LBracket, 1),
            (b']', _) => (TokenKind::RBracket, 1),
            (b',', _) => (TokenKind::Comma, 1),
            (b':', _) => (TokenKind::Colon, 1),
            (b';', _) => (TokenKind::Semi, 1),
            (b'.', _) => (TokenKind::Dot, 1),
            (b'+', _) => (TokenKind::Plus, 1),
            (b'-', _) => (TokenKind::Minus, 1),
            (b'*', _) => (TokenKind::Star, 1),
            (b'/', _) => (TokenKind::Slash, 1),
            (b'%', _) => (TokenKind::Percent, 1),
            (b'=', _) => (TokenKind::Eq, 1),
            (b'!', _) => (TokenKind::Bang, 1),
            (b'<', _) => (TokenKind::Lt, 1),
            (b'>', _) => (TokenKind::Gt, 1),
            _ => {
                let ch = source[i..].chars().next().unwrap();
                errors.push(Diagnostic::error(
                    format!("unexpected character '{ch}'"),
                    Span::new(i, i + ch.len_utf8()),
                ));
                i += ch.len_utf8();
                continue;
            }
        };
        i += len;
        tokens.push(Token {
            kind,
            span: Span::new(start, i),
        });
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(bytes.len(), bytes.len()),
    });

    if errors.is_empty() {
        Ok(tokens)
    } else {
        Err(errors)
    }
}
