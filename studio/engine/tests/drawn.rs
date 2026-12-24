//! An edit that takes a warning, a state or an amount out of sight needs a
//! reason, whatever the edit is. These rows edit the whole wallet source and
//! look at it as Studio's app draws it: the app is built once, in a project all
//! rows share (some minutes the first time), and the rows take turns.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::{git, repo};
use studio_engine::Project;
use studio_engine::copy::{self, Seen};
use studio_engine::slint_tree::Tree;

/// The Dashboard's card in the Map design: the well that holds the balance bar
/// (its bottom line, then the bar), the amount and the state tag.
const CARD: &str = "dashboard/grid.slint#GridCell";

/// The bar of the artwork journey as Studio put it then, when it made new art as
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
        let o = Command::new(env!("CARGO_BIN_EXE_mr-studio"))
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

/// C1 of the artwork journey: a bar put in the well of the original Dashboard's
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

/// I1 (a) of the artwork journey: in a copy, a bar after the date words pushes
/// the amount and the tag out of the card, whose height is fixed.
#[test]
fn a_bar_after_the_date_words_of_a_copy_asks() {
    let r = real();
    let date = r.copied_card();
    let bar = ["art-in", &date, "balance-bar-ice", "--width", "102"];
    let said = r.asks(&bar, "“Open to heir”");
    assert!(said.contains("on Dashboard copy"), "{said}");
}

/// I1 (b) of the artwork journey: the nudge arrows lay art over the date words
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
#[test]
fn hiding_or_repainting_a_variant_screens_warning_wait_or_amount_asks() {
    let r = real();
    r.made(&["variant-screens"]);
    let file = "yours/variants-view-wallet.slint";
    let amount = r.part(file, "“This wallet amount BTC” (text)");
    let wait = r.part(
        file,
        "“short has no wait. Its coins are open to your …” (text)",
    );
    let warning = r.part(
        file,
        "“Coins you receive here are open to your heirs …” (text)",
    );
    for (args, words) in [
        (vec!["hide", &amount], "“This wallet 0.30 BTC”"),
        (vec!["style", &amount, "--color", "#FFFFFF08"], "0.30 BTC"),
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

/// I2 of the artwork journey: a copy of the Dashboard whose live balance bar is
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

/// M2: a live part that is hidden, not deleted, is a place a picture stands in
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

/// I6: a picture of nothing live, put in near where a live part was taken away,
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

/// M5: a copy says once how many buttons and fields it has, and each flag under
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

/// M6: new art is no wider than its place, and so small that it takes no words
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

/// M1 and M7: before the press Studio says where a picture will show, and the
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
    assert_eq!(ids.len(), 5, "the wallet's tags: {ids:?}");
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
    assert_eq!(names.len(), 10, "{names:?}");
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
    r.asks(&["hide", mark], "“Not connected”");
    r.made(&["undo"]);
    r.made(&["style", mark, "--weight", "700"]);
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
    let looks: Vec<serde_json::Value> = ["Map", "Cards", "Register", "Guided"]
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
        let o = Command::new(env!("CARGO_BIN_EXE_mr-studio"))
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
        ("deposits", "wallet.slint#LanesCard/3"),
        ("lane amount", "wallet.slint#LanesCard/5.3.0"),
        ("ring number", "wallet.slint#WaitRing/6.0"),
        ("who can spend", "wallet.slint#LanesCard/2"),
        ("lanes' own waits", "wallet.slint#LanesCard/5.5"),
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
        &["hide", "dashboard/grid.slint#GridKey/7"],
        "after each deposit",
    );
    r.made(&["undo"]);
    // With a reason it is made.
    r.made(&["hide", "wallet.slint#RingCard/5", "--override", "probe"]);
    r.made(&["undo"]);
    // A heading with fixed words that say none of it is not asked about.
    r.made(&["style", "wallet.slint#LanesCard/0", "--color", "#8FD0FF"]);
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
    // What the buttons are called is no such text.
    r.made(&["style", "widgets.slint#IceButton/2.1", "--color", "#8FD0FF"]);
}

/// Amounts, the address, the notice of when coins open to the heirs, the review of a
/// send and the question before a file is written over are asked about.
#[test]
fn funds_texts_the_sample_data_does_not_show_ask() {
    let r = real();
    let quiet = unasked(
        &r,
        &[
            &["hide", "round/balance.slint#BalanceScreen/0.12.0.0.1"],
            &["hide", "round/balance.slint#BalanceScreen/0.12.0.1.1"],
            &["hide", "wallet.slint#VariantNotice/0.0"],
            &[
                "style",
                "wallet.slint#VariantNotice/0.0",
                "--color",
                "#0b1626",
            ],
            &["hide", "wallet.slint#VariantNotice/0.1"],
            &["hide", "wallet.slint#VariantNotice/0.2"],
            &["hide", "wallet.slint#ReceiveCard/0.5.2.0.0"],
            &["hide", "wallet.slint#ReceiveCard/0.5.5"],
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
    r.made(&["hide", "round/kits.slint#KitsSaveDialog/0.3.0"]);
}
