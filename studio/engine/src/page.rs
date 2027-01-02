//! The page “What I changed” (the spec 6): what differs between the
//! wallet the project started from and its files as they are now, in words and
//! in pictures before and after, in one file that needs no network.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::export::{self, Told};
use crate::project::{Project, Result, STUDIO_DIR, StudioError, err, file_at};
use crate::projects::run_dir;
use crate::rust_text::RustIndex;
use crate::screens::{self, Screen};
use crate::slint_tree::Tree;
use crate::{drawn, live, ops, overrides, reasons, secrets, shots, texts, versions, wishes};

/// T-63.
pub const NOTHING: &str = "Nothing is changed yet, so there is no page to make.";
/// T-64.
pub const MOVED_ON: &str =
    "The project changed while this was being made. Nothing was written. Try again.";
/// T-62.
const LAST: &str = "Made with Refugium Studio. All pictures show made-up sample data.";
/// T-61.
const NO_NOW: &str = "No picture: Studio could not draw this screen.";
const EMPTY: &str = "No picture: this screen is empty in Studio.";
const NO_BEFORE: &str = "No picture from before: Studio could not run the wallet as it was.";
/// T-19, its first line.
const CANNOT_SHOW: &str = "No picture: Studio cannot show this change on a screen.";
pub(crate) const FOLDER: &str = "No picture: it would show a folder of this computer.";
const SAME: &str =
    "The picture is the same before and after: the change does not show with the sample data.";
/// T-18, over the pictures.
const BEFORE: &str = "Before: as the wallet has it";
const NOW: &str = "Now";
/// T-57.
const MANY: &str = "Shown on many screens";
const YOURS: &str = "Your screens";
const NO_PICTURE: &str = "Changes with no picture";
/// T-53.
const GETTING: &str = "Getting the wallet as it was ready. This takes some minutes the first time…";

/// The designs of the Dashboard: the look's name, its design and palette, in
/// the order in which the first that differs is shown.
const LOOKS: [(&str, &str, &str); 5] = [
    ("Map", "Map", "Midnight"),
    ("Map on paper", "Map", "Paper"),
    ("Cards", "Cards", "Midnight"),
    ("Register", "Register", "Midnight"),
    ("Guided", "Guided", "Midnight"),
];

/// One change, as `changed --json` says it.
#[derive(Clone, Debug, Serialize)]
pub struct Change {
    /// The screens it shows on.
    pub screens: Vec<String>,
    pub kind: &'static str,
    pub text: String,
    /// The file inside the project.
    pub path: String,
    /// The reasons given for it.
    pub reasons: Vec<String>,
    /// Address to frame in the current screen.
    #[serde(skip)]
    pub at: Option<String>,
    /// Address to frame in the original screen.
    #[serde(skip)]
    pub was: Option<String>,
    /// The source's own words, for the line `Details`.
    #[serde(skip)]
    detail: String,
}

/// A page that was written.
#[derive(Debug)]
pub struct Written {
    pub path: PathBuf,
    /// Each screen with a picture missing, and why (T-61).
    pub missing: Vec<(String, String)>,
}

struct Found {
    changes: Vec<Change>,
    screens: Vec<Screen>,
    /// The words the app has now and did not have, each with its file.
    new_words: Vec<(String, String)>,
}

impl Found {
    fn screen(&self, id: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.id == id)
    }

    fn title(&self, id: &str) -> String {
        self.screen(id).map_or(id, |s| &s.title).to_owned()
    }
}

#[test]
fn report_sizes_match_the_editor() {
    assert_eq!(value(&Some("38px".into())), "38 px");
    assert_eq!(value(&Some("large".into())), "large");
}

/// A value of a look as a holder reads it.
fn value(v: &Option<String>) -> String {
    let Some(v) = v else {
        return "as the piece has it".into();
    };
    if let Some((name, _)) = ops::COLOURS.iter().find(|c| c.1 == v) {
        return (*name).to_owned();
    }
    match v.strip_suffix("px") {
        Some(n) if n.parse::<f64>().is_ok() => format!("{n} px"),
        _ => v.clone(),
    }
}

/// A change of `compare`, in the words of the page (T-58).
fn said(c: &export::Change) -> String {
    match &c.told {
        Told::AsSaid => c.text.clone(),
        Told::Words { was, now } => format!("Words: “{was}” now reads “{now}”"),
        Told::Look {
            part,
            label,
            was,
            now,
        } => {
            let label = if label.starts_with("padding") || label == "spacing" {
                "room"
            } else {
                label
            };
            format!(
                "Look of {part}: {label} was {}, now {}",
                value(was),
                value(now)
            )
        }
        Told::Picture { name, put: true } => format!("Picture put in: {name}"),
        Told::Picture { name, put: false } => format!("Picture taken away: {name}"),
        Told::Moved { part } => format!("Moved: {part}"),
    }
}

/// The words every part of `t` shows, with the file each is in.
fn words_in(t: &Tree) -> Vec<(String, String)> {
    let mut out = vec![];
    for e in &t.elems {
        for b in &e.binds {
            let Some(x) = &b.expr else { continue };
            for w in texts::in_expression(x) {
                out.push((w.template.shown(), e.file.clone()));
            }
        }
    }
    out
}

/// The program's words that changed: the file, what was there, what is there.
fn program_words(
    p: &Project,
    read: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<(String, Option<String>, String)>> {
    let (now, was) = (RustIndex::load(p)?, RustIndex::load_from(p, read)?);
    let files: BTreeSet<&str> = now.texts.iter().map(|t| t.file.as_str()).collect();
    let mut out = vec![];
    for file in files {
        let of = |ix: &RustIndex| -> Vec<String> {
            (ix.texts.iter())
                .filter(|t| t.file == file)
                .map(|t| t.template.shown())
                .collect()
        };
        let mut gone = of(&was);
        let mut new = vec![];
        for t in of(&now) {
            match gone.iter().position(|g| *g == t) {
                Some(i) => {
                    gone.remove(i);
                }
                None => new.push(t),
            }
        }
        let mut gone = gone.into_iter();
        for t in new {
            out.push((file.to_owned(), gone.next(), t));
        }
    }
    Ok(out)
}

/// Whether two Rust sources differ in nothing but the words of their strings.
fn only_words(was: &str, now: &str) -> bool {
    fn blank(t: proc_macro2::TokenStream, out: &mut String) {
        use proc_macro2::TokenTree;
        for x in t {
            match x {
                TokenTree::Group(g) => {
                    let _ = write!(out, "{:?}(", g.delimiter());
                    blank(g.stream(), out);
                    out.push(')');
                }
                TokenTree::Literal(l) => {
                    let l = l.to_string();
                    let words = l.starts_with('"') || l.starts_with("r\"") || l.starts_with("r#");
                    out.push_str(if words { "\"\" " } else { &l });
                    out.push(' ');
                }
                x => {
                    let _ = write!(out, "{x} ");
                }
            }
        }
    }
    let shape = |s: &str| {
        let t: proc_macro2::TokenStream = s.parse().ok()?;
        let mut out = String::new();
        blank(t, &mut out);
        Some(out)
    };
    shape(was).is_some_and(|w| shape(now) == Some(w))
}

/// What differs between the base and the project's files (6.1).
fn find(p: &Project) -> Result<Found> {
    let commit = p
        .base()
        .ok_or_else(|| StudioError("this project names no source it started from".into()))?;
    let read = |rel: &str| {
        file_at(p.root(), commit, rel)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let t1 = Tree::load(p)?;
    let over: BTreeMap<String, String> = (t1.files.keys())
        .filter_map(|f| {
            let rel = p.ui_rel(f);
            read(&rel).map(|s| (rel, s))
        })
        .collect();
    let t0 = Tree::load_with(p, &over)?;
    let screens = screens::list(p, &t1)?;
    let originals: Vec<Screen> = screens.iter().filter(|s| !s.yours).cloned().collect();
    // The screens of the wallet a part shows on, in the order of the list.
    let shown = |t: &Tree, e: usize| -> Vec<String> {
        let (on, every) = screens::shown_on(t, &originals, e);
        if every {
            (originals.iter())
                .filter(|s| s.kind != "old")
                .map(|s| s.id.clone())
                .collect()
        } else {
            on.iter().map(|s| s.id.clone()).collect()
        }
    };
    let old = |file: &str| read(&p.ui_rel(file)).is_some();
    let mut changes: Vec<Change> = vec![];
    // The files a change already says.
    let mut told: BTreeSet<String> = BTreeSet::new();
    // And those with a change it cannot say.
    let mut unsaid: BTreeSet<String> = BTreeSet::new();
    let change = |c: &export::Change, on: Vec<String>, file: &str| {
        let detail = match &c.told {
            Told::Look { was, now, .. } => format!(
                "{} → {}, {}",
                was.as_deref().unwrap_or("-"),
                now.as_deref().unwrap_or("-"),
                p.ui_rel(file)
            ),
            _ => p.ui_rel(file),
        };
        Change {
            screens: on,
            kind: c.kind,
            text: said(c),
            path: p.ui_rel(file),
            reasons: vec![],
            at: c.at.map(|e| t1.address(e)),
            was: c.was.map(|e| t0.address(e)),
            detail,
        }
    };
    let host = &p.manifest().ui.yours_host;
    for (i, c) in t1.comps.iter().enumerate() {
        // The list of your screens is Studio's own.
        if c.file == *host || !old(&c.file) {
            continue;
        }
        let Some(c0) = t0.same_comp(&t1, i) else {
            continue;
        };
        let (root0, root1) = (t0.comps[c0].root, t1.comps[i].root);
        if export::fp(&t0, root0) == export::fp(&t1, root1) {
            continue;
        }
        if c.is_global {
            unsaid.insert(p.ui_rel(&c.file));
            continue;
        }
        // A screen of yours that was in the source already.
        let yours = screens.iter().find(|s| {
            s.yours && export::yours_root(&t1, s).is_some_and(|(_, file)| file == c.file)
        });
        let of = |e: usize, t: &Tree| match yours {
            Some(s) => vec![s.id.clone()],
            None => shown(t, e),
        };
        let cmp = export::compare(&t0, &t1, root0, root1, &|e| live::of(&t0, e));
        let mut any = false;
        let new = cmp.new.iter().map(|&n| export::added(&t1, n));
        for x in cmp.changes.iter().cloned().chain(new) {
            let on = match (x.at, x.was) {
                (Some(e), _) => of(e, &t1),
                (None, Some(e)) => of(e, &t0),
                (None, None) => vec![],
            };
            let file = match (x.at, x.was) {
                (Some(e), _) => t1.elems[e].file.clone(),
                (None, Some(e)) => t0.elems[e].file.clone(),
                (None, None) => c.file.clone(),
            };
            told.insert(p.ui_rel(&file));
            changes.push(change(&x, on, &file));
            any = true;
        }
        // Buttons that open another screen now.
        for &(o, n) in &cmp.paired {
            let opens = |t: &Tree, e: usize| {
                ops::click_handler(t, e).map(|h| (ops::press(t, e, h).opens, h))
            };
            let text =
                |t: &Tree, e: usize, h: usize| t.elems[e].handlers[h].node.text().to_string();
            let (a, b) = (opens(&t0, o), opens(&t1, n));
            let was = a.as_ref().map(|x| &x.0);
            let now = b.as_ref().map(|x| &x.0);
            match now.and_then(|r| r.first()) {
                Some(route) if was != now => {
                    let to = (originals.iter())
                        .chain(screens.iter().filter(|s| s.yours))
                        .find(|s| &s.route == route || &s.id == route)
                        .map_or(route.clone(), |s| s.title.clone());
                    let part = ops::title(&t1, n).replace(" (button)", "");
                    let file = t1.elems[n].file.clone();
                    let mut x =
                        export::Change::new("button", format!("The button {part} now opens {to}"));
                    (x.at, x.was) = (Some(n), Some(o));
                    told.insert(p.ui_rel(&file));
                    changes.push(change(&x, of(n, &t1), &file));
                    any = true;
                }
                _ => {
                    let h0 = a.map(|x| text(&t0, o, x.1));
                    if h0 != b.map(|x| text(&t1, n, x.1)) {
                        unsaid.insert(p.ui_rel(&t1.elems[n].file));
                    }
                }
            }
        }
        if !any {
            unsaid.insert(p.ui_rel(&c.file));
        }
    }
    // Your screens that the source did not have.
    let mut yours_files = BTreeSet::new();
    for s in screens.iter().filter(|s| s.yours) {
        let Some((_, file)) = export::yours_root(&t1, s) else {
            continue;
        };
        yours_files.insert(p.ui_rel(&file));
        if old(&file) {
            continue;
        }
        let on = vec![s.id.clone()];
        let copy = export::original_of(&t1, &screens, &file);
        let first = export::Change::new(
            "screen",
            match copy {
                Some(o) => format!("Copy of {}", o.title),
                None => "New screen".to_owned(),
            },
        );
        changes.push(change(&first, on.clone(), &file));
        if copy.is_some() {
            for mut x in export::differences(p, &s.id)?.changes {
                // The part before is the copy's first form, not the wallet's.
                x.was = None;
                changes.push(change(&x, on.clone(), &file));
            }
        }
    }
    let words = program_words(p, &read)?;
    for (file, was, now) in &words {
        let text = match was {
            Some(w) => format!("Words: “{w}” now reads “{now}”"),
            None => format!("Words: “{now}” is new"),
        };
        told.insert(file.clone());
        changes.push(Change {
            screens: vec![],
            kind: "words",
            text,
            path: file.clone(),
            reasons: vec![],
            at: None,
            was: None,
            detail: file.clone(),
        });
    }
    if !words.is_empty() {
        place_words(p, &originals, &words, &mut changes);
    }
    // What cannot be said in words: one line for each file.
    let host = p.ui_rel(host);
    let art = &p.manifest().ui.art_dir;
    for f in versions::differing(p, commit)? {
        if f.starts_with(&format!("{STUDIO_DIR}/")) || f == host || yours_files.contains(&f) {
            continue;
        }
        let said_by_name = || {
            let name = f.rsplit('/').next().unwrap_or(&f);
            changes
                .iter()
                .any(|c| c.kind == "art" && c.text.contains(name))
        };
        let said = if f.ends_with(".rs") {
            match (read(&f), p.read(&f)) {
                (Some(was), Ok(now)) => only_words(&was, &now),
                _ => false,
            }
        } else if f.starts_with(&format!("{art}/")) {
            said_by_name()
        } else {
            told.contains(&f)
        };
        if !said {
            unsaid.insert(f);
        }
    }
    for f in unsaid {
        changes.push(Change {
            screens: vec![],
            kind: "file",
            text: format!("Changed, and Studio cannot say it in words: {f}"),
            path: f.clone(),
            reasons: vec![],
            at: None,
            was: None,
            detail: f,
        });
    }
    // Two changes with the same words on the same part are one.
    let mut seen = BTreeSet::new();
    changes.retain(|c| seen.insert((c.at.clone(), c.was.clone(), c.path.clone(), c.text.clone())));
    let records = overrides::records(p);
    for c in &mut changes {
        let here = |a: &str| c.at.as_deref() == Some(a) || c.was.as_deref() == Some(a);
        c.reasons = records
            .iter()
            .filter(|r| {
                if r.address.is_empty() {
                    r.path == c.path
                } else {
                    here(&r.address)
                }
            })
            .map(|r| r.id.clone())
            .collect();
    }
    let before: BTreeSet<String> = words_in(&t0).into_iter().map(|w| w.0).collect();
    let mut new_words: Vec<(String, String)> = (words_in(&t1).into_iter())
        .filter(|w| !before.contains(&w.0))
        .map(|(w, f)| (w, p.ui_rel(&f)))
        .collect();
    new_words.extend(words.into_iter().map(|(f, _, now)| (now, f)));
    Ok(Found {
        changes,
        screens,
        new_words,
    })
}

/// The screens the program's new words are drawn on.
fn place_words(
    p: &Project,
    originals: &[Screen],
    words: &[(String, Option<String>, String)],
    changes: &mut [Change],
) {
    let all: Vec<&Screen> = originals.iter().filter(|s| !s.empty).collect();
    let Ok(pages) = drawn::pages(p, &all) else {
        return;
    };
    for (file, _, now) in words {
        // Of a text with values filled in, its longest run of words.
        let piece = (now.split(['{', '}']).step_by(2))
            .map(str::trim)
            .max_by_key(|w| w.len())
            .unwrap_or_default();
        if piece.len() < 4 {
            continue;
        }
        let on: Vec<String> = all
            .iter()
            .filter(|s| {
                (pages.iter())
                    .filter(|x| x.id == s.id)
                    .any(|x| x.texts.iter().any(|t| t.text.contains(piece)))
            })
            .map(|s| s.id.clone())
            .collect();
        for c in changes.iter_mut() {
            if c.path == *file && c.at.is_none() && c.text.ends_with(&format!("“{now}”")) {
                c.screens = on.clone();
            }
            if c.path == *file && c.at.is_none() && c.text.contains(&format!("“{now}” is new"))
            {
                c.screens = on.clone();
            }
        }
    }
}

/// `changed`: the changes, without pictures.
pub fn changed(p: &Project) -> Result<Vec<Change>> {
    Ok(find(p)?.changes)
}

/// The same as `changed` says it: a line for each, under its screen.
pub fn text(p: &Project) -> Result<String> {
    let found = find(p)?;
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    let many = |c: &&Change| c.screens.len() > 1;
    let mut add = |name: String, c: &str| {
        let at = groups.iter().position(|g| g.0 == name).unwrap_or_else(|| {
            groups.push((name, vec![]));
            groups.len() - 1
        });
        groups[at].1.push(c.to_owned());
    };
    for c in found.changes.iter().filter(many) {
        add(MANY.into(), &c.text);
    }
    for s in &found.screens {
        for c in &found.changes {
            if c.screens.len() == 1 && c.screens[0] == s.id {
                add(s.title.clone(), &c.text);
            }
        }
    }
    for c in found.changes.iter().filter(|c| c.screens.is_empty()) {
        add(NO_PICTURE.into(), &c.text);
    }
    if groups.is_empty() {
        return Ok("None.\n".into());
    }
    let mut out = String::new();
    for (name, lines) in groups {
        let _ = writeln!(out, "{name}");
        for l in lines {
            let _ = writeln!(out, "  {l}");
        }
    }
    Ok(out)
}

/// Whether the wallet's source, as it was, holds `words` as one string: asked
/// once each.
struct Wallet<'a> {
    p: &'a Project,
    asked: RefCell<HashMap<String, bool>>,
}

impl Wallet<'_> {
    fn has(&self, words: &str) -> bool {
        if let Some(&a) = self.asked.borrow().get(words) {
            return a;
        }
        // git takes each line of a pattern for a pattern of its own.
        let one = !words.contains(['\n', '\r']);
        // The words go to git on its standard input: they are words somebody
        // typed, and other programs can read a command line.
        let a = one
            && self.p.base().is_some_and(|commit| {
                let git = Command::new("git")
                    .arg("-C")
                    .arg(self.p.root())
                    .args(["grep", "-q", "-F", "-f", "-", commit, "--", "crates"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                git.is_ok_and(|mut git| {
                    let told =
                        (git.stdin.take()).is_some_and(|mut to| writeln!(to, "{words}").is_ok());
                    git.wait().is_ok_and(|s| s.success()) && told
                })
            });
        self.asked.borrow_mut().insert(words.to_owned(), a);
        a
    }

    /// `s` as the page may hold it: its paths and addresses replaced.
    fn clean(&self, s: &str) -> String {
        secrets::scrub(s, &|w| self.has(w))
    }

    /// The same, for HTML.
    fn html(&self, s: &str) -> String {
        escaped(&self.clean(s))
    }

    fn secret(&self, s: &str) -> bool {
        secrets::holds_typed_secret(s, &|w| self.has(w))
    }
}

/// Whether `s` holds a secret that the wallet's own source does not.
pub(crate) fn holds_new_secret(p: &Project, s: &str) -> bool {
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    wallet.secret(s)
}

/// Words as a copy that leaves the project may hold them: a secret is left out
/// (T-83), paths and addresses are replaced (T-67).
pub(crate) fn shareable(p: &Project) -> impl Fn(&str) -> String + '_ {
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    move |s: &str| {
        if wallet.secret(s) {
            secrets::LEFT_OUT.to_owned()
        } else {
            wallet.clean(s)
        }
    }
}

/// A file as a copy that leaves the project may hold it. It is judged whole
/// before line by line, so that words on several lines are left out like those
/// on one line: one mark stands for the lines they are on.
pub(crate) fn shareable_file(p: &Project) -> impl Fn(&str) -> String + '_ {
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    move |file: &str| {
        let hidden: Vec<_> = (secrets::spans(file).into_iter())
            .filter(|r| !wallet.has(&file[r.clone()]))
            .collect();
        let mut out = String::new();
        // Where the next line begins, and where the last secret marked ends.
        let (mut at, mut marked) = (0, 0);
        for piece in file.split_inclusive('\n') {
            let line = piece
                .strip_suffix('\n')
                .map_or(piece, |l| l.strip_suffix('\r').unwrap_or(l));
            let end = (hidden.iter())
                .filter(|r| r.start < at + piece.len() && r.end > at)
                .map(|r| r.end)
                .max();
            let goes_on = marked > at;
            at += piece.len();
            match end {
                Some(end) => marked = marked.max(end),
                None if wallet.secret(line) => {}
                None => {
                    out.push_str(&wallet.clean(line));
                    out.push('\n');
                    continue;
                }
            }
            if !goes_on {
                out.push_str(secrets::LEFT_OUT);
                out.push('\n');
            }
        }
        // What is seen only past marks nobody sees cannot be told apart by
        // line: nothing of the file goes.
        if wallet.secret(&out) {
            return format!("{}\n", secrets::LEFT_OUT);
        }
        out
    }
}

/// Check every typed field against its own previous text (6.3). Only the
/// additional checks on generated source and notes may recognise examples
/// from the wallet's source.
pub(crate) fn keep_written(
    p: &Project,
    typed: &[(String, String)],
    files: &BTreeMap<String, String>,
    notes: &[String],
) -> Result<()> {
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    for (old, new) in typed {
        secrets::keep_edit(old, new)?;
    }
    // A line break is written `\n` in a string of the source.
    let plain = |s: &str| s.replace("\\n", " ");
    let adds = |old: &str, new: &str| {
        let mut had = secrets::found(old);
        secrets::found(new).into_iter().any(|w| {
            let at = had.iter().position(|h| *h == w);
            if let Some(n) = at {
                had.swap_remove(n);
            }
            at.is_none() && !wallet.has(w)
        })
    };
    for (rel, new) in files {
        if !rel.ends_with(".slint") && !rel.ends_with(".rs") {
            continue;
        }
        let old = std::fs::read_to_string(p.path(rel)).unwrap_or_default();
        if adds(&plain(&old), &plain(new)) {
            return err(secrets::NOT_KEPT);
        }
    }
    let old: Vec<String> = ops::notes(p).into_iter().map(|n| n.text).collect();
    // No note's words run on into the next.
    if adds(&old.join(" . "), &notes.join(" . ")) {
        return err(secrets::NOT_KEPT);
    }
    Ok(())
}

fn counted(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn not_written(what: &str) -> StudioError {
    StudioError(format!(
        "Not written: {what} holds what looks like a secret key or seed words. Take it out, then try again. The old words stay in this project's history and saved versions on this machine and are never in the hand-over."
    ))
}

/// Stop before anything is made if a secret would be on the page or in a
/// record (6.3).
fn refuse_secrets(
    p: &Project,
    wallet: &Wallet,
    found: &Found,
    rows: &[reasons::Listed],
    wishes: &[wishes::Row],
    version: Option<&str>,
) -> Result<()> {
    // A file's own name first: the other refusals would print it.
    if found.changes.iter().any(|c| wallet.secret(&c.path)) {
        return Err(not_written("the name of a file"));
    }
    let project = p.root().file_name().unwrap_or_default().to_string_lossy();
    if wallet.secret(&project) {
        return Err(not_written("the name of this project"));
    }
    for r in rows {
        if wallet.secret(&r.reason) {
            return Err(not_written(&format!("the reason {}", r.id)));
        }
        if r.log.iter().any(|e| wallet.secret(&e.name)) {
            return Err(not_written(&format!("a name on the reason {}", r.id)));
        }
    }
    for r in wishes {
        let w = &r.wish;
        if wallet.secret(&w.id) {
            return Err(not_written("the words in .studio/wishes.json"));
        }
        if wallet.secret(&w.text) || w.log.iter().any(|e| wallet.secret(&e.name)) {
            return Err(not_written(&format!("the wish {}", w.id)));
        }
        if wallet.secret(&r.title) {
            return Err(not_written("the name of a screen"));
        }
    }
    for n in ops::notes(p) {
        if wallet.secret(&n.text) {
            return Err(not_written(&format!("the note on {}", n.address)));
        }
    }
    if found.screens.iter().any(|s| wallet.secret(&s.title)) {
        return Err(not_written("the name of a screen"));
    }
    if version.is_some_and(|v| wallet.secret(v)) {
        return Err(not_written("the name of a version"));
    }
    for (words, file) in &found.new_words {
        if wallet.secret(words) {
            return Err(not_written(&format!("the words in {file}")));
        }
    }
    // Whatever else a change says: a part's words, a picture's name.
    for c in &found.changes {
        if wallet.secret(&c.text) || wallet.secret(&c.detail) {
            return Err(not_written(&format!("the words in {}", c.path)));
        }
    }
    Ok(())
}

/// The pictures of one screen in one look.
#[derive(Default)]
struct Drawn {
    plain: Vec<u8>,
    framed: Option<Vec<u8>>,
    numbers: Vec<u64>,
    /// A text on it names a folder of this computer.
    folder: bool,
}

impl Drawn {
    fn shown(&self) -> &[u8] {
        self.framed.as_deref().unwrap_or(&self.plain)
    }
}

/// The pictures of one side, by look and screen.
type Side = std::result::Result<HashMap<(&'static str, String), Drawn>, String>;

/// What is to be drawn: the screens of a side, each with its frames.
type Ask = BTreeMap<String, Vec<(usize, String)>>;

/// So many drawn pictures are kept, the newest.
const KEPT_PICTURES: usize = 600;

/// Where the pictures of one screen in one look are kept: by the source and the
/// app that drew them, and by what was asked. The page and the Reasons tab
/// share them.
fn kept_as(p: &Project, state: &str, look: &str, screen: &Value, scale: f64) -> PathBuf {
    let ask = format!("{state}\n{look}\n{screen}\n{scale}");
    run_dir(p).join("pictures").join(hex(ask.as_bytes()))
}

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn kept(at: &Path) -> Option<Drawn> {
    let said: Value =
        serde_json::from_slice(&std::fs::read(at.with_extension("json")).ok()?).ok()?;
    Some(Drawn {
        plain: std::fs::read(at.with_extension("png")).ok()?,
        framed: std::fs::read(at.with_extension("framed.png")).ok(),
        numbers: serde_json::from_value(said["framed"].clone()).ok()?,
        folder: said["folder"].as_bool()?,
    })
}

/// A picture that is not kept is only drawn again: no failure is said. The
/// `.json` comes last, and only when the pictures are there whole.
fn keep_picture(at: &Path, d: &Drawn) {
    let whole = || -> std::io::Result<()> {
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(at.with_extension("png"), &d.plain)?;
        if let Some(f) = &d.framed {
            std::fs::write(at.with_extension("framed.png"), f)?;
        }
        let said = json!({"framed": d.numbers, "folder": d.folder});
        std::fs::write(at.with_extension("json"), said.to_string())
    };
    if whole().is_err() {
        let _ = std::fs::remove_file(at.with_extension("json"));
    }
}

fn forget_pictures(p: &Project) {
    // A screen in a look has up to three files; `shown` holds what the Reasons
    // tab showed.
    for (dir, keep) in [("pictures", 3 * KEPT_PICTURES), ("shown", KEPT_PICTURES)] {
        let mut all: Vec<_> = std::fs::read_dir(run_dir(p).join(dir))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        all.sort();
        let old = all.len().saturating_sub(keep);
        for (_, f) in all.into_iter().take(old) {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Whether words on a screen name a folder of this computer: the project's, the
/// one its app runs in, or the holder's own.
pub(crate) fn names_a_folder(p: &Project) -> impl Fn(&str) -> bool + use<> {
    let folders: Vec<String> = [
        Some(p.root().to_owned()),
        Some(run_dir(p)),
        std::env::var_os("HOME").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .map(|f| f.to_string_lossy().into_owned())
    .filter(|f| f.len() > 1)
    .collect();
    move |words: &str| folders.iter().any(|f| words.contains(f.as_str()))
}

/// Draw `ask` with the app `prog` on the source at `source`, which is named by
/// `state`; what was drawn of it before is taken from there.
fn draw(
    p: &Project,
    found: &Found,
    (side, source, prog, state): (&str, &Path, &Path, &str),
    ask: &Ask,
    scale: f64,
    step: &mut dyn FnMut(usize),
) -> Side {
    let dir = run_dir(p).join("page").join(side);
    let _ = std::fs::remove_dir_all(&dir);
    let folder_in = names_a_folder(p);
    let mut out = HashMap::new();
    for &(look, design, palette) in &LOOKS {
        // Only the Dashboard has more than one design.
        let screens: Vec<&Screen> = (found.screens.iter())
            .filter(|s| ask.contains_key(&s.id))
            .filter(|s| look == LOOKS[0].0 || s.route == "dashboard")
            .collect();
        if screens.is_empty() {
            continue;
        }
        let to = dir.join(crate::art::slug(look));
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        step(screens.len());
        let mut asked = vec![];
        let mut at = HashMap::new();
        for s in &screens {
            let frames: Vec<_> = ask[&s.id]
                .iter()
                .map(|(n, a)| json!({"n": n, "address": a}))
                .collect();
            let screen = json!({"id": s.id, "route": s.route, "needs": s.needs, "frames": frames});
            let keep = kept_as(p, state, look, &screen, scale);
            match kept(&keep) {
                Some(d) => {
                    out.insert((look, s.id.clone()), d);
                }
                None => {
                    at.insert(s.id.clone(), keep);
                    asked.push(screen);
                }
            }
        }
        if asked.is_empty() {
            continue;
        }
        let question = json!({
            "looks": [{"name": look, "design": design, "palette": palette}],
            "screens": asked,
            "pictures": to,
            "tall": true,
            "scale": scale,
        });
        let pages = drawn::one(
            p,
            source,
            prog,
            &format!("page {side} {look}"),
            &question.to_string(),
        )?;
        // A source that changed meanwhile is not the one a picture is kept
        // under. (The wallet's own source at the base stands still.)
        let still = side != "now" || drawn::state(p, prog).is_ok_and(|s| s == state);
        for page in pages.into_iter().filter(|x| x.problem.is_none()) {
            let file = to.join(format!("{design}-{}", page.id).replace('/', "_"));
            let Ok(plain) = std::fs::read(file.with_added_extension("png")) else {
                continue;
            };
            let framed = std::fs::read(file.with_added_extension("framed.png")).ok();
            let folder = page.texts.iter().any(|t| folder_in(&t.text));
            let d = Drawn {
                plain,
                framed,
                numbers: page.framed,
                folder,
            };
            if let Some(keep) = at.get(&page.id).filter(|_| still) {
                keep_picture(keep, &d);
            }
            out.insert((look, page.id), d);
        }
    }
    forget_pictures(p);
    Ok(out)
}

/// Both sides of what is asked: the wallet as it was, and the project now. A
/// screen of a copy (`origin`: copy to original) is drawn before as its
/// original.
fn drawn_sides(
    p: &Project,
    found: &Found,
    (before_ask, now_ask, wish_ask): (&Ask, &Ask, &Ask),
    origin: &HashMap<String, String>,
    scale: f64,
    say: &mut dyn FnMut(&str),
) -> (Side, Side, Side) {
    // One drawing at a time: the page and the Reasons tab use the same folders.
    let one = std::fs::create_dir_all(run_dir(p))
        .and_then(|()| std::fs::File::create(run_dir(p).join("draw.lock")))
        .and_then(|f| f.lock().map(|()| f));
    if let Err(e) = one {
        return (Err(e.to_string()), Err(e.to_string()), Err(e.to_string()));
    }
    let all = before_ask.len() + now_ask.len() + wish_ask.len();
    let mut taken = 0;
    let (mut before, mut now): (Side, Side) = (Err(String::new()), Err(String::new()));
    let mut wished: Side = Err(String::new());
    if all == 0 {
        return (before, now, wished);
    }
    let mut step = |say: &mut dyn FnMut(&str), n: usize| {
        say(&format!(
            "Taking picture {} of {}…",
            (taken + 1).min(all),
            all
        ));
        taken += n;
    };
    if !before_ask.is_empty() {
        say(GETTING);
        before = shots::wallet(p).and_then(|(prog, src)| {
            let built = std::fs::metadata(&prog).and_then(|m| m.modified());
            let state = format!("{} {built:?}", p.base().unwrap_or_default());
            draw(
                p,
                found,
                ("before", &src, &prog, &state),
                before_ask,
                scale,
                &mut |n| step(say, n),
            )
        });
    }
    if !now_ask.is_empty() {
        say(&format!(
            "Taking picture {} of {all}…",
            before_ask.len() + 1
        ));
        now = drawn::app(p).and_then(|prog| {
            let state = drawn::state(p, &prog).map_err(|e| e.0)?;
            draw(
                p,
                found,
                ("now", p.root(), &prog, &state),
                now_ask,
                scale,
                &mut |n| step(say, n),
            )
        });
    }
    // The wished parts have numbers of their own, so a picture of their own.
    if !wish_ask.is_empty() {
        say(&format!(
            "Taking picture {} of {all}…",
            before_ask.len() + now_ask.len() + 1
        ));
        wished = drawn::app(p).and_then(|prog| {
            let state = drawn::state(p, &prog).map_err(|e| e.0)?;
            draw(
                p,
                found,
                ("now", p.root(), &prog, &state),
                wish_ask,
                scale,
                &mut |n| step(say, n),
            )
        });
    }
    // A screen of a copy is drawn before as its original. That may be on the
    // page too, or have more copies: it keeps its own, and its frames.
    if let Ok(before) = &mut before {
        let copies: Vec<_> = (origin.iter())
            .filter_map(|(copy, of)| {
                let d = before.get(&(LOOKS[0].0, of.clone()))?;
                let plain = Drawn {
                    plain: d.plain.clone(),
                    framed: None,
                    numbers: vec![],
                    folder: d.folder,
                };
                Some(((LOOKS[0].0, copy.clone()), plain))
            })
            .collect();
        before.extend(copies);
    }
    (before, now, wished)
}

/// The screens of yours among `screens` that were copied, with their originals.
fn origins(t1: &Tree, found: &Found, screens: &[&Screen]) -> HashMap<String, String> {
    screens
        .iter()
        .filter(|s| s.yours)
        .filter_map(|s| {
            let (_, file) = export::yours_root(t1, s)?;
            let of = export::original_of(t1, &found.screens, &file)?;
            Some((s.id.clone(), of.id.clone()))
        })
        .collect()
}

/// A screen of yours that was made new has no picture from before.
fn has_before(s: &Screen, origin: &HashMap<String, String>, changes: &[&Change]) -> bool {
    !s.yours || origin.contains_key(&s.id) || !changes.iter().any(|c| c.kind == "screen")
}

// ------------------------------------------------- the pictures of a reason

/// The pictures of one reason, for the Reasons tab (3.3).
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// The screen they are of: its title, or nothing.
    pub screen: String,
    pub before: Option<PathBuf>,
    pub now: Option<PathBuf>,
    /// What is said with them, or in their place (T-19, T-61).
    pub lines: Vec<String>,
}

/// A name for the files the pictures are drawn from, as they are now.
pub fn source_stamp(p: &Project) -> Result<String> {
    let m = p.manifest();
    let mut dirs = vec![p.path(&m.ui.dir), p.path(&m.ui.art_dir)];
    dirs.extend(m.words.dirs.iter().map(|d| p.path(d)));
    let mut files = BTreeSet::new();
    while let Some(d) = dirs.pop() {
        if !d.is_dir() {
            continue;
        }
        for e in std::fs::read_dir(d)? {
            let f = e?.path();
            if f.is_dir() {
                dirs.push(f);
            } else {
                files.insert(f);
            }
        }
    }
    let mut h = Sha256::new();
    for f in files {
        h.update(f.to_string_lossy().as_bytes());
        h.update([0]);
        h.update(Sha256::digest(std::fs::read(&f)?));
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The pictures of the reason `id`: of the first screen that shows its part; for
/// no part, of the screen named first in what it lost; else of the first screen
/// its files reach whose two pictures differ.
pub fn reason_pictures(p: &Project, id: &str) -> Result<Pictures> {
    let records = overrides::records(p);
    let actions = reasons::actions(&records);
    let Some(action) = actions.iter().find(|a| a.is(id)) else {
        return err(format!("There is no reason {id}. Nothing was changed."));
    };
    let ids: BTreeSet<&str> = action.records.iter().map(|r| r.id.as_str()).collect();
    let paths: BTreeSet<&str> = action.records.iter().map(|r| r.path.as_str()).collect();
    let found = find(p)?;
    let t1 = Tree::load(p)?;
    let commit = p.base().unwrap_or_default();
    let read = |rel: &str| {
        file_at(p.root(), commit, rel)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    // The source with only the files of this action as they were.
    let over: BTreeMap<String, String> = (paths.iter())
        .filter_map(|rel| Some(((*rel).to_owned(), read(rel)?)))
        .collect();
    let t0 = Tree::load_with(p, &over)?;
    let originals: Vec<Screen> = (found.screens.iter())
        .filter(|s| !s.yours)
        .cloned()
        .collect();
    let address = action.address();
    let part = [(&t1, true), (&t0, false)]
        .into_iter()
        .find_map(|(t, now)| Some((t, t.find(address).ok()?, now)));
    let lost = (action.records.iter())
        .flat_map(|r| &r.lost)
        .find_map(|l| overrides::screen_of(l));
    let mine: Vec<&Change> = (found.changes.iter())
        .filter(|c| {
            if part.is_some() {
                c.reasons.iter().any(|r| ids.contains(r.as_str()))
            } else {
                paths.contains(c.path.as_str())
            }
        })
        .collect();
    let mut on: BTreeSet<&str> = BTreeSet::new();
    let mut all_of_them = false;
    if let Some((t, e, _)) = &part {
        on.extend(mine.iter().flat_map(|c| &c.screens).map(String::as_str));
        if on.is_empty() {
            let (shown, every) = screens::shown_on(t, &originals, *e);
            if every {
                on.extend(
                    originals
                        .iter()
                        .filter(|s| s.kind != "old")
                        .map(|s| s.id.as_str()),
                );
            }
            on.extend(
                originals
                    .iter()
                    .filter(|o| shown.iter().any(|s| s.id == o.id))
                    .map(|s| s.id.as_str()),
            );
        }
    } else if let Some(screen) = lost {
        on.insert(screen);
    } else {
        all_of_them = true;
        on.extend(mine.iter().flat_map(|c| &c.screens).map(String::as_str));
        on.extend(
            drawn::reached(&t0, &t1, &originals, &[])
                .iter()
                .map(|s| s.id.as_str()),
        );
    }
    let mut candidates: Vec<&Screen> = (found.screens.iter())
        .filter(|s| on.contains(s.id.as_str()))
        .collect();
    if !all_of_them {
        candidates.truncate(1);
    }
    let origin = origins(&t1, &found, &candidates);
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    let none = || Pictures {
        lines: vec![CANNOT_SHOW.to_owned()],
        ..Pictures::default()
    };
    for s in candidates {
        let here: Vec<&Change> = (mine.iter())
            .filter(|c| c.screens.contains(&s.id))
            .copied()
            .collect();
        let before = has_before(s, &origin, &here);
        // The part is framed, on each side where it is.
        let framed = |t: &Tree, at: fn(&Change) -> &Option<String>| -> Vec<(usize, String)> {
            let found: BTreeSet<&str> = if part.is_some() && t.find(address).is_ok() {
                BTreeSet::from([address])
            } else {
                here.iter().filter_map(|c| at(c).as_deref()).collect()
            };
            (1..).zip(found.into_iter().map(str::to_owned)).collect()
        };
        let (mut now_ask, mut before_ask) = (Ask::new(), Ask::new());
        if !s.empty {
            now_ask.insert(s.id.clone(), framed(&t1, |c| &c.at));
            match origin.get(&s.id) {
                Some(of) => {
                    before_ask.insert(of.clone(), vec![]);
                }
                None if before => {
                    before_ask.insert(s.id.clone(), framed(&t0, |c| &c.was));
                }
                None => {}
            }
        }
        let (was, now, _) = drawn_sides(
            p,
            &found,
            (&before_ask, &now_ask, &Ask::new()),
            &origin,
            1.0,
            &mut |_| {},
        );
        let one = Part {
            screens: vec![s.id.clone()],
            changes: vec![],
            before,
        };
        let looked = looked(&found, &one, &was, &now);
        if all_of_them && !looked.differs {
            continue;
        }
        let file = |d: Option<&Drawn>| -> Result<Option<PathBuf>> {
            let Some(d) = d else { return Ok(None) };
            let dir = run_dir(p).join("shown");
            std::fs::create_dir_all(&dir)?;
            let to = dir.join(format!("{}.png", hex(d.shown())));
            std::fs::write(&to, d.shown())?;
            Ok(Some(to))
        };
        return Ok(Pictures {
            screen: wallet.clean(&found.title(&looked.screen)),
            before: file(looked.before)?,
            now: file(looked.now)?,
            lines: looked.lines,
        });
    }
    Ok(none())
}

/// One part of the page that has pictures.
struct Part<'a> {
    /// The screens the picture may be of, in the order of the list.
    screens: Vec<String>,
    changes: Vec<&'a (usize, Change)>,
    /// Whether it has a picture from before.
    before: bool,
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= c.len() {
                out.push(char::from(SIGNS[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The pictures of a part, the lines that stand for a missing one, and which
/// numbers are framed (`None`: there was nothing to look at).
struct Pair {
    screen: String,
    html: String,
    lines: Vec<String>,
    framed: Option<BTreeSet<u64>>,
}

fn pair(wallet: &Wallet, found: &Found, part: &Part, before: &Side, now: &Side) -> Pair {
    let looked = looked(found, part, before, now);
    let title = wallet.clean(&found.title(&looked.screen));
    let mut html = String::new();
    for (caption, drawn) in [(BEFORE, looked.before), (NOW, looked.now)] {
        let Some(d) = drawn else { continue };
        let _ = write!(
            html,
            "<figure><figcaption>{caption}</figcaption><img alt=\"{}\" src=\"data:image/png;base64,{}\"></figure>",
            escaped(&format!("{caption}: {title}")),
            base64(d.shown())
        );
    }
    if !html.is_empty() {
        html = format!("<div class=\"pair\">{html}</div>");
    }
    Pair {
        screen: looked.screen,
        html,
        lines: looked.lines,
        framed: looked.framed,
    }
}

/// What a part's pictures are, for the page and for the Reasons tab.
#[derive(Default)]
struct Looked<'a> {
    screen: String,
    /// The pictures that show: no `before` where it is the same as `now`.
    before: Option<&'a Drawn>,
    now: Option<&'a Drawn>,
    lines: Vec<String>,
    framed: Option<BTreeSet<u64>>,
    /// The two pictures of the screen are not the same.
    differs: bool,
}

fn looked<'a>(found: &Found, part: &Part, before: &'a Side, now: &'a Side) -> Looked<'a> {
    fn of<'a>(side: &'a Side, look: &'static str, id: &str) -> Option<&'a Drawn> {
        side.as_ref()
            .ok()
            .and_then(|s| s.get(&(look, id.to_owned())))
    }
    let differs = |id: &str, look: &'static str| {
        matches!(
            (of(before, look, id), of(now, look, id)),
            (Some(a), Some(b)) if a.plain != b.plain
        )
    };
    // The first screen of the list, and on it the first design, where the two
    // pictures differ.
    let chosen = (part.screens.iter())
        .find_map(|id| {
            let look = LOOKS.iter().find(|l| differs(id, l.0))?;
            Some((id.clone(), look.0))
        })
        .or_else(|| {
            let id = (part.screens.iter())
                .find(|id| of(now, LOOKS[0].0, id).is_some())
                .or(part.screens.first())?;
            Some((id.clone(), LOOKS[0].0))
        });
    let Some((screen, look)) = chosen else {
        return Looked::default();
    };
    let mut lines = vec![];
    if found.screen(&screen).is_some_and(|s| s.empty) {
        return Looked {
            screen,
            lines: vec![EMPTY.into()],
            ..Looked::default()
        };
    }
    let old = part.before.then(|| of(before, look, &screen)).flatten();
    let new = of(now, look, &screen);
    if part.before && old.is_none() {
        lines.push(NO_BEFORE.to_owned());
    }
    if new.is_none() {
        lines.push(NO_NOW.to_owned());
    }
    let same = matches!((old, new), (Some(a), Some(b)) if a.plain == b.plain);
    let mut framed = None;
    let mut shown = |d: Option<&'a Drawn>| {
        if d.is_some_and(|d| d.folder) {
            lines.push(FOLDER.to_owned());
        }
        d.filter(|d| !d.folder)
    };
    let (was, is) = (shown(old.filter(|_| !same)), shown(new));
    for d in [old, new].into_iter().flatten() {
        framed
            .get_or_insert_with(BTreeSet::new)
            .extend(d.numbers.iter().copied());
    }
    if same {
        lines.push(SAME.to_owned());
    }
    // The other designs of the Dashboard.
    if differs(&screen, look)
        && found
            .screen(&screen)
            .is_some_and(|s| s.route == "dashboard")
    {
        let mut line = format!("Dashboard design in the picture: {look}.");
        let others: Vec<&str> = (LOOKS.iter())
            .map(|l| l.0)
            .filter(|&l| l != look && differs(&screen, l))
            .collect();
        if !others.is_empty() {
            let _ = write!(line, " Also changed in: {}.", others.join(", "));
        }
        lines.push(line);
    }
    let differs = differs(&screen, look);
    Looked {
        screen,
        before: was,
        now: is,
        lines,
        framed,
        differs,
    }
}

/// The changes of a part in words, with their numbers.
fn words(
    wallet: &Wallet,
    changes: &[&(usize, Change)],
    pair: Option<&Pair>,
    by_id: &HashMap<&str, &reasons::Listed>,
) -> String {
    let mut out = String::from("<ol>");
    for (n, c) in changes.iter().map(|x| (x.0, &x.1)) {
        let _ = write!(out, "<li value=\"{n}\">{}", wallet.html(&c.text));
        let unframed = (c.at.is_some() || c.was.is_some())
            && pair
                .and_then(|p| p.framed.as_ref())
                .is_some_and(|f| !f.contains(&(n as u64)));
        if unframed {
            out.push_str(" (not in the picture)");
        }
        for r in c.reasons.iter().filter_map(|id| by_id.get(id.as_str())) {
            let who = r.log.iter().rev().find(|e| e.writes());
            let reason = if wallet.secret(&r.reason) {
                secrets::LEFT_OUT.to_owned()
            } else {
                r.reason.clone()
            };
            let _ = write!(
                out,
                "<p class=\"why\">{}</p>",
                wallet.html(&format!(
                    "“{reason}” — {}, {}",
                    who.map(reasons::Entry::who).unwrap_or_default(),
                    r.state
                ))
            );
        }
        let _ = write!(
            out,
            "<details><summary>Details</summary><p>{}</p></details></li>",
            wallet.html(&c.detail)
        );
    }
    out + "</ol>"
}

fn paragraphs(out: &mut String, lines: &[String]) {
    for l in lines {
        let _ = write!(out, "<p>{}</p>", escaped(l));
    }
}

/// An entry of a reason's log, or an edit's label: a secret in an older one is
/// left out of this copy.
fn entry(wallet: &Wallet, e: &reasons::Entry) -> String {
    if wallet.secret(&e.reason) {
        let mut e = e.clone();
        e.reason = secrets::LEFT_OUT.into();
        return e.line();
    }
    e.line()
}

/// A core work order as the page names it: its number and its label (6.2 8).
fn order(wallet: &Wallet, file: &str) -> String {
    const HEAD: &str = "# Core work order ";
    let after = |start: &str| file.lines().find_map(|l| l.strip_prefix(start));
    let number = after(HEAD)
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or(secrets::LEFT_OUT);
    let label = after("Asked in Studio: ").unwrap_or("");
    // The order's own file holds in full what its label cuts short.
    let full: Vec<&str> = file.lines().filter(|l| !l.starts_with(HEAD)).collect();
    let secret = wallet.secret(&full.join("\n")) || secrets::cut_secret(label);
    let label = if secret { secrets::LEFT_OUT } else { label };
    format!("{number} {label}")
}

/// Reasons written by an agent, then those people gave (6.2 7).
fn reasons_part(wallet: &Wallet, rows: &[reasons::Listed]) -> String {
    let mut out = String::new();
    for (heading, people) in [("Written by an agent", false), ("Given by people", true)] {
        let some: Vec<&reasons::Listed> = (rows.iter())
            .filter(|r| (r.state == "by a person") == people)
            .collect();
        if some.is_empty() {
            continue;
        }
        let _ = write!(out, "<h3>{heading}</h3>");
        for r in some {
            let edit = if wallet.secret(&r.edit) || secrets::cut_secret(&r.edit) {
                secrets::LEFT_OUT
            } else {
                &r.edit
            };
            let _ = write!(
                out,
                "<section><p>{}</p><p>{}</p><ul>",
                wallet.html(&format!("{} {}", r.id, r.state)),
                wallet.html(&format!("{edit}: {}", r.reason))
            );
            for e in &r.log {
                let _ = write!(out, "<li>{}</li>", wallet.html(&entry(wallet, e)));
            }
            out.push_str("</ul></section>");
        }
    }
    out
}

const STYLE: &str = "body{margin:0;font-family:sans-serif;line-height:1.45;color:#111;background:#fff}\
main{max-width:1240px;margin:0 auto;padding:12px;overflow-wrap:anywhere}\
.pair{display:flex;flex-wrap:wrap;gap:12px}figure{margin:0;flex:1 1 280px;min-width:0}\
img{max-width:100%;height:auto;border:1px solid #999}.why{margin:4px 0;color:#444}\
section{margin-bottom:24px}@media print{section,figure{break-inside:avoid}details{display:block}}";

/// The version the design was tried in, as T-55 says it.
fn tried(p: &Project) -> Result<(String, Option<String>)> {
    Ok(match export::tested(p)? {
        Some(t) if t.current => (
            format!("Tried in the build “{}”.", t.version),
            Some(t.version),
        ),
        Some(t) => (
            format!("Changed since the build “{}”.", t.version),
            Some(t.version),
        ),
        None => ("Not tried in a build yet.".into(), None),
    })
}

/// The page as the project is now, and the screens with a picture missing.
pub(crate) fn make(
    p: &Project,
    say: &mut dyn FnMut(&str),
    handing: bool,
) -> Result<(String, Vec<(String, String)>)> {
    overrides::readable(p)?;
    let found = find(p)?;
    let rows = reasons::list(p, "everyone")?.rows;
    let wishes = wishes::list(p)?;
    if !handing && found.changes.is_empty() && rows.is_empty() && wishes.is_empty() {
        return err(NOTHING);
    }
    let wallet = Wallet {
        p,
        asked: RefCell::default(),
    };
    let (tried, version) = tried(p)?;
    refuse_secrets(p, &wallet, &found, &rows, &wishes, version.as_deref())?;

    // The parts with pictures, the changes numbered as they come.
    let mut parts: Vec<Part> = vec![];
    let mut numbered: Vec<(usize, Change)> = vec![];
    let mut sets: Vec<Vec<String>> = vec![];
    for c in &found.changes {
        if c.screens.len() > 1 && !sets.contains(&c.screens) {
            sets.push(c.screens.clone());
        }
    }
    let number = |numbered: &mut Vec<(usize, Change)>, keep: &dyn Fn(&Change) -> bool| {
        for c in found.changes.iter().filter(|c| keep(c)) {
            numbered.push((numbered.len() + 1, c.clone()));
        }
    };
    for set in &sets {
        number(&mut numbered, &|c| c.screens == *set);
    }
    let shared = numbered.len();
    let single = |id: &str, c: &Change| c.screens.len() == 1 && c.screens[0] == id;
    let own: Vec<&Screen> = (found.screens.iter())
        .filter(|s| found.changes.iter().any(|c| single(&s.id, c)))
        .collect();
    for s in own
        .iter()
        .filter(|s| !s.yours)
        .chain(own.iter().filter(|s| s.yours))
    {
        number(&mut numbered, &|c| single(&s.id, c));
    }
    number(&mut numbered, &|c| c.screens.is_empty());
    for set in &sets {
        parts.push(Part {
            screens: set.clone(),
            changes: numbered.iter().filter(|x| x.1.screens == *set).collect(),
            before: true,
        });
    }
    // A copy has the wallet's screen as before; a new screen only now.
    let t1 = Tree::load(p)?;
    let origin = origins(&t1, &found, &own);
    for s in own
        .iter()
        .filter(|s| !s.yours)
        .chain(own.iter().filter(|s| s.yours))
    {
        let changes: Vec<&(usize, Change)> =
            numbered.iter().filter(|x| single(&s.id, &x.1)).collect();
        let said: Vec<&Change> = changes.iter().map(|x| &x.1).collect();
        let before = has_before(s, &origin, &said);
        parts.push(Part {
            screens: vec![s.id.clone()],
            changes,
            before,
        });
    }

    // What has to be drawn, and where the frames go.
    let (mut now_ask, mut before_ask) = (Ask::new(), Ask::new());
    for part in &parts {
        for id in &part.screens {
            if found.screen(id).is_some_and(|s| s.empty) {
                continue;
            }
            let on = numbered.iter().filter(|x| x.1.screens.contains(id));
            let now = now_ask.entry(id.clone()).or_default();
            now.extend(on.clone().filter_map(|x| x.1.at.clone().map(|a| (x.0, a))));
            if !part.before {
                continue;
            }
            match origin.get(id) {
                Some(of) => {
                    before_ask.entry(of.clone()).or_default();
                }
                None => {
                    let before = before_ask.entry(id.clone()).or_default();
                    before.extend(on.filter_map(|x| x.1.was.clone().map(|a| (x.0, a))));
                }
            }
        }
    }
    // The open wishes by screen, numbered as they come.
    let open = |w: &&wishes::Row| w.wish.state == wishes::State::Open;
    let mut ids: Vec<&str> = found.screens.iter().map(|s| s.id.as_str()).collect();
    for w in wishes.iter().filter(open) {
        if !ids.contains(&w.wish.screen.as_str()) {
            ids.push(&w.wish.screen);
        }
    }
    let mut asked_for = 0;
    let wished: Vec<(&str, Vec<(usize, &wishes::Row)>)> = (ids.into_iter())
        .filter_map(|id| {
            let on: Vec<_> = (wishes.iter().filter(open))
                .filter(|w| w.wish.screen == id)
                .map(|w| {
                    asked_for += 1;
                    (asked_for, w)
                })
                .collect();
            (!on.is_empty()).then_some((id, on))
        })
        .collect();
    let mut wish_ask = Ask::new();
    for (id, on) in &wished {
        let frames: Vec<_> = (on.iter())
            .filter(|x| !x.1.gone)
            .map(|x| (x.0, x.1.wish.address.clone()))
            .collect();
        if !frames.is_empty() && found.screen(id).is_some_and(|s| !s.empty) {
            wish_ask.insert((*id).to_owned(), frames);
        }
    }
    let scale = if parts.len() > 20 { 0.5 } else { 1.0 };
    let asks = (&before_ask, &now_ask, &wish_ask);
    let (before, now, wish_side) = drawn_sides(p, &found, asks, &origin, scale, say);

    // By every record of an action.
    let records = overrides::records(p);
    let mut by_id: HashMap<&str, &reasons::Listed> = HashMap::new();
    for r in &rows {
        by_id.insert(&r.id, r);
        let act = records
            .iter()
            .find(|x| x.id == r.id)
            .map(|x| x.act.as_str());
        for x in records
            .iter()
            .filter(|x| !x.act.is_empty() && Some(x.act.as_str()) == act)
        {
            by_id.insert(&x.id, r);
        }
    }
    let mut body = String::new();
    let mut missing: Vec<(String, String)> = vec![];
    let miss = |missing: &mut Vec<(String, String)>, pair: &Pair| {
        let screen = wallet.clean(&found.title(&pair.screen));
        for l in pair.lines.iter().filter(|l| l.starts_with("No picture")) {
            let why = l.split_once(": ").map_or(l.as_str(), |x| x.1);
            missing.push((screen.clone(), why.to_owned()));
        }
    };
    if !sets.is_empty() {
        let _ = write!(body, "<h2>{MANY}</h2>");
        for part in &parts[..sets.len()] {
            let pair = pair(&wallet, &found, part, &before, &now);
            miss(&mut missing, &pair);
            body.push_str("<section>");
            let others = part.screens.len() - 1;
            let _ = write!(
                body,
                "<p>Shows on {} screens. The picture is of {}.</p>{}",
                part.screens.len(),
                wallet.html(&found.title(&pair.screen)),
                pair.html
            );
            paragraphs(&mut body, &pair.lines);
            body.push_str(&words(&wallet, &part.changes, Some(&pair), &by_id));
            let _ = write!(
                body,
                "<details><summary>The other {others} screens</summary><ul>"
            );
            for id in part.screens.iter().filter(|id| **id != pair.screen) {
                let _ = write!(body, "<li>{}</li>", wallet.html(&found.title(id)));
            }
            body.push_str("</ul></details></section>");
        }
    }
    let mut yours_said = false;
    for part in &parts[sets.len()..] {
        let id = &part.screens[0];
        let Some(s) = found.screen(id) else { continue };
        let pair = pair(&wallet, &found, part, &before, &now);
        miss(&mut missing, &pair);
        let name = wallet.html(&s.title);
        if s.yours {
            if !yours_said {
                let _ = write!(body, "<h2>{YOURS}</h2>");
                yours_said = true;
            }
            let _ = write!(body, "<section><h3>{name}</h3>");
        } else {
            let _ = write!(body, "<section><h2>{name}</h2>");
        }
        if s.funds == Some(true) && !s.yours {
            let _ = write!(body, "<p>{}</p>", escaped(export::FUNDS));
        }
        body.push_str(&pair.html);
        paragraphs(&mut body, &pair.lines);
        // What is said above, by its number.
        let above: Vec<String> = (numbered[..shared].iter())
            .filter(|x| x.1.screens.contains(id))
            .map(|x| x.0.to_string())
            .collect();
        if !above.is_empty() {
            let _ = write!(body, "<p>{MANY}: {}.</p>", above.join(", "));
        }
        body.push_str(&words(&wallet, &part.changes, Some(&pair), &by_id));
        body.push_str("</section>");
    }
    let nowhere: Vec<&(usize, Change)> = (numbered.iter())
        .filter(|x| x.1.screens.is_empty())
        .collect();
    if !nowhere.is_empty() {
        let _ = write!(body, "<h2>{NO_PICTURE}</h2>");
        body.push_str(&words(&wallet, &nowhere, None, &by_id));
    }
    // A part's name is written by nobody, but read from a file of the project.
    let shown = |w: &wishes::Row| {
        let mut w = w.clone();
        if wallet.secret(&w.wish.part) || secrets::cut_secret(&w.wish.part) {
            w.wish.part = secrets::LEFT_OUT.into();
        }
        if let Some(named) = w.wish.named.as_mut()
            && (wallet.secret(named) || secrets::cut_secret(named))
        {
            *named = secrets::LEFT_OUT.into();
        }
        w
    };
    let beside = |body: &mut String, w: &wishes::Row| {
        if w.funds {
            let _ = write!(body, "<p>{}</p>", escaped(export::FUNDS));
        }
        if let Some(gone) = w.gone_line() {
            let _ = write!(body, "<p>{}</p>", wallet.html(&gone));
        }
    };
    if !wishes.is_empty() {
        body.push_str("<h2>Wishes</h2>");
    }
    for (id, on) in &wished {
        body.push_str("<section>");
        if let Some(title) = on.first().map(|x| &x.1.title).filter(|t| !t.is_empty()) {
            let _ = write!(body, "<h3>{}</h3>", wallet.html(title));
        }
        let drawn = wish_ask.contains_key(*id);
        let empty = found.screen(id).is_some_and(|s| s.empty);
        let mut framed = None;
        if drawn || empty {
            let one = Part {
                screens: vec![(*id).to_owned()],
                changes: vec![],
                before: false,
            };
            let pair = pair(&wallet, &found, &one, &before, &wish_side);
            miss(&mut missing, &pair);
            body.push_str(&pair.html);
            paragraphs(&mut body, &pair.lines);
            framed = pair.framed;
        }
        for (n, w) in on {
            let w = shown(w);
            let unframed = !w.gone && framed.as_ref().is_some_and(|f| !f.contains(&(*n as u64)));
            let note = if unframed {
                " (not in the picture)"
            } else {
                ""
            };
            let _ = write!(body, "<p>{n}. {}{note}</p>", wallet.html(&w.about()));
            beside(&mut body, &w);
        }
        body.push_str("</section>");
    }
    let closed: Vec<&wishes::Row> = wishes.iter().filter(|w| !open(w)).collect();
    if !closed.is_empty() {
        body.push_str("<details><summary>Done and taken back</summary>");
        for w in closed {
            let w = shown(w);
            let said = format!("{}: {}", w.wish.state.word(), w.about());
            let _ = write!(body, "<p>{}</p>", wallet.html(&said));
            beside(&mut body, &w);
        }
        body.push_str("</details>");
    }
    if !rows.is_empty() {
        let _ = write!(body, "<h2>Reasons</h2>{}", reasons_part(&wallet, &rows));
    }
    let orders = overrides::order_rows(p);
    crate::journal::no_links(p, orders.iter().map(|o| o.path.as_str()))?;
    if !orders.is_empty() {
        body.push_str("<h2>Requests to the wallet team</h2><ul>");
        for o in orders {
            let file = crate::handover::read_own(p, &o.path)?;
            let _ = write!(body, "<li>{}</li>", wallet.html(&order(&wallet, &file)));
        }
        body.push_str("</ul>");
    }

    let project = p.root().file_name().unwrap_or_default().to_string_lossy();
    let title = format!("What I changed in “{}”", wallet.html(&project));
    let commit: String = p.base().unwrap_or_default().chars().take(12).collect();
    let screens: BTreeSet<&String> = found.changes.iter().flat_map(|c| &c.screens).collect();
    let to_confirm = rows.iter().filter(|r| r.state == "to confirm").count();
    let still = wishes.iter().filter(open).count();
    let still = format!("{still} open wish{}", if still == 1 { "" } else { "es" });
    let html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<title>{title}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<main>\n<h1>{title}</h1>\n\
<p>Made on {}. Compared with the wallet this project started from ({commit}). {}</p>\n\
<p>{} on {}, {still}, {} to confirm.</p>\n\
{body}\n<footer><p>{LAST}</p></footer>\n</main>\n</body>\n</html>\n",
        export::today(),
        wallet.html(&tried),
        counted(found.changes.len(), "change"),
        counted(screens.len(), "screen"),
        counted(to_confirm, "reason"),
    );
    Ok((html, missing))
}

/// One export at a time: held for as long as the file is.
pub(crate) fn one_at_a_time(p: &Project) -> Result<std::fs::File> {
    let dir = run_dir(p);
    std::fs::create_dir_all(&dir)?;
    let one = std::fs::File::create(dir.join("page.lock"))?;
    if one.try_lock().is_err() {
        return err("An export is being written.");
    }
    Ok(one)
}

/// Write the page. `say` is told what is being done (T-53).
pub fn write(p: &Project, say: &mut dyn FnMut(&str)) -> Result<Written> {
    p.base()
        .ok_or_else(|| StudioError("this project names no source it started from".into()))?;
    crate::journal::no_links(
        p,
        ["studio-exports/what-i-changed/.what-i-changed.html.new"],
    )?;
    let _one = one_at_a_time(p)?;
    // Made once more if the project changes while it is made.
    for _ in 0..2 {
        let was = crate::hand::tree_now(p)?;
        let (html, missing) = make(p, say, false)?;
        if crate::hand::tree_now(p)? != was {
            continue;
        }
        let to = export::exports_dir(p).join("what-i-changed");
        std::fs::create_dir_all(&to)?;
        let path = to.join("what-i-changed.html");
        let beside = to.join(".what-i-changed.html.new");
        std::fs::write(&beside, html)?;
        std::fs::rename(&beside, &path)?;
        return Ok(Written { path, missing });
    }
    err(MOVED_ON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full disk, or anything else that keeps one file of a picture from
    /// being written: the picture is drawn again, not taken for whole.
    #[test]
    fn a_picture_kept_in_part_is_not_kept() {
        let dir = std::env::temp_dir().join(format!("studio-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let at = dir.join("one");
        let d = Drawn {
            plain: vec![1],
            framed: Some(vec![2]),
            numbers: vec![1],
            folder: false,
        };
        keep_picture(&at, &d);
        assert!(kept(&at).is_some_and(|k| k.framed == d.framed));
        let _ = std::fs::remove_dir_all(&dir);
        // The framed picture cannot be written: a folder stands there.
        std::fs::create_dir_all(at.with_extension("framed.png")).unwrap();
        keep_picture(&at, &d);
        let was = kept(&at);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(was.is_none(), "kept with no frame");
    }
}
