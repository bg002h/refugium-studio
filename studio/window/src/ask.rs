//! The question asked before a write (SP-4.2), and Review's three lists. The
//! words and the rows are the engine's: this only shows them and passes back
//! what was answered.

use std::sync::Arc;

use serde_json::json;
use studio_engine::ops::Outcome;
use studio_engine::overrides::{self, Asked, Dialog, ReviewRow, Via};
use studio_engine::who::{self, How, Who};
use studio_engine::{Project, hand, reasons};

use crate::{Fresh, NeedRow, Ui, line, rows};

/// An edit, to be made again once it has its answer.
pub type Edit = Arc<dyn Fn(&Project) -> studio_engine::Result<Outcome> + Send + Sync>;

/// The screen and the part selected before an edit.
pub type Before = (String, Option<String>);

/// What the open dialog would write.
pub struct Asking {
    run: Edit,
    /// What it shows; `None` for "Put it back?".
    shown: Option<Asked>,
    before: Before,
    /// The edit made of what was typed, where the box holds more than a reason
    /// for `run`.
    pub typed: Option<Box<dyn FnOnce(String) -> Edit>>,
    /// What follows the question who is there, in place of `run`.
    pub then: Option<Then>,
}

type Then = Box<dyn FnOnce(&mut Ui)>;

impl Asking {
    pub fn new(run: Edit, before: Before) -> Asking {
        Asking {
            run,
            shown: None,
            before,
            typed: None,
            then: None,
        }
    }
}

impl Ui {
    /// Do an edit, show it in the app, and say what happened.
    pub fn edit(
        &mut self,
        f: impl Fn(&Project) -> studio_engine::Result<Outcome> + Send + Sync + 'static,
    ) {
        let before = self.before();
        self.prior = None;
        if self.busy || self.asking.is_some() {
            return;
        }
        self.run_edit(Arc::new(f), None, before, false);
    }

    /// What a cancelled edit goes back to: what was noted before the caller
    /// changed it, else what there is now.
    pub fn before(&self) -> Before {
        (self.prior.clone()).unwrap_or_else(|| (self.cur.clone(), self.selected.clone()))
    }

    fn edit_stopped(&mut self) {
        self.busy(false);
        self.goto = None;
        self.wish_sent = None;
        self.reasons.next = None;
        self.say(
            "Studio stopped during the edit. Check your project before trying again.",
            true,
        );
    }

    /// `given` is the reason typed and what it was typed for.
    fn run_edit(
        &mut self,
        f: Edit,
        given: Option<(String, Asked)>,
        before: Before,
        answered: bool,
    ) {
        self.acted();
        self.busy(true);
        let checking = given.as_ref().is_some_and(|(_, a)| a.promotion.is_some());
        let action = if checking {
            "Checking the drawings before putting this screen in the app"
        } else {
            "Working"
        };
        self.edit_clock = Some((std::time::Instant::now(), action));
        self.say(&format!("{action}…"), false);
        let reviewing = self.g().get_tab() == 3;
        self.job_or(Self::edit_stopped, move |p, c| {
            // A reason is for this one write: the next edit has none.
            let q = match &given {
                Some((reason, shown)) => p
                    .clone()
                    .with_override(reason.clone(), Via::Window)
                    .shown(shown.clone()),
                None => p.clone(),
            };
            q.take_asked();
            let r = f(&q);
            let asked = q.take_asked();
            let will = q.take_will();
            let fresh = r.is_ok().then(|| Fresh::read(p, c, reviewing));
            Box::new(move |u: &mut Ui| match r {
                Ok(o) => {
                    if answered {
                        eprintln!("dialog: made");
                    }
                    if let Some(fresh) = fresh {
                        u.edited(o, fresh, true);
                    }
                }
                Err(e) => {
                    u.busy(false);
                    // Nothing was made, so there is nothing to go to.
                    u.goto = None;
                    u.wish_sent = None;
                    match asked {
                        // Only what the dialog has not shown asks again.
                        // A reason is kept with who gave it, so who is
                        // there is asked first (the spec 2.3).
                        Some(a) if !u.p.said_who() => u.ask_who(
                            &a.label.clone(),
                            Asking {
                                shown: Some(a),
                                ..Asking::new(f, before)
                            },
                        ),
                        Some(a) if given.as_ref().is_none_or(|g| g.1 != a) => {
                            let d = overrides::warned_dialog_saying(
                                &a.findings,
                                &a.label,
                                will.as_deref(),
                            );
                            u.ask(
                                &a.label.clone(),
                                d,
                                Asking {
                                    shown: Some(a),
                                    ..Asking::new(f, before)
                                },
                            );
                        }
                        _ => {
                            if checking {
                                u.say(&format!("Nothing was changed. {}", e.0), true);
                            } else {
                                u.say(&e.0, true);
                            }
                            // A row of the Reasons tab is drawn again, and
                            // stays chosen: nothing was confirmed.
                            u.reasons.next = None;
                            u.reasons_again(false);
                        }
                    }
                }
            })
        });
    }

    /// The line at the top that says who is working (T-6).
    pub fn show_who(&self) {
        // An unknown author still gets the question when they press Return.
        self.g()
            .set_reason_agent(self.p.who().kind == who::Kind::Agent);
        let who = if self.p.said_who() {
            reasons::name_of(self.p.who())
        } else {
            "not said yet".into()
        };
        self.g().set_working(format!("Working here: {who}").into());
    }

    pub fn ask_who(&mut self, label: &str, asking: Asking) {
        let name = who::remembered(&self.person_file).unwrap_or_default();
        let g = self.g();
        g.set_who_title(who::TITLE.into());
        g.set_who_text(who::TEXT.into());
        g.set_who_box(who::BOX.into());
        g.set_who_remembered(name.into());
        g.set_who_name("".into());
        g.set_asking_who(true);
        self.open_dialog(&format!("who is there, before {label}"), asking);
    }

    /// An answer to "Who is working here?": it stands until Studio is closed,
    /// and the edit goes on.
    pub fn who_is(&mut self, person: bool, typed: &str) {
        let Some(name) = who::name(typed) else {
            return;
        };
        let Some(a) = self.asking.take() else {
            return;
        };
        self.g().set_asking(false);
        self.g().set_asking_who(false);
        self.p.answer_who(if person {
            Who::person(name.clone())
        } else {
            Who::agent(name.clone(), How::Said)
        });
        self.show_who();
        if person && let Err(e) = who::remember(&self.person_file, &name) {
            eprintln!("! {}", e.0);
        }
        self.reasons_focus();
        if let Some(then) = a.then {
            return then(self);
        }
        // Made again from the start: what a person gave a reason for before
        // may cover it (3.6), and if not, `Are you sure?` comes now.
        self.run_edit(a.run, None, a.before, false);
    }

    pub fn ask(&mut self, label: &str, d: Dialog, asking: Asking) {
        let g = self.g();
        g.set_ask_title(d.title.into());
        g.set_ask_text(d.text.into());
        g.set_ask_why(d.why.into());
        g.set_ask_make(d.make.into());
        g.set_ask_cancel(d.cancel.into());
        // No reason is there until it is typed for this one.
        g.set_reason("".into());
        self.open_dialog(label, asking);
    }

    fn open_dialog(&mut self, label: &str, asking: Asking) {
        let g = self.g();
        g.set_hint("".into());
        g.set_status("".into());
        g.set_bad(false);
        g.set_asking(true);
        eprintln!("dialog: open {label}");
        self.asking = Some(asking);
    }

    pub fn ask_made(&mut self) {
        // Not before who is there is known.
        if self.g().get_asking_who() {
            return;
        }
        let reason = self.g().get_reason().to_string();
        let Some(a) = self.asking.take() else {
            return;
        };
        self.g().set_asking(false);
        self.reasons_focus();
        if let Some(typed) = a.typed {
            return self.run_edit(typed(reason), None, a.before, true);
        }
        let given = a.shown.map(|s| (reason, s));
        self.run_edit(a.run, given, a.before, true);
    }

    /// Nothing is written; what the edit had moved goes back.
    pub fn ask_cancelled(&mut self) {
        let Some(a) = self.asking.take() else {
            return;
        };
        self.g().set_asking(false);
        self.g().set_asking_who(false);
        self.reasons.next = None;
        self.wish_sent = None;
        self.reasons_focus();
        eprintln!("dialog: cancelled");
        let (cur, selected) = a.before;
        self.cur = cur;
        self.selected = selected.clone();
        self.lists();
        // The boxes hold what was typed: the part is put up again.
        self.info = None;
        self.part(selected.clone());
        if let Some(s) = selected {
            self.send(&json!({"cmd": "select", "address": s}));
        }
    }

    pub fn keep(&mut self, path: String) {
        self.edit(move |p| hand::confirm(p, &path));
    }

    /// `core`: the line is about the wallet's core, so it is asked first.
    pub fn put_back(&mut self, path: String, core: bool) {
        if !core {
            return self.edit(move |p| hand::revert_path(p, &path));
        }
        if self.busy || self.asking.is_some() {
            return;
        }
        let d = overrides::put_back_dialog(&path);
        let label = format!("Put {path} back as it was");
        let before = self.before();
        self.ask(
            &label,
            d,
            Asking::new(Arc::new(move |p| hand::revert_path(p, &path)), before),
        );
    }

    /// Work Review out again, when it is what shows. The zone check takes a
    /// while, so it is not done on the window's thread.
    pub fn review(&mut self) {
        if self.g().get_tab() != 3 {
            return;
        }
        self.review_run += 1;
        let n = self.review_run;
        let handed = self.handed.clone();
        let checking = handed.clone();
        if handed.is_some() {
            self.g().set_export_text("Checking the hand-over…".into());
        }
        let root = self.p.root().to_path_buf();
        let failed = move |u: &mut Ui| {
            if u.review_run == n && u.p.root() == root {
                let text = "Studio could not finish the review. Open Review again.";
                if let Some(x) = checking
                    && u.handed.as_ref().is_some_and(|now| Arc::ptr_eq(now, &x))
                {
                    u.earlier_hand();
                }
                u.reviewed(&[]);
                u.g().set_needs(rows(vec![NeedRow {
                    text: text.into(),
                    ..Default::default()
                }]));
                u.say(text, true);
            }
        };
        self.job_or(failed, move |p, _| {
            let found = overrides::review(p);
            let current = handed.as_ref().is_some_and(|x| x.current(p));
            let of = p.root().to_path_buf();
            Box::new(move |u: &mut Ui| {
                // A late answer, or one about another project, is dropped.
                if u.review_run == n && u.p.root() == of {
                    u.reviewed(&found);
                    // A new export or an edit may have finished meanwhile.
                    if let Some(x) = handed
                        && u.handed.as_ref().is_some_and(|now| Arc::ptr_eq(now, &x))
                    {
                        if current {
                            u.ready_hand(x);
                        } else {
                            u.earlier_hand();
                        }
                    }
                }
            })
        });
    }

    pub fn reviewed(&mut self, found: &[ReviewRow]) {
        self.g().set_review_read(true);
        for r in found {
            eprintln!("review: {}: {}", r.group, r.text);
        }
        let lines = |group: &str| {
            rows(
                found
                    .iter()
                    .filter(|r| r.group == group)
                    .map(|r| line(&r.text, &r.address, &r.path))
                    .collect(),
            )
        };
        let needs = found
            .iter()
            .filter(|r| r.group == "Needs a decision")
            .map(|r| NeedRow {
                text: (&r.text).into(),
                path: (&r.path).into(),
                address: (&r.address).into(),
                keep: overrides::can_keep(r),
                back: overrides::can_put_back(r),
                core: overrides::in_the_core(r),
            })
            .collect();
        self.g().set_needs(rows(needs));
        self.g().set_overrides(lines("Reasons"));
        self.g().set_orders(lines("Core work orders"));
    }
}
