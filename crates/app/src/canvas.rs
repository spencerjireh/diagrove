//! The diagram canvas: page sheets, grid, the page's tiles, and the selection
//! overlays, plus the pointer and wheel input that pans, zooms and selects.

use diagrove_geom::Point;
use diagrove_model::ElementKind;
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::edit::{Mods, Target, ROTATION_HANDLE_SPACING};
use crate::editor::{Command, Editor, SelectMode, Viewport};
use crate::geometry::{rotation_handle, Handle};
use crate::hit::{Outline, STROKE_TOLERANCE};
use crate::theme::Palette;
use crate::tiles::{DeviceView, TileCache, TileKey, Update};
use crate::view::{PageView, Preview};

/// The view counts as resting this long after it last moved.
const SETTLE_MS: f64 = 120.0;
/// Rasterising time allowed per frame.
const RASTER_BUDGET_MS: f64 = 6.0;
/// Side of a resize handle, in points.
const HANDLE: f32 = 7.0;
/// How close to a handle's centre a press grabs it, in points.
const HANDLE_REACH: f64 = 6.0;
/// Largest side of the drag preview in device pixels; larger previews are shown
/// as outlines.
const MAX_OVERLAY: f64 = 4096.0;
/// Colour of alignment guides, as draw.io's.
const GUIDE: Color32 = Color32::from_rgb(0xff, 0x00, 0xff);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasStats {
    /// Device-pixel rectangle of the page's image on the whole surface:
    /// `[x, y, width, height]`. `None` without a page.
    pub image_px: Option<[f64; 4]>,
    /// Device-pixel rectangle of the canvas on the surface.
    pub canvas_px: [f64; 4],
    pub update: Update,
    /// Tiles on screen that still show the page as it was before an edit.
    pub stale: usize,
    /// Time spent drawing the drag preview this frame.
    pub overlay_ms: f64,
    pub tiles: usize,
    /// Pixels per page unit of the tiles drawn this frame.
    pub scale: f64,
}

#[derive(Default)]
pub struct Canvas {
    tiles: TileCache<egui::TextureHandle>,
    last_viewport: Option<Viewport>,
    last_move_ms: f64,
    /// Last pointer position and modifiers sent to the editor.
    last_pointer: Option<(Point, Mods)>,
    overlay: Option<Overlay>,
    pub stats: CanvasStats,
    /// Where the canvas was drawn this frame, for what is painted over it.
    pub rect: Option<egui::Rect>,
    /// The canvas's response this frame, for its context menu.
    pub response: Option<egui::Response>,
}

/// The drag preview as a texture.
struct Overlay {
    key: (u64, u64, u64, u64),
    texture: egui::TextureHandle,
    /// Device-pixel position relative to the tile corner, and size.
    px: (i32, i32),
    size: (u32, u32),
}

impl Canvas {
    /// The pointer over the canvas, in page units; `None` when it is elsewhere.
    pub fn pointer(&self) -> Option<Point> {
        self.last_pointer.map(|(p, _)| p)
    }

    /// Draws the canvas into the rest of `ui` and returns the commands its input
    /// produced.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        palette: &Palette,
        now_ms: f64,
    ) -> Vec<Command> {
        let rect = ui.available_rect_before_wrap();
        self.rect = Some(rect);
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        self.response = Some(response.clone());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, palette.canvas);
        editor.set_canvas_size(f64::from(rect.width()), f64::from(rect.height()));

        if !editor.has_document() {
            self.stats = CanvasStats::default();
            self.overlay = None;
            empty_hint(&painter, rect, palette);
            return Vec::new();
        }

        // Input first: a drag changes what this frame draws.
        let mut commands = Vec::new();
        self.input(ui, &response, rect, editor, &mut commands);
        let dirty = editor.take_dirty();
        let Some(view) = editor.view() else {
            return commands;
        };
        self.tiles.invalidate(&view, &dirty);
        let dragging = editor.is_editing();

        // The view moved if the viewport differs from last frame's.
        if self.last_viewport != Some(editor.viewport) {
            self.last_viewport = Some(editor.viewport);
            self.last_move_ms = now_ms;
        }
        let since_move = now_ms - self.last_move_ms;
        // During a drag expensive tiles wait, as they do while the view moves: the
        // preview is what has to keep up with the pointer.
        let settled = since_move >= SETTLE_MS && !dragging;

        let ppp = f64::from(ui.ctx().pixels_per_point());
        let (device, snapped) = device_view(&editor.viewport, &view, rect, ppp);
        let to_screen = |p: Point| -> Pos2 {
            let (x, y) = snapped.to_screen(p);
            Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32)
        };

        let sheets = self.paint_sheets(&painter, editor, &view, &to_screen, palette);
        if let Some(sheets) = sheets.filter(|_| editor.grid) {
            let clipped = painter.with_clip_rect(sheets.intersect(rect));
            paint_grid(&clipped, rect, &snapped, palette);
        }

        let ctx = ui.ctx().clone();
        let update = self.tiles.update(
            &view,
            editor.generation(),
            &device,
            settled,
            RASTER_BUDGET_MS,
            &|| crate::now_ms(),
            &mut |key: TileKey, raster| {
                let image = egui::ColorImage::from_rgba_premultiplied(
                    [raster.width as usize, raster.height as usize],
                    &raster.data,
                );
                ctx.load_texture(
                    format!("tile-{}-{}-{}", key.level, key.x, key.y),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            },
        );
        let corner_px = (f64::from(rect.min.x) * ppp, f64::from(rect.min.y) * ppp);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for tile in self.tiles.placed(&view, &device) {
            let min = Pos2::new(
                ((corner_px.0 + tile.x) / ppp) as f32,
                ((corner_px.1 + tile.y) / ppp) as f32,
            );
            let size = Vec2::new((tile.width / ppp) as f32, (tile.height / ppp) as f32);
            painter.image(
                tile.texture.id(),
                Rect::from_min_size(min, size),
                uv,
                Color32::WHITE,
            );
        }

        let overlay_start = crate::now_ms();
        let shown = self.paint_overlay(&painter, editor, &view, &device, corner_px, ppp);
        let overlay_ms = if shown {
            crate::now_ms() - overlay_start
        } else {
            0.0
        };
        let stale = self.tiles.stale();
        if update.missing == 0 && stale == 0 {
            editor.overlay_settled();
        }

        let bounds = view.bounds;
        self.stats = CanvasStats {
            image_px: (bounds.width > 0.0).then(|| {
                [
                    corner_px.0 + (bounds.x - device.origin_x) * device.scale,
                    corner_px.1 + (bounds.y - device.origin_y) * device.scale,
                    (bounds.width * device.scale).ceil(),
                    (bounds.height * device.scale).ceil(),
                ]
            }),
            canvas_px: [
                corner_px.0,
                corner_px.1,
                f64::from(rect.width()) * ppp,
                f64::from(rect.height()) * ppp,
            ],
            update,
            stale,
            overlay_ms,
            tiles: self.tiles.len(),
            scale: device.scale,
        };
        if dragging {
            // Pointer events repaint; the waiting tiles are drawn on release.
        } else if update.missing > 0 || update.background > 0 {
            if settled {
                ui.ctx().request_repaint();
            } else {
                let wait = (SETTLE_MS - since_move).max(1.0) / 1000.0;
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
        }

        // Overlays.
        if let Some(id) = editor.hover().filter(|id| !editor.is_selected(id)) {
            if let Some(outline) = view.hit.outline(id) {
                paint_outline(&painter, outline, &to_screen, palette, false);
            }
        }
        let zoom = snapped.zoom;
        if dragging {
            for (frame, degrees) in editor.gesture_outlines() {
                let outline = Outline {
                    kind: ElementKind::Shape,
                    bounds: frame,
                    frame: Some((frame, degrees)),
                    line: Vec::new(),
                    handles: Vec::new(),
                };
                paint_outline(&painter, &outline, &to_screen, palette, true);
            }
            if let Some(gesture) = editor.gesture() {
                paint_guides(&painter, gesture, &to_screen);
            }
        } else {
            let selection = editor.selection();
            for id in selection {
                if let Some(outline) = view.hit.outline(id) {
                    paint_outline(&painter, outline, &to_screen, palette, true);
                    if selection.len() <= 24
                        && !editor.is_read_only()
                        && !(selection.len() == 1 && outline.kind == ElementKind::Edge)
                    {
                        let single = selection.len() == 1;
                        paint_handles(&painter, outline, &to_screen, palette, single, zoom);
                    }
                }
            }
        }
        if !dragging {
            for id in editor.stale_blocks() {
                if let Some((frame, degrees)) = view.hit.outline(&id).and_then(|o| o.frame) {
                    let corner =
                        Point::new(frame.right(), frame.y).rotate_around(degrees, frame.center());
                    paint_error_badge(&painter, to_screen(corner), palette);
                }
            }
        }
        paint_edges(&painter, editor, &view, &to_screen, palette, dragging);
        if let Some(band) = editor.marquee() {
            let band = Rect::from_two_pos(
                to_screen(band.origin()),
                to_screen(Point::new(band.right(), band.bottom())),
            );
            painter.rect(
                band,
                0.0,
                palette.accent.gamma_multiply(0.12),
                Stroke::new(1.0, palette.accent),
                StrokeKind::Inside,
            );
        }
        commands
    }

    /// Draws the drag preview over the tiles, in their pixel grid. Returns whether
    /// there was one.
    fn paint_overlay(
        &mut self,
        painter: &egui::Painter,
        editor: &Editor,
        view: &PageView,
        device: &DeviceView,
        corner_px: (f64, f64),
        ppp: f64,
    ) -> bool {
        let Some((preview, serial)) = editor.overlay() else {
            self.overlay = None;
            return false;
        };
        let key = (
            serial,
            device.scale.to_bits(),
            device.origin_x.to_bits(),
            device.origin_y.to_bits(),
        );
        if self.overlay.as_ref().is_none_or(|o| o.key != key) {
            self.overlay = rasterize_overlay(painter.ctx(), &preview, view, device, key);
        }
        let Some(overlay) = &self.overlay else {
            return false;
        };
        let anchor = view.anchor();
        let min = Pos2::new(
            ((corner_px.0 + (anchor.x - device.origin_x) * device.scale + f64::from(overlay.px.0))
                / ppp) as f32,
            ((corner_px.1 + (anchor.y - device.origin_y) * device.scale + f64::from(overlay.px.1))
                / ppp) as f32,
        );
        let size = Vec2::new(
            (f64::from(overlay.size.0) / ppp) as f32,
            (f64::from(overlay.size.1) / ppp) as f32,
        );
        painter.image(
            overlay.texture.id(),
            Rect::from_min_size(min, size),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        true
    }

    fn input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        editor: &mut Editor,
        commands: &mut Vec<Command>,
    ) {
        let viewport = editor.viewport;
        let local = |pos: Pos2| (f64::from(pos.x - rect.min.x), f64::from(pos.y - rect.min.y));
        let page_at = |pos: Pos2| {
            let (x, y) = local(pos);
            viewport.to_page(x, y)
        };
        let tolerance = STROKE_TOLERANCE / 2.0 / viewport.zoom;
        let reach = HANDLE_REACH / viewport.zoom;
        let (scroll, zoom, modifiers, space, escape, touch_pan) = ui.input(|i| {
            (
                i.smooth_scroll_delta(),
                i.zoom_delta(),
                i.modifiers,
                i.key_down(egui::Key::Space),
                i.key_pressed(egui::Key::Escape),
                i.multi_touch().map(|t| t.translation_delta),
            )
        });
        let shift = modifiers.shift;
        let mods = Mods {
            shift,
            alt: modifiers.alt,
            ctrl: modifiers.command,
        };
        let wants_text = ui.ctx().egui_wants_keyboard_input();
        let space = space && !wants_text;
        let mode = if shift {
            SelectMode::Toggle
        } else {
            SelectMode::Replace
        };

        if response.contains_pointer() {
            let anchor = response.hover_pos().map(local);
            if zoom != 1.0 {
                commands.push(Command::ZoomBy {
                    factor: f64::from(zoom),
                    anchor,
                });
            } else if scroll != Vec2::ZERO {
                commands.push(Command::PanBy {
                    dx: f64::from(scroll.x),
                    dy: f64::from(scroll.y),
                });
            }
        }
        if let Some(delta) = touch_pan.filter(|d| *d != Vec2::ZERO) {
            commands.push(Command::PanBy {
                dx: f64::from(delta.x),
                dy: f64::from(delta.y),
            });
        }

        let panning = response.dragged_by(egui::PointerButton::Middle)
            || (space && response.dragged_by(egui::PointerButton::Primary));
        if panning {
            let delta = response.drag_delta();
            commands.push(Command::PanBy {
                dx: f64::from(delta.x),
                dy: f64::from(delta.y),
            });
            if editor.is_pressed() {
                editor.apply(Command::CancelGesture);
            }
        }
        // Pointer input goes to the editor as presses, moves and releases; it
        // decides what is a click, a drag or a rubber band.
        let (pressed, released, latest) = ui.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_released(egui::PointerButton::Primary),
                i.pointer.latest_pos(),
            )
        });
        if escape && editor.is_pressed() {
            editor.apply(Command::CancelGesture);
        }
        if !panning && !space {
            if pressed && response.hovered() {
                let origin = ui
                    .input(|i| i.pointer.press_origin())
                    .or(latest)
                    .map(page_at);
                if let Some(point) = origin {
                    editor.apply(Command::PointerDown { point, mods });
                    self.last_pointer = Some((point, mods));
                }
            }
            let inside = response.contains_pointer();
            if let Some(point) = latest
                .map(page_at)
                .filter(|_| inside || editor.is_pressed())
            {
                if self.last_pointer != Some((point, mods)) {
                    self.last_pointer = Some((point, mods));
                    editor.apply(Command::PointerMove { point, mods });
                }
            } else if self.last_pointer.take().is_some() {
                editor.apply(Command::PointerLeave);
            }
            if released && editor.is_pressed() {
                if let Some(point) = latest.map(page_at) {
                    editor.apply(Command::PointerUp { point, mods });
                } else {
                    editor.apply(Command::CancelGesture);
                }
            }
        }
        let _ = (tolerance, mode, shift);
        // A double click opens the source of a live block; the secondary button
        // selects what it is on before its menu opens.
        if !panning && !space {
            if let Some(pos) = response.interact_pointer_pos() {
                // A double click that follows another click closely counts as
                // a triple click; it opens the source all the same.
                if response.double_clicked() || response.triple_clicked() {
                    editor.apply(Command::DoubleClickAt {
                        point: page_at(pos),
                    });
                }
                if response.secondary_clicked() {
                    editor.apply(Command::ContextAt {
                        point: page_at(pos),
                    });
                }
            }
        }

        if space || panning {
            ui.ctx().set_cursor_icon(if panning {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        } else if editor.is_editing() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if let Some(pos) = response.hover_pos() {
            match editor.handle_at(page_at(pos), reach) {
                Some(Target::Rotate) => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                Some(Target::Resize(handle)) => ui.ctx().set_cursor_icon(resize_cursor(handle)),
                _ => {}
            }
        }
    }

    /// The page sheets: the page format repeated to cover the drawing, as one
    /// sheet-coloured area with the sheet boundaries marked.
    fn paint_sheets(
        &self,
        painter: &egui::Painter,
        editor: &Editor,
        view: &PageView,
        to_screen: &dyn Fn(Point) -> Pos2,
        palette: &Palette,
    ) -> Option<Rect> {
        let background = editor
            .page()
            .and_then(|p| p.settings.background.as_deref())
            .and_then(diagrove_style::Color::parse)
            .map_or(Color32::WHITE, |c| Color32::from_rgb(c.r, c.g, c.b));
        let bounds = view.bounds;
        let area = match editor.page_sheet() {
            Some(sheet) if bounds.width > 0.0 => {
                let x0 = (bounds.x / sheet.width).floor() * sheet.width;
                let y0 = (bounds.y / sheet.height).floor() * sheet.height;
                let x1 = (bounds.right() / sheet.width).ceil() * sheet.width;
                let y1 = (bounds.bottom() / sheet.height).ceil() * sheet.height;
                let cols = ((x1 - x0) / sheet.width).round().min(64.0) as usize;
                let rows = ((y1 - y0) / sheet.height).round().min(64.0) as usize;
                Some((
                    diagrove_geom::Rect::new(x0, y0, x1 - x0, y1 - y0),
                    sheet,
                    cols,
                    rows,
                ))
            }
            Some(sheet) => Some((sheet, sheet, 1, 1)),
            None if bounds.width > 0.0 => Some((bounds.grow(40.0), bounds.grow(40.0), 1, 1)),
            None => None,
        };
        let (area, sheet, cols, rows) = area?;
        let screen = Rect::from_min_max(
            to_screen(area.origin()),
            to_screen(Point::new(area.right(), area.bottom())),
        );
        painter.rect_filled(screen, 0.0, background);
        painter.rect_stroke(
            screen,
            0.0,
            Stroke::new(1.0, palette.border),
            StrokeKind::Outside,
        );
        let divider = Stroke::new(1.0, Color32::from_rgb(0xc4, 0xc4, 0xc4));
        for col in 1..cols {
            let x = to_screen(Point::new(area.x + col as f64 * sheet.width, 0.0)).x;
            dashed(
                painter,
                Pos2::new(x, screen.top()),
                Pos2::new(x, screen.bottom()),
                divider,
            );
        }
        for row in 1..rows {
            let y = to_screen(Point::new(0.0, area.y + row as f64 * sheet.height)).y;
            dashed(
                painter,
                Pos2::new(screen.left(), y),
                Pos2::new(screen.right(), y),
                divider,
            );
        }
        Some(screen)
    }
}

/// The device-pixel view for the tiles, and the viewport moved by the fraction of
/// a pixel that puts the image's pixel grid on device pixels. Overlays use the
/// moved viewport so that they stay registered with the picture.
fn device_view(
    viewport: &Viewport,
    view: &PageView,
    rect: Rect,
    ppp: f64,
) -> (DeviceView, Viewport) {
    let scale = viewport.zoom * ppp;
    let bounds = view.scene.bounds;
    let corner = (f64::from(rect.min.x) * ppp, f64::from(rect.min.y) * ppp);
    let snap = |page: f64, origin: f64, corner: f64| {
        let absolute = corner + (page - origin) * scale;
        page - (absolute.round() - corner) / scale
    };
    let origin_x = snap(bounds.x, viewport.origin.x, corner.0);
    let origin_y = snap(bounds.y, viewport.origin.y, corner.1);
    (
        DeviceView {
            origin_x,
            origin_y,
            scale,
            width: f64::from(rect.width()) * ppp,
            height: f64::from(rect.height()) * ppp,
        },
        Viewport {
            origin: Point::new(origin_x, origin_y),
            zoom: viewport.zoom,
        },
    )
}

/// The mark on a live block that shows its last good diagram because its source
/// is refused: a filled disc with an exclamation mark at the block's corner.
fn paint_error_badge(painter: &egui::Painter, corner: Pos2, palette: &Palette) {
    const RADIUS: f32 = 9.0;
    let centre = corner + Vec2::new(-RADIUS, RADIUS);
    painter.circle(
        centre,
        RADIUS,
        palette.warn,
        Stroke::new(1.5, palette.panel),
    );
    painter.text(
        centre,
        egui::Align2::CENTER_CENTER,
        crate::text::MERMAID_ERROR_BADGE,
        crate::theme::bold(13.0),
        palette.panel,
    );
}

fn empty_hint(painter: &egui::Painter, rect: Rect, palette: &Palette) {
    painter.text(
        rect.center() - Vec2::new(0.0, 12.0),
        egui::Align2::CENTER_CENTER,
        crate::text::EMPTY_TITLE,
        crate::theme::bold(17.0),
        palette.text,
    );
    painter.text(
        rect.center() + Vec2::new(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        crate::text::EMPTY_HINT,
        egui::FontId::proportional(13.0),
        palette.text_dim,
    );
}

fn dashed(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0));
}

/// Grid lines over the visible sheet area. Lines closer together than a few pixels
/// are left out; every fourth line is stronger, as in draw.io.
fn paint_grid(painter: &egui::Painter, rect: Rect, viewport: &Viewport, palette: &Palette) {
    const GRID: f64 = 10.0;
    let mut step = GRID;
    let mut majors_only = false;
    if step * viewport.zoom < 5.0 {
        step *= 4.0;
        majors_only = true;
    }
    if step * viewport.zoom < 5.0 {
        return;
    }
    let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
    let first_x = (viewport.origin.x / step).floor() as i64;
    let last_x = ((viewport.origin.x + w / viewport.zoom) / step).ceil() as i64;
    let first_y = (viewport.origin.y / step).floor() as i64;
    let last_y = ((viewport.origin.y + h / viewport.zoom) / step).ceil() as i64;
    let stroke_of = |index: i64| {
        let major = majors_only || index.rem_euclid(4) == 0;
        Stroke::new(
            1.0,
            if major {
                palette.grid_major
            } else {
                palette.grid_minor
            },
        )
    };
    for i in first_x..=last_x {
        let x = rect.min.x + ((i as f64 * step - viewport.origin.x) * viewport.zoom) as f32;
        painter.vline(x.round() + 0.5, rect.y_range(), stroke_of(i));
    }
    for i in first_y..=last_y {
        let y = rect.min.y + ((i as f64 * step - viewport.origin.y) * viewport.zoom) as f32;
        painter.hline(rect.x_range(), y.round() + 0.5, stroke_of(i));
    }
}

/// Corners of a shape's frame on screen, rotated as the shape is.
fn frame_corners(outline: &Outline, to_screen: &dyn Fn(Point) -> Pos2) -> Option<[Pos2; 4]> {
    let (frame, degrees) = outline.frame?;
    let centre = frame.center();
    let corner = |x: f64, y: f64| to_screen(Point::new(x, y).rotate_around(degrees, centre));
    Some([
        corner(frame.x, frame.y),
        corner(frame.right(), frame.y),
        corner(frame.right(), frame.bottom()),
        corner(frame.x, frame.bottom()),
    ])
}

fn paint_outline(
    painter: &egui::Painter,
    outline: &Outline,
    to_screen: &dyn Fn(Point) -> Pos2,
    palette: &Palette,
    selected: bool,
) {
    let stroke = if selected {
        Stroke::new(1.5, palette.accent)
    } else {
        Stroke::new(2.0, palette.accent.gamma_multiply(0.55))
    };
    match outline.kind {
        ElementKind::Edge => {
            for line in &outline.line {
                let points: Vec<Pos2> = line.iter().map(|p| to_screen(*p)).collect();
                if selected {
                    painter.extend(egui::Shape::dashed_line(&points, stroke, 5.0, 3.0));
                } else {
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
        }
        _ => {
            let Some(corners) = frame_corners(outline, to_screen) else {
                return;
            };
            let mut ring = corners.to_vec();
            ring.push(corners[0]);
            if selected {
                painter.extend(egui::Shape::dashed_line(&ring, stroke, 5.0, 3.0));
            } else {
                painter.add(egui::Shape::line(ring, stroke));
            }
        }
    }
}

fn resize_cursor(handle: Handle) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match handle {
        Handle::TopLeft | Handle::BottomRight => C::ResizeNwSe,
        Handle::TopRight | Handle::BottomLeft => C::ResizeNeSw,
        Handle::Top | Handle::Bottom => C::ResizeVertical,
        Handle::Left | Handle::Right => C::ResizeHorizontal,
    }
}

/// Rasterises the part of the preview that is in view, in the tiles' pixel grid.
fn rasterize_overlay(
    ctx: &egui::Context,
    preview: &Preview,
    view: &PageView,
    device: &DeviceView,
    key: (u64, u64, u64, u64),
) -> Option<Overlay> {
    let area = preview.area?;
    let anchor = view.anchor();
    let scale = device.scale;
    // In device pixels from the tile corner, cut to the canvas.
    let view_x0 = (device.origin_x - anchor.x) * scale;
    let view_y0 = (device.origin_y - anchor.y) * scale;
    let x0 = ((area.x - anchor.x) * scale).floor().max(view_x0.floor());
    let y0 = ((area.y - anchor.y) * scale).floor().max(view_y0.floor());
    let x1 = ((area.right() - anchor.x) * scale)
        .ceil()
        .min((view_x0 + device.width).ceil());
    let y1 = ((area.bottom() - anchor.y) * scale)
        .ceil()
        .min((view_y0 + device.height).ceil());
    let (w, h) = (x1 - x0, y1 - y0);
    if !(w >= 1.0 && h >= 1.0 && w <= MAX_OVERLAY && h <= MAX_OVERLAY) {
        return None;
    }
    let region = diagrove_geom::Rect::new(
        anchor.x + x0 / scale,
        anchor.y + y0 / scale,
        w / scale,
        h / scale,
    );
    let items: Vec<usize> = preview
        .item_bounds
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let b = (*b)?;
            (b.x < region.right()
                && b.right() > region.x
                && b.y < region.bottom()
                && b.bottom() > region.y)
                .then_some(i)
        })
        .collect();
    let raster = diagrove_render::rasterize_region(
        &preview.scene,
        scale,
        (x0 as i32, y0 as i32),
        (w as u32, h as u32),
        &items,
    )?;
    let image = egui::ColorImage::from_rgba_premultiplied(
        [raster.width as usize, raster.height as usize],
        &raster.data,
    );
    Some(Overlay {
        key,
        texture: ctx.load_texture("drag-preview", image, egui::TextureOptions::LINEAR),
        px: (x0 as i32, y0 as i32),
        size: (raster.width, raster.height),
    })
}

/// Alignment guides of a move: lines across the shapes that line up, and markers
/// between shapes kept at equal distances.
fn paint_guides(
    painter: &egui::Painter,
    gesture: &crate::edit::Gesture,
    to_screen: &dyn Fn(Point) -> Pos2,
) {
    let stroke = Stroke::new(1.0, GUIDE);
    for line in &gesture.lines {
        let (a, b) = (to_screen(line.from), to_screen(line.to));
        if line.page {
            painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 4.0, 3.0));
        } else {
            painter.line_segment([a, b], stroke);
        }
    }
    for (from, to) in &gesture.distances {
        let (a, b) = (to_screen(*from), to_screen(*to));
        painter.line_segment([a, b], stroke);
        let along = (b - a).normalized();
        let across = Vec2::new(-along.y, along.x) * 4.0;
        if across.is_finite() {
            painter.line_segment([a - across, a + across], stroke);
            painter.line_segment([b - across, b + across], stroke);
        }
    }
}

/// Resize and rotate handles of a selected element.
/// Connection points and hover arrows under the pointer, the handles of the
/// selected edge, and the shape an edge being dragged would connect to.
fn paint_edges(
    painter: &egui::Painter,
    editor: &mut Editor,
    view: &PageView,
    to_screen: &dyn Fn(Point) -> Pos2,
    palette: &Palette,
    dragging: bool,
) {
    let accent = palette.accent;
    let hover = editor.hover_state().clone();
    let focus = match editor.edge_drag() {
        Some(drag) if drag.started => {
            if let Some(outline) = drag.target.as_deref().and_then(|id| view.hit.outline(id)) {
                paint_outline(painter, outline, to_screen, palette, true);
            }
            drag.focus.clone()
        }
        _ => hover.focus.clone(),
    };
    if let Some(f) = focus {
        for (i, (_, p)) in f.points.iter().enumerate() {
            let at = to_screen(*p);
            if Some(i) == f.current {
                painter.circle(
                    at,
                    4.0,
                    accent.gamma_multiply(0.4),
                    Stroke::new(1.5, accent),
                );
            } else {
                let d = 2.5;
                let stroke = Stroke::new(1.0, accent);
                painter.line_segment([at + Vec2::new(-d, -d), at + Vec2::new(d, d)], stroke);
                painter.line_segment([at + Vec2::new(-d, d), at + Vec2::new(d, -d)], stroke);
            }
        }
    }
    if dragging || editor.is_pressed() {
        return;
    }
    if let Some((_, arrows)) = &hover.arrows {
        for (arrow, r) in arrows {
            let (a, b) = (
                to_screen(r.origin()),
                to_screen(Point::new(r.right(), r.bottom())),
            );
            let (c, w, h) = (Rect::from_two_pos(a, b).center(), b.x - a.x, b.y - a.y);
            let pts = match arrow {
                crate::connect::Arrow::Up => [
                    c + Vec2::new(0.0, -h / 2.0),
                    c + Vec2::new(w / 2.0, h / 2.0),
                    c + Vec2::new(-w / 2.0, h / 2.0),
                ],
                crate::connect::Arrow::Down => [
                    c + Vec2::new(0.0, h / 2.0),
                    c + Vec2::new(w / 2.0, -h / 2.0),
                    c + Vec2::new(-w / 2.0, -h / 2.0),
                ],
                crate::connect::Arrow::Left => [
                    c + Vec2::new(-w / 2.0, 0.0),
                    c + Vec2::new(w / 2.0, -h / 2.0),
                    c + Vec2::new(w / 2.0, h / 2.0),
                ],
                crate::connect::Arrow::Right => [
                    c + Vec2::new(w / 2.0, 0.0),
                    c + Vec2::new(-w / 2.0, -h / 2.0),
                    c + Vec2::new(-w / 2.0, h / 2.0),
                ],
            };
            painter.add(egui::Shape::convex_polygon(
                pts.to_vec(),
                accent.gamma_multiply(0.35),
                Stroke::NONE,
            ));
        }
    }
    if let Some(h) = editor.edge_handles() {
        let last = h.bends.len() - 1;
        for c in &h.virtuals {
            painter.circle(
                to_screen(*c),
                3.5,
                accent.gamma_multiply(0.3),
                Stroke::new(1.0, accent.gamma_multiply(0.6)),
            );
        }
        for (i, (c, size)) in h.bends.iter().enumerate() {
            let at = to_screen(*c);
            if i == 0 || i == last {
                let fill = if *size > crate::edges::HANDLE {
                    accent
                } else {
                    palette.on_accent
                };
                painter.circle(at, 5.0, fill, Stroke::new(1.5, accent));
            } else {
                painter.circle(at, 4.0, palette.on_accent, Stroke::new(1.5, accent));
            }
        }
        if let Some(l) = h.label {
            painter.circle(
                to_screen(l),
                4.0,
                Color32::from_rgb(0xff, 0xd7, 0x00),
                Stroke::new(1.0, Color32::from_rgb(0xc0, 0x90, 0x00)),
            );
        }
    }
}

fn paint_handles(
    painter: &egui::Painter,
    outline: &Outline,
    to_screen: &dyn Fn(Point) -> Pos2,
    palette: &Palette,
    with_rotate: bool,
    zoom: f64,
) {
    let knob = |at: Pos2| {
        painter.rect(
            Rect::from_center_size(at, Vec2::splat(HANDLE)),
            1.5,
            palette.on_accent,
            Stroke::new(1.5, palette.accent),
            StrokeKind::Inside,
        );
    };
    if outline.kind == ElementKind::Edge {
        for p in &outline.handles {
            painter.circle(
                to_screen(*p),
                4.5,
                palette.on_accent,
                Stroke::new(1.5, palette.accent),
            );
        }
        return;
    }
    let Some(c) = frame_corners(outline, to_screen) else {
        return;
    };
    let mid = |a: Pos2, b: Pos2| a + (b - a) * 0.5;
    for at in [
        c[0],
        mid(c[0], c[1]),
        c[1],
        mid(c[1], c[2]),
        c[2],
        mid(c[2], c[3]),
        c[3],
        mid(c[3], c[0]),
    ] {
        knob(at);
    }
    if let (true, Some((frame, degrees))) = (with_rotate, outline.frame) {
        // Outside the top right corner, where draw.io puts it.
        let at = rotation_handle(frame, ROTATION_HANDLE_SPACING / zoom)
            .rotate_around(degrees, frame.center());
        let at = to_screen(at);
        painter.circle(at, 5.0, palette.on_accent, Stroke::new(1.5, palette.accent));
        painter.circle_stroke(at, 2.0, Stroke::new(1.0, palette.accent));
    }
}
