//! An edit made on a screen of yours never changes an original screen.
//!
//! A piece on a screen of yours (a field, a button, a notice) is one of the
//! app's own components, and the original screens use the same component. A
//! change inside it (the look of a field's label, words the piece says
//! itself, art beside one of its parts) would change every screen that uses
//! it. So before such an edit the piece on the screen of yours gets a copy of
//! its own: the component's source, under a new name, in the screen's own
//! file, used by that one piece only. The edit is then made in the copy. The
//! copy and the edit are one undo step.
//!
//! And whatever an edit chosen on a screen of yours is, if it would still
//! change a file of the original screens, it is taken back and refused.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};

use crate::journal;
use crate::ops::{self, Change, Outcome};
use crate::project::{Project, Result, StudioError, err};
use crate::slint_tree::{Tree, trimmed};

/// Why an edit chosen on a screen of yours was not made.
pub const REFUSED: &str = "Studio did not make that change: it would also change original screens, and a change made on a screen of yours never does.";

/// What an edit is aimed at.
#[derive(Clone, Copy, Debug)]
pub enum Aim<'a> {
    /// The part at this address itself.
    Part(&'a str),
    /// The words' look of the part at this address.
    Look(&'a str),
    /// The button the part at this address is (or is in).
    Button(&'a str),
    /// The text with this id (`path:offset`).
    Words(&'a str),
}

/// One piece's copy of its own.
#[derive(Clone, Debug)]
struct Map {
    /// `file#Component` of the component copied.
    from: String,
    from_file: String,
    /// The component's text in its file.
    span: Range<usize>,
    /// `file#Copy` of the copy.
    to: String,
    to_file: String,
    name: String,
    /// Where the copy starts in its file.
    to_start: usize,
    /// What the copy changed in the text, from its start: place and growth.
    grew: Vec<(usize, isize)>,
}

/// Where the parts and texts of a piece went when it got a copy of its own.
#[derive(Clone, Debug, Default)]
pub struct Here {
    maps: Vec<Map>,
}

impl Here {
    /// The address of a part, after its piece got a copy of its own.
    pub fn address(&self, a: &str) -> String {
        let mut a = a.to_owned();
        for m in &self.maps {
            if let Some(rest) = a.strip_prefix(&m.from)
                && (rest.is_empty() || rest.starts_with('/'))
            {
                a = format!("{}{rest}", m.to);
            }
        }
        a
    }

    /// The id of a text, after its piece got a copy of its own.
    pub fn id(&self, id: &str) -> String {
        let mut id = id.to_owned();
        for m in &self.maps {
            let Some((path, off)) = id.rsplit_once(':') else {
                continue;
            };
            let Ok(off) = off.parse::<usize>() else {
                continue;
            };
            if path != m.from_file || !m.span.contains(&off) {
                continue;
            }
            let rel = off - m.span.start;
            let grown: isize = m.grew.iter().filter(|g| g.0 < rel).map(|g| g.1).sum();
            let new = (m.to_start + rel).saturating_add_signed(grown);
            id = format!("{}:{new}", m.to_file);
        }
        id
    }

    /// Whether a piece got a copy of its own.
    pub fn copied(&self) -> bool {
        !self.maps.is_empty()
    }
}

/// The component node an element is the root of.
fn comp_node(t: &Tree, c: usize) -> Option<SyntaxNode> {
    let n = t.elems[t.comps[c].root].node.parent()?;
    (n.kind() == SyntaxKind::Component).then_some(n)
}

/// Whether component `c` is, or holds somewhere inside it, component `target`.
fn holds(t: &Tree, c: usize, target: usize) -> bool {
    let mut todo = vec![c];
    let mut seen = HashSet::new();
    while let Some(k) = todo.pop() {
        if k == target {
            return true;
        }
        if !seen.insert(k) {
            continue;
        }
        todo.extend(
            (0..t.elems.len())
                .filter(|&e| t.elems[e].comp == k)
                .filter_map(|e| t.comp_of(e)),
        );
    }
    false
}

/// The file and place an edit lands in, and the component there.
fn target(t: &Tree, aim: Aim<'_>, h: &Here) -> Result<(String, Option<usize>)> {
    let of = |e: usize| (t.elems[e].file.clone(), Some(t.elems[e].comp));
    Ok(match aim {
        Aim::Part(a) => of(t.find(&h.address(a))?),
        Aim::Look(a) => {
            let e = t.find(&h.address(a))?;
            of(ops::style_target(t, e).map_or(e, |x| x.0))
        }
        Aim::Button(a) => {
            let e = t.find(&h.address(a))?;
            of(ops::button_of(t, e).unwrap_or(e))
        }
        Aim::Words(id) => {
            let id = h.id(id);
            let (path, off) = id
                .rsplit_once(':')
                .ok_or_else(|| StudioError(format!("There is no text {id}.")))?;
            let off: usize = off.parse().unwrap_or(0);
            match path.strip_prefix(&t.base.ui_rel("")) {
                Some(f) => {
                    let c = (0..t.comps.len()).find(|&c| {
                        t.comps[c].file == f
                            && comp_node(t, c).is_some_and(|n| trimmed(&n).contains(&off))
                    });
                    (f.to_owned(), c)
                }
                // Program text: no piece can have a copy of it.
                None => (path.to_owned(), None),
            }
        }
    })
}

/// The next free name for a copy of `name`.
fn copy_name(t: &Tree, over: &BTreeMap<String, String>, name: &str) -> String {
    let taken = |n: &str| {
        t.comps.iter().any(|c| c.name == n)
            || over.values().any(|s| s.contains(n))
            || t.files.values().any(|f| f.text.contains(n))
    };
    (1..)
        .map(|k| format!("{name}Here{k}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// Every name a node's text uses.
fn names_in(n: &SyntaxNode) -> BTreeSet<String> {
    n.descendants_with_tokens()
        .filter_map(|x| x.into_token())
        .filter(|x| x.kind() == SyntaxKind::Identifier)
        .map(|x| x.text().replace('_', "-"))
        .collect()
}

/// Give the piece `inst` (on a screen of yours) a copy of its own component.
fn copy_piece(
    t: &Tree,
    inst: usize,
    over: &mut BTreeMap<String, String>,
    maps: &mut Vec<Map>,
) -> Result<()> {
    let refuse = || StudioError(REFUSED.to_owned());
    let c = t.comp_of(inst).ok_or_else(refuse)?;
    let comp = &t.comps[c];
    let node = comp_node(t, c).ok_or_else(refuse)?;
    let from_file = comp.file.clone();
    let ftext = &t.files[&from_file].text;
    let span = trimmed(&node);
    let src = &ftext[span.clone()];
    let name = copy_name(t, over, &comp.name);
    // The new name, and pictures named from the copy's own folder.
    let mut grew: Vec<(usize, isize)> = vec![];
    let mut edits: Vec<(Range<usize>, String)> = vec![];
    if let Some(d) = node.child_node(SyntaxKind::DeclaredIdentifier) {
        let r = trimmed(&d);
        edits.push((r.start - span.start..r.end - span.start, name.clone()));
    }
    let to_file = t.elems[inst].file.clone();
    let from_dir: Vec<&str> = {
        let mut v: Vec<&str> = from_file.split('/').collect();
        v.pop();
        v
    };
    let up = "../".repeat(to_file.matches('/').count());
    let key = "@image-url(\"";
    for (i, _) in src.match_indices(key) {
        let at = i + key.len();
        let Some(len) = src[at..].find('"') else {
            continue;
        };
        let path = &src[at..at + len];
        if path.starts_with('/') || path.contains(':') {
            continue;
        }
        let new = format!("{up}{}", crate::copy::resolve(&from_dir, path));
        edits.push((at..at + len, new));
    }
    for (r, s) in &edits {
        grew.push((r.start, s.len() as isize - r.len() as isize));
    }
    let mut text = ops::splice(src, edits);
    if text.starts_with("export ") {
        text = text["export ".len()..].to_owned();
        grew.push((0, -("export ".len() as isize)));
    }
    // What the copy names from its first file must be named in the new one.
    let mut from: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let ff = &t.files[&from_file];
    for n in names_in(&node) {
        if n == comp.name {
            continue;
        }
        if let Some((f, ext)) = ff.imports.get(&n) {
            if *ext == n {
                from.entry(f.clone()).or_default().insert(n);
            }
        } else if t
            .resolve(&from_file, &n)
            .is_some_and(|k| t.comps[k].file == from_file)
            || ff.text.contains(&format!("struct {n} "))
            || ff.text.contains(&format!("enum {n} "))
        {
            from.entry(from_file.clone()).or_default().insert(n);
        }
    }
    let ytext = over
        .get(&t.base.ui_rel(&to_file))
        .cloned()
        .unwrap_or_else(|| t.files[&to_file].text.clone());
    let mut yedits: Vec<(Range<usize>, String)> = vec![];
    for (f, names) in &from {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        if t.files.contains_key(f) {
            yedits.extend(ops::import_edit(t, &to_file, f, &names));
        } else if f.ends_with("std-widgets.slint") {
            let missing: Vec<&str> = names
                .iter()
                .filter(|n| !t.files[&to_file].imports.contains_key(**n))
                .copied()
                .collect();
            if !missing.is_empty() {
                yedits.push((
                    0..0,
                    format!(
                        "import {{ {} }} from \"std-widgets.slint\";\n",
                        missing.join(", ")
                    ),
                ));
            }
        }
    }
    // Before the component that holds the piece.
    let holder = comp_node(t, t.elems[inst].comp).ok_or_else(refuse)?;
    let at_node = match holder.parent() {
        Some(x) if x.kind() == SyntaxKind::ExportsList => x,
        _ => holder,
    };
    let at = trimmed(&at_node).start;
    yedits.push((at..at, format!("{text}\n\n")));
    let q = t.elems[inst]
        .node
        .child_node(SyntaxKind::QualifiedName)
        .ok_or_else(refuse)?;
    yedits.push((trimmed(&q), name.clone()));
    let new = ops::splice(&ytext, yedits);
    let start_of = |text: &str, n: &str| text.find(&format!("component {n} ")).unwrap_or(0);
    let to_rel = t.base.ui_rel(&to_file);
    for m in maps.iter_mut().filter(|m| m.to_file == to_rel) {
        m.to_start = start_of(&new, &m.name);
    }
    maps.push(Map {
        from: format!("{from_file}#{}", comp.name),
        from_file: t.base.ui_rel(&from_file),
        span,
        to: format!("{to_file}#{name}"),
        to_file: to_rel,
        to_start: start_of(&new, &name),
        name,
        grew,
    });
    over.insert(t.base.ui_rel(&to_file), new);
    Ok(())
}

/// Make an edit chosen through `chain` (the parts around the selected one,
/// outermost first, down to it). On a screen of yours, a piece the edit would
/// reach inside first gets a copy of its own; `op` is given where things went.
pub fn here(
    p: &Project,
    chain: &[String],
    aim: Aim<'_>,
    op: impl FnOnce(&Project, &Here) -> Result<Outcome>,
) -> Result<Outcome> {
    let t0 = Tree::load(p)?;
    // A part of a screen of yours, or the screen itself where the app shows it.
    let mine = |t: &Tree, a: &str| -> Option<usize> {
        let e = t.find(a).ok()?;
        if t.base.yours_screen(&t.elems[e].file) {
            return Some(e);
        }
        let c = t.comp_of(e)?;
        t.base
            .yours_screen(&t.comps[c].file)
            .then(|| t.comps[c].root)
    };
    let on_yours = chain.iter().any(|a| mine(&t0, a).is_some());
    drop(t0);
    if !on_yours {
        return op(p, &Here::default());
    }
    // Both writes are one turn: what is taken back or made one step below is
    // this edit's own.
    let _l = if p.is_judging() {
        None
    } else {
        Some(journal::lock(p)?)
    };
    let mut over = BTreeMap::new();
    let mut h = Here::default();
    let mut label = String::new();
    for _ in 0..8 {
        let t = Tree::load_with(p, &over)?;
        let (file, comp) = target(&t, aim, &h)?;
        if t.base.yours_screen(&file) {
            break;
        }
        let Some(comp) = comp else {
            return err(REFUSED);
        };
        let piece = |e: usize| {
            t.base.yours_screen(&t.elems[e].file)
                && t.comp_of(e)
                    .is_some_and(|c| !t.base.yours_screen(&t.comps[c].file) && holds(&t, c, comp))
        };
        let mut found = chain
            .iter()
            .rev()
            .filter_map(|a| t.find(&h.address(a)).ok())
            .find(|&e| piece(e));
        if found.is_none() {
            // Not in the chain (a look kept deeper in the piece): look inside
            // the deepest part of yours in it.
            let deep = chain.iter().rev().find_map(|a| mine(&t, &h.address(a)));
            let mut todo: Vec<usize> = deep.into_iter().collect();
            let mut seen = HashSet::new();
            while let Some(e) = todo.pop() {
                if !seen.insert(e) {
                    continue;
                }
                if piece(e) {
                    found = Some(e);
                    break;
                }
                todo.extend(t.elems[e].children.iter().rev());
                if let Some(k) = t
                    .comp_of(e)
                    .filter(|&k| t.base.yours_screen(&t.comps[k].file))
                {
                    todo.push(t.comps[k].root);
                }
            }
        }
        let Some(inst) = found else {
            return err(REFUSED);
        };
        if label.is_empty() {
            label = format!(
                "Gave {} a copy of {} of its own",
                ops::title(&t, inst),
                t.comps[t.comp_of(inst).unwrap_or(0)].name
            );
        }
        copy_piece(&t, inst, &mut over, &mut h.maps)?;
    }
    let first = h.maps.first().map(|m| m.from.clone());
    let mut said = vec![];
    if !over.is_empty() {
        let mut c = Change::new(label, chain.last().cloned().unwrap_or_default());
        c.quiet = true;
        c.from = (h.maps.iter())
            .map(|m| (m.to_file.clone(), m.from_file.clone()))
            .collect();
        c.text = over;
        said = ops::commit(&p.first_part(), c)?.overrides;
    }
    let at = journal::at(p);
    // A reason shown for the whole edit is measured against both writes.
    let taken = said.iter().filter_map(crate::overrides::finding).collect();
    let o = match op(&p.after_part(taken), &h) {
        Ok(o) => o,
        Err(e) => {
            if h.copied() {
                journal::forget_last(p)?;
            }
            return Err(e);
        }
    };
    let made = journal::at(p) > at;
    let mine = p.ui_rel(&p.manifest().yours_slash());
    let reached = made
        && journal::last_files(p).iter().any(|(f, before)| {
            *before && (f.ends_with(".slint") || f.ends_with(".rs")) && !f.starts_with(&mine)
        });
    if reached {
        journal::forget_last(p)?;
        if h.copied() {
            journal::forget_last(p)?;
        }
        return err(REFUSED);
    }
    let mut o = o;
    // The copy's own records are this edit's too.
    o.overrides.splice(0..0, said);
    if h.copied() {
        if made {
            journal::merge_last(p)?;
        }
        let what = first
            .as_deref()
            .and_then(|f| f.rsplit('#').next())
            .unwrap_or("the piece");
        let note = format!(
            "Only this screen changes: this part now has a copy of {what} of its own, so the original screens stay as they are."
        );
        o.warning = Some(match o.warning {
            Some(w) => format!("{w} {note}"),
            None => note,
        });
    }
    Ok(o)
}

/// Whether an edit of `aim` made through `chain` would first give a screen of
/// yours a copy of a piece (see [`here`]).
pub fn would_copy(p: &Project, chain: &[String], aim: Aim<'_>) -> bool {
    let Ok(t) = Tree::load(p) else { return false };
    let on_yours = chain.iter().any(|a| {
        t.find(a).is_ok_and(|e| {
            t.base.yours_screen(&t.elems[e].file)
                || t.comp_of(e)
                    .is_some_and(|c| t.base.yours_screen(&t.comps[c].file))
        })
    });
    on_yours && target(&t, aim, &Here::default()).is_ok_and(|(f, _)| !t.base.yours_screen(&f))
}

/// Change words from the part panel. The part the holder selected stays
/// selected (in its piece's copy, when the change gave it one), not the part
/// where the words are kept, which can be the field or group around it.
pub fn words_here(
    p: &Project,
    chain: &[String],
    id: &str,
    words: &str,
    all: bool,
) -> Result<Outcome> {
    let one = id.trim_start_matches('?').to_string();
    let mut sel = None;
    let mut o = here(p, chain, Aim::Words(&one), |p, h| {
        sel = chain.last().map(|a| h.address(a));
        let id = if id.starts_with('?') {
            format!("?{}", h.id(&one))
        } else {
            h.id(id)
        };
        ops::set_text(p, &id, words, all)
    })?;
    if let Some(a) = sel
        && Tree::load(p).is_ok_and(|t| t.find(&a).is_ok())
    {
        o.address = Some(a);
    }
    Ok(o)
}
