//! A Studio project: one git worktree of the wallet, edited in place.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::may::Verdict;
use crate::overrides::{Asked, Override, Via};
use crate::who::{How, Kind, Who};
use crate::zones::{self, Finding, Manifest};

/// A plain-words failure. Nothing was changed when an operation returns one.
#[derive(Clone, Debug)]
pub struct StudioError(pub String);

impl std::fmt::Display for StudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for StudioError {}

pub type Result<T> = std::result::Result<T, StudioError>;

/// Shorthand for a plain-words failure.
pub fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(StudioError(m.into()))
}

impl From<std::io::Error> for StudioError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind;
        // The two a person can mend say what to do (T-92, T-93).
        let why = match e.kind() {
            ErrorKind::InvalidFilename => "the name is too long. Use a shorter name.".to_owned(),
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                "the disk is full. Free some space, then try again.".to_owned()
            }
            _ => e.to_string(),
        };
        StudioError(format!("A file could not be read or written: {why}"))
    }
}

/// Studio's own folder in the project (notes, flags, versions, undo history).
pub const STUDIO_DIR: &str = ".studio";

/// Said of a folder that has no base commit to read the manifest from.
pub const NOT_A_PROJECT: &str = "This folder is not a Studio project: it has no base commit.";

/// Said of a project from before the split, which Studio only shows (E-4).
pub const OLD_SOURCE: &str = "This project was made from wallet source older than the zone map. \
    Studio can show it but not change or build it. Make a new project to carry on; this one and \
    its versions stay as they are.";

/// The first part of `rel`, from `root` down, that is a link.
pub(crate) fn link_in(root: &Path, rel: &str) -> Option<String> {
    let mut at = root.to_path_buf();
    let mut seen = String::new();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        at.push(part);
        if !seen.is_empty() {
            seen.push('/');
        }
        seen.push_str(part);
        if at.is_symlink() {
            return Some(seen);
        }
    }
    None
}

/// An opened project.
#[derive(Clone, Debug)]
pub struct Project {
    root: PathBuf,
    manifest: Arc<Manifest>,
    base: Option<String>,
    look_only: bool,
    /// The reason typed for the edit being made.
    given: Option<Override>,
    pub(crate) promotion: Option<String>,
    pub(crate) preview_target: Option<PathBuf>,
    /// The exit code of the refusal of the last edit; 0 when it was none.
    refusal: Arc<AtomicU8>,
    /// What the last refusal for want of a reason was about: for the dialog.
    asked: Arc<Mutex<Option<Asked>>>,
    /// What the dialog of the last edit says it will do.
    will: Arc<Mutex<Option<String>>>,
    /// Another write of the same edit follows.
    part: bool,
    /// What earlier writes of the same edit found.
    taken: Vec<Finding>,
    /// Shown in the window, where there are no commands to type.
    window: bool,
    /// The files of the base commit that list the screens, when they are read
    /// in place of those on disk.
    snapshot: Option<Arc<BTreeMap<String, String>>>,
    /// The answer of [`Project::classified`], once asked.
    classified: Arc<OnceLock<Result<()>>>,
    /// The last edit's sentence for what it takes out of sight.
    loss: Arc<Mutex<Option<String>>>,
    /// Every edit is looked at as it is drawn.
    draws: bool,
    /// Set on the copy `may` asks: an edit stops before its first write and
    /// leaves here what it would say.
    judging: Option<Arc<Mutex<Option<Verdict>>>>,
    /// No compile check after an edit: see [`Project::unchecked`].
    unchecked: bool,
    /// Who is working; empty until somebody said. Shared by every copy of
    /// the project, so that the window's answer reaches its worker too.
    who: Arc<OnceLock<Who>>,
}

/// What a project nobody said anything about is worked on by.
static NOBODY: Who = Who {
    kind: Kind::Unknown,
    name: String::new(),
    how: How::NotSaid,
};

/// Set for the tests of everything else, which edit projects that hold no app
/// to draw them. `scripts/studio.sh` takes it out of the environment.
pub const NOT_DRAWN: &str = "STUDIO_NOT_DRAWN";

/// `s` as one word of a shell command.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A path as a command prints it: quoted when it needs to be.
pub(crate) fn word(s: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./-".contains(c);
    if !s.is_empty() && s.chars().all(plain) {
        s.to_owned()
    } else {
        quoted(s)
    }
}

/// Run git in `dir`; how it ended.
pub(crate) fn run_git(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        // A replace ref does not change what a commit holds.
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .output()
        .map_err(|e| StudioError(format!("git could not be started: {e}")))
}

/// Run git in `dir`; stdout on success, stderr as the message else.
pub(crate) fn git_in(dir: &Path, args: &[&str]) -> Result<String> {
    let out = run_git(dir, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        err(format!(
            "git {} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The bytes of a file of a commit; `None` when the commit has no such file.
pub(crate) fn file_at(dir: &Path, commit: &str, file: &str) -> Result<Option<Vec<u8>>> {
    // A folder is not a file: a link or a file can stand where one was.
    let entry = git_in(dir, &["ls-tree", commit, "--", file])?;
    if entry.is_empty() || entry.starts_with("040000 ") {
        return Ok(None);
    }
    let o = run_git(dir, &["cat-file", "blob", &format!("{commit}:{file}")])?;
    if !o.status.success() {
        return err(format!("git cat-file failed: {commit}:{file}"));
    }
    Ok(Some(o.stdout))
}

/// The texts of `files`, all of them files of `commit`, through one git.
fn texts_at(dir: &Path, commit: &str, files: &[&str]) -> Result<BTreeMap<String, String>> {
    let mut git = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["cat-file", "--batch", "-z"])
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| StudioError(format!("git could not be started: {e}")))?;
    let asked: String = files.iter().map(|f| format!("{commit}:{f}\0")).collect();
    let stdin = git.stdin.take();
    // Written from a thread of its own: git answers while it is still asked.
    let writer = std::thread::spawn(move || stdin.map(|mut i| i.write_all(asked.as_bytes())));
    let out = git.wait_with_output()?;
    let _ = writer.join();
    let failed = || StudioError(format!("git cat-file failed: {commit}"));
    if !out.status.success() {
        return Err(failed());
    }
    let mut rest = &out.stdout[..];
    let mut texts = BTreeMap::new();
    for f in files {
        // `<id> blob <size>`, then the bytes and a line end.
        let at = rest.iter().position(|&b| b == b'\n').ok_or_else(failed)?;
        let size: usize = std::str::from_utf8(&rest[..at])
            .ok()
            .and_then(|h| h.rsplit(' ').next()?.parse().ok())
            .ok_or_else(failed)?;
        let body = rest.get(at + 1..at + 1 + size).ok_or_else(failed)?;
        texts.insert((*f).to_owned(), String::from_utf8_lossy(body).into_owned());
        rest = rest.get(at + 2 + size..).ok_or_else(failed)?;
    }
    Ok(texts)
}

/// The commit a ref names; `None` when there is no such ref.
pub(crate) fn commit_at(dir: &Path, name: &str) -> Result<Option<String>> {
    // A full ref is that ref only: `rev-parse` would also take a branch or a
    // tag of the same name.
    if name.starts_with("refs/")
        && run_git(dir, &["show-ref", "--verify", "-q", name])?
            .status
            .code()
            == Some(1)
    {
        return Ok(None);
    }
    let o = run_git(dir, &["rev-parse", "-q", "--verify", name])?;
    match o.status.code() {
        Some(0) => {
            let commit = git_in(
                dir,
                &["rev-parse", "--verify", &format!("{name}^{{commit}}")],
            )?;
            Ok(Some(commit.trim().to_owned()))
        }
        Some(1) => Ok(None),
        _ => err(format!("git rev-parse failed: {name}")),
    }
}

/// The project's base commit: its base ref, or for a project made before the
/// split its Original.
fn base_of(root: &Path) -> Result<String> {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let slug = crate::art::slug(&name);
    for r in [
        format!("refs/studio-base/{slug}"),
        format!("refs/studio/{slug}/Original"),
    ] {
        match commit_at(root, &r) {
            Ok(Some(c)) => return Ok(c),
            Ok(None) => {}
            Err(_) => break,
        }
    }
    err(NOT_A_PROJECT)
}

impl Project {
    /// Open the project whose root folder is `root`.
    pub fn open(root: &Path) -> Result<Project> {
        let root = canonical(root)?;
        // Only a folder with no `.git` of its own is read from the disk.
        let base = match root.join(".git").try_exists() {
            Ok(false) => None,
            _ => Some(base_of(&root)?),
        };
        let p = Project::read_at(root, base)?;
        crate::promotion::on_open(&p)?;
        Ok(p)
    }

    /// Open a copy of a project (the folder a version is built in) under that
    /// project's base commit.
    pub(crate) fn open_copy(root: &Path, of: &Project) -> Result<Project> {
        Project::read_at(canonical(root)?, of.base.clone())
    }

    /// The manifest is read from the base commit, never from the working tree.
    fn read_at(root: PathBuf, base: Option<String>) -> Result<Project> {
        let not_a_copy = || {
            StudioError(format!(
                "{} is not a copy of the wallet source",
                root.display()
            ))
        };
        let mut look_only = false;
        let manifest = match &base {
            Some(commit) => {
                match file_at(&root, commit, zones::FILE)
                    .map_err(|_| StudioError(NOT_A_PROJECT.into()))?
                {
                    Some(b) => Manifest::parse(&b)?,
                    None => {
                        look_only = true;
                        Manifest::parse(zones::OLD_BASE.as_bytes())?
                    }
                }
            }
            None => match std::fs::read(root.join(zones::FILE)) {
                Ok(b) => Manifest::parse(&b)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(not_a_copy()),
                Err(e) => return err(format!("{} could not be read: {e}", zones::FILE)),
            },
        };
        if !root.join(manifest.ui_rel(&manifest.ui.entry)).is_file() {
            return Err(not_a_copy());
        }
        Ok(Project {
            root,
            manifest: Arc::new(manifest),
            base,
            look_only,
            given: None,
            promotion: None,
            preview_target: None,
            refusal: Arc::default(),
            asked: Arc::default(),
            will: Arc::default(),
            part: false,
            taken: vec![],
            window: false,
            snapshot: None,
            classified: Arc::default(),
            loss: Arc::default(),
            draws: std::env::var_os(NOT_DRAWN).is_none(),
            judging: None,
            unchecked: false,
            who: Arc::default(),
        })
    }

    /// The same project, worked on by `who`.
    pub fn by(mut self, who: Who) -> Project {
        self.who = Arc::new(OnceLock::from(who));
        self
    }

    pub fn who(&self) -> &Who {
        self.who.get().unwrap_or(&NOBODY)
    }

    /// Has anybody said who is working?
    pub fn said_who(&self) -> bool {
        self.who.get().is_some()
    }

    /// The answer to the window's question, for this project and every copy
    /// of it. Only the first answer counts.
    pub fn answer_who(&self, who: Who) {
        let _ = self.who.set(who);
    }

    /// The same project, with its edits looked at as they are drawn, or not.
    pub fn drawing(mut self, on: bool) -> Project {
        self.draws = on;
        self
    }

    /// For the row that compares every label with its edit: nothing is drawn
    /// and nothing compiled. In a build with debug assertions only.
    #[cfg(debug_assertions)]
    pub fn unchecked(mut self) -> Project {
        self.unchecked = true;
        self.drawing(false)
    }

    pub(crate) fn compiles(&self) -> bool {
        !self.unchecked
    }

    /// The same project, asked what an edit would say: no reason given to it
    /// counts, and nothing it says reaches the one it came from.
    pub(crate) fn judging(&self) -> Project {
        let mut p = self.clone();
        p.given = None;
        p.refusal = Arc::default();
        p.asked = Arc::default();
        p.will = Arc::default();
        p.loss = Arc::default();
        p.part = false;
        p.taken = vec![];
        p.judging = Some(Arc::default());
        p
    }

    pub(crate) fn is_judging(&self) -> bool {
        self.judging.is_some()
    }

    pub(crate) fn judged(&self, v: Verdict) {
        if let Some(Ok(mut slot)) = self.judging.as_ref().map(|j| j.lock()) {
            *slot = Some(v);
        }
    }

    pub(crate) fn verdict(&self) -> Option<Verdict> {
        self.judging.as_ref()?.lock().ok()?.take()
    }

    pub(crate) fn draws(&self) -> bool {
        self.draws
    }

    /// The last edit's sentence for what it takes out of sight.
    pub(crate) fn loss(&self) -> Option<String> {
        self.loss.lock().ok().and_then(|l| l.clone())
    }

    pub(crate) fn set_loss(&self, loss: Option<String>) {
        if let Ok(mut l) = self.loss.lock() {
            *l = loss;
        }
    }

    /// The same project, for an edit somebody gave a reason for. Nothing
    /// else makes a Warned edit: there is no default and no setting.
    pub fn with_override(mut self, reason: String, via: Via) -> Project {
        self.given = Some(Override {
            reason,
            via,
            shown: None,
        });
        self
    }

    /// The same, saying what the reason was asked for.
    pub fn shown(mut self, asked: Asked) -> Project {
        if let Some(o) = &mut self.given {
            o.shown = Some(asked);
        }
        self
    }

    /// What the last refused edit wants a reason for, once.
    pub fn take_asked(&self) -> Option<Asked> {
        self.asked.lock().ok().and_then(|mut a| a.take())
    }

    /// What the dialog says the refused edit will do, once.
    pub fn take_will(&self) -> Option<String> {
        self.will.lock().ok().and_then(|mut w| w.take())
    }

    /// The same, left where it is.
    pub(crate) fn will(&self) -> Option<String> {
        self.will.lock().ok().and_then(|w| w.clone())
    }

    pub(crate) fn set_will(&self, will: Option<String>) {
        if let Ok(mut w) = self.will.lock() {
            *w = will;
        }
    }

    pub(crate) fn ask(&self, asked: Asked) {
        if let Ok(mut a) = self.asked.lock() {
            *a = Some(asked);
        }
    }

    /// The project for the first write of an edit that writes twice.
    pub(crate) fn first_part(&self) -> Project {
        let mut p = self.clone();
        p.part = true;
        p
    }

    /// The project for the second, after the first found these.
    pub(crate) fn after_part(&self, taken: Vec<Finding>) -> Project {
        let mut p = self.clone();
        p.taken = taken;
        p
    }

    pub(crate) fn is_part(&self) -> bool {
        self.part
    }

    pub(crate) fn taken(&self) -> &[Finding] {
        &self.taken
    }

    /// The same project, as the window holds it: what it is told to do names
    /// the window's buttons.
    pub fn in_window(mut self) -> Project {
        self.window = true;
        self
    }

    pub(crate) fn is_in_window(&self) -> bool {
        self.window
    }

    /// The start of a command that reaches this project from any folder. A
    /// script that stands in front of the program says so in `STUDIO_CLI`.
    pub fn command(&self) -> String {
        if let Ok(cli) = std::env::var("STUDIO_CLI")
            && !cli.is_empty()
        {
            let name = self.root.file_name().unwrap_or_default().to_string_lossy();
            return format!("{cli} --project {}", quoted(&name));
        }
        let bin = std::env::current_exe()
            .ok()
            .map(|e| e.with_file_name("mr-studio"))
            .unwrap_or_else(|| "mr-studio".into());
        format!(
            "{} --project {}",
            quoted(&bin.to_string_lossy()),
            quoted(&self.root.to_string_lossy())
        )
    }

    pub(crate) fn given_override(&self) -> Option<&Override> {
        self.given.as_ref()
    }

    /// An edit that is not made because of where it is: 2 for the core, 3
    /// for want of a reason.
    pub(crate) fn refuse(&self, code: u8, message: String) -> StudioError {
        self.refusal.store(code, Ordering::SeqCst);
        StudioError(message)
    }

    /// The code of [`Project::refuse`], when the last edit ended so.
    pub fn refusal(&self) -> Option<u8> {
        Some(self.refusal.load(Ordering::SeqCst)).filter(|&c| c != 0)
    }

    pub fn clear_refusal(&self) {
        self.refusal.store(0, Ordering::SeqCst);
    }

    /// Whether the base commit is from before the split: the project can be
    /// looked at, and has no zones.
    pub fn look_only(&self) -> bool {
        self.look_only
    }

    /// Refuses what would change or build a project from before the split (E-4).
    pub(crate) fn writable(&self) -> Result<()> {
        if self.look_only {
            return err(OLD_SOURCE);
        }
        Ok(())
    }

    /// The base commit; `None` for a project that is not a git worktree.
    pub fn base(&self) -> Option<&str> {
        self.base.as_deref()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The absolute path of a UI file (`start.slint`).
    pub fn ui(&self, file: &str) -> PathBuf {
        self.root.join(&self.manifest.ui.dir).join(file)
    }

    /// The path of a UI file from the project's root.
    pub fn ui_rel(&self, file: &str) -> String {
        self.manifest.ui_rel(file)
    }

    /// What `studio-base.toml` says.
    pub fn manifest(&self) -> &Arc<Manifest> {
        &self.manifest
    }

    /// The absolute path of a project file.
    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn read(&self, rel: &str) -> Result<String> {
        if let Some(s) = &self.snapshot {
            return s
                .get(rel)
                .cloned()
                .ok_or_else(|| StudioError(format!("{rel} is not in the project's base")));
        }
        std::fs::read_to_string(self.path(rel))
            .map_err(|e| StudioError(format!("{rel} could not be read: {e}")))
    }

    /// Whether `rel` is a file of what [`Project::read`] reads.
    pub(crate) fn has(&self, rel: &str) -> bool {
        match &self.snapshot {
            Some(s) => s.contains_key(rel),
            None => self.path(rel).is_file(),
        }
    }

    /// Refuses when a screen of the base commit is in neither funds list
    /// (SP-5). Asked before anything is edited, checked, saved, built or
    /// exported; reading and the ways back do not ask.
    pub fn classified(&self) -> Result<()> {
        // A source from before the split has no lists.
        if self.look_only {
            return Ok(());
        }
        self.classified
            .get_or_init(|| crate::screens::classified(&self.at_base()?))
            .clone()
    }

    /// The same project, reading the screens' files of its base commit.
    pub(crate) fn at_base(&self) -> Result<Project> {
        let mut at = self.clone();
        let Some(base) = &self.base else {
            return Ok(at);
        };
        let s = &self.manifest.screens;
        let names = git_in(&self.root, &["ls-tree", "-r", "-z", "--name-only", base])?;
        let wanted: Vec<&str> = names
            .split('\0')
            .filter(|f| {
                f.ends_with(".slint") || *f == s.route_file || s.name_files.iter().any(|n| n == f)
            })
            .collect();
        at.snapshot = Some(Arc::new(texts_at(&self.root, base, &wanted)?));
        Ok(at)
    }

    /// Run git in the project; stdout on success, stderr as the message else.
    pub fn git(&self, args: &[&str]) -> Result<String> {
        git_in(&self.root, args)
    }
}

fn canonical(root: &Path) -> Result<PathBuf> {
    root.canonicalize()
        .map_err(|_| StudioError(format!("There is no folder {}", root.display())))
}
