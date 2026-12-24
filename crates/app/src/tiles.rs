//! The canvas's picture of the page: tiles rasterised by the CPU renderer.
//!
//! The page is drawn by the same code that writes PNGs (`diagrove_render`), cut into
//! square tiles in the pixel grid of the image `diagrove render` would produce at the
//! current scale. The GPU only composites the tiles. At a scale of 1 the canvas
//! therefore shows the reference render pixel for pixel, and at any other scale it
//! shows what the reference renderer would draw at that scale, so the picture is
//! sharp at every zoom once its tiles exist.
//!
//! Rasterising is the expensive part, so it is budgeted per frame and tiles are
//! kept. While tiles of the current scale are missing, tiles of other scales are
//! drawn stretched underneath: the last scale that was complete, and a low-detail
//! overview of the whole page that is never dropped.
//!
//! This module holds the bookkeeping and is independent of the GPU: `T` is whatever
//! the caller turns a raster into (a texture).

use std::collections::HashMap;

use diagrove_geom::Rect;
use diagrove_render::Raster;

use crate::view::PageView;

/// Tile edge in pixels.
pub const TILE: i32 = 512;
/// Tiles kept before the least recently drawn are dropped (about 1 MB each).
const CAPACITY: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileKey {
    /// Bits of the scale (pixels per page unit).
    pub level: u64,
    pub x: i32,
    pub y: i32,
}

impl TileKey {
    pub fn scale(&self) -> f64 {
        f64::from_bits(self.level)
    }
}

enum Slot<T> {
    /// Nothing paints here; no texture is needed.
    Empty,
    Ready(T),
}

struct Entry<T> {
    slot: Slot<T>,
    last_drawn: u64,
    /// The page changed under this tile; it is drawn until its replacement exists.
    stale: bool,
}

/// Where a tile goes on screen and which part of it holds pixels.
pub struct Placed<'a, T> {
    pub texture: &'a T,
    /// Screen rectangle in device pixels, relative to the canvas corner.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// True when the tile is drawn at its own resolution.
    pub exact: bool,
}

/// The canvas view in device pixels: `device = (page - origin) * scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceView {
    /// Page coordinate at the canvas corner, already snapped so that the image's
    /// pixel grid falls on device pixels.
    pub origin_x: f64,
    pub origin_y: f64,
    pub scale: f64,
    pub width: f64,
    pub height: f64,
}

pub struct TileCache<T> {
    generation: u64,
    entries: HashMap<TileKey, Entry<T>>,
    frame: u64,
    /// The last scale at which every visible tile was present.
    complete_level: Option<u64>,
    /// Running cost of one tile at the current scale, in milliseconds.
    cost_ms: f64,
    /// Bits of the scale of the last update.
    level: u64,
}

impl<T> Default for TileCache<T> {
    fn default() -> Self {
        Self {
            generation: u64::MAX,
            entries: HashMap::new(),
            frame: 0,
            complete_level: None,
            cost_ms: 0.0,
            level: 0,
        }
    }
}

/// The area tiles are made for: the tile frame and whatever is drawn outside it
/// (an edit can put things left of or above the frame's corner).
fn extent(page: &PageView) -> Rect {
    if page.bounds.width > 0.0 && page.bounds.height > 0.0 {
        page.scene.bounds.union(&page.bounds)
    } else {
        page.scene.bounds
    }
}

/// Range of tile indices that hold `lo..hi` (page units from the tile corner).
fn tile_range(lo: f64, hi: f64, scale: f64) -> (i64, i64) {
    let tile = f64::from(TILE);
    let limit = f64::from(i32::MAX / 4);
    let first = ((lo * scale).floor().clamp(-limit, limit) / tile).floor() as i64;
    let last = ((hi * scale).ceil().clamp(-limit, limit) / tile).ceil() as i64 - 1;
    (first, last)
}

/// Page rectangle of a tile.
fn tile_area(page: &PageView, key: TileKey) -> Rect {
    let scale = key.scale();
    let anchor = page.anchor();
    Rect::new(
        anchor.x + f64::from(key.x) * f64::from(TILE) / scale,
        anchor.y + f64::from(key.y) * f64::from(TILE) / scale,
        f64::from(TILE) / scale,
        f64::from(TILE) / scale,
    )
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// The tiles at `scale` that intersect the view, nearest the view centre first.
/// Tiles are numbered from the frame's corner and may have negative indices.
fn visible_tiles(page: &PageView, view: &DeviceView, scale: f64, margin: i32) -> Vec<TileKey> {
    let extent = extent(page);
    if !(extent.width > 0.0 && extent.height > 0.0) {
        return Vec::new();
    }
    let anchor = page.anchor();
    let (min_x, max_x) = tile_range(extent.x - anchor.x, extent.right() - anchor.x, scale);
    let (min_y, max_y) = tile_range(extent.y - anchor.y, extent.bottom() - anchor.y, scale);
    // The view rectangle in image pixels.
    let left = (view.origin_x - anchor.x) * scale;
    let top = (view.origin_y - anchor.y) * scale;
    let ratio = scale / view.scale;
    let right = left + view.width * ratio;
    let bottom = top + view.height * ratio;
    let tile = f64::from(TILE);
    let x0 = ((left / tile).floor() as i64 - i64::from(margin)).max(min_x);
    let y0 = ((top / tile).floor() as i64 - i64::from(margin)).max(min_y);
    let x1 = (((right / tile).ceil() as i64 - 1) + i64::from(margin)).min(max_x);
    let y1 = (((bottom / tile).ceil() as i64 - 1) + i64::from(margin)).min(max_y);
    let mut keys = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            keys.push(TileKey {
                level: scale.to_bits(),
                x: x as i32,
                y: y as i32,
            });
        }
    }
    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let distance = |k: &TileKey| {
        let (tx, ty) = (
            (f64::from(k.x) + 0.5) * tile - cx,
            (f64::from(k.y) + 0.5) * tile - cy,
        );
        tx * tx + ty * ty
    };
    keys.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    keys
}

/// A view that shows the whole page at `scale`.
fn whole_view(page: &PageView, scale: f64) -> DeviceView {
    let extent = extent(page);
    DeviceView {
        origin_x: extent.x,
        origin_y: extent.y,
        scale,
        width: extent.width * scale,
        height: extent.height * scale,
    }
}

/// Rasterises one tile. `None` when nothing paints in it. Items the page view
/// hides (a drag preview draws them) are left out.
pub fn rasterize(view: &PageView, key: TileKey) -> Option<Raster> {
    let scale = key.scale();
    let (px, py) = (key.x.checked_mul(TILE)?, key.y.checked_mul(TILE)?);
    let area = tile_area(view, key);
    let items: Vec<usize> = view
        .item_bounds
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let b = (*b)?;
            (overlaps(&b, &area) && !view.is_hidden(i)).then_some(i)
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    diagrove_render::rasterize_region(
        &view.scene,
        scale,
        (px, py),
        (TILE as u32, TILE as u32),
        &items,
    )
}

/// What one frame's update did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Update {
    /// Tiles rasterised this frame and the time that took.
    pub rasterized: usize,
    pub raster_ms: f64,
    /// Visible tiles of the current scale still missing.
    pub missing: usize,
    /// Tiles outside the view or of the overview still to do.
    pub background: usize,
}

impl<T> TileCache<T> {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.complete_level = None;
    }

    /// Marks the tiles under `areas` (page units) as out of date. Tiles of the
    /// scale last drawn stay on screen until they are redrawn; others are dropped.
    pub fn invalidate(&mut self, page: &PageView, areas: &[Rect]) {
        if areas.is_empty() {
            return;
        }
        let level = self.level;
        self.entries.retain(|key, entry| {
            let area = tile_area(page, *key);
            if !areas.iter().any(|a| overlaps(a, &area)) {
                return true;
            }
            entry.stale = true;
            key.level == level && matches!(entry.slot, Slot::Ready(_))
        });
        if self.entries.values().any(|e| e.stale) || self.complete_level == Some(level) {
            self.complete_level = None;
        }
    }

    /// Tiles on screen that are waiting to be redrawn.
    pub fn stale(&self) -> usize {
        self.entries.values().filter(|e| e.stale).count()
    }

    /// Brings the cache up to date for this frame.
    ///
    /// `generation` identifies the scene; a new one drops everything. `settled` is
    /// false while the user is zooming or panning: expensive tiles then wait, and
    /// the stretched stand-ins are shown. `budget_ms` bounds the rasterising time;
    /// `now` returns milliseconds and `upload` turns a raster into `T`.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        page: &PageView,
        generation: u64,
        view: &DeviceView,
        settled: bool,
        budget_ms: f64,
        now: &dyn Fn() -> f64,
        upload: &mut dyn FnMut(TileKey, &Raster) -> T,
    ) -> Update {
        if generation != self.generation {
            self.clear();
            self.generation = generation;
        }
        self.frame += 1;
        let level = view.scale.to_bits();
        self.level = level;
        // The cost of a tile at the last scale is kept as the estimate for a new one:
        // during a continuous zoom every frame has a new scale, and starting each
        // from "unknown, so try one" would rasterise an expensive tile every frame.

        let visible = visible_tiles(page, view, view.scale, 0);
        let overview = page.overview_scale;
        let mut queue: Vec<(TileKey, bool)> = Vec::new();
        for key in &visible {
            match self.entries.get_mut(key) {
                Some(entry) => {
                    entry.last_drawn = self.frame;
                    if entry.stale {
                        queue.push((*key, true));
                    }
                }
                None => queue.push((*key, true)),
            }
        }
        let missing_before = queue.len();
        // Cheap tiles are drawn while the view moves; expensive ones wait until it
        // rests, because one of them would cost more than a frame.
        let interactive_ok = self.cost_ms <= budget_ms;
        let mut background = 0;
        if settled {
            if overview.to_bits() != level {
                let whole = whole_view(page, overview);
                for key in visible_tiles(page, &whole, overview, 0) {
                    if !self.entries.contains_key(&key) {
                        queue.push((key, false));
                        background += 1;
                    }
                }
            }
            for key in visible_tiles(page, view, view.scale, 1) {
                if !self.entries.contains_key(&key) && !queue.iter().any(|(k, _)| *k == key) {
                    queue.push((key, false));
                    background += 1;
                }
            }
        }

        let mut update = Update::default();
        let start = now();
        for (key, is_visible) in queue {
            if !settled && !(is_visible && interactive_ok) {
                continue;
            }
            if update.rasterized > 0 && now() - start >= budget_ms {
                break;
            }
            let t0 = now();
            let slot = match rasterize(page, key) {
                Some(raster) => Slot::Ready(upload(key, &raster)),
                None => Slot::Empty,
            };
            let spent = now() - t0;
            if key.level == level && matches!(slot, Slot::Ready(_)) {
                self.cost_ms = if self.cost_ms == 0.0 {
                    spent
                } else {
                    self.cost_ms * 0.7 + spent * 0.3
                };
            }
            self.entries.insert(
                key,
                Entry {
                    slot,
                    last_drawn: self.frame,
                    stale: false,
                },
            );
            update.rasterized += 1;
            if is_visible {
                update.missing += 1;
            } else {
                background -= 1;
            }
        }
        update.raster_ms = now() - start;
        update.missing = missing_before - update.missing;
        update.background = background;

        if update.missing == 0 {
            self.complete_level = Some(level);
            // Stand-ins of other scales are no longer needed.
            let overview_bits = overview.to_bits();
            self.entries
                .retain(|k, _| k.level == level || k.level == overview_bits);
        }
        self.evict(level, overview.to_bits());
        update
    }

    fn evict(&mut self, level: u64, overview: u64) {
        if self.entries.len() <= CAPACITY {
            return;
        }
        let mut candidates: Vec<(u64, bool, TileKey)> = self
            .entries
            .iter()
            .filter(|(k, _)| k.level != overview)
            .map(|(k, e)| (e.last_drawn, k.level == level, *k))
            .collect();
        // Other scales first, then the least recently drawn.
        candidates.sort_by_key(|(last, current, _)| (*current, *last));
        let excess = self.entries.len() - CAPACITY;
        for (last, _, key) in candidates.into_iter().take(excess) {
            if last < self.frame {
                self.entries.remove(&key);
            }
        }
    }

    /// The tiles to draw, bottom first: the overview, then the last complete scale,
    /// then the current one. Stand-ins are left out once the current scale covers
    /// the view.
    pub fn placed(&self, page: &PageView, view: &DeviceView) -> Vec<Placed<'_, T>> {
        let anchor = page.anchor();
        let level = view.scale.to_bits();
        let mut levels: Vec<u64> = Vec::new();
        if self.complete_level != Some(level) {
            levels.push(page.overview_scale.to_bits());
            if let Some(previous) = self.complete_level {
                levels.push(previous);
            }
        }
        levels.push(level);
        levels.dedup();
        let mut out = Vec::new();
        for (i, &bits) in levels.iter().enumerate() {
            if i + 1 < levels.len() && bits == level {
                continue;
            }
            let scale = f64::from_bits(bits);
            let ratio = view.scale / scale;
            // Screen position of the tile corner, in device pixels.
            let ox = (anchor.x - view.origin_x) * view.scale;
            let oy = (anchor.y - view.origin_y) * view.scale;
            for key in visible_tiles(page, view, scale, 0) {
                let Some(Entry {
                    slot: Slot::Ready(texture),
                    ..
                }) = self.entries.get(&key)
                else {
                    continue;
                };
                let (px, py) = (key.x * TILE, key.y * TILE);
                out.push(Placed {
                    texture,
                    x: ox + f64::from(px) * ratio,
                    y: oy + f64::from(py) * ratio,
                    width: f64::from(TILE) * ratio,
                    height: f64::from(TILE) * ratio,
                    exact: bits == level,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_text::Fonts;
    use std::cell::Cell;

    fn page_view(bytes: &[u8]) -> PageView {
        let import = diagrove_compat_drawio::import(bytes).unwrap();
        PageView::build(&import.document.pages[0], &Fonts::bundled())
    }

    fn whole(page: &PageView, scale: f64) -> DeviceView {
        let b = page.scene.bounds;
        DeviceView {
            origin_x: b.x,
            origin_y: b.y,
            scale,
            width: (b.width * scale).ceil(),
            height: (b.height * scale).ceil(),
        }
    }

    /// Tiles put back together must be the image the PNG renderer produces: this is
    /// what makes the canvas match `diagrove render` at 100%. Checked on every page of
    /// the real and feature tiers at 100%, and at two other scales on the first page.
    #[test]
    fn tiles_reassemble_into_the_reference_render() {
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
        let fonts = Fonts::bundled();
        let mut pages = 0;
        for tier in ["real", "feature"] {
            let mut files: Vec<_> = std::fs::read_dir(corpus.join(tier))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|e| e == "drawio"))
                .collect();
            files.sort();
            for file in files {
                let import =
                    diagrove_compat_drawio::import(&std::fs::read(&file).unwrap()).unwrap();
                for (n, page) in import.document.pages.iter().enumerate() {
                    let view = PageView::build(page, &fonts);
                    let scales: &[f64] = if n == 0 { &[1.0, 0.6, 2.0] } else { &[1.0] };
                    for &scale in scales {
                        let Some((differing, worst)) = reassembly_difference(&view, scale) else {
                            continue;
                        };
                        // At 100% the tiles are the reference image, except along
                        // thin curves whose control points are not on the binary
                        // grid (the wave of a document shape): the rasteriser
                        // evaluates those in single precision, so the tile offset
                        // moves the coverage of some of their pixels by a few
                        // levels. At other scales the tile offset is subtracted
                        // from scaled coordinates in single precision, which does
                        // the same to a few edge pixels.
                        let ok = if scale == 1.0 {
                            worst <= 4 && differing <= 128
                        } else {
                            worst <= 4 && differing <= 64
                        };
                        assert!(
                            ok,
                            "{} page {} at scale {scale}: {differing} pixels differ, by up to {worst}",
                            file.display(),
                            n + 1
                        );
                        pages += 1;
                    }
                }
            }
        }
        assert!(pages > 40);
    }

    /// Number of pixels that differ between the tiles of a page and the PNG
    /// renderer's image, and the largest channel difference; `None` if the page has
    /// nothing to render.
    fn reassembly_difference(page: &PageView, scale: f64) -> Option<(usize, u8)> {
        let png = diagrove_render::to_png(
            &page.scene,
            diagrove_render::PngOptions {
                scale,
                background: None,
            },
        )
        .ok()?;
        let reference = image::load_from_memory(&png).unwrap().to_rgba8();
        let (w, h) = reference.dimensions();
        let mut assembled = vec![0u8; (w * h * 4) as usize];
        let view = whole(page, scale);
        for key in visible_tiles(page, &view, scale, 0) {
            let Some(tile) = rasterize(page, key) else {
                continue;
            };
            // Tiles are whole squares; the image ends inside the last ones.
            let (px, py) = ((key.x * TILE) as usize, (key.y * TILE) as usize);
            let cols = (tile.width as usize).min((w as usize).saturating_sub(px));
            for row in 0..(tile.height as usize).min((h as usize).saturating_sub(py)) {
                let src = row * tile.width as usize * 4;
                let dst = ((py + row) * w as usize + px) * 4;
                assembled[dst..dst + cols * 4].copy_from_slice(&tile.data[src..src + cols * 4]);
            }
        }
        // The PNG holds straight alpha; the tiles are premultiplied.
        let mut differing = 0;
        let mut worst = 0;
        for (ours, theirs) in assembled.chunks_exact(4).zip(reference.pixels()) {
            let a = u32::from(theirs.0[3]);
            let pre = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            let expected = [
                pre(theirs.0[0]),
                pre(theirs.0[1]),
                pre(theirs.0[2]),
                theirs.0[3],
            ];
            // Unpremultiplying for the PNG and premultiplying again can move a
            // channel of a translucent pixel by one.
            let slack = u8::from(a != 255 && a != 0);
            let diff = ours
                .iter()
                .zip(expected)
                .map(|(o, e)| o.abs_diff(e))
                .max()
                .unwrap_or(0);
            if diff > slack {
                differing += 1;
                worst = worst.max(diff);
            }
        }
        Some((differing, worst))
    }

    #[test]
    fn update_fills_the_view_within_budget_and_then_reports_nothing_missing() {
        let page = page_view(include_bytes!(
            "../../../corpus/real/architecture-web-service.drawio"
        ));
        let mut cache: TileCache<TileKey> = TileCache::default();
        let view = whole(&page, 2.0);
        let clock = Cell::new(0.0);
        // Every reading of the clock advances it by 5 ms, so a 6 ms budget allows
        // one tile per frame.
        let now = || {
            clock.set(clock.get() + 5.0);
            clock.get()
        };
        let mut frames = 0;
        loop {
            let update = cache.update(&page, 1, &view, true, 6.0, &now, &mut |k, _| k);
            frames += 1;
            assert!(update.rasterized <= 1);
            if update.missing == 0 && update.background == 0 {
                break;
            }
            assert!(frames < 200, "tiles never completed");
        }
        assert!(frames > 2);
        let placed = cache.placed(&page, &view);
        assert!(!placed.is_empty());
        assert!(placed.iter().all(|p| p.exact));
        // A new scene drops everything.
        cache.update(&page, 2, &view, false, 0.0, &now, &mut |k, _| k);
        assert!(cache.placed(&page, &view).iter().all(|p| p.exact));
    }

    #[test]
    fn stand_ins_show_while_the_new_scale_is_missing() {
        let page = page_view(include_bytes!(
            "../../../corpus/real/architecture-web-service.drawio"
        ));
        let mut cache: TileCache<TileKey> = TileCache::default();
        let now = || 0.0;
        let first = whole(&page, 1.0);
        while {
            let u = cache.update(&page, 1, &first, true, 1e9, &now, &mut |k, _| k);
            u.missing + u.background > 0
        } {}
        // Zooming: not settled, and a cost estimate above the budget keeps the new
        // scale from being drawn yet.
        let zoomed = whole(&page, 1.3);
        cache.cost_ms = 0.0;
        let update = cache.update(&page, 1, &zoomed, false, -1.0, &now, &mut |k, _| k);
        assert!(update.missing > 0);
        let placed = cache.placed(&page, &zoomed);
        assert!(!placed.is_empty());
        assert!(placed.iter().all(|p| !p.exact));
        // Settled: the new scale is drawn and the stand-ins go.
        let update = cache.update(&page, 1, &zoomed, true, 1e9, &now, &mut |k, _| k);
        assert_eq!(update.missing, 0);
        assert!(cache.placed(&page, &zoomed).iter().all(|p| p.exact));
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;
    use diagrove_text::Fonts;

    /// After an element moves, only the tiles under its old and new places are
    /// redrawn, and the redrawn picture is the one a fresh cache would draw.
    #[test]
    fn an_edit_redraws_only_the_tiles_it_touches() {
        let bytes = include_bytes!("../../../corpus/real/architecture-web-service.drawio");
        let mut page = diagrove_compat_drawio::import(bytes)
            .unwrap()
            .document
            .pages
            .remove(0);
        let fonts = Fonts::bundled();
        let mut view = PageView::build(&page, &fonts);
        let device = whole_view(&view, 4.0);
        let now = || 0.0;
        let mut cache: TileCache<Raster> = TileCache::default();
        while {
            let u = cache.update(&view, 1, &device, true, 1e9, &now, &mut |_, r| r.clone());
            u.missing + u.background > 0
        } {}
        let total = cache
            .entries
            .keys()
            .filter(|k| k.level == device.scale.to_bits())
            .count();
        assert!(total >= 12, "{total} tiles");

        let id = page
            .elements()
            .iter()
            .find(|e| {
                e.kind == diagrove_model::ElementKind::Shape
                    && e.geometry
                        .as_ref()
                        .is_some_and(|g| g.width > 0.0 && g.width < 200.0)
                    && view.index.children(&e.id).is_empty()
                    && view.index.edges(&e.id).is_empty()
                    && !view
                        .painted_area(&std::collections::HashSet::from([e.id.clone()]))
                        .is_empty()
            })
            .expect("a free-standing shape")
            .id
            .clone();
        page.get_mut(&id).unwrap().geometry.as_mut().unwrap().x += 20.0;
        let dirty = view.refresh(&page, &fonts, std::slice::from_ref(&id), false);
        cache.invalidate(&view, &dirty);
        let stale = cache.stale();
        assert!(
            stale >= 1 && stale < total,
            "{stale} of {total} tiles stale"
        );
        let mut redrawn = 0;
        while {
            let u = cache.update(&view, 1, &device, true, 1e9, &now, &mut |_, r| r.clone());
            redrawn += u.rasterized;
            u.missing + u.background > 0
        } {}
        assert_eq!(cache.stale(), 0);

        let mut fresh: TileCache<Raster> = TileCache::default();
        while {
            let u = fresh.update(&view, 1, &device, true, 1e9, &now, &mut |_, r| r.clone());
            u.missing + u.background > 0
        } {}
        assert!(redrawn < fresh.entries.len());
        for (key, entry) in &fresh.entries {
            let other = cache
                .entries
                .get(key)
                .unwrap_or_else(|| panic!("missing {key:?}"));
            match (&entry.slot, &other.slot) {
                (Slot::Empty, Slot::Empty) => {}
                (Slot::Ready(a), Slot::Ready(b)) => assert!(a.data == b.data, "{key:?} differs"),
                _ => panic!("{key:?}: one cache has pixels, the other none"),
            }
        }
    }
}
