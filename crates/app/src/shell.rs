//! The editor's frame: menu bar, toolbar, side panels, page tabs and status bar
//! around the canvas, in the arrangement of docs/specs/10-ui.md.

use diagrove_model::{Element, ElementKind};
use egui::{Key, KeyboardShortcut, Modifiers};

use crate::account::ui::{EditorFacts, UiAction};
use crate::account::{Account, Effect, Notice};
use crate::canvas::Canvas;
use crate::editor::{Command, Editor, Panel, ThemeChoice, ZOOM_STEP};
use crate::icons::{self, Icon};
use crate::live::{Live, LocalPresence, Target};
use crate::source_panel::SourcePanel;
use crate::text as t;
use crate::theme::{self, Palette};

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: true,
    mac_cmd: false,
    command: true,
};

/// Things only the host (the browser glue) can do, asked for by the shell.
#[derive(Clone, Debug, Default)]
pub struct Requests {
    /// Show the file picker.
    pub open_file: bool,
    /// Hand this file to the user: `(name, contents)`.
    pub save: Option<(String, String)>,
    /// Hand these bytes to the user as a file: `(name, mime type, bytes)`.
    pub download: Option<(String, String, Vec<u8>)>,
    /// Leave the page for this URL (sign-in).
    pub navigate: Option<String>,
    /// Show this path in the address bar without loading it.
    pub address: Option<String>,
    /// A file dropped on the page, to be read and opened.
    #[cfg(target_arch = "wasm32")]
    pub dropped: Option<std::sync::Arc<dyn egui::DroppedFile + Send + Sync>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormatTab {
    Style,
    Text,
    Arrange,
}

/// What a menu entry or key does.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    Run(Command),
    OpenFile,
    /// Save to where the document came from: the server, or a download.
    Save,
    /// Always a download, whatever the origin.
    Download,
    /// Download the page shown as a Mermaid flowchart source.
    ExportMermaid,
    /// Download the page shown as an Excalidraw scene.
    ExportExcalidraw,
    /// Arrow keys: move the selection by this many page units.
    Nudge(f64, f64),
    /// Ctrl+arrow keys: change the size of the selection.
    Grow(f64, f64),
}

struct Binding {
    shortcut: KeyboardShortcut,
    label: &'static str,
    action: Action,
    /// Plain keys are ignored while a text field has the keyboard.
    plain: bool,
}

const SHIFT: Modifiers = Modifiers::SHIFT;

/// The media type an exported Excalidraw scene is handed over with.
const EXCALIDRAW_MIME: &str = "application/json";

/// The key bindings, following draw.io's defaults where it has the action
/// (`EditorUi.createKeyHandler` and the actions' shortcuts upstream).
/// Ctrl+0 sets 100% here; in draw.io it opens a dialog asking for the zoom.
///
/// A binding without Shift also matches with Shift held, so of two bindings that
/// differ only by Shift the one with Shift comes first.
/// The command a key press runs, from the same table as the editor's shortcuts:
/// `key` is a key name as `egui::Key::from_name` reads it (`Delete`, `Escape`,
/// `ArrowLeft`, `A`). Escape during a drag cancels it. Save and Open, which need
/// the host, give `None`.
pub fn key_command(
    editor: &crate::editor::Editor,
    key: &str,
    mods: crate::edit::Mods,
    now_ms: f64,
) -> Option<Command> {
    let key = Key::from_name(key)?;
    if key == Key::Escape
        && mods == crate::edit::Mods::default()
        && (editor.is_pressed() || editor.gesture().is_some())
    {
        return Some(Command::CancelGesture);
    }
    let pressed = Modifiers {
        alt: mods.alt,
        ctrl: false,
        shift: mods.shift,
        mac_cmd: false,
        command: mods.ctrl,
    };
    let table = bindings();
    let found = table
        .iter()
        .find(|b| b.shortcut.logical_key == key && b.shortcut.modifiers == pressed)
        .or_else(|| {
            let unshifted = Modifiers {
                shift: false,
                ..pressed
            };
            table.iter().find(|b| {
                b.shortcut.logical_key == key
                    && !b.shortcut.modifiers.shift
                    && b.shortcut.modifiers == unshifted
            })
        })?;
    match found.action.clone() {
        Action::Run(command) => Some(command),
        Action::Nudge(dx, dy) => Some(Command::Nudge { dx, dy, now_ms }),
        Action::Grow(dx, dy) => Some(Command::ResizeBy { dx, dy, now_ms }),
        Action::OpenFile
        | Action::Save
        | Action::Download
        | Action::ExportMermaid
        | Action::ExportExcalidraw => None,
    }
}

fn bindings() -> Vec<Binding> {
    let b = |modifiers, key, label, action| Binding {
        shortcut: KeyboardShortcut::new(modifiers, key),
        label,
        action,
        plain: modifiers == Modifiers::NONE,
    };
    let run = Action::Run;
    let grid = crate::geometry::GRID;
    let mut edit = vec![
        b(CMD, Key::S, t::SAVE, Action::Save),
        b(CMD_SHIFT, Key::Z, t::REDO, run(Command::Redo)),
        b(CMD, Key::Z, t::UNDO, run(Command::Undo)),
        b(CMD, Key::Y, t::REDO, run(Command::Redo)),
        b(
            CMD,
            Key::Delete,
            t::DELETE_WITH_EDGES,
            run(Command::Delete {
                include_edges: true,
            }),
        ),
        b(
            CMD,
            Key::Backspace,
            t::DELETE_WITH_EDGES,
            run(Command::Delete {
                include_edges: true,
            }),
        ),
        b(
            Modifiers::NONE,
            Key::Delete,
            t::DELETE,
            run(Command::Delete {
                include_edges: false,
            }),
        ),
        b(
            Modifiers::NONE,
            Key::Backspace,
            t::DELETE,
            run(Command::Delete {
                include_edges: false,
            }),
        ),
        b(CMD, Key::D, t::DUPLICATE, run(Command::Duplicate)),
        b(CMD_SHIFT, Key::F, t::TO_FRONT, run(Command::ToFront)),
        b(CMD_SHIFT, Key::B, t::TO_BACK, run(Command::ToBack)),
        b(CMD_SHIFT, Key::U, t::UNGROUP, run(Command::Ungroup)),
    ];
    for (key, dx, dy) in [
        (Key::ArrowLeft, -1.0, 0.0),
        (Key::ArrowRight, 1.0, 0.0),
        (Key::ArrowUp, 0.0, -1.0),
        (Key::ArrowDown, 0.0, 1.0),
    ] {
        edit.push(b(
            CMD_SHIFT,
            key,
            t::RESIZE_GRID,
            Action::Grow(dx * grid, dy * grid),
        ));
        edit.push(b(CMD, key, t::RESIZE_ONE, Action::Grow(dx, dy)));
        edit.push(b(
            SHIFT,
            key,
            t::NUDGE_GRID,
            Action::Nudge(dx * grid, dy * grid),
        ));
        edit.push(b(Modifiers::NONE, key, t::NUDGE_ONE, Action::Nudge(dx, dy)));
    }
    let mut all = vec![
        b(CMD, Key::O, t::OPEN, Action::OpenFile),
        b(CMD_SHIFT, Key::A, t::SELECT_NONE, run(Command::SelectNone)),
        b(CMD, Key::A, t::SELECT_ALL, run(Command::SelectAll)),
        b(
            CMD_SHIFT,
            Key::I,
            t::SELECT_SHAPES,
            run(Command::SelectShapes),
        ),
        b(
            CMD_SHIFT,
            Key::E,
            t::SELECT_EDGES,
            run(Command::SelectEdges),
        ),
        b(
            Modifiers::NONE,
            Key::Escape,
            t::SELECT_NONE,
            run(Command::SelectNone),
        ),
        b(
            CMD,
            Key::Equals,
            t::ZOOM_IN,
            run(Command::ZoomBy {
                factor: ZOOM_STEP,
                anchor: None,
            }),
        ),
        b(
            CMD,
            Key::Plus,
            t::ZOOM_IN,
            run(Command::ZoomBy {
                factor: ZOOM_STEP,
                anchor: None,
            }),
        ),
        b(
            CMD,
            Key::Minus,
            t::ZOOM_OUT,
            run(Command::ZoomBy {
                factor: 1.0 / ZOOM_STEP,
                anchor: None,
            }),
        ),
        b(CMD, Key::Num0, t::ZOOM_ACTUAL, run(Command::SetZoom(1.0))),
        b(CMD_SHIFT, Key::H, t::ZOOM_FIT, run(Command::Fit)),
        b(CMD, Key::J, t::ZOOM_FIT_PAGE, run(Command::FitPage)),
        b(
            Modifiers::NONE,
            Key::Home,
            t::RESET_VIEW,
            run(Command::ResetView),
        ),
        b(
            Modifiers::NONE,
            Key::Enter,
            t::RESET_VIEW,
            run(Command::ResetView),
        ),
        b(CMD_SHIFT, Key::G, t::GRID, run(Command::ToggleGrid)),
        b(CMD, Key::G, t::GROUP, run(Command::Group)),
        b(
            CMD_SHIFT,
            Key::P,
            t::PANEL_FORMAT,
            run(Command::TogglePanel(Panel::Format)),
        ),
        b(
            CMD_SHIFT,
            Key::K,
            t::PANEL_SHAPES,
            run(Command::TogglePanel(Panel::Shapes)),
        ),
        b(
            CMD_SHIFT,
            Key::PageDown,
            t::NEXT_PAGE,
            run(Command::NextPage),
        ),
        b(
            CMD_SHIFT,
            Key::PageUp,
            t::PREVIOUS_PAGE,
            run(Command::PreviousPage),
        ),
    ];
    edit.append(&mut all);
    edit
}

/// A scripted camera move used to measure frame times.
pub struct Bench {
    pub kind: String,
    frame: u32,
    frames: u32,
    last_ms: f64,
    intervals: Vec<f64>,
    raster: Vec<f64>,
    base_zoom: f64,
    /// For the stepped zoom: when the current step began, and each step's time
    /// until every visible tile was sharp.
    step_started: f64,
    step_times: Vec<f64>,
    /// Time to draw the drag preview, per frame.
    overlay: Vec<f64>,
}

pub struct Shell {
    pub editor: Editor,
    /// Accounts, server documents and sharing; idle without a server.
    pub account: Account,
    /// Real-time editing of the open server document; off otherwise.
    pub live: Live,
    canvas: Canvas,
    search: String,
    format_tab: FormatTab,
    bindings: Vec<Binding>,
    pub requests: Requests,
    pub bench: Option<Bench>,
    /// JSON of the last finished measurement.
    pub bench_result: Option<String>,
    /// Name of the graphics backend, shown in the status bar.
    pub backend: String,
    /// What the last save wrote.
    pub last_saved: Option<String>,
    bench_drag_start: Option<diagrove_geom::Point>,
    frames: u64,
    /// The source panel of a live Mermaid block.
    pub source: SourcePanel,
    /// Where the entries of the open menus and of the shape panel were drawn
    /// this frame, by label, for the browser checks.
    pub targets: Vec<(String, egui::Rect)>,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    pub fn new() -> Self {
        Self {
            editor: Editor::new(),
            account: Account::new(),
            live: Live::new(),
            canvas: Canvas::default(),
            search: String::new(),
            format_tab: FormatTab::Style,
            bindings: bindings(),
            requests: Requests::default(),
            bench: None,
            bench_result: None,
            backend: String::new(),
            last_saved: None,
            bench_drag_start: None,
            frames: 0,
            source: SourcePanel::default(),
            targets: Vec::new(),
        }
    }

    pub fn canvas_stats(&self) -> crate::canvas::CanvasStats {
        self.canvas.stats
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    fn perform(&mut self, action: Action) {
        match action {
            Action::Run(command) => {
                if moves_view(&command) {
                    self.live.stop_following();
                }
                self.editor.apply(command);
            }
            Action::OpenFile => self.requests.open_file = true,
            Action::Save => self.save(),
            Action::Download => self.download(),
            Action::ExportMermaid => self.export_mermaid(),
            Action::ExportExcalidraw => self.export_excalidraw(),
            Action::Nudge(dx, dy) => self.editor.apply(Command::Nudge {
                dx,
                dy,
                now_ms: crate::now_ms(),
            }),
            Action::Grow(dx, dy) => self.editor.apply(Command::ResizeBy {
                dx,
                dy,
                now_ms: crate::now_ms(),
            }),
        }
    }

    /// Opens a file from this computer; it is no longer a server document.
    pub fn open_local(&mut self, name: String, bytes: Vec<u8>) {
        self.live.stop();
        self.account.forget_opened();
        self.editor.apply(Command::Open { name, bytes });
    }

    /// Saves to where the document came from: a server document is saved to the
    /// server (with its version, so a newer one there is not overwritten); any
    /// other is handed to the user as a download.
    pub fn save(&mut self) {
        // A live document is saved by acknowledgements, never by `PUT`.
        if self.account.opened.is_some() && self.live.save() {
            return;
        }
        if self.account.opened.is_some() {
            if let Some(text) = self.editor.export() {
                let position = self.editor.save_position();
                self.last_saved = Some(text.clone());
                self.account.save(text, position);
            }
            return;
        }
        self.download();
    }

    /// Exports the document and asks the host to hand it to the user.
    pub fn download(&mut self) {
        let (Some(text), Some(name)) = (self.editor.export(), self.editor.document_name()) else {
            return;
        };
        let name = if name.ends_with(".drawio") {
            name.to_owned()
        } else {
            format!("{name}.drawio")
        };
        self.last_saved = Some(text.clone());
        self.requests.save = Some((name, text));
        // A download of a server document leaves the server copy unsaved.
        if self.account.opened.is_none() {
            self.editor.apply(Command::MarkSaved);
        }
    }

    /// True when "Export structure as Mermaid" is offered: whenever a document is
    /// open, whatever is selected and whether or not it can be edited.
    pub fn can_export_mermaid(&self) -> bool {
        self.mermaid_export().is_some()
    }

    /// What "Export structure as Mermaid" hands to the user: the file's name and
    /// the page shown as a Mermaid flowchart source.
    pub fn mermaid_export(&self) -> Option<(String, String)> {
        let name = crate::mermaid::export_name(self.editor.document_name()?);
        Some((name, crate::mermaid::export_source(self.editor.page()?)))
    }

    /// Asks the host to hand the page shown to the user as a Mermaid source. The
    /// document is only read: nothing is saved, and it stays as unsaved as it was.
    pub fn export_mermaid(&mut self) {
        if let Some((name, text)) = self.mermaid_export() {
            self.requests.download = Some((name, "text/plain".to_owned(), text.into_bytes()));
        }
    }

    /// True when "Export as Excalidraw" is offered: whenever a document is open,
    /// whatever is selected and whether or not it can be edited.
    pub fn can_export_excalidraw(&self) -> bool {
        self.editor.document_name().is_some() && self.editor.page().is_some()
    }

    /// What "Export as Excalidraw" gives for the page shown: the file's name, and
    /// the scene with its notes (docs/specs/07-excalidraw.md, "Contract (M6, third
    /// round): export"). Only reads the document.
    pub fn excalidraw_export(&self) -> Option<(String, diagrove_excalidraw::Exported)> {
        let name = crate::excalidraw::export_name(self.editor.document_name()?);
        Some((name, diagrove_excalidraw::export(self.editor.page()?)))
    }

    /// Asks the host to hand the page shown to the user as an Excalidraw scene,
    /// and opens the Notes panel, which says that the export is not lossless and
    /// lists its notes. The document is only read: nothing is saved, and it stays
    /// as unsaved as it was.
    pub fn export_excalidraw(&mut self) {
        if let Some((name, exported)) = self.excalidraw_export() {
            self.requests.download = Some((
                name,
                EXCALIDRAW_MIME.to_owned(),
                exported.scene.into_bytes(),
            ));
            self.editor.set_export_notes(exported.notes);
            self.editor.show_notes = true;
        }
    }

    /// Applies what the account's responses asked for.
    pub fn account_effects(&mut self, ctx: &egui::Context) {
        for effect in self.account.take_effects() {
            match effect {
                Effect::Open {
                    name,
                    bytes,
                    read_only,
                } => {
                    self.editor.apply(Command::Open { name, bytes });
                    if read_only {
                        self.editor.apply(Command::SetReadOnly(true));
                    }
                    match self.account.opened.as_ref() {
                        Some(opened) if self.editor.has_document() => {
                            let target = match &opened.link {
                                Some(link) => Target::Link(link.clone()),
                                None => Target::Document(opened.id.clone()),
                            };
                            let can_edit = opened.can_edit();
                            self.live.start(target, can_edit);
                            self.live_read_only(crate::now_ms());
                        }
                        _ => self.live.stop(),
                    }
                }
                Effect::MarkSavedAt(position) => {
                    self.editor.apply(Command::MarkSavedAt(position));
                }
                Effect::Rename(name) => self.editor.apply(Command::Rename(name)),
                Effect::Navigate(url) => self.requests.navigate = Some(url),
                Effect::SetAddress(path) => self.requests.address = Some(path),
                Effect::Download { name, mime, bytes } => {
                    self.requests.download = Some((name, mime, bytes));
                }
                Effect::Copy(text) => ctx.copy_text(text),
                Effect::GoLive => {
                    // Only a document that has not been tried yet (a server
                    // without sync stays on `PUT`), and only when the server
                    // has every edit: connecting loads the server's document.
                    let opened = self.account.opened.as_ref().filter(|o| o.link.is_none());
                    if let Some(opened) = opened {
                        if self.live.phase() == crate::live::Phase::Off
                            && self.editor.has_document()
                            && !self.editor.is_dirty()
                        {
                            let target = Target::Document(opened.id.clone());
                            let can_edit = opened.can_edit();
                            self.live.start(target, can_edit);
                        }
                    }
                }
            }
        }
    }

    fn account_windows(&mut self, ctx: &egui::Context, palette: &Palette) {
        let facts = EditorFacts {
            has_document: self.editor.has_document(),
            dirty: self.editor.has_document() && self.editor.is_dirty(),
            document_name: self.editor.document_name().map(str::to_owned),
            now: crate::unix_now(),
        };
        for action in self.account.windows(ctx, palette, &facts) {
            match action {
                UiAction::SaveAsNew(title) => {
                    if let Some(text) = self.editor.export() {
                        let position = self.editor.save_position();
                        self.account.save_as_new(&title, text, position);
                    }
                }
            }
        }
    }

    fn shortcut_text(&self, ctx: &egui::Context, action: &Action) -> String {
        self.bindings
            .iter()
            .find(|b| b.action == *action)
            .map(|b| ctx.format_shortcut(&b.shortcut))
            .unwrap_or_default()
    }

    /// One frame of the whole interface.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.frames += 1;
        self.targets.clear();
        let ctx = ui.ctx().clone();
        ctx.set_theme(match self.editor.theme {
            ThemeChoice::System => egui::ThemePreference::System,
            ThemeChoice::Light => egui::ThemePreference::Light,
            ThemeChoice::Dark => egui::ThemePreference::Dark,
        });
        let palette = Palette::of(ctx.theme() == egui::Theme::Dark);

        self.account_effects(&ctx);
        self.dropped_files(&ctx);
        self.pasted(&ctx);
        self.keys(&ctx);
        self.drive_bench(&ctx);
        self.live_frame(&ctx, crate::now_ms());

        egui::Panel::top("menu")
            .frame(bar_frame(palette.panel, 4, 2))
            .show(ui, |ui| self.menu_bar(ui, &palette));
        egui::Panel::top("toolbar")
            .frame(bar_frame(palette.panel_alt, 6, 3))
            .show(ui, |ui| self.toolbar(ui, &palette));
        egui::Panel::bottom("status")
            .frame(bar_frame(palette.panel, 8, 2))
            .show(ui, |ui| self.status_bar(ui, &palette));
        egui::Panel::bottom("pages")
            .frame(bar_frame(palette.panel_alt, 6, 2))
            .show(ui, |ui| self.page_tabs(ui, &palette));
        if self.editor.show_notes {
            egui::Panel::bottom("notes")
                .resizable(true)
                .default_size(140.0)
                .size_range(60.0..=400.0)
                .show(ui, |ui| self.notes_panel(ui, &palette));
        }
        if self.editor.show_shapes {
            egui::Panel::left("shapes")
                .resizable(true)
                .default_size(212.0)
                .size_range(150.0..=360.0)
                .show(ui, |ui| self.shapes_panel(ui, &palette));
        }
        if self.editor.show_format {
            egui::Panel::right("format")
                .resizable(true)
                .default_size(252.0)
                .size_range(200.0..=420.0)
                .show(ui, |ui| self.format_panel(ui, &palette));
        }
        let asked = self.source.show(ui, &mut self.editor, &palette);
        if let Some((name, text)) = asked.save {
            self.requests.download = Some((name, "text/plain".to_owned(), text.into_bytes()));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let commands = self
                    .canvas
                    .show(ui, &mut self.editor, &palette, crate::now_ms());
                for command in commands {
                    if moves_view(&command) {
                        self.live.stop_following();
                    }
                    self.editor.apply(command);
                }
                if let Some(response) = self.canvas.response.clone() {
                    if self.editor.has_document() {
                        response.context_menu(|ui| self.context_menu(ui));
                    }
                }
                if let Some(rect) = self.canvas.rect.filter(|_| self.live.is_live()) {
                    if self.editor.has_document() {
                        self.live
                            .draw_overlay(&ui.painter_at(rect), rect, &mut self.editor);
                    }
                }
                self.error_banner(ui, &palette);
            });
        self.shortcuts_window(&ctx);
        self.live.history_window(&ctx, &palette);
        self.account_windows(&ctx, &palette);
        self.account_effects(&ctx);
        self.live_frame(&ctx, crate::now_ms());
    }

    /// Makes the editor read-only or not as live editing requires.
    fn live_read_only(&mut self, now: f64) {
        if let Some(read_only) = self.live.read_only(now) {
            if self.editor.is_read_only() != read_only {
                self.editor.apply(Command::SetReadOnly(read_only));
            }
        }
    }

    /// Live editing's share of a frame: timers and updates, read-only state,
    /// notices, the role, presence and follow mode.
    pub fn live_frame(&mut self, ctx: &egui::Context, now: f64) {
        // The document it was started for is no longer open (deleted, a local
        // file opened, signed out).
        let still_open = match (self.live.target(), self.account.opened.as_ref()) {
            (None, _) => true,
            (Some(Target::Document(id)), Some(o)) => o.link.is_none() && o.id == *id,
            (Some(Target::Link(link)), Some(o)) => o.link.as_deref() == Some(link.as_str()),
            (Some(_), None) => false,
        };
        if !still_open {
            self.live.stop();
        }
        self.live.csrf = self.account.me.as_ref().map(|m| m.csrf.clone());
        if self.live.is_live() {
            let presence = LocalPresence {
                page: self.editor.current_page_key(),
                cursor: self.canvas.pointer().map(|p| (p.x, p.y)),
                selection: self.editor.selection().to_vec(),
                viewport: self.editor.has_document().then(|| {
                    let a = self.editor.visible_area();
                    [a.x, a.y, a.width, a.height]
                }),
            };
            self.live.set_presence(presence);
        }
        self.live.tick(&mut self.editor, now);
        self.live_read_only(now);
        if self.live.is_live() {
            self.live.apply_follow(&mut self.editor);
            if self.live.status(now) == Some(crate::live::Status::Saved) && self.editor.is_dirty() {
                self.editor.apply(Command::MarkSaved);
            }
            if self.live.phase() == crate::live::Phase::Open {
                if let Some(opened) = self.account.opened.as_mut().filter(|o| o.link.is_none()) {
                    opened.role = self.live.role;
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some((text, error)) = self.live.notice.take() {
            self.account.notice = Some(Notice {
                text,
                error,
                shown_ms: None,
            });
        }
        if std::mem::take(&mut self.live.sign_in) && self.account.available() {
            self.account.windows.sign_in = true;
        }
    }

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let Some(file) = dropped.into_iter().next() else {
            return;
        };
        // A browser hands over the contents asynchronously, so there the host
        // reads the file and sends the bytes back as an `Open` command.
        #[cfg(target_arch = "wasm32")]
        {
            self.requests.dropped = Some(file);
        }
        #[cfg(not(target_arch = "wasm32"))]
        match file.bytes() {
            Ok(bytes) => self.open_local(file.path().display().to_string(), bytes),
            Err(error) => log_error(&error),
        }
    }

    /// Text pasted while no text field has the keyboard goes to the document.
    fn pasted(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let texts: Vec<String> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                })
                .collect()
        });
        for text in texts {
            self.paste_text(text);
        }
    }

    /// Text from the clipboard, pasted onto the canvas: an Excalidraw scene is
    /// inserted as shapes (07, "Editor"); any other text does nothing.
    pub fn paste_text(&mut self, text: String) {
        self.editor.apply(Command::Paste(text));
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        // In the source editor the keys are the text's: only saving, undo and
        // redo stay the document's.
        let in_source = self.source.has_keyboard(ctx);
        let mut hit = Vec::new();
        // Escape ends a drag before it means anything else.
        if (self.editor.gesture().is_some() || self.editor.is_pressed())
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.editor.apply(Command::CancelGesture);
        }
        // Then it closes the source panel.
        if self.editor.source_panel().is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.editor.apply(Command::CloseSource);
        }
        ctx.input_mut(|input| {
            for binding in &self.bindings {
                let plain = binding.plain || binding.shortcut.modifiers == SHIFT;
                if plain && typing {
                    continue;
                }
                let kept = matches!(
                    binding.action,
                    Action::Save | Action::Run(Command::Undo | Command::Redo)
                );
                if in_source && !kept {
                    continue;
                }
                if input.consume_shortcut(&binding.shortcut) {
                    hit.push(binding.action.clone());
                }
            }
        });
        // Keys pressed in one frame come out in the bindings' order, not the order
        // they were pressed. Saving reads the document, so it runs after every
        // edit of the same frame: an arrow key then Ctrl+S saves the moved shape.
        hit.sort_by_key(|action| matches!(action, Action::Save | Action::Download));
        for action in hit {
            self.perform(action);
        }
    }

    // ---- bars --------------------------------------------------------------

    fn menu_item(&mut self, ui: &mut egui::Ui, label: &str, action: Action, enabled: bool) {
        let shortcut = self.shortcut_text(ui.ctx(), &action);
        let button = egui::Button::new(label).shortcut_text(shortcut);
        let response = ui.add_enabled(enabled, button);
        self.targets.push((label.to_owned(), response.rect));
        if response.clicked() {
            self.perform(action);
            ui.close();
        }
    }

    /// The menu of the canvas's secondary button, for what is selected.
    fn context_menu(&mut self, ui: &mut egui::Ui) {
        let run = Action::Run;
        let editable = !self.editor.is_read_only();
        let any = !self.editor.selection().is_empty();
        let blocks = self.editor.selected_blocks().len();
        if !any {
            self.menu_item(ui, t::SELECT_ALL, run(Command::SelectAll), true);
            self.menu_item(
                ui,
                t::MERMAID_DIAGRAM,
                run(Command::InsertMermaid),
                editable,
            );
            return;
        }
        let delete = run(Command::Delete {
            include_edges: false,
        });
        self.menu_item(ui, t::DELETE, delete, editable);
        self.menu_item(ui, t::DUPLICATE, run(Command::Duplicate), editable);
        self.menu_item(ui, t::TO_FRONT, run(Command::ToFront), editable);
        self.menu_item(ui, t::TO_BACK, run(Command::ToBack), editable);
        if blocks > 0 {
            ui.separator();
            let single = blocks == 1 && self.editor.selection().len() == 1;
            self.menu_item(ui, t::MERMAID_EDIT_SOURCE, run(Command::OpenSource), single);
            // A read-only document has no detach.
            if editable {
                let able = self.editor.can_detach();
                self.menu_item(ui, t::MERMAID_DETACH, run(Command::Detach), able);
            }
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let open = self.editor.has_document();
        let run = Action::Run;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(egui::RichText::new(t::APP_NAME).font(theme::bold(13.0)));
            ui.add_space(6.0);
            let file = ui.menu_button(t::MENU_FILE, |ui| {
                self.menu_item(ui, t::OPEN, Action::OpenFile, true);
                let saveable = open
                    && self
                        .account
                        .opened
                        .as_ref()
                        .is_none_or(crate::account::Opened::can_edit);
                self.menu_item(ui, t::SAVE, Action::Save, saveable);
                self.menu_item(ui, t::DOWNLOAD_COPY, Action::Download, open);
                let exportable = self.can_export_mermaid();
                self.menu_item(ui, t::MERMAID_EXPORT, Action::ExportMermaid, exportable);
                let exportable = self.can_export_excalidraw();
                self.menu_item(
                    ui,
                    t::EXCALIDRAW_EXPORT,
                    Action::ExportExcalidraw,
                    exportable,
                );
                let facts = EditorFacts {
                    has_document: open,
                    dirty: open && self.editor.is_dirty(),
                    document_name: self.editor.document_name().map(str::to_owned),
                    now: crate::unix_now(),
                };
                self.account.file_menu(ui, &facts);
                if self.live.history_available() && ui.button(t::VERSION_HISTORY).clicked() {
                    self.live.open_history();
                    ui.close();
                }
            });
            let any = !self.editor.selection().is_empty();
            ui.menu_button(t::MENU_EDIT, |ui| {
                let (undo, redo) = (self.editor.can_undo(), self.editor.can_redo());
                self.menu_item(ui, t::UNDO, run(Command::Undo), undo);
                self.menu_item(ui, t::REDO, run(Command::Redo), redo);
                ui.separator();
                let delete = |include_edges| run(Command::Delete { include_edges });
                self.menu_item(ui, t::DELETE, delete(false), any);
                self.menu_item(ui, t::DELETE_WITH_EDGES, delete(true), any);
                self.menu_item(ui, t::DUPLICATE, run(Command::Duplicate), any);
                ui.separator();
                self.menu_item(ui, t::SELECT_ALL, run(Command::SelectAll), open);
                self.menu_item(ui, t::SELECT_NONE, run(Command::SelectNone), open);
                self.menu_item(ui, t::SELECT_SHAPES, run(Command::SelectShapes), open);
                self.menu_item(ui, t::SELECT_EDGES, run(Command::SelectEdges), open);
            });
            let arrange = ui.menu_button(t::MENU_ARRANGE, |ui| {
                self.menu_item(ui, t::TO_FRONT, run(Command::ToFront), any);
                self.menu_item(ui, t::TO_BACK, run(Command::ToBack), any);
                ui.separator();
                self.menu_item(ui, t::GROUP, run(Command::Group), any);
                self.menu_item(ui, t::UNGROUP, run(Command::Ungroup), any);
                if !self.editor.is_read_only() {
                    ui.separator();
                    let able = self.editor.can_detach();
                    self.menu_item(ui, t::MERMAID_DETACH, run(Command::Detach), able);
                }
            });
            let insert = ui.menu_button(t::MENU_INSERT, |ui| {
                let editable = open && !self.editor.is_read_only();
                self.menu_item(
                    ui,
                    t::MERMAID_DIAGRAM,
                    run(Command::InsertMermaid),
                    editable,
                );
            });
            let menus = [
                (t::MENU_FILE, file.response.rect),
                (t::MENU_ARRANGE, arrange.response.rect),
                (t::MENU_INSERT, insert.response.rect),
            ];
            for (label, rect) in menus {
                self.targets.push((format!("menu:{label}"), rect));
            }
            ui.menu_button(t::MENU_VIEW, |ui| {
                for (on, label, action) in [
                    (
                        self.editor.show_shapes,
                        t::PANEL_SHAPES,
                        run(Command::TogglePanel(Panel::Shapes)),
                    ),
                    (
                        self.editor.show_format,
                        t::PANEL_FORMAT,
                        run(Command::TogglePanel(Panel::Format)),
                    ),
                    (
                        self.editor.show_notes,
                        t::PANEL_NOTES,
                        run(Command::TogglePanel(Panel::Notes)),
                    ),
                    (self.editor.grid, t::GRID, run(Command::ToggleGrid)),
                ] {
                    let shortcut = self.shortcut_text(ui.ctx(), &action);
                    let button = egui::Button::new(label)
                        .selected(on)
                        .shortcut_text(shortcut);
                    if ui.add(button).clicked() {
                        self.perform(action);
                        ui.close();
                    }
                }
                ui.separator();
                let zoom = |factor| {
                    run(Command::ZoomBy {
                        factor,
                        anchor: None,
                    })
                };
                self.menu_item(ui, t::ZOOM_IN, zoom(ZOOM_STEP), open);
                self.menu_item(ui, t::ZOOM_OUT, zoom(1.0 / ZOOM_STEP), open);
                self.menu_item(ui, t::ZOOM_ACTUAL, run(Command::SetZoom(1.0)), open);
                self.menu_item(ui, t::ZOOM_FIT, run(Command::Fit), open);
                self.menu_item(ui, t::ZOOM_FIT_PAGE, run(Command::FitPage), open);
                let any = !self.editor.selection().is_empty();
                self.menu_item(ui, t::ZOOM_SELECTION, run(Command::ZoomToSelection), any);
                self.menu_item(ui, t::RESET_VIEW, run(Command::ResetView), open);
                ui.separator();
                ui.menu_button(t::THEME, |ui| {
                    for (choice, label) in [
                        (ThemeChoice::System, t::THEME_SYSTEM),
                        (ThemeChoice::Light, t::THEME_LIGHT),
                        (ThemeChoice::Dark, t::THEME_DARK),
                    ] {
                        let button = egui::Button::new(label).selected(self.editor.theme == choice);
                        if ui.add(button).clicked() {
                            self.editor.apply(Command::SetTheme(choice));
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button(t::MENU_HELP, |ui| {
                if ui.button(t::SHORTCUTS).clicked() {
                    self.editor.apply(Command::TogglePanel(Panel::Shortcuts));
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.account.menu(ui, palette);
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let open = self.editor.has_document();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icons::button(ui, Icon::Open, t::OPEN, false).clicked() {
                self.requests.open_file = true;
            }
            separator(ui);
            ui.add_enabled_ui(self.editor.can_undo(), |ui| {
                if icons::button(ui, Icon::Undo, t::UNDO, false).clicked() {
                    self.editor.apply(Command::Undo);
                }
            });
            ui.add_enabled_ui(self.editor.can_redo(), |ui| {
                if icons::button(ui, Icon::Redo, t::REDO, false).clicked() {
                    self.editor.apply(Command::Redo);
                }
            });
            separator(ui);
            ui.add_enabled_ui(open, |ui| {
                if icons::button(ui, Icon::ZoomOut, t::ZOOM_OUT, false).clicked() {
                    self.editor.apply(Command::ZoomBy {
                        factor: 1.0 / ZOOM_STEP,
                        anchor: None,
                    });
                }
                let percent = format!("{:.0}%", self.editor.viewport.zoom * 100.0);
                let zoom_menu = egui::Button::new(percent).min_size(egui::vec2(52.0, 24.0));
                egui::containers::menu::MenuButton::from_button(zoom_menu).ui(ui, |ui| {
                    for percent in [25.0, 50.0, 75.0, 100.0, 150.0, 200.0, 400.0, 800.0] {
                        if ui.button(format!("{percent:.0}%")).clicked() {
                            self.editor.apply(Command::SetZoom(percent / 100.0));
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button(t::ZOOM_FIT).clicked() {
                        self.editor.apply(Command::Fit);
                        ui.close();
                    }
                    if ui.button(t::ZOOM_FIT_PAGE).clicked() {
                        self.editor.apply(Command::FitPage);
                        ui.close();
                    }
                    let any = !self.editor.selection().is_empty();
                    if ui
                        .add_enabled(any, egui::Button::new(t::ZOOM_SELECTION))
                        .clicked()
                    {
                        self.editor.apply(Command::ZoomToSelection);
                        ui.close();
                    }
                });
                if icons::button(ui, Icon::ZoomIn, t::ZOOM_IN, false).clicked() {
                    self.editor.apply(Command::ZoomBy {
                        factor: ZOOM_STEP,
                        anchor: None,
                    });
                }
                if icons::button(ui, Icon::Fit, t::ZOOM_FIT, false).clicked() {
                    self.editor.apply(Command::Fit);
                }
            });
            separator(ui);
            if icons::button(ui, Icon::Grid, t::GRID, self.editor.grid).clicked() {
                self.editor.apply(Command::ToggleGrid);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dark = palette.dark;
                if icons::button(ui, Icon::Theme, t::THEME, false).clicked() {
                    self.editor.apply(Command::SetTheme(if dark {
                        ThemeChoice::Light
                    } else {
                        ThemeChoice::Dark
                    }));
                }
                separator(ui);
                let (shapes, format, notes) = (
                    self.editor.show_shapes,
                    self.editor.show_format,
                    self.editor.show_notes,
                );
                if icons::button(ui, Icon::PanelRight, t::PANEL_FORMAT, format).clicked() {
                    self.editor.apply(Command::TogglePanel(Panel::Format));
                }
                if icons::button(ui, Icon::Notes, t::PANEL_NOTES, notes).clicked() {
                    self.editor.apply(Command::TogglePanel(Panel::Notes));
                }
                if icons::button(ui, Icon::PanelLeft, t::PANEL_SHAPES, shapes).clicked() {
                    self.editor.apply(Command::TogglePanel(Panel::Shapes));
                }
            });
        });
    }

    fn page_tabs(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let names = self.editor.page_names();
        let current = self.editor.page_index();
        egui::ScrollArea::horizontal()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if names.is_empty() {
                        ui.label(egui::RichText::new(t::PAGE).color(palette.text_dim));
                    }
                    for (index, name) in names.iter().enumerate() {
                        let selected = index == current;
                        let text = if selected {
                            egui::RichText::new(name).font(theme::bold(13.0))
                        } else {
                            egui::RichText::new(name)
                        };
                        let tab = egui::Button::new(text)
                            .selected(selected)
                            .min_size(egui::vec2(56.0, 24.0));
                        if ui.add(tab).clicked() {
                            self.editor.apply(Command::SetPage(index));
                        }
                    }
                });
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let stats = self.canvas.stats;
        let notes = self.editor.view().map_or(0, |v| v.scene.notes.len());
        ui.horizontal(|ui| {
            let dim = |text: String| egui::RichText::new(text).color(palette.text_dim).small();
            match self.editor.document_name() {
                Some(name) => ui.label(egui::RichText::new(name).small()),
                None => ui.label(dim(t::EMPTY_TITLE.to_owned())),
            };
            if let Some(origin) = self.account.origin_label() {
                ui.label(dim(origin));
            }
            if self.editor.has_document() {
                // The dirty marker: unsaved changes exist. A live document shows
                // its connection instead ("Saved" comes from acknowledgements).
                if self.live.is_live() {
                    self.live.status_ui(ui, palette, crate::now_ms());
                } else if self.editor.is_dirty() {
                    ui.label(egui::RichText::new(t::MODIFIED).color(palette.warn).small());
                }
                if let Some(angle) = self.editor.gesture().and_then(|g| g.angle) {
                    ui.label(dim(format!("{}\u{b0}", number(angle))));
                }
                let count = self.editor.selection().len();
                if count > 0 {
                    ui.label(dim(format!("{count} selected")));
                }
                if notes > 0 {
                    let label = egui::RichText::new(format!("{notes} rendering notes"))
                        .color(palette.warn)
                        .small();
                    if ui
                        .add(egui::Button::new(label).frame(false))
                        .on_hover_text(t::PANEL_NOTES)
                        .clicked()
                    {
                        self.editor.apply(Command::TogglePanel(Panel::Notes));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{:.0}%", self.editor.viewport.zoom * 100.0))
                        .small(),
                );
                if self.live.is_live() {
                    self.live.participants_ui(ui, palette);
                }
                if stats.update.missing > 0 {
                    ui.label(dim(t::RASTERISING.to_owned()));
                }
                if !self.backend.is_empty() {
                    ui.label(dim(self.backend.clone()));
                }
            });
        });
    }

    // ---- panels ------------------------------------------------------------

    fn shapes_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(t::PANEL_SHAPES).font(theme::bold(13.0)));
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(t::SEARCH_SHAPES)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        // The one thing to insert so far: a live Mermaid block.
        let wanted = self.search.trim().to_lowercase();
        if t::MERMAID_DIAGRAM.to_lowercase().contains(&wanted) {
            let editable = self.editor.has_document() && !self.editor.is_read_only();
            let entry = ui.add_enabled(
                editable,
                egui::Button::new(t::MERMAID_DIAGRAM)
                    .min_size(egui::vec2(ui.available_width(), 28.0)),
            );
            self.targets
                .push((format!("shape:{}", t::MERMAID_DIAGRAM), entry.rect));
            if entry.clicked() {
                self.editor.apply(Command::InsertMermaid);
            }
            ui.add_space(8.0);
            if !wanted.is_empty() {
                return;
            }
        }
        // There are no libraries yet, so a search can match nothing else.
        if self.search.trim().is_empty() {
            ui.label(egui::RichText::new(t::SHAPES_EMPTY).color(palette.text_dim));
            ui.label(
                egui::RichText::new(t::SHAPES_EMPTY_DETAIL)
                    .color(palette.text_dim)
                    .small(),
            );
        } else {
            ui.label(
                egui::RichText::new(format!(
                    "{} \u{201c}{}\u{201d}",
                    t::SHAPES_NO_MATCH,
                    self.search.trim()
                ))
                .color(palette.text_dim),
            );
        }
    }

    fn format_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.add_space(4.0);
        let selected: Vec<Element> = self
            .editor
            .selected_elements()
            .into_iter()
            .cloned()
            .collect();
        if selected.is_empty() {
            ui.label(egui::RichText::new(t::TAB_DIAGRAM).font(theme::bold(13.0)));
            ui.separator();
            self.diagram_settings(ui, palette);
            return;
        }
        ui.horizontal(|ui| {
            for (tab, label) in [
                (FormatTab::Style, t::TAB_STYLE),
                (FormatTab::Text, t::TAB_TEXT),
                (FormatTab::Arrange, t::TAB_ARRANGE),
            ] {
                if ui
                    .add(egui::Button::new(label).selected(self.format_tab == tab))
                    .clicked()
                {
                    self.format_tab = tab;
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if selected.len() > 1 {
                    let shapes = selected
                        .iter()
                        .filter(|e| e.kind == ElementKind::Shape)
                        .count();
                    ui.label(format!(
                        "{} elements: {} shapes, {} edges",
                        selected.len(),
                        shapes,
                        selected.len() - shapes
                    ));
                    ui.separator();
                }
                for element in selected.iter().take(8) {
                    match self.format_tab {
                        FormatTab::Style => style_tab(ui, element, palette),
                        FormatTab::Text => text_tab(ui, element, palette),
                        FormatTab::Arrange => arrange_tab(ui, element, palette),
                    }
                    if selected.len() > 1 {
                        ui.separator();
                    }
                }
                if selected.len() > 8 {
                    ui.label(
                        egui::RichText::new(format!("and {} more", selected.len() - 8))
                            .color(palette.text_dim),
                    );
                }
            });
    }

    fn diagram_settings(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let Some(page) = self.editor.page() else {
            ui.label(egui::RichText::new(t::EMPTY_TITLE).color(palette.text_dim));
            return;
        };
        let settings = page.settings.clone();
        let name = page.name.clone();
        let layers = page.layers().len();
        let (shapes, edges) = page
            .elements()
            .iter()
            .fold((0, 0), |(s, e), el| match el.kind {
                ElementKind::Shape => (s + 1, e),
                ElementKind::Edge => (s, e + 1),
                ElementKind::Structural => (s, e),
            });
        let bounds = self.editor.view().map(|v| v.scene.bounds);
        let file = self.editor.document_name().unwrap_or_default().to_owned();
        egui::Grid::new("diagram").num_columns(2).show(ui, |ui| {
            let mut row = |key: &str, value: String| {
                ui.label(egui::RichText::new(key).color(palette.text_dim));
                ui.label(value);
                ui.end_row();
            };
            row(t::FILE, file);
            row(t::PAGE, name);
            row(
                t::PAGE_SIZE,
                match (settings.page_width, settings.page_height) {
                    (Some(w), Some(h)) => format!("{} \u{d7} {}", number(w), number(h)),
                    _ => t::NONE.to_owned(),
                },
            );
            row(
                t::BACKGROUND,
                settings.background.unwrap_or_else(|| t::NONE.to_owned()),
            );
            if let Some(b) = bounds {
                row(
                    t::DRAWING_SIZE,
                    format!("{} \u{d7} {}", number(b.width), number(b.height)),
                );
            }
            row(t::ELEMENTS, format!("{shapes} shapes, {edges} edges"));
            row(t::LAYERS, layers.to_string());
        });
        ui.add_space(6.0);
        let mut grid = self.editor.grid;
        if ui.checkbox(&mut grid, t::GRID).changed() {
            self.editor.apply(Command::ToggleGrid);
        }
    }

    fn notes_panel(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let notes: Vec<(String, String)> = self.editor.view().map_or_else(Vec::new, |v| {
            v.scene
                .notes
                .iter()
                .map(|n| (n.element.clone(), n.message.clone()))
                .collect()
        });
        let warnings = self.editor.import_warnings();
        let exported = self.editor.export_notes().map(<[String]>::to_vec);
        ui.add_space(2.0);
        ui.label(egui::RichText::new(t::PANEL_NOTES).font(theme::bold(13.0)));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // The last Excalidraw export of this document: that it is not
                // lossless, then what it left out or approximated.
                if let Some(exported) = &exported {
                    ui.label(egui::RichText::new(t::EXCALIDRAW_EXPORTED).color(palette.text_dim));
                    ui.label(t::EXCALIDRAW_NOT_LOSSLESS);
                    if !exported.is_empty() {
                        ui.label(
                            egui::RichText::new(t::EXCALIDRAW_EXPORT_NOTES).color(palette.text_dim),
                        );
                    }
                    for note in exported {
                        ui.label(note);
                    }
                    ui.separator();
                }
                if notes.is_empty() && warnings.is_empty() {
                    ui.label(egui::RichText::new(t::NOTES_NONE).color(palette.text_dim));
                    return;
                }
                if !warnings.is_empty() {
                    ui.label(egui::RichText::new(t::IMPORT_WARNINGS).color(palette.text_dim));
                    for warning in &warnings {
                        ui.label(warning);
                    }
                }
                if !notes.is_empty() {
                    ui.label(egui::RichText::new(t::NOTES_INTRO).color(palette.text_dim));
                }
                for (element, message) in &notes {
                    let selected = self.editor.is_selected(element);
                    let line = format!("{element}  {message}");
                    if ui
                        .add(egui::Button::new(line).selected(selected).frame(selected))
                        .clicked()
                    {
                        self.editor
                            .apply(Command::SelectElements(vec![element.clone()]));
                    }
                }
            });
    }

    fn error_banner(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let Some(error) = self.editor.error().map(str::to_owned) else {
            return;
        };
        let area = ui.max_rect();
        egui::Area::new(ui.scope_id().with("error"))
            .fixed_pos(area.left_top() + egui::vec2(12.0, 12.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .stroke(egui::Stroke::new(1.0, palette.warn))
                    .show(ui, |ui| {
                        ui.set_max_width((area.width() - 48.0).max(120.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(error).color(palette.warn));
                            if ui.button(t::DISMISS).clicked() {
                                self.editor.apply(Command::DismissError);
                            }
                        });
                    });
            });
    }

    fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.editor.show_shortcuts {
            return;
        }
        let mut open = true;
        egui::Window::new(t::SHORTCUTS)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts").num_columns(2).show(ui, |ui| {
                    for binding in &self.bindings {
                        ui.label(binding.label);
                        ui.label(
                            egui::RichText::new(ctx.format_shortcut(&binding.shortcut)).monospace(),
                        );
                        ui.end_row();
                    }
                    for (what, how) in [
                        ("Pan", "Space + drag, middle drag, scroll"),
                        ("Zoom", "Ctrl/Cmd + scroll, pinch"),
                        ("Add to selection", "Shift + click"),
                        ("Rubber band", "Drag on the canvas"),
                        ("Move", "Drag an element"),
                        ("Resize", "Drag a handle of the selected shape"),
                        ("Rotate", "Drag the round handle at the top right"),
                        ("Without snapping", "Alt while dragging"),
                        ("Along one axis / keep proportions", "Shift while dragging"),
                        ("Resize around the centre", "Ctrl/Cmd while resizing"),
                        ("Cancel a drag", "Escape"),
                    ] {
                        ui.label(what);
                        ui.label(how);
                        ui.end_row();
                    }
                });
            });
        if !open {
            self.editor.apply(Command::TogglePanel(Panel::Shortcuts));
        }
    }

    // ---- measurement -------------------------------------------------------

    /// Starts a scripted camera move: `pan` (a circle at the current zoom), `zoom`
    /// (continuous zooming in and out) or `steps` (jumps between zoom levels, each
    /// held until the picture is sharp).
    pub fn start_bench(&mut self, kind: &str) {
        let frames = if kind == "steps" { u32::MAX } else { 360 };
        if kind == "drag" {
            self.bench_drag_start = self.begin_bench_drag();
            if self.bench_drag_start.is_none() {
                self.bench_result =
                    Some("{\"kind\":\"drag\",\"error\":\"nothing to drag\"}".into());
                return;
            }
        }
        self.bench_result = None;
        self.bench = Some(Bench {
            kind: kind.to_owned(),
            frame: 0,
            frames,
            last_ms: crate::now_ms(),
            intervals: Vec::new(),
            raster: Vec::new(),
            base_zoom: self.editor.viewport.zoom,
            step_started: crate::now_ms(),
            step_times: Vec::new(),
            overlay: Vec::new(),
        });
    }

    /// Grabs the shape nearest the middle of the canvas for the drag measurement.
    fn begin_bench_drag(&mut self) -> Option<diagrove_geom::Point> {
        let view = self.editor.view()?;
        let (w, h) = self.editor.canvas_size();
        let centre = self.editor.viewport.to_page(w / 2.0, h / 2.0);
        let page = self.editor.page()?;
        let id = page
            .elements()
            .iter()
            .filter(|e| e.kind == ElementKind::Shape)
            .filter_map(|e| Some((view.hit.outline(&e.id)?.frame?.0, &e.id)))
            .filter(|(r, _)| r.width > 0.0 && r.height > 0.0)
            .min_by(|a, b| {
                a.0.center()
                    .distance(centre)
                    .total_cmp(&b.0.center().distance(centre))
            })
            .map(|(_, id)| id.clone())?;
        let start = view.hit.outline(&id)?.frame?.0.center();
        drop(view);
        self.editor.apply(Command::SelectElements(vec![id]));
        let tolerance = 4.0 / self.editor.viewport.zoom;
        self.editor.apply(Command::Press {
            point: start,
            tolerance,
            reach: 0.0,
            add: false,
        });
        self.editor.gesture().is_some().then_some(start)
    }

    fn drive_bench(&mut self, ctx: &egui::Context) {
        let Some(bench) = self.bench.as_mut() else {
            return;
        };
        let now = crate::now_ms();
        if bench.frame > 0 {
            bench.intervals.push(now - bench.last_ms);
            bench.raster.push(self.canvas.stats.update.raster_ms);
        }
        bench.last_ms = now;
        bench.frame += 1;
        let phase = f64::from(bench.frame) / 120.0 * std::f64::consts::TAU;
        let mut done = bench.frame > bench.frames;
        match bench.kind.as_str() {
            "pan" => self.editor.apply(Command::PanBy {
                dx: 14.0 * phase.cos(),
                dy: 14.0 * phase.sin(),
            }),
            "zoom" => {
                let target = bench.base_zoom * (0.7 * phase.sin()).exp();
                self.editor.apply(Command::SetZoom(target));
            }
            "drag" => {
                // A circle of 120 page units around the start, a new position
                // every frame; released at the end so the edit is applied.
                if let Some(start) = self.bench_drag_start {
                    if done {
                        self.editor.apply(Command::EndGesture);
                    } else {
                        let point = diagrove_geom::Point::new(
                            start.x + 120.0 * phase.sin(),
                            start.y + 120.0 * (1.0 - phase.cos()),
                        );
                        self.editor.apply(Command::DragTo {
                            point,
                            mods: crate::edit::Mods::default(),
                        });
                    }
                }
                bench.overlay.push(self.canvas.stats.overlay_ms);
            }
            _ => {
                const STEPS: [f64; 8] = [1.0, 0.5, 2.0, 0.25, 4.0, 0.1, 8.0, 1.0];
                let sharp = self.canvas.stats.update.missing == 0 && bench.frame > 2;
                let index = bench.step_times.len();
                if bench.frame == 1 {
                    self.editor.apply(Command::SetZoom(STEPS[0]));
                    bench.step_started = now;
                } else if sharp && now - bench.step_started > 200.0 {
                    bench.step_times.push(now - bench.step_started);
                    match STEPS.get(index + 1) {
                        Some(&zoom) => {
                            self.editor.apply(Command::SetZoom(zoom));
                            bench.step_started = now;
                        }
                        None => done = true,
                    }
                }
            }
        }
        ctx.request_repaint();
        if done {
            if let Some(bench) = self.bench.take() {
                self.bench_result = Some(bench.report());
            }
        }
    }
}

impl Bench {
    fn report(&self) -> String {
        let mut sorted = self.intervals.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| {
            sorted
                .get(((sorted.len() as f64 - 1.0) * q).round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let mean = sorted.iter().sum::<f64>() / sorted.len().max(1) as f64;
        let over = sorted.iter().filter(|v| **v > 20.0).count();
        let raster_max = self.raster.iter().copied().fold(0.0, f64::max);
        let steps: Vec<String> = self.step_times.iter().map(|v| format!("{v:.0}")).collect();
        let overlay_max = self.overlay.iter().copied().fold(0.0, f64::max);
        let overlay_mean = self.overlay.iter().sum::<f64>() / self.overlay.len().max(1) as f64;
        format!(
            "{{\"kind\":\"{}\",\"frames\":{},\"mean_ms\":{:.2},\"median_ms\":{:.2},\"p95_ms\":{:.2},\"p99_ms\":{:.2},\"max_ms\":{:.2},\"fps\":{:.1},\"frames_over_20ms\":{},\"raster_max_ms\":{:.1},\"step_ms\":[{}],\"overlay_mean_ms\":{:.2},\"overlay_max_ms\":{:.2}}}",
            self.kind,
            sorted.len(),
            mean,
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0),
            if mean > 0.0 { 1000.0 / mean } else { 0.0 },
            over,
            raster_max,
            steps.join(","),
            overlay_mean,
            overlay_max
        )
    }
}

/// Commands with which the person moves the view, which end follow mode.
fn moves_view(command: &Command) -> bool {
    matches!(
        command,
        Command::PanBy { .. }
            | Command::ZoomBy { .. }
            | Command::SetZoom(_)
            | Command::Fit
            | Command::FitPage
            | Command::ZoomToSelection
            | Command::ResetView
            | Command::SetPage(_)
            | Command::NextPage
            | Command::PreviousPage
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn log_error(message: &str) {
    eprintln!("{message}");
}

fn bar_frame(fill: egui::Color32, x: i8, y: i8) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(x, y))
}

fn separator(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.add(egui::Separator::default().vertical().spacing(2.0));
    ui.add_space(4.0);
}

/// A number as the format panel shows it: at most two decimals, no trailing zeros.
fn number(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

fn heading(ui: &mut egui::Ui, element: &Element) {
    let kind = match element.kind {
        ElementKind::Shape => "Shape",
        ElementKind::Edge => "Edge",
        ElementKind::Structural => "Layer",
    };
    ui.label(egui::RichText::new(format!("{kind} {}", element.id)).font(theme::bold(13.0)));
}

fn key_values<'a>(
    ui: &mut egui::Ui,
    id: (&str, &str),
    rows: impl Iterator<Item = (&'a str, String)>,
    palette: &Palette,
) {
    egui::Grid::new(id)
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            for (key, value) in rows {
                ui.label(egui::RichText::new(key).color(palette.text_dim));
                ui.horizontal(|ui| {
                    if let Some(c) = diagrove_style::Color::parse(&value) {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect(
                            rect,
                            2.0,
                            egui::Color32::from_rgb(c.r, c.g, c.b),
                            egui::Stroke::new(1.0, palette.border),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.label(value);
                });
                ui.end_row();
            }
        });
}

/// Style keys that belong to the text tab.
const TEXT_KEYS: &[&str] = &[
    "html",
    "whiteSpace",
    "fontSize",
    "fontFamily",
    "fontColor",
    "fontStyle",
    "align",
    "verticalAlign",
    "labelPosition",
    "verticalLabelPosition",
    "labelBackgroundColor",
    "labelBorderColor",
    "spacing",
    "spacingTop",
    "spacingLeft",
    "spacingBottom",
    "spacingRight",
    "overflow",
    "horizontal",
    "textOpacity",
];

fn style_tab(ui: &mut egui::Ui, element: &Element, palette: &Palette) {
    heading(ui, element);
    let tokens: Vec<&str> = element.style.tokens().collect();
    if !tokens.is_empty() {
        ui.label(tokens.join(", "));
    }
    ui.label(
        egui::RichText::new(t::STYLE_KEYS)
            .color(palette.text_dim)
            .small(),
    );
    let rows: Vec<(&str, String)> = element
        .style
        .pairs()
        .filter(|(k, _)| !TEXT_KEYS.contains(k))
        .map(|(k, v)| (k, v.to_owned()))
        .collect();
    if rows.is_empty() && tokens.is_empty() {
        ui.label(egui::RichText::new(t::NO_STYLE).color(palette.text_dim));
    }
    key_values(ui, (&element.id, "style"), rows.into_iter(), palette);
    if !element.metadata.is_empty() {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(t::PROPERTIES)
                .color(palette.text_dim)
                .small(),
        );
        key_values(
            ui,
            (&element.id, "meta"),
            element
                .metadata
                .iter()
                .map(|(k, v)| (k.as_str(), v.clone())),
            palette,
        );
    }
}

fn text_tab(ui: &mut egui::Ui, element: &Element, palette: &Palette) {
    heading(ui, element);
    let html = element.style.flag("html", false);
    ui.label(
        egui::RichText::new(if html { t::HTML_LABEL } else { t::PLAIN_LABEL })
            .color(palette.text_dim)
            .small(),
    );
    if element.label.is_empty() {
        ui.label(egui::RichText::new(t::NO_LABEL).color(palette.text_dim));
    } else {
        // The source of the label, as stored; long labels are cut for display.
        let mut shown: String = element.label.chars().take(600).collect();
        if shown.len() < element.label.len() {
            shown.push('\u{2026}');
        }
        egui::Frame::NONE
            .fill(ui.visuals().extreme_bg_color)
            .stroke(egui::Stroke::new(1.0, palette.border))
            .corner_radius(4)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(shown).monospace()).wrap());
            });
    }
    let rows: Vec<(&str, String)> = element
        .style
        .pairs()
        .filter(|(k, _)| TEXT_KEYS.contains(k))
        .map(|(k, v)| (k, v.to_owned()))
        .collect();
    key_values(ui, (&element.id, "text"), rows.into_iter(), palette);
}

fn arrange_tab(ui: &mut egui::Ui, element: &Element, palette: &Palette) {
    heading(ui, element);
    ui.label(
        egui::RichText::new(t::GEOMETRY)
            .color(palette.text_dim)
            .small(),
    );
    let mut rows: Vec<(&str, String)> = Vec::new();
    if let Some(g) = &element.geometry {
        if element.kind == ElementKind::Shape {
            rows.push(("x", number(g.x)));
            rows.push(("y", number(g.y)));
            rows.push(("width", number(g.width)));
            rows.push(("height", number(g.height)));
            if g.relative {
                rows.push(("relative", "yes".to_owned()));
            }
            rows.push(("rotation", number(element.style.f64_or("rotation", 0.0))));
            for key in ["flipH", "flipV"] {
                if element.style.flag(key, false) {
                    rows.push((key, "yes".to_owned()));
                }
            }
        } else {
            let point = |p: diagrove_geom::Point| format!("{}, {}", number(p.x), number(p.y));
            if let Some(p) = g.source_point {
                rows.push(("from point", point(p)));
            }
            if let Some(p) = g.target_point {
                rows.push(("to point", point(p)));
            }
            rows.push(("waypoints", g.points.len().to_string()));
        }
    }
    if let Some(source) = &element.source {
        rows.push(("from", source.clone()));
    }
    if let Some(target) = &element.target {
        rows.push(("to", target.clone()));
    }
    if let Some(parent) = &element.parent {
        rows.push(("parent", parent.clone()));
    }
    if element.collapsed {
        rows.push(("collapsed", "yes".to_owned()));
    }
    key_values(ui, (&element.id, "arrange"), rows.into_iter(), palette);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pages; the second has a group, three nodes and two edges.
    const TWO_PAGES: &str = "<mxfile>\
        <diagram id=\"p1\" name=\"First\"><mxGraphModel><root>\
        <mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
        <mxCell id=\"a\" value=\"Alone\" style=\"rounded=1;\" vertex=\"1\" parent=\"1\">\
        <mxGeometry x=\"20\" y=\"20\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>\
        </root></mxGraphModel></diagram>\
        <diagram id=\"p2\" name=\"Second\"><mxGraphModel><root>\
        <mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
        <mxCell id=\"s\" value=\"Start\" vertex=\"1\" parent=\"1\">\
        <mxGeometry x=\"20\" y=\"20\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>\
        <mxCell id=\"g\" value=\"Checks\" style=\"swimlane;\" vertex=\"1\" parent=\"1\">\
        <mxGeometry x=\"160\" y=\"20\" width=\"240\" height=\"160\" as=\"geometry\"/></mxCell>\
        <mxCell id=\"v\" value=\"Valid?\" style=\"rhombus;\" vertex=\"1\" parent=\"g\">\
        <mxGeometry x=\"20\" y=\"40\" width=\"80\" height=\"80\" as=\"geometry\"/></mxCell>\
        <mxCell id=\"d\" value=\"Done\" style=\"ellipse;\" vertex=\"1\" parent=\"g\">\
        <mxGeometry x=\"140\" y=\"60\" width=\"60\" height=\"40\" as=\"geometry\"/></mxCell>\
        <mxCell id=\"e1\" edge=\"1\" parent=\"1\" source=\"s\" target=\"v\">\
        <mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
        <mxCell id=\"e2\" value=\"yes\" style=\"dashed=1;\" edge=\"1\" parent=\"g\" source=\"v\" target=\"d\">\
        <mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
        </root></mxGraphModel></diagram></mxfile>";

    fn opened(name: &str) -> Shell {
        let mut shell = Shell::new();
        shell.editor.set_canvas_size(800.0, 600.0);
        shell.open_local(name.to_owned(), TWO_PAGES.as_bytes().to_vec());
        assert!(shell.editor.error().is_none(), "{:?}", shell.editor.error());
        shell
    }

    /// The download asked for, as text.
    fn asked(shell: &mut Shell) -> Option<(String, String, String)> {
        let (name, mime, bytes) = shell.requests.download.take()?;
        Some((name, mime, String::from_utf8(bytes).unwrap()))
    }

    fn expected(shell: &Shell, page: usize) -> String {
        let text = shell.editor.export().unwrap();
        let document = diagrove_compat_drawio::import(text.as_bytes())
            .unwrap()
            .document;
        diagrove_mermaid::export::flowchart(&document.pages[page]).source
    }

    #[test]
    fn the_mermaid_export_is_offered_whenever_a_document_is_open() {
        let mut shell = Shell::new();
        assert!(!shell.can_export_mermaid());
        shell.perform(Action::ExportMermaid);
        assert!(shell.requests.download.is_none() && shell.requests.save.is_none());

        let mut shell = opened("two.drawio");
        assert!(shell.can_export_mermaid());
        // Whatever is selected, and in a document that cannot be edited.
        shell.editor.apply(Command::SelectAll);
        assert!(shell.can_export_mermaid());
        shell.editor.apply(Command::SelectNone);
        shell.editor.apply(Command::SetReadOnly(true));
        assert!(shell.can_export_mermaid());
        shell.perform(Action::ExportMermaid);
        assert!(asked(&mut shell).is_some());
    }

    #[test]
    fn the_excalidraw_export_is_offered_whenever_a_document_is_open() {
        let mut shell = Shell::new();
        assert!(!shell.can_export_excalidraw());
        assert!(shell.excalidraw_export().is_none());
        shell.perform(Action::ExportExcalidraw);
        assert!(shell.requests.download.is_none() && shell.requests.save.is_none());
        assert!(shell.editor.export_notes().is_none() && !shell.editor.show_notes);

        let mut shell = opened("two.drawio");
        assert!(shell.can_export_excalidraw());
        shell.editor.apply(Command::SelectAll);
        assert!(shell.can_export_excalidraw());
        shell.editor.apply(Command::SelectNone);
        shell.editor.apply(Command::SetReadOnly(true));
        assert!(shell.can_export_excalidraw());
        shell.perform(Action::ExportExcalidraw);
        assert!(asked(&mut shell).is_some());
    }

    #[test]
    fn the_excalidraw_export_is_named_after_the_document() {
        for (document, file) in [
            ("two.drawio", "two.excalidraw"),
            ("two", "two.excalidraw"),
            ("two.xml", "two.xml.excalidraw"),
        ] {
            let mut shell = opened(document);
            shell.perform(Action::ExportExcalidraw);
            let (name, mime, _) = asked(&mut shell).unwrap();
            assert_eq!((name.as_str(), mime.as_str()), (file, "application/json"));
        }
    }

    #[test]
    fn the_excalidraw_export_is_the_scene_of_the_page_shown() {
        let mut shell = opened("two.drawio");
        for page in [0, 1, 0] {
            shell.editor.apply(Command::SetPage(page));
            shell.perform(Action::ExportExcalidraw);
            let (_, _, text) = asked(&mut shell).unwrap();
            let own = diagrove_excalidraw::export(shell.editor.page().unwrap());
            assert_eq!(text, own.scene);
            assert_eq!(shell.excalidraw_export().unwrap().1, own);
            // The scene's shape, whatever is in it.
            let scene: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(scene["type"], "excalidraw");
            assert!(scene["elements"].is_array());
            // The export reads back as a scene.
            assert_eq!(
                crate::excalidraw::reader(text.as_bytes()),
                crate::excalidraw::Reader::Excalidraw
            );
        }
    }

    #[test]
    fn the_excalidraw_export_shows_its_notes_and_changes_nothing_in_the_document() {
        let mut shell = opened("two.drawio");
        shell.editor.apply(Command::SetPage(1));
        shell
            .editor
            .apply(Command::SelectElements(vec!["s".to_owned()]));
        let facts = |shell: &Shell| {
            (
                shell.editor.export(),
                shell.editor.is_dirty(),
                shell.editor.can_undo(),
                shell.editor.can_redo(),
                shell.editor.save_position(),
                shell.editor.page_index(),
                shell.editor.selection().to_vec(),
                shell.last_saved.clone(),
                shell.editor.import_warnings(),
            )
        };
        let before = facts(&shell);
        assert!(shell.editor.export_notes().is_none() && !shell.editor.show_notes);
        // Looking at what the export would give shows nothing.
        let (_, own) = shell.excalidraw_export().unwrap();
        assert!(shell.editor.export_notes().is_none() && !shell.editor.show_notes);

        shell.perform(Action::ExportExcalidraw);
        assert!(asked(&mut shell).is_some() && shell.requests.save.is_none());
        assert_eq!(facts(&shell), before);
        // The Notes panel opens with the export's notes, also when there are none.
        assert!(shell.editor.show_notes);
        assert_eq!(shell.editor.export_notes(), Some(own.notes.as_slice()));

        // With an unsaved edit: still unsaved, the same undo step.
        shell.editor.apply(Command::Nudge {
            dx: 10.0,
            dy: 0.0,
            now_ms: 0.0,
        });
        let before = facts(&shell);
        assert!(before.1 && before.2);
        shell.perform(Action::ExportExcalidraw);
        assert!(asked(&mut shell).is_some() && shell.requests.save.is_none());
        assert_eq!(facts(&shell), before);

        // Another document starts without an export.
        shell.open_local("other.drawio".to_owned(), TWO_PAGES.as_bytes().to_vec());
        assert!(shell.editor.export_notes().is_none());
    }

    #[test]
    fn the_notes_of_an_export_replace_those_of_the_one_before() {
        let mut shell = opened("two.drawio");
        shell.editor.set_export_notes(vec!["a note".to_owned()]);
        assert_eq!(shell.editor.export_notes().unwrap(), ["a note"]);
        shell.perform(Action::ExportExcalidraw);
        let own = diagrove_excalidraw::export(shell.editor.page().unwrap());
        assert_eq!(shell.editor.export_notes(), Some(own.notes.as_slice()));
        // Without a document there is nothing to keep them for.
        let mut shell = Shell::new();
        shell.editor.set_export_notes(vec!["a note".to_owned()]);
        assert!(shell.editor.export_notes().is_none());
    }

    #[test]
    fn a_scene_that_was_opened_exports_under_its_own_name() {
        let scene = r#"{"type":"excalidraw","version":2,"elements":[
            {"id":"box","type":"rectangle","x":10,"y":10,"width":80,"height":40}],
            "appState":{},"files":{}}"#;
        let mut shell = Shell::new();
        shell.editor.set_canvas_size(800.0, 600.0);
        shell.open_local("sketch.excalidraw".to_owned(), scene.as_bytes().to_vec());
        if shell.editor.document_name().is_none() {
            // The import is not built on this tree.
            return;
        }
        shell.perform(Action::ExportExcalidraw);
        let (name, _, text) = asked(&mut shell).unwrap();
        assert_eq!(name, "sketch.excalidraw");
        let scene: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(scene["type"], "excalidraw");
        assert!(scene["elements"].is_array());
    }

    #[test]
    fn the_mermaid_export_is_named_after_the_document() {
        for (document, file) in [
            ("two.drawio", "two.mmd"),
            ("two", "two.mmd"),
            ("two.xml", "two.xml.mmd"),
        ] {
            let mut shell = opened(document);
            shell.perform(Action::ExportMermaid);
            let (name, mime, _) = asked(&mut shell).unwrap();
            assert_eq!((name.as_str(), mime.as_str()), (file, "text/plain"));
        }
    }

    #[test]
    fn the_mermaid_export_is_the_page_shown() {
        let mut shell = opened("two.drawio");
        for page in [0, 1, 0] {
            shell.editor.apply(Command::SetPage(page));
            assert_eq!(shell.editor.page_index(), page);
            shell.perform(Action::ExportMermaid);
            let (_, _, text) = asked(&mut shell).unwrap();
            let own = diagrove_mermaid::export::flowchart(shell.editor.page().unwrap()).source;
            assert_eq!(text, own);
            // The same as for that page of the file Save would write.
            assert_eq!(text, expected(&shell, page));
            assert!(text.starts_with(diagrove_mermaid::export::HEADER));
            assert!(text.ends_with('\n'));
        }
    }

    #[test]
    fn the_mermaid_export_ignores_the_selection() {
        let mut shell = opened("two.drawio");
        shell.editor.apply(Command::SetPage(1));
        shell.perform(Action::ExportMermaid);
        let none = asked(&mut shell).unwrap();
        shell
            .editor
            .apply(Command::SelectElements(vec!["s".to_owned()]));
        assert_eq!(shell.editor.selection().len(), 1);
        shell.perform(Action::ExportMermaid);
        assert_eq!(asked(&mut shell).unwrap(), none);
        assert_eq!(shell.editor.selection().len(), 1);
        shell.editor.apply(Command::SelectAll);
        shell.perform(Action::ExportMermaid);
        assert_eq!(asked(&mut shell).unwrap(), none);
    }

    #[test]
    fn the_mermaid_export_changes_nothing_in_the_document() {
        let mut shell = opened("two.drawio");
        shell.editor.apply(Command::SetPage(1));
        let facts = |shell: &Shell| {
            (
                shell.editor.export(),
                shell.editor.is_dirty(),
                shell.editor.can_undo(),
                shell.editor.can_redo(),
                shell.editor.save_position(),
                shell.editor.page_index(),
                shell.editor.selection().to_vec(),
                shell.last_saved.clone(),
            )
        };

        // A document as it was opened: still saved, nothing to undo.
        let before = facts(&shell);
        assert!(!before.1 && !before.2 && before.7.is_none());
        shell.perform(Action::ExportMermaid);
        assert!(asked(&mut shell).is_some());
        assert!(shell.requests.save.is_none());
        assert_eq!(facts(&shell), before);

        // A document with an unsaved edit stays unsaved, with the same undo step.
        shell.editor.apply(Command::SelectAll);
        shell.editor.apply(Command::Nudge {
            dx: 10.0,
            dy: 0.0,
            now_ms: 0.0,
        });
        let before = facts(&shell);
        assert!(before.1 && before.2);
        shell.perform(Action::ExportMermaid);
        let (_, _, text) = asked(&mut shell).unwrap();
        assert_eq!(text, expected(&shell, 1));
        assert!(shell.requests.save.is_none());
        assert_eq!(facts(&shell), before);
    }
}
