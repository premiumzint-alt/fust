use fust_ast::*;
use fust_diagnostics::{Diagnostic, Span};
use fust_lexer::{Token, TokenKind};

pub fn parse(tokens: &[Token]) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser {
        tokens,
        pos: 0,
        errors: Vec::new(),
    };
    let program = parser.parse_program();
    if parser.errors.is_empty() {
        Ok(program)
    } else {
        Err(parser.errors)
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    errors: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_next_kind(&self) -> &TokenKind {
        self.tokens
            .get(self.pos + 1)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn eat(&mut self, expected: &TokenKind) -> bool {
        if self.peek_kind() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &TokenKind, msg: &str) -> Option<Token> {
        if self.peek_kind() == expected {
            Some(self.advance())
        } else {
            let span = self.peek().span;
            self.errors
                .push(Diagnostic::error(msg.to_string(), span));
            None
        }
    }

    fn expect_ident(&mut self, msg: &str) -> Option<(String, Span)> {
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                let tok = self.advance();
                Some((name, tok.span))
            }
            _ => {
                let span = self.peek().span;
                self.errors.push(Diagnostic::error(msg.to_string(), span));
                None
            }
        }
    }

    fn synchronize(&mut self) {
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            if matches!(
                self.peek_kind(),
                TokenKind::Semi
                    | TokenKind::Fn
                    | TokenKind::Struct
                    | TokenKind::Enum
                    | TokenKind::Trait
                    | TokenKind::Impl
                    | TokenKind::Extern
                    | TokenKind::Mod
                    | TokenKind::Pub
                    | TokenKind::Copy
            ) {
                if matches!(self.peek_kind(), TokenKind::Semi) {
                    self.advance();
                }
                return;
            }
            self.advance();
        }
    }

    fn parse_program(&mut self) -> Program {
        let mut items = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            let is_pub = self.eat(&TokenKind::Pub);
            let is_copy = self.eat(&TokenKind::Copy);
            match self.peek_kind() {
                TokenKind::Fn => {
                    if is_copy {
                        let span = self.peek().span;
                        self.errors.push(Diagnostic::error(
                            "`copy` modifier is only valid on `struct` or `enum`",
                            span,
                        ));
                    }
                    if let Some(f) = self.parse_function(is_pub, false) {
                        items.push(Item::Function(f));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Struct => {
                    if let Some(s) = self.parse_struct(is_pub, is_copy) {
                        items.push(Item::Struct(s));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Enum => {
                    if let Some(e) = self.parse_enum(is_pub, is_copy) {
                        items.push(Item::Enum(e));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Trait => {
                    if let Some(t) = self.parse_trait(is_pub) {
                        items.push(Item::Trait(t));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Impl => {
                    if let Some(im) = self.parse_impl() {
                        items.push(Item::Impl(im));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Extern => {
                    if let Some(ef) = self.parse_extern_fn(is_pub) {
                        items.push(Item::ExternFn(ef));
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Mod => {
                    if let Some(m) = self.parse_mod() {
                        items.push(m);
                    } else {
                        self.synchronize();
                    }
                }
                _ => {
                    let span = self.peek().span;
                    self.errors.push(Diagnostic::error(
                        "expected item (`fn`, `struct`, `enum`, `trait`, `impl`, `extern`, or `mod`)",
                        span,
                    ));
                    self.advance();
                }
            }
        }
        Program { items }
    }

    fn parse_extern_fn(&mut self, is_pub: bool) -> Option<ExternFn> {
        let start = self.advance().span;
        if let TokenKind::Str(_) = self.peek_kind() {
            self.advance();
        }
        self.expect(&TokenKind::Fn, "expected `fn` after `extern`")?;
        let (name, _) = self.expect_ident("expected extern function name")?;
        self.expect(&TokenKind::LParen, "expected `(` after extern function name")?;
        let (_, _, params) = self.parse_fn_params(false)?;
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after extern function declaration")?
            .span;
        Some(ExternFn {
            is_pub,
            name,
            params,
            ret_ty,
            span: start.merge(end),
        })
    }

    fn parse_mod(&mut self) -> Option<Item> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected module name after `mod`")?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after module name")?
            .span;
        Some(Item::Mod {
            name,
            span: start.merge(end),
        })
    }

    fn parse_trait(&mut self, is_pub: bool) -> Option<TraitDef> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected trait name")?;
        self.expect(&TokenKind::LBrace, "expected `{` after trait name")?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let mstart = self.expect(&TokenKind::Fn, "expected `fn` in trait")?.span;
            let (mname, _) = self.expect_ident("expected method name")?;
            self.expect(&TokenKind::LParen, "expected `(` after method name")?;
            let (has_self, self_inout, params) = self.parse_fn_params(true)?;
            let ret_ty = if self.eat(&TokenKind::Arrow) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let mend = self
                .expect(&TokenKind::Semi, "expected `;` after trait method signature")?
                .span;
            methods.push(TraitMethodSig {
                name: mname,
                has_self,
                self_inout,
                params,
                ret_ty,
                span: mstart.merge(mend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close trait")?
            .span;
        Some(TraitDef {
            is_pub,
            name,
            methods,
            span: start.merge(end),
        })
    }

    fn parse_impl(&mut self) -> Option<ImplBlock> {
        let start = self.advance().span;
        let (first, _) = self.expect_ident("expected type or trait name after `impl`")?;
        let (trait_name, target_type) = if self.eat(&TokenKind::For) {
            let (t, _) = self.expect_ident("expected target type name after `for`")?;
            (Some(first), t)
        } else {
            (None, first)
        };
        self.expect(&TokenKind::LBrace, "expected `{` in `impl` block")?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let is_pub = self.eat(&TokenKind::Pub);
            if matches!(self.peek_kind(), TokenKind::Fn) {
                methods.push(self.parse_function(is_pub, true)?);
            } else {
                let span = self.peek().span;
                self.errors
                    .push(Diagnostic::error("expected `fn` in `impl` block", span));
                self.synchronize();
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `impl` block")?
            .span;
        Some(ImplBlock {
            trait_name,
            target_type,
            methods,
            span: start.merge(end),
        })
    }

    fn parse_type_params(&mut self) -> Option<Vec<String>> {
        if !self.eat(&TokenKind::Lt) {
            return Some(Vec::new());
        }
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Gt | TokenKind::Eof) {
            let (name, _) = self.expect_ident("expected generic type parameter name")?;
            params.push(name);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::Gt, "expected `>` to close generic parameters")?;
        Some(params)
    }

    fn parse_struct(&mut self, is_pub: bool, is_copy: bool) -> Option<StructDef> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected struct name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LBrace, "expected `{` after struct name")?;
        let mut fields = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let (fname, fstart) = self.expect_ident("expected field name")?;
            self.expect(&TokenKind::Colon, "expected `:` after field name")?;
            let ty = self.parse_type()?;
            let fend = ty.span();
            fields.push(FieldDef {
                name: fname,
                ty,
                span: fstart.merge(fend),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close struct")?
            .span;
        Some(StructDef {
            is_pub,
            is_copy,
            name,
            type_params,
            fields,
            span: start.merge(end),
        })
    }

    fn parse_enum(&mut self, is_pub: bool, is_copy: bool) -> Option<EnumDef> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected enum name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LBrace, "expected `{` after enum name")?;
        let mut variants = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let (vname, vstart) = self.expect_ident("expected variant name")?;
            let mut fields = Vec::new();
            let mut vend = vstart;
            if self.eat(&TokenKind::LParen) {
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    fields.push(self.parse_type()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                vend = self
                    .expect(&TokenKind::RParen, "expected `)` after variant fields")?
                    .span;
            }
            variants.push(VariantDef {
                name: vname,
                fields,
                span: vstart.merge(vend),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close enum")?
            .span;
        Some(EnumDef {
            is_pub,
            is_copy,
            name,
            type_params,
            variants,
            span: start.merge(end),
        })
    }

    fn parse_fn_params(&mut self, allow_self: bool) -> Option<(bool, bool, Vec<Param>)> {
        let mut has_self = false;
        let mut self_inout = false;
        let mut params = Vec::new();

        if allow_self {
            if self.eat(&TokenKind::SelfKw) {
                has_self = true;
                let _ = self.eat(&TokenKind::Comma);
            } else if matches!(self.peek_kind(), TokenKind::Inout)
                && matches!(self.peek_next_kind(), TokenKind::SelfKw)
            {
                self.advance();
                self.advance();
                has_self = true;
                self_inout = true;
                let _ = self.eat(&TokenKind::Comma);
            }
        }

        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let pstart = self.peek().span;
            let is_inout = self.eat(&TokenKind::Inout);
            let is_mut = self.eat(&TokenKind::Mut);
            let (pname, _) = self.expect_ident("expected parameter name")?;
            self.expect(&TokenKind::Colon, "expected `:` after parameter name")?;
            let ty = self.parse_type()?;
            let pend = ty.span();
            params.push(Param {
                is_inout,
                is_mut,
                name: pname,
                ty,
                span: pstart.merge(pend),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "expected `)` after parameters")?;
        Some((has_self, self_inout, params))
    }

    fn parse_function(&mut self, is_pub: bool, allow_self: bool) -> Option<Function> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected function name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LParen, "expected `(` after function name")?;
        let (has_self, self_inout, params) = self.parse_fn_params(allow_self)?;
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Some(Function {
            is_pub,
            name,
            type_params,
            has_self,
            self_inout,
            params,
            ret_ty,
            body,
            span,
        })
    }

    fn parse_type(&mut self) -> Option<TypeExpr> {
        if self.eat(&TokenKind::LParen) {
            let start = self.tokens[self.pos - 1].span;
            let end = self.expect(&TokenKind::RParen, "expected `)` in unit type")?.span;
            return Some(TypeExpr::Unit(start.merge(end)));
        }
        if self.eat(&TokenKind::LBracket) {
            let start = self.tokens[self.pos - 1].span;
            let elem = self.parse_type()?;
            self.expect(&TokenKind::Semi, "expected `;` in array type `[T; N]`")?;
            let len = match self.peek_kind().clone() {
                TokenKind::Int(v) if v >= 0 => {
                    self.advance();
                    v as usize
                }
                _ => {
                    let span = self.peek().span;
                    self.errors
                        .push(Diagnostic::error("expected array length integer", span));
                    return None;
                }
            };
            let end = self
                .expect(&TokenKind::RBracket, "expected `]` after array type")?
                .span;
            return Some(TypeExpr::Array {
                elem: Box::new(elem),
                len,
                span: start.merge(end),
            });
        }
        let (name, start) = self.expect_ident("expected type name")?;
        let mut args = Vec::new();
        let mut end = start;
        if self.eat(&TokenKind::Lt) {
            while !matches!(self.peek_kind(), TokenKind::Gt | TokenKind::Eof) {
                args.push(self.parse_type()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            end = self
                .expect(&TokenKind::Gt, "expected `>` to close generic type arguments")?
                .span;
        }
        Some(TypeExpr::Named {
            name,
            args,
            span: start.merge(end),
        })
    }

    fn parse_block(&mut self) -> Option<Block> {
        let start = self.expect(&TokenKind::LBrace, "expected `{`")?.span;
        let mut stmts = Vec::new();
        let mut tail = None;

        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            match self.peek_kind() {
                TokenKind::Let => {
                    if let Some(s) = self.parse_let() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::While => {
                    if let Some(s) = self.parse_while() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::For => {
                    if let Some(s) = self.parse_for() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Loop => {
                    if let Some(s) = self.parse_loop() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Arena => {
                    if let Some(s) = self.parse_arena() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Return => {
                    if let Some(s) = self.parse_return() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Become => {
                    if let Some(s) = self.parse_become() {
                        stmts.push(s);
                    } else {
                        self.synchronize();
                    }
                }
                TokenKind::Break => {
                    let s = self.advance().span;
                    self.expect(&TokenKind::Semi, "expected `;` after `break`");
                    stmts.push(Stmt::Break(s));
                }
                TokenKind::Continue => {
                    let s = self.advance().span;
                    self.expect(&TokenKind::Semi, "expected `;` after `continue`");
                    stmts.push(Stmt::Continue(s));
                }
                _ => {
                    let Some(expr) = self.parse_expr(0) else {
                        self.synchronize();
                        continue;
                    };
                    if self.eat(&TokenKind::Eq) {
                        let Some(val) = self.parse_expr(0) else {
                            self.synchronize();
                            continue;
                        };
                        let end = self
                            .expect(&TokenKind::Semi, "expected `;` after assignment")
                            .map(|t| t.span)
                            .unwrap_or(val.span);
                        let span = expr.span.merge(end);
                        stmts.push(Stmt::Assign {
                            target: expr,
                            value: val,
                            span,
                        });
                    } else if self.eat(&TokenKind::Semi) {
                        stmts.push(Stmt::Expr(expr));
                    } else if matches!(
                        expr.kind,
                        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
                    ) && !matches!(self.peek_kind(), TokenKind::RBrace)
                    {
                        stmts.push(Stmt::Expr(expr));
                    } else if matches!(self.peek_kind(), TokenKind::RBrace) {
                        tail = Some(Box::new(expr));
                        break;
                    } else {
                        let span = self.peek().span;
                        self.errors.push(Diagnostic::error(
                            "expected `;` after expression",
                            span,
                        ));
                        self.synchronize();
                    }
                }
            }
        }

        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close block")?
            .span;
        Some(Block {
            stmts,
            tail,
            span: start.merge(end),
        })
    }

    fn parse_let(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let is_mut = self.eat(&TokenKind::Mut);
        let (name, _) = self.expect_ident("expected variable name after `let`")?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "expected `=` in `let` binding")?;
        let init = self.parse_expr(0)?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after `let` binding")?
            .span;
        Some(Stmt::Let {
            is_mut,
            name,
            ty,
            init,
            span: start.merge(end),
        })
    }

    fn parse_while(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let cond = self.parse_expr_no_struct()?;
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Some(Stmt::While { cond, body, span })
    }

    fn parse_for(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let (var, _) = self.expect_ident("expected loop variable after `for`")?;
        self.expect(&TokenKind::In, "expected `in` in `for` loop")?;
        let range_start = self.parse_expr_no_struct()?;
        self.expect(&TokenKind::DotDot, "expected `..` in range `for` loop")?;
        let range_end = self.parse_expr_no_struct()?;
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Some(Stmt::ForRange {
            var,
            start: range_start,
            end: range_end,
            body,
            span,
        })
    }

    fn parse_loop(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Some(Stmt::Loop { body, span })
    }

    fn parse_arena(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let (name, _) = self.expect_ident("expected arena region name after `arena`")?;
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Some(Stmt::Arena { name, body, span })
    }

    fn parse_return(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let value = if matches!(self.peek_kind(), TokenKind::Semi) {
            None
        } else {
            Some(self.parse_expr(0)?)
        };
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after `return`")?
            .span;
        Some(Stmt::Return {
            value,
            span: start.merge(end),
        })
    }

    fn parse_become(&mut self) -> Option<Stmt> {
        let start = self.advance().span;
        let call = self.parse_expr(0)?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after `become`")?
            .span;
        Some(Stmt::Become {
            call,
            span: start.merge(end),
        })
    }

    fn parse_expr_no_struct(&mut self) -> Option<Expr> {
        self.parse_expr_impl(0, false)
    }

    fn parse_expr(&mut self, min_bp: u8) -> Option<Expr> {
        self.parse_expr_impl(min_bp, true)
    }

    fn parse_expr_impl(&mut self, min_bp: u8, allow_struct: bool) -> Option<Expr> {
        let mut lhs = self.parse_prefix(allow_struct)?;

        loop {
            loop {
                if self.eat(&TokenKind::Dot) {
                    let (field, fspan) = self.expect_ident("expected field or method name after `.`")?;
                    if self.eat(&TokenKind::LParen) {
                        let args = self.parse_call_args()?;
                        let end = self.tokens[self.pos - 1].span;
                        lhs = Expr {
                            kind: ExprKind::MethodCall {
                                receiver: Box::new(lhs.clone()),
                                method: field,
                                args,
                            },
                            span: lhs.span.merge(end),
                        };
                    } else {
                        let span = lhs.span.merge(fspan);
                        lhs = Expr {
                            kind: ExprKind::Field {
                                base: Box::new(lhs),
                                field,
                            },
                            span,
                        };
                    }
                } else if self.eat(&TokenKind::LBracket) {
                    let idx = self.parse_expr(0)?;
                    let end = self
                        .expect(&TokenKind::RBracket, "expected `]` after index")?
                        .span;
                    let span = lhs.span.merge(end);
                    lhs = Expr {
                        kind: ExprKind::Index {
                            base: Box::new(lhs),
                            index: Box::new(idx),
                        },
                        span,
                    };
                } else {
                    break;
                }
            }

            let op = match self.peek_kind() {
                TokenKind::OrOr => BinaryOp::Or,
                TokenKind::AndAnd => BinaryOp::And,
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::Ne,
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::LtEq => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::GtEq => BinaryOp::Ge,
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Rem,
                _ => break,
            };

            let (l_bp, r_bp) = infix_bp(op);
            if l_bp < min_bp {
                break;
            }
            self.advance();
            let rhs = self.parse_expr_impl(r_bp, allow_struct)?;
            let span = lhs.span.merge(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            };
        }

        Some(lhs)
    }

    fn parse_prefix(&mut self, allow_struct: bool) -> Option<Expr> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::Int(v),
                    span: tok.span,
                })
            }
            TokenKind::Float(s) => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::Float(s),
                    span: tok.span,
                })
            }
            TokenKind::Str(s) => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::Str(s),
                    span: tok.span,
                })
            }
            TokenKind::True => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::Bool(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::Bool(false),
                    span: tok.span,
                })
            }
            TokenKind::SelfKw => {
                self.advance();
                Some(Expr {
                    kind: ExprKind::SelfVal,
                    span: tok.span,
                })
            }
            TokenKind::LBracket => {
                self.advance();
                if self.eat(&TokenKind::RBracket) {
                    let end = self.tokens[self.pos - 1].span;
                    return Some(Expr {
                        kind: ExprKind::ArrayLit { elems: Vec::new() },
                        span: tok.span.merge(end),
                    });
                }
                let first = self.parse_expr(0)?;
                if self.eat(&TokenKind::Semi) {
                    let count = match self.peek_kind().clone() {
                        TokenKind::Int(v) if v >= 0 => {
                            self.advance();
                            v as usize
                        }
                        _ => {
                            let s = self.peek().span;
                            self.errors
                                .push(Diagnostic::error("expected array repeat count", s));
                            return None;
                        }
                    };
                    let end = self
                        .expect(&TokenKind::RBracket, "expected `]` after array repeat")?
                        .span;
                    return Some(Expr {
                        kind: ExprKind::ArrayRepeat {
                            val: Box::new(first),
                            count,
                        },
                        span: tok.span.merge(end),
                    });
                }
                let mut elems = vec![first];
                while self.eat(&TokenKind::Comma) {
                    if matches!(self.peek_kind(), TokenKind::RBracket) {
                        break;
                    }
                    elems.push(self.parse_expr(0)?);
                }
                let end = self
                    .expect(&TokenKind::RBracket, "expected `]` after array literal")?
                    .span;
                Some(Expr {
                    kind: ExprKind::ArrayLit { elems },
                    span: tok.span.merge(end),
                })
            }
            TokenKind::Minus => {
                self.advance();
                let rhs = self.parse_expr_impl(11, allow_struct)?;
                let span = tok.span.merge(rhs.span);
                Some(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(rhs),
                    },
                    span,
                })
            }
            TokenKind::Bang => {
                self.advance();
                let rhs = self.parse_expr_impl(11, allow_struct)?;
                let span = tok.span.merge(rhs.span);
                Some(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(rhs),
                    },
                    span,
                })
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr(0)?;
                self.expect(&TokenKind::RParen, "expected `)`")?;
                Some(inner)
            }
            TokenKind::If => self.parse_if(),
            TokenKind::Match => self.parse_match(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Some(Expr {
                    kind: ExprKind::Block(block),
                    span,
                })
            }
            TokenKind::Ident(name) => {
                self.advance();
                if self.eat(&TokenKind::ColonColon) {
                    if self.eat(&TokenKind::Lt) {
                        let mut type_args = Vec::new();
                        while !matches!(self.peek_kind(), TokenKind::Gt | TokenKind::Eof) {
                            type_args.push(self.parse_type()?);
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        self.expect(&TokenKind::Gt, "expected `>` in turbofish")?;
                        self.expect(&TokenKind::LParen, "expected `(` after turbofish")?;
                        let args = self.parse_call_args()?;
                        let end = self.tokens[self.pos - 1].span;
                        return Some(Expr {
                            kind: ExprKind::Call {
                                callee: name,
                                type_args,
                                args,
                            },
                            span: tok.span.merge(end),
                        });
                    }
                    let (variant, vspan) = self.expect_ident("expected variant name after `::`")?;
                    if self.eat(&TokenKind::LParen) {
                        let args = self.parse_call_args()?;
                        let end = self.tokens[self.pos - 1].span;
                        return Some(Expr {
                            kind: ExprKind::PathCall {
                                enum_name: name,
                                variant,
                                args,
                            },
                            span: tok.span.merge(end),
                        });
                    }
                    return Some(Expr {
                        kind: ExprKind::PathUnit {
                            enum_name: name,
                            variant,
                        },
                        span: tok.span.merge(vspan),
                    });
                }
                if self.eat(&TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    let end = self.tokens[self.pos - 1].span;
                    Some(Expr {
                        kind: ExprKind::Call {
                            callee: name,
                            type_args: Vec::new(),
                            args,
                        },
                        span: tok.span.merge(end),
                    })
                } else if allow_struct
                    && matches!(self.peek_kind(), TokenKind::LBrace)
                    && matches!(self.peek_next_kind(), TokenKind::Ident(_) | TokenKind::RBrace)
                {
                    self.advance();
                    let mut fields = Vec::new();
                    while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                        let (fname, _) = self.expect_ident("expected field name in struct literal")?;
                        self.expect(&TokenKind::Colon, "expected `:` after field name")?;
                        let val = self.parse_expr(0)?;
                        fields.push((fname, val));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self
                        .expect(&TokenKind::RBrace, "expected `}` after struct literal")?
                        .span;
                    Some(Expr {
                        kind: ExprKind::StructLit { name, fields },
                        span: tok.span.merge(end),
                    })
                } else {
                    Some(Expr {
                        kind: ExprKind::Ident(name),
                        span: tok.span,
                    })
                }
            }
            _ => {
                self.errors.push(Diagnostic::error(
                    "expected expression",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_call_args(&mut self) -> Option<Vec<Expr>> {
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            args.push(self.parse_expr(0)?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "expected `)` after call arguments")?;
        Some(args)
    }

    fn parse_if(&mut self) -> Option<Expr> {
        let start = self.advance().span;
        let cond = self.parse_expr_no_struct()?;
        let then_branch = self.parse_block()?;
        let mut end = then_branch.span;
        let else_branch = if self.eat(&TokenKind::Else) {
            if matches!(self.peek_kind(), TokenKind::If) {
                let nested = self.parse_if()?;
                end = nested.span;
                Some(Block {
                    stmts: Vec::new(),
                    tail: Some(Box::new(nested)),
                    span: end,
                })
            } else {
                let b = self.parse_block()?;
                end = b.span;
                Some(b)
            }
        } else {
            None
        };
        Some(Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then_branch,
                else_branch,
            },
            span: start.merge(end),
        })
    }

    fn parse_match(&mut self) -> Option<Expr> {
        let start = self.advance().span;
        let scrutinee = self.parse_expr_no_struct()?;
        self.expect(&TokenKind::LBrace, "expected `{` after `match` expression")?;
        let mut arms = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let pat = self.parse_pattern()?;
            let pspan = match &pat {
                Pattern::Wildcard(s)
                | Pattern::Int(_, s)
                | Pattern::Bool(_, s)
                | Pattern::Ident(_, s)
                | Pattern::Variant { span: s, .. } => *s,
            };
            self.expect(&TokenKind::FatArrow, "expected `=>` after match pattern")?;
            let body = self.parse_expr(0)?;
            let is_block = matches!(body.kind, ExprKind::Block(_));
            let arm_span = pspan.merge(body.span);
            arms.push(MatchArm {
                pattern: pat,
                body,
                span: arm_span,
            });
            if !self.eat(&TokenKind::Comma) && !is_block && !matches!(self.peek_kind(), TokenKind::RBrace) {
                self.errors.push(Diagnostic::error(
                    "expected `,` after match arm",
                    self.peek().span,
                ));
                break;
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `match`")?
            .span;
        Some(Expr {
            kind: ExprKind::Match {
                scrutinee: Box::new(scrutinee),
                arms,
            },
            span: start.merge(end),
        })
    }

    fn parse_pattern(&mut self) -> Option<Pattern> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Some(Pattern::Int(v, tok.span))
            }
            TokenKind::Minus => {
                self.advance();
                if let TokenKind::Int(v) = self.peek_kind().clone() {
                    let s = self.advance().span;
                    Some(Pattern::Int(-v, tok.span.merge(s)))
                } else {
                    self.errors
                        .push(Diagnostic::error("expected integer after `-` in pattern", tok.span));
                    None
                }
            }
            TokenKind::True => {
                self.advance();
                Some(Pattern::Bool(true, tok.span))
            }
            TokenKind::False => {
                self.advance();
                Some(Pattern::Bool(false, tok.span))
            }
            TokenKind::Ident(name) => {
                self.advance();
                if name == "_" {
                    return Some(Pattern::Wildcard(tok.span));
                }
                if self.eat(&TokenKind::ColonColon) {
                    let (variant, mut vend) =
                        self.expect_ident("expected variant name after `::` in pattern")?;
                    let mut bindings = Vec::new();
                    if self.eat(&TokenKind::LParen) {
                        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                            let (b, _) = self.expect_ident("expected binding name in pattern")?;
                            bindings.push(b);
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        vend = self
                            .expect(&TokenKind::RParen, "expected `)` in variant pattern")?
                            .span;
                    }
                    Some(Pattern::Variant {
                        enum_name: Some(name),
                        variant,
                        bindings,
                        span: tok.span.merge(vend),
                    })
                } else if self.eat(&TokenKind::LParen) {
                    let mut bindings = Vec::new();
                    while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                        let (b, _) = self.expect_ident("expected binding name in pattern")?;
                        bindings.push(b);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    let vend = self
                        .expect(&TokenKind::RParen, "expected `)` in variant pattern")?
                        .span;
                    Some(Pattern::Variant {
                        enum_name: None,
                        variant: name,
                        bindings,
                        span: tok.span.merge(vend),
                    })
                } else {
                    Some(Pattern::Ident(name, tok.span))
                }
            }
            _ => {
                self.errors
                    .push(Diagnostic::error("expected pattern in `match` arm", tok.span));
                None
            }
        }
    }
}

fn infix_bp(op: BinaryOp) -> (u8, u8) {
    match op {
        BinaryOp::Or => (1, 2),
        BinaryOp::And => (3, 4),
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            (5, 6)
        }
        BinaryOp::Add | BinaryOp::Sub => (7, 8),
        BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => (9, 10),
    }
}
