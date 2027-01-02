//! Words with filled-in values. A text is shown to the holder as plain words with
//! `{name}` where the app fills a value in; the words change, the values stay.

use std::ops::Range;

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};

use crate::project::{Result, err};
use crate::slint_tree::trimmed;

/// A piece of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Words(String),
    /// A filled-in value: the name shown, and its source.
    Value {
        name: String,
        source: String,
    },
}

/// A text found in source.
#[derive(Clone, Debug)]
pub struct Template {
    pub parts: Vec<Part>,
}

impl Template {
    pub fn new(parts: Vec<Part>) -> Template {
        let mut out: Vec<Part> = vec![];
        for p in parts {
            match (out.last_mut(), p) {
                (Some(Part::Words(a)), Part::Words(b)) => a.push_str(&b),
                (_, p) => out.push(p),
            }
        }
        // Two values with one name get a number, so each is told apart.
        let mut seen: Vec<(String, String)> = vec![];
        for p in &mut out {
            if let Part::Value { name, source } = p {
                let base = name.clone();
                let mut n = 1;
                while seen.iter().any(|(a, s)| a == name && s != source) {
                    n += 1;
                    *name = format!("{base} {n}");
                }
                seen.push((name.clone(), source.clone()));
            }
        }
        Template { parts: out }
    }

    pub fn has_words(&self) -> bool {
        self.parts
            .iter()
            .any(|p| matches!(p, Part::Words(w) if w.chars().any(char::is_alphanumeric)))
    }

    /// The text as the holder sees and edits it.
    pub fn shown(&self) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Words(w) => w.clone(),
                Part::Value { name, .. } => format!("{{{name}}}"),
            })
            .collect()
    }

    pub fn values(&self) -> Vec<(&str, &str)> {
        self.parts
            .iter()
            .filter_map(|p| match p {
                Part::Value { name, source } => Some((name.as_str(), source.as_str())),
                Part::Words(_) => None,
            })
            .collect()
    }

    /// Read an edited text back. Every filled-in value must still be there,
    /// exactly as often as before; nothing else in braces is a value.
    pub fn edited(&self, new: &str) -> Result<Template> {
        let vals = self.values();
        let mut parts = vec![];
        let mut rest = new;
        let mut words = String::new();
        'next: while !rest.is_empty() {
            if rest.starts_with('{') {
                for (name, source) in &vals {
                    if let Some(r) = rest[1..]
                        .strip_prefix(name)
                        .and_then(|r| r.strip_prefix('}'))
                    {
                        parts.push(Part::Words(std::mem::take(&mut words)));
                        parts.push(Part::Value {
                            name: (*name).into(),
                            source: (*source).into(),
                        });
                        rest = r;
                        continue 'next;
                    }
                }
            }
            let c = rest.chars().next().unwrap_or(' ');
            words.push(c);
            rest = &rest[c.len_utf8()..];
        }
        parts.push(Part::Words(words));
        parts.retain(|p| !matches!(p, Part::Words(w) if w.is_empty()));
        for (name, _) in &vals {
            let count = |ps: &[Part]| {
                ps.iter()
                    .filter(|p| matches!(p, Part::Value { name: n, .. } if n == name))
                    .count()
            };
            let (had, has) = (count(&self.parts), count(&parts));
            if had != has {
                return err(format!(
                    "The app fills in {{{name}}} here, so it has to stay in the text{}. Nothing was changed.",
                    if has > had { " exactly once" } else { "" }
                ));
            }
        }
        Ok(Template { parts })
    }

    /// Does this text, with its values filled in, read as `shown`?
    pub fn matches(&self, shown: &str) -> bool {
        fn go(parts: &[Part], s: &str) -> bool {
            match parts {
                [] => s.is_empty(),
                [Part::Words(w), rest @ ..] => {
                    s.strip_prefix(w.as_str()).is_some_and(|s| go(rest, s))
                }
                [Part::Value { .. }] => true,
                [Part::Value { .. }, rest @ ..] => s
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain([s.len()])
                    .any(|i| go(rest, &s[i..])),
            }
        }
        go(&self.parts, shown)
    }

    /// How many letters of `shown` are this text's own words.
    pub fn weight(&self) -> usize {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Words(w) => w.chars().filter(|c| c.is_alphanumeric()).count(),
                Part::Value { .. } => 0,
            })
            .sum()
    }
}

/// `"…"` with Slint's escapes.
pub fn slint_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A template as a Slint expression.
pub fn slint_expr(t: &Template) -> String {
    if t.parts.is_empty() {
        return "\"\"".into();
    }
    let mut out: Vec<String> = t
        .parts
        .iter()
        .map(|p| match p {
            Part::Words(w) => slint_quote(w),
            Part::Value { source, .. } => {
                let simple = source
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.()".contains(c));
                if simple || (source.starts_with('(') && source.ends_with(')')) {
                    source.clone()
                } else {
                    format!("({source})")
                }
            }
        })
        .collect();
    // A text stays a text: a leading value that is a number needs a string
    // before it to add to.
    if matches!(t.parts.first(), Some(Part::Value { .. })) && out.len() > 1 {
        out.insert(0, "\"\"".into());
    }
    out.join(" + ")
}

/// A text in a Slint expression: where it is and what it says.
#[derive(Clone, Debug)]
pub struct SlintText {
    pub range: Range<usize>,
    pub template: Template,
    /// `when <condition>` for one branch of a choice, else empty.
    pub when: String,
}

fn name_of(source: &str) -> String {
    let id: String = source
        .trim_end_matches(')')
        .trim_end_matches('(')
        .rsplit(['.', ' ', '(', '"', ':'])
        .find(|s| s.chars().any(char::is_alphabetic))
        .unwrap_or("value")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if id.is_empty() {
        "value".into()
    } else {
        id.replace(['-', '_'], " ")
    }
}

fn unwrap_parens(e: &SyntaxNode) -> SyntaxNode {
    let mut e = e.clone();
    loop {
        let mut kids = e.children();
        match (kids.next(), kids.next()) {
            (Some(k), None) if k.kind() == SyntaxKind::Expression => e = k,
            _ => return e,
        }
    }
}

fn literal(e: &SyntaxNode) -> Option<String> {
    if e.children().next().is_some() {
        return None;
    }
    let t = e
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .find(|t| t.kind() == SyntaxKind::StringLiteral)?;
    i_slint_compiler::literals::unescape_string(t.text()).map(|s| s.to_string())
}

/// Pieces of a text expression, or None when it holds no words.
fn parts(e: &SyntaxNode) -> Option<Vec<Part>> {
    let e = unwrap_parens(e);
    if let Some(s) = literal(&e) {
        return Some(vec![Part::Words(s)]);
    }
    if let Some(b) = e.child_node(SyntaxKind::BinaryExpression) {
        let plus = b
            .children_with_tokens()
            .filter_map(|t| t.into_token())
            .any(|t| t.kind() == SyntaxKind::Plus);
        let sides: Vec<SyntaxNode> = b
            .children()
            .filter(|c| c.kind() == SyntaxKind::Expression)
            .collect();
        if plus && sides.len() == 2 {
            let (l, r) = (parts(&sides[0]), parts(&sides[1]));
            if l.is_none() && r.is_none() {
                return None;
            }
            let mut out = l.unwrap_or_else(|| vec![value(&sides[0])]);
            out.extend(r.unwrap_or_else(|| vec![value(&sides[1])]));
            return Some(out);
        }
    }
    if let Some(t) = e.child_node(SyntaxKind::StringTemplate) {
        let mut out = vec![];
        for c in t.children_with_tokens() {
            match c {
                i_slint_compiler::parser::NodeOrToken::Node(n)
                    if n.kind() == SyntaxKind::Expression =>
                {
                    out.push(value(&n));
                }
                i_slint_compiler::parser::NodeOrToken::Token(t)
                    if t.kind() == SyntaxKind::StringLiteral =>
                {
                    let raw = t.text().trim_start_matches(['"', '}']);
                    let raw = raw
                        .strip_suffix("\\{")
                        .or(raw.strip_suffix('"'))
                        .unwrap_or(raw);
                    let s = i_slint_compiler::literals::unescape_string(&format!("\"{raw}\""))?;
                    out.push(Part::Words(s.to_string()));
                }
                _ => {}
            }
        }
        return Some(out);
    }
    None
}

fn value(e: &SyntaxNode) -> Part {
    let e = unwrap_parens(e);
    let source = e.text().to_string().trim().to_owned();
    Part::Value {
        name: name_of(&source),
        source,
    }
}

/// Every text in an expression, each branch of a choice on its own.
pub fn in_expression(e: &SyntaxNode) -> Vec<SlintText> {
    let mut out = vec![];
    collect(e, "", &mut out);
    out
}

fn collect(e: &SyntaxNode, when: &str, out: &mut Vec<SlintText>) {
    if let Some(p) = parts(e) {
        let template = Template::new(p);
        if template.has_words() {
            out.push(SlintText {
                range: trimmed(e),
                template,
                when: when.into(),
            });
        }
    }
    let inner = unwrap_parens(e);
    if let Some(c) = inner.child_node(SyntaxKind::ConditionalExpression) {
        let x: Vec<SyntaxNode> = c
            .children()
            .filter(|c| c.kind() == SyntaxKind::Expression)
            .collect();
        if let [cond, a, b] = &x[..] {
            let cond = cond.text().to_string().trim().to_owned();
            collect(a, &format!("when {cond}"), out);
            collect(b, &format!("when not {cond}"), out);
        }
        return;
    }
    // Words inside a filled-in value (a choice in the middle of a sentence).
    if let Some(b) = inner.child_node(SyntaxKind::BinaryExpression) {
        for s in b.children().filter(|c| c.kind() == SyntaxKind::Expression) {
            if unwrap_parens(&s)
                .child_node(SyntaxKind::ConditionalExpression)
                .is_some()
                || unwrap_parens(&s)
                    .child_node(SyntaxKind::BinaryExpression)
                    .is_some()
            {
                let before = out.len();
                collect(&s, when, out);
                // A part of the same sentence is not a text of its own.
                if parts(&s).is_some() {
                    let r = trimmed(&s);
                    out.retain(|t| t.range != r);
                    let _ = before;
                }
            }
        }
    }
}
