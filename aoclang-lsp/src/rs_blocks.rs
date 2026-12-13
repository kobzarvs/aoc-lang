use aoclang_core::{CompileProfile, EntryMode};

use crate::protocol::{char_col_to_utf16, line_slice_trimmed, utf16_to_char_col};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroKind {
    Aoc,
    Program,
    Module,
    Tests,
}

impl MacroKind {
    pub fn from_ident(name: &str) -> Option<Self> {
        match name {
            "aoc" => Some(Self::Aoc),
            "program" => Some(Self::Program),
            "module" => Some(Self::Module),
            "tests" => Some(Self::Tests),
            _ => None,
        }
    }

    pub fn profile(self) -> CompileProfile {
        match self {
            Self::Aoc => CompileProfile::Aoc,
            Self::Program | Self::Module | Self::Tests => CompileProfile::Core,
        }
    }

    pub fn entry_mode(self) -> EntryMode {
        match self {
            Self::Aoc => EntryMode::AocBinary,
            Self::Program => EntryMode::ProgramBlock,
            Self::Module => EntryMode::Lib,
            Self::Tests => EntryMode::Tests,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExtractedBlock {
    pub kind: MacroKind,
    pub name: String,
    pub body: String,
    /// 1-based line in the `.rs` file where body line 1 begins.
    pub body_start_line: u32,
    /// 0-based char offset on `body_start_line` where body line 1 col 1 begins.
    pub first_line_col_offset: u32,
    /// 1-based inclusive outer range of the inner body in the `.rs` file.
    pub body_end_line: u32,
    pub body_end_col: u32,
}

#[derive(Clone, Copy)]
struct Pos {
    byte: usize,
    line: u32,
    col0: u32,
}

struct Scanner<'a> {
    src: &'a str,
    bytes: &'a [u8],
    byte: usize,
    line: u32,
    col0: u32,
}

impl<'a> Scanner<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            byte: 0,
            line: 1,
            col0: 0,
        }
    }

    fn pos(&self) -> Pos {
        Pos {
            byte: self.byte,
            line: self.line,
            col0: self.col0,
        }
    }

    fn is_eof(&self) -> bool {
        self.byte >= self.bytes.len()
    }

    fn peek_char(&self) -> Option<char> {
        self.src[self.byte..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.byte += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col0 = 0;
        } else {
            self.col0 += 1;
        }
        Some(ch)
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.src[self.byte..].starts_with(pat)
    }

    fn skip_ws_and_rust_comments(&mut self) {
        while !self.is_eof() {
            if let Some(ch) = self.peek_char()
                && ch.is_whitespace()
            {
                self.advance();
                continue;
            }
            if self.starts_with("//") {
                while let Some(ch) = self.advance() {
                    if ch == '\n' {
                        break;
                    }
                }
                continue;
            }
            if self.starts_with("/*") {
                self.advance();
                self.advance();
                let mut depth = 1usize;
                while depth > 0 && !self.is_eof() {
                    if self.starts_with("/*") {
                        self.advance();
                        self.advance();
                        depth += 1;
                    } else if self.starts_with("*/") {
                        self.advance();
                        self.advance();
                        depth -= 1;
                    } else {
                        self.advance();
                    }
                }
                continue;
            }
            break;
        }
    }

    fn skip_rust_string_or_raw(&mut self) -> bool {
        if self.starts_with("b\"") || self.starts_with("c\"") {
            self.advance();
            self.skip_quoted_double();
            return true;
        }
        if self.starts_with("\"") {
            self.skip_quoted_double();
            return true;
        }
        if (self.starts_with("r\"") || self.starts_with("r#"))
            && let Some((_, _)) = self.try_read_raw_string()
        {
            return true;
        }
        if self.starts_with("br\"")
            || self.starts_with("br#")
            || self.starts_with("cr\"")
            || self.starts_with("cr#")
        {
            let saved = self.pos();
            self.advance();
            if self.try_read_raw_string().is_some() {
                return true;
            }
            self.restore(saved);
        }
        false
    }

    fn restore(&mut self, p: Pos) {
        self.byte = p.byte;
        self.line = p.line;
        self.col0 = p.col0;
    }

    fn skip_quoted_double(&mut self) {
        self.advance(); // '"'
        while let Some(ch) = self.advance() {
            if ch == '\\' {
                self.advance();
            } else if ch == '"' {
                break;
            }
        }
    }

    fn try_read_raw_string(&mut self) -> Option<(String, usize)> {
        let saved = self.pos();
        if self.advance() != Some('r') {
            self.restore(saved);
            return None;
        }
        let mut hashes = 0usize;
        while self.peek_char() == Some('#') {
            self.advance();
            hashes += 1;
        }
        if self.advance() != Some('"') {
            self.restore(saved);
            return None;
        }
        let content_start = self.byte;
        loop {
            if self.is_eof() {
                self.restore(saved);
                return None;
            }
            let ch = self.advance()?;
            if ch == '"' {
                let end_quote_pos = self.byte - 1;
                let mut matched = 0usize;
                let after_quote = self.pos();
                while matched < hashes && self.peek_char() == Some('#') {
                    self.advance();
                    matched += 1;
                }
                if matched == hashes {
                    let body = self.src[content_start..end_quote_pos].to_string();
                    return Some((body, hashes + 2));
                }
                self.restore(after_quote);
            }
        }
    }

    fn skip_rust_char_or_lifetime(&mut self) {
        // Distinguish `'a` lifetime from `'a'` / `'\n'` / `'\x41'` / `'\u{1F600}'` char literal.
        self.advance(); // '\''
        let saved = self.pos();
        if self.peek_char() == Some('\\') {
            self.advance(); // '\\'
            match self.advance() {
                Some('x') => {
                    let ok = self.peek_char().is_some_and(|c| c.is_ascii_hexdigit()) && {
                        self.advance();
                        self.peek_char().is_some_and(|c| c.is_ascii_hexdigit())
                    };
                    if ok {
                        self.advance();
                    } else {
                        self.restore(saved);
                        return;
                    }
                }
                Some('u') => {
                    if self.advance() != Some('{') {
                        self.restore(saved);
                        return;
                    }
                    let mut hex_count = 0usize;
                    let mut closed = false;
                    while let Some(ch) = self.advance() {
                        if ch == '}' {
                            closed = true;
                            break;
                        }
                        if ch == '_' {
                            if hex_count == 0 {
                                self.restore(saved);
                                return;
                            }
                            continue;
                        }
                        if !ch.is_ascii_hexdigit() || hex_count >= 6 {
                            self.restore(saved);
                            return;
                        }
                        hex_count += 1;
                    }
                    if !closed || hex_count == 0 {
                        self.restore(saved);
                        return;
                    }
                }
                Some(_) => {}
                None => {
                    self.restore(saved);
                    return;
                }
            }
            if self.peek_char() == Some('\'') {
                self.advance();
            } else {
                self.restore(saved);
            }
            return;
        }
        if self.advance().is_some() && self.peek_char() == Some('\'') {
            self.advance();
        } else {
            self.restore(saved);
        }
    }

    fn try_read_quoted_string(&mut self) -> Option<(String, bool)> {
        let saved = self.pos();
        if self.advance() != Some('"') {
            self.restore(saved);
            return None;
        }
        let mut out = String::new();
        let mut leading_physical_nl = false;
        let mut only_ws_so_far = true;
        while let Some(c) = self.advance() {
            if c == '"' {
                return Some((out, leading_physical_nl));
            }
            if c != '\\' {
                if only_ws_so_far {
                    if c == '\n' {
                        leading_physical_nl = true;
                        only_ws_so_far = false;
                    } else if !matches!(c, ' ' | '\t' | '\r') {
                        only_ws_so_far = false;
                    }
                }
                out.push(c);
                continue;
            }
            only_ws_so_far = false;
            let Some(esc) = self.advance() else {
                self.restore(saved);
                return None;
            };
            match esc {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '0' => out.push('\0'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                'x' => {
                    let h1 = self.advance()?;
                    let h2 = self.advance()?;
                    if !h1.is_ascii_hexdigit() || !h2.is_ascii_hexdigit() {
                        self.restore(saved);
                        return None;
                    }
                    let val = u8::from_str_radix(&format!("{h1}{h2}"), 16).ok()?;
                    if val > 0x7f {
                        self.restore(saved);
                        return None;
                    }
                    out.push(val as char);
                }
                'u' => {
                    if self.advance() != Some('{') {
                        self.restore(saved);
                        return None;
                    }
                    let mut hex = String::new();
                    let mut closed = false;
                    while let Some(ch) = self.advance() {
                        if ch == '}' {
                            closed = true;
                            break;
                        }
                        if ch == '_' {
                            if hex.is_empty() {
                                self.restore(saved);
                                return None;
                            }
                            continue;
                        }
                        if !ch.is_ascii_hexdigit() || hex.len() >= 6 {
                            self.restore(saved);
                            return None;
                        }
                        hex.push(ch);
                    }
                    if !closed || hex.is_empty() {
                        self.restore(saved);
                        return None;
                    }
                    let Ok(code) = u32::from_str_radix(&hex, 16) else {
                        self.restore(saved);
                        return None;
                    };
                    let Some(uch) = char::from_u32(code) else {
                        self.restore(saved);
                        return None;
                    };
                    out.push(uch);
                }
                '\n' | '\r' => {
                    if esc == '\r' && self.advance() != Some('\n') {
                        self.restore(saved);
                        return None;
                    }
                    while matches!(self.peek_char(), Some(' ' | '\t' | '\n' | '\r')) {
                        self.advance();
                    }
                }
                _ => {
                    self.restore(saved);
                    return None;
                }
            }
        }
        self.restore(saved);
        None
    }

    fn read_ident(&mut self) -> Option<String> {
        let first = self.peek_char()?;
        if !(first.is_ascii_alphabetic() || first == '_') {
            return None;
        }
        let start = self.byte;
        while let Some(ch) = self.peek_char() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.advance();
            } else {
                break;
            }
        }
        Some(self.src[start..self.byte].to_string())
    }
}

pub fn extract_rs_blocks(rs_source: &str) -> Vec<ExtractedBlock> {
    let mut out = Vec::new();
    let mut sc = Scanner::new(rs_source);

    while !sc.is_eof() {
        sc.skip_ws_and_rust_comments();
        if sc.is_eof() {
            break;
        }
        if sc.skip_rust_string_or_raw() {
            continue;
        }
        if sc.peek_char() == Some('\'') {
            sc.skip_rust_char_or_lifetime();
            continue;
        }
        if let Some(ident) = sc.read_ident() {
            if let Some(kind) = MacroKind::from_ident(&ident) {
                let after_ident = sc.pos();
                sc.skip_ws_and_rust_comments();
                if sc.peek_char() == Some('!') {
                    sc.advance();
                    sc.skip_ws_and_rust_comments();
                    if let Some(open_delim) = sc.peek_char()
                        && matches!(open_delim, '{' | '(' | '[')
                    {
                        let close_delim = match open_delim {
                            '{' => '}',
                            '(' => ')',
                            '[' => ']',
                            _ => unreachable!(),
                        };
                        sc.advance(); // consume outer open
                        if let Some(block) = parse_macro_inner(&mut sc, kind, close_delim) {
                            out.push(block);
                            continue;
                        }
                    }
                }
                sc.restore(after_ident);
            }
            continue;
        }
        sc.advance();
    }

    out
}

fn parse_macro_inner(
    sc: &mut Scanner<'_>,
    kind: MacroKind,
    outer_close: char,
) -> Option<ExtractedBlock> {
    sc.skip_ws_and_rust_comments();
    let name = sc.read_ident()?;
    sc.skip_ws_and_rust_comments();

    match sc.peek_char() {
        Some('{') => {
            let open_pos = sc.pos();
            sc.advance(); // '{'
            let mut depth = 1usize;
            while depth > 0 && !sc.is_eof() {
                if sc.starts_with("//") {
                    while let Some(ch) = sc.advance() {
                        if ch == '\n' {
                            break;
                        }
                    }
                    continue;
                }
                match sc.peek_char() {
                    Some('"') => {
                        sc.advance();
                        while let Some(c) = sc.advance() {
                            if c == '\\' {
                                sc.advance();
                            } else if c == '"' || c == '\n' {
                                break;
                            }
                        }
                    }
                    Some('\'') => {
                        sc.advance();
                        while let Some(c) = sc.advance() {
                            if c == '\\' {
                                sc.advance();
                            } else if c == '\'' || c == '\n' {
                                break;
                            }
                        }
                    }
                    Some('{') => {
                        sc.advance();
                        depth += 1;
                    }
                    Some('}') => {
                        sc.advance();
                        depth -= 1;
                    }
                    _ => {
                        sc.advance();
                    }
                }
            }
            if depth != 0 {
                return None;
            }
            let close_pos = sc.pos();
            let full_brace = &sc.src[open_pos.byte..close_pos.byte];
            let inner = full_brace.strip_prefix('{')?.strip_suffix('}')?;
            let trimmed = inner.trim_start_matches([' ', '\t']);
            let stripped_ws = inner[..inner.len() - trimmed.len()].chars().count() as u32;

            let (body, body_start_line, first_line_col_offset) =
                if let Some(rest) = trimmed.strip_prefix("\r\n") {
                    (rest.to_string(), open_pos.line + 1, 0)
                } else if let Some(rest) = trimmed.strip_prefix('\n') {
                    (rest.to_string(), open_pos.line + 1, 0)
                } else {
                    (
                        trimmed.trim_end().to_string(),
                        open_pos.line,
                        open_pos.col0 + 1 + stripped_ws,
                    )
                };

            // Advance past outer closing delimiter if present
            sc.skip_ws_and_rust_comments();
            if sc.peek_char() == Some(outer_close) {
                sc.advance();
            }

            Some(ExtractedBlock {
                kind,
                name,
                body,
                body_start_line,
                first_line_col_offset,
                body_end_line: close_pos.line,
                body_end_col: close_pos.col0,
            })
        }
        Some('r') => {
            let lit_start = sc.pos();
            let (raw_text, prefix_chars) = sc.try_read_raw_string()?;
            let lit_end = sc.pos();
            let after_spaces = raw_text.trim_start_matches([' ', '\t']);
            let (body, line_delta, first_col_offset) =
                if let Some(rest) = after_spaces.strip_prefix("\r\n") {
                    (rest.to_string(), 1u32, 0u32)
                } else if let Some(rest) = after_spaces.strip_prefix('\n') {
                    (rest.to_string(), 1u32, 0u32)
                } else {
                    (raw_text.clone(), 0u32, lit_start.col0 + prefix_chars as u32)
                };
            sc.skip_ws_and_rust_comments();
            if sc.peek_char() == Some(outer_close) {
                sc.advance();
            }
            Some(ExtractedBlock {
                kind,
                name,
                body,
                body_start_line: lit_start.line + line_delta,
                first_line_col_offset: first_col_offset,
                body_end_line: lit_end.line,
                body_end_col: lit_end.col0,
            })
        }
        Some('"') => {
            let lit_start = sc.pos();
            let (raw_text, leading_physical_nl) = sc.try_read_quoted_string()?;
            let lit_end = sc.pos();
            let after_spaces = raw_text.trim_start_matches([' ', '\t']);
            let (body, line_delta, first_col_offset) =
                if let Some(rest) = after_spaces.strip_prefix("\r\n") {
                    (
                        rest.to_string(),
                        u32::from(leading_physical_nl),
                        if leading_physical_nl {
                            0
                        } else {
                            lit_start.col0 + 1
                        },
                    )
                } else if let Some(rest) = after_spaces.strip_prefix('\n') {
                    (
                        rest.to_string(),
                        u32::from(leading_physical_nl),
                        if leading_physical_nl {
                            0
                        } else {
                            lit_start.col0 + 1
                        },
                    )
                } else {
                    (raw_text, 0u32, lit_start.col0 + 1)
                };
            sc.skip_ws_and_rust_comments();
            if sc.peek_char() == Some(outer_close) {
                sc.advance();
            }
            Some(ExtractedBlock {
                kind,
                name,
                body,
                body_start_line: lit_start.line + line_delta,
                first_line_col_offset: first_col_offset,
                body_end_line: lit_end.line,
                body_end_col: lit_end.col0,
            })
        }
        _ => None,
    }
}

pub fn unit_pos_to_rs(
    block: &ExtractedBlock,
    rs_source: &str,
    unit_line_1based: u32,
    unit_col_1based: u32,
) -> (u32, u32) {
    let rs_line_1based = block
        .body_start_line
        .saturating_add(unit_line_1based.saturating_sub(1));
    let rs_col_1based = if unit_line_1based <= 1 {
        block
            .first_line_col_offset
            .saturating_add(unit_col_1based.max(1))
    } else {
        unit_col_1based.max(1)
    };
    let line_text = line_slice_trimmed(rs_source, rs_line_1based);
    let utf16_col = char_col_to_utf16(line_text, rs_col_1based);
    (rs_line_1based.saturating_sub(1), utf16_col)
}

pub fn rs_pos_to_unit(
    block: &ExtractedBlock,
    rs_source: &str,
    lsp_line_0based: u32,
    lsp_char_utf16: u32,
) -> Option<(u32, u32)> {
    let rs_line = lsp_line_0based.checked_add(1)?;
    let line_text = line_slice_trimmed(rs_source, rs_line);
    let rs_col = utf16_to_char_col(line_text, lsp_char_utf16);

    if rs_line < block.body_start_line || rs_line > block.body_end_line {
        return None;
    }
    if rs_line == block.body_start_line && rs_col <= block.first_line_col_offset {
        return None;
    }
    if rs_line == block.body_end_line && rs_col > block.body_end_col.saturating_add(1) {
        return None;
    }

    let unit_line = (rs_line - block.body_start_line).checked_add(1)?;
    let unit_col = if unit_line == 1 {
        rs_col - block.first_line_col_offset
    } else {
        rs_col
    };
    Some((unit_line, unit_col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_unicode_char_escapes_do_not_desync_scanner() {
        let src = r#"
fn helper<'a>() {
    let _pair = ('\x41', '"');
    let _uni = ('\u{1F600}', '"');
    let _byte = b'\x22';
}
aoc! { day01 {
part1:
    x = 1
    print(x)
} }
"#;
        let blocks = extract_rs_blocks(src);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].name, "day01");
        assert!(blocks[0].body.contains("print(x)"));
    }

    #[test]
    fn ordinary_string_literal_macro_body_is_extracted() {
        let src = r#"aoc! { day01 "part1:\n    x = 1\n    print(x)" }"#;
        let blocks = extract_rs_blocks(src);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].name, "day01");
        assert_eq!(blocks[0].body, "part1:\n    x = 1\n    print(x)");
        assert_eq!(blocks[0].body_start_line, 1);
        assert_eq!(blocks[0].first_line_col_offset, 14);
    }

    #[test]
    fn rs_pos_to_unit_handles_u32_max_without_overflow() {
        let src = r#"aoc! { day01 {
part1:
    x = 1
} }"#;
        let blocks = extract_rs_blocks(src);
        assert_eq!(blocks.len(), 1);
        assert_eq!(rs_pos_to_unit(&blocks[0], src, u32::MAX, 0), None);
    }
}
