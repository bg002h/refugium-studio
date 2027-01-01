//! The fresh project every engine test edits (moved from `real_source.rs`).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use studio_engine::Project;

/// A file of the wallet's core that a test may write.
pub const CORE_FILE: &str = "crates/refugium-view/src/p0_fixture.rs";

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (f, t) = (e.path(), to.join(e.file_name()));
        if f.is_dir() {
            copy(&f, &t);
        } else {
            std::fs::copy(&f, &t).unwrap();
        }
    }
}

/// `mr-studio`, told nothing about who runs it: the shell of a builder may
/// itself be an agent's.
pub fn studio() -> Command {
    // Only the engine's own tests have the program built beside them.
    let mut c = Command::new(option_env!("CARGO_BIN_EXE_mr-studio").unwrap_or("mr-studio"));
    for var in [
        "STUDIO_AGENT",
        "AI_AGENT",
        "CLAUDECODE",
        "STUDIO_HIDDEN",
        "STUDIO_TERMINAL",
    ] {
        c.env_remove(var);
    }
    c
}

pub fn git(root: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// What the project's base commit holds.
#[derive(Clone, Copy)]
pub struct Base {
    /// `refs/studio-base/<slug>` is set.
    pub base_ref: bool,
    /// `studio-base.toml` is there.
    pub manifest: bool,
}

/// A fresh project holding the real UI and the real text source.
pub fn project(name: &str) -> Project {
    project_with(
        name,
        Base {
            base_ref: true,
            manifest: true,
        },
    )
}

pub fn project_with(name: &str, base: Base) -> Project {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("studio-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    // And the copy an earlier run built it in.
    let _ = std::fs::remove_dir_all(root.with_file_name(format!(".build-studio-{name}")));
    for d in [
        "crates/mr-gui-ui/ui",
        "crates/mr-gui/src",
        "crates/refugium-view/src",
        "crates/refugium-words/src",
        "crates/refugium-bridge/src",
        "studio/library/art",
    ] {
        // A base with no manifest is a source from before the split: the
        // skin is where it was then.
        let to = match d {
            "crates/mr-gui-ui/ui" if !base.manifest => "crates/mr-gui/ui",
            d => d,
        };
        copy(&repo().join(d), &root.join(to));
    }
    std::fs::copy(
        repo().join("studio/library/index.json"),
        root.join("studio/library/index.json"),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::copy(
        repo().join("scripts/studio-zone-check.sh"),
        root.join("scripts/studio-zone-check.sh"),
    )
    .unwrap();
    let mut paths = vec!["crates", "scripts"];
    if base.manifest {
        std::fs::copy(
            repo().join("studio-base.toml"),
            root.join("studio-base.toml"),
        )
        .unwrap();
        paths.push("studio-base.toml");
    }
    git(&root, &["init", "-q"]);
    git(&root, &[&["add", "-A", "--"], &paths[..]].concat());
    git(&root, &["commit", "-qm", "base"]);
    // The project's name is its folder's.
    let slug = studio_engine::art::slug(&format!("studio-{name}"));
    let at = if base.base_ref {
        format!("refs/studio-base/{slug}")
    } else {
        // A project made before P0 has its Original and no base ref.
        format!("refs/studio/{slug}/Original")
    };
    git(&root, &["update-ref", &at, "HEAD"]);
    Project::open(&root).unwrap()
}
