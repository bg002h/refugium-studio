//! Rows of the S8 review's fix texts.
use super::*;

const NEW_RS: &str = "crates/refugium-words/src/extra.rs";

/// Review's lines that want a decision; its other two lists are not asked here.
fn needs(p: &Project) -> Vec<String> {
    studio_engine::overrides::review(p)
        .into_iter()
        .filter(|r| r.group == "Needs a decision")
        .map(|r| r.text)
        .collect()
}

fn open_said(src: &Path, name: &str) -> std::result::Result<Option<String>, String> {
    studio_engine::projects::open_or_make(src, name)
        .map(|x| x.1)
        .map_err(|e| e.0)
}

/// Git takes an ignored file away without a word when a merge brings one of its name.
#[test]
fn regression_an_ignored_file_in_the_way_stops_the_merge_in() {
    let src = s8_source("regression-way");
    for name in ["fresh", "edited", "folder", "same"] {
        let p = made(&src, name);
        if name == "edited" {
            ran(&p, &["new-screen", "Mine"]);
            ran(&p, &["save", "v1"]);
        }
    }
    std::fs::write(
        src.join(".git/info/exclude"),
        "/studio/\nextra.rs\n/crates/notes\n",
    )
    .unwrap();
    let at = |name: &str| studio_engine::projects::projects_dir().join(name);
    for name in ["fresh", "edited"] {
        std::fs::write(at(name).join(NEW_RS), "// mine\n").unwrap();
    }
    std::fs::write(at("folder").join("crates/notes"), "mine\n").unwrap();
    std::fs::write(at("same").join(NEW_RS), "// theirs\n").unwrap();
    std::fs::create_dir_all(src.join("crates/notes")).unwrap();
    std::fs::write(src.join("crates/notes/a.txt"), "theirs\n").unwrap();
    std::fs::write(src.join(NEW_RS), "// theirs\n").unwrap();
    git(&src, &["add", "-f", "--", NEW_RS, "crates/notes/a.txt"]);
    git(&src, &["commit", "-qm", "extra"]);
    for (name, file) in [
        ("fresh", NEW_RS),
        ("edited", NEW_RS),
        ("folder", "crates/notes"),
    ] {
        let p = Project::open(&at(name)).unwrap();
        let was = s8_stands(&src, &p, name);
        let want = format!(
            "{S8_STAYS} It has a file {file}, and you have one of your own there that git ignores. Move yours to another place, then open the project again."
        );
        assert_eq!(open_said(&src, name), Ok(Some(want)), "{name}");
        assert!(was == s8_stands(&src, &p, name), "{name}");
        // The way out, as the line says it.
        std::fs::rename(
            p.path(file),
            s8_outside(&format!("way-{name}")).join("mine"),
        )
        .unwrap();
        let went = if name == "edited" {
            S8_JOINED
        } else {
            S8_NEWEST
        };
        assert_eq!(open_said(&src, name), Ok(Some(went.into())), "{name}");
    }
    assert_eq!(open_said(&src, "same"), Ok(Some(S8_NEWEST.into())));
}

/// What the holder has at a place where a merge puts a file: a file git does
/// not track and does not ignore, one in a folder the source turns into a file,
/// and one in a folder the source renamed.
#[test]
fn regression_a_file_of_the_holders_is_never_taken_by_a_merge_in() {
    let src = s8_source("regression-hold");
    let gone = "crates/notes/a.txt";
    let (old_a, old_b) = ("crates/old/a.txt", "crates/old/b.txt");
    for f in [gone, old_a, old_b] {
        std::fs::create_dir_all(src.join(f).parent().unwrap()).unwrap();
        std::fs::write(src.join(f), format!("{f}\n")).unwrap();
    }
    git(&src, &["add", "-f", "--", "crates/notes", "crates/old"]);
    git(&src, &["commit", "-qm", "folders"]);
    for name in ["plain", "inside", "renamed"] {
        let p = made(&src, name);
        if name == "renamed" {
            std::fs::write(p.path("crates/old/new.txt"), "saved\n").unwrap();
            ran(&p, &["save", "v1"]);
        }
    }
    std::fs::write(src.join(".git/info/exclude"), "/studio/\n*.mine\nnew.txt\n").unwrap();
    let at = |name: &str| studio_engine::projects::projects_dir().join(name);
    std::fs::write(at("plain").join(NEW_RS), "// mine\n").unwrap();
    std::fs::write(at("inside").join("crates/notes/x.mine"), "mine\n").unwrap();
    std::fs::create_dir_all(at("renamed").join("crates/new")).unwrap();
    std::fs::write(at("renamed").join("crates/new/new.txt"), "mine\n").unwrap();

    std::fs::write(src.join(NEW_RS), "// theirs\n").unwrap();
    git(&src, &["rm", "-rq", "--", "crates/notes"]);
    std::fs::write(src.join("crates/notes"), "theirs\n").unwrap();
    git(&src, &["mv", "crates/old", "crates/new"]);
    git(&src, &["add", "-f", "--", NEW_RS, "crates/notes"]);
    git(&src, &["commit", "-qm", "moved"]);

    let ignored = " that git ignores";
    for (name, has, mine, why) in [
        (
            "plain",
            format!("{NEW_RS}, and you have one of your own there"),
            NEW_RS,
            "",
        ),
        (
            "inside",
            "crates/notes, and you have a file of your own there, crates/notes/x.mine,".to_owned(),
            "crates/notes/x.mine",
            ignored,
        ),
        (
            "renamed",
            "crates/new/new.txt, and you have one of your own there".to_owned(),
            "crates/new/new.txt",
            ignored,
        ),
    ] {
        let p = Project::open(&at(name)).unwrap();
        let bytes = std::fs::read(p.path(mine)).unwrap();
        let was = s8_stands(&src, &p, name);
        let want = format!(
            "{S8_STAYS} It has a file {has}{why}. Move yours to another place, then open the project again."
        );
        assert_eq!(open_said(&src, name), Ok(Some(want)), "{name}");
        assert!(was == s8_stands(&src, &p, name), "{name}");
        assert_eq!(std::fs::read(p.path(mine)).unwrap(), bytes, "{name}");
        // The way on, as the line says it.
        std::fs::rename(p.path(mine), s8_outside(&format!("hold-{name}")).join("it")).unwrap();
        let said = open_said(&src, name).unwrap().unwrap();
        if name == "renamed" {
            // git asks about the file saved in the folder that moved: nothing
            // of the holder's is taken, and the project stays.
            assert!(said.starts_with(S8_STAYS), "{said}");
        } else {
            assert_eq!(said, S8_NEWEST, "{name}");
        }
    }
}

/// A load that writes over or removes a file git ignores says which.
#[test]
fn regression_load_names_an_ignored_file_it_takes() {
    let p = s7_project("regression-load-ignored");
    std::fs::write(p.path(NEW_RS), "// v1\n").unwrap();
    ran(&p, &["save", "v1"]);
    std::fs::remove_file(p.path(NEW_RS)).unwrap();
    ran(&p, &["new-screen", "Later"]);
    ran(&p, &["save", "v2"]);
    std::fs::write(p.path(".git/info/exclude"), "/studio/\nextra.rs\n").unwrap();
    for (version, did, after) in [
        ("v1", "wrote over it", Some("// v1\n")),
        ("Original", "removed it", None),
    ] {
        std::fs::write(p.path(NEW_RS), "// mine\n").unwrap();
        let out = ran(&p, &["load", version]);
        let note = format!(
            "\n  Note: {NEW_RS} is a file of yours that git ignores; the load {did}. Undo brings it back."
        );
        assert!(out.contains(&note), "{out}");
        assert_eq!(
            std::fs::read_to_string(p.path(NEW_RS)).ok().as_deref(),
            after
        );
        ran(&p, &["undo"]);
        assert_eq!(
            std::fs::read_to_string(p.path(NEW_RS)).unwrap(),
            "// mine\n"
        );
    }
    // The same file when git does not ignore it: it is named too.
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    for version in ["v1", "Original"] {
        std::fs::write(p.path(NEW_RS), "// mine\n").unwrap();
        let out = ran(&p, &["load", version]);
        assert!(out.contains(NEW_RS), "{version}: {out}");
        ran(&p, &["undo"]);
    }
}

/// Pictures of every type the art library takes go into a version.
#[test]
fn regression_an_ignored_picture_is_found_and_saved() {
    let p = s7_project("regression-pictures");
    std::fs::write(
        p.path(".git/info/exclude"),
        "/studio/\n*.jpg\n*.jpeg\n*.PNG\n",
    )
    .unwrap();
    let art = "crates/mr-gui-ui/ui/studio-art";
    std::fs::create_dir_all(p.path(art)).unwrap();
    let files = ["a.jpg", "b.jpeg", "c.PNG"].map(|f| format!("{art}/{f}"));
    for f in &files {
        std::fs::write(p.path(f), "picture").unwrap();
    }
    assert_eq!(needs(&p), files.clone().map(|f| s8_by_hand(&f)));
    ran(&p, &["save", "v1"]);
    for f in &files {
        assert_eq!(git_show(p.root(), "HEAD", f), "picture", "{f}");
    }
}

/// The checkout a project was last opened from is gone.
#[test]
fn regression_the_pictures_link_is_made_anew() {
    let src = s8_source("regression-mine");
    let p = made(&src, "a");
    let mine = p.path("studio/library/mine");
    std::fs::remove_file(&mine).unwrap();
    let gone = s8_outside("regression-mine").join("wt/studio/library/mine");
    std::os::unix::fs::symlink(gone, &mine).unwrap();
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    s8_source_adds(&src, S8_CORE);
    let was = rev(&src, "refs/studio-base/a");
    let said = open_said(&src, "a");
    println!("base moved {}", was != rev(&src, "refs/studio-base/a"));
    assert_eq!(said, Ok(Some(S8_JOINED.into())));
    let all = src.join("studio/library/mine").canonicalize().unwrap();
    assert_eq!(mine.canonicalize().unwrap(), all);
    // The folder itself is gone.
    std::fs::remove_dir(&all).unwrap();
    assert_eq!(open_said(&src, "a"), Ok(None));
    assert_eq!(mine.canonicalize().unwrap(), all);
    // A link of the holder's own stays.
    let own = s8_outside("regression-mine").join("disk/pictures");
    std::fs::remove_file(&mine).unwrap();
    std::os::unix::fs::symlink(&own, &mine).unwrap();
    assert_eq!(open_said(&src, "a"), Ok(None));
    assert_eq!(std::fs::read_link(&mine).unwrap(), own);
}

/// `confirm` keeps no file mode, so Review does not ask for a reason.
#[test]
fn regression_review_of_a_mode_change_alone() {
    use std::os::unix::fs::PermissionsExt;
    let p = s7_project("regression-mode");
    let spaced = "crates/refugium-words/src/shell.rs";
    for f in [SAVE_LOAD, spaced, S8_START] {
        std::fs::set_permissions(p.path(f), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let rows: Vec<_> = studio_engine::overrides::review(&p)
        .into_iter()
        .filter(|r| r.group == "Needs a decision")
        .collect();
    let cmd = p.command();
    for r in &rows {
        // In the window: no "Keep it", which `confirm` would refuse.
        assert!(!studio_engine::overrides::can_keep(r), "{r:?}");
        assert!(studio_engine::overrides::can_put_back(r), "{r:?}");
        // None of the three is in the core, so none asks about it.
        assert!(!studio_engine::overrides::in_the_core(r), "{r:?}");
        assert_eq!(
            r.text,
            format!(
                "Only the permissions of {0} changed, and that cannot be kept. To put them back, run: {cmd} revert-path {0}",
                r.path
            )
        );
    }
    assert_eq!(rows.len(), 3, "{rows:?}");
    for r in &rows {
        ran(&p, &["revert-path", &r.path]);
    }
    assert_eq!(needs(&p), [S8_NOTHING]);
}

/// A merge-in that git gives up leaves an ignored file of the holder's there,
/// also one that holds what the source has.
#[test]
fn regression_an_ignored_file_with_the_sources_bytes_stays_when_git_gives_up() {
    let src = s8_source("regression-same");
    let p = made(&src, "a");
    let (id, old) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    ran(&p, &["save", "v1"]);
    std::fs::write(src.join(".git/info/exclude"), "/studio/\nextra.rs\n").unwrap();
    std::fs::write(p.path(NEW_RS), "// same\n").unwrap();
    let line = std::fs::read_to_string(src.join(S8_START)).unwrap();
    let theirs = swap(&line, &format!("\"{old}\""), "\"Theirs\"");
    std::fs::write(src.join(S8_START), theirs).unwrap();
    std::fs::write(src.join(NEW_RS), "// same\n").unwrap();
    git(&src, &["add", "-f", "--", NEW_RS, S8_START]);
    git(&src, &["commit", "-qm", "both"]);
    let was = s8_stands(&src, &p, "a");
    assert_eq!(open_said(&src, "a"), Ok(Some(S8_STAYS.to_owned())));
    assert!(was == s8_stands(&src, &p, "a"));
}

/// A row leads to the part its own record names.
#[test]
fn regression_a_review_row_has_the_part_of_its_record() {
    let src = s8_source("regression-part");
    s8_zones(
        &src,
        &[(S8_INTRO, "zone = \"warned\"\nkind = \"funds-words\"")],
    );
    let p = made(&src, "a");
    let (id, _) = slint_words(&p, S8_INTRO, false);
    ran(&p, &with_why(&["text", &id, "Mine here"]));
    let part = field(&records(&p)[0], "address").to_owned();
    assert!(part.contains('#'), "{part}");
    hand(&p, S8_INTRO, "// by hand\n");
    hand(&p, SAVE_LOAD, "// by hand\n");
    let rows: Vec<_> = studio_engine::overrides::review(&p)
        .into_iter()
        .filter(|r| r.group == "Needs a decision")
        .map(|r| (r.path, r.address))
        .collect();
    assert_eq!(
        rows,
        [
            (S8_INTRO.to_owned(), part),
            (SAVE_LOAD.to_owned(), String::new())
        ]
    );
}

/// A version that holds a link, or a change of permissions alone, is not the
/// project as it is: what build prints can be followed to a build.
#[test]
fn regression_a_version_with_a_link_or_a_mode_can_be_built_in_the_end() {
    use std::os::unix::fs::PermissionsExt;
    for kind in ["link", "mode", "both"] {
        let p = s7_project(&format!("regression-old-{kind}"));
        let bytes = std::fs::read(p.path(SAVE_LOAD)).unwrap();
        if kind == "mode" {
            std::fs::set_permissions(p.path(SAVE_LOAD), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        } else {
            let to = s8_outside(&format!("regression-old-{kind}")).join("it");
            std::fs::write(&to, &bytes).unwrap();
            std::fs::remove_file(p.path(SAVE_LOAD)).unwrap();
            std::os::unix::fs::symlink(&to, p.path(SAVE_LOAD)).unwrap();
        }
        if kind == "both" {
            hand(&p, SHELL_RS, "// by hand\n");
        }
        ran(&p, &["save", "v1"]);
        std::fs::remove_file(p.path(SAVE_LOAD)).unwrap();
        std::fs::write(p.path(SAVE_LOAD), &bytes).unwrap();
        ran(&p, &["new-screen", "Later"]);
        ran(&p, &["save", "newer"]);

        let (code, out) = cli(&p, &["build", "v1"]);
        let cmd = cmd_of(&p);
        let odd = format!(
            "  {SAVE_LOAD} is a link or a repository of its own, or only its permissions changed; load leaves it as you have it now.\n"
        );
        let then = if kind == "both" {
            format!("then {cmd} confirm <path> --override \"WHY\" for each other path above, ")
        } else {
            String::new()
        };
        assert_eq!(code, Some(3), "{out}");
        assert!(out.contains(&odd), "{out}");
        assert!(
            out.ends_with(&format!(
                "run {cmd} load \"v1\", {then}then save it again and build it.\n"
            )),
            "{out}"
        );
        s7_follow(&format!("{cmd} load \"v1\""));
        assert_eq!(std::fs::read(p.path(SAVE_LOAD)).unwrap(), bytes, "{kind}");
        if kind == "both" {
            s7_follow(&format!("{cmd} confirm {SHELL_RS} --override \"WHY\""));
        }
        assert_eq!(needs(&p), [S8_NOTHING], "{kind}");
        s7_follow(&format!("{cmd} save \"v1\""));
        let (code, out) = cli(&p, &["build", "v1"]);
        assert_eq!(code, Some(0), "{out}");
    }
}

/// Only a changed file that moved into the core gets an order, and only one.
#[test]
fn regression_one_order_for_each_file_that_moved() {
    let src = s8_source("regression-orders");
    let p = made(&src, "a");
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    hand(&p, S8_CORE, "// mine\n");
    s8_zones(&src, &[(S8_START, "zone = \"core\"")]);
    assert_eq!(open_said(&src, "a"), Ok(Some(S8_JOINED.into())));
    // The source moves again: the former zones have the file in the core now,
    // and then no longer.
    for zone in ["free", "core"] {
        s8_zones(&src, &[(S8_START, &format!("zone = \"{zone}\""))]);
        assert_eq!(open_said(&src, "a"), Ok(Some(S8_JOINED.into())), "{zone}");
    }
    let orders = s8_orders(&p);
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert!(orders[0].contains(&format!("In the core: {S8_START} (")));
}

/// The two folders that `open` writes in besides the source: a link there
/// stops it before the base moves, and a core order goes through none.
#[test]
fn regression_orders_and_the_library_are_not_written_through_a_link() {
    let src = s8_source("regression-links");
    let p = made(&src, "a");
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    s8_zones(&src, &[(S8_START, "zone = \"core\"")]);
    let outside = s8_outside("regression-links");
    std::os::unix::fs::symlink(&outside, p.path("studio-exports")).unwrap();
    let was = s8_stands(&src, &p, "a");
    let text = s8_link_text("studio-exports", "the folder itself");
    assert_eq!(open_said(&src, "a"), Err(text));
    assert!(was == s8_stands(&src, &p, "a"));
    assert!(all_files(&outside).is_empty());
    std::fs::remove_file(p.path("studio-exports")).unwrap();
    assert_eq!(open_said(&src, "a"), Ok(Some(S8_JOINED.into())));

    std::fs::remove_file(p.path("studio/library/mine")).unwrap();
    std::fs::rename(p.path("studio/library"), outside.join("library")).unwrap();
    std::os::unix::fs::symlink(outside.join("library"), p.path("studio/library")).unwrap();
    let was = all_files(&outside);
    let text = s8_link_text("studio/library", "the folder itself");
    assert_eq!(open_said(&src, "a"), Err(text));
    assert!(was == all_files(&outside));
    assert!(!outside.join("library/mine").is_symlink());

    let p = core_project(
        "regression-links-core",
        "pub const P0_FIXTURE: &str = \"Fixture words of the core\";\n",
    );
    let core = found(&p, "Fixture words of the core", CORE_WORDS);
    let outside = s8_outside("regression-links-core");
    std::fs::create_dir_all(p.path("studio-exports")).unwrap();
    std::os::unix::fs::symlink(&outside, p.path("studio-exports/core")).unwrap();
    let (code, out) = cli(&p, &["text", &core[0], "New words"]);
    println!("{code:?} {out}");
    assert_ne!(code, Some(0));
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}
