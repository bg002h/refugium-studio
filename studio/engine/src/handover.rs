//! Hand it over (the spec 9): one folder with everything the wallet team
//! needs, or what stops it, said before anything is written.

use std::fmt::Write as _;
use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use crate::export::{self, Shoot};
use crate::overrides::{self, ReviewRow};
use crate::project::{Project, Result, StudioError, err};
use crate::reasons::{self, Listed};
use crate::{hand, journal, ops, page, screens, secrets, slint_tree::Tree, wishes, yours};

/// T-78.
const NOTHING: &str =
    "There is nothing to hand over yet: nothing is changed and nothing is asked for.";
const NAME: &str = "An export's name needs a letter or a digit from a to z or 0 to 9.";
/// The folder while it is made.
const STAGED: &str = ".hand-over.new";

/// A hand-over that was made.
#[derive(Debug)]
pub struct Handed {
    pub dir: PathBuf,
    /// Pictures that could not be taken, with why.
    pub missing: Vec<String>,
    tree: String,
    orders: Vec<(String, String)>,
}

impl Handed {
    /// Compare with the very inputs checked before and after writing the
    /// export. A file edited outside Studio need not change its journal.
    pub fn current(&self, p: &Project) -> bool {
        self.dir.is_dir()
            && hand::tree_now(p).is_ok_and(|tree| tree == self.tree)
            && core_orders(p) == self.orders
    }

    /// T-79.
    pub fn done(&self) -> String {
        format!(
            "The hand-over is ready to send: {}\nRead hand-over.md first.",
            self.dir.display()
        )
    }
}

/// T-80: the last line of an export that is one part.
pub fn one_part(p: &Project) -> String {
    format!(
        "This is one part. For the whole design in one folder, run: {} hand-over",
        p.command()
    )
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The line of T-75 for each reason to confirm: its ID and the line.
pub fn named(p: &Project) -> Result<Vec<(String, String)>> {
    let clean = page::shareable(p);
    Ok(reasons::list(p, "to-confirm")?
        .rows
        .into_iter()
        .map(|r| {
            let who = r.log.iter().rev().find(|e| e.writes());
            let line = format!(
                "{}  {}: {} ({})",
                r.id,
                one_line(&clean(&r.edit)),
                one_line(&clean(&r.reason)),
                who.map(reasons::Entry::who).unwrap_or_default()
            );
            (r.id, line)
        })
        .collect())
}

/// the spec 9.2 item 5: no export leaves with a reason to confirm.
pub(crate) fn to_confirm(p: &Project) -> Result<()> {
    match reasons_stop(p)? {
        Some((said, _)) => Err(p.refuse(3, said)),
        None => Ok(()),
    }
}

/// T-75 as it reads now, with the ID and the line of each reason it names;
/// `None` when no reason is left to confirm.
#[allow(clippy::type_complexity)]
pub fn reasons_stop(p: &Project) -> Result<Option<(String, Vec<(String, String)>)>> {
    let waiting = named(p)?;
    let Some((first, _)) = waiting.first() else {
        return Ok(None);
    };
    let (reasons, are) = match waiting.len() {
        1 => ("1 reason".to_owned(), "is"),
        n => (format!("{n} reasons"), "are"),
    };
    let mut s = format!(
        "Not handed over: {reasons} by an agent, or by somebody Studio does not know, {are} not confirmed yet.\n"
    );
    for (_, line) in &waiting {
        let _ = writeln!(s, "{line}");
    }
    let _ = write!(
        s,
        "A person confirms them in Studio's window, under Reasons (Ctrl+7), or in a terminal, here the first: {} confirm-reason {first} --person \"NAME\"\nWith --same it also confirms the reasons with the same words on the same kind of change.",
        p.command()
    );
    Ok(Some((s, waiting)))
}

/// the spec 9.2 items 2 to 5.
fn stop(p: &Project) -> Result<()> {
    let orders = overrides::order_rows(p);
    if page::changed(p)?.is_empty() && wishes::list(p)?.is_empty() && orders.is_empty() {
        return err(NOTHING);
    }
    // A core work order goes in whole: none is read from outside the project.
    journal::no_links(p, orders.iter().map(|r| r.path.as_str()))?;
    let clean = page::shareable(p);
    let checked = hand::zone_check(p).map_err(|e| {
        StudioError(format!(
            "Not handed over: the zone check could not run ({}).\nMend what this names, then try again.",
            one_line(&clean(&e.0))
        ))
    })?;
    let failed = checked.last.starts_with("zone check: FAIL");
    let fail = |lines: &[String]| {
        let lines: String = lines.iter().map(|l| format!("{}\n", clean(l))).collect();
        StudioError(format!(
            "Not handed over: the zone check failed.\n{lines}To put a file in the core back as the wallet has it: {} revert-path PATH",
            p.command()
        ))
    };
    let rows: Vec<ReviewRow> = match overrides::to_decide(p) {
        Ok(rows) => rows,
        Err(_) if failed => return Err(fail(&checked.problems)),
        Err(e) => {
            return err(format!(
                "Not handed over: the zone check could not run ({}).\nMend what this names, then try again.",
                one_line(&clean(&e.0))
            ));
        }
    };
    if !rows.is_empty() {
        let code = if rows.iter().any(overrides::in_the_core) {
            2
        } else {
            3
        };
        let lines: String = rows
            .iter()
            .map(|r| format!("{}\n", clean(&r.text)))
            .collect();
        let c = p.command();
        let changes = match rows.len() {
            1 => "1 change needs".to_owned(),
            n => format!("{n} changes need"),
        };
        return Err(p.refuse(
            code,
            format!(
                "Not handed over: {changes} a decision first.\n{lines}Decide them in Studio's window, under Review. In a terminal, to keep a change that is not in the core: {c} confirm PATH --override \"WHY\"\nTo put a file back as the wallet has it: {c} revert-path PATH"
            ),
        ));
    }
    if failed {
        return Err(fail(&checked.problems));
    }
    to_confirm(p)
}

/// `hand-over [NAME]`. `say` is told what is being done (T-53).
pub fn make(
    p: &Project,
    name: &str,
    shoot: &mut Shoot<'_>,
    say: &mut dyn FnMut(&str),
) -> Result<Handed> {
    p.writable()?;
    p.classified()?;
    overrides::readable(p)?;
    let name = match name.trim() {
        "" => "hand-over",
        n => n,
    };
    if export::slug(name).is_empty() {
        return err(NAME);
    }
    secrets::keep(name)?;
    let exports = export::exports_dir(p);
    let staged = exports.join(STAGED);
    let inside = staged.join("pictures");
    let inside = inside.strip_prefix(p.root()).unwrap_or(&inside);
    journal::no_links(p, [inside.to_string_lossy().as_ref()])?;
    let _one = page::one_at_a_time(p)?;
    // Made once more if the project changes while it is made.
    for _ in 0..2 {
        let was = hand::tree_now(p)?;
        // `tree_now` leaves the exports out, where the core work orders are.
        let asked = core_orders(p);
        // What stops it is looked at on the very state that is handed over.
        stop(p)?;
        // The page first: it refuses a secret before anything is written here.
        let (html, unseen) = page::make(p, say, true)?;
        clear(&staged)?;
        std::fs::create_dir_all(staged.join("pictures"))?;
        let made = fill(p, name, &staged, &html, &was, shoot);
        let now = hand::tree_now(p);
        let mut missing = match made {
            Ok(m) if now.as_ref().is_ok_and(|n| *n == was) && core_orders(p) == asked => m,
            Ok(_) => {
                clear(&staged)?;
                now?;
                continue;
            }
            Err(e) => {
                clear(&staged)?;
                return Err(e);
            }
        };
        missing.extend(unseen.into_iter().map(|(s, why)| format!("{s}: {why}")));
        let dir = export::free_dir(&exports, name);
        if let Err(e) = std::fs::rename(&staged, &dir) {
            clear(&staged)?;
            return Err(e.into());
        }
        return Ok(Handed {
            dir,
            missing,
            tree: was,
            orders: asked,
        });
    }
    err(page::MOVED_ON)
}

/// The core work orders there are, each with its number and words.
fn core_orders(p: &Project) -> Vec<(String, String)> {
    let rows = overrides::order_rows(p);
    rows.into_iter().map(|r| (r.path, r.text)).collect()
}

/// Take the folder an export was being made in out of the way.
fn clear(staged: &Path) -> Result<()> {
    match std::fs::remove_dir_all(staged) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The files of the spec 9.1 in `dir`; what had no picture.
fn fill(
    p: &Project,
    name: &str,
    dir: &Path,
    html: &str,
    was: &str,
    shoot: &mut Shoot<'_>,
) -> Result<Vec<String>> {
    let clean = page::shareable(p);
    let file_of = page::shareable_file(p);
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text);
    let mut missing = vec![];
    write("what-i-changed.html", html)?;

    let to_do = export::todo_in(p, "to-do", |_| Ok(dir.to_owned()), shoot)?;
    missing.extend(to_do.missing);
    if to_do.items == 0 {
        std::fs::remove_file(&to_do.markdown)?;
    } else {
        write(
            "todo.md",
            &file_of(&std::fs::read_to_string(&to_do.markdown)?),
        )?;
    }

    let t = Tree::load(p)?;
    let mut orders: Vec<(String, String)> = vec![];
    for s in screens::list(p, &t)? {
        if !s.yours || yours::copy_of(p, &s.route).is_none() {
            continue;
        }
        let d = export::differences(p, &s.id)?;
        if d.changes.is_empty() && d.todo.is_empty() {
            continue;
        }
        let file = format!("work-order-{}.md", export::slug(&s.id));
        let prefix = format!("{}-", export::slug(&s.id));
        let x = export::work_order_in(
            p,
            &s.id,
            "",
            |_| Ok(dir.to_owned()),
            (&file, &prefix),
            shoot,
        )?;
        missing.extend(x.missing);
        write(&file, &file_of(&std::fs::read_to_string(&x.markdown)?))?;
        orders.push((file, s.title.clone()));
    }

    let mut core: Vec<(String, String)> = vec![];
    // Listed once, looked at for links, and only that list is read.
    let asked = overrides::order_rows(p);
    journal::no_links(p, asked.iter().map(|r| r.path.as_str()))?;
    for row in asked {
        let text = read_own(p, &row.path)?;
        let (number, label) = row.text.split_once(' ').unwrap_or((&row.text, ""));
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return err(format!("{} has no number.", row.path));
        }
        let mut file = format!("core-order-{number}.md");
        let mut n = 1;
        while dir.join(&file).exists() {
            n += 1;
            file = format!("core-order-{number}-{n}.md");
        }
        // A label Studio cut short may hold the beginning of a secret.
        let cut = secrets::cut_secret(label);
        let text = if cut {
            text.replace(label, secrets::LEFT_OUT)
        } else {
            text
        };
        let label = if cut { secrets::LEFT_OUT } else { label };
        write(&file, &file_of(&text))?;
        core.push((file, label.to_owned()));
    }

    let mut rows = reasons::list(p, "everyone")?.rows;
    for r in &mut rows {
        if secrets::cut_secret(&r.edit) {
            r.edit = secrets::LEFT_OUT.into();
        }
    }
    // One that came since `stop` looked, and may be gone again by the end.
    if rows.iter().any(|r| r.state == "to confirm") {
        to_confirm(p)?;
        return err(page::MOVED_ON);
    }
    let mut json = serde_json::to_value(&rows).map_err(|e| StudioError(e.to_string()))?;
    shared(&mut json, &clean);
    let json = serde_json::to_string_pretty(&json).map_err(|e| StudioError(e.to_string()))?;
    write("reasons.json", &(json + "\n"))?;

    // What a reader reads first.
    let (mut md, _) = export::head(
        p,
        &format!("Studio hand-over: {name}"),
        &Some(was.to_owned()),
    );
    let section = |md: &mut String, heading: &str, body: &str| {
        let body = if body.trim().is_empty() {
            "None.\n"
        } else {
            body
        };
        let _ = write!(md, "## {heading}\n\n{body}\n");
    };
    let list = |of: &[(String, String)]| -> String {
        of.iter()
            .map(|(file, what)| format!("- `{file}`: {what}\n"))
            .collect()
    };
    let mut held = "- `what-i-changed.html`: the page “What I changed”.\n".to_owned();
    if to_do.items > 0 {
        held.push_str("- `todo.md`: the to-do list.\n");
    }
    for (file, title) in &orders {
        let _ = writeln!(held, "- `{file}`: the work order of “{title}”.");
    }
    for (file, _) in &core {
        let _ = writeln!(held, "- `{file}`: a core work order.");
    }
    held.push_str("- `reasons.json`: every reason, with who gave it.\n");
    held.push_str("- `pictures/`: the pictures of the to-do list and the work orders.\n");
    section(&mut md, "What is in this folder", &held);
    let changes = page::text(p)?;
    section(&mut md, "Changes", &changes);
    let needs = match to_do.items {
        0 => String::new(),
        1 => "1 part has no code behind it: see `todo.md`.\n".into(),
        n => format!("{n} parts have no code behind them: see `todo.md`.\n"),
    };
    section(&mut md, "What needs code", &needs);
    section(&mut md, "Work orders", &list(&orders));
    let asked: String = wishes::list(p)?
        .into_iter()
        .map(|mut w| {
            if secrets::cut_secret(&w.wish.part) {
                w.wish.part = secrets::LEFT_OUT.into();
            }
            if let Some(named) = w.wish.named.as_mut()
                && secrets::cut_secret(named)
            {
                *named = secrets::LEFT_OUT.into();
            }
            format!("- {}\n", w.line())
        })
        .collect();
    section(&mut md, "Wishes", &asked);
    let notes: String = ops::notes(p)
        .iter()
        .map(|n| format!("- {} (`{}`)\n", one_line(&n.text), n.address))
        .collect();
    section(&mut md, "Notes from the designer", &notes);
    for (heading, state) in [
        (
            "Reasons an agent wrote, not looked at a second time",
            "confirmed",
        ),
        (
            "Reasons an agent wrote, looked at a second time",
            "looked at a second time",
        ),
        ("Reasons people gave", "by a person"),
    ] {
        let of: String = rows
            .iter()
            .filter(|r| r.state == state)
            .map(reason)
            .collect();
        section(&mut md, heading, &of);
    }
    section(&mut md, "Core work orders", &list(&core));
    write("hand-over.md", &file_of(&md))?;
    Ok(missing)
}

/// The file `rel` of the project, not through a link that took its place or
/// that of a folder it is in.
pub(crate) fn read_own(p: &Project, rel: &str) -> Result<String> {
    let mut text = String::new();
    let read = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(p.path(rel))
        .and_then(|mut f| f.read_to_string(&mut text));
    // A link is named before what the system says of it.
    journal::no_links(p, [rel])?;
    read?;
    Ok(text)
}

/// A reason as `hand-over.md` holds it, with its whole log.
fn reason(r: &Listed) -> String {
    let mut s = format!(
        "- {}  {}: {}\n",
        r.id,
        one_line(&r.edit),
        one_line(&r.reason)
    );
    for e in &r.log {
        let _ = writeln!(s, "    {}", e.line());
    }
    for f in &r.records {
        let _ = writeln!(
            s,
            "    In: {} ({})",
            one_line(&f.path),
            overrides::phrase(&f.kind)
        );
    }
    s
}

/// Every string of `v` as a copy that leaves the project may hold it.
fn shared(v: &mut serde_json::Value, clean: &dyn Fn(&str) -> String) {
    match v {
        serde_json::Value::String(s) => *s = clean(s),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| shared(x, clean)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| shared(x, clean)),
        _ => {}
    }
}
