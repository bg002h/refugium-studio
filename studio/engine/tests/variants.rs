//! The variant screens put under Your screens, driven as a person drives
//! them: the screens are compiled from a project by the interpreter and used
//! through what a screen reader sees.

use std::task::{Context, Poll, Waker};

use i_slint_backend_testing::{ElementHandle, init_no_event_loop, mock_elapsed_time};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, SharedString};
use slint_interpreter::{Compiler, ComponentInstance, Value};
use studio_engine::variants;

mod common;

const ADDRESS: &str = "tb1qmraddressfixture0000000000000000000000";
const CELL: &str = "Rainy-day refuge, Epoch II, 1.00 BTC, Open to heir, 3 wallets";
const ONE: &str = "Variant 1, 26,280-block wait (164 to 201 days), 17,000 blocks (106 to 130 days) left, 0.30 BTC, Funded";
const CHIP_MAIN: &str = "Main wallet, 0.60 BTC, Refresh soon";
const CHIP_ONE: &str = "Variant 1, 26,280-block wait (164 to 201 days), 0.30 BTC, Funded";
const BOX_ONE: &str =
    "I understand a key can spend these coins sooner than my refuge's plan allows.";
const BOX_TWO: &str = "I understand these coins can be spent before the path my plan put first.";

/// The compiler reads files and waits for nothing else.
fn now<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(t) = f.as_mut().poll(&mut cx) {
            return t;
        }
    }
}

/// The screens of a new project, at `screen`.
fn at(name: &str, screen: &str) -> ComponentInstance {
    // What the elements are found by. The rows run one to a process.
    // SAFETY: set before this process starts any thread of its own.
    unsafe { std::env::set_var("SLINT_EMIT_DEBUG_INFO", "1") };
    init_no_event_loop();
    let p = common::project(name);
    variants::install(&p).unwrap();
    let host = p.ui("yours/host.slint");
    let result = now(Compiler::default().build_from_path(host));
    let diagnostics: Vec<String> = result.diagnostics().map(|d| d.to_string()).collect();
    let def = result
        .component("YourScreensHost")
        .unwrap_or_else(|| panic!("{diagnostics:?}"));
    let ui = def.create().unwrap();
    // Taller than the app's window: what is scrolled away is not seen.
    ui.window().set_size(PhysicalSize::new(1240, 1600));
    ui.show().unwrap();
    go(&ui, screen);
    ui
}

fn go(ui: &ComponentInstance, screen: &str) {
    ui.set_global_property(
        "YourScreens",
        "current",
        Value::String(SharedString::from(screen)),
    )
    .unwrap();
}

fn current(ui: &ComponentInstance) -> String {
    match ui.get_global_property("YourScreens", "current").unwrap() {
        Value::String(s) => s.to_string(),
        other => panic!("{other:?}"),
    }
}

fn all(ui: &ComponentInstance, label: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui, label).collect()
}

fn one(ui: &ComponentInstance, label: &str) -> ElementHandle {
    let mut found = all(ui, label);
    assert_eq!(found.len(), 1, "{label}");
    found.remove(0)
}

fn shown(ui: &ComponentInstance, label: &str) -> bool {
    !all(ui, label).is_empty()
}

fn press(ui: &ComponentInstance, label: &str) {
    one(ui, label).invoke_accessible_default_action();
}

fn key(ui: &ComponentInstance, k: impl Into<SharedString>) {
    let text: SharedString = k.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

#[test]
fn each_step_of_the_variant_path_opens_the_next_and_comes_back() {
    let ui = at("variant-path", "your-variants-grid");
    assert!(!shown(&ui, ONE), "the list is closed at first");
    press(&ui, CELL);
    assert!(shown(&ui, ONE), "the cell opens its list");
    press(&ui, ONE);
    assert_eq!(current(&ui), "your-variants-wallet");
    assert!(shown(&ui, "Variant 1, 26,280-block wait (164 to 201 days)"));
    press(&ui, "All refuges");
    assert_eq!(current(&ui), "your-variants-grid");
    assert!(shown(&ui, ONE), "back at the grid the list is still open");
    key(&ui, Key::Escape);
    assert!(!shown(&ui, ONE), "Esc closes the list");
    assert_eq!(current(&ui), "your-variants-grid");
}

#[test]
fn the_variant_path_works_by_keyboard_alone() {
    let ui = at("variant-keys", "your-variants-grid");
    // Tab to the third stacked cell: Origin, Epoch I, Epoch II.
    for _ in 0..3 {
        key(&ui, Key::Tab);
    }
    key(&ui, Key::Return);
    assert!(shown(&ui, ONE), "Enter on the cell opens its list");
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(current(&ui), "your-variants-wallet");
    assert!(shown(&ui, "Variant 1, 26,280-block wait (164 to 201 days)"));
    // The consent takes the focus and goes away: Esc still goes back.
    press(&ui, "Receive");
    press(&ui, BOX_ONE);
    press(&ui, BOX_TWO);
    press(&ui, "Show the address");
    // The turns an event loop takes, in the app's order: what changed is heard
    // while the consent is still there; then what is new is made, the timer
    // fires and what it changed is heard.
    slint::platform::update_timers_and_animations();
    for _ in 0..3 {
        assert!(shown(&ui, ADDRESS));
        mock_elapsed_time(std::time::Duration::from_millis(100));
        slint::platform::update_timers_and_animations();
    }
    key(&ui, Key::Escape);
    assert_eq!(current(&ui), "your-variants-grid");
    key(&ui, Key::Escape);
    assert!(!shown(&ui, ONE), "Esc closes the list");
    // The focus is back on the cell: Enter opens the same list again.
    key(&ui, Key::Return);
    assert!(shown(&ui, ONE));
}

#[test]
fn the_list_folds_the_empty_variants_into_one_line() {
    let ui = at("variant-fold", "your-variants-list");
    assert!(shown(&ui, "14 variants hold no coins"));
    assert!(!shown(&ui, "13 more hold no coins"));
    press(&ui, "Show all 17 ›");
    assert!(shown(&ui, "13 more hold no coins"));
    assert!(shown(
        &ui,
        "Variant 4, 17,520-block wait (109 to 134 days), No coins yet, 0.00 BTC, Empty"
    ));
    press(&ui, "Show fewer");
    assert!(shown(&ui, "14 variants hold no coins"));
    go(&ui, "your-variants-wallet");
    press(&ui, "14 hold no coins ⌄");
    assert!(shown(
        &ui,
        "Variant 4, 17,520-block wait (109 to 134 days), 0.00 BTC, Empty"
    ));
}

/// `rw-studio-variants-tab-scroll`: each control the keyboard reaches, below
/// the fold or above it, is wholly in view with its focus ring (4 px around).
#[test]
fn a_control_below_the_fold_comes_into_view_by_keyboard() {
    const TALL: f32 = 560.0;
    let ui = at("variant-tab", "your-variants-main-wallet");
    ui.window().set_size(PhysicalSize::new(960, TALL as u32));
    let settle = || {
        for _ in 0..5 {
            mock_elapsed_time(std::time::Duration::from_millis(100));
            slint::platform::update_timers_and_animations();
        }
    };
    let cut = |label: &str| match all(&ui, label).first() {
        None => true,
        Some(e) => {
            let y = e.absolute_position().y;
            y < 4.0 || y + e.size().height > TALL - 4.0
        }
    };
    settle();
    assert!(cut("Copy"), "Copy starts below the fold");
    // In Tab's order.
    let order = [
        "All refuges",
        "Rainy-day refuge",
        "Recheck balance",
        "Receive",
        "Send",
        CHIP_MAIN,
        "Variant 1, 26,280-block wait (164 to 201 days), 0.30 BTC, Funded",
        "Variant 15, no wait, 0.10 BTC, Open to heir",
        "14 hold no coins ⌄",
        "Refresh the wait",
        "Move forward",
        "Copy",
    ];
    let mut bad = vec![];
    for label in order {
        key(&ui, Key::Tab);
        settle();
        if cut(label) {
            bad.push(format!("Tab: {label}"));
        }
    }
    for label in order.iter().rev().skip(1) {
        key(&ui, Key::Backtab);
        settle();
        if cut(label) {
            bad.push(format!("Shift+Tab: {label}"));
        }
    }
    assert_eq!(bad, Vec::<String>::new());
}

#[test]
fn a_switched_off_action_says_why() {
    let ui = at("variant-off", "your-variants-no-wait");
    let why = "Variant 15 has no wait, so there is no wait to start again.";
    let refresh = one(&ui, "Refresh the wait");
    assert_eq!(refresh.accessible_enabled(), Some(false));
    assert_eq!(refresh.accessible_description().unwrap_or_default(), why);
    assert!(shown(&ui, why), "the reason is on the screen");
    assert_ne!(one(&ui, "Move forward").accessible_enabled(), Some(false));
    go(&ui, "your-variants-empty");
    assert!(shown(
        &ui,
        "Variant 4 holds no coins, so there is no wait to start again."
    ));
    assert_eq!(all(&ui, "Variant 4 holds no coins to move.").len(), 2);
    for label in [
        "Refresh the wait",
        "Move forward",
        "Move them into the main wallet",
    ] {
        assert_eq!(one(&ui, label).accessible_enabled(), Some(false), "{label}");
    }
}

#[test]
fn no_address_shows_before_both_ticks() {
    let ui = at("variant-ticks", "your-variants-wallet");
    assert!(!shown(&ui, ADDRESS));
    press(&ui, "Receive");
    for label in [BOX_ONE, BOX_TWO] {
        assert!(!shown(&ui, ADDRESS));
        assert_eq!(
            one(&ui, "Show the address").accessible_enabled(),
            Some(false)
        );
        press(&ui, "Show the address");
        assert!(!shown(&ui, ADDRESS));
        press(&ui, label);
    }
    assert_eq!(
        one(&ui, "Show the address").accessible_enabled(),
        Some(true)
    );
    assert!(!shown(&ui, ADDRESS));
    press(&ui, "Show the address");
    assert!(shown(&ui, ADDRESS));
    // The main wallet's address needs no consent.
    press(&ui, CHIP_MAIN);
    assert!(shown(&ui, ADDRESS));
}

#[test]
fn the_consent_is_asked_again_after_leaving() {
    let ui = at("variant-again", "your-variants-wallet");
    let consent = |ui: &ComponentInstance| {
        press(ui, "Receive");
        press(ui, BOX_ONE);
        press(ui, BOX_TWO);
        press(ui, "Show the address");
        assert!(shown(ui, ADDRESS));
    };
    let asks = |ui: &ComponentInstance| {
        assert!(!shown(ui, ADDRESS));
        press(ui, "Receive");
        assert_eq!(
            one(ui, "Show the address").accessible_enabled(),
            Some(false)
        );
        press(ui, "Cancel");
        assert!(!shown(ui, ADDRESS));
    };
    consent(&ui);
    // Another wallet and back.
    press(&ui, CHIP_MAIN);
    press(&ui, CHIP_ONE);
    asks(&ui);
    consent(&ui);
    // The screen left and come to again.
    go(&ui, "your-variants-grid");
    assert!(shown(&ui, CELL), "the grid is what shows");
    go(&ui, "your-variants-wallet");
    asks(&ui);
    consent(&ui);
    // Receive pressed again on the same screen.
    press(&ui, "Receive");
    assert!(!shown(&ui, ADDRESS));
}
