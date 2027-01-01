//! Studio: the page “What I changed” and `changed`
//! (the spec 6). The rows here draw nothing: these projects have no
//! Studio app. The rows with pictures are in `drawn_page/rows.rs`.

use serde_json::Value;
use studio_engine::page;

use super::*;

const START_UI: &str = "crates/mr-gui-ui/ui/start.slint";
const ASKS: &str = "Where are you starting?";
const PAGE: &str = "studio-exports/what-i-changed/what-i-changed.html";

/// Code, standard output and standard error.
fn run(p: &Project, args: &[&str]) -> (i32, String, String) {
    let o = mr_command(p.root(), false, args).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn listed(p: &Project) -> Vec<Value> {
    serde_json::from_str(&ran(p, &["changed", "--json"])).unwrap()
}

fn texts(v: &[Value]) -> Vec<&str> {
    v.iter().map(|c| field(c, "text")).collect()
}

/// Replace once, by hand, as a change made outside Studio.
fn by_hand(p: &Project, file: &str, old: &str, new: &str) {
    let s = std::fs::read_to_string(p.path(file)).unwrap();
    assert!(s.contains(old), "no {old:?} in {file}");
    std::fs::write(p.path(file), s.replacen(old, new, 1)).unwrap();
}

/// The project's files as they are become the source it started from, as when
/// newer wallet source comes in.
fn new_base(p: &Project) {
    let name = p.root().file_name().unwrap().to_string_lossy().into_owned();
    let slug = studio_engine::art::slug(&name);
    git(p.root(), &["add", "-A", "--", "crates"]);
    git(p.root(), &["commit", "-qm", "newer"]);
    git(
        p.root(),
        &["update-ref", &format!("refs/studio-base/{slug}"), "HEAD"],
    );
}

fn page_text(p: &Project) -> String {
    let (code, out, err) = run(p, &["changed", "--page"]);
    assert_eq!(code, 0, "{out}{err}");
    std::fs::read_to_string(p.path(PAGE)).unwrap()
}

fn no_page(p: &Project, says: &str) {
    let (code, out, err) = run(p, &["changed", "--page"]);
    assert_eq!((code, err.trim_end()), (1, says), "{out}{err}");
    assert!(!p.path(PAGE).exists(), "a page was written");
}

fn say_words(p: &Project, words: &str, new: &str) {
    let id = text_id(p, words).id;
    ran(p, &["text", &id, new]);
}

fn moved_title(p: &Project, copy_start: bool) {
    let before = Tree::load(p).unwrap();
    let old = by_words(p, START, ASKS);
    say_words(p, ASKS, "Welcome back");
    ops::set_style(
        p,
        &old,
        &NewStyle {
            size: Some(40.0),
            ..NewStyle::default()
        },
        false,
    )
    .unwrap();
    ops::reorder(p, &old, true, &[]).unwrap();
    if copy_start {
        copy::copy_screen(p, "start", "Start copy", None).unwrap();
    }
    let new = by_words(p, START, "Welcome back");
    assert_ne!(old, new);
    let now = Tree::load(p).unwrap();
    let index = now.find(&new).unwrap();
    if copy_start {
        // The copy shifts the new index beyond the entire old tree.
        assert!(index >= before.elems.len());
    } else {
        // This index is legal on both sides but used to name the neighbour.
        assert!(index < before.elems.len());
        assert_ne!(before.address(index), old);
    }
    let changes = page::changed(p).unwrap();
    let moved = changes
        .iter()
        .find(|c| c.kind == "moved" && c.screens.iter().any(|s| s == "start"))
        .expect("the moved Start title");
    assert_eq!(moved.was.as_ref(), Some(&old));
    assert_eq!(moved.at.as_ref(), Some(&new));
    assert!(page_text(p).contains("Welcome back"));
}

#[test]
fn moved_title_with_a_copy_makes_the_page() {
    moved_title(&project("moved-title-copy"), true);
}

#[test]
fn moved_title_frames_the_original_not_its_neighbour() {
    moved_title(&project("moved-title-neighbour"), false);
}

#[test]
fn changes_are_counted_against_the_base() {
    let p = project("p13-count");
    assert_eq!(ran(&p, &["changed"]), "None.\n");
    assert_eq!(listed(&p), Vec::<Value>::new());
    no_page(&p, "Nothing is changed yet, so there is no page to make.");
    // Changed and changed back: none, though two edits are on the list.
    say_words(&p, ASKS, "Where to?");
    say_words(&p, "Where to?", ASKS);
    assert_eq!(listed(&p), Vec::<Value>::new());
    // Three edits of one text: one change.
    say_words(&p, ASKS, "one");
    say_words(&p, "one", "two");
    say_words(&p, "two", "three");
    let now = format!("Words: “{ASKS}” now reads “three”");
    let all = listed(&p);
    assert_eq!(texts(&all), [now.as_str()]);
    assert_eq!(all[0]["screens"], serde_json::json!(["start"]));
    assert_eq!(all[0]["path"], START_UI);
    assert_eq!(all[0]["kind"], "words");
    assert_eq!(all[0]["reasons"], serde_json::json!([]));
    assert_eq!(ran(&p, &["changed"]), format!("Start\n  {now}\n"));
    // The wallet's own newer change is not the designer's.
    by_hand(
        &p,
        START_UI,
        "label: \"Open saved work\"",
        "label: \"Open my work\"",
    );
    new_base(&p);
    assert_eq!(listed(&p), Vec::<Value>::new(), "newer source is listed");
    // Each kind of change (L-16).
    say_words(&p, "three", "four");
    let asks = by_words(&p, START, "four");
    ran(&p, &["style", &asks, "--color", "Theme.ice"]);
    ran(&p, &["hide", &asks]);
    let code = "crates/mr-gui/src/save_load.rs";
    let was = std::fs::read_to_string(p.path(code)).unwrap();
    std::fs::write(p.path(code), was + "\nfn made_by_hand() {}\n").unwrap();
    by_hand(
        &p,
        "crates/mr-gui-ui/ui/shell.slint",
        "title: \"Receive\";",
        "title: \"Take money\";",
    );
    ran(&p, &["new-screen", "My page"]);
    let all = listed(&p);
    let t = texts(&all);
    for want in [
        "Words: “three” now reads “four”",
        "Look of “four” (text): colour was Text, now Ice",
        "Hidden: “three” (text)",
        "Changed, and Studio cannot say it in words: crates/mr-gui/src/save_load.rs",
        "Words: “Receive” now reads “Take money”",
        "New screen",
    ] {
        assert!(
            t.iter().any(|x| x.starts_with(want) || x.ends_with(want)),
            "no {want:?} in {t:#?}"
        );
    }
    assert_eq!(t.len(), 6, "{t:#?}");
    let said = ran(&p, &["changed"]);
    for head in ["Start\n", "My page\n", "Changes with no picture\n"] {
        assert!(said.contains(head), "no {head:?} in {said}");
    }
    // L-19: the page, one at a time, and a project that changes under it.
    let out = ran(&p, &["changed", "--page"]);
    let written = format!("Written: {}", p.path(PAGE).display());
    assert_eq!(out.lines().next(), Some(written.as_str()), "{out}");
    assert!(
        out.contains("  No picture: Start: Studio could not draw this screen."),
        "{out}"
    );
    let dir = studio_engine::projects::run_dir(&p);
    std::fs::create_dir_all(&dir).unwrap();
    let held = std::fs::File::create(dir.join("page.lock")).unwrap();
    held.lock().unwrap();
    let (code, out, err) = run(&p, &["changed", "--page"]);
    assert_eq!(
        (code, err.trim_end()),
        (1, "An export is being written."),
        "{out}{err}"
    );
    drop(held);
    std::fs::remove_file(p.path(PAGE)).unwrap();
    // Changed once while it is made: made again. Changed each time: refused.
    let mut calls = 0;
    page::write(&p, &mut |_| {
        calls += 1;
        if calls == 1 {
            by_hand(
                &p,
                START_UI,
                "label: \"Open my work\"",
                "label: \"Open this work\"",
            );
        }
    })
    .unwrap();
    assert!(p.path(PAGE).exists());
    assert!(page_text(&p).contains("Open this work"));
    std::fs::remove_file(p.path(PAGE)).unwrap();
    let mut n = 0;
    let e = page::write(&p, &mut |_| {
        n += 1;
        by_hand(&p, START_UI, "Open", &format!("Open{n}"));
    })
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "The project changed while this was being made. Nothing was written. Try again."
    );
    assert!(!p.path(PAGE).exists());
}

// First 63 characters of the BIP-32 vector 1 master key.
const XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkV";
// Bitcoin Core v29.0, key_io_valid.json, first uncompressed signet WIF.
const WIF: &str = "92QuSnywrhsV7WPZChTgSQA23uSmj9MCEEno1eRBDG9sg8M29cX";
const LEGAL: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
/// The first test vector of BIP-93.
const CARD: &str = "ms10testsxxxxxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw";
const TWELVE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const NOT_KEPT: &str = "Not kept: this looks like a secret key or seed words. Nothing was changed.";

fn not_written(what: &str) -> String {
    format!(
        "Not written: {what} holds what looks like a secret key or seed words. Take it out, then try again. The old words stay in this project's history and saved versions on this machine and are never in the hand-over."
    )
}

/// The reason of the record `id` written by hand into the project.
fn plant_reason(p: &Project, id: &str, reason: &str) {
    let mut all = records(p);
    let r = all.iter_mut().find(|r| r["id"] == id).unwrap();
    r["reason"] = serde_json::json!(reason);
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string_pretty(&all).unwrap(),
    )
    .unwrap();
}

#[test]
fn examples_in_another_field_are_refused() {
    let p = project("public-example");
    with_fields(&p);
    by_hand(
        &p,
        START_UI,
        "Open saved work",
        &format!("Example: {TWELVE}"),
    );
    new_base(&p);
    let p = Project::open(p.root()).unwrap();
    let before = bytes(&p);
    let id = text_id(&p, ASKS).id;
    let address = format!("{START}#StartScreen/bare");
    let answer = run(&p, &["text", &id, TWELVE]);
    let placeholder = ops::add_placeholder(&p, &address, TWELVE, false);
    assert_eq!(answer, (1, String::new(), format!("{NOT_KEPT}\n")));
    assert!(placeholder.is_err_and(|e| e.0 == NOT_KEPT));
    assert!(p.take_asked().is_none() && p.take_will().is_none());
    assert!(before == bytes(&p) && records(&p).is_empty());
    assert!(run(&p, &["undo"]).0 != 0);
}

#[test]
fn same_field_allows_only_the_existing_occurrence() {
    let p = project("same-example");
    let old = format!("Example: {TWELVE}");
    by_hand(
        &p,
        START_UI,
        "label: \"Open saved work\"",
        &format!("label: \"{old}\""),
    );
    new_base(&p);
    let new = format!("Test example: {TWELVE}");
    say_words(&p, &old, &new);
    let id = text_id(&p, &new).id;
    let twice = format!("{new}. {TWELVE}");
    assert_eq!(run(&p, &["text", &id, &twice]).2.trim(), NOT_KEPT);
}

#[test]
fn page_and_review_count_unconfirmed_reasons() {
    let p = project("count-to-confirm");
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    say_words(&p, ASKS, "Start here");
    assert!(page_text(&p).contains("0 reasons to confirm."));
    let (id, _) = slint_words(&p, SEND, false);
    ran(&p, &["text", &id, "Send now", "--override", "Less text"]);
    let top = studio_engine::overrides::review(&p.clone().in_window());
    let one = page_text(&p).contains("1 reason to confirm.");
    assert!(
        top[0].text.contains("1 reason to confirm") && one,
        "top: {}, page singular: {one}",
        top[0].text
    );
    let (id, _) = slint_words(&p, "crates/mr-gui-ui/ui/round/node.slint", false);
    ran(&p, &["text", &id, "Wait", "--override", "Shorter"]);
    assert!(page_text(&p).contains("2 reasons to confirm."));
}

#[test]
fn the_page_holds_no_path_and_no_secret() {
    // The list is the wallet's own, byte for byte.
    assert_eq!(
        std::fs::read(repo().join("studio/engine/src/bip39-english.txt")).unwrap(),
        std::fs::read(repo().join("ci/fresh-recovery/fresh/english.txt")).unwrap()
    );
    let p = project("p13-secret");
    // The wallet's own words may hold a path and twelve words of the list.
    let own = format!("see /usr/share/doc and {TWELVE}");
    by_hand(
        &p,
        START_UI,
        "label: \"Open saved work\"",
        &format!("label: \"{own}\""),
    );
    by_hand(&p, START_UI, "label: ", "/* abandon, about */ label: ");
    new_base(&p);
    // A secret is refused where it is typed, each shape, and nothing is kept.
    let note = by_words(&p, START, ASKS);
    let shapes = [
        XPRV.to_owned(),
        format!("t{}", &XPRV[1..]),
        format!("Zprv{}", &XPRV[4..]),
        format!("ms1{}", "q".repeat(20)),
        CARD.to_owned(),
        CARD.to_uppercase(),
        WIF.to_owned(),
        TWELVE.to_owned(),
        TWELVE.to_uppercase().replace(' ', "\n"),
    ];
    for s in &shapes {
        let before = bytes(&p);
        let (code, out, err) = run(&p, &["note", &note, s]);
        assert_eq!((code, err.trim_end()), (1, NOT_KEPT), "{s}: {out}{err}");
        assert!(before == bytes(&p), "{s}: something was written");
    }
    // A card in a mix of both is no card (BIP-93), but its secret can be got
    // back by writing it small: refused too.
    let before = bytes(&p);
    for s in [
        format!("MS1{}", &CARD[3..]),
        format!("Ms1{}{}", &CARD[3..20].to_uppercase(), &CARD[20..]),
    ] {
        let (code, out, err) = run(&p, &["note", &note, &s]);
        assert_eq!((code, err.trim_end()), (1, NOT_KEPT), "{s}: {out}{err}");
        assert!(before == bytes(&p), "{s}: something was written");
    }
    let (id, _) = slint_words(&p, SEND, false);
    let before = bytes(&p);
    let (code, out, err) = run(&p, &["text", &id, "Send now", "--override", XPRV]);
    assert_eq!((code, err.trim_end()), (1, NOT_KEPT), "{out}{err}");
    let (code, out, err) = run(&p, &["new-screen", &format!("ms1{}", "q".repeat(20))]);
    assert_eq!((code, err.trim_end()), (1, NOT_KEPT), "{out}{err}");
    assert!(before == bytes(&p), "something was written");
    // So are new words of the app, with no record made and no text changed.
    // (The twelve test words alone stand in the wallet's source.)
    let phrase = format!("zebra {TWELVE}");
    for s in [&format!("Key {XPRV}"), &phrase, &CARD.to_uppercase()] {
        for args in [vec!["text", &id, s], vec!["text", &id, s, "--everywhere"]] {
            let (code, out, err) = run(&p, &args);
            assert_eq!((code, err.trim_end()), (1, NOT_KEPT), "{s}: {out}{err}");
            assert!(before == bytes(&p), "{s}: something was written");
        }
    }
    // The existing example may stay in that field during another edit.
    let beside = format!("More: {own}");
    say_words(&p, &own, &beside);
    say_words(&p, &beside, &own);
    // Twelve short words that are not all of the list are words.
    let harmless = "we can all go and see it now if you are in";
    // A path and an address in what somebody typed are replaced.
    ran(
        &p,
        &[
            "text",
            &id,
            "Send now",
            "--override",
            "as in /home/holder/notes.txt and ~/x.md, C:\\Users\\a, asked by holder@example.org",
        ],
    );
    say_words(&p, ASKS, "Read /home/holder/work first");
    say_words(&p, "Read /home/holder/work first", harmless);
    say_words(&p, &own, "Open them");
    let page = page_text(&p);
    for gone in ["/home/holder", "~/x.md", "Users\\a", "holder@example.org"] {
        assert!(!page.contains(gone), "{gone} is on the page");
    }
    for want in [
        "[a path]",
        "[an e-mail address]",
        harmless,
        TWELVE,
        "/usr/share/doc",
    ] {
        assert!(page.contains(want), "no {want:?} on the page");
    }
    say_words(&p, harmless, "Read /home/holder/work first");
    let page = page_text(&p);
    assert!(!page.contains("/home/holder"), "new words with a path");
    assert!(page.contains("now reads “Read [a path] first”"));
    std::fs::remove_file(p.path(PAGE)).unwrap();
    // New words of the app that hold a secret stop the page: `text` takes none,
    // so these come by hand.
    by_hand(
        &p,
        START_UI,
        "\"Read /home/holder/work first\"",
        &format!("\"Key {XPRV}\""),
    );
    no_page(&p, &not_written(&format!("the words in {START_UI}")));
    say_words(&p, &format!("Key {XPRV}"), "Where to?");
    // So does the newest reason.
    let id = records(&p)[0]["id"].as_str().unwrap().to_owned();
    plant_reason(&p, &id, &format!("key {XPRV}"));
    no_page(&p, &not_written(&format!("the reason {id}")));
    // An older entry of the log does not: it is left out of this copy.
    ran(&p, &["change-reason", &id, "--override", "shorter words"]);
    let page = page_text(&p);
    assert!(!page.contains(XPRV), "an old entry's secret is on the page");
    assert!(page.contains("[words left out: they look like a secret key or seed words]"));
    assert!(page.contains("shorter words"));
    // The record keeps the words whole.
    assert!(
        std::fs::read_to_string(p.path(".studio/overrides.json"))
            .unwrap()
            .contains(XPRV)
    );
    // Words one to a line are not the wallet's own because it holds each.
    let at = text_id(&p, "Where to?").id;
    std::fs::remove_file(p.path(PAGE)).unwrap();
    by_hand(
        &p,
        START_UI,
        "\"Where to?\"",
        &format!("\"{}\"", TWELVE.replace(' ', "\\n")),
    );
    no_page(&p, &not_written(&format!("the words in {START_UI}")));
    ran(&p, &["text", &at, "Where to?"]);
    // Nor does the name of a file carry one, and the refusal does not say it.
    let named = p.path(&format!("crates/mr-gui-ui/ui/ms1{}.slint", "q".repeat(20)));
    std::fs::write(&named, "// by hand\n").unwrap();
    no_page(&p, &not_written("the name of a file"));
    std::fs::remove_file(&named).unwrap();
    // A label Studio cut short may hold the first words of a phrase.
    by_hand(&p, SEND, "\"Send now\"", &format!("\"{LEGAL}\""));
    ran(&p, &["confirm", SEND, "--override", "by hand"]);
    let send = text_id(&p, LEGAL).id;
    ran(&p, &["text", &send, "Send now", "--override", "why"]);
    // And a work order that holds a secret keeps its number only.
    for (n, label) in [
        (
            "001",
            "Changed “A” to “legal winner thank year wave sausage worth useful lega…”",
        ),
        ("002", XPRV),
    ] {
        let dir = p.path(&format!("studio-exports/core/{n}-by-hand"));
        std::fs::create_dir_all(&dir).unwrap();
        let full = if n == "001" { LEGAL } else { "B" };
        std::fs::write(
            dir.join("core-order.md"),
            format!("# Core work order {n}\n\nAsked in Studio: {label}\nFrom “A” to “{full}”.\n"),
        )
        .unwrap();
    }
    // So may a key or a card: what stands before the cut is judged by how it
    // begins, in an order's label and in an older record's.
    let filler = "a label that Studio cut just after this much more";
    for (n, number, label) in [
        ("003", "003", format!("Changed “{filler} {}…”", &WIF[..12])),
        ("004", "004", format!("Changed “{filler} {}…”", &CARD[..12])),
        ("005", XPRV, "Changed “A” to “B”".to_owned()),
    ] {
        let dir = p.path(&format!("studio-exports/core/{n}-by-hand"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("core-order.md"),
            format!("# Core work order {number}\n\nAsked in Studio: {label}\n"),
        )
        .unwrap();
    }
    let mut all = records(&p);
    let last = all.len() - 1;
    all[last]["edit"] = serde_json::json!(format!("Changed “{filler} {}…”", &WIF[..12]));
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string_pretty(&all).unwrap(),
    )
    .unwrap();
    let page = page_text(&p);
    for cut in [&WIF[..12], &CARD[..12], XPRV] {
        assert!(!page.contains(cut), "{cut} is on the page");
    }
    let mark = "[words left out: they look like a secret key or seed words]";
    for want in [
        format!("<li>003 {mark}</li>"),
        format!("<li>004 {mark}</li>"),
        format!("<li>{mark} Changed “A” to “B”</li>"),
    ] {
        assert!(page.contains(&want), "no {want}");
    }
    assert!(
        !page.contains("legal winner"),
        "a cut phrase is on the page"
    );
    assert!(!page.contains(XPRV), "a work order's secret is on the page");
    for n in ["001", "002"] {
        let want =
            format!("<li>{n} [words left out: they look like a secret key or seed words]</li>");
        assert!(page.contains(&want), "no {want}");
    }
}

/// Twelve words of the list that the wallet's source does not hold, short
/// enough and plain enough to be a version's name.
const PHRASE: &str = "zoo act add age aim air all any arm art ask bag";

/// One leg for each way typed words come into the app or the project.
#[test]
fn every_way_to_type_refuses_a_secret() {
    let src = source_repo("p14-names");
    let p = project("p14-typed");
    with_fields(&p);
    new_base(&p);
    ran(&p, &["copy-screen", "round-send", "Mine"]);
    let start = by_words(&p, START, ASKS);
    let id = text_id(&p, ASKS).id;
    let (warned, _) = slint_words(&p, SEND, false);
    let bare = format!("{START}#StartScreen/bare");
    let ways: [&[&str]; 12] = [
        &["text", &id, PHRASE],
        &["placeholder", &bare, PHRASE],
        &["new-screen", PHRASE],
        &["copy-screen", "start", PHRASE],
        &["rename-screen", "your-mine", PHRASE],
        &["note", &start, PHRASE],
        &["save", PHRASE],
        &["build", PHRASE],
        &["todo", PHRASE],
        &["work-order", "your-mine", PHRASE],
        &["text", &warned, "Send now", "--override", PHRASE],
        &["note", &start, "A note", "--agent", PHRASE],
    ];
    for args in ways {
        let before = bytes(&p);
        let (code, out, err) = run(&p, args);
        assert_eq!(
            (code, err.trim_end()),
            (1, NOT_KEPT),
            "{args:?}: {out}{err}"
        );
        assert!(before == bytes(&p), "{args:?}: something was written");
        assert!(!p.path("studio-exports").exists(), "{args:?}");
    }
    // A person's name typed in the window.
    assert_eq!(studio_engine::who::name(PHRASE), None);
    // A project's name.
    let said = studio_engine::projects::open_or_make(&src, PHRASE).map(drop);
    assert_eq!(said.map_err(|e| e.0), Err(NOT_KEPT.to_owned()));
}

/// The words are looked at as they are typed, before a tab or a return is
/// written into the source as `\t` or `\r`.
#[test]
fn a_secret_parted_by_tabs_or_returns_is_refused_as_typed() {
    let p = project("p14-parted");
    let ix = RustIndex::load(&p).unwrap();
    let t = Tree::load(&p).unwrap();
    let id = ix
        .texts
        .iter()
        .filter(|r| r.file == "crates/refugium-words/src/shell.rs")
        .filter(|r| r.template.values().is_empty() && r.template.weight() > 8)
        .find_map(|r| {
            let words = r.template.shown();
            ops::find_words(&t, &ix, &words)
                .into_iter()
                .find(|i| i.words == words && i.program)
        })
        .unwrap()
        .id;
    let tabs = PHRASE.replace(' ', "\t");
    let returns = PHRASE.replace(' ', "\r");
    let wif = format!("key\t{WIF}");
    for typed in [&tabs, &returns, &wif] {
        for args in [
            &["text", &id, typed][..],
            &["new-screen", typed],
            &["save", typed],
        ] {
            let before = bytes(&p);
            let (code, out, err) = run(&p, args);
            assert_eq!(
                (code, err.trim_end()),
                (1, NOT_KEPT),
                "{args:?}: {out}{err}"
            );
            assert!(before == bytes(&p), "{args:?}: something was written");
        }
        assert_eq!(studio_engine::who::name(typed), None, "{typed:?}");
    }
}

/// Watch just this command's git, including the patterns supplied on stdin.
/// Each test project has its own recorder outside the working tree.
fn watch_git(p: &Project, args: &[&str]) -> (std::process::Output, String, String) {
    use std::os::unix::fs::PermissionsExt as _;
    let bin = p.root().with_extension("git-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let argv = bin.join("argv");
    let patterns = bin.join("patterns");
    std::fs::write(&argv, "").unwrap();
    std::fs::write(&patterns, "").unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|g| g.is_file())
        .unwrap();
    let stand_in = r#"#!/bin/sh
printf '%s\n' "$*" >> "$GIT_CALLS"
if [ "$3" = grep ]; then
    tee -a "$GIT_PATTERNS" | "$REAL_GIT" "$@"
    exit $?
fi
exec "$REAL_GIT" "$@"
"#;
    std::fs::write(bin.join("git"), stand_in).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut search = bin.into_os_string();
    search.push(":");
    search.push(path);
    let out = mr_command(p.root(), false, args)
        .env("PATH", search)
        .env("REAL_GIT", real)
        .env("GIT_CALLS", &argv)
        .env("GIT_PATTERNS", &patterns)
        .output()
        .unwrap();
    let asked = std::fs::read_to_string(argv).unwrap();
    assert!(
        !asked.contains("zoo act"),
        "test words on a git command line"
    );
    (out, asked, std::fs::read_to_string(patterns).unwrap())
}

#[test]
fn typed_words_are_not_on_a_command_line() {
    let p = project("p14-argv");
    let id = text_id(&p, ASKS).id;
    let (out, asked, _) = watch_git(&p, &["text", &id, PHRASE]);
    // Opening the project asks git for the base. The typed edit is then
    // refused against its own field, before the generated-source search.
    assert!(asked.contains("show-ref --verify -q refs/studio-base/"));
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stderr).trim_end(), NOT_KEPT);
}

#[test]
fn generated_words_reach_git_by_standard_input() {
    let p = project("p14-copy-argv");
    // Copying a screen writes a new source file with the base's own example.
    by_hand(&p, START_UI, ASKS, PHRASE);
    new_base(&p);
    let (out, asked, patterns) = watch_git(&p, &["copy-screen", "start", "Mine"]);
    assert!(out.status.success(), "{out:?}");
    assert!(asked.contains("grep -q -F -f - "), "no git pattern search");
    assert!(patterns.lines().any(|pattern| pattern == PHRASE));
}

/// The page is not written through a link, at its new file or at its folder.
#[test]
fn the_page_is_not_written_through_a_link() {
    let p = s7_project("p1-page-link");
    ran(&p, &["wish", "round-send", "a green button"]);
    let away = p.root().with_file_name("p1-page-link-away");
    let _ = std::fs::remove_dir_all(&away);
    std::fs::create_dir_all(&away).unwrap();
    let mut wrong = vec![];
    // The new file's name is a link to a file outside.
    let file = away.join("file.txt");
    std::fs::write(&file, "mine\n").unwrap();
    let to = p.path("studio-exports/what-i-changed");
    std::fs::create_dir_all(&to).unwrap();
    std::os::unix::fs::symlink(&file, to.join(".what-i-changed.html.new")).unwrap();
    mr(p.root(), false, &["changed", "--page"]);
    if std::fs::read_to_string(&file).unwrap() != "mine\n" {
        wrong.push("a file outside the project was overwritten");
    }
    // The folder is a link to one outside, with a page of its own.
    std::fs::remove_dir_all(&to).unwrap();
    let other = away.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("what-i-changed.html"), "mine\n").unwrap();
    std::os::unix::fs::symlink(&other, &to).unwrap();
    mr(p.root(), false, &["changed", "--page"]);
    if std::fs::read_to_string(other.join("what-i-changed.html")).unwrap() != "mine\n" {
        wrong.push("a page in a folder outside was replaced");
    }
    std::fs::remove_file(&to).unwrap();
    // No link: still written.
    ran(&p, &["changed", "--page"]);
    assert!(to.join("what-i-changed.html").exists());
    assert!(wrong.is_empty(), "{wrong:?}");
}
