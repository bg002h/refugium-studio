//! What the running app held when a screen was copied: the state of its globals,
//! and every part with where it stood and what its bindings came to. A copy says
//! these where the source names the wallet's state, so that it looks like the
//! screen it was made from. A small reader of Slint expressions works out what
//! the app does not name by itself (a spacing, what a piece was given).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};
use serde::Deserialize;
use serde_json::Value;

use super::{BARE, Copier, ENUMS, Scope, ident_tokens, kids_of, quote};
use crate::slint_tree::Tree;

/// A part as the app reports it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SeenPart {
    /// Its address and the uses of pieces it is seen through, inner first.
    pub at: Vec<String>,
    /// Its row in each `for` around it, outer first.
    #[serde(default)]
    pub rows: Vec<usize>,
    /// Where it is in the window: left, top, width, height.
    #[serde(default)]
    pub rect: [f64; 4],
    /// What its bindings came to, as Slint source.
    #[serde(default)]
    pub set: serde_json::Map<String, Value>,
}

/// A value.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum V {
    /// A number and its unit.
    Num(f64, String),
    Str(String),
    Bool(bool),
    /// A colour, an enum value or a picture, as the source writes it.
    Raw(String),
    List(Vec<Option<V>>),
    Rec(HashMap<String, Option<V>>),
}

impl V {
    fn read(v: &Value) -> Option<V> {
        Some(match v {
            Value::String(s) => V::literal(s),
            Value::Array(a) => V::List(a.iter().map(V::read).collect()),
            Value::Object(o) => V::Rec(o.iter().map(|(k, v)| (norm(k), V::read(v))).collect()),
            _ => return None,
        })
    }

    /// One value as the source writes it.
    pub(super) fn literal(s: &str) -> V {
        if let Some(q) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return V::Str(unquote(q));
        }
        match s {
            "true" => return V::Bool(true),
            "false" => return V::Bool(false),
            _ => {}
        }
        let end = s
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(s.len());
        match s[..end].parse::<f64>() {
            Ok(n) => V::Num(n, s[end..].to_owned()),
            Err(_) => V::Raw(s.to_owned()),
        }
    }

    /// The value as the source writes it; None when a part of it is not known.
    pub(super) fn say(&self) -> Option<String> {
        Some(match self {
            V::Num(n, u) => {
                let n = (n * 1000.0).round() / 1000.0;
                format!("{}{u}", if n == 0.0 { 0.0 } else { n })
            }
            V::Str(s) => quote(s),
            V::Bool(b) => b.to_string(),
            // An enum of the wallet's own is not there in the copy.
            V::Raw(s) => {
                let of = s.split('.').next().unwrap_or("");
                let own = s.contains('.') && of.starts_with(char::is_uppercase);
                (!own || ENUMS.contains(&of)).then(|| s.clone())?
            }
            V::List(v) => {
                let v: Option<Vec<String>> =
                    v.iter().map(|v| v.as_ref().and_then(V::say)).collect();
                format!("[{}]", v?.join(", "))
            }
            V::Rec(m) => {
                // What is not known of it keeps its plain value; what is known
                // and can't be said does not.
                let v: Option<Vec<String>> = m
                    .iter()
                    .filter_map(|(k, v)| Some((k, v.as_ref()?)))
                    .map(|(k, v)| Some(format!("{k}: {}", v.say()?)))
                    .collect();
                let mut v = v?;
                v.sort();
                format!("{{ {} }}", v.join(", "))
            }
        })
    }

    /// Whether two values look the same.
    pub(super) fn like(&self, o: &V) -> bool {
        match (self, o) {
            (V::Num(a, _), V::Num(b, _)) => (a - b).abs() < 0.02,
            (V::Raw(a), V::Raw(b)) => {
                let end = |s: &str| s.rsplit('.').next().unwrap_or("").to_lowercase();
                a.eq_ignore_ascii_case(b) || (!a.starts_with(['#', '@']) && end(a) == end(b))
            }
            (a, b) => a == b,
        }
    }

    /// Whether two places are the same to the eye (the app's are in whole
    /// points of the display).
    pub(super) fn near(&self, o: &V) -> bool {
        matches!((self, o), (V::Num(a, _), V::Num(b, _)) if (a - b).abs() <= 1.0)
    }

    fn field(&self, name: &str) -> Option<V> {
        match self {
            V::Rec(m) => m.get(name)?.clone(),
            V::List(v) if name == "length" => Some(V::Num(v.len() as f64, String::new())),
            V::Str(s) if name == "is-empty" => Some(V::Bool(s.is_empty())),
            V::Str(s) if name == "character-count" => {
                Some(V::Num(s.chars().count() as f64, String::new()))
            }
            _ => None,
        }
    }

    fn walk(self, path: &[String]) -> Option<V> {
        path.iter().try_fold(self, |v, p| v.field(p))
    }

    fn truth(&self) -> Option<bool> {
        match self {
            V::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn num(&self) -> Option<(f64, &str)> {
        match self {
            V::Num(n, u) => Some((*n, u)),
            _ => None,
        }
    }
}

fn norm(s: &str) -> String {
    s.replace('_', "-")
}

fn unquote(s: &str) -> String {
    let mut o = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() {
        if x != '\\' {
            o.push(x);
            continue;
        }
        match c.next() {
            Some('n') => o.push('\n'),
            Some('u') => {
                let hex: String = c
                    .by_ref()
                    .skip_while(|&x| x == '{')
                    .take_while(|&x| x != '}')
                    .collect();
                if let Some(x) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    o.push(x);
                }
            }
            Some(x) => o.push(x),
            None => {}
        }
    }
    o
}

/// A part of the running app, by our elements.
pub(super) struct Part {
    /// The uses it is seen through, inner first (its own element left out).
    uses: Vec<usize>,
    rows: Vec<usize>,
    pub(super) rect: [f64; 4],
    pub(super) set: HashMap<String, V>,
}

/// One place an element was at: its rows, and the uses it is seen through.
type There = HashSet<(Vec<usize>, Vec<usize>)>;

pub(super) struct Held {
    state: HashMap<String, Option<V>>,
    parts: Vec<Part>,
    /// The parts that are an element, or stand for a use of a piece.
    own: HashMap<usize, Vec<(usize, usize)>>,
    /// Every element that had a part of it in the app.
    there: HashMap<usize, There>,
}

/// Whether what `have` is seen through can be the uses `want` (both inner
/// first), and how well. The app does not name a piece its compiler unfolded.
fn fit(t: &Tree, have: &[usize], want: &[usize]) -> Option<usize> {
    let mut n = 0;
    for w in want {
        let of = t.comp_of(*w);
        match have.iter().find(|h| t.comp_of(**h) == of) {
            Some(h) if h == w => n += 1,
            Some(_) => return None,
            None => {}
        }
    }
    Some(n)
}

impl Held {
    pub(super) fn new(t: &Tree, state: &Value, seen: &[SeenPart]) -> Option<Held> {
        if seen.is_empty() {
            return None;
        }
        let at: HashMap<String, usize> = (0..t.elems.len()).map(|e| (t.address(e), e)).collect();
        let mut h = Held {
            state: HashMap::new(),
            parts: vec![],
            own: HashMap::new(),
            there: HashMap::new(),
        };
        if let Value::Object(o) = state {
            h.state = o.iter().map(|(k, v)| (norm(k), V::read(v))).collect();
        }
        let mut last: HashMap<(Vec<usize>, Vec<usize>), usize> = HashMap::new();
        for s in seen {
            let chain: Vec<usize> = s.at.iter().filter_map(|a| at.get(a).copied()).collect();
            let Some(&e) = chain.first() else { continue };
            for (k, &x) in chain.iter().enumerate() {
                let mut up = Some(x);
                while let Some(u) = up {
                    let new = h
                        .there
                        .entry(u)
                        .or_default()
                        .insert((s.rows.clone(), chain[k + 1..].to_vec()));
                    if !new {
                        break;
                    }
                    up = t.elems[u].parent;
                }
            }
            let set = (s.set.iter()).filter_map(|(k, v)| Some((norm(k), V::read(v)?)));
            // What Slint puts around an element to clip or fade it is the
            // element too.
            let key = (chain.clone(), s.rows.clone());
            if let Some(&i) = last.get(&key) {
                h.parts[i].set.extend(set);
                continue;
            }
            let i = h.parts.len();
            last.insert(key, i);
            h.parts.push(Part {
                uses: chain[1..].to_vec(),
                rows: s.rows.clone(),
                rect: s.rect,
                set: set.collect(),
            });
            h.own.entry(e).or_default().push((i, 0));
            for (k, pair) in chain.windows(2).enumerate() {
                let root = t.comp_of(pair[1]).map(|c| t.comps[c].root);
                if root != Some(pair[0]) {
                    break;
                }
                h.own.entry(pair[1]).or_default().push((i, k + 1));
            }
            // A use of a piece is also the root of the piece.
            let mut use_of = t.comp_of(e);
            for _ in 0..20 {
                let Some(c) = use_of else { break };
                h.own.entry(t.comps[c].root).or_default().push((i, 0));
                use_of = t.comp_of(t.comps[c].root);
            }
        }
        Some(h)
    }

    /// The part that is `e`, seen through `uses` (outer first), in `rows` or
    /// around them.
    pub(super) fn part(&self, t: &Tree, e: usize, uses: &[usize], rows: &[usize]) -> Option<&Part> {
        let want: Vec<usize> = uses.iter().rev().copied().collect();
        let mut best: Option<((usize, usize), &Part)> = None;
        for &(i, skip) in self.own.get(&e)? {
            let p = &self.parts[i];
            if !rows.starts_with(&p.rows) {
                continue;
            }
            let Some(n) = fit(t, &p.uses[skip..], &want) else {
                continue;
            };
            let good = (p.rows.len(), n);
            if best.as_ref().is_none_or(|(b, _)| good > *b) {
                best = Some((good, p));
            }
        }
        best.map(|(_, p)| p)
    }

    fn places(&self, t: &Tree, e: usize, uses: &[usize], rows: &[usize]) -> Vec<&Vec<usize>> {
        let want: Vec<usize> = uses.iter().rev().copied().collect();
        self.there
            .get(&e)
            .into_iter()
            .flatten()
            .filter(|(r, u)| r.starts_with(rows) && fit(t, u, &want).is_some())
            .map(|(r, _)| r)
            .collect()
    }

    /// Whether the app had the element there.
    pub(super) fn there(&self, t: &Tree, e: usize, uses: &[usize], rows: &[usize]) -> bool {
        !self.places(t, e, uses, rows).is_empty()
    }

    /// The rows a `for` had there.
    pub(super) fn rows(&self, t: &Tree, e: usize, uses: &[usize], rows: &[usize]) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .places(t, e, uses, rows)
            .into_iter()
            .filter_map(|r| r.get(rows.len()).copied())
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Where an expression stands.
#[derive(Clone)]
pub(super) struct Here<'s> {
    pub(super) sc: &'s Scope,
    /// The element it is a binding of (`self`).
    pub(super) me: Option<usize>,
    /// Inside a global.
    global: Option<usize>,
    /// The arguments and `let` names of a function.
    local: HashMap<String, Option<V>>,
    deep: usize,
}

impl<'s> Here<'s> {
    pub(super) fn new(sc: &'s Scope, me: Option<usize>) -> Here<'s> {
        Here {
            sc,
            me,
            global: None,
            local: HashMap::new(),
            deep: 0,
        }
    }

    fn inner(&self) -> Option<Here<'s>> {
        (self.deep < 40).then(|| Here {
            deep: self.deep + 1,
            ..self.clone()
        })
    }
}

/// What a line of a function comes to.
enum Flow {
    Goes(Option<V>),
    Returns(Option<V>),
}

fn child(n: &SyntaxNode) -> Option<SyntaxNode> {
    n.children().next()
}

fn op(n: &SyntaxNode) -> Option<SyntaxKind> {
    n.children_with_tokens()
        .filter_map(|t| t.into_token())
        .map(|t| t.kind())
        .find(|k| !matches!(k, SyntaxKind::Whitespace | SyntaxKind::Comment))
}

impl Copier<'_> {
    /// What an expression came to in the app; None when Studio can't tell. It
    /// reads the parsed source; nothing of it is run.
    pub(super) fn value(&self, n: &SyntaxNode, at: &Here) -> Option<V> {
        let t = self.t;
        self.held.as_ref()?;
        let at = &at.inner()?;
        match n.kind() {
            SyntaxKind::BindingExpression | SyntaxKind::Expression => {
                if let Some(c) = child(n) {
                    return self.value(&c, at);
                }
                let tok = n
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !matches!(t.kind(), SyntaxKind::Whitespace | SyntaxKind::Comment))?;
                match tok.kind() {
                    SyntaxKind::StringLiteral | SyntaxKind::NumberLiteral => {
                        Some(V::literal(tok.text()))
                    }
                    SyntaxKind::ColorLiteral => Some(V::Raw(tok.text().to_owned())),
                    _ => None,
                }
            }
            SyntaxKind::QualifiedName => self.path(&ident_tokens(n), at),
            SyntaxKind::ConditionalExpression => {
                let v = kids_of(n);
                let yes = self.value(v.first()?, at)?.truth()?;
                self.value(v.get(if yes { 1 } else { 2 })?, at)
            }
            SyntaxKind::BinaryExpression => {
                let v = kids_of(n);
                let a = self.value(v.first()?, at);
                let o = op(n)?;
                match (o, a.as_ref().and_then(V::truth)) {
                    (SyntaxKind::AndAnd, Some(false)) => return Some(V::Bool(false)),
                    (SyntaxKind::OrOr, Some(true)) => return Some(V::Bool(true)),
                    (SyntaxKind::AndAnd | SyntaxKind::OrOr, _) => {
                        let b = self.value(v.get(1)?, at)?.truth()?;
                        return match (o, a, b) {
                            (_, Some(_), b) => Some(V::Bool(b)),
                            (SyntaxKind::AndAnd, None, false) => Some(V::Bool(false)),
                            (SyntaxKind::OrOr, None, true) => Some(V::Bool(true)),
                            _ => None,
                        };
                    }
                    _ => {}
                }
                binary(o, a?, self.value(v.get(1)?, at)?)
            }
            SyntaxKind::UnaryOpExpression => {
                let v = self.value(&child(n)?, at)?;
                match (op(n)?, v) {
                    (SyntaxKind::Bang, V::Bool(b)) => Some(V::Bool(!b)),
                    (SyntaxKind::Minus, V::Num(n, u)) => Some(V::Num(-n, u)),
                    (SyntaxKind::Plus, v @ V::Num(..)) => Some(v),
                    _ => None,
                }
            }
            SyntaxKind::MemberAccess => {
                let v = self.value(&child(n)?, at)?;
                v.field(ident_tokens(n).last()?)
            }
            SyntaxKind::IndexExpression => {
                let v = kids_of(n);
                let V::List(l) = self.value(v.first()?, at)? else {
                    return None;
                };
                let (i, _) = self.value(v.get(1)?, at)?.num().map(|(n, _)| (n, ()))?;
                l.into_iter().nth(i as usize)?
            }
            SyntaxKind::Array => Some(V::List(
                kids_of(n).iter().map(|c| self.value(c, at)).collect(),
            )),
            SyntaxKind::ObjectLiteral => Some(V::Rec(
                kids_of(n)
                    .iter()
                    .filter_map(|m| {
                        let name = ident_tokens(m).first()?.clone();
                        Some((name, child(m).and_then(|c| self.value(&c, at))))
                    })
                    .collect(),
            )),
            SyntaxKind::StringTemplate => {
                let mut out = String::new();
                for c in n.children_with_tokens() {
                    if let Some(tok) = c.as_token() {
                        if tok.kind() == SyntaxKind::StringLiteral {
                            let s = tok.text();
                            let s = s.strip_prefix(['"', '}']).unwrap_or(s);
                            let s = s.strip_suffix('"').or(s.strip_suffix("\\{")).unwrap_or(s);
                            out += &unquote(s);
                        }
                    } else if let Some(c) = c.as_node() {
                        out += &shown(&self.value(c, at)?)?;
                    }
                }
                Some(V::Str(out))
            }
            SyntaxKind::AtImageUrl => {
                let file = &t.elems[at.me.unwrap_or(t.comps[at.sc.comp].root)].file;
                self.image(n, file).map(V::Raw)
            }
            SyntaxKind::FunctionCallExpression => self.call(n, at),
            SyntaxKind::CodeBlock => match self.block(n, &mut at.clone()) {
                Flow::Goes(v) | Flow::Returns(v) => v,
            },
            _ => None,
        }
    }

    fn block(&self, n: &SyntaxNode, at: &mut Here) -> Flow {
        let mut last = None;
        for c in kids_of(n) {
            match c.kind() {
                SyntaxKind::LetStatement => {
                    let name = c
                        .child_node(SyntaxKind::DeclaredIdentifier)
                        .and_then(|d| ident_tokens(&d).first().cloned())
                        .unwrap_or_default();
                    let v = c
                        .child_node(SyntaxKind::Expression)
                        .and_then(|x| self.value(&x, at));
                    at.local.insert(name, v);
                }
                SyntaxKind::ReturnStatement => {
                    return Flow::Returns(child(&c).and_then(|x| self.value(&x, at)));
                }
                _ => match self.line(&c, at) {
                    Flow::Goes(v) => last = v,
                    r => return r,
                },
            }
        }
        Flow::Goes(last)
    }

    /// A line of a block: an `if` may return from inside.
    fn line(&self, n: &SyntaxNode, at: &mut Here) -> Flow {
        let inner = child(n);
        match inner {
            Some(c) if c.kind() == SyntaxKind::ConditionalExpression => {
                let v = kids_of(&c);
                let yes = v.first().and_then(|x| self.value(x, at)?.truth());
                match yes.and_then(|y| v.get(if y { 1 } else { 2 })) {
                    Some(b) => self.line(b, at),
                    // Which way it goes is not known, so nothing after it is.
                    None if yes.is_none() => Flow::Returns(None),
                    None => Flow::Goes(None),
                }
            }
            Some(c) if c.kind() == SyntaxKind::CodeBlock => self.block(&c, at),
            _ => Flow::Goes(self.value(n, at)),
        }
    }

    fn call(&self, n: &SyntaxNode, at: &Here) -> Option<V> {
        let v = kids_of(n);
        let ids = v
            .first()?
            .descendants()
            .find(|d| d.kind() == SyntaxKind::QualifiedName)
            .map(|q| ident_tokens(&q))?;
        // `(a.b).c(…)` is not one of the names below.
        if v[0]
            .descendants()
            .any(|d| d.kind() == SyntaxKind::MemberAccess)
        {
            return None;
        }
        let args: Vec<Option<V>> = v[1..].iter().map(|a| self.value(a, at)).collect();
        let name = ids.last()?.as_str();
        if ids.len() == 1 || ids[0] == "Math" {
            let got: Option<Vec<(f64, String)>> = args
                .iter()
                .map(|a| a.as_ref()?.num().map(|(n, u)| (n, u.to_owned())))
                .collect();
            if let Some(g) = got.filter(|g| !g.is_empty()) {
                let unit = g
                    .iter()
                    .map(|x| x.1.clone())
                    .find(|u| !u.is_empty())
                    .unwrap_or_default();
                let n = |i: usize| g.get(i).map_or(0.0, |x| x.0);
                let v = match name {
                    "min" => g.iter().map(|x| x.0).fold(f64::INFINITY, f64::min),
                    "max" => g.iter().map(|x| x.0).fold(f64::NEG_INFINITY, f64::max),
                    "abs" => n(0).abs(),
                    "round" => n(0).round(),
                    "ceil" => n(0).ceil(),
                    "floor" => n(0).floor(),
                    "sqrt" => n(0).sqrt(),
                    "sign" => n(0).signum(),
                    "pow" => n(0).powf(n(1)),
                    "mod" => n(0).rem_euclid(n(1)),
                    "clamp" => n(0).max(n(1)).min(n(2)),
                    _ => f64::NAN,
                };
                if !v.is_nan() {
                    return Some(V::Num(v, unit));
                }
            }
        }
        // A function of a global, or of the piece itself.
        let (owner, global) = match &ids[..] {
            [g, _] if self.globals.contains_key(g) => {
                let g = self.globals[g];
                (self.t.comps[g].root, Some(g))
            }
            [r, _] if r == "root" => (self.t.comps[at.sc.comp].root, at.global),
            [_] => match at.global {
                Some(g) => (self.t.comps[g].root, at.global),
                None => (self.t.comps[at.sc.comp].root, None),
            },
            _ => return None,
        };
        let (_, body) = self.t.elems[owner]
            .functions
            .iter()
            .find(|(n, _)| n == name)?;
        let names: Vec<String> = kids_of(&body.parent()?)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::ArgumentDeclaration)
            .filter_map(|k| {
                let d = k.child_node(SyntaxKind::DeclaredIdentifier)?;
                ident_tokens(&d).first().cloned()
            })
            .collect();
        let mut inside = at.inner()?;
        inside.me = Some(owner);
        inside.global = global;
        inside.local = names.into_iter().zip(args).collect();
        match self.block(body, &mut inside) {
            Flow::Goes(v) | Flow::Returns(v) => v,
        }
    }

    fn path(&self, ids: &[String], at: &Here) -> Option<V> {
        let first = ids.first()?.as_str();
        match first {
            "true" => return Some(V::Bool(true)),
            "false" => return Some(V::Bool(false)),
            _ => {}
        }
        if let Some(v) = at.local.get(first) {
            return v.clone()?.walk(&ids[1..]);
        }
        if at.global.is_none()
            && let Some((_, _, v)) =
                (self.vals.iter().rev()).find(|(c, n, _)| *c == at.sc.comp && n == first)
        {
            return v.clone()?.walk(&ids[1..]);
        }
        if let Some(&g) = self.globals.get(first) {
            return self.of_global(g, ids.get(1)?, at)?.walk(&ids[2..]);
        }
        if ENUMS.contains(&first) || (ids.len() == 2 && first.starts_with(char::is_uppercase)) {
            return Some(V::Raw(ids.join(".")));
        }
        if let Some(g) = at.global {
            let i = usize::from(first == "root" || first == "self");
            return self.of_global(g, ids.get(i)?, at)?.walk(&ids[i + 1..]);
        }
        if first == "root" {
            return self.of_root(at.sc, ids.get(1)?, at)?.walk(&ids[2..]);
        }
        let named = |x: &str| {
            let t = self.t;
            (0..t.elems.len())
                .find(|&e| t.elems[e].comp == at.sc.comp && t.elems[e].name.as_deref() == Some(x))
        };
        let e = match first {
            "self" => at.me,
            "parent" => at.me.and_then(|e| self.t.elems[e].parent),
            _ => named(first),
        };
        if let Some(e) = e {
            return self.of_elem(e, ids.get(1)?, at)?.walk(&ids[2..]);
        }
        // A bare name: one of its own properties, or of the piece's.
        if let Some(me) = at.me
            && let Some(v) = self.of_elem(me, first, at)
        {
            return v.walk(&ids[1..]);
        }
        if let Some(v) = self.of_root(at.sc, first, at) {
            return v.walk(&ids[1..]);
        }
        (ids.len() == 1 && BARE.contains(&first)).then(|| V::Raw(first.to_owned()))
    }

    fn of_global(&self, g: usize, prop: &str, at: &Here) -> Option<V> {
        let held = self.held.as_ref()?;
        let name = &self.t.comps[g].name;
        if let Some(Some(V::Rec(m))) = held.state.get(name)
            && let Some(v) = m.get(prop)
        {
            return v.clone();
        }
        // The compiler left it out: work it out from the source.
        let root = self.t.comps[g].root;
        let b = self.t.elems[root].binds.iter().find(|b| b.name == prop)?;
        let mut inside = at.inner()?;
        inside.global = Some(g);
        inside.me = Some(root);
        inside.local = HashMap::new();
        self.value(b.expr.as_ref()?, &inside)
    }

    /// Where a property of a piece is set from outside it: the use, or the use
    /// of the piece built on it, the outermost one.
    pub(super) fn bound(&self, sc: &Scope, prop: &str) -> Option<(usize, Rc<Scope>, SyntaxNode)> {
        let t = self.t;
        let mut best = None;
        let mut slot = sc.slot.clone();
        for _ in 0..20 {
            let Some(s) = slot else { break };
            let b = kids_of(&t.elems[s.elem].node)
                .into_iter()
                .filter(|n| n.kind() == SyntaxKind::Binding)
                .find(|n| ident_tokens(n).first().is_some_and(|i| i == prop))
                .and_then(|n| n.child_node(SyntaxKind::BindingExpression));
            if let Some(b) = b {
                best = Some((s.elem, s.scope.clone(), b));
            }
            // The root of a piece: its use may set it too.
            if t.elems[s.elem].parent.is_some() {
                break;
            }
            slot = s.scope.slot.clone();
        }
        best
    }

    /// A property of the piece `sc` unfolds.
    pub(super) fn of_root(&self, sc: &Scope, prop: &str, at: &Here) -> Option<V> {
        let root = self.t.comps[sc.comp].root;
        // Declared here or in what it is built on, and set where it is used.
        if let Some((u, outer, b)) = self.bound(sc, prop) {
            let mut there = Here::new(&outer, Some(u));
            there.deep = at.deep + 1;
            return self.value(&b, &there);
        }
        self.of_elem(root, prop, &{
            let mut h = Here::new(sc, Some(root));
            h.deep = at.deep + 1;
            h
        })
    }

    fn of_elem(&self, e: usize, prop: &str, at: &Here) -> Option<V> {
        let t = self.t;
        let held = self.held.as_ref()?;
        let part = held.part(t, e, &at.sc.uses, &self.rows);
        let side = match prop {
            "x" | "y" => None,
            "width" => Some(2),
            "height" => Some(3),
            _ => None,
        };
        if let Some(i) = side {
            return part.map(|p| V::Num(p.rect[i], "px".into()));
        }
        // What the app drew it with is surer than what the source says first.
        if let Some(v) = part.and_then(|p| p.set.get(prop)) {
            return Some(v.clone());
        }
        let b = t.elems[e].binds.iter().find(|b| b.name == prop);
        if let Some(b) = b {
            let mut inside = at.inner()?;
            inside.me = Some(e);
            inside.local = HashMap::new();
            return self.value(b.expr.as_ref()?, &inside);
        }
        // Declared with no value, or in the piece the element is a use of.
        if let Some(ty) = t.elems[e].props.get(prop) {
            return super::zero(ty).map(V::literal);
        }
        let c = t.comp_of(e)?;
        let inner = Scope {
            comp: c,
            top: false,
            names: HashMap::new(),
            params: HashMap::new(),
            uses: at.sc.uses.iter().copied().chain([e]).collect(),
            slot: None,
        };
        let root = t.comps[c].root;
        let mut h = Here::new(&inner, Some(root));
        h.deep = at.deep + 1;
        self.of_elem(root, prop, &h.inner()?)
    }
}

fn shown(v: &V) -> Option<String> {
    match v {
        V::Str(s) => Some(s.clone()),
        V::Num(n, u) if u.is_empty() => Some(format!("{n}")),
        _ => None,
    }
}

fn binary(o: SyntaxKind, a: V, b: V) -> Option<V> {
    use SyntaxKind as K;
    if matches!(o, K::EqualEqual | K::NotEqual) {
        return Some(V::Bool(a.like(&b) == (o == K::EqualEqual)));
    }
    if o == K::Plus
        && (matches!(a, V::Str(_)) || matches!(b, V::Str(_)))
        && let (Some(x), Some(y)) = (shown(&a), shown(&b))
    {
        return Some(V::Str(x + &y));
    }
    let ((x, u), (y, w)) = (a.num()?, b.num()?);
    // A percentage of something.
    let part = |n: f64, u: &str| if u == "%" { n / 100.0 } else { n };
    let unit = if u.is_empty() { w } else { u }.to_owned();
    Some(match o {
        K::Plus => V::Num(x + y, unit),
        K::Minus => V::Num(x - y, unit),
        K::Star => {
            let unit = [u, w].into_iter().find(|u| !u.is_empty() && *u != "%");
            V::Num(part(x, u) * part(y, w), unit.unwrap_or_default().to_owned())
        }
        K::Div if y != 0.0 => {
            let unit = if u == w { "" } else { u };
            V::Num(x / part(y, w), unit.to_owned())
        }
        K::LAngle => V::Bool(x < y),
        K::RAngle => V::Bool(x > y),
        K::LessEqual => V::Bool(x <= y),
        K::GreaterEqual => V::Bool(x >= y),
        _ => return None,
    })
}
