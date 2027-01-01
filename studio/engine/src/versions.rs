//! Named versions: a git commit of the project for each, found by name under
//! `refs/studio/`. They can be listed, loaded, compared and built.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Serialize;

use crate::journal;
use crate::ops::{self, Made, Outcome};
use crate::project::{Project, Result, STUDIO_DIR, StudioError, err};
use crate::zones::Zone;

/// The folders a version holds besides Studio's own: the source, and every
/// folder the manifest has Studio edit.
pub fn source_dirs(p: &Project) -> Vec<String> {
    let m = p.manifest();
    let mut out = vec!["crates".to_owned()];
    for d in std::iter::once(&m.ui.dir)
        .chain(&m.words.dirs)
        .chain(std::iter::once(&m.ui.art_dir))
    {
        if !out.contains(d) {
            out.push(d.clone());
        }
    }
    out
}

/// An index of Studio's own, made from HEAD, so that looking at a project never
/// changes the project's own index, and nothing in that one hides a file.
pub(crate) struct Index<'a> {
    p: &'a Project,
    file: PathBuf,
    scratch: bool,
}

impl<'a> Index<'a> {
    /// In `file`, which stays.
    pub(crate) fn at(p: &'a Project, file: PathBuf) -> Result<Self> {
        let index = Index {
            p,
            file,
            scratch: false,
        };
        index.git(&["read-tree", "HEAD"])?;
        Ok(index)
    }

    /// In a file of the project's git folder, gone after.
    pub(crate) fn scratch(p: &'a Project) -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = p.git(&["rev-parse", "--absolute-git-dir"])?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("studio-index-{}-{n}", std::process::id());
        let file = PathBuf::from(dir.trim_end_matches('\n')).join(name);
        let _ = std::fs::remove_file(&file);
        let mut index = Index::at(p, file)?;
        index.scratch = true;
        Ok(index)
    }

    /// git with this index; its answer as it is, since a name may start or end
    /// with a space.
    pub(crate) fn git(&self, args: &[&str]) -> Result<String> {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(self.p.root())
            .args(args)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_INDEX_FILE", &self.file)
            .output()?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            err(String::from_utf8_lossy(&o.stderr).trim().to_owned())
        }
    }
}

impl Drop for Index<'_> {
    fn drop(&mut self) {
        if self.scratch {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// Of the files git ignores in the source's folders, those the source can read.
/// Editor and system leftovers are not among them.
pub(crate) fn ignored_sources(index: &Index) -> Result<Vec<String>> {
    ignored_in(index.p, |args| index.git(args))
}

pub(crate) fn ignored_in(
    p: &Project,
    git: impl FnOnce(&[&str]) -> Result<String>,
) -> Result<Vec<String>> {
    // The pictures are those the art library takes, their endings in any case.
    const READ: [&str; 10] = [
        "rs", "slint", "toml", "svg", "png", "jpg", "jpeg", "ttf", "txt", "json",
    ];
    let dirs = source_dirs(p);
    let out = git(&on(
        &["ls-files", "-o", "-i", "--exclude-standard", "-z"],
        &dirs,
    ))?;
    Ok(out
        .split('\0')
        .filter(|f| {
            let path = std::path::Path::new(f);
            let hidden = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            // What is under an ignored `target` folder never counts: cargo
            // leaves many .json and .txt files there. A build works from the
            // commit, which does not hold them, so none can get into a program
            // unseen.
            let built = f.split('/').rev().skip(1).any(|s| s == "target");
            // A repository of its own is listed as a folder.
            !built
                && (f.ends_with('/')
                    || !hidden
                        && path.extension().is_some_and(|x| {
                            // A space at the end of a name hides nothing.
                            let x = x.to_string_lossy().to_lowercase();
                            READ.contains(&x.trim_end())
                        }))
        })
        .map(str::to_owned)
        .collect())
}

/// Of `dirs`, those `git add` can be given: there now, or known to git.
fn there(p: &Project, dirs: Vec<String>) -> Result<Vec<String>> {
    let mut out = vec![];
    for d in dirs {
        if p.path(&d).exists() || !p.git(&["ls-files", "--", &d])?.is_empty() {
            out.push(d);
        }
    }
    Ok(out)
}

/// `args`, `--`, and then `paths`.
fn on<'a>(args: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    let mut a = args.to_vec();
    a.push("--");
    a.extend(paths.iter().map(String::as_str));
    a
}

/// A saved version.
#[derive(Clone, Debug, Serialize)]
pub struct Version {
    pub name: String,
    pub commit: String,
    pub when: String,
    /// The project is exactly like this now.
    pub current: bool,
}

fn space(p: &Project) -> String {
    let b = p
        .root()
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("refs/studio/{}", crate::art::slug(&b))
}

/// A name that is also a file name.
pub fn check_name(name: &str) -> Result<String> {
    // The names of versions, builds and projects all come through here.
    crate::secrets::keep(name)?;
    let n = name.trim();
    let ok = !n.is_empty()
        && n.len() <= 60
        && n.chars().all(|c| c.is_alphanumeric() || " -_".contains(c));
    if !ok {
        return err("A version name is up to 60 letters, numbers, spaces and dashes.");
    }
    Ok(n.split_whitespace().collect::<Vec<_>>().join("-"))
}

pub(crate) const WHO: [&str; 4] = [
    "-c",
    "user.name=Refugium Studio",
    "-c",
    "user.email=studio@example.invalid",
];

/// The commit the project has right now, as a version would hold it.
fn snapshot(p: &Project, message: &str) -> Result<String> {
    // In the source's own folders also what git ignores: the app reads it.
    let mut paths = source_dirs(p);
    paths.push(STUDIO_DIR.to_owned());
    p.git(&on(&["add", "-A"], &there(p, paths)?))?;
    let read = ignored_sources(&Index::scratch(p)?)?;
    if !read.is_empty() {
        p.git(&on(&["--literal-pathspecs", "add", "-f"], &read))?;
    }
    let mut a: Vec<&str> = WHO.to_vec();
    a.extend([
        "commit",
        "-q",
        "--no-verify",
        "--allow-empty",
        "-m",
        message,
    ]);
    p.git(&a)?;
    Ok(p.git(&["rev-parse", "HEAD"])?.trim().to_owned())
}

/// Make sure the version "Original", what the project started from, is there.
pub fn mark_original(p: &Project) -> Result<()> {
    let r = format!("{}/Original", space(p));
    if p.git(&["rev-parse", "-q", "--verify", &r]).is_err() {
        p.git(&["update-ref", &r, "HEAD"])?;
    }
    Ok(())
}

/// Save everything as a named version.
pub fn save(p: &Project, name: &str) -> Result<Outcome> {
    p.classified()?;
    crate::overrides::readable(p)?;
    let n = check_name(name)?;
    if n == "Original" {
        return err("“Original” is what you started from. Choose another name.");
    }
    let _l = journal::lock(p)?;
    let labels = ops::edits(p)
        .iter()
        .map(|e| format!("- {}", e.label))
        .collect::<Vec<_>>()
        .join("\n");
    let existed = p
        .git(&["rev-parse", "-q", "--verify", &format!("{}/{n}", space(p))])
        .is_ok();
    let c = snapshot(p, &format!("Studio version {n}\n\n{labels}"))?;
    p.git(&["update-ref", &format!("{}/{n}", space(p)), &c])?;
    Ok(Outcome {
        overrides: vec![],
        message: if existed {
            format!("Saved over version “{n}”.")
        } else {
            format!("Saved as version “{n}”.")
        },
        ..Outcome::default()
    })
}

pub fn commit_of(p: &Project, name: &str) -> Result<String> {
    let n = check_name(name)?;
    p.git(&["rev-parse", "-q", "--verify", &format!("{}/{n}", space(p))])
        .map(|s| s.trim().to_owned())
        .map_err(|_| StudioError(format!("There is no version “{n}”.")))
}

/// Files that differ between the project now and a version.
pub(crate) fn differing(p: &Project, commit: &str) -> Result<BTreeSet<String>> {
    let mut paths = source_dirs(p);
    paths.push(STUDIO_DIR.to_owned());
    differing_in(p, commit, &paths)
}

/// Whether the source folders are as `commit` has them, whatever Studio's own
/// records say.
pub(crate) fn same_source(p: &Project, commit: &str) -> Result<bool> {
    Ok(differing_in(p, commit, &source_dirs(p))?.is_empty())
}

fn differing_in(p: &Project, commit: &str, paths: &[String]) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    let index = Index::scratch(p)?;
    let d = index.git(&on(
        &["diff", "--name-only", "-z", "--no-renames", commit],
        paths,
    ))?;
    out.extend(d.split('\0').filter(|s| !s.is_empty()).map(str::to_owned));
    let mut u = index.git(&on(&["ls-files", "-o", "-z", "--exclude-standard"], paths))?;
    for f in ignored_sources(&index)? {
        u += &f;
        u.push('\0');
    }
    for f in u.split('\0').filter(|s| !s.is_empty()) {
        if blob(p, commit, f).ok().flatten() != std::fs::read(p.path(f)).ok() {
            out.insert(f.to_owned());
        } else {
            out.remove(f);
        }
    }
    Ok(out)
}

fn blob(p: &Project, commit: &str, f: &str) -> Result<Option<Vec<u8>>> {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(p.root())
        .args(["cat-file", "blob", &format!("{commit}:{f}")])
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .output()?;
    Ok(o.status.success().then_some(o.stdout))
}

pub fn list(p: &Project) -> Result<Vec<Version>> {
    let s = space(p);
    let o = p.git(&[
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname) %(objectname) %(committerdate:format:%b %d %H:%M)",
        &s,
    ])?;
    let mut out = vec![];
    for l in o.lines() {
        let mut w = l.splitn(3, ' ');
        let (Some(r), Some(c), Some(when)) = (w.next(), w.next(), w.next()) else {
            continue;
        };
        out.push(Version {
            name: r.trim_start_matches(&format!("{s}/")).to_owned(),
            commit: c.to_owned(),
            when: when.to_owned(),
            current: differing(p, c)?.is_empty(),
        });
    }
    Ok(out)
}

/// The paths that differ between two commits or trees, in `paths`.
fn changed(p: &Project, a: &str, b: &str, paths: &[String]) -> Result<BTreeSet<String>> {
    let d = p.git(&on(
        &["diff", "--name-only", "-z", "--no-renames", a, b],
        paths,
    ))?;
    Ok(d.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Version `c` with the project's `base` merged in, as a commit or a tree: no
/// ref moves and no file is written.
fn with_base(p: &Project, name: &str, base: &str, c: &str) -> Result<String> {
    if p.git(&["merge-base", "--is-ancestor", base, c]).is_ok() {
        return Ok(c.to_owned());
    }
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(p.root())
        .args(["merge-tree", "--write-tree", "--name-only", "-z", base, c])
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .output()?;
    // The tree, then with a conflict the paths up to an empty field.
    let said = String::from_utf8_lossy(&o.stdout);
    let mut fields = said.split('\0');
    let tree = fields.next().unwrap_or_default();
    match o.status.code() {
        Some(0) => Ok(tree.to_owned()),
        Some(1) => {
            let first = fields.take_while(|f| !f.is_empty()).min();
            err(format!(
                "Version “{name}” and the newest wallet source changed the same lines of {}, so it cannot be loaded here. Nothing was changed; the version stays as it was saved.",
                first.unwrap_or_default()
            ))
        }
        _ => err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
    }
}

/// Go back to a saved version, with the newest wallet source in it. It is a
/// change like any other: undo returns. No Core file is written or removed.
pub fn load(p: &Project, name: &str) -> Result<Outcome> {
    p.clear_refusal();
    p.writable()?;
    let c = commit_of(p, name)?;
    let name = check_name(name)?;
    let _l = journal::lock(p)?;
    let core = |f: &str| !f.starts_with(".studio/") && p.manifest().zone_of(f) == Zone::Core;
    // What the version and the base both come from, and what is loaded.
    let (from, tree) = match p.base() {
        Some(base) => (
            Some(p.git(&["merge-base", base, &c])?.trim().to_owned()),
            with_base(p, &name, base, &c)?,
        ),
        None => (None, c.clone()),
    };
    let mut files = journal::Files::new();
    let mut left = false;
    let mut links = vec![];
    for f in differing(p, &tree)? {
        if core(&f) {
            left = true;
            continue;
        }
        // What Studio's journal cannot hold stays as the project has it.
        let entry = p.git(&["--literal-pathspecs", "ls-tree", &tree, "--", &f])?;
        if entry.starts_with("120000") || entry.starts_with("160000") {
            left = true;
            links.push(f);
            continue;
        }
        let (was, then) = (std::fs::read(p.path(&f)).ok(), blob(p, &tree, &f)?);
        // Only its permissions differ, which a load does not set.
        if was.is_some() && was == then && !p.path(&f).is_symlink() {
            continue;
        }
        files.insert(f, (was, then));
    }
    // The entries of `made.json` go back one by one, so that an undo does not
    // take back what was set since. A file that cannot be read goes whole.
    let mut delta = vec![];
    let entries = |b: Option<Vec<u8>>| -> Option<crate::made::Made> {
        b.map_or(Some(Default::default()), |b| {
            serde_json::from_slice(&b).ok()
        })
    };
    let made = crate::made::path();
    let held = entries(std::fs::read(p.path(&made)).ok());
    if let (Some(now), Some(mut then)) = (held, entries(blob(p, &tree, &made)?)) {
        // A file Studio had made as the version has it is Studio's also with
        // the newest source in it.
        if let Some(from) = &from {
            for path in changed(p, &c, &tree, &source_dirs(p))? {
                if core(&path) {
                    continue;
                }
                let (was, ours) = (blob(p, from, &path)?, blob(p, &c, &path)?);
                if !then.contains_key(&path) && was == ours {
                    continue;
                }
                let value = crate::made::value;
                let entry = then
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| value(was.as_deref()));
                if entry == value(ours.as_deref()) {
                    let is = blob(p, &tree, &path)?;
                    then.insert(path, value(is.as_deref()));
                }
            }
        }
        delta = crate::made::between(&now, &then);
        files.remove(&made);
    }
    if files.is_empty() && delta.is_empty() && !left {
        return err(format!("The project is already like version “{name}”."));
    }
    // The Core files of which the version holds a change of its own.
    let mut kept = vec![];
    if let Some(from) = &from {
        kept = changed(p, from, &c, &source_dirs(p))?
            .into_iter()
            .filter(|f| core(f))
            .collect();
    }
    let note = kept.first().map_or_else(String::new, |first| {
        let more = match kept.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        format!(
            "\n  Note: version “{name}” holds a change to the wallet's core ({first}{more}); that file was left as it was."
        )
    });
    let mut note = note;
    for f in links {
        note += &format!(
            "\n  Note: version “{name}” has a link or a repository of its own at {f}, which Studio does not load; what you have there was left as it was."
        );
    }
    // Only files that stay differ: there is nothing to change or to undo.
    if files.is_empty() && delta.is_empty() {
        return Ok(Outcome {
            message: format!("Loaded version “{name}”.{note}"),
            ..Outcome::default()
        });
    }
    let then = edits_at(p, &c)?;
    let now = ops::edits(p);
    // With the same edits on both sides, what differs was changed by hand.
    let by_hand = now == then;
    let back: Vec<String> = now
        .into_iter()
        .filter(|e| !then.contains(e))
        .map(|e| e.label)
        .collect();
    // Every file the load writes, before the first is.
    let record = made.as_str();
    let entries = (!delta.is_empty()).then_some(record);
    journal::no_links(p, files.keys().map(String::as_str).chain(entries))?;
    // The hand changes the version takes away.
    let mut hand = vec![];
    for f in files.keys() {
        if ops::hand_changed(p, f)? {
            hand.push(f.clone());
        }
    }
    let modes = journal::modes(p, &files);
    let before = if p.draws() {
        crate::drawn::before(p, &files, None)?
    } else {
        None
    };
    // The reasons that stand before the load: one the version brings along says
    // nothing of this project as it is.
    let given = crate::overrides::records(p);
    let loaded = format!("Loaded version “{name}”");
    let mut was = journal::with_own(p, &files);
    let reasons = crate::overrides::path();
    let now = std::fs::read(p.path(&reasons)).ok();
    was.entry(reasons).or_insert_with(|| (now.clone(), now));
    let mut took = vec![];
    let mut said = vec![];
    let label = journal::all_or_nothing(p, &loaded, &was, &modes, || {
        for (f, (_, after)) in &files {
            journal::put(p, f, after.as_deref())?;
        }
        // What the version takes out of sight, with no reason here that says why.
        if let Some(before) = &before {
            let label = loaded.clone();
            let will = format!("This loads version “{name}”.");
            match ops::harmful(p, before, &files, (&label, &will), &given) {
                Ok(made) if made.is_empty() => {}
                Ok(made) => {
                    let mut records = crate::overrides::records(p);
                    records.extend(made.iter().cloned());
                    let at = crate::overrides::path();
                    let after = ops::list_bytes(&records)?;
                    let was = match files.remove(&at) {
                        Some((was, _)) => was,
                        None => std::fs::read(p.path(&at)).ok(),
                    };
                    journal::put(p, &at, after.as_deref())?;
                    crate::overrides::keep_ids(p, &made)?;
                    said = crate::overrides::said_of(&made);
                    files.insert(at, (was, after));
                }
                Err(e) => {
                    journal::put_back(p, &files, &modes)?;
                    return Ok(Err(e));
                }
            }
        }
        crate::made::apply(p, &delta, false)?;
        for f in hand {
            // A file git does not track is in no version: one the load writes
            // over or removes is named. An ignored one is in no list either.
            let (was, then) = &files[&f];
            let holders = was.is_some()
                && was != then
                && p.git(&["ls-files", "--error-unmatch", "--", &f]).is_err();
            if holders && p.git(&["check-ignore", "-q", "--", &f]).is_ok() {
                let did = if then.is_some() {
                    "wrote over it"
                } else {
                    "removed it"
                };
                note += &format!(
                    "\n  Note: {f} is a file of yours that git ignores; the load {did}. Undo brings it back."
                );
            } else if holders || by_hand || !ops::hand_changed(p, &f)? {
                took.push(f);
            }
        }
        let mut label = loaded.clone();
        if let Some(first) = back.first() {
            label += &match back.len() {
                1 => format!(", which took back: {first}"),
                n => format!(", which took back {n} edits: {first}, …"),
            };
        }
        journal::record(p, &label, &files, &delta, modes.clone())?;
        Ok(Ok(label))
    })?;
    let label = label?;
    Ok(Outcome {
        overrides: said,
        message: format!("{label}.{}{note}", ops::took_away(&took)),
        rebuild: files.keys().any(|f| f.ends_with(".rs")),
        ..Outcome::default()
    })
}

/// How two versions differ, in words and as a diff of the source.
#[derive(Clone, Debug, Serialize)]
pub struct Compare {
    pub only_first: Vec<String>,
    pub only_second: Vec<String>,
    pub files: Vec<String>,
    pub diff: String,
}

fn edits_at(p: &Project, commit: &str) -> Result<Vec<Made>> {
    Ok(blob(p, commit, &ops::edits_path())?
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default())
}

/// Compare two versions; `None` is the project as it is now.
pub fn compare(p: &Project, a: &str, b: Option<&str>) -> Result<Compare> {
    let cb = b.map(|b| commit_of(p, b)).transpose()?;
    compare_with(p, a, cb.as_deref())
}

/// The same with a commit, which a later save under the name does not move.
pub(crate) fn compare_with(p: &Project, a: &str, b: Option<&str>) -> Result<Compare> {
    let ca = commit_of(p, a)?;
    let cb = b.map(str::to_owned);
    let ea = edits_at(p, &ca)?;
    let eb = match &cb {
        Some(c) => edits_at(p, c)?,
        None => ops::edits(p),
    };
    let minus = |x: &[Made], y: &[Made]| {
        let mut left = y.to_vec();
        x.iter()
            .filter(|e| match left.iter().position(|o| o == *e) {
                Some(i) => {
                    left.remove(i);
                    false
                }
                None => true,
            })
            .map(|e| e.label.clone())
            .collect::<Vec<_>>()
    };
    let paths = source_dirs(p);
    let mut args = vec!["diff", "--no-renames", &ca];
    let index = Index::scratch(p)?;
    if let Some(c) = &cb {
        args.push(c);
    } else {
        // New art is not known to git until a version is saved.
        index.git(&on(&["add", "-N"], &there(p, paths.clone())?))?;
        let read = ignored_sources(&index)?;
        if !read.is_empty() {
            index.git(&on(&["--literal-pathspecs", "add", "-N", "-f"], &read))?;
        }
    }
    let mut args = on(&args, &paths);
    let diff = index.git(&args)?;
    args.insert(1, "--name-only");
    let files = index.git(&args)?.lines().map(str::to_owned).collect();
    Ok(Compare {
        only_first: minus(&ea, &eb),
        only_second: minus(&eb, &ea),
        files,
        diff,
    })
}
