//! What a design needs from an implementer (phase 3).
//!
//! The to-do export lists every part of Your screens that has no code behind
//! it (buttons, pills and fields Studio added or copied, and the buttons of
//! the original screens wired to Your screens), each with what the designer
//! wants it to do and a picture. A work order turns a redesigned copy of an
//! original screen into "make the original look like this, keep its code":
//! every visible difference between the copy as it was made and the copy now,
//! with pictures before and after. Each export names the build it was tried
//! in, or says first that it was not tried in one.
//!
//! Exports are written under the project, in `studio-exports/`, never into
//! the source or Studio's records: a version does not hold them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::project::{Project, Result, StudioError, err};
use crate::screens::{self, Need, Screen};
use crate::slint_tree::Tree;
use crate::{build, live, ops, rust_text::RustIndex, texts, versions, yours};

/// The first line of an export of a design that was not tried in a build.
pub const NOT_TRIED: &str = "**Not tried in a build yet.**";
/// What an item or a work order on a funds screen says.
pub const FUNDS: &str = "funds screen: review by the wallet team, Studio changes look only";
/// The line in a copy's file that says where its first form is kept.
pub const COPY_KEPT: &str = "// Studio copy as made: ";
/// Where the first form of each copy is kept, in the project.
pub const COPIES_DIR: &str = ".studio/copies";

/// One picture to take: a screen as the app shows it, with a part framed.
#[derive(Clone, Debug)]
pub struct Shot {
    pub id: String,
    pub route: String,
    pub needs: Vec<Need>,
    /// The part to frame; none for the whole screen.
    pub address: Option<String>,
    pub out: PathBuf,
    /// The wallet's own screen, as the project's base commit has it.
    pub base: bool,
}

/// Takes pictures: for each shot, `Ok` with a remark to print beside it, or
/// why there is none.
pub type Shoot<'a> = dyn FnMut(&[Shot]) -> Vec<std::result::Result<Option<String>, String>> + 'a;

/// A written export.
#[derive(Debug)]
pub struct Exported {
    pub dir: PathBuf,
    pub markdown: PathBuf,
    /// Its first line.
    pub first: String,
    pub items: usize,
    /// Pictures that could not be taken, with why.
    pub missing: Vec<String>,
}

/// The last build of this project.
#[derive(Clone, Debug)]
pub struct Tested {
    pub version: String,
    pub commit: String,
    pub program: PathBuf,
    pub sha256: Option<String>,
    /// The project is as it was built.
    pub current: bool,
}

/// One part with no code behind it.
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    /// The screen's title.
    pub screen: String,
    pub screen_id: String,
    /// "one of your screens", "your copy of “Send”" or "an original screen".
    pub screen_is: String,
    /// `Button`, `Pill`, `Tick box` or `Field`.
    pub kind: String,
    pub words: String,
    /// `Button “Continue”`.
    pub element: String,
    pub place: String,
    pub address: String,
    /// What the designer wants it to do.
    pub wants: String,
    pub flag: Option<String>,
    pub note: Option<String>,
    pub funds: bool,
}

/// One visible difference of a copy.
#[derive(Clone, Debug, Serialize)]
pub struct Change {
    /// `words`, `hidden`, `style`, `art`, `moved`, `added`, `deleted`, or
    /// `edit` when the copy's first form is not known.
    pub kind: &'static str,
    pub text: String,
    /// What the page says it with (the spec 6.2).
    #[serde(skip)]
    pub(crate) told: Told,
    /// The part in the tree as it is now, and in the one it was compared with.
    #[serde(skip)]
    pub(crate) at: Option<usize>,
    #[serde(skip)]
    pub(crate) was: Option<usize>,
}

/// A change in the pieces the page puts into its own words.
#[derive(Clone, Debug, Default)]
pub(crate) enum Told {
    /// As `text` says it.
    #[default]
    AsSaid,
    Words {
        was: String,
        now: String,
    },
    Look {
        part: String,
        label: String,
        was: Option<String>,
        now: Option<String>,
    },
    Picture {
        name: String,
        put: bool,
    },
    Moved {
        part: String,
    },
}

impl Change {
    pub(crate) fn new(kind: &'static str, text: String) -> Change {
        Change {
            kind,
            text,
            told: Told::AsSaid,
            at: None,
            was: None,
        }
    }

    fn of(mut self, at: Option<usize>, was: Option<usize>, told: Told) -> Change {
        (self.at, self.was, self.told) = (at, was, told);
        self
    }
}

/// What a redesigned copy changed.
#[derive(Clone, Debug)]
pub struct Differences {
    /// The copy's first form is kept, so the changes are measured. Copies made
    /// before phase 3 have none: their changes are Studio's list of edits.
    pub known: bool,
    /// The original screen's id.
    pub original: String,
    pub changes: Vec<Change>,
    /// Added parts that need code, and pictures that stand for a live part.
    pub todo: Vec<Item>,
    /// Parts may be gone of which Studio does not know whether they were live:
    /// the copy was made before it kept that.
    pub gone_unknown: bool,
}

// ----------------------------------------------------------------- the build

/// The newest build of a saved version of this project: a build folder of
/// the version's name whose report names the version's commit (build folders
/// are named by version only, so a version of another project is not this one).
pub fn tested(p: &Project) -> Result<Option<Tested>> {
    tested_with(p, true)
}

fn tested_with(p: &Project, hash: bool) -> Result<Option<Tested>> {
    let mut best: Option<(std::time::SystemTime, Tested)> = None;
    for v in versions::list(p)? {
        let dir = build::builds_dir().join(&v.name);
        let program = dir.join(&p.manifest().commands.binary);
        let Ok(meta) = program.metadata() else {
            continue;
        };
        let report = std::fs::read_to_string(dir.join("report.md")).unwrap_or_default();
        let commit = report
            .lines()
            .find_map(|l| l.strip_prefix("Source: commit "))
            .map(str::trim);
        if commit != Some(v.commit.as_str()) {
            continue;
        }
        let when = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_some_and(|(w, _)| *w >= when) {
            continue;
        }
        best = Some((
            when,
            Tested {
                version: v.name.clone(),
                commit: v.commit.clone(),
                sha256: if hash { sha256(&program) } else { None },
                program,
                // Studio's own records are not the design (the spec 9.2).
                current: versions::same_source(p, &v.commit)?,
            },
        ));
    }
    Ok(best.map(|b| b.1))
}

fn sha256(f: &Path) -> Option<String> {
    let o = std::process::Command::new("sha256sum")
        .arg(f)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    let h = s.split_whitespace().next()?;
    (o.status.success() && h.len() == 64).then(|| h.to_owned())
}

fn build_words(t: &Tested) -> String {
    format!(
        "version “{}”, commit {}, program {} (sha256 {})",
        t.version,
        t.commit,
        t.program.file_name().unwrap_or_default().to_string_lossy(),
        t.sha256.as_deref().unwrap_or("not known")
    )
}

/// Whether the design was tried in a build, and the lines that say so: the
/// first line of an export when it was not, or the build it was tried in.
pub fn build_line(p: &Project) -> (bool, String) {
    match tested(p) {
        Ok(Some(t)) if t.current => (true, format!("Tried in the build of {}.", build_words(&t))),
        Ok(Some(t)) => (
            false,
            format!(
                "{NOT_TRIED} The project has changed since its last build, version “{}”.\nLast build: {}.",
                t.version,
                build_words(&t)
            ),
        ),
        Ok(None) => (false, format!("{NOT_TRIED} This project was never built.")),
        Err(e) => (
            false,
            format!("{NOT_TRIED} Studio could not read the project's versions: {e}"),
        ),
    }
}

/// The build line as Review shows it: as `build_line`, without the hash (it
/// is worked out when an export is written).
pub fn review_line(p: &Project) -> (bool, String) {
    match tested_with(p, false) {
        Ok(Some(t)) if t.current => (
            true,
            format!(
                "Tried in the build of version “{}” (commit {}). Exports name that build.",
                t.version,
                &t.commit[..t.commit.len().min(12)]
            ),
        ),
        Ok(Some(t)) => (
            false,
            format!(
                "Not tried in a build yet: the design has changed since the build of version “{}”. Save a version, build it and try it; until then each export says so first.",
                t.version
            ),
        ),
        _ => (
            false,
            "Not tried in a build yet. Save a version, build it and try it (Versions); until then each export says so first.".into(),
        ),
    }
}

// --------------------------------------------------------------------- items

const INPUTS: [&str; 5] = ["TextInput", "LineEdit", "TextEdit", "SpinBox", "ComboBox"];

/// Whether an element is a field: a place to type in.
fn field(t: &Tree, e: usize) -> bool {
    fn typed(t: &Tree, c: usize, depth: usize) -> bool {
        depth < 8
            && (0..t.elems.len())
                .filter(|&x| t.elems[x].comp == c)
                .any(|x| {
                    let el = &t.elems[x];
                    (INPUTS.contains(&el.type_name.as_str())
                        && !el.binds.iter().any(|b| {
                            b.name == "read-only" && t.text(&el.file, &b.value).trim() == "true"
                        }))
                        || t.comp_of(x)
                            .is_some_and(|k| k != c && typed(t, k, depth + 1))
                })
    }
    INPUTS.contains(&t.elems[e].type_name.as_str()) || t.comp_of(e).is_some_and(|c| typed(t, c, 0))
}

fn kind_of(t: &Tree, e: usize) -> &'static str {
    let ty = &t.elems[e].type_name;
    if field(t, e) {
        "Field"
    } else if ty.contains("Pill") {
        "Pill"
    } else if ty.contains("Tick") || ty.contains("Check") || ty.contains("Switch") {
        "Tick box"
    } else {
        "Button"
    }
}

/// The words in `“…” (kind)`.
fn words_in(named: &str) -> String {
    named
        .strip_prefix('“')
        .and_then(|r| r.rsplit_once('”'))
        .map(|(w, _)| w.to_owned())
        .unwrap_or_default()
}

/// Where a part is among the parts around it, and in the source.
fn place(t: &Tree, e: usize) -> String {
    let el = &t.elems[e];
    let src = format!("{} line {}", el.file, t.line(e));
    let Some(parent) = el.parent else {
        return src;
    };
    let kids = ops::in_order(t, parent);
    let i = kids.iter().position(|&k| k == e).unwrap_or(0);
    let pt = &t.elems[parent].type_name;
    let how = if pt.contains("Horizontal") || pt.contains("PillRow") {
        "row"
    } else if pt.contains("Grid") {
        "grid"
    } else {
        "column"
    };
    let after = i
        .checked_sub(1)
        .map(|j| format!(", after {}", ops::title(t, kids[j])))
        .unwrap_or_default();
    format!("{} of {} in a {how}{after}; {src}", i + 1, kids.len())
}

/// The screen a part shows on: its id, title and screen.
fn screen_at<'a>(t: &Tree, all: &'a [Screen], e: usize) -> Option<&'a Screen> {
    let (on, _) = screens::showing(t, all, e);
    let first = on.first()?;
    all.iter().find(|s| &s.title == first)
}

/// The screen of yours whose file is `file`.
fn yours_by_file<'a>(t: &Tree, all: &'a [Screen], file: &str) -> Option<&'a Screen> {
    all.iter().filter(|s| s.yours).find(|s| {
        t.find(&s.address)
            .ok()
            .and_then(|e| {
                t.comp_of(e)
                    .map(|c| t.comps[c].file.clone())
                    .or(Some(t.elems[e].file.clone()))
            })
            .is_some_and(|f| f == file)
    })
}

/// The root element of a screen of yours, and its file.
pub(crate) fn yours_root(t: &Tree, s: &Screen) -> Option<(usize, String)> {
    let e = t.find(&s.address).ok()?;
    let c = t.comp_of(e).unwrap_or(t.elems[e].comp);
    Some((t.comps[c].root, t.comps[c].file.clone()))
}

/// The original a screen of yours was copied from, as a screen.
pub(crate) fn original_of<'a>(t: &Tree, all: &'a [Screen], file: &str) -> Option<&'a Screen> {
    let c = yours::copy_in(&t.files.get(file)?.text)?;
    all.iter().find(|s| s.id == c.original && !s.yours)
}

struct Ctx<'a> {
    all: &'a [Screen],
    flags: Vec<crate::flags::Flag>,
    notes: Vec<crate::flags::Note>,
}

fn item(t: &Tree, cx: &Ctx<'_>, s: &Screen, e: usize) -> Item {
    let named = ops::title(t, e);
    let kind = kind_of(t, e);
    let words = words_in(&named);
    let address = t.address(e);
    let file = t.elems[e].file.clone();
    let orig = if s.yours {
        original_of(t, cx.all, &file)
    } else {
        None
    };
    let screen_is = match (s.yours, orig) {
        (false, _) => "an original screen".to_owned(),
        (true, Some(o)) => format!("your copy of “{}”", o.title),
        (true, None) => "one of your screens".to_owned(),
    };
    // Unknown only in a project from before the split: marked, to be safe.
    let funds = s.funds.unwrap_or(true);
    let press = ops::click_handler(t, e).map(|h| ops::press(t, e, h));
    let opens: Vec<String> = press
        .iter()
        .flat_map(|p| p.opens.iter())
        .map(|r| {
            cx.all
                .iter()
                .find(|x| &x.route == r && (x.kind == "main" || x.kind == "old"))
                .map_or_else(|| r.clone(), |x| x.title.clone())
        })
        .collect();
    let wants = if !opens.is_empty() {
        let list: Vec<String> = opens.iter().map(|o| format!("“{o}”")).collect();
        format!("Opens {} (wired in Studio)", list.join(" and "))
    } else if press.as_ref().is_some_and(|p| p.back) {
        "Goes back to the screen the holder came from (wired in Studio)".to_owned()
    } else if kind == "Field" {
        "needs code: where the words typed in it go and how they are checked (it holds nothing now)"
            .to_owned()
    } else {
        "needs code: what pressing it does (it does nothing now)".to_owned()
    };
    let flag = cx.flags.iter().find(|f| f.address == address).map(|f| {
        // What the flag says, without the words the part had when it was
        // flagged (they may have changed since).
        let on = format!(" on “{}”: ", s.title);
        f.text
            .split_once(&on)
            .map_or_else(|| f.text.clone(), |(_, w)| w.to_owned())
    });
    let note = cx
        .notes
        .iter()
        .find(|n| n.address == address)
        .map(|n| n.text.clone());
    Item {
        screen: s.title.clone(),
        screen_id: s.id.clone(),
        screen_is,
        kind: kind.to_owned(),
        element: if words.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} “{words}”")
        },
        words,
        place: place(t, e),
        address,
        wants,
        flag,
        note,
        funds,
    }
}

/// The parts under `e` (written in its file, not inside the pieces) that need
/// code: buttons, pills, tick boxes and fields. A hidden part is left out:
/// the designer took it away.
fn needing(t: &Tree, e: usize, out: &mut Vec<usize>) {
    if ops::is_hidden(t, e) {
        return;
    }
    if ops::clickable(t, e) || field(t, e) {
        out.push(e);
        return;
    }
    for &k in &t.elems[e].children {
        needing(t, k, out);
    }
}

/// Whether a part, or a part around it in its file, is hidden.
fn hidden_within(t: &Tree, e: usize) -> bool {
    let mut at = Some(e);
    while let Some(x) = at {
        if ops::is_hidden(t, x) {
            return true;
        }
        at = t.elems[x].parent;
    }
    false
}

/// A flag as Review shows it: a flag Studio put on a part it added or copied
/// names the part with its words now.
pub fn flag_now(t: &Tree, f: &crate::flags::Flag) -> String {
    if ![yours::NO_CODE, yours::COPIED, yours::UNWIRED].contains(&f.kind.as_str()) {
        return f.text.clone();
    }
    let (Ok(e), Some(at)) = (t.find(&f.address), f.text.find(" on “")) else {
        return f.text.clone();
    };
    let head = &f.text[..at];
    let kind = head.split_once(' ').map_or(head, |(k, _)| k);
    let words = words_in(&ops::title(t, e));
    let now = if words.is_empty() {
        // What it was called when it was flagged says more than nothing.
        head.to_owned()
    } else {
        format!("{kind} “{words}”")
    };
    format!("{now}{}", &f.text[at..])
}

/// Every part with no code behind it: on Your screens, in the order they were
/// made, then the buttons of the original screens wired to Your screens.
pub fn items(p: &Project) -> Result<Vec<Item>> {
    let t = Tree::load(p)?;
    items_in(p, &t)
}

fn items_in(p: &Project, t: &Tree) -> Result<Vec<Item>> {
    let all = screens::list(p, t)?;
    let cx = Ctx {
        all: &all,
        flags: ops::flags(p),
        notes: ops::notes(p),
    };
    let mut out = vec![];
    let mut seen = HashSet::new();
    for s in all.iter().filter(|s| s.yours) {
        let Some((root, _)) = yours_root(t, s) else {
            continue;
        };
        let mut v = vec![];
        needing(t, root, &mut v);
        for e in v {
            if seen.insert(e) {
                out.push(item(t, &cx, s, e));
            }
        }
        out.extend(pictures_to_follow(p, t, &cx, s));
    }
    // Buttons on the original screens that open a screen of yours.
    let mine: HashSet<&str> = all
        .iter()
        .filter(|s| s.yours)
        .map(|s| s.route.as_str())
        .collect();
    for e in 0..t.elems.len() {
        if yours::on_yours(t, e) || seen.contains(&e) {
            continue;
        }
        let Some(h) = ops::click_handler(t, e) else {
            continue;
        };
        if !ops::press(t, e, h)
            .opens
            .iter()
            .any(|r| mine.contains(r.as_str()))
        {
            continue;
        }
        if let Some(s) = screen_at(t, &all, e) {
            seen.insert(e);
            out.push(item(t, &cx, s, e));
        }
    }
    // A flagged part is always an item, wherever it is.
    for f in cx
        .flags
        .iter()
        .filter(|f| [yours::NO_CODE, yours::COPIED, yours::UNWIRED].contains(&f.kind.as_str()))
    {
        let Ok(e) = t.find(&f.address) else { continue };
        if seen.contains(&e) || hidden_within(t, e) {
            continue;
        }
        let s = yours_by_file(t, &all, &t.elems[e].file).or_else(|| screen_at(t, &all, e));
        if let Some(s) = s {
            seen.insert(e);
            out.push(item(t, &cx, s, e));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------- writing

/// Where exports go.
pub fn exports_dir(p: &Project) -> PathBuf {
    p.root().join("studio-exports")
}

/// A name as a folder's: small letters and digits, words joined by `-`.
pub(crate) fn slug(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Today as YYYY-MM-DD: the machine's own date, as the designer reads it
/// (UTC when `date` cannot say).
pub fn today() -> String {
    if let Ok(o) = std::process::Command::new("date").arg("+%F").output() {
        let d = String::from_utf8_lossy(&o.stdout).trim().to_owned();
        if o.status.success() && d.len() == 10 {
            return d;
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date_of(secs)
}

/// The date in UTC, `secs` seconds after 1970, as YYYY-MM-DD.
pub(crate) fn date_of(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The first folder of today's date and `name` that is not there.
pub(crate) fn free_dir(root: &Path, name: &str) -> PathBuf {
    let base = format!("{}-{}", today(), slug(name));
    (1..)
        .map(|n| {
            if n == 1 {
                root.join(&base)
            } else {
                root.join(format!("{base}-{n}"))
            }
        })
        // A link to nowhere has the name too.
        .find(|d| d.symlink_metadata().is_err())
        .unwrap_or_else(|| root.join(&base))
}

/// A new folder for an export: dated and named, beside any of the same name.
fn new_dir(p: &Project, name: &str) -> Result<PathBuf> {
    // Every export's typed name comes through here.
    crate::secrets::keep(name)?;
    let dir = free_dir(&exports_dir(p), name);
    let pictures = dir.join("pictures");
    let inside = pictures.strip_prefix(p.root()).unwrap_or(&pictures);
    crate::journal::no_links(p, [inside.to_string_lossy().as_ref()])?;
    std::fs::create_dir_all(dir.join("pictures"))?;
    Ok(dir)
}

fn shot_for(all: &[Screen], id: &str, address: Option<String>, out: PathBuf) -> Option<Shot> {
    let s = all.iter().find(|s| s.id == id)?;
    Some(Shot {
        id: s.id.clone(),
        route: s.route.clone(),
        needs: s.needs.clone(),
        address,
        out,
        base: false,
    })
}

/// Take the pictures; the line each gets in the text.
fn pictures(
    dir: &Path,
    shots: Vec<(Shot, String)>,
    shoot: &mut Shoot<'_>,
    missing: &mut Vec<String>,
) -> Vec<String> {
    let (list, alts): (Vec<Shot>, Vec<String>) = shots.into_iter().unzip();
    let mut got = shoot(&list);
    got.resize(list.len(), Err("no picture was taken".into()));
    list.iter()
        .zip(alts)
        .zip(got)
        .map(|((s, alt), r)| {
            let rel = s
                .out
                .strip_prefix(dir)
                .map_or_else(|_| s.out.display().to_string(), |r| r.display().to_string());
            match r {
                Ok(None) => format!("![{alt}]({rel})"),
                Ok(Some(n)) => format!("![{alt}]({rel}) ({n})"),
                Err(e) => {
                    let _ = std::fs::remove_file(&s.out);
                    missing.push(format!("{alt}: {e}"));
                    format!("none ({e})")
                }
            }
        })
        .collect()
}

fn project_name(p: &Project) -> String {
    p.root()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn item_md(n: usize, i: &Item, picture: &str) -> String {
    let mut s = format!(
        "### {n}. {}: {}\n\n- Screen: {} ({}, `{}`)\n- Element: {}, {}; address `{}`\n- Wants: {}\n",
        i.screen,
        i.element,
        i.screen,
        i.screen_is,
        i.screen_id,
        i.kind.to_lowercase(),
        if i.words.is_empty() {
            "no words".to_owned()
        } else {
            format!("words “{}”", i.words)
        },
        i.address,
        i.wants
    );
    s.push_str(&format!("- Place: {}\n", i.place));
    if let Some(f) = &i.flag {
        s.push_str(&format!("- Flag: {f}\n"));
    }
    if let Some(no) = &i.note {
        s.push_str(&format!("- Note: {no}\n"));
    }
    if i.funds {
        s.push_str(&format!("- **{FUNDS}**\n"));
    }
    s.push_str(&format!("- Picture: {picture}\n\n"));
    s
}

/// The section of an export that lists every override of the project.
fn add_overrides(p: &Project, md: &mut String) {
    if !md.ends_with("\n\n") {
        md.push('\n');
    }
    md.push_str("## Overrides in this build\n\n");
    md.push_str(&crate::reasons::report_list(&crate::overrides::records(p)));
}

/// The head of an export: the build line first when it was not tried, and
/// what the zone check says of the project as it is, directly after it.
pub(crate) fn head(p: &Project, title: &str, was: &Option<String>) -> (String, String) {
    let (tried, line) = build_line(p);
    let intro = format!("Project `{}`, exported {}.", project_name(p), today());
    let zone = crate::hand::zone_check(p)
        .ok()
        // The check speaks for this export only when no file changed meanwhile.
        .filter(|_| was.is_some() && crate::hand::tree_now(p).ok() == *was)
        .map_or_else(|| "zone check: could not run".to_owned(), |c| c.last);
    let s = if tried {
        format!("# {title}\n\n{intro}\n{line}\n{zone}\n\n")
    } else {
        let (first, rest) = line.split_once('\n').unwrap_or((&line, ""));
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!("\n{rest}")
        };
        format!("{first}\n{zone}\n\n# {title}\n\n{intro}{rest}\n\n")
    };
    let first = s.lines().next().unwrap_or_default().to_owned();
    (s, first)
}

/// Write the to-do list: every part with no code behind it, as one brief an
/// implementer can build from, with a picture of each.
pub fn todo(p: &Project, name: &str, shoot: &mut Shoot<'_>) -> Result<Exported> {
    let at = |name: &str| {
        crate::handover::to_confirm(p)?;
        new_dir(p, name)
    };
    todo_in(p, name, at, shoot)
}

/// The same, into the folder `at` gives for the name.
pub(crate) fn todo_in(
    p: &Project,
    name: &str,
    at: impl FnOnce(&str) -> Result<PathBuf>,
    shoot: &mut Shoot<'_>,
) -> Result<Exported> {
    p.writable()?;
    p.classified()?;
    crate::overrides::readable(p)?;
    let name = if name.trim().is_empty() {
        "to-do"
    } else {
        name.trim()
    };
    if slug(name).is_empty() {
        return err("An export's name needs a letter or a digit from a to z or 0 to 9.");
    }
    let was = crate::hand::tree_now(p).ok();
    let t = Tree::load(p)?;
    let all = screens::list(p, &t)?;
    let items = items_in(p, &t)?;
    let dir = at(name)?;
    let shots: Vec<(Shot, String)> = items
        .iter()
        .enumerate()
        .filter_map(|(n, i)| {
            let out = dir.join("pictures").join(format!(
                "{:02}-{}-{}.png",
                n + 1,
                slug(&i.screen),
                slug(&i.element)
            ));
            shot_for(&all, &i.screen_id, Some(i.address.clone()), out)
                .map(|s| (s, format!("{}: {}", i.screen, i.element)))
        })
        .collect();
    let mut missing = vec![];
    let pics = pictures(&dir, shots, shoot, &mut missing);
    let (mut md, first) = head(p, &format!("Studio to-do: {name}"), &was);
    md.push_str(
        "Each item is a part of the design that looks right in Studio and has nothing behind it in the wallet. Build what *Wants* says. \"Wired in Studio\" is Studio's stand-in (a screen of yours opened by Studio's own code); in the product it needs real code too. Nothing here asks to change the wallet's existing code. The picture frames the part in orange.\n\n",
    );
    md.push_str(&format!("## Items: {}\n\n", items.len()));
    if items.is_empty() {
        md.push_str("Nothing on Your screens needs code.\n");
    }
    for (n, (i, pic)) in items.iter().zip(&pics).enumerate() {
        md.push_str(&item_md(n + 1, i, pic));
    }
    add_overrides(p, &mut md);
    let markdown = dir.join("todo.md");
    std::fs::write(&markdown, md)?;
    Ok(Exported {
        dir,
        markdown,
        first,
        items: items.len(),
        missing,
    })
}

// ---------------------------------------------------------------- work orders

/// The text of a copy's first form, named as the copy is named now.
fn first_form(p: &Project, t: &Tree, file: &str, comp: &str) -> Option<String> {
    let text = &t.files.get(file)?.text;
    let kept = text
        .lines()
        .find_map(|l| l.strip_prefix(COPY_KEPT))?
        .trim()
        .to_owned();
    if !kept.starts_with(COPIES_DIR) || kept.contains("..") {
        return None;
    }
    let base = p.read(&kept).ok()?;
    let at = base.find("export component ")? + "export component ".len();
    let end = at + base[at..].find(char::is_whitespace)?;
    let mut base = base;
    base.replace_range(at..end, comp);
    Some(base)
}

/// A new place to keep a copy's first form, and the line that names it.
pub(crate) fn keep_line() -> (String, String) {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let rel = format!("{COPIES_DIR}/copy-{n:x}.slint");
    (rel.clone(), format!("{COPY_KEPT}{rel}"))
}

/// Where the list of the original's changes stands, beside a copy's first form.
pub(crate) fn changes_path(kept: &str) -> String {
    kept.replace(".slint", ".json")
}

/// That list, of the copy whose source is `text`.
pub(crate) fn kept_changes(p: &Project, text: &str) -> Option<Vec<(String, String)>> {
    let kept = text.lines().find_map(|l| l.strip_prefix(COPY_KEPT))?.trim();
    if !kept.starts_with(COPIES_DIR) || kept.contains("..") {
        return None;
    }
    serde_json::from_str(&p.read(&changes_path(kept)).ok()?).ok()
}

pub(crate) fn base_path(kept: &str) -> String {
    kept.replace(".slint", ".base")
}

/// The base commit the copy whose source is `text` was made from.
pub(crate) fn kept_base(p: &Project, text: &str) -> Option<String> {
    let kept = text.lines().find_map(|l| l.strip_prefix(COPY_KEPT))?.trim();
    if !kept.starts_with(COPIES_DIR) || kept.contains("..") {
        return None;
    }
    Some(p.read(&base_path(kept)).ok()?.trim().to_owned())
}

/// For each "once" line of a copy, the parts of its first form it is about:
/// each part's place in the screen, and the properties the sample words stand
/// in (none for a part the wallet repeats).
pub(crate) type About = BTreeMap<String, Vec<(String, Vec<String>)>>;

pub(crate) fn once_path(kept: &str) -> String {
    kept.replace(".slint", ".once")
}

/// That list, of the copy whose source is `text`.
pub(crate) fn kept_once(p: &Project, text: &str) -> Option<About> {
    let kept = text.lines().find_map(|l| l.strip_prefix(COPY_KEPT))?.trim();
    if !kept.starts_with(COPIES_DIR) || kept.contains("..") {
        return None;
    }
    serde_json::from_str(&p.read(&once_path(kept)).ok()?).ok()
}

pub(crate) fn live_path(kept: &str) -> String {
    kept.replace(".slint", ".live")
}

/// The parts that were live in the wallet, in the first form of the copy whose
/// source is `text`; `None` for a copy made before Studio kept them.
pub(crate) fn kept_live(p: &Project, text: &str) -> Option<live::Parts> {
    let kept = text.lines().find_map(|l| l.strip_prefix(COPY_KEPT))?.trim();
    if !kept.starts_with(COPIES_DIR) || kept.contains("..") {
        return None;
    }
    serde_json::from_str(&p.read(&live_path(kept)).ok()?).ok()
}

/// Of the "once" lines of the copy in `file`, those that are still true: a
/// line goes when every part it is about is taken away, or has all its sample
/// words written anew. A copy with no record keeps every line.
pub(crate) fn still_once(p: &Project, t: &Tree, file: &str, once: Vec<String>) -> Vec<String> {
    let read = || {
        let about = kept_once(p, &t.files.get(file)?.text)?;
        let c1 = t.comps.iter().find(|c| c.file == file && !c.is_global)?;
        let base = first_form(p, t, file, &c1.name)?;
        let over = BTreeMap::from([(p.ui_rel(file), base)]);
        let t0 = Tree::load_with(p, &over).ok()?;
        let root0 = t0.comps[t0.comp_named(&c1.name)?].root;
        Some((about, t0, root0, c1.root, c1.name.clone()))
    };
    let Some((about, t0, root0, root1, comp)) = read() else {
        return once;
    };
    let (d, _) = matched(&t0, t, root0, root1, &|_| None);
    let value = |t: &Tree, e: usize, k: &str| {
        let el = &t.elems[e];
        el.binds
            .iter()
            .find(|b| b.name == k)
            .map(|b| clean(t.text(&el.file, &b.value)))
    };
    let still = |(at, props): &(String, Vec<String>)| {
        let Ok(e) = t0.find(&format!("{file}#{comp}{at}")) else {
            return true;
        };
        // A part added or taken away beside it: which of its neighbours is
        // which is not sure, so the line stays while one of its kind there
        // still holds the words.
        if !props.is_empty()
            && let Some(up) = t0.elems[e].parent
            && let Some(&(_, now)) = d.paired.iter().find(|x| x.0 == up)
            && (t0.elems[up].children.iter().any(|c| d.gone.contains(c))
                || t.elems[now].children.iter().any(|c| d.new.contains(c)))
        {
            return t.elems[now].children.iter().any(|&c| {
                key(t, c) == key(&t0, e)
                    && props
                        .iter()
                        .any(|k| value(&t0, e, k).is_some() && value(&t0, e, k) == value(t, c, k))
            });
        }
        if std::iter::successors(Some(e), |&x| t0.elems[x].parent).any(|x| d.gone.contains(&x)) {
            return false;
        }
        let Some(&(_, n)) = d.paired.iter().find(|x| x.0 == e) else {
            return true;
        };
        props.is_empty() || props.iter().any(|k| value(&t0, e, k) == value(t, n, k))
    };
    once.into_iter()
        .filter(|line| about.get(line).is_none_or(|parts| parts.iter().any(still)))
        .collect()
}

/// What the wallet's own screen at `address` has now that it had not at the
/// project's base commit, as (kind, words). `copy` is the source of a copy of
/// it, which says which words of the program stand on the screen.
pub(crate) fn since_base(
    p: &Project,
    t1: &Tree,
    address: &str,
    copy: &str,
) -> Vec<(String, String)> {
    let Some(commit) = p.base() else {
        return vec![];
    };
    let read = |rel: &str| {
        crate::project::file_at(p.root(), commit, rel)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let over: BTreeMap<String, String> = t1
        .files
        .keys()
        .filter_map(|f| {
            let rel = p.ui_rel(f);
            read(&rel).map(|s| (rel, s))
        })
        .collect();
    let mut out = vec![];
    if let (Ok(t0), Ok(e)) = (Tree::load_with(p, &over), t1.find(address)) {
        let roots = match t1.comp_of(e) {
            Some(c) => t0
                .same_comp(t1, c)
                .map(|c0| (t0.comps[c0].root, t1.comps[c].root)),
            None => t0.find(address).ok().map(|o| (o, e)),
        };
        if let Some((root0, root1)) = roots {
            let mut pairs = vec![(root0, root1)];
            // The shared parts the screen is made of, where they changed.
            let mut todo = vec![root1];
            let mut used = vec![];
            while let Some(at) = todo.pop() {
                for x in std::iter::once(at).chain(t1.subtree(at)) {
                    if let Some(c) = t1.comp_of(x)
                        && !used.contains(&c)
                    {
                        used.push(c);
                        todo.push(t1.comps[c].root);
                        if let Some(c0) = t0.same_comp(t1, c)
                            && fp(&t0, t0.comps[c0].root) != fp(t1, t1.comps[c].root)
                        {
                            pairs.push((t0.comps[c0].root, t1.comps[c].root));
                        }
                    }
                }
            }
            for (o, n) in pairs {
                let Compared { changes, new, .. } = compare(&t0, t1, o, n, &|e| live::of(&t0, e));
                out.extend(changes.into_iter().map(|c| (c.kind.to_owned(), c.text)));
                for n in new {
                    let added = added(t1, n);
                    out.push((added.kind.to_owned(), added.text));
                }
            }
        }
    }
    out.extend(program_words(p, &read, copy));
    let mut seen = vec![];
    out.retain(|c| {
        let new = !seen.contains(c);
        seen.push(c.clone());
        new
    });
    out
}

/// The words of the program that changed since the base commit and stand on the
/// screen `copy` was made from.
fn program_words(
    p: &Project,
    read: &dyn Fn(&str) -> Option<String>,
    copy: &str,
) -> Vec<(String, String)> {
    let (Ok(now), Ok(was)) = (RustIndex::load(p), RustIndex::load_from(p, read)) else {
        return vec![];
    };
    let mut files: Vec<&str> = now.texts.iter().map(|t| t.file.as_str()).collect();
    files.sort_unstable();
    files.dedup();
    let mut out = vec![];
    for file in files {
        let of = |ix: &RustIndex| {
            ix.texts
                .iter()
                .filter(|t| t.file == file)
                .map(|t| t.template.clone())
                .collect::<Vec<_>>()
        };
        let mut gone = of(&was);
        let mut new = vec![];
        for t in of(&now) {
            match gone.iter().position(|g| g.shown() == t.shown()) {
                Some(i) => {
                    gone.remove(i);
                }
                None => new.push(t),
            }
        }
        let mut gone = gone.into_iter();
        for t in new {
            let before = gone.next().map(|g| g.shown());
            // Of a text with values filled in, its longest run of words.
            let words = t
                .parts
                .iter()
                .filter_map(|x| match x {
                    texts::Part::Words(w) => Some(w.trim()),
                    texts::Part::Value { .. } => None,
                })
                .max_by_key(|w| w.len())
                .unwrap_or_default();
            if words.len() < 4 || !copy.contains(words) {
                continue;
            }
            let now = t.shown();
            out.push((
                "words".to_owned(),
                match before {
                    Some(b) => format!("“{b}” now reads “{now}”"),
                    None => format!("“{now}” is new"),
                },
            ));
        }
    }
    out
}

/// The first form a new copy keeps: its own text, or, for a copy of a copy,
/// the first form of the copy it came from (so the changes count from the
/// original).
pub(crate) fn first_form_of_source(
    p: &Project,
    t: &Tree,
    from_file: Option<&str>,
) -> Option<String> {
    let f = from_file?;
    let c = t.comps.iter().find(|c| c.file == f && !c.is_global)?;
    first_form(p, t, f, &c.name.clone())
}

pub(crate) const STYLE: [(&str, &str); 6] = [
    ("font-size", "size"),
    ("font-weight", "weight"),
    ("color", "colour"),
    ("horizontal-alignment", "alignment"),
    ("background", "background"),
    ("font-family", "font"),
];
const ART: [&str; 4] = ["source", "image-fit", "colorize", "image-rendering"];

/// A value as a holder reads it: without Studio's marks and comments.
fn clean(v: &str) -> String {
    let mut s = v.to_owned();
    while let Some(a) = s.find("/*") {
        let b = s[a..].find("*/").map_or(s.len(), |b| a + b + 2);
        s.replace_range(a..b, "");
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_fork(name: &str) -> Option<&str> {
    let (base, n) = name.rsplit_once("Here")?;
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then_some(base)
}

fn key(t: &Tree, e: usize) -> String {
    let ty = &t.elems[e].type_name;
    is_fork(ty).unwrap_or(ty).to_owned()
}

pub(crate) fn fp(t: &Tree, e: usize) -> String {
    let el = &t.elems[e];
    let s = t.text(&el.file, &el.outer);
    let k = key(t, e);
    let s = s.replacen(&el.type_name, &k, 1);
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words_of(t: &Tree, e: usize, name: &str) -> Option<String> {
    let b = t.elems[e].binds.iter().find(|b| b.name == name)?;
    let w: Vec<String> = texts::in_expression(b.expr.as_ref()?)
        .iter()
        .map(|x| x.template.shown())
        .collect();
    (!w.is_empty()).then(|| w.join(" "))
}

struct Diff<'a> {
    t0: &'a Tree,
    t1: &'a Tree,
    changes: Vec<Change>,
    gone: Vec<usize>,
    new: Vec<usize>,
    /// The pairs compared, old to new (a part moved and changed is two).
    paired: Vec<(usize, usize)>,
    /// Grids whose parts changed places: said once, not as rows and columns.
    turned: Vec<usize>,
    live: LiveAt<'a>,
}

/// What a part of the old tree shows that is live.
pub(crate) type LiveAt<'a> = &'a dyn Fn(usize) -> Option<live::Live>;

/// What a part of the old tree was or held that is live.
fn lives(t: &Tree, e: usize, live: LiveAt) -> Vec<live::Live> {
    t.subtree(e).into_iter().filter_map(live).collect()
}

/// How alike two parts are: what they and the parts in them say of themselves,
/// in thousandths.
fn alike(t0: &Tree, o: usize, t1: &Tree, n: usize) -> usize {
    let says = |t: &Tree, e: usize| -> Vec<String> {
        std::iter::once(e)
            .chain(t.subtree(e))
            .flat_map(|x| {
                let el = &t.elems[x];
                let k = key(t, x);
                (el.binds.iter())
                    .map(|b| format!("{k} {} {}", b.name, clean(t.text(&el.file, &b.value))))
                    .chain([k.clone()])
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let (a, mut b) = (says(t0, o), says(t1, n));
    let all = a.len() + b.len();
    let both = a
        .iter()
        .filter(|x| {
            b.iter()
                .position(|y| y == *x)
                .map(|i| b.swap_remove(i))
                .is_some()
        })
        .count();
    2000 * both / all.max(1)
}

impl Diff<'_> {
    fn say(&mut self, kind: &'static str, text: String, o: usize, n: usize, told: Told) {
        (self.changes).push(Change::new(kind, text).of(Some(n), Some(o), told));
    }

    fn pair(&mut self, o: usize, n: usize) {
        let (t0, t1) = (self.t0, self.t1);
        self.paired.push((o, n));
        let was = ops::title(t0, o);
        let now = ops::title(t1, n);
        let (h0, h1) = (ops::is_hidden(t0, o), ops::is_hidden(t1, n));
        if h0 != h1 {
            self.say(
                "hidden",
                if h1 {
                    format!("Hidden: {}", live::gone(&was, &lives(t0, o, self.live)))
                } else {
                    format!("Shown again: {now}")
                },
                o,
                n,
                Told::AsSaid,
            );
        }
        let (e0, e1) = (&t0.elems[o], &t1.elems[n]);
        let mut names: Vec<String> = e1.binds.iter().map(|b| b.name.clone()).collect();
        for b in &e0.binds {
            if !names.contains(&b.name) {
                names.push(b.name.clone());
            }
        }
        let val = |t: &Tree, e: usize, k: &str| {
            let el = &t.elems[e];
            el.binds
                .iter()
                .find(|b| b.name == k)
                .map(|b| clean(t.text(&el.file, &b.value)))
        };
        let picture = t1.base(n) == "Image" || t0.base(o) == "Image";
        for k in names {
            if k == "visible" && h0 != h1 {
                continue;
            }
            if ["row", "col", "rowspan", "colspan"].contains(&k.as_str())
                && e1.parent.is_some_and(|p| self.turned.contains(&p))
            {
                continue;
            }
            let (a, b) = (val(t0, o, &k), val(t1, n, &k));
            if a == b {
                continue;
            }
            let (w0, w1) = (words_of(t0, o, &k), words_of(t1, n, &k));
            if w0.is_some() || w1.is_some() {
                if w0 != w1 {
                    let told = match (&w0, &w1) {
                        (Some(was), Some(now)) => Told::Words {
                            was: was.clone(),
                            now: now.clone(),
                        },
                        _ => Told::AsSaid,
                    };
                    self.say(
                        "words",
                        match &w0 {
                            Some(w) => {
                                format!("“{w}” now reads “{}”, in {was}", w1.unwrap_or_default())
                            }
                            None => format!("{was}: “{}” is new", w1.unwrap_or_default()),
                        },
                        o,
                        n,
                        told,
                    );
                }
                continue;
            }
            let shown =
                |v: &Option<String>| v.clone().unwrap_or_else(|| "as the piece has it".into());
            if picture || ART.contains(&k.as_str()) {
                self.say(
                    "art",
                    format!("{now}: {k} was {}, now {}", shown(&a), shown(&b)),
                    o,
                    n,
                    Told::AsSaid,
                );
                continue;
            }
            let label = STYLE
                .iter()
                .find(|(s, _)| *s == k)
                .map_or(k.as_str(), |(_, l)| l);
            let told = Told::Look {
                part: now.clone(),
                label: (*label).to_owned(),
                was: a.clone(),
                now: b.clone(),
            };
            self.say(
                "style",
                format!("{now}: {label} was {}, now {}", shown(&a), shown(&b)),
                o,
                n,
                told,
            );
        }
        // A piece given a copy of its own: what changed inside it.
        let (ty0, ty1) = (&e0.type_name, &e1.type_name);
        if ty0 != ty1
            && is_fork(ty1) == Some(ty0.as_str())
            && let (Some(c0), Some(c1)) = (t0.comp_of(o), t1.comp_of(n))
        {
            let (r0, r1) = (t0.comps[c0].root, t1.comps[c1].root);
            self.pair(r0, r1);
        } else {
            self.kids(o, n);
        }
    }

    fn kids(&mut self, o: usize, n: usize) {
        let (t0, t1) = (self.t0, self.t1);
        let k0 = t0.elems[o].children.clone();
        let k1 = t1.elems[n].children.clone();
        let f0: Vec<String> = k0.iter().map(|&e| fp(t0, e)).collect();
        let f1: Vec<String> = k1.iter().map(|&e| fp(t1, e)).collect();
        // The longest run in order that is the same.
        let (a, b) = (k0.len(), k1.len());
        let mut l = vec![vec![0usize; b + 1]; a + 1];
        for i in (0..a).rev() {
            for j in (0..b).rev() {
                l[i][j] = if f0[i] == f1[j] {
                    l[i + 1][j + 1] + 1
                } else {
                    l[i + 1][j].max(l[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut same0 = vec![false; a];
        let mut same1 = vec![false; b];
        let mut same: Vec<(usize, usize)> = vec![];
        while i < a && j < b {
            if f0[i] == f1[j] {
                same0[i] = true;
                same1[j] = true;
                same.push((i, j));
                i += 1;
                j += 1;
            } else if l[i + 1][j] >= l[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        // The rest: the same kind of part, in order, is the part changed.
        let mut used1 = same1.clone();
        let mut left0 = vec![];
        let mut rest0 = vec![];
        let mut pairs: Vec<(usize, usize)> = vec![];
        for x in 0..a {
            if same0[x] {
                continue;
            }
            if f1.iter().enumerate().any(|(y, f)| !used1[y] && *f == f0[x]) {
                // The same part elsewhere in the row: moved, found below.
                left0.push(x);
                continue;
            }
            rest0.push(x);
        }
        // The most alike first; of two as alike, the first in order. Art put in
        // is never another part changed.
        while let Some((_, x, y)) = rest0
            .iter()
            .flat_map(|&x| (0..b).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                !used1[y]
                    && key(t1, k1[y]) == key(t0, k0[x])
                    && art(t0, k0[x]) == art(t1, k1[y])
                    && !f0.contains(&f1[y])
            })
            .map(|(x, y)| (alike(t0, k0[x], t1, k1[y]), x, y))
            .max_by_key(|&(s, x, y)| (s, std::cmp::Reverse((x, y))))
        {
            used1[y] = true;
            rest0.retain(|&r| r != x);
            pairs.push((x, y));
        }
        left0.extend(rest0);
        left0.sort_unstable();
        pairs.sort_unstable();
        self.turned(o, n, &same, &pairs);
        for (x, y) in pairs {
            self.pair(k0[x], k1[y]);
        }
        self.gone.extend(left0.into_iter().map(|x| k0[x]));
        self.new
            .extend((0..b).filter(|&y| !used1[y]).map(|y| k1[y]));
    }
}

impl Diff<'_> {
    /// Parts that changed places and were changed too, and parts of a grid that
    /// changed places: the rows and columns written on them did, and that is
    /// one change. `same` are the parts not changed, `pairs` those changed.
    fn turned(&mut self, o: usize, n: usize, same: &[(usize, usize)], pairs: &[(usize, usize)]) {
        let (t0, t1) = (self.t0, self.t1);
        let (k0, k1) = (&t0.elems[o].children, &t1.elems[n].children);
        let (old, new) = (ops::in_order(t0, o), ops::in_order(t1, n));
        // Each part as it stands now: where it stood, and whether it is as it was.
        // Keep both element indices. A change even in another file can shift them.
        let mut now = vec![];
        for (list, kept) in [(same, true), (pairs, false)] {
            for &(x, y) in list {
                let was = old.iter().position(|&e| e == k0[x]);
                let is = new.iter().position(|&e| e == k1[y]);
                if let (Some(was), Some(is)) = (was, is) {
                    now.push((is, was, kept, (k0[x], k1[y])));
                }
            }
        }
        now.sort_unstable();
        // The parts that stayed: the most of them in their old order, and one
        // that is as it was before one that is not. The others moved.
        let mut best: Vec<(usize, Option<usize>)> = vec![];
        for (i, &(_, was, kept, _)) in now.iter().enumerate() {
            let before = (0..i)
                .filter(|&j| now[j].1 < was)
                .max_by_key(|&j| best[j].0);
            let sum = before.map_or(0, |j| best[j].0);
            best.push((sum + if kept { now.len() + 1 } else { 1 }, before));
        }
        let mut at = (0..best.len()).max_by_key(|&i| best[i].0);
        let mut stayed = vec![false; now.len()];
        while let Some(i) = at {
            stayed[i] = true;
            at = best[i].1;
        }
        if stayed.iter().all(|&s| s) {
            return;
        }
        self.turned.push(n);
        for (&(_, _, _, (before, after)), _) in now.iter().zip(&stayed).filter(|(_, s)| !**s) {
            self.say(
                "moved",
                format!("Moved: {}, now {}", ops::title(t1, after), place(t1, after)),
                before,
                after,
                Told::Moved {
                    part: ops::title(t1, after),
                },
            );
        }
    }
}

fn art(t: &Tree, e: usize) -> bool {
    t.elems[e]
        .name
        .as_deref()
        .is_some_and(|n| n.starts_with("studio-art") || n.starts_with("studio-back"))
}

fn art_file(t: &Tree, e: usize) -> String {
    let src = std::iter::once(e)
        .chain(t.subtree(e))
        .find_map(|x| {
            let el = &t.elems[x];
            el.binds
                .iter()
                .find(|b| b.name == "source")
                .map(|b| t.text(&el.file, &b.value).to_owned())
        })
        .unwrap_or_default();
    src.split('"')
        .nth(1)
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or("a picture")
        .to_owned()
}

/// The parts of the two, matched: what was changed, what is gone and what is
/// new, and the parts that only moved.
fn matched<'a>(
    t0: &'a Tree,
    t1: &'a Tree,
    root0: usize,
    root1: usize,
    live: LiveAt<'a>,
) -> (Diff<'a>, Vec<usize>) {
    let mut d = Diff {
        t0,
        t1,
        changes: vec![],
        gone: vec![],
        new: vec![],
        paired: vec![],
        turned: vec![],
        live,
    };
    d.pair(root0, root1);
    // A part gone in one place and new in another is moved.
    let mut moved = vec![];
    let mut gone = std::mem::take(&mut d.gone);
    let mut new = std::mem::take(&mut d.new);
    gone.retain(|&o| {
        let f = fp(t0, o);
        match new.iter().position(|&n| fp(t1, n) == f) {
            Some(i) => {
                moved.push(new.remove(i));
                false
            }
            None => true,
        }
    });
    d.gone = gone;
    d.new = new;
    (d, moved)
}

/// What two parts differ in.
pub(crate) struct Compared {
    pub(crate) changes: Vec<Change>,
    /// The parts only the second has.
    pub(crate) new: Vec<usize>,
    /// Those only the first has.
    gone: Vec<usize>,
    pub(crate) paired: Vec<(usize, usize)>,
}

pub(crate) fn compare(t0: &Tree, t1: &Tree, root0: usize, root1: usize, live: LiveAt) -> Compared {
    let (d, moved) = matched(t0, t1, root0, root1, live);
    let (gone, new, paired) = (d.gone, d.new, d.paired);
    let mut changes = d.changes;
    for n in moved {
        let text = format!("Moved: {}, now {}", ops::title(t1, n), place(t1, n));
        let part = ops::title(t1, n);
        changes.push(Change::new("moved", text).of(Some(n), None, Told::Moved { part }));
    }
    for &o in &gone {
        if art(t0, o) {
            let name = art_file(t0, o);
            let text = format!("Art taken away: {name}");
            let told = Told::Picture { name, put: false };
            changes.push(Change::new("art", text).of(None, Some(o), told));
        } else {
            let text = format!(
                "Deleted: {}",
                live::gone(&ops::title(t0, o), &lives(t0, o, live))
            );
            changes.push(Change::new("deleted", text).of(None, Some(o), Told::AsSaid));
        }
    }
    Compared {
        changes,
        new,
        gone,
        paired,
    }
}

/// The picture an element shows out of the project's art, by its file's name.
fn picture_of(p: &Project, t: &Tree, e: usize) -> Option<String> {
    let el = &t.elems[e];
    let b = el.binds.iter().find(|b| b.name == "source")?;
    let src = t.text(&el.file, &b.value).split('"').nth(1)?;
    let dir = p.manifest().ui.art_dir.rsplit('/').next()?;
    let (at, name) = src.rsplit_once('/')?;
    (at.rsplit('/').next() == Some(dir)).then(|| name.to_owned())
}

/// The pictures of a screen of yours that stand for a live part: the library's
/// picture of one, or any picture put where a live part was.
fn pictures_to_follow(p: &Project, t1: &Tree, cx: &Ctx<'_>, s: &Screen) -> Vec<Item> {
    let Some((root1, file)) = yours_root(t1, s) else {
        return vec![];
    };
    let shown: Vec<(usize, String)> = (t1.subtree(root1).into_iter())
        .filter(|&e| !hidden_within(t1, e))
        .filter_map(|e| Some((e, picture_of(p, t1, e)?)))
        .collect();
    if shown.is_empty() {
        return vec![];
    }
    let was = live_places(p, t1, &file, root1);
    shown
        .into_iter()
        .filter_map(|(e, name)| {
            let own = live::picture(&name);
            // Its row or column, and the one around that.
            let around: Vec<usize> =
                std::iter::successors(t1.elems[e].parent, |&q| t1.elems[q].parent)
                    .take(2)
                    .collect();
            // The live part stood there too, or in a row of its own there.
            let near = |at: usize| {
                around.contains(&at) || t1.elems[at].parent.is_some_and(|q| around.contains(&q))
            };
            let place = (was.iter())
                .find(|(at, l)| near(*at) && own.as_ref().is_none_or(|o| o.follows == l.follows))
                .map(|(_, l)| l);
            let mut wants = match (&own, place) {
                (Some(o), _) => format!(
                    "needs code: it is a fixed picture of a {}, and has to follow {}.",
                    o.what, o.follows
                ),
                (None, Some(l)) => format!(
                    "a fixed picture, put in near where the live {} was taken away. If it stands for that, it needs code and has to follow {}; if not, it needs none.",
                    l.what, l.follows
                ),
                (None, None) => return None,
            };
            if let (Some(_), Some(l)) = (&own, place) {
                wants += &format!(" It stands in the place of the live {}.", l.what);
            }
            let words = name
                .rsplit_once('.')
                .map_or(&*name, |n| n.0)
                .replace('-', " ");
            Some(Item {
                kind: "Picture".into(),
                element: format!("Picture “{words}”"),
                words,
                wants,
                flag: None,
                ..item(t1, cx, s, e)
            })
        })
        .collect()
}

/// Where live parts of a copy were taken away or hidden: the part around each,
/// as it is now, and what it was.
fn live_places(p: &Project, t1: &Tree, file: &str, root1: usize) -> Vec<(usize, live::Live)> {
    let read = || {
        let kept = kept_live(p, &t1.files.get(file)?.text)?;
        let comp = &t1.comps[t1.elems[root1].comp].name;
        let base = first_form(p, t1, file, comp)?;
        let t0 = Tree::load_with(p, &BTreeMap::from([(p.ui_rel(file), base)])).ok()?;
        let root0 = t0.comps[t0.comp_named(comp)?].root;
        Some((kept, t0, root0))
    };
    let Some((kept, t0, root0)) = read() else {
        return vec![];
    };
    let live = |e: usize| kept.get(&within(&t0, e)).cloned();
    let c = compare(&t0, t1, root0, root1, &live);
    let now = |o: usize| c.paired.iter().find(|x| x.0 == o).map(|x| x.1);
    let hidden = (c.paired.iter())
        .filter(|&&(o, n)| ops::is_hidden(t1, n) && !ops::is_hidden(&t0, o))
        .map(|x| x.0);
    (c.gone.iter().copied().chain(hidden))
        .filter_map(|o| Some((now(t0.elems[o].parent?)?, o)))
        .flat_map(|(at, o)| lives(&t0, o, &live).into_iter().map(move |l| (at, l)))
        .collect()
}

/// An element's place in its component: `/0.2.1`, or nothing for the root.
fn within(t: &Tree, e: usize) -> String {
    (t.address(e).split_once('#'))
        .and_then(|(_, part)| part.find('/').map(|i| part[i..].to_owned()))
        .unwrap_or_default()
}

pub(crate) fn added(t1: &Tree, n: usize) -> Change {
    if art(t1, n) {
        let name = art_file(t1, n);
        let text = format!("Art put in: {name}, {}", place(t1, n));
        Change::new("art", text).of(Some(n), None, Told::Picture { name, put: true })
    } else {
        let text = format!("Added: {}, {}", ops::title(t1, n), place(t1, n));
        Change::new("added", text).of(Some(n), None, Told::AsSaid)
    }
}

/// The changes of the original `orig` that the copy in `file` was made with,
/// counted from the wallet's screen at the base commit.
fn before(p: &Project, t: &Tree, orig: &Screen, file: &str) -> Vec<Change> {
    let text = t.files.get(file).map_or("", |f| f.text.as_str());
    // A copy made before Studio kept the list: the original as it is now.
    let list = kept_changes(p, text).unwrap_or_else(|| {
        let first = first_form(p, t, file, "Copy").unwrap_or_else(|| text.to_owned());
        since_base(p, t, &orig.address, &first)
    });
    list.into_iter()
        .map(|(kind, text)| {
            let kind = KIND_WORD
                .iter()
                .find(|(k, _)| *k == kind)
                .map_or("edit", |(k, _)| k);
            Change::new(kind, text)
        })
        .collect()
}

/// Every visible difference between the wallet's screen and a copy of it.
pub fn differences(p: &Project, screen: &str) -> Result<Differences> {
    let t1 = Tree::load(p)?;
    let all = screens::list(p, &t1)?;
    let Some(s) = all.iter().find(|s| s.id == screen || s.route == screen) else {
        return err(format!("There is no screen “{screen}”."));
    };
    let not_copy = || {
        StudioError(format!(
            "“{}” is not a copy of an original screen. A work order is made from a copy: on an original screen press Make a copy, change the copy under Your screens, then export its work order.",
            s.title
        ))
    };
    if !s.yours {
        return Err(not_copy());
    }
    let (root1, file) = yours_root(&t1, s).ok_or_else(not_copy)?;
    let orig = original_of(&t1, &all, &file).ok_or_else(not_copy)?;
    let comp = t1.comps[t1.elems[root1].comp].name.clone();
    let cx = Ctx {
        all: &all,
        flags: ops::flags(p),
        notes: ops::notes(p),
    };
    let Some(base) = first_form(p, &t1, &file, &comp) else {
        // No first form kept: Studio's list of edits on it.
        let changes: Vec<Change> = ops::edits(p)
            .into_iter()
            .filter(|m| m.address.starts_with(&format!("{file}#")))
            .filter(|m| !m.label.starts_with("Made the screen"))
            .map(|m| Change::new("edit", m.label))
            .collect();
        let changes = before(p, &t1, orig, "")
            .into_iter()
            .chain(changes)
            .collect();
        return Ok(Differences {
            known: false,
            original: orig.id.clone(),
            changes,
            todo: pictures_to_follow(p, &t1, &cx, s),
            gone_unknown: true,
        });
    };
    let mut over = BTreeMap::new();
    over.insert(p.ui_rel(&file), base);
    let t0 = Tree::load_with(p, &over)?;
    let c0 = t0.comp_named(&comp).ok_or_else(|| {
        StudioError(format!(
            "Studio cannot read the first form of “{}”.",
            s.title
        ))
    })?;
    let root0 = t0.comps[c0].root;
    let kept = (t1.files.get(&file)).and_then(|f| kept_live(p, &f.text));
    let live = |e: usize| kept.as_ref()?.get(&within(&t0, e)).cloned();
    let Compared {
        changes: on_copy,
        new,
        ..
    } = compare(&t0, &t1, root0, root1, &live);
    let gone_unknown = kept.is_none()
        && on_copy
            .iter()
            .any(|c| ["deleted", "hidden"].contains(&c.kind));
    // What the original already had when the copy was made comes first.
    let mut changes = before(p, &t1, orig, &file);
    changes.extend(on_copy);
    let mut todo = vec![];
    for n in new {
        let mut needs = vec![];
        needing(&t1, n, &mut needs);
        // A row put in only to hold the new button is no change of its own.
        let only_needs = !needs.is_empty()
            && std::iter::once(n).chain(t1.subtree(n)).all(|x| {
                !matches!(t1.base(x).as_str(), "Text" | "Image")
                    || needs.iter().any(|&k| k == x || t1.subtree(k).contains(&x))
            });
        for e in needs {
            todo.push(item(&t1, &cx, s, e));
        }
        if only_needs {
            continue;
        }
        changes.push(added(&t1, n));
    }
    todo.extend(pictures_to_follow(p, &t1, &cx, s));
    Ok(Differences {
        known: true,
        original: orig.id.clone(),
        changes,
        todo,
        gone_unknown,
    })
}

const KIND_WORD: [(&str, &str); 8] = [
    ("words", "Words"),
    ("hidden", "Hidden"),
    ("style", "Look"),
    ("art", "Art"),
    ("moved", "Moved"),
    ("added", "Added"),
    ("deleted", "Deleted"),
    ("edit", "Edit"),
];

/// Write a work order for a redesigned copy: "make the original look like
/// this, keep its code".
pub fn work_order(
    p: &Project,
    screen: &str,
    name: &str,
    shoot: &mut Shoot<'_>,
) -> Result<Exported> {
    let at = |name: &str| {
        crate::handover::to_confirm(p)?;
        new_dir(p, name)
    };
    work_order_in(p, screen, name, at, ("work-order.md", ""), shoot)
}

/// The same, into the folder `at` gives for the name, as the file `file`, its
/// pictures named after `prefix`.
pub(crate) fn work_order_in(
    p: &Project,
    screen: &str,
    name: &str,
    at: impl FnOnce(&str) -> Result<PathBuf>,
    (file, prefix): (&str, &str),
    shoot: &mut Shoot<'_>,
) -> Result<Exported> {
    p.writable()?;
    p.classified()?;
    crate::overrides::readable(p)?;
    let was = crate::hand::tree_now(p).ok();
    let d = differences(p, screen)?;
    let t = Tree::load(p)?;
    let all = screens::list(p, &t)?;
    let s = all
        .iter()
        .find(|s| s.id == screen || s.route == screen)
        .ok_or_else(|| StudioError(format!("There is no screen “{screen}”.")))?;
    let orig = all
        .iter()
        .find(|x| x.id == d.original)
        .ok_or_else(|| StudioError(format!("There is no screen “{}”.", d.original)))?;
    let from = yours::copy_of(p, &s.route)
        .map(|c| c.from)
        .unwrap_or_default();
    let name = if name.trim().is_empty() {
        format!("{} work order", s.title)
    } else {
        name.trim().to_owned()
    };
    if slug(&name).is_empty() {
        return err("An export's name needs a letter or a digit from a to z or 0 to 9.");
    }
    let dir = at(&name)?;
    let pic = |f: &str| dir.join("pictures").join(format!("{prefix}{f}"));
    let mut shots: Vec<(Shot, String)> = vec![];
    shots.extend(shot_for(&all, &orig.id, None, pic("before.png")).map(|x| {
        let x = Shot { base: true, ..x };
        (
            x,
            format!(
                "Before: the original “{}”, as the wallet has it",
                orig.title
            ),
        )
    }));
    shots.extend(
        shot_for(&all, &s.id, None, pic("after.png"))
            .map(|x| (x, format!("After: the design “{}”", s.title))),
    );
    for (n, i) in d.todo.iter().enumerate() {
        shots.extend(
            shot_for(
                &all,
                &i.screen_id,
                Some(i.address.clone()),
                pic(&format!("todo-{:02}-{}.png", n + 1, slug(&i.element))),
            )
            .map(|x| (x, format!("{}: {}", i.screen, i.element))),
        );
    }
    let mut missing = vec![];
    let pics = pictures(&dir, shots, shoot, &mut missing);
    let mut pics = pics.into_iter();
    let (mut md, first) = head(
        p,
        &format!(
            "Work order: make the original “{}” look like this, keep its code",
            orig.title
        ),
        &was,
    );
    let orig_file = t
        .find(&orig.address)
        .ok()
        .map(|e| {
            let c = t.comp_of(e).unwrap_or(t.elems[e].comp);
            t.comps[c].file.clone()
        })
        .unwrap_or_default();
    md.push_str(&format!(
        "Source screen: “{}” (`{}`), in `{}`.\n",
        orig.title, orig.id, orig_file
    ));
    let via = if !from.is_empty() && from != orig.id {
        all.iter()
            .find(|x| x.id == from)
            .map(|x| format!(", made from the copy “{}”", x.title))
            .unwrap_or_default()
    } else {
        String::new()
    };
    md.push_str(&format!(
        "Design: your screen “{}” (`{}`), a copy made in Studio{via}.\n\n",
        s.title, s.id
    ));
    let is_funds = s.funds.unwrap_or(true);
    if is_funds {
        md.push_str(&format!(
            "**This is a {FUNDS}.** Nothing in this work order changes what the screen does.\n\n"
        ));
    }
    md.push_str("Make the original screen look like the design. Keep all of its code: what its buttons do, what its fields hold and check, and when each part shows. Nothing here asks to change existing code.\n\n");
    md.push_str("## Before and after\n\n");
    md.push_str(&format!("{}\n\n", pics.next().unwrap_or_default()));
    md.push_str(&format!("{}\n\n", pics.next().unwrap_or_default()));
    md.push_str(&format!("## Changes: {}\n\n", d.changes.len()));
    if !d.known {
        md.push_str("Studio kept no record of this copy as it was made (copies made before phase 3 have none), so these are Studio's list of the edits made on it: an edit taken back by another edit still shows.\n\n");
    }
    let unlike = yours::copy_of(p, &s.route)
        .map(|c| c.once)
        .unwrap_or_default();
    let joined = t
        .find(&s.address)
        .ok()
        .and_then(|e| {
            let c = t.comp_of(e).unwrap_or(t.elems[e].comp);
            t.files.get(&t.comps[c].file)
        })
        .and_then(|f| kept_base(p, &f.text))
        .is_some_and(|b| Some(b.as_str()) != p.base());
    if joined {
        md.push_str("**The wallet's source has changed since this copy was made.** The design does not have what the wallet added or changed since then. Keep the wallet's version of anything the list below does not name.\n\n");
    }
    if d.changes.is_empty() {
        md.push_str(if joined {
            "No change of the design's own found.\n\n"
        } else if unlike.is_empty() {
            "No visible change yet: the copy is as the wallet has the screen.\n\n"
        } else {
            "No change found. Where the pictures differ, see “Not copied as the wallet shows it” below.\n\n"
        });
    }
    for (n, c) in d.changes.iter().enumerate() {
        let k = KIND_WORD
            .iter()
            .find(|(k, _)| *k == c.kind)
            .map_or(c.kind, |(_, w)| w);
        let text = c.text.strip_prefix(&format!("{k}: ")).unwrap_or(&c.text);
        md.push_str(&format!("{}. {k}: {text}\n", n + 1));
    }
    if !unlike.is_empty() {
        md.push_str("\n## Not copied as the wallet shows it\n\nStudio could not copy what these show: their words, or how often they repeat. Keep the original's words and repetition; the changes listed above still apply.\n\n");
        for part in &unlike {
            md.push_str(&format!("- {part}\n"));
        }
    }
    md.push_str("\n## To-do: added parts that need code\n\n");
    if d.gone_unknown {
        md.push_str("This copy was made before Studio kept which of its parts are live. Check each part listed above as deleted or hidden: if it follows the wallet, what stands in its place needs code.\n\n");
    }
    if d.todo.is_empty() {
        if !d.gone_unknown {
            md.push_str("None: nothing added to the copy needs code.\n\n");
        }
    } else {
        md.push_str("These parts are new: build them as new code, not as a change to the original's code.\n\n");
    }
    for (n, i) in d.todo.iter().enumerate() {
        let mut i = i.clone();
        i.funds |= is_funds;
        md.push_str(&item_md(n + 1, &i, &pics.next().unwrap_or_default()));
    }
    let notes: Vec<_> = ops::notes(p)
        .into_iter()
        .filter(|n| n.address.starts_with(&format!("{}#", file_of(&t, s))))
        .collect();
    if !notes.is_empty() {
        md.push_str("## Notes from the designer\n\n");
        for n in notes {
            md.push_str(&format!("- {} (`{}`)\n", n.text, n.address));
        }
        md.push('\n');
    }
    add_overrides(p, &mut md);
    let markdown = dir.join(file);
    std::fs::write(&markdown, md)?;
    Ok(Exported {
        dir,
        markdown,
        first,
        items: d.changes.len() + d.todo.len(),
        missing,
    })
}

fn file_of(t: &Tree, s: &Screen) -> String {
    yours_root(t, s).map(|r| r.1).unwrap_or_default()
}
