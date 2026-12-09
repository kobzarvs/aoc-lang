use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

pub const MAX_LSP_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_LSP_HEADER_COUNT: usize = 64;

fn read_bounded_header_line<R: BufRead>(reader: &mut R, line: &mut String) -> io::Result<usize> {
    line.clear();
    let mut limited = reader.by_ref().take((MAX_LSP_HEADER_LINE_BYTES + 1) as u64);
    let bytes = limited.read_line(line)?;
    if bytes > MAX_LSP_HEADER_LINE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("LSP header line exceeds maximum length ({MAX_LSP_HEADER_LINE_BYTES} bytes)"),
        ));
    }
    Ok(bytes)
}

pub fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    let mut saw_header = false;
    let mut header_count = 0usize;

    loop {
        let bytes = read_bounded_header_line(reader, &mut line)?;
        if bytes == 0 {
            if !saw_header {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated LSP headers",
            ));
        }
        saw_header = true;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_LSP_HEADER_COUNT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("too many LSP headers (>{MAX_LSP_HEADER_COUNT})"),
            ));
        }
        let Some((name, val)) = trimmed.split_once(':') else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("malformed LSP header: {trimmed:?}"),
            ));
        };
        if name.trim().eq_ignore_ascii_case("Content-Length") {
            let parsed = val.trim().parse::<usize>().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid Content-Length header: {:?}", val.trim()),
                )
            })?;
            if parsed > MAX_LSP_MESSAGE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "oversized Content-Length {parsed} exceeds maximum ({MAX_LSP_MESSAGE_BYTES} bytes)"
                    ),
                ));
            }
            if let Some(prev) = content_length
                && prev != parsed
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("conflicting Content-Length headers: {prev} vs {parsed}"),
                ));
            }
            content_length = Some(parsed);
        }
    }

    let len = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;
    if len > MAX_LSP_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "oversized Content-Length {len} exceeds maximum ({MAX_LSP_MESSAGE_BYTES} bytes)"
            ),
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let parsed: Value = serde_json::from_slice(&buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("invalid JSON: {e}")))?;
    Ok(Some(parsed))
}

pub fn write_message<W: Write>(writer: &mut W, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let rest = if let Some(after_host) = raw.strip_prefix("localhost/") {
        format!("/{after_host}")
    } else if raw.starts_with('/') {
        raw.to_string()
    } else {
        return None;
    };
    let decoded = percent_decode(&rest);
    #[cfg(windows)]
    let decoded = {
        let bytes = decoded.as_bytes();
        if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
        {
            decoded[1..].to_string()
        } else {
            decoded
        }
    };
    Some(PathBuf::from(decoded))
}

pub fn path_to_uri(path: &Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().replace('\\', "/");
    let with_slash = if s.starts_with('/') {
        s
    } else {
        format!("/{s}")
    };
    let mut encoded = String::with_capacity(with_slash.len() + 8);
    encoded.push_str("file://");
    for b in with_slash.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                encoded.push(b as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(encoded, "%{b:02X}");
            }
        }
    }
    encoded
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn char_col_to_utf16(line_text: &str, col_1based: u32) -> u32 {
    let target = col_1based.saturating_sub(1) as usize;
    let mut utf16 = 0u32;
    for ch in line_text.chars().take(target) {
        utf16 += ch.len_utf16() as u32;
    }
    utf16
}

pub fn utf16_to_char_col(line_text: &str, utf16_col_0based: u32) -> u32 {
    let mut utf16 = 0u32;
    let mut chars = 0u32;
    for ch in line_text.chars() {
        let len = ch.len_utf16() as u32;
        if utf16 + len > utf16_col_0based {
            break;
        }
        utf16 += len;
        chars += 1;
    }
    chars + 1
}

pub fn line_slice_trimmed(source: &str, line_1based: u32) -> &str {
    let raw = source
        .split('\n')
        .nth(line_1based.saturating_sub(1) as usize)
        .unwrap_or("");
    raw.strip_suffix('\r').unwrap_or(raw)
}

pub fn compute_token_span(source: &str, line: u32, col: Option<u32>) -> (u32, u32, u32) {
    let line = line.max(1);
    let line_text = line_slice_trimmed(source, line);
    let line_chars: Vec<char> = line_text.chars().collect();
    let total_chars = line_chars.len();

    let has_leading_bom = line == 1 && line_chars.first() == Some(&'\u{feff}');
    if let Some(c) = col {
        let mut start_idx = (c.max(1) as usize - 1).min(total_chars);
        if has_leading_bom && start_idx == 0 && total_chars > 1 {
            start_idx = 1;
        }
        let tok_len = token_char_len(&line_chars[start_idx..]);
        let end_idx = (start_idx + tok_len).min(total_chars);
        let end_idx = if end_idx == start_idx {
            start_idx + 1
        } else {
            end_idx
        };
        (line, (start_idx + 1) as u32, (end_idx + 1) as u32)
    } else {
        let search_start = usize::from(has_leading_bom);
        let first_non_ws = line_chars[search_start..]
            .iter()
            .position(|c| !c.is_whitespace())
            .map(|p| p + search_start)
            .unwrap_or(search_start);
        let last_non_ws = line_chars[search_start..]
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map(|p| p + search_start + 1)
            .unwrap_or(first_non_ws + 1);
        let start = (first_non_ws + 1) as u32;
        let end = ((last_non_ws + 1) as u32).max(start + 1);
        (line, start, end)
    }
}

fn token_char_len(rest: &[char]) -> usize {
    let Some(&first) = rest.first() else {
        return 1;
    };
    if first.is_alphabetic() || first == '_' {
        let mut len = rest
            .iter()
            .take_while(|c| c.is_alphanumeric() || **c == '_')
            .count();
        if rest.get(len) == Some(&'!') {
            len += 1;
        }
        return len.max(1);
    }
    if first.is_ascii_digit() {
        return rest
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == '_' || **c == '.')
            .count()
            .max(1);
    }
    if first == '"' || first == '\'' {
        let mut i = 1;
        while i < rest.len() {
            if rest[i] == '\\' && i + 1 < rest.len() {
                i += 2;
                continue;
            }
            if rest[i] == first {
                return i + 1;
            }
            i += 1;
        }
        return rest.len().max(1);
    }
    let slice: String = rest.iter().take(4).collect();
    const MULTI: &[&str] = &[
        "|?>>", "|?>", "|>>", "|>", "..=", "..", "??", "<<", ">>", "=>", "++", "--", "**", "==",
        "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "::", "->",
    ];
    MULTI
        .iter()
        .find(|op| slice.starts_with(**op))
        .map_or(1, |op| op.chars().count())
}
