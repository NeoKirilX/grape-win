use crate::ast::*;
use crate::lexer::{tokenize, TokKind, Token};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    cur_object: Option<String>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            cur_object: None,
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_kind(&self) -> &TokKind {
        &self.peek().kind
    }

    fn peek_at(&self, offset: usize) -> &TokKind {
        let idx = (self.pos + offset).min(self.tokens.len() - 1);
        &self.tokens[idx].kind
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek_kind(), TokKind::Newline) {
            self.bump();
        }
    }

    fn expect(&mut self, expected: &TokKind) -> Result<Token, String> {
        if self.peek_kind() == expected {
            Ok(self.bump())
        } else {
            let p = self.peek();
            Err(format!(
                "Parse error at line {}, col {}: expected {:?}, found {:?}",
                p.span.line, p.span.col, expected, p.kind
            ))
        }
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        match self.bump().kind {
            TokKind::Ident(s) => Ok(s),
            other => {
                let p = self.peek();
                Err(format!(
                    "Parse error at line {}, col {}: expected identifier, found {:?}",
                    p.span.line, p.span.col, other
                ))
            }
        }
    }

    fn parse_ty(&mut self) -> Result<Ty, String> {
        let name = self.expect_ident()?;
        Ok(match name.as_str() {
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "int" | "long" => Ty::I64,
            "bool" | "boolean" => Ty::Bool,
            "String" | "str" => Ty::Str,
            "void" => Ty::Void,
            _ => Ty::I64,
        })
    }

    pub fn parse_program(&mut self) -> Result<Program, String> {
        let mut globals = Vec::new();
        let mut functions = Vec::new();
        let mut top_stmts: Vec<Stmt> = Vec::new();

        self.skip_newlines();
        while !matches!(self.peek_kind(), TokKind::Eof) {
            match self.peek_kind() {
                TokKind::Package | TokKind::Module | TokKind::Import => {
                    // Consume header/import line
                    while !matches!(self.peek_kind(), TokKind::Newline | TokKind::Eof) {
                        self.bump();
                    }
                    self.skip_newlines();
                }
                TokKind::Object | TokKind::Class => {
                    self.bump();
                    let obj_name = self.expect_ident()?;
                    self.expect(&TokKind::Colon)?;
                    self.expect(&TokKind::Newline)?;
                    self.expect(&TokKind::Indent)?;
                    self.cur_object = Some(obj_name.clone());
                    while !matches!(self.peek_kind(), TokKind::Dedent | TokKind::Eof) {
                        self.skip_newlines();
                        if matches!(self.peek_kind(), TokKind::Dedent | TokKind::Eof) {
                            break;
                        }
                        if matches!(self.peek_kind(), TokKind::Static) {
                            self.bump();
                        }
                        match self.peek_kind() {
                            TokKind::Fn | TokKind::Override => {
                                functions.push(self.parse_fn()?);
                            }
                            TokKind::Val | TokKind::Var => {
                                let g = self.parse_global()?;
                                globals.push(g);
                            }
                            TokKind::Pass => {
                                self.bump();
                                self.skip_newlines();
                            }
                            _ => {
                                return Err(format!(
                                    "Unexpected token {:?} inside object '{}' at line {}",
                                    self.peek_kind(),
                                    obj_name,
                                    self.peek().span.line
                                ));
                            }
                        }
                    }
                    if matches!(self.peek_kind(), TokKind::Dedent) {
                        self.bump();
                    }
                    self.cur_object = None;
                }
                TokKind::Fn => {
                    functions.push(self.parse_fn()?);
                }
                TokKind::Val | TokKind::Var => {
                    globals.push(self.parse_global()?);
                }
                TokKind::Test => {
                    // Parse inline `test "name":` as a synthetic function ignored unless called
                    self.bump();
                    let tname = match self.bump().kind {
                        TokKind::Str(s) => s,
                        other => return Err(format!("Expected test name string, got {:?}", other)),
                    };
                    self.expect(&TokKind::Colon)?;
                    let body = self.parse_block()?;
                    functions.push(Function {
                        name: format!("__test_{}", tname.replace(' ', "_")),
                        params: vec![],
                        ret: Ty::Void,
                        body,
                    });
                }
                _ => {
                    top_stmts.push(self.parse_stmt()?);
                }
            }
            self.skip_newlines();
        }

        // If user wrote top-level statements without `fn main()`, wrap them in `main`!
        if !top_stmts.is_empty() {
            if let Some(m) = functions.iter_mut().find(|f| f.name == "main") {
                top_stmts.append(&mut m.body);
                m.body = top_stmts;
            } else {
                functions.push(Function {
                    name: "main".to_string(),
                    params: vec![],
                    ret: Ty::Void,
                    body: top_stmts,
                });
            }
        }

        Ok(Program { globals, functions })
    }

    fn mangle(&self, name: &str) -> String {
        if let Some(obj) = &self.cur_object {
            format!("{}.{}", obj, name)
        } else {
            name.to_string()
        }
    }

    fn parse_global(&mut self) -> Result<GlobalVar, String> {
        self.bump(); // val / var
        let raw_name = self.expect_ident()?;
        let name = self.mangle(&raw_name);
        let ty = if matches!(self.peek_kind(), TokKind::Colon) {
            self.bump();
            self.parse_ty()?
        } else {
            Ty::I64
        };
        self.expect(&TokKind::Eq)?;
        let init = self.parse_expr()?;
        self.skip_newlines();
        Ok(GlobalVar { name, ty, init })
    }

    fn parse_fn(&mut self) -> Result<Function, String> {
        if matches!(self.peek_kind(), TokKind::Override | TokKind::Static) {
            self.bump();
        }
        self.expect(&TokKind::Fn)?;
        let raw_name = self.expect_ident()?;
        let name = self.mangle(&raw_name);
        self.expect(&TokKind::LParen)?;
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokKind::RParen) {
            let pname = self.expect_ident()?;
            let ty = if matches!(self.peek_kind(), TokKind::Colon) {
                self.bump();
                self.parse_ty()?
            } else {
                Ty::I64
            };
            params.push(Param { name: pname, ty });
            if matches!(self.peek_kind(), TokKind::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&TokKind::RParen)?;
        let ret = if matches!(self.peek_kind(), TokKind::Arrow) {
            self.bump();
            if matches!(self.peek_kind(), TokKind::Void) {
                self.bump();
                Ty::Void
            } else {
                self.parse_ty()?
            }
        } else {
            Ty::Void
        };

        let body = if matches!(self.peek_kind(), TokKind::Eq) {
            // Single-expression function: `fn sq(x: i64) -> i64 = x * x`
            self.bump();
            let e = self.parse_expr()?;
            self.skip_newlines();
            vec![Stmt::Return(Some(e))]
        } else {
            self.expect(&TokKind::Colon)?;
            self.parse_block()?
        };

        Ok(Function {
            name,
            params,
            ret,
            body,
        })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        // Support both single-line `if cond: stmt` and indented blocks
        if !matches!(self.peek_kind(), TokKind::Newline) {
            let s = self.parse_stmt()?;
            return Ok(vec![s]);
        }
        self.skip_newlines();
        self.expect(&TokKind::Indent)?;
        let mut body = Vec::new();
        while !matches!(self.peek_kind(), TokKind::Dedent | TokKind::Eof) {
            self.skip_newlines();
            if matches!(self.peek_kind(), TokKind::Dedent | TokKind::Eof) {
                break;
            }
            body.push(self.parse_stmt()?);
        }
        if matches!(self.peek_kind(), TokKind::Dedent) {
            self.bump();
        }
        Ok(body)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        let sp = self.peek().span.clone();
        match self.peek_kind().clone() {
            TokKind::Val | TokKind::Var => {
                let mutable = matches!(self.bump().kind, TokKind::Var);
                let name = self.expect_ident()?;
                let ty = if matches!(self.peek_kind(), TokKind::Colon) {
                    self.bump();
                    Some(self.parse_ty()?)
                } else {
                    None
                };
                self.expect(&TokKind::Eq)?;
                let init = self.parse_expr()?;
                self.skip_newlines();
                Ok(Stmt::VarDecl {
                    name,
                    mutable,
                    ty,
                    init,
                })
            }
            TokKind::If => {
                self.bump();
                let cond = self.parse_expr()?;
                self.expect(&TokKind::Colon)?;
                let then_body = self.parse_block()?;
                let mut elifs = Vec::new();
                while matches!(self.peek_kind(), TokKind::Elif) {
                    self.bump();
                    let ec = self.parse_expr()?;
                    self.expect(&TokKind::Colon)?;
                    let eb = self.parse_block()?;
                    elifs.push((ec, eb));
                }
                let else_body = if matches!(self.peek_kind(), TokKind::Else) {
                    self.bump();
                    self.expect(&TokKind::Colon)?;
                    self.parse_block()?
                } else {
                    vec![]
                };
                Ok(Stmt::If {
                    cond,
                    then_body,
                    elifs,
                    else_body,
                })
            }
            TokKind::While => {
                self.bump();
                let cond = self.parse_expr()?;
                self.expect(&TokKind::Colon)?;
                let body = self.parse_block()?;
                Ok(Stmt::While { cond, body })
            }
            TokKind::For => {
                self.bump();
                let var = self.expect_ident()?;
                self.expect(&TokKind::In)?;
                let start = self.parse_expr()?;
                let inclusive = match self.bump().kind {
                    TokKind::DotDot => false,
                    TokKind::DotDotEq => true,
                    other => {
                        return Err(format!(
                            "Expected '..' or '..=' in for-range at line {}, found {:?}",
                            sp.line, other
                        ))
                    }
                };
                let end = self.parse_expr()?;
                self.expect(&TokKind::Colon)?;
                let body = self.parse_block()?;
                Ok(Stmt::ForRange {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                })
            }
            TokKind::Return => {
                self.bump();
                if matches!(self.peek_kind(), TokKind::Newline | TokKind::Dedent | TokKind::Eof) {
                    self.skip_newlines();
                    Ok(Stmt::Return(None))
                } else {
                    let e = self.parse_expr()?;
                    self.skip_newlines();
                    Ok(Stmt::Return(Some(e)))
                }
            }
            TokKind::Break => {
                self.bump();
                self.skip_newlines();
                Ok(Stmt::Break)
            }
            TokKind::Continue => {
                self.bump();
                self.skip_newlines();
                Ok(Stmt::Continue)
            }
            TokKind::Pass => {
                self.bump();
                self.skip_newlines();
                Ok(Stmt::Pass)
            }
            TokKind::Assert => {
                self.bump();
                let cond = self.parse_expr()?;
                self.skip_newlines();
                Ok(Stmt::Assert {
                    cond,
                    line: sp.line,
                })
            }
            TokKind::Ident(_) => {
                // Check assignment: `x = expr` or `x += expr` or `Obj.x = expr`
                if matches!(
                    self.peek_at(1),
                    TokKind::Eq
                        | TokKind::PlusEq
                        | TokKind::MinusEq
                        | TokKind::StarEq
                        | TokKind::SlashEq
                        | TokKind::PercentEq
                        | TokKind::AmpEq
                        | TokKind::PipeEq
                        | TokKind::CaretEq
                        | TokKind::ShlEq
                        | TokKind::ShrEq
                ) {
                    let name = self.expect_ident()?;
                    let op = self.bump().kind;
                    let rhs = self.parse_expr()?;
                    self.skip_newlines();
                    let expr = desugar_assign(&name, op, rhs);
                    return Ok(Stmt::Assign { name, expr });
                }
                if matches!(self.peek_at(1), TokKind::Dot)
                    && matches!(self.peek_at(2), TokKind::Ident(_))
                    && matches!(
                        self.peek_at(3),
                        TokKind::Eq
                            | TokKind::PlusEq
                            | TokKind::MinusEq
                            | TokKind::StarEq
                            | TokKind::SlashEq
                            | TokKind::PercentEq
                            | TokKind::AmpEq
                            | TokKind::PipeEq
                            | TokKind::CaretEq
                            | TokKind::ShlEq
                            | TokKind::ShrEq
                    )
                {
                    let obj = self.expect_ident()?;
                    self.bump(); // .
                    let fld = self.expect_ident()?;
                    let name = format!("{}.{}", obj, fld);
                    let op = self.bump().kind;
                    let rhs = self.parse_expr()?;
                    self.skip_newlines();
                    let expr = desugar_assign(&name, op, rhs);
                    return Ok(Stmt::Assign { name, expr });
                }
                let e = self.parse_expr()?;
                self.skip_newlines();
                Ok(Stmt::Expr(e))
            }
            _ => {
                let e = self.parse_expr()?;
                self.skip_newlines();
                Ok(Stmt::Expr(e))
            }
        }
    }

    pub fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let cond = self.parse_or()?;
        if matches!(self.peek_kind(), TokKind::Question) {
            self.bump();
            let then_e = self.parse_expr()?;
            self.expect(&TokKind::Colon)?;
            let else_e = self.parse_ternary()?;
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_e: Box::new(then_e),
                else_e: Box::new(else_e),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek_kind(), TokKind::OrOr) {
            self.bump();
            let rhs = self.parse_and()?;
            lhs = Expr::Bin {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_cmp()?;
        while matches!(self.peek_kind(), TokKind::AndAnd) {
            self.bump();
            let rhs = self.parse_cmp()?;
            lhs = Expr::Bin {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek_kind() {
                TokKind::EqEq => BinOp::Eq,
                TokKind::Neq => BinOp::Neq,
                TokKind::Lt => BinOp::Lt,
                TokKind::Le => BinOp::Le,
                TokKind::Gt => BinOp::Gt,
                TokKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_add()?;
            lhs = Expr::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                TokKind::Plus => BinOp::Add,
                TokKind::Minus => BinOp::Sub,
                TokKind::Pipe => BinOp::BitOr,
                TokKind::Caret => BinOp::BitXor,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_mul()?;
            lhs = Expr::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokKind::Star => BinOp::Mul,
                TokKind::Slash => BinOp::Div,
                TokKind::Percent => BinOp::Rem,
                TokKind::Amp => BinOp::BitAnd,
                TokKind::Shl => BinOp::Shl,
                TokKind::Shr => BinOp::Shr,
                TokKind::UShr => BinOp::UShr,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_unary()?;
            lhs = Expr::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek_kind() {
            TokKind::Minus => {
                self.bump();
                Ok(Expr::Unary {
                    op: UnOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            TokKind::Bang => {
                self.bump();
                Ok(Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            TokKind::Tilde => {
                self.bump();
                Ok(Expr::Unary {
                    op: UnOp::BitNot,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let expr = self.parse_primary()?;
        // Optional `as Type` cast (no-op for unified 64-bit scalar backend)
        while matches!(self.peek_kind(), TokKind::As) {
            self.bump();
            let _ = self.parse_ty()?;
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let tok = self.bump();
        match tok.kind {
            TokKind::Int(n) => Ok(Expr::Int(n)),
            TokKind::True => Ok(Expr::Bool(true)),
            TokKind::False => Ok(Expr::Bool(false)),
            TokKind::Null => Ok(Expr::Int(0)),
            TokKind::Str(s) => Ok(Expr::Str(s)),
            TokKind::FStr(raw) => Ok(Expr::FStr(parse_fstr(&raw)?)),
            TokKind::LParen => {
                let e = self.parse_expr()?;
                self.expect(&TokKind::RParen)?;
                Ok(e)
            }
            TokKind::Ident(mut name) => {
                // Support dotted names like `Math.add(1, 2)` or `C.MAX`
                if matches!(self.peek_kind(), TokKind::Dot) {
                    self.bump();
                    let member = self.expect_ident()?;
                    name = format!("{}.{}", name, member);
                }
                if matches!(self.peek_kind(), TokKind::LParen) {
                    self.bump();
                    let mut args = Vec::new();
                    while !matches!(self.peek_kind(), TokKind::RParen) {
                        args.push(self.parse_expr()?);
                        if matches!(self.peek_kind(), TokKind::Comma) {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect(&TokKind::RParen)?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Var(name))
                }
            }
            other => Err(format!(
                "Parse error at line {}, col {}: unexpected token {:?} in expression",
                tok.span.line, tok.span.col, other
            )),
        }
    }
}

fn desugar_assign(name: &str, op: TokKind, rhs: Expr) -> Expr {
    let bin = match op {
        TokKind::Eq => return rhs,
        TokKind::PlusEq => BinOp::Add,
        TokKind::MinusEq => BinOp::Sub,
        TokKind::StarEq => BinOp::Mul,
        TokKind::SlashEq => BinOp::Div,
        TokKind::PercentEq => BinOp::Rem,
        TokKind::AmpEq => BinOp::BitAnd,
        TokKind::PipeEq => BinOp::BitOr,
        TokKind::CaretEq => BinOp::BitXor,
        TokKind::ShlEq => BinOp::Shl,
        TokKind::ShrEq => BinOp::Shr,
        _ => unreachable!(),
    };
    Expr::Bin {
        op: bin,
        lhs: Box::new(Expr::Var(name.to_string())),
        rhs: Box::new(rhs),
    }
}

fn parse_fstr(raw: &str) -> Result<Vec<FStrPart>, String> {
    let mut parts = Vec::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    let mut lit = String::new();
    while i < chars.len() {
        if chars[i] == '{' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                lit.push('{');
                i += 2;
                continue;
            }
            if !lit.is_empty() {
                parts.push(FStrPart::Lit(std::mem::take(&mut lit)));
            }
            i += 1;
            let start = i;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '{' {
                    depth += 1;
                } else if chars[i] == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let expr_src: String = chars[start..i].iter().collect();
            let toks = tokenize(&expr_src)?;
            let mut p = Parser::new(toks);
            let e = p.parse_expr()?;
            parts.push(FStrPart::Expr(e));
            if i < chars.len() && chars[i] == '}' {
                i += 1;
            }
        } else if chars[i] == '}' && i + 1 < chars.len() && chars[i + 1] == '}' {
            lit.push('}');
            i += 2;
        } else {
            lit.push(chars[i]);
            i += 1;
        }
    }
    if !lit.is_empty() {
        parts.push(FStrPart::Lit(lit));
    }
    Ok(parts)
}
