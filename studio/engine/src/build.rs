//! A normal binary of a saved version, beside its diff, flags and notes.

use std::collections::BTreeMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::project::{Project, Result, StudioError, err, git_in};
use crate::slint_tree::Tree;
use crate::{check, flags, hand, ops, overrides, texts, versions};

/// Where builds go.
pub fn builds_dir() -> PathBuf {
    std::env::var_os("STUDIO_BUILDS").map_or_else(
        || PathBuf::from("/scratch/cache/studio-builds"),
        PathBuf::from,
    )
}

/// The folder a version is built in, and its program.
pub struct Built {
    pub dir: PathBuf,
    pub program: PathBuf,
}

/// The zone check of a saved version, before anything is built: its last line,
/// or why nothing is built.
fn zoned(p: &Project, name: &str, commit: &str) -> Result<String> {
    let cmd = p.command();
    if let Some(base) = p.base()
        && p.git(&["merge-base", "--is-ancestor", base, commit])
            .is_err()
    {
        if name == "Original" {
            return Err(p.refuse(1, "Not built: “Original” is the wallet as it was, before the newest wallet source came into the project. Save a version and build that.".into()));
        }
        return Err(p.refuse(1, format!(
            "Not built: version “{name}” was saved before the newest wallet source came into the project. To build it, save what you have now as a version if you want it, run {cmd} load \"{name}\", then save it again and build it."
        )));
    }
    let checked = hand::zone_check_of(p, commit)
        .map_err(|e| p.refuse(1, format!("Not built: the zone check could not run ({e}).")))?;
    if checked.problems.is_empty() {
        return Ok(checked.last);
    }
    let problems = &checked.problems;
    let warned = |l: &str| -> Option<String> {
        let (path, _) = l.strip_prefix("WARNED ")?.rsplit_once(" (")?;
        Some(path.to_owned())
    };
    let reasonless = |l: &str| -> Option<String> {
        let (_, rest) = l.strip_prefix("REASON ")?.split_once(" (")?;
        let path = rest.strip_suffix("): the override has no reason")?;
        Some(path.to_owned())
    };
    let any = problems.iter().any(|l| warned(l).is_some());
    // Records without a reason and nothing else: `confirm` has nothing to
    // keep, so the way out is to write the reason into the record.
    let bare = problems.iter().all(|l| reasonless(l).is_some());
    let current = (any || bare) && versions::differing(p, commit)?.is_empty();
    let mut out = vec!["Not built: the zone check failed.".to_owned()];
    // Of an older version: what `load` does not bring, and the rest.
    let (mut odd, mut keeps) = (false, false);
    for (i, l) in problems.iter().enumerate() {
        out.push(l.clone());
        if !current {
            if let Some(path) = warned(l) {
                if hand::advice(p, commit, &path)?.starts_with("  To keep it") {
                    keeps = true;
                } else {
                    odd = true;
                    out.push(format!(
                        "  {path} is a link or a repository of its own, or only its permissions changed; load leaves it as you have it now."
                    ));
                }
            }
            continue;
        }
        let later = &problems[i + 1..];
        if let Some(path) = warned(l)
            && !later.iter().any(|m| warned(m).as_ref() == Some(&path))
        {
            out.push(hand::advice(p, commit, &path)?);
        }
        if bare
            && reasonless(l).is_some()
            && let Some(id) = l
                .strip_prefix("REASON ")
                .and_then(|r| r.split_once(" (").map(|x| x.0))
        {
            out.push(format!(
                "  Write its reason in .studio/overrides.json, in record {id}."
            ));
        }
    }
    if current {
        out.push(format!(
            "Then save the version again ({cmd} save \"{name}\") and build it."
        ));
    } else if any {
        let to = if keeps {
            "To keep these changes"
        } else {
            "To build it"
        };
        let other = if odd { "other " } else { "" };
        let confirm = if keeps {
            format!("then {cmd} confirm <path> --override \"WHY\" for each {other}path above, ")
        } else {
            String::new()
        };
        out.push(format!(
            "This version is not the project as it is now. {to}, save what you have now as a version if you want it, run {cmd} load \"{name}\", {confirm}then save it again and build it."
        ));
    } else if bare {
        out.push(format!(
            "  Version “{name}” is not the project as it is now. To see what to do, load it first, then build it again: {cmd} load \"{name}\""
        ));
    }
    let core = problems.iter().any(|l| l.starts_with("CORE "));
    Err(p.refuse(if core { 2 } else { 3 }, out.join("\n")))
}

/// How far a build is: the whole minutes it has taken, cargo's own count of
/// the parts that are done, and the part it began last.
pub fn progress_line(minutes: u64, done: Option<(u32, u32)>, part: &str) -> String {
    let time = match minutes {
        0 => "less than a minute".to_owned(),
        1 => "1 minute".to_owned(),
        n => format!("{n} minutes"),
    };
    let mut s = format!("Building the program: {time} so far");
    if let Some((done, all)) = done {
        s += &format!(", {done} of {all} parts done");
    }
    if !part.is_empty() {
        s += &format!(" (now {part})");
    }
    s
}

/// cargo's progress bar, `Building [==>   ] 3/9: a, b`: the parts done and all.
fn parts(line: &str) -> Option<(u32, u32)> {
    let (_, after) = line.strip_prefix("Building [")?.split_once("] ")?;
    let (done, rest) = after.split_once('/')?;
    let all: String = rest.chars().take_while(char::is_ascii_digit).collect();
    Some((done.trim().parse().ok()?, all.parse().ok()?))
}

/// What the build's own output says, line by line; `say` hears the progress at
/// each one and, when none comes, every few seconds, for the minutes.
fn follow(out: impl Read + Send + 'static, say: &mut dyn FnMut(&str)) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // The bar ends with a carriage return, the other lines with a new one.
        let mut line = vec![];
        for b in BufReader::new(out).bytes().map_while(|b| b.ok()) {
            if b != b'\n' && b != b'\r' {
                line.push(b);
            } else if tx.send(String::from_utf8_lossy(&line).into_owned()).is_ok() {
                line.clear();
            }
        }
        let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
    });
    let start = Instant::now();
    let (mut log, mut done, mut part, mut said) =
        (String::new(), None, String::new(), String::new());
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(l) => {
                let t = l.trim();
                if let Some(n) = parts(t) {
                    done = Some(n);
                } else {
                    if let Some(c) = t.strip_prefix("Compiling ") {
                        part = c.split(' ').next().unwrap_or("").to_owned();
                    }
                    if !t.is_empty() {
                        log.push_str(&l);
                        log.push('\n');
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return log,
        }
        if done.is_none() && part.is_empty() {
            continue;
        }
        let now = progress_line(start.elapsed().as_secs() / 60, done, &part);
        if now != said {
            say(&now);
            said = now;
        }
    }
}

/// Build a saved version. `say` is told each step in words.
pub fn build(p: &Project, name: &str, say: &mut dyn FnMut(&str)) -> Result<Built> {
    p.writable()?;
    p.classified()?;
    let name = versions::check_name(name)?;
    let commit = versions::commit_of(p, &name)?;
    // One copy and one target for all builds of a project. The lock of an edit
    // makes the folder, and is let go at once.
    drop(crate::journal::lock(p)?);
    let turn = std::fs::File::create(p.path(crate::project::STUDIO_DIR).join("undo/build-lock"))?;
    if turn.try_lock().is_err() {
        return err("A build is already running.");
    }
    let zone = zoned(p, &name, &commit)?;
    let out = builds_dir().join(&name);
    std::fs::create_dir_all(&out)?;
    say("Getting the source of this version ready");
    // Its own copy, so editing can go on; kept, so the next build is quick.
    let copy = p.root().parent().unwrap_or(p.root()).join(format!(
        ".build-{}",
        p.root().file_name().unwrap_or_default().to_string_lossy()
    ));
    let copy_s = copy.to_string_lossy().into_owned();
    if copy.join(".git").exists() {
        // Not opened yet: what an earlier build left may be of an older layout.
        git_in(&copy, &["checkout", "-q", "--force", "--detach", &commit])?;
        // Everything the version does not hold, also what git ignores.
        git_in(&copy, &["clean", "-ffdxq"])?;
    } else {
        p.git(&["worktree", "add", "-f", "-q", "--detach", &copy_s, &commit])?;
    }
    let c = Project::open_copy(&copy, p)?;
    let t = Tree::load(&c)?;
    stamp_title(&c, &t, &name)?;

    say("Building the program. This takes some minutes the first time");
    let target = crate::projects::run_dir(p).join("product");
    let commands = &c.manifest().commands;
    let mut child = Command::new(commands.build.first().map_or("", String::as_str))
        .current_dir(&copy)
        .args(commands.build.iter().skip(1))
        .env("CARGO_TARGET_DIR", &target)
        // A normal program: never the one that reads its screens from disk.
        .env_remove("SLINT_LIVE_PREVIEW")
        .env("CARGO_PROFILE_RELEASE_LTO", "off")
        .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16")
        .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "2")
        .env("CARGO_TERM_COLOR", "never")
        // The count of parts done, also into a pipe.
        .env("CARGO_TERM_PROGRESS_WHEN", "always")
        .env("CARGO_TERM_PROGRESS_WIDTH", "80")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| StudioError(format!("The build could not be started: {e}")))?;
    let log = child
        .stderr
        .take()
        .map_or_else(String::new, |e| follow(e, say));
    let ok = child.wait()?.success();
    std::fs::write(out.join("build.log"), &log)?;
    if !ok {
        let first = log.lines().find(|l| l.starts_with("error")).unwrap_or("");
        return err(format!(
            "The build failed: {first} (all of it is in {})",
            out.join("build.log").display()
        ));
    }
    let program = out.join(&commands.binary);
    // A running copy of the last build keeps its file.
    let fresh = out.join(format!(".{}.new", commands.binary));
    std::fs::copy(target.join("release").join(&commands.binary), &fresh)?;
    std::fs::rename(&fresh, &program)?;
    papers(p, &name, &commit, &zone, &out)?;
    say("Done");
    Ok(Built { dir: out, program })
}

/// Put "Studio build <name>" first in the window title, in the build's own
/// copy of the source.
fn stamp_title(c: &Project, t: &Tree, name: &str) -> Result<()> {
    let app = t
        .comp_named("AppWindow")
        .ok_or_else(|| StudioError("The app's window is not in the source.".into()))?;
    let root = &t.elems[t.comps[app].root];
    let Some(b) = root.binds.iter().find(|b| b.name == "title") else {
        return err("The app's window has no title to mark.");
    };
    let mut s = t.files[&root.file].text.clone();
    let was = s[b.value.clone()].to_owned();
    let mark = texts::slint_quote(&format!("Studio build {name} · "));
    s.replace_range(b.value.clone(), &format!("{mark} + ({was})"));
    let rel = c.ui_rel(&root.file);
    crate::journal::no_links(c, [rel.as_str()])?;
    std::fs::write(c.path(&rel), &s)?;
    check::check_ui(c, &BTreeMap::new())
}

/// The diff, the flags, the notes and the start script.
fn papers(p: &Project, name: &str, commit: &str, zone: &str, out: &Path) -> Result<()> {
    let c = versions::compare_with(p, "Original", Some(commit))?;
    std::fs::write(out.join("changes.diff"), &c.diff)?;
    let read = |f: String| -> String {
        p.git(&["show", &format!("{commit}:{f}")])
            .unwrap_or_default()
    };
    let fl: Vec<flags::Flag> = serde_json::from_str(&read(ops::flags_path())).unwrap_or_default();
    let no: Vec<flags::Note> = serde_json::from_str(&read(ops::notes_path())).unwrap_or_default();
    let mut r = format!("# Studio build “{name}”\n\nSource: commit {commit}\n\n## Edits\n\n");
    let list = |r: &mut String, v: Vec<String>| {
        if v.is_empty() {
            r.push_str("None.\n");
        }
        for l in v {
            // A second, small line (a flag's program code) stays under its own.
            let l = match l.split_once(flags::CODE_LINE) {
                Some((said, code)) => format!(
                    "{}\n  {}{}",
                    said.split_whitespace().collect::<Vec<_>>().join(" "),
                    flags::CODE_LINE.trim_start(),
                    code.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                None => l.split_whitespace().collect::<Vec<_>>().join(" "),
            };
            r.push_str(&format!("- {l}\n"));
        }
    };
    list(&mut r, c.only_second);
    r.push_str("\n## Flags: look at these before any of this goes into the product\n\n");
    list(
        &mut r,
        fl.iter()
            .map(|f| match f.text.split_once(flags::CODE_LINE) {
                Some((said, code)) => {
                    format!("{said} ({}){}{code}", f.address, flags::CODE_LINE)
                }
                None => format!("{} ({})", f.text, f.address),
            })
            .collect(),
    );
    let records: Vec<overrides::Record> =
        serde_json::from_str(&read(overrides::path())).unwrap_or_default();
    r.push_str("\n## Overrides: Warned edits made anyway, with the reason given\n\n");
    r.push_str(&overrides::report_list(&records));
    r.push_str(&format!("\n## Zone check\n\n{zone}\n"));
    r.push_str("\n## Notes\n\n");
    list(
        &mut r,
        no.iter()
            .map(|n| format!("{} ({})", n.text, n.address))
            .collect(),
    );
    r.push_str("\n## Changed files\n\n");
    list(&mut r, c.files);
    std::fs::write(out.join("report.md"), r)?;
    write_start(out, &p.manifest().commands.binary)?;
    Ok(())
}

/// The folders a started build looks in instead of the holder's: the variable
/// and the folder in the build's `data`.
const OWN: [(&str, &str); 5] = [
    ("HOME", "home"),
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_DATA_HOME", "share"),
    ("XDG_STATE_HOME", "state"),
    ("XDG_CACHE_HOME", "cache"),
];

/// The script that starts a build, in the build's folder.
pub fn write_start(out: &Path, binary: &str) -> Result<()> {
    let run = out.join("run.sh");
    let own: String = OWN
        .iter()
        .map(|(k, d)| format!("mkdir -p \"$here/data/{d}\"\nexport {k}=\"$here/data/{d}\"\n"))
        .collect();
    std::fs::write(
        &run,
        format!(
            r#"#!/usr/bin/env bash
# Start this Studio build with a home, settings and data of its own: it does not
# read or change those of your installed wallet, or look in your node's folder.
set -eu
here="$(cd "$(dirname "${{BASH_SOURCE[0]}}")" && pwd)"
# The display's key is looked for in the home folder.
if [ -z "${{XAUTHORITY:-}}" ] && [ -f "${{HOME:-}}/.Xauthority" ]; then
  export XAUTHORITY="$HOME/.Xauthority"
fi
{own}exec "$here/{binary}" "$@"
"#
        ),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// What *Start the build* runs.
pub fn start(dir: &Path) -> Result<Command> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    start_from(dir, var("HOME").as_deref(), var("XAUTHORITY").as_deref())
}

/// The same, from the given home and display key. The folders are given here
/// too: the script of an older build names no home.
pub fn start_from(dir: &Path, home: Option<&Path>, key: Option<&Path>) -> Result<Command> {
    let mut c = Command::new(dir.join("run.sh"));
    for (k, d) in OWN {
        let d = dir.join("data").join(d);
        std::fs::create_dir_all(&d)?;
        c.env(k, d);
    }
    let f = home.map(|h| h.join(".Xauthority"));
    if key.is_none()
        && let Some(f) = f.filter(|f| f.is_file())
    {
        c.env("XAUTHORITY", f);
    }
    Ok(c)
}
