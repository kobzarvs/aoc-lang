//! Double-quoted strings share ordinary expression parsing, type checking and
//! evaluation with the surrounding program. No runtime source evaluation.
use super::{Arg, CompileError, Expr, ExprKind, PResult, Parser, Tok};
use crate::lexer::{lex_escape, lex_with_profile};

impl Parser<'_> {
    /// Lower to "".join([literal, str(expr), ...]). A flat list avoids deep
    /// expression trees and repeated copying for long interpolated strings.
    pub(super) fn interpolated_string(&mut self, raw: &str, line: u32, col: u32) -> PResult<Expr> {
        let chars: Vec<_> = raw.chars().collect();
        let mut literal = String::new();
        let mut chunks = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '\\' {
                let (decoded, len) = lex_escape(&chars, i, line)?;
                literal.push(decoded);
                i += len;
            } else if matches!(ch, '{' | '}') && chars.get(i + 1) == Some(&ch) {
                literal.push(ch);
                i += 2;
            } else if ch == '{' && starts_expression(&chars[i + 1..]) {
                let open_col = col + 1 + i as u32;
                let end = expression_end(&chars, i + 1).ok_or_else(|| {
                    CompileError::with_col(line, open_col, "не закрыта «}» в интерполяции строки")
                })?;
                if !literal.is_empty() {
                    chunks.push(self.mk(line, col, ExprKind::Str(std::mem::take(&mut literal)))?);
                }
                let body = &chars[i + 1..end];
                let skip = body.iter().take_while(|c| c.is_whitespace()).count();
                let source: String = body[skip..].iter().collect();
                let value = self.interpolation_expr(&source, line, open_col + 1 + skip as u32)?;
                let func = self.mk(
                    line,
                    open_col,
                    ExprKind::Name(crate::ast::INTERPOLATION_STR.into()),
                )?;
                chunks.push(self.mk(
                    line,
                    open_col,
                    ExprKind::Call {
                        func: Box::new(func),
                        args: vec![Arg { name: None, value }],
                    },
                )?);
                i = end + 1;
            } else {
                literal.push(ch);
                i += 1;
            }
        }
        if chunks.is_empty() {
            return self.mk(line, col, ExprKind::Str(literal));
        }
        if !literal.is_empty() {
            chunks.push(self.mk(line, col, ExprKind::Str(literal))?);
        }
        if chunks.len() == 1 {
            return Ok(chunks.remove(0));
        }
        let recv = self.mk(line, col, ExprKind::Str(String::new()))?;
        let items = self.mk(line, col, ExprKind::List(chunks))?;
        self.mk(
            line,
            col,
            ExprKind::Method {
                recv: Box::new(recv),
                name: "join".into(),
                args: vec![Arg {
                    name: None,
                    value: items,
                }],
            },
        )
    }

    fn interpolation_expr(&mut self, source: &str, line: u32, col: u32) -> PResult<Expr> {
        let mut tokens = lex_with_profile(source, self.profile).map_err(|mut e| {
            e.line = line;
            e.col = Some(col + e.col.unwrap_or(1) - 1);
            e
        })?;
        for t in &mut tokens {
            t.line = line;
            t.col = if matches!(t.tok, Tok::Eof | Tok::Newline) {
                col + source.chars().count() as u32
            } else {
                col + t.col - 1
            };
        }
        let mut nested = Parser::new(
            &tokens,
            self.profile,
            self.expr_id_offset + self.depths.len(),
            self.next_stmt_id,
        );
        nested.nesting = self.nesting;
        let result = nested.expression()?;
        if !nested.at(&Tok::Newline) && !nested.at(&Tok::Eof) {
            return nested.expected("конец выражения в интерполяции строки");
        }
        self.depths.extend(nested.depths);
        self.next_stmt_id = nested.next_stmt_id;
        self.fn_sigs.extend(nested.fn_sigs);
        Ok(result)
    }
}

// Keep standalone braces, empty objects and JSON text literal.
fn starts_expression(tail: &[char]) -> bool {
    tail.iter().find(|c| !c.is_whitespace()).is_some_and(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | '[' | '-' | '+' | '\'')
    })
}

fn expression_end(chars: &[char], mut i: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '\'' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted && depth == 0 => return Some(i),
            '}' if !quoted => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::{lexer::lex, parser::parse};

    #[test]
    fn expression_errors_point_inside_the_string() {
        for (text, at) in [
            (r#"    print("Данные!{column}{row + }")"#, "}"),
            (r#"    print("Данные!{column}{row")"#, "{row"),
            (r#"    print("Данные!{row row}")"#, "row}"),
        ] {
            let program = format!("part1:\n{text}\n");
            let err = parse(&lex(&program).unwrap()).unwrap_err();
            let col = text[..text.rfind(at).unwrap()].chars().count() as u32 + 1;
            assert_eq!((err.line, err.col), (2, Some(col)), "{err:?}");
        }
    }
}
