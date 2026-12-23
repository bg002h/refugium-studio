//! Changes made by hand (SP-4): `confirm` keeps one with a reason,
//! `revert-path` puts a file back as it is in the source.

use std::collections::BTreeSet;
use std::process::Command;

use crate::ops::{self, Change, Mode, Outcome};
use crate::project::{OLD_SOURCE, Project, Result, StudioError, err, file_at, git_in};
use crate::versions::WHO;
use crate::zones::{Zone, plain};
use crate::{journal, overrides};

/// A path of the project, made plain; git's own files are none.
fn of_project(given: &str) -> Result<String> {
    plain(given)
        .filter(|p| p.split('/').next() != Some(".git"))
        .ok_or_else(|| StudioError(format!("{given} is not a file of this project.")))
}

/// What the project and its base hold at `path`. A folder, a path through a
/// symlink (which may leave the project) and a path in neither are no files of
/// the project.
fn sides(p: &Project, base: &str, given: &str, path: &str) -> Result<Sides> {
    let no_file = || err(format!("{given} is not a file of this project."));
    if crate::project::link_in(p.root(), path).is_some() {
        return no_file();
    }
    let at = p.path(path);
    if at.is_dir() {
        return no_file();
    }
    let entry = git_in(p.root(), &["ls-tree", base, "--", path])?;
    if entry.starts_with("040000") || entry.starts_with("120000") {
        return no_file();
    }
    let was = if entry.is_empty() {
        None
    } else {
        file_at(p.root(), base, path)?
    };
    let is = std::fs::read(&at).ok();
    if was.is_none() && is.is_none() {
        return no_file();
    }
    Ok((was, is, entry.starts_with("100755")))
}

/// The bytes in the base, the bytes now, and whether the base's file runs.
type Sides = (Option<Vec<u8>>, Option<Vec<u8>>, bool);

/// The file is allowed to run, or not, otherwise than in the base.
fn mode_differs(p: &Project, path: &str, runs: bool) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(p.path(path)).is_ok_and(|m| (m.permissions().mode() & 0o100 != 0) != runs)
}

/// The same, of the file the base holds at `path`.
pub(crate) fn mode_differs_from(p: &Project, base: &str, path: &str) -> Result<bool> {
    let entry = git_in(p.root(), &["ls-tree", base, "--", path])?;
    Ok(entry.starts_with("100") && mode_differs(p, path, entry.starts_with("100755")))
}

/// What the zone check answered: its problem lines, and its last line word for
/// word.
pub(crate) struct Checked {
    pub problems: Vec<String>,
    pub last: String,
}

/// The zone check of the project's base on the project's files as they are,
/// or why it could not run. The tree it checks holds every new file that git
/// does not ignore, but Studio's own exports.
pub(crate) fn zone_check(p: &Project) -> Result<Checked> {
    let _l = journal::lock(p)?;
    let (_, commit) = files_now(p)?;
    run_check(p, &commit)
}

/// The tree of the project's files as they are.
pub(crate) fn tree_now(p: &Project) -> Result<String> {
    let _l = journal::lock(p)?;
    Ok(files_now(p)?.0)
}

/// The tree and a commit of the files as they are; the caller holds the lock.
fn files_now(p: &Project) -> Result<(String, String)> {
    let index = p.path(crate::project::STUDIO_DIR).join("undo/check-index");
    let _ = std::fs::remove_file(&index);
    // A commit of the files as they are, through an index of its own.
    let own = crate::versions::Index::at(p, index)?;
    let git = |args: &[&str]| own.git(args).map(|out| out.trim().to_owned());
    let exports = crate::export::exports_dir(p);
    let exports = exports.strip_prefix(p.root()).unwrap_or(&exports);
    // What git ignores, listed before anything is added.
    let read = crate::versions::ignored_sources(&own)?;
    git(&["add", "-u", "--", "."])?;
    git(&[
        "add",
        "-A",
        "--",
        ".",
        &format!(":(exclude){}", exports.display()),
    ])?;
    // In the source's own folders also what git ignores: the app reads it.
    if !read.is_empty() {
        let mut force = vec!["--literal-pathspecs", "add", "-f", "--"];
        force.extend(read.iter().map(String::as_str));
        git(&force)?;
    }
    let tree = git(&["write-tree"])?;
    let mut commit = WHO.to_vec();
    commit.extend(["commit-tree", &tree, "-p", "HEAD", "-m", "zone check"]);
    let commit = git(&commit)?;
    Ok((tree, commit))
}

/// The same check of a commit.
pub(crate) fn zone_check_of(p: &Project, head: &str) -> Result<Checked> {
    let _l = journal::lock(p)?;
    run_check(p, head)
}

/// Run the base's copy of the script, never the project's own; the caller holds
/// the lock.
fn run_check(p: &Project, head: &str) -> Result<Checked> {
    let script = &p.manifest().zone_script;
    let base = p.base().ok_or_else(|| StudioError(OLD_SOURCE.into()))?;
    let Some(bytes) = file_at(p.root(), base, script)? else {
        return err(format!("{script} is not in the project's base"));
    };
    let file = p.path(crate::project::STUDIO_DIR).join("undo/check.sh");
    std::fs::write(&file, bytes)?;
    // A holder's `diff.ignoreSubmodules` would hide a nested repository: the
    // script's git is told otherwise, after whatever the environment says.
    let n: usize = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let o = Command::new("bash")
        .arg(&file)
        .args(["check", "--base", base, "--head", head])
        .current_dir(p.root())
        // Nor does a replace ref change what the script reads.
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_CONFIG_COUNT", (n + 1).to_string())
        .env(format!("GIT_CONFIG_KEY_{n}"), "diff.ignoreSubmodules")
        .env(format!("GIT_CONFIG_VALUE_{n}"), "none")
        .output()?;
    let out = String::from_utf8_lossy(&o.stdout);
    let mut lines: Vec<String> = out.lines().map(str::to_owned).collect();
    let last = lines.pop().unwrap_or_default();
    let n = lines.len();
    let answered = match o.status.code() {
        Some(0) => n == 0 && last.starts_with("zone check: PASS ("),
        Some(1) => n > 0 && last == format!("zone check: FAIL ({n} problems)"),
        _ => false,
    };
    if answered {
        return Ok(Checked {
            problems: lines,
            last,
        });
    }
    let said = String::from_utf8_lossy(&o.stderr);
    err(said
        .lines()
        .rfind(|l| !l.trim().is_empty())
        .unwrap_or("the zone check stopped without an answer")
        .to_owned())
}

/// What is said of a path that holds a link or a repository of its own.
pub(crate) fn take_it_away(path: &str) -> String {
    format!(
        "{path} is a link or a repository of its own, and Studio cannot keep it. Take it away, and put a plain file there if you need one."
    )
}

/// What a refused build says under a Warned path of `commit`: the command that
/// keeps it, or for what `confirm` refuses, the way back.
pub(crate) fn advice(p: &Project, commit: &str, path: &str) -> Result<String> {
    let cmd = p.command();
    let shown = crate::project::word(path);
    let entry = |at: &str| git_in(p.root(), &["ls-tree", at, "--", path]);
    let now = entry(commit)?;
    if now.starts_with("120000") || now.starts_with("160000") {
        return Ok(format!("  {}", take_it_away(path)));
    }
    let was = entry(p.base().unwrap_or("HEAD"))?;
    let id = |e: &str| e.split_whitespace().nth(2).map(str::to_owned);
    if id(&was).is_some() && id(&was) == id(&now) {
        return Ok(format!(
            "  Only its file mode changed, and that cannot be kept. To put it back, run: {cmd} revert-path {shown}"
        ));
    }
    Ok(format!(
        "  To keep it, run: {cmd} confirm {shown} --override \"WHY\""
    ))
}

/// How the label of a kept change starts.
pub(crate) const KEPT: &str = "Kept the changes to ";

/// Keep the change made by hand to one file: a record for each thing about it
/// that wants a reason.
pub fn confirm(p: &Project, given: &str) -> Result<Outcome> {
    p.clear_refusal();
    overrides::readable(p)?;
    let path = of_project(given)?;
    if p.look_only() {
        return err(OLD_SOURCE);
    }
    p.classified()?;
    let nothing = || err(format!("Nothing to confirm: {path} needs no override."));
    if path == crate::project::STUDIO_DIR
        || path.starts_with(&format!("{}/", crate::project::STUDIO_DIR))
    {
        return nothing();
    }
    let base = p.base().ok_or_else(|| StudioError(OLD_SOURCE.into()))?;
    let (was, is, runs) = sides(p, base, given, &path)?;
    if was == is {
        if mode_differs(p, &path, runs) {
            return err(format!(
                "Only the file mode of {path} changed, and that cannot be kept. To put it back, run: {} revert-path {}",
                p.command(),
                crate::project::word(&path)
            ));
        }
        return nothing();
    }
    if p.manifest().zone_of(&path) == Zone::Core {
        return err(format!(
            "{path} is in the wallet's core and cannot be kept. To put it back, run: {} revert-path {}",
            p.command(),
            crate::project::word(&path)
        ));
    }
    let checked = zone_check(p).map_err(|e| {
        StudioError(format!(
            "Not confirmed: the zone check could not run ({e})."
        ))
    })?;
    let problems = checked.problems;
    let start = format!("WARNED {path} (");
    let kinds: BTreeSet<&str> = problems
        .iter()
        .filter_map(|l| {
            l.strip_prefix(&start)?
                .strip_suffix("): changed without an override")
        })
        .collect();
    let mut found = overrides::standing(p)?.unmet;
    found.retain(|f| f.path == path && kinds.contains(f.kind));
    if found.is_empty() {
        return err(format!("Nothing to confirm: {path} needs no override."));
    }
    let mut c = Change::new(format!("{KEPT}{path}"), "");
    c.mode = Mode::Confirm { found };
    ops::commit(p, c)
}

/// Put one file back as it is in the project's base: one edit, which undo
/// takes back.
pub fn revert_path(p: &Project, given: &str) -> Result<Outcome> {
    p.clear_refusal();
    overrides::readable(p)?;
    let path = of_project(given)?;
    if path == crate::project::STUDIO_DIR
        || path.starts_with(&format!("{}/", crate::project::STUDIO_DIR))
    {
        return err("Studio's own records cannot be put back this way.");
    }
    if p.look_only() {
        return err(OLD_SOURCE);
    }
    let base = p.base().ok_or_else(|| StudioError(OLD_SOURCE.into()))?;
    // A file of the source behind a link, a folder's or its own, says which
    // is the link.
    let linked = crate::project::link_in(p.root(), &path).is_some();
    if linked && file_at(p.root(), base, &path)?.is_some() {
        journal::no_links(p, [path.as_str()])?;
    }
    let (was, is, runs) = sides(p, base, given, &path)?;
    if was == is && mode_differs(p, &path, runs) {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = if runs { 0o755 } else { 0o644 };
        std::fs::set_permissions(p.path(&path), std::fs::Permissions::from_mode(mode))?;
        return Ok(Outcome {
            message: format!("Put the file mode of {path} back as it was."),
            ..Outcome::default()
        });
    }
    if was == is {
        return err(format!("{path} is as it was."));
    }
    let mut c = Change::new(format!("Put {path} back as it was"), "");
    c.mode = Mode::Revert;
    let back = path.clone();
    let added = was.is_none();
    match was {
        Some(b) => {
            c.bytes.insert(path, b);
        }
        None => c.gone.push(path),
    }
    let core = p.manifest().zone_of(&back) == Zone::Core;
    let mut o = ops::commit(p, c)?;
    // Of a core file Undo brings nothing back, so it does not say so there.
    if added && !core {
        o.message = format!("The original has no {back}, so it was removed. Undo brings it back.");
    }
    if core && let Some(kept) = is.and_then(|_| journal::before_last(p, &back)) {
        o.warning = Some(format!(
            "Undo can't bring your change back. The file as you had it is kept in {}.",
            kept.display()
        ));
    }
    Ok(o)
}

/// What is said when a file put back leaves a project that does not compile.
pub fn does_not_compile(p: &Project) -> String {
    let start = "the project does not compile now. Put back the other files changed with it";
    // `check` refuses a project whose base leaves a screen unclassified (SP-5).
    if p.classified().is_err() {
        return format!("{start}.");
    }
    format!("{start}, or run {} check.", p.command())
}
