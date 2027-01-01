//! What Studio warns about without blocking: a button that did work now only
//! opens a screen, or a warning is hidden or reworded.

use serde::{Deserialize, Serialize};

use crate::slint_tree::Tree;
use crate::texts;

/// Where a flag's second, small line starts: the program code it speaks of.
pub const CODE_LINE: &str = "\nProgram code: ";

/// One thing to look at before a version is taken over into the product.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    /// `button`, `warning-hidden` or `warning-words`.
    pub kind: String,
    pub address: String,
    pub text: String,
}

/// A holder's remark on an element or a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub address: String,
    pub text: String,
}

/// Names in the source that say a text is a warning, a refusal or an error.
const NAMES: [&str; 14] = [
    "warn", "refus", "error", "danger", "problem", "caution", "alert", "fail", "blocked",
    "invalid", "mismatch", "unsafe", "risk", "too-late",
];
/// Words and phrases that read as a warning, matched from the start of a word.
const WORDS: [&str; 35] = [
    "warning:",
    "do not ",
    "don't ",
    "don’t ",
    "cannot",
    "can't ",
    "can’t ",
    "refuse",
    "lost",
    "lose ",
    "loses ",
    "wrong",
    "danger",
    "careful",
    "stop ",
    "failed",
    "could not ",
    "was not ",
    "were not ",
    "did not ",
    "not safe",
    "not saved",
    "unsafe",
    "at risk",
    "steal",
    "stolen",
    "forever",
    "forgetting",
    "forget ",
    "anyone ",
    "before then",
    "too late",
    "no way back",
    "has no ",
    "amounts only",
];

/// Whether words read as a warning, a refusal or an error.
pub fn warns(s: &str) -> bool {
    let s = format!("{} ", s.to_lowercase().replace('\n', " "));
    let starts = |w: &&str| {
        s.match_indices(*w).any(|(i, _)| {
            s[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
        })
    };
    // "Never do this" warns; "it never shows" tells.
    // Small print that says where a thing is kept, and that it is never on a
    // plate or in a place, tells; a "Never" that says more still warns.
    let kept = ["kept ", "stored ", "saved "]
        .iter()
        .any(|k| s.starts_with(k));
    let rests = s
        .strip_prefix("never ")
        .into_iter()
        .chain(s.split(". never ").skip(1))
        .chain(s.split(": never ").skip(1));
    let never = rests
        .into_iter()
        .any(|r| !(kept && (r.starts_with("on ") || r.starts_with("in "))));
    never || WORDS.iter().any(starts)
}

/// Whether the wallet's own source (not a screen of yours) has these words.
pub fn wallet_says(t: &Tree, words: &str) -> bool {
    let q = texts::slint_quote(words);
    t.files
        .iter()
        .any(|(f, x)| !t.base.in_yours(f) && x.text.contains(&q))
}

/// Whether words shown by element `e` read as a warning there: on a screen of
/// yours only the wallet's own words do.
pub fn warns_at(t: &Tree, e: usize, words: &str) -> bool {
    warns(words) && (!crate::yours::on_yours(t, e) || wallet_says(t, words))
}

/// The names in an expression, without what stands in quotes.
fn idents(src: &str) -> Vec<String> {
    src.split('"')
        .step_by(2)
        .flat_map(|s| s.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_'))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase().replace('_', "-"))
        .collect()
}

fn named(src: &str) -> Option<String> {
    idents(src)
        .into_iter()
        .find(|i| NAMES.iter().any(|n| i.contains(n)))
}

/// Whether a condition holds just when there is something to warn about.
fn when_named(cond: &str) -> bool {
    cond.split("&&").flat_map(|c| c.split("||")).any(|c| {
        let c = c.trim().trim_start_matches('(');
        !c.starts_with('!') && !c.contains("== \"\"") && named(c).is_some()
    })
}

/// Words the running app shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// The addresses of the elements that show them, when known.
    #[serde(default)]
    pub at: Vec<String>,
    pub text: String,
    /// Whether they are drawn in the warning colour now, when known.
    #[serde(default)]
    pub amber: Option<bool>,
}

impl From<&str> for Shown {
    fn from(s: &str) -> Shown {
        Shown {
            at: vec![],
            text: s.to_owned(),
            amber: None,
        }
    }
}

/// A value as written, and the uses of components it is seen through.
pub(crate) struct Val {
    pub(crate) e: usize,
    pub(crate) src: String,
    pub(crate) node: Option<i_slint_compiler::parser::SyntaxNode>,
    pub(crate) env: Vec<usize>,
}

/// The value an element has for `name`: its own, or its component's.
pub(crate) fn value(t: &Tree, mut e: usize, name: &str, env: &[usize]) -> Option<Val> {
    let mut env = env.to_vec();
    for _ in 0..12 {
        let el = &t.elems[e];
        if let Some(b) = el.binds.iter().find(|b| b.name == name) {
            return Some(Val {
                e,
                src: t.text(&el.file, &b.value).trim().to_owned(),
                node: b.expr.clone(),
                env,
            });
        }
        env.push(e);
        e = t.comps[t.comp_of(e)?].root;
    }
    None
}

/// A value and what it stands for, step by step: `root.text` is what the user
/// of the component gave.
fn steps(t: &Tree, v: Val) -> Vec<Val> {
    let mut out = vec![v];
    for _ in 0..12 {
        let Some(v) = out.last() else { break };
        let root = t.comps[t.elems[v.e].comp].root;
        let Some((who, prop)) = v.src.split_once('.') else {
            break;
        };
        if (who != "root" && Some(who) != t.elems[root].name.as_deref())
            || prop.contains(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        {
            break;
        }
        let prop = prop.replace('_', "-");
        let next = match v.env.split_last() {
            Some((&user, outer)) => value(t, user, &prop, outer),
            None => value(t, root, &prop, &[]),
        };
        match next {
            Some(n) => out.push(n),
            None => break,
        }
    }
    out
}

/// A warning found in the source.
#[derive(Clone, Debug)]
pub struct Warning {
    /// Why it counts as one.
    pub why: String,
    /// Its words, or what they are called in the source.
    pub words: String,
    /// The element that shows them, and the uses of components around it.
    pub at: Vec<usize>,
}

const TEXTS: [&str; 4] = ["Text", "TextInput", "StyledText", "MarkdownText"];

pub fn is_text(t: &Tree, e: usize) -> bool {
    TEXTS.contains(&t.base(e).as_str())
}

fn clicks(t: &Tree, e: usize) -> bool {
    crate::ops::clickable(t, e)
}

enum Leaf {
    /// It shows nothing.
    Empty,
    /// Words that are no warning.
    Plain,
    /// A field to type in.
    Field,
    Warns(Warning),
}

/// What one text shows. `drawn` asks about the text as it is drawn now: a text
/// that takes the warning colour at times is then no warning while it has
/// another. An edit never asks so: it takes the text away at all times, and the
/// command line knows of no colour, so both would answer differently.
fn leaf(t: &Tree, e: usize, env: &[usize], shown: &[Shown], drawn: bool) -> Leaf {
    let field = t.base(e) == "TextInput"
        && value(t, e, "read-only", env).is_none_or(|v| v.src.trim() != "true");
    if field {
        return Leaf::Field;
    }
    let Some(v) = value(t, e, "text", env) else {
        return Leaf::Empty;
    };
    let all = steps(t, v);
    let last = &all[all.len() - 1];
    if last.src == "\"\""
        || last.src.starts_with("root.") && last.src.matches('.').count() == 1 && !env.is_empty()
    {
        return Leaf::Empty;
    }
    let said: Vec<String> = all
        .iter()
        .filter_map(|v| v.node.as_ref())
        .flat_map(texts::in_expression)
        .map(|s| s.template.shown())
        .collect();
    let mut at = env.to_vec();
    at.push(e);
    let names: Vec<String> = if shown.iter().any(|s| !s.at.is_empty()) {
        at.iter().map(|&x| t.address(x)).collect()
    } else {
        vec![]
    };
    let live = shown
        .iter()
        .find(|s| !s.at.is_empty() && names.iter().all(|n| s.at.contains(n)));
    let now = live.map(|s| s.text.trim().to_owned());
    let called = idents(&last.src)
        .pop()
        .map_or_else(|| "its words".to_owned(), |n| n.replace('-', " "));
    let words = now
        .clone()
        .or_else(|| said.iter().find(|s| warns(s)).cloned())
        .or_else(|| said.first().cloned())
        .unwrap_or_else(|| format!("{{{called}}}"));
    let found = |why: String| {
        Leaf::Warns(Warning {
            why,
            words: words.clone(),
            at: at.clone(),
        })
    };
    // Words written on a screen of yours are the holder's or Studio's: they
    // warn only when they are the wallet's own words (a copied warning).
    let mine = all.iter().any(|v| crate::yours::on_yours(t, v.e));
    if let Some(s) = now
        .iter()
        .chain(&said)
        .find(|s| warns(s) && (!mine || wallet_says(t, s)))
    {
        return found(format!("it says “{s}”"));
    }
    // Only words alone stand in the warning colour; one word is a tag.
    let tag = all.len() == 1
        && said.first().is_some_and(|s| !s.contains(' '))
        && now.as_ref().is_none_or(|s| !s.contains(' '));
    if let Some(c) = value(t, e, "color", env) {
        let c = steps(t, c);
        let amber = |s: &str| s.contains("Theme.amber");
        if let Some(c) = c.iter().find(|c| amber(&c.src))
            && !(drawn && live.and_then(|s| s.amber) == Some(false))
            && !tag
        {
            return found(
                if c.src.contains('?') {
                    "at times it is in the warning colour"
                } else {
                    "it is in the warning colour"
                }
                .into(),
            );
        }
    }
    if let Some(n) = all.iter().find_map(|v| named(&v.src)) {
        return found(format!("it shows “{}”", n.replace('-', " ")));
    }
    if let Some(n) = t.elems[e].name.as_ref().filter(|n| named(n).is_some()) {
        return found(format!("it is called {n}"));
    }
    let el = &t.elems[e];
    if let Some(c) = el.cond.as_ref().map(|c| t.text(&el.file, c))
        && when_named(c)
    {
        return found(format!("it shows when {c}"));
    }
    Leaf::Plain
}

/// Everything that counts in an element, through the components it is made of.
#[derive(Default)]
struct Inside {
    warns: Vec<Warning>,
    plain: usize,
    controls: usize,
    /// It scrolls, or is a dialog.
    page: bool,
}

fn walk(t: &Tree, e: usize, env: &[usize], shown: &[Shown], out: &mut Inside) {
    if env.len() > 12 {
        return;
    }
    if is_text(t, e) {
        match leaf(t, e, env, shown, false) {
            Leaf::Empty => {}
            Leaf::Plain => out.plain += 1,
            Leaf::Field => out.controls += 1,
            Leaf::Warns(w) => out.warns.push(w),
        }
    } else if clicks(t, e) {
        out.controls += 1;
    }
    let ty = t.elems[e].type_name.as_str();
    if [
        "Flickable",
        "ScrollView",
        "ListView",
        "Window",
        "PopupWindow",
        "Modal",
    ]
    .contains(&ty)
    {
        out.page = true;
    }
    if let Some(c) = t.comp_of(e)
        && !is_text(t, e)
    {
        let mut inner = env.to_vec();
        inner.push(e);
        walk(t, t.comps[c].root, &inner, shown, out);
    }
    for &k in &t.elems[e].children {
        walk(t, k, env, shown, out);
    }
}

/// Every text in `e`: its element with the uses of components it is seen
/// through, and what the source gives it to say.
pub(crate) fn words_in(t: &Tree, e: usize) -> Vec<(Vec<usize>, String)> {
    let mut out = vec![];
    words_through(t, e, &[], &mut out);
    out.into_iter().map(|w| (w.at, w.src)).collect()
}

/// What the source gives a text to say, in one place its part is used.
pub(crate) struct Words {
    /// The text with the uses of components it is seen through, the outermost first.
    pub at: Vec<usize>,
    pub src: String,
    /// The component whose source gives them.
    pub by: usize,
}

fn words_through(t: &Tree, e: usize, env: &[usize], out: &mut Vec<Words>) {
    if env.len() > 12 {
        return;
    }
    if is_text(t, e) {
        if let Some(v) = value(t, e, "text", env)
            && let Some(last) = steps(t, v).pop()
        {
            out.push(Words {
                at: [env, &[e]].concat(),
                src: last.src,
                by: t.elems[last.e].comp,
            });
        }
    } else if let Some(c) = t.comp_of(e) {
        let mut inner = env.to_vec();
        inner.push(e);
        words_through(t, t.comps[c].root, &inner, out);
    }
    for &k in &t.elems[e].children {
        words_through(t, k, env, out);
    }
}

/// Every text in `e` with the words each use of its part on the wallet's own
/// screens gives it, from the screen down. The words of buttons are left out.
pub(crate) fn words_where_used(t: &Tree, e: usize) -> Vec<Words> {
    let mut out = vec![];
    let mut chains: Vec<Vec<usize>> = vec![vec![]];
    while let Some(env) = chains.pop() {
        let uses = t.uses(t.elems[env.first().copied().unwrap_or(e)].comp);
        if uses.is_empty() {
            // A use that is a text itself is read whole, as its own words.
            let i = (0..env.len()).find(|&i| is_text(t, env[i]));
            let (at, around) = i.map_or((e, &env[..]), |i| (env[i], &env[..i]));
            words_through(t, at, around, &mut out);
        }
        for u in uses {
            let other = crate::yours::on_yours(t, u) || button(t, u) || in_button(t, u);
            if env.len() < 12 && !env.contains(&u) && !other {
                chains.push([&[u], &env[..]].concat());
            }
        }
    }
    out
}

/// Every warning in `e`, each use of a shared part by itself.
pub(crate) fn every_warning(t: &Tree, e: usize) -> Vec<Warning> {
    let mut i = Inside::default();
    if !is_text(t, e) {
        walk(t, e, &[], &[], &mut i);
    }
    i.warns
}

/// Why an element is itself a warning, a refusal or an error text. The rule,
/// read from the source and never from a list of parts:
///
/// 1. A text is a warning when its words read as one (as written, or as the
///    app shows them), when it is drawn in the warning colour (more than a
///    one-word tag), or when the value it shows, its own name or its condition
///    is called a warning, a refusal or an error.
/// 2. A frame is a warning when it holds a warning and, besides pictures,
///    nothing else. A frame in the warning colour that holds more (a button,
///    other words) is no warning: it holds one.
/// 3. A button, a field, a page, a scroll area and a dialog never are.
pub fn warning(t: &Tree, e: usize, shown: &[Shown]) -> Option<String> {
    if is_text(t, e) {
        return match leaf(t, e, &[], shown, false) {
            Leaf::Warns(w) if !in_button(t, e) => Some(w.why),
            _ => None,
        };
    }
    if clicks(t, e) || in_button(t, e) {
        return None;
    }
    let mut i = Inside::default();
    walk(t, e, &[], shown, &mut i);
    let w = i.warns.first()?;
    let only = i.plain == 0 && i.controls == 0;
    (!i.page && only).then(|| w.why.clone())
}

/// Why words on the screen are a warning, when they are one.
pub fn seen(t: &Tree, s: &Shown) -> Option<String> {
    let at: Vec<usize> = s.at.iter().filter_map(|a| t.find(a).ok()).collect();
    // A use of a kind of text is that text, with its own words.
    let own = at
        .windows(2)
        .take_while(|w| t.comp_of(w[1]).is_some_and(|c| t.comps[c].root == w[0]))
        .count();
    let (&e, uses) = at[own.min(at.len())..].split_first()?;
    let env: Vec<usize> = uses.iter().rev().copied().collect();
    if in_button(t, e) || env.iter().any(|&u| button(t, u) || in_button(t, u)) {
        return None;
    }
    match leaf(t, e, &env, std::slice::from_ref(s), true) {
        Leaf::Warns(w) => Some(w.why),
        _ => None,
    }
}

/// Something to press with one text on it.
pub(crate) fn button(t: &Tree, e: usize) -> bool {
    clicks(t, e) && {
        let mut i = Inside::default();
        walk(t, e, &[], &[], &mut i);
        i.plain + i.warns.len() <= 1
    }
}

/// Whether an element is a part of a button that is used in more than one place.
pub(crate) fn in_shared_button(t: &Tree, e: usize) -> bool {
    let uses = t.uses(t.elems[e].comp);
    uses.len() > 1 && uses.iter().any(|&u| button(t, u))
}

/// Words on a button are what it does, not a warning.
fn in_button(t: &Tree, e: usize) -> bool {
    let c = t.elems[e].comp;
    if t.uses(c).len() > 1 && button(t, t.comps[c].root) {
        return true;
    }
    std::iter::successors(t.elems[e].parent, |&p| t.elems[p].parent).any(|p| button(t, p))
}

/// Whether a text, seen through these uses, is what a button says.
pub(crate) fn on_button(t: &Tree, at: &[usize]) -> bool {
    if at.iter().any(|&x| button(t, x) || in_button(t, x)) {
        return true;
    }
    // Read from inside a part, it is one where every use of the part is one.
    let uses = at.first().map(|&x| t.uses(t.elems[x].comp));
    uses.is_some_and(|u| !u.is_empty() && u.iter().all(|&u| button(t, u) || in_button(t, u)))
}

/// The warnings an element holds that is none itself.
pub fn warnings_in(t: &Tree, e: usize, shown: &[Shown]) -> Vec<Warning> {
    let mut i = Inside::default();
    if !is_text(t, e) {
        walk(t, e, &[], shown, &mut i);
    }
    if !is_text(t, e) {
        // What the app shows there can be known only to it.
        i.warns.extend(shown.iter().filter_map(|s| {
            Some(Warning {
                why: self::seen(t, s)?,
                words: s.text.clone(),
                at: vec![],
            })
        }));
    }
    let mut seen = vec![];
    i.warns.retain(|w| {
        let new = !seen.contains(&w.words);
        seen.push(w.words.clone());
        new
    });
    // Words the app shows now say more than words that may show.
    i.warns.sort_by_key(|w| {
        let now = shown.iter().any(|s| s.text.trim() == w.words.trim());
        (!now, w.words.starts_with('{'))
    });
    i.warns
}

/// Whether an element of the wallet's own screens says a warning, or holds one,
/// in any of the places its part is used: what a change of its look touches.
/// Read as [`hiding`] reads it, with the words each use gives.
pub fn warns_where_used(t: &Tree, e: usize, shown: &[Shown]) -> bool {
    !crate::yours::on_yours(t, e)
        && (warning(t, e, shown).is_some()
            || !held(t, e, shown, &[]).is_empty()
            || warning_of_a_use(t, e).is_some())
}

/// The words of a warning an element says or holds in one of the places its
/// part is used.
fn warning_of_a_use(t: &Tree, e: usize) -> Option<String> {
    // The uses an element stands in, the outermost first.
    let mut chains: Vec<Vec<usize>> = vec![vec![]];
    while let Some(env) = chains.pop() {
        let top = env.first().copied().unwrap_or(e);
        if env.len() > 12 {
            continue;
        }
        for u in t.uses(t.elems[top].comp) {
            if env.contains(&u) || crate::yours::on_yours(t, u) || button(t, u) || in_button(t, u) {
                continue;
            }
            let env: Vec<usize> = std::iter::once(u).chain(env.iter().copied()).collect();
            // A use that is a text itself is read whole, as its own words.
            let i = (0..env.len()).find(|&i| is_text(t, env[i]));
            let (at, around) = i.map_or((e, &env[..]), |i| (env[i], &env[..i]));
            let mut inside = Inside::default();
            walk(t, at, around, &[], &mut inside);
            if let Some(w) = inside.warns.first() {
                return Some(plain(&w.words));
            }
            chains.push(env);
        }
    }
    None
}

/// The warnings that go when an element is hidden: those it holds, else one it
/// shows where its part is used on another of the wallet's screens.
pub fn hidden_with(t: &Tree, e: usize, shown: &[Shown], others: &[String]) -> Vec<String> {
    let mut w = held(t, e, shown, others);
    if w.is_empty() && !crate::yours::on_yours(t, e) {
        w.extend(warning_of_a_use(t, e));
    }
    w
}

/// Words as a holder reads them: a placeholder the program fills in, such as
/// `{open refusal}` or the `{source}` in "REFUSED BY {source}", reads as the
/// plain words inside it.
pub fn plain(words: &str) -> String {
    let w = words.trim();
    w.replace(['{', '}'], "")
}

/// The warnings that go when an element is hidden, as words: those the element
/// holds, and those among `others`, the words the same part shows elsewhere
/// (a repeated row shows several). Each once.
pub fn held(t: &Tree, e: usize, shown: &[Shown], others: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |w: String| {
        if !out.contains(&w) {
            out.push(w);
        }
    };
    for w in warnings_in(t, e, shown) {
        add(plain(&w.words));
    }
    for o in others.iter().filter(|o| warns_at(t, e, o)) {
        add(plain(o));
    }
    out
}

/// What hiding an element is flagged for. `others` are the other texts that
/// go with it. The part panel and the hide itself both ask this, and only this.
pub fn hiding(
    t: &Tree,
    e: usize,
    title: &str,
    shown: &[Shown],
    others: &[String],
) -> Option<String> {
    if is_text(t, e)
        && let Some(why) = warning(t, e, shown)
    {
        // Its own words name it best.
        return Some(if why.starts_with("it says") {
            format!("A warning or refusal is hidden: {why}.")
        } else {
            format!("A warning or refusal is hidden: {title} ({why}).")
        });
    }
    let w = hidden_with(t, e, shown, others);
    let more = match w.len() {
        0 => return None,
        1 => String::new(),
        2 => " and 1 more".into(),
        n => format!(" and {} more", n - 1),
    };
    Some(format!(
        "{title} is hidden, and this also hides a warning: “{}”{more}.",
        w[0]
    ))
}
