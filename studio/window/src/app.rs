//! The edited app: built in the project, run as a program of its own, spoken
//! to in JSON lines.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use studio_engine::Project;
use studio_engine::projects::run_dir;
pub use studio_engine::shots::{build, program};

pub struct App {
    child: Child,
}

/// Hold the project for this window while it runs.
pub fn only(p: &Project) -> Result<std::fs::File, String> {
    let d = run_dir(p);
    let f = std::fs::create_dir_all(&d)
        .and_then(|()| std::fs::File::create(d.join("window.lock")))
        .map_err(|e| format!("{}: {e}", d.display()))?;
    f.try_lock()
        .map_err(|_| "Studio is already open on this project.".to_owned())?;
    Ok(f)
}

impl App {
    /// Start it; `hear` gets everything it says, and `{"ev": "gone"}` last.
    pub fn start(
        p: &Project,
        program: &Path,
        hear: impl Fn(Value) + Send + 'static,
    ) -> std::io::Result<App> {
        // Folders of its own: the holder's settings, profiles and node are
        // never looked at.
        let home = run_dir(p).join("home");
        let mut c = Command::new(program);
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
        // The display's key is looked for in the home folder.
        if std::env::var_os("XAUTHORITY").is_none()
            && let Some(h) = std::env::var_os("HOME")
        {
            let f = Path::new(&h).join(".Xauthority");
            if f.is_file() {
                c.env("XAUTHORITY", f);
            }
        }
        let log = std::fs::File::create(run_dir(p).join("app.log"))?;
        let mut child = c
            .env("SLINT_LIVE_PREVIEW", "1")
            .current_dir(p.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()?;
        if let Some(out) = child.stdout.take() {
            let started = std::thread::Builder::new().spawn(move || {
                // The window also needs the final event if the reader stops.
                crate::work::attempt(|| {
                    for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                        if let Ok(v) = serde_json::from_str(&l) {
                            hear(v);
                        }
                    }
                });
                hear(json!({"ev": "gone"}));
            });
            if let Err(e) = started {
                App { child }.stop();
                return Err(e);
            }
        }
        Ok(App { child })
    }

    pub fn send(&mut self, v: &Value) -> bool {
        self.child
            .stdin
            .as_mut()
            .is_some_and(|i| writeln!(i, "{v}").and_then(|()| i.flush()).is_ok())
    }

    pub fn stop(&mut self) {
        self.send(&json!({"cmd": "quit"}));
        self.child.stdin.take();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(2) {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
