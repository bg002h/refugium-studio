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
/// The highest picture of the page.
const TALLEST: u32 = 2400;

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

/// The app as the program opens it. It keeps what it was told, and going to a
/// screen sets only what that screen needs, so every screen is drawn in an app
/// of its own: what it shows must not depend on what was drawn before it.
fn fresh() -> Result<(AppWindow, mr_gui::shell::Installed), Box<dyn std::error::Error>> {
    let app = AppWindow::new()?;
    let session = mr_gui::shell::install_round_with_clipboard(
        &app,
        refugium_view::fixtures::profiles(),
        mr_gui::screenshot::no_node(),
        Rc::new(mr_gui::clock::InstantClock::new()),
        Rc::new(NoClipboard::default()),
    );
    app.show()?;
    Ok((app, session))
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

/// The states a screen of the question names.
fn needs(screen: &Value) -> Vec<samples::Need> {
    list(&screen["needs"])
        .iter()
        .map(|n| (s(&n["global"]), s(&n["prop"]), s(&n["value"])))
        .collect()
}

fn answer(
    project: &Project,
    window: &MinimalSoftwareWindow,
    v: &Value,
) -> Result<(), Box<dyn std::error::Error>> {
    // The source as it is now.
    let map = Map::new(project, Tree::load(project)?);
    // What a copy of a screen starts from, as the window's app says it.
    let from = &v["seen"];
    if from.is_object() {
        let (app, session) = fresh()?;
        samples::go(&app, &session, project, &s(&from["route"]), &needs(from))?;
        mr_gui::screenshot::capture(window, (1240, 1240), 1.0);
        say(crate::all_seen(&map, &app, &from["id"], &json!("")));
        app.hide()?;
    }
    let px = |i: usize| v["small"][i].as_u64().and_then(|n| u32::try_from(n).ok());
    let asked = Asked {
        project,
        window,
        map,
        v,
        small: px(0).zip(px(1)),
    };
    // Every screen there is, read once, for the ones drawn before another.
    let mut every: Option<Vec<Value>> = None;
    for look in list(&v["looks"]) {
        for screen in list(&v["screens"]) {
            let (app, session) = asked.app(&look)?;
            say(asked.page(&app, &session, &look, &screen)?);
            app.hide()?;
            // The same screen as one who has been elsewhere sees it. The
            // pictures of the page are of the screen itself.
            let earlier = samples::earlier(&s(&screen["id"]));
            if earlier.is_empty() || !v["pictures"].is_null() {
                continue;
            }
            if every.is_none() {
                let all = studio_engine::screens::list(project, &asked.map.tree)?;
                every = Some(all.iter().map(|x| json!(x)).collect());
            }
            let (app, session) = asked.app(&look)?;
            let mut missing = None;
            for id in earlier {
                match every.iter().flatten().find(|x| x["id"] == *id) {
                    // Drawn as it was for itself, and not said.
                    Some(x) => drop(asked.page(&app, &session, &look, x)?),
                    None => missing = Some(format!("there is no screen “{id}” to come from")),
                }
            }
            let mut page = asked.page(&app, &session, &look, &screen)?;
            page["also"] = true.into();
            if let Some(why) = missing {
                page["problem"] = why.into();
            }
            say(page);
            app.hide()?;
        }
    }
    Ok(())
}

/// One question, and what every page of its answer is drawn with.
struct Asked<'a> {
    project: &'a Project,
    window: &'a MinimalSoftwareWindow,
    map: Map,
    v: &'a Value,
    small: Option<(u32, u32)>,
}

impl Asked<'_> {
    /// A new app in one design.
    fn app(
        &self,
        look: &Value,
    ) -> Result<(AppWindow, mr_gui::shell::Installed), Box<dyn std::error::Error>> {
        let (app, session) = fresh()?;
        let theme = app.global::<Theme>();
        theme.invoke_choose_palette(s(&look["palette"]).into());
        theme.invoke_choose_view(s(&look["design"]).into());
        Ok((app, session))
    }

    /// Go to a screen and draw it: one page of the answer.
    fn page(
        &self,
        app: &AppWindow,
        session: &mr_gui::shell::Installed,
        look: &Value,
        screen: &Value,
    ) -> Result<Value, Box<dyn std::error::Error>> {
        let Asked {
            project,
            window,
            ref map,
            v,
            small,
        } = *self;
        let theme = app.global::<Theme>();
        let went = samples::go(app, session, project, &s(&screen["route"]), &needs(screen));
        let mut picture = mr_gui::screenshot::capture(window, SIZE, 1.0);
        let act = theme.get_amber();
        let mut reads = map.whole(app).read(&map.tree, &picture);
        // Words further down than the window shows: a window that shows the
        // whole page says how they look, with a picture there or without.
        let unsure = |r: &Read| !r.sight && r.whole > 0.5;
        if reads.iter().any(unsure) {
            let low = |r: &Read| r.said.rect.max_y();
            let deep = (reads.iter().filter(|r| unsure(r)).map(low)).fold(0.0, f32::max);
            let size = (SIZE.0, (deep as u32 + 200).clamp(SIZE.1, 6000));
            picture = mr_gui::screenshot::capture(window, size, 1.0);
            let tall = map.whole(app).read(&map.tree, &picture);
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
                        "sight": r.sight, "shown": r.shown, "ink": r.ink, "ground": r.ground,
                        "cells": r.cells})
            })
            .collect();
        let mut framed = vec![];
        if let Some(dir) = v["pictures"].as_str() {
            let name = format!("{}-{}", s(&look["design"]), s(&screen["id"]));
            let to = std::path::Path::new(dir).join(name.replace('/', "_"));
            let scale = v["scale"].as_f64().map_or(1.0, |s| s as f32);
            // For the page: as high as the screen's own words go.
            if v["tall"].as_bool() == Some(true) {
                let low = |t: &Value| {
                    t["rect"][1].as_f64().unwrap_or(0.0) + t["rect"][3].as_f64().unwrap_or(0.0)
                };
                let deep = texts.iter().map(low).fold(0.0, f64::max) as u32;
                let height = if deep > SIZE.1 {
                    (deep + 40).min(TALLEST)
                } else {
                    SIZE.1
                };
                picture = mr_gui::screenshot::capture(window, (SIZE.0, height), scale);
            }
            mr_gui::screenshot::write_png(&picture, &to.with_added_extension("png"))?;
            let frames = list(&screen["frames"]);
            if !frames.is_empty() {
                let shot = map.whole(app);
                let size = (picture.width, picture.height);
                let mut rgb = picture.rgb.clone();
                let mut labels = vec![];
                for f in &frames {
                    let n = f["n"].as_u64().unwrap_or(0);
                    let Ok(e) = map.tree.find(&s(&f["address"])) else {
                        continue;
                    };
                    let rects = shot.rects(&map.tree, e);
                    for r in rects.iter().filter(|r| r.width() > 0.0 && r.height() > 0.0) {
                        if crate::frame(&mut rgb, size, scale, r) {
                            framed.push(n);
                            labels.push((n, r.origin.x * scale, r.origin.y * scale));
                        }
                    }
                }
                // The numbers over all the frames.
                crate::numbers::paint(&mut rgb, size, scale, labels);
                let marked = mr_gui::screenshot::Frame {
                    width: size.0,
                    height: size.1,
                    rgb,
                };
                mr_gui::screenshot::write_png(&marked, &to.with_added_extension("framed.png"))?;
                framed.sort_unstable();
                framed.dedup();
            }
        }
        // The same screen in the smallest window: what of each text shows
        // there without scrolling. Last, for nothing reads this layout.
        let small = small.map(|size| {
            let picture = mr_gui::screenshot::capture(window, size, 1.0);
            (map.whole(app).read(&map.tree, &picture).into_iter())
                .map(|r| {
                    let at: Vec<String> = r.said.at.iter().map(|&e| map.tree.address(e)).collect();
                    json!({"text": r.said.text, "at": at,
                            "amber": r.said.color == Some(act), "shown": r.shown})
                })
                .collect::<Vec<_>>()
        });
        Ok(
            json!({"ev": "drawn", "id": screen["id"], "look": look["name"],
                "problem": went.err(), "texts": texts, "framed": framed, "small": small}),
        )
    }
}
