//! A copy of a screen, put under Your screens and disconnected from the
//! wallet's code. It looks like its source, but nothing on it reaches wallet
//! code: no callback is kept, no binding to wallet state, and text the program
//! set becomes fixed sample words. Buttons do nothing until they are wired to a
//! screen, fields hold nothing, and each of them is flagged.
//!
//! How: the source screen's elements are written out again one by one. A
//! piece of the app (one of its components) is kept as it is only when its own
//! source reaches no wallet state and calls no program callback (the seed
//! guards of a field excepted: they refuse seed words and touch no wallet).
//! Any other component is unfolded into its own parts, the same way.
//! What a binding may name: literals, the app's style (`Theme`, `Motion` and
//! globals of constants), the parts of the copy itself and their size.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use i_slint_compiler::parser::{NodeOrToken, SyntaxKind, SyntaxNode};
use serde::Deserialize;

use crate::flags::Flag;
use crate::live::{self, Live};
use crate::ops::Outcome;
use crate::project::{Project, Result, StudioError, err};
use crate::screens;
use crate::slint_tree::{Tree, Wrap};
use crate::yours::{self, COPIED, COPY_FROM, COPY_ORIGINAL, Names};

mod held;
pub use held::SeenPart;
use held::{Held, Here, V};

/// The words a text the program sets becomes when nothing better is known.
pub const SAMPLE: &str = "Sample words";

/// What the app showed of the screen when it was copied. With none, every part
/// the screen can show is copied.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Seen {
    /// The addresses of the parts that showed; `None`: every part.
    pub shown: Option<HashSet<String>>,
    /// The words on the screen and the parts that show them, inner first.
    pub texts: Vec<SeenText>,
    /// What the app's globals held, by global and property.
    #[serde(default)]
    pub state: serde_json::Value,
    /// Every part in the app, with where it stood and what its bindings came
    /// to. With them the copy has exactly these parts, each row of a list too.
    #[serde(default)]
    pub parts: Vec<SeenPart>,
}

/// Words on the screen.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SeenText {
    pub text: String,
    pub at: Vec<String>,
    /// Typed in a field (a copy's fields hold nothing).
    #[serde(default)]
    pub field: bool,
}

/// Slint's own functions and namespaces a binding may use.
const FUNCTIONS: [&str; 17] = [
    "min", "max", "abs", "round", "ceil", "floor", "sqrt", "mod", "pow", "rgb", "rgba", "hsv",
    "clamp", "sign", "Math", "Colors", "Key",
];
/// Slint's enums.
const ENUMS: [&str; 16] = [
    "TextHorizontalAlignment",
    "TextVerticalAlignment",
    "TextWrap",
    "TextOverflow",
    "ImageFit",
    "ImageRendering",
    "ImageTiling",
    "LayoutAlignment",
    "FillRule",
    "MouseCursor",
    "InputType",
    "AccessibleRole",
    "LineCap",
    "Orientation",
    "StandardButtonKind",
    "TextStrokeStyle",
];
/// Enum values bindings write bare (`wrap: word-wrap`): no part of the copy
/// may take one as its name, or the bare value would name the part.
const BARE: [&str; 40] = [
    "word-wrap",
    "no-wrap",
    "char-wrap",
    "elide",
    "clip",
    "left",
    "right",
    "center",
    "start",
    "end",
    "stretch",
    "space-between",
    "space-around",
    "space-evenly",
    "top",
    "bottom",
    "contain",
    "cover",
    "fill",
    "preserve",
    "smooth",
    "pixelated",
    "repeat",
    "round",
    "password",
    "text",
    "number",
    "decimal",
    "pointer",
    "default",
    "horizontal",
    "vertical",
    "button",
    "checkbox",
    "none",
    "nonzero",
    "evenodd",
    "butt",
    "list",
    "tab",
];
/// What a binding may read of the copy's whole screen.
const GEOMETRY: [&str; 2] = ["width", "height"];
/// Builtin properties that hold words.
const WORDS: [&str; 5] = [
    "text",
    "placeholder-text",
    "accessible-label",
    "accessible-description",
    "title",
];
/// Builtin fields.
const INPUTS: [&str; 5] = ["TextInput", "LineEdit", "TextEdit", "SpinBox", "ComboBox"];
/// Handlers that make an element a button.
const CLICKS: [&str; 5] = ["clicked", "activated", "pressed", "tapped", "chosen"];

/// One element of the copy.
#[derive(Default)]
struct Node {
    /// `if cond: ` when a condition of style only is kept.
    cond: Option<Piece>,
    name: Option<String>,
    ty: String,
    members: Vec<(String, Piece)>,
    kids: Vec<Node>,
    /// Button or Field, when it looks as if it works.
    flag: Option<&'static str>,
    /// Lines written as they are, after the members (a handler of Studio's own).
    lines: Vec<String>,
    /// The copy's "once" lines about this part, each with the properties the
    /// sample words stand in (none for a part the wallet repeats).
    once: Vec<(String, Vec<String>)>,
    /// What it shows that is live in the wallet, and is fixed in the copy.
    live: Option<Live>,
}

/// What the copy keeps to know of its first form: what each "once" line is
/// about, and which parts were live.
#[derive(Default)]
struct Told {
    once: crate::export::About,
    live: live::Parts,
}

/// An expression written for the copy, with the parts of the copy it names.
#[derive(Clone, Debug)]
struct Piece {
    text: String,
    names: Vec<String>,
}

/// What a property of an unfolded piece stands for in the copy.
#[derive(Clone, Debug)]
enum Param {
    /// What the source sets it to, said by the copy.
    Known(String),
    /// What the source set reached the program: a stand-in (the piece's own
    /// default, words, or nothing). A condition on it is not decided by it.
    Stand(String),
    Gone,
}

impl Param {
    fn say(&self, strict: bool) -> Option<String> {
        match self {
            Param::Known(s) => Some(format!("({s})")),
            Param::Stand(s) if !strict => Some(format!("({s})")),
            _ => None,
        }
    }
}

/// The plain value of a type, for a property whose value is left out.
fn zero(ty: &str) -> Option<&'static str> {
    Some(match ty.trim() {
        "int" | "float" => "0",
        "length" | "physical-length" | "relative-font-size" => "0px",
        "bool" => "false",
        "string" => "\"\"",
        "brush" | "color" => "transparent",
        "duration" => "0ms",
        "angle" => "0deg",
        "percent" => "0%",
        _ => return None,
    })
}

/// The children of a component being unfolded, put where it says `@children`.
struct Slot {
    elem: usize,
    scope: Rc<Scope>,
}

/// Where an element is being written: the component it belongs to, unfolded
/// inside which uses.
#[derive(Clone)]
struct Scope {
    comp: usize,
    /// The copy's own root: `root.width` is the copy's.
    top: bool,
    /// Names in the component to names in the copy.
    names: HashMap<String, String>,
    /// The component's declared properties and what they stand for here, when
    /// that is something the copy may say.
    params: HashMap<String, Param>,
    /// The uses being unfolded, outermost first.
    uses: Vec<usize>,
    slot: Option<Rc<Slot>>,
}

/// Where a part stood in the app, and what its bindings came to when it is not
/// a piece kept whole.
type Stood = ([f64; 4], Option<HashMap<String, V>>);

struct Copier<'a> {
    t: &'a Tree,
    seen: Option<&'a Seen>,
    style: HashSet<String>,
    safe: RefCell<HashMap<usize, bool>>,
    /// File in the UI folder to names imported from it.
    imports: BTreeMap<String, BTreeSet<String>>,
    /// Name imported to the file it comes from.
    imported: HashMap<String, String>,
    std: BTreeSet<String>,
    taken: HashSet<String>,
    globals: HashMap<String, usize>,
    checking: HashSet<(usize, String)>,
    /// The names a list gives each of its rows, in the rows being written.
    loops: Vec<String>,
    /// Private properties left out (worked out from what the copy lacks).
    gone: HashSet<String>,
    /// The element whose binding is being written (`self`).
    me: Option<usize>,
    /// Writing a condition: a stand-in does not decide it.
    strict: bool,
    /// Dialogs listed as screens of their own: with nothing seen,
    /// they are left out of a copy of the screen they open on.
    apart: HashSet<String>,
    /// The files copied from.
    read: BTreeSet<String>,
    /// A word the app showed went into the copy.
    shown_words: Cell<bool>,
    /// What the copy does not have as the wallet shows it, part by part.
    unlike: RefCell<Vec<String>>,
    /// The same, as they come, for the part being written to take.
    noted: RefCell<Vec<String>>,
    /// What the app held, when it said so.
    held: Option<Held>,
    /// The names a list gives its rows, with the component they are in and
    /// what they stand for in the row being written.
    vals: Vec<(usize, String, Option<V>)>,
    /// The row being written of each `for` around, outer first.
    rows: Vec<usize>,
    /// Where the parts around the one being written stood in the window, outer
    /// first, and whether that is the part right around the next one: the app
    /// has no place for some.
    frames: Vec<([f64; 4], bool)>,
}

fn kids_of(n: &SyntaxNode) -> Vec<SyntaxNode> {
    n.children().collect()
}

pub(crate) fn ident_tokens(n: &SyntaxNode) -> Vec<String> {
    n.children_with_tokens()
        .filter_map(|t| t.into_token())
        .filter(|t| t.kind() == SyntaxKind::Identifier)
        .map(|t| t.text().replace('_', "-"))
        .collect()
}

/// `a/b/../c` with the dots resolved; dots that go above the start are kept.
pub(crate) fn resolve(from_dir: &[&str], path: &str) -> String {
    let mut parts: Vec<String> = from_dir.iter().map(|s| (*s).to_owned()).collect();
    for p in path.split('/') {
        match p {
            ".." => {
                if parts.last().is_some_and(|l| l != "..") {
                    parts.pop();
                } else {
                    parts.push("..".into());
                }
            }
            "." | "" => {}
            p => parts.push(p.to_owned()),
        }
    }
    parts.join("/")
}

impl<'a> Copier<'a> {
    fn new(t: &'a Tree, seen: Option<&'a Seen>) -> Copier<'a> {
        let mut style = HashSet::new();
        let mut globals = HashMap::new();
        for (i, c) in t.comps.iter().enumerate() {
            if !c.is_global {
                continue;
            }
            globals.insert(c.name.clone(), i);
            let root = &t.elems[c.root];
            let text = root.node.text().to_string();
            let constants = root.callbacks.is_empty()
                && !text.contains("in property")
                && !text.contains("in-out property");
            let ftext = &t.files[&c.file].text;
            let exported = ftext.contains(&format!("export global {} ", c.name))
                || ftext.contains(&format!("export global {}{{", c.name));
            if exported && (constants || c.name == "Theme" || c.name == "Motion") {
                style.insert(c.name.clone());
            }
        }
        Copier {
            t,
            seen,
            style,
            safe: RefCell::new(HashMap::new()),
            read: BTreeSet::new(),
            shown_words: Cell::new(false),
            unlike: RefCell::new(vec![]),
            noted: RefCell::new(vec![]),
            imports: BTreeMap::new(),
            imported: HashMap::new(),
            std: BTreeSet::new(),
            taken: HashSet::new(),
            globals,
            checking: HashSet::new(),
            loops: vec![],
            gone: HashSet::new(),
            me: None,
            strict: false,
            apart: HashSet::new(),
            held: seen.and_then(|s| Held::new(t, &s.state, &s.parts)),
            vals: vec![],
            rows: vec![],
            frames: vec![],
        }
    }

    /// Whether a component can be kept as it is: exported, and nothing in its
    /// own source (or in the pieces it uses) reaches wallet state or calls a
    /// program callback, the seed guards excepted.
    fn safe(&self, c: usize) -> bool {
        if let Some(&s) = self.safe.borrow().get(&c) {
            return s;
        }
        self.safe.borrow_mut().insert(c, false);
        let t = self.t;
        let comp = &t.comps[c];
        let text = &t.files[&comp.file].text;
        let exported = text.contains(&format!("export component {} ", comp.name))
            || text.contains(&format!("export component {}{{", comp.name));
        let mut ok =
            exported && !comp.is_global && self.reaches(&t.elems[comp.root].node).is_empty();
        if ok {
            for e in (0..t.elems.len()).filter(|&e| t.elems[e].comp == c) {
                if let Some(k) = t.comp_of(e)
                    && !self.safe(k)
                {
                    ok = false;
                    break;
                }
            }
        }
        self.safe.borrow_mut().insert(c, ok);
        ok
    }

    /// What a piece of source reaches of the wallet: `XBridge.member` (the seed
    /// guards excepted) and calls to a callback of a global.
    fn reaches(&self, n: &SyntaxNode) -> Vec<String> {
        let toks: Vec<_> = n
            .descendants_with_tokens()
            .filter_map(|t| t.into_token())
            .filter(|t| !matches!(t.kind(), SyntaxKind::Whitespace | SyntaxKind::Comment))
            .collect();
        let mut out = vec![];
        for w in toks.windows(3) {
            if w[0].kind() != SyntaxKind::Identifier
                || w[1].kind() != SyntaxKind::Dot
                || w[2].kind() != SyntaxKind::Identifier
            {
                continue;
            }
            let (g, m) = (w[0].text().replace('_', "-"), w[2].text().replace('_', "-"));
            let Some(&gc) = self.globals.get(&g) else {
                continue;
            };
            let guard = g == "RoundBridge" && self.t.base.funds.guard_callbacks.contains(&m);
            if guard {
                continue;
            }
            let calls = self.t.elems[self.t.comps[gc].root].callbacks.contains(&m);
            if g.ends_with("Bridge") || calls {
                out.push(format!("{g}.{m}"));
            }
        }
        out
    }

    /// Whether the app showed this part (with nothing seen: every part).
    fn shows(&self, e: usize) -> bool {
        match self.seen.and_then(|s| s.shown.as_ref()) {
            Some(set) => set.contains(&self.t.address(e)),
            None => true,
        }
    }

    /// Note that a part is not as the wallet shows it.
    fn unlike(&self, e: usize, how: &str) {
        let line = format!("{}: {how}", crate::ops::title(self.t, e));
        self.noted.borrow_mut().push(line.clone());
        let mut all = self.unlike.borrow_mut();
        if !all.contains(&line) {
            all.push(line);
        }
    }

    /// The words the app showed for a property of a part, or the sample words.
    fn words(&self, owner: usize, prop: &str, sc: &Scope) -> String {
        self.words_seen(owner, prop, sc).unwrap_or_else(|| {
            self.unlike(
                owner,
                "the wallet fills in its words; “Sample words” stands in their place",
            );
            SAMPLE.into()
        })
    }

    fn words_seen(&self, owner: usize, prop: &str, sc: &Scope) -> Option<String> {
        let t = self.t;
        let seen = self.seen?;
        let me = t.address(owner);
        let uses: Vec<String> = sc.uses.iter().map(|&u| t.address(u)).collect();
        let cands: Vec<&SeenText> = seen
            .texts
            .iter()
            .filter(|s| s.at.contains(&me) && uses.iter().all(|u| s.at.contains(u)))
            .collect();
        // In a piece: the text in it that shows this property.
        let inner = t.comp_of(owner).and_then(|c| {
            (0..t.elems.len())
                .filter(|&e| t.elems[e].comp == c)
                .find(|&e| {
                    t.elems[e].binds.iter().any(|b| {
                        b.name == "text"
                            && b.expr.as_ref().is_some_and(|x| {
                                x.descendants()
                                    .filter(|d| d.kind() == SyntaxKind::QualifiedName)
                                    .any(|q| {
                                        let i = ident_tokens(&q);
                                        i == [prop] || i == ["root", prop]
                                    })
                            })
                    })
                })
        });
        let pick = match inner {
            Some(i) => {
                let a = t.address(i);
                cands.iter().find(|s| s.at.contains(&a)).copied()
            }
            None if t.comp_of(owner).is_none() => {
                cands.iter().find(|s| s.at.first() == Some(&me)).copied()
            }
            // A piece that shows one text: that one.
            None => match cands[..] {
                [one] => Some(one),
                _ => None,
            },
        };
        pick.map(|s| {
            self.shown_words.set(true);
            s.text.clone()
        })
    }

    /// The value of the binding `name`, as the copy writes it. A role is one of
    /// Slint's own words, whatever a part that is gone called its properties.
    fn as_said(&mut self, name: &str, n: &SyntaxNode, file: &str, sc: &Scope) -> Option<Piece> {
        let raw = n.text().to_string();
        let word = raw.trim().trim_end_matches(';').trim_end();
        if name == "accessible-role"
            && word.chars().all(|c| c.is_alphanumeric() || c == '-')
            && !sc.params.contains_key(word)
        {
            return Some(Piece {
                text: word.to_owned(),
                names: vec![],
            });
        }
        self.rewrite(n, file, sc)
    }

    /// An expression as the copy writes it, or None when it reaches anything the
    /// copy may not.
    fn rewrite(&mut self, n: &SyntaxNode, file: &str, sc: &Scope) -> Option<Piece> {
        let mut out = Piece {
            text: String::new(),
            names: vec![],
        };
        if self.write(n, file, sc, &mut out).is_none() {
            // What the copy may not name, it says as the app had it.
            let v = self.value(n, &Here::new(sc, self.me))?;
            out = Piece {
                text: v.say()?,
                names: vec![],
            };
        }
        Some(out)
    }

    /// A picture's address, as the copy writes it.
    fn image(&self, n: &SyntaxNode, file: &str) -> Option<String> {
        let raw = n.text().to_string();
        let q1 = raw.find('"')?;
        let q2 = q1 + 1 + raw[q1 + 1..].find('"')?;
        let path = &raw[q1 + 1..q2];
        let new = if path.starts_with('/') {
            path.to_owned()
        } else {
            let dir: Vec<&str> = file.split('/').collect();
            let dir = &dir[..dir.len() - 1];
            format!("{}{}", self.t.base.yours_up(), resolve(dir, path))
        };
        Some(format!("{}{new}{}", &raw[..=q1], &raw[q2..]))
    }

    fn write(&mut self, n: &SyntaxNode, file: &str, sc: &Scope, out: &mut Piece) -> Option<()> {
        for c in n.children_with_tokens() {
            match c {
                NodeOrToken::Token(tok) => out.text.push_str(tok.text()),
                NodeOrToken::Node(node) => match node.kind() {
                    SyntaxKind::QualifiedName => {
                        let ids = ident_tokens(&node);
                        let first = ids.first()?.clone();
                        let raw = node.text().to_string();
                        let lead: String = raw.chars().take_while(|c| c.is_whitespace()).collect();
                        let trail: String = {
                            let t = raw.trim_end();
                            raw[t.len()..].to_owned()
                        };
                        let body = raw.trim();
                        let said: String = if first == "root" && ids.len() == 2 {
                            if let Some(v) = sc.params.get(&ids[1]) {
                                v.say(self.strict || self.held.is_some())?
                            } else if sc.top && GEOMETRY.contains(&ids[1].as_str()) {
                                body.to_owned()
                            } else {
                                return None;
                            }
                        } else if self.style.contains(&first) {
                            let g = self.globals[&first];
                            let f = self.t.comps[g].file.clone();
                            self.import(&f, &first);
                            body.to_owned()
                        } else if first == "self" || first == "parent" {
                            let of = if first == "self" {
                                self.me
                            } else {
                                self.me.and_then(|e| self.t.elems[e].parent)
                            };
                            if ids.len() > 1
                                && let Some(of) = of
                                && !self.elem_member_ok(of, &ids[1], file, sc)
                            {
                                return None;
                            }
                            body.to_owned()
                        } else if let Some(m) = sc.names.get(&first) {
                            if ids.len() > 1 && !self.member_ok(sc, &first, &ids[1], file) {
                                return None;
                            }
                            out.names.push(m.clone());
                            let rest: Vec<&str> = body.splitn(2, '.').skip(1).collect();
                            match rest.first() {
                                Some(r) => format!("{m}.{r}"),
                                None => m.clone(),
                            }
                        } else if ids.len() == 1
                            && (self.loops.contains(&first) || self.gone.contains(&first))
                        {
                            // One row of a list is copied; what the list held
                            // is gone.
                            return None;
                        } else if ids.len() == 1 && sc.params.contains_key(&first) {
                            // Inside a piece, a bare name may be one of its own
                            // properties: say what it stands for.
                            sc.params[&first].say(self.strict || self.held.is_some())?
                        } else if ids.len() == 1
                            || FUNCTIONS.contains(&first.as_str())
                            || ENUMS.contains(&first.as_str())
                        {
                            // A bare name left is an enum value or a builtin
                            // property: neither reaches the wallet, and a name
                            // the copy lacks fails the build, which takes the
                            // copy back.
                            body.to_owned()
                        } else {
                            return None;
                        };
                        out.text.push_str(&lead);
                        out.text.push_str(&said);
                        out.text.push_str(&trail);
                    }
                    SyntaxKind::AtImageUrl => {
                        out.text.push_str(&self.image(&node, file)?);
                    }
                    // The part of it the copy may not name is said as the app
                    // had it; the rest stays as the source has it.
                    SyntaxKind::Expression if self.held.is_some() => {
                        let mark = (out.text.len(), out.names.len());
                        if self.write(&node, file, sc, out).is_none() {
                            out.text.truncate(mark.0);
                            out.names.truncate(mark.1);
                            let v = self.value(&node, &Here::new(sc, self.me))?;
                            out.text.push_str(&format!(" ({}) ", v.say()?));
                        }
                    }
                    _ => self.write(&node, file, sc, out)?,
                },
            }
        }
        Some(())
    }

    /// A private property an element of the copy declares, when the copy
    /// keeps it: `property <T> name: value;` with a value the copy may say.
    fn private_decl(&mut self, d: &SyntaxNode, file: &str, sc: &Scope) -> Option<(String, Piece)> {
        let head = d.text().to_string();
        if !head.trim_start().starts_with("property") {
            return None;
        }
        let name = d
            .child_node(SyntaxKind::DeclaredIdentifier)?
            .text()
            .to_string()
            .trim()
            .to_owned();
        let ty = d.child_node(SyntaxKind::Type)?.text().to_string();
        // A type of the wallet's own is not there in the copy.
        let plain = ty.trim().trim_matches(['[', ']', ' ']);
        if zero(plain).is_none() && plain != "image" && plain != "easing" {
            return None;
        }
        let value = d
            .child_node(SyntaxKind::BindingExpression)
            .map(|b| self.rewrite(&b, file, sc));
        let value = match value {
            Some(Some(v)) => v,
            Some(None) => return None,
            None => Piece {
                text: String::new(),
                names: vec![],
            },
        };
        let text = value
            .text
            .trim()
            .trim_end_matches(';')
            .trim_end()
            .to_owned();
        Some((
            format!("property <{}> {name}", ty.trim()),
            Piece {
                text,
                names: value.names,
            },
        ))
    }

    /// Whether `x.member` names something the copy has: a builtin property, a
    /// property of a kept piece, or a private property the copy keeps.
    fn member_ok(&mut self, sc: &Scope, x: &str, member: &str, file: &str) -> bool {
        let t = self.t;
        let Some(e) = (0..t.elems.len())
            .find(|&e| t.elems[e].comp == sc.comp && t.elems[e].name.as_deref() == Some(x))
        else {
            return true;
        };
        self.elem_member_ok(e, member, file, sc)
    }

    fn elem_member_ok(&mut self, e: usize, member: &str, file: &str, sc: &Scope) -> bool {
        let t = self.t;
        let decl = kids_of(&t.elems[e].node).into_iter().find(|n| {
            n.kind() == SyntaxKind::PropertyDeclaration
                && n.child_node(SyntaxKind::DeclaredIdentifier)
                    .is_some_and(|i| i.text().to_string().trim().replace('_', "-") == member)
        });
        if let Some(d) = decl {
            if !self.checking.insert((e, member.to_owned())) {
                return true;
            }
            let ok = self.private_decl(&d, file, sc).is_some();
            self.checking.remove(&(e, member.to_owned()));
            return ok;
        }
        // A property of a piece that is unfolded is not there any more.
        match t.comp_of(e) {
            Some(c) if !self.safe(c) || !self.can_import(c) => {
                let mut k = Some(c);
                for _ in 0..20 {
                    let Some(c) = k else { break };
                    if t.elems[t.comps[c].root].props.contains_key(member) {
                        return false;
                    }
                    k = t.comp_of(t.comps[c].root);
                }
                true
            }
            _ => true,
        }
    }

    fn import(&mut self, file: &str, name: &str) -> bool {
        match self.imported.get(name) {
            Some(f) if f != file => false,
            Some(_) => true,
            None => {
                self.imported.insert(name.to_owned(), file.to_owned());
                self.imports
                    .entry(file.to_owned())
                    .or_default()
                    .insert(name.to_owned());
                true
            }
        }
    }

    /// Whether a property of a type holds words.
    fn holds_words(&self, ty_comp: Option<usize>, ty: &str, prop: &str) -> bool {
        let mut c = ty_comp;
        for _ in 0..20 {
            let Some(k) = c else { break };
            let root = self.t.comps[k].root;
            if let Some(ty) = self.t.elems[root].props.get(prop) {
                return ty == "string";
            }
            c = self.t.comp_of(root);
        }
        let _ = ty;
        WORDS.contains(&prop)
    }

    /// Whether a kept piece is a field.
    fn is_field(&self, c: Option<usize>, ty: &str) -> bool {
        if INPUTS.contains(&ty) {
            return true;
        }
        let Some(c) = c else { return false };
        let t = self.t;
        // Text that can be selected but not typed in is not a field.
        let typed = |e: usize| {
            INPUTS.contains(&t.elems[e].type_name.as_str())
                && !t.elems[e].binds.iter().any(|b| {
                    b.name == "read-only"
                        && t.files[&t.elems[e].file].text[b.value.clone()].trim() == "true"
                })
        };
        (0..t.elems.len())
            .filter(|&e| t.elems[e].comp == c)
            .any(|e| {
                typed(e)
                    || (t
                        .comp_of(e)
                        .is_some_and(|k| k != c && self.is_field(Some(k), "")))
            })
    }

    /// Whether a kept piece is pressed like a button.
    fn is_button(&self, c: Option<usize>, ty: &str) -> bool {
        if ty == "TouchArea" {
            return true;
        }
        let mut c = c;
        for _ in 0..20 {
            let Some(k) = c else { return false };
            let root = &self.t.elems[self.t.comps[k].root];
            if root
                .callbacks
                .iter()
                .any(|cb| CLICKS.contains(&cb.as_str()))
            {
                return true;
            }
            c = self.t.comp_of(self.t.comps[k].root);
        }
        false
    }

    /// The scope of a component unfolded at `at` (None: the copy's root).
    fn scope(&mut self, c: usize, top: bool, at: Option<(usize, Rc<Scope>)>) -> Rc<Scope> {
        self.scope_in(c, top, at, true)
    }

    /// The scope of the component that holds what is copied: with what the app
    /// held, what is around it is known too.
    fn scope_of_copied(&mut self, c: usize, top: bool) -> Rc<Scope> {
        let at = self.held.is_some().then(|| self.around(c, 0)).flatten();
        self.scope_in(c, top, at, false)
    }

    /// The place a component is first used, and the scope of it.
    fn around(&self, c: usize, deep: usize) -> Option<(usize, Rc<Scope>)> {
        let u = *self.t.uses(c).first()?;
        let of = self.t.elems[u].comp;
        let slot = if deep < 20 {
            self.around(of, deep + 1)
        } else {
            None
        };
        let slot = slot.map(|(elem, scope)| Rc::new(Slot { elem, scope }));
        let scope = Scope {
            comp: of,
            top: false,
            names: HashMap::new(),
            params: HashMap::new(),
            uses: vec![],
            slot,
        };
        Some((u, Rc::new(scope)))
    }

    /// `within`: the use `at` is unfolded in the copy.
    fn scope_in(
        &mut self,
        c: usize,
        top: bool,
        at: Option<(usize, Rc<Scope>)>,
        within: bool,
    ) -> Rc<Scope> {
        let t = self.t;
        self.read.insert(t.comps[c].file.clone());
        let mut names = HashMap::new();
        for e in (0..t.elems.len()).filter(|&e| t.elems[e].comp == c) {
            if let Some(n) = &t.elems[e].name {
                let m = self.fresh(n);
                names.insert(n.clone(), m);
            }
        }
        let (uses, slot) = match &at {
            Some((u, outer)) => {
                let mut v = outer.uses.clone();
                // The copy's root is not inside a use: it is what is copied.
                if within {
                    v.push(*u);
                }
                (
                    v,
                    Some(Rc::new(Slot {
                        elem: *u,
                        scope: outer.clone(),
                    })),
                )
            }
            None => (vec![], None),
        };
        let mut sc = Scope {
            comp: c,
            top,
            names,
            params: HashMap::new(),
            uses,
            slot,
        };
        // The declared properties: what the use set, else their own value.
        let root = t.comps[c].root;
        let file = t.comps[c].file.clone();
        let decls: Vec<SyntaxNode> = kids_of(&t.elems[root].node)
            .into_iter()
            .filter(|n| n.kind() == SyntaxKind::PropertyDeclaration)
            .collect();
        let me = self.me;
        for d in decls {
            let name = d
                .child_node(SyntaxKind::DeclaredIdentifier)
                .map(|x| x.text().to_string().trim().replace('_', "-"))
                .unwrap_or_default();
            let ty = d
                .child_node(SyntaxKind::Type)
                .map(|x| x.text().to_string().trim().to_owned())
                .unwrap_or_default();
            let set = at.as_ref().and_then(|(u, outer)| {
                if self.held.is_some() {
                    return self.bound(&sc, &name);
                }
                kids_of(&t.elems[*u].node)
                    .into_iter()
                    .filter(|n| n.kind() == SyntaxKind::Binding)
                    .find(|n| ident_tokens(n).first() == Some(&name))
                    .and_then(|n| n.child_node(SyntaxKind::BindingExpression))
                    .map(|b| (*u, outer.clone(), b))
            });
            let own = d.child_node(SyntaxKind::BindingExpression);
            let mut param = Param::Gone;
            if let Some((u, outer, b)) = &set {
                self.me = Some(*u);
                param = self.param(b, &t.elems[*u].file, outer);
                // With what the app held, nothing stands in for it (`Param::say`).
                if matches!(param, Param::Gone) && ty == "string" && self.held.is_none() {
                    param = Param::Stand(quote(&self.words(*u, &name, outer)));
                }
            }
            if matches!(param, Param::Gone) || (set.is_none() && own.is_some()) {
                // Not set by the use (or set from the program): the piece's own.
                let fallback = match &own {
                    Some(b) => {
                        self.me = Some(root);
                        self.param(b, &file, &sc)
                    }
                    None => Param::Gone,
                };
                param = match (fallback, set.is_some()) {
                    (Param::Known(s) | Param::Stand(s), true) => Param::Stand(s),
                    (p @ (Param::Known(_) | Param::Stand(_)), false) => p,
                    (Param::Gone, _) => match zero(&ty) {
                        Some(z) if own.is_none() || set.is_some() => Param::Stand(z.to_owned()),
                        _ => Param::Gone,
                    },
                };
                if set.is_none() && own.is_none() {
                    param = zero(&ty).map_or(Param::Gone, |z| Param::Known(z.to_owned()));
                }
            }
            // The screen copied: what the shell sets it to comes from the
            // program, so its own value only stands in.
            let input = d.text().to_string().trim_start().starts_with("in");
            if at.is_none()
                && input
                && let Param::Known(v) = &param
            {
                param = Param::Stand(v.clone());
            }
            sc.params.insert(name, param);
        }
        self.me = me;
        Rc::new(sc)
    }

    /// A value for a property of an unfolded piece.
    fn param(&mut self, b: &SyntaxNode, file: &str, sc: &Scope) -> Param {
        let strict = self.strict;
        self.strict = true;
        let sure = self.rewrite(b, file, sc);
        self.strict = false;
        let loose = self.rewrite(b, file, sc);
        self.strict = strict;
        let tidy = |p: Piece| p.text.trim().trim_end_matches(';').trim_end().to_owned();
        match (sure, loose) {
            (Some(p), _) => Param::Known(tidy(p)),
            (None, Some(p)) => Param::Stand(tidy(p)),
            _ => Param::Gone,
        }
    }

    /// The condition of an `if`, as a syntax node.
    fn cond_node(&self, e: usize) -> Option<SyntaxNode> {
        let ce = self.t.elems[e].node.parent()?.parent()?;
        (ce.kind() == SyntaxKind::ConditionalElement)
            .then(|| ce.child_node(SyntaxKind::Expression))
            .flatten()
    }

    /// A child element, put in `kids`: once, once for each row the app had, or
    /// not at all.
    fn child(&mut self, e: usize, sc: &Rc<Scope>, kids: &mut Vec<Node>) {
        let t = self.t;
        let Some(held) = &self.held else {
            kids.extend(self.child_as_told(e, sc));
            return;
        };
        if t.elems[e].wrap != Wrap::For {
            if t.elems[e].wrap == Wrap::Plain || held.there(t, e, &sc.uses, &self.rows) {
                let name = t.elems[e].name.as_ref();
                let name = name.and_then(|n| sc.names.get(n).cloned());
                let node = self.element(e, vec![], sc, false);
                kids.extend(node.map(|n| Node { name, ..n }));
            }
            return;
        }
        let rows = held.rows(t, e, &sc.uses, &self.rows);
        let Some(rep) = (t.elems[e].node.parent()).and_then(|n| n.parent()) else {
            return;
        };
        let around = t.elems[e].parent;
        let model = rep
            .child_node(SyntaxKind::Expression)
            .and_then(|x| self.value(&x, &Here::new(sc, around)));
        let name = |k: SyntaxKind| ident_tokens(&rep.child_node(k)?).first().cloned();
        let (item, index) = (
            name(SyntaxKind::DeclaredIdentifier),
            name(SyntaxKind::RepeatedIndex),
        );
        let depth = (self.loops.len(), self.vals.len());
        for (k, &row) in rows.iter().enumerate() {
            let at = V::literal(&row.to_string());
            let held = match &model {
                Some(V::List(l)) => l.get(row).cloned().flatten(),
                Some(V::Num(..)) => Some(at.clone()),
                _ => None,
            };
            for (n, v) in [(&item, held), (&index, Some(at))] {
                if let Some(n) = n {
                    self.loops.push(n.clone());
                    self.vals.push((sc.comp, n.clone(), v));
                }
            }
            self.rows.push(row);
            let sc = if k == 0 {
                sc.clone()
            } else {
                self.row_scope(e, sc)
            };
            let name = t.elems[e].name.as_ref();
            let name = name.and_then(|n| sc.names.get(n).cloned());
            let node = self.element(e, vec![], &sc, false);
            kids.extend(node.map(|n| Node { name, ..n }));
            self.rows.pop();
            self.loops.truncate(depth.0);
            self.vals.truncate(depth.1);
        }
    }

    /// The scope of one more row: the parts in it get names of their own.
    fn row_scope(&mut self, e: usize, sc: &Rc<Scope>) -> Rc<Scope> {
        let mut new = Scope::clone(sc);
        for x in self.t.subtree(e) {
            if let Some(n) = &self.t.elems[x].name {
                let m = self.fresh(n);
                new.names.insert(n.clone(), m);
            }
        }
        Rc::new(new)
    }

    /// A name for a part of the copy that no other has.
    fn fresh(&mut self, n: &str) -> String {
        let mut m = n.to_owned();
        let mut k = 2;
        while self.taken.contains(&m) || m == "root" || BARE.contains(&m.as_str()) {
            m = format!("{n}-{k}");
            k += 1;
        }
        self.taken.insert(m.clone());
        m
    }

    /// A child element when the app did not say what it held, or None when it
    /// is left out.
    fn child_as_told(&mut self, e: usize, sc: &Rc<Scope>) -> Option<Node> {
        let el = &self.t.elems[e];
        let file = el.file.clone();
        let mut cond = None;
        match el.wrap {
            Wrap::If => {
                let c = self.cond_node(e);
                self.strict = true;
                let said = c.and_then(|c| self.rewrite(&c, &file, sc));
                self.strict = false;
                match said {
                    Some(p) => cond = Some(p),
                    None if self.seen.and_then(|s| s.shown.as_ref()).is_none()
                        && self.apart.contains(&self.t.address(e)) =>
                    {
                        return None;
                    }
                    None if self.shows(e) => {}
                    None => return None,
                }
            }
            Wrap::For if !self.shows(e) => return None,
            _ => {}
        }
        let name = el.name.as_ref().and_then(|n| sc.names.get(n).cloned());
        let depth = self.loops.len();
        if el.wrap == Wrap::For
            && let Some(rep) = el
                .node
                .parent()
                .and_then(|n| n.parent())
                .filter(|n| n.kind() == SyntaxKind::RepeatedElement)
        {
            for k in kids_of(&rep) {
                if matches!(
                    k.kind(),
                    SyntaxKind::DeclaredIdentifier | SyntaxKind::RepeatedIndex
                ) {
                    self.loops.extend(ident_tokens(&k));
                    for i in kids_of(&k) {
                        self.loops
                            .push(i.text().to_string().trim().replace('_', "-"));
                    }
                }
            }
        }
        let node = self.element(e, vec![], sc, false);
        self.loops.truncate(depth);
        let mut node = node?;
        if self.t.elems[e].wrap == Wrap::For {
            self.unlike(
                e,
                "the wallet shows it once for each entry; it stands here once",
            );
            if let Some(line) = self.noted.borrow_mut().pop() {
                node.once.push((line, vec![]));
            }
        }
        node.cond = cond;
        node.name = name;
        Some(node)
    }

    /// An element. `over`: uses unfolded into it, inner first, whose bindings
    /// count over its own. `root`: the copy's root, always unfolded.
    fn element(
        &mut self,
        e: usize,
        over: Vec<(usize, Rc<Scope>)>,
        sc: &Rc<Scope>,
        root: bool,
    ) -> Option<Node> {
        let t = self.t;
        let comp = t.comp_of(e);
        if let Some(c) = comp
            && (root || !self.kept(c, e, sc))
        {
            // Unfold: the component's own root stands here.
            // A screen that is a use of a piece holds what the use puts in it.
            let used = (root && self.held.is_some() && t.elems[e].parent.is_some())
                .then(|| self.scope_of_copied(t.elems[e].comp, false));
            let inner = match used {
                Some(outer) => self.scope_in(c, sc.top, Some((e, outer)), false),
                None if root => self.scope_of_copied(c, sc.top),
                None => self.scope(c, false, Some((e, sc.clone()))),
            };
            let mut over = over;
            if !root {
                over.insert(0, (e, sc.clone()));
            }
            // What was set on the use for the component's own properties went in
            // as its parameters.
            let declared: HashSet<String> =
                t.elems[t.comps[c].root].props.keys().cloned().collect();
            let mut node = self.element_with(t.comps[c].root, over, &inner, &declared)?;
            if root {
                node.name = None;
            }
            return Some(node);
        }
        self.element_with(e, over, sc, &HashSet::new())
    }

    /// Whether a use of a piece stands in the copy as that piece: the piece
    /// reaches nothing of the wallet, and the copy can say all it is given.
    fn kept(&mut self, c: usize, e: usize, sc: &Rc<Scope>) -> bool {
        if !self.safe(c) || !self.can_import(c) {
            return false;
        }
        if self.held.is_none() {
            return true;
        }
        let t = self.t;
        let file = t.elems[e].file.clone();
        let me = self.me.replace(e);
        let binds: Vec<SyntaxNode> = kids_of(&t.elems[e].node)
            .into_iter()
            .filter(|n| n.kind() == SyntaxKind::Binding)
            // A button the copy cannot say is on or off stays a button.
            .filter(|n| ident_tokens(n).first().is_none_or(|i| i != "enabled"))
            .collect();
        let all = binds.iter().all(|n| {
            let name = ident_tokens(n).first().cloned().unwrap_or_default();
            n.child_node(SyntaxKind::BindingExpression)
                .is_none_or(|b| self.as_said(&name, &b, &file, sc).is_some())
        });
        self.me = me;
        all
    }

    fn can_import(&self, c: usize) -> bool {
        let comp = &self.t.comps[c];
        self.imported
            .get(&comp.name)
            .is_none_or(|f| *f == comp.file)
    }

    /// Write an element whose type is builtin or a kept piece, or unfold on.
    fn element_with(
        &mut self,
        e: usize,
        over: Vec<(usize, Rc<Scope>)>,
        sc: &Rc<Scope>,
        dropped: &HashSet<String>,
    ) -> Option<Node> {
        let t = self.t;
        let comp = t.comp_of(e);
        if let Some(c) = comp
            && !self.kept(c, e, sc)
        {
            // A root that is itself an unfolded piece: its own bindings count
            // under the use's.
            let mut over = over;
            over.insert(0, (e, sc.clone()));
            let declared: HashSet<String> = t.elems[t.comps[c].root]
                .props
                .keys()
                .cloned()
                .chain(dropped.iter().cloned())
                .collect();
            let inner = self.scope(c, false, Some((e, sc.clone())));
            return self.element_with(t.comps[c].root, over, &inner, &declared);
        }
        let el = &t.elems[e];
        let ty = match comp {
            Some(c) => {
                let (f, n) = (t.comps[c].file.clone(), t.comps[c].name.clone());
                self.import(&f, &n);
                n
            }
            None => {
                let ty = el.type_name.clone();
                if t.files[&el.file]
                    .imports
                    .get(&ty)
                    .is_some_and(|(f, _)| f.ends_with("std-widgets.slint"))
                {
                    self.std.insert(ty.clone());
                }
                ty
            }
        };
        let field = self.is_field(comp, &ty);
        let part: Option<Stood> = self
            .held
            .as_ref()
            .and_then(|h| h.part(t, e, &sc.uses, &self.rows))
            .map(|p| (p.rect, comp.is_none().then(|| p.set.clone())));
        // Bindings: its own, then those of the uses unfolded into it.
        let mut members: Vec<(String, Piece)> = vec![];
        let mut clicked = el
            .handlers
            .iter()
            .any(|h| CLICKS.contains(&h.name.as_str()));
        let mut sources: Vec<(usize, Rc<Scope>)> = vec![(e, sc.clone())];
        sources.extend(over.iter().cloned());
        let mark = self.noted.borrow().len();
        let mut lost: Vec<String> = vec![];
        for (k, (x, xs)) in sources.iter().enumerate() {
            let xe = &t.elems[*x];
            if xe
                .handlers
                .iter()
                .any(|h| CLICKS.contains(&h.name.as_str()))
            {
                clicked = true;
            }
            let file = xe.file.clone();
            self.me = Some(*x);
            for d in kids_of(&xe.node)
                .into_iter()
                .filter(|n| n.kind() == SyntaxKind::PropertyDeclaration)
            {
                match self.private_decl(&d, &file, xs) {
                    Some(m) => members.push(m),
                    None => {
                        if let Some(i) = d.child_node(SyntaxKind::DeclaredIdentifier) {
                            self.gone
                                .insert(i.text().to_string().trim().replace('_', "-"));
                        }
                    }
                }
            }
            for b in kids_of(&xe.node)
                .into_iter()
                .filter(|n| n.kind() == SyntaxKind::Binding)
            {
                let Some(name) = ident_tokens(&b).first().cloned() else {
                    continue;
                };
                // What a use set for an unfolded piece's own property is gone.
                if k > 0 && dropped.contains(&name) {
                    continue;
                }
                if field && name == "text" {
                    continue;
                }
                let expr = b.child_node(SyntaxKind::BindingExpression);
                let words = self.holds_words(comp, &ty, &name);
                // Sample words where none are shown (a drawing's path, say) are no
                // value at all.
                let value = expr
                    .as_ref()
                    .and_then(|v| self.as_said(&name, v, &file, xs))
                    .filter(|v| {
                        words
                            || comp.is_some()
                            || v.text.trim_matches(|c| "(); \n".contains(c)) != quote(SAMPLE)
                    });
                let value = match self.as_held(expr.as_ref(), &name, value, words, &part, xs) {
                    Some(v) => Some(v),
                    // Said, not shown: sample words there would tell nobody.
                    None if self.held.is_some() && name.starts_with("accessible-") => None,
                    None if words => Some(Piece {
                        text: quote(&self.words(*x, &name, xs)),
                        names: vec![],
                    }),
                    None => {
                        if self.held.is_some()
                            && ["background", "opacity", "enabled"].contains(&&*name)
                        {
                            lost.push(format!(
                                "{}: the wallet sets its {name}, and the copy cannot say it",
                                crate::ops::title(t, *x)
                            ));
                        }
                        None
                    }
                };
                members.retain(|(n, _)| *n != name);
                if let Some(v) = value {
                    members.push((
                        name,
                        Piece {
                            text: v.text.trim().trim_end_matches(';').trim_end().to_owned(),
                            names: v.names,
                        },
                    ));
                }
            }
        }
        // What a screen reader says needs the part's role, its own or that of the
        // piece it is made of; with the role left out, the rest goes too.
        let role = |x: usize| (t.elems[x].binds.iter()).any(|b| b.name == "accessible-role");
        let pieces = std::iter::successors(comp, |&c| t.comp_of(t.comps[c].root));
        if !members.iter().any(|(n, _)| n == "accessible-role")
            && !pieces.take(12).any(|c| role(t.comps[c].root))
        {
            members.retain(|(n, _)| !n.starts_with("accessible-"));
        }
        let sample: Vec<String> = members
            .iter()
            .filter(|(_, v)| v.text.contains(&quote(SAMPLE)))
            .map(|(n, _)| n.clone())
            .collect();
        let mut once: Vec<(String, Vec<String>)> = vec![];
        for line in self.noted.borrow_mut().split_off(mark) {
            if !sample.is_empty() && !once.iter().any(|(l, _)| *l == line) {
                once.push((line, sample.clone()));
            }
        }
        for line in lost {
            let mut all = self.unlike.borrow_mut();
            if !all.contains(&line) {
                all.push(line.clone());
            }
            once.push((line, vec![]));
        }
        // Children, with the use's children where an unfolded piece takes them.
        let mut kids = vec![];
        let depth = self.frames.len();
        match (&part, self.frames.last().copied()) {
            (Some(p), _) => self.frames.push((p.0, true)),
            (None, Some((r, _))) => self.frames.push((r, false)),
            _ => {}
        }
        self.children(e, sc, &mut kids);
        self.frames.truncate(depth);
        // A layout places what is in it, and Slint lets only a part that shows
        // at times say a place there. It says it as such a part in the copy too.
        if self.held.is_some() && crate::ops::lay(t, e) != crate::ops::Lay::Free {
            for k in kids.iter_mut().filter(|k| k.cond.is_none()) {
                if k.members.iter().any(|(n, _)| n == "x" || n == "y") {
                    k.cond = Some(Piece {
                        text: "true".into(),
                        names: vec![],
                    });
                }
            }
        }
        let flag = if field {
            Some("Field")
        } else if (clicked || comp.is_some()) && self.is_button(comp, &ty) {
            Some("Button")
        } else {
            None
        };
        Some(Node {
            cond: None,
            name: None,
            ty,
            members,
            kids,
            flag,
            lines: vec![],
            once,
            live: sources.iter().find_map(|(x, _)| live::of(t, *x)),
        })
    }

    /// The value of a binding as the copy keeps it (`value`), made to be what
    /// the app showed: the source's own way of saying it where that comes to
    /// the same, else what the app had.
    fn as_held(
        &self,
        expr: Option<&SyntaxNode>,
        name: &str,
        value: Option<Piece>,
        words: bool,
        part: &Option<Stood>,
        sc: &Scope,
    ) -> Option<Piece> {
        if self.held.is_none() {
            return value;
        }
        let plain = |v: &V| {
            Some(Piece {
                text: v.say()?,
                names: vec![],
            })
        };
        let live = part.as_ref().and_then(|p| p.1.as_ref()?.get(name));
        // Where it stood, in the part around it.
        let stood = part.as_ref().and_then(|(r, _)| {
            let from = self.frames.last();
            let n = match name {
                "x" => r[0] - from?.0[0],
                "y" => r[1] - from?.0[1],
                "width" => r[2],
                "height" => r[3],
                _ => return None,
            };
            Some(V::Num(n, "px".into()))
        });
        let live = stood.as_ref().or(live);
        let Some(said) = value else {
            return plain(live?);
        };
        // Measured from a part further out it is no more than a guess.
        let unsure = matches!(name, "x" | "y") && self.frames.last().is_none_or(|f| !f.1);
        let live = live.filter(|_| !unsure);
        let now = expr.and_then(|x| self.value(x, &Here::new(sc, self.me)));
        if let (Some(l), Some(n)) = (live, &now)
            && !(l.like(n) || stood.is_some() && l.near(n))
        {
            return plain(l);
        }
        // Words stand in the copy as words, so that they can be changed.
        if words
            && !said.text.trim().starts_with('"')
            && let Some(v @ V::Str(_)) = live.or(now.as_ref())
        {
            return plain(v);
        }
        Some(said)
    }

    /// The height a step has in the page of its wizard, when the page shows the
    /// whole of it.
    fn stretched(&self, e: usize) -> Option<f64> {
        let (t, held) = (self.t, self.held.as_ref()?);
        let r = held.part(t, e, &[], &self.rows)?.rect;
        let page = std::iter::successors(t.elems[e].parent, |&p| t.elems[p].parent)
            .find(|&p| t.base(p) == "Flickable")?;
        let p = held.part(t, page, &[], &self.rows)?.rect;
        (r[1] >= p[1] && r[1] + r[3] <= p[1] + p[3]).then_some((r[3] * 1000.0).round() / 1000.0)
    }

    /// The height of a step's head where the wizard gave it more room than its
    /// words take: Slint counts parts that show at times at their one-line
    /// height, and a step then has room to give away. The copy's parts always
    /// show, so it would have none.
    fn loose_head(&self, e: usize) -> Option<f64> {
        let (t, held) = (self.t, self.held.as_ref()?);
        let step = t.comps[t.comp_of(e)?].root;
        let head = *t.elems[step].children.first()?;
        let line = *t.elems[t.comps[t.comp_of(head)?].root].children.first()?;
        let r = held.part(t, head, &[e], &self.rows)?.rect;
        // Its first words are one line.
        let l = held.part(t, line, &[e, head], &self.rows)?.rect;
        (l[3] > 26.0).then_some((r[3] * 1000.0).round() / 1000.0)
    }

    /// What the shell draws behind the screen `e` (the page's ground with its
    /// glow), as the copy draws it: behind all of its own parts, and still
    /// while they scroll. It stands last in the source, so that no other part
    /// is numbered after it.
    fn ground(&mut self, e: usize, step: bool, ty: &str) -> Option<Node> {
        let t = self.t;
        let held = self.held.as_ref()?;
        let me = held.part(t, e, &[], &self.rows)?.rect;
        let mut at = e;
        let mut found = None;
        for _ in 0..60 {
            at = match t.elems[at].parent {
                Some(p) => p,
                None => *t.uses(t.elems[at].comp).first()?,
            };
            if let Some(c) = t.comp_of(at)
                && t.elems[t.comps[c].root]
                    .binds
                    .iter()
                    .any(|b| b.name == "background")
                && self.safe(c)
                && self.can_import(c)
                && let Some(p) = held.part(t, at, &[], &[])
            {
                found = Some((c, p.rect));
                break;
            }
        }
        let (c, r) = found?;
        let (file, name) = (t.comps[c].file.clone(), t.comps[c].name.clone());
        self.import(&file, &name);
        // A step's copy stands in a page with a margin around it.
        let edge = if step { " + Theme.page-inset" } else { "" };
        // In a page that scrolls it stays where it is.
        let page = matches!(ty, "RoundPage" | "Flickable" | "ScrollView");
        let still = |p: &str| {
            if page {
                format!(" - root.content-{p}")
            } else {
                String::new()
            }
        };
        let px = |n: f64| format!("{}px", (n * 1000.0).round() / 1000.0);
        let say = |n: &str, v: String| {
            (
                n.to_owned(),
                Piece {
                    text: v,
                    names: vec![],
                },
            )
        };
        let (dw, dh) = (r[2] - me[2], r[3] - me[3]);
        // As wide as it was, so that the glow stands where it stood; wider with
        // a wider copy.
        let wide = |side: &str, at: f64, was: f64| {
            let more = if at > 0.0 {
                format!(" + {}", px(at))
            } else {
                String::new()
            };
            if step {
                format!("max({}, root.{side}{more})", px(was))
            } else {
                format!(
                    "root.{side}{}",
                    if was > 0.0 {
                        format!(" + {}", px(was))
                    } else {
                        more
                    }
                )
            }
        };
        Some(Node {
            ty: name,
            members: vec![
                say("x", format!("{}{edge}{}", px(r[0] - me[0]), still("x"))),
                say("y", format!("{}{edge}{}", px(r[1] - me[1]), still("y"))),
                say("z", "-1".into()),
                say(
                    "width",
                    wide("width", me[0] - r[0], if step { r[2] } else { dw }),
                ),
                say(
                    "height",
                    wide("height", me[1] - r[1], if step { r[3] } else { dh }),
                ),
            ],
            ..Node::default()
        })
    }

    fn children(&mut self, e: usize, sc: &Rc<Scope>, kids: &mut Vec<Node>) {
        let t = self.t;
        let mut next = t.elems[e].children.iter().copied();
        let mut put = false;
        for n in kids_of(&t.elems[e].node) {
            match n.kind() {
                SyntaxKind::SubElement
                | SyntaxKind::ConditionalElement
                | SyntaxKind::RepeatedElement => {
                    let has = match n.kind() {
                        SyntaxKind::SubElement => n.child_node(SyntaxKind::Element).is_some(),
                        _ => n
                            .child_node(SyntaxKind::SubElement)
                            .and_then(|s| s.child_node(SyntaxKind::Element))
                            .is_some(),
                    };
                    if !has {
                        continue;
                    }
                    let Some(k) = next.next() else { continue };
                    self.child(k, sc, kids);
                }
                SyntaxKind::ChildrenPlaceholder => {
                    put = true;
                    if let Some(slot) = sc.slot.clone() {
                        self.children(slot.elem, &slot.scope, kids);
                    }
                }
                _ => {}
            }
        }
        // A piece that does not say where: Slint puts them last in its root.
        if !put
            && t.elems[e].parent.is_none()
            && let Some(slot) = sc.slot.clone()
            && !(t.elems[e].node.descendants()).any(|n| n.kind() == SyntaxKind::ChildrenPlaceholder)
        {
            self.children(slot.elem, &slot.scope, kids);
        }
    }
}

/// Words as a string of the source.
pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if c.is_control() => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Write the nodes out; the flags get their addresses.
fn render(
    node: &Node,
    pad: &str,
    at: &str,
    names: &HashSet<String>,
    out: &mut String,
    flags: &mut Vec<(String, &'static str, String)>,
    told: &mut Told,
) {
    let keep = |p: &Piece| p.names.iter().all(|n| names.contains(n));
    let part = at.split_once('#').map_or("", |x| x.1);
    let part = part.find('/').map_or("", |i| &part[i..]);
    for (line, props) in &node.once {
        told.once
            .entry(line.clone())
            .or_default()
            .push((part.to_owned(), props.clone()));
    }
    if let Some(l) = &node.live {
        told.live.insert(part.to_owned(), l.clone());
    }
    for (n, v) in &node.members {
        if keep(v) && v.text.is_empty() {
            out.push_str(&format!("{pad}{n};\n"));
        } else if keep(v) {
            out.push_str(&format!("{pad}{n}: {};\n", v.text));
        }
    }
    for l in &node.lines {
        out.push_str(&format!("{pad}{l}\n"));
    }
    for (i, k) in node.kids.iter().enumerate() {
        let here = if at.rsplit('#').next().is_some_and(|p| p.contains('/')) {
            format!("{at}.{i}")
        } else {
            format!("{at}/{i}")
        };
        let mut head = String::new();
        if let Some(c) = k.cond.as_ref().filter(|c| keep(c)) {
            head.push_str(&format!("if {}: ", c.text.trim()));
        }
        if let Some(n) = &k.name {
            head.push_str(&format!("{n} := "));
        }
        if let Some(f) = k.flag {
            // One that only takes the press lies beside its words.
            let words = words_on(k).or_else(|| words_on(node));
            flags.push((here.clone(), f, words.unwrap_or_default()));
        }
        if k.members.is_empty() && k.kids.is_empty() && k.lines.is_empty() {
            out.push_str(&format!("{pad}{head}{} {{ }}\n", k.ty));
        } else {
            out.push_str(&format!("{pad}{head}{} {{\n", k.ty));
            render(k, &format!("{pad}    "), &here, names, out, flags, told);
            out.push_str(&format!("{pad}}}\n"));
        }
    }
}

/// The words a button or a field is known by: its own, those of a part in it, or
/// what a screen reader says of it.
fn words_on(k: &Node) -> Option<String> {
    let of = |names: &[&str]| {
        (k.members.iter())
            .filter(|(n, _)| names.contains(&n.as_str()))
            .map(|(_, v)| v.text.trim())
            .filter(|w| w.starts_with('"') && w.ends_with('"') && w.len() > 2)
            .map(|w| w[1..w.len() - 1].replace("\\\"", "\"").replace("\\n", " "))
            .find(|w| !w.trim().is_empty())
    };
    of(&["label", "text"])
        .or_else(|| k.kids.iter().find_map(words_on))
        .or_else(|| of(&["accessible-label"]))
}

fn all_names(n: &Node, out: &mut HashSet<String>) {
    if let Some(x) = &n.name {
        out.insert(x.clone());
    }
    for k in &n.kids {
        all_names(k, out);
    }
}

/// A name for a copy of a screen called `title` that is not taken yet.
pub fn copy_name(p: &Project, title: &str) -> String {
    // A screen's name is up to 40 letters; " copy 99" takes 8 of them.
    const ROOM: usize = 32;
    let mut part = title.trim_end_matches(" (old page)");
    // The end of a long title says which screen it is: its first pieces go.
    while part.chars().count() > ROOM
        && let Some((_, rest)) = part.split_once(", ")
    {
        part = rest;
    }
    let mut part: String = part.to_owned();
    if part.chars().count() > ROOM {
        let cut: String = part.chars().take(ROOM + 1).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a);
        part = cut.chars().take(ROOM).collect();
        part = part.trim_end_matches([',', ':', ';', '-', ' ']).to_owned();
    }
    let base = format!("{part} copy");
    let t = Tree::load(p).ok();
    let free = |n: &str| {
        let Ok(names) = yours::names_in(p.manifest(), n) else {
            return false;
        };
        t.as_ref()
            .is_none_or(|t| yours::taken(p, t, &names, None).is_ok())
    };
    if free(&base) {
        return base;
    }
    (2..100)
        .map(|k| format!("{base} {k}"))
        .find(|n| free(n))
        .unwrap_or(base)
}

/// The files a copy's text comes from, as paths of the project: those of the
/// parts copied, and, when it holds a word the app showed, every source file
/// that is not as in the base, for a word on the screen names no file.
fn read_from(p: &Project, cp: &Copier) -> Result<BTreeSet<String>> {
    let mut out: BTreeSet<String> = cp.read.iter().map(|f| p.ui_rel(f)).collect();
    if cp.shown_words.get()
        && let Some(base) = p.base()
    {
        out.extend(
            crate::versions::differing(p, base)?
                .into_iter()
                // Studio's own records (kept first forms) are not the source.
                .filter(|f| !f.starts_with(crate::project::STUDIO_DIR))
                .filter(|f| f.ends_with(".rs") || f.ends_with(".slint")),
        );
    }
    Ok(out)
}

/// Copy a screen (an original or one of yours) into Your screens as `name`.
/// What a copy says it could not copy as the wallet shows it; `address` is a
/// part of the copy.
pub fn not_as_shown(p: &Project, address: Option<&str>) -> Vec<String> {
    let Ok(t) = Tree::load(p) else {
        return vec![];
    };
    address
        .and_then(|a| t.find(a).ok())
        .and_then(|e| {
            let file = &t.elems[e].file;
            let c = yours::copy_in(&t.files.get(file)?.text)?;
            Some(crate::export::still_once(p, &t, file, c.once))
        })
        .unwrap_or_default()
}

/// `seen`: what the app shows of it now (the parts that show, and the words);
/// with none, every part it can show is copied and the program's words are
/// sample words.
pub fn copy_screen(p: &Project, from: &str, name: &str, seen: Option<&Seen>) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let n: Names = yours::names_in(p.manifest(), name)?;
    yours::taken(p, &t, &n, None)?;
    let all = screens::list(p, &t)?;
    let Some(s) = all
        .iter()
        .find(|s| s.id == from)
        .or_else(|| all.iter().find(|s| s.route == from && s.kind == "main"))
    else {
        return err(format!("There is no screen “{from}”."));
    };
    if s.empty {
        return err(format!(
            "“{}” has nothing of its own yet, so there is nothing to copy.",
            s.title
        ));
    }
    let e = t
        .find(&s.address)
        .map_err(|_| StudioError(format!("Studio cannot find the source of “{}”.", s.title)))?;
    let mut cp = Copier::new(&t, seen);
    cp.apart = all
        .iter()
        .filter(|x| x.id != s.id && x.kind == "dialog" && !x.address.is_empty())
        .map(|x| x.address.clone())
        .collect();
    let (root, sc) = match t.comp_of(e) {
        Some(c) => {
            let sc = cp.scope(c, true, None);
            (e, sc)
        }
        None => {
            let c = t.elems[e].comp;
            let sc = cp.scope_of_copied(c, false);
            (e, sc)
        }
    };
    let mut node = if t.comp_of(root).is_some() {
        cp.element(root, vec![], &sc, true)
    } else {
        cp.element_with(root, vec![], &sc, &HashSet::new())
    }
    .ok_or_else(|| StudioError(format!("Studio could not copy “{}”.", s.title)))?;
    node.name = None;
    node.cond = None;
    if cp.held.is_some() {
        // Its place in the wallet's window is not one in its own page.
        node.members.retain(|(n, _)| n != "x" && n != "y");
    }
    // Where it came from, and the original at the start of a row of copies.
    let original = if s.yours {
        let f = t
            .comp_of(e)
            .map(|c| t.comps[c].file.clone())
            .unwrap_or_default();
        t.files
            .get(&f)
            .and_then(|f| yours::copy_in(&f.text))
            .map_or_else(|| s.id.clone(), |c| c.original)
    } else {
        s.id.clone()
    };
    let mut names = HashSet::new();
    all_names(&node, &mut names);
    let comp = format!("{}#{}", n.file, n.comp);
    // A step shows inside the frame of its wizard, which gives it its margins,
    // its scrolling and its Back and Next. Its copy gets the same, as a page.
    let mut added = vec![];
    let step = s.kind == "step" && t.base(root) != "Flickable";
    let mut back = false;
    if step {
        let body_name = (1..)
            .map(|k| {
                if k == 1 {
                    "page-body".to_owned()
                } else {
                    format!("page-body-{k}")
                }
            })
            .find(|x| !names.contains(x))
            .unwrap_or_default();
        let say = |x: &str| Piece {
            text: x.to_owned(),
            names: vec![],
        };
        let button = |label: &str, main: bool, line: Option<String>| Node {
            ty: "IceButton".into(),
            members: std::iter::once(("label".to_owned(), say(&quote(label))))
                .chain(main.then(|| ("primary".to_owned(), say("true"))))
                .collect(),
            lines: line.into_iter().collect(),
            ..Node::default()
        };
        let nav = Node {
            ty: "HorizontalLayout".into(),
            members: vec![
                ("alignment".into(), say("start")),
                ("spacing".into(), say("Theme.sp-12")),
            ],
            kids: vec![
                button(
                    "Back",
                    false,
                    Some(format!("clicked => {{ {}; }}", yours::BACK_CALL)),
                ),
                button("Continue", true, None),
            ],
            ..Node::default()
        };
        // A step shorter than its wizard's page is stretched to it there.
        if let Some(h) = cp.stretched(root)
            && !node.members.iter().any(|(n, _)| n == "min-height")
        {
            node.members
                .push(("min-height".into(), say(&format!("{h}px"))));
        }
        if let Some(h) = cp.loose_head(root)
            && let Some(head) = node.kids.first_mut()
            && !head.members.iter().any(|(n, _)| n == "min-height")
        {
            head.members
                .push(("min-height".into(), say(&format!("{h}px"))));
        }
        let body = Node {
            name: Some(body_name.clone()),
            ty: "VerticalLayout".into(),
            members: vec![
                ("padding".into(), say("Theme.page-inset")),
                ("spacing".into(), say("Theme.sp-18")),
                ("alignment".into(), say("start")),
            ],
            kids: vec![node, nav],
            ..Node::default()
        };
        node = Node {
            ty: "RoundPage".into(),
            members: vec![(
                "content-height".into(),
                Piece {
                    text: format!("{body_name}.preferred-height"),
                    names: vec![body_name.clone()],
                },
            )],
            kids: vec![body],
            ..Node::default()
        };
        names.insert(body_name);
        for (f, x) in [
            ("round/parts.slint", "RoundPage"),
            ("widgets.slint", "IceButton"),
            ("theme.slint", "Theme"),
        ] {
            if !cp.imports.values().any(|v| v.contains(x)) {
                cp.imports.entry(f.into()).or_default().insert(x.into());
            }
        }
        back = true;
        added.push(Flag {
            kind: yours::NO_CODE.into(),
            address: format!("{comp}/0.1.1"),
            text: format!(
                "Button “Continue” on “{}”: added in Studio, no code behind it.",
                n.label
            ),
        });
    }
    // A dialog that shades the whole window lies over a page of the wallet.
    let over_page = s.kind == "dialog"
        && cp
            .held
            .as_ref()
            .and_then(|h| h.part(&t, root, &[], &cp.rows))
            .is_some_and(|p| p.rect[2] >= 1000.0 && p.rect[3] >= 1000.0);
    if over_page {
        let line = "the page behind the dialog: a copy holds the dialog alone";
        node.once.push((line.into(), vec![]));
        cp.unlike.borrow_mut().push(line.into());
    }
    // A screen with a ground of its own hides the shell's.
    if !node.members.iter().any(|(n, _)| n == "background")
        && let Some(g) = cp.ground(root, step, &node.ty)
    {
        // Nothing lies behind the parts of a layout.
        if node.ty.ends_with("Layout") {
            node = Node {
                ty: "Rectangle".into(),
                kids: vec![node],
                ..Node::default()
            };
        }
        node.kids.push(g);
    }
    let mut body = String::new();
    let mut found = vec![];
    let mut told = Told::default();
    render(
        &node, "    ", &comp, &names, &mut body, &mut found, &mut told,
    );
    let Told {
        once: mut about,
        live: mut lives,
    } = told;
    let mut head = String::new();
    if !cp.std.is_empty() {
        let v: Vec<&str> = cp.std.iter().map(String::as_str).collect();
        head.push_str(&format!(
            "import {{ {} }} from \"std-widgets.slint\";\n",
            v.join(", ")
        ));
    }
    for (f, names) in &cp.imports {
        let v: Vec<&str> = names.iter().map(String::as_str).collect();
        head.push_str(&format!(
            "import {{ {} }} from \"{}{f}\";\n",
            v.join(", "),
            t.base.yours_up()
        ));
    }
    if back {
        head.push_str(&format!(
            "import {{ YourScreens }} from \"{}\";\n",
            yours::nav_import(&t.base)
        ));
    }
    let src = s.title.trim_end_matches(" (old page)");
    // Its first form is kept, so that a work order can say what changed. A
    // copy of a copy keeps the first form of that copy: changes count from
    // the original.
    let (kept, kept_line) = crate::export::keep_line();
    let from_file = s
        .yours
        .then(|| t.comp_of(e).map(|c| t.comps[c].file.clone()))
        .flatten();
    let inherited = crate::export::first_form_of_source(p, &t, from_file.as_deref());
    let source = from_file.as_ref().and_then(|f| t.files.get(f));
    // A copy of a copy is no more like the wallet's screen than that copy was.
    let mut unlike = source
        .zip(from_file.as_deref())
        .and_then(|(f, file)| {
            let c = yours::copy_in(&f.text)?;
            Some(crate::export::still_once(p, &t, file, c.once))
        })
        .unwrap_or_default();
    // Which parts each line is about, in the first form that is kept: the
    // source's own, where its first form is the one.
    if inherited.is_some() {
        about = source
            .and_then(|f| crate::export::kept_once(p, &f.text))
            .unwrap_or_default();
    }
    // A copy of a copy made before Studio kept them has none either.
    let mut live_known = true;
    if inherited.is_some() {
        let kept = source.and_then(|f| crate::export::kept_live(p, &f.text));
        live_known = kept.is_some();
        lives = kept.unwrap_or_default();
    }
    for line in cp.unlike.borrow().iter() {
        if !unlike.contains(line) {
            unlike.push(line.clone());
        }
    }
    let once_lines: String = unlike
        .iter()
        .map(|l| format!("{}{l}\n", yours::COPY_ONCE))
        .collect();
    let text = format!(
        "// Your screen “{label}”, made in Studio as a copy of “{src}”. Nothing on it calls
// the wallet's code: its buttons do nothing until they are wired to a screen.
{COPY_FROM}{from_id}
{COPY_ORIGINAL}{original}
{kept_line}
{once_lines}{head}
export component {comp_name} inherits {ty} {{
{body}}}
",
        label = n.label,
        from_id = s.id,
        comp_name = n.comp,
        ty = node.ty,
    );
    let flags: Vec<Flag> = found
        .into_iter()
        .map(|(address, kind, words)| Flag {
            kind: COPIED.into(),
            address,
            text: if words.is_empty() {
                format!("{kind} on “{}”: copied, no code behind it.", n.label)
            } else {
                format!(
                    "{kind} “{words}” on “{}”: copied, no code behind it.",
                    n.label
                )
            },
        })
        .chain(added)
        .collect();
    let count = flags.len();
    let first = inherited.unwrap_or_else(|| text.clone());
    // What the original had that the wallet's screen had not, when the copy
    // was made: a work order counts it (the copy of a copy keeps the list of
    // the copy it came from).
    let was = source
        .and_then(|f| crate::export::kept_changes(p, &f.text))
        .unwrap_or_else(|| {
            let orig = all.iter().find(|x| x.id == original && !x.yours);
            orig.map_or_else(Vec::new, |o| {
                crate::export::since_base(p, &t, &o.address, &first)
            })
        });
    // The source the copy was made from (a copy of a copy keeps its source's).
    let from_base = source
        .and_then(|f| crate::export::kept_base(p, &f.text))
        .or_else(|| p.base().map(str::to_owned))
        .unwrap_or_default();
    let from_base = (crate::export::base_path(&kept), from_base);
    let was = (
        crate::export::changes_path(&kept),
        serde_json::to_string_pretty(&was).unwrap_or_default(),
    );
    let about = (
        crate::export::once_path(&kept),
        serde_json::to_string_pretty(&about).unwrap_or_default(),
    );
    let live_file = live_known.then(|| {
        (
            crate::export::live_path(&kept),
            serde_json::to_string_pretty(&lives).unwrap_or_default(),
        )
    });
    let mut o = yours::make_screen(
        p,
        &t,
        &n,
        text,
        format!(
            "Made the screen “{}” under Your screens, a copy of “{src}”",
            n.label
        ),
        flags,
        (
            [(kept, first), was, from_base, about]
                .into_iter()
                .chain(live_file)
                .collect(),
            read_from(p, &cp)?,
        ),
    )?;
    // One sentence with their number, below; Review has each.
    o.counted = true;
    let not_alike = if unlike.is_empty() {
        ""
    } else {
        " It does not look in every part like the screen it was made from."
    };
    o.warning = Some(format!(
        "Nothing on it reaches the wallet's code. {count} buttons and fields have no code behind them; each is flagged under Review. Wire a button to it to reach it in Try it and in a build.{not_alike}"
    ));
    Ok(o)
}
