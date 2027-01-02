//! Reasons: who wrote each, who confirmed it, who looked again (the spec 3).

use crate::overrides::{self, Record};
use crate::project::STUDIO_DIR;
use crate::who::{How, Kind, Who};
use crate::{Project, Result, StudioError, err, journal, made};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The kinds of change whose identical reasons are confirmed together (3.8).
/// A kind that is not here is confirmed one at a time.
const GROUPED: [&str; 5] = ["warning-look", "route", "router", "bridge", "glue"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    Given,
    Changed,
    Confirmed,
    LookedAgain,
}

/// One entry of a reason's log; the fields are written in this order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub what: What,
    pub kind: Kind,
    pub name: String,
    pub how: How,
    pub via: String,
    pub at: String,
    pub reason: String,
    /// How many other reasons the same key press or command confirmed.
    pub with: u64,
    /// Read from a record that has no log.
    #[serde(skip)]
    old: bool,
}

impl Entry {
    pub(crate) fn new(what: What, who: &Who, via: &str, at: &str, reason: &str) -> Entry {
        Entry {
            what,
            kind: who.kind,
            name: who.name.clone(),
            how: who.how,
            via: via.into(),
            at: at.into(),
            reason: reason.into(),
            with: 0,
            old: false,
        }
    }

    pub(crate) fn writes(&self) -> bool {
        matches!(self.what, What::Given | What::Changed)
    }

    /// T-7.
    pub(crate) fn who(&self) -> String {
        match self.kind {
            Kind::Person => one(&self.name),
            Kind::Agent if self.name.is_empty() => "an agent, no name given".into(),
            Kind::Agent => format!("{} (agent)", one(&self.name)),
            Kind::Unknown if self.old => {
                "not known (from before Studio asked), counts as an agent".into()
            }
            Kind::Unknown => "not known, counts as an agent".into(),
        }
    }

    /// T-16.
    pub(crate) fn line(&self) -> String {
        let (who, at) = (self.who(), one(&self.at));
        let wrote = |verb: &str| {
            let place = if self.via == "window" {
                "in the window"
            } else {
                "on the command line"
            };
            format!("{verb} by {who}, {place}, {at}: “{}”", one(&self.reason))
        };
        match self.what {
            What::Given => wrote("Written"),
            What::Changed => wrote("Changed"),
            What::Confirmed if self.with > 0 => format!(
                "Confirmed by {who}, {at}, together with {} others with the same words",
                self.with
            ),
            What::Confirmed => format!("Confirmed by {who}, {at}"),
            What::LookedAgain => format!("Looked at a second time by {who}, {at}"),
        }
    }
}

fn one(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The log of a record as it is read: one from before has its one entry, and a
/// reason written by hand is one more.
fn log_of(r: &Record) -> Vec<Entry> {
    let mut log = r.log.clone();
    if log.is_empty() {
        let mut first = Entry::new(What::Given, &Who::default(), &r.via, &r.at, &r.reason);
        first.old = true;
        log.push(first);
    }
    let newest = log.iter().rev().find(|e| e.writes());
    if newest.is_none_or(|e| e.reason != r.reason) {
        let at = log.last().map_or(r.at.clone(), |e| e.at.clone());
        log.push(Entry::new(
            What::Changed,
            &Who::default(),
            "cli",
            &at,
            &r.reason,
        ));
    }
    log
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    ToConfirm,
    Confirmed,
    LookedAgain,
    ByAPerson,
}

impl State {
    /// T-15.
    pub fn words(self) -> &'static str {
        match self {
            State::ToConfirm => "to confirm",
            State::Confirmed => "confirmed",
            State::LookedAgain => "looked at a second time",
            State::ByAPerson => "by a person",
        }
    }
}

/// The entry that confirmed a reason an agent wrote: the first confirmation or
/// change by a person after the agent's last words.
fn confirmed_at(log: &[Entry]) -> Option<usize> {
    let agent = log
        .iter()
        .rposition(|e| e.writes() && e.kind != Kind::Person)?;
    log.iter()
        .enumerate()
        .skip(agent + 1)
        .find(|(_, e)| e.kind == Kind::Person && matches!(e.what, What::Confirmed | What::Changed))
        .map(|(n, _)| n)
}

fn state_of(log: &[Entry]) -> State {
    if !log.iter().any(|e| e.writes() && e.kind != Kind::Person) {
        return State::ByAPerson;
    }
    match confirmed_at(log) {
        None => State::ToConfirm,
        Some(n) if log[n + 1..].iter().any(|e| e.what == What::LookedAgain) => State::LookedAgain,
        Some(_) => State::Confirmed,
    }
}

/// Who wrote a reason, so that no line of one an agent wrote is without the
/// agent (2.4).
fn wrote(log: &[Entry]) -> String {
    let writers: Vec<&Entry> = log.iter().filter(|e| e.writes()).collect();
    let Some((first, rest)) = writers.split_first() else {
        return String::new();
    };
    let mut s = first.who();
    let Some((last, between)) = rest.split_last() else {
        return s;
    };
    if first.kind == Kind::Person
        && last.kind == Kind::Person
        && let Some(agent) = between.iter().rev().find(|e| e.kind != Kind::Person)
    {
        s += &format!(", changed by {}", agent.who());
    }
    s + &format!(", changed by {}", last.who())
}

/// The records of one action, and the log it is shown with.
pub(crate) struct Action<'a> {
    pub records: Vec<&'a Record>,
    log: Vec<Entry>,
    /// The record whose log is shown.
    shown: &'a Record,
}

impl<'a> Action<'a> {
    fn id(&self) -> &str {
        match self.records[0] {
            r if r.act.is_empty() => &r.id,
            r => &r.act,
        }
    }

    fn state(&self) -> State {
        state_of(&self.log)
    }

    pub(crate) fn is(&self, id: &str) -> bool {
        self.id() == id || self.records.iter().any(|r| r.id == id)
    }

    fn edit(&self) -> String {
        one(&self.records[0].edit)
    }

    fn reason(&self) -> String {
        one(&self.shown.reason)
    }

    pub(crate) fn address(&self) -> &str {
        (self.records.iter())
            .map(|r| r.address.as_str())
            .find(|a| !a.is_empty())
            .unwrap_or("")
    }

    /// Newest first.
    fn order(&self) -> u64 {
        overrides::number(self.id())
    }

    /// What must be the same in two reasons confirmed together (3.8).
    fn group(&self) -> Option<(String, BTreeSet<&str>)> {
        if self.state() != State::ToConfirm || self.alone().is_some() {
            return None;
        }
        let kinds = self.records.iter().map(|r| r.kind.as_str()).collect();
        Some((self.reason(), kinds))
    }

    /// The kind that makes this one be confirmed by itself.
    fn alone(&self) -> Option<&str> {
        (self.records.iter())
            .find(|r| r.unseen || !GROUPED.contains(&r.kind.as_str()))
            .map(|r| r.kind.as_str())
    }
}

/// One action for the records of one `act`; records from before by the same
/// edit, reason, way and time.
pub(crate) fn actions(records: &[Record]) -> Vec<Action<'_>> {
    let mut all: Vec<Vec<&Record>> = vec![];
    for r in records {
        let same = |a: &&mut Vec<&Record>| {
            let f = a[0];
            if r.act.is_empty() {
                f.act.is_empty()
                    && (&f.edit, &f.reason, &f.via, &f.at) == (&r.edit, &r.reason, &r.via, &r.at)
            } else {
                f.act == r.act
            }
        };
        match all.iter_mut().find(same) {
            Some(a) => a.push(r),
            None => all.push(vec![r]),
        }
    }
    all.into_iter()
        .map(|records| {
            let logs: Vec<Vec<Entry>> = records.iter().map(|r| log_of(r)).collect();
            // Logs that differ: one record still to confirm decides.
            let n = (logs.iter())
                .position(|l| state_of(l) == State::ToConfirm)
                .unwrap_or(0);
            Action {
                shown: records[n],
                log: logs[n].clone(),
                records,
            }
        })
        .collect()
}

/// The records a reason given before may be taken from for a later change of
/// the same part (3.6): an agent's change only while they are to confirm.
pub(crate) fn standing(records: Vec<Record>, who: &Who) -> Vec<Record> {
    if who.kind == Kind::Person {
        return records;
    }
    let waiting: BTreeSet<&str> = actions(&records)
        .iter()
        .filter(|a| a.state() == State::ToConfirm)
        .flat_map(|a| a.records.iter().map(|r| r.id.as_str()))
        .collect();
    (records.iter())
        .filter(|r| waiting.contains(r.id.as_str()))
        .cloned()
        .collect()
}

/// Who gave the reason of an edit just made.
#[derive(Debug, Serialize)]
pub struct By {
    pub kind: Kind,
    pub name: String,
    pub to_confirm: bool,
}

pub fn by(who: &Who) -> By {
    By {
        kind: who.kind,
        name: who.name.clone(),
        to_confirm: who.kind != Kind::Person,
    }
}

/// T-7.
pub fn name_of(who: &Who) -> String {
    Entry::new(What::Given, who, "", "", "").who()
}

/// T-8.
pub fn written_by(who: &Who) -> String {
    let name = name_of(who);
    if who.kind == Kind::Person {
        format!("Written by: {name}.")
    } else {
        format!(
            "Written by: {name}. A person has to confirm this reason before the design can be handed over."
        )
    }
}

/// T-13.
fn count(all: &[Action]) -> String {
    let states: Vec<State> = all.iter().map(Action::state).collect();
    let of = |s: State| states.iter().filter(|&&x| x == s).count();
    let (a, c) = (of(State::ToConfirm), of(State::Confirmed));
    let b = c + of(State::LookedAgain);
    format!(
        "Reasons by an agent: {}. To confirm: {a}. Confirmed: {b}, of these not looked at a second time: {c}.",
        a + b
    )
}

#[derive(Debug, Serialize)]
pub struct FileOf {
    pub path: String,
    pub kind: String,
}

/// One action of `reasons`.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub id: String,
    pub state: &'static str,
    pub edit: String,
    pub reason: String,
    pub address: String,
    pub records: Vec<FileOf>,
    /// The other members of its group.
    pub same: Vec<String>,
    pub log: Vec<Entry>,
}

impl Listed {
    /// Its log, each entry a line (T-16), oldest first.
    pub fn log_lines(&self) -> Vec<String> {
        self.log.iter().map(Entry::line).collect()
    }
}

/// T-13 for the project; nothing where it keeps no record.
pub fn count_line(p: &Project) -> Option<String> {
    let records = overrides::records(p);
    (!records.is_empty()).then(|| count(&actions(&records)))
}

#[derive(Debug)]
pub struct List {
    pub rows: Vec<Listed>,
    /// T-13.
    pub count: String,
    /// `to-confirm` says which rows are confirmed together (T-90).
    grouped: bool,
}

impl List {
    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.rows.is_empty() {
            s += "None.\n";
        }
        for r in &self.rows {
            s += &format!("{}  {}\n    {}: {}\n", r.id, r.state, r.edit, r.reason);
            for e in &r.log {
                s += &format!("    {}\n", e.line());
            }
            for f in &r.records {
                s += &format!(
                    "    In: {} ({})\n",
                    one(&f.path),
                    overrides::phrase(&f.kind)
                );
            }
            if self.grouped && !r.same.is_empty() {
                s += &format!(
                    "    The same words on the same kind of change, confirmed together with --same: {}\n",
                    r.same.join(", ")
                );
            }
        }
        s + &self.count
    }
}

/// `reasons [LIST]`.
pub fn list(p: &Project, which: &str) -> Result<List> {
    let keep: fn(State) -> bool = match which {
        "all" => |s| s != State::ByAPerson,
        "to-confirm" => |s| s == State::ToConfirm,
        "confirmed" => |s| matches!(s, State::Confirmed | State::LookedAgain),
        "not-looked-at-again" => |s| s == State::Confirmed,
        "everyone" => |_| true,
        x => {
            return err(format!(
                "There is no list “{x}”. Choose all, to-confirm, confirmed, not-looked-at-again or everyone."
            ));
        }
    };
    overrides::readable(p)?;
    // Read once, with no lock: caught in the middle of an edit writing it, the
    // list is an error, never an empty list.
    let records: Vec<Record> = match std::fs::read(p.path(&overrides::path())) {
        Ok(b) => serde_json::from_slice(&b)
            .map_err(|e| StudioError(format!("The list of reasons could not be read: {e}")))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.into()),
    };
    let mut all = actions(&records);
    all.sort_by_key(|a| std::cmp::Reverse(a.order()));
    let rows = all
        .iter()
        .filter(|a| keep(a.state()))
        .map(|a| {
            let group = a.group();
            let same = all
                .iter()
                .filter(|o| group.is_some() && o.id() != a.id() && o.group() == group)
                .map(|o| o.id().to_owned())
                .collect();
            Listed {
                id: a.id().to_owned(),
                state: a.state().words(),
                edit: a.edit(),
                reason: a.reason(),
                address: a.address().to_owned(),
                records: (a.records.iter())
                    .map(|r| FileOf {
                        path: r.path.clone(),
                        kind: r.kind.clone(),
                    })
                    .collect(),
                same,
                log: a.log.clone(),
            }
        })
        .collect();
    Ok(List {
        rows,
        count: count(&all),
        grouped: which == "to-confirm",
    })
}

/// The lines of `overrides` (D-11), one for each record.
pub fn override_lines(records: &[Record]) -> Vec<String> {
    let all = actions(records);
    records
        .iter()
        .filter_map(|r| {
            let a = all
                .iter()
                .find(|a| a.records.iter().any(|o| o.id == r.id))?;
            Some(format!(
                "{} — {}: {} [{}; {}]",
                one(&r.edit),
                overrides::phrase(&r.kind),
                one(&r.reason),
                wrote(&a.log),
                a.state().words()
            ))
        })
        .collect()
}

/// The records as the build report and the exports list them (D-10): one entry
/// for one action, with its files and then its log under it.
pub(crate) fn report_list(records: &[Record]) -> String {
    if records.is_empty() {
        return "None.\n".into();
    }
    actions(records)
        .iter()
        .map(|a| {
            let r = a.records[0];
            let (edit, reason) = (a.edit(), a.reason());
            let how = format!(
                "{}, {}, {}; {}",
                wrote(&a.log),
                one(&r.via),
                one(&r.at),
                a.state().words()
            );
            let mut s = if let [r] = a.records[..] {
                let (what, path) = (overrides::phrase(&r.kind), one(&r.path));
                format!("- {edit} — {what} ({path}): {reason} [{how}]\n")
            } else {
                let mut s = format!("- {edit}: {reason} [{how}]\n");
                for r in &a.records {
                    s += &format!("  - {} ({})\n", overrides::phrase(&r.kind), one(&r.path));
                }
                s
            };
            for e in &a.log {
                s += &format!("  {}\n", e.line());
            }
            s
        })
        .collect()
}

/// Make one change to the records, as one Undo step. `change` gives the step's
/// label and the lines to say.
fn write(
    p: &Project,
    change: impl FnOnce(&mut Vec<Record>) -> Result<(String, Vec<String>)>,
) -> Result<Vec<String>> {
    p.clear_refusal();
    p.writable()?;
    let _l = journal::lock(p)?;
    overrides::readable(p)?;
    let was = std::fs::read(p.path(&overrides::path())).ok();
    let mut records = overrides::records(p);
    let (label, said) = change(&mut records)?;
    let now = crate::ops::list_bytes(&records)?;
    let rel = overrides::path();
    let mut files = journal::Files::new();
    files.insert(rel.clone(), (was.clone(), now.clone()));
    let beside = format!("{STUDIO_DIR}/undo/reasons.new");
    journal::no_links(p, [rel.as_str(), beside.as_str()])?;
    let kept = journal::place(p, &rel, &beside, now.as_deref()).and_then(|()| {
        journal::record(
            p,
            &label,
            &files,
            &made::Delta::default(),
            Default::default(),
        )
    });
    // A full disk: no reason is lost, and none is changed without its Undo.
    if let Err(e) = kept {
        journal::place(p, &rel, &beside, was.as_deref())?;
        return Err(e);
    }
    Ok(said)
}

/// Put `log` on every record of an action, after `entry`.
fn add(records: &mut [Record], action: &str, ids: &[String], log: &[Entry], entry: Entry) {
    let mut log = log.to_vec();
    log.push(entry);
    let reason = (log.iter().rev().find(|e| e.writes())).map(|e| e.reason.clone());
    for r in records.iter_mut().filter(|r| ids.contains(&r.id)) {
        r.act = action.to_owned();
        r.log.clone_from(&log);
        if let Some(why) = &reason {
            r.reason.clone_from(why);
        }
    }
}

/// An action, taken out of the records so that they can be changed.
struct Taken {
    id: String,
    records: Vec<String>,
    log: Vec<Entry>,
    edit: String,
}

fn taken(a: &Action) -> Taken {
    Taken {
        id: a.id().to_owned(),
        records: a.records.iter().map(|r| r.id.clone()).collect(),
        log: a.log.clone(),
        edit: a.edit(),
    }
}

fn find<'a, 'b>(all: &'b [Action<'a>], id: &str) -> Result<&'b Action<'a>> {
    match all.iter().find(|a| a.is(id)) {
        Some(a) => Ok(a),
        None => err(format!("There is no reason {id}. Nothing was changed.")),
    }
}

/// Only a person confirms, or looks a second time (T-22).
fn person(p: &Project) -> Result<()> {
    if p.who().kind != Kind::Person {
        return err(
            "Only a person can confirm a reason or look at it a second time. Nothing was changed. A person at a terminal adds: --person \"NAME\"",
        );
    }
    Ok(())
}

fn by_a_person(id: &str, a: &Action) -> StudioError {
    StudioError(format!(
        "{id} was written by a person, {}. There is nothing to confirm.",
        wrote(&a.log)
    ))
}

/// `confirm-reason ID [--same]`, by the person the project is opened by.
pub fn confirm(p: &Project, id: &str, same: bool, via: overrides::Via) -> Result<Vec<String>> {
    write(p, |records| {
        let (members, with) = {
            let mut all = actions(records);
            all.sort_by_key(|a| std::cmp::Reverse(a.order()));
            let a = find(&all, id)?;
            person(p)?;
            match a.state() {
                State::ByAPerson => return Err(by_a_person(id, a)),
                State::ToConfirm => {}
                State::Confirmed | State::LookedAgain => {
                    let who = confirmed_at(&a.log).map(|n| a.log[n].who());
                    return err(format!(
                        "{id} is confirmed already, by {}. Nothing was changed. To look at it a second time, run: {} look-again {id} --person \"NAME\"",
                        who.unwrap_or_default(),
                        p.command()
                    ));
                }
            }
            let group = a.group();
            if same && let Some(kind) = a.alone() {
                return err(format!(
                    "Reasons that change {} are confirmed one at a time. Nothing was changed. Run it again without --same.",
                    overrides::phrase(kind)
                ));
            }
            let members: Vec<Taken> = all
                .iter()
                .filter(|o| o.id() == a.id() || same && group.is_some() && o.group() == group)
                .map(taken)
                .collect();
            let with = members.len() as u64 - 1;
            (members, with)
        };
        Ok(confirmed(p, records, &members, with, via))
    })
}

const CHANGED: &str =
    "The reasons in this row changed. Nothing was confirmed. Look at the row again.";

/// Confirm exactly the reasons a row named (3.8): those of `ids`, each still to
/// confirm with the words `reason`, and for more than one, still the whole
/// group.
pub fn confirm_these(
    p: &Project,
    ids: &[String],
    reason: &str,
    via: overrides::Via,
) -> Result<Vec<String>> {
    write(p, |records| {
        let members = {
            let all = actions(records);
            person(p)?;
            let Some(first) = ids.first().and_then(|id| all.iter().find(|a| a.is(id))) else {
                return err(CHANGED);
            };
            let group = first.group();
            let named: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
            let members: Vec<&Action> = all.iter().filter(|a| named.contains(a.id())).collect();
            let as_named = members.len() == named.len()
                && (members.iter()).all(|a| a.state() == State::ToConfirm && a.reason() == reason)
                && (named.len() == 1
                    || group.is_some()
                        && all.iter().filter(|a| a.group() == group).count() == named.len()
                        && members.iter().all(|a| a.group() == group));
            if !as_named {
                return err(CHANGED);
            }
            members.into_iter().map(taken).collect::<Vec<_>>()
        };
        let with = members.len() as u64 - 1;
        Ok(confirmed(p, records, &members, with, via))
    })
}

fn confirmed(
    p: &Project,
    records: &mut [Record],
    members: &[Taken],
    with: u64,
    via: overrides::Via,
) -> (String, Vec<String>) {
    let at = overrides::now_utc();
    let mut said = vec![];
    for m in members {
        let mut entry = Entry::new(What::Confirmed, p.who(), via.name(), &at, "");
        entry.with = with;
        add(records, &m.id, &m.records, &m.log, entry);
        said.push(format!("Confirmed: {}.", m.edit));
    }
    let label = match members {
        [m] => format!("Confirmed: {}", m.edit),
        all => {
            said.push(format!(
                "Confirmed {} reasons with the same words.",
                all.len()
            ));
            format!("Confirmed {} reasons", all.len())
        }
    };
    (label, said)
}

/// `look-again ID`: a second look, by a person.
pub fn look_again(p: &Project, id: &str, via: overrides::Via) -> Result<Vec<String>> {
    second_look(p, id, None, via)
}

/// A second look at the words `reason`, which a row showed.
pub fn look_again_at(
    p: &Project,
    id: &str,
    reason: &str,
    via: overrides::Via,
) -> Result<Vec<String>> {
    second_look(p, id, Some(reason), via)
}

fn second_look(
    p: &Project,
    id: &str,
    shown: Option<&str>,
    via: overrides::Via,
) -> Result<Vec<String>> {
    write(p, |records| {
        let m = {
            let all = actions(records);
            let a = find(&all, id)?;
            person(p)?;
            match a.state() {
                State::ByAPerson => return Err(by_a_person(id, a)),
                State::ToConfirm => {
                    return err(format!(
                        "{id} is not confirmed yet. Nothing was changed. Confirm it first."
                    ));
                }
                State::Confirmed | State::LookedAgain => {
                    if shown.is_some_and(|s| s != a.reason()) {
                        return err(CHANGED);
                    }
                    taken(a)
                }
            }
        };
        let at = overrides::now_utc();
        let entry = Entry::new(What::LookedAgain, p.who(), via.name(), &at, "");
        add(records, &m.id, &m.records, &m.log, entry);
        let label = format!("Looked at a second time: {}", m.edit);
        Ok((label.clone(), vec![format!("{label}.")]))
    })
}

/// `change-reason ID --override WHY`, by anyone.
pub fn change(p: &Project, id: &str, why: &str, via: overrides::Via) -> Result<Vec<String>> {
    write(p, |records| {
        let (m, why) = {
            let all = actions(records);
            let a = find(&all, id)?;
            let why = overrides::a_reason(p, why)?;
            if why == a.reason() {
                return err("That is the reason already. Nothing was changed.");
            }
            (taken(a), why)
        };
        let at = overrides::now_utc();
        let entry = Entry::new(What::Changed, p.who(), via.name(), &at, &why);
        add(records, &m.id, &m.records, &m.log, entry);
        let label = format!("Changed the reason of: {}", m.edit);
        Ok((label.clone(), vec![format!("{label}.")]))
    })
}
