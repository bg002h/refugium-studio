//! A promotion changes both the app and the screen source. Its trial runs
//! outside the live project, with the same base and the exact proposed files.
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::journal::{self, Files};
use crate::project::{Project, Result, err, git_in};
use crate::projects::run_dir;

const CHANGED: &str = "The project changed while this question was open. Make the change again.";

fn folder(p: &Project) -> PathBuf {
    run_dir(p).join("promotion-source")
}

/// No other edit can be trying a promotion while we hold this turn.
pub(crate) fn on_open(p: &Project) -> Result<()> {
    let dir = folder(p);
    if dir.try_exists()? {
        if run_dir(p).is_symlink() || dir.is_symlink() {
            return err("Studio cannot clean a linked screen-check folder.");
        }
        // Whoever has the turn may be drawing from it: then it is no leftover.
        let Some(_turn) = journal::try_lock(p)? else {
            return Ok(());
        };
        if dir.try_exists()? {
            fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}

/// Capture tracked files and local additions, including ignored inputs the
/// source can read. Leave out history, exports and build products.
fn inputs(p: &Project) -> Result<BTreeSet<String>> {
    let dirs = crate::versions::source_dirs(p);
    let mut args = vec![
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        ".cargo",
        "Cargo.lock",
        "Cargo.toml",
        "rust-toolchain.toml",
        "studio-base.toml",
        "design/assets",
        "studio",
        "third_party",
        "scripts",
        "ci",
    ];
    args.extend(dirs.iter().map(String::as_str));
    let mut files: BTreeSet<_> = p
        .git(&args)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect();
    files.extend(crate::versions::ignored_in(p, |args| p.git(args))?);
    Ok(files)
}

/// Bind the question to both sides, including other screens and drawing code.
/// When making a copy, hash the very bytes copied, with no second read.
fn stamp(p: &Project, files: &Files, copy: Option<&Path>) -> Result<String> {
    let mut h = Sha256::new();
    h.update(p.base().unwrap_or_default());
    let names = inputs(p)?;
    journal::no_links(p, names.iter().map(String::as_str))?;
    for rel in names {
        let from = p.path(&rel);
        if !from.try_exists()? {
            continue;
        }
        if !from.symlink_metadata()?.is_file() {
            return err(format!("Studio cannot check {rel} as a source file."));
        }
        let bytes = fs::read(&from)?;
        h.update(rel.as_bytes());
        h.update([0]);
        h.update(Sha256::digest(&bytes));
        if let Some(root) = copy {
            let to = root.join(&rel);
            fs::create_dir_all(to.parent().unwrap())?;
            fs::write(&to, bytes)?;
            fs::set_permissions(&to, from.metadata()?.permissions())?;
        }
    }
    for line in crate::drawn::seal(files) {
        h.update([0]);
        h.update(line.as_bytes());
    }
    Ok(format!("{:x}", h.finalize()))
}

pub(crate) fn question(p: &Project, files: &Files) -> Result<Project> {
    let mut q = p.clone();
    q.promotion = Some(stamp(p, files, None)?);
    if let Some(a) = p.given_override().and_then(|o| o.shown.as_ref())
        && a.promotion != q.promotion
    {
        return err(CHANGED);
    }
    Ok(q)
}

pub(crate) fn unchanged(p: &Project, files: &Files) -> Result<()> {
    if let Some(was) = &p.promotion
        && *was != stamp(p, files, None)?
    {
        return err(CHANGED);
    }
    Ok(())
}

pub(crate) struct Candidate(PathBuf);

impl Candidate {
    pub(crate) fn prepare(p: &Project, files: &Files) -> Result<(Self, Project)> {
        let root = folder(p);
        if run_dir(p).is_symlink() {
            return err("Studio cannot prepare the screen in a linked run folder.");
        }
        fs::create_dir_all(run_dir(p))?;
        fs::create_dir(&root)?;
        let guard = Self(root.clone());
        // The renderer opens its source as a project too. Borrow only the
        // object database, never the live worktree or its index.
        let base = p
            .base()
            .ok_or_else(|| crate::StudioError("This project has no base.".into()))?;
        p.git(&[
            "clone",
            "-q",
            "--no-checkout",
            "--shared",
            ".",
            &root.to_string_lossy(),
        ])?;
        git_in(
            &root,
            &["update-ref", "refs/studio-base/promotion-source", base],
        )?;
        if Some(stamp(p, files, Some(&root))?) != p.promotion {
            return err(CHANGED);
        }
        let mut copy = Project::open_copy(&root, p)?;
        copy.preview_target = Some(run_dir(p).join("target"));
        copy.promotion.clone_from(&p.promotion);
        for (rel, (_, after)) in files {
            journal::put(&copy, rel, after.as_deref())?;
        }
        Ok((guard, copy))
    }
}

impl Drop for Candidate {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
