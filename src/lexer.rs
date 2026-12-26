#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TokKind {
    // Literals & identifiers
    Ident(String),
    Int(i64),
    Str(String),
    FStr(String),

    // Keywords
    Fn,
    Val,
    Var,
    If,
    Elif,
    Else,
    While,
    For,
    In,
    Return,
    Break,
    Continue,
    Pass,
    True,
    False,
    Null,
    Assert,
    As,
    Object,
    Class,
    Static,
    Package,
    Module,
    Import,
    Test,
    Void,
    Override,

    // Punctuation & operators
    LParen,
    RParen,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    Question,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    UShr,
    Bang,
    Eq,
    EqEq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,

    // Structure
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokKind,
    pub span: Span,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut at_line_start = true;
    let mut indent_stack: Vec<usize> = vec![0];
    let mut paren_depth = 0usize;
    let mut tokens: Vec<Token> = Vec::new();

    // Strip UTF-8 BOM if present
    if !chars.is_empty() && chars[0] == '\u{FEFF}' {
        i = 1;
    }

    while i < chars.len() {
        // Handle indentation at the start of a physical line (outside parentheses)
        if at_line_start && paren_depth == 0 {
            let mut spaces = 0usize;
            while i < chars.len() {
                match chars[i] {
                    ' ' => {
                        spaces += 1;
                        i += 1;
                        col += 1;
                    }
                    '\t' => {
                        spaces += 4;
                        i += 1;
                        col += 1;
                    }
                    _ => break,
                }
            }
            if i >= chars.len() {
                break;
            }
            // Skip blank lines and comment-only lines
            if chars[i] == '\r' || chars[i] == '\n' {
                if chars[i] == '\r' {
                    i += 1;
                }
                if i < chars.len() && chars[i] == '\n' {
                    i += 1;
                }
                line += 1;
                col = 1;
                continue;
            }
            if chars[i] == '#' || (chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '/') {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }

            let cur = *indent_stack.last().unwrap();
            if spaces > cur {
                indent_stack.push(spaces);
                tokens.push(Token {
                    kind: TokKind::Indent,
                    span: Span { line, col: 1 },
                });
            } else {
                while spaces < *indent_stack.last().unwrap() {
                    indent_stack.pop();
                    tokens.push(Token {
                        kind: TokKind::Dedent,
                        span: Span { line, col: 1 },
                    });
                }
                if spaces != *indent_stack.last().unwrap() {
                    return Err(format!("Indentation error at line {}: unexpected indent {}", line, spaces));
                }
            }
            at_line_start = false;
        }

        let ch = chars[i];
        let sp = Span { line, col };

        // Whitespace
        if ch == ' ' || ch == '\t' {
            i += 1;
            col += 1;
            continue;
        }
        // Newlines
        if ch == '\r' || ch == '\n' {
            if ch == '\r' {
                i += 1;
            }
            if i < chars.len() && chars[i] == '\n' {
                i += 1;
            }
            if paren_depth == 0 {
                if let Some(last) = tokens.last() {
                    if !matches!(last.kind, TokKind::Newline | TokKind::Indent | TokKind::Dedent) {
                        tokens.push(Token {
                            kind: TokKind::Newline,
                            span: sp,
                        });
                    }
                }
                at_line_start = true;
            }
            line += 1;
            col = 1;
            continue;
        }
        // Comments
        if ch == '#' || (ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        // Format strings: f"..."
        if ch == 'f' && i + 1 < chars.len() && chars[i + 1] == '"' {
            i += 2;
            col += 2;
            let mut s = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    col += 1;
                    s.push(unescape(chars[i]));
                } else {
                    s.push(chars[i]);
                }
                i += 1;
                col += 1;
            }
            if i >= chars.len() {
                return Err(format!("Unterminated f-string at line {}, col {}", sp.line, sp.col));
            }
            i += 1;
            col += 1;
            tokens.push(Token {
                kind: TokKind::FStr(s),
                span: sp,
            });
            continue;
        }

        // Strings: "..."
        if ch == '"' {
            i += 1;
            col += 1;
            let mut s = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    col += 1;
                    s.push(unescape(chars[i]));
                } else {
                    s.push(chars[i]);
                }
                i += 1;
                col += 1;
            }
            if i >= chars.len() {
                return Err(format!("Unterminated string at line {}, col {}", sp.line, sp.col));
            }
            i += 1;
            col += 1;
            tokens.push(Token {
                kind: TokKind::Str(s),
                span: sp,
            });
            continue;
        }

        // Numbers (decimal, 0x hex, 0b binary, optional _ separators)
        if ch.is_ascii_digit() {
            let start = i;
            if ch == '0' && i + 1 < chars.len() && (chars[i + 1] == 'x' || chars[i + 1] == 'X') {
                i += 2;
                col += 2;
                let mut val: u64 = 0;
                while i < chars.len() && (chars[i].is_ascii_hexdigit() || chars[i] == '_') {
                    if chars[i] != '_' {
                        val = val.wrapping_mul(16).wrapping_add(chars[i].to_digit(16).unwrap() as u64);
                    }
                    i += 1;
                    col += 1;
                }
                tokens.push(Token {
                    kind: TokKind::Int(val as i64),
                    span: sp,
                });
                continue;
            }
            if ch == '0' && i + 1 < chars.len() && (chars[i + 1] == 'b' || chars[i + 1] == 'B') {
                i += 2;
                col += 2;
                let mut val: u64 = 0;
                while i < chars.len() && (chars[i] == '0' || chars[i] == '1' || chars[i] == '_') {
                    if chars[i] != '_' {
                        val = (val << 1) | (chars[i] as u64 - '0' as u64);
                    }
                    i += 1;
                    col += 1;
                }
                tokens.push(Token {
                    kind: TokKind::Int(val as i64),
                    span: sp,
                });
                continue;
            }
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
                i += 1;
                col += 1;
            }
            let raw: String = chars[start..i].iter().filter(|c| **c != '_').collect();
            let val = raw
                .parse::<i64>()
                .map_err(|e| format!("Invalid integer '{}' at line {}: {}", raw, sp.line, e))?;
            tokens.push(Token {
                kind: TokKind::Int(val),
                span: sp,
            });
            continue;
        }

        // Identifiers & keywords
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
                col += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = match word.as_str() {
                "fn" | "def" => TokKind::Fn,
                "val" | "let" => TokKind::Val,
                "var" | "mut" => TokKind::Var,
                "if" => TokKind::If,
                "elif" => TokKind::Elif,
                "else" => TokKind::Else,
                "while" => TokKind::While,
                "for" => TokKind::For,
                "in" => TokKind::In,
                "return" => TokKind::Return,
                "break" => TokKind::Break,
                "continue" => TokKind::Continue,
                "pass" => TokKind::Pass,
                "true" => TokKind::True,
                "false" => TokKind::False,
                "null" => TokKind::Null,
                "assert" => TokKind::Assert,
                "as" => TokKind::As,
                "object" => TokKind::Object,
                "class" => TokKind::Class,
                "static" => TokKind::Static,
                "package" => TokKind::Package,
                "module" => TokKind::Module,
                "import" => TokKind::Import,
                "test" => TokKind::Test,
                "void" => TokKind::Void,
                "override" => TokKind::Override,
                _ => TokKind::Ident(word),
            };
            tokens.push(Token { kind, span: sp });
            continue;
        }

        // Multi-char & single-char operators
        let next = if i + 1 < chars.len() { chars[i + 1] } else { '\0' };
        let next2 = if i + 2 < chars.len() { chars[i + 2] } else { '\0' };
        let (kind, adv) = match (ch, next, next2) {
            ('.', '.', '=') => (TokKind::DotDotEq, 3),
            ('>', '>', '>') => (TokKind::UShr, 3),
            ('<', '<', '=') => (TokKind::ShlEq, 3),
            ('>', '>', '=') => (TokKind::ShrEq, 3),
            ('.', '.', _) => (TokKind::DotDot, 2),
            ('-', '>', _) => (TokKind::Arrow, 2),
            ('=', '=', _) => (TokKind::EqEq, 2),
            ('!', '=', _) => (TokKind::Neq, 2),
            ('<', '=', _) => (TokKind::Le, 2),
            ('>', '=', _) => (TokKind::Ge, 2),
            ('&', '&', _) => (TokKind::AndAnd, 2),
            ('|', '|', _) => (TokKind::OrOr, 2),
            ('<', '<', _) => (TokKind::Shl, 2),
            ('>', '>', _) => (TokKind::Shr, 2),
            ('+', '=', _) => (TokKind::PlusEq, 2),
            ('-', '=', _) => (TokKind::MinusEq, 2),
            ('*', '=', _) => (TokKind::StarEq, 2),
            ('/', '=', _) => (TokKind::SlashEq, 2),
            ('%', '=', _) => (TokKind::PercentEq, 2),
            ('&', '=', _) => (TokKind::AmpEq, 2),
            ('|', '=', _) => (TokKind::PipeEq, 2),
            ('^', '=', _) => (TokKind::CaretEq, 2),
            ('(', _, _) => {
                paren_depth += 1;
                (TokKind::LParen, 1)
            }
            (')', _, _) => {
                paren_depth = paren_depth.saturating_sub(1);
                (TokKind::RParen, 1)
            }
            ('[', _, _) => {
                paren_depth += 1;
                (TokKind::LBracket, 1)
            }
            (']', _, _) => {
                paren_depth = paren_depth.saturating_sub(1);
                (TokKind::RBracket, 1)
            }
            (':', _, _) => (TokKind::Colon, 1),
            (',', _, _) => (TokKind::Comma, 1),
            ('.', _, _) => (TokKind::Dot, 1),
            ('?', _, _) => (TokKind::Question, 1),
            ('+', _, _) => (TokKind::Plus, 1),
            ('-', _, _) => (TokKind::Minus, 1),
            ('*', _, _) => (TokKind::Star, 1),
            ('/', _, _) => (TokKind::Slash, 1),
            ('%', _, _) => (TokKind::Percent, 1),
            ('&', _, _) => (TokKind::Amp, 1),
            ('|', _, _) => (TokKind::Pipe, 1),
            ('^', _, _) => (TokKind::Caret, 1),
            ('~', _, _) => (TokKind::Tilde, 1),
            ('!', _, _) => (TokKind::Bang, 1),
            ('=', _, _) => (TokKind::Eq, 1),
            ('<', _, _) => (TokKind::Lt, 1),
            ('>', _, _) => (TokKind::Gt, 1),
            _ => {
                return Err(format!("Unexpected character '{}' at line {}, col {}", ch, line, col));
            }
        };
        i += adv;
        col += adv;
        tokens.push(Token { kind, span: sp });
    }

    // Flush trailing newline and open indents
    if let Some(last) = tokens.last() {
        if !matches!(last.kind, TokKind::Newline | TokKind::Dedent) {
            tokens.push(Token {
                kind: TokKind::Newline,
                span: Span { line, col },
            });
        }
    }
    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token {
            kind: TokKind::Dedent,
            span: Span { line, col },
        });
    }
    tokens.push(Token {
        kind: TokKind::Eof,
        span: Span { line, col },
    });
    Ok(tokens)
}

fn unescape(c: char) -> char {
    match c {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '\\' => '\\',
        '"' => '"',
        '0' => '\0',
        other => other,
    }
}
