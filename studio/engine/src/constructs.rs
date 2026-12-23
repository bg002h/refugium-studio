//! The constructs of a `.slint` file that are Warned in a Free file (SP-3.2,
//! C1 to C5), read as `scripts/studio-zone-check.sh` reads them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::zones::{Manifest, Zone};

/// The files of one side of a change, under the base commit's manifest. Every
/// `.slint` file of the UI folder is here, changed or not: a bridge may name a
/// struct of another file.
#[derive(Clone, Debug)]
pub struct Files {
    pub manifest: Arc<Manifest>,
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub kind: &'static str,
}

/// One file without its comments.
struct Scan {
    /// The text without `//` and `/* */` comments.
    clean: Vec<char>,
    /// The same with the inside of every string literal blanked.
    mask: Vec<char>,
    /// The inside of each literal, in `clean`.
    literals: Vec<(usize, usize)>,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A character of a Slint name.
fn name_char(c: char) -> bool {
    word(c) || c == '-'
}

fn starts(s: &[char], i: usize, what: &str) -> bool {
    what.chars()
        .enumerate()
        .all(|(n, c)| s.get(i + n) == Some(&c))
}

/// The index after the `/* */` comment opening at `i`; they nest.
fn block_comment_end(s: &[char], i: usize) -> usize {
    let (mut depth, mut j) = (0, i + 2);
    while j < s.len() {
        if starts(s, j, "*/") {
            j += 2;
            if depth == 0 {
                return j;
            }
            depth -= 1;
        } else if starts(s, j, "/*") {
            depth += 1;
            j += 2;
        } else {
            j += 1;
        }
    }
    s.len()
}

fn line_comment_end(s: &[char], i: usize) -> usize {
    (i..s.len())
        .find(|&j| s[j] == '\r' || s[j] == '\n')
        .unwrap_or(s.len())
}

/// The index of the quote closing the string whose body starts at `j`. Code
/// inside `\{ }` may hold strings and comments.
fn string_end(s: &[char], mut j: usize, comments: &mut Vec<(usize, usize)>) -> usize {
    while j < s.len() && s[j] != '"' {
        if !starts(s, j, "\\{") {
            j += if s[j] == '\\' { 2 } else { 1 };
            continue;
        }
        j += 2;
        let mut depth = 0;
        while j < s.len() && !(s[j] == '}' && depth == 0) {
            if s[j] == '"' {
                j = string_end(s, j + 1, comments) + 1;
            } else if starts(s, j, "//") || starts(s, j, "/*") {
                let k = if s[j + 1] == '/' {
                    line_comment_end(s, j)
                } else {
                    block_comment_end(s, j)
                };
                comments.push((j, k));
                j = k;
            } else {
                depth += match s[j] {
                    '{' => 1,
                    '}' => -1,
                    _ => 0,
                };
                j += 1;
            }
        }
        j += 1;
    }
    j.min(s.len())
}

fn scan(bytes: &[u8]) -> Scan {
    let s: Vec<char> = String::from_utf8_lossy(bytes).chars().collect();
    let mut out = Scan {
        clean: vec![],
        mask: vec![],
        literals: vec![],
    };
    let mut i = 0;
    while i < s.len() {
        if s[i] == '"' {
            let mut comments = vec![];
            let j = string_end(&s, i + 1, &mut comments);
            comments.sort_unstable();
            let (mut body, mut k) = (vec![], i + 1);
            for (a, b) in comments {
                body.extend_from_slice(s.get(k..a).unwrap_or_default());
                k = b;
            }
            body.extend_from_slice(s.get(k..j).unwrap_or_default());
            let closed = j < s.len();
            let at = out.clean.len() + 1;
            out.literals.push((at, at + body.len()));
            out.clean.push('"');
            out.mask.push('"');
            out.mask.extend(std::iter::repeat_n('\u{1}', body.len()));
            out.clean.extend(body);
            if closed {
                out.clean.push('"');
                out.mask.push('"');
            }
            i = if closed { j + 1 } else { s.len() };
        } else if starts(&s, i, "//") {
            i = line_comment_end(&s, i);
        } else if starts(&s, i, "/*") {
            i = block_comment_end(&s, i);
            if out.clean.last().is_some_and(|&c| name_char(c))
                && s.get(i).is_some_and(|&c| name_char(c))
            {
                out.clean.push(' ');
                out.mask.push(' ');
            }
        } else {
            out.clean.push(s[i]);
            out.mask.push(s[i]);
            i += 1;
        }
    }
    out
}

/// The index after the block whose `{` is at or after `i`.
fn block_end(mask: &[char], i: usize) -> usize {
    let mut depth = 0;
    for (j, &c) in mask.iter().enumerate().skip(i) {
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return j + 1;
            }
        }
    }
    mask.len()
}

fn skip_space(s: &[char], mut i: usize) -> usize {
    while s.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// Every `<keyword> <name> {`: where it starts, the name, and the `{`.
fn declarations(mask: &[char], keyword: &str) -> Vec<(usize, String, usize)> {
    let mut out = vec![];
    for i in 0..mask.len() {
        if !starts(mask, i, keyword) || (i > 0 && name_char(mask[i - 1])) {
            continue;
        }
        let after = i + keyword.len();
        let from = skip_space(mask, after);
        if from == after
            || !mask
                .get(from)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_')
        {
            continue;
        }
        let mut to = from;
        while mask.get(to).is_some_and(|&c| name_char(c)) {
            to += 1;
        }
        let brace = skip_space(mask, to);
        if mask.get(brace) == Some(&'{') {
            out.push((i, mask[from..to].iter().collect(), brace));
        }
    }
    out
}

/// The `global <Name>Bridge` blocks.
fn bridges(mask: &[char]) -> Vec<(usize, String, usize)> {
    let mut v = declarations(mask, "global");
    v.retain(|(_, n, _)| n.ends_with("Bridge") && n.len() > "Bridge".len());
    v
}

/// The text from `from` to `to` with each run of white space as one space.
fn folded(s: &[char], from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for &c in &s[from..to] {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(c);
    }
    if space {
        out.push(' ');
    }
    out
}

/// The inside of every `global <Name>Bridge` block of the UI folder.
fn bridge_text(f: &Files) -> String {
    let dir = format!("{}/", f.manifest.ui.dir);
    let mut out = String::new();
    for (path, bytes) in &f.files {
        if path.starts_with(&dir) && path.ends_with(".slint") {
            let s = scan(bytes);
            for (_, _, brace) in bridges(&s.mask) {
                let end = block_end(&s.mask, brace).saturating_sub(1).max(brace + 1);
                out.extend(&s.mask[brace + 1..end]);
                out.push('\n');
            }
        }
    }
    out
}

/// Whether `text` holds `name` as a whole Slint name.
fn names(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(i, m)| {
        !text[..i].chars().next_back().is_some_and(name_char)
            && !text[i + m.len()..].chars().next().is_some_and(name_char)
    })
}

/// C1: the `enum Route` block.
fn route(s: &Scan) -> Vec<String> {
    declarations(&s.mask, "enum")
        .into_iter()
        .find(|d| d.1 == "Route")
        .map_or_else(
            || vec![String::new()],
            |(at, _, brace)| vec![folded(&s.clean, at, block_end(&s.mask, brace))],
        )
}

/// C2: the bridge blocks and the structs a bridge names.
fn declared(s: &Scan, bridge_text: &str) -> Vec<String> {
    let structs = declarations(&s.mask, "struct")
        .into_iter()
        .filter(|d| names(bridge_text, &d.1));
    let mut out: Vec<String> = bridges(&s.mask)
        .into_iter()
        .chain(structs)
        .map(|(at, _, brace)| folded(&s.clean, at, block_end(&s.mask, brace)))
        .collect();
    out.sort();
    out
}

/// C3: every `<Name>Bridge.<member>` but `ShellBridge.navigate`.
fn members(s: &Scan) -> Vec<String> {
    let t = &s.clean;
    let mut out = vec![];
    let mut i = 0;
    while i < t.len() {
        if !name_char(t[i]) {
            i += 1;
            continue;
        }
        let from = i;
        while t.get(i).is_some_and(|&c| name_char(c)) {
            i += 1;
        }
        let name: String = t[from..i].iter().collect();
        if !name.ends_with("Bridge") || t.get(i) != Some(&'.') {
            continue;
        }
        let mut to = i + 1;
        while t
            .get(to)
            .is_some_and(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            to += 1;
        }
        if to == i + 1 {
            continue;
        }
        let token: String = t[from..to].iter().collect();
        if token != "ShellBridge.navigate" {
            out.push(token);
        }
        i = to;
    }
    out.sort();
    out
}

/// Whether `before` ends with `<call>(` and white space, `call` a whole name.
fn opens(before: &[char], call: &str, space_before_paren: bool) -> bool {
    let mut s: String = before.iter().collect::<String>().trim_end().to_owned();
    if !s.ends_with('(') {
        return false;
    }
    s.pop();
    if space_before_paren {
        s.truncate(s.trim_end().len());
    }
    s.strip_suffix(call)
        .is_some_and(|r| !r.chars().next_back().is_some_and(name_char))
}

/// Whether the next thing in `after` ends an argument.
fn ends_argument(after: &[char]) -> bool {
    matches!(
        after.iter().find(|c| !c.is_whitespace()),
        Some(',') | Some(')')
    )
}

fn window(s: &[char], from: usize, len: usize) -> &[char] {
    let from = from.min(s.len());
    &s[from..(from + len).min(s.len())]
}

/// C4: every `Route.<name>` that is not the first argument of a call that goes
/// there.
fn routes(s: &Scan) -> Vec<String> {
    let t = &s.clean;
    let mut out = vec![];
    for i in 0..t.len() {
        if !starts(t, i, "Route.") || (i > 0 && (name_char(t[i - 1]) || t[i - 1] == '.')) {
            continue;
        }
        let mut to = i + "Route.".len();
        while t.get(to).is_some_and(|&c| name_char(c)) {
            to += 1;
        }
        if to == i + "Route.".len() {
            continue;
        }
        let before = &s.mask[i.saturating_sub(80).min(s.mask.len())..i.min(s.mask.len())];
        let first_argument = ["navigate", "leave", "open"]
            .iter()
            .any(|c| opens(before, c, true))
            && ends_argument(window(&s.mask, to, 40));
        if !first_argument {
            out.push(t[i..to].iter().collect());
        }
    }
    out.sort();
    out
}

/// Whether the text of the statement before a literal makes it the path of an
/// `import`.
fn import_path(before: &[char]) -> bool {
    let s: String = before.iter().collect();
    let s = s.trim();
    let Some(rest) = s.strip_prefix("import") else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    !rest.starts_with(word)
        && rest
            .strip_suffix("from")
            .is_some_and(|r| !r.ends_with(word))
}

/// C5: the string literals, but import paths, `@image-url` arguments and the
/// screen of yours a button opens.
fn words(s: &Scan) -> Vec<String> {
    let mut out = vec![];
    for &(a, b) in &s.literals {
        let quote = a - 1;
        let statement = s.mask[..quote]
            .iter()
            .rposition(|&c| c == ';')
            .map_or(0, |i| i + 1);
        let before = &s.mask[quote.saturating_sub(40)..quote];
        let whole = ends_argument(window(&s.mask, b + 1, 40));
        if import_path(&s.mask[statement..quote])
            || (whole && opens(before, "@image-url", false))
            || (whole && opens(before, "YourScreens.open", false))
        {
            continue;
        }
        out.push(s.clean[a..b].iter().collect());
    }
    out.sort();
    out
}

/// What the construct of `kind` reads in the file at `path`.
fn extract(f: &Files, path: &str, kind: &str, bridge_text: &str) -> Vec<Vec<String>> {
    let Some(bytes) = f.files.get(path) else {
        return match kind {
            "route" => vec![vec![String::new()]],
            "bridge" => vec![vec![], vec![]],
            _ => vec![vec![]],
        };
    };
    let s = scan(bytes);
    match kind {
        "route" => vec![route(&s)],
        "bridge" => {
            let mut read = members(&s);
            let m = &f.manifest;
            if path
                .strip_prefix(&format!("{}/", m.ui.dir))
                .is_some_and(|p| m.in_yours(p))
            {
                // The wallet's typing guards come with a field; on a screen of
                // yours they are no wallet data.
                read.retain(|t| {
                    t.strip_prefix("RoundBridge.")
                        .is_none_or(|g| !m.funds.guard_callbacks.iter().any(|c| c == g))
                });
            }
            vec![declared(&s, bridge_text), read]
        }
        "router" => vec![routes(&s)],
        _ => vec![words(&s)],
    }
}

/// What the construct of `kind` reads in the file at `path` after the change,
/// as a record's `after` hashes it: compact JSON.
pub(crate) fn extraction(before: &Files, after: &Files, path: &str, kind: &str) -> Option<String> {
    let bridge_text = bridge_text(before) + &bridge_text(after);
    let read = extract(after, path, kind, &bridge_text);
    if kind == "bridge" {
        serde_json::to_string(&read).ok()
    } else {
        serde_json::to_string(read.first()?).ok()
    }
}

/// The Warned findings of the change from `before` to `after`, by path and in
/// it in the kinds' order: the whole-file Warned paths, and the constructs of
/// the Free `.slint` files. Never `hand`; a Core path is not a finding.
pub fn findings(before: &Files, after: &Files) -> Vec<Finding> {
    let m = &before.manifest;
    let dir = format!("{}/", m.ui.dir);
    let bridge_text = bridge_text(before) + &bridge_text(after);
    let paths: BTreeSet<&String> = before.files.keys().chain(after.files.keys()).collect();
    let mut out = vec![];
    for path in paths {
        if path.starts_with(".studio/") || before.files.get(path) == after.files.get(path) {
            continue;
        }
        let mut add = |kind| {
            out.push(Finding {
                path: path.clone(),
                kind,
            });
        };
        match m.zone_of(path) {
            Zone::Warned(kind) => add(kind),
            Zone::Free if path.starts_with(&dir) && path.ends_with(".slint") => {
                let funds = m.funds.files.iter().any(|f| m.ui_rel(f) == *path);
                for kind in ["route", "router", "bridge", "funds-words"] {
                    if (kind != "funds-words" || funds)
                        && extract(before, path, kind, &bridge_text)
                            != extract(after, path, kind, &bridge_text)
                    {
                        add(kind);
                    }
                }
            }
            _ => {}
        }
    }
    out
}
