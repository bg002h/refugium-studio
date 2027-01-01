//! The UI source as a tree of elements, read with Slint's own parser. Nothing
//! here is a pattern match on text: every range comes from a syntax node.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use i_slint_compiler::diagnostics::{BuildDiagnostics, Spanned};
use i_slint_compiler::parser::{self, SyntaxKind, SyntaxNode};

use crate::project::{Project, Result, err};
use crate::zones::Manifest;

/// What stands in front of an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    /// A plain child element.
    Plain,
    /// `if condition: Element`.
    If,
    /// `for x in model: Element`.
    For,
    /// The root of a component.
    Root,
}

/// A `name: expression;` of an element.
#[derive(Clone, Debug)]
pub struct Bind {
    pub name: String,
    /// The whole `name: value;`.
    pub range: Range<usize>,
    /// The value only, without `;`.
    pub value: Range<usize>,
    pub expr: Option<SyntaxNode>,
}

/// A `name(args) => { body }` of an element.
#[derive(Clone, Debug)]
pub struct Handler {
    pub name: String,
    pub range: Range<usize>,
    /// The body with its braces (or the bare expression).
    pub body: Range<usize>,
    pub node: SyntaxNode,
}

/// One element of one component.
#[derive(Clone, Debug)]
pub struct Elem {
    pub file: String,
    pub comp: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub type_name: String,
    /// The name before `:=`.
    pub name: Option<String>,
    pub wrap: Wrap,
    /// `if`'s condition or `for`'s model.
    pub cond: Option<Range<usize>>,
    /// The element with everything that belongs to it (`if …:`, `name :=`).
    pub outer: Range<usize>,
    /// `Type { … }` only.
    pub inner: Range<usize>,
    /// Inside the braces.
    pub body: Range<usize>,
    /// The offset Slint's own debug information uses for this element.
    pub loc: usize,
    pub binds: Vec<Bind>,
    pub handlers: Vec<Handler>,
    /// `in property <string> name` and the other declarations: name to type.
    pub props: BTreeMap<String, String>,
    pub callbacks: Vec<String>,
    pub functions: Vec<(String, SyntaxNode)>,
    pub node: SyntaxNode,
}

/// One component.
#[derive(Clone, Debug)]
pub struct Comp {
    pub file: String,
    pub name: String,
    pub root: usize,
    pub is_global: bool,
}

/// One parsed file.
#[derive(Clone, Debug)]
pub struct File {
    pub text: String,
    pub doc: SyntaxNode,
    /// Name used in this file to (file, name) it stands for.
    pub imports: HashMap<String, (String, String)>,
    /// `import { … } from "x"` statements: (path as written, range of the list).
    pub import_nodes: Vec<(String, SyntaxNode)>,
    /// The paths of `export { … } from "x"`.
    pub reexports: Vec<String>,
}

/// Every element of the app's UI.
#[derive(Clone, Debug)]
pub struct Tree {
    pub files: BTreeMap<String, File>,
    pub comps: Vec<Comp>,
    pub elems: Vec<Elem>,
    by_name: HashMap<(String, String), usize>,
    /// The manifest of the project it was read from.
    pub base: Arc<Manifest>,
}

/// The range of a node without the blanks and comments around it.
pub fn trimmed(n: &SyntaxNode) -> Range<usize> {
    let mut start = None;
    let mut end = 0;
    for t in n
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| !matches!(t.kind(), SyntaxKind::Whitespace | SyntaxKind::Comment))
    {
        let r = t.text_range();
        start.get_or_insert(usize::from(r.start()));
        end = usize::from(r.end());
    }
    let s = start.unwrap_or_else(|| n.text_range().start().into());
    s..end.max(s)
}

/// Parse one text as a Slint document; the first problem in plain words.
pub fn parse_text(text: &str, path: &std::path::Path) -> Result<SyntaxNode> {
    let mut diag = BuildDiagnostics::default();
    let doc = parser::parse(text.to_owned(), Some(path), &mut diag);
    if diag.has_errors() {
        return err(format!(
            "The screen source does not read as Slint: {}",
            first_error(diag)
        ));
    }
    Ok(doc)
}

/// The first error of a compile, with its place.
pub fn first_error(diag: BuildDiagnostics) -> String {
    diag.iter()
        .find(|d| d.level() == i_slint_compiler::diagnostics::DiagnosticLevel::Error)
        .map(|d| {
            let file = d
                .source_file()
                .and_then(|p| p.file_name())
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} ({file} line {})", d.message(), d.line_column().0)
        })
        .unwrap_or_else(|| "unknown problem".into())
}

/// `a/b/../c` with the dots resolved, for paths inside the UI folder.
fn join_rel(from: &str, to: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for p in to.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn norm(s: &str) -> String {
    s.replace('_', "-")
}

impl Tree {
    /// Read the project's UI, starting at `app.slint` and following imports.
    pub fn load(p: &Project) -> Result<Tree> {
        Tree::load_with(p, &BTreeMap::new())
    }

    /// The same, with some files replaced (an edit that is not written yet).
    pub fn load_with(p: &Project, over: &BTreeMap<String, String>) -> Result<Tree> {
        let mut t = Tree {
            files: BTreeMap::new(),
            comps: vec![],
            elems: vec![],
            by_name: HashMap::new(),
            base: p.manifest().clone(),
        };
        let mut todo = vec![p.manifest().ui.entry.clone()];
        while let Some(f) = todo.pop() {
            if t.files.contains_key(&f) {
                continue;
            }
            let rel = p.ui_rel(&f);
            let text = match over.get(&rel) {
                Some(s) => s.clone(),
                None => p.read(&rel)?,
            };
            let path: PathBuf = p.ui(&f);
            let doc = parse_text(&text, &path)?;
            let file = read_imports(&f, text, doc);
            for imp in file
                .import_nodes
                .iter()
                .map(|(p, _)| p)
                .chain(&file.reexports)
            {
                if imp.ends_with(".slint") && !imp.starts_with('@') {
                    let to = join_rel(&f, imp);
                    // A file the edit makes new stands only in `over`.
                    let rel = p.ui_rel(&to);
                    if over.contains_key(&rel) || p.has(&rel) {
                        todo.push(to);
                    }
                }
            }
            let doc = file.doc.clone();
            t.files.insert(f.clone(), file);
            t.read_components(&f, &doc);
        }
        Ok(t)
    }

    fn read_components(&mut self, file: &str, doc: &SyntaxNode) {
        for c in doc.children() {
            match c.kind() {
                SyntaxKind::Component => self.component(file, &c),
                SyntaxKind::ExportsList => {
                    for c in c.children().filter(|c| c.kind() == SyntaxKind::Component) {
                        self.component(file, &c);
                    }
                }
                _ => {}
            }
        }
    }

    fn component(&mut self, file: &str, c: &SyntaxNode) {
        let name = c
            .child_node(SyntaxKind::DeclaredIdentifier)
            .map(|n| norm(n.text().to_string().trim()))
            .unwrap_or_default();
        let Some(e) = c.child_node(SyntaxKind::Element) else {
            return;
        };
        let is_global = c
            .children_with_tokens()
            .filter_map(|t| t.into_token())
            .any(|t| t.kind() == SyntaxKind::Identifier && t.text() == "global");
        let idx = self.comps.len();
        self.comps.push(Comp {
            file: file.into(),
            name: name.clone(),
            root: 0,
            is_global,
        });
        let root = self.element(file, idx, None, &e, Wrap::Root, None, trimmed(&e), None);
        self.comps[idx].root = root;
        self.by_name.insert((file.into(), name), idx);
    }

    #[allow(clippy::too_many_arguments)]
    fn element(
        &mut self,
        file: &str,
        comp: usize,
        parent: Option<usize>,
        e: &SyntaxNode,
        wrap: Wrap,
        cond: Option<Range<usize>>,
        outer: Range<usize>,
        name: Option<String>,
    ) -> usize {
        let inner = trimmed(e);
        let qn = e.child_node(SyntaxKind::QualifiedName);
        let loc = qn
            .as_ref()
            .map_or_else(|| e.span().offset, |q| q.span().offset);
        let brace = e
            .children_with_tokens()
            .filter_map(|t| t.into_token())
            .find(|t| t.kind() == SyntaxKind::LBrace)
            .map_or(inner.start, |t| t.text_range().end().into());
        let mut el = Elem {
            file: file.into(),
            comp,
            parent,
            children: vec![],
            type_name: qn
                .map(|q| q.text().to_string().trim().to_owned())
                .unwrap_or_default(),
            name,
            wrap,
            cond,
            outer,
            body: brace..inner.end.saturating_sub(1).max(brace),
            inner,
            loc,
            binds: vec![],
            handlers: vec![],
            props: BTreeMap::new(),
            callbacks: vec![],
            functions: vec![],
            node: e.clone(),
        };
        let ident = |n: &SyntaxNode| {
            n.child_node(SyntaxKind::DeclaredIdentifier)
                .map(|d| norm(d.text().to_string().trim()))
                .or_else(|| {
                    n.children_with_tokens()
                        .filter_map(|t| t.into_token())
                        .find(|t| t.kind() == SyntaxKind::Identifier)
                        .map(|t| norm(t.text()))
                })
                .unwrap_or_default()
        };
        let idx = self.elems.len();
        for n in e.children() {
            match n.kind() {
                SyntaxKind::Binding => {
                    if let Some(b) = n.child_node(SyntaxKind::BindingExpression) {
                        let mut value = trimmed(&b);
                        let expr = b.child_node(SyntaxKind::Expression);
                        if let Some(x) = &expr {
                            value = trimmed(x);
                        }
                        el.binds.push(Bind {
                            name: ident(&n),
                            range: trimmed(&n),
                            value,
                            expr,
                        });
                    }
                }
                SyntaxKind::CallbackConnection => {
                    let body = n
                        .child_node(SyntaxKind::CodeBlock)
                        .or_else(|| n.child_node(SyntaxKind::Expression));
                    if let Some(b) = body {
                        // Its own name; the declared names are its arguments.
                        let name = n
                            .children_with_tokens()
                            .filter_map(|t| t.into_token())
                            .find(|t| t.kind() == SyntaxKind::Identifier)
                            .map(|t| norm(t.text()))
                            .unwrap_or_default();
                        el.handlers.push(Handler {
                            name,
                            range: trimmed(&n),
                            body: trimmed(&b),
                            node: b,
                        });
                    }
                }
                SyntaxKind::PropertyDeclaration => {
                    let ty = n
                        .child_node(SyntaxKind::Type)
                        .map(|t| t.text().to_string().trim().to_owned())
                        .unwrap_or_default();
                    let name = ident(&n);
                    if let Some(b) = n.child_node(SyntaxKind::BindingExpression) {
                        let expr = b.child_node(SyntaxKind::Expression);
                        let value = expr.as_ref().map_or_else(|| trimmed(&b), trimmed);
                        el.binds.push(Bind {
                            name: name.clone(),
                            range: trimmed(&n),
                            value,
                            expr,
                        });
                    }
                    el.props.insert(name, ty);
                }
                SyntaxKind::CallbackDeclaration => el.callbacks.push(ident(&n)),
                SyntaxKind::Function => {
                    if let Some(b) = n.child_node(SyntaxKind::CodeBlock) {
                        el.functions.push((ident(&n), b));
                    }
                }
                _ => {}
            }
        }
        self.elems.push(el);
        for n in e.children() {
            let (sub, wrap, cond) = match n.kind() {
                SyntaxKind::SubElement => (Some(n.clone()), Wrap::Plain, None),
                SyntaxKind::ConditionalElement => (
                    n.child_node(SyntaxKind::SubElement),
                    Wrap::If,
                    n.child_node(SyntaxKind::Expression).map(|x| trimmed(&x)),
                ),
                SyntaxKind::RepeatedElement => (
                    n.child_node(SyntaxKind::SubElement),
                    Wrap::For,
                    n.child_node(SyntaxKind::Expression).map(|x| trimmed(&x)),
                ),
                _ => continue,
            };
            let Some(sub) = sub else { continue };
            let Some(se) = sub.child_node(SyntaxKind::Element) else {
                continue;
            };
            let name = sub
                .children_with_tokens()
                .filter_map(|t| t.into_token())
                .take_while(|t| t.kind() != SyntaxKind::LBrace)
                .any(|t| t.kind() == SyntaxKind::ColonEqual)
                .then(|| {
                    sub.children_with_tokens()
                        .filter_map(|t| t.into_token())
                        .find(|t| t.kind() == SyntaxKind::Identifier)
                        .map(|t| norm(t.text()))
                })
                .flatten();
            let c = self.element(file, comp, Some(idx), &se, wrap, cond, trimmed(&n), name);
            self.elems[idx].children.push(c);
        }
        idx
    }

    pub fn text(&self, file: &str, r: &Range<usize>) -> &str {
        self.files
            .get(file)
            .and_then(|f| f.text.get(r.clone()))
            .unwrap_or("")
    }

    /// The component an element's type names, if it is one of ours.
    pub fn comp_of(&self, e: usize) -> Option<usize> {
        self.resolve(&self.elems[e].file, &self.elems[e].type_name)
    }

    /// The component `name` stands for in `file`.
    pub fn resolve(&self, file: &str, name: &str) -> Option<usize> {
        let name = norm(name);
        if let Some(i) = self.by_name.get(&(file.to_owned(), name.clone())) {
            return Some(*i);
        }
        let (f, n) = self.files.get(file)?.imports.get(&name)?;
        self.by_name.get(&(f.clone(), n.clone())).copied()
    }

    /// The component `c` of another reading of the source, in this one: files may
    /// each have one of the same name.
    pub fn same_comp(&self, o: &Tree, c: usize) -> Option<usize> {
        let c = &o.comps[c];
        self.by_name
            .get(&(c.file.clone(), c.name.clone()))
            .copied()
            .or_else(|| self.comp_named(&c.name))
    }

    /// The first component declared as `name` anywhere.
    pub fn comp_named(&self, name: &str) -> Option<usize> {
        self.comps.iter().position(|c| c.name == name)
    }

    /// The builtin or first foreign type an element ends in, following
    /// `inherits`.
    pub fn base(&self, e: usize) -> String {
        let mut at = e;
        for _ in 0..20 {
            match self.comp_of(at) {
                Some(c) => at = self.comps[c].root,
                None => break,
            }
        }
        self.elems[at].type_name.clone()
    }

    /// Every place a component is used.
    pub fn uses(&self, c: usize) -> Vec<usize> {
        (0..self.elems.len())
            .filter(|&e| self.comp_of(e) == Some(c))
            .collect()
    }

    /// The stable address of an element: `file#Component/0.2.1`.
    pub fn address(&self, e: usize) -> String {
        let mut path = vec![];
        let mut at = e;
        while let Some(p) = self.elems[at].parent {
            let i = self.elems[p]
                .children
                .iter()
                .position(|&c| c == at)
                .unwrap_or(0);
            path.push(i.to_string());
            at = p;
        }
        path.reverse();
        let c = &self.comps[self.elems[e].comp];
        if path.is_empty() {
            format!("{}#{}", c.file, c.name)
        } else {
            format!("{}#{}/{}", c.file, c.name, path.join("."))
        }
    }

    /// The element at an address. The last part may also be the element's name
    /// (`start.slint#StartScreen/create-button`).
    pub fn find(&self, address: &str) -> Result<usize> {
        let gone = || err(format!("There is no element {address}"));
        let Some((file, rest)) = address.split_once('#') else {
            return gone();
        };
        let (comp, path) = rest.split_once('/').unwrap_or((rest, ""));
        let Some(&c) = self.by_name.get(&(file.to_owned(), norm(comp))) else {
            return gone();
        };
        let mut at = self.comps[c].root;
        if path.is_empty() {
            return Ok(at);
        }
        if path.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            let n = norm(path);
            return match self
                .elems
                .iter()
                .position(|e| e.comp == c && e.name.as_deref() == Some(n.as_str()))
            {
                Some(e) => Ok(e),
                None => gone(),
            };
        }
        for i in path.split('.') {
            let Some(&n) = i
                .parse::<usize>()
                .ok()
                .and_then(|i| self.elems[at].children.get(i))
            else {
                return gone();
            };
            at = n;
        }
        Ok(at)
    }

    /// The element and everything in it, in source order.
    pub fn subtree(&self, e: usize) -> Vec<usize> {
        let mut out = vec![e];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.elems[out[i]].children.iter().copied());
            i += 1;
        }
        out
    }

    /// The element's line in its file, from 1.
    pub fn line(&self, e: usize) -> usize {
        let el = &self.elems[e];
        self.files
            .get(&el.file)
            .map_or(0, |f| f.text[..el.inner.start].matches('\n').count() + 1)
    }
}

fn read_imports(file: &str, text: String, doc: SyntaxNode) -> File {
    let mut imports = HashMap::new();
    let mut import_nodes = vec![];
    for i in doc
        .children()
        .filter(|c| c.kind() == SyntaxKind::ImportSpecifier)
    {
        let Some(path) = i
            .children_with_tokens()
            .filter_map(|t| t.into_token())
            .find(|t| t.kind() == SyntaxKind::StringLiteral)
            .map(|t| t.text().trim_matches('"').to_owned())
        else {
            continue;
        };
        let to = join_rel(file, &path);
        if let Some(list) = i.child_node(SyntaxKind::ImportIdentifierList) {
            for id in list.children() {
                let ext = id
                    .child_node(SyntaxKind::ExternalName)
                    .map(|n| norm(n.text().to_string().trim()))
                    .unwrap_or_default();
                let int = id
                    .child_node(SyntaxKind::InternalName)
                    .map(|n| norm(n.text().to_string().trim()))
                    .unwrap_or_else(|| ext.clone());
                imports.insert(int, (to.clone(), ext));
            }
        }
        import_nodes.push((path, i));
    }
    // `export { … } from "x"`: the parser puts the path in an ExportModule node
    // or straight in the list, by version, so any text in an export list is one.
    let reexports = doc
        .children()
        .filter(|c| {
            c.kind() == SyntaxKind::ExportsList && c.child_node(SyntaxKind::Component).is_none()
        })
        .flat_map(|c| {
            c.descendants_with_tokens()
                .filter_map(|t| t.into_token())
                .collect::<Vec<_>>()
        })
        .filter(|t| t.kind() == SyntaxKind::StringLiteral)
        .map(|t| t.text().trim_matches('"').to_owned())
        .collect();
    File {
        text,
        doc,
        imports,
        import_nodes,
        reexports,
    }
}
