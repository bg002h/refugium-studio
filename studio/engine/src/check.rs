//! Does the edited source compile? Asked before anything is written.

use std::collections::BTreeMap;
use std::rc::Rc;

use i_slint_compiler::diagnostics::BuildDiagnostics;
use i_slint_compiler::generator::OutputFormat;
use i_slint_compiler::{CompilerConfiguration, EmbedResourcesKind};

use crate::project::{Project, Result, StudioError, err};
use crate::slint_tree::first_error;

/// Compile the whole UI with `over` (project path to new text) in place of the
/// files on disk, all passes, as the app's own build does.
pub fn check_ui(p: &Project, over: &BTreeMap<String, String>) -> Result<()> {
    let entry = p.ui(&p.manifest().ui.entry);
    let entry_rel = p.ui_rel(&p.manifest().ui.entry);
    let src = match over.get(&entry_rel) {
        Some(s) => s.clone(),
        None => p.read(&entry_rel)?,
    };
    let mut cfg = CompilerConfiguration::new(OutputFormat::Interpreter);
    cfg.embed_resources = EmbedResourcesKind::ListAllResources;
    let files: BTreeMap<String, String> = over
        .iter()
        .map(|(k, v)| (p.path(k).to_string_lossy().into_owned(), v.clone()))
        .collect();
    cfg.open_import_callback = Some(Rc::new(move |path| {
        let hit = files.get(&path).cloned();
        Box::pin(async move { hit.map(Ok) })
    }));
    let fut =
        i_slint_compiler::load_root_file(&entry, &entry, src, BuildDiagnostics::default(), cfg);
    let mut fut = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let std::task::Poll::Ready((_, diag, _)) = fut.as_mut().poll(&mut cx) else {
        return Err(StudioError("the compile check stopped".into()));
    };
    if diag.has_errors() {
        return err(first_error(diag));
    }
    Ok(())
}

/// Said when a build failed and the edit is not why.
pub const NOT_THE_EDIT: &str = "The app does not build here, and this edit is not why";

/// Whether a build failed at a line of the project's own source, by what cargo
/// said: only then can an edit be why. A tool that is missing, a full disk or a
/// broken compiler cache names no such line.
pub fn failed_in_source(p: &Project, said: &str) -> bool {
    let mut error = false;
    for l in said.lines() {
        if l.starts_with("error") || l.starts_with("warning") {
            error = l.starts_with("error");
        }
        let Some(at) = l.trim_start().strip_prefix("--> ").filter(|_| error) else {
            continue;
        };
        // `path:line:column`; the path of another crate is a whole one.
        let file = std::path::Path::new(at.rsplitn(3, ':').last().unwrap_or(at));
        if file.is_relative() || file.starts_with(p.root()) {
            return true;
        }
    }
    false
}
