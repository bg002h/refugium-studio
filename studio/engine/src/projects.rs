//! Studio projects: each a git worktree and branch of its own, so nothing in
//! the repository's own checkouts is edited.

use std::path::{Path, PathBuf};

use crate::project::{commit_at, file_at, git_in, run_git};
use crate::zones::{self, Manifest};
use crate::{Project, Result, err, journal, versions};

pub(crate) fn data_dir(key: &str, child: &str) -> PathBuf {
    let setting = |k: &str| {
        std::env::var_os(k)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    setting(key).unwrap_or_else(|| {
        setting("XDG_DATA_HOME")
            .unwrap_or_else(|| setting("HOME").unwrap_or_default().join(".local/share"))
            .join("refugium-studio")
            .join(child)
    })
}

/// Where projects are kept (`$STUDIO_PROJECTS`).
pub fn projects_dir() -> PathBuf {
    crate::projects::data_dir("STUDIO_PROJECTS", "projects")
}

/// Files that belong to working on a project and not to the project: the
/// running app, its data folders and its builds. The builds are per project
/// on purpose. Cargo names a workspace's crates by their place in it, so two
/// copies of the source in one target folder take each other's results.
pub fn run_dir(p: &Project) -> PathBuf {
    let n = p.root().file_name().unwrap_or_default().to_string_lossy();
    p.root()
        .parent()
        .unwrap_or(p.root())
        .join(format!(".run-{n}"))
}

/// Open the project `name`, making it from `repo`'s current commit when it is
/// new. The second value says what happened when that is worth knowing.
pub fn open_or_make(repo: &Path, name: &str) -> Result<(Project, Option<String>)> {
    let made = open_project(repo, name)?;
    // The holder's own pictures are one folder for every project.
    let mine = crate::art::library_dir(&made.0).join("mine");
    let all = repo.join("studio/library/mine");
    if !mine.exists() && all != mine {
        if let Ok(rel) = mine.strip_prefix(made.0.root())
            && let Some(rel) = rel.parent()
        {
            journal::no_links(&made.0, [rel.to_string_lossy().as_ref()])?;
        }
        std::fs::create_dir_all(&all)?;
        match std::fs::read_link(&mine) {
            // Studio's own link, to a checkout that is gone: made anew.
            Ok(to) if to.ends_with("studio/library/mine") => {
                std::fs::remove_file(&mine)?;
                std::os::unix::fs::symlink(&all, &mine)?;
            }
            // A link of the holder's stays.
            Ok(_) => {}
            Err(_) => std::os::unix::fs::symlink(&all, &mine)?,
        }
    }
    Ok(made)
}

const STAYS: &str = "The project stays on the source it was made from";
const NEWEST: &str = "The project now has the newest source.";
const JOINED: &str = "The newest source was joined with your edits.";

/// Of what `open_or_make` says: whether it is about a newer source, and then
/// whether that source stayed out.
pub fn newer_source(said: &str) -> Option<bool> {
    if said.starts_with(STAYS) {
        Some(true)
    } else {
        (said == NEWEST || said == JOINED).then_some(false)
    }
}

/// The source repository, read at its HEAD commit and never from its working
/// tree; the commit, when it is a wallet source.
fn source_head(repo: &Path) -> Result<String> {
    let not_a_copy = || format!("{} is not a copy of the wallet source", repo.display());
    // A project, or a build copy, holds its own edits: it is never a source.
    // `repo` is a real path here, so a link to one is no way round.
    let on = git_in(repo, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    let kept = projects_dir().canonicalize();
    if on.starts_with("refs/heads/studio/project/") || kept.is_ok_and(|d| repo.starts_with(d)) {
        return err(format!(
            "{} holds a Studio project’s work, so it cannot be the wallet source",
            repo.display()
        ));
    }
    let Some(head) = commit_at(repo, "HEAD")? else {
        return err(not_a_copy());
    };
    let Some(bytes) = file_at(repo, &head, zones::FILE)? else {
        return err(not_a_copy());
    };
    let m = Manifest::parse(&bytes)?;
    if file_at(repo, &head, &m.ui_rel(&m.ui.entry))?.is_none() {
        return err(not_a_copy());
    }
    Ok(head)
}

/// No project is made beside another whose name gives the same refs.
fn check_slug(repo: &Path, name: &str) -> Result<()> {
    let slug = crate::art::slug(name);
    let projects = "refs/heads/studio/project/";
    let branches = git_in(repo, &["for-each-ref", "--format=%(refname)", projects])?;
    for other in branches.lines().filter_map(|l| l.strip_prefix(projects)) {
        if other != name && crate::art::slug(other) == slug {
            return err(format!(
                "The name “{name}” is too close to the project “{other}”. Choose another name. \
                 Nothing was made."
            ));
        }
    }
    Ok(())
}

fn ancestor(dir: &Path, a: &str, b: &str) -> bool {
    git_in(dir, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// Move the base ref to `to`, keeping the former base at
/// `refs/studio-base-before/<slug>`.
fn set_base(dir: &Path, slug: &str, to: &str) -> Result<()> {
    let at = format!("refs/studio-base/{slug}");
    let now = commit_at(dir, &at)?;
    if now.as_deref() == Some(to) {
        return Ok(());
    }
    // A project made before the split had its Original for a base.
    let former = match now {
        Some(c) => Some(c),
        None => commit_at(dir, &format!("refs/studio/{slug}/Original"))?,
    };
    if let Some(former) = former.filter(|f| f != to) {
        let before = format!("refs/studio-base-before/{slug}");
        git_in(dir, &["update-ref", &before, &former])?;
    }
    git_in(dir, &["update-ref", &at, to])?;
    Ok(())
}

/// A folder other than `dir` that has `branch` checked out. A folder that was
/// deleted holds nothing.
fn held_elsewhere(at: &Path, branch: &str, dir: &Path) -> Result<Option<PathBuf>> {
    let mine = dir.canonicalize().ok();
    let list = git_in(at, &["worktree", "list", "--porcelain", "-z"])?;
    let mut folder = None;
    for line in list.split('\0') {
        if let Some(path) = line.strip_prefix("worktree ") {
            folder = Path::new(path).canonicalize().ok();
        } else if line.strip_prefix("branch ") == Some(branch) && folder.is_some() && folder != mine
        {
            return Ok(folder);
        }
    }
    Ok(None)
}

fn open_project(repo: &Path, name: &str) -> Result<(Project, Option<String>)> {
    let name = versions::check_name(name)?;
    let repo = repo
        .canonicalize()
        .map_err(|_| crate::StudioError(format!("There is no folder {}", repo.display())))?;
    let head = source_head(&repo)?;
    let dir = projects_dir().join(&name);
    let slug = crate::art::slug(&name);
    let branch = format!("studio/project/{name}");
    let known = format!("refs/heads/{branch}");
    let there = dir.join(".git").exists();
    if let Some(other) = held_elsewhere(if there { &dir } else { &repo }, &known, &dir)? {
        return err(format!(
            "The project “{name}” is open in another projects folder: {}. Nothing was changed.",
            other.display()
        ));
    }
    if there {
        return bring_in(&dir, &name, &head);
    }
    let existed = commit_at(&repo, &known)?.is_some();
    if !existed {
        check_slug(&repo, &name)?;
    }
    std::fs::create_dir_all(projects_dir())?;
    let d = dir.to_string_lossy().into_owned();
    // -f: also when the folder was deleted by hand.
    let mut add = vec!["worktree", "add", "-f", "-q"];
    if existed {
        add.extend([d.as_str(), branch.as_str()]);
    } else {
        add.extend([
            "--no-track",
            "-b",
            branch.as_str(),
            d.as_str(),
            head.as_str(),
        ]);
    }
    git_in(&repo, &add)?;
    let made = format!("Made the project “{name}”.");
    if existed {
        // Not made anew: its base ref and Original stay as they are.
        let (p, said) = bring_in(&dir, &name, &head)?;
        let again =
            format!("Added the project “{name}” again. Its saved versions are still there.");
        return Ok((p, said.or(Some(again))));
    }
    set_base(&dir, &slug, &head)?;
    let p = Project::open(&dir)?;
    versions::mark_original(&p)?;
    Ok((p, Some(made)))
}

/// The files the project and the source's `head` both changed since the base:
/// each with what the base and the project hold.
type Both = Vec<(String, Option<Vec<u8>>, Option<Vec<u8>>)>;

fn both_changed(p: &Project, head: &str) -> Result<Both> {
    let Some(base) = p.base() else {
        return Ok(vec![]);
    };
    let theirs = p.git(&[
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        base,
        head,
        "--",
    ])?;
    let had = crate::made::read(p);
    let mut out = vec![];
    for path in theirs.split_terminator('\0') {
        if path.starts_with(".studio/") {
            continue;
        }
        let was = file_at(p.root(), base, path)?;
        let ours = std::fs::read(p.path(path)).ok();
        if was != ours || had.contains_key(path) {
            out.push((path.to_owned(), was, ours));
        }
    }
    Ok(out)
}

/// After a merge, a file Studio had made as it was is Studio's as it is now.
fn follow(p: &Project, both: Both) -> Result<()> {
    if crate::overrides::readable(p).is_err() {
        return Ok(());
    }
    let had = crate::made::read(p);
    let mut now = had.clone();
    for (path, was, ours) in both {
        let entry = had
            .get(&path)
            .cloned()
            .unwrap_or_else(|| crate::made::value(was.as_deref()));
        if entry == crate::made::value(ours.as_deref()) {
            let is = std::fs::read(p.path(&path)).ok();
            now.insert(path, crate::made::value(is.as_deref()));
        }
    }
    crate::made::apply(p, &crate::made::between(&had, &now), false)
}

fn other_line(dir: &Path, head: &str) -> Result<String> {
    let short = git_in(dir, &["rev-parse", "--short", head])?;
    Ok(format!(
        "{STAYS}. The wallet folder is on another line of work ({}), not on a newer version of it.",
        short.trim()
    ))
}

/// Bring the source's `head` into a project that is there: while nothing is
/// edited yet, or when git can join the two without a question.
fn bring_in(dir: &Path, name: &str, head: &str) -> Result<(Project, Option<String>)> {
    let slug = crate::art::slug(name);
    // A source that does not come after the project's base is never joined.
    // An older one has nothing to bring; one on another line is named.
    if let Some(base) = commit_at(dir, &format!("refs/studio-base/{slug}"))?
        && !ancestor(dir, &base, head)
    {
        let said = if ancestor(dir, head, &base) {
            None
        } else {
            Some(other_line(dir, head)?)
        };
        return Ok((Project::open(dir)?, said));
    }
    if ancestor(dir, head, "HEAD") {
        return joined(dir, &slug, head, None);
    }
    let p = Project::open(dir)?;
    // Files only announced to git (a compare does that) would stop a merge.
    let _ = p.git(&["reset", "-q"]);
    let fresh = journal::entries(&p).is_empty() && versions::list(&p)?.len() <= 1;
    let unsaved = unsaved(&p)?;
    let stays = |more: &str| format!("{STAYS}; newer source did not go in.{more}");
    let save_first = if unsaved {
        " Save a version, then open the project again to try once more."
    } else {
        ""
    };
    // Studio never moves the holder's files from one folder to another, and
    // kept no record of its own edits before the split: such a source goes
    // into an untouched project only (SP-3.5, E-4).
    let Some(manifest) = file_at(dir, head, zones::FILE)? else {
        return Ok((p, Some(stays(save_first))));
    };
    let theirs = Manifest::parse(&manifest)?;
    let folders = |m: &Manifest| {
        (
            m.ui.dir.clone(),
            m.ui.yours_dir.clone(),
            m.ui.art_dir.clone(),
        )
    };
    let moved = folders(&theirs) != folders(p.manifest());
    if (moved || p.look_only()) && !(fresh && !unsaved && ancestor(dir, "HEAD", head)) {
        let more = if moved {
            " It keeps the app's screens or pictures in another folder, and Studio does not move your work there. To work on the newest source, make a new project; this one and its versions stay as they are."
        } else {
            save_first
        };
        return Ok((p, Some(stays(more))));
    }
    // Every file the merge-in may write, before it writes the first.
    let merged = p.git(&["diff", "--name-only", "-z", "--no-renames", "HEAD", head])?;
    let record = crate::made::path();
    journal::no_links(
        &p,
        merged
            .split_terminator('\0')
            .chain([record.as_str(), "studio-exports/core"]),
    )?;
    let mut same = Vec::new();
    if let Some(words) = in_the_way(&p, head, &mut same)? {
        let said = stays(&words);
        return Ok((p, Some(said)));
    }
    if fresh {
        if p.git(&["merge", "-q", "--ff-only", head]).is_ok() {
            let at = format!("refs/studio/{slug}/Original");
            // Before the base ref moves, so that the former base is kept.
            let done = joined(dir, &slug, head, Some(NEWEST))?;
            p.git(&["update-ref", &at, "HEAD"])?;
            return Ok(done);
        }
    } else {
        // git refuses by itself when the same file has unsaved edits.
        let ours = both_changed(&p, head)?;
        let m = format!("Bring the newest source into the project {name}");
        let mut merge = versions::WHO.to_vec();
        merge.extend(["merge", "-q", "--no-edit", "-m", &m, head]);
        if p.git(&merge).is_ok() {
            follow(&p, ours)?;
            return joined(dir, &slug, head, Some(JOINED));
        }
        let _ = p.git(&["merge", "--abort"]);
        // The end of a merge takes these away with the source's own.
        for (path, bytes) in &same {
            if p.path(path).symlink_metadata().is_err() {
                journal::put(&p, path, Some(bytes))?;
            }
        }
    }
    let more = stays(save_first);
    Ok((p, Some(more)))
}

/// A file git does not track where a merge-in puts a new file: the words that
/// say which. git takes an ignored one away without a word. `same` gets those
/// that hold what the source has: they are not in the way.
fn in_the_way(
    p: &Project,
    head: &str,
    same: &mut Vec<(String, Vec<u8>)>,
) -> Result<Option<String>> {
    let dir = p.root();
    // What the merge would leave, also under a folder the source has renamed;
    // git ends with 1 when it could not join everything.
    let out = run_git(
        dir,
        &["merge-tree", "--write-tree", "--no-messages", "HEAD", head],
    )?;
    let said = String::from_utf8_lossy(&out.stdout);
    let Some(tree) = said
        .lines()
        .next()
        .filter(|_| matches!(out.status.code(), Some(0 | 1)))
    else {
        return err(format!(
            "git merge-tree failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    };
    let new = p.git(&[
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=A",
        "HEAD",
        tree,
    ])?;
    for path in new.split_terminator('\0') {
        for at in Path::new(path).ancestors() {
            let Ok(meta) = dir.join(at).symlink_metadata() else {
                continue;
            };
            let at = at.to_string_lossy();
            if at.is_empty() || meta.is_dir() && at != path {
                break;
            }
            // Of a folder where a file goes: what in it git does not track.
            let other = p.git(&["--literal-pathspecs", "ls-files", "-o", "-z", "--", &at])?;
            let Some(mine) = other.split_terminator('\0').next() else {
                break;
            };
            let ignored = git_in(dir, &["check-ignore", "-q", "--", mine]).is_ok();
            if ignored
                && meta.is_file()
                && at == path
                && let Some(theirs) = file_at(dir, tree, path)?
                && std::fs::read(dir.join(path)).is_ok_and(|b| b == theirs)
            {
                same.push((path.to_owned(), theirs));
                break;
            }
            let why = if ignored { " that git ignores" } else { "" };
            let yours = if mine == at {
                format!("one of your own there{why}")
            } else {
                format!(
                    "a file of your own there, {mine},{}",
                    if ignored { why } else { "" }
                )
            };
            return Ok(Some(format!(
                " It has a file {at}, and you have {yours}. Move yours to another place, then open the project again."
            )));
        }
    }
    Ok(None)
}

/// Edits that no saved version holds: what differs from HEAD in the folders a
/// version holds, new files too (ignored ones do not count).
fn unsaved(p: &Project) -> Result<bool> {
    let mut args: Vec<String> = ["status", "--porcelain", "-z", "--untracked-files=all", "--"]
        .map(str::to_owned)
        .into();
    args.extend(versions::source_dirs(p));
    args.push(crate::project::STUDIO_DIR.to_owned());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(!p.git(&args)?.is_empty())
}

/// The base moves to `head`: the project as it is under it, with a work order
/// for each file of the holder's that is in the core now.
fn joined(
    dir: &Path,
    slug: &str,
    head: &str,
    said: Option<&str>,
) -> Result<(Project, Option<String>)> {
    let at = format!("refs/studio-base/{slug}");
    let moves = commit_at(dir, &at)?.as_deref() != Some(head);
    set_base(dir, slug, head)?;
    // The new base may have another manifest.
    let p = Project::open(dir)?;
    if moves {
        crate::overrides::moved_into_core(&p)?;
    }
    Ok((p, said.map(str::to_owned)))
}
