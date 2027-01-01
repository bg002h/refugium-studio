//! The Reasons tab (the spec 3.3, 3.8): the engine's lists and pictures,
//! shown, and what a key does there.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use studio_engine::ops::Outcome;
use studio_engine::overrides::{self, Dialog, Via};
use studio_engine::page::{self, Pictures};
use studio_engine::reasons::{self, Listed};
use studio_engine::{Project, StudioError};

use crate::ask::{Asking, Edit};
use crate::{Ui, later, strings, work};

const LISTS: [&str; 5] = [
    "all",
    "to-confirm",
    "confirmed",
    "not-looked-at-again",
    "everyone",
];
const TO_CONFIRM: usize = 1;
/// The tab's place among the tabs.
pub const TAB: i32 = 6;

// T-20, T-19, the busy line of 3.3.
const DRAWING: &str = "Drawing before and after… The first drawing can take some minutes.";
const NONE: &str = "No picture: Studio cannot show this change on a screen.";
const BUSY: &str = "Studio is busy. Wait for the line at the top.";
// T-89.
const CHANGED: &str =
    "The reasons in this row changed. Nothing was confirmed. Look at the row again.";
// T-30.
const CHANGE: [&str; 5] = [
    "Change the reason",
    "The reason as it was stays in the list, with who wrote it.",
    "Why?",
    "Change it",
    "Cancel",
];

#[derive(Default)]
pub struct Tab {
    list: usize,
    /// One member each, but for a group.
    rows: Vec<Vec<Listed>>,
    chosen: usize,
    /// The member of a group that shows.
    member: usize,
    /// The pictures of a reason, and the source they were drawn from.
    pics: HashMap<String, (String, Pictures)>,
    /// The source as it is now.
    /// `None` when it cannot be read: then no picture is of it.
    stamp: Option<String>,
    drawing: bool,
    /// The chosen row was changed from outside and was not pressed on since.
    stale: bool,
    /// Where a confirmation just made goes on: the row holding this reason, or
    /// the last.
    pub next: Option<Option<String>>,
    /// The reason the tab is to open on.
    wanted: Option<String>,
}

impl Tab {
    fn row(&self) -> Option<&Vec<Listed>> {
        self.rows.get(self.chosen)
    }

    fn shown(&self) -> Option<&Listed> {
        self.row()?.get(self.member)
    }

    /// The pictures of `id` as the source is now.
    fn now(&self, id: &str) -> Option<&Pictures> {
        (self.pics.get(id))
            .filter(|p| self.stamp.as_ref() == Some(&p.0))
            .map(|p| &p.1)
    }

    fn row_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.iter().any(|m| m.id == id))
    }

    /// What must be drawn, the first wanted first: the member that shows, the
    /// rest of its group, the next row.
    fn wanted(&self) -> Option<String> {
        let row = self.row()?;
        let next = self.rows.get(self.chosen + 1).and_then(|r| r.first());
        (row.iter().skip(self.member))
            .chain(row.iter().take(self.member))
            .chain(next)
            .find(|m| self.now(&m.id).is_none())
            .map(|m| m.id.clone())
    }
}

/// The rows of a list: in `To confirm` a group is one, where its newest member
/// stands.
fn rows_of(list: usize, all: Vec<Listed>) -> Vec<Vec<Listed>> {
    let mut rows: Vec<Vec<Listed>> = vec![];
    for r in all {
        let group = rows
            .iter_mut()
            .find(|g| list == TO_CONFIRM && g.iter().any(|m| m.same.contains(&r.id)));
        match group {
            Some(g) => g.push(r),
            None => rows.push(vec![r]),
        }
    }
    rows
}

/// What a row names: its reasons and their words.
fn named(row: Option<&Vec<Listed>>) -> Vec<(String, String)> {
    (row.into_iter().flatten())
        .map(|m| (m.id.clone(), m.reason.clone()))
        .collect()
}

impl Ui {
    /// The tab was opened: `To confirm` when it holds a row, else all.
    pub fn reasons_opened(&mut self) {
        self.reasons.list = TO_CONFIRM;
        self.reasons_read();
        if self.reasons.rows.is_empty() {
            self.reasons.list = 0;
            self.reasons_read();
        }
        let want = self.reasons.wanted.take();
        let row = want.as_ref().and_then(|id| self.reasons.row_of(id));
        self.reasons_to(row.unwrap_or(0));
        let member = row.and_then(|r| {
            let id = want.as_ref()?;
            self.reasons.rows[r].iter().position(|m| m.id == *id)
        });
        if let Some(m) = member {
            self.reasons.member = m;
            self.reasons_show();
        }
    }

    /// `Go to it` of a reason: the Reasons tab, opened on it.
    pub fn go_reason(&mut self, id: String) {
        self.reasons.wanted = Some(id);
        self.g().set_tab(TAB);
    }

    fn reasons_to(&mut self, row: usize) {
        self.reasons.chosen = row;
        self.reasons.member = 0;
        self.reasons.stale = false;
        self.reasons_show();
    }

    fn reasons_read(&mut self) {
        let list = self.reasons.list;
        let (rows, count) = match reasons::list(&self.p, LISTS[list]) {
            Ok(l) => (rows_of(list, l.rows), l.count),
            Err(e) => {
                self.say(&e.0, true);
                (vec![], String::new())
            }
        };
        self.reasons.rows = rows;
        self.g().set_reason_count(count.into());
    }

    /// The records may have changed: read them again, and stay on the row.
    /// `outside`: by somebody else than this window.
    pub fn reasons_again(&mut self, outside: bool) {
        if self.g().get_tab() != TAB {
            return;
        }
        let t = &self.reasons;
        let (at, member) = (t.chosen, t.shown().map(|m| m.id.clone()));
        let was = named(t.row());
        self.reasons_read();
        let next = self.reasons.next.take();
        let t = &mut self.reasons;
        let last = t.rows.len().saturating_sub(1);
        let found = match &next {
            Some(want) => want.as_ref().and_then(|id| t.row_of(id)).unwrap_or(last),
            None => member
                .as_ref()
                .and_then(|id| t.row_of(id))
                .unwrap_or(at.min(last)),
        };
        t.chosen = found;
        t.member = (t.rows.get(found))
            .and_then(|r| r.iter().position(|m| Some(&m.id) == member.as_ref()))
            .unwrap_or(0);
        t.stale |= outside && named(t.row()) != was;
        self.reasons_show();
    }

    /// Put the tab up as it is, and have drawn what is not.
    fn reasons_show(&mut self) {
        self.reasons.stamp = match page::source_stamp(&self.p) {
            Ok(s) => Some(s),
            Err(e) => {
                self.say(&e.0, true);
                None
            }
        };
        let texts: Vec<String> = self.reasons.rows.iter().map(|r| self.row_says(r)).collect();
        let t = &self.reasons;
        let g = self.g();
        g.set_reason_list(t.list as i32);
        g.set_reason_rows(strings(texts));
        g.set_reason_chosen(t.chosen as i32);
        let row = t.row().map_or(0, Vec::len);
        let shown = t.shown();
        let first = match shown.map(|m| m.state) {
            Some("to confirm") if row > 1 => format!("Confirm all {row} (Return)"),
            Some("to confirm") => "Confirm (Return)".into(),
            Some("confirmed" | "looked at a second time") => "I looked again (Return)".into(),
            _ => String::new(),
        };
        g.set_reason_first(first.into());
        g.set_reason_has_part(shown.is_some_and(|m| !m.address.is_empty()));
        let pics = shown.and_then(|m| t.now(&m.id));
        let place = shown.filter(|_| row > 1).map(|m| {
            let mut s = format!("{} of {row}: {}", t.member + 1, m.edit);
            if let Some(p) = pics.filter(|p| !p.screen.is_empty()) {
                s += &format!(", on {}", p.screen);
            }
            s
        });
        g.set_reason_place(place.unwrap_or_default().into());
        let image =
            |f: Option<&std::path::PathBuf>| f.and_then(|f| slint::Image::load_from_path(f).ok());
        // T-20 at the top stands until the pictures are drawn again.
        if pics.is_some() && g.get_status() == DRAWING {
            g.set_status("".into());
        }
        let before = image(pics.and_then(|p| p.before.as_ref()));
        let now = image(pics.and_then(|p| p.now.as_ref()));
        g.set_reason_has_before(before.is_some());
        g.set_reason_has_now(now.is_some());
        g.set_reason_before(before.unwrap_or_default());
        g.set_reason_now(now.unwrap_or_default());
        let lines = match (shown, pics) {
            (None, _) => vec![],
            // With no stamp nothing is being drawn; the line at the top says why.
            (Some(_), None) if t.stamp.is_none() => vec![],
            (Some(_), None) => vec![DRAWING.to_owned()],
            (Some(_), Some(p)) => p.lines.clone(),
        };
        g.set_reason_picture_lines(strings(lines));
        g.set_reason_log(strings(shown.map(Listed::log_lines).unwrap_or_default()));
        let files = shown.into_iter().flat_map(|m| &m.records);
        g.set_reason_files(strings(
            files.map(|f| format!("In: {} ({})", f.path, overrides::phrase(&f.kind))),
        ));
        self.reasons_draw();
    }

    /// A row in words; for a group T-84, with every screen once all are found.
    fn row_says(&self, row: &[Listed]) -> String {
        let [first, _, ..] = row else {
            return (row.iter())
                .map(|m| format!("{}: {} [{}]", m.edit, m.reason, m.state))
                .collect();
        };
        let kinds = row.iter().flat_map(|m| &m.records).map(|f| f.kind.as_str());
        let (what, also) = overrides::changes(kinds);
        let mut s = format!(
            "{} reasons with the same words: “{}”. This changes {what}.{}",
            row.len(),
            first.reason,
            also.replace('\n', " ")
        );
        let screens: Option<Vec<&str>> = row
            .iter()
            .map(|m| Some(self.reasons.now(&m.id)?.screen.as_str()))
            .collect();
        let Some(screens) = screens else {
            return s;
        };
        let without = screens.iter().filter(|s| s.is_empty()).count();
        // By name, each once, in the order of the screen list.
        let mut names = BTreeMap::new();
        for n in screens.into_iter().filter(|s| !s.is_empty()) {
            let at = self.screens.iter().position(|s| s.title == n);
            names.insert((at.unwrap_or(usize::MAX), n), n);
        }
        let mut on = names.into_values().collect::<Vec<_>>().join(", ");
        if without > 0 {
            let and = if on.is_empty() { "" } else { " and " };
            on += &format!("{and}{without} without a screen");
        }
        s += &format!(" On: {on}.");
        s
    }

    /// Draw what is wanted next, one reason at a time, beside the window.
    fn reasons_draw(&mut self) {
        if self.reasons.drawing {
            return;
        }
        let (Some(id), Some(stamp)) = (self.reasons.wanted(), self.reasons.stamp.clone()) else {
            return;
        };
        self.reasons.drawing = true;
        let p = self.p.clone();
        // Remember a failed drawing for this source, just like an ordinary
        // error. Otherwise showing the row starts the same job forever.
        let failed = {
            let (id, stamp) = (id.clone(), stamp.clone());
            move |u: &mut Ui| {
                u.reasons.drawing = false;
                let pics = Pictures {
                    lines: vec!["Studio could not draw this picture.".to_owned()],
                    ..Pictures::default()
                };
                u.reasons.pics.insert(id, (stamp, pics));
                if u.g().get_tab() == TAB {
                    u.reasons_show();
                }
            }
        };
        work::spawn(failed, move || {
            let pics = page::reason_pictures(&p, &id).unwrap_or_else(|e| Pictures {
                lines: vec![NONE.to_owned(), e.0],
                ..Pictures::default()
            });
            // Kept only when the source stood still while they were drawn.
            let still = page::source_stamp(&p).is_ok_and(|s| s == stamp);
            later(move |u| {
                u.reasons.drawing = false;
                if still {
                    u.reasons.pics.insert(id, (stamp, pics));
                }
                if u.g().get_tab() == TAB {
                    u.reasons_show();
                }
            });
        });
    }

    /// The rows have the keyboard again.
    pub fn reasons_focus(&self) {
        let g = self.g();
        g.set_reason_focus(g.get_reason_focus() + 1);
    }

    pub fn reason_list(&mut self, list: usize) {
        if self.busy {
            return self.say(BUSY, true);
        }
        self.reasons.list = list % LISTS.len();
        self.reasons_read();
        self.reasons_to(0);
        self.reasons_focus();
    }

    pub fn reason_row(&mut self, row: usize) {
        if self.busy {
            return self.say(BUSY, true);
        }
        self.reasons_to(row);
        self.reasons_focus();
    }

    /// A key of the tab, or its button.
    pub fn reason_key(&mut self, k: &str) {
        if self.asking.is_some() {
            return;
        }
        if self.busy {
            return self.say(BUSY, true);
        }
        let t = &self.reasons;
        let (at, member) = (t.chosen, t.member);
        let last = t.rows.len().saturating_sub(1);
        let members = t.row().map_or(0, Vec::len);
        match k {
            "up" => self.reasons_to(at.saturating_sub(1)),
            "down" => self.reasons_to((at + 1).min(last)),
            "home" => self.reasons_to(0),
            "end" => self.reasons_to(last),
            "left" | "right" => {
                let to = if k == "left" {
                    member.saturating_sub(1)
                } else {
                    (member + 1).min(members.saturating_sub(1))
                };
                self.reasons.member = to;
                self.reasons_show();
            }
            "f" => return self.reason_list(self.reasons.list + 1),
            "g" => {
                let at = t.shown().map(|m| m.address.clone()).unwrap_or_default();
                if !at.is_empty() {
                    return self.go_part(&at);
                }
            }
            "e" => return self.reason_change(),
            "return" => return self.reason_return(),
            _ => return,
        }
        self.reasons_focus();
    }

    /// Return: confirm what the row named, or look at it a second time.
    fn reason_return(&mut self) {
        if self.g().get_reason_agent() {
            return;
        }
        if self.reasons.stale {
            self.reasons.stale = false;
            self.say(CHANGED, true);
            return self.reasons_show();
        }
        let Some(row) = self.reasons.row() else {
            return;
        };
        let stamp = match page::source_stamp(&self.p) {
            Ok(s) => s,
            Err(e) => return self.say(&e.0, true),
        };
        let drawn: Vec<_> = (row.iter()).map(|m| self.reasons.pics.get(&m.id)).collect();
        // The files are no longer those the pictures were drawn from.
        if drawn.iter().flatten().any(|d| d.0 != stamp) {
            self.reasons.pics.clear();
            self.say(DRAWING, false);
            return self.reasons_show();
        }
        if drawn.iter().any(Option::is_none) {
            return;
        }
        let ids: Vec<String> = row.iter().map(|m| m.id.clone()).collect();
        let Some(shown) = self.reasons.shown() else {
            return;
        };
        let (id, reason) = (shown.id.clone(), shown.reason.clone());
        let next = (self.reasons.rows.get(self.reasons.chosen + 1))
            .and_then(|r| r.first())
            .map(|m| m.id.clone());
        // Looked at again right before the record is written: the question who
        // is there may have stood for minutes.
        let still = move |p: &Project| {
            if page::source_stamp(p)? == stamp {
                Ok(())
            } else {
                Err(StudioError(DRAWING.to_owned()))
            }
        };
        let run: Edit = match shown.state {
            "to confirm" => Arc::new(move |p| {
                still(p)?;
                said(reasons::confirm_these(p, &ids, &reason, Via::Window)?)
            }),
            "confirmed" | "looked at a second time" => Arc::new(move |p| {
                still(p)?;
                said(reasons::look_again_at(p, &id, &reason, Via::Window)?)
            }),
            _ => return,
        };
        self.reasons.next = Some(next);
        if self.p.said_who() {
            self.edit(move |p| run(p));
        } else {
            let before = self.before();
            self.ask_who("a confirmation", Asking::new(run, before));
        }
    }

    fn reason_change(&mut self) {
        let Some(m) = self.reasons.shown() else {
            return;
        };
        let (id, reason) = (m.id.clone(), m.reason.clone());
        if self.p.said_who() {
            return self.change_dialog(id, reason);
        }
        let before = self.before();
        let mut asking = Asking::new(Arc::new(|_| Ok(Outcome::default())), before);
        asking.then = Some(Box::new(move |u| u.change_dialog(id, reason)));
        self.ask_who("a changed reason", asking);
    }

    /// T-30, with the reason in its box.
    fn change_dialog(&mut self, id: String, reason: String) {
        let [title, text, why, make, cancel] = CHANGE.map(str::to_owned);
        let d = Dialog {
            title,
            text,
            why,
            make,
            cancel,
        };
        let before = self.before();
        let mut asking = Asking::new(Arc::new(|_| Ok(Outcome::default())), before);
        asking.typed = Some(Box::new(move |typed| {
            Arc::new(move |p| said(reasons::change(p, &id, &typed, Via::Window)?))
        }));
        self.ask("the reason", d, asking);
        self.g().set_reason(reason.into());
    }
}

fn said(lines: Vec<String>) -> studio_engine::Result<Outcome> {
    Ok(Outcome {
        // A group's last sentence speaks for all its members.
        message: lines.last().cloned().unwrap_or_default(),
        ..Outcome::default()
    })
}
