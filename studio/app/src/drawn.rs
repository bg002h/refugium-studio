//! `mr-studio-app --drawn`: the wallet's screens drawn where nobody sees them,
//! with no window and no display, and what each text on them looks like. The
//! engine asks it after an edit (`studio_engine::drawn`), one JSON line for
//! each question, and holds the answer against the one before.

use std::io::BufRead;
use std::rc::Rc;

use mr_gui::ui::{AppWindow, Theme};
use serde_json::{Value, json};
use slint::ComponentHandle;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use studio_engine::Project;
use studio_engine::slint_tree::Tree;

use crate::pos::{Map, Read};
use crate::{NoClipboard, samples, say};

/// The size the app opens with.
const SIZE: (u32, u32) = (1240, 640);

pub fn run(project: &Project) -> Result<(), Box<dyn std::error::Error>> {
    let window = mr_gui::screenshot::headless_window()?;
    for line in std::io::stdin().lock().lines() {
        let Ok(v) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        if let Err(e) = answer(project, &window, &v) {
            say(json!({"ev": "problem", "text": e.to_string()}));
        }
        say(json!({"ev": "done"}));
    }
    Ok(())
}

fn answer(
    project: &Project,
    window: &MinimalSoftwareWindow,
    v: &Value,
) -> Result<(), Box<dyn std::error::Error>> {
    // The source as it is now: a window of its own for every question.
    let map = Map::new(project, Tree::load(project)?);
    let app = AppWindow::new()?;
    let session = mr_gui::shell::install_round_with_clipboard(
        &app,
        refugium_view::fixtures::profiles(),
        mr_gui::screenshot::no_node(),
        Rc::new(mr_gui::clock::InstantClock::new()),
        Rc::new(NoClipboard::default()),
    );
    app.show()?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let needs = |screen: &Value| -> Vec<samples::Need> {
        list(&screen["needs"])
            .iter()
            .map(|n| (s(&n["global"]), s(&n["prop"]), s(&n["value"])))
            .collect()
    };
    // What a copy of a screen starts from, as the window's app says it.
    let from = &v["seen"];
    if from.is_object() {
        samples::go(&app, &session, project, &s(&from["route"]), &needs(from))?;
        mr_gui::screenshot::capture(window, (1240, 1240), 1.0);
        say(crate::all_seen(&map, &app, &from["id"], &json!("")));
    }
    for look in list(&v["looks"]) {
        let theme = app.global::<Theme>();
        theme.invoke_choose_palette(s(&look["palette"]).into());
        theme.invoke_choose_view(s(&look["design"]).into());
        for screen in list(&v["screens"]) {
            let went = samples::go(
                &app,
                &session,
                project,
                &s(&screen["route"]),
                &needs(&screen),
            );
            let mut picture = mr_gui::screenshot::capture(window, SIZE, 1.0);
            let act = theme.get_amber();
            let mut reads = map.whole(&app).read(&map.tree, &picture);
            // Words further down than the window shows: a window that shows the
            // whole page says how they look, with a picture there or without.
            let unsure = |r: &Read| !r.sight && r.whole > 0.5;
            if reads.iter().any(unsure) {
                let low = |r: &Read| r.said.rect.max_y();
                let deep = (reads.iter().filter(|r| unsure(r)).map(low)).fold(0.0, f32::max);
                let size = (SIZE.0, (deep as u32 + 200).clamp(SIZE.1, 6000));
                picture = mr_gui::screenshot::capture(window, size, 1.0);
                let tall = map.whole(&app).read(&map.tree, &picture);
                if tall.len() == reads.len() {
                    for (r, t) in reads.iter_mut().zip(tall) {
                        if unsure(r) && r.said.text == t.said.text {
                            (r.sight, r.ink, r.ground) = (t.sight, t.ink, t.ground);
                            r.cells = t.cells;
                        }
                    }
                }
            }
            let texts: Vec<Value> = reads
                .into_iter()
                .map(|r| {
                    let at: Vec<String> = r.said.at.iter().map(|&e| map.tree.address(e)).collect();
                    let k = &r.said.rect;
                    json!({"text": r.said.text, "at": at, "amber": r.said.color == Some(act),
                        "rect": [k.origin.x, k.origin.y, k.size.width, k.size.height],
                        "whole": r.whole, "boxed": r.boxed, "over": r.over, "under": r.under,
                        "sight": r.sight, "ink": r.ink, "ground": r.ground,
                        "cells": r.cells})
                })
                .collect();
            if let Some(dir) = v["pictures"].as_str() {
                let name = format!("{}-{}.png", s(&look["design"]), s(&screen["id"]));
                let to = std::path::Path::new(dir).join(name.replace('/', "_"));
                mr_gui::screenshot::write_png(&picture, &to)?;
            }
            say(
                json!({"ev": "drawn", "id": screen["id"], "look": look["name"],
                "problem": went.err(), "texts": texts}),
            );
        }
    }
    app.hide()?;
    Ok(())
}
