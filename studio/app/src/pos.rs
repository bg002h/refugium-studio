//! Which source element is where on the screen, and what is under the pointer.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use i_slint_compiler::object_tree::ElementRc;
use i_slint_core::item_tree::{ItemRc, ItemTreeVTable};
use i_slint_core::lengths::{LogicalPoint, LogicalRect};
use slint::ComponentHandle;
use slint_interpreter::highlight::{ElementPositionFilter, element_positions};
use studio_engine::slint_tree::Tree;

use mr_gui::ui::AppWindow;

/// One element under the pointer.
#[derive(Clone, Debug)]
pub struct Hit {
    pub elem: usize,
    pub rect: LogicalRect,
    /// The drawn item that stands for it in the [`Shot`].
    item: usize,
}

pub struct Map {
    pub tree: Tree,
    /// Slint's own name for an element (file, offset) to ours.
    at: HashMap<(PathBuf, usize), usize>,
}

/// What an item puts on the screen itself.
#[derive(Clone, Debug, PartialEq)]
enum Paint {
    Nothing,
    Box,
    /// A box with an edge and no ground.
    Edge,
    Words(String),
    /// A field to type in.
    Field(String),
    Picture,
}

/// One item of the running window.
struct Item {
    /// Its element, and the uses of components it is seen through, outer first.
    elem: usize,
    uses: Vec<usize>,
    rect: LogicalRect,
    /// The part of it that is not cut off.
    seen: LogicalRect,
    parent: Option<usize>,
    /// The items from here to `end` are inside it.
    end: usize,
    paint: Paint,
    /// What its words are drawn in.
    color: Option<slint::Color>,
    /// How much of what is behind it can't be seen.
    solid: bool,
}

/// The window at one moment: its items in the order they are drawn.
#[derive(Default)]
pub struct Shot {
    items: Vec<Item>,
    of: HashMap<usize, Vec<LogicalRect>>,
    present: HashSet<usize>,
}

/// Words on the screen, and the elements that show them.
#[derive(Clone)]
pub struct Said {
    pub text: String,
    pub rect: LogicalRect,
    pub at: Vec<usize>,
    pub color: Option<slint::Color>,
    /// Typed in a field.
    pub field: bool,
}

impl Hit {
    pub fn is_text(&self, t: &Tree) -> bool {
        studio_engine::flags::is_text(t, self.elem)
    }
}

impl Shot {
    pub fn of(&self, e: usize) -> &[LogicalRect] {
        self.of.get(&e).map_or(&[], Vec::as_slice)
    }

    /// Whether the element, or anything in it, is on the screen.
    pub fn shows(&self, e: usize) -> bool {
        self.present.contains(&e)
    }

    fn said(&self, t: &Tree, i: usize) -> Option<Said> {
        let x = &self.items[i];
        let (Paint::Words(text) | Paint::Field(text)) = &x.paint else {
            return None;
        };
        // The uses of components it is seen through, inner first. A component
        // the compiler unfolded is named only at the items around its words.
        let mut at = vec![x.elem];
        let around = std::iter::successors(Some(i), |&i| self.items[i].parent)
            .flat_map(|i| self.items[i].uses.iter().rev().chain([&self.items[i].elem]));
        for &u in around {
            if t.comp_of(u) == at.last().map(|&l| t.elems[l].comp) {
                at.push(u);
            }
        }
        Some(Said {
            text: text.clone(),
            rect: x.rect,
            at,
            color: x.color,
            field: matches!(x.paint, Paint::Field(_)),
        })
    }

    /// Every part that shows now, and all the words, covered or not: what a
    /// copy of the screen keeps.
    pub fn everything(&self, t: &Tree) -> (Vec<usize>, Vec<Said>) {
        let mut shown: Vec<usize> = self.present.iter().copied().collect();
        shown.sort_unstable();
        let words = (0..self.items.len())
            .filter_map(|i| self.said(t, i))
            .collect();
        (shown, words)
    }

    /// The words inside one part under the pointer.
    pub fn words_in(&self, t: &Tree, h: &Hit) -> Vec<Said> {
        (h.item..self.items[h.item].end)
            .filter_map(|i| self.said(t, i))
            .collect()
    }

    /// The words in every copy of an element.
    pub fn words_of(&self, t: &Tree, e: usize) -> Vec<Said> {
        (0..self.items.len())
            .filter(|&i| self.items[i].within(t, e))
            .filter_map(|i| self.said(t, i))
            .collect()
    }

    /// Where an element is. One that draws nothing itself is where its parts are.
    pub fn rects(&self, t: &Tree, e: usize) -> Vec<LogicalRect> {
        let own = self.of(e);
        if !own.is_empty() {
            return own.to_vec();
        }
        self.items
            .iter()
            .filter(|i| i.within(t, e))
            .map(|i| i.rect)
            .reduce(|a, b| a.union(&b))
            .into_iter()
            .collect()
    }

    /// Every text that can be seen: not those under a dialog or another page.
    pub fn words(&self, t: &Tree) -> Vec<Said> {
        (0..self.items.len())
            .filter(|&i| self.seen(i))
            .filter_map(|i| self.said(t, i))
            .collect()
    }

    /// Whether an item shows and nothing solid lies over its middle.
    fn seen(&self, i: usize) -> bool {
        let c = self.items[i].seen.center();
        !self.items[i].seen.is_empty()
            && !(i + 1..self.items.len())
                .any(|j| self.items[j].solid && self.items[j].seen.contains(c))
    }

    fn count(&self, i: usize) -> (usize, usize) {
        let (mut words, mut pics) = (0, 0);
        for x in &self.items[i..self.items[i].end] {
            match x.paint {
                Paint::Words(_) | Paint::Field(_) => words += 1,
                Paint::Picture => pics += 1,
                _ => {}
            }
        }
        (words, pics)
    }

    fn wide(&self, i: usize) -> bool {
        let w = self.items.first().map_or(0.0, |r| r.rect.area());
        self.items[i].seen.area() > 0.5 * w
    }

    /// The item seen at a point: the last one drawn there. On the bare ground
    /// of a page or behind a dialog, the smallest part drawn on that ground.
    fn top(&self, p: LogicalPoint) -> Option<usize> {
        let here = |i: &usize| self.items[*i].seen.contains(p);
        let n = self.items.len();
        // An edge alone, such as the ring around what has the keyboard, is not
        // what the eye sees in it.
        let (mut edges, mut top) = (vec![], 0);
        for i in (0..n).rev().filter(here) {
            match self.items[i].paint {
                Paint::Nothing => {}
                Paint::Edge => edges.push(i),
                _ => {
                    top = i;
                    break;
                }
            }
        }
        if n == 0 {
            return None;
        }
        let small = self.items[top].rect;
        edges.retain(|&i| !self.items[i].rect.contains_rect(&small));
        let full = |i: &&usize| self.items[**i].end > **i + 1;
        if let Some(&e) = edges.iter().find(full).or(edges.first()) {
            top = e;
        }
        if !self.wide(top) {
            return Some(top);
        }
        (top + 1..n)
            .filter(here)
            .filter(|&i| !self.wide(i))
            .min_by(|&a, &b| {
                let z = |i: usize| self.items[i].seen.area();
                z(a).total_cmp(&z(b))
            })
            .or(Some(top))
    }
}

impl Item {
    fn within(&self, t: &Tree, e: usize) -> bool {
        self.uses
            .iter()
            .chain([&self.elem])
            .any(|&x| std::iter::successors(Some(x), |&x| t.elems[x].parent).any(|x| x == e))
    }
}

impl Map {
    pub fn new(project: &studio_engine::Project, tree: Tree) -> Map {
        let at = tree
            .elems
            .iter()
            .enumerate()
            .map(|(i, e)| ((project.ui(&e.file), e.loc), i))
            .collect();
        Map { tree, at }
    }

    /// The element whose own drawn item stands for `e`: through the components
    /// it is made of.
    fn native(&self, e: usize) -> usize {
        let mut at = e;
        for _ in 0..20 {
            match self.tree.comp_of(at) {
                Some(c) => at = self.tree.comps[c].root,
                None => break,
            }
        }
        at
    }

    /// An input field from Slint's own widgets: its inside is not in our source.
    fn slints_field(&self, e: usize) -> bool {
        ["LineEdit", "TextEdit"].contains(&&*self.tree.elems[e].type_name)
            && self.tree.comp_of(e).is_none()
    }

    /// Which element each item of the running window comes from, and through
    /// which uses of which components.
    fn names(&self, app: &AppWindow) -> (ItemRc, Names) {
        let mut out = Names::new();
        let root = vtable::VRc::<ItemTreeVTable, _>::from(app.clone_strong());
        // Says which type `_` is; its fields are public, its name is not.
        let _ = element_positions(
            &root,
            &ElementRc::default(),
            ElementPositionFilter::ExcludeClipped,
        );
        let root_dyn = vtable::VRc::into_dyn(root.clone());
        let cu = root.root_sub_component.compilation_unit.clone();
        let find = |l: &i_slint_compiler::diagnostics::SourceLocation| {
            let f = l.source_file.as_ref()?;
            self.at
                .get(&(f.path().to_path_buf(), l.span.offset))
                .copied()
        };
        // Each compiled part's items and uses as our elements, once.
        let names: Vec<(Known, Known)> = cu
            .sub_components
            .iter()
            .map(|s| {
                s.debug_info.as_ref().map_or_else(Default::default, |d| {
                    (
                        d.items.iter().map(|i| find(&i.source_location)).collect(),
                        d.sub_component_use_sites.iter().map(&find).collect(),
                    )
                })
            })
            .collect();
        let mut todo = vec![(root.clone(), Vec::<usize>::new())];
        while let Some((inst, outer)) = todo.pop() {
            let dynamic = vtable::VRc::into_dyn(inst.clone());
            let top = inst.root_sub_component.sub_component_idx;
            for (flat, entry) in inst.item_table.iter().enumerate() {
                let Some((path, local)) = entry else { continue };
                let mut ty = top;
                let mut uses = outer.clone();
                for i in path.iter() {
                    if let Some(Some(u)) = names[usize::from(ty)].1.get(usize::from(*i)) {
                        uses.push(*u);
                    }
                    ty = cu.sub_components[ty].sub_components[*i].ty;
                }
                let own = names[usize::from(ty)].0.get(usize::from(*local)).copied();
                let e = match own.flatten() {
                    Some(e) => e,
                    // Inside one of Slint's input fields: all of it is that field.
                    None => match uses.pop_if(|u| self.slints_field(*u)) {
                        Some(u) => u,
                        None => continue,
                    },
                };
                out.insert((place(&dynamic), flat as u32), (e, uses));
            }
            // What `if` and `for` made, with the uses it is inside of.
            let mut subs = vec![(inst.root_sub_component.clone(), outer)];
            while let Some((sub, uses)) = subs.pop() {
                for r in sub.repeaters.iter() {
                    for row in r.instances_vec() {
                        todo.push((row, uses.clone()));
                    }
                }
                let ty = usize::from(sub.sub_component_idx);
                for (i, n) in sub.sub_components.iter().enumerate() {
                    let mut u = uses.clone();
                    if let Some(Some(x)) = names[ty].1.get(i) {
                        u.push(*x);
                    }
                    subs.push((n.clone(), u));
                }
            }
        }
        (ItemRc::new_root(root_dyn), out)
    }

    /// Read the running window once.
    pub fn shot(&self, app: &AppWindow) -> Shot {
        let (root, names) = self.names(app);
        let mut shot = Shot::default();
        let all = LogicalRect::new([-1e6, -1e6].into(), [2e6, 2e6].into());
        self.walk(&root, &names, all, None, &mut shot, 0);
        let mut present = HashSet::new();
        for i in &shot.items {
            for &x in i.uses.iter().chain([&i.elem]) {
                let mut at = Some(x);
                while let Some(x) = at.filter(|&x| present.insert(x)) {
                    at = self.tree.elems[x].parent;
                }
            }
        }
        shot.present = present;
        shot
    }

    fn walk(
        &self,
        i: &ItemRc,
        names: &Names,
        clip: LogicalRect,
        parent: Option<usize>,
        shot: &mut Shot,
        depth: usize,
    ) {
        use i_slint_core::items::{Clip, Flickable, Opacity};
        if depth > 400 || (i.downcast::<Opacity>()).is_some_and(|o| o.as_pin_ref().opacity() < 0.02)
        {
            return;
        }
        let g = i.geometry();
        let (a, b) = (
            i.map_to_window(g.origin),
            i.map_to_window(g.origin + g.size.to_vector()),
        );
        let rect = LogicalRect::new(a.min(b), (a.max(b) - a.min(b)).to_size());
        let seen = rect.intersection(&clip).unwrap_or_default();
        let cuts = i.downcast::<Flickable>().is_some()
            || i.downcast::<Clip>().is_some_and(|c| c.as_pin_ref().clip());
        if cuts && seen.is_empty() {
            return;
        }
        let mut me = parent;
        let known = names.get(&(place(i.item_tree()), i.index()));
        if let Some((e, uses)) = known
            && !rect.is_empty()
        {
            let (paint, solid) = paint(i);
            me = Some(shot.items.len());
            for x in uses
                .iter()
                .copied()
                .filter(|&u| self.native(u) == *e)
                .chain([*e])
            {
                let within = parent.is_some_and(|p| shot.items[p].elem == x);
                if within && self.slints_field(x) {
                    continue;
                }
                let v = shot.of.entry(x).or_default();
                if !seen.is_empty() && !v.contains(&rect) {
                    v.push(rect);
                }
            }
            shot.items.push(Item {
                elem: *e,
                uses: uses.clone(),
                rect,
                seen,
                parent,
                end: 0,
                paint,
                color: color(i),
                solid,
            });
        }
        let clip = if cuts { seen } else { clip };
        let mut c = i.first_child();
        while let Some(x) = c {
            self.walk(&x, names, clip, me, shot, depth + 1);
            c = x.next_sibling();
        }
        if let Some(m) = me.filter(|_| me != parent) {
            shot.items[m].end = shot.items.len();
        }
    }

    /// The parts around what is seen at a point, from the window inwards.
    pub fn at(&self, shot: &Shot, p: LogicalPoint) -> Vec<Hit> {
        self.chain(shot, shot.top(p))
    }

    /// The parts around an element, down to it.
    pub fn around(&self, shot: &Shot, e: usize) -> Vec<Hit> {
        let t = &self.tree;
        let Some(item) = shot.items.iter().position(|i| i.within(t, e)) else {
            return vec![];
        };
        let mut chain = self.chain(shot, Some(item));
        // A group draws nothing itself: it stands around its first part.
        let inside =
            |x: usize| std::iter::successors(Some(x), |&x| t.elems[x].parent).any(|x| x == e);
        let at = (chain.iter().position(|h| inside(h.elem))).unwrap_or(chain.len());
        chain.truncate(at);
        chain.push(Hit {
            elem: e,
            rect: shot.rects(t, e).first().copied().unwrap_or_default(),
            item,
        });
        chain
    }

    /// Whether a click there means the window itself or a whole page.
    pub fn bare(&self, shot: &Shot, chain: &[Hit]) -> bool {
        (chain.get(self.pick(shot, chain)))
            .is_none_or(|h| self.tree.comps[self.tree.elems[h.elem].comp].name == "AppWindow")
    }

    /// The parts around the words or the picture nearest to a point.
    pub fn near(&self, shot: &Shot, p: LogicalPoint) -> Vec<Hit> {
        let far = |r: &LogicalRect| {
            let x = (r.min_x() - p.x).max(p.x - r.max_x()).max(0.0);
            let y = (r.min_y() - p.y).max(p.y - r.max_y()).max(0.0);
            x * x + y * y
        };
        let item = (0..shot.items.len())
            .filter(|&i| {
                matches!(shot.items[i].paint, Paint::Words(_) | Paint::Picture) && shot.seen(i)
            })
            .min_by(|&a, &b| far(&shot.items[a].seen).total_cmp(&far(&shot.items[b].seen)));
        self.chain(shot, item)
    }

    fn chain(&self, shot: &Shot, mut at: Option<usize>) -> Vec<Hit> {
        let mut up = vec![];
        while let Some(i) = at {
            up.push(i);
            at = shot.items[i].parent;
        }
        let mut chain: Vec<Hit> = vec![];
        for &item in up.iter().rev() {
            let x = &shot.items[item];
            let mut stood = false;
            for &u in &x.uses {
                // Of uses that are one part, only the outer one counts.
                let same = self.native(u) == x.elem;
                if !(same && stood || chain.iter().any(|h| h.elem == u)) {
                    chain.push(Hit {
                        elem: u,
                        rect: x.rect,
                        item,
                    });
                }
                stood |= same;
            }
            if !stood && !chain.iter().any(|h| h.elem == x.elem) {
                chain.push(Hit {
                    elem: x.elem,
                    rect: x.rect,
                    item,
                });
            }
        }
        chain
    }

    /// The part of a chain a click means: the smallest thing the eye sees there.
    /// A button, a notice or a picture made of parts counts as one thing.
    pub fn pick(&self, shot: &Shot, chain: &[Hit]) -> usize {
        let t = &self.tree;
        let Some(last) = chain.last() else { return 0 };
        let whole = |h: &&Hit| {
            t.comp_of(h.elem).is_some() && t.elems[h.elem].children.is_empty() && !shot.wide(h.item)
        };
        let button = chain.iter().position(|h| {
            whole(&h) && studio_engine::ops::clickable(t, h.elem) && shot.count(h.item).0 <= 1
        });
        if let Some(b) = button {
            return b;
        }
        let one = |want: fn((usize, usize)) -> bool| {
            chain
                .iter()
                .position(|h| whole(&h) && want(shot.count(h.item)))
        };
        let found = match shot.items[last.item].paint {
            Paint::Words(_) => one(|(w, p)| w == 1 && p <= 1),
            Paint::Picture => one(|(w, p)| w == 0 && p == 1),
            Paint::Field(_) => one(|(w, _)| w <= 2),
            // The ground of a shared part is that part.
            Paint::Box | Paint::Edge | Paint::Nothing => {
                let c = t.elems[last.elem].comp;
                (t.uses(c).len() > 1)
                    .then(|| chain.iter().rposition(|h| t.comp_of(h.elem) == Some(c)))
                    .flatten()
            }
        };
        found.unwrap_or(chain.len() - 1)
    }
}

/// The element of each item, by its item tree and number.
type Names = HashMap<(usize, u32), (usize, Vec<usize>)>;

fn place(t: &vtable::VRc<ItemTreeVTable>) -> usize {
    vtable::VRc::borrow_pin(t).as_ptr() as usize
}

fn color(i: &ItemRc) -> Option<slint::Color> {
    use i_slint_core::items::{ComplexText, SimpleText, TextInput};
    if let Some(t) = i.downcast::<SimpleText>() {
        return Some(t.as_pin_ref().color().color());
    }
    if let Some(t) = i.downcast::<ComplexText>() {
        return Some(t.as_pin_ref().color().color());
    }
    (i.downcast::<TextInput>()).map(|t| t.as_pin_ref().color().color())
}

/// What an item paints, and whether it covers what is behind it.
fn paint(i: &ItemRc) -> (Paint, bool) {
    use i_slint_core::items as it;
    let boxed = |ground: slint::Brush, edge: slint::Brush, width: f32| {
        let solid = ground.color().alpha() > 128;
        let paint = if !ground.is_transparent() {
            Paint::Box
        } else if width > 0.0 && !edge.is_transparent() {
            Paint::Edge
        } else {
            Paint::Nothing
        };
        (paint, solid)
    };
    let none = slint::Brush::default;
    if let Some(r) = i.downcast::<it::Rectangle>() {
        return boxed(r.as_pin_ref().background(), none(), 0.0);
    }
    if let Some(r) = i.downcast::<it::BasicBorderRectangle>() {
        let r = r.as_pin_ref();
        return boxed(r.background(), r.border_color(), r.border_width().get());
    }
    if let Some(r) = i.downcast::<it::BorderRectangle>() {
        let r = r.as_pin_ref();
        return boxed(r.background(), r.border_color(), r.border_width().get());
    }
    if let Some(r) = i.downcast::<it::WindowItem>() {
        return boxed(r.as_pin_ref().background(), none(), 0.0);
    }
    let words = |s: slint::SharedString| {
        if s.trim().is_empty() {
            Paint::Nothing
        } else {
            Paint::Words(s.to_string())
        }
    };
    if let Some(t) = i.downcast::<it::SimpleText>() {
        return (words(t.as_pin_ref().text()), false);
    }
    if let Some(t) = i.downcast::<it::ComplexText>() {
        return (words(t.as_pin_ref().text()), false);
    }
    if let Some(t) = i.downcast::<it::TextInput>() {
        let t = t.as_pin_ref();
        if t.read_only() {
            return (words(t.text()), false);
        }
        return (Paint::Field(t.text().to_string()), false);
    }
    let pic = i.downcast::<it::Path>().is_some()
        || (i.downcast::<it::ImageItem>())
            .is_some_and(|p| p.as_pin_ref().source().size().width > 0)
        || (i.downcast::<it::ClippedImage>())
            .is_some_and(|p| p.as_pin_ref().source().size().width > 0);
    (if pic { Paint::Picture } else { Paint::Nothing }, false)
}

/// Our element for each of a compiled part's, where there is one.
type Known = Vec<Option<usize>>;

/// One copy of the window's content. While it is kept, no later copy can be
/// given the same place in memory, so two places differ exactly on a reload.
pub struct Stamp {
    pub at: usize,
    _keep: vtable::VWeak<ItemTreeVTable>,
}

pub fn stamp(app: &AppWindow) -> Stamp {
    let vrc = vtable::VRc::<ItemTreeVTable, _>::from(app.clone_strong());
    // Says which type `_` is.
    let _ = element_positions(
        &vrc,
        &ElementRc::default(),
        ElementPositionFilter::ExcludeClipped,
    );
    let at = std::ptr::from_ref(&*vrc) as usize;
    Stamp {
        at,
        _keep: vtable::VRc::downgrade(&vtable::VRc::into_dyn(vrc)),
    }
}
