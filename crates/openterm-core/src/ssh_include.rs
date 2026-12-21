//! OpenSSH `Include` directives: pattern extraction, globbing and flattening into one config text.
//!
//! The caller fetches the included files (locally or over SFTP) and hands them over keyed by the
//! pattern as written; [`flatten_includes`] then splices them in place, which is exactly how
//! OpenSSH reads them.

use std::collections::HashMap;

use crate::ssh_config::split_key_value;

/// Included files nested deeper than this are dropped (OpenSSH itself stops at 16).
pub const MAX_INCLUDE_DEPTH: usize = 8;

/// One file an `Include` pattern expanded to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncludedFile {
    /// Absolute path the file was read from.
    pub path: String,
    pub text: String,
}

/// Arguments of every `Include` directive in `text`, in file order.
pub fn include_patterns(text: &str) -> Vec<String> {
    text.lines().filter_map(include_line_patterns).flatten().collect()
}

fn include_line_patterns(line: &str) -> Option<Vec<String>> {
    let (key, rest) = split_key_value(line)?;
    key.eq_ignore_ascii_case("include").then(|| split_args(rest))
}

fn split_args(rest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in rest.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Makes `path` absolute on a machine whose home directory is `home`: `~` and `%d` expand to
/// the home directory, relative paths hang off it, and `.`/`..`/`//` are folded.
pub fn expand_remote_path(path: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    let p = path.trim();
    let joined = if p == "~" || p == "%d" {
        home.to_owned()
    } else if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("%d/")) {
        format!("{home}/{rest}")
    } else if p.starts_with('/') {
        p.to_owned()
    } else {
        format!("{home}/{p}")
    };
    normalize_path(&joined)
}

/// Absolute form of an `Include` pattern. Unlike other paths, relative patterns are relative to
/// the `.ssh` directory, as in the user's own `~/.ssh/config`.
pub fn resolve_include_path(pattern: &str, home: &str) -> String {
    let p = pattern.trim();
    if p.starts_with('/') || p.starts_with('~') || p.starts_with("%d") {
        expand_remote_path(p, home)
    } else {
        expand_remote_path(&format!("~/.ssh/{p}"), home)
    }
}

fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// True when `s` holds a glob metacharacter (`*`, `?`, `[`).
pub fn has_glob_chars(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// Matches one path segment against a glob: `*`, `?`, and `[a-z]` / `[!a-z]` classes.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        let step = match p.get(pi) {
            Some('*') => {
                star = Some((pi, ni));
                pi += 1;
                continue;
            }
            Some('?') => Some(pi + 1),
            Some('[') => match class_match(&p, pi, n[ni]) {
                Some((true, next)) => Some(next),
                Some((false, _)) => None,
                None => (n[ni] == '[').then_some(pi + 1),
            },
            Some(&c) => (c == n[ni]).then_some(pi + 1),
            None => None,
        };
        if let Some(next) = step {
            pi = next;
            ni += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// Evaluates the `[...]` class starting at `p[open]` against `ch`; returns whether it matched
/// and where the pattern continues, or `None` when the class is never closed.
fn class_match(p: &[char], open: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = open + 1;
    let negate = matches!(p.get(i), Some('!' | '^'));
    if negate {
        i += 1;
    }
    let first = i;
    let mut matched = false;
    loop {
        let c = *p.get(i)?;
        if c == ']' && i > first {
            return Some((matched != negate, i + 1));
        }
        if p.get(i + 1) == Some(&'-') && p.get(i + 2).is_some_and(|&hi| hi != ']') {
            let hi = p[i + 2];
            matched |= (c..=hi).contains(&ch);
            i += 3;
        } else {
            matched |= c == ch;
            i += 1;
        }
    }
}

/// Splices the files of every `Include` directive into `text` in place.
///
/// `includes` maps a pattern, as written in a config, to the files it expanded to (in
/// OpenSSH's lexical order). `root_path` names `text`'s own file so a file that includes itself
/// is cut. Patterns without an entry are dropped.
pub fn flatten_includes(
    text: &str,
    root_path: &str,
    includes: &HashMap<String, Vec<IncludedFile>>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut stack = vec![root_path.to_owned()];
    flatten_into(text, includes, &mut stack, &mut out);
    out
}

fn flatten_into(
    text: &str,
    includes: &HashMap<String, Vec<IncludedFile>>,
    stack: &mut Vec<String>,
    out: &mut String,
) {
    for line in text.lines() {
        let Some(patterns) = include_line_patterns(line) else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        for file in patterns.iter().filter_map(|p| includes.get(p)).flatten() {
            if stack.len() > MAX_INCLUDE_DEPTH || stack.contains(&file.path) {
                continue;
            }
            stack.push(file.path.clone());
            flatten_into(&file.text, includes, stack, out);
            stack.pop();
        }
    }
}

#[cfg(test)]
#[path = "ssh_include_tests.rs"]
mod tests;
