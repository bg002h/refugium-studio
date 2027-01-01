//! Rule 3 of the spec 7.1: a warning that an edit pushes out of sight.
//! The screens are looked at as they open, at the opening size and at the
//! smallest window the wallet supports, before the edit and after it.

use std::collections::{BTreeMap, BTreeSet};

use crate::drawn::{LOOKS, Page};
use crate::screens::Screen;
use crate::slint_tree::Tree;
use crate::{Project, Result, StudioError, flags, secrets};

/// The size the app opens with, as Studio's app draws it.
const OPENS: (u32, u32) = (1240, 640);

/// The smallest window the wallet supports, as its source at the base says it.
pub(crate) fn smallest(p: &Project) -> Result<(u32, u32)> {
    let t = Tree::load(&p.at_base()?)?;
    let none = || StudioError("the wallet's source does not say its smallest window".into());
    let root = t.comps[t.comp_named("AppWindow").ok_or_else(none)?].root;
    let px = |name: &str| -> Option<u32> {
        let e = &t.elems[root];
        let b = e.binds.iter().find(|b| b.name == name)?;
        (t.text(&e.file, &b.value).trim().strip_suffix("px")?)
            .parse()
            .ok()
    };
    Ok((
        px("min-width").ok_or_else(none)?,
        px("min-height").ok_or_else(none)?,
    ))
}

/// The warnings an edit pushes out of sight.
pub(crate) struct Sight {
    /// What a reason given for it covers, one line for each warning and screen.
    pub(crate) keys: Vec<String>,
    /// How a sentence names the first of them.
    first: String,
    /// How many there are.
    count: usize,
    /// The screens one of them is out of sight on, in the list's order.
    screens: Vec<String>,
    /// The largest of the two sizes at which the first is lost.
    size: (u32, u32),
}

impl Sight {
    /// The sentence of the question (T-70).
    pub(crate) fn sentence(&self) -> String {
        let (first, on) = (&self.first, self.screens.join(", "));
        let (w, h) = self.size;
        let subject = match self.count {
            1 => format!("The warning {first} is"),
            n => format!("The warnings {first} and {} more are", n - 1),
        };
        // A line that is named by what it is called reads as one line, however
        // many there are.
        let subject = match first.starts_with("line ") {
            true => match self.count {
                1 => subject,
                n => format!("The warning {first} and {} more are", n - 1),
            },
            false => subject,
        };
        format!("{subject} then out of sight on {on} until one scrolls (window {w} x {h}).")
    }
}

/// One text of a drawn screen at one size.
struct At<'a> {
    text: &'a str,
    at: &'a [String],
    amber: bool,
    shown: f32,
}

type Warning = Option<(String, String)>;
type Classified<'a> = BTreeMap<(&'a str, &'a [String], bool), Warning>;

fn classify<'a>(known: &mut Classified<'a>, t: &At<'a>, read: impl FnOnce() -> Warning) -> Warning {
    known
        .entry((t.text, t.at, t.amber))
        .or_insert_with(read)
        .clone()
}

#[test]
fn only_the_colour_changes_a_warning() {
    let mut known = Classified::new();
    let mut line = At {
        text: "Wait",
        at: &[],
        amber: false,
        shown: 1.0,
    };
    assert!(classify(&mut known, &line, || None).is_none());
    line.amber = true;
    let warning = Some(("Wait".to_owned(), "“Wait”".to_owned()));
    assert_eq!(classify(&mut known, &line, || warning.clone()), warning);
    line.shown = 0.5;
    assert_eq!(
        classify(&mut known, &line, || panic!("already classified")),
        warning
    );
}

fn texts(page: &Page, size: usize) -> Option<Vec<At<'_>>> {
    if size == 0 {
        return (page.texts.iter())
            .map(|t| {
                Some(At {
                    text: &t.text,
                    at: &t.at,
                    amber: t.amber,
                    shown: t.shown?,
                })
            })
            .collect();
    }
    let small = page.small.as_ref()?;
    Some(
        (small.iter())
            .map(|t| At {
                text: &t.text,
                at: &t.at,
                amber: t.amber,
                shown: t.shown,
            })
            .collect(),
    )
}

/// What rule 3 finds between the screens of `was` and of `is`. `covered` are
/// the screen, the design, the words and the how manieth of them the edit
/// leaves unreadable: those are asked about as covered.
pub(crate) fn compare(
    p: &Project,
    tree: &Tree,
    all: &[Screen],
    (was, is): (&[Page], &[Page]),
    covered: &BTreeSet<(&str, &str, &str, usize)>,
) -> std::result::Result<Option<Sight>, String> {
    let small = smallest(p).map_err(|e| e.0)?;
    let sources = crate::look::sources(p, tree).map_err(|e| e.0)?;
    // The screens rules 1 and 2 watch.
    let watched = |s: &&Screen| !s.empty && (!s.yours || crate::drawn::is_copy(tree, s));
    let old = || "Studio's app of this source does not draw the smallest window".to_owned();
    // The first warning found: its words, its name and where it is lost.
    let mut first: Option<(String, String, usize)> = None;
    let mut keys: Vec<String> = vec![];
    let mut words = BTreeSet::new();
    let mut screens = BTreeSet::new();
    // For this one comparison the source, rule set and tree never change.
    // A size, screen or design matters only through the three inputs read
    // by warning. Visibility and occurrence counts still belong to each page.
    let mut classified = BTreeMap::new();
    for s in all.iter().filter(watched) {
        for ((look, ..), also) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
            let page = |of: &'_ [Page]| {
                (of.iter()).position(|g| g.id == s.id && g.look == look && g.also == also)
            };
            let (Some(b), Some(a)) = (page(was), page(is)) else {
                continue;
            };
            let (b, a) = (&was[b], &is[a]);
            for size in 0..2 {
                let (before, after) = (
                    texts(b, size).ok_or_else(old)?,
                    texts(a, size).ok_or_else(old)?,
                );
                let mut nth: BTreeMap<&str, usize> = BTreeMap::new();
                // How many warnings of these words came before, for the key.
                let mut alike: BTreeMap<String, usize> = BTreeMap::new();
                for t in &before {
                    let n = nth.entry(t.text).or_default();
                    let now = after.iter().filter(|x| x.text == t.text).nth(*n);
                    *n += 1;
                    let found = classify(&mut classified, t, || warning(p, tree, &sources, t));
                    let which = found.as_ref().map(|(said, _)| {
                        let which = alike.entry(said.clone()).or_default();
                        *which += 1;
                        *which
                    });
                    if t.shown <= 0.0 || covered.contains(&(s.id.as_str(), look, t.text, *n)) {
                        continue;
                    }
                    let now = match now {
                        Some(x) => x.shown,
                        // Not drawn at all in the small window, though the
                        // screen still holds it.
                        None if size == 1 && a.texts.iter().any(|x| x.text == t.text) => 0.0,
                        // Hidden or reworded: asked by the other rules.
                        None => continue,
                    };
                    if !(now < 0.9 && now < t.shown - 0.01) {
                        continue;
                    }
                    let (Some((said, name)), Some(which)) = (found, which) else {
                        continue;
                    };
                    // Its own kind of key: a reason for a changed look does not count here.
                    let key = format!("{}{}: {said} ({which})", crate::overrides::UNSEEN, s.id);
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                    screens.insert(s.id.as_str());
                    words.insert(said.clone());
                    match &mut first {
                        None => first = Some((said, name, size)),
                        Some(f) if f.0 == said => f.2 = f.2.min(size),
                        Some(_) => {}
                    }
                }
            }
        }
    }
    Ok(first.map(|(_, name, size)| Sight {
        keys,
        first: name,
        count: words.len(),
        screens: (all.iter())
            .filter(|s| screens.contains(s.id.as_str()))
            .map(|s| s.title.clone())
            .collect(),
        size: if size == 0 { OPENS } else { small },
    }))
}

/// Whether a drawn text is a warning's: its words as a record keeps them, and
/// how a sentence names it after “The warning”.
fn warning(
    p: &Project,
    tree: &Tree,
    sources: &[(Vec<String>, String)],
    t: &At<'_>,
) -> Option<(String, String)> {
    let read = t.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let held = crate::page::holds_new_secret(p, &read);
    let source = sources
        .iter()
        .find(|s| s.0.iter().all(|a| t.at.contains(a)));
    if let Some((_, words)) = source {
        let said = flags::plain(words);
        // The program fills in its words: the screen's are quoted.
        let filled = words.starts_with('{') && words.ends_with('}');
        let name = match (filled && words.matches('{').count() == 1, held) {
            (false, _) => format!("“{said}”"),
            (true, false) => format!("“{read}”"),
            (true, true) => format!("line “{said}” (the program fills in its words)"),
        };
        return Some((said, name));
    }
    let shown = flags::Shown {
        at: t.at.to_vec(),
        text: t.text.to_owned(),
        amber: Some(t.amber),
    };
    flags::seen(tree, &shown)?;
    let said = if held {
        secrets::LEFT_OUT.to_owned()
    } else {
        read
    };
    Some((said.clone(), format!("“{said}”")))
}
