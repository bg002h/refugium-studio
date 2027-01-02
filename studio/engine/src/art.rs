//! The art library: what is in it, and copying a piece into the project.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::project::{Project, Result, StudioError, err};

/// One picture of the library.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    pub name: String,
    /// `art` can be put in the app; `design` is an old screen to look at.
    pub kind: String,
    pub group: String,
    #[serde(default)]
    pub source: String,
    pub file: String,
    #[serde(default)]
    pub thumb: String,
    #[serde(default)]
    pub recolor: bool,
    #[serde(default)]
    pub older: bool,
}

/// The library folder of a project's Studio.
pub fn library_dir(p: &Project) -> PathBuf {
    if let Some(d) = std::env::var_os("STUDIO_LIBRARY") {
        return PathBuf::from(d);
    }
    p.path("studio/library")
}

fn picture(f: &Path) -> bool {
    f.extension().is_some_and(|e| {
        ["svg", "png", "jpg", "jpeg"].contains(&e.to_string_lossy().to_lowercase().as_str())
    })
}

/// Every piece: the index, then the holder's own files in `mine/`.
pub fn library(dir: &Path) -> Result<Vec<Piece>> {
    let mut out: Vec<Piece> = match std::fs::read_to_string(dir.join("index.json")) {
        Ok(s) => serde_json::from_str(&s)
            .map_err(|e| StudioError(format!("The art library's list is damaged: {e}")))?,
        Err(_) => vec![],
    };
    let mut mine: Vec<PathBuf> = std::fs::read_dir(dir.join("mine"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| picture(p))
        .collect();
    mine.sort();
    let mine: Vec<Piece> = mine
        .into_iter()
        .map(|f| {
            let name = f
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file = format!(
                "mine/{}",
                f.file_name().unwrap_or_default().to_string_lossy()
            );
            Piece {
                id: format!("mine-{}", slug(&name)),
                name,
                kind: "art".into(),
                group: "My files".into(),
                source: String::new(),
                thumb: file.clone(),
                file,
                recolor: false,
                older: false,
            }
        })
        .collect();
    out.splice(0..0, mine);
    Ok(out)
}

pub fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            o.push(c);
        } else if !o.ends_with('-') && !o.is_empty() {
            o.push('-');
        }
    }
    let o = o.trim_end_matches('-').to_owned();
    if o.is_empty() { "art".into() } else { o }
}

/// The piece `what` names: an id of the library, or a picture file.
pub fn find(dir: &Path, what: &str) -> Result<(PathBuf, Piece)> {
    if let Some(piece) = library(dir)?.into_iter().find(|a| a.id == what) {
        if piece.kind == "design" {
            return err(format!(
                "“{}” is an old design to look at, not a piece of art to put in.",
                piece.name
            ));
        }
        return Ok((dir.join(&piece.file), piece));
    }
    let f = PathBuf::from(what);
    if f.is_file() && picture(&f) {
        let name = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Ok((
            f.clone(),
            Piece {
                id: slug(&name),
                name,
                kind: "art".into(),
                group: "My files".into(),
                source: String::new(),
                file: what.into(),
                thumb: String::new(),
                recolor: false,
                older: false,
            },
        ));
    }
    err(format!("There is no art called “{what}” in the library."))
}

/// Width and height of a picture, as it was drawn.
pub fn natural_size(file: &Path) -> Option<(f32, f32)> {
    if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return svg_size(&std::fs::read_to_string(file).ok()?);
    }
    let s = imagesize::size(file).ok()?;
    Some((s.width as f32, s.height as f32))
}

fn svg_size(s: &str) -> Option<(f32, f32)> {
    let tag = &s[s.find("<svg")?..];
    let tag = &tag[..tag.find('>')?];
    let attr = |n: &str| {
        let i = tag.find(&format!(" {n}="))? + n.len() + 2;
        let q = tag[i..].chars().next()?;
        let r = &tag[i + 1..];
        Some(r[..r.find(q)?].to_owned())
    };
    let num = |v: Option<String>| {
        v.filter(|v| !v.contains('%'))
            .and_then(|v| v.trim_end_matches("px").trim().parse::<f32>().ok())
            .filter(|v| *v > 0.0)
    };
    if let (Some(w), Some(h)) = (num(attr("width")), num(attr("height"))) {
        return Some((w, h));
    }
    let v: Vec<f32> = attr("viewBox")?
        .split([' ', ','])
        .filter(|x| !x.is_empty())
        .filter_map(|x| x.parse().ok())
        .collect();
    (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[2], v[3]))
}

/// Where the copy goes in the project, and its bytes. A piece already there
/// with the same bytes is used again.
pub fn copy_plan(p: &Project, file: &Path, piece: &Piece) -> Result<(String, Vec<u8>)> {
    let bytes = std::fs::read(file)
        .map_err(|e| StudioError(format!("{} could not be read: {e}", file.display())))?;
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let base = slug(&piece.id);
    for n in 1..1000 {
        let name = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}-{n}.{ext}")
        };
        let rel = format!("{}/{name}", p.manifest().ui.art_dir);
        match std::fs::read(p.path(&rel)) {
            Ok(b) if b != bytes => {}
            _ => return Ok((rel, bytes)),
        }
    }
    err("There are too many copies of this art in the project.")
}
