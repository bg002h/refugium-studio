//! What a part shows of a wallet's state. A copy has it as it stood; the wallet's
//! own part follows the wallet. A work order names such a part by what it shows
//! and does, and says what a picture in its place has to follow.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::slint_tree::Tree;

/// A live part, in words that go on from "the live".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Live {
    /// "balance bar".
    pub what: String,
    /// "the wallet's balance: ...".
    pub follows: String,
}

const BALANCE: &str = "the wallet's balance, against the largest wallet's";
const WAIT: &str = "the time left until the wallet's coins open";
const OPENS: &str = "when the wallet's coins open";
const STATE: &str = "the wallet's state: empty, funded, move or refresh soon, open to heir";
const SUM: &str = "the wallet's balance";
const COUNT: &str = "the number of the wallet's variants";
const EPOCH: &str = "the wallet's epoch";

/// What the wallet's source calls the values that change with a wallet: the end
/// of the name, what a part with it is, and what it follows. The first that fits
/// a part names it.
const VALUES: [(&str, &str, &str); 17] = [
    ("bar", "balance bar", BALANCE),
    ("arc-path", "wait ring", WAIT),
    ("arc-full", "wait ring", WAIT),
    ("amount", "amount", SUM),
    ("wallet-total", "amount", SUM),
    ("total", "amount", SUM),
    ("balance", "amount", SUM),
    ("unit", "unit of the amount", "the network the wallet is on"),
    ("tag", "state tag", STATE),
    ("tag-kind", "state tag", STATE),
    ("reading", "date words", OPENS),
    ("station-reading", "date words", OPENS),
    ("second", "date words", OPENS),
    ("numeral", "epoch number", EPOCH),
    ("chip", "variant count", COUNT),
    ("variants", "variant count", COUNT),
    // Last: words take its colour too, and are named by what they say.
    ("warned", "wait ring", WAIT),
];

/// The library's pictures that look like a live part: how the name starts, what
/// it is a picture of, and what that follows.
const PICTURES: [(&str, &str, &str); 18] = [
    ("balance-bar", "balance bar", BALANCE),
    ("cell-dial", "dial", WAIT),
    ("ring-", "progress ring", WAIT),
    ("wait-lane", "wait lane", WAIT),
    ("wait-dial", "dial", WAIT),
    ("wait-before", "wait", WAIT),
    ("wait-after", "wait", WAIT),
    ("countdown-clock", "countdown", WAIT),
    ("timeline-wait", "time line", WAIT),
    ("tag-", "state tag", STATE),
    ("rail-mark", "state mark", STATE),
    ("opens-after-wait", "state mark", STATE),
    ("opens-on-date", "state mark", STATE),
    ("calendar-page", "date", OPENS),
    ("calendar-epoch", "date", OPENS),
    ("calendar-origin", "date", OPENS),
    ("count-chip", "count", COUNT),
    ("stack-card", "count", COUNT),
];

/// What the library picture in `file` (its name, with or without an end) shows
/// that is live in the wallet.
pub fn picture(file: &str) -> Option<Live> {
    let of = |(_, what, follows): &(&str, &str, &str)| Live {
        what: (*what).to_owned(),
        follows: (*follows).to_owned(),
    };
    PICTURES.iter().find(|p| file.starts_with(p.0)).map(of)
}

/// What an element of the wallet's source shows that is live: a value of the
/// wallet in one of its own bindings.
pub fn of(t: &Tree, e: usize) -> Option<Live> {
    let el = &t.elems[e];
    let said = (el.binds.iter())
        // Said to a screen reader, not shown.
        .filter(|b| !b.name.starts_with("accessible-"))
        .map(|b| t.text(&el.file, &b.value));
    let named: Vec<String> = said.flat_map(values).collect();
    VALUES
        .iter()
        .find(|v| named.iter().any(|n| n == v.0))
        .map(|(_, what, follows)| Live {
            what: (*what).to_owned(),
            follows: (*follows).to_owned(),
        })
}

/// The last names of what an expression reads from outside its element, as
/// `root.c.bar` or `GridBridge.wallet-total`.
fn values(expr: &str) -> Vec<String> {
    const STYLE: [&str; 5] = ["Theme", "Motion", "parent", "self", "Colors"];
    // What stands in quotes names nothing.
    expr.split('"')
        .step_by(2)
        .flat_map(|s| s.split(|c: char| !(c.is_alphanumeric() || "-_.".contains(c))))
        .filter_map(|s| {
            let (head, _) = s.split_once('.')?;
            let last = s.rsplit('.').next()?;
            (!STYLE.contains(&head) && head.starts_with(char::is_alphabetic))
                .then(|| last.replace('_', "-"))
        })
        .collect()
}

/// What a work order says of a part that is gone and of the live parts it was or
/// held. `title` is what the part is called.
pub(crate) fn gone(title: &str, was: &[Live]) -> String {
    let mut all: Vec<&Live> = vec![];
    for l in was {
        if !all.iter().any(|a| a.what == l.what) {
            all.push(l);
        }
    }
    if all.is_empty() {
        return title.to_owned();
    }
    let what: Vec<String> = all.iter().map(|l| format!("the live {}", l.what)).collect();
    let mut follows: Vec<&str> = all.iter().map(|l| l.follows.as_str()).collect();
    follows.dedup();
    // Its words name it too, when it has some.
    let head = if title.starts_with('“') {
        format!("{title}, {}", what.join(", "))
    } else {
        what.join(", ")
    };
    format!("{head}. It was live: it followed {}.", follows.join("; "))
}

/// The live parts of a copy's first form, by their place in it (`/0.2.1`).
pub(crate) type Parts = BTreeMap<String, Live>;
