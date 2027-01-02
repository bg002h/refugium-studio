//! Studio: “Ask for this here” (the spec 5, and 6 for the
//! page). The page's picture of a wish is in `drawn_page/rows.rs`.

use serde_json::{Value, json};
use studio_engine::secrets::{LEFT_OUT, NOT_KEPT};

use super::*;

const START_UI: &str = "start.slint";
const ASKS: &str = "Where are you starting?";
const PAGE: &str = "studio-exports/what-i-changed/what-i-changed.html";
const AT: &str = "2029-02-03T04:05:06Z";
const FUNDS: &str = "funds screen: review by the wallet team, Studio changes look only";
const PHRASE: &str = "zoo act add age aim air all any arm art ask bag";
const TTY: [(&str, &str); 1] = [("STUDIO_TERMINAL", "1")];

/// Code, standard output and standard error, at `AT`.
fn run(p: &Project, env: &[(&str, &str)], args: &[&str]) -> (i32, String, String) {
    let o = mr_command(p.root(), false, args)
        .env("STUDIO_NOW", AT)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

/// By a command whose caller says nothing of itself.
#[track_caller]
fn ok(p: &Project, args: &[&str]) -> String {
    let (code, out, err) = run(p, &[], args);
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    out
}

#[track_caller]
fn agent(p: &Project, args: &[&str]) -> String {
    ok(p, &[args, &["--agent", "Bot"]].concat())
}

#[track_caller]
fn person(p: &Project, args: &[&str]) -> String {
    let (code, out, err) = run(p, &TTY, &[args, &["--person", "Pat"]].concat());
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    out
}

/// A refusal with exit 1 that writes nothing.
#[track_caller]
fn refused(p: &Project, args: &[&str], says: &str) {
    let before = bytes(p);
    let (code, out, err) = run(p, &TTY, args);
    assert_eq!((code, err.trim_end()), (1, says), "{args:?}: {out}{err}");
    assert!(before == bytes(p), "{args:?}: something was written");
}

fn file(p: &Project) -> Vec<Value> {
    serde_json::from_slice(&std::fs::read(p.path(".studio/wishes.json")).unwrap()).unwrap()
}

fn wish<'a>(all: &'a [Value], id: &str) -> &'a Value {
    let found = all.iter().find(|w| w["id"] == id);
    found.unwrap_or_else(|| panic!("no {id} in {all:?}"))
}

fn state(p: &Project, id: &str) -> String {
    field(wish(&file(p), id), "state").to_owned()
}

/// What Studio calls the part at `a`.
fn part_name(p: &Project, a: &str) -> String {
    let t = Tree::load(p).unwrap();
    ops::title(&t, t.find(a).unwrap())
}

fn page(p: &Project) -> String {
    ok(p, &["changed", "--page"]);
    std::fs::read_to_string(p.path(PAGE)).unwrap()
}

#[test]
fn send_reminder_wish_names_the_control() {
    let p = project("send-reminder-wish");
    let t = Tree::load(&p).unwrap();
    let e = t
        .elems
        .iter()
        .position(|e| {
            e.file == "round/send.slint"
                && e.binds.iter().any(|b| {
                    b.name == "text" && t.text(&e.file, &b.value) == "SendBridge.lines-rest"
                })
        })
        .unwrap();
    ok(&p, &["wish", &t.address(e), "Make the reminder larger"]);
    let html = page(&p);
    assert!(
        html.contains("Send reminder"),
        "the wish needs a readable caption"
    );
    assert!(!html.contains("part showing its lines rest"));
    assert!(ok(&p, &["wishes"]).contains("Send reminder"));
    // Show the same caption for a saved wish from the earlier Studio without
    // changing either the saved words or their history.
    let saved = p.path(&studio_engine::wishes::path());
    let earlier = std::fs::read_to_string(&saved)
        .unwrap()
        .replace("Send reminder", "part showing its lines rest");
    assert!(earlier.contains("part showing its lines rest"));
    std::fs::write(&saved, &earlier).unwrap();
    let html = page(&p);
    assert!(html.contains("Send reminder"));
    assert!(!html.contains("part showing its lines rest"));
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), earlier);
}

/// A screen of yours gets another id with another name: the wish on it, or on
/// its part, is still about that screen.
#[test]
fn a_wish_follows_a_renamed_screen() {
    let p = project("p1-wish-renamed");
    ok(&p, &["copy-screen", "start", "Mine"]);
    let part = by_words(&p, "yours/mine.slint", ASKS);
    ok(&p, &["wish", &part, "on the part"]);
    ok(&p, &["wish", "your-mine", "on the whole"]);
    ok(&p, &["rename-screen", "your-mine", "Other"]);
    let listed = ok(&p, &["wishes"]);
    assert_eq!(listed.matches("  open  Other").count(), 2, "{listed}");
    let html = page(&p);
    let wishes = &html[html.find("<h2>Wishes</h2>").unwrap()..];
    assert!(wishes.contains("<h3>Other</h3>"), "{wishes}");
}

/// The old name of a renamed or deleted screen is taken by a new one: no wish
/// goes over to it.
#[test]
fn a_new_screen_with_an_old_name_takes_no_wish() {
    let p = project("p1-wish-name");
    ok(&p, &["copy-screen", "start", "Mine"]);
    let part = by_words(&p, "yours/mine.slint", ASKS);
    ok(&p, &["wish", &part, "on the part"]);
    ok(&p, &["wish", "your-mine", "on the whole"]);
    ok(&p, &["rename-screen", "your-mine", "Other"]);
    ok(&p, &["copy-screen", "start", "Mine"]);
    let listed = ok(&p, &["wishes"]);
    assert_eq!(listed.matches("  open  Other").count(), 2, "{listed}");

    let part = by_words(&p, "yours/mine.slint", ASKS);
    ok(&p, &["wish", &part, "on the part of a screen that goes"]);
    ok(&p, &["delete-screen", "your-mine"]);
    ok(&p, &["copy-screen", "start", "Mine"]);
    let listed = ok(&p, &["wishes", "--json"]);
    assert!(!listed.contains("\"your-mine\""), "{listed}");
}

/// A wish that cannot be written, as on a full disk, leaves the wishes and the
/// history as they were.
#[test]
fn a_wish_that_cannot_be_written_loses_nothing() {
    let p = project("p1-wish-full");
    ok(&p, &["wish", "start", "a green button"]);
    let kept = std::fs::read(p.path(".studio/wishes.json")).unwrap();
    // No file grows over 1024 bytes: the write stops in the middle.
    let c = mr_command(p.root(), false, &["wish", "start", &"bigger ".repeat(60)]);
    let o = std::process::Command::new("bash")
        .args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$@\"", "bash"])
        .arg(c.get_program())
        .args(c.get_args())
        .envs(c.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    let now = std::fs::read(p.path(".studio/wishes.json")).unwrap();
    assert!(now == kept, "{}", String::from_utf8_lossy(&now));

    // Nor when the file could be written and what follows could not.
    let counter = p.path(".studio/undo/wish-ids");
    std::fs::remove_file(&counter).unwrap();
    std::fs::create_dir(&counter).unwrap();
    let (code, ..) = run(&p, &[], &["wish", "start", "a blue button"]);
    assert_eq!(code, 1);
    std::fs::remove_dir(&counter).unwrap();
    assert!(std::fs::read(p.path(".studio/wishes.json")).unwrap() == kept);
    let step = p.path(".studio/undo/1");
    std::fs::write(&step, "in the way").unwrap();
    let (code, ..) = run(&p, &[], &["wish", "start", "a blue button"]);
    assert_eq!(code, 1);
    std::fs::remove_file(&step).unwrap();
    assert!(std::fs::read(p.path(".studio/wishes.json")).unwrap() == kept);
    ok(&p, &["undo"]);
    assert_eq!(ok(&p, &["wishes"]), "None.\n");
}

/// Every shape of a secret, on every way a word gets into a wish.
#[test]
fn a_wish_keeps_no_secret_of_any_shape() {
    let p = project("p1-wish-secret");
    // Without quotes every word is asked, and judged, too.
    let out = ok(&p, &["wish", "start", "a", "green", "button"]);
    assert_eq!(out, "Asked for w-1: a green button\n");
    let apart: Vec<&str> = PHRASE.split(' ').collect();
    refused(&p, &[&["wish", "start"][..], &apart].concat(), NOT_KEPT);
    refused(
        &p,
        &[&["wish-change", "w-1"][..], &apart].concat(),
        NOT_KEPT,
    );
    for secret in [
        "MS10testSXXXXxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw",
        "Zoo act ADD age aim\u{a0}air all\u{200b} any arm art ask\nbag",
        "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi",
        // Bitcoin Core v29.0, key_io_valid.json, first uncompressed signet WIF.
        "92QuSnywrhsV7WPZChTgSQA23uSmj9MCEEno1eRBDG9sg8M29cX",
    ] {
        refused(&p, &["wish", "start", secret], NOT_KEPT);
        refused(&p, &["wish", secret, "x"], NOT_KEPT);
        refused(&p, &["wish-change", "w-1", secret], NOT_KEPT);
        for verb in ["wish-done", "wish-withdraw", "wish-open"] {
            refused(&p, &[verb, secret], NOT_KEPT);
        }
    }
}

#[test]
fn a_wish_lives_as_the_table_says() {
    let p = project("p1-wish");
    assert_eq!(ok(&p, &["wishes"]), "None.\n");
    let a = by_words(&p, START_UI, ASKS);
    let name = part_name(&p, &a);

    // Not asked: nothing there, no words, too many, or what looks like a secret.
    refused(
        &p,
        &["wish", "nowhere", "a green button"],
        "There is no part or screen “nowhere”.",
    );
    refused(
        &p,
        &["wish", &a, " \t "],
        "Not asked: say what you want first.",
    );
    refused(
        &p,
        &["wish", &a, &"x".repeat(501)],
        "Not asked: a wish is at most 500 characters.",
    );
    refused(&p, &["wish", &a, PHRASE], NOT_KEPT);
    refused(&p, &["wish", &a, &PHRASE.replace(' ', "\t")], NOT_KEPT);
    // The words the wrong way round: the secret is not said back.
    refused(&p, &["wish", PHRASE, "start"], NOT_KEPT);

    // Asked: the words trimmed and folded, the record as 5.1 writes it.
    let out = agent(&p, &["wish", &a, "  a green\tbutton "]);
    assert_eq!(out, "Asked for w-1: a green button\n");
    let t = Tree::load(&p).unwrap();
    let address = t.address(t.find(&a).unwrap());
    assert_eq!(
        file(&p),
        [
            json!({"id": "w-1", "address": address, "screen": "start", "part": name,
            "text": "a green button", "state": "open",
            "log": [{"what": "asked", "kind": "agent", "name": "Bot", "how": "said",
                "via": "cli", "at": AT, "text": "a green button", "with": 0}]})
        ]
    );
    let written = std::fs::read_to_string(p.path(".studio/wishes.json")).unwrap();
    let keys: Vec<usize> = ["id", "address", "screen", "part", "text", "state", "log"]
        .iter()
        .map(|k| written.find(&format!("\"{k}\"")).unwrap())
        .collect();
    assert!(keys.is_sorted(), "{written}");
    let line1 = format!("w-1  open  Start, {name}: a green button\n");
    assert_eq!(ok(&p, &["wishes"]), line1);

    // A whole screen, by a person.
    let out = person(&p, &["wish", "start", "a bigger title"]);
    assert_eq!(out, "Asked for w-2: a bigger title\n");
    let start = screens::list(&p, &t).unwrap();
    let start = start.iter().find(|s| s.id == "start").unwrap();
    let screen_name = part_name(&p, &start.address);
    assert_eq!(wish(&file(&p), "w-2")["address"], start.address);
    assert_eq!(wish(&file(&p), "w-2")["part"], screen_name);
    // A whole screen's wish names no part.
    let line2 = "w-2  open  Start: a bigger title\n".to_owned();
    assert_eq!(ok(&p, &["wishes"]), format!("{line1}{line2}"));

    // One JSON value: the records, each with whether it is on a funds screen.
    let v: Value = serde_json::from_str(&ok(&p, &["wishes", "--json"])).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert_eq!(v[0]["id"], "w-1");
    assert_eq!(v[0]["funds"], false);

    // No such wish.
    for verb in ["wish-done", "wish-withdraw", "wish-open"] {
        refused(
            &p,
            &[verb, "w-9"],
            "There is no wish w-9. Nothing was changed.",
        );
    }
    refused(
        &p,
        &["wish-change", "w-9", "other"],
        "There is no wish w-9. Nothing was changed.",
    );

    // Words changed: an agent's wish by anyone, the old words stay.
    let out = ok(&p, &["wish-change", "w-1", "a blue button"]);
    assert_eq!(out, "Changed the wish w-1.\n");
    let w = file(&p);
    let log = wish(&w, "w-1")["log"].as_array().unwrap();
    assert_eq!(wish(&w, "w-1")["text"], "a blue button");
    assert_eq!(log[0]["text"], "a green button");
    assert_eq!(
        [&log[1]["what"], &log[1]["kind"], &log[1]["text"]],
        ["changed", "unknown", "a blue button"]
    );
    refused(
        &p,
        &["wish-change", "w-1", ""],
        "Not asked: say what you want first.",
    );
    refused(&p, &["wish-change", "w-1", PHRASE], NOT_KEPT);

    // A person's wish: only a person changes it or takes it back.
    let person_s = "The wish w-2 is a person's. Only a person can change it or take it back. Nothing was changed.";
    for who in [&["--agent", "Bot"][..], &[]] {
        refused(&p, &[&["wish-change", "w-2", "x"], who].concat(), person_s);
        refused(&p, &[&["wish-withdraw", "w-2"], who].concat(), person_s);
    }
    let out = person(&p, &["wish-change", "w-2", "a smaller title"]);
    assert_eq!(out, "Changed the wish w-2.\n");

    // Done, by anyone; then it takes no change.
    assert_eq!(agent(&p, &["wish-done", "w-2"]), "The wish w-2 is done.\n");
    let done = "The wish w-2 is done. Nothing was changed.";
    refused(&p, &["wish-done", "w-2"], done);
    refused(&p, &["wish-change", "w-2", "x", "--person", "Pat"], done);
    refused(&p, &["wish-withdraw", "w-2", "--agent", "Bot"], done);
    // Each step is one Undo step.
    ok(&p, &["undo"]);
    assert_eq!(state(&p, "w-2"), "open");
    ok(&p, &["redo"]);
    assert_eq!(state(&p, "w-2"), "done");

    // Asked again, by anyone; then taken back, and asked again.
    let out = agent(&p, &["wish-open", "w-2"]);
    assert_eq!(out, "The wish w-2 is open again.\n");
    refused(
        &p,
        &["wish-open", "w-2"],
        "The wish w-2 is open. Nothing was changed.",
    );
    let out = person(&p, &["wish-withdraw", "w-2"]);
    assert_eq!(out, "Took the wish w-2 back.\n");
    assert_eq!(state(&p, "w-2"), "withdrawn");
    let back = "The wish w-2 is taken back. Nothing was changed.";
    refused(&p, &["wish-done", "w-2"], back);
    refused(&p, &["wish-change", "w-2", "x", "--person", "Pat"], back);
    // Open ones first.
    let listed = ok(&p, &["wishes"]);
    let line2 = "w-2  taken back  Start: a smaller title\n".to_owned();
    assert_eq!(
        listed,
        format!("w-1  open  Start, {name}: a blue button\n{line2}")
    );
    ok(&p, &["wish-open", "w-2"]);
    let whats: Vec<String> = (wish(&file(&p), "w-2")["log"].as_array().unwrap().iter())
        .map(|e| field(e, "what").to_owned())
        .collect();
    assert_eq!(
        whats,
        ["asked", "changed", "done", "opened", "withdrawn", "opened"]
    );

    // Committed with every version; an Undo takes the asking off, and no id is
    // used twice.
    ok(&p, &["save", "v1"]);
    let kept = file(&p);
    ok(&p, &["wish", &a, "a third"]);
    ok(&p, &["load", "v1"]);
    assert_eq!(file(&p), kept);
    assert_eq!(
        ok(&p, &["wish", &a, "a fourth"]),
        "Asked for w-4: a fourth\n"
    );
    ok(&p, &["undo"]);
    assert_eq!(file(&p), kept);
    assert_eq!(ok(&p, &["wish", &a, "a fifth"]), "Asked for w-5: a fifth\n");

    // The part deleted: the wish stays. So too with the whole screen of yours.
    ok(&p, &["copy-screen", "start", "Mine"]);
    ok(&p, &["copy-screen", "start", "Two"]);
    let mine = by_words(&p, "yours/mine.slint", ASKS);
    let two = by_words(&p, "yours/two.slint", ASKS);
    let (mine_name, two_name) = (part_name(&p, &mine), part_name(&p, &two));
    assert_eq!(
        ok(&p, &["wish", &mine, "on mine"]),
        "Asked for w-6: on mine\n"
    );
    assert_eq!(ok(&p, &["wish", &two, "on two"]), "Asked for w-7: on two\n");
    assert_eq!(wish(&file(&p), "w-6")["screen"], "your-mine");
    ok(&p, &["delete", &mine]);
    ok(&p, &["delete-screen", "your-two"]);
    let w = file(&p);
    assert_eq!(wish(&w, "w-6")["address"], "");
    assert_eq!(wish(&w, "w-7")["address"], "");
    let listed = ok(&p, &["wishes"]);
    for line in [
        format!("w-6  open  Mine, {mine_name}: on mine The part is no longer there: {mine_name}."),
        format!("w-7  open  your-two, {two_name}: on two The part is no longer there: {two_name}."),
    ] {
        assert!(listed.lines().any(|l| l == line), "{line}\n{listed}");
    }

    // Ruling on Q4: a whole screen's wish, its screen gone, says it in the same
    // words with the screen's name in the place of the part.
    ok(&p, &["copy-screen", "start", "Three"]);
    ok(&p, &["wish", "your-three", "all of it"]);
    ok(&p, &["delete-screen", "your-three"]);
    let listed = ok(&p, &["wishes"]);
    let line = "w-8  open  Three: all of it The part is no longer there: Three.";
    assert!(listed.lines().any(|l| l == line), "{line}\n{listed}");

    // A link in the place of the counter is not written through.
    let counter = p.path(".studio/undo/wish-ids");
    let outside = p.root().with_extension("outside");
    std::fs::write(&outside, "kept").unwrap();
    std::fs::remove_file(&counter).unwrap();
    std::os::unix::fs::symlink(&outside, &counter).unwrap();
    refused(
        &p,
        &["wish", &a, "through a link"],
        "Nothing was changed: .studio/undo/wish-ids is a link to another place, and Studio does not write through it. Put a plain file there, then try again.",
    );
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "kept");
    std::fs::remove_file(&counter).unwrap();

    // Nor one in the place of the wishes themselves, by any locked write.
    let wishes = p.path(".studio/wishes.json");
    std::fs::remove_file(&wishes).unwrap();
    std::fs::write(&outside, "[]").unwrap();
    std::os::unix::fs::symlink(&outside, &wishes).unwrap();
    refused(
        &p,
        &["note", &a, "through a link"],
        "Nothing was changed: .studio/wishes.json is a link to another place, and Studio does not write through it. Put a plain file there, then try again.",
    );
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "[]");
    std::fs::remove_file(&wishes).unwrap();

    // Nor in the place of the records, or of what Studio last made.
    for name in ["overrides.json", "made.json"] {
        let at = p.path(&format!(".studio/{name}"));
        let was = std::fs::read(&at).ok();
        let _ = std::fs::remove_file(&at);
        let kept = if name == "overrides.json" { "[]" } else { "{}" };
        std::fs::write(&outside, kept).unwrap();
        std::os::unix::fs::symlink(&outside, &at).unwrap();
        refused(
            &p,
            &["note", &a, "through a link"],
            &format!(
                "Nothing was changed: .studio/{name} is a link to another place, and Studio does not write through it. Put a plain file there, then try again."
            ),
        );
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), kept);
        std::fs::remove_file(&at).unwrap();
        if let Some(b) = was {
            std::fs::write(&at, b).unwrap();
        }
    }

    // A part whose words hold a secret further on than its name reaches: the
    // wish keeps the left-out mark, not the beginning of the secret.
    let p = project("p1-wish-cut");
    let file_ = p.path("crates/mr-gui-ui/ui/start.slint");
    let long = format!("Write these down: {PHRASE}");
    let source = std::fs::read_to_string(&file_).unwrap();
    std::fs::write(&file_, source.replace(ASKS, &long)).unwrap();
    let a = by_words(&p, START_UI, &long);
    let cut = part_name(&p, &a);
    assert!(cut.contains("zoo act") && cut.contains('…'), "{cut}");
    ok(&p, &["wish", &a, "shorter words"]);
    assert_eq!(wish(&file(&p), "w-1")["part"], LEFT_OUT);
    let said = ok(&p, &["wishes"]);
    assert!(!said.contains("zoo"), "{said}");

    // A wish is no change, but a page is made of wishes alone.
    let p = project("p1-wish-page");
    let a = by_words(&p, START_UI, ASKS);
    let name = part_name(&p, &a);
    agent(&p, &["wish", &a, "a <green> button, mail a@b.example"]);
    agent(&p, &["wish", "round-send", "a calmer screen"]);
    agent(&p, &["wish", &a, "already there"]);
    agent(&p, &["wish-done", "w-3"]);
    let html = page(&p);
    assert!(
        html.contains("<p>0 changes on 0 screens, 2 open wishes, 0 reasons to confirm.</p>"),
        "{html}"
    );
    assert!(html.contains("<h2>Wishes</h2>"), "{html}");
    assert!(!html.contains("Reasons</h2>"), "{html}");
    assert!(!html.contains("a@b.example"), "{html}");
    let open = format!("<p>1. Start, {name}: a &lt;green&gt; button, mail ");
    let send = html.find("a calmer screen").unwrap();
    let closed = html
        .find("<details><summary>Done and taken back</summary>")
        .unwrap();
    let done = html.find(&format!("<p>done: Start, {name}: already there</p>"));
    assert!(
        html.find(&open).unwrap() < closed && send < closed,
        "{html}"
    );
    assert!(done.unwrap() > closed, "{html}");
    // The funds line stands with the wish on the funds screen, and nowhere else.
    assert_eq!(html.matches(FUNDS).count(), 1, "{html}");
    assert!(ok(&p, &["wishes"]).contains(&format!(": a calmer screen ({FUNDS})\n")));

    // Secret words put in by hand: the newest stop the page, older ones do not.
    std::fs::remove_file(p.path(PAGE)).unwrap();
    let text = std::fs::read_to_string(p.path(".studio/wishes.json")).unwrap();
    let mut all = file(&p);
    all[0]["text"] = json!(PHRASE);
    std::fs::write(p.path(".studio/wishes.json"), json!(all).to_string()).unwrap();
    refused(
        &p,
        &["changed", "--page"],
        "Not written: the wish w-1 holds what looks like a secret key or seed words. Take it out, then try again. The old words stay in this project's history and saved versions on this machine and are never in the hand-over.",
    );
    assert!(!p.path(PAGE).exists());
    let mut all: Vec<Value> = serde_json::from_str(&text).unwrap();
    all[0]["log"][0]["text"] = json!(PHRASE);
    std::fs::write(p.path(".studio/wishes.json"), json!(all).to_string()).unwrap();
    assert!(!page(&p).contains("zoo act"));

    // An older record that holds a name cut short in the middle of a secret.
    all[0]["part"] = json!(cut);
    std::fs::write(p.path(".studio/wishes.json"), json!(all).to_string()).unwrap();
    let html = page(&p);
    assert!(!html.contains("zoo act"), "{html}");
    assert!(html.contains(LEFT_OUT), "{html}");
}

const LEGAL: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
/// The master key of BIP-32's first test vector.
const XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
// Bitcoin Core v29.0, key_io_valid.json, first uncompressed signet WIF.
const WIF: &str = "92QuSnywrhsV7WPZChTgSQA23uSmj9MCEEno1eRBDG9sg8M29cX";

/// `s` in groups of `n` characters, parted by `by`.
fn groups(s: &str, n: usize, by: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    c.chunks(n)
        .map(|g| g.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(by)
}

/// The names of the `rows` that pass for no secret, alone or in a sentence.
fn unseen(rows: &[(&'static str, String)]) -> Vec<&'static str> {
    rows.iter()
        .filter(|(_, s)| {
            [s.clone(), format!("my note: {s} end")]
                .iter()
                .any(|said| !studio_engine::secrets::holds_secret(said))
        })
        .map(|(name, _)| *name)
        .collect()
}

#[test]
fn seed_words_parted_by_quotes_brackets_or_slashes_are_seen() {
    let w: Vec<&str> = LEGAL.split(' ').collect();
    let passed = unseen(&[
        ("plain", LEGAL.to_owned()),
        ("json", format!("[\"{}\"]", w.join("\", \""))),
        ("single quotes", format!("'{}'", w.join("' '"))),
        ("curly quotes", format!("“{}”", w.join("” “"))),
        ("square brackets", format!("[{}]", w.join("] ["))),
        ("round brackets", format!("({})", w.join(") ("))),
        ("semicolons", w.join("; ")),
        ("slashes", w.join(" / ")),
        ("slashes tight", w.join("/")),
    ]);
    assert!(passed.is_empty(), "passed: {passed:?}");
    let s = "Send / Receive / Cancel; “Open” “Close” (Back) [Next]";
    assert!(!studio_engine::secrets::holds_secret(s), "{s}");
}

#[test]
fn a_key_written_in_groups_is_seen() {
    let passed = unseen(&[
        ("xprv whole", XPRV.to_owned()),
        ("xprv by 4", groups(XPRV, 4, " ")),
        ("xprv by 5", groups(XPRV, 5, " ")),
        ("xprv by 10", groups(XPRV, 10, " ")),
        ("xprv by 4, dashes", groups(XPRV, 4, "-")),
        ("xprv by 4, lines", groups(XPRV, 4, "\n")),
        ("wif whole", WIF.to_owned()),
        ("wif by 4", groups(WIF, 4, " ")),
        ("wif by 5", groups(WIF, 5, " ")),
        ("wif by 10", groups(WIF, 10, " ")),
    ]);
    assert!(passed.is_empty(), "passed: {passed:?}");
    for s in [
        "An xprv with your best plan goes into this list when they come back home",
        "cold card keys must stay with them when they come back from that town then",
        "Keys: xprv, yprv, zprv, tprv, uprv and vprv are the kinds",
    ] {
        assert!(!studio_engine::secrets::holds_secret(s), "{s}");
    }
}

/// The same through the command: no wish keeps them.
#[test]
fn a_wish_keeps_no_quoted_phrase_or_grouped_key() {
    let p = s7_project("p1-wish-written-apart");
    let w: Vec<&str> = LEGAL.split(' ').collect();
    let mut kept = vec![];
    for (name, s) in [
        ("plain", LEGAL.to_owned()),
        ("json", format!("[\"{}\"]", w.join("\", \""))),
        ("xprv by 4", groups(XPRV, 4, " ")),
        ("wif by 4", groups(WIF, 4, " ")),
    ] {
        if mr(p.root(), false, &["wish", "round-send", &s])
            .status
            .success()
        {
            kept.push(name);
        }
    }
    assert!(kept.is_empty(), "kept: {kept:?}");
}
