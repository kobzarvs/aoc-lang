//! Спан-индексированная таблица обратного отображения сгенерированного Rust -> `.aoc` (`.aocmap`).
//!
//! Хранит:
//! 1. `spans`: `(rs_file, rs_start..rs_end) -> (aoc_file, aoc_line, aoc_col, node_kind)`
//! 2. `symbols`: `(rs_file, rs_start..rs_end) -> SymbolOrigin` (`UserBinding` | `CompilerTemp` | `HiddenCtx`).

use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolOrigin {
    UserBinding {
        aoc_name: String,
        decl_line: u32,
        scope_id: String,
    },
    CompilerTemp {
        role: String,
    },
    HiddenCtx,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanMapEntry {
    pub rs_file: String,
    pub rs_start: usize,
    pub rs_end: usize,
    pub rs_line: u32,
    pub aoc_file: String,
    pub aoc_line: u32,
    pub aoc_col: u32,
    pub node_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolMapEntry {
    pub rs_file: String,
    pub rs_start: usize,
    pub rs_end: usize,
    pub rs_name: String,
    pub origin: SymbolOrigin,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AocMap {
    pub schema_version: u32,
    pub spans: Vec<SpanMapEntry>,
    pub symbols: Vec<SymbolMapEntry>,
}

impl AocMap {
    pub fn new() -> Self {
        Self {
            schema_version: 1,
            spans: Vec::new(),
            symbols: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_span(
        &mut self,
        rs_file: impl Into<String>,
        rs_start: usize,
        rs_end: usize,
        rs_line: u32,
        aoc_file: impl Into<String>,
        aoc_line: u32,
        aoc_col: u32,
        node_kind: impl Into<String>,
    ) {
        self.spans.push(SpanMapEntry {
            rs_file: rs_file.into(),
            rs_start,
            rs_end,
            rs_line,
            aoc_file: aoc_file.into(),
            aoc_line,
            aoc_col,
            node_kind: node_kind.into(),
        });
    }

    pub fn push_symbol(
        &mut self,
        rs_file: impl Into<String>,
        rs_start: usize,
        rs_end: usize,
        rs_name: impl Into<String>,
        origin: SymbolOrigin,
    ) {
        self.symbols.push(SymbolMapEntry {
            rs_file: rs_file.into(),
            rs_start,
            rs_end,
            rs_name: rs_name.into(),
            origin,
        });
    }

    /// Ищет наиболее точный (наименьший охватывающий) спан `.aoc` по байтовым смещениям в `rs_file`.
    pub fn lookup_span(
        &self,
        rs_file: &str,
        byte_start: usize,
        byte_end: usize,
    ) -> Option<&SpanMapEntry> {
        self.spans
            .iter()
            .filter(|s| {
                file_matches(&s.rs_file, rs_file)
                    && s.rs_start <= byte_start
                    && byte_end <= s.rs_end
            })
            .min_by_key(|s| s.rs_end.saturating_sub(s.rs_start))
    }

    /// Ищет спан `.aoc` по номеру строки Rust, если точные байтовые смещения не попали.
    pub fn lookup_span_by_rs_line(&self, rs_file: &str, rs_line: u32) -> Option<&SpanMapEntry> {
        self.spans
            .iter()
            .filter(|s| file_matches(&s.rs_file, rs_file) && s.rs_line == rs_line)
            .min_by_key(|s| s.rs_end.saturating_sub(s.rs_start))
    }

    /// Ищет происхождение символа строго по точному `DiagnosticSpan`.
    pub fn lookup_symbol(
        &self,
        rs_file: &str,
        byte_start: usize,
        byte_end: usize,
    ) -> Option<&SymbolMapEntry> {
        self.symbols
            .iter()
            .filter(|s| {
                file_matches(&s.rs_file, rs_file)
                    && ((s.rs_start <= byte_start && byte_end <= s.rs_end)
                        || (byte_start <= s.rs_start && s.rs_end <= byte_end))
            })
            .min_by_key(|s| {
                let exact = usize::from(s.rs_start != byte_start || s.rs_end != byte_end);
                (exact, s.rs_end.saturating_sub(s.rs_start))
            })
    }

    pub fn to_json(&self) -> String {
        let mut out = String::from("{\n");
        let _ = writeln!(out, "  \"schema_version\": {},", self.schema_version);
        out.push_str("  \"spans\": [\n");
        for (i, sp) in self.spans.iter().enumerate() {
            let comma = if i + 1 < self.spans.len() { "," } else { "" };
            let _ = writeln!(
                out,
                "    {{\"rs_file\": {}, \"rs_start\": {}, \"rs_end\": {}, \"rs_line\": {}, \"aoc_file\": {}, \"aoc_line\": {}, \"aoc_col\": {}, \"node_kind\": {}}}{}",
                json_str(&sp.rs_file),
                sp.rs_start,
                sp.rs_end,
                sp.rs_line,
                json_str(&sp.aoc_file),
                sp.aoc_line,
                sp.aoc_col,
                json_str(&sp.node_kind),
                comma
            );
        }
        out.push_str("  ],\n  \"symbols\": [\n");
        for (i, sym) in self.symbols.iter().enumerate() {
            let comma = if i + 1 < self.symbols.len() { "," } else { "" };
            let origin_json = match &sym.origin {
                SymbolOrigin::UserBinding {
                    aoc_name,
                    decl_line,
                    scope_id,
                } => format!(
                    "{{\"kind\": \"UserBinding\", \"aoc_name\": {}, \"decl_line\": {}, \"scope_id\": {}}}",
                    json_str(aoc_name),
                    decl_line,
                    json_str(scope_id)
                ),
                SymbolOrigin::CompilerTemp { role } => format!(
                    "{{\"kind\": \"CompilerTemp\", \"role\": {}}}",
                    json_str(role)
                ),
                SymbolOrigin::HiddenCtx => "{\"kind\": \"HiddenCtx\"}".to_string(),
            };
            let _ = writeln!(
                out,
                "    {{\"rs_file\": {}, \"rs_start\": {}, \"rs_end\": {}, \"rs_name\": {}, \"origin\": {}}}{}",
                json_str(&sym.rs_file),
                sym.rs_start,
                sym.rs_end,
                json_str(&sym.rs_name),
                origin_json,
                comma
            );
        }
        out.push_str("  ]\n}\n");
        out
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut p = JsonParser::new(text);
        let root = p.parse_value()?;
        p.ws();
        if p.pos != p.bytes.len() {
            return Err("лишние символы после JSON".to_string());
        }
        let JsonVal::Obj(obj) = root else {
            return Err("ожидался JSON-объект .aocmap".to_string());
        };
        let mut map = AocMap::new();
        if let Some(JsonVal::Num(v)) = get_field(&obj, "schema_version") {
            map.schema_version = *v as u32;
        }
        if let Some(JsonVal::Arr(arr)) = get_field(&obj, "spans") {
            for item in arr {
                let JsonVal::Obj(o) = item else { continue };
                map.spans.push(SpanMapEntry {
                    rs_file: get_str(o, "rs_file").unwrap_or_default(),
                    rs_start: get_usize(o, "rs_start").unwrap_or(0),
                    rs_end: get_usize(o, "rs_end").unwrap_or(0),
                    rs_line: get_usize(o, "rs_line").unwrap_or(0) as u32,
                    aoc_file: get_str(o, "aoc_file").unwrap_or_default(),
                    aoc_line: get_usize(o, "aoc_line").unwrap_or(0) as u32,
                    aoc_col: get_usize(o, "aoc_col").unwrap_or(0) as u32,
                    node_kind: get_str(o, "node_kind").unwrap_or_default(),
                });
            }
        }
        if let Some(JsonVal::Arr(arr)) = get_field(&obj, "symbols") {
            for item in arr {
                let JsonVal::Obj(o) = item else { continue };
                let Some(JsonVal::Obj(orig)) = get_field(o, "origin") else {
                    continue;
                };
                let origin = match get_str(orig, "kind").as_deref() {
                    Some("UserBinding") => SymbolOrigin::UserBinding {
                        aoc_name: get_str(orig, "aoc_name").unwrap_or_default(),
                        decl_line: get_usize(orig, "decl_line").unwrap_or(0) as u32,
                        scope_id: get_str(orig, "scope_id").unwrap_or_default(),
                    },
                    Some("CompilerTemp") => SymbolOrigin::CompilerTemp {
                        role: get_str(orig, "role").unwrap_or_default(),
                    },
                    _ => SymbolOrigin::HiddenCtx,
                };
                map.symbols.push(SymbolMapEntry {
                    rs_file: get_str(o, "rs_file").unwrap_or_default(),
                    rs_start: get_usize(o, "rs_start").unwrap_or(0),
                    rs_end: get_usize(o, "rs_end").unwrap_or(0),
                    rs_name: get_str(o, "rs_name").unwrap_or_default(),
                    origin,
                });
            }
        }
        Ok(map)
    }
}

fn file_matches(entry_file: &str, diag_file: &str) -> bool {
    if entry_file == diag_file {
        return true;
    }
    let norm = |s: &str| s.replace('\\', "/");
    let a = norm(entry_file);
    let b = norm(diag_file);
    a == b || b.ends_with(&format!("/{a}")) || a.ends_with(&format!("/{b}"))
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

enum JsonVal {
    Obj(Vec<(String, JsonVal)>),
    Arr(Vec<JsonVal>),
    Str(String),
    Num(usize),
    Other,
}

fn get_field<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn get_str(obj: &[(String, JsonVal)], key: &str) -> Option<String> {
    match get_field(obj, key) {
        Some(JsonVal::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn get_usize(obj: &[(String, JsonVal)], key: &str) -> Option<usize> {
    match get_field(obj, key) {
        Some(JsonVal::Num(n)) => Some(*n),
        _ => None,
    }
}

const MAX_JSON_DEPTH: usize = 64;

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err("некорректный литерал JSON".to_string())
        }
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => {
                self.expect_bytes(b"true")?;
                Ok(JsonVal::Other)
            }
            Some(b'f') => {
                self.expect_bytes(b"false")?;
                Ok(JsonVal::Other)
            }
            Some(b'n') => {
                self.expect_bytes(b"null")?;
                Ok(JsonVal::Other)
            }
            Some(b) if b.is_ascii_digit() || b == b'-' => self.parse_num(),
            Some(other) => Err(format!("неожиданный символ '{}' в JSON", other as char)),
            None => Err("неожиданный конец JSON".to_string()),
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("слишком глубокая вложенность JSON".to_string());
        }
        self.depth += 1;
        let res = self.parse_obj_inner();
        self.depth -= 1;
        res
    }

    fn parse_obj_inner(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut fields = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(fields));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err("ожидался строковый ключ в JSON".to_string());
            }
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err("ожидалось ':' в JSON".to_string());
            }
            self.pos += 1;
            let val = self.parse_value()?;
            fields.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(fields));
                }
                _ => return Err("некорректный JSON-объект".to_string()),
            }
        }
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("слишком глубокая вложенность JSON".to_string());
        }
        self.depth += 1;
        let res = self.parse_arr_inner();
        self.depth -= 1;
        res
    }

    fn parse_arr_inner(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                Some(_) => return Err("ожидались ',' или ']' в JSON-массиве".to_string()),
                None => return Err("незакрытый JSON-массив".to_string()),
            }
        }
    }

    fn hex_unit(&mut self) -> Result<u16, String> {
        let part = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or("неполный код Unicode")?;
        self.pos += 4;
        if !part.iter().all(u8::is_ascii_hexdigit) {
            return Err("некорректный код Unicode".into());
        }
        u16::from_str_radix(std::str::from_utf8(part).expect("ASCII"), 16)
            .map_err(|e| e.to_string())
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.ws();
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                let esc = *self.bytes.get(self.pos).ok_or("незакрытая строка JSON")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'u' => {
                        let head = self.hex_unit()?;
                        let mut code = u32::from(head);
                        if (0xd800..=0xdbff).contains(&head) {
                            if !self.bytes[self.pos..].starts_with(br"\u") {
                                return Err("неполная пара суррогатов".into());
                            }
                            self.pos += 2;
                            let tail = self.hex_unit()?;
                            if !(0xdc00..=0xdfff).contains(&tail) {
                                return Err("неверная пара суррогатов".into());
                            }
                            code = 0x10000 + ((code - 0xd800) << 10) + u32::from(tail - 0xdc00);
                        }
                        out.push(char::from_u32(code).ok_or("неверный символ Unicode")?);
                    }
                    _ => return Err("недопустимая escape-последовательность JSON".into()),
                }
            } else {
                let start = self.pos - 1;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos] & 0x80) != 0
                    && (self.bytes[self.pos] & 0xC0) == 0x80
                {
                    self.pos += 1;
                }
                if let Ok(s) = std::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(s);
                }
            }
        }
        Err("незакрытая строка JSON".to_string())
    }

    fn parse_num(&mut self) -> Result<JsonVal, String> {
        self.ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err("некорректное число JSON".to_string());
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("0");
        Ok(JsonVal::Num(s.parse::<usize>().unwrap_or(0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aocmap_roundtrip_and_exact_span_lookup() {
        let mut m = AocMap::new();
        m.push_span("src/main.rs", 100, 140, 12, "src/main.aoc", 5, 5, "Call");
        m.push_span("src/main.rs", 110, 120, 12, "src/main.aoc", 5, 11, "Name");
        m.push_symbol(
            "src/main.rs",
            110,
            115,
            "v_x_1",
            SymbolOrigin::UserBinding {
                aoc_name: "x".to_string(),
                decl_line: 3,
                scope_id: "main".to_string(),
            },
        );
        m.push_symbol(
            "src/main.rs",
            110,
            115,
            "v_x_2",
            SymbolOrigin::UserBinding {
                aoc_name: "x".to_string(),
                decl_line: 4,
                scope_id: "main".to_string(),
            },
        );
        m.push_symbol(
            "src/main.rs",
            125,
            130,
            "__t1",
            SymbolOrigin::CompilerTemp {
                role: "call_arg".to_string(),
            },
        );
        m.push_symbol("src/main.rs", 132, 137, "__ctx", SymbolOrigin::HiddenCtx);

        let json = m.to_json();
        let parsed = AocMap::from_json(&json).expect("roundtrip");
        assert_eq!(parsed, m);

        let innermost = parsed.lookup_span("src/main.rs", 112, 118).unwrap();
        assert_eq!(innermost.aoc_col, 11);
        let sym = parsed.lookup_symbol("src/main.rs", 125, 130).unwrap();
        assert_eq!(
            sym.origin,
            SymbolOrigin::CompilerTemp {
                role: "call_arg".to_string()
            }
        );
    }
}

#[test]
fn escaped_unicode_round_trip() {
    let mut m = AocMap::new();
    m.push_span("lib.rs", 0, 1, 1, "ф\u{c}😀.aoc", 1, 1, "fn");
    let text = m.to_json().replace('😀', r"\ud83d\ude00");
    let other = AocMap::from_json(&text).unwrap();
    assert_eq!(other.spans[0].aoc_file, m.spans[0].aoc_file);
    assert!(AocMap::from_json(&text.replace(r"\ude00", "")).is_err());
}
