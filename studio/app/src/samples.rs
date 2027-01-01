//! Made-up data for every screen: the app's own sample wallets and no node.
//! The numbers and names are those of the app's picture gallery
//! (`crates/mr-gui/examples/appearance_gallery.rs`).

use mr_gui::shell;
use mr_gui::ui::{
    ActionBridge, AppWindow, BalanceBridge, CreateBridge, HelpBridge, KitsBridge, NodeBridge,
    OverviewBridge, PolicyBridge, RestoreBridge, Route, SaveLoadBridge, SendBridge, ShellBridge,
    YourScreens,
};
use slint::ComponentHandle;

fn multi_read(
    names: &[&str],
    funded: &[(usize, u64, u64)],
) -> refugium_view::dashboard::grid::GridRead {
    use refugium_view::balance::FirstEpoch;
    use refugium_view::dashboard::grid::{GridCoin, GridRead, GridWallet};
    use refugium_view::epoch::EpochValues;
    let tip = 1_302_560_i64;
    let mut wallets = vec![];
    for k in 0..names.len() {
        for e in 0..3_u64 {
            let h = tip + 52_560 * (e as i64 - 1) + 1_000 * k as i64;
            let digits = h.to_string();
            let mut h_text = String::new();
            for (i, ch) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i).is_multiple_of(3) {
                    h_text.push(',');
                }
                h_text.push(ch);
            }
            wallets.push(GridWallet {
                descriptor: String::new(),
                k,
                e,
                s: 0,
                label: format!(
                    "member ({e}, 0) [card 0011aabb]: chain 0, change chain 1; @0 any time; @1 from height {h_text} (estimated between 2034-11-27 and 2035-05-26); shape {k} (id 0102030{k})"
                ),
                coins: funded
                    .iter()
                    .filter(|f| f.0 == k && f.1 == e)
                    .map(|f| GridCoin {
                        before: None,
                        sats: f.2,
                        confirmations: 10,
                        time: None,
                        txid: format!("{:064x}", k * 10 + e as usize),
                        vout: 0,
                    })
                    .collect(),
            });
        }
    }
    GridRead {
        refuges: names.iter().map(|n| (*n).to_owned()).collect(),
        wallets,
        epochs: EpochValues {
            blocks: tip as u64,
            mediantime: 1_893_456_000,
            d: vec![FirstEpoch::Epoch(1); names.len()],
            o: vec![FirstEpoch::Epoch(1); names.len()],
            limit: vec![],
            time_axis: vec![],
        },
        set_id: "2137a84b584e5429".to_owned(),
        // Every coin of the sample is in `wallets`.
        complete: true,
        roles_known: true,
    }
}

fn sample_plate_kits(app: &AppWindow) {
    use mr_gui::ui::{CrKit, CrTile, CreateBridge, RestoreBridge};
    let create = app.global::<CreateBridge>();
    let restore = app.global::<RestoreBridge>();
    let set_id = "2137a84b584e5429";
    create.set_set_id(set_id.into());
    restore.set_set_id(set_id.into());
    restore.set_s5_text("The entered plates belong to this Refugium.".into());
    restore.set_key_entry_count(2);
    create.set_plates_total("6 plates across 2 kits".into());
    let kits = ["Creator’s kit", "Recovery kit"].map(|title| CrKit {
        title: title.into(),
        count_line: "1 Refugium card · 1 seed plate · 1 key plate".into(),
        tiles: slint::ModelRc::new(slint::VecModel::from(vec![
            CrTile {
                kind: 0,
                label: "Refugium card".into(),
                mark: "MR1".into(),
            },
            CrTile {
                kind: 1,
                label: "Seed plate".into(),
                mark: "Seed A".into(),
            },
            CrTile {
                kind: 2,
                label: "Key plate".into(),
                mark: "MK1".into(),
            },
        ])),
        ..Default::default()
    });
    create.set_kit_cards(slint::ModelRc::new(slint::VecModel::from(Vec::from(kits))));
}

/// The dashboard's two refuges with coins in two wallets.
fn sample_dashboard(app: &AppWindow) {
    let balance = app.global::<BalanceBridge>();
    balance.set_balance_title("Family Refugium".into());
    balance.set_has_sums(true);
    balance.set_total_line("Total in this Refugium: 0.85000000 sBTC".into());
    balance.set_total_head("Total in this Refugium".into());
    balance.set_total_figure("0.85000000 sBTC".into());
    balance.set_total_tail("".into());
    app.global::<NodeBridge>().set_synced(true);
    balance.set_enter_label("".into());
    balance.set_read_line("Illustrative signet read".into());
    balance.set_header_receive_needs("".into());
    let mut read = multi_read(
        &["Family reserve", "Continuity"],
        &[(0, 1, 60_000_000), (1, 1, 25_000_000)],
    );
    for wallet in &mut read.wallets {
        if wallet.k == 1 {
            wallet.label = wallet.label.replace(
                "@1 from height",
                "@1 each UTXO's confirmation + 52,560 blocks; @1 from height",
            );
        }
    }
    mr_gui::grid_round::show(app, Some(&read));
}

fn sample_wallet(app: &AppWindow) {
    let shell = app.global::<ShellBridge>();
    shell.set_wallet_body(true);
    shell.set_wallet_k(0);
    shell.set_wallet_e(1);
    shell.set_wallet_heading("Family reserve · Epoch I".into());
    shell.set_wallet_total("0.60000000 sBTC".into());
    shell.set_wallet_visual(true);
    shell.set_wallet_numeral("I".into());
    shell.set_wallet_tile_caption("15 December 2030".into());
    shell.set_wallet_subtitle_full("Opens by date".into());
    use mr_gui::ui::{WalletActivity, WalletControl, WalletWho};
    let model = |controls: Vec<WalletControl>| slint::ModelRc::new(slint::VecModel::from(controls));
    let controls: Vec<_> = ["Receive", "Send", "Refresh the wait", "Move forward"]
        .into_iter()
        .enumerate()
        .map(|(i, label)| WalletControl {
            idx: i as i32,
            label: label.into(),
            enabled: i != 2,
            line: if i == 2 {
                "This wallet opens by date."
            } else {
                ""
            }
            .into(),
            ..Default::default()
        })
        .collect();
    shell.set_wallet_action_controls(model(controls[2..].to_vec()));
    shell.set_wallet_controls(model(controls));
    shell.set_wallet_who(slint::ModelRc::new(slint::VecModel::from(vec![
        WalletWho {
            who: "Owner".into(),
            when: "Any time".into(),
        },
        WalletWho {
            who: "Heir".into(),
            when: "From 15 December 2030".into(),
        },
    ])));
    shell.set_wallet_activity_heading("Activity".into());
    shell.set_wallet_activity(slint::ModelRc::new(slint::VecModel::from(vec![
        WalletActivity {
            what: "Deposit".into(),
            when: "10 confirmations".into(),
            received: true,
            amount: "0.60000000 sBTC".into(),
            opens: "15 December 2030".into(),
            ..Default::default()
        },
    ])));
}

fn sample_move_forward(app: &AppWindow) {
    let a = app.global::<ActionBridge>();
    a.set_title("Move forward".into());
    a.set_lead("Move all confirmed coins from Family reserve, Epoch I to Epoch II.".into());
    a.set_has_view(true);
    a.set_has_picture(true);
    a.set_pic_before_head("Before, in Epoch I".into());
    a.set_pic_before(mr_gui::ui::PicTile {
        big: "I".into(),
        ..Default::default()
    });
    a.set_pic_before_caption("Calendar date · 2030-12-15".into());
    a.set_pic_after_head("After, in Epoch II".into());
    a.set_pic_after(mr_gui::ui::PicTile {
        big: "II".into(),
        ..Default::default()
    });
    a.set_pic_after_caption("Calendar date · 2031-12-15".into());
    a.set_pic_into_refuge("Family reserve".into());
    a.set_pic_into_epoch("Epoch II".into());
    a.set_pic_into_amount("0.60000000 sBTC".into());
    a.set_transfer_inputs("0.60000000 sBTC".into());
    a.set_transfer_output("0.59999600 sBTC (estimated)".into());
    a.set_fee("2".into());
}

fn sample_action(app: &AppWindow, route: Route, title: &str) {
    let a = app.global::<ActionBridge>();
    a.set_title(title.into());
    a.set_lead(
        if route == Route::RoundRefresh {
            "Send the confirmed coins back to this wallet to restart their wait."
        } else {
            "Move confirmed coins from the variant into the main wallet at this epoch."
        }
        .into(),
    );
    a.set_has_picture(route == Route::RoundRefresh);
    if route == Route::RoundRefresh {
        a.set_pic_before_head("Current wait".into());
        a.set_pic_after_head("After confirmation".into());
        a.set_pic_before(mr_gui::ui::PicTile {
            ring: true,
            big: "6".into(),
            small: "of 12 months".into(),
            left: "left".into(),
            ..Default::default()
        });
        a.set_pic_after(mr_gui::ui::PicTile {
            ring: true,
            arc_full: true,
            big: "12".into(),
            small: "of 12 months".into(),
            left: "left".into(),
            ..Default::default()
        });
        a.set_pic_before_caption("Existing deposit".into());
        a.set_pic_after_caption("New deposit in the same wallet".into());
    }
    a.set_has_view(true);
    a.set_box_heading(refugium_view::action::BOX_HEADING.into());
    a.set_box_lines(slint::ModelRc::new(slint::VecModel::from(vec![
        refugium_view::action::BOX_LINE_1.into(),
        refugium_view::action::BOX_LINE_3.into(),
    ])));
}

/// The route of a Slint route name (`create-setup`).
fn route_named(name: &str) -> Option<refugium_view::route::Route> {
    refugium_view::route::Route::ALL.into_iter().find(|r| {
        // The Debug name of the generated enum: CreateSetup.
        let d = format!("{:?}", shell::to_ui(*r));
        let mut k = String::new();
        for (i, c) in d.chars().enumerate() {
            if c.is_ascii_uppercase() && i > 0 {
                k.push('-');
            }
            k.push(c.to_ascii_lowercase());
        }
        k.replace('_', "-") == name
    })
}

/// What is shown: the screen of yours, else the route's name in the Slint source.
pub fn route_name(app: &AppWindow) -> String {
    let yours = app.global::<YourScreens>().get_current();
    if !yours.is_empty() {
        return yours.to_string();
    }
    let d = format!("{:?}", app.global::<ShellBridge>().get_route());
    let mut k = String::new();
    for (i, c) in d.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            k.push('-');
        }
        k.push(c.to_ascii_lowercase());
    }
    k.replace('_', "-")
}

/// A state to reach: global, property, value.
pub type Need = (String, String, String);

/// No screen of yours is shown, and there is none to go back to.
fn leave_yours(app: &AppWindow) {
    let y = app.global::<YourScreens>();
    y.set_current("".into());
    y.set_back_1("".into());
    y.set_back_2("".into());
    y.set_back_3("".into());
    y.set_back_4("".into());
    y.set_back_5("".into());
    y.set_back_6("".into());
    y.set_back_7("".into());
    y.set_back_8("".into());
}

/// What a screen shows also depends on where one was before: the app keeps a
/// Create setup, an open profile and the like. These are the screens the
/// drawing check also comes to a screen from, each with words that show only
/// so, and they are drawn before it, in this order.
const EARLIER: [(&str, &[&str]); 10] = [
    // The plates of a Build my own setup's people, after a preset was chosen.
    ("create-setup/own-step-2", &["create-setup/step-2"]),
    // A preset's Seeds step while Build my own has a refuge with no path.
    (
        "create-setup/step-3",
        &["create-setup/step-2", "create-setup/own-step-2"],
    ),
    // Build my own's Refuges step for the people of a preset.
    ("create-setup/own-step-3", &["create-setup/step-3"]),
    (
        "create-setup/step-4",
        &[
            "create-setup/step-2",
            "create-setup/own-step-2",
            "create-setup/step-3",
            "create-setup/own-step-3",
        ],
    ),
    // Build my own's Seeds step with seeds to show.
    ("create-setup/own-step-4", &["create-setup/step-2"]),
    // The Mint step of a setup with several refuges.
    (
        "create-setup/own-step-5",
        &[
            "create-setup/step-2",
            "create-setup/own-step-2",
            "create-setup/step-3",
            "create-setup/own-step-3",
            "create-setup/step-4",
            "create-setup/own-step-4",
        ],
    ),
    // The overview with work in Create that is not saved.
    ("create-setup/overview-page", &["create-setup/own-step-6-c"]),
    // The rail beside a page, once a profile is open.
    ("rail-settings", &["rail-signers"]),
    ("finding-your-way", &["rail-kits"]),
    // Move forward over the wallet's timeline.
    ("round-move-forward", &["wallet"]),
];

/// The screens a screen is also drawn after.
pub fn earlier(id: &str) -> &'static [&'static str] {
    (EARLIER.iter()).find(|e| e.0 == id).map_or(&[], |e| e.1)
}

/// Close every dialog, then go to a route with sample data, or show a screen of
/// yours, then reach the states. The message names a state Studio has no way to
/// set, or a screen there is not.
pub fn go(
    app: &AppWindow,
    session: &shell::Installed,
    project: &studio_engine::Project,
    route: &str,
    needs: &[Need],
) -> Result<(), String> {
    // Both are asked first: an id that is neither changes nothing.
    let to = route_named(route);
    let yours = if to.is_none() && !route.is_empty() {
        Some(studio_engine::yours::shown_route(project, route).map_err(|e| e.0)?)
    } else {
        None
    };
    close_all(app);
    if let Some(y) = yours {
        app.global::<YourScreens>().set_current(y.into());
    } else if to.is_none() {
        // A dialog of no route of its own stands over the program's screen: a
        // screen of yours would cover it.
        leave_yours(app);
    }
    if let Some(r) = to {
        leave_yours(app);
        let ui = shell::to_ui(r);
        let sh = app.global::<ShellBridge>();
        if r.needs_profile() && session.view.borrow().active_profile().is_none() {
            app.invoke_open_profile(0);
        }
        if r == refugium_view::route::Route::Start {
            app.invoke_switch_profile();
        }
        sh.invoke_navigate(ui);
        if sh.get_route() != ui {
            sh.set_route(ui);
        }
        match ui {
            Route::Dashboard => sample_dashboard(app),
            Route::Wallet => {
                sample_dashboard(app);
                sample_wallet(app);
            }
            Route::RoundMoveForward => {
                sample_dashboard(app);
                sample_move_forward(app);
            }
            Route::RoundRefresh => sample_action(app, ui, "Refresh the wait"),
            Route::RoundMoveIn => sample_action(app, ui, "Move into this wallet"),
            Route::RailPlates => sample_plate_kits(app),
            Route::CreateSetup => {
                app.global::<OverviewBridge>().set_open(false);
                app.global::<CreateBridge>().set_bmo(false);
            }
            _ => {}
        }
    }
    if needs.iter().any(|n| n.0 == "CreateBridge" && n.1 == "step") {
        create_step(app, needs);
    }
    // The work Studio began to show a step is not the holder's: no other screen
    // speaks of it.
    let r = app.global::<ShellBridge>().get_route();
    if ![Route::CreateSetup, Route::Restore].contains(&r) {
        let save = app.global::<SaveLoadBridge>();
        save.set_work_held(false);
        save.set_save_line("".into());
        save.set_file_line("".into());
    }
    for (g, p, v) in needs {
        set(app, g, p, v)
            .ok_or_else(|| format!("Studio can't show this by itself yet: {g}.{p}"))?;
    }
    sample_words(app, needs);
    Ok(())
}

/// Get Create to a step with its own words, as far as the app lets it.
fn create_step(app: &AppWindow, needs: &[Need]) {
    use slint::Model;
    let b = app.global::<CreateBridge>();
    let has = |p: &str, v: &str| needs.iter().any(|n| n.1 == p && n.2 == v);
    let step: i32 = needs
        .iter()
        .find(|n| n.1 == "step")
        .and_then(|n| n.2.parse().ok())
        .unwrap_or(1);
    // The overview stands over the steps of an opened item.
    app.global::<OverviewBridge>().set_open(false);
    if b.get_step() != 1 {
        let _ = b.invoke_open_step(1);
    }
    if step > 1 {
        let own = has("bmo", "true");
        let pick = b.get_presets().iter().find(|p| {
            let t = p.title.to_lowercase();
            t.contains("build") == own
        });
        if let Some(p) = pick {
            b.invoke_choose_preset(p.name);
        }
        for n in 2..=step {
            if !b.invoke_open_step(n) {
                break;
            }
        }
    }
    if step > 1 && b.get_step() != step {
        // The sample is held at an earlier step; the page still says its own words.
        use refugium_view::create::{menu, texts};
        let i = usize::try_from(step - 1).unwrap_or(0);
        let n = step.to_string();
        let intro = match step {
            2 => menu::BMO_INTRO_2,
            3 => menu::BMO_INTRO_3,
            5 => menu::BMO_INTRO_5,
            _ => texts::PAGE_INTROS
                .get(i)
                .filter(|_| step == 4)
                .copied()
                .unwrap_or(""),
        };
        let title = menu::BMO_PAGE_TITLES.get(i).copied().unwrap_or("");
        b.set_page_title(title.into());
        b.set_page_intro(intro.into());
        b.set_kicker(menu::BMO_KICKER.replace("<n>", &n).into());
        b.set_kicker_spoken(menu::BMO_KICKER_SPOKEN.replace("<n>", &n).into());
        sample_bar(&b, step, has("bmo", "true"));
        // The wallet sitting goes on by itself: no button.
        b.set_bar_show_primary(!has("wallet-sitting", "true"));
    }
    let rail: Vec<_> = b
        .get_rail()
        .iter()
        .map(|mut r| {
            r.current = r.number == step;
            r.open = r.open || r.number <= step;
            r
        })
        .collect();
    b.set_rail(slint::ModelRc::new(slint::VecModel::from(rail)));
    app.global::<OverviewBridge>().set_open(false);
}

/// The bottom bar as it stands at a step with everything before it done.
fn sample_bar(b: &CreateBridge, step: i32, own: bool) {
    use refugium_view::create::{OPEN_YOUR_REFUGIUM, menu, texts};
    let title = |n: i32| {
        (usize::try_from(n - 1).ok())
            .and_then(|i| menu::BMO_STEP_TITLES.get(i).copied())
            .unwrap_or("")
    };
    let before = u8::try_from(step - 1).unwrap_or(1);
    b.set_bar_back_label(texts::back_to(before, title(step - 1)).into());
    b.set_bar_back_to(step - 1);
    // Mint is step 5's on Build my own, step 4's on the named setups.
    let (label, to) = match step {
        6 => (OPEN_YOUR_REFUGIUM.to_owned(), -1),
        5 if own => ("Mint".to_owned(), 0),
        4 if !own => ("Mint".to_owned(), 0),
        _ => (format!("Continue to {}", title(step + 1)), step + 1),
    };
    b.set_bar_show_primary(true);
    b.set_bar_primary_label(label.into());
    b.set_bar_primary_to(to);
    b.set_bar_primary_enabled(true);
    b.set_bar_save_secondary(false);
    b.set_bar_mint_secondary(false);
    b.set_bar_reason("".into());
}

/// Words for the screens that are empty until there is work of the holder's own.
fn sample_words(app: &AppWindow, needs: &[Need]) {
    use refugium_view::create::texts as ct;
    use refugium_view::saveload::texts as st;
    use refugium_view::wallet::picker;
    let on = |g: &str, p: &str| needs.iter().any(|n| n.0 == g && n.1 == p && n.2 != "false");
    let list = |v: &[&str]| -> slint::ModelRc<slint::SharedString> {
        let v: Vec<slint::SharedString> = v.iter().map(|s| (*s).into()).collect();
        slint::ModelRc::new(slint::VecModel::from(v))
    };
    let file = "Family Refugium";
    let o = app.global::<OverviewBridge>();
    let minted = on("OverviewBridge", "minted-open");
    if minted || on("OverviewBridge", "open") {
        let title = if minted { st::FH_02 } else { st::FH_01 };
        o.set_title(title.replace("<file name>", file).into());
        o.set_minted(minted);
        o.set_refugium_title(st::FH_03.into());
        o.set_refugium_line("2 people . epoch length 52,560 blocks (31,536,000 seconds)".into());
        o.set_refugium_edit_enabled(true);
        o.set_add_enabled(!minted);
        o.set_check_enabled(true);
        o.set_mint_enabled(!minted);
        o.set_minted_line(if minted { st::FH_24 } else { "" }.into());
        o.set_continue_label("Continue at Cards".into());
        o.set_continue_enabled(true);
        o.set_restore_enabled(true);
        o.set_addendum_label(st::FH_25.into());
        o.set_addendum_enabled(true);
        o.set_addendum_line("".into());
        let rows: Vec<mr_gui::ui::OvRow> = ["Family reserve", "Savings"]
            .iter()
            .map(|n| mr_gui::ui::OvRow {
                text: (*n).into(),
                name: (*n).into(),
                edit_enabled: !minted,
                rename_enabled: !minted,
                delete_enabled: !minted,
                ..Default::default()
            })
            .collect();
        o.set_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
    if on("OverviewBridge", "add-open") {
        o.set_add_title(st::FH_11.into());
        o.set_add_next_label("Next".into());
        o.set_add_next_enabled(true);
    }
    if on("OverviewBridge", "delete-question") {
        let q = st::FH_17
            .replace("<name>", "Savings")
            .replace("<file name>", file);
        o.set_delete_question(q.into());
        o.set_delete_label("Delete Savings".into());
    }
    if on("BalanceBridge", "picker-open") {
        let b = app.global::<BalanceBridge>();
        b.set_picker_title(picker::TITLE.into());
        b.set_picker_lead(picker::LEAD.into());
        b.set_picker_cancel(picker::CANCEL.into());
        let rows: Vec<mr_gui::ui::PickerItem> = [
            (
                "Family reserve",
                "Epoch II: your heirs can spend from 2031-12-15.",
                2,
            ),
            (
                "Savings",
                "Your heirs can spend 12 months after the deposit.",
                1,
            ),
        ]
        .iter()
        .map(|(name, text, kind)| mr_gui::ui::PickerItem {
            text: (*text).into(),
            label: format!("{name}. {text}").into(),
            refuge: (*name).into(),
            kind: *kind,
            enabled: true,
            ..Default::default()
        })
        .collect();
        b.set_picker_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
    if on("PolicyBridge", "save-open") {
        let policy = app.global::<PolicyBridge>();
        policy.set_save_field_label(refugium_view::create::SAVE_FIELD_LABEL.into());
        policy.set_save_path("/home/you/2137a84b584e5429-r1e1s0.json".into());
    }
    if on("KitsBridge", "save-open") {
        let k = app.global::<KitsBridge>();
        k.set_save_field_label(refugium_view::create::SAVE_FIELD_LABEL.into());
        let page = refugium_view::kits::files::page_file_name("2137a84b584e5429", "Heir");
        k.set_save_path(format!("/home/you/{page}").into());
    }
    let c = app.global::<CreateBridge>();
    c.set_ready_shown(false);
    if on("CreateBridge", "public-kit-open") {
        c.set_public_kit_title("Heir's public kit".into());
        let rows = [
            "Refugium card",
            "Key record @0",
            "Mint-issued seat check @0",
        ];
        let rows: Vec<mr_gui::ui::CrPublicRecord> = rows
            .iter()
            .map(|l| mr_gui::ui::CrPublicRecord {
                label: (*l).into(),
                value: "(sample: the record's own characters stand here)".into(),
            })
            .collect();
        c.set_public_kit_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
    let last = needs.iter().any(|n| n.1 == "step" && n.2 == "6") && on("CreateBridge", "bmo");
    if on("CreateBridge", "walk-open") {
        c.set_walk_title("Signing devices".into());
        c.set_walk_text("Register each wallet on the devices that sign for it.".into());
        c.set_walk_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            mr_gui::ui::CrWalkRow {
                text: "Family reserve, Epoch I".into(),
                buttons: list(&["Show the file", "Done"]),
            },
        ])));
        c.set_walk_buttons(list(&["Continue"]));
        c.set_print_kit_notes_label("Print the kit notes".into());
    } else if last && !on("CreateBridge", "kits-open") {
        c.set_ready_shown(true);
        c.set_ready_title(ct::READY_TITLE.into());
        c.set_ready_line(ct::READY_LINE.into());
    }
}

fn close_all(app: &AppWindow) {
    app.global::<CreateBridge>().set_public_kit_open(false);
    for (g, p) in [
        ("CreateBridge", "sitting-guide-open"),
        ("CreateBridge", "close-asking"),
        ("CreateBridge", "save-open"),
        ("CreateBridge", "kits-open"),
        ("CreateBridge", "walk-open"),
        ("CreateBridge", "wallet-sitting"),
        ("SaveLoadBridge", "save-open"),
        ("SaveLoadBridge", "open-open"),
        ("SaveLoadBridge", "list-open"),
        ("SaveLoadBridge", "open-question-saved"),
        ("OverviewBridge", "minted-open"),
        ("OverviewBridge", "add-open"),
        ("OverviewBridge", "open"),
        ("HelpBridge", "explainer-open"),
        ("HelpBridge", "off-open"),
        ("BalanceBridge", "picker-open"),
        ("SendBridge", "save-open"),
        ("ActionBridge", "save-open"),
        ("KitsBridge", "save-open"),
        ("PolicyBridge", "save-open"),
    ] {
        set(app, g, p, "false");
    }
    for (g, p) in [
        ("SaveLoadBridge", "delete-question"),
        ("SaveLoadBridge", "mint-question"),
        ("SaveLoadBridge", "open-question"),
        ("OverviewBridge", "delete-question"),
    ] {
        set(app, g, p, "");
    }
}

/// Set one state; None when Studio has no setter for it.
fn set(app: &AppWindow, g: &str, p: &str, v: &str) -> Option<()> {
    let on = v == "true";
    let n = v.parse::<i32>().unwrap_or(0);
    let s = || -> slint::SharedString {
        if v.is_empty() {
            "".into()
        } else {
            "A sample question stands here.".into()
        }
    };
    let c = app.global::<CreateBridge>();
    let l = app.global::<SaveLoadBridge>();
    let o = app.global::<OverviewBridge>();
    let h = app.global::<HelpBridge>();
    match (g, p) {
        ("CreateBridge", "step") => c.set_step(n),
        ("CreateBridge", "bmo") => c.set_bmo(on),
        ("CreateBridge", "wallet-sitting") => c.set_wallet_sitting(on),
        ("CreateBridge", "kits-open") => c.set_kits_open(on),
        ("CreateBridge", "walk-open") => c.set_walk_open(on),
        ("CreateBridge", "save-open") => c.set_save_open(on),
        ("CreateBridge", "sitting-guide-open") => c.set_sitting_guide_open(on),
        ("CreateBridge", "close-asking") => c.set_close_asking(on),
        ("CreateBridge", "public-kit-open") => c.set_public_kit_open(on),
        ("RestoreBridge", "step") => app.global::<RestoreBridge>().set_step(n),
        ("SaveLoadBridge", "save-open") => l.set_save_open(on),
        ("SaveLoadBridge", "open-open") => l.set_open_open(on),
        ("SaveLoadBridge", "list-open") => l.set_list_open(on),
        ("SaveLoadBridge", "delete-question") => l.set_delete_question(s()),
        ("SaveLoadBridge", "mint-question") => l.set_mint_question(s()),
        ("SaveLoadBridge", "open-question") => l.set_open_question(s()),
        ("SaveLoadBridge", "open-question-saved") => l.set_open_question_saved(on),
        ("OverviewBridge", "open") => o.set_open(on),
        ("OverviewBridge", "minted-open") => o.set_minted_open(on),
        ("OverviewBridge", "add-open") => o.set_add_open(on),
        ("OverviewBridge", "delete-question") => o.set_delete_question(s()),
        ("HelpBridge", "explainer-open") => h.set_explainer_open(on),
        ("HelpBridge", "off-open") => h.set_off_open(on),
        ("BalanceBridge", "picker-open") => app.global::<BalanceBridge>().set_picker_open(on),
        ("SendBridge", "save-open") => app.global::<SendBridge>().set_save_open(on),
        ("ActionBridge", "save-open") => app.global::<ActionBridge>().set_save_open(on),
        ("KitsBridge", "save-open") => app.global::<KitsBridge>().set_save_open(on),
        ("PolicyBridge", "save-open") => app.global::<PolicyBridge>().set_save_open(on),
        _ => return None,
    }
    Some(())
}
