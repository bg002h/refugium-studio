//! Undo history: what each change made of every file it touched, kept in
//! `.studio/undo/` of the project (never committed).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::made;
use crate::project::{Project, Result, STUDIO_DIR, StudioError, err, link_in};
use crate::zones::Zone;

/// File contents before and after; `None` is "no such file".
pub type Files = BTreeMap<String, (Option<Vec<u8>>, Option<Vec<u8>>)>;

#[derive(Serialize, Deserialize)]
struct Meta {
    label: String,
    /// path, has a before, has an after
    files: Vec<(String, bool, bool)>,
    /// The entries of `made.json` the change set.
    #[serde(default)]
    made: made::Delta,
    /// The mode of each file the change removed, for Undo to give back.
    #[serde(default)]
    modes: Modes,
}

/// Paths, each with its mode.
pub type Modes = Vec<(String, u32)>;

/// The modes of the files of `files` that are about to be removed.
pub(crate) fn modes(p: &Project, files: &Files) -> Modes {
    use std::os::unix::fs::PermissionsExt as _;
    files
        .iter()
        .filter(|(_, (_, after))| after.is_none())
        .filter_map(|(path, _)| {
            let m = std::fs::symlink_metadata(p.path(path)).ok()?;
            Some((path.clone(), m.permissions().mode() & 0o777))
        })
        .collect()
}

/// One change that can be undone or redone.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub label: String,
    /// Already undone (it can be redone).
    pub undone: bool,
}

fn dir(p: &Project) -> PathBuf {
    p.path(STUDIO_DIR).join("undo")
}

/// Refuse when one of `rels`, paths from the project's root, goes through a
/// link: nothing is written through one, and none is taken away. A verb that
/// writes several files asks for all of them before it writes the first.
pub(crate) fn no_links<'a>(p: &Project, rels: impl IntoIterator<Item = &'a str>) -> Result<()> {
    for rel in rels {
        let Some(at) = link_in(p.root(), rel) else {
            continue;
        };
        let put = if at == rel && !p.path(rel).is_dir() {
            "a plain file"
        } else {
            "the folder itself"
        };
        return err(format!(
            "Nothing was changed: {at} is a link to another place, and Studio does not write through it. Put {put} there, then try again."
        ));
    }
    Ok(())
}

/// What Studio writes in its own folder.
const OWN: [&str; 12] = [
    ".studio/.gitignore",
    ".studio/overrides.json",
    ".studio/undo/reasons.new",
    ".studio/made.json",
    ".studio/undo/wish-ids",
    ".studio/wishes.json",
    ".studio/undo/lock",
    ".studio/undo/at",
    ".studio/undo/override-ids",
    ".studio/undo/check.sh",
    ".studio/undo/check-index",
    ".studio/undo/build-lock",
];

/// Held while a change is made, so the window and the command line take turns.
/// The thread that holds it may ask for it again: what a change does in several
/// steps is one turn.
pub struct Lock {
    _file: Option<std::fs::File>,
    dir: PathBuf,
    /// It is given back on the thread that took it.
    _here: std::marker::PhantomData<*const ()>,
}

thread_local! {
    /// The history folders this thread holds, one entry for each `Lock`.
    static HELD: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(vec![]) };
}

impl Drop for Lock {
    fn drop(&mut self) {
        HELD.with_borrow_mut(|h| {
            if let Some(i) = h.iter().rposition(|d| *d == self.dir) {
                h.remove(i);
            }
        });
    }
}

pub fn lock(p: &Project) -> Result<Lock> {
    Ok(turn(p, true)?.expect("waited for"))
}

/// The same, but `None` at once while another has the turn.
pub(crate) fn try_lock(p: &Project) -> Result<Option<Lock>> {
    turn(p, false)
}

fn turn(p: &Project, wait: bool) -> Result<Option<Lock>> {
    no_links(p, OWN)?;
    let d = dir(p);
    let held = |file| {
        HELD.with_borrow_mut(|h| h.push(d.clone()));
        Lock {
            _file: file,
            dir: d.clone(),
            _here: std::marker::PhantomData,
        }
    };
    if HELD.with_borrow(|h| h.contains(&d)) {
        return Ok(Some(held(None)));
    }
    std::fs::create_dir_all(&d)?;
    let ignore = p.path(STUDIO_DIR).join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "undo/\n.gitignore\n")?;
    }
    let f = std::fs::File::create(d.join("lock"))?;
    if wait {
        f.lock()?;
    } else {
        match f.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
    Ok(Some(held(Some(f))))
}

fn read_at(p: &Project) -> usize {
    std::fs::read_to_string(dir(p).join("at"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Written beside and renamed into place: a full disk leaves the old number.
fn set_at(p: &Project, at: usize) -> Result<()> {
    let new = dir(p).join("at.new");
    let _ = std::fs::remove_file(&new);
    let done = std::fs::write(&new, at.to_string())
        .and_then(|()| std::fs::rename(&new, dir(p).join("at")));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    Ok(done?)
}

fn count(p: &Project) -> usize {
    (0..)
        .take_while(|n| dir(p).join(format!("{n}/meta.json")).is_file())
        .count()
}

fn meta(p: &Project, n: usize) -> Result<Meta> {
    meta_in(&dir(p).join(n.to_string()))
}

fn meta_in(d: &Path) -> Result<Meta> {
    let s = std::fs::read_to_string(d.join("meta.json"))?;
    serde_json::from_str(&s).map_err(|e| StudioError(format!("The undo history is damaged: {e}")))
}

/// Every change in order.
pub fn entries(p: &Project) -> Vec<Entry> {
    let at = read_at(p);
    (0..count(p))
        .filter_map(|n| {
            Some(Entry {
                label: meta(p, n).ok()?.label,
                undone: n >= at,
            })
        })
        .collect()
}

/// A number that changes with every change, undo and redo.
pub fn stamp(p: &Project) -> String {
    let t = std::fs::metadata(dir(p).join("at"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{}:{t}", read_at(p))
}

/// Put `bytes` in one of Studio's own files, all or nothing: written `beside`
/// it and renamed into place, so a full disk or a stop in the middle leaves the
/// file as it was, and not half a file that nothing can read. The caller holds
/// the lock and has looked for links.
pub(crate) fn place(p: &Project, rel: &str, beside: &str, bytes: Option<&[u8]>) -> Result<()> {
    let Some(b) = bytes else {
        return put(p, rel, None);
    };
    let new = p.path(beside);
    let done = std::fs::write(&new, b).and_then(|()| std::fs::rename(&new, p.path(rel)));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    Ok(done?)
}

/// Put bytes in a file (in place: Slint's reload does not see a replaced
/// file), or remove it with the folder Studio made for it.
pub fn put(p: &Project, rel: &str, bytes: Option<&[u8]>) -> Result<()> {
    no_links(p, [rel])?;
    let path = p.path(rel);
    match bytes {
        Some(b) => {
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d)?;
            }
            if std::fs::read(&path).ok().as_deref() != Some(b) {
                std::fs::write(&path, b)?;
            }
        }
        None => {
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            let base = p.manifest();
            if let Some(d) = path.parent()
                && (d == p.path(&base.ui.art_dir)
                    || d == p.ui(&base.ui.yours_dir)
                    || d.file_name().is_some_and(|n| n == "copies"))
            {
                let _ = std::fs::remove_dir(d);
            }
        }
    }
    Ok(())
}

/// Remember a change that is already in the files.
pub fn record(
    p: &Project,
    label: &str,
    files: &Files,
    entries: &made::Delta,
    modes: Modes,
) -> Result<()> {
    let at = read_at(p);
    write_step(p, at, at + 1, |d| keep(d, label, files, entries, modes))
}

/// Write step `n` and make `at` the place in the history. The step `n` and those
/// after it give way to the new one; when it cannot be written they all stay, and
/// nothing of the new one does.
fn write_step(
    p: &Project,
    n: usize,
    at: usize,
    write: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let new = dir(p).join("next");
    let _ = std::fs::remove_dir_all(&new);
    let end = count(p).max(n + 1);
    let mut aside = vec![];
    let mut placed = false;
    let done = write(&new).and_then(|()| {
        for i in n..end {
            let d = dir(p).join(i.to_string());
            // Anything else in a step's place stops the write.
            if d.is_dir() {
                let old = dir(p).join(format!("{i}.old"));
                let _ = std::fs::remove_dir_all(&old);
                std::fs::rename(&d, &old)?;
                aside.push((old, d));
            }
        }
        std::fs::rename(&new, dir(p).join(n.to_string()))?;
        placed = true;
        set_at(p, at)
    });
    if done.is_ok() {
        for (old, _) in aside {
            let _ = std::fs::remove_dir_all(old);
        }
    } else {
        // A full disk has its room again for a caller that puts the files back.
        let _ = std::fs::remove_dir_all(&new);
        if placed {
            let _ = std::fs::remove_dir_all(dir(p).join(n.to_string()));
        }
        for (old, d) in aside {
            let _ = std::fs::rename(old, d);
        }
    }
    done
}

/// Write a step into its folder `d`.
fn keep(d: &Path, label: &str, files: &Files, entries: &made::Delta, modes: Modes) -> Result<()> {
    std::fs::create_dir_all(d)?;
    let mut m = Meta {
        label: label.into(),
        files: vec![],
        made: entries.clone(),
        modes,
    };
    for (i, (path, (b, a))) in files.iter().enumerate() {
        if let Some(b) = b {
            std::fs::write(d.join(format!("{i}.before")), b)?;
        }
        if let Some(a) = a {
            std::fs::write(d.join(format!("{i}.after")), a)?;
        }
        m.files.push((path.clone(), b.is_some(), a.is_some()));
    }
    let s = serde_json::to_string_pretty(&m).map_err(|e| StudioError(e.to_string()))?;
    Ok(std::fs::write(d.join("meta.json"), s)?)
}

/// The last change, when nothing is undone since.
pub fn last(p: &Project) -> Option<String> {
    let at = read_at(p);
    (at > 0 && at == count(p))
        .then(|| meta(p, at - 1).ok())
        .flatten()
        .map(|m| m.label)
}

/// Make a change that is already in the files part of the last one.
pub fn join(p: &Project, files: &Files, entries: &made::Delta) -> Result<()> {
    let at = read_at(p);
    let n = at
        .checked_sub(1)
        .ok_or_else(|| StudioError("There is no change to add to.".into()))?;
    no_links(p, [format!("{STUDIO_DIR}/undo/{n}/meta.json").as_str()])?;
    // Added to in a copy, which takes the step's place when it is whole. The
    // stamp changes with every change.
    write_step(p, n, at, |d| {
        std::fs::create_dir_all(d)?;
        for f in std::fs::read_dir(dir(p).join(n.to_string()))? {
            let f = f?;
            std::fs::copy(f.path(), d.join(f.file_name()))?;
        }
        add_to(d, files, entries)
    })
}

/// How many changes are made (and not undone).
pub fn at(p: &Project) -> usize {
    read_at(p)
}

/// The files the last change touched: path, and whether it was there before.
pub fn last_files(p: &Project) -> Vec<(String, bool)> {
    let at = read_at(p);
    at.checked_sub(1)
        .and_then(|n| meta(p, n).ok())
        .map(|m| m.files.into_iter().map(|(f, b, _)| (f, b)).collect())
        .unwrap_or_default()
}

/// Every file of `files` that the last change wrote is still as it left it.
pub fn as_left(p: &Project, files: &Files) -> bool {
    let Some(n) = read_at(p).checked_sub(1) else {
        return false;
    };
    let Ok(m) = meta(p, n) else { return false };
    files.iter().all(|(path, (b, _))| {
        path.starts_with(STUDIO_DIR)
            || (m.files.iter().position(|f| f.0 == *path)).is_none_or(|i| {
                let after = dir(p).join(n.to_string()).join(format!("{i}.after"));
                std::fs::read(after).ok() == *b
            })
    })
}

/// Where the last change keeps a file as it was before it.
pub fn before_last(p: &Project, path: &str) -> Option<PathBuf> {
    let n = read_at(p).checked_sub(1)?;
    let i = meta(p, n)
        .ok()?
        .files
        .iter()
        .position(|f| f.0 == path && f.1)?;
    Some(dir(p).join(n.to_string()).join(format!("{i}.before")))
}

/// Fold the last change into the one before it: one undo step, with the
/// later change's words.
pub fn merge_last(p: &Project) -> Result<()> {
    let _l = lock(p)?;
    let at = read_at(p);
    if at < 2 || at != count(p) {
        return err("There are no two changes to make one.");
    }
    let last = meta(p, at - 1)?;
    let d = dir(p).join((at - 1).to_string());
    let mut files = Files::new();
    for (i, (path, has_b, has_a)) in last.files.iter().enumerate() {
        let side = |has: bool, s: &str| -> Result<Option<Vec<u8>>> {
            Ok(if has {
                Some(std::fs::read(d.join(format!("{i}.{s}")))?)
            } else {
                None
            })
        };
        files.insert(
            path.clone(),
            (side(*has_b, "before")?, side(*has_a, "after")?),
        );
    }
    join_into(p, at - 2, &files, &last.made)?;
    let mut m = meta(p, at - 2)?;
    m.label = last.label;
    m.modes.extend(last.modes);
    let s = serde_json::to_string_pretty(&m).map_err(|e| StudioError(e.to_string()))?;
    std::fs::write(dir(p).join((at - 2).to_string()).join("meta.json"), s)?;
    std::fs::remove_dir_all(&d)?;
    set_at(p, at - 1)
}

/// Take the last change back and forget it: it cannot be redone.
pub fn forget_last(p: &Project) -> Result<()> {
    undo(p)?;
    let _l = lock(p)?;
    let at = read_at(p);
    for n in at..count(p) {
        std::fs::remove_dir_all(dir(p).join(n.to_string()))?;
    }
    set_at(p, at)
}

fn join_into(p: &Project, n: usize, files: &Files, entries: &made::Delta) -> Result<()> {
    no_links(p, [format!("{STUDIO_DIR}/undo/{n}/meta.json").as_str()])?;
    add_to(&dir(p).join(n.to_string()), files, entries)
}

/// Add a change to the step whose folder is `d`.
fn add_to(d: &Path, files: &Files, entries: &made::Delta) -> Result<()> {
    let mut m = meta_in(d)?;
    for (path, (b, a)) in files {
        let i = match m.files.iter().position(|f| f.0 == *path) {
            Some(i) => i,
            None => {
                let i = m.files.len();
                if let Some(b) = b {
                    std::fs::write(d.join(format!("{i}.before")), b)?;
                }
                m.files.push((path.clone(), b.is_some(), false));
                i
            }
        };
        m.files[i].2 = a.is_some();
        if let Some(a) = a {
            std::fs::write(d.join(format!("{i}.after")), a)?;
        }
    }
    for (path, before, after) in entries {
        match m.made.iter_mut().find(|e| e.0 == *path) {
            Some(e) => e.2.clone_from(after),
            None => m.made.push((path.clone(), before.clone(), after.clone())),
        }
    }
    let s = serde_json::to_string_pretty(&m).map_err(|e| StudioError(e.to_string()))?;
    std::fs::write(d.join("meta.json"), s)?;
    Ok(())
}

/// Files as they were before a change, with the modes of those it removed.
pub(crate) fn put_back(p: &Project, files: &Files, modes: &Modes) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    for (path, (before, after)) in files {
        put(p, path, before.as_deref())?;
        if after.is_none()
            && let Some((_, mode)) = modes.iter().find(|m| m.0 == *path)
        {
            std::fs::set_permissions(p.path(path), std::fs::Permissions::from_mode(*mode))?;
        }
    }
    Ok(())
}

/// `files` and the two records a change writes beside them, as they are now.
pub(crate) fn with_own(p: &Project, files: &Files) -> Files {
    let mut was = files.clone();
    let ids = crate::overrides::counter(p);
    let ids = ids.strip_prefix(p.root()).unwrap_or(&ids);
    let own = [crate::made::path(), ids.to_string_lossy().into_owned()];
    for path in own {
        let now = std::fs::read(p.path(&path)).ok();
        was.entry(path).or_insert_with(|| (now.clone(), now));
    }
    was
}

/// Run `write`, which writes a change and keeps its Undo step: the change is
/// made with the step, or not at all. `was` holds every file it may write, as it
/// is before and as it is to be; when `write` fails each is put back, and what
/// cannot be is named.
pub(crate) fn all_or_nothing<T>(
    p: &Project,
    label: &str,
    was: &Files,
    modes: &Modes,
    write: impl FnOnce() -> Result<T>,
) -> Result<T> {
    write().or_else(|why| {
        let label = label.trim_end_matches('.');
        let stand: Vec<&str> = (was.iter())
            .filter(|(path, change)| {
                let one = Files::from([((*path).clone(), (*change).clone())]);
                let failed = put_back(p, &one, modes).is_err();
                match &change.0 {
                    // A removed file that lost its mode is not as it was.
                    Some(b) => {
                        std::fs::read(p.path(path)).ok().as_ref() != Some(b)
                            || failed && change.1.is_none()
                    }
                    None => p.path(path).is_file(),
                }
            })
            .map(|(path, _)| path.as_str())
            .collect();
        err(if stand.is_empty() {
            format!(
                "Not made: “{label}”. Studio could not write it with its Undo step, so every file is as it was before. ({why})"
            )
        } else {
            format!(
                "“{label}” is half done: Studio could not write it with its Undo step ({why}), and could not put these files back, which stand changed with no Undo: {}.",
                stand.join(", ")
            )
        })
    })
}

/// What the next undo (`back`) or redo changes, from what it is to what it is
/// to be; `None` when there is none, or its history cannot be read.
pub(crate) fn next(p: &Project, back: bool) -> Option<Files> {
    let at = read_at(p);
    let n = if back { at.checked_sub(1)? } else { at };
    let m = meta(p, n).ok()?;
    let d = dir(p).join(n.to_string());
    let mut out = Files::new();
    for (i, (path, has_b, has_a)) in m.files.iter().enumerate() {
        let side = |has: bool, s: &str| has.then(|| std::fs::read(d.join(format!("{i}.{s}"))).ok());
        let before = side(*has_b, "before").flatten();
        let after = side(*has_a, "after").flatten();
        let change = if back {
            (after, before)
        } else {
            (before, after)
        };
        out.insert(path.clone(), change);
    }
    Some(out)
}

/// Give one of Studio's own files other bytes than the history has for it here,
/// so that the steps on both sides still start from what is there.
pub(crate) fn settle(p: &Project, path: &str, bytes: &[u8]) -> Result<()> {
    let _l = lock(p)?;
    // First, so that the history is as it was when the file cannot be written.
    put(p, path, Some(bytes))?;
    let at = read_at(p);
    let set = |n: usize, side: &str| -> Result<bool> {
        let mut m = meta(p, n)?;
        let Some(i) = m.files.iter().position(|f| f.0 == path) else {
            return Ok(false);
        };
        let d = dir(p).join(n.to_string());
        std::fs::write(d.join(format!("{i}.{side}")), bytes)?;
        if side == "after" {
            m.files[i].2 = true;
        } else {
            m.files[i].1 = true;
        }
        let s = serde_json::to_string_pretty(&m).map_err(|e| StudioError(e.to_string()))?;
        std::fs::write(d.join("meta.json"), s)?;
        Ok(true)
    };
    for n in (0..at).rev() {
        if set(n, "after")? {
            break;
        }
    }
    for n in at..count(p) {
        if set(n, "before")? {
            break;
        }
    }
    Ok(())
}

/// What an undo or redo did.
pub struct Stepped {
    pub label: String,
    pub files: Vec<String>,
}

/// Make step `n` again, or with `back` take it back, and move the place in the
/// history with it: all of it, or nothing.
fn step(p: &Project, n: usize, back: bool) -> Result<Stepped> {
    let m = meta(p, n)?;
    let d = dir(p).join(n.to_string());
    let mut plan = vec![];
    let mut files = Files::new();
    // Every path the step writes, before the first is.
    let record = made::path();
    let entries = (!m.made.is_empty()).then_some(record.as_str());
    no_links(p, m.files.iter().map(|f| f.0.as_str()).chain(entries))?;
    for (i, (path, has_b, has_a)) in m.files.iter().enumerate() {
        let side = |has: bool, s: &str| -> Result<Option<Vec<u8>>> {
            Ok(if has {
                Some(std::fs::read(d.join(format!("{i}.{s}")))?)
            } else {
                None
            })
        };
        let (before, after) = (side(*has_b, "before")?, side(*has_a, "after")?);
        let (from, to) = if back {
            (after, before)
        } else {
            (before, after)
        };
        // The core is put back by `revert-path` only, never by going back
        // over it.
        if !p.look_only()
            && !path.starts_with(".studio/")
            && p.manifest().zone_of(path) == Zone::Core
        {
            return err(format!(
                "{path} is in the wallet's core, so “{}” can't be {}. Nothing was changed.",
                m.label,
                if back { "undone" } else { "redone" }
            ));
        }
        if std::fs::read(p.path(path)).ok() != from {
            return err(format!(
                "{path} was changed outside Studio since, so “{}” can't be {}. Nothing was changed.",
                m.label,
                if back { "undone" } else { "redone" }
            ));
        }
        // A file that comes back gets the mode it had.
        let mode = (from.is_none())
            .then(|| m.modes.iter().find(|x| x.0 == *path).map(|x| x.1))
            .flatten();
        files.insert(path.clone(), (from, to.clone()));
        plan.push((path.clone(), to, mode));
    }
    let label = format!("{}: {}", if back { "Undo" } else { "Redo" }, m.label);
    let removed = modes(p, &files);
    all_or_nothing(p, &label, &with_own(p, &files), &removed, || {
        for (path, to, mode) in &plan {
            put(p, path, to.as_deref())?;
            if let Some(mode) = mode.filter(|_| to.is_some()) {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(p.path(path), std::fs::Permissions::from_mode(mode))?;
            }
        }
        made::apply(p, &m.made, back)?;
        set_at(p, if back { n } else { n + 1 })
    })?;
    Ok(Stepped {
        label: m.label,
        files: plan.into_iter().map(|(p, ..)| p).collect(),
    })
}

/// Take the last change back.
pub fn undo(p: &Project) -> Result<Stepped> {
    let _l = lock(p)?;
    let at = read_at(p);
    if at == 0 {
        return err("There is nothing to undo.");
    }
    step(p, at - 1, true)
}

/// Make the last undone change again.
pub fn redo(p: &Project) -> Result<Stepped> {
    let _l = lock(p)?;
    let at = read_at(p);
    if at >= count(p) {
        return err("There is nothing to redo.");
    }
    step(p, at, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What cannot be put back is named, and "Not made" is not said.
    #[test]
    fn what_cannot_be_put_back_is_named() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = here.join("../target/tmp/unit-half-done");
        let _ = std::fs::remove_dir_all(&root);
        let rules = root.join(crate::zones::FILE);
        std::fs::create_dir_all(rules.parent().unwrap()).unwrap();
        std::fs::copy(here.join("../..").join(crate::zones::FILE), rules).unwrap();
        for f in ["stays", "goes-back"] {
            std::fs::write(root.join(f), "old").unwrap();
        }
        let rules = std::fs::read(root.join(crate::zones::FILE)).unwrap();
        let manifest = crate::zones::Manifest::parse(&rules).unwrap();
        let entry = root.join(manifest.ui_rel(&manifest.ui.entry));
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(entry, "").unwrap();
        let p = Project::open(&root).unwrap();
        let change = (Some(b"old".to_vec()), Some(b"new".to_vec()));
        let was = Files::from([
            ("goes-back".to_owned(), change.clone()),
            ("stays".to_owned(), change),
        ]);
        let said = all_or_nothing(&p, "Changed two.", &was, &vec![], || {
            std::fs::write(root.join("goes-back"), "new")?;
            // A folder in its place: the old bytes cannot be written back.
            std::fs::remove_file(root.join("stays"))?;
            std::fs::create_dir(root.join("stays"))?;
            err::<()>("the disk is full")
        })
        .unwrap_err()
        .0;
        assert_eq!(
            said,
            "“Changed two” is half done: Studio could not write it with its Undo step (the disk is full), and could not put these files back, which stand changed with no Undo: stays."
        );
        assert_eq!(
            std::fs::read_to_string(root.join("goes-back")).unwrap(),
            "old"
        );
    }
}
