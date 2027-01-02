//! Regression tests for project edits.
use super::*;

#[cfg(target_os = "linux")]
#[test]
fn cli_check_holds_the_edit_turn_through_take_back() {
    let p = moved_project("cli-check");
    let p = set_manifest(
        &p,
        "check = [\"cargo\", \"check\", \"-q\", \"--locked\", \"-p\", \"mr-gui\", \"--lib\"]",
        r#"check = ["sh", "-c", "if flock -n .studio/undo/lock true; then touch unlocked; fi; touch checked; exit 1"]"#,
    );
    let file = "crates/refugium-words/src/wizard.rs";
    let before = p.read(file).unwrap();
    let at = before.find("\"STEP <n> OF 9\"").unwrap();
    let o = mr(
        p.root(),
        true,
        &["text", &format!("{file}:{at}"), "Step {n} of nine"],
    );
    assert!(!o.status.success() && p.path("checked").exists(), "{o:?}");
    assert_eq!(before, p.read(file).unwrap());
    assert!(
        !p.path("unlocked").exists(),
        "another edit could enter before take-back"
    );
}

fn promotion_question(p: &Project) -> studio_engine::overrides::Asked {
    assert!(yours::promote_screen(p, "your-mine").is_err());
    assert!(
        !studio_engine::projects::run_dir(p)
            .join("promotion-source")
            .exists()
    );
    p.take_asked().expect("the promotion asks for a reason")
}

#[test]
fn promotion_question_before_drawing_keeps_all_reasons() {
    let p = project("promotion-first");
    two_screens(&p);
    // There is deliberately no renderer in this project. Reaching it here
    // would add a fifth finding for a picture it could not check.
    let p = p.drawing(true);
    let before = said(p.root(), &["diff"]);
    let question = promotion_question(&p);
    let mut got: Vec<_> = question
        .findings
        .into_iter()
        .map(|f| (f.path, f.kind.to_owned()))
        .collect();
    got.sort();
    assert_eq!(got, promote_pairs(true));
    assert_eq!(said(p.root(), &["diff"]), before);
    assert!(records(&p).is_empty());
}

#[test]
fn promotion_question_cannot_skip_the_drawing_check() {
    let p = project("promotion-drawing");
    two_screens(&p);
    let p = p.drawing(true);
    let before = said(p.root(), &["diff"]);
    let shown = promotion_question(&p);
    let q = p
        .clone()
        .with_override("Make this a route".into(), Via::Window)
        .shown(shown.clone());
    let file = p.root().join(ROUTE_RS);
    let before_time = file.metadata().unwrap().modified().unwrap();
    let more = promotion_question(&q);
    assert_eq!(file.metadata().unwrap().modified().unwrap(), before_time);
    assert!(shown.findings.iter().all(|f| more.findings.contains(f)));
    assert!(
        more.findings.iter().any(|f| f.kind == "covered"),
        "{more:?}"
    );
    assert_ne!(more, shown);
    assert_eq!(said(p.root(), &["diff"]), before);
    assert!(records(&p).is_empty());
    let dir = studio_engine::projects::run_dir(&p).join("promotion-source");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("left-after-kill"), "unfinished").unwrap();
    Project::open(p.root()).unwrap();
    assert!(!dir.exists());
    // One left while this Studio was open, by a command that was killed.
    std::fs::create_dir_all(&dir).unwrap();
    promotion_question(&q);
    // Whoever draws for the one with the turn opens the project too.
    std::fs::create_dir_all(&dir).unwrap();
    let turn = studio_engine::journal::lock(&p).unwrap();
    let (root, (say, hear)) = (p.root().to_owned(), std::sync::mpsc::channel());
    std::thread::spawn(move || say.send(Project::open(&root).is_ok()));
    let opened = hear.recv_timeout(std::time::Duration::from_secs(10));
    assert_eq!(opened, Ok(true), "opening waits for the turn");
    drop(turn);
}

#[test]
fn promotion_question_tracks_design_images() {
    let p = project("promotion-image");
    two_screens(&p);
    let assets = p.root().join("design/assets/map-stations");
    std::fs::create_dir_all(&assets).unwrap();
    let image = assets.join("clock.svg");
    std::fs::write(&image, "<svg/>").unwrap();
    let shown = promotion_question(&p);
    std::fs::write(&image, "<svg><path/></svg>").unwrap();
    let q = p
        .clone()
        .with_override("Make this a route".into(), Via::Window)
        .shown(shown);
    let result = yours::promote_screen(&q, "your-mine");
    assert!(result.is_err_and(|e| e.0.contains("changed while")));
    assert!(records(&p).is_empty());
}

#[test]
fn promotion_question_cannot_accept_a_broken_renderer() {
    let p = project("promotion-renderer");
    two_screens(&p);
    let p = p.drawing(true);
    let studio = p.root().join("studio");
    std::fs::create_dir_all(studio.join("app/src")).unwrap();
    std::fs::write(studio.join("app/src/drawn.rs"), "").unwrap();
    std::fs::write(studio.join("Cargo.toml"), "[invalid").unwrap();
    let before = said(p.root(), &["diff"]);
    let shown = promotion_question(&p);
    let q = p
        .clone()
        .with_override("Make this a route".into(), Via::Window)
        .shown(shown);
    let result = yours::promote_screen(&q, "your-mine");
    assert!(result.is_err_and(|e| e.0.contains("does not build here")));
    assert!(q.take_asked().is_none());
    assert_eq!(said(p.root(), &["diff"]), before);
    assert!(records(&p).is_empty());
    assert!(
        !studio_engine::projects::run_dir(&p)
            .join("promotion-source")
            .exists()
    );
}

#[test]
fn promotion_question_cannot_answer_for_a_changed_screen() {
    let p = project("promotion-changed");
    two_screens(&p);
    let shown = promotion_question(&p);
    let file = p.root().join(format!("{UI}/yours/mine.slint"));
    let text = std::fs::read_to_string(&file).unwrap();
    let updated = format!("{text}\n// The source changed.\n");
    assert_ne!(text, updated);
    std::fs::write(&file, &updated).unwrap();
    let q = p
        .clone()
        .with_override("Make this a route".into(), Via::Window)
        .shown(shown);
    let result = yours::promote_screen(&q, "your-mine");
    assert!(
        result.is_err_and(|e| e.0.contains("changed while")),
        "stale permission"
    );
    assert_eq!(std::fs::read_to_string(file).unwrap(), updated);
    assert!(records(&p).is_empty());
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

/// The project's base commit changed, and the base ref with it.
fn planted(p: &Project, file: &str, f: impl FnOnce(String) -> String) -> Project {
    let was = p.read(file).unwrap();
    let now = f(was.clone());
    assert_ne!(was, now, "the plant changed nothing");
    std::fs::write(p.path(file), now).unwrap();
    git(p.root(), &["commit", "-qm", "planted", "--", file]);
    let dir = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(p.root(), &["update-ref", &at, "HEAD"]);
    Project::open(p.root()).unwrap()
}

#[test]
fn source_not_after_base_stays() {
    let src = s8_source("jr-other-line");
    // A project made from the tip, and one that has edits of its own.
    let p = made(&src, "a");
    let q = made(&src, "b");
    hand(&q, "crates/refugium-words/src/wizard.rs", "// mine\n");
    ran(&q, &["save", "v1"]);
    let base = rev(&src, "refs/studio-base/a").unwrap();
    let heads = [rev(p.root(), "HEAD"), rev(q.root(), "HEAD")];
    // The wallet folder goes to another line of work.
    git(&src, &["checkout", "-q", "-b", "other", "HEAD~1"]);
    s8_source_adds(&src, S8_CORE);
    let short = said(&src, &["rev-parse", "--short", "HEAD"]);
    let words = format!(
        "The project stays on the source it was made from. The wallet folder is on another line of work ({short}), not on a newer version of it."
    );
    for (name, project, head) in [("a", &p, &heads[0]), ("b", &q, &heads[1])] {
        assert_eq!(open_again(&src, name).as_deref(), Some(words.as_str()));
        assert_eq!(
            rev(&src, &format!("refs/studio-base/{name}")),
            Some(base.clone())
        );
        assert_eq!(&rev(project.root(), "HEAD"), head);
        assert_eq!(studio_engine::projects::newer_source(&words), Some(true));
    }
    for (words, refused) in [
        ("The project now has the newest source.", Some(false)),
        ("The newest source was joined with your edits.", Some(false)),
        (STAYS, Some(true)),
        ("Made the project “a”.", None),
    ] {
        assert_eq!(
            studio_engine::projects::newer_source(words),
            refused,
            "{words}"
        );
    }
}

#[test]
fn flag_text_has_no_code() {
    let p = project("jr-flag");
    let b = "start.slint#StartScreen/0.0.0.0.0.1.1.0.0";
    let out = ran(&p, &["wire", b, "dashboard", "--override", "r"]);
    let flags = ran(&p, &["flags"]);
    let first = flags.lines().next().unwrap();
    assert!(
        first.ends_with(
            " did other work before, and that work no longer runs. It now only opens Dashboard."
        ),
        "{flags}"
    );
    assert!(!first.contains("Bridge"), "{flags}");
    let code = flags.lines().nth(1).unwrap().trim();
    assert!(
        code.starts_with("Program code: ") && code.contains("Bridge."),
        "{flags}"
    );
    // The line said at the edit carries the plain words and the code under them.
    assert!(
        out.contains(&format!("FLAG: {first}\n    {code}\n")),
        "{out}"
    );
}

#[test]
fn promote_overrides_grouped() {
    let p = s7_project("jr-grouped");
    two_screens(&p);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let records = records(&p);
    assert!(records.len() > 1, "{records:?}");
    let count = s9_group(&p, S9_OVERRIDES);
    assert_eq!(count.len(), 1, "{count:?}");
    assert_eq!(
        count[0].text,
        "Reasons by an agent: 1. To confirm: 1. Confirmed: 0, of these not looked at a second time: 0."
    );
    let rows = studio_engine::reasons::list(&p, "all").unwrap().rows;
    assert_eq!(rows.len(), 1);
    let edit = field(&records[0], "edit");
    assert_eq!(
        format!("{}: {}", rows[0].edit, rows[0].reason),
        format!("{edit}: why")
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    let entry = format!(
        "- {edit}: why [not known, counts as an agent, {}, {}; to confirm]\n",
        field(&records[0], "via"),
        field(&records[0], "at")
    );
    assert_eq!(report.matches(&entry).count(), 1, "{report}");
    // The log once, after the files: every record of the action has the same.
    let log = format!(
        "  Written by not known, counts as an agent, on the command line, {}: “why”\n",
        field(&records[0], "at")
    );
    assert_eq!(report.matches(&log).count(), 1, "{report}");
    let last_file = report.rfind("\n  - ").unwrap();
    assert!(report.find(&log).unwrap() > last_file, "{report}");
    for r in &records {
        let path = field(r, "path");
        assert!(rows[0].records.iter().any(|f| f.path == path), "{path}");
        assert!(report.contains(&format!(" ({path})\n")), "{path}: {report}");
    }
    // The record on disk keeps every file.
    assert_eq!(self::records(&p).len(), records.len());
}

#[test]
fn build_progress_shows_elapsed() {
    let p = project("jr-progress");
    // As cargo does into a pipe: a count only when asked for one, with a width.
    const PROGRESS: &str = "build = [\"sh\", \"-c\", 'mkdir -p \"$CARGO_TARGET_DIR/release\" && : > \"$CARGO_TARGET_DIR/release/mr-gui\" && echo \"   Compiling alpha v1\" >&2 && if [ \"$CARGO_TERM_PROGRESS_WHEN\" = always ] && [ -n \"$CARGO_TERM_PROGRESS_WIDTH\" ]; then printf \"    Building [=>   ] 3/9: alpha\\r\" >&2; fi && echo done >&2']";
    let p = {
        versions::mark_original(&p).unwrap();
        std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
        rebase_manifest(&p, |m| swap(&m, BUILD_LINE, PROGRESS))
    };
    ran(&p, &["save", "v1"]);
    let o = mr(p.root(), false, &["build", "v1"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{o:?}");
    assert!(
        err.contains(
            "Building the program: less than a minute so far, 3 of 9 parts done (last started: alpha)\n"
        ),
        "{err}"
    );
    for (mins, done, part, words) in [
        (
            0,
            None,
            "",
            "Building the program: less than a minute so far",
        ),
        (
            1,
            None,
            "alpha",
            "Building the program: 1 minute so far (last started: alpha)",
        ),
        (
            12,
            Some((3, 9)),
            "",
            "Building the program: 12 minutes so far, 3 of 9 parts done",
        ),
    ] {
        assert_eq!(studio_engine::build::progress_line(mins, done, part), words);
    }
}

#[test]
fn a_promoted_screen_leaves_a_catch_all_arm_its_attribute() {
    for (i, arm) in [
        "#[allow(unreachable_patterns)]\n        _ => Route::Plates,",
        "#[allow(unused_variables)]\n        other if Route::Plates == Route::Plates => Route::Plates,\n        _ => Route::Plates,",
    ]
    .into_iter()
    .enumerate()
    {
        let p = project(&format!("jr-attr-arm-{i}"));
        let p = planted(&p, SHELL_RS, |s| {
            let at = s.find("pub fn from_ui(r: ui::Route) -> Route {").unwrap();
            let end = at + s[at..].find("\n    }\n}").unwrap();
            format!("{}\n        {arm}{}", &s[..end], &s[end..])
        });
        two_screens(&p);
        ran(&p, &with_why(&["promote-screen", "your-mine"]));
        let s = p.read(SHELL_RS).unwrap();
        let new = s.find("ui::Route::YourMine => Route::YourMine,").unwrap();
        let all = s.find(arm).unwrap_or_else(|| panic!("the arm was split: {s}"));
        assert!(new < all, "{arm}: the new arm is never reached");
    }
}

#[test]
fn a_load_reads_the_version_and_not_a_replace_ref() {
    let src = s8_source("jr-load-replace");
    let p = made(&src, "a");
    let free = "crates/refugium-words/src/wizard.rs";
    hand(&p, free, "// mine\n");
    ran(&p, &["save", "v1"]);
    let mine = p.read(free).unwrap();
    let base = p.base().unwrap().to_owned();
    hand(&p, free, "// later\n");
    ran(&p, &["save", "v2"]);
    // The version's file, and the version itself, are each replaced.
    let v1 = rev(&src, "refs/studio/a/v1").unwrap();
    let was = said(p.root(), &["rev-parse", &format!("{v1}:{free}")]);
    let other = said(p.root(), &["rev-parse", &format!("{base}:{free}")]);
    git(p.root(), &["replace", &was, &other]);
    // A newer source, so that the base is joined into the version.
    s8_source_adds(&src, S8_CORE);
    assert_eq!(open_again(&src, "a").as_deref(), Some(S8_JOINED));
    let now = Project::open(p.root()).unwrap().base().unwrap().to_owned();
    git(p.root(), &["replace", &v1, &now]);
    ran(&p, &["load", "v1"]);
    assert_eq!(p.read(free).unwrap(), mine);
}

#[test]
fn undo_of_a_load_gives_a_removed_file_its_mode_back() {
    use std::os::unix::fs::PermissionsExt as _;
    let p = project("jr-load-mode");
    ran(&p, &["save", "v1"]);
    let extra = "crates/mr-gui/src/p0_extra.rs";
    std::fs::write(p.path(extra), "// new\n").unwrap();
    std::fs::set_permissions(p.path(extra), std::fs::Permissions::from_mode(0o755)).unwrap();
    ran(&p, &["load", "v1"]);
    assert!(!p.path(extra).exists(), "the load kept the file");
    ran(&p, &["undo"]);
    let mode = std::fs::metadata(p.path(extra))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn dialog_says_what_will_happen() {
    use studio_engine::overrides;
    let p = project("jr-dialog");
    let told = |q: &Project| {
        let a = q.take_asked().expect("asked");
        overrides::warned_dialog_saying(&a.findings, &a.label, q.take_will().as_deref()).text
    };
    let b = "start.slint#StartScreen/0.0.0.0.0.1.1.0.0";
    let q = p.clone();
    assert!(ops::wire(&q, b, "dashboard").is_err());
    let text = told(&q);
    assert!(
        text.starts_with("This makes the button “")
            && text.contains("” open Dashboard. It changes "),
        "{text}"
    );
    // Both words in full, however long.
    let (id, old) = slint_words(&p, SEND, false);
    let new =
        "Where are you starting today, and which of the two ways do you want to take first of all?";
    let q = p.clone();
    let made = ops::set_text(&q, &id, new, false);
    if made.is_err() {
        let text = told(&q);
        assert!(
            text.starts_with(&format!("This changes “{old}” to “{new}”.")),
            "{text}"
        );
    } else {
        panic!("the words were not asked about");
    }
}

/// A stand-in for Studio's app: it says what a real one would when asked what
/// the screen `route` shows.
fn stub_app(p: &Project, route: &str, words: &str, at: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let dir = p.root().parent().unwrap().join(format!(".run-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let seen = serde_json::json!({"ev": "seen", "shown": null,
        "texts": [{"text": words, "at": [at]}]});
    let shown = serde_json::json!({"ev": "shown", "route": route});
    let script = format!(
        "#!/bin/sh\necho '{{\"ev\":\"ready\"}}'\nwhile read -r l; do\n  case $l in\n  *'\"cmd\":\"go\"'*) echo '{shown}' ;;\n  *'\"cmd\":\"seen\"'*) echo '{seen}' ;;\n  *'\"cmd\":\"quit\"'*) exit 0 ;;\n  esac\ndone\n"
    );
    let prog = dir.join("mr-studio-app");
    std::fs::write(&prog, script).unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn copy_by_command_asks_the_app_for_its_words() {
    let p = project("jr-copy-cli");
    // The folder beside the project outlives it: no app from the run before.
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(p.root().parent().unwrap().join(format!(".run-{name}")));
    let out = ran(&p, &["copy-screen", "start", "No app"]);
    assert!(
        out.contains("Studio could not ask the app what this screen shows (Studio's app is not built for this project yet: open the project in Studio once)."),
        "{out}"
    );
    assert!(
        out.contains("“Sample words” stands in their place"),
        "{out}"
    );
    let t = Tree::load(&p).unwrap();
    let at = (0..t.elems.len())
        .find(|&e| {
            let b = &t.elems[e].binds;
            b.iter()
                .any(|b| t.text(&t.elems[e].file, &b.value) == "NodeBridge.launch-error")
        })
        .map(|e| t.address(e))
        .unwrap();
    let start = studio_engine::screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.id == "start")
        .unwrap();
    stub_app(&p, &start.route, "The words the wallet shows", &at);
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let own = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{name}"));
    let o = studio()
        .args(["copy-screen", "start", "With app", "--project"])
        .arg(p.root())
        .env("HOME", own.join("home"))
        .env("STUDIO_PROJECTS", own.join("projects"))
        .env("STUDIO_BUILDS", own.join("builds"))
        .env("STUDIO_NO_RUST_CHECK", "1")
        .env("STUDIO_NOW", NOW)
        .env("DISPLAY", ":999")
        .env_remove("STUDIO_PROJECT")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(!out.contains("could not ask the app"), "{out}");
    let copy = p.read("crates/mr-gui-ui/ui/yours/with-app.slint");
    assert!(
        copy.as_ref()
            .is_ok_and(|c| c.contains("The words the wallet shows")),
        "{copy:?}"
    );
}

/// The work order of the copy `id`: its text and the pictures it asked for.
fn order(p: &Project, id: &str) -> (String, Vec<Shot>) {
    let mut asked = vec![];
    let x = export::work_order(p, id, "", &mut stub_shots(&mut asked)).unwrap();
    (std::fs::read_to_string(&x.markdown).unwrap(), asked)
}

#[test]
fn copy_work_order_compares_with_the_wallet() {
    let p = project("jr-copy-order");
    copy::copy_screen(&p, "start", "Start early", None).unwrap();
    let head = by_words(&p, START, "Where are you starting?");
    let look = NewStyle {
        size: Some(48.0),
        ..NewStyle::default()
    };
    ops::set_style(&p, &head, &look, false).unwrap();
    copy::copy_screen(&p, "start", "Start copy", None).unwrap();
    copy::copy_screen(&p, "your-start-copy", "Start twice", None).unwrap();
    // The edit made on the original before the copy is a change.
    for (id, count) in [("your-start-copy", "1"), ("your-start-twice", "2")] {
        let (md, asked) = order(&p, id);
        // A copy of a copy also counts a name the copier made anew
        // (studio-copy-of-copy-renamed-id).
        assert!(md.contains(&format!("## Changes: {count}\n")), "{id}: {md}");
        assert!(md.contains("now 48px"), "{id}: {md}");
        // "Before" is the wallet's screen, not the one the project has now.
        assert_eq!(asked[0].id, "start");
        assert!(asked[0].base, "{asked:?}");
        assert!(!asked[1].base, "{asked:?}");
    }
    // A copy made before the edit shows the wallet's screen as it was.
    let (md, _) = order(&p, "your-start-early");
    assert!(md.contains("## Changes: 0\n"), "{md}");
    // A copy made by a Studio that kept no list compares with the wallet now.
    for f in std::fs::read_dir(p.path(".studio/copies")).unwrap() {
        let f = f.unwrap().path();
        if f.extension().is_some_and(|e| e == "json") {
            std::fs::remove_file(f).unwrap();
        }
    }
    let (md, _) = order(&p, "your-start-copy");
    assert!(md.contains("## Changes: 1\n"), "{md}");
}

const OWN_STEP_3: &str = "create-setup/own-step-3";
const NOT_AS_SHOWN: &str = "## Not copied as the wallet shows it\n";

#[test]
fn copy_names_its_repeated_parts() {
    let p = project("jr-copy-repeats");
    copy::copy_screen(&p, OWN_STEP_3, "Refuges new", None).unwrap();
    let once = yours::copy_of(&p, "your-refuges-new").unwrap().once;
    assert!(!once.is_empty());
    let (md, _) = order(&p, "your-refuges-new");
    assert!(md.contains(NOT_AS_SHOWN), "{md}");
    for part in &once {
        assert!(md.contains(&format!("- {part}\n")), "{part}: {md}");
    }
    assert!(!md.contains("the copy is as it was made"), "{md}");
    // A copy of the copy says the same.
    copy::copy_screen(&p, "your-refuges-new", "Refuges twice", None).unwrap();
    assert_eq!(yours::copy_of(&p, "your-refuges-twice").unwrap().once, once);
    // Start now has a button for each other network.
    copy::copy_screen(&p, "start", "Start copy", None).unwrap();
    let start = yours::copy_of(&p, "your-start-copy").unwrap().once;
    assert!(
        start.iter().any(|l| l.contains("once for each entry")),
        "{start:?}"
    );
    // The close question has no repeated controls.
    copy::copy_screen(&p, "dialog/close-question", "Close copy", None).unwrap();
    let close = yours::copy_of(&p, "your-close-copy").unwrap().once;
    assert!(
        !close.iter().any(|l| l.contains("once for each entry")),
        "{close:?}"
    );
    assert!(
        once.iter().any(|l| l.contains("once for each entry")),
        "{once:?}"
    );
}

#[test]
fn copy_default_name_is_short_enough() {
    let p = project("jr-copy-name");
    let title = "Create a setup, Build my own: step 3, Refuges";
    let name = copy::copy_name(&p, title);
    assert!(name.chars().count() <= 40, "{name}");
    assert!(name.ends_with(" copy"), "{name}");
    copy::copy_screen(&p, OWN_STEP_3, &name, None).unwrap();
    let again = copy::copy_name(&p, title);
    assert_ne!(again, name);
    copy::copy_screen(&p, OWN_STEP_3, &again, None).unwrap();
}

#[test]
fn copy_work_order_counts_program_words_of_the_original() {
    let p = project("jr-copy-program");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let was = ix
        .texts
        .iter()
        .filter(|r| r.file == "crates/refugium-words/src/shell.rs")
        .find(|r| r.template.values().is_empty() && r.template.weight() > 8)
        .unwrap()
        .template
        .shown();
    let item = ops::find_words(&t, &ix, &was)
        .into_iter()
        .find(|i| i.words == was && i.program)
        .unwrap();
    ops::set_text(&p, &item.id, "Words of the program, new", true).unwrap();
    // The app says it shows them on the original screen.
    let t = Tree::load(&p).unwrap();
    let at = (0..t.elems.len())
        .find(|&e| {
            let b = &t.elems[e].binds;
            b.iter()
                .any(|b| t.text(&t.elems[e].file, &b.value) == "NodeBridge.launch-error")
        })
        .map(|e| t.address(e))
        .unwrap();
    let seen: copy::Seen = serde_json::from_value(serde_json::json!({
        "shown": null,
        "texts": [{"text": "Words of the program, new", "at": [at]}],
    }))
    .unwrap();
    copy::copy_screen(&p, "start", "Start copy", Some(&seen)).unwrap();
    let (md, _) = order(&p, "your-start-copy");
    assert!(md.contains("## Changes: 1\n"), "{md}");
    assert!(
        md.contains(&format!("“{was}” now reads “Words of the program, new”")),
        "{md}"
    );
}

#[test]
fn xvfb_wait_outlives_a_warning_line() {
    let run = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("jr-xvfb-wait");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(run.join("studio.pid"), std::process::id().to_string()).unwrap();
    let log = run.join("log");
    let busy = "Getting the app ready. The first time this takes some minutes…\n\
                MESA-EGL: warning: Ensure your X server supports DRI3\n";
    std::fs::write(&log, busy).unwrap();
    let mut child = std::process::Command::new("bash")
        .arg(repo().join("scripts/studio-xvfb.sh"))
        .arg("wait")
        .env("STUDIO_XVFB_DIR", &run)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert!(
        child.try_wait().unwrap().is_none(),
        "a warning ended the wait"
    );
    std::fs::write(&log, format!("{busy}Ready.\n")).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "Ready.\n");
}

/// A stand-in program at `at`.
fn program(at: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, script).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A shot of the screen `start`, asked of the wallet's app or the project's.
fn start_shot(p: &Project, out: &str, base: bool) -> Shot {
    Shot {
        id: "start".into(),
        route: "start".into(),
        needs: vec![],
        address: None,
        out: p.root().join(out),
        base,
    }
}

/// The folder Studio runs the project's app from, emptied.
fn run_folder(p: &Project) -> PathBuf {
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let dir = p.root().parent().unwrap().join(format!(".run-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn picture_is_asked_for_after_the_screen_is_at_rest() {
    let p = project("jr-shot-rest");
    let dir = run_folder(&p);
    // It says how long after showing the screen the picture was asked for.
    program(
        &dir.join("mr-studio-app"),
        r#"#!/bin/sh
echo '{"ev":"ready"}'
while read -r l; do
  case $l in
  *'"cmd":"go"'*) t=$(date +%s%3N); echo '{"ev":"shown","route":"start"}' ;;
  *'"cmd":"shot"'*) echo "{\"ev\":\"shot\",\"remark\":\"$(($(date +%s%3N) - t))\"}" ;;
  *'"cmd":"seen"'*) echo '{"ev":"seen","texts":[{"text":"Start"}]}' ;;
  *'"cmd":"quit"'*) exit 0 ;;
  esac
done
"#,
    );
    // SAFETY: each test runs in a process of its own (nextest).
    unsafe { std::env::set_var("DISPLAY", ":999") };
    let got = studio_engine::shots::take(&p, &[start_shot(&p, "after.png", false)]);
    let waited: u64 = got[0].clone().unwrap().unwrap().parse().unwrap();
    // The last of a screen's entrance steps ends 1350 ms after it starts.
    assert!(waited >= 1500, "asked after {waited} ms");
}

#[test]
fn before_picture_is_of_the_base_commit() {
    const HEAD: &str = "Where are you starting?";
    const START_RS: &str = "crates/mr-gui-ui/ui/start.slint";
    let p = project("jr-shot-base");
    // The base holds a studio folder, as a wallet source does.
    git(p.root(), &["add", "studio/library/index.json"]);
    let p = planted(&p, "studio/library/index.json", |s| format!("{s}\n"));
    let was = p.read(START_RS).unwrap();
    assert!(was.contains(HEAD));
    std::fs::write(p.path(START_RS), was.replace(HEAD, "Edited here")).unwrap();
    let dir = run_folder(&p);
    // It says which words stand in the source it was started on.
    let app = r#"#!/bin/sh
echo '{"ev":"ready"}'
while read -r l; do
  case $l in
  *'"cmd":"go"'*) echo '{"ev":"shown","route":"start"}' ;;
  *'"cmd":"shot"'*)
    if grep -q 'Where are you starting?' crates/mr-gui-ui/ui/start.slint; then w=base; else w=edited; fi
    echo "{\"ev\":\"shot\",\"remark\":\"$w\"}" ;;
  *'"cmd":"seen"'*) echo '{"ev":"seen","texts":[{"text":"Start"}]}' ;;
  *'"cmd":"quit"'*) exit 0 ;;
  esac
done
"#;
    program(&dir.join("mr-studio-app"), app);
    // A cargo that "builds" the same app.
    let bin = dir.join("bin");
    program(&bin.join("app"), app);
    program(
        &bin.join("cargo"),
        &format!(
            "#!/bin/sh\nmkdir -p \"$CARGO_TARGET_DIR/debug\"\ncp '{}' \"$CARGO_TARGET_DIR/debug/mr-studio-app\"\n",
            bin.join("app").display()
        ),
    );
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    // SAFETY: each test runs in a process of its own (nextest).
    unsafe {
        std::env::set_var("DISPLAY", ":999");
        std::env::set_var("PATH", path);
    }
    let got = studio_engine::shots::take(
        &p,
        &[
            start_shot(&p, "before.png", true),
            start_shot(&p, "after.png", false),
        ],
    );
    assert_eq!(got, [Ok(Some("base".into())), Ok(Some("edited".into()))]);
}

/// The address of the part of `file` that has the property `name` set to `value`.
fn part_with(p: &Project, file: &str, name: &str, value: &str) -> Option<String> {
    let t = Tree::load(p).unwrap();
    (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == file
                && t.elems[e]
                    .binds
                    .iter()
                    .any(|b| b.name == name && t.text(file, &b.value) == value)
        })
        .map(|e| t.address(e))
}

#[test]
fn a_once_line_goes_with_the_change_it_is_about() {
    const PAGE: &str = "group showing its page title: ";
    const ADD: &str = "“About” (group): the wallet shows it once";
    // Taking a button out of a warning's box asks (the spec 7.1, rule 1).
    let p = project("jr-once").with_override("because".into(), studio_engine::overrides::Via::Cli);
    ran(&p, &["copy-screen", OWN_STEP_3, "Three"]);
    let file = "yours/three.slint";
    let once = |p: &Project| yours::copy_of(p, "your-three").unwrap().once;
    let all = once(&p);
    assert!(all.iter().any(|l| l.starts_with(PAGE)), "{all:?}");
    // A new look leaves every line.
    let text = part_with(&p, file, "text", "\"Sample words\"").unwrap();
    let look = NewStyle {
        size: Some(48.0),
        ..NewStyle::default()
    };
    ops::set_style(&p, &text, &look, false).unwrap();
    assert_eq!(once(&p), all);
    // One of its words written anew: the others still stand, so the line does.
    let full = "crates/mr-gui-ui/ui/yours/three.slint";
    let before = p.read(full).unwrap();
    let one = before.replacen(" title: \"Sample words\";", " title: \"Of the design\";", 1);
    assert_ne!(one, before);
    std::fs::write(p.path(full), one).unwrap();
    assert_eq!(once(&p), all);
    std::fs::write(p.path(full), before).unwrap();
    // All its words written anew, the head of the page goes from the list,
    // and nothing else does.
    let head = part_with(&p, file, "kicker", "\"Sample words\"").unwrap();
    let was = p.read("crates/mr-gui-ui/ui/yours/three.slint").unwrap();
    let mut now = was.clone();
    for name in ["kicker", "kicker-spoken", "title", "intro"] {
        now = now.replacen(
            &format!(" {name}: \"Sample words\";"),
            &format!(" {name}: \"Of the design\";"),
            1,
        );
    }
    std::fs::write(p.path("crates/mr-gui-ui/ui/yours/three.slint"), now).unwrap();
    assert!(part_with(&p, file, "kicker", "\"Of the design\"") == Some(head));
    let left = once(&p);
    let gone: Vec<&String> = all.iter().filter(|l| !left.contains(l)).collect();
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert!(gone[0].starts_with(PAGE), "{gone:?}");
    // A copy of the copy and a work order say what the copy says.
    ran(&p, &["copy-screen", "your-three", "Three twice"]);
    assert_eq!(yours::copy_of(&p, "your-three-twice").unwrap().once, left);
    for id in ["your-three", "your-three-twice"] {
        let (md, _) = order(&p, id);
        assert!(!md.contains(PAGE), "{id}: {md}");
        assert!(md.contains(&format!("- {}\n", left[0])), "{id}: {md}");
    }
    // Its words back as they were, the line is back.
    std::fs::write(p.path("crates/mr-gui-ui/ui/yours/three.slint"), was).unwrap();
    assert_eq!(once(&p), all);
    // A repeated part taken away takes its line with it; Undo brings it back.
    let add = part_with(&p, file, "label", "\"About\"").unwrap();
    let row = add.rsplit_once('.').unwrap().0.to_owned();
    assert!(all.iter().any(|l| l.starts_with(ADD)), "{all:?}");
    yours::delete_part(&p, &row).unwrap();
    assert!(
        !once(&p).iter().any(|l| l.starts_with(ADD)),
        "{:?}",
        once(&p)
    );
    ran(&p, &["undo"]);
    assert_eq!(once(&p), all);
}

#[test]
fn a_reason_covers_the_whole_sentence_shown() {
    let p = project("jr-whole-sentence");
    let (id, _) = slint_words(&p, SEND, false);
    let new = |end: &str| format!("{} {end}", "Words that run past sixty characters".repeat(3));
    let q = p.clone();
    assert!(ops::set_text(&q, &id, &new("one"), false).is_err());
    let asked = q.take_asked().expect("asked");
    let q = p
        .clone()
        .with_override("why".into(), studio_engine::overrides::Via::Window)
        .shown(asked);
    let e = ops::set_text(&q, &id, &new("two"), false).expect_err("made with other words");
    assert!(e.0.starts_with("Not made:"), "{}", e.0);
    assert!(ops::set_text(&q, &id, &new("one"), false).is_ok());
}

#[test]
fn a_once_line_stays_when_its_neighbour_is_taken_away() {
    let p = project("jr-neighbour");
    ran(&p, &["copy-screen", OWN_STEP_3, "Three"]);
    let at = |part: &str| format!("yours/three.slint#YourThreeScreen/{part}");
    let once = |p: &Project| yours::copy_of(p, "your-three").unwrap().once;
    // Two ordinary edits: one text made bigger, the one above it taken away.
    let look = NewStyle {
        size: Some(48.0),
        ..NewStyle::default()
    };
    ops::set_style(&p, &at("0.0.1.2"), &look, false).unwrap();
    yours::delete_part(&p, &at("0.0.1.0")).unwrap();
    let left = once(&p);
    assert!(
        left.iter()
            .any(|l| l.starts_with("text showing its axis above: ")),
        "the text still shows sample words: {left:?}"
    );
}

#[test]
fn placeholder_dialog_shows_the_words_in_full() {
    let p = project("jr-placeholder");
    // A field with no placeholder on a funds screen, where one is asked about.
    let t = Tree::load(&p).unwrap();
    let e = t.find("round/send.slint#SendScreen").unwrap();
    let at = t.elems[e].body.end;
    let s = p.read(SEND).unwrap();
    let (a, b) = s.split_at(at);
    std::fs::write(
        p.path(SEND),
        format!("import {{ LineEdit }} from \"std-widgets.slint\";\n{a}\n    bare := LineEdit {{ }}\n{b}"),
    )
    .unwrap();
    let words =
        "Type the word you were given, and then the number that stands after it on the card.";
    let t = Tree::load(&p).unwrap();
    let bare = (0..t.elems.len())
        .find(|&e| t.elems[e].name.as_deref() == Some("bare"))
        .map(|e| t.address(e))
        .unwrap();
    let q = p.clone();
    assert!(ops::add_placeholder(&q, &bare, words, false).is_err());
    let asked = q.take_asked().expect("asked");
    let text = studio_engine::overrides::warned_dialog_saying(
        &asked.findings,
        &asked.label,
        q.take_will().as_deref(),
    )
    .text;
    assert!(
        text.starts_with(&format!("This adds the placeholder “{words}”.")),
        "{text}"
    );
}

#[test]
fn rv_order_after_a_join_keeps_the_wallets_change() {
    let src = s8_source("rv-join");
    let p = made(&src, "a");
    ran(&p, &["copy-screen", "start", "Start copy"]);
    let (before, _) = order(&p, "your-start-copy");
    s8_source_rewords(&src, "Where are you starting?");
    let said = open_again(&src, "a");
    let p = Project::open(p.root()).unwrap();
    let (md, _) = order(&p, "your-start-copy");
    println!("SAID {said:?}\nBEFORE\n{before}\nAFTER\n{md}");
    // The wallet's screen now reads "Theirs"; the design does not.
    assert!(md.contains("changed since this copy was made"), "{md}");
    assert!(!md.contains("as the wallet has the screen"), "{md}");
}

#[test]
fn rv_order_keeps_no_part_the_design_changed() {
    let p = project("rv-keep");
    ran(&p, &["copy-screen", OWN_STEP_3, "Three"]);
    let t = Tree::load(&p).unwrap();
    let file = "yours/three.slint";
    let part = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == file
                && t.elems[e]
                    .binds
                    .iter()
                    .any(|b| b.name == "text" && t.text(file, &b.value) == "\"Sample words\"")
        })
        .map(|e| t.address(e))
        .unwrap();
    let look = NewStyle {
        size: Some(48.0),
        ..NewStyle::default()
    };
    ops::set_style(&p, &part, &look, false).unwrap();
    let (md, _) = order(&p, "your-three");
    assert!(md.contains("48px"), "{md}");
    assert!(
        !md.contains("the difference is not a design choice"),
        "{md}"
    );
}

#[test]
fn rv_command_copy_names_its_parts_when_the_app_answers() {
    let p = project("rv-cli-named");
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(p.root().parent().unwrap().join(format!(".run-{name}")));
    stub_app(&p, "create-setup", "x", "nowhere");
    let own = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{name}"));
    // A display is named, so that the stand-in app is asked; nothing is drawn.
    let o = studio()
        .args(["copy-screen", OWN_STEP_3, "Three", "--project"])
        .arg(p.root())
        .env("HOME", own.join("home"))
        .env("STUDIO_PROJECTS", own.join("projects"))
        .env("STUDIO_BUILDS", own.join("builds"))
        .env("STUDIO_NO_RUST_CHECK", "1")
        .env("STUDIO_NOW", NOW)
        .env("DISPLAY", ":999")
        .env_remove("STUDIO_PROJECT")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(!out.contains("could not ask the app"), "{out}");
    let c = yours::copy_of(&p, "your-three").unwrap();
    assert!(!c.once.is_empty());
    assert!(c.once.iter().all(|l| out.contains(l.as_str())), "{out}");
}
