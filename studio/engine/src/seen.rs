//! A cheap mark of the source, so the window sees when it changes.

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::project::{Project, Result, StudioError};

/// Newest change, number and size of the files of a part of the source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark(u128, u64, u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub ui: Mark,
    pub rust: Mark,
}

fn mark(d: &Path, m: &mut Mark) -> std::io::Result<()> {
    for e in std::fs::read_dir(d)? {
        let e = e?;
        let i = e.metadata()?;
        if i.is_dir() {
            mark(&e.path(), m)?;
            continue;
        }
        let t = i
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        m.0 = m.0.max(t);
        m.1 += 1;
        m.2 += i.len();
    }
    Ok(())
}

impl Seen {
    /// The marks of `ui.dir` and of every directory of `words.dirs`. One that
    /// cannot be read is an error, never an empty mark.
    pub fn of(p: &Project) -> Result<Seen> {
        let read = |rel: &str, m: &mut Mark| {
            mark(&p.path(rel), m).map_err(|e| StudioError(format!("{rel} could not be read: {e}")))
        };
        let base = p.manifest();
        let mut s = Seen::default();
        read(&base.ui.dir, &mut s.ui)?;
        for d in &base.words.dirs {
            read(d, &mut s.rust)?;
        }
        Ok(s)
    }
}
