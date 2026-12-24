//! Undo history: what each change made of every file it touched, kept in
//! `.studio/undo/` of the project (never committed).

use std::collections::BTreeMap;
use std::path::PathBuf;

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
const OWN: [&str; 7] = [
    ".studio/.gitignore",
    ".studio/undo/lock",
    ".studio/undo/at",
    ".studio/undo/override-ids",
    ".studio/undo/check.sh",
    ".studio/undo/check-index",
    ".studio/undo/build-lock",
];

/// Held while a change is made, so the window and the command line take turns.
pub struct Lock(#[allow(dead_code)] std::fs::File);

pub fn lock(p: &Project) -> Result<Lock> {
    no_links(p, OWN)?;
    let d = dir(p);
    std::fs::create_dir_all(&d)?;
    let ignore = p.path(STUDIO_DIR).join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "undo/\n.gitignore\n")?;
    }
    let f = std::fs::File::create(d.join("lock"))?;
    f.lock()?;
    Ok(Lock(f))
}

fn read_at(p: &Project) -> usize {
    std::fs::read_to_string(dir(p).join("at"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn set_at(p: &Project, at: usize) -> Result<()> {
    Ok(std::fs::write(dir(p).join("at"), at.to_string())?)
}

fn count(p: &Project) -> usize {
    (0..)
        .take_while(|n| dir(p).join(format!("{n}/meta.json")).is_file())
        .count()
}

fn meta(p: &Project, n: usize) -> Result<Meta> {
    let s = std::fs::read_to_string(dir(p).join(format!("{n}/meta.json")))?;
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
    for n in at..count(p) {
        std::fs::remove_dir_all(dir(p).join(n.to_string()))?;
    }
    let d = dir(p).join(at.to_string());
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d)?;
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
    std::fs::write(d.join("meta.json"), s)?;
    set_at(p, at + 1)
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
    join_into(p, n, files, entries)?;
    // The stamp changes with every change.
    set_at(p, at)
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
    let mut m = meta(p, n)?;
    let d = dir(p).join(n.to_string());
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
    put(p, path, Some(bytes))
}

/// What an undo or redo did.
pub struct Stepped {
    pub label: String,
    pub files: Vec<String>,
}

fn step(p: &Project, n: usize, back: bool) -> Result<Stepped> {
    let m = meta(p, n)?;
    let d = dir(p).join(n.to_string());
    let mut plan = vec![];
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
        plan.push((path.clone(), to, mode));
    }
    for (path, to, mode) in &plan {
        put(p, path, to.as_deref())?;
        if let Some(mode) = mode.filter(|_| to.is_some()) {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(p.path(path), std::fs::Permissions::from_mode(mode))?;
        }
    }
    made::apply(p, &m.made, back)?;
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
    let s = step(p, at - 1, true)?;
    set_at(p, at - 1)?;
    Ok(s)
}

/// Make the last undone change again.
pub fn redo(p: &Project) -> Result<Stepped> {
    let _l = lock(p)?;
    let at = read_at(p);
    if at >= count(p) {
        return err("There is nothing to redo.");
    }
    let s = step(p, at, false)?;
    set_at(p, at + 1)?;
    Ok(s)
}
