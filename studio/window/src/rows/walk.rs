//! Checks at the point the holder sees or uses a control.
use super::*;

fn text_box(win: &StudioWindow, value: &str) -> ElementHandle {
    by_type(win, "TextEdit")
        .into_iter()
        .find(|e| e.accessible_value().is_some_and(|v| v == value))
        .expect("the words box")
}

fn click(win: &StudioWindow, position: slint::LogicalPosition) {
    let button = slint::platform::PointerEventButton::Left;
    win.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    win.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    win.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn inside(e: &ElementHandle) -> slint::LogicalPosition {
    let p = e.absolute_position();
    slint::LogicalPosition::new(p.x + 16., p.y + 12.)
}

#[test]
fn refused_words_leave_the_field_and_undo_history() {
    use i_slint_core::platform::Clipboard;
    let p = project("words-refused");
    let (address, item) = send_part(&p);
    let win = window(&a_person(&p));
    tall(&win);
    select(&address);
    let source = std::fs::read(p.ui(SEND)).unwrap();
    let journal = journal::stamp(&p);
    let ctrl = |key: &str| {
        down(&win, Key::Control);
        down(&win, key);
        up(&win, key);
        up(&win, Key::Control);
    };
    let clipboard = |s: &str| {
        i_slint_core::context::with_global_context(
            || Err(slint::PlatformError::NoPlatform),
            |ctx| {
                ctx.platform()
                    .set_clipboard_text(s, Clipboard::DefaultClipboard)
            },
        )
        .unwrap();
    };
    // Published BIP39 example. Only the testing backend's clipboard is involved.
    let example = format!("{}about", "abandon ".repeat(11));
    click(&win, inside(&text_box(&win, &item.words)));
    ctrl("a");
    clipboard(&example);
    ctrl("v");
    clipboard("");
    pause();
    let shows = |text: &str| {
        by_type(&win, "TextEdit")
            .iter()
            .any(|e| e.accessible_value().is_some_and(|v| v == text))
    };
    assert!(shows(&example), "paste missed the field");
    press(
        &win,
        if item.same.is_empty() {
            "Change the words"
        } else {
            "Change it here"
        },
    );
    assert!(
        !shows(&example) && shows(&item.words),
        "the refused draft stayed on screen before Escape"
    );
    tap(&win, Key::Escape);
    assert!(
        !shows(&example) && shows(&item.words),
        "the refused draft stayed on screen"
    );
    assert!(status().contains("The previous words are back."));
    click(&win, inside(&text_box(&win, &item.words)));
    for key in ["z", "y"] {
        ctrl(key);
        pause();
        assert!(
            shows(&item.words) && !shows(&example),
            "the refused draft came back"
        );
    }
    assert_eq!(std::fs::read(p.ui(SEND)).unwrap(), source);
    assert_eq!(journal::stamp(&p), journal);
    assert!(!status().contains(&example));
    fn absent(folder: &Path, text: &[u8]) {
        for e in std::fs::read_dir(folder).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                absent(&path, text);
            } else if path.is_file() {
                assert!(
                    !std::fs::read(path)
                        .unwrap()
                        .windows(text.len())
                        .any(|w| w == text)
                );
            }
        }
    }
    absent(p.root(), example.as_bytes());
    absent(&projects::run_dir(&p), example.as_bytes());
}

#[test]
fn a_late_second_label_keeps_the_words_under_the_pointer() {
    let win = window(&project("words-still"));
    tall(&win);
    let words = "One place or both";
    let advice = |lines: &[&str]| {
        rows(vec![MayWords {
            lines: rows(
                lines
                    .iter()
                    .map(|s| MayLine {
                        text: (*s).into(),
                        tone: 1,
                    })
                    .collect(),
            ),
            ..Default::default()
        }])
    };
    ui(|u| {
        let g = u.g();
        g.set_has_part(true);
        g.set_texts(rows(vec![TextRow {
            words: words.into(),
            count: 1,
            ..Default::default()
        }]));
        g.set_may_words(advice(&["Looking…"]));
    });
    pause();
    let aim = inside(&text_box(&win, words));
    ui(|u| {
        u.g().set_may_words(advice(&[
        "Change it here: You can do this.",
        "Change it everywhere (2 places): Needs a reason: this changes words on a funds screen."
    ]))
    });
    pause();
    let now = inside(&text_box(&win, words));
    click(&win, aim);
    tap(&win, "x");
    assert!(
        by_type(&win, "TextEdit").iter().any(|e| e
            .accessible_value()
            .is_some_and(|v| v.contains('x') && v.replace('x', "") == words)),
        "the earlier click missed the words"
    );
    assert_eq!(now, aim, "the field moved when both answers arrived");
}

#[test]
fn a_hand_over_belongs_to_its_source() {
    let p = handable("earlier-export");
    let (_, item) = send_part(&p);
    studio_engine::yours::new_screen(&p, "My screen").unwrap();
    let win = window(&a_person(&p));
    tall(&win);
    ui(|u| u.g().set_tab(3));
    settle();
    by_type(&win, "Button")
        .into_iter()
        .find(|e| e.accessible_label().is_some_and(|s| s == "Hand it over"))
        .expect("hand-over button")
        .invoke_accessible_default_action();
    until("export ready", |u| {
        !u.exporting && u.g().get_export_text().contains("ready to send")
    });
    let original = ui(|u| u.g().get_export_text().to_string());
    let reopen = || {
        ui(|u| u.g().set_tab(0));
        // Materialise the tab change on the headless backend, which otherwise
        // has no reason to draw the intervening screen.
        assert!(labelled(&win, "Needs a decision").is_empty());
        settle();
        ui(|u| u.g().set_tab(3));
        stands_once(&win, "Needs a decision");
        settle();
    };
    reopen();
    assert_eq!(ui(|u| u.g().get_export_text().to_string()), original);
    let source = p.ui(SEND);
    let was = std::fs::read_to_string(&source).unwrap();
    let edited = was.replacen(&item.words, "Changed outside Studio.", 1);
    assert_ne!(was, edited);
    std::fs::write(source, edited).unwrap();
    reopen();
    assert!(!labelled(&win, "Keep it").is_empty(), "no decision shown");
    let now = ui(|u| u.g().get_export_text().to_string());
    assert!(
        !now.contains("ready to send") && now.starts_with("Earlier hand-over"),
        "{now}"
    );
    assert!(now.contains(original.lines().next().unwrap().split_once(": ").unwrap().1));
}

#[test]
fn an_agent_sees_why_confirm_is_disabled_while_drawing_and_after() {
    use studio_engine::who::{How, Who};
    let p = drawing("agent-confirm");
    three_reasons(&p);
    let win = window(&p.clone().by(Who::agent("Bot".into(), How::Said)));
    hold(&p, true);
    to_reasons();
    stands_once(&win, DRAWING);
    let check = || {
        let b = "Confirm (Return)";
        assert!(!can_press(&win, b), "Confirm still looks active");
        stands_once(
            &win,
            "Only a person can confirm a reason or look at it a second time.",
        );
        press(&win, b);
        tap(&win, Key::Return);
        assert!(confirmed(&p).is_empty());
        assert_eq!(
            studio_engine::reasons::list(&p, "to-confirm")
                .unwrap()
                .rows
                .len(),
            3
        );
    };
    check();
    hold(&p, false);
    pictures();
    check();
}

#[test]
fn the_warning_points_to_the_reasons_heading() {
    use studio_engine::who::{How, Who};
    let p = project("reasons-heading");
    let (_, words) = send_part(&p);
    let win = window(&p.clone().by(Who::agent("Writer".into(), How::Said)));
    tall(&win);
    ui(|u| {
        u.g()
            .invoke_set_text(words.id.into(), "Edited in Send.".into(), false)
    });
    until("asked", |u| u.g().get_asking() && !u.busy);
    let text = ui(|u| u.g().get_ask_text().to_string());
    give_a_reason();
    ui(|u| u.g().set_tab(3));
    stands_once(&win, "Reasons");
    settle();
    assert!(text.contains("Reasons in Review"), "{text}");
    let count = studio_engine::reasons::count_line(&p).expect("the saved reason");
    assert!(count.contains("To confirm: 1."), "{count}");
    stands_once(&win, &count);
    stands_once(&win, "Other flags");
    assert!(labelled(&win, "Nothing is flagged.").is_empty());
}

#[test]
fn how_refugium_works_opens_the_guide() {
    let p = project("guide-action");
    let t = studio_engine::slint_tree::Tree::load(&p).unwrap();
    let e = t
        .elems
        .iter()
        .position(|e| {
            e.file == "start.slint"
                && e.binds.iter().any(|b| {
                    b.name == "label" && t.text(&e.file, &b.value) == "\"How Refugium works\""
                })
        })
        .unwrap();
    let win = window(&p);
    tall(&win);
    select(&t.address(e));
    let line = ui(|u| u.g().get_button_does().to_string());
    assert!(
        line.starts_with("It opens the guide.") && !line.contains("HelpBridge"),
        "{line}"
    );
    assert!(line.contains("drops"));
    let code = || {
        by_type(&win, "Soft").iter().any(|e| {
            e.accessible_label()
                .is_some_and(|v| v.contains("HelpBridge.explainer-open"))
        })
    };
    assert!(!code());
    ui(|u| u.g().set_details(true));
    pause();
    assert!(code(), "the work must still be in Details");
}
