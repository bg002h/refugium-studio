//! The question asked before a write (SP-4.2), and Review's three lists. The
//! words and the rows are the engine's: this only shows them and passes back
//! what was answered.

use std::sync::Arc;

use serde_json::json;
use studio_engine::ops::Outcome;
use studio_engine::overrides::{self, Asked, Dialog, ReviewRow, Via};
use studio_engine::{Project, hand};

use crate::{Fresh, NeedRow, Ui, line, rows};

/// An edit, to be made again once it has its answer.
type Edit = Arc<dyn Fn(&Project) -> studio_engine::Result<Outcome> + Send + Sync>;

/// The screen and the part selected before an edit.
pub type Before = (String, Option<String>);

/// What the open dialog would write.
pub struct Asking {
    run: Edit,
    /// What it shows; `None` for "Put it back?".
    shown: Option<Asked>,
    before: Before,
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
        self.say("Working…", false);
        let reviewing = self.g().get_tab() == 3;
        self.job(move |p, c| {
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
                    match asked {
                        // Only what the dialog has not shown asks again.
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
                                    run: f,
                                    shown: Some(a),
                                    before,
                                },
                            );
                        }
                        _ => u.say(&e.0, true),
                    }
                }
            })
        });
    }

    fn ask(&mut self, label: &str, d: Dialog, asking: Asking) {
        let g = self.g();
        g.set_hint("".into());
        g.set_status("".into());
        g.set_bad(false);
        g.set_ask_title(d.title.into());
        g.set_ask_text(d.text.into());
        g.set_ask_why(d.why.into());
        g.set_ask_make(d.make.into());
        g.set_ask_cancel(d.cancel.into());
        // No reason is there until it is typed for this one.
        g.set_reason("".into());
        g.set_asking(true);
        eprintln!("dialog: open {label}");
        self.asking = Some(asking);
    }

    pub fn ask_made(&mut self) {
        let reason = self.g().get_reason().to_string();
        let Some(a) = self.asking.take() else {
            return;
        };
        self.g().set_asking(false);
        let given = a.shown.map(|s| (reason, s));
        self.run_edit(a.run, given, a.before, true);
    }

    /// Nothing is written; what the edit had moved goes back.
    pub fn ask_cancelled(&mut self) {
        let Some(a) = self.asking.take() else {
            return;
        };
        self.g().set_asking(false);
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
            Asking {
                run: Arc::new(move |p| hand::revert_path(p, &path)),
                shown: None,
                before,
            },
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
        self.job(move |p, _| {
            let found = overrides::review(p);
            let of = p.root().to_path_buf();
            Box::new(move |u: &mut Ui| {
                // A late answer, or one about another project, is dropped.
                if u.review_run == n && u.p.root() == of {
                    u.reviewed(&found);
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
        self.g().set_overrides(lines("Overrides"));
        self.g().set_orders(lines("Core work orders"));
    }
}
