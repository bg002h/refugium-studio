//! The answer of `may` beside each control of the Part tab (the spec 4.2),
//! worked out off the window's own thread.

use studio_engine::Project;
use studio_engine::flags::Shown;
use studio_engine::may::{self, Answer};
use studio_engine::own::{self, Aim};

use crate::{MayLine, MayWords};

/// The tone of a line: green, orange, blue, or the grey of T-36.
const FREE: i32 = 0;
const ASKS: i32 = 1;
const TEAM: i32 = 2;
const WAIT: i32 = 3;

/// A words box.
#[derive(Clone)]
pub struct WordsBox {
    pub id: String,
    pub words: String,
    /// Where else the words are.
    pub places: Vec<String>,
    pub unsure: bool,
    pub core: bool,
}

impl WordsBox {
    /// The words on the button that changes one place.
    fn here(&self) -> &'static str {
        match (self.core, self.unsure, self.places.is_empty()) {
            (true, ..) => "Write a core work order",
            (_, true, _) => "Change this one",
            (_, _, false) => "Change it here",
            _ => "Change the words",
        }
    }

    /// The words on the button that changes every place, when there is one.
    fn all(&self) -> Option<String> {
        let n = self.places.len();
        (n > 0 && !self.core).then(|| {
            if self.unsure {
                format!("Change them all ({n} places)")
            } else {
                format!("Change it everywhere ({} places)", n + 1)
            }
        })
    }
}

/// What is asked about the part on show. `None`: that control has no label.
#[derive(Clone)]
pub struct Part {
    pub chain: Vec<String>,
    pub address: String,
    pub shown: Vec<Shown>,
    pub others: Vec<String>,
    pub words: Vec<WordsBox>,
    pub holders: Vec<WordsBox>,
    pub hide: bool,
    /// Whether the look is changed everywhere.
    pub look: Option<bool>,
    pub wire: Option<String>,
}

/// The answers, as the window shows them.
#[derive(Default)]
pub struct Said {
    pub words: Vec<Words>,
    pub holders: Vec<Words>,
    pub hide: Vec<Line>,
    pub look: Vec<Line>,
    pub wire: Vec<Line>,
}

/// A line of a label, and its tone.
#[derive(Clone, PartialEq)]
pub struct Line(pub String, pub i32);

/// Above a words box, and beside each of its places.
#[derive(Default)]
pub struct Words {
    pub lines: Vec<Line>,
    pub places: Vec<Line>,
}

pub fn looking() -> Line {
    Line("Looking…".into(), WAIT)
}

pub fn stopped() -> Line {
    Line("Studio could not check this change.".into(), ASKS)
}

fn line(a: &Answer) -> Line {
    let tone = match a.answer {
        "free" => FREE,
        "core" => TEAM,
        _ => ASKS,
    };
    Line(a.text.clone(), tone)
}

fn words(p: &Project, chain: &[String], b: &WordsBox) -> Words {
    // An edit that first copies a piece cannot be asked about before it is made.
    let id = b.id.trim_start_matches('?');
    if own::would_copy(p, chain, Aim::Words(id)) {
        return Words::default();
    }
    let ask = |id: &str, all: bool| line(&may::words(p, id, &b.words, all));
    let places: Vec<Line> = if b.unsure {
        b.places.iter().map(|i| ask(i, false)).collect()
    } else {
        vec![]
    };
    let here = if b.unsure {
        // One answer for the places when they agree.
        let first = places.first().filter(|f| places.iter().all(|l| l == *f));
        first.cloned()
    } else {
        Some(ask(&b.id, false))
    };
    let all = b.all().map(|button| (button, ask(&b.id, true)));
    let begun = |button: &str, l: &Line| Line(format!("{button}: {}", l.0), l.1);
    let (lines, places) = match (here, all) {
        (Some(h), None) => (vec![h], vec![]),
        (Some(h), Some((_, a))) if h == a => (vec![h], vec![]),
        (Some(h), Some((button, a))) => (vec![begun(b.here(), &h), begun(&button, &a)], vec![]),
        // The places differ: each says its own.
        (None, all) => (
            all.map(|(button, a)| begun(&button, &a))
                .into_iter()
                .collect(),
            places,
        ),
    };
    Words { lines, places }
}

pub fn hide(p: &Project, part: &Part) -> Vec<Line> {
    if !part.hide || own::would_copy(p, &part.chain, Aim::Part(&part.address)) {
        return vec![];
    }
    vec![line(&may::hide(
        p,
        &part.address,
        &part.shown,
        &part.others,
    ))]
}

pub fn look(p: &Project, part: &Part) -> Vec<Line> {
    let Some(all) = part.look else { return vec![] };
    if own::would_copy(p, &part.chain, Aim::Look(&part.address)) {
        return vec![];
    }
    let a = may::style(p, &part.address, all, &part.shown, &part.others);
    vec![line(&a)]
}

pub fn wire(p: &Project, part: &Part) -> Vec<Line> {
    let Some(route) = &part.wire else {
        return vec![];
    };
    if own::would_copy(p, &part.chain, Aim::Button(&part.address)) {
        return vec![];
    }
    vec![line(&may::wire(p, &part.address, route))]
}

pub fn ask(p: &Project, part: &Part) -> Said {
    Said {
        words: part
            .words
            .iter()
            .map(|b| words(p, &part.chain, b))
            .collect(),
        holders: part
            .holders
            .iter()
            .map(|b| words(p, &part.chain, b))
            .collect(),
        hide: hide(p, part),
        look: look(p, part),
        wire: wire(p, part),
    }
}

/// A line as the window holds it.
pub fn shown(l: &Line) -> MayLine {
    MayLine {
        text: l.0.as_str().into(),
        tone: l.1,
    }
}

pub fn box_of(w: &Words) -> MayWords {
    let model = |v: &[Line]| crate::rows(v.iter().map(shown).collect());
    MayWords {
        lines: model(&w.lines),
        places: model(&w.places),
    }
}
