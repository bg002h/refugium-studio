//! Rows of the window: the real window on a fresh project, a stand-in for the
//! app, and the engine as it is. One process each (`cargo nextest`): the
//! window's backend is set once in a process.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

#[path = "../../engine/tests/common/mod.rs"]
mod common;
#[path = "rows/walk.rs"]
mod walk;

/// A stand-in for the app: it is ready, shows what it is sent to, loads what
/// changed, and writes down every command.
fn app_stub(p: &Project) -> PathBuf {
    let dir = projects::run_dir(p);
    std::fs::create_dir_all(&dir).unwrap();
    let prog = dir.join("mr-studio-app");
    let said = dir.join("said.log");
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = --drawn ]; then exec sh '{draws}'; fi
echo '{{"ev":"ready"}}'
while read -r l; do
  echo "$l" >> '{said}'
  case $l in
  *'"cmd":"go"'*)
    id=${{l#*\"id\":\"}}
    r=${{l#*\"route\":\"}}
    echo "{{\"ev\":\"shown\",\"id\":\"${{id%%\"*}}\",\"route\":\"${{r%%\"*}}\"}}"
    ;;
  *'"cmd":"changed"'*) echo '{{"ev":"reloaded","new":true}}' ;;
  *'"cmd":"quit"'*) exit 0 ;;
  esac
done
"#,
        said = said.display(),
        draws = dir.join("draw.sh").display()
    );
    draw_stub(&dir);
    std::fs::write(&prog, script).unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    prog
}

fn stub_build(p: &Project) -> Result<PathBuf, String> {
    Ok(app_stub(p))
}

/// Run `f` on the window's state.
fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    with(f).expect("the window is there and free")
}

/// Let the window run until `done`, or fail after a while.
fn until(what: &str, done: impl Fn(&mut Ui) -> bool + 'static) {
    let timer = slint::Timer::default();
    let met = std::rc::Rc::new(std::cell::Cell::new(false));
    let said = met.clone();
    let start = Instant::now();
    let mut over = false;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(20),
        move || {
            // One quit: a second would end the next loop before its time.
            if over {
                return;
            }
            said.set(with(|u| done(u)).unwrap_or(false));
            if said.get() || start.elapsed() > Duration::from_secs(90) {
                over = true;
                let _ = slint::quit_event_loop();
            }
        },
    );
    slint::run_event_loop_until_quit().unwrap();
    assert!(
        met.get(),
        "not met: {what} (status: {})",
        ui(|u| u.g().get_status().to_string())
    );
}

/// Nothing is being done and the lists are read.
fn settle() {
    // Two jobs on, the worker and then the window have done all before them.
    let done = std::rc::Rc::new(std::cell::Cell::new(0));
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for _ in 0..2 {
        let f = flag.clone();
        ui(|u| {
            u.job(move |_, _| {
                Box::new(move |_| {
                    f.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                })
            })
        });
        let f = flag.clone();
        let want = done.get() + 1;
        until("the jobs ran", move |u| {
            !u.busy && f.load(std::sync::atomic::Ordering::SeqCst) >= want
        });
        done.set(want);
    }
}

/// The window's own timers and change handlers run for a moment.
fn pause() {
    let start = Instant::now();
    until("a moment", move |_| {
        start.elapsed() > Duration::from_millis(300)
    });
}

/// A window on `p`, with the app up and the lists read.
fn window(p: &Project) -> StudioWindow {
    window_said(p, None)
}

/// The same, with what happened as the project was opened.
fn window_said(p: &Project, said: Option<&str>) -> StudioWindow {
    // Once in a process: a row may open one window after another.
    static BACKEND: std::sync::Once = std::sync::Once::new();
    BACKEND.call_once(i_slint_backend_testing::init_integration_test_with_system_time);
    let p = p.clone().in_window();
    let win = StudioWindow::new().unwrap();
    open(&win, p, "rows", said);
    ui(|u| u.build = stub_build);
    win.show().unwrap();
    win.window().set_size(slint::LogicalSize::new(1240., 900.));
    until("the app is up", |u| {
        u.ready && !u.busy && !u.screens.is_empty()
    });
    settle();
    win
}

fn project(name: &str) -> Project {
    common::project(&format!("win-{name}"))
}

#[test]
fn window_opens_on_a_stand_in_app() {
    let p = project("opens");
    let _win = window(&p);
    assert!(ui(|u| u.screens.len()) > 10);
}

use i_slint_backend_testing::ElementHandle;

/// A project Studio can hand over: its own folder is out of sight of git, and
/// the wallet as it stands is the one it started from.
fn handable(name: &str) -> Project {
    let p = project(name);
    std::fs::write(p.path(".git/info/exclude"), "/studio/\n").unwrap();
    studio_engine::versions::mark_original(&p).unwrap();
    p
}

/// Send, in the UI folder.
const SEND: &str = "round/send.slint";

/// The elements that show `label`.
fn labelled(win: &StudioWindow, label: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_accessible_label(win, label).collect()
}

fn by_type(win: &StudioWindow, name: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_type_name(win, name).collect()
}

/// A part of the funds screen Send with words of its own, and those words.
fn send_part(p: &Project) -> (String, ops::TextItem) {
    let t = studio_engine::slint_tree::Tree::load(p).unwrap();
    let ix = studio_engine::rust_text::RustIndex::load(p).unwrap();
    (0..t.elems.len())
        .filter(|&e| t.elems[e].file == SEND)
        .find_map(|e| {
            let a = t.address(e);
            let i = ops::inspect(p, &t, &ix, &a, &[]).unwrap();
            i.texts
                .into_iter()
                .find(|x| {
                    !x.program
                        && !x.unsure
                        && x.values.is_empty()
                        && x.words.chars().count() > 7
                        && !studio_engine::flags::warns(&x.words)
                })
                .map(|x| (a, x))
        })
        .unwrap()
}

/// Select the part at `a` and let it be read.
fn select(a: &str) {
    ui(|u| u.part(Some(a.to_owned())));
    settle();
}

#[test]
fn open_message_shows_in_status() {
    let p = project("said");
    let said = "The project now holds the newer source (abc1234). What you had is saved as the version “Before 2027-01-01”, and you can load it again under Versions.";
    let win = window(&p);
    // At the narrowest width the window has, it takes more than one line.
    win.window().set_size(slint::LogicalSize::new(820., 900.));
    ui(|u| u.opened(said));
    settle();
    assert_eq!(ui(|u| u.g().get_news().to_string()), said);
    let shown = labelled(&win, said);
    assert_eq!(shown.len(), 1, "the sentence is on the window");
    assert!(shown[0].size().height > 30., "not wrapped");
    // It stays until the next action.
    ui(|u| u.event(&json!({"ev": "click", "pick": 0, "chain": []})));
    assert_eq!(ui(|u| u.g().get_news().to_string()), "");
}

#[test]
fn opening_shows_what_happened_to_the_project() {
    let p = project("opening");
    // A newer source that stayed out: said from the start, and as a refusal.
    let said = "The project stays on the source it was made from. The newer source (abc1234) was not taken up: a test.";
    assert_eq!(projects::newer_source(said), Some(true));
    let _win = window_said(&p, Some(said));
    assert_eq!(ui(|u| u.g().get_news().to_string()), said);
    assert!(ui(|u| u.g().get_news_bad()), "not marked as a refusal");
}

#[test]
fn cancel_restores_words_box() {
    let p = project("cancel");
    let (a, item) = send_part(&p);
    let win = window(&p);
    select(&a);
    let words = |win: &StudioWindow| -> Vec<String> {
        by_type(win, "TextEdit")
            .iter()
            .filter_map(|e| e.accessible_value().map(|v| v.to_string()))
            .collect()
    };
    assert!(words(&win).contains(&item.words), "{:?}", words(&win));
    let typed = "Words typed and then not kept.";
    by_type(&win, "TextEdit")
        .iter()
        .find(|e| e.accessible_value().is_some_and(|v| v == item.words))
        .unwrap()
        .set_accessible_value(typed);
    assert!(words(&win).contains(&typed.to_owned()));
    ui(|u| {
        u.g()
            .invoke_set_text((&item.id).into(), typed.into(), false)
    });
    until("asked", |u| u.g().get_asking() && !u.busy);
    ui(|u| u.ask_cancelled());
    settle();
    let now = words(&win);
    assert!(
        now.contains(&item.words) && !now.contains(&typed.to_owned()),
        "{now:?}"
    );
}

#[test]
fn dialog_holds_whole_new_words() {
    let p = project("dialog");
    let (a, item) = send_part(&p);
    let win = window(&p);
    win.window().set_size(slint::LogicalSize::new(900., 520.));
    select(&a);
    let new = "New words that go on for a long while. ".repeat(200);
    let new = new.trim_end();
    ui(|u| u.g().invoke_set_text((&item.id).into(), new.into(), false));
    answer_who(&win);
    until("asked", |u| u.g().get_asking() && !u.busy);
    let text = ui(|u| u.g().get_ask_text().to_string());
    assert!(
        text.starts_with(&format!("This changes “{}” to “{new}”.", item.words)),
        "{text}"
    );
    // The buttons stay on the window: the words scroll.
    for b in ["Make it anyway", "Cancel"] {
        let found = labelled(&win, b);
        let e = found.first().unwrap_or_else(|| panic!("no {b}"));
        let bottom = e.absolute_position().y + e.size().height;
        assert!(bottom <= 520., "{b} is off the window: {bottom}");
    }
}

#[test]
fn long_edit_reports_elapsed_until_the_result() {
    let p = project("elapsed");
    let _win = window(&p);
    ui(|u| {
        u.edit(|_| Err(studio_engine::StudioError("Stopped here.".into())));
        std::thread::sleep(std::time::Duration::from_millis(1050));
        u.poll();
        assert!(
            u.g().get_status().contains("1 second"),
            "{}",
            u.g().get_status()
        );
    });
    settle();
    ui(|u| {
        u.poll();
        assert_eq!(u.g().get_status().as_str(), "Stopped here.");
    });
}

#[test]
fn empty_change_and_ask_explain_the_next_step() {
    use studio_engine::who::{How, Who};
    let p = project("empty-change").by(Who::agent("Writer".into(), How::Said));
    let _win = window(&p);
    ui(|u| u.change_wish(true, "w-1".into()));
    settle();
    ui(|u| {
        assert!(
            u.g().get_status().contains("Type the new request"),
            "{}",
            u.g().get_status()
        );
        u.ask_wish(true);
    });
    settle();
    ui(|u| {
        assert!(
            u.g().get_status().contains("say what you want first"),
            "{}",
            u.g().get_status()
        )
    });
}

#[test]
fn review_says_working() {
    let p = project("working");
    let win = window(&p);
    ui(|u| {
        u.g().set_tab(3);
        u.review();
    });
    assert!(!labelled(&win, "Working...").is_empty(), "no sign");
    settle();
    assert!(labelled(&win, "Working...").is_empty(), "the sign stays");
}

#[test]
fn review_refreshes_after_keep() {
    let p = project("keep");
    let (_, item) = send_part(&p);
    let file = p.ui(SEND);
    let path = file.strip_prefix(p.root()).unwrap().display().to_string();
    let was = std::fs::read_to_string(&file).unwrap();
    let now = was.replacen(&item.words, "Changed by hand here.", 1);
    assert_ne!(was, now);
    let win = window(&p);
    std::fs::write(&file, now).unwrap();
    ui(|u| u.g().set_tab(3));
    ui(Ui::review);
    settle();
    let keep = |win: &StudioWindow| labelled(win, "Keep it").len();
    assert!(keep(&win) > 0, "nothing to keep");
    ui(|u| u.keep(path));
    until("asked", |u| u.g().get_asking() && !u.busy);
    answer_who(&win);
    ui(|u| {
        u.g().set_reason("a reason".into());
        u.ask_made();
    });
    // The list is as the line says at the moment the line says it.
    until("kept", |u| u.g().get_status().starts_with("Kept"));
    assert_eq!(keep(&win), 0, "the line stays");
}

#[test]
fn versions_list_refreshes_after_save() {
    let p = project("save");
    let win = window(&p);
    ui(|u| u.g().set_tab(4));
    settle();
    for name in ["first-try", "second-try"] {
        ui(|u| u.g().invoke_save_version(name.into()));
        until("saved", move |u| {
            !u.busy && u.g().get_status().contains(name)
        });
        // The list is read by the time the line says it is saved.
        assert!(
            !labelled(&win, &format!("{name}  (as it is now)")).is_empty(),
            "{name} is not in the list on the window (the list holds {})",
            ui(|u| u.g().get_versions().row_count())
        );
    }
}

#[test]
fn new_screen_is_shown() {
    let p = project("new");
    let win = window(&p);
    // The window is laid out, as it is once it has been drawn.
    assert!(!labelled(&win, "Start").is_empty());
    pause();
    ui(|u| u.g().invoke_new_screen("Zed page".into(), 0));
    settle();
    until("ready again", |u| u.ready && !u.busy && !u.starting);
    settle();
    assert_eq!(ui(|u| u.g().get_screen_title().to_string()), "Zed page");
    assert!(
        ui(|u| u.g().get_status().starts_with("Made the screen “Zed page”")),
        "{}",
        ui(|u| u.g().get_status().to_string())
    );
    let said = std::fs::read_to_string(projects::run_dir(&p).join("said.log")).unwrap();
    let last = said
        .lines()
        .rfind(|l| l.contains("\"cmd\":\"go\""))
        .unwrap();
    assert!(last.contains("your-zed-page"), "{last}");
    pause();
    in_sight(&win, "Zed page");
}

/// The row of `title` in the list of screens is within the list.
fn in_sight(win: &StudioWindow, title: &str) {
    let list = ElementHandle::find_by_element_id(win, "StudioWindow::list")
        .next()
        .expect("the list");
    let (top, height) = (list.absolute_position().y, list.size().height);
    let row = i_slint_backend_testing::ElementQuery::from_root(win)
        .match_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::ListItem)
        .find_all()
        .into_iter()
        .find(|e| e.accessible_label().is_some_and(|l| l == title))
        .unwrap_or_else(|| panic!("no row {title}"));
    let at = row.absolute_position().y;
    assert!(
        at >= top && at + row.size().height <= top + height,
        "“{title}” at {at}, the list from {top} to {}",
        top + height
    );
}

#[test]
fn clear_find_scrolls_to_selection() {
    let p = project("find");
    let win = window(&p);
    let (id, title) = ui(|u| {
        let s = &u.screens[u.screens.len() / 2];
        (s.id.clone(), s.title.clone())
    });
    // The window is laid out, as it is once it has been drawn.
    assert!(!labelled(&win, "Start").is_empty());
    pause();
    ui(|u| u.jump(&id));
    settle();
    pause();
    in_sight(&win, &title);
    // The end of a long list is looked for, then the box is emptied.
    let far = ui(|u| u.screens.last().unwrap().title.clone());
    for words in [far.as_str(), ""] {
        ui(|u| {
            u.g().set_search(words.into());
            u.g().invoke_searched(words.into());
        });
        settle();
        pause();
    }
    in_sight(&win, &title);
}

/// Return in the Width or the colour field of a picture does what "Change the
/// art" does.
#[test]
fn return_applies_a_width_and_a_colour() {
    let ui = include_str!("../ui/studio.slint");
    let does =
        "Studio.set-art(Studio.art-width, Studio.art-align, Studio.art-color, Studio.art-hex);";
    for field in ["text <=> Studio.art-width;", "text <=> Studio.art-hex;"] {
        let line = ui.lines().find(|l| l.contains(field)).unwrap();
        assert!(
            line.contains(&format!("accepted => {{ if (!Studio.busy) {{ {does} }} }}")),
            "{line}"
        );
    }
}

#[test]
fn colour_box_matches_part() {
    let p = project("colour");
    let (a, _) = send_part(&p);
    let win = window(&p);
    select(&a);
    assert!(ui(|u| u.g().get_has_style()));
    let boxes = by_type(&win, "LineEdit");
    assert!(!boxes.is_empty());
    for b in boxes {
        assert_ne!(
            b.accessible_placeholder_text().map(|s| s.to_string()),
            Some("#A8E0FF".to_owned()),
            "an example colour reads as the part's"
        );
    }
    let box_says = |win: &StudioWindow| -> Vec<String> {
        labelled(win, "Colour number")
            .iter()
            .filter_map(|e| e.accessible_value().map(|v| v.to_string()))
            .collect()
    };
    // A colour of the list, then one of a number: the box holds only the number.
    for (index, number) in [(1, ""), (0, "#123456")] {
        ui(|u| {
            let g = u.g();
            g.invoke_set_style(
                g.get_style_size(),
                g.get_style_weight(),
                index,
                number.into(),
                g.get_style_align(),
                false,
            );
        });
        until("made or asked", |u| !u.busy);
        if ui(|u| u.g().get_asking()) {
            if ui(|u| u.g().get_asking_who()) {
                answer_who(&win);
            }
            ui(|u| {
                u.g().set_reason("a reason".into());
                u.ask_made();
            });
        }
        settle();
        until("ready again", |u| u.ready && !u.busy && !u.starting);
        select(&a);
        assert_eq!(ui(|u| u.g().get_style_hex().to_string()), number);
        assert!(
            box_says(&win).contains(&number.to_owned()),
            "{:?}",
            box_says(&win)
        );
    }
}

#[test]
fn copy_names_what_is_not_as_shown_in_the_window() {
    let p = project("copy-unlike");
    studio_engine::copy::copy_screen(&p, "create-setup/own-step-3", "Three", None).unwrap();
    let win = window(&p);
    let id = ui(|u| {
        let s = u.screens.iter().find(|s| s.yours && s.title == "Three");
        s.expect("the copy").id.clone()
    });
    ui(|u| u.jump(&id));
    settle();
    // The card is under This screen.
    ui(|u| u.g().set_tab(2));
    pause();
    let shown = ui(|u| u.g().get_copy_unlike().to_string());
    let head = "Not copied as the wallet shows it (a work order names these too):\n• ";
    assert!(shown.starts_with(head), "{shown}");
    assert_eq!(labelled(&win, &shown).len(), 1, "it is not on the window");
}

/// A build that fails, once, while the holder's redo arrives from the command
/// line.
fn failing_build(p: &Project) -> Result<PathBuf, String> {
    let dir = projects::run_dir(p);
    let program = redo_build_log(p);
    if std::fs::remove_file(dir.join("redo-once")).is_ok() {
        ops::redo(p).map_err(|e| e.0)?;
        return Err("a build that fails".to_owned());
    }
    Ok(program)
}

#[test]
fn hidden_part_keeps_path() {
    let p = project("path");
    let (a, _) = send_part(&p);
    let _win = window(&p);
    let up = a.rsplit_once('.').map(|x| x.0.to_owned()).unwrap();
    // As the app says a click: the part and what is around it.
    ui(|u| {
        u.event(&json!({"ev": "click", "pick": 0, "chain": [
            {"address": a, "title": "“Words” (text)", "rect": [1]},
            {"address": up, "title": "column", "rect": [0]}]}))
    });
    settle();
    assert!(ui(|u| u.g().get_trail().row_count()) > 1);
    // Hidden, it is in no chain of the app's.
    ui(|u| u.event(&json!({"ev": "selected", "address": a, "chain": []})));
    settle();
    assert_eq!(ui(|u| u.selected.clone()), Some(a.clone()));
    assert!(
        ui(|u| u.g().get_trail().row_count()) > 1,
        "the path of names is gone"
    );
}

#[test]
fn showing_only_when_shown() {
    let p = project("showing");
    studio_engine::yours::new_screen(&p, "Zed page").unwrap();
    let win = window(&p);
    let (dialog, title) = ui(|u| {
        let s = u.screens.iter().find(|s| s.kind == "dialog").unwrap();
        (s.id.clone(), s.title.clone())
    });
    let yours = ui(|u| u.screens.iter().find(|s| s.yours).unwrap().route.clone());
    ui(|u| u.say("Before.", false));
    // The app says what it shows: the screen of yours is still up.
    ui(|u| u.event(&json!({"ev": "shown", "id": dialog, "route": yours})));
    let said = ui(|u| u.g().get_status().to_string());
    assert_eq!(
        said,
        format!("{title} cannot be shown from here: the app still shows Zed page.")
    );
    assert!(ui(|u| u.g().get_bad()));
    // It changed: said as before.
    ui(|u| u.event(&json!({"ev": "shown", "id": dialog, "route": "start"})));
    assert_eq!(
        ui(|u| u.g().get_status().to_string()),
        format!("Showing {title}.")
    );
    drop(win);
}

/// A stand-in build that writes down that it ran.
fn redo_build_log(p: &Project) -> PathBuf {
    let program = app_stub(p);
    let log = projects::run_dir(p).join("builds.log");
    let mut said = std::fs::read_to_string(&log).unwrap_or_default();
    said.push_str("built\n");
    std::fs::write(&log, said).unwrap();
    program
}

fn builds(p: &Project) -> usize {
    std::fs::read_to_string(projects::run_dir(p).join("builds.log"))
        .map_or(0, |s| s.lines().count())
}

/// Words of the program, changed from the command line: the app is built.
fn changed_program_words(p: &Project) {
    let t = studio_engine::slint_tree::Tree::load(p).unwrap();
    let ix = studio_engine::rust_text::RustIndex::load(p).unwrap();
    let asked = p
        .clone()
        .with_override("a row".into(), studio_engine::overrides::Via::Cli);
    let mut refused = vec![];
    let made = ops::find_words(&t, &ix, "the")
        .iter()
        .filter(|i| i.program && !i.unsure && i.values.is_empty() && i.id.contains(".rs:"))
        .take(12)
        .any(|i| {
            ops::set_text(&asked, &i.id, "Changed words stand here.", false)
                .map_err(|e| refused.push(e.0))
                .is_ok()
        });
    assert!(
        made,
        "no words of the program could be changed: {refused:?}"
    );
}

/// A build during which, once, the holder's redo arrives from the command line.
fn redo_build(p: &Project) -> Result<PathBuf, String> {
    let dir = projects::run_dir(p);
    let program = redo_build_log(p);
    if std::fs::remove_file(dir.join("redo-once")).is_ok() {
        ops::redo(p).map_err(|e| e.0)?;
    }
    Ok(program)
}

#[test]
fn window_shows_a_change_made_while_it_builds() {
    let p = project("midbuild");
    changed_program_words(&p);
    let win = window(&p);
    ui(|u| u.build = redo_build);
    // The folder beside the project outlives it.
    let _ = std::fs::remove_file(projects::run_dir(&p).join("builds.log"));
    std::fs::write(projects::run_dir(&p).join("redo-once"), "").unwrap();
    ops::undo(&p).unwrap();
    ui(Ui::poll);
    until("built", |u| u.ready && !u.busy);
    settle();
    assert_eq!(builds(&p), 1);
    // The window looks again, as it does twice a second.
    ui(Ui::poll);
    settle();
    until("built again", |u| u.ready && !u.busy);
    assert_eq!(builds(&p), 2, "the app is not built from the redone words");
    drop(win);
}

#[test]
fn a_failed_build_does_not_take_back_another_edit() {
    let p = project("takeback");
    // The window's edit, then one of the command line that is not there yet.
    changed_program_words(&p);
    changed_program_words(&p);
    ops::undo(&p).unwrap();
    let win = window(&p);
    ui(|u| u.build = failing_build);
    std::fs::write(projects::run_dir(&p).join("redo-once"), "").unwrap();
    // The build of the window's edit: the other one arrives, and it fails.
    ui(|u| u.rebuild(true));
    until("the build failed", |u| {
        !u.busy && u.g().get_status().contains("a build that fails")
    });
    settle();
    assert!(
        ops::redo(&p).is_err(),
        "the command line's edit was taken back"
    );
    drop(win);
}

#[test]
fn window_builds_a_change_made_while_a_build_fails() {
    let p = project("failbuild");
    changed_program_words(&p);
    let win = window(&p);
    ui(|u| u.build = failing_build);
    let again = |what: &str| {
        // The window looks again, as it does twice a second.
        ui(Ui::poll);
        until(what, |u| !u.busy);
        settle();
    };
    // With the old app up, and then with none.
    for app in [true, false] {
        let _ = std::fs::remove_file(projects::run_dir(&p).join("builds.log"));
        std::fs::write(projects::run_dir(&p).join("redo-once"), "").unwrap();
        ops::undo(&p).unwrap();
        if app {
            ui(Ui::poll);
        } else {
            ui(|u| {
                if let Some(mut a) = u.app.take() {
                    a.stop();
                }
                u.ready = false;
                u.rebuild(false);
            });
        }
        until("the build failed", |u| {
            !u.busy && u.g().get_status().contains("a build that fails")
        });
        settle();
        assert_eq!(builds(&p), 1, "app up: {app}");
        again("looked again");
        assert_eq!(
            builds(&p),
            2,
            "app up: {app}: the redone words are not built"
        );
        until("the app is up", |u| u.ready && !u.busy && !u.starting);
        settle();
    }
    drop(win);
}

/// The pill "Open to heir" in a cell of the Dashboard's grid.
const PILL: &str = "dashboard/grid.slint#GridCell/3.6.0";

/// Hiding a warning in the window asks for a reason and leaves the same record
/// as the command line, whatever colour the app draws its words in.
#[test]
fn hiding_a_warning_asks_for_the_reason() {
    let p = project("hide-warning");
    // As the app says a click on the pill: its text, and the uses around it.
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    let pill = t.elems[t
        .comp_of(t.find(PILL).unwrap())
        .map(|c| t.comps[c].root)
        .unwrap()]
    .comp;
    let text = (0..t.elems.len())
        .find(|&e| t.elems[e].comp == pill && studio_engine::flags::is_text(&t, e))
        .map(|e| t.address(e))
        .unwrap();
    let _win = window(&p);
    let was = std::fs::read(p.ui("dashboard/grid.slint")).unwrap();
    ui(|u| {
        u.event(&json!({"ev": "click", "pick": 0, "chain": [
            {"address": PILL, "title": "“Open to heir” (part)", "rect": [1]}],
            "texts": [{"text": "Open to heir", "at": [text, PILL], "amber": false}]}))
    });
    settle();
    ui(Ui::hide);
    answer_who(&_win);
    until("asked", |u| u.g().get_asking() && !u.busy);
    assert_eq!(std::fs::read(p.ui("dashboard/grid.slint")).unwrap(), was);
    ui(|u| u.g().set_reason("a test of the map".into()));
    ui(Ui::ask_made);
    settle();
    let by = |p: &Project| {
        let s = std::fs::read_to_string(p.path(".studio/overrides.json")).unwrap();
        let v: Vec<Value> = serde_json::from_str(&s).unwrap();
        v.into_iter()
            .map(|r| (r["path"].clone(), r["kind"].clone()))
            .collect::<Vec<_>>()
    };
    let window = by(&p);
    assert_eq!(window.len(), 1);
    assert_eq!(window[0].1, "warning-hidden");
    // The command line leaves the same.
    let q = project("hide-warning-cli");
    let r = q.clone().with_override(
        "a test of the map".into(),
        studio_engine::overrides::Via::Cli,
    );
    ops::hide(&r, PILL).unwrap();
    assert_eq!(by(&q), window);
}

/// Undo of a copy on show goes back to the screen it was made from.
#[test]
fn undo_of_a_copy_goes_back_to_its_screen() {
    let p = project("undo-copy");
    let _win = window(&p);
    ui(|u| u.jump("round-send"));
    settle();
    ui(|u| u.copy("round-send".into(), "Three".into(), None));
    until("the copy is on show", |u| {
        !u.busy && u.cur == "your-three" && u.screens.iter().any(|s| s.id == "your-three")
    });
    settle();
    ui(Ui::undo);
    until("back", |u| !u.busy && u.cur != "your-three");
    settle();
    assert_eq!(ui(|u| u.cur.clone()), "round-send");
    let said = std::fs::read_to_string(projects::run_dir(&p).join("said.log")).unwrap();
    let last = said.lines().rfind(|l| l.contains(r#""cmd":"go""#)).unwrap();
    assert!(last.contains(r#""id":"round-send""#), "{last}");
}

/// Words that live in the core say so before anything is typed.
#[test]
fn core_words_say_so_before_typing() {
    let p = project("core-words");
    let file = common::CORE_FILE;
    let words = "Fixture words of the core";
    let src = format!("pub const P0_FIXTURE: &str = \"{words}\";\n");
    std::fs::write(p.path(file), src).unwrap();
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    let e = (0..t.elems.len())
        .find(|&e| {
            let b = &t.elems[e].binds;
            b.iter()
                .any(|b| t.text(&t.elems[e].file, &b.value) == "NodeBridge.launch-error")
        })
        .unwrap();
    let a = t.address(e);
    let win = window(&p);
    let click = |text: &str| {
        let v = json!({"ev": "click", "pick": 0,
            "chain": [{"address": a, "title": "text", "rect": [1]}],
            "texts": [{"text": text, "at": [a], "amber": false}]});
        ui(|u| u.event(&v));
        settle();
        pause();
    };
    let say = "These words live in the wallet's core, and Studio never changes the core. Type the words you want: the button writes a core work order for the wallet team, and the app stays as it is.";
    click(words);
    assert_eq!(labelled(&win, say).len(), 1, "not said");
    assert_eq!(labelled(&win, "Write a core work order").len(), 1);
    assert!(labelled(&win, "Change the words").is_empty());
}

// ------------------------------------------------- who is working

const ASKS: &str = "Who is working here?";

/// The dialog shows.
fn asked_who(win: &StudioWindow) -> bool {
    labelled(win, ASKS).len() == 1
}

fn press(win: &StudioWindow, label: &str) {
    let b = labelled(win, label);
    assert_eq!(b.len(), 1, "no button {label}");
    b[0].invoke_accessible_default_action();
    settle();
}

fn can_press(win: &StudioWindow, label: &str) -> bool {
    let b = labelled(win, label);
    assert_eq!(b.len(), 1, "no button {label}");
    b[0].accessible_enabled() != Some(false)
}

fn name_box(win: &StudioWindow, text: &str) {
    by_type(win, "LineEdit")
        .iter()
        .find(|e| e.accessible_label().is_some_and(|l| l == "Your name"))
        .expect("the box for the name")
        .set_accessible_value(text);
    pause();
}

/// The question of 2.3 answered, for a test that gives a reason: as an agent,
/// so nothing is kept for the next start.
fn answer_who(win: &StudioWindow) {
    until("who is asked", |u| u.g().get_asking_who() && !u.busy);
    name_box(win, "Robo");
    press(win, "I am an agent");
}

/// A click on the pill, as the app says it, and then `Hide the warning`.
fn hide_the_pill(p: &Project) {
    let t = studio_engine::slint_tree::Tree::load(p).unwrap();
    let pill = t.elems[t
        .comp_of(t.find(PILL).unwrap())
        .map(|c| t.comps[c].root)
        .unwrap()]
    .comp;
    let text = (0..t.elems.len())
        .find(|&e| t.elems[e].comp == pill && studio_engine::flags::is_text(&t, e))
        .map(|e| t.address(e))
        .unwrap();
    ui(|u| {
        u.event(&json!({"ev": "click", "pick": 0, "chain": [
            {"address": PILL, "title": "“Open to heir” (part)", "rect": [1]}],
            "texts": [{"text": "Open to heir", "at": [text, PILL], "amber": false}]}))
    });
    settle();
    ui(Ui::hide);
    until("something is asked", |u| u.g().get_asking() && !u.busy);
}

fn records_file(p: &Project) -> Vec<Value> {
    std::fs::read_to_string(p.path(".studio/overrides.json"))
        .map_or_else(|_| vec![], |s| serde_json::from_str(&s).unwrap())
}

/// Who the newest record's first log entry says, and by which way.
fn gave(p: &Project) -> [String; 4] {
    let r = records_file(p).pop().expect("a record");
    ["kind", "name", "how", "via"].map(|k| r["log"][0][k].as_str().unwrap_or("").to_owned())
}

/// The reason typed and `Make it anyway` pressed.
fn give_a_reason() {
    ui(|u| u.g().set_reason("a test of who".into()));
    ui(Ui::ask_made);
    settle();
}

/// A window on `p` that keeps the person's name in `file`.
fn window_keeping(p: &Project, file: &Path) -> StudioWindow {
    let win = window(p);
    let file = file.to_owned();
    ui(move |u| u.person_file = file);
    win
}

#[test]
fn the_window_asks_once_who_is_there() {
    use studio_engine::who::{How, Kind};
    let words = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let env = |set: &'static [(&str, &str)]| {
        move |k: &str| set.iter().find(|s| s.0 == k).map(|s| s.1.to_owned())
    };
    // L-1: `--person` is for the command line; main exits 1 on an error.
    let e = at_start(&words(&["w", "--person", "Pat"]), &env(&[])).unwrap_err();
    assert_eq!(
        e.0,
        "Studio's window asks who you are. Start it again without --person."
    );
    // L-2: what makes an agent's window, and what does not.
    let start = |args: &[&str], set| {
        at_start(&words(args), &env(set))
            .unwrap()
            .map(|w| (w.kind, w.name, w.how))
    };
    let agent = |name: &str, how| Some((Kind::Agent, name.to_owned(), how));
    assert_eq!(
        start(&["w"], &[("STUDIO_HIDDEN", "1")]),
        agent("", How::HiddenDisplay)
    );
    assert_eq!(
        start(&["w"], &[("STUDIO_HIDDEN", "1"), ("CLAUDECODE", "1")]),
        agent("Claude Code", How::HiddenDisplay)
    );
    assert_eq!(
        start(&["w"], &[("STUDIO_AGENT", "Robo")]),
        agent("Robo", How::Environment)
    );
    assert_eq!(
        start(&["w", "--agent", "Bot"], &[("STUDIO_HIDDEN", "1")]),
        agent("Bot", How::Said)
    );
    assert_eq!(
        start(&["w"], &[("AI_AGENT", "Robo"), ("CLAUDECODE", "1")]),
        None
    );
    assert_eq!(
        start(&["w"], &[("STUDIO_AGENT", ""), ("STUDIO_HIDDEN", "")]),
        None
    );
    assert_eq!(
        at_start(&words(&["w", "--agent", "a@b"]), &env(&[]))
            .unwrap_err()
            .0,
        studio_engine::who::BAD_NAME
    );
    the_script_marks_its_windows(&project("who-script"));
    // L-3: the name kept by default is part of no project.
    let kept = studio_engine::who::person_file();
    assert_eq!(kept.parent(), Some(projects::projects_dir().as_path()));
    assert_eq!(kept.file_name().unwrap(), ".studio-person");

    // Nobody said: the question comes before the reason is asked.
    let p = project("who-pat");
    let file = projects::run_dir(&project("who-kept")).join("person");
    let _ = std::fs::remove_file(&file);
    let win = window_keeping(&p, &file);
    let grid = p.ui("dashboard/grid.slint");
    let was = std::fs::read(&grid).unwrap();
    hide_the_pill(&p);
    assert!(asked_who(&win), "no dialog T-1: the reason is taken");
    assert_eq!(labelled(&win, "Working here: not said yet").len(), 1);
    for t in [
        "Studio writes down who gives a reason, so that an agent's reasons can be looked at again. It asks once each time Studio is started.",
        "I am a person",
        "I am an agent",
        "Cancel",
        studio_engine::who::BAD_NAME,
    ] {
        assert_eq!(labelled(&win, t).len(), 1, "{t}");
    }
    assert!(labelled(&win, "Make it anyway").is_empty(), "two dialogs");
    assert!(labelled(&win, "I am Pat").is_empty());
    assert!(!can_press(&win, "I am a person") && !can_press(&win, "I am an agent"));
    name_box(&win, "a@b");
    assert!(!can_press(&win, "I am a person"));
    name_box(&win, "Pat");
    assert!(can_press(&win, "I am a person") && can_press(&win, "I am an agent"));
    // No reason is taken while nobody has answered.
    ui(|u| u.g().set_reason("not yet".into()));
    ui(Ui::ask_made);
    settle();
    assert!(asked_who(&win) && records_file(&p).is_empty());
    // Cancel (and Esc, which is Cancel) drops the edit; nothing is written.
    press(&win, "Cancel");
    assert!(!asked_who(&win) && !ui(|u| u.g().get_asking()));
    assert_eq!(std::fs::read(&grid).unwrap(), was);
    assert!(records_file(&p).is_empty() && !file.exists());
    // It comes again; the box is empty.
    hide_the_pill(&p);
    assert!(asked_who(&win) && !can_press(&win, "I am a person"));
    name_box(&win, " Pat ");
    press(&win, "I am a person");
    until("the reason is asked", |u| u.g().get_asking() && !u.busy);
    assert!(!asked_who(&win));
    assert_eq!(labelled(&win, "Are you sure?").len(), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Pat\n");
    assert_eq!(labelled(&win, "Working here: Pat").len(), 1);
    give_a_reason();
    assert_eq!(gave(&p), ["person", "Pat", "said", "window"]);
    // None before the second.
    ui(Ui::undo);
    settle();
    until("the app is up", |u| u.ready && !u.busy && !u.starting);
    hide_the_pill(&p);
    assert!(!asked_who(&win), "asked twice");
    assert_eq!(labelled(&win, "Are you sure?").len(), 1);
    ui(Ui::ask_cancelled);
    drop(win);

    // A remembered name is offered, and not used unasked.
    let p = project("who-again");
    let win = window_keeping(&p, &file);
    assert_eq!(labelled(&win, "Working here: not said yet").len(), 1);
    hide_the_pill(&p);
    assert!(asked_who(&win));
    assert!(records_file(&p).is_empty());
    press(&win, "I am Pat");
    until("the reason is asked", |u| u.g().get_asking() && !u.busy);
    give_a_reason();
    assert_eq!(gave(&p), ["person", "Pat", "said", "window"]);
    drop(win);

    // A file that holds no good name counts as missing; an agent keeps none.
    let p = project("who-agent");
    std::fs::write(&file, "a@b\n").unwrap();
    let win = window_keeping(&p, &file);
    hide_the_pill(&p);
    assert!(asked_who(&win));
    assert!(labelled(&win, "I am a@b").is_empty());
    name_box(&win, "Robo");
    press(&win, "I am an agent");
    until("the reason is asked", |u| u.g().get_asking() && !u.busy);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a@b\n");
    assert_eq!(labelled(&win, "Working here: Robo (agent)").len(), 1);
    give_a_reason();
    assert_eq!(gave(&p), ["agent", "Robo", "said", "window"]);
    drop(win);

    // An agent's window never asks.
    let p = project("who-hidden");
    let who = at_start(&words(&["w"]), &env(&[("STUDIO_HIDDEN", "1")]))
        .unwrap()
        .unwrap();
    let p = p.by(who);
    let win = window_keeping(&p, &file);
    assert_eq!(
        labelled(&win, "Working here: an agent, no name given").len(),
        1
    );
    hide_the_pill(&p);
    assert!(!asked_who(&win));
    give_a_reason();
    assert_eq!(gave(&p), ["agent", "", "hidden-display", "window"]);
    drop(win);

    only_a_persons_answer_frees_the_edit(&file);
    reasons_ask_who_first(&file);
    wish_asks_who_first(&file);
}

/// L-4: who is there is asked before a wish; Cancel asks nothing.
fn wish_asks_who_first(file: &Path) {
    let _ = std::fs::remove_file(file);
    let p = project("p15-who");
    let (a, _) = send_part(&p);
    let win = window_keeping(&p, file);
    select(&a);
    tall(&win);
    ui(|u| u.g().set_wish_words("a green button".into()));
    press(&win, "Ask for it");
    assert!(asked_who(&win), "no dialog T-1");
    press(&win, "Cancel");
    assert!(!asked_who(&win) && !ui(|u| u.g().get_asking()));
    assert!(!p.path(".studio/wishes.json").exists());
    press(&win, "Ask for it");
    name_box(&win, "Pat");
    press(&win, "I am a person");
    until("the wish is there", |u| !u.busy);
    let all = studio_engine::wishes::read(&p);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].text, "a green button");
    assert_eq!(all[0].log[0].name, "Pat");
}

/// An element that shows on a funds screen and on one that is none, and the
/// latter: `select` it while that screen is on show.
fn shared_part(p: &Project) -> (String, Screen) {
    let t = studio_engine::slint_tree::Tree::load(p).unwrap();
    let all = studio_engine::screens::list(p, &t).unwrap();
    (0..t.elems.len())
        .filter(|&e| t.elems[e].parent.is_some())
        .find_map(|e| {
            let (on, every) = studio_engine::screens::showing(&t, &all, e);
            let on: Vec<&Screen> = all.iter().filter(|s| on.contains(&s.title)).collect();
            let plain = on.iter().find(|s| s.funds == Some(false) && !s.empty)?;
            (!every && on.iter().any(|s| s.funds == Some(true)))
                .then(|| (t.address(e), (*plain).clone()))
        })
        .expect("a part shared by a funds screen and another")
}

#[test]
fn a_wish_on_a_funds_screen_says_so() {
    const FUNDS: &str = studio_engine::export::FUNDS;
    let p = handable("p15-funds");
    let (a, _) = send_part(&p);
    let (shared, plain) = shared_part(&p);
    let win = window(&p);
    tall(&win);
    let go = |id: &str| {
        let id = id.to_owned();
        ui(move |u| u.jump(&id));
        settle();
    };

    // Before anything is typed: the card of the part, and of the whole screen.
    go("round-send");
    select(&a);
    assert_eq!(labelled(&win, "Ask for this here").len(), 1, "no card T-42");
    assert_eq!(labelled(&win, FUNDS).len(), 1, "no funds line");
    ui(|u| u.g().set_tab(2));
    settle();
    assert_eq!(labelled(&win, "Ask for this here").len(), 1, "no card T-42");
    assert_eq!(labelled(&win, FUNDS).len(), 1, "no funds line");

    // A screen that holds no funds says nothing.
    go("start");
    ui(|u| u.g().set_tab(2));
    settle();
    assert_eq!(labelled(&win, "Ask for this here").len(), 1);
    assert!(labelled(&win, FUNDS).is_empty());

    // A shared part counts, whichever screen is on show.
    go(&plain.id);
    select(&shared);
    ui(|u| u.g().set_tab(0));
    settle();
    assert_eq!(labelled(&win, FUNDS).len(), 1, "judged by the open screen");

    // Asked for: in the card, in `wishes`, and on the page.
    ui(|u| u.g().set_wish_words("a green button".into()));
    press(&win, "Ask for it");
    answer_who(&win);
    until("the wish is there", |u| !u.busy);
    assert_eq!(labelled(&win, "w-1  open  a green button").len(), 1);
    assert_eq!(ui(|u| u.g().get_wish_words().to_string()), "");
    assert_eq!(
        ui(|u| u.g().get_status().to_string()),
        "Asked for w-1: a green button"
    );
    let listed = studio_engine::wishes::list(&p).unwrap();
    assert!(
        listed[0].line().ends_with(&format!(" ({FUNDS})")),
        "{listed:?}"
    );
    studio_engine::page::write(&p, &mut |_| {}).unwrap();
    let page = p.path("studio-exports/what-i-changed/what-i-changed.html");
    let html = std::fs::read_to_string(page).unwrap();
    assert!(html.contains(&format!("<p>{FUNDS}</p>")), "{html}");

    // Review's card: the line, and `Go to it`.
    go("start");
    ui(|u| u.g().set_tab(3));
    settle();
    assert_eq!(labelled(&win, "Wishes").len(), 1);
    assert_eq!(labelled(&win, &listed[0].line()).len(), 1);
    // The app is a stand-in: it is told which part to select, and no more.
    let said = projects::run_dir(&p).join("said.log");
    let before = std::fs::read_to_string(&said).unwrap().len();
    press(&win, "Go to it");
    let part = format!("\"address\":\"{shared}\"");
    until("the app is told to select the part", move |_| {
        let now = std::fs::read_to_string(&said).unwrap();
        now[before..]
            .lines()
            .any(|l| l.contains("\"cmd\":\"select\"") && l.contains(&part))
    });
    assert_eq!(ui(|u| u.g().get_tab()), 0);
    // The hand-over names it too (the spec 8.3, 9.1).
    ui(|u| u.g().set_tab(3));
    settle();
    by_type(&win, "Button")
        .iter()
        .find(|e| e.accessible_label().is_some_and(|l| l == "Hand it over"))
        .expect("the button T-73")
        .invoke_accessible_default_action();
    let done = "The hand-over is ready to send: ";
    until("the hand-over is written", move |u| {
        u.g().get_export_text().starts_with(done)
    });
    let dir = format!(
        "studio-exports/{}-hand-over",
        studio_engine::export::today()
    );
    let md = std::fs::read_to_string(p.path(&format!("{dir}/hand-over.md"))).unwrap();
    assert!(md.contains(&listed[0].line()), "{md}");
}

/// Another part is chosen, but the card still shows the one before: the words
/// in its box are asked about that one, whose funds line stands above them.
#[test]
fn a_wish_is_about_the_part_its_card_shows() {
    let p = project("p15-shown");
    let (a, _) = send_part(&p);
    let win = window(&p);
    tall(&win);
    select("start.slint#StartScreen/0.0.0.0.0.0.2");
    let shown = ui(|u| u.selected.clone()).unwrap();
    ui(|u| {
        u.g().set_wish_words("a green button".into());
        u.part(Some(a));
        u.ask_wish(false);
    });
    answer_who(&win);
    settle();
    let all = studio_engine::wishes::read(&p);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].address, shown);
}

/// The same for the note: it is written on the part its card shows.
#[test]
fn a_note_is_written_on_the_part_its_card_shows() {
    let p = project("p17-note");
    let (a, _) = send_part(&p);
    let win = window(&p);
    tall(&win);
    select("start.slint#StartScreen/0.0.0.0.0.0.2");
    let shown = ui(|u| u.selected.clone()).unwrap();
    ui(|u| {
        u.g().set_part_note("a word about this".into());
        u.part(Some(a));
        u.g().invoke_save_part_note("a word about this".into());
    });
    until("the note is written", {
        let q = p.clone();
        move |u| !u.busy && !studio_engine::ops::notes(&q).is_empty()
    });
    let all = studio_engine::ops::notes(&p);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].address, shown);
}

/// The wish changed on the command line since the card was drawn: the press was
/// about the words that stood there.
#[test]
fn a_press_is_about_the_wish_the_card_shows() {
    use studio_engine::overrides::Via;
    use studio_engine::wishes::{self, Did, State};
    let p = project("p15-moved");
    let win = window(&p);
    tall(&win);
    select("start.slint#StartScreen/0.0.0.0.0.0.2");
    ui(|u| u.g().set_wish_words("a green button".into()));
    press(&win, "Ask for it");
    answer_who(&win);
    until("the wish is there", |u| !u.busy);
    let q = p.clone();
    ui(move |u| {
        wishes::mark(&q, "w-1", Did::Changed, Some("no button"), Via::Cli).unwrap();
        u.mark_wish("w-1".into(), 0);
    });
    settle();
    assert_eq!(wishes::read(&p)[0].state, State::Open);
    assert_eq!(labelled(&win, "w-1  open  no button").len(), 1);
    press(&win, "It is done");
    until("it is done", |u| !u.busy);
    assert_eq!(wishes::read(&p)[0].state, State::Done);
}

/// L-2: `start` marks the window hidden, `run` marks nothing. The script is
/// the real one, with stand-ins for the display and for `studio.sh`.
fn the_script_marks_its_windows(p: &Project) {
    let top = projects::run_dir(p).join("xvfb-test");
    // The launcher delegates to studio-source.sh only outside an assembled tree.
    std::fs::create_dir_all(top.join("crates")).unwrap();
    let (scripts, run) = (top.join("scripts"), top.join("run"));
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::create_dir_all(&run).unwrap();
    let program = |path: PathBuf, text: &str| {
        std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/studio-xvfb.sh");
    let script = scripts.join("studio-xvfb.sh");
    std::fs::copy(real, &script).unwrap();
    program(
        scripts.join("studio.sh"),
        "echo \"[${STUDIO_HIDDEN:-}]\"\necho Ready.",
    );
    let xvfb = top.join("Xvfb");
    program(xvfb.clone(), "echo \"${1#:}\" >&3");
    let call = |args: &[&str]| {
        let o = std::process::Command::new("bash")
            .arg(&script)
            .args(args)
            .env("STUDIO_XVFB_DIR", &run)
            .env_remove("STUDIO_HIDDEN")
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    // No display is found: the program runs without one.
    std::fs::write(run.join("tools"), "/none/other\n").unwrap();
    let out = call(&["run", "sh", "-c", "echo \"[${STUDIO_HIDDEN:-}]\""]);
    assert_eq!(out, "[]\n");
    std::fs::write(run.join("tools"), format!("{}\n", xvfb.display())).unwrap();
    let _ = std::fs::remove_file(run.join("studio.pid"));
    call(&["start"]);
    let log = std::fs::read_to_string(run.join("log")).unwrap();
    assert!(log.starts_with("[1]\n"), "{log}");
}

/// L-35: an edit that only the rule of 3.6 decides asks who is there first; a
/// person's answer then makes it with no further question.
fn only_a_persons_answer_frees_the_edit(file: &Path) {
    use studio_engine::who::{How, Who};
    let p = project("who-over");
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    // A part laid free in a place that holds a warning.
    let area = (0..t.elems.len())
        .filter(|&e| t.elems[e].type_name == "Rectangle" && t.elems[e].children.len() > 1)
        .filter(|&e| !t.elems[e].file.starts_with("shell") && !t.elems[e].file.starts_with("app"))
        .find(|&e| {
            studio_engine::flags::warns_where_used(&t, e, &[])
                && t.base(t.elems[e].children[0]) == "Rectangle"
        })
        .map(|e| t.address(t.elems[e].children[0]))
        .unwrap();
    let cli = studio_engine::overrides::Via::Cli;
    let agent = p.clone().by(Who::agent("Bot".into(), How::Said));
    let spot = ops::Spot::default();
    let put = ops::insert_art(
        &agent.with_override("over it".into(), cli),
        &area,
        "icon-scan",
        spot,
    )
    .unwrap();
    let at = put.address.expect("where the picture is");
    let id = records_file(&p)[0]["id"].as_str().unwrap().to_owned();
    let pat = p.clone().by(Who::person("Pat".into()));
    studio_engine::reasons::confirm(&pat, &id, false, cli).unwrap();
    let was = records_file(&p).len();
    std::fs::write(file, "Pat\n").unwrap();
    let win = window_keeping(&p, file);
    ui(move |u| {
        let at = at.clone();
        u.edit(move |p| {
            let wide = ops::NewArt {
                width: Some(900.),
                ..Default::default()
            };
            ops::edit_art(p, &at, &wide)
        })
    });
    until("something is asked", |u| u.g().get_asking() && !u.busy);
    assert!(asked_who(&win), "no dialog T-1");
    press(&win, "I am Pat");
    settle();
    assert!(!ui(|u| u.g().get_asking()), "asked a second time");
    assert!(ui(|u| !u.g().get_bad()), "{}", ui(|u| u.g().get_status()));
    assert_eq!(records_file(&p).len(), was, "a new reason");
}

// ------------------------------------------- say it before I type

/// The first line of an answer as the window holds it: its words and its tone.
fn first_line(m: slint::ModelRc<MayLine>) -> (String, i32) {
    use slint::Model as _;
    m.row_data(0)
        .map_or((String::new(), -1), |l| (l.text.into(), l.tone))
}

/// Wait until the label `text` stands on the window.
fn stands(text: &str) {
    let text = text.to_owned();
    until(&format!("“{text}” stands"), move |u| {
        !labelled(&u.win, &text).is_empty()
    });
}

#[test]
fn the_label_stands_before_typing() {
    const SEND: &str = "round/send.slint";
    let p = project("label");
    let core_words = "Fixture words of the core";
    let src = format!("pub const P0_FIXTURE: &str = \"{core_words}\";\n");
    std::fs::write(p.path(common::CORE_FILE), src).unwrap();
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    let find = |file: &str, bound: &str| {
        let e = (0..t.elems.len())
            .find(|&e| {
                (file.is_empty() || t.elems[e].file == file)
                    && t.elems[e]
                        .binds
                        .iter()
                        .any(|b| t.text(&t.elems[e].file, &b.value) == bound)
            })
            .unwrap_or_else(|| panic!("nothing bound to {bound}"));
        t.address(e)
    };
    let funds = find(SEND, "\"The PSBT\"");
    let core = find("", "NodeBridge.launch-error");
    let free = "pages.slint#PlateKitEntry/0.0".to_owned();
    let button = "pages.slint#PlateKitEntry/0.1.0.2.0".to_owned();
    let win = window(&p);
    // Tall: what is scrolled out of sight is not found.
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    settle();

    // T-31, and T-37 once at the foot of the part; nothing is typed.
    select(&free);
    stands("Free to change.");
    let looks = "Studio also looks at the result. It asks why when a warning, a state, an amount or a date can no longer be seen.";
    assert_eq!(labelled(&win, looks).len(), 1);
    ui(|u| {
        assert_eq!(
            first_line(u.g().get_may_hide()),
            ("Free to change.".into(), 0)
        );
        assert_eq!(first_line(u.g().get_may_look()).0, "Free to change.");
    });

    // The closed line: the file and the address stand under it.
    let place = ui(|u| u.g().get_part_place().to_string());
    assert!(labelled(&win, &place).is_empty(), "shown unasked: {place}");
    labelled(&win, "Details")[0].invoke_accessible_default_action();
    settle();
    assert_eq!(labelled(&win, &place).len(), 1, "{place}");

    // T-32, orange; the line stays open for the next part.
    select(&funds);
    stands("Needs a reason: this changes words on a funds screen.");
    let place = ui(|u| u.g().get_part_place().to_string());
    assert_eq!(labelled(&win, &place).len(), 1, "closed again: {place}");
    ui(|u| {
        use slint::Model as _;
        let words = u.g().get_may_words().row_data(0).unwrap();
        assert_eq!(
            first_line(words.lines),
            (
                "Needs a reason: this changes words on a funds screen.".into(),
                1
            )
        );
    });

    // T-36 while it is worked out.
    ui(|u| {
        let t = studio_engine::slint_tree::Tree::load(&u.p).unwrap();
        let ix = studio_engine::rust_text::RustIndex::load(&u.p).unwrap();
        let i = ops::inspect(&u.p, &t, &ix, &free, &[]).unwrap();
        u.may_for = None;
        u.labels(&i);
        assert_eq!(first_line(u.g().get_may_hide()), ("Looking…".into(), 3));
    });

    // The button card: the first screen the button does not open. Its look is
    // shared, and the card changes it everywhere.
    select(&button);
    until("the button is answered", |u| {
        let said = |m| !["", "Looking…"].contains(&first_line(m).0.as_str());
        said(u.g().get_may_wire()) && said(u.g().get_may_look())
    });

    // T-34: a whole piece cannot be hidden here.
    select("pages.slint#PlateKitEntry");
    until("the hide is refused", |u| {
        let (said, tone) = first_line(u.g().get_may_hide());
        said.starts_with("Not possible here: ") && tone == 1
    });

    // T-33, T-39 and one button: every place of the words is in the core.
    let v = json!({"ev": "click", "pick": 0,
        "chain": [{"address": core, "title": "text", "rect": [1]}],
        "texts": [{"text": core_words, "at": [core], "amber": false}]});
    ui(|u| u.event(&v));
    settle();
    let team = "Only the wallet team can change this. Studio writes a work order for them.";
    stands(team);
    assert_eq!(
        labelled(
            &win,
            "Every place with these words is in the wallet's core."
        )
        .len(),
        1
    );
    assert_eq!(labelled(&win, "Write a core work order").len(), 1);
    ui(|u| {
        use slint::Model as _;
        let words = u.g().get_may_words().row_data(0).unwrap();
        assert_eq!(first_line(words.lines).1, 2);
    });

    // T-38 stays; the sentence that promised a flag is gone.
    let warned = (0..t.elems.len())
        .find_map(|e| {
            let why = studio_engine::flags::warning(&t, e, &[])?;
            (!t.elems[e].file.starts_with("yours")).then(|| (t.address(e), why))
        })
        .unwrap();
    select(&warned.0);
    let want = Some(warned.0.clone());
    until("the warning is said", move |u| {
        u.selected == want && u.g().get_part_warning() != ""
    });
    let why = ui(|u| u.g().get_part_warning().to_string());
    stands(&format!("This text is a warning or a refusal ({why})."));

    // T-35: the file was changed by hand and has no reason.
    let file = p.ui(SEND);
    let was = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, was.replacen(": \"The PSBT\"", ": \"THE PSBT\"", 1)).unwrap();
    ui(|u| {
        u.changes += 1;
        u.info = None;
    });
    select(&funds);
    let at = p.ui_rel(SEND);
    stands(&format!(
        "Not now: {at} has a change with no reason yet. Open Review first."
    ));
}

// ------------------------------------------------- old pages folded

/// The list of screens: each row's id, title and kind.
fn screen_rows() -> Vec<(String, String, String)> {
    ui(|u| {
        use slint::Model as _;
        u.g()
            .get_screens()
            .iter()
            .map(|r| (r.id.into(), r.title.into(), r.kind.into()))
            .collect()
    })
}

fn old_rows() -> usize {
    screen_rows().iter().filter(|r| r.2 == "old").count()
}

fn find_screens(words: &str) {
    let words = words.to_owned();
    ui(|u| {
        u.g().set_search(words.into());
        u.list_screens();
    });
}

#[test]
fn old_pages_are_folded() {
    let p = project("old-pages");
    let win = window(&p);
    // Tall: what is scrolled out of sight is not found.
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    settle();
    until("the screens are listed", |u| {
        use slint::Model as _;
        u.g().get_screens().row_count() > 2
    });
    assert_eq!(old_rows(), 0, "listed unasked");
    // The heading stands last of the original screens.
    let rows = screen_rows();
    let at = rows.iter().position(|r| r.1 == "▸ Old pages (10)").unwrap();
    assert_eq!(rows[at + 1].0, "#head-yours");

    press(&win, "▸ Old pages (10)");
    assert_eq!(old_rows(), 10);
    press(&win, "▾ Old pages (10)");
    assert_eq!(old_rows(), 0);

    // Find: the list is flat, and an old page is a row like any other.
    let title = "Recovery manual";
    find_screens(title);
    let found = screen_rows();
    let old = found
        .iter()
        .find(|r| r.2 == "old")
        .unwrap_or_else(|| panic!("{found:?}"));
    assert!(old.1.ends_with(" (old page)"), "{old:?}");
    assert!(
        !found.iter().any(|r| r.1.contains("Old pages (")),
        "{found:?}"
    );
    let id = old.0.clone();

    // Going to it opens the heading; it may be closed while the page is on show.
    find_screens("");
    ui(|u| u.jump(&id));
    settle();
    assert_eq!(old_rows(), 10, "not opened for the page on show");
    press(&win, "▾ Old pages (10)");
    ui(|u| u.list_screens());
    assert_eq!(old_rows(), 0, "opened again by itself");

    // The next start has it closed.
    drop(win);
    let win = window(&p);
    // Tall: what is scrolled out of sight is not found.
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    settle();
    until("the screens are listed", |u| {
        use slint::Model as _;
        u.g().get_screens().row_count() > 2
    });
    assert_eq!(old_rows(), 0);
    assert_eq!(labelled(&win, "▸ Old pages (10)").len(), 1);
}

#[test]
fn a_stopped_page_returns_the_button() {
    let p = project("page-stopped");
    let win = window(&p);
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    ui(|u| u.g().set_tab(3));
    settle();
    ui(|u| {
        u.show_changed_with(|_, report| {
            report("Drawing…");
            panic!("page stopped")
        });
        assert!(u.changing && u.g().get_changing());
    });
    until("the page button comes back", |u| {
        !u.changing && !u.g().get_changing()
    });
    assert_eq!(
        ui(|u| u.g().get_changed_text().to_string()),
        "Studio could not make this page. Nothing in your project was changed."
    );
    ui(|u| u.show_changed_with(|_, _| studio_engine::err("No room for the page.")));
    until("the error returns the button", |u| {
        !u.changing && !u.g().get_changing()
    });
    assert_eq!(
        ui(|u| u.g().get_changed_text().to_string()),
        "Studio could not make this page. Nothing in your project was changed.\nNo room for the page."
    );
    press(&win, "Show what I changed");
    until("a second press runs the writer", |u| {
        !u.changing
            && u.g().get_changed_text() == "Nothing is changed yet, so there is no page to make."
    });
}

#[test]
fn a_stopped_edit_returns_the_worker() {
    let _win = window(&project("edit-stopped"));
    ui(|u| u.edit(|_| panic!("edit stopped")));
    until("the edit stops", |u| !u.busy && !u.g().get_busy());
    ui(|u| {
        assert!(u.edit_clock.is_none());
        assert!(u.g().get_bad());
        assert_eq!(
            u.g().get_status(),
            "Studio stopped during the edit. Check your project before trying again."
        );
        u.edit(|_| studio_engine::err("second edit reached the worker"));
    });
    until("a second edit runs", |u| {
        !u.busy && u.g().get_status() == "second edit reached the worker"
    });
}

#[test]
fn a_stopped_read_leaves_another_job_busy() {
    let _win = window(&project("read-stopped"));
    ui(|u| {
        u.busy(true);
        u.job(|_, _| panic!("read stopped"));
    });
    until("the read stopped", |u| {
        u.g().get_status() == "Studio could not read the project."
    });
    ui(|u| {
        assert!(u.busy && u.g().get_busy());
        u.busy(false);
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        u.jobs = tx;
        u.edit(|_| panic!("must never run"));
    });
    until("the disconnected queue returns the edit button", |u| {
        !u.busy && !u.g().get_busy()
    });
    assert!(ui(|u| u
        .g()
        .get_status()
        .starts_with("Studio stopped during the edit.")));
}

#[test]
fn the_page_button_opens_the_page() {
    const BUTTON: &str = "Show what I changed";
    let p = project("page");
    // `xdg-open` stands in: it writes down what it is given, stays until it is
    // told to go, and ends as the file `code` says.
    let bin = projects::run_dir(&p).join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The run folder outlives the run: what an earlier one told the stand-in goes.
    for f in ["code", "release", "opened.log"] {
        let _ = std::fs::remove_file(bin.join(f));
    }
    let opened = bin.join("opened.log");
    let script = format!(
        // How it ends is read first: the row changes `code` for the next one
        // while this one may still be waiting.
        "#!/bin/sh\ncode=$(cat '{d}/code' 2>/dev/null || echo 0)\necho \"$1\" >> '{d}/opened.log'\nn=0\nwhile [ ! -e '{d}/release' ] && [ $n -lt 300 ]; do sleep 0.1; n=$((n+1)); done\nexit $code\n",
        d = bin.display()
    );
    let prog = bin.join("xdg-open");
    std::fs::write(&prog, script).unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: the row's own process, before the window starts any thread.
    unsafe { std::env::set_var("PATH", format!("{}:{path}", bin.display())) };
    let win = window(&p);
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    ui(|u| u.g().set_tab(3));
    settle();
    settle();
    press(&win, BUTTON);
    until("nothing to show", |u| {
        u.g().get_changed_text() == "Nothing is changed yet, so there is no page to make."
    });
    assert!(!opened.exists());

    studio_engine::yours::new_screen(&p, "My page").unwrap();
    let page = p.path("studio-exports/what-i-changed/what-i-changed.html");
    let written = format!("Written: {}", page.display());
    press(&win, BUTTON);
    let want = written.clone();
    until("the page is written", move |u| {
        u.g().get_changed_text().starts_with(&want)
    });
    let file = opened.clone();
    until("it is opened", move |_| file.exists());
    // The window goes on while the browser is up.
    settle();
    assert_eq!(ui(|u| u.g().get_changed_text().to_string()), written);
    assert_eq!(
        std::fs::read_to_string(&opened).unwrap(),
        format!("{}\n", page.display())
    );
    std::fs::write(bin.join("release"), "").unwrap();

    // It cannot be opened.
    std::fs::write(bin.join("code"), "3").unwrap();
    press(&win, BUTTON);
    let want = format!("{written}\nStudio could not open it. Open it in a browser.");
    until("the second text", move |u| u.g().get_changed_text() == want);
    win.hide().unwrap();

    // An agent's window writes it and opens nothing.
    std::fs::remove_file(&opened).unwrap();
    std::fs::remove_file(&page).unwrap();
    let agent = studio_engine::who::window(false, Some("Bot"), &|_| None)
        .unwrap()
        .unwrap();
    let win = window(&p.clone().by(agent));
    win.window()
        .set_size(slint::LogicalSize::new(1240., 40000.));
    ui(|u| u.g().set_tab(3));
    settle();
    press(&win, BUTTON);
    let want = written.clone();
    until("written", move |u| u.g().get_changed_text() == want);
    pause();
    assert!(page.exists());
    assert!(!opened.exists(), "an agent's window opened the page");
}

// ------------------------------------------------- the Reasons tab

use slint::SharedString;
use slint::platform::{Key, WindowEvent};

/// A PNG of one pixel.
const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 10, b'I', b'D', b'A', b'T',
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N',
    b'D', 0xae, 0x42, 0x60, 0x82,
];
const BEFORE_CAPTION: &str = "Before: as the wallet has it";
const DRAWING: &str = "Drawing before and after… The first drawing can take some minutes.";
const CHANGED_ROW: &str =
    "The reasons in this row changed. Nothing was confirmed. Look at the row again.";
const WHY_OLD: &str = "The reason as it was stays in the list, with who wrote it.";

/// The stand-in app asked to draw: it writes down what it is asked, waits while
/// `hold` stands, and gives each screen one picture for before and another for
/// now. With no pictures asked, the screen `word` names shows that word.
fn draw_stub(dir: &Path) {
    std::fs::write(dir.join("before.png"), [PNG, b"before"].concat()).unwrap();
    std::fs::write(dir.join("now.png"), [PNG, b"now"].concat()).unwrap();
    let script = r#"read -r l
# Two may draw at once, and a long line is written in parts.
{ flock 9; printf '%s\n' "$l" >&9; } 9>> 'DIR/draw.log'
while [ -e 'DIR/hold' ]; do sleep 0.05; done
to=$(printf %s "$l" | sed -n 's/.*"pictures":"\([^"]*\)".*/\1/p')
case $to in */now/*) while [ -e 'DIR/hold-now' ]; do sleep 0.05; done ;; esac
look=$(printf %s "$l" | grep -o '"name":"[^"]*"' | head -n 1 | cut -d'"' -f4)
design=$(printf %s "$l" | grep -o '"design":"[^"]*"' | head -n 1 | cut -d'"' -f4)
case $to in */before/*) side=before ;; *) side=now ;; esac
printf %s "$l" | grep -o '"id":"[^"]*"' | cut -d'"' -f4 | while read -r id; do
  texts=
  if [ -z "$to" ]; then
    if [ -f 'DIR/word' ]; then
      read -r on word < 'DIR/word'
      [ "$id" = "$on" ] && texts="{\"text\":\"$word\",\"at\":[],\"amber\":false,\"rect\":[0,0,1,1],\"whole\":1,\"boxed\":1,\"over\":0,\"under\":0,\"sight\":true,\"ink\":0,\"ground\":0}"
    fi
  else
    f="$to/$(printf %s "$design-$id" | tr / _)"
    cp "DIR/$side.png" "$f.png"
  fi
  printf '{"ev":"drawn","id":"%s","look":"%s","texts":[%s],"framed":[1]}\n' "$id" "$look" "$texts"
done
"#;
    let script = script.replace("DIR", &dir.display().to_string());
    std::fs::write(dir.join("draw.sh"), script).unwrap();
}

/// A fresh project where drawing has its stand-ins: the app is newer than the
/// project's own source, and the wallet as it was has one too.
fn drawing(name: &str) -> Project {
    let p = project(name);
    for d in ["studio/app/src", "studio/engine/src"] {
        std::fs::create_dir_all(p.path(d)).unwrap();
    }
    let dir = projects::run_dir(&p);
    for f in ["draw.log", "hold", "hold-now", "word"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let wallet = dir.join("wallet");
    std::fs::create_dir_all(wallet.join("src")).unwrap();
    let prog = wallet.join("mr-studio-app");
    std::fs::write(
        &prog,
        format!("#!/bin/sh\nexec sh '{}'\n", dir.join("draw.sh").display()),
    )
    .unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(wallet.join("commit"), p.base().unwrap()).unwrap();
    p
}

fn hold(p: &Project, on: bool) {
    let f = projects::run_dir(p).join("hold");
    if on {
        std::fs::write(f, "").unwrap();
    } else {
        std::fs::remove_file(f).unwrap();
    }
}

/// What the stand-in was asked to draw for now: the screens' ids.
fn asked_now(p: &Project) -> Vec<String> {
    let log = std::fs::read_to_string(projects::run_dir(p).join("draw.log")).unwrap_or_default();
    log.lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["pictures"].as_str().is_some_and(|t| t.contains("/now/")))
        .flat_map(|v| v["screens"].as_array().unwrap().clone())
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Three screens of the wallet with a part of their own, in the order of the
/// screen list.
fn three_screens(p: &Project) -> Vec<Screen> {
    let t = studio_engine::slint_tree::Tree::load(p).unwrap();
    let mut seen = HashSet::new();
    let all: Vec<Screen> = studio_engine::screens::list(p, &t)
        .unwrap()
        .into_iter()
        .filter(|s| !s.yours && !s.empty && s.kind == "main" && !s.address.is_empty())
        .filter(|s| t.find(&s.address).is_ok() && seen.insert(s.address.clone()))
        .take(3)
        .collect();
    assert_eq!(all.len(), 3);
    all
}

/// A record an agent's edit would leave, without a log: still to confirm.
fn record(p: &Project, n: u32, kind: &str, screen: &Screen, reason: &str) -> Value {
    let file = screen.address.split('#').next().unwrap();
    json!({"id": format!("o-{n}"), "path": p.ui_rel(file), "kind": kind,
        "address": screen.address, "edit": format!("Edit {n}"), "reason": reason,
        "via": "cli", "at": "2026-12-25T10:00:00Z", "after": ""})
}

fn write_records(p: &Project, all: &[Value]) {
    std::fs::create_dir_all(p.path(".studio")).unwrap();
    let text = serde_json::to_string_pretty(all).unwrap();
    std::fs::write(p.path(".studio/overrides.json"), text).unwrap();
}

/// Three reasons with words of their own; the newest is `o-3`.
fn three_reasons(p: &Project) -> Vec<Screen> {
    let s = three_screens(p);
    let all: Vec<Value> = (0..3)
        .map(|n| {
            let why = format!("reason {}", n + 1);
            record(p, n + 1, "funds-words", &s[n as usize], &why)
        })
        .collect();
    write_records(p, &all);
    s
}

/// The ids of the records with an entry `what`, in order.
fn with_entry(p: &Project, what: &str) -> Vec<String> {
    records_file(p)
        .iter()
        .filter(|r| {
            r["log"]
                .as_array()
                .is_some_and(|l| l.iter().any(|e| e["what"] == what))
        })
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

fn confirmed(p: &Project) -> Vec<String> {
    with_entry(p, "confirmed")
}

fn a_person(p: &Project) -> Project {
    p.clone().by(studio_engine::who::Who::person("Pat".into()))
}

/// Ctrl+7.
fn to_reasons() {
    ui(|u| u.key("7", true, false, false));
    until("the Reasons tab", |u| {
        !labelled(&u.win, "Next list (F)").is_empty()
    });
}

/// The pictures of the chosen row are there.
fn pictures() {
    until("the pictures", |u| {
        !labelled(&u.win, "Now").is_empty() && labelled(&u.win, DRAWING).is_empty()
    });
}

/// A group row has found the screens of its members.
fn screens_named() {
    until("the screens are named", |u| {
        lines_of(&u.win).iter().any(|l| l.0.contains(" On: "))
    });
    pictures();
}

/// A key goes down, as the window gets it.
fn down(win: &StudioWindow, k: impl Into<SharedString>) {
    win.window()
        .dispatch_event(WindowEvent::KeyPressed { text: k.into() });
}

fn held(win: &StudioWindow, k: impl Into<SharedString>) {
    win.window()
        .dispatch_event(WindowEvent::KeyPressRepeated { text: k.into() });
}

fn up(win: &StudioWindow, k: impl Into<SharedString>) {
    win.window()
        .dispatch_event(WindowEvent::KeyReleased { text: k.into() });
}

/// A key pressed and let go, and what it does done.
fn tap(win: &StudioWindow, k: impl Into<SharedString>) {
    let k = k.into();
    down(win, k.clone());
    up(win, k);
    pause();
    settle();
}

/// The rows of the tab: what each says, and whether it is the chosen one.
fn lines_of(win: &StudioWindow) -> Vec<(String, bool)> {
    by_type(win, "ReasonLine")
        .iter()
        .map(|e| {
            (
                e.accessible_label().unwrap_or_default().to_string(),
                e.accessible_item_selected() == Some(true),
            )
        })
        .collect()
}

fn chosen(win: &StudioWindow) -> String {
    let all = lines_of(win);
    let mut on = all.iter().filter(|l| l.1);
    let one = on
        .next()
        .unwrap_or_else(|| panic!("no row chosen: {all:?}"));
    assert!(on.next().is_none(), "two rows chosen: {all:?}");
    one.0.clone()
}

fn status() -> String {
    ui(|u| u.g().get_status().to_string())
}

fn stands_once(win: &StudioWindow, label: &str) {
    assert!(
        !labelled(win, label).is_empty(),
        "not on the window: {label}"
    );
}

/// Where `label` stands, from the top.
fn top_of(win: &StudioWindow, label: &str) -> f32 {
    let all = labelled(win, label);
    assert!(!all.is_empty(), "not on the window: {label}");
    all.last().unwrap().absolute_position().y
}

#[test]
fn return_confirms_one_row() {
    let p = drawing("p14-return");
    three_reasons(&p);
    let win = window(&a_person(&p));
    // Before the pictures, Return does nothing.
    hold(&p, true);
    to_reasons();
    stands_once(&win, DRAWING);
    tap(&win, Key::Return);
    assert!(confirmed(&p).is_empty(), "confirmed before the pictures");
    hold(&p, false);
    pictures();
    assert!(chosen(&win).contains("Edit 3"));
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-3"]);
    assert_eq!(status(), "Confirmed: Edit 3.");
    assert!(chosen(&win).contains("Edit 2"), "{:?}", lines_of(&win));
    // A key held down is one key.
    pictures();
    down(&win, Key::Return);
    pause();
    settle();
    pictures();
    for _ in 0..3 {
        held(&win, Key::Return);
        pause();
        settle();
    }
    up(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-2", "o-3"]);
}

#[test]
fn the_reasons_tab_needs_no_mouse() {
    let p = drawing("p14-keys");
    let s = three_reasons(&p);
    let mut all = records_file(&p);
    let mut by_person = record(&p, 4, "funds-words", &s[0], "mine");
    by_person["log"] = json!([{"what": "given", "kind": "person", "name": "Sam", "how": "said",
        "via": "window", "at": "2026-12-25T10:00:00Z", "reason": "mine", "with": 0}]);
    all.push(by_person);
    write_records(&p, &all);
    let win = window(&a_person(&p));
    to_reasons();
    pictures();
    // From top to bottom.
    let count = "Reasons by an agent: 3. To confirm: 3. Confirmed: 0, of these not looked at a second time: 0.";
    for l in [
        "By an agent, all",
        "To confirm",
        "Confirmed",
        "Not looked at a second time",
        "Everyone's",
        "Confirm (Return)",
        "Change the reason (E)",
        "Go to it (G)",
        "Next list (F)",
        BEFORE_CAPTION,
    ] {
        stands_once(&win, l);
    }
    let written = "Written by not known (from before Studio asked), on the command line, 2026-12-25T10:00:00Z: “reason 3”";
    let log: Vec<String> = by_type(&win, "Text")
        .iter()
        .filter_map(|e| e.accessible_label())
        .map(|l| l.to_string())
        .collect();
    let line = log
        .iter()
        .find(|l| l.starts_with("Written by "))
        .unwrap_or_else(|| panic!("no log line: {log:?}"));
    let _ = written;
    let file = format!(
        "In: {} ({})",
        records_file(&p)[2]["path"].as_str().unwrap(),
        overrides::phrase("funds-words")
    );
    let row = by_type(&win, "ReasonLine")[0].absolute_position().y;
    assert!(top_of(&win, count) < top_of(&win, "Everyone's"));
    assert!(top_of(&win, "Everyone's") < row);
    assert!(row < top_of(&win, "Now"));
    assert!(top_of(&win, "Now") < top_of(&win, line));
    assert!(top_of(&win, line) < top_of(&win, &file));
    // The rows have the keyboard when the tab opens.
    for (k, want) in [
        (Key::DownArrow, "Edit 2"),
        (Key::DownArrow, "Edit 1"),
        (Key::DownArrow, "Edit 1"),
        (Key::UpArrow, "Edit 2"),
        (Key::End, "Edit 1"),
        (Key::Home, "Edit 3"),
    ] {
        tap(&win, k);
        assert!(chosen(&win).contains(want), "{}", chosen(&win));
    }
    // F goes through the lists, from `To confirm`.
    for (rows, empty) in [(0, true), (0, true), (4, false), (3, false), (3, false)] {
        tap(&win, "f");
        assert_eq!(lines_of(&win).len(), rows);
        assert_eq!(!labelled(&win, "No reason in this list.").is_empty(), empty);
    }
    // While Studio is busy the keys do nothing.
    ui(|u| u.busy(true));
    down(&win, Key::DownArrow);
    up(&win, Key::DownArrow);
    assert_eq!(status(), "Studio is busy. Wait for the line at the top.");
    ui(|u| u.busy(false));
    assert!(chosen(&win).contains("Edit 3"));
    // Return, then a second look in the list of the confirmed.
    pictures();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-3"]);
    tap(&win, "f");
    assert!(chosen(&win).contains("Edit 3"));
    stands_once(&win, "I looked again (Return)");
    pictures();
    tap(&win, Key::Return);
    assert_eq!(with_entry(&p, "looked-again"), ["o-3"]);
    assert_eq!(status(), "Looked at a second time: Edit 3.");
    // E: the dialog, with the reason in its box.
    tap(&win, "e");
    for l in ["Change the reason", WHY_OLD, "Why?", "Change it", "Cancel"] {
        stands_once(&win, l);
    }
    assert_eq!(ui(|u| u.g().get_reason().to_string()), "reason 3");
    press(&win, "Cancel");
    assert!(with_entry(&p, "changed").is_empty());
    tap(&win, "e");
    ui(|u| u.g().set_reason("a clearer reason".into()));
    tap(&win, Key::Return);
    assert_eq!(with_entry(&p, "changed"), ["o-3"]);
    assert_eq!(status(), "Changed the reason of: Edit 3.");
    // The rows have the keyboard again.
    pictures();
    // An agent's change puts it back to confirm.
    let agent = p.clone().by(studio_engine::who::Who::agent(
        "Bot".into(),
        studio_engine::who::How::Said,
    ));
    studio_engine::reasons::change(&agent, "o-3", "other words", overrides::Via::Cli).unwrap();
    for _ in 0..4 {
        tap(&win, "f");
    }
    assert!(chosen(&win).contains("to confirm"), "{}", chosen(&win));
    assert!(chosen(&win).contains("other words"));
    // G goes to the part.
    tap(&win, "g");
    assert_eq!(ui(|u| u.g().get_tab()), 0);
    asked_to_select(&p, &s[2].address);
}

/// The app was told to select the part.
fn asked_to_select(p: &Project, address: &str) {
    let file = projects::run_dir(p).join("said.log");
    let want = json!(address).to_string();
    until("the part is selected", move |_| {
        let said = std::fs::read_to_string(&file).unwrap_or_default();
        said.lines()
            .any(|l| l.contains(r#""cmd":"select""#) && l.contains(&want))
    });
}

/// Three reasons with the same words, on three screens: `o-2`, `o-3`, `o-4`.
fn three_alike(p: &Project, s: &[Screen]) -> Vec<Value> {
    (0..3)
        .map(|n| record(p, n + 2, "warning-look", &s[n as usize], "shorter words"))
        .collect()
}

#[test]
fn a_group_row_says_what_return_confirms() {
    let p = drawing("p14-group");
    let s = three_screens(&p);
    let mut all = vec![record(&p, 1, "funds-words", &s[0], "shorter words")];
    all.extend(three_alike(&p, &s));
    write_records(&p, &all);
    let win = window(&a_person(&p));
    hold(&p, true);
    to_reasons();
    tap(&win, Key::Return);
    assert!(
        confirmed(&p).is_empty(),
        "confirmed before the row is whole"
    );
    hold(&p, false);
    screens_named();
    // T-84, before a key is pressed.
    let says = format!(
        "3 reasons with the same words: “shorter words”. This changes {}. On: {}, {}, {}.",
        overrides::phrase("warning-look"),
        s[0].title,
        s[1].title,
        s[2].title
    );
    assert_eq!(lines_of(&win).len(), 2);
    assert_eq!(chosen(&win), says);
    stands_once(&win, "Confirm all 3 (Return)");
    stands_once(&win, "Before (Left)");
    stands_once(&win, "Next (Right)");
    assert!(labelled(&win, "Confirm (Return)").is_empty());
    let place = |i: usize, n: u32, on: usize| format!("{i} of 3: Edit {n}, on {}", s[on].title);
    stands_once(&win, &place(1, 4, 2));
    // Left and Right, without wrapping.
    for (k, want) in [
        (Key::LeftArrow, place(1, 4, 2)),
        (Key::RightArrow, place(2, 3, 1)),
        (Key::RightArrow, place(3, 2, 0)),
        (Key::RightArrow, place(3, 2, 0)),
        (Key::LeftArrow, place(2, 3, 1)),
    ] {
        tap(&win, k);
        pictures();
        stands_once(&win, &want);
    }
    for id in s.iter().map(|s| &s.id) {
        assert!(asked_now(&p).contains(id), "{id} was not drawn");
    }
    // E and G work on the member that shows.
    tap(&win, "e");
    assert_eq!(ui(|u| u.g().get_reason().to_string()), "shorter words");
    press(&win, "Cancel");
    tap(&win, "g");
    asked_to_select(&p, &s[1].address);
    to_reasons();
    screens_named();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-2", "o-3", "o-4"]);
    assert_eq!(status(), "Confirmed 3 reasons with the same words.");
    assert!(chosen(&win).contains("Edit 1"), "{:?}", lines_of(&win));
    // A second look is given to one reason at a time.
    tap(&win, "f");
    assert_eq!(lines_of(&win).len(), 3);
    pictures();
    tap(&win, Key::Return);
    assert_eq!(with_entry(&p, "looked-again"), ["o-4"]);
    drop(win);

    // In `By an agent, all` each has its own row.
    let p = drawing("p14-group-all");
    let s = three_screens(&p);
    write_records(&p, &three_alike(&p, &s));
    let win = window(&a_person(&p));
    to_reasons();
    screens_named();
    for _ in 0..4 {
        tap(&win, "f");
    }
    assert_eq!(lines_of(&win).len(), 3);
    assert!(labelled(&win, "Confirm all 3 (Return)").is_empty());
    pictures();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-4"]);
    drop(win);

    // A group stands where its newest member would.
    let p = drawing("p14-group-place");
    let s = three_screens(&p);
    let mut all = three_alike(&p, &s);
    all.push(record(&p, 9, "funds-words", &s[0], "newer than all"));
    write_records(&p, &all);
    let win = window(&a_person(&p));
    to_reasons();
    let rows = lines_of(&win);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].0.contains("Edit 9"), "{rows:?}");
    assert!(rows[1].0.starts_with("3 reasons"), "{rows:?}");
}

#[test]
fn a_group_that_changed_is_not_confirmed() {
    let p = drawing("p14-changed");
    let s = three_screens(&p);
    let mut all = three_alike(&p, &s);
    write_records(&p, &all);
    let win = window(&a_person(&p));
    to_reasons();
    screens_named();
    all.push(record(&p, 5, "warning-look", &s[0], "shorter words"));
    write_records(&p, &all);
    tap(&win, Key::Return);
    assert!(confirmed(&p).is_empty(), "what the row did not name");
    assert_eq!(status(), CHANGED_ROW);
    screens_named();
    assert!(chosen(&win).starts_with("4 reasons"), "{}", chosen(&win));
}

#[test]
fn return_needs_the_pictures_of_now() {
    let p = drawing("p14-stale");
    let s = three_screens(&p);
    write_records(&p, &[record(&p, 1, "funds-words", &s[1], "reason 1")]);
    let win = window(&a_person(&p));
    to_reasons();
    pictures();
    // The screen's file is changed from outside.
    let file = p.path(records_file(&p)[0]["path"].as_str().unwrap());
    let was = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{was}// from outside\n")).unwrap();
    hold(&p, true);
    down(&win, Key::Return);
    up(&win, Key::Return);
    assert_eq!(status(), DRAWING);
    pause();
    settle();
    until("the app is up", |u| u.ready && !u.busy && !u.starting);
    tap(&win, Key::Return);
    assert!(confirmed(&p).is_empty(), "a picture no longer true");
    stands_once(&win, DRAWING);
    hold(&p, false);
    pictures();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-1"]);
}

/// The file of the first record is changed from outside; what it held.
fn change_outside(p: &Project) -> (PathBuf, String) {
    let file = p.path(records_file(p)[0]["path"].as_str().unwrap());
    let was = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{was}// from outside\n")).unwrap();
    (file, was)
}

#[test]
fn a_source_changed_at_the_who_question_is_not_confirmed() {
    let p = drawing("p14-asked");
    three_reasons(&p);
    let file = projects::run_dir(&p).join("person");
    let _ = std::fs::remove_file(&file);
    let win = window_keeping(&p, &file);
    to_reasons();
    pictures();
    tap(&win, Key::Return);
    assert!(asked_who(&win), "no dialog T-1");
    // The question stands, and the source is no longer what was looked at.
    change_outside(&p);
    hold(&p, true);
    name_box(&win, "Pat");
    press(&win, "I am a person");
    assert!(confirmed(&p).is_empty(), "a source nobody was shown");
    assert_eq!(status(), DRAWING);
    assert!(chosen(&win).contains("Edit 3"), "{:?}", lines_of(&win));
    hold(&p, false);
    pictures();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-3"]);
}

#[test]
fn a_source_that_cannot_be_read_confirms_nothing() {
    let p = drawing("p14-unreadable");
    three_reasons(&p);
    // A link to nothing among the words: no stamp of the source can be made.
    let gone = p.path(&p.manifest().words.dirs[0]).join("gone.txt");
    std::os::unix::fs::symlink("nowhere", &gone).unwrap();
    let why = studio_engine::page::source_stamp(&p).unwrap_err().0;
    let win = window(&a_person(&p));
    to_reasons();
    // Time for pictures, were any drawn.
    let start = Instant::now();
    until("pictures, or none", move |u| {
        !labelled(&u.win, "Now").is_empty() || start.elapsed() > Duration::from_secs(20)
    });
    tap(&win, Key::Return);
    assert!(confirmed(&p).is_empty(), "confirmed an unknown source");
    assert_eq!(status(), why);
    assert!(labelled(&win, "Now").is_empty(), "a picture of no source");
}

#[test]
fn a_source_changed_while_drawing_keeps_no_picture() {
    let p = drawing("p14-meanwhile");
    let s = three_screens(&p);
    write_records(&p, &[record(&p, 1, "funds-words", &s[1], "reason 1")]);
    let win = window(&a_person(&p));
    let hold_now = projects::run_dir(&p).join("hold-now");
    std::fs::write(&hold_now, "").unwrap();
    to_reasons();
    let q = p.clone();
    until("the picture of now is being drawn", move |_| {
        asked_now(&q).len() == 1
    });
    let (file, was) = change_outside(&p);
    std::fs::remove_file(&hold_now).unwrap();
    let q = p.clone();
    until("drawn again", move |_| asked_now(&q).len() == 2);
    pictures();
    // Back as it was: what was drawn meanwhile is not a picture of this.
    std::fs::write(&file, was).unwrap();
    tap(&win, Key::Return);
    assert!(confirmed(&p).is_empty());
    pictures();
    assert_eq!(asked_now(&p).len(), 3, "a picture of another source");
}

/// A window on one record; its pictures, or T-19, are there.
fn one_record(p: &Project, r: Value) -> StudioWindow {
    write_records(p, &[r]);
    let win = window(&a_person(p));
    to_reasons();
    until("drawn", |u| {
        labelled(&u.win, DRAWING).is_empty()
            && (!labelled(&u.win, "Now").is_empty() || !labelled(&u.win, NONE).is_empty())
    });
    win
}

fn tall(win: &StudioWindow) {
    win.window()
        .set_size(slint::LogicalSize::new(1400.0, 12000.0));
}

const NONE: &str = "No picture: Studio cannot show this change on a screen.";

#[test]
fn a_reason_shows_before_and_after() {
    // For a part: the first screen that shows it.
    let p = drawing("p14-part");
    let s = three_screens(&p);
    let win = one_record(&p, record(&p, 1, "funds-words", &s[1], "reason 1"));
    stands_once(&win, BEFORE_CAPTION);
    stands_once(&win, "Now");
    assert_eq!(asked_now(&p), [s[1].id.clone()]);
    drop(win);

    // No part: the screen named first in what it lost.
    let p = drawing("p14-lost");
    let s = three_screens(&p);
    let mut r = record(&p, 1, "covered", &s[0], "reason 1");
    r["address"] = json!("");
    r["lost"] = json!([
        format!("{}: some words (1)", s[2].id),
        format!("{}: some words (1)", s[1].id)
    ]);
    let win = one_record(&p, r);
    stands_once(&win, "Now");
    assert_eq!(asked_now(&p), [s[2].id.clone()]);
    drop(win);

    // A key of rule 3 carries a mark before its screen; one of words seen in the
    // window names no screen.
    let p = drawing("p14-unseen");
    let s = three_screens(&p);
    let mut r = record(&p, 1, "warning-look", &s[0], "reason 1");
    r["address"] = json!("");
    r["unseen"] = json!(true);
    r["lost"] = json!([
        "seen: some words".to_owned(),
        format!("unseen: {}: some words (1)", s[2].id)
    ]);
    let win = one_record(&p, r);
    stands_once(&win, "Now");
    assert_eq!(asked_now(&p), [s[2].id.clone()]);
    drop(win);

    // A word of the program: the screen that shows it.
    let p = drawing("p14-word");
    let s = three_screens(&p);
    let ix = studio_engine::rust_text::RustIndex::load(&p).unwrap();
    let (rel, words) = ix
        .texts
        .iter()
        .filter(|r| r.template.values().is_empty() && r.template.weight() > 8)
        .map(|r| (r.file.clone(), r.template.shown()))
        .find(|(file, w)| {
            !w.contains(['"', '\\', '\n'])
                && std::fs::read_to_string(p.path(file))
                    .is_ok_and(|t| t.contains(&format!("\"{w}\"")))
        })
        .unwrap();
    let rel = rel.as_str();
    let was = std::fs::read_to_string(p.path(rel)).unwrap();
    let now = was.replace(&format!("\"{words}\""), "\"zebrafish pond\"");
    assert_ne!(was, now);
    std::fs::write(p.path(rel), now).unwrap();
    std::fs::write(
        projects::run_dir(&p).join("word"),
        format!("{} zebrafish pond\n", s[2].id),
    )
    .unwrap();
    let mut r = record(&p, 1, "secret", &s[0], "reason 1");
    r["address"] = json!("");
    r["path"] = json!(rel);
    let win = one_record(&p, r);
    stands_once(&win, "Now");
    assert_eq!(asked_now(&p), [s[2].id.clone()]);
    drop(win);

    // Nothing to show: T-19, and Return works.
    let p = drawing("p14-none");
    let s = three_screens(&p);
    let mut r = record(&p, 1, "bridge", &s[0], "reason 1");
    r["address"] = json!("");
    let win = one_record(&p, r);
    stands_once(&win, NONE);
    assert!(labelled(&win, "Now").is_empty());
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-1"]);

    // L-21: Review has the card in place of `Overrides`. The window is tall:
    // what is scrolled out of sight is not found.
    tall(&win);
    ui(|u| u.g().set_tab(3));
    ui(Ui::review);
    settle();
    until("Review is read", |u| u.g().get_review_read() && !u.busy);
    let count = "Reasons by an agent: 1. To confirm: 0. Confirmed: 1, of these not looked at a second time: 1.";
    stands_once(&win, count);
    assert!(labelled(&win, "Overrides").is_empty(), "the old card");
    press(&win, "Open Reasons");
    assert_eq!(ui(|u| u.g().get_tab()), 6);
    drop(win);
    let p = drawing("p14-card");
    let win = window(&a_person(&p));
    tall(&win);
    ui(|u| u.g().set_tab(3));
    ui(Ui::review);
    settle();
    until("the card", |u| {
        !labelled(&u.win, "There are no overrides.").is_empty()
    });
    stands_once(&win, "Open Reasons");
}

/// L-4: who is there is asked before a confirmation, a second look and a
/// changed reason.
fn reasons_ask_who_first(file: &Path) {
    let _ = std::fs::remove_file(file);
    let p = drawing("p14-who");
    three_reasons(&p);
    let win = window_keeping(&p, file);
    to_reasons();
    pictures();
    for k in [SharedString::from(Key::Return), "e".into()] {
        tap(&win, k);
        assert!(asked_who(&win), "no dialog T-1");
        press(&win, "Cancel");
        assert!(!asked_who(&win) && !ui(|u| u.g().get_asking()));
        assert!(confirmed(&p).is_empty() && with_entry(&p, "changed").is_empty());
    }
    tap(&win, "e");
    name_box(&win, "Pat");
    press(&win, "I am a person");
    stands_once(&win, "Change the reason");
    press(&win, "Cancel");
    pictures();
    tap(&win, Key::Return);
    assert_eq!(confirmed(&p), ["o-3"]);
    drop(win);
    // A second look, with nobody said: the project opened anew.
    let p = Project::open(p.root()).unwrap();
    let win = window_keeping(&p, file);
    to_reasons();
    pictures();
    tap(&win, "f");
    pictures();
    tap(&win, Key::Return);
    assert!(asked_who(&win), "no dialog T-1");
    assert!(with_entry(&p, "looked-again").is_empty());
    press(&win, "I am Pat");
    settle();
    assert_eq!(with_entry(&p, "looked-again"), ["o-3"]);
}

/// One piece reached from an original screen, then from a screen of yours, and
/// back: each has the answer for the way it was reached.
#[test]
fn a_label_is_for_the_way_the_part_was_reached() {
    use studio_engine::own::{Aim, would_copy};
    let p = project("label-way");
    studio_engine::copy::copy_screen(&p, "create-setup/own-step-3", "Three", None).unwrap();
    let win = window(&p);
    let (yours, address) = ui(|u| {
        let s = u.screens.iter().find(|s| s.yours && s.title == "Three");
        let s = s.expect("the copy");
        (s.id.clone(), s.address.clone())
    });
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    let piece = (0..t.elems.len())
        .filter(|&e| t.elems[e].file != SEND && !t.elems[e].file.starts_with("yours"))
        .map(|e| t.address(e))
        .find(|a| would_copy(&p, &[address.clone(), a.clone()], Aim::Part(a)))
        .expect("a shared piece");
    let answered = |way: &str| {
        until(&format!("{way} is answered"), |u| {
            !u.busy && first_line(u.g().get_may_hide()).0 != "Looking…"
        });
        ui(|u| first_line(u.g().get_may_hide()).0)
    };
    let reach = |id: &str| {
        ui(|u| u.jump(id));
        settle();
        select(&piece);
        answered(id)
    };
    let original = reach("create-setup/own-step-3");
    assert_ne!(original, "", "no answer on the original screen");
    assert_eq!(reach(&yours), "", "the original's answer stays");
    assert_eq!(reach("create-setup/own-step-3"), original);
    drop(win);
}

/// The first button by the keyboard alone: a key held down on it is one key
/// too, and does not run down the list.
#[test]
fn a_key_held_on_the_first_button_is_one_key() {
    let p = drawing("p14-button");
    three_reasons(&p);
    let win = window(&a_person(&p));
    to_reasons();
    pictures();
    // Past the five lists, to `Confirm (Return)`.
    for _ in 0..6 {
        tap(&win, Key::Tab);
    }
    down(&win, Key::Return);
    pause();
    settle();
    assert_eq!(confirmed(&p), ["o-3"], "the button was not reached");
    pictures();
    for _ in 0..3 {
        held(&win, Key::Return);
        pause();
        settle();
        assert_eq!(
            confirmed(&p),
            ["o-3"],
            "the held key confirmed the next row"
        );
        pictures();
    }
    up(&win, Key::Return);
}

/// A second look is given to the words that stood in the row.
#[test]
fn a_reason_changed_at_the_who_question_is_not_looked_at() {
    let p = drawing("p14-look-words");
    three_reasons(&p);
    let sam = p.clone().by(studio_engine::who::Who::person("Sam".into()));
    studio_engine::reasons::confirm(&sam, "o-3", false, overrides::Via::Cli).unwrap();
    let file = projects::run_dir(&p).join("person");
    let _ = std::fs::remove_file(&file);
    let win = window_keeping(&p, &file);
    to_reasons();
    ui(|u| u.reason_list(2));
    pictures();
    assert!(chosen(&win).contains("Edit 3"));
    tap(&win, Key::Return);
    assert!(asked_who(&win), "no dialog T-1");
    studio_engine::reasons::change(&sam, "o-3", "other words", overrides::Via::Cli).unwrap();
    name_box(&win, "Pat");
    press(&win, "I am a person");
    assert!(
        with_entry(&p, "looked-again").is_empty(),
        "words nobody was shown"
    );
}

/// the spec 9.1 and 9.2: one button, its box and its card; a stop stands
/// in the card, and each reason it names is one `Go to it` away.
#[test]
fn hand_over_from_the_window() {
    const CARD: &str = "Everything the wallet team needs, in one folder: what you changed with pictures, what you ask for, what needs code, and every reason with who gave it.";
    let p = handable("p17-window");
    studio_engine::yours::new_screen(&p, "Lobby").unwrap();
    three_reasons(&p);
    let waiting = studio_engine::reasons::list(&p, "to-confirm").unwrap().rows;
    let win = window(&p);
    tall(&win);
    ui(|u| u.g().set_tab(3));
    settle();
    let buttons = |label: &str| -> Vec<ElementHandle> {
        by_type(&win, "Button")
            .into_iter()
            .filter(|e| e.accessible_label().is_some_and(|l| l == label))
            .collect()
    };
    assert_eq!(labelled(&win, CARD).len(), 1, "no card T-72");
    assert!(labelled(&win, "Export the to-do list").is_empty());
    assert!(labelled(&win, "Export a work order for this screen").is_empty());
    let named = by_type(&win, "LineEdit").iter().any(|e| {
        e.accessible_placeholder_text()
            .is_some_and(|t| t == "A name, or none for “hand-over”")
    });
    assert!(named, "no box T-74");
    assert_eq!(buttons("Hand it over").len(), 1, "no button T-73");
    buttons("Hand it over")[0].invoke_accessible_default_action();
    settle();
    let first = "Not handed over: 3 reasons by an agent, or by somebody Studio does not know, are not confirmed yet.";
    until("the stop stands in the card", move |u| {
        !labelled(&u.win, first).is_empty()
    });
    for r in &waiting {
        let start = format!("{}  {}: {} (", r.id, r.edit, r.reason);
        let lines = by_type(&win, "Text")
            .iter()
            .filter(|e| e.accessible_label().is_some_and(|l| l.starts_with(&start)))
            .count();
        assert_eq!(lines, 1, "{start}");
    }
    assert!(!p.path("studio-exports").exists(), "something was written");
    let go = labelled(&win, "Go to it");
    assert_eq!(go.len(), 3, "one button for each reason");
    go[1].invoke_accessible_default_action();
    settle();
    let why = format!("“{}”", waiting[1].reason);
    until("the Reasons tab is on that reason", move |u| {
        use slint::Model as _;
        // The elements are made as they are read, and the tab reads its list then.
        !labelled(&u.win, "Next list (F)").is_empty()
            && u.g().get_reason_log().iter().any(|l| l.contains(&why))
    });
    // The reasons a stop named are confirmed: the card shows what is so now.
    ui(|u| u.g().set_tab(3));
    settle();
    let confirm = |id: &str| {
        studio_engine::reasons::confirm(&a_person(&p), id, false, overrides::Via::Cli).unwrap();
        ui(Ui::poll);
        settle();
    };
    confirm(&waiting[1].id);
    let second = "Not handed over: 2 reasons by an agent, or by somebody Studio does not know, are not confirmed yet.";
    until("the card names the two that are left", move |u| {
        labelled(&u.win, first).is_empty() && !labelled(&u.win, second).is_empty()
    });
    assert_eq!(buttons("Go to it").len(), 2);
    let shown = |start: &str| {
        by_type(&win, "Text")
            .iter()
            .filter(|e| e.accessible_label().is_some_and(|l| l.starts_with(start)))
            .count()
    };
    let gone = format!(
        "{}  {}: {} (",
        waiting[1].id, waiting[1].edit, waiting[1].reason
    );
    assert_eq!(shown(&gone), 0, "the confirmed reason is still named");
    confirm(&waiting[0].id);
    confirm(&waiting[2].id);
    assert_eq!(shown("Not handed over"), 0, "the old stop is still there");
    assert!(labelled(&win, "Go to it").is_empty());
    assert_eq!(labelled(&win, CARD).len(), 1);
}
