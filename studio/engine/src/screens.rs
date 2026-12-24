//! Every screen, step and dialog the app can show, read from the source: the
//! `Route` list and the `if …` in front of each screen's element.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use syn::visit::{self, Visit};

use crate::project::{Project, Result, StudioError};
use crate::slint_tree::{Tree, Wrap};

/// A state the app must be in: `CreateBridge`, `step`, `= 3`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    pub global: String,
    pub prop: String,
    /// A number, `true`, `false`, `Route.x`, or `"…"` for any text.
    pub value: String,
}

/// One place Studio can jump to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Screen {
    /// `start`, `create-setup/step-2`, `dashboard/receive-picker`.
    pub id: String,
    pub title: String,
    /// `main`, `step`, `dialog` or `old` (a stand-in page no start screen
    /// button opens).
    pub kind: String,
    /// The route's name in the source (`create-setup`).
    pub route: String,
    /// Where its element is.
    pub address: String,
    pub needs: Vec<Need>,
    /// Nothing is built there yet: the app shows a line that says so.
    #[serde(default)]
    pub empty: bool,
    /// One of Your screens: made in Studio, kept in its own folder.
    #[serde(default)]
    pub yours: bool,
    /// Whether it is a funds screen (SP-5); `None` in a project from before
    /// the split, which has no lists.
    #[serde(default)]
    pub funds: Option<bool>,
}

fn kebab(s: &str) -> String {
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                o.push('-');
            }
            o.push(c.to_ascii_lowercase());
        } else {
            o.push(c);
        }
    }
    o
}

fn words(type_name: &str) -> String {
    let t = type_name.trim_start_matches("Sl");
    let s = kebab(t).replace('-', " ");
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// What the Rust source says about routes and steps.
#[derive(Default)]
struct Names {
    /// Rust variant to label.
    labels: BTreeMap<String, String>,
    /// Rust variant to Slint name.
    ui: BTreeMap<String, String>,
    /// Constants that list step titles.
    lists: BTreeMap<String, Vec<String>>,
    at: String,
    consts: BTreeMap<String, String>,
    file: String,
}

fn last(p: &syn::Path) -> String {
    p.segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

impl<'a> Visit<'a> for Names {
    fn visit_item_fn(&mut self, i: &'a syn::ItemFn) {
        self.at = i.sig.ident.to_string();
        visit::visit_item_fn(self, i);
        self.at.clear();
    }
    fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
        self.at = i.sig.ident.to_string();
        visit::visit_impl_item_fn(self, i);
        self.at.clear();
    }
    fn visit_item_const(&mut self, i: &'a syn::ItemConst) {
        let name = i.ident.to_string();
        match &*i.expr {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) => {
                self.consts.insert(name, s.value());
            }
            syn::Expr::Array(a) if name.ends_with("STEP_TITLES") => {
                let v = a
                    .elems
                    .iter()
                    .filter_map(|e| match e {
                        syn::Expr::Lit(syn::ExprLit {
                            lit: syn::Lit::Str(s),
                            ..
                        }) => Some(s.value()),
                        _ => None,
                    })
                    .collect();
                self.lists.insert(format!("{}:{name}", self.file), v);
            }
            _ => {}
        }
    }
    fn visit_arm(&mut self, a: &'a syn::Arm) {
        if let syn::Pat::Path(p) = &a.pat {
            let v = last(&p.path);
            match (&*self.at, &*a.body) {
                (
                    "label",
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(s),
                        ..
                    }),
                ) => {
                    self.labels.insert(v, s.value());
                }
                ("label", syn::Expr::Path(p)) => {
                    self.labels.insert(v, format!("\0{}", last(&p.path)));
                }
                ("to_ui", syn::Expr::Path(p)) => {
                    self.ui.insert(v, kebab(&last(&p.path)));
                }
                _ => {}
            }
        }
        visit::visit_arm(self, a);
    }
}

fn names(p: &Project) -> Result<Names> {
    let mut n = Names::default();
    for f in &p.manifest().screens.name_files {
        let Ok(src) = p.read(f) else { continue };
        let ast = syn::parse_file(&src)
            .map_err(|e| StudioError(format!("{f} does not read as Rust: {e}")))?;
        n.file = f.clone();
        n.visit_file(&ast);
    }
    Ok(n)
}

/// The `a && b` parts of a condition, as states to reach. None for an `||` or
/// anything that is not a plain state.
pub fn needs(cond: &str) -> Vec<Need> {
    let mut out = vec![];
    for atom in cond.split("&&") {
        let a = atom.trim().trim_matches(['(', ')']);
        if a.contains("||") {
            continue;
        }
        let (neg, a) = a.strip_prefix('!').map_or((false, a), |a| (true, a.trim()));
        let (left, value) = if let Some((l, r)) = a.split_once("==") {
            (l.trim(), r.trim().to_owned())
        } else if let Some((l, r)) = a.split_once("!=") {
            if r.trim() != "\"\"" {
                continue;
            }
            (l.trim(), "\"…\"".to_owned())
        } else {
            (a, (!neg).to_string())
        };
        if let Some((g, p)) = left.split_once('.')
            && g.chars().next().is_some_and(char::is_uppercase)
            && p.chars().all(|c| c.is_alphanumeric() || c == '-')
        {
            out.push(Need {
                global: g.into(),
                prop: p.into(),
                value,
            });
        }
    }
    out
}

/// Every place, in the app's own order.
pub fn list(p: &Project, t: &Tree) -> Result<Vec<Screen>> {
    let n = names(p)?;
    let mut out: Vec<Screen> = vec![];
    let Some(app) = t.comp_named("AppWindow") else {
        return Ok(out);
    };
    // Which AppWindow branch shows each route.
    let top: Vec<usize> = {
        let mut v = vec![];
        for e in t.subtree(t.comps[app].root) {
            if t.elems[e].wrap == Wrap::If {
                v.push(e);
            }
        }
        v
    };
    let cond = |e: usize| {
        t.elems[e]
            .cond
            .as_ref()
            .map(|c| t.text(&t.elems[e].file, c).to_owned())
            .unwrap_or_default()
    };
    let mentions = |c: &str, r: &str| {
        c.match_indices(&format!("== Route.{r}"))
            .any(|(i, m)| !c[i + m.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '-'))
    };
    let variants: Vec<String> = route_order(p)?;
    let panel = t.comp_named("ContentPanel").or_else(|| {
        t.comps.iter().position(|c| {
            c.file == t.base.ui.router
                && t.elems[c.root]
                    .children
                    .iter()
                    .any(|&e| mentions(&cond(e), "overview"))
        })
    });
    for v in &variants {
        let route = n.ui.get(v).cloned().unwrap_or_else(|| kebab(v));
        let mut title = n.labels.get(v).cloned().unwrap_or_else(|| words(v));
        if let Some(c) = title.strip_prefix('\0') {
            title = n.consts.get(c).cloned().unwrap_or_else(|| words(v));
        }
        let hit = top.iter().copied().find(|&e| {
            let c = cond(e);
            c.starts_with("ShellBridge.route ==") && mentions(&c, &route)
        });
        let old = hit.is_none();
        let hit = hit.or_else(|| {
            panel.and_then(|c| {
                t.elems[t.comps[c].root]
                    .children
                    .iter()
                    .copied()
                    .find(|&e| mentions(&cond(e), &route))
            })
        });
        let address = hit
            .map(|e| t.address(screen_element(t, e)))
            .unwrap_or_default();
        out.push(Screen {
            id: route.clone(),
            title: if old {
                format!("{title} (old page)")
            } else {
                title
            },
            kind: if old { "old" } else { "main" }.into(),
            route: route.clone(),
            empty: hit
                .is_some_and(|e| t.elems[screen_element(t, e)].type_name == "PlaceholderScreen"),
            yours: hit.is_some_and(|e| {
                t.comp_of(screen_element(t, e))
                    .is_some_and(|c| t.base.in_yours(&t.comps[c].file))
            }),
            address,
            needs: vec![],
            funds: None,
        });
        if old {
            continue;
        }
        let Some(hit) = hit else { continue };
        // A step or a dialog inside this screen. The branch that serves many
        // routes lists its parts once, under its first route.
        if out
            .iter()
            .filter(|s| s.kind == "main")
            .any(|s| s.route != route && mentions(&cond(hit), &s.route))
        {
            continue;
        }
        let mut seen = HashSet::new();
        let mut todo = vec![hit];
        while let Some(e) = todo.pop() {
            if !seen.insert(e) {
                continue;
            }
            let el = &t.elems[e];
            if el.wrap == Wrap::If && e != hit {
                sub(t, &n, &route, e, &cond(e), &mut out);
            }
            let mut kids = el.children.clone();
            if let Some(c) = t.comp_of(e)
                && (t.comps[c].name.ends_with("Screen") || t.comps[c].name.ends_with("Panel"))
            {
                kids.push(t.comps[c].root);
            }
            todo.extend(kids.into_iter().rev());
        }
    }
    // The screens of the registry (SP-6): they have no route in the source.
    for (id, e) in crate::yours::registry(t) {
        let Some(c) = t.comp_of(e) else { continue };
        out.push(Screen {
            title: crate::yours::title_of(&t.files[&t.comps[c].file].text, &id),
            kind: "main".into(),
            route: id.clone(),
            id,
            address: t.address(e),
            needs: vec![],
            empty: false,
            yours: true,
            funds: None,
        });
    }
    // The dialogs over every screen.
    for &e in &t.elems[t.comps[app].root].children {
        let c = cond(e);
        if t.elems[e].wrap != Wrap::If || c.contains("!= Route.") {
            continue;
        }
        let ty = &t.elems[e].type_name;
        if ["StartScreen", "PageKeys"].contains(&ty.as_str()) || ty.ends_with("Layout") {
            continue;
        }
        if t.comp_of(e)
            .is_some_and(|c| t.comps[c].file == p.manifest().ui.yours_host)
        {
            continue;
        }
        let route = variants
            .iter()
            .map(|v| n.ui.get(v).cloned().unwrap_or_else(|| kebab(v)))
            .find(|r| mentions(&c, r))
            .unwrap_or_default();
        out.push(Screen {
            id: format!("dialog/{}", kebab(ty.trim_start_matches("Sl"))),
            title: words(ty),
            kind: "dialog".into(),
            route,
            address: t.address(e),
            needs: needs(&c)
                .into_iter()
                .filter(|n| n.prop != "route")
                .collect(),
            empty: false,
            yours: false,
            funds: None,
        });
    }
    if !p.look_only() {
        mark(p, t, &mut out);
    }
    Ok(out)
}

/// The `funds` of every screen (SP-5): by the manifest's list; never for a
/// screen of yours; for a copy, that of its source. A promoted screen is one of
/// the app's own, and so is judged by the lists.
fn mark(p: &Project, t: &Tree, all: &mut [Screen]) {
    let lists = &p.manifest().funds;
    // An id that only `not_screens` leaves out: in both lists, or in none, it
    // is a funds screen.
    let by_list = |id: &str| {
        lists.screens.iter().any(|s| s == id) || !lists.not_screens.iter().any(|s| s == id)
    };
    let marks: Vec<bool> = all
        .iter()
        .map(|s| {
            let own = |s: &Screen| !s.yours || !crate::yours::registered(t, &s.route);
            if own(s) {
                return by_list(&s.id);
            }
            let Some(c) = t.find(&s.address).ok().and_then(|e| t.comp_of(e)) else {
                // Its source cannot be found: it keeps the mark.
                return true;
            };
            match crate::yours::copy_in(&t.files[&t.comps[c].file].text) {
                None => false,
                Some(of) => match all.iter().find(|x| x.id == of.original) {
                    Some(source) if !own(source) => false,
                    _ => by_list(&of.original),
                },
            }
        })
        .collect();
    for (s, funds) in all.iter_mut().zip(marks) {
        s.funds = Some(funds);
    }
}

/// Refuses the first screen of the app that neither funds list names. `p`
/// reads the base commit.
pub(crate) fn classified(p: &Project) -> Result<()> {
    let lists = &p.manifest().funds;
    let t = Tree::load(p)?;
    for s in list(p, &t)? {
        let named = |l: &[String]| l.contains(&s.id);
        if !s.yours && !named(&lists.screens) && !named(&lists.not_screens) {
            return Err(StudioError(format!(
                "The base does not say whether screen {} is a funds screen. (studio-base.toml, [funds])",
                s.id
            )));
        }
    }
    Ok(())
}

/// The element that is the screen: past the key handler that wraps it.
pub fn screen_element(t: &Tree, e: usize) -> usize {
    t.subtree(e)
        .into_iter()
        .find(|&x| {
            let n = &t.elems[x].type_name;
            (n.ends_with("Screen") || n.ends_with("Entry")) && t.comp_of(x).is_some()
        })
        .unwrap_or(e)
}

fn sub(t: &Tree, n: &Names, route: &str, e: usize, c: &str, out: &mut Vec<Screen>) {
    let ty = t.elems[e].type_name.clone();
    let mut c = c.to_owned();
    // A named part's property that only passes on a bridge's.
    for x in t.elems.iter().filter(|x| x.file == t.elems[e].file) {
        let Some(id) = &x.name else { continue };
        for b in &x.binds {
            let full = format!("{id}.{}", b.name);
            let v = t.text(&x.file, &b.value);
            if c.contains(&full) && v.contains("Bridge.") && !v.contains(' ') {
                c = c.replace(&full, v.trim_end_matches(';'));
            }
        }
    }
    let needs = needs(&c);
    let parent = out
        .iter()
        .find(|s| s.id == route)
        .map(|s| s.title.clone())
        .unwrap_or_default();
    let step = needs
        .iter()
        .find(|n| n.prop == "step" && n.value.parse::<usize>().is_ok());
    let (id, title, kind) = if let Some(s) = step {
        let i: usize = s.value.parse().unwrap_or(0);
        let bmo = needs.iter().any(|n| n.prop == "bmo" && n.value == "true");
        let list = if route == "restore" {
            n.lists.iter().find(|(k, _)| k.contains("restore/"))
        } else if route == "create-setup" {
            n.lists.iter().find(|(k, _)| {
                k.ends_with(if bmo || i == 1 {
                    ":BMO_STEP_TITLES"
                } else {
                    "create/texts.rs:STEP_TITLES"
                })
            })
        } else {
            None
        };
        let name = list
            .and_then(|(_, l)| l.get(i.wrapping_sub(1)))
            .cloned()
            .unwrap_or_else(|| words(&ty));
        let extra: String = needs
            .iter()
            .filter(|n| n.prop != "step" && n.prop != "bmo" && n.value == "true")
            .map(|n| format!(" ({})", n.prop.trim_end_matches("-open").replace('-', " ")))
            .collect();
        let path = if bmo { "own-step" } else { "step" };
        let how = if bmo {
            ", Build my own"
        } else if route == "create-setup" && i > 1 {
            ", from a preset"
        } else {
            ""
        };
        (
            format!("{route}/{path}-{i}"),
            format!("{parent}{how}: step {i}, {name}{extra}"),
            "step",
        )
    } else if ty == "Modal" || ty == "OverviewPage" || ty == "PublicKitViewer" || ty == "OrderMenu"
    {
        let what = needs
            .iter()
            .find(|n| n.value != "false")
            .map(|n| n.prop.trim_end_matches("-open").to_owned())
            .unwrap_or_default();
        let name = if ty == "Modal" {
            format!("{what} dialog")
        } else {
            words(&ty)
        };
        (
            format!("{route}/{}", kebab(&name.replace(' ', "-")).to_lowercase()),
            format!("{parent}: {}", name.to_lowercase()),
            "dialog",
        )
    } else {
        return;
    };
    let mut uid = id.clone();
    let mut k = 1;
    while out.iter().any(|s| s.id == uid) {
        k += 1;
        uid = format!("{id}-{}", (b'a' + k - 1) as char);
    }
    out.push(Screen {
        id: uid,
        title,
        kind: kind.into(),
        route: route.into(),
        address: t.address(e),
        needs,
        empty: false,
        yours: false,
        funds: None,
    });
}

/// `Route`'s variants in declaration order.
fn route_order(p: &Project) -> Result<Vec<String>> {
    let f = &p.manifest().screens.route_file;
    let ast = syn::parse_file(&p.read(f)?)
        .map_err(|e| StudioError(format!("{f} does not read as Rust: {e}")))?;
    Ok(ast
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Enum(e) if e.ident == "Route" => {
                Some(e.variants.iter().map(|v| v.ident.to_string()).collect())
            }
            _ => None,
        })
        .unwrap_or_default())
}

/// The screens an element shows on, and whether it is in the app's own frame,
/// so on every screen.
pub fn showing(t: &Tree, screens: &[Screen], e: usize) -> (Vec<String>, bool) {
    let (on, every) = shown_on(t, screens, e);
    let mut v: Vec<String> = on.iter().map(|s| s.title.clone()).collect();
    v.dedup();
    (v, every)
}

/// The same, as the screens themselves.
pub(crate) fn shown_on<'a>(t: &Tree, screens: &'a [Screen], e: usize) -> (Vec<&'a Screen>, bool) {
    let mut at: std::collections::HashMap<usize, Vec<&Screen>> = Default::default();
    for s in screens.iter().filter(|s| !s.address.is_empty()) {
        if let Ok(e) = t.find(&s.address) {
            at.entry(e).or_default().push(s);
        }
    }
    let app = t.comp_named("AppWindow");
    let (mut found, mut every) = (vec![], false);
    let (mut seen, mut todo) = (HashSet::new(), vec![e]);
    while let Some(e) = todo.pop() {
        if !seen.insert(e) {
            continue;
        }
        if let Some(s) = at.get(&e) {
            found.extend(s.iter().copied());
            // A step is inside its screen: the step says it better.
            continue;
        }
        match t.elems[e].parent {
            Some(p) => todo.push(p),
            None if Some(t.elems[e].comp) == app => every = true,
            None => todo.extend(t.uses(t.elems[e].comp)),
        }
    }
    let on = screens
        .iter()
        .filter(|s| found.iter().any(|f| f.id == s.id))
        .collect();
    (on, every)
}

/// "This changes on 12 screens: …", for a part that is in more than one place.
pub fn spread(p: &Project, t: &Tree, address: &str) -> Option<String> {
    let e = t.find(address).ok()?;
    let (on, every) = showing(t, &list(p, t).ok()?, e);
    let frame = if every {
        " and in the frame around every screen"
    } else {
        ""
    };
    if every && on.is_empty() {
        return Some("This changes in the frame around every screen".into());
    }
    if on.len() < 2 && !every {
        let n = t.uses(t.elems[e].comp).len();
        let on = on.first()?;
        return (n > 1).then(|| format!("This changes in {n} places on {on}"));
    }
    let more = match on.len() {
        0..=4 => String::new(),
        n => format!("; and {} more", n - 4),
    };
    Some(format!(
        "This changes on {} screen{}{frame}: {}{more}",
        on.len(),
        if on.len() == 1 { "" } else { "s" },
        on[..on.len().min(4)].join("; ")
    ))
}

/// "The picture will show in 3 places on 1 screen: …", for a picture put at the
/// element `e`: what the Art tab says before the press.
pub fn picture_shows(t: &Tree, all: &[Screen], e: usize) -> String {
    let (on, every) = showing(t, all, e);
    if every {
        return "The picture will show in the frame around every screen.".into();
    }
    let ends: Vec<(usize, usize)> = (all.iter().filter(|s| !s.address.is_empty()))
        .filter_map(|s| t.find(&s.address).ok())
        .fold(vec![], |mut v: Vec<(usize, usize)>, e| {
            match v.iter_mut().find(|x| x.0 == e) {
                Some(x) => x.1 += 1,
                None => v.push((e, 1)),
            }
            v
        });
    let (mut places, mut listed) = (0, false);
    // Each way out from the part to a screen is a place; no way is longer than
    // the parts are deep.
    let mut todo = vec![(e, 0)];
    while let Some((e, deep)) = todo.pop().filter(|_| places < 999) {
        listed |= t.elems[e].wrap == crate::slint_tree::Wrap::For;
        if let Some(x) = ends.iter().find(|x| x.0 == e) {
            places += x.1;
        } else if let Some(p) = t.elems[e].parent {
            todo.push((p, deep));
        } else if deep < 20 {
            todo.extend(t.uses(t.elems[e].comp).into_iter().map(|u| (u, deep + 1)));
        }
    }
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let more = match on.len() {
        0..=4 => String::new(),
        n => format!("; and {} more", n - 4),
    };
    let list = if listed {
        " In a list it shows once for every entry."
    } else {
        ""
    };
    if on.is_empty() {
        return "No screen of the list shows this part, so none will show the picture.".into();
    }
    format!(
        "The picture will show in {} on {}: {}{more}.{list}",
        count(places.max(on.len()), "place"),
        count(on.len(), "screen"),
        on[..on.len().min(4)].join("; ")
    )
}

/// The screens a button can open, in the order the part panel lists them:
/// Your screens first (the ones a holder wires most), then the originals.
pub fn button_targets(all: &[Screen]) -> Vec<&Screen> {
    let can = |s: &&Screen| s.kind == "main" || s.kind == "old";
    let (mine, rest): (Vec<&Screen>, Vec<&Screen>) = all.iter().filter(can).partition(|s| s.yours);
    mine.into_iter().chain(rest).collect()
}
