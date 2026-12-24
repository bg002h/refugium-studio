//! Rows of what the tour of 2026-12-23 found.
use super::*;

/// The pill "Open to heir" in a cell of the Dashboard's grid.
const PILL: &str = "dashboard/grid.slint#GridCell/3.6.0";

#[test]
fn what_the_app_shows_takes_no_reason_away() {
    let p = project("tour-hide");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let mut asked = 0;
    for e in (0..t.elems.len()).filter(|&e| !t.comps[t.elems[e].comp].is_global) {
        let a = t.address(e);
        // A click tells the window which words stand there, and that they are
        // not in the warning colour; the command line knows of neither.
        let shown = [shown_text(&a, "Words the app shows")];
        if ops::hide_flag(&t, e, &[], &[]).is_none() {
            continue;
        }
        asked += 1;
        assert!(ops::hide_flag(&t, e, &shown, &[]).is_some(), "{a}");
        assert!(
            studio_engine::flags::warns_where_used(&t, e, &shown),
            "{a}: its look"
        );
    }
    assert!(asked > 50, "{asked}");
    let e = t.find(PILL).unwrap();
    assert!(ops::hide_flag(&t, e, &[], &[]).is_some());
    let shown = [shown_text(PILL, "Open to heir")];
    let i = ops::inspect(&p, &t, &ix, PILL, &shown).unwrap();
    assert!(i.flag_on_hide);
    assert!(i.warning.is_some() || !i.holds_warning.is_empty(), "{i:?}");
}

/// The header of the Dashboard's page.
const HEADER: &str = "round/balance.slint#BalanceHeader";

/// The words of each change a work order of the copy lists.
fn changes(p: &Project, route: &str) -> Vec<String> {
    let d = studio_engine::export::differences(p, route).unwrap();
    d.changes.into_iter().map(|c| c.text).collect()
}

#[test]
fn a_work_order_lists_what_was_changed_and_nothing_else() {
    let p = project("tour-order").with_override("because".into(), Via::Cli);
    // A copy of the Dashboard as it is lists nothing.
    studio_engine::copy::copy_screen(&p, "dashboard", "First", None).unwrap();
    assert_eq!(changes(&p, "your-first"), Vec::<String>::new());
    // The edits of the tour, on the wallet's screen and then on a copy of it.
    let words = |f: &str, w: &str| {
        let t = Tree::load(&p).unwrap();
        let ix = RustIndex::load(&p).unwrap();
        let all = ops::find_words(&t, &ix, w).into_iter();
        all.map(|i| i.id).find(|i| i.contains(f)).unwrap()
    };
    let id = words("round/balance.slint", "How Refugium works");
    ops::set_text(&p, &id, "How it works", false).unwrap();
    let heir = NewStyle {
        color: Some("heir".into()),
        ..NewStyle::default()
    };
    ops::set_style(&p, "dashboard/grid.slint#GridPanel/1.0.1", &heir, false).unwrap();
    let big = NewStyle {
        size: Some(46.0),
        ..NewStyle::default()
    };
    ops::set_style(&p, &format!("{HEADER}/0"), &big, false).unwrap();
    ops::reorder(&p, &format!("{HEADER}/1.2.2.0"), false, &[]).unwrap();
    ops::hide(&p, PILL).unwrap();
    let spot = Spot {
        before: true,
        ..Spot::default()
    };
    let library = studio_engine::art::library(&studio_engine::art::library_dir(&p)).unwrap();
    let shield = library.iter().find(|a| a.name == "Clock shield").unwrap();
    ops::insert_art(&p, &format!("{HEADER}/0"), &shield.id, spot).unwrap();
    studio_engine::copy::copy_screen(&p, "dashboard", "Second", None).unwrap();
    let file = "yours/second.slint";
    yours::delete_part(&p, &by_words(&p, file, "Kits")).unwrap();
    let page = format!("{file}#YourSecondScreen");
    yours::add_piece(&p, &page, "section-title", Place::Inside).unwrap();
    let got = changes(&p, "your-second");
    let want = [
        "“How Refugium works” now reads “How it works”",
        "size was as the piece has it, now 46px",
        "Moved: “How it works” (group), now ",
        "Art put in: clock-shield.svg",
        "colour was Theme.caption, now Theme.heir",
        "Hidden: ",
        "Deleted: “Kits” (button)",
        "Added: “Section title” (text)",
    ];
    for w in want {
        assert_eq!(
            got.iter().filter(|g| g.contains(w)).count(),
            1,
            "{w}: {got:#?}"
        );
    }
    assert_eq!(got.len(), want.len(), "{got:#?}");
}

#[test]
fn a_move_names_what_it_passed_and_the_number_follows() {
    let p = project("tour-move");
    let ix = RustIndex::load(&p).unwrap();
    let how = format!("{HEADER}/1.2.2.0");
    // The balance has no sums and there are no kits: neither part shows.
    let gone = [format!("{HEADER}/1.2.0"), format!("{HEADER}/1.2.1.1")];
    let order = |p: &Project| {
        let t = Tree::load(p).unwrap();
        ops::inspect_now(p, &t, &ix, &how, &[], &[], &gone)
            .unwrap()
            .order
    };
    assert_eq!(order(&p).as_deref(), Some("2 of 2 in a grid"));
    // Not told what shows, it never names a part that shows only at times.
    let o = ops::reorder(&p, &how, false, &gone).unwrap();
    assert!(!o.message.contains("Kits"), "{}", o.message);
    assert!(o.message.contains("receive label"), "{}", o.message);
    assert_eq!(order(&p).as_deref(), Some("1 of 2 in a grid"));
    // And once more there is nothing before it.
    let e = ops::reorder(&p, &how, false, &gone).unwrap_err();
    assert_eq!(e.0, "It is the first one already.");
    ops::undo(&p).unwrap();
    let said = [(format!("{HEADER}/1.2.1"), "Receive".to_owned())];
    let o = ops::reorder_seen(&p, &how, false, &gone, &said).unwrap();
    assert!(
        o.message.contains("up past “Receive” (group)"),
        "{}",
        o.message
    );
}

#[test]
fn a_part_others_take_their_size_from_can_be_deleted() {
    let p = project("tour-delete");
    yours::new_screen(&p, "Card").unwrap();
    let file = "yours/card.slint";
    let was = std::fs::read_to_string(p.ui(file)).unwrap();
    let end = was.rfind('}').unwrap();
    let card = "    Rectangle {
        height: lines.preferred-height + 24px;
        lines := VerticalLayout {
            Text { text: \"Sample words\"; }
        }
        touch := TouchArea { enabled: lines.visible; }
        if touch.has-hover: Text { text: \"Over\"; }
    }
";
    std::fs::write(p.ui(file), format!("{}{card}}}\n", &was[..end])).unwrap();
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    let t = Tree::load(&p).unwrap();
    let named = |n: &str| {
        let e = (0..t.elems.len()).find(|&e| t.elems[e].name.as_deref() == Some(n));
        t.address(e.unwrap())
    };
    let o = yours::delete_part(&p, &named("lines")).unwrap();
    assert!(
        o.message.starts_with("Deleted “Sample words”"),
        "{}",
        o.message
    );
    let now = std::fs::read_to_string(p.ui(file)).unwrap();
    assert!(now.contains("height: 0px + 24px;"), "{now}");
    assert!(now.contains("enabled: false;"), "{now}");
    check::check_ui(&p, &BTreeMap::new()).unwrap();
}

/// Write a program.
fn program(at: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_failed_build_blames_the_words_only_when_they_are_why() {
    let p = project("tour-blame");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let free = |i: &&ops::TextItem| i.program && !i.unsure && !i.core && i.values.is_empty();
    let all = ops::find_words(&t, &ix, "");
    let item = all
        .iter()
        .filter(free)
        .find(|i| i.id.starts_with("crates/refugium-words/"))
        .unwrap();
    let bin = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tour-blame-bin");
    // Cargo as it answers on a broken compiler cache; or, once the words are in
    // the source, on words that do not compile.
    let run = |cargo: &str| {
        program(&bin.join("cargo"), cargo);
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_mr-studio"))
            .args([
                "text",
                &item.id,
                "Broken words",
                "--override",
                "why",
                "--project",
            ])
            .arg(p.root())
            .env("PATH", path)
            .env_remove("STUDIO_NO_RUST_CHECK")
            .env("STUDIO_NOW", NOW)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{o:?}");
        String::from_utf8(o.stderr).unwrap()
    };
    let was = bytes(&p);
    let said =
        run("#!/bin/sh\necho 'error: could not compile `version_check` (lib)' >&2\nexit 101\n");
    assert!(was == bytes(&p), "the edit was not taken back");
    assert_eq!(
        said.trim(),
        "The app does not build here, and this edit is not why. Studio could not check the edit, so it was taken back. (error: could not compile `version_check` (lib))"
    );
    let file = item.id.rsplit_once(':').unwrap().0;
    let bad = format!(
        "#!/bin/sh\ngrep -q 'Broken words' {file} || exit 0\nprintf 'error: expected\\n --> {file}:1:1\\n' >&2\nexit 101\n"
    );
    let said = run(&bad);
    assert!(was == bytes(&p), "the edit was not taken back");
    assert_eq!(
        said.trim(),
        "That text would stop the app from building, so it was taken back. (error: expected)"
    );
    // The project did not compile before the edit either.
    let said = run(&bad.replace("|| exit 0", "|| true"));
    assert!(said.contains("this edit is not why"), "{said}");
}

#[test]
fn a_command_that_shows_the_app_stays_off_the_desktop() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tour-desktop");
    let _ = std::fs::remove_dir_all(&dir);
    // Stand-ins: cargo builds nothing, Studio says what display it was given.
    program(&dir.join("bin/cargo"), "#!/bin/sh\nexit 0\n");
    program(
        &dir.join("target/debug/mr-studio"),
        "#!/bin/sh\ncase \"$*\" in *' open '*) echo /nowhere ;; *) echo \"[$DISPLAY][$WAYLAND_DISPLAY][$WAYLAND_SOCKET]\" ;; esac\n",
    );
    program(
        &dir.join("bin/Xvfb"),
        "#!/bin/sh\necho \"${1#:}\" >&3\nexec sleep 60\n",
    );
    std::fs::create_dir_all(dir.join("xvfb")).unwrap();
    std::fs::write(
        dir.join("xvfb/tools"),
        format!("{}\n", dir.join("bin/Xvfb").display()),
    )
    .unwrap();
    let run = |args: &[&str]| {
        let path = format!(
            "{}:{}",
            dir.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let o = std::process::Command::new("bash")
            .arg(repo().join("scripts/studio.sh"))
            .args(["cli", "--project", "x"])
            .args(args)
            .env("HOME", dir.join("home"))
            .env("PATH", path)
            .env("STUDIO_TARGET", dir.join("target"))
            .env("STUDIO_XVFB_DIR", dir.join("xvfb"))
            .env("DISPLAY", ":desktop")
            .env("WAYLAND_DISPLAY", "wayland-desktop")
            .env("WAYLAND_SOCKET", "9")
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(run(&["screens"]), "[][][]");
    for args in [
        &["copy-screen", "start"][..],
        &["--json", "todo", "a"],
        &["work-order", "b", "c"],
    ] {
        let said = run(args);
        let n = said
            .strip_prefix("[:")
            .and_then(|s| s.strip_suffix("][][]"));
        let n: u32 = n
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("{args:?}: {said}"));
        assert!(n >= 470, "{args:?}: {said}");
    }
    // With no hidden display there is none, and not the desktop's.
    program(&dir.join("bin/Xvfb"), "#!/bin/sh\nexit 1\n");
    assert_eq!(run(&["copy-screen", "start"]), "[][][]");
}

#[test]
fn a_copy_has_the_parts_and_rows_the_app_had() {
    let p = project("tour-held");
    let text = banner_text(&p);
    let t = Tree::load(&p).unwrap();
    let comp = t.elems[t.find(&text).unwrap()].comp;
    let page = t.address(t.uses(comp)[0]);
    // The app had the banner with its three lines and none of the rest that
    // shows at times or for each entry.
    let part = |i: usize| {
        serde_json::json!({"at": [text, page], "rows": [i], "rect": [100, 100 + 30 * i, 400, 20],
            "set": {"text": format!("\"{}\"", BANNER[i]), "color": "#f2b157ff"}})
    };
    let lines: Vec<_> = BANNER.iter().map(|b| {
        serde_json::json!({"text": format!("\"{b}\""), "icon": "DashIcon.warning", "action": "\"\""})
    }).collect();
    let seen: copy::Seen = serde_json::from_value(serde_json::json!({
        "shown": [], "texts": [],
        "state": {"DashboardBridge": {"banner": lines}},
        "parts": [part(0), part(1), part(2)],
    }))
    .unwrap();
    let from = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.address == page)
        .unwrap();
    copy::copy_screen(&p, &from.id, "Held", Some(&seen)).unwrap();
    let file = "yours/held.slint";
    let l = leaks(&p, file);
    assert!(l.is_empty(), "{l:?}");
    let src = std::fs::read_to_string(p.ui(file)).unwrap();
    for b in BANNER {
        assert_eq!(
            src.matches(&format!("text: \"{b}\";")).count(),
            1,
            "{b}:\n{src}"
        );
    }
    // A part that says its own place in a layout may only as one that shows at
    // times, so that is what it is in the copy.
    let left = src.replace("if true: ", "");
    assert!(!left.contains("if ") && !left.contains("for "), "{src}");
    // Nothing stands once for many.
    let c = yours::copy_of(&p, "your-held").unwrap();
    assert!(
        !c.once.iter().any(|l| l.contains("for each entry")),
        "{:?}",
        c.once
    );
    assert_eq!(changes(&p, "your-held"), Vec::<String>::new());
    // A line of it is changed alone.
    let second = by_words(&p, file, BANNER[1]);
    ops::hide(&p.clone().with_override("why".into(), Via::Cli), &second).unwrap();
    let got = changes(&p, "your-held");
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with("Hidden: "), "{got:?}");
}

#[test]
fn a_copy_of_a_dialog_names_the_page_behind_it() {
    let p = project("tour-dialog");
    let t = Tree::load(&p).unwrap();
    let from = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.id == "dialog/save-dialog")
        .unwrap();
    let said = |rect: [u32; 4]| {
        let seen: copy::Seen = serde_json::from_value(serde_json::json!({
            "shown": [], "texts": [], "state": {},
            "parts": [{"at": [from.address], "rows": [], "rect": rect, "set": {}}],
        }))
        .unwrap();
        copy::copy_screen(&p, &from.id, "Held", Some(&seen)).unwrap();
        let once = yours::copy_of(&p, "your-held").unwrap().once;
        ops::undo(&p).unwrap();
        once
    };
    let line = "the page behind the dialog: a copy holds the dialog alone";
    assert!(said([0, 0, 1240, 1240]).contains(&line.to_owned()));
    // A panel that shades no page has none behind it.
    assert!(!said([10, 10, 600, 400]).contains(&line.to_owned()));
}

/// Hiding the inside of a shared part hides the warnings its other uses show.
#[test]
fn hiding_the_inside_of_a_shared_part_asks_for_the_reason() {
    let p = project("tour-hide-shared");
    let t = Tree::load(&p).unwrap();
    for e in (0..t.elems.len()).filter(|&e| !t.comps[t.elems[e].comp].is_global) {
        assert!(
            !studio_engine::flags::warns_where_used(&t, e, &[])
                || ops::hide_flag(&t, e, &[], &[]).is_some(),
            "{}",
            t.address(e)
        );
    }
    let inside = "round/parts.slint#SelectableText/0.0";
    let shown = [shown_text(inside, "Harmless words")];
    assert!(ops::hide_seen(&p, inside, &shown, &[]).is_err());
}

/// A part moved in a column and then changed is listed as both.
#[test]
fn a_part_moved_and_changed_is_listed_as_both() {
    let p = project("tour-moved-changed");
    studio_engine::copy::copy_screen(&p, "start", "Third", None).unwrap();
    let a = by_words(&p, "yours/third.slint", "Where are you starting?");
    let o = ops::reorder(&p, &a, true, &[]).unwrap();
    let bold = NewStyle {
        weight: Some(700),
        ..NewStyle::default()
    };
    ops::set_style(&p, &o.address.unwrap(), &bold, false).unwrap();
    let got = changes(&p, "your-third");
    assert_eq!(got.len(), 2, "{got:#?}");
    assert!(got[0].starts_with("Moved: “Where are you"), "{got:#?}");
    assert!(got[1].contains("weight was 600, now 700"), "{got:#?}");
}

/// Undo where the app does not build for a reason of its own takes one edit
/// back, never the one before it too.
#[test]
fn an_undo_takes_back_one_edit_when_the_app_does_not_build() {
    let p = project("tour-undo-once");
    yours::new_screen(&p, "Kept").unwrap();
    let kept = bytes(&p);
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let item = ops::find_words(&t, &ix, "")
        .into_iter()
        .filter(|i| i.program && !i.unsure && !i.core && i.values.is_empty())
        .find(|i| i.id.starts_with("crates/refugium-words/"))
        .unwrap();
    let r = p.clone().with_override("why".into(), Via::Cli);
    ops::set_text(&r, &item.id, "Other words", false).unwrap();
    let bin = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tour-undo-bin");
    program(
        &bin.join("cargo"),
        "#!/bin/sh\necho 'error: no space' >&2\nexit 101\n",
    );
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_mr-studio"))
        .args(["undo", "--project"])
        .arg(p.root())
        .env("PATH", path)
        .env_remove("STUDIO_NO_RUST_CHECK")
        .env("STUDIO_NOW", NOW)
        .output()
        .unwrap();
    assert!(kept == bytes(&p), "the edit before went too: {o:?}");
    assert!(o.status.success(), "{o:?}");
}

/// A button the wallet dims at times stays a button in a copy, and the copy
/// names what it cannot say of it.
#[test]
fn a_copy_keeps_the_button_the_wallet_dims() {
    let p = project("tour-button");
    let t = Tree::load(&p).unwrap();
    let from = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.id == "dialog/open-dialog")
        .unwrap();
    let d = "round/save_dialog.slint#SlOpenDialog";
    let part = |at: &[&str], set: serde_json::Value| {
        let mut at: Vec<String> = at.iter().map(|a| (*a).to_owned()).collect();
        at.push(from.address.clone());
        serde_json::json!({"at": at, "rows": [], "rect": [284, 214, 73, 44], "set": set})
    };
    let (row, button) = (format!("{d}/0.2"), format!("{d}/0.2.0"));
    let seen: copy::Seen = serde_json::from_value(serde_json::json!({
        "shown": [], "texts": [], "state": {},
        "parts": [
            part(&[], serde_json::json!({})),
            part(&[&format!("{d}/0")], serde_json::json!({})),
            part(&[&row], serde_json::json!({})),
            part(&[&button], serde_json::json!({})),
            part(&["widgets.slint#IceButton/2", &button], serde_json::json!({})),
            part(&["widgets.slint#IceButton/2.1", &button],
                serde_json::json!({"text": "\"Open\"", "color": "#05213fff"})),
        ],
    }))
    .unwrap();
    copy::copy_screen(&p, &from.id, "Held", Some(&seen)).unwrap();
    let src = std::fs::read_to_string(p.ui("yours/held.slint")).unwrap();
    assert!(src.contains(":= IceButton {"), "{src}");
    assert!(src.contains("primary: true;"), "{src}");
    let once = yours::copy_of(&p, "your-held").unwrap().once;
    assert!(
        once.iter().any(|l| l.contains("sets its enabled")),
        "{once:?}"
    );
}
