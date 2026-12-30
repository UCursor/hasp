//! Zero-dependency minimal TOML parser and serializer for hasp config files.
//! Supports top-level key/value pairs, `[table]` headers, `[[array_of_tables]]`
//! sections, comments, basic strings (with escapes), literal strings, string
//! arrays, booleans, signed integers, and floats.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum TomlValue {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Array(Vec<TomlValue>),
    Table(BTreeMap<String, TomlValue>),
    ArrayOfTables(Vec<BTreeMap<String, TomlValue>>),
}

impl TomlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TomlValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            TomlValue::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_u8(&self) -> Option<u8> {
        let n = self.as_i64()?;
        u8::try_from(n).ok()
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            TomlValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            TomlValue::Float(f) => Some(*f),
            TomlValue::Int(n) => Some(*n as f64),
            _ => None,
        }
    }

    pub fn as_str_array(&self) -> Option<Vec<String>> {
        match self {
            TomlValue::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(it.as_str()?.to_string());
                }
                Some(out)
            }
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&BTreeMap<String, TomlValue>> {
        match self {
            TomlValue::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_array_of_tables(&self) -> Option<&[BTreeMap<String, TomlValue>]> {
        match self {
            TomlValue::ArrayOfTables(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

pub type TomlDoc = BTreeMap<String, TomlValue>;

fn strip_comment(line: &str) -> &str {
    let mut in_basic = false;
    let mut in_literal = false;
    let mut esc = false;
    for (i, ch) in line.char_indices() {
        if in_basic {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_basic = false;
            }
        } else if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
        } else if ch == '"' {
            in_basic = true;
        } else if ch == '\'' {
            in_literal = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

fn parse_basic_string(s: &str) -> Result<(String, &str), String> {
    let rest = s.strip_prefix('"').ok_or("expected '\"'")?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &rest[i + 1..])),
            '\\' => {
                let (_, e) = chars.next().ok_or("unterminated escape")?;
                match e {
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\x08'),
                    'f' => out.push('\x0c'),
                    'u' => {
                        let hex = take_hex(&mut chars, 4)?;
                        if let Some(c) = char::from_u32(hex) {
                            out.push(c);
                        }
                    }
                    'U' => {
                        let hex = take_hex(&mut chars, 8)?;
                        if let Some(c) = char::from_u32(hex) {
                            out.push(c);
                        }
                    }
                    other => return Err(format!("invalid escape \\{other}")),
                }
            }
            c => out.push(c),
        }
    }
    Err("unterminated basic string".into())
}

fn take_hex(chars: &mut std::str::CharIndices<'_>, count: usize) -> Result<u32, String> {
    let mut v = 0u32;
    for _ in 0..count {
        let (_, c) = chars.next().ok_or("short unicode escape")?;
        let d = c.to_digit(16).ok_or("invalid hex digit")?;
        v = (v << 4) | d;
    }
    Ok(v)
}

fn parse_literal_string(s: &str) -> Result<(String, &str), String> {
    let rest = s.strip_prefix('\'').ok_or("expected '\''")?;
    let end = rest.find('\'').ok_or("unterminated literal string")?;
    Ok((rest[..end].to_string(), &rest[end + 1..]))
}

fn parse_value(raw: &str) -> Result<(TomlValue, &str), String> {
    let s = raw.trim_start();
    if s.starts_with('"') {
        let (v, rest) = parse_basic_string(s)?;
        return Ok((TomlValue::Str(v), rest));
    }
    if s.starts_with('\'') {
        let (v, rest) = parse_literal_string(s)?;
        return Ok((TomlValue::Str(v), rest));
    }
    if let Some(rest) = s.strip_prefix('[') {
        let mut items = Vec::new();
        let mut cur = rest.trim_start();
        if let Some(after) = cur.strip_prefix(']') {
            return Ok((TomlValue::Array(items), after));
        }
        loop {
            let (val, after) = parse_value(cur)?;
            items.push(val);
            cur = after.trim_start();
            if let Some(after_comma) = cur.strip_prefix(',') {
                cur = after_comma.trim_start();
                if let Some(after_end) = cur.strip_prefix(']') {
                    return Ok((TomlValue::Array(items), after_end));
                }
            } else if let Some(after_end) = cur.strip_prefix(']') {
                return Ok((TomlValue::Array(items), after_end));
            } else {
                return Err("expected ',' or ']' in array".into());
            }
        }
    }
    // Token until delimiter
    let end = s.find([',', ']']).unwrap_or(s.len());
    let tok = s[..end].trim();
    let rest = &s[end..];
    if tok == "true" {
        return Ok((TomlValue::Bool(true), rest));
    }
    if tok == "false" {
        return Ok((TomlValue::Bool(false), rest));
    }
    let clean = tok.replace('_', "");
    if let Ok(n) = clean.parse::<i64>() {
        return Ok((TomlValue::Int(n), rest));
    }
    if (clean.contains('.') || clean.contains('e') || clean.contains('E'))
        && let Ok(f) = clean.parse::<f64>()
    {
        return Ok((TomlValue::Float(f), rest));
    }
    Err(format!("invalid TOML value: {tok}"))
}

enum Cursor {
    Root,
    Table(String),
    ArrayOfTables(String),
}

pub fn parse(input: &str) -> Result<TomlDoc, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut doc: TomlDoc = BTreeMap::new();
    let mut cursor = Cursor::Root;
    let mut pending = String::new();
    let mut bracket_depth = 0usize;

    for raw_line in input.lines() {
        let stripped = strip_comment(raw_line).trim();
        if stripped.is_empty() && bracket_depth == 0 {
            continue;
        }
        if bracket_depth > 0 {
            pending.push(' ');
            pending.push_str(stripped);
            bracket_depth = count_bracket_balance(&pending);
            if bracket_depth > 0 {
                continue;
            }
        } else if stripped.starts_with("[[") && stripped.ends_with("]]") {
            let name = stripped[2..stripped.len() - 2].trim();
            if name.is_empty() {
                return Err("empty array-of-tables name".into());
            }
            let entry = doc
                .entry(name.to_string())
                .or_insert_with(|| TomlValue::ArrayOfTables(Vec::new()));
            match entry {
                TomlValue::ArrayOfTables(vec) => vec.push(BTreeMap::new()),
                _ => return Err(format!("key {name} already exists as non-array-of-tables")),
            }
            cursor = Cursor::ArrayOfTables(name.to_string());
            continue;
        } else if stripped.starts_with('[') && stripped.ends_with(']') {
            let name = stripped[1..stripped.len() - 1].trim();
            if name.is_empty() {
                return Err("empty table name".into());
            }
            doc.entry(name.to_string())
                .or_insert_with(|| TomlValue::Table(BTreeMap::new()));
            cursor = Cursor::Table(name.to_string());
            continue;
        } else {
            pending.clear();
            pending.push_str(stripped);
            bracket_depth = count_bracket_balance(&pending);
            if bracket_depth > 0 {
                continue;
            }
        }

        let line = pending.trim();
        let eq = line.find('=').ok_or_else(|| format!("expected '=' in line: {line}"))?;
        let key = line[..eq].trim().trim_matches('"').trim_matches('\'');
        if key.is_empty() {
            return Err("empty key".into());
        }
        let val_str = line[eq + 1..].trim();
        let (val, rest) = parse_value(val_str)?;
        if !rest.trim().is_empty() {
            return Err(format!("trailing characters after value: {rest}"));
        }

        match &cursor {
            Cursor::Root => {
                doc.insert(key.to_string(), val);
            }
            Cursor::Table(name) => {
                if let Some(TomlValue::Table(t)) = doc.get_mut(name) {
                    t.insert(key.to_string(), val);
                }
            }
            Cursor::ArrayOfTables(name) => {
                if let Some(TomlValue::ArrayOfTables(arr)) = doc.get_mut(name)
                    && let Some(last) = arr.last_mut()
                {
                    last.insert(key.to_string(), val);
                }
            }
        }
        pending.clear();
    }

    if bracket_depth > 0 {
        return Err("unclosed array bracket".into());
    }
    Ok(doc)
}

fn count_bracket_balance(s: &str) -> usize {
    let mut depth = 0usize;
    let mut in_basic = false;
    let mut in_literal = false;
    let mut esc = false;
    for ch in s.chars() {
        if in_basic {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_basic = false;
            }
        } else if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
        } else {
            match ch {
                '"' => in_basic = true,
                '\'' => in_literal = true,
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    depth
}

pub fn escape_basic_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn format_str_array(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|s| escape_basic_string(s)).collect();
    format!("[{}]", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_comments_and_arrays() {
        let raw = r#"
# comment
onboarding_done = true
loupe_zoom = 12 # inline comment
ratio = 1.5
hotkey_pick = "Alt+Q"
literal = 'C:\Users\me\app.exe'
tags = ["one", "two", "three"]
"#;
        let doc = parse(raw).unwrap();
        assert_eq!(doc["onboarding_done"].as_bool(), Some(true));
        assert_eq!(doc["loupe_zoom"].as_u8(), Some(12));
        assert_eq!(doc["ratio"].as_f64(), Some(1.5));
        assert_eq!(doc["hotkey_pick"].as_str(), Some("Alt+Q"));
        assert_eq!(doc["literal"].as_str(), Some(r"C:\Users\me\app.exe"));
        assert_eq!(
            doc["tags"].as_str_array(),
            Some(vec!["one".into(), "two".into(), "three".into()])
        );
    }

    #[test]
    fn parses_array_of_tables_and_multiline_array() {
        let raw = r#"
[[entries]]
id = "calc"
title = "Calculator"
kind = "exe"
target = "C:\\Windows\\System32\\calc.exe"
args = [
    "--flag",
    "a \"quoted\" arg"
]
hotkey = "Ctrl+Alt+C"

[[entries]]
id = "docs"
title = "Docs"
kind = "folder"
target = "C:\\Users\\test\\Documents"
"#;
        let doc = parse(raw).unwrap();
        let arr = doc["entries"].as_array_of_tables().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["title"].as_str(), Some("Calculator"));
        assert_eq!(
            arr[0]["args"].as_str_array(),
            Some(vec!["--flag".into(), "a \"quoted\" arg".into()])
        );
        assert_eq!(arr[1]["kind"].as_str(), Some("folder"));
    }

    #[test]
    fn parses_table_and_escapes() {
        let raw = "[section]\nmsg = \"hi\\nthere\\u0021\"\n";
        let doc = parse(raw).unwrap();
        let t = doc["section"].as_table().unwrap();
        assert_eq!(t["msg"].as_str(), Some("hi\nthere!"));
        assert_eq!(escape_basic_string("a\\b\"c\nd"), "\"a\\\\b\\\"c\\nd\"");
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(parse("no_equals_here").is_err());
        assert!(parse("a = \"unterminated").is_err());
        assert!(parse("a = [1, 2").is_err());
    }
}
