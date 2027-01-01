//! Studio: rule 3 of the spec 7.1, a warning pushed out of
//! sight. A heading, room and a warning under them are planted at the top of a
//! screen's column and committed as the base.

use super::{Real, real};
use crate::common::git;

const NODE: &str = "crates/mr-gui-ui/ui/round/node.slint";
const SEND: &str = "crates/mr-gui-ui/ui/round/send.slint";
const SHELL: &str = "crates/mr-gui-ui/ui/shell.slint";
const WARNING: &str = "“Never share your seed words.”";
const OUT: &str = "is then out of sight on";

fn planted(room: u32) -> String {
    format!(
        "            Text {{ text: \"Planted heading\"; font-size: 20px; }}\n            \
         Rectangle {{ height: {room}px; }}\n            \
         VerticalLayout {{ Text {{ text: \"Never share your seed words.\"; }} }}\n"
    )
}

impl Real {
    fn change(&self, file: &str, after: &str, add: &str) {
        let at = self.root.join(file);
        let source = std::fs::read_to_string(&at).unwrap();
        let cut = source.find(after).expect(after) + after.len();
        let new = format!("{}{add}{}", &source[..cut], &source[cut..]);
        std::fs::write(at, new).unwrap();
    }

    /// The source as it stands now is the base.
    fn base(&self) {
        git(&self.root, &["commit", "-qam", "planted"]);
        git(
            &self.root,
            &["update-ref", "refs/studio-base/studio-drawn", "HEAD"],
        );
    }

    /// The Node screen's column starts with the heading and the warning.
    fn plant_node(&self, room: u32) {
        let block = format!(
            "        VerticalLayout {{\n            alignment: start;\n{}        }}\n",
            planted(room)
        );
        let after = "        padding-right: Theme.page-inset;\n";
        let source = std::fs::read_to_string(self.root.join(NODE)).unwrap();
        let column = &source[source.find("export component NodeScreen").unwrap()..];
        let upto = &column[..column.find(after).unwrap() + after.len()];
        self.change(NODE, upto, &block);
    }

    /// An edit by an agent that rule 3 alone asks about.
    fn out_of_sight(&self, args: &[&str], on: &str) -> String {
        let before = self.state();
        let (code, said) = self.studio(args);
        assert_eq!(code, 3, "{args:?}: {said}");
        let sentence = format!("The warning {WARNING} {OUT} {on} until one scrolls");
        assert!(said.contains(&sentence), "{args:?}: {said}");
        assert_eq!(self.state(), before, "{args:?} left something behind");
        said
    }

    fn heading(&self, file: &str) -> String {
        self.part(file, "“Planted heading” (text)")
    }
}

#[test]
fn a_warning_pushed_out_of_sight_asks() {
    let r = real();
    r.plant_node(370);
    let after = "            alignment: start;\n";
    let source = std::fs::read_to_string(r.root.join(SEND)).unwrap();
    let column = &source[source.find("body := VerticalLayout {").unwrap()..];
    let upto = &column[..column.find(after).unwrap() + after.len()];
    r.change(SEND, upto, &planted(300));
    r.base();
    let (node, send) = (r.heading("round/node.slint"), r.heading("round/send.slint"));

    // A move that leaves it in sight is made.
    let warning = r.part("round/node.slint", &format!("{WARNING} (text)"));
    let around = warning.rsplit_once('.').unwrap().0;
    r.made(&["move", around, "up"]);
    r.made(&["undo"]);

    // A record of the same part without the mark does not stand for it.
    let bot = ["--agent", "Claude"];
    let by = |args: &[&str]| -> Vec<String> {
        [args, &bot].concat().iter().map(|s| (*s).into()).collect()
    };
    let made = |args: &[&str]| {
        let a = by(args);
        r.made(&a.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let small = ["style", &warning, "--size", "22"];
    made(&[&small[..], &["--override", "a bit larger"]].concat());
    let big = ["style", &warning, "--size", "40"];
    let said = r.out_of_sight(&big, "Node");
    assert!(said.contains("(window 960 x 560)."), "{said}");
    assert!(!said.contains("changes the look of"), "{said}");
    r.made(&["undo"]);

    // A larger heading, harmless at 1240 x 640, pushes it down at 960 x 560:
    // two of them, in two files, with one reason.
    for (heading, on) in [(&node, "Node"), (&send, "Send")] {
        let larger = ["style", heading, "--size", "70"];
        let said = r.out_of_sight(&larger, on);
        assert!(!said.contains("changes the look of"), "{said}");
        made(&[&larger[..], &["--override", "a bigger heading"]].concat());
    }
    let listed = r.made(&["reasons", "to-confirm", "--json"]);
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let ours: Vec<&serde_json::Value> = (listed.as_array().unwrap().iter())
        .filter(|a| a["reason"] == "a bigger heading")
        .collect();
    assert_eq!(ours.len(), 2, "{listed}");
    for one in &ours {
        assert_eq!(one["same"], serde_json::json!([]), "{listed}");
    }
    let id = ours[0]["id"].as_str().unwrap();
    // A person at a terminal (the debug stand-in).
    let o = crate::common::studio()
        .arg("--project")
        .arg(&r.root)
        .args(["confirm-reason", id, "--same", "--person", "Ann"])
        .env("STUDIO_TERMINAL", "1")
        .output()
        .unwrap();
    let said = String::from_utf8([o.stdout, o.stderr].concat()).unwrap();
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(
        said.contains(
            "are confirmed one at a time. Nothing was changed. Run it again without --same."
        ),
        "{said}"
    );
}

/// See-through words cannot be read: that alone is asked, not
/// the look as well.
#[test]
fn covered_wins_over_a_look() {
    let r = real();
    r.plant_node(100);
    r.base();
    let warning = r.part("round/node.slint", &format!("{WARNING} (text)"));
    let (code, said) = r.studio(&["style", &warning, "--color", "#FFFFFF08"]);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains("can then no longer be read on Node"),
        "{said}"
    );
    assert!(!said.contains("changes the look of"), "{said}");
    assert!(!said.contains(OUT), "{said}");
}

/// A copy of a screen is watched by both kinds of rule, and named by its own
/// name.
#[test]
fn a_copy_screen_is_watched_and_named() {
    let r = real();
    // The copy stands higher on its page than the screen it is of.
    r.plant_node(430);
    r.base();
    r.copy("node", "Mine");
    let file = "yours/mine.slint";
    let warning = r.part(file, &format!("{WARNING} (text)"));
    let (code, said) = r.studio(&["style", &warning, "--size", "22"]);
    assert_eq!(code, 3, "{said}");
    let look = format!("This changes the look of the warning {WARNING} on Mine.");
    assert!(said.contains(&look), "{said}");
    let heading = r.heading(file);
    r.out_of_sight(&["style", &heading, "--size", "70"], "Mine");
}

const FIRST: &str = "“Never share a seed.”";

/// A reason given for how a warning looks is none for where it stands.
#[test]
fn a_reason_for_a_look_does_not_count_for_out_of_sight() {
    let r = real();
    r.plant_node(360);
    let second = "VerticalLayout { Text { text: \"Never share your seed words.\"; } }";
    let source = std::fs::read_to_string(r.root.join(NODE)).unwrap();
    let both = format!(
        "VerticalLayout {{ Text {{ text: \"Never share a seed.\"; }} }}\n            {second}"
    );
    std::fs::write(r.root.join(NODE), source.replace(second, &both)).unwrap();
    r.base();
    let first = r.part("round/node.slint", &format!("{FIRST} (text)"));
    // The first is asked for its look, and the second goes out of sight.
    let size = |px: &'static str| ["style", &first, "--size", px];
    let (code, said) = r.studio(&size("30"));
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains(&format!("look of the warning {FIRST}")),
        "{said}"
    );
    let gone = format!("The warning {WARNING} {OUT} Node");
    assert!(said.contains(&gone), "{said}");
    r.made(&[&size("30")[..], &["--override", "larger"]].concat());
    // Now the first goes out of sight itself: nothing said that may.
    let (code, said) = r.studio(&size("60"));
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains(FIRST) && said.contains("out of sight"),
        "{said}"
    );
}

/// The same words twice on a screen: that one is covered says nothing of the
/// other, which is pushed out of sight.
#[test]
fn words_covered_in_one_place_are_still_watched_in_another() {
    let r = real();
    r.plant_node(350);
    let heading = "            Text { text: \"Planted heading\"; font-size: 20px; }\n";
    let top = "VerticalLayout { Text { text: \"Never share your seed words.\"; } }\n";
    let source = std::fs::read_to_string(r.root.join(NODE)).unwrap();
    let both = format!("            {top}{heading}");
    std::fs::write(r.root.join(NODE), source.replace(heading, &both)).unwrap();
    r.base();
    let upper = r.part("round/node.slint", &format!("{WARNING} (text)"));
    let args = ["style", &upper, "--color", "#FFFFFF08", "--size", "40"];
    let (code, said) = r.studio(&args);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains("can then no longer be read on Node"),
        "{said}"
    );
    assert!(said.contains(&format!("{OUT} Node")), "{said}");
}

/// A bar that stays at the foot of the window hides what goes under it.
#[test]
fn a_warning_pushed_under_a_footer_is_out_of_sight() {
    let r = real();
    r.plant_node(330);
    let source = std::fs::read_to_string(r.root.join(SHELL)).unwrap();
    let window = source.find("export component AppWindow").unwrap();
    let end = window + source[window..].find("\n}\n").unwrap();
    let footer = "\n    Rectangle { y: root.height - 40px; height: 40px; background: #101010; }";
    let new = format!("{}{footer}{}", &source[..end], &source[end..]);
    std::fs::write(r.root.join(SHELL), new).unwrap();
    r.base();
    let heading = r.heading("round/node.slint");
    let said = r.out_of_sight(&["style", &heading, "--size", "40"], "Node");
    assert!(said.contains("(window 960 x 560)."), "{said}");
}

/// An app that does not draw the small window makes Studio ask, and say so,
/// also when something else is asked about.
#[test]
fn a_sight_that_was_not_looked_at_is_said() {
    let r = real();
    r.plant_node(100);
    let app = "studio/app/src/drawn.rs";
    let source = std::fs::read_to_string(r.root.join(app)).unwrap();
    let old = source.replace(
        "\"framed\": framed, \"small\": small}",
        "\"framed\": framed}",
    );
    assert_ne!(old, source);
    std::fs::write(r.root.join(app), old).unwrap();
    r.base();
    studio_engine::shots::build(&studio_engine::Project::open(&r.root).unwrap()).unwrap();
    let warning = r.part("round/node.slint", &format!("{WARNING} (text)"));
    let (code, said) = r.studio(&["style", &warning, "--color", "#FFFFFF08"]);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains("can then no longer be read on Node"),
        "{said}"
    );
    let unlooked = "Studio could not see whether a warning is pushed out of sight: ";
    assert!(said.contains(unlooked), "{said}");
}

/// Two warnings with the same words: a reason for one is none for the other.
#[test]
fn a_reason_for_one_of_two_same_warnings_is_not_for_the_other() {
    let r = real();
    r.plant_node(360);
    let second = "VerticalLayout { Text { text: \"Never share your seed words.\"; } }";
    let source = std::fs::read_to_string(r.root.join(NODE)).unwrap();
    let both = format!("{second}\n            {second}");
    std::fs::write(r.root.join(NODE), source.replace(second, &both)).unwrap();
    r.base();
    let heading = r.heading("round/node.slint");
    let size = |px: &'static str| ["style", &heading, "--size", px];
    let said = r.out_of_sight(&size("30"), "Node");
    assert!(!said.contains("and 1 more"), "{said}");
    r.made(&[&size("30")[..], &["--override", "a bigger heading"]].concat());
    let (code, said) = r.studio(&size("70"));
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("out of sight on Node"), "{said}");
}

/// Words that one design covers are still watched in the others.
#[test]
fn a_warning_covered_in_one_design_is_watched_in_the_others() {
    let r = real();
    r.plant_node(370);
    // A bar that only the paper design has, further down the page: the warning
    // goes under it there, and only out of sight on the others.
    let source = std::fs::read_to_string(r.root.join(NODE)).unwrap();
    let block = format!(
        "        VerticalLayout {{\n            alignment: start;\n{}        }}\n",
        planted(370)
    );
    let bar = "        Rectangle { y: 440px; height: 60px; \
               background: Theme.paper ? #101010 : transparent; }\n";
    let new = format!("        Rectangle {{\n        height: 500px;\n{block}{bar}        }}\n");
    assert!(source.contains(&block));
    std::fs::write(r.root.join(NODE), source.replace(&block, &new)).unwrap();
    r.base();
    let heading = r.heading("round/node.slint");
    let (code, said) = r.studio(&["style", &heading, "--size", "70"]);
    assert_eq!(code, 3, "{said}");
    let covered = "can then no longer be read on Node (dashboard design: Map on paper).";
    assert!(said.contains(covered), "{said}");
    assert!(said.contains(&format!("{OUT} Node")), "{said}");
}

#[test]
fn the_smallest_window_is_read_from_the_wallet() {
    let r = real();
    r.plant_node(300);
    r.base();
    let heading = r.heading("round/node.slint");
    let larger = ["style", &heading, "--size", "70"];
    // At 960 x 560 the warning stays in sight.
    r.made(&larger);
    r.made(&["undo"]);
    git(&r.root, &["reset", "-q", "--hard"]);

    let source = std::fs::read_to_string(r.root.join(SHELL)).unwrap();
    let lower = source.replacen("min-height: 560px;", "min-height: 500px;", 1);
    assert_ne!(lower, source);
    std::fs::write(r.root.join(SHELL), lower).unwrap();
    r.base();
    let said = r.out_of_sight(&larger, "Node");
    assert!(said.contains("(window 960 x 500)."), "{said}");
}

/// A record that replaces one with the unseen mark keeps the mark, also where
/// the later edit pushes nothing out of sight (the spec 7.2).
#[test]
fn a_record_that_replaces_an_unseen_one_keeps_the_mark() {
    let r = real();
    r.plant_node(370);
    r.base();
    let warning = r.part("round/node.slint", &format!("{WARNING} (text)"));
    let looks = || -> Vec<serde_json::Value> {
        let text = std::fs::read_to_string(r.root.join(".studio/overrides.json")).unwrap();
        let all: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
        all.into_iter()
            .filter(|x| x["kind"] == "warning-look" && x["address"] == warning.as_str())
            .collect()
    };
    let size = |px: &'static str, why: &'static str| {
        let args = ["style", &warning, "--size", px, "--override", why];
        r.made(&[&args[..], &["--agent", "Claude"]].concat());
    };
    size("40", "larger");
    let first = looks();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0]["unseen"], true, "{first:?}");
    // A person confirms it, so an agent's later change is asked again.
    let o = crate::common::studio()
        .arg("--project")
        .arg(&r.root)
        .args(["confirm-reason", first[0]["id"].as_str().unwrap()])
        .args(["--person", "Ann"])
        .env("STUDIO_TERMINAL", "1")
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    // Smaller again, so the edit itself pushes nothing out of sight.
    size("22", "smaller again");
    let now = looks();
    let new: Vec<&serde_json::Value> = (now.iter())
        .filter(|x| x["reason"] == "smaller again")
        .collect();
    assert_eq!(new.len(), 1, "{now:?}");
    assert_eq!(new[0]["unseen"], true, "{now:?}");
}
