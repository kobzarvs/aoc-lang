//! File-local, line-preserving conditional compilation for scripts.
use crate::diag::CompileError;
use std::{borrow::Cow, collections::HashMap};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    #[default]
    Auto,
    Client,
    Server,
}
impl Target {
    pub fn check(self, client: bool) -> Result<(), &'static str> {
        match (self, client) {
            (Self::Client, false) => {
                Err("Для этой функции требуется выполнение на клиенте (@client).")
            }
            (Self::Server, true) => {
                Err("Для этой функции требуется подключение к серверу и запуск на нём (@server).")
            }
            _ => Ok(()),
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Placement {
    pub default: Target,
    functions: HashMap<String, Target>,
}
impl Placement {
    pub fn target(&self, name: &str) -> Target {
        self.functions.get(name).copied().unwrap_or(self.default)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Aoc,
    Vba,
}

#[derive(Debug)]
pub struct Prepared<'a> {
    pub source: Cow<'a, str>,
    pub placement: Placement,
}
struct Branch {
    line: u32,
    outer: bool,
    condition: bool,
    alternate: bool,
}

fn valid_name(s: &str) -> bool {
    s.starts_with(|c: char| c == '_' || c.is_alphabetic())
        && s.chars().all(|c| c == '_' || c.is_alphanumeric())
}
fn is_vba_rem(s: &str) -> bool {
    let trimmed = s.trim_start();
    trimmed
        .get(..3)
        .is_some_and(|p| p.eq_ignore_ascii_case("rem"))
        && trimmed[3..].chars().next().is_none_or(char::is_whitespace)
}

fn procedure(line: &str, vba: bool) -> Option<String> {
    let mut parts = line.split_whitespace();
    if vba {
        let mut saw_proc = false;
        while let Some(token) = parts.next() {
            let key = token.to_ascii_lowercase();
            match key.as_str() {
                "public" | "private" | "friend" | "static" => continue,
                "sub" | "function" => {
                    saw_proc = true;
                    break;
                }
                "property" => {
                    let kind = parts.next()?.to_ascii_lowercase();
                    if matches!(kind.as_str(), "get" | "let" | "set") {
                        saw_proc = true;
                        break;
                    }
                    return None;
                }
                _ => return None,
            }
        }
        if !saw_proc {
            return None;
        }
    } else {
        let mut saw_extern = false;
        let mut saw_fn = false;
        for token in parts.by_ref() {
            if saw_extern && token.starts_with('"') && token.ends_with('"') && token.len() >= 2 {
                saw_extern = false;
                continue;
            }
            saw_extern = false;
            match token {
                "pub" | "async" | "unsafe" => continue,
                "extern" => {
                    saw_extern = true;
                    continue;
                }
                "fn" => {
                    saw_fn = true;
                    break;
                }
                _ => return None,
            }
        }
        if !saw_fn {
            return None;
        }
    }
    let raw = parts
        .next()?
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    valid_name(raw).then(|| {
        if vba {
            raw.to_ascii_lowercase()
        } else {
            raw.to_owned()
        }
    })
}
fn parse_target(s: &str) -> Option<Target> {
    match s {
        "client" => Some(Target::Client),
        "server" => Some(Target::Server),
        "auto" => Some(Target::Auto),
        _ => None,
    }
}

/// Expand whole identifiers once, outside strings, character literals and comments.
fn definition_value(value: &str, vba: bool) -> Option<&str> {
    let mut chars = value.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if vba && ch == '\'' || !vba && value[i..].starts_with("//") {
            return Some(value[..i].trim_end());
        }
        if ch == '"' || !vba && ch == '\'' {
            loop {
                let (_, c) = chars.next()?;
                if !vba && c == '\\' {
                    chars.next()?;
                } else if c == ch && !(vba && chars.next_if(|(_, x)| *x == ch).is_some()) {
                    break;
                }
            }
        }
    }
    Some(value)
}

fn expand(line: &str, vba: bool, defines: &HashMap<String, String>, out: &mut String) {
    if defines.is_empty() || (vba && is_vba_rem(line)) {
        out.push_str(line);
        return;
    }
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if vba && c == '\'' || !vba && line[i..].starts_with("//") {
            out.push_str(&line[i..]);
            return;
        }
        if c == '"' || !vba && c == '\'' {
            out.push(c);
            while let Some((_, ch)) = chars.next() {
                out.push(ch);
                if ch == '\\' && !vba {
                    if let Some((_, escaped)) = chars.next() {
                        out.push(escaped)
                    }
                } else if ch == c {
                    break;
                }
            }
        } else if c == '_' || c.is_alphanumeric() {
            while chars
                .next_if(|(_, ch)| *ch == '_' || ch.is_alphanumeric())
                .is_some()
            {}
            let token = &line[i..chars.peek().map_or(line.len(), |p| p.0)];
            // A macro named VALUE must not rewrite Range("A1").Value or sh::value.
            let prefix = line[..i].trim_end();
            if (prefix.ends_with('.') && !prefix.ends_with("..")) || prefix.ends_with("::") {
                out.push_str(token);
                continue;
            }
            let key = if vba {
                Cow::Owned(token.to_ascii_uppercase())
            } else {
                Cow::Borrowed(token)
            };
            out.push_str(defines.get(key.as_ref()).map_or(token, String::as_str));
        } else {
            out.push(c)
        }
    }
}

pub fn prepare(source: &str, lang: Language) -> Result<Prepared<'_>, CompileError> {
    let source = if lang == Language::Vba {
        source.strip_prefix('\u{feff}').unwrap_or(source)
    } else {
        source
    };
    if !source.contains(['#', '@']) {
        return Ok(Prepared {
            source: Cow::Borrowed(source),
            placement: Placement::default(),
        });
    }
    let vba = lang == Language::Vba;
    let mut placement = Placement::default();
    let mut defines = HashMap::<String, String>::new();
    let mut branches = Vec::<Branch>::new();
    let mut active = true;
    let mut output = String::with_capacity(source.len());
    let mut pending = None;
    let mut declared = false;
    let mut seen = false;
    for (index, line) in source.split('\n').enumerate() {
        if index > 0 {
            output.push('\n')
        }
        let line = if index == 0
            && let Some(rest) = line.strip_prefix('\u{feff}')
        {
            output.push('\u{feff}');
            rest
        } else {
            line
        };
        let n = index as u32 + 1;
        let err = |msg: &str| CompileError::new(n, msg);
        let text = line.trim();
        if let Some(rest) = text.strip_prefix('#') {
            let (keyword, body) = rest
                .trim_start()
                .split_once(char::is_whitespace)
                .unwrap_or((rest.trim_start(), ""));
            let directive = keyword.to_ascii_lowercase();
            let body = body.trim();
            let arg = body
                .split(if vba { "'" } else { "//" })
                .next()
                .unwrap_or_default()
                .trim();
            let ident = |raw: &str| -> Result<String, CompileError> {
                if !valid_name(raw) {
                    return Err(err("Ожидалось имя директивы или константы"));
                }
                Ok(if vba {
                    raw.to_ascii_uppercase()
                } else {
                    raw.into()
                })
            };
            match directive.as_str() {
                "ifdef" | "ifndef" | "if" => {
                    let condition = if directive == "if" {
                        let key = ident(arg)?;
                        defines
                            .get(&key)
                            .is_some_and(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
                    } else {
                        defines.contains_key(&ident(arg)?) ^ (directive == "ifndef")
                    };
                    branches.push(Branch {
                        line: n,
                        outer: active,
                        condition,
                        alternate: false,
                    });
                    active = active && condition;
                }
                "else" => {
                    let b = branches
                        .last_mut()
                        .ok_or_else(|| err("#else без #if или #ifdef"))?;
                    if b.alternate || !arg.is_empty() {
                        return Err(err("Лишний #else или текст после него"));
                    }
                    b.alternate = true;
                    active = b.outer && !b.condition;
                }
                "endif" => {
                    if !arg.is_empty() {
                        return Err(err("Лишний текст после #endif"));
                    }
                    active = branches
                        .pop()
                        .ok_or_else(|| err("#endif без #if или #ifdef"))?
                        .outer;
                }
                "define" if active => {
                    let clean_body = definition_value(body, vba)
                        .ok_or_else(|| err("Незакрытая строка в #define"))?;
                    let (key, value) = clean_body
                        .split_once(char::is_whitespace)
                        .unwrap_or((clean_body, ""));
                    let key = ident(key)?;
                    let value = value.trim();
                    defines.insert(
                        key,
                        if value.is_empty() {
                            "true".into()
                        } else {
                            value.into()
                        },
                    );
                }
                "undef" if active => {
                    defines.remove(&ident(arg)?);
                }
                _ if !active => {}
                _ => return Err(err("Неизвестная директива препроцессора")),
            }
            continue;
        }
        if !active {
            continue;
        }
        let annotation = if vba {
            text.strip_prefix('\'').unwrap_or(text).trim_start()
        } else {
            text
        };
        if let Some(attr) = annotation.strip_prefix('@') {
            let name = attr
                .split(if vba { "'" } else { "//" })
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let explicit = name
                .strip_prefix("script(")
                .and_then(|s| s.strip_suffix(')'));
            if let Some(target) = parse_target(explicit.unwrap_or(&name).trim()) {
                if explicit.is_some() {
                    if declared || pending.is_some() || seen {
                        return Err(err("@script указывается один раз в начале файла"));
                    }
                    placement.default = target;
                    declared = true;
                } else if pending.replace((n, target)).is_some() {
                    return Err(err("Повторная аннотация места выполнения"));
                }
                continue;
            } else if explicit.is_some() {
                return Err(err(
                    "Ожидалось @script(client), @script(server) или @script(auto)",
                ));
            }
        }
        let start = output.len();
        expand(line, vba, &defines, &mut output);
        let text = output[start..].trim();
        let comment = text.is_empty()
            || (vba && (text.starts_with('\'') || is_vba_rem(text)))
            || (!vba && text.starts_with("//"));
        if !comment && !text.starts_with('@') {
            if let Some((at, target)) = pending.take() {
                if let Some(name) = procedure(text, vba) {
                    placement.functions.insert(name, target);
                } else if !seen && !declared {
                    placement.default = target;
                    declared = true;
                } else {
                    return Err(CompileError::new(
                        at,
                        "Ожидалось объявление функции или процедуры",
                    ));
                }
            }
            seen = true;
        }
    }
    if let Some(branch) = branches.last() {
        return Err(CompileError::new(branch.line, "Пропущен #endif"));
    }
    if let Some((at, _)) = pending {
        return Err(CompileError::new(at, "Аннотация без функции"));
    }
    Ok(Prepared {
        source: Cow::Owned(output),
        placement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expansion_preserves_text_ranges_and_placement() {
        for (lang, src, expected, key) in [
            (
                Language::Aoc,
                "#define F worker\n#define LAST 5\n#define X \"x//\" + \"y\" // comment\n@server\nfn F():\n    print(X,1..LAST,p.LAST,m::LAST)\n",
                "print(\"x//\" + \"y\",1..5,p.LAST,m::LAST)",
                "worker",
            ),
            (
                Language::Vba,
                "#define F Worker\n#define X \"x\"\"'\" & \"y\" ' comment\n' @server\nPublic Function F()\nPrint X\n",
                "Print \"x\"\"'\" & \"y\"",
                "worker",
            ),
        ] {
            let r = prepare(src, lang).unwrap();
            assert_eq!(r.placement.target(key), Target::Server);
            assert!(r.source.contains(expected), "{}", r.source);
            assert_eq!(r.source.lines().count(), src.lines().count());
        }
        let r = prepare("#define A B\n#define B 5\nA B \"A\" x.A", Language::Aoc).unwrap();
        assert!(r.source.ends_with("B 5 \"A\" x.A"));
    }
}
