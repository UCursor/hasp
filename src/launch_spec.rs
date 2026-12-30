//! Launch entry schema, validation, environment expansion, and fuzzy filtering
//! for the app launcher add-on.
//!
//! Dependencies: `serde` (derive) and `std` only.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LaunchKind {
    #[default]
    Exe,
    Folder,
    Url,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchEntry {
    pub id: String,
    pub title: String,
    pub kind: LaunchKind,
    pub target: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub hotkey: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchSpecError {
    EmptyTitle,
    EmptyTarget,
    InvalidUrlScheme(String),
    ForbiddenControlChar,
}

impl fmt::Display for LaunchSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTitle => f.write_str("launch entry title cannot be empty"),
            Self::EmptyTarget => f.write_str("launch entry target cannot be empty"),
            Self::InvalidUrlScheme(scheme) => {
                if scheme.is_empty() {
                    f.write_str("URL target must begin with http, https, or mailto")
                } else {
                    write!(
                        f,
                        "URL scheme '{scheme}' is not allowed (expected http, https, or mailto)"
                    )
                }
            }
            Self::ForbiddenControlChar => {
                f.write_str("launch entry contains a forbidden control character")
            }
        }
    }
}

impl std::error::Error for LaunchSpecError {}

pub const ALLOWED_URL_SCHEMES: &[&str] = &["http", "https", "mailto"];

fn has_control_char(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// Extracts an RFC 3986-style scheme (ASCII letter followed by letters, digits,
/// `+`, `-`, or `.`, then `:`) from the start of `target`.
fn url_scheme(target: &str) -> Option<&str> {
    let bytes = target.as_bytes();
    let first = *bytes.first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (idx, &b) in bytes.iter().enumerate().skip(1) {
        if b == b':' {
            return Some(&target[..idx]);
        }
        if !(b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
            return None;
        }
    }
    None
}

/// Validates a launch entry before persisting or executing it.
///
/// Rejects control characters in any text field, empty (or whitespace-only)
/// titles and targets, and non-allowlisted URL schemes for [`LaunchKind::Url`].
pub fn validate_entry(entry: &LaunchEntry) -> Result<(), LaunchSpecError> {
    let control_char = has_control_char(&entry.id)
        || has_control_char(&entry.title)
        || has_control_char(&entry.target)
        || entry.args.iter().any(|arg| has_control_char(arg))
        || entry
            .working_dir
            .as_deref()
            .is_some_and(has_control_char)
        || entry.hotkey.as_deref().is_some_and(has_control_char);
    if control_char {
        return Err(LaunchSpecError::ForbiddenControlChar);
    }
    if entry.title.trim().is_empty() {
        return Err(LaunchSpecError::EmptyTitle);
    }
    if entry.target.trim().is_empty() {
        return Err(LaunchSpecError::EmptyTarget);
    }
    if entry.kind == LaunchKind::Url {
        let target = entry.target.trim();
        let scheme = url_scheme(target).unwrap_or("").to_ascii_lowercase();
        if !ALLOWED_URL_SCHEMES.contains(&scheme.as_str()) {
            return Err(LaunchSpecError::InvalidUrlScheme(scheme));
        }
    }
    Ok(())
}

/// Returns true for `%NAME%`-style environment variable names. Names must be
/// ASCII, begin with a letter or underscore, and contain only letters, digits,
/// underscores, or parentheses (to allow names such as `ProgramFiles(x86)`).
fn is_env_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'(' || b == b')')
}

/// Expands `%NAME%` environment references using `lookup`.
///
/// * `%%` produces a literal `%`.
/// * Known variables are replaced with their value (single pass; values are
///   never re-expanded).
/// * Unknown variables and malformed references are preserved verbatim.
/// * A lone `%` is preserved.
pub fn expand_env_vars(input: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            // `i` always sits on a UTF-8 boundary here.
            let Some(ch) = input[i..].chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1] == b'%' {
            out.push('%');
            i += 2;
            continue;
        }
        if let Some(rel_close) = bytes[i + 1..].iter().position(|&b| b == b'%') {
            let close = i + 1 + rel_close;
            let name = &input[i + 1..close];
            if is_env_name(name) {
                if let Some(value) = lookup(name) {
                    out.push_str(&value);
                } else {
                    out.push_str(&input[i..=close]);
                }
                i = close + 1;
                continue;
            }
        }
        // Lone or malformed `%`: keep it and continue scanning after it so a
        // later valid `%NAME%` can still expand.
        out.push('%');
        i += 1;
    }
    out
}

/// Resolves `entry.target` by expanding `%NAME%` references with `lookup`.
pub fn resolve_target(entry: &LaunchEntry, lookup: impl Fn(&str) -> Option<String>) -> String {
    expand_env_vars(&entry.target, lookup)
}

const SCORE_MATCH: i32 = 10;
const SCORE_WORD_BOUNDARY: i32 = 14;
const SCORE_CONSECUTIVE: i32 = 18;
const SCORE_START: i32 = 10;
const SCORE_GAP_PENALTY: i32 = 6;
const SCORE_PREFIX: i32 = 40;
const SCORE_EXACT: i32 = 60;
const SCORE_NEG: i32 = i32::MIN / 4;

fn boundary_bonus(boundaries: &[bool], idx: usize) -> i32 {
    if boundaries[idx] {
        SCORE_WORD_BOUNDARY
    } else {
        0
    }
}

/// Scores `query` as a case-insensitive subsequence of `haystack`.
///
/// Returns `None` when `query` is not a subsequence. An empty query returns
/// `Some(0)`. Higher scores reward exact and prefix matches, characters that
/// begin a word (including camelCase humps), and consecutive matched runs.
/// The search finds the highest-scoring alignment rather than blindly taking
/// the leftmost one.
pub fn fuzzy_score(query: &str, haystack: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    // 1:1 lowercasing keeps query and haystack char indices aligned while the
    // original characters are still used to detect camelCase boundaries.
    let q: Vec<char> = query
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let orig: Vec<char> = haystack.chars().collect();
    let h: Vec<char> = orig
        .iter()
        .map(|&c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    if q.len() > h.len() {
        return None;
    }

    // Word starts: beginning of string, after a separator, a lowercase-to-
    // uppercase camelCase transition, or an acronym-to-word transition such as
    // the `P` in "XMLParser".
    let boundaries: Vec<bool> = (0..h.len())
        .map(|j| {
            if j == 0 || !orig[j - 1].is_alphanumeric() {
                return true;
            }
            let prev = orig[j - 1];
            let cur = orig[j];
            if prev.is_lowercase() && cur.is_uppercase() {
                return true;
            }
            j >= 2
                && prev.is_uppercase()
                && cur.is_uppercase()
                && orig[j + 1..].first().is_some_and(|c| c.is_lowercase())
        })
        .collect();

    // dp[j] = best score for matching query[..=i] with query[i] at haystack[j].
    let mut dp = vec![SCORE_NEG; h.len()];
    for (j, &hc) in h.iter().enumerate() {
        if hc == q[0] {
            let start = if j == 0 { SCORE_START } else { 0 };
            dp[j] = SCORE_MATCH + boundary_bonus(&boundaries, j) + start;
        }
    }

    for &qc in &q[1..] {
        let mut next = vec![SCORE_NEG; h.len()];
        // Best score from a non-adjacent previous match (k <= j - 2),
        // including the gap penalty.
        let mut best_gapped = SCORE_NEG;
        for j in 0..h.len() {
            if j >= 2 && dp[j - 2] != SCORE_NEG {
                best_gapped = best_gapped.max(dp[j - 2] - SCORE_GAP_PENALTY);
            }
            if h[j] != qc {
                continue;
            }
            let mut best = best_gapped;
            if j > 0 && dp[j - 1] != SCORE_NEG {
                best = best.max(dp[j - 1] + SCORE_CONSECUTIVE);
            }
            if best != SCORE_NEG {
                next[j] = best + SCORE_MATCH + boundary_bonus(&boundaries, j);
            }
        }
        dp = next;
    }

    let mut best = SCORE_NEG;
    for &v in &dp {
        best = best.max(v);
    }
    if best == SCORE_NEG {
        return None;
    }
    if h.starts_with(&q) {
        best += SCORE_PREFIX;
    }
    if h == q {
        best += SCORE_EXACT;
    }
    Some(best)
}

/// Filters launcher entries by `query`, scoring each entry against its title
/// and target (taking the better score).
///
/// Returns `(original_index, entry, score)` sorted by score descending, then
/// title ascending (case-insensitively), then original index.
pub fn filter_entries<'a>(
    entries: &'a [LaunchEntry],
    query: &str,
) -> Vec<(usize, &'a LaunchEntry, i32)> {
    let mut results: Vec<(usize, &'a LaunchEntry, i32)> = entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let title_score = fuzzy_score(query, &entry.title);
            let target_score = fuzzy_score(query, &entry.target);
            let score = match (title_score, target_score) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            }?;
            Some((idx, entry, score))
        })
        .collect();

    results.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| {
                a.1.title
                    .to_lowercase()
                    .cmp(&b.1.title.to_lowercase())
            })
            .then_with(|| a.1.title.cmp(&b.1.title))
            .then_with(|| a.0.cmp(&b.0))
    });
    results
}

/// Curated starter entries (no personal paths or usernames).
pub fn default_entries() -> Vec<LaunchEntry> {
    let make = |id: &str, title: &str, kind: LaunchKind, target: &str| LaunchEntry {
        id: id.to_string(),
        title: title.to_string(),
        kind,
        target: target.to_string(),
        args: Vec::new(),
        working_dir: None,
        hotkey: None,
    };
    vec![
        make(
            "windows-terminal",
            "Windows Terminal",
            LaunchKind::Exe,
            "wt.exe",
        ),
        make("notepad", "Notepad", LaunchKind::Exe, "notepad.exe"),
        make(
            "downloads",
            "Downloads",
            LaunchKind::Folder,
            r"%USERPROFILE%\Downloads",
        ),
        make("task-manager", "Task Manager", LaunchKind::Exe, "taskmgr.exe"),
        make("calculator", "Calculator", LaunchKind::Exe, "calc.exe"),
        make(
            "rustyfiles-docs",
            "rustyfiles docs",
            LaunchKind::Url,
            "https://rustyfiles.com",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    fn entry(
        id: &str,
        title: &str,
        kind: LaunchKind,
        target: &str,
    ) -> LaunchEntry {
        LaunchEntry {
            id: id.to_string(),
            title: title.to_string(),
            kind,
            target: target.to_string(),
            args: Vec::new(),
            working_dir: None,
            hotkey: None,
        }
    }

    fn no_lookup(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn launch_kind_default_and_serde_bounds() {
        assert_eq!(LaunchKind::default(), LaunchKind::Exe);
        fn assert_serde<T: Serialize + for<'de> Deserialize<'de>>() {}
        assert_serde::<LaunchKind>();
        assert_serde::<LaunchEntry>();
        assert_eq!(
            ALLOWED_URL_SCHEMES,
            &["http", "https", "mailto"]
        );
    }

    #[test]
    fn valid_entries_pass() {
        let exe = entry("np", "Notepad", LaunchKind::Exe, "notepad.exe");
        assert_eq!(validate_entry(&exe), Ok(()));

        let folder = entry("dl", "Downloads", LaunchKind::Folder, r"%USERPROFILE%\Downloads");
        assert_eq!(validate_entry(&folder), Ok(()));

        for url in [
            "http://example.com",
            "https://rustyfiles.com/path?q=1#frag",
            "HTTPS://EXAMPLE.COM",
            "mailto:hello@example.com",
            "MailTo:hello@example.com",
        ] {
            let mut e = entry("site", "Site", LaunchKind::Url, url);
            e.args = vec!["--flag".into(), "value with spaces".into()];
            e.working_dir = Some(r"C:\Temp".into());
            e.hotkey = Some("Ctrl+Alt+T".into());
            assert_eq!(validate_entry(&e), Ok(()), "URL {url} should be valid");
        }

        // Non-URL kinds may use drive letters, schemes, or relative names.
        for target in [r"C:\Windows\System32\cmd.exe", "ms-settings:", "file.txt"] {
            let e = entry("x", "X", LaunchKind::Exe, target);
            assert_eq!(validate_entry(&e), Ok(()));
        }
    }

    #[test]
    fn empty_title_or_target_is_rejected() {
        let e = entry("a", "", LaunchKind::Exe, "notepad.exe");
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::EmptyTitle));
        let e = entry("a", "   \t", LaunchKind::Exe, "notepad.exe");
        // Tab is a control character and is rejected before the empty check.
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::ForbiddenControlChar));
        let e = entry("a", "   ", LaunchKind::Exe, "notepad.exe");
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::EmptyTitle));

        let e = entry("a", "Thing", LaunchKind::Exe, "");
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::EmptyTarget));
        let e = entry("a", "Thing", LaunchKind::Folder, "  ");
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::EmptyTarget));
    }

    #[test]
    fn control_characters_are_rejected_in_every_text_field() {
        fn edit_field(e: &mut LaunchEntry, field: &str, f: impl FnOnce(&mut String)) {
            match field {
                "id" => f(&mut e.id),
                "title" => f(&mut e.title),
                _ => f(&mut e.target),
            }
        }
        for (label, mut e) in [
            ("id", entry("ok", "OK", LaunchKind::Exe, "notepad.exe")),
            ("title", entry("ok", "OK", LaunchKind::Exe, "notepad.exe")),
            ("target", entry("ok", "OK", LaunchKind::Exe, "notepad.exe")),
        ] {
            edit_field(&mut e, label, |s| s.push('\n'));
            assert_eq!(
                validate_entry(&e),
                Err(LaunchSpecError::ForbiddenControlChar),
                "newline in {label}"
            );
            edit_field(&mut e, label, |s| {
                s.pop();
                s.push('\u{0007}');
            });
            assert_eq!(
                validate_entry(&e),
                Err(LaunchSpecError::ForbiddenControlChar),
                "BEL in {label}"
            );
        }

        let mut e = entry("ok", "OK", LaunchKind::Exe, "notepad.exe");
        e.args.push("a\rb".into());
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::ForbiddenControlChar));

        let mut e = entry("ok", "OK", LaunchKind::Exe, "notepad.exe");
        e.working_dir = Some("C:\\Temp\u{0000}".into());
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::ForbiddenControlChar));

        let mut e = entry("ok", "OK", LaunchKind::Exe, "notepad.exe");
        e.hotkey = Some("Ctrl+\u{001b}".into());
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::ForbiddenControlChar));

        // C1 controls are rejected too.
        let e = entry("ok", "OK\u{0085}", LaunchKind::Exe, "notepad.exe");
        assert_eq!(validate_entry(&e), Err(LaunchSpecError::ForbiddenControlChar));
    }

    #[test]
    fn url_scheme_allowlist_is_enforced() {
        for (url, expected_scheme) in [
            ("file:///C:/Windows/System32/calc.exe", "file"),
            ("javascript:alert(1)", "javascript"),
            ("data:text/html,<h1>hi</h1>", "data"),
            ("ftp://example.com", "ftp"),
            ("ms-settings:display", "ms-settings"),
            ("custom+scheme://x", "custom+scheme"),
            (r"C:\Windows\notepad.exe", "c"),
            ("example.com", ""),
            ("//example.com/path", ""),
        ] {
            let e = entry("bad", "Bad", LaunchKind::Url, url);
            assert_eq!(
                validate_entry(&e),
                Err(LaunchSpecError::InvalidUrlScheme(expected_scheme.to_string())),
                "URL {url:?}"
            );
        }
        // Surrounding whitespace is ignored for scheme detection.
        let e = entry("ok", "OK", LaunchKind::Url, "  https://example.com  ");
        assert_eq!(validate_entry(&e), Ok(()));

        // The same targets are fine for non-URL kinds.
        let e = entry("ok", "OK", LaunchKind::Folder, "file:///C:/Temp");
        assert_eq!(validate_entry(&e), Ok(()));
    }

    #[test]
    fn error_display_and_std_error() {
        let errors = [
            LaunchSpecError::EmptyTitle,
            LaunchSpecError::EmptyTarget,
            LaunchSpecError::InvalidUrlScheme("file".into()),
            LaunchSpecError::InvalidUrlScheme(String::new()),
            LaunchSpecError::ForbiddenControlChar,
        ];
        for err in errors {
            let msg = err.to_string();
            assert!(!msg.is_empty());
            let _: &dyn std::error::Error = &err;
        }
        assert!(LaunchSpecError::InvalidUrlScheme("javascript".into()).to_string().contains("javascript"));
        assert!(LaunchSpecError::EmptyTitle.to_string().contains("title"));
        assert!(LaunchSpecError::EmptyTarget.to_string().contains("target"));
        assert!(LaunchSpecError::ForbiddenControlChar.to_string().contains("control"));
    }

    #[test]
    fn env_expansion_known_unknown_and_escaped() {
        let vars = |name: &str| -> Option<String> {
            match name {
                "USERPROFILE" => Some(r"C:\Users\demo".to_string()),
                "HOME" => Some("/home/demo".to_string()),
                "EMPTY" => Some(String::new()),
                "ProgramFiles(x86)" => Some(r"C:\Program Files (x86)".to_string()),
                "A" => Some("alpha".to_string()),
                "B" => Some("beta".to_string()),
                _ => None,
            }
        };

        assert_eq!(
            expand_env_vars(r"%USERPROFILE%\Downloads", vars),
            r"C:\Users\demo\Downloads"
        );
        assert_eq!(
            expand_env_vars("%HOME%/%USERPROFILE%", vars),
            r"/home/demo/C:\Users\demo"
        );
        assert_eq!(expand_env_vars("[%EMPTY%]", vars), "[]");
        assert_eq!(expand_env_vars("%A%%B%", vars), "alphabeta");
        assert_eq!(expand_env_vars("%A%-%B%", vars), "alpha-beta");
        assert_eq!(expand_env_vars("plain text", vars), "plain text");
        assert_eq!(expand_env_vars("", vars), "");
        assert_eq!(
            expand_env_vars("%ProgramFiles(x86)%\\App", vars),
            r"C:\Program Files (x86)\App"
        );
    }

    #[test]
    fn env_expansion_preserves_unknown_and_malformed() {
        let vars = |name: &str| -> Option<String> {
            match name {
                "KNOWN" => Some("yes".to_string()),
                _ => None,
            }
        };
        assert_eq!(expand_env_vars("%MISSING%", vars), "%MISSING%");
        assert_eq!(expand_env_vars("a %MISSING% b", vars), "a %MISSING% b");
        assert_eq!(expand_env_vars("%%", vars), "%");
        assert_eq!(expand_env_vars("100%%", vars), "100%");
        assert_eq!(expand_env_vars("%KNOWN%%%", vars), "yes%");
        assert_eq!(expand_env_vars("100% %KNOWN%", vars), "100% yes");
        assert_eq!(expand_env_vars("lone %", vars), "lone %");
        assert_eq!(expand_env_vars("%KNOWN", vars), "%KNOWN");
        assert_eq!(expand_env_vars("%%%KNOWN%", vars), "%yes");
        assert_eq!(expand_env_vars("%20https://x%20", vars), "%20https://x%20");
        assert_eq!(expand_env_vars("50% off %KNOWN%!", vars), "50% off yes!");
        // Non-ASCII text around tokens stays intact.
        assert_eq!(expand_env_vars("café %KNOWN% ✓", vars), "café yes ✓");
        assert_eq!(expand_env_vars("日本語%UNKNOWN%語", vars), "日本語%UNKNOWN%語");
        // Names must be ASCII; Unicode inside percent signs is left alone.
        assert_eq!(expand_env_vars("%ÜSER%", vars), "%ÜSER%");
    }

    #[test]
    fn env_expansion_is_single_pass_and_supports_empty_values() {
        let vars = |name: &str| -> Option<String> {
            match name {
                "A" => Some("%B%".to_string()),
                "B" => Some("expanded-too-far".to_string()),
                "EMPTY" => Some(String::new()),
                _ => None,
            }
        };
        assert_eq!(expand_env_vars("%A%", vars), "%B%");
        assert_eq!(expand_env_vars("%EMPTY%x", vars), "x");
        assert_eq!(expand_env_vars("%A%%B%", vars), "%B%expanded-too-far");
    }

    #[test]
    fn resolve_target_expands_only_target() {
        let mut e = entry("dl", "Downloads", LaunchKind::Folder, r"%USERPROFILE%\Downloads");
        e.args = vec!["%USERPROFILE%".into()];
        let lookup = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\demo".to_string());
        assert_eq!(resolve_target(&e, lookup), r"C:\Users\demo\Downloads");

        let url = entry("u", "Docs", LaunchKind::Url, "https://example.com/a%20b?x=%MISSING%");
        assert_eq!(
            resolve_target(&url, lookup),
            "https://example.com/a%20b?x=%MISSING%"
        );
        assert_eq!(resolve_target(&url, no_lookup), url.target);
    }

    #[test]
    fn fuzzy_scoring_subsequence_and_empty() {
        assert_eq!(fuzzy_score("", "anything"), Some(0));
        assert_eq!(fuzzy_score("", ""), Some(0));
        assert_eq!(fuzzy_score("abc", "abc"), Some(190));
        assert!(fuzzy_score("abc", "a_b_c").is_some());
        assert_eq!(fuzzy_score("abc", "ab"), None);
        assert_eq!(fuzzy_score("abcd", "abc"), None);
        assert_eq!(fuzzy_score("a", ""), None);
        assert_eq!(fuzzy_score("wtx", "Windows Terminal"), None);
        assert_eq!(fuzzy_score("xyz", "abc"), None);
        // Case-insensitive.
        assert_eq!(fuzzy_score("TERM", "Windows Terminal"), fuzzy_score("term", "Windows Terminal"));
        assert_eq!(fuzzy_score("NoTePaD", "NOTEPAD"), Some(302));
        assert_eq!(
            fuzzy_score("NoTePaD", "NOTEPAD"),
            fuzzy_score("notepad", "notepad")
        );
        assert!(fuzzy_score("é", "CAFÉ").is_some());
    }

    #[test]
    fn fuzzy_scoring_rewards_prefix_boundary_and_runs() {
        let exact = fuzzy_score("calc", "calc").unwrap();
        let prefix = fuzzy_score("calc", "calculator").unwrap();
        let boundary = fuzzy_score("calc", "re-calc").unwrap();
        let scattered = fuzzy_score("calc", "c-a-l-c").unwrap();
        let middle = fuzzy_score("alc", "xalculator").unwrap();
        let boundary_word = fuzzy_score("alc", "x-alc").unwrap();
        let run = fuzzy_score("term", "terminal").unwrap();
        let gapped = fuzzy_score("term", "t-e-r-m").unwrap();

        assert!(exact > prefix, "{exact} > {prefix}");
        assert!(prefix > boundary, "{prefix} > {boundary}");
        assert!(boundary > scattered, "{boundary} > {scattered}");
        assert!(boundary_word > middle, "{boundary_word} > {middle}");
        assert!(run > gapped, "{run} > {gapped}");
        assert!(fuzzy_score("term", "windows terminal").unwrap() > gapped);
        assert!(fuzzy_score("term", "windows terminal").unwrap() < run);
    }

    #[test]
    fn fuzzy_scoring_finds_best_alignment_not_just_leftmost() {
        // Greedy leftmost would match "at" inside "cat"; the boundary match in
        // "atomic" is worth more.
        let score = fuzzy_score("at", "cat atomic").unwrap();
        // "atomic": a (10 + boundary 14) + t (10 + consecutive 18) = 52.
        assert_eq!(score, 52);
        // Query one char at a boundary beats the same char mid-word.
        assert!(
            fuzzy_score("t", "x terminal").unwrap() > fuzzy_score("t", "xtail").unwrap()
        );
        // Start-of-string match gets the prefix bonus and beats a later word.
        assert!(
            fuzzy_score("win", "windows").unwrap() > fuzzy_score("win", "re-windows").unwrap()
        );
        // camelCase humps and acronym-to-word transitions count as boundaries.
        assert_eq!(
            fuzzy_score("tm", "TaskManager"),
            fuzzy_score("tm", "task manager")
        );
        assert!(fuzzy_score("tm", "TaskManager") > fuzzy_score("tm", "taskmanager"));
        assert!(fuzzy_score("p", "XMLParser") > fuzzy_score("p", "xmlparser"));
    }

    #[test]
    fn filter_entries_empty_query_returns_all_sorted_by_title() {
        let entries = default_entries();
        let results = filter_entries(&entries, "");
        assert_eq!(results.len(), entries.len());
        let titles: Vec<&str> = results.iter().map(|(_, e, _)| e.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Calculator",
                "Downloads",
                "Notepad",
                "rustyfiles docs",
                "Task Manager",
                "Windows Terminal",
            ]
        );
        let indices: Vec<usize> = results.iter().map(|(i, _, _)| *i).collect();
        assert_eq!(indices, vec![4, 2, 1, 5, 3, 0]);
        assert!(results.iter().all(|(_, _, s)| *s == 0));
    }

    #[test]
    fn filter_entries_matches_titles_and_targets() {
        let entries = default_entries();

        let calc = filter_entries(&entries, "calc");
        assert_eq!(calc.len(), 1);
        assert_eq!(calc[0].1.id, "calculator");
        assert!(calc[0].2 > 0);

        let term = filter_entries(&entries, "term");
        assert_eq!(term[0].1.id, "windows-terminal");
        assert!(term.iter().any(|(_, e, _)| e.id == "windows-terminal"));

        let wt = filter_entries(&entries, "wt");
        assert_eq!(wt[0].1.id, "windows-terminal");
        assert!(wt.iter().any(|(_, e, _)| e.id == "windows-terminal"));

        let rusty = filter_entries(&entries, "rusty");
        assert_eq!(rusty.len(), 1);
        assert_eq!(rusty[0].1.id, "rustyfiles-docs");

        let task = filter_entries(&entries, "task");
        assert_eq!(task[0].1.id, "task-manager");

        let none = filter_entries(&entries, "zzzzz");
        assert!(none.is_empty());

        // Target matching works even when the title does not contain the query.
        let custom = vec![
            entry("one", "Launch thing", LaunchKind::Exe, "notepad.exe"),
            entry("two", "Unrelated", LaunchKind::Folder, r"C:\Temp\notes"),
        ];
        let hits = filter_entries(&custom, "notepad");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, 0);
        assert_eq!(hits[0].1.id, "one");
        assert!(hits[0].2 > 0);
    }

    #[test]
    fn filter_entries_sorts_by_score_then_title() {
        let entries = vec![
            entry("b", "beta x", LaunchKind::Exe, "b.exe"),
            entry("a", "Alpha x", LaunchKind::Exe, "a.exe"),
            entry("c", "xylophone", LaunchKind::Exe, "x.exe"),
        ];
        // "xylophone" matches at the prefix and leads. "Alpha x" and "beta x"
        // tie (a single word-boundary hit each), so title order decides.
        let hits = filter_entries(&entries, "x");
        let ids: Vec<&str> = hits.iter().map(|(_, e, _)| e.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "a", "b"]);
        assert!(hits[0].2 > hits[1].2);
        assert_eq!(hits[1].2, hits[2].2);
        assert_eq!(hits[1].1.title, "Alpha x");
        assert_eq!(hits[2].1.title, "beta x");

        // Prefix match "calc" outranks a mid-word / boundary match.
        let entries = vec![
            entry("later", "Re-calc", LaunchKind::Exe, "x.exe"),
            entry("first", "Calculator", LaunchKind::Exe, "calc.exe"),
        ];
        let hits = filter_entries(&entries, "calc");
        assert_eq!(hits[0].1.id, "first");
        assert_eq!(hits[1].1.id, "later");
        assert!(hits[0].2 > hits[1].2);
    }

    #[test]
    fn filter_entries_tie_breaks_titles_case_insensitively() {
        let entries = vec![
            entry("z", "Zebra", LaunchKind::Exe, "z.exe"),
            entry("a", "apple", LaunchKind::Exe, "a.exe"),
            entry("m", "Mango", LaunchKind::Exe, "m.exe"),
        ];
        let hits = filter_entries(&entries, "");
        let titles: Vec<&str> = hits.iter().map(|(_, e, _)| e.title.as_str()).collect();
        assert_eq!(titles, vec!["apple", "Mango", "Zebra"]);
    }

    #[test]
    fn default_entries_are_curated_valid_and_portable() {
        let entries = default_entries();
        assert_eq!(entries.len(), 6);
        let targets: Vec<&str> = entries.iter().map(|e| e.target.as_str()).collect();
        assert_eq!(
            targets,
            vec![
                "wt.exe",
                "notepad.exe",
                r"%USERPROFILE%\Downloads",
                "taskmgr.exe",
                "calc.exe",
                "https://rustyfiles.com",
            ]
        );
        assert_eq!(entries[0].title, "Windows Terminal");
        assert_eq!(entries[1].title, "Notepad");
        assert_eq!(entries[2].title, "Downloads");
        assert_eq!(entries[3].title, "Task Manager");
        assert_eq!(entries[4].title, "Calculator");
        assert_eq!(entries[5].title, "rustyfiles docs");

        assert_eq!(entries[0].kind, LaunchKind::Exe);
        assert_eq!(entries[1].kind, LaunchKind::Exe);
        assert_eq!(entries[2].kind, LaunchKind::Folder);
        assert_eq!(entries[3].kind, LaunchKind::Exe);
        assert_eq!(entries[4].kind, LaunchKind::Exe);
        assert_eq!(entries[5].kind, LaunchKind::Url);

        let mut ids = std::collections::HashSet::new();
        for e in &entries {
            assert!(ids.insert(e.id.clone()), "duplicate id {}", e.id);
            assert!(!e.id.is_empty());
            assert!(e.args.is_empty());
            assert!(e.working_dir.is_none());
            assert!(e.hotkey.is_none());
            assert_eq!(validate_entry(e), Ok(()), "invalid starter {}", e.id);
            let lower = e.target.to_ascii_lowercase();
            assert!(!lower.contains("c:\\users\\"), "personal path leaked: {}", e.target);
            assert!(!lower.contains("youce"), "personal username leaked: {}", e.target);
        }
        // No hardcoded personal username in any field.
        for e in &entries {
            let all = format!(
                "{} {} {} {:?} {:?} {:?} {:?}",
                e.id, e.title, e.target, e.kind, e.args, e.working_dir, e.hotkey
            );
            assert!(!all.to_ascii_lowercase().contains("youce"));
        }
    }
}
