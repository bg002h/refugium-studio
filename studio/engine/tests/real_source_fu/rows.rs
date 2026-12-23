//! Rows of the follow-ups closed in P0 S11.
use super::*;

/// The project's base commit changed, and the base ref with it.
fn base_with(p: &Project, file: &str, f: impl FnOnce(String) -> String) -> Project {
    let was = p.read(file).unwrap();
    let now = f(was.clone());
    assert_ne!(was, now, "the plant changed nothing");
    std::fs::write(p.path(file), now).unwrap();
    git(p.root(), &["commit", "-qm", "planted", "--", file]);
    git(p.root(), &["update-ref", &base_ref(p), "HEAD"]);
    Project::open(p.root()).unwrap()
}

/// What git says in `root`, without the line end.
fn said(root: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {o:?}");
    String::from_utf8(o.stdout).unwrap().trim().to_owned()
}

fn base_ref(p: &Project) -> String {
    let dir = p.root().file_name().unwrap().to_string_lossy().into_owned();
    format!("refs/studio-base/{}", studio_engine::art::slug(&dir))
}

#[test]
fn fu_a_branch_named_like_the_base_ref_is_not_the_base() {
    let p = project("fu-dwim");
    let base = p.base().unwrap().to_owned();
    let original = base_ref(&p).replace("refs/studio-base/", "refs/studio/") + "/Original";
    git(p.root(), &["update-ref", &original, &base]);
    git(p.root(), &["commit", "--allow-empty", "-qm", "later"]);
    git(p.root(), &["branch", &base_ref(&p)]);
    git(p.root(), &["update-ref", "-d", &base_ref(&p)]);
    assert_eq!(Project::open(p.root()).unwrap().base(), Some(base.as_str()));
}

#[test]
fn fu_a_replace_ref_does_not_change_what_the_base_holds() {
    let p = project("fu-replace");
    let base = p.base().unwrap().to_owned();
    let free = "crates/refugium-words/src/wizard.rs";
    let zone = p.manifest().zone_of(free);
    // A commit whose manifest puts that file in the core, put in the base's place.
    let manifest = p.read("studio-base.toml").unwrap();
    let planted = format!("{manifest}\n[[zone]]\nglob = \"{free}\"\nzone = \"core\"\n");
    let planted = planted.replacen(
        "[[zone]]",
        &format!("[[zone]]\nglob = \"{free}\"\nzone = \"core\"\n\n[[zone]]"),
        1,
    );
    std::fs::write(p.path("studio-base.toml"), planted).unwrap();
    git(
        p.root(),
        &["commit", "-qm", "planted", "--", "studio-base.toml"],
    );
    git(p.root(), &["replace", &base, "HEAD"]);
    let now = Project::open(p.root()).unwrap();
    assert_eq!(now.manifest().zone_of(free), zone);
}

#[test]
fn fu_a_promoted_screen_goes_before_a_catch_all_arm() {
    let p = project("fu-arm");
    let p = base_with(&p, SHELL_RS, |s| {
        let at = s.find("pub fn from_ui(r: ui::Route) -> Route {").unwrap();
        let end = at + s[at..].find("\n    }\n}").unwrap();
        format!("{}\n        _ => Route::Plates,{}", &s[..end], &s[end..])
    });
    two_screens(&p);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let s = p.read(SHELL_RS).unwrap();
    let new = s.find("ui::Route::YourMine => Route::YourMine,").unwrap();
    let all = s.find("_ => Route::Plates,").unwrap();
    assert!(new < all, "the new arm is never reached");
}

#[test]
fn fu_a_moved_order_shows_the_diff_whatever_git_is_set_to() {
    let src = s8_source("fu-prefix");
    let p = made(&src, "a");
    let (to_core, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &to_core, "Mine here"]);
    ran(&p, &["save", "v1"]);
    git(&src, &["config", "diff.noprefix", "true"]);
    s8_zones(&src, &[(S8_START, "zone = \"core\"")]);
    studio_engine::projects::open_or_make(&src, "a").unwrap();
    let orders = s8_orders(&p);
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert!(
        orders[0].contains(&format!("\n--- a/{S8_START}\n+++ b/{S8_START}\n")),
        "{}",
        orders[0]
    );
}

#[test]
fn fu_a_reason_of_digits_counts_for_the_zone_check() {
    let p = project("fu-digits");
    hand(&p, SHELL_RS, "// mine\n");
    ran(&p, &["confirm", SHELL_RS, "--override", "1234"]);
    assert!(zone_check(&p).contains("zone check: PASS"));
}

#[test]
fn fu_a_link_or_a_nested_repository_has_no_buttons_and_says_to_take_it_away() {
    let p = s7_project("fu-link");
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fu-link-outside");
    std::fs::write(&outside, "// outside\n").unwrap();
    // In a Warned folder: a link of the holder's and a repository of its own.
    let link = "crates/refugium-words/src/linked.rs";
    let nest = "crates/refugium-words/src/nest";
    std::os::unix::fs::symlink(&outside, p.path(link)).unwrap();
    std::fs::create_dir_all(p.path(nest)).unwrap();
    git(&p.path(nest), &["init", "-q"]);
    std::fs::write(p.path(nest).join("own.txt"), "own\n").unwrap();
    git(&p.path(nest), &["add", "own.txt"]);
    git(
        &p.path(nest),
        &[
            "-c",
            "user.name=a",
            "-c",
            "user.email=a@invalid",
            "commit",
            "-qm",
            "own",
        ],
    );
    // And a file of the core that a link took the place of.
    let core = S8_THREE[2];
    std::fs::remove_file(p.path(core)).unwrap();
    std::os::unix::fs::symlink(&outside, p.path(core)).unwrap();

    let rows: Vec<_> = studio_engine::overrides::review(&p)
        .into_iter()
        .filter(|r| r.group == "Needs a decision")
        .collect();
    let mut texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    texts.sort_unstable();
    let said = |path: &str| {
        format!(
            "{path} is a link or a repository of its own, and Studio cannot keep it. Take it away, and put a plain file there if you need one."
        )
    };
    let mut want = [said(link), said(nest), said(core)];
    want.sort_unstable();
    assert_eq!(texts, want);
    for r in &rows {
        assert!(!studio_engine::overrides::can_keep(r), "{r:?}");
        assert!(!studio_engine::overrides::can_put_back(r), "{r:?}");
        assert!(!studio_engine::overrides::in_the_core(r), "{r:?}");
    }
    // The build says the same of the one in the Warned folder.
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains(&said(link)), "{out}");
}

#[test]
fn fu_a_reason_that_starts_with_two_dashes_is_refused_by_button_and_write() {
    let p = project("fu-dashes");
    let (id, _) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    let given = "--because";
    assert_eq!(studio_engine::overrides::why_not(given), "Say why first.");
    let q = p.clone().with_override(given.into(), Via::Window);
    assert!(ops::set_text(&q, &id, "Stop", false).is_err());
    assert!(before == bytes(&p), "something was written");
    assert!(records(&p).is_empty());
}

#[test]
fn fu_b_promoted_screen_goes_before_a_named_catch_all_arm() {
    for (i, arm) in [
        "other => Route::Plates",
        "ui::Route::Plates | other => Route::Plates",
    ]
    .into_iter()
    .enumerate()
    {
        let p = project(&format!("fu-named-arm-{i}"));
        let p = base_with(&p, SHELL_RS, |s| {
            let at = s.find("pub fn from_ui(r: ui::Route) -> Route {").unwrap();
            let end = at + s[at..].find("\n    }\n}").unwrap();
            format!("{}\n        {arm},{}", &s[..end], &s[end..])
        });
        two_screens(&p);
        ran(&p, &with_why(&["promote-screen", "your-mine"]));
        let s = p.read(SHELL_RS).unwrap();
        let new = s.find("ui::Route::YourMine => Route::YourMine,").unwrap();
        let all = s.find(arm).unwrap();
        assert!(new < all, "{arm}: the new arm is never reached");
    }
}

#[test]
fn fu_b_replace_refs_do_not_change_what_versions_and_the_zone_check_see() {
    // The file of a saved version, read by the list of versions.
    let p = project("fu-replace-calls");
    let free = "crates/refugium-words/src/wizard.rs";
    hand(&p, free, "// mine\n");
    ran(&p, &["save", "v1"]);
    let v1 = studio_engine::versions::commit_of(&p, "v1").unwrap();
    let was = said(p.root(), &["rev-parse", &format!("{v1}:{free}")]);
    let base = p.base().unwrap();
    let other = said(p.root(), &["rev-parse", &format!("{base}:{free}")]);
    assert_ne!(was, other, "the plant changed nothing");
    git(p.root(), &["replace", &was, &other]);
    let list = studio_engine::versions::list(&p).unwrap();
    assert!(list.iter().any(|v| v.name == "v1" && v.current), "{v1}");
    // The base, read by the zone script: what `confirm` keeps.
    let p = project("fu-replace-script");
    let base = p.base().unwrap().to_owned();
    hand(&p, SHELL_RS, "// mine\n");
    let now = said(p.root(), &["stash", "create"]);
    git(p.root(), &["replace", &base, &now]);
    ran(&p, &["confirm", SHELL_RS, "--override", "mine"]);
}

#[test]
fn fu_b_confirm_without_a_reason_says_how_to_give_one() {
    let p = project("fu-confirm-why");
    hand(&p, SAVE_LOAD, "// mine\n");
    let before = bytes(&p);
    let (code, out) = cli(&p, &["confirm", SAVE_LOAD]);
    assert_eq!(
        (code, out),
        (
            Some(3),
            format!(
                "Not made: {SAVE_LOAD} has a change to the wallet program's code that handles passwords and passphrases.\nKeeping it needs a reason. Run it again with --override \"WHY\" (the reason is kept and shown for review).\n"
            )
        )
    );
    assert!(before == bytes(&p), "something was written");
}

#[test]
fn fu_b_undo_of_a_removed_new_file_gives_its_mode_back() {
    use std::os::unix::fs::PermissionsExt as _;
    let p = project("fu-undo-mode");
    let extra = "crates/mr-gui/src/p0_extra.rs";
    std::fs::write(p.path(extra), "// new\n").unwrap();
    std::fs::set_permissions(p.path(extra), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mode = || {
        std::fs::metadata(p.path(extra))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    ran(&p, &["revert-path", extra]);
    ran(&p, &["undo"]);
    assert_eq!(mode(), 0o755);
    ran(&p, &["redo"]);
    ran(&p, &["undo"]);
    assert_eq!(mode(), 0o755);
}
