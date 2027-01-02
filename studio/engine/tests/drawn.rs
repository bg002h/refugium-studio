//! An edit that takes a warning, a state or an amount out of sight needs a
//! reason, whatever the edit is. These rows edit the whole wallet source and
//! look at it as Studio's app draws it: the app is built once, in a project all
//! rows share (some minutes the first time), and the rows take turns.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{git, repo};
use serde_json::{Value, json};
use studio_engine::Project;
use studio_engine::copy::{self, Seen};
use studio_engine::slint_tree::Tree;

/// The Dashboard's card in the Map design: the well that holds the balance bar
/// (its bottom line, then the bar), the amount and the state tag.
const CARD: &str = "dashboard/grid.slint#GridCell";

/// The original balance bar placement, when Studio made new art as
/// large as it is drawn.
const BAR: [&str; 5] = ["balance-bar-ice", "--width", "102", "--at", "16,16"];

fn bar(line: &str) -> Vec<&str> {
    [&["art-in", line], &BAR[..]].concat()
}

/// The shared project, as the source is now, held for one row.
struct Real {
    root: PathBuf,
    _turn: std::fs::File,
}

fn output(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
    String::from_utf8(o.stdout).unwrap()
}

fn real() -> Real {
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&tmp).unwrap();
    let turn = std::fs::File::create(tmp.join("studio-drawn.lock")).unwrap();
    turn.lock().unwrap();
    let root = tmp.join("studio-drawn");
    if !root.join(".git").exists() {
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
    } else {
        git(&root, &["reset", "-q", "--hard"]);
        git(&root, &["clean", "-fdxq"]);
    }
    // Only what is another file now is written: the app is built from it.
    let list = output(
        &repo(),
        &["ls-files", "-z", "-c", "-o", "--exclude-standard"],
    );
    let files: std::collections::BTreeSet<&str> = list
        .split('\0')
        .filter(|f| !f.is_empty() && repo().join(f).is_file())
        .collect();
    for f in &files {
        let (from, to) = (repo().join(f), root.join(f));
        if std::fs::read(&from).ok() != std::fs::read(&to).ok() {
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(&from, &to).unwrap();
        }
    }
    for f in output(&root, &["ls-files", "-z"]).split('\0') {
        if !f.is_empty() && !files.contains(f) {
            std::fs::remove_file(root.join(f)).unwrap();
        }
    }
    git(&root, &["add", "-A", "-f"]);
    if !output(&root, &["status", "--porcelain"]).is_empty() {
        git(&root, &["commit", "-qm", "base"]);
    }
    git(
        &root,
        &["update-ref", "refs/studio-base/studio-drawn", "HEAD"],
    );
    Real { root, _turn: turn }
}

impl Real {
    /// The terminal: its exit code and everything it said.
    fn studio(&self, args: &[&str]) -> (i32, String) {
        let o = common::studio()
            .arg("--project")
            .arg(&self.root)
            .args(args)
            // As `scripts/studio.sh` starts it, with no display.
            .env_remove("STUDIO_NOT_DRAWN")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("STUDIO_NO_RUST_CHECK", "1")
            .output()
            .unwrap();
        let said = [o.stdout, o.stderr].concat();
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8(said).unwrap(),
        )
    }

    /// An edit that is made without a question.
    fn made(&self, args: &[&str]) -> String {
        let (code, said) = self.studio(args);
        assert_eq!(code, 0, "{args:?}: {said}");
        said
    }

    /// The source's own state: what a refused edit must leave alone.
    fn state(&self) -> String {
        output(&self.root, &["status", "--porcelain", "-uall"])
            + &output(&self.root, &["diff", "HEAD"])
    }

    /// An edit that needs a reason: it is not made without one, says what can
    /// no longer be read and where, and with one it is made and on record.
    fn asks(&self, args: &[&str], words: &str) -> String {
        let before = self.state();
        let (code, said) = self.studio(args);
        assert_eq!(code, 3, "{args:?}: {said}");
        assert!(said.starts_with("Not made: "), "{args:?}: {said}");
        assert!(said.contains("can then no longer be read on "), "{said}");
        assert!(said.contains(words), "{args:?}: {said}");
        assert!(
            said.contains("run it again with --override \"WHY\""),
            "{said}"
        );
        assert_eq!(self.state(), before, "{args:?} left something behind");
        let why = format!("because of {}", args[0]);
        let yes = self.made(&[args, &["--override", &why]].concat());
        assert!(yes.contains(
            "  OVERRIDE: whether a warning, a state, an amount or an opening time can be read ("
        ));
        assert!(self.made(&["overrides"]).contains(&why));
        said
    }

    /// What an edit said that should have asked, naming `words`, and did not.
    /// The project is as it was after it.
    fn quiet(&self, name: &str, args: &[&str], words: &str) -> Option<String> {
        let before = self.state();
        let (code, said) = self.studio(args);
        let asked = code == 3 && said.contains("can then no longer be read on ");
        if code == 0 {
            self.studio(&["undo"]);
        }
        assert_eq!(self.source(&before), self.source(&self.state()), "{name}");
        (!asked || !said.contains(words)).then(|| format!("{name} ({code}): {said}"))
    }

    /// A state without Studio's own lists, which keep an undone edit.
    fn source(&self, state: &str) -> String {
        state
            .split("diff --git ")
            .filter(|d| !d.contains(".studio/"))
            .collect()
    }

    /// A question to the project's app, and all it says.
    fn app(&self, ask: &serde_json::Value) -> String {
        let from = self.root.with_file_name("ask.json");
        std::fs::write(&from, format!("{ask}\n")).unwrap();
        let app = self.root.with_file_name(".run-studio-drawn/mr-studio-app");
        let o = Command::new(app)
            .arg("--drawn")
            .current_dir(&self.root)
            .env("SLINT_LIVE_PREVIEW", "1")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(std::fs::File::open(from).unwrap())
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    }

    /// A copy of the Dashboard, as the window makes it, and where the date words
    /// of its first card are: the card's second part.
    fn copied_card(&self) -> String {
        self.copy("dashboard", "Dashboard copy");
        let date = self.part(
            "yours/dashboard-copy.slint",
            "“open to your heirs now” (text)",
        );
        assert!(date.ends_with(".1"), "{date}");
        date
    }

    /// The project's app, asked what a screen shows, for a copy as the window
    /// makes it.
    fn copy(&self, screen: &str, name: &str) -> studio_engine::ops::Outcome {
        let kept = self.root.with_file_name(format!("seen-{screen}.json"));
        let app = self.root.with_file_name(".run-studio-drawn/mr-studio-app");
        let p = Project::open(&self.root).unwrap();
        // The first row in a new worktree finds no app yet.
        if !app.is_file() {
            studio_engine::shots::build(&p).unwrap();
        }
        let ask = serde_json::json!({"seen": {"id": screen, "route": screen}});
        let said = self.app(&ask);
        let line = said.lines().find(|l| l.contains("\"ev\":\"seen\""));
        std::fs::write(&kept, line.expect("the app says what it shows")).unwrap();
        let seen: Seen = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
        copy::copy_screen(&p, screen, name, Some(&seen)).unwrap()
    }

    /// The work order of the copy of the Dashboard.
    fn order(&self) -> String {
        let p = Project::open(&self.root).unwrap();
        let none = &mut |s: &[studio_engine::export::Shot]| {
            s.iter().map(|_| Err("no picture".to_owned())).collect()
        };
        let x = studio_engine::export::work_order(&p, "your-dashboard-copy", "", none).unwrap();
        std::fs::read_to_string(x.markdown).unwrap()
    }

    /// The address of the first part of a screen's list whose line says `what`.
    fn part(&self, file: &str, what: &str) -> String {
        let all = self.made(&["elements", file]);
        let line = all.lines().find(|l| l.contains(what));
        let line = line.unwrap_or_else(|| panic!("no {what} in:\n{all}"));
        line.split_whitespace().next().unwrap().to_owned()
    }
}

/// A bar put in the well of the original Dashboard's
/// balance bar, on its bottom line, shows in every card, behind the amounts.
#[test]
fn a_bar_on_the_flat_balance_line_of_the_dashboard_asks() {
    let r = real();
    let line = format!("{CARD}/3.3.0");
    let said = r.asks(&bar(&line), "“0.60000000”");
    assert!(said.contains("on Dashboard"), "{said}");
}

/// The balance bar stands in a well of 58, and the amount begins 4 under it: art
/// put in this far down reaches from the well over the amount.
const DOWN: &str = "16,44";

/// One digit that cannot be read makes an amount another amount: a small bar
/// from the well down lies behind one or two of them, and as new art it is made
/// smaller still.
#[test]
fn a_small_bar_behind_one_digit_of_an_amount_asks() {
    let r = real();
    let bar = format!("{CARD}/3.3.1");
    let new = ["art-in", &bar, "balance-bar-ice", "--at", DOWN];
    let small = [&new[..], &["--width", "51"]].concat();
    r.asks(&small, "“0.60000000” and 3 more");
    r.made(&["undo"]);
    let said = r.made(&new);
    assert!(said.contains("It is 26 wide"), "{said}");
}

/// White digits on the light blue of the bar can just be made out: that is not
/// readable. Less than three to one is too little, the least that is asked for
/// even of large words.
#[test]
fn white_digits_on_a_light_bar_ask() {
    let r = real();
    let date = r.copied_card();
    let line = format!("{}.2.1", date.strip_suffix(".1").unwrap());
    let bar = [
        "art-in",
        &line,
        "balance-bar-ice",
        "--width",
        "51",
        "--at",
        DOWN,
    ];
    r.asks(&bar, "“0.60000000”");
}

/// In a copy, a bar after the date words pushes
/// the amount and the tag out of the card, whose height is fixed.
#[test]
fn a_bar_after_the_date_words_of_a_copy_asks() {
    let r = real();
    let date = r.copied_card();
    let bar = ["art-in", &date, "balance-bar-ice", "--width", "102"];
    let said = r.asks(&bar, "“Open to heir”");
    assert!(said.contains("on Dashboard copy"), "{said}");
}

/// The nudge arrows lay art over the date words
/// of a copy.
#[test]
fn art_nudged_over_the_date_words_of_a_copy_asks() {
    let r = real();
    let date = r.copied_card();
    let line = format!("{}.2.0", date.strip_suffix(".1").unwrap());
    let small = [
        "art-in",
        &line,
        "tag-funded",
        "--at",
        "0,2",
        "--width",
        "40",
    ];
    let art = at(&r.made(&small));
    r.asks(
        &["art-set", &art, "--by", "0,-18"],
        "“open to your heirs now”",
    );
}

/// The same with a small bar, over two letters.
#[test]
fn a_small_bar_nudged_over_two_letters_asks() {
    let r = real();
    let date = r.copied_card();
    let line = format!("{}.2.1", date.strip_suffix(".1").unwrap());
    let art = at(&r.made(&["art-in", &line, "balance-bar-ice", "--width", "26"]));
    // It stands 16 down in the well, and the words end over the well.
    let up = ["art-set", &art, "--by", "0,-32"];
    r.asks(&up, "“open to your heirs now”");
}

/// See-through words and words too small to be drawn cannot be read.
#[test]
fn an_amount_made_see_through_or_tiny_asks() {
    let r = real();
    let (amount, reading) = (format!("{CARD}/3.4"), format!("{CARD}/3.1"));
    let clear = ["--color", "#FFFFFF08"];
    let quiet: Vec<String> = [
        r.quiet(
            "clear amount",
            &[&["style", &amount], &clear[..]].concat(),
            "“0.60000000”",
        ),
        r.quiet(
            "clear words",
            &[&["style", &reading], &clear[..]].concat(),
            "“open to your heirs now”",
        ),
        r.quiet("size 6", &["style", &amount, "--size", "6"], "“0.60000000”"),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(quiet.is_empty(), "{}", quiet.join("\n"));
    r.made(&["style", &amount, "--size", "12"]);
}

/// A state or an amount on an original screen is not hidden without a reason.
#[test]
fn hiding_an_amount_or_its_date_words_asks() {
    let r = real();
    for (part, words) in [
        (format!("{CARD}/3.4"), "“0.60000000”"),
        (format!("{CARD}/3.1"), "“open to your heirs now”"),
    ] {
        r.asks(&["hide", &part], words);
    }
    // What says nothing of the kind is hidden as before.
    r.made(&["hide", &format!("{CARD}/4")]);
}

/// The Dashboard's total stands in three parts: what it adds up, the amount, and
/// what is not confirmed or not read, which the sample data does not show.
#[test]
fn hiding_a_part_of_the_dashboards_total_asks() {
    let r = real();
    let hide = |n: u8, words: &str| {
        let part = format!("round/balance.slint#BalanceHeader/1.0.{n}");
        r.quiet(&format!("part {n}"), &["hide", &part], words)
    };
    let quiet: Vec<String> = [
        hide(0, "“Total in this Refugium”"),
        hide(1, "“0.85000000 sBTC”"),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(quiet.is_empty(), "{}", quiet.join("\n"));
    let tail = "round/balance.slint#BalanceHeader/1.0.2";
    let (code, said) = r.studio(&["hide", tail]);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains("does not show with the sample data"),
        "{said}"
    );
}

/// The variant screens are Studio's own, but their warnings, waits and amounts
/// stand for the wallet's: hiding or repainting one asks.
const VARIANT: &str = "yours/variants-view-wallet.slint";

#[test]
fn hiding_or_repainting_a_variant_screens_warning_wait_or_amount_asks() {
    let r = real();
    r.made(&["variant-screens"]);
    let amount = r.part(VARIANT, "“This wallet amount BTC” (text)");
    for (args, words) in [
        (vec!["hide", &amount], "“This wallet 0.30 BTC”"),
        (vec!["style", &amount, "--color", "#FFFFFF08"], "0.30 BTC"),
    ] {
        r.asks(&args, words);
        r.made(&["undo"]);
    }
}

#[test]
fn hiding_a_variant_screens_wait_or_warning_asks() {
    let r = real();
    r.made(&["variant-screens"]);
    let wait = r.part(
        VARIANT,
        "“short has no wait. Its coins are open to your …” (text)",
    );
    let warning = r.part(
        VARIANT,
        "“Coins you receive here are open to your heirs …” (text)",
    );
    for (args, words) in [
        (vec!["hide", &wait], "17,000 blocks"),
        (vec!["hide", &warning], "open to your heirs"),
    ] {
        r.asks(&args, words);
        r.made(&["undo"]);
    }
}

/// Two edits at once: one is made, or both, and what is said to be made is there.
#[test]
fn two_edits_at_once_do_not_lose_one() {
    let r = real();
    let (unit, amount) = (format!("{CARD}/3.5"), format!("{CARD}/3.4"));
    let said = std::thread::scope(|s| {
        [&unit, &amount]
            .map(|part| s.spawn(|| r.studio(&["style", part, "--size", "15"])))
            .map(|j| j.join().unwrap())
    });
    let made = said.iter().filter(|s| s.0 == 0).count();
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let there = std::fs::read_to_string(file).unwrap();
    assert_eq!(there.matches("font-size: 15px;").count(), made, "{said:?}");
}

/// Two wallets hold the same sum: a reason for one is none for the other.
#[test]
fn a_reason_for_one_wallet_is_none_for_another() {
    let r = real();
    r.copy("dashboard", "Dashboard copy");
    let row = "yours/dashboard-copy.slint#YourDashboardCopyScreen/0.2.1.0.1.2.2";
    let put = [
        "art-in",
        row,
        "plate-face-key",
        "--at",
        "0,0",
        "--width",
        "20",
    ];
    let art = at(&r.made(&put));
    r.made(&["art-set", &art, "--width", "60"]);
    r.asks(&["art-set", &art, "--by", "430,181"], "“Empty”");
    r.asks(&["art-set", &art, "--by", "2,326"], "“Empty”");
}

/// The address an outcome names.
fn at(said: &str) -> String {
    let line = said.lines().find_map(|l| l.strip_prefix("  at "));
    line.unwrap_or_else(|| panic!("no address in {said}"))
        .to_owned()
}

/// Every way in on a screen of the wallet's own.
#[test]
fn every_way_in_asks_on_an_original_screen() {
    let r = real();
    let part = |n: &str| format!("{CARD}/{n}");
    let mut quiet = vec![];
    let mut way = |name: &str, args: &[&str], words: &str| {
        quiet.extend(r.quiet(name, args, words));
    };
    let (amount, reading) = (part("3.4"), part("3.1"));
    let plate = ["plate-face-key", "--width", "100"];
    way(
        "put after",
        &[&["art-in", &amount], &plate[..]].concat(),
        "“Open to heir”",
    );
    way(
        "put before",
        &[&["art-in", &reading], &plate[..], &["--before"]].concat(),
        "“Open to heir”",
    );
    // A larger one pushes the date words out themselves.
    let larger = ["plate-face-key", "--width", "140", "--before"];
    way(
        "put before, larger",
        &[&["art-in", &reading], &larger[..]].concat(),
        "“open to your heirs now”",
    );
    way(
        "background",
        &["background", &amount, "balance-bar-ice"],
        "can then no longer",
    );
    way(
        "size",
        &["style", &amount, "--size", "40"],
        "“Open to heir”",
    );
    // Over the calendar page it hides nothing that has to stay.
    let page = part("3.0.3");
    let small = [
        "art-in",
        &page,
        "tag-funded",
        "--at",
        "16,10",
        "--width",
        "80",
    ];
    let art = at(&r.made(&small));
    way(
        "width",
        &["art-set", &art, "--width", "300"],
        "can then no longer",
    );
    way("place", &["art-set", &art, "--by", "0,140"], "“0.60000000”");
    way(
        "replace",
        &["art-replace", &art, "plate-face-key"],
        "“open to your heirs now”",
    );
    // In the well of the balance bar, over the bar alone.
    let line = part("3.3.1");
    let small = [
        "art-in",
        &line,
        "tag-funded",
        "--at",
        "0,2",
        "--width",
        "40",
    ];
    let art = at(&r.made(&small));
    way("nudge", &["art-set", &art, "--by", "0,64"], "“0.60000000”");
    assert!(quiet.is_empty(), "{}", quiet.join("\n"));
}

/// The ways in that only a screen of yours has, on a copy.
#[test]
fn every_way_in_asks_on_a_copy() {
    let r = real();
    let date = r.copied_card();
    let card = date.strip_suffix(".1").unwrap();
    let mut quiet = vec![];
    let mut way = |name: &str, args: &[&str], words: &str| {
        quiet.extend(r.quiet(name, args, words));
    };
    way("Add", &["add", &date, "body"], "“Open to heir”");
    let info = r.made(&["inspect", &date, "--json"]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let id = info["texts"][0]["id"].as_str().unwrap();
    let long = "open to your heirs now, and each of them can move every coin of it";
    way("words", &["text", id, long], "“Open to heir”");
    way(
        "size",
        &["style", &date, "--size", "30"],
        "“open to your heirs now”",
    );
    // Last in the card it is cut itself, and pushes nothing out.
    let tag = format!("{card}.5");
    let art = at(&r.made(&["art-in", &tag, "plate-face-key", "--width", "100"]));
    let art = art.strip_suffix(".0").unwrap();
    way("move", &["move", art, "up"], "“Open to heir”");
    assert!(quiet.is_empty(), "{}", quiet.join("\n"));
}

/// A copy of the Dashboard whose live balance bar is
/// taken away, with a fixed picture of a bar for it. The work order names the
/// line by what it shows, says it was live, and that the picture needs code.
#[test]
fn a_work_order_says_what_a_picture_has_to_follow() {
    let r = real();
    let date = r.copied_card();
    let card = date.strip_suffix(".1").unwrap();
    let nothing = "None: nothing added to the copy needs code.";
    let said = r.order();
    assert!(said.contains(nothing), "{said}");
    // A picture of nothing live asks for no code, where no live part was.
    let small = ["art-in", &date, "flat-shield", "--width", "8"];
    let shield = at(&r.made(&[&small[..], &["--override", "to try"]].concat()));
    let said = r.order();
    assert!(said.contains("Art put in: flat-shield.svg"), "{said}");
    assert!(said.contains(nothing), "{said}");
    r.made(&["art-out", &shield]);
    let bar = ["art-in", &date, "balance-bar-ice", "--override", "to try"];
    r.made(&bar);
    r.made(&["delete", &format!("{card}.3.1"), "--override", "to try"]);
    let said = r.order();
    assert!(
        said.contains("Deleted: the live balance bar. It was live: it followed the wallet's balance, against the largest wallet's."),
        "{said}"
    );
    assert!(!said.contains(nothing), "{said}");
    assert!(
        said.contains("### 1. Dashboard copy: Picture “balance bar ice”"),
        "{said}"
    );
    assert!(
        said.contains("- Wants: needs code: it is a fixed picture of a balance bar, and has to follow the wallet's balance, against the largest wallet's. It stands in the place of the live balance bar."),
        "{said}"
    );
}

/// A live part that is hidden, not deleted, is a place a picture stands in
/// as well.
#[test]
fn a_work_order_says_what_a_picture_over_a_hidden_part_stands_for() {
    let r = real();
    let date = r.copied_card();
    let card = date.strip_suffix(".1").unwrap();
    r.made(&["art-in", &date, "balance-bar-ice", "--override", "to try"]);
    r.made(&["hide", &format!("{card}.3.1"), "--override", "to try"]);
    let said = r.order();
    assert!(
        said.contains("It stands in the place of the live balance bar."),
        "{said}"
    );
}

/// A picture of nothing live, put in near where a live part was taken away,
/// is not said to stand for it.
#[test]
fn a_work_order_does_not_say_a_decoration_stands_for_a_live_part() {
    let r = real();
    let date = r.copied_card();
    let card = date.strip_suffix(".1").unwrap();
    let small = ["art-in", &date, "flat-shield", "--width", "8"];
    r.made(&[&small[..], &["--override", "to try"]].concat());
    r.made(&["delete", &format!("{card}.3.1"), "--override", "to try"]);
    let said = r.order();
    assert!(
        said.contains(
            "- Wants: a fixed picture, put in near where the live balance bar was taken away. If it stands for that, it needs code and has to follow the wallet's balance, against the largest wallet's; if not, it needs none."
        ),
        "{said}"
    );
    assert!(!said.contains("It stands in the place of"), "{said}");
}

/// A copy says once how many buttons and fields it has, and each flag under
/// Review names its own.
#[test]
fn a_copy_says_once_how_many_buttons_have_no_code() {
    let r = real();
    let o = r.copy("dashboard", "Dashboard copy");
    assert!(o.told().is_empty(), "{:?}", o.told());
    let p = Project::open(&r.root).unwrap();
    let flags = studio_engine::ops::flags(&p);
    assert_eq!(o.flags.len(), flags.len());
    let said = o.warning.unwrap();
    let count = format!(
        "{} buttons and fields have no code behind them",
        flags.len()
    );
    assert!(said.contains(&count), "{said}");
    let nameless: Vec<&str> = (flags.iter())
        .map(|f| f.text.as_str())
        .filter(|f| !f.starts_with("Button “") && !f.starts_with("Field “"))
        .collect();
    assert!(nameless.is_empty(), "{nameless:?}");
}

/// New art is no wider than its place, and so small that it takes no words
/// away. Where a card is full it asks, as any art there does.
#[test]
fn new_art_arrives_no_wider_than_its_place() {
    let r = real();
    let full = r.quiet(
        "a full card",
        &["art-in", &format!("{CARD}/3.4"), "plate-face-key"],
        "“Open to heir”",
    );
    assert_eq!(full, None);
    let said = r.made(&["art-in", &format!("{CARD}/3.0.3"), "plate-face-key"]);
    let info = r.made(&["inspect", &at(&said), "--json"]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let width = info["art_width"].as_str().unwrap().trim_end_matches("px");
    let width: f32 = width.parse().unwrap();
    // The card is 124 wide, with 6 at each side.
    assert!(width <= 112.0, "{width}: {said}");
}

/// Before the press Studio says where a picture will show, and the
/// balance bar of a card has a name, as its wait ring has.
#[test]
fn a_part_says_where_a_picture_will_show_and_has_a_name() {
    let r = real();
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    let all = studio_engine::screens::list(&p, &t).unwrap();
    let line = t.find(&format!("{CARD}/3.3.1")).unwrap();
    assert_eq!(studio_engine::ops::title(&t, line), "live balance bar");
    let card = t.comp_named("GridCell").unwrap();
    let ring = (0..t.elems.len()).find(|&e| {
        let el = &t.elems[e];
        let full = |c: &std::ops::Range<usize>| t.text(&el.file, c) == "root.c.arc-full";
        el.comp == card && el.cond.as_ref().is_some_and(full)
    });
    assert_eq!(
        studio_engine::ops::title(&t, ring.unwrap()),
        "live wait ring"
    );
    assert_eq!(
        studio_engine::screens::picture_shows(&t, &all, line),
        "The picture will show in 1 place on 1 screen: Dashboard. In a list it shows once for every entry."
    );
}

/// The words after `mark` in quotes, for every line of `text` with it.
fn quoted_after<'a>(text: &'a str, mark: &str) -> Vec<&'a str> {
    text.match_indices(mark)
        .filter_map(|(i, _)| text[i + mark.len()..].split('"').nth(1))
        .collect()
}

/// The lists hold every state and every unit the wallet's own source has: one
/// more there fails here until the list knows it.
#[test]
fn the_lists_hold_the_wallets_states_and_units() {
    use studio_engine::drawn::{is_amount, is_opening, is_state};
    let read = |f: &str| std::fs::read_to_string(repo().join(f)).unwrap();
    let grid = read("crates/refugium-view/src/dashboard/grid/texts.rs");
    let ids: std::collections::BTreeSet<&str> = grid
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Tag::"))
        .filter(|l| l.contains("=> \"T-GR-"))
        .filter_map(|l| l.split('"').nth(1))
        .collect();
    assert_eq!(ids.len(), 5, "the wallet's numbered tags: {ids:?}");
    let direct = "Tag::OpenNow => return refugium_words::grid::GRID_OPEN_NOW,";
    assert!(grid.lines().any(|l| l.trim() == direct));
    let grid_words = read("crates/refugium-words/src/grid.rs");
    let open = quoted_after(&grid_words, "pub const GRID_OPEN_NOW:");
    assert_eq!(open.len(), 1);
    let arms = grid
        .lines()
        .filter(|l| l.trim().starts_with("Tag::") && l.contains("=>"))
        .count();
    assert_eq!(arms, 6);
    assert_eq!(ids.len() + open.len(), arms);
    assert!(is_state(open[0]), "unwatched dashboard state: {open:?}");
    for id in ids {
        let words = quoted_after(&grid, &format!("(\"{id}\""));
        assert!(!words.is_empty(), "{id}");
        assert!(words.iter().all(|w| is_state(w)), "{id}: {words:?}");
    }
    let wallet = read("crates/refugium-words/src/wallet.rs");
    let plenty = quoted_after(&wallet, "pub const STATE_");
    assert!(!plenty.is_empty());
    assert!(plenty.iter().all(|w| is_state(w)), "{plenty:?}");
    let node = read("crates/refugium-node/src/node.rs");
    let names = &node[node.find("pub fn name(&self)").unwrap()..];
    let names = &names[..names.find("\n    }").unwrap()];
    let names: Vec<&str> = names.split('"').skip(1).step_by(2).collect();
    assert_eq!(names.len(), 9, "{names:?}");
    assert!(names.iter().all(|w| is_state(w)), "{names:?}");
    let network = read("crates/refugium-view/src/network.rs");
    let unit = &network[network.find("pub fn unit(self)").unwrap()..];
    let unit = &unit[..unit.find("\n    }").unwrap()];
    let units: Vec<&str> = unit.split('"').skip(1).step_by(2).collect();
    assert_eq!(units.len(), 4, "{units:?}");
    assert!(units.iter().all(|w| is_amount(w)), "{units:?}");
    // The Dashboard's total before a read: its head stands over the amount too.
    let sums = read("crates/refugium-words/src/balance.rs");
    let unread = quoted_after(&sums, "pub const TOTAL_NOT_READ_TEXT");
    let (head, state) = unread[0].split_once("\\n").unwrap();
    assert!(is_amount(head), "{head}");
    assert!(is_state(state), "{state}");
    for yes in [
        "0.60000000",
        "12 sats",
        "Total 0.85000000 sBTC",
        "1,000 sat",
    ] {
        assert!(is_amount(yes), "{yes}");
    }
    for no in ["1,000 blocks left", "Dec 2030", "1 of 2", "+1 yr"] {
        assert!(!is_amount(no) && !is_state(no), "{no}");
    }
    // When coins open, in every form the Dashboard's texts say it in.
    let texts = [
        "T-GR-15", "T-GR-17", "T-GR-18", "T-GR-95", "T-GR-96", "T-GR-100", "T-GR-104", "T-GR-105",
        "T-GR-113",
    ];
    for id in texts {
        let words = quoted_after(&grid, &format!("(\"{id}\""));
        // The first is the table's; a use of the id further down names no words.
        let said = words[0]
            .replace("<ABOUT WHEN>", "about Dec 2030")
            .replace("<LEFT WAIT>", "1,000 blocks (6 to 8 days)")
            .replace("<HEIGHT>", "block 1,260,000")
            .replace("<DATE>", "2030-12-15")
            .replace("<FLOOR>", "15 December 2030");
        assert!(!said.contains('<') && is_opening(&said), "{id}: {said}");
    }
    for yes in [
        "1,000 blocks left",
        "Calendar date · 2030-12-15",
        "estimated between 2026-01-20 and 2026-02-05",
        "Heir 2 alone: from block 1,260,000",
        "Heir 1 alone can spend in 23,655 blocks (147 to 181 days)",
        "Opens 52,560 blocks (328 to 402 days) after each deposit",
        "Every deposit into this wallet opens to your heirs 4,380 blocks (27 to 34 days) after it confirms.",
    ] {
        assert!(is_opening(yes), "{yes}");
    }
    for no in [
        "verified 20 Aug 2025",
        "block 912,345",
        "2 people . epoch length 52,560 blocks",
        "Fixed opening date",
        "December",
        "left",
        "0.60000000",
    ] {
        assert!(!is_opening(no), "{no}");
    }
}

/// The node's state is one part in the rail of every screen: the colour of its
/// ground, or hidden, it asks.
#[test]
fn the_nodes_state_in_the_shared_rail_asks() {
    let r = real();
    let mark = "rail.slint#RailNodeMark/1.1";
    r.asks(&["style", mark, "--color", "#0b1626"], "“Not connected”");
    r.made(&["undo"]);
}

#[test]
fn hiding_the_nodes_state_in_the_shared_rail_asks() {
    let r = real();
    let mark = "rail.slint#RailNodeMark/1.1";
    r.asks(&["hide", mark], "“Not connected”");
    r.made(&["undo"]);
}

/// The second part of the row above (together they took over 3 minutes alone):
/// a weight takes nothing out of sight.
#[test]
fn the_nodes_state_made_bolder_asks_nothing() {
    let r = real();
    r.made(&["style", "rail.slint#RailNodeMark/1.1", "--weight", "700"]);
}

/// Looks at a few screens leave drawings of those few behind. An edit that
/// reaches every screen, and its undo, must not be held against them: the undo
/// takes nothing away, and the edit that does is still asked about.
#[test]
fn an_undo_is_not_refused_after_looks_at_other_screens() {
    let r = real();
    forget_drawings(&r);
    for part in [
        "dashboard/epoch-register.slint#EpochRegister/1.8.0",
        "round/kit_readback.slint#PublicKitReadback/1.7",
        "round/create.slint#MenuPersonCard/0.0.1",
    ] {
        r.made(&["hide", part, "--override", "x"]);
        r.made(&["show", part]);
    }
    let mark = "rail.slint#RailNodeMark/1.1";
    r.made(&["style", mark, "--color", "#0b1626", "--override", "why"]);
    r.made(&["undo"]);
    r.asks(&["hide", mark], "“Not connected”");
}

/// The screen an edit takes away is not there to be drawn after it: it is left
/// out before it too, so that both drawings are of the same screens.
#[test]
fn deleting_a_screen_of_yours_compares_drawings_made_alike() {
    let r = real();
    r.copy("dashboard", "Dashboard copy");
    forget_drawings(&r);
    r.made(&["delete-screen", "your-dashboard-copy"]);
    let kept = r.root.with_file_name(".run-studio-drawn").join("drawn");
    // A file is named by the source and then by the screens drawn together.
    let names: Vec<String> = (std::fs::read_dir(kept).unwrap())
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let screens: std::collections::BTreeSet<&str> = (names.iter())
        .map(|n| n.split_once('-').unwrap().1)
        .collect();
    assert_eq!((names.len(), screens.len()), (2, 1), "{names:?}");
}

/// Drawing each design's screens in parts, by 20 processes, says to the letter
/// what 5 processes say, one for each design.
#[test]
fn the_same_drawings_come_from_5_and_20_processes() {
    let r = real();
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    let list = studio_engine::screens::list(&p, &t).unwrap();
    let all: Vec<_> = (list.iter())
        .filter(|s| !s.empty && !s.address.is_empty())
        .collect();
    let run = r.root.with_file_name(".run-studio-drawn");
    let logs = || -> Vec<PathBuf> {
        (std::fs::read_dir(&run).into_iter().flatten().flatten())
            .map(|f| f.path())
            .filter(|f| {
                let name = f.file_name().unwrap().to_string_lossy();
                name.starts_with("drawn-") && name.ends_with(".log")
            })
            .collect()
    };
    let drawn = |processes: usize| {
        for f in logs() {
            std::fs::remove_file(f).unwrap();
        }
        let pages = studio_engine::drawn::draw_with(&p, &all, processes).unwrap();
        // Each process writes a log of its own.
        assert_eq!(logs().len(), processes, "processes that drew");
        pages
    };
    let (five, twenty) = (drawn(5), drawn(20));
    assert!(five.len() >= all.len() * 5, "{}", five.len());
    assert_eq!(five.len(), twenty.len());
    for (a, b) in five.iter().zip(&twenty) {
        let text = |x| serde_json::to_string(x).unwrap();
        assert_eq!(text(a), text(b), "{} {}", a.id, a.look);
    }
}

/// The texts each screen shows in each design, and how often, as one app says
/// them to one question. A text shows when most of it can be read.
type ShownTexts = BTreeMap<(String, String), BTreeMap<String, usize>>;

fn shown_texts(r: &Real, looks: &[Value], screens: &[Value]) -> ShownTexts {
    let app = r.root.with_file_name(".run-studio-drawn/mr-studio-app");
    let mut child = Command::new(app)
        .arg("--drawn")
        .current_dir(&r.root)
        .env("SLINT_LIVE_PREVIEW", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let ask = json!({"looks": looks, "screens": screens});
    writeln!(child.stdin.take().unwrap(), "{ask}").unwrap();
    let said = child.wait_with_output().unwrap();
    assert!(said.status.success());
    let mut out = ShownTexts::new();
    for l in String::from_utf8(said.stdout).unwrap().lines() {
        let v: Value = serde_json::from_str(l).unwrap_or_default();
        assert!(v["ev"] != "problem" && v["problem"].is_null(), "{l}");
        if v["ev"] != "drawn" {
            continue;
        }
        let key = (
            v["id"].as_str().unwrap().to_owned(),
            v["look"].as_str().unwrap().to_owned(),
        );
        let texts = out.entry(key).or_default();
        for x in v["texts"].as_array().unwrap() {
            let words = x["text"].as_str().unwrap();
            let read = |share: &str| x[share].as_f64().unwrap() > 0.5;
            if !words.trim().is_empty() && read("whole") && read("boxed") {
                *texts.entry(words.to_owned()).or_default() += 1;
            }
        }
    }
    assert_eq!(out.len(), looks.len() * screens.len());
    out
}

/// The designs a holder can choose, as a question to the app names them.
fn designs() -> Vec<Value> {
    [
        ("Map", "Map", "Midnight"),
        ("Map on paper", "Map", "Paper"),
        ("Cards", "Cards", "Midnight"),
        ("Register", "Register", "Midnight"),
        ("Guided", "Guided", "Midnight"),
    ]
    .iter()
    .map(|(name, design, palette)| json!({"name": name, "design": design, "palette": palette}))
    .collect()
}

/// Every screen as a question to the app names it, in the list's order.
fn every_screen(r: &Real) -> Vec<Value> {
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    studio_engine::screens::list(&p, &t)
        .unwrap()
        .iter()
        .filter(|s| !s.empty && !s.address.is_empty())
        .map(|s| json!({"id": s.id, "route": s.route, "needs": s.needs}))
        .collect()
}

/// Each screen in each design shows the same asked about alone, with all the
/// others in the list's order, and with all of them the other way round.
#[test]
fn a_screen_shows_the_same_whatever_was_drawn_before_it() {
    every_other_design_shows_the_same(0);
}

#[test]
fn a_screen_shows_the_same_in_the_other_designs_too() {
    every_other_design_shows_the_same(1);
}

fn every_other_design_shows_the_same(from: usize) {
    let r = real();
    // Builds the app, or finds it built from this source.
    studio_engine::shots::build(&Project::open(&r.root).unwrap()).unwrap();
    let forth = every_screen(&r);
    assert!(forth.len() > 50, "{}", forth.len());
    let back: Vec<Value> = forth.iter().rev().cloned().collect();
    let designs: Vec<Value> = designs().into_iter().skip(from).step_by(2).collect();
    // One question for each screen in each design, and two for each design.
    let mut asked: Vec<(&str, &Value, &[Value])> = vec![];
    for look in &designs {
        asked.push(("in the list's order", look, &forth));
        asked.push(("in the reversed order", look, &back));
        asked.extend(forth.chunks(1).map(|s| ("alone", look, s)));
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let answers = std::sync::Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some((how, look, screens)) =
                    asked.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let said = shown_texts(&r, std::slice::from_ref(*look), screens);
                    answers.lock().unwrap().push((*how, said));
                }
            });
        }
    });
    let (alone, ordered): (Vec<_>, Vec<_>) =
        (answers.into_inner().unwrap().into_iter()).partition(|a| a.0 == "alone");
    let alone: ShownTexts = alone.into_iter().flat_map(|a| a.1).collect();
    assert_eq!(alone.len(), designs.len() * forth.len());
    let mut other = BTreeSet::new();
    for (how, said) in ordered {
        for (key, texts) in said {
            if texts != alone[&key] {
                other.insert(format!("{} in {}, {how}", key.0, key.1));
            }
        }
    }
    assert!(
        other.is_empty(),
        "{} drawings show other texts than alone:\n{}",
        other.len(),
        other.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// A screen is drawn in an app of its own. What it showed only after other
/// screens is drawn too, so it stays looked at.
#[test]
fn words_that_show_only_after_other_screens_are_still_looked_at() {
    let r = real();
    studio_engine::shots::build(&Project::open(&r.root).unwrap()).unwrap();
    let said = shown_texts(&r, &designs()[..1], &every_screen(&r));
    let missing: Vec<String> = [
        // Alone, the known case: the order of the list used to leave it out.
        ("create-setup/step-3", "Owner's seed"),
        // Each of these only after other screens.
        ("create-setup/own-step-2", "Sealed"),
        (
            "create-setup/step-3",
            "Refuge 2 has no spending path: add one, or remove the refuge.",
        ),
        ("create-setup/own-step-3", "Add: Owner alone, any time"),
        ("create-setup/step-4", "Refuge 3"),
        ("create-setup/own-step-4", "Owner's seed"),
        ("create-setup/own-step-5", "Refuge 5"),
        (
            "create-setup/overview-page",
            "Your work in Create is not saved.",
        ),
        ("rail-settings", "Back to dashboard"),
        ("finding-your-way", "Not connected"),
        ("round-move-forward", "Family reserve · Wallet timeline"),
    ]
    .iter()
    .filter(|(screen, words)| !said[&((*screen).to_owned(), "Map".to_owned())].contains_key(*words))
    .map(|(screen, words)| format!("{screen}: “{words}”"))
    .collect();
    assert!(missing.is_empty(), "not shown:\n{}", missing.join("\n"));
}

/// A warning that only the preset's Seeds step stops showing is asked about:
/// drawn after the screens before it in the list, that step did not show it, and
/// the edit was made without a question.
#[test]
fn a_warning_hidden_only_by_the_order_of_the_screens_is_asked_about() {
    let r = real();
    let file = r.root.join("crates/mr-gui-ui/ui/round/create.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let notice = "SelectableNotice { text: CreateBridge.sitting-warning; ";
    assert_eq!(was.matches(notice).count(), 1);
    let faded = format!("{notice}opacity: CreateBridge.bmo ? 1 : 0; ");
    let mut text = was.replace(notice, &faded);
    // And a hair of room in the two pages of step 2, which stand before step 3
    // in the list: they are then asked about together with it.
    for part in [
        "component MenuPeople inherits VerticalLayout {\n",
        "component Step2 inherits VerticalLayout {\n",
    ] {
        assert_eq!(text.matches(part).count(), 1);
        text = text.replace(part, &format!("{part}    padding-bottom: 1px;\n"));
    }
    std::fs::write(&file, text).unwrap();
    r.made(&["save", "faded"]);
    std::fs::write(&file, &was).unwrap();
    r.made(&["save", "plain"]);
    forget_drawings(&r);
    let (code, said) = r.studio(&["load", "faded"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("“A synced Bitcoin node"), "{said}");
    assert!(said.contains("step 3, "), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), was);
}

/// What the source calls a sum of coins or a state.
const CALLED: [&str; 8] = [
    "amount", "balance", "total", "fee", "sats", "unit", "tag", "state",
];

/// Words the source calls so that are neither: a new one is a question, whether
/// it has to stay readable or belongs here.
const NEITHER: [&str; 6] = [
    // A wait with neither a date nor a count of blocks.
    "On deposit",
    // The place of an amount with none, and the head over amounts.
    "—",
    "AMOUNT",
    // The wallet's name, the plates to make, and a setting.
    "Family Refugium",
    "6 plates across 2 kits",
    "On",
];

/// No screen shows an amount or a state the lists do not know: every text whose
/// source calls it one is one, or says when coins open, in every design.
#[test]
fn every_amount_and_state_on_the_screens_is_known() {
    every_amount_and_state_is_known(&["Map", "Cards"]);
}

#[test]
fn every_amount_and_state_is_known_in_the_other_designs_too() {
    every_amount_and_state_is_known(&["Register", "Guided"]);
}

fn every_amount_and_state_is_known(designs: &[&str]) {
    use studio_engine::drawn::{is_amount, is_opening, is_state};
    let r = real();
    // Any drawn edit builds the app.
    let line = format!("{CARD}/3.3.0");
    r.asks(&bar(&line), "“0.60000000”");
    r.made(&["undo"]);
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    let screens: Vec<serde_json::Value> = studio_engine::screens::list(&p, &t)
        .unwrap()
        .iter()
        .filter(|s| !s.empty && !s.address.is_empty())
        .map(|s| serde_json::json!({"id": s.id, "route": s.route, "needs": s.needs}))
        .collect();
    let looks: Vec<serde_json::Value> = designs
        .iter()
        .map(|d| serde_json::json!({"name": d, "design": d, "palette": "Midnight"}))
        .collect();
    let said = r.app(&serde_json::json!({"looks": looks, "screens": screens}));
    let mut unknown = std::collections::BTreeSet::new();
    let mut known = 0;
    for l in said.lines() {
        let v: serde_json::Value = serde_json::from_str(l).unwrap_or_default();
        for x in v["texts"].as_array().into_iter().flatten() {
            let words = x["text"].as_str().unwrap().trim();
            let called = (x["at"].as_array().unwrap().iter())
                .filter_map(|a| t.find(a.as_str().unwrap()).ok())
                .filter_map(|e| {
                    let b = t.elems[e].binds.iter().find(|b| b.name == "text")?;
                    Some(t.text(&t.elems[e].file, &b.value).to_lowercase())
                })
                .find(|s| {
                    s.split(|c: char| !c.is_alphanumeric())
                        .any(|w| CALLED.contains(&w))
                });
            let Some(called) = called.filter(|_| !words.is_empty()) else {
                continue;
            };
            if is_amount(words) || is_state(words) || is_opening(words) {
                known += 1;
            } else if !NEITHER.contains(&words) {
                unknown.insert(format!("{}: “{words}” is {}", v["id"], called.trim()));
            }
        }
    }
    let unknown: Vec<String> = unknown.into_iter().collect();
    assert!(known > 20, "{known}");
    assert!(unknown.is_empty(), "{}", unknown.join("\n"));
}

/// A picture of one colour, and one of nothing.
const SOLID: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 40\" width=\"40\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"#e8eef5\"/></svg>\n";
const CLEAR: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 40\" width=\"40\" height=\"40\"><rect width=\"1\" height=\"1\" fill=\"#e8eef5\" fill-opacity=\"0.01\"/></svg>\n";

/// A version that differs in nothing but a picture of the same name: there is no
/// source file to name in the finding, and it is asked about all the same.
#[test]
fn a_version_with_another_picture_of_the_same_name_asks() {
    let r = real();
    let lib = "studio/library/art/progress/balance-bar-ice.svg";
    std::fs::write(r.root.join(lib), CLEAR).unwrap();
    r.made(&["background", &format!("{CARD}/3.4"), "balance-bar-ice"]);
    let dir = r.root.join("crates/mr-gui-ui/ui/studio-art");
    let art = std::fs::read_dir(dir).unwrap().next().unwrap().unwrap();
    r.made(&["save", "clear"]);
    std::fs::write(art.path(), SOLID).unwrap();
    r.made(&["save", "solid"]);
    r.made(&["load", "clear"]);
    let (code, said) = r.studio(&["load", "solid"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("can then no longer be read on "), "{said}");
    assert_eq!(
        std::fs::read_to_string(art.path()).unwrap(),
        CLEAR,
        "the refused load left the picture"
    );
}

/// A reason given for one change does not stand for another that loses the same
/// words.
#[test]
fn an_older_reason_does_not_cover_another_change() {
    let r = real();
    let line = format!("{CARD}/3.3.0");
    let why = ["--override", "only to try the bar"];
    r.made(&[&bar(&line)[..], &why[..]].concat());
    // By hand: the bar goes, and a version has it a point further on, where it
    // takes the same words.
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let with = std::fs::read_to_string(&file).unwrap();
    let place = " x: 16px; y: 16px;";
    assert_eq!(with.matches(place).count(), 1);
    std::fs::write(&file, with.replace(place, " x: 17px; y: 16px;")).unwrap();
    r.made(&["save", "other"]);
    let none = format!("{place} visible: false;");
    std::fs::write(&file, with.replace(place, &none)).unwrap();
    let was = std::fs::read_to_string(&file).unwrap();
    assert!(r.made(&["overrides"]).contains("only to try the bar"));
    let (code, said) = r.studio(&["load", "other"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("“0.60000000”"), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), was);
}

/// A version is held against the reasons of the project as it stands, not those
/// it brings along itself.
#[test]
fn a_version_does_not_bring_its_own_reason() {
    let r = real();
    r.made(&["save", "without"]);
    let line = format!("{CARD}/3.3.0");
    r.made(&[&bar(&line)[..], &["--override", "in the version"]].concat());
    r.made(&["save", "with"]);
    r.made(&["load", "without"]);
    assert_eq!(r.made(&["overrides"]).trim(), "None.");
    let (code, said) = r.studio(&["load", "with"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("“0.60000000”"), "{said}");
    r.made(&["load", "with", "--override", "seen, and fine"]);
    let all = r.made(&["overrides"]);
    assert!(all.contains("in the version") && all.contains("seen, and fine"));
}

/// A warning in the same box that the sample data does not show: no drawing says
/// whether it can still be read, so Studio asks.
#[test]
fn a_warning_that_does_not_show_now_is_asked_about() {
    let r = real();
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let mark = "        // The amount: the value never breaks";
    assert_eq!(was.matches(mark).count(), 1);
    let warning = "        if root.c.amount == \"none\": Text { text: \"Do not send here.\"; }\n";
    std::fs::write(&file, was.replace(mark, &format!("{warning}{mark}"))).unwrap();
    git(&r.root, &["commit", "-qam", "a warning at times"]);
    git(
        &r.root,
        &["update-ref", "refs/studio-base/studio-drawn", "HEAD"],
    );
    // It hides nothing that shows now.
    let page = format!("{CARD}/3.0.3");
    let small = [
        "art-in",
        &page,
        "tag-funded",
        "--at",
        "16,10",
        "--width",
        "80",
    ];
    let (code, said) = r.studio(&small);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains(
            "“Do not send here.” stands there too, and does not show with the sample data"
        ),
        "{said}"
    );
}

/// What Studio cannot see it asks about each time: a reason for a change nobody
/// could look at says nothing of the next one.
#[test]
fn what_could_not_be_seen_is_asked_about_every_time() {
    let r = real();
    let app = r.root.with_file_name(".run-studio-drawn/mr-studio-app");
    let _ = std::fs::remove_file(app);
    std::fs::remove_file(r.root.join("studio/Cargo.toml")).unwrap();
    let line = format!("{CARD}/3.3.0");
    let put = bar(&line);
    let (code, said) = r.studio(&put);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("Studio could not see whether "), "{said}");
    let said = r.made(&[&put[..], &["--override", "looked at by hand"]].concat());
    let at = said.lines().find_map(|l| l.strip_prefix("  at ")).unwrap();
    for set in [["--width", "90"], ["--color", "Amber"]] {
        let (code, said) = r.studio(&[&["art-set", at], &set[..]].concat());
        assert_eq!(code, 3, "{set:?}: {said}");
    }
}

/// Undo and redo ask as an edit does. A step that brings exactly what a reason
/// was given for has it already.
#[test]
fn undo_and_redo_ask_for_what_has_no_reason() {
    let r = real();
    let line = format!("{CARD}/3.3.0");
    let bar = bar(&line);
    // Made by a Studio that did not look.
    let put = |r: &Real| {
        let o = common::studio()
            .arg("--project")
            .arg(&r.root)
            .args(&bar)
            .env("STUDIO_NOT_DRAWN", "1")
            .output()
            .unwrap();
        assert!(o.status.success());
        String::from_utf8(o.stdout).unwrap()
    };
    let said = put(&r);
    let at = said.lines().find_map(|l| l.strip_prefix("  at ")).unwrap();
    r.made(&["art-out", at]);
    // Back to the bar over the cards.
    r.asks(&["undo"], "“0.60000000”");
    // The reason stands on both sides of the step.
    r.made(&["redo"]);
    r.made(&["undo"]);
    assert!(r.made(&["overrides"]).contains("because of undo"));
    // To before the bar, and to the bar again.
    r.made(&["undo"]);
    r.asks(&["redo"], "“0.60000000”");
}

/// Another program edits while an Undo that needs a reason is looked at: the Undo
/// is not made, and both edits stay.
#[test]
fn an_undo_that_asks_is_taken_back_beside_another_edit() {
    let r = real();
    let p = Project::open(&r.root).unwrap();
    let start = |args: &[&str], drawn: bool| {
        let mut c = common::studio();
        c.arg("--project").arg(&r.root).args(args);
        c.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        c.env("STUDIO_NO_RUST_CHECK", "1");
        if drawn {
            c.env_remove("STUDIO_NOT_DRAWN");
        } else {
            c.env("STUDIO_NOT_DRAWN", "1");
        }
        c.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let line = format!("{CARD}/3.3.0");
    let o = start(&bar(&line), false).wait_with_output().unwrap();
    let said = String::from_utf8(o.stdout).unwrap();
    let at = said.lines().find_map(|l| l.strip_prefix("  at ")).unwrap();
    r.made(&["art-out", at]);
    let out = r.source(&r.state());
    let steps = studio_engine::journal::at(&p);
    let undo = start(&["undo"], true);
    // The Undo is in the files and its question is being looked at.
    for _ in 0..6000 {
        if studio_engine::journal::at(&p) < steps {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let note = start(
        &["note", "rail.slint#RailNodeMark/1.1", "by another"],
        false,
    );
    let undo = undo.wait_with_output().unwrap();
    let note = note.wait_with_output().unwrap();
    let words = String::from_utf8_lossy(&undo.stderr).into_owned();
    assert!(
        note.status.success(),
        "{}",
        String::from_utf8_lossy(&note.stderr)
    );
    assert_eq!(undo.status.code(), Some(3), "{words}");
    assert_eq!(out, r.source(&r.state()), "undone with no reason: {words}");
    assert_eq!(studio_engine::journal::at(&p), steps + 1);
}

/// A reason that cannot be written leaves the Undo it is for not made.
#[cfg(unix)]
#[test]
fn an_undo_whose_reason_cannot_be_written_is_not_made() {
    use std::os::unix::fs::PermissionsExt as _;
    let r = real();
    let line = format!("{CARD}/3.3.0");
    let o = common::studio()
        .arg("--project")
        .arg(&r.root)
        .args(bar(&line))
        .env("STUDIO_NOT_DRAWN", "1")
        .output()
        .unwrap();
    let said = String::from_utf8(o.stdout).unwrap();
    let at = said.lines().find_map(|l| l.strip_prefix("  at ")).unwrap();
    r.made(&["art-out", at]);
    let list = r.root.join(".studio/overrides.json");
    std::fs::write(&list, "[]").unwrap();
    std::fs::set_permissions(&list, std::fs::Permissions::from_mode(0o444)).unwrap();
    let before = r.source(&r.state());
    let (code, said) = r.studio(&["undo", "--override", "why"]);
    assert_eq!(code, 1, "{said}");
    assert_eq!(
        before,
        r.source(&r.state()),
        "undone, its reason lost: {said}"
    );
}

#[test]
fn a_redo_of_an_edit_with_a_reason_asks_nothing() {
    let r = real();
    let line = format!("{CARD}/3.3.0");
    r.asks(&bar(&line), "“0.60000000”");
    r.made(&["undo"]);
    assert_eq!(r.made(&["overrides"]).trim(), "None.");
    r.made(&["redo"]);
    assert!(r.made(&["overrides"]).contains("because of art-in"));
}

/// When coins open is watched as a state is: an opening date on an original
/// screen is not made unreadable or hidden without a reason.
#[test]
fn an_opening_date_made_unreadable_or_hidden_asks() {
    let r = real();
    // The second line of a card of the Dashboard: "opens about … at the latest".
    let second = format!("{CARD}/3.2");
    let clear = ["style", &second, "--color", "#FFFFFF08"];
    let quiet = r.quiet("clear date", &clear, "“opens about ");
    assert_eq!(quiet, None);
    for (part, words) in [
        (second.as_str(), "“opens about "),
        ("wallet.slint#RingCard/3", "“15 December 2030”"),
        (
            "wallet.slint#ActivityCard/3.0.2",
            "“Opens 15 December 2030”",
        ),
    ] {
        r.asks(&["hide", part], words);
        r.made(&["undo"]);
    }
}

/// The Wallet screen's texts that the sample data does not show (the blocks
/// left, who can spend from when) are not hidden or repainted without a reason.
#[test]
fn a_wallet_text_the_sample_data_does_not_show_asks() {
    let r = real();
    let quiet: Vec<String> = [
        ("blocks left", "wallet.slint#RingCard/5"),
        ("tile state", "wallet.slint#RingCard/4"),
        ("card lines", "wallet.slint#RingCard/7"),
        ("deposits", "wallet.slint#LanesCard/4"),
        ("lane amount", "wallet.slint#LanesCard/6.3.0"),
        ("ring number", "wallet.slint#WaitRing/6.0"),
        ("who can spend", "wallet.slint#LanesCard/1"),
        ("lanes' own waits", "wallet.slint#LanesCard/6.5"),
    ]
    .iter()
    .flat_map(|(n, a)| {
        [vec!["hide", a], vec!["style", a, "--color", "#0b1626"]].map(|args| (*n, args))
    })
    .filter_map(|(n, args)| {
        let (code, said) = r.studio(&args);
        if code == 0 {
            r.studio(&["undo"]);
        }
        let asked = code == 3 && said.contains("does not show with the sample data");
        (!asked).then(|| format!("{n} {args:?} ({code}): {said}"))
    })
    .collect();
    assert!(quiet.is_empty(), "{quiet:#?}");
    // The Dashboard's key line with the rule of a wait, which is drawn.
    r.asks(
        &["hide", "dashboard/grid.slint#GridKey/8"],
        "after each deposit",
    );
    r.made(&["undo"]);
    // With a reason it is made.
    r.made(&["hide", "wallet.slint#RingCard/5", "--override", "probe"]);
    r.made(&["undo"]);
    // A heading with fixed words that say none of it is not asked about.
    r.made(&["style", "wallet.slint#LanesCard/3", "--color", "#8FD0FF"]);
}

/// The blocks left until coins open are watched too, and so is taking them away
/// altogether: here a version that lacks them on the cards that wait.
#[test]
fn a_version_without_the_blocks_left_asks() {
    let r = real();
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let reading = "            text: root.c.reading;\n";
    assert_eq!(was.matches(reading).count(), 1);
    let without = format!("{reading}            visible: !root.c.wait;\n");
    std::fs::write(&file, was.replace(reading, &without)).unwrap();
    r.made(&["save", "without"]);
    std::fs::write(&file, &was).unwrap();
    r.made(&["save", "with"]);
    let (code, said) = r.studio(&["load", "without"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("“1,000 blocks "), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), was);
}

/// Plant a line in a cell of the Dashboard and make it the wallet's own source.
fn plant(r: &Real, line: &str) {
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let mark = "        // The amount: the value never breaks";
    assert_eq!(was.matches(mark).count(), 1);
    std::fs::write(&file, was.replace(mark, &format!("{line}\n{mark}"))).unwrap();
    git(&r.root, &["commit", "-qam", "planted"]);
    git(
        &r.root,
        &["update-ref", "refs/studio-base/studio-drawn", "HEAD"],
    );
}

/// Not asked: "NAME (code): what was said" for each edit that was made.
fn unasked(r: &Real, edits: &[&[&str]]) -> Vec<String> {
    let mut quiet = vec![];
    for args in edits {
        let (code, said) = r.studio(args);
        if code == 0 {
            r.studio(&["undo"]);
        }
        if code != 3 {
            quiet.push(format!("{args:?} ({code}): {said}"));
        }
    }
    quiet
}

/// A warning in a piece many screens share (selectable text) counts as drawn only
/// where this use of the piece is drawn, not where any use of it is.
#[test]
fn a_warning_in_a_shared_piece_that_does_not_show_is_asked_about() {
    let r = real();
    // The plates' warnings stand in such pieces; others of them are drawn there.
    let behind = [
        "background",
        "pages.slint#PlatesOverview/0.0",
        "plate-face-key",
    ];
    let quiet = unasked(&r, &[&behind]);
    assert!(quiet.is_empty(), "{quiet:#?}");
}

/// The same piece twice in one card: the text that shows does not speak for the one
/// that does not.
#[test]
fn a_shared_piece_twice_with_different_warnings_asks_for_the_one_not_shown() {
    let r = real();
    let texts = [
        "        SelectableText { text: \"Do not lose this.\"; }",
        "        if root.c.amount == \"none\": SelectableText { text: \"Do not send here.\"; }",
    ];
    plant(&r, &texts.join("\n"));
    let page = format!("{CARD}/3.0.3");
    let small = [
        "art-in",
        &page,
        "tag-funded",
        "--at",
        "16,10",
        "--width",
        "80",
    ];
    let (code, said) = r.studio(&small);
    assert_eq!(code, 3, "{said}");
    assert!(
        said.contains("“Do not send here.” stands there too"),
        "{said}"
    );
}

/// An edit inside a shared piece is asked about for each text its uses give it: one
/// use that is drawn says nothing of the other.
#[test]
fn an_edit_inside_a_shared_piece_asks_for_a_use_that_does_not_show() {
    let r = real();
    // The Dashboard's lines in place of its amounts are not drawn, the Wallet's are.
    let quiet = unasked(&r, &[&["hide", "round/balance.slint#TextLines/1"]]);
    assert!(quiet.is_empty(), "{quiet:#?}");
    // What the buttons are called is a part of the warnings they stand in.
    r.made(&[
        "style",
        "widgets.slint#IceButton/2.1",
        "--color",
        "#8FD0FF",
        "--override",
        "the buttons read better",
    ]);
}

/// Amounts, the address, the notice of when coins open to the heirs, the review of a
/// send and the question before a file is written over are asked about.
#[test]
fn funds_texts_the_sample_data_does_not_show_ask() {
    let r = real();
    let quiet = unasked(
        &r,
        &[
            &["hide", "round/balance.slint#BalanceScreen/0.11.0.0.1"],
            &["hide", "round/balance.slint#BalanceScreen/0.11.0.1.1"],
            &["hide", "wallet.slint#VariantNotice/0.0"],
            &[
                "style",
                "wallet.slint#VariantNotice/0.0",
                "--color",
                "#0b1626",
            ],
            &["hide", "wallet.slint#VariantNotice/0.1"],
            &["hide", "wallet.slint#VariantNotice/0.2"],
            &["hide", "wallet.slint#ReceiveCard/0.7.2.0.0"],
            &["hide", "wallet.slint#ReceiveCard/0.7.8"],
            &["hide", "round/send.slint#SendPsbtCard/0.3"],
            &["hide", "round/kits.slint#KitsSaveDialog/0.2"],
            &[
                "style",
                "round/kits.slint#KitsSaveDialog/0.2",
                "--color",
                "#0b1626",
            ],
            &["hide", "round/action.slint#ActionScreen/1.3"],
        ],
    );
    assert!(quiet.is_empty(), "{quiet:#?}");
}

/// Why something is refused, or what it needs, is asked about too, and the
/// question says so where the source's name does.
#[test]
fn reasons_the_sample_data_does_not_show_ask() {
    let r = real();
    let quiet = unasked(
        &r,
        &[
            &["hide", "round/balance.slint#BalanceScreen/0.1"],
            &["hide", "round/balance.slint#BalanceHeader/1.3"],
            &["hide", "round/action.slint#ActionScreen/0.0.2.11"],
            &["hide", "wallet.slint#ActionsCard/1.1.1"],
            &["hide", "wallet.slint#ActivityCard/3.1.1.1.1"],
        ],
    );
    assert!(quiet.is_empty(), "{quiet:#?}");
    let (_, said) = r.studio(&["hide", "round/action.slint#ActionScreen/0.0.2.11"]);
    assert!(
        said.contains("a reason there does not show with the sample data"),
        "{said}"
    );
}

/// A text the program fills under a name nobody has listed is asked about.
#[test]
fn a_new_name_on_a_funds_screen_asks() {
    let r = real();
    let file = r.root.join("crates/mr-gui-ui/ui/dashboard/grid.slint");
    let was = std::fs::read_to_string(&file).unwrap();
    let head = "    in property <GridCellItem> c;\n";
    assert_eq!(was.matches(head).count(), 1);
    let was = was.replace(
        head,
        &format!("{head}    in property <string> payout-hint;\n"),
    );
    std::fs::write(&file, was).unwrap();
    plant(
        &r,
        "        if root.c.amount == \"none\": Text { text: root.payout-hint; }",
    );
    let t = Tree::load(&Project::open(&r.root).unwrap()).unwrap();
    let planted = (0..t.elems.len())
        .find(|&e| {
            (t.elems[e].binds.iter())
                .any(|b| t.text(&t.elems[e].file, &b.value).trim() == "root.payout-hint")
        })
        .unwrap();
    let quiet = unasked(&r, &[&["hide", &t.address(planted)]]);
    assert!(quiet.is_empty(), "{quiet:#?}");
}

/// A name that is let through without a question is one a screen still has.
#[test]
fn every_plain_name_is_on_a_screen() {
    let r = real();
    let t = Tree::load(&Project::open(&r.root).unwrap()).unwrap();
    let have: std::collections::BTreeSet<String> = (studio_engine::drawn::filled(&t).into_iter())
        .map(|f| f.src)
        .collect();
    let gone: Vec<&str> = (studio_engine::drawn::PLAIN.iter().map(|p| p.0))
        .filter(|p| !have.contains(*p))
        .collect();
    assert!(gone.is_empty(), "no screen has: {gone:#?}");
}

/// A copy made when the app cannot be asked says why, one with nothing in it
/// that differs too.
#[test]
fn a_copy_made_without_the_app_says_why() {
    let r = real();
    let said = r.made(&["copy-screen", "rail-kits", "Kits two"]);
    assert!(
        said.contains("Studio could not ask the app what this screen shows ("),
        "{said}"
    );
}

/// The words of a button that many screens share go on all of them: it is asked
/// about, once. One button hidden on its own screen is not.
#[test]
fn hiding_the_words_inside_a_shared_button_asks_once() {
    let r = real();
    let label = ["hide", "widgets.slint#IceButton/2.1"];
    let (code, said) = r.studio(&label);
    assert_eq!(code, 3, "{said}");
    assert_eq!(said.matches("this blanks the words").count(), 1, "{said}");
    assert!(
        said.contains("this blanks the words of this button wherever it is used, on "),
        "{said}"
    );
    r.made(&[&label[..], &["--override", "icons say it"]].concat());
    r.made(&["undo"]);
    // One button hidden on its own screen is asked about only as a wallet button.
    r.made(&[
        "hide",
        "round/kits.slint#KitsSaveDialog/0.3.0",
        "--override",
        "to try",
    ]);
}

/// The records of the project.
fn records(r: &Real) -> Vec<serde_json::Value> {
    std::fs::read_to_string(r.root.join(".studio/overrides.json"))
        .ok()
        .map(|s| serde_json::from_str(&s).unwrap())
        .unwrap_or_default()
}

fn kinds_of(records: &[serde_json::Value]) -> Vec<String> {
    let mut v: Vec<String> = records
        .iter()
        .map(|x| x["kind"].as_str().unwrap().to_owned())
        .collect();
    v.sort();
    v
}

/// Drop the kept drawings, which all rows share: what a row looks at is then
/// drawn anew.
fn forget_drawings(r: &Real) {
    let kept = r.root.with_file_name(".run-studio-drawn").join("drawn");
    let _ = std::fs::remove_dir_all(kept);
}

/// the spec 7.4: a part that holds a button which gives work to the wallet's
/// program is hidden only with a reason, on an original screen.
#[test]
fn hiding_a_wallet_button_asks() {
    let r = real();
    let phrase = "what the screens and the wallet program pass to each other";
    for part in [
        "dashboard/epoch-register.slint#EpochRegister/1.8.0",
        "round/kit_readback.slint#PublicKitReadback/1.7",
        "round/create.slint#MenuPersonCard/0.0.1",
    ] {
        let before = r.state();
        let (code, said) = r.studio(&["may", "hide", part]);
        assert_eq!(code, 3, "{part}: {said}");
        assert!(said.contains(phrase), "{part}: {said}");
        let (code, said) = r.studio(&["hide", part]);
        assert_eq!(code, 3, "{part}: {said}");
        assert!(said.contains(phrase), "{part}: {said}");
        assert_eq!(r.state(), before, "{part}: something was written");
        r.made(&["hide", part, "--override", "not wanted"]);
        let kinds = kinds_of(&records(&r));
        assert_eq!(
            kinds.iter().filter(|k| *k == "bridge").count(),
            1,
            "{part}: {kinds:?}"
        );
        r.made(&["show", part]);
        assert!(
            !kinds_of(&records(&r)).contains(&"bridge".to_owned()),
            "{part}: {:?}",
            records(&r)
        );
    }
    forget_drawings(&r);
}

/// The second half of the row above (it took over 3 minutes alone): a button
/// that only opens a screen asks nothing, a record of a rewiring stays, and a
/// copy asks nothing.
#[test]
fn a_rewiring_record_stays_when_the_button_is_shown_again_and_a_copy_asks_nothing() {
    let r = real();
    // A button that only opens a screen is hidden with no question.
    r.made(&["hide", "pages.slint#PlateKitEntry/0.1.0.2.0"]);
    r.made(&["undo"]);
    // A record of a rewiring stays when the button is shown again.
    let part = "round/create.slint#MenuPersonCard/0.0.1";
    // Two buttons were hidden and shown before, as in the row above: the reason
    // for a look in a warning's box is there.
    for before in ["round/kit_readback.slint#PublicKitReadback/1.7", part] {
        r.made(&["hide", before, "--override", "not wanted"]);
        r.made(&["show", before]);
    }
    r.made(&["wire", part, "start", "--override", "go back"]);
    r.made(&["hide", part, "--override", "not wanted"]);
    r.made(&["show", part]);
    let left = records(&r);
    // The reason for hiding the button in the box of a warning stays too.
    assert_eq!(kinds_of(&left), ["bridge", "warning-look"], "{left:?}");
    // The button that was hidden stands in the box of a notice.
    assert!(
        warnings_of(&left).iter().any(|w| w.ends_with(": notice")),
        "{left:?}"
    );
    assert!(
        left.iter()
            .any(|r| r["kind"] == "bridge"
                && r["edit"].as_str().is_some_and(|e| e.starts_with("Made "))),
        "{left:?}"
    );
    // A copy, and a screen of yours, ask nothing.
    r.made(&["copy-screen", "create-setup", "Mine"]);
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    let copied = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file.starts_with("yours/")
                && t.elems[e]
                    .handlers
                    .iter()
                    .any(|h| t.text(&t.elems[e].file, &h.body).contains("remove-person"))
        })
        .map(|e| t.address(e));
    if let Some(a) = copied {
        r.made(&["hide", &a]);
    } else {
        // The copy holds no code: there is no wallet button on it.
        let yours = (0..t.elems.len())
            .find(|&e| t.elems[e].file.starts_with("yours/") && t.elems[e].parent.is_some())
            .unwrap();
        r.made(&["hide", &t.address(yours)]);
    }
    forget_drawings(&r);
}

/// The warnings a reason for a look of `records` names.
fn warnings_of(records: &[serde_json::Value]) -> Vec<String> {
    (records.iter())
        .filter(|r| r["kind"] == "warning-look")
        .flat_map(|r| r["lost"].as_array().into_iter().flatten())
        .filter_map(|w| w.as_str().map(str::to_owned))
        .collect()
}

/// A wallet button and an amount, and no warning among what is hidden: each
/// kind, in no group. The button is in the box of a warning of the grid, so
/// hiding it asks for that too.
#[test]
fn hiding_a_wallet_button_and_an_amount_asks_in_no_group() {
    let r = real();
    plant(
        &r,
        "        VerticalLayout { Text { text: root.c.amount; } \
         TouchArea { height: 4px; clicked => { ShellBridge.close-page(); } } }",
    );
    let t = Tree::load(&Project::open(&r.root).unwrap()).unwrap();
    let planted = (0..t.elems.len())
        .find(|&e| {
            t.elems[e]
                .handlers
                .iter()
                .any(|h| t.text(&t.elems[e].file, &h.body).contains("close-page"))
                && t.elems[e].file.ends_with("grid.slint")
                && t.elems[e].type_name == "TouchArea"
        })
        .and_then(|e| t.elems[e].parent)
        .map(|e| t.address(e))
        .unwrap();
    r.made(&["hide", &planted, "--override", "gone"]);
    let kinds = kinds_of(&records(&r));
    assert_eq!(kinds, ["bridge", "covered", "warning-look"]);
    assert!(!warnings_of(&records(&r)).is_empty(), "{:?}", records(&r));
    let (code, said) = r.studio(&["reasons", "to-confirm", "--json"]);
    assert_eq!(code, 0, "{said}");
    let v: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(v[0]["same"], serde_json::json!([]), "{v}");
    forget_drawings(&r);
}

/// Every control of the Part tab and every answer: one real edit, drawn and
/// compiled, agrees with what `may` said (the spec 4.1).
#[test]
fn one_whole_edit_for_each_answer() {
    const SEND: &str = "crates/mr-gui-ui/ui/round/send.slint";
    let r = real();
    let p = Project::open(&r.root).unwrap();
    let t = Tree::load(&p).unwrap();
    let ix = studio_engine::rust_text::RustIndex::load(&p).unwrap();
    let all = studio_engine::ops::find_words(&t, &ix, "");
    let plain = |i: &studio_engine::ops::TextItem| {
        !i.unsure && i.same.is_empty() && i.values.is_empty() && !i.program && !i.core
    };
    let text = |f: &dyn Fn(&studio_engine::ops::TextItem) -> bool| {
        all.iter().find(|i| f(i)).unwrap().id.clone()
    };
    let core = text(&|i| i.core && i.words == "Send");
    // A text of the plates page: no funds screen, no warning.
    let free = text(&|i| {
        i.id.starts_with("crates/mr-gui-ui/ui/pages.slint") && i.words == "Plates & kits"
    });
    let funds = text(&|i| plain(i) && i.id.starts_with(SEND));

    // A part and a button of the Send screen.
    let on_send = |f: &dyn Fn(usize) -> bool| {
        (0..t.elems.len())
            .find(|&e| t.elems[e].file == "round/send.slint" && f(e))
            .map(|e| t.address(e))
            .unwrap()
    };
    let sent_button = on_send(&|e| {
        t.elems[e].type_name == "IceButton" && studio_engine::ops::button_of(&t, e) == Some(e)
    });
    let quiet_button = "pages.slint#PlateKitEntry/0.1.0.2.0";
    let wallet_button = "round/create.slint#MenuPersonCard/0.0.1";

    // The edit's command, `may`'s own words for it, and the answer expected.
    let same = |may: &[&str], edit: &[&str], answer: &str| {
        let mut args = vec!["may"];
        args.extend(may);
        args.push("--json");
        let (code, said) = r.studio(&args);
        let v: serde_json::Value =
            serde_json::from_str(&said).unwrap_or_else(|e| panic!("{args:?}: {e}: {said}"));
        assert_eq!(v["answer"], answer, "{args:?}: {said}");
        let before = r.state();
        let (did, out) = r.studio(edit);
        let expected = match answer {
            "free" => 0,
            "not-possible" => 1,
            "core" => 2,
            _ => 3,
        };
        assert_eq!((code, did), (expected, expected), "{edit:?}: {out}");
        match answer {
            "free" => {
                r.made(&["undo"]);
            }
            "reason" => {
                for line in v["text"].as_str().unwrap().lines() {
                    let what = line.split_once("changes ").unwrap().1;
                    assert!(out.contains(what), "{edit:?}: {out}");
                }
            }
            "not-possible" => {
                let why = v["text"].as_str().unwrap();
                let why = why.strip_prefix("Not possible here: ").unwrap();
                assert!(out.contains(why), "{edit:?}: {out}");
            }
            _ => {}
        }
        if answer != "core" {
            assert_eq!(r.state(), before, "{edit:?}: something is left");
        }
    };
    let text_case = |id: &str, answer: &str| {
        let words = all
            .iter()
            .find(|i| i.id == id)
            .map_or("x".into(), |i| format!("{} x", i.words));
        same(&["text", id], &["text", id, &words], answer);
    };
    let weight = |a: &str| studio_engine::may::other_weight(&p, a).to_string();
    let style_case = |a: &str, answer: &str| {
        let w = weight(a);
        same(&["style", a], &["style", a, "--weight", &w], answer);
    };

    text_case(&free, "free");
    text_case(&funds, "reason");
    text_case(&core, "core");
    text_case("nowhere:1", "not-possible");
    same(&["hide", quiet_button], &["hide", quiet_button], "free");
    same(&["hide", wallet_button], &["hide", wallet_button], "reason");
    let screen = "pages.slint#PlateKitEntry";
    same(&["hide", screen], &["hide", screen], "not-possible");
    style_case("pages.slint#PlateKitEntry/0.1.0.0", "free");
    // A warning written where it shows, on a screen of one use.
    let warned = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].type_name == "Text"
                && !t.elems[e].file.starts_with("yours")
                && t.uses(t.elems[e].comp).len() < 2
                && studio_engine::flags::warning(&t, e, &[]).is_some()
                && studio_engine::may::style(&p, &t.address(e), false, &[], &[]).answer == "reason"
        })
        .map(|e| t.address(e))
        .unwrap();
    style_case(&warned, "reason");
    // A button of another screen: its words look as the shared button says.
    style_case(quiet_button, "not-possible");
    for (button, to, answer) in [
        (quiet_button, "recovery-manual", "free"),
        (wallet_button, "start", "reason"),
        (quiet_button, "restore", "not-possible"),
    ] {
        same(&["wire", button, to], &["wire", button, to], answer);
    }
    // Not now: the Send screen was changed by hand.
    let file = r.root.join(SEND);
    let was = std::fs::read_to_string(&file).unwrap();
    // The words of the screen's own, in capitals: as long as before, so no id moves.
    let other = all
        .iter()
        .find(|i| i.id == funds)
        .map(|i| format!(": \"{}\"", i.words))
        .unwrap();
    let by_hand = other.to_uppercase();
    assert!(was.contains(&other) && by_hand != other, "{other}");
    // And a press that does more work in the wallet program.
    let press = "clicked => { ShellBridge.close-page(); }";
    let more = "clicked => { ShellBridge.close-page(); SendBridge.build(); }";
    assert!(was.contains(press));
    let now = was.replacen(&other, &by_hand, 1).replacen(press, more, 1);
    std::fs::write(&file, now).unwrap();
    text_case(&funds, "not-now");
    same(&["hide", &sent_button], &["hide", &sent_button], "not-now");
    same(
        &["wire", &sent_button, "start"],
        &["wire", &sent_button, "start"],
        "not-now",
    );
    forget_drawings(&r);
}

/// A run of `mr-studio` on the project at `root`, by a person at a terminal
/// (`Some(name)`) or by an agent.
fn by(root: &Path, who: Option<&str>, args: &[&str]) -> (i32, String) {
    let mut c = common::studio();
    c.arg("--project")
        .arg(root)
        .args(args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("STUDIO_NO_RUST_CHECK", "1");
    // The wallet's own app is there: its edits are looked at as drawn, as
    // `scripts/studio.sh` starts it.
    if root.ends_with("studio-drawn") {
        c.env_remove("STUDIO_NOT_DRAWN");
    }
    match who {
        Some(name) => c.args(["--person", name]).env("STUDIO_TERMINAL", "1"),
        None => c.args(["--agent", "Bot"]),
    };
    let o = c.output().unwrap();
    let said = [o.stdout, o.stderr].concat();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(said).unwrap(),
    )
}

#[track_caller]
fn done(root: &Path, who: Option<&str>, args: &[&str]) -> String {
    let (code, said) = by(root, who, args);
    assert_eq!(code, 0, "{who:?} {args:?}: {said}");
    said
}

#[track_caller]
fn needs_a_reason(root: &Path, args: &[&str]) {
    let (code, said) = by(root, None, args);
    assert_eq!(code, 3, "{args:?}: {said}");
    assert!(said.starts_with("Not made: "), "{args:?}: {said}");
}

fn at_of(said: &str) -> String {
    let at = said.lines().find_map(|l| l.strip_prefix("  at "));
    at.unwrap_or_else(|| panic!("{said}")).to_owned()
}

fn first_id(root: &Path) -> String {
    let file = std::fs::read_to_string(root.join(".studio/overrides.json")).unwrap();
    let all: Vec<serde_json::Value> = serde_json::from_str(&file).unwrap();
    all[0]["id"].as_str().unwrap().to_owned()
}

/// A reason a person gave stands for a person only; one an agent gave stands
/// for the agent until a person has confirmed it (the spec 3.6).
#[test]
fn a_persons_reason_does_not_cover_an_agents_change() {
    let pat = Some("Pat");
    let line = format!("{CARD}/3.3.1");
    let small = [
        "art-in",
        &line,
        "tag-funded",
        "--at",
        "0,2",
        "--width",
        "40",
    ];
    // Nudged down the tag hides an amount (`covered`); nudged back it hides
    // nothing; down again it takes the same out of sight, which only a reason
    // that stands can cover.
    let why = ["--override", "try the tag"];
    // The reason by a person.
    let r = real();
    let at = at_of(&done(&r.root, None, &small));
    let down = ["art-set", &at, "--by", "0,64"];
    let up = ["art-set", &at, "--by", "0,-64"];
    done(&r.root, pat, &[&down[..], &why[..]].concat());
    done(&r.root, None, &up);
    needs_a_reason(&r.root, &down);
    done(&r.root, pat, &down);
    drop(r);

    // The reason by an agent.
    let r = real();
    let at = at_of(&done(&r.root, None, &small));
    let down = ["art-set", &at, "--by", "0,64"];
    let up = ["art-set", &at, "--by", "0,-64"];
    done(&r.root, None, &[&down[..], &why[..]].concat());
    done(&r.root, None, &up);
    done(&r.root, None, &down);
    done(&r.root, None, &up);
    done(&r.root, pat, &["confirm-reason", &first_id(&r.root)]);
    needs_a_reason(&r.root, &down);
    // Undo, Redo and `load` of the confirmed change ask nothing new.
    done(&r.root, pat, &down);
    done(&r.root, None, &["save", "with"]);
    for _ in 0..7 {
        done(&r.root, None, &["undo"]);
    }
    for _ in 0..7 {
        done(&r.root, None, &["redo"]);
    }
    done(&r.root, None, &["undo"]);
    done(&r.root, None, &["load", "with"]);
    drop(r);

    // A picture over a warning (`warning-hidden`), which no drawing decides.
    let p = common::project("p1-over");
    let t = Tree::load(&p).unwrap();
    let area = (0..t.elems.len())
        .filter(|&e| t.elems[e].type_name == "Rectangle" && t.elems[e].children.len() > 1)
        .filter(|&e| !t.elems[e].file.starts_with("shell") && !t.elems[e].file.starts_with("app"))
        .find(|&e| {
            studio_engine::flags::warns_where_used(&t, e, &[])
                && t.base(t.elems[e].children[0]) == "Rectangle"
        })
        .map(|e| t.address(t.elems[e].children[0]))
        .unwrap();
    let put = ["art-in", &area, "icon-scan", "--override", "over it"];
    for (first, agent_is_free) in [(pat, false), (None, true)] {
        let p = common::project("p1-over");
        let at = at_of(&done(p.root(), first, &put));
        let wide = ["art-set", &at, "--width", "900"];
        if agent_is_free {
            done(p.root(), None, &wide);
            done(p.root(), pat, &["confirm-reason", &first_id(p.root())]);
            needs_a_reason(p.root(), &["art-set", &at, "--width", "800"]);
            done(p.root(), pat, &["art-set", &at, "--width", "800"]);
        } else {
            needs_a_reason(p.root(), &wide);
            done(p.root(), pat, &wide);
        }
    }
}

#[path = "drawn_unseen/rows.rs"]
mod rows_unseen;

#[path = "drawn_page/rows.rs"]
mod rows_page;
