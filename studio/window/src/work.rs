//! Work on the source, away from the window's own thread.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Sender, channel};

use studio_engine::flags::{Flag, Note, Shown};
use studio_engine::ops::{self, Hidden, Info, Made};
use studio_engine::reach::{self, Reach};
use studio_engine::rust_text::RustIndex;
use studio_engine::screens::{self, Screen};
use studio_engine::seen::Seen;
use studio_engine::slint_tree::Tree;
use studio_engine::versions::{self, Version};
use studio_engine::{Project, Result, journal, wishes, yours};

use crate::Ui;

/// What a job gives back: run on the window's thread.
pub type Done = Box<dyn FnOnce(&mut Ui) + Send>;
type Task = Box<dyn FnOnce(&Project, &mut Cache) -> Done + Send>;

pub struct Job {
    pub run: Task,
    pub failed: Done,
}

/// Only the work off the window thread is caught. Drop the task on unwind,
/// discard any cache it used and let the window release that task's controls.
pub fn attempt<T>(task: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(task)).ok()
}

/// Work that runs independently of the source queue. A thread that could
/// not start has the same answer for the window as one that stopped early.
pub fn spawn(
    failed: impl FnOnce(&mut Ui) + Clone + Send + 'static,
    task: impl FnOnce() + Send + 'static,
) {
    let stopped = failed.clone();
    let started = std::thread::Builder::new().spawn(move || {
        if attempt(task).is_none() {
            crate::later(stopped);
        }
    });
    if started.is_err() {
        crate::later(failed);
    }
}

pub fn start(p: Project) -> Sender<Job> {
    let (tx, rx) = channel::<Job>();
    // If the thread cannot start, the receiver drops and each send reports it.
    let _ = std::thread::Builder::new().spawn(move || {
        let mut c = Cache::default();
        while let Ok(Job { run, failed }) = rx.recv() {
            let done = attempt(|| run(&p, &mut c)).unwrap_or_else(|| {
                c = Cache::default();
                failed
            });
            crate::later(done);
        }
    });
    tx
}

/// The source, read once per change.
#[derive(Default)]
pub struct Cache {
    seen: Seen,
    tree: Option<Tree>,
    ix: Option<RustIndex>,
}

impl Cache {
    fn fresh(&mut self, p: &Project) -> Result<(&Tree, &RustIndex)> {
        let now = Seen::of(p)?;
        if self.tree.is_none() || self.ix.is_none() || now != self.seen {
            self.tree = Some(Tree::load(p)?);
            self.ix = Some(RustIndex::load(p)?);
            self.seen = now;
        }
        match (&self.tree, &self.ix) {
            (Some(t), Some(i)) => Ok((t, i)),
            _ => studio_engine::err("The source could not be read."),
        }
    }

    pub fn tree(&mut self, p: &Project) -> Result<&Tree> {
        self.fresh(p).map(|x| x.0)
    }

    pub fn info(
        &mut self,
        p: &Project,
        a: &str,
        shown: &[Shown],
        others: &[String],
        gone: &[String],
    ) -> Result<Info> {
        let (t, i) = self.fresh(p)?;
        ops::inspect_now(p, t, i, a, shown, others, gone)
    }
}

pub struct Lists {
    pub screens: Vec<Screen>,
    pub ways: Vec<Reach>,
    pub flags: Vec<Flag>,
    pub notes: Vec<Note>,
    pub hidden: Vec<Hidden>,
    pub edits: Vec<Made>,
    pub journal: Vec<journal::Entry>,
    pub versions: Vec<Version>,
    /// Whether the design was tried in a build, and Review's line about it.
    pub tried: (bool, String),
    /// Address to title, for the notes.
    pub titles: HashMap<String, String>,
    /// The screens that can be put in the app's own screens.
    pub promotable: HashSet<String>,
    /// The wishes, or why they cannot be read: never "none" in that case.
    pub wishes: std::result::Result<Vec<wishes::Row>, String>,
    /// The screens a wish for the whole of which shows on a funds screen.
    pub wish_funds: HashSet<String>,
}

impl Lists {
    pub fn read(p: &Project, c: &mut Cache) -> Result<Lists> {
        let t = c.tree(p)?;
        let notes = ops::notes(p);
        let screens = screens::list(p, t)?;
        Ok(Lists {
            promotable: screens
                .iter()
                .filter(|s| yours::can_promote(t, s))
                .map(|s| s.id.clone())
                .collect(),
            wishes: wishes::list(p).map_err(|e| e.0),
            wish_funds: screens
                .iter()
                .filter(|s| wishes::on_funds(t, &screens, &s.address))
                .map(|s| s.id.clone())
                .collect(),
            screens,
            ways: reach::reach(p, t)?,
            // Named with the words the parts have now.
            flags: ops::flags(p)
                .into_iter()
                .map(|mut f| {
                    f.text = studio_engine::export::flag_now(t, &f);
                    f
                })
                .collect(),
            hidden: ops::hidden_in(p, t),
            edits: ops::edits(p),
            journal: journal::entries(p),
            versions: versions::list(p)?,
            tried: studio_engine::export::review_line(p),
            titles: notes
                .iter()
                .filter_map(|n| {
                    let e = t.find(&n.address).ok()?;
                    Some((
                        n.address.clone(),
                        format!("{} ({})", ops::title(t, e), n.address),
                    ))
                })
                .collect(),
            notes,
        })
    }
}

/// The screen a part is on: the one that shows now when it can be that one.
pub fn screen_of(t: &Tree, all: &[Screen], cur: &str, address: &str) -> Result<Option<String>> {
    let at: HashMap<usize, Vec<&Screen>> = all.iter().fold(HashMap::new(), |mut m, s| {
        if let Ok(e) = t.find(&s.address) {
            m.entry(e).or_insert_with(Vec::new).push(s);
            // The part's own inside.
            if let Some(c) = t.comp_of(e) {
                m.entry(t.comps[c].root).or_default().push(s);
            }
        }
        m
    });
    let mut found: Vec<&Screen> = vec![];
    let mut seen = HashSet::new();
    let mut todo = std::collections::VecDeque::from([t.find(address)?]);
    while let Some(mut e) = todo.pop_front() {
        loop {
            if !seen.insert(e) {
                break;
            }
            if let Some(s) = at.get(&e) {
                found.extend(s);
                break;
            }
            match t.elems[e].parent {
                Some(p) => e = p,
                None => {
                    todo.extend(t.uses(t.elems[e].comp));
                    break;
                }
            }
        }
    }
    Ok(found
        .iter()
        .find(|s| s.id == cur)
        .or_else(|| found.first())
        .map(|s| s.id.clone()))
}
