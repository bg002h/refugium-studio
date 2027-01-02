//! Studio: who gave a reason, confirming it, the second look and
//! identical reasons (the spec 2 and 3).
use serde_json::{Value, json};
use studio_engine::overrides::phrase;

use super::*;

/// The words of T-13.
fn count(n: usize, a: usize, b: usize, c: usize) -> String {
    format!(
        "Reasons by an agent: {n}. To confirm: {a}. Confirmed: {b}, of these not looked at a second time: {c}."
    )
}

const T10: &str = "--person is for a person at a terminal, and an agent or a script started this. Nothing was changed. Say --agent \"NAME\" instead.";
const T5: &str =
    "A name has 1 to 60 characters, a letter or a digit among them, and no @, / or \\.";
const T9: &str = "Say --person or --agent, not both. Nothing was changed.";
const T22: &str = "Only a person can confirm a reason or look at it a second time. Nothing was changed. A person at a terminal adds: --person \"NAME\"";
const T27: &str = "That is the reason already. Nothing was changed.";

/// Code, standard output and standard error of `mr-studio`, with `env` set.
fn at_env(p: &Project, env: &[(&str, &str)], args: &[&str]) -> (i32, String, String) {
    let o = mr_command(p.root(), false, args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

/// By a person named `name`, at a terminal (the debug stand-in).
fn person(p: &Project, name: &str, args: &[&str]) -> (i32, String, String) {
    at_env(
        p,
        &[("STUDIO_TERMINAL", "1")],
        &[args, &["--person", name]].concat(),
    )
}

fn by_person(p: &Project, name: &str, args: &[&str]) -> String {
    let (code, out, err) = person(p, name, args);
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    out
}

fn by_agent(p: &Project, name: &str, args: &[&str]) -> String {
    ran(p, &[args, &["--agent", name]].concat())
}

/// A refusal with exit 1 that writes nothing.
fn refused(p: &Project, env: &[(&str, &str)], args: &[&str], says: &str) {
    let before = bytes(p);
    let (code, out, err) = at_env(p, env, args);
    assert_eq!((code, err.trim_end()), (1, says), "{args:?}: {out}{err}");
    assert!(before == bytes(p), "{args:?}: something was written");
}

/// A funds text on the Send screen, its old words and new ones for it.
fn edit(p: &Project, words: &str, more: &[&str]) -> Vec<String> {
    // Found once for each project: the words it is found by are changed.
    static IDS: std::sync::Mutex<BTreeMap<PathBuf, String>> =
        std::sync::Mutex::new(BTreeMap::new());
    let id = (IDS.lock().unwrap())
        .entry(p.root().to_path_buf())
        .or_insert_with(|| slint_words(p, SEND, false).0)
        .clone();
    ["text", &id, words, "--override", "why"]
        .iter()
        .chain(more)
        .map(|s| (*s).to_owned())
        .collect()
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// The log of the newest record.
fn last_log(p: &Project) -> Vec<Value> {
    let r = records(p);
    r.last().unwrap()["log"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// `what kind name how` of a log entry.
fn said(e: &Value) -> [&str; 4] {
    ["what", "kind", "name", "how"].map(|k| field(e, k))
}

const AT: &str = "2029-01-01T00:00:00Z";

/// A log entry written by hand.
fn entry(what: &str, kind: &str, name: &str, reason: &str) -> Value {
    json!({"what": what, "kind": kind, "name": name, "how": "said", "via": "cli", "at": AT,
        "reason": reason, "with": 0})
}

/// A record written by hand; with an empty `log` it is one from before.
fn record(id: u32, act: u32, kind: &str, reason: &str, log: Vec<Value>) -> Value {
    let mut r = json!({"id": format!("o-{id}"), "path": format!("crates/f{id}.rs"), "kind": kind,
        "address": "", "edit": format!("Edit {act}"), "reason": reason, "via": "window", "at": AT,
        "after": ""});
    if !log.is_empty() {
        r["act"] = json!(format!("o-{act}"));
        r["log"] = json!(log);
    }
    r
}

/// An action of one record that an agent wrote.
fn waiting(id: u32, kind: &str, reason: &str) -> Value {
    record(
        id,
        id,
        kind,
        reason,
        vec![entry("given", "agent", "Bot", reason)],
    )
}

fn plant(p: &Project, records: &[Value]) {
    std::fs::create_dir_all(p.path(".studio")).unwrap();
    std::fs::write(
        p.path(".studio/overrides.json"),
        serde_json::to_string_pretty(records).unwrap(),
    )
    .unwrap();
}

/// What `reasons LIST --json` holds.
fn listed(p: &Project, list: &str) -> Vec<Value> {
    serde_json::from_str(&ran(p, &["reasons", list, "--json"])).unwrap()
}

fn ids(v: &[Value]) -> Vec<&str> {
    v.iter().map(|r| field(r, "id")).collect()
}

/// The state `reasons everyone` gives the action `id`.
fn state(p: &Project, id: &str) -> String {
    let all = listed(p, "everyone");
    let r = all.iter().find(|r| r["id"] == id);
    field(r.unwrap_or_else(|| panic!("no {id} in {all:?}")), "state").to_owned()
}

#[test]
fn who_is_decided_by_the_first_row() {
    let p = project("p1-who");
    let env = |v: &[(&str, &str)], more: &[&str], words: &str| {
        let args = edit(&p, words, more);
        let (code, out, err) = at_env(&p, v, &strs(&args));
        assert_eq!(code, 0, "{v:?} {more:?}: {out}{err}");
        let log = last_log(&p);
        assert_eq!(log.len(), 1, "{log:?}");
        let e = said(&log[0]).map(str::to_owned);
        ran(&p, &["undo"]);
        e
    };
    let is = |e: [String; 4], kind: &str, name: &str, how: &str| {
        assert_eq!(e, ["given", kind, name, how]);
    };
    // Row 2 wins over the environment.
    is(
        env(
            &[("STUDIO_AGENT", "Env")],
            &["--agent", "Claude Sonnet"],
            "one",
        ),
        "agent",
        "Claude Sonnet",
        "said",
    );
    // Row 4: STUDIO_AGENT before AI_AGENT before CLAUDECODE; an empty one is
    // not set; a bad value gives no name.
    let all = [
        ("STUDIO_AGENT", "A"),
        ("AI_AGENT", "B"),
        ("CLAUDECODE", "1"),
    ];
    is(env(&all, &[], "two"), "agent", "A", "environment");
    is(env(&all[1..], &[], "three"), "agent", "B", "environment");
    is(
        env(&all[2..], &[], "four"),
        "agent",
        "Claude Code",
        "environment",
    );
    is(
        env(&[("STUDIO_AGENT", ""), ("AI_AGENT", "B")], &[], "five"),
        "agent",
        "B",
        "environment",
    );
    is(
        env(&[("AI_AGENT", "a@b")], &[], "six"),
        "agent",
        "",
        "environment",
    );
    // Row 5, and row 6 right after it: nothing keeps a person for later.
    is(
        env(&[("STUDIO_TERMINAL", "1")], &["--person", "Pat"], "seven"),
        "person",
        "Pat",
        "said",
    );
    is(env(&[], &[], "eight"), "unknown", "", "not-said");
    is(
        env(&[("STUDIO_TERMINAL", "1")], &[], "nine"),
        "unknown",
        "",
        "not-said",
    );
    // Rows 1, 3 and a bad name: before anything, also for a command that
    // only reads.
    let tty = [("STUDIO_TERMINAL", "1")];
    let args = edit(&p, "ten", &["--person", "Pat"]);
    for verb in [strs(&args), vec!["overrides", "--person", "Pat"]] {
        refused(&p, &[("STUDIO_TERMINAL", "0")], &verb, T10);
        refused(&p, &[], &verb, T10);
        for v in ["STUDIO_AGENT", "AI_AGENT", "CLAUDECODE"] {
            refused(&p, &[tty[0], (v, "1")], &verb, T10);
        }
        refused(&p, &tty, &[&verb[..], &["--agent", "Bot"]].concat(), T9);
    }
    refused(&p, &tty, &["overrides", "--agent", "a/b"], T5);
    refused(&p, &tty, &["overrides", "--person", ""], T5);
    // As the last word: an empty name. (`--project` goes before it.)
    for option in ["--person", "--agent"] {
        let o = studio()
            .arg("--project")
            .arg(p.root())
            .args(["overrides", option])
            .env("STUDIO_TERMINAL", "1")
            .output()
            .unwrap();
        let err = String::from_utf8(o.stderr).unwrap();
        assert_eq!((o.status.code(), err.trim_end()), (Some(1), T5), "{option}");
    }
}

#[test]
fn a_name_is_never_an_address_or_a_path() {
    let p = project("p1-name");
    let long = "n".repeat(61);
    for bad in ["a@b", "/home/x", "a\\b", &long, "\u{200b}", " ... ", ""] {
        refused(&p, &[], &["overrides", "--agent", bad], T5);
        refused(
            &p,
            &[("STUDIO_TERMINAL", "1")],
            &["overrides", "--person", bad],
            T5,
        );
    }
    let name = "é".repeat(60);
    by_agent(&p, &name, &strs(&edit(&p, "one", &[])));
    assert_eq!(said(&last_log(&p)[0])[2], name);
    by_agent(
        &p,
        " \u{200b}Claude\u{200b} \t  Sonnet ",
        &strs(&edit(&p, "two", &[])),
    );
    assert_eq!(said(&last_log(&p)[0])[2], "Claude Sonnet");
    // No name is read from git: not for a person, not for anybody.
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("own-studio-p1-name/home");
    std::fs::write(home.join(".gitconfig"), "[user]\n\tname = From Git\n").unwrap();
    git(p.root(), &["config", "user.name", "From Git"]);
    ran(&p, &strs(&edit(&p, "three", &[])));
    assert_eq!(said(&last_log(&p)[0]), ["given", "unknown", "", "not-said"]);
}

#[test]
fn a_reason_keeps_who_gave_it() {
    let p = project("p1-keeps");
    let (id, _, path) = funds_warning(&p);
    // Two findings, one action, one log.
    let out = by_agent(&p, "Bot", &["text", &id, "ok", "--override", "why"]);
    let t8 = "Written by: Bot (agent). A person has to confirm this reason before the design can be handed over.";
    let lines: Vec<&str> = out.lines().collect();
    let at = lines.iter().rposition(|l| l.starts_with("  OVERRIDE: "));
    assert_eq!(lines[at.unwrap() + 1], t8, "{out}");
    let r = records(&p);
    assert_eq!(r.len(), 2, "{r:?}");
    for x in &r {
        assert_eq!(field(x, "act"), field(&r[0], "id"), "{r:?}");
        assert_eq!(x["log"], r[0]["log"], "{r:?}");
    }
    let file = p.read(".studio/overrides.json").unwrap();
    let order = |keys: &[&str], from: &str| {
        let at: Vec<usize> = keys
            .iter()
            .map(|k| {
                from.find(&format!("\"{k}\":"))
                    .unwrap_or_else(|| panic!("{k}"))
            })
            .collect();
        assert!(at.is_sorted(), "{keys:?}: {from}");
    };
    order(&["after", "act", "log"], &file);
    let log = &file[file.find("\"log\":").unwrap()..];
    order(
        &["what", "kind", "name", "how", "via", "at", "reason", "with"],
        log,
    );
    let e = &r[0]["log"][0];
    assert_eq!(said(e), ["given", "agent", "Bot", "said"]);
    assert_eq!(
        (field(e, "via"), field(e, "at"), field(e, "reason")),
        ("cli", NOW, "why")
    );
    assert_eq!(e["with"], 0);

    // T-16, D-11 and the states after a person confirms: `via` and `at` stay
    // those of the origin.
    let first = field(&r[0], "id").to_owned();
    by_person(&p, "Pat", &["confirm-reason", &first]);
    let r = records(&p);
    assert_eq!((field(&r[0], "via"), field(&r[0], "at")), ("cli", NOW));
    let edit_label = field(&r[0], "edit").to_owned();
    let shown = ran(&p, &["overrides"]);
    assert_eq!(
        shown.lines().next().unwrap(),
        format!(
            "{edit_label} — {}: why [Bot (agent); confirmed]",
            phrase(field(&r[0], "kind"))
        )
    );
    let listed = ran(&p, &["reasons"]);
    assert!(
        listed.starts_with(&format!(
            "{first}  confirmed\n    {edit_label}: why\n    Written by Bot (agent), on the command line, {NOW}: “why”\n    Confirmed by Pat, {NOW}\n    In: {path} ({})\n    In: {path} ({})\n",
            phrase(field(&r[0], "kind")),
            phrase(field(&r[1], "kind")),
        )),
        "{listed}"
    );

    // The forms of T-7 and `changed by`.
    let written = |p: &Project| {
        let shown = ran(p, &["overrides"]);
        let line = shown.lines().last().unwrap();
        line[line.rfind('[').unwrap() + 1..line.rfind(';').unwrap()].to_owned()
    };
    for (env, who) in [
        (&[("AI_AGENT", "a@b")][..], "an agent, no name given"),
        (&[][..], "not known, counts as an agent"),
    ] {
        ran(&p, &["undo"]);
        let args = edit(&p, who.split(',').next().unwrap(), &[]);
        let (code, out, err) = at_env(&p, env, &strs(&args));
        assert_eq!(code, 0, "{out}{err}");
        assert_eq!(written(&p), who);
        assert!(
            out.contains(&format!("Written by: {who}. A person has to")),
            "{out}"
        );
    }
    // A person's own, then changed by an agent, then by the person again.
    let args = edit(&p, "Pats words", &["--person", "Pat"]);
    let (code, out, err) = at_env(&p, &[("STUDIO_TERMINAL", "1")], &strs(&args));
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.lines().any(|l| l == "Written by: Pat."), "{out}");
    assert_eq!(written(&p), "Pat");
    let own = field(records(&p).last().unwrap(), "id").to_owned();
    assert_eq!(state(&p, &own), "by a person");
    by_agent(&p, "Bot", &["change-reason", &own, "--override", "agents"]);
    assert_eq!(written(&p), "Pat, changed by Bot (agent)");
    by_person(&p, "Pat", &["change-reason", &own, "--override", "pats"]);
    assert_eq!(written(&p), "Pat, changed by Bot (agent), changed by Pat");
    let listed = ran(&p, &["reasons"]);
    for line in [
        format!("    Written by Pat, on the command line, {NOW}: “why”\n"),
        format!("    Changed by Bot (agent), on the command line, {NOW}: “agents”\n"),
        format!("    Changed by Pat, on the command line, {NOW}: “pats”\n"),
    ] {
        assert!(listed.contains(&line), "{line}: {listed}");
    }
    // E-26: a person with an agent's name is told apart.
    by_person(&p, "Bot", &["change-reason", &own, "--override", "as Bot"]);
    assert_eq!(written(&p), "Pat, changed by Bot (agent), changed by Bot");

    // `--json` says who, and whether a person has to confirm.
    ran(&p, &["undo"]);
    let args = edit(&p, "by json", &["--agent", "Bot", "--json"]);
    let v: Value = serde_json::from_str(&ran(&p, &strs(&args))).unwrap();
    assert_eq!(
        v["by"],
        json!({"kind": "agent", "name": "Bot", "to_confirm": true})
    );
    let args = edit(&p, "by json too", &["--person", "Pat", "--json"]);
    let (_, out, _) = at_env(&p, &[("STUDIO_TERMINAL", "1")], &strs(&args));
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["by"],
        json!({"kind": "person", "name": "Pat", "to_confirm": false})
    );

    // D-10, the build report: the line of an action and its whole log.
    let p = s7_project("p1-report");
    hand(&p, SAVE_LOAD, "// by hand\n");
    by_agent(&p, "Bot", &["confirm", SAVE_LOAD, "--override", "mine"]);
    let id = field(&records(&p)[0], "id").to_owned();
    by_person(&p, "Pat", &["confirm-reason", &id]);
    let r = records(&p);
    let line = format!(
        "- {} — {} ({SAVE_LOAD}): mine [Bot (agent), cli, {NOW}; confirmed]\n  Written by Bot (agent), on the command line, {NOW}: “mine”\n  Confirmed by Pat, {NOW}\n",
        field(&r[0], "edit"),
        phrase("secret"),
    );
    let (code, out) = s7_save_build(&p);
    assert_eq!(code, Some(0), "{out}");
    let report = s7_report(&p, "v1");
    assert!(
        report.contains(&format!("\n{line}\n## Zone check")),
        "{report}"
    );

    // Records of one action edited apart by hand: to confirm, and the log
    // shown is that record's.
    let p = project("p1-apart");
    let one = vec![
        entry("given", "agent", "Bot", "why"),
        entry("confirmed", "person", "Pat", ""),
    ];
    let two = vec![entry("given", "agent", "Other", "why")];
    plant(
        &p,
        &[
            record(1, 1, "route", "why", one),
            record(2, 1, "router", "why", two),
        ],
    );
    let all = self::listed(&p, "to-confirm");
    assert_eq!(ids(&all), ["o-1"]);
    assert_eq!(all[0]["log"][0]["name"], "Other", "{all:?}");
    assert_eq!(all[0]["records"].as_array().unwrap().len(), 2);

    // E-1: one action of many files. E-2: two equal edits in one second are
    // two actions.
    let p = project("p1-acts");
    ran(&p, &["new-screen", "Mine"]);
    by_agent(
        &p,
        "Bot",
        &["promote-screen", "your-mine", "--override", "why"],
    );
    let r = records(&p);
    assert!(r.len() >= 5, "{r:?}");
    let all = self::listed(&p, "all");
    assert_eq!(ids(&all), [field(&r[0], "id")]);
    assert_eq!(all[0]["records"].as_array().unwrap().len(), r.len());
    for x in &r {
        assert_eq!(x["log"], r[0]["log"]);
    }
    let p = project("p1-twice");
    let (id, old) = slint_words(&p, SEND, false);
    for words in ["new words", old.as_str(), "new words"] {
        by_agent(&p, "Bot", &["text", &id, words, "--override", "why"]);
    }
    let all = self::listed(&p, "all");
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[0]["edit"], all[2]["edit"]);
}

#[test]
fn an_old_record_reads_as_not_known() {
    let p = project("p1-old");
    let mut cli_one = record(2, 2, "warning-hidden", "new look", vec![]);
    cli_one["via"] = json!("cli");
    plant(&p, &[record(1, 1, "route", "why", vec![]), cli_one]);
    let was = bytes(&p);
    let who = "not known (from before Studio asked), counts as an agent";
    let out = ran(&p, &["reasons"]);
    assert_eq!(
        out,
        format!(
            "o-2  to confirm\n    Edit 2: new look\n    Written by {who}, on the command line, {AT}: “new look”\n    In: crates/f2.rs ({})\no-1  to confirm\n    Edit 1: why\n    Written by {who}, in the window, {AT}: “why”\n    In: crates/f1.rs ({})\n{}\n",
            phrase("warning-hidden"),
            phrase("route"),
            count(2, 2, 0, 0)
        )
    );
    assert!(ran(&p, &["overrides"]).contains(&format!("[{who}; to confirm]")));
    assert!(was == bytes(&p), "reading rewrote something");

    // A log that does not start with `given` is no log: the file is not
    // readable.
    let p = project("p1-nolog");
    let bad = vec![entry("confirmed", "person", "Pat", "")];
    plant(&p, &[record(1, 1, "route", "why", bad)]);
    let (code, _, err) = at_env(&p, &[], &["reasons"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.starts_with(".studio/overrides.json is not readable. Nothing was changed."),
        "{err}"
    );
}

#[test]
fn a_reason_written_by_hand_is_to_confirm() {
    let p = project("p1-hand");
    let log = vec![
        entry("given", "agent", "Bot", "why"),
        entry("confirmed", "person", "Pat", ""),
    ];
    plant(&p, &[record(1, 1, "route", "why", log.clone())]);
    assert_eq!(state(&p, "o-1"), "confirmed");
    plant(&p, &[record(1, 1, "route", "other words", log)]);
    assert_eq!(state(&p, "o-1"), "to confirm");
    let out = ran(&p, &["reasons"]);
    assert!(
        out.contains(&format!(
            "    Changed by not known, counts as an agent, on the command line, {AT}: “other words”\n"
        )),
        "{out}"
    );
}

#[test]
fn states_follow_the_log() {
    let p = project("p1-states");
    let given = || entry("given", "agent", "Bot", "why");
    let own = || entry("given", "person", "Pat", "why");
    let yes = || entry("confirmed", "person", "Pat", "");
    let seen = || entry("looked-again", "person", "Pat", "");
    let logs = [
        (vec![given()], "to confirm"),
        (vec![own()], "by a person"),
        (vec![given(), yes()], "confirmed"),
        (vec![given(), yes(), seen()], "looked at a second time"),
        (
            vec![given(), entry("changed", "person", "Pat", "why")],
            "confirmed",
        ),
        (
            vec![given(), yes(), entry("changed", "agent", "Bot", "why")],
            "to confirm",
        ),
        (
            vec![own(), entry("changed", "agent", "Bot", "why")],
            "to confirm",
        ),
        (vec![entry("given", "unknown", "", "why")], "to confirm"),
        (vec![], "to confirm"),
    ];
    let planted: Vec<Value> = (logs.iter().zip(1..))
        .map(|((log, _), n)| record(n, n, "route", "why", log.clone()))
        .collect();
    plant(&p, &planted);
    for ((_, want), n) in logs.iter().zip(1..) {
        assert_eq!(state(&p, &format!("o-{n}")), *want, "o-{n}");
    }
    let by_agent = ["o-9", "o-8", "o-7", "o-6", "o-5", "o-4", "o-3", "o-1"];
    assert_eq!(ids(&listed(&p, "all")), by_agent);
    assert_eq!(
        ids(&listed(&p, "to-confirm")),
        ["o-9", "o-8", "o-7", "o-6", "o-1"]
    );
    assert_eq!(ids(&listed(&p, "confirmed")), ["o-5", "o-4", "o-3"]);
    assert_eq!(ids(&listed(&p, "not-looked-at-again")), ["o-5", "o-3"]);
    assert_eq!(listed(&p, "everyone").len(), 9);
    // The text: each list ends with the count of all, and no list is `all`.
    let last = count(8, 5, 3, 2);
    for list in [
        &["reasons"][..],
        &["reasons", "all"],
        &["reasons", "confirmed"],
        &["reasons", "everyone"],
    ] {
        let out = ran(&p, list);
        assert_eq!(out.lines().last(), Some(last.as_str()), "{out}");
        assert!(!out.contains("confirmed together"), "{out}");
    }
    assert_eq!(ran(&p, &["reasons"]), ran(&p, &["reasons", "all"]));
    // The five that wait have the same words on the same kind: T-90, in
    // `to-confirm` only.
    let out = ran(&p, &["reasons", "to-confirm"]);
    let t90 = "    The same words on the same kind of change, confirmed together with --same: o-8, o-7, o-6, o-1\n";
    assert!(out.starts_with("o-9  to confirm\n"), "{out}");
    assert!(out.contains(t90), "{out}");
    let json = listed(&p, "to-confirm");
    assert_eq!(json[0]["same"], json!(["o-8", "o-7", "o-6", "o-1"]));
    for k in [
        "id", "state", "edit", "reason", "address", "records", "same", "log",
    ] {
        assert!(json[0].get(k).is_some(), "{k}: {json:?}");
    }
    assert_eq!(json[0].as_object().unwrap().len(), 8);
    assert_eq!(
        json[0]["records"],
        json!([{"path": "crates/f9.rs", "kind": "route"}])
    );
    refused(
        &p,
        &[],
        &["reasons", "mine"],
        "There is no list “mine”. Choose all, to-confirm, confirmed, not-looked-at-again or everyone.",
    );
    // An empty list.
    plant(&p, &[record(1, 1, "route", "why", vec![own()])]);
    assert_eq!(
        ran(&p, &["reasons"]),
        format!("None.\n{}\n", count(0, 0, 0, 0))
    );
    assert_eq!(ran(&p, &["reasons", "--json"]).trim(), "[]");
}

#[test]
fn the_origin_outlives_everything() {
    let p = project("p1-origin");
    by_agent(&p, "Bot", &strs(&edit(&p, "new words", &[])));
    let origin = last_log(&p)[0].clone();
    let id = field(&records(&p)[0], "id").to_owned();
    let label = field(&records(&p)[0], "edit").to_owned();
    let skin = source(&p);
    let whats = |p: &Project| -> Vec<String> {
        let log = last_log(p);
        assert_eq!(log[0], origin);
        log.iter().map(|e| field(e, "what").to_owned()).collect()
    };
    by_person(&p, "Pat", &["confirm-reason", &id]);
    by_person(&p, "Pat", &["look-again", &id]);
    by_agent(&p, "Bot", &["change-reason", &id, "--override", "better"]);
    let all = ["given", "confirmed", "looked-again", "changed"];
    assert_eq!(whats(&p), all);
    assert_eq!(field(&records(&p)[0], "reason"), "better");
    // The page carries the whole log (the spec 6.2 7).
    ran(&p, &["changed", "--page"]);
    let page = std::fs::read_to_string(p.path("studio-exports/what-i-changed/what-i-changed.html"))
        .unwrap();
    let lines: Vec<String> = ran(&p, &["reasons", "everyone"])
        .lines()
        .filter(|l| l.starts_with("    ") && !l.starts_with("    In: "))
        .skip(1)
        .map(|l| l.trim().to_owned())
        .collect();
    assert_eq!(lines.len(), 4, "{lines:?}");
    for line in lines {
        assert!(page.contains(&line), "no {line:?} on the page");
    }
    assert!(source(&p) == skin, "a source file changed");
    let history = ran(&p, &["history"]);
    let steps: Vec<&str> = history.lines().collect();
    for want in [
        format!("Confirmed: {label}"),
        format!("Looked at a second time: {label}"),
        format!("Changed the reason of: {label}"),
    ] {
        assert!(steps.contains(&want.as_str()), "{want}: {history}");
    }
    // Undo takes the last entry off, Redo puts it back.
    for n in (1..4).rev() {
        ran(&p, &["undo"]);
        assert_eq!(whats(&p), all[..n]);
    }
    assert_eq!(field(&records(&p)[0], "reason"), "why");
    for n in 2..5 {
        ran(&p, &["redo"]);
        assert_eq!(whats(&p), all[..n]);
    }
    let whole = records(&p);
    // Undo of the edit takes the record; Redo brings it with the whole log.
    for _ in 0..4 {
        ran(&p, &["undo"]);
    }
    assert!(records(&p).is_empty());
    for _ in 0..4 {
        ran(&p, &["redo"]);
    }
    assert_eq!(records(&p), whole);
    // A later edit by anyone is an action of its own; the old one is as it was.
    by_person(&p, "Pat", &["confirm-reason", &id]);
    let whole = records(&p);
    by_agent(&p, "Other", &strs(&edit(&p, "newer words", &[])));
    let now = records(&p);
    assert_eq!(now.len(), 2, "{now:?}");
    assert_eq!(now[0], whole[0]);
    assert_ne!(now[1]["act"], now[0]["act"]);
    // A version holds the logs; loading one from before a confirmation asks
    // for it again.
    let new = field(&now[1], "id").to_owned();
    ran(&p, &["save", "before"]);
    by_person(&p, "Pat", &["confirm-reason", &new]);
    assert_eq!(state(&p, &new), "confirmed");
    ran(&p, &["load", "before"]);
    assert_eq!(state(&p, &new), "to confirm");
    assert_eq!(records(&p), now);
    // Newer source: a change `confirm` takes is an action more.
    let was = slint_words(&p, SEND, false).1;
    hand_at(
        &p,
        SEND,
        &format!(": \"{was}\""),
        &format!(": \"{was} by hand\""),
    );
    by_agent(&p, "Bot", &["confirm", SEND, "--override", "again"]);
    let r = records(&p);
    assert!(r.len() > 2, "{r:?}");
    assert_eq!(&r[..2], &now[..]);
    // `revert-path` takes the records of the file with the change.
    ran(&p, &["revert-path", SEND]);
    assert!(records(&p).is_empty(), "{:?}", records(&p));

    // `show` of the part takes its record.
    let t = Tree::load(&p).unwrap();
    let refusal = (0..t.elems.len())
        .find(|&e| {
            t.elems[e].file == START
                && (t.elems[e].cond.as_ref())
                    .is_some_and(|c| t.text(START, c).contains("open-refusal"))
        })
        .unwrap();
    let part = t.address(refusal);
    by_agent(&p, "Bot", &["hide", &part, "--override", "why"]);
    assert_eq!(records(&p).len(), 1);
    ran(&p, &["show", &part]);
    assert!(records(&p).is_empty(), "{:?}", records(&p));

    // A screen renamed or deleted keeps the reasons with their logs.
    let p = s7_project("p1-screens");
    ran(&p, &["new-screen", "Mine"]);
    by_agent(
        &p,
        "Bot",
        &["promote-screen", "your-mine", "--override", "why"],
    );
    let id = field(&records(&p)[0], "id").to_owned();
    by_person(&p, "Pat", &["confirm-reason", &id]);
    let log = records(&p)[0]["log"].clone();
    let kept = |p: &Project| {
        let all = listed(p, "all");
        let first = all.iter().find(|r| r["id"] == id.as_str());
        assert_eq!(first.map(|r| &r["log"]), Some(&log), "{all:?}");
    };
    ran(
        &p,
        &["rename-screen", "your-mine", "Yours", "--override", "name"],
    );
    kept(&p);
    ran(&p, &["delete-screen", "your-yours", "--override", "gone"]);
    kept(&p);
    // The hand-over carries the whole log of every reason (the spec 9.1).
    let waiting = ran(&p, &["reasons", "to-confirm", "--json"]);
    for r in serde_json::from_str::<Vec<Value>>(&waiting).unwrap() {
        by_person(&p, "Pat", &["confirm-reason", field(&r, "id")]);
    }
    // With the screens gone only reasons are left, and a wish makes something
    // to hand over (the spec 9.2).
    ran(&p, &["wish", "start", "a green button"]);
    ran(&p, &["hand-over", "origin"]);
    let dir = format!("studio-exports/{}-origin", studio_engine::export::today());
    let md = std::fs::read_to_string(p.path(&format!("{dir}/hand-over.md"))).unwrap();
    for line in ran(&p, &["reasons", "everyone"])
        .lines()
        .filter(|l| l.starts_with("    ") && !l.starts_with("    In: "))
        .filter(|l| !l.starts_with("    The same words"))
    {
        assert!(md.contains(line.trim()), "no {line:?} in {md}");
    }
}

#[test]
fn only_a_person_confirms() {
    let p = project("p1-only");
    by_agent(&p, "Bot", &strs(&edit(&p, "new words", &[])));
    let id = field(&records(&p)[0], "id").to_owned();
    let label = field(&records(&p)[0], "edit").to_owned();
    // What a command calls itself: here it is beside the test, not in `deps`.
    let cmd = p.command().replace("/deps/mr-studio", "/mr-studio");
    let tty = [("STUDIO_TERMINAL", "1")];
    let pat = |verb: &'static str, id: &str| {
        vec![
            verb.to_owned(),
            id.to_owned(),
            "--person".into(),
            "Pat".into(),
        ]
    };
    // T-23 before T-22; an unknown caller and an agent confirm nothing.
    let none = "There is no reason o-99. Nothing was changed.";
    for verb in ["confirm-reason", "look-again"] {
        refused(&p, &[], &[verb, "o-99"], none);
        refused(&p, &[], &[verb, &id], T22);
        refused(&p, &[], &[verb, &id, "--agent", "Bot"], T22);
        refused(&p, &[("CLAUDECODE", "1")], &[verb, &id], T22);
        refused(&p, &tty, &strs(&pat(verb, "o-99")), none);
    }
    refused(&p, &[], &["change-reason", "o-99", "--override", "x"], none);
    refused(
        &p,
        &tty,
        &strs(&pat("look-again", &id)),
        &format!("{id} is not confirmed yet. Nothing was changed. Confirm it first."),
    );
    refused(
        &p,
        &[],
        &["change-reason", &id, "--override", " why  "],
        T27,
    );
    // `--same` is `confirm-reason`'s alone: exit 2, nothing written.
    for args in [
        vec!["look-again", &id, "--same", "--person", "Pat"],
        vec!["change-reason", &id, "--same", "--override", "other words"],
    ] {
        let before = bytes(&p);
        let (code, out, err) = at_env(&p, &tty, &args);
        let says = format!(
            "`{}` does not take --same: that option belongs to confirm-reason.",
            args[0]
        );
        assert_eq!((code, err.trim_end()), (2, says.as_str()), "{out}{err}");
        assert!(before == bytes(&p), "{args:?}: something was written");
    }
    let long = "x".repeat(501);
    for (why, line) in [
        (
            "  ",
            "Not made: an override needs a reason. Say why after --override.",
        ),
        (&long, "Not made: a reason is at most 500 characters."),
    ] {
        let before = bytes(&p);
        let (code, out, err) = at_env(&p, &[], &["change-reason", &id, "--override", why]);
        assert_eq!((code, out.trim_end()), (3, line), "{err}");
        assert!(before == bytes(&p));
    }
    // Done, one line each.
    let out = by_person(&p, "Pat", &["confirm-reason", &id]);
    assert_eq!(out, format!("Confirmed: {label}.\n"));
    refused(
        &p,
        &tty,
        &strs(&pat("confirm-reason", &id)),
        &format!(
            "{id} is confirmed already, by Pat. Nothing was changed. To look at it a second time, run: {cmd} look-again {id} --person \"NAME\""
        ),
    );
    let out = by_person(&p, "Pat", &["look-again", &id]);
    assert_eq!(out, format!("Looked at a second time: {label}.\n"));
    let out = by_agent(&p, "Bot", &["change-reason", &id, "--override", "agents"]);
    assert_eq!(out, format!("Changed the reason of: {label}.\n"));
    assert_eq!(state(&p, &id), "to confirm");
    // A person's own reason has nothing to confirm.
    let args = edit(&p, "pats words", &["--person", "Pat"]);
    let (code, out, err) = at_env(&p, &tty, &strs(&args));
    assert_eq!(code, 0, "{out}{err}");
    let own = field(records(&p).last().unwrap(), "id").to_owned();
    for verb in ["confirm-reason", "look-again"] {
        refused(
            &p,
            &tty,
            &strs(&pat(verb, &own)),
            &format!("{own} was written by a person, Pat. There is nothing to confirm."),
        );
    }
    // `confirm PATH` is what it was: a change made outside Studio.
    hand(&p, SAVE_LOAD, "// by hand\n");
    let out = by_agent(&p, "Bot", &["confirm", SAVE_LOAD, "--override", "mine"]);
    assert!(out.contains(SAVE_LOAD), "{out}");
    // Any ID of the action; `--json` is one value and nothing else.
    let (words, _, _) = funds_warning(&p);
    by_agent(&p, "Bot", &["text", &words, "ok", "--override", "two"]);
    let second = field(records(&p).last().unwrap(), "id").to_owned();
    let out = by_person(&p, "Pat", &["confirm-reason", &second, "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert!(v.is_object(), "{v}");
    for x in records(&p).iter().rev().take(2) {
        assert_eq!(x["log"][1]["what"], "confirmed", "{x}");
    }
    for args in [
        vec!["look-again", &second, "--person", "Pat", "--json"],
        vec!["change-reason", &second, "--override", "3", "--json"],
    ] {
        let (code, out, err) = at_env(&p, &tty, &args);
        assert_eq!(code, 0, "{out}{err}");
        serde_json::from_str::<Value>(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    }

    // The wish commands give one JSON value too.
    for args in [
        &["wish", "start", "a green button"][..],
        &["wish-change", "w-1", "a blue button"],
        &["wish-done", "w-1"],
        &["wish-open", "w-1"],
        &["wish-withdraw", "w-1"],
        &["wishes"],
    ] {
        let out = ran(&p, &[args, &["--json"]].concat());
        serde_json::from_str::<Value>(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    }
    let wishing: [&[&str]; 5] = [
        &["wish", "start", "x"],
        &["wish-change", "w-1", "x"],
        &["wish-done", "w-1"],
        &["wish-withdraw", "w-1"],
        &["wish-open", "w-1"],
    ];

    // With an unclassified screen `reasons` works and the others refuse.
    let p = rebase_manifest(&p, |m| funds_list(&m, "screens", Some("round-send"), None));
    let says = unclassified("round-send");
    assert!(!ran(&p, &["reasons", "everyone"]).is_empty());
    let one = ran(&p, &["changed", "--json"]);
    serde_json::from_str::<Value>(&one).unwrap_or_else(|e| panic!("{e}: {one}"));
    assert!(ran(&p, &["changed", "--page"]).starts_with("Written: "));
    for args in [
        vec!["confirm-reason", &id, "--person", "Pat"],
        vec!["look-again", &id, "--person", "Pat"],
        vec!["change-reason", &id, "--override", "x"],
        vec!["hand-over"],
    ] {
        refused(&p, &tty, &args, &says);
    }
    assert!(ran(&p, &["wishes"]).contains("a blue button"));
    for args in wishing {
        refused(&p, &tty, args, &says);
    }
    // In a look-only project too.
    let p = project_with(
        "p1-old-only",
        Base {
            base_ref: true,
            manifest: false,
        },
    );
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    versions::mark_original(&p).unwrap();
    assert!(ran(&p, &["reasons"]).starts_with("None.\n"));
    for args in [
        vec!["confirm-reason", "o-1", "--person", "Pat"],
        vec!["look-again", "o-1", "--person", "Pat"],
        vec!["change-reason", "o-1", "--override", "x"],
        vec!["hand-over"],
        vec!["changed"],
        vec!["changed", "--page"],
    ] {
        refused(&p, &tty, &args, studio_engine::project::OLD_SOURCE);
    }
    assert_eq!(ran(&p, &["wishes"]), "None.\n");
    for args in wishing {
        refused(&p, &tty, args, studio_engine::project::OLD_SOURCE);
    }
}

#[test]
fn identical_reasons_form_a_group() {
    let p = project("p1-group");
    // Each pair: the two ids, and whether they are one group.
    let mut all = vec![];
    let mut want = vec![];
    let mut n = 0;
    let mut pair = |one: (&str, &str), two: (&str, &str), same: bool| {
        n += 2;
        all.push(waiting(n - 1, one.0, one.1));
        all.push(waiting(n, two.0, two.1));
        want.push((format!("o-{}", n - 1), format!("o-{n}"), same));
    };
    pair(("route", "a  b"), ("route", " a \t b "), true);
    pair(("router", "Ok"), ("router", "ok"), false);
    pair(("glue", "fine"), ("glue", "fine."), false);
    pair(("bridge", "br"), ("bridge", "br"), true);
    pair(("warning-look", "look"), ("warning-look", "look"), true);
    for kind in [
        "funds-words",
        "warning-words",
        "warning-hidden",
        "covered",
        "secret",
        "hand",
    ] {
        pair((kind, kind), (kind, kind), false);
    }
    // A kind the engine does not list is confirmed one at a time.
    pair(("new-kind", "nk"), ("new-kind", "nk"), false);
    pair(("warning-look", "lf"), ("funds-words", "lf"), false);
    // One kind more.
    let mut more = |first: u32, kinds: [&str; 2], reason: &str| {
        all.push(waiting(first, kinds[0], reason));
        all.push(waiting(first + 1, kinds[0], reason));
        let log = vec![entry("given", "agent", "Bot", reason)];
        all.push(record(first + 2, first + 1, kinds[1], reason, log));
        want.push((format!("o-{first}"), format!("o-{}", first + 1), false));
    };
    more(100, ["route", "router"], "more");
    more(110, ["bridge", "warning-hidden"], "br more");
    // Both of two kinds, in either order: the same set.
    for (act, kinds) in [(120, ["route", "router"]), (122, ["router", "route"])] {
        for (i, kind) in (0..).zip(kinds) {
            let log = vec![entry("given", "agent", "Bot", "set")];
            all.push(record(act + i, act, kind, "set", log));
        }
    }
    want.push(("o-120".into(), "o-122".into(), true));
    // Another writer and another screen: the same. A confirmed one is not in
    // the group.
    all.push(waiting(130, "route", "who"));
    all.push(record(
        131,
        131,
        "route",
        "who",
        vec![entry("given", "unknown", "", "who")],
    ));
    want.push(("o-130".into(), "o-131".into(), true));
    all.push(waiting(140, "route", "done"));
    let yes = vec![
        entry("given", "agent", "Bot", "done"),
        entry("confirmed", "person", "Pat", ""),
    ];
    all.push(record(141, 141, "route", "done", yes));
    want.push(("o-140".into(), "o-141".into(), false));
    plant(&p, &all);
    let waiting = listed(&p, "to-confirm");
    for (a, b, same) in want {
        let of = |id: &str| {
            let r = waiting.iter().find(|r| r["id"] == id);
            r.map(|r| r["same"].clone())
        };
        let with = |id: &str| if same { json!([id]) } else { json!([]) };
        assert_eq!(of(&a), Some(with(&b)), "{a} and {b}");
        if let Some(s) = of(&b) {
            assert_eq!(s, with(&a), "{a} and {b}");
        }
    }
}

#[test]
fn a_group_is_confirmed_one_log_each() {
    let p = project("p1-confirm");
    let three = |n: u32| waiting(n, "route", "moved");
    let mut all = vec![three(1), three(2), three(3)];
    all.push(waiting(4, "route", "other"));
    all.push(waiting(5, "router", "moved"));
    all.push(waiting(6, "funds-words", "short"));
    all.push(waiting(7, "funds-words", "short"));
    plant(&p, &all);
    let t87 = format!(
        "Reasons that change {} are confirmed one at a time. Nothing was changed. Run it again without --same.",
        phrase("funds-words")
    );
    let tty = [("STUDIO_TERMINAL", "1")];
    refused(
        &p,
        &tty,
        &["confirm-reason", "o-6", "--same", "--person", "Pat"],
        &t87,
    );
    let before = records(&p);
    let out = by_person(&p, "Pat", &["confirm-reason", "o-2", "--same"]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    for n in 1..4 {
        let line = format!("Confirmed: Edit {n}.");
        assert!(lines[..3].contains(&line.as_str()), "{out}");
    }
    assert_eq!(lines[3], "Confirmed 3 reasons with the same words.");
    let after = records(&p);
    for (was, now) in before.iter().zip(&after).take(3) {
        let log = now["log"].as_array().unwrap();
        assert_eq!(log.len(), 2, "{log:?}");
        assert_eq!(log[0], was["log"][0]);
        assert_eq!(said(&log[1]), ["confirmed", "person", "Pat", "said"]);
        assert_eq!((&log[1]["at"], &log[1]["with"]), (&json!(NOW), &json!(2)));
    }
    assert_eq!(&after[3..], &before[3..]);
    assert_eq!(ids(&listed(&p, "to-confirm")), ["o-7", "o-6", "o-5", "o-4"]);
    let out = ran(&p, &["reasons", "confirmed"]);
    let t16 = format!("    Confirmed by Pat, {NOW}, together with 2 others with the same words\n");
    assert_eq!(out.matches(&t16).count(), 3, "{out}");
    assert_eq!(
        ran(&p, &["history"]).lines().last(),
        Some("Confirmed 3 reasons")
    );
    // One step: an agent may take it back (E-7), and put it again.
    ran(&p, &["undo"]);
    assert_eq!(records(&p), before);
    ran(&p, &["redo"]);
    assert_eq!(records(&p), after);
    // A reason with no group is confirmed alone.
    let out = by_person(&p, "Pat", &["confirm-reason", "o-4", "--same"]);
    assert_eq!(out, "Confirmed: Edit 4.\n");
}

// ---------------------------------------------------------------- commands

use studio_engine::may::{self, Answer};
use studio_engine::screens::Screen;

/// One control and what it would be asked to do.
#[derive(Clone)]
enum Ask {
    Hide(String),
    Style(String, bool),
    Words(String, String, bool),
    Wire(String, String),
}

/// Every element of the roots, and of every part used there.
fn every_element(t: &Tree, mut todo: Vec<usize>) -> Vec<usize> {
    let mut seen = std::collections::BTreeSet::new();
    while let Some(root) = todo.pop() {
        for e in t.subtree(root) {
            if seen.insert(e)
                && let Some(c) = t.comp_of(e)
            {
                todo.push(t.comps[c].root);
            }
        }
    }
    seen.into_iter().collect()
}

/// What the controls of the Part tab ask about on element `e`: hide and both
/// looks; the words shown there, here and (where they stand in more places)
/// everywhere; and the button choice.
fn asks_at(p: &Project, t: &Tree, ix: &RustIndex, list: &[Screen], e: usize) -> Vec<Ask> {
    let a = t.address(e);
    let mut out = vec![
        Ask::Hide(a.clone()),
        Ask::Style(a.clone(), false),
        Ask::Style(a.clone(), true),
    ];
    for i in ops::inspect(p, t, ix, &a, &[]).unwrap().texts {
        out.push(Ask::Words(i.id.clone(), i.words.clone(), false));
        if i.unsure || !i.same.is_empty() {
            out.push(Ask::Words(i.id, i.words, true));
        }
    }
    if let Some(b) = ops::button_of(t, e) {
        let opens: Vec<String> = t.elems[b]
            .handlers
            .iter()
            .position(|h| h.name == "clicked" || h.name == "activated")
            .map_or(vec![], |h| ops::press(t, b, h).opens);
        if let Some(to) = list
            .iter()
            .find(|s| (s.kind == "main" || s.kind == "old") && !opens.contains(&s.route))
        {
            out.push(Ask::Wire(t.address(b), to.route.clone()));
        }
    }
    out
}

/// The words of the core that no element shows until the app runs (the Find
/// box lists them all).
fn core_words(t: &Tree, ix: &RustIndex) -> Vec<Ask> {
    let mut found: Vec<(String, String)> = ops::find_words(t, ix, "")
        .into_iter()
        .filter(|i| i.core)
        .map(|i| (i.id, i.words))
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|(id, words)| Ask::Words(id, words, false))
        .collect()
}

fn root_of(t: &Tree, s: &Screen) -> usize {
    let e = t.find(&s.address).unwrap();
    t.comp_of(e).map_or(e, |c| t.comps[c].root)
}

fn name_of(ask: &Ask) -> String {
    match ask {
        Ask::Hide(a) => format!("hide {a}"),
        Ask::Style(a, all) => format!("style {a} {all}"),
        Ask::Words(a, _, all) => format!("text {a} {all}"),
        Ask::Wire(a, to) => format!("wire {a} {to}"),
    }
}

/// The place of an edit kind among the six.
fn kind_of(ask: &Ask) -> usize {
    match ask {
        Ask::Hide(_) => 0,
        Ask::Style(_, false) => 1,
        Ask::Style(_, true) => 2,
        Ask::Words(_, _, false) => 3,
        Ask::Words(_, _, true) => 4,
        Ask::Wire(..) => 5,
    }
}

/// What every control of the Part tab would ask about.
fn every_ask(p: &Project) -> Vec<Ask> {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    let list = screens::list(p, &t).unwrap();
    let roots = list.iter().map(|s| root_of(&t, s)).collect();
    let all = every_element(&t, roots)
        .into_iter()
        .flat_map(|e| asks_at(p, &t, &ix, &list, e))
        .chain(core_words(&t, &ix));
    let mut once = BTreeMap::new();
    for ask in all {
        once.entry(name_of(&ask)).or_insert(ask);
    }
    once.into_values().collect()
}

/// The fixed part: of every screen, the first element (in the order of the
/// source) that has each edit kind; hide and words of the first five elements
/// that hold a warning; the first five words that warn; and the first word of
/// the core.
fn fixed_asks(p: &Project) -> Vec<Ask> {
    let t = Tree::load(p).unwrap();
    let ix = RustIndex::load(p).unwrap();
    let list = screens::list(p, &t).unwrap();
    let mut once = BTreeMap::new();
    let mut at = BTreeMap::new();
    for s in &list {
        let mut first: [Option<Ask>; 6] = Default::default();
        for e in every_element(&t, vec![root_of(&t, s)]) {
            let asks = at.entry(e).or_insert_with(|| asks_at(p, &t, &ix, &list, e));
            for ask in asks.iter() {
                first[kind_of(ask)].get_or_insert_with(|| ask.clone());
            }
            if first.iter().all(Option::is_some) {
                break;
            }
        }
        assert!(first[0].is_some(), "no case of the screen {}", s.id);
        for ask in first.into_iter().flatten() {
            once.entry(name_of(&ask)).or_insert(ask);
        }
    }
    let roots = list.iter().map(|s| root_of(&t, s)).collect();
    let warned = every_element(&t, roots)
        .into_iter()
        .filter(|&e| studio_engine::flags::warning(&t, e, &[]).is_some())
        .take(5);
    for e in warned {
        for ask in asks_at(p, &t, &ix, &list, e) {
            if matches!(ask, Ask::Hide(_) | Ask::Words(..)) {
                once.entry(name_of(&ask)).or_insert(ask);
            }
        }
    }
    let mut warnings: Vec<(String, String)> = ops::find_words(&t, &ix, "")
        .into_iter()
        .filter(|i| !i.core && studio_engine::flags::warns(&i.words))
        .map(|i| (i.id, i.words))
        .collect();
    warnings.sort();
    for (id, words) in warnings.into_iter().take(5) {
        let ask = Ask::Words(id, words, false);
        once.entry(name_of(&ask)).or_insert(ask);
    }
    if let Some(ask) = core_words(&t, &ix).into_iter().next() {
        once.entry(name_of(&ask)).or_insert(ask);
    }
    let asks: Vec<Ask> = once.into_values().collect();
    for kind in 0..6 {
        assert!(
            asks.iter().any(|a| kind_of(a) == kind),
            "no edit of kind {kind}"
        );
    }
    asks
}

/// The answer as the label gives it, and the same read off the edit itself,
/// made with no reason and taken back.
fn both(p: &Project, ask: &Ask) -> (Answer, Answer) {
    let said = match ask {
        Ask::Hide(a) => may::hide(p, a, &[], &[]),
        Ask::Style(a, all) => may::style(p, a, *all, &[], &[]),
        Ask::Words(id, _, all) => may::text(p, id, *all),
        Ask::Wire(a, to) => may::wire(p, a, to),
    };
    p.clear_refusal();
    p.take_asked();
    let made = match ask {
        Ask::Hide(a) => ops::hide(p, a),
        Ask::Style(a, all) => {
            let weight = may::other_weight(p, a);
            let look = NewStyle {
                size: None,
                weight: Some(weight),
                color: None,
                align: None,
            };
            ops::set_style(p, a, &look, *all)
        }
        Ask::Words(id, words, all) => ops::set_text(p, id, &format!("{words} x"), *all),
        Ask::Wire(a, to) => ops::wire(p, a, to),
    };
    let did = match made {
        Ok(_) => {
            ops::undo(p).unwrap();
            Answer {
                answer: "free",
                ..Answer::default()
            }
        }
        Err(e) => match (p.refusal(), p.take_asked()) {
            (Some(2), _) => Answer {
                answer: "core",
                ..Answer::default()
            },
            (Some(3), Some(asked)) => {
                let mut kinds: Vec<String> =
                    asked.findings.iter().map(|f| f.kind.to_owned()).collect();
                kinds.sort();
                kinds.dedup();
                Answer {
                    answer: "reason",
                    kinds,
                    ..Answer::default()
                }
            }
            (Some(3), None) => Answer {
                answer: "not-now",
                ..Answer::default()
            },
            _ => Answer {
                answer: "not-possible",
                text: format!("Not possible here: {e}"),
                ..Answer::default()
            },
        },
    };
    (said, did)
}

/// Ask both of every case, on projects of their own called `name-N`. The label
/// and the edit answer the same, and every answer in `ANSWERS` has a case.
fn agree(name: &str, asks: Vec<Ask>) {
    const THREADS: usize = 12;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = std::sync::Mutex::new(vec![]);
    let seen = std::sync::Mutex::new(BTreeMap::<String, usize>::new());
    std::thread::scope(|s| {
        for n in 0..THREADS {
            let (asks, next, wrong, seen) = (&asks, &next, &wrong, &seen);
            s.spawn(move || {
                let p = project(&format!("{name}-{n}")).unchecked();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(ask) = asks.get(i) else { break };
                    let (said, did) = both(&p, ask);
                    let keys = match did.answer {
                        "reason" => did.kinds.iter().map(|k| format!("reason {k}")).collect(),
                        other => vec![other.to_owned()],
                    };
                    for k in keys {
                        *seen.lock().unwrap().entry(k).or_default() += 1;
                    }
                    let mut kinds = said.kinds.clone();
                    kinds.sort();
                    let text = did.answer != "not-possible" || said.text == did.text;
                    if said.answer != did.answer || kinds != did.kinds || !text {
                        let what = name_of(ask);
                        wrong
                            .lock()
                            .unwrap()
                            .push(format!("{what}: label {said:?} edit {did:?}"));
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    let seen = seen.into_inner().unwrap();
    println!("{} questions: {seen:?}", asks.len());
    assert!(
        wrong.is_empty(),
        "{} of {} differ, first: {:#?}",
        wrong.len(),
        asks.len(),
        &wrong[..wrong.len().min(10)]
    );
    for a in ANSWERS {
        assert!(seen.contains_key(a), "no {a} among {seen:?}");
    }
}

/// Made, each kind an edit of the Part tab asks a reason for, the core (exit 2)
/// and a refusal.
const ANSWERS: [&str; 7] = [
    "free",
    "core",
    "not-possible",
    "reason bridge",
    "reason funds-words",
    "reason warning-hidden",
    "reason warning-words",
];

#[test]
#[ignore = "full run: about 21 minutes; run after a change to commit, may or the reasons"]
fn label_and_edit_agree_everywhere() {
    let asks = every_ask(&project("p1-agree-list").unchecked());
    agree("p1-agree", asks);
}

#[test]
fn label_and_edit_agree_on_a_fixed_part() {
    let asks = fixed_asks(&project("p1-part-list").unchecked());
    agree("p1-part", asks);
}

const T31: &str = "Free to change.";
const T33: &str = "Only the wallet team can change this. Studio writes a work order for them.";
const T37: &str = "Studio also looks at the result. It asks why when a warning, a state, an amount or a date can no longer be seen.";

#[test]
fn may_writes_nothing() {
    let p = project("p1-may");
    let t = Tree::load(&p).unwrap();
    let ix = RustIndex::load(&p).unwrap();
    let all = ops::find_words(&t, &ix, "");
    let one = |f: &dyn Fn(&ops::TextItem) -> bool| all.iter().find(|i| f(i)).unwrap().id.clone();
    // A text of the plates page: no funds screen, no warning.
    let free =
        one(&|i| i.id.starts_with("crates/mr-gui-ui/ui/pages.slint") && i.words == "Plates & kits");
    let funds = slint_words(&p, SEND, false).0;
    let core = one(&|i| i.core && i.words == "Send");
    // The command, its exit code and its two outputs; nothing written.
    let asked = |p: &Project, args: &[&str]| {
        let before = all_files(p.root());
        let (code, out, err) = at_env(p, &[], args);
        assert!(
            before == all_files(p.root()),
            "{args:?}: something was written"
        );
        (code, out, err)
    };
    let check = |p: &Project, args: &[&str], code: i32, answer: &str, text: &str| {
        let (c, out, err) = asked(p, args);
        let second = if answer == "free" {
            format!("{T37}\n")
        } else {
            String::new()
        };
        assert_eq!(
            (c, out),
            (code, format!("{text}\n{second}")),
            "{args:?}: {err}"
        );
        let json = [args, &["--json"]].concat();
        let (c, out, _) = asked(p, &json);
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
        assert_eq!(
            (c, field(&v, "answer"), field(&v, "text")),
            (code, answer, text),
            "{args:?}"
        );
        v
    };
    check(&p, &["may", "text", &free], 0, "free", T31);
    let needs = format!("Needs a reason: this changes {}.", phrase("funds-words"));
    let v = check(&p, &["may", "text", &funds], 3, "reason", &needs);
    assert_eq!(v["kinds"], json!(["funds-words"]));
    assert_eq!(v["paths"], json!([SEND]));
    let v = check(&p, &["may", "text", &core], 2, "core", T33);
    assert!(!v["paths"].as_array().unwrap().is_empty(), "{v}");
    assert!(!p.path("studio-exports").exists());
    check(
        &p,
        &["may", "text", "nowhere:1"],
        1,
        "not-possible",
        "Not possible here: This text has changed since it was read. Pick it again.",
    );
    // A reason given to `may` is ignored.
    check(
        &p,
        &["may", "text", &funds, "--override", "why"],
        3,
        "reason",
        &needs,
    );
    let was = slint_words(&p, SEND, false).1;
    hand_at(
        &p,
        SEND,
        &format!(": \"{was}\""),
        &format!(": \"{was} by hand\""),
    );
    let waits = format!("Not now: {SEND} has a change with no reason yet. Open Review first.");
    let now = slint_words(&p, SEND, false).0;
    let v = check(&p, &["may", "text", &now], 3, "not-now", &waits);
    assert_eq!(v["paths"], json!([SEND]));
    // Another verb.
    let cmd = p.command().replace("/deps/mr-studio", "/mr-studio");
    let says = format!("`may` answers for text, hide, style and wire. See: {cmd} --help");
    let (code, out, err) = asked(&p, &["may", "move", "x"]);
    assert_eq!((code, out.as_str(), err.trim_end()), (1, "", says.as_str()));

    // With an unclassified screen it refuses, and in a look-only project.
    let p = rebase_manifest(&p, |m| funds_list(&m, "screens", Some("round-send"), None));
    refused(
        &p,
        &[],
        &["may", "text", &free],
        &unclassified("round-send"),
    );
    let p = project_with(
        "p1-may-old",
        Base {
            base_ref: true,
            manifest: false,
        },
    );
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    versions::mark_original(&p).unwrap();
    refused(&p, &[], &["may", "text", &free], OLD_SOURCE);
}

/// A disk that is full, or an Undo that cannot be kept: the reasons stay as
/// they were, and the command does not say a change it did not keep.
#[cfg(unix)]
#[test]
fn a_failed_write_keeps_the_reasons() {
    let p = project("p1-full");
    let list = ".studio/overrides.json";
    // Just under a block, so that one more entry of a log goes over it.
    let size = |pad: usize| {
        plant(&p, &[waiting(1, "route", &"x".repeat(pad))]);
        std::fs::metadata(p.path(list)).unwrap().len()
    };
    let pad = (1..512).find(|n| size(*n) % 512 > 500).unwrap();
    let blocks = size(pad).div_ceil(512).to_string();
    // Makes the lock and the folder it is in.
    by_person(&p, "Pat", &["confirm-reason", "o-1"]);
    ran(&p, &["undo"]);
    size(pad);
    let before = bytes(&p);

    let whole = mr_command(
        p.root(),
        false,
        &["confirm-reason", "o-1", "--person", "Pat"],
    );
    let mut c = std::process::Command::new("sh");
    c.args(["-c", "trap '' XFSZ; ulimit -f \"$0\"; exec \"$@\"", &blocks])
        .arg(whole.get_program())
        .args(whole.get_args());
    for (k, v) in whole.get_envs() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    let o = c.env("STUDIO_TERMINAL", "1").output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("too large"), "{o:?}");
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(before == bytes(&p), "the full disk took the reasons");
    assert_eq!(state(&p, "o-1"), "to confirm");

    // A file where the step's folder goes: the records can be written, and the
    // Undo cannot.
    let step = p.path(".studio/undo/0");
    std::fs::remove_dir_all(&step).unwrap();
    std::fs::write(&step, "").unwrap();
    let (code, out, err) = person(&p, "Pat", &["confirm-reason", "o-1"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(before == bytes(&p), "confirmed with no Undo, and an error");
}

/// the spec section 10, in help and README; the list of 7.3, the four things of
/// 2.4, the agents' part and the older Studio of section 11 in the README.
#[test]
fn help_and_readme_name_every_new_command() {
    const COMMANDS: [&str; 13] = [
        "reasons",
        "confirm-reason",
        "look-again",
        "change-reason",
        "may",
        "wish",
        "wishes",
        "wish-change",
        "wish-done",
        "wish-withdraw",
        "wish-open",
        "changed",
        "hand-over",
    ];
    const EXIT: &str = "3 it needs a reason, a confirmation or a decision";
    let o = studio().arg("--help").output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    let help = String::from_utf8(o.stdout).unwrap();
    let lines: Vec<&str> = include_str!("../help_lines.txt").lines().collect();
    assert_eq!(lines.len(), 17, "{lines:?}");
    for line in lines {
        assert!(help.lines().any(|h| h == line), "help lacks {line:?}");
    }
    let readme = include_str!("../../../README.md");
    let words = readme.split_whitespace().collect::<Vec<_>>().join(" ");
    for c in COMMANDS {
        let listed = (help.lines().flat_map(|l| l.split(" | ")))
            .any(|l| l.trim_start().split(' ').next() == Some(c));
        assert!(listed, "help lacks {c}");
        assert!(
            words.contains(&format!("`{c}`")) || words.contains(&format!("`{c} ")),
            "README lacks `{c}`"
        );
    }
    for option in ["--person", "--agent"] {
        assert!(help.contains(option), "help lacks {option}");
        assert!(
            words.contains(&format!("`{option}")),
            "README lacks {option}"
        );
    }
    for said in [
        // What the check of looks cannot see (7.3).
        "whether a new colour is easy to read",
        "colours the wallet's program sets while it runs",
        "a warning the sample data does not show",
        "a warning that neither its words, its colour nor its name gives away",
        "windows of other sizes, larger text or another screen scale",
        "an animation",
        "a warning inside a picture",
        "a Continue button pushed out of sight",
        // What Studio cannot know (2.4).
        "says `I am a person`",
        "takes the agent marks out of its environment and gives itself a terminal",
        "taken out of `.studio/overrides.json` by hand is gone from the list",
        "the reason is the person's; who made the change is not known",
        // The agents' part.
        "give your name with `--agent` or `STUDIO_AGENT`, and never answer as a person",
        // Section 11.
        "Do not open a project of this Studio with an older one again",
        EXIT,
    ] {
        assert!(words.contains(said), "README lacks {said:?}");
    }
    assert!(help.contains(EXIT), "{help}");

    // The exit codes of section 10, on the new commands.
    let p = s7_project("p18-exit");
    let (words, _, funds) = funds_warning(&p);
    let code = |args: &[&str]| person(&p, "Pat", args).0;
    assert_eq!(code(&["reasons"]), 0);
    assert_eq!(code(&["wishes"]), 0);
    assert_eq!(code(&["may", "text", &words, "ok"]), 3, "{funds}");
    assert_eq!(code(&["confirm-reason", "o-99"]), 1);
    assert_eq!(code(&["wish-done", "w-9"]), 1);
    by_agent(&p, "Bot", &["text", &words, "ok", "--override", "why"]);
    // A confirmation, then a decision, stops the hand-over.
    assert_eq!(code(&["hand-over"]), 3);
    by_person(&p, "Pat", &["confirm-reason", field(&records(&p)[0], "id")]);
    hand(&p, SAVE_LOAD, "// by hand\n");
    assert_eq!(code(&["hand-over"]), 3);
    // The core: exit 2.
    let core = core_project(
        "p18-core",
        "pub const P0_FIXTURE: &str = \"Fixture words of the core\";\n",
    );
    let ids = found(&core, "Fixture words of the core", CORE_WORDS);
    let (code, out, err) = at_env(&core, &[], &["may", "text", &ids[0], "New words"]);
    assert_eq!(code, 2, "{out}{err}");
}

/// The records are written beside their file and renamed into its place, so
/// that a stop in the middle leaves the old ones whole.
#[cfg(unix)]
#[test]
fn a_change_of_a_reason_writes_beside_and_renames() {
    let p = project("p1-beside");
    plant(&p, &[waiting(1, "route", "why")]);
    let list = p.path(".studio/overrides.json");
    // A second name for the file as it is: writing into the file changes what
    // is read here, renaming a new one over it does not.
    let kept = p.path("kept.json");
    std::fs::hard_link(&list, &kept).unwrap();
    let was = std::fs::read(&list).unwrap();
    by_person(&p, "Pat", &["confirm-reason", "o-1"]);
    assert_ne!(std::fs::read(&list).unwrap(), was);
    assert!(
        std::fs::read(&kept).unwrap() == was,
        "written into the file that was there"
    );
    let beside = p.path(".studio/undo/reasons.new");
    assert!(!beside.exists());
    // What cannot be written beside it changes nothing.
    std::fs::create_dir(&beside).unwrap();
    let before = bytes(&p);
    let (code, out, err) = person(&p, "Pat", &["look-again", "o-1"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(before == bytes(&p));
    std::fs::remove_dir(&beside).unwrap();
    // A link in that place is not written through.
    let far = p.path("far.txt");
    std::fs::write(&far, "far").unwrap();
    std::os::unix::fs::symlink(&far, &beside).unwrap();
    let (code, out, err) = person(&p, "Pat", &["look-again", "o-1"]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(std::fs::read_to_string(&far).unwrap(), "far");
}

/// An Undo step that cannot be kept leaves nothing of itself, so that a full
/// disk has room again for the reasons as they were.
#[cfg(unix)]
#[test]
fn a_step_that_cannot_be_kept_leaves_nothing_of_itself() {
    let p = project("p1-step");
    plant(&p, &[waiting(1, "route", "why")]);
    // The last write of a step fails: a folder has the place of its file.
    let last = p.path(".studio/undo/at");
    std::fs::create_dir_all(&last).unwrap();
    let before = bytes(&p);
    let args = ["change-reason", "o-1", "--override", "x", "--agent", "Bot"];
    let (code, out, err) = at_env(&p, &[], &args);
    assert_eq!(code, 1, "{out}{err}");
    assert!(before == bytes(&p), "changed with no Undo, and an error");
    assert!(!p.path(".studio/undo/0").exists(), "half a step is left");
    std::fs::remove_dir(&last).unwrap();
    ran(&p, &args);
    ran(&p, &["undo"]);
    assert_eq!(field(&records(&p)[0], "reason"), "why");
}

/// A folder stands where the last write of an Undo step goes, so no step can be
/// written. `free_undo` takes it away again.
fn block_undo(p: &Project) {
    let at = p.path(".studio/undo/at");
    if at.is_file() {
        std::fs::rename(&at, p.path(".studio/undo/at.kept")).unwrap();
    }
    std::fs::create_dir_all(&at).unwrap();
}

fn free_undo(p: &Project) {
    let at = p.path(".studio/undo/at");
    std::fs::remove_dir(&at).unwrap();
    let kept = p.path(".studio/undo/at.kept");
    if kept.is_file() {
        std::fs::rename(kept, at).unwrap();
    }
}

/// The names in `.studio/undo/`.
fn undo_names(p: &Project) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(p.path(".studio/undo"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// `args` fail for want of an Undo step, and say so; no file is changed.
fn not_made(p: &Project, args: &[&str]) {
    let before = bytes(p);
    let (code, out, err) = at_env(p, &[], args);
    let said = format!("{out}{err}");
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("Not made: “"), "{said}");
    assert!(said.contains("every file is as it was before"), "{said}");
    assert!(before == bytes(p), "changed, with no Undo");
}

#[cfg(unix)]
#[test]
fn an_edit_whose_undo_step_cannot_be_written_is_not_made() {
    let p = project("undo-new");
    block_undo(&p);
    let args = ["new-screen", "Lobby", "--override", "try"];
    not_made(&p, &args);
    assert!(!p.path(".studio/undo/0").exists(), "half a step is left");
    free_undo(&p);
    ran(&p, &args);
    ran(&p, &["undo"]);
}

/// And the steps that could be redone stay.
#[cfg(unix)]
#[test]
fn an_edit_of_one_file_that_is_not_made_keeps_the_history() {
    let p = project("undo-one");
    let (id, _) = slint_words(&p, SEND, false);
    ran(&p, &["text", &id, "First words", "--override", "t"]);
    ran(&p, &["text", &id, "Second words", "--override", "t"]);
    ran(&p, &["undo"]);
    let names = undo_names(&p);
    block_undo(&p);
    not_made(&p, &["text", &id, "Third words", "--override", "t"]);
    free_undo(&p);
    assert_eq!(undo_names(&p), names);
    ran(&p, &["redo"]);
    let source = std::fs::read_to_string(p.path(SEND)).unwrap();
    assert!(source.contains("Second words"), "the redo step is lost");
}

#[cfg(unix)]
#[test]
fn an_edit_that_takes_a_file_away_is_not_made_without_its_undo_step() {
    let p = project("undo-gone");
    ran(&p, &["new-screen", "Lobby", "--override", "try"]);
    let file = p.path("crates/mr-gui-ui/ui/yours/lobby.slint");
    assert!(file.is_file());
    let args = ["delete-screen", "your-lobby", "--override", "try"];
    block_undo(&p);
    not_made(&p, &args);
    free_undo(&p);
    ran(&p, &args);
    assert!(!file.exists());
    ran(&p, &["undo"]);
    assert!(file.is_file());
}

#[cfg(unix)]
#[test]
fn a_load_whose_undo_step_cannot_be_written_is_not_made() {
    let p = project("undo-load");
    let (id, _) = slint_words(&p, SEND, false);
    ran(&p, &["save", "v1"]);
    ran(&p, &["text", &id, "First words", "--override", "t"]);
    let names = undo_names(&p);
    let args = ["load", "v1", "--override", "t"];
    block_undo(&p);
    not_made(&p, &args);
    free_undo(&p);
    assert_eq!(undo_names(&p), names);
    ran(&p, &args);
}

/// An undo or a redo is made with its place in the history, or not at all.
#[cfg(unix)]
#[test]
fn an_undo_whose_place_cannot_be_written_is_not_made() {
    let p = project("undo-place");
    ran(&p, &["new-screen", "Lobby", "--override", "try"]);
    for way in ["undo", "redo"] {
        // A folder stands where the new place is written.
        let new = p.path(".studio/undo/at.new");
        std::fs::create_dir(&new).unwrap();
        not_made(&p, &[way]);
        std::fs::remove_dir(&new).unwrap();
        ran(&p, &[way]);
    }
}

#[cfg(unix)]
#[test]
fn an_undo_of_which_one_file_cannot_be_written_is_not_made() {
    use std::os::unix::fs::PermissionsExt as _;
    let p = project("undo-locked");
    ran(&p, &["new-screen", "Lobby", "--override", "try"]);
    let host = p.path("crates/mr-gui-ui/ui/yours/host.slint");
    let set = |m| std::fs::set_permissions(&host, std::fs::Permissions::from_mode(m)).unwrap();
    for way in ["undo", "redo"] {
        set(0o444);
        not_made(&p, &[way]);
        set(0o644);
        ran(&p, &[way]);
    }
}

fn shared_field(name: &str) -> (Project, String, [String; 3]) {
    use studio_engine::yours;
    let p = project(name);
    yours::new_screen(&p, "Backup check").unwrap();
    let title = by_words(&p, "yours/backup-check.slint", "Backup check");
    let field = yours::add_piece(&p, &title, "field", yours::Place::After)
        .unwrap()
        .address
        .unwrap();
    let label = in_comp(
        &Tree::load(&p).unwrap(),
        "GuardedField",
        "text",
        "root.label",
    );
    let chain = [MINE.to_owned(), field, label.clone()];
    (p, title, chain)
}

/// An edit of two writes that is not made takes back its own first write, never
/// what another program wrote between the two.
#[test]
fn an_edit_of_two_writes_takes_back_only_its_own() {
    use studio_engine::{ops, own};
    let (p, title, chain) = shared_field("two-writes");
    let label = chain[2].clone();
    for made in [false, true] {
        let steps = studio_engine::journal::at(&p);
        let note = format!("from another program {made}");
        let other = std::cell::RefCell::new(None::<std::process::Child>);
        let done = own::here(&p, &chain, own::Aim::Look(&label), |p, h| {
            assert!(h.copied());
            // It gets its turn at once, or waits until this edit is whole.
            let mut c = mr_command(p.root(), false, &["note", &title, &note])
                .spawn()
                .unwrap();
            for _ in 0..50 {
                if c.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            *other.borrow_mut() = Some(c);
            if !made {
                return Err(studio_engine::StudioError("asks for a reason".into()));
            }
            let look = ops::NewStyle {
                size: Some(17.0),
                ..ops::NewStyle::default()
            };
            ops::set_style(p, &h.address(&label), &look, false)
        });
        assert!(other.take().unwrap().wait().unwrap().success());
        assert_eq!(done.is_ok(), made);
        let says: Vec<String> = ops::notes(&p).into_iter().map(|n| n.text).collect();
        assert!(says.contains(&note), "the other program's edit is gone");
        // The edit, when it is made, is one Undo step, and the other edit one.
        assert_eq!(
            studio_engine::journal::at(&p),
            steps + 1 + usize::from(made)
        );
        while studio_engine::journal::at(&p) > steps {
            ops::undo(&p).unwrap();
        }
    }
}

/// A second writer must still wait after the style change, until the edit
/// has combined its copy and style into one Undo step.
#[test]
fn two_writes_keep_the_turn_until_the_steps_are_combined() {
    use studio_engine::{journal, ops, own};
    let (p, title, chain) = shared_field("two-writes-end");
    let label = &chain[2];
    let before = bytes(&p);
    let at = journal::at(&p);
    let note = "after the style change";
    let write_note = || {
        ran(&p, &["note", &title, note]);
    };
    let mut waited = false;
    own::here(&p, &chain, own::Aim::Look(label), |edit, h| {
        assert!(h.copied());
        let look = ops::NewStyle {
            size: Some(17.0),
            ..ops::NewStyle::default()
        };
        let result = ops::set_style(edit, &h.address(label), &look, false)?;
        assert_eq!(journal::at(edit), at + 2);
        // An independently opened file tests the precise boundary without a
        // sleep. Let the command take the first turn available to it.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(p.path(".studio/undo/lock"))
            .unwrap();
        match file.try_lock() {
            Ok(()) => {
                drop(file);
                write_note();
            }
            Err(std::fs::TryLockError::WouldBlock) => waited = true,
            Err(e) => panic!("checking the second writer: {e}"),
        }
        Ok(result)
    })
    .unwrap();
    if waited {
        write_note();
    }
    assert_eq!(journal::at(&p), at + 2);
    assert!(ops::notes(&p).iter().any(|n| n.text == note));
    ops::undo(&p).unwrap();
    assert!(!ops::notes(&p).iter().any(|n| n.text == note));
    assert!(
        waited,
        "another writer got in before the two steps were combined"
    );
    ops::undo(&p).unwrap();
    assert!(bytes(&p) == before, "Undo left part of the edit behind");
}
