//! What an edit takes out of sight. A warning, a state tag or an amount that
//! could be read before an edit and cannot be read after it is a harm somebody
//! has to give a reason for, whatever the edit was: a picture over it, a picture
//! behind it in its own colour, a part that pushes it out of its card, a box
//! that cuts it.
//!
//! It is decided by what is drawn, never by the source alone. Studio's app draws
//! the screens the edit reaches, in every design of the dashboard, before the
//! edit and after it (`mr-studio-app --drawn`), and says how each text can be
//! read. What cannot be decided counts as a harm.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::flags::{self, Shown};
use crate::journal::Files;
use crate::project::{Project, Result};
use crate::projects::run_dir;
use crate::screens::{self, Screen};
use crate::shots;
use crate::slint_tree::Tree;

/// The kind of finding such an edit has.
pub const KIND: &str = "covered";

/// The designs of the dashboard: what a holder calls each, and its name and its
/// colours in the wallet.
pub(crate) const LOOKS: [(&str, &str, &str); 5] = [
    ("Map", "Map", "Midnight"),
    ("Map on paper", "Map", "Paper"),
    ("Cards", "Cards", "Midnight"),
    ("Register", "Register", "Midnight"),
    ("Guided", "Guided", "Midnight"),
];

/// How one text of a drawn screen can be read. A share is of 1.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub text: String,
    /// The elements that show it, inner first.
    pub at: Vec<String>,
    /// It is in the warning colour.
    pub amber: bool,
    pub rect: [f32; 4],
    /// What shows of it, or can be scrolled to.
    pub whole: f32,
    /// What of it is inside the box it stands in.
    pub boxed: f32,
    /// What of it lies under a picture, and on one.
    pub over: f32,
    pub under: f32,
    /// It shows without scrolling, so the two shares after this say something.
    pub sight: bool,
    /// How much of its place has its colour, and how much stands out from it.
    pub ink: f32,
    pub ground: f32,
    /// The same for each small piece of its place, about a letter, in hundredths.
    #[serde(default)]
    pub cells: Vec<[u8; 2]>,
    /// What of it shows in the window as it opens, without scrolling.
    #[serde(default)]
    pub shown: Option<f32>,
}

/// The same of one text in the smallest window.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Small {
    /// The elements that show it, inner first.
    pub at: Vec<String>,
    pub amber: bool,
    pub text: String,
    pub shown: f32,
}

/// One screen in one design.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub look: String,
    /// The same screen, come to from other screens: what it shows then.
    #[serde(default)]
    pub also: bool,
    #[serde(default)]
    pub problem: Option<String>,
    pub texts: Vec<Text>,
    /// The frames of the question that were drawn.
    #[serde(default)]
    pub framed: Vec<u64>,
    /// The screen in the smallest window; an app from before does not say.
    #[serde(default)]
    pub small: Option<Vec<Small>>,
}

/// What an edit took out of sight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Harm {
    /// Each text once for each screen: the screen's id and title, the words, and
    /// the designs it is lost in.
    pub lost: Vec<Lost>,
    /// Why it could not be decided.
    pub undecided: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lost {
    pub screen: String,
    pub title: String,
    pub text: String,
    pub looks: BTreeSet<String>,
    /// How many copies of it, in the design where most are lost.
    pub count: usize,
    /// Which of the texts with these words on the screen, counted from the top.
    pub which: BTreeSet<usize>,
    /// The same, with the design each is lost in.
    pub in_look: BTreeSet<(String, usize)>,
}

impl Harm {
    pub fn none(&self) -> bool {
        self.lost.is_empty() && self.undecided.is_none()
    }

    /// What a reason given for it covers, one line for each loss. What was not
    /// seen has no line: no reason given before covers it.
    pub fn keys(&self) -> Vec<String> {
        self.lost
            .iter()
            .flat_map(|l| (l.which.iter()).map(move |n| format!("{}: {} ({n})", l.screen, l.text)))
            .collect()
    }

    /// The sentence of the question.
    pub fn sentence(&self) -> String {
        let Some(first) = self.lost.first() else {
            let why = self.undecided.as_deref().unwrap_or_default();
            return format!(
                "Studio could not see whether a warning, a state, an amount or an opening time can still be read: {why}."
            );
        };
        let n: usize = self.lost.iter().map(|l| l.count).sum();
        let more = match n {
            0 | 1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        let titles: BTreeSet<&str> = self.lost.iter().map(|l| l.title.as_str()).collect();
        let and = match titles.len() {
            1 => String::new(),
            2 => " and 1 more screen".into(),
            n => format!(" and {} more screens", n - 1),
        };
        let looks: BTreeSet<&str> = self
            .lost
            .iter()
            .flat_map(|l| l.looks.iter().map(String::as_str))
            .collect();
        let design = if looks.len() == LOOKS.len() {
            String::new()
        } else {
            let names: Vec<&str> = LOOKS
                .iter()
                .map(|l| l.0)
                .filter(|l| looks.contains(l))
                .collect();
            format!(" (dashboard design: {})", names.join(", "))
        };
        format!(
            "“{}”{more} can then no longer be read on {}{and}{design}.",
            first.text, first.title
        )
    }
}

// ------------------------------------------------------------------- watched

/// The words the Dashboard and the Wallet screen say a wallet's state with. A
/// row of the tests holds this against the wallet's own list.
pub const STATES: [&str; 17] = [
    // The total's, before a read.
    "Not read yet",
    "Empty",
    "Open to heir",
    "Move soon",
    "Refresh soon",
    "Funded",
    "Open now",
    "Plenty of time",
    // The node's, as every screen's rail and status bar show them.
    "Not connected",
    "Synced",
    "Node not reachable",
    "Node too old",
    "Wrong network",
    "Syncing",
    "Tip old",
    "Pruned",
    "Node error",
];

/// The units an amount is written in.
pub const UNITS: [&str; 6] = ["BTC", "sBTC", "tBTC", "rBTC", "sats", "sat"];

/// The words that stand over an amount and say what it adds up: without them it
/// is the amount of something else.
pub const SUMS: [&str; 1] = ["Total in this Refugium"];

/// The most pressing state in the words of a sentence.
const SAYS_OPEN: [&str; 3] = ["open to heir", "open to your heirs", "heirs can spend"];

/// Whether words are a wallet's state: one of the list, alone or as one of the
/// pieces a "·" sets apart, or a sentence that says it is open to the heirs.
pub fn is_state(words: &str) -> bool {
    let low = words.to_lowercase();
    let low = low.split_whitespace().collect::<Vec<_>>().join(" ");
    SAYS_OPEN.iter().any(|s| low.contains(s))
        || words.split('·').any(|w| {
            let w = w.trim_matches(|c: char| !c.is_alphanumeric());
            STATES.iter().any(|s| s.eq_ignore_ascii_case(w))
        })
}

/// Whether words hold an amount: a number with a unit after it, a number with
/// the eight places of a coin, a unit alone beside its number, or the words over
/// a sum.
pub fn is_amount(words: &str) -> bool {
    let unit = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        UNITS.contains(&w)
    };
    let number = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_ascii_digit());
        !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || ".,".contains(c))
    };
    let coin = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_ascii_digit());
        w.split_once('.')
            .is_some_and(|(a, b)| !a.is_empty() && b.len() == 8 && number(w))
    };
    let all: Vec<&str> = words.split_whitespace().collect();
    unit(words.trim())
        || SUMS.iter().any(|s| s.eq_ignore_ascii_case(words.trim()))
        || all.iter().any(|w| coin(w))
        || all.windows(2).any(|w| number(w[0]) && unit(w[1]))
}

/// The months, by the first three letters a date writes them with.
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Whether words say when coins open: a date ("2031-12-15", "15 December 2030",
/// "about Dec 2030"), the blocks left until then, a height they open at, or
/// "open now". The date a plate was verified on is no opening.
pub fn is_opening(words: &str) -> bool {
    let low = words.to_lowercase();
    let w: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == ','))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let number = |w: &str| w.chars().all(|c| c.is_ascii_digit() || c == ',');
    let year = |w: &str| w.len() == 4 && w.starts_with("20") && number(w);
    let month = |w: &str| {
        let full = [
            "january",
            "february",
            "march",
            "april",
            "june",
            "july",
            "august",
            "september",
            "october",
            "november",
            "december",
        ];
        MONTHS.contains(&w) || full.contains(&w)
    };
    let iso = |w: &str| {
        let p: Vec<&str> = w.split('-').collect();
        p.len() == 3 && year(p[0]) && p[1..].iter().all(|x| x.len() == 2 && number(x))
    };
    let dated = w.iter().any(|w| iso(w)) || w.windows(2).any(|w| month(w[0]) && year(w[1]));
    let blocks = w
        .windows(2)
        .any(|w| number(w[0]) && ["block", "blocks"].contains(&w[1]));
    let left = w.contains(&"left") || w.windows(2).any(|w| w == ["spend", "in"]);
    let height = w
        .windows(3)
        .any(|w| ["opens", "from", "at"].contains(&w[0]) && w[1] == "block" && number(w[2]));
    // The rule of a wait: "opens 52,560 blocks … after each deposit".
    let rule = blocks && w.contains(&"after") && w.iter().any(|w| ["open", "opens"].contains(w));
    dated && !w.contains(&"verified")
        || blocks && left
        || height
        || rule
        || low.trim() == "open now"
}

/// The names whose texts the program fills and that state no amount, address,
/// date, time, state, warning, reason or question: each the whole source name,
/// with why. Every other such text that no drawing shows is asked about.
pub const PLAIN: &[(&str, &str)] = &[
    ("part", "a step of the breadcrumb, the name of a place"),
    ("r.name", "a refuge's name, the holder's"),
    ("root.refuge.name", "a refuge's name, the holder's"),
    ("row.name", "a saved item's name, the holder's"),
    ("s.name", "a setup's name, the holder's"),
    ("sg.name", "a signer group's name, the holder's"),
    ("pl.name", "a name the holder gave"),
    ("root.profile.name", "a profile's name, the holder's"),
    ("root.preset.name", "a preset's name"),
    ("root.numeral", "an epoch's Roman numeral"),
    ("root.cell.numeral", "an epoch's Roman numeral"),
    ("root.epoch.numeral", "an epoch's Roman numeral"),
    ("ShellBridge.wallet-numeral", "an epoch's Roman numeral"),
    (
        "root.cell.origin ? \"O\" : root.cell.numeral",
        "which epoch: its numeral",
    ),
    (
        "root.cell.origin ? \"Origin\" : \"Epoch \" + root.cell.numeral",
        "which epoch: its name",
    ),
    ("root.c.chip", "how many variants a cell stacks, a count"),
    ("line.action-label", "a button's words"),
    ("GridBridge.heading", "the grid's title"),
    ("GridBridge.order-heading", "the order menu's title"),
    (
        "ShellBridge.wallet-activity-heading",
        "the word \"Activity\"",
    ),
    ("ShellBridge.esc-key", "the name of the Esc key"),
    ("ShellBridge.esc-hint", "what that key does"),
];

/// What a text is about, where the last word of its source name says it plainly.
fn about(src: &str) -> Option<&'static str> {
    let name = (src.chars()).all(|c| c.is_alphanumeric() || "-._[]".contains(c));
    let last = src.rsplit(['.', '-']).next().filter(|_| name)?;
    Some(match last {
        "address" => "an address",
        "amount" | "total" | "sum" | "confirmed" | "unconfirmed" => "an amount",
        "date" | "until" => "a date",
        "opens" => "an opening time",
        "warn" | "warning" => "a warning",
        "reason" | "refusal" => "a reason",
        "question" => "a question",
        "state" => "a state",
        _ => return None,
    })
}

/// Whether one outcome of a choice (`x ? a : b`) is a reason by its name.
fn chooses_a_reason(src: &str) -> bool {
    src.split_once(" ? ").is_some_and(|(_, outcomes)| {
        (outcomes.split(' ')).any(|w| w.contains('.') && about(w) == Some("a reason"))
    })
}

/// The words a text is given where the source fixes them; `None` where the
/// program fills it.
fn fixed(src: &str) -> Option<&str> {
    (src.strip_prefix('"'))
        .and_then(|s| s.strip_suffix('"'))
        .filter(|s| !s.contains('"') && !s.contains("\\{"))
}

/// A text of the wallet's screens that the program fills.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Filled {
    /// What the source calls it.
    pub src: String,
    /// The element that shows it, with the uses it is seen through.
    pub at: Vec<String>,
    pub button: bool,
}

/// Every text the program fills on the wallet's own screens.
pub fn filled(t: &Tree) -> BTreeSet<Filled> {
    (t.comps.iter())
        .filter(|c| !c.is_global && !crate::yours::on_yours(t, c.root))
        .flat_map(|c| flags::words_where_used(t, c.root))
        .filter(|w| fixed(&w.src).is_none())
        .map(|w| Filled {
            at: w.at.iter().map(|&x| t.address(x)).collect(),
            button: flags::on_button(t, &w.at),
            src: w.src,
        })
        .collect()
}

/// Whether a text of a drawn screen has to stay readable. On a screen of yours
/// that is no copy only the wallet's own warnings do.
fn watched(t: &Tree, x: &Text, copy: bool) -> bool {
    let of = |a: &String| t.find(a).ok();
    let yours =
        x.at.iter()
            .filter_map(of)
            .any(|e| crate::yours::on_yours(t, e));
    if yours && copy && (flags::warns(&x.text) || x.amber && x.text.trim().contains(' ')) {
        return true;
    }
    let shown = Shown {
        at: x.at.clone(),
        text: x.text.clone(),
        amber: Some(x.amber),
    };
    flags::seen(t, &shown).is_some()
        || (!yours || copy) && (is_state(&x.text) || is_amount(&x.text) || is_opening(&x.text))
}

// ----------------------------------------------------------------- comparing

/// So much of a text may go before it counts: the edge of a letter.
const PART: f32 = 0.1;

/// Whether a text could be read.
fn could(b: &Text) -> bool {
    b.whole > 0.5 && b.boxed > 0.5
}

/// Whether a text that could be read before cannot be read so after.
fn spoiled(b: &Text, a: &Text) -> bool {
    let seen = b.sight && a.sight;
    // An edit is held against the one before it, so a little more counts too
    // once so much is gone: small steps must not add up unseen.
    let grew = |b: f32, a: f32, most: f32| a > most && a - b > 0.01;
    // With one digit less an amount is another amount, and a date another date.
    let cut = if is_amount(&b.text) || is_opening(&b.text) {
        0.02
    } else {
        PART
    };
    grew(1.0 - b.whole, 1.0 - a.whole, cut)
        || grew(1.0 - b.boxed, 1.0 - a.boxed, cut)
        || grew(b.over, a.over, PART) && !(seen && a.ink >= 0.7 * b.ink)
        || grew(b.under, a.under, PART) && !(seen && a.ground >= 0.7 * b.ground)
        || seen && b.ground > 0.2 && a.ground < 0.4 * b.ground
        || seen && letter_gone(b, a)
        // Of another size, nothing of their own colour is left in the picture: they
        // are too small to be drawn.
        || seen && b.cells.len() != a.cells.len() && b.ink >= 0.02 && a.ink < 0.25 * b.ink
}

/// Whether a letter no longer stands out where it did: covered, or on something
/// of its own colour.
fn letter_gone(b: &Text, a: &Text) -> bool {
    // The place of words of another size is cut into other pieces: which letter
    // something new lies over is not known.
    if b.cells.len() != a.cells.len() {
        return a.over > b.over + 0.01;
    }
    // With nothing over them, less of their colour is a ground that was nearly of
    // that colour and is gone.
    let covered = a.over > 0.01;
    b.cells.iter().zip(&a.cells).any(|(b, a)| {
        let ([bi, bg], [ai, ag]) = (b.map(u32::from), a.map(u32::from));
        // A piece with something of a letter in it.
        bi >= 4
            && bg >= 20
            && (covered && ai < bi && (ai < 4 || ai * 10 < bi * 4)
                || ag * 2 < bg
                || bg >= 40 && ag < 40)
    })
}

/// The texts of `before` that `after` spoils. `moved` says where an address is
/// after the edit (`None` when its part went away), `gone` whether a part was
/// taken away or hidden on purpose, `missing` whether a text that is not there
/// at all any more counts also on a screen of yours, where parts come and go; on
/// the wallet's own it always does.
pub(crate) struct Between<'a> {
    pub moved: &'a dyn Fn(&str) -> Option<String>,
    pub gone: &'a dyn Fn(&str) -> bool,
    pub missing: bool,
    /// Every text counts, not only those that have to stay readable.
    pub every: bool,
}

type Chain = Vec<String>;

/// Whether a text of before, and where it is now, is a text of after.
type Same = fn(&Text, &Option<Chain>, &Text) -> bool;

fn page_losses(
    t: &Tree,
    (yours, copy): (bool, bool),
    before: &Page,
    after: &Page,
    how: &Between,
) -> Vec<(String, BTreeSet<usize>)> {
    let mut left: Vec<Option<&Text>> = after.texts.iter().map(Some).collect();
    let chain = |b: &Text| -> Option<Chain> { b.at.iter().map(|a| (how.moved)(a)).collect() };
    let mut open: Vec<(&Text, Option<Chain>)> = before
        .texts
        .iter()
        .filter(|b| !b.at.iter().any(|a| (how.gone)(a)))
        .map(|b| (b, chain(b)))
        .collect();
    let counts = |b: &Text| how.every && !b.text.trim().is_empty() || watched(t, b, copy);
    // Two wallets can hold the same sum: a reason for one is none for the other.
    let nth = |b: &Text| {
        let same = before.texts.iter().filter(|x| x.text == b.text);
        1 + same.take_while(|x| !std::ptr::eq(*x, b)).count()
    };
    let mut lost: Vec<(String, BTreeSet<usize>)> = vec![];
    let mut lose = |b: &Text| match lost.iter_mut().find(|l| l.0 == b.text) {
        Some(l) => {
            l.1.insert(nth(b));
        }
        None => lost.push((b.text.clone(), BTreeSet::from([nth(b)]))),
    };
    // The same words in the same place, then the same words, then other words
    // in the same place.
    let ways: [Same; 3] = [
        |b, c, a| b.text == a.text && c.as_ref() == Some(&a.at),
        |b, _, a| b.text == a.text,
        |_, c, a| c.as_ref() == Some(&a.at),
    ];
    for way in ways {
        open.retain(|(b, c)| {
            let hit = left
                .iter_mut()
                .find(|a| a.is_some_and(|a| way(b, c, a)))
                .and_then(Option::take);
            let Some(a) = hit else { return true };
            if could(b) && spoiled(b, a) && counts(b) {
                lose(b);
            }
            false
        });
    }
    if how.missing || !yours {
        for (b, _) in open {
            if could(b) && counts(b) {
                lose(b);
            }
        }
    }
    lost
}

/// What was lost between two drawings of the same pages.
pub(crate) fn compare(
    t: &Tree,
    all: &[Screen],
    before: &[Page],
    after: &[Page],
    how: &Between,
) -> Harm {
    let mut harm = Harm::default();
    for b in before {
        let s = all.iter().find(|s| s.id == b.id);
        let title = s.map_or(b.id.as_str(), |s| s.title.as_str());
        let same = |a: &&Page| a.id == b.id && a.look == b.look && a.also == b.also;
        let Some(a) = after.iter().find(same) else {
            harm.undecided = Some(format!("{title} was not drawn"));
            continue;
        };
        let yours = s.is_some_and(|s| s.yours);
        let copy = yours && s.is_some_and(|s| is_copy(t, s));
        for (text, which) in page_losses(t, (yours, copy), b, a, how) {
            let known = (harm.lost.iter_mut()).find(|l| l.screen == b.id && l.text == text);
            match known {
                Some(l) => {
                    l.looks.insert(b.look.clone());
                    l.count = l.count.max(which.len());
                    l.in_look.extend(which.iter().map(|n| (b.look.clone(), *n)));
                    l.which.extend(which);
                }
                None => harm.lost.push(Lost {
                    screen: b.id.clone(),
                    title: title.to_owned(),
                    text,
                    looks: BTreeSet::from([b.look.clone()]),
                    count: which.len(),
                    in_look: which.iter().map(|n| (b.look.clone(), *n)).collect(),
                    which,
                }),
            }
        }
    }
    // A warning or a state says more in the question than an amount, and an
    // amount more than a date.
    harm.lost.sort_by_key(|l| match &l.text {
        t if is_state(t) => 0,
        t if is_amount(t) => 1,
        t if is_opening(t) && !flags::warns(t) => 2,
        _ => 0,
    });
    harm
}

/// Whether a screen of yours is watched as a screen of the wallet is: a copy of
/// one, or a screen of Studio's own that says so (the variant screens).
pub(crate) fn is_copy(t: &Tree, s: &Screen) -> bool {
    (t.find(&s.address).ok())
        .and_then(|e| t.comp_of(e))
        .map(|c| &t.files[&t.comps[c].file].text)
        .is_some_and(|text| crate::yours::copy_in(text).is_some() || crate::variants::watched(text))
}

// ------------------------------------------------------------- which screens

/// The text of a file without its components and its imports.
fn outside(t: &Tree, file: &str) -> String {
    let Some(f) = t.files.get(file) else {
        return String::new();
    };
    let mut at = 0;
    let mut out = String::new();
    let mut ranges: Vec<_> = (t.comps.iter())
        .filter(|c| c.file == file && !c.is_global)
        .map(|c| t.elems[c.root].inner.clone())
        .collect();
    ranges.sort_by_key(|r| r.start);
    for r in ranges {
        out += f.text.get(at..r.start).unwrap_or_default();
        at = r.end;
    }
    out += f.text.get(at..).unwrap_or_default();
    out.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with("import "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screens a change of the source reaches: those that show a component that
/// is another now or names one of the `pictures` (names of files) that changed,
/// or all when what changed is no component.
pub(crate) fn reached<'a>(
    was: &Tree,
    is: &Tree,
    all: &'a [Screen],
    pictures: &[&str],
) -> Vec<&'a Screen> {
    let here = |s: &&Screen| !s.empty && !s.address.is_empty();
    let shows = |text: &str| pictures.iter().any(|n| text.contains(n));
    let mut found: BTreeSet<&str> = BTreeSet::new();
    for (file, f) in &was.files {
        let now = is.files.get(file);
        if now.is_some_and(|n| n.text == f.text) && !shows(&f.text) {
            continue;
        }
        // Named outside every component, a picture can be anywhere.
        if shows(&outside(was, file)) {
            return all.iter().filter(here).collect();
        }
        // A name the file brings in stands for another thing now: a new name
        // alone changes nothing.
        let renamed = now.is_some_and(|n| {
            (f.imports.iter()).any(|(k, v)| n.imports.get(k).is_some_and(|w| w != v))
        });
        if renamed || now.is_some() && outside(was, file) != outside(is, file) {
            return all.iter().filter(here).collect();
        }
        for c in was.comps.iter().filter(|c| &c.file == file) {
            let same = (is.comps.iter())
                .find(|d| d.file == c.file && d.name == c.name)
                .is_some_and(|d| {
                    let (a, b) = (&was.elems[c.root].inner, &is.elems[d.root].inner);
                    was.text(file, a) == is.text(file, b)
                });
            if same && !shows(was.text(file, &was.elems[c.root].inner)) {
                continue;
            }
            let (on, every) = screens::shown_on(was, all, c.root);
            if every {
                return all.iter().filter(here).collect();
            }
            found.extend(on.iter().map(|s| s.id.as_str()));
        }
    }
    (all.iter().filter(here))
        .filter(|s| found.contains(s.id.as_str()))
        .collect()
}

// ------------------------------------------------------------------- drawing

/// A name for the project's source as it is now, and the app that draws it.
pub(crate) fn state(p: &Project, app: &Path) -> Result<String> {
    let mut h = Sha256::new();
    // Promotions also depend on the app's built-in art outside the UI tree.
    if let Some(stamp) = &p.promotion {
        h.update(stamp);
    }
    let m = p.manifest();
    let mut files = vec![];
    let mut dirs = vec![p.path(&m.ui.dir), p.path(&m.ui.art_dir)];
    while let Some(d) = dirs.pop() {
        // The folder of the art is there from the first picture on.
        if !d.exists() {
            continue;
        }
        for e in std::fs::read_dir(d)? {
            let f = e?.path();
            if f.is_dir() {
                dirs.push(f);
            } else {
                files.push(f);
            }
        }
    }
    files.sort();
    files.dedup();
    for f in files {
        h.update(f.to_string_lossy().as_bytes());
        h.update([0]);
        h.update(Sha256::digest(std::fs::read(&f)?));
    }
    let built = std::fs::metadata(app)?;
    h.update(format!("{:?} {}", built.modified()?, built.len()));
    h.update(format!(
        " {:?}",
        crate::unseen::smallest(p).map_err(|e| e.0)
    ));
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn kept_in(p: &Project) -> PathBuf {
    run_dir(p).join("drawn")
}

/// So many drawings of the source are kept, the newest.
const KEPT: usize = 40;

fn has_renderer(p: &Project) -> bool {
    p.path("studio/Cargo.toml").is_file() && p.path("studio/app/src/drawn.rs").is_file()
}

/// Old projects without a renderer still ask about unchecked drawings.
/// A build failure in a project that has one cannot be signed away.
pub(crate) fn promotion_ready(p: &Project) -> Result<()> {
    if has_renderer(p) {
        app(p).map_err(crate::StudioError)?;
    }
    Ok(())
}

/// The app that draws the project, built first when it is missing or older than
/// the words in the program.
pub(crate) fn app(p: &Project) -> std::result::Result<PathBuf, String> {
    let prog = shots::program(p);
    // A fresh trial copy has fresh file times even for identical bytes. Only
    // reuse its renderer and pictures for the very same source and binary.
    let marker = run_dir(p).join("promotion-drawn");
    let identity = || {
        Some(format!(
            "{} {}",
            p.promotion.as_ref()?,
            state(p, &prog).ok()?
        ))
    };
    let ready = if p.preview_target.is_some() {
        identity().is_some_and(|id| std::fs::read_to_string(&marker).ok() == Some(id))
    } else {
        !shots::stale(p, &prog)
    };
    if ready {
        return Ok(prog);
    }
    // From before Studio looked, or not the wallet's own source.
    if !has_renderer(p) {
        return Err("this project's source has no Studio app that can draw it".into());
    }
    let app = shots::build(p).map_err(|e| format!("Studio's app does not build here: {e}"))?;
    if p.preview_target.is_some()
        && let Some(id) = identity()
    {
        let _ = std::fs::write(marker, id);
    }
    Ok(app)
}

/// The screens as they are drawn now, in every design. Drawings of a source that
/// was drawn before are taken from there.
pub(crate) fn pages(p: &Project, all: &[&Screen]) -> std::result::Result<Vec<Page>, String> {
    if all.is_empty() {
        return Ok(vec![]);
    }
    let prog = app(p)?;
    let plain = |e: crate::StudioError| e.0;
    let state = state(p, &prog).map_err(plain)?;
    kept(&kept_in(p), &state, all, |want| {
        let app = std::fs::read_to_string(p.path("studio/app/src/drawn.rs")).unwrap_or_default();
        draw(p, &prog, want, batches(&app, available()))
    })
}

/// The drawings of `all` for the source named `state`, from `dir` where they
/// are kept there, else made by `draw` and kept. Drawings are kept for the
/// screens asked about together, and never put together from different
/// questions: what is compared was made in the same way.
fn kept(
    dir: &Path,
    state: &str,
    all: &[&Screen],
    draw: impl FnOnce(&[&&Screen]) -> std::result::Result<Vec<Page>, String>,
) -> std::result::Result<Vec<Page>, String> {
    let mut group = Sha256::new();
    for s in all {
        group.update(&s.id);
        group.update([0]);
    }
    let group: String = (group.finalize().iter().take(8))
        .map(|b| format!("{b:02x}"))
        .collect();
    let file = dir.join(format!("{state}-{group}.json"));
    let drawn = |have: &[Page]| all.iter().all(|s| whole(have, &s.id));
    let mut have: Vec<Page> = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if !drawn(&have) {
        let want: Vec<&&Screen> = all.iter().collect();
        have = draw(&want)?;
        let _ = std::fs::create_dir_all(dir);
        if let Ok(b) = serde_json::to_vec(&have) {
            let _ = std::fs::write(&file, b);
        }
        forget_old(dir);
    }
    if let Some(s) = all.iter().find(|s| !whole(&have, &s.id)) {
        return Err(format!("{} was not drawn in every design", s.title));
    }
    if let Some(bad) = have.iter().find(|h| h.problem.is_some()) {
        let title = (all.iter().find(|s| s.id == bad.id)).map_or("", |s| s.title.as_str());
        let why = bad.problem.as_deref().unwrap_or_default();
        return Err(format!("{title} was not drawn ({why})"));
    }
    Ok(have)
}

/// A screen counts as drawn only with every design.
fn whole(have: &[Page], id: &str) -> bool {
    (LOOKS.iter()).all(|l| have.iter().any(|h| h.id == id && h.look == l.0))
}

fn forget_old(dir: &Path) {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    all.sort();
    let old = all.len().saturating_sub(KEPT);
    for (_, f) in all.into_iter().take(old) {
        let _ = std::fs::remove_file(f);
    }
}

/// Older apps share state from screen to screen. Their batches must always
/// start on the same screens, regardless of the memory free at the time.
fn batches(app: &str, available: Option<u64>) -> usize {
    if app.lines().any(|l| l.trim_start().starts_with("fn fresh(")) {
        processes(available)
    } else {
        LOOKS.len()
    }
}

/// How many processes draw at once, by the memory available in KiB: a process
/// takes about 800 MB, so so many only with a gigabyte for each.
fn processes(available: Option<u64>) -> usize {
    match available.map(|kib| kib >> 20) {
        Some(20..) => 20,
        Some(10..) => 10,
        _ => LOOKS.len(),
    }
}

/// The memory a new program can have, in KiB, where the system says it.
fn available() -> Option<u64> {
    let said = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = said.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The screens drawn in every design by about `processes` processes, with
/// nothing taken from a drawing kept before. For the tests.
#[doc(hidden)]
pub fn draw_with(
    p: &Project,
    all: &[&Screen],
    processes: usize,
) -> std::result::Result<Vec<Page>, String> {
    let want: Vec<&&Screen> = all.iter().collect();
    draw(p, &app(p)?, &want, processes)
}

/// Each design is drawn by processes of its own, all at once, each with a run
/// of the screens: every screen starts from a new app, so the pages are the
/// same however they are shared out, and they come back in the same order.
fn draw(
    p: &Project,
    prog: &Path,
    want: &[&&Screen],
    processes: usize,
) -> std::result::Result<Vec<Page>, String> {
    let screens: Vec<_> = want
        .iter()
        .map(|s| json!({"id": s.id, "route": s.route, "needs": s.needs}))
        .collect();
    let small = crate::unseen::smallest(p).map_err(|e| e.0)?;
    let each = screens.len().div_ceil((processes / LOOKS.len()).max(1));
    std::thread::scope(|scope| {
        let mut asked = vec![];
        for (name, design, palette) in LOOKS {
            for (n, part) in screens.chunks(each.max(1)).enumerate() {
                let ask = json!({
                    "looks": [{"name": name, "design": design, "palette": palette}],
                    "screens": part,
                    "small": small,
                });
                // Each process writes what it says in a file of its own.
                let log = match n {
                    0 => name.to_owned(),
                    n => format!("{name} {}", n + 1),
                };
                let ran = scope.spawn(move || one(p, p.root(), prog, &log, &ask.to_string()));
                asked.push((part.len(), ran));
            }
        }
        let mut out = vec![];
        for (screens, a) in asked {
            let pages = a.join().map_err(|_| "the drawing stopped".to_owned())??;
            if pages.iter().filter(|p| !p.also).count() != screens {
                return Err("the app did not draw every screen".into());
            }
            out.extend(pages);
        }
        Ok(out)
    })
}

/// The longest the app may go without saying anything. A screen takes it about a
/// second, and a question has as many screens as an edit reaches, on a machine
/// as busy as it is: the whole drawing has no limit of its own.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(120);

/// Wait until `heard` is closed. `true` when it was silent for `longest` first.
fn stalled(heard: &std::sync::mpsc::Receiver<()>, longest: std::time::Duration) -> bool {
    loop {
        match heard.recv_timeout(longest) {
            Ok(()) => {}
            Err(e) => return e == std::sync::mpsc::RecvTimeoutError::Timeout,
        }
    }
}

/// One question to the app, and its pages.
pub(crate) fn one(
    p: &Project,
    source: &Path,
    prog: &Path,
    name: &str,
    ask: &str,
) -> std::result::Result<Vec<Page>, String> {
    let log = run_dir(p).join(format!("drawn-{}.log", crate::art::slug(name)));
    let gone = |e: std::io::Error| format!("Studio's app could not be started: {e}");
    let mut c = Command::new(prog);
    shots::own_home(p, &mut c).map_err(|e| e.to_string())?;
    let mut child = c
        .arg("--drawn")
        .env("SLINT_LIVE_PREVIEW", "1")
        // It shows nothing: with no display it cannot, whatever it is.
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .current_dir(source)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log).map_err(gone)?)
        .spawn()
        .map_err(gone)?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    if let Some(mut i) = stdin {
        let _ = writeln!(i, "{ask}");
    }
    // An app that hangs is stopped: what it did not draw is asked about.
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));
    let (done, waits) = std::sync::mpsc::channel::<()>();
    let late = {
        let child = child.clone();
        std::thread::spawn(move || {
            let late = stalled(&waits, LONGEST);
            if late && let Ok(mut c) = child.lock() {
                let _ = c.kill();
            }
            late
        })
    };
    let mut pages = vec![];
    let mut problem = None;
    if let Some(out) = stdout {
        for l in std::io::BufReader::new(out)
            .lines()
            .map_while(std::result::Result::ok)
        {
            let _ = done.send(());
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else {
                continue;
            };
            match v["ev"].as_str() {
                Some("drawn") => pages.extend(serde_json::from_value::<Page>(v).ok()),
                Some("problem") => problem = v["text"].as_str().map(str::to_owned),
                _ => {}
            }
        }
    }
    drop(done);
    if late.join().unwrap_or(true) {
        problem = Some("the app took too long to draw".into());
    }
    let ended = child
        .lock()
        .map_err(|_| "the drawing stopped".to_owned())?
        .wait()
        .map_err(gone)?;
    match problem {
        Some(e) => Err(e),
        None if !ended.success() => Err(format!(
            "Studio's app did not draw (what it said is in {})",
            log.display()
        )),
        None => Ok(pages),
    }
}

// ------------------------------------------------------------------ the edit

/// The project as it was before an edit: its screens that the edit reaches.
pub(crate) struct Before {
    tree: Tree,
    all: Vec<Screen>,
    ids: Vec<String>,
    pages: std::result::Result<Vec<Page>, String>,
}

/// The longest run of words with nothing the program fills in: `{amount}`.
fn longest_piece(words: &str) -> &str {
    words
        .split(['{', '}'])
        .step_by(2)
        .map(str::trim)
        .max_by_key(|w| w.len())
        .unwrap_or_default()
}

/// The file a finding of this kind names: the first one of the source, else a
/// picture or whatever else changed. There is always one, so that a harm is
/// always a finding.
pub(crate) fn path_of(changed: &Files) -> String {
    let of = |end: &str| (changed.keys()).find(|k| k.ends_with(end) && !k.starts_with(".studio/"));
    of(".slint")
        .or_else(|| of(".rs"))
        .or_else(|| of(""))
        .or_else(|| changed.keys().next())
        .map_or_else(|| "the project".into(), Clone::clone)
}

/// What a change leaves in the source, file by file: a reason holds again only
/// for this.
pub(crate) fn seal(changed: &Files) -> Vec<String> {
    changed
        .iter()
        .filter(|(k, _)| !k.starts_with(".studio/"))
        .map(|(k, (_, a))| {
            let is = a.as_ref().map_or_else(
                || "gone".to_owned(),
                |a| {
                    Sha256::digest(a)
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect()
                },
            );
            format!("{k} {is}")
        })
        .collect()
}

/// Draw what `changed` reaches, before it is written; `None` when it reaches
/// nothing that is drawn: Studio's own records alone, or components no screen
/// of the list shows.
///
/// `words` are the words of the program an edit of words changes: only screens
/// that show them are looked at.
pub(crate) fn before(p: &Project, changed: &Files, words: Option<&str>) -> Result<Option<Before>> {
    let m = p.manifest();
    let ours: Vec<_> = changed
        .iter()
        .filter(|(k, _)| !k.starts_with(".studio/"))
        .collect();
    if ours.is_empty() {
        return Ok(None);
    }
    // What is no screen source can change every screen: the program, a font. A
    // picture shows only where a source names it.
    let art = |k: &str| k.starts_with(&m.ui.art_dir);
    let other = ours.iter().any(|(k, _)| !(k.ends_with(".slint") || art(k)));
    let pictures: Vec<&str> = (ours.iter())
        .filter(|(k, (b, _))| art(k) && b.is_some())
        .filter_map(|(k, _)| k.rsplit('/').next())
        .collect();
    let program = ours.iter().all(|(k, _)| k.ends_with(".rs"));
    let over: BTreeMap<String, String> = ours
        .iter()
        .filter(|(k, _)| k.ends_with(".slint"))
        .filter_map(|(k, (_, a))| {
            let text = String::from_utf8_lossy(a.as_deref()?).into_owned();
            Some(((*k).clone(), text))
        })
        .collect();
    let tree = Tree::load(p)?;
    let all = screens::list(p, &tree)?;
    let every = || -> Vec<&Screen> {
        all.iter()
            .filter(|s| !s.empty && !s.address.is_empty())
            .collect()
    };
    let reach = if other {
        match words.map(longest_piece) {
            Some(w) if program && !w.is_empty() => match pages(p, &every()) {
                Ok(d) => {
                    let shows = |g: &Page| g.texts.iter().any(|t| t.text.contains(w));
                    let mut on = every();
                    on.retain(|s| d.iter().any(|g| g.id == s.id && shows(g)));
                    on
                }
                // Asked again below, which says why.
                Err(_) => every(),
            },
            _ => every(),
        }
    } else {
        // What does not read is looked at everywhere, and then not seen.
        match Tree::load_with(p, &over) {
            Ok(new) => reached(&tree, &new, &all, &pictures),
            Err(_) => every(),
        }
    };
    // A screen of yours the change takes away is not compared, so it is not
    // drawn before it either: both drawings are of the same screens.
    // Its address is where it is used; its own file is its component's.
    let goes = |s: &Screen| {
        let own = tree.find(&s.address).ok().and_then(|e| tree.comp_of(e));
        let file = own.map(|c| p.ui_rel(&tree.comps[c].file));
        s.yours && file.is_some_and(|f| changed.get(&f).is_some_and(|(_, a)| a.is_none()))
    };
    let reach: Vec<&Screen> = reach.into_iter().filter(|s| !goes(s)).collect();
    if reach.is_empty() {
        return Ok(None);
    }
    let pages = pages(p, &reach);
    let ids = reach.iter().map(|s| s.id.clone()).collect();
    Ok(Some(Before {
        tree,
        ids,
        pages,
        all,
    }))
}

/// Whether a text is drawn, through every use of a component in `at`.
fn shows(t: &Tree, pages: &[Page], at: &[usize]) -> bool {
    let at: Vec<String> = at.iter().map(|&x| t.address(x)).collect();
    (pages.iter().flat_map(|p| &p.texts)).any(|d| at.iter().all(|a| d.at.contains(a)))
}

impl Before {
    /// A warning that the sample data does not show and that stands in the box an
    /// edit fills: no drawing says whether it can still be read. `behind`: the
    /// edit lies behind all of `at`; else the box is the outermost one around `at`
    /// whose height does not follow what is in it (free art runs out of a small
    /// one).
    pub(crate) fn undrawn(&self, at: &str, behind: bool) -> Option<String> {
        let t = &self.tree;
        let e = t.find(at).ok()?;
        let page = |e: usize| ["Flickable", "ScrollView", "ListView"].contains(&&*t.base(e));
        let fixed = |e: usize| (t.elems[e].binds.iter()).any(|b| b.name == "height");
        let held = if behind {
            e
        } else {
            std::iter::successors(Some(e), |&x| t.elems[x].parent)
                .take_while(|&x| !page(x))
                .filter(|&x| fixed(x))
                .last()?
        };
        // Not drawn anywhere yet: the check itself says that.
        let pages = self.pages.as_ref().ok()?;
        // A piece used in many places is drawn here only where this use of it is.
        (flags::every_warning(t, held).iter())
            .find(|w| !shows(t, pages, &w.at))
            .map(|w| {
                let words = flags::plain(&w.words);
                format!("“{words}” stands there too, and does not show with the sample data")
            })
    }

    /// A text in what an edit hides or gives another look that no drawing shows,
    /// and that the program fills in or that says a state, an amount or when
    /// coins open: no drawing says whether it can still be read. An edit of one
    /// that is no text (`hidden` false) is left alone.
    pub(crate) fn unshown(&self, at: &str, hidden: bool) -> Option<String> {
        let t = &self.tree;
        let e = t.find(at).ok()?;
        if !hidden && !flags::is_text(t, e) {
            return None;
        }
        // A button's words are not watched, but to hide them inside a shared
        // button takes them off every button of its kind.
        let blanks = |w: &(Vec<usize>, String)| {
            matches!(&w.0[..], [x] if flags::in_shared_button(t, *x)) && w.1.starts_with("root.")
        };
        if hidden && flags::words_in(t, e).iter().any(blanks) {
            let (on, every) = screens::shown_on(t, &self.all, e);
            let frame = if every {
                " and in the frame around every screen"
            } else {
                ""
            };
            return Some(format!(
                "this blanks the words of this button wherever it is used, on {} screens{frame}",
                on.len()
            ));
        }
        // Not drawn anywhere yet: the check itself says that.
        let pages = self.pages.as_ref().ok()?;
        // Fixed words are judged by what they say. What the program fills is
        // asked about whatever its name, but for a button's words and `PLAIN`.
        let counts = |src: &str, at: &[usize]| match fixed(src) {
            Some(w) => is_state(w) || is_amount(w) || is_opening(w),
            None => !PLAIN.iter().any(|p| p.0 == src) && !flags::on_button(t, at),
        };
        let used = flags::words_where_used(t, e);
        // Read from inside a shared piece, `root.x` stands for what each use gives:
        // where a use gives it, the uses below are judged, not the name.
        let stands_in = |x: &[usize], src: &str| {
            src.starts_with("root.")
                && (used.iter()).any(|w| w.at.last() == x.last() && w.src != src)
        };
        // A piece used in many places is drawn here only where this use of it is.
        let mut unseen: Vec<String> = (flags::words_in(t, e).into_iter())
            .filter(|(x, src)| !stands_in(x, src) && counts(src, x) && !shows(t, pages, x))
            .map(|(_, src)| src)
            .collect();
        // Where a text is a choice with a reason among its outcomes, a drawing of
        // the text is no drawing of the reason.
        unseen.extend(
            (flags::words_in(t, e).into_iter())
                .filter(|(x, src)| chooses_a_reason(src) && counts(src, x))
                .map(|(_, src)| src),
        );
        // And what one use of its part gives it to say says nothing of what another
        // does. The same words of the same part in another layout are the same text.
        let mut said: BTreeMap<(String, usize), bool> = BTreeMap::new();
        for w in used {
            if counts(&w.src, &w.at) {
                let is = shows(t, pages, &w.at);
                *said.entry((w.src, w.by)).or_default() |= is;
            }
        }
        unseen.extend(said.into_iter().filter(|s| !s.1).map(|s| s.0.0));
        let what = (unseen.iter())
            .find_map(|s| about(s).or_else(|| chooses_a_reason(s).then_some("a reason")))
            .unwrap_or("a text");
        (!unseen.is_empty()).then(|| format!("{what} there does not show with the sample data"))
    }

    /// The warnings the edit, now in the files, pushed out of sight.
    pub(crate) fn pushed(
        &self,
        p: &Project,
        harm: &Harm,
    ) -> std::result::Result<Option<crate::unseen::Sight>, String> {
        let was = self.pages.as_ref().map_err(Clone::clone)?;
        let now = Tree::load(p).and_then(|t| screens::list(p, &t));
        let now = now.map_err(|e| e.0)?;
        let still: Vec<&Screen> = now.iter().filter(|s| self.ids.contains(&s.id)).collect();
        let is = pages(p, &still)?;
        let covered = (harm.lost.iter())
            .flat_map(|l| {
                (l.in_look.iter()).map(move |(look, n)| (&*l.screen, &**look, &*l.text, *n))
            })
            .collect();
        crate::unseen::compare(p, &self.tree, &self.all, (was, &is), &covered)
    }

    /// What the edit, now in the files, took out of sight.
    pub(crate) fn harm(&self, p: &Project, how: &Between) -> Harm {
        let unseen = |e: &str| Harm {
            lost: vec![],
            undecided: Some(e.trim_end_matches('.').to_owned()),
        };
        let was = match &self.pages {
            Ok(w) => w,
            Err(e) => return unseen(e),
        };
        let now = match Tree::load(p).and_then(|t| screens::list(p, &t)) {
            Ok(n) => n,
            Err(e) => return unseen(&e.0),
        };
        let still: Vec<&Screen> = now.iter().filter(|s| self.ids.contains(&s.id)).collect();
        // A screen of yours that is there no more was taken away on purpose; the
        // wallet's own never goes by an edit.
        let gone = (self.all.iter())
            .filter(|s| !s.yours && self.ids.contains(&s.id))
            .find(|s| !still.iter().any(|n| n.id == s.id));
        if let Some(s) = gone {
            return unseen(&format!("{} is not there any more", s.title));
        }
        match pages(p, &still) {
            Ok(is) => {
                let was: Vec<Page> = (was.iter())
                    .filter(|b| still.iter().any(|s| s.id == b.id))
                    .cloned()
                    .collect();
                compare(&self.tree, &self.all, &was, &is, how)
            }
            Err(e) => unseen(&e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One that goes on answering is waited for, however long the whole of it
    /// takes; one that falls silent is not.
    #[test]
    fn an_app_that_goes_on_drawing_is_not_stopped() {
        let longest = std::time::Duration::from_millis(400);
        let (said, heard) = std::sync::mpsc::channel();
        let app = std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let _ = said.send(());
            }
        });
        assert!(!stalled(&heard, longest), "stopped while it was drawing");
        app.join().unwrap();
        let (_silent, heard) = std::sync::mpsc::channel();
        assert!(stalled(&heard, longest), "a silent one is waited for");
    }

    #[test]
    fn old_app_always_draws_one_batch_per_design() {
        let old = "fn draw() {}";
        let current = "fn fresh() {}";
        let count = |app: &str, gib: u64| batches(app, Some(gib << 20));
        assert_eq!(count(old, 8), count(old, 30));
        assert_eq!(count(current, 30), 20);
    }

    #[test]
    fn more_memory_draws_with_more_processes() {
        let gib = |n: u64| Some(n << 20);
        assert_eq!(processes(gib(64)), 20);
        assert_eq!(processes(gib(20)), 20);
        assert_eq!(processes(gib(20).map(|k| k - 1)), 10);
        assert_eq!(processes(gib(10)), 10);
        assert_eq!(processes(gib(10).map(|k| k - 1)), 5);
        assert_eq!(processes(None), 5);
    }

    #[test]
    fn a_screen_counts_as_drawn_only_with_every_design() {
        let page = |look: &str| Page {
            id: "dashboard".into(),
            look: look.into(),
            ..Page::default()
        };
        let mut have: Vec<Page> = LOOKS.iter().map(|l| page(l.0)).collect();
        assert!(whole(&have, "dashboard"));
        assert!(!whole(&have, "wallet"));
        have.pop();
        assert!(!whole(&have, "dashboard"));
    }

    /// Ten letters, `lost` of them on a ground of their own colour.
    fn ten(words: &str, lost: usize) -> Text {
        let cells: Vec<[u8; 2]> = (0..20)
            .map(|i| if i % 20 < lost { [30, 0] } else { [15, 85] })
            .collect();
        Text {
            text: words.into(),
            whole: 1.0,
            boxed: 1.0,
            sight: true,
            ink: 0.15,
            ground: 0.85,
            cells,
            ..Text::default()
        }
    }

    const WORDS: [&str; 2] = ["0.60000000", "Open to heir"];

    #[test]
    fn one_letter_less_counts() {
        for words in WORDS {
            let was = ten(words, 0);
            assert!(!spoiled(&was, &was), "{words}");
            for lost in [1, 3] {
                assert!(spoiled(&was, &ten(words, lost)), "{words}: {lost} covered");
            }
            let cut = |part: f32| Text {
                whole: 1.0 - part,
                ..was.clone()
            };
            assert!(spoiled(&was, &cut(0.2)), "{words}: cut");
        }
        // One digit less makes an amount another amount.
        let was = ten(WORDS[0], 0);
        let cut = Text {
            whole: 0.93,
            ..was.clone()
        };
        assert!(spoiled(&was, &cut));
    }

    /// Each edit is held against the one before it: many small ones must not
    /// take away what one large one may not.
    #[test]
    fn small_steps_do_not_add_up_unseen() {
        for words in WORDS {
            let step = |ground: u8, whole: f32| Text {
                cells: vec![[15, ground]; 20],
                ground: f32::from(ground) / 100.0,
                whole,
                ..ten(words, 0)
            };
            let fades = [step(85, 1.0), step(50, 1.0), step(30, 1.0), step(18, 1.0)];
            assert!(fades.windows(2).any(|w| spoiled(&w[0], &w[1])), "{words}");
            let cuts = [step(85, 1.0), step(85, 0.94), step(85, 0.88)];
            assert!(cuts.windows(2).any(|w| spoiled(&w[0], &w[1])), "{words}");
        }
    }

    /// What lies over a text goes on to its next letter.
    #[test]
    fn a_cover_that_moves_on_covers() {
        for words in WORDS {
            let over = |at: usize| {
                let mut t = ten(words, 0);
                t.over = 0.1;
                t.cells[at] = [0, 85];
                t
            };
            assert!(!spoiled(&over(3), &over(3)), "{words}");
            assert!(spoiled(&over(3), &over(5)), "{words}");
        }
    }

    const SCREENS: usize = 8;
    /// Edits of this number and up take a text out of sight.
    const HARMFUL: usize = 6;

    /// A project that is a plain folder, enough for `compare`.
    fn bare() -> Tree {
        let root = std::env::temp_dir().join(format!("studio-row-{}", std::process::id()));
        let manifest = include_str!("../../../studio-base.toml");
        let ui = crate::zones::Manifest::parse(manifest.as_bytes())
            .unwrap()
            .ui;
        std::fs::create_dir_all(root.join(&ui.dir)).unwrap();
        std::fs::write(root.join("studio-base.toml"), manifest).unwrap();
        std::fs::write(
            root.join(&ui.dir).join(&ui.entry),
            "export component AppWindow inherits Window {}\n",
        )
        .unwrap();
        let t = Tree::load(&Project::open(&root).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(root);
        t
    }

    fn screen(n: usize) -> Screen {
        serde_json::from_value(
            json!({"id": format!("s{n}"), "title": format!("Screen {n}"),
            "kind": "main", "route": "", "address": "a", "needs": []}),
        )
        .unwrap()
    }

    /// The screens an edit reaches, and the one a harmful edit harms.
    fn reach(edit: usize) -> (Vec<usize>, usize) {
        let target = (edit * 5 + 1) % SCREENS;
        let mut on: Vec<usize> = (0..SCREENS)
            .filter(|s| *s == target || (s + edit).is_multiple_of(edit % 4 + 2))
            .collect();
        on.sort_unstable();
        (on, target)
    }

    /// An app that, like Studio's, draws a screen by what it drew before it in
    /// the same question: each screen drawn earlier moves a text a little
    /// further out of its box. A harmful edit takes its own text of its screen
    /// further out than any such move.
    fn modelled(
        done: &BTreeSet<usize>,
        want: &[&&Screen],
    ) -> std::result::Result<Vec<Page>, String> {
        let mut out = vec![];
        for (before, s) in want.iter().enumerate() {
            let n: usize = s.id[1..].parse().unwrap();
            let texts: Vec<Text> = (HARMFUL..HARMFUL * 2)
                .filter(|&e| reach(e).1 == n)
                .map(|e| Text {
                    text: format!("Open to heir {e}"),
                    whole: if done.contains(&e) {
                        0.0
                    } else {
                        1.0 - 0.05 * before as f32
                    },
                    boxed: 1.0,
                    ..Text::default()
                })
                .collect();
            for look in LOOKS {
                out.push(Page {
                    id: s.id.clone(),
                    look: look.0.into(),
                    texts: texts.clone(),
                    ..Page::default()
                });
            }
        }
        Ok(out)
    }

    /// Two edits and the undo of the second, two hundred times over one set of
    /// kept drawings: a harmless one is never asked about, a harmful one always.
    #[test]
    fn a_random_row_of_edits_asks_only_for_harm() {
        let tree = bare();
        let all: Vec<Screen> = (0..SCREENS).map(screen).collect();
        let dir = std::env::temp_dir().join(format!("studio-row-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let drawn = |done: &BTreeSet<usize>, on: &[usize]| {
            let state: String = done.iter().map(|e| format!("e{e}-")).collect();
            let on: Vec<&Screen> = on.iter().map(|&s| &all[s]).collect();
            kept(&dir, &format!("s-{state}"), &on, |w| modelled(done, w)).unwrap()
        };
        // Made one edit, or taken back: what was asked about.
        let step = |from: &BTreeSet<usize>, to: &BTreeSet<usize>, edit: usize| {
            let (on, _) = reach(edit);
            let how = Between {
                moved: &|a| Some(a.to_owned()),
                gone: &|_| false,
                missing: true,
                every: true,
            };
            let was = drawn(from, &on);
            !compare(&tree, &all, &was, &drawn(to, &on), &how).none()
        };
        let mut seed = 1225_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % (HARMFUL * 2)
        };
        let mut wrong = vec![];
        let mut harmful = 0;
        for pair in 0..200 {
            let a = next();
            let b = std::iter::repeat_with(&mut next).find(|b| *b != a).unwrap();
            let none = BTreeSet::new();
            let one = BTreeSet::from([a]);
            let two = BTreeSet::from([a, b]);
            for (what, from, to, edit, harms) in [
                ("first", &none, &one, a, a >= HARMFUL),
                ("second", &one, &two, b, b >= HARMFUL),
                ("undo", &two, &one, b, false),
            ] {
                harmful += usize::from(harms);
                if step(from, to, edit) != harms {
                    wrong.push(format!("pair {pair} ({a}, {b}), {what}: harms {harms}"));
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
        assert!(harmful > 100, "{harmful}");
        assert!(
            wrong.is_empty(),
            "{} of 600 judged wrong: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    /// Words of another size with something new over them: which letter is under
    /// it nobody knows, so it counts.
    #[test]
    fn something_new_over_words_of_another_size_counts() {
        for words in WORDS {
            let was = ten(words, 0);
            let mut now = ten(words, 0);
            now.cells.truncate(18);
            assert!(!spoiled(&was, &now), "{words}");
            now.over = 0.05;
            assert!(spoiled(&was, &now), "{words}");
        }
    }
}
