//! Who is working: a person with a name, an agent, or nobody said (the spec 2).

use crate::{Result, err, overrides};
use serde::{Deserialize, Serialize};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// T-1.
pub const TITLE: &str = "Who is working here?";
/// T-2.
pub const TEXT: &str = "Studio writes down who gives a reason, so that an agent's reasons can be looked at again. It asks once each time Studio is started.";
/// T-3.
pub const BOX: &str = "Your name";
/// T-5.
pub const BAD_NAME: &str =
    r"A name has 1 to 60 characters, a letter or a digit among them, and no @, / or \.";
/// T-9.
const BOTH: &str = "Say --person or --agent, not both. Nothing was changed.";
/// T-10.
const NOT_A_PERSON: &str = "--person is for a person at a terminal, and an agent or a script started this. Nothing was changed. Say --agent \"NAME\" instead.";
/// T-91.
pub const WINDOW_ASKS: &str = "Studio's window asks who you are. Start it again without --person.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    Agent,
    /// Counts as an agent everywhere.
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    Said,
    Environment,
    HiddenDisplay,
    #[default]
    NotSaid,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub kind: Kind,
    /// Empty when no name was given.
    pub name: String,
    pub how: How,
}

impl Who {
    fn new(kind: Kind, name: String, how: How) -> Who {
        Who { kind, name, how }
    }

    /// A person with this good name, as somebody said it.
    pub fn person(name: String) -> Who {
        Who::new(Kind::Person, name, How::Said)
    }

    pub fn agent(name: String, how: How) -> Who {
        Who::new(Kind::Agent, name, how)
    }
}

/// `s` as a name, when it can be one: so no e-mail address, no path and no
/// secret. The window's name box and the command line both come here.
pub fn name(s: &str) -> Option<String> {
    let n = overrides::said(s);
    let fine = !n.is_empty()
        && n.chars().count() <= 60
        && !n.contains(['@', '/', '\\'])
        && !crate::secrets::holds_secret(s);
    fine.then_some(n)
}

/// Why `s` is no name, or nothing when it is one.
pub fn why_no_name(s: &str) -> &'static str {
    match name(s) {
        Some(_) => "",
        None if crate::secrets::holds_secret(s) => crate::secrets::NOT_KEPT,
        None => BAD_NAME,
    }
}

/// An environment variable that is set and not empty.
type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

pub fn environment(key: &str) -> Option<String> {
    std::env::var_os(key).map(|v| v.to_string_lossy().into_owned())
}

/// Is standard input a terminal? Tests say so in its place (debug builds only).
pub fn terminal() -> bool {
    if cfg!(debug_assertions)
        && let Ok(v) = std::env::var("STUDIO_TERMINAL")
    {
        return v == "1";
    }
    std::io::stdin().is_terminal()
}

fn set(env: Env, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty())
}

/// The agent the environment names (row 4).
fn in_environment(env: Env) -> Option<String> {
    let given = set(env, "STUDIO_AGENT").or_else(|| set(env, "AI_AGENT"));
    match given {
        Some(v) => Some(name(&v).unwrap_or_default()),
        None => set(env, "CLAUDECODE").map(|_| "Claude Code".into()),
    }
}

fn said_name(s: &str) -> Result<String> {
    crate::secrets::keep(s)?;
    match name(s) {
        Some(n) => Ok(n),
        None => err(BAD_NAME),
    }
}

/// Who gives a command (2.2): the first row that applies.
pub fn command_line(
    person: Option<&str>,
    agent: Option<&str>,
    env: Env,
    terminal: bool,
) -> Result<Who> {
    if person.is_some() && agent.is_some() {
        return err(BOTH);
    }
    if let Some(a) = agent {
        return Ok(Who::agent(said_name(a)?, How::Said));
    }
    let marked = in_environment(env);
    if person.is_some() && (marked.is_some() || !terminal) {
        return err(NOT_A_PERSON);
    }
    if let Some(n) = marked {
        return Ok(Who::agent(n, How::Environment));
    }
    match person {
        Some(p) => Ok(Who::person(said_name(p)?)),
        None => Ok(Who::default()),
    }
}

/// Who a window is from its start (2.3); `None` until somebody answers.
pub fn window(person: bool, agent: Option<&str>, env: Env) -> Result<Option<Who>> {
    if person {
        return err(WINDOW_ASKS);
    }
    if let Some(a) = agent {
        return Ok(Some(Who::agent(said_name(a)?, How::Said)));
    }
    let said = set(env, "STUDIO_AGENT").is_some();
    if !said && set(env, "STUDIO_HIDDEN").is_none() {
        return Ok(None);
    }
    let how = if said {
        How::Environment
    } else {
        How::HiddenDisplay
    };
    Ok(Some(Who::agent(
        in_environment(env).unwrap_or_default(),
        how,
    )))
}

/// Where a person's name is kept for the next start: part of no project.
pub fn person_file() -> PathBuf {
    crate::projects::projects_dir().join(".studio-person")
}

/// The name kept; a file that does not hold a good one counts as missing.
pub fn remembered(file: &Path) -> Option<String> {
    let s = std::fs::read_to_string(file).ok()?;
    let line = s.trim_end_matches(['\r', '\n']);
    (!line.contains('\n')).then(|| name(line)).flatten()
}

pub fn remember(file: &Path, name: &str) -> Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    Ok(std::fs::write(file, format!("{name}\n"))?)
}
