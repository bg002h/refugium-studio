//! `studio-base.toml`: what Studio needs to know about a wallet source
//! (SP-7). The refusals are those of `scripts/studio-zone-check.sh`, so CI
//! passes no manifest that Studio refuses.

use toml::{Table, Value};

pub(crate) use crate::constructs::extraction;
pub use crate::constructs::{Files, Finding, findings};
use crate::project::{Result, StudioError, err};

/// The manifest's name, at the project's root.
pub const FILE: &str = "studio-base.toml";

/// The manifest of a source from before the split, to look at such a project.
pub const OLD_BASE: &str = include_str!("../old-base.toml");

/// A manifest that passed every refusal. `dir`s have no trailing `/`.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub ui: Ui,
    pub words: Words,
    pub screens: Screens,
    pub commands: Commands,
    pub funds: Funds,
    /// The `[[zone]]` entries, in file order.
    pub entries: Vec<Entry>,
    /// The `[crates]` table: a directory and its zone.
    pub crates: Vec<(String, Zone)>,
    /// `[check] zone_script`: the script that judges a version.
    pub zone_script: String,
}

/// One `[[zone]]` entry.
#[derive(Clone, Debug)]
pub struct Entry {
    pub glob: String,
    pub zone: Zone,
}

/// The zone of a path (SP-3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Free,
    /// With its kind.
    Warned(&'static str),
    Core,
}

impl std::fmt::Display for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Zone::Free => f.write_str("free"),
            Zone::Warned(kind) => write!(f, "warned ({kind})"),
            Zone::Core => f.write_str("core"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ui {
    /// The skin, from the project's root.
    pub dir: String,
    /// The root file, in `dir`.
    pub entry: String,
    /// Where inserted art goes, from the project's root.
    pub art_dir: String,
    /// The folder of Your screens, in `dir`.
    pub yours_dir: String,
    /// The file of the empty host of Your screens, in `dir`: it is not one of
    /// the wallet's screens.
    pub yours_host: String,
    /// The file with the `Route` enum, in `dir`.
    pub route_enum: String,
    /// The file with the router, in `dir`.
    pub router: String,
}

#[derive(Clone, Debug)]
pub struct Words {
    pub dirs: Vec<String>,
    pub prefer: String,
    pub skip_reach: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Screens {
    pub route_file: String,
    pub router_file: String,
    pub name_files: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Commands {
    pub check: Vec<String>,
    pub build: Vec<String>,
    pub binary: String,
}

#[derive(Clone, Debug)]
pub struct Funds {
    pub guard_callbacks: Vec<String>,
    /// The ids of the funds screens (SP-5).
    pub screens: Vec<String>,
    /// The ids of the screens that are no funds screens.
    pub not_screens: Vec<String>,
    /// The files whose words are funds words, in the UI folder.
    pub files: Vec<String>,
}

const KINDS: [&str; 9] = [
    "route",
    "router",
    "bridge",
    "glue",
    "secret",
    "funds-words",
    "warning-hidden",
    "warning-words",
    "hand",
];
const ZONES: [&str; 3] = ["free", "warned", "core"];

#[derive(Clone, Copy)]
enum Type {
    Text,
    Texts,
}
use Type::{Text, Texts};

/// The sections and their keys, in SP-7.1 order.
const SECTIONS: [(&str, &[(&str, Type)]); 7] = [
    ("base", &[("id", Text), ("name", Text)]),
    (
        "ui",
        &[
            ("dir", Text),
            ("entry", Text),
            ("art_dir", Text),
            ("yours_dir", Text),
            ("yours_host", Text),
            ("route_enum", Text),
            ("router", Text),
        ],
    ),
    (
        "words",
        &[("dirs", Texts), ("prefer", Text), ("skip_reach", Texts)],
    ),
    (
        "screens",
        &[
            ("route_file", Text),
            ("router_file", Text),
            ("name_files", Texts),
        ],
    ),
    (
        "commands",
        &[("check", Texts), ("build", Texts), ("binary", Text)],
    ),
    (
        "funds",
        &[
            ("bridges", Texts),
            ("guard_callbacks", Texts),
            ("screens", Texts),
            ("not_screens", Texts),
            ("files", Texts),
        ],
    ),
    ("check", &[("zone_script", Text)]),
];

/// A key as TOML writes it.
fn key(k: &str) -> String {
    if !k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        k.to_owned()
    } else {
        format!("\"{}\"", k.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn fits(v: &Value, ty: Type) -> bool {
    match ty {
        Text => v.is_str(),
        Texts => v.as_array().is_some_and(|a| a.iter().all(Value::is_str)),
    }
}

/// The zone a manifest value names; a `warned` zone with no kind is glue.
fn zone_named(zone: Option<&Value>, kind: Option<&Value>) -> Zone {
    match zone.and_then(Value::as_str) {
        Some("free") => Zone::Free,
        Some("warned") => Zone::Warned(
            kind.and_then(Value::as_str)
                .and_then(|k| KINDS.iter().find(|x| **x == k))
                .copied()
                .unwrap_or("glue"),
        ),
        _ => Zone::Core,
    }
}

/// Whether `glob` matches the whole of `path`: `*` is any characters but `/`,
/// `**` any characters.
fn glob(glob: &[u8], path: &[u8]) -> bool {
    if let Some(rest) = glob.strip_prefix(b"**") {
        return (0..=path.len()).any(|i| self::glob(rest, &path[i..]));
    }
    if let Some(rest) = glob.strip_prefix(b"*") {
        let end = path.iter().position(|&c| c == b'/').unwrap_or(path.len());
        return (0..=end).any(|i| self::glob(rest, &path[i..]));
    }
    match (glob.split_first(), path.split_first()) {
        (None, None) => true,
        (Some((g, glob)), Some((c, path))) => g == c && self::glob(glob, path),
        _ => false,
    }
}

/// A path as it is looked up: empty and `.` parts dropped, `..` taking away
/// the part before it. `None` for a path that is not of the project.
pub fn plain(path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// One line of the `zone` verb for each path, each made plain first.
pub fn lines(manifest: &Manifest, paths: &[String]) -> Result<Vec<String>> {
    paths
        .iter()
        .map(|given| {
            let Some(path) = plain(given) else {
                return err(format!("{given} is not a file of this project."));
            };
            Ok(if path.starts_with(".studio/") {
                format!("{path}: not code")
            } else {
                format!("{path}: {}", manifest.zone_of(&path))
            })
        })
        .collect()
}

fn is_zone(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str)
        .is_some_and(|z| ZONES.contains(&z))
}

/// The first refusal of SP-7 that applies: the table's first row, and in it
/// the first key in file order (a missing key: in SP-7.1 order).
fn refusal(d: &Table) -> Option<String> {
    let (mut contract, mut miss, mut unk, mut bad) = (vec![], vec![], vec![], vec![]);
    let cannot = "has a value this Studio cannot use";
    match d.get("contract") {
        Some(v) if v.as_integer() == Some(1) => {}
        Some(v) => {
            let shown = match v.as_str() {
                Some(s) => serde_json::Value::from(s).to_string(),
                None => v.to_string(),
            };
            contract.push(format!(
                "contract is {shown}, and this Studio reads contract 1 only"
            ));
        }
        None => miss.push("contract is missing".to_owned()),
    }
    for (top, val) in d {
        if top == "contract" {
            continue;
        }
        let types = SECTIONS.iter().find(|s| s.0 == top).map(|s| s.1);
        if types.is_none() && !["crates", "deps", "zone"].contains(&top.as_str()) {
            unk.push(format!("{} is not a key of contract 1", key(top)));
            continue;
        }
        if top == "zone" {
            let Some(entries) = val.as_array().filter(|a| a.iter().all(Value::is_table)) else {
                bad.push(format!("zone {cannot}"));
                continue;
            };
            for (n, e) in entries.iter().filter_map(Value::as_table).enumerate() {
                let n = n + 1;
                for (k, v) in e {
                    let ok = match k.as_str() {
                        "glob" => v.is_str(),
                        "zone" => is_zone(Some(v)),
                        "kind" => {
                            !is_zone(e.get("zone"))
                                || (v.as_str().is_some_and(|v| KINDS.contains(&v))
                                    && e.get("zone").and_then(Value::as_str) == Some("warned"))
                        }
                        _ => {
                            unk.push(format!("zone[{n}].{} is not a key of contract 1", key(k)));
                            continue;
                        }
                    };
                    if !ok {
                        bad.push(format!("zone[{n}].{k} {cannot}"));
                    }
                }
            }
            continue;
        }
        let Some(table) = val.as_table() else {
            bad.push(format!("{top} {cannot}"));
            continue;
        };
        for (k, v) in table {
            let ok = match (top.as_str(), types) {
                ("crates", _) => is_zone(Some(v)),
                ("deps", _) => fits(v, Texts),
                (_, types) => match types.and_then(|t| t.iter().find(|t| t.0 == k)) {
                    Some(&(_, ty)) => fits(v, ty),
                    None => {
                        unk.push(format!("{top}.{} is not a key of contract 1", key(k)));
                        continue;
                    }
                },
            };
            if !ok {
                bad.push(format!("{top}.{} {cannot}", key(k)));
            }
        }
    }
    for (tab, keys) in SECTIONS {
        let have = d.get(tab);
        if have.is_some_and(|v| !v.is_table()) {
            continue;
        }
        for (k, _) in keys {
            if have.and_then(|v| v.get(k)).is_none() {
                miss.push(format!("{tab}.{k} is missing"));
            }
        }
    }
    for tab in ["crates", "deps", "zone"] {
        if !d.contains_key(tab) {
            miss.push(format!("{tab} is missing"));
        }
    }
    if let Some(entries) = d.get("zone").and_then(Value::as_array) {
        for (n, e) in entries.iter().enumerate() {
            let Some(e) = e.as_table() else { continue };
            let n = n + 1;
            for k in ["glob", "zone"] {
                if !e.contains_key(k) {
                    miss.push(format!("zone[{n}].{k} is missing"));
                }
            }
            if e.get("zone").and_then(Value::as_str) == Some("warned") && !e.contains_key("kind") {
                miss.push(format!("zone[{n}].kind is missing"));
            }
        }
    }
    contract
        .into_iter()
        .chain(miss)
        .chain(unk)
        .chain(bad)
        .next()
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Manifest> {
        let refuse = |why: String| err(format!("{FILE}: {why}."));
        let read = std::str::from_utf8(bytes)
            .map_err(|e| e.to_string())
            .and_then(|s| s.parse::<Table>().map_err(|e| e.message().to_owned()));
        let d = match read {
            Ok(d) => d,
            Err(e) => {
                let first = e.lines().next().unwrap_or("");
                return refuse(format!("it does not read as TOML ({first})"));
            }
        };
        if let Some(why) = refusal(&d) {
            return refuse(why);
        }
        // Every key is there and of its type: `refusal` said so.
        let value = |t: &str, k: &str| {
            d.get(t)
                .and_then(|t| t.get(k))
                .ok_or_else(|| StudioError(format!("{FILE}: {t}.{k} is missing.")))
        };
        let text = |t: &str, k: &str| -> Result<String> {
            Ok(value(t, k)?.as_str().unwrap_or_default().to_owned())
        };
        let texts = |t: &str, k: &str| -> Result<Vec<String>> {
            Ok(value(t, k)?
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect())
        };
        let dir = |s: String| s.trim_end_matches('/').to_owned();
        Ok(Manifest {
            ui: Ui {
                dir: dir(text("ui", "dir")?),
                entry: text("ui", "entry")?,
                art_dir: dir(text("ui", "art_dir")?),
                yours_dir: dir(text("ui", "yours_dir")?),
                yours_host: text("ui", "yours_host")?,
                route_enum: text("ui", "route_enum")?,
                router: text("ui", "router")?,
            },
            words: Words {
                dirs: texts("words", "dirs")?.into_iter().map(dir).collect(),
                prefer: dir(text("words", "prefer")?),
                skip_reach: texts("words", "skip_reach")?,
            },
            screens: Screens {
                route_file: text("screens", "route_file")?,
                router_file: text("screens", "router_file")?,
                name_files: texts("screens", "name_files")?,
            },
            zone_script: text("check", "zone_script")?,
            commands: Commands {
                check: texts("commands", "check")?,
                build: texts("commands", "build")?,
                binary: text("commands", "binary")?,
            },
            funds: Funds {
                guard_callbacks: texts("funds", "guard_callbacks")?,
                screens: texts("funds", "screens")?,
                not_screens: texts("funds", "not_screens")?,
                files: texts("funds", "files")?,
            },
            entries: d
                .get("zone")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|e| Entry {
                    glob: e
                        .get("glob")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    zone: zone_named(e.get("zone"), e.get("kind")),
                })
                .collect(),
            crates: d
                .get("crates")
                .and_then(Value::as_table)
                .into_iter()
                .flatten()
                .map(|(dir, z)| (dir.clone(), zone_named(Some(z), None)))
                .collect(),
        })
    }

    /// The zone of a plain path (SP-3.1): the first `[[zone]]` entry that
    /// matches, else the longest `[crates]` directory above it, else Core.
    pub fn zone_of(&self, path: &str) -> Zone {
        if let Some(e) = self
            .entries
            .iter()
            .find(|e| glob(e.glob.as_bytes(), path.as_bytes()))
        {
            return e.zone;
        }
        self.crates
            .iter()
            .filter(|(dir, _)| {
                path.strip_prefix(dir.trim_end_matches('/'))
                    .is_some_and(|r| r.starts_with('/'))
            })
            .max_by_key(|(dir, _)| dir.len())
            .map_or(Zone::Core, |c| c.1)
    }

    /// The path of a UI file from the project's root.
    pub fn ui_rel(&self, file: &str) -> String {
        format!("{}/{file}", self.ui.dir)
    }

    /// The folder of Your screens with its `/`, in the UI folder.
    pub fn yours_slash(&self) -> String {
        format!("{}/", self.ui.yours_dir)
    }

    /// From the folder of Your screens up to the UI folder.
    pub fn yours_up(&self) -> String {
        "../".repeat(self.ui.yours_dir.split('/').count())
    }

    /// Where a screen of yours keeps the screens its Back button goes back
    /// through, in the UI folder.
    pub fn back_file(&self) -> String {
        format!("{}/back.slint", self.ui.yours_dir)
    }

    /// Whether a file of the UI folder is in the folder of Your screens.
    pub fn in_yours(&self, file: &str) -> bool {
        file.strip_prefix(&self.ui.yours_dir)
            .is_some_and(|r| r.starts_with('/'))
    }

    /// Whether a file of the UI folder is a screen of yours.
    pub fn yours_screen(&self, file: &str) -> bool {
        self.in_yours(file) && file != self.back_file()
    }
}
