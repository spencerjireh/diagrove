//! Editor state and the single seam through which it changes.
//!
//! The shell never mutates [`Editor`] directly: every change, from opening a file to
//! a selection click, is a [`Command`] passed to [`Editor::apply`].
//!
//! The open document lives in a [`Replica`]. Commands that edit it become
//! operations ([`crate::edit`]) applied as one undo step; the replica answers with
//! the changes, and the page's display list and the canvas tiles are brought up to
//! date from those ([`crate::view`]). A drag is previewed without touching the
//! document and becomes operations when the pointer is released.
//!
//! Seams left for later work: creating elements (shape library, connecting edges)
//! is `Op::CreateElement` through [`Editor::run`]; label and style editing are
//! `Op::SetLabel` and `Op::SetStyle` the same way; a second replica's updates are
//! `Replica::import`, whose changes go to `apply_changes`.

use std::collections::HashSet;
use std::rc::Rc;

use diagrove_compat_drawio::clipboard::Paste;
use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_replica::{Change, Fields, Op, Replica};
use diagrove_text::Fonts;

use crate::edges::{self, EdgeDrag, Handles, Hover, Probe};
use crate::edit::{self, Gesture, Mods, Target};
use crate::excalidraw::{self, Reader};
use crate::geometry::{rotation_handle, Draft, Handle, Model, GRID};
use crate::hit;
use crate::mermaid::{self, Blocks, Splice};
use crate::view::{affected, PageView, Preview};

/// How close to a handle a press grabs it, in screen points.
pub const HANDLE_REACH: f64 = 6.0;

/// Arrow-key moves this close together are one undo step, as in draw.io.
const NUDGE_GROUP_MS: f64 = 400.0;

/// Keystrokes in the source panel this close together are one undo step.
const TYPING_GROUP_MS: f64 = 1000.0;

/// Smallest and largest zoom the viewport accepts.
pub const MIN_ZOOM: f64 = 0.02;
pub const MAX_ZOOM: f64 = 32.0;
/// Factor of one zoom step (menu, toolbar, keyboard).
pub const ZOOM_STEP: f64 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Shapes,
    Format,
    Notes,
    Shortcuts,
}

/// How a pick changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    /// Replace the selection (plain click).
    Replace,
    /// Add if absent, remove if present (shift-click).
    Toggle,
}

/// Everything the shell can ask the editor to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Open the bytes of a file under a display name: a `.drawio` file, or an
    /// Excalidraw scene (found by content), which opens as a new document named
    /// after the file with `.drawio` as extension.
    Open {
        name: String,
        bytes: Vec<u8>,
    },
    SetPage(usize),
    NextPage,
    PreviousPage,
    /// A click at a page position; `tolerance` is the hit slack in page units.
    ClickAt {
        point: Point,
        tolerance: f64,
        mode: SelectMode,
    },
    /// Rubber-band selection of everything inside `rect` (page units).
    Marquee {
        rect: Rect,
        mode: SelectMode,
    },
    SelectElements(Vec<String>),
    SelectAll,
    SelectNone,
    SelectShapes,
    SelectEdges,
    /// Pointer moved; `None` when it left the canvas.
    HoverAt {
        point: Option<Point>,
        tolerance: f64,
    },
    /// Move the view by a distance in screen points.
    PanBy {
        dx: f64,
        dy: f64,
    },
    /// Multiply the zoom, keeping the page point under `anchor` (screen points from
    /// the canvas corner) fixed; `None` anchors at the canvas centre.
    ZoomBy {
        factor: f64,
        anchor: Option<(f64, f64)>,
    },
    SetZoom(f64),
    /// Fit the drawing in the canvas.
    Fit,
    /// Fit one page sheet in the canvas.
    FitPage,
    ZoomToSelection,
    /// 100% with the drawing's corner near the canvas corner.
    ResetView,
    SetTheme(ThemeChoice),
    ToggleGrid,
    TogglePanel(Panel),
    DismissError,
    Undo,
    Redo,
    /// Delete the selection; with `include_edges` also the edges attached to it.
    Delete {
        include_edges: bool,
    },
    Duplicate,
    /// Text pasted from the clipboard. An Excalidraw scene is inserted as cells
    /// in the middle of the view, selected, as one undo step; any other text
    /// does nothing.
    Paste(String),
    ToFront,
    ToBack,
    Group,
    Ungroup,
    /// Move the selection by a distance in page units (arrow keys). `now_ms`
    /// groups quick repeats into one undo step.
    Nudge {
        dx: f64,
        dy: f64,
        now_ms: f64,
    },
    /// Change the size of the selected shapes (Ctrl+arrow keys).
    ResizeBy {
        dx: f64,
        dy: f64,
        now_ms: f64,
    },
    /// The primary button went down at `point` and a drag began: grabs a handle of
    /// the selection or an element, if there is one. `reach` is how close to a
    /// handle counts, in page units. `add` keeps the selection (Shift).
    Press {
        point: Point,
        tolerance: f64,
        reach: f64,
        add: bool,
    },
    /// The drag continues at `point`.
    DragTo {
        point: Point,
        mods: Mods,
    },
    /// The button was released: the drag becomes an edit.
    EndGesture,
    CancelGesture,
    /// The primary button went down at `point` (page units). With
    /// [`Command::PointerMove`] and [`Command::PointerUp`] this is the whole of
    /// pointer input: what a press grabs, when a press becomes a drag, clicks,
    /// rubber bands, drawing edges and editing them, and what hovering shows.
    PointerDown {
        point: Point,
        mods: Mods,
    },
    /// The pointer moved, with the button down or not.
    PointerMove {
        point: Point,
        mods: Mods,
    },
    /// The primary button was released.
    PointerUp {
        point: Point,
        mods: Mods,
    },
    /// The pointer left the canvas.
    PointerLeave,
    /// The document as it is now has been saved.
    MarkSaved,
    /// The document as it was at this edit position (`Editor::save_position`)
    /// has been saved; edits made since stay unsaved.
    MarkSavedAt(i64),
    /// Read-only: the document can be looked at, selected and exported, but no
    /// command changes it (a viewer's server document, a view link).
    SetReadOnly(bool),
    /// The name the document is shown and downloaded under.
    Rename(String),
    /// Adds a live Mermaid block with the default source in the middle of the
    /// view, selects it and opens its source panel.
    InsertMermaid,
    /// A double click at `point`: on a live block it opens the source panel.
    DoubleClickAt {
        point: Point,
    },
    /// The secondary button was clicked at `point`: what is under it is selected
    /// unless it already is, for the context menu.
    ContextAt {
        point: Point,
    },
    /// Turns every selected live block into ordinary shapes, as one undo step;
    /// the former blocks stay selected. Nothing happens while the source of one
    /// of them is refused.
    Detach,
    /// Opens the source panel of the selected block.
    OpenSource,
    CloseSource,
    /// One edit typed in the source panel: `delete` characters of the source at
    /// character `at` become `insert`. `now_ms` groups quick keystrokes into one
    /// undo step.
    SpliceSource {
        at: usize,
        delete: usize,
        insert: String,
        now_ms: f64,
    },
}

/// What the source panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceView<'a> {
    /// The block.
    pub id: &'a str,
    pub source: &'a str,
    /// Why the source is refused.
    pub error: Option<&'a str>,
    /// The name of the diagram type.
    pub kind: &'static str,
}

/// The visible part of the page: `screen = (page - origin) * zoom`, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Page coordinate shown at the canvas's top-left corner.
    pub origin: Point,
    pub zoom: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            origin: Point::ZERO,
            zoom: 1.0,
        }
    }
}

impl Viewport {
    pub fn to_screen(&self, p: Point) -> (f64, f64) {
        (
            (p.x - self.origin.x) * self.zoom,
            (p.y - self.origin.y) * self.zoom,
        )
    }

    pub fn to_page(&self, x: f64, y: f64) -> Point {
        Point::new(self.origin.x + x / self.zoom, self.origin.y + y / self.zoom)
    }
}

struct Loaded {
    name: String,
    replica: Replica,
    warnings: Vec<String>,
    /// The notes of the last "Export as Excalidraw" of this document, if any.
    exported: Option<Vec<String>>,
    /// Page keys in page order.
    keys: Vec<String>,
    views: Vec<Option<Rc<PageView>>>,
}

pub struct Editor {
    fonts: Fonts,
    loaded: Option<Loaded>,
    page: usize,
    /// Changes whenever the displayed scene does, so caches know to drop tiles.
    generation: u64,
    pub viewport: Viewport,
    /// Canvas size in points, reported by the canvas each frame.
    canvas_size: (f64, f64),
    /// The view shows the whole drawing and should keep doing so while the canvas
    /// changes size (the panels settle over the first frames, the window is
    /// resized). Cleared as soon as the user moves the view.
    keep_fitted: bool,
    selection: Vec<String>,
    hover: Option<String>,
    pub theme: ThemeChoice,
    pub grid: bool,
    pub show_shapes: bool,
    pub show_format: bool,
    pub show_notes: bool,
    pub show_shortcuts: bool,
    error: Option<String>,
    /// Areas of the current page whose tiles are out of date, for the canvas.
    dirty_rects: Vec<Rect>,
    gesture: Option<Gesture>,
    /// The picture of the drag in progress, or of the one just finished while the
    /// tiles catch up.
    preview: Option<Rc<Preview>>,
    preview_serial: u64,
    settling: bool,
    /// Elements the preview draws; the tiles leave them out.
    lifted: HashSet<String>,
    /// Number of edits applied, counting undo as minus one.
    position: i64,
    /// `position` when the document was last saved or opened.
    saved: Option<i64>,
    /// An undo group of arrow-key moves is open until this time.
    nudge_until: Option<f64>,
    /// The press in progress, between `PointerDown` and `PointerUp`.
    pressed: Option<Pressed>,
    /// An edge being drawn, or a handle of the selected edge being dragged.
    edge_drag: Option<EdgeDrag>,
    /// Connection points and hover arrows under the pointer.
    hover_state: Hover,
    /// The rubber band in progress: where it started and where the pointer is.
    marquee: Option<(Point, Point)>,
    /// No command changes the document.
    read_only: bool,
    /// What is known of the live blocks' sources.
    blocks: Blocks,
    /// The block whose source panel is open; it is on the current page and
    /// selected.
    source_panel: Option<String>,
    /// The open undo group (`nudge_until`) is one of typing in the source panel.
    typing_group: bool,
    /// Undo or redo ran since the source panel last asked.
    undone: bool,
}

/// Commands that change the document, refused while it is read-only.
fn changes_document(command: &Command) -> bool {
    matches!(
        command,
        Command::Undo
            | Command::Redo
            | Command::Delete { .. }
            | Command::Duplicate
            | Command::Paste(_)
            | Command::ToFront
            | Command::ToBack
            | Command::Group
            | Command::Ungroup
            | Command::Nudge { .. }
            | Command::ResizeBy { .. }
            | Command::Press { .. }
            | Command::DragTo { .. }
            | Command::InsertMermaid
            | Command::SpliceSource { .. }
            | Command::Detach
    )
}

/// What a press grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressKind {
    /// An edge drag, in `Editor::edge_drag`.
    Edge,
    /// A handle of the selection or an element: a drag moves, resizes or rotates.
    Cell,
    /// Empty canvas: a drag is a rubber band.
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pressed {
    at: Point,
    mods: Mods,
    kind: PressKind,
    dragging: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    pub fn new() -> Self {
        Self {
            fonts: Fonts::bundled(),
            loaded: None,
            page: 0,
            generation: 0,
            viewport: Viewport::default(),
            canvas_size: (0.0, 0.0),
            keep_fitted: false,
            selection: Vec::new(),
            hover: None,
            theme: ThemeChoice::System,
            grid: true,
            show_shapes: true,
            show_format: true,
            show_notes: false,
            show_shortcuts: false,
            error: None,
            dirty_rects: Vec::new(),
            gesture: None,
            preview: None,
            preview_serial: 0,
            settling: false,
            lifted: HashSet::new(),
            position: 0,
            saved: Some(0),
            nudge_until: None,
            pressed: None,
            edge_drag: None,
            hover_state: Hover::default(),
            marquee: None,
            read_only: false,
            blocks: Blocks::default(),
            source_panel: None,
            typing_group: false,
            undone: false,
        }
    }

    // ---- read access -------------------------------------------------------

    pub fn has_document(&self) -> bool {
        self.loaded.is_some()
    }

    pub fn document_name(&self) -> Option<&str> {
        self.loaded.as_ref().map(|l| l.name.as_str())
    }

    pub fn page_names(&self) -> Vec<String> {
        self.loaded.as_ref().map_or_else(Vec::new, |l| {
            l.replica
                .document()
                .pages
                .iter()
                .map(|p| p.name.clone())
                .collect()
        })
    }

    pub fn page_index(&self) -> usize {
        self.page
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn page(&self) -> Option<&Page> {
        self.loaded
            .as_ref()
            .and_then(|l| l.replica.document().pages.get(self.page))
    }

    fn page_key(&self) -> Option<String> {
        self.loaded.as_ref()?.keys.get(self.page).cloned()
    }

    /// True when the document differs from what was opened or last saved.
    /// True when no command may change the document.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The edit position, to pass back with `Command::MarkSavedAt` when a save
    /// that started now has finished.
    pub fn save_position(&self) -> i64 {
        self.position
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.position)
    }

    pub fn can_undo(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| l.replica.can_undo())
    }

    pub fn can_redo(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| l.replica.can_redo())
    }

    /// The document as `.drawio` text.
    pub fn export(&self) -> Option<String> {
        self.loaded
            .as_ref()
            .map(|l| diagrove_compat_drawio::export(l.replica.document()))
    }

    /// Areas of the page whose tiles are out of date since the last call.
    pub fn take_dirty(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.dirty_rects)
    }

    pub fn gesture(&self) -> Option<&Gesture> {
        self.gesture.as_ref()
    }

    /// The edge being drawn or changed.
    pub fn edge_drag(&self) -> Option<&EdgeDrag> {
        self.edge_drag.as_ref()
    }

    /// True while the button is down on the canvas.
    pub fn is_pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// True while a drag edits something (not a rubber band).
    pub fn is_editing(&self) -> bool {
        self.gesture.is_some() || self.edge_drag.as_ref().is_some_and(|d| d.started)
    }

    /// Connection points and hover arrows to show.
    pub fn hover_state(&self) -> &Hover {
        &self.hover_state
    }

    /// The rubber band being dragged, in page units.
    pub fn marquee(&self) -> Option<Rect> {
        self.marquee.map(|(a, b)| Rect::from_points(a, b))
    }

    /// The handles of the selected edge, when one edge is selected.
    pub fn edge_handles(&mut self) -> Option<Handles> {
        if self.read_only {
            return None;
        }
        let [id] = self.selection.as_slice() else {
            return None;
        };
        let id = id.clone();
        let view = self.view()?;
        let page = self.page()?;
        let m = Model {
            page,
            index: &view.index,
        };
        edges::handles(&m, &Draft::default(), &view.hit, &id, &self.viewport)
    }

    /// The picture to draw over the tiles, and a number that changes with it.
    pub fn overlay(&self) -> Option<(Rc<Preview>, u64)> {
        self.preview.clone().map(|p| (p, self.preview_serial))
    }

    /// Told by the canvas once the tiles show the finished edit.
    pub fn overlay_settled(&mut self) {
        if self.settling {
            self.settling = false;
            self.preview = None;
        }
    }

    /// Outlines of what a drag too large to redraw live would change.
    pub fn gesture_outlines(&mut self) -> Vec<(Rect, f64)> {
        let Some(view) = self.view() else {
            return Vec::new();
        };
        match (self.page(), &self.gesture) {
            (Some(page), Some(g)) if g.outline_only => g.outlines(&Model {
                page,
                index: &view.index,
            }),
            _ => Vec::new(),
        }
    }

    /// The current page prepared for display, built on first use.
    pub fn view(&mut self) -> Option<Rc<PageView>> {
        let loaded = self.loaded.as_mut()?;
        let page = loaded.replica.document().pages.get(self.page)?;
        let slot = loaded.views.get_mut(self.page)?;
        if slot.is_none() {
            let key = loaded.keys.get(self.page)?;
            self.blocks.track(key, page);
            let stand_ins = self.blocks.stand_ins(key);
            *slot = Some(Rc::new(PageView::build_with(page, &self.fonts, stand_ins)));
        }
        slot.clone()
    }

    // ---- live Mermaid blocks (crate::mermaid) --------------------------------

    /// The source panel, when it is open.
    pub fn source_panel(&self) -> Option<SourceView<'_>> {
        let id = self.source_panel.as_deref()?;
        let element = self.page()?.get(id)?;
        let key = self.loaded.as_ref()?.keys.get(self.page)?;
        Some(SourceView {
            id,
            source: &element.label,
            error: self.blocks.error(key, id),
            kind: mermaid::kind_name(&element.label),
        })
    }

    /// True once after an undo or redo: the source panel then puts the caret at
    /// the end of what the step changed, as a text editor does, instead of moving
    /// it as for someone else's change.
    pub fn take_undone(&mut self) -> bool {
        std::mem::take(&mut self.undone)
    }

    /// The blocks of the current page that show their last good diagram because
    /// their source is refused.
    pub fn stale_blocks(&self) -> Vec<String> {
        self.loaded
            .as_ref()
            .and_then(|l| l.keys.get(self.page))
            .map(|key| self.blocks.stand_ins(key).into_keys().collect())
            .unwrap_or_default()
    }

    /// The selected elements that are live blocks.
    pub fn selected_blocks(&self) -> Vec<&Element> {
        self.selected_elements()
            .into_iter()
            .filter(|e| mermaid::is_block(e))
            .collect()
    }

    /// Why the source of a block of the current page is refused.
    pub fn block_error(&self, id: &str) -> Option<&str> {
        let key = self.loaded.as_ref()?.keys.get(self.page)?;
        self.blocks.error(key, id)
    }

    /// Closes the source panel when its block is no longer there or selected.
    fn sync_source_panel(&mut self) {
        let Some(id) = self.source_panel.as_deref() else {
            return;
        };
        let there = self.is_selected(id)
            && self
                .page()
                .and_then(|p| p.get(id))
                .is_some_and(mermaid::is_block);
        if !there {
            self.source_panel = None;
        }
    }

    fn insert_mermaid(&mut self) {
        self.cancel_gesture();
        let centre = self.visible_area().center();
        let (Some(page), Some(key)) = (self.page(), self.page_key()) else {
            return;
        };
        let id = edit::fresh_id(page, &HashSet::new());
        let Some(op) = mermaid::insert_op(page, &key, &id, centre) else {
            return;
        };
        if self.run(vec![op]) {
            self.note_edit();
            self.selection = vec![id.clone()];
            self.source_panel = Some(id);
        }
    }

    /// Pasted text: a scene is imported and its cells inserted; anything else is
    /// left alone, as before there was a paste.
    fn paste(&mut self, text: &str) {
        if !self.has_document() || !excalidraw::is_pasted_scene(text) {
            return;
        }
        match diagrove_excalidraw::import(text.as_bytes()) {
            Ok(imported) => {
                let paste = excalidraw::as_paste(&imported.document);
                self.insert_paste(paste, imported.notes);
            }
            Err(e) => self.error = Some(format!("{}: {e}", crate::text::PASTE_REFUSED)),
        }
    }

    /// Inserts pasted cells with their bounding box centred in the view (at whole
    /// units), on top of the layer new cells go into, selects them, and adds
    /// `notes` to the document's warnings. One undo step.
    pub(crate) fn insert_paste(&mut self, mut paste: Paste, notes: Vec<String>) {
        self.cancel_gesture();
        if let Some(bounds) = paste.bounds() {
            let (from, to) = (bounds.center(), self.visible_area().center());
            paste.translate((to.x - from.x).round(), (to.y - from.y).round());
        }
        let (Some(page), Some(key)) = (self.page(), self.page_key()) else {
            return;
        };
        let Some(layer) = edit::insert_layer(page) else {
            return;
        };
        let outcome = edit::paste_ops(page, &key, &layer.id, &paste);
        if self.run(outcome.ops) {
            self.note_edit();
            self.selection = outcome.select.unwrap_or_default();
            self.keep_selection_that_exists();
        }
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.warnings.extend(notes);
        }
    }

    fn open_source_at(&mut self, point: Point) {
        let tolerance = self.hit_tolerance();
        let Some(id) = self.pick(point, tolerance) else {
            return;
        };
        if self
            .page()
            .and_then(|p| p.get(&id))
            .is_some_and(mermaid::is_block)
        {
            self.cancel_gesture();
            self.selection = vec![id.clone()];
            self.source_panel = Some(id);
        }
    }

    /// True when "Detach to shapes" applies: a live block is selected, the source
    /// of no selected block is refused, and the document can be edited.
    pub fn can_detach(&self) -> bool {
        let blocks = self.selected_blocks();
        !self.read_only
            && !blocks.is_empty()
            && blocks.iter().all(|b| self.block_error(&b.id).is_none())
    }

    fn detach(&mut self) {
        if !self.can_detach() {
            return;
        }
        let Some(key) = self.page_key() else { return };
        let ops: Vec<Op> = self
            .selected_blocks()
            .iter()
            .map(|b| Op::Detach {
                page: key.clone(),
                id: b.id.clone(),
            })
            .collect();
        self.cancel_gesture();
        if self.run(ops) {
            self.note_edit();
        }
    }

    fn open_source(&mut self) {
        if let [block] = self.selected_blocks().as_slice() {
            self.source_panel = Some(block.id.clone());
        }
    }

    /// One edit of the open source, with the size rule: when the natural size of
    /// the diagram changes, the block is resized to it at the scale it had, in the
    /// same undo step.
    fn splice_source(&mut self, splice: Splice, now_ms: f64) {
        self.cancel_gesture();
        let Some(id) = self.source_panel.clone() else {
            return;
        };
        let (Some(page), Some(key)) = (self.page(), self.page_key()) else {
            return;
        };
        let Some(element) = page.get(&id) else { return };
        let Some(source) = mermaid::spliced(&element.label, &splice) else {
            return;
        };
        let rect = element
            .geometry
            .as_ref()
            .map(diagrove_model::Geometry::rect);
        let before = self.blocks.natural(&key, &id);
        let mut ops = vec![Op::SpliceLabel {
            page: key.clone(),
            id: id.clone(),
            at: splice.at,
            delete: splice.delete,
            insert: splice.insert,
        }];
        if let (Some(rect), Ok(natural)) = (rect, diagrove_mermaid::live::check(&source)) {
            if let Some(to) = mermaid::resized(rect, before, natural) {
                ops.push(Op::Resize { page: key, id, to });
            }
        }
        let continuing = self.typing_group && self.nudge_until.is_some_and(|until| now_ms <= until);
        if !continuing {
            self.close_nudge();
            if let Some(loaded) = self.loaded.as_mut() {
                loaded.replica.begin_group();
            }
        }
        self.typing_group = true;
        self.nudge_until = Some(now_ms + TYPING_GROUP_MS);
        if self.run_grouped(ops) && !continuing {
            self.note_edit();
        }
    }

    pub fn import_warnings(&self) -> Vec<String> {
        self.loaded
            .as_ref()
            .map_or_else(Vec::new, |l| l.warnings.clone())
    }

    /// The notes of the last "Export as Excalidraw" of the open document: `None`
    /// until it has been exported, an empty list when the export had none.
    pub fn export_notes(&self) -> Option<&[String]> {
        self.loaded.as_ref()?.exported.as_deref()
    }

    /// Keeps the notes of an Excalidraw export for the Notes panel. The document
    /// itself is not touched.
    pub fn set_export_notes(&mut self, notes: Vec<String>) {
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.exported = Some(notes);
        }
    }

    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.iter().any(|s| s == id)
    }

    pub fn hover(&self) -> Option<&str> {
        self.hover.as_deref()
    }

    pub fn selected_elements(&self) -> Vec<&Element> {
        let Some(page) = self.page() else {
            return Vec::new();
        };
        self.selection
            .iter()
            .filter_map(|id| page.get(id))
            .collect()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn canvas_size(&self) -> (f64, f64) {
        self.canvas_size
    }

    /// Told by the canvas each frame. Not a command: it is a fact about the window,
    /// not a change someone asked for.
    pub fn set_canvas_size(&mut self, width: f64, height: f64) {
        let changed = (width, height) != self.canvas_size;
        self.canvas_size = (width, height);
        if self.keep_fitted && changed && width > 1.0 && height > 1.0 {
            self.fit_drawing();
        }
    }

    // ---- the seam ----------------------------------------------------------

    pub fn apply(&mut self, command: Command) {
        self.apply_command(command);
        self.sync_source_panel();
    }

    fn apply_command(&mut self, command: Command) {
        if matches!(
            command,
            Command::PanBy { .. }
                | Command::ZoomBy { .. }
                | Command::SetZoom(_)
                | Command::FitPage
                | Command::ZoomToSelection
                | Command::ResetView
        ) {
            self.keep_fitted = false;
        }
        if self.read_only && changes_document(&command) {
            return;
        }
        let command = match command {
            // Read-only, a press can only select: no handles, arrows or drags.
            Command::PointerDown { point, mods } if self.read_only => {
                self.read_only_press(point, mods);
                return;
            }
            other => other,
        };
        match command {
            Command::Open { name, bytes } => self.open(name, &bytes),
            Command::SetPage(index) => self.set_page(index),
            Command::NextPage => self.set_page(self.page + 1),
            Command::PreviousPage => {
                if self.page > 0 {
                    self.set_page(self.page - 1);
                }
            }
            Command::ClickAt {
                point,
                tolerance,
                mode,
            } => self.click(point, tolerance, mode),
            Command::Marquee { rect, mode } => {
                let ids = self
                    .view()
                    .zip(self.page())
                    .map(|(view, page)| view.hit.in_rect(page, rect))
                    .unwrap_or_default();
                self.select_many(ids, mode);
            }
            Command::SelectElements(ids) => {
                let ids = match self.page() {
                    Some(page) => ids
                        .into_iter()
                        .filter(|id| page.get(id).is_some())
                        .collect(),
                    None => Vec::new(),
                };
                self.selection = ids;
            }
            Command::SelectAll => self.select_where(|_| true),
            Command::SelectNone => self.selection.clear(),
            Command::SelectShapes => self.select_where(|e| e.kind == ElementKind::Shape),
            Command::SelectEdges => self.select_where(|e| e.kind == ElementKind::Edge),
            Command::HoverAt { point, tolerance } => {
                self.hover = point.and_then(|p| self.pick(p, tolerance));
            }
            Command::PanBy { dx, dy } => {
                self.viewport.origin.x -= dx / self.viewport.zoom;
                self.viewport.origin.y -= dy / self.viewport.zoom;
            }
            Command::ZoomBy { factor, anchor } => {
                if factor.is_finite() && factor > 0.0 {
                    let anchor =
                        anchor.unwrap_or((self.canvas_size.0 / 2.0, self.canvas_size.1 / 2.0));
                    self.zoom_to(self.viewport.zoom * factor, anchor);
                }
            }
            Command::SetZoom(zoom) => {
                if zoom.is_finite() && zoom > 0.0 {
                    let centre = (self.canvas_size.0 / 2.0, self.canvas_size.1 / 2.0);
                    self.zoom_to(zoom, centre);
                }
            }
            Command::Fit => self.fit_drawing(),
            Command::FitPage => {
                if let Some(sheet) = self.page_sheet() {
                    self.fit_rect(sheet, 1.0);
                }
            }
            Command::ZoomToSelection => {
                if let Some(rect) = self.selection_bounds() {
                    self.fit_rect(rect, MAX_ZOOM);
                }
            }
            Command::ResetView => {
                let origin = self
                    .view()
                    .map(|v| v.bounds)
                    .filter(|b| b.width > 0.0)
                    .map_or(Point::ZERO, |b| Point::new(b.x - 40.0, b.y - 40.0));
                self.viewport = Viewport { origin, zoom: 1.0 };
            }
            Command::SetTheme(theme) => self.theme = theme,
            Command::ToggleGrid => self.grid = !self.grid,
            Command::TogglePanel(panel) => {
                let flag = match panel {
                    Panel::Shapes => &mut self.show_shapes,
                    Panel::Format => &mut self.show_format,
                    Panel::Notes => &mut self.show_notes,
                    Panel::Shortcuts => &mut self.show_shortcuts,
                };
                *flag = !*flag;
            }
            Command::DismissError => self.error = None,
            Command::Undo => self.undo_redo(true),
            Command::Redo => self.undo_redo(false),
            Command::Delete { include_edges } => {
                self.edit(|m, key, selection, view| {
                    let ends = |id: &str| {
                        let line = &view.hit.outline(id)?.line;
                        Some((*line.first()?.first()?, *line.last()?.last()?))
                    };
                    edit::Outcome {
                        ops: edit::delete_ops(m, key, selection, include_edges, &ends),
                        select: None,
                    }
                });
            }
            Command::Duplicate => {
                self.edit(|m, key, selection, view| {
                    let ends = |id: &str| {
                        let line = &view.hit.outline(id)?.line;
                        Some((*line.first()?.first()?, *line.last()?.last()?))
                    };
                    edit::duplicate_ops(m, key, selection, &ends)
                });
            }
            Command::Paste(text) => self.paste(&text),
            Command::ToFront | Command::ToBack => {
                let front = command == Command::ToFront;
                self.edit(|m, key, selection, _| edit::Outcome {
                    ops: edit::order_ops(m, key, selection, front),
                    select: None,
                });
            }
            Command::Group => self.edit(|m, key, selection, _| edit::group_ops(m, key, selection)),
            Command::Ungroup => {
                self.edit(|m, key, selection, _| edit::ungroup_ops(m, key, selection));
            }
            Command::Nudge { dx, dy, now_ms } => {
                self.nudge(now_ms, |m, key, selection| {
                    edit::nudge_ops(m, key, selection, dx, dy)
                });
            }
            Command::ResizeBy { dx, dy, now_ms } => {
                self.nudge(now_ms, |m, key, selection| {
                    edit::resize_by_ops(m, key, selection, dx, dy)
                });
            }
            Command::Press {
                point,
                tolerance,
                reach,
                add,
            } => self.press(point, tolerance, reach, add),
            Command::DragTo { point, mods } => self.drag_to(point, mods),
            Command::EndGesture => self.end_gesture(),
            Command::CancelGesture => self.cancel_gesture(),
            Command::PointerDown { point, mods } => self.pointer_down(point, mods),
            Command::PointerMove { point, mods } => self.pointer_move(point, mods),
            Command::PointerUp { point, mods } => self.pointer_up(point, mods),
            Command::PointerLeave => {
                if self.pressed.is_none() {
                    self.hover = None;
                    self.hover_state = Hover::default();
                }
            }
            Command::MarkSaved => self.saved = Some(self.position),
            Command::MarkSavedAt(position) => self.saved = Some(position),
            Command::SetReadOnly(on) => {
                self.cancel_gesture();
                self.close_nudge();
                self.read_only = on;
                self.hover_state = Hover::default();
            }
            Command::Rename(name) => {
                if let Some(loaded) = self.loaded.as_mut() {
                    loaded.name = name;
                }
            }
            Command::InsertMermaid => self.insert_mermaid(),
            Command::DoubleClickAt { point } => self.open_source_at(point),
            Command::ContextAt { point } => {
                self.cancel_gesture();
                let tolerance = self.hit_tolerance();
                match self.pick(point, tolerance) {
                    Some(id) if self.is_selected(&id) => {}
                    Some(id) => self.selection = vec![id],
                    None => self.selection.clear(),
                }
            }
            Command::Detach => self.detach(),
            Command::OpenSource => self.open_source(),
            Command::CloseSource => self.source_panel = None,
            Command::SpliceSource {
                at,
                delete,
                insert,
                now_ms,
            } => self.splice_source(Splice { at, delete, insert }, now_ms),
        }
    }

    /// A press while read-only: a click on an element selects it, a press on
    /// empty canvas may become a rubber band.
    fn read_only_press(&mut self, point: Point, mods: Mods) {
        self.cancel_gesture();
        if self.loaded.is_none() {
            return;
        }
        let tolerance = self.hit_tolerance();
        let mode = if mods.shift {
            SelectMode::Toggle
        } else {
            SelectMode::Replace
        };
        if self.pick(point, tolerance).is_some() {
            self.click(point, tolerance, mode);
        } else {
            self.pressed = Some(Pressed {
                at: point,
                mods,
                kind: PressKind::Empty,
                dragging: false,
            });
        }
    }

    // ---- editing -----------------------------------------------------------

    fn close_nudge(&mut self) {
        self.typing_group = false;
        if self.nudge_until.take().is_some() {
            if let Some(loaded) = self.loaded.as_mut() {
                loaded.replica.end_group();
            }
        }
    }

    /// Applies operations to the current document as one undo step and brings the
    /// display up to date. This is the way every edit reaches the document.
    pub fn run(&mut self, ops: Vec<Op>) -> bool {
        self.close_nudge();
        self.run_grouped(ops)
    }

    fn run_grouped(&mut self, ops: Vec<Op>) -> bool {
        if ops.is_empty() {
            return false;
        }
        self.drop_preview();
        let Some(loaded) = self.loaded.as_mut() else {
            return false;
        };
        match loaded.replica.transact(ops) {
            Ok(changes) if changes.is_empty() => false,
            Ok(changes) => {
                self.apply_changes(changes);
                true
            }
            Err(e) => {
                self.error = Some(format!("{}: {}", crate::text::EDIT_REFUSED, e.error));
                // What was applied before the refusal stays; show the document as
                // it is.
                self.rebuild_views();
                e.applied > 0
            }
        }
    }

    fn note_edit(&mut self) {
        if self.saved.is_some_and(|s| s > self.position) {
            // The saved state was on the redo side, which this edit discards.
            self.saved = None;
        }
        self.position += 1;
    }

    /// Builds operations from the selection and runs them.
    fn edit(&mut self, build: impl FnOnce(&Model, &str, &[String], &PageView) -> edit::Outcome) {
        self.cancel_gesture();
        let (Some(view), Some(key)) = (self.view(), self.page_key()) else {
            return;
        };
        let Some(page) = self.page() else { return };
        let m = Model {
            page,
            index: &view.index,
        };
        let outcome = build(&m, &key, &self.selection, &view);
        drop(view);
        if self.run(outcome.ops) {
            self.note_edit();
            if let Some(select) = outcome.select {
                self.selection = self
                    .page()
                    .map(|p| select.into_iter().filter(|id| p.contains(id)).collect())
                    .unwrap_or_default();
            }
        }
    }

    fn nudge(&mut self, now_ms: f64, build: impl FnOnce(&Model, &str, &[String]) -> Vec<Op>) {
        self.cancel_gesture();
        let (Some(view), Some(key)) = (self.view(), self.page_key()) else {
            return;
        };
        let Some(page) = self.page() else { return };
        let ops = build(
            &Model {
                page,
                index: &view.index,
            },
            &key,
            &self.selection,
        );
        drop(view);
        if ops.is_empty() {
            return;
        }
        let continuing =
            !self.typing_group && self.nudge_until.is_some_and(|until| now_ms <= until);
        if !continuing {
            self.close_nudge();
            if let Some(loaded) = self.loaded.as_mut() {
                loaded.replica.begin_group();
            }
        }
        self.nudge_until = Some(now_ms + NUDGE_GROUP_MS);
        if self.run_grouped(ops) && !continuing {
            self.note_edit();
        }
    }

    fn undo_redo(&mut self, undo: bool) {
        self.cancel_gesture();
        self.close_nudge();
        self.drop_preview();
        let Some(loaded) = self.loaded.as_mut() else {
            return;
        };
        let able = if undo {
            loaded.replica.can_undo()
        } else {
            loaded.replica.can_redo()
        };
        if !able {
            return;
        }
        let result = if undo {
            loaded.replica.undo()
        } else {
            loaded.replica.redo()
        };
        self.undone = true;
        match result {
            Ok(changes) => {
                self.position += if undo { -1 } else { 1 };
                self.apply_changes(changes);
            }
            Err(e) => {
                self.error = Some(format!("{}: {e}", crate::text::EDIT_REFUSED));
                self.rebuild_views();
            }
        }
    }

    /// Drops every prepared page; the next frame builds what it shows.
    fn rebuild_views(&mut self) {
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.keys = loaded.replica.page_keys().map(str::to_owned).collect();
            loaded.views = loaded.keys.iter().map(|_| None).collect();
            self.page = self.page.min(loaded.keys.len().saturating_sub(1));
        }
        self.generation += 1;
        self.lifted.clear();
        self.keep_selection_that_exists();
    }

    fn keep_selection_that_exists(&mut self) {
        let Some(page) = self
            .loaded
            .as_ref()
            .and_then(|l| l.replica.document().pages.get(self.page))
        else {
            self.selection.clear();
            return;
        };
        self.selection.retain(|id| page.contains(id));
        self.hover = None;
    }

    /// Brings the display up to date with what the replica reports as changed.
    fn apply_changes(&mut self, changes: Vec<Change>) {
        let Some(loaded) = self.loaded.as_mut() else {
            return;
        };
        let current = loaded.keys.get(self.page).cloned().unwrap_or_default();
        let mut changed: Vec<String> = Vec::new();
        let mut structural = false;
        let mut pages = false;
        for change in changes {
            match change {
                Change::ElementAdded { page, id } | Change::ElementRemoved { page, id } => {
                    if page == current {
                        changed.push(id);
                        structural = true;
                    } else if let Some(i) = loaded.keys.iter().position(|k| *k == page) {
                        loaded.views[i] = None;
                    }
                }
                Change::ElementChanged { page, id, fields } => {
                    if page == current {
                        changed.push(id);
                        structural |= fields.contains(Fields::PARENT)
                            || fields.contains(Fields::ORDER)
                            || fields.contains(Fields::FLAGS);
                    } else if let Some(i) = loaded.keys.iter().position(|k| *k == page) {
                        loaded.views[i] = None;
                    }
                }
                Change::PageChanged { page } | Change::PageReloaded { page } => {
                    if page == current {
                        structural = true;
                    } else if let Some(i) = loaded.keys.iter().position(|k| *k == page) {
                        loaded.views[i] = None;
                    }
                }
                Change::PageAdded { .. } | Change::PageRemoved { .. } | Change::PagesReordered => {
                    pages = true;
                }
                Change::DocumentChanged => {}
            }
        }
        if pages {
            self.rebuild_views();
            return;
        }
        changed.sort();
        changed.dedup();
        if changed.is_empty() && !structural {
            return;
        }
        let page = loaded.replica.document().pages.get(self.page);
        let slot = loaded.views.get_mut(self.page);
        if let (Some(page), Some(slot)) = (page, slot) {
            self.blocks.track(&current, page);
            match slot.as_mut().map(Rc::get_mut) {
                Some(Some(view)) => {
                    let stand_ins = self.blocks.stand_ins(&current);
                    let dirty =
                        view.refresh_with(page, &self.fonts, &changed, structural, stand_ins);
                    self.dirty_rects.extend(dirty);
                }
                Some(None) => {
                    // Someone still holds the old view: start over.
                    *slot = None;
                    self.generation += 1;
                }
                None => {}
            }
        }
        self.keep_selection_that_exists();
    }

    fn current_view_mut(&mut self) -> Option<&mut PageView> {
        let slot = self.loaded.as_mut()?.views.get_mut(self.page)?;
        Rc::get_mut(slot.as_mut()?)
    }

    /// Shows or hides elements in the tiles; a preview draws the hidden ones.
    fn lift(&mut self, ids: HashSet<String>) {
        if ids == self.lifted {
            return;
        }
        let dirty = self
            .current_view_mut()
            .map(|view| view.hide(&ids))
            .unwrap_or_default();
        self.dirty_rects.extend(dirty);
        self.lifted = ids;
    }

    fn drop_preview(&mut self) {
        self.preview = None;
        self.settling = false;
        self.preview_serial += 1;
        self.lift(HashSet::new());
    }

    /// What a press at `point` would grab on the selection's handles.
    pub fn handle_at(&mut self, point: Point, reach: f64) -> Option<Target> {
        let [id] = self.selection.as_slice() else {
            return None;
        };
        let id = id.clone();
        let view = self.view()?;
        let page = self.page()?;
        let m = Model {
            page,
            index: &view.index,
        };
        let (rect, degrees) = view.hit.outline(&id)?.frame?;
        let centre = rect.center();
        let near = |p: Point| {
            let p = p.rotate_around(degrees, centre);
            (p.x - point.x).abs() <= reach && (p.y - point.y).abs() <= reach
        };
        if m.is_rotatable(&id) {
            let spacing = edit::ROTATION_HANDLE_SPACING / self.viewport.zoom;
            if near(rotation_handle(rect, spacing)) {
                return Some(Target::Rotate);
            }
        }
        if m.is_resizable(&id) {
            for handle in Handle::ALL {
                let (ax, ay) = handle.anchor();
                if near(Point::new(
                    rect.x + ax * rect.width,
                    rect.y + ay * rect.height,
                )) {
                    return Some(Target::Resize(handle));
                }
            }
        }
        None
    }

    fn press(&mut self, point: Point, tolerance: f64, reach: f64, add: bool) {
        self.stop_drags();
        let target = match self.handle_at(point, reach) {
            Some(target) => target,
            None => {
                let Some(view) = self.view() else { return };
                let Some(page) = self.page() else { return };
                let Some(hit) = view.hit.hit(point, tolerance).map(str::to_owned) else {
                    return;
                };
                let m = Model {
                    page,
                    index: &view.index,
                };
                // A press inside the selection drags the selection; elsewhere it
                // selects what a click would and drags that.
                if !m.in_or_under(&hit, &|id| self.is_selected(id)) {
                    let picked = hit::selection_target(page, &hit, &self.selection).to_owned();
                    if add {
                        self.selection.push(picked);
                    } else {
                        self.selection = vec![picked];
                    }
                }
                Target::Move
            }
        };
        let Some(view) = self.view() else { return };
        let Some(page) = self.page() else { return };
        let m = Model {
            page,
            index: &view.index,
        };
        self.gesture = Gesture::begin(
            &m,
            &self.selection,
            target,
            point,
            self.viewport.zoom,
            self.page_sheet(),
        );
    }

    fn drag_to(&mut self, point: Point, mods: Mods) {
        let Some(mut gesture) = self.gesture.take() else {
            return;
        };
        let (Some(view), true) = (self.view(), self.page().is_some()) else {
            return;
        };
        let (preview, ids) = {
            let Some(page) = self.page() else { return };
            let m = Model {
                page,
                index: &view.index,
            };
            gesture.drag(&m, point, mods, self.viewport.zoom);
            if gesture.outline_only || gesture.draft.is_empty() {
                (None, HashSet::new())
            } else {
                let ids = affected(page, &view.index, gesture.draft.touched(), &|_| true);
                let preview = Preview::build(&view, &m, &self.fonts, &ids, &gesture.draft);
                (Some(Rc::new(preview)), ids)
            }
        };
        drop(view);
        self.preview = preview;
        self.settling = false;
        self.preview_serial += 1;
        self.lift(ids);
        self.gesture = Some(gesture);
    }

    fn end_gesture(&mut self) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        let ops = match (self.view(), self.page(), self.page_key()) {
            (Some(view), Some(page), Some(key)) => edit::draft_ops(
                &Model {
                    page,
                    index: &view.index,
                },
                &key,
                &gesture.draft,
            ),
            _ => Vec::new(),
        };
        // The preview stays on screen until the tiles show the edit.
        let preview = self.preview.take();
        if self.run(ops) {
            self.note_edit();
            self.preview = preview;
            self.settling = self.preview.is_some();
        }
        self.preview_serial += 1;
    }

    /// Ends every drag and the press in progress, leaving the document as it was.
    fn cancel_gesture(&mut self) {
        self.pressed = None;
        self.marquee = None;
        self.stop_drags();
    }

    /// Ends the drags in progress without touching the press itself.
    fn stop_drags(&mut self) {
        let edge = self.edge_drag.take().is_some();
        if self.gesture.take().is_some() || edge {
            self.drop_preview();
        }
    }

    // ---- pointer input -------------------------------------------------------

    fn hit_tolerance(&self) -> f64 {
        hit::STROKE_TOLERANCE / 2.0 / self.viewport.zoom
    }

    fn handle_reach(&self) -> f64 {
        HANDLE_REACH / self.viewport.zoom
    }

    /// Runs `f` with what the edge functions need to look at the page.
    fn probe<R>(
        &mut self,
        draft: &Draft,
        skip: &dyn Fn(&str) -> bool,
        f: impl FnOnce(&Probe) -> R,
    ) -> Option<R> {
        let view = self.view()?;
        let page = self.page()?;
        let m = Model {
            page,
            index: &view.index,
        };
        let probe = Probe {
            m: &m,
            d: draft,
            hit: &view.hit,
            vp: &self.viewport,
            hit_tolerance: self.hit_tolerance(),
            skip,
        };
        Some(f(&probe))
    }

    fn update_hover(&mut self, point: Point, mods: Mods) {
        self.hover = self.pick(point, self.hit_tolerance());
        if self.read_only {
            self.hover_state = Hover::default();
            return;
        }
        let prev = std::mem::take(&mut self.hover_state);
        let selection = self.selection.clone();
        let selected = move |id: &str| selection.iter().any(|s| s == id);
        self.hover_state = self
            .probe(&Draft::default(), &|_| false, |probe| {
                edges::hover(probe, &prev, point, mods, &selected)
            })
            .unwrap_or_default();
    }

    fn pointer_down(&mut self, point: Point, mods: Mods) {
        self.cancel_gesture();
        self.close_nudge();
        if self.loaded.is_none() {
            return;
        }
        self.update_hover(point, mods);
        let pressed = |kind| Pressed {
            at: point,
            mods,
            kind,
            dragging: false,
        };
        // The hover arrows lie above everything else.
        let arrow = self
            .hover_state
            .arrow_at(point, &self.viewport)
            .map(|(id, _)| (id, None, point));
        // Then the handles of a selected edge.
        if let (None, Some(h)) = (&arrow, self.edge_handles()) {
            if let Some(grab) = edges::grab_at(&h, &self.viewport, point) {
                let edge = self.selection[0].clone();
                let drag = self.probe(&Draft::default(), &|_| false, |probe| {
                    EdgeDrag::handle(probe.m, probe.d, &edge, h, grab, point)
                });
                if let Some(Some(drag)) = drag {
                    self.edge_drag = Some(drag);
                    self.pressed = Some(pressed(PressKind::Edge));
                    return;
                }
            }
        }
        let reach = self.handle_reach();
        if self.handle_at(point, reach).is_some() {
            self.pressed = Some(pressed(PressKind::Cell));
            return;
        }
        // A hover arrow or a connection point starts a new edge.
        let start = arrow.or_else(|| {
            self.hover_state
                .focus
                .as_ref()
                .and_then(|f| f.constraint().map(|(c, p)| (f.id.clone(), Some(c), p)))
        });
        if let Some((source, constraint, first)) = start {
            let drag = self.page().and_then(|page| {
                let id = edit::fresh_id(page, &HashSet::new());
                let view = self.loaded.as_ref()?.views.get(self.page)?.clone()?;
                let m = Model {
                    page,
                    index: &view.index,
                };
                EdgeDrag::connect(&m, &source, constraint, first, id)
            });
            if let Some(drag) = drag {
                self.edge_drag = Some(drag);
                self.pressed = Some(pressed(PressKind::Edge));
                return;
            }
        }
        let tolerance = self.hit_tolerance();
        let on_cell = self
            .view()
            .is_some_and(|view| view.hit.hit(point, tolerance).is_some());
        self.pressed = Some(pressed(if on_cell {
            PressKind::Cell
        } else {
            PressKind::Empty
        }));
    }

    fn pointer_move(&mut self, point: Point, mods: Mods) {
        let Some(mut pressed) = self.pressed else {
            self.update_hover(point, mods);
            return;
        };
        let tol = edges::DRAG_TOLERANCE / self.viewport.zoom;
        let beyond = (point.x - pressed.at.x).abs() > tol || (point.y - pressed.at.y).abs() > tol;
        match pressed.kind {
            PressKind::Edge => self.edge_drag_to(point, mods),
            PressKind::Cell => {
                if !pressed.dragging && beyond {
                    pressed.dragging = true;
                    let (tolerance, reach) = (self.hit_tolerance(), self.handle_reach());
                    self.press(pressed.at, tolerance, reach, pressed.mods.shift);
                }
                if pressed.dragging && self.gesture.is_some() {
                    self.drag_to(point, mods);
                }
            }
            PressKind::Empty => {
                if !pressed.dragging && beyond {
                    pressed.dragging = true;
                }
                if pressed.dragging {
                    self.marquee = Some((pressed.at, point));
                }
            }
        }
        if self.pressed.is_some() {
            self.pressed = Some(pressed);
        }
    }

    fn pointer_up(&mut self, point: Point, mods: Mods) {
        if self.pressed.is_none() {
            return;
        }
        self.pointer_move(point, mods);
        let Some(pressed) = self.pressed.take() else {
            return;
        };
        let mode = if pressed.mods.shift {
            SelectMode::Toggle
        } else {
            SelectMode::Replace
        };
        let tolerance = self.hit_tolerance();
        match pressed.kind {
            PressKind::Edge => {
                let Some(drag) = self.edge_drag.take() else {
                    return;
                };
                if drag.started {
                    self.finish_edge_drag(&drag);
                } else if let Some(terminal) = drag.clicked_terminal() {
                    self.selection = vec![terminal];
                } else if drag.is_new() {
                    self.click(pressed.at, tolerance, mode);
                }
                self.drop_preview_unless_settling();
            }
            PressKind::Cell => {
                if pressed.dragging {
                    self.end_gesture();
                } else {
                    self.click(pressed.at, tolerance, mode);
                }
            }
            PressKind::Empty => {
                if let Some(rect) = self.marquee() {
                    self.marquee = None;
                    self.apply(Command::Marquee { rect, mode });
                } else {
                    self.click(pressed.at, tolerance, mode);
                }
            }
        }
        self.marquee = None;
        self.update_hover(point, mods);
    }

    fn drop_preview_unless_settling(&mut self) {
        if !self.settling {
            self.drop_preview();
        }
    }

    fn edge_drag_to(&mut self, point: Point, mods: Mods) {
        let Some(mut drag) = self.edge_drag.take() else {
            return;
        };
        let grid = self.grid;
        let edge = drag.edge.clone();
        let skip = move |id: &str| id == edge;
        let _ = self.probe(&Draft::default(), &skip, |probe| {
            drag.drag(probe, point, mods, grid)
        });
        if drag.started {
            self.show_edge_preview(&drag);
        }
        self.edge_drag = Some(drag);
    }

    fn show_edge_preview(&mut self, drag: &EdgeDrag) {
        let Some(view) = self.view() else { return };
        let Some(page) = self.page() else { return };
        let m = Model {
            page,
            index: &view.index,
        };
        let mut draft = Draft::default();
        draft.set_element(drag.preview.clone());
        let ids: HashSet<String> = [drag.edge.clone()].into();
        let preview = Preview::build(&view, &m, &self.fonts, &ids, &draft);
        drop(view);
        self.preview = Some(Rc::new(preview));
        self.settling = false;
        self.preview_serial += 1;
        self.lift(ids);
    }

    fn finish_edge_drag(&mut self, drag: &EdgeDrag) {
        let (ops, select) = match (self.view(), self.page(), self.page_key()) {
            (Some(view), Some(page), Some(key)) => drag.finish(
                &Model {
                    page,
                    index: &view.index,
                },
                &Draft::default(),
                &key,
            ),
            _ => (Vec::new(), None),
        };
        let preview = self.preview.take();
        if self.run(ops) {
            self.note_edit();
            if let Some(select) = select {
                self.selection = self
                    .page()
                    .map(|p| select.into_iter().filter(|id| p.contains(id)).collect())
                    .unwrap_or_default();
            }
            self.preview = preview;
            self.settling = self.preview.is_some();
        } else {
            self.drop_preview();
        }
        self.preview_serial += 1;
    }

    /// Grid size for moves with Shift+arrow keys.
    pub fn grid_size(&self) -> f64 {
        GRID
    }

    // ---- live documents (crates/app/src/live) -----------------------------

    /// Replaces the open document with a replica loaded from the server's
    /// snapshot, writing under `peer`. The page and view stay where they were when
    /// that page still exists; undo history starts empty.
    pub fn load_live(&mut self, name: String, snapshot: &[u8], peer: u64) -> Result<(), String> {
        let replica = Replica::load(snapshot, peer).map_err(|e| e.to_string())?;
        let key = self.page_key();
        let viewport = self.viewport;
        let keep_fitted = self.keep_fitted;
        let had = self.loaded.is_some();
        self.cancel_gesture();
        self.close_nudge();
        let keys: Vec<String> = replica.page_keys().map(str::to_owned).collect();
        let page = key
            .and_then(|k| keys.iter().position(|x| *x == k))
            .unwrap_or(0);
        let warnings = self
            .loaded
            .as_ref()
            .map(|l| l.warnings.clone())
            .unwrap_or_default();
        let exported = self.loaded.as_ref().and_then(|l| l.exported.clone());
        self.loaded = Some(Loaded {
            name,
            warnings,
            exported,
            views: keys.iter().map(|_| None).collect(),
            keys,
            replica,
        });
        let selection = std::mem::take(&mut self.selection);
        self.page = page;
        self.error = None;
        self.position = 0;
        self.saved = Some(0);
        self.after_scene_change();
        if had {
            self.viewport = viewport;
            self.keep_fitted = keep_fitted;
            if keep_fitted {
                self.fit_drawing();
            }
            self.selection = selection;
            self.keep_selection_that_exists();
        }
        Ok(())
    }

    /// Merges an update from the server into the open document and redraws what
    /// it changed. The selection keeps only elements that still exist.
    pub fn import_remote(&mut self, bytes: &[u8]) -> Result<(), String> {
        let Some(loaded) = self.loaded.as_mut() else {
            return Err("no document is open".into());
        };
        let changes = loaded.replica.import(bytes).map_err(|e| e.to_string())?;
        let pages = loaded.replica.page_keys().count() != loaded.keys.len();
        self.apply_changes(changes);
        if pages {
            self.rebuild_views();
        }
        self.keep_selection_that_exists();
        self.sync_source_panel();
        Ok(())
    }

    /// The updates local edits, undo and redo produced since the last call.
    pub fn take_local_updates(&mut self) -> Vec<Vec<u8>> {
        self.loaded
            .as_mut()
            .map(|l| l.replica.take_updates())
            .unwrap_or_default()
    }

    /// The replica's version vector (`Replica::version`).
    pub fn replica_version(&self) -> Option<Vec<u8>> {
        self.loaded.as_ref().map(|l| l.replica.version())
    }

    /// The replica's peer.
    pub fn replica_peer(&self) -> Option<u64> {
        self.loaded.as_ref().map(|l| l.replica.peer())
    }

    /// Everything the replica has that a replica at `version` lacks.
    pub fn updates_since(&self, version: &[u8]) -> Option<Vec<u8>> {
        self.loaded
            .as_ref()
            .and_then(|l| l.replica.updates_since(version).ok())
    }

    /// The key of the page shown.
    pub fn current_page_key(&self) -> Option<String> {
        self.page_key()
    }

    /// Shows `rect` of the page `key` (follow mode): switches page if needed and
    /// fits the area in the canvas.
    pub fn show_area(&mut self, key: &str, rect: Rect) {
        let index = self
            .loaded
            .as_ref()
            .and_then(|l| l.keys.iter().position(|k| k == key));
        if let Some(index) = index {
            self.set_page(index);
        }
        if rect.width > 0.0
            && rect.height > 0.0
            && rect.width.is_finite()
            && rect.height.is_finite()
        {
            self.keep_fitted = false;
            let (cw, ch) = self.canvas_size;
            if cw > 1.0 && ch > 1.0 {
                let zoom = (cw / rect.width)
                    .min(ch / rect.height)
                    .clamp(MIN_ZOOM, MAX_ZOOM);
                let centre = rect.center();
                self.viewport = Viewport {
                    origin: Point::new(centre.x - cw / 2.0 / zoom, centre.y - ch / 2.0 / zoom),
                    zoom,
                };
            }
        }
    }

    /// The part of the page the canvas shows, in page units.
    pub fn visible_area(&self) -> Rect {
        let (cw, ch) = self.canvas_size;
        let z = self.viewport.zoom.max(MIN_ZOOM);
        Rect::new(
            self.viewport.origin.x,
            self.viewport.origin.y,
            cw / z,
            ch / z,
        )
    }

    // ---- commands ----------------------------------------------------------

    fn open(&mut self, name: String, bytes: &[u8]) {
        // A scene is found by its content and opens as a new document: named
        // after the file, never saved, with the import's notes as its warnings.
        let scene = excalidraw::reader(bytes) == Reader::Excalidraw;
        let (document, warnings) = if scene {
            match diagrove_excalidraw::import(bytes) {
                Ok(imported) => (imported.document, imported.notes),
                Err(e) => {
                    self.error = Some(format!("{name}: {e}"));
                    return;
                }
            }
        } else {
            match diagrove_compat_drawio::import(bytes) {
                Ok(import) => {
                    let warnings = import
                        .warnings
                        .iter()
                        .map(|w| format!("page {}: {}", w.page + 1, w.message))
                        .collect();
                    (import.document, warnings)
                }
                Err(e) => {
                    self.error = Some(format!("{name}: {e}"));
                    return;
                }
            }
        };
        if document.pages.is_empty() {
            self.error = Some(format!("{name}: the file contains no pages"));
            return;
        }
        let name = if scene {
            excalidraw::document_name(&name)
        } else {
            name
        };
        // The peer only has to differ between replicas that exchange updates.
        let peer = (crate::now_ms() as u64).max(1);
        match Replica::from_document(&document, peer) {
            Ok(replica) => {
                self.cancel_gesture();
                self.close_nudge();
                let keys: Vec<String> = replica.page_keys().map(str::to_owned).collect();
                self.loaded = Some(Loaded {
                    name,
                    warnings,
                    exported: None,
                    views: keys.iter().map(|_| None).collect(),
                    keys,
                    replica,
                });
                self.page = 0;
                self.error = None;
                self.position = 0;
                // An imported scene has not been saved as a `.drawio` file yet.
                self.saved = (!scene).then_some(0);
                self.read_only = false;
                self.blocks.clear();
                self.source_panel = None;
                self.after_scene_change();
            }
            Err(e) => self.error = Some(format!("{name}: {e}")),
        }
    }

    fn set_page(&mut self, index: usize) {
        let count = self.loaded.as_ref().map_or(0, |l| l.keys.len());
        if index < count && index != self.page {
            self.cancel_gesture();
            self.page = index;
            self.after_scene_change();
        }
    }

    fn after_scene_change(&mut self) {
        self.generation += 1;
        self.dirty_rects.clear();
        self.preview = None;
        self.lifted.clear();
        self.selection.clear();
        self.hover = None;
        self.fit_drawing();
    }

    /// The element a click at `point` would select: the topmost hit, moved up to an
    /// enclosing group where draw.io would do so.
    fn pick(&mut self, point: Point, tolerance: f64) -> Option<String> {
        let view = self.view()?;
        let page = self.page()?;
        let hit = view.hit.hit(point, tolerance)?;
        Some(hit::selection_target(page, hit, &self.selection).to_owned())
    }

    fn click(&mut self, point: Point, tolerance: f64, mode: SelectMode) {
        let picked = self.pick(point, tolerance);
        match (picked, mode) {
            (Some(id), SelectMode::Replace) => self.selection = vec![id],
            (Some(id), SelectMode::Toggle) => {
                if let Some(pos) = self.selection.iter().position(|s| *s == id) {
                    self.selection.remove(pos);
                } else {
                    self.selection.push(id);
                }
            }
            (None, SelectMode::Replace) => self.selection.clear(),
            (None, SelectMode::Toggle) => {}
        }
    }

    fn select_many(&mut self, ids: Vec<String>, mode: SelectMode) {
        match mode {
            SelectMode::Replace => self.selection = ids,
            SelectMode::Toggle => {
                for id in ids {
                    if !self.is_selected(&id) {
                        self.selection.push(id);
                    }
                }
            }
        }
    }

    /// Selects the selectable children of the layers that satisfy `keep`, as
    /// draw.io's select-all does: descendants of groups are not added separately.
    fn select_where(&mut self, keep: impl Fn(&Element) -> bool) {
        let Some(page) = self.page() else {
            return;
        };
        let mut ids = Vec::new();
        for layer in page.layers() {
            if !layer.visible || hit::is_locked(layer) {
                continue;
            }
            for child in page.children(&layer.id) {
                if child.visible && keep(child) {
                    ids.push(child.id.clone());
                }
            }
        }
        self.selection = ids;
    }

    fn zoom_to(&mut self, zoom: f64, anchor: (f64, f64)) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let fixed = self.viewport.to_page(anchor.0, anchor.1);
        self.viewport.zoom = zoom;
        self.viewport.origin = Point::new(fixed.x - anchor.0 / zoom, fixed.y - anchor.1 / zoom);
    }

    fn fit_drawing(&mut self) {
        self.keep_fitted = true;
        let bounds = self.view().map(|v| v.bounds);
        match bounds {
            Some(b) if b.width > 0.0 && b.height > 0.0 => self.fit_rect(b, 1.0),
            _ => {
                self.viewport = Viewport::default();
                if let Some(sheet) = self.page_sheet() {
                    self.fit_rect(sheet, 1.0);
                }
            }
        }
    }

    /// Centres `rect` in the canvas at the largest zoom that shows all of it with a
    /// margin, but never above `max_zoom`.
    fn fit_rect(&mut self, rect: Rect, max_zoom: f64) {
        let (cw, ch) = self.canvas_size;
        if cw <= 1.0 || ch <= 1.0 {
            return;
        }
        const MARGIN: f64 = 24.0;
        let avail = ((cw - 2.0 * MARGIN).max(16.0), (ch - 2.0 * MARGIN).max(16.0));
        let zoom = (avail.0 / rect.width.max(1.0))
            .min(avail.1 / rect.height.max(1.0))
            .min(max_zoom)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let centre = rect.center();
        self.viewport = Viewport {
            origin: Point::new(centre.x - cw / 2.0 / zoom, centre.y - ch / 2.0 / zoom),
            zoom,
        };
    }

    /// The first page sheet: the page format placed at the origin.
    pub fn page_sheet(&self) -> Option<Rect> {
        let settings = &self.page()?.settings;
        let (w, h) = (settings.page_width?, settings.page_height?);
        (w > 0.0 && h > 0.0).then(|| Rect::new(0.0, 0.0, w, h))
    }

    /// Bounding box of the selected elements, in page units.
    pub fn selection_bounds(&mut self) -> Option<Rect> {
        let view = self.view()?;
        let mut total: Option<Rect> = None;
        for id in &self.selection {
            if let Some(b) = view.hit.bounds_of(id) {
                total = Some(total.map_or(b, |t| t.union(&b)));
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOWCHART: &[u8] = include_bytes!("../../../corpus/unit/structure-flowchart.drawio");

    fn opened() -> Editor {
        let mut editor = Editor::new();
        editor.set_canvas_size(800.0, 600.0);
        editor.apply(Command::Open {
            name: "flowchart".into(),
            bytes: FLOWCHART.to_vec(),
        });
        assert!(editor.error().is_none());
        editor
    }

    #[test]
    fn open_reports_bad_input_and_keeps_state() {
        let mut editor = opened();
        let generation = editor.generation();
        editor.apply(Command::Open {
            name: "bad".into(),
            bytes: b"not a diagram".to_vec(),
        });
        assert!(editor.error().is_some_and(|e| e.starts_with("bad: ")));
        assert_eq!(editor.generation(), generation);
        assert!(editor.has_document());
        editor.apply(Command::DismissError);
        assert!(editor.error().is_none());
    }

    #[test]
    fn open_fits_the_drawing_in_the_canvas() {
        let mut editor = opened();
        let bounds = editor.view().unwrap().scene.bounds;
        let (x0, y0) = editor.viewport.to_screen(bounds.origin());
        let (x1, y1) = editor
            .viewport
            .to_screen(Point::new(bounds.right(), bounds.bottom()));
        assert!(x0 >= 0.0 && y0 >= 0.0 && x1 <= 800.0 && y1 <= 600.0);
        assert!(editor.viewport.zoom <= 1.0);
    }

    #[test]
    fn zoom_keeps_the_anchor_fixed_and_is_clamped() {
        let mut editor = opened();
        let before = editor.viewport.to_page(200.0, 150.0);
        editor.apply(Command::ZoomBy {
            factor: 2.5,
            anchor: Some((200.0, 150.0)),
        });
        let after = editor.viewport.to_page(200.0, 150.0);
        assert!((before.x - after.x).abs() < 1e-9 && (before.y - after.y).abs() < 1e-9);
        editor.apply(Command::SetZoom(1e9));
        assert_eq!(editor.viewport.zoom, MAX_ZOOM);
        editor.apply(Command::SetZoom(1e-9));
        assert_eq!(editor.viewport.zoom, MIN_ZOOM);
    }

    #[test]
    fn select_all_none_and_by_kind() {
        let mut editor = opened();
        editor.apply(Command::SelectAll);
        let all = editor.selection().len();
        assert!(all > 2);
        editor.apply(Command::SelectEdges);
        let edges = editor.selection().len();
        editor.apply(Command::SelectShapes);
        let shapes = editor.selection().len();
        assert!(edges > 0 && shapes > 0);
        assert_eq!(edges + shapes, all);
        editor.apply(Command::SelectNone);
        assert!(editor.selection().is_empty());
    }

    #[test]
    fn click_selects_toggle_adds_and_empty_click_clears() {
        let mut editor = opened();
        editor.apply(Command::SelectShapes);
        let ids: Vec<String> = editor.selection().to_vec();
        let view = editor.view().unwrap();
        let centre = |id: &str| view.hit.bounds_of(id).unwrap().center();
        editor.apply(Command::ClickAt {
            point: centre(&ids[0]),
            tolerance: 2.0,
            mode: SelectMode::Replace,
        });
        assert_eq!(editor.selection(), &ids[..1]);
        editor.apply(Command::ClickAt {
            point: centre(&ids[1]),
            tolerance: 2.0,
            mode: SelectMode::Toggle,
        });
        assert_eq!(editor.selection().len(), 2);
        editor.apply(Command::ClickAt {
            point: centre(&ids[1]),
            tolerance: 2.0,
            mode: SelectMode::Toggle,
        });
        assert_eq!(editor.selection(), &ids[..1]);
        editor.apply(Command::ClickAt {
            point: Point::new(-5000.0, -5000.0),
            tolerance: 2.0,
            mode: SelectMode::Replace,
        });
        assert!(editor.selection().is_empty());
    }

    #[test]
    fn marquee_selects_what_it_contains() {
        let mut editor = opened();
        let bounds = editor.view().unwrap().scene.bounds;
        editor.apply(Command::Marquee {
            rect: bounds.grow(10.0),
            mode: SelectMode::Replace,
        });
        let inside = editor.selection().len();
        editor.apply(Command::SelectAll);
        assert_eq!(inside, editor.selection().len());
        editor.apply(Command::Marquee {
            rect: Rect::new(-9000.0, -9000.0, 10.0, 10.0),
            mode: SelectMode::Replace,
        });
        assert!(editor.selection().is_empty());
    }

    #[test]
    fn page_switch_clears_selection_and_bumps_generation() {
        let mut editor = Editor::new();
        editor.set_canvas_size(800.0, 600.0);
        editor.apply(Command::Open {
            name: "pages".into(),
            bytes: include_bytes!("../../../corpus/real/data-pipeline-multipage.drawio").to_vec(),
        });
        assert_eq!(editor.page_names().len(), 3);
        editor.apply(Command::SelectAll);
        let generation = editor.generation();
        editor.apply(Command::NextPage);
        assert_eq!(editor.page_index(), 1);
        assert!(editor.selection().is_empty());
        assert!(editor.generation() > generation);
        editor.apply(Command::SetPage(99));
        assert_eq!(editor.page_index(), 1);
        editor.apply(Command::PreviousPage);
        editor.apply(Command::PreviousPage);
        assert_eq!(editor.page_index(), 0);
    }

    // ---- editing -----------------------------------------------------------

    fn geometry(editor: &Editor, id: &str) -> diagrove_model::Geometry {
        editor
            .page()
            .unwrap()
            .get(id)
            .unwrap()
            .geometry
            .clone()
            .unwrap()
    }

    /// A shape of the flowchart with edges attached, and its centre.
    fn connected_shape(editor: &mut Editor) -> (String, Point) {
        let view = editor.view().unwrap();
        let page = editor.page().unwrap();
        let id = page
            .elements()
            .iter()
            .find(|e| e.kind == ElementKind::Shape && !view.index.edges(&e.id).is_empty())
            .unwrap()
            .id
            .clone();
        let centre = view.hit.outline(&id).unwrap().frame.unwrap().0.center();
        (id, centre)
    }

    fn drag(editor: &mut Editor, from: Point, to: Point, mods: Mods) {
        let reach = 6.0 / editor.viewport.zoom;
        editor.apply(Command::Press {
            point: from,
            tolerance: 2.0,
            reach,
            add: false,
        });
        assert!(editor.gesture().is_some(), "nothing grabbed at {from:?}");
        // The pointer passes through a point on the way, as a real drag does.
        let mid = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
        editor.apply(Command::DragTo { point: mid, mods });
        editor.apply(Command::DragTo { point: to, mods });
        assert!(editor.overlay().is_some() || editor.gesture().unwrap().draft.is_empty());
        editor.apply(Command::EndGesture);
        assert!(editor.gesture().is_none());
    }

    /// The document as it would be after saving and opening again.
    fn reopened(editor: &Editor) -> Editor {
        let mut again = Editor::new();
        again.set_canvas_size(800.0, 600.0);
        again.apply(Command::Open {
            name: "saved".into(),
            bytes: editor.export().unwrap().into_bytes(),
        });
        assert!(again.error().is_none());
        again
    }

    #[test]
    fn dragging_a_shape_moves_it_on_the_grid_as_one_undo_step() {
        let mut editor = opened();
        assert!(!editor.is_dirty() && !editor.can_undo());
        let (id, centre) = connected_shape(&mut editor);
        let before = geometry(&editor, &id);
        let edges_before = editor.view().unwrap().scene.items.len();
        drag(
            &mut editor,
            centre,
            Point::new(centre.x + 43.0, centre.y + 28.0),
            Mods {
                alt: false,
                shift: true,
                ..Mods::default()
            },
        );
        // Shift keeps the larger axis only; the grid of 10 rounds 43 to 40.
        let after = geometry(&editor, &id);
        assert_eq!((after.x - before.x, after.y - before.y), (40.0, 0.0));
        assert_eq!(editor.selection(), std::slice::from_ref(&id));
        assert!(editor.is_dirty() && editor.can_undo());
        assert_eq!(editor.view().unwrap().scene.items.len(), edges_before);
        assert!(!editor.take_dirty().is_empty());

        // The display is what a fresh build of the edited page gives.
        let fresh = PageView::build(editor.page().unwrap(), &Fonts::bundled());
        assert_eq!(editor.view().unwrap().scene.items, fresh.scene.items);

        editor.apply(Command::Undo);
        assert_eq!(geometry(&editor, &id), before);
        assert!(!editor.is_dirty() && !editor.can_undo() && editor.can_redo());
        editor.apply(Command::Redo);
        assert_eq!(geometry(&editor, &id), after);
        assert!(editor.is_dirty());

        let again = reopened(&editor);
        assert_eq!(geometry(&again, &id), after);
        editor.apply(Command::MarkSaved);
        assert!(!editor.is_dirty());
        editor.apply(Command::Undo);
        assert!(editor.is_dirty());
    }

    #[test]
    fn alt_drag_moves_without_snapping_and_escape_cancels() {
        let mut editor = opened();
        let (id, centre) = connected_shape(&mut editor);
        let before = geometry(&editor, &id);
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        drag(
            &mut editor,
            centre,
            Point::new(centre.x + 13.0, centre.y - 7.0),
            alt,
        );
        let after = geometry(&editor, &id);
        assert_eq!((after.x - before.x, after.y - before.y), (13.0, -7.0));

        editor.apply(Command::Press {
            point: Point::new(centre.x + 13.0, centre.y - 7.0),
            tolerance: 2.0,
            reach: 1.0,
            add: false,
        });
        editor.apply(Command::DragTo {
            point: Point::new(centre.x + 200.0, centre.y),
            mods: alt,
        });
        assert!(editor.overlay().is_some());
        editor.apply(Command::CancelGesture);
        assert!(editor.overlay().is_none() && editor.gesture().is_none());
        assert_eq!(geometry(&editor, &id), after);
    }

    #[test]
    fn handles_resize_and_rotate_the_selected_shape() {
        let mut editor = opened();
        let (id, _) = connected_shape(&mut editor);
        editor.apply(Command::SelectElements(vec![id.clone()]));
        let before = geometry(&editor, &id);
        let rect = before.rect();
        // Bottom right handle, 30 right and 20 down.
        let corner = Point::new(rect.right(), rect.bottom());
        assert_eq!(
            editor.handle_at(corner, 3.0),
            Some(Target::Resize(Handle::BottomRight))
        );
        drag(
            &mut editor,
            corner,
            Point::new(corner.x + 30.0, corner.y + 20.0),
            Mods::default(),
        );
        let resized = geometry(&editor, &id);
        assert_eq!((resized.x, resized.y), (before.x, before.y));
        assert_eq!(
            (resized.width, resized.height),
            (before.width + 30.0, before.height + 20.0)
        );

        // The rotation handle sits outside the top right corner; dragging it to
        // directly right of the centre turns the shape by a quarter.
        let rect = resized.rect();
        let spacing = edit::ROTATION_HANDLE_SPACING / editor.viewport.zoom;
        let knob = rotation_handle(rect, spacing);
        assert_eq!(editor.handle_at(knob, 3.0), Some(Target::Rotate));
        let centre = rect.center();
        drag(
            &mut editor,
            knob,
            Point::new(centre.x + 300.0, centre.y),
            Mods::default(),
        );
        let style = &editor.page().unwrap().get(&id).unwrap().style;
        let turned = style.f64_or("rotation", 0.0);
        let expected = 90.0
            - (rect.width / 2.0 + spacing)
                .atan2(rect.height / 2.0 + spacing)
                .to_degrees();
        assert!(
            (turned - expected).abs() <= 15.0 && turned % 1.0 == 0.0,
            "rotation {turned}, expected about {expected}"
        );
        assert_eq!(geometry(&editor, &id), resized);

        // Two drags, two undo steps.
        editor.apply(Command::Undo);
        assert_eq!(geometry(&editor, &id), resized);
        assert_eq!(
            editor
                .page()
                .unwrap()
                .get(&id)
                .unwrap()
                .style
                .f64_or("rotation", 0.0),
            0.0
        );
        editor.apply(Command::Undo);
        assert_eq!(geometry(&editor, &id), before);
        assert!(!editor.can_undo());
    }

    #[test]
    fn arrow_keys_move_and_quick_repeats_are_one_undo_step() {
        let mut editor = opened();
        let (id, _) = connected_shape(&mut editor);
        editor.apply(Command::SelectElements(vec![id.clone()]));
        let before = geometry(&editor, &id);
        for (n, now_ms) in [0.0, 100.0, 300.0].into_iter().enumerate() {
            editor.apply(Command::Nudge {
                dx: if n == 2 { 10.0 } else { 1.0 },
                dy: 0.0,
                now_ms,
            });
        }
        assert_eq!(geometry(&editor, &id).x, before.x + 12.0);
        // Later than 400 ms after the last one: a step of its own.
        editor.apply(Command::Nudge {
            dx: 0.0,
            dy: 1.0,
            now_ms: 2000.0,
        });
        assert_eq!(geometry(&editor, &id).y, before.y + 1.0);
        editor.apply(Command::Undo);
        assert_eq!(geometry(&editor, &id).y, before.y);
        assert_eq!(geometry(&editor, &id).x, before.x + 12.0);
        editor.apply(Command::Undo);
        assert_eq!(geometry(&editor, &id), before);
        assert!(!editor.can_undo() && !editor.is_dirty());

        editor.apply(Command::ResizeBy {
            dx: 10.0,
            dy: 0.0,
            now_ms: 5000.0,
        });
        assert_eq!(geometry(&editor, &id).width, before.width + 10.0);
    }

    #[test]
    fn delete_keeps_edges_unless_asked_and_undo_restores() {
        let mut editor = opened();
        let (id, _) = connected_shape(&mut editor);
        let count = editor.page().unwrap().elements().len();
        let edges: Vec<String> = editor.view().unwrap().index.edges(&id).to_vec();
        editor.apply(Command::SelectElements(vec![id.clone()]));
        editor.apply(Command::Delete {
            include_edges: false,
        });
        let page = editor.page().unwrap();
        assert!(!page.contains(&id) && editor.selection().is_empty());
        assert_eq!(page.elements().len(), count - 1);
        for edge in &edges {
            let e = page.get(edge).unwrap();
            let g = e.geometry.as_ref().unwrap();
            assert!(
                (e.source.is_none() && g.source_point.is_some())
                    || (e.target.is_none() && g.target_point.is_some()),
                "edge {edge} still attached"
            );
        }
        reopened(&editor);
        editor.apply(Command::Undo);
        assert_eq!(editor.page().unwrap().elements().len(), count);
        let fresh = PageView::build(editor.page().unwrap(), &Fonts::bundled());
        assert_eq!(editor.view().unwrap().scene.items, fresh.scene.items);

        editor.apply(Command::SelectElements(vec![id.clone()]));
        editor.apply(Command::Delete {
            include_edges: true,
        });
        assert_eq!(
            editor.page().unwrap().elements().len(),
            count - 1 - edges.len()
        );
    }

    #[test]
    fn group_ungroup_order_and_duplicate() {
        let mut editor = opened();
        editor.apply(Command::SelectShapes);
        let shapes: Vec<String> = editor.selection().to_vec();
        let pair = shapes[..2].to_vec();
        let before: Vec<_> = pair.iter().map(|id| geometry(&editor, id)).collect();
        let absolute = |editor: &mut Editor, id: &str| {
            editor
                .view()
                .unwrap()
                .hit
                .outline(id)
                .unwrap()
                .frame
                .unwrap()
                .0
        };
        let place: Vec<Rect> = pair.iter().map(|id| absolute(&mut editor, id)).collect();

        editor.apply(Command::SelectElements(pair.clone()));
        editor.apply(Command::Group);
        let [group] = editor.selection() else {
            panic!("the group is not selected: {:?}", editor.selection());
        };
        let group = group.clone();
        let page = editor.page().unwrap();
        assert!(page.get(&group).unwrap().style.has_token("group"));
        for id in &pair {
            assert_eq!(
                page.get(id).unwrap().parent.as_deref(),
                Some(group.as_str())
            );
        }
        for (id, was) in pair.iter().zip(&place) {
            assert_eq!(absolute(&mut editor, id), *was, "{id} moved on the page");
        }
        // Moving the group carries the children.
        let frame = absolute(&mut editor, &pair[0]);
        let grab = Point::new(frame.x + 2.0, frame.center().y);
        drag(
            &mut editor,
            grab,
            Point::new(grab.x + 50.0, grab.y),
            Mods {
                alt: true,
                ..Mods::default()
            },
        );
        for (id, was) in pair.iter().zip(&place) {
            assert_eq!(absolute(&mut editor, id).x, was.x + 50.0);
        }
        reopened(&editor);
        editor.apply(Command::Undo);

        editor.apply(Command::SelectElements(vec![group.clone()]));
        editor.apply(Command::Ungroup);
        assert!(!editor.page().unwrap().contains(&group));
        // The edge between the pair moved into the group with them (draw.io keeps an
        // edge in the nearest common ancestor of its ends), so it is selected too.
        assert_eq!(editor.selection()[..2], pair[..]);
        assert_eq!(editor.selection()[2..], ["c6".to_owned()]);
        for (id, was) in pair.iter().zip(&before) {
            assert_eq!(geometry(&editor, id), *was);
        }

        // Order: to the back and to the front of the siblings.
        let first = shapes[0].clone();
        let layer = editor
            .page()
            .unwrap()
            .get(&first)
            .unwrap()
            .parent
            .clone()
            .unwrap();
        let order = |editor: &Editor| -> Vec<String> {
            let page = editor.page().unwrap();
            page.children(&layer).map(|e| e.id.clone()).collect()
        };
        editor.apply(Command::SelectElements(vec![first.clone()]));
        editor.apply(Command::ToFront);
        assert_eq!(order(&editor).last(), Some(&first));
        editor.apply(Command::ToBack);
        assert_eq!(order(&editor).first(), Some(&first));

        // Duplicate: a copy one grid step away, selected.
        let count = editor.page().unwrap().elements().len();
        editor.apply(Command::Duplicate);
        let [copy] = editor.selection() else {
            panic!("the copy is not selected");
        };
        let copy = copy.clone();
        assert_ne!(copy, first);
        assert_eq!(editor.page().unwrap().elements().len(), count + 1);
        let (a, b) = (geometry(&editor, &first), geometry(&editor, &copy));
        assert_eq!((b.x - a.x, b.y - a.y), (GRID, GRID));
        let again = reopened(&editor);
        assert_eq!(again.page().unwrap().elements().len(), count + 1);
        let fresh = PageView::build(editor.page().unwrap(), &Fonts::bundled());
        assert_eq!(editor.view().unwrap().scene.items, fresh.scene.items);
    }

    /// Every corpus page of the real tier: each shape that can be dragged is moved
    /// and the move undone, and the display is checked against a fresh build.
    #[test]
    fn moves_on_real_diagrams_keep_the_display_in_step() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/real");
        let fonts = Fonts::bundled();
        let mut moved = 0;
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for file in files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "drawio"))
        {
            let mut editor = Editor::new();
            editor.set_canvas_size(1200.0, 800.0);
            editor.apply(Command::Open {
                name: file.display().to_string(),
                bytes: std::fs::read(file).unwrap(),
            });
            let original = editor.export().unwrap();
            editor.apply(Command::SelectAll);
            let ids: Vec<String> = editor.selection().iter().take(6).cloned().collect();
            for id in ids {
                editor.apply(Command::SelectElements(vec![id.clone()]));
                editor.apply(Command::Nudge {
                    dx: 30.0,
                    dy: 20.0,
                    now_ms: 0.0,
                });
                if !editor.can_undo() {
                    continue;
                }
                let fresh = PageView::build(editor.page().unwrap(), &fonts);
                assert_eq!(
                    editor.view().unwrap().scene.items,
                    fresh.scene.items,
                    "{} after moving {id}",
                    file.display()
                );
                editor.apply(Command::Undo);
                moved += 1;
            }
            assert_eq!(editor.export().unwrap(), original, "{}", file.display());
            assert!(!editor.is_dirty());
        }
        assert!(moved > 30, "{moved} moves");
    }
}
