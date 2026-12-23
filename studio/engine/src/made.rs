//! `.studio/made.json`: what Studio itself last made of each file it wrote,
//! as a hash or the word `deleted`. A file of the free zone that differs from
//! its entry was changed outside Studio (SP-3.3).

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::project::{Project, Result, STUDIO_DIR, StudioError};

pub type Made = BTreeMap<String, String>;

/// Entries that changed: path, the entry before and the entry after.
pub type Delta = Vec<(String, Option<String>, Option<String>)>;

pub fn path() -> String {
    format!("{STUDIO_DIR}/made.json")
}

/// The entry of a file that holds `bytes`.
pub(crate) fn value(bytes: Option<&[u8]>) -> String {
    bytes.map_or_else(
        || "deleted".into(),
        |b| {
            Sha256::digest(b)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        },
    )
}

/// The entries; none when the file is missing or cannot be read
/// (`overrides::readable` is what refuses then).
pub(crate) fn read(p: &Project) -> Made {
    std::fs::read_to_string(p.path(&path()))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn write(p: &Project, m: &Made) -> Result<()> {
    crate::journal::no_links(p, [path().as_str()])?;
    let f = p.path(&path());
    if m.is_empty() {
        if f.exists() {
            std::fs::remove_file(&f)?;
        }
        return Ok(());
    }
    let mut s = serde_json::to_string_pretty(m).map_err(|e| StudioError(e.to_string()))?;
    s.push('\n');
    std::fs::create_dir_all(p.path(STUDIO_DIR))?;
    std::fs::write(&f, s)?;
    Ok(())
}

/// Set the entries of `delta` to their side after, or with `back` before.
/// No other entry is touched.
pub(crate) fn apply(p: &Project, delta: &Delta, back: bool) -> Result<()> {
    if delta.is_empty() {
        return Ok(());
    }
    let mut m = read(p);
    for (file, before, after) in delta {
        match if back { before } else { after } {
            Some(v) => m.insert(file.clone(), v.clone()),
            None => m.remove(file),
        };
    }
    write(p, &m)
}

/// The entries that differ between two readings of the file.
pub(crate) fn between(before: &Made, after: &Made) -> Delta {
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|k| (k.clone(), before.get(k).cloned(), after.get(k).cloned()))
        .collect()
}
