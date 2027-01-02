//! “Ask for this here” (the spec 5.2): the cards of a part and of a
//! screen, and Review's list. The rules and the words are the engine's.

use std::sync::Arc;

use studio_engine::overrides::Via;
use studio_engine::wishes::{self, Did, State};
use studio_engine::{Project, StudioError, page};

use crate::ask::{Asking, Edit};
use crate::{Ui, WishRow, rows, work};

/// The card was drawn from other files than are there now.
const MOVED: &str = "The project changed while this edit waited. Make it again.";

impl Ui {
    /// Put the wishes on the cards and in Review.
    pub fn show_wishes(&self) {
        let g = self.g();
        g.set_wishes_error(self.wishes.as_ref().err().map_or("", |e| e).into());
        let all: &[wishes::Row] = self.wishes.as_deref().unwrap_or_default();
        let row = |r: &wishes::Row, text: String| {
            let w = &r.wish;
            WishRow {
                id: (&w.id).into(),
                text: text.into(),
                open: w.state == State::Open,
                address: if r.gone { "" } else { &w.address }.into(),
                screen: (&w.screen).into(),
            }
        };
        let card = |r: &wishes::Row| {
            let w = &r.wish;
            row(r, format!("{}  {}  {}", w.id, w.state.word(), w.text))
        };
        g.set_part_wishes(rows(
            all.iter()
                .filter(|r| self.selected.as_deref() == Some(r.wish.address.as_str()))
                .map(card)
                .collect(),
        ));
        let screen = self.screens.iter().find(|s| s.id == self.cur);
        g.set_screen_wishes(rows(
            all.iter()
                .filter(|r| {
                    screen.is_some_and(|s| r.wish.screen == s.id && r.wish.address == s.address)
                })
                .map(card)
                .collect(),
        ));
        g.set_screen_wish_funds(self.wish_funds.contains(&self.cur));
        g.set_review_wishes(rows(all.iter().map(|r| row(r, r.line())).collect()));
    }

    /// Ask for what stands in the box of the part, or of the whole screen.
    pub fn ask_wish(&mut self, whole: bool) {
        let typed = self.wish_box(whole);
        let (target, on) = if whole {
            (self.cur.clone(), None)
        } else {
            if self.selected.is_none() {
                return;
            }
            // The part the card shows: the one just chosen may still be read.
            (self.wished_part.clone(), Some(self.cur.clone()))
        };
        self.write_wish(whole, Some(whole), None, move |p| {
            wishes::ask(p, &target, on.as_deref(), &typed, Via::Window)
        });
    }

    /// Other words for the wish `id`: those in the card's box.
    pub fn change_wish(&mut self, whole: bool, id: String) {
        let typed = self.wish_box(whole);
        if typed.trim().is_empty() {
            self.say(
                "Type the new request in the box above, then choose “Change it”.",
                true,
            );
            return;
        }
        let seen = self.wish_seen(&id);
        self.write_wish(whole, Some(whole), seen, move |p| {
            wishes::mark(p, &id, Did::Changed, Some(&typed), Via::Window)
        });
    }

    /// It is done, take it back, or ask again.
    pub fn mark_wish(&mut self, id: String, what: i32) {
        let did = [Did::Done, Did::Withdrawn, Did::Opened][what as usize % 3];
        let whole = self.g().get_tab() == 2;
        let seen = self.wish_seen(&id);
        self.write_wish(whole, None, seen, move |p| {
            wishes::mark(p, &id, did, None, Via::Window)
        });
    }

    /// The wish `id` as the cards show it.
    fn wish_seen(&self, id: &str) -> Option<wishes::Wish> {
        let all = self.wishes.as_deref().unwrap_or_default();
        all.iter().find(|r| r.wish.id == id).map(|r| r.wish.clone())
    }

    fn wish_box(&self, whole: bool) -> String {
        if whole {
            self.g().get_screen_wish_words()
        } else {
            self.g().get_wish_words()
        }
        .to_string()
    }

    /// Write for the card that shows: only when the files are still those it
    /// was drawn from, and the wish `seen` is still as it stands there. `clear`:
    /// the box to empty once it is written.
    fn write_wish(
        &mut self,
        whole: bool,
        clear: Option<bool>,
        seen: Option<wishes::Wish>,
        f: impl Fn(&Project) -> studio_engine::Result<studio_engine::ops::Outcome>
        + Send
        + Sync
        + 'static,
    ) {
        if self.busy || self.asking.is_some() {
            return;
        }
        let stamp = if whole {
            self.screen_stamp.clone()
        } else {
            self.part_stamp.clone()
        };
        // Every step of a wish is in its log.
        let as_shown = move |p: &Project| {
            page::source_stamp(p).is_ok_and(|s| s == stamp)
                && seen.as_ref().is_none_or(|w| {
                    let now = wishes::read(p);
                    now.iter().any(|x| x.id == w.id && x.log == w.log)
                })
        };
        if !as_shown(&self.p) {
            self.say(MOVED, true);
            self.lists();
            self.part(self.selected.clone());
            return;
        }
        // Looked at again right before the write: the question who is there may
        // have stood for minutes.
        let run: Edit = Arc::new(move |p: &Project| {
            if !as_shown(p) {
                return Err(StudioError(MOVED.to_owned()));
            }
            f(p)
        });
        self.wish_sent = clear;
        if self.p.said_who() {
            self.edit(move |p| run(p));
        } else {
            let before = self.before();
            self.ask_who("Ask for this here", Asking::new(run, before));
        }
    }

    /// Show what a wish is about: the whole screen, or its part.
    pub fn go_wish(&mut self, address: &str, screen: &str) {
        let whole = |s: &studio_engine::screens::Screen| s.id == screen && s.address == address;
        if self.screens.iter().any(whole) {
            self.g().set_tab(2);
            self.jump(screen);
            return;
        }
        let a = address.to_owned();
        let (screens, on) = (self.screens.clone(), screen.to_owned());
        self.job(move |p, c| {
            let r = c
                .tree(p)
                .and_then(|t| work::screen_of(t, &screens, &on, &a));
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
}
