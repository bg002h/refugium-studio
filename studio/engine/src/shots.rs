//! Pictures for the exports: Studio's app (the wallet running from the
//! project's source with sample data) is started once more, shows each screen
//! asked for, frames the part and writes a picture of its window. It opens on
//! the display for the seconds this takes and goes again.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::Project;
use crate::copy::Seen;
use crate::export::Shot;
use crate::projects::run_dir;
use crate::screens::Screen;

/// The app Studio's window builds for a project.
pub fn program(p: &Project) -> PathBuf {
    run_dir(p).join("mr-studio-app")
}

type Got = std::result::Result<Option<String>, String>;

/// Take the pictures. Each gets `Ok` (with a remark to print beside it) or why
/// there is none.
pub fn take(p: &Project, shots: &[Shot]) -> Vec<Got> {
    let mut got: Vec<Got> = vec![Err("the app took no picture".into()); shots.len()];
    // The wallet's own screens are shown by the wallet's own app.
    for base in [true, false] {
        let (at, some): (Vec<usize>, Vec<Shot>) = shots
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, s)| s.base == base)
            .unzip();
        if some.is_empty() {
            continue;
        }
        let taken = display()
            .and_then(|()| if base { wallet(p) } else { own(p) })
            .and_then(|(prog, root)| run(p, &prog, &root, &some));
        let taken = taken.unwrap_or_else(|e| some.iter().map(|_| Err(e.clone())).collect());
        for (i, g) in at.into_iter().zip(taken) {
            got[i] = g;
        }
    }
    got
}

fn display() -> std::result::Result<(), String> {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err("there is no display to show the app on".into());
    }
    Ok(())
}

/// The project's app, and the source it shows.
fn own(p: &Project) -> std::result::Result<(PathBuf, PathBuf), String> {
    let prog = program(p);
    if !prog.is_file() {
        return Err(
            "Studio's app is not built for this project yet: open the project in Studio once"
                .into(),
        );
    }
    Ok((prog, p.root().to_owned()))
}

/// The app as the project's base commit has it, and a copy of that source:
/// made once for a base commit, which takes some minutes.
fn wallet(p: &Project) -> std::result::Result<(PathBuf, PathBuf), String> {
    let commit = p
        .base()
        .ok_or("the project names no base commit to show the wallet's screen from")?;
    let dir = run_dir(p).join("wallet");
    let (src, prog, mark) = (
        dir.join("src"),
        dir.join("mr-studio-app"),
        dir.join("commit"),
    );
    if prog.is_file() && std::fs::read_to_string(&mark).is_ok_and(|m| m == commit) {
        return Ok((prog, src));
    }
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    if src.exists() {
        std::fs::remove_dir_all(&src).map_err(failed)?;
    }
    std::fs::create_dir_all(&src).map_err(failed)?;
    let index = dir.join("index");
    let prefix = format!("--prefix={}/", src.display());
    for args in [
        vec!["read-tree", commit],
        vec!["checkout-index", "-a", "-f", &prefix],
    ] {
        let o = Command::new("git")
            .arg("-C")
            .arg(p.root())
            .args(&args)
            .env("GIT_INDEX_FILE", &index)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .output()
            .map_err(|e| format!("git could not be started: {e}"))?;
        if !o.status.success() {
            return Err(format!(
                "the wallet's source could not be taken out: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ));
        }
    }
    let target = run_dir(p).join("target");
    let o = Command::new("cargo")
        .current_dir(src.join("studio"))
        .args(["build", "-q", "--locked", "-p", "studio-app"])
        .env("CARGO_TARGET_DIR", &target)
        .env("SLINT_LIVE_PREVIEW", "1")
        .output()
        .map_err(|e| format!("cargo could not be started: {e}"))?;
    if !o.status.success() {
        let log = dir.join("build.log");
        let _ = std::fs::write(&log, &o.stderr);
        return Err(format!(
            "the wallet's own app did not build (what cargo said is in {})",
            log.display()
        ));
    }
    std::fs::copy(target.join("debug/mr-studio-app"), &prog).map_err(failed)?;
    std::fs::write(&mark, commit).map_err(failed)?;
    Ok((prog, src))
}

/// What the project's app shows of the screen `s` now: the parts and the words
/// a copy of it keeps. An error says in plain words why it cannot be asked.
pub fn seen(p: &Project, s: &Screen) -> std::result::Result<Seen, String> {
    let (prog, root) = own(p)?;
    display()?;
    let built = std::fs::metadata(&prog).and_then(|m| m.modified()).ok();
    let changed = p
        .manifest()
        .words
        .dirs
        .iter()
        .filter_map(|d| newest(&p.path(d)))
        .max();
    if changed > built {
        return Err(
            "Studio's app is older than the words in the program: open the project in Studio once"
                .into(),
        );
    }
    let mut app = Driven::start(p, &prog, &root)?;
    app.send(json!({"cmd": "go", "id": s.id, "route": s.route, "needs": s.needs}));
    let shown = app
        .wait("shown", 30)
        .ok_or("the app did not show the screen")?;
    if shown["route"].as_str() != Some(s.route.as_str()) {
        return Err(
            "Studio's app is older than the screen: open the project in Studio once".into(),
        );
    }
    app.send(json!({"cmd": "seen", "from": s.id, "name": ""}));
    let said = app.wait("seen", 30);
    app.quit();
    said.and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| "the app did not say what it shows".into())
}

/// The newest change of a file under `d`.
fn newest(d: &Path) -> Option<std::time::SystemTime> {
    std::fs::read_dir(d)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            if m.is_dir() {
                newest(&e.path())
            } else {
                m.modified().ok()
            }
        })
        .max()
}

/// The app, started and ready, spoken to in JSON lines.
struct Driven {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<Value>,
}

impl Driven {
    fn send(&mut self, v: Value) {
        // One that is gone answers nothing, which the wait then says.
        let _ = self
            .stdin
            .as_mut()
            .map(|i| writeln!(i, "{v}").and_then(|()| i.flush()));
    }

    fn wait(&self, ev: &str, secs: u64) -> Option<Value> {
        let end = Instant::now() + Duration::from_secs(secs);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(left) {
                Ok(v) if v["ev"] == ev => return Some(v),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn quit(mut self) {
        self.send(json!({"cmd": "quit"}));
        self.stdin.take();
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn start(p: &Project, prog: &Path, root: &Path) -> std::result::Result<Driven, String> {
        // Folders of its own, as when the window starts it: the holder's settings,
        // profiles and node are never looked at.
        let home = run_dir(p).join("home");
        let mut c = Command::new(prog);
        for (k, d) in [
            ("HOME", ""),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "share"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
        ] {
            let d = home.join(d);
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            c.env(k, d);
        }
        if std::env::var_os("XAUTHORITY").is_none()
            && let Some(h) = std::env::var_os("HOME")
        {
            let f = Path::new(&h).join(".Xauthority");
            if f.is_file() {
                c.env("XAUTHORITY", f);
            }
        }
        let log = std::fs::File::create(run_dir(p).join("shots.log")).map_err(|e| e.to_string())?;
        let mut child = c
            .env("SLINT_LIVE_PREVIEW", "1")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|e| format!("Studio's app could not be started: {e}"))?;
        let (tx, rx) = mpsc::channel::<Value>();
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || {
                for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str(&l) {
                        let _ = tx.send(v);
                    }
                }
            });
        }
        let stdin = child.stdin.take();
        let mut app = Driven { child, stdin, rx };
        if app.wait("ready", 90).is_none() {
            let _ = app.child.kill();
            let _ = app.child.wait();
            return Err(format!(
                "Studio's app did not start (what it said is in {})",
                run_dir(p).join("shots.log").display()
            ));
        }
        // As wide as the window shows it, and taller, so that more of a long
        // screen is in the picture.
        app.send(json!({"cmd": "size", "w": 1240, "h": 1240}));
        app.send(json!({"cmd": "mode", "edit": false}));
        Ok(app)
    }
}

/// An app still there when it is let go of goes with it.
impl Drop for Driven {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn run(
    p: &Project,
    prog: &Path,
    root: &Path,
    shots: &[Shot],
) -> std::result::Result<Vec<Got>, String> {
    let mut app = Driven::start(p, prog, root)?;
    let mut out = vec![];
    for s in shots {
        app.send(json!({"cmd": "go", "id": s.id, "route": s.route, "needs": s.needs}));
        let Some(shown) = app.wait("shown", 30) else {
            out.push(Err("the app did not show the screen".into()));
            continue;
        };
        let route = shown["route"].as_str().unwrap_or("");
        if route != s.route {
            out.push(Err(format!(
                "the app showed “{route}”, not this screen: Studio's app is older than the screen; open the project in Studio once to build it again"
            )));
            continue;
        }
        // A screen's parts arrive over a moment: take the picture after that.
        std::thread::sleep(Duration::from_millis(1500));
        app.send(
            json!({"cmd": "shot","address": s.address.clone().unwrap_or_default(),
            "out": s.out.display().to_string()}),
        );
        out.push(match app.wait("shot", 30) {
            None => Err("the app took no picture".into()),
            Some(v) => match v["problem"].as_str() {
                Some(e) => Err(e.to_owned()),
                None => Ok(v["remark"].as_str().map(str::to_owned)),
            },
        });
    }
    app.quit();
    Ok(out)
}
