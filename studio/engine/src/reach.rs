//! How each screen is reached: which control on which screen opens it. Read
//! from the source by following each button's handler through the screens'
//! callbacks and the program's own functions.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use i_slint_compiler::parser::{SyntaxKind, SyntaxNode};
use serde::Serialize;
use syn::visit::{self, Visit};

use crate::ops;
use crate::project::{Project, Result, StudioError};
use crate::screens::{self, Screen};
use crate::slint_tree::{Tree, Wrap};

/// One way to a screen.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Way {
    /// The screens the control is on.
    pub on: String,
    /// The control, in words.
    pub control: String,
    pub address: String,
    /// `direct`: the button itself opens it. `program`: the button starts
    /// work in the program, which can open it. `by hand`: written by a person,
    /// not read from the source.
    pub how: String,
}

/// A screen and its ways in; none means nothing in the source opens it.
#[derive(Clone, Debug, Serialize)]
pub struct Reach {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub ways: Vec<Way>,
    /// With no way in: what a button of the screen's name does instead.
    pub instead: Option<String>,
}

/// What some code does that can bring up a screen.
#[derive(Clone, Debug, Default)]
struct Does {
    /// Rust names of routes it opens by name.
    routes: BTreeSet<String>,
    /// It opens a route worked out elsewhere.
    picks: bool,
    /// Routes it names outside a `match` pattern.
    names: BTreeSet<String>,
    calls: BTreeSet<String>,
    /// `set_x(…)` and what it sets, when that is a plain value.
    sets: BTreeSet<(String, String)>,
    /// `3 => Route::Node` of a `match` on the number a control passes.
    arms: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Default)]
struct Program {
    /// (bridge, callback) to what its closure does.
    on: HashMap<(String, String), (String, Does)>,
    /// function name to (file, what it does, gives back a route)
    fns: HashMap<String, Vec<(String, Does, bool)>>,
}

struct Walk<'a> {
    out: &'a mut Program,
    file: String,
    stack: Vec<Does>,
    vars: HashMap<String, String>,
}

fn global_in(e: &syn::Expr) -> Option<String> {
    struct G(Option<String>);
    impl<'a> Visit<'a> for G {
        fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
            if m.method == "global"
                && let Some(t) = &m.turbofish
                && let Some(syn::GenericArgument::Type(syn::Type::Path(p))) = t.args.first()
            {
                self.0 = p.path.segments.last().map(|s| s.ident.to_string());
            }
            visit::visit_expr_method_call(self, m);
        }
    }
    let mut g = G(None);
    g.visit_expr(e);
    g.0
}

fn route_name(p: &syn::Path) -> Option<String> {
    let n = p.segments.len();
    (n >= 2 && p.segments[n - 2].ident == "Route").then(|| p.segments[n - 1].ident.to_string())
}

impl Walk<'_> {
    fn top(&mut self) -> Option<&mut Does> {
        self.stack.last_mut()
    }
    fn function(&mut self, name: String, sig: &syn::Signature, b: &syn::Block) {
        self.stack.push(Does::default());
        self.visit_block(b);
        let d = self.stack.pop().unwrap_or_default();
        let gives = matches!(&sig.output, syn::ReturnType::Type(_, t)
            if type_names(t).iter().any(|n| n == "Route"));
        self.out
            .fns
            .entry(name)
            .or_default()
            .push((self.file.clone(), d, gives));
    }
}

fn type_names(t: &syn::Type) -> Vec<String> {
    struct T(Vec<String>);
    impl<'a> Visit<'a> for T {
        fn visit_path_segment(&mut self, s: &'a syn::PathSegment) {
            self.0.push(s.ident.to_string());
            visit::visit_path_segment(self, s);
        }
    }
    let mut v = T(vec![]);
    v.visit_type(t);
    v.0
}

fn tests(a: &[syn::Attribute]) -> bool {
    a.iter().any(|a| {
        a.path().is_ident("test")
            || a.path().is_ident("cfg")
                && a.meta
                    .require_list()
                    .is_ok_and(|l| l.tokens.to_string().contains("test"))
    })
}

impl<'a> Visit<'a> for Walk<'_> {
    fn visit_item_mod(&mut self, i: &'a syn::ItemMod) {
        if !tests(&i.attrs) {
            visit::visit_item_mod(self, i);
        }
    }
    fn visit_item_fn(&mut self, i: &'a syn::ItemFn) {
        if !tests(&i.attrs) {
            self.function(i.sig.ident.to_string(), &i.sig, &i.block);
        }
    }
    fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
        if !tests(&i.attrs) {
            self.function(i.sig.ident.to_string(), &i.sig, &i.block);
        }
    }
    fn visit_local(&mut self, l: &'a syn::Local) {
        if let (syn::Pat::Ident(n), Some(init)) = (&l.pat, &l.init)
            && let Some(g) = global_in(&init.expr)
        {
            self.vars.insert(n.ident.to_string(), g);
        }
        visit::visit_local(self, l);
    }
    fn visit_expr_path(&mut self, p: &'a syn::ExprPath) {
        if let (Some(r), Some(d)) = (route_name(&p.path), self.top()) {
            d.names.insert(r);
        }
    }
    fn visit_arm(&mut self, a: &'a syn::Arm) {
        if let syn::Pat::Lit(l) = &a.pat
            && let syn::Lit::Int(n) = &l.lit
            && let syn::Expr::Path(p) = &*a.body
            && let (Some(r), Some(d)) = (route_name(&p.path), self.top())
        {
            d.arms.entry(n.to_string()).or_default().insert(r);
        }
        visit::visit_arm(self, a);
    }
    fn visit_expr_assign(&mut self, a: &'a syn::ExprAssign) {
        if let syn::Expr::Field(f) = &*a.left
            && matches!(&f.member, syn::Member::Named(n) if n == "route")
        {
            self.opens(&a.right);
        }
        visit::visit_expr_assign(self, a);
    }
    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        if let syn::Expr::Path(p) = &*c.func
            && let Some(s) = p.path.segments.last()
            && let Some(d) = self.top()
        {
            d.calls.insert(s.ident.to_string());
        }
        visit::visit_expr_call(self, c);
    }
    fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
        let name = m.method.to_string();
        if ["navigate", "invoke_navigate"].contains(&name.as_str())
            && let Some(a) = m.args.first()
        {
            self.opens(a);
        }
        if let Some(cb) = name.strip_prefix("on_")
            && let Some(syn::Expr::Closure(c)) = m.args.first()
        {
            let g = global_in(&m.receiver)
                .or_else(|| match &*m.receiver {
                    syn::Expr::Path(p) => p
                        .path
                        .get_ident()
                        .and_then(|i| self.vars.get(&i.to_string()).cloned()),
                    _ => None,
                })
                .unwrap_or_default();
            self.stack.push(Does::default());
            self.visit_expr(&c.body);
            let d = self.stack.pop().unwrap_or_default();
            self.out
                .on
                .insert((g, cb.replace('_', "-")), (self.file.clone(), d));
            self.visit_expr(&m.receiver);
            return;
        }
        let plain = m.args.first().map(|a| match a {
            syn::Expr::Lit(l) => match &l.lit {
                syn::Lit::Bool(b) => b.value.to_string(),
                syn::Lit::Int(i) => i.to_string(),
                _ => "…".into(),
            },
            _ => "…".into(),
        });
        if let Some(d) = self.top() {
            match (name.strip_prefix("set_"), plain) {
                (Some(p), Some(v)) if m.args.len() == 1 => {
                    d.sets.insert((p.replace('_', "-"), v));
                }
                _ => {}
            }
            d.calls.insert(name);
        }
        visit::visit_expr_method_call(self, m);
    }
}

impl Walk<'_> {
    fn opens(&mut self, a: &syn::Expr) {
        struct R(Vec<String>);
        impl<'a> Visit<'a> for R {
            fn visit_path(&mut self, p: &'a syn::Path) {
                self.0.extend(route_name(p));
            }
        }
        let mut r = R(vec![]);
        r.visit_expr(a);
        if let Some(d) = self.top() {
            if r.0.is_empty() {
                d.picks = true;
            }
            d.routes.extend(r.0);
        }
    }
}

fn program(p: &Project) -> Result<Program> {
    fn files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let f = e.path();
            if f.is_dir() {
                files(&f, out);
            } else if f.extension().is_some_and(|x| x == "rs") {
                out.push(f);
            }
        }
    }
    let mut out = Program::default();
    let words = &p.manifest().words;
    for d in &words.dirs {
        let mut fs = vec![];
        files(&p.path(d), &mut fs);
        fs.sort();
        for f in fs {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            // Test and picture helpers open screens the app itself does not.
            if words.skip_reach.iter().any(|s| *s == name) {
                continue;
            }
            let src = std::fs::read_to_string(&f)?;
            let ast = syn::parse_file(&src)
                .map_err(|e| StudioError(format!("{} does not read as Rust: {e}", f.display())))?;
            Walk {
                out: &mut out,
                file: f.to_string_lossy().into_owned(),
                stack: vec![],
                vars: HashMap::new(),
            }
            .visit_file(&ast);
        }
    }
    Ok(out)
}

impl Program {
    /// Everything code can do, through the functions it calls.
    fn all(&self, file: &str, d: &Does) -> (BTreeSet<String>, BTreeSet<(String, String)>) {
        let mut routes = BTreeSet::new();
        let mut sets = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut todo = vec![(file.to_owned(), d.clone(), 0)];
        while let Some((file, d, depth)) = todo.pop() {
            routes.extend(d.routes.iter().cloned());
            sets.extend(d.sets.iter().cloned());
            if d.picks && d.names.len() <= 10 {
                routes.extend(d.names.iter().cloned());
            }
            if depth >= 6 {
                continue;
            }
            for c in &d.calls {
                let Some(all) = self.fns.get(c) else { continue };
                let here: Vec<_> = all.iter().filter(|f| f.0 == file).collect();
                let pick: Vec<_> = if !here.is_empty() {
                    here
                } else if all.len() == 1 {
                    all.iter().collect()
                } else {
                    continue;
                };
                for (f, x, gives) in pick {
                    // (A list of every route is a translation, not a choice.)
                    if d.picks && *gives && x.names.len() <= 10 {
                        routes.extend(x.names.iter().cloned());
                    }
                    if seen.insert((f.clone(), c.clone())) {
                        todo.push((f.clone(), x.clone(), depth + 1));
                    }
                }
            }
        }
        (routes, sets)
    }
}

fn kebab(s: &str) -> String {
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            o.push('-');
        }
        o.push(c.to_ascii_lowercase());
    }
    o
}

/// What a control leads to.
#[derive(Default)]
struct Leads {
    direct: BTreeSet<String>,
    program: BTreeSet<String>,
    sets: BTreeSet<(String, String, String)>,
    program_sets: BTreeSet<(String, String)>,
}

struct Reader<'a> {
    t: &'a Tree,
    prog: &'a Program,
    screens: &'a [Screen],
    by_elem: HashMap<usize, usize>,
    memo: HashMap<usize, BTreeSet<String>>,
}

fn squeeze(n: &SyntaxNode) -> String {
    n.text().to_string().split_whitespace().collect()
}

impl Reader<'_> {
    fn lead(
        &self,
        e: usize,
        body: &SyntaxNode,
        arg: Option<&str>,
        out: &mut Leads,
        seen: &mut HashSet<(usize, String)>,
    ) {
        let t = self.t;
        let comp = t.elems[e].comp;
        let root = t.comps[comp].root;
        let rname = t.elems[root].name.clone();
        for n in body.descendants() {
            match n.kind() {
                SyntaxKind::FunctionCallExpression => {
                    let s = squeeze(&n);
                    let Some((f, args)) = s.split_once('(') else {
                        continue;
                    };
                    let args = args.trim_end_matches(')');
                    let Some((who, cb)) = f.split_once('.') else {
                        continue;
                    };
                    let arg = match args.parse::<u32>() {
                        Ok(_) => Some(args),
                        Err(_) if args.is_empty() => None,
                        Err(_) => arg,
                    };
                    let open = f == crate::yours::OPEN_CALL;
                    if f == "ShellBridge.navigate"
                        || f == crate::yours::LEAVE_CALL
                        || f == crate::yours::ROUTES_OPEN
                        || open
                    {
                        if let Some(r) = args.strip_prefix("Route.") {
                            out.direct.insert(r.to_owned());
                        } else if open
                            && let Some(id) =
                                args.strip_prefix('"').and_then(|a| a.strip_suffix('"'))
                        {
                            out.direct.insert(id.to_owned());
                        }
                        continue;
                    }
                    let own = who == "root" || Some(who) == rname.as_deref();
                    if own
                        && let Some((_, b)) = t.elems[root].functions.iter().find(|(n, _)| n == cb)
                    {
                        if seen.insert((comp, cb.to_owned())) {
                            self.lead(root, b, arg, out, seen);
                        }
                        continue;
                    }
                    if own && t.elems[root].callbacks.iter().any(|c| c == cb) {
                        if !seen.insert((comp, cb.to_owned())) {
                            continue;
                        }
                        for u in t.uses(comp) {
                            for h in t.elems[u].handlers.iter().filter(|h| h.name == cb) {
                                self.lead(u, &h.node, arg, out, seen);
                            }
                        }
                        if t.comps[comp].name == "AppWindow" {
                            self.rust("", cb, arg, out);
                        }
                        continue;
                    }
                    if who.ends_with("Bridge") {
                        self.rust(who, cb, arg, out);
                    }
                }
                SyntaxKind::SelfAssignment => {
                    let s = squeeze(&n);
                    if let Some((l, v)) = s.split_once('=')
                        && let Some((g, p)) = l.split_once('.')
                    {
                        out.sets.insert((g.into(), p.into(), v.into()));
                    }
                }
                _ => {}
            }
        }
    }

    fn rust(&self, bridge: &str, cb: &str, arg: Option<&str>, out: &mut Leads) {
        let Some((file, d)) = self.prog.on.get(&(bridge.to_owned(), cb.to_owned())) else {
            return;
        };
        if let Some(r) = arg.and_then(|a| d.arms.get(a)) {
            out.direct.extend(r.iter().map(|r| kebab(r)));
            return;
        }
        let (routes, sets) = self.prog.all(file, d);
        out.program.extend(routes.iter().map(|r| kebab(r)));
        out.program_sets.extend(sets);
    }

    /// The screens an element shows on, by title.
    fn on(&mut self, e: usize, depth: usize) -> BTreeSet<String> {
        let t = self.t;
        let mut at = e;
        loop {
            if let Some(&s) = self.by_elem.get(&at) {
                return BTreeSet::from([self.screens[s].title.clone()]);
            }
            if t.elems[at].wrap == Wrap::If
                && let Some(c) = &t.elems[at].cond
            {
                let c = t.text(&t.elems[at].file, c);
                if c.contains("!= Route.") && !c.contains("== Route.") {
                    return BTreeSet::from(["the old pages".to_owned()]);
                }
                let hit: BTreeSet<String> = self
                    .screens
                    .iter()
                    .filter(|s| s.kind == "main" || s.kind == "old")
                    .filter(|s| {
                        c.match_indices(&format!("== Route.{}", s.route))
                            .any(|(i, m)| {
                                !c[i + m.len()..]
                                    .starts_with(|c: char| c.is_alphanumeric() || c == '-')
                            })
                    })
                    .map(|s| s.title.clone())
                    .collect();
                if !hit.is_empty() {
                    return hit;
                }
            }
            match t.elems[at].parent {
                Some(p) => at = p,
                None => break,
            }
        }
        let c = t.elems[at].comp;
        if t.comps[c].name == "AppWindow" {
            return BTreeSet::from(["every screen".to_owned()]);
        }
        if let Some(m) = self.memo.get(&c) {
            return m.clone();
        }
        if depth > 20 {
            return BTreeSet::new();
        }
        self.memo.insert(c, BTreeSet::new());
        let mut out = BTreeSet::new();
        for u in t.uses(c) {
            out.extend(self.on(u, depth + 1));
        }
        self.memo.insert(c, out.clone());
        out
    }
}

/// The ways in to every screen.
pub fn reach(p: &Project, t: &Tree) -> Result<Vec<Reach>> {
    let screens = screens::list(p, t)?;
    let prog = program(p)?;
    let mut r = Reader {
        t,
        prog: &prog,
        screens: &screens,
        by_elem: screens
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.address.is_empty())
            .filter_map(|(i, s)| Some((t.find(&s.address).ok()?, i)))
            .collect(),
        memo: HashMap::new(),
    };
    let mut found: BTreeMap<String, BTreeSet<Way>> = BTreeMap::new();
    for e in 0..t.elems.len() {
        if hidden_around(t, e) {
            continue;
        }
        for h in &t.elems[e].handlers {
            if !["clicked", "activated", "picked", "pressed", "chosen"].contains(&h.name.as_str()) {
                continue;
            }
            // `picked` on a part of ours only passes its own controls on.
            if h.name == "picked" && t.comp_of(e).is_some() {
                continue;
            }
            let body = squeeze(&h.node);
            // A shared button passing its own press on: its uses count.
            if ["clicked", "activated", "picked", "pressed", "chosen"]
                .iter()
                .any(|c| {
                    body.split_once(&format!("root.{c}("))
                        .is_some_and(|(_, a)| !a.starts_with(|c: char| c.is_ascii_digit()))
                })
            {
                continue;
            }
            let mut l = Leads::default();
            r.lead(e, &h.node, None, &mut l, &mut HashSet::new());
            let on = r.on(e, 0);
            if on.is_empty() {
                continue;
            }
            let on = on.into_iter().collect::<Vec<_>>();
            let on = if on.len() > 4 {
                format!("{} and {} more", on[..3].join(", "), on.len() - 3)
            } else {
                on.join(", ")
            };
            let way = |how: &str| Way {
                on: on.clone(),
                control: ops::title(t, e),
                address: t.address(e),
                how: how.into(),
            };
            for s in &screens {
                let how = match s.kind.as_str() {
                    "main" | "old" => {
                        if l.direct.contains(&s.route) {
                            "direct"
                        } else if l.program.contains(&s.route) {
                            "program"
                        } else {
                            continue;
                        }
                    }
                    _ => {
                        let Some(n) = s
                            .needs
                            .iter()
                            .find(|n| n.prop != "step" && n.value != "false")
                        else {
                            continue;
                        };
                        if s.kind == "step" {
                            continue;
                        }
                        let v = |v: &str| v == n.value || (n.value == "\"…\"" && v != "\"\"");
                        if l.sets
                            .iter()
                            .any(|(g, p, x)| *g == n.global && *p == n.prop && v(x))
                        {
                            "direct"
                        } else if l
                            .program_sets
                            .iter()
                            .any(|(p, x)| *p == n.prop && (v(x) || x == "…"))
                        {
                            "program"
                        } else {
                            continue;
                        }
                    }
                };
                found.entry(s.id.clone()).or_default().insert(way(how));
            }
        }
    }
    let mut out: Vec<Reach> = vec![];
    for s in &screens {
        let mut ways: Vec<Way> = found
            .remove(&s.id)
            .unwrap_or_default()
            .into_iter()
            .collect();
        ways.sort_by_key(|w| (w.how != "direct", w.on.clone(), w.control.clone()));
        ways.dedup_by(|a, b| a.on == b.on && a.control == b.control);
        if s.kind == "step" {
            // Steps follow each other inside the program's own state, which
            // is not written as a button opening a screen.
            let n = s
                .needs
                .iter()
                .find(|n| n.prop == "step")
                .and_then(|n| n.value.parse::<u32>().ok());
            ways.push(Way {
                on: if n == Some(1) {
                    "any way in to this flow".into()
                } else {
                    format!("step {}", n.unwrap_or(1) - 1)
                },
                control: if n == Some(1) {
                    "it opens here".into()
                } else {
                    "Continue".into()
                },
                address: String::new(),
                how: "by hand".into(),
            });
        }
        if s.route == "start" && s.kind == "main" {
            ways.insert(
                0,
                Way {
                    on: "the app".into(),
                    control: "opens here".into(),
                    address: String::new(),
                    how: "by hand".into(),
                },
            );
        }
        let instead = if ways.is_empty() {
            instead(&mut r, s)
        } else {
            None
        };
        out.push(Reach {
            id: s.id.clone(),
            title: s.title.clone(),
            kind: s.kind.clone(),
            ways,
            instead,
        });
    }
    Ok(out)
}

/// What a button does that is called like a screen it does not open.
fn instead(r: &mut Reader, s: &Screen) -> Option<String> {
    let t = r.t;
    let name = s.title.trim_end_matches(" (old page)").to_lowercase();
    let quoted = format!("\"{name}\"");
    let named = |e: &usize| {
        let e = *e;
        ops::clickable(t, e)
            && !hidden_around(t, e)
            && (t.elems[e].binds.iter())
                .any(|b| t.text(&t.elems[e].file, &b.value).to_lowercase() == quoted)
    };
    let all: Vec<usize> = (0..t.elems.len()).filter(named).collect();
    let b = *all.first()?;
    let i = t.elems[b]
        .handlers
        .iter()
        .position(|h| ["clicked", "activated", "pressed", "tapped", "chosen"].contains(&&*h.name));
    let does = i.map(|h| ops::press(t, b, h)).unwrap_or_default();
    let panel = r.screens.iter().find(|x| {
        x.kind == "dialog"
            && x.needs.iter().any(|n| {
                does.work
                    .iter()
                    .any(|w| *w == format!("{}.{} = {}", n.global, n.prop, n.value))
            })
    });
    let on: BTreeSet<String> = all.into_iter().flat_map(|b| r.on(b, 0)).collect();
    let on = if on.is_empty() {
        String::new()
    } else {
        format!(" on {}", on.into_iter().collect::<Vec<_>>().join(" and "))
    };
    let what = match panel {
        Some(d) => format!("opens the panel “{}”", d.title),
        None => "does something else".to_owned(),
    };
    Some(format!("the button “{}”{on} {what} instead", s.title))
}

/// Whether Studio hid the element or anything it is in.
fn hidden_around(t: &Tree, e: usize) -> bool {
    let mut at = Some(e);
    while let Some(x) = at {
        if ops::is_hidden(t, x) {
            return true;
        }
        at = t.elems[x].parent;
    }
    false
}
