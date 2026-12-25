//! A page prepared for display, and how it is kept up to date while the document
//! is edited.
//!
//! The display list of a whole page is expensive to build (about 5 µs per cell
//! natively, see eval/perf), so an edit rebuilds only the elements it can affect:
//! the changed elements, everything below them, and the edges attached to any of
//! those. They are built from a cut-down copy of the page that holds just those
//! elements and what they depend on (ancestors and edge terminals), with the same
//! builder, and their items replace the old ones in place. The same cut-down build
//! draws the preview of a drag before anything is written to the document.
//!
//! The tiles of the canvas are laid out from a fixed corner, the corner of the
//! drawing when the page was first shown, so that an edit that changes the drawing's
//! bounds does not move the tile grid and only the tiles under the change are
//! redrawn.
//!
//! A live Mermaid block (docs/specs/06-mermaid.md) is one element of the page whose
//! picture holds items of elements the page does not have: the shapes it generates.
//! The view knows which block each belongs to (`owner`), so that hiding, repainting
//! and previewing a block take its generated shapes along, and it rebuilds the whole
//! page when a block is among what changed, since the generated shapes of the old
//! and the new picture need not correspond. While a block's source is refused the
//! view draws another source in its place (`stand_ins`).

use std::collections::{HashMap, HashSet};

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_scene::{Item, Scene};
use diagrove_text::Fonts;

use crate::geometry::{Draft, Model, PageIndex};
use crate::hit::HitIndex;

/// The items of one element in the display list.
#[derive(Clone, Debug)]
struct Run {
    id: String,
    start: usize,
    len: usize,
}

pub struct PageView {
    /// The display list. Its `bounds` are the tile frame: the corner is fixed for
    /// the life of the view, the size grows to hold the drawing.
    pub scene: Scene,
    /// The area `diagrove render` would export: the drawing's bounds. Exact after a
    /// full build; after an incremental update it is the union of what is painted.
    pub bounds: Rect,
    pub hit: HitIndex,
    /// Paintable area of each scene item, for culling; `None` paints nothing.
    pub item_bounds: Vec<Option<Rect>>,
    pub index: PageIndex,
    /// Scale of the low-detail overview image, fixed when the view is built.
    pub overview_scale: f64,
    /// Items left out of the tiles because a drag preview draws them instead.
    hidden: Vec<bool>,
    any_hidden: bool,
    is_label: Vec<bool>,
    runs: Vec<Run>,
    run_of: HashMap<String, usize>,
    /// False when some element's items are not contiguous in the display list;
    /// such a page is always rebuilt whole.
    contiguous: bool,
    /// For every element the picture adds (the generated shapes of live blocks),
    /// the block it belongs to.
    owner: HashMap<String, String>,
    /// Sources drawn in place of the refused sources of these blocks.
    stand_ins: HashMap<String, String>,
}

/// The display list of `page` with `stand_ins` drawn for the blocks they name,
/// and the block of every element the picture adds.
fn scene_of(
    page: &Page,
    fonts: &Fonts,
    stand_ins: &HashMap<String, String>,
) -> (Scene, HashMap<String, String>) {
    let shown = crate::mermaid::display_page(page, stand_ins);
    (
        diagrove_scene::build(&shown, fonts),
        crate::mermaid::owners(&shown),
    )
}

/// Longest side of the overview image in pixels.
const OVERVIEW_MAX: f64 = 2048.0;

fn overview_scale(bounds: Rect) -> f64 {
    let longest = bounds.width.max(bounds.height).max(1.0);
    (OVERVIEW_MAX / longest).min(1.0)
}

/// The frame for a drawing with bounds `content`, keeping `anchor` as its corner.
fn frame(anchor: Point, content: Rect) -> Rect {
    Rect::new(
        anchor.x,
        anchor.y,
        (content.right() - anchor.x).max(1.0).ceil(),
        (content.bottom() - anchor.y).max(1.0).ceil(),
    )
}

fn all_item_bounds(scene: &Scene) -> Vec<Option<Rect>> {
    scene
        .items
        .iter()
        .map(diagrove_render::item_bounds)
        .collect()
}

/// What an item paints, without the allowance `item_bounds` adds for miters.
fn painted(item: &Item, bounds: Option<Rect>) -> Option<Rect> {
    let width = item.stroke.as_ref().map_or(0.0, |s| s.width).max(0.0);
    let reach = if width > 0.0 { width * 5.0 + 1.0 } else { 1.0 };
    bounds.map(|b| b.grow(width / 2.0 - reach))
}

/// The export area for painted bounds, as the scene builder derives it.
fn export_bounds(b: Rect) -> Rect {
    let (x0, y0) = (b.x.floor(), b.y.floor());
    let width = (b.width.ceil() + 1.0 + (b.x - x0)).ceil();
    let height = (b.height.ceil() + 1.0 + (b.y - y0)).ceil();
    Rect::new(x0, y0, width, height)
}

impl PageView {
    pub fn build(page: &Page, fonts: &Fonts) -> Self {
        Self::build_with(page, fonts, HashMap::new())
    }

    /// As [`PageView::build`], drawing `stand_ins` for the blocks they name.
    pub fn build_with(page: &Page, fonts: &Fonts, stand_ins: HashMap<String, String>) -> Self {
        Self::build_anchored(page, fonts, None, None, stand_ins)
    }

    fn build_anchored(
        page: &Page,
        fonts: &Fonts,
        anchor: Option<Point>,
        overview: Option<f64>,
        stand_ins: HashMap<String, String>,
    ) -> Self {
        let (mut scene, owner) = scene_of(page, fonts, &stand_ins);
        let bounds = scene.bounds;
        let anchor = anchor.unwrap_or(bounds.origin());
        scene.bounds = if anchor == bounds.origin() {
            bounds
        } else {
            frame(anchor, bounds)
        };
        let mut view = Self {
            hit: HitIndex::build(page, &scene, &owner),
            item_bounds: all_item_bounds(&scene),
            index: PageIndex::build(page),
            overview_scale: overview.unwrap_or_else(|| overview_scale(bounds)),
            hidden: vec![false; scene.items.len()],
            any_hidden: false,
            is_label: Vec::new(),
            runs: Vec::new(),
            run_of: HashMap::new(),
            contiguous: true,
            bounds,
            scene,
            owner,
            stand_ins,
        };
        view.index_runs();
        view
    }

    fn index_runs(&mut self) {
        let items = &self.scene.items;
        self.is_label = vec![false; items.len()];
        for &i in &self.scene.label_items {
            if let Some(flag) = self.is_label.get_mut(i) {
                *flag = true;
            }
        }
        self.runs.clear();
        self.run_of.clear();
        self.contiguous = true;
        let mut i = 0;
        while i < items.len() {
            let id = &items[i].element;
            let start = i;
            while i < items.len() && &items[i].element == id {
                i += 1;
            }
            if self.run_of.insert(id.clone(), self.runs.len()).is_some() {
                self.contiguous = false;
            }
            self.runs.push(Run {
                id: id.clone(),
                start,
                len: i - start,
            });
        }
    }

    /// The corner the tiles are laid out from.
    pub fn anchor(&self) -> Point {
        self.scene.bounds.origin()
    }

    /// The element of the page that the items of `id` belong to: a generated shape
    /// of a live block belongs to the block.
    pub fn owner_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.owner.get(id).map_or(id, String::as_str)
    }

    /// True when the page has an element the picture expands.
    fn expands(&self, ids: &HashSet<String>) -> bool {
        !self.owner.is_empty() && self.owner.values().any(|block| ids.contains(block))
    }

    pub fn is_hidden(&self, item: usize) -> bool {
        self.any_hidden && self.hidden.get(item).copied().unwrap_or(false)
    }

    /// Leaves the items of `ids` out of the tiles (a preview draws them), or with
    /// an empty set puts everything back. Returns the areas whose tiles are stale.
    pub fn hide(&mut self, ids: &HashSet<String>) -> Vec<Rect> {
        let mut dirty = Vec::new();
        for run in &self.runs {
            let hide = ids.contains(self.owner.get(&run.id).unwrap_or(&run.id));
            for i in run.start..run.start + run.len {
                if self.hidden[i] != hide {
                    self.hidden[i] = hide;
                    dirty.extend(self.item_bounds[i]);
                }
            }
        }
        self.any_hidden = !ids.is_empty();
        dirty
    }

    /// Area painted by the items of these elements.
    pub fn painted_area(&self, ids: &HashSet<String>) -> Vec<Rect> {
        let mut out = Vec::new();
        let owned = self
            .owner
            .iter()
            .filter(|(_, block)| ids.contains(*block))
            .map(|(id, _)| id);
        for id in ids.iter().chain(owned) {
            if let Some(run) = self.run_of.get(id).map(|&r| &self.runs[r]) {
                out.extend(
                    self.item_bounds[run.start..run.start + run.len]
                        .iter()
                        .flatten(),
                );
            }
        }
        // Embedded images are not path items.
        out.extend(
            self.scene
                .images
                .iter()
                .filter(|image| ids.contains(image.element.as_ref() as &str))
                .map(diagrove_render::image_bounds),
        );
        out
    }

    /// Brings the view up to date with `page` after the elements `changed` were
    /// edited. `structural` says that elements were added, removed, reordered,
    /// reparented or shown or hidden, which needs a full build. Returns the areas
    /// whose tiles are stale.
    pub fn refresh(
        &mut self,
        page: &Page,
        fonts: &Fonts,
        changed: &[String],
        structural: bool,
    ) -> Vec<Rect> {
        let stand_ins = self.stand_ins.clone();
        self.refresh_with(page, fonts, changed, structural, stand_ins)
    }

    /// As [`PageView::refresh`], with the sources to draw for refused blocks as
    /// they are now.
    pub fn refresh_with(
        &mut self,
        page: &Page,
        fonts: &Fonts,
        changed: &[String],
        structural: bool,
        stand_ins: HashMap<String, String>,
    ) -> Vec<Rect> {
        let before = affected(page, &self.index, changed, &|id| {
            self.run_of.contains_key(id)
        });
        let mut dirty = self.painted_area(&before);
        let index = PageIndex::build(page);
        let after = affected(page, &index, changed, &|_| true);
        // A block among what changed is drawn anew with the page: its generated
        // shapes are not elements an update in place could find.
        let blocks = self.expands(&before)
            || after
                .iter()
                .any(|id| page.get(id).is_some_and(crate::mermaid::is_block));
        let structural = structural || blocks || stand_ins != self.stand_ins;

        // Images sit between the items by index, which an update in place would
        // shift: a page with images is built anew.
        let spliced = !structural
            && self.contiguous
            && self.scene.images.is_empty()
            && self.splice(page, &index, fonts, &after);
        if spliced {
            self.index = index;
            self.hit = HitIndex::build(page, &self.scene, &self.owner);
        } else {
            let hidden: HashSet<String> = self
                .runs
                .iter()
                .filter(|r| self.any_hidden && self.hidden[r.start])
                .map(|r| self.owner_of(&r.id).to_owned())
                .collect();
            *self = Self::build_anchored(
                page,
                fonts,
                Some(self.anchor()),
                Some(self.overview_scale),
                stand_ins,
            );
            if !hidden.is_empty() {
                self.hide(&hidden);
            }
        }
        dirty.extend(self.painted_area(&after));
        dirty
    }

    /// Replaces the items of `ids` with freshly built ones. False when that cannot
    /// be done in place (an element gained items where it had none).
    fn splice(
        &mut self,
        page: &Page,
        index: &PageIndex,
        fonts: &Fonts,
        ids: &HashSet<String>,
    ) -> bool {
        let model = Model { page, index };
        let (part, _) = partial_scene(&model, fonts, ids, None, &self.stand_ins);
        if part
            .images
            .iter()
            .any(|image| ids.contains(image.element.as_ref() as &str))
        {
            return false;
        }
        let mut fresh: HashMap<&str, Vec<(Item, bool)>> = HashMap::new();
        let mut label = vec![false; part.items.len()];
        for &i in &part.label_items {
            label[i] = true;
        }
        for (i, item) in part.items.iter().enumerate() {
            if ids.contains(&item.element) {
                if !self.run_of.contains_key(&item.element) {
                    return false;
                }
                fresh
                    .entry(item.element.as_str())
                    .or_default()
                    .push((item.clone(), label[i]));
            }
        }

        let old_items = std::mem::take(&mut self.scene.items);
        let old_bounds = std::mem::take(&mut self.item_bounds);
        let old_label = std::mem::take(&mut self.is_label);
        let old_hidden = std::mem::take(&mut self.hidden);
        let mut slots: Vec<Option<Item>> = old_items.into_iter().map(Some).collect();
        let mut items = Vec::with_capacity(slots.len());
        let mut bounds = Vec::with_capacity(slots.len());
        let mut labels = Vec::with_capacity(slots.len());
        let mut hidden = Vec::with_capacity(slots.len());
        let mut runs = Vec::with_capacity(self.runs.len());
        for run in &self.runs {
            let start = items.len();
            if ids.contains(&run.id) {
                let hide = old_hidden[run.start];
                for (item, is_label) in fresh.remove(run.id.as_str()).unwrap_or_default() {
                    bounds.push(diagrove_render::item_bounds(&item));
                    items.push(item);
                    labels.push(is_label);
                    hidden.push(hide);
                }
            } else {
                for i in run.start..run.start + run.len {
                    if let Some(item) = slots[i].take() {
                        items.push(item);
                        bounds.push(old_bounds[i]);
                        labels.push(old_label[i]);
                        hidden.push(old_hidden[i]);
                    }
                }
            }
            if items.len() > start {
                runs.push(Run {
                    id: run.id.clone(),
                    start,
                    len: items.len() - start,
                });
            }
        }
        self.scene.items = items;
        self.item_bounds = bounds;
        self.is_label = labels;
        self.hidden = hidden;
        self.runs = runs;
        self.run_of = self
            .runs
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.clone(), i))
            .collect();
        self.scene.label_items = self
            .is_label
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.then_some(i))
            .collect();
        self.scene.notes.retain(|n| !ids.contains(&n.element));
        self.scene
            .notes
            .extend(part.notes.into_iter().filter(|n| ids.contains(&n.element)));

        let anchor = self.anchor();
        let mut total: Option<Rect> = None;
        for (item, b) in self.scene.items.iter().zip(&self.item_bounds) {
            if let Some(b) = painted(item, *b) {
                total = Some(total.map_or(b, |t| t.union(&b)));
            }
        }
        self.bounds = total.map_or(Rect::default(), export_bounds);
        self.scene.bounds = frame(anchor, self.bounds).union(&self.scene.bounds);
        true
    }
}

/// The elements whose display can change when `changed` do: they, the tables they
/// are in, everything below those, the edges attached to any of them, and what is
/// below those edges.
pub fn affected(
    page: &Page,
    index: &PageIndex,
    changed: &[String],
    known: &dyn Fn(&str) -> bool,
) -> HashSet<String> {
    let mut set: HashSet<String> = HashSet::new();
    let mut stack: Vec<&str> = changed.iter().map(String::as_str).collect();
    // A table draws the lines between its rows and cells, and a filled cell draws
    // the lines along it again, so a change inside a table affects all of it.
    for id in changed {
        let mut current = page.get(id);
        for _ in 0..256 {
            let Some(e) = current else { break };
            if diagrove_shapes::ShapeKind::from_style(&e.style) == diagrove_shapes::ShapeKind::Table
            {
                stack.push(e.id.as_str());
            }
            current = e.parent.as_deref().and_then(|p| page.get(p));
        }
    }
    let mut edges: Vec<&str> = Vec::new();
    while let Some(id) = stack.pop() {
        if !set.insert(id.to_owned()) {
            continue;
        }
        stack.extend(index.children(id).iter().map(String::as_str));
        edges.extend(index.edges(id).iter().map(String::as_str));
    }
    let mut stack = edges;
    while let Some(id) = stack.pop() {
        if !set.insert(id.to_owned()) {
            continue;
        }
        stack.extend(index.children(id).iter().map(String::as_str));
        // Edges that end on this edge or on a label cell of it.
        stack.extend(index.edges(id).iter().map(String::as_str));
    }
    set.retain(|id| page.contains(id) || known(id));
    set
}

/// Builds the display list of `ids` alone: a copy of the page with those elements,
/// their ancestors, and the terminals of their edges with their ancestors, in page
/// order. With a draft, its geometries and rotations replace the page's. The result
/// also holds items of the context elements; callers take the ones they asked for.
/// With it comes the block of every element the picture adds: the generated shapes
/// of the live blocks among `ids`, whose IDs are those of this build alone.
pub fn partial_scene(
    m: &Model,
    fonts: &Fonts,
    ids: &HashSet<String>,
    draft: Option<&Draft>,
    stand_ins: &HashMap<String, String>,
) -> (Scene, HashMap<String, String>) {
    scene_of(&partial_page(m, ids, draft, true), fonts, stand_ins)
}

/// The page [`partial_scene`] draws: the elements `ids` with what they need,
/// with the draft applied. `trim` drops the labels of context elements.
pub fn partial_page(m: &Model, ids: &HashSet<String>, draft: Option<&Draft>, trim: bool) -> Page {
    let page = m.page;
    let replaced = |id: &str| draft.and_then(|d| d.element(id));
    let mut keep: HashSet<&str> = HashSet::new();
    fn add_chain<'a>(page: &'a Page, keep: &mut HashSet<&'a str>, start: Option<&'a Element>) {
        // An edge among the ancestors (of a label cell on it) is placed by its
        // ends, so those and their ancestors are needed too.
        let mut starts = vec![start];
        while let Some(start) = starts.pop() {
            let mut current = start;
            for _ in 0..256 {
                let Some(e) = current else { break };
                if !keep.insert(e.id.as_str()) {
                    break;
                }
                if e.kind == ElementKind::Edge {
                    for end in [&e.source, &e.target].into_iter().flatten() {
                        starts.push(page.get(end));
                    }
                }
                current = e.parent.as_deref().and_then(|p| page.get(p));
            }
        }
    }
    for id in ids {
        let Some(e) = replaced(id).or_else(|| page.get(id)) else {
            continue;
        };
        keep.insert(e.id.as_str());
        add_chain(
            page,
            &mut keep,
            e.parent.as_deref().and_then(|p| page.get(p)),
        );
        if e.kind == ElementKind::Edge {
            for end in [&e.source, &e.target].into_iter().flatten() {
                add_chain(page, &mut keep, page.get(end));
            }
        }
    }
    let mut part = Page::new(page.id.clone(), page.name.clone());
    part.settings = page.settings.clone();
    part.root = page.root.clone();
    part.passthrough = page
        .passthrough
        .iter()
        .filter(|(k, _)| !k.starts_with('#'))
        .cloned()
        .collect();
    let added = draft
        .map(|d| {
            d.touched()
                .iter()
                .filter(|id| !page.contains(id) && ids.contains(*id))
                .filter_map(|id| d.element(id))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for e in page.elements().iter().chain(added) {
        if !keep.contains(e.id.as_str()) {
            continue;
        }
        let mut copy = replaced(&e.id).unwrap_or(e).clone();
        copy.passthrough.clear();
        if trim && !ids.contains(&e.id) {
            // Context only: its label is not needed and costs the most to lay out,
            // and neither is the diagram of a live block.
            copy.label.clear();
            copy.metadata.retain(|(k, _)| k != diagrove_mermaid::ROLE);
        }
        if let Some(d) = draft {
            if let Some(g) = d.changed_geometry(&e.id) {
                copy.geometry = Some(g.clone());
            }
            if let Some(r) = d.changed_rotation(&e.id) {
                copy.style.set("rotation", &r.to_string());
            }
        }
        part.push(copy);
    }
    part
}

/// The preview of an edit in progress: the items of the elements a draft affects,
/// built with the draft applied. `scene.bounds` is the view's tile frame so that
/// the preview rasterises in register with the tiles.
pub struct Preview {
    pub scene: Scene,
    pub item_bounds: Vec<Option<Rect>>,
    /// Union of what the preview paints.
    pub area: Option<Rect>,
}

impl Preview {
    pub fn build(
        view: &PageView,
        m: &Model,
        fonts: &Fonts,
        ids: &HashSet<String>,
        d: &Draft,
    ) -> Self {
        let (mut scene, owner) = partial_scene(m, fonts, ids, Some(d), &view.stand_ins);
        // The generated shapes of a block are drawn with it.
        let wanted = |id: &str| ids.contains(owner.get(id).map_or(id, String::as_str));
        // Each image keeps its place among the items that stay.
        let mut kept_before = Vec::with_capacity(scene.items.len() + 1);
        let mut kept = 0;
        for item in &scene.items {
            kept_before.push(kept);
            kept += usize::from(wanted(&item.element));
        }
        scene
            .images
            .retain(|image| wanted(image.element.as_ref() as &str));
        for image in &mut scene.images {
            image.before = kept_before.get(image.before).copied().unwrap_or(kept);
        }
        scene.items.retain(|item| wanted(&item.element));
        scene.label_items.clear();
        scene.notes.clear();
        scene.bounds = view.scene.bounds;
        let item_bounds = all_item_bounds(&scene);
        let area = item_bounds
            .iter()
            .flatten()
            .copied()
            .reduce(|a, b| a.union(&b));
        Self {
            scene,
            item_bounds,
            area,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::Point;

    fn corpus(tier: &str) -> Vec<std::path::PathBuf> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus")
            .join(tier);
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "drawio"))
            .collect();
        files.sort();
        files
    }

    fn same_items(a: &PageView, b: &PageView, what: &str) {
        assert_eq!(
            a.scene.items.len(),
            b.scene.items.len(),
            "{what}: item count"
        );
        for (i, (x, y)) in a.scene.items.iter().zip(&b.scene.items).enumerate() {
            assert_eq!(x, y, "{what}: item {i} of element {}", x.element);
        }
        assert_eq!(a.scene.label_items, b.scene.label_items, "{what}: labels");
        let sorted = |v: &PageView| {
            let mut n: Vec<_> = v
                .scene
                .notes
                .iter()
                .map(|n| (n.element.clone(), n.message.clone()))
                .collect();
            n.sort();
            n
        };
        assert_eq!(sorted(a), sorted(b), "{what}: notes");
        assert_eq!(a.item_bounds, b.item_bounds, "{what}: item bounds");
    }

    /// Moving, resizing and rotating elements one after another and updating the
    /// view in place must give the display list a full build gives, on every page
    /// of the real and feature tiers and a sample of the unit tier.
    #[test]
    fn incremental_update_equals_a_full_build() {
        let fonts = Fonts::bundled();
        let mut files = corpus("real");
        files.extend(corpus("feature"));
        files.extend(corpus("unit").into_iter().step_by(7));
        let (mut edits, mut pages) = (0, 0);
        let mut worst: f64 = 0.0;
        for file in files {
            let import = diagrove_compat_drawio::import(&std::fs::read(&file).unwrap()).unwrap();
            for mut page in import.document.pages {
                let mut view = PageView::build(&page, &fonts);
                if !view.contiguous {
                    continue;
                }
                pages += 1;
                let ids: Vec<String> = page
                    .elements()
                    .iter()
                    .filter(|e| e.kind == ElementKind::Shape && e.geometry.is_some())
                    .map(|e| e.id.clone())
                    .collect();
                for (n, id) in ids.iter().enumerate().take(12) {
                    let e = page.get_mut(id).unwrap();
                    let g = e.geometry.as_mut().unwrap();
                    match n % 3 {
                        0 => {
                            g.x += 30.0;
                            g.y -= 20.0;
                        }
                        1 => {
                            g.width += 40.0;
                            g.height += 10.0;
                        }
                        _ => e.style.set("rotation", "30"),
                    }
                    let dirty = view.refresh(&page, &fonts, std::slice::from_ref(id), false);
                    let full = PageView::build(&page, &fonts);
                    let what = format!("{} {} edit {n} of {id}", file.display(), page.name);
                    same_items(&view, &full, &what);
                    // The bounds after an update in place are an estimate from what
                    // is painted; the builder's also hold label boxes and markers.
                    let (a, b) = (view.bounds, full.bounds);
                    let off = (a.x - b.x)
                        .abs()
                        .max((a.y - b.y).abs())
                        .max((a.right() - b.right()).abs())
                        .max((a.bottom() - b.bottom()).abs());
                    worst = worst.max(off);
                    if !view.painted_area(&HashSet::from([id.clone()])).is_empty() {
                        assert!(!dirty.is_empty(), "{what}: nothing marked stale");
                    }
                    edits += 1;
                }
            }
        }
        assert!(pages > 30 && edits > 200, "{pages} pages, {edits} edits");
        assert!(worst <= 64.0, "bounds estimate off by {worst}");
        println!("bounds estimate off by at most {worst}");
    }

    #[test]
    fn structural_refresh_keeps_the_tile_corner() {
        let fonts = Fonts::bundled();
        let bytes = include_bytes!("../../../corpus/unit/structure-flowchart.drawio");
        let mut page = diagrove_compat_drawio::import(bytes)
            .unwrap()
            .document
            .pages
            .remove(0);
        let mut view = PageView::build(&page, &fonts);
        let anchor = view.anchor();
        let id = page
            .elements()
            .iter()
            .find(|e| e.kind == ElementKind::Shape)
            .unwrap()
            .id
            .clone();
        page.get_mut(&id).unwrap().geometry.as_mut().unwrap().x -= 500.0;
        let dirty = view.refresh(&page, &fonts, std::slice::from_ref(&id), true);
        assert_eq!(view.anchor(), anchor);
        assert!(view.bounds.x < anchor.x - 400.0);
        assert!(dirty.len() >= 2);
        let moved = Point::new(view.bounds.x + 5.0, 0.0);
        assert!(moved.x < anchor.x);
    }

    #[test]
    fn preview_holds_only_the_affected_elements_with_the_draft_applied() {
        let fonts = Fonts::bundled();
        let bytes = include_bytes!("../../../corpus/unit/structure-flowchart.drawio");
        let page = diagrove_compat_drawio::import(bytes)
            .unwrap()
            .document
            .pages
            .remove(0);
        let view = PageView::build(&page, &fonts);
        let m = Model {
            page: &page,
            index: &view.index,
        };
        let id = page
            .elements()
            .iter()
            .find(|e| e.kind == ElementKind::Shape && !view.index.edges(&e.id).is_empty())
            .unwrap()
            .id
            .clone();
        let mut draft = Draft::default();
        crate::geometry::move_cells(&m, &mut draft, std::slice::from_ref(&id), 40.0, 30.0);
        let ids = affected(&page, &view.index, draft.touched(), &|_| true);
        assert!(ids.len() >= 2, "the shape and its edges");
        let preview = Preview::build(&view, &m, &fonts, &ids, &draft);
        assert!(!preview.scene.items.is_empty());
        assert!(preview.scene.items.iter().all(|i| ids.contains(&i.element)));
        let before = view.painted_area(&HashSet::from([id.clone()]));
        let old = before.iter().copied().reduce(|a, b| a.union(&b)).unwrap();
        let new = preview
            .scene
            .items
            .iter()
            .zip(&preview.item_bounds)
            .filter(|(i, _)| i.element == id)
            .filter_map(|(_, b)| *b)
            .reduce(|a, b| a.union(&b))
            .unwrap();
        assert!((new.x - old.x - 40.0).abs() < 1e-6 && (new.y - old.y - 30.0).abs() < 1e-6);
    }
}
