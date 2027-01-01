//! `mr-studio`: every Studio edit from the command line. The Studio window
//! calls the same functions.

use std::collections::BTreeMap;
use std::path::PathBuf;

use studio_engine::flags::{self, Shown};
use studio_engine::overrides::Via;
use studio_engine::project::OLD_SOURCE;
use studio_engine::slint_tree::Tree;
use studio_engine::{
    Project, Result, StudioError, art, build, check, err, export, hand, handover, journal, may,
    ops, overrides, page, projects, reach, reasons, rust_text, screens, shots, versions, who,
    wishes, yours, zones,
};

const HELP: &str = "mr-studio [--project DIR] [--json] COMMAND

Looking
  screens                          every screen, step and dialog
  reach [SCREEN]                   how each screen is reached, or \"no way in\"
  elements FILE|SCREEN             the parts of a screen, with their addresses
  warnings [WALK.json]             every warning in the source, or of what
                                  scripts/studio-walk.py saw on the screens
  places WALK.json                 where each text it saw is in the source
  inspect ADDRESS [--shown TEXT]   everything about one part
  find WORDS                       where words are in the app
  hidden | flags | notes | edits   what has been done
  changed [--page]                 what is changed, in words; --page: with pictures, as a page
  reasons [LIST]                   the reasons an agent gave: all, to-confirm, confirmed,
                                   not-looked-at-again; or everyone
  wishes                           what was asked for, and what became of it
  may text|hide|style|wire ...     would this edit need a reason? (changes nothing)
  art [GROUP]                      the art library
  zone PATH...                     the zone of each path: free, warned (and why), core,
                                   or not code
  overrides                        the edits made anyway, each with the reason given
Editing
  hide ADDRESS | show ADDRESS
  text ID WORDS [--everywhere]     ID is from `inspect` or `find`
  placeholder ADDRESS WORDS [--everywhere]
                                   give an input field that has none a placeholder
                                   (`inspect` shows one that is there: use `text`)
  style ADDRESS [--size N] [--weight N] [--color C] [--align A] [--everywhere]
  move ADDRESS up|down
  art-in ADDRESS ART [--before] [--width N] [--at X,Y]
  art-replace ADDRESS ART | background ADDRESS ART | art-out ADDRESS
  art-set ADDRESS [--width N] [--align A] [--color C|none] [--by X,Y]
  confirm-reason ID --person NAME  a person confirms a reason an agent gave; --same: also those
                                   with the same words on the same kind of change
  look-again ID --person NAME      a person looks at a confirmed reason a second time
  change-reason ID --override WHY  other words for a reason; the old ones are kept
  wish ADDRESS|SCREEN WORDS        ask for something Studio cannot do
  wish-change ID WORDS | wish-done ID | wish-withdraw ID | wish-open ID
  wire ADDRESS SCREEN              make a button open a screen
  confirm PATH --override WHY      keep a change Studio did not make part by part, or one
                                   the newer source now asks a reason for
  revert-path PATH                 put a file back as it is in the source
Your screens
  new-screen NAME [--from T]       a screen of yours: blank (title, intro, Back), or from
                                   a template T: step, dialog, form or notice
  copy-screen SCREEN [NAME]        a copy of any screen under Your screens, with no code
                                   behind it (NAME: “TITLE copy” when left out)
  rename-screen SCREEN NAME | delete-screen SCREEN
  promote-screen SCREEN --override WHY
                                   put a screen of yours in the app's own screens
                                   it then counts as a funds screen
  variant-screens                  put the screens of wallets with variants under Your
                                   screens, with sample data
  pieces                           the app's pieces that go on a screen of yours
  add ADDRESS PIECE [--before|--inside]
                                   put a piece after a part (or before, or inside)
  delete ADDRESS                   delete a part of a screen of yours
  note ADDRESS WORDS               (empty words take the note away)
  undo | redo | history
Handing over
  hand-over [NAME]                 everything for the wallet team, in one folder
  todo [NAME]                      write the to-do list: every part of Your screens with no
                                  code behind it, with a picture of each, under the project
                                  in studio-exports/DATE-NAME/ (NAME: “to-do”)
  work-order SCREEN [NAME]         write a work order for a redesigned copy of an original
                                  screen: make the original look like it, keep its code
  tested                           the build the design was tried in, or “Not tried in a
                                  build yet”
Versions
  save NAME | versions | load NAME | compare NAME [NAME] | build NAME
  open NAME                        make or open the project NAME from the source
                                   in --project; prints its folder
  check                            does the project compile

With every command: --agent NAME or --person NAME says who you are. With neither, a reason
counts as an agent's, and a person has to confirm it before the design is handed over.

Some edits change more than words and looks (the list of screens, the wallet program's own
code, words on a funds screen). Studio makes them only with --override \"WHY\"; the reason is
kept and shown for review. Studio never changes the wallet's core: it writes a core work order
for the wallet team instead.
Exit codes: 0 done, 1 any other error, 2 it would change the core,
3 it needs a reason, a confirmation or a decision
(--override \"WHY\"; for a build, confirm PATH --override \"WHY\").

An address looks like start.slint#StartScreen/0.1 or start.slint#StartScreen/create-button.
The project is the folder given, $STUDIO_PROJECT, or the current one.";

/// The verbs that work on a project with a screen its base does not classify:
/// those that read for information and those that are a way back.
const STILL_WORK: [&str; 24] = [
    "reasons",
    "wishes",
    "changed",
    "reach",
    "elements",
    "warnings",
    "places",
    "inspect",
    "find",
    "hidden",
    "flags",
    "notes",
    "edits",
    "art",
    "zone",
    "overrides",
    "history",
    "versions",
    "compare",
    "tested",
    "pieces",
    // And the ways back.
    "undo",
    "revert-path",
    "load",
];

/// The verbs a project from before the split refuses (E-4): those that write
/// it or its versions (but `save`), `zone`, `build` and the exports.
const OLD_REFUSES: [&str; 41] = [
    "hand-over",
    "may",
    "wish",
    "wish-change",
    "wish-done",
    "wish-withdraw",
    "wish-open",
    "changed",
    "confirm-reason",
    "look-again",
    "change-reason",
    "variant-screens",
    "hide",
    "show",
    "text",
    "placeholder",
    "style",
    "move",
    "art-in",
    "art-replace",
    "background",
    "art-out",
    "art-set",
    "wire",
    "new-screen",
    "copy-screen",
    "rename-screen",
    "promote-screen",
    "delete-screen",
    "add",
    "delete",
    "note",
    "undo",
    "redo",
    "load",
    "zone",
    "build",
    "todo",
    "work-order",
    "confirm",
    "revert-path",
];

struct Args {
    pos: Vec<String>,
    opt: BTreeMap<String, String>,
}

fn args() -> Args {
    let mut a = Args {
        pos: vec![],
        opt: BTreeMap::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.strip_prefix("--") {
            Some(k @ ("json" | "everywhere" | "before" | "inside" | "help" | "same" | "page")) => {
                a.opt.insert(k.into(), String::new());
            }
            Some(k) => {
                a.opt.insert(k.into(), it.next().unwrap_or_default());
            }
            None => a.pos.push(x),
        }
    }
    a
}

fn num<T: std::str::FromStr>(a: &Args, k: &str) -> Result<Option<T>> {
    a.opt
        .get(k)
        .map(|v| {
            v.parse()
                .map_err(|_| StudioError(format!("--{k} needs a number, not “{v}”")))
        })
        .transpose()
}

fn pair(a: &Args, k: &str) -> Result<Option<(f32, f32)>> {
    a.opt
        .get(k)
        .map(|v| {
            v.split_once(',')
                .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
                .ok_or_else(|| StudioError(format!("--{k} needs two numbers such as 40,12")))
        })
        .transpose()
}

fn show<T: serde::Serialize>(json: bool, v: &T, plain: impl Fn(&T)) {
    if json {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    } else {
        plain(v);
    }
}

fn run(opened: &mut Option<Project>) -> Result<()> {
    let a = args();
    let json = a.opt.contains_key("json");
    let Some(cmd) = a.pos.first().filter(|_| !a.opt.contains_key("help")) else {
        println!("{HELP}");
        return Ok(());
    };
    // Who is asking is settled before anything is read or written.
    let who = who::command_line(
        a.opt.get("person").map(String::as_str),
        a.opt.get("agent").map(String::as_str),
        &who::environment,
        who::terminal(),
    )?;
    if matches!(cmd.as_str(), "look-again" | "change-reason") && a.opt.contains_key("same") {
        // Exit 2; nothing has been opened yet.
        eprintln!("`{cmd}` does not take --same: that option belongs to confirm-reason.");
        std::process::exit(2);
    }
    let dir = a
        .opt
        .get("project")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("STUDIO_PROJECT").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let arg = |n: usize, what: &str| -> Result<&str> {
        a.pos
            .get(n)
            .map(String::as_str)
            .ok_or_else(|| StudioError(format!("`{cmd}` needs {what}. See mr-studio --help.")))
    };
    // `open` names the source repository, not a project: it is read at its
    // HEAD commit and needs no base of its own.
    if cmd == "open" {
        let (p, said) = projects::open_or_make(&dir, arg(1, "a project name")?)?;
        if let Some(s) = said {
            eprintln!("{s}");
        }
        println!("{}", p.root().display());
        return Ok(());
    }
    let mut p = Project::open(&dir)?.by(who);
    if let Some(reason) = a.opt.get("override") {
        p = p.with_override(reason.clone(), Via::Cli);
    }
    *opened = Some(p.clone());
    if p.look_only() && OLD_REFUSES.contains(&cmd.as_str()) {
        return err(OLD_SOURCE);
    }
    if !STILL_WORK.contains(&cmd.as_str()) {
        p.classified()?;
    }
    let all = a.opt.contains_key("everywhere");
    // Commands that can change program source keep the same (reentrant)
    // journal turn from the edit through the check and any take-back.
    let _turn = matches!(
        cmd.as_str(),
        "text"
            | "promote-screen"
            | "rename-screen"
            | "delete-screen"
            | "redo"
            | "load"
            | "revert-path"
            | "variant-screens"
    )
    .then(|| journal::lock(&p))
    .transpose()?;
    let done = |mut o: ops::Outcome| -> Result<()> {
        // Text in the program: the same check the window's rebuild makes.
        if o.rebuild
            && let Err(e) = rust_check(&p)
        {
            if !o.stays {
                ops::take_back(&p)?;
                // Without the edit it fails all the same: the edit is not why.
                let edit = e.1 && rust_check(&p).is_ok();
                return err(if edit {
                    format!(
                        "That text would stop the app from building, so it was taken back. ({})",
                        e.0
                    )
                } else {
                    format!(
                        "{}. Studio could not check the edit, so it was taken back. ({})",
                        check::NOT_THE_EDIT,
                        e.0
                    )
                });
            }
            let more = hand::does_not_compile(&p);
            o.warning = Some(match o.warning.take() {
                Some(w) if w != more => format!("{w}\n  Note: {more}"),
                _ => more,
            });
        }
        #[derive(serde::Serialize)]
        struct Said {
            #[serde(flatten)]
            o: ops::Outcome,
            #[serde(skip_serializing_if = "Option::is_none")]
            by: Option<reasons::By>,
        }
        let by = (!o.overrides.is_empty()).then(|| reasons::by(p.who()));
        show(json, &Said { o, by }, |s| {
            let o = &s.o;
            println!("{}", o.message);
            if let Some(a) = &o.address {
                println!("  at {a}");
            }
            for f in o.told() {
                println!("  FLAG: {}", f.replace('\n', "\n    "));
            }
            if let Some(w) = &o.warning {
                println!("  Note: {w}");
            }
            for f in &o.overrides {
                println!("{}", f.line());
            }
            if !o.overrides.is_empty() {
                println!("{}", reasons::written_by(p.who()));
            }
            if let Some(l) = o.last {
                println!("{l}");
            }
        });
        Ok(())
    };
    match cmd.as_str() {
        "screens" => show(json, &screens::list(&p, &Tree::load(&p)?)?, |v| {
            for s in v {
                let empty = if s.empty {
                    "  (nothing to show in Studio)"
                } else {
                    ""
                };
                println!(
                    "{:34} {:7} {:60} {}{empty}",
                    s.id, s.kind, s.title, s.address
                );
            }
        }),
        "reach" => {
            let mut v = reach::reach(&p, &Tree::load(&p)?)?;
            if let Some(s) = a.pos.get(1) {
                v.retain(|r| r.id == *s);
            }
            show(json, &v, |v| {
                for r in v {
                    println!("{} ({})", r.title, r.id);
                    if r.ways.is_empty() {
                        match &r.instead {
                            Some(i) => println!("    no way in: {i}"),
                            None => println!("    no way in"),
                        }
                    }
                    for w in &r.ways {
                        println!("    {}: {} [{}]", w.on, w.control, w.how);
                    }
                }
            });
        }
        "elements" => {
            let t = Tree::load(&p)?;
            let what = arg(1, "a file or a screen")?;
            let at = screens::list(&p, &t)?
                .into_iter()
                .find(|s| s.id == what)
                .map(|s| s.address);
            let start: Vec<usize> = match at {
                Some(a) => {
                    let e = t.find(&a)?;
                    vec![t.comp_of(e).map_or(e, |c| t.comps[c].root)]
                }
                None if what.contains('#') => vec![t.find(what)?],
                None => t
                    .comps
                    .iter()
                    .filter(|c| c.file == what)
                    .map(|c| c.root)
                    .collect(),
            };
            if start.is_empty() {
                return err(format!("There is no screen or file “{what}”."));
            }
            for e in start {
                let mut todo = vec![(e, 0)];
                while let Some((e, d)) = todo.pop() {
                    let hid = if ops::is_hidden(&t, e) {
                        "  (hidden)"
                    } else {
                        ""
                    };
                    println!(
                        "{}{}  {}{hid}",
                        "  ".repeat(d),
                        t.address(e),
                        ops::title(&t, e)
                    );
                    todo.extend(t.elems[e].children.iter().rev().map(|&c| (c, d + 1)));
                }
            }
        }
        "inspect" => {
            let t = Tree::load(&p)?;
            let ix = rust_text::RustIndex::load(&p)?;
            let shown: Vec<Shown> = (a.opt.get("shown").iter())
                .map(|s| s.as_str().into())
                .collect();
            let i = ops::inspect(&p, &t, &ix, arg(1, "an address")?, &shown)?;
            println!("{}", serde_json::to_string_pretty(&i).unwrap_or_default());
        }
        "find" => {
            let v = ops::find_words(
                &Tree::load(&p)?,
                &rust_text::RustIndex::load(&p)?,
                arg(1, "the words to find")?,
            );
            show(json, &v, |v| {
                for i in v {
                    println!("{}\n    {}\n    {}", i.words, i.place, i.id);
                    for s in &i.same {
                        println!("    also: {} {}", s.place, s.id);
                    }
                }
            });
        }
        "places" => {
            let t = Tree::load(&p)?;
            let ix = rust_text::RustIndex::load(&p)?;
            for (screen, texts) in walked(arg(1, "a WALK.json")?)? {
                for s in texts {
                    let found = match ops::place_of(&t, &ix, &s) {
                        None => "not found".into(),
                        Some(i) if i.unsure => format!("{} places", i.same.len()),
                        Some(i) => i.place,
                    };
                    println!("{screen}\t{}\t{found}", s.text.replace('\n', " "));
                }
            }
        }
        "warnings" => {
            let t = Tree::load(&p)?;
            // What scripts/studio-walk.py saw: the words of each screen.
            if let Some(f) = a.pos.get(1) {
                let walk = walked(f)?;
                for (screen, texts) in walk {
                    for s in texts {
                        let why = flags::seen(&t, &s);
                        let mark = if why.is_some() { "warning" } else { "-" };
                        let why = why.unwrap_or_default();
                        println!("{screen}\t{mark}\t{}\t{why}", s.text.replace('\n', " "));
                    }
                }
                return Ok(());
            }
            for e in (0..t.elems.len()).filter(|&e| !t.comps[t.elems[e].comp].is_global) {
                if let Some(why) = flags::warning(&t, e, &[]) {
                    println!("{}\n    {}: {why}", t.address(e), ops::title(&t, e));
                }
            }
        }
        "hidden" => show(json, &ops::hidden_in(&p, &Tree::load(&p)?), |v| {
            for h in v {
                println!("{}  {}", h.address, h.title);
            }
        }),
        "flags" => show(json, &ops::flags(&p), |v| {
            for f in v {
                println!("{}\n    {}", f.text.replace('\n', "\n    "), f.address);
            }
        }),
        "notes" => show(json, &ops::notes(&p), |v| {
            for f in v {
                println!("{}\n    {}", f.text, f.address);
            }
        }),
        "edits" => show(json, &ops::edits(&p), |v| {
            for f in v {
                println!("{}", f.label);
            }
        }),
        "art" => {
            let mut v = art::library(&art::library_dir(&p))?;
            if let Some(g) = a.pos.get(1) {
                v.retain(|x| x.group.eq_ignore_ascii_case(g));
            }
            show(json, &v, |v| {
                for x in v {
                    println!("{:34} {:7} {:26} {}", x.id, x.kind, x.group, x.name);
                }
            });
        }
        "hide" => done(ops::hide(&p, arg(1, "an address")?)?)?,
        "show" => done(ops::show(&p, arg(1, "an address")?)?)?,
        "text" => done(ops::set_text(
            &p,
            arg(1, "the id of a text")?,
            arg(2, "the new words")?,
            all,
        )?)?,
        "placeholder" => done(ops::add_placeholder(
            &p,
            arg(1, "an address")?,
            arg(2, "the words")?,
            all,
        )?)?,
        "style" => done(ops::set_style(
            &p,
            arg(1, "an address")?,
            &ops::NewStyle {
                size: num(&a, "size")?,
                weight: num(&a, "weight")?,
                color: a.opt.get("color").cloned(),
                align: a.opt.get("align").cloned(),
            },
            all,
        )?)?,
        "move" => {
            let later = match arg(2, "`up` or `down`")? {
                "down" | "right" | "later" => true,
                "up" | "left" | "earlier" => false,
                x => return err(format!("`move` goes up or down, not “{x}”.")),
            };
            done(ops::reorder(&p, arg(1, "an address")?, later, &[])?)?;
        }
        "art-in" => done(ops::insert_art(
            &p,
            arg(1, "an address")?,
            arg(2, "a piece of art")?,
            ops::Spot {
                before: a.opt.contains_key("before"),
                at: pair(&a, "at")?,
                width: num(&a, "width")?,
            },
        )?)?,
        "art-replace" => done(ops::replace_art(
            &p,
            arg(1, "an address")?,
            arg(2, "a piece of art")?,
        )?)?,
        "background" => done(ops::set_background(
            &p,
            arg(1, "an address")?,
            arg(2, "a piece of art")?,
        )?)?,
        "art-out" => done(ops::remove_art(&p, arg(1, "an address")?)?)?,
        "art-set" => done(ops::edit_art(
            &p,
            arg(1, "an address")?,
            &ops::NewArt {
                width: num(&a, "width")?,
                align: a.opt.get("align").cloned(),
                color: a.opt.get("color").cloned(),
                by: pair(&a, "by")?,
            },
        )?)?,
        "may" => {
            let other = || {
                StudioError(format!(
                    "`may` answers for text, hide, style and wire. See: {} --help",
                    p.command()
                ))
            };
            let answer = match a.pos.get(1).map(String::as_str) {
                Some("text") => may::text(&p, arg(2, "a text")?, all),
                Some("hide") => may::hide(&p, arg(2, "an address")?, &[], &[]),
                Some("style") => may::style(&p, arg(2, "an address")?, all, &[], &[]),
                Some("wire") => may::wire(&p, arg(2, "a button")?, arg(3, "a screen")?),
                _ => return Err(other()),
            };
            show(json, &answer, |v| {
                println!("{}", v.text);
                if v.answer == "free" {
                    println!("{}", may::LOOKS_TOO);
                }
            });
            std::process::exit(answer.code().into());
        }
        "wire" => done(ops::wire(&p, arg(1, "a button")?, arg(2, "a screen")?)?)?,
        "variant-screens" => done(studio_engine::variants::install(&p)?)?,
        "new-screen" => {
            let start = match a.opt.get("from") {
                Some(t) => yours::start_named(t)?,
                None => yours::Start::Blank,
            };
            done(yours::new_screen_from(&p, &a.pos[1..].join(" "), start)?)?
        }
        "copy-screen" => {
            let from = arg(1, "a screen")?;
            let t = studio_engine::slint_tree::Tree::load(&p)?;
            let all = studio_engine::screens::list(&p, &t)?;
            let screen = all
                .iter()
                .find(|s| s.id == from)
                .or_else(|| all.iter().find(|s| s.route == from && s.kind == "main"));
            let name = match a.pos[2..].join(" ") {
                n if n.trim().is_empty() => {
                    let title = screen.map_or_else(|| from.to_owned(), |s| s.title.clone());
                    studio_engine::copy::copy_name(&p, &title)
                }
                n => n,
            };
            // The copy follows what the app shows, as the window's does.
            let seen = screen.map(|s| studio_engine::shots::seen(&p, s));
            let why = seen.as_ref().and_then(|s| s.as_ref().err()).cloned();
            let seen = seen.and_then(std::result::Result::ok);
            let mut o = studio_engine::copy::copy_screen(&p, from, &name, seen.as_ref())?;
            let not = studio_engine::copy::not_as_shown(&p, o.address.as_deref());
            // Said whenever there is a reason: a copy made without the app can
            // be empty, with no part that differs.
            let ask = why
                .map(|why| format!("Studio could not ask the app what this screen shows ({why})."));
            let differs = (!not.is_empty()).then(|| {
                format!(
                    "Not as the wallet shows it (a work order names these too): {}.",
                    not.join("; ")
                )
            });
            let said = [ask, differs].into_iter().flatten().collect::<Vec<_>>();
            if !said.is_empty() {
                let said = said.join(" ");
                o.warning = Some(match o.warning.take() {
                    Some(w) => format!("{w} {said}"),
                    None => said,
                });
            }
            done(o)?
        }
        "rename-screen" => done(yours::rename_screen(
            &p,
            arg(1, "a screen")?,
            &a.pos[2..].join(" "),
        )?)?,
        "promote-screen" => done(yours::promote_screen(&p, arg(1, "a screen")?)?)?,
        "delete-screen" => done(yours::delete_screen(&p, arg(1, "a screen")?)?)?,
        "pieces" => show(json, &yours::PIECES.to_vec(), |v| {
            let mut group = "";
            for x in v {
                if x.group != group {
                    group = x.group;
                    println!("{group}");
                }
                println!("  {:14} {:14} {}", x.id, x.name, x.about);
            }
        }),
        "add" => {
            let place = if a.opt.contains_key("before") {
                yours::Place::Before
            } else if a.opt.contains_key("inside") {
                yours::Place::Inside
            } else {
                yours::Place::After
            };
            done(yours::add_piece(
                &p,
                arg(1, "an address")?,
                arg(2, "a piece")?,
                place,
            )?)?
        }
        "delete" => done(yours::delete_part(&p, arg(1, "an address")?)?)?,
        "note" => done(ops::note(
            &p,
            arg(1, "an address")?,
            a.pos.get(2).map_or("", String::as_str),
        )?)?,
        // A step taken back stays so: to undo again would take the one before.
        "undo" => {
            let o = ops::undo(&p)?;
            done(ops::Outcome { stays: true, ..o })?;
        }
        "redo" => done(ops::redo(&p)?)?,
        "history" => show(json, &journal::entries(&p), |v| {
            for e in v {
                println!("{}{}", if e.undone { "(undone) " } else { "" }, e.label);
            }
        }),
        "save" => done(versions::save(&p, arg(1, "a name")?)?)?,
        "versions" => show(json, &versions::list(&p)?, |v| {
            for x in v {
                let now = if x.current { "  (as it is now)" } else { "" };
                println!("{:30} {}{now}", x.name, x.when);
            }
        }),
        "load" => done(versions::load(&p, arg(1, "a version")?)?)?,
        "compare" => {
            let c = versions::compare(&p, arg(1, "a version")?, a.pos.get(2).map(String::as_str))?;
            show(json, &c, |c| {
                for e in &c.only_first {
                    println!("only in the first:  {e}");
                }
                for e in &c.only_second {
                    println!("only in the second: {e}");
                }
                println!("{}", c.diff);
            });
        }
        "build" => {
            let b = build::build(&p, arg(1, "a version")?, &mut |s| eprintln!("{s}"))?;
            println!("{}", b.program.display());
            println!("Start it with {}", b.dir.join("run.sh").display());
        }
        "check" => {
            check::check_ui(&p, &BTreeMap::new())?;
            println!("It compiles.");
        }
        "tested" => println!("{}", export::build_line(&p).1),
        "hand-over" => {
            let x = handover::make(
                &p,
                &a.pos[1..].join(" "),
                &mut |s| shots::take(&p, s),
                &mut |t| eprintln!("{t}"),
            )?;
            let said = serde_json::json!({"written": x.dir, "missing": x.missing});
            show(json, &said, |_| {
                println!("{}", x.done());
                for m in &x.missing {
                    println!("  No picture: {m}");
                }
            });
        }
        "todo" => {
            let x = export::todo(&p, &a.pos[1..].join(" "), &mut |s| shots::take(&p, s))?;
            exported(&x);
            println!("{}", handover::one_part(&p));
        }
        "work-order" => {
            let screen = arg(1, "a screen")?;
            let x = export::work_order(&p, screen, &a.pos[2..].join(" "), &mut |s| {
                shots::take(&p, s)
            })?;
            exported(&x);
            println!("{}", handover::one_part(&p));
        }
        "zone" => {
            arg(1, "a path")?;
            for line in zones::lines(p.manifest(), &a.pos[1..])? {
                println!("{line}");
            }
        }
        "confirm" => done(hand::confirm(&p, arg(1, "a path")?)?)?,
        "revert-path" => done(hand::revert_path(&p, arg(1, "a path")?)?)?,
        "overrides" => {
            overrides::readable(&p)?;
            show(json, &overrides::records(&p), |v| {
                if v.is_empty() {
                    println!("None.");
                }
                for line in reasons::override_lines(v) {
                    println!("{line}");
                }
            });
        }
        "changed" if a.opt.contains_key("page") => {
            let w = page::write(&p, &mut |_| {})?;
            let missing: Vec<_> = (w.missing.iter())
                .map(|(screen, why)| serde_json::json!({"screen": screen, "why": why}))
                .collect();
            let said = serde_json::json!({"written": w.path, "missing": missing});
            show(json, &said, |_| {
                println!("Written: {}", w.path.display());
                for (screen, why) in &w.missing {
                    println!("  No picture: {screen}: {why}");
                }
            });
        }
        "changed" if json => show(json, &page::changed(&p)?, |_| {}),
        "changed" => print!("{}", page::text(&p)?),
        "reasons" => {
            let l = reasons::list(&p, a.pos.get(1).map_or("all", String::as_str))?;
            show(json, &l.rows, |_| println!("{}", l.text()));
        }
        "confirm-reason" => {
            let id = arg(1, "a reason's ID")?;
            let same = a.opt.contains_key("same");
            say(json, reasons::confirm(&p, id, same, Via::Cli)?);
        }
        "look-again" => {
            let id = arg(1, "a reason's ID")?;
            say(json, reasons::look_again(&p, id, Via::Cli)?);
        }
        "change-reason" => {
            let id = arg(1, "a reason's ID")?;
            let why = a.opt.get("override").map_or("", String::as_str);
            say(json, reasons::change(&p, id, why, Via::Cli)?);
        }
        "wish" => {
            let target = arg(1, "an address or a screen")?;
            arg(2, "the words")?;
            // Also without quotes: no word is dropped.
            let words = a.pos[2..].join(" ");
            done(wishes::ask(&p, target, None, &words, Via::Cli)?)?;
        }
        "wish-change" => {
            let id = arg(1, "a wish's ID")?;
            arg(2, "the words")?;
            let words = a.pos[2..].join(" ");
            let did = wishes::Did::Changed;
            done(wishes::mark(&p, id, did, Some(&words), Via::Cli)?)?;
        }
        "wish-done" | "wish-withdraw" | "wish-open" => {
            let did = match cmd.as_str() {
                "wish-done" => wishes::Did::Done,
                "wish-withdraw" => wishes::Did::Withdrawn,
                _ => wishes::Did::Opened,
            };
            let id = arg(1, "a wish's ID")?;
            done(wishes::mark(&p, id, did, None, Via::Cli)?)?;
        }
        "wishes" => show(json, &wishes::list(&p)?, |v| {
            if v.is_empty() {
                println!("None.");
            }
            for row in v {
                println!("{}", row.line());
            }
        }),
        x => return err(format!("There is no command `{x}`. See mr-studio --help.")),
    }
    Ok(())
}

/// The lines a change of a reason says; with `--json` in the form of the other
/// edits' outcomes.
fn say(json: bool, lines: Vec<String>) {
    let o = ops::Outcome {
        message: lines.join("\n"),
        ..Default::default()
    };
    show(json, &o, |o| println!("{}", o.message));
}

/// What an export wrote.
fn exported(x: &export::Exported) {
    println!("{}", x.first);
    println!("Written: {}", x.markdown.display());
    println!("Pictures: {}", x.dir.join("pictures").display());
    for m in &x.missing {
        println!("  No picture: {m}");
    }
}

/// Does the program still compile with its new text? If not: what cargo said
/// first, and whether it is about the project's own source.
fn rust_check(p: &Project) -> std::result::Result<(), (String, bool)> {
    if std::env::var_os("STUDIO_NO_RUST_CHECK").is_some() {
        return Ok(());
    }
    let check = &p.manifest().commands.check;
    let o = std::process::Command::new(check.first().map_or("", String::as_str))
        .current_dir(p.root())
        .args(check.iter().skip(1))
        .env("CARGO_TARGET_DIR", projects::run_dir(p).join("check"))
        .env_remove("SLINT_LIVE_PREVIEW")
        .output()
        .map_err(|e| (format!("cargo could not be started: {e}"), false))?;
    if o.status.success() {
        return Ok(());
    }
    let e = String::from_utf8_lossy(&o.stderr);
    let first = e.lines().find(|l| l.starts_with("error"));
    Err((
        first.unwrap_or("").to_owned(),
        check::failed_in_source(p, &e),
    ))
}

/// What scripts/studio-walk.py saw on each screen.
fn walked(file: &str) -> Result<BTreeMap<String, Vec<Shown>>> {
    std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        .map_err(|e| StudioError(format!("{file}: {e}")))
}

fn main() -> std::process::ExitCode {
    let mut opened = None;
    match run(&mut opened) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        // A refusal for where the edit is, said like any other answer.
        Err(e) => match opened.and_then(|p| p.refusal()) {
            Some(code) => {
                println!("{e}");
                std::process::ExitCode::from(code)
            }
            None => {
                eprintln!("{e}");
                std::process::ExitCode::from(1)
            }
        },
    }
}
