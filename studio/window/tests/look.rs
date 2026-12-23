//! The style buttons' edit, on a fresh project.

#[path = "../../engine/tests/common/mod.rs"]
mod common;
#[path = "../src/look.rs"]
mod look;

use studio_engine::flags::Shown;
use studio_engine::ops::NewStyle;
use studio_engine::slint_tree::Tree;

/// Words the running app fills in: the source holds no warning, the app shows
/// one.
#[test]
fn the_style_buttons_ask_about_a_warning_only_the_app_shows() {
    let p = common::project("window-style-shown");
    let t = Tree::load(&p).unwrap();
    let file = "wallet.slint";
    let a = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file)
        .find(|&e| {
            (t.elems[e].binds.iter()).any(|b| t.text(file, &b.value) == "ShellBridge.esc-hint")
        })
        .map(|e| t.address(e))
        .unwrap();
    let s = NewStyle {
        size: Some(13.0),
        ..NewStyle::default()
    };
    let shown = [Shown {
        at: vec![a.clone()],
        text: "Move these coins before then.".into(),
        amber: Some(false),
    }];
    let e = look::restyle(&p, &[], &a, &s, true, &shown, &[]).unwrap_err();
    assert_eq!(p.refusal(), Some(3), "{e}");
}

/// A repeated text: the row clicked is plain, and another row shows a warning.
#[test]
fn the_style_buttons_ask_about_a_warning_another_row_shows() {
    let p = common::project("window-style-row");
    let t = Tree::load(&p).unwrap();
    let file = "wallet.slint";
    let a = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == file)
        .find(|&e| (t.elems[e].binds.iter()).any(|b| t.text(file, &b.value) == "line"))
        .map(|e| t.address(e))
        .unwrap();
    let s = NewStyle {
        size: Some(6.0),
        ..NewStyle::default()
    };
    let shown = [Shown {
        at: vec![a.clone()],
        text: "Balance 0.5".into(),
        amber: Some(false),
    }];
    let others = ["Move these coins before then.".to_owned()];
    let e = look::restyle(&p, &[], &a, &s, true, &shown, &others).unwrap_err();
    assert_eq!(p.refusal(), Some(3), "{e}");
}
