//! The Studio window: screens, the selected part, art, review and versions.
//! The app being edited runs as a program of its own beside it.

mod app;
mod ask;
mod label;
mod look;
mod reasons_tab;
mod wish;
mod work;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use studio_engine::flags::Shown;
use studio_engine::ops::{self, Info, NewArt, NewStyle, Outcome, Spot};
use studio_engine::overrides::{self, ReviewRow};
use studio_engine::own::{self, Aim};
use studio_engine::screens::{self, Screen};
use studio_engine::seen::Seen;
use studio_engine::{
    Project, art, build, copy, export, handover, journal, page, projects, reach, shots, versions,
    wishes, yours, zones,
};
use work::{Cache, Job, Lists};

slint::include_modules!();

const AS_IS: &str = "as is";
const OWN: &str = "its own colours";
const WEIGHTS: [(&str, u32); 5] = [
    ("Light", 300),
    ("Normal", 400),
    ("Medium", 500),
    ("Semi-bold", 600),
    ("Bold", 700),
];
const SIDES: [&str; 3] = ["left", "center", "right"];

/// What to do when the app reports that it shows the new source.
#[derive(Default)]
struct After {
    say: String,
    warn: bool,
    select: Option<String>,
    /// A screen to go to.
    go: Option<String>,
}

/// The project as it is after a change, read on the worker's thread.
pub struct Fresh {
    stamp: String,
    seen: studio_engine::Result<Seen>,
    lists: studio_engine::Result<Lists>,
    /// Review's lines, when Review is what shows.
    review: Option<Vec<ReviewRow>>,
}

impl Fresh {
    fn read(p: &Project, c: &mut Cache, reviewing: bool) -> Self {
        Self {
            // Before the source is looked at: a change after it is seen later.
            stamp: journal::stamp(p),
            seen: Seen::of(p),
            lists: Lists::read(p, c),
            review: reviewing.then(|| overrides::review(p)),
        }
    }
}

/// Size, weight, colour, its number, side.
type StyleBoxes = (String, i32, i32, String, i32);
/// Width, side, colour, its number.
type ArtBoxes = (String, i32, i32, String);

/// The report writer with its progress callback.
type PageWriter = fn(&Project, &mut dyn FnMut(&str)) -> studio_engine::Result<page::Written>;

struct Drag {
    last: Instant,
    over: Option<(f32, f32)>,
}

struct Ui {
    win: StudioWindow,
    p: Project,
    jobs: Sender<Job>,
    /// How the app is built from the project's source.
    build: fn(&Project) -> Result<PathBuf, String>,
    app: Option<app::App>,
    /// Counts started apps, so a late word from an old one is dropped.
    run: u64,
    ready: bool,
    screens: Vec<Screen>,
    ways: HashMap<String, reach::Reach>,
    notes: Vec<studio_engine::flags::Note>,
    cur: String,
    selected: Option<String>,
    shown: Vec<Shown>,
    /// What the other copies of it in its row say.
    others: Vec<String>,
    gone: Vec<String>,
    /// What the parts beside it, and beside the parts around it, say now.
    near: Vec<(String, String)>,
    /// The parts around the selected one, from the window inwards, and those
    /// in it under the last click: address, name, place.
    trail: Vec<(String, String, Value)>,
    /// What the style and art boxes show: only what differs is changed.
    style_was: StyleBoxes,
    art_was: ArtBoxes,
    info: Option<String>,
    /// How often the lists were read again: a change was made.
    changes: u64,
    /// The row of old pages is open. Not kept: each start has it closed.
    old_open: bool,
    /// The part and the change the labels of the Part tab are for.
    may_for: Option<(String, u64)>,
    /// What the labels asked about, to ask again for another target.
    may_part: Option<label::Part>,
    may_gen: u64,
    wire_gen: u64,
    lib: Vec<art::Piece>,
    thumbs: HashMap<PathBuf, slint::Image>,
    picked: String,
    seen: Seen,
    stamp: String,
    busy: bool,
    edit_clock: Option<(Instant, &'static str)>,
    after: After,
    drag: Option<Drag>,
    /// Where the app's contents are on the display.
    place: Option<([f32; 2], f32, [f32; 2])>,
    /// Selected once its screen shows.
    then: Option<String>,
    /// The screen an edit makes, gone to once the app has it.
    goto: Option<String>,
    /// The screen asked for shows without a word of its own.
    quiet: bool,
    /// The app was just started; its first screen is on its way.
    starting: bool,
    look: (String, String),
    building: bool,
    exporting: bool,
    handed: Option<Arc<handover::Handed>>,
    /// The card `Hand it over` shows a stop that names reasons.
    hand_stop: bool,
    /// The page “What I changed” is being made.
    changing: bool,
    /// A late browser error belongs only to the page that opened it.
    page_run: u64,
    designs: Vec<DesignWindow>,
    /// The screen whose name the rename box holds.
    named: String,
    /// The wishes, or why they cannot be read.
    wishes: Result<Vec<studio_engine::wishes::Row>, String>,
    /// The screens whose wish for the whole shows on a funds screen.
    wish_funds: HashSet<String>,
    /// The same of the selected part.
    part_funds: bool,
    /// The files the Part card and the This screen card were drawn from.
    part_stamp: String,
    screen_stamp: String,
    /// The part the wish box's words are for.
    wished_part: String,
    /// The box to empty when the wish is written: that of the whole screen or
    /// of the part.
    wish_sent: Option<bool>,
    /// The open dialog.
    asking: Option<ask::Asking>,
    /// Where a person's name is kept for the next start.
    person_file: PathBuf,
    /// What an edit's caller moved before asking for it.
    prior: Option<ask::Before>,
    /// The screen each copy was made from, kept when the copy goes.
    came_from: HashMap<String, String>,
    /// Counts Reviews asked for, so a late answer is dropped.
    review_run: u64,
    /// The screens that can be put in the app's own screens.
    promotable: HashSet<String>,
    /// The Reasons tab.
    reasons: reasons_tab::Tab,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

/// Run `f` on the window's state, from the window's thread.
fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut u| u.as_mut().map(f)))
}

/// The same, later: callbacks may come while the state is in use.
fn later(f: impl FnOnce(&mut Ui) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with(f);
    });
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn rows<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// A stop as the card shows it: a line that names a reason carries its ID, and
/// so its `Go to it`.
fn stop_lines(said: &str, named: &[(String, String)]) -> Vec<LineRow> {
    said.lines()
        .map(|l| {
            let id = named.iter().find(|n| n.1 == l);
            line(l, id.map_or("", |n| &n.0), "")
        })
        .collect()
}

fn line(text: &str, address: &str, small: &str) -> LineRow {
    LineRow {
        text: text.into(),
        address: address.into(),
        small: small.into(),
    }
}

/// A flag: its words, and the program code on a small line of its own.
fn flag_row(text: &str, address: &str) -> LineRow {
    match text.split_once(studio_engine::flags::CODE_LINE) {
        Some((words, code)) => line(words, address, &format!("Program code: {code}")),
        None => line(text, address, ""),
    }
}

fn text_row(t: &ops::TextItem) -> TextRow {
    TextRow {
        id: (&t.id).into(),
        words: (&t.words).into(),
        when: (&t.when).into(),
        place: (&t.place).into(),
        program: t.program,
        core: t.core,
        all_core: false,
        places: rows(t.same.iter().map(|s| line(&s.place, &s.id, "")).collect()),
        unsure: t.unsure,
        count: t.same.len() as i32,
        values: t
            .values
            .iter()
            .map(|v| format!("{{{}}}", v.trim_matches(['{', '}'])))
            .collect::<Vec<_>>()
            .join(", ")
            .into(),
    }
}

impl Ui {
    fn g(&self) -> Studio<'_> {
        self.win.global::<Studio>()
    }

    fn refuse_words(&self, id: &str) {
        let g = self.g();
        for model in [g.get_texts(), g.get_placeholders()] {
            // Recreate just the refused editor. Assigning its old text alone
            // leaves the paste in TextEdit's own undo and redo history.
            let Some(rows) = model.as_any().downcast_ref::<VecModel<TextRow>>() else {
                continue;
            };
            for (i, row) in rows.iter().enumerate() {
                if row.id == id || (row.unsure && row.places.iter().any(|p| p.address == id)) {
                    rows.remove(i);
                    rows.insert(i, row);
                }
            }
        }
        self.say(
            "Those look like seed words or a secret key. The previous words are back.",
            true,
        );
    }

    /// What happened to the project as it was opened.
    fn opened(&mut self, said: &str) {
        eprintln!("{said}");
        let g = self.g();
        g.set_news(said.into());
        // A newer source that stayed out is a refusal.
        g.set_news_bad(projects::newer_source(said) == Some(true));
    }

    /// The holder does something: what the opening said has been read.
    fn acted(&self) {
        self.g().set_news("".into());
    }

    fn say(&self, t: &str, bad: bool) {
        self.g().set_hint("".into());
        self.g().set_status(t.into());
        self.g().set_bad(bad);
        eprintln!("{}{t}", if bad { "! " } else { "" });
    }

    fn busy(&mut self, on: bool) {
        self.edit_clock = None;
        self.busy = on;
        self.g().set_busy(on);
    }

    fn send(&mut self, v: &Value) {
        if let Some(a) = &mut self.app
            && !a.send(v)
        {
            self.say("The app has stopped. Press “Restart the app”.", true);
        }
    }

    fn job(&self, f: impl FnOnce(&Project, &mut Cache) -> work::Done + Send + 'static) {
        self.job_or(|u| u.say("Studio could not read the project.", true), f);
    }

    fn job_or(
        &self,
        failed: impl FnOnce(&mut Ui) + Send + 'static,
        f: impl FnOnce(&Project, &mut Cache) -> work::Done + Send + 'static,
    ) {
        let job = Job {
            run: Box::new(f),
            failed: Box::new(failed),
        };
        if let Err(e) = self.jobs.send(job) {
            later(e.0.failed);
        }
    }

    fn build_stopped(&mut self) {
        self.busy(false);
        self.after = After::default();
        self.say(
            "Studio could not rebuild the app. Check your project before trying again.",
            true,
        );
    }

    fn refresh_stopped(&mut self) {
        self.busy(false);
        self.say(
            "Studio could not show the latest changes. Reopen the project.",
            true,
        );
    }

    /// Copy a screen into Your screens and show the copy.
    fn copy(&mut self, from: String, name: String, seen: Option<copy::Seen>) {
        self.prior = Some((self.cur.clone(), self.selected.clone()));
        if let Ok(n) = yours::names(&name) {
            self.goto = Some(n.route.clone());
            self.cur = n.route;
        }
        self.g().set_search("".into());
        self.edit(move |p| copy::copy_screen(p, &from, &name, seen.as_ref()));
    }

    fn edited(&mut self, o: Outcome, fresh: Fresh, ours: bool) {
        self.earlier_hand();
        // Read with the edit itself: the lists on screen are as the line says at
        // the moment it says it.
        match fresh.lists {
            Ok(l) => self.listed(l),
            Err(_) => self.lists(),
        }
        if let Some(found) = fresh.review {
            self.reviewed(&found);
        }
        let mut go = self.goto.take();
        if go.is_none() && !self.cur.is_empty() && !self.screens.iter().any(|s| s.id == self.cur) {
            // The screen on show went with the edit (Undo of a copy).
            let to = self.behind();
            self.cur.clone_from(&to);
            self.selected = None;
            go = Some(to);
        }
        let mut say = o.message.clone();
        for f in o.told() {
            let words = f
                .split_once(studio_engine::flags::CODE_LINE)
                .map_or(f.as_str(), |x| x.0);
            say += &format!(" FLAG: {words}");
        }
        if let Some(w) = &o.warning {
            say += &format!(" Note: {w}");
        }
        if let Some(l) = o.last {
            say += &format!(" {l}");
        }
        self.after = After {
            say,
            warn: !o.flags.is_empty(),
            // A screen that is gone to keeps no part of the one left behind.
            select: o
                .address
                .or_else(|| go.is_none().then(|| self.selected.clone()).flatten()),
            go,
        };
        self.stamp = fresh.stamp;
        // The wish is written: its box is empty again.
        if ours && let Some(whole) = self.wish_sent.take() {
            if whole {
                self.g().set_screen_wish_words("".into());
            } else {
                self.g().set_wish_words("".into());
            }
        }
        // It was about what was there before.
        self.g().set_compare_text("".into());
        self.reasons_again(!ours);
        match fresh.seen {
            // A file put back stays, whether or not the program then builds.
            Ok(seen) => self.follow(seen, ours && !o.stays),
            Err(e) => {
                self.busy(false);
                self.say(&e.0, true);
            }
        }
    }

    /// Where the screen of yours at `route` was copied from, when it is a copy.
    fn made_from(&self, route: &str) -> Option<yours::CopyOf> {
        let slug = route.strip_prefix("your-")?;
        let file = format!("{}{slug}.slint", self.p.manifest().yours_slash());
        yours::copy_in(&std::fs::read_to_string(self.p.ui(&file)).ok()?)
    }

    /// The screen a copy that is gone was made from; Start with none known.
    fn behind(&self) -> String {
        let mut at = &self.cur;
        // A copy of a copy: the first one that is still there.
        for _ in 0..=self.came_from.len() {
            match self.came_from.get(at) {
                Some(s) if self.screens.iter().any(|x| x.id == *s) => return s.clone(),
                Some(s) => at = s,
                None => break,
            }
        }
        "start".into()
    }

    /// Bring the app to the source as it is now.
    fn follow(&mut self, seen: Seen, ours: bool) {
        let old = std::mem::replace(&mut self.seen, seen);
        if self.app.is_none() || old.rust != self.seen.rust {
            self.rebuild(ours);
        } else if old.ui != self.seen.ui {
            self.busy(true);
            self.say("The app is loading the change…", false);
            let a = self.after.select.clone();
            self.send(&json!({"cmd": "changed", "address": a}));
        } else {
            self.settled();
        }
    }

    /// The app shows the source as it is now.
    fn settled(&mut self) {
        self.busy(false);
        let a = std::mem::take(&mut self.after);
        if !a.say.is_empty() {
            self.say(&a.say, a.warn);
        }
        // A new screen, or a copy, is shown now that the app has it.
        if let Some(id) = a.go {
            self.quiet = true;
            self.then = a.select;
            self.jump(&id);
            return;
        }
        match a.select {
            Some(s) => self.send(&json!({"cmd": "select", "address": s})),
            None => self.part(None),
        }
    }

    /// Build the app again (text in the program changed) and start it.
    fn rebuild(&mut self, undo: bool) {
        self.busy(true);
        self.say(
            if self.app.is_some() {
                "Building the app with its new text…"
            } else {
                "Getting the app ready. The first time this takes some minutes…"
            },
            false,
        );
        let build = self.build;
        // The newest edit the window knows of: only that one is taken back.
        let made = self.stamp.clone();
        self.job_or(Self::build_stopped, move |p, _| {
            // Looked at before the build: a change that arrives while it runs is
            // not in the app, and is built next.
            let before = (journal::stamp(p), Seen::of(p));
            let r = build(p);
            let taken_back = undo && r.is_err() && journal::stamp(p) == made;
            let r = match r {
                Err(e) if taken_back => {
                    let _ = ops::take_back(p);
                    let other = studio_engine::check::NOT_THE_EDIT;
                    Err(match e.strip_prefix(other) {
                        Some(e) => format!(
                            "{other}. Studio could not check the edit, so it was taken back{e}"
                        ),
                        None => format!(
                            "The app would not build with that, so it was taken back. {e}"
                        ),
                    })
                }
                Err(e) if undo => Err(format!(
                    "The app would not build. The project changed meanwhile, so nothing was taken back. {e}"
                )),
                r => r,
            };
            // What was taken back is no change to build again.
            let (stamp, seen) = if taken_back {
                (journal::stamp(p), Seen::of(p))
            } else {
                before
            };
            Box::new(move |u: &mut Ui| {
                u.stamp = stamp;
                match r {
                    Ok(program) => u.start(&program),
                    Err(e) => {
                        u.busy(false);
                        u.say(&e, true);
                        u.lists();
                    }
                }
                match seen {
                    Ok(seen) => u.seen = seen,
                    Err(e) => u.say(&e.0, true),
                }
            })
        });
    }

    fn start(&mut self, program: &Path) {
        if let Some(mut a) = self.app.take() {
            a.stop();
        }
        self.run += 1;
        self.ready = false;
        let run = self.run;
        match app::App::start(&self.p, program, move |v| {
            later(move |u| {
                if u.run == run {
                    u.event(&v);
                }
            });
        }) {
            Ok(a) => self.app = Some(a),
            Err(e) => {
                self.busy(false);
                self.say(&format!("The app could not be started: {e}"), true);
            }
        }
    }

    /// A word from the app.
    fn event(&mut self, v: &Value) {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_owned();
        let texts = |v: &Value| -> Vec<Shown> {
            serde_json::from_value(v["texts"].clone()).unwrap_or_default()
        };
        let gone = |v: &Value| -> Vec<String> {
            serde_json::from_value(v["gone"].clone()).unwrap_or_default()
        };
        match &*s("ev") {
            "ready" => {
                self.ready = true;
                // The app starts on the screen asked for.
                self.after.go = None;
                if let Some((x, y)) = self.beside() {
                    self.send(&json!({"cmd": "put", "x": x, "y": y}));
                }
                let edit = self.g().get_edit_mode();
                self.send(&json!({"cmd": "mode", "edit": edit}));
                let (d, p) = self.look.clone();
                self.send(&json!({"cmd": "look", "design": d, "palette": p}));
                if self.after.say.is_empty() {
                    self.after.say =
                        "Ready. Click a part of the app to change it, or choose a screen on the left."
                            .into();
                }
                self.starting = true;
                if self.after.select.is_none() {
                    self.after.select = self.selected.clone();
                }
                // A screen that is not there would never show: Start instead.
                if !self.screens.iter().any(|x| x.id == self.cur)
                    && let Some(first) = self.screens.first().map(|x| x.id.clone())
                {
                    if !self.cur.is_empty() {
                        self.after.say = format!(
                            "There is no screen “{}”. `scripts/studio.sh cli screens` lists them.",
                            self.cur
                        );
                        self.after.warn = true;
                    }
                    self.cur = first;
                }
                let cur = self.cur.clone();
                self.jump(&cur);
            }
            "place" => {
                let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
                let two = |v: &Value| [n(&v[0]), n(&v[1])];
                self.place = v["pos"]
                    .is_array()
                    .then(|| (two(&v["pos"]), n(&v["scale"]), two(&v["size"])));
                // A drag waits for this.
                if let Some((x, y)) = self.drag.as_ref().and_then(|d| d.over) {
                    self.over(x, y, false);
                }
            }
            "shown" => {
                // What led here has said what was done.
                let quiet = std::mem::take(&mut self.quiet);
                if std::mem::take(&mut self.starting) {
                    if self.selected.is_some() {
                        self.after.select = self.selected.clone();
                    }
                    self.settled();
                } else if let Some(e) = v["problem"].as_str() {
                    self.say(e, true);
                } else if let Some(x) = self.screens.iter().find(|x| x.id == s("id")) {
                    // A screen of yours that is still up covers what was asked.
                    let still = (self.screens.iter())
                        .find(|y| !x.yours && y.yours && y.route == s("route"));
                    if let Some(y) = still {
                        self.say(
                            &format!(
                                "{} cannot be shown from here: the app still shows {}.",
                                x.title, y.title
                            ),
                            true,
                        );
                    } else if !quiet {
                        self.say(&format!("Showing {}.", x.title), false);
                    }
                }
                if let Some(a) = self.then.take() {
                    self.send(&json!({"cmd": "select", "address": a}));
                }
            }
            "route" if self.ready && !self.starting => {
                let r = s("route");
                let here = self.screens.iter().find(|x| x.id == self.cur);
                if here.is_none_or(|x| x.route != r)
                    && let Some(x) = self
                        .screens
                        .iter()
                        .find(|x| x.route == r && x.needs.is_empty())
                {
                    self.cur = x.id.clone();
                    self.show_old();
                    self.list_screens();
                    self.screen();
                }
            }
            "seen" => {
                let seen: Option<copy::Seen> = serde_json::from_value(v.clone()).ok();
                self.copy(s("from"), s("name"), seen);
            }
            "click" | "selected" => {
                let i = v["pick"].as_u64().unwrap_or(0) as usize;
                let a = match v["chain"][i]["address"].as_str() {
                    Some(a) => Some(a.to_owned()),
                    None => v["address"].as_str().map(str::to_owned),
                };
                // The window's own ground stands for the screen that is on it.
                let page = self.screens.iter().find(|s| s.id == self.cur);
                if v["ev"] == "click"
                    && let (Some(a), Some(page)) = (&a, page)
                    && a.strip_prefix(&self.p.manifest().ui.router)
                        .is_some_and(|r| r == "#AppWindow" || r == "#AppWindow/0")
                {
                    self.send(&json!({"cmd": "select", "address": page.address}));
                    return;
                }
                let chain = v["chain"].as_array();
                if v["ev"] == "click" {
                    self.acted();
                }
                let trail: Vec<_> = chain
                    .into_iter()
                    .flatten()
                    .filter_map(|c| {
                        let s = |k: &str| c[k].as_str().map(str::to_owned);
                        Some((s("address")?, s("title")?, c["rect"].clone()))
                    })
                    .collect();
                // A hidden part is in no chain: the path it was found by stays.
                if !trail.is_empty() || !self.trail.iter().any(|c| Some(&c.0) == a.as_ref()) {
                    self.trail = trail;
                }
                self.shown = texts(v);
                self.others = serde_json::from_value(v["others"].clone()).unwrap_or_default();
                self.gone = gone(v);
                let near: std::collections::BTreeMap<String, String> =
                    serde_json::from_value(v["beside"].clone()).unwrap_or_default();
                self.near = near.into_iter().collect();
                // The Add tab stays: a click there chooses where a piece goes.
                if v["ev"] == "click" && self.g().get_tab() > 1 && self.g().get_tab() != 5 {
                    self.g().set_tab(0);
                }
                self.part(a);
            }
            "nostep" => self.say("There is no other part that way.", false),
            "hit" if v["drop"].as_bool() == Some(true) => self.dropped(v),
            "reloaded" => {
                if v["new"].as_bool() == Some(true) {
                    self.settled();
                } else {
                    // The change was not noticed: start again from the source.
                    self.say(
                        "The app did not load the change by itself; restarting it…",
                        false,
                    );
                    let program = app::program(&self.p);
                    self.start(&program);
                }
            }
            "key" => {
                self.acted();
                let on = |k: &str| v[k].as_bool().unwrap_or(false);
                let (k, c) = (s("key"), on("ctrl"));
                let plain = ["Up", "Down", "Left", "Right"].contains(&&*k) && !c;
                self.key(&k, c, on("shift"), on("alt") || plain);
            }
            "problem" => self.say(&s("text"), true),
            "gone" => {
                self.app = None;
                self.ready = false;
                self.busy(false);
                self.say(
                    "The app's window is closed. Press “Restart the app” to open it again.",
                    true,
                );
            }
            _ => {}
        }
    }

    /// The place to the right of this window, when the app fits there.
    fn beside(&self) -> Option<(i32, i32)> {
        self.win
            .window()
            .with_winit_window(|w| {
                let at = w.outer_position().ok()?;
                let m = w.current_monitor()?;
                let x = at.x + w.outer_size().width as i32 + 8;
                let right = m.position().x + m.size().width as i32;
                let wide = (1240.0 * w.scale_factor()) as i32;
                (x + wide <= right).then_some((x, at.y))
            })
            .flatten()
    }

    /// A shortcut, from this window or the app's.
    fn key(&mut self, k: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        // The dialog has the keys to itself.
        if self.asking.is_some() {
            return false;
        }
        if ctrl && !alt {
            match k {
                "z" if shift => self.redo(),
                "z" => self.undo(),
                "y" => self.redo(),
                "e" => {
                    let on = !self.g().get_edit_mode();
                    self.mode(on);
                }
                "h" => self.hide(),
                "w" => {
                    if self.g().get_texts().row_count() == 0 {
                        self.say(
                            "This part has no words to change. Select a text first.",
                            true,
                        );
                    } else {
                        self.g().set_tab(0);
                        // After the tab has drawn its Words boxes.
                        later(|u| {
                            let g = u.g();
                            g.set_words_ping(g.get_words_ping() + 1);
                        });
                    }
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" => {
                    self.g().set_tab(k.parse::<i32>().unwrap_or(1) - 1);
                }
                _ => return false,
            }
            return true;
        }
        if alt && !ctrl {
            match k {
                "Up" if shift => self.order(false),
                "Down" if shift => self.order(true),
                "Up" | "Down" | "Left" | "Right" => self.step(k),
                _ => return false,
            }
            return true;
        }
        false
    }

    fn mode(&mut self, edit: bool) {
        self.g().set_edit_mode(edit);
        self.send(&json!({"cmd": "mode", "edit": edit}));
        if edit {
            self.say("Edit: a click on the app selects a part.", false);
        } else {
            self.part(None);
            self.say("Try it: the app works as it would for a holder. Press Edit to change things again.", false);
        }
    }

    fn undo(&mut self) {
        self.edit(ops::undo);
    }

    /// The parts around the selected one, outermost first, down to it. An edit made through them on a
    /// screen of yours never changes an original screen (`own::here`).
    fn through(&self) -> Vec<String> {
        let Some(sel) = &self.selected else {
            return vec![];
        };
        if let Some(i) = self.trail.iter().position(|c| &c.0 == sel) {
            return self.trail[..=i].iter().map(|c| c.0.clone()).collect();
        }
        // Picked by name, not in the app: from the screen shown, if it is yours.
        let mut v = vec![sel.clone()];
        if let Some(s) = self.screens.iter().find(|s| s.id == self.cur && s.yours) {
            v.insert(0, s.address.clone());
        }
        v
    }
    fn redo(&mut self) {
        self.edit(ops::redo);
    }
    fn hide(&mut self) {
        let Some(a) = self.selected.clone() else {
            self.say("Select a part first: click it in the app.", true);
            return;
        };
        let (shown, others) = (self.shown.clone(), self.others.clone());
        let chain = self.through();
        self.edit(move |p| {
            own::here(p, &chain, Aim::Part(&a), |p, h| {
                ops::hide_seen(p, &h.address(&a), &shown, &others)
            })
        });
    }
    fn order(&mut self, later: bool) {
        let Some(a) = self.selected.clone() else {
            return;
        };
        let (gone, near) = (self.gone.clone(), self.near.clone());
        let chain = self.through();
        self.edit(move |p| {
            own::here(p, &chain, Aim::Part(&a), |p, h| {
                let gone: Vec<String> = gone.iter().map(|g| h.address(g)).collect();
                let near: Vec<(String, String)> = near
                    .iter()
                    .map(|(a, w)| (h.address(a), w.clone()))
                    .collect();
                ops::reorder_seen(p, &h.address(&a), later, &gone, &near)
            })
        });
    }

    /// Select a neighbour of the selected part, among what shows now.
    fn step(&mut self, to: &str) {
        let here = self.screens.iter().find(|s| s.id == self.cur);
        let screen = here.map(|s| s.address.clone());
        self.send(&json!({"cmd": "step", "to": to, "screen": screen}));
    }

    /// The names of the parts around the selected one, in one line.
    fn crumbs(&self) -> Vec<Crumb> {
        let Some(at) = (self.trail.iter()).position(|c| Some(&c.0) == self.selected.as_ref())
        else {
            return vec![];
        };
        let page = self.screens.iter().find(|s| s.id == self.cur);
        // What is around the screen itself says nothing about the part.
        let from = (self.trail.iter())
            .position(|c| page.is_some_and(|s| s.address == c.0))
            .map_or(0, |i| i.min(at));
        // Of parts in the same place, the outer ones are left out.
        let keep: Vec<usize> = (from..self.trail.len())
            .filter(|&i| i == at || (self.trail.get(i + 1)).is_none_or(|n| n.2 != self.trail[i].2))
            .collect();
        let me = keep.iter().position(|&i| i == at).unwrap_or(0);
        let first = me.saturating_sub(3);
        let mut out = vec![];
        if first > 0 {
            out.push(Crumb {
                text: "…".into(),
                address: (&self.trail[keep[first - 1]].0).into(),
                current: false,
            });
        }
        // Words that the part around it already shows are not said again.
        let mut before = "";
        for &i in keep[first..].iter().take(me - first + 3) {
            let (address, title, _) = &self.trail[i];
            let (words, kind) = title.rsplit_once(" (").unwrap_or(("", title));
            let again = !words.is_empty() && words == before;
            before = words;
            out.push(Crumb {
                text: if again {
                    kind.trim_end_matches(')')
                } else {
                    title
                }
                .into(),
                address: address.into(),
                current: i == at,
            });
        }
        out
    }
    /// The page on show is an old one: its heading is open.
    fn show_old(&mut self) {
        let old = |s: &Screen| s.id == self.cur && s.kind == "old" && !s.yours;
        self.old_open |= self.screens.iter().any(old);
    }

    fn jump(&mut self, id: &str) {
        if id == "#head-old" {
            self.old_open = !self.old_open;
            self.list_screens();
            return;
        }
        let Some(s) = self.screens.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if !self.starting {
            self.acted();
        }
        self.cur = s.id.clone();
        self.show_old();
        self.part(None);
        self.send(&json!({"cmd": "go", "id": s.id, "route": s.route, "needs": s.needs}));
        self.list_screens();
        self.screen();
    }

    /// Show a part wherever it is.
    fn go_part(&mut self, address: &str) {
        let a = address.to_owned();
        let (screens, cur) = (self.screens.clone(), self.cur.clone());
        self.job(move |p, c| {
            let r = c
                .tree(p)
                .and_then(|t| work::screen_of(t, &screens, &cur, &a));
            Box::new(move |u: &mut Ui| match r {
                Ok(Some(s)) => {
                    u.then = Some(a);
                    u.g().set_tab(0);
                    u.jump(&s);
                }
                Ok(None) => u.say("That part is not on one of the listed screens.", true),
                Err(e) => u.say(&e.0, true),
            })
        });
    }

    /// Read the lists again.
    fn lists(&mut self) {
        self.job(move |p, c| {
            let l = Lists::read(p, c);
            Box::new(move |u: &mut Ui| match l {
                Ok(l) => u.listed(l),
                Err(e) => u.say(&e.0, true),
            })
        });
    }

    fn listed(&mut self, l: Lists) {
        self.changes += 1;
        if self.hand_stop {
            self.hand_now();
        }
        let first = self.screens.is_empty();
        self.screens = l.screens;
        self.promotable = l.promotable;
        // The old stand-in pages last of the originals, then Your screens.
        self.screens.sort_by_key(|s| (s.yours, s.kind == "old"));
        for s in self.screens.iter().filter(|s| s.yours) {
            if let Some(c) = self.made_from(&s.route) {
                self.came_from.insert(s.id.clone(), c.from);
            }
        }
        let kinds: HashMap<&str, &str> =
            self.screens.iter().map(|s| (&*s.title, &*s.kind)).collect();
        self.ways = l
            .ways
            .into_iter()
            .map(|mut r| {
                // The plainest way first: from Start, then from a main screen.
                r.ways.sort_by_key(|w| {
                    let from = match (&*w.on, kinds.get(&*w.on).copied()) {
                        ("the app", _) => 0,
                        ("Start", _) => 1,
                        ("every screen", _) | (_, Some("main")) => 2,
                        (_, Some("step")) => 3,
                        _ => 4,
                    };
                    (from, w.how != "direct")
                });
                (r.id.clone(), r)
            })
            .collect();
        self.notes = l.notes;
        self.wishes = l.wishes;
        self.wish_funds = l.wish_funds;
        let titles = |a: &str| l.titles.get(a).cloned().unwrap_or_default();
        {
            let g = self.g();
            g.set_flags(rows(
                l.flags
                    .iter()
                    .map(|f| flag_row(&f.text, &f.address))
                    .collect(),
            ));
            g.set_hidden(rows(
                l.hidden
                    .iter()
                    .map(|f| {
                        // Its name and every text that went with it, as they were
                        // when it was hidden; the same name as in its flag.
                        let title = match f.texts.as_slice() {
                            [] => f.title.clone(),
                            w => format!(
                                "{}: {}",
                                f.title,
                                w.iter()
                                    .map(|x| format!("“{x}”"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        };
                        line(&title, &f.address, &f.address)
                    })
                    .collect(),
            ));
            g.set_notes(rows(
                self.notes
                    .iter()
                    .map(|f| line(&f.text, &f.address, &titles(&f.address)))
                    .collect(),
            ));
            g.set_edits(rows(
                l.edits
                    .iter()
                    .rev()
                    .map(|f| line(&f.label, "", ""))
                    .collect(),
            ));
            let done = l.journal.iter().rev().find(|e| !e.undone);
            let next = l.journal.iter().find(|e| e.undone);
            g.set_can_undo(done.is_some());
            g.set_can_redo(next.is_some());
            g.set_tried(l.tried.0);
            g.set_tried_text(l.tried.1.as_str().into());
            g.set_versions(rows(
                l.versions
                    .iter()
                    .map(|v| VersionRow {
                        name: (&v.name).into(),
                        when: (&v.when).into(),
                        current: v.current,
                        built: build::builds_dir()
                            .join(&v.name)
                            .join(&self.p.manifest().commands.binary)
                            .is_file(),
                    })
                    .collect(),
            ));
        }
        if self.cur.is_empty() {
            self.cur = "start".into();
        }
        if first {
            self.show_old();
        }
        self.list_screens();
        self.screen();
        self.show_wishes();
        self.review();
        if self.app.is_none() && first {
            self.rebuild(false);
        }
    }

    fn targets(&self) -> impl Iterator<Item = &Screen> {
        screens::button_targets(&self.screens).into_iter()
    }

    /// Open what the Find box finds first.
    fn find(&mut self) {
        // The box may be ahead of the list.
        self.list_screens();
        match self.g().get_screens().row_data(0) {
            Some(r) => self.jump(&r.id),
            None => self.say("No screen has that name.", true),
        }
    }

    fn list_screens(&self) {
        let want = self.g().get_search().trim().to_lowercase();
        let mut found: Vec<&Screen> = self
            .screens
            .iter()
            .filter(|s| want.is_empty() || s.title.to_lowercase().contains(&want))
            .collect();
        if !want.is_empty() {
            // The name itself first, then names that begin so.
            found.sort_by_key(|s| {
                let t = s.title.to_lowercase();
                (t != want, !t.starts_with(&want))
            });
        }
        let v = found
            .into_iter()
            .map(|s| {
                let r = self.ways.get(&s.id);
                let w = r.map_or(&[][..], |r| &r.ways);
                let instead = r.and_then(|r| r.instead.as_ref());
                let ways = match w {
                    [] if instead.is_some() => {
                        format!("no way in: {}", instead.map_or("", |i| i))
                    }
                    [] if s.kind == "dialog" => "no button found that opens it".to_owned(),
                    [] => "no way in".to_owned(),
                    [a] => format!("from {}: {}", a.on, a.control),
                    [a, more @ ..] => {
                        format!("from {}: {}, and {} more", a.on, a.control, more.len())
                    }
                };
                let ways = if s.empty {
                    format!("nothing to show in Studio; {ways}")
                } else {
                    ways
                };
                ScreenRow {
                    id: (&s.id).into(),
                    title: if s.kind == "old" && !want.is_empty() {
                        format!("{} (old page)", s.title).into()
                    } else {
                        (&s.title).into()
                    },
                    kind: (&s.kind).into(),
                    ways: ways.into(),
                    none: w.is_empty(),
                    current: s.id == self.cur,
                }
            })
            .collect::<Vec<_>>();
        // The whole list has two parts, each with its heading.
        let v = if want.is_empty() {
            let head = |id: &str, title: &str| ScreenRow {
                id: id.into(),
                title: title.into(),
                kind: if id.starts_with("#hint") {
                    "hint"
                } else {
                    "head"
                }
                .into(),
                ways: "".into(),
                none: false,
                current: false,
            };
            let mine = self.screens.iter().filter(|s| s.yours).count();
            let mut out = vec![head("#head-original", "Original screens")];
            let (theirs, ours) = v.split_at(v.len() - mine);
            // The old pages stand under one row at the end (SPEC §8).
            let (old, theirs): (Vec<ScreenRow>, Vec<ScreenRow>) =
                theirs.iter().cloned().partition(|r| r.kind == "old");
            out.extend(theirs);
            if !old.is_empty() {
                let mark = if self.old_open { "▾" } else { "▸" };
                let mut fold = head("#head-old", &format!("{mark} Old pages ({})", old.len()));
                fold.kind = "fold".into();
                out.push(fold);
                if self.old_open {
                    out.extend(old);
                }
            }
            out.push(head("#head-yours", "Your screens"));
            if mine == 0 {
                out.push(head(
                    "#hint-yours",
                    "None yet. Type a name below and press New screen.",
                ));
            }
            out.extend_from_slice(ours);
            out
        } else {
            v
        };
        let at = v.iter().position(|r| r.current);
        // The same rows stay, so the list keeps its place and the keyboard.
        let m = self.g().get_screens();
        let old: Vec<SharedString> = m.iter().map(|r| r.id).collect();
        let front = old.iter().zip(&v).take_while(|(a, b)| **a == b.id).count();
        let back = (old[front..].iter().rev())
            .zip(v[front..].iter().rev())
            .take_while(|(a, b)| **a == b.id)
            .count();
        // Rows only came or only went, at one place (a heading opened or closed).
        let kept = front + back;
        match m.as_any().downcast_ref::<VecModel<ScreenRow>>() {
            Some(list) if kept > 0 && kept == old.len().min(v.len()) => {
                for _ in v.len()..old.len() {
                    list.remove(front);
                }
                let came = v.len().saturating_sub(old.len());
                for (i, r) in v.iter().enumerate().skip(front).take(came) {
                    list.insert(i, r.clone());
                }
                for (i, r) in v.into_iter().enumerate() {
                    if m.row_data(i).as_ref() != Some(&r) {
                        m.set_row_data(i, r);
                    }
                }
            }
            _ => self.g().set_screens(rows(v)),
        }
        if let Some(i) = at {
            self.g().set_current_screen(i as i32);
        }
    }

    /// The tab about the screen that shows now.
    fn screen(&mut self) {
        let Some(s) = self.screens.iter().find(|s| s.id == self.cur) else {
            return;
        };
        let g = self.g();
        g.set_screen_title((&s.title).into());
        g.set_screen_yours(s.yours);
        g.set_can_promote(self.promotable.contains(&s.id));
        g.set_screen_why_not(if s.yours { "" } else { yours::ORIGINAL }.into());
        let copied = self.made_from(&s.route);
        let title = |id: &str| {
            self.screens
                .iter()
                .find(|x| x.id == id)
                .map_or_else(|| id.to_owned(), |x| x.title.clone())
        };
        g.set_copy_unlike(
            copied
                .as_ref()
                .filter(|c| !c.once.is_empty())
                // The lines still true of the copy as it is now.
                .and_then(|_| yours::copy_of(&self.p, &s.route))
                .filter(|c| !c.once.is_empty())
                .map(|c| {
                    let parts: String = c.once.iter().map(|l| format!("\n• {l}")).collect();
                    format!(
                        "Not copied as the wallet shows it (a work order names these too):{parts}"
                    )
                })
                .unwrap_or_default()
                .into(),
        );
        g.set_copy_of(
            copied
                .map(|c| {
                    let from = title(&c.from);
                    let original = title(&c.original);
                    let made = if c.from == c.original {
                        format!("Copied from “{from}”.")
                    } else {
                        format!("Copied from “{from}”, a copy of “{original}”.")
                    };
                    format!(
                        "{made} Studio remembers it as it was made: Review, Hand it over, turns your redesign into a work order, “make “{original}” look like this and keep its code”."
                    )
                })
                .unwrap_or_default()
                .into(),
        );
        if self.named != s.id {
            g.set_screen_name((&s.title).into());
            // Words typed about one screen are not asked about another.
            g.set_screen_wish_words("".into());
        }
        let r = self.ways.get(&s.id);
        g.set_screen_instead(r.and_then(|r| r.instead.as_deref()).unwrap_or("").into());
        g.set_screen_empty(s.empty);
        g.set_ways(rows(
            r.into_iter()
                .flat_map(|r| &r.ways)
                .map(|w| WayRow {
                    on: (&w.on).into(),
                    control: (&w.control).into(),
                    how: match &*w.how {
                        "direct" => "opens it straight away",
                        "by hand" => "written down by hand, not read from the source",
                        _ => "may open it: the program decides",
                    }
                    .into(),
                    address: (&w.address).into(),
                })
                .collect(),
        ));
        let n = self.notes.iter().find(|n| n.address == s.address);
        g.set_screen_note(n.map_or("", |n| &n.text).into());
        let id = s.id.clone();
        self.named = id;
        self.screen_stamp = page::source_stamp(&self.p).unwrap_or_default();
        self.show_wishes();
    }

    /// Show the part at `a`, or none.
    fn part(&mut self, a: Option<String>) {
        self.selected = a.clone();
        let Some(a) = a else {
            self.info = None;
            self.g().set_has_part(false);
            self.g().set_has_art(false);
            self.g().set_part_title("".into());
            self.g().set_trail(rows(vec![]));
            return;
        };
        let (shown, others) = (self.shown.clone(), self.others.clone());
        let gone = self.gone.clone();
        self.job(move |p, c| {
            // Taken before the part is read: what the card shows is no newer.
            let stamp = page::source_stamp(p).unwrap_or_default();
            let r = c.info(p, &a, &shown, &others, &gone);
            // When it cannot be told, it is taken to be on a funds screen.
            let funds = (c.tree(p))
                .and_then(|t| Ok(wishes::on_funds(t, &screens::list(p, t)?, &a)))
                .unwrap_or(true);
            Box::new(move |u: &mut Ui| {
                if u.selected.as_deref() != Some(&a) {
                    return;
                }
                u.part_stamp = stamp;
                u.part_funds = funds;
                match r {
                    Ok(i) => u.inspected(&i),
                    Err(_) => u.part(None),
                }
            })
        });
    }

    /// The screen the button card asks about: the one chosen in the list, or
    /// the first the button does not open now.
    fn asked_route(&self, i: &Info) -> Option<String> {
        i.button.as_ref()?;
        let chosen = (self.g().get_target() as usize).checked_sub(1);
        let opens = i.press.as_ref().map_or(&[][..], |p| &p.opens[..]);
        match chosen {
            Some(n) => self.targets().nth(n),
            None => self.targets().find(|s| !opens.contains(&s.route)),
        }
        .map(|s| s.route.clone())
    }

    fn label_notice(&self, part: &label::Part, notice: label::Line, wire: bool) {
        let g = self.g();
        let one = |on: bool| rows(on.then(|| label::shown(&notice)).into_iter().collect());
        let boxes = |v: &[label::WordsBox]| {
            let w = label::Words {
                lines: vec![notice.clone()],
                places: vec![],
            };
            rows(v.iter().map(|_| label::box_of(&w)).collect())
        };
        g.set_may_words(boxes(&part.words));
        g.set_may_holders(boxes(&part.holders));
        g.set_may_hide(one(part.hide));
        g.set_may_look(one(part.look.is_some()));
        if wire {
            g.set_may_wire(one(part.wire.is_some()));
        }
    }

    /// Ask `may` about each control of the part on show, away from this thread:
    /// again when the part or the way it was reached is another, or a change was
    /// made.
    fn labels(&mut self, i: &Info) {
        let on_yours = self.screens.iter().any(|s| s.id == self.cur && s.yours);
        let way = (self.through(), &self.shown, &self.others, on_yours);
        let now = serde_json::to_string(&(i, way)).unwrap_or_default();
        let key = (now, self.changes);
        if self.may_for.as_ref() == Some(&key) {
            return;
        }
        self.may_for = Some(key);
        let ours = self.p.ui_rel(&self.p.manifest().yours_slash());
        let boxes = |v: &[ops::TextItem]| -> Vec<label::WordsBox> {
            v.iter()
                .map(|t| {
                    let same = !on_yours || t.id.starts_with(&ours);
                    label::WordsBox {
                        id: t.id.clone(),
                        words: t.words.clone(),
                        places: (t.same.iter().filter(|_| same))
                            .map(|s| s.id.clone())
                            .collect(),
                        unsure: t.unsure && same,
                        core: t.core,
                    }
                })
                .collect()
        };
        let g = self.g();
        let all = g.get_style_all() && !g.get_style_shared().is_empty();
        let part = label::Part {
            chain: self.through(),
            address: i.address.clone(),
            shown: self.shown.clone(),
            others: self.others.clone(),
            words: boxes(&i.texts),
            holders: i.placeholder.as_ref().map_or(vec![], |h| boxes(&h.texts)),
            hide: !i.hidden,
            look: i.style.is_some().then_some(all),
            wire: self.asked_route(i),
        };
        // T-36 where each answer will stand.
        self.label_notice(&part, label::looking(), true);
        self.may_gen += 1;
        self.wire_gen += 1;
        let (gen_, wire_) = (self.may_gen, self.wire_gen);
        let p = self.p.clone();
        self.may_part = Some(part.clone());
        let failed = move |u: &mut Ui| {
            if u.may_gen == gen_
                && let Some(part) = &u.may_part
            {
                u.label_notice(part, label::stopped(), u.wire_gen == wire_);
                u.may_for = None;
            }
        };
        work::spawn(failed, move || {
            let said = label::ask(&p, &part);
            later(move |u| {
                if u.may_gen != gen_ {
                    return;
                }
                let g = u.g();
                let lines = |v: &[label::Line]| rows(v.iter().map(label::shown).collect());
                g.set_may_words(rows(said.words.iter().map(label::box_of).collect()));
                g.set_may_holders(rows(said.holders.iter().map(label::box_of).collect()));
                g.set_may_hide(lines(&said.hide));
                g.set_may_look(lines(&said.look));
                if u.wire_gen == wire_ {
                    g.set_may_wire(lines(&said.wire));
                }
                // The window's walk waits for this: the panel stands still now.
                eprintln!("labels: {}", part.address);
            });
        });
    }

    /// Another screen was chosen in the button's list.
    fn target_chosen(&mut self) {
        let Some(mut part) = self.may_part.clone() else {
            return;
        };
        let chosen = (self.g().get_target() as usize).checked_sub(1);
        let Some(route) = chosen.and_then(|n| self.targets().nth(n).map(|s| s.route.clone()))
        else {
            return;
        };
        if part.wire.as_ref() == Some(&route) {
            return;
        }
        part.wire = Some(route);
        self.may_part = Some(part.clone());
        self.g()
            .set_may_wire(rows(vec![label::shown(&label::looking())]));
        self.wire_gen += 1;
        let gen_ = self.wire_gen;
        let p = self.p.clone();
        let failed = move |u: &mut Ui| {
            if u.wire_gen == gen_ {
                u.g()
                    .set_may_wire(rows(vec![label::shown(&label::stopped())]));
                u.may_for = None;
            }
        };
        work::spawn(failed, move || {
            let said = label::wire(&p, &part);
            later(move |u| {
                if u.wire_gen == gen_ {
                    let said = said.iter().map(label::shown).collect();
                    u.g().set_may_wire(rows(said));
                }
            });
        });
    }

    fn inspected(&mut self, i: &Info) {
        self.panel(i);
        self.labels(i);
    }

    fn panel(&mut self, i: &Info) {
        self.selected = Some(i.address.clone());
        // Words typed about one part are not asked about another.
        if self.wished_part != i.address {
            self.wished_part.clone_from(&i.address);
            self.g().set_wish_words("".into());
        }
        self.g().set_part_wish_funds(self.part_funds);
        self.show_wishes();
        self.g().set_trail(rows(self.crumbs()));
        let now = serde_json::to_string(i).unwrap_or_default();
        // The same part as before: what is being typed stays.
        if self.info.as_ref() == Some(&now) {
            return;
        }
        self.info = Some(now);
        let g = self.g();
        g.set_part_title((&i.title).into());
        g.set_part_place(format!("{}\n{}", i.place, i.address).into());
        g.set_part_order(i.order.clone().unwrap_or_default().into());
        g.set_part_hidden(i.hidden);
        let on_yours = self.screens.iter().any(|s| s.id == self.cur && s.yours);
        let base = self.p.manifest();
        let mine = base.in_yours(&i.address) && !i.address.starts_with(&base.back_file());
        g.set_part_yours(mine);
        g.set_part_why_not(
            if mine {
                ""
            } else if on_yours {
                "This part belongs to a piece, not to the screen: select the piece itself (Alt+click goes one part out)."
            } else {
                yours::ORIGINAL
            }
            .into(),
        );
        g.set_part_warning(i.warning.clone().unwrap_or_default().into());
        g.set_part_holds(match &i.holds_warning[..] {
            _ if i.warning.is_some() => "".into(),
            [] => "".into(),
            [a] => format!("Hiding this also hides a warning: “{a}”").into(),
            [a, more @ ..] => format!(
                "Hiding this also hides a warning: “{a}” and {} more",
                more.len()
            )
            .into(),
        });
        let mut shared: Vec<String> = i.shared.iter().cloned().collect();
        // On a screen of yours a shared piece gets a copy of its own (`own::here`).
        if on_yours && !mine && i.shared.is_some() {
            shared = vec![yours::OWN_COPY.to_owned()];
        }
        if !self.others.is_empty() {
            shared.push(format!(
                "The same part also shows {}: a change to it changes them all",
                ops::quoted(&self.others)
            ));
        }
        g.set_part_shared(shared.join(".\n").into());
        g.set_art_shows(if on_yours {
            "The picture will show in 1 place, on this screen only.".into()
        } else {
            (&i.art_shows).into()
        });
        g.set_part_flags(rows(i.flags.iter().map(|f| flag_row(f, "")).collect()));
        // On a screen of yours, words kept in an original get no "everywhere":
        // a change there changes this screen only (`own::here`).
        let ours = self.p.ui_rel(&self.p.manifest().yours_slash());
        let p = &self.p;
        let core = |id: &str| {
            let file = id.rsplit_once(':').map_or(id, |x| x.0);
            p.manifest().zone_of(file) == zones::Zone::Core
        };
        let words = |v: &[ops::TextItem]| {
            rows(
                v.iter()
                    .map(|t| {
                        let mut t = t.clone();
                        if on_yours && !t.id.starts_with(&ours) {
                            t.same.clear();
                            t.unsure = false;
                        }
                        let mut row = text_row(&t);
                        row.all_core = t.core && (t.unsure || t.same.iter().all(|s| core(&s.id)));
                        row
                    })
                    .collect(),
            )
        };
        g.set_texts(words(&i.texts));
        let h = i.placeholder.clone();
        g.set_has_placeholder(h.is_some());
        let h = h.unwrap_or_default();
        g.set_placeholders(words(&h.texts));
        g.set_placeholder_says((&h.says).into());
        g.set_placeholder_shared(h.shared.unwrap_or_default().into());
        g.set_placeholder_add(h.can_add);
        g.set_placeholder_new("".into());
        g.set_unknown(i.unknown_texts.join("\n").into());
        g.set_has_style(i.style.is_some());
        if let Some(s) = &i.style {
            let o = |v: &Option<String>| match v {
                None => "as the app sets it".to_owned(),
                Some(v) if v.contains('?') || v.contains("root.") => {
                    "that changes with its state".into()
                }
                Some(v) => v.clone(),
            };
            g.set_style_now(
                format!(
                    "Now: size {}, weight {}, colour {}, lined up {}",
                    o(&s.size),
                    o(&s.weight),
                    o(&s.color),
                    o(&s.align)
                )
                .into(),
            );
        }
        g.set_style_shared(i.style_shared.clone().unwrap_or_default().into());
        let (note, all) = match (&i.style_shared, i.shared.is_some()) {
            (None, false) => (String::new(), false),
            _ if on_yours => (yours::OWN_LOOK.to_owned(), false),
            (Some(from), _) => (
                format!("The look comes from {from}. {}", yours::ONE_LOOK),
                true,
            ),
            (None, true) => (yours::ONE_LOOK.to_owned(), true),
        };
        g.set_style_note(note.into());
        g.set_style_all(all);
        // The boxes show what is there now.
        let named = |v: &str, first: i32| -> (i32, String) {
            let is = |c: &&(&str, &str)| c.0.eq_ignore_ascii_case(v) || c.1 == v;
            match ops::COLOURS.iter().position(|c| is(&c)) {
                Some(i) => (i as i32 + first, String::new()),
                None if v.starts_with('#') => (0, v.to_owned()),
                None => (0, String::new()),
            }
        };
        let st = i.style.as_ref();
        let of = |f: fn(&ops::Style) -> &Option<String>| st.and_then(|s| f(s).as_deref());
        let size = of(|s| &s.size).map_or("", |v| v.trim_end_matches("px"));
        let size = if size.parse::<f32>().is_ok() {
            size
        } else {
            ""
        };
        let weight = of(|s| &s.weight).and_then(|v| v.parse::<i32>().ok());
        let weight = WEIGHTS.iter().position(|w| Some(w.1 as i32) == weight);
        let (c, hex) = named(of(|s| &s.color).unwrap_or(""), 1);
        let side = of(|s| &s.align).map_or("", |v| v.rsplit('.').next().unwrap_or(""));
        let side = SIDES.iter().position(|s| *s == side);
        let place = |p: Option<usize>| p.map_or(0, |i| i as i32 + 1);
        let w = (size.to_owned(), place(weight), c, hex, place(side));
        g.set_style_size((&w.0).into());
        g.set_style_weight(w.1);
        g.set_style_color(w.2);
        g.set_style_hex((&w.3).into());
        g.set_style_align(w.4);
        let mut now = "It opens nothing".to_owned();
        g.set_has_button(i.button.is_some());
        // A button Studio knows nothing behind: say so, not the last one's words.
        g.set_button_does("It does nothing yet.".into());
        g.set_button_details("".into());
        if let Some(pr) = &i.press {
            let opens: Vec<String> = pr
                .opens
                .iter()
                .map(|r| {
                    self.screens
                        .iter()
                        .find(|s| s.route == *r)
                        .map_or_else(|| r.clone(), |s| s.title.clone())
                })
                .collect();
            let mut t = if opens.is_empty() {
                String::new()
            } else {
                format!("It opens {}.", opens.join(", "))
            };
            if !pr.work.is_empty() {
                // Describe the action, independent of the editable label.
                let guide = pr.work.iter().any(|line| {
                    line.split_once('=').is_some_and(|(key, value)| {
                        key.trim() == "HelpBridge.explainer-open" && value.trim() == "true"
                    })
                });
                t += match (t.is_empty(), guide) {
                    (true, true) => "It opens the guide.",
                    (false, true) => " It also opens the guide.",
                    (true, false) => "It does work in the app.",
                    (false, false) => " It also does work in the app.",
                };
                t += " Making it open a screen drops that work and gets a flag.";
                g.set_button_details(pr.work.join("\n").into());
            }
            if pr.back {
                t = "It goes back to the screen it was opened from.".into();
                now = "It goes back".into();
            } else if t.is_empty() {
                t = "It does nothing yet.".into();
            } else if opens.is_empty() {
                now = "It does other work".into();
            } else {
                now = format!("It opens {}", opens.join(", "));
            }
            g.set_button_does(t.into());
        }
        // First what this button does: nothing is chosen yet.
        g.set_targets(strings(
            [format!("{now} (choose another)")]
                .into_iter()
                .chain(self.targets().map(|s| s.title.clone())),
        ));
        g.set_target(0);
        let own = matches!(i.art.as_deref(), Some("art" | "background"));
        g.set_has_art(i.art.is_some());
        g.set_art_own(own);
        g.set_art_kind(
            match i.art.as_deref() {
                Some("background") => "Background art",
                Some("art") => "Art you put in",
                _ => "A picture of the app",
            }
            .into(),
        );
        let al = i.art_align.as_deref().map(|a| match a {
            "start" | "left" | "top" => 0,
            "end" | "right" | "bottom" => 2,
            _ => 1,
        });
        g.set_art_aligns(al.is_some());
        let width = i.art_width.as_deref().unwrap_or("").trim_end_matches("px");
        let (c, hex) = named(i.art_color.as_deref().unwrap_or(""), 2);
        let a = (width.to_owned(), al.unwrap_or(-1), c, hex);
        g.set_art_width((&a.0).into());
        g.set_art_align(a.1);
        g.set_art_free(i.art.as_deref() == Some("art") && al.is_none());
        g.set_art_color(a.2);
        g.set_art_hex((&a.3).into());
        g.set_part_note(i.notes.join("\n").into());
        g.set_has_part(true);
        // The window's walk waits for this: the panel shows the part now.
        eprintln!("panel: {}", i.address);
        (self.style_was, self.art_was) = (w, a);
    }

    // --- Art ---

    fn filter(&mut self) {
        let dir = art::library_dir(&self.p);
        // `mine/` may have new files.
        match art::library(&dir) {
            Ok(l) => self.lib = l,
            Err(e) => self.say(&e.0, true),
        }
        let (designs, older, group) = {
            let g = self.g();
            (g.get_designs(), g.get_older(), g.get_group())
        };
        let kind = if designs { "design" } else { "art" };
        let of: Vec<art::Piece> = self
            .lib
            .iter()
            .filter(|a| a.kind == kind)
            .cloned()
            .collect();
        let mut groups = vec!["All groups".to_owned()];
        for a in &of {
            if !groups.contains(&a.group) {
                groups.push(a.group.clone());
            }
        }
        let want = groups.get(group.max(0) as usize).cloned();
        let inside: Vec<&art::Piece> = of
            .iter()
            .filter(|a| group <= 0 || Some(&a.group) == want.as_ref())
            .collect();
        let old = inside.iter().filter(|a| a.older).count();
        let mut v = vec![];
        for a in inside
            .iter()
            .filter(|a| !a.older)
            .chain(inside.iter().filter(|a| a.older && older))
        {
            let f = dir.join(if a.thumb.is_empty() {
                &a.file
            } else {
                &a.thumb
            });
            let thumb = self
                .thumbs
                .entry(f.clone())
                .or_insert_with(|| slint::Image::load_from_path(&f).unwrap_or_default())
                .clone();
            v.push(ArtRow {
                id: (&a.id).into(),
                name: (&a.name).into(),
                thumb,
                older: a.older,
                group: (&a.group).into(),
                picked: a.id == self.picked,
            });
        }
        let g = self.g();
        let same = g
            .get_groups()
            .iter()
            .map(String::from)
            .eq(groups.iter().cloned());
        if !same {
            g.set_groups(strings(groups));
            g.set_group(group.max(0));
        }
        g.set_older_count(old as i32);
        g.set_art(rows(v));
    }

    fn pick(&mut self, id: &str) {
        let Some(a) = self.lib.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        if a.kind == "design" {
            self.design(&a);
            return;
        }
        self.picked = a.id.clone();
        let g = self.g();
        g.set_art_picked((&a.name).into());
        let m = g.get_art();
        for i in 0..m.row_count() {
            if let Some(mut r) = m.row_data(i) {
                let on = r.id == id;
                if r.picked != on {
                    r.picked = on;
                    m.set_row_data(i, r);
                }
            }
        }
    }

    /// An old design opens as a picture in a window of its own.
    fn design(&mut self, a: &art::Piece) {
        let f = art::library_dir(&self.p).join(&a.file);
        let r = slint::Image::load_from_path(&f)
            .map_err(|_| format!("{} can't be shown", f.display()))
            .and_then(|i| {
                let w = DesignWindow::new().map_err(|e| e.to_string())?;
                let z = i.size();
                let k = (1400.0 / z.width.max(1) as f32)
                    .min(900.0 / z.height.max(1) as f32)
                    .min(1.0);
                w.set_name((&a.name).into());
                w.set_picture(i);
                w.window().set_size(slint::LogicalSize::new(
                    (z.width as f32 * k).max(320.0),
                    (z.height as f32 * k).max(200.0),
                ));
                let me = w.as_weak();
                w.on_leave(move || {
                    if let Some(w) = me.upgrade() {
                        let _ = w.hide();
                    }
                });
                w.show().map_err(|e| e.to_string())?;
                // Under the app, where neither window is covered.
                if let Some((x, y)) = self.beside() {
                    let k = self.win.window().scale_factor();
                    w.window()
                        .set_position(slint::PhysicalPosition::new(x, y + (648.0 * k) as i32));
                }
                Ok(w)
            });
        match r {
            Ok(w) => {
                self.designs.retain(|w| w.window().is_visible());
                self.designs.push(w);
                self.say(
                    &format!("“{}” is open in its own window; Esc closes it.", a.name),
                    false,
                );
            }
            Err(e) => self.say(&e, true),
        }
    }

    fn insert(&mut self, before: bool) {
        let (Some(a), art) = (self.selected.clone(), self.picked.clone()) else {
            return;
        };
        let chain = self.through();
        self.edit(move |p| {
            own::here(p, &chain, Aim::Part(&a), |p, h| {
                ops::insert_art(
                    p,
                    &h.address(&a),
                    &art,
                    Spot {
                        before,
                        ..Spot::default()
                    },
                )
            })
        });
    }

    /// The point of this window on the app, in the app's own measure.
    fn on_app(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let k = self.win.window().scale_factor();
        let me = self
            .win
            .window()
            .with_winit_window(|w| w.inner_position().ok().map(|p| (p.x as f32, p.y as f32)))
            .flatten()?;
        let z = self.win.window().size();
        let (px, py) = (x * k, y * k);
        // Over Studio itself it is not over the app.
        if px >= 0.0 && py >= 0.0 && px < z.width as f32 && py < z.height as f32 {
            return None;
        }
        let (pos, scale, size) = self.place?;
        let (ax, ay) = (me.0 + px - pos[0], me.1 + py - pos[1]);
        (ax >= 0.0 && ay >= 0.0 && ax < size[0] && ay < size[1]).then(|| (ax / scale, ay / scale))
    }

    fn over(&mut self, x: f32, y: f32, drop: bool) {
        match self.on_app(x, y) {
            Some((ax, ay)) => self.send(&json!({"cmd": "hit", "x": ax, "y": ay, "drop": drop})),
            None => {
                self.send(&json!({"cmd": "unmark"}));
                if drop {
                    self.say(
                        if self.place.is_none() {
                            "This display does not say where the app's window is. Click a part of the app, then press “Put it before” or “Put it after”."
                        } else {
                            "Let go over the app to put the art there."
                        },
                        true,
                    );
                }
            }
        }
    }

    fn drag(&mut self, id: &str, x: f32, y: f32) {
        if self.lib.iter().any(|a| a.id == id && a.kind == "design") {
            return;
        }
        if self.drag.is_none() {
            self.pick(id);
            self.send(&json!({"cmd": "where"}));
            self.say("Let go over the app where the art should go.", false);
            self.drag = Some(Drag {
                last: Instant::now(),
                over: Some((x, y)),
            });
            return;
        }
        if let Some(d) = &mut self.drag {
            d.over = Some((x, y));
            if d.last.elapsed() < Duration::from_millis(50) {
                return;
            }
            d.last = Instant::now();
        }
        self.over(x, y, false);
    }

    fn drag_end(&mut self, x: f32, y: f32) {
        if self.drag.take().is_some() {
            self.over(x, y, true);
        }
    }

    fn dropped(&mut self, v: &Value) {
        let i = v["pick"].as_u64().unwrap_or(0) as usize;
        let Some(a) = v["chain"][i]["address"].as_str().map(str::to_owned) else {
            self.say("There is no part of the app there.", true);
            return;
        };
        let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        let up = &v["chain"][i.saturating_sub(1)]["rect"];
        let at = (n(&v["at"][0]) - n(&up[0]), n(&v["at"][1]) - n(&up[1]));
        let before = v["side"] == "before";
        let art = self.picked.clone();
        let mut chain: Vec<String> = (0..=i)
            .filter_map(|k| v["chain"][k]["address"].as_str().map(str::to_owned))
            .collect();
        if let Some(s) = self.screens.iter().find(|s| s.id == self.cur && s.yours)
            && !chain.contains(&s.address)
        {
            chain.insert(0, s.address.clone());
        }
        self.edit(move |p| {
            own::here(p, &chain, Aim::Part(&a), |p, h| {
                ops::insert_art(
                    p,
                    &h.address(&a),
                    &art,
                    Spot {
                        before,
                        at: Some(at),
                        width: None,
                    },
                )
            })
        });
    }

    // --- Versions ---

    fn compare(&mut self, name: String) {
        self.job(move |p, _| {
            let r = versions::compare(p, &name, None);
            Box::new(move |u: &mut Ui| match r {
                Ok(c) => {
                    let mut t = String::new();
                    if c.only_first.is_empty() && c.only_second.is_empty() && c.diff.is_empty() {
                        t = format!("“{name}” is the same as what you have now.");
                    }
                    let list = |t: &mut String, head: String, v: &[String]| {
                        if !v.is_empty() {
                            *t += &format!("{head}\n");
                            for e in v {
                                *t += &format!("  • {e}\n");
                            }
                        }
                    };
                    list(&mut t, format!("Only in “{name}”:"), &c.only_first);
                    list(&mut t, "Only in what you have now:".into(), &c.only_second);
                    list(&mut t, "Files that differ:".into(), &c.files);
                    u.g().set_compare_text(t.trim_end().into());
                }
                Err(e) => u.say(&e.0, true),
            })
        });
    }

    fn build(&mut self, name: String) {
        if self.building {
            self.say("A build is already running.", true);
            return;
        }
        self.building = true;
        self.g()
            .set_build_text(format!("Building “{name}”…").into());
        let p = self.p.clone();
        let failed = |u: &mut Ui| {
            u.building = false;
            let text = "Studio could not finish the build.";
            u.g().set_build_text(text.into());
            u.say(text, true);
        };
        work::spawn(failed, move || {
            let n = name.clone();
            let r = build::build(&p, &name, &mut |s| {
                let t = format!("“{n}”: {s}…");
                later(move |u| u.g().set_build_text(t.into()));
            });
            later(move |u| {
                u.building = false;
                let t = match r {
                    Ok(b) => format!(
                        "“{name}” is built. Your installed wallet is not touched.\n{}\nIn the same folder: the changes, the flags and notes, and run.sh, which starts it with data of its own.",
                        b.program.display()
                    ),
                    Err(e) => format!("“{name}” did not build: {}", e.0),
                };
                u.say(t.lines().next().unwrap_or(""), t.contains("did not build"));
                u.g().set_build_text(t.into());
                u.lists();
            });
        });
    }

    /// Retain the folder name after an edit or a failed comparison.
    fn earlier_hand(&mut self) {
        if let Some(x) = self.handed.take() {
            self.g().set_export_text(
                format!(
                    "Earlier hand-over at {}. Hand it over again before sending.",
                    x.dir.display()
                )
                .into(),
            );
        }
    }

    fn ready_hand(&mut self, x: Arc<handover::Handed>) {
        let mut text = x.done();
        for m in &x.missing {
            text.push_str(&format!("\nNo picture: {m}"));
        }
        self.handed = Some(x);
        self.g().set_export_text(text.into());
    }

    /// Hand it over (the spec 9): the folder, or what stops it, in the card.
    fn hand_over(&mut self, name: String) {
        if self.exporting {
            self.say("An export is being written.", true);
            return;
        }
        self.exporting = true;
        self.handed = None;
        let g = self.g();
        g.set_exporting(true);
        g.set_export_text("".into());
        g.set_hand_lines(ModelRc::default());
        self.hand_stop = false;
        let p = self.p.clone();
        let failed = |u: &mut Ui| {
            u.exporting = false;
            u.g().set_exporting(false);
            let text = "Studio could not finish the handover. Do not send this folder.";
            u.g().set_export_text(text.into());
            u.say(text, true);
        };
        work::spawn(failed, move || {
            let mut shoot = |s: &[export::Shot]| shots::take(&p, s);
            let mut told = |t: &str| {
                let t = t.to_owned();
                later(move |u| u.g().set_export_text(t.into()));
            };
            let r = handover::make(&p, &name, &mut shoot, &mut told);
            // Each reason a stop names gets its button.
            let named = match &r {
                Ok(_) => Ok(vec![]),
                Err(_) => handover::named(&p),
            };
            later(move |u| {
                u.exporting = false;
                u.g().set_exporting(false);
                let stop = match r {
                    Ok(x) => {
                        u.say(&format!("Exported to {}", x.dir.display()), false);
                        u.ready_hand(Arc::new(x));
                        vec![]
                    }
                    Err(e) => {
                        u.say(e.0.lines().next().unwrap_or_default(), true);
                        let named = named.unwrap_or_else(|why| {
                            u.say(&why.0, true);
                            vec![]
                        });
                        let lines = stop_lines(&e.0, &named);
                        u.hand_stop = lines.iter().any(|l| !l.address.is_empty());
                        u.g().set_export_text("".into());
                        lines
                    }
                };
                let g = u.g();
                g.set_hand_lines(ModelRc::new(VecModel::from(stop)));
            });
        });
    }

    /// The card's stop for reasons to confirm, as it reads now: one that was
    /// confirmed is named no longer, and with none left the stop goes.
    fn hand_now(&mut self) {
        self.job(move |p, _| {
            let now = handover::reasons_stop(p);
            Box::new(move |u: &mut Ui| {
                // Pressed again meanwhile: that answer stands.
                if !u.hand_stop || u.exporting {
                    return;
                }
                let lines = match now {
                    Ok(Some((said, named))) => stop_lines(&said, &named),
                    Ok(None) => vec![],
                    // Not being able to say is never "nothing is left".
                    Err(e) => vec![line(&e.0, "", "")],
                };
                u.hand_stop = !lines.is_empty();
                u.g().set_hand_lines(ModelRc::new(VecModel::from(lines)));
            })
        });
    }

    /// Write the page “What I changed” and open it in the browser; an agent's
    /// window opens nothing (the spec 6.5).
    fn show_changed(&mut self) {
        self.show_changed_with(page::write);
    }

    fn page_finished(&mut self, result: Option<studio_engine::Result<page::Written>>, open: bool) {
        const FAILED: &str =
            "Studio could not make this page. Nothing in your project was changed.";
        self.changing = false;
        self.g().set_changing(false);
        let text = match result {
            None => FAILED.to_owned(),
            // No changes or a concurrent edit has its own explanation.
            Some(Err(e)) if matches!(e.0.as_str(), page::NOTHING | page::MOVED_ON) => e.0,
            Some(Err(e)) => format!("{FAILED}\n{}", e.0),
            Some(Ok(w)) => {
                let written = format!("Written: {}", w.path.display());
                if open {
                    Self::open_page(self.page_run, w.path, written.clone());
                }
                written
            }
        };
        self.g().set_changed_text(text.into());
    }

    fn show_changed_with(&mut self, write: PageWriter) {
        if self.changing {
            self.say("An export is being written.", true);
            return;
        }
        self.changing = true;
        self.page_run += 1;
        let g = self.g();
        g.set_changing(true);
        g.set_changed_text("Working...".into());
        let p = self.p.clone();
        let open = p.who().kind != studio_engine::who::Kind::Agent;
        let failed = |u: &mut Ui| u.page_finished(None, false);
        work::spawn(failed, move || {
            let r = write(&p, &mut |t| {
                let t = t.to_owned();
                later(move |u| u.g().set_changed_text(t.into()));
            });
            later(move |u| u.page_finished(Some(r), open));
        });
    }

    // It may stay as long as the browser does: the window goes on.
    fn open_page(run: u64, path: PathBuf, written: String) {
        let failed = move |u: &mut Ui| {
            if u.page_run == run {
                u.g().set_changed_text(
                    format!("{written}\nStudio could not open it. Open it in a browser.").into(),
                );
            }
        };
        work::spawn(failed.clone(), move || {
            let opened = std::process::Command::new("xdg-open")
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if !opened.is_ok_and(|s| s.success()) {
                later(failed);
            }
        });
    }

    fn start_build(&mut self, name: &str) {
        let dir = build::builds_dir().join(name);
        let child = build::start(&dir).map_err(|e| e.0).and_then(|mut c| {
            c.env_remove("SLINT_LIVE_PREVIEW")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())
        });
        match child {
            Ok(_) => self.say(
                &format!("The build “{name}” is starting in its own window."),
                false,
            ),
            Err(e) => self.say(&format!("{} did not start: {e}", dir.display()), true),
        }
    }

    /// Edits made from the command line show here too.
    fn poll(&mut self) {
        if let Some((since, action)) = self.edit_clock {
            let seconds = since.elapsed().as_secs();
            if seconds > 0 {
                let unit = if seconds == 1 { "second" } else { "seconds" };
                let status = format!("{action} ({seconds} {unit})…");
                if self.g().get_status().as_str() != status {
                    self.say(&status, false);
                }
            }
        }
        // With no app, after a build that failed, a change is built.
        if self.busy || self.asking.is_some() || (self.app.is_some() && !self.ready) {
            return;
        }
        let s = journal::stamp(&self.p);
        if s == self.stamp {
            // While Review stays open, notice ordinary external edits too.
            // Only compare directory marks here. Review checks the tree on
            // its worker, including changes that the marks cannot distinguish.
            if self.handed.is_some()
                && self.g().get_tab() == 3
                && !Seen::of(&self.p).is_ok_and(|s| s == self.seen)
            {
                self.earlier_hand();
                self.review();
            }
            return;
        }
        self.stamp = s;
        self.busy(true);
        let reviewing = self.g().get_tab() == 3;
        self.job_or(Self::refresh_stopped, move |p, c| {
            let fresh = Fresh::read(p, c, reviewing);
            Box::new(move |u: &mut Ui| {
                let o = Outcome {
                    message: "Changed from the command line.".into(),
                    ..Outcome::default()
                };
                u.edited(o, fresh, false);
            })
        });
    }
}

fn colour(index: i32, hex: &str, first: &[&str]) -> Option<String> {
    if !hex.trim().is_empty() {
        return Some(hex.trim().to_owned());
    }
    let i = index.max(0) as usize;
    match first.get(i) {
        Some(&OWN) => Some("none".into()),
        Some(_) => None,
        None => ops::COLOURS.get(i - first.len()).map(|c| c.0.to_owned()),
    }
}

const SAME: &str = "Change one of the boxes first. Nothing was changed.";

/// What a box says, when it is not what it said before.
fn changed<T: PartialEq>(now: T, was: T) -> Option<T> {
    (now != was).then_some(now)
}

/// The colour chosen in the list or written as a number, whichever is new.
fn new_colour(now: (i32, &str), was: (i32, &str), first: &[&str]) -> Option<String> {
    match (changed(now.1.trim(), was.1), changed(now.0, was.0)) {
        (Some(hex), _) if !hex.is_empty() => Some(hex.to_owned()),
        (_, Some(i)) => colour(i, "", first),
        _ => None,
    }
}

fn number(s: &str) -> Result<Option<f32>, String> {
    let t = s.trim().trim_end_matches("px").trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse()
        .map(Some)
        .map_err(|_| format!("“{s}” is not a number."))
}

fn wire_up(win: &StudioWindow) {
    let g = win.global::<Studio>();
    g.on_undo(|| later(Ui::undo));
    g.on_redo(|| later(Ui::redo));
    g.on_set_mode(|e| later(move |u| u.mode(e)));
    g.on_look(|d, p| {
        later(move |u| {
            if !d.is_empty() {
                u.look.0 = d.to_string();
            }
            if !p.is_empty() {
                u.look.1 = p.to_string();
            }
            u.send(&json!({"cmd": "look", "design": d.as_str(), "palette": p.as_str()}));
        });
    });
    g.on_restart_app(|| {
        later(|u| {
            if !u.busy || u.app.is_none() {
                u.after.select = u.selected.clone();
                u.rebuild(false);
            }
        });
    });
    g.on_go(|id| later(move |u| u.jump(&id)));
    g.on_find(|| later(Ui::find));
    g.on_crumb(|a| {
        later(move |u| {
            // No name is the screen itself.
            let page = u.screens.iter().find(|s| s.id == u.cur);
            let a = match &*a {
                "" => page.map_or(String::new(), |s| s.address.clone()),
                a => a.to_owned(),
            };
            u.send(&json!({"cmd": "select", "address": a}));
        });
    });
    g.on_searched(|_| later(|u| u.list_screens()));
    g.on_save_screen_note(|t| {
        later(move |u| {
            let a = u
                .screens
                .iter()
                .find(|s| s.id == u.cur)
                .map(|s| s.address.clone());
            if let Some(a) = a {
                u.edit(move |p| ops::note(p, &a, &t));
            }
        });
    });
    g.on_ask_wish(|whole| later(move |u| u.ask_wish(whole)));
    g.on_change_wish(|whole, id| later(move |u| u.change_wish(whole, id.into())));
    g.on_mark_wish(|id, what| later(move |u| u.mark_wish(id.into(), what)));
    g.on_go_wish(|a, s| later(move |u| u.go_wish(&a, &s)));
    g.on_go_way(|a| later(move |u| u.go_part(&a)));
    g.on_go_part(|a| later(move |u| u.go_part(&a)));
    g.on_reasons_opened(|| later(Ui::reasons_opened));
    // Done at once: a key is about the row as it stands now.
    g.on_reason_key(|k| {
        with(|u| u.reason_key(&k));
    });
    g.on_reason_list_chosen(|i| {
        with(|u| u.reason_list(i.max(0) as usize));
    });
    g.on_reason_row_chosen(|i| {
        with(|u| u.reason_row(i.max(0) as usize));
    });
    g.on_step(|d| later(move |u| u.step(&d)));
    g.on_hide(|| later(Ui::hide));
    g.on_show(|a| {
        later(move |u| {
            let a = if a.is_empty() {
                u.selected.clone().unwrap_or_default()
            } else {
                a.to_string()
            };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::show(p, &h.address(&a))
                })
            });
        });
    });
    g.on_earlier(|| later(|u| u.order(false)));
    g.on_later(|| later(|u| u.order(true)));
    g.on_set_text(|id, words, all| {
        if studio_engine::secrets::holds_secret(&words) {
            // Never capture the refused draft in a pending edit or dialog.
            later(move |u| u.refuse_words(&id));
            return;
        }
        later(move |u| {
            let chain = u.through();
            u.edit(move |p| own::words_here(p, &chain, &id, &words, all));
        });
    });
    g.on_add_placeholder(|words, all| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::add_placeholder(p, &h.address(&a), &words, all)
                })
            });
        });
    });
    g.on_set_style(|size, weight, color, hex, align, all| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            let was = &u.style_was;
            let size = match changed(&*size, &was.0).map_or(Ok(None), number) {
                Ok(s) => s,
                Err(e) => return u.say(&e, true),
            };
            let s = NewStyle {
                size,
                weight: changed(weight, was.1)
                    .and_then(|w| WEIGHTS.get((w - 1).max(-1) as usize).map(|w| w.1)),
                color: new_colour((color, &hex), (was.2, &was.3), &[AS_IS]),
                align: changed(align, was.4)
                    .and_then(|a| SIDES.get((a - 1).max(-1) as usize))
                    .map(|s| (*s).to_owned()),
            };
            if s == NewStyle::default() {
                return u.say(SAME, true);
            }
            let chain = u.through();
            let (shown, others) = (u.shown.clone(), u.others.clone());
            u.edit(move |p| look::restyle(p, &chain, &a, &s, all, &shown, &others));
        });
    });
    g.set_pieces(rows(
        yours::PIECES
            .iter()
            .enumerate()
            .map(|(i, x)| PieceRow {
                id: x.id.into(),
                name: x.name.into(),
                about: x.about.into(),
                group: x.group.into(),
                first: i == 0 || yours::PIECES[i - 1].group != x.group,
            })
            .collect(),
    ));
    g.on_new_screen(|name, from| {
        later(move |u| {
            let name = name.to_string();
            let before = (u.cur.clone(), u.selected.clone());
            let start = yours::STARTS
                .get(usize::try_from(from).unwrap_or(0))
                .map_or(yours::Start::Blank, |s| s.0);
            if let Ok(n) = yours::names(&name) {
                // Shown once the app has it.
                u.goto = Some(n.route.clone());
                u.cur = n.route;
            }
            u.g().set_new_name("".into());
            u.prior = Some(before);
            // The new screen shows in the list, whatever was being looked for.
            u.g().set_search("".into());
            u.edit(move |p| yours::new_screen_from(p, &name, start));
        });
    });
    g.on_copy_screen(|name| {
        later(move |u| {
            let Some(s) = u.screens.iter().find(|s| s.id == u.cur) else {
                return;
            };
            let name = match name.trim() {
                "" => copy::copy_name(&u.p, &s.title),
                n => n.to_owned(),
            };
            let from = s.id.clone();
            u.g().set_copy_name("".into());
            // The app says what shows now; the copy follows it.
            if u.app.is_some() {
                u.say("Copying what the app shows…", false);
                u.send(&json!({"cmd": "seen", "from": from, "name": name}));
            } else {
                u.copy(from, name, None);
            }
        });
    });
    g.on_rename_screen(|name| {
        later(move |u| {
            let (cur, name) = (u.cur.clone(), name.to_string());
            u.prior = Some((cur.clone(), u.selected.clone()));
            if let Ok(n) = yours::names(&name) {
                u.cur = n.route;
            }
            u.edit(move |p| yours::rename_screen(p, &cur, &name));
        });
    });
    g.on_delete_screen(|| {
        later(move |u| {
            u.prior = Some((u.cur.clone(), u.selected.clone()));
            let cur = std::mem::replace(&mut u.cur, "start".into());
            // The app showed it: it shows Start now.
            u.goto = Some(u.cur.clone());
            u.edit(move |p| yours::delete_screen(p, &cur));
        });
    });
    g.on_promote_screen(|| {
        later(move |u| {
            let cur = u.cur.clone();
            u.edit(move |p| yours::promote_screen(p, &cur));
        });
    });
    g.on_why_not(|r| studio_engine::overrides::why_not(&r).into());
    g.on_name_why_not(|n| studio_engine::who::why_no_name(&n).into());
    g.on_who_is(|person, name| later(move |u| u.who_is(person, &name)));
    g.on_ask_made(|| later(Ui::ask_made));
    g.on_ask_cancelled(|| later(Ui::ask_cancelled));
    g.on_review_opened(|| later(Ui::review));
    g.on_keep(|path| later(move |u| u.keep(path.into())));
    g.on_put_back(|path, core| later(move |u| u.put_back(path.into(), core)));
    g.on_delete_part(|| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            u.prior = Some((u.cur.clone(), u.selected.clone()));
            u.after.select = None;
            u.selected = None;
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    yours::delete_part(p, &h.address(&a))
                })
            });
        });
    });
    g.on_add_piece(|at| {
        later(move |u| {
            let Some(a) = u.selected.clone() else {
                return u.say("Click a part of a screen of yours first.", true);
            };
            let piece = u.g().get_piece().to_string();
            let place = match at {
                0 => yours::Place::Before,
                2 => yours::Place::Inside,
                _ => yours::Place::After,
            };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    yours::add_piece(p, &h.address(&a), &piece, place)
                })
            });
        });
    });
    g.on_target_chosen(|| later(Ui::target_chosen));
    g.on_wire(|i| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            let r = (i as usize).checked_sub(1);
            let r = r.and_then(|i| u.targets().nth(i).map(|s| s.route.clone()));
            match r {
                Some(r) => {
                    let chain = u.through();
                    u.edit(move |p| {
                        own::here(p, &chain, Aim::Button(&a), |p, h| {
                            ops::wire(p, &h.address(&a), &r)
                        })
                    });
                }
                _ => u.say(
                    "Choose the screen it should open first. Nothing was changed.",
                    true,
                ),
            }
        });
    });
    g.on_set_art(|width, align, color, hex| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            let was = &u.art_was;
            let width = match changed(&*width, &was.0).map_or(Ok(None), number) {
                Ok(s) => s,
                Err(e) => return u.say(&e, true),
            };
            let n = NewArt {
                width,
                align: changed(align, was.1)
                    .and_then(|a| SIDES.get(a as usize))
                    .map(|s| (*s).to_owned()),
                color: new_colour((color, &hex), (was.2, &was.3), &[AS_IS, OWN]),
                by: None,
            };
            if n == NewArt::default() {
                return u.say(SAME, true);
            }
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::edit_art(p, &h.address(&a), &n)
                })
            });
        });
    });
    g.on_nudge(|x, y| {
        later(move |u| {
            let Some(a) = u.selected.clone() else { return };
            let n = NewArt {
                by: Some((x, y)),
                ..NewArt::default()
            };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::edit_art(p, &h.address(&a), &n)
                })
            });
        });
    });
    g.on_remove_art(|| {
        later(|u| {
            let own_art = u.g().get_art_own();
            let Some(a) = u.selected.clone() else { return };
            let (shown, others) = (u.shown.clone(), u.others.clone());
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    let a = h.address(&a);
                    if own_art {
                        ops::remove_art(p, &a)
                    } else {
                        ops::hide_seen(p, &a, &shown, &others)
                    }
                })
            });
        });
    });
    g.on_save_part_note(|t| {
        later(move |u| {
            if u.selected.is_none() {
                return;
            }
            // The part the card shows: the one just chosen may still be read.
            let a = u.wished_part.clone();
            u.edit(move |p| ops::note(p, &a, &t));
        });
    });
    g.on_filter_art(|_, _, _| later(Ui::filter));
    g.on_pick_art(|id| later(move |u| u.pick(&id)));
    g.on_open_design(|id| later(move |u| u.pick(&id)));
    g.on_art_in(|b| later(move |u| u.insert(b)));
    g.on_art_replace(|| {
        later(|u| {
            let (Some(a), art) = (u.selected.clone(), u.picked.clone()) else {
                return;
            };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::replace_art(p, &h.address(&a), &art)
                })
            });
        });
    });
    g.on_art_behind(|| {
        later(|u| {
            let (Some(a), art) = (u.selected.clone(), u.picked.clone()) else {
                return;
            };
            let chain = u.through();
            u.edit(move |p| {
                own::here(p, &chain, Aim::Part(&a), |p, h| {
                    ops::set_background(p, &h.address(&a), &art)
                })
            });
        });
    });
    g.on_drag_moved(|id, x, y| later(move |u| u.drag(&id, x, y)));
    g.on_drag_ended(|_, x, y| later(move |u| u.drag_end(x, y)));
    g.on_save_version(|n| later(move |u| u.edit(move |p| versions::save(p, &n))));
    g.on_load_version(|n| later(move |u| u.edit(move |p| versions::load(p, &n))));
    g.on_compare_version(|n| later(move |u| u.compare(n.into())));
    g.on_build_version(|n| later(move |u| u.build(n.into())));
    g.on_show_changed(|| later(|u| u.show_changed()));
    g.on_hand_over(|n| later(move |u| u.hand_over(n.into())));
    g.on_go_reason(|id| later(move |u| u.go_reason(id.into())));
    g.on_start_build(|n| later(move |u| u.start_build(&n)));
}

/// Is a text box in use? Then keys such as Ctrl+Z are for its words.
fn typing(w: &slint::Window) -> bool {
    let inner = i_slint_core::window::WindowInner::from_pub(w);
    let item = inner.focus_item.borrow().upgrade();
    item.is_some_and(|i| {
        i.downcast::<i_slint_core::items::TextInput>()
            .is_some_and(|t| t.as_pin_ref().enabled())
    })
}

/// Shortcuts work whatever was clicked last, so they are taken from the
/// window itself.
fn shortcuts(win: &StudioWindow) {
    use slint::winit_030::{EventResult, winit};
    use winit::event::{ElementState, WindowEvent};
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let mods = std::cell::Cell::new(ModifiersState::empty());
    win.window().on_winit_window_event(move |w, e| match e {
        WindowEvent::ModifiersChanged(m) => {
            mods.set(m.state());
            EventResult::Propagate
        }
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
            let m = mods.get();
            // Esc on an open dialog is its Cancel, wherever the keys are.
            if event.logical_key == Key::Named(NamedKey::Escape)
                && with(|u| u.asking.is_some()) == Some(true)
            {
                later(Ui::ask_cancelled);
                return EventResult::PreventDefault;
            }
            if !m.control_key() && !m.alt_key() {
                return EventResult::Propagate;
            }
            let k = match &event.logical_key {
                Key::Named(NamedKey::ArrowUp) => "Up".to_owned(),
                Key::Named(NamedKey::ArrowDown) => "Down".to_owned(),
                Key::Named(NamedKey::ArrowLeft) => "Left".to_owned(),
                Key::Named(NamedKey::ArrowRight) => "Right".to_owned(),
                Key::Character(c) => c.to_lowercase(),
                _ => return EventResult::Propagate,
            };
            // The text box's own: undo and redo of its words.
            if ["z", "y"].contains(&&*k) && typing(w) {
                return EventResult::Propagate;
            }
            let used = with(|u| u.key(&k, m.control_key(), m.shift_key(), m.alt_key()));
            if used == Some(true) {
                EventResult::PreventDefault
            } else {
                EventResult::Propagate
            }
        }
        _ => EventResult::Propagate,
    });
}

fn arg(k: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter()
        .position(|x| x == k)
        .and_then(|i| a.get(i + 1).cloned())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::from(1)
        }
    }
}

/// Who the window is from its start (the spec 2.3).
fn at_start(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
) -> studio_engine::Result<Option<studio_engine::who::Who>> {
    // `--agent` with no name after it is given a bad one, and refused.
    let agent = (args.iter().position(|a| a == "--agent"))
        .map(|i| args.get(i + 1).map_or("", |v| v.as_str()));
    let person = args.iter().any(|a| a == "--person");
    studio_engine::who::window(person, agent, env)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Before anything is made or opened.
    let args: Vec<String> = std::env::args().collect();
    let started = at_start(&args, &studio_engine::who::environment).map_err(|e| e.0)?;
    let repo = arg("--repo").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        PathBuf::from,
    );
    let name = arg("--project").unwrap_or_else(|| "trial".into());
    let (p, said) = projects::open_or_make(&repo, &name).map_err(|e| e.0)?;
    let mut p = p.in_window();
    if let Some(who) = started {
        p = p.by(who);
    }
    eprintln!("The project is in {}", p.root().display());
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(arg("--renderer").unwrap_or_else(|| "femtovg".into()))
        .select()?;
    // Two windows on one project would fight over the same app and files.
    let _one = app::only(&p)?;
    let win = StudioWindow::new()?;
    open(&win, p, &name, said.as_deref());
    let poll = slint::Timer::default();
    poll.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(500),
        || {
            with(Ui::poll);
        },
    );
    win.show()?;
    // The app closes with Studio, not the other way round.
    slint::run_event_loop()?;
    // An edit that is being looked at is in the files: it is made or put back
    // before Studio ends.
    let (done, ended) = std::sync::mpsc::channel();
    with(|u| {
        u.job(move |_, _| {
            let _ = done.send(());
            Box::new(|_| {})
        });
    });
    // No limit of its own: an edit is looked at more than once, each time with its
    // own limit, and leaving in between would leave an unchecked edit in the files.
    let _ = ended.recv();
    with(|u| {
        if let Some(mut a) = u.app.take() {
            a.stop();
        }
    });
    Ok(())
}

/// Put the window on the project: its callbacks, its state and its lists, and
/// what happened to the project as it was opened.
fn open(win: &StudioWindow, p: Project, name: &str, said: Option<&str>) {
    win.set_window_title(format!("Refugium Studio: {name}").into());
    wire_up(win);
    shortcuts(win);
    {
        let g = win.global::<Studio>();
        g.set_project(name.into());
        g.set_mine(
            art::library_dir(&p)
                .join("mine")
                .canonicalize()
                .unwrap_or_else(|_| art::library_dir(&p).join("mine"))
                .display()
                .to_string()
                .into(),
        );
        let names = || ops::COLOURS.iter().map(|c| c.0.to_owned());
        g.set_colors(strings([AS_IS.to_owned()].into_iter().chain(names())));
        g.set_art_colors(strings(
            [AS_IS.to_owned(), OWN.to_owned()]
                .into_iter()
                .chain(names()),
        ));
    }
    let seen = Seen::of(&p);
    let unread = seen.as_ref().err().map(|e| e.0.clone());
    let ui = Ui {
        win: win.clone_strong(),
        jobs: work::start(p.clone()),
        build: app::build,
        stamp: journal::stamp(&p),
        p,
        app: None,
        run: 0,
        ready: false,
        screens: vec![],
        ways: HashMap::new(),
        notes: vec![],
        cur: arg("--screen").unwrap_or_default(),
        selected: None,
        shown: vec![],
        others: vec![],
        gone: vec![],
        near: vec![],
        trail: vec![],
        style_was: StyleBoxes::default(),
        art_was: ArtBoxes::default(),
        info: None,
        changes: 0,
        old_open: false,
        may_for: None,
        may_part: None,
        may_gen: 0,
        wire_gen: 0,
        lib: vec![],
        thumbs: HashMap::new(),
        picked: String::new(),
        seen: seen.unwrap_or_default(),
        busy: false,
        edit_clock: None,
        after: After::default(),
        drag: None,
        place: None,
        then: None,
        goto: None,
        quiet: false,
        starting: false,
        look: ("Map".into(), "Midnight".into()),
        building: false,
        exporting: false,
        handed: None,
        hand_stop: false,
        changing: false,
        page_run: 0,
        designs: vec![],
        named: String::new(),
        asking: None,
        person_file: studio_engine::who::person_file(),
        prior: None,
        came_from: HashMap::new(),
        review_run: 0,
        promotable: HashSet::new(),
        reasons: reasons_tab::Tab::default(),
        wishes: Ok(vec![]),
        wish_funds: HashSet::new(),
        part_funds: false,
        part_stamp: String::new(),
        screen_stamp: String::new(),
        wished_part: String::new(),
        wish_sent: None,
    };
    UI.with(|u| *u.borrow_mut() = Some(ui));
    with(|u| {
        u.show_who();
        u.filter();
        u.lists();
        if let Some(e) = &unread {
            u.say(e, true);
        }
        if let Some(s) = said {
            u.opened(s);
        }
    });
}

#[cfg(test)]
#[path = "rows.rs"]
mod rows;
