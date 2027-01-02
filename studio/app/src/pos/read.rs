//! Whether the words on a screen can be read as they are drawn: cut off by
//! their own box or by one around them, covered, or pushed out of their card.
//! It says what is there, never whether that is right: the engine holds one
//! drawing against the one before (`studio_engine::drawn`).

use std::pin::Pin;

use i_slint_core::item_rendering::{RenderString, RenderText};
use i_slint_core::item_tree::ItemRc;
use i_slint_core::items::{
    ComplexText, SimpleText, StyledTextItem, TextHorizontalAlignment, TextInput, TextOverflow,
    TextVerticalAlignment, TextWrap,
};
use i_slint_core::lengths::{LogicalLength, LogicalPoint, LogicalRect, LogicalSize};
use mr_gui::screenshot::Frame;
use studio_engine::slint_tree::Tree;

use super::{Paint, Said, Scroll, Shot};

/// How one text can be read. A share is of 1.
pub struct Read {
    pub said: Said,
    /// What shows of the words, or can be scrolled to: not cut and not covered.
    pub whole: f32,
    /// What of them is inside the box they stand in.
    pub boxed: f32,
    /// What of them lies under a picture.
    pub over: f32,
    /// What of them lies on a picture.
    pub under: f32,
    /// They are in sight without scrolling, so the picture of the screen has them.
    pub sight: bool,
    /// What of them shows in the window as it is, without scrolling.
    pub shown: f32,
    /// How much of their place is in their colour, and how much stands out from it.
    pub ink: f32,
    pub ground: f32,
    /// The same for each small piece of their place, in hundredths.
    pub cells: Vec<[u8; 2]>,
}

/// Where a text's letters are drawn, and what of them its own box holds.
pub fn ink(i: &ItemRc, rect: LogicalRect) -> Option<(LogicalRect, f32)> {
    if let Some(t) = i.downcast::<SimpleText>() {
        return placed(i, rect, t.as_pin_ref());
    }
    if let Some(t) = i.downcast::<ComplexText>() {
        return placed(i, rect, t.as_pin_ref());
    }
    if let Some(t) = i.downcast::<StyledTextItem>() {
        return placed(i, rect, t.as_pin_ref());
    }
    let t = i.downcast::<TextInput>()?;
    let t = t.as_pin_ref();
    let size = size(i, rect, t, t.wrap())?;
    let at = (t.horizontal_alignment(), t.vertical_alignment());
    Some(inside(rect, size, at, true))
}

fn placed(i: &ItemRc, rect: LogicalRect, t: Pin<&dyn RenderText>) -> Option<(LogicalRect, f32)> {
    let size = size(i, rect, t, t.wrap())?;
    let cut = t.overflow() == TextOverflow::Elide;
    Some(inside(rect, size, t.alignment(), cut))
}

/// The room the words want: on one line, or wrapped at the width they have.
fn size(
    i: &ItemRc,
    rect: LogicalRect,
    t: Pin<&dyn RenderString>,
    wrap: TextWrap,
) -> Option<LogicalSize> {
    let w = i.window_adapter()?;
    let most = (wrap != TextWrap::NoWrap).then(|| LogicalLength::new(rect.size.width));
    Some(w.renderer().text_size(t, i, most, wrap))
}

/// Words of `size` in `rect`. A box a point smaller than its words cuts none.
fn inside(
    rect: LogicalRect,
    size: LogicalSize,
    (h, v): (TextHorizontalAlignment, TextVerticalAlignment),
    cut: bool,
) -> (LogicalRect, f32) {
    let share = |has: f32, wants: f32| {
        if has + 1.5 >= wants {
            1.0
        } else {
            has.max(0.0) / wants
        }
    };
    let held = share(rect.size.width, size.width) * share(rect.size.height, size.height);
    // Words that are cut are drawn in their box; others where they run to.
    let (w, y) = if cut {
        (
            size.width.min(rect.size.width),
            size.height.min(rect.size.height),
        )
    } else {
        (size.width, size.height)
    };
    let (dx, dy) = (rect.size.width - w, rect.size.height - y);
    let x = match h {
        TextHorizontalAlignment::Center => dx / 2.0,
        TextHorizontalAlignment::Right | TextHorizontalAlignment::End => dx,
        _ => 0.0,
    };
    let top = match v {
        TextVerticalAlignment::Center => dy / 2.0,
        TextVerticalAlignment::Bottom => dy,
        _ => 0.0,
    };
    let at = LogicalPoint::new(rect.origin.x + x, rect.origin.y + top);
    (LogicalRect::new(at, LogicalSize::new(w, y)), held)
}

impl Shot {
    /// How every text can be read. `picture` is the window as it is drawn.
    pub fn read(&self, t: &Tree, picture: &Frame) -> Vec<Read> {
        (0..self.items.len())
            .filter_map(|i| {
                let said = self.said(t, i).filter(|s| !s.field)?;
                Some(self.read_one(i, said, picture))
            })
            .collect()
    }

    fn read_one(&self, i: usize, said: Said, picture: &Frame) -> Read {
        let me = &self.items[i];
        let (ink, held) = me.ink.unwrap_or((me.rect, 1.0));
        let near = |j: usize| j != i && self.items[j].reach.intersects(&ink);
        // What is drawn over it and moves with it, or lies there as it stands.
        let part = me.seen.intersection(&ink).map_or(0.0, |r| r.area());
        let sight = !me.room.is_empty() && part > 0.9 * ink.area();
        let scrolls = self.scrolls[me.scroll].page.is_some();
        let direct = |j: usize| {
            let s = self.items[j].scroll;
            !scrolls || s == me.scroll || self.scrolls_in(s, me.scroll)
        };
        let shown = if me.room.is_empty() || ink.area() <= 0.0 {
            0.0
        } else {
            // What a bar or a picture that does not scroll with the words lies
            // over is not shown.
            let lids: Vec<LogicalRect> = (i + 1..self.items.len())
                .filter(|&j| !direct(j))
                .filter(|&j| self.items[j].solid || self.items[j].paint == Paint::Picture)
                .filter_map(|j| self.items[j].reach.intersection(&me.seen))
                .filter_map(|r| r.intersection(&ink))
                .collect();
            let lid = area_of(&lids);
            held * ((part - lid).max(0.0) / ink.area()).min(1.0)
        };
        let solid: Vec<(usize, LogicalRect)> = (0..self.items.len())
            .filter(|&j| self.items[j].solid && near(j) && direct(j))
            .map(|j| (j, self.items[j].reach))
            .collect();
        let words: Vec<(usize, LogicalRect)> = (0..self.items.len())
            .filter(|&j| matches!(self.items[j].paint, Paint::Words(_)) && near(j) && direct(j))
            .filter_map(|j| {
                let r = self.items[j].ink?.0.intersection(&self.items[j].room)?;
                Some((j, r))
            })
            .collect();
        let pictures = |over: bool| -> Vec<LogicalRect> {
            (0..self.items.len())
                .filter(|&j| (j > i) == over && self.items[j].paint == Paint::Picture)
                .filter(|&j| near(j) && direct(j))
                .map(|j| self.items[j].reach)
                .collect()
        };
        let (above, below) = (pictures(true), pictures(false));
        // The box it stands in: the nearest around it that is drawn.
        let card = std::iter::successors(me.parent, |&p| self.items[p].parent)
            .find(|&p| {
                matches!(self.items[p].paint, Paint::Box | Paint::Edge) && !self.wide(p) && p != 0
            })
            .map(|p| self.items[p].rect);
        let any = |v: &[LogicalRect], p: LogicalPoint| v.iter().any(|r| r.contains(p));
        let room = me.room.inflate(1.5, 1.5);
        let (mut all, mut whole, mut boxed, mut over, mut under) = (0u32, 0u32, 0u32, 0u32, 0u32);
        let step = |v: f32| (v / 80.0).clamp(1.0, 4.0);
        let (sx, sy) = (step(ink.size.width), step(ink.size.height));
        let mut y = ink.min_y() + sy / 2.0;
        while y < ink.max_y() {
            let mut x = ink.min_x() + sx / 2.0;
            while x < ink.max_x() {
                let p = LogicalPoint::new(x, y);
                all += 1;
                // Words under the ground these stand on are not in their way.
                let ground = (solid.iter().rev())
                    .find(|s| s.1.contains(p))
                    .map_or(0, |s| s.0);
                let clear = !me.room.is_empty()
                    && room.contains(p)
                    && ground < i
                    && !words.iter().any(|w| w.0 > ground && w.1.contains(p));
                whole += u32::from(clear);
                boxed += u32::from(card.is_none_or(|r| r.inflate(1.5, 1.5).contains(p)));
                over += u32::from(any(&above, p));
                under += u32::from(any(&below, p));
                x += sx;
            }
            y += sy;
        }
        let share = |n: u32| if all == 0 { 0.0 } else { n as f32 / all as f32 };
        let mut r = Read {
            whole: share(whole) * held,
            boxed: share(boxed),
            over: share(over),
            under: share(under),
            sight,
            shown,
            ink: 0.0,
            ground: 0.0,
            cells: vec![],
            said,
        };
        if sight {
            (r.ink, r.ground) = stands_out(picture, &ink, me.color);
            r.cells = cells(picture, &ink, me.color);
        }
        if self.under_a_lid(i, &ink) {
            r.whole = 0.0;
        }
        r
    }

    /// Whether what lies over the scroll area of an item, and does not scroll
    /// with it, a solid part or a picture, leaves no place where the words can
    /// be scrolled to.
    fn under_a_lid(&self, i: usize, ink: &LogicalRect) -> bool {
        let me = &self.items[i];
        let Scroll { view, page, .. } = &self.scrolls[me.scroll];
        let Some(page) = page else { return false };
        let mut spans: Vec<(f32, f32)> = (i + 1..self.items.len())
            .map(|j| &self.items[j])
            .filter(|x| x.scroll != me.scroll && !self.scrolls_in(x.scroll, me.scroll))
            .filter(|x| x.solid || x.paint == Paint::Picture)
            .filter_map(|x| x.reach.intersection(view))
            .filter(|r| r.min_x() < ink.max_x() && ink.min_x() < r.max_x())
            .map(|r| (r.min_y(), r.max_y()))
            .collect();
        if spans.is_empty() {
            return false;
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        spans.push((view.max_y(), view.max_y()));
        // Where the words can be with the page scrolled up or down.
        let low = view.min_y() + ink.min_y() - page.min_y();
        let high = low - (page.size.height - view.size.height).max(0.0);
        let mut at = view.min_y();
        for (a, b) in spans {
            // Free from `at` to `a`.
            if at.max(high) <= (a - ink.size.height + 1.5).min(low) {
                return false;
            }
            at = at.max(b);
        }
        true
    }

    /// Whether scroll area `a` is inside scroll area `b`.
    fn scrolls_in(&self, a: usize, b: usize) -> bool {
        let mut at = a;
        while at != 0 {
            at = self.scrolls[at].parent;
            if at == b {
                return true;
            }
        }
        false
    }
}

/// About a letter wide and half a line high.
const CELL: f32 = 8.0;

/// The same for each small piece of the place, in hundredths.
fn cells(f: &Frame, r: &LogicalRect, color: Option<slint::Color>) -> Vec<[u8; 2]> {
    let n = |v: f32| (v / CELL).round().max(1.0);
    let (w, h) = (n(r.size.width), n(r.size.height));
    let size = LogicalSize::new(r.size.width / w, r.size.height / h);
    let hundred = |v: f32| (v * 100.0).round() as u8;
    (0..h as u32)
        .flat_map(|y| (0..w as u32).map(move |x| (x as f32, y as f32)))
        .map(|(x, y)| {
            let at = LogicalPoint::new(r.origin.x + x * size.width, r.origin.y + y * size.height);
            let (ink, ground) = stands_out(f, &LogicalRect::new(at, size), color);
            [hundred(ink), hundred(ground)]
        })
        .collect()
}

/// Of the place of the words in the picture: how much is in their colour, and how
/// much differs from it enough to show them.
fn stands_out(f: &Frame, r: &LogicalRect, color: Option<slint::Color>) -> (f32, f32) {
    let Some(c) = color else { return (0.0, 0.0) };
    let alpha = f32::from(c.alpha()) / 255.0;
    let c = [c.red(), c.green(), c.blue()];
    let light = |p: [u8; 3]| {
        let one = |v: u8| (f32::from(v) / 255.0).powf(2.2);
        0.2126 * one(p[0]) + 0.7152 * one(p[1]) + 0.0722 * one(p[2]) + 0.05
    };
    let at = |v: f32, most: u32| v.round().clamp(0.0, most as f32) as usize;
    let (x0, x1) = (at(r.min_x(), f.width), at(r.max_x(), f.width));
    let (y0, y1) = (at(r.min_y(), f.height), at(r.max_y(), f.height));
    let (mut all, mut ink, mut ground) = (0u32, 0u32, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * f.width as usize + x) * 3;
            let Some(p) = f
                .rgb
                .get(i..i + 3)
                .and_then(|p| <[u8; 3]>::try_from(p).ok())
            else {
                continue;
            };
            all += 1;
            ink += u32::from(p.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 48));
            // See-through words take on what is under them.
            let mix = |i: usize| (f32::from(p[i]) * (1.0 - alpha) + f32::from(c[i]) * alpha) as u8;
            let (a, b) = (light(p), light([mix(0), mix(1), mix(2)]));
            // The least that is asked for even of large words.
            ground += u32::from(a.max(b) / a.min(b) >= 3.0);
        }
    }
    let share = |n: u32| if all == 0 { 0.0 } else { n as f32 / all as f32 };
    (share(ink), share(ground))
}

/// How much room the rects take together: a place under two counts once.
fn area_of(rects: &[LogicalRect]) -> f32 {
    let mut edges: Vec<f32> = (rects.iter())
        .flat_map(|r| [r.min_x(), r.max_x()])
        .collect();
    edges.sort_by(f32::total_cmp);
    let mut all = 0.0;
    for strip in edges.windows(2) {
        let mut spans: Vec<(f32, f32)> = (rects.iter())
            .filter(|r| r.min_x() <= strip[0] && r.max_x() >= strip[1])
            .map(|r| (r.min_y(), r.max_y()))
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut high, mut upto) = (0.0, f32::MIN);
        for (top, bottom) in spans {
            high += (bottom - top.max(upto)).max(0.0);
            upto = upto.max(bottom);
        }
        all += (strip[1] - strip[0]) * high;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::{LogicalPoint, LogicalRect, LogicalSize, area_of};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> LogicalRect {
        LogicalRect::new(LogicalPoint::new(x, y), LogicalSize::new(w, h))
    }

    /// The lower half of a line lies under a footer, and a solid child of the
    /// footer lies over the same place and a little more.
    #[test]
    fn a_footer_with_a_solid_child_counts_its_place_once() {
        let footer = rect(0.0, 10.0, 100.0, 10.0);
        let child = rect(0.0, 10.0, 50.0, 10.0);
        assert_eq!(area_of(&[footer, child]), 1000.0);
        assert_eq!(area_of(&[footer, footer]), 1000.0);
        let apart = rect(0.0, 0.0, 100.0, 5.0);
        assert_eq!(area_of(&[footer, apart]), 1500.0);
        let across = rect(50.0, 5.0, 100.0, 10.0);
        assert_eq!(area_of(&[footer, across]), 1750.0);
        assert_eq!(area_of(&[]), 0.0);
    }
}
