//! Every edit Studio can make. Each function works out new file contents,
//! writes them, checks that the app still compiles, and either records the
//! change for undo or puts every byte back and says why.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};
use serde::{Deserialize, Serialize};

use crate::flags::{self, Flag, Note, Shown};
use crate::may::Verdict;
use crate::overrides::{self, Overridden};
use crate::project::{Project, Result, STUDIO_DIR, StudioError, err};
use crate::rust_text::{RustIndex, RustText, rust_quote};
use crate::slint_tree::{Elem, Tree, Wrap};
use crate::texts::{self, SlintText};
use crate::{art, check, drawn, journal};

/// What an edit did.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Outcome {
    pub message: String,
    /// What the edit was flagged for.
    pub flags: Vec<String>,
    /// The warning says how many flags there are: they are not said one by one.
    #[serde(skip)]
    pub counted: bool,
    /// Something to know that is not a flag.
    pub warning: Option<String>,
    /// The edited element's address after the edit.
    pub address: Option<String>,
    /// Text set by the program changed: the preview has to be rebuilt.
    pub rebuild: bool,
    /// A file put back stays even if the program no longer compiles.
    #[serde(skip)]
    pub stays: bool,
    /// A line said after everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<&'static str>,
    /// What the reason given was taken for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<Overridden>,
}

impl Outcome {
    /// The flags to say after the edit.
    pub fn told(&self) -> &[String] {
        if self.counted { &[] } else { &self.flags }
    }
}

/// One made edit, listed in the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub label: String,
    pub address: String,
}

const HIDDEN: &str = "/* studio-hidden */";
const END: &str = "/* studio-end */";

const WAS: &str = "/* studio-was ";

pub fn flags_path() -> String {
    format!("{STUDIO_DIR}/flags.json")
}
pub fn notes_path() -> String {
    format!("{STUDIO_DIR}/notes.json")
}
/// What Studio hid, by what the holder saw there at the time.
pub fn hides_path() -> String {
    format!("{STUDIO_DIR}/hides.json")
}
pub fn edits_path() -> String {
    format!("{STUDIO_DIR}/edits.json")
}

fn read_list<T: for<'a> Deserialize<'a>>(p: &Project, f: &str) -> Vec<T> {
    std::fs::read_to_string(p.path(f))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn flags(p: &Project) -> Vec<Flag> {
    read_list(p, &flags_path())
}
pub fn notes(p: &Project) -> Vec<Note> {
    read_list(p, &notes_path())
}
pub fn hides(p: &Project) -> Vec<Hide> {
    read_list(p, &hides_path())
}
pub fn edits(p: &Project) -> Vec<Made> {
    let mut v: Vec<Made> = read_list(p, &edits_path());
    for m in &mut v {
        m.label = crate::yours::reword(p, &m.label);
    }
    v
}

/// Replace ranges of a text; the ranges do not overlap.
pub(crate) fn splice(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = text.to_owned();
    for (r, s) in edits.into_iter().rev() {
        out.replace_range(r, &s);
    }
    out
}

/// How the numbering of a parent's children changes, for addresses kept in
/// notes and flags.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Shift {
    /// A child was put in at this number.
    In(usize),
    /// The child at this number went away.
    Out(usize),
    /// Two children changed places.
    Swap(usize, usize),
}

/// The start of the addresses of an element's children. The file before the
/// `#` may have a `/` of its own.
pub(crate) fn inside(parent: &str) -> String {
    let at = parent.rsplit('#').next().unwrap_or(parent);
    format!("{parent}{}", if at.contains('/') { '.' } else { '/' })
}

pub(crate) fn shifted(address: &str, parent: &str, s: Shift) -> Option<String> {
    let head = inside(parent);
    let Some(rest) = address.strip_prefix(&head) else {
        return Some(address.to_owned());
    };
    let (n, tail) = rest
        .split_once('.')
        .map_or((rest, None), |(n, t)| (n, Some(t)));
    let Ok(n) = n.parse::<usize>() else {
        return Some(address.to_owned());
    };
    let n = match s {
        Shift::In(i) if n >= i => n + 1,
        Shift::Out(i) if n == i => return None,
        Shift::Out(i) if n > i => n - 1,
        Shift::Swap(a, b) if n == a => b,
        Shift::Swap(a, b) if n == b => a,
        _ => n,
    };
    Some(match tail {
        Some(t) => format!("{head}{n}.{t}"),
        None => format!("{head}{n}"),
    })
}

/// A hidden part as it was when hidden: its name and every text that went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hide {
    pub address: String,
    pub name: String,
    pub texts: Vec<String>,
}

/// A change being put together.
pub(crate) struct Change {
    pub(crate) label: String,
    /// What the dialog says the edit will do, where the label does not say it
    /// in full.
    pub(crate) will: Option<String>,
    pub(crate) address: String,
    /// Project path to new content.
    pub(crate) text: BTreeMap<String, String>,
    /// The same files as they were read for it.
    read: BTreeMap<String, String>,
    pub(crate) bytes: BTreeMap<String, Vec<u8>>,
    /// Project paths of files that go away.
    pub(crate) gone: Vec<String>,
    pub(crate) shifts: Vec<(String, Shift)>,
    /// Addresses that start so now start otherwise, or go with their part
    /// (`None`): a screen of yours renamed or deleted.
    pub(crate) renames: Vec<(String, Option<String>)>,
    /// Addresses that start so now start otherwise, at a place already numbered
    /// as after the change: a screen's element that moves to another file.
    pub(crate) landed: Vec<(String, String)>,
    pub(crate) add_flags: Vec<Flag>,
    pub(crate) drop_flags: Vec<(String, String)>,
    add_hides: Vec<Hide>,
    drop_hides: Vec<String>,
    pub(crate) notes: Option<Vec<Note>>,
    /// The element that changes, when `address` is not it.
    pub(crate) on: Option<String>,
    /// One undo step with the change before it, when that is the same kind of
    /// change to the same part.
    joins: bool,
    /// It is only made when no words at all are pushed out or hidden by it.
    fits: bool,
    /// The part whose box it may fill, or lie behind (`true`): a warning there
    /// that does not show now is asked about.
    fills: Option<(String, bool)>,
    /// Not listed among the made edits: a step of another edit.
    pub(crate) quiet: bool,
    /// A screen of yours renamed: its file, and its name before and after,
    /// for the flags that name it.
    pub(crate) retitle: Option<(String, String, String)>,
    /// The id of a screen of yours that is renamed, and its new one; none when
    /// it is deleted.
    pub(crate) screen_id: Option<(String, Option<String>)>,
    pub(crate) promotion: bool,
    /// The Warned findings only the edit knows of (SP-3.3): path and kind.
    own: Vec<(String, &'static str)>,
    /// The warnings really on the screen that a change of look touches, as a
    /// reason records them.
    seen: Vec<String>,
    /// What the running app reads there, for the words of a question alone.
    screen: Vec<flags::Shown>,
    /// Where the words that change stand: path and byte.
    places: Vec<(String, usize)>,
    /// The words as they were and as they are to be.
    words: Option<(String, String)>,
    /// The previous words of each field and what was typed into it.
    typed: Vec<(String, String)>,
    pub(crate) mode: Mode,
    /// Where the text put in a file comes from: the file, and the file read.
    pub(crate) from: Vec<(String, String)>,
}

/// What kind of change it is.
#[derive(Default)]
pub(crate) enum Mode {
    /// Studio changes the parts.
    #[default]
    Edit,
    /// A change made by hand is kept: nothing but records.
    Confirm { found: Vec<overrides::Found> },
    /// A file goes back as it is in the source, core or not.
    Revert,
}

impl Change {
    pub(crate) fn new(label: impl Into<String>, address: impl Into<String>) -> Change {
        Change {
            label: label.into(),
            will: None,
            address: address.into(),
            text: BTreeMap::new(),
            read: BTreeMap::new(),
            bytes: BTreeMap::new(),
            gone: vec![],
            shifts: vec![],
            renames: vec![],
            landed: vec![],
            add_flags: vec![],
            drop_flags: vec![],
            add_hides: vec![],
            drop_hides: vec![],
            notes: None,
            on: None,
            joins: false,
            fits: false,
            fills: None,
            quiet: false,
            retitle: None,
            screen_id: None,
            promotion: false,
            own: vec![],
            seen: vec![],
            screen: vec![],
            places: vec![],
            words: None,
            typed: vec![],
            mode: Mode::Edit,
            from: vec![],
        }
    }

    pub(crate) fn slint(&mut self, t: &Tree, file: &str, edits: Vec<(Range<usize>, String)>) {
        let rel = t.base.ui_rel(file);
        let old = self
            .text
            .get(&rel)
            .cloned()
            .or_else(|| t.files.get(file).map(|f| f.text.clone()))
            .unwrap_or_default();
        if !self.text.contains_key(&rel) {
            self.read.insert(rel.clone(), old.clone());
        }
        self.text.insert(rel, splice(&old, edits));
    }
}

pub(crate) fn list_bytes<T: Serialize>(v: &[T]) -> Result<Option<Vec<u8>>> {
    if v.is_empty() {
        return Ok(None);
    }
    let mut s = serde_json::to_string_pretty(v).map_err(|e| StudioError(e.to_string()))?;
    s.push('\n');
    Ok(Some(s.into_bytes()))
}

/// Write a change, check it, and record it; every byte goes back on a failure.
pub(crate) fn commit(p: &Project, c: Change) -> Result<Outcome> {
    p.clear_refusal();
    p.writable()?;
    // Asked only what it would say (`may`): nothing is written, not even the lock.
    let _l = if p.is_judging() {
        None
    } else {
        let turn = journal::lock(p)?;
        // One left by a program that was killed while this one was open. An app
        // that draws for this edit would wait for our turn to clean it.
        crate::promotion::on_open(p)?;
        Some(turn)
    };
    overrides::readable(p)?;
    // Another edit can have been made while this one waited for its turn.
    for (rel, was) in &c.read {
        if std::fs::read_to_string(p.path(rel)).ok().as_ref() != Some(was) {
            return err("The project changed while this edit waited. Make it again.");
        }
    }
    let revert = matches!(c.mode, Mode::Revert);
    // Putting a file back is a way back: it is never refused for SP-5.
    if !revert {
        p.classified()?;
    }
    // The one point every edit passes: a typed secret is not written, and no
    // later refusal or work order repeats it.
    if matches!(c.mode, Mode::Edit) {
        if let Some(o) = p.given_override() {
            crate::secrets::keep(&o.reason)?;
        }
        let notes: Vec<String> = c.notes.iter().flatten().map(|n| n.text.clone()).collect();
        crate::page::keep_written(p, &c.typed, &c.text, &notes)?;
    }
    let mut files = journal::Files::new();
    fn put_in(p: &Project, files: &mut journal::Files, rel: String, after: Option<Vec<u8>>) {
        let before = std::fs::read(p.path(&rel)).ok();
        if before != after {
            files.insert(rel, (before, after));
        }
    }
    let touched = || {
        let raw = c.bytes.keys().filter(|_| revert);
        c.text.keys().chain(&c.gone).chain(raw)
    };
    let ui = touched().any(|k| k.ends_with(".slint"));
    let rebuild = touched().any(|k| k.ends_with(".rs"));
    for (rel, s) in &c.text {
        if rel.ends_with(".rs") {
            syn::parse_file(s)
                .map_err(|e| StudioError(format!("The new text does not fit in {rel}: {e}")))?;
        }
        put_in(p, &mut files, rel.clone(), Some(s.clone().into_bytes()));
    }
    for (rel, b) in &c.bytes {
        put_in(p, &mut files, rel.clone(), Some(b.clone()));
    }
    for rel in &c.gone {
        put_in(p, &mut files, rel.clone(), None);
    }
    // The core is never written, with a reason or without.
    let core = if revert {
        vec![]
    } else {
        overrides::core_places(p, &files, &c.places)
    };
    if !core.is_empty() {
        if p.is_judging() {
            let mut paths: Vec<String> = core.iter().map(|c| c.0.clone()).collect();
            paths.dedup();
            p.judged(Verdict::Core(paths));
            return Ok(Outcome::default());
        }
        return Err(overrides::core_refusal(
            p,
            &c.label,
            &core,
            c.words.as_ref(),
        ));
    }
    let source = files.clone();
    let promotion = (c.promotion && !p.is_judging())
        .then(|| crate::promotion::question(p, &source))
        .transpose()?;
    let p = promotion.as_ref().unwrap_or(p);
    let move_to = |a: &str| {
        for (from, to) in &c.landed {
            if let Some(rest) = a.strip_prefix(from.as_str())
                && (rest.is_empty() || rest.starts_with('/'))
            {
                return Some(format!("{to}{rest}"));
            }
        }
        let mut a = a.to_owned();
        for (from, to) in &c.renames {
            if let Some(rest) = a.strip_prefix(from.as_str())
                && (rest.is_empty() || rest.starts_with('/'))
            {
                a = format!("{}{rest}", to.as_ref()?);
            }
        }
        c.shifts
            .iter()
            .try_fold(a, |a, (parent, s)| shifted(&a, parent, *s))
    };
    // What was said of a file put back is no longer so.
    let back = |a: &str| {
        revert
            && source.keys().any(|k| {
                a.strip_prefix(k.strip_prefix(&p.ui_rel("")).unwrap_or(k.as_str()))
                    .is_some_and(|r| r.starts_with('#'))
            })
    };
    let mut fl: Vec<Flag> = flags(p)
        .into_iter()
        .filter(|f| !back(&f.address))
        .filter(|f| {
            !c.drop_flags
                .iter()
                .any(|(a, k)| *a == f.address && *k == f.kind)
        })
        .filter_map(|mut f| {
            if let Some((file, old, new)) = &c.retitle
                && f.address.starts_with(&format!("{file}#"))
            {
                f.text = f
                    .text
                    .replace(&format!("on “{old}”"), &format!("on “{new}”"));
            }
            f.address = move_to(&f.address)?;
            Some(f)
        })
        .collect();
    for f in &c.add_flags {
        if let Some(old) = fl
            .iter_mut()
            .find(|o| o.address == f.address && o.kind == f.kind)
        {
            // What the button did at first stays the thing to know.
            if f.kind != "button" {
                old.text.clone_from(&f.text);
            }
        } else {
            fl.push(f.clone());
        }
    }
    put_in(p, &mut files, flags_path(), list_bytes(&fl)?);
    let mut hs: Vec<Hide> = hides(p)
        .into_iter()
        .filter(|h| !c.drop_hides.contains(&h.address) && !back(&h.address))
        .filter_map(|mut h| {
            h.address = move_to(&h.address)?;
            Some(h)
        })
        .collect();
    for h in &c.add_hides {
        hs.retain(|o| o.address != h.address);
        hs.push(h.clone());
    }
    put_in(p, &mut files, hides_path(), list_bytes(&hs)?);
    let mut no = c.notes.clone().unwrap_or_else(|| notes(p));
    // A note on a part of a deleted screen of yours goes with it.
    no.retain(|n| {
        !c.renames
            .iter()
            .any(|(f, t)| t.is_none() && n.address.starts_with(f.as_str()))
    });
    for n in &mut no {
        if let Some(a) = move_to(&n.address) {
            n.address = a;
        }
    }
    put_in(p, &mut files, notes_path(), list_bytes(&no)?);
    // A wish follows its part; one whose part goes is kept, with no place.
    let mut wishes = crate::wishes::read(p);
    let mut moved = false;
    for w in wishes.iter_mut() {
        if !w.address.is_empty() {
            let to = move_to(&w.address).unwrap_or_default();
            moved |= to != w.address;
            w.address = to;
        }
        // Its screen has another id, or is gone: a new screen may take the old
        // one.
        if let Some((old, new)) = &c.screen_id
            && !w.screen_gone
            && w.screen == *old
        {
            match new {
                Some(n) => w.screen.clone_from(n),
                None => w.screen_gone = true,
            }
            moved = true;
        }
    }
    if moved {
        put_in(p, &mut files, crate::wishes::path(), list_bytes(&wishes)?);
    }
    if files.is_empty() && !matches!(c.mode, Mode::Confirm { .. }) {
        return err("That is how it is already. Nothing was changed.");
    }
    // The reasons that can stand for this edit, each at its part's address after
    // it, as `c.address` is. So one for the part that stood where a new one is
    // put now stands elsewhere. What is taken out of a group is known by the
    // group alone, so no reason for another part of it stands.
    let stand: Vec<overrides::Record> = if c.shifts.iter().any(|s| matches!(s.1, Shift::Out(_))) {
        vec![]
    } else {
        (crate::reasons::standing(overrides::records(p), p.who()).into_iter())
            .filter_map(|mut r| {
                r.address = move_to(&r.address)?;
                Some(r)
            })
            .collect()
    };
    let computed;
    // The warnings whose look this edit changes (the spec 7.1, rules 1 and 2).
    let mut look = None;
    let mut seen = vec![];
    let found: &[overrides::Found] = match &c.mode {
        Mode::Confirm { found } => found,
        Mode::Edit if !p.look_only() => {
            let mut own = c.own.clone();
            if ui {
                let known = (c.seen.as_slice(), c.screen.as_slice());
                let at = &c.address;
                (look, seen) =
                    crate::look::asked(p, &source, &move_to, &stand, at, known, &mut own)?;
            }
            computed = overrides::findings(p, &source, &own)?;
            if p.is_judging() {
                p.judged(match waiting(p, &computed)? {
                    Some(path) => Verdict::NotNow(path.clone()),
                    None if computed.is_empty() => Verdict::Free,
                    None => Verdict::Reason(computed),
                });
                return Ok(Outcome::default());
            }
            no_earlier_change(p, &computed)?;
            // Give the complete known question before starting a renderer.
            // A reply still goes through the entire drawing check below.
            if p.promotion.is_some() && !computed.is_empty() && p.given_override().is_none() {
                let loss = look.as_ref().map(crate::look::Touched::sentence);
                p.set_will(match &loss {
                    Some(s) => Some(overrides::will_with(c.will.as_deref(), &c.label, s)),
                    None => c.will.clone(),
                });
                p.set_loss(loss);
                overrides::reason(p, &c.label, &computed)?;
            }
            &computed
        }
        _ => &[],
    };
    // What reads the source as it was, before the edit is tried.
    let entries = entries(p, &c, &source)?;
    let wide = if ui {
        let on = move_to(c.on.as_ref().unwrap_or(&c.address));
        Tree::load(p)
            .ok()
            .and_then(|t| crate::screens::spread(p, &t, &on?))
    } else {
        None
    };
    let modes = journal::modes(p, &source);
    // Not looked at: a change kept by hand, which needs a reason whatever it is,
    // and a file put back as the wallet has it.
    let looks = matches!(c.mode, Mode::Edit) && p.draws();
    let before = if looks {
        if c.promotion {
            drawn::promotion_ready(p)?;
        }
        drawn::before(p, &source, c.words.as_ref().map(|w| w.0.as_str()))?
    } else {
        None
    };
    let checked_drawing = before.is_some();
    let mut trial = None;
    let mut harm = drawn::Harm::default();
    // The warnings the edit pushes out of sight (7.1 rule 3).
    let mut sight = None;
    // Why the sight was not looked at, where something else is asked about too.
    let mut unlooked = None;
    if let Some(before) = before {
        journal::no_links(p, source.keys().map(String::as_str))?;
        let candidate = if c.promotion {
            Some(crate::promotion::Candidate::prepare(p, &source)?)
        } else {
            trial = Some(Trial::write(p, &source, &modes)?);
            None
        };
        let p = candidate.as_ref().map_or(p, |(_, copy)| copy);
        if candidate.is_some() {
            drawn::promotion_ready(p)?;
        }
        // What the edit takes away on purpose is asked about by its own rules: on
        // an original screen those know warnings only, not a state or an amount.
        let asked = |h: &&Hide| {
            let file = h.address.split('#').next().unwrap_or_default();
            c.own.iter().any(|o| o.1 != "bridge")
                || p.manifest().yours_screen(file) && !crate::variants::watched_file(p, file)
        };
        let taken: Vec<String> = c
            .add_hides
            .iter()
            .filter(asked)
            .map(|h| h.address.clone())
            .chain(c.shifts.iter().filter_map(|(parent, s)| match s {
                Shift::Out(n) => Some(child(parent, *n)),
                _ => None,
            }))
            .collect();
        let gone = |a: &str| taken.iter().any(|g| within(a, g));
        let how = drawn::Between {
            moved: &move_to,
            gone: &gone,
            missing: true,
            every: c.fits,
        };
        let checked;
        (checked, harm) = std::thread::scope(|s| {
            let check = ui.then(|| s.spawn(|| check::check_ui(p, &BTreeMap::new())));
            let harm = before.harm(p, &how);
            let checked = check.map_or(Ok(()), |c| {
                c.join()
                    .unwrap_or_else(|_| err("the compile check stopped"))
            });
            (checked, harm)
        });
        if let Err(e) = checked {
            return err(would_not_build(&e));
        }
        if c.fits && !harm.lost.is_empty() {
            return err(TOO_BIG);
        }
        // Longer words fill their box as a larger size does.
        let longer = (c.words.as_ref()).is_some_and(|(was, is)| is.len() > was.len());
        let fills = (c.fills.clone()).or_else(|| longer.then(|| (c.address.clone(), false)));
        if harm.none()
            && let Some((at, behind)) = fills
        {
            harm.undecided = before.undrawn(&at, behind);
        }
        if harm.none() {
            harm.undecided = before.unshown(&c.address, !c.add_hides.is_empty());
        }
        match before.pushed(p, &harm) {
            Ok(s) => sight = s,
            Err(e) if harm.none() => harm.undecided = Some(e),
            Err(e) => unlooked = Some(e),
        }
    }
    // A record that does not say the warning was out of sight does not stand
    // for one that is.
    let out = sight.as_ref().filter(|s| {
        let of: Vec<&overrides::Record> = (stand.iter())
            .filter(|r| r.unseen && overrides::of_part(r, crate::look::KIND, &[&c.address]))
            .collect();
        !overrides::names_all(&of, &s.keys.iter().collect::<Vec<_>>())
    });
    // What was not looked at, no reason given before covers.
    let known = unlooked.is_none()
        && (harm.none()
            || overrides::covers(&stand, &harm, &overrides::Given::Part(&[&c.address])));
    let mut all: Vec<overrides::Found> = vec![];
    if !known {
        // Where the same text can no longer be read, only that is asked.
        let lost = harm.lost.iter().map(|l| l.text.as_str()).collect();
        let was = look.is_some();
        look = look.and_then(|l: crate::look::Touched| l.but(&lost));
        let dropped = was && look.is_none();
        all.extend(
            (found.iter())
                .filter(|f| !(dropped && f.kind == crate::look::KIND))
                .map(overrides::Found::again),
        );
        all.push(overrides::Found::covered(drawn::path_of(&source)));
    } else if out.is_some() {
        all.extend(found.iter().map(overrides::Found::again));
    }
    if out.is_some() && !all.iter().any(|f| f.kind == crate::look::KIND) {
        all.push(overrides::Found::look(drawn::path_of(&source)));
    }
    let found = if all.is_empty() { found } else { &all };
    // The look, then the sight, then what is covered.
    let said: Vec<String> = (look.iter().map(crate::look::Touched::sentence))
        .chain(out.map(crate::unseen::Sight::sentence))
        .chain((!known).then(|| harm.sentence()))
        .chain(unlooked.map(|e| {
            let why = e.trim_end_matches('.');
            format!("Studio could not see whether a warning is pushed out of sight: {why}.")
        }))
        .collect();
    let loss = (!said.is_empty()).then(|| said.join(" "));
    p.set_will(match &loss {
        Some(s) => Some(overrides::will_with(c.will.as_deref(), &c.label, s)),
        None => c.will.clone(),
    });
    p.set_loss(loss);
    // A reason covers only the findings the dialog showed.
    crate::promotion::unchanged(p, &source)?;
    overrides::as_shown(p, &c.label, found)?;
    // A record goes with its part, as a flag does.
    let was = overrides::records(p);
    let mut records: Vec<overrides::Record> = was
        .iter()
        .filter(|r| !revert || !source.contains_key(&r.path))
        .filter(|r| {
            !c.drop_flags
                .iter()
                .any(|(a, k)| *a == r.address && *k == r.kind)
                // Showing a warning again takes back its hide, not its looks.
                || matches!(r.kind.as_str(), "warning-hidden" | "bridge")
                    && !r.edit.starts_with("Hid ")
        })
        .cloned()
        .collect();
    for r in records.iter_mut().filter(|r| !r.address.is_empty()) {
        r.address = move_to(&r.address).unwrap_or_default();
    }
    let mut made = vec![];
    let mut said = vec![];
    if !found.is_empty() {
        let given = overrides::reason(p, &c.label, found)?;
        made = overrides::new_records(p, &was, found, &c.label, &c.address, &given);
        for r in made.iter_mut().filter(|r| r.kind == drawn::KIND) {
            r.lost = harm.keys();
            r.left = drawn::seal(&source);
        }
        for r in made.iter_mut().filter(|r| r.kind == crate::look::KIND) {
            r.lost = look.as_ref().map_or_else(Vec::new, |l| l.keys.clone());
            // Words on the screen that nobody may keep are not named, so the
            // reason does not hold for them later.
            let kept = seen.iter().filter(|w| !crate::secrets::holds_secret(w));
            r.lost.extend(kept.cloned());
            // The keys of rules 1 and 2 and of rule 3 have the same form.
            for key in sight.iter().flat_map(|s| &s.keys) {
                if !r.lost.contains(key) {
                    r.lost.push(key.clone());
                }
            }
            // A record that replaces one with the mark keeps it.
            r.unseen = sight.is_some()
                || was.iter().any(|w| {
                    w.unseen && w.kind == r.kind && w.address == r.address && w.path == r.path
                });
        }
        said = made
            .iter()
            .map(|r| overrides::Overridden {
                path: r.path.clone(),
                kind: r.kind.clone(),
                reason: r.reason.clone(),
            })
            .collect();
        records.extend(made.iter().cloned());
    }
    put_in(p, &mut files, overrides::path(), list_bytes(&records)?);
    let label = match &wide {
        Some(w) => format!("{}. {w}", c.label),
        None => c.label.clone(),
    };
    let mut ed = edits(p);
    let joins = c.joins
        && (ed.last()).is_some_and(|l| l.address == c.address && l.label == label)
        && journal::last(p).as_ref() == Some(&c.label)
        // Not over a change made by hand since: Undo would take it away.
        && journal::as_left(p, &files);
    if !joins && !c.quiet {
        ed.push(Made {
            label: label.clone(),
            address: c.address.clone(),
        });
    }
    put_in(p, &mut files, edits_path(), list_bytes(&ed)?);

    // Every file the change writes, before the first is.
    let record = crate::made::path();
    let kept = (!entries.is_empty()).then_some(record.as_str());
    journal::no_links(p, files.keys().map(String::as_str).chain(kept))?;
    // `files` has Studio's own besides, which are written now.
    let modes = [modes.clone(), journal::modes(p, &files)].concat();
    if let Some(t) = trial {
        t.keep();
    }
    let write = |after: bool| -> Result<()> {
        for (rel, (b, a)) in &files {
            journal::put(p, rel, if after { a } else { b }.as_deref())?;
        }
        crate::made::apply(p, &entries, !after)
    };
    let was = journal::with_own(p, &files);
    let mut warning = None;
    journal::all_or_nothing(p, &c.label, &was, &modes, || {
        write(true)?;
        if ui
            && !checked_drawing
            && p.compiles()
            && let Err(e) = check::check_ui(p, &BTreeMap::new())
        {
            // A file put back stays: the others changed with it go back next.
            if revert {
                warning = Some(crate::hand::does_not_compile(p));
            } else {
                write(false)?;
                return Ok(Err(would_not_build(&e)));
            }
        }
        overrides::keep_ids(p, &made)?;
        if joins {
            journal::join(p, &files, &entries)?;
        } else {
            journal::record(p, &c.label, &files, &entries, modes.clone())?;
        }
        Ok(Ok(()))
    })?
    .or_else(err)?;
    Ok(Outcome {
        overrides: said,
        counted: false,
        last: None,
        message: format!("{}.", label.trim_end_matches('.')),
        flags: c.add_flags.iter().map(|f| f.text.clone()).collect(),
        warning,
        address: Some(c.address).filter(|a| !a.is_empty()),
        rebuild,
        stays: revert,
    })
}

fn would_not_build(e: &StudioError) -> String {
    format!("That edit would stop the app from building, so it was taken back. ({e})")
}

/// Whether address `a` is `part` or inside it.
fn within(a: &str, part: &str) -> bool {
    a == part || a.starts_with(&inside(part))
}

/// An edit's files, written to be looked at. They go back as they were unless
/// the edit is made.
struct Trial<'a> {
    p: &'a Project,
    files: &'a journal::Files,
    modes: &'a journal::Modes,
    made: bool,
}

impl<'a> Trial<'a> {
    fn write(
        p: &'a Project,
        files: &'a journal::Files,
        modes: &'a journal::Modes,
    ) -> Result<Trial<'a>> {
        let t = Trial {
            p,
            files,
            modes,
            made: false,
        };
        for (rel, (_, a)) in files {
            journal::put(p, rel, a.as_deref())?;
        }
        Ok(t)
    }

    fn keep(mut self) {
        self.made = true;
    }
}

impl Drop for Trial<'_> {
    fn drop(&mut self) {
        if !self.made {
            // Best effort: what cannot be written back is left to the next edit,
            // which refuses a file that is not as Studio left it.
            let _ = journal::put_back(self.p, self.files, self.modes);
        }
    }
}

/// The first file of `found` that already has a change of the same kind with no
/// reason.
fn waiting<'a>(p: &Project, found: &'a [overrides::Found]) -> Result<Option<&'a String>> {
    if found.is_empty() {
        return Ok(None);
    }
    let standing = overrides::standing(p)?;
    Ok(found
        .iter()
        .filter(|f| {
            // A changed mode alone is nothing a record would take in.
            !standing.mode_only.contains(&f.path)
                && standing
                    .unmet
                    .iter()
                    .any(|u| u.path == f.path && u.kind == f.kind)
        })
        .map(|f| &f.path)
        .min())
}

/// A Warned edit is not made over a change of the same kind that has no
/// reason: its record would take that change in.
fn no_earlier_change(p: &Project, found: &[overrides::Found]) -> Result<()> {
    let Some(path) = waiting(p, found)? else {
        return Ok(());
    };
    let start = format!("Not made: {path} already has a change with no reason given.");
    // Put back, it would lose the promoted screens' places, and this edit with them.
    if crate::yours::holds_promoted(p, path)? {
        return Err(p.refuse(
            3,
            if p.is_in_window() {
                format!("{start} Open Review, choose Keep it for that file, then make this edit again.")
            } else {
                format!(
                    "{start}\nTo keep that change, run: {} confirm {} --override \"WHY\"\nThen make this edit again.",
                    p.command(),
                    crate::project::word(path)
                )
            },
        ));
    }
    Err(p.refuse(
        3,
        if p.is_in_window() {
            format!("{start} Open Review, choose Keep it or Put it back for that file, then make this edit again.")
        } else {
            let there = match p.base() {
                Some(b) => crate::project::file_at(p.root(), b, path)?.is_some(),
                None => false,
            };
            let (cmd, path) = (p.command(), crate::project::word(path));
            if !there {
                return Err(p.refuse(3, format!(
                    "{start}\nTo keep that change, run: {cmd} confirm {path} --override \"WHY\"\nThen make this edit again.\nTo delete the file instead (it is not in the source), run: {cmd} revert-path {path}"
                )));
            }
            format!(
                "{start}\nTo keep that change, run: {cmd} confirm {path} --override \"WHY\"\nTo put the file back as it is in the source, run: {cmd} revert-path {path}\nThen make this edit again."
            )
        },
    ))
}

/// The entries of `made.json` the change sets: a file Studio writes gets one
/// when it was as Studio had left it (or as the source has it), and a file
/// kept or put back by name gets one whatever it was.
fn entries(p: &Project, c: &Change, files: &journal::Files) -> Result<crate::made::Delta> {
    let mut out = vec![];
    let Some(base) = p.base().filter(|_| !p.look_only()) else {
        return Ok(out);
    };
    let mode = &c.mode;
    let had = crate::made::read(p);
    let left = |path: &str, is: Option<&[u8]>| -> Result<bool> {
        let entry = match had.get(path) {
            Some(e) => e.clone(),
            None => crate::made::value(crate::project::file_at(p.root(), base, path)?.as_deref()),
        };
        Ok(entry == crate::made::value(is))
    };
    // Text taken from a file changed by hand stays a change made by hand.
    let mut taken = std::collections::BTreeSet::new();
    for (to, read) in &c.from {
        if !left(read, std::fs::read(p.path(read)).ok().as_deref())? {
            taken.insert(to.as_str());
        }
    }
    let mut set = |path: &str, now: String| {
        let was = had.get(path).cloned();
        if was.as_ref() != Some(&now) {
            out.push((path.to_owned(), was, Some(now)));
        }
    };
    // A file kept by name gets its entry whatever its zone (SP-3.2): it may be
    // Free after a later merge. For a hand change, the content the record
    // names, not what a later write may have left.
    if let Mode::Confirm { found } = mode {
        let mut kept = std::collections::BTreeMap::new();
        for f in found {
            let value = if f.kind == "hand" {
                f.after.clone()
            } else {
                crate::made::value(std::fs::read(p.path(&f.path)).ok().as_deref())
            };
            kept.insert(f.path.as_str(), value);
        }
        for (path, value) in kept {
            set(path, value);
        }
    }
    for (path, (b, a)) in files {
        if path.starts_with(".studio/") {
            continue;
        }
        let ours = matches!(mode, Mode::Revert)
            || !taken.contains(path.as_str()) && left(path, b.as_deref())?;
        if ours {
            set(path, crate::made::value(a.as_deref()));
        }
    }
    Ok(out)
}

/// Whether the file is not as Studio left it, or, with no entry, as the source
/// has it: it was changed by hand. A core file is none here: undo does not put
/// one back.
pub(crate) fn hand_changed(p: &Project, path: &str) -> Result<bool> {
    let Some(base) = p.base().filter(|_| !p.look_only()) else {
        return Ok(false);
    };
    if path.starts_with(".studio/") || p.manifest().zone_of(path) == crate::zones::Zone::Core {
        return Ok(false);
    }
    let entry = match crate::made::read(p).get(path) {
        Some(e) => e.clone(),
        None => crate::made::value(crate::project::file_at(p.root(), base, path)?.as_deref()),
    };
    Ok(entry != crate::made::value(std::fs::read(p.path(path)).ok().as_deref()))
}

/// What an answer adds for each file whose hand change the edit took away.
pub(crate) fn took_away(files: &[String]) -> String {
    files
        .iter()
        .map(|f| format!("\nThis also took away the hand change in {f}. Undo brings it back."))
        .collect()
}

/// Take the last change back.
pub fn undo(p: &Project) -> Result<Outcome> {
    p.clear_refusal();
    p.writable()?;
    overrides::readable(p)?;
    step(p, true)
}

/// Take back an edit that turned out not to work: the way back of an edit just
/// made, which asks nothing.
pub fn take_back(p: &Project) -> Result<Outcome> {
    undo(&p.clone().drawing(false))
}

/// Make the last undone change again.
pub fn redo(p: &Project) -> Result<Outcome> {
    p.clear_refusal();
    p.writable()?;
    p.classified()?;
    overrides::readable(p)?;
    step(p, false)
}

/// One step back or forward. When it takes a warning, a state or an amount out
/// of sight and no reason that stands there says why, it asks for one first.
fn step(p: &Project, back: bool) -> Result<Outcome> {
    // One turn, with its question: no other edit comes between the step and the
    // reason for it, or the way back.
    let _l = journal::lock(p)?;
    let go = |back: bool| {
        if back {
            journal::undo(p)
        } else {
            journal::redo(p)
        }
    };
    let before = match journal::next(p, back).filter(|_| p.draws() && !p.look_only()) {
        Some(files) => Some(drawn::before(p, &files, None)?.map(|b| (b, files))),
        None => None,
    };
    let s = go(back)?;
    let mut said = vec![];
    if let Some((before, files)) = before.flatten() {
        let will = if back {
            format!("This takes back: {}.", s.label)
        } else {
            format!("This makes again: {}.", s.label)
        };
        let label = if back {
            format!("Undo: {}", s.label)
        } else {
            format!("Redo: {}", s.label)
        };
        // Redo brings the edit's own record back with it.
        let given = overrides::records(p);
        let asked = || -> Result<Vec<overrides::Overridden>> {
            let made = harmful(p, &before, &files, (&label, &will), &given)?;
            if !made.is_empty() {
                let mut records = overrides::records(p);
                records.extend(made.iter().cloned());
                overrides::keep_ids(p, &made)?;
                if let Some(b) = list_bytes(&records)? {
                    journal::settle(p, &overrides::path(), &b)?;
                }
            }
            Ok(overrides::said_of(&made))
        };
        match asked() {
            Ok(made) => said = made,
            Err(e) => {
                go(!back)?;
                return Err(e);
            }
        }
    }
    let did = if back { "Undone" } else { "Done again" };
    Ok(Outcome {
        overrides: said,
        message: format!("{did}: {}.", s.label),
        rebuild: s.files.iter().any(|f| f.ends_with(".rs")),
        ..Outcome::default()
    })
}

/// After a step that is in the files: the records for what it took out of sight,
/// or the question for want of a reason. A reason among `given` holds when it was
/// given for a change that left the same in the same files.
pub(crate) fn harmful(
    p: &Project,
    before: &drawn::Before,
    files: &journal::Files,
    (label, will): (&str, &str),
    given: &[overrides::Record],
) -> Result<Vec<overrides::Record>> {
    let hidden = hides(p);
    let harm = before.harm(
        p,
        &drawn::Between {
            moved: &|a| Some(a.to_owned()),
            // Hidden in what is there now: the hide asked by its own rules.
            gone: &|a| {
                hidden.iter().any(|h| {
                    let file = h.address.split('#').next().unwrap_or_default();
                    within(a, &h.address) && !crate::variants::watched_file(p, file)
                })
            },
            missing: false,
            every: false,
        },
    );
    let left = drawn::seal(files);
    if harm.none() || overrides::covers(given, &harm, &overrides::Given::Change(&left)) {
        return Ok(vec![]);
    }
    let was = overrides::records(p);
    let found = [overrides::Found::covered(drawn::path_of(files))];
    let loss = harm.sentence();
    p.set_will(Some(format!("{will} {loss}")));
    p.set_loss(Some(loss));
    overrides::as_shown(p, label, &found)?;
    let given = overrides::reason(p, label, &found)?;
    let mut made = overrides::new_records(p, &was, &found, label, "", &given);
    for r in &mut made {
        r.lost = harm.keys();
        r.left.clone_from(&left);
    }
    Ok(made)
}

// ---------------------------------------------------------------- describing

/// Every text an element binds itself.
fn own_texts(t: &Tree, e: usize) -> Vec<(String, SlintText)> {
    t.elems[e]
        .binds
        .iter()
        // `commands` and an Icon's `d` draw a line; they are no words.
        .filter(|b| !["icon", "commands", "d", "font-family", "source"].contains(&b.name.as_str()))
        .filter_map(|b| Some((b.name.clone(), b.expr.as_ref()?)))
        .flat_map(|(n, x)| {
            texts::in_expression(x)
                .into_iter()
                .map(move |s| (n.clone(), s))
        })
        .collect()
}

/// What sort of thing an element is, in a word.
fn kind(t: &Tree, e: usize) -> &'static str {
    let base = t.base(e);
    let ty = &t.elems[e].type_name;
    if let Some(n) = &t.elems[e].name {
        if n.starts_with("studio-back") {
            return "background art";
        }
        if n.starts_with("studio-art") {
            return "art";
        }
    }
    if ty.ends_with("Button") || ty == "TouchArea" || can_click(t, e).is_some() {
        "button"
    } else if base == "Text" || ty == "Kicker" {
        "text"
    } else if base == "Image" {
        "picture"
    } else if base == "Path" {
        "drawing"
    } else if base == "Flickable" {
        "scrolling area"
    } else if base.ends_with("Layout") || ty.ends_with("Layout") {
        "group"
    } else if ["TextInput", "LineEdit", "TextEdit"].contains(&base.as_str()) {
        "input field"
    } else if thin(t, e) {
        "line"
    } else {
        "part"
    }
}

/// Whether an element is drawn as a line: a filled box a few points across, with
/// nothing in it.
fn thin(t: &Tree, e: usize) -> bool {
    let few = |n: &str| {
        bind_text(t, e, n)
            .and_then(|v| v.strip_suffix("px")?.trim().parse::<f32>().ok())
            .is_some_and(|v| v <= 4.0)
    };
    t.elems[e].children.is_empty()
        && bind_text(t, e, "background").is_some()
        && few("height") != few("width")
}

/// What to call an element in a sentence: `“Settings” (button)`.
pub fn title(t: &Tree, e: usize) -> String {
    named(t, e, None)
}

/// The words `title` names an element by, before they are cut: the first text
/// on it, or in it.
pub(crate) fn whole_words(t: &Tree, e: usize) -> Option<String> {
    let mut todo = std::collections::VecDeque::from([e]);
    while let Some(x) = todo.pop_front() {
        if let Some((_, s)) = own_texts(t, x).first() {
            return Some(s.template.shown());
        }
        todo.extend(&t.elems[x].children);
    }
    None
}

/// The same with the words it shows right now, which say more than the source.
pub fn named(t: &Tree, e: usize, words: Option<&str>) -> String {
    let kind = kind(t, e);
    if kind == "art" || kind == "background art" {
        return kind.into();
    }
    let ty = &t.elems[e].type_name;
    let said = words
        .map(|w| w.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|w| !w.is_empty())
        .or_else(|| whole_words(t, e));
    // A placeholder the program fills in reads as the plain words inside it.
    let mut short = said.unwrap_or_default().replace(['{', '}'], "");
    if short.chars().count() > 48 {
        short = short.chars().take(46).collect::<String>() + "…";
    }
    // Words the program fills in: what they are called in the source.
    if short.is_empty()
        && let Some(v) = ["label", "text", "title", "name"]
            .iter()
            .find_map(|n| bind_text(t, e, n))
        && let Some(n) = v
            .rsplit('.')
            .next()
            .filter(|n| v.contains('.') && n.chars().all(|c| c.is_alphanumeric() || c == '-'))
    {
        if v == "SendBridge.lines-rest" {
            return "Send reminder".into();
        }
        return format!("{kind} showing its {}", n.replace('-', " "));
    }
    // A picture is called after its file.
    if short.is_empty()
        && kind == "picture"
        && let Some(v) = bind_text(t, e, "source")
        && let Some(f) = v
            .rsplit_once('/')
            .map_or(v.split_once('"').map(|x| x.1), |x| Some(x.1))
            .and_then(|f| f.split('.').next())
            .filter(|f| v.starts_with("@image-url") && !f.is_empty())
    {
        return format!("“{}” ({kind})", f.replace('-', " "));
    }
    if short.is_empty() {
        // A line or a ring is called after what it shows of the wallet.
        if let Some(l) =
            crate::live::of(t, e).filter(|_| ["part", "line", "drawing"].contains(&kind))
        {
            return format!("live {}", l.what);
        }
        if t.comp_of(e).is_some() {
            format!("{kind} ({ty})")
        } else {
            kind.into()
        }
    } else {
        format!("“{short}” ({kind})")
    }
}

/// The first of the words an element shows that says something.
/// Some words of a list, for a line.
pub fn quoted(words: &[String]) -> String {
    let some: Vec<String> = words.iter().take(4).map(|w| format!("“{w}”")).collect();
    let more = match words.len() {
        0..=4 => String::new(),
        n => format!(" and {} more", n - 4),
    };
    some.join(", ") + &more
}

fn says(shown: &[Shown]) -> Option<&str> {
    (shown.iter().map(|s| &*s.text)).find(|s| s.chars().any(char::is_alphabetic))
}

fn marker_hidden(el: &Elem, t: &Tree) -> Option<&'static str> {
    if el.wrap == Wrap::If
        && let Some(c) = &el.cond
        && t.text(&el.file, &(c.end..el.inner.start)).contains(HIDDEN)
    {
        return Some("if");
    }
    let body = t.text(&el.file, &el.inner);
    let own = comments(&el.node);
    if own
        .iter()
        .any(|(_, s)| s == HIDDEN || (s.starts_with(WAS) && body.contains(WAS)))
    {
        return Some("visible");
    }
    None
}

/// Comments of an element that are not inside one of its children.
fn comments(n: &SyntaxNode) -> Vec<(Range<usize>, String)> {
    fn walk(n: &SyntaxNode, out: &mut Vec<(Range<usize>, String)>) {
        for c in n.children_with_tokens() {
            match c {
                i_slint_compiler::parser::NodeOrToken::Token(t) => {
                    if t.kind() == SyntaxKind::Comment {
                        let r = t.text_range();
                        out.push((r.start().into()..r.end().into(), t.text().to_owned()));
                    }
                }
                i_slint_compiler::parser::NodeOrToken::Node(n) => {
                    if !matches!(
                        n.kind(),
                        SyntaxKind::SubElement
                            | SyntaxKind::ConditionalElement
                            | SyntaxKind::RepeatedElement
                    ) {
                        walk(&n, out);
                    }
                }
            }
        }
    }
    let mut out = vec![];
    walk(n, &mut out);
    out
}

/// Whether Studio hid an element.
pub fn is_hidden(t: &Tree, e: usize) -> bool {
    marker_hidden(&t.elems[e], t).is_some()
}

/// A hidden element.
#[derive(Clone, Debug, Serialize)]
pub struct Hidden {
    pub address: String,
    pub title: String,
    /// Every text that went with it, as the holder saw them when it was hidden.
    pub texts: Vec<String>,
}

/// Everything Studio hid.
pub fn hidden(t: &Tree) -> Vec<Hidden> {
    hidden_by(&[], t)
}

/// The same, with what the holder saw when each was hidden.
pub fn hidden_in(p: &Project, t: &Tree) -> Vec<Hidden> {
    hidden_by(&hides(p), t)
}

fn hidden_by(seen: &[Hide], t: &Tree) -> Vec<Hidden> {
    (0..t.elems.len())
        .filter(|&e| is_hidden(t, e))
        .map(|e| {
            let address = t.address(e);
            let rec = seen.iter().find(|h| h.address == address);
            Hidden {
                title: rec.map_or_else(|| title(t, e), |h| h.name.clone()),
                texts: rec.map(|h| h.texts.clone()).unwrap_or_default(),
                address,
            }
        })
        .collect()
}

/// The element Studio put art in with: the wrapper for art in a layout.
fn art_root(t: &Tree, e: usize) -> Option<usize> {
    let is = |x: usize| {
        t.elems[x]
            .name
            .as_ref()
            .is_some_and(|n| n.starts_with("studio-art-") || n.starts_with("studio-back-"))
    };
    if is(e) {
        return Some(e);
    }
    t.elems[e].parent.filter(|&p| is(p))
}

/// A background put in by Studio.
fn is_back(t: &Tree, e: usize) -> bool {
    (t.elems[e].name.as_ref()).is_some_and(|n| n.starts_with("studio-back-"))
}

/// The picture of a piece of inserted art.
fn art_image(t: &Tree, root: usize) -> usize {
    if t.elems[root].type_name == "Image" {
        return root;
    }
    t.elems[root].children.first().copied().unwrap_or(root)
}

/// Where the children written in `e` really end up: `e`, or the part of its
/// component that holds `@children`.
fn host(t: &Tree, e: usize) -> usize {
    let mut at = e;
    for _ in 0..12 {
        let Some(c) = t.comp_of(at) else { return at };
        let root = t.comps[c].root;
        let holder = t.subtree(root).into_iter().find(|&x| {
            t.elems[x]
                .node
                .children()
                .any(|n| n.kind() == SyntaxKind::ChildrenPlaceholder)
        });
        at = holder.unwrap_or(root);
    }
    at
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lay {
    Row,
    Column,
    Grid,
    Free,
}

pub(crate) fn lay(t: &Tree, parent: usize) -> Lay {
    let b = t.base(host(t, parent));
    match b.as_str() {
        // A row of pills wraps its pieces as a row does.
        "HorizontalLayout" | "HorizontalBox" | "FlexboxLayout" => Lay::Row,
        "VerticalLayout" | "VerticalBox" => Lay::Column,
        "GridLayout" | "GridBox" => Lay::Grid,
        _ => Lay::Free,
    }
}

/// Handlers that make an element a button.
const CLICKS: [&str; 5] = ["clicked", "activated", "pressed", "tapped", "chosen"];

/// Whether a press on the element itself does something.
pub fn clickable(t: &Tree, e: usize) -> bool {
    click_handler(t, e).is_some() || can_click(t, e).is_some()
}

pub(crate) fn click_handler(t: &Tree, e: usize) -> Option<usize> {
    t.elems[e]
        .handlers
        .iter()
        .position(|h| CLICKS.contains(&h.name.as_str()))
}

fn can_click(t: &Tree, e: usize) -> Option<&'static str> {
    if t.elems[e].type_name == "TouchArea" {
        return Some("clicked");
    }
    let c = t.comp_of(e)?;
    let root = &t.elems[t.comps[c].root];
    CLICKS
        .iter()
        .find(|k| root.callbacks.iter().any(|c| c == *k))
        .copied()
        .or_else(|| can_click(t, t.comps[c].root))
}

/// The button an element is, is in, or holds (when it holds just one).
pub fn button_of(t: &Tree, e: usize) -> Option<usize> {
    let is = |x: usize| click_handler(t, x).is_some() || can_click(t, x).is_some();
    if is(e) {
        return Some(e);
    }
    let inside: Vec<usize> = t.subtree(e).into_iter().filter(|&x| is(x)).collect();
    if let [one] = inside[..] {
        return Some(one);
    }
    let mut at = e;
    while let Some(p) = t.elems[at].parent {
        if is(p) {
            return Some(p);
        }
        at = p;
    }
    None
}

/// What a press does: the screens it opens and any other work it does.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Press {
    /// Route names it opens straight away.
    pub opens: Vec<String>,
    /// It goes back to the screen a screen of yours was opened from.
    pub back: bool,
    /// Anything else, as written in the source.
    pub work: Vec<String>,
}

/// Follow a handler through the component's own callbacks to what it does.
pub fn press(t: &Tree, e: usize, h: usize) -> Press {
    let mut out = Press::default();
    let mut seen = HashSet::new();
    follow(
        t,
        e,
        &t.elems[e].handlers[h].node.clone(),
        &mut out,
        &mut seen,
        0,
    );
    out
}

fn follow(
    t: &Tree,
    e: usize,
    body: &SyntaxNode,
    out: &mut Press,
    seen: &mut HashSet<(usize, String)>,
    depth: usize,
) {
    let stmts: Vec<SyntaxNode> = if body.kind() == SyntaxKind::CodeBlock {
        body.children().collect()
    } else {
        vec![body.clone()]
    };
    let comp = t.elems[e].comp;
    let root = t.comps[comp].root;
    let root_name = t.elems[root].name.clone();
    for s in stmts {
        let src = s.text().to_string().trim().trim_end_matches(';').to_owned();
        if src.is_empty() {
            continue;
        }
        // Where a screen of yours goes back to: part of opening it.
        if src.starts_with(crate::yours::BACK_SET) {
            continue;
        }
        if src == crate::yours::BACK_CALL || src == crate::yours::ROUTES_BACK {
            out.back = true;
            continue;
        }
        // A screen of yours by its id, or (`leave`, and before SP-6 `open`) a
        // route of the app.
        let opened = src
            .strip_prefix(crate::yours::OPEN_CALL)
            .and_then(|r| r.trim().strip_prefix("(\""))
            .and_then(|r| r.strip_suffix("\")"))
            .or_else(|| {
                src.strip_prefix(crate::yours::OPEN_CALL)
                    .or_else(|| src.strip_prefix(crate::yours::LEAVE_CALL))
                    .or_else(|| src.strip_prefix(crate::yours::ROUTES_OPEN))
                    .and_then(|r| r.trim().strip_prefix("(Route."))
                    .and_then(|r| r.strip_suffix(')'))
            });
        if let Some(r) = opened
            && !r.contains(['(', ')', ';', '"'])
        {
            out.opens.push(r.trim().to_owned());
            continue;
        }
        let call = src.strip_suffix(')').and_then(|s| s.split_once('('));
        if let Some((f, args)) = call
            && !args.contains(['(', ';', '{'])
        {
            let f: String = f.split_whitespace().collect();
            if f == "ShellBridge.navigate" {
                if args.trim() == crate::yours::BACK_TO {
                    out.back = true;
                    continue;
                }
                if let Some(r) = args.trim().strip_prefix("Route.") {
                    out.opens.push(r.to_owned());
                    continue;
                }
            } else if let Some((who, cb)) = f.split_once('.')
                && (who == "root" || Some(who) == root_name.as_deref())
                && depth < 8
                && t.elems[root].callbacks.iter().any(|c| c == cb)
                && seen.insert((comp, cb.to_owned()))
            {
                let mut found = false;
                for u in t.uses(comp) {
                    for h in &t.elems[u].handlers {
                        if h.name == cb {
                            found = true;
                            follow(t, u, &h.node, out, seen, depth + 1);
                        }
                    }
                }
                if found {
                    continue;
                }
            }
        }
        out.work
            .push(src.split_whitespace().collect::<Vec<_>>().join(" "));
    }
}

/// Whether a press handler of `e` gives work to the wallet program: it, or what
/// it hands on to through the skin's own callbacks and functions, names a bridge
/// member (but `ShellBridge.navigate`), or calls a callback of a window of the
/// app, which only the program answers (SP-3.3).
fn gives_work(t: &Tree, e: usize, body: &SyntaxNode, seen: &mut HashSet<(usize, String)>) -> bool {
    let root = t.comps[t.elems[e].comp].root;
    body.descendants()
        .filter(|n| n.kind() == SyntaxKind::QualifiedName)
        .any(|n| {
            let ids = crate::copy::ident_tokens(&n);
            let (at, member) = match &ids[..] {
                [one] => (Some(root), one),
                [who, member, ..] => {
                    if who.ends_with("Bridge") {
                        return who != "ShellBridge" || member != "navigate";
                    }
                    let at = match who.as_str() {
                        "root" => Some(root),
                        "self" => Some(e),
                        "parent" => t.elems[e].parent,
                        w => (t.subtree(root).into_iter())
                            .find(|&x| t.elems[x].name.as_deref() == Some(w)),
                    };
                    (at, member)
                }
                [] => return false,
            };
            at.is_some_and(|at| member_gives_work(t, at, member, seen))
        })
}

/// the spec 7.4: whether `e`, a part inside it, or a part inside a component used
/// there has a press handler that gives work to the wallet program. Inside a
/// component used there, handing the component's own press on to where it is
/// used does not count: the handler there is the one judged.
fn holds_wallet_button(t: &Tree, e: usize) -> bool {
    // The parts to look at, each with what its handlers need not follow.
    let mut todo = vec![(e, HashSet::new())];
    let mut used = HashSet::new();
    while let Some((at, handed_on)) = todo.pop() {
        for x in t.subtree(at) {
            let gives = t.elems[x].handlers.iter().any(|h| {
                CLICKS.contains(&h.name.as_str())
                    && gives_work(t, x, &h.node, &mut handed_on.clone())
            });
            if gives {
                return true;
            }
            if let Some(c) = t.comp_of(x)
                && used.insert(c)
            {
                let root = t.comps[c].root;
                let own = CLICKS.iter().map(|k| (root, (*k).to_owned()));
                todo.push((root, own.collect()));
            }
        }
    }
    false
}

/// The same for `member` of the element `at`, wherever the skin says what it does.
fn member_gives_work(
    t: &Tree,
    at: usize,
    member: &str,
    seen: &mut HashSet<(usize, String)>,
) -> bool {
    if !seen.insert((at, member.to_owned())) {
        return false;
    }
    // What it is made of, and where its component is used.
    let mut places = vec![at];
    let mut inner = at;
    while let Some(c) = t.comp_of(inner) {
        inner = t.comps[c].root;
        if places.contains(&inner) {
            break;
        }
        places.push(inner);
    }
    for x in places {
        let el = &t.elems[x];
        let handlers = el.handlers.iter().map(|h| (&h.name, &h.node));
        let functions = el.functions.iter().map(|(n, b)| (n, b));
        for (name, body) in handlers.chain(functions) {
            if name == member && gives_work(t, x, body, seen) {
                return true;
            }
        }
        // `callback a <=> b.c;` and `a <=> b.c;`: what `a` is, `b.c` is.
        for n in el.node.children() {
            let link = match n.kind() {
                SyntaxKind::TwoWayBinding => Some(n.clone()),
                SyntaxKind::CallbackDeclaration => n.child_node(SyntaxKind::TwoWayBinding),
                _ => None,
            };
            let named = n
                .descendants_with_tokens()
                .filter_map(|k| k.into_token())
                .filter(|k| k.kind() == SyntaxKind::Identifier)
                .map(|k| k.text().replace('_', "-"))
                .find(|k| {
                    n.kind() != SyntaxKind::CallbackDeclaration || k != "callback" && k != "pure"
                });
            if let Some(link) = link
                && named.as_deref() == Some(member)
                && gives_work(t, x, &link, seen)
            {
                return true;
            }
        }
    }
    let comp = &t.comps[t.elems[at].comp];
    if comp.root != at || comp.is_global {
        return false;
    }
    let uses = t.uses(t.elems[at].comp);
    if uses.is_empty() {
        return t.elems[at].callbacks.iter().any(|c| c == member);
    }
    uses.into_iter()
        .any(|u| member_gives_work(t, u, member, seen))
}

/// Type style of an element's words, as written in the source.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Style {
    pub size: Option<String>,
    pub weight: Option<String>,
    pub color: Option<String>,
    pub align: Option<String>,
}

/// One text an element shows.
#[derive(Clone, Debug, Serialize)]
pub struct TextItem {
    /// `path:offset`, for [`set_text`].
    pub id: String,
    /// The words, with `{name}` where the app fills a value in.
    pub words: String,
    /// What is filled in.
    pub values: Vec<String>,
    /// What the app shows right now, when known.
    pub shown: Option<String>,
    /// Set by the program (the preview is rebuilt after an edit).
    pub program: bool,
    /// When this wording shows, for a choice.
    pub when: String,
    pub place: String,
    /// Other places with the same words.
    pub same: Vec<TextPlace>,
    /// Nothing says which of the places in `same` shows here: one has to be
    /// chosen before the words can be changed in one place.
    pub unsure: bool,
    /// They live in the wallet's core: asking for other words writes a core
    /// work order and changes nothing.
    pub core: bool,
}

/// One more place a text is used.
#[derive(Clone, Debug, Serialize)]
pub struct TextPlace {
    pub id: String,
    pub place: String,
}

/// The grey words an empty input field shows.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Placeholder {
    /// The placeholder's words, for [`set_text`].
    pub texts: Vec<TextItem>,
    /// What to know about it, in a sentence: that there is none, or who sets it.
    pub says: String,
    /// Whether [`add_placeholder`] can give the field one.
    pub can_add: bool,
    /// The part it is kept in, when that is used in several places: a change or
    /// an addition shows in all of them.
    pub shared: Option<String>,
}

/// All Studio knows about one element.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub address: String,
    pub title: String,
    pub type_name: String,
    pub name: Option<String>,
    pub place: String,
    pub hidden: bool,
    /// Why hiding it would be flagged.
    pub warning: Option<String>,
    /// The words of the warnings in it: hiding it hides them too.
    pub holds_warning: Vec<String>,
    /// Whether hiding it raises a flag: the answer of [`hide_flag`], the same
    /// function the hide itself asks.
    pub flag_on_hide: bool,
    /// `3 of 5 in a column`, when it can be moved.
    pub order: Option<String>,
    pub texts: Vec<TextItem>,
    /// For an input field.
    pub placeholder: Option<Placeholder>,
    /// Words that come from the `mr` tool or from data.
    pub unknown_texts: Vec<String>,
    /// Whether the text style can be set here.
    pub style: Option<Style>,
    /// How many places share the style when it is not this element's own.
    pub style_shared: Option<String>,
    /// The button and what it does.
    pub button: Option<String>,
    pub press: Option<Press>,
    /// `art`, `background` or `picture`.
    pub art: Option<String>,
    pub art_width: Option<String>,
    pub art_height: Option<String>,
    pub art_align: Option<String>,
    pub art_color: Option<String>,
    /// The screen part is used in several places.
    pub shared: Option<String>,
    /// In how many places a picture put here will show.
    pub art_shows: String,
    pub notes: Vec<String>,
    pub flags: Vec<String>,
    pub source: String,
}

fn bind_text(t: &Tree, e: usize, name: &str) -> Option<String> {
    t.elems[e]
        .binds
        .iter()
        .find(|b| b.name == name)
        .map(|b| t.text(&t.elems[e].file, &b.value).to_owned())
}

/// The elements whose words make up a text: the element and what is in it,
/// down into parts that are used only here.
fn text_hosts(t: &Tree, e: usize) -> Vec<usize> {
    let mut out = vec![];
    let mut todo = vec![e];
    while let Some(x) = todo.pop() {
        out.push(x);
        todo.extend(t.elems[x].children.iter().rev());
    }
    out
}

/// Where the style of an element's words is written: the element itself when
/// it is a text, else the text in its shared part.
pub(crate) fn style_target(t: &Tree, e: usize) -> Option<(usize, bool)> {
    if ["Text", "TextInput", "StyledText"].contains(&t.base(e).as_str()) {
        return Some((e, false));
    }
    // A holder of one text.
    let kids: Vec<usize> = t
        .subtree(e)
        .into_iter()
        .filter(|&x| x != e && t.base(x) == "Text")
        .collect();
    if let [one] = kids[..] {
        return Some((one, false));
    }
    let c = t.comp_of(e)?;
    let root = t.comps[c].root;
    let inner: Vec<usize> = t
        .subtree(root)
        .into_iter()
        .filter(|&x| t.base(x) == "Text")
        .collect();
    // The one that shows the words given to the part.
    let labels = ["root.label", "root.text", "root.title"];
    inner
        .iter()
        .copied()
        .find(|&x| bind_text(t, x, "text").is_some_and(|v| labels.contains(&v.as_str())))
        .or_else(|| inner.first().copied())
        .map(|x| (x, true))
        .or_else(|| style_target(t, root).map(|(x, _)| (x, true)))
}

/// What an element says of itself, or else what its kind of part says.
/// The weight the words of `e` are given now, as the source writes it.
pub(crate) fn weight_of(t: &Tree, e: usize) -> Option<String> {
    let (x, _) = style_target(t, e)?;
    given(t, x, "font-weight")
}

fn given(t: &Tree, mut e: usize, name: &str) -> Option<String> {
    for _ in 0..8 {
        if let Some(v) = bind_text(t, e, name) {
            return Some(v);
        }
        e = t.comps[t.comp_of(e)?].root;
    }
    None
}

/// A value from the theme in words: its colour's name, or its usual size. Only
/// for showing; nothing is edited by it.
fn plain(t: &Tree, v: &str) -> String {
    if let Some((n, _)) = COLOURS.iter().find(|(_, c)| *c == v) {
        return n.to_lowercase();
    }
    let size = v.strip_prefix("Theme.").and_then(|n| {
        let c = t.comp_named("Theme")?;
        let src = t.files.get(&t.comps[c].file)?.text.to_string();
        let line = src
            .lines()
            .find(|l| l.contains(&format!("property <length> {n}:")))?;
        // `a ? 28px : b ? 38px : 34px`: the last is the usual one.
        line.rsplit([':', ' '])
            .find_map(|w| w.trim_end_matches(';').strip_suffix("px"))
            .map(|w| format!("{w}px"))
    });
    size.unwrap_or_else(|| v.to_owned())
}

/// Everything about an element. `shown` is what the running app shows there
/// now (empty when not known).
pub fn inspect(
    p: &Project,
    t: &Tree,
    ix: &RustIndex,
    address: &str,
    shown: &[Shown],
) -> Result<Info> {
    inspect_with(p, t, ix, address, shown, &[])
}

/// The same, knowing the other texts of the same part (a repeated row shows
/// several), which go when it is hidden.
pub fn inspect_with(
    p: &Project,
    t: &Tree,
    ix: &RustIndex,
    address: &str,
    shown: &[Shown],
    others: &[String],
) -> Result<Info> {
    inspect_now(p, t, ix, address, shown, others, &[])
}

/// The same, knowing the neighbours that do not show now (`gone`): they are
/// not counted.
pub fn inspect_now(
    p: &Project,
    t: &Tree,
    ix: &RustIndex,
    address: &str,
    shown: &[Shown],
    others: &[String],
    gone: &[String],
) -> Result<Info> {
    let e = t.find(address)?;
    let el = &t.elems[e];
    let address = t.address(e);
    let art_r = art_root(t, e);
    let pic = art_r
        .map(|r| art_image(t, r))
        .or_else(|| (t.base(e) == "Image").then_some(e));
    // Words that stand over a picture are not the picture's.
    let shown = if pic.is_some() { &[][..] } else { shown };
    let (mut texts, unknown) = find_texts(t, ix, e, shown);
    in_core(t, &mut texts);
    let placeholder = placeholder(p, t, e);
    if let Some(h) = &placeholder {
        // Shown once, under its own name.
        texts.retain(|i| !h.texts.iter().any(|o| o.id == i.id.trim_start_matches('?')));
    }
    let btn = button_of(t, e);
    let st = style_target(t, e);
    let style = st.map(|(x, _)| Style {
        size: given(t, x, "font-size").map(|v| plain(t, &v)),
        weight: given(t, x, "font-weight"),
        color: given(t, x, "color").map(|v| plain(t, &v)),
        align: given(t, x, "horizontal-alignment"),
    });
    Ok(Info {
        title: named(t, e, says(shown)),
        type_name: el.type_name.clone(),
        name: el.name.clone(),
        place: format!("{} line {}", el.file, t.line(e)),
        hidden: is_hidden(t, e),
        warning: flags::warning(t, e, shown),
        holds_warning: if flags::warning(t, e, shown).is_some() {
            vec![]
        } else {
            flags::hidden_with(t, e, shown, others)
        },
        flag_on_hide: hide_flag(t, e, shown, others).is_some(),
        order: mover(t, e).map(|(m, parent)| {
            let mut all = in_order(t, parent);
            all.retain(|&k| k == m || !away(t, k, gone));
            let (i, n) = (all.iter().position(|&k| k == m).unwrap_or(0), all.len());
            let how = match lay(t, parent) {
                Lay::Row => "row",
                Lay::Grid => "grid",
                _ => "column",
            };
            format!("{} of {n} in a {how}", i + 1)
        }),
        texts,
        placeholder,
        unknown_texts: unknown,
        style,
        style_shared: st
            .filter(|s| s.1 && !own_copy(t, t.elems[s.0].comp))
            .map(|(x, _)| {
                let c = t.elems[x].comp;
                format!("{} ({} places)", t.comps[c].name, t.uses(c).len())
            }),
        button: btn.map(|b| t.address(b)),
        press: btn.and_then(|b| click_handler(t, b).map(|h| press(t, b, h))),
        art: art_r
            .map(|r| {
                if t.elems[r]
                    .name
                    .as_ref()
                    .is_some_and(|n| n.starts_with("studio-back"))
                {
                    "background"
                } else {
                    "art"
                }
                .to_owned()
            })
            .or_else(|| pic.map(|_| "picture".into())),
        art_width: pic.and_then(|x| bind_text(t, x, "width")),
        art_height: pic.and_then(|x| bind_text(t, x, "height")),
        art_align: art_r
            .filter(|&r| t.elems[r].type_name.ends_with("Layout"))
            .and_then(|r| bind_text(t, r, "alignment")),
        art_color: pic.and_then(|x| bind_text(t, x, "colorize")),
        shared: shared_in(p, t, e),
        art_shows: crate::screens::list(p, t)
            .map(|all| crate::screens::picture_shows(t, &all, e))
            .unwrap_or_default(),
        notes: notes(p)
            .into_iter()
            .filter(|n| n.address == address)
            .map(|n| n.text)
            .collect(),
        flags: flags(p)
            .into_iter()
            .filter(|n| n.address == address)
            .map(|n| n.text)
            .collect(),
        source: t.text(&el.file, &el.outer).to_owned(),
        address,
    })
}

// --------------------------------------------------------------------- texts

fn slint_place(t: &Tree, e: usize, prop: &str) -> String {
    let c = &t.comps[t.elems[e].comp];
    let on = if prop == "text" || prop == "label" {
        String::new()
    } else {
        format!(", {}", prop.replace('-', " "))
    };
    format!("{} line {} ({}{on})", c.file, t.line(e), c.name)
}

fn rust_place(r: &RustText) -> String {
    let f = r.file.trim_start_matches("crates/").replace("/src/", "/");
    if r.place.is_empty() {
        format!("{f} line {}", r.line)
    } else {
        format!("{f} line {} ({})", r.line, r.place)
    }
}

struct Found {
    e: usize,
    prop: String,
    text: SlintText,
}

fn all_slint(t: &Tree) -> Vec<Found> {
    (0..t.elems.len())
        .flat_map(|e| {
            own_texts(t, e)
                .into_iter()
                .map(move |(prop, text)| Found { e, prop, text })
        })
        .collect()
}

fn slint_item(t: &Tree, all: &[Found], f: &Found, shown: Option<String>) -> TextItem {
    let file = &t.elems[f.e].file;
    let id = |f: &Found| {
        format!(
            "{}:{}",
            t.base.ui_rel(&t.elems[f.e].file),
            f.text.range.start
        )
    };
    let words = f.text.template.shown();
    TextItem {
        id: id(f),
        values: f
            .text
            .template
            .values()
            .iter()
            .map(|v| v.1.to_owned())
            .collect(),
        shown,
        program: false,
        when: f.text.when.clone(),
        place: slint_place(t, f.e, &f.prop),
        // On a screen of yours, "everywhere" is Your screens only.
        same: all
            .iter()
            .filter(|o| {
                o.text.template.shown() == words
                    && !(t.elems[o.e].file == *file && o.text.range == f.text.range)
                    && (!crate::yours::on_yours(t, f.e) || crate::yours::on_yours(t, o.e))
            })
            .map(|o| TextPlace {
                id: id(o),
                place: slint_place(t, o.e, &o.prop),
            })
            .collect(),
        unsure: false,
        core: false,
        words,
    }
}

/// `hints` are the calls that can set the words where they show.
fn rust_item(
    t: &Tree,
    ix: &RustIndex,
    r: &RustText,
    shown: Option<String>,
    hints: &[String],
) -> TextItem {
    let words = r.template.shown();
    let id = |r: &RustText| format!("{}:{}", r.file, r.range.start);
    let mut same: Vec<TextPlace> = ix
        .texts
        .iter()
        .filter(|o| o.template.shown() == words && id(o) != id(r))
        .map(|o| TextPlace {
            id: id(o),
            place: rust_place(o),
        })
        .collect();
    let mut item = TextItem {
        id: id(r),
        values: r.template.values().iter().map(|v| v.0.to_owned()).collect(),
        words,
        shown,
        program: true,
        when: String::new(),
        place: rust_place(r),
        same: vec![],
        unsure: false,
        core: false,
    };
    // A constant used in several places: each use can have its own words.
    if let Some(c) = &r.constant {
        let mut uses = ix.uses_of(c);
        if uses.len() > 1 {
            let prefer = format!("{}/", t.base.words.prefer);
            uses.sort_by_key(|u| (!hints.contains(&u.call), !u.file.starts_with(&prefer)));
            let use_place = |u: &crate::rust_text::RustUse| TextPlace {
                id: format!("{}:{}", u.file, u.range.start),
                place: format!(
                    "{} line {} ({})",
                    u.file.trim_start_matches("crates/").replace("/src/", "/"),
                    u.line,
                    u.place
                ),
            };
            let sure = uses.iter().filter(|u| hints.contains(&u.call)).count() == 1;
            let mut places: Vec<TextPlace> = uses.iter().map(|u| use_place(u)).collect();
            same.push(TextPlace {
                id: item.id.clone(),
                place: format!("{}: all of them, where the words are kept", item.place),
            });
            if sure || item.shown.is_none() {
                let first = places.remove(0);
                item.id = first.id;
                item.place = first.place;
                item.same = places.into_iter().chain(same).collect();
            } else {
                item.same = places.into_iter().chain(same).collect();
                unsure(&mut item);
            }
            return item;
        }
    }
    item.same = same;
    item
}

/// All of the best.
fn best<'a, T, K: Ord>(v: impl Iterator<Item = &'a T>, key: impl Fn(&T) -> K) -> Vec<&'a T> {
    let v: Vec<&T> = v.collect();
    let Some(top) = v.iter().map(|x| key(x)).max() else {
        return vec![];
    };
    v.into_iter().filter(|x| key(x) == top).collect()
}

/// The `prop` of every `SomeBridge.prop` in an expression.
fn bridge_props(src: &str) -> Vec<String> {
    let name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    src.match_indices("Bridge.")
        .map(|(i, m)| {
            src[i + m.len()..]
                .chars()
                .take_while(|c| name(*c))
                .collect()
        })
        .filter(|p: &String| !p.is_empty())
        .collect()
}

/// One item for words that can come from any of these: sure when there is one.
fn one_of(mut of: Vec<TextItem>) -> Vec<TextItem> {
    if of.len() < 2 {
        return of;
    }
    let mut same: Vec<TextPlace> = vec![];
    for i in &of {
        let own = (!i.unsure).then(|| TextPlace {
            id: i.id.clone(),
            place: i.place.clone(),
        });
        for s in own.into_iter().chain(i.same.iter().cloned()) {
            if !same.iter().any(|o| o.id == s.id) {
                same.push(s);
            }
        }
    }
    let mut first = of.swap_remove(0);
    first.same = same;
    unsure(&mut first);
    vec![first]
}

/// Mark words that live in the wallet's core, so that it can be said before
/// other words are typed.
fn in_core(t: &Tree, items: &mut [TextItem]) {
    let core = |id: &str| {
        id.rsplit_once(':')
            .is_some_and(|(f, _)| t.base.zone_of(f) == crate::zones::Zone::Core)
    };
    for i in items {
        i.core = match i.unsure {
            true => !i.same.is_empty() && i.same.iter().all(|s| core(&s.id)),
            false => core(&i.id),
        };
    }
}

/// Mark that one of the places has to be chosen: its own id changes nothing.
fn unsure(i: &mut TextItem) {
    if !i.unsure {
        i.id = format!("?{}", i.id);
        i.unsure = true;
    }
    i.place = format!("one of {} places", i.same.len());
}

/// The texts of an element: its own, its children's, and the source of every
/// text the running app shows there.
fn find_texts(t: &Tree, ix: &RustIndex, e: usize, shown: &[Shown]) -> (Vec<TextItem>, Vec<String>) {
    let all = all_slint(t);
    let hosts = text_hosts(t, e);
    let mut out: Vec<TextItem> = vec![];
    let mut unknown = vec![];
    let mut used: HashSet<String> = HashSet::new();
    let mut push = |v: Vec<TextItem>, out: &mut Vec<TextItem>| {
        for i in v {
            if used.insert(i.id.clone()) {
                out.push(i);
            }
        }
    };
    let mut taken: HashSet<(String, usize)> = HashSet::new();
    let mut done: HashSet<(&String, &Vec<String>)> = HashSet::new();
    for sh in shown {
        let s = &sh.text;
        if !s.chars().any(char::is_alphabetic) || !done.insert((s, &sh.at)) {
            continue;
        }
        // The elements that show these very words, when the app said so.
        let at: Vec<usize> = sh.at.iter().filter_map(|a| t.find(a).ok()).collect();
        let around = if at.is_empty() { &hosts } else { &at };
        // Which bridge properties they are bound to, for the Rust side.
        let hints: Vec<String> = around
            .iter()
            .flat_map(|&h| &t.elems[h].binds)
            .filter_map(|b| b.expr.as_ref())
            .flat_map(|x| bridge_props(&x.text().to_string()))
            .map(|p| format!("set_{}", p.replace('-', "_")))
            .collect();
        let fits = |f: &&Found| f.text.template.matches(s) && f.text.template.weight() > 0;
        // A component's own words show where its use does not set others.
        let set = |f: &Found, own: bool| {
            at.windows(2).any(|w| {
                let c = t.elems[w[0]].comp;
                t.comps[c].root == f.e
                    && t.comp_of(w[1]) == Some(c)
                    && own != t.elems[w[1]].binds.iter().any(|b| b.name == f.prop)
            })
        };
        let mut near = best(
            (all.iter().filter(fits)).filter(|f| around.contains(&f.e) && !set(f, false)),
            |f| f.text.template.weight(),
        );
        if near.is_empty() {
            near = best(all.iter().filter(fits).filter(|f| set(f, true)), |f| {
                f.text.template.weight()
            });
        }
        if !near.is_empty() {
            for f in &near {
                taken.insert((t.elems[f.e].file.clone(), f.text.range.start));
            }
            let of = near
                .iter()
                .map(|f| slint_item(t, &all, f, Some(s.clone())))
                .collect();
            push(one_of(of), &mut out);
            continue;
        }
        let letters = s.chars().filter(|c| c.is_alphanumeric()).count();
        let good = |w: usize| w * 5 >= letters * 2 && w > 1 || w == letters;
        let mut far = best(all.iter().filter(fits), |f| f.text.template.weight());
        far.retain(|f| good(f.text.template.weight()));
        let mut rust = best(
            (ix.texts.iter()).filter(|r| r.template.matches(s) && r.template.weight() > 0),
            |r| {
                let hinted = (r.constant.iter())
                    .flat_map(|c| ix.uses_of(c))
                    .any(|u| hints.contains(&u.call));
                (r.template.weight(), hinted)
            },
        );
        rust.retain(|r| good(r.template.weight()));
        let weight = |f: &[&Found], r: &[&RustText]| {
            (
                f.first().map_or(0, |f| f.text.template.weight()),
                r.first().map_or(0, |r| r.template.weight()),
            )
        };
        let (fw, rw) = weight(&far, &rust);
        let hinted = (rust.first().and_then(|r| r.constant.as_ref()))
            .is_some_and(|c| ix.uses_of(c).iter().any(|u| hints.contains(&u.call)));
        if fw == 0 && rw == 0 {
            match longer(t, ix, &all, s) {
                Some(i) => push(vec![i], &mut out),
                None => unknown.push(s.clone()),
            }
            continue;
        }
        let mut of: Vec<TextItem> = vec![];
        if rw >= fw {
            of.extend(
                rust.iter()
                    .map(|r| rust_item(t, ix, r, Some(s.clone()), &hints)),
            );
        }
        if fw >= rw && !hinted {
            of.extend(far.iter().map(|f| slint_item(t, &all, f, Some(s.clone()))));
        }
        push(one_of(of), &mut out);
    }
    // The element's own words that do not show right now.
    for f in all.iter().filter(|f| {
        (f.e == e || shown.is_empty() && hosts.contains(&f.e))
            && !taken.contains(&(t.elems[f.e].file.clone(), f.text.range.start))
    }) {
        push(vec![slint_item(t, &all, f, None)], &mut out);
    }
    (out, unknown)
}

/// Where words the running app shows are in the source.
pub fn place_of(t: &Tree, ix: &RustIndex, s: &Shown) -> Option<TextItem> {
    let e = s.at.iter().find_map(|a| t.find(a).ok())?;
    find_texts(t, ix, e, std::slice::from_ref(s))
        .0
        .into_iter()
        .next()
}

/// The shortest text that holds a piece the app shows by itself, such as the
/// words after a term with a definition.
fn longer(t: &Tree, ix: &RustIndex, all: &[Found], piece: &str) -> Option<TextItem> {
    let w = piece.trim();
    if w.len() < 6 || !w.contains(' ') {
        return None;
    }
    let slint = all
        .iter()
        .filter(|f| f.text.template.shown().contains(w))
        .map(|f| (f.text.template.shown().len(), slint_item(t, all, f, None)))
        .min_by_key(|(n, i)| (*n, i.place.contains("accessible")));
    let rust = ix
        .texts
        .iter()
        .filter(|r| r.template.shown().contains(w))
        .min_by_key(|r| r.template.shown().len());
    // On a tie the program's: only the program takes a text apart.
    let mut item = match (slint, rust) {
        (Some((n, i)), r) if r.is_none_or(|r| n < r.template.shown().len()) => i,
        (_, Some(r)) => rust_item(t, ix, r, Some(piece.to_owned()), &[]),
        _ => return None,
    };
    if item.when.is_empty() {
        item.when = "as part of these words".into();
    }
    Some(item)
}

/// Find words anywhere in the app's source.
pub fn find_words(t: &Tree, ix: &RustIndex, words: &str) -> Vec<TextItem> {
    let w = words.to_lowercase();
    let all = all_slint(t);
    let mut out: Vec<TextItem> = all
        .iter()
        .filter(|f| f.text.template.shown().to_lowercase().contains(&w))
        .map(|f| slint_item(t, &all, f, None))
        .collect();
    for r in &ix.texts {
        if r.template.shown().to_lowercase().contains(&w) {
            out.push(rust_item(t, ix, r, None, &[]));
        }
    }
    in_core(t, &mut out);
    out
}

/// The words that stand at the place `id` now.
pub(crate) fn words_at(t: &Tree, ix: &RustIndex, id: &str) -> Result<String> {
    Ok(item_of(t, ix, &all_slint(t), id)?.words)
}

/// Change the words of one text, or of every place with the same words.
pub fn set_text(p: &Project, id: &str, words: &str, everywhere: bool) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let ix = RustIndex::load(p)?;
    let all = all_slint(&t);
    let words = words.trim_end_matches('\n');
    if words.trim().is_empty() {
        return err("The text is empty. To take a text away, hide it.");
    }
    let mut c = Change::new("", "");
    let mut old = String::new();
    if id.starts_with('?') && !everywhere {
        return err(
            "The same words stand in several places, and nothing says which of them shows here. Choose the place first.",
        );
    }
    let id = id.trim_start_matches('?');
    let mut ids = vec![id.to_owned()];
    if everywhere {
        // The first place names the others.
        let item = item_of(&t, &ix, &all, id)?;
        old.clone_from(&item.words);
        ids = std::iter::once(item.id.clone())
            .chain(item.same.iter().map(|s| s.id.clone()))
            .collect();
        // A constant is changed where it is defined, not at each use.
        let skin = t.base.ui_rel("");
        ids.retain(|i| ix.texts.iter().any(|r| at(r, i)) || i.starts_with(&skin));
        // From a screen of yours, everywhere is Your screens only.
        let mine = t.base.ui_rel(&t.base.yours_slash());
        if id.starts_with(&mine) {
            ids.retain(|i| i.starts_with(&mine));
        }
    }
    let mut slint_edits: BTreeMap<String, Vec<(Range<usize>, String)>> = BTreeMap::new();
    let mut rust_edits: BTreeMap<String, Vec<(Range<usize>, String)>> = BTreeMap::new();
    let n = ids.len();
    let mut warn = false;
    for i in &ids {
        if let Some(f) = all.iter().find(|f| {
            format!(
                "{}:{}",
                t.base.ui_rel(&t.elems[f.e].file),
                f.text.range.start
            ) == *i
        }) {
            let new = f.text.template.edited(words)?;
            old = f.text.template.shown();
            let file = t.elems[f.e].file.clone();
            if c.address.is_empty() {
                c.address = t.address(f.e);
            }
            // Studio's own sample words on a screen of yours are no warning.
            let mine = crate::yours::on_yours(&t, f.e);
            let sample = mine && crate::yours::is_sample(&old);
            let warns = !sample
                && (flags::warns_at(&t, f.e, &old) || flags::warning(&t, f.e, &[]).is_some());
            let rel = t.base.ui_rel(&file);
            c.places.push((rel.clone(), f.text.range.start));
            if mine {
                warn |= warns;
            } else {
                if warns {
                    c.own.push((rel.clone(), "warning-words"));
                }
                if shared_funds_words(p, &t, f.e)? {
                    c.own.push((rel, "funds-words"));
                }
            }
            slint_edits
                .entry(file)
                .or_default()
                .push((f.text.range.clone(), texts::slint_expr(&new)));
        } else if let Some(r) = ix.texts.iter().find(|r| at(r, i)) {
            let new = r.template.edited(words)?;
            old = r.template.shown();
            reword_rust(&mut c, &r.file, r.range.start, &old);
            rust_edits
                .entry(r.file.clone())
                .or_default()
                .push((r.range.clone(), rust_quote(r, &new)?));
        } else if let Some((name, u)) = ix
            .uses
            .iter()
            .find(|(_, u)| format!("{}:{}", u.file, u.range.start) == *i)
        {
            let Some(r) = ix
                .texts
                .iter()
                .find(|r| r.constant.as_deref() == Some(name.as_str()))
            else {
                return err("These words can't be changed here alone.");
            };
            let new = r.template.edited(words)?;
            old = r.template.shown();
            reword_rust(&mut c, &u.file, u.range.start, &old);
            rust_edits
                .entry(u.file.clone())
                .or_default()
                .push((u.range.clone(), rust_quote(r, &new)?));
        } else {
            return err("This text has changed since it was read. Pick it again.");
        }
        c.typed.push((old.clone(), words.to_owned()));
    }
    c.words = Some((old.clone(), words.to_owned()));
    for (f, e) in slint_edits {
        c.slint(&t, &f, e);
    }
    for (f, e) in rust_edits {
        let src = p.read(&f)?;
        c.text.insert(f, splice(&src, e));
    }
    if c.address.is_empty() {
        c.address = id.to_owned();
    }
    let places = if n > 1 {
        format!(" in {n} places")
    } else {
        String::new()
    };
    c.label = format!("Changed “{}” to “{}”{places}", short(&old), short(words));
    c.will = Some(format!("This changes “{old}” to “{words}”{places}."));
    if warn {
        c.add_flags.push(Flag {
            kind: "warning-words".into(),
            address: c.address.clone(),
            text: format!("A warning now reads differently: “{old}” became “{words}”."),
        });
    }
    commit(p, c)
}

// --------------------------------------------------------------- placeholders

/// Where an input field's placeholder is written.
enum Holder {
    /// This property of this element.
    At(usize, String),
    /// Inside a shared part that gets it from each use.
    Uses(usize),
    /// The kind of field has no such thing.
    Never,
}

/// `name` when a value is just `root.name`.
fn handed_on(v: &str) -> Option<&str> {
    v.strip_prefix("root.")
        .filter(|n| n.chars().all(|c| c.is_alphanumeric() || "-_".contains(c)))
}

/// The input of a component that is a field made around it: the component's
/// own `text` is the input's.
fn wrapped_input(t: &Tree, c: usize) -> Option<usize> {
    t.subtree(t.comps[c].root).into_iter().find(|&x| {
        t.elems[x].node.children().any(|n| {
            n.kind() == SyntaxKind::TwoWayBinding
                && (n.text().to_string().split_once("<=>")).is_some_and(|(a, b)| {
                    a.trim() == "text" && handed_on(b.trim().trim_end_matches(';').trim()).is_some()
                })
        }) && field_at(t, x).is_some()
    })
}

/// The placeholder of the input field an element is: a field of Slint's, or a
/// part made around one.
fn field_at(t: &Tree, e: usize) -> Option<Holder> {
    let Some(c) = t.comp_of(e) else {
        return match &*t.elems[e].type_name {
            "LineEdit" | "TextEdit" => Some(Holder::At(e, "placeholder-text".into())),
            // Words that can be selected are no field.
            "TextInput" if bind_text(t, e, "read-only").as_deref() != Some("true") => {
                Some(Holder::Never)
            }
            _ => None,
        };
    };
    // A part that is the field itself takes its own words where it is used.
    if let Some(h) = field_at(t, t.comps[c].root) {
        return Some(match h {
            Holder::At(_, prop) => Holder::At(e, prop),
            h => h,
        });
    }
    Some(match field_at(t, wrapped_input(t, c)?)? {
        Holder::At(x, prop) => match bind_text(t, x, &prop).as_deref().and_then(handed_on) {
            Some(n) => Holder::At(e, n.replace('_', "-")),
            None => Holder::At(x, prop),
        },
        h => h,
    })
}

/// The same for a selected element: also the frame around the input, in the
/// part that is made around it.
fn field_of(t: &Tree, e: usize) -> Option<Holder> {
    let c = t.elems[e].comp;
    let around =
        |i: &usize| std::iter::successors(Some(*i), |&x| t.elems[x].parent).any(|x| x == e);
    let inside = wrapped_input(t, c).filter(around);
    let h = match inside {
        Some(i) => field_at(t, i),
        None => field_at(t, e),
    }?;
    Some(match h {
        Holder::At(x, prop)
            if inside.is_some()
                && bind_text(t, x, &prop)
                    .as_deref()
                    .and_then(handed_on)
                    .is_some() =>
        {
            Holder::Uses(c)
        }
        h => h,
    })
}

/// The component an element is in, when it is used in several places.
fn shared_in(p: &Project, t: &Tree, e: usize) -> Option<String> {
    let c = t.elems[e].comp;
    let uses = t.uses(c).len();
    (uses > 1).then(|| {
        let on = crate::screens::spread(p, t, &t.address(e));
        let on = on.map(|s| format!(". {s}")).unwrap_or_default();
        format!("{} is used in {uses} places{on}", t.comps[c].name)
    })
}

fn placeholder(p: &Project, t: &Tree, e: usize) -> Option<Placeholder> {
    let none = |says: &str| Placeholder {
        says: says.into(),
        ..Placeholder::default()
    };
    let (x, prop) = match field_of(t, e)? {
        Holder::At(x, prop) => (x, prop),
        Holder::Uses(c) => {
            return Some(none(&format!(
                "This field’s placeholder is set where {} is used. Select the part around it.",
                t.comps[c].name
            )));
        }
        Holder::Never => {
            return Some(none(
                "This field has no placeholder, and this kind of field cannot show one.",
            ));
        }
    };
    let shared = shared_in(p, t, x);
    let Some(b) = t.elems[x].binds.iter().find(|b| b.name == prop) else {
        // What its kind of part gives every field that says nothing itself.
        let usual = given(t, x, &prop).filter(|v| v != "\"\"");
        return Some(Placeholder {
            can_add: true,
            shared,
            ..none(&match usual {
                Some(v) => format!(
                    "This field shows the placeholder every {} has, {v}. It has none of its own.",
                    t.elems[x].type_name
                ),
                None => "This field has no placeholder.".into(),
            })
        });
    };
    let all = all_slint(t);
    let texts: Vec<TextItem> = (all.iter())
        .filter(|f| f.e == x && f.prop == prop)
        .map(|f| slint_item(t, &all, f, None))
        .collect();
    let says = if !texts.is_empty() {
        ""
    } else if t.text(&t.elems[x].file, &b.value) == "\"\"" {
        return Some(Placeholder {
            can_add: true,
            shared,
            ..none("This field has no placeholder.")
        });
    } else {
        "The program sets this field’s placeholder. It cannot be changed here."
    };
    Some(Placeholder {
        texts,
        shared,
        ..none(says)
    })
}

/// Give an input field that has no placeholder one. One that is kept in a
/// shared part shows in all its places, and only when `everywhere` says so.
pub fn add_placeholder(
    p: &Project,
    address: &str,
    words: &str,
    everywhere: bool,
) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let words = words.trim();
    if words.is_empty() {
        return err("The placeholder is empty. Nothing was changed.");
    }
    let Some(h) = placeholder(p, &t, e) else {
        return err("This is not an input field, so it has no placeholder.");
    };
    let Some(Holder::At(x, prop)) = field_of(&t, e).filter(|_| h.can_add) else {
        return err(if h.texts.is_empty() {
            h.says
        } else {
            "This field has a placeholder already. Change that one.".into()
        });
    };
    if let Some(s) = h.shared.filter(|_| !everywhere) {
        return err(format!(
            "{s}. Choose “everywhere” to add the placeholder to them all."
        ));
    }
    let mut c = Change::new(
        format!("Added the placeholder “{}”", short(words)),
        t.address(e),
    );
    c.on = Some(t.address(x));
    c.typed.push((String::new(), words.to_owned()));
    c.will = Some(format!("This adds the placeholder “{words}”."));
    let file = t.elems[x].file.clone();
    if shared_funds_words(p, &t, x)? {
        c.own.push((t.base.ui_rel(&file), "funds-words"));
    }
    let edit = bind_edit(&t, x, &prop, &texts::slint_quote(words));
    c.slint(&t, &file, vec![edit]);
    commit(p, c)
}

/// Whether the words of element `e` are funds words though its file is not
/// listed as one: a shared part that shows on a funds screen.
fn shared_funds_words(p: &Project, t: &Tree, e: usize) -> Result<bool> {
    let funds = &p.manifest().funds;
    let file = &t.elems[e].file;
    if crate::yours::on_yours(t, e) || funds.files.iter().any(|f| f == file) {
        return Ok(false);
    }
    let screens = crate::screens::list(p, t)?;
    let (on, every) = crate::screens::shown_on(t, &screens, e);
    Ok(every
        || on
            .iter()
            .any(|s| !s.yours && !funds.not_screens.contains(&s.id)))
}

/// A place in the program whose words change. The program is never a screen of
/// yours, so a warning there needs a reason (SP-3.3).
fn reword_rust(c: &mut Change, file: &str, at: usize, old: &str) {
    c.places.push((file.to_owned(), at));
    if flags::warns(old) {
        c.own.push((file.to_owned(), "warning-words"));
    }
}

fn at(r: &RustText, id: &str) -> bool {
    format!("{}:{}", r.file, r.range.start) == id
}

fn short(s: &str) -> String {
    if s.chars().count() > 60 {
        s.chars().take(58).collect::<String>() + "…"
    } else {
        s.to_owned()
    }
}

fn item_of(t: &Tree, ix: &RustIndex, all: &[Found], id: &str) -> Result<TextItem> {
    if let Some(f) = all.iter().find(|f| {
        format!(
            "{}:{}",
            t.base.ui_rel(&t.elems[f.e].file),
            f.text.range.start
        ) == id
    }) {
        return Ok(slint_item(t, all, f, None));
    }
    let by_use = ix
        .uses
        .iter()
        .find(|(_, u)| format!("{}:{}", u.file, u.range.start) == id)
        .map(|(n, _)| n.clone());
    if let Some(r) = ix
        .texts
        .iter()
        .find(|r| at(r, id) || (by_use.is_some() && r.constant == by_use))
    {
        let mut i = rust_item(t, ix, r, None, &[]);
        // The definition leads, so "everywhere" changes it once.
        i.same.push(TextPlace {
            id: i.id.clone(),
            place: i.place.clone(),
        });
        i.id = format!("{}:{}", r.file, r.range.start);
        i.same.retain(|s| s.id != i.id);
        return Ok(i);
    }
    err("This text has changed since it was read. Pick it again.")
}

// -------------------------------------------------------------- hide and show

/// Names used anywhere in a component outside of `e`.
fn named_outside(t: &Tree, e: usize) -> bool {
    let mut names: HashSet<String> = t
        .subtree(e)
        .into_iter()
        .filter_map(|x| t.elems[x].name.clone())
        .collect();
    if names.is_empty() {
        return false;
    }
    let root = t.comps[t.elems[e].comp].root;
    let out = &t.elems[e].outer;
    // `studio` names are never used by the app.
    names.retain(|n| !n.starts_with("studio-"));
    t.elems[root]
        .node
        .descendants_with_tokens()
        .filter_map(|x| x.into_token())
        .filter(|x| x.kind() == SyntaxKind::Identifier)
        .filter(|x| {
            let s = usize::from(x.text_range().start());
            !(out.start..out.end).contains(&s)
        })
        .any(|x| names.contains(&x.text().replace('_', "-")))
}

/// Put a value for a property, replacing the one that is there.
fn bind_edit(t: &Tree, e: usize, prop: &str, value: &str) -> (Range<usize>, String) {
    let el = &t.elems[e];
    if let Some(b) = el.binds.iter().find(|b| b.name == prop) {
        return (b.value.clone(), value.to_owned());
    }
    (el.body.start..el.body.start, format!(" {prop}: {value};"))
}

/// What hiding an element is flagged for: the one answer, for the part panel's
/// promise and for the hide.
pub fn hide_flag(t: &Tree, e: usize, shown: &[Shown], others: &[String]) -> Option<String> {
    flags::hiding(t, e, &named(t, e, says(shown)), shown, others)
}

/// Hide an element. Nothing is deleted: [`show`] brings it back.
/// It does not know the words the running app shows: the window uses
/// [`hide_seen`].
pub fn hide(p: &Project, address: &str) -> Result<Outcome> {
    hide_seen(p, address, &[], &[])
}

/// The same, knowing what the running app shows there, and what the other copies
/// of the part in its row say.
pub fn hide_seen(
    p: &Project,
    address: &str,
    shown: &[Shown],
    others: &[String],
) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let address = t.address(e);
    if crate::yours::registry_use(&t, e) {
        return err(crate::yours::WHOLE_SCREEN);
    }
    if is_hidden(&t, e) {
        return err("It is hidden already.");
    }
    let el = &t.elems[e];
    let Some(parent) = el.parent else {
        return err("This is a whole screen or part. Pick something inside it to hide.");
    };
    let name = named(&t, e, says(shown));
    let also = match others {
        [] => String::new(),
        o => format!(", and what the same part also shows: {}", quoted(o)),
    };
    let mut c = Change::new(format!("Hid {name}{also}"), address.clone());
    let flag = hide_flag(&t, e, shown, others).map(|f| match others {
        [] => f,
        o => format!("{f} The same part also showed: {}.", quoted(o)),
    });
    let mut said: Vec<String> = vec![];
    for w in shown
        .iter()
        .map(|s| s.text.trim())
        .chain(others.iter().map(|o| o.trim()))
    {
        if !w.is_empty() && !said.iter().any(|o| o == w) {
            said.push(w.to_owned());
        }
    }
    c.add_hides.push(Hide {
        address: address.clone(),
        name: name.clone(),
        texts: said,
    });
    // the spec 7.4: a wallet button is not taken off an original screen unasked.
    if !crate::yours::on_yours(&t, e) && holds_wallet_button(&t, e) {
        c.own.push((t.base.ui_rel(&el.file), "bridge"));
    }
    if flag.is_some() && !crate::yours::on_yours(&t, e) {
        c.own.push((t.base.ui_rel(&el.file), "warning-hidden"));
    } else if let Some(text) = flag {
        c.add_flags.push(Flag {
            kind: "warning-hidden".into(),
            address: address.clone(),
            text,
        });
    }
    let by_if = match el.wrap {
        Wrap::If => el.cond.as_ref().map(|r| {
            let cond = t.text(&el.file, r);
            (r.clone(), format!("false && ({cond}) {HIDDEN}"))
        }),
        Wrap::Plain if !named_outside(&t, e) => Some((
            el.outer.start..el.outer.start,
            format!("if false {HIDDEN}: "),
        )),
        _ => None,
    };
    if let Some(edit) = by_if {
        let mut c2 = Change::new(c.label.clone(), address.clone());
        c2.add_flags.clone_from(&c.add_flags);
        c2.add_hides.clone_from(&c.add_hides);
        c2.own.clone_from(&c.own);
        c2.slint(&t, &el.file, vec![edit]);
        match commit(p, c2) {
            Ok(o) => return Ok(o),
            // Refused for where it is, which the other way cannot change.
            Err(e) if p.refusal().is_some() => return Err(e),
            Err(_) => {}
        }
    }
    // Something else needs its name, so it stays but takes no room.
    let mut props = vec![("visible", "false")];
    match lay(&t, parent) {
        Lay::Row => props.push(("width", "0px")),
        Lay::Column | Lay::Grid => props.push(("height", "0px")),
        Lay::Free => {}
    }
    if t.comp_of(e)
        .is_some_and(|k| t.elems[t.comps[k].root].props.contains_key("enabled"))
    {
        props.push(("enabled", "false"));
    }
    let mut edits = vec![];
    let mut fresh = String::new();
    for (prop, v) in props {
        if let Some(b) = el.binds.iter().find(|b| b.name == prop) {
            let was = t.text(&el.file, &b.value);
            if was.contains("*/") {
                return err("This part can't be hidden on its own. Pick the part around it.");
            }
            // The value stays read, so nothing the part reads goes away.
            let v = match v {
                "false" if b.expr.is_some() => format!("false && ({was})"),
                v => v.to_owned(),
            };
            edits.push((b.value.clone(), format!("{v} {WAS}{was} */")));
        } else {
            fresh.push_str(&format!(" {prop}: {v};"));
        }
    }
    edits.push((
        el.body.start..el.body.start,
        format!("{HIDDEN}{fresh} {END}"),
    ));
    c.slint(&t, &el.file, edits);
    commit(p, c)
}

/// Show an element Studio hid.
pub fn show(p: &Project, address: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let el = &t.elems[e];
    let address = t.address(e);
    let mut c = Change::new(format!("Showed {} again", title(&t, e)), address.clone());
    c.drop_flags
        .push((address.clone(), "warning-hidden".into()));
    c.drop_flags.push((address.clone(), "bridge".into()));
    c.drop_hides.push(address);
    match marker_hidden(el, &t) {
        None => return err("Studio did not hide this, so there is nothing to show again."),
        Some("if") => {
            let Some(cond) = &el.cond else {
                return err("It can't be shown again.");
            };
            let src = t.text(&el.file, cond);
            let tail = t.text(&el.file, &(cond.end..el.inner.start));
            let mark = cond.end + tail.find(HIDDEN).unwrap_or(0) + HIDDEN.len();
            let edit = match src
                .strip_prefix("false && (")
                .and_then(|s| s.strip_suffix(')'))
            {
                Some(was) => (cond.start..mark, was.to_owned()),
                None => {
                    // `if false /* … */: ` goes away whole.
                    let rest = t.text(&el.file, &(mark..el.inner.start));
                    let skip = rest
                        .find(|c: char| c != ':' && c != ' ')
                        .unwrap_or(rest.len());
                    (el.outer.start..mark + skip, String::new())
                }
            };
            c.slint(&t, &el.file, vec![edit]);
        }
        Some(_) => {
            let own = comments(&el.node);
            let mut edits = vec![];
            if let (Some(a), Some(b)) = (
                own.iter().find(|(_, s)| s == HIDDEN),
                own.iter().find(|(_, s)| s == END),
            ) {
                edits.push((a.0.start..b.0.end, String::new()));
            }
            for (r, s) in &own {
                if let Some(was) = s.strip_prefix(WAS).and_then(|s| s.strip_suffix(" */"))
                    && let Some(b) = el
                        .binds
                        .iter()
                        .find(|b| b.range.contains(&r.start) && b.value.end <= r.start)
                {
                    edits.push((b.value.start..r.end, was.to_owned()));
                }
            }
            c.slint(&t, &el.file, edits);
        }
    }
    commit(p, c)
}

// --------------------------------------------------------------------- order

/// The element that moves when `e` is moved (the nearest one with neighbours
/// in a row, column or grid) and its parent.
fn mover(t: &Tree, e: usize) -> Option<(usize, usize)> {
    let mut at = e;
    loop {
        let parent = t.elems[at].parent?;
        if t.elems[parent].children.len() > 1 && lay(t, parent) != Lay::Free {
            return Some((at, parent));
        }
        at = parent;
    }
}

/// The parts in a row, a column or a grid, first to last as they stand. In a
/// grid that is the row and the column written on each, not where it stands in
/// the source.
pub(crate) fn in_order(t: &Tree, parent: usize) -> Vec<usize> {
    let mut all = t.elems[parent].children.clone();
    if lay(t, parent) == Lay::Grid {
        let at = |k: usize, prop: &str| {
            let v = bind_text(t, k, prop).unwrap_or_default();
            (v.parse::<u32>().unwrap_or(u32::MAX), v)
        };
        all.sort_by_key(|&k| (at(k, "row"), at(k, "col")));
    }
    all
}

/// Whether a neighbour does not show: hidden in Studio, or `gone` in the app.
fn away(t: &Tree, k: usize, gone: &[String]) -> bool {
    is_hidden(t, k) || gone.contains(&t.address(k))
}

/// What a neighbour is called: by the words it shows now (`said`: address and
/// words), and with none known never by words that show only at times.
fn neighbour(t: &Tree, e: usize, said: &[(String, String)]) -> String {
    let a = t.address(e);
    if let Some((_, w)) = said.iter().find(|s| s.0 == a) {
        return named(t, e, Some(w));
    }
    let always = |x: usize| {
        std::iter::successors(Some(x), |&x| t.elems[x].parent)
            .take_while(|&x| x != e)
            .all(|x| t.elems[x].wrap != Wrap::If)
    };
    let all: Vec<usize> = t.subtree(e).into_iter().filter(|&x| always(x)).collect();
    if all.iter().any(|&x| !own_texts(t, x).is_empty()) {
        return title(t, e);
    }
    all.iter()
        .find_map(|&x| {
            title(t, x)
                .split_once(" showing its ")
                .map(|s| s.1.to_owned())
        })
        .map_or_else(
            || title(t, e),
            |w| format!("{} showing its {w}", kind(t, e)),
        )
}

/// Move an element one place earlier or later among its neighbours. `gone`
/// are neighbours that do not show now and are stepped over.
pub fn reorder(p: &Project, address: &str, later: bool, gone: &[String]) -> Result<Outcome> {
    reorder_seen(p, address, later, gone, &[])
}

/// The same, knowing the words the neighbours show now (address and words).
pub fn reorder_seen(
    p: &Project,
    address: &str,
    later: bool,
    gone: &[String],
    said: &[(String, String)],
) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let address = t.address(e);
    let Some((m, parent)) = mover(&t, e) else {
        return err("This isn't in a row or a column, so it has no order to change.");
    };
    let kids = in_order(&t, parent);
    let i = kids.iter().position(|&k| k == m).unwrap_or(0);
    let step = |j: usize| if later { j + 1 } else { j.wrapping_sub(1) };
    let mut j = step(i);
    while kids.get(j).is_some_and(|&k| away(&t, k, gone)) {
        j = step(j);
    }
    let Some(&other) = kids.get(j) else {
        return err(if later {
            "It is the last one already."
        } else {
            "It is the first one already."
        });
    };
    let (a, b) = (&t.elems[m], &t.elems[other]);
    let file = a.file.clone();
    let mut c = Change::new(
        format!(
            "Moved {} {} past {}",
            title(&t, e),
            match (lay(&t, parent), later) {
                (Lay::Row, true) => "right",
                (Lay::Row, false) => "left",
                (_, true) => "down",
                (_, false) => "up",
            },
            neighbour(&t, other, said),
        ),
        address.clone(),
    );
    let grid =
        lay(&t, parent) == Lay::Grid && a.binds.iter().any(|b| b.name == "row" || b.name == "col");
    if grid {
        // In a grid the place is written down, so the places change hands.
        let mut edits = vec![];
        for prop in ["row", "col", "rowspan", "colspan"] {
            match (bind_text(&t, m, prop), bind_text(&t, other, prop)) {
                (Some(x), Some(y)) => {
                    edits.push(bind_edit(&t, m, prop, &y));
                    edits.push(bind_edit(&t, other, prop, &x));
                }
                (None, None) => {}
                _ => return err("These two can't change places in this grid."),
            }
        }
        c.slint(&t, &file, edits);
        return commit(p, c);
    }
    let (ta, tb) = (
        t.text(&file, &a.outer).to_owned(),
        t.text(&file, &b.outer).to_owned(),
    );
    c.slint(
        &t,
        &file,
        vec![(a.outer.clone(), tb), (b.outer.clone(), ta)],
    );
    let pa = t.address(parent);
    let at = |x: usize| t.elems[parent].children.iter().position(|&k| k == x);
    let swap = Shift::Swap(at(m).unwrap_or(i), at(other).unwrap_or(j));
    c.shifts.push((pa.clone(), swap));
    if let Some(n) = shifted(&address, &pa, swap) {
        c.address = n;
    }
    commit(p, c)
}

// --------------------------------------------------------------------- style

/// The app's own colours Studio offers, as `Theme` names.
pub const COLOURS: [(&str, &str); 12] = [
    ("Text", "Theme.text"),
    ("Muted text", "Theme.text-muted"),
    ("Ice", "Theme.ice"),
    ("Light ice", "Theme.ice-light"),
    ("Frost", "Theme.frost"),
    ("On frost", "Theme.on-frost"),
    ("Amber", "Theme.amber"),
    ("Pale amber", "Theme.amber-pale"),
    ("Heir", "Theme.heir"),
    ("Caption", "Theme.caption"),
    ("Line", "Theme.line"),
    ("Ground", "Theme.ground"),
];

fn colour(v: &str) -> Result<String> {
    let v = v.trim();
    if let Some((_, c)) = COLOURS
        .iter()
        .find(|(n, c)| n.eq_ignore_ascii_case(v) || *c == v || c.strip_prefix("Theme.") == Some(v))
    {
        return Ok((*c).to_owned());
    }
    let hex = v.strip_prefix('#').unwrap_or(v);
    if [3, 6, 8].contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(format!("#{hex}"));
    }
    err(format!(
        "“{v}” is not a colour Studio knows. Use one of the app's colours or a number such as #A8E0FF."
    ))
}

pub(crate) fn import_edit(
    t: &Tree,
    file: &str,
    from: &str,
    names: &[&str],
) -> Option<(Range<usize>, String)> {
    let f = t.files.get(file)?;
    let missing: Vec<&str> = names
        .iter()
        .filter(|n| file != from && !f.imports.contains_key(**n))
        .copied()
        .collect();
    if missing.is_empty() {
        return None;
    }
    let path = format!("{}{from}", "../".repeat(file.matches('/').count()));
    let at = f
        .import_nodes
        .first()
        .map_or(0, |(_, n)| crate::slint_tree::trimmed(n).start);
    Some((
        at..at,
        format!("import {{ {} }} from \"{path}\";\n", missing.join(", ")),
    ))
}

/// What to change of a text's style; `None` leaves it as it is.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct NewStyle {
    pub size: Option<f32>,
    pub weight: Option<u32>,
    pub color: Option<String>,
    /// `left`, `center` or `right`.
    pub align: Option<String>,
}

/// A piece's copy of its own on a screen of yours (see [`crate::own`]): a
/// component in a file of yours used once. A change to it is no change to a
/// shared part.
fn own_copy(t: &Tree, comp: usize) -> bool {
    crate::yours::on_yours(t, t.comps[comp].root) && t.uses(comp).len() <= 1
}

/// Set the style of an element's words. A style that belongs to a shared part
/// is changed for all its places, and only when `everywhere` says so.
/// It does not know the words the running app shows: the window uses
/// [`set_style_seen`].
pub fn set_style(p: &Project, address: &str, s: &NewStyle, everywhere: bool) -> Result<Outcome> {
    set_style_seen(p, address, s, everywhere, &[], &[])
}

/// The same, knowing what the running app shows there, and what the other
/// copies of the part in its row say.
pub fn set_style_seen(
    p: &Project,
    address: &str,
    s: &NewStyle,
    everywhere: bool,
    shown: &[Shown],
    others: &[String],
) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let address = t.address(e);
    if crate::yours::registry_use(&t, e) {
        return err(crate::yours::STYLE_A_PART);
    }
    let Some((x, shared)) = style_target(&t, e) else {
        return err("There are no words here to style. Pick a text.");
    };
    let comp = t.elems[x].comp;
    let places = t.uses(comp).len();
    let shared = shared && !own_copy(&t, comp);
    if shared && !everywhere {
        return err(format!(
            "These words get their style from {}, which is used in {places} places. Choose “everywhere” to change them all.",
            t.comps[comp].name
        ));
    }
    let file = t.elems[x].file.clone();
    let mut edits = vec![];
    let mut what = vec![];
    if let Some(z) = s.size {
        if !(6.0..=120.0).contains(&z) {
            return err("A text size is between 6 and 120.");
        }
        edits.push(bind_edit(&t, x, "font-size", &format!("{z}px")));
        what.push(format!("size {z}"));
    }
    if let Some(w) = s.weight {
        if !(100..=900).contains(&w) {
            return err("A text weight is between 100 and 900.");
        }
        edits.push(bind_edit(&t, x, "font-weight", &w.to_string()));
        what.push(format!("weight {w}"));
    }
    if let Some(c) = &s.color {
        let v = colour(c)?;
        if v.starts_with("Theme.") {
            edits.extend(import_edit(&t, &file, "theme.slint", &["Theme"]));
        }
        what.push(format!("colour {}", v.trim_start_matches("Theme.")));
        edits.push(bind_edit(&t, x, "color", &v));
    }
    if let Some(a) = &s.align {
        if !["left", "center", "right"].contains(&a.as_str()) {
            return err("Text can be aligned left, center or right.");
        }
        edits.push(bind_edit(&t, x, "horizontal-alignment", a));
        what.push(format!("aligned {a}"));
    }
    if edits.is_empty() {
        return err("Nothing to change was given.");
    }
    let mut c = Change::new(
        format!(
            "Set {}: {}{}",
            title(&t, e),
            what.join(", "),
            if shared {
                format!(" (everywhere {} is used)", t.comps[comp].name)
            } else {
                String::new()
            }
        ),
        address,
    );
    c.on = Some(t.address(x));
    c.fills = s.size.map(|_| (t.address(x), false));
    c.slint(&t, &file, edits);
    // Any look of a warning: no list of the looks that take it away is whole.
    let elsewhere = !crate::yours::on_yours(&t, x) && others.iter().any(|o| flags::warns(o));
    if elsewhere || flags::warns_where_used(&t, x, shown) {
        c.own.push((t.base.ui_rel(&file), crate::look::KIND));
        // What a reason for it names: a reason that names no warning holds for none.
        // Also by the source alone, so that a reason given where the screen's
        // words were known holds where they are not (a terminal, `may`).
        c.seen = flags::hidden_with(&t, x, &[], &[]);
        c.seen.extend(flags::hidden_with(&t, x, shown, others));
        c.seen
            .extend(others.iter().filter(|o| flags::warns(o)).cloned());
        let on = shown.iter().filter(|s| flags::seen(&t, s).is_some());
        c.seen.extend(on.map(|s| s.text.clone()));
        c.screen = shown.to_vec();
    }
    commit(p, c)
}

/// The picture `art` lies free in `holder`, on top of the rest, and `holder`
/// holds a warning. (A background lies behind the rest: it covers nothing.)
/// A reason given for the picture before holds for what is done to it later.
fn over_a_warning(p: &Project, t: &Tree, c: &mut Change, holder: usize, art: Option<usize>) {
    let given = art.is_some_and(|a| {
        let a = t.address(a);
        (crate::reasons::standing(overrides::records(p), p.who()).iter())
            .any(|r| overrides::of_part(r, "warning-hidden", &[&a]))
    });
    if !given && lay(t, holder) == Lay::Free && flags::warns_where_used(t, holder, &[]) {
        c.own
            .push((t.base.ui_rel(&t.elems[holder].file), "warning-hidden"));
    }
}

// ----------------------------------------------------------------------- art

fn next_name(t: &Tree, comp: usize, stem: &str) -> String {
    (1..)
        .map(|n| format!("{stem}-{n}"))
        .find(|n| {
            !t.elems
                .iter()
                .any(|e| e.comp == comp && e.name.as_deref() == Some(n.as_str()))
        })
        .unwrap_or_default()
}

/// The `@image-url` of the project file `rel`, as the UI file `file` names it.
fn art_url(p: &Project, file: &str, rel: &str) -> String {
    let from = p.ui_rel(file);
    let mut from: Vec<&str> = from.split('/').collect();
    from.pop();
    let to: Vec<&str> = rel.split('/').collect();
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    format!(
        "@image-url(\"{}{}\")",
        "../".repeat(from.len() - same),
        to[same..].join("/")
    )
}

pub(crate) fn indent(t: &Tree, file: &str, at: usize) -> String {
    let text = &t.files[file].text;
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[line..at].chars().take_while(|c| *c == ' ').collect()
}

/// Where to put a new piece of art.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Spot {
    /// Before the element rather than after it.
    pub before: bool,
    /// The point in the element's parent, for a parent that isn't a row or a
    /// column.
    pub at: Option<(f32, f32)>,
    pub width: Option<f32>,
}

/// What an edit that only stays when it pushes nothing out says when it does.
const TOO_BIG: &str = "it pushes other words out";

/// Put a piece of art beside an element. With no width asked for it is as large
/// as its place lets it be, and smaller until no words are pushed out or hidden.
pub fn insert_art(p: &Project, address: &str, what: &str, spot: Spot) -> Result<Outcome> {
    if spot.width.is_some() || !p.draws() {
        return insert_art_as(p, address, what, spot, 1.0, false).map(|o| o.0);
    }
    for k in [1.0, 0.5, 0.25] {
        match insert_art_as(p, address, what, spot, k, true) {
            Err(e) if e.0 == TOO_BIG => {}
            Ok((mut o, w)) if k < 1.0 => {
                o.warning = Some(format!(
                    "It is {w} wide, so that it pushes nothing out. Its width is under Part."
                ));
                return Ok(o);
            }
            r => return r.map(|o| o.0),
        }
    }
    let (mut o, w) = insert_art_as(p, address, what, spot, 0.25, false)?;
    o.warning = Some(format!(
        "There is no room for it here: even {w} wide it pushes other words out."
    ));
    Ok(o)
}

/// The width a part inside `e` has at the most, as far as the source says it:
/// that of the nearest part around with a width of its own, without the room at
/// the sides of the rows and columns between.
fn room(t: &Tree, e: usize) -> Option<f32> {
    let px = |e: usize, n: &str| {
        let v = bind_text(t, e, n)?;
        v.strip_suffix("px")
            .or_else(|| v.strip_prefix("Theme.sp-"))?
            .trim()
            .parse::<f32>()
            .ok()
    };
    let mut sides = 0.0;
    for e in std::iter::successors(Some(e), |&x| t.elems[x].parent) {
        for side in ["padding-left", "padding-right"] {
            sides += px(e, side).or_else(|| px(e, "padding")).unwrap_or(0.0);
        }
        if let Some(w) = px(e, "width") {
            return Some((w - sides).max(4.0));
        }
    }
    None
}

/// The same at a share of its first width, which it says; `fits`: only when it
/// pushes nothing out.
fn insert_art_as(
    p: &Project,
    address: &str,
    what: &str,
    spot: Spot,
    share: f32,
    fits: bool,
) -> Result<(Outcome, f32)> {
    let t = Tree::load(p)?;
    let dir = art::library_dir(p);
    let (from, piece) = art::find(&dir, what)?;
    // Beside the nearest element that has a place among others.
    let mut e = t.find(address)?;
    if let Some(r) = art_root(&t, e) {
        e = r;
    }
    if crate::yours::registry_use(&t, e) {
        return err(crate::yours::ON_EVERY_SCREEN);
    }
    let mut climbed = false;
    let parent = loop {
        let Some(parent) = t.elems[e].parent else {
            break None;
        };
        if lay(&t, parent) != Lay::Grid {
            break Some(parent);
        }
        e = parent;
        climbed = true;
    };
    if parent.is_some_and(|q| {
        t.comps[t.elems[q].comp].name == "AppWindow" && t.elems[q].parent.is_none()
    }) {
        return err(crate::yours::ON_EVERY_SCREEN);
    }
    let file = t.elems[e].file.clone();
    let (rel, bytes) = art::copy_plan(p, &from, &piece)?;
    let (nw, nh) = art::natural_size(&from).unwrap_or((160.0, 160.0));
    // An icon drawn at 20px would be lost among the words, so it starts larger.
    let least = match t.elems[e].parent.map(|x| lay(&t, x)) {
        Some(Lay::Row) => 32.0,
        _ => 72.0,
    };
    let most = parent.and_then(|q| room(&t, q)).unwrap_or(f32::MAX);
    let w = spot
        .width
        .unwrap_or_else(|| (nw.clamp(least, 240.0).min(most) * share).max(4.0))
        .round()
        .max(1.0);
    let h = (w * nh / nw).round().max(1.0);
    let name = next_name(&t, t.elems[e].comp, "studio-art");
    let url = art_url(p, &file, &rel);
    let colour = if piece.recolor {
        " colorize: Theme.text;"
    } else {
        ""
    };
    let image = |extra: &str| {
        format!(
            "Image {{ source: {url}; width: {w}px; height: {h}px; image-fit: contain;{colour}{extra} }}"
        )
    };
    let place = parent.map_or(Lay::Free, |q| lay(&t, q));
    let new = match place {
        Lay::Column => format!(
            "{name} := HorizontalLayout {{ alignment: center; {} }}",
            image("")
        ),
        Lay::Row => format!(
            "{name} := VerticalLayout {{ alignment: center; {} }}",
            image("")
        ),
        _ => {
            // A little in from the corner, where there is room for that.
            let tall = parent
                .and_then(|q| bind_text(&t, q, "height"))
                .and_then(|v| {
                    v.strip_suffix("px")
                        .or_else(|| v.strip_prefix("Theme.sp-"))?
                        .trim()
                        .parse::<f32>()
                        .ok()
                });
            let from = |room: Option<f32>, size: f32| {
                room.map_or(16.0, |r| ((r - size) / 2.0).clamp(0.0, 16.0))
            };
            let corner = (from(Some(most), w), from(tall, h));
            let (x, y) = spot.at.filter(|_| !climbed).unwrap_or(corner);
            format!(
                "{name} := {}",
                image(&format!(" x: {}px; y: {}px;", x.round(), y.round()))
            )
        }
    };
    let mut c = Change::new(format!("Put in art “{}”", piece.name), String::new());
    let mut edits: Vec<_> = if piece.recolor {
        import_edit(&t, &file, "theme.slint", &["Theme"])
            .into_iter()
            .collect()
    } else {
        vec![]
    };
    match parent {
        Some(parent) => {
            let i = t.elems[parent]
                .children
                .iter()
                .position(|&k| k == e)
                .unwrap_or(0);
            let r = &t.elems[e].outer;
            // Free-placed art goes on top of the rest.
            let free = place == Lay::Free;
            let pad = indent(&t, &file, r.start);
            let n = if spot.before && !free {
                edits.push((r.start..r.start, format!("{new}\n{pad}")));
                i
            } else if free {
                let last = t.elems[parent].children.len();
                let end = &t.elems[t.elems[parent].children[last - 1]].outer;
                edits.push((end.end..end.end, format!("\n{pad}{new}")));
                last
            } else {
                edits.push((r.end..r.end, format!("\n{pad}{new}")));
                i + 1
            };
            let pa = t.address(parent);
            c.on = Some(pa.clone());
            c.shifts.push((pa.clone(), Shift::In(n)));
            c.address = child(&pa, n);
        }
        None => {
            let el = &t.elems[e];
            let n = el.children.len();
            edits.push((el.body.end..el.body.end, format!("    {new}\n")));
            c.on = Some(t.address(e));
            c.address = child(&t.address(e), n);
        }
    }
    if place != Lay::Free {
        c.address.push_str(".0");
    }
    over_a_warning(p, &t, &mut c, parent.unwrap_or(e), None);
    c.fills = Some((t.address(parent.unwrap_or(e)), false));
    c.slint(&t, &file, edits);
    c.bytes.insert(rel, bytes);
    c.fits = fits;
    Ok((commit(p, c)?, w))
}

pub(crate) fn child(parent: &str, n: usize) -> String {
    format!("{}{n}", inside(parent))
}

/// Put another picture in the place of one, or of a drawing.
pub fn replace_art(p: &Project, address: &str, what: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let dir = art::library_dir(p);
    let (from, piece) = art::find(&dir, what)?;
    let e = t.find(address)?;
    let x = art_root(&t, e).map_or(e, |r| art_image(&t, r));
    if t.base(x) != "Image" {
        return err(
            "This isn't a picture, so there is nothing to replace. Hide it and put the art in beside it.",
        );
    }
    let file = t.elems[x].file.clone();
    let (rel, bytes) = art::copy_plan(p, &from, &piece)?;
    let mut c = Change::new(
        format!("Replaced a picture with “{}”", piece.name),
        t.address(x),
    );
    let mut edits = vec![bind_edit(&t, x, "source", &art_url(p, &file, &rel))];
    // Studio's own art keeps its width and takes the new picture's shape.
    if art_root(&t, x).is_some()
        && let Some((nw, nh)) = art::natural_size(&from)
        && let Some(w) = bind_text(&t, x, "width")
            .and_then(|w| w.strip_suffix("px").and_then(|w| w.parse::<f32>().ok()))
    {
        edits.push(bind_edit(
            &t,
            x,
            "height",
            &format!("{}px", (w * nh / nw).round().max(1.0)),
        ));
    }
    if !piece.recolor
        && art_root(&t, x).is_some()
        && let Some(b) = t.elems[x].binds.iter().find(|b| b.name == "colorize")
    {
        edits.push((b.range.clone(), String::new()));
    }
    if let Some(r) = art_root(&t, x)
        && !is_back(&t, r)
        && let Some(on) = t.elems[r].parent
    {
        over_a_warning(p, &t, &mut c, on, Some(x));
        c.fills = Some((t.address(on), false));
    }
    c.slint(&t, &file, edits);
    c.bytes.insert(rel, bytes);
    commit(p, c)
}

/// Put art behind everything in the nearest panel around an element.
pub fn set_background(p: &Project, address: &str, what: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let dir = art::library_dir(p);
    let (from, piece) = art::find(&dir, what)?;
    let mut at = t.find(address)?;
    // From the line it would climb to the registry, behind every screen.
    if crate::yours::registry_use(&t, at) {
        return err(crate::yours::ON_EVERY_SCREEN);
    }
    // A whole screen is the part it is made of.
    while let Some(c) =
        (t.comp_of(at)).filter(|&c| t.elems[at].children.is_empty() && t.uses(c).len() == 1)
    {
        at = t.comps[c].root;
    }
    // The nearest part that can have a picture behind its contents: a plain
    // area, not a row, column or scrolling area, and not a text or a button.
    let panel = loop {
        let b = t.base(host(&t, at));
        // A screen of yours that is a page takes the picture behind its own
        // contents, in its own file.
        let own_page = t.elems[at].parent.is_none()
            && t.elems[at].type_name == "RoundPage"
            && matches!(t.uses(t.elems[at].comp)[..], [one] if crate::yours::registry_use(&t, one));
        let ok = (own_page || ["Rectangle", "Window", "Empty"].contains(&b.as_str()))
            && !t.elems[at].children.is_empty()
            && button_is(&t, at).is_none();
        if ok {
            break at;
        }
        match t.elems[at].parent {
            Some(q) => at = q,
            None => match t.uses(t.elems[at].comp)[..] {
                // Past a screen of yours lies the frame around every screen.
                [one] if crate::yours::registry_use(&t, one) => {
                    return err(crate::yours::ON_EVERY_SCREEN);
                }
                [one] => at = one,
                _ => return err("There is no panel here to put art behind."),
            },
        }
    };
    if t.comps[t.elems[panel].comp].name == "AppWindow" {
        return err(
            "There it would show behind every screen. Choose a part of this screen instead.",
        );
    }
    let file = t.elems[panel].file.clone();
    let (rel, bytes) = art::copy_plan(p, &from, &piece)?;
    let url = art_url(p, &file, &rel);
    let mut c = Change::new(format!("Set the background to “{}”", piece.name), "");
    c.fills = Some((t.address(panel), true));
    // One background per panel: a new one takes the old one's place.
    if let Some(&old) = t.elems[panel].children.iter().find(|&&k| {
        t.elems[k]
            .name
            .as_ref()
            .is_some_and(|n| n.starts_with("studio-back-"))
    }) {
        c.address = t.address(old);
        c.slint(&t, &file, vec![bind_edit(&t, old, "source", &url)]);
        c.bytes.insert(rel, bytes);
        return commit(p, c);
    }
    let name = next_name(&t, t.elems[panel].comp, "studio-back");
    let first = t.elems[panel].children[0];
    let at = t.elems[first].outer.start;
    let pad = indent(&t, &file, at);
    c.slint(
        &t,
        &file,
        vec![(
            at..at,
            format!(
                "{name} := Image {{ source: {url}; x: 0px; y: 0px; width: parent.width; height: parent.height; image-fit: cover; }}\n{pad}"
            ),
        )],
    );
    let pa = t.address(panel);
    c.on = Some(pa.clone());
    c.shifts.push((pa.clone(), Shift::In(0)));
    c.address = child(&pa, 0);
    c.bytes.insert(rel, bytes);
    commit(p, c)
}

fn button_is(t: &Tree, e: usize) -> Option<usize> {
    (click_handler(t, e).is_some() || can_click(t, e).is_some()).then_some(e)
}

/// What to change of a picture; `None` leaves it as it is.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct NewArt {
    pub width: Option<f32>,
    /// `left`, `center` or `right` (`top`, `bottom` in a row).
    pub align: Option<String>,
    /// A colour, or `none` for the picture's own colours.
    pub color: Option<String>,
    /// Move free-placed art by this much.
    pub by: Option<(f32, f32)>,
}

/// Resize, align or recolour a picture.
pub fn edit_art(p: &Project, address: &str, a: &NewArt) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let root = art_root(&t, e);
    let x = root.map_or(e, |r| art_image(&t, r));
    if t.base(x) != "Image" {
        return err("This isn't a picture. Pick the art first.");
    }
    let file = t.elems[x].file.clone();
    let mut edits = vec![];
    let mut what = vec![];
    let mut nudge = false;
    if let Some(w) = a.width {
        if !(4.0..=2000.0).contains(&w) {
            return err("A width is between 4 and 2000.");
        }
        let px = |n: &str| {
            bind_text(&t, x, n)
                .and_then(|v| v.strip_suffix("px").and_then(|v| v.parse::<f32>().ok()))
        };
        edits.push(bind_edit(&t, x, "width", &format!("{w}px")));
        match (px("width"), px("height")) {
            (Some(ow), Some(oh)) if ow > 0.0 => edits.push(bind_edit(
                &t,
                x,
                "height",
                &format!("{}px", (w * oh / ow).round().max(1.0)),
            )),
            // A picture with no written size follows its own shape.
            (_, None) if bind_text(&t, x, "height").is_none() => {}
            _ => {
                return err(
                    "This picture's size follows the screen around it. Replace it or put art beside it.",
                );
            }
        }
        what.push(format!("{w} wide"));
    }
    if let Some(al) = &a.align {
        let v = match al.as_str() {
            "left" | "top" => "start",
            "center" => "center",
            "right" | "bottom" => "end",
            _ => return err("Art can be aligned left, center or right."),
        };
        let Some(r) = root.filter(|&r| r != x) else {
            return err("This picture has no left, center or right here. Move it instead.");
        };
        edits.push(bind_edit(&t, r, "alignment", v));
        what.push(format!("aligned {al}"));
    }
    if let Some(v) = &a.color {
        if v == "none" {
            match t.elems[x].binds.iter().find(|b| b.name == "colorize") {
                Some(b) => edits.push((b.range.clone(), String::new())),
                None => return err("It has its own colours already."),
            }
            what.push("its own colours".into());
        } else {
            let v = colour(v)?;
            if v.starts_with("Theme.") {
                edits.extend(import_edit(&t, &file, "theme.slint", &["Theme"]));
            }
            what.push(format!("colour {}", v.trim_start_matches("Theme.")));
            edits.push(bind_edit(&t, x, "colorize", &v));
        }
    }
    if let Some((dx, dy)) = a.by {
        for (n, d) in [("x", dx), ("y", dy)] {
            let Some(v) = bind_text(&t, x, n)
                .and_then(|v| v.strip_suffix("px").and_then(|v| v.parse::<f32>().ok()))
            else {
                return err(
                    "This art stands in a row or a column. Use Earlier and Later to move it.",
                );
            };
            edits.push(bind_edit(&t, x, n, &format!("{}px", v + d)));
        }
        let small = dx.abs() + dy.abs() <= 20.0;
        what.push(if small { "nudged" } else { "moved" }.into());
        nudge = small && a.width.is_none() && a.align.is_none() && a.color.is_none();
    }
    if edits.is_empty() {
        return err("Nothing to change was given.");
    }
    let mut c = Change::new(format!("Set art: {}", what.join(", ")), t.address(x));
    c.joins = nudge;
    if (a.width.is_some() || a.by.is_some())
        && !is_back(&t, root.unwrap_or(x))
        && let Some(on) = t.elems[root.unwrap_or(x)].parent
    {
        over_a_warning(p, &t, &mut c, on, Some(x));
        c.fills = Some((t.address(on), false));
    }
    c.slint(&t, &file, edits);
    commit(p, c)
}

/// Take art away that Studio put in. The app's own pictures are hidden.
pub fn remove_art(p: &Project, address: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let Some(r) = art_root(&t, e) else {
        if t.base(e) == "Image" {
            return hide(p, address);
        }
        return err("This isn't art. To take it away, hide it.");
    };
    let el = &t.elems[r];
    let Some(parent) = el.parent else {
        return err("This isn't art. To take it away, hide it.");
    };
    let text = &t.files[&el.file].text;
    // The art's own line goes with it.
    let line = text[..el.outer.start].rfind('\n').unwrap_or(el.outer.start);
    let start = if text[line..el.outer.start].trim().is_empty() {
        line
    } else {
        el.outer.start
    };
    let mut c = Change::new("Took art away", t.address(parent));
    let rel_img = bind_text(&t, art_image(&t, r), "source");
    c.slint(&t, &el.file, vec![(start..el.outer.end, String::new())]);
    let i = t.elems[parent]
        .children
        .iter()
        .position(|&k| k == r)
        .unwrap_or(0);
    c.shifts.push((t.address(parent), Shift::Out(i)));
    let _ = rel_img;
    commit(p, c)
}

// -------------------------------------------------------------------- wiring

/// Make a button open a screen.
pub fn wire(p: &Project, address: &str, route: &str) -> Result<Outcome> {
    if route.is_empty() {
        return err("Choose a screen first. Nothing was changed.");
    }
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    let Some(b) = button_of(&t, e) else {
        return err("This isn't a button. Pick the button itself.");
    };
    let routes = crate::screens::list(p, &t)?;
    let Some(to) = routes
        .iter()
        .find(|s| s.route == route && (s.kind == "main" || s.kind == "old"))
    else {
        return err(format!("There is no screen “{route}”."));
    };
    let address = t.address(b);
    let el = &t.elems[b];
    let file = el.file.clone();
    let mut c = Change::new(
        format!("Made {} open {}", title(&t, b), to.title),
        address.clone(),
    );
    let button = title(&t, b);
    let button = match button.strip_suffix(" (button)") {
        Some(words) if words.starts_with('“') => format!("the button {words}"),
        _ => button,
    };
    c.will = Some(format!("This makes {button} open {}.", to.title));
    // A screen of yours is opened by its id; from one, an original screen is
    // reached by leaving them (SP-6).
    let in_registry = crate::yours::registered(&t, route);
    let nav = crate::yours::nav_file(&t.base);
    let route_enum = &t.base.ui.route_enum;
    let back = t.base.back_file();
    let (go, mut edits): (_, Vec<_>) = if in_registry {
        (
            format!("{{ {}(\"{route}\"); }}", crate::yours::OPEN_CALL),
            import_edit(&t, &file, &nav, &["YourScreens"])
                .into_iter()
                .collect(),
        )
    } else if to.yours {
        // A promoted screen: the way to it remembers where it came from.
        (
            format!("{{ {}(Route.{route}); }}", crate::yours::ROUTES_OPEN),
            import_edit(&t, &file, route_enum, &["Route"])
                .into_iter()
                .chain(import_edit(&t, &file, &back, &["YourRoutes"]))
                .collect(),
        )
    } else if crate::yours::on_yours(&t, b) {
        (
            format!("{{ {}(Route.{route}); }}", crate::yours::LEAVE_CALL),
            import_edit(&t, &file, route_enum, &["Route"])
                .into_iter()
                .chain(import_edit(&t, &file, &nav, &["YourScreens"]))
                .collect(),
        )
    } else {
        (
            format!("{{ ShellBridge.navigate(Route.{route}); }}"),
            import_edit(&t, &file, route_enum, &["ShellBridge", "Route"])
                .into_iter()
                .collect(),
        )
    };
    // It has somewhere to go now.
    for k in [
        crate::yours::NO_CODE,
        crate::yours::UNWIRED,
        crate::yours::COPIED,
    ] {
        c.drop_flags.push((address.clone(), k.into()));
    }
    if let Some(h) = click_handler(&t, b) {
        let was = press(&t, b, h);
        if was.work.is_empty() && was.opens == [route] {
            return err(format!(
                "{} opens that already. Nothing was changed.",
                capital(&title(&t, b))
            ));
        }
        // Its own handler may name no bridge member, for C3 to count.
        if !crate::yours::on_yours(&t, b)
            && gives_work(&t, b, &el.handlers[h].node, &mut HashSet::new())
        {
            c.own.push((t.base.ui_rel(&file), "bridge"));
        }
        if !was.work.is_empty() {
            c.add_flags.push(Flag {
                kind: "button".into(),
                address,
                text: format!(
                    "{} did other work before, and that work no longer runs. It now only opens {}.\nProgram code: {}.",
                    capital(&title(&t, b)),
                    to.title,
                    was.work.join("; ")
                ),
            });
        }
        edits.push((el.handlers[h].body.clone(), go));
    } else if let Some(cb) = can_click(&t, b) {
        edits.push((el.body.start..el.body.start, format!(" {cb} => {go}")));
    }
    c.slint(&t, &file, edits);
    let mut o = commit(p, c)?;
    if needs_profile(p, route) {
        o.warning = Some(format!(
            "{} shows one open Refugium. Pressed while none is open (on Start, for one), the button does nothing.",
            to.title
        ));
    }
    Ok(o)
}

pub(crate) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Whether the app refuses to open a route without an open Refugium, read
/// from `Route::needs_profile`: the routes it names need none.
pub fn needs_profile(p: &Project, route: &str) -> bool {
    use syn::visit::Visit;
    // A screen of the registry is no route: it shows with no Refugium open.
    if Tree::load(p).is_ok_and(|t| crate::yours::registered(&t, route)) {
        return false;
    }
    struct V(Vec<String>, bool);
    impl<'a> Visit<'a> for V {
        fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
            if i.sig.ident == "needs_profile" {
                let s = i
                    .block
                    .stmts
                    .iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<String>();
                self.1 = s.contains("Not");
                syn::visit::visit_impl_item_fn(self, i);
            }
        }
        fn visit_macro(&mut self, m: &'a syn::Macro) {
            let mut last = String::new();
            for t in m.tokens.clone() {
                if let proc_macro2::TokenTree::Ident(i) = t {
                    last = i.to_string();
                    self.0.push(last.clone());
                }
            }
            let _ = last;
        }
        fn visit_pat(&mut self, x: &'a syn::Pat) {
            if let syn::Pat::Path(q) = x
                && let Some(s) = q.path.segments.last()
            {
                self.0.push(s.ident.to_string());
            }
            syn::visit::visit_pat(self, x);
        }
    }
    let Ok(src) = p.read(&p.manifest().screens.route_file) else {
        return false;
    };
    let Ok(ast) = syn::parse_file(&src) else {
        return false;
    };
    let mut v = V(vec![], false);
    v.visit_file(&ast);
    let camel: String = route.split('-').map(capital).collect();
    v.1 && !v.0.contains(&camel)
}

// --------------------------------------------------------------------- notes

/// Write a note on an element or a screen; empty words take it away.
pub fn note(p: &Project, address: &str, words: &str) -> Result<Outcome> {
    p.writable()?;
    let mut all = notes(p);
    let words = words.trim();
    crate::secrets::keep(words)?;
    let label = if words.is_empty() {
        let n = all.len();
        all.retain(|x| x.address != address);
        if all.len() == n {
            return err("There is no note here.");
        }
        "Took a note away".to_owned()
    } else {
        all.retain(|x| x.address != address);
        all.push(Note {
            address: address.into(),
            text: words.into(),
        });
        format!("Wrote a note: “{}”", short(words))
    };
    let mut c = Change::new(label, address);
    c.notes = Some(all);
    commit(p, c)
}

#[cfg(test)]
mod hidden_tests {
    use super::*;

    /// A hide with no address takes no part out of a check.
    #[test]
    fn a_hide_with_no_address_holds_no_part() {
        assert!(!within("wallet.slint#RingCard/7", ""));
        assert!(within(
            "wallet.slint#RingCard/7.0",
            "wallet.slint#RingCard/7"
        ));
        assert!(!within(
            "wallet.slint#RingCard/70",
            "wallet.slint#RingCard/7"
        ));
    }
}
