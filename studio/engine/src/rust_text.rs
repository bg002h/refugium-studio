//! Words that the program sets from Rust, found with a Rust parser.

use std::ops::Range;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use crate::project::{Project, Result, StudioError, err};
use crate::texts::{Part, Template};

/// One string in the Rust source that can be words on the screen. Names the
/// program reads a file by, or compares with, are left out: changing one would
/// break the file or the program.
#[derive(Clone, Debug)]
pub struct RustText {
    /// Project path of the file.
    pub file: String,
    pub line: usize,
    /// The literal with its quotes.
    pub range: Range<usize>,
    pub template: Template,
    /// Whether it is the format string of `format!` and the like.
    pub is_format: bool,
    /// The constant it is the whole value of.
    pub constant: Option<String>,
    /// The function or constant it stands in.
    pub place: String,
}

/// A use of a constant.
#[derive(Clone, Debug)]
pub struct RustUse {
    pub file: String,
    pub line: usize,
    /// The whole path, `texts::ESC_KEY`.
    pub range: Range<usize>,
    /// The call it is an argument of (`set_esc_key`), when there is one.
    pub call: String,
    pub place: String,
}

/// Every string and constant use of the app's Rust source.
pub struct RustIndex {
    pub texts: Vec<RustText>,
    pub uses: Vec<(String, RustUse)>,
}

fn rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

impl RustIndex {
    pub fn load(p: &Project) -> Result<RustIndex> {
        RustIndex::load_from(p, &|rel| p.read(rel).ok())
    }

    /// The same of another state of the files: `read` gives each one's text,
    /// none for a file that was not there.
    pub fn load_from(p: &Project, read: &dyn Fn(&str) -> Option<String>) -> Result<RustIndex> {
        let mut ix = RustIndex {
            texts: vec![],
            uses: vec![],
        };
        for d in &p.manifest().words.dirs {
            let mut files = vec![];
            rs_files(&p.path(d), &mut files);
            for f in files {
                let rel = f
                    .strip_prefix(p.root())
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Some(src) = read(&rel) else {
                    continue;
                };
                let ast = syn::parse_file(&src)
                    .map_err(|e| StudioError(format!("{rel} does not read as Rust: {e}")))?;
                let mut v = Walk {
                    file: &rel,
                    ix: &mut ix,
                    place: vec![],
                    calls: vec![],
                };
                v.visit_file(&ast);
            }
        }
        // Sample data is the last place to look for shown words.
        ix.texts.sort_by_key(|t| t.file.contains("/fixtures/"));
        Ok(ix)
    }

    /// Where a constant is used.
    pub fn uses_of(&self, name: &str) -> Vec<&RustUse> {
        self.uses
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, u)| u)
            .collect()
    }
}

struct Walk<'a> {
    file: &'a str,
    ix: &'a mut RustIndex,
    place: Vec<String>,
    calls: Vec<String>,
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && a.meta.require_list().is_ok_and(|l| {
                    let s = l.tokens.to_string();
                    s.contains("test") && !s.contains("not") && !s.contains("feature")
                }))
    })
}

const FORMATS: [&str; 8] = [
    "format",
    "write",
    "writeln",
    "print",
    "println",
    "eprintln",
    "format_args",
    "panic",
];

/// Methods that look something up by a name or compare with it.
const LOOKUPS: [&str; 18] = [
    "get",
    "get_mut",
    "insert",
    "remove",
    "pointer",
    "field",
    "contains",
    "contains_key",
    "eq_ignore_ascii_case",
    "starts_with",
    "ends_with",
    "strip_prefix",
    "strip_suffix",
    "trim_start_matches",
    "split",
    "split_once",
    "find",
    "replace",
];

/// The app's own functions that read a named entry of a saved file.
const READERS: [&str; 6] = ["field", "text", "list", "val", "named", "get"];

fn is_text(e: &syn::Expr) -> bool {
    match e {
        syn::Expr::Lit(l) => matches!(l.lit, syn::Lit::Str(_)),
        syn::Expr::Reference(r) => is_text(&r.expr),
        _ => false,
    }
}

impl Walk<'_> {
    fn text(&mut self, l: &syn::LitStr, is_format: bool, constant: Option<String>) {
        let value = l.value();
        if !value.chars().any(char::is_alphabetic) {
            return;
        }
        let span = l.span();
        self.ix.texts.push(RustText {
            file: self.file.into(),
            line: span.start().line,
            range: span.byte_range(),
            template: template(&value, is_format),
            is_format,
            constant,
            place: self.place.join(" / "),
        });
    }

    fn tokens(&mut self, ts: TokenStream, format: bool) {
        let mut first = true;
        let mut prev_ident = String::new();
        let mut bang = false;
        // After `==`, `!=` or `.get(` a text is compared or looked up.
        let mut punct = String::new();
        let mut ts = ts.into_iter().peekable();
        while let Some(t) = ts.next() {
            let before = std::mem::take(&mut punct);
            match t {
                // `"name": value` in `json!`, `"name" => value`.
                TokenTree::Literal(_)
                    if before == "=="
                        || before == "!="
                        || (!format
                            && matches!(ts.peek(), Some(TokenTree::Punct(p))
                            if p.as_char() == ':' || p.as_char() == '=' || p.as_char() == '|')) =>
                {
                    first = false;
                    bang = false;
                }
                TokenTree::Literal(l) => {
                    if let Ok(s) = syn::parse2::<syn::LitStr>(TokenStream::from(TokenTree::from(l)))
                    {
                        self.text(&s, format && first, None);
                        first = false;
                    }
                    bang = false;
                }
                TokenTree::Group(g) => {
                    let f = bang && FORMATS.contains(&prev_ident.as_str());
                    let looks = !bang && LOOKUPS.contains(&prev_ident.as_str());
                    let mut inner = g.stream().into_iter().peekable();
                    if looks && matches!(inner.peek(), Some(TokenTree::Literal(_))) {
                        inner.next();
                    }
                    self.tokens(inner.collect(), f);
                    prev_ident.clear();
                    bang = false;
                }
                TokenTree::Ident(i) => {
                    prev_ident = i.to_string();
                    if is_const_name(&prev_ident) {
                        self.ix.uses.push((
                            prev_ident.clone(),
                            RustUse {
                                file: self.file.into(),
                                line: i.span().start().line,
                                range: i.span().byte_range(),
                                call: self.calls.last().cloned().unwrap_or_default(),
                                place: self.place.join(" / "),
                            },
                        ));
                    }
                    bang = false;
                }
                TokenTree::Punct(p) => {
                    // An attribute, a doc comment among them, is no text of the app.
                    if p.as_char() == '#'
                        && matches!(ts.peek(), Some(TokenTree::Group(g))
                            if g.delimiter() == Delimiter::Bracket)
                    {
                        ts.next();
                        continue;
                    }
                    bang = p.as_char() == '!';
                    punct = before;
                    punct.push(p.as_char());
                }
            }
        }
    }
}

fn is_const_name(s: &str) -> bool {
    s.len() > 1
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && s.chars().any(|c| c.is_ascii_uppercase())
}

impl<'a> Visit<'a> for Walk<'_> {
    fn visit_item_mod(&mut self, i: &'a syn::ItemMod) {
        if !is_test(&i.attrs) {
            visit::visit_item_mod(self, i);
        }
    }
    fn visit_attribute(&mut self, _: &'a syn::Attribute) {}
    fn visit_item_fn(&mut self, i: &'a syn::ItemFn) {
        if is_test(&i.attrs) {
            return;
        }
        self.place.push(i.sig.ident.to_string());
        visit::visit_item_fn(self, i);
        self.place.pop();
    }
    fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
        if is_test(&i.attrs) {
            return;
        }
        self.place.push(i.sig.ident.to_string());
        visit::visit_impl_item_fn(self, i);
        self.place.pop();
    }
    fn visit_item_const(&mut self, i: &'a syn::ItemConst) {
        self.place.push(i.ident.to_string());
        if let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) = &*i.expr
        {
            self.text(s, false, Some(i.ident.to_string()));
        } else {
            visit::visit_item_const(self, i);
        }
        self.place.pop();
    }
    fn visit_item_use(&mut self, _: &'a syn::ItemUse) {}
    fn visit_expr_method_call(&mut self, i: &'a syn::ExprMethodCall) {
        self.visit_expr(&i.receiver);
        self.calls.push(i.method.to_string());
        let looks = LOOKUPS.contains(&i.method.to_string().as_str());
        for (n, a) in i.args.iter().enumerate() {
            if !(looks && n == 0 && is_text(a)) {
                self.visit_expr(a);
            }
        }
        self.calls.pop();
    }
    fn visit_expr_call(&mut self, i: &'a syn::ExprCall) {
        let reads = matches!(&*i.func, syn::Expr::Path(p)
            if p.path.segments.last().is_some_and(|s| READERS.contains(&s.ident.to_string().as_str())));
        self.visit_expr(&i.func);
        for (n, a) in i.args.iter().enumerate() {
            if !(reads && n > 0 && is_text(a)) {
                self.visit_expr(a);
            }
        }
    }
    fn visit_expr_binary(&mut self, i: &'a syn::ExprBinary) {
        let compares = matches!(i.op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_));
        for e in [&i.left, &i.right] {
            if !(compares && is_text(e)) {
                self.visit_expr(e);
            }
        }
    }
    fn visit_expr_index(&mut self, i: &'a syn::ExprIndex) {
        self.visit_expr(&i.expr);
        if !is_text(&i.index) {
            self.visit_expr(&i.index);
        }
    }
    /// What a match compares with.
    fn visit_pat(&mut self, _: &'a syn::Pat) {}
    fn visit_lit_str(&mut self, l: &'a syn::LitStr) {
        self.text(l, false, None);
    }
    fn visit_expr_path(&mut self, i: &'a syn::ExprPath) {
        if let Some(s) = i.path.segments.last()
            && is_const_name(&s.ident.to_string())
        {
            self.ix.uses.push((
                s.ident.to_string(),
                RustUse {
                    file: self.file.into(),
                    line: i.span().start().line,
                    range: i.span().byte_range(),
                    call: self.calls.last().cloned().unwrap_or_default(),
                    place: self.place.join(" / "),
                },
            ));
        }
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        let name = m
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        self.tokens(m.tokens.clone(), FORMATS.contains(&name.as_str()));
    }
}

/// `{name}` pieces of a Rust string. In a plain string only `{word}` is taken
/// for a filled-in value (the app replaces some of those itself).
fn template(s: &str, is_format: bool) -> Template {
    let mut parts = vec![];
    let mut words = String::new();
    let mut unnamed = 0;
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if is_format && (rest.starts_with("{{") || rest.starts_with("}}")) {
            words.push(c);
            rest = &rest[2..];
            continue;
        }
        if c == '{'
            && let Some(end) = rest.find('}')
        {
            let inside = &rest[1..end];
            let name = inside.split(':').next().unwrap_or("");
            let wordy = name.chars().all(|c| c.is_alphanumeric() || c == '_');
            if wordy && (is_format || !name.is_empty()) {
                parts.push(Part::Words(std::mem::take(&mut words)));
                let shown = if name.is_empty() || name.chars().all(|c| c.is_ascii_digit()) {
                    unnamed += 1;
                    if unnamed == 1 {
                        "value".to_owned()
                    } else {
                        format!("value {unnamed}")
                    }
                } else {
                    name.replace('_', " ")
                };
                parts.push(Part::Value {
                    name: shown,
                    source: rest[..=end].to_owned(),
                });
                rest = &rest[end + 1..];
                continue;
            }
        }
        // A `<...>` placeholder the program fills in itself (SP-2.7).
        if c == '<'
            && rest[1..].starts_with(char::is_alphabetic)
            && let Some(end) = rest.find('>')
            && !rest[1..end].contains('<')
        {
            parts.push(Part::Words(std::mem::take(&mut words)));
            parts.push(Part::Value {
                name: rest[1..end].replace('_', " "),
                source: rest[..=end].to_owned(),
            });
            rest = &rest[end + 1..];
            continue;
        }
        words.push(c);
        rest = &rest[c.len_utf8()..];
    }
    parts.push(Part::Words(words));
    parts.retain(|p| !matches!(p, Part::Words(w) if w.is_empty()));
    // Built directly: unnamed values all have the source `{}` and are told
    // apart by the names given above.
    Template { parts }
}

/// The literal for an edited text.
pub fn rust_quote(t: &RustText, new: &Template) -> Result<String> {
    let order = |t: &Template| -> Vec<(String, String)> {
        t.values()
            .into_iter()
            .map(|(n, s)| (n.to_owned(), s.to_owned()))
            .collect()
    };
    let (old_order, new_order) = (order(&t.template), order(new));
    let renumber = t.is_format
        && old_order != new_order
        && old_order
            .iter()
            .any(|(_, s)| s.starts_with("{}") || s.starts_with("{:"));
    let mut body = String::new();
    for p in &new.parts {
        match p {
            Part::Words(w) => {
                if t.is_format {
                    body.push_str(&w.replace('{', "{{").replace('}', "}}"));
                } else {
                    body.push_str(w);
                }
            }
            Part::Value { name, source } => {
                if renumber && (source.starts_with("{}") || source.starts_with("{:")) {
                    // `{}` takes the values in order; a moved one says which.
                    let i = old_order
                        .iter()
                        .filter(|(_, s)| s.starts_with("{}") || s.starts_with("{:"))
                        .position(|(n, _)| n == name)
                        .unwrap_or(0);
                    body.push_str(&format!("{{{i}{}", &source[1..]));
                } else {
                    body.push_str(source);
                }
            }
        }
    }
    let lit = syn::LitStr::new(&body, proc_macro2::Span::call_site());
    let out = quote_lit(&lit);
    match syn::parse_str::<syn::LitStr>(&out) {
        Ok(l) if l.value() == body => Ok(out),
        _ => err("This text holds a character Studio can't write. Nothing was changed."),
    }
}

/// A Rust literal that keeps letters such as `é` and `’` readable.
fn quote_lit(l: &syn::LitStr) -> String {
    let mut o = String::from("\"");
    for c in l.value().chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c if c.is_control() => o.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
