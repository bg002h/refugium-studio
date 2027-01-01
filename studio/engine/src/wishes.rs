//! “Ask for this here” (the spec 5): words about one part or one screen,
//! for something Studio cannot do. `.studio/wishes.json`, committed with every
//! version. A wish only asks: it stops nothing, and nothing is ever deleted.

use serde::{Deserialize, Serialize};

use crate::ops::Outcome;
use crate::overrides::{self, Via};
use crate::project::STUDIO_DIR;
use crate::screens::{self, Screen};
use crate::slint_tree::Tree;
use crate::who::{How, Kind, Who};
use crate::{Project, Result, err, journal, made, ops, secrets};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Open,
    Done,
    Withdrawn,
}

impl State {
    /// T-44.
    pub fn word(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Done => "done",
            State::Withdrawn => "taken back",
        }
    }
}

/// What was done with a wish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Did {
    Asked,
    Changed,
    Done,
    Withdrawn,
    Opened,
}

/// One entry of a wish's log; the fields are written in this order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub what: Did,
    pub kind: Kind,
    pub name: String,
    pub how: How,
    pub via: String,
    pub at: String,
    /// The words as they were then.
    pub text: String,
    pub with: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wish {
    pub id: String,
    /// Where the part is; empty when it is gone.
    pub address: String,
    /// The screen that was on show.
    pub screen: String,
    /// That screen was deleted: a new one with its name is another screen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub screen_gone: bool,
    /// The part's name when it was asked.
    pub part: String,
    pub text: String,
    pub state: State,
    pub log: Vec<Step>,
    /// The screen's name, when it was asked about the whole screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
}

/// A wish as it is shown.
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    #[serde(flatten)]
    pub wish: Wish,
    /// The part shows on a funds screen.
    pub funds: bool,
    /// The screen's title; its id when the screen is gone.
    #[serde(skip)]
    pub title: String,
    /// The part is no longer there.
    #[serde(skip)]
    pub gone: bool,
    /// The wish is for the whole screen.
    #[serde(skip)]
    pub whole: bool,
}

impl Row {
    /// `<screen>, <part>: <text>`; a whole screen's wish names no part.
    pub fn about(&self) -> String {
        let w = &self.wish;
        let screen = if self.title.is_empty() {
            String::new()
        } else if self.whole {
            return format!("{}: {}", self.title, w.text);
        } else {
            format!("{}, ", self.title)
        };
        format!("{screen}{}: {}", w.part, w.text)
    }

    /// T-49.
    pub fn gone_line(&self) -> Option<String> {
        // A whole screen that is gone: its name stands in the place of the
        // part.
        let w = &self.wish;
        let part = w.named.as_ref().unwrap_or(&w.part);
        (self.gone).then(|| format!("The part is no longer there: {part}."))
    }

    /// The line of `wishes`.
    pub fn line(&self) -> String {
        let w = &self.wish;
        let mut line = format!("{}  {}  {}", w.id, w.state.word(), self.about());
        if self.funds {
            line += &format!(" ({})", crate::export::FUNDS);
        }
        if let Some(gone) = self.gone_line() {
            line += &format!(" {gone}");
        }
        line
    }
}

pub fn path() -> String {
    format!("{STUDIO_DIR}/wishes.json")
}

/// The wishes. A file that cannot be read gives none here: every command that
/// shows or changes them asks `overrides::readable` first.
pub fn read(p: &Project) -> Vec<Wish> {
    std::fs::read(p.path(&path()))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Whether the part at `address` shows on a funds screen. A part that cannot be
/// found is taken to.
pub fn on_funds(t: &Tree, all: &[Screen], address: &str) -> bool {
    let Ok(e) = t.find(address) else {
        return true;
    };
    let (on, every) = screens::shown_on(t, all, e);
    every || on.iter().any(|s| s.funds != Some(false))
}

/// The first screen of the list that shows the element `e`.
fn first_showing<'a>(t: &Tree, all: &'a [Screen], e: usize) -> Option<&'a Screen> {
    let (on, every) = screens::shown_on(t, all, e);
    (all.iter()).find(|s| every || on.iter().any(|x| x.id == s.id))
}

/// Every wish, the open ones first.
pub fn list(p: &Project) -> Result<Vec<Row>> {
    overrides::readable(p)?;
    let all = read(p);
    if all.is_empty() {
        return Ok(vec![]);
    }
    let t = Tree::load(p)?;
    let screens = screens::list(p, &t)?;
    let mut rows: Vec<Row> = (all.into_iter())
        .map(|mut wish| {
            let part = (!wish.address.is_empty())
                .then(|| t.find(&wish.address).ok())
                .flatten();
            let gone = part.is_none();
            // Older Studio versions stored the binding name as the caption.
            // Only relabel it if this is still the same control.
            if wish.part == "part showing its lines rest"
                && let Some(e) = part
                && ops::title(&t, e) == "Send reminder"
            {
                wish.part = "Send reminder".into();
            }
            let stored = (screens.iter()).find(|s| !wish.screen_gone && s.id == wish.screen);
            // A screen of yours that was renamed has another id.
            let screen = stored.or_else(|| first_showing(&t, &screens, part?));
            if let Some(s) = screen {
                wish.screen.clone_from(&s.id);
            }
            let funds = if gone {
                screen.is_some_and(|s| s.funds != Some(false))
            } else {
                on_funds(&t, &screens, &wish.address)
            };
            let title = screen.map_or_else(
                || wish.named.clone().unwrap_or_else(|| wish.screen.clone()),
                |s| s.title.clone(),
            );
            // No screen that is there now is the deleted one.
            if wish.screen_gone && screen.is_none() {
                wish.screen.clear();
            }
            Row {
                whole: wish.named.is_some() || screen.is_some_and(|s| s.address == wish.address),
                title,
                funds,
                gone,
                wish,
            }
        })
        .collect();
    rows.sort_by_key(|r| r.wish.state != State::Open);
    Ok(rows)
}

fn number(id: &str) -> u64 {
    id.strip_prefix("w-")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// The highest number an id of this project has had: what was last given out,
/// what the file holds, and what its saved versions hold.
fn last_id(p: &Project, now: &[Wish]) -> u64 {
    let name = p.root().file_name().unwrap_or_default().to_string_lossy();
    let versions = format!("refs/studio/{}/", crate::art::slug(&name));
    let saved = crate::project::git_in(
        p.root(),
        &["for-each-ref", "--format=%(refname)", &versions],
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|r| crate::project::file_at(p.root(), r, &path()).ok().flatten())
    .filter_map(|b| serde_json::from_slice::<Vec<Wish>>(&b).ok())
    .flatten()
    .map(|w| number(&w.id))
    .max()
    .unwrap_or(0);
    let now = now.iter().map(|w| number(&w.id)).max().unwrap_or(0);
    now.max(given(p)).max(saved)
}

/// The last number given out, 0 when none is remembered.
fn given(p: &Project) -> u64 {
    std::fs::read_to_string(counter(p))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn counter(p: &Project) -> std::path::PathBuf {
    p.path(STUDIO_DIR).join("undo").join("wish-ids")
}

/// Where the wishes are written before they take the place of the old ones.
fn beside() -> String {
    format!("{STUDIO_DIR}/undo/wishes.new")
}

/// Make one change to the wishes, as one Undo step. `change` gives the step's
/// label and the line to say.
fn write(
    p: &Project,
    change: impl FnOnce(&mut Vec<Wish>) -> Result<(String, String)>,
) -> Result<Outcome> {
    p.clear_refusal();
    p.writable()?;
    p.classified()?;
    let _l = journal::lock(p)?;
    overrides::readable(p)?;
    let was = std::fs::read(p.path(&path())).ok();
    let mut all = read(p);
    let (label, message) = change(&mut all)?;
    let now = ops::list_bytes(&all)?;
    let rel = path();
    let mut files = journal::Files::new();
    files.insert(rel.clone(), (was.clone(), now.clone()));
    journal::no_links(p, [rel.as_str(), beside().as_str()])?;
    // Kept apart from the file, so that Undo gives no id out again. `lock` has
    // looked for a link in its place.
    if let Some(top) = all.iter().map(|w| number(&w.id)).max() {
        let top = top.max(given(p));
        std::fs::write(counter(p), top.to_string())?;
    }
    journal::place(p, &rel, &beside(), now.as_deref())?;
    let recorded = journal::record(
        p,
        &label,
        &files,
        &made::Delta::default(),
        Default::default(),
    );
    if let Err(e) = recorded {
        // No wish is left that Undo does not know.
        let _ = journal::place(p, &rel, &beside(), was.as_deref());
        return Err(e);
    }
    Ok(Outcome {
        message,
        ..Outcome::default()
    })
}

fn step(what: Did, who: &Who, via: Via, text: &str) -> Step {
    Step {
        what,
        kind: who.kind,
        name: who.name.clone(),
        how: who.how,
        via: via.name().into(),
        at: overrides::now_utc(),
        text: text.into(),
        with: 0,
    }
}

/// The words as they are kept: the rules of a reason, and no secret, as typed
/// or as kept.
fn words(typed: &str) -> Result<String> {
    secrets::keep(typed)?;
    let kept = overrides::said(typed);
    if kept.is_empty() {
        return err("Not asked: say what you want first.");
    }
    if kept.chars().count() > 500 {
        return err("Not asked: a wish is at most 500 characters.");
    }
    secrets::keep(&kept)?;
    Ok(kept)
}

/// Ask for `typed` about `target`: an address, or a screen's id. `on` is the
/// screen on show, when there is one.
pub fn ask(p: &Project, target: &str, on: Option<&str>, typed: &str, via: Via) -> Result<Outcome> {
    let text = words(typed)?;
    // Said back when there is no such part: it can be the words, typed first.
    secrets::keep(target)?;
    write(p, |all| {
        let t = Tree::load(p)?;
        let screens = screens::list(p, &t)?;
        let no = || format!("There is no part or screen “{target}”.");
        let whole = screens
            .iter()
            .find(|s| s.id == target && !s.address.is_empty());
        let (address, screen) = match whole {
            Some(s) => (s.address.clone(), s.id.clone()),
            None if target.contains('#') => {
                let Ok(e) = t.find(target) else {
                    return err(no());
                };
                let screen = on.map(str::to_owned);
                let screen =
                    screen.or_else(|| first_showing(&t, &screens, e).map(|s| s.id.clone()));
                (t.address(e), screen.unwrap_or_default())
            }
            None => return err(no()),
        };
        let e = t.find(&address)?;
        // The name is cut short, so the words are judged whole: a name must not
        // keep the beginning of a secret.
        let held = ops::whole_words(&t, e).is_some_and(|w| {
            crate::page::holds_new_secret(p, &w)
                || crate::page::holds_new_secret(p, &w.replace(['{', '}'], ""))
        });
        let part = if held {
            secrets::LEFT_OUT.to_owned()
        } else {
            ops::title(&t, e)
        };
        // A whole screen keeps its own name too, for when it is gone.
        let named = whole.map(|s| {
            if crate::page::holds_new_secret(p, &s.title) {
                secrets::LEFT_OUT.to_owned()
            } else {
                s.title.clone()
            }
        });
        let id = format!("w-{}", last_id(p, all) + 1);
        let message = format!("Asked for {id}: {text}");
        all.push(Wish {
            id: id.clone(),
            address,
            screen,
            screen_gone: false,
            part,
            named,
            text: text.clone(),
            state: State::Open,
            log: vec![step(Did::Asked, p.who(), via, &text)],
        });
        Ok((format!("Asked for {id}"), message))
    })
}

/// Change the words of the wish `id`, or mark it done, take it back or ask
/// again (the table of 5.1).
pub fn mark(p: &Project, id: &str, what: Did, typed: Option<&str>, via: Via) -> Result<Outcome> {
    for said in typed.into_iter().chain([id]) {
        secrets::keep(said)?;
    }
    write(p, |all| {
        let Some(wish) = all.iter_mut().find(|w| w.id == id) else {
            return err(format!("There is no wish {id}. Nothing was changed."));
        };
        let from_open = matches!(what, Did::Changed | Did::Done | Did::Withdrawn);
        if from_open != (wish.state == State::Open) || what == Did::Asked {
            return err(format!(
                "The wish {id} is {}. Nothing was changed.",
                wish.state.word()
            ));
        }
        let who = p.who();
        let persons = wish.log.first().is_some_and(|e| e.kind == Kind::Person);
        if matches!(what, Did::Changed | Did::Withdrawn) && persons && who.kind != Kind::Person {
            return err(format!(
                "The wish {id} is a person's. Only a person can change it or take it back. Nothing was changed."
            ));
        }
        let message = match what {
            Did::Changed => {
                wish.text = words(typed.unwrap_or_default())?;
                format!("Changed the wish {id}.")
            }
            Did::Done => {
                wish.state = State::Done;
                format!("The wish {id} is done.")
            }
            Did::Withdrawn => {
                wish.state = State::Withdrawn;
                format!("Took the wish {id} back.")
            }
            Did::Opened | Did::Asked => {
                wish.state = State::Open;
                format!("The wish {id} is open again.")
            }
        };
        wish.log.push(step(what, who, via, &wish.text));
        Ok((message.trim_end_matches('.').to_owned(), message))
    })
}
