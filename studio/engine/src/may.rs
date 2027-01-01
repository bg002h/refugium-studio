//! "Would this edit need a reason?" (the spec 4): the answer the window's
//! label and the command `may` give before anything is typed.
//!
//! The edit itself is asked, on a copy of the project that stops it before its
//! first write: `ops::commit` is the judge, so the label and the edit cannot
//! differ by construction.

use serde::Serialize;

use crate::flags::Shown;
use crate::ops::{self, NewStyle};
use crate::overrides::{self, Found};
use crate::project::Project;
use crate::rust_text::RustIndex;
use crate::slint_tree::Tree;
use crate::{Result, err};

/// T-37: what no label can know.
pub const LOOKS_TOO: &str = "Studio also looks at the result. It asks why when a warning, a state, an amount or a date can no longer be seen.";

const FREE: &str = "Free to change.";
const CORE: &str = "Only the wallet team can change this. Studio writes a work order for them.";

/// The answer, as `may --json` gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// `free`, `reason`, `core`, `not-now` or `not-possible`.
    pub answer: &'static str,
    pub kinds: Vec<String>,
    pub paths: Vec<String>,
    pub text: String,
}

impl Answer {
    /// The exit code of `may`.
    pub fn code(&self) -> u8 {
        match self.answer {
            "free" => 0,
            "not-possible" => 1,
            "core" => 2,
            _ => 3,
        }
    }
}

/// What `commit` says of a change it is only asked about.
#[derive(Debug)]
pub(crate) enum Verdict {
    Free,
    /// The core files it would change.
    Core(Vec<String>),
    /// The file that already has a change with no reason.
    NotNow(String),
    Reason(Vec<Found>),
}

/// Ask `edit` on a copy of `p` that writes nothing.
fn ask(p: &Project, edit: impl FnOnce(&Project) -> Result<()>) -> Answer {
    let j = p.judging();
    let done = edit(&j);
    let answer = |answer, paths, text| Answer {
        answer,
        kinds: vec![],
        paths,
        text,
    };
    match (j.verdict(), done) {
        (Some(Verdict::Free), _) | (None, Ok(())) => answer("free", vec![], FREE.into()),
        (Some(Verdict::Core(paths)), _) => answer("core", paths, CORE.into()),
        (Some(Verdict::NotNow(path)), _) => {
            let text =
                format!("Not now: {path} has a change with no reason yet. Open Review first.");
            answer("not-now", vec![path], text)
        }
        (Some(Verdict::Reason(found)), _) => {
            let (first, also) = overrides::changes(found.iter().map(|f| f.kind));
            let mut paths: Vec<String> = found.iter().map(|f| f.path.clone()).collect();
            paths.sort();
            paths.dedup();
            Answer {
                answer: "reason",
                kinds: overrides::in_order(found.iter().map(|f| f.kind)),
                paths,
                text: format!("Needs a reason: this changes {first}.{also}"),
            }
        }
        (None, Err(e)) => answer(
            "not-possible",
            vec![],
            format!("Not possible here: {}", e.0),
        ),
    }
}

/// The words with an ` x` added, here or in every place.
pub fn text(p: &Project, id: &str, everywhere: bool) -> Answer {
    // Words that are not there are the edit's to refuse. Only this one place is
    // looked up: the whole list of `find` takes seconds to put together.
    let found = Tree::load(p).and_then(|t| {
        let ix = RustIndex::load(p)?;
        ops::words_at(&t, &ix, id.trim_start_matches('?'))
    });
    words(p, id, &found.unwrap_or_default(), everywhere)
}

/// The same, for a caller that has the words as they are.
pub fn words(p: &Project, id: &str, now: &str, everywhere: bool) -> Answer {
    ask(p, |j| {
        ops::set_text(j, id, &format!("{now} x"), everywhere).map(drop)
    })
}

/// Hiding the part at `address`.
pub fn hide(p: &Project, address: &str, shown: &[Shown], others: &[String]) -> Answer {
    ask(p, |j| ops::hide_seen(j, address, shown, others).map(drop))
}

/// The weight a look is asked about with: 400, or 500 when it is 400 now.
pub fn other_weight(p: &Project, address: &str) -> u32 {
    let now = Tree::load(p)
        .ok()
        .and_then(|t| ops::weight_of(&t, t.find(address).ok()?));
    if now.as_deref() == Some("400") {
        500
    } else {
        400
    }
}

/// A change to the look of the part; size, colour and side answer as weight.
pub fn style(
    p: &Project,
    address: &str,
    everywhere: bool,
    shown: &[Shown],
    others: &[String],
) -> Answer {
    ask(p, |j| {
        let look = NewStyle {
            size: None,
            weight: Some(other_weight(j, address)),
            color: None,
            align: None,
        };
        ops::set_style_seen(j, address, &look, everywhere, shown, others).map(drop)
    })
}

/// The button at `address` opening the screen of `route`.
pub fn wire(p: &Project, address: &str, route: &str) -> Answer {
    ask(p, |j| {
        if route.is_empty() {
            return err("Choose a screen.");
        }
        ops::wire(j, address, route).map(drop)
    })
}
