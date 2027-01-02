//! The wallet, running from its source in a Studio project, with made-up data.
//! The Studio window starts this program and talks to it in JSON lines: what to
//! show comes in on standard input, what the holder clicks goes out on standard
//! output. It is never part of the wallet itself.

mod drawn;
mod numbers;
mod overlay;
mod pos;
mod samples;

use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use i_slint_core::lengths::{LogicalPoint, LogicalRect};
use mr_gui::ui::{AppWindow, Theme};
use serde_json::{Value, json};
use slint::ComponentHandle;
use slint::winit_030::winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use slint::winit_030::winit::keyboard::{Key, ModifiersState, NamedKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};

use overlay::{Marks, Overlay};
use pos::{Hit, Map};

/// The app never touches the desktop's clipboard from here.
#[derive(Default)]
struct NoClipboard(RefCell<String>);

struct State {
    /// The content the elements were last read for.
    known: RefCell<pos::Stamp>,
    /// A change is being waited for.
    waiting: RefCell<bool>,
    /// A change loaded, and was read, before Studio's word of it came.
    noticed: RefCell<bool>,
    app: slint::Weak<AppWindow>,
    session: mr_gui::shell::Installed,
    project: studio_engine::Project,
    map: RefCell<Map>,
    places: RefCell<(Option<Instant>, pos::Shot)>,
    edit: RefCell<bool>,
    marks: Rc<RefCell<Marks>>,
    mouse: RefCell<LogicalPoint>,
    mods: RefCell<ModifiersState>,
    hovered: RefCell<Instant>,
    selected: RefCell<Option<usize>>,
    clicked: RefCell<LogicalPoint>,
    last_route: RefCell<String>,
    ids: RefCell<String>,
    /// The picture the copy check keeps.
    kept: RefCell<Option<mr_gui::screenshot::Frame>>,
}

fn say(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn rect(r: &LogicalRect) -> Value {
    json!([r.origin.x, r.origin.y, r.size.width, r.size.height])
}

impl State {
    /// Where everything is, read again when older than a quarter of a second.
    fn look(&self, app: &AppWindow) {
        let old = self
            .places
            .borrow()
            .0
            .is_none_or(|t| t.elapsed() > Duration::from_millis(250));
        if old {
            let p = self.map.borrow().shot(app);
            *self.places.borrow_mut() = (Some(Instant::now()), p);
        }
    }

    fn moved(&self) {
        self.places.borrow_mut().0 = None;
    }

    fn chain(&self, app: &AppWindow, p: LogicalPoint) -> Vec<Hit> {
        self.look(app);
        self.map.borrow().at(&self.places.borrow().1, p)
    }

    fn said(&self, v: Vec<pos::Said>) -> Vec<Value> {
        let map = self.map.borrow();
        let act = self.app.upgrade().map(|a| a.global::<Theme>().get_amber());
        v.into_iter()
            .filter(|s| !s.text.is_empty())
            .map(|s| {
                let at: Vec<String> = s.at.iter().map(|&e| map.tree.address(e)).collect();
                json!({"text": s.text, "rect": rect(&s.rect), "at": at,
                    "amber": s.color == act})
            })
            .collect()
    }

    /// The parts beside an element, and beside each part around it, that do not
    /// show now, so that a move steps over them.
    fn gone(&self, e: usize) -> Vec<String> {
        let map = self.map.borrow();
        let shot = self.places.borrow();
        std::iter::successors(Some(e), |&e| map.tree.elems[e].parent)
            .flat_map(|e| &map.tree.elems[e].children)
            .chain(
                (map.tree.elems[e].parent)
                    .iter()
                    .flat_map(|&p| &map.tree.elems[p].children),
            )
            .filter(|&&c| !shot.1.shows(c))
            .map(|&c| map.tree.address(c))
            .collect()
    }

    /// What the parts beside an element, and beside each part around it, say
    /// now, so that a move names what it passed by what is on the screen.
    fn beside(&self, e: usize) -> Vec<(String, String)> {
        let map = self.map.borrow();
        let shot = self.places.borrow();
        std::iter::successors(map.tree.elems[e].parent, |&e| map.tree.elems[e].parent)
            .flat_map(|p| &map.tree.elems[p].children)
            .filter_map(|&c| {
                let said = shot.1.words_of(&map.tree, c).into_iter().map(|s| s.text);
                let words = said
                    .into_iter()
                    .find(|s| s.chars().any(char::is_alphabetic))?;
                Some((map.tree.address(c), words))
            })
            .collect()
    }

    /// `whole`: every copy of the last part, not only the one under the pointer.
    fn describe(&self, chain: &[Hit], pick: usize, whole: bool) -> Value {
        let map = self.map.borrow();
        let shot = self.places.borrow();
        let words = |h: &Hit, whole: bool| {
            if whole {
                shot.1.words_of(&map.tree, h.elem)
            } else {
                shot.1.words_in(&map.tree, h)
            }
        };
        let last = chain.len().saturating_sub(1);
        let mut texts = (chain.get(pick)).map_or_else(Vec::new, |h| words(h, whole));
        // What a row of copies of the part says in the other copies.
        let mut others: Vec<String> = match chain.get(pick) {
            Some(_) if whole && texts.len() > 1 && chain[pick].is_text(&map.tree) => {
                texts.split_off(1).into_iter().map(|s| s.text).collect()
            }
            Some(h) => (words(h, true).into_iter().map(|s| s.text))
                .filter(|o| !texts.iter().any(|s| s.text == *o))
                .collect(),
            None => vec![],
        };
        others.dedup();
        json!({
            "others": others,
            "gone": chain.iter().flat_map(|h| self.gone(h.elem))
                .collect::<std::collections::BTreeSet<_>>(),
            "beside": chain.iter().flat_map(|h| self.beside(h.elem))
                .collect::<std::collections::BTreeMap<_, _>>(),
            "chain": chain.iter().enumerate().map(|(i, h)| {
                let words = words(h, whole && i == last).into_iter().map(|s| s.text)
                    .find(|s| s.chars().any(char::is_alphabetic));
                json!({
                    "address": map.tree.address(h.elem),
                    "type": map.tree.elems[h.elem].type_name,
                    "name": map.tree.elems[h.elem].name,
                    "title": studio_engine::ops::named(&map.tree, h.elem, words.as_deref()),
                    "rect": rect(&h.rect),
                    "words": words,
                })
            }).collect::<Vec<_>>(),
            "pick": pick,
            "texts": self.said(texts),
        })
    }

    fn redraw(&self, app: &AppWindow) {
        app.window().request_redraw();
    }

    fn select(&self, app: &AppWindow, e: Option<usize>, near: Option<LogicalRect>) {
        *self.selected.borrow_mut() = e;
        self.look(app);
        let rects = e.map(|e| self.places.borrow().1.rects(&self.map.borrow().tree, e));
        {
            let mut m = self.marks.borrow_mut();
            m.selected = rects
                .map(|r| match near {
                    Some(n) => vec![n],
                    _ => r,
                })
                .unwrap_or_default();
            m.insert = None;
        }
        self.redraw(app);
    }

    /// Select a part by name and say what it is. Under the last click it is
    /// that copy of it, with the parts around it there.
    fn choose(&self, app: &AppWindow, e: Option<usize>, address: String) {
        self.look(app);
        let click = *self.clicked.borrow();
        let mut chain = self.chain(app, click);
        let mut whole = false;
        let mut pick = e.and_then(|e| chain.iter().position(|h| h.elem == e));
        if pick.is_none()
            && let Some(e) = e
        {
            chain = self.map.borrow().around(&self.places.borrow().1, e);
            pick = chain.len().checked_sub(1);
            whole = true;
        }
        let near = pick.filter(|_| !whole).map(|i| chain[i].rect);
        self.select(app, e, near);
        let mut d = match pick {
            Some(i) => self.describe(&chain, i, whole),
            None => json!({"gone": [], "chain": [], "pick": 0, "texts": []}),
        };
        d["ev"] = "selected".into();
        d["address"] = address.into();
        let rs = self.marks.borrow().selected.clone();
        d["rects"] = rs.iter().map(rect).collect();
        say(d);
    }

    /// The part beside, in or around the selected one that shows now.
    fn step(&self, to: &str, screen: &str) -> Option<usize> {
        let map = self.map.borrow();
        let t = &map.tree;
        let shot = &self.places.borrow().1;
        let shown =
            |v: &[usize]| -> Vec<usize> { v.iter().copied().filter(|&c| shot.shows(c)).collect() };
        let inside = |e: usize| {
            let own = shown(&t.elems[e].children);
            let root = t.comp_of(e).map(|c| t.comps[c].root);
            match root {
                Some(r) if own.is_empty() => shown(&t.elems[r].children),
                _ => own,
            }
        };
        // Through parts that hold one part only, to where there is a choice.
        let enter = |e: usize| {
            let mut at = inside(e).first().copied()?;
            while let Some(&next) = inside(at).first().filter(|_| {
                t.elems[at]
                    .parent
                    .is_some_and(|p| shown(&t.elems[p].children).len() == 1)
            }) {
                at = next;
            }
            Some(at)
        };
        let page = t.find(screen).ok().filter(|&e| shot.shows(e));
        let Some(at) = *self.selected.borrow() else {
            let page = page?;
            return enter(page).or(Some(page));
        };
        let click = *self.clicked.borrow();
        let mut chain: Vec<usize> = (map.at(shot, click).iter().map(|h| h.elem)).collect();
        let pick = match chain.iter().position(|&e| e == at) {
            Some(i) => i,
            None => {
                chain = map.around(shot, at).iter().map(|h| h.elem).collect();
                chain.len().checked_sub(1)?
            }
        };
        let out = || pick.checked_sub(1).map(|i| chain[i]);
        let beside = |e: usize, later: bool| {
            let all = shown(&t.elems[t.elems[e].parent?].children);
            let i = all.iter().position(|&c| c == e)?;
            if later {
                all.get(i + 1).copied()
            } else {
                all.get(i.checked_sub(1)?).copied()
            }
        };
        match to {
            "Left" => out().or(t.elems[at].parent),
            "Right" => chain
                .get(pick + 1)
                .copied()
                .or_else(|| inside(at).first().copied()),
            "Up" => beside(at, false).or_else(|| out().filter(|_| Some(at) != page)),
            // Past the last one it goes on after the part around it.
            _ if Some(at) == page => enter(at),
            _ => chain[..=pick]
                .iter()
                .rev()
                .take_while(|&&e| Some(e) != page)
                .find_map(|&e| beside(e, true))
                .or_else(|| enter(at)),
        }
    }

    /// Put the marks back after the screen moved under them.
    fn refresh(&self, app: &AppWindow) {
        self.moved();
        let sel = *self.selected.borrow();
        self.marks.borrow_mut().hover = None;
        self.select(app, sel, None);
    }

    fn click(&self, app: &AppWindow) {
        let p = *self.mouse.borrow();
        let again = (self.clicked.replace(p) - p).length() < 5.0;
        self.moved();
        let chain = self.chain(app, p);
        if chain.is_empty() {
            return;
        }
        let map = self.map.borrow();
        let mut pick = map.pick(&self.places.borrow().1, &chain);
        let mods = *self.mods.borrow();
        // A second click at the same place goes one part deeper; with Alt, one
        // part out.
        if let Some(at) = self
            .selected
            .borrow()
            .and_then(|s| chain.iter().position(|h| h.elem == s))
        {
            if mods.alt_key() {
                pick = at.saturating_sub(1);
            } else if again && at + 1 < chain.len() {
                pick = at + 1;
            }
        }
        drop(map);
        let h = &chain[pick];
        self.select(app, Some(h.elem), Some(h.rect));
        let mut d = self.describe(&chain, pick, false);
        d["ev"] = "click".into();
        d["at"] = json!([p.x, p.y]);
        d["side"] = json!(self.side(&chain, pick, p));
        say(d);
    }

    /// Whether the point is nearer the start or the end of the picked element,
    /// along the direction its parent lays things out.
    fn side(&self, chain: &[Hit], pick: usize, p: LogicalPoint) -> &'static str {
        let map = self.map.borrow();
        let r = chain[pick].rect;
        let t = &map.tree;
        let row = t.elems[chain[pick].elem]
            .parent
            .map(|p| t.base(p))
            .is_some_and(|b| b.starts_with("Horizontal"));
        let before = if row {
            p.x < r.center().x
        } else {
            p.y < r.center().y
        };
        if before { "before" } else { "after" }
    }

    fn hover(&self, app: &AppWindow) {
        let slow = self.hovered.borrow().elapsed() < Duration::from_millis(40);
        if slow {
            return;
        }
        *self.hovered.borrow_mut() = Instant::now();
        let p = *self.mouse.borrow();
        let chain = self.chain(app, p);
        let pick = self.map.borrow().pick(&self.places.borrow().1, &chain);
        let h = chain.get(pick).map(|h| h.rect);
        if self.marks.borrow().hover != h {
            self.marks.borrow_mut().hover = h;
            self.redraw(app);
        }
    }

    /// One command from the Studio window.
    fn command(self: &Rc<State>, v: &Value) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let s = |k: &str| v[k].as_str().unwrap_or("").to_owned();
        match &*s("cmd") {
            "go" => {
                let needs: Vec<samples::Need> = v["needs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|n| {
                        let g = |k: &str| n[k].as_str().unwrap_or("").to_owned();
                        (g("global"), g("prop"), g("value"))
                    })
                    .collect();
                *self.ids.borrow_mut() = s("id");
                let r = samples::go(&app, &self.session, &self.project, &s("route"), &needs);
                *self.last_route.borrow_mut() = samples::route_name(&app);
                self.select(&app, None, None);
                let me = self.clone();
                slint::Timer::single_shot(Duration::from_millis(250), move || {
                    if let Some(app) = me.app.upgrade() {
                        me.refresh(&app);
                        say(json!({"ev": "shown", "id": s2(&me.ids),
                            "route": samples::route_name(&app), "problem": r.err()}));
                    }
                });
            }
            "mode" => {
                let on = v["edit"].as_bool().unwrap_or(true);
                *self.edit.borrow_mut() = on;
                if !on {
                    *self.marks.borrow_mut() = Marks::default();
                    *self.selected.borrow_mut() = None;
                }
                self.redraw(&app);
            }
            "select" => {
                self.moved();
                let e = self.map.borrow().tree.find(&s("address")).ok();
                self.choose(&app, e, s("address"));
            }
            "step" => {
                self.moved();
                self.look(&app);
                match self.step(&s("to"), &s("screen")) {
                    Some(e) => {
                        let a = self.map.borrow().tree.address(e);
                        self.choose(&app, Some(e), a);
                    }
                    None => say(json!({"ev": "nostep", "to": v["to"]})),
                }
            }
            // What is under a point, without selecting it (a drag over the app).
            "hit" => {
                let f = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
                let p = LogicalPoint::new(f("x"), f("y"));
                let mut chain = self.chain(&app, p);
                // On empty ground a picture goes beside the nearest thing.
                if self.map.borrow().bare(&self.places.borrow().1, &chain) {
                    chain = self.map.borrow().near(&self.places.borrow().1, p);
                }
                if chain.is_empty() {
                    self.marks.borrow_mut().insert = None;
                    self.redraw(&app);
                    say(json!({"ev": "hit", "drop": v["drop"], "chain": [], "pick": 0}));
                    return;
                }
                let pick = self.map.borrow().pick(&self.places.borrow().1, &chain);
                let side = self.side(&chain, pick, p);
                {
                    let map = self.map.borrow();
                    let r = chain[pick].rect;
                    let row = map.tree.elems[chain[pick].elem]
                        .parent
                        .map(|p| map.tree.base(p))
                        .is_some_and(|b| b.starts_with("Horizontal"));
                    let mut m = self.marks.borrow_mut();
                    m.hover = Some(r);
                    let (mut o, mut z) = (r.origin, r.size);
                    if row {
                        if side == "after" {
                            o.x += z.width;
                        }
                        z.width = 4.0;
                    } else {
                        if side == "after" {
                            o.y += z.height;
                        }
                        z.height = 4.0;
                    }
                    m.insert = Some(LogicalRect::new(o, z));
                    if v["drop"].as_bool() == Some(true) {
                        m.insert = None;
                        m.hover = None;
                    }
                }
                self.redraw(&app);
                let mut d = self.describe(&chain, pick, false);
                d["ev"] = "hit".into();
                d["at"] = json!([p.x, p.y]);
                d["drop"] = v["drop"].clone();
                d["side"] = json!(side);
                say(d);
            }
            "unmark" => {
                let mut m = self.marks.borrow_mut();
                m.insert = None;
                m.hover = None;
                drop(m);
                self.redraw(&app);
            }
            // The source changed: wait for the reloaded window, then read the
            // elements again.
            "changed" => {
                // The reload may be over before this word of it comes.
                *self.waiting.borrow_mut() = true;
                self.wait_reload(v["address"].as_str().map(str::to_owned), Instant::now());
            }
            "where" => self.place(&app),
            // Beside Studio, where the display lets a program choose.
            "put" => {
                let n = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
                app.window()
                    .set_position(slint::PhysicalPosition::new(n("x"), n("y")));
            }
            "raise" => {
                app.window().with_winit_window(|w| w.focus_window());
            }
            "look" => {
                let t = app.global::<Theme>();
                if !s("design").is_empty() {
                    t.invoke_choose_view(s("design").into());
                }
                if !s("palette").is_empty() {
                    t.invoke_choose_palette(s("palette").into());
                }
            }
            // What a copy of the screen keeps: the parts that show and the
            // words, as the app shows them now.
            "seen" => {
                unfocus(&app);
                say(all_seen(&self.map.borrow(), &app, &v["from"], &v["name"]));
            }
            "texts" => {
                self.moved();
                self.look(&app);
                let t = self.said(self.places.borrow().1.words(&self.map.borrow().tree));
                say(json!({"ev": "texts", "texts": t}));
            }
            "size" => {
                let f = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
                app.window()
                    .set_size(slint::LogicalSize::new(f("w"), f("h")));
            }
            // A picture of the window for an export, with the part framed as
            // Studio frames a selected part.
            "shot" => {
                self.moved();
                self.look(&app);
                let out = s("out");
                let address = s("address");
                let rects = if address.is_empty() {
                    vec![]
                } else {
                    let map = self.map.borrow();
                    map.tree
                        .find(&address)
                        .ok()
                        .map(|e| self.places.borrow().1.rects(&map.tree, e))
                        .unwrap_or_default()
                };
                let r = shot(&app, &rects, std::path::Path::new(&out));
                let remark = match &r {
                    Ok(0) if !address.is_empty() => Some(
                        "the part is not in what the window shows: it is further down, or hidden",
                    ),
                    _ => None,
                };
                say(json!({"ev": "shot", "out": out, "remark": remark,
                    "problem": r.err()}));
            }
            // The copy check (studio/engine/examples/copy_look.rs): the picture of
            // a part is kept, and one of its copy is held against it.
            "keep" | "against" => {
                unfocus(&app);
                self.moved();
                self.look(&app);
                let r = {
                    let map = self.map.borrow();
                    let e = map.tree.find(&s("address")).ok();
                    e.map(|e| self.places.borrow().1.rects(&map.tree, e))
                        .and_then(|v| v.into_iter().reduce(|a, b| a.union(&b)))
                };
                // A place of the window in it, when one is named.
                let place: Option<[f32; 4]> = serde_json::from_value(v["in"].clone()).ok();
                let r = r.map(|r| match place {
                    Some([x, y, w, h]) => LogicalRect::new([x, y].into(), [w, h].into()),
                    None => r,
                });
                // Only as much of the copy as was seen of the screen.
                let r = r.map(|mut r| {
                    if let Some(was) = self
                        .kept
                        .borrow()
                        .as_ref()
                        .filter(|_| s("cmd") == "against")
                    {
                        let k = app.window().scale_factor();
                        // What it has outside the window is not seen.
                        r = r
                            .intersection(&LogicalRect::new([0., 0.].into(), [1e5, 1e5].into()))
                            .unwrap_or(r);
                        r.size.width = r.size.width.min(was.width as f32 / k);
                        r.size.height = r.size.height.min(was.height as f32 / k);
                    }
                    r
                });
                let out = s("out");
                let got = r
                    .ok_or_else(|| "the part does not show".to_owned())
                    .and_then(|r| Ok((r, part_picture(&app, &r)?)));
                match got {
                    Err(e) => say(json!({"ev": s("cmd"), "problem": e})),
                    Ok((r, now)) => {
                        let wrote = mr_gui::screenshot::write_png(&now, std::path::Path::new(&out));
                        let mut v = json!({"ev": s("cmd"), "rect": rect(&r),
                            "problem": wrote.err().map(|e| e.to_string())});
                        if s("cmd") == "keep" {
                            *self.kept.borrow_mut() = Some(now);
                        } else if let Some(was) = &*self.kept.borrow() {
                            let (off, of, spot) = unlike(was, &now);
                            v["spot"] = spot.into();
                            v["off"] = off.into();
                            v["of"] = of.into();
                        }
                        say(v);
                    }
                }
            }
            "quit" => {
                let _ = slint::quit_event_loop();
            }
            other => say(json!({"ev": "problem", "text": format!("unknown command {other}")})),
        }
    }

    fn wait_reload(self: &Rc<State>, select: Option<String>, since: Instant) {
        let me = self.clone();
        slint::Timer::single_shot(Duration::from_millis(60), move || {
            let Some(app) = me.app.upgrade() else { return };
            let new = me.noticed.replace(false) || pos::stamp(&app).at != me.known.borrow().at;
            if !new && since.elapsed() < Duration::from_secs(12) {
                me.wait_reload(select, since);
                return;
            }
            // A frame later the new content has its sizes.
            let me2 = me.clone();
            slint::Timer::single_shot(Duration::from_millis(200), move || {
                *me2.waiting.borrow_mut() = false;
                let Some(app) = me2.app.upgrade() else { return };
                match me2.read_again(&app, select) {
                    Ok(()) => say(json!({"ev": "reloaded", "new": new,
                        "ms": since.elapsed().as_millis() as u64})),
                    Err(e) => say(json!({"ev": "problem", "text": e.0})),
                }
            });
        });
    }

    /// Read the elements again after a reload and mark the selected one.
    fn read_again(
        &self,
        app: &AppWindow,
        select: Option<String>,
    ) -> Result<(), studio_engine::StudioError> {
        *self.known.borrow_mut() = pos::stamp(app);
        let t = studio_engine::slint_tree::Tree::load(&self.project)?;
        *self.map.borrow_mut() = Map::new(&self.project, t);
        self.moved();
        let e = select.and_then(|a| self.map.borrow().tree.find(&a).ok());
        self.marks.borrow_mut().hover = None;
        self.select(app, e, None);
        Ok(())
    }

    fn place(&self, app: &AppWindow) {
        let scale = app.window().scale_factor();
        let p = app
            .window()
            .with_winit_window(|w| w.inner_position().ok())
            .flatten()
            .map(|p| [p.x, p.y]);
        let z = app.window().size();
        say(json!({"ev": "place", "pos": p, "scale": scale, "size": [z.width, z.height]}));
    }

    fn event(self: &Rc<State>, w: &slint::Window, e: &WindowEvent) -> EventResult {
        let Some(app) = self.app.upgrade() else {
            return EventResult::Propagate;
        };
        if let WindowEvent::ModifiersChanged(m) = e {
            *self.mods.borrow_mut() = m.state();
            mr_gui::modifiers::resync(w, m.state());
        }
        if !*self.edit.borrow() {
            return EventResult::Propagate;
        }
        match e {
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(f64::from(w.scale_factor()));
                *self.mouse.borrow_mut() = LogicalPoint::new(p.x, p.y);
                self.hover(&app);
                EventResult::PreventDefault
            }
            WindowEvent::CursorLeft { .. } => {
                self.marks.borrow_mut().hover = None;
                self.redraw(&app);
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if *state == ElementState::Pressed && *button == MouseButton::Left {
                    self.click(&app);
                }
                EventResult::PreventDefault
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // Slint sends a wheel to where it last saw the pointer, and in
                // Edit mode it does not see it move: say where it is.
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 60.0, y * 60.0),
                    MouseScrollDelta::PixelDelta(d) => {
                        let d = d.to_logical::<f32>(f64::from(w.scale_factor()));
                        (d.x, d.y)
                    }
                };
                let p = *self.mouse.borrow();
                w.dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                    position: slint::LogicalPosition::new(p.x, p.y),
                    delta_x: x,
                    delta_y: y,
                });
                let me = self.clone();
                slint::Timer::single_shot(Duration::from_millis(220), move || {
                    if let Some(app) = me.app.upgrade() {
                        me.refresh(&app);
                    }
                });
                EventResult::PreventDefault
            }
            WindowEvent::Resized(_) => {
                let me = self.clone();
                slint::Timer::single_shot(Duration::from_millis(120), move || {
                    if let Some(app) = me.app.upgrade() {
                        me.refresh(&app);
                    }
                });
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    let k = match &event.logical_key {
                        Key::Named(NamedKey::Escape) => "Escape".to_owned(),
                        Key::Named(NamedKey::Delete) => "Delete".to_owned(),
                        Key::Named(NamedKey::ArrowUp) => "Up".to_owned(),
                        Key::Named(NamedKey::ArrowDown) => "Down".to_owned(),
                        Key::Named(NamedKey::ArrowLeft) => "Left".to_owned(),
                        Key::Named(NamedKey::ArrowRight) => "Right".to_owned(),
                        Key::Character(c) => c.to_lowercase(),
                        _ => String::new(),
                    };
                    let m = *self.mods.borrow();
                    if !k.is_empty() {
                        say(json!({"ev": "key", "key": k, "ctrl": m.control_key(),
                            "shift": m.shift_key(), "alt": m.alt_key()}));
                    }
                }
                EventResult::PreventDefault
            }
            _ => EventResult::Propagate,
        }
    }
}

fn s2(s: &RefCell<String>) -> String {
    s.borrow().clone()
}

impl mr_gui::clipboard::Clipboard for NoClipboard {
    fn text(&self) -> Option<String> {
        Some(self.0.borrow().clone()).filter(|s| !s.is_empty())
    }
    fn set_text(&self, t: &str) {
        *self.0.borrow_mut() = t.to_owned();
    }
    fn set_text_excluded(&self, t: &str) {
        self.set_text(t);
    }
    fn clear(&self) {
        self.0.borrow_mut().clear();
    }
}

/// The project this program was built in: the live source is there.
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Everything the window shows and holds, for a copy of the screen.
fn all_seen(map: &Map, app: &AppWindow, from: &Value, name: &Value) -> Value {
    let whole = map.whole(app);
    let (shown, words) = whole.everything(&map.tree);
    let shown: Vec<String> = shown.iter().map(|&e| map.tree.address(e)).collect();
    let texts: Vec<Value> = words
        .into_iter()
        .filter(|w| !w.text.is_empty())
        .map(|w| {
            let at: Vec<String> = w.at.iter().map(|&e| map.tree.address(e)).collect();
            json!({"text": w.text, "at": at, "field": w.field})
        })
        .collect();
    json!({"ev": "seen", "from": from, "name": name,
        "shown": shown, "texts": texts, "state": map.state(app),
        "parts": whole.parts(&map.tree)})
}

/// No part has the keyboard: the ring around the one that had it is no part of
/// a screen's look.
fn unfocus(app: &AppWindow) {
    let w = i_slint_core::window::WindowInner::from_pub(app.window());
    let at = w.focus_item.borrow().upgrade();
    if let Some(item) = at {
        w.set_focus_item(&item, false, i_slint_core::items::FocusReason::Programmatic);
    }
}

/// The part of the window inside `r`, as a picture.
fn part_picture(app: &AppWindow, r: &LogicalRect) -> Result<mr_gui::screenshot::Frame, String> {
    let img = app
        .window()
        .take_snapshot()
        .map_err(|e| format!("the app could not take a picture of itself: {e}"))?;
    let s = app.window().scale_factor();
    let at = |v: f32, most: u32| (v * s).round().clamp(0.0, most as f32) as usize;
    let (x0, x1) = (at(r.min_x(), img.width()), at(r.max_x(), img.width()));
    let (y0, y1) = (at(r.min_y(), img.height()), at(r.max_y(), img.height()));
    let mut rgb = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
    for y in y0..y1 {
        for px in &img.as_slice()[y * img.width() as usize..][x0..x1] {
            rgb.extend([px.r, px.g, px.b]);
        }
    }
    Ok(mr_gui::screenshot::Frame {
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
        rgb,
    })
}

/// How many points of two pictures differ by more than the eye passes over, of
/// how many, and of a hundred points of the square of 32 where most do. A point only
/// one of them has differs. A button gone is little of a picture and all of a
/// square.
fn unlike(a: &mr_gui::screenshot::Frame, b: &mr_gui::screenshot::Frame) -> (u64, u64, u64) {
    let at = |f: &mr_gui::screenshot::Frame, x: u32, y: u32| -> Option<[u8; 3]> {
        if x >= f.width || y >= f.height {
            return None;
        }
        let i = (y as usize * f.width as usize + x as usize) * 3;
        f.rgb.get(i..i + 3).and_then(|p| p.try_into().ok())
    };
    let (w, h) = (a.width.max(b.width), a.height.max(b.height));
    let mut off = 0;
    // Counted in squares of 16: a square of 32 is four of them.
    let (cw, ch) = (w as usize / 16 + 1, h as usize / 16 + 1);
    let mut cells = vec![0u64; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let same = match (at(a, x, y), at(b, x, y)) {
                (Some(p), Some(q)) => p.iter().zip(q).all(|(p, q)| p.abs_diff(q) <= 24),
                _ => false,
            };
            off += u64::from(!same);
            cells[y as usize / 16 * cw + x as usize / 16] += u64::from(!same);
        }
    }
    let four = |i: usize| cells[i] + cells[i + 1] + cells[i + cw] + cells[i + cw + 1];
    let spot = (0..ch - 1)
        .flat_map(|y| (0..cw - 1).map(move |x| y * cw + x))
        .map(four)
        .max()
        .unwrap_or(0);
    (off, u64::from(w) * u64::from(h), spot * 100 / 1024)
}

/// An orange frame around `r` in a picture of `w` by `h` pixels at scale `s`;
/// whether the part is inside the picture.
pub(crate) fn frame(rgb: &mut [u8], (w, h): (u32, u32), s: f32, r: &LogicalRect) -> bool {
    let t = (2.5 * s).round().max(1.0) as i64;
    let x0 = (r.origin.x * s).round() as i64;
    let y0 = (r.origin.y * s).round() as i64;
    let x1 = (r.max_x() * s).round() as i64;
    let y1 = (r.max_y() * s).round() as i64;
    if x1 <= 0 || y1 <= 0 || x0 >= i64::from(w) || y0 >= i64::from(h) {
        return false;
    }
    // The frame stands around the part, and inside the window.
    let (fx0, fy0) = ((x0 - t).max(0), (y0 - t).max(0));
    let (fx1, fy1) = ((x1 + t).min(i64::from(w)), (y1 + t).min(i64::from(h)));
    for y in fy0..fy1 {
        for x in fx0..fx1 {
            let inside = x >= fx0 + t && x < fx1 - t && y >= fy0 + t && y < fy1 - t;
            if !inside {
                let i = ((y * i64::from(w) + x) * 3) as usize;
                rgb[i..i + 3].copy_from_slice(&numbers::FRAME);
            }
        }
    }
    true
}

/// Write a picture of the app's window with an orange frame around each of
/// `rects`; how many frames are inside the window.
fn shot(app: &AppWindow, rects: &[LogicalRect], out: &std::path::Path) -> Result<usize, String> {
    let img = app
        .window()
        .take_snapshot()
        .map_err(|e| format!("the app could not take a picture of itself: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in img.as_slice() {
        rgb.extend([px.r, px.g, px.b]);
    }
    let s = app.window().scale_factor();
    let framed = rects
        .iter()
        .filter(|r| frame(&mut rgb, (w, h), s, r))
        .count();
    let f = mr_gui::screenshot::Frame {
        width: w,
        height: h,
        rgb,
    };
    mr_gui::screenshot::write_png(&f, out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(framed)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = |k: &str| {
        let a: Vec<String> = std::env::args().collect();
        a.iter()
            .position(|x| x == k)
            .and_then(|i| a.get(i + 1).cloned())
    };
    // Nothing of the real app's settings is read or written.
    mr_gui::grid_round::set_settings_dir(None);
    if std::env::args().any(|a| a == "--drawn") {
        return drawn::run(&studio_engine::Project::open(&project_root())?);
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(arg("--renderer").unwrap_or_else(|| "femtovg".into()))
        .select()?;
    let project = studio_engine::Project::open(&project_root())?;
    let map = Map::new(&project, studio_engine::slint_tree::Tree::load(&project)?);
    let app = AppWindow::new()?;
    let session = mr_gui::shell::install_round_with_clipboard(
        &app,
        refugium_view::fixtures::profiles(),
        mr_gui::screenshot::no_node(),
        Rc::new(mr_gui::clock::InstantClock::new()),
        Rc::new(NoClipboard::default()),
    );
    let marks = Rc::new(RefCell::new(Marks::default()));
    let mut over = Overlay::new(marks.clone());
    let w = app.as_weak();
    if app
        .window()
        .set_rendering_notifier(move |state, api| {
            if let Some(a) = w.upgrade() {
                over.event(&state, api, a.window());
            }
        })
        .is_err()
    {
        say(json!({"ev": "problem", "text": "This display can't draw Studio's marks."}));
    }
    let state = Rc::new(State {
        app: app.as_weak(),
        session,
        project,
        map: RefCell::new(map),
        places: RefCell::default(),
        edit: RefCell::new(true),
        marks,
        mouse: RefCell::default(),
        mods: RefCell::default(),
        hovered: RefCell::new(Instant::now()),
        selected: RefCell::new(None),
        clicked: RefCell::default(),
        last_route: RefCell::default(),
        ids: RefCell::default(),
        kept: RefCell::default(),
        known: RefCell::new(pos::stamp(&app)),
        waiting: RefCell::new(false),
        noticed: RefCell::new(false),
    });
    let me = state.clone();
    app.window()
        .on_winit_window_event(move |w, e| me.event(w, e));
    let _ = samples::go(&app, &state.session, &state.project, "start", &[]);

    // Navigation in "Try it" mode is told to Studio.
    let me = state.clone();
    let watch = slint::Timer::default();
    watch.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(300),
        move || {
            if let Some(app) = me.app.upgrade() {
                // A change in two files can load twice.
                if !*me.waiting.borrow() && pos::stamp(&app).at != me.known.borrow().at {
                    let sel = *me.selected.borrow();
                    let a = sel.map(|e| me.map.borrow().tree.address(e));
                    let _ = me.read_again(&app, a);
                    me.noticed.replace(true);
                }
                let r = samples::route_name(&app);
                if *me.last_route.borrow() != r {
                    *me.last_route.borrow_mut() = r.clone();
                    me.refresh(&app);
                    say(json!({"ev": "route", "route": r}));
                }
            }
        },
    );

    thread_local!(static HERE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) });
    HERE.with(|h| *h.borrow_mut() = Some(state.clone()));
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let _ = slint::invoke_from_event_loop(move || {
                HERE.with(|h| {
                    let s = h.borrow().clone();
                    if let Some(s) = s {
                        s.command(&v);
                    }
                });
            });
        }
        // Studio is gone, so the preview goes too.
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    });
    let me = state.clone();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        if let Some(app) = me.app.upgrade() {
            me.moved();
            say(json!({"ev": "ready"}));
            me.place(&app);
        }
    });
    app.run()?;
    Ok(())
}
