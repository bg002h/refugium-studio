//! Studio: hand it over (the spec 9). The projects here
//! have no Studio app and no display: pictures are missing, which stops nothing.
use serde_json::{Value, json};

use super::*;

const ABANDON: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const T78: &str = "There is nothing to hand over yet: nothing is changed and nothing is asked for.";

/// Code and both streams of `mr-studio`, with `env` set.
fn at(p: &Project, env: &[(&str, &str)], args: &[&str]) -> (i32, String) {
    let o = mr_command(p.root(), false, args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let said = [o.stdout, o.stderr].concat();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(said).unwrap().trim_end().to_owned(),
    )
}

/// The same as a person at a terminal.
fn pat(p: &Project, args: &[&str]) -> String {
    let (code, said) = at(
        p,
        &[("STUDIO_TERMINAL", "1")],
        &[args, &["--person", "Pat"]].concat(),
    );
    assert_eq!(code, 0, "{args:?}: {said}");
    said
}

/// An agent's edit of a funds text, with a reason.
fn agent_edit(p: &Project, words: &str) {
    let id = slint_words(p, SEND, false).0;
    ran(
        p,
        &["text", &id, words, "--override", "why", "--agent", "Bot"],
    );
}

/// The export folders there are.
fn folders(p: &Project) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(p.path("studio-exports"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "core" && n != "what-i-changed")
        .collect();
    out.sort();
    out
}

/// `hand-over` stops with `code` and says `want`, and makes no folder.
fn stops(p: &Project, code: i32, want: &str) {
    let before = folders(p);
    assert_eq!(at(p, &[], &["hand-over"]), (code, want.to_owned()));
    assert_eq!(folders(p), before, "{want}: a folder was made");
}

fn to_confirm(p: &Project) -> Vec<Value> {
    serde_json::from_str(&ran(p, &["reasons", "to-confirm", "--json"])).unwrap()
}

/// A line of the shell, run as printed, as a person at a terminal.
fn typed(p: &Project, line: &str) -> (i32, String) {
    let whole = mr_command(p.root(), false, &[]);
    let mut c = std::process::Command::new("sh");
    c.args(["-c", line]);
    for (k, v) in whole.get_envs() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    let o = c.env("STUDIO_TERMINAL", "1").output().unwrap();
    let said = [o.stdout, o.stderr].concat();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(said).unwrap(),
    )
}

/// T-75 for the reasons `waiting`, newest first.
fn t75(p: &Project, waiting: &[(&Value, &str)]) -> String {
    let mut s = format!(
        "Not handed over: {} by an agent, or by somebody Studio does not know, {} not confirmed yet.\n",
        match waiting.len() {
            1 => "1 reason".to_owned(),
            n => format!("{n} reasons"),
        },
        if waiting.len() == 1 { "is" } else { "are" }
    );
    for (r, who) in waiting {
        s += &format!(
            "{}  {}: {} ({who})\n",
            field(r, "id"),
            field(r, "edit"),
            field(r, "reason")
        );
    }
    s + &format!(
        "A person confirms them in Studio's window, under Reasons (Ctrl+7), or in a terminal, here the first: {} confirm-reason {} --person \"NAME\"\nWith --same it also confirms the reasons with the same words on the same kind of change.",
        cmd_of(p),
        field(waiting[0].0, "id")
    )
}

const UNKNOWN: &str = "not known, counts as an agent";

/// Where the command looks for builds of this project.
fn builds_of(p: &Project) -> PathBuf {
    let n = p.root().file_name().unwrap().to_string_lossy().into_owned();
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{n}/builds"))
}

#[test]
fn hand_over_stops_and_names_each_reason() {
    let p = s7_project("p17-stops");
    // 1. What an export refuses.
    let name = "An export's name needs a letter or a digit from a to z or 0 to 9.";
    assert_eq!(at(&p, &[], &["hand-over", "..."]), (1, name.to_owned()));
    // 2. Nothing to hand over.
    stops(&p, 1, T78);
    // 4 comes before 5: a change without a reason, and a reason to confirm.
    agent_edit(&p, "Send it now");
    hand(&p, SAVE_LOAD, "// by hand\n");
    let decide = |n: usize, lines: &str| {
        format!(
            "Not handed over: {changes} first.\n{lines}\nDecide them in Studio's window, under Review. In a terminal, to keep a change that is not in the core: {c} confirm PATH --override \"WHY\"\nTo put a file back as the wallet has it: {c} revert-path PATH",
            changes = match n {
                1 => "1 change needs a decision".to_owned(),
                n => format!("{n} changes need a decision"),
            },
            c = cmd_of(&p)
        )
    };
    let warned = format!("Needs a reason: {SAVE_LOAD} is Warned and was changed without one.");
    stops(&p, 3, &decide(1, &warned));
    // About the core: exit 2.
    hand(&p, CORE_FILE, "// by hand\n");
    let core = format!(
        "Changed outside Studio, in the core: {CORE_FILE}. Studio never changes the core; take the change back (revert-path)."
    );
    let (code, said) = at(&p, &[], &["hand-over"]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains(&core) && said.contains(&warned), "{said}");
    assert!(folders(&p).is_empty(), "a folder was made");
    let printed = format!("{} revert-path {CORE_FILE}", cmd_of(&p));
    assert_eq!(typed(&p, &printed).0, 0);
    let printed = format!("{} confirm {SAVE_LOAD} --override mine", cmd_of(&p));
    assert_eq!(typed(&p, &printed).0, 0);
    // A build stays allowed with reasons to confirm, and its report shows them.
    ran(&p, &["save", "b1"]);
    let (code, said) = cli(&p, &["build", "b1"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(s7_report(&p, "b1").contains("to confirm"));
    // A secret stops it, after the reasons to confirm.
    ran(&p, &["wish", "round-send", "a green button"]);
    let wishes = p.read(".studio/wishes.json").unwrap();
    let file = p.path(".studio/wishes.json");
    std::fs::write(&file, wishes.replace("a green button", ABANDON)).unwrap();
    // 5. Each reason is named, newest first.
    let w = to_confirm(&p);
    assert_eq!(w.len(), 2, "{w:?}");
    let want = t75(&p, &[(&w[0], UNKNOWN), (&w[1], "Bot (agent)")]);
    stops(&p, 3, &want);
    // Built as it is now; a confirmation leaves the build line as it was.
    fake_build(&p, &builds_of(&p), "v1");
    let tested = ran(&p, &["tested"]);
    assert!(tested.starts_with("Tried in the build of "), "{tested}");
    let first = format!(
        "{} confirm-reason {} --person \"Pat\"",
        cmd_of(&p),
        field(&w[0], "id")
    );
    let (code, said) = typed(&p, &first);
    assert_eq!(code, 0, "{said}");
    assert_eq!(ran(&p, &["tested"]), tested);
    // Exactly one is left: the line says so in the singular.
    stops(&p, 3, &t75(&p, &[(&w[1], "Bot (agent)")]));
    pat(&p, &["confirm-reason", field(&w[1], "id")]);
    // 6. The secret.
    stops(
        &p,
        1,
        "Not written: the wish w-1 holds what looks like a secret key or seed words. Take it out, then try again. The old words stay in this project's history and saved versions on this machine and are never in the hand-over.",
    );
    std::fs::write(&file, &wishes).unwrap();
    let (code, said) = at(&p, &[], &["hand-over"]);
    assert_eq!(code, 0, "{said}");
    let made = p.path("studio-exports").join(&folders(&p)[0]);
    let done = format!(
        "The hand-over is ready to send: {}\nRead hand-over.md first.",
        made.display()
    );
    assert!(said.starts_with(&done), "{said}");
    // A change while it is made: once more, then not at all (6.5).
    let before = folders(&p);
    let mut told: Vec<String> = vec![];
    let moved = studio_engine::handover::make(
        &p,
        "moved",
        &mut |s| s.iter().map(|_| Err("none".to_owned())).collect(),
        &mut |t| {
            told.push(t.to_owned());
            // Nothing that stops it by itself.
            ran(&p, &["wish", "round-send", &format!("wish {}", told.len())]);
        },
    );
    assert_eq!(
        moved.unwrap_err().0,
        "The project changed while this was being made. Nothing was written. Try again."
    );
    let working = ["Getting the wallet as it was ready.", "Taking picture "];
    assert!(
        told.iter()
            .all(|t| working.iter().any(|w| t.starts_with(w))),
        "{told:?}"
    );
    assert_eq!(folders(&p), before);
    // 3. The zone check, when it cannot run and when it fails.
    let q = s7_base_script(&p, Some("echo boom >&2\nexit 2\n"));
    stops(
        &q,
        1,
        "Not handed over: the zone check could not run (boom).\nMend what this names, then try again.",
    );
    let q = s7_base_script(
        &q,
        Some("echo 'CORE a: changed'\necho 'zone check: FAIL (1 problems)'\nexit 1\n"),
    );
    stops(
        &q,
        1,
        &format!(
            "Not handed over: the zone check failed.\nCORE a: changed\nTo put a file in the core back as the wallet has it: {} revert-path PATH",
            cmd_of(&q)
        ),
    );
}

/// The part of `md` under the heading `name`.
fn under<'a>(md: &'a str, name: &str) -> &'a str {
    let start = format!("\n## {name}\n");
    let from = md.find(&start).unwrap_or_else(|| panic!("no {name}: {md}")) + start.len();
    let to = md[from..].find("\n## ").map_or(md.len(), |n| from + n);
    &md[from..to]
}

const HEADINGS: [&str; 10] = [
    "What is in this folder",
    "Changes",
    "What needs code",
    "Work orders",
    "Wishes",
    "Notes from the designer",
    "Reasons an agent wrote, not looked at a second time",
    "Reasons an agent wrote, looked at a second time",
    "Reasons people gave",
    "Core work orders",
];

#[test]
fn hand_over_makes_one_folder() {
    let p = s7_project("p17-folder");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    ran(&p, &["copy-screen", "round-send", "Send three"]);
    // A change of the second copy alone: a button with no code behind it.
    let t = Tree::load(&p).unwrap();
    let added = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == "yours/send-three.slint" && t.elems[e].parent.is_some())
        .map(|e| t.address(e))
        .any(|part| yours::add_piece(&p, &part, "button", Place::After).is_ok());
    assert!(added, "no place for a button");
    ran(&p, &["wish", "your-send-three", "a green button"]);
    agent_edit(&p, "Send it now");
    hand(&p, SAVE_LOAD, "// by hand\n");
    ran(
        &p,
        &["confirm", SAVE_LOAD, "--override", "mine", "--agent", "Bot"],
    );
    let w = to_confirm(&p);
    let (second, first) = (field(&w[0], "id"), field(&w[1], "id"));
    pat(&p, &["confirm-reason", first]);
    pat(&p, &["confirm-reason", second]);
    pat(&p, &["look-again", second]);
    // A reason confirmed with others says so.
    let mut all = records(&p);
    all.push(
        json!({"id": "o-90", "path": "crates/x.rs", "kind": "hand", "address": "",
        "edit": "Edit 90", "reason": "grouped", "via": "cli", "at": "2029-01-01T00:00:00Z",
        "after": "", "act": "o-90", "log": [
            {"what": "given", "kind": "agent", "name": "Bot", "how": "said", "via": "cli",
             "at": "2029-01-01T00:00:00Z", "reason": "grouped", "with": 0},
            {"what": "confirmed", "kind": "person", "name": "Pat", "how": "said", "via": "cli",
             "at": "2029-01-01T00:00:00Z", "reason": "grouped", "with": 1}]}),
    );
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string_pretty(&all).unwrap(),
    )
    .unwrap();

    // The default name, and today's date; a second one is numbered.
    let (code, said) = at(&p, &[], &["hand-over"]);
    assert_eq!(code, 0, "{said}");
    let name = format!("{}-hand-over", studio_engine::export::today());
    // A picture that is missing stops nothing and is named.
    assert!(said.contains("\n  No picture: "), "{said}");
    assert_eq!(folders(&p), std::slice::from_ref(&name));
    let dir = p.path("studio-exports").join(&name);
    let done = format!(
        "The hand-over is ready to send: {}\nRead hand-over.md first.",
        dir.display()
    );
    assert!(said.starts_with(&done), "{said}");
    assert_eq!(at(&p, &[], &["hand-over"]).0, 0);
    assert_eq!(folders(&p), [name.clone(), format!("{name}-2")]);

    let read =
        |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
    let md = read("hand-over.md");
    for h in HEADINGS {
        under(&md, h);
    }
    assert!(md.contains("Not tried in a build yet"), "{md}");
    assert!(md.contains("zone check: PASS ("), "{md}");
    assert!(under(&md, "Wishes").contains("a green button"), "{md}");
    let once = under(&md, "Reasons an agent wrote, not looked at a second time");
    let twice = under(&md, "Reasons an agent wrote, looked at a second time");
    let has = |part: &str, id: &str| part.contains(&format!("- {id}  "));
    assert!(has(once, first) && !has(once, second), "{md}");
    assert!(has(twice, second) && !has(twice, first), "{md}");
    assert!(once.contains("by Bot (agent)"), "the origin: {md}");
    let others = "together with 1 others with the same words";
    assert!(once.contains(others), "{md}");
    let page = read("what-i-changed.html");
    assert!(page.contains(others), "{page}");
    let json: Vec<Value> = serde_json::from_str(&read("reasons.json")).unwrap();
    assert_eq!(json.len(), 3, "{json:?}");
    assert!(read("todo.md").contains("Send three: Button “Button”"));
    let order = read("work-order-your-send-three.md");
    assert!(order.contains("# Work order: "), "{order}");
    assert!(
        !dir.join("work-order-your-send-two.md").exists(),
        "left as made"
    );
    assert!(dir.join("pictures").is_dir());
    // The program by its file name, and no path of this machine.
    let home = std::env::var("HOME").unwrap();
    for f in [
        "hand-over.md",
        "todo.md",
        "work-order-your-send-three.md",
        "reasons.json",
    ] {
        let text = read(f);
        assert!(
            !text.contains(&p.root().display().to_string()),
            "{f}: {text}"
        );
        assert!(!text.contains(&home), "{f}: {text}");
    }
    // The build report says it too.
    let (code, said) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{said}");
    assert!(s7_report(&p, "v1").contains(others));
}

#[test]
fn old_exports_stop_too() {
    let p = s7_project("p17-old");
    ran(&p, &["copy-screen", "round-send", "Send two"]);
    let last = format!(
        "This is one part. For the whole design in one folder, run: {} hand-over",
        cmd_of(&p)
    );
    let commands: [&[&str]; 2] = [&["todo"], &["work-order", "your-send-two"]];
    for args in commands {
        let said = ran(&p, args);
        assert_eq!(
            said.trim_end().lines().last(),
            Some(last.as_str()),
            "{said}"
        );
    }
    let before = folders(&p);
    agent_edit(&p, "Send it now");
    let w = to_confirm(&p);
    let want = t75(&p, &[(&w[0], "Bot (agent)")]);
    for args in commands {
        assert_eq!(at(&p, &[], args), (3, want.clone()), "{args:?}");
    }
    assert_eq!(folders(&p), before, "a folder was made");
}

/// What the engine says in this test, with the name of the command's program.
fn as_printed(said: &str) -> String {
    said.replace("/debug/deps/mr-studio'", "/debug/mr-studio'")
}

/// What can still be asked about is looked at on the state that is handed over,
/// not once before: a reason given while the pictures are taken stops it.
#[test]
fn hand_over_stops_for_a_reason_given_while_it_is_made() {
    let p = s7_project("p17-meanwhile");
    ran(&p, &["wish", "round-send", "a green button"]);
    agent_edit(&p, "Send it now");
    pat(&p, &["confirm-reason", field(&to_confirm(&p)[0], "id")]);
    let mut given = false;
    let made = studio_engine::handover::make(
        &p,
        "meanwhile",
        &mut |s| s.iter().map(|_| Err("none".to_owned())).collect(),
        &mut |_| {
            if !given {
                given = true;
                agent_edit(&p, "Send it at once");
            }
        },
    );
    assert!(given, "nothing was said while it was made");
    let w = to_confirm(&p);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(
        as_printed(&made.expect_err("handed over with a reason to confirm").0),
        t75(&p, &[(&w[0], "Bot (agent)")])
    );
    assert!(folders(&p).is_empty(), "{:?}", folders(&p));
}

/// A copy of a screen with a button that has no code behind it.
fn with_a_button(p: &Project) {
    ran(p, &["copy-screen", "round-send", "Send two"]);
    let t = Tree::load(p).unwrap();
    let added = (0..t.elems.len())
        .filter(|&e| t.elems[e].file == "yours/send-two.slint" && t.elems[e].parent.is_some())
        .map(|e| t.address(e))
        .any(|part| yours::add_piece(p, &part, "button", Place::After).is_ok());
    assert!(added, "no place for a button");
}

/// No folder is filled with a reason to confirm, also one that came and went
/// while it was filled, which leaves the project as it was.
#[test]
fn hand_over_is_filled_with_no_reason_to_confirm() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let p = s7_project("p17-came");
    with_a_button(&p);
    agent_edit(&p, "Send it now");
    let file = p.path(".studio/overrides.json");
    let waiting = std::fs::read(&file).unwrap();
    pat(&p, &["confirm-reason", field(&to_confirm(&p)[0], "id")]);
    let confirmed = std::fs::read(&file).unwrap();
    let over = AtomicBool::new(false);
    let written = p.path("studio-exports/.hand-over.new/reasons.json");
    let made = std::thread::scope(|s| {
        // Back as it was as soon as the reasons are written.
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if written.exists() {
                    return std::fs::write(&file, &confirmed).unwrap();
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        let made = studio_engine::handover::make(
            &p,
            "came",
            &mut |s| {
                std::fs::write(&file, &waiting).unwrap();
                s.iter().map(|_| Err("none".to_owned())).collect()
            },
            &mut |_| {},
        );
        over.store(true, Ordering::Relaxed);
        made
    });
    assert_eq!(
        as_printed(&made.expect_err("handed over with a reason to confirm").0),
        t75(&p, &[(&to_confirm(&p)[0], "Bot (agent)")])
    );
    assert!(folders(&p).is_empty(), "{:?}", folders(&p));
}

/// A folder that cannot be given its name is not left half named.
#[test]
fn hand_over_leaves_nothing_when_it_cannot_be_named() {
    let p = s7_project("p17-long");
    ran(&p, &["wish", "round-send", "a green button"]);
    let (code, said) = at(&p, &[], &["hand-over", &"a".repeat(300)]);
    assert_eq!(code, 1, "{said}");
    // The line before it says which picture was being taken.
    assert_eq!(said.lines().last(), Some(T92), "{said}");
    assert!(folders(&p).is_empty(), "{:?}", folders(&p));
}

const T92: &str = "A file could not be read or written: the name is too long. Use a shorter name.";
const T93: &str =
    "A file could not be read or written: the disk is full. Free some space, then try again.";

/// What the system refuses for a name too long or a full disk says what to do;
/// any other failure is told as the system tells it.
#[cfg(target_os = "linux")]
#[test]
fn a_write_that_cannot_be_done_says_what_to_do() {
    let said = |n: i32| studio_engine::StudioError::from(std::io::Error::from_raw_os_error(n)).0;
    // ENAMETOOLONG, ENOSPC, EDQUOT, EACCES.
    assert_eq!(said(36), T92);
    assert_eq!(said(28), T93);
    assert_eq!(said(122), T93);
    let other = said(13);
    assert!(
        other.ends_with("Permission denied (os error 13)"),
        "{other}"
    );
    // An old export goes the same way.
    let p = s7_project("p18-long");
    let (code, said) = at(&p, &[], &["todo", &"a".repeat(300)]);
    assert_eq!((code, said.lines().last()), (1, Some(T92)), "{said}");
}

/// The app, as far as an export asks it: it shows any screen, takes a picture
/// and says that the screen shows `words`.
fn picture_app(at: &Path, words: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut texts = vec![json!({"text": words, "at": []})];
    texts.retain(|_| !words.is_empty());
    let seen = json!({"ev": "seen", "shown": [], "texts": texts});
    let script = format!(
        r#"#!/bin/sh
echo '{{"ev":"ready"}}'
while read -r l; do
  case $l in
  *'"cmd":"go"'*)
    route=$(printf '%s' "$l" | sed 's/.*"route":"\([^"]*\)".*/\1/')
    printf '{{"ev":"shown","route":"%s"}}\n' "$route" ;;
  *'"cmd":"shot"'*)
    out=$(printf '%s' "$l" | sed 's/.*"out":"\([^"]*\)".*/\1/')
    echo picture > "$out"
    echo '{{"ev":"shot"}}' ;;
  *'"cmd":"seen"'*) echo '{seen}' ;;
  *'"cmd":"quit"'*) exit 0 ;;
  esac
done
"#
    );
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, script).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// the spec 6.3 and 9.1: a picture that would show a folder of this computer is
/// left out of the hand-over as it is left out of the page.
#[test]
fn hand_over_pictures_show_no_folder_of_this_computer() {
    let p = s7_project("p17-pictures");
    ran(&p, &["new-screen", "Mine"]);
    let title = by_words(&p, "yours/mine.slint", "Mine");
    yours::add_piece(&p, &title, "button", Place::After).unwrap();
    let run = studio_engine::projects::run_dir(&p);
    let handed = |words: &str| {
        picture_app(&run.join("mr-studio-app"), words);
        let before = folders(&p);
        let (code, said) = at(&p, &[("DISPLAY", ":999")], &["hand-over"]);
        assert_eq!(code, 0, "{said}");
        let new = folders(&p).into_iter().find(|f| !before.contains(f));
        let dir = p.path("studio-exports").join(new.unwrap());
        let pictures = std::fs::read_dir(dir.join("pictures")).unwrap().count();
        let todo = std::fs::read_to_string(dir.join("todo.md")).unwrap();
        (pictures, todo, said)
    };
    let (pictures, todo, said) = handed("Saved in your folder");
    assert!(pictures > 0, "{said}");
    assert!(todo.contains("](pictures/"), "{todo}");
    let left_out = "No picture: it would show a folder of this computer.";
    let (n, todo, said) = handed(&format!("Saved in {}/Refugium", p.root().display()));
    assert_eq!(n, 0, "{said}");
    assert!(todo.contains(left_out), "{todo}");
    assert_eq!(said.matches(left_out).count(), pictures, "{said}");
}

/// The same for a work order's picture of the wallet's own screen, which the
/// wallet's own app draws.
#[test]
fn a_picture_of_the_wallet_shows_no_folder_of_this_computer() {
    let p = s7_project("p17-base-picture");
    let run = studio_engine::projects::run_dir(&p);
    let home = std::env::var("HOME").unwrap();
    let left_out = || Err("No picture: it would show a folder of this computer.".to_owned());
    std::fs::create_dir_all(run.join("wallet/src")).unwrap();
    std::fs::write(run.join("wallet/commit"), p.base().unwrap()).unwrap();
    // SAFETY: each test runs in a process of its own (nextest).
    unsafe { std::env::set_var("DISPLAY", ":999") };
    let shot = Shot {
        id: "start".into(),
        route: "start".into(),
        needs: vec![],
        address: None,
        out: p.root().join("before.png"),
        base: true,
    };
    for (words, want) in [
        ("Saved in your folder".to_owned(), Ok(None)),
        (format!("In {}/a", p.root().display()), left_out()),
        (format!("In {}/a", run.display()), left_out()),
        (format!("In {home}/a"), left_out()),
        // One that names no words at all was drawn anew just then.
        (
            String::new(),
            Err("the app did not say what it shows".to_owned()),
        ),
    ] {
        picture_app(&run.join("wallet/mr-studio-app"), &words);
        let got = studio_engine::shots::take(&p, std::slice::from_ref(&shot));
        assert_eq!(got, [want], "{words}");
    }
}

/// Nothing outside the project is read into the folder: a core work order that
/// is a link stops it, and a name that a dangling link has is taken.
#[test]
fn hand_over_reads_no_core_order_through_a_link() {
    let p = s7_project("p17-order-link");
    ran(&p, &["wish", "round-send", "a green button"]);
    let away = builds_of(&p).with_file_name("away");
    std::fs::create_dir_all(&away).unwrap();
    std::fs::write(
        away.join("core-order.md"),
        "# Core work order 777\n\nAsked in Studio: x\nElsewhere\n",
    )
    .unwrap();
    std::fs::create_dir_all(p.path("studio-exports/core")).unwrap();
    let link = p.path("studio-exports/core/2026-01-01-777");
    std::os::unix::fs::symlink(&away, &link).unwrap();
    stops(
        &p,
        1,
        "Nothing was changed: studio-exports/core/2026-01-01-777 is a link to another place, and Studio does not write through it. Put the folder itself there, then try again.",
    );
    // The page alone reads none either.
    let (code, said) = at(&p, &[], &["changed", "--page"]);
    assert_eq!(code, 1, "{said}");
    assert!(
        said.contains("studio-exports/core/2026-01-01-777 is a link to another place"),
        "{said}"
    );
    assert!(!p.path("studio-exports/what-i-changed").exists());
    std::fs::remove_file(&link).unwrap();
    let name = format!("{}-hand-over", studio_engine::export::today());
    let taken = p.path("studio-exports").join(&name);
    std::os::unix::fs::symlink("/nowhere", &taken).unwrap();
    let (code, said) = at(&p, &[], &["hand-over"]);
    assert_eq!(code, 0, "{said}");
    assert!(p.path("studio-exports").join(format!("{name}-2")).is_dir());
}

/// What is read into the folder is what was looked at: a core work order that
/// becomes a link, or is added, while the hand-over is made.
#[test]
fn hand_over_reads_only_the_core_orders_it_checked() {
    let p = s7_project("p17-order-late");
    ran(&p, &["wish", "round-send", "a green button"]);
    let order = |dir: &Path, n: u32, words: &str| {
        std::fs::create_dir_all(dir).unwrap();
        let text = format!("# Core work order {n}\n\nAsked in Studio: x\n{words}\n");
        std::fs::write(dir.join("core-order.md"), text).unwrap();
    };
    let core = p.path("studio-exports/core");
    let real = core.join("2026-01-01-001");
    let away = builds_of(&p).with_file_name("away-late");
    order(&away, 1, "Elsewhere");
    let make = |say: &mut dyn FnMut(&str)| {
        let mut shoot =
            |s: &[studio_engine::export::Shot]| s.iter().map(|_| Err("none".to_owned())).collect();
        studio_engine::handover::make(&p, "late", &mut shoot, say)
    };
    // The folder, then the file in it, becomes a link.
    let linked = [
        (
            &real,
            "studio-exports/core/2026-01-01-001",
            "the folder itself",
            away.clone(),
        ),
        (
            &real.join("core-order.md"),
            "studio-exports/core/2026-01-01-001/core-order.md",
            "a plain file",
            away.join("core-order.md"),
        ),
    ];
    for (at, name, put, to) in linked {
        order(&real, 1, "Inside");
        let made = make(&mut |_| {
            if at.is_symlink() {
                return;
            }
            if at.is_dir() {
                std::fs::remove_dir_all(at).unwrap();
            } else {
                std::fs::remove_file(at).unwrap();
            }
            std::os::unix::fs::symlink(&to, at).unwrap();
        });
        assert_eq!(
            made.expect_err(name).0,
            format!(
                "Nothing was changed: {name} is a link to another place, and Studio does not write through it. Put {put} there, then try again."
            )
        );
        assert!(folders(&p).is_empty(), "{:?}", folders(&p));
        std::fs::remove_file(at).unwrap();
    }
    order(&real, 1, "Inside");
    // One added each time: it never holds still.
    let mut n = 1;
    let made = make(&mut |_| {
        n += 1;
        order(&core.join(format!("2026-01-02-{n}")), n, "New");
    });
    assert_eq!(
        made.expect_err("made while core orders came").0,
        "The project changed while this was being made. Nothing was written. Try again."
    );
    assert!(folders(&p).is_empty(), "{:?}", folders(&p));
    // One added once: the second go holds it.
    let mut once = true;
    let made = make(&mut |_| {
        if std::mem::take(&mut once) {
            order(&core.join("2026-01-03-900"), 900, "Late");
        }
    })
    .unwrap();
    assert!(made.dir.join("core-order-900.md").is_file());
}

/// Seed words or a card that stand on several lines of a file are left out of
/// the hand-over as they are on one line, and the other lines are kept.
#[test]
fn studio_p1_handover_seed_over_lines() {
    const LEFT_OUT: &str = "[words left out: they look like a secret key or seed words]";
    /// BIP-93's test card.
    const CARD: &str = "ms10testsxxxxxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw";
    let words: Vec<&str> = ABANDON.split(' ').collect();
    let numbered: Vec<String> = (words.iter().enumerate())
        .map(|(n, w)| format!("{}. {w}", n + 1))
        .collect();
    let fours: Vec<String> = (CARD.as_bytes().chunks(4))
        .map(|g| String::from_utf8(g.to_vec()).unwrap())
        .collect();
    let halves = [words[..6].join(" "), words[6..].join(" ")];
    // The kept lines end and begin with words that are not of the list: a word
    // of it beside the phrase takes its line along, as on one line.
    let p = s7_project("p17-over-lines");
    let order = p.path("studio-exports/core/2026-01-01-777/core-order.md");
    std::fs::create_dir_all(order.parent().unwrap()).unwrap();
    let head = "# Core work order 777\n\nAsked in Studio: x\n";
    let kept = format!("{head}Above is kept.\n{LEFT_OUT}\nRemains below.\n");
    let table: [(&str, String, &str); 6] = [
        ("one per line", words.join("\n"), &kept),
        ("numbered", numbered.join("\n"), &kept),
        ("on two lines", halves.join("\r\n"), &kept),
        ("a card in groups", fours.join("\n"), &kept),
        (
            "twice",
            format!("{0}\nRemains below.\nAbove is kept.\n{0}", words.join("\n")),
            "",
        ),
        // A mark nobody sees between the words: where they stand cannot be
        // told, so nothing of the file goes.
        ("unseen marks", words.join("\u{200b}\n"), "whole"),
    ];
    for (what, typed, want) in table {
        std::fs::write(
            &order,
            format!("{head}Above is kept.\n{typed}\nRemains below.\n"),
        )
        .unwrap();
        let before = folders(&p);
        let (code, said) = at(&p, &[], &["hand-over"]);
        assert_eq!(code, 0, "{what}: {said}");
        let new = folders(&p).into_iter().find(|f| !before.contains(f));
        let dir = p.path("studio-exports").join(new.unwrap());
        let got = std::fs::read_to_string(dir.join("core-order-777.md")).unwrap();
        match want {
            "whole" => assert_eq!(got, format!("{LEFT_OUT}\n"), "{what}"),
            "" => assert_eq!(
                got,
                format!(
                    "{head}Above is kept.\n{LEFT_OUT}\nRemains below.\nAbove is kept.\n{LEFT_OUT}\nRemains below.\n"
                ),
                "{what}"
            ),
            want => assert_eq!(got, want, "{what}"),
        }
    }
}

/// The lines of the files in `dir` that hold `what`, each with its file's name.
fn holding(dir: &Path, what: &str) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Ok(s) = std::fs::read_to_string(e.path()) {
            out.extend(
                s.lines()
                    .filter(|l| l.contains(what))
                    .map(|l| format!("{name}: {l}")),
            );
        }
    }
    out.sort();
    out
}

/// A label Studio cut short may hold the first words of a phrase: no file of
/// the hand-over carries them.
#[test]
fn a_label_cut_short_in_a_phrase_is_left_out_of_the_hand_over() {
    const LEGAL: &str =
        "legal winner thank year wave sausage worth useful legal winner thank yellow";
    let p = s7_project("p17-cut-label");
    let s = std::fs::read_to_string(p.path(SEND)).unwrap();
    let old = format!("\"{}\"", slint_words(&p, SEND, false).1);
    assert!(s.contains(&old), "{old}");
    std::fs::write(p.path(SEND), s.replace(&old, &format!("\"{LEGAL}\""))).unwrap();
    pat(&p, &["confirm", SEND, "--override", "by hand"]);
    let id = text_id(&p, LEGAL).id;
    pat(&p, &["text", &id, "Send it now", "--override", "why"]);
    // An order as Studio writes it, its label cut by Studio.
    let dir = p.path("studio-exports/core/001-by-hand");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("core-order.md"),
        format!(
            "# Core work order 001\n\nAsked in Studio: Changed “legal winner thank year wave sausage worth useful legal wi…” to “B”\nFrom “{LEGAL}” to “B”.\n"
        ),
    )
    .unwrap();
    pat(&p, &["hand-over"]);
    let out = p
        .path("studio-exports")
        .join(format!("{}-hand-over", studio_engine::export::today()));
    let got = holding(&out, "legal winner");
    assert!(got.is_empty(), "{}", got.join("\n"));
}
