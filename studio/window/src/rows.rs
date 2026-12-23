//! Rows of the window: the real window on a fresh project, a stand-in for the
//! app, and the engine as it is. One process each (`cargo nextest`): the
//! window's backend is set once in a process.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

#[path = "../../engine/tests/common/mod.rs"]
mod common;

/// A stand-in for the app: it is ready, shows what it is sent to, loads what
/// changed, and writes down every command.
fn app_stub(p: &Project) -> PathBuf {
    let dir = projects::run_dir(p);
    std::fs::create_dir_all(&dir).unwrap();
    let prog = dir.join("mr-studio-app");
    let said = dir.join("said.log");
    let script = format!(
        r#"#!/bin/sh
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
        said = said.display()
    );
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
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(20),
        move || {
            said.set(with(|u| done(u)).unwrap_or(false));
            if said.get() || start.elapsed() > Duration::from_secs(90) {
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
    i_slint_backend_testing::init_integration_test_with_system_time();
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
