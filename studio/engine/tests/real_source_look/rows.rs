//! Studio: a look that touches a warning (the spec 7.1 and
//! 7.2). The projects here have no Studio app: nothing is drawn, and rules 1 and
//! 2 are judged from the source alone.

use std::collections::BTreeMap;

use studio_engine::look;

use super::*;

const OVERVIEW: &str = "round/overview.slint";
const WIZARD: &str = "wizard/create.slint";
const PARTS: &str = "wizard/parts.slint";
const PALETTES: &str = "palettes.slint";
const PHRASE: &str = "changes how a warning the wallet shows looks, or whether it is in sight.\n";
const SAYS: &str = "This changes the look of the warning “";

/// What the source with `file` changed says it touches, against the source as
/// it is; each `old` of `plant` is replaced once by its `new`.
fn touched(p: &Project, file: &str, plant: &[(&str, &str)]) -> Option<look::Touched> {
    let before = Tree::load(p).unwrap();
    let over = planted_text(p, file, plant);
    let after = Tree::load_with(p, &over).unwrap();
    look::touched(p, &before, &after, &|a: &str| Some(a.to_owned())).unwrap()
}

fn planted_text(p: &Project, file: &str, plant: &[(&str, &str)]) -> BTreeMap<String, String> {
    let path = format!("crates/mr-gui-ui/ui/{file}");
    let mut text = p.read(&path).unwrap();
    for (old, new) in plant {
        assert!(text.contains(old), "{file}: no {old:?}");
        text = text.replacen(old, new, 1);
    }
    BTreeMap::from([(path, text)])
}

fn looks_of(records: &[serde_json::Value]) -> Vec<&serde_json::Value> {
    (records.iter())
        .filter(|r| field(r, "kind") == "warning-look")
        .collect()
}

#[test]
fn a_look_that_touches_a_warning_asks_once() {
    let p = project("look-asks");

    // A look of a label inside a shared button, which stands in a warning's box.
    let button = format!("crates/mr-gui-ui/ui/{PARTS}#WizButton/2.1");
    let button = button.trim_start_matches("crates/mr-gui-ui/ui/");
    let args = ["style", button, "--color", "#8FD0FF", "--everywhere"];
    let before = bytes(&p);
    let (code, out) = cli(&p, &args);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(PHRASE), "{out}");
    assert_eq!(out.matches("It also changes").count(), 0, "{out}");
    let line = (out.lines().find(|l| l.starts_with(SAYS))).unwrap_or_else(|| panic!("{out}"));
    assert!(line.contains(" more, on "), "{line}");
    assert!(line.matches(", ").count() > 1, "{line}");
    assert!(before == bytes(&p));
    ran(&p, &[&args[..], &["--override", "clearer"]].concat());
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "kind"), "warning-look");
    assert_eq!(field(&r[0], "after"), "");
    assert!(!r[0]["lost"].as_array().unwrap().is_empty(), "{r:?}");
    // Undo and Redo bring back a state that had its reasons.
    ran(&p, &["undo"]);
    ran(&p, &["redo"]);
    // A later change of the same part that touches no other warning.
    ran(&p, &["style", button, "--color", "#ffffff", "--everywhere"]);

    // The text of a warning itself: one finding of the new kind, not two.
    let warning = by_value(&p, OVERVIEW, "OverviewBridge.addendum-line");
    let args = ["style", &warning, "--size", "19", "--everywhere"];
    let (code, out) = cli(&p, &args);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(PHRASE), "{out}");
    assert_eq!(out.matches("It also changes").count(), 0, "{out}");
    // A line the program fills in is named as such (ruling on Q3).
    assert!(
        out.contains("look of the warning line “addendum line” ("),
        "{out}"
    );
    ran(&p, &[&args[..], &["--override", "larger"]].concat());
    let r = records(&p);
    assert_eq!(looks_of(&r).len(), 2, "{r:?}");
    // Words that are no warning, in no warning's box, are free.
    let plain = by_words(&p, START, "Where are you starting?");
    ran(&p, &["style", &plain, "--size", "31"]);
    assert_eq!(looks_of(&records(&p)).len(), 2);

    // The box, a button in it, a shared piece and a palette.
    let p = project("look-planted");
    let card = touched(
        &p,
        PARTS,
        &[(
            "    background: Theme.amber-ground;\n    border-width: 1px;",
            "    background: Theme.amber-ground;\n    border-width: 2px;",
        )],
    )
    .expect("the box");
    assert!(!card.warnings.is_empty());
    let button = touched(
        &p,
        WIZARD,
        &[(
            "                    label: r.action;\n",
            "                    label: r.action;\n                    height: 60px;\n",
        )],
    )
    .expect("a button in the box");
    assert!(!button.warnings.is_empty());

    // A shared piece's property that the look of a warning reads.
    let shared = [(
        "                    letter-spacing: 1.2px;\n                    color: Theme.amber;",
        "                    letter-spacing: root.lead-gap;\n                    color: Theme.amber;",
    )];
    let lead = "export component AmberCard inherits Rectangle {\n";
    let with = |gap: &str| format!("{lead}    in property <length> lead-gap: {gap};\n");
    let was = planted_text(&p, PARTS, &[(lead, &with("1px")), shared[0]]);
    let is = planted_text(&p, PARTS, &[(lead, &with("3px")), shared[0]]);
    let (was, is) = (
        Tree::load_with(&p, &was).unwrap(),
        Tree::load_with(&p, &is).unwrap(),
    );
    let gap = look::touched(&p, &was, &is, &|a: &str| Some(a.to_owned())).unwrap();
    assert!(gap.is_some(), "a shared piece");

    let amber = touched(&p, PALETTES, &[("amber: #F2B35B,", "amber: #FF2020,")]).expect("amber");
    assert!(amber.warnings.len() > 1);
    // A palette colour no warning reads.
    assert!(
        touched(
            &p,
            PALETTES,
            &[("cards-accent: #85e3d6", "cards-accent: #123456")]
        )
        .is_none()
    );
}

/// Once said, a later change of the same text that touches no other warning is
/// free, also where the program fills the text in (the spec 7.2).
#[test]
fn a_later_size_of_the_same_warning_is_not_asked_again() {
    let p = project("look-again");
    let line = "dashboard/dashboard.slint#DashboardScreen/0.0.0.3.0.0.1";
    ran(&p, &["style", line, "--size", "19", "--override", "larger"]);
    let (code, out) = cli(&p, &["style", line, "--size", "20"]);
    assert_eq!(code, Some(0), "{out}\n{:?}", records(&p));

    // The reason given in the window, where the screen's words are known, holds
    // for a change from a terminal, and not for words it did not see.
    let p = project("look-again-seen");
    let shown = |words: &str| {
        vec![studio_engine::flags::Shown {
            at: vec![line.to_owned()],
            text: words.to_owned(),
            amber: Some(true),
        }]
    };
    let size = |px: f32| NewStyle {
        size: Some(px),
        ..NewStyle::default()
    };
    let why = "larger".to_owned();
    let said = p
        .clone()
        .with_override(why, studio_engine::overrides::Via::Window);
    let first = shown("Move these coins before then");
    // The window also gives the other texts of the repeated row.
    let others = ["Move these coins before then".to_owned()];
    ops::set_style_seen(&said, line, &size(19.0), false, &first, &others).unwrap();
    let (code, out) = cli(&p, &["style", line, "--size", "20"]);
    assert_eq!(code, Some(0), "{out}\n{:?}", records(&p));
    ops::set_style_seen(&p, line, &size(21.0), false, &first, &others).unwrap();
    let new = shown("Your keys are lost");
    assert!(ops::set_style_seen(&p, line, &size(22.0), false, &new, &[]).is_err());
}

/// The source an edit leaves may hold a file the folder does not have yet (a
/// renamed screen). Its parts are in the tree, or their buttons read as taken
/// away.
#[test]
fn a_file_the_edit_makes_new_is_in_the_tree_after() {
    let p = project("look-new-file");
    let head = "export component AmberCard inherits Rectangle {\n";
    let import = format!("import {{ Fresh }} from \"fresh.slint\";\n{head}");
    let mut over = planted_text(&p, PARTS, &[(head, &import)]);
    let new = "crates/mr-gui-ui/ui/wizard/fresh.slint".to_owned();
    over.insert(new, "export component Fresh { }\n".to_owned());
    let t = Tree::load_with(&p, &over).unwrap();
    assert!(t.comp_named("Fresh").is_some());
}

/// Gone or reworded, a warning has its own kinds. One that only loses what made
/// it a warning is still there for the holder, and is asked about.
#[test]
fn a_warning_that_loses_its_colour_is_still_asked_about() {
    let p = project("look-unwarned");
    let lead = "export component AmberCard inherits Rectangle {\n";
    let line = |words: &str, color: &str| {
        format!("{lead}    Text {{ text: \"{words}\"; color: {color}; }}\n")
    };
    let load = |text: &str| Tree::load_with(&p, &planted_text(&p, PARTS, &[(lead, text)])).unwrap();
    let same = |a: &str| Some(a.to_owned());
    let was = load(&line("Please note this card", "Theme.amber"));
    let grey = load(&line("Please note this card", "#888888"));
    let found = look::touched(&p, &was, &grey, &same).unwrap();
    let found = found.expect("the colour that made it a warning");
    assert!(
        (found.warnings.iter()).any(|w| w.words == "Please note this card"),
        "{found:?}"
    );
    // A place with no element is not a warning that is gone.
    let unknown = |_: &str| Some("wizard/parts.slint#Nowhere/0".to_owned());
    let found = look::touched(&p, &was, &grey, &unknown)
        .unwrap()
        .expect("unknown");
    assert!(
        (found.warnings.iter()).any(|w| w.words == "Please note this card"),
        "{found:?}"
    );
    // Other words, or no text there any more: asked about as that.
    let other = load(&line("Please read this card", "#888888"));
    assert!(look::touched(&p, &was, &other, &same).unwrap().is_none());
    let gone = load(&format!("{lead}    Rectangle {{ }}\n"));
    assert!(look::touched(&p, &was, &gone, &same).unwrap().is_none());
    // The edit takes the element away.
    let removed = |_: &str| None;
    assert!(look::touched(&p, &was, &grey, &removed).unwrap().is_none());
}

/// Ruling on Q1: a warning that stands on no screen's own element has no
/// button of a screen in its box; the rail and the footer beside it are in it.
#[test]
fn a_window_wide_warning_keeps_the_buttons_of_the_window() {
    let p = project("look-window");
    let before = Tree::load(&p).unwrap();
    let load = |from: &str, to: &str| {
        Tree::load_with(&p, &planted_text(&p, "shell.slint", &[(from, to)])).unwrap()
    };
    let same = |a: &str| Some(a.to_owned());
    let notice = |t: Option<look::Touched>| {
        t.is_some_and(|t| t.warnings.iter().any(|w| w.words == "notice"))
    };
    let at = "        if root.profile.notice != \"\": ActionNotice {";
    let added = load(
        at,
        &format!("        IceButton {{ label: \"Extra\"; }}\n{at}"),
    );
    let found = look::touched(&p, &before, &added, &same).unwrap();
    assert!(notice(found.clone()), "added: {found:?}");
    let found = look::touched(&p, &added, &before, &same).unwrap();
    assert!(notice(found.clone()), "taken: {found:?}");
}

/// A person's confirmation lets the reason stand for no agent's later change.
#[test]
fn an_agent_is_asked_again_after_a_person_confirmed() {
    let p = project("look-confirmed");
    let line = "dashboard/dashboard.slint#DashboardScreen/0.0.0.3.0.0.1";
    let bot = ["--agent", "Claude"];
    let size = |px: &'static str| ["style", line, "--size", px];
    let (code, out) = cli(&p, &[&size("19")[..], &bot].concat());
    assert_eq!(code, Some(3), "{out}");
    ran(
        &p,
        &[&size("19")[..], &["--override", "larger"], &bot].concat(),
    );
    let id = field(looks_of(&records(&p))[0], "id").to_owned();
    let o = mr_command(p.root(), false, &["confirm-reason", &id, "--person", "Ann"])
        .env("STUDIO_TERMINAL", "1")
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let (code, out) = cli(&p, &[&size("20")[..], &bot].concat());
    assert_eq!(code, Some(3), "{out}");
}

/// Ruling on Q3: a line the program fills in is named by what is read on the
/// screen, and where that is not known, as such a line; never by its property
/// name as if that were its words.
#[test]
fn a_line_the_program_fills_in_is_not_named_by_its_property() {
    let p = project("look-named");
    let line = "dashboard/dashboard.slint#DashboardScreen/0.0.0.3.0.0.1";
    let (code, out) = cli(&p, &["style", line, "--size", "19"]);
    assert_eq!(code, Some(3), "{out}");
    let named = "the warning line “text” (the program fills in its words)";
    assert!(
        out.contains(&format!("This changes the look of {named}")),
        "{out}"
    );

    let style = studio_engine::ops::NewStyle {
        size: Some(19.0),
        ..Default::default()
    };
    // What the window says of the part: the element that shows the words, and
    // the uses around it.
    let t = Tree::load(&p).unwrap();
    let dashboard = t.comp_named("DashboardScreen").unwrap();
    let mut at: Vec<String> = (t.uses(dashboard).into_iter())
        .map(|u| t.address(u))
        .collect();
    at.push(line.to_owned());
    let seen = [studio_engine::flags::Shown {
        at,
        text: "Heir 2 can\nspend".into(),
        amber: None,
    }];
    let said = studio_engine::ops::set_style_seen(&p, line, &style, false, &seen, &[])
        .unwrap_err()
        .0;
    assert!(
        said.contains("This changes the look of the warning “Heir 2 can spend”"),
        "{said}"
    );
}

/// A reason holds for the warnings it names, and only as a said reason at an
/// address: with no words recorded it holds for none.
#[test]
fn a_reason_holds_for_a_warning_look_only_with_its_words() {
    let p = project("look-words");
    let a = by_value(&p, "wallet.slint", "line");
    let style = |p: &Project, size: f32, other: &str| {
        let s = NewStyle {
            size: Some(size),
            ..NewStyle::default()
        };
        let shown = [shown_text(&a, "Balance 0.5")];
        ops::set_style_seen(p, &a, &s, true, &shown, &[other.to_owned()]).map(drop)
    };
    let first = "Move these coins before then.";
    let yes = p.clone().with_override("because".into(), Via::Cli);
    style(&yes, 6.0, first).unwrap();
    let path = p.path(".studio/overrides.json");
    let kept = std::fs::read_to_string(&path).unwrap();
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0]["lost"].to_string().contains(first), "{r:?}");
    let no = Project::open(p.root()).unwrap();
    // The same warning on the screen: the reason stands.
    style(&no, 7.0, first).unwrap();
    ops::undo(&no).unwrap();
    // Another one is not named by it.
    style(&no, 8.0, "Do not send coins here.").unwrap_err();
    assert_eq!(no.refusal(), Some(3), "another warning");
    let changed = |key: &str, to: serde_json::Value| {
        let mut all: serde_json::Value = serde_json::from_str(&kept).unwrap();
        all[0][key] = to;
        std::fs::write(&path, all.to_string()).unwrap();
    };
    for (key, to) in [
        ("lost", serde_json::json!([])),
        ("reason", serde_json::json!("")),
        ("reason", serde_json::json!("\u{200b}")),
        ("address", serde_json::json!("")),
        ("address", serde_json::json!("wallet.slint#Elsewhere/0")),
        ("kind", serde_json::json!("unknown")),
    ] {
        changed(key, to.clone());
        assert!(style(&no, 9.0, first).is_err(), "{key}: {to}");
        assert_eq!(no.refusal(), Some(3), "{key}: {to}");
        std::fs::write(&path, &kept).unwrap();
    }
}

/// A copy of the wallet's save dialog: a warning with two buttons in its box.
fn a_copy_with_a_warning(name: &str) -> (Project, String) {
    let p = project(name);
    let copy = ["copy-screen", "dialog/save-dialog", "Mine"];
    ran(&p, &[&copy[..], &["--override", "a try"]].concat());
    let t = Tree::load(&p).unwrap();
    let row = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == "yours/mine.slint"
                && t.elems[e].children.len() == 2
                && (t.elems[e].children.iter()).all(|&k| t.elems[k].type_name == "IceButton")
        })
        .unwrap();
    (p.clone(), t.address(row))
}

/// A reason holds for the part it was given for. A new part at the address of
/// another, and one more button taken out of the same group, are other parts.
#[test]
fn a_reason_for_one_part_is_not_taken_for_another() {
    let (p, row) = a_copy_with_a_warning("look-other-part");
    let asked = |args: &[&str]| {
        let (code, out) = cli(&p, args);
        assert_eq!(code, Some(3), "{args:?}: {out}");
        assert!(out.contains(PHRASE), "{args:?}: {out}");
        ran(&p, &[args, &["--override", "only this one"]].concat());
    };
    let last = format!("{row}.1");
    asked(&["add", &last, "button"]);
    // At the same place: the first one moves on, and its reason with it.
    asked(&["add", &last, "main-button"]);
    let first = format!("{row}.0");
    asked(&["delete", &first]);
    asked(&["delete", &first]);
    // The reason went with its part, and holds for it there.
    let new = format!("{row}.1");
    let r = records(&p);
    let own = looks_of(&r)
        .into_iter()
        .filter(|r| field(r, "address") == new && field(r, "edit").contains("“Button”"));
    assert_eq!(own.count(), 1, "{r:?}");
}

/// A new name of a screen changes no look: what a look reads is the same
/// value, whatever the component around it is called.
#[test]
fn a_new_name_of_a_copied_screen_asks_nothing_about_looks() {
    let p = project("look-rename");
    let copy = ["copy-screen", "round-refresh", "Mine"];
    ran(&p, &[&copy[..], &["--override", "a try"]].concat());
    ran(&p, &["rename-screen", "your-mine", "Other"]);
    assert!(looks_of(&records(&p)).is_empty(), "{:?}", records(&p));
}

/// Ruled 2026-12-25: hiding a button of a warning's box asks, as deleting it
/// does, however it is hidden and on a copy too, and no reason given before
/// covers it. Showing it again is free.
#[test]
fn hiding_a_button_in_a_warnings_box_always_asks() {
    let (p, row) = a_copy_with_a_warning("look-hide");
    let button = format!("{row}.0");
    let asks = |args: &[&str]| {
        let before = bytes(&p);
        let (code, out) = cli(&p, args);
        assert_eq!(code, Some(3), "{args:?}: {out}");
        assert!(out.contains(PHRASE), "{args:?}: {out}");
        assert!(before == bytes(&p));
        ran(&p, &[args, &["--override", "not needed"]].concat());
    };
    asks(&["hide", &button]);
    ran(&p, &["show", &button]);
    // The reason of the first time is on record, and does not stand for this.
    asks(&["hide", &button]);
    ran(&p, &["show", &button]);
    // A part around the button, inside the box.
    asks(&["hide", &row]);

    // On the wallet's own screen, where it is a wallet button too.
    let p = project("look-hide-original");
    let t = Tree::load(&p).unwrap();
    let row = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == "round/save_dialog.slint"
                && t.elems[e].children.len() == 2
                && (t.elems[e].children.iter()).all(|&k| t.elems[k].type_name == "IceButton")
        })
        .unwrap();
    let button = format!("{}.0", t.address(row));
    let (code, out) = cli(&p, &["hide", &button]);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(PHRASE), "{out}");
}

/// The words of a warning on the screen can hold what nobody may keep.
#[test]
fn a_reason_for_a_look_keeps_no_seed_words() {
    let p = project("look-secret");
    let line = "dashboard/dashboard.slint#DashboardScreen/0.0.0.3.0.0.1";
    let seed = format!(
        "Move these coins before then: {}about",
        "abandon ".repeat(11)
    );
    let shown = [studio_engine::flags::Shown {
        at: vec![line.to_owned()],
        text: seed.clone(),
        amber: Some(true),
    }];
    let size = |px: f32| NewStyle {
        size: Some(px),
        ..NewStyle::default()
    };
    let yes = p.clone().with_override("larger".into(), Via::Window);
    ops::set_style_seen(&yes, line, &size(19.0), false, &shown, &[seed]).unwrap();
    let kept = std::fs::read_to_string(p.path(".studio/overrides.json")).unwrap();
    assert!(!kept.contains("abandon"), "{kept}");
    // What the record does not name, it does not cover.
    assert!(ops::set_style_seen(&p, line, &size(20.0), false, &shown, &[]).is_err());
}
