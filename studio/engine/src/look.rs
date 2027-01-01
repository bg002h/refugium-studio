//! A look that touches a warning (the spec 7.1 and 7.2): rules 1 and 2,
//! by the two trees. A warning's parts are its text, each part around it up to
//! its box, and every button in that box with everything it is made of. What
//! each part's looks read, straight or through other values, is compared.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};

use crate::flags::{self, Val, Warning};
use crate::journal;
use crate::project::{Project, Result};
use crate::screens;
use crate::slint_tree::Tree;

const NAMES: [&str; 6] = [
    "color",
    "background",
    "colorize",
    "opacity",
    "primary",
    "alignment",
];
const STARTS: [&str; 13] = [
    "font-",
    "border-",
    "padding",
    "spacing",
    "letter-",
    "drop-shadow-",
    "horizontal-",
    "vertical-",
    "width",
    "height",
    "min-",
    "max-",
    "preferred-",
];

fn is_look(name: &str) -> bool {
    NAMES.contains(&name) || STARTS.iter().any(|s| name.starts_with(s))
}

/// A warning whose look an edit changes.
#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub words: String,
    /// The screens that show it, by name.
    pub screens: Vec<String>,
    /// The program fills in its words: `words` is what the source calls them.
    filled: bool,
    /// What the screen reads there, where that is known.
    read: Option<String>,
    /// The element that shows them and the uses around it, as they were.
    at: Vec<String>,
}

impl Hit {
    /// How a sentence names it: never a property name as if it were words.
    fn name(&self) -> String {
        match (&self.read, self.filled) {
            (Some(read), true) => format!("the warning “{read}”"),
            (None, true) => format!(
                "the warning line “{}” (the program fills in its words)",
                self.words
            ),
            (_, false) => format!("the warning “{}”", self.words),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Touched {
    pub warnings: Vec<Hit>,
    /// What a reason given for it covers, one line for each warning and screen.
    pub keys: Vec<String>,
    /// The screens that show one of them, each once, in the list's order.
    screens: Vec<String>,
    /// A button of a warning's box is hidden: no reason given before covers
    /// that.
    pub(crate) hid: bool,
}

impl Touched {
    /// The sentence of the question (T-70).
    pub fn sentence(&self) -> String {
        let name = self.warnings.first().map_or_else(String::new, Hit::name);
        let more = match self.warnings.len() {
            0 | 1 => String::new(),
            n => format!(" and {} more,", n - 1),
        };
        let on = self.screens.join(", ");
        format!("This changes the look of {name}{more} on {on}.")
    }

    /// Without the warnings whose words are among `lost`: what can no longer be
    /// read is asked about as that and nothing more. `None` when none is left.
    pub(crate) fn but(mut self, lost: &BTreeSet<&str>) -> Option<Touched> {
        self.warnings.retain(|w| !lost.contains(w.words.as_str()));
        self.keys
            .retain(|k| !lost.iter().any(|l| k.ends_with(&format!(": {l}"))));
        let left: BTreeSet<&String> = self.warnings.iter().flat_map(|w| &w.screens).collect();
        self.screens.retain(|s| left.contains(s));
        (!self.warnings.is_empty()).then_some(self)
    }
}

/// A warning of one tree, with where it is shown.
struct Shows {
    w: Warning,
    /// The screen's own element: no part of the warning is above it.
    top: usize,
    /// The screens that show it: id and name.
    on: Vec<(String, String)>,
    /// For a warning that stands on no screen's own element: the screens' own
    /// elements. Nothing inside one is a part of its box.
    keep_out: Rc<HashSet<usize>>,
}

/// Every warning of the screens that are watched: the wallet's own, the copies
/// of them and the variant screens, and what stands in the frame around them.
/// The second value is every screen's own element.
fn shown(p: &Project, t: &Tree) -> Result<(Vec<Shows>, Rc<HashSet<usize>>)> {
    let all = screens::list(p, t)?;
    let mut tops = HashSet::new();
    let mut watched = vec![];
    for s in all.iter().filter(|s| !s.address.is_empty()) {
        let e = t.find(&s.address)?;
        tops.insert(e);
        if !s.empty && (!s.yours || crate::drawn::is_copy(t, s)) {
            watched.push((e, (s.id.clone(), s.title.clone())));
        }
    }
    let mut out: Vec<Shows> = vec![];
    // A screen of yours is one by its file, too: the tree of an edit not yet
    // made can have a screen under a name the project does not know yet.
    let by_file = (t.comps.iter())
        .filter(|c| !c.is_global && c.name.ends_with("Screen") && t.base.in_yours(&c.file));
    tops.extend(by_file.map(|c| c.root));
    let none = Rc::new(HashSet::new());
    let mut add =
        |w: Warning, top: usize, on: &[(String, String)], keep_out: &Rc<HashSet<usize>>| {
            let same = (out.iter_mut()).find(|o| {
                let (a, b) = (&o.w.at, &w.at);
                a.ends_with(b) || b.ends_with(a)
            });
            match same {
                Some(o) => {
                    for s in on {
                        if !o.on.contains(s) {
                            o.on.push(s.clone());
                        }
                    }
                }
                None => out.push(Shows {
                    w,
                    top,
                    on: on.to_vec(),
                    keep_out: keep_out.clone(),
                }),
            }
        };
    for (e, on) in &watched {
        for w in flags::every_warning(t, *e) {
            add(w, *e, std::slice::from_ref(on), &none);
        }
    }
    let tops = Rc::new(tops);
    if let Some(app) = t.comp_named("AppWindow") {
        let root = t.comps[app].root;
        let every: Vec<(String, String)> = watched.iter().map(|w| w.1.clone()).collect();
        for w in flags::every_warning(t, root) {
            let on_a_screen = w.at.iter().any(|&x| {
                std::iter::successors(Some(x), |&x| t.elems[x].parent).any(|x| tops.contains(&x))
            });
            if !on_a_screen {
                add(w, root, &every, &tops);
            }
        }
    }
    Ok((out, tops))
}

/// Every warning the source of the watched screens holds, as the addresses of
/// the parts that show it and its words.
pub(crate) fn sources(p: &Project, t: &Tree) -> Result<Vec<(Vec<String>, String)>> {
    let (shows, _) = shown(p, t)?;
    let one = |s: Shows| (s.w.at.iter().map(|&x| t.address(x)).collect(), s.w.words);
    Ok(shows.into_iter().map(one).collect())
}

/// An element, seen through these uses of components.
type Part = (usize, Vec<usize>);

/// The element and the roots of the components it is a use of, down the line.
fn made_of(t: &Tree, e: usize) -> Vec<usize> {
    let mut out = vec![e];
    while out.len() < 12
        && let Some(c) = t.comp_of(out[out.len() - 1])
    {
        out.push(t.comps[c].root);
    }
    out
}

/// Whether a part has a ground or a border.
fn grounded(t: &Tree, e: usize) -> bool {
    made_of(t, e).into_iter().any(|x| {
        (t.elems[x].binds.iter()).any(|b| b.name == "background" || b.name.starts_with("border-"))
    })
}

/// The parts around a warning's text, from the one directly around it up to its
/// box, which is the last. None is above the screen's own element.
fn around(t: &Tree, s: &Shows) -> Vec<Part> {
    let Some((&text, env)) = s.w.at.split_last() else {
        return vec![];
    };
    let (mut e, mut env) = (text, env.to_vec());
    let mut out: Vec<Part> = vec![];
    while e != s.top {
        match t.elems[e].parent {
            // A component's root is one part with the use it is seen through.
            Some(p) if t.elems[p].parent.is_none() && !env.is_empty() => {
                e = env.pop().unwrap_or(p);
            }
            Some(p) => e = p,
            None => {
                let Some(u) = env.pop() else { break };
                e = u;
                continue;
            }
        }
        out.push((e, env.clone()));
        if grounded(t, e) {
            return out;
        }
    }
    out.truncate(1);
    out
}

/// The elements directly in a part: its own, and those of the components it is
/// a use of.
fn inside(t: &Tree, (e, env): &Part) -> Vec<Part> {
    let line = made_of(t, *e);
    let mut out = vec![];
    for (i, &x) in line.iter().enumerate() {
        let env = [env.as_slice(), &line[..i]].concat();
        out.extend(t.elems[x].children.iter().map(|&k| (k, env.clone())));
    }
    out
}

/// Every button in a box, with everything each is made of.
fn buttons(
    t: &Tree,
    around: Part,
    keep_out: &HashSet<usize>,
    is: &mut HashMap<usize, bool>,
) -> Vec<Part> {
    let mut out = vec![];
    let mut todo = vec![(around, false)];
    while let Some((part, of_button)) = todo.pop() {
        if part.1.len() > 12 {
            continue;
        }
        let of_button = of_button || *is.entry(part.0).or_insert_with(|| flags::button(t, part.0));
        let next = inside(t, &part);
        let next = next
            .into_iter()
            .filter(|n| !made_of(t, n.0).iter().any(|x| keep_out.contains(x)));
        todo.extend(next.map(|n| (n, of_button)));
        if of_button {
            out.push(part);
        }
    }
    out
}

/// The names in an expression, each with what follows it after dots.
fn chains(src: &str) -> Vec<Vec<String>> {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let mut out = vec![];
    for bare in src.split('"').step_by(2) {
        let mut before = ' ';
        let mut at = String::new();
        for c in bare.chars().chain([' ']) {
            if part(c) {
                at.push(c);
                continue;
            }
            let named = at.starts_with(|c: char| c.is_alphabetic() || c == '_');
            if named && !matches!(before, '#' | '@') {
                let names: Vec<String> = (at.split('.'))
                    .filter(|n| !n.is_empty())
                    .map(|n| n.replace('_', "-"))
                    .collect();
                out.push(names);
            }
            at.clear();
            before = c;
        }
    }
    out
}

/// The values of the members called `name` in a list or a record.
fn members(n: &SyntaxNode, name: &str, out: &mut Vec<String>) {
    let called = n.kind() == SyntaxKind::ObjectMember
        && (n.children_with_tokens().filter_map(|c| c.into_token()))
            .find(|t| t.kind() == SyntaxKind::Identifier)
            .is_some_and(|t| t.text().replace('_', "-") == name);
    if called {
        out.push(n.text().to_string());
        return;
    }
    for c in n.children() {
        members(&c, name, out);
    }
}

/// What a value reads, to the end of the chain: every definition with its text.
/// `field` is the field of a record that is asked for, where one is.
struct Reads<'a> {
    t: &'a Tree,
    seen: HashSet<(usize, String, Option<String>)>,
    /// In the order they are read, which tells two of one name apart.
    atoms: Vec<String>,
}

impl Reads<'_> {
    fn expression(&mut self, e: usize, env: &[usize], src: &str, field: Option<&str>) {
        for chain in chains(src) {
            self.name(e, env, &chain, field);
        }
    }

    fn name(&mut self, e: usize, env: &[usize], chain: &[String], field: Option<&str>) {
        let t = self.t;
        let root = t.comps[t.elems[e].comp].root;
        let Some(head) = chain.first().map(String::as_str) else {
            return;
        };
        let second = chain.get(1).map(String::as_str);
        // A property of the component, as its user gives it.
        let of_root = |name: &str| match env.split_last() {
            Some((&user, outer)) => flags::value(t, user, name, outer),
            None => flags::value(t, root, name, &[]),
        };
        let id = |x: &&usize| t.elems[**x].name.as_deref() == Some(head);
        let global = || {
            let c = t.resolve(&t.elems[e].file, head)?;
            t.comps[c].is_global.then(|| t.comps[c].root)
        };
        let found = if head == "root" || t.elems[root].name.as_deref() == Some(head) {
            second.map(|n| (of_root(n), n, 2))
        } else if head == "self" {
            second.map(|n| (flags::value(t, e, n, env), n, 2))
        } else if head == "parent" {
            (t.elems[e].parent)
                .zip(second)
                .map(|(p, n)| (flags::value(t, p, n, env), n, 2))
        } else if let Some(&x) = t.subtree(root).iter().find(id) {
            second.map(|n| (flags::value(t, x, n, env), n, 2))
        } else if let Some(g) = global() {
            second.map(|n| (flags::value(t, g, n, &[]), n, 2))
        } else {
            Some((
                flags::value(t, e, head, env).or_else(|| of_root(head)),
                head,
                1,
            ))
        };
        let Some((Some(v), name, used)) = found else {
            return;
        };
        let field = chain.get(used).map(String::as_str).or(field);
        self.value(&v, name, field);
    }

    fn value(&mut self, v: &Val, name: &str, field: Option<&str>) {
        let key = (v.e, name.to_owned(), field.map(str::to_owned));
        if !self.seen.insert(key) {
            return;
        }
        let mut text = vec![];
        if let (Some(f), Some(n)) = (field, &v.node) {
            members(n, f, &mut text);
        }
        if text.is_empty() {
            text.push(v.src.clone());
        }
        // Not where it is defined: a new name of a screen or a file is no look.
        self.atoms.push(format!(
            "{name}.{}={}",
            field.unwrap_or_default(),
            text.join("; ")
        ));
        for s in text {
            self.expression(v.e, &v.env, &s, field);
        }
    }
}

/// Every look of a part, with what it reads.
fn looks(t: &Tree, (e, env): &Part) -> Vec<String> {
    let names: BTreeSet<&str> = (made_of(t, *e).into_iter())
        .flat_map(|x| t.elems[x].binds.iter().map(|b| b.name.as_str()))
        .filter(|n| is_look(n))
        .collect();
    let mut out = vec![];
    for name in names {
        let Some(v) = flags::value(t, *e, name, env) else {
            continue;
        };
        let mut reads = Reads {
            t,
            seen: HashSet::new(),
            atoms: vec![],
        };
        reads.expression(v.e, &v.env, &v.src, None);
        out.push(format!("{name}: {} {}", v.src, reads.atoms.join(" ")));
    }
    out
}

/// What was worked out of one tree: many warnings share their boxes.
struct Looked<'a> {
    t: &'a Tree,
    parts: HashMap<Part, Rc<Vec<String>>>,
    boxes: HashMap<(Part, bool), Rc<Vec<Part>>>,
    buttons: HashMap<usize, bool>,
}

impl<'a> Looked<'a> {
    fn new(t: &'a Tree) -> Self {
        Looked {
            t,
            parts: HashMap::new(),
            boxes: HashMap::new(),
            buttons: HashMap::new(),
        }
    }

    fn part(&mut self, part: &Part) -> Rc<Vec<String>> {
        if let Some(known) = self.parts.get(part) {
            return known.clone();
        }
        let is = Rc::new(looks(self.t, part));
        self.parts.insert(part.clone(), is.clone());
        is
    }

    /// The looks of every part of a warning, each with its place in the
    /// warning, sorted.
    fn warning(&mut self, s: &Shows) -> Vec<String> {
        let t = self.t;
        let mut all: Vec<(&str, Part)> = vec![];
        if let Some((&text, env)) = s.w.at.split_last() {
            all.push(("text", (text, env.to_vec())));
        }
        let parts = around(t, s);
        if let Some(last) = parts.last() {
            let window = !s.keep_out.is_empty();
            let found = (self.boxes.entry((last.clone(), window))).or_insert_with(|| {
                Rc::new(buttons(t, last.clone(), &s.keep_out, &mut self.buttons))
            });
            all.extend(found.iter().map(|p| ("button", p.clone())));
        }
        all.extend(parts.into_iter().map(|p| ("around", p)));
        let mut out = vec![];
        for (role, part) in all {
            out.extend(self.part(&part).iter().map(|l| format!("{role} {l}")));
        }
        out.sort();
        out
    }

    /// The buttons of a warning's box that Studio hid, each itself or with a
    /// part around it. None of a warning that is hidden itself: that is asked
    /// about as that.
    fn hidden_buttons(&mut self, s: &Shows) -> usize {
        let t = self.t;
        let hid = |e: usize| {
            made_of(t, e)
                .into_iter()
                .any(|x| crate::ops::is_hidden(t, x))
        };
        let parts = around(t, s);
        let Some(last) = parts.last() else {
            return 0;
        };
        if s.w.at.last().is_some_and(|&x| hid(x)) || parts.iter().any(|p| hid(p.0)) {
            return 0;
        }
        let mut found = 0;
        let mut todo = vec![(last.clone(), false)];
        while let Some((part, above)) = todo.pop() {
            if part.1.len() > 12 {
                continue;
            }
            let gone = above || hid(part.0);
            let is = &mut self.buttons;
            if *is.entry(part.0).or_insert_with(|| flags::button(t, part.0)) {
                found += usize::from(gone);
                continue;
            }
            todo.extend(
                (inside(t, &part).into_iter())
                    .filter(|n| !made_of(t, n.0).iter().any(|x| s.keep_out.contains(x)))
                    .map(|n| (n, gone)),
            );
        }
        found
    }
}

/// The kind of the finding.
pub(crate) const KIND: &str = "warning-look";

/// What an edit that leaves `source` in the files has to say of this kind, and
/// the findings it names itself, `own`, with this one. A reason among
/// `records` for this `part` that covers every warning it touches holds for it.
/// `seen` are the warnings the edit itself saw on the screen; returned as a
/// record keeps them. A finding that names no warning is covered by no record.
pub(crate) fn asked(
    p: &Project,
    source: &journal::Files,
    moved: &dyn Fn(&str) -> Option<String>,
    records: &[crate::overrides::Record],
    part: &str,
    (seen, screen): (&[String], &[flags::Shown]),
    own: &mut Vec<(String, &'static str)>,
) -> Result<(Option<Touched>, Vec<String>)> {
    let over = (source.iter())
        .filter(|(f, _)| f.ends_with(".slint"))
        .filter_map(|(f, (_, after))| {
            let text = String::from_utf8_lossy(after.as_deref()?).into_owned();
            Some((f.clone(), text))
        })
        .collect();
    let mut found = touched(p, &Tree::load(p)?, &Tree::load_with(p, &over)?, moved)?;
    // The words of the screen name a line the program fills in; they are for
    // the question, and none that reads as a secret is repeated there.
    for hit in found.iter_mut().flat_map(|f| &mut f.warnings) {
        let there = |s: &&flags::Shown| hit.at.iter().all(|n| s.at.contains(n));
        hit.read = (screen.iter().find(there))
            .map(|s| s.text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty() && !crate::page::holds_new_secret(p, s));
    }
    let named = own.iter().any(|o| o.1 == KIND);
    if found.is_none() && !named {
        return Ok((None, vec![]));
    }
    let of_part: Vec<_> = (records.iter())
        .filter(|r| crate::overrides::of_part(r, KIND, &[part]))
        .collect();
    let seen: Vec<String> = seen
        .iter()
        .map(|w| format!("{}{w}", crate::overrides::SEEN))
        .collect();
    let touches = found.iter().flat_map(|f| &f.keys).chain(&seen);
    let keys: Vec<&String> = touches.collect();
    // All of none is no cover: a finding that names no warning is asked. A
    // button that is hidden is asked about whatever was said before.
    let hid = found.as_ref().is_some_and(|f| f.hid);
    let known = !hid && crate::overrides::names_all(&of_part, &keys);
    if known {
        own.retain(|o| o.1 != KIND);
        return Ok((None, vec![]));
    }
    if found.is_some() && !named {
        own.push((crate::drawn::path_of(source), KIND));
    }
    Ok((found, seen))
}

/// What the text of an element is bound to, seen through these uses.
fn says(t: &Tree, at: &[usize]) -> Option<String> {
    let (&text, env) = at.split_last()?;
    flags::value(t, text, "text", env).map(|v| v.src)
}

/// The warning `b` as `after` has it at the addresses `to`: its element is
/// still there and says what it said.
fn still(
    before: &Tree,
    after: &Tree,
    b: &Shows,
    to: &[String],
    moved: &dyn Fn(&str) -> Option<String>,
) -> Option<Shows> {
    let at: Vec<usize> = (to.iter().map(|a| after.find(a).ok())).collect::<Option<_>>()?;
    if says(before, &b.w.at) != says(after, &at) {
        return None;
    }
    let top = moved(&before.address(b.top)).and_then(|a| after.find(&a).ok());
    Some(Shows {
        top: top.or_else(|| at.first().copied())?,
        w: Warning { at, ..b.w.clone() },
        on: b.on.clone(),
        keep_out: b.keep_out.clone(),
    })
}

/// The warnings whose look differs between the source `before` and `after` an
/// edit; `moved` says where an address of `before` is now. A warning that is
/// gone, or says other words, is asked about as that. One whose element is
/// still there with the same words is compared, also when nothing makes it a
/// warning any more.
pub fn touched(
    p: &Project,
    before: &Tree,
    after: &Tree,
    moved: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Touched>> {
    let (was, _) = shown(p, before)?;
    let (is, tops) = shown(p, after)?;
    let at = |s: &Shows| -> Vec<String> { s.w.at.iter().map(|&x| after.address(x)).collect() };
    let now: BTreeMap<Vec<String>, &Shows> = is.iter().map(|s| (at(s), s)).collect();
    let mut hits = vec![];
    let mut hid = false;
    let mut keys = vec![];
    let mut on = BTreeSet::new();
    let (mut old, mut new) = (Looked::new(before), Looked::new(after));
    for b in &was {
        // `None`: the edit takes the element away, which asks as that.
        let to: Option<Vec<String>> = (b.w.at.iter())
            .map(|&x| moved(&before.address(x)))
            .collect();
        let Some(to) = to else {
            continue;
        };
        // At its place as a warning; else its element, whatever it counts as
        // now. A place with no element says nothing: its own address is read,
        // and the same warning elsewhere.
        let there = now.get(&to).copied().filter(|a| a.w.words == b.w.words);
        let lost = to.iter().any(|a| after.find(a).is_err());
        let own: Vec<String> = (b.w.at.iter()).map(|&x| before.address(x)).collect();
        let kept = match there {
            Some(_) => None,
            None => still(before, after, b, if lost { &own } else { &to }, moved).map(|mut k| {
                if !b.keep_out.is_empty() {
                    k.keep_out = tops.clone();
                }
                k
            }),
        };
        let other = || {
            let same = |a: &&Shows| a.w.words == b.w.words && a.w.why == b.w.why;
            lost.then(|| is.iter().find(same)).flatten()
        };
        let Some(a) = there.or(kept.as_ref()).or_else(other) else {
            continue;
        };
        // A button of its box that goes out of sight asks, however it is hidden.
        let hides = new.hidden_buttons(a) > old.hidden_buttons(b);
        if !hides && old.warning(b) == new.warning(a) {
            continue;
        }
        hid |= hides;
        let words = flags::plain(&a.w.words);
        keys.extend(a.on.iter().map(|s| format!("{}: {words}", s.0)));
        on.extend(a.on.iter().map(|s| s.0.clone()));
        hits.push(Hit {
            filled: a.w.words.starts_with('{')
                && a.w.words.matches('{').count() == 1
                && a.w.words.ends_with('}'),
            read: None,
            at: (b.w.at.iter()).map(|&x| before.address(x)).collect(),
            words,
            screens: a.on.iter().map(|s| s.1.clone()).collect(),
        });
    }
    if hits.is_empty() {
        return Ok(None);
    }
    let mut screens: Vec<String> = vec![];
    for s in screens::list(p, after)? {
        if on.contains(&s.id) && !screens.contains(&s.title) {
            screens.push(s.title);
        }
    }
    Ok(Some(Touched {
        warnings: hits,
        keys,
        screens,
        hid,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A warning is left to the question of what is covered only when that
    /// question names it: an empty list leaves none out.
    #[test]
    fn only_a_warning_named_as_lost_is_left_to_covered() {
        let hit = |words: &str| Hit {
            words: words.into(),
            screens: vec!["A".into()],
            ..Hit::default()
        };
        let both = Touched {
            warnings: vec![hit("one"), hit("two")],
            keys: vec!["a: one".into(), "a: two".into()],
            screens: vec!["A".into()],
            hid: false,
        };
        let kept = both.clone().but(&BTreeSet::new()).expect("nothing is lost");
        assert_eq!((kept.warnings.len(), kept.keys.len()), (2, 2));
        let kept = both.clone().but(&BTreeSet::from(["one"])).expect("one is");
        assert_eq!(kept.keys, ["a: two"]);
        assert!(both.but(&BTreeSet::from(["one", "two"])).is_none());
    }
}
