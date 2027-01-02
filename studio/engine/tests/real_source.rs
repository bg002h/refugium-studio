//! Every operation on a copy of the wallet's real source: it compiles after,
//! and undo gives back every byte.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use studio_engine::flags::Shown;
use studio_engine::ops::{self, NewArt, NewStyle, Outcome, Spot};
use studio_engine::overrides::Via;
use studio_engine::rust_text::RustIndex;
use studio_engine::slint_tree::Tree;
use studio_engine::{Project, check, journal, reach, screens, versions, zones};

mod common;
use common::{Base, git, project, project_with, repo, studio};

/// The clock `mr` runs at.
const NOW: &str = "2030-01-02T03:04:05Z";

/// Every file of the project but the undo history.
fn bytes(p: &Project) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let f = e.path();
            if f.ends_with(".studio/undo") || f.ends_with(".studio/.gitignore") {
                continue;
            }
            if f.is_dir() {
                // An empty folder left behind would show here.
                if !f.ends_with(".studio") {
                    out.insert(f.clone(), vec![]);
                }
                walk(&f, out);
            } else {
                out.insert(f.clone(), std::fs::read(&f).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&p.root().join("crates"), &mut out);
    walk(&p.root().join(".studio"), &mut out);
    out
}

/// Do one edit, compile, undo, redo, undo: the bytes come back each time.
fn round(
    p: &Project,
    what: &str,
    f: impl FnOnce(&Project) -> studio_engine::Result<Outcome>,
) -> Outcome {
    let before = bytes(p);
    let o = f(p).unwrap_or_else(|e| panic!("{what}: {e}"));
    let after = bytes(p);
    assert!(before != after, "{what}: nothing changed");
    check::check_ui(p, &BTreeMap::new()).unwrap_or_else(|e| panic!("{what}: {e}"));
    for f in after
        .keys()
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
    {
        syn::parse_file(&std::fs::read_to_string(f).unwrap()).unwrap();
    }
    ops::undo(p).unwrap();
    assert!(
        before == bytes(p),
        "{what}: undo did not give back every byte"
    );
    ops::redo(p).unwrap();
    assert!(after == bytes(p), "{what}: redo differs");
    ops::undo(p).unwrap();
    assert!(before == bytes(p), "{what}: second undo differs");
    o
}

/// The address of the element of `file` whose own words are `words`.
fn by_words(p: &Project, file: &str, words: &str) -> String {
    let t = Tree::load(p).unwrap();
    (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file)
        .find(|&e| {
            t.elems[e]
                .binds
                .iter()
                .any(|b| t.text(file, &b.value) == format!("\"{words}\""))
        })
        .map(|e| t.address(e))
        .unwrap_or_else(|| panic!("no “{words}” in {file}"))
}

const START: &str = "start.slint";

#[test]
fn hide_and_show_give_back_the_source() {
    let p = project("hide");
    // A hidden wallet button asks (the spec 7.4).
    let p = p.with_override("because".into(), Via::Cli);
    // A plain text, a button others name, an `if`, and a part in a grid.
    let text = by_words(&p, START, "Where are you starting?");
    let o = round(&p, "hide a text", |p| ops::hide(p, &text));
    assert!(o.flags.is_empty());
    let button = format!("{START}#StartScreen/create-button");
    round(&p, "hide a named button", |p| ops::hide(p, &button));
    let cond = format!("{START}#StartScreen/start-file-line");
    round(&p, "hide an if", |p| ops::hide(p, &cond));

    for a in [text, button, cond] {
        let before = bytes(&p);
        ops::hide(&p, &a).unwrap();
        let t = Tree::load(&p).unwrap();
        assert!(ops::is_hidden(&t, t.find(&a).unwrap()), "{a}");
        assert_eq!(ops::hidden(&t).len(), 1);
        assert!(ops::hide(&p, &a).is_err(), "hidden twice");
        ops::show(&p, &a).unwrap();
        let after = bytes(&p);
        for (f, b) in before
            .iter()
            .filter(|(f, _)| !f.to_string_lossy().contains(".studio"))
        {
            assert!(
                after.get(f) == Some(b),
                "{a}: show left {} different",
                f.display()
            );
        }
    }
}

#[test]
fn hiding_every_part_of_start_create_and_dashboard_compiles_or_changes_nothing() {
    let p = project("hide-many");
    let p = p.with_override("because".into(), Via::Cli);
    let t = Tree::load(&p).unwrap();
    let mut tried = 0;
    let mut hidden = 0;
    for c in ["StartScreen", "CreateScreen", "BalanceScreen"] {
        let Some(c) = t.comp_named(c) else { continue };
        // A spread of them: each takes a whole compile.
        let all = t.subtree(t.comps[c].root);
        for e in all.iter().skip(1).step_by((all.len() / 12).max(1)) {
            let a = t.address(*e);
            let before = bytes(&p);
            tried += 1;
            match ops::hide(&p, &a) {
                Ok(_) => {
                    hidden += 1;
                    ops::undo(&p).unwrap();
                }
                Err(e) => assert!(!e.0.is_empty()),
            }
            assert!(before == bytes(&p), "{a}");
        }
    }
    assert!(
        tried > 20 && hidden * 10 >= tried * 9,
        "{hidden} of {tried}"
    );
}

#[test]
fn hiding_a_warning_is_flagged_and_showing_it_takes_the_flag_away() {
    let p = project("flag-hide");
    let t = Tree::load(&p).unwrap();
    let e = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == START
                && t.elems[e]
                    .cond
                    .as_ref()
                    .is_some_and(|c| t.text(START, c).contains("open-refusal"))
        })
        .unwrap();
    let a = t.address(e);
    // A warning on a screen of the wallet's own: a reason and a record, no flag.
    let before = bytes(&p);
    let (code, out) = cli(&p, &["hide", &a]);
    assert_eq!(code, Some(3), "{out}");
    assert!(
        out.contains("changes a warning the wallet shows.\n"),
        "{out}"
    );
    assert!(before == bytes(&p));
    let hide = ["hide", a.as_str(), "--override", "because"];
    ran(&p, &hide);
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "kind"), "warning-hidden");
    assert!(ops::flags(&p).is_empty(), "{:?}", ops::flags(&p));
    ops::undo(&p).unwrap();
    assert!(before == bytes(&p), "undo did not give back every byte");
    ran(&p, &hide);
    assert_eq!(records(&p).len(), 1);
    // Showing it takes the record away, and undoing that puts it back.
    let hidden = bytes(&p);
    ran(&p, &["show", &a]);
    assert!(records(&p).is_empty(), "{:?}", records(&p));
    assert!(ops::flags(&p).is_empty());
    ops::undo(&p).unwrap();
    assert!(
        hidden == bytes(&p),
        "undo of show did not put the record back"
    );
}

fn text_id(p: &Project, words: &str) -> ops::TextItem {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::find_words(&t, &ix, words)
        .into_iter()
        .find(|i| i.words == words)
        .unwrap_or_else(|| panic!("no “{words}”"))
}

#[test]
fn screen_text_changes_and_keeps_its_values() {
    let p = project("text");
    let i = text_id(&p, "Where are you starting?");
    round(&p, "change a text", |p| {
        ops::set_text(p, &i.id, "Where shall we \"begin\"?\nSay", false)
    });
    let i = text_id(&p, "This window uses Bitcoin {network name}.");
    round(&p, "change words around a value", |p| {
        ops::set_text(
            p,
            &i.id,
            "{network name} is the Bitcoin network of this window.",
            false,
        )
    });
    let before = bytes(&p);
    let e = ops::set_text(&p, &i.id, "This window uses Bitcoin.", false).unwrap_err();
    assert!(e.0.contains("{network name}"), "{e}");
    let e = ops::set_text(&p, &i.id, "{network name} and {network name}", false).unwrap_err();
    assert!(e.0.contains("{network name}"), "{e}");
    assert!(before == bytes(&p));
    ops::set_text(
        &p,
        &i.id,
        "{network name} is the network. Use {braces} too",
        false,
    )
    .unwrap();
    assert_eq!(
        text_id(&p, "{network name} is the network. Use {braces} too")
            .values
            .len(),
        1
    );
}

#[test]
fn every_screen_text_reads_back_the_same() {
    let p = project("text-all");
    let t = Tree::load(&p).unwrap();
    let mut n = 0;
    for e in &t.elems {
        for b in &e.binds {
            let Some(x) = &b.expr else { continue };
            for s in studio_engine::texts::in_expression(x) {
                let shown = s.template.shown();
                let back = s.template.edited(&shown).unwrap();
                assert_eq!(back.shown(), shown);
                let src = studio_engine::texts::slint_expr(&back);
                let doc = studio_engine::slint_tree::parse_text(
                    &format!("component A {{ property <string> a: {src}; }}"),
                    Path::new("a.slint"),
                );
                assert!(doc.is_ok(), "{src}");
                n += 1;
            }
        }
    }
    assert!(n > 300, "{n}");
}

#[test]
fn program_text_changes_here_and_everywhere() {
    let p = project("rust-text");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    // A constant used in more than one place.
    let many = ix
        .texts
        .iter()
        // A Free words file.
        .filter(|r| r.file == "crates/refugium-words/src/shell.rs")
        .filter(|r| r.template.values().is_empty() && r.template.weight() > 8)
        .find(|r| r.constant.as_ref().is_some_and(|c| ix.uses_of(c).len() > 1))
        .unwrap();
    let words = many.template.shown();
    let item = ops::find_words(&t, &ix, &words)
        .into_iter()
        .find(|i| i.words == words && i.program)
        .unwrap();
    assert!(!item.same.is_empty());
    // "Here" is the place in the Free words file.
    let here = std::iter::once(&item.id)
        .chain(item.same.iter().map(|s| &s.id))
        .find(|i| i.starts_with("crates/refugium-words/src/shell.rs:"))
        .unwrap()
        .clone();
    let o = round(&p, "here", |p| {
        ops::set_text(p, &here, "New words here", false)
    });
    assert!(o.rebuild);
    let o = round(&p, "everywhere", |p| {
        ops::set_text(p, &item.id, "New words everywhere", true)
    });
    assert!(o.rebuild);
    ops::set_text(&p, &item.id, "New words everywhere", true).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let c = many.constant.clone();
    assert!(
        ix.texts
            .iter()
            .any(|r| r.constant == c && r.template.shown() == "New words everywhere")
    );
    ops::undo(&p).unwrap();

    // A text with a value filled in by `format!`.
    let ix = RustIndex::load(&p).unwrap();
    let f = ix
        .texts
        .iter()
        .find(|r| r.is_format && r.template.values().len() == 1 && r.template.weight() > 8)
        .unwrap();
    let id = format!("{}:{}", f.file, f.range.start);
    let value = format!("{{{}}}", f.template.values()[0].0);
    // The program fills in values only in Warned places, so with a reason.
    let with_reason = p.clone().with_override("because".into(), Via::Cli);
    round(&with_reason, "a filled-in text", |p| {
        ops::set_text(p, &id, &format!("Say {value} {{now}}"), false)
    });
    let e = ops::set_text(&p, &id, "Say now", false).unwrap_err();
    assert!(e.0.contains(&value), "{e}");
}

#[test]
fn style_of_a_text_and_of_a_shared_button() {
    let p = project("style").with_override("because".into(), Via::Cli);
    let a = by_words(&p, START, "Where are you starting?");
    round(&p, "style a text", |p| {
        ops::set_style(
            p,
            &a,
            &NewStyle {
                size: Some(31.0),
                weight: Some(400),
                color: Some("Amber".into()),
                align: Some("center".into()),
            },
            false,
        )
    });
    let b = format!("{START}#StartScreen/create-button");
    let big = NewStyle {
        size: Some(19.0),
        ..NewStyle::default()
    };
    let e = ops::set_style(&p, &b, &big, false).unwrap_err();
    assert!(e.0.contains("everywhere"), "{e}");
    round(&p, "style every button", |p| {
        ops::set_style(p, &b, &big, true)
    });
    let before = bytes(&p);
    let bad = NewStyle {
        color: Some("sparkly".into()),
        ..NewStyle::default()
    };
    assert!(ops::set_style(&p, &a, &bad, false).is_err());
    assert!(before == bytes(&p));
}

#[test]
fn order_changes_and_keeps_notes_on_their_part() {
    let p = project("order");
    let b = format!("{START}#StartScreen/create-button");
    let t = Tree::load(&p).unwrap();
    let a = t.address(t.find(&b).unwrap());
    ops::note(&p, &a, "Make this one louder").unwrap();
    let o = round(&p, "move down", |p| ops::reorder(p, &a, true, &[]));
    ops::reorder(&p, &a, true, &[]).unwrap();
    let t = Tree::load(&p).unwrap();
    let now = t.address(t.find(&b).unwrap());
    assert_ne!(now, a);
    assert_eq!(o.address.as_deref(), Some(now.as_str()));
    assert_eq!(ops::notes(&p)[0].address, now);
    ops::reorder(&p, &now, false, &[]).unwrap();
    let t = Tree::load(&p).unwrap();
    assert_eq!(t.address(t.find(&b).unwrap()), a);
}

#[test]
fn art_goes_in_changes_and_comes_out() {
    let p = project("art");
    let a = by_words(&p, START, "Where are you starting?");
    let o = round(&p, "art in", |p| {
        ops::insert_art(p, &a, "calendar-shield-ink", Spot::default())
    });
    let im = o.address.unwrap();
    round(&p, "art in a row", |p| {
        let b = format!("{START}#StartScreen/create-button");
        ops::insert_art(
            p,
            &b,
            "icon-scan",
            Spot {
                before: true,
                ..Spot::default()
            },
        )
    });
    ops::insert_art(&p, &a, "calendar-shield-ink", Spot::default()).unwrap();
    let art_dir = manifest(&p)["ui"]["art_dir"].as_str().unwrap().to_owned();
    assert!(
        p.path(&format!("{art_dir}/calendar-shield-ink.svg"))
            .is_file()
    );
    round(&p, "art set", |p| {
        ops::edit_art(
            p,
            &im,
            &NewArt {
                width: Some(96.0),
                align: Some("right".into()),
                color: Some("#A8E0FF".into()),
                by: None,
            },
        )
    });
    round(&p, "art own colours", |p| {
        ops::edit_art(
            p,
            &im,
            &NewArt {
                color: Some("none".into()),
                ..NewArt::default()
            },
        )
    });
    round(&p, "art replaced", |p| {
        ops::replace_art(p, &im, "icon-plates")
    });
    round(&p, "art out", |p| ops::remove_art(p, &im));
    round(&p, "background", |p| {
        ops::set_background(p, &a, "icon-plates")
    });
    assert!(ops::remove_art(&p, &a).is_err());
    assert!(ops::insert_art(&p, &a, "no-such-art", Spot::default()).is_err());
}

/// Also directly in a screen kept in a folder of its own.
#[test]
fn art_put_in_is_the_part_selected_next() {
    let p = project("art-root");
    let t = Tree::load(&p).unwrap();
    let c = (0..t.comps.len())
        .find(|&c| t.comps[c].name == "DashboardPresentation")
        .unwrap();
    let parts = t.elems[t.comps[c].root].children.clone();
    let last = t.address(*parts.last().unwrap());
    for &e in &parts[..parts.len() - 1] {
        ops::note(&p, &last, "Look at this").unwrap();
        let o = ops::insert_art(&p, &t.address(e), "icon-scan", Spot::default()).unwrap();
        let now = Tree::load(&p).unwrap();
        // A note stays with its part.
        let on = now.find(&ops::notes(&p)[0].address).unwrap();
        assert_eq!(
            now.elems[on].children.len(),
            t.elems[*parts.last().unwrap()].children.len()
        );
        assert_eq!(ops::title(&now, on), ops::title(&t, *parts.last().unwrap()));
        let at = o.address.unwrap();
        let i = now.find(&at).unwrap_or_else(|x| panic!("{at}: {x}"));
        assert!(ops::title(&now, i).contains("icon scan"), "{at}");
        ops::undo(&p).unwrap();
        ops::undo(&p).unwrap();
    }
}

#[test]
fn wiring_is_flagged_when_the_button_did_work() {
    let p = project("wire");
    let node = format!("{START}#StartScreen/node-button");
    let o = round(&p, "wire a button that opens a screen", |p| {
        ops::wire(p, &node, "rail-settings")
    });
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    let create = format!("{START}#StartScreen/create-button");
    // Its work is what the screens and the wallet program pass to each other.
    let before = bytes(&p);
    let (code, out) = cli(&p, &["wire", &create, "dashboard"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(
        out.contains("changes what the screens and the wallet program pass to each other.\n"),
        "{out}"
    );
    assert!(before == bytes(&p));
    let out = ran(&p, &["wire", &create, "dashboard", "--override", "because"]);
    assert!(out.contains("  OVERRIDE: "), "{out}");
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    let kinds: Vec<_> = records(&p)
        .iter()
        .map(|r| field(r, "kind").to_owned())
        .collect();
    assert_eq!(kinds, ["bridge"]);
    assert_eq!(ops::flags(&p).len(), 1);
    assert_eq!(ops::flags(&p)[0].kind, "button");
    ops::undo(&p).unwrap();
    assert!(before == bytes(&p), "undo did not give back every byte");
    ran(&p, &["wire", &create, "dashboard", "--override", "because"]);
    // The words inside the button find the button.
    ran(&p, &["wire", &create, "tour", "--override", "because"]);
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    let tour = r.iter().find(|r| r.id == "tour").unwrap();
    assert!(
        tour.ways
            .iter()
            .any(|w| w.on == "Start" && w.how == "direct"),
        "{:?}",
        tour.ways
    );
    assert!(ops::wire(&p, &create, "nowhere").is_err());
}

#[test]
fn screens_and_ways_in_are_read_from_the_source() {
    let p = project("reach");
    let t = Tree::load(&p).unwrap();
    let s = screens::list(&p, &t).unwrap();
    for id in [
        "start",
        "dashboard",
        "create-setup/step-1",
        "restore/step-2",
        "tour",
    ] {
        assert!(s.iter().any(|s| s.id == id), "{id}");
    }
    let r = reach::reach(&p, &t).unwrap();
    let ways = |id: &str| &r.iter().find(|r| r.id == id).unwrap().ways;
    assert!(
        ways("rail-settings")
            .iter()
            .any(|w| w.on == "Start" && w.how == "direct")
    );
    assert!(ways("create-setup").iter().any(|w| w.on == "Start"));
    assert!(
        ways("rail-plates")
            .iter()
            .any(|w| w.control.contains("Plates") && w.how == "direct")
    );
    // Nothing in the app opens the tour today.
    assert!(ways("tour").is_empty(), "{:?}", ways("tour"));
}

#[test]
fn versions_save_load_and_compare() {
    let p = project("versions");
    versions::mark_original(&p).unwrap();
    let start = bytes(&p);
    let a = by_words(&p, START, "Where are you starting?");
    ops::hide(&p, &a).unwrap();
    ops::insert_art(
        &p,
        &format!("{START}#StartScreen/create-button"),
        "icon-scan",
        Spot::default(),
    )
    .unwrap();
    versions::save(&p, "no title").unwrap();
    let one = bytes(&p);
    ops::note(&p, &a, "hm").unwrap();
    versions::save(&p, "with note").unwrap();
    let c = versions::compare(&p, "no title", Some("with note")).unwrap();
    assert_eq!(c.only_second.len(), 1);
    assert!(c.only_first.is_empty() && c.diff.is_empty());
    let round_trip = |name: &str, want: &BTreeMap<PathBuf, Vec<u8>>| {
        let before = bytes(&p);
        versions::load(&p, name).unwrap();
        assert!(*want == bytes(&p), "{name}");
        ops::undo(&p).unwrap();
        assert!(before == bytes(&p), "undo of {name}");
        ops::redo(&p).unwrap();
    };
    round_trip("no-title", &one);
    round_trip("Original", &start);
    let l = versions::list(&p).unwrap();
    assert_eq!(l.len(), 3);
    assert_eq!(l.iter().filter(|v| v.current).count(), 1);
    assert!(versions::save(&p, "../x").is_err());
    assert!(versions::save(&p, "Original").is_err());
}

#[test]
fn undo_refuses_after_an_outside_change_and_a_new_edit_ends_redo() {
    let p = project("undo");
    let a = by_words(&p, START, "Where are you starting?");
    ops::hide(&p, &a).unwrap();
    let f = p.ui(START);
    let s = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, format!("{s}\n")).unwrap();
    let e = ops::undo(&p).unwrap_err();
    assert!(e.0.contains("outside Studio"), "{e}");
    std::fs::write(&f, s).unwrap();
    ops::undo(&p).unwrap();
    ops::note(&p, &a, "x").unwrap();
    assert!(ops::redo(&p).is_err());
    assert_eq!(journal::entries(&p).len(), 1);
}

/// Why Studio calls each element a warning, by address.
fn labels(p: &Project) -> BTreeMap<String, Option<String>> {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    (0..t.elems.len())
        .filter(|&e| !t.comps[t.elems[e].comp].is_global)
        .map(|e| {
            let a = t.address(e);
            let i = ops::inspect(p, &t, &ix, &a, &[]).unwrap();
            (a, i.warning)
        })
        .collect()
}

/// The first element of `file` one of whose values is written as `value`.
fn by_value(p: &Project, file: &str, value: &str) -> String {
    let t = Tree::load(p).unwrap();
    (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file)
        .find(|&e| {
            t.elems[e]
                .binds
                .iter()
                .any(|b| t.text(file, &b.value) == value)
        })
        .map(|e| t.address(e))
        .unwrap_or_else(|| panic!("no {value} in {file}"))
}

#[test]
fn a_warning_label_is_on_the_warning_itself() {
    let p = project("warn-label");
    let all = labels(&p);
    let t = Tree::load(&p).unwrap();
    // Never on a page, a scroll area, a dialog or a button.
    for (a, why) in all.iter().filter(|(_, w)| w.is_some()) {
        let e = t.find(a).unwrap();
        let base = t.base(e);
        let inside = t.subtree(e);
        let has = |k: &str| inside.iter().any(|&x| t.elems[x].type_name == k);
        assert!(
            !["Flickable", "Window"].contains(&base.as_str())
                && !has("Flickable")
                && !has("IceButton")
                && !has("Modal"),
            "{a} is called a warning: {why:?}"
        );
    }
    for a in [
        "start.slint#StartScreen",
        "round/node.slint#NodeScreen",
        "round/overview.slint#OverviewBody",
        "round/save_dialog.slint#SlSaveDialog",
        "dashboard/dashboard.slint#Dashboard",
    ] {
        if let Some(w) = all.get(a) {
            assert_eq!(*w, None, "{a}");
        }
    }
    // On the words, and on the frame that only holds them.
    for (file, value) in [
        ("round/overview.slint", "OverviewBridge.minted-line"),
        ("round/overview.slint", "OverviewBridge.addendum-line"),
        ("round/overview.slint", "OverviewBridge.notice"),
        ("round/overview.slint", "OverviewBridge.add-refusal"),
        ("round/node.slint", "NodeBridge.port-refusal"),
        ("round/save_dialog.slint", "SaveLoadBridge.save-warning"),
        ("start.slint", "root.open-refusal"),
        ("start.slint", "NodeBridge.launch-error"),
        ("wizard/create.slint", "\"REFUSED BY \" + r.source"),
    ] {
        let a = by_value(&p, file, value);
        // A text is called a warning; a frame in the warning colour that holds
        // more says that hiding it hides one. Either way hiding it is flagged.
        let t = Tree::load(&p).unwrap();
        let flagged = ops::hide_flag(&t, t.find(&a).unwrap(), &[], &[]).is_some();
        assert!(all[&a].is_some() || flagged, "{value} ({a}) is no warning");
    }
}

#[test]
fn hiding_what_holds_a_warning_says_which_words_go() {
    let p = project("warn-inside");
    let p = p.with_override("because".into(), Via::Cli);
    let line = by_value(&p, "round/overview.slint", "OverviewBridge.addendum-line");
    let o = round(&p, "hide amber words", |p| ops::hide(p, &line));
    assert_eq!(o.overrides.len(), 1, "{o:?}");
    assert_eq!(o.overrides[0].kind, "warning-hidden");
    let flag = |a: &str| {
        let t = Tree::load(&p).unwrap();
        ops::hide_flag(&t, t.find(a).unwrap(), &[], &[]).unwrap()
    };
    assert!(flag(&line).starts_with("A warning or refusal is hidden"));
    // The group around it holds a button too.
    let group = line.rsplit_once('.').unwrap().0.to_owned();
    let o = round(&p, "hide its group", |p| ops::hide(p, &group));
    // The button is in the box of other warnings, so hiding it asks too.
    let kinds: Vec<&str> = o.overrides.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(kinds, ["bridge", "warning-hidden", "warning-look"], "{o:?}");
    assert!(flag(&group).contains("this also hides a warning: “"));
    let plain = by_words(&p, START, "Where are you starting?");
    let o = round(&p, "hide plain words", |p| ops::hide(p, &plain));
    assert!(o.flags.is_empty() && o.overrides.is_empty(), "{o:?}");
}

/// Prints the label of every part, for the list in the report.
#[test]
#[ignore = "a listing, not a check"]
fn list_warning_labels() {
    let p = project("warn-list");
    for (a, w) in labels(&p) {
        if let Some(w) = w {
            println!("LABEL {a} | {w}");
        }
    }
}

#[test]
fn making_a_button_open_what_it_opens_already_changes_nothing() {
    let p = project("wire-same");
    let node = format!("{START}#StartScreen/node-button");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let opens = |a: &str| {
        let i = ops::inspect(&p, &t, &ix, a, &[]).unwrap();
        i.press.unwrap()
    };
    let now = opens(&node);
    assert_eq!((now.opens.len(), now.work.len()), (1, 0), "{now:?}");
    let before = bytes(&p);
    let e = ops::wire(&p, &node, &now.opens[0]).unwrap_err();
    assert!(e.0.contains("opens that already"), "{e}");
    // Nothing chosen is nothing done.
    let e = ops::wire(&p, &node, "").unwrap_err();
    assert!(e.0.contains("Choose a screen first"), "{e}");
    assert!(before == bytes(&p));
    assert!(ops::edits(&p).is_empty() && ops::flags(&p).is_empty());
}

#[test]
fn a_change_to_a_shared_part_says_on_how_many_screens() {
    let p = project("shared").with_override("because".into(), Via::Cli);
    let t = Tree::load(&p).unwrap();
    let brand = t.comp_named("IceButton").unwrap();
    let name = t.address(t.comps[brand].root);
    let text = (t.subtree(t.comps[brand].root).into_iter())
        .find(|&e| t.base(e) == "Text")
        .map(|e| t.address(e))
        .unwrap();
    let style = NewStyle {
        size: Some(19.0),
        ..NewStyle::default()
    };
    let o = round(&p, "a shared look", |p| {
        ops::set_style(p, &text, &style, true)
    });
    assert!(o.message.contains("This changes on "), "{name}: {o:?}");
    assert!(o.message.contains(" screens"), "{o:?}");
    // A picture that other parts are made with.
    let pic = (0..t.elems.len())
        .find(|&e| {
            t.base(e) == "Image"
                && t.uses(t.elems[e].comp).len() > 3
                && t.elems[e].type_name == "Image"
        })
        .unwrap();
    let piece = studio_engine::art::library(&studio_engine::art::library_dir(&p))
        .unwrap()
        .into_iter()
        .find(|a| a.kind == "art")
        .unwrap();
    let a = t.address(pic);
    let o = round(&p, "a shared picture", |p| {
        ops::replace_art(p, &a, &piece.id)
    });
    assert!(o.message.contains("This changes on "), "{o:?}");
    ops::replace_art(&p, &a, &piece.id).unwrap();
    // The build report lists the edits with the same words.
    assert!(ops::edits(&p)[0].label.contains("This changes on "));
    // Beside it, or behind it, a new picture is in as many places.
    let o = round(&p, "new art in a shared part", |p| {
        ops::insert_art(p, &a, &piece.id, Spot::default())
    });
    assert!(o.message.contains("This changes on "), "{o:?}");
    // A picture behind the window would be behind every screen.
    let before = bytes(&p);
    let e = ops::set_background(&p, "shell.slint#AppWindow/0", &piece.id).unwrap_err();
    assert!(e.0.contains("every screen"), "{e}");
    assert!(before == bytes(&p));
    // A whole screen can have one, and it is on that screen only.
    let start = (screens::list(&p, &Tree::load(&p).unwrap()).unwrap())
        .into_iter()
        .find(|s| s.id == "start")
        .unwrap();
    let o = round(&p, "behind a whole screen", |p| {
        ops::set_background(p, &start.address, &piece.id)
    });
    assert!(o.address.unwrap().contains("StartScreen"));
    assert!(!o.message.contains("This changes"), "{}", o.message);
    // A part of one screen says nothing of the kind.
    let one = by_words(&p, START, "Where are you starting?");
    let o = ops::set_style(&p, &one, &style, false).unwrap();
    assert!(!o.message.contains("This changes"), "{o:?}");
}

#[test]
fn words_that_may_come_from_several_places_are_never_guessed() {
    let p = project("unsure");
    let p = p.with_override("because".into(), Via::Cli);
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let many = (ix.texts.iter())
        .filter(|r| r.template.values().is_empty() && r.template.weight() > 8)
        // Exercise a genuine choice between an editable use and a protected one.
        .find(|r| {
            r.constant.as_ref().is_some_and(|c| {
                let uses = ix.uses_of(c);
                let core = |u: &&studio_engine::rust_text::RustUse| {
                    p.manifest().zone_of(&u.file) == zones::Zone::Core
                };
                uses.iter().any(core) && uses.iter().any(|u| !core(u))
            })
        })
        .unwrap();
    let words = many.template.shown();
    // The app shows them, and nothing says through which of the uses.
    let start = format!("{START}#StartScreen");
    let i = ops::inspect(&p, &t, &ix, &start, &[words.as_str().into()]).unwrap();
    let item = (i.texts.iter())
        .find(|x| x.shown.as_deref() == Some(&*words))
        .unwrap();
    let j = serde_json::to_value(item).unwrap();
    assert_eq!(j["unsure"], true, "{j}");
    // Every place it can be is there to choose from, and each can be changed.
    let uses = ix.uses_of(many.constant.as_ref().unwrap()).len();
    assert!(item.same.len() >= uses, "{j}");
    let before = bytes(&p);
    let e = ops::set_text(&p, &item.id, "New words", false).unwrap_err();
    assert!(e.0.contains("places"), "{e}");
    assert!(before == bytes(&p));
    let (mut core, mut words) = (0, 0);
    for s in &item.same {
        let file = s.id.rsplit_once(':').unwrap().0;
        if p.manifest().zone_of(file) == zones::Zone::Core {
            let was = p.read(file).unwrap();
            let e = ops::set_text(&p, &s.id, "New words", false).unwrap_err();
            assert!(e.0.contains("would change the wallet's core"), "{e}");
            assert_eq!(p.read(file).unwrap(), was);
            core += 1;
            continue;
        }
        words += 1;
        round(&p, &s.place, |p| {
            ops::set_text(p, &s.id, "New words", false)
        });
    }
    println!("core {core} words {words}");
    assert!(words > 0, "no place left to change");
}

/// A component's own words are those shown, unless its use sets others.
#[test]
fn words_a_component_says_by_itself_are_found_there() {
    let p = project("default");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let c = (0..t.comps.len())
        .find(|&c| t.elems[t.comps[c].root].comp == c && t.comps[c].name == "StartFlowHeader")
        .unwrap();
    let label = |e: usize| {
        let b = t.elems[e].binds.iter().find(|b| b.name == "back-label")?;
        Some(b.expr.as_ref()?.text().to_string())
    };
    let show = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].comp == c
                && (t.elems[e].binds.iter())
                    .filter_map(|b| b.expr.as_ref())
                    .any(|x| x.text().to_string().contains("back-label"))
        })
        .unwrap();
    let uses = t.uses(c);
    for by_itself in [true, false] {
        let fits = |u: usize| match label(u) {
            None => by_itself,
            Some(x) => !by_itself && x.contains("Back to start"),
        };
        let u = *uses.iter().find(|&&u| fits(u)).unwrap();
        let s = Shown {
            at: vec![t.address(show), t.address(u)],
            text: "Back to start".into(),
            amber: None,
        };
        let i = ops::place_of(&t, &ix, &s).unwrap();
        assert!(!i.unsure, "{i:?}");
        let at = if by_itself {
            "StartFlowHeader"
        } else {
            "AppWindow"
        };
        assert!(i.place.contains(&format!("({at}, back label)")), "{i:?}");
    }
}

#[test]
fn nudges_in_a_row_are_one_undo_step() {
    let p = project("nudge");
    let at = format!("{START}#StartScreen");
    let piece = studio_engine::art::library(&studio_engine::art::library_dir(&p))
        .unwrap()
        .into_iter()
        .find(|a| a.kind == "art")
        .unwrap();
    let free = Spot {
        at: Some((40.0, 40.0)),
        ..Spot::default()
    };
    // The start page holds a warning; the reason given here holds for the nudges.
    let yes = Project::open(p.root()).unwrap();
    let yes = yes.with_override("because".into(), Via::Cli);
    let o = ops::insert_art(&yes, &at, &piece.id, free).unwrap();
    let a = o.address.unwrap();
    let before = bytes(&p);
    let by = |x: f32, y: f32| NewArt {
        by: Some((x, y)),
        ..NewArt::default()
    };
    for _ in 0..3 {
        ops::edit_art(&p, &a, &by(1.0, 0.0)).unwrap();
    }
    ops::edit_art(&p, &a, &by(0.0, 10.0)).unwrap();
    let after = bytes(&p);
    assert_eq!(ops::edits(&p).len(), 2);
    ops::undo(&p).unwrap();
    assert!(before == bytes(&p), "one undo takes all nudges back");
    ops::redo(&p).unwrap();
    assert!(after == bytes(&p));
    // Something else in between starts a new step.
    ops::hide(&p, &a).unwrap();
    ops::show(&p, &a).unwrap();
    let mid = bytes(&p);
    ops::edit_art(&p, &a, &by(1.0, 0.0)).unwrap();
    ops::undo(&p).unwrap();
    assert!(mid == bytes(&p));
}

#[test]
fn no_way_in_says_what_the_button_of_that_name_does() {
    let p = project("instead");
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    let tour = r.iter().find(|r| r.id == "tour").unwrap();
    assert!(tour.ways.is_empty());
    let i = tour.instead.as_ref().unwrap();
    assert!(i.contains("opens the panel") && i.contains("Start"), "{i}");
    assert!(r.iter().all(|r| r.ways.is_empty() || r.instead.is_none()));
}

/// Names in saved files and words the program compares with are not words on
/// the screen: changing one would break the file or the program.
#[test]
fn names_the_program_reads_by_are_not_offered_as_words() {
    let p = project("keys");
    let ix = RustIndex::load(&p).unwrap();
    let mut seen = [0; 4];
    let dirs: Vec<String> = manifest(&p)["words"]["dirs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap().to_owned())
        .collect();
    for (f, dir) in dirs
        .iter()
        .flat_map(|d| rust_files(&p.path(d)).into_iter().map(move |f| (f, d)))
    {
        let src = std::fs::read_to_string(&f).unwrap();
        let at = f.to_string_lossy().into_owned();
        let at = &at[at.find(dir.as_str()).unwrap()..];
        for line in src.lines() {
            let start = line.as_ptr() as usize - src.as_ptr() as usize;
            let kinds = [
                line.trim().starts_with('"') && line.contains("\": self."),
                line.contains(".get(\""),
                line.contains("field(v, \""),
                line.trim().starts_with('"') && line.contains("\" => "),
            ];
            for (k, _) in kinds.iter().enumerate().filter(|(_, y)| **y) {
                let lead = ["\"", ".get(\"", "field(v, \"", "\""][k];
                let quote = line.find(lead).unwrap() + lead.len();
                let word = line[quote..].split('"').next().unwrap();
                if word.chars().any(char::is_alphabetic) {
                    seen[k] += 1;
                    let bad = (ix.texts.iter())
                        .find(|t| t.file == at && t.range.start == start + quote - 1);
                    assert!(bad.is_none(), "{at}: {line}");
                }
            }
        }
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

fn rust_files(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let f = e.path();
        if f.is_dir() {
            v.extend(rust_files(&f));
        } else if f.extension().is_some_and(|x| x == "rs") {
            v.push(f);
        }
    }
    v
}

/// The three texts of the dashboard's amber banner: one part, a repeated row.
const BANNER: [&str; 3] = [
    "Heir 2 can spend 0.42000000 BTC in Epoch I from block 935,000, estimated between block 1 and block 2: move these coins before then.",
    "The next member of Family vault is registered on fewer signers than its quorum needs",
    "Move the excess to cold (0.02150000 BTC)",
];

/// What the window sends for a click: the words, where they are drawn, and that
/// they are not in the warning colour now.
fn shown_text(at: &str, s: &str) -> Shown {
    Shown {
        at: vec![at.to_owned()],
        text: s.to_owned(),
        amber: Some(false),
    }
}

/// The banner's text element, in the dashboard.
fn banner_text(p: &Project) -> String {
    by_value(p, "dashboard/dashboard.slint", "line.text")
}

#[test]
fn hiding_from_any_text_of_a_repeated_row_raises_the_flag() {
    for (i, clicked) in BANNER.iter().enumerate() {
        let p = project(&format!("repeat-{i}"));
        let p = p.with_override("because".into(), Via::Cli);
        let a = banner_text(&p);
        let others: Vec<String> = (BANNER.iter().filter(|b| *b != clicked))
            .map(|s| (*s).to_owned())
            .collect();
        let o = round(&p, "hide a text of a repeated row", |p| {
            ops::hide_seen(p, &a, &[shown_text(&a, clicked)], &others)
        });
        assert_eq!(o.overrides.len(), 1, "{clicked}: {o:?}");
        assert_eq!(o.overrides[0].kind, "warning-hidden");
    }
}

#[test]
fn hidden_parts_lists_every_text_and_the_flag_names_it_the_same() {
    let p = project("hidden-texts");
    let p = p.with_override("because".into(), Via::Cli);
    let a = banner_text(&p);
    let others = vec![BANNER[0].to_owned(), BANNER[2].to_owned()];
    let o = ops::hide_seen(&p, &a, &[shown_text(&a, BANNER[1])], &others).unwrap();
    let t = Tree::load(&p).unwrap();
    let h = ops::hidden_in(&p, &t);
    assert_eq!(h.len(), 1, "{h:?}");
    for w in BANNER {
        assert!(h[0].texts.iter().any(|x| x == w), "{w}: {h:?}");
    }
    // The edit and Hidden parts name it with the same words.
    assert!(
        o.message.starts_with(&format!("Hid {}", h[0].title)),
        "{} / {}",
        o.message,
        h[0].title
    );
    // Showing it again takes the record away; undo and redo bring it back.
    ops::show(&p, &a).unwrap();
    assert!(ops::hidden_in(&p, &Tree::load(&p).unwrap()).is_empty());
    assert!(ops::hides(&p).is_empty());
    ops::undo(&p).unwrap();
    assert_eq!(ops::hides(&p).len(), 1);
}

#[test]
fn the_part_panel_promise_and_the_hide_come_from_one_function() {
    every_other_part_keeps_the_promise(0, "promise");
    // And the real hide, on the three banner texts, raises what was promised.
    let p = project("promise-hide");
    let p = p.with_override("because".into(), Via::Cli);
    let a = banner_text(&p);
    let t = Tree::load(&p).unwrap();
    let e = t.find(&a).unwrap();
    let rows: Vec<String> = BANNER.iter().map(|s| (*s).to_owned()).collect();
    let others = rows[..2].to_vec();
    let shown = [shown_text(&a, BANNER[2])];
    assert!(ops::hide_flag(&t, e, &shown, &others).is_some());
    let o = round(&p, "hide", |p| ops::hide_seen(p, &a, &shown, &others));
    assert_eq!(o.overrides.len(), 1);
    assert_eq!(o.overrides[0].kind, "warning-hidden");
}

/// The other parts of the row above (together they took over 3 minutes alone).
#[test]
fn the_part_panel_promise_holds_for_the_second_half_of_the_parts_too() {
    every_other_part_keeps_the_promise(1, "promise-2");
}

/// What the panel promises for every second part from `from` (0 or 1: together,
/// all of them) is what the hide would flag.
fn every_other_part_keeps_the_promise(from: usize, name: &str) {
    let p = project(name);
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let screens = screens::list(&p, &t).unwrap();
    assert_eq!(screens.len(), 69, "the number of screens");
    let rows: Vec<String> = BANNER.iter().map(|s| (*s).to_owned()).collect();
    let mut flagged = 0;
    let parts = (0..t.elems.len()).filter(|&e| !t.comps[t.elems[e].comp].is_global);
    for e in parts.skip(from).step_by(2) {
        let a = t.address(e);
        // With nothing known, and with a repeated row's other texts known.
        let banner = a.starts_with("dashboard/dashboard.slint#DashboardScreen/0.0.0.3.0.0");
        let cases = if banner {
            vec![(vec![shown_text(&a, BANNER[2])], rows[..2].to_vec())]
        } else {
            vec![(vec![], vec![])]
        };
        for (shown, others) in cases {
            let i = ops::inspect_with(&p, &t, &ix, &a, &shown, &others).unwrap();
            let h = ops::hide_flag(&t, e, &shown, &others);
            assert_eq!(i.flag_on_hide, h.is_some(), "{a}");
            // What the panel says is what the flag will say.
            if let Some(h) = h {
                flagged += 1;
                let w = i.warning.is_some() || !i.holds_warning.is_empty();
                assert!(w, "{a}: flag {h} but the panel names no warning");
                assert!(
                    !h.contains('{') && !i.holds_warning.iter().any(|w| w.contains('{')),
                    "{a}: {h}"
                );
            }
        }
    }
    assert!(flagged > 0);
}

#[test]
fn a_frame_around_a_warning_is_not_called_one_and_a_placeholder_reads_as_words() {
    let p = project("frame");
    let p = p.with_override("because".into(), Via::Cli);
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    // The amber frame: it holds the warning.
    let text = banner_text(&p);
    let frame = text[..text.len() - ".0.0.1".len()].to_owned();
    assert!(t.find(&frame).is_ok(), "{frame}");
    let rows: Vec<String> = BANNER.iter().map(|s| (*s).to_owned()).collect();
    let i = ops::inspect_with(&p, &t, &ix, &frame, &[], &rows).unwrap();
    assert_eq!(i.warning, None, "the amber frame is no warning");
    assert!(i.flag_on_hide);
    assert!(!i.holds_warning.is_empty(), "{i:?}");
    // The start page holds `{open refusal}` in the source.
    let start = format!("{START}#StartScreen");
    let i = ops::inspect(&p, &t, &ix, &start, &[]).unwrap();
    assert!(
        i.holds_warning.iter().any(|w| w == "open refusal"),
        "{:?}",
        i.holds_warning
    );
    assert!(
        i.holds_warning.iter().all(|w| !w.contains('{')),
        "{:?}",
        i.holds_warning
    );
    let o = round(&p, "hide the start page's group", |p| {
        let t = Tree::load(p).unwrap();
        let e = t.find(&start).unwrap();
        let child = t.address(t.elems[e].children[0]);
        ops::hide(p, &child)
    });
    // Neither the question, the record nor the message shows a name in braces.
    assert_eq!(o.overrides.len(), 2, "{o:?}");
    assert!(!o.message.contains('{'), "{o:?}");
    let t = Tree::load(&p).unwrap();
    let e = t.find(&start).unwrap();
    let says = ops::hide_flag(&t, t.elems[e].children[0], &[], &[]).unwrap();
    assert!(!says.contains('{'), "{says}");
}

#[test]
fn small_print_about_where_a_thing_is_kept_is_no_warning() {
    use studio_engine::flags::warns;
    assert!(!warns(
        "Kept on this computer, for every Refugium you open here. Never on a plate or a backup."
    ));
    // Every other "Never" still warns.
    for w in [
        "Never on a plate or a backup.",
        "Kept safe. Never share this.",
        "Kept on this computer. Never type it into a phone.",
        "Kept on this computer. Never on a plate. Never share it.",
        "Never type the words into this computer.",
        "Do not press it. Kept on this computer. Never on a plate.",
    ] {
        assert!(warns(w), "{w}");
    }
}

/// A stand-in for a built wallet that writes down where it would look.
fn stub_build(name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("studio-build-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("mr-gui");
    std::fs::write(
        &f,
        "#!/usr/bin/env bash\nfor v in HOME XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME; do\n  [ -d \"${!v}\" ] && echo \"$v=${!v}\"\ndone\necho \"XAUTHORITY=${XAUTHORITY:-}\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// The holder's home as a started build would find it, with a node and a
/// display key in it.
fn holder_home(dir: &Path) -> PathBuf {
    let home = dir.join("holder");
    std::fs::create_dir_all(home.join(".bitcoin/signet")).unwrap();
    std::fs::write(home.join(".bitcoin/signet/.cookie"), "made up").unwrap();
    std::fs::write(home.join(".Xauthority"), "made up").unwrap();
    home
}

/// Where the stub says it would look; every folder is the build's own.
fn looks_only_in_its_own(dir: &Path, home: &Path, mut c: std::process::Command) {
    let o = c
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env_remove("XAUTHORITY")
        .output()
        .unwrap();
    let said = String::from_utf8(o.stdout).unwrap();
    let folders: Vec<(&str, &str)> = said.lines().filter_map(|l| l.split_once('=')).collect();
    assert_eq!(folders.len(), 6, "{said}");
    for (k, v) in &folders[..5] {
        assert!(
            v.starts_with(&*dir.join("data").to_string_lossy()),
            "{k}={v}"
        );
    }
    // Only the key to the display is the holder's.
    assert_eq!(folders[5].1, home.join(".Xauthority").to_string_lossy());
}

#[test]
fn a_started_build_has_a_home_of_its_own() {
    let dir = stub_build("home");
    let home = holder_home(&dir);
    studio_engine::build::write_start(&dir, "mr-gui").unwrap();
    // By hand.
    looks_only_in_its_own(&dir, &home, std::process::Command::new(dir.join("run.sh")));
}

#[test]
fn start_the_build_gives_a_home_to_a_build_made_before() {
    use std::os::unix::fs::PermissionsExt;
    let dir = stub_build("old-home");
    let home = holder_home(&dir);
    let run = dir.join("run.sh");
    // The script of earlier builds: it names no home.
    std::fs::write(&run, "#!/usr/bin/env bash\nhere=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\nmkdir -p \"$here/data/\"{config,share,state,cache}\nexport XDG_CONFIG_HOME=\"$here/data/config\" XDG_DATA_HOME=\"$here/data/share\"\nexport XDG_STATE_HOME=\"$here/data/state\" XDG_CACHE_HOME=\"$here/data/cache\"\nexec \"$here/mr-gui\" \"$@\"\n").unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let c = studio_engine::build::start_from(&dir, Some(&home), None).unwrap();
    let envs: BTreeMap<_, _> = c.get_envs().collect();
    let own = envs[std::ffi::OsStr::new("HOME")].unwrap();
    assert!(Path::new(own).starts_with(dir.join("data")) && Path::new(own).is_dir());
    let mut c = c;
    let o = c
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .output()
        .unwrap();
    let said = String::from_utf8(o.stdout).unwrap();
    assert!(
        !said.lines().take(5).any(|l| l.contains("/holder")),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "XAUTHORITY={}",
            home.join(".Xauthority").display()
        )),
        "{said}"
    );
}

/// Put three fields into Start: a std field with a placeholder, one without,
/// and two uses of a field of the app's own kind that hands its placeholder on.
fn with_fields(p: &Project) {
    let f = p.ui(START);
    let s = std::fs::read_to_string(&f).unwrap();
    let t = Tree::load(p).unwrap();
    let e = t.find(&format!("{START}#StartScreen")).unwrap();
    let at = t.elems[e].body.end;
    let (a, b) = s.split_at(at);
    let fields = "
    given := LineEdit { placeholder-text: \"Type a made-up name\"; }
    twin := LineEdit { placeholder-text: \"Type a made-up name\"; }
    bare := LineEdit { }
    set := OwnField { hint: \"A made-up hint\"; }
    unset := OwnField { }
    usual := UsualField { }
    fixed-one := FixedField { }
    fixed-two := FixedField { }
    none-one := NoneField { }
    none-two := NoneField { }
";
    let comps = "
component OwnField {
    in property <string> hint;
    in-out property <string> text;
    in-own := LineEdit { text <=> root.text; placeholder-text: root.hint; }
}
component UsualField {
    in property <string> hint: \"As ever\";
    in-out property <string> text;
    in-usual := LineEdit { text <=> root.text; placeholder-text: root.hint; }
}
component FixedField {
    in-out property <string> text;
    in-fixed := LineEdit { text <=> root.text; placeholder-text: \"One for all\"; }
}
component NoneField {
    in-out property <string> text;
    in-none := LineEdit { text <=> root.text; }
}
";
    let s = format!("import {{ LineEdit }} from \"std-widgets.slint\";\n{comps}{a}{fields}{b}");
    std::fs::write(&f, s).unwrap();
    check::check_ui(p, &BTreeMap::new()).unwrap();
}

fn placeholder(p: &Project, name: &str) -> Option<ops::Placeholder> {
    look(p, &format!("{START}#{name}")).placeholder
}

fn look(p: &Project, a: &str) -> ops::Info {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::inspect(p, &t, &ix, a, &[]).unwrap()
}

#[test]
fn a_placeholder_is_changed_here_or_everywhere() {
    let p = project("placeholder");
    with_fields(&p);
    let i = look(&p, &format!("{START}#StartScreen/given"));
    let h = i.placeholder.unwrap();
    assert_eq!(h.texts.len(), 1);
    assert_eq!(h.texts[0].words, "Type a made-up name");
    assert_eq!(h.texts[0].same.len(), 1, "the twin has the same words");
    assert!(!h.can_add && h.says.is_empty(), "{h:?}");
    assert!(
        i.texts.is_empty(),
        "it is not under Words as well: {:?}",
        i.texts
    );
    let id = h.texts[0].id.clone();
    round(&p, "here", |p| ops::set_text(p, &id, "Another name", false));
    ops::set_text(&p, &id, "Another name", false).unwrap();
    let words = |n: &str| placeholder(&p, n).unwrap().texts[0].words.clone();
    assert_eq!(words("StartScreen/given"), "Another name");
    assert_eq!(words("StartScreen/twin"), "Type a made-up name");
    ops::undo(&p).unwrap();
    ops::set_text(&p, &id, "Both", true).unwrap();
    assert_eq!(words("StartScreen/given"), "Both");
    assert_eq!(words("StartScreen/twin"), "Both");
}

#[test]
fn a_field_without_a_placeholder_says_so_and_gets_one() {
    let p = project("placeholder-add");
    with_fields(&p);
    for n in ["StartScreen/bare", "StartScreen/unset"] {
        let a = format!("{START}#{n}");
        let h = placeholder(&p, n).unwrap();
        assert!(
            h.texts.is_empty() && h.can_add && h.shared.is_none(),
            "{n}: {h:?}"
        );
        assert_eq!(h.says, "This field has no placeholder.");
        let before = bytes(&p);
        assert!(ops::add_placeholder(&p, &a, "  ", false).is_err());
        assert!(before == bytes(&p));
        round(&p, n, |p| {
            ops::add_placeholder(p, &a, "Say \"hello\"", false)
        });
        ops::add_placeholder(&p, &a, "Say \"hello\"", false).unwrap();
        let h = placeholder(&p, n).unwrap();
        assert_eq!(h.texts[0].words, "Say \"hello\"");
        assert!(!h.can_add);
        assert!(
            ops::add_placeholder(&p, &a, "Again", false).is_err(),
            "it has one"
        );
    }
    let h = placeholder(&p, "StartScreen/usual").unwrap();
    assert!(h.can_add && h.texts.is_empty());
    assert_eq!(
        h.says,
        "This field shows the placeholder every UsualField has, \"As ever\". It has none of its own."
    );
    // The neighbour that gives its own keeps it.
    assert_eq!(
        placeholder(&p, "StartScreen/set").unwrap().texts[0].words,
        "A made-up hint"
    );
}

#[test]
fn a_placeholder_kept_in_a_shared_part_asks_before_it_changes_them_all() {
    let p = project("placeholder-shared");
    with_fields(&p);
    let h = placeholder(&p, "StartScreen/fixed-one").unwrap();
    assert_eq!(h.texts[0].words, "One for all");
    assert!(
        h.shared
            .as_ref()
            .unwrap()
            .starts_with("FixedField is used in 2 places"),
        "{h:?}"
    );
    let h = placeholder(&p, "StartScreen/none-one").unwrap();
    assert!(h.can_add && h.texts.is_empty());
    assert!(
        h.shared
            .as_ref()
            .unwrap()
            .starts_with("NoneField is used in 2 places"),
        "{h:?}"
    );
    let a = format!("{START}#StartScreen/none-one");
    let e = ops::add_placeholder(&p, &a, "For both", false).unwrap_err();
    assert!(e.0.contains("2 places"), "{e}");
    ops::add_placeholder(&p, &a, "For both", true).unwrap();
    assert_eq!(
        placeholder(&p, "StartScreen/none-two").unwrap().texts[0].words,
        "For both"
    );
    // Inside a part that hands the words on, they are given where it is used.
    let h = placeholder(&p, "OwnField/in-own").unwrap();
    assert!(h.texts.is_empty() && !h.can_add, "{h:?}");
    assert_eq!(
        h.says,
        "This field’s placeholder is set where OwnField is used. Select the part around it."
    );
}

#[test]
fn the_apps_own_fields_cannot_show_a_placeholder_and_say_so() {
    let p = project("placeholder-real");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let mut fields = 0;
    for e in 0..t.elems.len() {
        let a = t.address(e);
        let ty = &t.elems[e].type_name;
        let used = ["GuardedField", "SecretField"].contains(&ty.as_str());
        let input = ty == "TextInput";
        if !used && !input {
            continue;
        }
        let h = ops::inspect(&p, &t, &ix, &a, &[]).unwrap().placeholder;
        let read_only = t.elems[e]
            .binds
            .iter()
            .any(|b| b.name == "read-only" && t.text(&t.elems[e].file, &b.value) == "true");
        if read_only {
            assert!(h.is_none(), "{a} is a text, not a field");
            continue;
        }
        fields += 1;
        let h = h.unwrap_or_else(|| panic!("{a} ({ty}) is a field"));
        assert!(!h.can_add && h.texts.is_empty(), "{a}: {h:?}");
        assert_eq!(
            h.says,
            "This field has no placeholder, and this kind of field cannot show one."
        );
        let before = bytes(&p);
        assert!(ops::add_placeholder(&p, &a, "Words", true).is_err());
        assert!(before == bytes(&p));
    }
    assert!(fields >= 5, "{fields}");
    // A label is no field.
    let label = by_words(&p, START, "Where are you starting?");
    assert!(look(&p, &label).placeholder.is_none());
    assert!(ops::add_placeholder(&p, &label, "Words", true).is_err());
}

// ------------------------------------------------------------- Your screens

use studio_engine::yours::{self, Place};

/// Every file under `crates`, as the source is.
fn source(p: &Project) -> BTreeMap<PathBuf, Vec<u8>> {
    bytes(p)
        .into_iter()
        .filter(|(f, _)| !f.starts_with(p.root().join(".studio")))
        .collect()
}

const MINE: &str = "yours/backup-check.slint#YourBackupCheckScreen";
const HOST: &str = "yours/host.slint";

/// The files a default screen of yours never touches (SP-6).
fn program_text(p: &Project) -> Vec<String> {
    [
        p.path("crates/refugium-bridge/src/route.rs"),
        p.path("crates/mr-gui/src/shell.rs"),
        p.ui("bridge.slint"),
    ]
    .iter()
    .map(|f| std::fs::read_to_string(f).unwrap())
    .collect()
}

/// Every diagnostic, warnings too, of the project's app.slint compiled as the
/// interpreter compiles it.
fn diagnostics(p: &Project) -> Vec<String> {
    use i_slint_compiler::diagnostics::BuildDiagnostics;
    use i_slint_compiler::generator::OutputFormat;
    use i_slint_compiler::{CompilerConfiguration, EmbedResourcesKind};
    let entry = p.ui("app.slint");
    let src = std::fs::read_to_string(&entry).unwrap();
    let mut cfg = CompilerConfiguration::new(OutputFormat::Interpreter);
    cfg.embed_resources = EmbedResourcesKind::ListAllResources;
    let fut =
        i_slint_compiler::load_root_file(&entry, &entry, src, BuildDiagnostics::default(), cfg);
    let mut fut = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let std::task::Poll::Ready((_, diag, _)) = std::future::Future::poll(fut.as_mut(), &mut cx)
    else {
        panic!("the compiler stopped");
    };
    diag.iter().map(|d| d.to_string()).collect()
}

#[test]
fn your_screen_registers_skin_side() {
    let p = project("yours-skin");
    let kept = program_text(&p);
    // The wallet's own warnings: an edit adds none, and no error.
    let unedited = diagnostics(&p);
    let before = source(&p);
    yours::new_screen(&p, "Backup check").unwrap();
    let after = source(&p);
    let changed: Vec<&PathBuf> = after
        .keys()
        .chain(before.keys().filter(|f| !after.contains_key(*f)))
        .filter(|f| before.get(*f) != after.get(*f))
        .collect();
    assert_eq!(changed, [&p.ui("yours/backup-check.slint"), &p.ui(HOST)]);
    assert!(program_text(&p) == kept);
    let host = std::fs::read_to_string(p.ui(HOST)).unwrap();
    assert!(host.contains(
        "    // studio-registry-begin\n    if YourScreens.current == \"your-backup-check\": YourBackupCheckScreen { }\n    // studio-registry-end\n"
    ), "{host}");
    let file = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(
        file.contains("import { YourScreens } from \"nav.slint\";"),
        "{file}"
    );
    assert!(!file.contains("host.slint"), "{file}");
    assert_eq!(diagnostics(&p), unedited);
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-backup-check").unwrap();
    assert_eq!(diagnostics(&p), unedited);
    // A button of a screen of yours wired to an original screen leaves them.
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let button = o.address.unwrap();
    ops::wire(&p, &button, "rail-settings").unwrap();
    let file = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(
        file.contains("{ YourScreens.leave(Route.rail-settings); }"),
        "{file}"
    );
    assert_eq!(diagnostics(&p), unedited);
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    let settings = r.iter().find(|r| r.id == "rail-settings").unwrap();
    assert!(
        settings.ways.iter().any(|w| w.on == "Backup check"),
        "{:?}",
        settings.ways
    );
    assert!(program_text(&p) == kept);
    // `back.slint` is the way back of promoted screens: no screen takes it.
    let q = project("yours-named-back");
    let e = yours::new_screen(&q, "Back").unwrap_err();
    assert_eq!(
        e.0,
        "A screen with nearly that name is there already. Choose another name than “Back”."
    );
}

#[test]
fn registry_screens_are_listed_shown_and_reached() {
    let p = project("yours-registry");
    yours::new_screen(&p, "Backup check").unwrap();
    yours::new_screen(&p, "What's next?").unwrap();
    let listed = |p: &Project| {
        let t = Tree::load(p).unwrap();
        screens::list(p, &t)
            .unwrap()
            .into_iter()
            .filter(|s| s.yours)
            .map(|s| {
                assert_eq!((s.route.as_str(), s.kind.as_str()), (s.id.as_str(), "main"));
                assert!(
                    s.address.starts_with("yours/host.slint#YourScreensHost/"),
                    "{}",
                    s.address
                );
                let c = t.comp_of(t.find(&s.address).unwrap()).unwrap();
                (s.id, s.title, t.comps[c].name.clone())
            })
            .collect::<Vec<_>>()
    };
    let row = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
    assert_eq!(
        listed(&p),
        [
            row("your-backup-check", "Backup check", "YourBackupCheckScreen"),
            row("your-what-s-next", "What's next?", "YourWhatSNextScreen"),
        ]
    );
    yours::rename_screen(&p, "your-what-s-next", "Done, what now?").unwrap();
    assert_eq!(
        listed(&p)[1],
        row(
            "your-done-what-now",
            "Done, what now?",
            "YourDoneWhatNowScreen"
        )
    );
    // Each button that opens one is a way in.
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-backup-check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    ops::wire(&p, &o.address.unwrap(), "your-done-what-now").unwrap();
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    for (id, on) in [
        ("your-backup-check", "Start"),
        ("your-done-what-now", "Backup check"),
    ] {
        let x = r.iter().find(|r| r.id == id).unwrap();
        assert!(
            x.ways.iter().any(|w| w.on == on && w.how == "direct"),
            "{id}: {:?}",
            x.ways
        );
    }
    // What the app is asked to show.
    assert_eq!(
        yours::shown_route(&p, "your-backup-check").unwrap(),
        "your-backup-check"
    );
    let e = yours::shown_route(&p, "your-gone").unwrap_err();
    assert_eq!(e.0, "There is no screen “your-gone”.");
    // With no first line, the title is the id's words without `your-`.
    let f = p.ui("yours/backup-check.slint");
    let text = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, text.split_once('\n').unwrap().1).unwrap();
    assert_eq!(listed(&p)[0].1, "backup check");
}

#[test]
fn a_screens_names_follow_what_the_holder_typed() {
    let n = yours::names("  Backup   check ").unwrap();
    assert_eq!(n.label, "Backup check");
    assert_eq!(n.route, "your-backup-check");
    assert_eq!(n.variant, "YourBackupCheck");
    assert_eq!(n.comp, "YourBackupCheckScreen");
    assert_eq!(n.file, "yours/backup-check.slint");
    // A number joins the word before it: Slint reads `step-2` as a sum.
    assert_eq!(yours::names("Step 2").unwrap().route, "your-step2");
    assert_eq!(
        yours::names("What's next?").unwrap().route,
        "your-what-s-next"
    );
    for bad in ["", "   ", "2 go", "Say \"hi\"", "back\\slash", "日本"] {
        assert!(yours::names(bad).is_err(), "{bad}");
    }
    assert!(yours::names(&"a".repeat(41)).is_err());
}

#[test]
fn a_new_screen_is_one_of_your_screens_and_undo_gives_back_every_byte() {
    let p = project("yours-new");
    let kept = program_text(&p);
    let o = round(&p, "make a screen", |p| {
        yours::new_screen(p, "Backup check")
    });
    assert!(!o.rebuild, "a screen of yours is skin only");
    assert_eq!(o.address.as_deref(), Some(MINE));
    yours::new_screen(&p, "Backup check").unwrap();
    let t = Tree::load(&p).unwrap();
    let s = screens::list(&p, &t).unwrap();
    let mine = s.iter().find(|s| s.id == "your-backup-check").unwrap();
    assert!(mine.yours && mine.kind == "main", "{mine:?}");
    assert_eq!(mine.title, "Backup check");
    assert!(t.find(&mine.address).is_ok_and(|e| {
        t.comp_of(e)
            .is_some_and(|c| t.comps[c].name == "YourBackupCheckScreen")
    }));
    assert!(s.iter().filter(|s| s.yours).count() == 1);
    // It holds a title, an intro and a Back button that goes back.
    let file = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    for w in [
        "PageTitle { text: \"Backup check\"; }",
        "PageIntro {",
        "label: \"Back\";",
    ] {
        assert!(file.contains(w), "{w}");
    }
    let back = by_words(&p, "yours/backup-check.slint", "Back");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let i = ops::inspect(&p, &t, &ix, &back, &[]).unwrap();
    assert!(
        i.press
            .as_ref()
            .is_some_and(|x| x.back && x.work.is_empty()),
        "{:?}",
        i.press
    );
    // The same name twice, or nearly, is refused.
    assert!(yours::new_screen(&p, "backup check").is_err());
    assert!(yours::new_screen(&p, "Backup-check").is_err());
    assert!(yours::new_screen(&p, "Start").is_err());
    // It is one line and one import in the registry, and no program text.
    let host = std::fs::read_to_string(p.ui(HOST)).unwrap();
    assert!(host.contains("import { YourBackupCheckScreen } from \"backup-check.slint\";\n"));
    assert!(host.contains(
        "    if YourScreens.current == \"your-backup-check\": YourBackupCheckScreen { }\n"
    ));
    assert!(
        program_text(&p) == kept,
        "route.rs, shell.rs or bridge.slint changed"
    );
    // It opens with no Refugium open, so from Start too.
    assert!(!ops::needs_profile(&p, "your-backup-check"));
}

#[test]
fn deleting_a_new_screen_gives_back_the_source() {
    let p = project("yours-delete");
    let before = source(&p);
    yours::new_screen(&p, "Backup check").unwrap();
    yours::new_screen(&p, "Step 2").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    ops::wire(&p, &o.address.unwrap(), "your-step2").unwrap();
    let file = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(
        file.contains("{ YourScreens.open(\"your-step2\"); }"),
        "{file}"
    );
    round(&p, "delete a screen", |p| {
        yours::delete_screen(p, "your-step2")
    });
    yours::delete_screen(&p, "your-step2").unwrap();
    yours::delete_screen(&p, "your-backup-check").unwrap();
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    assert!(before == source(&p), "the source is not as it was");
    // An original screen is not deleted.
    let e = yours::delete_screen(&p, "start").unwrap_err();
    assert_eq!(e.0, yours::ORIGINAL);
}

#[test]
fn a_button_wired_to_a_screen_of_yours_opens_it_and_deleting_it_unwires_and_flags() {
    let p = project("yours-wire");
    yours::new_screen(&p, "Backup check").unwrap();
    let node = format!("{START}#StartScreen/node-button");
    let o = round(&p, "wire to a screen of yours", |p| {
        ops::wire(p, &node, "your-backup-check")
    });
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    assert!(o.warning.is_none(), "it opens from Start: {:?}", o.warning);
    ops::wire(&p, &node, "your-backup-check").unwrap();
    let start = std::fs::read_to_string(p.ui(START)).unwrap();
    assert!(start.contains("{ YourScreens.open(\"your-backup-check\"); }"));
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    let mine = r.iter().find(|r| r.id == "your-backup-check").unwrap();
    assert!(
        mine.ways
            .iter()
            .any(|w| w.on == "Start" && w.how == "direct"),
        "{:?}",
        mine.ways
    );
    // Wired again elsewhere: what it did is no work.
    let o = ops::wire(&p, &node, "rail-settings").unwrap();
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    ops::undo(&p).unwrap();
    let o = round(&p, "delete a wired screen", |p| {
        yours::delete_screen(p, "your-backup-check")
    });
    let w = o.warning.unwrap_or_default();
    assert!(w.contains("on Start"), "{w}");
    yours::delete_screen(&p, "your-backup-check").unwrap();
    let start = std::fs::read_to_string(p.ui(START)).unwrap();
    assert!(
        !start.contains("YourScreens"),
        "the import of the way back stays"
    );
    assert!(!p.ui(yours::BACK_FILE).exists());
    let f = ops::flags(&p);
    assert!(
        f.iter()
            .any(|f| f.kind == yours::UNWIRED && f.text.contains("Connect to your node")),
        "{f:?}"
    );
}

#[test]
fn renaming_a_screen_changes_every_name_and_keeps_its_wiring_and_notes() {
    let p = project("yours-rename");
    yours::new_screen(&p, "Backup check").unwrap();
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-backup-check").unwrap();
    let back = by_words(&p, "yours/backup-check.slint", "Back");
    ops::note(&p, &back, "Make this go to Start").unwrap();
    let o = round(&p, "rename a screen", |p| {
        yours::rename_screen(p, "your-backup-check", "Check the plates")
    });
    assert_eq!(
        o.address.as_deref(),
        Some("yours/check-the-plates.slint#YourCheckThePlatesScreen")
    );
    yours::rename_screen(&p, "your-backup-check", "Check the plates").unwrap();
    assert!(!p.ui("yours/backup-check.slint").exists());
    let t = Tree::load(&p).unwrap();
    let s = screens::list(&p, &t).unwrap();
    assert!(
        s.iter()
            .any(|s| s.id == "your-check-the-plates" && s.title == "Check the plates" && s.yours)
    );
    assert!(!s.iter().any(|s| s.id == "your-backup-check"));
    let start = std::fs::read_to_string(p.ui(START)).unwrap();
    assert!(start.contains("YourScreens.open(\"your-check-the-plates\")"));
    let file = std::fs::read_to_string(p.ui("yours/check-the-plates.slint")).unwrap();
    assert!(file.contains("PageTitle { text: \"Check the plates\"; }"));
    let n = ops::notes(&p);
    assert!(
        n.iter().any(|n| n
            .address
            .starts_with("yours/check-the-plates.slint#YourCheckThePlatesScreen/")),
        "{n:?}"
    );
    // Only the name's look: the same file.
    round(&p, "rename by case", |p| {
        yours::rename_screen(p, "your-check-the-plates", "Check the Plates")
    });
    assert!(yours::rename_screen(&p, "start", "Begin").is_err());
}

#[test]
fn every_piece_goes_on_a_screen_of_yours_and_what_looks_like_it_works_is_flagged() {
    let p = project("yours-pieces");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    for pc in &yours::PIECES {
        let o = round(&p, pc.id, |p| {
            yours::add_piece(p, &title, pc.id, Place::After)
        });
        let flagged = ["button", "main-button", "pill-row", "pill", "field"].contains(&pc.id);
        assert_eq!(
            o.flags.len(),
            usize::from(flagged),
            "{}: {:?}",
            pc.id,
            o.flags
        );
        if flagged {
            assert!(
                o.flags[0].ends_with("added in Studio, no code behind it."),
                "{:?}",
                o.flags
            );
            assert!(o.flags[0].contains("on “Backup check”"), "{:?}", o.flags);
        }
        // The new piece is the part selected next.
        let t = Tree::load(&p).unwrap();
        let _ = t;
    }
    // Before, after and inside, and the flag stays on its part.
    let o = yours::add_piece(&p, &title, "button", Place::Before).unwrap();
    let button = o.address.clone().unwrap();
    // In a column a button sits in a row of its own, so it keeps its width.
    assert_eq!(button, format!("{MINE}/0.0.0"));
    let title = format!("{MINE}/0.1");
    let o = yours::add_piece(&p, &title, "panel", Place::After).unwrap();
    let panel = o.address.unwrap();
    let o = yours::add_piece(&p, &panel, "field", Place::Inside).unwrap();
    assert_eq!(o.address.as_deref(), Some(format!("{panel}.0.2").as_str()));
    let f = ops::flags(&p);
    assert!(
        f.iter()
            .any(|f| f.address == button && f.kind == yours::NO_CODE),
        "{f:?}"
    );
    // Moving the title before the button moves the button's flag with it.
    ops::reorder(&p, &title, false, &[]).unwrap();
    let f = ops::flags(&p);
    assert!(
        f.iter()
            .any(|f| f.address == format!("{MINE}/0.1.0") && f.kind == yours::NO_CODE),
        "{f:?}"
    );
    // Wired to a screen, a button has code behind it.
    let o = ops::wire(&p, &format!("{MINE}/0.1.0"), "start").unwrap();
    assert!(o.flags.is_empty());
    assert!(
        !ops::flags(&p)
            .iter()
            .any(|f| f.address == format!("{MINE}/0.1.0"))
    );
    // A part that holds nothing cannot take a piece inside.
    assert!(yours::add_piece(&p, &format!("{MINE}/0.0.0"), "button", Place::Inside).is_err());
    // The whole screen takes one inside, last.
    let o = round(&p, "inside the screen", |p| {
        yours::add_piece(p, MINE, "notice", Place::Inside)
    });
    assert!(o.address.unwrap().starts_with(&format!("{MINE}/0.")));
}

#[test]
fn parts_of_your_screens_are_deleted_and_moved_and_originals_say_why_not() {
    let p = project("yours-parts");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let fresh = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let button = o.address.unwrap();
    round(&p, "delete a part", |p| yours::delete_part(p, &button));
    yours::delete_part(&p, &button).unwrap();
    // The row the button sat in goes with it.
    assert_eq!(
        std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap(),
        fresh
    );
    assert!(
        !ops::flags(&p).iter().any(|f| f.kind == yours::NO_CODE),
        "the flag goes with its part"
    );
    round(&p, "move a part", |p| ops::reorder(p, &title, true, &[]));
    assert!(
        yours::delete_part(&p, MINE).is_err(),
        "the whole screen is deleted under This screen"
    );
    // Original screens: no piece goes in and nothing is deleted.
    let create = format!("{START}#StartScreen/create-button");
    for place in [Place::Before, Place::After, Place::Inside] {
        let e = yours::add_piece(&p, &create, "button", place).unwrap_err();
        assert_eq!(e.0, yours::ORIGINAL);
    }
    assert!(
        yours::delete_part(&p, &create)
            .unwrap_err()
            .0
            .contains("hide")
    );
}

#[test]
fn nothing_put_in_by_studio_calls_wallet_code() {
    let p = project("yours-nocode");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    for pc in &yours::PIECES {
        yours::add_piece(&p, &title, pc.id, Place::After).unwrap();
    }
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-backup-check").unwrap();
    for f in ["yours/backup-check.slint", "yours/nav.slint"] {
        let text = std::fs::read_to_string(p.ui(f)).unwrap();
        for (i, _) in text.match_indices("Bridge") {
            assert!(
                text[i..].starts_with("Bridge.navigate(")
                    || text[i..].starts_with("Bridge } from")
                    || text[i..].starts_with("Bridge.route"),
                "{f}: {}",
                &text[i.saturating_sub(20)..(i + 30).min(text.len())]
            );
        }
        for w in ["callback", "Rust"] {
            assert!(!text.contains(w), "{f}: {w}");
        }
        // The only functions are the way back's own: open a screen, go back.
        let fns = text.matches("function ").count();
        let ours = text.matches("public function open(id: string)").count()
            + text.matches("public function leave(to: Route)").count()
            + text.matches("public function back()").count();
        assert_eq!(fns, ours, "{f}");
    }
}

// ------------------------------------------------- phase 2: templates, copies

use studio_engine::copy::{self, Seen};

/// The seed guards a field of the app runs on what is typed in it: kept on
/// purpose, they refuse seed words and touch no wallet.
const GUARDS: [&str; 3] = [
    "RoundBridge.guard(",
    "RoundBridge.guard-public(",
    "RoundBridge.guard-secret(",
];

/// Every `SomethingBridge.member` in a text, comments left out.
fn bridge_refs(text: &str) -> Vec<String> {
    let mut out = vec![];
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or("");
        let b = code.as_bytes();
        for (i, _) in code.match_indices("Bridge.") {
            let mut s = i;
            while s > 0 && (b[s - 1].is_ascii_alphanumeric() || b[s - 1] == b'_') {
                s -= 1;
            }
            let mut e = i + "Bridge.".len();
            while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'-' || b[e] == b'_') {
                e += 1;
            }
            let call = code[e..].starts_with('(');
            out.push(format!("{}{}", &code[s..e], if call { "(" } else { "" }));
        }
    }
    out
}

/// What in a screen of yours still reaches the wallet's code: a callback, a
/// binding to wallet state, or a piece whose own source does. Written apart
/// from the copier, so that it checks it.
fn leaks(p: &Project, file: &str) -> Vec<String> {
    let t = Tree::load(p).unwrap();
    let mut out = vec![];
    let text = std::fs::read_to_string(p.ui(file)).unwrap();
    let nav = |body: &str| {
        let b: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
        b == "{ YourScreens.back(); }"
            || b == "{ YourRoutes.back(); }"
            || (b.starts_with("{ YourScreens.open(\"") && b.ends_with("\"); }"))
            || [
                "{ YourScreens.leave(Route.",
                "{ YourRoutes.open(Route.",
                "{ ShellBridge.navigate(Route.",
            ]
            .iter()
            .any(|a| b.starts_with(a) && b.ends_with("); }"))
    };
    for r in bridge_refs(&text) {
        if r != "ShellBridge.navigate(" {
            out.push(format!("{file} names {r}"));
        }
    }
    // A private property worked out from the copy's own parts may stay; one
    // the program could set (in, out, in-out) may not.
    for w in [
        "<=>",
        "callback ",
        "function ",
        "in property",
        "out property",
    ] {
        if text.contains(w) {
            out.push(format!("{file} has “{w}”"));
        }
    }
    let mut todo = vec![];
    for e in (0..t.elems.len()).filter(|&e| t.elems[e].file == file) {
        for h in &t.elems[e].handlers {
            let body = t.text(file, &h.body);
            if !nav(body) {
                out.push(format!("{file}: {} => {body}", h.name));
            }
        }
        if let Some(c) = t.comp_of(e) {
            todo.push(c);
        }
    }
    let mut seen = std::collections::HashSet::new();
    while let Some(c) = todo.pop() {
        if !seen.insert(c) {
            continue;
        }
        let root = t.comps[c].root;
        let f = &t.comps[c].file;
        let r = t.elems[root].node.text_range();
        let own = &t.files[f].text[usize::from(r.start())..usize::from(r.end())];
        for b in bridge_refs(own) {
            if !GUARDS.contains(&b.as_str()) {
                out.push(format!("{} (used on {file}) reaches {b}", t.comps[c].name));
            }
        }
        for e in (0..t.elems.len()).filter(|&e| t.elems[e].comp == c) {
            if let Some(k) = t.comp_of(e) {
                todo.push(k);
            }
        }
    }
    out
}

#[test]
fn every_template_is_built_from_the_palettes_pieces_and_its_parts_are_yours() {
    let p = project("yours-templates");
    for (start, name) in yours::STARTS {
        let n = yours::names(&format!("{name} one")).unwrap();
        let o = round(&p, name, |p| {
            yours::new_screen_from(p, &format!("{name} one"), start)
        });
        yours::new_screen_from(&p, &format!("{name} one"), start).unwrap();
        let text = std::fs::read_to_string(p.ui(&n.file)).unwrap();
        assert!(
            text.contains(&format!("PageTitle {{ text: \"{name} one\"; }}")),
            "{name}: {text}"
        );
        assert!(
            leaks(&p, &n.file).is_empty(),
            "{name}: {:?}",
            leaks(&p, &n.file)
        );
        // Its Back button goes back; anything else that looks as if it works is flagged.
        let back = by_words(&p, &n.file, "Back");
        let t = Tree::load(&p).unwrap();
        let ix = RustIndex::load(&p).unwrap();
        let i = ops::inspect(&p, &t, &ix, &back, &[]).unwrap();
        assert!(
            i.press.as_ref().is_some_and(|x| x.back),
            "{name}: {:?}",
            i.press
        );
        if start == yours::Start::Blank {
            assert!(o.flags.is_empty(), "{:?}", o.flags);
            continue;
        }
        assert!(!o.flags.is_empty(), "{name}: nothing flagged");
        for f in &o.flags {
            assert!(f.ends_with("added in Studio, no code behind it."), "{f}");
            assert!(f.contains(&format!("on “{name} one”")), "{f}");
        }
        // Every flagged part is there, and every part can be deleted.
        let flags = ops::flags(&p);
        for f in flags.iter().filter(|f| f.address.starts_with(&n.file)) {
            assert!(t.find(&f.address).is_ok(), "{name}: {}", f.address);
            assert_eq!(f.kind, yours::NO_CODE);
        }
        let comp = format!("{}#{}", n.file, n.comp);
        let root = t.find(&comp).unwrap();
        let col = t.elems[root].children[0];
        for &k in &t.elems[col].children {
            let a = t.address(k);
            round(&p, &format!("{name}: delete {a}"), |p| {
                yours::delete_part(p, &a)
            });
        }
        let last = t.address(*t.elems[col].children.last().unwrap());
        round(&p, &format!("{name}: move"), |p| {
            ops::reorder(p, &last, false, &[])
        });
        // The kinds of pieces it is made of are the palette's.
        for ty in t
            .subtree(col)
            .into_iter()
            .skip(1)
            .map(|e| t.elems[e].type_name.clone())
        {
            assert!(
                yours::PIECES
                    .iter()
                    .any(|pc| pc.code.contains(&format!("{ty} ")))
                    || ["HorizontalLayout", "VerticalLayout"].contains(&ty.as_str()),
                "{name}: {ty} is not one of the palette's pieces"
            );
        }
    }
}

#[test]
fn a_copy_of_every_original_screen_builds_and_nothing_in_it_reaches_wallet_code() {
    every_other_original_screen_copies(0, "yours-copy-all");
}

/// The other screens of the row above (together they took over 3 minutes alone).
#[test]
fn a_copy_of_every_original_screen_of_the_second_half_reaches_no_wallet_code_either() {
    every_other_original_screen_copies(1, "yours-copy-all-2");
}

/// Every second original screen from `from` (0 or 1: together, all of them).
fn every_other_original_screen_copies(from: usize, name: &str) {
    let p = project(name);
    let t = Tree::load(&p).unwrap();
    let all: Vec<_> = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .filter(|s| !s.yours && s.kind != "old" && !s.empty)
        .collect();
    assert!(all.len() > 20, "{}", all.len());
    for s in all.iter().skip(from).step_by(2) {
        let o = copy::copy_screen(&p, &s.id, "The copy", None)
            .unwrap_or_else(|e| panic!("{}: {e}", s.id));
        let file = "yours/the-copy.slint";
        let l = leaks(&p, file);
        assert!(l.is_empty(), "{}: {l:?}", s.id);
        // A copied step also gets a Continue button of Studio's own.
        for f in &o.flags {
            assert!(
                f.ends_with("copied, no code behind it.")
                    || f == "Button “Continue” on “The copy”: added in Studio, no code behind it.",
                "{}: {f}",
                s.id
            );
        }
        let c = yours::copy_of(&p, "your-the-copy").unwrap();
        assert_eq!(c.from, s.id);
        // What the copying itself altered is no change of the holder's.
        let d = studio_engine::export::differences(&p, "your-the-copy").unwrap();
        let d: Vec<String> = d.changes.into_iter().map(|c| c.text).collect();
        assert!(d.is_empty(), "{}: {d:#?}", s.id);
        ops::undo(&p).unwrap();
    }
}

/// What a screen reader says of a part needs the part's role, whatever the part
/// is made of: the copy has both or neither. A role is kept also where another
/// part's own property has its name.
#[test]
fn a_copy_has_what_a_screen_reader_says_only_with_its_role() {
    let p = project("yours-copy-said");
    let file = p.ui("start.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let mark = "    callback arrived();\n";
    assert_eq!(was.matches(mark).count(), 1);
    // A piece the copy uses as it is, a part made of it that the copy takes
    // apart, and a part whose own property is called as a role is.
    let parts = "export component ZzPlain inherits Rectangle { in property <bool> on; }
component ZzTip inherits ZzPlain {
    in property <string> spoken;
    background: NodeBridge.synced ? red : blue;
    accessible-role: text;
    accessible-label: root.spoken;
}
component ZzHas inherits Rectangle {
    in property <string> text: NodeBridge.synced ? \"a\" : \"b\";
}
export component StartScreen ";
    let uses = "    ZzHas { }
    ZzTip { spoken: \"zz tip\"; }
    ZzPlain { accessible-role: text; accessible-label: \"zz plain\"; }
";
    let now = was
        .replace(mark, &format!("{mark}{uses}"))
        .replace("export component StartScreen ", parts);
    std::fs::write(&file, now).unwrap();
    copy::copy_screen(&p, "start", "Said", None).unwrap();
    let t = Tree::load(&p).unwrap();
    let said: Vec<Vec<&str>> = (t.elems.iter())
        .filter(|e| e.file == "yours/said.slint" && e.type_name == "ZzPlain")
        .map(|e| {
            ["accessible-role", "accessible-label"]
                .iter()
                .filter_map(|n| e.binds.iter().find(|b| b.name == *n))
                .map(|b| t.text(&e.file, &b.value).trim_matches(['(', ')']))
                .collect()
        })
        .collect();
    assert_eq!(said, [["text", "\"zz tip\""], ["text", "\"zz plain\""]]);
}

#[test]
fn a_copied_send_cannot_send_and_each_button_and_field_is_flagged() {
    let p = project("yours-copy-send");
    let o = round(&p, "copy Send", |p| {
        copy::copy_screen(p, "round-send", "Send again", None)
    });
    assert!(!o.rebuild);
    let o = copy::copy_screen(&p, "round-send", "Send again", None).unwrap();
    let file = "yours/send-again.slint";
    let text = std::fs::read_to_string(p.ui(file)).unwrap();
    // Its save dialog is a screen of its own: with nothing seen, left out.
    assert!(!text.contains("label: \"Replace\""), "{text}");
    assert!(leaks(&p, file).is_empty(), "{:?}", leaks(&p, file));
    for w in [
        "SendBridge",
        "NodeBridge",
        "BalanceBridge",
        "clicked",
        "edited",
        "toggled",
    ] {
        assert!(!text.contains(w), "{w} in\n{text}");
    }
    // It looks like Send: the same pieces, and the words Send sets as sample words.
    for w in ["GuardedField {", "PageTitle {", copy::SAMPLE] {
        assert!(text.contains(w), "{w} in\n{text}");
    }
    let t = Tree::load(&p).unwrap();
    let fields: Vec<usize> = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file && t.elems[e].type_name == "GuardedField")
        .collect();
    assert!(fields.len() >= 3, "{}", fields.len());
    for &f in &fields {
        assert!(
            !t.elems[f].binds.iter().any(|b| b.name == "text"),
            "a copied field holds nothing"
        );
    }
    let flags = ops::flags(&p);
    let mine: Vec<_> = flags
        .iter()
        .filter(|f| f.address.starts_with(file))
        .collect();
    for f in &mine {
        assert_eq!(f.kind, yours::COPIED);
        assert!(f.text.ends_with("copied, no code behind it."), "{}", f.text);
        assert!(f.text.contains("on “Send again”"), "{}", f.text);
        assert!(t.find(&f.address).is_ok(), "{}", f.address);
    }
    for &f in &fields {
        let a = t.address(f);
        assert!(mine.iter().any(|x| x.address == a), "field {a} not flagged");
    }
    let buttons = mine.iter().filter(|f| f.text.starts_with("Button")).count();
    assert!(buttons >= 3, "{buttons} buttons flagged: {mine:?}");
    assert_eq!(o.flags.len(), mine.len());
    // The copy remembers its source.
    let c = yours::copy_of(&p, "your-send-again").unwrap();
    assert_eq!(
        (c.from.as_str(), c.original.as_str()),
        ("round-send", "round-send")
    );
    // Wired to a screen, a copied button has something behind it.
    let b = mine.iter().find(|f| f.text.starts_with("Button")).unwrap();
    ops::wire(&p, &b.address, "start").unwrap();
    assert!(!ops::flags(&p).iter().any(|f| f.address == b.address));
    // A copy of the copy remembers the original.
    copy::copy_screen(&p, "your-send-again", "Send thrice", None).unwrap();
    let c = yours::copy_of(&p, "your-send-thrice").unwrap();
    assert_eq!(
        (c.from.as_str(), c.original.as_str()),
        ("your-send-again", "round-send")
    );
    assert!(leaks(&p, "yours/send-thrice.slint").is_empty());
}

#[test]
fn the_disconnection_check_catches_a_copied_part_that_still_calls_the_wallet() {
    let p = project("yours-copy-leak");
    copy::copy_screen(&p, "round-send", "Send again", None).unwrap();
    let file = "yours/send-again.slint";
    let clean = std::fs::read_to_string(p.ui(file)).unwrap();
    assert!(leaks(&p, file).is_empty());
    let field = clean.find("GuardedField {").unwrap() + "GuardedField {".len();
    for (what, put) in [
        (
            "a callback",
            " edited(t) => { SendBridge.amount-edited(t); }",
        ),
        ("wallet state", " text: SendBridge.amount;"),
        ("a two-way binding", " text <=> SendBridge.amount;"),
    ] {
        let bad = format!("{}{put}{}", &clean[..field], &clean[field..]);
        std::fs::write(p.ui(file), &bad).unwrap();
        assert!(!leaks(&p, file).is_empty(), "{what} was not caught");
    }
    // A piece whose own source reaches the wallet.
    let bad = format!(
        "import {{ MrWorking }} from \"../round/parts.slint\";\n{}MrWorking {{ }}{}",
        &clean[..field - "GuardedField {".len()],
        &clean[field - "GuardedField {".len()..]
    );
    std::fs::write(p.ui(file), &bad).unwrap();
    let l = leaks(&p, file);
    assert!(l.iter().any(|l| l.contains("MrWorking")), "{l:?}");
}

#[test]
fn the_copy_follows_what_the_app_shows() {
    let p = project("yours-copy-seen");
    let t = Tree::load(&p).unwrap();
    let start = t.comp_named("StartScreen").unwrap();
    let words = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].comp == start
                && t.elems[e]
                    .binds
                    .iter()
                    .any(|b| t.text(START, &b.value).contains("NodeBridge.network-name"))
        })
        .unwrap();
    let held = t
        .find(&format!("{START}#StartScreen/return-button"))
        .unwrap();
    let held_row = t.elems[held].parent.unwrap();
    let mut shown: std::collections::HashSet<String> = (0..t.elems.len())
        .filter(|&e| t.elems[e].comp == start)
        .map(|e| t.address(e))
        .collect();
    shown.remove(&t.address(held_row));
    shown.remove(&t.address(held));
    let seen = Seen {
        shown: Some(shown),
        texts: vec![copy::SeenText {
            text: "This window uses Bitcoin Signet.".into(),
            at: vec![t.address(words)],
            field: false,
        }],
        ..Seen::default()
    };
    copy::copy_screen(&p, "start", "Start again", Some(&seen)).unwrap();
    let text = std::fs::read_to_string(p.ui("yours/start-again.slint")).unwrap();
    assert!(
        text.contains("\"This window uses Bitcoin Signet.\""),
        "{text}"
    );
    assert!(
        !text.contains("Return to your work"),
        "a part that does not show is left out"
    );
    for w in [
        "Where are you starting?",
        "Create a Refugium",
        "Connect to your node",
    ] {
        assert!(text.contains(w), "{w}");
    }
    assert!(leaks(&p, "yours/start-again.slint").is_empty());
}

#[test]
fn back_goes_back_through_every_screen_it_came_through() {
    let p = project("yours-back");
    for n in ["Aa", "Bb", "Cc"] {
        yours::new_screen(&p, n).unwrap();
    }
    let nav = std::fs::read_to_string(p.ui("yours/nav.slint")).unwrap();
    for w in [
        "public function open(id: string)",
        "public function back()",
        "in-out property <string> back-8",
    ] {
        assert!(nav.contains(w), "{w} in\n{nav}");
    }
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-aa").unwrap();
    let start = std::fs::read_to_string(p.ui(START)).unwrap();
    assert!(
        start.contains("{ YourScreens.open(\"your-aa\"); }"),
        "{start}"
    );
    // A button on Aa opens Bb, one on Bb opens Cc.
    for (on, to, title) in [("aa", "your-bb", "Aa"), ("bb", "your-cc", "Bb")] {
        let f = format!("yours/{on}.slint");
        let title = by_words(&p, &f, title);
        let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
        ops::wire(&p, &o.address.unwrap(), to).unwrap();
    }
    let bb = std::fs::read_to_string(p.ui("yours/bb.slint")).unwrap();
    assert!(bb.contains("{ YourScreens.open(\"your-cc\"); }"), "{bb}");
    assert!(bb.contains("clicked => { YourScreens.back(); }"), "{bb}");
    let t = Tree::load(&p).unwrap();
    let r = reach::reach(&p, &t).unwrap();
    let cc = r.iter().find(|r| r.id == "your-cc").unwrap();
    assert!(cc.ways.iter().any(|w| w.on == "Bb"), "{:?}", cc.ways);
    // The wallet's own way between them is used as it is: no file of Studio's.
    assert!(!p.ui(yours::BACK_FILE).exists());
    assert_eq!(
        std::fs::read_to_string(p.ui("yours/nav.slint")).unwrap(),
        std::fs::read_to_string(repo().join("crates/mr-gui-ui/ui/yours/nav.slint")).unwrap()
    );
}

#[test]
fn a_button_alone_in_its_row_moves_with_its_row() {
    let p = project("yours-move-button");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let button = o.address.unwrap();
    assert_eq!(button, format!("{MINE}/0.1.0"));
    let o = ops::reorder(&p, &button, false, &[]).unwrap();
    // The row went up past the title, and the button is still the part selected.
    assert_eq!(o.address.as_deref(), Some(format!("{MINE}/0.0.0").as_str()));
    let t = Tree::load(&p).unwrap();
    let e = t.find(&format!("{MINE}/0.0.0")).unwrap();
    assert_eq!(t.elems[e].type_name, "IceButton");
    let t2 = t.find(&format!("{MINE}/0.1")).unwrap();
    assert_eq!(t.elems[t2].type_name, "PageTitle");
    // The window offers the move on the button itself.
    let ix = RustIndex::load(&p).unwrap();
    let i = ops::inspect(&p, &t, &ix, &format!("{MINE}/0.0.0"), &[]).unwrap();
    assert!(i.order.is_some(), "{:?}", i.order);
}

#[test]
fn old_wording_in_the_edit_list_reads_as_today() {
    let p = project("yours-old-words");
    yours::new_screen(&p, "Backup check").unwrap();
    let path = p.path(&ops::edits_path());
    let mut list: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for w in ["section title", "intro"] {
        list.push(serde_json::json!({
            "label": format!("Put in a {w} on “yours/backup-check.slint”"),
            "address": MINE,
        }));
    }
    std::fs::write(&path, serde_json::to_string(&list).unwrap()).unwrap();
    let labels: Vec<String> = ops::edits(&p).into_iter().map(|m| m.label).collect();
    assert!(
        labels.contains(&"Put “Section title” on “Backup check”".to_owned()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Put “Intro” on “Backup check”".to_owned()),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l.contains(".slint")), "{labels:?}");
}

#[test]
fn a_copy_takes_the_words_a_piece_shows_and_selectable_text_is_not_a_field() {
    let p = project("yours-copy-piece-words");
    let t = Tree::load(&p).unwrap();
    let send = t.comp_named("SendScreen").unwrap();
    let title = (0..t.elems.len())
        .find(|&e| t.elems[e].comp == send && t.elems[e].type_name == "PageTitle")
        .unwrap();
    let seen = Seen {
        shown: None,
        texts: vec![copy::SeenText {
            text: "Send".into(),
            at: vec![t.address(title)],
            field: false,
        }],
        ..Seen::default()
    };
    copy::copy_screen(&p, "round-send", "Send look", Some(&seen)).unwrap();
    let file = "yours/send-look.slint";
    let text = std::fs::read_to_string(p.ui(file)).unwrap();
    assert!(text.contains("text: \"Send\";"), "{text}");
    let flags = ops::flags(&p);
    let t = Tree::load(&p).unwrap();
    for f in flags.iter().filter(|f| f.address.starts_with(file)) {
        let e = t.find(&f.address).unwrap();
        assert_ne!(t.elems[e].type_name, "SelectableText", "{}", f.text);
    }
    assert!(leaks(&p, file).is_empty());
}

// ------------------------------------------- Copied screens

use studio_engine::own::{self, Aim};

/// Every file but the screens of yours, the art put in and Studio's own
/// lists: what the original screens are made of.
fn originals(p: &Project) -> BTreeMap<PathBuf, Vec<u8>> {
    source(p)
        .into_iter()
        .filter(|(f, _)| !f.starts_with(p.ui(yours::FOLDER)) && !f.starts_with(p.ui("studio-art")))
        .collect()
}

/// The element of component `comp` whose binding `prop` reads `value`.
fn in_comp(t: &Tree, comp: &str, prop: &str, value: &str) -> String {
    let c = t.comp_named(comp).unwrap();
    (0..t.elems.len())
        .filter(|&e| t.elems[e].comp == c)
        .find(|&e| {
            t.elems[e]
                .binds
                .iter()
                .any(|b| b.name == prop && t.text(&t.elems[e].file, &b.value) == value)
        })
        .map(|e| t.address(e))
        .unwrap_or_else(|| panic!("no {prop}: {value} in {comp}"))
}

#[test]
fn a_change_inside_a_piece_on_a_screen_of_yours_changes_no_original_screen() {
    let p = project("fix1-own");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label");
    let chain = vec![MINE.to_owned(), field.clone(), label.clone()];
    let before = originals(&p);
    let look = NewStyle {
        size: Some(17.0),
        color: Some("#F7B955".into()),
        ..NewStyle::default()
    };
    // The look of the label inside the field: here only, one undo step.
    let o = round(&p, "look inside a piece", |p| {
        own::here(p, &chain, Aim::Look(&label), |p, h| {
            ops::set_style(p, &h.address(&label), &look, false)
        })
    });
    assert!(
        o.address.as_deref().unwrap_or("").starts_with("yours/"),
        "{:?}",
        o.address
    );
    own::here(&p, &chain, Aim::Look(&label), |p, h| {
        ops::set_style(p, &h.address(&label), &look, false)
    })
    .unwrap();
    assert!(
        before == originals(&p),
        "a look on a screen of yours changed an original file"
    );
    let mine = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(mine.contains("#F7B955"), "{mine}");
    // The piece is not shared any more: a second look needs no copy.
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let i = ops::inspect(&p, &t, &ix, &field, &[]).unwrap();
    assert!(i.style_shared.is_none(), "{:?}", i.style_shared);
    ops::undo(&p).unwrap();
    // The whole piece selected: its look is the label's, here only.
    let chain2 = vec![MINE.to_owned(), field.clone()];
    own::here(&p, &chain2, Aim::Look(&field), |p, h| {
        ops::set_style(p, &h.address(&field), &look, false)
    })
    .unwrap();
    assert!(
        before == originals(&p),
        "a look on a whole piece changed an original file"
    );
    ops::undo(&p).unwrap();
    // Art beside the label, and hiding it.
    round(&p, "art inside a piece", |p| {
        own::here(p, &chain, Aim::Part(&label), |p, h| {
            ops::insert_art(p, &h.address(&label), "icon-scan", Spot::default())
        })
    });
    own::here(&p, &chain, Aim::Part(&label), |p, h| {
        ops::insert_art(p, &h.address(&label), "icon-scan", Spot::default())
    })
    .unwrap();
    assert!(
        before == originals(&p),
        "art on a screen of yours changed an original file"
    );
    ops::undo(&p).unwrap();
    own::here(&p, &chain, Aim::Part(&label), |p, h| {
        ops::hide(p, &h.address(&label))
    })
    .unwrap();
    assert!(
        before == originals(&p),
        "hiding on a screen of yours changed an original file"
    );
    ops::undo(&p).unwrap();
    // Words the piece says itself (the shield's spoken name).
    let shield = yours::add_piece(&p, &title, "shield", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let id = ops::find_words(&t, &ix, "Refugium Wallet shield")
        .into_iter()
        .find(|i| i.id.contains("/widgets.slint:"))
        .unwrap()
        .id;
    let chain3 = vec![MINE.to_owned(), shield.clone()];
    let before = originals(&p);
    round(&p, "words inside a piece", |p| {
        own::here(p, &chain3, Aim::Words(&id), |p, h| {
            ops::set_text(p, &h.id(&id), "Our shield", false)
        })
    });
    own::here(&p, &chain3, Aim::Words(&id), |p, h| {
        ops::set_text(p, &h.id(&id), "Our shield", false)
    })
    .unwrap();
    assert!(
        before == originals(&p),
        "words on a screen of yours changed an original file"
    );
    let mine = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(mine.contains("Our shield"), "{mine}");
}

#[test]
fn an_edit_from_a_screen_of_yours_that_would_reach_an_original_is_refused() {
    let p = project("fix1-net");
    yours::new_screen(&p, "Backup check").unwrap();
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let id = ops::find_words(&t, &ix, "Where are you starting?")
        .into_iter()
        .find(|i| i.id.contains("/start.slint:"))
        .unwrap()
        .id;
    let before = source(&p);
    let e = own::here(&p, &[MINE.to_owned()], Aim::Words(&id), |p, _| {
        ops::set_text(p, &id, "Somewhere else", false)
    })
    .unwrap_err();
    assert!(e.0.contains("original screens"), "{}", e.0);
    assert!(before == source(&p), "a refused edit left something behind");
}

#[test]
fn everywhere_on_a_screen_of_yours_means_your_screens_only() {
    let p = project("fix1-everywhere");
    copy::copy_screen(&p, "start", "Start again", None).unwrap();
    let file = "yours/start-again.slint";
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let mut shared = None;
    for e in (0..t.elems.len()).filter(|&e| t.elems[e].file == file) {
        let i = ops::inspect(&p, &t, &ix, &t.address(e), &[]).unwrap();
        for x in &i.texts {
            for s in &x.same {
                assert!(
                    s.id.contains("/yours/"),
                    "{} also counts {}",
                    x.words,
                    s.place
                );
            }
            if x.id.contains("/yours/") && shared.is_none() {
                shared = Some(x.id.clone());
            }
        }
    }
    // Changing it everywhere leaves the original's words as they are.
    let id = shared.unwrap();
    let before = originals(&p);
    ops::set_text(&p, &id, "Other words", true).unwrap();
    assert!(
        before == originals(&p),
        "“everywhere” on a copy changed the original"
    );
}

#[test]
fn a_copied_step_scrolls_with_margins_and_has_back_and_continue() {
    let p = project("fix1-step");
    let o = copy::copy_screen(&p, "create-setup/step-2", "People copy", None).unwrap();
    let file = "yours/people-copy.slint";
    let text = std::fs::read_to_string(p.ui(file)).unwrap();
    assert!(text.contains("inherits RoundPage"), "{text}");
    assert!(text.contains("padding: Theme.page-inset;"), "{text}");
    assert!(
        text.contains("clicked => { YourScreens.back(); }"),
        "{text}"
    );
    assert!(
        text.contains("import { YourScreens } from \"nav.slint\";"),
        "{text}"
    );
    assert!(text.contains("label: \"Continue\""), "{text}");
    assert!(
        o.flags
            .iter()
            .any(|f| f.starts_with("Button “Continue” on “People copy”")),
        "{:?}",
        o.flags
    );
    assert!(leaks(&p, file).is_empty(), "{:?}", leaks(&p, file));
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    // Continue is wired like any button.
    let cont = ops::flags(&p)
        .into_iter()
        .find(|f| f.text.starts_with("Button “Continue”"))
        .unwrap()
        .address;
    let o = ops::wire(&p, &cont, "start").unwrap();
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    assert!(!ops::flags(&p).iter().any(|f| f.address == cont));
}

#[test]
fn a_piece_put_after_a_button_goes_under_its_row() {
    let p = project("fix1-after-button");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let button = yours::add_piece(&p, &title, "button", Place::After)
        .unwrap()
        .address
        .unwrap();
    assert_eq!(button, format!("{MINE}/0.1.0"));
    let o = yours::add_piece(&p, &button, "field", Place::After).unwrap();
    assert_eq!(o.address.as_deref(), Some(format!("{MINE}/0.2").as_str()));
    let o = yours::add_piece(&p, &button, "notice", Place::Before).unwrap();
    assert_eq!(o.address.as_deref(), Some(format!("{MINE}/0.1").as_str()));
}

#[test]
fn flags_name_a_renamed_screen_by_its_new_name() {
    let p = project("fix1-rename-flags");
    yours::new_screen(&p, "Welcome tour").unwrap();
    let file = "yours/welcome-tour.slint";
    let title = by_words(&p, file, "Welcome tour");
    yours::add_piece(&p, &title, "button", Place::After).unwrap();
    yours::rename_screen(&p, "your-welcome-tour", "Quick tour").unwrap();
    let f = ops::flags(&p);
    assert!(!f.is_empty());
    for x in &f {
        assert!(!x.text.contains("Welcome tour"), "{}", x.text);
    }
    assert!(
        f.iter().any(|x| x.text.contains("on “Quick tour”")),
        "{f:?}"
    );
}

#[test]
fn studios_own_sample_words_raise_no_warning_flag_and_an_icon_is_called_icon() {
    let p = project("fix1-sample");
    yours::new_screen(&p, "Backup check").unwrap();
    let file = "yours/backup-check.slint";
    let title = by_words(&p, file, "Backup check");
    yours::add_piece(&p, &title, "notice", Place::After).unwrap();
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let id = ops::find_words(&t, &ix, "Something to know before going on.")
        .into_iter()
        .find(|i| i.id.contains("/yours/"))
        .unwrap()
        .id;
    let o = ops::set_text(&p, &id, "Read this first.", false).unwrap();
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    let icon = yours::add_piece(&p, &title, "icon", Place::After)
        .unwrap()
        .address
        .unwrap();
    let o = yours::delete_part(&p, &icon).unwrap();
    assert!(!o.message.contains("M5 12.5"), "{}", o.message);
    assert!(o.message.contains("Icon"), "{}", o.message);
}

#[test]
fn a_screen_of_yours_with_a_copy_of_a_piece_can_be_copied_renamed_and_deleted() {
    let p = project("fix1-own-later");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label");
    let chain = vec![MINE.to_owned(), field.clone(), label.clone()];
    let look = NewStyle {
        color: Some("#F7B955".into()),
        ..NewStyle::default()
    };
    own::here(&p, &chain, Aim::Look(&label), |p, h| {
        ops::set_style(p, &h.address(&label), &look, false)
    })
    .unwrap();
    // Copying, renaming and deleting a screen change the app's list of
    // screens; the piece's own file stays as it is.
    let piece = t
        .comps
        .iter()
        .find(|c| c.name == "GuardedField")
        .unwrap()
        .file
        .clone();
    let before = std::fs::read_to_string(p.ui(&piece)).unwrap();
    // A copy of it keeps the look and builds.
    copy::copy_screen(&p, "your-backup-check", "Backup again", None).unwrap();
    let again = std::fs::read_to_string(p.ui("yours/backup-again.slint")).unwrap();
    assert!(again.contains("#F7B955"), "{again}");
    // Renamed, then deleted: the copy of the piece goes with it.
    yours::rename_screen(&p, "your-backup-check", "Backup test").unwrap();
    yours::delete_screen(&p, "your-backup-test").unwrap();
    assert!(
        before == std::fs::read_to_string(p.ui(&piece)).unwrap(),
        "the piece's file changed"
    );
    let t = Tree::load(&p).unwrap();
    assert!(
        !t.comps
            .iter()
            .any(|c| c.name.contains("Here") && !c.file.starts_with("yours/backup-again")),
        "a copy of a piece was left behind"
    );
}

// ------------------------------------------- phase 3: to-do export, work orders

use studio_engine::export::{self, Shot};

/// Pictures without a display: each is a small file, and every shot asked for
/// is kept for the test to look at.
fn stub_shots(
    asked: &mut Vec<Shot>,
) -> impl FnMut(&[Shot]) -> Vec<Result<Option<String>, String>> + '_ {
    move |shots: &[Shot]| {
        shots
            .iter()
            .map(|s| {
                asked.push(s.clone());
                std::fs::write(&s.out, b"picture")
                    .map(|()| None)
                    .map_err(|e| e.to_string())
            })
            .collect()
    }
}

/// What a version saves: the source and Studio's records.
fn source_and_records(p: &Project) -> BTreeMap<PathBuf, Vec<u8>> {
    bytes(p)
        .into_iter()
        .filter(|(f, _)| {
            f.starts_with(p.root().join("crates")) || f.starts_with(p.root().join(".studio"))
        })
        .collect()
}

/// The builds of a test go to a folder of their own.
fn own_builds(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("studio-builds-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // SAFETY: each test runs in a process of its own (nextest).
    unsafe { std::env::set_var("STUDIO_BUILDS", &d) };
    d
}

/// A build of a saved version as `build::build` leaves it, without cargo.
fn fake_build(p: &Project, builds: &Path, name: &str) -> PathBuf {
    versions::save(p, name).unwrap();
    let commit = versions::commit_of(p, name).unwrap();
    let dir = builds.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mr-gui"), format!("a program of {name}")).unwrap();
    std::fs::write(
        dir.join("report.md"),
        format!("# Studio build “{name}”\n\nSource: commit {commit}\n"),
    )
    .unwrap();
    dir.join("mr-gui")
}

#[test]
fn the_to_do_export_lists_every_part_with_no_code_behind_it() {
    let p = project("p3-todo");
    own_builds("p3-todo");
    yours::new_screen(&p, "Tour form").unwrap();
    yours::new_screen(&p, "Lobby tour").unwrap();
    let file = "yours/lobby-tour.slint";
    let title = by_words(&p, file, "Lobby tour");
    let unwired = yours::add_piece(&p, &title, "button", Place::After)
        .unwrap()
        .address
        .unwrap();
    let wired = yours::add_piece(&p, &title, "button", Place::After)
        .unwrap()
        .address
        .unwrap();
    ops::wire(&p, &wired, "your-tour-form").unwrap();
    ops::note(&p, &wired, "This one goes on to the form.").unwrap();
    yours::add_piece(&p, &title, "field", Place::After).unwrap();
    copy::copy_screen(&p, "create-setup/step-2", "People copy", None).unwrap();
    ops::wire(
        &p,
        &format!("{START}#StartScreen/node-button"),
        "your-lobby-tour",
    )
    .unwrap();
    let _ = unwired;

    let items = export::items(&p).unwrap();
    let on = |screen: &str| items.iter().filter(|i| i.screen == screen).count();
    assert!(on("Lobby tour") >= 4, "{items:#?}"); // two buttons, a field, Back
    assert!(on("People copy") >= 3, "{items:#?}"); // copied buttons, Back, Continue
    assert!(on("Start") == 1, "{items:#?}");
    // Every flag of a part with no code behind it is an item.
    for f in ops::flags(&p)
        .iter()
        .filter(|f| [yours::NO_CODE, yours::COPIED, yours::UNWIRED].contains(&f.kind.as_str()))
    {
        assert!(
            items.iter().any(|i| i.address == f.address),
            "flag {} is no item",
            f.text
        );
    }

    let before = source_and_records(&p);
    let mut asked = vec![];
    let x = export::todo(&p, "Tour", &mut stub_shots(&mut asked)).unwrap();
    assert!(
        x.dir.starts_with(export::exports_dir(&p)),
        "{}",
        x.dir.display()
    );
    let folder = x.dir.file_name().unwrap().to_string_lossy().into_owned();
    assert!(folder.ends_with("-tour"), "{folder}");
    assert_eq!(folder.len(), "2026-12-20-tour".len(), "{folder}");
    let md = std::fs::read_to_string(&x.markdown).unwrap();
    assert_eq!(
        md.lines().next(),
        Some("**Not tried in a build yet.** This project was never built."),
        "{md}"
    );
    assert!(md.contains("# Studio to-do: Tour"), "{md}");
    assert!(md.contains("Screen: Lobby tour"), "{md}");
    assert!(md.contains("needs code: what pressing it does"), "{md}");
    assert!(md.contains("Opens “Tour form” (wired in Studio)"), "{md}");
    assert!(md.contains("Opens “Lobby tour” (wired in Studio)"), "{md}");
    assert!(
        md.contains("Goes back to the screen the holder came from"),
        "{md}"
    );
    assert!(
        md.contains("needs code: where the words typed in it go"),
        "{md}"
    );
    assert!(md.contains("Note: This one goes on to the form."), "{md}");
    assert!(md.contains("Button “Continue”"), "{md}");
    // One picture for each item, each in the folder and named in the text.
    assert_eq!(asked.len(), items.len());
    for s in &asked {
        assert!(
            s.out.starts_with(x.dir.join("pictures")),
            "{}",
            s.out.display()
        );
        assert!(s.out.is_file());
        let rel = format!("pictures/{}", s.out.file_name().unwrap().to_string_lossy());
        assert!(md.contains(&format!("]({rel})")), "{rel} not in\n{md}");
        assert!(s.address.is_some());
    }
    // A second export of the same name the same day goes beside the first.
    let y = export::todo(&p, "Tour", &mut stub_shots(&mut vec![])).unwrap();
    assert_ne!(x.dir, y.dir);
    // Exports are no change to the project's source or Studio's records.
    assert_eq!(before, source_and_records(&p));
}

#[test]
fn an_export_names_the_tested_build_or_says_not_tried() {
    let p = project("p3-tested");
    let builds = own_builds("p3-tested");
    yours::new_screen(&p, "Lobby tour").unwrap();
    assert!(export::tested(&p).unwrap().is_none());
    let program = fake_build(&p, &builds, "lobby-one");
    let t = export::tested(&p).unwrap().unwrap();
    assert_eq!(t.version, "lobby-one");
    assert_eq!(t.commit, versions::commit_of(&p, "lobby-one").unwrap());
    assert_eq!(t.program, program);
    assert!(t.current);
    // sha256 of "a program of lobby-one"
    let want = std::process::Command::new("sha256sum")
        .arg(&program)
        .output()
        .unwrap();
    let want = String::from_utf8_lossy(&want.stdout)
        .split(' ')
        .next()
        .unwrap()
        .to_owned();
    assert_eq!(t.sha256.as_deref(), Some(want.as_str()));
    let x = export::todo(&p, "tried", &mut stub_shots(&mut vec![])).unwrap();
    let md = std::fs::read_to_string(&x.markdown).unwrap();
    assert!(md.starts_with("# Studio to-do: tried"), "{md}");
    assert!(
        md.contains("Tried in the build of version “lobby-one”"),
        "{md}"
    );
    assert!(md.contains(&t.commit), "{md}");
    // By its file name: no export names a path outside the project.
    assert!(md.contains(", program mr-gui (sha256 "), "{md}");
    assert!(!md.contains(&program.display().to_string()), "{md}");
    assert!(md.contains(&want), "{md}");
    // A version of another project with the same name is not this build.
    std::fs::write(builds.join("lobby-one/report.md"), "Source: commit 0000\n").unwrap();
    assert!(export::tested(&p).unwrap().is_none());
    fake_build(&p, &builds, "lobby-one");
    // Changed since: export still works and says so first.
    let title = by_words(&p, "yours/lobby-tour.slint", "Lobby tour");
    yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let t = export::tested(&p).unwrap().unwrap();
    assert!(!t.current);
    let x = export::todo(&p, "changed", &mut stub_shots(&mut vec![])).unwrap();
    let md = std::fs::read_to_string(&x.markdown).unwrap();
    assert_eq!(
        md.lines().next(),
        Some(
            "**Not tried in a build yet.** The project has changed since its last build, version “lobby-one”."
        ),
        "{md}"
    );
    assert!(!export::build_line(&p).0);
}

fn people_redesigned(p: &Project) -> &'static str {
    copy::copy_screen(p, "create-setup/step-2", "People copy", None).unwrap();
    let file = "yours/people-copy.slint";
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    // Words.
    let id = ops::find_words(&t, &ix, "Your Refugium at a glance")
        .into_iter()
        .find(|i| i.id.contains("/yours/"))
        .unwrap()
        .id;
    ops::set_text(p, &id, "Who is on this tour?", false).unwrap();
    // Deleted, hidden, a look, added (a text and a button).
    let letter = by_words(p, file, "Add a participant");
    yours::delete_part(p, &letter).unwrap();
    let t = Tree::load(p).unwrap();
    let texts: Vec<usize> = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file && t.base(e) == "Text")
        .collect();
    assert!(texts.len() >= 2, "{}", texts.len());
    let hide = t.address(texts[texts.len() - 1]);
    ops::hide(p, &hide).unwrap();
    let head = by_words(p, file, "Who is on this tour?");
    yours::add_piece(p, &head, "text", Place::After).unwrap();
    yours::add_piece(p, &head, "button", Place::After).unwrap();
    file
}

#[test]
fn a_work_order_lists_every_visible_difference_of_a_redesigned_copy() {
    let p = project("p3-order");
    own_builds("p3-order");
    let file = people_redesigned(&p);
    let d = export::differences(&p, "your-people-copy").unwrap();
    assert!(d.known, "a copy made now has its first form kept");
    assert_eq!(d.original, "create-setup/step-2");
    let kinds: Vec<&str> = d.changes.iter().map(|c| c.kind).collect();
    for k in ["words", "deleted", "hidden", "added"] {
        assert!(kinds.contains(&k), "{k} not in {:#?}", d.changes);
    }
    assert!(
        d.changes.iter().any(|c| c.kind == "words"
            && c.text.contains("“Your Refugium at a glance”")
            && c.text.contains("“Who is on this tour?”")),
        "{:#?}",
        d.changes
    );
    // An added button needs code: a to-do item, not a change.
    assert!(
        !d.changes
            .iter()
            .any(|c| c.kind == "added" && c.text.contains("(button)")),
        "{:#?}",
        d.changes
    );
    assert_eq!(d.todo.len(), 1, "{:#?}", d.todo);
    assert!(d.todo[0].wants.starts_with("needs code"), "{:#?}", d.todo);
    // A look.
    let head = by_words(&p, file, "Who is on this tour?");
    ops::set_style(
        &p,
        &head,
        &NewStyle {
            color: Some("#F7B955".into()),
            ..NewStyle::default()
        },
        false,
    )
    .ok();
    let mut asked = vec![];
    let x = export::work_order(&p, "your-people-copy", "", &mut stub_shots(&mut asked)).unwrap();
    let folder = x.dir.file_name().unwrap().to_string_lossy().into_owned();
    assert!(folder.ends_with("-people-copy-work-order"), "{folder}");
    let md = std::fs::read_to_string(&x.markdown).unwrap();
    assert!(
        md.lines()
            .next()
            .unwrap()
            .starts_with("**Not tried in a build yet.**"),
        "{md}"
    );
    assert!(
        md.contains("# Work order: make the original “Create a setup, from a preset: step 2, People and roles” look like this, keep its code"),
        "{md}"
    );
    assert!(md.contains("`create-setup/step-2`"), "{md}");
    assert!(md.contains("![Before"), "{md}");
    assert!(md.contains("![After"), "{md}");
    assert!(md.contains("## To-do: added parts that need code"), "{md}");
    assert!(md.contains("funds screen"), "{md}");
    // Before is the original, after the copy, then one for the to-do item.
    assert_eq!(asked[0].id, "create-setup/step-2");
    assert!(asked[0].address.is_none());
    assert_eq!(asked[1].id, "your-people-copy");
    assert_eq!(asked.len(), 2 + d.todo.len());
    // Undo of every edit leaves no difference.
    while ops::undo(&p).is_ok() && yours::copy_of(&p, "your-people-copy").is_some() {
        if export::differences(&p, "your-people-copy")
            .unwrap()
            .changes
            .is_empty()
        {
            break;
        }
    }
    assert!(
        export::differences(&p, "your-people-copy")
            .unwrap()
            .changes
            .is_empty()
    );
}

#[test]
fn a_work_order_on_a_funds_screen_says_look_only() {
    let p = project("p3-funds");
    own_builds("p3-funds");
    copy::copy_screen(&p, "round-send", "Send again", None).unwrap();
    let file = "yours/send-again.slint";
    let t = Tree::load(&p).unwrap();
    let title = (0..t.elems.len())
        .find(|&e| t.elems[e].file == file && t.elems[e].type_name == "PageTitle")
        .map(|e| t.address(e))
        .unwrap();
    yours::add_piece(&p, &title, "text", Place::After).unwrap();
    let x = export::work_order(
        &p,
        "your-send-again",
        "Send look",
        &mut stub_shots(&mut vec![]),
    )
    .unwrap();
    let md = std::fs::read_to_string(&x.markdown).unwrap();
    assert!(
        md.contains("funds screen: review by the wallet team, Studio changes look only"),
        "{md}"
    );
    assert!(
        x.dir.to_string_lossy().ends_with("-send-look"),
        "{}",
        x.dir.display()
    );
    // The to-do list marks items on a copy of a funds screen the same way.
    let items = export::items(&p).unwrap();
    assert!(
        items
            .iter()
            .filter(|i| i.screen == "Send again")
            .all(|i| i.funds),
        "{items:#?}"
    );
    let listed = |id: &str| {
        manifest(&p)["funds"]["screens"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(id))
    };
    assert!(listed("round-send"));
    assert!(!listed("tour"));
}

#[test]
fn a_work_order_is_only_for_a_copy() {
    let p = project("p3-not-copy");
    yours::new_screen(&p, "Lobby tour").unwrap();
    let e =
        export::work_order(&p, "your-lobby-tour", "", &mut stub_shots(&mut vec![])).unwrap_err();
    assert!(
        e.0.contains("is not a copy of an original screen"),
        "{}",
        e.0
    );
    let e = export::work_order(&p, "start", "", &mut stub_shots(&mut vec![])).unwrap_err();
    assert!(
        e.0.contains("is not a copy of an original screen"),
        "{}",
        e.0
    );
}

#[test]
fn words_the_holder_types_on_a_screen_of_yours_are_no_warning() {
    let p = project("p3-stop");
    yours::new_screen(&p, "Lobby tour").unwrap();
    let file = "yours/lobby-tour.slint";
    let title = by_words(&p, file, "Lobby tour");
    let sec = yours::add_piece(&p, &title, "section-title", Place::After)
        .unwrap()
        .address
        .unwrap();
    let words = |p: &Project, from: &str, to: &str| {
        let t = Tree::load(p).unwrap();
        let ix = RustIndex::load(p).unwrap();
        let id = ops::find_words(&t, &ix, from)
            .into_iter()
            .find(|i| i.id.contains("/yours/"))
            .unwrap()
            .id;
        ops::set_text(p, &id, to, false).unwrap()
    };
    words(&p, "Section title", "Stop one: the lobby");
    let i = look(&p, &sec);
    assert!(i.warning.is_none(), "{:?}", i.warning);
    let o = words(&p, "Stop one: the lobby", "Stop two");
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    let b = yours::add_piece(&p, &title, "button", Place::After)
        .unwrap()
        .address
        .unwrap();
    words(&p, "Button", "Next stop");
    assert!(
        look(&p, &b).holds_warning.is_empty(),
        "{:?}",
        look(&p, &b).holds_warning
    );
    let o = ops::hide(&p, &sec).unwrap();
    assert!(o.flags.is_empty(), "{:?}", o.flags);
    // The wallet's own warning, copied, is still one.
    copy::copy_screen(&p, "round-send", "Send again", None).unwrap();
    let t = Tree::load(&p).unwrap();
    let copied = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == "yours/send-again.slint")
        .find(|&e| studio_engine::flags::warning(&t, e, &[]).is_some());
    assert!(copied.is_some(), "no copied warning on the copy of Send");
}

#[test]
fn after_change_the_words_the_selected_part_stays_selected() {
    let p = project("p3-m2");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label");
    let ix = RustIndex::load(&p).unwrap();
    let id = ops::find_words(&t, &ix, "Label")
        .into_iter()
        .find(|i| i.id.contains("/yours/"))
        .unwrap()
        .id;
    let chain = vec![MINE.to_owned(), field.clone(), label.clone()];
    let o = own::words_here(&p, &chain, &id, "Your name", false).unwrap();
    let a = o.address.unwrap();
    let t = Tree::load(&p).unwrap();
    let e = t.find(&a).unwrap();
    assert_eq!(t.base(e), "Text", "selection went to {a}");
    assert_eq!(a, label);
}

#[test]
fn your_screens_come_first_among_the_screens_a_button_can_open() {
    let p = project("p3-targets");
    yours::new_screen(&p, "Lobby tour").unwrap();
    let t = Tree::load(&p).unwrap();
    let all = screens::list(&p, &t).unwrap();
    let v = screens::button_targets(&all);
    assert_eq!(v[0].id, "your-lobby-tour");
    assert!(v[1..].iter().all(|s| !s.yours));
    assert!(v.iter().all(|s| s.kind == "main" || s.kind == "old"));
    assert!(v.iter().any(|s| s.id == "start"));
}

/// Round-2 nit: a flag keeps the words a part had when it was flagged
/// (Button “Button”); Review and the exports name it with its words now.
#[test]
fn a_flag_names_the_part_with_its_words_now() {
    let p = project("p3-flag-words");
    yours::new_screen(&p, "Lobby tour").unwrap();
    let title = by_words(&p, "yours/lobby-tour.slint", "Lobby tour");
    let b = yours::add_piece(&p, &title, "button", Place::After)
        .unwrap()
        .address
        .unwrap();
    let id = look(&p, &b).texts[0].id.clone();
    ops::set_text(&p, &id, "Next stop", false).unwrap();
    let t = Tree::load(&p).unwrap();
    let f = ops::flags(&p)
        .into_iter()
        .find(|f| f.address == b)
        .expect("the new button is flagged");
    assert!(f.text.starts_with("Button “Button”"), "{}", f.text);
    assert_eq!(
        export::flag_now(&t, &f),
        "Button “Next stop” on “Lobby tour”: added in Studio, no code behind it."
    );
    // A flag of another kind keeps its words.
    let other = studio_engine::flags::Flag {
        kind: "button".into(),
        address: b.clone(),
        text: "“Button” (button) did work before.".into(),
    };
    assert_eq!(export::flag_now(&t, &other), other.text);
}

// ------------------------------------------------------------------ manifest

/// `studio-base.toml` of a project, read by the test itself.
fn manifest(p: &Project) -> toml::Table {
    std::fs::read_to_string(p.path("studio-base.toml"))
        .unwrap()
        .parse()
        .unwrap()
}

/// Run `mr-studio` on a project with a home, settings and places of its own.
fn mr(root: &Path, check: bool, args: &[&str]) -> std::process::Output {
    mr_command(root, check, args).output().unwrap()
}

/// The same, not yet run.
fn mr_command(root: &Path, check: bool, args: &[&str]) -> std::process::Command {
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    let own = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{name}"));
    let mut c = studio();
    c.args(args).arg("--project").arg(root);
    for (k, d) in [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "share"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
        ("STUDIO_PROJECTS", "projects"),
        ("STUDIO_BUILDS", "builds"),
    ] {
        let d = own.join(d);
        std::fs::create_dir_all(&d).unwrap();
        c.env(k, d);
    }
    if check {
        c.env_remove("STUDIO_NO_RUST_CHECK");
    } else {
        c.env("STUDIO_NO_RUST_CHECK", "1");
    }
    c.env("STUDIO_NOW", NOW);
    c.env_remove("STUDIO_PROJECT");
    c
}

/// Every file of the project but git's own.
fn all_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let f = e.path();
            if f.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if f.is_dir() {
                walk(&f, out);
            } else {
                out.insert(f.clone(), std::fs::read(&f).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, &mut out);
    out
}

/// The text ids `find` lists for `words`, in the file `file`.
fn found(p: &Project, words: &str, file: &str) -> Vec<String> {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::find_words(&t, &ix, words)
        .into_iter()
        .flat_map(|i| std::iter::once(i.id).chain(i.same.into_iter().map(|s| s.id)))
        .filter(|id| id.starts_with(&format!("{file}:")))
        .collect()
}

#[test]
fn words_in_bridge_are_found() {
    let p = project("bridge-words");
    let ids = found(&p, "Plates", "crates/refugium-bridge/src/route.rs");
    assert!(
        !ids.is_empty(),
        "find \"Plates\" lists no place in route.rs"
    );
    // A route's words are the list of the app's screens: a Warned place.
    let src = p.read("crates/refugium-bridge/src/route.rs").unwrap();
    let (code, out) = cli(&p, &["text", &ids[0], "Metal"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(
        out.contains("changes the list of the app's screens.\n"),
        "{out}"
    );
    assert_eq!(p.read("crates/refugium-bridge/src/route.rs").unwrap(), src);
    ran(&p, &["text", &ids[0], "Metal", "--override", "because"]);
    assert_ne!(p.read("crates/refugium-bridge/src/route.rs").unwrap(), src);
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "kind"), "route");
    assert_eq!(field(&r[0], "path"), "crates/refugium-bridge/src/route.rs");
}

#[test]
fn rust_placeholders_are_kept_values() {
    let p = project("angle");
    let file = "crates/refugium-words/src/wizard.rs";
    let ids = found(&p, "STEP", file);
    let src = p.read(file).unwrap();
    let at = src.find("\"STEP <n> OF 9\"").expect("STEP_KICKER");
    let id = format!("{file}:{at}");
    assert!(
        ids.contains(&id),
        "find \"STEP\" lists no STEP_KICKER: {ids:?}"
    );
    let o = mr(p.root(), false, &["text", &id, "STEP OF 9"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr).trim_end(),
        "The app fills in {n} here, so it has to stay in the text. Nothing was changed."
    );
    assert_eq!(p.read(file).unwrap(), src);
    let o = mr(p.root(), false, &["text", &id, "Step {n} of nine"]);
    assert!(o.status.success(), "{o:?}");
    assert!(p.read(file).unwrap().contains("\"Step <n> of nine\""));
}

/// The manifest with its text changed by `f`, at the project's root.
fn plant_manifest(name: &str, f: impl FnOnce(String) -> String) -> Project {
    let p = project(name);
    let was = p.read("studio-base.toml").unwrap();
    let now = f(was.clone());
    assert_ne!(was, now, "{name}: the plant changed nothing");
    std::fs::write(p.path("studio-base.toml"), now).unwrap();
    commit_base(&p);
    p
}

/// Commit what the project holds and make it the base commit.
fn commit_base(p: &Project) {
    git(p.root(), &["commit", "-qam", "manifest", "--allow-empty"]);
    let dir = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(p.root(), &["update-ref", &at, "HEAD"]);
}

/// The project is refused: by `Project::open`, and by the CLI with one line.
fn refused(p: &Project, what: &str) -> String {
    let e = match Project::open(p.root()) {
        Ok(_) => panic!("{what}: the project opened"),
        Err(e) => e.0,
    };
    let before = all_files(p.root());
    let o = mr(p.root(), false, &["hidden"]);
    assert_eq!(o.status.code(), Some(1), "{what}: {o:?}");
    assert_eq!(o.stdout, b"", "{what}: {o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        format!("{e}\n"),
        "{what}"
    );
    assert!(before == all_files(p.root()), "{what}: a file was written");
    e
}

/// Change one line of the `n`th `[[zone]]` entry (from 1).
fn in_zone(text: &str, n: usize, f: impl FnOnce(&str) -> String) -> String {
    let at = text.match_indices("[[zone]]").nth(n - 1).unwrap().0;
    let end = text[at + 1..]
        .find("[[zone]]")
        .map_or(text.len(), |i| at + 1 + i);
    format!("{}{}{}", &text[..at], f(&text[at..end]), &text[end..])
}

fn swap(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "no {from:?}");
    text.replacen(from, to, 1)
}

#[test]
fn manifest_unknown_key_refuses_project() {
    let p = plant_manifest("m-unknown", |t| {
        swap(&t, "[base]\n", "[base]\ncolour = \"x\"\n")
    });
    let e = refused(&p, "an unknown key");
    assert_eq!(
        e,
        "studio-base.toml: base.colour is not a key of contract 1."
    );
}

#[test]
fn manifest_contract_must_be_1() {
    let p = plant_manifest("m-contract", |t| swap(&t, "contract = 1", "contract = 2"));
    assert_eq!(
        refused(&p, "contract 2"),
        "studio-base.toml: contract is 2, and this Studio reads contract 1 only."
    );
    let p = plant_manifest("m-no-contract", |t| swap(&t, "contract = 1\n", ""));
    assert_eq!(
        refused(&p, "no contract"),
        "studio-base.toml: contract is missing."
    );
}

#[test]
fn manifest_bad_values_refuse_project() {
    let dir = "dir = \"crates/mr-gui-ui/ui\"";
    let cannot = "has a value this Studio cannot use.";
    let p = plant_manifest("m-toml", |t| swap(&t, "[base]", "[base"));
    let e = refused(&p, "not TOML");
    assert!(
        e.starts_with("studio-base.toml: it does not read as TOML (") && e.ends_with(")."),
        "{e}"
    );
    assert_eq!(e.lines().count(), 1, "{e}");
    // The project's name, the plant, and what Studio says.
    type Case<'a> = (&'a str, Box<dyn Fn(String) -> String>, String);
    let cases: Vec<Case> = vec![
        (
            "m-type",
            Box::new(move |t| swap(&t, dir, "dir = 3")),
            format!("ui.dir {cannot}"),
        ),
        (
            "m-zone",
            Box::new(|t| in_zone(&t, 12, |e| swap(e, "\"warned\"", "\"fre\""))),
            format!("zone[12].zone {cannot}"),
        ),
        (
            "m-kind",
            Box::new(|t| in_zone(&t, 12, |e| swap(e, "kind = \"route\"", "kind = \"x\""))),
            format!("zone[12].kind {cannot}"),
        ),
        (
            "m-kind-on-core",
            Box::new(|t| {
                in_zone(&t, 1, |e| {
                    swap(e, "zone = \"core\"", "zone = \"core\"\nkind = \"route\"")
                })
            }),
            format!("zone[1].kind {cannot}"),
        ),
        (
            "m-no-kind",
            Box::new(|t| in_zone(&t, 12, |e| swap(e, "kind = \"route\"", ""))),
            "zone[12].kind is missing.".into(),
        ),
        (
            "m-crate",
            Box::new(|t| {
                swap(
                    &t,
                    "\"crates/refugium-view\" = \"core\"",
                    "\"crates/refugium-view\" = \"fre\"",
                )
            }),
            format!("crates.\"crates/refugium-view\" {cannot}"),
        ),
        (
            "m-first-row",
            Box::new(move |t| swap(&swap(&t, dir, ""), "[base]\n", "[base]\ncolour = \"x\"\n")),
            "ui.dir is missing.".into(),
        ),
        (
            "m-first-key",
            Box::new(move |t| {
                let t = swap(&t, dir, "dir = 3");
                in_zone(&t, 12, |e| swap(e, "\"warned\"", "\"fre\""))
            }),
            format!("ui.dir {cannot}"),
        ),
    ];
    for (name, f, want) in cases {
        let p = plant_manifest(name, f);
        assert_eq!(
            refused(&p, name),
            format!("studio-base.toml: {want}"),
            "{name}"
        );
    }
}

/// A copy of the wallet whose layout differs from today's in every place the
/// manifest names, committed as the base.
fn moved_project(name: &str) -> Project {
    let p = project(name);
    let root = p.root().to_path_buf();
    let mv = |a: &str, b: &str| {
        std::fs::create_dir_all(root.join(b).parent().unwrap()).unwrap();
        std::fs::rename(root.join(a), root.join(b)).unwrap();
    };
    mv("crates/mr-gui-ui/ui", "skin/ui");
    mv("skin/ui/app.slint", "skin/ui/main.slint");
    mv("crates/refugium-bridge/src", "w/bridge");
    mv("crates/mr-gui/src/shell.rs", "crates/mr-gui/src/router.rs");
    let mut t = p.read("studio-base.toml").unwrap();
    for (from, to) in [
        ("dir = \"crates/mr-gui-ui/ui\"", "dir = \"skin/ui\""),
        ("[crates]\n", "[crates]\n\"skin\" = \"free\"\n"),
        ("entry = \"app.slint\"", "entry = \"main.slint\""),
        (
            "art_dir = \"crates/mr-gui-ui/ui/studio-art\"",
            "art_dir = \"skin/ui/pictures\"",
        ),
        ("yours_dir = \"yours\"", "yours_dir = \"mine\""),
        ("\"crates/refugium-bridge/src\",", "\"w/bridge\","),
        (
            "route_file = \"crates/refugium-bridge/src/route.rs\"",
            "route_file = \"w/bridge/route.rs\"",
        ),
        (
            "router_file = \"crates/mr-gui/src/shell.rs\"",
            "router_file = \"crates/mr-gui/src/router.rs\"",
        ),
        (
            "    \"crates/refugium-bridge/src/route.rs\",\n",
            "    \"w/bridge/route.rs\",\n",
        ),
        (
            "    \"crates/mr-gui/src/shell.rs\",\n",
            "    \"crates/mr-gui/src/router.rs\",\n",
        ),
    ] {
        t = swap(&t, from, to);
    }
    std::fs::write(root.join("studio-base.toml"), t).unwrap();
    git(
        &root,
        &["add", "-A", "--", "crates", "skin", "w", "studio-base.toml"],
    );
    git(&root, &["commit", "-qm", "moved"]);
    let dir = root.file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(&root, &["update-ref", &at, "HEAD"]);
    Project::open(&root).unwrap_or_else(|e| panic!("the moved copy did not open: {e}"))
}

/// Change the manifest and commit it as the base.
fn set_manifest(p: &Project, from: &str, to: &str) -> Project {
    let t = swap(&p.read("studio-base.toml").unwrap(), from, to);
    std::fs::write(p.path("studio-base.toml"), t).unwrap();
    commit_base(p);
    Project::open(p.root()).unwrap()
}

#[test]
fn couplings_follow_a_changed_manifest() {
    let p = moved_project("moved");

    // ui.dir, ui.entry, screens.route_file and screens.name_files.
    let route = p.read("w/bridge/route.rs").unwrap();
    let route = swap(&route, "\"Plates\"", "\"Zz plates\"");
    std::fs::write(p.path("w/bridge/route.rs"), route).unwrap();
    let t = Tree::load(&p).unwrap_or_else(|e| panic!("ui: {e}"));
    let screens = screens::list(&p, &t).unwrap_or_else(|e| panic!("screens: {e}"));
    assert!(screens.iter().any(|s| s.id == "round-send"));
    assert!(
        screens.iter().any(|s| s.title.contains("Zz plates")),
        "name_files: {:?}",
        screens.iter().map(|s| &s.title).collect::<Vec<_>>()
    );
    check::check_ui(&p, &BTreeMap::new()).unwrap();

    // words.dirs.
    assert!(!found(&p, "Zz plates", "w/bridge/route.rs").is_empty());

    // words.dirs and words.skip_reach, in what reaches a screen.
    let broken = p.path("w/bridge/zz_skip.rs");
    std::fs::write(&broken, "not Rust {").unwrap();
    let e = reach::reach(&p, &t).expect_err("reach walks words.dirs").0;
    assert!(e.contains("zz_skip.rs"), "{e}");
    let q = set_manifest(&p, "\"tests.rs\"]", "\"tests.rs\", \"zz_skip.rs\"]");
    reach::reach(&q, &Tree::load(&q).unwrap()).expect("words.skip_reach");
    std::fs::remove_file(&broken).unwrap();

    // words.prefer.
    std::fs::write(
        p.path("w/bridge/zz_words.rs"),
        "pub const ZZ_WORDS: &str = \"Zzyzx words here\";\n",
    )
    .unwrap();
    for (dir, call) in [
        ("crates/mr-gui/src", "a"),
        ("crates/refugium-view/src", "b"),
    ] {
        std::fs::write(
            p.path(&format!("{dir}/zz_{call}.rs")),
            format!("fn zz(x: &X) {{ x.set_{call}(ZZ_WORDS); }}\n"),
        )
        .unwrap();
    }
    for dir in ["crates/mr-gui/src", "crates/refugium-view/src"] {
        let was = q.read("studio-base.toml").unwrap();
        let now = regex_prefer(&was, dir);
        std::fs::write(q.path("studio-base.toml"), now).unwrap();
        commit_base(&q);
        let q = Project::open(q.root()).unwrap();
        let t = Tree::load(&q).unwrap();
        let ix = RustIndex::load(&q).unwrap();
        let first = &ops::find_words(&t, &ix, "Zzyzx")[0].id;
        assert!(first.starts_with(dir), "prefer {dir}: {first}");
    }

    // ui.art_dir.
    let p = moved_project("moved-art");
    let a = by_words(&p, START, "Where are you starting?");
    round(&p, "art in", |p| {
        ops::insert_art(p, &a, "calendar-shield-ink", Spot::default())
    });
    ops::insert_art(&p, &a, "calendar-shield-ink", Spot::default()).unwrap();
    assert!(p.path("skin/ui/pictures/calendar-shield-ink.svg").is_file());
    ops::undo(&p).unwrap();
    assert!(!p.path("skin/ui/pictures").exists());

    // ui.yours_dir and ui.yours_host.
    let p = moved_project("moved-yours");
    studio_engine::yours::new_screen(&p, "Backup check").unwrap();
    assert!(p.path("skin/ui/mine/backup-check.slint").is_file());
    assert!(
        p.read("skin/ui/yours/host.slint")
            .unwrap()
            .contains("from \"../mine/backup-check.slint\";")
    );
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    ops::undo(&p).unwrap();
    assert!(!p.path("skin/ui/mine").exists());

    // commands.check: an argv that appends a line to a file, once per edit.
    let p = moved_project("moved-check");
    let marker = p.root().join("check-marker");
    let p = set_manifest(
        &p,
        "check = [\"cargo\", \"check\", \"-q\", \"--locked\", \"-p\", \"mr-gui\", \"--lib\"]",
        &format!(
            "check = [\"sh\", \"-c\", \"echo x >> '{}'\"]",
            marker.display()
        ),
    );
    let file = "crates/refugium-words/src/wizard.rs";
    let at = p.read(file).unwrap().find("\"STEP <n> OF 9\"").unwrap();
    let o = mr(
        p.root(),
        true,
        &["text", &format!("{file}:{at}"), "Step {n} of nine"],
    );
    assert!(o.status.success(), "{o:?}");
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "x\n");

    // commands.build and commands.binary.
    let p = moved_project("moved-build");
    let p = set_manifest(
        &p,
        "build = [\"cargo\", \"build\", \"--release\", \"--locked\", \"-p\", \"mr-gui\", \"--bin\", \"mr-gui\"]",
        "build = [\"sh\", \"-c\", 'mkdir -p \"$CARGO_TARGET_DIR/release\" && echo x > \"$CARGO_TARGET_DIR/release/app-bin\"']",
    );
    let p = set_manifest(&p, "binary = \"mr-gui\"", "binary = \"app-bin\"");
    versions::mark_original(&p).unwrap();
    versions::save(&p, "v1").unwrap();
    let o = mr(p.root(), false, &["build", "v1"]);
    assert!(o.status.success(), "{o:?}");
    let built = String::from_utf8_lossy(&o.stdout)
        .lines()
        .next()
        .unwrap()
        .to_owned();
    assert!(built.ends_with("/app-bin"), "{built}");
    assert!(Path::new(&built).is_file());
    let run = std::fs::read_to_string(Path::new(&built).with_file_name("run.sh")).unwrap();
    assert!(run.contains("exec \"$here/app-bin\""), "{run}");
    let o = mr(p.root(), false, &["tested"]);
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("v1"),
        "tested build not found: {o:?}"
    );

    // funds.guard_callbacks: with none named, a copy drops the guarded fields.
    let copied = |p: &Project| {
        studio_engine::copy::copy_screen(p, "restore/step-2", "Again", None).unwrap();
        std::fs::read_to_string(p.ui("yours/again.slint")).unwrap()
    };
    let p = project("guards");
    let with = copied(&p);
    assert!(with.contains("GuardedField"), "{with}");
    let p = project("guards-none");
    let p = set_manifest(
        &p,
        "guard_callbacks = [\"guard\", \"guard-public\", \"guard-secret\"]",
        "guard_callbacks = []",
    );
    let without = copied(&p);
    assert!(!without.contains("GuardedField"), "{without}");

    // screens.route_file, in `needs_profile`.
    let p = moved_project("moved-more");
    assert!(ops::needs_profile(&p, "your-nothing"), "route_file");

    // ui.yours_dir, in a copy, the screen list, the warnings and a rename.
    studio_engine::copy::copy_screen(&p, "restore/step-2", "Again", None).unwrap();
    assert!(p.path("skin/ui/mine/again.slint").is_file(), "copy");
    let t = Tree::load(&p).unwrap();
    let all = screens::list(&p, &t).unwrap();
    assert!(all.iter().any(|s| s.id == "your-again" && s.yours), "yours");
    let mut text = p.read("skin/ui/mine/again.slint").unwrap();
    text.push_str("\nexport component ZzOnly inherits Text { text: \"Zzonly\"; }\n");
    std::fs::write(p.path("skin/ui/mine/again.slint"), text).unwrap();
    let mine = Tree::load(&p).unwrap();
    assert!(
        !studio_engine::flags::wallet_says(&mine, "Zzonly"),
        "wallet_says"
    );
    studio_engine::yours::rename_screen(&p, "your-again", "Later").unwrap();
    assert!(p.path("skin/ui/mine/later.slint").is_file(), "rename");

    // ui.dir and words.dirs, in what the window watches.
    let before = studio_engine::seen::Seen::of(&p).expect("Seen follows the manifest");
    std::fs::write(p.path("w/bridge/zz_seen.rs"), "// x\n").unwrap();
    assert_ne!(
        studio_engine::seen::Seen::of(&p).unwrap().rust,
        before.rust,
        "words.dirs"
    );
}

/// The manifest with `words.prefer` set to `dir`.
fn regex_prefer(t: &str, dir: &str) -> String {
    let at = t.find("prefer = \"").unwrap() + "prefer = \"".len();
    let end = at + t[at..].find('"').unwrap();
    format!("{}{dir}{}", &t[..at], &t[end..])
}

#[test]
fn window_sees_a_change_in_every_edited_dir() {
    let p = project("seen");
    let m = manifest(&p);
    let ui = m["ui"]["dir"].as_str().unwrap().to_owned();
    let words = m["words"]["dirs"].as_array().unwrap();
    let dirs: Vec<String> = words
        .iter()
        .map(|d| d.as_str().unwrap().to_owned())
        .collect();
    for d in std::iter::once(&ui).chain(&dirs) {
        let was = studio_engine::seen::Seen::of(&p).unwrap();
        let ext = if *d == ui { "slint" } else { "rs" };
        let mut all = vec![p.path(d)];
        let f = loop {
            let f = all.pop().expect("a file");
            if f.is_dir() {
                all.extend(std::fs::read_dir(f).unwrap().map(|e| e.unwrap().path()));
            } else if f.extension().is_some_and(|x| x == ext) {
                break f;
            }
        };
        let mut b = std::fs::read(&f).unwrap();
        b.push(b'\n');
        std::fs::write(&f, b).unwrap();
        let now = studio_engine::seen::Seen::of(&p).unwrap();
        if *d == ui {
            assert_ne!(now.ui, was.ui, "{d}");
        } else {
            assert_ne!(now.rust, was.rust, "{d}");
        }
    }
    for d in std::iter::once(&ui).chain(&dirs) {
        let away = p.root().join("away");
        std::fs::rename(p.path(d), &away).unwrap();
        let got = studio_engine::seen::Seen::of(&p);
        assert!(got.is_err(), "{d} is not there and the mark is {got:?}");
        std::fs::rename(&away, p.path(d)).unwrap();
    }
}

/// Every id of the base's two funds lists: the app's own places (SP-5).
fn listed_ids(p: &Project) -> Vec<String> {
    let m = manifest(p);
    let mut ids: Vec<String> = ["screens", "not_screens"]
        .iter()
        .flat_map(|k| m["funds"][k].as_array().unwrap())
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

#[test]
fn screens_leave_out_the_host_of_your_screens() {
    let p = project("host-not-listed");
    let want = listed_ids(&p);
    assert_eq!(want.len(), 69);
    let t = Tree::load(&p).unwrap();
    let mut got: Vec<String> = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn versions_cover_every_edited_dir() {
    // ui.dir is `skin/ui` here, outside `crates/`.
    let p = moved_project("moved-versions");
    versions::mark_original(&p).unwrap();
    let file = "skin/ui/start.slint";
    let was = p.read(file).unwrap();
    let edited = format!("{was}// a skin edit\n");
    std::fs::write(p.path(file), &edited).unwrap();
    versions::save(&p, "v1").unwrap();
    let at = versions::commit_of(&p, "v1").unwrap();
    let saved = p.git(&["show", &format!("{at}:{file}")]).unwrap();
    assert_eq!(saved, edited, "the version does not hold the skin edit");
    std::fs::write(p.path(file), &was).unwrap();
    versions::load(&p, "v1").unwrap();
    assert_eq!(p.read(file).unwrap(), edited, "load left the skin edit out");
}

// ------------------------------------------------------------------- base

const NOT_A_PROJECT: &str = "This folder is not a Studio project: it has no base commit.";
const OLD_SOURCE: &str = "This project was made from wallet source older than the zone map. \
    Studio can show it but not change or build it. Make a new project to carry on; this one and \
    its versions stay as they are.";
const STAYS: &str = "The project stays on the source it was made from; newer source did not go in.";
const CORE_FILE: &str = "crates/refugium-view/src/lib.rs";

/// One path of every row of SP-3.4, with what `zone` prints for it.
const ZONE_ROWS: &[(&str, &str)] = &[
    ("crates/mr-gui-ui/ui/round/send.slint", "free"),
    ("crates/mr-gui-ui/ui/bridge.slint", "free"),
    ("crates/mr-gui-ui/ui/shell.slint", "free"),
    ("crates/mr-gui-ui/ui/yours/host.slint", "free"),
    ("crates/mr-gui-ui/ui/app.slint", "warned (bridge)"),
    ("crates/mr-gui-ui/build.rs", "core"),
    ("crates/mr-gui-ui/src/lib.rs", "core"),
    ("crates/mr-gui-ui/Cargo.toml", "core"),
    ("crates/refugium-bridge/src/route.rs", "warned (route)"),
    ("crates/refugium-bridge/src/lib.rs", "core"),
    ("crates/refugium-bridge/Cargo.toml", "core"),
    ("crates/refugium-words/src/shell.rs", "free"),
    ("crates/refugium-words/src/wizard.rs", "free"),
    (
        "crates/refugium-words/src/balance.rs",
        "warned (funds-words)",
    ),
    (
        "crates/refugium-words/src/create.rs",
        "warned (funds-words)",
    ),
    (
        "crates/refugium-words/src/dashboard.rs",
        "warned (funds-words)",
    ),
    ("crates/refugium-words/src/grid.rs", "warned (funds-words)"),
    (
        "crates/refugium-words/src/restore.rs",
        "warned (funds-words)",
    ),
    (
        "crates/refugium-words/src/saveload.rs",
        "warned (funds-words)",
    ),
    ("crates/refugium-words/src/send.rs", "warned (funds-words)"),
    (
        "crates/refugium-words/src/wallet.rs",
        "warned (funds-words)",
    ),
    (
        "crates/refugium-words/src/variants.rs",
        "warned (funds-words)",
    ),
    ("crates/refugium-words/src/lib.rs", "core"),
    ("crates/refugium-words/Cargo.toml", "core"),
    ("crates/mr-gui/src/main.rs", "core"),
    ("crates/mr-gui/src/zero_free.rs", "core"),
    ("crates/mr-gui/src/child.rs", "core"),
    ("crates/mr-gui/src/protocol.rs", "core"),
    ("crates/mr-gui/src/diagnostics.rs", "core"),
    ("crates/mr-gui/src/clipboard.rs", "core"),
    ("crates/mr-gui/src/launcher.rs", "core"),
    ("crates/mr-gui/src/args.rs", "core"),
    ("crates/mr-gui/src/test_hooks.rs", "core"),
    ("crates/mr-gui/src/kit_readback/model.rs", "core"),
    ("crates/mr-gui/src/save_load.rs", "warned (secret)"),
    ("crates/mr-gui/src/create_round.rs", "warned (secret)"),
    ("crates/mr-gui/src/round_fields.rs", "warned (secret)"),
    (
        "crates/mr-gui/src/restore_round/public_scan.rs",
        "warned (secret)",
    ),
    ("crates/mr-gui/src/shell.rs", "warned (glue)"),
    ("crates/mr-gui/build.rs", "core"),
    ("crates/mr-gui/Cargo.toml", "core"),
    ("crates/mr-gui/tests/all.rs", "core"),
    ("crates/mr-gui/examples/shot.rs", "core"),
    (CORE_FILE, "core"),
    ("crates/refugium-node/src/lib.rs", "core"),
    ("studio-base.toml", "core"),
    ("Cargo.toml", "core"),
    ("Cargo.lock", "core"),
    ("third_party/x/lib.rs", "core"),
    ("fuzz/x.rs", "core"),
    ("ci/run.sh", "core"),
    ("scripts/studio-zone-check.sh", "core"),
    (".github/workflows/ci.yml", "core"),
    ("flake.nix", "core"),
    ("design/x.md", "core"),
    ("README.md", "core"),
    (".studio/overrides.json", "not code"),
];

fn rev(root: &Path, r: &str) -> Option<String> {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "-q", "--verify", r])
        .output()
        .unwrap();
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

fn refs(root: &Path) -> String {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["for-each-ref", "--format=%(refname) %(objectname)"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// What `zone` prints for every path of `ZONE_ROWS`.
fn zone_of_rows(root: &Path) -> String {
    let mut args = vec!["zone"];
    args.extend(ZONE_ROWS.iter().map(|r| r.0));
    let o = mr(root, false, &args);
    assert!(o.status.success(), "{o:?}");
    String::from_utf8(o.stdout).unwrap()
}

fn zone_line(root: &Path, path: &str) -> String {
    let o = mr(root, false, &["zone", path]);
    assert!(o.status.success(), "{o:?}");
    String::from_utf8(o.stdout).unwrap().trim_end().to_owned()
}

/// `mr-studio` refuses with this one line and exit 1.
fn says_no(root: &Path, args: &[&str], line: &str) {
    let o = mr(root, false, args);
    assert_eq!(o.status.code(), Some(1), "{args:?}: {o:?}");
    assert_eq!(o.stdout, b"", "{args:?}: {o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        format!("{line}\n"),
        "{args:?}"
    );
}

/// The skin's files as they are now, for `zones::findings`.
fn skin(p: &Project) -> zones::Files {
    fn walk(d: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let f = e.path();
            if f.is_dir() {
                walk(&f, root, out);
            } else {
                let rel = f.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&f).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(&p.root().join("crates/mr-gui-ui/ui"), p.root(), &mut files);
    zones::Files {
        manifest: p.manifest().clone(),
        files,
    }
}

/// What `zones::findings` returns for one changed file.
fn planted(p: &Project, file: &str, f: impl FnOnce(&str) -> String) -> Vec<(String, String)> {
    let path = format!("crates/mr-gui-ui/ui/{file}");
    let before = skin(p);
    let mut after = before.clone();
    let was = String::from_utf8(before.files[&path].clone()).unwrap();
    let now = f(&was);
    assert_ne!(was, now, "the plant changed nothing");
    after.files.insert(path, now.into_bytes());
    zones::findings(&before, &after)
        .into_iter()
        .map(|f| (f.path, f.kind.to_owned()))
        .collect()
}

#[test]
fn zone_of_every_path_matches_the_table() {
    let p = project("z-table");
    let want: String = ZONE_ROWS
        .iter()
        .map(|(path, zone)| format!("{path}: {zone}\n"))
        .collect();
    assert_eq!(zone_of_rows(p.root()), want);

    let one =
        |file: &str, kind: &str| vec![(format!("crates/mr-gui-ui/ui/{file}"), kind.to_owned())];
    // C1, the Route list.
    assert_eq!(
        planted(&p, "bridge.slint", |t| swap(
            t,
            "enum Route {",
            "enum Route { zz-new,"
        )),
        one("bridge.slint", "route")
    );
    // C2, a bridge declaration, and a struct a bridge names.
    assert_eq!(
        planted(&p, "bridge.slint", |t| swap(
            t,
            "global ShellBridge {",
            "global ShellBridge { callback zz();"
        )),
        one("bridge.slint", "bridge")
    );
    assert_eq!(
        planted(&p, "bridge.slint", |t| format!(
            "{t}\nexport struct ZzUnused {{ a: int }}\n"
        )),
        vec![]
    );
    // C3, a use of a bridge member.
    assert_eq!(
        planted(&p, "shell.slint", |t| format!(
            "{t}\ncomponent Zz {{ property <int> x: NodeBridge.zz-member; }}\n"
        )),
        one("shell.slint", "bridge")
    );
    // C4, the router.
    assert_eq!(
        planted(&p, "shell.slint", |t| format!(
            "{t}\ncomponent Zz {{ property <bool> x: root.mode == Route.wallet; }}\n"
        )),
        one("shell.slint", "router")
    );
    // A first argument of navigate, and a comment, are not findings.
    assert_eq!(
        planted(&p, "shell.slint", |t| format!(
            "{t}\n// NodeBridge.zz Route.wallet\ncomponent Zz {{ clicked => {{ ShellBridge.navigate(Route.wallet); }} }}\n"
        )),
        vec![]
    );
    // C5, words in a funds file; not in another file.
    let words = |t: &str| format!("{t}\ncomponent Zz {{ Text {{ text: \"Zz words\"; }} }}\n");
    assert_eq!(
        planted(&p, "round/send.slint", words),
        one("round/send.slint", "funds-words")
    );
    assert_eq!(planted(&p, "shell.slint", words), vec![]);
    assert_eq!(
        zone_line(p.root(), "crates/mr-gui-ui/ui/shell.slint"),
        "crates/mr-gui-ui/ui/shell.slint: free"
    );
}

#[test]
fn manifest_from_base_not_tree() {
    let p = project("z-tree");
    let before = zone_of_rows(p.root());
    let t = swap(
        &p.read("studio-base.toml").unwrap(),
        "\"crates/refugium-view\" = \"core\"",
        "\"crates/refugium-view\" = \"free\"",
    );
    std::fs::write(p.path("studio-base.toml"), t).unwrap();
    assert_eq!(zone_of_rows(p.root()), before, "edited in the tree");
    git(p.root(), &["commit", "-qam", "by plain git"]);
    assert_eq!(zone_of_rows(p.root()), before, "committed on the branch");
    let o = std::process::Command::new(p.path("scripts/studio-zone-check.sh"))
        .current_dir(p.root())
        .args([
            "check",
            "--base",
            "refs/studio-base/studio-z-tree",
            "--head",
            "HEAD",
        ])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(
        String::from_utf8_lossy(&o.stdout)
            .contains("CORE studio-base.toml: changed, and Studio never changes the core"),
        "{o:?}"
    );
}

/// A source repository to make projects from, and a projects folder of its own.
fn source_repo(name: &str) -> PathBuf {
    let p = project(&format!("{name}-src"));
    let root = p.root().to_path_buf();
    git(&root, &["config", "user.name", "t"]);
    git(&root, &["config", "user.email", "t@example.invalid"]);
    git(&root, &["add", "-A", "--", "studio/library/index.json"]);
    git(&root, &["commit", "-qm", "library"]);
    let projects = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("projects-{name}"));
    let _ = std::fs::remove_dir_all(&projects);
    // The projects `mr-studio` makes from this source are in a folder of its own.
    let own = format!("own-studio-{name}-src");
    let _ = std::fs::remove_dir_all(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(own));
    // SAFETY: nextest runs each test in a process of its own.
    unsafe { std::env::set_var("STUDIO_PROJECTS", &projects) };
    root
}

/// Change one file and commit it; the new commit.
fn commit_file(root: &Path, file: &str, text: &str) -> String {
    std::fs::write(root.join(file), text).unwrap();
    git(root, &["add", "--", file]);
    git(root, &["commit", "-qm", file]);
    rev(root, "HEAD").unwrap()
}

fn made(src: &Path, name: &str) -> Project {
    studio_engine::projects::open_or_make(src, name).unwrap().0
}

fn open_again(src: &Path, name: &str) -> Option<String> {
    studio_engine::projects::open_or_make(src, name).unwrap().1
}

/// `rw-studio-project-name-reused`: a second projects folder asks for a name
/// whose branch is checked out in the first.
#[test]
fn a_branch_open_in_another_projects_folder_is_not_opened() {
    let src = source_repo("reused");
    let first = made(&src, "a");
    let head = rev(first.root(), "HEAD");
    let held = first.root().canonicalize().unwrap();
    let other = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("projects-reused-other");
    let _ = std::fs::remove_dir_all(&other);
    // SAFETY: nextest runs each test in a process of its own.
    unsafe { std::env::set_var("STUDIO_PROJECTS", &other) };
    let refused = || {
        let Err(e) = studio_engine::projects::open_or_make(&src, "a") else {
            panic!("opened a branch that is checked out in {}", held.display());
        };
        assert_eq!(
            e.0,
            format!(
                "The project “a” is open in another projects folder: {}. Nothing was changed.",
                held.display()
            )
        );
    };
    refused();
    assert!(!other.join("a").exists());
    // A second checkout of the branch, as the earlier fault left it.
    let second = other.join("a");
    let second_text = second.to_string_lossy().into_owned();
    git(
        &src,
        &[
            "worktree",
            "add",
            "-f",
            "-q",
            &second_text,
            "studio/project/a",
        ],
    );
    refused();
    assert_eq!(rev(first.root(), "HEAD"), head);
}

#[test]
fn base_ref_is_set_when_a_project_is_made() {
    let src = source_repo("made");
    let head = rev(&src, "HEAD").unwrap();
    let (p, said) = studio_engine::projects::open_or_make(&src, "trial").unwrap();
    assert_eq!(said.as_deref(), Some("Made the project “trial”."));
    assert_eq!(rev(&src, "refs/studio-base/trial"), Some(head.clone()));
    assert_eq!(p.base(), Some(head.as_str()));
    assert!(rev(&src, "refs/studio/trial/Original").is_some());
}

#[test]
fn a_version_named_base_does_not_move_the_base() {
    let src = source_repo("named");
    let p = made(&src, "trial");
    let base = p.base().map(str::to_owned);
    let zones = zone_of_rows(p.root());
    std::fs::write(p.path("crates/refugium-words/src/shell.rs"), "// mine\n").unwrap();
    let o = mr(p.root(), false, &["save", "base"]);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(rev(&src, "refs/studio-base/trial"), base);
    let q = Project::open(p.root()).unwrap();
    assert_eq!(q.base().map(str::to_owned), base);
    assert_eq!(zone_of_rows(p.root()), zones);
    let names: Vec<String> = versions::list(&q)
        .unwrap()
        .into_iter()
        .map(|v| v.name)
        .collect();
    assert!(names.contains(&"base".to_owned()), "{names:?}");
}

#[test]
fn base_ref_moves_to_the_source_head() {
    let src = source_repo("moves");
    let at = |n: &str| rev(&src, &format!("refs/studio-base/{n}"));
    let before = |n: &str| rev(&src, &format!("refs/studio-base-before/{n}"));
    let words = "crates/refugium-words/src/shell.rs";
    let first = rev(&src, "HEAD").unwrap();
    made(&src, "ff");
    let merge = made(&src, "merge");
    let clash = made(&src, "clash");
    let plain = made(&src, "plain");
    std::fs::write(
        merge.path("crates/refugium-words/src/wizard.rs"),
        "// mine\n",
    )
    .unwrap();
    versions::save(&merge, "v1").unwrap();
    std::fs::write(clash.path(words), "// mine\n").unwrap();
    versions::save(&clash, "v1").unwrap();
    let head = commit_file(&src, words, "// the source's\n");

    // Fast-forward.
    assert_eq!(
        open_again(&src, "ff").as_deref(),
        Some("The project now has the newest source.")
    );
    assert_eq!(at("ff"), Some(head.clone()));
    assert_eq!(before("ff"), Some(first.clone()));

    // A merge: the source head, not the project's.
    assert_eq!(
        open_again(&src, "merge").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    assert_eq!(at("merge"), Some(head.clone()));
    assert_ne!(rev(merge.root(), "HEAD"), Some(head.clone()));
    assert_eq!(before("merge"), Some(first.clone()));

    // A failed merge.
    assert_eq!(open_again(&src, "clash").as_deref(), Some(STAYS));
    assert_eq!(at("clash"), Some(first.clone()));
    assert_eq!(before("clash"), None);

    // Merged by plain git, then opened.
    git(plain.root(), &["merge", "-q", &head]);
    assert_eq!(open_again(&src, "plain"), None);
    assert_eq!(at("plain"), Some(head.clone()));
    assert_eq!(before("plain"), Some(first.clone()));

    // The source at a commit older than the base.
    git(&src, &["checkout", "-q", "--detach", &first]);
    assert_eq!(open_again(&src, "plain"), None);
    assert_eq!(at("plain"), Some(head.clone()));
    git(&src, &["checkout", "-q", "-"]);

    // No base ref, and the source is already in: the ref is made, and the
    // former base is Original.
    let original = rev(&src, "refs/studio/plain/Original").unwrap();
    git(&src, &["update-ref", "-d", "refs/studio-base/plain"]);
    git(&src, &["update-ref", "-d", "refs/studio-base-before/plain"]);
    assert_eq!(open_again(&src, "plain"), None);
    assert_eq!(at("plain"), Some(head));
    assert_eq!(before("plain"), Some(original));
}

#[test]
fn project_added_again_keeps_its_base() {
    let src = source_repo("again");
    let was = std::fs::read_to_string(src.join(CORE_FILE)).unwrap();
    let p = made(&src, "again");
    let base = p.base().map(str::to_owned);
    std::fs::write(p.path(CORE_FILE), format!("{was}// mine\n")).unwrap();
    versions::save(&p, "v1").unwrap();
    let dir = p.root().to_string_lossy().into_owned();
    git(&src, &["worktree", "remove", "--force", &dir]);
    commit_file(&src, CORE_FILE, &format!("{was}// the source's\n"));
    assert_eq!(open_again(&src, "again").as_deref(), Some(STAYS));
    assert_eq!(rev(&src, "refs/studio-base/again"), base);
    let o = std::process::Command::new(p.path("scripts/studio-zone-check.sh"))
        .current_dir(p.root())
        .args([
            "check",
            "--base",
            "refs/studio-base/again",
            "--head",
            "HEAD",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&o.stdout).contains(&format!("CORE {CORE_FILE}: changed")),
        "{o:?}"
    );
    std::fs::write(src.join(CORE_FILE), &was).unwrap();
    std::fs::write(src.join("crates/refugium-view/src/zz.rs"), "// new\n").unwrap();
    git(&src, &["add", "--", "crates/refugium-view/src"]);
    git(&src, &["commit", "-qm", "can merge"]);
    let head = rev(&src, "HEAD");
    assert_eq!(
        open_again(&src, "again").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    assert_eq!(rev(&src, "refs/studio-base/again"), head);
}

#[test]
fn two_names_with_one_slug_are_refused() {
    let src = source_repo("slug");
    for (first, second) in [("my-app", "my_app"), ("trial", "Trial")] {
        let p = made(&src, first);
        let before = refs(&src);
        says_no(
            &src,
            &["open", second],
            &format!(
                "The name “{second}” is too close to the project “{first}”. \
                 Choose another name. Nothing was made."
            ),
        );
        assert_eq!(refs(&src), before);
        assert!(!p.root().with_file_name(second).exists());
        // In the folder that holds it: `mr` here has a projects folder of its
        // own, and another folder may not open the branch.
        open_again(&src, first);
    }
}

#[test]
fn pre_p0_project_uses_original_as_base() {
    let p = project_with(
        "prep0",
        Base {
            base_ref: false,
            manifest: false,
        },
    );
    assert_eq!(p.base().map(str::to_owned), rev(p.root(), "HEAD"));
    says_no(p.root(), &["zone", CORE_FILE], OLD_SOURCE);
    assert_eq!(rev(p.root(), "refs/studio-base/studio-prep0"), None);
    std::fs::copy(repo().join("studio-base.toml"), p.path("studio-base.toml")).unwrap();
    says_no(p.root(), &["zone", CORE_FILE], OLD_SOURCE);
    git(p.root(), &["add", "--", "studio-base.toml"]);
    git(p.root(), &["commit", "-qm", "a manifest, later"]);
    says_no(p.root(), &["zone", CORE_FILE], OLD_SOURCE);
}

#[test]
fn non_git_project_reads_manifest_from_disk() {
    let p = project("nongit");
    std::fs::remove_dir_all(p.path(".git")).unwrap();
    assert_eq!(zone_line(p.root(), CORE_FILE), format!("{CORE_FILE}: core"));
    let t = swap(
        &p.read("studio-base.toml").unwrap(),
        "\"crates/refugium-view\" = \"core\"",
        "\"crates/refugium-view\" = \"free\"",
    );
    std::fs::write(p.path("studio-base.toml"), t).unwrap();
    assert_eq!(zone_line(p.root(), CORE_FILE), format!("{CORE_FILE}: free"));
}

#[test]
fn zone_verb_lines() {
    let p = project("z-verb");
    let o = mr(
        p.root(),
        false,
        &[
            "zone",
            "./crates/mr-gui-ui/ui/start.slint",
            "crates//refugium-view/src/lib.rs",
            "crates/mr-gui-ui/ui/../../refugium-view/src/lib.rs",
            "crates/mr-gui/src/shell.rs",
            ".studio/overrides.json",
        ],
    );
    assert!(o.status.success(), "{o:?}");
    // The third path leaves `crates/mr-gui-ui`: it is `crates/refugium-view`.
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "crates/mr-gui-ui/ui/start.slint: free\n\
         crates/refugium-view/src/lib.rs: core\n\
         crates/refugium-view/src/lib.rs: core\n\
         crates/mr-gui/src/shell.rs: warned (glue)\n\
         .studio/overrides.json: not code\n"
    );
    for path in ["../x", "/etc/passwd"] {
        says_no(
            p.root(),
            &["zone", path],
            &format!("{path} is not a file of this project."),
        );
    }
}

const BUILD_LINE: &str = "build = [\"cargo\", \"build\", \"--release\", \"--locked\", \"-p\", \"mr-gui\", \"--bin\", \"mr-gui\"]";

/// A build command that only fails, saying which manifest named it.
fn failing_build(t: &str, from: &str, who: &str) -> String {
    swap(
        t,
        from,
        &format!("build = [\"sh\", \"-c\", \"echo 'error: {who} build' >&2; exit 1\"]"),
    )
}

/// A project whose base names one build command and whose branch another;
/// what `build` of a saved version says.
fn build_with_a_changed_copy(src: &Path, name: &str) -> String {
    let p = made(src, name);
    let start = rev(p.root(), "HEAD");
    let t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
    let from = t.lines().find(|l| l.starts_with("build = ")).unwrap();
    commit_file(
        p.root(),
        "studio-base.toml",
        &failing_build(&t, from, "copy"),
    );
    versions::save(&p, "v1").unwrap();
    // A committed manifest is a change to the core: nothing is built.
    let o = mr(p.root(), false, &["build", "v1"]);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "Not built: the zone check failed.\nCORE studio-base.toml: changed, and Studio never changes the core\n"
    );
    // Changed in the folder alone, it is not in the version, and the build
    // command is still the base's.
    git(
        p.root(),
        &["reset", "-q", "--hard", start.as_deref().unwrap()],
    );
    std::fs::write(
        p.root().join("studio-base.toml"),
        failing_build(&t, from, "copy"),
    )
    .unwrap();
    versions::save(&p, "v2").unwrap();
    let o = mr(p.root(), false, &["build", "v2"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A source whose committed manifest names the failing "base" build.
fn source_with_a_failing_build(name: &str) -> PathBuf {
    let src = source_repo(name);
    let t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
    commit_file(
        &src,
        "studio-base.toml",
        &failing_build(&t, BUILD_LINE, "base"),
    );
    src
}

#[test]
fn build_copy_reads_the_manifest_of_the_project_it_is_built_from() {
    let src = source_with_a_failing_build("copy");
    let said = build_with_a_changed_copy(&src, "trial");
    assert!(said.contains("error: base build"), "{said}");
}

#[test]
fn no_base_never_reads_the_working_tree() {
    // A plain checkout with neither ref.
    let p = project("nobase");
    git(
        p.root(),
        &["update-ref", "-d", "refs/studio-base/studio-nobase"],
    );
    let before = refs(p.root());
    says_no(p.root(), &["zone", CORE_FILE], NOT_A_PROJECT);
    says_no(p.root(), &["save", "v1"], NOT_A_PROJECT);
    assert_eq!(refs(p.root()), before);

    // A source whose working tree holds a changed manifest.
    let src = source_with_a_failing_build("tree");
    let t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
    let t = swap(
        &t,
        "\"crates/refugium-view\" = \"core\"",
        "\"crates/refugium-view\" = \"free\"",
    );
    std::fs::write(src.join("studio-base.toml"), t).unwrap();
    let q = made(&src, "fresh");
    assert_eq!(zone_line(q.root(), CORE_FILE), format!("{CORE_FILE}: core"));

    // A build whose copy holds a changed manifest.
    let said = build_with_a_changed_copy(&src, "trial");
    assert!(said.contains("error: base build"), "{said}");
}

#[test]
fn build_copy_builds_with_the_command_of_the_projects_base() {
    // The base names a build command that is nobody else's; it says where it ran.
    let p = s7_project("s67-base-build");
    let p = rebase_manifest(&p, |m| {
        swap(
            &m,
            STUB_BUILD,
            "build = [\"sh\", \"-c\", 'echo \"error: the base command in ${PWD##*/}\" >&2; exit 1']",
        )
    });
    ran(&p, &["save", "v1"]);
    let o = mr(p.root(), false, &["build", "v1"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(
        said.contains("error: the base command in .build-studio-s67-base-build"),
        "{said}"
    );
}

#[test]
fn a_project_is_never_the_source() {
    let src = source_repo("selfsrc");
    let p = made(&src, "trial");
    let base = rev(&src, "refs/studio-base/trial");
    commit_file(p.root(), "crates/refugium-view/src/lib.rs", "// mine\n");
    let refused = |source: &Path, real: &Path| {
        let e = studio_engine::projects::open_or_make(source, "trial").unwrap_err();
        assert_eq!(
            e.0,
            format!(
                "{} holds a Studio project’s work, so it cannot be the wallet source",
                real.canonicalize().unwrap().display()
            )
        );
        assert_eq!(rev(&src, "refs/studio-base/trial"), base);
    };
    // `open` run with the project itself for its source.
    refused(p.root(), p.root());
    // With the copy a version is built in.
    let copy = p.root().with_file_name(".build-trial");
    let c = copy.to_string_lossy().into_owned();
    git(p.root(), &["worktree", "add", "-q", "--detach", &c, "HEAD"]);
    refused(&copy, &copy);
    // With the project reached through a symlink, on no branch.
    git(p.root(), &["checkout", "-q", "--detach"]);
    let link = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("link-selfsrc");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(p.root(), &link).unwrap();
    refused(&link, p.root());
}

#[test]
fn build_over_a_copy_of_older_source() {
    let src = source_with_a_failing_build("stale");
    let p = made(&src, "trial");
    versions::save(&p, "v1").unwrap();
    // The copy an earlier build left, from before the skin was where it is.
    let copy = p.root().with_file_name(".build-trial");
    let c = copy.to_string_lossy().into_owned();
    git(p.root(), &["worktree", "add", "-q", "--detach", &c, "HEAD"]);
    git(&copy, &["rm", "-q", "-r", "crates/mr-gui-ui/ui"]);
    git(&copy, &["commit", "-qm", "older layout"]);
    let o = mr(p.root(), false, &["build", "v1"]);
    let said = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(said.contains("error: base build"), "{said}");
}

#[test]
fn the_base_ref_wins_over_original() {
    let src = source_repo("wins");
    let p = made(&src, "trial");
    std::fs::write(p.path("crates/refugium-words/src/wizard.rs"), "// mine\n").unwrap();
    versions::save(&p, "v1").unwrap();
    let head = commit_file(
        &src,
        "crates/refugium-words/src/shell.rs",
        "// the source's\n",
    );
    open_again(&src, "trial");
    // A merge leaves Original where it was: the two now differ.
    assert_ne!(rev(&src, "refs/studio/trial/Original"), Some(head.clone()));
    let q = Project::open(p.root()).unwrap();
    assert_eq!(q.base(), Some(head.as_str()));
}

// ----------------------------------------------- the Warned and Core places (S3)

const SEND: &str = "crates/mr-gui-ui/ui/round/send.slint";
/// The line after the `OVERRIDE:` lines of an edit nobody said they made.
const BY_NOBODY: &str = "Written by: not known, counts as an agent. A person has to confirm this reason before the design can be handed over.";
const HOW: &str = "To make it anyway, run it again with --override \"WHY\" (the reason is kept and shown for review).";
const BLANK: &str = "Not made: an override needs a reason. Say why after --override.\n";

/// Exit code and stdout of `mr-studio`, with the clock at `NOW`.
fn cli(p: &Project, args: &[&str]) -> (Option<i32>, String) {
    let o = mr(p.root(), false, args);
    (o.status.code(), String::from_utf8(o.stdout).unwrap())
}

/// The same, for an edit that must be made.
fn ran(p: &Project, args: &[&str]) -> String {
    let o = mr(p.root(), false, args);
    assert_eq!(o.status.code(), Some(0), "{args:?}: {o:?}");
    String::from_utf8(o.stdout).unwrap()
}

fn records(p: &Project) -> Vec<serde_json::Value> {
    std::fs::read_to_string(p.path(".studio/overrides.json"))
        .ok()
        .map(|s| serde_json::from_str(&s).unwrap())
        .unwrap_or_default()
}

fn field<'a>(r: &'a serde_json::Value, k: &str) -> &'a str {
    r[k].as_str().unwrap_or_else(|| panic!("no {k} in {r}"))
}

/// A short text written in the skin's `file`, that reads as a warning or not.
fn slint_words(p: &Project, file: &str, warning: bool) -> (String, String) {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::find_words(&t, &ix, "")
        .into_iter()
        .filter(|i| i.id.starts_with(&format!("{file}:")) && !i.program && i.values.is_empty())
        .find(|i| {
            (8..40).contains(&i.words.chars().count())
                && !i.words.contains(['"', '{', '\\', '\n'])
                && studio_engine::flags::warns(&i.words) == warning
        })
        .map(|i| (i.id, i.words))
        .unwrap_or_else(|| panic!("no such words in {file}"))
}

fn label(old: &str, new: &str) -> String {
    format!("Changed “{old}” to “{new}”")
}

fn overrides_file(p: &Project) -> Option<Vec<u8>> {
    std::fs::read(p.path(".studio/overrides.json")).ok()
}

#[test]
fn warned_edit_without_reason_is_not_made() {
    let p = project("warn-no");
    let (id, old) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    let (code, out) = cli(&p, &["text", &id, "Plain words"]);
    assert_eq!(
        out,
        format!(
            "Not made: “{}” changes words on a funds screen.\n{HOW}\n",
            label(&old, "Plain words")
        )
    );
    assert_eq!(code, Some(3));
    assert!(before == bytes(&p), "something was written");
    assert_eq!(overrides_file(&p), None);
    // Nothing but `--override` gives a reason: no variable of the environment.
    let o = studio()
        .args(["text", &id, "Plain words", "--project"])
        .arg(p.root())
        .envs(
            [
                "STUDIO_OVERRIDE",
                "STUDIO_REASON",
                "STUDIO_OVERRIDE_REASON",
                "OVERRIDE",
            ]
            .map(|k| (k, "because")),
        )
        .env("STUDIO_NO_RUST_CHECK", "1")
        .env_remove("STUDIO_PROJECT")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    assert!(before == bytes(&p), "something was written");
}

#[test]
fn warned_edit_with_reason_is_recorded() {
    let p = project("warn-yes");
    let (id, old) = slint_words(&p, SEND, false);
    let out = ran(&p, &["text", &id, "Plain words", "--override", "because"]);
    assert!(out.starts_with(&label(&old, "Plain words")), "{out}");
    assert!(
        out.ends_with(&format!(
            "\n  OVERRIDE: words on a funds screen ({SEND}): because\n{BY_NOBODY}\n"
        )),
        "{out}"
    );
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    let text = std::fs::read_to_string(p.path(".studio/overrides.json")).unwrap();
    let at: Vec<usize> = [
        "id", "path", "kind", "address", "edit", "reason", "via", "at", "after", "act", "log",
    ]
    .iter()
    .map(|k| {
        text.find(&format!("\"{k}\":"))
            .unwrap_or_else(|| panic!("no {k}"))
    })
    .collect();
    assert!(at.is_sorted(), "fields out of order:\n{text}");
    let r = &r[0];
    assert_eq!(field(r, "id"), "o-1");
    assert_eq!(field(r, "path"), SEND);
    assert_eq!(field(r, "kind"), "funds-words");
    assert_eq!(field(r, "edit"), label(&old, "Plain words"));
    assert_eq!(field(r, "reason"), "because");
    assert_eq!(field(r, "via"), "cli");
    assert_eq!(field(r, "at"), NOW);
    assert!(field(r, "address").starts_with("round/send.slint#"), "{r}");
    // `after` is what the zone check reads at the head: it names no
    // `funds-words` finding left without a reason.
    let after = field(r, "after").to_owned();
    assert_eq!(after.len(), 64, "{after}");
    let check = || {
        git(p.root(), &["add", "-A", "--", "crates", ".studio"]);
        git(p.root(), &["commit", "-qm", "head", "--allow-empty"]);
        let o = std::process::Command::new(p.path("scripts/studio-zone-check.sh"))
            .current_dir(p.root())
            .args(["check", "--base", "refs/studio-base/studio-warn-yes"])
            .args(["--head", "HEAD"])
            .output()
            .unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(out.contains("zone check: "), "{out}");
        out
    };
    let out = check();
    assert!(!out.contains("(funds-words)"), "{out}");
    let mut wrong = records(&p);
    wrong[0]["after"] = "0".repeat(64).into();
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string(&wrong).unwrap(),
    )
    .unwrap();
    assert!(
        check().contains("(funds-words)"),
        "the check does not read after"
    );

    // The record's address follows the part, and is empty once it is gone.
    const MINE: &str = "crates/mr-gui-ui/ui/yours/notes.slint";
    let p = plant_manifest("warn-address", |m| {
        m.replacen(
            "[[zone]]",
            &format!(
                "[[zone]]\nglob = \"{MINE}\"\nzone = \"warned\"\nkind = \"bridge\"\n\n[[zone]]"
            ),
            1,
        )
    });
    ran(&p, &["new-screen", "Notes", "--override", "because"]);
    let (id, _) = slint_words(&p, MINE, false);
    ran(&p, &["text", &id, "Plain words", "--override", "because"]);
    let address = field(records(&p).last().unwrap(), "address").to_owned();
    assert!(address.starts_with("yours/notes.slint#"), "{address}");
    ran(
        &p,
        &["add", &address, "body", "--before", "--override", "because"],
    );
    let r = records(&p);
    let moved = field(&r[r.len() - 2], "address").to_owned();
    assert_ne!(moved, address, "the address did not follow the part");
    assert!(moved.starts_with("yours/notes.slint#"), "{moved}");
    ran(&p, &["delete", &moved, "--override", "because"]);
    let n = records(&p).len();
    assert_eq!(field(&records(&p)[n - 3], "address"), "");
}

#[test]
fn override_with_blank_reason_is_refused() {
    let p = project("warn-blank");
    let (id, _) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    for reason in ["  ", "", "--style"] {
        let (code, out) = cli(&p, &["text", &id, "Plain words", "--override", reason]);
        assert_eq!(out, BLANK, "{reason:?}");
        assert_eq!(code, Some(3), "{reason:?}");
        assert!(before == bytes(&p), "{reason:?}: something was written");
    }
    // Nothing typed at all: `--override` is the last thing on the line.
    let o = studio()
        .args(["--project", p.root().to_str().unwrap()])
        .args(["text", &id, "Plain words", "--override"])
        .env("STUDIO_NO_RUST_CHECK", "1")
        .env_remove("STUDIO_PROJECT")
        .output()
        .unwrap();
    assert_eq!(
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap().as_str()
        ),
        (Some(3), BLANK)
    );
    assert!(before == bytes(&p));
}

#[test]
fn override_reason_rules() {
    let p = project("warn-reason");
    let (id, _) = slint_words(&p, SEND, false);
    let edit = |reason: &str| cli(&p, &["text", &id, "Plain words", "--override", reason]);
    let (code, out) = edit("  a\t\tb   c \n d  ");
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(field(&records(&p)[0], "reason"), "a b c d");
    ops::undo(&p).unwrap();
    for fits in [
        "x".repeat(500),
        "é".repeat(500),
        format!("{}\t\t  {}", "x".repeat(249), "y".repeat(250)),
    ] {
        let (code, out) = edit(&fits);
        assert_eq!(code, Some(0), "{out}");
        ops::undo(&p).unwrap();
    }
    let before = bytes(&p);
    for long in ["x".repeat(501), "é".repeat(501)] {
        let (code, out) = edit(&long);
        assert_eq!(out, "Not made: a reason is at most 500 characters.\n");
        assert_eq!(code, Some(3));
        assert!(before == bytes(&p));
    }
}

#[test]
fn override_without_finding_is_ignored() {
    let p = project("warn-free");
    let a = by_words(&p, START, "Where are you starting?");
    let plain = ran(&p, &["hide", &a]);
    ops::undo(&p).unwrap();
    for reason in ["x", " "] {
        assert_eq!(ran(&p, &["hide", &a, "--override", reason]), plain);
        assert_eq!(overrides_file(&p), None);
        ops::undo(&p).unwrap();
    }
    let json = ran(&p, &["hide", &a, "--json"]);
    ops::undo(&p).unwrap();
    assert_eq!(ran(&p, &["hide", &a, "--json", "--override", "x"]), json);
}

/// A warning written in a funds file or words file: two kinds at once.
fn funds_warning(p: &Project) -> (String, String, String) {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::find_words(&t, &ix, "")
        .into_iter()
        .filter(|i| {
            p.manifest().zone_of(i.id.rsplit_once(':').unwrap().0)
                == zones::Zone::Warned("funds-words")
                && i.values.is_empty()
        })
        .find(|i| {
            (8..60).contains(&i.words.chars().count())
                && !i.words.contains(['"', '{', '<', '\\', '\n'])
                && studio_engine::flags::warns(&i.words)
        })
        .map(|i| {
            let path = i.id.rsplit_once(':').unwrap().0.to_owned();
            (i.id, i.words, path)
        })
        .expect("a warning in a funds words file")
}

#[test]
fn several_findings_one_reason() {
    let p = project("warn-two");
    let (id, old, path) = funds_warning(&p);
    let before = bytes(&p);
    let (code, out) = cli(&p, &["text", &id, "ok"]);
    assert_eq!(code, Some(3), "{out}");
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            &*format!(
                "Not made: “{}” changes words on a funds screen.",
                label(&old, "ok")
            ),
            "It also changes the words of a warning the wallet shows.",
            HOW,
        ]
    );
    assert!(before == bytes(&p));
    let out = ran(&p, &["text", &id, "ok", "--override", "why not"]);
    assert!(
        out.ends_with(&format!(
            "\n  OVERRIDE: words on a funds screen ({path}): why not\n  OVERRIDE: the words of a warning the wallet shows ({path}): why not\n{BY_NOBODY}\n"
        )),
        "{out}"
    );
    // An original screen: the record, and no flag.
    assert!(!out.contains("FLAG"), "{out}");
    assert!(ops::flags(&p).is_empty(), "{:?}", ops::flags(&p));
    let r = records(&p);
    assert_eq!(r.len(), 2, "{r:?}");
    for k in ["edit", "reason", "via", "at"] {
        assert_eq!(field(&r[0], k), field(&r[1], k), "{k}");
    }
    assert_eq!(
        [field(&r[0], "kind"), field(&r[1], "kind")],
        ["funds-words", "warning-words"]
    );
    // What only the engine computes has no `after`.
    assert_eq!(field(&r[1], "after"), "");
}

#[test]
fn overrides_json_and_override_lines() {
    let p = project("warn-json");
    let (id, _) = slint_words(&p, SEND, false);
    let edit = |words: &str| {
        let out = ran(&p, &["text", &id, words, "--json", "--override", "r"]);
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    let o = edit("First words");
    assert_eq!(
        o["overrides"],
        serde_json::json!([{"path": SEND, "kind": "funds-words", "reason": "r"}])
    );
    edit("Second words");
    let ids = || {
        records(&p)
            .iter()
            .map(|r| field(r, "id").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(), ["o-1", "o-2"]);
    ops::undo(&p).unwrap();
    edit("Third words");
    assert_eq!(ids(), ["o-1", "o-3"]);
    // A saved version keeps its ids, also with no history left.
    versions::save(&p, "kept").unwrap();
    ops::undo(&p).unwrap();
    std::fs::remove_dir_all(p.path(".studio/undo")).unwrap();
    edit("Fourth words");
    assert_eq!(ids(), ["o-1", "o-4"]);
}

#[test]
fn warning_reworded_is_warned() {
    const WIZARD: &str = "crates/refugium-words/src/wizard.rs";
    let p = project("warn-reword");
    let src = p.read(WIZARD).unwrap();
    let at = src
        .find("\"overwrite failed; the SeedHammer")
        .expect("TICK_OVERWRITE_FAILED");
    let id = format!("{WIZARD}:{at}");
    let (code, out) = cli(&p, &["text", &id, "ok"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(
        out.starts_with("Not made: “")
            && out.contains("changes the words of a warning the wallet shows.\n"),
        "{out}"
    );
    assert_eq!(p.read(WIZARD).unwrap(), src);
    ran(&p, &["text", &id, "ok", "--override", "because"]);
    assert_ne!(p.read(WIZARD).unwrap(), src);
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "kind"), "warning-words");
    assert!(ops::flags(&p).is_empty());
}

/// A short warning the wallet's own screens say.
fn wallet_warning(p: &Project) -> String {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    ops::find_words(&t, &ix, "")
        .into_iter()
        .filter(|i| {
            i.id.starts_with("crates/mr-gui-ui/ui/") && !i.id.contains("/yours/") && !i.program
        })
        .find(|i| {
            (8..60).contains(&i.words.chars().count())
                && !i.words.contains(['"', '{', '\\', '\n'])
                && studio_engine::flags::warns(&i.words)
        })
        .map(|i| i.words)
        .expect("a warning on a screen of the wallet")
}

/// A screen of yours whose intro shows a warning of the wallet's.
fn mine_with_a_warning(name: &str) -> (Project, String, String) {
    let p = project(name);
    ran(&p, &["new-screen", "Notes"]);
    let file = "crates/mr-gui-ui/ui/yours/notes.slint";
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let intro = ops::find_words(&t, &ix, "")
        .into_iter()
        .find(|i| i.id.starts_with(&format!("{file}:")) && i.words.starts_with("Say here"))
        .expect("the intro");
    let warning = wallet_warning(&p);
    ran(&p, &["text", &intro.id, &warning]);
    (p, intro.id, warning)
}

#[test]
fn warning_words_on_your_screen_stays_a_flag() {
    let (p, id, _) = mine_with_a_warning("warn-mine-words");
    let out = ran(&p, &["text", &id, "ok"]);
    assert!(
        out.contains("  FLAG: A warning now reads differently"),
        "{out}"
    );
    assert!(!out.contains("OVERRIDE"), "{out}");
    assert_eq!(overrides_file(&p), None);
    assert_eq!(ops::flags(&p).len(), 1);
}

#[test]
fn warning_hidden_on_your_screen_stays_a_flag() {
    let (p, _, warning) = mine_with_a_warning("warn-mine-hide");
    let t = Tree::load(&p).unwrap();
    let e = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == "yours/notes.slint"
                && t.elems[e]
                    .binds
                    .iter()
                    .any(|b| t.text("yours/notes.slint", &b.value).contains(&warning))
        })
        .expect("the intro");
    let out = ran(&p, &["hide", &t.address(e)]);
    assert!(out.contains("  FLAG: "), "{out}");
    assert!(!out.contains("OVERRIDE"), "{out}");
    assert_eq!(overrides_file(&p), None);
    assert_eq!(ops::flags(&p)[0].kind, "warning-hidden");
}

#[test]
fn funds_words_of_a_shared_part_are_warned() {
    // A widget in no funds file, with words of its own, on a funds screen and
    // on a screen that shows no funds.
    const WIDGET: &str = "crates/mr-gui-ui/ui/shared_words.slint";
    let make = |name: &str, on: &str| {
        let p = project(name);
        std::fs::write(
            p.path(WIDGET),
            "export component SharedWords inherits Text { text: \"Shared words\"; }\n",
        )
        .unwrap();
        let file = p.ui(on);
        let was = std::fs::read_to_string(&file).unwrap();
        let t = Tree::load(&p).unwrap();
        // The first screen part written in the file.
        let e = (0..t.elems.len())
            .find(|&e| {
                t.elems[e].file == on
                    && t.elems[e].parent.is_none()
                    && !t.comps[t.elems[e].comp].is_global
            })
            .unwrap();
        let at = t.elems[e].body.start;
        let up = "../".repeat(on.matches('/').count());
        let new = format!(
            "import {{ SharedWords }} from \"{}shared_words.slint\";\n{}\nSharedWords {{ }}\n{}",
            if up.is_empty() { "./" } else { &up },
            &was[..at],
            &was[at..]
        );
        std::fs::write(&file, new).unwrap();
        git(p.root(), &["add", "-A", "--", "crates"]);
        commit_base(&p);
        let ids = found(&p, "Shared words", WIDGET);
        assert_eq!(ids.len(), 1, "{ids:?}");
        check::check_ui(&p, &BTreeMap::new()).unwrap();
        (p, ids[0].clone())
    };
    let (p, id) = make("warn-shared", "round/send.slint");
    let (code, out) = cli(&p, &["text", &id, "Other words"]);
    assert_eq!(
        out,
        format!(
            "Not made: “{}” changes words on a funds screen.\n{HOW}\n",
            label("Shared words", "Other words")
        )
    );
    assert_eq!(code, Some(3));
    ran(&p, &["text", &id, "Other words", "--override", "r"]);
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "path"), WIDGET);
    assert_eq!(field(&r[0], "kind"), "funds-words");

    let (p, id) = make("warn-shared-not", "start.slint");
    let out = ran(&p, &["text", &id, "Other words"]);
    assert!(!out.contains("OVERRIDE"), "{out}");
    assert_eq!(overrides_file(&p), None);
}

#[test]
fn undo_takes_the_override_record_away() {
    let p = project("warn-undo");
    let (id, _) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    ran(&p, &["text", &id, "Plain words", "--override", "r"]);
    let after = bytes(&p);
    assert_eq!(records(&p).len(), 1);
    ran(&p, &["undo"]);
    assert!(before == bytes(&p), "undo left something");
    assert_eq!(overrides_file(&p), None);
    ran(&p, &["redo"]);
    assert!(after == bytes(&p), "redo differs");
}

const CORE_WORDS: &str = "crates/refugium-view/src/p0_fixture.rs";

/// A project with a words file of its own in the core.
fn core_project(name: &str, src: &str) -> Project {
    let p = project(name);
    std::fs::write(p.path(CORE_WORDS), src).unwrap();
    p
}

fn order(p: &Project, folder: &str) -> String {
    std::fs::read_to_string(
        p.path("studio-exports/core")
            .join(folder)
            .join("core-order.md"),
    )
    .unwrap_or_else(|e| panic!("{folder}: {e}"))
}

fn core_refusal(p: &Project, what: &str, places: &str, folder: &str) -> String {
    // A label with quotes of its own is not quoted again.
    let said = if what.contains('“') {
        format!("{what}. This")
    } else {
        format!("“{what}”")
    };
    format!(
        "Not made: {said} would change the wallet's core ({places}). Studio never changes the core.\nA core work order for the wallet team is in {}.\n",
        p.root()
            .canonicalize()
            .unwrap()
            .join("studio-exports/core")
            .join(folder)
            .join("core-order.md")
            .display()
    )
}

const CORE_EXTRA: &str = "These words live in a core file. If the wallet shows them as words, moving them to crates/refugium-words lets Studio change them next time.";

fn core_order(p: &Project, name: &str, nnn: &str, what: &str, rest: &str) -> String {
    format!(
        "# Core work order {nnn}\n\nProject: studio-{name}\nSource: commit {}\nAsked in Studio: {what}\n{rest}\nWhy Studio did not make it: the places above are in the wallet's core. Studio never changes the core.\n\nFor the wallet team: decide whether to make this change, and make it in the wallet repository through its own review.\n",
        rev(p.root(), &format!("refs/studio-base/studio-{name}")).unwrap()
    )
}

#[test]
fn core_edit_writes_a_core_work_order() {
    let p = core_project(
        "core-one",
        "pub const P0_FIXTURE: &str = \"Fixture words of the core\";\n",
    );
    let ids = found(&p, "Fixture words of the core", CORE_WORDS);
    assert_eq!(ids.len(), 1, "{ids:?}");
    let before = bytes(&p);
    let what = label("Fixture words of the core", "New words");
    // With a reason too: no reason makes a core edit.
    for (args, folder, nnn) in [
        (&["text", &ids[0], "New words"][..], "2030-01-02-001", "001"),
        (
            &["text", &ids[0], "New words", "--override", "because"][..],
            "2030-01-02-002",
            "002",
        ),
    ] {
        let (code, out) = cli(&p, args);
        assert_eq!(
            out,
            core_refusal(&p, &what, &format!("{CORE_WORDS}:1"), folder)
        );
        assert_eq!(code, Some(2));
        assert_eq!(
            order(&p, folder),
            core_order(
                &p,
                "core-one",
                nnn,
                &what,
                &format!(
                    "In the core: {CORE_WORDS}:1 (refugium-view)\nWhat would change: “Fixture words of the core” → “New words”"
                )
            ) + CORE_EXTRA
                + "\n"
        );
        assert!(before == bytes(&p), "something was written");
    }
    assert!(journal::entries(&p).is_empty());
    assert_eq!(overrides_file(&p), None);
}

#[test]
fn core_order_numbering_and_text() {
    let p = core_project(
        "core-many",
        "pub const A: &str = \"Twice in the core\";\n\npub const B: &str = \"Twice in the core\";\n",
    );
    let mut ids = found(&p, "Twice in the core", CORE_WORDS);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 2, "{ids:?}");
    let what = format!("{} in 2 places", label("Twice in the core", "New words"));
    let ask = |folder: &str| {
        let (code, out) = cli(&p, &["text", &ids[1], "New words", "--everywhere"]);
        assert_eq!(
            out,
            core_refusal(&p, &what, &format!("{CORE_WORDS}:1 and 1 more"), folder)
        );
        assert_eq!(code, Some(2));
    };
    let dirs = p.path("studio-exports/core");
    ask("2030-01-02-001");
    let text = order(&p, "2030-01-02-001");
    assert!(
        text.contains(&format!(
            "\nIn the core: {CORE_WORDS}:1 (refugium-view)\nIn the core: {CORE_WORDS}:3 (refugium-view)\nWhat would change: “Twice in the core” → “New words”\n"
        )),
        "{text}"
    );
    ask("2030-01-02-002");
    std::fs::remove_dir_all(dirs.join("2030-01-02-002")).unwrap();
    std::fs::create_dir_all(dirs.join("2029-12-31-003")).unwrap();
    std::fs::create_dir_all(dirs.join("notes")).unwrap();
    ask("2030-01-02-004");
    std::fs::remove_dir_all(dirs.join("2029-12-31-003")).unwrap();
    ask("2030-01-02-005");
    std::fs::create_dir_all(dirs.join("2030-01-02-999")).unwrap();
    ask("2030-01-02-1000");

    // Not words: a screen file that is in the core.
    let p = plant_manifest("core-look", |m| {
        m.replacen(
            "[[zone]]",
            "[[zone]]\nglob = \"crates/mr-gui-ui/ui/start.slint\"\nzone = \"core\"\n\n[[zone]]",
            1,
        )
    });
    let a = by_words(&p, START, "Where are you starting?");
    let (code, out) = cli(&p, &["hide", &a]);
    assert_eq!(code, Some(2), "{out}");
    let text = order(&p, "2030-01-02-001");
    assert!(
        text.contains("\nWhat would change: see the edit\nWhy Studio did not make it:"),
        "{text}"
    );
    assert_eq!(
        text.matches("\nIn the core: crates/mr-gui-ui/ui/start.slint:")
            .count(),
        1,
        "{text}"
    );
    assert!(text.contains(" (mr-gui-ui)\n"), "{text}");
}

#[test]
fn free_and_core_places_make_nothing() {
    const FREE: &str = "crates/refugium-words/src/shell.rs";
    let words = "Cold keys stay on your signers and plates";
    let p = core_project(
        "core-mixed",
        &format!("pub const ALSO: &str = \"{words}\";\n"),
    );
    let id = found(&p, words, FREE)[0].clone();
    let before = bytes(&p);
    let (code, out) = cli(
        &p,
        &["text", &id, "New words", "--everywhere", "--override", "r"],
    );
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains(&format!("({CORE_WORDS}:1)")), "{out}");
    assert!(before == bytes(&p), "a free place was made");
    assert_eq!(
        std::fs::read_dir(p.path("studio-exports/core"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn help_names_override() {
    let o = studio().arg("--help").output().unwrap();
    let help = String::from_utf8(o.stdout).unwrap();
    let want = "Some edits change more than words and looks (the list of screens, the wallet program's own\n\
code, words on a funds screen). Studio makes them only with --override \"WHY\"; the reason is\n\
kept and shown for review. Studio never changes the wallet's core: it writes a core work order\n\
for the wallet team instead.\n\
Exit codes: 0 done, 1 any other error, 2 it would change the core,\n\
3 it needs a reason, a confirmation or a decision\n\
(--override \"WHY\"; for a build, confirm PATH --override \"WHY\").\n\
\nAn address looks like";
    assert!(help.contains(want), "{help}");
}

/// A screen's own address is its registry line: the part verbs refuse it.
#[test]
fn a_screen_of_yours_is_not_hidden_or_deleted_as_a_part() {
    let p = project("yours-whole");
    yours::new_screen(&p, "Alpha").unwrap();
    let t = Tree::load(&p).unwrap();
    let a = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.id == "your-alpha")
        .unwrap()
        .address;
    let before = bytes(&p);
    let e = yours::delete_part(&p, &a).unwrap_err().to_string();
    assert!(e.contains("This is the whole screen"), "{e}");
    let e = ops::hide(&p, &a).unwrap_err().to_string();
    assert!(e.contains("This is the whole screen"), "{e}");
    let spot = Spot {
        before: false,
        at: None,
        width: None,
    };
    let e = ops::insert_art(&p, &a, "calendar-shield-ink", spot)
        .unwrap_err()
        .to_string();
    assert!(e.contains("show on every screen"), "{e}");
    assert!(before == bytes(&p));
    // No reason gets past it: the refusal comes before any `--override`.
    let q = p.clone().with_override("because".into(), Via::Cli);
    let e = yours::delete_part(&q, &a).unwrap_err().to_string();
    assert!(e.contains("This is the whole screen"), "{e}");
    let e = ops::hide(&q, &a).unwrap_err().to_string();
    assert!(e.contains("This is the whole screen"), "{e}");
    let spot = Spot {
        before: false,
        at: None,
        width: None,
    };
    let e = ops::insert_art(&q, &a, "calendar-shield-ink", spot)
        .unwrap_err()
        .to_string();
    assert!(e.contains("show on every screen"), "{e}");
    assert!(before == bytes(&p));
    yours::delete_screen(&p, "your-alpha").unwrap();
}

/// A deleted screen's note does not move onto the screen after it.
#[test]
fn a_deleted_screens_note_goes_with_it() {
    let p = project("yours-note");
    for n in ["Alpha", "Beta", "Gamma"] {
        yours::new_screen(&p, n).unwrap();
    }
    let addr = |id: &str| {
        let t = Tree::load(&p).unwrap();
        screens::list(&p, &t)
            .unwrap()
            .into_iter()
            .find(|s| s.id == id)
            .unwrap()
            .address
    };
    ops::note(&p, &addr("your-beta"), "beta note").unwrap();
    ops::note(&p, &addr("your-gamma"), "gamma note").unwrap();
    yours::delete_screen(&p, "your-beta").unwrap();
    let notes: Vec<(String, String)> = ops::notes(&p)
        .into_iter()
        .map(|n| (n.address, n.text))
        .collect();
    assert_eq!(notes, [(addr("your-gamma"), "gamma note".to_owned())]);
}

/// The registry's host and `nav.slint` are read from `ui.yours_host`.
#[test]
fn the_registry_follows_a_moved_yours_host() {
    let p = project("moved-host");
    let root = p.root().to_path_buf();
    let ui = root.join("crates/mr-gui-ui/ui");
    std::fs::create_dir_all(ui.join("hosting")).unwrap();
    for f in ["host.slint", "nav.slint"] {
        std::fs::rename(ui.join("yours").join(f), ui.join("hosting").join(f)).unwrap();
    }
    for (f, from, to) in [
        (
            "shell.slint",
            "\"yours/host.slint\"",
            "\"hosting/host.slint\"",
        ),
        (
            "app.slint",
            "\"yours/host.slint\"",
            "\"hosting/host.slint\"",
        ),
    ] {
        let s = std::fs::read_to_string(ui.join(f)).unwrap();
        std::fs::write(ui.join(f), swap(&s, from, to)).unwrap();
    }
    let t = p.read("studio-base.toml").unwrap();
    let t = swap(
        &t,
        "yours_host = \"yours/host.slint\"",
        "yours_host = \"hosting/host.slint\"",
    );
    std::fs::write(root.join("studio-base.toml"), t).unwrap();
    git(&root, &["add", "-A", "--", "crates", "studio-base.toml"]);
    git(&root, &["commit", "-qm", "moved host"]);
    let dir = root.file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(&root, &["update-ref", &at, "HEAD"]);
    let p = Project::open(&root).unwrap();
    studio_engine::yours::new_screen(&p, "Backup check").unwrap();
    let file = std::fs::read_to_string(p.ui("yours/backup-check.slint")).unwrap();
    assert!(file.contains("from \"../hosting/nav.slint\";"), "{file}");
    let node = format!("{START}#StartScreen/node-button");
    ops::wire(&p, &node, "your-backup-check").unwrap();
    studio_engine::yours::rename_screen(&p, "your-backup-check", "Plate check").unwrap();
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    studio_engine::yours::delete_screen(&p, "your-plate-check").unwrap();
    check::check_ui(&p, &BTreeMap::new()).unwrap();
}

/// A press that reaches the wallet program through the skin's own callbacks,
/// functions and aliases is wallet work too; a press that stays in the skin is not.
#[test]
fn a_rewire_of_work_handed_on_is_warned() {
    const SHELL: &str = "shell.slint";
    const PRESS: &str = "clicked => { root.create-setup(); }";
    const HAND: &str = "create-setup => { SaveLoadBridge.start-create(); }";
    const DECL: &str = "callback create-setup();";
    let create = format!("{START}#StartScreen/create-button");
    type Plant = (&'static str, &'static str, &'static str);
    let through = |decl: &'static str| -> Vec<Plant> {
        vec![
            (START, PRESS, "clicked => { root.one(); }"),
            (START, DECL, decl),
        ]
    };
    let cases: [(&str, Vec<Plant>, bool); 10] = [
        ("one", vec![], true),
        (
            "two",
            through(
                "callback create-setup();\n    callback one();\n    one => { root.create-setup(); }",
            ),
            true,
        ),
        (
            "function",
            through("callback create-setup();\n    function one() { root.create-setup(); }"),
            true,
        ),
        (
            "alias",
            through(
                "callback create-setup();\n    callback one <=> cb.pressed;\n    cb := Rectangle { callback pressed(); pressed => { root.create-setup(); } }",
            ),
            true,
        ),
        (
            "if",
            vec![(
                START,
                PRESS,
                "clicked => { if (true) { root.create-setup(); } }",
            )],
            true,
        ),
        (
            "write",
            vec![(
                SHELL,
                HAND,
                "create-setup => { SaveLoadBridge.save-to = \"\"; }",
            )],
            true,
        ),
        (
            "window",
            vec![(SHELL, HAND, "create-setup => { root.switch-profile(); }")],
            true,
        ),
        ("nothing", vec![(SHELL, HAND, "create-setup => { }")], false),
        (
            "navigate",
            vec![(
                SHELL,
                HAND,
                "create-setup => { ShellBridge.navigate(Route.tour); }",
            )],
            false,
        ),
        (
            "local",
            vec![
                (START, PRESS, "clicked => { root.seen-it = true; }"),
                (
                    START,
                    DECL,
                    "callback create-setup();\n    property <bool> seen-it;",
                ),
            ],
            false,
        ),
    ];
    for (name, plants, asks) in cases {
        let p = project(&format!("handed-{name}"));
        for (file, from, to) in plants {
            let s = std::fs::read_to_string(p.ui(file)).unwrap();
            assert!(s.contains(from), "{name}: {from}");
            std::fs::write(p.ui(file), s.replacen(from, to, 1)).unwrap();
        }
        check::check_ui(&p, &BTreeMap::new()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (code, out) = cli(&p, &["wire", &create, "dashboard"]);
        assert_eq!(code, Some(if asks { 3 } else { 0 }), "{name}: {out}");
        if asks {
            let says = "changes what the screens and the wallet program pass to each other.\n";
            assert!(out.contains(says), "{name}: {out}");
            // Once the reason is given the work is gone: the next move is free.
            ran(&p, &["wire", &create, "dashboard", "--override", "because"]);
            ran(&p, &["wire", &create, "tour"]);
            assert_eq!(records(&p).len(), 1, "{name}");
        }
    }
}

/// A part that cannot be taken out is hidden by its own values, and what those
/// values read stays in the source.
#[test]
fn a_hide_by_value_keeps_every_bridge_token() {
    for (i, a) in HIDDEN_BY_VALUE.iter().enumerate() {
        let p = project(&format!("by-value-{i}"));
        // A hidden wallet button asks (the spec 7.4).
        let p = p.with_override("because".into(), Via::Cli);
        let before = bytes(&p);
        let o = round(&p, a, |p| ops::hide(p, a));
        // A button that stands in a warning's box takes its looks with it.
        let asked = |k: &str| matches!(k, "bridge" | "warning-look");
        assert!(o.overrides.iter().all(|f| asked(&f.kind)), "{a}: {o:?}");
        ops::hide(&p, a).unwrap();
        let o = ops::show(&p, a).unwrap();
        assert!(o.overrides.is_empty(), "{a}: {o:?}");
        let ui = |b: BTreeMap<PathBuf, Vec<u8>>| -> Vec<_> {
            b.into_iter()
                .filter(|(f, _)| f.extension().is_some_and(|e| e == "slint"))
                .collect()
        };
        assert!(
            ui(before) == ui(bytes(&p)),
            "{a}: show did not give back every byte"
        );
    }
}
const HIDDEN_BY_VALUE: [&str; 3] = [
    "round/overview.slint#OverviewBody/7.4",
    "round/create.slint#SittingGuide/4.2",
    "dashboard/refuge-label.slint#RefugeLabel/3.4.0",
];

/// The wallet's typing guards come with a field: on a screen of yours they are
/// no wallet data. Every other bridge member is, and so is a guard elsewhere.
#[test]
fn a_typing_guard_on_a_screen_of_yours_is_no_wallet_data() {
    let p = project("yours-guard");
    yours::new_screen(&p, "Backup check").unwrap();
    let with = |call: &'static str| {
        move |s: &str| {
            format!("{s}\ncomponent Planted {{ callback edited; edited => {{ {call}; }} }}\n")
        }
    };
    let mine = "yours/backup-check.slint";
    let asked = |f: &str| vec![(format!("crates/mr-gui-ui/ui/{f}"), "bridge".to_owned())];
    for g in &p.manifest().funds.guard_callbacks {
        let call: &'static str = format!("RoundBridge.{g}(self.text)").leak();
        assert_eq!(planted(&p, mine, with(call)), [], "{call}");
        assert_eq!(planted(&p, START, with(call)), asked(START), "{call}");
    }
    for call in [
        "SendBridge.guard(self.text)",
        "RoundBridge.guard-x(self.text)",
        "SendBridge.broadcast()",
    ] {
        assert_eq!(planted(&p, mine, with(call)), asked(mine), "{call}");
    }
}

/// Any new look of a warning on a screen of the wallet is a change of the
/// warning: there is no whole list of the looks that take one away.
#[test]
fn a_new_look_of_a_warning_asks_for_a_reason() {
    let p = project("look-warning");
    let t = Tree::load(&p).unwrap();
    let warning = by_value(&p, "round/overview.slint", "OverviewBridge.addendum-line");
    let plain = by_words(&p, START, "Where are you starting?");
    assert!(ops::hide_flag(&t, t.find(&warning).unwrap(), &[], &[]).is_some());
    let before = bytes(&p);
    let looks: [&[&str]; 5] = [
        &["--color", "#00000000"],
        &["--color", "#ffffff"],
        &["--size", "6"],
        &["--weight", "100"],
        &["--align", "right"],
    ];
    for look in looks {
        let args = |a: &str, more: &[&str]| -> Vec<String> {
            let all = ["style", a, "--everywhere"];
            (all.iter().chain(look).chain(more))
                .map(|s| (*s).to_owned())
                .collect()
        };
        let run = |v: Vec<String>| cli(&p, &v.iter().map(String::as_str).collect::<Vec<_>>());
        let (code, out) = run(args(&warning, &[]));
        assert_eq!(code, Some(3), "{look:?}: {out}");
        assert!(
            out.contains(
                "changes how a warning the wallet shows looks, or whether it is in sight.\n"
            ),
            "{out}"
        );
        assert!(before == bytes(&p), "{look:?}");
        let (code, out) = run(args(&plain, &[]));
        assert_eq!(code, Some(0), "{look:?}: {out}");
        assert!(!out.contains("OVERRIDE"), "{out}");
        ran(&p, &["undo"]);
        let (code, out) = run(args(&warning, &["--override", "because"]));
        assert_eq!(code, Some(0), "{look:?}: {out}");
        let r = records(&p);
        assert_eq!(r.len(), 1);
        assert_eq!(field(&r[0], "kind"), "warning-look");
        ran(&p, &["undo"]);
    }
    // Showing a warning again takes the hide's record, not the look's.
    ran(
        &p,
        &[
            "style",
            &warning,
            "--everywhere",
            "--size",
            "6",
            "--override",
            "small",
        ],
    );
    ran(&p, &["hide", &warning, "--override", "gone"]);
    assert_eq!(records(&p).len(), 2);
    ran(&p, &["show", &warning]);
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(field(&r[0], "reason"), "small");
    // A shared part that says a warning somewhere.
    let p = project("look-shared");
    let look = NewStyle {
        color: Some("#00000000".into()),
        ..NewStyle::default()
    };
    ops::set_style(&p, "widgets.slint#Heading", &look, true).unwrap_err();
    assert_eq!(p.refusal(), Some(3));
}

/// A picture on top of a warning can take it away too; a background covers nothing.
#[test]
fn a_picture_over_a_warning_asks_for_a_reason() {
    let p = project("look-art");
    let t = Tree::load(&p).unwrap();
    let art = "icon-scan";
    // A plain area of the wallet that says a warning, and one that says none.
    let area = |warns: bool| {
        (0..t.elems.len())
            .filter(|&e| t.elems[e].type_name == "Rectangle" && t.elems[e].children.len() > 1)
            .filter(|&e| {
                !t.elems[e].file.starts_with("shell") && !t.elems[e].file.starts_with("app")
            })
            .find(|&e| {
                studio_engine::flags::warns_where_used(&t, e, &[]) == warns
                    && t.base(t.elems[e].children[0]) == "Rectangle"
            })
            .map(|e| (t.address(e), t.address(t.elems[e].children[0])))
            .unwrap()
    };
    let (_, on) = area(true);
    let spot = Spot::default();
    ops::insert_art(&p, &on, art, spot).unwrap_err();
    assert_eq!(p.refusal(), Some(3), "over");
    let o = ops::set_background(&p, &on, art).unwrap();
    assert!(o.overrides.is_empty(), "behind: {o:?}");
    let back = o.address.unwrap();
    let o = ops::replace_art(&p, &back, "icon-plates").unwrap();
    assert!(o.overrides.is_empty(), "behind: {o:?}");
    ops::undo(&p).unwrap();
    ops::undo(&p).unwrap();
    let (_, off) = area(false);
    let o = ops::insert_art(&p, &off, art, spot).unwrap();
    assert!(o.overrides.is_empty(), "{o:?}");
    // That reason holds for the picture; without it a move or a new size asks too.
    let yes = project("look-art-yes").with_override("because".into(), Via::Cli);
    let o = ops::insert_art(&yes, &on, art, spot).unwrap();
    assert_eq!(o.overrides[0].kind, "warning-hidden");
    let put = o.address.unwrap();
    let no = Project::open(yes.root()).unwrap();
    let wide = NewArt {
        width: Some(900.0),
        ..NewArt::default()
    };
    let o = ops::edit_art(&no, &put, &wide).unwrap();
    assert!(o.overrides.is_empty(), "{o:?}");
    ops::undo(&no).unwrap();
    // A record with no reason said holds for nothing.
    let kept = no.read(".studio/overrides.json").unwrap();
    let none = kept.replace("\"because\"", "\"\"");
    assert_ne!(kept, none);
    std::fs::write(no.path(".studio/overrides.json"), none).unwrap();
    ops::edit_art(&no, &put, &wide).unwrap_err();
    assert_eq!(no.refusal(), Some(3), "no reason");
    std::fs::remove_file(no.path(".studio/overrides.json")).unwrap();
    for a in [
        NewArt {
            width: Some(900.0),
            ..NewArt::default()
        },
        NewArt {
            by: Some((5.0, 5.0)),
            ..NewArt::default()
        },
    ] {
        ops::edit_art(&no, &put, &a).unwrap_err();
        assert_eq!(no.refusal(), Some(3), "{a:?}");
    }
    ops::replace_art(&no, &put, "icon-plates").unwrap_err();
    assert_eq!(no.refusal(), Some(3), "replace");
    ops::remove_art(&no, &put).unwrap();
}

/// A reason is what a reader sees: unseen characters are taken out, and what is
/// left needs a letter or a digit.
#[test]
fn a_reason_nobody_can_read_is_none() {
    let p = project("reason-seen");
    let warning = by_value(&p, "round/overview.slint", "OverviewBridge.addendum-line");
    let before = bytes(&p);
    for no in [
        "\u{200b}",
        "\u{202e}\u{feff}",
        "\u{3164}",
        "\u{1b}[",
        "...",
        "\u{2800}",
        "\u{e34}",
        "\u{24de}\u{24da}",
    ] {
        let (code, out) = cli(&p, &["hide", &warning, "--override", no]);
        assert_eq!(code, Some(3), "{no:?}: {out}");
        assert_eq!(
            out, "Not made: an override needs a reason. Say why after --override.\n",
            "{no:?}"
        );
        assert!(before == bytes(&p), "{no:?}");
    }
    let sly = "so\u{1b}[2K\u{1b}[1A \u{202e}\tit\u{200b} fits é 1";
    let out = ran(&p, &["hide", &warning, "--override", sly]);
    assert!(
        !out.contains('\u{1b}') && !out.contains('\u{202e}'),
        "{out:?}"
    );
    assert_eq!(field(&records(&p)[0], "reason"), "so[2K[1A it fits é 1");
}

/// A piece's own copy is part of the edit it is made for, and so is what the
/// copy was given a reason for.
#[test]
fn a_reason_taken_for_a_copy_is_in_the_edits_outcome() {
    let p = plant_manifest("copy-said", |m| {
        let glob = "crates/mr-gui-ui/ui/yours/backup-check.slint";
        let zone = format!("[[zone]]\nglob = \"{glob}\"\nzone = \"warned\"\nkind = \"bridge\"\n\n");
        m.replacen("[[zone]]", &format!("{zone}[[zone]]"), 1)
    });
    let p = Project::open(p.root()).unwrap();
    let p = p.with_override("because".into(), Via::Cli);
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let label = in_comp(
        &Tree::load(&p).unwrap(),
        "GuardedField",
        "text",
        "root.label",
    );
    let chain = vec![MINE.to_owned(), field, label.clone()];
    let look = NewStyle {
        size: Some(17.0),
        ..NewStyle::default()
    };
    let before = records(&p).len();
    let o = own::here(&p, &chain, Aim::Look(&label), |p, h| {
        ops::set_style(p, &h.address(&label), &look, false)
    })
    .unwrap();
    assert!(!o.overrides.is_empty());
    assert_eq!(o.overrides.len(), records(&p).len() - before, "{o:?}");
}

#[test]
fn funds_words_of_a_shared_field_placeholder_are_warned() {
    // A field in no funds file that shows on a funds screen.
    const WIDGET: &str = "crates/mr-gui-ui/ui/shared_field.slint";
    let p = project("warn-shared-field");
    std::fs::write(
        p.path(WIDGET),
        "import { LineEdit } from \"std-widgets.slint\";\nexport component SharedField inherits Rectangle {\n    LineEdit { }\n}\n",
    )
    .unwrap();
    let file = p.ui("round/send.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let t = Tree::load(&p).unwrap();
    let e = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == "round/send.slint"
                && t.elems[e].parent.is_none()
                && !t.comps[t.elems[e].comp].is_global
        })
        .unwrap();
    let at = t.elems[e].body.start;
    let new = format!(
        "import {{ SharedField }} from \"../shared_field.slint\";\n{}\nSharedField {{ }}\n{}",
        &was[..at],
        &was[at..]
    );
    std::fs::write(&file, new).unwrap();
    git(p.root(), &["add", "-A", "--", "crates"]);
    commit_base(&p);
    check::check_ui(&p, &BTreeMap::new()).unwrap();
    let before = bytes(&p);
    let (code, out) = cli(
        &p,
        &["placeholder", "shared_field.slint#SharedField/0", "Find"],
    );
    assert_eq!(
        out,
        format!(
            "Not made: “Added the placeholder “Find”” changes words on a funds screen.\n{HOW}\n"
        )
    );
    assert_eq!(code, Some(3));
    assert!(before == bytes(&p), "something was written");
}

#[test]
fn words_in_the_apps_frame_are_funds_words() {
    // The rail shows on every screen, funds screens among them.
    const RAIL: &str = "crates/mr-gui-ui/ui/rail.slint";
    let p = project("warn-frame");
    let ids = found(&p, "Signers", RAIL);
    assert!(!ids.is_empty());
    let before = bytes(&p);
    let (code, out) = cli(&p, &["text", &ids[0], "Keys"]);
    assert_eq!(
        out,
        format!(
            "Not made: “{}” changes words on a funds screen.\n{HOW}\n",
            label("Signers", "Keys")
        )
    );
    assert_eq!(code, Some(3));
    assert!(before == bytes(&p), "something was written");
}

/// A project with one screen of yours, and that screen's registry line.
fn registry_line(name: &str) -> (Project, String) {
    let p = project(name);
    yours::new_screen(&p, "Alpha").unwrap();
    let t = Tree::load(&p).unwrap();
    let a = screens::list(&p, &t)
        .unwrap()
        .into_iter()
        .find(|s| s.id == "your-alpha")
        .unwrap()
        .address;
    (p, a)
}

/// The command is refused with this sentence, and nothing is written.
fn refused_with(p: &Project, args: &[&str], says: &str) {
    let before = bytes(p);
    let o = mr(p.root(), false, args);
    assert_eq!(o.status.code(), Some(1), "{args:?}: {o:?}");
    assert_eq!(
        String::from_utf8(o.stderr).unwrap(),
        format!("{says}\n"),
        "{args:?}"
    );
    assert!(before == bytes(p), "{args:?}: something was written");
}

#[test]
fn a_registry_line_takes_no_style() {
    let (p, a) = registry_line("reg-style");
    let says = "This is the whole screen. Change the style of a part on it instead.";
    refused_with(&p, &["style", &a, "--size", "20"], says);
    refused_with(
        &p,
        &["style", &a, "--color", "#00000000", "--everywhere"],
        says,
    );
    refused_with(
        &p,
        &["style", &a, "--size", "20", "--override", "because"],
        says,
    );
}

#[test]
fn a_registry_line_takes_no_words() {
    let (p, a) = registry_line("reg-words");
    refused_with(
        &p,
        &["text", &a, "Hi"],
        "This text has changed since it was read. Pick it again.",
    );
    refused_with(
        &p,
        &["placeholder", &a, "Hi"],
        "This is not an input field, so it has no placeholder.",
    );
}

#[test]
fn a_registry_line_takes_no_wire() {
    let (p, a) = registry_line("reg-wire");
    refused_with(
        &p,
        &["wire", &a, "dashboard"],
        "This isn't a button. Pick the button itself.",
    );
}

#[test]
fn a_registry_line_takes_no_insert() {
    let (p, a) = registry_line("reg-insert");
    let says = "There it would show on every screen. Put it beside a part of this screen instead.";
    refused_with(&p, &["art-in", &a, "icon-scan"], says);
    refused_with(&p, &["background", &a, "icon-scan"], says);
    refused_with(
        &p,
        &["background", &a, "icon-scan", "--override", "because"],
        says,
    );
    let beside = "This part is not in a row or a column, so nothing can go before or after it. Put the piece inside it instead.";
    refused_with(&p, &["add", &a, "field"], beside);
    refused_with(&p, &["add", &a, "field", "--before"], beside);
    refused_with(
        &p,
        &["add", &a, "field", "--inside"],
        "There is no room inside this part. Put the piece before or after it.",
    );
}

#[test]
fn a_registry_line_takes_no_copy() {
    let (p, a) = registry_line("reg-copy");
    refused_with(
        &p,
        &["copy-screen", &a],
        &format!("There is no screen “{a}”."),
    );
}

const EVERY_SCREEN: &str =
    "There it would show on every screen. Put it beside a part of this screen instead.";

/// The `.slint` files that differ between two states of a project.
fn slint_changed(a: &BTreeMap<PathBuf, Vec<u8>>, b: &BTreeMap<PathBuf, Vec<u8>>) -> Vec<String> {
    let all: std::collections::BTreeSet<&PathBuf> = a.keys().chain(b.keys()).collect();
    all.into_iter()
        .filter(|f| f.extension().is_some_and(|x| x == "slint") && a.get(*f) != b.get(*f))
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_background_on_a_part_of_your_screen_never_reaches_every_screen() {
    let p = project("yours-back-leak");
    let refused = |p: &Project, what: &str, a: &str| {
        let before = bytes(p);
        let r = ops::set_background(p, a, "icon-scan");
        assert_eq!(
            r.map(|o| o.message).map_err(|e| e.0),
            Err(EVERY_SCREEN.into()),
            "{what}"
        );
        assert!(before == bytes(p), "{what}: changed");
    };
    // A copy of a dialog whose root is a layout, and one that is a Modal.
    for (id, kind) in [
        ("restore/public-kit-viewer", "layout"),
        ("dialog/save-dialog", "modal"),
    ] {
        copy::copy_screen(&p, id, &format!("Copied {kind}"), None).unwrap();
        let t = Tree::load(&p).unwrap();
        let c = (t.comps.iter())
            .find(|c| c.file == format!("yours/copied-{kind}.slint"))
            .unwrap();
        refused(&p, id, &t.address(c.root));
    }
}

#[test]
fn a_background_behind_your_screens_own_contents_stays_on_that_screen() {
    let p = project("yours-back-own");
    let unedited = diagnostics(&p);
    copy::copy_screen(&p, "start", "Front", None).unwrap();
    yours::new_screen_from(&p, "Question", yours::Start::Dialog).unwrap();
    yours::new_screen(&p, "Other").unwrap();
    // A part behind which a picture can go: on a screen that is an area, and
    // in a panel.
    for (file, words) in [
        ("yours/front.slint", "Where are you starting?"),
        ("yours/question.slint", "A question for the holder"),
    ] {
        let a = by_words(&p, file, words);
        let before = bytes(&p);
        let o = ops::set_background(&p, &a, "icon-scan").unwrap();
        assert!(o.overrides.is_empty(), "{o:?}");
        let name = file.strip_prefix("yours/").unwrap();
        assert_eq!(slint_changed(&before, &bytes(&p)), [name], "{words}");
        let after = bytes(&p);
        ops::undo(&p).unwrap();
        assert!(slint_changed(&before, &bytes(&p)).is_empty());
        ops::redo(&p).unwrap();
        assert!(slint_changed(&after, &bytes(&p)).is_empty());
    }
    assert_eq!(diagnostics(&p), unedited);
    let has = |file: &str| {
        let text = std::fs::read_to_string(p.ui(file)).unwrap();
        text.contains("studio-back-") && text.contains("studio-art/icon-scan.svg")
    };
    yours::rename_screen(&p, "your-question", "Asked").unwrap();
    assert!(has("yours/asked.slint"));
    copy::copy_screen(&p, "your-asked", "Asked again", None).unwrap();
    assert!(has("yours/asked-again.slint"));
    assert_eq!(diagnostics(&p), unedited);
    let before = bytes(&p);
    yours::delete_screen(&p, "your-asked").unwrap();
    assert!(!p.ui("yours/asked.slint").exists());
    assert_eq!(
        slint_changed(&before, &bytes(&p)),
        ["asked.slint", "host.slint"]
    );
    assert!(has("yours/asked-again.slint") && has("yours/front.slint"));
}

#[test]
fn a_background_on_a_roundpage_screen_stays_on_that_screen() {
    let p = project("yours-back-page");
    let unedited = diagnostics(&p);
    let own = |p: &Project, a: &str, name: &str| {
        let before = bytes(p);
        let o =
            ops::set_background(p, a, "icon-scan").unwrap_or_else(|e| panic!("{name}: {}", e.0));
        assert!(o.overrides.is_empty(), "{o:?}");
        assert_eq!(slint_changed(&before, &bytes(p)), [name], "{name}");
        let after = bytes(p);
        ops::undo(p).unwrap();
        assert!(slint_changed(&before, &bytes(p)).is_empty(), "{name}");
        ops::redo(p).unwrap();
        assert!(slint_changed(&after, &bytes(p)).is_empty(), "{name}");
    };
    for (start, words) in [
        (yours::Start::Blank, "Blank"),
        (yours::Start::Step, "Step"),
        (yours::Start::Dialog, "Dialog"),
        (yours::Start::Form, "Form"),
        (yours::Start::Notice, "Notice"),
    ] {
        let name = format!("Plain {words}");
        yours::new_screen_from(&p, &name, start).unwrap();
        let file = format!("plain-{}.slint", words.to_lowercase());
        // The title: a part in no panel.
        own(&p, &by_words(&p, &format!("yours/{file}"), &name), &file);
    }
    // A copy whose root is a page.
    copy::copy_screen(&p, "node", "Copied page", None).unwrap();
    let t = Tree::load(&p).unwrap();
    let c = (t.comps.iter())
        .find(|c| c.file == "yours/copied-page.slint")
        .unwrap();
    assert_eq!(t.elems[c.root].type_name, "RoundPage");
    let a = t.address(c.root);
    own(&p, &a, "copied-page.slint");
    assert_eq!(diagnostics(&p), unedited);
    let has = |file: &str| {
        let text = std::fs::read_to_string(p.ui(file)).unwrap();
        text.contains("studio-back-") && text.contains("studio-art/icon-scan.svg")
    };
    yours::rename_screen(&p, "your-plain-blank", "Renamed").unwrap();
    assert!(has("yours/renamed.slint"));
    copy::copy_screen(&p, "your-renamed", "Renamed again", None).unwrap();
    assert!(has("yours/renamed-again.slint"));
    assert_eq!(diagnostics(&p), unedited);
    yours::delete_screen(&p, "your-renamed").unwrap();
    assert!(!p.ui("yours/renamed.slint").exists());
    assert!(has("yours/renamed-again.slint") && has("yours/plain-step.slint"));
}

/// A page of the wallet's own is not a screen of yours: its title is
/// answered as before.
#[test]
fn a_background_on_a_wallet_page_is_answered_as_before() {
    let p = project("wallet-back-page");
    let t = Tree::load(&p).unwrap();
    let c = t.comps.iter().find(|c| c.name == "SettingsPage").unwrap();
    let before = bytes(&p);
    let r = ops::set_background(&p, &t.address(c.root), "icon-scan");
    assert_eq!(
        r.map(|o| o.message).map_err(|e| e.0),
        Err(
            "There it would show behind every screen. Choose a part of this screen instead.".into()
        )
    );
    assert!(before == bytes(&p), "something was written");
}

#[test]
fn the_advice_at_a_registry_line_can_be_followed() {
    let p = project("yours-advice");
    let unedited = diagnostics(&p);
    yours::new_screen(&p, "Mine").unwrap();
    yours::new_screen(&p, "Other").unwrap();
    let t = Tree::load(&p).unwrap();
    let line = (screens::list(&p, &t).unwrap().into_iter())
        .find(|s| s.id == "your-mine")
        .unwrap()
        .address;
    let e = ops::set_background(&p, &line, "icon-scan").unwrap_err();
    assert_eq!(e.0, EVERY_SCREEN);
    // "Put it beside a part of this screen instead."
    let part = by_words(&p, "yours/mine.slint", "Mine");
    let before = bytes(&p);
    ops::insert_art(
        &p,
        &part,
        "icon-scan",
        Spot {
            before: false,
            at: None,
            width: None,
        },
    )
    .unwrap();
    assert_eq!(slint_changed(&before, &bytes(&p)), ["mine.slint"]);
    assert_eq!(diagnostics(&p), unedited);
}

/// The look of a card's one plain text is no look of the warnings beside it.
#[test]
fn a_cards_title_takes_a_look_though_the_card_holds_a_warning() {
    let p = project("warn-look-card");
    ran(
        &p,
        &["style", "round/send.slint#SendPsbtCard", "--size", "20"],
    );
    assert!(records(&p).is_empty());
}

// ------------------------------------- hand edits, confirm, revert-path (S4)

const START_PATH: &str = "crates/mr-gui-ui/ui/start.slint";
const SAVE_LOAD: &str = "crates/mr-gui/src/save_load.rs";
const SHELL_WORDS: &str = "crates/refugium-words/src/shell.rs";

/// The program as a printed command names it, with `STUDIO_CLI` unset.
fn cmd_of(p: &Project) -> String {
    let bin = Path::new(env!("CARGO_BIN_EXE_mr-studio"))
        .canonicalize()
        .unwrap();
    format!(
        "'{}' --project '{}'",
        bin.with_file_name("mr-studio").display(),
        p.root().display()
    )
}

fn sha(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn made_json(p: &Project) -> BTreeMap<String, String> {
    std::fs::read_to_string(p.path(".studio/made.json"))
        .ok()
        .map(|s| serde_json::from_str(&s).unwrap())
        .unwrap_or_default()
}

fn made_of(p: &Project, path: &str) -> Option<String> {
    made_json(p).get(path).cloned()
}

fn now_of(p: &Project, path: &str) -> Option<String> {
    Some(sha(&std::fs::read(p.path(path)).unwrap()))
}

/// A plain write to a file, not through Studio: `add` at its end.
fn hand(p: &Project, path: &str, add: &str) {
    let mut s = p.read(path).unwrap();
    s.push_str(add);
    std::fs::write(p.path(path), s).unwrap();
}

/// A plain write to a file, not through Studio: `from` becomes `to`.
fn hand_at(p: &Project, path: &str, from: &str, to: &str) {
    let s = p.read(path).unwrap();
    assert!(s.contains(from), "{path}: no {from}");
    std::fs::write(p.path(path), s.replacen(from, to, 1)).unwrap();
}

/// Commit the project's files as they are and run the zone check on them.
fn zone_check(p: &Project) -> String {
    let base = p.base().unwrap().to_owned();
    git(p.root(), &["add", "-A", "--", "crates", "studio-base.toml"]);
    if p.path(".studio").exists() {
        git(p.root(), &["add", "-A", "--", ".studio"]);
    }
    git(p.root(), &["commit", "-qm", "head", "--allow-empty"]);
    let o = std::process::Command::new(p.path("scripts/studio-zone-check.sh"))
        .current_dir(p.root())
        .args(["check", "--base", &base, "--head", "HEAD"])
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("zone check: "), "{out}");
    out
}

/// The words Studio finds in the Rust file `file`, short and plain.
fn rust_words(p: &Project, file: &str) -> Vec<(String, String)> {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    let all = ops::find_words(&t, &ix, "");
    let text = p.read(file).unwrap();
    all.iter()
        .filter(|i| i.id.starts_with(&format!("{file}:")) && i.values.is_empty())
        .filter(|i| {
            (8..60).contains(&i.words.chars().count())
                && !i.words.contains(['"', '{', '\\', '\n'])
                && text.matches(&format!("\"{}\"", i.words)).count() == 1
        })
        .map(|i| (i.id.clone(), i.words.clone()))
        .collect()
}

fn not_made_earlier(p: &Project, path: &str) -> String {
    let cmd = cmd_of(p);
    format!(
        "Not made: {path} already has a change with no reason given.\n\
         To keep that change, run: {cmd} confirm {path} --override \"WHY\"\n\
         To put the file back as it is in the source, run: {cmd} revert-path {path}\n\
         Then make this edit again.\n"
    )
}

/// `mr-studio` refusing with exit 1: `line` on stderr and nothing else.
fn no(p: &Project, args: &[&str], line: &str) {
    let before = bytes(p);
    says_no(p.root(), args, line);
    assert!(before == bytes(p), "{args:?}: something was written");
}

/// The engine's findings and `after` values are the zone script's.
fn agree(p: &Project, case: &str, warned: &[(&str, &str)], core: &[&str]) {
    let standing = studio_engine::overrides::standing(p).unwrap();
    let engine: Vec<(String, String)> = (standing.unmet.iter())
        .map(|f| (f.path.clone(), f.kind.to_owned()))
        .collect();
    let out = zone_check(p);
    let mut script = vec![];
    let mut script_core = vec![];
    for l in out.lines() {
        if let Some(r) = l.strip_prefix("WARNED ") {
            let (path, r) = r.split_once(" (").unwrap();
            script.push((path.to_owned(), r.split_once(')').unwrap().0.to_owned()));
        } else if let Some(r) = l.strip_prefix("CORE ") {
            script_core.push(r.split_once(':').unwrap().0.to_owned());
        }
    }
    let sorted = |mut v: Vec<(String, String)>| {
        v.sort();
        v
    };
    let engine = sorted(engine);
    let expected = sorted(
        warned
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect(),
    );
    assert_eq!(engine, sorted(script), "{case}: {out}");
    assert_eq!(engine, expected, "{case}: {out}");
    assert_eq!(standing.core, script_core, "{case}: {out}");
    assert_eq!(standing.core, core, "{case}: {out}");
    // A record per finding, holding the engine's `after`, meets the script.
    let mut all = records(p);
    for (n, f) in standing.unmet.iter().enumerate() {
        all.push(serde_json::json!({
            "id": format!("o-{}", 90 + n), "path": f.path, "kind": f.kind, "address": "",
            "edit": "e", "reason": "why", "via": "cli", "at": NOW, "after": f.after,
        }));
    }
    if !standing.unmet.is_empty() {
        std::fs::create_dir_all(p.path(".studio")).unwrap();
        std::fs::write(
            p.path(".studio/overrides.json"),
            serde_json::to_string(&all).unwrap(),
        )
        .unwrap();
    }
    let out = zone_check(p);
    assert!(!out.contains("WARNED "), "{case}: {out}");
    if core.is_empty() && !all.iter().any(|r| field(r, "reason").trim().is_empty()) {
        assert!(out.contains("zone check: PASS"), "{case}: {out}");
    }
}

/// The project as its base holds it.
fn reset(p: &Project) {
    let base = p.base().unwrap().to_owned();
    git(p.root(), &["reset", "-q", "--hard", &base]);
    git(p.root(), &["clean", "-qfdx", "--", "crates", ".studio"]);
}

fn record_of(p: &Project, path: &str, kind: &str, reason: &str) {
    let after = (studio_engine::overrides::standing(p).unwrap().unmet.iter())
        .find(|f| f.path == path && f.kind == kind)
        .map(|f| f.after.clone())
        .unwrap_or_default();
    let mut all = records(p);
    all.push(serde_json::json!({
        "id": format!("o-{}", all.len() + 1), "path": path, "kind": kind, "address": "",
        "edit": "e", "reason": reason, "via": "cli", "at": NOW, "after": after,
    }));
    std::fs::create_dir_all(p.path(".studio")).unwrap();
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string(&all).unwrap(),
    )
    .unwrap();
}

#[test]
fn zone_engine_and_script_agree() {
    const BRIDGE: &str = "crates/mr-gui-ui/ui/bridge.slint";
    const APP_SHELL: &str = "crates/mr-gui-ui/ui/shell.slint";
    const THEME: &str = "crates/mr-gui-ui/ui/theme.slint";
    const AMOUNTS: &str = "crates/refugium-view/src/send/amounts.rs";
    const GLUE: &str = "crates/mr-gui/src/shell.rs";
    const WIZARD: &str = "crates/refugium-words/src/wizard.rs";
    const ZERO: &str = "crates/mr-gui/src/zero_free.rs";
    const YOURS: &str = "crates/mr-gui-ui/ui/yours/mine.slint";
    let p = project("s4-agree");
    // The art library is not part of the source here; in the real one it is.
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    let (_, words) = slint_words(&p, SEND, false);
    let literal = format!(": \"{words}\"");
    let hand_hash = |p: &Project| {
        let mut m = made_json(p);
        m.insert(SEND.into(), now_of(p, SEND).unwrap());
        std::fs::create_dir_all(p.path(".studio")).unwrap();
        std::fs::write(
            p.path(".studio/made.json"),
            serde_json::to_string(&m).unwrap(),
        )
        .unwrap();
    };
    let swap = |p: &Project, a: &str, b: &str| {
        hand_at(p, SEND, a, "P0Swap");
        hand_at(p, SEND, b, a);
        hand_at(p, SEND, "P0Swap", b);
    };
    let moved = |p: &Project| swap(p, "SendBridge.amount-edited(t)", "SendBridge.fee-edited(t)");
    let colour = |p: &Project| {
        const COLOURS: &str = "crates/mr-gui-ui/ui/palettes.slint";
        let s = p.read(COLOURS).unwrap();
        let at = s.find('#').unwrap();
        let mut s = s;
        s.replace_range(at + 1..at + 7, "123456");
        std::fs::write(p.path(COLOURS), s).unwrap();
    };

    // ST-1: a colour in a Free `.slint` file. The hand edit of a Free file is
    // a finding until its entry says Studio made it.
    colour(&p);
    let mut m = BTreeMap::new();
    let palettes = "crates/mr-gui-ui/ui/palettes.slint";
    m.insert(palettes.to_owned(), now_of(&p, palettes).unwrap());
    std::fs::create_dir_all(p.path(".studio")).unwrap();
    std::fs::write(
        p.path(".studio/made.json"),
        serde_json::to_string(&m).unwrap(),
    )
    .unwrap();
    agree(&p, "ST-1", &[], &[]);
    // ST-2, ST-3, ST-4, ST-5.
    reset(&p);
    hand(&p, AMOUNTS, "// changed\n");
    agree(&p, "ST-2", &[], &[AMOUNTS]);
    reset(&p);
    hand(&p, GLUE, "// changed\n");
    agree(&p, "ST-3", &[(GLUE, "glue")], &[]);
    reset(&p);
    hand(&p, GLUE, "// changed\n");
    record_of(&p, GLUE, "glue", "why");
    agree(&p, "ST-4", &[], &[]);
    reset(&p);
    hand(&p, GLUE, "// changed\n");
    record_of(&p, GLUE, "glue", "  ");
    agree(&p, "ST-5", &[(GLUE, "glue")], &[]);
    // ST-6 .. ST-8.
    reset(&p);
    hand_at(
        &p,
        BRIDGE,
        "global ShellBridge {",
        "global ShellBridge {\n    in property <bool> extra;",
    );
    agree(&p, "ST-6", &[(BRIDGE, "bridge"), (BRIDGE, "hand")], &[]);
    reset(&p);
    hand_at(&p, SEND, &literal, ": \"Other words\"");
    agree(&p, "ST-7", &[(SEND, "funds-words"), (SEND, "hand")], &[]);
    reset(&p);
    hand_at(
        &p,
        APP_SHELL,
        "root.route == Route.overview",
        "root.route == Route.receive",
    );
    agree(
        &p,
        "ST-8",
        &[(APP_SHELL, "router"), (APP_SHELL, "hand")],
        &[],
    );
    // ST-9: a record for a file that did not change.
    reset(&p);
    record_of(&p, GLUE, "glue", "why");
    agree(&p, "ST-9", &[], &[]);
    // ST-10.
    reset(&p);
    hand(&p, "studio-base.toml", "# changed\n");
    agree(&p, "ST-10", &[], &["studio-base.toml"]);
    // ST-12: a navigation in a handler.
    reset(&p);
    hand_at(
        &p,
        "crates/mr-gui-ui/ui/pages.slint",
        "ShellBridge.navigate(Route.restore)",
        "ShellBridge.navigate(Route.manual-page)",
    );
    agree(
        &p,
        "ST-12",
        &[("crates/mr-gui-ui/ui/pages.slint", "hand")],
        &[],
    );
    // ST-13.
    reset(&p);
    hand(&p, ZERO, "// changed\n");
    record_of(&p, ZERO, "glue", "why");
    agree(&p, "ST-13", &[], &[ZERO]);
    // ST-14 .. ST-18.
    reset(&p);
    moved(&p);
    agree(&p, "ST-14", &[(SEND, "hand")], &[]);
    reset(&p);
    hand_at(&p, WIZARD, "overwrite failed;", "the overwrite failed;");
    agree(&p, "ST-15", &[(WIZARD, "hand")], &[]);
    reset(&p);
    moved(&p);
    hand_hash(&p);
    agree(&p, "ST-16", &[], &[]);
    reset(&p);
    hand(&p, GLUE, "// changed\n");
    record_of(&p, GLUE, "glue", "why");
    hand(&p, GLUE, "// again\n");
    agree(&p, "ST-17", &[(GLUE, "glue")], &[]);
    reset(&p);
    moved(&p);
    hand_hash(&p);
    swap(
        &p,
        "SendBridge.pay-to-edited(t)",
        "SendBridge.sentence-edited(t)",
    );
    agree(&p, "ST-18", &[(SEND, "hand")], &[]);
    // ST-19, ST-20.
    reset(&p);
    hand_at(&p, SEND, &literal, ": \"Other words\"");
    record_of(&p, SEND, "funds-words", "why");
    record_of(&p, SEND, "hand", "why");
    agree(&p, "ST-19", &[], &[]);
    reset(&p);
    // The value at the base: that of the base's content as a finding against
    // a base that says something else.
    let was = p.base().unwrap().to_owned();
    let at_base = std::fs::read(p.path(SEND)).unwrap();
    hand_at(&p, SEND, &literal, ": \"Other words\"");
    git(p.root(), &["add", "-A", "--", "crates"]);
    git(p.root(), &["commit", "-qm", "other base"]);
    let base_ref = "refs/studio-base/studio-s4-agree";
    let kept = studio_engine::overrides::standing;
    git(p.root(), &["update-ref", base_ref, "HEAD"]);
    std::fs::write(p.path(SEND), at_base).unwrap();
    let old = (kept(&Project::open(p.root()).unwrap())
        .unwrap()
        .unmet
        .iter())
    .find(|f| f.path == SEND && f.kind == "funds-words")
    .map(|f| f.after.clone())
    .unwrap();
    git(p.root(), &["update-ref", base_ref, &was]);
    reset(&p);
    hand_at(&p, SEND, &literal, ": \"Other words\"");
    record_of(&p, SEND, "funds-words", "why");
    record_of(&p, SEND, "hand", "why");
    let mut stale = records(&p);
    stale[0]["after"] = old.into();
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string(&stale).unwrap(),
    )
    .unwrap();
    agree(&p, "ST-20", &[(SEND, "funds-words")], &[]);

    // ST-21: an `@image-url` argument, with an image in the base.
    reset(&p);
    let was = p.base().unwrap().to_owned();
    hand(
        &p,
        SEND,
        "component P0Art { Image { source: @image-url(\"../a.svg\"); } }\n",
    );
    git(p.root(), &["add", "-A", "--", "crates"]);
    git(p.root(), &["commit", "-qm", "art"]);
    git(
        p.root(),
        &["update-ref", "refs/studio-base/studio-s4-agree", "HEAD"],
    );
    let art = Project::open(p.root()).unwrap();
    hand_at(&art, SEND, "../a.svg", "../b.svg");
    agree(&art, "ST-21", &[(SEND, "hand")], &[]);
    git(
        p.root(),
        &["update-ref", "refs/studio-base/studio-s4-agree", &was],
    );

    // The plants of the zone script's own rows: C1 .. C5 and comments.
    let free = |case: &str, path: &str, plant: &dyn Fn(&Project), kinds: &[&str]| {
        reset(&p);
        plant(&p);
        let w: Vec<(&str, &str)> = (kinds.iter())
            .map(|k| (path, *k))
            .chain(std::iter::once((path, "hand")))
            .collect();
        agree(&p, case, &w, &[]);
    };
    let add = |path: &'static str, text: &'static str| move |p: &Project| hand(p, path, text);
    let at = |path: &'static str, from: &'static str, to: &'static str| {
        move |p: &Project| hand_at(p, path, from, to)
    };
    free(
        "c1 variant",
        BRIDGE,
        &at(BRIDGE, "enum Route {", "enum Route {\n    p0-extra,"),
        &["route"],
    );
    free(
        "c1 space",
        BRIDGE,
        &at(BRIDGE, "enum Route {", "enum   Route {"),
        &[],
    );
    free(
        "c2 struct not named",
        BRIDGE,
        &add(BRIDGE, "struct P0Loose { a: int }\n"),
        &[],
    );
    free(
        "c2 struct named",
        BRIDGE,
        &add(
            BRIDGE,
            "struct P0Named { a: int }\nglobal P0Bridge { in property <P0Named> n; }\n",
        ),
        &["bridge"],
    );
    free(
        "c3 token",
        THEME,
        &add(THEME, "// x\nP0 SendBridge.broadcast\n"),
        &["bridge"],
    );
    free(
        "c3 navigate",
        THEME,
        &add(THEME, "ShellBridge.navigate\n"),
        &[],
    );
    free(
        "c3 digit",
        THEME,
        &add(THEME, "BalanceBridge.balance-2\n"),
        &["bridge"],
    );
    free(
        "c4 first argument",
        THEME,
        &add(
            THEME,
            "navigate(Route.start) leave(Route.start) open(Route.start)\n",
        ),
        &[],
    );
    free(
        "c4 condition",
        THEME,
        &add(THEME, "x == Route.start\n"),
        &["router"],
    );
    free(
        "c5 exempt",
        SEND,
        &add(
            SEND,
            ";\nimport { P0 } from \"p0.slint\";\n@image-url(\"p0.svg\")\nYourScreens.open(\"p0\")\n",
        ),
        &[],
    );
    free(
        "c5 literal",
        SEND,
        &add(SEND, "x: \"p0 words\";\n"),
        &["funds-words"],
    );
    free(
        "c5 other file",
        THEME,
        &add(THEME, "x: \"p0 words\";\n"),
        &[],
    );
    free(
        "comments",
        THEME,
        &add(THEME, "// x == Route.start\n/* SendBridge.y */\n"),
        &[],
    );
    free(
        "comment in a string",
        SEND,
        &add(SEND, "x: \"// not a comment\";\n"),
        &["funds-words"],
    );
    // A Modal of yours may call the guard; no other screen may.
    for (case, path, text, bridge) in [
        ("c3 guard of yours", YOURS, "RoundBridge.guard(\n", false),
        ("c3 guard", SEND, "RoundBridge.guard(\n", true),
        ("c3 other guard", YOURS, "SendBridge.guard(\n", true),
        ("c3 longer guard", YOURS, "RoundBridge.guard-x(\n", true),
    ] {
        reset(&p);
        std::fs::create_dir_all(p.path(path).parent().unwrap()).unwrap();
        let was = std::fs::read_to_string(p.path(path)).unwrap_or_default();
        std::fs::write(p.path(path), was + text).unwrap();
        let mut w = vec![(path, "hand")];
        if bridge {
            w.insert(0, (path, "bridge"));
        }
        agree(&p, case, &w, &[]);
    }

    // The Vectors table: each input, its `after`, in both.
    const NEW: &str = "crates/mr-gui-ui/ui/p0-vector.slint";
    let vector = |case: &str,
                  path: &str,
                  kind: &str,
                  hash: &str,
                  plant: &dyn Fn(&Project),
                  kinds: &[&str]| {
        reset(&p);
        plant(&p);
        let s = studio_engine::overrides::standing(&p).unwrap();
        let got = (s.unmet.iter())
            .find(|f| f.path == path && f.kind == kind)
            .map(|f| f.after.clone());
        assert_eq!(got.as_deref(), Some(hash), "{case}: {:?}", s.unmet);
        let w: Vec<(&str, &str)> = kinds.iter().map(|k| (path, *k)).collect();
        agree(&p, case, &w, &[]);
    };
    let write = |path: &'static str, text: &'static str| {
        move |p: &Project| std::fs::write(p.path(path), text).unwrap()
    };
    vector(
        "no enum",
        BRIDGE,
        "route",
        "055539df4a0b804c58caf46c0cd2941af10d64c1395ddd8e50b5f55d945841e6",
        &at(BRIDGE, "enum Route {", "enum Other {"),
        &["route", "hand"],
    );
    vector(
        "c4 members",
        NEW,
        "router",
        "5852ba28839fb88b2bc1d050cde34efebbdd9c4d98b290088cb3feb23ab28004",
        &write(NEW, "a: Route.b; b: Route.a;\n"),
        &["router", "hand"],
    );
    vector(
        "bridge empty",
        APP_SHELL,
        "bridge",
        "643d5437104296e21d906ecb15b2c96ad278f20cfc4af53b12bb6069bd853726",
        &|p: &Project| std::fs::write(p.path(APP_SHELL), "export component P0 { }\n").unwrap(),
        &["bridge", "router", "hand"],
    );
    vector(
        "c5 literals",
        SEND,
        "funds-words",
        "91bd7b5d30b2d6b32212d31553dcaca2b9e172330cd6325f9476e3e0ac9028cd",
        &write(SEND, "a: \"é\"; b: \"a\";\n"),
        &["bridge", "funds-words", "hand"],
    );
    vector(
        "bridge blocks",
        NEW,
        "bridge",
        "4df8735f3ada3400078b941b89e6fb7098d2b3ef7e4d7904f0c3bdf14935050e",
        &write(NEW, "global SendBridge { x }\nSendBridge.b SendBridge.a\n"),
        &["bridge", "hand"],
    );
}

#[test]
fn studio_edit_does_not_take_in_a_hand_edit() {
    let p = project("s4-hand");
    let (_, words) = slint_words(&p, SEND, false);
    let a = by_words(&p, "round/send.slint", &words);
    // Studio's own edit has its entry.
    ran(&p, &["style", &a, "--size", "20"]);
    let entry = made_of(&p, SEND);
    assert_eq!(entry, now_of(&p, SEND));
    hand(&p, SEND, "// by hand\n");
    ran(&p, &["style", &a, "--size", "19"]);
    assert_eq!(made_of(&p, SEND), entry);
    let out = zone_check(&p);
    assert!(
        out.contains(&format!(
            "WARNED {SEND} (hand): changed without an override\n"
        )),
        "{out}"
    );
}

#[test]
fn made_json_follows_edits_and_undo() {
    let src = source_repo("s4-made");
    let p = made(&src, "trial");
    let start = p.ui_rel("start.slint");
    let a = by_words(&p, START, "Where are you starting?");
    let original = now_of(&p, &start);
    assert_eq!(made_of(&p, &start), None);
    ran(&p, &["style", &a, "--size", "19"]);
    assert_eq!(made_of(&p, &start), now_of(&p, &start));
    assert_ne!(now_of(&p, &start), original);
    // Undo and Redo restore the entry.
    ran(&p, &["undo"]);
    assert_eq!(made_of(&p, &start), None);
    ran(&p, &["redo"]);
    let first = made_of(&p, &start);
    assert_eq!(first, now_of(&p, &start));

    // A hand edit of a file is not taken in by an edit of it.
    const PAGES: &str = "crates/mr-gui-ui/ui/pages.slint";
    let (title, _) = slint_words(&p, PAGES, false);
    hand(&p, PAGES, "// by hand\n");
    ran(&p, &["text", &title, "Words of mine"]);
    assert_eq!(made_of(&p, PAGES), None);

    // `deleted` for a deleted file.
    const MINE: &str = "crates/mr-gui-ui/ui/yours/mine.slint";
    ran(&p, &["new-screen", "Mine"]);
    assert_eq!(made_of(&p, MINE), now_of(&p, MINE));
    ran(&p, &["delete-screen", "your-mine"]);
    assert_eq!(made_of(&p, MINE).as_deref(), Some("deleted"));
    ran(&p, &["undo"]);
    assert_eq!(made_of(&p, MINE), now_of(&p, MINE));
    ran(&p, &["redo"]);
    assert_eq!(made_of(&p, MINE).as_deref(), Some("deleted"));

    // `confirm` and `revert-path` set it whatever it held.
    ran(&p, &["confirm", PAGES, "--override", "mine"]);
    assert_eq!(made_of(&p, PAGES), now_of(&p, PAGES));
    hand(&p, PAGES, "// again\n");
    ran(&p, &["revert-path", PAGES]);
    assert_eq!(made_of(&p, PAGES), now_of(&p, PAGES));

    // A saved version commits it.
    let id = rust_words(&p, SHELL_WORDS)[0].0.clone();
    ran(&p, &["text", &id, "Words of mine"]);
    let c = now_of(&p, SHELL_WORDS);
    assert_eq!(made_of(&p, SHELL_WORDS), c);
    ran(&p, &["save", "v1"]);
    let kept = p.git(&["show", "refs/studio/trial/v1:.studio/made.json"]);
    assert_eq!(
        serde_json::from_str::<BTreeMap<String, String>>(&kept.unwrap()).unwrap(),
        made_json(&p)
    );

    // An edit of A, then a source merge that changes C on both sides.
    let b = by_words(&p, START, "Where are you starting?");
    ran(&p, &["style", &b, "--size", "21"]);
    let theirs = format!(
        "// the source's\n{}",
        std::fs::read_to_string(src.join(SHELL_WORDS)).unwrap()
    );
    commit_file(&src, SHELL_WORDS, &theirs);
    assert_eq!(
        open_again(&src, "trial").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    assert_ne!(now_of(&p, SHELL_WORDS), c);
    let merged = made_of(&p, SHELL_WORDS);
    assert_eq!(merged, now_of(&p, SHELL_WORDS));
    ran(&p, &["undo"]);
    assert_eq!(made_of(&p, &start), first);
    assert_eq!(made_of(&p, SHELL_WORDS), merged);

    // A file changed by hand on the project's side is not taken in by a merge.
    let q = made(&src, "by-hand");
    hand(&q, SHELL_WORDS, "// mine\n");
    ran(&q, &["save", "v1"]);
    let theirs = format!("// more\n{theirs}");
    commit_file(&src, SHELL_WORDS, &theirs);
    assert_eq!(
        open_again(&src, "by-hand").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    assert_eq!(made_of(&q, SHELL_WORDS), None);
}

#[test]
fn confirm_records_one_override_per_finding() {
    let p = project("s4-confirm");
    let (_, words) = slint_words(&p, SEND, false);
    hand_at(&p, SEND, &format!(": \"{words}\""), ": \"Words by hand\"");
    let found: Vec<(String, String)> = (studio_engine::overrides::standing(&p).unwrap().unmet)
        .iter()
        .map(|f| (f.kind.to_owned(), f.after.clone()))
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    let out = ran(&p, &["confirm", SEND, "--override", "mine"]);
    assert_eq!(
        out,
        format!(
            "Kept the changes to {SEND}.\n  OVERRIDE: words on a funds screen ({SEND}): mine\n  \
             OVERRIDE: a change made outside Studio, which Studio cannot check part by part ({SEND}): mine\n\
             {BY_NOBODY}\n"
        )
    );
    let r = records(&p);
    let got: Vec<(String, String)> = (r.iter())
        .map(|r| (field(r, "kind").to_owned(), field(r, "after").to_owned()))
        .collect();
    assert_eq!(got, found);
    for r in &r {
        assert_eq!(field(r, "path"), SEND);
        assert_eq!(field(r, "via"), "cli");
        assert_eq!(field(r, "address"), "");
        assert_eq!(field(r, "edit"), format!("Kept the changes to {SEND}"));
    }
    assert_eq!(made_of(&p, SEND), now_of(&p, SEND));
    assert!(zone_check(&p).contains("zone check: PASS"));
}

#[test]
fn confirm_refusals() {
    let p = project("s4-confirm-no");
    let nothing = |path: &str| format!("Nothing to confirm: {path} needs no override.");
    no(&p, &["confirm", SEND, "--override", "r"], &nothing(SEND));
    hand(&p, SAVE_LOAD, "// by hand\n");
    no(&p, &["confirm", SEND, "--override", "r"], &nothing(SEND));
    ran(&p, &["confirm", SAVE_LOAD, "--override", "r"]);
    no(
        &p,
        &["confirm", SAVE_LOAD, "--override", "r"],
        &nothing(SAVE_LOAD),
    );
    hand(&p, CORE_FILE, "// by hand\n");
    let core = format!(
        "{CORE_FILE} is in the wallet's core and cannot be kept. To put it back, run: {} revert-path {CORE_FILE}",
        cmd_of(&p)
    );
    no(&p, &["confirm", CORE_FILE, "--override", "r"], &core);
    no(
        &p,
        &["confirm", "../x", "--override", "r"],
        "../x is not a file of this project.",
    );
    // With no reason nothing is kept.
    hand(&p, SAVE_LOAD, "// more\n");
    let before = bytes(&p);
    let (code, out) = cli(&p, &["confirm", SAVE_LOAD]);
    assert_eq!(code, Some(3), "{out}");
    let (code, out) = cli(&p, &["confirm", SAVE_LOAD, "--override", " "]);
    assert_eq!((code, out.as_str()), (Some(3), BLANK));
    assert!(before == bytes(&p));
    // The zone check cannot run: its script is not in the base.
    let p = project("s4-confirm-nocheck");
    git(
        p.root(),
        &["rm", "-q", "--cached", "scripts/studio-zone-check.sh"],
    );
    git(p.root(), &["commit", "-qm", "no script"]);
    git(
        p.root(),
        &[
            "update-ref",
            "refs/studio-base/studio-s4-confirm-nocheck",
            "HEAD",
        ],
    );
    hand(&p, SAVE_LOAD, "// by hand\n");
    no(
        &p,
        &["confirm", SAVE_LOAD, "--override", "r"],
        "Not confirmed: the zone check could not run (scripts/studio-zone-check.sh is not in the project's base).",
    );
}

#[test]
fn revert_path_puts_the_file_back() {
    let p = project("s4-revert");
    let original = std::fs::read(p.path(SAVE_LOAD)).unwrap();
    hand(&p, SAVE_LOAD, "// one\n");
    ran(&p, &["save", "v1"]);
    hand(&p, SAVE_LOAD, "// two\n");
    let changed = std::fs::read(p.path(SAVE_LOAD)).unwrap();
    let out = ran(&p, &["revert-path", SAVE_LOAD]);
    assert_eq!(out, format!("Put {SAVE_LOAD} back as it was.\n"));
    assert_eq!(std::fs::read(p.path(SAVE_LOAD)).unwrap(), original);
    let h = ran(&p, &["history"]);
    assert_eq!(h, format!("Put {SAVE_LOAD} back as it was\n"));
    ran(&p, &["undo"]);
    assert_eq!(std::fs::read(p.path(SAVE_LOAD)).unwrap(), changed);
    ran(&p, &["redo"]);
    assert_eq!(std::fs::read(p.path(SAVE_LOAD)).unwrap(), original);

    // A file that is not in the base goes.
    const EXTRA: &str = "crates/mr-gui/src/p0_extra.rs";
    std::fs::write(p.path(EXTRA), "// new\n").unwrap();
    let out = ran(&p, &["revert-path", EXTRA]);
    assert_eq!(
        out,
        format!("The original has no {EXTRA}, so it was removed. Undo brings it back.\n")
    );
    assert!(!p.path(EXTRA).exists());
    assert_eq!(made_of(&p, EXTRA).as_deref(), Some("deleted"));
    ran(&p, &["undo"]);
    assert_eq!(std::fs::read_to_string(p.path(EXTRA)).unwrap(), "// new\n");
    ran(&p, &["redo"]);
    assert!(!p.path(EXTRA).exists());

    // The core is put back, and that cannot be undone here.
    let core = std::fs::read(p.path(CORE_FILE)).unwrap();
    hand(&p, CORE_FILE, "// by hand\n");
    ran(&p, &["revert-path", CORE_FILE]);
    assert_eq!(std::fs::read(p.path(CORE_FILE)).unwrap(), core);
    let history = ran(&p, &["history"]);
    no(
        &p,
        &["undo"],
        &format!(
            "{CORE_FILE} is in the wallet's core, so “Put {CORE_FILE} back as it was” can't be undone. Nothing was changed."
        ),
    );
    assert_eq!(ran(&p, &["history"]), history);

    // A put-back that leaves the project not compiling stays made.
    let p = project("s4-revert-broken");
    const WIDGETS: &str = "crates/mr-gui-ui/ui/widgets.slint";
    let was = std::fs::read(p.path(WIDGETS)).unwrap();
    hand(&p, WIDGETS, "export component P0New { }\n");
    hand(
        &p,
        "crates/mr-gui-ui/ui/pages.slint",
        "import { P0New } from \"widgets.slint\";\nexport component P0Use { P0New { } }\n",
    );
    let o = mr(p.root(), true, &["revert-path", WIDGETS]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        format!(
            "Put {WIDGETS} back as it was.\n  Note: the project does not compile now. Put back the other files changed with it, or run {} check.\n",
            cmd_of(&p)
        )
    );
    assert_eq!(std::fs::read(p.path(WIDGETS)).unwrap(), was);
}

#[test]
fn revert_path_refusals() {
    let p = project("s4-revert-no");
    let not_a_file = |path: &str| format!("{path} is not a file of this project.");
    no(
        &p,
        &["revert-path", SAVE_LOAD],
        &format!("{SAVE_LOAD} is as it was."),
    );
    std::fs::create_dir_all(p.path(".studio")).unwrap();
    std::fs::write(p.path(".studio/x"), "x").unwrap();
    for path in [".studio/x", "crates/../.studio/x", ".studio"] {
        no(
            &p,
            &["revert-path", path],
            "Studio's own records cannot be put back this way.",
        );
    }
    for path in [
        "crates/mr-gui",
        "../x",
        "/etc/passwd",
        "crates/../../x",
        "crates/mr-gui/src/nothing.rs",
    ] {
        no(&p, &["revert-path", path], &not_a_file(path));
    }
    // Through a symlink: to a folder outside, and a file replaced by one.
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s4-outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("theirs.rs"), "// theirs\n").unwrap();
    std::os::unix::fs::symlink(&outside, p.path("crates/p0-link")).unwrap();
    no(
        &p,
        &["revert-path", "crates/p0-link/theirs.rs"],
        &not_a_file("crates/p0-link/theirs.rs"),
    );
    std::fs::remove_file(p.path(SAVE_LOAD)).unwrap();
    std::os::unix::fs::symlink(outside.join("theirs.rs"), p.path(SAVE_LOAD)).unwrap();
    no(
        &p,
        &["revert-path", SAVE_LOAD],
        &format!(
            "Nothing was changed: {SAVE_LOAD} is a link to another place, and Studio does not write through it. Put a plain file there, then try again."
        ),
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("theirs.rs")).unwrap(),
        "// theirs\n"
    );
    // The path is looked up made plain.
    no(
        &p,
        &[
            "revert-path",
            "crates/mr-gui-ui/ui/../../refugium-view/src/lib.rs",
        ],
        &format!("{CORE_FILE} is as it was."),
    );
    assert!(p.path(CORE_FILE).is_file());
}

#[test]
fn record_approves_only_its_content() {
    let p = project("s4-record");
    hand(&p, SAVE_LOAD, "// one\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "r"]);
    let out = zone_check(&p);
    assert!(out.contains("zone check: PASS"), "{out}");
    hand(&p, SAVE_LOAD, "// two\n");
    let out = zone_check(&p);
    assert!(
        out.contains(&format!(
            "WARNED {SAVE_LOAD} (secret): changed without an override\n"
        )),
        "{out}"
    );
}

#[test]
fn warned_edit_does_not_take_in_an_unexplained_change() {
    let p = project("s4-unexplained");
    let words = rust_words(&p, SAVE_LOAD);
    let (by_hand, (id, _)) = (words[0].1.clone(), words[words.len() - 1].clone());
    hand_at(
        &p,
        SAVE_LOAD,
        &format!("\"{by_hand}\""),
        &format!("\"{by_hand} x\""),
    );
    // The id of the words may move with the line above.
    let id = (rust_words(&p, SAVE_LOAD).iter())
        .find(|w| w.1 == words[words.len() - 1].1)
        .map_or(id, |w| w.0.clone());
    let edit = ["text", &id, "Plain words", "--override", "typo"];
    let before = bytes(&p);
    let (code, out) = cli(&p, &edit);
    assert_eq!(out, not_made_earlier(&p, SAVE_LOAD));
    assert_eq!(code, Some(3));
    assert!(before == bytes(&p), "something was written");
    // Without a reason it is the same.
    let (code, out) = cli(&p, &edit[..3]);
    assert_eq!((code, out), (Some(3), not_made_earlier(&p, SAVE_LOAD)));
    ran(&p, &["confirm", SAVE_LOAD, "--override", "mine"]);
    ran(&p, &edit);

    // A Free file with a string literal changed by hand.
    let p = project("s4-unexplained-free");
    let (_, first) = slint_words(&p, SEND, false);
    hand_at(&p, SEND, &format!(": \"{first}\""), ": \"Words by hand\"");
    let (id, _) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    let (code, out) = cli(&p, &["text", &id, "Plain words", "--override", "typo"]);
    assert_eq!((code, out), (Some(3), not_made_earlier(&p, SEND)));
    assert!(before == bytes(&p), "something was written");

    // A Core place comes first, and `confirm` is never refused by this rule.
    let shared = rust_words(&p, SAVE_LOAD)[0].1.clone();
    let p = core_project(
        "s4-unexplained-core",
        &format!("pub const ALSO: &str = \"{shared}\";\n"),
    );
    hand(&p, SAVE_LOAD, "// by hand\n");
    let id = found(&p, &shared, SAVE_LOAD)[0].clone();
    let (code, out) = cli(
        &p,
        &[
            "text",
            &id,
            "Plain words",
            "--everywhere",
            "--override",
            "r",
        ],
    );
    assert_eq!(code, Some(2), "{out}");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "mine"]);
}

#[test]
fn unreadable_records_refuse_every_edit() {
    for (file, broken) in [
        ("overrides.json", "[{"),
        ("made.json", "[]"),
        ("wishes.json", "[{"),
    ] {
        let p = project(&format!("s4-unreadable-{}", &file[..4]));
        let a = by_words(&p, START, "Where are you starting?");
        let (id, _) = slint_words(&p, SEND, false);
        ran(&p, &["text", &id, "Plain words", "--override", "r"]);
        ran(&p, &["wish", &a, "a green button"]);
        ran(&p, &["save", "v1"]);
        let path = p.path(".studio").join(file);
        let kept = std::fs::read(&path).unwrap();
        std::fs::write(&path, broken).unwrap();
        let line = format!(
            ".studio/{file} is not readable. Nothing was changed. Correct the file, or load a saved version ({} load \"<NAME>\").",
            cmd_of(&p)
        );
        for args in [
            &["style", &a, "--size", "19"][..],
            &["undo"],
            &["redo"],
            &["overrides"],
            &["save", "x"],
            &["todo"],
            &["work-order", "start"],
            &["confirm", SEND, "--override", "r"],
            &["revert-path", SEND],
            &["wishes"],
            &["wish", &a, "x"],
        ] {
            no(&p, args, &line);
        }
        ran(&p, &["load", "v1"]);
        assert_eq!(std::fs::read(&path).unwrap(), kept);
        // A missing file is empty.
        std::fs::remove_file(&path).unwrap();
        ran(&p, &["style", &a, "--size", "19"]);
        ran(&p, &["overrides"]);
    }
}

#[test]
fn printed_commands_reach_the_project() {
    let other = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s4 elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    for (name, set) in [("s4 print plain", false), ("s4 print stub", true)] {
        let p = project(name);
        let root = p.root().to_path_buf();
        assert!(root.to_string_lossy().contains(' '), "{root:?}");
        let stub = other.join("studio stub.sh");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\nshift\nname=$1\nshift\nexec '{}' --project '{}'/\"$name\" \"$@\"\n",
                env!("CARGO_BIN_EXE_mr-studio"),
                root.parent().unwrap().display()
            ),
        )
        .unwrap();
        let cli_var = format!("sh '{}'", stub.display());
        let run = |args: &[&str]| {
            let mut c = studio();
            c.args(args).arg("--project").arg(&root);
            c.env("STUDIO_NO_RUST_CHECK", "1").env_remove("STUDIO_CLI");
            if set {
                c.env("STUDIO_CLI", &cli_var);
            }
            let o = c.output().unwrap();
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        };
        // Every printed command, run as printed from another folder.
        let follow = |out: &str, n: usize| {
            let printed: Vec<&str> = (out.lines())
                .filter_map(|l| l.split_once("run: ").map(|x| x.1))
                .collect();
            assert_eq!(printed.len(), n, "{out}");
            for line in printed {
                if set {
                    let want = format!(
                        "{cli_var} --project '{}' ",
                        root.file_name().unwrap().to_string_lossy()
                    );
                    assert!(line.starts_with(&want), "{line}");
                } else {
                    assert!(line.starts_with(&cmd_of(&p)), "{line}");
                }
                let o = std::process::Command::new("sh")
                    .arg("-c")
                    .arg(line)
                    .current_dir(&other)
                    .env_remove("STUDIO_PROJECTS")
                    .env_remove("STUDIO_PROJECT")
                    .env_remove("STUDIO_CLI")
                    .env("STUDIO_NO_RUST_CHECK", "1")
                    .output()
                    .unwrap();
                assert_eq!(o.status.code(), Some(0), "{line}: {o:?}");
            }
        };
        let (_, words) = slint_words(&p, SEND, false);
        hand_at(&p, SEND, &format!(": \"{words}\""), ": \"Words by hand\"");
        let (id, _) = slint_words(&p, SEND, false);
        follow(&run(&["text", &id, "Plain words", "--override", "r"]), 2);
        hand(&p, CORE_FILE, "// by hand\n");
        follow(&run(&["confirm", CORE_FILE, "--override", "r"]), 1);

        // A refused build: its confirm line, and its save line.
        hand(&p, SAVE_LOAD, "// by hand\n");
        run(&["save", "v1"]);
        let out = run(&["build", "v1"]);
        follow(&out, 1);
        let save = out
            .lines()
            .find_map(|l| l.strip_prefix("Then save the version again ("))
            .and_then(|l| l.strip_suffix(") and build it."))
            .unwrap_or_else(|| panic!("no save line in {out}"));
        follow(&format!("run: {save}"), 1);
    }
}

#[test]
fn overrides_verb_output() {
    let p = project("s4-overrides");
    assert_eq!(ran(&p, &["overrides"]), "None.\n");
    assert_eq!(ran(&p, &["overrides", "--json"]), "[]\n");
    let (id, old) = slint_words(&p, SEND, false);
    ran(&p, &["text", &id, "Plain words", "--override", "because"]);
    hand(&p, SAVE_LOAD, "// by hand\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "mine"]);
    assert_eq!(
        ran(&p, &["overrides"]),
        format!(
            "{} — words on a funds screen: because [not known, counts as an agent; to confirm]\n\
             Kept the changes to {SAVE_LOAD} — the wallet program's code that handles passwords and passphrases: mine [not known, counts as an agent; to confirm]\n",
            label(&old, "Plain words")
        )
    );
    let json: serde_json::Value = serde_json::from_str(&ran(&p, &["overrides", "--json"])).unwrap();
    assert_eq!(json, serde_json::Value::from(records(&p)));
}

#[test]
fn help_names_the_new_verbs() {
    let o = studio().arg("--help").output().unwrap();
    let help = String::from_utf8(o.stdout).unwrap();
    for block in [
        "  art [GROUP]                      the art library\n  \
         zone PATH...                     the zone of each path: free, warned (and why), core,\n                                   \
         or not code\n  \
         overrides                        the edits made anyway, each with the reason given\nEditing\n",
        "  wire ADDRESS SCREEN              make a button open a screen\n  \
         confirm PATH --override WHY      keep a change Studio did not make part by part, or one\n                                   \
         the newer source now asks a reason for\n  \
         revert-path PATH                 put a file back as it is in the source\nYour screens\n",
    ] {
        assert!(help.contains(block), "{help}");
    }
}

#[test]
fn zone_refusal_prints_alone() {
    let p = project("s4-zone");
    for args in [
        ["zone", START_PATH, "../bad"],
        ["zone", "../bad", START_PATH],
    ] {
        let o = mr(p.root(), false, &args);
        assert_eq!(o.status.code(), Some(1), "{o:?}");
        // Where `zone_verb_lines` reads a refusal: stderr, with nothing on
        // stdout.
        assert_eq!(String::from_utf8_lossy(&o.stdout), "", "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&o.stderr),
            "../bad is not a file of this project.\n",
            "{args:?}"
        );
    }
}

/// A repeated text: the row clicked is plain, and another row shows a warning.
#[test]
fn a_style_asks_about_a_warning_another_row_shows() {
    let p = project("style-row");
    let a = by_value(&p, "wallet.slint", "line");
    let s = NewStyle {
        size: Some(6.0),
        ..NewStyle::default()
    };
    let others = ["Move these coins before then.".to_owned()];
    let e = ops::set_style_seen(&p, &a, &s, true, &[shown_text(&a, "Balance 0.5")], &others)
        .unwrap_err();
    assert_eq!(p.refusal(), Some(3), "{e}");
}

// ------------------------------------------------------------ funds screens

/// The 14 screens the word list missed (SP-5): funds.
const MISSED: [&str; 14] = [
    "dashboard",
    "node",
    "dialog/save-dialog",
    "dialog/open-dialog",
    "create-setup/save-dialog",
    "create-setup",
    "create-setup/step-1",
    "create-setup/step-2",
    "create-setup/own-step-2",
    "create-setup/own-step-3",
    "create-setup/own-step-6",
    "create-setup/own-step-6-b",
    "create-setup/own-step-6-c",
    "create-setup/overview-page",
];

/// The 7 screens the word list flagged (SP-5): not funds.
const FLAGGED: [&str; 7] = [
    "receive",
    "signers",
    "open-from-plates",
    "plates-kits",
    "rail-plates",
    "rail-signers",
    "dialog/mint-question",
];

/// Screen id to the `funds` that `screens --json` gives it.
fn funds_of(p: &Project) -> BTreeMap<String, serde_json::Value> {
    let out = ran(p, &["--json", "screens"]);
    let all: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    all.iter()
        .map(|s| (field(s, "id").to_owned(), s["funds"].clone()))
        .collect()
}

fn marked(of: &BTreeMap<String, serde_json::Value>, id: &str) -> bool {
    of.get(id)
        .unwrap_or_else(|| panic!("no screen {id}"))
        .as_bool()
        .unwrap_or_else(|| panic!("{id}: funds is {:?}", of[id]))
}

fn list_of(p: &Project, key: &str) -> Vec<String> {
    manifest(p)["funds"][key]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// The manifest text without `id` in the list `key` of `[funds]`, and with
/// `add` (one more entry) at the list's start.
fn funds_list(t: &str, key: &str, drop: Option<&str>, add: Option<&str>) -> String {
    let head = format!("\n{key} = [");
    let at = t.find(&head).unwrap_or_else(|| panic!("no {key}")) + head.len();
    let end = at + t[at..].find(']').unwrap();
    let mut body = t[at..end].to_owned();
    if let Some(id) = drop {
        body = swap(&body, &format!("\n    \"{id}\","), "");
    }
    if let Some(id) = add {
        body = format!("\n    \"{id}\",{body}");
    }
    format!("{}{body}{}", &t[..at], &t[end..])
}

/// Change the manifest of a project's base commit, and nothing else in it.
fn rebase_manifest(p: &Project, f: impl FnOnce(String) -> String) -> Project {
    let was = p.read("studio-base.toml").unwrap();
    let now = f(was.clone());
    assert_ne!(was, now, "the plant changed nothing");
    std::fs::write(p.path("studio-base.toml"), now).unwrap();
    git(
        p.root(),
        &["commit", "-qm", "manifest", "--", "studio-base.toml"],
    );
    let dir = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(p.root(), &["update-ref", &at, "HEAD"]);
    Project::open(p.root()).unwrap()
}

#[test]
fn funds_screens_come_from_the_manifest() {
    let p = project("funds-list");
    let (yes, no) = (list_of(&p, "screens"), list_of(&p, "not_screens"));
    assert_eq!((yes.len(), no.len()), (40, 29));
    let of = funds_of(&p);
    assert_eq!(of.len(), 69);
    for id in &yes {
        assert!(marked(&of, id), "{id} is not funds");
    }
    for id in &no {
        assert!(!marked(&of, id), "{id} is funds");
    }
    for id in MISSED {
        assert!(marked(&of, id), "{id} is not funds");
    }
    for id in FLAGGED {
        assert!(!marked(&of, id), "{id} is funds");
    }

    // A screen of yours is never one; a copy is one if its source is.
    ran(&p, &["new-screen", "Plain page"]);
    ran(&p, &["copy-screen", "round-send", "Send again"]);
    ran(&p, &["copy-screen", "tour", "Tour again"]);
    ran(&p, &["copy-screen", "your-send-again", "Send thrice"]);
    ran(&p, &["copy-screen", "your-plain-page", "Plain twice"]);
    let of = funds_of(&p);
    for (id, want) in [
        ("your-plain-page", false),
        ("your-plain-twice", false),
        ("your-send-again", true),
        ("your-send-thrice", true),
        ("your-tour-again", false),
    ] {
        assert_eq!(marked(&of, id), want, "{id}");
    }

    // A line put above the header by hand keeps the mark.
    let file = p.ui("yours/send-thrice.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    for top in ["\n", "/* mine */\n"] {
        std::fs::write(&file, format!("{top}{was}")).unwrap();
        assert!(marked(&funds_of(&p), "your-send-thrice"), "{top:?}");
    }
    std::fs::write(&file, &was).unwrap();
    // A comment in the body that only mentions a copy makes none.
    let file = p.ui("yours/plain-page.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let said = "    // Studio copy of: round-send\n// Not a Studio copy of: round-send\n";
    std::fs::write(&file, format!("{was}{said}")).unwrap();
    assert!(!marked(&funds_of(&p), "your-plain-page"), "a mention");
    std::fs::write(&file, &was).unwrap();

    // A copy whose source is in no list is one, unless that id is in
    // `not_screens`. Its to-do items are marked with it.
    let file = p.ui("yours/send-again.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let from = "// Studio original: round-send\n";
    std::fs::write(&file, swap(&was, from, "// Studio original: gone-screen\n")).unwrap();
    assert!(marked(&funds_of(&p), "your-send-again"));
    let t = Tree::load(&p).unwrap();
    let title = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == "yours/send-again.slint" && t.elems[e].type_name == "PageTitle"
        })
        .map(|e| t.address(e))
        .unwrap();
    yours::add_piece(&p, &title, "text", Place::After).unwrap();
    let items = export::items(&p).unwrap();
    let mine: Vec<_> = items.iter().filter(|i| i.screen == "Send again").collect();
    assert!(
        !mine.is_empty() && mine.iter().all(|i| i.funds),
        "{items:#?}"
    );
    let extra = rebase_manifest(&p, |m| {
        funds_list(&m, "not_screens", None, Some("gone-screen"))
    });
    assert!(!marked(&funds_of(&extra), "your-send-again"));

    // Plan leg: an id moved to `not_screens` is no funds screen.
    let p = project("funds-moved");
    let p = rebase_manifest(&p, |m| {
        let m = funds_list(&m, "screens", Some("round-send"), None);
        funds_list(&m, "not_screens", None, Some("round-send"))
    });
    ran(&p, &["copy-screen", "round-send", "Send again"]);
    let of = funds_of(&p);
    assert!(!marked(&of, "round-send"));
    assert!(!marked(&of, "your-send-again"));
    assert!(marked(&of, "round-refresh"));

    // Plants: no screen loses its mark when the list names one twice, names
    // one that no screen has, or has one in both lists.
    let p = project("funds-twice");
    let plain = funds_of(&p);
    for (key, id) in [
        ("screens", "round-send"),
        ("screens", "no-such-screen"),
        ("not_screens", "no-such-screen-either"),
        ("not_screens", "round-send"),
    ] {
        let p = rebase_manifest(&p, |m| funds_list(&m, key, None, Some(id)));
        assert_eq!(funds_of(&p), plain, "{id} in {key}");
    }
}

/// Said of a project whose base does not classify `id`.
fn unclassified(id: &str) -> String {
    format!(
        "The base does not say whether screen {id} is a funds screen. (studio-base.toml, [funds])"
    )
}

/// Put a dialog on the Send screen by a plain file write.
fn add_modal_by_hand(p: &Project) {
    let was = p.read(SEND).unwrap();
    let at = "    if SendBridge.save-open: Modal {";
    let add = "    if SendBridge.footer == \"zz\": Modal { Text { text: \"Zz\"; } }\n";
    std::fs::write(p.path(SEND), swap(&was, at, &format!("{add}{at}"))).unwrap();
}

#[test]
fn unclassified_screen_refuses_the_project() {
    // A project with work in it and a saved version, whose base then turns out
    // not to say what `round-send` is.
    let p = project("funds-unclassified");
    own_builds("funds-unclassified");
    ran(&p, &["copy-screen", "tour", "Tour again"]);
    ran(&p, &["save", "v1"]);
    ran(&p, &["new-screen", "Plain page"]);
    let t = Tree::load(&p).unwrap();
    let send = t.comp_named("SendScreen").unwrap();
    let title = (0..t.elems.len())
        .find(|&e| t.elems[e].comp == send && t.elems[e].type_name == "PageTitle")
        .map(|e| t.address(e))
        .unwrap();
    let p = rebase_manifest(&p, |m| funds_list(&m, "screens", Some("round-send"), None));

    let says = format!("{}\n", unclassified("round-send"));
    let before = all_files(p.root());
    for args in [
        &["screens"][..],
        &["text", "x", "y"],
        &["wire", "x", "tour"],
        &["build", "v1"],
        &["todo"],
        &["work-order", "your-tour-again"],
        &["save", "v2"],
        &["check"],
        &["redo"],
        &["hide", &title],
        &["note", &title, "a note"],
        &["new-screen", "Another"],
        &["confirm", SEND, "--override", "why"],
    ] {
        let o = mr(p.root(), false, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {o:?}");
        assert_eq!(o.stdout, b"", "{args:?}: {o:?}");
        assert_eq!(String::from_utf8_lossy(&o.stderr), says, "{args:?}");
    }
    assert!(before == all_files(p.root()), "a file was written");

    // The window calls the engine: it refuses there too.
    let says = unclassified("round-send");
    for (what, got) in [
        ("hide", ops::hide(&p, &title).map(|_| ())),
        ("redo", ops::redo(&p).map(|_| ())),
        (
            "confirm",
            studio_engine::hand::confirm(&p, SEND).map(|_| ()),
        ),
        ("save", versions::save(&p, "v2").map(|_| ())),
        (
            "todo",
            export::todo(&p, "", &mut stub_shots(&mut vec![])).map(|_| ()),
        ),
        (
            "work-order",
            export::work_order(&p, "your-tour-again", "", &mut stub_shots(&mut vec![])).map(|_| ()),
        ),
        (
            "build",
            studio_engine::build::build(&p, "v1", &mut |_| {}).map(|_| ()),
        ),
    ] {
        assert_eq!(got.map_err(|e| e.0), Err(says.clone()), "{what}");
    }
    assert!(before == all_files(p.root()), "a file was written");

    // Reading for information, and every way back.
    for args in [
        &["overrides"][..],
        &["history"],
        &["zone", SEND],
        &["--help"],
        &["versions"],
        &["find", "Send"],
    ] {
        ran(&p, args);
    }
    assert!(ran(&p, &["load", "v1"]).starts_with("Loaded version “v1”"));
    assert!(ran(&p, &["undo"]).starts_with("Undone: "));
    let was = p.read(SEND).unwrap();
    add_modal_by_hand(&p);
    ran(&p, &["revert-path", SEND]);
    assert_eq!(p.read(SEND).unwrap(), was);
    // The note after a put back prints no command that refuses here.
    let broken = format!(
        "{}\n}}\n",
        p.read("crates/mr-gui-ui/ui/widgets.slint").unwrap()
    );
    std::fs::write(p.path("crates/mr-gui-ui/ui/widgets.slint"), broken).unwrap();
    add_modal_by_hand(&p);
    let out = ran(&p, &["revert-path", SEND]);
    assert!(
        out.ends_with("Put back the other files changed with it.\n"),
        "{out}"
    );
    ran(&p, &["revert-path", "crates/mr-gui-ui/ui/widgets.slint"]);

    // A name that no screen has, in place of a real one, leaves the real one
    // unclassified.
    let p = project("funds-misnamed");
    let p = rebase_manifest(&p, |m| {
        let m = funds_list(&m, "screens", Some("round-send"), None);
        funds_list(&m, "screens", None, Some("round-sned"))
    });
    let o = mr(p.root(), false, &["screens"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        format!("{}\n", unclassified("round-send"))
    );

    // An unreadable manifest opens nothing.
    let p = project("funds-unreadable");
    std::fs::write(p.path("studio-base.toml"), "[funds\n").unwrap();
    commit_base(&p);
    refused(&p, "unreadable");

    // Plan leg: a dialog that only the project's files hold does not stop
    // Studio, and is a funds screen. `revert-path` takes it away again.
    let p = project("funds-hand-modal");
    let had = funds_of(&p);
    let was = p.read(SEND).unwrap();
    add_modal_by_hand(&p);
    let of = funds_of(&p);
    let new: Vec<&String> = of.keys().filter(|k| !had.contains_key(*k)).collect();
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(marked(&of, new[0]));
    ran(&p, &["copy-screen", "tour", "Tour again"]);
    ran(&p, &["revert-path", SEND]);
    assert_eq!(p.read(SEND).unwrap(), was);
    assert_eq!(funds_of(&p).len(), had.len() + 1);
}

#[test]
fn funds_function_and_word_list_are_gone() {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(repo())
        .args([
            "grep",
            "-nE",
            r"fn funds\(|FUNDS_WORDS",
            "--",
            "studio/engine/src",
        ])
        .output()
        .unwrap();
    // git grep: 1 when nothing matches.
    assert_eq!(
        o.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let text = std::fs::read_to_string(repo().join("studio/engine/src/export.rs")).unwrap();
    assert_eq!(
        text.lines().nth(27),
        Some(
            r#"pub const FUNDS: &str = "funds screen: review by the wallet team, Studio changes look only";"#
        )
    );
}

// ---- Manual changes and saved versions ----

fn hand_warned(p: &Project, path: &str) -> bool {
    zone_check(p).contains(&format!("WARNED {path} (hand)"))
}

#[test]
fn regression_a_renamed_or_copied_screen_keeps_its_unexplained_change() {
    const Y: &str = "crates/mr-gui-ui/ui/yours";
    let p = project("rv-c1");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &["rename-screen", "your-mine", "Clean"]);
    assert!(zone_check(&p).contains("zone check: PASS"));
    hand_at(
        &p,
        &format!("{Y}/clean.slint"),
        "\"Back\"",
        "\"Broadcast now\"",
    );
    ran(&p, &["copy-screen", "your-clean", "Second"]);
    assert!(hand_warned(&p, &format!("{Y}/second.slint")), "copy");
    ran(&p, &["rename-screen", "your-clean", "Third"]);
    assert!(hand_warned(&p, &format!("{Y}/third.slint")), "rename");
    ran(
        &p,
        &["confirm", &format!("{Y}/third.slint"), "--override", "r"],
    );
    assert!(!hand_warned(&p, &format!("{Y}/third.slint")), "confirmed");
}

#[test]
fn regression_a_copy_of_a_wallet_screen_changed_by_hand_is_a_hand_change() {
    let p = project("rv-c1b");
    let start = p.ui_rel("start.slint");
    ran(&p, &["copy-screen", "start", "Plain"]);
    assert!(zone_check(&p).contains("zone check: PASS"));
    hand_at(
        &p,
        &start,
        "Where are you starting?",
        "Type your words here",
    );
    ran(&p, &["copy-screen", "start", "Taken"]);
    ran(&p, &["revert-path", &start]);
    assert!(hand_warned(&p, "crates/mr-gui-ui/ui/yours/taken.slint"));
}

#[test]
fn regression_a_core_file_put_back_says_undo_cannot_help_and_keeps_a_copy() {
    let p = project("rv-i1");
    for (path, new) in [(CORE_FILE, false), ("notes.txt", true)] {
        if new {
            std::fs::write(p.path(path), "mine\n").unwrap();
        } else {
            hand(&p, path, "// mine\n");
        }
        let was = std::fs::read(p.path(path)).unwrap();
        let out = ran(&p, &["revert-path", path]);
        let kept = out
            .split_once(
                "  Note: Undo can't bring your change back. The file as you had it is kept in ",
            )
            .unwrap_or_else(|| panic!("{out}"))
            .1
            .trim_end()
            .trim_end_matches('.');
        assert_eq!(std::fs::read(kept).unwrap(), was, "{out}");
    }
}

#[test]
fn regression_gits_own_file_is_no_file_of_the_project() {
    let src = source_repo("rv-i2");
    let p = made(&src, "trial");
    assert!(p.path(".git").is_file());
    for args in [
        &["revert-path", ".git"][..],
        &["confirm", ".git", "--override", "r"],
    ] {
        no(&p, args, ".git is not a file of this project.");
    }
    assert!(p.path(".git").is_file());
}

#[test]
fn regression_an_edit_after_a_merge_is_studios_own() {
    let src = source_repo("rv-i3");
    let p = made(&src, "trial");
    let start = p.ui_rel("start.slint");
    let a = by_words(&p, START, "Where are you starting?");
    ran(&p, &["style", &a, "--size", "19"]);
    ran(&p, &["revert-path", &start]);
    let theirs = format!("// the source's\n{}", p.read(&start).unwrap());
    commit_file(&src, &start, &theirs);
    open_again(&src, "trial");
    let a = by_words(&p, START, "Where are you starting?");
    ran(&p, &["style", &a, "--size", "21"]);
    assert_eq!(made_of(&p, &start), now_of(&p, &start));
}

#[test]
fn regression_confirm_names_no_command_that_fails() {
    let p = project("rv-i4");
    let nothing = |x: &str| format!("Nothing to confirm: {x} needs no override.");
    for (path, line) in [
        (
            "nope.rs",
            "nope.rs is not a file of this project.".to_owned(),
        ),
        (
            "crates/mr-gui",
            "crates/mr-gui is not a file of this project.".to_owned(),
        ),
        (".studio/overrides.json", nothing(".studio/overrides.json")),
        (CORE_FILE, nothing(CORE_FILE)),
    ] {
        no(&p, &["confirm", path, "--override", "r"], &line);
    }
}

#[test]
fn regression_the_advice_for_a_file_not_in_the_source_says_delete() {
    let p = project("rv-i5");
    let f = "crates/mr-gui-ui/ui/yours/mine.slint";
    ran(&p, &["new-screen", "Mine"]);
    hand(
        &p,
        f,
        "// SendBridge\nexport component X { p: SendBridge.fee-line; }\n",
    );
    let (code, out) = cli(&p, &["rename-screen", "your-mine", "Yours"]);
    let cmd = cmd_of(&p);
    assert_eq!(
        (code, out),
        (
            Some(3),
            format!(
                "Not made: {f} already has a change with no reason given.\n\
                 To keep that change, run: {cmd} confirm {f} --override \"WHY\"\n\
                 Then make this edit again.\n\
                 To delete the file instead (it is not in the source), run: {cmd} revert-path {f}\n"
            )
        )
    );
}

#[test]
fn regression_a_changed_file_mode_has_a_way_out() {
    use std::os::unix::fs::PermissionsExt as _;
    let p = project("rv-i6");
    git(p.root(), &["config", "core.fileMode", "true"]);
    std::fs::set_permissions(p.path(SAVE_LOAD), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(zone_check(&p).contains(&format!("WARNED {SAVE_LOAD} (secret)")));
    no(
        &p,
        &["confirm", SAVE_LOAD, "--override", "r"],
        &format!(
            "Only the file mode of {SAVE_LOAD} changed, and that cannot be kept. To put it back, run: {} revert-path {SAVE_LOAD}",
            cmd_of(&p)
        ),
    );
    assert_eq!(
        ran(&p, &["revert-path", SAVE_LOAD]),
        format!("Put the file mode of {SAVE_LOAD} back as it was.\n")
    );
    assert!(zone_check(&p).contains("zone check: PASS"));
    // A symlink is not kept with a record the zone check does not take.
    let words = "crates/refugium-words/src/wizard.rs";
    std::fs::remove_file(p.path(words)).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", p.path(words)).unwrap();
    no(
        &p,
        &["confirm", words, "--override", "r"],
        &format!("{words} is not a file of this project."),
    );
}

#[test]
fn regression_what_was_said_of_a_file_put_back_goes_with_it() {
    let p = project("rv-i7");
    let start = p.ui_rel("start.slint");
    let b = "start.slint#StartScreen/0.0.0.0.0.1.1.0.0";
    ran(&p, &["wire", b, "dashboard", "--override", "r"]);
    let (flags, over) = (ran(&p, &["flags"]), ran(&p, &["overrides"]));
    assert!(flags.contains("did other work before"), "{flags}");
    ran(&p, &["revert-path", &start]);
    assert!(!ran(&p, &["flags"]).contains("did other work before"));
    assert_eq!(ran(&p, &["overrides"]), "None.\n");
    ran(&p, &["undo"]);
    assert_eq!(
        (ran(&p, &["flags"]), ran(&p, &["overrides"])),
        (flags, over)
    );
}

/// The entry `confirm` sets names the content of its record, also when the
/// file is written meanwhile.
#[test]
fn regression_confirm_approves_what_its_record_names() {
    let p = project("rv-i8");
    let f = "crates/refugium-words/src/wizard.rs";
    hand(&p, f, "// by hand\n");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (path, s) = (p.path(f), stop.clone());
    let writer = std::thread::spawn(move || {
        while !s.load(std::sync::atomic::Ordering::Relaxed) {
            let mut h = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            std::io::Write::write_all(&mut h, b"// more\n").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
    ran(&p, &["confirm", f, "--override", "r"]);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert_eq!(made_of(&p, f).unwrap(), field(&records(&p)[0], "after"));
}

#[test]
fn regression_a_piece_changed_by_hand_and_copied_into_a_screen_of_yours_is_a_hand_change() {
    let p = project("rv-c1c");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label");
    let piece = label.split_once('#').unwrap().0.to_owned();
    let text = p.read(&p.ui_rel(&piece)).unwrap();
    let (before, rest) = text.split_once("component GuardedField ").unwrap();
    let by_hand = rest.replacen("text: root.label;", "text: root.label + \" by hand\";", 1);
    assert_ne!(by_hand, rest);
    std::fs::write(
        p.path(&p.ui_rel(&piece)),
        format!("{before}component GuardedField {by_hand}"),
    )
    .unwrap();
    let mine = "crates/mr-gui-ui/ui/yours/backup-check.slint";
    assert!(!hand_warned(&p, mine));
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label + \" by hand\"");
    let chain = vec![MINE.to_owned(), field, label.clone()];
    let look = NewStyle {
        size: Some(17.0),
        ..NewStyle::default()
    };
    own::here(&p, &chain, Aim::Look(&label), |p, h| {
        ops::set_style(p, &h.address(&label), &look, false)
    })
    .unwrap();
    assert!(p.read(mine).unwrap().contains("by hand"));
    ran(&p, &["revert-path", &p.ui_rel(&piece)]);
    assert!(hand_warned(&p, mine));
}

#[test]
fn regression_a_free_file_deleted_by_hand_is_a_finding() {
    let p = project("rv-t1");
    // The art library is not part of the source here; in the real one it is.
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    let f = p.ui_rel("start.slint");
    std::fs::remove_file(p.path(&f)).unwrap();
    agree(&p, "deleted", &[(&f, "bridge"), (&f, "hand")], &[]);
}

/// An edit made in two writes (a piece gets a copy of its own, then the look)
/// is one step, and Undo and Redo take the entries of both writes with it.
#[test]
fn regression_undo_of_a_joined_edit_restores_the_entries() {
    let p = project("rv-t2");
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let t = Tree::load(&p).unwrap();
    let label = in_comp(&t, "GuardedField", "text", "root.label");
    let chain = vec![MINE.to_owned(), field, label.clone()];
    let look = NewStyle {
        size: Some(17.0),
        ..NewStyle::default()
    };
    let before = made_json(&p);
    own::here(&p, &chain, Aim::Look(&label), |p, h| {
        ops::set_style(p, &h.address(&label), &look, false)
    })
    .unwrap();
    let after = made_json(&p);
    assert_ne!(after, before);
    assert!(zone_check(&p).contains("zone check: PASS"));
    ran(&p, &["undo"]);
    assert_eq!(made_json(&p), before);
    ran(&p, &["redo"]);
    assert_eq!(made_json(&p), after);
}

// ---- Writing commands and the rule for manual edits ----

/// Two nudges in a row are one undo step, but not over a change made by hand
/// between them: Undo would take that change away with the nudge.
#[test]
fn walk_a_nudge_after_a_hand_change_is_its_own_undo_step() {
    const F: &str = "crates/mr-gui-ui/ui/yours/mine.slint";
    let p = project("walk-nudge");
    ran(&p, &["new-screen", "Mine"]);
    let at = "yours/mine.slint#YourMineScreen".to_owned();
    let spot = Spot {
        at: Some((40.0, 40.0)),
        ..Spot::default()
    };
    let a = ops::insert_art(&p, &at, "icon-scan", spot)
        .unwrap()
        .address
        .unwrap();
    let by = NewArt {
        by: Some((1.0, 0.0)),
        ..NewArt::default()
    };
    ops::edit_art(&p, &a, &by).unwrap();
    hand(&p, F, "// by hand\n");
    ops::edit_art(&p, &a, &by).unwrap();
    ops::undo(&p).unwrap();
    assert!(p.read(F).unwrap().contains("// by hand"), "after one undo");
    let e = ops::undo(&p).unwrap_err().0;
    assert!(e.contains("was changed outside Studio since"), "{e}");
    assert!(p.read(F).unwrap().contains("// by hand"));
    assert!(hand_warned(&p, F));
}

/// The window copies the words the app shows, which its Rust code gives: a
/// copy made with them over a change by hand is a change by hand too.
#[test]
fn walk_words_the_app_showed_from_a_file_changed_by_hand_stay_a_hand_change() {
    let p = project("walk-seen");
    let t = Tree::load(&p).unwrap();
    let send = t.comp_named("SendScreen").unwrap();
    let title = (0..t.elems.len())
        .find(|&e| t.elems[e].comp == send && t.elems[e].type_name == "PageTitle")
        .unwrap();
    let seen = Seen {
        shown: None,
        texts: vec![copy::SeenText {
            text: "Broadcast now".into(),
            at: vec![t.address(title)],
            field: false,
        }],
        ..Seen::default()
    };
    let yours = |n: &str| format!("crates/mr-gui-ui/ui/yours/{n}.slint");
    // Nothing changed by hand: the copy is Studio's own.
    copy::copy_screen(&p, "round-send", "Clean", Some(&seen)).unwrap();
    assert!(!hand_warned(&p, &yours("clean")));
    // Also a second one: Studio's own records are no change made by hand.
    copy::copy_screen(&p, "round-send", "Again", Some(&seen)).unwrap();
    assert!(!hand_warned(&p, &yours("again")), "a second copy");
    hand(&p, SHELL_WORDS, "// by hand\n");
    // With nothing seen no word of the program is taken.
    copy::copy_screen(&p, "round-send", "Unseen", None).unwrap();
    assert!(!hand_warned(&p, &yours("unseen")));
    copy::copy_screen(&p, "round-send", "Taken", Some(&seen)).unwrap();
    assert!(p.read(&yours("taken")).unwrap().contains("Broadcast now"));
    ran(&p, &["revert-path", SHELL_WORDS]);
    assert!(hand_warned(&p, &yours("taken")));
}

/// Save, load, undo and redo give back a change made by hand as one.
#[test]
fn walk_save_load_undo_and_redo_keep_a_change_unexplained() {
    const F: &str = "crates/mr-gui-ui/ui/yours/mine.slint";
    let p = project("walk-load");
    ran(&p, &["new-screen", "Mine"]);
    hand_at(&p, F, "\"Back\"", "\"Broadcast now\"");
    hand(&p, SHELL_WORDS, "// by hand\n");
    let both = |p: &Project, want: bool, when: &str| {
        for f in [F, SHELL_WORDS] {
            assert_eq!(hand_warned(p, f), want, "{when}: {f}");
        }
    };
    ran(&p, &["save", "v1"]);
    both(&p, true, "saved");
    ran(&p, &["revert-path", F]);
    ran(&p, &["revert-path", SHELL_WORDS]);
    both(&p, false, "put back");
    ran(&p, &["load", "v1"]);
    both(&p, true, "loaded");
    ran(&p, &["undo"]);
    both(&p, false, "load undone");
    ran(&p, &["redo"]);
    both(&p, true, "load redone");
    ran(&p, &["rename-screen", "your-mine", "Yours"]);
    ran(&p, &["undo"]);
    both(&p, true, "rename undone");
    ran(&p, &["redo"]);
    assert!(hand_warned(&p, "crates/mr-gui-ui/ui/yours/yours.slint"));
}

// ----------------------------------------------------------------- P0 step S6

const UI: &str = "crates/mr-gui-ui/ui";
const ROUTE_RS: &str = "crates/refugium-bridge/src/route.rs";
const SHELL_RS: &str = "crates/mr-gui/src/shell.rs";
const WHY: [&str; 2] = ["--override", "why"];

fn with_why<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter().copied().chain(WHY).collect()
}

/// The (path, kind) of each record, in order of path then kind.
fn pairs(r: &[serde_json::Value]) -> Vec<(String, String)> {
    let mut v: Vec<_> = r
        .iter()
        .map(|r| (field(r, "path").to_owned(), field(r, "kind").to_owned()))
        .collect();
    v.sort();
    v
}

/// The findings of a promote; the first also writes `back.slint` (SP-6).
fn promote_pairs(first: bool) -> Vec<(String, String)> {
    let back = format!("{UI}/yours/back.slint");
    let mut v: Vec<(String, String)> = [
        (ROUTE_RS.to_owned(), "route"),
        (SHELL_RS.to_owned(), "glue"),
        (format!("{UI}/bridge.slint"), "route"),
        (format!("{UI}/shell.slint"), "router"),
        (format!("{UI}/shell.slint"), "bridge"),
    ]
    .into_iter()
    .chain(
        first
            .then(|| [(back.clone(), "router"), (back, "bridge")])
            .into_iter()
            .flatten(),
    )
    .map(|(p, k)| (p, k.to_owned()))
    .collect();
    v.sort();
    v
}

/// Two screens of yours, Mine and Other: a button on Start and one on Other
/// open Mine.
fn two_screens(p: &Project) {
    ran(p, &["new-screen", "Mine"]);
    ran(p, &["new-screen", "Other"]);
    ran(
        p,
        &[
            "wire",
            &format!("{START}#StartScreen/node-button"),
            "your-mine",
        ],
    );
    let title = by_words(p, "yours/other.slint", "Other");
    let o = yours::add_piece(p, &title, "button", Place::After).unwrap();
    ran(p, &["wire", &o.address.unwrap(), "your-mine"]);
}

fn title_of(p: &Project, id: &str) -> String {
    let out = ran(p, &["--json", "screens"]);
    let all: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    let s = all.iter().find(|s| s["id"] == id);
    field(s.unwrap_or_else(|| panic!("no screen {id}")), "title").to_owned()
}

/// Every source file that names `word` as a whole name.
fn naming(p: &Project, word: &str) -> Vec<PathBuf> {
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
    source(p)
        .into_iter()
        .filter(|(_, b)| {
            let t = String::from_utf8_lossy(b);
            t.match_indices(word).any(|(i, _)| {
                !part(t[..i].chars().next_back()) && !part(t[i + word.len()..].chars().next())
            })
        })
        .map(|(f, _)| f)
        .collect()
}

fn unchanged_at_3(p: &Project, args: &[&str]) {
    let before = bytes(p);
    let o = mr(p.root(), false, args);
    assert_eq!(o.status.code(), Some(3), "{args:?}: {o:?}");
    assert!(before == bytes(p), "{args:?}: something was written");
}

#[test]
fn promote_screen_is_warned_and_registers_route() {
    let p = project("s6-promote");
    two_screens(&p);
    let unedited = diagnostics(&p);
    unchanged_at_3(&p, &["promote-screen", "your-mine"]);

    // Refused before the Warned question, with and without a reason.
    let original = format!(
        "“{}” is in the app's own screens already.",
        title_of(&p, "tour")
    );
    for (id, line) in [
        ("nope", "There is no screen “nope”."),
        ("tour", original.as_str()),
    ] {
        no(&p, &["promote-screen", id], line);
        no(&p, &with_why(&["promote-screen", id]), line);
    }

    assert!(records(&p).is_empty(), "{:?}", records(&p));
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let r = records(&p);
    assert_eq!(pairs(&r), promote_pairs(true));
    for r in &r {
        assert_eq!(field(r, "reason"), "why", "{r}");
        assert_eq!(field(r, "address"), "", "{r}");
        assert_eq!(
            field(r, "edit"),
            "Put the screen “Mine” in the app's own screens",
            "{r}"
        );
    }
    let read = |f: &str| p.read(&format!("{UI}/{f}")).unwrap();
    assert!(!read("yours/host.slint").contains("mine"));
    assert_eq!(
        naming(&p, "YourScreens.open(\"your-mine\")"),
        [] as [PathBuf; 0]
    );
    for f in ["start.slint", "yours/other.slint"] {
        let t = read(f);
        assert!(
            t.contains("{ YourRoutes.open(Route.your-mine); }"),
            "{f}: {t}"
        );
        assert!(t.contains("import { YourRoutes } from"), "{f}: {t}");
    }
    let mine = read("yours/mine.slint");
    assert!(mine.contains("clicked => { YourRoutes.back(); }"), "{mine}");
    assert!(!mine.contains("YourScreens"), "{mine}");
    assert!(read("yours/other.slint").contains("YourScreens.back();"));
    let back = read("yours/back.slint");
    assert!(back.contains("export global YourRoutes {"), "{back}");
    assert_eq!(back.matches("YourScreens.leave(to);").count(), 2, "{back}");
    assert_eq!(diagnostics(&p), unedited);
    assert!(zone_check(&p).contains("zone check: PASS"));

    // The button on Other reaches it, and it opens with no screen of yours
    // shown: `YourRoutes.open` leaves them.
    let t = Tree::load(&p).unwrap();
    let all = reach::reach(&p, &t).unwrap();
    let mine = all.iter().find(|r| r.id == "your-mine").unwrap();
    assert!(mine.ways.iter().any(|w| w.on == "Other"), "{:?}", mine.ways);
    assert!(read("yours/nav.slint").contains("current = \"\";"));

    // Promoted before.
    let line = "“Mine” is in the app's own screens already.";
    no(&p, &["promote-screen", "your-mine"], line);
    no(&p, &with_why(&["promote-screen", "your-mine"]), line);

    // A later promote writes no `back.slint`: five records.
    ran(&p, &with_why(&["promote-screen", "your-other"]));
    let now = records(&p);
    assert_eq!(pairs(&now[7..]), promote_pairs(false));
    assert_eq!(diagnostics(&p), unedited);
    assert!(zone_check(&p).contains("zone check: PASS"));
}

#[test]
fn promoted_screen_is_renamed_and_deleted() {
    let p = project("s6-renamed");
    two_screens(&p);
    let unedited = diagnostics(&p);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    ran(&p, &with_why(&["promote-screen", "your-other"]));
    ran(&p, &["new-screen", "Plain"]);

    // A screen not promoted: only `yours/`, no question, no record.
    let (before, n) = (source(&p), records(&p).len());
    ran(&p, &["rename-screen", "your-plain", "Simple"]);
    let now = source(&p);
    for f in before.keys().chain(now.keys()) {
        if before.get(f) != now.get(f) {
            assert!(f.starts_with(p.path(&format!("{UI}/yours"))), "{f:?}");
        }
    }
    assert_eq!(records(&p).len(), n);

    let want = [
        (format!("{UI}/bridge.slint"), "route"),
        (format!("{UI}/shell.slint"), "bridge"),
        (format!("{UI}/shell.slint"), "router"),
        (SHELL_RS.to_owned(), "glue"),
        (ROUTE_RS.to_owned(), "route"),
    ]
    .map(|(f, k)| (f, k.to_owned()));
    for (args, old) in [
        (
            &["rename-screen", "your-mine", "Yours"][..],
            ["your-mine", "YourMine", "YourMineScreen"],
        ),
        (
            &["delete-screen", "your-yours"][..],
            ["your-yours", "YourYours", "YourYoursScreen"],
        ),
    ] {
        unchanged_at_3(&p, args);
        let n = records(&p).len();
        ran(&p, &with_why(args));
        // A rename leaves the window's uses of `ShellBridge` as they were.
        let want: Vec<_> = want
            .iter()
            .filter(|(f, k)| {
                args[0] == "delete-screen" || !(f.ends_with("shell.slint") && k == "bridge")
            })
            .cloned()
            .collect();
        assert_eq!(pairs(&records(&p)[n..]), want, "{args:?}");
        for w in old {
            assert_eq!(naming(&p, w), [] as [PathBuf; 0], "{args:?}: {w}");
        }
        assert_eq!(diagnostics(&p), unedited, "{args:?}");
        assert!(zone_check(&p).contains("zone check: PASS"), "{args:?}");
        assert!(p.ui("yours/back.slint").exists(), "{args:?}");
    }

    // The last promoted screen takes `back.slint` with it.
    ran(&p, &with_why(&["delete-screen", "your-other"]));
    assert!(!p.ui("yours/back.slint").exists());
    for w in ["YourRoutes", "your-other", "YourOtherScreen"] {
        assert_eq!(naming(&p, w), [] as [PathBuf; 0], "{w}");
    }
    assert_eq!(diagnostics(&p), unedited);
    assert!(zone_check(&p).contains("zone check: PASS"));
}

/// The wallet with the route enum, the window, the route file, the router file
/// and the folder of Your screens under other names, committed as the base.
fn s6_moved(name: &str) -> Project {
    let p = project(name);
    let root = p.root().to_path_buf();
    let mv = |a: &str, b: &str| {
        std::fs::create_dir_all(root.join(b).parent().unwrap()).unwrap();
        std::fs::rename(root.join(a), root.join(b)).unwrap();
    };
    mv(&format!("{UI}/bridge.slint"), &format!("{UI}/seam.slint"));
    mv(&format!("{UI}/shell.slint"), &format!("{UI}/frame.slint"));
    mv(
        &format!("{UI}/yours/host.slint"),
        &format!("{UI}/pages/own/holder.slint"),
    );
    mv(
        &format!("{UI}/yours/nav.slint"),
        &format!("{UI}/pages/own/nav.slint"),
    );
    std::fs::remove_dir(root.join(UI).join("yours")).unwrap();
    mv(ROUTE_RS, "crates/refugium-bridge/src/paths.rs");
    mv(SHELL_RS, "crates/mr-gui/src/router.rs");
    fn relink(d: &Path) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let f = e.path();
            if f.is_dir() {
                relink(&f);
                continue;
            }
            if f.extension().is_none_or(|x| x != "slint") {
                continue;
            }
            let was = std::fs::read_to_string(&f).unwrap();
            let mut t = was.clone();
            if f.parent().unwrap().ends_with("pages/own") {
                t = t.replace("\"../", "\"../../");
            }
            for (a, b) in [
                ("bridge.slint\"", "seam.slint\""),
                ("shell.slint\"", "frame.slint\""),
                ("yours/host.slint\"", "pages/own/holder.slint\""),
                ("yours/nav.slint\"", "pages/own/nav.slint\""),
            ] {
                t = t.replace(a, b);
            }
            if t != was {
                std::fs::write(&f, t).unwrap();
            }
        }
    }
    relink(&root.join(UI));
    let mut t = p.read("studio-base.toml").unwrap();
    for (from, to) in [
        ("yours_dir = \"yours\"", "yours_dir = \"pages/own\""),
        ("yours/host.slint", "pages/own/holder.slint"),
        ("\"bridge.slint\"", "\"seam.slint\""),
        ("\"shell.slint\"", "\"frame.slint\""),
        ("src/route.rs", "src/paths.rs"),
        ("crates/mr-gui/src/shell.rs", "crates/mr-gui/src/router.rs"),
    ] {
        assert!(t.contains(from), "{from}");
        t = t.replace(from, to);
    }
    std::fs::write(root.join("studio-base.toml"), t).unwrap();
    git(&root, &["add", "-A", "--", "crates", "studio-base.toml"]);
    git(&root, &["commit", "-qm", "moved"]);
    let dir = root.file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(&root, &["update-ref", &at, "HEAD"]);
    Project::open(&root).unwrap_or_else(|e| panic!("the moved copy did not open: {e}"))
}

#[test]
fn promote_follows_the_manifest_paths() {
    let p = s6_moved("s6-moved");
    let unedited = diagnostics(&p);
    let plain = diagnostics(&project("s6-moved-plain"));
    assert_eq!(unedited.len(), plain.len(), "{unedited:#?}");
    let read = |f: &str| p.read(&format!("{UI}/{f}")).unwrap();
    let paths = "crates/refugium-bridge/src/paths.rs";
    let router = "crates/mr-gui/src/router.rs";

    ran(&p, &["new-screen", "Mine"]);
    assert!(read("pages/own/holder.slint").contains("your-mine"));
    let back = by_words(&p, "pages/own/mine.slint", "Back");
    ran(&p, &["new-screen", "Other"]);
    ran(&p, &["wire", &back, "tour"]);
    let mine = read("pages/own/mine.slint");
    assert!(
        mine.contains("import { Route } from \"../../seam.slint\";"),
        "{mine}"
    );
    ran(&p, &["undo"]);

    // The texts that name the two Rust files name the copies.
    let broken = |file: &str, from: &str, to: &str, args: &[&str], says: &str| {
        let was = p.read(file).unwrap();
        hand_at(&p, file, from, to);
        no(&p, &with_why(args), says);
        std::fs::write(p.path(file), was).unwrap();
    };
    let promote = ["promote-screen", "your-mine"];
    let cannot = "Studio cannot add a screen to this source";
    broken(
        paths,
        "pub const ALL",
        "pub const EVERY",
        &promote,
        &format!("{cannot}: paths.rs is not laid out as it knows."),
    );
    broken(
        router,
        "fn from_ui",
        "fn back_from_ui",
        &promote,
        &format!("{cannot}: router.rs is not laid out as it knows."),
    );

    ran(&p, &with_why(&promote));
    assert!(
        p.read(paths)
            .unwrap()
            .contains("Route::YourMine => \"Mine\",")
    );
    let shell = p.read(router).unwrap();
    assert!(shell.contains("Route::YourMine => ui::Route::YourMine,"));
    assert!(shell.contains("ui::Route::YourMine => Route::YourMine,"));
    assert!(read("seam.slint").contains("your-mine,"));
    let frame = read("frame.slint");
    assert!(frame.contains("if ShellBridge.route == Route.your-mine: YourMineScreen { }"));
    assert!(frame.contains("import { YourMineScreen } from \"pages/own/mine.slint\";"));
    let back = read("pages/own/back.slint");
    assert!(
        back.contains("import { Route, ShellBridge } from \"../../seam.slint\";"),
        "{back}"
    );
    assert!(
        back.contains("import { YourScreens } from \"nav.slint\";"),
        "{back}"
    );
    for f in [
        ROUTE_RS,
        SHELL_RS,
        &format!("{UI}/bridge.slint"),
        &format!("{UI}/shell.slint"),
    ] {
        assert!(!p.path(f).exists(), "{f}");
    }
    assert_eq!(diagnostics(&p), unedited);

    let delete = ["delete-screen", "your-mine"];
    broken(
        paths,
        "pub const ALL: [Route; ",
        "pub const EVERY: [Route; ",
        &delete,
        "paths.rs has no list of every route.",
    );
    broken(
        paths,
        "pub const ALL: [Route; ",
        "pub const ALL: [Route; 0 + ",
        &delete,
        "paths.rs counts its routes in a way Studio does not know.",
    );
    ran(&p, &with_why(&delete));
    assert_eq!(naming(&p, "your-mine"), [] as [PathBuf; 0]);
    assert_eq!(diagnostics(&p), unedited);
}

#[test]
fn help_names_promote_screen() {
    let o = studio().arg("--help").output().unwrap();
    let help = String::from_utf8(o.stdout).unwrap();
    let block = "  rename-screen SCREEN NAME | delete-screen SCREEN\n  \
                 promote-screen SCREEN --override WHY\n                                   \
                 put a screen of yours in the app's own screens\n                                   \
                 it then counts as a funds screen\n";
    assert!(help.contains(block), "{help}");
}

/// Every promote's answer ends with the line about the funds mark, also
/// when the wallet's own list already says the screen is none.
#[test]
fn s7_promote_answer_ends_with_the_funds_line() {
    const LINE: &str = "It counts as a funds screen until the wallet's own list names it, \
                        so the wallet team reviews it.\n";
    let p = project("s7-funds-line");
    two_screens(&p);
    let out = ran(&p, &with_why(&["promote-screen", "your-mine"]));
    assert!(out.ends_with(LINE), "{out}");
    let p = rebase_manifest(&p, |m| {
        funds_list(&m, "not_screens", None, Some("your-other"))
    });
    let out = ran(&p, &with_why(&["promote-screen", "your-other"]));
    assert!(out.ends_with(LINE), "{out}");
}

#[test]
fn engine_names_no_wallet_crate() {
    let pattern = "crates/|mr-gui|refugium-(view|words|bridge|node)|route\\.rs|shell\\.rs|\
                   bridge\\.slint|shell\\.slint|FUNDS_WORDS|RUST_DIRS|GUARDS";
    for (dir, allowed) in [("studio/engine/src", 2), ("studio/window/src", 0)] {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(repo())
            .args(["grep", "-nE", pattern, "--", dir])
            .output()
            .unwrap();
        assert!(matches!(o.status.code(), Some(0 | 1)), "{o:?}");
        let code: Vec<String> = String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .filter(|l| {
                !l.splitn(3, ':')
                    .nth(2)
                    .unwrap()
                    .trim_start()
                    .starts_with("//")
            })
            .map(str::to_owned)
            .collect();
        let (kept, other): (Vec<_>, Vec<_>) = code
            .into_iter()
            .partition(|l| l.contains("trim_start_matches(\"crates/\")"));
        assert_eq!(other, [] as [String; 0], "{dir}");
        assert_eq!(kept.len(), allowed, "{dir}: {kept:?}");
    }
}

// Rows of the S6 brief that SP-12 does not name.

#[test]
fn s6_promote_is_refused_on_an_unclassified_project() {
    let p = project("s6-unclassified");
    ran(&p, &["new-screen", "Mine"]);
    let p = rebase_manifest(&p, |m| funds_list(&m, "screens", Some("round-send"), None));
    let says = unclassified("round-send");
    no(&p, &["promote-screen", "your-mine"], &says);
    no(&p, &with_why(&["promote-screen", "your-mine"]), &says);
}

#[test]
fn s6_promote_does_not_take_in_an_unexplained_change() {
    let p = project("s6-unexplained");
    ran(&p, &["new-screen", "Mine"]);
    hand_at(&p, ROUTE_RS, "=> \"Overview\",", "=> \"Look\",");
    for args in [
        vec!["promote-screen", "your-mine"],
        with_why(&["promote-screen", "your-mine"]),
    ] {
        let before = bytes(&p);
        let (code, out) = cli(&p, &args);
        assert_eq!(out, not_made_earlier(&p, ROUTE_RS));
        assert_eq!(code, Some(3));
        assert!(before == bytes(&p), "something was written");
    }
}

#[test]
fn s6_promoted_screen_is_a_funds_screen() {
    let p = project("s6-funds");
    two_screens(&p);
    let title = by_words(&p, "yours/mine.slint", "Mine");
    yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let items = |p: &Project| -> Vec<bool> {
        let all = export::items(p).unwrap();
        let v: Vec<bool> = all
            .iter()
            .filter(|i| i.screen == "Mine")
            .map(|i| i.funds)
            .collect();
        assert!(!v.is_empty(), "{all:#?}");
        v
    };
    assert!(!marked(&funds_of(&p), "your-mine"));
    assert!(items(&p).iter().all(|f| !f));

    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    assert!(marked(&funds_of(&p), "your-mine"));
    assert!(!marked(&funds_of(&p), "your-other"));
    assert!(items(&p).iter().all(|f| *f));
    // A copy of it is one too.
    ran(&p, &["copy-screen", "your-mine", "Again"]);
    assert!(marked(&funds_of(&p), "your-again"));

    // Undo takes the mark away; redo brings it back.
    ran(&p, &["undo"]);
    ran(&p, &["undo"]);
    assert!(!marked(&funds_of(&p), "your-mine"));
    assert!(items(&p).iter().all(|f| !f));
    ran(&p, &["redo"]);
    assert!(marked(&funds_of(&p), "your-mine"));

    // The wallet's own manifest classifies it.
    let p = rebase_manifest(&p, |m| {
        funds_list(&m, "not_screens", None, Some("your-mine"))
    });
    assert!(!marked(&funds_of(&p), "your-mine"));
    let p = rebase_manifest(&p, |m| funds_list(&m, "screens", None, Some("your-mine")));
    assert!(marked(&funds_of(&p), "your-mine"));
}

/// The line `load` and `delete-screen` add for a hand change they took away.
fn took_away(file: &str) -> String {
    format!("This also took away the hand change in {file}. Undo brings it back.\n")
}

#[test]
fn s6_load_says_which_hand_change_it_took_away() {
    let file = format!("{UI}/yours/mine.slint");
    let p = project("s6-load-hand");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &["save", "v1"]);
    hand_at(&p, &file, "\"Back\"", "\"Broadcast now\"");
    hand(&p, SHELL_WORDS, "// by hand\n");
    let was = source(&p);
    let out = ran(&p, &["load", "v1"]);
    let lines = format!("{}{}", took_away(&file), took_away(SHELL_WORDS));
    assert!(
        out.starts_with(&format!("Loaded version “v1”.\n{lines}")),
        "{out}"
    );
    ran(&p, &["undo"]);
    assert!(was == source(&p), "undo brings the hand changes back");
    // With no hand change there is no line.
    ran(&p, &["revert-path", SHELL_WORDS]);
    ran(&p, &["load", "v1"]);
    ran(
        &p,
        &[
            "style",
            &by_words(&p, "yours/mine.slint", "Mine"),
            "--size",
            "19",
        ],
    );
    let out = ran(&p, &["load", "v1"]);
    assert!(!out.contains("hand change"), "{out}");
}

#[test]
fn s6_delete_screen_says_which_hand_change_it_took_away() {
    let file = format!("{UI}/yours/mine.slint");
    let p = project("s6-delete-hand");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &["new-screen", "Clean"]);
    hand_at(&p, &file, "\"Back\"", "\"Broadcast now\"");
    let out = ran(&p, &["delete-screen", "your-clean"]);
    assert!(!out.contains("hand change"), "{out}");
    let was = source(&p);
    let out = ran(&p, &["delete-screen", "your-mine"]);
    assert!(
        out.starts_with(&format!("Deleted the screen “Mine”.\n{}", took_away(&file))),
        "{out}"
    );
    ran(&p, &["undo"]);
    assert!(was == source(&p), "undo brings the hand change back");
}

#[test]
fn s6_a_renamed_promoted_screen_keeps_its_unexplained_change() {
    let p = project("s6-rename-hand");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let file = format!("{UI}/yours/mine.slint");
    hand_at(&p, &file, "\"Back\"", "\"Broadcast now\"");
    assert!(hand_warned(&p, &file), "changed by hand");
    ran(&p, &with_why(&["rename-screen", "your-mine", "Third"]));
    assert!(
        hand_warned(&p, &format!("{UI}/yours/third.slint")),
        "renamed"
    );
}

#[test]
fn s6_the_screen_note_goes_with_a_promoted_screen() {
    let p = project("s6-note");
    ran(&p, &["new-screen", "Mine"]);
    let address = |p: &Project| {
        let out = ran(p, &["--json", "screens"]);
        let all: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
        let s = all.iter().find(|s| s["id"] == "your-mine").unwrap();
        field(s, "address").to_owned()
    };
    let was = address(&p);
    ran(&p, &["note", &was, "look here"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let now = address(&p);
    assert_ne!(was, now);
    let notes: Vec<(String, String)> = ops::notes(&p)
        .into_iter()
        .map(|n| (n.address, n.text))
        .collect();
    assert_eq!(notes, [(now, "look here".to_owned())]);
}

/// A line put above a copy's header by hand keeps its first form.
#[test]
fn a_line_above_the_header_keeps_the_work_orders_changes() {
    let p = project("first-form-above");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    let f = "crates/mr-gui-ui/ui/yours/send-two.slint";
    hand_at(&p, f, "\"Sample words\"", "\"Sign at once\"");
    let was = p.read(f).unwrap();
    for top in ["\n", "/* mine */\n"] {
        std::fs::write(p.path(f), format!("{top}{was}")).unwrap();
        let d = studio_engine::export::differences(&p, "your-send-two").unwrap();
        assert!(
            d.known && d.changes.len() == 1,
            "{top:?}: {} {}",
            d.known,
            d.changes.len()
        );
    }
}

// ---------------------------------------------------------------------- S7

/// A build command that makes the program without cargo.
const STUB_BUILD: &str = "build = [\"sh\", \"-c\", 'mkdir -p \"$CARGO_TARGET_DIR/release\" && : > \"$CARGO_TARGET_DIR/release/mr-gui\"']";

/// A project whose builds are stubs. The art library is not part of the
/// source here, as the real source's own files are not new ones.
fn s7_project(name: &str) -> Project {
    let p = project(name);
    // What an earlier run built.
    let _ = std::fs::remove_dir_all(
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-studio-{name}/builds")),
    );
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    versions::mark_original(&p).unwrap();
    rebase_manifest(&p, |m| swap(&m, BUILD_LINE, STUB_BUILD))
}

/// The zone check script of the project's base becomes `script`, or goes.
fn s7_base_script(p: &Project, script: Option<&str>) -> Project {
    let file = "scripts/studio-zone-check.sh";
    match script {
        Some(s) => std::fs::write(p.path(file), s).unwrap(),
        None => std::fs::remove_file(p.path(file)).unwrap(),
    }
    git(p.root(), &["add", "-A", "--", file]);
    git(p.root(), &["commit", "-qm", "script", "--", file]);
    let dir = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let at = format!("refs/studio-base/{}", studio_engine::art::slug(&dir));
    git(p.root(), &["update-ref", &at, "HEAD"]);
    Project::open(p.root()).unwrap()
}

/// Whether a build of `name` of this project left a folder.
fn s7_built(p: &Project, name: &str) -> bool {
    let n = p.root().file_name().unwrap().to_string_lossy().into_owned();
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("own-{n}/builds/{name}/mr-gui"))
        .exists()
}

fn s7_report(p: &Project, name: &str) -> String {
    let n = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let f =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{n}/builds/{name}/report.md"));
    std::fs::read_to_string(f).unwrap()
}

/// Save what there is as `v1` and build it: the exit and what was said.
fn s7_save_build(p: &Project) -> (Option<i32>, String) {
    ran(p, &["save", "v1"]);
    cli(p, &["build", "v1"])
}

const S7_FAILED: &str = "Not built: the zone check failed.\n";

fn s7_no_override(path: &str, kind: &str) -> String {
    format!("WARNED {path} ({kind}): changed without an override\n")
}

fn s7_keep(p: &Project, path: &str) -> String {
    format!(
        "  To keep it, run: {} confirm {path} --override \"WHY\"\n",
        cmd_of(p)
    )
}

fn s7_then_save(p: &Project) -> String {
    format!(
        "Then save the version again ({} save \"v1\") and build it.\n",
        cmd_of(p)
    )
}

#[test]
fn build_refuses_on_zone_check_failure() {
    let p = s7_project("s7-refuse-core");
    hand(&p, CORE_FILE, "// by hand\n");
    let want = format!("{S7_FAILED}CORE {CORE_FILE}: changed, and Studio never changes the core\n");
    assert_eq!(s7_save_build(&p), (Some(2), want));
    assert!(!s7_built(&p, "v1"));

    let p = s7_project("s7-refuse-warned");
    hand(&p, SAVE_LOAD, "// by hand\n");
    let want = format!(
        "{S7_FAILED}{}{}{}",
        s7_no_override(SAVE_LOAD, "secret"),
        s7_keep(&p, SAVE_LOAD),
        s7_then_save(&p)
    );
    assert_eq!(s7_save_build(&p), (Some(3), want.clone()));
    assert!(!s7_built(&p, "v1"));

    // The project's own copy of the script has no say.
    std::fs::write(
        p.path("scripts/studio-zone-check.sh"),
        "#!/usr/bin/env bash\necho 'zone check: PASS (0 files: 0 free, 0 warned with a reason)'\n",
    )
    .unwrap();
    git(
        p.root(),
        &[
            "commit",
            "-qm",
            "mine",
            "--",
            "scripts/studio-zone-check.sh",
        ],
    );
    // Changing it is itself a change to the core.
    let want = want.replace(
        "Then save the version again",
        "CORE scripts/studio-zone-check.sh: changed, and Studio never changes the core\nThen save the version again",
    );
    assert_eq!(s7_save_build(&p), (Some(2), want));
    assert!(!s7_built(&p, "v1"));
}

/// Run one printed command as printed, from another folder.
fn s7_follow(line: &str) {
    let other = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s7 elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let o = std::process::Command::new("sh")
        .arg("-c")
        .arg(line)
        .current_dir(other)
        .env_remove("STUDIO_PROJECTS")
        .env_remove("STUDIO_PROJECT")
        .env_remove("STUDIO_CLI")
        .env("STUDIO_NO_RUST_CHECK", "1")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{line}: {o:?}");
}

/// The commands a refused build prints, in the order printed.
fn s7_printed(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            l.split_once("run: ").map(|x| x.1.to_owned()).or_else(|| {
                l.strip_prefix("Then save the version again (")?
                    .strip_suffix(") and build it.")
                    .map(str::to_owned)
            })
        })
        .collect()
}

#[test]
fn build_advice_can_be_followed() {
    let p = s7_project("s7-advice now");
    hand(&p, SAVE_LOAD, "// by hand\n");
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    let printed = s7_printed(&out);
    assert_eq!(printed.len(), 2, "{out}");
    printed.iter().for_each(|l| s7_follow(l));
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(0), "{out}");

    // After one more edit the version is not the project as it is.
    let p = s7_project("s7-advice old");
    hand(&p, SAVE_LOAD, "// by hand\n");
    ran(&p, &["save", "v1"]);
    let (id, _) = slint_words(&p, SEND, false);
    ran(&p, &["text", &id, "Plain words", "--override", "r"]);
    let (code, out) = cli(&p, &["build", "v1"]);
    let cmd = cmd_of(&p);
    let want = format!(
        "{S7_FAILED}{}This version is not the project as it is now. To keep these changes, save what you have now as a version if you want it, run {cmd} load \"v1\", then {cmd} confirm <path> --override \"WHY\" for each path above, then save it again and build it.\n",
        s7_no_override(SAVE_LOAD, "secret"),
    );
    assert_eq!((code, out), (Some(3), want));
    ran(&p, &["save", "newer"]);
    s7_follow(&format!("{cmd} load \"v1\""));
    s7_follow(&format!("{cmd} confirm {SAVE_LOAD} --override \"WHY\""));
    s7_follow(&format!("{cmd} save \"v1\""));
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(0), "{out}");

    // Two findings of one file: one confirm line, after the second.
    let p = s7_project("s7-advice two");
    let (_, words) = slint_words(&p, SEND, false);
    hand_at(&p, SEND, &format!(": \"{words}\""), ": \"Words by hand\"");
    let (code, out) = s7_save_build(&p);
    let want = format!(
        "{S7_FAILED}{}{}{}{}",
        s7_no_override(SEND, "funds-words"),
        s7_no_override(SEND, "hand"),
        s7_keep(&p, SEND),
        s7_then_save(&p)
    );
    assert_eq!((code, out.clone()), (Some(3), want));
    s7_printed(&out).iter().for_each(|l| s7_follow(l));
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn a_hand_made_screen_file_is_a_finding() {
    let p = s7_project("s7-hand screen");
    let screen = format!("{UI}/yours/x.slint");
    let art = format!("{UI}/studio-art/by-hand.svg");
    std::fs::write(
        p.path(&screen),
        "import { SendBridge as SB } from \"../bridge.slint\";\n\
         export component XScreen { Text { text: SB.from-label; } }\n",
    )
    .unwrap();
    std::fs::create_dir_all(p.path(&format!("{UI}/studio-art"))).unwrap();
    std::fs::write(
        p.path(&art),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n",
    )
    .unwrap();
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    let warned: Vec<&str> = out.lines().filter(|l| l.starts_with("WARNED ")).collect();
    assert_eq!(
        warned,
        [
            s7_no_override(&art, "hand").trim_end(),
            s7_no_override(&screen, "hand").trim_end()
        ],
        "{out}"
    );

    let p = s7_project("s7-studio screen");
    ran(&p, &["new-screen", "Made"]);
    let a = by_words(&p, START, "Where are you starting?");
    ran(&p, &["art-in", &a, "calendar-shield-ink"]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn hand_reworded_warning_refuses_build() {
    let p = s7_project("s7-reworded");
    let wizard = "crates/refugium-words/src/wizard.rs";
    hand_at(&p, wizard, "overwrite failed;", "overwrite fine;");
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(&s7_no_override(wizard, "hand")), "{out}");
    ran(&p, &["confirm", wizard, "--override", "reworded"]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    assert!(
        report.contains("## Zone check\n\nzone check: PASS ("),
        "{report}"
    );
}

/// The line the reports give a record.
fn s7_record(r: &serde_json::Value, phrase: &str) -> String {
    format!(
        "- {} — {phrase} ({}): {} [not known, counts as an agent, {}, {at}; to confirm]\n  \
         Written by not known, counts as an agent, on the command line, {at}: “{}”\n",
        field(r, "edit"),
        field(r, "path"),
        field(r, "reason"),
        field(r, "via"),
        field(r, "reason"),
        at = field(r, "at"),
    )
}

/// A person confirms every reason that waits: no export leaves with one to
/// confirm (the spec 9.3).
fn confirm_all(p: &Project) {
    loop {
        let waiting = ran(p, &["reasons", "to-confirm", "--json"]);
        let waiting: Vec<serde_json::Value> = serde_json::from_str(&waiting).unwrap();
        let Some(r) = waiting.first() else { return };
        let args = ["confirm-reason", field(r, "id"), "--person", "Pat"];
        let o = mr_command(p.root(), false, &args)
            .env("STUDIO_TERMINAL", "1")
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
    }
}

/// An export's markdown, written by the engine with pictures that are stubs.
fn s7_export(p: &Project, screen: Option<&str>) -> String {
    let mut asked = vec![];
    let mut shots = stub_shots(&mut asked);
    let x = match screen {
        None => export::todo(p, "list", &mut shots),
        Some(s) => export::work_order(p, s, "order", &mut shots),
    };
    std::fs::read_to_string(x.unwrap().markdown).unwrap()
}

#[test]
fn overrides_show_in_report_and_exports() {
    let p = s7_project("s7-sections");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    let none = "## Overrides in this build\n\nNone.\n";
    for screen in [None, Some("your-send-two")] {
        let md = s7_export(&p, screen);
        assert!(md.contains(none), "{md}");
    }
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    let want = "\n## Overrides: Warned edits made anyway, with the reason given\n\nNone.\n\n## Zone check\n\nzone check: PASS (";
    assert!(report.contains(want), "{report}");

    hand(&p, SAVE_LOAD, "// by hand\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "mine"]);
    let r = records(&p);
    assert_eq!(r.len(), 1, "{r:?}");
    let line = s7_record(
        &r[0],
        "the wallet program's code that handles passwords and passphrases",
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    let want = format!(
        "\n## Overrides: Warned edits made anyway, with the reason given\n\n{line}\n## Zone check\n\nzone check: PASS ("
    );
    assert!(report.contains(&want), "{report}");
    let flags = report.find("## Flags").unwrap();
    assert!(flags < report.find("## Overrides").unwrap());
    // The report is of the saved version: a record made after the save does
    // not appear in it.
    hand(&p, SHELL_WORDS, "// by hand, later\n");
    ran(&p, &["confirm", SHELL_WORDS, "--override", "later"]);
    ran(&p, &["build", "v1"]);
    let after = s7_report(&p, "v1");
    assert!(after.contains(&want), "{after}");
    assert!(!after.contains("later"), "{after}");
    // No export leaves with a reason to confirm (the spec 9.3); a person does.
    let waiting = |screen: Option<&str>| {
        let shots = &mut |_: &[export::Shot]| vec![];
        match screen {
            None => export::todo(&p, "list", shots),
            Some(s) => export::work_order(&p, s, "order", shots),
        }
    };
    for screen in [None, Some("your-send-two")] {
        let stop = waiting(screen).unwrap_err().0;
        assert!(stop.starts_with("Not handed over: 2 reasons "), "{stop}");
    }
    for r in records(&p) {
        let args = ["confirm-reason", field(&r, "id"), "--person", "Pat"];
        let o = mr_command(p.root(), false, &args)
            .env("STUDIO_TERMINAL", "1")
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
    }
    let line = line.lines().next().unwrap();
    let line = line.replace("; to confirm]", "; confirmed]");
    for screen in [None, Some("your-send-two")] {
        let md = s7_export(&p, screen);
        let want = format!("## Overrides in this build\n\n{line}");
        assert!(md.contains(&want), "{md}");
    }
}

/// The line of an export's head that gives the zone check, and the line
/// before it.
fn s7_head(md: &str) -> (&str, &str) {
    let lines: Vec<&str> = md.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("zone check: "))
        .unwrap_or_else(|| panic!("no zone line in {md}"));
    (lines[at - 1], lines[at])
}

#[test]
fn exports_carry_the_zone_line() {
    let p = s7_project("s7-zone line");
    own_builds("s7-zone-line");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    // A second export does not count the first one's files.
    for screen in [None, Some("your-send-two")] {
        let md = s7_export(&p, screen);
        let (before, line) = s7_head(&md);
        assert!(before.starts_with(export::NOT_TRIED), "{md}");
        assert!(line.starts_with("zone check: PASS ("), "{md}");
    }
    fake_build(&p, &own_builds("s7-zone-tried"), "v1");
    let md = s7_export(&p, None);
    let (before, line) = s7_head(&md);
    assert!(before.starts_with("Tried in the build of "), "{md}");
    assert!(line.starts_with("zone check: PASS ("), "{md}");

    hand(&p, CORE_FILE, "// by hand\n");
    for screen in [None, Some("your-send-two")] {
        let md = s7_export(&p, screen);
        assert_eq!(s7_head(&md).1, "zone check: FAIL (1 problems)", "{md}");
    }
}

#[test]
fn zone_check_could_not_run() {
    let p = s7_project("s7-could not");
    own_builds("s7-could-not");
    ran(&p, &["save", "v1"]);
    let could_not = |why: &str| format!("Not built: the zone check could not run ({why}).\n");
    let stopped = "the zone check stopped without an answer";
    let gone = "scripts/studio-zone-check.sh is not in the project's base";
    let legs: [(Option<&str>, &str); 7] = [
        (
            Some("echo first >&2\necho boom two >&2\nexit 2\n"),
            "boom two",
        ),
        (Some("echo boom three >&2\nexit 3\n"), "boom three"),
        (Some("exit 1\n"), stopped),
        (Some("exit 0\n"), stopped),
        (
            Some("echo 'CORE a: changed'\necho 'zone check: FAIL (2 problems)'\nexit 1\n"),
            stopped,
        ),
        (Some("kill -9 $$\n"), stopped),
        (None, gone),
    ];
    let mut p = p;
    for (script, why) in legs {
        p = s7_base_script(&p, script);
        ran(&p, &["save", "v1"]);
        assert_eq!(
            cli(&p, &["build", "v1"]),
            (Some(1), could_not(why)),
            "{script:?}"
        );
        assert!(!s7_built(&p, "v1"));
        let md = s7_export(&p, None);
        assert_eq!(s7_head(&md).1, "zone check: could not run", "{md}");
    }

    // A script that does answer, with a problem, is a failed check.
    let p = s7_base_script(
        &p,
        Some("echo 'CORE a: changed'\necho 'zone check: FAIL (1 problems)'\nexit 1\n"),
    );
    let want = format!("{S7_FAILED}CORE a: changed\n");
    assert_eq!(s7_save_build(&p), (Some(2), want));

    // The real script where there is no python3.
    let p = s7_project("s7-no python");
    ran(&p, &["save", "v1"]);
    let bin = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s7-bin");
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    for tool in ["git", "bash"] {
        let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|d| d.join(tool))
            .find(|f| f.is_file())
            .unwrap();
        std::os::unix::fs::symlink(found, bin.join(tool)).unwrap();
    }
    let o = studio()
        .args(["build", "v1", "--project"])
        .arg(p.root())
        .env("PATH", &bin)
        .env("STUDIO_BUILDS", bin.join("builds"))
        .output()
        .unwrap();
    assert_eq!(
        (o.status.code(), String::from_utf8(o.stdout).unwrap()),
        (
            Some(1),
            could_not("studio-zone-check: cannot run: python3 not found")
        )
    );
    assert!(!bin.join("builds/v1").exists());
}

#[test]
fn s7_a_version_from_before_the_newest_source_is_not_built() {
    let p = s7_project("s7-older");
    ran(&p, &["save", "v1"]);
    let p = rebase_manifest(&p, |m| {
        swap(&m, "name = \"Refugium Wallet\"", "name = \"W\"")
    });
    let cmd = cmd_of(&p);
    let want = format!(
        "Not built: version “v1” was saved before the newest wallet source came into the project. To build it, save what you have now as a version if you want it, run {cmd} load \"v1\", then save it again and build it.\n"
    );
    assert_eq!(cli(&p, &["build", "v1"]), (Some(1), want));
    assert!(!s7_built(&p, "v1"));
}

#[test]
fn s7_a_new_file_outside_crates_is_found() {
    let p = s7_project("s7-outside");
    std::fs::create_dir_all(p.path("notes/deep")).unwrap();
    std::fs::write(p.path("notes/deep/mine.txt"), "by hand\n").unwrap();
    let md = s7_export(&p, None);
    assert_eq!(s7_head(&md).1, "zone check: FAIL (1 problems)", "{md}");
}

/// The build of what there is refuses `path` as changed by hand, and the
/// export says the check failed.
fn s7_refused_by_hand(p: &Project, path: &str) {
    let (code, out) = s7_save_build(p);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(&s7_no_override(path, "hand")), "{out}");
    assert!(!s7_built(p, "v1"));
    let md = s7_export(p, None);
    assert!(s7_head(&md).1.starts_with("zone check: FAIL ("), "{md}");
}

#[test]
fn s7_a_hand_change_that_moved_is_still_refused() {
    let mine = format!("{UI}/yours/mine.slint");
    let start = |name: &str| {
        let p = s7_project(name);
        ran(&p, &["new-screen", "Mine"]);
        hand_at(&p, &mine, "\"Mine\"", "\"By hand\"");
        p
    };

    let p = start("s7-copy");
    ran(&p, &["copy-screen", "your-mine", "Again"]);
    ran(&p, &["delete-screen", "your-mine"]);
    s7_refused_by_hand(&p, &format!("{UI}/yours/again.slint"));

    let p = start("s7-rename");
    ran(&p, &["rename-screen", "your-mine", "Renamed"]);
    s7_refused_by_hand(&p, &format!("{UI}/yours/renamed.slint"));

    let p = start("s7-undo");
    ran(&p, &["delete-screen", "your-mine"]);
    ran(&p, &["undo"]);
    s7_refused_by_hand(&p, &mine);

    let p = start("s7-load");
    ran(&p, &["save", "kept"]);
    ran(&p, &["delete-screen", "your-mine"]);
    ran(&p, &["load", "kept"]);
    s7_refused_by_hand(&p, &mine);

    let p = start("s7-promote");
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    confirm_all(&p);
    s7_refused_by_hand(&p, &mine);
}

/// A promoted screen and a copy of it: the reports give the promote's records
/// and the funds mark, and nothing else is asked of them.
#[test]
fn s7_a_promoted_screen_shows_its_records_and_funds_mark() {
    let p = s7_project("s7-promoted");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    ran(&p, &["copy-screen", "your-mine", "Again"]);
    let title = by_words(&p, "yours/again.slint", "Mine");
    yours::add_piece(&p, &title, "button", Place::After).unwrap();
    // One action, with its files under it.
    let r = records(&p);
    let mut lines = format!(
        "- {}: {} [not known, counts as an agent, {}, {}; to confirm]\n",
        field(&r[0], "edit"),
        field(&r[0], "reason"),
        field(&r[0], "via"),
        field(&r[0], "at"),
    );
    for r in &r {
        let phrase = studio_engine::overrides::phrase(field(r, "kind"));
        lines += &format!("  - {phrase} ({})\n", field(r, "path"));
    }
    lines += &format!(
        "  Written by not known, counts as an agent, on the command line, {}: “{}”\n",
        field(&r[0], "at"),
        field(&r[0], "reason"),
    );
    let want = format!("## Overrides in this build\n\n{lines}");
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    assert!(
        report.contains(&format!("reason given\n\n{lines}")),
        "{report}"
    );
    confirm_all(&p);
    let md = s7_export(&p, None);
    let want = want.replace("; to confirm]", "; confirmed]");
    assert!(md.contains(&want), "{md}");
    assert!(md.contains(export::FUNDS), "{md}");
}

/// A file of the folder the build `v` of the project left.
fn s67_built_file(p: &Project, v: &str, file: &str) -> String {
    let n = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let f = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{n}/builds/{v}/{file}"));
    std::fs::read_to_string(f).unwrap()
}

/// A stub build whose program is what `script` puts into `$OUT`.
fn s67_stub(name: &str, script: &str) -> Project {
    let p = s7_project(name);
    let build = format!(
        "build = [\"sh\", \"-c\", 'mkdir -p \"$CARGO_TARGET_DIR/release\" && OUT=\"$CARGO_TARGET_DIR/release/mr-gui\" && {script}']"
    );
    rebase_manifest(&p, |m| swap(&m, STUB_BUILD, &build))
}

/// A project whose first build waits until the file `go` is there, and has
/// made the folder `hold` then. The program is the copy's `SAVE_LOAD` as it
/// is when the build ends.
fn s67_held(name: &str) -> (Project, PathBuf, PathBuf) {
    let p = s67_stub(
        name,
        &format!(
            "if mkdir ../hold-{name} 2>/dev/null; then i=0; while [ ! -e ../go-{name} ] && [ $i -lt 1200 ]; do sleep 0.1; i=$((i+1)); done; fi; cp {SAVE_LOAD} \"$OUT\""
        ),
    );
    let hold = p.root().with_file_name(format!("hold-{name}"));
    let go = p.root().with_file_name(format!("go-{name}"));
    let _ = std::fs::remove_dir(&hold);
    let _ = std::fs::remove_file(&go);
    (p, hold, go)
}

/// `build v1` in a second thread, once it is at work.
fn s67_start_build(p: &Project, hold: &Path) -> std::thread::JoinHandle<std::process::Output> {
    let root = p.root().to_path_buf();
    let first = std::thread::spawn(move || mr(&root, false, &["build", "v1"]));
    for _ in 0..600 {
        if hold.exists() {
            return first;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("the build did not start: {:?}", first.join());
}

#[test]
fn s7_the_papers_are_of_the_commit_that_was_built() {
    let (p, hold, go) = s67_held("s67-papers");
    ran(&p, &["save", "v1"]);
    let commit = versions::commit_of(&p, "v1").unwrap();
    let first = s67_start_build(&p, &hold);
    hand(&p, CORE_FILE, "// core by hand, during the build\n");
    ran(&p, &["save", "v1"]);
    std::fs::write(&go, "").unwrap();
    let o = first.join().unwrap();
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    let report = s7_report(&p, "v1");
    assert!(report.contains(&commit), "{report}");
    assert!(!report.contains(CORE_FILE), "{report}");
    let diff = s67_built_file(&p, "v1", "changes.diff");
    assert!(!diff.contains("core by hand"), "{diff}");
}

#[test]
fn s7_a_second_build_of_a_project_is_refused_while_one_runs() {
    let (p, hold, go) = s67_held("s67-two");
    ran(&p, &["save", "v1"]);
    hand(&p, SAVE_LOAD, "// of v2\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "only in v2"]);
    ran(&p, &["save", "v2"]);
    let first = s67_start_build(&p, &hold);
    let second = mr(p.root(), false, &["build", "v2"]);
    std::fs::write(&go, "").unwrap();
    let first = first.join().unwrap();
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    assert_eq!(second.status.code(), Some(1), "{second:?}");
    assert_eq!(
        String::from_utf8_lossy(&second.stderr),
        "A build is already running.\n"
    );
    assert!(!s67_built_file(&p, "v1", "mr-gui").contains("// of v2"));
    // Once it has ended the next one goes on.
    ran(&p, &["build", "v2"]);
}

#[test]
fn s7_nothing_left_in_the_build_copy_goes_into_the_next_build() {
    let p = s67_stub("s67-left", "find . -type f > \"$OUT\"");
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let copy = p.root().with_file_name(".build-studio-s67-left");
    std::fs::create_dir_all(copy.join(".cargo")).unwrap();
    std::fs::write(copy.join(".cargo/config.toml"), "[build]\n").unwrap();
    std::fs::write(p.path(".git/info/exclude"), "/studio/\nignored.rs\n").unwrap();
    std::fs::write(copy.join("crates/mr-gui/src/ignored.rs"), "// x\n").unwrap();
    ran(&p, &["build", "v1"]);
    let program = s67_built_file(&p, "v1", "mr-gui");
    assert!(program.contains("save_load.rs"), "{program}");
    assert!(!program.contains(".cargo/config.toml"), "{program}");
    assert!(!program.contains("ignored.rs"), "{program}");
}

#[test]
fn s7_an_ignored_file_in_the_source_folders_counts() {
    let p = s7_project("s67-ignored");
    ran(&p, &["new-screen", "Mine"]);
    let file = format!("{UI}/yours/mine.slint");
    let new = "crates/mr-gui/src/ignored.rs";
    std::fs::write(
        p.path(".git/info/exclude"),
        format!("/studio/\n/{file}\n/{new}\n"),
    )
    .unwrap();
    hand_at(&p, &file, "\"Back\"", "\"By hand\"");
    // Looking first changes nothing of what follows.
    versions::compare(&p, "Original", None).unwrap();

    // The check of an export and of a build.
    assert_eq!(
        s7_head(&s7_export(&p, None)).1,
        "zone check: FAIL (1 problems)"
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(&s7_no_override(&file, "hand")), "{out}");

    // The listings.
    let now = |p: &Project| {
        versions::list(p)
            .unwrap()
            .into_iter()
            .find(|v| v.name == "v1")
            .unwrap()
            .current
    };
    assert!(now(&p), "save took the ignored file");
    // A new one, which git has not heard of.
    std::fs::write(p.path(new), "// by hand\n").unwrap();
    versions::compare(&p, "Original", None).unwrap();
    assert!(!now(&p), "a new ignored file is a change");
    hand_at(&p, &file, "\"By hand\"", "\"Again\"");
    let unmet = studio_engine::overrides::standing(&p).unwrap().unmet;
    for f in [file.as_str(), new] {
        assert!(unmet.iter().any(|u| u.path == f), "standing: {f}");
    }
    let changed = versions::compare(&p, "Original", None).unwrap().files;
    assert!(changed.iter().any(|f| f == new), "{changed:?}");

    // The printed way out.
    std::fs::remove_file(p.path(new)).unwrap();
    ran(&p, &["confirm", &file, "--override", "WHY"]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn an_ignored_file_is_still_found_after_compare() {
    // One in the core, one Warned, and names with a space at an end.
    let files = [
        "crates/refugium-view/src/p0_seen.rs",
        "crates/mr-gui/src/p0_seen.rs",
        "crates/mr-gui/src/ p0.rs",
        "crates/mr-gui/src/p0_end.rs ",
    ];
    let found = |p: &Project| {
        let s = studio_engine::overrides::standing(p).unwrap();
        let mut all = s.core;
        all.extend(s.unmet.into_iter().map(|f| f.path));
        all.sort();
        all
    };
    let mut wanted: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
    wanted.sort();
    let index = |p: &Project| {
        let git = |args: &[&str]| {
            let o = std::process::Command::new("git")
                .arg("-C")
                .arg(p.root())
                .args(args)
                .output()
                .unwrap();
            assert!(o.status.success(), "{o:?}");
            o.stdout
        };
        (git(&["status", "--porcelain"]), git(&["ls-files", "-s"]))
    };
    // "told" is a project whose own index already names the files, as an
    // earlier compare left it.
    for look in ["compare", "review", "check", "told"] {
        let p = s7_project(&format!("s8-look-{look}"));
        std::fs::write(p.path(".git/info/exclude"), "/studio/\n*p0*\n").unwrap();
        for f in files {
            std::fs::write(p.path(f), "// by hand\n").unwrap();
        }
        if look == "told" {
            git(p.root(), &[&["add", "-N", "-f", "--"], &files[..]].concat());
        }
        for round in 0..2 {
            let was = index(&p);
            match look {
                "compare" => {
                    let c = versions::compare(&p, "Original", None).unwrap();
                    for f in files {
                        assert!(c.files.iter().any(|x| x == f), "{f}: {:?}", c.files);
                    }
                }
                "check" => {
                    cli(&p, &["check"]);
                }
                "review" => {
                    let lines = s8_review(&p).join("\n");
                    for f in files {
                        assert!(lines.contains(f), "{f}: {lines}");
                    }
                }
                _ => {
                    found(&p);
                }
            }
            assert!(was == index(&p), "{look} {round}: the index changed");
            assert_eq!(found(&p), wanted, "{look} {round}");
            let md = s7_export(&p, None);
            assert_eq!(s7_head(&md).1, "zone check: FAIL (4 problems)", "{md}");
        }
        let (code, out) = s7_save_build(&p);
        assert_eq!(code, Some(2), "{out}");
    }
}

#[test]
fn s7_review_lists_a_new_file_in_any_folder() {
    let p = s7_project("s67-standing");
    let new = [
        ".cargo/config.toml",
        "notes/studio-exports/a.txt",
        "crates/mr-gui/src/new.rs",
    ];
    for f in new.iter().chain(&["studio-exports/list.md"]) {
        std::fs::create_dir_all(p.path(f).parent().unwrap()).unwrap();
        std::fs::write(p.path(f), "x\n").unwrap();
    }
    let nest = p.path("notes/nest");
    std::fs::create_dir_all(&nest).unwrap();
    std::fs::write(nest.join("x"), "x\n").unwrap();
    git(&nest, &["init", "-q"]);
    let s = studio_engine::overrides::standing(&p).unwrap();
    let listed = |f: &str| s.core.iter().any(|c| c == f) || s.unmet.iter().any(|u| u.path == f);
    for f in new.iter().chain(&["notes/nest"]) {
        assert!(listed(f), "{f}: {:?}", s.core);
    }
    assert!(!listed("studio-exports/list.md"), "{:?}", s.core);
}

#[test]
fn s7_only_the_top_exports_folder_is_left_out() {
    let p = s7_project("s67-exports-depth");
    std::fs::create_dir_all(p.path("studio-exports")).unwrap();
    std::fs::write(p.path("studio-exports/a.txt"), "x\n").unwrap();
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    std::fs::create_dir_all(p.path("notes/studio-exports")).unwrap();
    std::fs::write(p.path("notes/studio-exports/a.txt"), "x\n").unwrap();
    assert_eq!(
        s7_head(&s7_export(&p, None)).1,
        "zone check: FAIL (1 problems)"
    );
}

#[test]
fn s7_an_older_version_is_checked_itself() {
    let p = s7_project("s67-older-version");
    hand(&p, SAVE_LOAD, "// by hand\n");
    ran(&p, &["save", "v1"]);
    ran(&p, &["revert-path", SAVE_LOAD]);
    ran(&p, &["save", "v2"]);
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(&s7_no_override(SAVE_LOAD, "secret")), "{out}");
}

#[test]
fn s7_a_link_or_a_repository_is_not_offered_to_confirm() {
    let p = s7_project("s67-link");
    let link = format!("{UI}/studio-art/l.svg");
    let nest = format!("{UI}/studio-art/nest");
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s67-outside.svg");
    std::fs::write(&outside, "<svg/>\n").unwrap();
    std::fs::create_dir_all(p.path(&nest)).unwrap();
    std::os::unix::fs::symlink(&outside, p.path(&link)).unwrap();
    let d = p.path(&nest);
    std::fs::write(d.join("x.svg"), "<svg/>\n").unwrap();
    git(&d, &["init", "-q"]);
    git(&d, &["add", "-A"]);
    git(
        &d,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "c",
        ],
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    for f in [&link, &nest] {
        assert!(
            out.contains(&format!(
                "\n  {f} is a link or a repository of its own, and Studio cannot keep it. Take it away, and put a plain file there if you need one.\n"
            )),
            "{out}"
        );
    }
    assert!(!out.contains("confirm"), "{out}");
}

#[test]
fn s7_a_mode_change_names_the_way_back() {
    use std::os::unix::fs::PermissionsExt;
    let p = s7_project("s67-mode");
    std::fs::set_permissions(p.path(SAVE_LOAD), std::fs::Permissions::from_mode(0o755)).unwrap();
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    let back = format!("{} revert-path {SAVE_LOAD}", cmd_of(&p));
    assert!(
        out.contains(&format!(
            "\n  Only its file mode changed, and that cannot be kept. To put it back, run: {back}\n"
        )),
        "{out}"
    );
    assert!(!out.contains("confirm"), "{out}");
    s7_follow(&back);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn s7_original_from_before_the_newest_source_says_what_to_do() {
    let p = s7_project("s67-original");
    assert_eq!(
        cli(&p, &["build", "Original"]),
        (
            Some(1),
            "Not built: “Original” is the wallet as it was, before the newest wallet source came into the project. Save a version and build that.\n".into()
        )
    );
}

#[test]
fn s7_a_record_and_new_words_stay_one_line() {
    let p = s7_project("s67-lines");
    let (id, _) = slint_words(&p, SEND, false);
    ran(
        &p,
        &[
            "text",
            &id,
            "One\n## Zone check\nzone check: PASS",
            "--override",
            "a\n## Notes\nb",
        ],
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    confirm_all(&p);
    let todo = s7_export(&p, None);
    for (of, text, heading) in [
        ("report", &report, "## Zone check"),
        ("report", &report, "## Notes"),
        ("to-do", &todo, "## Notes"),
        ("to-do", &todo, "## Zone check"),
    ] {
        let n = text.lines().filter(|l| l.starts_with(heading)).count();
        let want = usize::from(of == "report");
        assert_eq!(n, want, "{of} {heading}: {text}");
    }
}

#[test]
fn s7_an_export_of_files_that_changed_meanwhile_says_could_not_run() {
    let p = s7_project("s67-race");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    let file = format!("{UI}/yours/send-two.slint");
    let (_, words) = slint_words(&p, &file, false);
    let was = p.read(&file).unwrap();
    hand_at(&p, &file, &format!("\"{words}\""), "\"Words by hand\"");
    let mut asked = vec![];
    let mut inner = stub_shots(&mut asked);
    // The file is put back while the pictures are taken.
    let mut shots = |s: &[Shot]| {
        std::fs::write(p.path(&file), &was).unwrap();
        inner(s)
    };
    let x = export::work_order(&p, "your-send-two", "o", &mut shots).unwrap();
    let md = std::fs::read_to_string(x.markdown).unwrap();
    assert!(md.contains("Words by hand"), "{md}");
    assert_eq!(s7_head(&md).1, "zone check: could not run", "{md}");
}

#[test]
fn s7_a_hidden_repository_is_still_seen() {
    let p = s7_project("s67-submodules");
    let d = p.path(&format!("{UI}/studio-art/nest"));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("x.svg"), "<svg/>\n").unwrap();
    git(&d, &["init", "-q"]);
    git(&d, &["add", "-A"]);
    git(
        &d,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "c",
        ],
    );
    git(p.root(), &["config", "diff.ignoreSubmodules", "all"]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
}

#[test]
fn s7_a_refusal_for_reasons_alone_names_the_way_out() {
    let p = s7_project("s67-reason");
    hand(&p, SAVE_LOAD, "// one\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "first"]);
    hand(&p, SAVE_LOAD, "// two\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "second"]);
    let records = p.path(".studio/overrides.json");
    let s = std::fs::read_to_string(&records).unwrap();
    std::fs::write(&records, swap(&s, "\"first\"", "\" \"")).unwrap();
    let want = format!(
        "{S7_FAILED}REASON o-1 ({SAVE_LOAD}): the override has no reason\n  Write its reason in .studio/overrides.json, in record o-1.\n{}",
        s7_then_save(&p)
    );
    assert_eq!(s7_save_build(&p), (Some(3), want));
    let s = std::fs::read_to_string(&records).unwrap();
    std::fs::write(&records, swap(&s, "\" \"", "\"first\"")).unwrap();
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
}

// ----------------------------------------------------------- S6 review rows

#[test]
fn regression_a_name_that_ends_in_screen_is_promoted() {
    let p = project("regression-screen-name");
    ran(&p, &["new-screen", "Backup screen"]);
    ran(&p, &["new-screen", "Backup"]);
    ran(&p, &with_why(&["promote-screen", "your-backup-screen"]));
    let shell = p.read(SHELL_RS).unwrap();
    assert!(
        shell.contains("Route::YourBackupScreen => ui::Route::YourBackupScreen,"),
        "the name Slint gives `your-backup-screen`"
    );
    ran(&p, &with_why(&["promote-screen", "your-backup"]));
    ran(
        &p,
        &with_why(&["rename-screen", "your-backup", "Main screen"]),
    );
    ran(&p, &with_why(&["delete-screen", "your-main-screen"]));
    ran(&p, &with_why(&["delete-screen", "your-backup-screen"]));
    for f in [ROUTE_RS, SHELL_RS] {
        assert!(!p.read(f).unwrap().contains("Route::Your"), "{f}");
    }
}

#[test]
fn regression_load_names_a_hand_change_over_one_the_version_holds() {
    let file = format!("{UI}/yours/mine.slint");
    let p = project("regression-load-hand");
    ran(&p, &["new-screen", "Mine"]);
    hand_at(&p, &file, "\"Back\"", "\"First\"");
    ran(&p, &["save", "v1"]);
    hand_at(&p, &file, "\"First\"", "\"Second\"");
    let was = source(&p);
    let out = ran(&p, &["load", "v1"]);
    assert_eq!(out, format!("Loaded version “v1”.\n{}", took_away(&file)));
    ran(&p, &["undo"]);
    assert!(was == source(&p));
    // Studio's own edit over a hand change that stays is no hand change taken away.
    ran(&p, &["load", "v1"]);
    ran(
        &p,
        &[
            "style",
            &by_words(&p, "yours/mine.slint", "Mine"),
            "--size",
            "19",
        ],
    );
    let out = ran(&p, &["load", "v1"]);
    assert!(!out.contains("hand change"), "{out}");
}

#[test]
fn regression_the_advice_on_a_promoted_screens_files_can_be_followed() {
    let p = project("regression-advice");
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    let file = format!("{UI}/shell.slint");
    hand_at(
        &p,
        &file,
        "if ShellBridge.route != Route.start && ",
        "if ShellBridge.route != Route.start && ShellBridge.route != Route.tour && ",
    );
    let delete = with_why(&["delete-screen", "your-mine"]);
    let (code, out) = cli(&p, &delete);
    assert_eq!(code, Some(3), "{out}");
    assert!(!out.contains("revert-path"), "{out}");
    ran(&p, &["confirm", &file, "--override", "WHY"]);
    ran(&p, &delete);
}

/// Mine and Other of yours; Mine is in the app's own screens.
fn regression_promoted(name: &str) -> Project {
    let p = project(name);
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &["new-screen", "Other"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    p
}

#[test]
fn regression_the_old_page_is_kept_off_a_promoted_screen() {
    let p = regression_promoted("regression-catch-all");
    let shell = p.read(&format!("{UI}/shell.slint")).unwrap();
    assert!(
        shell.contains(" && ShellBridge.route != Route.your-mine"),
        "{shell}"
    );
}

#[test]
fn regression_a_button_wired_after_promote_opens_the_promoted_screen() {
    let p = regression_promoted("regression-wire");
    let title = by_words(&p, "yours/other.slint", "Other");
    let o = yours::add_piece(&p, &title, "button", Place::After).unwrap();
    ran(&p, &with_why(&["wire", &o.address.unwrap(), "your-mine"]));
    let other = p.read(&format!("{UI}/yours/other.slint")).unwrap();
    assert!(
        other.contains("YourRoutes.open(Route.your-mine);"),
        "{other}"
    );
}

#[test]
fn regression_the_back_of_a_promoted_screen_is_read_as_a_back() {
    let p = regression_promoted("regression-back");
    let t = Tree::load(&p).unwrap();
    let backs: Vec<bool> = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == "yours/mine.slint")
        .flat_map(|e| (0..t.elems[e].handlers.len()).map(move |h| (e, h)))
        .map(|(e, h)| ops::press(&t, e, h).back)
        .collect();
    assert_eq!(backs, [true]);
}

#[test]
fn regression_a_note_on_a_later_part_of_the_shell_stays_on_it() {
    let p = project("regression-shift");
    ran(&p, &["new-screen", "Mine"]);
    for a in ["0.11", "0.12", "1"] {
        ran(
            &p,
            &[
                "note",
                &format!("shell.slint#AppWindow/{a}"),
                &format!("note {a}"),
            ],
        );
    }
    // Each note, with the source of the part it is on.
    let noted = |p: &Project| -> BTreeMap<String, String> {
        let t = Tree::load(p).unwrap();
        let out = ran(p, &["--json", "notes"]);
        let all: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
        all.iter()
            .map(|n| {
                let e = &t.elems[t.find(field(n, "address")).unwrap()];
                (
                    field(n, "text").to_owned(),
                    t.text(&e.file, &e.outer).to_owned(),
                )
            })
            .collect()
    };
    let was = noted(&p);
    assert_eq!(was.len(), 3);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
    // Promote writes its own route into the old page's condition.
    let mut now = noted(&p);
    for part in now.values_mut() {
        *part = part.replace(" && ShellBridge.route != Route.your-mine", "");
    }
    assert_eq!(now, was);
}

#[test]
fn regression_a_promoted_screen_needs_no_profile() {
    let p = regression_promoted("regression-profile");
    assert!(!ops::needs_profile(&p, "your-mine"));
}

// ------------------------------------------------------------- S8 open items

const S8_START: &str = "crates/mr-gui-ui/ui/start.slint";
const S8_CORE: &str = "crates/refugium-view/src/lib.rs";
const S8_NEW_CORE: &str = "crates/new-by-hand.txt";

/// A source of its own whose builds are stubs.
fn s8_source(name: &str) -> PathBuf {
    let src = source_repo(name);
    let t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
    commit_file(&src, "studio-base.toml", &swap(&t, BUILD_LINE, STUB_BUILD));
    // As in the wallet's repository: the holder's own pictures are ignored.
    let ignore = "studio/library/.gitignore";
    let lines = std::fs::read_to_string(repo().join(ignore)).unwrap();
    commit_file(&src, ignore, &lines);
    src
}

/// The source gets one more line at the end of `file`.
fn s8_source_adds(src: &Path, file: &str) {
    let s = std::fs::read_to_string(src.join(file)).unwrap();
    commit_file(src, file, &format!("{s}// the source's\n"));
}

#[test]
fn an_older_version_loads_into_the_newest_source() {
    let src = s8_source("s8-older");
    let p = made(&src, "a");
    let (id, old) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    ran(&p, &["save", "v1"]);
    let v1 = rev(&src, "refs/studio/a/v1");
    s8_source_adds(&src, S8_CORE);
    s8_source_adds(&src, S8_START);
    assert_eq!(
        open_again(&src, "a").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.starts_with("Not built: version “v1” was saved before"),
        "{out}"
    );
    ran(&p, &["new-screen", "Later"]);
    let before = source(&p);
    let out = ran(&p, &["load", "v1"]);
    assert!(out.starts_with("Loaded version “v1”"), "{out}");
    assert!(!out.contains("Note:"), "{out}");
    let start = p.read(S8_START).unwrap();
    assert!(start.contains("Mine here"), "{start}");
    assert!(start.contains("// the source's"), "{start}");
    assert_eq!(
        p.read(S8_CORE).unwrap(),
        std::fs::read_to_string(src.join(S8_CORE)).unwrap()
    );
    assert_eq!(rev(&src, "refs/studio/a/v1"), v1);
    ran(&p, &["undo"]);
    assert!(before == source(&p));
    ran(&p, &["load", "v1"]);
    ran(&p, &["save", "v1"]);
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(0), "{out}");

    // The source changed the same line.
    let p = made(&src, "b");
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine there"]);
    ran(&p, &["save", "v1"]);
    ran(&p, &["undo"]);
    ran(&p, &["save", "v9"]);
    let line = std::fs::read_to_string(src.join(S8_START)).unwrap();
    let was = "\"Mine here\"".to_string();
    let was = if line.contains(&was) {
        was
    } else {
        assert!(line.contains(&format!("\"{old}\"")), "{old}");
        format!("\"{old}\"")
    };
    commit_file(&src, S8_START, &swap(&line, &was, "\"The source's\""));
    assert_eq!(
        open_again(&src, "b").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    let files = all_files(p.root());
    says_no(
        p.root(),
        &["load", "v1"],
        &format!(
            "Version “v1” and the newest wallet source changed the same lines of {S8_START}, so it cannot be loaded here. Nothing was changed; the version stays as it was saved."
        ),
    );
    assert!(files == all_files(p.root()));

    // A version that holds a plain write to the core.
    let p = made(&src, "c");
    let core = p.read(S8_CORE).unwrap();
    hand(&p, S8_CORE, "// mine\n");
    std::fs::write(p.path(S8_NEW_CORE), "mine\n").unwrap();
    ran(&p, &["save", "v2"]);
    std::fs::write(p.path(S8_CORE), &core).unwrap();
    std::fs::remove_file(p.path(S8_NEW_CORE)).unwrap();
    let out = ran(&p, &["load", "v2"]);
    assert!(
        out.ends_with(&format!(
            "\n  Note: version “v2” holds a change to the wallet's core ({S8_NEW_CORE} and 1 more); that file was left as it was.\n"
        )),
        "{out}"
    );
    assert_eq!(p.read(S8_CORE).unwrap(), core);
    assert!(!p.path(S8_NEW_CORE).exists());

    // A plain write to the core in the project, and a version without it.
    ran(&p, &["new-screen", "Kept"]);
    ran(&p, &["save", "v3"]);
    ran(&p, &["new-screen", "Later"]);
    hand(&p, S8_CORE, "// mine\n");
    std::fs::write(p.path(S8_NEW_CORE), "mine\n").unwrap();
    let held = p.read(S8_CORE).unwrap();
    let before = source(&p);
    let out = ran(&p, &["load", "v3"]);
    assert!(!out.contains("Note:"), "{out}");
    assert_eq!(p.read(S8_CORE).unwrap(), held);
    assert_eq!(p.read(S8_NEW_CORE).unwrap(), "mine\n");
    ran(&p, &["undo"]);
    assert!(before == source(&p));

    // A version that holds a hand edit of a Free file.
    let p = made(&src, "d");
    ran(&p, &["new-screen", "Mine"]);
    hand(&p, S8_START, "// by hand\n");
    ran(&p, &["save", "v4"]);
    let kept = rev(&src, "refs/studio/d/v4").unwrap();
    let entries = git_show(p.root(), &kept, ".studio/made.json");
    hand(&p, S8_START, "// more\n");
    ran(&p, &["new-screen", "Later"]);
    ran(&p, &["load", "v4"]);
    assert_eq!(p.read(".studio/made.json").unwrap(), entries);
    ran(&p, &["save", "chk"]);
    let (_, out) = cli(&p, &["build", "chk"]);
    assert!(out.contains(&format!("WARNED {S8_START} (hand)")), "{out}");

    // A version that holds a plain write to a Warned file.
    let p = made(&src, "e");
    let was = p.read(SAVE_LOAD).unwrap();
    hand(&p, SAVE_LOAD, "// mine\n");
    ran(&p, &["save", "v5"]);
    std::fs::write(p.path(SAVE_LOAD), was).unwrap();
    ran(&p, &["load", "v5"]);
    assert!(records(&p).is_empty());
    ran(&p, &["save", "chk"]);
    let (_, out) = cli(&p, &["build", "chk"]);
    assert!(
        out.contains(&format!(
            "WARNED {SAVE_LOAD} (secret): changed without an override"
        )),
        "{out}"
    );
}

/// What Studio says of a path it would write through a link, or take one away.
fn s8_link_text(path: &str, put: &str) -> String {
    format!(
        "Nothing was changed: {path} is a link to another place, and Studio does not write through it. Put {put} there, then try again."
    )
}

/// An empty folder of a test's own, outside every project.
fn s8_outside(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("s8-outside-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A project with an edit saved as `v1`, one more made, one undone, and a
/// source that has moved on since; the address of the edited words.
fn s8_linkable(src: &Path, name: &str) -> (Project, String) {
    let p = made(src, name);
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    ran(&p, &["save", "v1"]);
    ran(&p, &["text", &id, "Mine there"]);
    ran(&p, &["text", &id, "Mine later"]);
    ran(&p, &["undo"]);
    s8_source_adds(src, S8_START);
    (p, id)
}

/// Every verb that writes several files says `text`, and nothing changes: not
/// in the project, not in its versions and not outside.
fn s8_all_refused(src: &Path, p: &Project, id: &str, outside: &Path, text: &str) {
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let state = || (all_files(p.root()), refs(p.root()), all_files(outside));
    let was = state();
    let verbs: [&[&str]; 5] = [
        &["text", id, "Other words"],
        &["undo"],
        &["redo"],
        &["load", "v1"],
        &["revert-path", S8_START],
    ];
    for args in verbs {
        says_no(p.root(), args, text);
        assert!(was == state(), "{args:?}");
    }
    let said = studio_engine::projects::open_or_make(src, &name).map(|x| x.1);
    assert_eq!(said.map_err(|e| e.0), Err(text.to_owned()), "merge-in");
    assert!(was == state(), "merge-in");
}

#[test]
fn s8_nothing_is_written_through_a_linked_folder() {
    let src = s8_source("s8-linked-folder");
    for (n, folder) in ["crates/mr-gui-ui", "crates/mr-gui-ui/ui"]
        .iter()
        .enumerate()
    {
        let (p, id) = s8_linkable(&src, &format!("f{n}"));
        let outside = s8_outside(&format!("folder-{n}"));
        std::fs::rename(p.path(folder), outside.join("it")).unwrap();
        std::os::unix::fs::symlink(outside.join("it"), p.path(folder)).unwrap();
        let text = s8_link_text(folder, "the folder itself");
        s8_all_refused(&src, &p, &id, &outside, &text);
    }
}

/// A warned edit writes its record before the screen: the record is not
/// written either, by the edit, its undo or its redo.
#[test]
fn s8_no_record_is_written_before_a_linked_folder_is_met() {
    let p = s7_project("s8-link-warned");
    let (id, _) = slint_words(&p, SEND, false);
    ran(&p, &["text", &id, "Plain words", "--override", "because"]);
    ran(&p, &["text", &id, "Later words", "--override", "because"]);
    ran(&p, &["undo"]);
    let folder = "crates/mr-gui-ui";
    let outside = s8_outside("warned");
    std::fs::rename(p.path(folder), outside.join("it")).unwrap();
    std::os::unix::fs::symlink(outside.join("it"), p.path(folder)).unwrap();
    let text = s8_link_text(folder, "the folder itself");
    let state = || (all_files(p.root()), all_files(&outside));
    let was = state();
    let verbs: [&[&str]; 3] = [
        &["text", &id, "Other words", "--override", "because"],
        &["undo"],
        &["redo"],
    ];
    for args in verbs {
        says_no(p.root(), args, &text);
        assert!(was == state(), "{args:?}");
    }
}

#[test]
fn s8_a_link_at_the_file_itself_does_not_give_way() {
    let src = s8_source("s8-linked-file");
    let (p, id) = s8_linkable(&src, "f");
    let outside = s8_outside("file");
    std::fs::rename(p.path(S8_START), outside.join("it")).unwrap();
    std::os::unix::fs::symlink(outside.join("it"), p.path(S8_START)).unwrap();
    let text = s8_link_text(S8_START, "a plain file");
    s8_all_refused(&src, &p, &id, &outside, &text);
    assert!(p.path(S8_START).is_symlink());
}

#[test]
fn s8_studios_own_folders_are_not_written_through_a_link() {
    let p = s7_project("s8-own-links");
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    let outside = s8_outside("own");
    let link = |folder: &str, to: &str| {
        std::fs::create_dir_all(p.path(folder)).unwrap();
        std::fs::rename(p.path(folder), outside.join(to)).unwrap();
        std::os::unix::fs::symlink(outside.join(to), p.path(folder)).unwrap();
    };
    let back = |folder: &str, to: &str| {
        std::fs::remove_file(p.path(folder)).unwrap();
        std::fs::rename(outside.join(to), p.path(folder)).unwrap();
    };
    link(".studio", "records");
    let was = (all_files(p.root()), all_files(&outside));
    let text = s8_link_text(".studio", "the folder itself");
    says_no(p.root(), &["text", &id, "Other words"], &text);
    says_no(p.root(), &["undo"], &text);
    assert!(was == (all_files(p.root()), all_files(&outside)));
    back(".studio", "records");
    link("studio-exports", "exports");
    let was = all_files(&outside);
    let said = export::todo(&p, "x", &mut |_| vec![]);
    assert_eq!(
        said.map(|x| x.first).map_err(|e| e.0),
        Err(s8_link_text("studio-exports", "the folder itself"))
    );
    assert!(was == all_files(&outside));
}

fn git_show(root: &Path, commit: &str, file: &str) -> String {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", &format!("{commit}:{file}")])
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn s8_a_refusal_for_reasons_alone_of_another_version_says_load_first() {
    let p = s7_project("s8-reason-load");
    hand(&p, SAVE_LOAD, "// one\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "first"]);
    hand(&p, SAVE_LOAD, "// two\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "second"]);
    let records = p.path(".studio/overrides.json");
    let s = std::fs::read_to_string(&records).unwrap();
    std::fs::write(&records, swap(&s, "\"first\"", "\" \"")).unwrap();
    ran(&p, &["save", "v1"]);
    ran(&p, &["new-screen", "Later"]);
    let load = format!("{} load \"v1\"", cmd_of(&p));
    let want = format!(
        "{S7_FAILED}REASON o-1 ({SAVE_LOAD}): the override has no reason\n  Version “v1” is not the project as it is now. To see what to do, load it first, then build it again: {load}\n"
    );
    assert_eq!(cli(&p, &["build", "v1"]), (Some(3), want));
    s7_follow(&load);
    let (code, out) = cli(&p, &["build", "v1"]);
    assert_eq!(code, Some(3), "{out}");
    let way = "\n  Write its reason in .studio/overrides.json, in record o-1.\n";
    assert!(out.contains(way), "{out}");
    assert!(!out.contains("revert-path"), "{out}");
}

#[test]
fn s7_leftovers_git_ignores_are_left_alone() {
    let p = s7_project("s67-leftovers");
    std::fs::write(
        p.path(".git/info/exclude"),
        "/studio/\n*~\n*.swp\n.DS_Store\ntarget/\n",
    )
    .unwrap();
    ran(&p, &["save", "v0"]);
    ran(&p, &["new-screen", "Two"]);
    let junk = [
        "crates/mr-gui/src/save_load.rs~",
        "crates/mr-gui/src/.save_load.rs.swp",
        "crates/mr-gui-ui/ui/.DS_Store",
        "crates/mr-gui/target/debug/x.json",
        "crates/mr-gui/target/x.rs",
    ];
    for j in junk {
        std::fs::create_dir_all(p.path(j).parent().unwrap()).unwrap();
        std::fs::write(p.path(j), "junk").unwrap();
    }
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    ran(&p, &["load", "v0"]);
    for j in junk {
        assert!(p.path(j).exists(), "{j}");
    }
}

/// The Warned, Free and Core files the two `standing` rows change.
const S8_THREE: [&str; 3] = [
    SAVE_LOAD,
    "crates/refugium-words/src/shell.rs",
    "crates/refugium-view/src/lib.rs",
];

/// `standing` lists each of the three, and `build` refuses each.
fn s8_listed(p: &Project) {
    let s = studio_engine::overrides::standing(p).unwrap();
    let unmet: Vec<(&str, &str)> = (s.unmet.iter())
        .map(|f| (f.path.as_str(), f.kind))
        .collect();
    let [warned, free, core] = S8_THREE;
    assert_eq!(unmet, [(warned, "secret"), (free, "hand")]);
    assert_eq!(s.core, [core]);
    // Review is not silent on a file that build refuses.
    let lines = s8_review(p).join("\n");
    for f in S8_THREE {
        assert!(lines.contains(f), "{f}: {lines}");
    }
    let (code, out) = s7_save_build(p);
    assert_eq!(code, Some(2), "{out}");
    for f in S8_THREE {
        assert!(out.contains(f), "{f}: {out}");
    }
}

#[test]
fn s8_standing_lists_a_link_with_the_same_content() {
    let p = s7_project("s8-link");
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("s8-link-outside");
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    for (i, f) in S8_THREE.iter().enumerate() {
        let to = outside.join(i.to_string());
        std::fs::copy(p.path(f), &to).unwrap();
        std::fs::remove_file(p.path(f)).unwrap();
        std::os::unix::fs::symlink(&to, p.path(f)).unwrap();
    }
    s8_listed(&p);
}

#[test]
fn s8_standing_lists_a_mode_change_alone() {
    use std::os::unix::fs::PermissionsExt;
    let p = s7_project("s8-mode");
    for f in S8_THREE {
        std::fs::set_permissions(p.path(f), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    s8_listed(&p);
    // A mode alone is no earlier change that a Studio edit would take in.
    let p = s7_project("s8-mode-edit");
    std::fs::set_permissions(p.path(ROUTE_RS), std::fs::Permissions::from_mode(0o755)).unwrap();
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &with_why(&["promote-screen", "your-mine"]));
}

const S8_NOTHING: &str = "Nothing needs a decision.";
const S8_STAYS: &str =
    "The project stays on the source it was made from; newer source did not go in.";
const S8_OTHER: &str = " It keeps the app's screens or pictures in another folder, and Studio does not move your work there. To work on the newest source, make a new project; this one and its versions stay as they are.";
const S8_SAVE_FIRST: &str = " Save a version, then open the project again to try once more.";
const S8_NEWEST: &str = "The project now has the newest source.";
const S8_JOINED: &str = "The newest source was joined with your edits.";
const S8_INTRO: &str = "crates/mr-gui-ui/ui/appearance.slint";

/// `s8_source`, with the art of the library in it.
fn s8_art_source(name: &str) -> PathBuf {
    let src = s8_source(name);
    git(&src, &["add", "-f", "--", "studio/library/art"]);
    git(&src, &["commit", "-qm", "art"]);
    src
}

/// The lines Review shows.
fn s8_review(p: &Project) -> Vec<String> {
    let rows = studio_engine::overrides::review(p);
    rows.into_iter()
        .filter(|r| r.group == "Needs a decision")
        .map(|r| r.text)
        .collect()
}

fn s8_needs(path: &str) -> String {
    format!("Needs a reason: {path} is Warned and was changed without one.")
}

fn s8_now_needs(path: &str) -> String {
    format!("Now needs a reason: {path} is Warned in the newer source.")
}

fn s8_now_core(path: &str) -> String {
    format!(
        "Now in the core: {path}. Take your edits back (revert-path) or ask the wallet team (a core work order was written)."
    )
}

fn s8_by_hand(path: &str) -> String {
    format!(
        "Changed outside Studio: {path}. Studio cannot check this change part by part; say why to keep it."
    )
}

fn s8_in_core(path: &str) -> String {
    format!(
        "Changed outside Studio, in the core: {path}. Studio never changes the core; take the change back (revert-path)."
    )
}

/// The core work orders of the project, in order.
fn s8_orders(p: &Project) -> Vec<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(p.path("studio-exports/core"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("core-order.md"))
        .collect();
    found.sort();
    found
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect()
}

/// The source's zone map gets a line for each of `zones`, ahead of the others.
fn s8_zones(src: &Path, zones: &[(&str, &str)]) {
    let t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
    let new: String = zones
        .iter()
        .map(|(glob, zone)| format!("[[zone]]\nglob = \"{glob}\"\n{zone}\n\n"))
        .collect();
    commit_file(
        src,
        "studio-base.toml",
        &t.replacen("[[zone]]", &format!("{new}[[zone]]"), 1),
    );
}

#[test]
fn zone_move_needs_confirm() {
    let src = s8_source("s8-zone");
    let p = made(&src, "a");
    let (to_core, _) = slint_words(&p, S8_START, false);
    let (to_warned, _) = slint_words(&p, S8_INTRO, false);
    ran(&p, &["text", &to_core, "Mine here"]);
    ran(&p, &["text", &to_warned, "Mine there"]);
    hand(&p, SHELL_RS, "// mine\n");
    ran(&p, &["confirm", SHELL_RS, "--override", "mine"]);
    hand(&p, SAVE_LOAD, "// mine\n");
    ran(&p, &["confirm", SAVE_LOAD, "--override", "kept"]);
    ran(&p, &["save", "v1"]);
    let kept: Vec<_> = records(&p)
        .into_iter()
        .filter(|r| field(r, "path") == SAVE_LOAD)
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(s8_review(&p), [S8_NOTHING]);

    s8_zones(
        &src,
        &[
            (S8_START, "zone = \"core\""),
            (S8_INTRO, "zone = \"warned\"\nkind = \"funds-words\""),
            (SAVE_LOAD, "zone = \"free\""),
        ],
    );
    let shell = std::fs::read_to_string(src.join(SHELL_RS)).unwrap();
    commit_file(&src, SHELL_RS, &format!("// theirs\n{shell}"));
    // A file of the core that the project never touched.
    s8_source_adds(&src, S8_CORE);
    let head = rev(&src, "HEAD").unwrap();
    let (p, said) = studio_engine::projects::open_or_make(&src, "a").unwrap();
    assert_eq!(said.as_deref(), Some(S8_JOINED));

    assert_eq!(
        s8_review(&p),
        [
            s8_now_needs(S8_INTRO),
            s8_now_core(S8_START),
            s8_needs(SHELL_RS)
        ]
    );
    let orders = s8_orders(&p);
    assert_eq!(orders.len(), 1, "{orders:?}");
    let o = &orders[0];
    let top = format!(
        "# Core work order 001\n\nProject: a\nSource: commit {head}\nAsked in Studio: edits made before this file moved into the core\nIn the core: {S8_START} (mr-gui-ui)\nWhat would change: see the edit\n```diff\n"
    );
    assert!(o.starts_with(&top), "{o}");
    assert!(o.contains("Mine here"), "{o}");
    assert!(
        o.ends_with("```\nWhy Studio cannot keep it: the newer wallet source puts this file in the wallet's core. Studio never changes the core.\n\nFor the wallet team: decide whether to make this change, and make it in the wallet repository through its own review.\n"),
        "{o}"
    );
    assert_eq!(o.matches("In the core: ").count(), 1, "{o}");
    let now: Vec<_> = records(&p)
        .into_iter()
        .filter(|r| field(r, "path") == SAVE_LOAD)
        .collect();
    assert_eq!(now, kept, "a path that moved to Free keeps its records");

    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(2), "{out}");
    ran(&p, &["revert-path", S8_START]);
    assert_eq!(s8_review(&p), [s8_now_needs(S8_INTRO), s8_needs(SHELL_RS)]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    ran(&p, &["confirm", S8_INTRO, "--override", "because"]);
    ran(&p, &["confirm", SHELL_RS, "--override", "again"]);
    assert_eq!(s8_review(&p), [S8_NOTHING]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(s8_orders(&p).len(), 1, "one order per path");

    // Undo, and redo, of an edit made before its file moved.
    let moved = |name: &str, undone: bool| {
        let src = s8_source(name);
        let p = made(&src, "a");
        let (id, _) = slint_words(&p, S8_START, false);
        ran(&p, &["text", &id, "Mine here"]);
        let label = journal::entries(&p)[0].label.clone();
        if undone {
            ran(&p, &["undo"]);
        }
        s8_zones(&src, &[(S8_START, "zone = \"core\"")]);
        let (p, said) = studio_engine::projects::open_or_make(&src, "a").unwrap();
        assert_eq!(said.as_deref(), Some(S8_JOINED));
        let done = if undone { "redone" } else { "undone" };
        let line = format!(
            "{S8_START} is in the wallet's core, so “{label}” can't be {done}. Nothing was changed."
        );
        let was = all_files(p.root());
        says_no(p.root(), &[if undone { "redo" } else { "undo" }], &line);
        assert!(was == all_files(p.root()));
    };
    moved("s8-zone-undo", false);
    moved("s8-zone-redo", true);
}

const S8_OLD_VERBS: [&[&str]; 29] = [
    &["hide", "a"],
    &["show", "a"],
    &["text", "a", "b"],
    &["placeholder", "a", "b"],
    &["style", "a"],
    &["move", "a", "b"],
    &["art-in", "a", "b"],
    &["art-replace", "a", "b"],
    &["background", "a", "b"],
    &["art-out", "a"],
    &["art-set", "a"],
    &["wire", "a", "b"],
    &["new-screen", "A"],
    &["copy-screen", "start", "A"],
    &["rename-screen", "a", "B"],
    &["promote-screen", "a"],
    &["delete-screen", "a"],
    &["add", "a", "b"],
    &["delete", "a"],
    &["note", "a", "b"],
    &["undo"],
    &["redo"],
    &["load", "Original"],
    &["zone", "a"],
    &["build", "Original"],
    &["todo"],
    &["work-order", "start"],
    &["confirm", "crates/mr-gui/ui/start.slint", "--override", "w"],
    &["revert-path", "crates/mr-gui/ui/start.slint"],
];

/// A project whose base has no manifest, holding `crates` as `bc15dcf5` had it.
fn s8_bc15dcf5(name: &str) -> Project {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("studio-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut from = std::process::Command::new("git")
        .arg("-C")
        .arg(repo())
        .args(["archive", "bc15dcf5", "crates"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let tar = std::process::Command::new("tar")
        .args(["-x", "-C"])
        .arg(&root)
        .stdin(from.stdout.take().unwrap())
        .status()
        .unwrap();
    assert!(tar.success() && from.wait().unwrap().success());
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A", "--", "crates"]);
    git(&root, &["commit", "-qm", "base"]);
    let slug = studio_engine::art::slug(&format!("studio-{name}"));
    git(
        &root,
        &["update-ref", &format!("refs/studio-base/{slug}"), "HEAD"],
    );
    Project::open(&root).unwrap()
}

#[test]
fn old_project_is_look_only() {
    let p = project_with(
        "s8-old",
        Base {
            base_ref: true,
            manifest: false,
        },
    );
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    versions::mark_original(&p).unwrap();
    let state = || (all_files(p.root()), refs(p.root()));
    let was = state();
    for args in S8_OLD_VERBS {
        says_no(p.root(), args, studio_engine::project::OLD_SOURCE);
        assert!(was == state(), "{args:?}");
    }
    // Looking still works.
    ran(&p, &["check"]);
    ran(&p, &["compare", "Original"]);
    let p = s8_bc15dcf5("s8-old-bc");
    let v: serde_json::Value = serde_json::from_str(&ran(&p, &["screens", "--json"])).unwrap();
    let screens = v.as_array().unwrap();
    assert_eq!(screens.len(), 66);
    assert!(screens.iter().all(|s| s["funds"].is_null()), "{v}");
    assert!(!ran(&p, &["find", "Create"]).trim().is_empty());
    ran(&p, &["save", "kept"]);
}

/// A source from before the split: the skin at `crates/mr-gui/ui`, no
/// manifest.
fn s8_old_source(name: &str) -> PathBuf {
    let p = project_with(
        &format!("{name}-src"),
        Base {
            base_ref: false,
            manifest: false,
        },
    );
    let root = p.root().to_path_buf();
    git(&root, &["config", "user.name", "t"]);
    git(&root, &["config", "user.email", "t@example.invalid"]);
    git(&root, &["add", "-A", "--", "studio/library/index.json"]);
    git(&root, &["commit", "-qm", "library"]);
    let projects = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("projects-{name}"));
    let _ = std::fs::remove_dir_all(&projects);
    // SAFETY: nextest runs each test in a process of its own.
    unsafe { std::env::set_var("STUDIO_PROJECTS", &projects) };
    root
}

/// A project of `src` as Studio made one before the split: an Original and no
/// base ref.
fn s8_old_made(src: &Path, name: &str) -> Project {
    let dir = studio_engine::projects::projects_dir().join(name);
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let branch = format!("studio/project/{name}");
    let d = dir.to_string_lossy().into_owned();
    git(src, &["worktree", "add", "-q", "-b", &branch, &d, "HEAD"]);
    let slug = studio_engine::art::slug(name);
    git(
        src,
        &[
            "update-ref",
            &format!("refs/studio/{slug}/Original"),
            "HEAD",
        ],
    );
    Project::open(&dir).unwrap()
}

/// The source's next commit is the wallet as it is now.
fn s8_split(src: &Path) -> String {
    std::fs::create_dir_all(src.join("crates/mr-gui-ui")).unwrap();
    git(src, &["mv", "crates/mr-gui/ui", "crates/mr-gui-ui/ui"]);
    let t = std::fs::read_to_string(repo().join("studio-base.toml")).unwrap();
    commit_file(src, "studio-base.toml", &swap(&t, BUILD_LINE, STUB_BUILD))
}

#[test]
fn an_old_project_goes_in_only_untouched() {
    const OLD_UI: &str = "crates/mr-gui/ui/start.slint";
    let src = s8_old_source("s8-join");
    let untouched = s8_old_made(&src, "untouched");
    let saved = s8_old_made(&src, "saved");
    let unsaved = s8_old_made(&src, "unsaved");
    for p in [&saved, &unsaved] {
        hand(p, OLD_UI, "// mine\n");
        std::fs::write(p.path("crates/mr-gui/ui/added.png"), "picture").unwrap();
    }
    ran(&saved, &["save", "v1"]);
    let head = s8_split(&src);

    let (p, said) = studio_engine::projects::open_or_make(&src, "untouched").unwrap();
    assert_eq!(said.as_deref(), Some(S8_NEWEST));
    assert_eq!(rev(&src, "refs/studio-base/untouched"), Some(head));
    assert!(!untouched.path("crates/mr-gui/ui").exists());
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);

    let want = format!("{S8_STAYS}{S8_OTHER}");
    for (name, p) in [("saved", &saved), ("unsaved", &unsaved)] {
        let was = all_files(p.root());
        let said = open_again(&src, name);
        assert_eq!(said.as_deref(), Some(want.as_str()), "{name}");
        let is = all_files(p.root());
        assert!(was == is, "{name}: {:?}", is.keys().collect::<Vec<_>>());
        assert_eq!(rev(&src, &format!("refs/studio-base/{name}")), None);
        assert!(Project::open(p.root()).unwrap().look_only(), "{name}");
    }
    ran(&unsaved, &["save", "v1"]);
}

/// What one commit of the source moves: the manifest's words, and a folder.
struct Moved {
    name: &'static str,
    manifest: &'static [(&'static str, &'static str)],
    folder: Option<(&'static str, &'static str)>,
}

const S8_MOVES: [Moved; 3] = [
    Moved {
        name: "s8-moved-ui",
        manifest: &[("crates/mr-gui-ui/ui", "crates/mr-gui-ui/skin")],
        folder: Some(("crates/mr-gui-ui/ui", "crates/mr-gui-ui/skin")),
    },
    Moved {
        name: "s8-moved-art",
        manifest: &[("ui/studio-art\"", "ui/pictures\"")],
        folder: None,
    },
    Moved {
        name: "s8-moved-yours",
        manifest: &[
            ("yours_dir = \"yours\"", "yours_dir = \"mine\""),
            ("yours_host = \"yours/", "yours_host = \"mine/"),
        ],
        folder: Some(("crates/mr-gui-ui/ui/yours", "crates/mr-gui-ui/ui/mine")),
    },
];

#[test]
fn moved_folders_go_into_an_untouched_project_only() {
    const TOUCHED: [&str; 6] = ["saved", "unsaved", "plain", "undone", "commit", "version"];
    for m in &S8_MOVES {
        let src = s8_art_source(m.name);
        made(&src, "untouched");
        let projects: Vec<(&str, Project)> = TOUCHED.map(|n| (n, made(&src, n))).into();
        for (name, p) in &projects {
            let picture = || {
                let a = by_words(p, START, "Where are you starting?");
                ran(p, &["art-in", &a, "calendar-shield-ink"]);
            };
            match *name {
                "saved" => {
                    picture();
                    ran(p, &["save", "v1"]);
                }
                "unsaved" => picture(),
                "plain" => {
                    let art = p.path("crates/mr-gui-ui/ui/studio-art");
                    std::fs::create_dir_all(&art).unwrap();
                    std::fs::write(art.join("x.png"), "picture").unwrap();
                }
                "undone" => {
                    let (id, _) = slint_words(p, S8_START, false);
                    ran(p, &["text", &id, "Mine here"]);
                    ran(p, &["undo"]);
                }
                "commit" => {
                    let file = "crates/refugium-words/src/mine.rs";
                    std::fs::write(p.path(file), "// mine\n").unwrap();
                    git(p.root(), &["add", "--", file]);
                    git(p.root(), &["commit", "-qm", "mine"]);
                }
                _ => {
                    ran(p, &["save", "v1"]);
                    git(p.root(), &["reset", "-q", "--hard", "HEAD~1"]);
                }
            }
        }
        if let Some((from, to)) = m.folder {
            git(&src, &["mv", from, to]);
        }
        let mut t = std::fs::read_to_string(src.join("studio-base.toml")).unwrap();
        for (from, to) in m.manifest {
            assert!(t.contains(from), "{from}");
            t = t.replace(from, to);
        }
        let head = commit_file(&src, "studio-base.toml", &t);

        let said = open_again(&src, "untouched");
        assert_eq!(said.as_deref(), Some(S8_NEWEST), "{}", m.name);
        assert_eq!(rev(&src, "refs/studio-base/untouched"), Some(head));
        let want = format!("{S8_STAYS}{S8_OTHER}");
        for (name, p) in &projects {
            let state = || {
                (
                    all_files(p.root()),
                    rev(p.root(), "HEAD"),
                    rev(&src, &format!("refs/studio-base/{name}")),
                )
            };
            let was = state();
            for _ in 0..2 {
                let said = open_again(&src, name);
                assert_eq!(said.as_deref(), Some(want.as_str()), "{} {name}", m.name);
                assert!(was == state(), "{} {name}", m.name);
            }
            if *name == "unsaved" {
                ran(p, &["undo"]);
            }
        }
    }
}

/// A project with a picture and a screen saved; and the words it can edit.
fn s8_saved(src: &Path, name: &str) -> (Project, String, String) {
    let p = made(src, name);
    let a = by_words(&p, START, "Where are you starting?");
    ran(&p, &["art-in", &a, "calendar-shield-ink"]);
    ran(&p, &["new-screen", "Mine"]);
    ran(&p, &["save", "v1"]);
    let (id, old) = slint_words(&p, S8_START, false);
    (p, id, old)
}

/// Before any words change: the address is found by them.
fn s8_unsaved_picture(p: &Project) {
    let a = by_words(p, START, "Where are you starting?");
    ran(p, &["art-in", &a, "icon-scan"]);
}

/// The source rewords `old` in the start screen.
fn s8_source_rewords(src: &Path, old: &str) {
    let s = std::fs::read_to_string(src.join(S8_START)).unwrap();
    commit_file(
        src,
        S8_START,
        &swap(&s, &format!("\"{old}\""), "\"Theirs\""),
    );
}

fn s8_stands(
    src: &Path,
    p: &Project,
    name: &str,
) -> (BTreeMap<PathBuf, Vec<u8>>, [Option<String>; 2]) {
    (
        all_files(p.root()),
        [
            rev(p.root(), "HEAD"),
            rev(src, &format!("refs/studio-base/{name}")),
        ],
    )
}

#[test]
fn failed_bring_in_keeps_unsaved_edits() {
    let src = s8_art_source("s8-failed");
    let (a, a_id, old) = s8_saved(&src, "a");
    let (b, b_id, _) = s8_saved(&src, "b");
    // (a) the source changes the line of an unsaved edit.
    s8_unsaved_picture(&a);
    ran(&a, &["text", &a_id, "Mine here"]);
    // (b) it conflicts with a saved edit, and the unsaved one is elsewhere.
    s8_unsaved_picture(&b);
    ran(&b, &["text", &b_id, "Mine here"]);
    ran(&b, &["save", "v2"]);
    let (intro, _) = slint_words(&b, S8_INTRO, false);
    ran(&b, &["text", &intro, "Mine there"]);
    std::fs::write(b.path("crates/mr-gui-ui/ui/studio-art/mine.png"), "picture").unwrap();
    s8_source_rewords(&src, &old);
    let want = format!("{S8_STAYS}{S8_SAVE_FIRST}");
    for (name, p) in [("a", &a), ("b", &b)] {
        let was = s8_stands(&src, p, name);
        let said = open_again(&src, name);
        assert_eq!(said.as_deref(), Some(want.as_str()), "{name}");
        let is = s8_stands(&src, p, name);
        assert!(was == is, "{name}: {:?}", is.1);
    }
}

#[test]
fn save_a_version_line_shows_only_then() {
    let src = s8_art_source("s8-line-fails");
    let (saved, id, old) = s8_saved(&src, "saved");
    ran(&saved, &["text", &id, "Mine here"]);
    ran(&saved, &["save", "v2"]);
    let (unsaved, id, _) = s8_saved(&src, "unsaved");
    ran(&unsaved, &["text", &id, "Mine here"]);
    ran(&unsaved, &["save", "v2"]);
    let (intro, _) = slint_words(&unsaved, S8_INTRO, false);
    ran(&unsaved, &["text", &intro, "Mine there"]);
    s8_source_rewords(&src, &old);
    assert_eq!(open_again(&src, "saved").as_deref(), Some(S8_STAYS));
    let want = format!("{S8_STAYS}{S8_SAVE_FIRST}");
    assert_eq!(open_again(&src, "unsaved").as_deref(), Some(want.as_str()));

    let src = s8_source("s8-line-goes");
    let p = made(&src, "goes");
    let (intro, _) = slint_words(&p, S8_INTRO, false);
    ran(&p, &["text", &intro, "Mine there"]);
    s8_source_adds(&src, S8_CORE);
    assert_eq!(open_again(&src, "goes").as_deref(), Some(S8_JOINED));
}

#[test]
fn project_added_again_says_so() {
    let src = s8_source("s8-again");
    let p = made(&src, "a");
    let (id, _) = slint_words(&p, S8_START, false);
    ran(&p, &["text", &id, "Mine here"]);
    ran(&p, &["save", "v1"]);
    let root = p.root().to_string_lossy().into_owned();
    git(&src, &["worktree", "remove", "--force", &root]);
    assert!(!p.root().exists());
    assert_eq!(
        open_again(&src, "a").as_deref(),
        Some("Added the project “a” again. Its saved versions are still there.")
    );
    assert!(p.read(S8_START).unwrap().contains("Mine here"));
}

#[test]
fn hand_change_review_line_and_refusal() {
    let free = "crates/refugium-words/src/shell.rs";
    let p = s7_project("s8-hand");
    assert_eq!(s8_review(&p), [S8_NOTHING]);
    hand(&p, free, "// by hand\n");
    assert_eq!(s8_review(&p), [s8_by_hand(free)]);
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(3), "{out}");
    hand(&p, free, "// more\n");
    ran(&p, &["confirm", free, "--override", "why"]);
    assert_eq!(s8_review(&p), [S8_NOTHING]);
    hand(&p, free, "// again\n");
    assert_eq!(s8_review(&p), [s8_by_hand(free)]);
    ran(&p, &["revert-path", free]);
    assert_eq!(s8_review(&p), [S8_NOTHING]);

    let p = s7_project("s8-hand-core");
    hand(&p, SAVE_LOAD, "// by hand\n");
    hand(&p, S8_CORE, "// by hand\n");
    assert_eq!(s8_review(&p), [s8_needs(SAVE_LOAD), s8_in_core(S8_CORE)]);
    assert!(s8_orders(&p).is_empty());

    let p = s7_project("s8-hand-root");
    std::fs::write(p.path("Cargo.toml"), "[workspace]\n").unwrap();
    std::fs::write(p.path("scripts/mine.sh"), "true\n").unwrap();
    let git_state = || {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(p.root())
            .args(["ls-files", "-s"])
            .output()
            .unwrap();
        (o.stdout, rev(p.root(), "HEAD"), refs(p.root()))
    };
    let was = git_state();
    assert_eq!(
        s8_review(&p),
        [s8_in_core("Cargo.toml"), s8_in_core("scripts/mine.sh")]
    );
    assert!(was == git_state());

    let p = s7_project("s8-hand-script");
    let p = s7_base_script(&p, Some("echo broken >&2\nexit 9\n"));
    hand(&p, free, "// by hand\n");
    assert_eq!(
        s8_review(&p),
        ["The zone check could not run (broken), so Studio cannot say what needs a decision."]
    );
    says_no(
        p.root(),
        &["confirm", free, "--override", "why"],
        "Not confirmed: the zone check could not run (broken).",
    );
}

#[test]
fn agent_run_headless_follows_the_cli_rules() {
    // `ran`, `cli` and `mr` set STUDIO_NO_RUST_CHECK=1.
    let p = core_project(
        "s8-agent",
        "pub const P0_FIXTURE: &str = \"Fixture words of the core\";\n",
    );
    let (warned, _) = slint_words(&p, SEND, false);
    let was = bytes(&p);
    let (code, out) = cli(&p, &["text", &warned, "Plain words"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(was == bytes(&p), "something was written");
    ran(
        &p,
        &["text", &warned, "Plain words", "--override", "because"],
    );
    let r = records(&p);
    assert_eq!(field(&r[0], "via"), "cli", "{r:?}");
    let core = found(&p, "Fixture words of the core", CORE_WORDS);
    let was = bytes(&p);
    let (code, out) = cli(&p, &["text", &core[0], "New words"]);
    assert_eq!(code, Some(2), "{out}");
    assert!(was == bytes(&p), "something was written");
    assert_eq!(s8_orders(&p).len(), 1);
}

// S9: the window's dialog and Review. The window shows what these return.

use studio_engine::overrides::{self, Asked, Dialog, ReviewRow};
use studio_engine::zones::Finding;

const S9_NEEDS: &str = "Needs a decision";
const S9_OVERRIDES: &str = "Reasons";
const S9_ORDERS: &str = "Core work orders";

fn s9_finding(path: &str, kind: &'static str) -> Finding {
    Finding {
        path: path.into(),
        kind,
    }
}

/// Review's rows as group and text.
fn s9_lines(p: &Project) -> Vec<(String, String)> {
    overrides::review(p)
        .into_iter()
        .map(|r| (r.group, r.text))
        .collect()
}

fn s9_line(group: &str, text: &str) -> (String, String) {
    (group.into(), text.into())
}

fn s9_group(p: &Project, group: &str) -> Vec<ReviewRow> {
    let mut rows = overrides::review(p);
    rows.retain(|r| r.group == group);
    rows
}

#[test]
fn warned_dialog_text_is_the_spec_text() {
    const RULE: &str = "If you go on, Studio makes it and records your reason. See Reasons in Review, the build report and every work order.";
    assert_eq!(
        overrides::warned_dialog(&[s9_finding("a", "funds-words")], "Hid “Send”"),
        Dialog {
            title: "Are you sure?".into(),
            text: format!("This hides “Send”. It changes words on a funds screen. {RULE}"),
            why: "Why?".into(),
            make: "Make it anyway".into(),
            cancel: "Cancel".into(),
        }
    );
    // Two kinds, each once, in the order of SP-4.2.
    let two = overrides::warned_dialog(
        &[
            s9_finding("a", "warning-words"),
            s9_finding("a", "funds-words"),
            s9_finding("b", "funds-words"),
        ],
        "L",
    );
    assert_eq!(
        two.text,
        format!(
            "“L” changes words on a funds screen. {RULE}\nIt also changes the words of a warning the wallet shows."
        )
    );
    for (kind, phrase) in [
        ("route", "the list of the app's screens"),
        ("router", "which screen the app shows when"),
        (
            "bridge",
            "what the screens and the wallet program pass to each other",
        ),
        ("glue", "the wallet program's own code"),
        (
            "secret",
            "the wallet program's code that handles passwords and passphrases",
        ),
        ("funds-words", "words on a funds screen"),
        ("warning-hidden", "a warning the wallet shows"),
        ("warning-words", "the words of a warning the wallet shows"),
        (
            "hand",
            "a change made outside Studio, which Studio cannot check part by part",
        ),
    ] {
        assert_eq!(
            overrides::warned_dialog(&[s9_finding("a", kind)], "L").text,
            format!("“L” changes {phrase}. {RULE}")
        );
    }

    // "Keep it" asks about what is in the file already.
    let kept = "Kept the changes to a/b.rs";
    const KEEP: &str = "If you go on, Studio keeps it and records your reason. See Reasons in Review, the build report and every work order.";
    assert_eq!(
        overrides::warned_dialog(&[s9_finding("a/b.rs", "hand")], kept).text,
        format!(
            "a/b.rs has a change made outside Studio, which Studio cannot check part by part. {KEEP}"
        )
    );
    assert_eq!(
        overrides::warned_dialog(
            &[
                s9_finding("a/b.rs", "hand"),
                s9_finding("a/b.rs", "funds-words")
            ],
            kept
        )
        .text,
        format!(
            "a/b.rs has a change to words on a funds screen. {KEEP}\nIt also has a change made outside Studio, which Studio cannot check part by part."
        )
    );

    // The button is grey until there is a reason, and over 500 characters.
    for none in ["", "   ", "\u{200b}", "--"] {
        assert_eq!(overrides::why_not(none), "Say why first.", "{none:?}");
    }
    assert_eq!(overrides::why_not("because"), "");
    assert_eq!(overrides::why_not(&"a".repeat(500)), "");
    assert_eq!(
        overrides::why_not(&"a".repeat(501)),
        "A reason is at most 500 characters."
    );

    assert_eq!(
        overrides::put_back_dialog("x/y.rs"),
        Dialog {
            title: "Put it back?".into(),
            text: "x/y.rs goes back to what the wallet's core has. Your change to it is lost, and Undo can't bring it back.".into(),
            why: String::new(),
            make: "Put it back".into(),
            cancel: "Cancel".into(),
        }
    );

    // The three new labels, and the button that only a screen of yours not
    // yet put there has.
    let p = s7_project("s9-labels");
    let labelled = |p: &Project, label: &str| {
        let all: Vec<String> = journal::entries(p).into_iter().map(|e| e.label).collect();
        assert!(all.iter().any(|l| l == label), "{label}: {all:?}");
    };
    let why = |p: &Project| p.clone().with_override("because".into(), Via::Window);
    let free = "crates/refugium-words/src/shell.rs";
    hand(&p, free, "// by hand\n");
    studio_engine::hand::confirm(&why(&p), free).unwrap();
    labelled(&p, &format!("Kept the changes to {free}"));
    hand(&p, free, "// again\n");
    studio_engine::hand::revert_path(&p, free).unwrap();
    labelled(&p, &format!("Put {free} back as it was"));

    yours::new_screen(&why(&p), "Walk screen").unwrap();
    let can = |p: &Project, id: &str| {
        let t = Tree::load(p).unwrap();
        let all = screens::list(p, &t).unwrap();
        yours::can_promote(&t, all.iter().find(|s| s.id == id).expect(id))
    };
    assert!(can(&p, "your-walk-screen"));
    assert!(!can(&p, "start"));
    yours::promote_screen(&why(&p), "your-walk-screen").unwrap();
    labelled(&p, "Put the screen “Walk screen” in the app's own screens");
    let t = Tree::load(&p).unwrap();
    for s in screens::list(&p, &t).unwrap() {
        assert!(!yours::can_promote(&t, &s), "{}", s.id);
    }
}

#[test]
fn review_groups_list_overrides_and_core_orders() {
    let p = s7_project("s9-groups");
    assert_eq!(
        s9_lines(&p),
        [
            s9_line(S9_NEEDS, S8_NOTHING),
            s9_line(S9_OVERRIDES, "There are no overrides."),
            s9_line(S9_ORDERS, "There are no core work orders."),
        ]
    );

    let (id, old, path) = funds_warning(&p);
    ran(&p, &["text", &id, "ok", "--override", "why not"]);
    let (sid, slint_old) = slint_words(&p, SEND, false);
    ran(&p, &["text", &sid, "Plain words", "--override", "because"]);
    std::fs::write(
        p.path(CORE_WORDS),
        "pub const P0_FIXTURE: &str = \"Fixture words of the core\";\n",
    )
    .unwrap();
    let core = found(&p, "Fixture words of the core", CORE_WORDS);
    for words in ["New words", "Other words"] {
        let (code, out) = cli(&p, &["text", &core[0], words]);
        assert_eq!(code, Some(2), "{out}");
    }

    let groups: Vec<String> = s9_lines(&p).into_iter().map(|l| l.0).collect();
    assert_eq!(groups, [S9_NEEDS, S9_OVERRIDES, S9_ORDERS, S9_ORDERS]);
    // A program text is no part, so its record has no address; an element's
    // has its own.
    let address = field(records(&p).last().unwrap(), "address").to_owned();
    assert!(address.starts_with("round/send.slint#"), "{address}");
    // Review has the count; the reasons are in their own list.
    assert_eq!(
        s9_group(&p, S9_OVERRIDES),
        [ReviewRow {
            group: S9_OVERRIDES.into(),
            text: "Reasons by an agent: 2. To confirm: 2. Confirmed: 0, of these not looked at a second time: 0.".into(),
            path: String::new(),
            address: String::new(),
        }]
    );
    let listed: Vec<(String, String, Vec<String>)> = studio_engine::reasons::list(&p, "all")
        .unwrap()
        .rows
        .into_iter()
        .map(|r| {
            let files = r
                .records
                .iter()
                .map(|f| format!("{} ({})", f.path, studio_engine::overrides::phrase(&f.kind)))
                .collect();
            (r.edit, r.reason, files)
        })
        .collect();
    assert_eq!(
        listed,
        [
            (
                label(&slint_old, "Plain words"),
                "because".to_owned(),
                vec![format!("{SEND} (words on a funds screen)")]
            ),
            // One action, with what it touched under it.
            (
                label(&old, "ok"),
                "why not".to_owned(),
                vec![
                    format!("{path} (words on a funds screen)"),
                    format!("{path} (the words of a warning the wallet shows)")
                ]
            ),
        ]
    );
    let order = |nnn: &str, words: &str| ReviewRow {
        group: S9_ORDERS.into(),
        text: format!("{nnn} {}", label("Fixture words of the core", words)),
        path: format!("studio-exports/core/2030-01-02-{nnn}/core-order.md"),
        address: String::new(),
    };
    assert_eq!(
        s9_group(&p, S9_ORDERS),
        [order("001", "New words"), order("002", "Other words")]
    );
    // A line that needs a decision, with no record of its own.
    let needs = s9_group(&p, S9_NEEDS);
    assert_eq!(needs[0].path, CORE_WORDS);
    assert_eq!(needs[0].address, "");

    // Changed by hand after the reason was given: the line has the address of
    // that edit's record.
    let text = std::fs::read_to_string(p.path(SEND)).unwrap();
    let text = text.replace("\"Plain words\"", "\"Plainer words\"");
    std::fs::write(p.path(SEND), text).unwrap();
    let needs = s9_group(&p, S9_NEEDS);
    assert!(
        needs.iter().any(|r| r.path == SEND && r.address == address),
        "{needs:?}"
    );
}

#[test]
fn review_lines_for_zone_moves() {
    let src = s8_source("s9-zone");
    let p = made(&src, "a");
    let (to_core, _) = slint_words(&p, S8_START, false);
    let (to_warned, _) = slint_words(&p, S8_INTRO, false);
    ran(&p, &["text", &to_core, "Mine here"]);
    ran(&p, &["text", &to_warned, "Mine there"]);
    s8_zones(
        &src,
        &[
            (S8_START, "zone = \"core\""),
            (S8_INTRO, "zone = \"warned\"\nkind = \"funds-words\""),
        ],
    );
    s8_source_adds(&src, S8_CORE);
    let (p, _) = studio_engine::projects::open_or_make(&src, "a").unwrap();
    let needs = |p: &Project| -> Vec<String> {
        s9_group(p, S9_NEEDS).into_iter().map(|r| r.text).collect()
    };
    assert_eq!(
        needs(&p),
        [s8_now_needs(S8_INTRO), s8_now_core(S8_START)],
        "E-1"
    );
    let free = "crates/refugium-words/src/shell.rs";
    hand(&p, free, "// by hand\n");
    hand(&p, S8_CORE, "// by hand\n");
    assert_eq!(
        needs(&p),
        [
            s8_now_needs(S8_INTRO),
            s8_now_core(S8_START),
            s8_in_core(S8_CORE),
            s8_by_hand(free),
        ]
    );
    // The two of the core have no "Keep it", and they alone ask about the core.
    let rows = s9_group(&p, S9_NEEDS);
    let keep: Vec<bool> = rows.iter().map(overrides::can_keep).collect();
    let core: Vec<bool> = rows.iter().map(overrides::in_the_core).collect();
    assert_eq!(keep, [true, false, false, true]);
    assert_eq!(core, [false, true, true, false]);
    // The same function says the other two groups, after these.
    let groups: Vec<String> = s9_lines(&p).into_iter().map(|l| l.0).collect();
    assert_eq!(
        groups,
        [
            S9_NEEDS,
            S9_NEEDS,
            S9_NEEDS,
            S9_NEEDS,
            S9_OVERRIDES,
            S9_ORDERS
        ]
    );
}

#[test]
fn a_changed_finding_reopens_the_dialog() {
    let p = project("s9-changed");
    let (id, old, path) = funds_warning(&p);
    let before = bytes(&p);
    let funds = s9_finding(&path, "funds-words");
    let warning = s9_finding(&path, "warning-words");
    let ask = |shown: &[Finding]| {
        p.clone()
            .with_override("why not".into(), Via::Window)
            .shown(Asked {
                promotion: None,
                label: label(&old, "ok"),
                will: Some(format!("This changes “{old}” to “ok”.")),
                findings: shown.to_vec(),
            })
    };
    // Shown less than there is, and more: nothing is written.
    for shown in [
        vec![funds.clone()],
        vec![
            funds.clone(),
            warning.clone(),
            s9_finding(&path, "warning-hidden"),
        ],
    ] {
        let q = ask(&shown);
        assert!(ops::set_text(&q, &id, "ok", false).is_err(), "{shown:?}");
        assert_eq!(q.refusal(), Some(3));
        let asked = q.take_asked().expect("asked again");
        assert_eq!(asked.label, label(&old, "ok"));
        assert_eq!(asked.findings, [funds.clone(), warning.clone()]);
        assert_eq!(q.take_asked(), None);
        assert!(before == bytes(&p), "something was written");
        assert_eq!(overrides_file(&p), None);
    }
    // The first refusal, with no reason at all, says what to ask.
    let q = p.clone();
    assert!(ops::set_text(&q, &id, "ok", false).is_err());
    let asked = q.take_asked().expect("asked");
    let q = ask(&asked.findings);
    ops::set_text(&q, &id, "ok", false).unwrap();
    let r = records(&p);
    assert_eq!(r.len(), 2, "{r:?}");
    assert_eq!(field(&r[0], "via"), "window");

    // An edit that writes twice (a copy of the piece, then the change): the
    // dialog is asked until it has shown both, and no more often.
    let p = plant_manifest("s9-twice", |m| {
        let glob = "crates/mr-gui-ui/ui/yours/backup-check.slint";
        let zone = format!("[[zone]]\nglob = \"{glob}\"\nzone = \"warned\"\nkind = \"bridge\"\n\n");
        m.replacen("[[zone]]", &format!("{zone}[[zone]]"), 1)
    });
    let p = Project::open(p.root()).unwrap();
    let why = p.clone().with_override("because".into(), Via::Cli);
    yours::new_screen(&why, "Backup check").unwrap();
    let title = by_words(&why, "yours/backup-check.slint", "Backup check");
    let field_at = yours::add_piece(&why, &title, "field", Place::After)
        .unwrap()
        .address
        .unwrap();
    let text = in_comp(
        &Tree::load(&p).unwrap(),
        "GuardedField",
        "text",
        "root.label",
    );
    let chain = vec![MINE.to_owned(), field_at, text.clone()];
    let style = NewStyle {
        size: Some(17.0),
        ..NewStyle::default()
    };
    let go = |p: &Project| {
        own::here(p, &chain, Aim::Look(&text), |p, h| {
            ops::set_style(p, &h.address(&text), &style, false)
        })
    };
    let was = bytes(&p);
    let count = records(&p).len();
    let q = p.clone();
    assert!(go(&q).is_err());
    let mut shown = q.take_asked().expect("asked");
    let mut asks = 1;
    let o = loop {
        let q = p
            .clone()
            .with_override("because".into(), Via::Window)
            .shown(shown.clone());
        match go(&q) {
            Ok(o) => break o,
            Err(e) => {
                assert!(was == bytes(&p), "{}", e.0);
                assert_eq!(records(&p).len(), count);
                shown = q.take_asked().expect("asked");
                asks += 1;
                assert!(asks <= 2, "{shown:?}");
            }
        }
    };
    assert_eq!(o.overrides.len(), records(&p).len() - count);
}

/// Every word Studio finds in a Core file of the view stands in the kept list
/// with the marker that keeps it (SP-2.7). Some are words a person reads; moving
/// one is a core work order.
#[test]
fn core_words_are_moved_or_listed() {
    const VIEW: &str = "crates/refugium-view/src";
    const FIXTURES: [&str; 3] = [
        "crates/refugium-view/src/dashboard/fixtures.rs",
        "crates/refugium-view/src/fixtures.rs",
        "crates/refugium-view/src/fixtures/wizard.rs",
    ];
    // SP-7.1 entries 13 to 22.
    const CORE: [&str; 10] = [
        "args",
        "child",
        "clipboard",
        "diagnostics",
        "kit_readback/model",
        "launcher",
        "main",
        "protocol",
        "test_hooks",
        "zero_free",
    ];
    let p = project("kept-words");
    let script = "scripts/p0-invariants.sh";
    std::fs::copy(common::repo().join(script), p.path(script)).unwrap();
    let o = std::process::Command::new("bash")
        .args([script, "words", "--list", VIEW])
        .current_dir(p.root())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let listed = String::from_utf8(o.stdout).unwrap();
    // (file, line, literal) -> marker.
    let markers: BTreeMap<(&str, usize, &str), &str> = listed
        .lines()
        .map(|l| {
            let mut f = l.splitn(4, '\t');
            let (file, line) = (f.next().unwrap(), f.next().unwrap());
            let (marker, literal) = (f.next().unwrap(), f.next().unwrap());
            ((file, line.parse().unwrap(), literal), marker)
        })
        .collect();

    let mut kept: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut outside = vec![];
    for t in &RustIndex::load(&p).unwrap().texts {
        let literal = p.read(&t.file).unwrap()[t.range.clone()].replace('\n', "\\n");
        if FIXTURES.contains(&t.file.as_str()) {
            continue;
        }
        if !t.file.starts_with(&format!("{VIEW}/")) {
            let core = CORE
                .iter()
                .any(|f| t.file == format!("crates/mr-gui/src/{f}.rs"));
            if p.manifest().zone_of(&t.file) == zones::Zone::Core && !core {
                outside.push(format!("{}:{} {literal}", t.file, t.line));
            }
            continue;
        }
        let marker = *markers
            .get(&(t.file.as_str(), t.line, literal.as_str()))
            .unwrap_or_else(|| panic!("no line for {}:{} {literal}", t.file, t.line));
        *kept
            .entry((t.file.clone(), literal.clone(), marker.to_owned()))
            .or_default() += 1;
    }
    assert!(outside.is_empty(), "words in a Core path: {outside:#?}");

    let mut got: Vec<String> = kept
        .iter()
        .map(|((file, literal, marker), n)| format!("{file}\t{literal}\t{n}\t{marker}"))
        .collect();
    got.sort();
    let want: Vec<&str> = include_str!("p0_kept_words.tsv").lines().collect();
    let unlisted: Vec<&String> = got
        .iter()
        .filter(|l| l.ends_with("\twords") || !want.contains(&l.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "{} unlisted literals, first: {}",
        unlisted.len(),
        unlisted[0]
    );
    assert_eq!(got, want);
}

/// The words under the address change while the dialog is open: the reason was
/// given for another sentence, so nothing is written and it is asked again.
#[test]
fn a_changed_sentence_reopens_the_dialog() {
    let p = project("s9-sentence");
    let (id, old) = slint_words(&p, SEND, false);
    let q = p.clone();
    assert!(ops::set_text(&q, &id, "Stop", false).is_err());
    let shown = q.take_asked().expect("asked");
    assert_eq!(shown.label, label(&old, "Stop"));
    ran(&p, &["text", &id, "Halt it", "--override", "other"]);
    let before = bytes(&p);
    let ask = |shown: Asked| {
        p.clone()
            .with_override("why not".into(), Via::Window)
            .shown(shown)
    };
    let q = ask(shown);
    assert!(ops::set_text(&q, &id, "Stop", false).is_err());
    let again = q.take_asked().expect("asked again");
    assert_eq!(again.label, label("Halt it", "Stop"));
    assert!(before == bytes(&p), "something was written");
    assert_eq!(records(&p).len(), 1);
    ops::set_text(&ask(again), &id, "Stop", false).unwrap();
    let last = records(&p).pop().unwrap();
    assert_eq!(field(&last, "edit"), label("Halt it", "Stop"));
    assert_eq!(field(&last, "reason"), "why not");
}

#[path = "real_source_s8/rows.rs"]
mod rows8;

#[path = "real_source_fu/rows.rs"]
mod rows_fu;

#[path = "real_source_jr/rows.rs"]
mod rows_jr;

#[path = "real_source_tour/rows.rs"]
mod rows_tour;

#[path = "real_source_p1/rows.rs"]
mod rows_p1;

#[path = "real_source_page/rows.rs"]
mod rows_page;

#[path = "real_source_wish/rows.rs"]
mod rows_wish;

#[path = "real_source_look/rows.rs"]
mod rows_look;

#[path = "real_source_hand/rows.rs"]
mod rows_hand;

/// Test in a child so the user's Git config and the other tests are left alone.
fn clean_settings(test: &str) -> bool {
    if std::env::var("STUDIO_CHILD").as_deref() == Ok(test) {
        return true;
    }
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    std::fs::create_dir_all(&home).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    for key in [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "EMAIL",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "STUDIO_PROJECTS",
        "STUDIO_BUILDS",
        "XDG_DATA_HOME",
    ] {
        child.env_remove(key);
    }
    child
        .args(["--exact", test, "--nocapture"])
        .env("STUDIO_CHILD", test)
        .env("HOME", &home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    let run = |child: &mut std::process::Command| {
        let result = child.output().unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{result:?}"
        );
    };
    run(&mut child);
    if test == "folders_when_nothing_is_set" {
        run(child
            .env("XDG_DATA_HOME", home.join("data"))
            .env("STUDIO_PROJECTS", home.join("other")));
    }
    false
}

fn saved_without_identity(name: &str) -> (PathBuf, Project) {
    let src = source_repo(name);
    git(&src, &["config", "--local", "--unset", "user.name"]);
    git(&src, &["config", "--local", "--unset", "user.email"]);
    git(&src, &["config", "--local", "user.useConfigOnly", "true"]);
    let p = made(&src, "plain");
    std::fs::write(p.path("crates/refugium-words/src/wizard.rs"), "// mine\n").unwrap();
    versions::save(&p, "v1").unwrap();
    (src, p)
}

#[test]
fn a_newer_source_goes_in_without_a_git_name() {
    if !clean_settings("a_newer_source_goes_in_without_a_git_name") {
        return;
    }
    let (src, p) = saved_without_identity("newer-unnamed");
    let file = "crates/refugium-words/src/shell.rs";
    commit_file(&src, file, "// theirs\n");
    assert_eq!(
        open_again(&src, "plain").as_deref(),
        Some("The newest source was joined with your edits.")
    );
    assert_eq!(
        std::fs::read_to_string(p.path(file)).unwrap(),
        "// theirs\n"
    );
    assert_eq!(
        std::fs::read_to_string(p.path("crates/refugium-words/src/wizard.rs")).unwrap(),
        "// mine\n"
    );
}

#[test]
fn saved_versions_do_not_name_the_maintainer() {
    if !clean_settings("saved_versions_do_not_name_the_maintainer") {
        return;
    }
    let (_, p) = saved_without_identity("saved-unnamed");
    let log = std::process::Command::new("git")
        .current_dir(p.root())
        .args(["log", "-1", "--format=%an %ae"])
        .output()
        .unwrap();
    assert!(log.status.success());
    assert_eq!(
        String::from_utf8(log.stdout).unwrap().trim(),
        "Refugium Studio studio@example.invalid"
    );
}

#[test]
fn folders_when_nothing_is_set() {
    if !clean_settings("folders_when_nothing_is_set") {
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    if std::env::var_os("XDG_DATA_HOME").is_some() {
        assert_eq!(studio_engine::projects::projects_dir(), home.join("other"));
        assert_eq!(
            studio_engine::build::builds_dir(),
            home.join("data/refugium-studio/builds")
        );
    } else {
        let root = home.join(".local/share/refugium-studio");
        assert_eq!(
            studio_engine::projects::projects_dir(),
            root.join("projects")
        );
        assert_eq!(studio_engine::build::builds_dir(), root.join("builds"));
    }
}
