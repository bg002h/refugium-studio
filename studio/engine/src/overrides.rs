//! The Warned and Core places (SP-4): a Warned edit is made only with a reason
//! somebody typed, recorded in `.studio/overrides.json`; an edit of a Core
//! place is never made, and writes a work order for the wallet team.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::journal;
use crate::project::{Project, Result, STUDIO_DIR, StudioError, file_at, git_in};
use crate::reasons::{self, Entry, What};
use crate::zones::{Files, Finding, Manifest, Zone};

/// The kinds with the words for them, in the order they are told in.
const PHRASES: [(&str, &str); 11] = [
    ("route", "the list of the app's screens"),
    ("router", "which screen the app shows when"),
    (
        "bridge",
        "what the screens and the wallet program pass to each other",
    ),
    ("glue", "the wallet program's own code"),
    (
        "secret",
        "the wallet program's code that handles passwords and passphrases",
    ),
    ("funds-words", "words on a funds screen"),
    ("warning-hidden", "a warning the wallet shows"),
    ("warning-words", "the words of a warning the wallet shows"),
    (
        crate::look::KIND,
        "how a warning the wallet shows looks, or whether it is in sight",
    ),
    (
        crate::drawn::KIND,
        "whether a warning, a state, an amount or an opening time can be read",
    ),
    (
        "hand",
        "a change made outside Studio, which Studio cannot check part by part",
    ),
];

const LONGEST: usize = 500;

/// A reason somebody typed, and where they typed it. There is no other way to
/// make a Warned edit, and none at all to make a Core one.
#[derive(Clone, Debug)]
pub struct Override {
    pub reason: String,
    pub via: Via,
    /// What the dialog showed; `None` from the command line.
    pub shown: Option<Asked>,
}

/// What a refused edit wants a reason for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// What the proposed promotion was computed from, including its result.
    pub promotion: Option<String>,
    pub label: String,
    /// The sentence for what the edit will do, where the label cuts it.
    pub will: Option<String>,
    pub findings: Vec<Finding>,
}

/// A question the window asks before it writes. `why` heads the box for the
/// reason and is empty where there is no box.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dialog {
    pub title: String,
    pub text: String,
    pub why: String,
    pub make: String,
    pub cancel: String,
}

/// What a change of these kinds changes: the first sentence's words, and a
/// line for each further kind.
pub fn changes<'a>(kinds: impl Iterator<Item = &'a str>) -> (&'static str, String) {
    let at: BTreeSet<usize> = kinds.map(order).collect();
    let mut phrases = at.into_iter().map(|k| PHRASES.get(k).map_or("", |k| k.1));
    let first = phrases.next().unwrap_or("");
    let also = phrases.map(|p| format!("\nIt also changes {p}.")).collect();
    (first, also)
}

/// A label as the subject of a sentence: quoted, unless it quotes something
/// itself, when it stands as a sentence of its own.
fn named(label: &str) -> String {
    if label.contains('“') {
        format!("{label}. This")
    } else {
        format!("“{label}”")
    }
}

/// What a file changed already has: the first sentence's words, and a line for
/// each further kind.
fn has<'a>(kinds: impl Iterator<Item = &'a str>) -> (String, String) {
    let at: BTreeSet<usize> = kinds.map(order).collect();
    let mut has = at.into_iter().map(|k| {
        PHRASES.get(k).map_or(String::new(), |&(kind, phrase)| {
            if kind == "hand" {
                phrase.to_owned()
            } else {
                format!("a change to {phrase}")
            }
        })
    });
    let first = has.next().unwrap_or_default();
    let also: String = has.map(|h| format!("\nIt also has {h}.")).collect();
    (first, also)
}

/// What "Keep it" asks: the change is in the file already.
fn kept_question<'a>(path: &str, kinds: impl Iterator<Item = &'a str>) -> String {
    let (first, also) = has(kinds);
    format!(
        "{path} has {first}. If you go on, Studio keeps it and records your reason. See Reasons in Review, the build report and every work order.{also}"
    )
}

/// What an edit will do, from what its label says was done.
fn will_of(label: &str) -> Option<String> {
    const VERBS: [(&str, &str); 15] = [
        ("Added", "adds"),
        ("Changed", "changes"),
        ("Deleted", "deletes"),
        ("Gave", "gives"),
        ("Hid", "hides"),
        ("Loaded", "loads"),
        ("Made", "makes"),
        ("Moved", "moves"),
        ("Put", "puts"),
        ("Renamed", "renames"),
        ("Replaced", "replaces"),
        ("Set", "sets"),
        ("Showed", "shows"),
        ("Took", "takes"),
        ("Wired", "wires"),
    ];
    let (verb, rest) = label.split_once(' ')?;
    let now = VERBS.iter().find(|(done, _)| *done == verb)?.1;
    Some(format!("This {now} {rest}."))
}

/// What an edit will do, with what it takes out of sight.
pub(crate) fn will_with(will: Option<&str>, label: &str, loss: &str) -> String {
    let will = will.map(str::to_owned).or_else(|| will_of(label));
    format!("{} {loss}", will.unwrap_or_else(|| format!("{label}.")))
}

/// The dialog of a Warned edit.
pub fn warned_dialog(findings: &[Finding], label: &str) -> Dialog {
    warned_dialog_saying(findings, label, None)
}

/// The same, with the sentence for what the edit will do, where its label does
/// not say it in full.
pub fn warned_dialog_saying(findings: &[Finding], label: &str, will: Option<&str>) -> Dialog {
    let kinds = findings.iter().map(|f| f.kind);
    let text = match label.strip_prefix(crate::hand::KEPT) {
        Some(path) => kept_question(path, kinds),
        None => {
            let (first, also) = changes(kinds);
            let said = match will.map(str::to_owned).or_else(|| will_of(label)) {
                Some(will) => format!("{will} It changes {first}."),
                None => format!("{} changes {first}.", named(label)),
            };
            format!(
                "{said} If you go on, Studio makes it and records your reason. See Reasons in Review, the build report and every work order.{also}"
            )
        }
    };
    Dialog {
        title: "Are you sure?".into(),
        text,
        why: "Why?".into(),
        make: "Make it anyway".into(),
        cancel: "Cancel".into(),
    }
}

/// The question of a Core row's "Put it back".
pub fn put_back_dialog(path: &str) -> Dialog {
    Dialog {
        title: "Put it back?".into(),
        text: format!(
            "{path} goes back to what the wallet's core has. Your change to it is lost, and Undo can't bring it back."
        ),
        why: String::new(),
        make: "Put it back".into(),
        cancel: "Cancel".into(),
    }
}

/// Why "Make it anyway" is grey with this reason; empty when it is not.
pub fn why_not(reason: &str) -> &'static str {
    let reason = said(reason);
    if reason.is_empty() || reason.starts_with("--") {
        "Say why first."
    } else if reason.chars().count() > LONGEST {
        "A reason is at most 500 characters."
    } else {
        ""
    }
}

/// The finding an outcome speaks of.
pub(crate) fn finding(o: &Overridden) -> Option<Finding> {
    let kind = PHRASES.iter().find(|k| k.0 == o.kind)?.0;
    Some(Finding {
        path: o.path.clone(),
        kind,
    })
}

/// The findings of the whole edit so far: an earlier write's, and these.
fn whole(p: &Project, found: &[Found]) -> Vec<Finding> {
    let mut all = p.taken().to_vec();
    for f in found {
        let f = Finding {
            path: f.path.clone(),
            kind: f.kind,
        };
        if !all.contains(&f) {
            all.push(f);
        }
    }
    all
}

/// Not made for want of a reason; the window is told what to ask.
fn unmade(p: &Project, label: &str, found: &[Found], message: String) -> StudioError {
    p.ask(Asked {
        promotion: p.promotion.clone(),
        label: label.to_owned(),
        will: p.will(),
        findings: whole(p, found),
    });
    p.refuse(3, message)
}

/// The command line's words for an edit nobody gave a reason for.
fn not_made(p: &Project, label: &str, findings: &[Finding]) -> String {
    let kinds = findings.iter().map(|f| f.kind);
    // `confirm`: the change is in the file already.
    if let Some(path) = label.strip_prefix(crate::hand::KEPT) {
        let (first, also) = has(kinds);
        return format!(
            "Not made: {path} has {first}.{also}\nKeeping it needs a reason. Run it again with --override \"WHY\" (the reason is kept and shown for review)."
        );
    }
    let (first, also) = changes(kinds);
    let loss = p.loss().map_or(String::new(), |l| format!("\n{l}"));
    format!(
        "Not made: “{label}” changes {first}.{also}{loss}\nTo make it anyway, run it again with --override \"WHY\" (the reason is kept and shown for review)."
    )
}

/// A reason given in the dialog covers the edit and the findings it showed and
/// no others. A first write of two has words of its own and may find only some.
pub(crate) fn as_shown(p: &Project, label: &str, found: &[Found]) -> Result<()> {
    let Some(shown) = p.given_override().and_then(|o| o.shown.as_ref()) else {
        return Ok(());
    };
    let now = whole(p, found);
    let same = now.iter().all(|f| shown.findings.contains(f))
        && (p.is_part()
            || now.is_empty()
            || shown.label == label
                && shown.will == p.will()
                && shown.findings.iter().all(|f| now.contains(f)));
    if same {
        return Ok(());
    }
    Err(unmade(p, label, found, not_made(p, label, &now)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Window,
    Cli,
}

impl Via {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Via::Window => "window",
            Via::Cli => "cli",
        }
    }
}

/// One record of `overrides.json`; the fields are written in this order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub path: String,
    pub kind: String,
    /// The part's address, or `""`.
    pub address: String,
    pub edit: String,
    pub reason: String,
    pub via: String,
    pub at: String,
    /// The content the reason approves, as the zone check reads it.
    pub after: String,
    /// What can no longer be read, for a reason that covers that: the screen
    /// and the words of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
    /// What the change left in each file it wrote: a step back or forward, or a
    /// version, that brings exactly this has its reason already.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    /// A `warning-look` for a warning pushed out of sight (7.2): no record
    /// without the mark stands for that, and it is confirmed by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unseen: bool,
    /// The id of the first record of the action; `""` in a record from before.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub act: String,
    /// Only added to; the first entry is the origin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<Entry>,
}

/// Which reason given before may stand for a harm.
pub(crate) enum Given<'a> {
    /// One for this very part, for what is done to it later.
    Part(&'a [&'a str]),
    /// One for a change that left the same in every file this one writes.
    Change(&'a [String]),
}

/// Whether a record can stand for a later change of one of the parts `at`: it
/// is of that kind, has a reason that says something, and names the part.
pub(crate) fn of_part(r: &Record, kind: &str, at: &[&str]) -> bool {
    r.kind == kind
        && !said(&r.reason).is_empty()
        && !r.address.is_empty()
        && at.contains(&r.address.as_str())
}

/// What marks a line of `lost` of rule 3, a warning out of sight.
pub(crate) const UNSEEN: &str = "unseen: ";
/// What marks a line of `lost` that holds the words of a warning as the window
/// read them: it names no screen.
pub(crate) const SEEN: &str = "seen: ";

/// The screen a line of `lost` is about, where it names one.
pub(crate) fn screen_of(lost: &str) -> Option<&str> {
    if lost.starts_with(SEEN) {
        return None;
    }
    let line = lost.strip_prefix(UNSEEN).unwrap_or(lost);
    Some(line.split_once(": ")?.0)
}

/// Whether the records name every one of `keys`.
pub(crate) fn names_all(records: &[&Record], keys: &[&String]) -> bool {
    // All of none is no cover: a finding that names nothing is asked.
    !keys.is_empty()
        && keys
            .iter()
            .all(|k| records.iter().any(|r| r.lost.contains(k)))
}

/// Whether a reason given before covers a harm. What could not be seen is never
/// covered: nobody knows what an earlier reason was about.
pub(crate) fn covers(records: &[Record], harm: &crate::drawn::Harm, given: &Given) -> bool {
    let lost = harm.keys();
    if harm.undecided.is_some() || lost.is_empty() {
        return false;
    }
    let of_this = |r: &&Record| match given {
        Given::Part(at) => of_part(r, crate::drawn::KIND, at),
        Given::Change(left) => {
            r.kind == crate::drawn::KIND
                && !said(&r.reason).is_empty()
                && !left.is_empty()
                && left.iter().all(|l| r.left.contains(l))
        }
    };
    let known: Vec<&Record> = records.iter().filter(of_this).collect();
    let has = |r: &Record| lost.iter().all(|l| r.lost.contains(l));
    match given {
        // What was done to one part may have taken several reasons.
        Given::Part(_) => names_all(&known, &lost.iter().collect::<Vec<_>>()),
        Given::Change(_) => known.into_iter().any(has),
    }
}

/// What an outcome says of records just made.
pub(crate) fn said_of(made: &[Record]) -> Vec<Overridden> {
    made.iter()
        .map(|r| Overridden {
            path: r.path.clone(),
            kind: r.kind.clone(),
            reason: r.reason.clone(),
        })
        .collect()
}

/// What an edit's outcome says of one finding.
#[derive(Clone, Debug, Serialize)]
pub struct Overridden {
    pub path: String,
    pub kind: String,
    pub reason: String,
}

impl Overridden {
    pub fn line(&self) -> String {
        format!(
            "  OVERRIDE: {} ({}): {}",
            phrase(&self.kind),
            self.path,
            self.reason
        )
    }
}

pub fn path() -> String {
    format!("{STUDIO_DIR}/overrides.json")
}

pub fn records(p: &Project) -> Vec<Record> {
    std::fs::read_to_string(p.path(&path()))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// The kinds, each once, in the order of the phrase table.
pub(crate) fn in_order<'a>(kinds: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut v: Vec<&str> = kinds.collect();
    v.sort_by_key(|k| order(k));
    v.dedup();
    v.into_iter().map(str::to_owned).collect()
}

fn order(kind: &str) -> usize {
    PHRASES
        .iter()
        .position(|k| k.0 == kind)
        .unwrap_or(PHRASES.len())
}

pub fn phrase(kind: &str) -> &'static str {
    PHRASES.get(order(kind)).map_or("", |k| k.1)
}

/// The files of the skin as they are, and as the change leaves them.
fn sides(p: &Project, changed: &journal::Files) -> Result<(Files, Files)> {
    let manifest = Arc::clone(p.manifest());
    let mut before = BTreeMap::new();
    let mut dirs = vec![p.path(&manifest.ui.dir)];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d)? {
            let f = e?.path();
            if f.is_dir() {
                dirs.push(f);
            } else if f.extension().is_some_and(|e| e == "slint")
                && let Ok(rel) = f.strip_prefix(p.root())
            {
                before.insert(rel.to_string_lossy().into_owned(), std::fs::read(&f)?);
            }
        }
    }
    let mut after = before.clone();
    for (path, (b, a)) in changed {
        match b {
            Some(b) => before.insert(path.clone(), b.clone()),
            None => before.remove(path),
        };
        match a {
            Some(a) => after.insert(path.clone(), a.clone()),
            None => after.remove(path),
        };
    }
    let files = |files| Files {
        manifest: Arc::clone(&manifest),
        files,
    };
    Ok((files(before), files(after)))
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A finding, with the value a record's `after` holds for it.
#[derive(Debug)]
pub struct Found {
    pub path: String,
    pub kind: &'static str,
    pub after: String,
}

impl Found {
    /// The finding of an edit that takes something out of sight.
    pub(crate) fn covered(path: String) -> Found {
        Found {
            path,
            kind: crate::drawn::KIND,
            after: String::new(),
        }
    }

    /// The finding of an edit that pushes a warning out of sight.
    pub(crate) fn look(path: String) -> Found {
        Found {
            path,
            kind: crate::look::KIND,
            after: String::new(),
        }
    }

    pub(crate) fn again(&self) -> Found {
        Found {
            path: self.path.clone(),
            kind: self.kind,
            after: self.after.clone(),
        }
    }
}

/// The Warned findings of a change: the zone map's, and those the edit itself
/// named (SP-3.3), by path and in it by kind.
pub(crate) fn findings(
    p: &Project,
    changed: &journal::Files,
    own: &[(String, &'static str)],
) -> Result<Vec<Found>> {
    let (before, after) = sides(p, changed)?;
    let map: Vec<Finding> = crate::zones::findings(&before, &after);
    let all: BTreeSet<(String, usize, &'static str)> = map
        .iter()
        .map(|f| (f.path.clone(), f.kind))
        .chain(own.iter().cloned())
        .map(|(path, kind)| (path, order(kind), kind))
        .collect();
    Ok(all
        .into_iter()
        .map(|(path, _, kind)| {
            let whole = before.manifest.zone_of(&path) == Zone::Warned(kind);
            let value = if kind.starts_with("warning-") {
                String::new()
            } else if whole {
                after
                    .files
                    .get(&path)
                    .cloned()
                    .or_else(|| changed.get(&path).and_then(|c| c.1.clone()))
                    .map_or_else(|| "deleted".into(), |b| hex(&b))
            } else if map.iter().any(|f| f.path == path && f.kind == kind) {
                crate::zones::extraction(&before, &after, &path, kind)
                    .map_or_else(String::new, |x| hex(x.as_bytes()))
            } else {
                String::new()
            };
            Found {
                path,
                kind,
                after: value,
            }
        })
        .collect())
}

/// A reason as it is kept: characters nobody sees (control characters, and
/// Unicode's default-ignorable ones) are taken out, whitespace runs folded.
/// Empty when no letter and no digit is left.
pub fn said(reason: &str) -> String {
    let unseen = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}')
    };
    let seen: String = (reason.chars())
        .filter(|&c| c.is_whitespace() || !unseen(c))
        .collect();
    // A letter or a digit: not a combining mark or an enclosed letter, which
    // `is_alphanumeric` also takes and the zone check does not.
    let letter = |c: char| {
        c.is_alphanumeric()
            && !unicode_normalization::char::is_combining_mark(c)
            && !matches!(c, '\u{24b6}'..='\u{24e9}' | '\u{1f130}'..='\u{1f149}'
                | '\u{1f150}'..='\u{1f169}' | '\u{1f170}'..='\u{1f189}')
    };
    if !seen.chars().any(letter) {
        return String::new();
    }
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The reason for a Warned edit, or why it is not made.
pub(crate) fn reason(p: &Project, label: &str, found: &[Found]) -> Result<(String, Via)> {
    let Some(o) = p.given_override() else {
        let message = not_made(p, label, &whole(p, found));
        return Err(unmade(p, label, found, message));
    };
    crate::secrets::keep(&o.reason)?;
    match worded(&o.reason) {
        Ok(reason) => Ok((reason, o.via)),
        Err(message) => Err(unmade(p, label, found, message.into())),
    }
}

/// The words of a reason, or what is wrong with them.
fn worded(typed: &str) -> std::result::Result<String, &'static str> {
    let reason = said(typed);
    if reason.is_empty() || reason.starts_with("--") {
        return Err("Not made: an override needs a reason. Say why after --override.");
    }
    if reason.chars().count() > LONGEST {
        return Err("Not made: a reason is at most 500 characters.");
    }
    Ok(reason)
}

/// Other words for a reason on record, refused as a new one would be.
pub(crate) fn a_reason(p: &Project, typed: &str) -> Result<String> {
    crate::secrets::keep(typed)?;
    worded(typed).map_err(|message| p.refuse(3, message.into()))
}

/// The number of an `o-<n>` id.
pub(crate) fn number(id: &str) -> u64 {
    id.strip_prefix("o-")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

pub(crate) fn counter(p: &Project) -> std::path::PathBuf {
    p.path(STUDIO_DIR).join("undo").join("override-ids")
}

/// The highest number an id of this project has had: what was last given out,
/// what the file holds, and what its saved versions hold.
fn last_id(p: &Project, now: &[Record]) -> u64 {
    let given = std::fs::read_to_string(counter(p))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let name = p.root().file_name().unwrap_or_default().to_string_lossy();
    let versions = format!("refs/studio/{}/", crate::art::slug(&name));
    let saved = git_in(
        p.root(),
        &["for-each-ref", "--format=%(refname)", &versions],
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|r| file_at(p.root(), r, &path()).ok().flatten())
    .filter_map(|b| serde_json::from_slice::<Vec<Record>>(&b).ok())
    .flatten()
    .map(|r| number(&r.id))
    .max()
    .unwrap_or(0);
    now.iter()
        .map(|r| number(&r.id))
        .max()
        .unwrap_or(0)
        .max(given)
        .max(saved)
}

/// One record for each finding.
pub(crate) fn new_records(
    p: &Project,
    now: &[Record],
    found: &[Found],
    label: &str,
    address: &str,
    (reason, via): &(String, Via),
) -> Vec<Record> {
    let last = last_id(p, now);
    let at = now_utc();
    // A program text's id is no address of a part.
    let address = if address.contains('#') { address } else { "" };
    found
        .iter()
        .zip(last + 1..)
        .map(|(f, n)| Record {
            id: format!("o-{n}"),
            path: f.path.clone(),
            kind: f.kind.into(),
            address: address.into(),
            edit: label.into(),
            reason: reason.clone(),
            via: via.name().into(),
            at: at.clone(),
            after: f.after.clone(),
            lost: vec![],
            left: vec![],
            unseen: false,
            act: format!("o-{}", last + 1),
            log: vec![Entry::new(What::Given, p.who(), via.name(), &at, reason)],
        })
        .collect()
}

/// Remember the ids given out, so that none is used again.
pub(crate) fn keep_ids(p: &Project, made: &[Record]) -> Result<()> {
    if let Some(last) = made.iter().map(|r| number(&r.id)).max() {
        std::fs::write(counter(p), last.to_string())?;
    }
    Ok(())
}

/// The clock of the tests, in a build with debug assertions only.
fn set_clock() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("STUDIO_NOW").ok()
}

/// Now, as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn now_utc() -> String {
    set_clock().unwrap_or_else(|| {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let day = secs % 86_400;
        format!(
            "{}T{:02}:{:02}:{:02}Z",
            crate::export::date_of(secs),
            day / 3600,
            day / 60 % 60,
            day % 60
        )
    })
}

// ---------------------------------------------------------------------- core

/// The name of the workspace crate that holds `path`.
fn crate_of(p: &Project, path: &str) -> String {
    let Some(dir) = p
        .manifest()
        .crates
        .iter()
        .map(|c| c.0.trim_end_matches('/'))
        .filter(|d| path.strip_prefix(d).is_some_and(|r| r.starts_with('/')))
        .max_by_key(|d| d.len())
    else {
        return "workspace".into();
    };
    p.base()
        .and_then(|b| {
            file_at(p.root(), b, &format!("{dir}/Cargo.toml"))
                .ok()
                .flatten()
        })
        .and_then(|b| String::from_utf8(b).ok()?.parse::<toml::Table>().ok())
        .and_then(|t| Some(t.get("package")?.get("name")?.as_str()?.to_owned()))
        .unwrap_or_else(|| dir.rsplit('/').next().unwrap_or(dir).to_owned())
}

/// The line of the first byte that differs.
fn first_change(before: &[u8], after: &[u8]) -> usize {
    let at = before
        .iter()
        .zip(after)
        .position(|(a, b)| a != b)
        .unwrap_or(before.len().min(after.len()));
    before.iter().take(at).filter(|&&c| c == b'\n').count() + 1
}

/// Where a change is in the core: path and line. `words` are the places of the
/// words that change, as byte offsets; a change that is not of words is at the
/// first line it changes in each file.
pub(crate) fn core_places(
    p: &Project,
    changed: &journal::Files,
    words: &[(String, usize)],
) -> Vec<(String, usize)> {
    if p.look_only() {
        return vec![];
    }
    let mut out = BTreeSet::new();
    for (path, (b, a)) in changed {
        if path.starts_with(".studio/") || p.manifest().zone_of(path) != Zone::Core {
            continue;
        }
        let was = b.as_deref().unwrap_or_default();
        let lines: Vec<usize> = words
            .iter()
            .filter(|w| w.0 == *path)
            .map(|w| was.iter().take(w.1).filter(|&&c| c == b'\n').count() + 1)
            .collect();
        if lines.is_empty() {
            out.insert((
                path.clone(),
                first_change(was, a.as_deref().unwrap_or_default()),
            ));
        }
        out.extend(lines.into_iter().map(|l| (path.clone(), l)));
    }
    out.into_iter().collect()
}

/// One more than the highest number any order folder has.
fn next_order(dir: &std::path::Path) -> u64 {
    let number = |name: &str| -> Option<u64> {
        let (date, n) = (name.get(..11)?, name.get(11..)?);
        let dated = date.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 | 10 => c == b'-',
            _ => c.is_ascii_digit(),
        });
        if !dated || n.len() < 3 || !n.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        n.parse().ok()
    };
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| number(&e.file_name().to_string_lossy()))
        .max()
        .unwrap_or(0)
        + 1
}

/// Write the work order, and say that the edit is not made.
pub(crate) fn core_refusal(
    p: &Project,
    label: &str,
    places: &[(String, usize)],
    words: Option<&(String, String)>,
) -> StudioError {
    let body = |nnn: &str, name: &str| {
        let mut text = format!(
            "# Core work order {nnn}\n\nProject: {name}\nSource: commit {}\nAsked in Studio: {label}\n",
            p.base().unwrap_or("none")
        );
        for (path, line) in places {
            text += &format!("In the core: {path}:{line} ({})\n", crate_of(p, path));
        }
        text += &match words {
            Some((was, new)) => format!("What would change: “{was}” → “{new}”\n"),
            None => "What would change: see the edit\n".into(),
        };
        text += "Why Studio did not make it: the places above are in the wallet's core. Studio never changes the core.\n\nFor the wallet team: decide whether to make this change, and make it in the wallet repository through its own review.\n";
        // The crate Studio changes words in: the first free one that has words.
        let free = p.manifest().words.dirs.iter().find_map(|d| {
            let dir = d.strip_suffix("/src")?;
            (p.manifest().zone_of(&format!("{dir}/")) == Zone::Free).then_some(dir)
        });
        if let (Some(_), Some(free)) = (words, free) {
            text += &format!(
                "These words live in a core file. If the wallet shows them as words, moving them to {free} lets Studio change them next time.\n"
            );
        }
        text
    };
    let said = named(label);
    match write_order(p, body) {
        Ok(order) => {
            let more = match places.len() {
                0 | 1 => String::new(),
                n => format!(" and {} more", n - 1),
            };
            let first = places
                .first()
                .map(|(f, l)| format!("{f}:{l}"))
                .unwrap_or_default();
            p.refuse(
                2,
                format!(
                    "Not made: {said} would change the wallet's core ({first}{more}). Studio never changes the core.\nA core work order for the wallet team is in {}.",
                    order.display()
                ),
            )
        }
        Err(e) => e,
    }
}

/// The records and the entries can be read; a missing file is empty. Nothing
/// is written over one that cannot.
pub fn readable(p: &Project) -> Result<()> {
    type Check = fn(&[u8]) -> bool;
    fn parses<T: serde::de::DeserializeOwned>(b: &[u8]) -> bool {
        serde_json::from_slice::<T>(b).is_ok()
    }
    // A log whose first entry is not `given` is no log.
    fn logged(b: &[u8]) -> bool {
        serde_json::from_slice::<Vec<Record>>(b).is_ok_and(|all| {
            (all.iter()).all(|r| r.log.first().is_none_or(|e| e.what == What::Given))
        })
    }
    let files: [(String, Check); 3] = [
        (path(), logged),
        (crate::made::path(), parses::<crate::made::Made>),
        (crate::wishes::path(), parses::<Vec<crate::wishes::Wish>>),
    ];
    for (file, ok) in files {
        let fine = match std::fs::read(p.path(&file)) {
            Ok(b) => ok(&b),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        if !fine {
            return Err(StudioError(format!(
                "{file} is not readable. Nothing was changed. Correct the file, or load a saved version ({} load \"<NAME>\").",
                p.command()
            )));
        }
    }
    Ok(())
}

/// One line of Review.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ReviewRow {
    pub group: String,
    pub text: String,
    pub path: String,
    pub address: String,
}

/// What the zone check and `standing` find, each as a line with what to do; the
/// lines are worked out each time, never stored (SP-9).
pub fn review(p: &Project) -> Vec<ReviewRow> {
    let mut rows = needing(p);
    // The first card in the window must also name outstanding confirmations.
    // Keep any per-file actions first and keep their paths paired with them.
    if p.is_in_window()
        && let Ok(list) = reasons::list(p, "to-confirm")
        && !list.rows.is_empty()
    {
        rows.retain(|r| r.text != "Nothing needs a decision.");
        let n = list.rows.len();
        let plural = if n == 1 { "" } else { "s" };
        rows.push(row(
            "Needs a decision",
            format!("{n} reason{plural} to confirm before hand-over. Open Reasons."),
            "",
            "",
        ));
    }
    // The card of the reasons: the count (T-13); the rows are in their tab.
    let count = reasons::count_line(p).unwrap_or_else(|| "There are no overrides.".into());
    rows.push(row("Reasons", count, "", ""));
    let orders = order_rows(p);
    if orders.is_empty() {
        let none = "There are no core work orders.";
        rows.push(row("Core work orders", none.into(), "", ""));
    }
    rows.extend(orders);
    rows
}

fn row(group: &str, text: String, path: &str, address: &str) -> ReviewRow {
    ReviewRow {
        group: group.into(),
        text,
        path: path.to_owned(),
        address: address.to_owned(),
    }
}

/// One row for each core work order, by number.
pub(crate) fn order_rows(p: &Project) -> Vec<ReviewRow> {
    let mut rows: Vec<(u64, ReviewRow)> =
        std::fs::read_dir(crate::export::exports_dir(p).join("core"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let text = std::fs::read_to_string(e.path().join("core-order.md")).ok()?;
                let after = |start: &str| text.lines().find_map(|l| l.strip_prefix(start));
                let nnn = after("# Core work order ")?;
                let label = after("Asked in Studio: ").unwrap_or("");
                let path = format!(
                    "studio-exports/core/{}/core-order.md",
                    e.file_name().to_string_lossy()
                );
                let of = row("Core work orders", format!("{nnn} {label}"), &path, "");
                Some((nnn.parse().unwrap_or(0), of))
            })
            .collect();
    rows.sort_by(|a, b| (a.0, &a.1.path).cmp(&(b.0, &b.1.path)));
    rows.into_iter().map(|r| r.1).collect()
}

/// The lines that need a decision.
fn needing(p: &Project) -> Vec<ReviewRow> {
    let needs =
        |text: String, path: &str, address: &str| row("Needs a decision", text, path, address);
    let nothing = || vec![needs("Nothing needs a decision.".into(), "", "")];
    // A project from before the split has no zones.
    if p.look_only() {
        return nothing();
    }
    match to_decide(p) {
        Ok(rows) if rows.is_empty() => nothing(),
        Ok(rows) => rows,
        Err(e) => vec![needs(
            format!(
                "The zone check could not run ({e}), so Studio cannot say what needs a decision."
            ),
            "",
            "",
        )],
    }
}

/// The lines that need a decision: none when nothing does.
pub(crate) fn to_decide(p: &Project) -> Result<Vec<ReviewRow>> {
    let needs =
        |text: String, path: &str, address: &str| row("Needs a decision", text, path, address);
    let lines = decisions(p)?;
    if lines.is_empty() {
        return Ok(vec![]);
    }
    let records = records(p);
    let mut taken = BTreeSet::new();
    Ok(lines
        .into_iter()
        // One line for a link, whatever else is true of it.
        .filter_map(|(path, _, text)| {
            if !link_or_repository(p, &path) {
                return Some((path, text));
            }
            let said = crate::hand::take_it_away(&path);
            taken.insert(path.clone()).then_some((path, said))
        })
        .map(|(path, text)| {
            // The last record of the file that names a part.
            let address = (records.iter())
                .rfind(|r| r.path == path && !r.address.is_empty())
                .map_or("", |r| &r.address);
            needs(text, &path, address)
        })
        .collect())
}

/// Whether the project holds no file of its own at `path`, which neither
/// "Keep it" nor "Put it back" takes.
fn link_or_repository(p: &Project, path: &str) -> bool {
    let at = p.path(path);
    at.is_symlink() || at.join(".git").exists()
}

/// Whether this line of "Needs a decision" has "Keep it": a reason keeps a
/// Warned change, never one in the core.
pub fn can_keep(row: &ReviewRow) -> bool {
    can_put_back(row) && !in_the_core(row) && !row.text.starts_with("Only the permissions of ")
}

/// Whether it is about a change in the wallet's core: "Put it back" asks first.
pub fn in_the_core(row: &ReviewRow) -> bool {
    can_put_back(row)
        && ["Now in the core: ", "Changed outside Studio, in the core: "]
            .iter()
            .any(|s| row.text.starts_with(s))
}

/// Whether it has "Put it back": every line about a file.
pub fn can_put_back(row: &ReviewRow) -> bool {
    row.group == "Needs a decision"
        && !row.path.is_empty()
        && row.text != crate::hand::take_it_away(&row.path)
}

/// The core is the last word on its path, after any kind.
const CORE_LINE: &str = "core";

/// Each path and kind that wants a decision, with its line.
fn decisions(p: &Project) -> Result<Vec<(String, String, String)>> {
    let checked = crate::hand::zone_check(p)?;
    // What build refuses and `standing` alone sees is listed too.
    let standing = standing(p)?;
    let mut found: BTreeSet<(String, usize, String)> = BTreeSet::new();
    let mut add = |path: &str, kind: &str| {
        let at = if kind == CORE_LINE {
            usize::MAX
        } else {
            order(kind)
        };
        found.insert((path.to_owned(), at, kind.to_owned()));
    };
    for f in &standing.unmet {
        add(&f.path, f.kind);
    }
    for path in &standing.core {
        add(path, CORE_LINE);
    }
    for line in &checked.problems {
        if let Some((path, kind)) = line
            .strip_prefix("WARNED ")
            .and_then(|l| l.strip_suffix("): changed without an override"))
            .and_then(|l| l.rsplit_once(" ("))
        {
            add(path, kind);
        } else if let Some(path) = line
            .strip_prefix("CORE ")
            .and_then(|l| l.strip_suffix(": changed, and Studio never changes the core"))
        {
            add(path, CORE_LINE);
        } else if let Some((_, path)) = line
            .strip_prefix("REASON ")
            .and_then(|l| l.strip_suffix("): the override has no reason"))
            .and_then(|l| l.split_once(" ("))
        {
            add(path, "reason");
        } else {
            return Err(StudioError(line.clone()));
        }
    }
    let former = former(p);
    let orders = moved_orders(p);
    Ok(found
        .into_iter()
        .map(|(path, _, kind)| {
            let text = match kind.as_str() {
                CORE_LINE if ordered(&orders, &path) => format!(
                    "Now in the core: {path}. Take your edits back (revert-path) or ask the wallet team (a core work order was written)."
                ),
                CORE_LINE => format!(
                    "Changed outside Studio, in the core: {path}. Studio never changes the core; take the change back (revert-path)."
                ),
                // `confirm` keeps no permissions.
                _ if standing.mode_only.contains(&path) => format!(
                    "Only the permissions of {path} changed, and that cannot be kept. To put them back, run: {} revert-path {}",
                    p.command(),
                    crate::project::word(&path)
                ),
                "hand" => format!(
                    "Changed outside Studio: {path}. Studio cannot check this change part by part; say why to keep it."
                ),
                _ if former
                    .as_ref()
                    .is_some_and(|m| !matches!(m.zone_of(&path), Zone::Warned(_))) =>
                {
                    format!("Now needs a reason: {path} is Warned in the newer source.")
                }
                _ => format!("Needs a reason: {path} is Warned and was changed without one."),
            };
            (path, kind, text)
        })
        .collect())
}

/// The zone map of the base before the last time it moved.
fn former(p: &Project) -> Option<Manifest> {
    let slug = crate::art::slug(&p.root().file_name()?.to_string_lossy());
    let at = format!("refs/studio-base-before/{slug}");
    let commit = crate::project::commit_at(p.root(), &at).ok()??;
    let bytes = file_at(p.root(), &commit, crate::zones::FILE).ok()??;
    Manifest::parse(&bytes).ok()
}

const MOVED: &str = "Asked in Studio: edits made before this file moved into the core";

/// The work orders written for files that moved into the core.
fn moved_orders(p: &Project) -> Vec<String> {
    std::fs::read_dir(crate::export::exports_dir(p).join("core"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("core-order.md")).ok())
        .filter(|t| t.lines().any(|l| l == MOVED))
        .collect()
}

fn ordered(orders: &[String], path: &str) -> bool {
    let line = format!("In the core: {path} (");
    orders
        .iter()
        .any(|t| t.lines().any(|l| l.starts_with(&line)))
}

/// After the base moved: a work order for each changed file of the project that
/// is in the core now and was not before, one for each path (SP-9 E-1).
pub(crate) fn moved_into_core(p: &Project) -> Result<()> {
    let (Some(former), Some(base)) = (former(p), p.base()) else {
        return Ok(());
    };
    let orders = moved_orders(p);
    for path in standing(p)?.core {
        if former.zone_of(&path) == Zone::Core || ordered(&orders, &path) {
            continue;
        }
        let index = crate::versions::Index::scratch(p)?;
        let given = [path.as_str()];
        if p.path(&path).symlink_metadata().is_ok() {
            index.git(&["--literal-pathspecs", "add", "-N", "-f", "--", given[0]])?;
        }
        let diff = index.git(&[
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            // The same names whatever git is set to.
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            "--",
            given[0],
        ])?;
        write_order(p, |nnn, project| {
            format!(
                "# Core work order {nnn}\n\nProject: {project}\nSource: commit {base}\n{MOVED}\nIn the core: {path} ({})\nWhat would change: see the edit\n```diff\n{diff}```\nWhy Studio cannot keep it: the newer wallet source puts this file in the wallet's core. Studio never changes the core.\n\nFor the wallet team: decide whether to make this change, and make it in the wallet repository through its own review.\n",
                crate_of(p, &path)
            )
        })?;
    }
    Ok(())
}

/// A new work order folder, one past the highest, with `text` of its number and
/// the project's name in it.
fn write_order(p: &Project, text: impl FnOnce(&str, &str) -> String) -> Result<std::path::PathBuf> {
    journal::no_links(p, ["studio-exports/core"])?;
    let dir = crate::export::exports_dir(p).join("core");
    std::fs::create_dir_all(&dir)?;
    let date = set_clock()
        .and_then(|s| s.get(..10).map(str::to_owned))
        .unwrap_or_else(crate::export::today);
    let nnn = format!("{:03}", next_order(&dir));
    let folder = dir.join(format!("{date}-{nnn}"));
    std::fs::create_dir(&folder)?;
    let name = p.root().file_name().unwrap_or_default().to_string_lossy();
    let order = folder.join("core-order.md");
    std::fs::write(&order, text(&nnn, &name))?;
    Ok(order)
}

/// How the project stands against its base.
pub struct Standing {
    /// The findings no record meets.
    pub unmet: Vec<Found>,
    /// The Core paths that changed.
    pub core: Vec<String>,
    /// The paths whose bytes are the base's: only their file mode changed.
    pub mode_only: BTreeSet<String>,
}

/// The findings and Core paths of the project's files as they are now, as the
/// zone check reads them.
pub fn standing(p: &Project) -> Result<Standing> {
    let mut out = Standing {
        unmet: vec![],
        core: vec![],
        mode_only: BTreeSet::new(),
    };
    let Some(base) = p.base().filter(|_| !p.look_only()) else {
        return Ok(out);
    };
    // An index made from HEAD: what the project's own holds hides nothing.
    let index = crate::versions::Index::scratch(p)?;
    let names = |args: &[&str]| -> Result<Vec<String>> {
        Ok(index
            .git(args)?
            .split_terminator('\0')
            .map(str::to_owned)
            .collect())
    };
    let mut paths: BTreeSet<String> =
        names(&["diff", "--name-only", "-z", "--no-renames", base, "--"])?
            .into_iter()
            .collect();
    // The new files the build's check sees: in every folder what git does not
    // ignore, and in the source's own folders what it ignores too.
    paths.extend(names(&["ls-files", "-o", "-z", "--exclude-standard"])?);
    paths.extend(crate::versions::ignored_sources(&index)?);
    // Studio's own exports, the top folder only, are no part of the project.
    let exports = crate::export::exports_dir(p);
    let exports = exports.strip_prefix(p.root()).unwrap_or(&exports);
    let mut changed = journal::Files::new();
    for path in paths {
        if path.starts_with(".studio/") || Path::new(&path).starts_with(exports) {
            continue;
        }
        // A nested repository is listed as a folder.
        let path = path.trim_end_matches('/').to_owned();
        let was = file_at(p.root(), base, &path)?;
        // As the zone check reads it: a link is the path it points to, not
        // what is there.
        let mut is = match std::fs::read_link(p.path(&path)) {
            Ok(to) => Some(to.into_os_string().into_encoded_bytes()),
            Err(_) => std::fs::read(p.path(&path)).ok(),
        };
        if was.is_none() && is.is_none() && p.path(&path).symlink_metadata().is_ok() {
            is = Some(vec![]);
        }
        if was != is {
            changed.insert(path, (was, is));
        } else if was.is_some() && crate::hand::mode_differs_from(p, base, &path)? {
            out.mode_only.insert(path.clone());
            changed.insert(path, (was, is));
        }
    }
    let mut found = findings(p, &changed, &[])?;
    let entries = crate::made::read(p);
    for (path, (_, is)) in &changed {
        match p.manifest().zone_of(path) {
            Zone::Core => out.core.push(path.clone()),
            Zone::Free => {
                let value = crate::made::value(is.as_deref());
                if entries.get(path) != Some(&value) {
                    found.push(Found {
                        path: path.clone(),
                        kind: "hand",
                        after: value,
                    });
                }
            }
            // The zone map finds nothing where the bytes are the same.
            Zone::Warned(kind) => {
                if out.mode_only.contains(path) && !found.iter().any(|f| &f.path == path) {
                    found.push(Found {
                        path: path.clone(),
                        kind,
                        after: crate::made::value(is.as_deref()),
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| (&a.path, order(a.kind)).cmp(&(&b.path, order(b.kind))));
    let records = records(p);
    found.retain(|f| {
        !records.iter().any(|r| {
            r.path == f.path
                && r.kind == f.kind
                && r.after == f.after
                && !said(&r.reason).is_empty()
        })
    });
    out.unmet = found;
    Ok(out)
}

/// The cases every cover must fail closed on.
#[cfg(test)]
mod cover_tests {
    use super::*;
    use crate::reasons::{Entry, What};
    use crate::who::Who;

    const AT: &str = "wallet.slint#RingCard/7";

    fn record(kind: &str) -> Record {
        Record {
            id: "o-1".into(),
            kind: kind.into(),
            address: AT.into(),
            reason: "because".into(),
            lost: vec!["a: words (1)".into()],
            left: vec!["f 00".into()],
            ..Record::default()
        }
    }

    /// Each way a record can be no cover.
    fn spoiled(kind: &str) -> Vec<(&'static str, Record)> {
        let with = |f: &dyn Fn(&mut Record)| {
            let mut r = record(kind);
            f(&mut r);
            r
        };
        vec![
            ("empty list", with(&|r| r.lost.clear())),
            ("empty reason", with(&|r| r.reason.clear())),
            ("unseen reason", with(&|r| r.reason = "\u{200b} ".into())),
            ("empty address, or gone", with(&|r| r.address.clear())),
            (
                "moved",
                with(&|r| r.address = "wallet.slint#RingCard/8".into()),
            ),
            (
                "renamed",
                with(&|r| r.address = "purse.slint#RingCard/7".into()),
            ),
            ("unknown kind", with(&|r| r.kind = "unknown".into())),
            (
                "other words",
                with(&|r| r.lost = vec!["a: other (1)".into()]),
            ),
        ]
    }

    #[test]
    fn a_record_covers_only_what_it_names_at_its_part() {
        let kind = crate::look::KIND;
        let keys = ["a: words (1)".to_owned()];
        let keys: Vec<&String> = keys.iter().collect();
        let holds = |r: &Record| of_part(r, kind, &[AT, ""]) && names_all(&[r], &keys);
        assert!(holds(&record(kind)));
        for (case, r) in spoiled(kind) {
            assert!(!holds(&r), "{case}");
        }
        // Nothing to name is not all of it named.
        assert!(!names_all(&[&record(kind)], &[]));
        assert!(!names_all(&[], &keys));
    }

    #[test]
    fn a_covered_harm_fails_closed_by_part_and_by_change() {
        let harm = crate::drawn::Harm {
            lost: vec![crate::drawn::Lost {
                screen: "a".into(),
                title: "A".into(),
                text: "words".into(),
                looks: Default::default(),
                count: 1,
                which: [1].into(),
                in_look: Default::default(),
            }],
            undecided: None,
        };
        let left = ["f 00".to_owned()];
        let part = [AT];
        for given in [Given::Part(&part), Given::Change(&left)] {
            let by_change = matches!(given, Given::Change(_));
            let ok = record(crate::drawn::KIND);
            assert!(covers(std::slice::from_ref(&ok), &harm, &given));
            assert!(!covers(&[], &harm, &given), "no record");
            assert!(
                !covers(std::slice::from_ref(&ok), &Default::default(), &given),
                "nothing named is nothing covered"
            );
            for (case, r) in spoiled(crate::drawn::KIND) {
                // A change is known by what it left in the files, wherever the
                // record's part is.
                let elsewhere = ["empty address, or gone", "moved", "renamed"].contains(&case);
                let is = covers(&[r], &harm, &given);
                assert_eq!(is, by_change && elsewhere, "{case}");
            }
        }
        let empty = Given::Change(&[]);
        assert!(!covers(&[record(crate::drawn::KIND)], &harm, &empty));
    }

    #[test]
    fn an_agent_takes_no_reason_that_is_not_waiting() {
        let agent = Who::default();
        let given = Entry::new(What::Given, &agent, "cli", "t", "because");
        let mut waiting = record(crate::look::KIND);
        waiting.log = vec![given.clone()];
        let mut confirmed = waiting.clone();
        confirmed.id = "o-2".into();
        confirmed.act = "o-2".into();
        let person = Who {
            kind: crate::who::Kind::Person,
            ..Who::default()
        };
        let yes = Entry::new(What::Confirmed, &person, "cli", "t", "because");
        confirmed.log.push(yes);
        let mut unlogged = record(crate::look::KIND);
        unlogged.id = "o-3".into();
        unlogged.act = "o-3".into();
        let all = vec![waiting, confirmed, unlogged];
        let left: Vec<String> = (crate::reasons::standing(all, &agent).into_iter())
            .map(|r| r.id)
            .collect();
        // A record from before the logs reads as waiting too.
        assert_eq!(left, ["o-1", "o-3"]);
    }
}
