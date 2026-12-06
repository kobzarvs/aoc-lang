//! Парсер: токены -> синтаксическое дерево.
//!
//! Первая найденная синтаксическая ошибка останавливает разбор: для интерактивной правки одного
//! сообщения за раз достаточно, а восстановление после ошибки усложнило бы парсер.
//! Приоритеты операторов — из таблицы раздела 4 спецификации.

use std::collections::HashSet;

use crate::ast::*;
use crate::diag::CompileError;
use crate::lexer::{Tok, Token};
use crate::template;

type PResult<T> = Result<T, CompileError>;

// Rust допускает λ в имени, а идентификаторы DSL состоят только из ASCII.
pub(crate) const IMPLICIT_MATCH_ARG: &str = "__match_λ";

pub fn parse(tokens: &[Token]) -> PResult<Program> {
    Parser {
        toks: tokens,
        pos: 0,
        pending_newline: None,
        depths: Vec::new(),
        nesting: 0,
        next_stmt_id: 0,
        do_depth: 0,
        last_stmt_semi: false,
    }
    .program()
}

struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
    pending_newline: Option<Token>,
    depths: Vec<u8>,
    nesting: usize,
    next_stmt_id: usize,
    do_depth: usize,
    last_stmt_semi: bool,
}

fn describe(tok: &Tok) -> String {
    match tok {
        Tok::Ident(name) => format!("«{name}»"),
        Tok::Kw(word) => format!("«{word}»"),
        Tok::Punct(p) => format!("«{p}»"),
        Tok::Int(_) | Tok::Float(_) => "число".to_string(),
        Tok::Str(_) => "строку".to_string(),
        Tok::Newline => "конец строки".to_string(),
        Tok::Indent => "отступ".to_string(),
        Tok::Dedent => "конец блока".to_string(),
        Tok::Eof => "конец программы".to_string(),
    }
}

/// Бинарные операторы по уровням, от самого слабого к самому сильному.
/// Уровни выше таблицы — унарный минус, `**` и постфиксные операции.
const BINARY_LEVELS: [&[(&str, BinOp)]; 7] = [
    &[("|", BinOp::Union)],
    &[("^", BinOp::SymDiff)],
    &[("&", BinOp::Intersect)],
    &[("<<", BinOp::Shl), (">>", BinOp::Shr)],
    &[("++", BinOp::Concat), ("--", BinOp::Exclude)],
    &[("+", BinOp::Add), ("-", BinOp::Sub)],
    &[("*", BinOp::Mul), ("/", BinOp::Div), ("%", BinOp::Mod)],
];

impl<'a> Parser<'a> {
    // ---------------------------------------------------------------- служебное

    fn peek(&self) -> &Token {
        if let Some(tok) = &self.pending_newline {
            return tok;
        }
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn after(&self) -> &Tok {
        if self.pending_newline.is_some() {
            return &self.toks[self.pos.min(self.toks.len() - 1)].tok;
        }
        &self.toks[(self.pos + 1).min(self.toks.len() - 1)].tok
    }

    fn at(&self, tok: &Tok) -> bool {
        &self.peek().tok == tok
    }

    fn at_punct(&self, text: &str) -> bool {
        matches!(&self.peek().tok, Tok::Punct(p) if *p == text)
    }

    fn at_kw(&self, word: &str) -> bool {
        matches!(&self.peek().tok, Tok::Kw(k) if *k == word)
    }

    /// Берёт токен; на конце программы остаётся на месте.
    fn bump(&mut self) -> Token {
        if let Some(tok) = self.pending_newline.take() {
            return tok;
        }
        let token = self.toks[self.pos.min(self.toks.len() - 1)].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        token
    }

    fn error<T>(&self, message: impl Into<String>) -> PResult<T> {
        let tok = self.peek();
        Err(CompileError::with_col(tok.line, tok.col, message.into()))
    }

    fn expected<T>(&self, what: &str) -> PResult<T> {
        let found = describe(&self.peek().tok);
        self.error(format!("ожидался {what}, а найден {found}"))
    }

    fn eat_punct(&mut self, text: &str) -> bool {
        if self.at_punct(text) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, text: &str) -> PResult<()> {
        if self.eat_punct(text) {
            Ok(())
        } else {
            self.expected(&format!("«{text}»"))
        }
    }

    fn expect_kw(&mut self, word: &str) -> PResult<()> {
        if self.at_kw(word) {
            self.bump();
            Ok(())
        } else {
            self.expected(&format!("«{word}»"))
        }
    }

    fn ident(&mut self) -> PResult<String> {
        if let Tok::Ident(name) = &self.peek().tok {
            let name = name.clone();
            self.bump();
            Ok(name)
        } else {
            self.expected("имя")
        }
    }

    fn eat_newlines(&mut self) {
        while self.at(&Tok::Newline) {
            self.bump();
        }
    }

    /// Конец оператора. Лексер ставит перевод строки после каждого законченного оператора;
    /// внутри `do { ... }` разделителем также служит `;`, а закрывающая `}` завершает последний оператор.
    fn at_stmt_end(&self) -> bool {
        self.at(&Tok::Newline) || (self.do_depth > 0 && (self.at_punct(";") || self.at_punct("}")))
    }

    fn expect_stmt_end(&mut self) -> PResult<()> {
        if self.at(&Tok::Newline) {
            self.bump();
            self.last_stmt_semi = false;
            Ok(())
        } else if self.do_depth > 0 && self.at_punct(";") {
            self.bump();
            self.last_stmt_semi = true;
            Ok(())
        } else if self.do_depth > 0 && self.at_punct("}") {
            self.last_stmt_semi = false;
            Ok(())
        } else {
            self.expected("конец строки")
        }
    }

    fn expect_newline(&mut self) -> PResult<()> {
        if self.at(&Tok::Newline) {
            self.bump();
            Ok(())
        } else {
            self.expected("конец строки")
        }
    }

    fn mk(&mut self, line: u32, col: u32, kind: ExprKind) -> PResult<Expr> {
        let mut depth = 1;
        kind.for_each_child(&mut |child| depth = depth.max(self.depths[child.id] + 1));
        if depth > 96 {
            return Err(CompileError::with_col(
                line,
                col,
                "слишком глубокое выражение (больше 96 уровней)",
            ));
        }
        let id = self.depths.len();
        self.depths.push(depth);
        Ok(Expr {
            id,
            line,
            col,
            kind,
        })
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.nesting >= crate::lexer::MAX_NESTING {
            return self.error("слишком глубокая вложенность программы");
        }
        self.nesting += 1;
        let result = parse(self);
        self.nesting -= 1;
        result
    }

    // ---------------------------------------------------------------- программа и секции

    fn program(&mut self) -> PResult<Program> {
        let mut sections = Vec::new();
        self.eat_newlines();
        while !self.at(&Tok::Eof) {
            let kind = match &self.peek().tok {
                Tok::Kw("const") => SectionKind::Const,
                Tok::Kw("common") => SectionKind::Common,
                Tok::Kw("part1") => SectionKind::Part1,
                Tok::Kw("part2") => SectionKind::Part2,
                _ => {
                    return self
                        .error("внутри блока ожидается секция const, common, part1 или part2");
                }
            };
            self.bump();
            self.expect_punct(":")?;
            self.expect_newline()?;
            let body = self.block()?;
            sections.push(Section { kind, body });
            self.eat_newlines();
        }
        Ok(Program { sections })
    }

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.nested(Self::block_inner)
    }

    /// Тело составного оператора после `:`: либо блок с отступом на следующей строке,
    /// либо один простой оператор на той же строке (`if cond: continue`).
    fn suite(&mut self) -> PResult<Vec<Stmt>> {
        if self.at(&Tok::Newline) {
            self.bump();
            self.block()
        } else {
            self.nested(|p| {
                let stmt_id = p.next_stmt_id;
                p.next_stmt_id += 1;
                let stmt_line = p.peek().line;
                let kind = p.simple_stmt()?;
                p.expect_stmt_end()?;
                Ok(vec![Stmt {
                    id: stmt_id,
                    line: stmt_line,
                    kind,
                }])
            })
        }
    }

    fn block_inner(&mut self) -> PResult<Vec<Stmt>> {
        if !self.at(&Tok::Indent) {
            return self.expected("блок с отступом");
        }
        self.bump();
        self.eat_newlines();
        let mut stmts = Vec::new();
        while !self.at(&Tok::Dedent) && !self.at(&Tok::Eof) {
            stmts.push(self.stmt()?);
            self.eat_newlines();
        }
        if self.at(&Tok::Dedent) {
            self.bump();
        }
        if stmts.is_empty() {
            return self.error("пустой блок: напишите pass");
        }
        Ok(stmts)
    }

    // ---------------------------------------------------------------- операторы языка

    fn stmt(&mut self) -> PResult<Stmt> {
        let id = self.next_stmt_id;
        self.next_stmt_id += 1;
        let line = self.peek().line;
        let compound = match &self.peek().tok {
            Tok::Kw("if") => Some(self.if_stmt()?),
            Tok::Kw("match") => self.try_match_stmt()?,
            Tok::Kw("while") => {
                self.bump();
                let cond = self.cond()?;
                self.expect_punct(":")?;
                let body = self.suite()?;
                Some(StmtKind::While { cond, body })
            }
            Tok::Kw("for") => {
                self.bump();
                let pattern = self.pattern()?;
                self.expect_kw("in")?;
                let iter = self.coalesce()?;
                self.expect_punct(":")?;
                let body = self.suite()?;
                Some(StmtKind::For {
                    pattern,
                    iter,
                    body,
                })
            }
            Tok::Kw("fn") => Some(self.fn_def()?),
            _ => None,
        };
        let kind = match compound {
            Some(kind) => kind,
            None => {
                let kind = self.simple_stmt()?;
                self.expect_stmt_end()?;
                kind
            }
        };
        Ok(Stmt { id, line, kind })
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.bump();
        let mut arms = Vec::new();
        let mut cond = self.cond()?;
        self.expect_punct(":")?;
        let mut body = self.suite()?;
        arms.push((cond, body));
        let mut otherwise = None;
        loop {
            if self.at_kw("elif") {
                if arms.len() > 256 {
                    return self.error("слишком много ветвей elif (больше 256)");
                }
                self.bump();
            } else if self.at_kw("else") {
                self.bump();
                if self.at_kw("if") {
                    if arms.len() > 256 {
                        return self.error("слишком много ветвей elif (больше 256)");
                    }
                    self.bump();
                } else {
                    self.expect_punct(":")?;
                    otherwise = Some(self.suite()?);
                    break;
                }
            } else {
                break;
            }
            cond = self.cond()?;
            self.expect_punct(":")?;
            body = self.suite()?;
            arms.push((cond, body));
        }
        Ok(StmtKind::If { arms, otherwise })
    }

    /// Условие `if`/`elif`/`while`: если до верхнеуровневого `:` встречается `=`,
    /// разбирается распаковка `pat = opt_expr`, иначе — обычное выражение.
    fn cond(&mut self) -> PResult<Cond> {
        if self.has_top_level_assign_before_colon() {
            let line = self.peek().line;
            let col = self.peek().col;
            let pattern = self.pattern()?;
            Self::check_unique_pattern_names(&pattern, line, col)?;
            self.expect_punct("=")?;
            let value = self.expression()?;
            Ok(Cond::Let { pattern, value })
        } else {
            Ok(Cond::Expr(self.expression()?))
        }
    }

    fn has_top_level_assign_before_colon(&self) -> bool {
        if self.pending_newline.is_some() {
            return false;
        }
        let mut depth: i32 = 0;
        for token in &self.toks[self.pos..] {
            match &token.tok {
                Tok::Punct("(" | "[" | "{") => depth += 1,
                Tok::Punct(")" | "]" | "}") => depth = (depth - 1).max(0),
                Tok::Punct("=") if depth == 0 => return true,
                Tok::Punct(":") if depth == 0 => return false,
                Tok::Newline | Tok::Eof | Tok::Dedent => return false,
                _ => {}
            }
        }
        false
    }

    fn check_unique_pattern_names(pattern: &Pattern, line: u32, col: u32) -> PResult<()> {
        fn collect(
            pat: &Pattern,
            seen: &mut std::collections::HashSet<String>,
            line: u32,
            col: u32,
        ) -> PResult<()> {
            match pat {
                Pattern::Wild => Ok(()),
                Pattern::Name(name) => {
                    if !seen.insert(name.clone()) {
                        return Err(CompileError::with_col(
                            line,
                            col,
                            format!("имя «{name}» встречается в привязке дважды"),
                        ));
                    }
                    Ok(())
                }
                Pattern::Tuple { parts, .. } => {
                    for p in parts {
                        collect(p, seen, line, col)?;
                    }
                    Ok(())
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        collect(pattern, &mut seen, line, col)
    }

    /// Верхнеуровневая стрелка в первом элементе отличает ветви от литерала
    /// множества/словаря. Скобки внутри образца или ключа не меняют форму match.
    fn starts_match_arms(&self, pos: usize) -> bool {
        if self.toks.get(pos).map(|t| &t.tok) != Some(&Tok::Punct("{")) {
            return false;
        }
        let mut depth = 0;
        for token in &self.toks[pos + 1..] {
            match token.tok {
                Tok::Punct("=>") if depth == 0 => return true,
                Tok::Punct("," | ":" | "}") if depth == 0 => return false,
                Tok::Punct("(" | "[" | "{") => depth += 1,
                Tok::Punct(")" | "]" | "}") => depth -= 1,
                Tok::Eof => break,
                _ => {}
            }
        }
        false
    }

    fn try_match_stmt(&mut self) -> PResult<Option<StmtKind>> {
        if self.starts_match_arms(self.pos + 1) || *self.after() == Tok::Punct(":") {
            return Ok(None);
        }
        let saved_pos = self.pos;
        let saved_pending = self.pending_newline.clone();
        let saved_id = self.depths.len();
        let saved_stmt_id = self.next_stmt_id;
        self.bump(); // "match"
        let subject = self.statement_expr()?;
        if self.at_punct(":") {
            self.bump();
            self.expect_newline()?;
            let arms = self.match_stmt_arms()?;
            return Ok(Some(StmtKind::Match { subject, arms }));
        }
        if self.at_punct("{") {
            self.pos = saved_pos;
            self.pending_newline = saved_pending;
            self.depths.truncate(saved_id);
            self.next_stmt_id = saved_stmt_id;
            return Ok(None);
        }
        self.expected("«:» или «{»")
    }

    fn match_stmt_arms(&mut self) -> PResult<Vec<MatchStmtArm>> {
        if !self.at(&Tok::Indent) {
            return self.expected("блок с отступом");
        }
        self.bump();
        self.eat_newlines();
        let mut arms = Vec::new();
        while !self.at(&Tok::Dedent) && !self.at(&Tok::Eof) {
            let line = self.peek().line;
            let has_case = self.at_kw("case");
            if has_case {
                self.bump();
            }
            let pat = self.match_pat()?;
            let guard = if self.at_kw("if") {
                self.bump();
                Some(self.coalesce()?)
            } else {
                None
            };
            if has_case {
                if !self.eat_punct(":") && !self.eat_punct("=>") {
                    return self.expected("«:» или «=>»");
                }
            } else {
                self.expect_punct("=>")?;
            }
            let body = self.suite()?;
            arms.push(MatchStmtArm {
                line,
                pat,
                guard,
                body,
            });
            self.eat_newlines();
        }
        if self.at(&Tok::Dedent) {
            self.bump();
        }
        if arms.is_empty() {
            return self.error("в match должна быть хотя бы одна ветвь");
        }
        Ok(arms)
    }

    fn match_expr_arms(&mut self) -> PResult<Vec<MatchExprArm>> {
        self.expect_punct("{")?;
        let mut arms = Vec::new();
        while !self.at_punct("}") {
            let line = self.peek().line;
            let pat = self.match_pat()?;
            let guard = if self.at_kw("if") {
                self.bump();
                Some(self.coalesce()?)
            } else {
                None
            };
            self.expect_punct("=>")?;
            let body = self.expression()?;
            arms.push(MatchExprArm {
                line,
                pat,
                guard,
                body,
            });
            if self.eat_punct(",") || self.eat_punct(";") {
                continue;
            }
            if !self.at_punct("}") {
                return self.expected("«,», «;» или «}»");
            }
        }
        self.expect_punct("}")?;
        if arms.is_empty() {
            return self.error("в match должна быть хотя бы одна ветвь");
        }
        Ok(arms)
    }

    fn match_indented_expr_arms(&mut self) -> PResult<Vec<MatchExprArm>> {
        self.expect_punct(":")?;
        if !self.at(&Tok::Newline) {
            return self.error(
                "после «:» в выражении match ожидается перенос строки и блок с отступом (внутри скобок используйте форму «match ... { ... }»)",
            );
        }
        self.bump();
        if !self.at(&Tok::Indent) {
            return self.expected("блок с отступом");
        }
        self.bump();
        self.eat_newlines();
        let mut arms = Vec::new();
        let mut last_end_line = self.peek().line;
        while !self.at(&Tok::Dedent) && !self.at(&Tok::Eof) {
            let line = self.peek().line;
            let has_case = self.at_kw("case");
            if has_case {
                self.bump();
            }
            let pat = self.match_pat()?;
            let guard = if self.at_kw("if") {
                self.bump();
                Some(self.coalesce()?)
            } else {
                None
            };
            if has_case {
                if !self.eat_punct(":") && !self.eat_punct("=>") {
                    return self.expected("«:» или «=>»");
                }
            } else {
                self.expect_punct("=>")?;
            }
            let body = if self.at(&Tok::Newline) {
                self.bump();
                if !self.at(&Tok::Indent) {
                    return self.expected("выражение ветви с отступом");
                }
                self.bump();
                self.eat_newlines();
                let expr = self.expression()?;
                last_end_line = self.peek().line;
                self.expect_newline()?;
                self.eat_newlines();
                if !self.at(&Tok::Dedent) {
                    return self.expected("конец блока ветви match");
                }
                self.bump();
                expr
            } else {
                let expr = self.expression()?;
                last_end_line = self.peek().line;
                self.expect_newline()?;
                expr
            };
            arms.push(MatchExprArm {
                line,
                pat,
                guard,
                body,
            });
            self.eat_newlines();
        }
        let dedent = if self.at(&Tok::Dedent) {
            Some(self.bump())
        } else {
            None
        };
        if arms.is_empty() {
            return self.error("в match должна быть хотя бы одна ветвь");
        }
        if dedent.is_some() {
            // Закрывающий Dedent уже переводит разбор на следующую строку:
            // синтетический Newline останавливает внешние операторы (postfix, binary, if)
            // и закрывает текущий простой оператор / внешнюю ветвь.
            self.pending_newline = Some(Token {
                tok: Tok::Newline,
                line: last_end_line,
                col: 1,
            });
        }
        Ok(arms)
    }

    // ---------------------------------------------------------------- шаблоны match

    fn match_pat(&mut self) -> PResult<MatchPat> {
        let line = self.peek().line;
        let col = self.peek().col;
        let pat = self.match_pat_or()?;
        let mut seen = HashSet::new();
        check_no_duplicate_bindings(&pat, line, col, &mut seen)?;
        Ok(pat)
    }

    fn match_pat_or(&mut self) -> PResult<MatchPat> {
        let line = self.peek().line;
        let col = self.peek().col;
        let first = self.match_pat_atom()?;
        if !self.at_punct("|") {
            return Ok(first);
        }
        let mut alts = Vec::new();
        push_or_alt(&mut alts, first);
        while self.eat_punct("|") {
            let next = self.match_pat_atom()?;
            push_or_alt(&mut alts, next);
            if alts.len() > 512 {
                return Err(CompileError::with_col(
                    line,
                    col,
                    "слишком длинная цепочка «|» (больше 512)",
                ));
            }
        }
        if alts.iter().any(pat_has_bindings) {
            return Err(CompileError::with_col(
                line,
                col,
                "в шаблоне с «|» нельзя связывать переменные",
            ));
        }
        Ok(MatchPat::Or(alts))
    }

    fn match_pat_atom(&mut self) -> PResult<MatchPat> {
        let line = self.peek().line;
        let col = self.peek().col;
        match self.peek().tok.clone() {
            Tok::Kw("null") => {
                self.bump();
                Ok(MatchPat::Null)
            }
            Tok::Kw("true") => {
                self.bump();
                Ok(MatchPat::Bool(true))
            }
            Tok::Kw("false") => {
                self.bump();
                Ok(MatchPat::Bool(false))
            }
            Tok::Str(text) => {
                self.bump();
                Ok(MatchPat::Str(text))
            }
            Tok::Int(_) | Tok::Punct("-") | Tok::Kw("X") | Tok::Kw("Y") | Tok::Kw("Z") => {
                self.match_pat_number_or_range()
            }
            Tok::Float(text) => {
                self.bump();
                let value: f64 = text
                    .replace('_', "")
                    .parse()
                    .map_err(|_| CompileError::with_col(line, col, "неверное дробное число"))?;
                if self.at_punct("..") || self.at_punct("..=") {
                    return Err(CompileError::with_col(
                        line,
                        col,
                        "диапазон в шаблоне допускает только целые числа",
                    ));
                }
                Ok(MatchPat::Float(value))
            }
            Tok::Punct("(") => {
                self.bump();
                let first = self.match_pat_or()?;
                if self.eat_punct(",") {
                    let mut parts = vec![first];
                    if !self.at_punct(")") {
                        loop {
                            parts.push(self.match_pat_or()?);
                            if !self.eat_punct(",") || self.at_punct(")") {
                                break;
                            }
                        }
                    }
                    self.expect_punct(")")?;
                    Ok(MatchPat::Tuple(parts))
                } else {
                    self.expect_punct(")")?;
                    Ok(first)
                }
            }
            Tok::Punct("[") => {
                self.bump();
                let mut prefix = Vec::new();
                let mut rest = None;
                if !self.at_punct("]") {
                    loop {
                        if self.eat_punct("..") {
                            let rest_pat = if self.at_punct("]") || self.at_punct(",") {
                                MatchPat::Wild
                            } else if let Tok::Ident(name) = &self.peek().tok {
                                let name = name.clone();
                                self.bump();
                                if name == "_" {
                                    MatchPat::Wild
                                } else {
                                    MatchPat::Name(name)
                                }
                            } else {
                                return self.error(
                                    "после «..» в шаблоне списка ожидается имя переменной или «_»",
                                );
                            };
                            rest = Some(Box::new(rest_pat));
                            if self.eat_punct(",") && !self.at_punct("]") {
                                return self
                                    .error("шаблон «..» может стоять только в конце списка");
                            }
                            break;
                        }
                        prefix.push(self.match_pat_or()?);
                        if !self.eat_punct(",") || self.at_punct("]") {
                            break;
                        }
                    }
                }
                self.expect_punct("]")?;
                Ok(MatchPat::List { prefix, rest })
            }
            Tok::Ident(name) => {
                self.bump();
                if name == "_" {
                    Ok(MatchPat::Wild)
                } else if name == "parse" && self.at_punct("(") {
                    self.match_pat_parse(line, col)
                } else {
                    Ok(MatchPat::Name(name))
                }
            }
            _ => self.expected("шаблон"),
        }
    }

    fn match_pat_number_or_range(&mut self) -> PResult<MatchPat> {
        let line = self.peek().line;
        let col = self.peek().col;
        let neg = self.eat_punct("-");
        if let Some(val) = const_int_kw(&self.peek().tok) {
            self.bump();
            let lo = if neg { -val } else { val };
            let inclusive = if self.eat_punct("..") {
                false
            } else if self.eat_punct("..=") {
                true
            } else {
                return Ok(MatchPat::Int(lo));
            };
            let hi = self.parse_signed_int_bound()?;
            return Ok(MatchPat::Range { lo, hi, inclusive });
        }
        match self.peek().tok.clone() {
            Tok::Int(text) => {
                self.bump();
                let lo = parse_i64_literal(&text, neg, line, col)?;
                let inclusive = if self.eat_punct("..") {
                    false
                } else if self.eat_punct("..=") {
                    true
                } else {
                    return Ok(MatchPat::Int(lo));
                };
                let hi = self.parse_signed_int_bound()?;
                Ok(MatchPat::Range { lo, hi, inclusive })
            }
            Tok::Float(text) => {
                self.bump();
                let value: f64 = text
                    .replace('_', "")
                    .parse()
                    .map_err(|_| CompileError::with_col(line, col, "неверное дробное число"))?;
                if self.at_punct("..") || self.at_punct("..=") {
                    return Err(CompileError::with_col(
                        line,
                        col,
                        "диапазон в шаблоне допускает только целые числа",
                    ));
                }
                Ok(MatchPat::Float(if neg { -value } else { value }))
            }
            _ => self.expected("число"),
        }
    }

    fn parse_signed_int_bound(&mut self) -> PResult<i64> {
        let line = self.peek().line;
        let col = self.peek().col;
        let neg = self.eat_punct("-");
        if let Some(val) = const_int_kw(&self.peek().tok) {
            self.bump();
            return Ok(if neg { -val } else { val });
        }
        match self.peek().tok.clone() {
            Tok::Int(text) => {
                self.bump();
                parse_i64_literal(&text, neg, line, col)
            }
            Tok::Float(_) => Err(CompileError::with_col(
                line,
                col,
                "диапазон в шаблоне допускает только целые числа",
            )),
            _ => self.expected("целое число"),
        }
    }

    fn match_pat_parse(&mut self, line: u32, col: u32) -> PResult<MatchPat> {
        self.expect_punct("(")?;
        let tpl_line = self.peek().line;
        let tpl_col = self.peek().col;
        let template_str = match self.peek().tok.clone() {
            Tok::Str(s) => {
                self.bump();
                s
            }
            _ => {
                return Err(CompileError::with_col(
                    tpl_line,
                    tpl_col,
                    "первым аргументом parse(...) в шаблоне должен быть строковый литерал",
                ));
            }
        };
        let parts = template::parse_template(&template_str, tpl_line)?;
        let num_captures = template::captures(&parts).len();
        let inner = if self.eat_punct(",") {
            if self.at_punct(")") {
                None
            } else {
                let pat = self.match_pat_or()?;
                if self.at_punct(",") && !matches!(self.after(), Tok::Punct(")")) {
                    return self.error(
                        "для нескольких полей объедините шаблон в кортеж: parse(\"...\", (a, b))",
                    );
                }
                self.eat_punct(",");
                Some(Box::new(pat))
            }
        } else {
            None
        };
        self.expect_punct(")")?;
        if num_captures == 0 && inner.is_some() {
            return Err(CompileError::with_col(
                line,
                col,
                "шаблон parse(...) без захватываемых полей не принимает внутренний шаблон",
            ));
        }
        if num_captures >= 1 && inner.is_none() {
            return Err(CompileError::with_col(
                line,
                col,
                "шаблон parse(...) с захватываемыми полями требует второй аргумент-шаблон",
            ));
        }
        Ok(MatchPat::Parse {
            template: template_str,
            parts,
            inner,
        })
    }

    fn fn_def(&mut self) -> PResult<StmtKind> {
        self.bump();
        let name = self.ident()?;
        self.expect_punct("(")?;
        let mut params = Vec::new();
        if !self.at_punct(")") {
            params.push(self.ident()?);
            while self.eat_punct(",") {
                if self.at_punct(")") {
                    break;
                }
                params.push(self.ident()?);
            }
        }
        let mut seen = HashSet::new();
        for param in &params {
            if !seen.insert(param) {
                return self.error(format!("параметр «{param}» указан дважды"));
            }
        }
        self.expect_punct(")")?;
        self.expect_punct(":")?;
        let body = self.suite()?;
        Ok(StmtKind::FnDef { name, params, body })
    }

    fn optional_postfix_if(&mut self) -> PResult<Option<Expr>> {
        if self.at_kw("if") {
            self.bump();
            Ok(Some(self.coalesce()?))
        } else {
            Ok(None)
        }
    }

    fn wrap_postfix_if(&mut self, line: u32, kind: StmtKind, cond: Option<Expr>) -> StmtKind {
        match cond {
            Some(cond) => {
                let inner_id = self.next_stmt_id;
                self.next_stmt_id += 1;
                StmtKind::If {
                    arms: vec![(
                        Cond::Expr(cond),
                        vec![Stmt {
                            id: inner_id,
                            line,
                            kind,
                        }],
                    )],
                    otherwise: None,
                }
            }
            None => kind,
        }
    }

    fn simple_stmt(&mut self) -> PResult<StmtKind> {
        let line = self.peek().line;
        if self.at_kw("return") {
            self.bump();
            if self.at_stmt_end() {
                return Ok(StmtKind::Return(None));
            }
            if self.at_kw("if") {
                self.bump();
                let cond = self.coalesce()?;
                return Ok(self.wrap_postfix_if(line, StmtKind::Return(None), Some(cond)));
            }
            let (expr, guard) = self.statement_expr_or_postfix_if()?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Return(Some(expr)), guard));
        }
        if self.at_kw("break") {
            self.bump();
            let guard = self.optional_postfix_if()?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Break, guard));
        }
        if self.at_kw("continue") {
            self.bump();
            let guard = self.optional_postfix_if()?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Continue, guard));
        }
        if self.at_kw("pass") {
            self.bump();
            let guard = self.optional_postfix_if()?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Pass, guard));
        }
        if self.at_kw("assert") {
            self.bump();
            let (expr, guard) = self.expr_or_postfix_if()?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Assert(expr), guard));
        }
        let (first, guard) = self.statement_expr_or_postfix_if()?;
        if guard.is_some() {
            return Ok(self.wrap_postfix_if(line, StmtKind::Expr(first), guard));
        }
        if self.at_punct("=") {
            self.bump();
            let (value, guard) = self.statement_expr_or_postfix_if()?;
            let targets = self.assign_targets(first)?;
            return Ok(self.wrap_postfix_if(line, StmtKind::Assign { targets, value }, guard));
        }
        let op = match &self.peek().tok {
            Tok::Punct("+=") => Some(BinOp::Add),
            Tok::Punct("-=") => Some(BinOp::Sub),
            Tok::Punct("*=") => Some(BinOp::Mul),
            Tok::Punct("/=") => Some(BinOp::Div),
            Tok::Punct("%=") => Some(BinOp::Mod),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let (value, guard) = self.expr_or_postfix_if()?;
            if matches!(&first.kind, ExprKind::Name(n) if n == "_") {
                return Err(CompileError::with_col(
                    first.line,
                    first.col,
                    "«_» нельзя использовать в присваивании с операцией",
                ));
            }
            if matches!(&first.kind, ExprKind::It) {
                return Err(CompileError::with_col(
                    first.line,
                    first.col,
                    "«it» обозначает значение конвейера и не может стоять слева от присваивания",
                ));
            }
            if !matches!(&first.kind, ExprKind::IndexDefault { .. }) {
                self.check_target(&first)?;
            }
            return Ok(self.wrap_postfix_if(
                line,
                StmtKind::AugAssign {
                    target: first,
                    op,
                    value,
                },
                guard,
            ));
        }
        Ok(StmtKind::Expr(first))
    }

    /// Выражение в простом операторе: если в самом конце строки стоит `if cond` без `else`,
    /// это постфиксное условие оператора; при наличии `else` — тернарное выражение.
    fn expr_or_postfix_if(&mut self) -> PResult<(Expr, Option<Expr>)> {
        self.nested(Self::expr_or_postfix_if_inner)
    }

    fn expr_or_postfix_if_inner(&mut self) -> PResult<(Expr, Option<Expr>)> {
        if let Some(lambda) = self.try_lambda()? {
            return Ok((lambda, None));
        }
        let first = self.coalesce()?;
        if self.at_kw("if") {
            self.bump();
            let cond = self.coalesce()?;
            if self.at_kw("else") {
                self.bump();
                let otherwise = self.expression()?;
                let line = first.line;
                let col = first.col;
                let ternary = self.mk(
                    line,
                    col,
                    ExprKind::IfExp {
                        cond: Box::new(cond),
                        then: Box::new(first),
                        otherwise: Box::new(otherwise),
                    },
                )?;
                return Ok((ternary, None));
            }
            if self.at_stmt_end() {
                return Ok((first, Some(cond)));
            }
            return self.expected("«else»");
        }
        Ok((first, None))
    }

    /// Выражение в простом операторе: `x, y = …` — кортеж без скобок; допускает постфиксный `if cond`
    /// в самом конце строки.
    fn statement_expr_or_postfix_if(&mut self) -> PResult<(Expr, Option<Expr>)> {
        let (first, guard) = self.expr_or_postfix_if()?;
        if guard.is_some() || !self.at_punct(",") {
            return Ok((first, guard));
        }
        let mut parts = vec![first];
        let mut final_guard = None;
        while self.eat_punct(",") {
            let (part, g) = self.expr_or_postfix_if()?;
            parts.push(part);
            if g.is_some() {
                final_guard = g;
                break;
            }
        }
        let line = parts[0].line;
        let col = parts[0].col;
        let tuple = self.mk(line, col, ExprKind::Tuple(parts))?;
        Ok((tuple, final_guard))
    }

    /// Выражение в простом операторе: `x, y = …` — это кортеж, даже без скобок.
    fn statement_expr(&mut self) -> PResult<Expr> {
        let first = self.expression()?;
        if !self.at_punct(",") {
            return Ok(first);
        }
        let mut parts = vec![first];
        while self.eat_punct(",") {
            parts.push(self.expression()?);
        }
        let line = parts[0].line;
        let col = parts[0].col;
        self.mk(line, col, ExprKind::Tuple(parts))
    }

    /// Цели присваивания: имена, элементы контейнеров и кортежи из них.
    fn assign_targets(&mut self, expr: Expr) -> PResult<Vec<Expr>> {
        if let ExprKind::Tuple(parts) = expr.kind {
            let mut targets = Vec::new();
            for part in parts {
                if matches!(part.kind, ExprKind::Tuple(_)) {
                    self.assign_targets(part.clone())?; // проверить вложенный кортеж
                    targets.push(part);
                } else {
                    self.check_target(&part)?;
                    targets.push(part);
                }
            }
            Ok(targets)
        } else {
            self.check_target(&expr)?;
            Ok(vec![expr])
        }
    }

    fn check_target(&self, expr: &Expr) -> PResult<()> {
        match expr.kind {
            ExprKind::Name(_) | ExprKind::Index { .. } | ExprKind::Attr { .. } => Ok(()),
            ExprKind::It => Err(CompileError::with_col(
                expr.line,
                expr.col,
                "«it» обозначает значение конвейера и не может стоять слева от присваивания",
            )),
            _ => Err(CompileError::with_col(
                expr.line,
                expr.col,
                "слева от «=» может стоять только имя, элемент контейнера или кортеж имён",
            )),
        }
    }

    // ---------------------------------------------------------------- имена в цикле

    fn pattern(&mut self) -> PResult<Pattern> {
        let first = self.pattern_primary()?;
        if !self.at_punct(",") {
            return Ok(first);
        }
        let mut parts = vec![first];
        while self.eat_punct(",") {
            parts.push(self.pattern_primary()?);
        }
        Ok(Pattern::Tuple {
            parts,
            paren: false,
        })
    }

    fn pattern_primary(&mut self) -> PResult<Pattern> {
        if self.eat_punct("(") {
            let inner = self.pattern()?;
            self.expect_punct(")")?;
            return Ok(match inner {
                Pattern::Tuple { parts, .. } => Pattern::Tuple { parts, paren: true },
                single => single,
            });
        }
        if let Tok::Ident(_) = &self.peek().tok {
            let name = self.ident()?;
            if name == "_" {
                Ok(Pattern::Wild)
            } else {
                Ok(Pattern::Name(name))
            }
        } else {
            self.expected("имя или кортеж имён")
        }
    }

    // ---------------------------------------------------------------- выражения

    fn expression(&mut self) -> PResult<Expr> {
        self.nested(Self::expression_inner)
    }

    fn expression_inner(&mut self) -> PResult<Expr> {
        if let Some(lambda) = self.try_lambda()? {
            return Ok(lambda);
        }
        self.if_expr()
    }

    fn if_expr(&mut self) -> PResult<Expr> {
        let first = self.coalesce()?;
        if self.at_kw("if") {
            self.bump();
            let cond = self.coalesce()?;
            self.expect_kw("else")?;
            let otherwise = self.expression()?;
            let line = first.line;
            let col = first.col;
            return self.mk(
                line,
                col,
                ExprKind::IfExp {
                    cond: Box::new(cond),
                    then: Box::new(first),
                    otherwise: Box::new(otherwise),
                },
            );
        }
        Ok(first)
    }

    fn coalesce(&mut self) -> PResult<Expr> {
        let lhs = self.or_expr()?;
        if self.eat_punct("??") {
            let rhs = self.nested(Self::coalesce)?;
            let line = lhs.line;
            let col = lhs.col;
            return self.mk(
                line,
                col,
                ExprKind::Coalesce {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            );
        }
        Ok(lhs)
    }

    /// Стрелочная функция: `x => …`, `(x, y) => …`, `() => …`.
    /// Скобки без `=>` — это кортеж или выражение в скобках, тогда позиция возвращается.
    fn try_lambda(&mut self) -> PResult<Option<Expr>> {
        let line = self.peek().line;
        let col = self.peek().col;
        if let Tok::Ident(_) = &self.peek().tok {
            if *self.after() == Tok::Punct("=>") {
                let params = vec![self.ident()?];
                self.bump();
                let body = self.expression()?;
                return Ok(Some(self.mk(
                    line,
                    col,
                    ExprKind::Lambda {
                        params,
                        body: Box::new(body),
                    },
                )?));
            }
            return Ok(None);
        }
        if self.at_punct("(") {
            let saved = self.pos;
            let mut params = Vec::new();
            self.bump();
            if !self.at_punct(")") {
                while let Tok::Ident(_) = &self.peek().tok {
                    params.push(self.ident()?);
                    if !self.eat_punct(",") {
                        break;
                    }
                }
            }
            if !self.at_punct(")") {
                self.pos = saved;
                return Ok(None);
            }
            self.bump();
            if self.at_punct("=>") {
                self.bump();
                let body = self.expression()?;
                return Ok(Some(self.mk(
                    line,
                    col,
                    ExprKind::Lambda {
                        params,
                        body: Box::new(body),
                    },
                )?));
            }
            self.pos = saved;
        }
        Ok(None)
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut operands = vec![self.and_expr()?];
        while self.at_kw("or") {
            if operands.len() >= 512 {
                return self.error("слишком длинная цепочка «or» (больше 512)");
            }
            self.bump();
            operands.push(self.and_expr()?);
        }
        if operands.len() == 1 {
            Ok(operands.pop().expect("есть хотя бы один операнд"))
        } else {
            let line = operands[0].line;
            let col = operands[0].col;
            self.mk(
                line,
                col,
                ExprKind::Boolean {
                    op: BoolOp::Or,
                    operands,
                },
            )
        }
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut operands = vec![self.not_expr()?];
        while self.at_kw("and") {
            if operands.len() >= 512 {
                return self.error("слишком длинная цепочка «and» (больше 512)");
            }
            self.bump();
            operands.push(self.not_expr()?);
        }
        if operands.len() == 1 {
            Ok(operands.pop().expect("есть хотя бы один операнд"))
        } else {
            let line = operands[0].line;
            let col = operands[0].col;
            self.mk(
                line,
                col,
                ExprKind::Boolean {
                    op: BoolOp::And,
                    operands,
                },
            )
        }
    }

    fn not_expr(&mut self) -> PResult<Expr> {
        if self.at_kw("not") {
            let line = self.peek().line;
            let col = self.peek().col;
            self.bump();
            let operand = self.nested(Self::not_expr)?;
            return self.mk(line, col, ExprKind::Not(Box::new(operand)));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let first = self.pipe_expr()?;
        let mut rest = Vec::new();
        loop {
            let op = if self.at_punct("==") {
                CmpOp::Eq
            } else if self.at_punct("!=") {
                CmpOp::Ne
            } else if self.at_punct("<") {
                CmpOp::Lt
            } else if self.at_punct("<=") {
                CmpOp::Le
            } else if self.at_punct(">") {
                CmpOp::Gt
            } else if self.at_punct(">=") {
                CmpOp::Ge
            } else if self.at_kw("in") {
                CmpOp::In
            } else if self.at_kw("not") && *self.after() == Tok::Kw("in") {
                self.bump();
                CmpOp::NotIn
            } else {
                break;
            };
            if rest.len() >= 32 {
                return self.error("слишком длинная цепочка сравнений (больше 32)");
            }
            self.bump();
            let rhs = self.pipe_expr()?;
            rest.push((op, rhs));
        }
        if rest.is_empty() {
            Ok(first)
        } else {
            let line = first.line;
            let col = first.col;
            self.mk(
                line,
                col,
                ExprKind::Compare {
                    first: Box::new(first),
                    rest,
                },
            )
        }
    }

    fn pipe_expr(&mut self) -> PResult<Expr> {
        let mut lhs = self.binary(0)?;
        let mut seen_pipe = false;
        loop {
            if seen_pipe && self.eat_punct("??") {
                let rhs = self.pipe_coalesce_rhs()?;
                let line = lhs.line;
                let col = lhs.col;
                lhs = self.mk(
                    line,
                    col,
                    ExprKind::Coalesce {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    },
                )?;
                continue;
            }
            let op = if self.eat_punct("|?>>") {
                PipeOp::FilterMap
            } else if self.eat_punct("|?>") {
                PipeOp::OptValue
            } else if self.eat_punct("|>>") {
                PipeOp::Map
            } else if self.eat_punct("|>") {
                PipeOp::Value
            } else {
                break;
            };
            seen_pipe = true;
            let (rhs, rhs_paren) = self.pipe_rhs()?;
            let line = lhs.line;
            let col = lhs.col;
            lhs = self.mk(
                line,
                col,
                ExprKind::Pipe {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    rhs_paren,
                },
            )?;
        }
        Ok(lhs)
    }

    fn pipe_coalesce_rhs(&mut self) -> PResult<Expr> {
        let lhs = self.binary(0)?;
        if self.eat_punct("??") {
            let rhs = self.nested(Self::pipe_coalesce_rhs)?;
            let line = lhs.line;
            let col = lhs.col;
            return self.mk(
                line,
                col,
                ExprKind::Coalesce {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            );
        }
        Ok(lhs)
    }

    fn pipe_rhs(&mut self) -> PResult<(Expr, bool)> {
        if let Some(lambda) = self.try_pipe_lambda()? {
            return Ok((lambda, false));
        }
        if self.at_punct("(") {
            let saved_pos = self.pos;
            let saved_pending = self.pending_newline.clone();
            let saved_depths = self.depths.len();
            self.bump();
            if !self.at_punct(")")
                && let Ok(inner) = self.expression()
                && self.eat_punct(")")
                && !matches!(
                    &self.peek().tok,
                    Tok::Punct(
                        "(" | "["
                            | "."
                            | "!"
                            | "**"
                            | "*"
                            | "/"
                            | "%"
                            | "+"
                            | "-"
                            | "++"
                            | "--"
                            | "<<"
                            | ">>"
                            | "&"
                            | "^"
                            | "|"
                            | ".."
                            | "..="
                    )
                )
            {
                return Ok((inner, true));
            }
            self.pos = saved_pos;
            self.pending_newline = saved_pending;
            self.depths.truncate(saved_depths);
        }
        Ok((self.binary(0)?, false))
    }

    /// Нескобочная стрелочная функция прямо на шаге конвейера: тело ограничено `binary(0)`,
    /// чтобы не поглощать следующий оператор `|>`.
    fn try_pipe_lambda(&mut self) -> PResult<Option<Expr>> {
        let line = self.peek().line;
        let col = self.peek().col;
        if let Tok::Ident(_) = &self.peek().tok {
            if *self.after() == Tok::Punct("=>") {
                let params = vec![self.ident()?];
                self.bump();
                let body = self.binary(0)?;
                return Ok(Some(self.mk(
                    line,
                    col,
                    ExprKind::Lambda {
                        params,
                        body: Box::new(body),
                    },
                )?));
            }
            return Ok(None);
        }
        if self.at_punct("(") {
            let saved = self.pos;
            let mut params = Vec::new();
            self.bump();
            if !self.at_punct(")") {
                while let Tok::Ident(_) = &self.peek().tok {
                    params.push(self.ident()?);
                    if !self.eat_punct(",") {
                        break;
                    }
                }
            }
            if !self.at_punct(")") {
                self.pos = saved;
                return Ok(None);
            }
            self.bump();
            if self.at_punct("=>") {
                self.bump();
                let body = self.binary(0)?;
                return Ok(Some(self.mk(
                    line,
                    col,
                    ExprKind::Lambda {
                        params,
                        body: Box::new(body),
                    },
                )?));
            }
            self.pos = saved;
        }
        Ok(None)
    }

    fn binary(&mut self, level: usize) -> PResult<Expr> {
        if level == BINARY_LEVELS.len() {
            return self.range_expr();
        }
        let mut lhs = self.binary(level + 1)?;
        loop {
            let found = BINARY_LEVELS[level]
                .iter()
                .find(|(text, _)| self.at_punct(text));
            let Some((_, op)) = found else { break };
            let op = *op;
            self.bump();
            let rhs = self.binary(level + 1)?;
            let line = lhs.line;
            let col = lhs.col;
            lhs = self.mk(
                line,
                col,
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            )?;
        }
        Ok(lhs)
    }

    fn range_expr(&mut self) -> PResult<Expr> {
        let start = self.factor()?;
        let inclusive = if self.eat_punct("..") {
            false
        } else if self.eat_punct("..=") {
            true
        } else {
            return Ok(start);
        };
        let stop = self.factor()?;
        let line = start.line;
        let col = start.col;
        self.mk(
            line,
            col,
            ExprKind::Range {
                start: Box::new(start),
                stop: Box::new(stop),
                inclusive,
            },
        )
    }

    fn factor(&mut self) -> PResult<Expr> {
        if self.at_punct("-") {
            let line = self.peek().line;
            let col = self.peek().col;
            self.bump();
            if let Tok::Int(text) = &self.peek().tok
                && !matches!(self.after(), Tok::Punct("**" | "." | "(" | "[" | "!"))
            {
                let digits = text.replace('_', "");
                if digits.parse::<i64>().is_err()
                    && let Ok(value) = format!("-{digits}").parse::<i64>()
                {
                    self.bump();
                    return self.mk(line, col, ExprKind::Int(value));
                }
            }
            let operand = self.nested(Self::factor)?;
            return self.mk(
                line,
                col,
                ExprKind::Unary {
                    op: UnOp::Neg,
                    operand: Box::new(operand),
                },
            );
        }
        self.power()
    }

    /// `**` правоассоциативен и сильнее унарного минуса слева: `-2 ** 2` — это `-(2 ** 2)`.
    fn power(&mut self) -> PResult<Expr> {
        let base = self.postfix()?;
        if self.at_punct("**") {
            self.bump();
            let exp = self.nested(Self::factor)?;
            let line = base.line;
            let col = base.col;
            return self.mk(
                line,
                col,
                ExprKind::Binary {
                    op: BinOp::Pow,
                    lhs: Box::new(base),
                    rhs: Box::new(exp),
                },
            );
        }
        Ok(base)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut expr = self.primary()?;
        loop {
            if matches!(expr.kind, ExprKind::Name(_))
                && self.at_punct("!")
                && matches!(self.after(), Tok::Punct("("))
            {
                self.bump();
                if let ExprKind::Name(ref mut name) = expr.kind {
                    name.push('!');
                }
                let args = self.args()?;
                let line = expr.line;
                let col = expr.col;
                expr = self.mk(
                    line,
                    col,
                    ExprKind::Call {
                        func: Box::new(expr),
                        args,
                    },
                )?;
            } else if self.at_punct("(") {
                let args = self.args()?;
                let line = expr.line;
                let col = expr.col;
                expr = self.mk(
                    line,
                    col,
                    ExprKind::Call {
                        func: Box::new(expr),
                        args,
                    },
                )?;
            } else if self.at_punct("[") {
                self.bump();
                expr = self.index_or_slice(expr)?;
            } else if self.at_punct(".") {
                self.bump();
                let mut name = self.ident()?;
                let line = expr.line;
                let col = expr.col;
                if self.at_punct("!") && matches!(self.after(), Tok::Punct("(")) {
                    self.bump();
                    name.push('!');
                }
                expr = if self.at_punct("(") {
                    let args = self.args()?;
                    self.mk(
                        line,
                        col,
                        ExprKind::Method {
                            recv: Box::new(expr),
                            name,
                            args,
                        },
                    )?
                } else {
                    self.mk(
                        line,
                        col,
                        ExprKind::Attr {
                            recv: Box::new(expr),
                            name,
                        },
                    )?
                };
            } else if self.eat_punct("!") {
                let line = expr.line;
                let col = expr.col;
                expr = self.mk(line, col, ExprKind::Unwrap(Box::new(expr)))?;
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn index_or_slice(&mut self, recv: Expr) -> PResult<Expr> {
        let line = recv.line;
        let col = recv.col;
        if self.at_punct(":") {
            self.bump();
            let stop = self.slice_bound()?;
            let step = if self.eat_punct(":") {
                self.slice_step_bound()?
            } else {
                None
            };
            self.expect_punct("]")?;
            return self.mk(
                line,
                col,
                ExprKind::Slice {
                    recv: Box::new(recv),
                    start: None,
                    stop,
                    step,
                },
            );
        }
        let first = self.expression()?;
        if self.at_punct(":") {
            self.bump();
            let stop = self.slice_bound()?;
            let step = if self.eat_punct(":") {
                self.slice_step_bound()?
            } else {
                None
            };
            self.expect_punct("]")?;
            return self.mk(
                line,
                col,
                ExprKind::Slice {
                    recv: Box::new(recv),
                    start: Some(Box::new(first)),
                    stop,
                    step,
                },
            );
        }
        let mut parts = vec![first];
        let mut default = None;
        while self.eat_punct(",") {
            if matches!(&self.peek().tok, Tok::Ident(n) if n == "default")
                && *self.after() == Tok::Punct("=")
            {
                self.bump();
                self.bump();
                default = Some(self.expression()?);
                if self.at_punct(",") && *self.after() == Tok::Punct("]") {
                    self.bump();
                }
                break;
            }
            parts.push(self.expression()?);
        }
        self.expect_punct("]")?;
        let index = if parts.len() == 1 {
            parts.pop().expect("есть хотя бы один элемент")
        } else {
            let line = parts[0].line;
            let col = parts[0].col;
            self.mk(line, col, ExprKind::Tuple(parts))?
        };
        Ok(match default {
            Some(default) => self.mk(
                line,
                col,
                ExprKind::IndexDefault {
                    recv: Box::new(recv),
                    index: Box::new(index),
                    default: Box::new(default),
                },
            )?,
            None => self.mk(
                line,
                col,
                ExprKind::Index {
                    recv: Box::new(recv),
                    index: Box::new(index),
                },
            )?,
        })
    }

    fn slice_bound(&mut self) -> PResult<Option<Box<Expr>>> {
        if self.at_punct("]") || self.at_punct(":") {
            Ok(None)
        } else {
            Ok(Some(Box::new(self.expression()?)))
        }
    }

    fn slice_step_bound(&mut self) -> PResult<Option<Box<Expr>>> {
        if self.at_punct("]") {
            Ok(None)
        } else {
            Ok(Some(Box::new(self.expression()?)))
        }
    }

    fn comp_clauses(&mut self) -> PResult<Vec<CompClause>> {
        let mut clauses = Vec::new();
        let mut depth = 0usize;
        while self.at_kw("for") {
            depth += 1;
            if depth > crate::lexer::MAX_NESTING {
                return self.error("слишком глубокая вложенность включения");
            }
            self.bump();
            let pattern = self.pattern()?;
            self.expect_kw("in")?;
            let iter = self.coalesce()?;
            let mut conds = Vec::new();
            while self.at_kw("if") {
                depth += 1;
                if depth > crate::lexer::MAX_NESTING {
                    return self.error("слишком глубокая вложенность включения");
                }
                self.bump();
                conds.push(self.coalesce()?);
            }
            let cond = match conds.len() {
                0 => None,
                1 => conds.pop(),
                _ => {
                    let line = conds[0].line;
                    let col = conds[0].col;
                    Some(self.mk(
                        line,
                        col,
                        ExprKind::Boolean {
                            op: BoolOp::And,
                            operands: conds,
                        },
                    )?)
                }
            };
            clauses.push(CompClause {
                pattern,
                iter,
                cond,
            });
        }
        Ok(clauses)
    }

    fn args(&mut self) -> PResult<Vec<Arg>> {
        self.expect_punct("(")?;
        let mut args = Vec::new();
        let mut names = HashSet::new();
        if self.eat_punct(")") {
            return Ok(args);
        }
        loop {
            // `имя =` — именованный аргумент; `имя =>` — стрелочная функция
            let named =
                matches!(&self.peek().tok, Tok::Ident(_)) && *self.after() == Tok::Punct("=");
            let name = if named { Some(self.ident()?) } else { None };
            if let Some(key) = &name {
                if !names.insert(key.clone()) {
                    return self.error(format!("именованный аргумент «{key}» указан дважды"));
                }
                self.bump();
            }
            let value = self.expression()?;
            if args.is_empty() && name.is_none() && self.at_kw("for") {
                let line = value.line;
                let col = value.col;
                let clauses = self.comp_clauses()?;
                let comp = self.mk(
                    line,
                    col,
                    ExprKind::Comprehension {
                        expr: Box::new(value),
                        clauses,
                    },
                )?;
                self.expect_punct(")")?;
                return Ok(vec![Arg {
                    name: None,
                    value: comp,
                }]);
            }
            args.push(Arg { name, value });
            if self.eat_punct(",") {
                if self.eat_punct(")") {
                    return Ok(args);
                }
                continue;
            }
            self.expect_punct(")")?;
            return Ok(args);
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        let line = self.peek().line;
        let col = self.peek().col;
        let kind = match self.peek().tok.clone() {
            Tok::Int(text) => {
                self.bump();
                let digits = text.replace('_', "");
                let value = digits.parse::<i64>().map_err(|_| {
                    CompileError::with_col(line, col, "целое не помещается в 64 бита")
                })?;
                ExprKind::Int(value)
            }
            Tok::Float(text) => {
                self.bump();
                let value: f64 = text
                    .replace('_', "")
                    .parse()
                    .map_err(|_| CompileError::with_col(line, col, "неверное дробное число"))?;
                ExprKind::Float(value)
            }
            Tok::Str(text) => {
                self.bump();
                ExprKind::Str(text)
            }
            Tok::Kw("true") => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::Kw("false") => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Kw("null") => {
                self.bump();
                ExprKind::Null
            }
            Tok::Kw("it") => {
                self.bump();
                ExprKind::It
            }
            Tok::Kw("X") => {
                self.bump();
                ExprKind::Int(0)
            }
            Tok::Kw("Y") => {
                self.bump();
                ExprKind::Int(1)
            }
            Tok::Kw("Z") => {
                self.bump();
                ExprKind::Int(2)
            }
            Tok::Kw("match") => {
                self.bump();
                if self.starts_match_arms(self.pos) || self.at_punct(":") {
                    let arms = if self.at_punct(":") {
                        self.match_indented_expr_arms()?
                    } else {
                        self.match_expr_arms()?
                    };
                    let subject =
                        self.mk(line, col, ExprKind::Name(IMPLICIT_MATCH_ARG.to_string()))?;
                    let body = self.mk(
                        line,
                        col,
                        ExprKind::Match {
                            subject: Box::new(subject),
                            arms,
                        },
                    )?;
                    ExprKind::Lambda {
                        params: vec![IMPLICIT_MATCH_ARG.to_string()],
                        body: Box::new(body),
                    }
                } else {
                    let subject = self.statement_expr()?;
                    let arms = if self.at_punct(":") {
                        self.match_indented_expr_arms()?
                    } else if self.at_punct("{") {
                        self.match_expr_arms()?
                    } else {
                        return self.expected("«:» или «{»");
                    };
                    ExprKind::Match {
                        subject: Box::new(subject),
                        arms,
                    }
                }
            }
            Tok::Ident(ref name) if name == "do" && self.is_do_block_start() => self.do_block()?,
            Tok::Ident(name) => {
                self.bump();
                ExprKind::Name(name)
            }
            Tok::Punct("(") => {
                self.bump();
                let first = self.expression()?;
                let mut parts = vec![first];
                while self.eat_punct(",") {
                    if self.at_punct(")") {
                        break;
                    }
                    parts.push(self.expression()?);
                }
                self.expect_punct(")")?;
                if parts.len() == 1 {
                    parts.pop().expect("есть хотя бы один элемент").kind
                } else {
                    ExprKind::Tuple(parts)
                }
            }
            Tok::Punct("[") => {
                self.bump();
                if self.eat_punct("]") {
                    ExprKind::List(Vec::new())
                } else {
                    let first = self.expression()?;
                    if self.at_kw("for") {
                        let clauses = self.comp_clauses()?;
                        self.expect_punct("]")?;
                        ExprKind::Comprehension {
                            expr: Box::new(first),
                            clauses,
                        }
                    } else {
                        let mut parts = vec![first];
                        while self.eat_punct(",") {
                            if self.at_punct("]") {
                                break;
                            }
                            parts.push(self.expression()?);
                        }
                        self.expect_punct("]")?;
                        ExprKind::List(parts)
                    }
                }
            }
            Tok::Punct("{") => {
                self.bump();
                if self.eat_punct("}") {
                    ExprKind::Dict(Vec::new())
                } else {
                    let first = self.expression()?;
                    if self.at_punct(":") {
                        self.bump();
                        let value = self.expression()?;
                        if self.at_kw("for") {
                            let clauses = self.comp_clauses()?;
                            self.expect_punct("}")?;
                            ExprKind::DictComp {
                                key: Box::new(first),
                                value: Box::new(value),
                                clauses,
                            }
                        } else {
                            let mut pairs = vec![(first, value)];
                            while self.eat_punct(",") {
                                if self.at_punct("}") {
                                    break;
                                }
                                let key = self.expression()?;
                                self.expect_punct(":")?;
                                pairs.push((key, self.expression()?));
                            }
                            self.expect_punct("}")?;
                            ExprKind::Dict(pairs)
                        }
                    } else if self.at_kw("for") {
                        let clauses = self.comp_clauses()?;
                        self.expect_punct("}")?;
                        ExprKind::SetComp {
                            expr: Box::new(first),
                            clauses,
                        }
                    } else {
                        let mut parts = vec![first];
                        while self.eat_punct(",") {
                            if self.at_punct("}") {
                                break;
                            }
                            parts.push(self.expression()?);
                        }
                        self.expect_punct("}")?;
                        ExprKind::Set(parts)
                    }
                }
            }
            other => {
                return Err(CompileError::with_col(
                    line,
                    col,
                    format!("неожиданный {}", describe(&other)),
                ));
            }
        };
        self.mk(line, col, kind)
    }

    fn is_do_block_start(&self) -> bool {
        if self.pending_newline.is_some() {
            return false;
        }
        let mut idx = self.pos + 1;
        while idx < self.toks.len() && self.toks[idx].tok == Tok::Newline {
            idx += 1;
        }
        matches!(self.toks.get(idx).map(|t| &t.tok), Some(Tok::Punct("{")))
    }

    fn do_block(&mut self) -> PResult<ExprKind> {
        self.nested(|p| {
            p.bump(); // "do"
            p.eat_newlines();
            p.expect_punct("{")?;
            p.do_depth += 1;
            let res = (|| -> PResult<ExprKind> {
                let mut stmts = Vec::new();
                let mut trailing_semi = false;
                loop {
                    p.eat_newlines();
                    if p.eat_punct(";") {
                        trailing_semi = true;
                        continue;
                    }
                    if p.at_punct("}") || p.at(&Tok::Eof) {
                        break;
                    }
                    p.last_stmt_semi = false;
                    let s = p.stmt()?;
                    if matches!(s.kind, StmtKind::FnDef { .. }) {
                        return Err(CompileError::with_col(
                            s.line,
                            1,
                            "объявление «fn» внутри «do { ... }» не поддерживается — используйте стрелочную функцию",
                        ));
                    }
                    trailing_semi = p.last_stmt_semi;
                    stmts.push(s);
                }
                p.expect_punct("}")?;
                let result = if !trailing_semi
                    && matches!(stmts.last(), Some(Stmt { kind: StmtKind::Expr(_), .. }))
                {
                    match stmts.pop().expect("последний оператор существует").kind {
                        StmtKind::Expr(tail) => Some(Box::new(tail)),
                        _ => unreachable!(),
                    }
                } else {
                    None
                };
                Ok(ExprKind::DoBlock { stmts, result })
            })();
            p.do_depth -= 1;
            res
        })
    }
}

fn parse_i64_literal(text: &str, neg: bool, line: u32, col: u32) -> PResult<i64> {
    let digits = text.replace('_', "");
    let raw = if neg { format!("-{digits}") } else { digits };
    raw.parse::<i64>()
        .map_err(|_| CompileError::with_col(line, col, "целое не помещается в 64 бита"))
}

fn const_int_kw(tok: &Tok) -> Option<i64> {
    match tok {
        Tok::Kw("X") => Some(0),
        Tok::Kw("Y") => Some(1),
        Tok::Kw("Z") => Some(2),
        _ => None,
    }
}

fn push_or_alt(alts: &mut Vec<MatchPat>, pat: MatchPat) {
    if let MatchPat::Or(sub) = pat {
        alts.extend(sub);
    } else {
        alts.push(pat);
    }
}

fn pat_has_bindings(pat: &MatchPat) -> bool {
    match pat {
        MatchPat::Name(_) => true,
        MatchPat::Tuple(parts) | MatchPat::Or(parts) => parts.iter().any(pat_has_bindings),
        MatchPat::List { prefix, rest } => {
            prefix.iter().any(pat_has_bindings) || rest.as_deref().is_some_and(pat_has_bindings)
        }
        MatchPat::Parse { inner, .. } => inner.as_deref().is_some_and(pat_has_bindings),
        MatchPat::Wild
        | MatchPat::Int(_)
        | MatchPat::Float(_)
        | MatchPat::Bool(_)
        | MatchPat::Str(_)
        | MatchPat::Null
        | MatchPat::Range { .. } => false,
    }
}

fn check_no_duplicate_bindings(
    pat: &MatchPat,
    line: u32,
    col: u32,
    seen: &mut HashSet<String>,
) -> PResult<()> {
    match pat {
        MatchPat::Name(name) => {
            if !seen.insert(name.clone()) {
                return Err(CompileError::with_col(
                    line,
                    col,
                    format!("имя «{name}» повторяется в шаблоне"),
                ));
            }
            Ok(())
        }
        MatchPat::Tuple(parts) | MatchPat::Or(parts) => {
            for part in parts {
                check_no_duplicate_bindings(part, line, col, seen)?;
            }
            Ok(())
        }
        MatchPat::List { prefix, rest } => {
            for part in prefix {
                check_no_duplicate_bindings(part, line, col, seen)?;
            }
            if let Some(rest) = rest {
                check_no_duplicate_bindings(rest, line, col, seen)?;
            }
            Ok(())
        }
        MatchPat::Parse { inner, .. } => {
            if let Some(inner) = inner {
                check_no_duplicate_bindings(inner, line, col, seen)?;
            }
            Ok(())
        }
        MatchPat::Wild
        | MatchPat::Int(_)
        | MatchPat::Float(_)
        | MatchPat::Bool(_)
        | MatchPat::Str(_)
        | MatchPat::Null
        | MatchPat::Range { .. } => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_expr(text: &str) -> Expr {
        let tokens = lex(&format!("{text}\n")).expect("лексика");
        let mut parser = Parser {
            toks: &tokens,
            pos: 0,
            pending_newline: None,
            depths: Vec::new(),
            nesting: 0,
            next_stmt_id: 0,
            do_depth: 0,
            last_stmt_semi: false,
        };
        let expr = parser.expression().expect("разбор выражения");
        assert_eq!(
            parser.peek().tok,
            Tok::Newline,
            "разобрано не всё выражение: {text}"
        );
        expr
    }

    fn parse_src(text: &str) -> Result<Program, CompileError> {
        parse(&lex(text).expect("лексика"))
    }

    /// Компактная запись выражения для сравнения в тестах.
    fn show(expr: &Expr) -> String {
        use ExprKind::*;
        match &expr.kind {
            Int(n) => n.to_string(),
            Float(n) => format!("{n}?"),
            Str(s) => format!("{s:?}"),
            Bool(b) => b.to_string(),
            Null => "null".to_string(),
            Name(n) => n.clone(),
            Attr { recv, name } => format!(".{} {}", name, show(recv)),
            Tuple(parts) => format!(
                "(tuple {})",
                parts.iter().map(show).collect::<Vec<_>>().join(" ")
            ),
            List(parts) => format!("[{}]", parts.iter().map(show).collect::<Vec<_>>().join(" ")),
            Dict(pairs) => format!(
                "{{{}}}",
                pairs
                    .iter()
                    .map(|(k, v)| format!("{}: {}", show(k), show(v)))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Set(parts) => format!(
                "{{set {}}}",
                parts.iter().map(show).collect::<Vec<_>>().join(" ")
            ),
            Unary { operand, .. } => format!("(- {})", show(operand)),
            Binary { op, lhs, rhs } => {
                let name = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Pow => "**",
                    BinOp::Concat => "++",
                    BinOp::Exclude => "--",
                    BinOp::Intersect => "&",
                    BinOp::Union => "|",
                    BinOp::SymDiff => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr => ">>",
                };
                format!("({name} {} {})", show(lhs), show(rhs))
            }
            Compare { first, rest } => {
                let mut text = show(first);
                for (op, rhs) in rest {
                    text.push_str(&format!(" {op:?} {}", show(rhs)));
                }
                text
            }
            Boolean { op, operands } => format!(
                "({op:?} {})",
                operands.iter().map(show).collect::<Vec<_>>().join(" ")
            ),
            Not(operand) => format!("(not {})", show(operand)),
            Call { func, args } => format!(
                "(call {} {})",
                show(func),
                args.iter()
                    .map(|a| show(&a.value))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Method { recv, name, args } => format!(
                "(.{name} {} {})",
                show(recv),
                args.iter()
                    .map(|a| show(&a.value))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Index { recv, index } => format!("(index {} {})", show(recv), show(index)),
            IndexDefault {
                recv,
                index,
                default,
            } => format!(
                "(index-default {} {} {})",
                show(recv),
                show(index),
                show(default)
            ),
            Slice {
                recv,
                start,
                stop,
                step,
            } => match step {
                Some(s) => format!(
                    "(slice {} {} {} {})",
                    show(recv),
                    start.as_ref().map(|e| show(e)).unwrap_or_default(),
                    stop.as_ref().map(|e| show(e)).unwrap_or_default(),
                    show(s)
                ),
                None => format!(
                    "(slice {} {} {})",
                    show(recv),
                    start.as_ref().map(|e| show(e)).unwrap_or_default(),
                    stop.as_ref().map(|e| show(e)).unwrap_or_default()
                ),
            },
            Range {
                start,
                stop,
                inclusive,
            } => format!(
                "({} {} {})",
                if *inclusive { "..=" } else { ".." },
                show(start),
                show(stop)
            ),
            Unwrap(operand) => format!("(! {})", show(operand)),
            Coalesce { lhs, rhs } => format!("(?? {} {})", show(lhs), show(rhs)),
            Lambda { params, body } => format!("(lambda {} {})", params.join(","), show(body)),
            IfExp {
                cond,
                then,
                otherwise,
            } => format!("(if {} {} {})", show(cond), show(then), show(otherwise)),
            Match { subject, arms } => format!(
                "(match {} {})",
                show(subject),
                arms.iter()
                    .map(|a| match &a.guard {
                        Some(g) =>
                            format!("({} if {} => {})", show_pat(&a.pat), show(g), show(&a.body)),
                        None => format!("({} => {})", show_pat(&a.pat), show(&a.body)),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Comprehension { expr, clauses } => {
                format!("(comp {} {})", show(expr), show_clauses(clauses))
            }
            SetComp { expr, clauses } => {
                format!("(setcomp {} {})", show(expr), show_clauses(clauses))
            }
            DictComp {
                key,
                value,
                clauses,
            } => format!(
                "(dictcomp {}: {} {})",
                show(key),
                show(value),
                show_clauses(clauses)
            ),
            It => "it".to_string(),
            Pipe {
                op,
                lhs,
                rhs,
                rhs_paren,
            } => {
                let s = match op {
                    PipeOp::Value => "|>",
                    PipeOp::OptValue => "|?>",
                    PipeOp::Map => "|>>",
                    PipeOp::FilterMap => "|?>>",
                };
                if *rhs_paren {
                    format!("({s} {} ({}))", show(lhs), show(rhs))
                } else {
                    format!("({s} {} {})", show(lhs), show(rhs))
                }
            }
            PipeBind(pb) => format!(
                "(pipebind{} {} {} {})",
                if pb.optional { "?" } else { "" },
                pb.var,
                show(&pb.input),
                show(&pb.body)
            ),
            DoBlock { stmts, result } => format!(
                "(do {} {:?})",
                stmts.len(),
                result.as_ref().map(|e| show(e))
            ),
        }
    }

    fn show_clauses(clauses: &[CompClause]) -> String {
        clauses
            .iter()
            .map(|c| {
                format!(
                    "in {} {}",
                    show(&c.iter),
                    c.cond.as_ref().map(show).unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn show_pat(pat: &MatchPat) -> String {
        match pat {
            MatchPat::Wild => "_".to_string(),
            MatchPat::Name(n) => n.clone(),
            MatchPat::Int(n) => n.to_string(),
            MatchPat::Float(f) => format!("{f}?"),
            MatchPat::Bool(b) => b.to_string(),
            MatchPat::Str(s) => format!("{s:?}"),
            MatchPat::Null => "null".to_string(),
            MatchPat::Tuple(parts) => format!(
                "({})",
                parts.iter().map(show_pat).collect::<Vec<_>>().join(", ")
            ),
            MatchPat::List { prefix, rest } => {
                let mut items: Vec<String> = prefix.iter().map(show_pat).collect();
                if let Some(r) = rest {
                    items.push(format!("..{}", show_pat(r)));
                }
                format!("[{}]", items.join(", "))
            }
            MatchPat::Range { lo, hi, inclusive } => {
                format!("{lo}{}{hi}", if *inclusive { "..=" } else { ".." })
            }
            MatchPat::Or(alts) => alts.iter().map(show_pat).collect::<Vec<_>>().join("|"),
            MatchPat::Parse {
                template, inner, ..
            } => match inner {
                Some(p) => format!("parse({template:?}, {})", show_pat(p)),
                None => format!("parse({template:?})"),
            },
        }
    }

    fn shown(text: &str) -> String {
        show(&parse_expr(text))
    }

    #[test]
    fn arithmetic_precedence() {
        assert_eq!(shown("1 + 2 * 3"), "(+ 1 (* 2 3))");
        assert_eq!(shown("(1 + 2) * 3"), "(* (+ 1 2) 3)");
        assert_eq!(shown("10 - 2 - 3"), "(- (- 10 2) 3)"); // левоассоциативно
        assert_eq!(shown("2 ** 3 ** 2"), "(** 2 (** 3 2))"); // правоассоциативно
        assert_eq!(shown("-2 ** 2"), "(- (** 2 2))"); // как в Python
        assert_eq!(shown("2 ** -1"), "(** 2 (- 1))");
        assert_eq!(shown("1_000 + 2"), "(+ 1000 2)"); // разделители групп убраны
    }

    #[test]
    fn set_and_boolean_levels() {
        assert_eq!(shown("a -- b ++ c + d"), "(++ (-- a b) (+ c d))");
        assert_eq!(shown("a | b ^ c & d"), "(| a (^ b (& c d)))");
        assert_eq!(shown("a and b or c"), "(Or (And a b) c)");
        assert_eq!(shown("not a == b"), "(not a Eq b)");
        // сравнение слабее «&»: (xs & ys) == zs
        assert_eq!(shown("xs & ys == zs"), "(& xs ys) Eq zs");
    }

    #[test]
    fn comparisons_chain() {
        assert_eq!(shown("0 <= x < n"), "0 Le x Lt n");
        assert_eq!(shown("x not in xs"), "x NotIn xs");
        assert_eq!(shown("a == b != c"), "a Eq b Ne c");
    }

    #[test]
    fn arrows_are_not_comparisons() {
        assert_eq!(shown("x => x + 1"), "(lambda x (+ x 1))");
        assert_eq!(shown("(x, y) => x + y"), "(lambda x,y (+ x y))");
        assert_eq!(shown("() => 1"), "(lambda  1)");
        assert_eq!(shown("(x) => x"), "(lambda x x)");
        assert_eq!(shown("x >= 1"), "x Ge 1");
        assert_eq!(shown("(x, y)"), "(tuple x y)");
    }

    #[test]
    fn postfix_chain() {
        assert_eq!(
            shown("f(1, key = 2)[0].m(3)"),
            "(.m (index (call f 1 2) 0) 3)"
        );
        assert_eq!(shown("g[x, y]"), "(index g (tuple x y))");
        assert_eq!(shown("s[1:]"), "(slice s 1 )");
        assert_eq!(shown("s[:2]"), "(slice s  2)");
        assert_eq!(shown("s[1:2]"), "(slice s 1 2)");
        assert_eq!(shown("g.w"), ".w g");
        assert_eq!(shown("xs.map(x => x * 2)"), "(.map xs (lambda x (* x 2)))");
    }

    #[test]
    fn containers() {
        assert_eq!(shown("[1, 2]"), "[1 2]");
        assert_eq!(shown("[]"), "[]");
        assert_eq!(shown("{}"), "{}");
        assert_eq!(shown("{1: 2, 3: 4}"), "{1: 2 3: 4}");
        assert_eq!(shown("{1, 2}"), "{set 1 2}");
        assert_eq!(
            shown("[x * 2 for x in xs if x > 0]"),
            "(comp (* x 2) in xs x Gt 0)"
        );
        assert_eq!(shown("a if c else b"), "(if c a b)");
    }

    #[test]
    fn program_with_sections_and_statements() {
        let program = parse_src(
            "common:\n    n = 5\n    fn twice(x):\n        return x * 2\n\npart2:\n    pass\n\npart1:\n    total = 0\n    for i, x in items:\n        if x > 0 and i != 3:\n            total += x\n        elif x == 0:\n            continue\n        else:\n            break\n    while total > 100:\n        total = total / 2\n    assert total >= 0\n    print(total)\n",
        )
        .expect("разбор программы");
        let kinds: Vec<SectionKind> = program.sections.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![SectionKind::Common, SectionKind::Part2, SectionKind::Part1]
        );

        let common = program.section(SectionKind::Common).unwrap();
        assert_eq!(common.body.len(), 2);
        assert!(
            matches!(&common.body[1].kind, StmtKind::FnDef { name, params, .. } if name == "twice" && params == &["x"])
        );

        let part1 = program.section(SectionKind::Part1).unwrap();
        // присваивание, for с if внутри, while, assert, print
        assert_eq!(part1.body.len(), 5);
        let StmtKind::For { pattern, body, .. } = &part1.body[1].kind else {
            panic!("ожидался for, получено {:?}", part1.body[1].kind);
        };
        assert_eq!(
            pattern,
            &Pattern::Tuple {
                parts: vec![Pattern::Name("i".into()), Pattern::Name("x".into())],
                paren: false
            }
        );
        assert!(matches!(
            &body[0].kind,
            StmtKind::If { arms, otherwise } if arms.len() == 2 && otherwise.is_some()
        ));
        assert!(matches!(&part1.body[2].kind, StmtKind::While { .. }));
        assert!(matches!(&part1.body[3].kind, StmtKind::Assert(_)));
        assert!(matches!(&part1.body[4].kind, StmtKind::Expr(_)));
    }

    #[test]
    fn else_if_and_elif_chains() {
        let program = parse_src(
            "part1:\n    if x > 0:\n        a = 1\n    else if x == 0:\n        a = 2\n    elif x == -1:\n        a = 3\n    else:\n        if y > 0:\n            a = 4\n",
        )
        .expect("цепочка if / else if / elif / else");
        let part1 = program.section(SectionKind::Part1).unwrap();
        let StmtKind::If { arms, otherwise } = &part1.body[0].kind else {
            panic!("ожидался if, получено {:?}", part1.body[0].kind);
        };
        assert_eq!(arms.len(), 3);
        let nested = otherwise.as_ref().expect("ветка else");
        assert!(
            matches!(&nested[0].kind, StmtKind::If { arms, otherwise: None } if arms.len() == 1)
        );

        // `else` без `:` перед переносом строки не склеивается со следующим `if`
        assert!(
            parse_src("part1:\n    if x:\n        pass\n    else\n    if y:\n        pass\n")
                .is_err()
        );

        // `else if` без условия — ошибка
        assert!(
            parse_src("part1:\n    if x:\n        pass\n    else if:\n        pass\n").is_err()
        );

        // `else if` после `else:` — ошибка
        assert!(
            parse_src(
                "part1:\n    if x:\n        pass\n    else:\n        pass\n    else if y:\n        pass\n",
            )
            .is_err()
        );
    }

    #[test]
    fn loop_patterns_record_parentheses() {
        let program = parse_src("part1:\n    for (a, b) in points:\n        pass\n").unwrap();
        match &program.sections[0].body[0].kind {
            StmtKind::For { pattern, .. } => assert_eq!(
                pattern,
                &Pattern::Tuple {
                    parts: vec![Pattern::Name("a".into()), Pattern::Name("b".into())],
                    paren: true
                }
            ),
            other => panic!("ожидался for, получено {other:?}"),
        }
        let program = parse_src("part1:\n    for i, (a, b) in points:\n        pass\n").unwrap();
        match &program.sections[0].body[0].kind {
            StmtKind::For { pattern, .. } => assert_eq!(
                pattern,
                &Pattern::Tuple {
                    parts: vec![
                        Pattern::Name("i".into()),
                        Pattern::Tuple {
                            parts: vec![Pattern::Name("a".into()), Pattern::Name("b".into())],
                            paren: true
                        },
                    ],
                    paren: false,
                }
            ),
            other => panic!("ожидался for, получено {other:?}"),
        }
    }

    #[test]
    fn assignment_targets() {
        let program = parse_src("part1:\n    x, y = y, x\n    xs[0] = g[1, 2]\n    a, (b, c) = t\n    n += 1\n    return\n").unwrap();
        let body = &program.sections[0].body;
        match &body[0].kind {
            StmtKind::Assign { targets, .. } => assert_eq!(targets.len(), 2),
            other => panic!("{other:?}"),
        }
        match &body[1].kind {
            StmtKind::Assign { targets, .. } => {
                assert!(matches!(targets[0].kind, ExprKind::Index { .. }))
            }
            other => panic!("{other:?}"),
        }
        match &body[2].kind {
            StmtKind::Assign { targets, .. } => {
                assert_eq!(targets.len(), 2);
                assert!(matches!(targets[1].kind, ExprKind::Tuple(_)));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            &body[3].kind,
            StmtKind::AugAssign { op: BinOp::Add, .. }
        ));
        assert!(matches!(&body[4].kind, StmtKind::Return(None)));
    }

    #[test]
    fn error_messages() {
        let err = |text: &str| parse_src(text).expect_err("ожидалась ошибка").message;
        assert_eq!(
            err("part1:\n    if x > 0\n        pass\n"),
            "ожидался «:», а найден конец строки"
        );
        assert_eq!(
            err("main:\n    pass\n"),
            "внутри блока ожидается секция const, common, part1 или part2"
        );
        assert_eq!(
            err("part1:\n    if x:\n    pass\n"),
            "ожидался блок с отступом, а найден «pass»"
        );
        assert_eq!(
            err("part1:\n    x = 1\n      y = 2\n"),
            "неожиданный отступ"
        );
        assert_eq!(
            err("part1:\n    1 + 2 = x\n"),
            "слева от «=» может стоять только имя, элемент контейнера или кортеж имён"
        );
        assert_eq!(
            err("part1:\n    fn f(x y):\n        pass\n"),
            "ожидался «)», а найден «y»"
        );
        assert_eq!(
            err("part1:\n"),
            "ожидался блок с отступом, а найден конец программы"
        );
        assert_eq!(err("part1:\n    x = \n"), "неожиданный конец строки");
    }

    #[test]
    fn i64_min_literal_and_overflow() {
        assert_eq!(
            parse_expr("-9223372036854775808").kind,
            ExprKind::Int(i64::MIN)
        );
        assert_eq!(
            parse_expr("-9_223_372_036_854_775_808").kind,
            ExprKind::Int(i64::MIN)
        );
        assert_eq!(
            shown("-9223372036854775808 + 1"),
            "(+ -9223372036854775808 1)"
        );
        assert_eq!(
            shown("2 ** -9223372036854775808"),
            "(** 2 -9223372036854775808)"
        );
        // -2 ** 2 и 2 ** -1 сохраняют прежнюю структуру AST
        assert_eq!(shown("-2 ** 2"), "(- (** 2 2))");
        assert_eq!(shown("2 ** -1"), "(** 2 (- 1))");

        let err = |text: &str| {
            parse_src(&format!("part1:\n    x = {text}\n"))
                .expect_err("ожидалось переполнение")
                .message
        };
        assert_eq!(err("9223372036854775808"), "целое не помещается в 64 бита");
        assert_eq!(err("-9223372036854775809"), "целое не помещается в 64 бита");
        assert_eq!(
            err("-9223372036854775808 ** 2"),
            "целое не помещается в 64 бита"
        );
    }

    #[test]
    fn trailing_commas_in_calls_and_fn_defs() {
        assert_eq!(shown("f(1,)"), "(call f 1)");
        assert_eq!(shown("f(1, 2,)"), "(call f 1 2)");
        assert_eq!(shown("f(1, key=2,)"), "(call f 1 2)");
        assert_eq!(shown("xs.m(1, 2,)"), "(.m xs 1 2)");

        let program = parse_src(
            "common:\n    fn f(x, y,):\n        return x + y\n    fn g(x,):\n        return x\npart1:\n    print(f(1, 2,))\n",
        )
        .expect("висящие запятые в fn и вызове");
        let common = program.section(SectionKind::Common).unwrap();
        assert!(matches!(
            &common.body[0].kind,
            StmtKind::FnDef { name, params, .. } if name == "f" && params == &["x", "y"]
        ));
        assert!(matches!(
            &common.body[1].kind,
            StmtKind::FnDef { name, params, .. } if name == "g" && params == &["x"]
        ));

        assert!(parse_src("part1:\n    f(,)\n").is_err());
        assert!(parse_src("part1:\n    f(1,,)\n").is_err());
        assert!(parse_src("common:\n    fn f(,):\n        pass\n").is_err());
        assert!(parse_src("common:\n    fn f(x,,):\n        pass\n").is_err());
    }

    #[test]
    fn return_unparenthesized_tuple() {
        let program = parse_src(
            "common:\n    fn pair(a, b):\n        return a, b\n    fn triple(a, b, c):\n        return a, b, c\n",
        )
        .expect("return без скобок");
        let common = program.section(SectionKind::Common).unwrap();
        let StmtKind::FnDef { body, .. } = &common.body[0].kind else {
            panic!("ожидалась функция");
        };
        let StmtKind::Return(Some(expr)) = &body[0].kind else {
            panic!("ожидался return со значением");
        };
        assert_eq!(show(expr), "(tuple a b)");

        let StmtKind::FnDef { body, .. } = &common.body[1].kind else {
            panic!("ожидалась функция");
        };
        let StmtKind::Return(Some(expr)) = &body[0].kind else {
            panic!("ожидался return со значением");
        };
        assert_eq!(show(expr), "(tuple a b c)");
    }

    #[test]
    fn stmt_ids_are_unique_and_sequential() {
        fn collect_ids(stmts: &[Stmt], out: &mut Vec<usize>) {
            for stmt in stmts {
                out.push(stmt.id);
                match &stmt.kind {
                    StmtKind::If { arms, otherwise } => {
                        for (_, body) in arms {
                            collect_ids(body, out);
                        }
                        if let Some(body) = otherwise {
                            collect_ids(body, out);
                        }
                    }
                    StmtKind::Match { arms, .. } => {
                        for arm in arms {
                            collect_ids(&arm.body, out);
                        }
                    }
                    StmtKind::While { body, .. }
                    | StmtKind::For { body, .. }
                    | StmtKind::FnDef { body, .. } => collect_ids(body, out),
                    _ => {}
                }
            }
        }

        let program = parse_src(
            "common:\n    fn f(x):\n        if x > 0:\n            return x\n        else:\n            return 0\npart1:\n    for i in range(3):\n        pass\n    while false:\n        break\n    match 1:\n        case 1: pass\n        case _:\n            print(1)\n",
        )
        .unwrap();
        let mut ids = Vec::new();
        for section in &program.sections {
            collect_ids(&section.body, &mut ids);
        }
        assert_eq!(ids, (0..ids.len()).collect::<Vec<_>>());
        assert_eq!(ids.len(), 11);
    }

    #[test]
    fn new_operators_precedence_and_postfix() {
        // сдвиги слабее + - и сильнее & | ^
        assert_eq!(shown("a + 1 << 2"), "(<< (+ a 1) 2)");
        assert_eq!(shown("x >> 2 & 1"), "(& (>> x 2) 1)");
        assert_eq!(shown("1 << 3 | 1 << 5"), "(| (<< 1 3) (<< 1 5))");
        assert_eq!(shown("a << 1 << 2"), "(<< (<< a 1) 2)");

        // диапазоны выше бинарной арифметики/наборов и ниже унарного минуса
        assert_eq!(shown("0..10"), "(.. 0 10)");
        assert_eq!(shown("0..=10"), "(..= 0 10)");
        assert_eq!(shown("a + 1..b * 2"), "(+ a (* (.. 1 b) 2))");
        assert_eq!(shown("(a + 1)..(b * 2)"), "(.. (+ a 1) (* b 2))");
        assert_eq!(shown("x in 0..10"), "x In (.. 0 10)");
        assert_eq!(shown("x in 0..=10"), "x In (..= 0 10)");

        // ?? правоассоциативен, между if-else и or
        assert_eq!(shown("a ?? b"), "(?? a b)");
        assert_eq!(shown("a ?? b ?? c"), "(?? a (?? b c))");
        assert_eq!(shown("a ?? 0 if flag else 1"), "(if flag (?? a 0) 1)");
        assert_eq!(shown("a ?? b + 1"), "(?? a (+ b 1))");

        // постфиксный !
        assert_eq!(shown("x!"), "(! x)");
        assert_eq!(shown("m.get(k)!"), "(! (.get m k))");
        assert_eq!(shown("a[0]!.len()"), "(.len (! (index a 0)) )");
        assert_eq!(shown("x!!"), "(! (! x))");
        assert_eq!(shown("-x!"), "(- (! x))");
        assert_eq!(shown("x! != 0"), "(! x) Ne 0");

        // индекс со значением по умолчанию
        assert_eq!(shown("m[k, default=0]"), "(index-default m k 0)");
        assert_eq!(
            shown("m[(x, y), default=0]"),
            "(index-default m (tuple x y) 0)"
        );
        assert_eq!(
            shown("m[x, y, default=0]"),
            "(index-default m (tuple x y) 0)"
        );
        // имя `default` без `=` остаётся обычным кортежным индексом
        assert_eq!(shown("m[k, default]"), "(index m (tuple k default))");
        assert!(parse_src("part1:\n    m[k, default=0] = 1\n").is_err());
        let aug = parse_src("part1:\n    m[k, default=0] += 1\n    m[x, y, default=0] += 2\n")
            .expect("m[k, default=0] += 1");
        assert!(matches!(
            &aug.sections[0].body[0].kind,
            StmtKind::AugAssign {
                target: Expr {
                    kind: ExprKind::IndexDefault { .. },
                    ..
                },
                op: BinOp::Add,
                ..
            }
        ));
        assert!(matches!(
            &aug.sections[0].body[1].kind,
            StmtKind::AugAssign {
                target: Expr {
                    kind: ExprKind::IndexDefault { .. },
                    ..
                },
                op: BinOp::Add,
                ..
            }
        ));
    }

    #[test]
    fn wildcard_patterns_and_assignments() {
        let program = parse_src(
            "part1:\n    for _ in 0..5:\n        pass\n    for _, x in pairs:\n        pass\n    for (_, x) in pairs:\n        pass\n    _ = f()\n    _, y = p\n    a, (_, b) = t\n",
        )
        .unwrap();
        let body = &program.sections[0].body;
        assert!(matches!(
            &body[0].kind,
            StmtKind::For {
                pattern: Pattern::Wild,
                ..
            }
        ));
        assert_eq!(
            match &body[1].kind {
                StmtKind::For { pattern, .. } => pattern,
                other => panic!("{other:?}"),
            },
            &Pattern::Tuple {
                parts: vec![Pattern::Wild, Pattern::Name("x".into())],
                paren: false,
            }
        );
        assert_eq!(
            match &body[2].kind {
                StmtKind::For { pattern, .. } => pattern,
                other => panic!("{other:?}"),
            },
            &Pattern::Tuple {
                parts: vec![Pattern::Wild, Pattern::Name("x".into())],
                paren: true,
            }
        );
        assert!(matches!(
            &body[3].kind,
            StmtKind::Assign { targets, .. } if targets.len() == 1 && matches!(&targets[0].kind, ExprKind::Name(n) if n == "_")
        ));
        assert!(matches!(
            &body[4].kind,
            StmtKind::Assign { targets, .. } if targets.len() == 2 && matches!(&targets[0].kind, ExprKind::Name(n) if n == "_")
        ));
        assert!(parse_src("part1:\n    _ += 1\n").is_err());
    }

    #[test]
    fn multi_clause_set_dict_and_call_comprehensions() {
        assert_eq!(
            shown("[(x, y) for x in 0..3 for y in 0..3 if x != y]"),
            "(comp (tuple x y) in (.. 0 3) ; in (.. 0 3) x Ne y)"
        );
        assert_eq!(
            shown("[x for x in xs if x > 0 if x < 10]"),
            "(comp x in xs (And x Gt 0 x Lt 10))"
        );
        assert_eq!(
            shown("{x * 2 for x in xs if x > 0}"),
            "(setcomp (* x 2) in xs x Gt 0)"
        );
        assert_eq!(
            shown("{k: v for k, v in pairs if v > 0}"),
            "(dictcomp k: v in pairs v Gt 0)"
        );
        assert_eq!(
            shown("{(x, y): x + y for x in 0..2 for y in 0..2}"),
            "(dictcomp (tuple x y): (+ x y) in (.. 0 2) ; in (.. 0 2) )"
        );
        assert_eq!(
            shown("sum(x * x for x in xs if x > 0)"),
            "(call sum (comp (* x x) in xs x Gt 0))"
        );
        assert_eq!(
            shown("any(x > 5 for row in grid for x in row)"),
            "(call any (comp x Gt 5 in grid ; in row ))"
        );
        assert_eq!(
            shown("xs.extend(y for y in ys)"),
            "(.extend xs (comp y in ys ))"
        );
        // в вызове включение без скобок может быть только единственным позиционным аргументом
        assert!(parse_src("part1:\n    f(x for x in xs, 1)\n").is_err());
        assert!(parse_src("part1:\n    f(1, x for x in xs)\n").is_err());
        assert!(parse_src("part1:\n    f(key=x for x in xs)\n").is_err());
    }

    #[test]
    fn match_statement_forms() {
        let program = parse_src(
            "part1:\n    match x:\n        case 0:\n            y = 1\n            y += 1\n        case 1: y = 2\n        case n if ok => y = n\n        case 2 =>\n            y = 3\n        3 if flag => y = 4\n        parse(\"up {int}\", d) => y -= d\n        parse(\"noop\") =>\n            pass\n        _ => y = 0\n    match a, b:\n        (1, 2) => pass\n    match x { 1 => print(1), _ => print(2) }\n",
        )
        .expect("разбор match-операторов");
        let body = &program.sections[0].body;
        assert_eq!(body.len(), 3);
        let StmtKind::Match { arms, .. } = &body[0].kind else {
            panic!("ожидался match, получено {:?}", body[0].kind);
        };
        assert_eq!(arms.len(), 8);
        assert_eq!(arms[0].body.len(), 2);
        assert_eq!(arms[1].body.len(), 1);
        assert!(arms[2].guard.is_some());
        assert_eq!(show_pat(&arms[2].pat), "n");
        assert_eq!(show_pat(&arms[5].pat), "parse(\"up {int}\", d)");
        assert_eq!(show_pat(&arms[6].pat), "parse(\"noop\")");

        // кортеж без скобок в заголовке match
        let StmtKind::Match { subject, .. } = &body[1].kind else {
            panic!("ожидался match");
        };
        assert_eq!(show(subject), "(tuple a b)");

        // выражение match как отдельный оператор
        assert!(matches!(
            &body[2].kind,
            StmtKind::Expr(Expr {
                kind: ExprKind::Match { .. },
                ..
            })
        ));

        // без `case` двоеточие не допускается
        assert!(parse_src("part1:\n    match x:\n        1: pass\n").is_err());
        // пустой match без ветвей
        assert!(parse_src("part1:\n    match x:\n    pass\n").is_err());
    }

    #[test]
    fn match_expressions_and_subjectless() {
        assert_eq!(
            shown("match x { 0 => \"zero\", 1 => \"one\", _ => \"many\" }"),
            "(match x (0 => \"zero\") (1 => \"one\") (_ => \"many\"))"
        );
        assert_eq!(
            shown("match x { 0 => 1; 1 => 2; }"),
            "(match x (0 => 1) (1 => 2))"
        );
        // гард из одного имени перед `=>` не превращается в лямбду
        assert_eq!(
            shown("match x { n if ok => n + 1, _ => 0 }"),
            "(match x (n if ok => (+ n 1)) (_ => 0))"
        );
        // бессубъектный match разворачивается в лямбду
        assert_eq!(
            shown("match { 0 => \"z\", _ => \"n\" }"),
            "(lambda __match_λ (match __match_λ (0 => \"z\") (_ => \"n\")))"
        );
        assert_eq!(
            shown("xs.map(match { 0 => 1, n => n * 2 })"),
            "(.map xs (lambda __match_λ (match __match_λ (0 => 1) (n => (* n 2)))))"
        );
        assert_eq!(
            shown("match { 0 => 1, _ => 2 }(x)"),
            "(call (lambda __match_λ (match __match_λ (0 => 1) (_ => 2))) x)"
        );
        assert!(parse_src("part1:\n    y = match x {}\n").is_err());
        assert!(parse_src("part1:\n    y = match {}\n").is_err());
    }

    #[test]
    fn match_indented_expressions_and_boundaries() {
        // Пользовательский пример: return match button: без {} и запятых
        let program = parse_src(concat!(
            "common:\n",
            "    fn press(display, button):\n",
            "        return match button:\n",
            "            parse(\"[{int}]\", val) => val if display == 0 else int(str(display) + str(val))\n",
            "            parse(\"[*{int}]\", val) => display * val\n",
            "            parse(\"[/{int}]\", val) => display / val\n",
            "            parse(\"[{int}->{int}]\", (a, b)) => int(str(display).replace(str(a), str(b)))\n",
            "            parse(\"[oct]\") => from_digits(digits(display, 8))\n",
            "            parse(\"[bksp]\") => display / 10\n",
            "    fn pair_score(a, b):\n",
            "        return match a, b:\n",
            "            (1, 2) => 10\n",
            "            case (x, y) if x == y: x * 2\n",
            "            case (x, y) =>\n",
            "                x + y\n",
            "    fn one_liner(x): return match x:\n",
            "        0 => 1\n",
            "        _ => 2\n",
            "part1:\n",
            "    x = match 1:\n",
            "        1 => 10\n",
            "        _ => 20\n",
            "    if x > 0:\n",
            "        print(x)\n",
            "    (p, q) = (1, 2)\n",
            "    x += match p:\n",
            "        1 => 5\n",
            "        _ => 0\n",
            "    assert match q:\n",
            "        2 => true\n",
            "        _ => false\n",
            "    f = match:\n",
            "        \"N\" => 1\n",
            "        _ => 2\n",
            "    g = \"N\" |> match:\n",
            "        \"N\" => 10\n",
            "        _ => 20\n",
            "    h = [\"N\", \"S\"]\n",
            "        |>> match:\n",
            "            \"N\" => 1\n",
            "            _ => 2\n",
            "    nested = match p:\n",
            "        1 => match q:\n",
            "            2 => 100\n",
            "            _ => 200\n",
            "        _ => match q:\n",
            "            2 => 300\n",
            "            _ => 400\n",
            "    nested_indented = match p:\n",
            "        1 =>\n",
            "            match q:\n",
            "                2 => 11\n",
            "                _ => 22\n",
            "        _ => 33\n",
            "    if p == 1: y = match q:\n",
            "        2 => 7\n",
            "        _ => 8\n",
            "    else:\n",
            "        y = 9\n",
            "    t1 = 0 if p == 0 else match q:\n",
            "        2 => 42\n",
            "        _ => 43\n",
            "    t2 = null ?? match q:\n",
            "        2 => 55\n",
            "        _ => 56\n",
            "    lam = v => match v:\n",
            "        0 => 1\n",
            "        n => n * 2\n",
            "    dict_subj = match {\"a\": 7}:\n",
            "        d => d[\"a\"]\n",
            "    set_subj = match {1, 2}:\n",
            "        s => len(s)\n",
            "    pair_res = 1, match q:\n",
            "        2 => 20\n",
            "        _ => 30\n",
            "    pair_braced = match p { 1 => 10, _ => 20 }, q\n",
            "    tuple_braced = match p, q { (1, 2) => 99, _ => 0 }\n",
        ))
        .expect("разбор отступных выражений match");

        let part1 = &program.sections[1].body;
        // Проверяем, что `if x > 0:` и `(p, q) = (1, 2)` не приклеились к предыдущему match
        assert!(matches!(part1[0].kind, StmtKind::Assign { .. }));
        assert!(matches!(part1[1].kind, StmtKind::If { .. }));
        assert!(matches!(part1[2].kind, StmtKind::Assign { .. }));

        // `parse_expr` тоже принимает отступной match
        assert_eq!(
            shown("match x:\n    0 => 1\n    _ => 2"),
            "(match x (0 => 1) (_ => 2))"
        );
        assert_eq!(
            shown("match:\n    0 => 1\n    _ => 2"),
            "(lambda __match_λ (match __match_λ (0 => 1) (_ => 2)))"
        );

        // Ошибки: отступной match внутри скобок подсказывает `{ ... }`
        let inside_parens = parse_src("part1:\n    ys = xs.map(match:\n        1 => 2\n    )\n")
            .expect_err("match: внутри скобок должен отклоняться");
        assert!(
            inside_parens.message.contains("{ ... }"),
            "получено: {}",
            inside_parens.message
        );
        // Без `case` двоеточие в ветви не допускается
        assert!(parse_src("part1:\n    x = match y:\n        1: 2\n").is_err());
        // Пустой отступной match
        assert!(parse_src("part1:\n    x = match y:\n    print(x)\n").is_err());
        // Два выражения / оператор в отступной ветви выражения match
        assert!(
            parse_src("part1:\n    x = match y:\n        1 =>\n            a = 1\n            a\n")
                .is_err()
        );
        assert!(
            parse_src("part1:\n    x = match y:\n        1 =>\n            1\n            2\n")
                .is_err()
        );
        // Отступной match в заголовке `if` без `:` условия
        assert!(
            parse_src("part1:\n    if match x:\n        1 => true\n        _ => false\n").is_err()
        );
    }

    #[test]
    fn match_patterns_rich_and_validation() {
        assert_eq!(
            shown(
                "match x { null => 0, true | false => 1, -5..=5 => 2, 10..20 => 3, -2.5 => 4, (a,) => a, (1 | 2, b) => b, [] => 5, [h, ..tail] => h, [h, ..] => h, [..rest] => 6, [..] => 7, parse(\"a={int}, b={word}\", (n, _)) => n, parse(\"ok\") => 8, parse => 9 }"
            ),
            "(match x (null => 0) (true|false => 1) (-5..=5 => 2) (10..20 => 3) (-2.5? => 4) ((a) => a) ((1|2, b) => b) ([] => 5) ([h, ..tail] => h) ([h, .._] => h) ([..rest] => 6) ([.._] => 7) (parse(\"a={int}, b={word}\", (n, _)) => n) (parse(\"ok\") => 8) (parse => 9))"
        );
        // крайнее значение i64::MIN в шаблоне и диапазоне
        assert_eq!(
            shown("match x { -9223372036854775808..=0 => 1, _ => 0 }"),
            "(match x (-9223372036854775808..=0 => 1) (_ => 0))"
        );
        // повторение `_` разрешено
        assert!(parse_src("part1:\n    y = match x { (_, _) => 1, [_, .._] => 2 }\n").is_ok());

        let err = |pat: &str| {
            parse_src(&format!("part1:\n    y = match x {{ {pat} => 1 }}\n"))
                .expect_err(&format!("ожидалась ошибка для шаблона {pat}"))
                .message
        };
        // связывание переменных внутри `|` запрещено
        assert!(err("a | b").contains("нельзя связывать переменные"));
        assert!(err("(a, 1) | (2, 3)").contains("нельзя связывать переменные"));
        assert!(err("[a, ..rest] | []").contains("нельзя связывать переменные"));
        assert!(
            err("parse(\"{int}\", a) | parse(\"{int}\", b)")
                .contains("нельзя связывать переменные")
        );

        // дублирование имён в шаблоне запрещено
        assert!(err("(x, x)").contains("повторяется"));
        assert!(err("[x, ..x]").contains("повторяется"));
        assert!(err("parse(\"{int} {int}\", (x, x))").contains("повторяется"));
        assert!(err("(x, parse(\"{int}\", x))").contains("повторяется"));

        // проверки `parse(...)`
        assert!(err("parse(\"noop\", _)").contains("без захватываемых полей"));
        assert!(err("parse(\"x={int}\")").contains("требует второй аргумент"));
        assert!(err("parse(\"{int} {int}\", a, b)").contains("объедините шаблон в кортеж"));
        assert!(err("parse(123, a)").contains("строковый литерал"));
        assert!(err("parse(\"{unknown}\", a)").contains("неизвестное поле"));
        assert!(err("parse(\"{rest}{int}\", (a, b))").contains("{rest}"));

        // проверки списков и диапазонов
        assert!(err("[a, ..rest, b]").contains("в конце списка"));
        assert!(err("[a, ..1]").contains("после «..»"));
        assert!(err("1.5..2.5").contains("только целые"));
        assert!(err("1..2.5").contains("только целые"));
    }

    #[test]
    fn inline_suites_and_postfix_if() {
        fn collect_ids(stmts: &[Stmt], out: &mut Vec<usize>) {
            for stmt in stmts {
                out.push(stmt.id);
                match &stmt.kind {
                    StmtKind::If { arms, otherwise } => {
                        for (_, body) in arms {
                            collect_ids(body, out);
                        }
                        if let Some(body) = otherwise {
                            collect_ids(body, out);
                        }
                    }
                    StmtKind::Match { arms, .. } => {
                        for arm in arms {
                            collect_ids(&arm.body, out);
                        }
                    }
                    StmtKind::While { body, .. }
                    | StmtKind::For { body, .. }
                    | StmtKind::FnDef { body, .. } => collect_ids(body, out),
                    _ => {}
                }
            }
        }

        let program = parse_src(concat!(
            "common:\n",
            "    fn sq(x): return x * x\n",
            "    fn clamp(x):\n",
            "        return 0 if x < 0\n",
            "        return 10 if x > 10\n",
            "        return x if x != 5 else 6\n",
            "    fn pair_opt(x):\n",
            "        return x, x + 1 if x > 0\n",
            "        return 0, 0 if x == 0 else -1\n",
            "part1:\n",
            "    total = 0\n",
            "    for x in 0..10:\n",
            "        if x == 1: continue\n",
            "        elif x == 2:\n",
            "            pass\n",
            "        else if x == 3: pass\n",
            "        else: total += x\n",
            "        continue if x == 4\n",
            "        break if x == 8\n",
            "        pass if x == 5\n",
            "        total += 1 if x > 5\n",
            "        total += 1 if x > 5 else 2\n",
            "        assert x >= 0 if x != 0\n",
            "        print(x) if x == 7\n",
            "    while total > 0: total -= 1\n",
            "    for x in 0..3: total += x if x > 0\n",
            "    best = 0\n",
            "    best = total if total > best\n",
            "    best = total if total > best else 1\n",
            "    a, b = 1, 2\n",
            "    a, b = 3, 4 if best > 0\n",
            "    a, b = 5, 6 if best > 0 else 7\n",
            "    return if best < 0\n",
        ))
        .expect("однострочники и постфиксный if должны разбираться");

        // У всех операторов, включая развёрнутые из постфиксного if, уникальные последовательные id
        let mut ids = Vec::new();
        for section in &program.sections {
            collect_ids(&section.body, &mut ids);
        }
        assert_eq!(ids, (0..ids.len()).collect::<Vec<_>>());

        // Проверим различение `return x if c` и `return x if c else y`
        let common = program.section(SectionKind::Common).unwrap();
        let StmtKind::FnDef { body, .. } = &common.body[1].kind else {
            panic!("ожидалась функция clamp");
        };
        assert!(matches!(
            &body[0].kind,
            StmtKind::If { arms, otherwise: None }
                if arms.len() == 1 && matches!(&arms[0].1[0].kind, StmtKind::Return(Some(_)))
        ));
        assert!(matches!(
            &body[2].kind,
            StmtKind::Return(Some(Expr {
                kind: ExprKind::IfExp { .. },
                ..
            }))
        ));

        // Проверим `return x, y if c` vs `return 0, 0 if c else -1`
        let StmtKind::FnDef { body, .. } = &common.body[2].kind else {
            panic!("ожидалась функция pair_opt");
        };
        assert!(matches!(
            &body[0].kind,
            StmtKind::If { arms, otherwise: None }
                if arms.len() == 1
                    && matches!(
                        &arms[0].1[0].kind,
                        StmtKind::Return(Some(Expr { kind: ExprKind::Tuple(parts), .. })) if parts.len() == 2
                    )
        ));
        assert!(matches!(
            &body[1].kind,
            StmtKind::Return(Some(Expr { kind: ExprKind::Tuple(parts), .. }))
                if parts.len() == 2 && matches!(parts[1].kind, ExprKind::IfExp { .. })
        ));

        // Невалидные формы должны отвергаться
        for bad in [
            "part1:\n    if true: continue;\n",
            "part1:\n    if true: if false: pass\n",
            "part1:\n    if true: pass\n        print(1)\n",
            "part1:\n    break if a if b\n",
            "part1:\n    continue if a:\n",
            "part1:\n    break if a else 1\n",
            "part1:\n    return if a else 1\n",
            "part1:\n    x = a if c1 else b if c2\n",
            "part1:\n    return a if c, b\n",
            "part1:\n    a if c = 1\n",
            "part1:\n    print(1 if ok)\n",
            "part1:\n    xs = [1 if ok]\n",
        ] {
            assert!(
                parse_src(bad).is_err(),
                "ожидалась ошибка разбора для:\n{bad}"
            );
        }
    }

    #[test]
    fn pipe_precedence_lambdas_and_it_validation() {
        assert_eq!(shown("1..=10 |> sum"), "(|> (..= 1 10) sum)");
        assert_eq!(shown("1..=len(s) -- ys"), "(-- (..= 1 (call len s)) ys)");
        assert_eq!(shown("1..=3 * 2 + 1"), "(+ (* (..= 1 3) 2) 1)");
        assert_eq!(shown("1..=3 ++ 7..=9"), "(++ (..= 1 3) (..= 7 9))");
        assert_eq!(shown("1..=(len(s) - 1)"), "(..= 1 (- (call len s) 1))");
        assert_eq!(shown("-5..=-1"), "(..= (- 5) (- 1))");
        assert_eq!(
            shown("xs |> (1..=len(s) -- it)[0]"),
            "(|> xs (index (-- (..= 1 (call len s)) it) 0))"
        );
        assert_eq!(shown("a ++ b |> unique"), "(|> (++ a b) unique)");
        assert_eq!(shown("a |> f == b |> g"), "(|> a f) Eq (|> b g)");
        assert_eq!(
            shown("route |?> len(it) - 1 ?? -1"),
            "(?? (|?> route (- (call len it) 1)) (- 1))"
        );
        assert_eq!(
            shown("x |?> f ?? -1 |> print"),
            "(|> (?? (|?> x f) (- 1)) print)"
        );
        assert_eq!(
            shown("x |?> f ?? y ?? 0 |> print"),
            "(|> (?? (|?> x f) (?? y 0)) print)"
        );
        assert_eq!(shown("x |> (f)"), "(|> x (f))");
        assert_eq!(
            shown("xs |>> a => a + 1 |> sum"),
            "(|> (|>> xs (lambda a (+ a 1))) sum)"
        );
        assert_eq!(shown("p |> (a, b) => a + b"), "(|> p (lambda a,b (+ a b)))");
        assert_eq!(
            shown("c |> match { \"(\" => 1, _ => 0 }"),
            "(|> c (lambda __match_λ (match __match_λ (\"(\" => 1) (_ => 0))))"
        );
        assert_eq!(
            shown("s => s |> nums |> sum"),
            "(lambda s (|> (|> s nums) sum))"
        );

        for bad in [
            "part1:\n    it = 1\n",
            "part1:\n    it += 1\n",
            "part1:\n    a, it = (1, 2)\n",
            "part1:\n    fn f(it):\n        return 1\n",
            "part1:\n    for it in [1, 2]:\n        pass\n",
        ] {
            assert!(
                parse_src(bad).is_err(),
                "ожидалась ошибка разбора для:\n{bad}"
            );
        }
    }

    #[test]
    fn axis_constant_keywords_parse_and_reject_bindings() {
        assert_eq!(shown("X"), "0");
        assert_eq!(shown("Y"), "1");
        assert_eq!(shown("Z"), "2");
        assert_eq!(
            shown("p[X] + p[Y] + p[Z]"),
            "(+ (+ (index p 0) (index p 1)) (index p 2))"
        );
        assert_eq!(shown("X..=Z"), "(..= 0 2)");
        assert_eq!(
            shown("match a { X => 10, Y..=Z => 20, -Y => 30, _ => 0 }"),
            "(match a (0 => 10) (1..=2 => 20) (-1 => 30) (_ => 0))"
        );

        for bad in [
            "part1:\n    X = 1\n",
            "part1:\n    Y += 1\n",
            "part1:\n    a, Z = (1, 2)\n",
            "const:\n    X = 5\npart1:\n    print(X)\n",
            "part1:\n    fn X():\n        return 1\n",
            "part1:\n    fn f(Y):\n        return 1\n",
            "part1:\n    for Z in 0..3:\n        pass\n",
            "part1:\n    if X = [1].find(v => v > 0):\n        pass\n",
            "part1:\n    f = X => X + 1\n",
        ] {
            assert!(
                parse_src(bad).is_err(),
                "ожидалась ошибка разбора для:\n{bad}"
            );
        }
    }
}

#[cfg(test)]
mod review_limits {
    use crate::{compile, lexer, parser};

    #[test]
    fn excessive_depth_has_a_source_line() {
        for expr in [
            vec!["1"; 129].join(" + "),
            format!("{}1{}", "(".repeat(40), ")".repeat(40)),
            format!("{}true", "not ".repeat(40)),
        ] {
            let error = compile("probe", &format!("part1:\n    print({expr})\n")).unwrap_err();
            assert_eq!(error[0].line, 2);
            assert!(error[0].message.contains("глубок"));
        }
    }

    #[test]
    fn duplicate_arguments_and_parameters_are_rejected() {
        for code in [
            "fn f(x, x):\n        pass",
            "print(sorted([1], key=x => x, key=x => x))",
        ] {
            let tokens = lexer::lex(&format!("part1:\n    {code}\n")).unwrap();
            let error = parser::parse(&tokens).unwrap_err();
            assert!(error.message.contains("дважды"));
        }
    }

    #[test]
    fn flat_construct_caps_and_pattern_columns() {
        // Б5: 256 ветвей elif допустимы, 257 — ошибка разбора.
        let make_elif = |n: usize| {
            let mut s = String::from("part1:\n    if x == 0:\n        pass\n");
            for i in 1..=n {
                s.push_str(&format!("    elif x == {i}:\n        pass\n"));
            }
            s
        };
        assert!(parser::parse(&lexer::lex(&make_elif(256)).unwrap()).is_ok());
        let err = parser::parse(&lexer::lex(&make_elif(257)).unwrap()).unwrap_err();
        assert!(err.message.contains("elif"), "ошибка: {}", err.message);

        // Б5: 32 сравнения в цепочке допустимы, 33 — ошибка.
        let ok_cmp = format!(
            "part1:\n    print({})\n",
            (0..=32)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" < ")
        );
        let bad_cmp = format!(
            "part1:\n    print({})\n",
            (0..=33)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" < ")
        );
        assert!(parser::parse(&lexer::lex(&ok_cmp).unwrap()).is_ok());
        let err = parser::parse(&lexer::lex(&bad_cmp).unwrap()).unwrap_err();
        assert!(err.message.contains("цепочк"), "ошибка: {}", err.message);

        // Б5: 32 клаузы/фильтра включения допустимы, 33 — ошибка.
        let make_comp = |n: usize| {
            let clauses = (0..n)
                .map(|i| format!("for x{i} in [1]"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("part1:\n    xs = [1 {clauses}]\n")
        };
        assert!(parser::parse(&lexer::lex(&make_comp(32)).unwrap()).is_ok());
        let err = parser::parse(&lexer::lex(&make_comp(33)).unwrap()).unwrap_err();
        assert!(err.message.contains("включен"), "ошибка: {}", err.message);

        // Б5: 512 операндов or/and/MatchPat::Or допустимы, 513 — ошибка.
        let ok_or = format!("part1:\n    print({})\n", vec!["true"; 512].join(" or "));
        let bad_or = format!("part1:\n    print({})\n", vec!["true"; 513].join(" or "));
        assert!(parser::parse(&lexer::lex(&ok_or).unwrap()).is_ok());
        assert!(parser::parse(&lexer::lex(&bad_or).unwrap()).is_err());

        let ok_and = format!("part1:\n    print({})\n", vec!["true"; 512].join(" and "));
        let bad_and = format!("part1:\n    print({})\n", vec!["true"; 513].join(" and "));
        assert!(parser::parse(&lexer::lex(&ok_and).unwrap()).is_ok());
        assert!(parser::parse(&lexer::lex(&bad_and).unwrap()).is_err());

        let ok_pat_or = format!(
            "part1:\n    match 1:\n        {} => pass\n",
            (0..512)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" | ")
        );
        let bad_pat_or = format!(
            "part1:\n    match 1:\n        {} => pass\n",
            (0..513)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" | ")
        );
        assert!(parser::parse(&lexer::lex(&ok_pat_or).unwrap()).is_ok());
        assert!(parser::parse(&lexer::lex(&bad_pat_or).unwrap()).is_err());

        // NEW-C9: колонка сохраняется в check_unique_pattern_names и match_pat_or.
        let dup_pat = "part1:\n    if x, x = opt:\n        pass\n";
        let err = parser::parse(&lexer::lex(dup_pat).unwrap()).unwrap_err();
        assert_eq!(err.line, 2);
        assert!(err.col.is_some(), "ожидалась колонка: {err:?}");

        let or_bind = "part1:\n    match v:\n        1 | x => pass\n";
        let err = parser::parse(&lexer::lex(or_bind).unwrap()).unwrap_err();
        assert_eq!(err.line, 3);
        assert!(err.col.is_some(), "ожидалась колонка: {err:?}");
    }
}
