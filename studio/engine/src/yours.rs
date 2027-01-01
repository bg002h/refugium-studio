//! Your screens: screens made in Studio. Each is a `.slint` file of its own in
//! `ui/yours/`, with one line in the registry of `ui/yours/host.slint` (SP-6),
//! so the app shows it and a normal build has it, with no change to the
//! program's text. The app's own pieces can be put on them, moved and deleted
//! there; the screens the app came with (Original screens) keep today's edits
//! only.
//!
//! Nothing here calls wallet code. A new screen's only program lines are the
//! navigation every screen has: its Back button goes back to the screen it was
//! opened from.

use std::ops::Range;

use i_slint_compiler::parser::SyntaxKind;
use serde::Serialize;

use crate::flags::Flag;
use crate::ops::{self, Change, Lay, Outcome, Shift};
use crate::project::{Project, Result, StudioError, err};
use crate::screens::{self, Screen};
use crate::slint_tree::{Tree, Wrap, trimmed};
use crate::zones::Manifest;

/// The folder of Your screens, in the UI folder.
pub const FOLDER: &str = "yours";
pub const FOLDER_SLASH: &str = "yours/";
/// Where a screen of yours keeps the screens its Back button goes back through.
pub const BACK_FILE: &str = "yours/back.slint";
/// The Back button's way back (phase 1 wrote it as `ShellBridge.navigate(YourScreens.back-to)`).
pub const BACK_TO: &str = "YourScreens.back-to";
/// What a button that opened a screen of yours wrote down first, in phase 1.
pub const BACK_SET: &str = "YourScreens.back-to =";
/// What a Back button does: go back one screen.
pub const BACK_CALL: &str = "YourScreens.back()";
/// What a button that opens a screen of yours calls, before the route.
pub const OPEN_CALL: &str = "YourScreens.open";
/// What a button of a screen of yours calls to open an original screen.
pub const LEAVE_CALL: &str = "YourScreens.leave";
/// How a promoted screen is opened, and how its Back button goes back.
pub const ROUTES_OPEN: &str = "YourRoutes.open";
pub const ROUTES_BACK: &str = "YourRoutes.back()";
/// What a registry line's condition starts with, before the id.
const SHOWN: &str = "YourScreens.current == ";
/// The comment the registry ends at; new lines go above it.
pub(crate) const REGISTRY_END: &str = "// studio-registry-end";
/// What the first line of a screen of yours holds around its title.
pub(crate) const TITLE_BEFORE: &str = "// Your screen “";
pub(crate) const TITLE_AFTER: &str = "”, made in Studio";
/// How many screens Back remembers.
pub const BACK_DEPTH: usize = 8;
/// The flag of a piece put in by Studio that does nothing.
pub const NO_CODE: &str = "no-code";
/// The flag of a button whose screen of yours was deleted.
pub const UNWIRED: &str = "unwired";
/// Why parts cannot be added to or deleted from an original screen.
pub const ORIGINAL: &str = "This is one of the Original screens: change its words, look, art and wiring, or hide parts. To add, delete or rearrange parts, make a copy: it goes under Your screens, looks the same and has no code behind it.";

/// What the Part tab says of a piece original screens share, on a screen of yours.
pub const OWN_COPY: &str = "Original screens use this piece too. A change made here gives this screen a copy of the piece of its own, so the original screens stay as they are";
/// Where a new look shows, for a part on a screen of yours whose look other screens share.
pub const OWN_LOOK: &str = "Original screens share this look. On a screen of yours only this screen changes: Studio gives this part a copy of its own, and the original screens stay as they are.";
/// The same, on an original screen: there is no "here only" there.
pub const ONE_LOOK: &str = "On an original screen a shared look can only change everywhere it is used. To change it on one screen only, make a copy of the screen (Make a copy to change its parts) and change it there.";
const NEW_INTRO: &str = "Say here what this screen is for.";

/// The names a screen of yours goes by in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    /// As the holder typed it: the screen's name in the list and its title.
    pub label: String,
    /// The route in Slint (`your-backup-check`), also the screen's id.
    pub route: String,
    /// The route in Rust (`YourBackupCheck`).
    pub variant: String,
    /// The component (`YourBackupCheckScreen`).
    pub comp: String,
    /// The file in the UI folder (`yours/backup-check.slint`).
    pub file: String,
}

/// The names for a screen called `name` in the project, or why it cannot be
/// called so.
pub fn names_in(base: &Manifest, name: &str) -> Result<Names> {
    let mut n = names(name)?;
    if let Some(file) = n.file.strip_prefix(FOLDER_SLASH) {
        n.file = format!("{}{file}", base.yours_slash());
    }
    Ok(n)
}

/// The names for a screen called `name`, or why it cannot be called so. The
/// file is in [`FOLDER`]; a project's own folder is [`names_in`]'s.
pub fn names(name: &str) -> Result<Names> {
    let label = name.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::secrets::keep(name)?;
    if label.is_empty() {
        return err("Type a name for the screen first.");
    }
    if label.chars().count() > 40 {
        return err("A screen's name is up to 40 letters long.");
    }
    if label
        .chars()
        .any(|c| c == '"' || c == '\\' || c.is_control())
    {
        return err("A screen's name cannot have \" or \\ in it.");
    }
    let mut words: Vec<String> = vec![];
    for w in label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let w = w.to_ascii_lowercase();
        // A word that starts with a number joins the one before: Slint reads
        // `step-2` as a sum.
        match words.last_mut() {
            Some(l) if w.starts_with(|c: char| c.is_ascii_digit()) => l.push_str(&w),
            _ => words.push(w),
        }
    }
    if !words
        .first()
        .is_some_and(|w| w.starts_with(|c: char| c.is_ascii_alphabetic()))
    {
        return err("A screen's name starts with a letter from a to z.");
    }
    let slug = words.join("-");
    let camel: String = words.iter().map(|w| ops::capital(w)).collect();
    Ok(Names {
        label,
        route: format!("your-{slug}"),
        variant: format!("Your{camel}"),
        comp: format!("Your{camel}Screen"),
        file: format!("{FOLDER_SLASH}{slug}.slint"),
    })
}

/// Whether an element is written in a screen of yours.
pub fn on_yours(t: &Tree, e: usize) -> bool {
    let f = &t.elems[e].file;
    t.base.yours_screen(f)
}

/// Your screens, in the order they were made.
pub fn list(p: &Project, t: &Tree) -> Result<Vec<Screen>> {
    Ok(screens::list(p, t)?
        .into_iter()
        .filter(|s| s.yours)
        .collect())
}

/// The folder of the registry's file, with its `/`, or nothing.
fn folder(file: &str) -> &str {
    file.rfind('/').map_or("", |i| &file[..=i])
}

/// Where the global `YourScreens` is, in the UI folder: beside the registry.
pub(crate) fn nav_file(m: &Manifest) -> String {
    format!("{}nav.slint", folder(&m.ui.yours_host))
}

/// [`nav_file`] as a screen of yours imports it.
pub(crate) fn nav_import(m: &Manifest) -> String {
    let nav = nav_file(m);
    nav.strip_prefix(&m.yours_slash())
        .map_or_else(|| format!("{}{nav}", m.yours_up()), str::to_owned)
}

/// The registry's lines: the id each shows for, and its element.
pub(crate) fn registry(t: &Tree) -> Vec<(String, usize)> {
    t.elems
        .iter()
        .enumerate()
        .filter(|(_, e)| e.wrap == Wrap::If && e.file == t.base.ui.yours_host)
        .filter_map(|(i, e)| {
            let cond = t.text(&e.file, e.cond.as_ref()?);
            let id = cond.trim().strip_prefix(SHOWN)?;
            let id = id.strip_prefix('"')?.strip_suffix('"')?;
            Some((id.to_owned(), i))
        })
        .collect()
}

/// Whether `id` has a line in the registry.
pub(crate) fn registered(t: &Tree, id: &str) -> bool {
    registry(t).iter().any(|(i, _)| i == id)
}

/// Why a registry line is not hidden, deleted or given art like a part: it is
/// the whole screen.
pub(crate) const WHOLE_SCREEN: &str =
    "This is the whole screen. Delete the screen under This screen.";

/// Why a registry line takes no style: it is the whole screen.
pub(crate) const STYLE_A_PART: &str =
    "This is the whole screen. Change the style of a part on it instead.";

/// Why nothing is put in at a registry line.
pub(crate) const ON_EVERY_SCREEN: &str =
    "There it would show on every screen. Put it beside a part of this screen instead.";

/// Whether an element is a registry line's: the address of a screen of yours.
pub(crate) fn registry_use(t: &Tree, e: usize) -> bool {
    registry(t).iter().any(|(_, i)| *i == e)
}

/// The title the first line of a screen's file gives.
fn title_line(text: &str) -> Option<&str> {
    let rest = text.lines().next()?.strip_prefix(TITLE_BEFORE)?;
    rest.split_once(TITLE_AFTER).map(|(title, _)| title)
}

/// The title of the screen of yours `id` whose file holds `text`.
pub(crate) fn title_of(text: &str, id: &str) -> String {
    title_line(text).map_or_else(
        || id.strip_prefix("your-").unwrap_or(id).replace('-', " "),
        str::to_owned,
    )
}

/// `file` (in the UI folder) as the registry's file imports it.
fn from_host(host: &str, file: &str) -> String {
    let dir = folder(host);
    file.strip_prefix(dir).map_or_else(
        || format!("{}{file}", "../".repeat(dir.matches('/').count())),
        str::to_owned,
    )
}

/// The registry's import of a screen.
pub(crate) fn import_line(host: &str, n: &Names) -> String {
    format!(
        "import {{ {} }} from \"{}\";",
        n.comp,
        from_host(host, &n.file)
    )
}

/// The registry's line for a screen.
pub(crate) fn registry_line(n: &Names) -> String {
    format!("if {SHOWN}\"{}\": {} {{ }}", n.route, n.comp)
}

/// The route the app shows for the screen of yours `id`: what `go` sets
/// `YourScreens.current` to.
pub fn shown_route(p: &Project, id: &str) -> Result<String> {
    if registered(&Tree::load(p)?, id) {
        Ok(id.to_owned())
    } else {
        err(format!("There is no screen “{id}”."))
    }
}

/// A path's last part, as a text names the file.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn find_yours(p: &Project, t: &Tree, route: &str) -> Result<(Screen, Names)> {
    let all = screens::list(p, t)?;
    let Some(s) = all.into_iter().find(|s| s.id == route || s.route == route) else {
        return err(format!("There is no screen “{route}”."));
    };
    if !s.yours {
        return err(ORIGINAL);
    }
    let c = t
        .find(&s.address)
        .ok()
        .and_then(|e| t.comp_of(e))
        .ok_or_else(|| StudioError(format!("Studio cannot find the source of “{}”.", s.title)))?;
    let (file, comp) = (t.comps[c].file.clone(), t.comps[c].name.clone());
    let variant = comp.strip_suffix("Screen").unwrap_or(&comp).to_owned();
    let n = Names {
        label: s.title.clone(),
        route: s.route.clone(),
        variant,
        comp,
        file,
    };
    Ok((s, n))
}

// ------------------------------------------------------------ source editing

/// The offset of a line and column (in characters) of `src`.
fn offset(src: &str, lc: proc_macro2::LineColumn) -> usize {
    let start = src
        .split_inclusive('\n')
        .take(lc.line.saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    start
        + src[start..]
            .char_indices()
            .nth(lc.column)
            .map_or(src.len() - start, |(i, _)| i)
}

/// New lines just before the line a closing bracket is on, each indented as
/// the line before them.
pub(crate) fn put_lines(
    src: &str,
    close: usize,
    lines: &[String],
) -> Result<(Range<usize>, String)> {
    let gone = || {
        StudioError(
            "Studio cannot add a screen to this source: a list ends in a way it does not know."
                .into(),
        )
    };
    let ls = src[..close].rfind('\n').ok_or_else(gone)? + 1;
    if !src[ls..close].trim().is_empty() || ls < 2 {
        return Err(gone());
    }
    let prev = src[..ls - 1].rfind('\n').map_or(0, |i| i + 1);
    let pad: String = src[prev..ls].chars().take_while(|c| *c == ' ').collect();
    let text: String = lines.iter().map(|l| format!("{pad}{l}\n")).collect();
    Ok((ls..ls, text))
}

fn parse_rs(p: &Project, rel: &str, text: Option<&str>) -> Result<(String, syn::File)> {
    let src = match text {
        Some(t) => t.to_owned(),
        None => p.read(rel)?,
    };
    let ast = syn::parse_file(&src)
        .map_err(|e| StudioError(format!("{rel} does not read as Rust: {e}")))?;
    Ok((src, ast))
}

fn route_variants(ast: &syn::File) -> Vec<String> {
    ast.items
        .iter()
        .find_map(|i| match i {
            syn::Item::Enum(e) if e.ident == "Route" => {
                Some(e.variants.iter().map(|v| v.ident.to_string()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// route.rs with the new route in: the enum, `ALL`, `label` and the routes
/// that need no open Refugium (so the screen opens from Start too).
fn route_rs_with(p: &Project, n: &Names) -> Result<String> {
    let (src, ast) = parse_rs(p, &p.manifest().screens.route_file, None)?;
    let mut edits = vec![];
    let mut seen = 0;
    for item in &ast.items {
        match item {
            syn::Item::Enum(e) if e.ident == "Route" => {
                let close = offset(&src, e.brace_token.span.close().start());
                edits.push(put_lines(
                    &src,
                    close,
                    &[
                        format!("/// Your screen “{}”, made in Studio.", n.label),
                        format!("{},", n.variant),
                    ],
                )?);
                seen += 1;
            }
            syn::Item::Impl(im) if matches!(&*im.self_ty, syn::Type::Path(t) if t.path.is_ident("Route")) => {
                for it in &im.items {
                    match it {
                        syn::ImplItem::Const(c) if c.ident == "ALL" => {
                            if let syn::Type::Array(a) = &c.ty
                                && let syn::Expr::Lit(syn::ExprLit {
                                    lit: syn::Lit::Int(i),
                                    ..
                                }) = &a.len
                                && let syn::Expr::Array(arr) = &c.expr
                            {
                                let k: usize = i.base10_parse().unwrap_or(0);
                                let r =
                                    offset(&src, i.span().start())..offset(&src, i.span().end());
                                edits.push((r, (k + 1).to_string()));
                                let close = offset(&src, arr.bracket_token.span.close().start());
                                edits.push(put_lines(
                                    &src,
                                    close,
                                    &[format!("Route::{},", n.variant)],
                                )?);
                                seen += 1;
                            }
                        }
                        syn::ImplItem::Fn(f) if f.sig.ident == "label" => {
                            if let Some(m) = last_match(&f.block) {
                                let close = offset(&src, m.brace_token.span.close().start());
                                edits.push(put_lines(
                                    &src,
                                    close,
                                    &[format!("Route::{} => \"{}\",", n.variant, n.label)],
                                )?);
                                seen += 1;
                            }
                        }
                        syn::ImplItem::Fn(f) if f.sig.ident == "needs_profile" => {
                            if let Some(close) = matches_close(&src, &f.block) {
                                edits.push(put_lines(
                                    &src,
                                    close,
                                    &[format!("| Route::{}", n.variant)],
                                )?);
                                seen += 1;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if seen != 4 {
        return err(format!(
            "Studio cannot add a screen to this source: {} is not laid out as it knows.",
            file_name(&p.manifest().screens.route_file)
        ));
    }
    Ok(ops::splice(&src, edits))
}

/// The `match` a function's body ends in.
fn last_match(b: &syn::Block) -> Option<&syn::ExprMatch> {
    match b.stmts.last()? {
        syn::Stmt::Expr(syn::Expr::Match(m), _) => Some(m),
        _ => None,
    }
}

/// Where the `matches!(…)` in a function closes.
fn matches_close(src: &str, b: &syn::Block) -> Option<usize> {
    use syn::visit::Visit;
    struct V(Option<proc_macro2::LineColumn>);
    impl<'a> Visit<'a> for V {
        fn visit_macro(&mut self, m: &'a syn::Macro) {
            if m.path.is_ident("matches")
                && let syn::MacroDelimiter::Paren(p) = &m.delimiter
            {
                self.0 = Some(p.span.close().start());
            }
        }
    }
    let mut v = V(None);
    v.visit_block(b);
    v.0.map(|lc| offset(src, lc))
}

/// The pattern matches every value: `_`, a bare name, or one of them among the
/// choices of a `|`.
fn takes_any(p: &syn::Pat) -> bool {
    match p {
        syn::Pat::Wild(_) => true,
        syn::Pat::Ident(i) => i.subpat.as_ref().is_none_or(|(_, s)| takes_any(s)),
        syn::Pat::Or(o) => o.cases.iter().any(takes_any),
        syn::Pat::Paren(q) => takes_any(&q.pat),
        _ => false,
    }
}

/// shell.rs with the new route in both conversions.
fn shell_rs_with(p: &Project, n: &Names) -> Result<String> {
    let (src, ast) = parse_rs(p, &p.manifest().screens.router_file, None)?;
    let mut edits = vec![];
    for item in &ast.items {
        let syn::Item::Fn(f) = item else { continue };
        let line = match f.sig.ident.to_string().as_str() {
            "to_ui" => format!("Route::{v} => ui::Route::{v},", v = n.variant),
            "from_ui" => format!("ui::Route::{v} => Route::{v},", v = n.variant),
            _ => continue,
        };
        if let Some(m) = last_match(&f.block) {
            // Before a catch-all arm, guarded or not, which would otherwise take
            // the route; and before that arm's attributes, which are its own.
            let any = m.arms.iter().find(|a| takes_any(&a.pat));
            let at = match any {
                Some(a) => a
                    .attrs
                    .first()
                    .map_or_else(
                        || syn::spanned::Spanned::span(&a.pat),
                        syn::spanned::Spanned::span,
                    )
                    .start(),
                None => m.brace_token.span.close().start(),
            };
            edits.push(put_lines(&src, offset(&src, at), &[line])?);
        }
    }
    if edits.len() != 2 {
        return err(format!(
            "Studio cannot add a screen to this source: {} is not laid out as it knows.",
            file_name(&p.manifest().screens.router_file)
        ));
    }
    Ok(ops::splice(&src, edits))
}

/// The text without the lines `gone` says go.
fn drop_lines(text: &str, gone: impl Fn(&str, Option<&str>) -> bool) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let next = lines.get(i + 1).map(|n| n.trim());
        if !gone(l.trim(), next) {
            out.push_str(l);
        }
    }
    out
}

/// Every whole-word `old` in `text` as `new`; `word` says what a name is made of.
fn swap_word(text: &str, old: &str, new: &str, word: fn(char) -> bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(old) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + old.len()..].chars().next();
        out.push_str(&rest[..i]);
        if before.is_some_and(word) || after.is_some_and(word) {
            out.push_str(old);
        } else {
            out.push_str(new);
        }
        rest = &rest[i + old.len()..];
    }
    out.push_str(rest);
    out
}

fn rust_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn slint_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// The branch of the window that shows a route with no screen of its own: a
/// screen of yours is kept out of it.
fn catch_all(t: &Tree) -> Result<usize> {
    let app = t
        .comp_named("AppWindow")
        .ok_or_else(|| StudioError("There is no AppWindow in the source.".into()))?;
    t.subtree(t.comps[app].root)
        .into_iter()
        .find(|&e| {
            t.elems[e].wrap == Wrap::If
                && t.elems[e]
                    .cond
                    .as_ref()
                    .is_some_and(|c| t.text(&t.elems[e].file, c).starts_with(CATCH))
        })
        .ok_or_else(|| {
            StudioError(
                "Studio cannot add a screen to this source: the window's last branch is not there."
                    .into(),
            )
        })
}
const CATCH: &str = "ShellBridge.route != Route.start";

/// The name of a start, as the window shows it.
pub fn start_name(s: Start) -> &'static str {
    STARTS
        .iter()
        .find(|(x, _)| *x == s)
        .map_or("Blank", |(_, n)| n)
}

/// A start from its name (`step`, `Form`).
pub fn start_named(name: &str) -> Result<Start> {
    STARTS
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(name.trim()))
        .map(|(s, _)| *s)
        .ok_or_else(|| {
            StudioError(format!(
                "There is no template “{name}”. Use blank, step, dialog, form or notice."
            ))
        })
}

/// One part of a template: a palette piece's code, or a row of buttons.
enum Bit {
    Piece(&'static str, &'static [(&'static str, &'static str)]),
    /// Buttons in a row: the Back button first, then (label, main) that do nothing.
    Buttons(&'static [(&'static str, bool)]),
    /// A panel holding these.
    Panel(&'static [Bit]),
}

/// The parts of each template, top to bottom, under its page title.
fn bits(s: Start) -> &'static [Bit] {
    use Bit::*;
    match s {
        Start::Blank => &[Piece("intro", &[("text", NEW_INTRO)]), Buttons(&[])],
        Start::Step => &[
            Piece("step-kicker", &[]),
            Piece("intro", &[("text", "What the holder does in this step.")]),
            Piece(
                "body",
                &[("text", "Say here what to do, one thing at a time.")],
            ),
            Buttons(&[("Next", true)]),
        ],
        Start::Dialog => &[Panel(&[
            Piece("section-title", &[("text", "A question for the holder")]),
            Piece("body", &[("text", "Say what each button does.")]),
            Buttons(&[("Continue", true)]),
        ])],
        Start::Form => &[
            Piece("intro", &[("text", "Fill in the fields, then press Save.")]),
            Piece("field", &[("label", "Name")]),
            Piece("field", &[("label", "Note")]),
            Buttons(&[("Save", true)]),
        ],
        Start::Notice => &[
            Piece("notice", &[]),
            Piece("body", &[("text", "Say here what the holder does next.")]),
            Buttons(&[("Continue", true)]),
        ],
    }
}

/// A piece's code with some of its words changed.
fn piece_code(id: &str, words: &[(&str, &str)]) -> (&'static Piece, String) {
    let pc = piece(id).unwrap_or(&PIECES[0]);
    let mut code = pc.code.to_owned();
    for (prop, w) in words {
        let key = format!("{prop}: \"");
        if let Some(i) = code.find(&key) {
            let from = i + key.len();
            let to = from + code[from..].find('"').unwrap_or(0);
            code = format!("{}{w}{}", &code[..from], &code[to..]);
        }
    }
    (pc, code)
}

/// Whether words are Studio's own sample words: those a piece or a template
/// comes with. They are no wallet warning, whatever they look like.
pub fn is_sample(words: &str) -> bool {
    let quoted = format!("\"{words}\"");
    PIECES.iter().any(|pc| pc.code.contains(&quoted))
        || STARTS.iter().any(|(st, _)| {
            fn has(bits: &[Bit], w: &str) -> bool {
                bits.iter().any(|b| match b {
                    Bit::Piece(_, words) => words.iter().any(|(_, x)| *x == w),
                    Bit::Panel(inner) => has(inner, w),
                    Bit::Buttons(_) => false,
                })
            }
            has(bits(*st), words)
        })
}

/// The words in a piece's code, for its flag.
fn words_of(code: &str) -> &str {
    code.split('"').nth(1).unwrap_or("")
}

/// The source of a new screen of yours, and the flags of its parts that look
/// as if they work.
fn template(n: &Names, start: Start, nav: &str) -> (String, Vec<Flag>) {
    let mut imports: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        Default::default();
    imports.entry(PARTS).or_default().insert("PageTitle");
    imports.entry(PARTS).or_default().insert("RoundPage");
    imports.entry(WIDGETS).or_default().insert("IceButton");
    imports.entry("theme.slint").or_default().insert("Theme");
    let mut flags = vec![];
    let mut lines = vec![format!("PageTitle {{ text: \"{}\"; }}", n.label)];
    let base = format!("{}#{}/0", n.file, n.comp);
    #[allow(clippy::too_many_arguments)]
    fn put(
        bits: &[Bit],
        pad: &str,
        at: &str,
        lines: &mut Vec<String>,
        first: usize,
        n: &Names,
        imports: &mut std::collections::BTreeMap<
            &'static str,
            std::collections::BTreeSet<&'static str>,
        >,
        flags: &mut Vec<Flag>,
    ) {
        for (k, b) in bits.iter().enumerate() {
            let here = format!("{at}.{}", first + k);
            match b {
                Bit::Piece(id, words) => {
                    let (pc, code) = piece_code(id, words);
                    for (f, names) in pc.imports {
                        imports.entry(f).or_default().extend(names.iter().copied());
                    }
                    if let Some(kind) = pc.flag {
                        flags.push(Flag {
                            kind: NO_CODE.into(),
                            address: here.clone(),
                            text: format!(
                                "{kind} “{}” on “{}”: added in Studio, no code behind it.",
                                words_of(&code),
                                n.label
                            ),
                        });
                    }
                    lines.push(format!("{pad}{}", code.replace('\n', &format!("\n{pad}"))));
                }
                Bit::Buttons(more) => {
                    lines.push(format!("{pad}HorizontalLayout {{"));
                    lines.push(format!("{pad}    alignment: start;"));
                    lines.push(format!("{pad}    spacing: Theme.sp-12;"));
                    lines.push(format!("{pad}    IceButton {{"));
                    lines.push(format!("{pad}        label: \"Back\";"));
                    lines.push(format!("{pad}        clicked => {{ {BACK_CALL}; }}"));
                    lines.push(format!("{pad}    }}"));
                    for (j, (label, main)) in more.iter().enumerate() {
                        let main = if *main { " primary: true;" } else { "" };
                        lines.push(format!(
                            "{pad}    IceButton {{ label: \"{label}\";{main} }}"
                        ));
                        flags.push(Flag {
                            kind: NO_CODE.into(),
                            address: format!("{here}.{}", j + 1),
                            text: format!(
                                "Button “{label}” on “{}”: added in Studio, no code behind it.",
                                n.label
                            ),
                        });
                    }
                    lines.push(format!("{pad}}}"));
                }
                Bit::Panel(inner) => {
                    imports.entry(WIDGETS).or_default().insert("Panel");
                    lines.push(format!("{pad}Panel {{"));
                    lines.push(format!("{pad}    VerticalLayout {{"));
                    lines.push(format!("{pad}        padding: Theme.sp-16;"));
                    lines.push(format!("{pad}        spacing: Theme.sp-12;"));
                    put(
                        inner,
                        &format!("{pad}        "),
                        &format!("{here}.0"),
                        lines,
                        0,
                        n,
                        imports,
                        flags,
                    );
                    lines.push(format!("{pad}    }}"));
                    lines.push(format!("{pad}}}"));
                }
            }
        }
    }
    let mut body = vec![];
    put(
        bits(start),
        "        ",
        &base,
        &mut body,
        1,
        n,
        &mut imports,
        &mut flags,
    );
    lines[0] = format!("        {}", lines[0]);
    lines.extend(body);
    let mut head = String::new();
    let up = "../".repeat(n.file.matches('/').count());
    for (f, names) in &imports {
        let names: Vec<&str> = names.iter().copied().collect();
        head.push_str(&format!(
            "import {{ {} }} from \"{up}{f}\";\n",
            names.join(", ")
        ));
    }
    head.push_str(&format!("import {{ YourScreens }} from \"{nav}\";\n"));
    let text = format!(
        "// Your screen “{label}”, made in Studio. Nothing on it calls the wallet's code:
// its buttons only open screens.
{head}
export component {comp} inherits RoundPage {{
    content-height: body.preferred-height;
    body := VerticalLayout {{
        padding: Theme.page-inset;
        spacing: Theme.sp-18;
        alignment: start;
{lines}
    }}
}}
",
        label = n.label,
        comp = n.comp,
        lines = lines.join("\n"),
    );
    (text, flags)
}

/// The file that keeps where Back goes: the screens it came through, the
/// latest first, [`BACK_DEPTH`] of them.
pub fn back_slint(m: &Manifest) -> String {
    let mut props = String::new();
    let mut push = String::new();
    let mut pop = String::new();
    let slot = |k: usize| {
        if k == 1 {
            "back-to".to_owned()
        } else {
            format!("back-{k}")
        }
    };
    for k in 1..=BACK_DEPTH {
        props.push_str(&format!(
            "    in-out property <Route> {}: Route.start;\n",
            slot(k)
        ));
    }
    for k in (2..=BACK_DEPTH).rev() {
        push.push_str(&format!("        {} = {};\n", slot(k), slot(k - 1)));
    }
    for k in 1..BACK_DEPTH {
        pop.push_str(&format!("        {} = {};\n", slot(k), slot(k + 1)));
    }
    format!(
        "// Where the Back button of a promoted screen goes: back through the screens
// it came through, the latest first ({BACK_DEPTH} of them; before those, Start). Studio keeps
// this file while there is a promoted screen.
import {{ Route, ShellBridge }} from \"{up}{route_enum}\";
import {{ YourScreens }} from \"{nav}\";

export global YourRoutes {{
{props}
    // Open a promoted screen, and remember the screen it was opened from.
    public function open(to: Route) {{
{push}        back-to = ShellBridge.route;
        YourScreens.leave(to);
    }}

    // Go back to the screen this one was opened from.
    public function back() {{
        let to = back-to;
{pop}        {last} = Route.start;
        YourScreens.leave(to);
    }}
}}
",
        last = slot(BACK_DEPTH),
        up = "../".repeat(m.back_file().matches('/').count()),
        route_enum = m.ui.route_enum,
        nav = nav_import(m),
    )
}

/// Who has a name already: a route, a file or a screen's name.
pub(crate) fn taken(p: &Project, t: &Tree, n: &Names, but: Option<&str>) -> Result<()> {
    let (_, ast) = parse_rs(p, &p.manifest().screens.route_file, None)?;
    let same = screens::list(p, t)?
        .into_iter()
        .find(|s| Some(s.route.as_str()) != but && s.title.eq_ignore_ascii_case(&n.label));
    if let Some(s) = same {
        return err(format!("There is a screen called “{}” already.", s.title));
    }
    let bridge = t
        .files
        .get(&p.manifest().ui.route_enum)
        .map_or("", |f| f.text.as_str());
    if Some(n.route.as_str()) != but
        && (route_variants(&ast).contains(&n.variant)
            || bridge.lines().any(|l| l.trim() == format!("{},", n.route))
            || n.file == p.manifest().back_file()
            || p.ui(&n.file).exists())
    {
        return err(format!(
            "A screen with nearly that name is there already. Choose another name than “{}”.",
            n.label
        ));
    }
    Ok(())
}

/// Make a blank screen of yours: a title, an intro and a Back button.
pub fn new_screen(p: &Project, name: &str) -> Result<Outcome> {
    new_screen_from(p, name, Start::Blank)
}

/// Make a screen of yours from a start: blank or one of the templates.
pub fn new_screen_from(p: &Project, name: &str, start: Start) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let n = names_in(p.manifest(), name)?;
    taken(p, &t, &n, None)?;
    let (text, flags) = template(&n, start, &nav_import(p.manifest()));
    let what = match start {
        Start::Blank => String::new(),
        _ => format!(" from the {} template", start_name(start)),
    };
    let mut o = make_screen(
        p,
        &t,
        &n,
        text,
        format!("Made the screen “{}” under Your screens{what}", n.label),
        flags,
        Default::default(),
    )?;
    o.warning = Some(
        "Wire a button to it (click the button, then choose the screen under Part) to reach it in Try it and in a build.".into(),
    );
    Ok(o)
}

/// Put a screen of yours in: its file, and its import and line in the
/// registry. No route and no program text (SP-6).
pub(crate) fn make_screen(
    p: &Project,
    t: &Tree,
    n: &Names,
    text: String,
    label: String,
    flags: Vec<Flag>,
    (extra, from): (Vec<(String, String)>, std::collections::BTreeSet<String>),
) -> Result<Outcome> {
    let mut c = Change::new(label, format!("{}#{}", n.file, n.comp));
    c.add_flags = flags;
    let host = t.base.ui.yours_host.clone();
    let file = t
        .files
        .get(&host)
        .ok_or_else(|| StudioError(format!("{host} is not there.")))?;
    let top = file
        .import_nodes
        .first()
        .map_or(0, |(_, n)| crate::slint_tree::trimmed(n).start);
    let end = file.text.find(REGISTRY_END).unwrap_or(0);
    let line = put_lines(&file.text, end, &[registry_line(n)])?;
    let import = format!("{}\n", import_line(&host, n));
    c.slint(t, &host, vec![(top..top, import), line]);
    c.text.insert(p.ui_rel(&n.file), text);
    for f in &from {
        for to in std::iter::once(p.ui_rel(&n.file)).chain(extra.iter().map(|e| e.0.clone())) {
            c.from.push((to, f.clone()));
        }
    }
    // Files of Studio's own that go with the screen (a copy's first form).
    c.text.extend(extra);
    ops::commit(p, c)
}

/// Whether "Put it in the app's own screens" is there for this screen: a
/// screen of yours not put there before.
pub fn can_promote(t: &Tree, s: &screens::Screen) -> bool {
    s.yours && registered(t, &s.route)
}

/// The last line of every promote.
const PROMOTED: &str = "It counts as a funds screen until the wallet's own list names it, so the wallet team reviews it.";

/// Put a screen of yours in the app's own screens (SP-6): a route of its own, the window's
/// branch for it, and the buttons that opened it by its id.
pub fn promote_screen(p: &Project, id: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let all = screens::list(p, &t)?;
    let Some(s) = all.iter().find(|s| s.id == id) else {
        return err(format!("There is no screen “{id}”."));
    };
    if !can_promote(&t, s) {
        return err(format!(
            "“{}” is in the app's own screens already.",
            s.title
        ));
    }
    let (s, n) = find_yours(p, &t, id)?;
    let mut c = Change::new(
        format!("Put the screen “{}” in the app's own screens", n.label),
        String::new(),
    );
    let screens_of = &t.base.screens;
    c.text
        .insert(screens_of.route_file.clone(), route_rs_with(p, &n)?);
    c.text
        .insert(screens_of.router_file.clone(), shell_rs_with(p, &n)?);
    // The route.
    let route_enum = t.base.ui.route_enum.clone();
    let not_there = || StudioError(format!("There is no Route in {}.", file_name(&route_enum)));
    let text = &t.files.get(&route_enum).ok_or_else(not_there)?.text;
    let open = text.find("export enum Route {").ok_or_else(not_there)?;
    let close = open + text[open..].find('}').ok_or_else(not_there)?;
    let line = put_lines(text, close, &[format!("{},", n.route)])?;
    c.slint(&t, &route_enum, vec![line]);
    // The window shows it.
    let ca = catch_all(&t)?;
    let el = &t.elems[ca];
    let shell = el.file.clone();
    let cond = el.cond.clone().unwrap_or_default();
    let pad = ops::indent(&t, &shell, el.outer.start);
    let branch = format!(
        "if ShellBridge.route == Route.{}: {} {{ }}\n{pad}",
        n.route, n.comp
    );
    let after = cond.start + CATCH.len();
    let mut edits = vec![
        (el.outer.start..el.outer.start, branch),
        (
            after..after,
            format!(" && ShellBridge.route != Route.{}", n.route),
        ),
    ];
    edits.extend(ops::import_edit(&t, &shell, &n.file, &[&n.comp]));
    c.slint(&t, &shell, edits);
    let child = |e: usize| {
        t.elems[e].parent.map(|parent| {
            let i = t.elems[parent].children.iter().position(|&k| k == e);
            (t.address(parent), i.unwrap_or(0))
        })
    };
    if let Some((parent, i)) = child(ca) {
        c.shifts.push((parent, Shift::In(i)));
    }
    // It leaves the registry; what was said of the screen goes with it.
    if let Some((parent, i)) = t.find(&s.address).ok().and_then(child) {
        c.shifts.push((parent, Shift::Out(i)));
    }
    c.landed.push((s.address.clone(), t.address(ca)));
    let host = t.base.ui.yours_host.clone();
    let (import, line) = (import_line(&host, &n), registry_line(&n));
    edit_ui(p, &t, &mut c, &host, |s| {
        drop_lines(&s, |l, _| l == import || l == line)
    });
    // The buttons that opened it, and its own Back button.
    let back = t.base.back_file();
    let open = format!("{OPEN_CALL}(\"{}\")", n.route);
    let to = format!("{ROUTES_OPEN}(Route.{})", n.route);
    for (f, file) in &t.files {
        let rel = p.ui_rel(f);
        let now = c.text.get(&rel).unwrap_or(&file.text);
        let mut new = now.replace(&open, &to);
        let mut wants = vec![];
        if new != *now {
            wants.extend([("Route", &route_enum), ("YourRoutes", &back)]);
        }
        if *f == n.file && new.contains(BACK_CALL) {
            new = new.replace(BACK_CALL, ROUTES_BACK);
            wants.push(("YourRoutes", &back));
        }
        if wants.is_empty() {
            continue;
        }
        if !new.contains("YourScreens.") {
            new = drop_lines(&new, |l, _| l.starts_with("import { YourScreens } from \""));
        }
        wants.sort();
        wants.dedup();
        let up = "../".repeat(f.matches('/').count());
        let imports: String = wants
            .iter()
            .filter(|(name, _)| !file.imports.contains_key(*name))
            .map(|(name, from)| format!("import {{ {name} }} from \"{up}{from}\";\n"))
            .collect();
        let at = if new.starts_with("import ") {
            0
        } else {
            new.find("\nimport ").map_or(0, |i| i + 1)
        };
        new.insert_str(at, &imports);
        c.text.insert(rel, new);
    }
    if !p.ui(&back).exists() {
        c.text.insert(p.ui_rel(&back), back_slint(&t.base));
    }
    c.promotion = true;
    let mut o = ops::commit(p, c)?;
    o.address = None;
    o.last = Some(PROMOTED);
    Ok(o)
}

/// Whether putting `path` back would take a promoted screen's place away: the
/// files that register it.
pub(crate) fn holds_promoted(p: &Project, path: &str) -> Result<bool> {
    let m = p.manifest();
    let places = [
        m.screens.route_file.clone(),
        m.screens.router_file.clone(),
        p.ui_rel(&m.ui.route_enum),
        p.ui_rel(&m.ui.router),
        p.ui_rel(&m.back_file()),
    ];
    if !places.iter().any(|x| x == path) {
        return Ok(false);
    }
    let t = Tree::load(p)?;
    Ok(list(p, &t)?.iter().any(|s| !registered(&t, &s.route)))
}

/// Give a screen of yours another name.
pub fn rename_screen(p: &Project, route: &str, name: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let (_, old) = find_yours(p, &t, route)?;
    let n = names_in(p.manifest(), name)?;
    if n.label == old.label {
        return err("It has that name already. Nothing was changed.");
    }
    taken(p, &t, &n, Some(&old.route))?;
    let mut c = Change::new(
        format!("Renamed the screen “{}” to “{}”", old.label, n.label),
        format!("{}#{}", n.file, n.comp),
    );
    c.retitle = Some((old.file.clone(), old.label.clone(), n.label.clone()));
    c.screen_id = Some((old.route.clone(), Some(n.route.clone())));
    if registered(&t, &old.route) {
        return rename_in_registry(p, &t, &old, &n, c);
    }
    let doc = |l: &str| format!("/// Your screen “{l}”, made in Studio.");
    let label_of = |text: String| {
        text.replace(&doc(&old.label), &doc(&n.label)).replace(
            &format!("Route::{} => \"{}\",", n.variant, old.label),
            &format!("Route::{} => \"{}\",", n.variant, n.label),
        )
    };
    let route_rs = label_of(swap_word(
        &p.read(&p.manifest().screens.route_file)?,
        &old.variant,
        &n.variant,
        rust_word,
    ));
    c.text
        .insert(p.manifest().screens.route_file.clone(), route_rs);
    if old.variant != n.variant {
        let shell_rs = swap_word(
            &p.read(&p.manifest().screens.router_file)?,
            &old.variant,
            &n.variant,
            rust_word,
        );
        c.text
            .insert(p.manifest().screens.router_file.clone(), shell_rs);
        // Every use of the route and the component, in every file.
        for (f, file) in &t.files {
            if f == &old.file {
                continue;
            }
            let mut text = swap_word(
                &file.text,
                &format!("Route.{}", old.route),
                &format!("Route.{}", n.route),
                slint_word,
            );
            if *f == t.base.ui.route_enum {
                text = text.replace(
                    &format!("    {},\n", old.route),
                    &format!("    {},\n", n.route),
                );
            }
            text = swap_word(&text, &old.comp, &n.comp, slint_word)
                .replace(&format!("\"{}\"", old.file), &format!("\"{}\"", n.file));
            if text != file.text {
                c.text.insert(p.ui_rel(f), text);
            }
        }
        moved(p, &t, &old, &n, &mut c);
    }
    let own = &t.files[&old.file].text;
    let own = swap_word(own, &old.comp, &n.comp, slint_word)
        .replacen(
            &format!("// Your screen “{}”", old.label),
            &format!("// Your screen “{}”", n.label),
            1,
        )
        .replacen(
            &format!("PageTitle {{ text: \"{}\"; }}", old.label),
            &format!("PageTitle {{ text: \"{}\"; }}", n.label),
            1,
        );
    let own = swap_word(
        &own,
        &format!("Route.{}", old.route),
        &format!("Route.{}", n.route),
        slint_word,
    );
    c.text.insert(p.ui_rel(&n.file), own);
    c.from.push((p.ui_rel(&n.file), p.ui_rel(&old.file)));
    ops::commit(p, c)
}

/// A renamed screen's file goes, and what was kept by its address follows it.
fn moved(p: &Project, t: &Tree, old: &Names, n: &Names, c: &mut Change) {
    c.gone.push(p.ui_rel(&old.file));
    c.renames.push((
        format!("{}#{}", old.file, old.comp),
        Some(format!("{}#{}", n.file, n.comp)),
    ));
    // The copies of pieces kept in the screen's file (see `own`) move with it.
    for k in t
        .comps
        .iter()
        .filter(|k| k.file == old.file && k.name != old.comp)
    {
        c.renames.push((
            format!("{}#{}", old.file, k.name),
            Some(format!("{}#{}", n.file, k.name)),
        ));
    }
}

/// Rename a screen of the registry: its file, its registry line and the
/// buttons that name it (SP-6).
fn rename_in_registry(
    p: &Project,
    t: &Tree,
    old: &Names,
    n: &Names,
    mut c: Change,
) -> Result<Outcome> {
    let host = &t.base.ui.yours_host;
    let open = |id: &str| format!("{OPEN_CALL}(\"{id}\")");
    if old.route != n.route {
        for (f, file) in &t.files {
            if f == &old.file {
                continue;
            }
            let mut text = file.text.replace(&open(&old.route), &open(&n.route));
            if f == host {
                text = text
                    .replace(&import_line(host, old), &import_line(host, n))
                    .replace(&registry_line(old), &registry_line(n));
            }
            if text != file.text {
                c.text.insert(p.ui_rel(f), text);
            }
        }
        moved(p, t, old, n, &mut c);
    }
    let was = &t.files[&old.file].text;
    let mut own = swap_word(was, &old.comp, &n.comp, slint_word)
        .replace(&open(&old.route), &open(&n.route))
        .replacen(
            &format!("PageTitle {{ text: \"{}\"; }}", old.label),
            &format!("PageTitle {{ text: \"{}\"; }}", n.label),
            1,
        );
    let first = format!("{TITLE_BEFORE}{}{TITLE_AFTER}", n.label);
    own = match title_line(was) {
        Some(title) => own.replacen(&format!("{TITLE_BEFORE}{title}{TITLE_AFTER}"), &first, 1),
        None => format!("{first}\n{own}"),
    };
    c.text.insert(p.ui_rel(&n.file), own);
    c.from.push((p.ui_rel(&n.file), p.ui_rel(&old.file)));
    ops::commit(p, c)
}

/// The buttons that open a route, with what they are and where.
pub fn wired_to(p: &Project, t: &Tree, route: &str) -> Result<Vec<(usize, usize, String)>> {
    let all = screens::list(p, t)?;
    let mut out = vec![];
    for e in 0..t.elems.len() {
        let Some(h) = ops::click_handler(t, e) else {
            continue;
        };
        if ops::press(t, e, h).opens.iter().any(|r| r == route) {
            let (on, _) = screens::showing(t, &all, e);
            let on = on
                .first()
                .cloned()
                .unwrap_or_else(|| "another screen".into());
            out.push((e, h, format!("{} on {on}", ops::title(t, e))));
        }
    }
    Ok(out)
}

/// Delete a screen of yours. Buttons that opened it now do nothing; each is
/// flagged and named.
pub fn delete_screen(p: &Project, route: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let (s, n) = find_yours(p, &t, route)?;
    let s_address = s.address.clone();
    let mut c = Change::new(format!("Deleted the screen “{}”", n.label), String::new());
    c.screen_id = Some((n.route.clone(), None));
    let wired = wired_to(p, &t, &n.route)?;
    let mut said = vec![];
    let mut per_file: std::collections::BTreeMap<String, Vec<(Range<usize>, String)>> =
        Default::default();
    for (e, h, what) in &wired {
        let el = &t.elems[*e];
        if el.file == n.file {
            continue;
        }
        per_file
            .entry(el.file.clone())
            .or_default()
            .push((el.handlers[*h].body.clone(), "{ }".into()));
        let yours = on_yours(&t, *e);
        c.add_flags.push(Flag {
            kind: if yours { NO_CODE } else { UNWIRED }.into(),
            address: t.address(*e),
            text: if yours {
                format!(
                    "{}: added in Studio, no code behind it.",
                    ops::capital(what)
                )
            } else {
                format!(
                    "{} opened the screen “{}”, which was deleted; it does nothing now.",
                    ops::capital(what),
                    n.label
                )
            },
        });
        said.push(what.clone());
    }
    for (f, edits) in per_file {
        c.slint(&t, &f, edits);
    }
    let in_registry = registered(&t, &n.route);
    // Its screen note goes with it, and is not left for the screen that moves
    // into its place.
    c.notes = Some(
        ops::notes(p)
            .into_iter()
            .filter(|x| x.address != s_address)
            .collect(),
    );
    // Its component's usage goes; those after it move up.
    if let Some(at) = t.find(&s_address).ok()
        && let Some(parent) = t.elems[at].parent
    {
        let i = t.elems[parent]
            .children
            .iter()
            .position(|&k| k == at)
            .unwrap_or(0);
        c.shifts.push((t.address(parent), Shift::Out(i)));
    }
    let host = t.base.ui.yours_host.clone();
    if in_registry {
        let (import, line) = (import_line(&host, &n), registry_line(&n));
        edit_ui(p, &t, &mut c, &host, |s| {
            drop_lines(&s, |l, _| l == import || l == line)
        });
    } else {
        unregister_route(p, &t, &n, &mut c)?;
    }
    c.gone.push(p.ui_rel(&n.file));
    // Promoted screens that stay: `back.slint` is theirs.
    let promoted = list(p, &t)?
        .iter()
        .any(|s| s.yours && s.route != n.route && !registered(&t, &s.route));
    let last_promoted = !in_registry && !promoted;
    // Files that no longer use a way back do not import it.
    let (nav, back) = (nav_file(&t.base), t.base.back_file());
    let ways = ["YourScreens", "YourRoutes"];
    let files: Vec<String> = t
        .files
        .iter()
        .filter(|(f, x)| {
            ![&n.file, &host, &nav, &back].contains(f)
                && ways.iter().any(|w| x.imports.contains_key(*w))
        })
        .map(|(f, _)| f.clone())
        .collect();
    for f in files {
        edit_ui(p, &t, &mut c, &f, |mut s| {
            for w in ways {
                if !s.contains(&format!("{w}.")) {
                    let import = format!("import {{ {w} }} from \"");
                    s = drop_lines(&s, |l, _| l.starts_with(&import));
                }
            }
            s
        });
    }
    if last_promoted {
        c.gone.push(p.ui_rel(&back));
    }
    c.renames.push((format!("{}#{}", n.file, n.comp), None));
    // With the copies of pieces kept in its file (see `own`).
    for k in t
        .comps
        .iter()
        .filter(|k| k.file == n.file && k.name != n.comp)
    {
        c.renames.push((format!("{}#{}", n.file, k.name), None));
    }
    // The files that go, and were changed by hand.
    let mut took = vec![];
    for f in &c.gone {
        if ops::hand_changed(p, f)? {
            took.push(f.clone());
        }
    }
    took.sort();
    let mut o = ops::commit(p, c)?;
    o.message.push_str(&ops::took_away(&took));
    // Nothing of it is left to select.
    o.address = None;
    if !said.is_empty() {
        o.warning = Some(format!(
            "These buttons opened it and do nothing now (each is flagged under Review): {}.",
            said.join("; ")
        ));
    }
    Ok(o)
}

/// Edit one file of the UI folder, on top of what the change already holds.
fn edit_ui(p: &Project, t: &Tree, c: &mut Change, f: &str, g: impl FnOnce(String) -> String) {
    let rel = p.ui_rel(f);
    let now = c
        .text
        .get(&rel)
        .cloned()
        .or_else(|| t.files.get(f).map(|x| x.text.clone()))
        .unwrap_or_default();
    let new = g(now);
    c.text.insert(rel, new);
}

/// Take a screen's own route out: the program's text, the Slint enum and the
/// window's branch.
fn unregister_route(p: &Project, t: &Tree, n: &Names, c: &mut Change) -> Result<()> {
    // Rust: every line of the route.
    let v = &n.variant;
    let route_rs = drop_lines(&p.read(&p.manifest().screens.route_file)?, |l, next| {
        l == format!("{v},")
            || l == format!("Route::{v},")
            || l == format!("| Route::{v}")
            || l.starts_with(&format!("Route::{v} => "))
            || (l.starts_with("/// Your screen “") && next == Some(&format!("{v},")))
    });
    let route_rs = fewer_routes(&route_rs, file_name(&p.manifest().screens.route_file))?;
    c.text
        .insert(p.manifest().screens.route_file.clone(), route_rs);
    let shell_rs = drop_lines(&p.read(&p.manifest().screens.router_file)?, |l, _| {
        l == format!("Route::{v} => ui::Route::{v},")
            || l == format!("ui::Route::{v} => Route::{v},")
    });
    c.text
        .insert(p.manifest().screens.router_file.clone(), shell_rs);
    // Slint: the route, the window's branch and its import.
    let r = &n.route;
    edit_ui(p, t, c, &t.base.ui.route_enum, |s| {
        drop_lines(&s, |l, _| l == format!("{r},"))
    });
    let ca = catch_all(t)?;
    let shell = t.elems[ca].file.clone();
    edit_ui(p, t, c, &shell, |s| {
        drop_lines(&s, |l, _| {
            l == format!("import {{ {} }} from \"{}\";", n.comp, n.file)
                || l == format!("if ShellBridge.route == Route.{r}: {} {{ }}", n.comp)
        })
        .replacen(&format!(" && ShellBridge.route != Route.{r}"), "", 1)
    });
    Ok(())
}

/// `ALL` one shorter.
fn fewer_routes(src: &str, name: &str) -> Result<String> {
    let key = "pub const ALL: [Route; ";
    let i = src
        .find(key)
        .ok_or_else(|| StudioError(format!("{name} has no list of every route.")))?
        + key.len();
    let j = i + src[i..].find(']').unwrap_or(0);
    let k: usize = src[i..j].trim().parse().map_err(|_| {
        StudioError(format!(
            "{name} counts its routes in a way Studio does not know."
        ))
    })?;
    Ok(format!("{}{}{}", &src[..i], k.saturating_sub(1), &src[j..]))
}

// --------------------------------------------------------------------- pieces

/// One of the app's own pieces that can be put on a screen of yours.
#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    pub id: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    #[serde(skip)]
    pub code: &'static str,
    #[serde(skip)]
    imports: &'static [(&'static str, &'static [&'static str])],
    /// What it is called in its flag, when it looks as if it does something.
    #[serde(skip)]
    flag: Option<&'static str>,
}

const PARTS: &str = "round/parts.slint";
const WIDGETS: &str = "widgets.slint";

/// The pieces, in their groups' order.
pub const PIECES: [Piece; 18] = [
    Piece {
        id: "page-title",
        group: "Titles and text",
        name: "Page title",
        about: "The big title at the top of a page.",
        code: "PageTitle { text: \"Page title\"; }",
        imports: &[(PARTS, &["PageTitle"])],
        flag: None,
    },
    Piece {
        id: "section-title",
        group: "Titles and text",
        name: "Section title",
        about: "The title of a part of a page or of a panel.",
        code: "SectionTitle { text: \"Section title\"; }",
        imports: &[(PARTS, &["SectionTitle"])],
        flag: None,
    },
    Piece {
        id: "row-title",
        group: "Titles and text",
        name: "Row title",
        about: "A short bold line over a row of text.",
        code: "RowTitle { text: \"Row title\"; }",
        imports: &[(PARTS, &["RowTitle"])],
        flag: None,
    },
    Piece {
        id: "step-kicker",
        group: "Titles and text",
        name: "Step line",
        about: "The small capitals over a step's title.",
        code: "StepKicker { text: \"STEP 1 OF 3\"; }",
        imports: &[(PARTS, &["StepKicker"])],
        flag: None,
    },
    Piece {
        id: "step-head",
        group: "Titles and text",
        name: "Step heading",
        about: "Step line, title and intro together, as a step of Create has.",
        code: "StepHead { kicker: \"STEP 1 OF 3\"; title: \"Step title\"; intro: \"What this step is for.\"; }",
        imports: &[(PARTS, &["StepHead"])],
        flag: None,
    },
    Piece {
        id: "intro",
        group: "Titles and text",
        name: "Intro",
        about: "The muted lines under a page title.",
        code: "PageIntro { text: \"A line or two that say what this part is for.\"; }",
        imports: &[(PARTS, &["PageIntro"])],
        flag: None,
    },
    Piece {
        id: "body",
        group: "Titles and text",
        name: "Text",
        about: "Ordinary text in the app's body type.",
        code: "Body { text: \"Ordinary text. Click it to change the words.\"; }",
        imports: &[("round/balance.slint", &["Body"])],
        flag: None,
    },
    Piece {
        id: "button",
        group: "Buttons and choices",
        name: "Button",
        about: "An ordinary button. Wire it to a screen under Part.",
        code: "IceButton { label: \"Button\"; }",
        imports: &[(WIDGETS, &["IceButton"])],
        flag: Some("Button"),
    },
    Piece {
        id: "main-button",
        group: "Buttons and choices",
        name: "Main button",
        about: "The filled button for the main way on.",
        code: "IceButton { label: \"Continue\"; primary: true; }",
        imports: &[(WIDGETS, &["IceButton"])],
        flag: Some("Button"),
    },
    Piece {
        id: "pill-row",
        group: "Buttons and choices",
        name: "Pill row",
        about: "A row of choices; one is chosen.",
        code: "PillRow {\n    Pill { label: \"First\"; chosen: true; }\n    Pill { label: \"Second\"; }\n    Pill { label: \"Third\"; }\n}",
        imports: &[(PARTS, &["Pill", "PillRow"])],
        flag: Some("Choices"),
    },
    Piece {
        id: "pill",
        group: "Buttons and choices",
        name: "Pill",
        about: "One choice, to put in a pill row.",
        code: "Pill { label: \"Choice\"; }",
        imports: &[(PARTS, &["Pill"])],
        flag: Some("Choice"),
    },
    Piece {
        id: "field",
        group: "Fields",
        name: "Field",
        about: "A labelled input field, as the app's own forms have.",
        code: "GuardedField { label: \"Label\"; }",
        imports: &[(PARTS, &["GuardedField"])],
        flag: Some("Field"),
    },
    Piece {
        id: "panel",
        group: "Panels and notices",
        name: "Panel",
        about: "A raised panel with a title and text; put more inside it.",
        code: "Panel {\n    VerticalLayout {\n        padding: Theme.sp-16;\n        spacing: Theme.sp-8;\n        SectionTitle { text: \"Panel title\"; }\n        Body { text: \"What the panel holds.\"; }\n    }\n}",
        imports: &[
            (WIDGETS, &["Panel"]),
            ("theme.slint", &["Theme"]),
            (PARTS, &["SectionTitle"]),
            ("round/balance.slint", &["Body"]),
        ],
        flag: None,
    },
    Piece {
        id: "section",
        group: "Panels and notices",
        name: "Section",
        about: "A quieter card around a part of a page.",
        code: "SectionSurface {\n    VerticalLayout {\n        padding: Theme.sp-16;\n        spacing: Theme.sp-8;\n        Body { text: \"A section of the page.\"; }\n    }\n}",
        imports: &[
            (WIDGETS, &["SectionSurface"]),
            ("theme.slint", &["Theme"]),
            ("round/balance.slint", &["Body"]),
        ],
        flag: None,
    },
    Piece {
        id: "notice",
        group: "Panels and notices",
        name: "Notice",
        about: "An amber line with a warning sign.",
        code: "ActionNotice { text: \"Something to know before going on.\"; }",
        imports: &[(WIDGETS, &["ActionNotice"])],
        flag: None,
    },
    Piece {
        id: "note-card",
        group: "Panels and notices",
        name: "Note card",
        about: "A boxed note with a small heading.",
        code: "NoteCard { lead: \"NOTE\"; body: \"Something worth knowing here.\"; }",
        imports: &[("wizard/parts.slint", &["NoteCard"])],
        flag: None,
    },
    Piece {
        id: "icon",
        group: "Pictures",
        name: "Icon",
        about: "A line icon in the app's style (a tick).",
        code: "Icon { d: \"M5 12.5 L10 17.5 L19 7\"; stroke: Theme.ice; }",
        imports: &[(WIDGETS, &["Icon"]), ("theme.slint", &["Theme"])],
        flag: None,
    },
    Piece {
        id: "shield",
        group: "Pictures",
        name: "Shield",
        about: "The Refugium shield.",
        code: "Shield { }",
        imports: &[(WIDGETS, &["Shield"])],
        flag: None,
    },
];

/// The piece called `id`.
pub fn piece(id: &str) -> Result<&'static Piece> {
    PIECES
        .iter()
        .find(|x| x.id == id || x.name.eq_ignore_ascii_case(id))
        .ok_or_else(|| StudioError(format!("There is no piece “{id}”. `pieces` lists them.")))
}

/// Where a piece goes, from the selected part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum Place {
    Before,
    After,
    Inside,
}

/// Why nothing can go on this part, or None.
fn not_here(t: &Tree, e: usize) -> Option<&'static str> {
    if on_yours(t, e) {
        return None;
    }
    if t.base.in_yours(&t.elems[e].file) {
        return Some("That is not a part of a screen.");
    }
    Some(ORIGINAL)
}

/// The column or row of a container that its pieces go in.
fn room_in(t: &Tree, e: usize) -> Option<usize> {
    if matches!(ops::lay(t, e), Lay::Column | Lay::Row) {
        return Some(e);
    }
    match t.elems[e].children[..] {
        [one] if matches!(ops::lay(t, one), Lay::Column | Lay::Row) => Some(one),
        _ => None,
    }
}

/// Put a piece before or after the selected part, or inside it.
pub fn add_piece(p: &Project, address: &str, id: &str, place: Place) -> Result<Outcome> {
    let pc = piece(id)?;
    let t = Tree::load(p)?;
    let mut e = t.find(address)?;
    if let Some(why) = not_here(&t, e) {
        return err(why);
    }
    // Before or after a button that sits in a row in a column: before or after
    // its row, unless the piece is another button for that row.
    let row_kind = matches!(pc.id, "button" | "main-button" | "pill");
    if place != Place::Inside
        && let Some(row) = t.elems[e].parent
        && t.elems[row].type_name == "HorizontalLayout"
        && (t.elems[row].parent).is_some_and(|g| ops::lay(&t, g) == Lay::Column)
        && (t.elems[row].children.len() == 1 || !row_kind)
    {
        e = row;
    }
    let file = t.elems[e].file.clone();
    let text = &t.files[&file].text;
    let (parent, n, at, pad, lead) = match place {
        Place::Before | Place::After => {
            let Some(parent) = t.elems[e].parent else {
                return err("This is the whole screen. Put the piece inside it.");
            };
            if !matches!(ops::lay(&t, parent), Lay::Column | Lay::Row) {
                return err(
                    "This part is not in a row or a column, so nothing can go before or after it. Put the piece inside it instead.",
                );
            }
            let i = t.elems[parent]
                .children
                .iter()
                .position(|&k| k == e)
                .unwrap_or(0);
            let r = t.elems[e].outer.clone();
            let pad = ops::indent(&t, &file, r.start);
            if place == Place::Before {
                (parent, i, r.start, pad, false)
            } else {
                (parent, i + 1, r.end, pad, true)
            }
        }
        Place::Inside => {
            let Some(room) = room_in(&t, e) else {
                return err("There is no room inside this part. Put the piece before or after it.");
            };
            let kids = &t.elems[room].children;
            match kids.last() {
                Some(&last) => {
                    let r = t.elems[last].outer.clone();
                    (
                        room,
                        kids.len(),
                        r.end,
                        ops::indent(&t, &file, r.start),
                        true,
                    )
                }
                None => {
                    let el = &t.elems[room];
                    let pad = format!("{}    ", ops::indent(&t, &file, el.outer.start));
                    (room, 0, el.body.end, pad, true)
                }
            }
        }
    };
    // A button or a pill in a column keeps its own width, as the Back button does.
    let wrap =
        matches!(pc.id, "button" | "main-button" | "pill") && ops::lay(&t, parent) == Lay::Column;
    let code = if wrap {
        format!(
            "HorizontalLayout {{\n    alignment: start;\n    {}\n}}",
            pc.code
        )
    } else {
        pc.code.to_owned()
    };
    let code = code.replace('\n', &format!("\n{pad}"));
    let new = if lead {
        // Inside an empty `{ }` the closing brace gets a line of its own.
        let close = if place == Place::Inside && t.elems[parent].children.is_empty() {
            format!("\n{}", &pad[..pad.len().saturating_sub(4)])
        } else {
            String::new()
        };
        format!("\n{pad}{code}{close}")
    } else {
        format!("{code}\n{pad}")
    };
    let _ = text;
    let mut edits = vec![(at..at, new)];
    for (from, names) in pc.imports {
        edits.extend(ops::import_edit(&t, &file, from, names));
    }
    let pa = t.address(parent);
    let address = ops::child(&pa, n);
    // The piece itself, inside its row when it has one.
    let address = if wrap {
        ops::child(&address, 0)
    } else {
        address
    };
    let screen = screen_title(p, &t, &file);
    let mut c = Change::new(format!("Put “{}” on “{screen}”", pc.name), address.clone());
    c.on = Some(pa.clone());
    c.shifts.push((pa, Shift::In(n)));
    if let Some(kind) = pc.flag {
        let words = pc.code.split('"').nth(1).unwrap_or(pc.name);
        c.add_flags.push(Flag {
            kind: NO_CODE.into(),
            address,
            text: format!("{kind} “{words}” on “{screen}”: added in Studio, no code behind it."),
        });
    }
    c.slint(&t, &file, edits);
    ops::commit(p, c)
}

fn screen_title(p: &Project, t: &Tree, file: &str) -> String {
    screens::list(p, t)
        .ok()
        .and_then(|v| {
            v.into_iter().find(|s| {
                t.find(&s.address)
                    .ok()
                    .and_then(|e| t.comp_of(screens::screen_element(t, e)))
                    .is_some_and(|c| t.comps[c].file == file)
            })
        })
        .map_or_else(|| file.to_owned(), |s| s.title)
}

/// Delete a part of a screen of yours.
pub fn delete_part(p: &Project, address: &str) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let e = t.find(address)?;
    if registry_use(&t, e) {
        return err(WHOLE_SCREEN);
    }
    if let Some(why) = not_here(&t, e) {
        return err(if why == ORIGINAL {
            "This is one of the Original screens: hide the part instead. Deleting parts is for Your screens."
        } else {
            why
        });
    }
    let Some(mut parent) = t.elems[e].parent else {
        return err("This is the whole screen. Delete the screen under This screen.");
    };
    let mut e = e;
    // A button alone in its row goes with its row.
    while t.elems[parent].children.len() == 1
        && t.elems[parent].type_name == "HorizontalLayout"
        && let Some(up) = t.elems[parent].parent
    {
        (e, parent) = (parent, up);
    }
    let file = t.elems[e].file.clone();
    let text = &t.files[&file].text;
    let mut r = t.elems[e].outer.clone();
    // The whole line, when the part is alone on it.
    let ls = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
    let le = text[r.end..]
        .find('\n')
        .map_or(text.len(), |i| r.end + i + 1);
    if text[ls..r.start].trim().is_empty() && text[r.end..le].trim().is_empty() {
        r = ls..le;
    }
    let i = t.elems[parent]
        .children
        .iter()
        .position(|&k| k == e)
        .unwrap_or(0);
    let screen = screen_title(p, &t, &file);
    let mut c = Change::new(
        format!("Deleted {} from “{screen}”", ops::title(&t, e)),
        t.address(parent),
    );
    c.shifts.push((t.address(parent), Shift::Out(i)));
    let mut edits = without(&t, e)?;
    edits.push((r, String::new()));
    c.slint(&t, &file, edits);
    ops::commit(p, c)
}

/// What the rest of the screen reads from the parts named in `e`, as it is
/// once they are gone: no size, not pressed, no words. So a frame that takes
/// its height from a part does not keep that part from being deleted.
fn without(t: &Tree, e: usize) -> Result<Vec<(Range<usize>, String)>> {
    let named: Vec<(&str, usize)> = t
        .subtree(e)
        .into_iter()
        .filter_map(|x| Some((t.elems[x].name.as_deref()?, x)))
        .collect();
    let gone = &t.elems[e].outer;
    let root = &t.elems[t.comps[t.elems[e].comp].root];
    let mut out = vec![];
    for q in root.node.descendants() {
        let at = trimmed(&q);
        if q.kind() != SyntaxKind::QualifiedName || gone.contains(&at.start) {
            continue;
        }
        let ids: Vec<String> = q
            .children_with_tokens()
            .filter_map(|x| x.into_token())
            .filter(|x| x.kind() == SyntaxKind::Identifier)
            .map(|x| x.text().replace('_', "-"))
            .collect();
        let Some(&(name, x)) = named
            .iter()
            .find(|n| Some(&*n.0.replace('_', "-")) == ids.first().map(|s| &**s))
        else {
            continue;
        };
        let none = (ids.len() == 2).then(|| nothing(t, x, &ids[1])).flatten();
        let Some(none) = none else {
            return err(format!(
                "Another part of this screen needs {} ({name}). Delete the part around both instead.",
                ops::title(t, x)
            ));
        };
        out.push((at, none.to_owned()));
    }
    Ok(out)
}

/// The value of a property of a part that is not there.
fn nothing(t: &Tree, e: usize, prop: &str) -> Option<&'static str> {
    let mut at = Some(e);
    while let Some(x) = at {
        if let Some(ty) = t.elems[x].props.get(prop) {
            return match ty.as_str() {
                "length" => Some("0px"),
                "bool" => Some("false"),
                "string" => Some("\"\""),
                "int" | "float" => Some("0"),
                _ => None,
            };
        }
        at = t.comp_of(x).map(|c| t.comps[c].root).filter(|&r| r != x);
    }
    match prop {
        "x" | "y" | "width" | "height" | "font-size" | "mouse-x" | "mouse-y" | "border-radius"
        | "border-width" | "spacing" | "padding" => Some("0px"),
        p if ["min-", "max-", "preferred-"]
            .iter()
            .any(|s| p.starts_with(s)) =>
        {
            Some("0px")
        }
        "has-hover" | "pressed" | "has-focus" | "visible" | "enabled" | "checked" => Some("false"),
        "text" => Some("\"\""),
        "opacity" => Some("0"),
        _ => None,
    }
}

// ----------------------------------------------------- templates and copies

/// The flag of a copied button or field.
pub const COPIED: &str = "copied";

/// What a new screen starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Blank,
    Step,
    Dialog,
    Form,
    Notice,
}

/// The starts, with their names.
pub const STARTS: [(Start, &str); 5] = [
    (Start::Blank, "Blank"),
    (Start::Step, "Step"),
    (Start::Dialog, "Dialog"),
    (Start::Form, "Form"),
    (Start::Notice, "Notice"),
];

/// Where a copy came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyOf {
    pub from: String,
    pub original: String,
    /// The parts the wallet repeats, which stand once in the copy.
    pub once: Vec<String>,
}

/// The first line of a copy's file that names the screen it was copied from.
pub const COPY_FROM: &str = "// Studio copy of: ";
/// The line that names the original screen at the start of a row of copies.
pub const COPY_ORIGINAL: &str = "// Studio original: ";
/// A line for each repeated part that stands once in the copy.
pub const COPY_ONCE: &str = "// Studio once: ";

/// Where a screen of yours was copied from, when it is a copy.
pub fn copy_of(p: &Project, route: &str) -> Option<CopyOf> {
    let t = Tree::load(p).ok()?;
    let (_, n) = find_yours(p, &t, route).ok()?;
    let mut c = copy_in(&t.files.get(&n.file)?.text)?;
    // A line about a part the holder has changed since is no longer true.
    c.once = crate::export::still_once(p, &t, &n.file, c.once);
    Some(c)
}

/// The same, from the copy's source.
pub fn copy_in(text: &str) -> Option<CopyOf> {
    // Anywhere in the file: a line put above the header by hand must not
    // take the copy's funds mark away (SP-5).
    let line = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|r| r.trim().to_owned())
    };
    let from = line(COPY_FROM)?;
    let original = line(COPY_ORIGINAL).unwrap_or_else(|| from.clone());
    let once = text
        .lines()
        .filter_map(|l| l.strip_prefix(COPY_ONCE))
        .map(|l| l.trim().to_owned())
        .collect();
    Some(CopyOf {
        from,
        original,
        once,
    })
}

/// An edit's words as phase 1 first wrote them ("Put in a intro on
/// “yours/backup-check.slint”"), as they read today.
pub fn reword(p: &Project, label: &str) -> String {
    let Some(rest) = label
        .strip_prefix("Put in an ")
        .or_else(|| label.strip_prefix("Put in a "))
    else {
        return label.to_owned();
    };
    let Some((what, file)) = rest.split_once(" on “") else {
        return label.to_owned();
    };
    let file = file.trim_end_matches('”');
    if !p.manifest().in_yours(file) || !file.ends_with(".slint") {
        return label.to_owned();
    }
    let name = piece(what).map_or_else(|_| ops::capital(what), |pc| pc.name.to_owned());
    let screen = Tree::load(p)
        .map(|t| screen_title(p, &t, file))
        .unwrap_or_else(|_| file.to_owned());
    format!("Put “{name}” on “{screen}”")
}
