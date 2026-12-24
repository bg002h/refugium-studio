//! The variant screens (A15, A16): screens of Studio's own, with sample data,
//! put under a project's Your screens. The wallet shows no variants in this
//! version and none of this is in its own source.

use crate::ops::{self, Change, Outcome};
use crate::project::{Project, Result, StudioError, err};
use crate::slint_tree::Tree;
use crate::yours;

/// The first lines' second line: on such a screen amounts, waits and states
/// are watched as on a copy of a wallet screen.
pub const WATCHED: &str = "// Studio watches the amounts, waits and states here";

const SHARED: [(&str, &str); 6] = [
    (
        "variants-data.slint",
        include_str!("../../variants/variants-data.slint"),
    ),
    (
        "variants-parts.slint",
        include_str!("../../variants/variants-parts.slint"),
    ),
    (
        "variants-view-grid.slint",
        include_str!("../../variants/variants-view-grid.slint"),
    ),
    (
        "variants-view-time.slint",
        include_str!("../../variants/variants-view-time.slint"),
    ),
    (
        "variants-view-wallet.slint",
        include_str!("../../variants/variants-view-wallet.slint"),
    ),
    (
        "variants-view-notice.slint",
        include_str!("../../variants/variants-view-notice.slint"),
    ),
];

/// Whether a source file says its amounts, waits and states are watched.
pub(crate) fn watched(text: &str) -> bool {
    text.lines().any(|l| l == WATCHED)
}

/// The same, of the file as it is in the project now.
pub(crate) fn watched_file(p: &Project, file: &str) -> bool {
    std::fs::read_to_string(p.ui(file)).is_ok_and(|text| watched(&text))
}

/// The screens, in the list's order: the name, the view it shows and how that
/// view starts.
const SCREENS: [(&str, &str, &str, &str); 9] = [
    (
        "Variants grid",
        "VariantsGrid",
        "variants-view-grid.slint",
        "",
    ),
    (
        "Variants list",
        "VariantsGrid",
        "variants-view-grid.slint",
        " shown: 2; ",
    ),
    (
        "Variants wallet",
        "VariantsWallet",
        "variants-view-wallet.slint",
        "",
    ),
    (
        "Variants main wallet",
        "VariantsWallet",
        "variants-view-wallet.slint",
        " cell: 2; wallet: 0; ",
    ),
    (
        "Variants no wait",
        "VariantsWallet",
        "variants-view-wallet.slint",
        " cell: 2; wallet: 2; ",
    ),
    (
        "Variants empty",
        "VariantsWallet",
        "variants-view-wallet.slint",
        " cell: 2; wallet: -1; ",
    ),
    (
        "Variants consent",
        "VariantsWallet",
        "variants-view-wallet.slint",
        " consent: true; ",
    ),
    (
        "Variants consent no wait",
        "VariantsWallet",
        "variants-view-wallet.slint",
        " cell: 2; wallet: 2; consent: true; ",
    ),
    (
        "Variants hidden",
        "VariantsNotice",
        "variants-view-notice.slint",
        "",
    ),
];

/// Put the variant screens under Your screens, as one edit.
pub fn install(p: &Project) -> Result<Outcome> {
    let t = Tree::load(p)?;
    let host = t.base.ui.yours_host.clone();
    let file = t
        .files
        .get(&host)
        .ok_or_else(|| StudioError(format!("{host} is not there.")))?;
    let folder = p.manifest().yours_slash();
    if SHARED
        .iter()
        .any(|(name, _)| p.ui(&format!("{folder}{name}")).exists())
    {
        return err("The variant screens are there already.");
    }
    let mut c = Change::new(
        "Put the variant screens under Your screens",
        format!("{folder}variants-view-grid.slint"),
    );
    let mut imports = String::new();
    let mut lines = vec![];
    for (name, view, from, start) in SCREENS {
        let n = yours::names_in(p.manifest(), name)?;
        yours::taken(p, &t, &n, None)?;
        imports += &format!("{}\n", yours::import_line(&host, &n));
        lines.push(yours::registry_line(&n));
        let text = format!(
            "{}{name}{}\n{WATCHED}\nimport {{ {view} }} from \"{from}\";\n\nexport component {} inherits {view} {{{start}}}\n",
            yours::TITLE_BEFORE,
            yours::TITLE_AFTER,
            n.comp
        );
        c.text.insert(p.ui_rel(&n.file), text);
    }
    for (name, text) in SHARED {
        c.text.insert(
            p.ui_rel(&format!("{folder}{name}")),
            format!("{WATCHED}\n{text}"),
        );
    }
    let top = file
        .import_nodes
        .first()
        .map_or(0, |(_, n)| crate::slint_tree::trimmed(n).start);
    let end = file.text.find(yours::REGISTRY_END).unwrap_or(0);
    let line = yours::put_lines(&file.text, end, &lines)?;
    c.slint(&t, &host, vec![(top..top, imports), line]);
    ops::commit(p, c)
}
