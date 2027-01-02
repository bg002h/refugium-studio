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

/// Build the app in the project: its path is in the program, which is how it
/// knows which source to show and watch.
pub fn build(p: &Project) -> std::result::Result<PathBuf, String> {
    let target = p
        .preview_target
        .clone()
        .unwrap_or_else(|| run_dir(p).join("target"));
    let o = Command::new("cargo")
        .current_dir(p.root().join("studio"))
        .args(["build", "-q", "--locked", "-p", "studio-app"])
        .env("CARGO_TARGET_DIR", &target)
        .env("SLINT_LIVE_PREVIEW", "1")
        .output()
        .map_err(|e| format!("cargo could not be started: {e}"))?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).into_owned();
        let _ = std::fs::create_dir_all(run_dir(p));
        let log = run_dir(p).join("build.log");
        let _ = std::fs::write(&log, &e);
        let first = e.lines().find(|l| l.starts_with("error")).unwrap_or("");
        let why = if crate::check::failed_in_source(p, &e) {
            String::new()
        } else {
            format!("{}. ", crate::check::NOT_THE_EDIT)
        };
        return Err(format!("{why}{first} (all of it: {})", log.display()));
    }
    let to = program(p);
    let made = target.join("debug/mr-studio-app");
    std::fs::create_dir_all(run_dir(p))
        .and_then(|()| {
            // A running program's file can't be written, but it can be replaced.
            let new = to.with_extension("new");
            std::fs::copy(&made, &new)?;
            std::fs::rename(&new, &to)
        })
        .map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(to)
}

/// Whether the app is missing, or older than any Rust source it is built from.
/// (The screens' own source it reads as it runs.)
pub(crate) fn stale(p: &Project, prog: &Path) -> bool {
    let Ok(built) = std::fs::metadata(prog).and_then(|m| m.modified()) else {
        return true;
    };
    ["crates", "studio/app/src", "studio/engine/src"]
        .iter()
        .any(|d| newer_rust(&p.path(d), built))
}

/// Whether a Rust file under `d` is newer than `built`, or one came or went
/// since. A folder that cannot be read counts as newer.
fn newer_rust(d: &Path, built: std::time::SystemTime) -> bool {
    let Ok(all) = std::fs::read_dir(d) else {
        return true;
    };
    let newer = |f: &Path| {
        std::fs::metadata(f)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t > built)
    };
    let mut rust = false;
    for e in all.flatten() {
        let f = e.path();
        if f.is_dir() {
            if newer_rust(&f, built) {
                return true;
            }
        } else if f.extension().is_some_and(|x| x == "rs") {
            rust = true;
            if newer(&f) {
                return true;
            }
        }
    }
    rust && newer(d)
}

/// Folders of its own for the app: the holder's settings, profiles and node are
/// never looked at.
pub(crate) fn own_home(p: &Project, c: &mut Command) -> std::io::Result<()> {
    let home = run_dir(p).join("home");
    for (k, d) in [
        ("HOME", ""),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "share"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        let d = home.join(d);
        std::fs::create_dir_all(&d)?;
        c.env(k, d);
    }
    Ok(())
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
pub(crate) fn wallet(p: &Project) -> std::result::Result<(PathBuf, PathBuf), String> {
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
    // What comes in slowly is there by then.
    std::thread::sleep(Duration::from_millis(1500));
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
        // As when the window starts it.
        let mut c = Command::new(prog);
        own_home(p, &mut c).map_err(|e| e.to_string())?;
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

/// How a fresh copy of a screen compares with the screen it was made from.
#[derive(Debug, Default)]
pub struct Alike {
    pub id: String,
    /// How many of a thousand points of the picture differ.
    pub off: u64,
    /// How many of a hundred points differ in the square where most do.
    pub spot: u64,
    /// What the copy says it does not have as the wallet shows it.
    pub named: Vec<String>,
    /// What a work order of the untouched copy lists.
    pub changes: Vec<String>,
    pub problem: Option<String>,
}

/// So many of a thousand points may differ: the edge of a letter half a point off.
pub const ALIKE: u64 = 20;

/// So many of a hundred points of one square may differ: other words, but no
/// part gone.
pub const SPOT: u64 = 50;

/// Copy every screen that shows something (or those of `ids`), as the window
/// does, and hold a picture of the copy against one of the screen. Each copy
/// is taken back again. The pictures go to `out`.
pub fn copies_alike(
    p: &Project,
    ids: &[String],
    out: &Path,
    mut each: impl FnMut(&Alike),
) -> crate::Result<()> {
    let t = crate::slint_tree::Tree::load(p)?;
    let all = crate::screens::list(p, &t)?;
    let (prog, root) = own(p).map_err(crate::StudioError)?;
    display().map_err(crate::StudioError)?;
    std::fs::create_dir_all(out)?;
    let mut app = Driven::start(p, &prog, &root).map_err(crate::StudioError)?;
    for s in all.iter().filter(|s| !s.empty && !s.yours) {
        if !ids.is_empty() && !ids.contains(&s.id) {
            continue;
        }
        let mut a = Alike {
            id: s.id.clone(),
            ..Alike::default()
        };
        a.problem = one_alike(p, &mut app, s, out, &mut a).err();
        app.send(json!({"cmd": "changed"}));
        let _ = app.wait("reloaded", 40);
        each(&a);
    }
    app.quit();
    Ok(())
}

fn one_alike(
    p: &Project,
    app: &mut Driven,
    s: &Screen,
    out: &Path,
    a: &mut Alike,
) -> std::result::Result<(), String> {
    const NAME: &str = "The copy checked";
    let file = |end: &str| {
        let f = out.join(format!("{}-{end}.png", s.id.replace('/', "_")));
        f.display().to_string()
    };
    let size = |app: &mut Driven, w: f64, h: f64| {
        app.send(json!({"cmd": "size", "w": w, "h": h}));
        std::thread::sleep(Duration::from_millis(300));
    };
    size(app, 1240.0, 1240.0);
    app.send(json!({"cmd": "go", "id": s.id, "route": s.route, "needs": s.needs}));
    app.wait("shown", 30)
        .ok_or("the app did not show the screen")?;
    std::thread::sleep(Duration::from_millis(1500));
    app.send(json!({"cmd": "seen", "from": s.id, "name": ""}));
    let said = app
        .wait("seen", 60)
        .ok_or("the app did not say what it shows")?;
    let _ = std::fs::write(file("seen").replace(".png", ".json"), said.to_string());
    let seen: Seen = serde_json::from_value(said).map_err(|e| e.to_string())?;
    // A dialog is its card: what it lies over is no part of it.
    let whole = in_sight(&seen, &s.address).is_some_and(|r| r[2] >= 1000.0 && r[3] >= 1000.0);
    let dialog = s.kind == "dialog" && whole;
    let card = if dialog {
        card(&seen, &s.address)
    } else {
        // What a bar below the page covers of it is no part of it either.
        in_sight(&seen, &s.address)
    };
    app.send(json!({"cmd": "keep", "address": s.address, "in": card, "out": file("screen")}));
    let kept = app.wait("keep", 30).ok_or("no picture of the screen")?;
    if let Some(e) = kept["problem"].as_str() {
        return Err(e.to_owned());
    }
    let side = |v: &Value, i: usize| v["rect"][i].as_f64().unwrap_or(0.0);
    let (w, h) = (
        side(&kept, 2).min(1240.0 - side(&kept, 0)),
        side(&kept, 3).min(1240.0 - side(&kept, 1)),
    );
    let said = |e: crate::StudioError| e.0;
    crate::copy::copy_screen(p, &s.id, NAME, Some(&seen)).map_err(said)?;
    let names = crate::yours::names_in(p.manifest(), NAME).map_err(said)?;
    let comp = format!("{}#{}", names.file, names.comp);
    if let Ok(text) = std::fs::read_to_string(p.ui(&names.file)) {
        let _ = std::fs::write(file("source").replace(".png", ".slint"), text);
    }
    let mut look = || -> std::result::Result<(), String> {
        reaches_nothing(p, &names.file)?;
        app.send(json!({"cmd": "changed"}));
        a.named = crate::copy::not_as_shown(p, Some(&comp));
        a.changes = crate::export::differences(p, &names.route)
            .map_err(said)?
            .changes
            .into_iter()
            .map(|c| c.text)
            .collect();
        let v = app.wait("reloaded", 40).ok_or("the app did not reload")?;
        if v["new"].as_bool() != Some(true) {
            return Err("the app did not load the copy".into());
        }
        // A step's copy stands in a page of its own, with a margin.
        let step = s.kind == "step";
        let part = if step {
            format!("{comp}/0.0")
        } else {
            comp.clone()
        };
        let (mut w1, mut h1) = (w, h);
        if dialog {
            (w1, h1) = (1240.0, 1240.0);
        } else if step {
            (w1, h1) = (w + 64.0, 1240.0);
        }
        let card = card.filter(|_| dialog);
        // The display may take its time over a new size: look again before a
        // copy is called unlike its screen.
        for again in 0..4 {
            size(app, w1 + f64::from(again % 2), h1);
            size(app, w1, h1);
            app.send(json!({"cmd": "go", "id": names.route, "route": names.route, "needs": []}));
            app.wait("shown", 30)
                .ok_or("the app did not show the copy")?;
            std::thread::sleep(Duration::from_millis(1500));
            app.send(json!({"cmd": "against", "address": part, "in": card, "out": file("copy")}));
            let v = app.wait("against", 30).ok_or("no picture of the copy")?;
            if let Some(e) = v["problem"].as_str() {
                return Err(e.to_owned());
            }
            let n = |k: &str| v[k].as_u64().unwrap_or(0);
            a.off = (n("off") * 1000).div_ceil(n("of").max(1));
            a.spot = n("spot");
            if a.off <= ALIKE && a.spot <= SPOT {
                break;
            }
        }
        Ok(())
    };
    let looked = look();
    crate::ops::take_back(p).map_err(said)?;
    looked
}

/// A copy names no state of the wallet and calls none of its code.
fn reaches_nothing(p: &Project, file: &str) -> std::result::Result<(), String> {
    let t = crate::slint_tree::Tree::load(p).map_err(|e| e.0)?;
    let text = t.files.get(file).map_or("", |f| f.text.as_str());
    let calls = (t.elems.iter().filter(|e| e.file == file))
        .flat_map(|e| &e.handlers)
        .map(|h| text[h.body.clone()].trim())
        .find(|b| !b.contains("YourScreens."));
    let names = ["Bridge.", "<=>", "callback ", "in property", "out property"];
    let named = names.into_iter().find(|n| text.contains(n));
    match calls.or(named) {
        Some(x) => Err(format!("the copy reaches the wallet: {x}")),
        None => Ok(()),
    }
}

/// The place of a part in the window, where the parts of its screen around it
/// leave it to be seen.
fn in_sight(seen: &Seen, address: &str) -> Option<[f64; 4]> {
    let at = |a: &str| {
        let mut p = seen.parts.iter().filter(|p| p.at.iter().any(|x| x == a));
        p.next().map(|p| p.rect)
    };
    let mut r = at(address)?;
    let mut up = address;
    while let Some((a, _)) = up.rsplit_once(['.', '/']) {
        up = a;
        if let Some(o) = at(up) {
            let (x1, y1) = (
                (r[0] + r[2]).min(o[0] + o[2]),
                (r[1] + r[3]).min(o[1] + o[3]),
            );
            (r[0], r[1]) = (r[0].max(o[0]), r[1].max(o[1]));
            (r[2], r[3]) = (x1 - r[0], y1 - r[1]);
        }
    }
    (r[2] > 0.0 && r[3] > 0.0).then_some(r)
}

/// The place of a dialog's own parts in the window, the shade behind them left
/// out.
fn card(seen: &Seen, address: &str) -> Option<[f64; 4]> {
    let inside = |a: &String| {
        a.strip_prefix(address)
            .is_some_and(|r| r.is_empty() || r.starts_with('.'))
    };
    seen.parts
        .iter()
        .filter(|p| p.at.iter().any(inside))
        .map(|p| p.rect)
        .filter(|r| r[2] > 0.0 && r[3] > 0.0 && (r[2] < 1240.0 || r[3] < 1240.0))
        .filter(|r| r[0] >= 0.0 && r[1] >= 0.0)
        .map(|r| {
            [
                r[0],
                r[1],
                (r[0] + r[2]).min(1240.0),
                (r[1] + r[3]).min(1240.0),
            ]
        })
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .map(|r| [r[0], r[1], r[2] - r[0], r[3] - r[1]])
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
    let folder_in = crate::page::names_a_folder(p);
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
        let shot = app.wait("shot", 30);
        let remark = match &shot {
            None => Err("the app took no picture".into()),
            Some(v) => match v["problem"].as_str() {
                Some(e) => Err(e.to_owned()),
                None => Ok(v["remark"].as_str().map(str::to_owned)),
            },
        };
        // The rule of the page (the spec 6.3): no picture that shows a folder of
        // this computer.
        out.push(remark.and_then(|r| {
            app.send(json!({"cmd": "seen", "from": s.id, "name": ""}));
            let seen = app.wait("seen", 30);
            // None at all: the app was drawing itself anew just then.
            let texts = (seen.as_ref().and_then(|v| v["texts"].as_array()))
                .filter(|t| !t.is_empty())
                .ok_or("the app did not say what it shows")?;
            if (texts.iter()).any(|t| t["text"].as_str().is_some_and(&folder_in)) {
                return Err(crate::page::FOLDER.to_owned());
            }
            Ok(r)
        }));
    }
    app.quit();
    Ok(out)
}
