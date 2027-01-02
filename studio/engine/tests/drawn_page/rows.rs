//! Studio: the pictures of the page “What I changed”
//! (the spec 6.2 to 6.4). These rows share the drawn project: the app
//! draws it, and the wallet as it was is built once for its base.

use super::*;

const PAGE: &str = "studio-exports/what-i-changed/what-i-changed.html";
const ASKS: &str = "Where are you starting?";
const STEP_TITLE: &str = "round/parts.slint#StepHead/1";
const SAME: &str =
    "The picture is the same before and after: the change does not show with the sample data.";
const NO_NOW: &str = "No picture: Studio could not draw this screen.";
const EMPTY: &str = "No picture: this screen is empty in Studio.";
const NO_BEFORE: &str = "No picture from before: Studio could not run the wallet as it was.";
const FOLDER: &str = "No picture: it would show a folder of this computer.";

/// An edit, without the drawing check: these rows are about the page.
#[track_caller]
fn quiet(root: &Path, args: &[&str]) -> String {
    let o = common::studio()
        .arg("--project")
        .arg(root)
        .args(args)
        .env("STUDIO_NOT_DRAWN", "1")
        .env("STUDIO_NO_RUST_CHECK", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {o:?}");
    String::from_utf8(o.stdout).unwrap()
}

/// The id of the words `words`, as `find` gives it.
/// The line of an old page that is empty in Studio.
const NOTE: &str = "Receive, with its hand-out refusals and their ways out, is built in plan U2.";

fn id_of(root: &Path, words: &str) -> String {
    let said = quiet(root, &["find", words]);
    let mut lines = said.lines().skip_while(|l| *l != words).skip(1);
    lines
        .by_ref()
        .map(str::trim)
        .find(|l| l.starts_with("crates/"))
        .unwrap_or_else(|| panic!("no “{words}”: {said}"))
        .to_owned()
}

fn reword(root: &Path, was: &str, now: &str) {
    quiet(root, &["text", &id_of(root, was), now]);
}

/// `changed --page`, and the page it wrote.
#[track_caller]
fn page(root: &Path) -> String {
    let (code, said) = by(root, None, &["changed", "--page"]);
    assert_eq!(code, 0, "{said}");
    std::fs::read_to_string(root.join(PAGE)).unwrap_or_else(|e| panic!("{e}: {said}"))
}

/// What stands between the heading `from` and the next heading of its level
/// (or the end of the page).
#[track_caller]
fn under<'a>(page: &'a str, from: &str) -> &'a str {
    let at = page
        .find(from)
        .unwrap_or_else(|| panic!("no {from} on the page"));
    let rest = &page[at + from.len()..];
    let level = &from[..3];
    let end = [level, "<h2>", "<footer>"]
        .iter()
        .filter_map(|h| rest.find(h))
        .min()
        .unwrap_or(rest.len());
    &rest[..end]
}

/// Each picture: its alternative text and its base64 data.
fn pictures(html: &str) -> Vec<(&str, &str)> {
    html.split("<img alt=\"")
        .skip(1)
        .map(|s| {
            let (alt, rest) = s.split_once("\" src=\"data:image/png;base64,").unwrap();
            (alt, rest.split_once('"').unwrap().0)
        })
        .collect()
}

/// Width and height of a PNG given as base64: bytes 16 to 23.
fn size(data: &str) -> (u32, u32) {
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0u32, 0);
    for c in data.bytes().take(32) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        held = (held << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    let n = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    (n(16), n(20))
}

#[test]
fn a_change_on_many_screens_has_one_pair() {
    let r = real();
    quiet(
        &r.root,
        &["style", STEP_TITLE, "--color", "Theme.ice", "--everywhere"],
    );
    let page = page(&r.root);
    assert_eq!(page.matches("<h2>").count(), 1, "one part");
    let many = under(&page, "<h2>Shown on many screens</h2>");
    let pics = pictures(many);
    assert_eq!(pics.len(), 2, "one pair");
    assert_eq!(pictures(&page).len(), 2);
    assert_ne!(pics[0].1, pics[1].1, "before and now are the same picture");
    assert!(many.contains("Shows on 14 screens. The picture is of "));
    let others = many
        .split_once("<details><summary>The other 13 screens</summary>")
        .unwrap()
        .1
        .split_once("</details>")
        .unwrap()
        .0;
    assert_eq!(others.matches("<li>").count(), 13, "{others}");
    assert_eq!(
        page.matches("Look of text showing its title: colour was ")
            .count(),
        1
    );
    assert!(page.contains(", now Ice"));
    assert!(page.contains("<p>1 change on 14 screens, 0 open wishes, 0 reasons to confirm.</p>"));
}

#[test]
fn the_page_stands_alone() {
    let r = real();
    quiet(
        &r.root,
        &["style", STEP_TITLE, "--color", "Theme.ice", "--everywhere"],
    );
    reword(&r.root, ASKS, "Where to?");
    quiet(&r.root, &["new-screen", "My page"]);
    let html = page(&r.root);
    // One file, put in place.
    let folder: Vec<String> = std::fs::read_dir(r.root.join("studio-exports/what-i-changed"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(folder, ["what-i-changed.html"]);
    // Nothing from anywhere else.
    assert!(html.contains("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">"));
    for gone in ["http:", "https:", "<script", "<link", "url(", "@import"] {
        assert!(!html.contains(gone), "{gone} is on the page");
    }
    assert_eq!(
        html.matches("src=").count(),
        html.matches("src=\"data:").count()
    );
    // The order of the page (6.2).
    let base = output(&r.root, &["rev-parse", "refs/studio-base/studio-drawn"]);
    let compared = format!(
        "Compared with the wallet this project started from ({}). Not tried in a build yet.</p>",
        &base[..12]
    );
    let order = [
        "<h1>What I changed in “studio-drawn”</h1>",
        "<p>Made on 20",
        compared.as_str(),
        "<p>3 changes on 16 screens, 0 open wishes, 0 reasons to confirm.</p>",
        "<h2>Shown on many screens</h2>",
        "<h2>Start</h2>",
        "<h2>Your screens</h2>",
        "<h3>My page</h3>",
        "<p>Made with Refugium Studio. All pictures show made-up sample data.</p>",
    ];
    let mut at = 0;
    for want in order {
        at += html[at..]
            .find(want)
            .unwrap_or_else(|| panic!("no {want} in its place"));
    }
    assert_eq!(html.matches("<h2>").count(), 3, "an empty part is there");
    // The words, the numbers and the pictures.
    let start = under(&html, "<h2>Start</h2>");
    assert!(start.contains(&format!(
        "<li value=\"2\">Words: “{ASKS}” now reads “Where to?”"
    )));
    assert!(!start.contains("not in the picture"), "{}", start.len());
    let alts: Vec<&str> = pictures(start).iter().map(|p| p.0).collect();
    assert_eq!(alts, ["Before: as the wallet has it: Start", "Now: Start"]);
    let new = under(&html, "<h3>My page</h3>");
    assert!(new.contains("New screen"));
    assert_eq!(
        pictures(new).iter().map(|p| p.0).collect::<Vec<_>>(),
        ["Now: My page"]
    );
    assert_eq!(html.matches("<img ").count(), pictures(&html).len());
    for (alt, data) in pictures(&html) {
        let (w, h) = size(data);
        assert_eq!(w, 1240, "{alt}");
        assert!((640..=2400).contains(&h), "{alt}: {h}");
    }
    // Narrow and on paper.
    for want in [
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
        "max-width:100%",
        "@media print",
    ] {
        assert!(html.contains(want), "no {want}");
    }
    // Over 20 pairs, every picture at half size.
    // The shared look, Start, My page and these: 20 pairs.
    for n in 1..=17 {
        quiet(&r.root, &["new-screen", &format!("Page {n}")]);
    }
    let html = page(&r.root);
    assert!(
        pictures(&html).iter().all(|p| size(p.1).0 == 1240),
        "20 pairs"
    );
    quiet(&r.root, &["new-screen", "Page 18"]);
    let html = page(&r.root);
    for (alt, data) in pictures(&html) {
        assert_eq!(size(data).0, 620, "{alt}");
    }
}

#[test]
fn the_first_design_that_differs_is_shown() {
    let r = real();
    // Said only in the Cards design.
    let was = "Each row is a refuge. Follow its wallets through time.";
    // A funds screen: the words ask for a reason.
    let id = id_of(&r.root, was);
    quiet(
        &r.root,
        &["text", &id, "Each row is one refuge.", "--override", "why"],
    );
    let html = page(&r.root);
    assert!(
        html.contains("Dashboard design in the picture: Cards."),
        "not Cards"
    );
    assert!(!html.contains("Also changed in:"));
    let pics = pictures(&html);
    assert_eq!(pics.len(), 2);
    assert_ne!(pics[0].1, pics[1].1);
}

#[test]
fn a_screen_that_cannot_be_drawn_is_said() {
    // A project with no app: nothing can be drawn, and nothing run as it was.
    let p = common::project("p13-noapp");
    reword(p.root(), ASKS, "Where to?");
    let html = page(p.root());
    let start = under(&html, "<h2>Start</h2>");
    for want in [NO_NOW, NO_BEFORE, "now reads “Where to?”"] {
        assert!(start.contains(want), "no {want}: {start}");
    }
    assert!(!html.contains("<img "));
    assert!(!html.contains(".log"), "a log path is on the page");

    let r = real();
    // A part the sample data never shows: the same picture, and no frame.
    quiet(
        &r.root,
        &[
            "style",
            "start.slint#StartScreen/0.0.0.0.0.1.4",
            "--color",
            "Theme.ice",
            "--override",
            "why",
        ],
    );
    quiet(
        &r.root,
        &[
            "text",
            &id_of(&r.root, NOTE),
            "Take money",
            "--override",
            "why",
        ],
    );
    let html = page(&r.root);
    let start = under(&html, "<h2>Start</h2>");
    assert!(start.contains(SAME), "{SAME}");
    assert!(start.contains("not in the picture"));
    assert_eq!(pictures(start).len(), 1);
    assert!(under(&html, "<h2>Receive (old page)</h2>").contains(EMPTY));
    // Words with a folder of this computer in them.
    let folder = format!("See {}/notes", r.root.display());
    reword(&r.root, ASKS, &folder);
    let html = page(&r.root);
    let start = under(&html, "<h2>Start</h2>");
    assert!(start.contains(FOLDER), "{FOLDER}");
    assert_eq!(pictures(start).len(), 1, "the picture from before is there");
    assert!(!html.contains(r.root.to_str().unwrap()));
    // The wallet as it was does not build: every before says so.
    let main = r.root.join("studio/app/src/main.rs");
    let good = std::fs::read_to_string(&main).unwrap();
    std::fs::write(&main, format!("{good}\nfn broken( {{\n")).unwrap();
    git(
        &r.root,
        &["commit", "-qm", "broken", "--", "studio/app/src/main.rs"],
    );
    git(
        &r.root,
        &["update-ref", "refs/studio-base/studio-drawn", "HEAD"],
    );
    std::fs::write(&main, good).unwrap();
    reword(&r.root, &folder, "Where to?");
    let html = page(&r.root);
    let start = under(&html, "<h2>Start</h2>");
    assert!(start.contains(NO_BEFORE), "{NO_BEFORE}");
    assert_eq!(pictures(start)[0].0, "Now: Start");
}

/// The picture of `a_wish_lives_as_the_table_says`: each screen with an open
/// wish has one, framing the parts by their numbers.
#[test]
fn a_wish_lives_as_the_table_says_with_its_picture() {
    let r = real();
    let asks = "start.slint#StartScreen/0.0.0.0.0.0.2";
    quiet(&r.root, &["wish", asks, "a green button"]);
    quiet(&r.root, &["wish", "start", "a calmer screen"]);
    quiet(&r.root, &["wish", STEP_TITLE, "closed already"]);
    quiet(&r.root, &["wish-done", "w-3"]);
    let html = page(&r.root);
    let wishes = under(&html, "<h2>Wishes</h2>");
    let pics = pictures(wishes);
    assert_eq!(pics.len(), 1, "one picture of the one screen");
    assert_eq!(pics[0].0, "Now: Start");
    assert!(size(pics[0].1).0 > 0);
    assert_eq!(wishes.matches("<p>1. Start, ").count(), 1, "{}", html.len());
    assert_eq!(wishes.matches("<p>2. Start: a calmer screen").count(), 1);
    assert!(!wishes.contains("not in the picture"));
}

/// Each copy of a screen has the wallet's screen as before, and so has the
/// screen itself when it is changed too.
#[test]
fn a_screen_and_its_copies_each_have_a_picture_from_before() {
    let r = real();
    reword(&r.root, ASKS, "Where to?");
    quiet(&r.root, &["copy-screen", "start", "One"]);
    quiet(&r.root, &["copy-screen", "start", "Two"]);
    let html = page(&r.root);
    assert!(!html.contains(NO_BEFORE), "{NO_BEFORE}");
    let before = |from: &str| {
        let pics = pictures(under(&html, from));
        assert_eq!(pics.len(), 2, "{from}");
        assert!(pics[0].0.starts_with("Before: "), "{from}");
        pics[0].1.to_owned()
    };
    let (one, two) = (before("<h3>One</h3>"), before("<h3>Two</h3>"));
    assert!(one == two, "two pictures of one screen");
    // The number on the wallet's screen is that of its own change.
    assert!(before("<h2>Start</h2>") != one, "a frame of another screen");
}
