//! What co-editing draws (docs/specs/10-ui.md, "Co-editing"): the connection
//! status and participants in the status bar, others' cursors and selections over
//! the canvas, and the version history window.

use egui::{Color32, Stroke};

use super::protocol::Participant;
use super::{changes, Live, Status};
use crate::account::api::short_time;
use crate::editor::Editor;
use crate::theme::Palette;

fn colour(p: &Participant) -> Color32 {
    let [r, g, b] = p.rgb();
    Color32::from_rgb(r, g, b)
}

impl Live {
    /// The status words and the participants, for the status bar.
    pub fn status_ui(&mut self, ui: &mut egui::Ui, palette: &Palette, now: f64) {
        let Some(status) = self.status(now) else {
            return;
        };
        let (text, warn) = match status {
            Status::Connecting => ("Connecting".to_owned(), false),
            Status::Saved => ("Saved".to_owned(), false),
            Status::Saving(_) => ("Saving".to_owned(), false),
            Status::Reconnecting { unsaved, read_only } => {
                let mut text = "Reconnecting".to_owned();
                if unsaved > 0 {
                    text.push_str(&format!(". {}", changes(unsaved)));
                }
                if read_only {
                    text.push_str(" (read-only until reconnected)");
                }
                (text, true)
            }
            Status::Reloading => ("Reloading from the server".to_owned(), true),
            Status::Stopped => ("Not connected".to_owned(), true),
        };
        let colour = if warn { palette.warn } else { palette.text_dim };
        ui.label(egui::RichText::new(text).color(colour).small());
        if matches!(status, Status::Reconnecting { .. } | Status::Connecting) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Coloured badges of the other participants; a click follows one.
    pub fn participants_ui(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let mut clicked = None;
        for p in self.participants.iter().rev() {
            let size = egui::vec2(20.0, 16.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let fill = colour(p);
            let painter = ui.painter();
            if p.is_agent() {
                painter.rect_filled(rect.shrink(1.0), 2.0, fill);
            } else {
                painter.circle_filled(rect.center(), 7.5, fill);
            }
            if self.following.as_deref() == Some(p.session.as_str()) {
                painter.circle_stroke(rect.center(), 9.0, Stroke::new(1.5, palette.text));
            }
            let label = if p.is_agent() {
                "AI".to_owned()
            } else {
                p.initials()
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(8.5),
                Color32::WHITE,
            );
            let mut hover = format!("{} ({})", p.user.name, p.role);
            if p.is_agent() {
                let token = p.token.as_ref().map_or("", |t| t.name.as_str());
                hover.push_str(&format!(", agent: {token}"));
            }
            hover.push_str(if self.following.as_deref() == Some(p.session.as_str()) {
                ". Click to stop following."
            } else {
                ". Click to follow."
            });
            if response.on_hover_text(hover).clicked() {
                clicked = Some(p.session.clone());
            }
        }
        if let Some(session) = clicked {
            if self.following.as_deref() == Some(session.as_str()) {
                self.follow(None);
            } else {
                self.follow(Some(session));
            }
        }
    }

    /// Shows the followed participant's viewport when it moved.
    pub fn apply_follow(&mut self, editor: &mut Editor) {
        let Some(area) = self
            .followed()
            .and_then(|p| p.presence.as_ref())
            .and_then(|p| p.viewport.clone())
        else {
            return;
        };
        if self.followed_shown.as_ref() == Some(&area) {
            return;
        }
        editor.show_area(
            &area.page,
            diagrove_geom::Rect::new(area.x, area.y, area.width, area.height),
        );
        self.followed_shown = Some(area);
    }

    /// Others' cursors and selections on the page shown, over the canvas `rect`.
    pub fn draw_overlay(&self, painter: &egui::Painter, rect: egui::Rect, editor: &mut Editor) {
        let Some(page) = editor.current_page_key() else {
            return;
        };
        let viewport = editor.viewport;
        let to_screen = |x: f64, y: f64| {
            let (sx, sy) = viewport.to_screen(diagrove_geom::Point::new(x, y));
            rect.min + egui::vec2(sx as f32, sy as f32)
        };
        let view = editor.view();
        for p in &self.participants {
            let Some(presence) = &p.presence else {
                continue;
            };
            let c = colour(p);
            if let (Some(selection), Some(view)) = (&presence.selection, view.as_ref()) {
                if selection.page == page {
                    for id in selection.ids.iter().take(200) {
                        if let Some(outline) = view.hit.outline(id) {
                            let b = outline.bounds;
                            let r = egui::Rect::from_two_pos(
                                to_screen(b.x, b.y),
                                to_screen(b.x + b.width, b.y + b.height),
                            )
                            .expand(3.0);
                            painter.rect_stroke(
                                r,
                                2.0,
                                Stroke::new(2.0, c),
                                egui::StrokeKind::Outside,
                            );
                        }
                    }
                }
            }
            if let Some(cursor) = &presence.cursor {
                if cursor.page == page && cursor.x.is_finite() && cursor.y.is_finite() {
                    let at = to_screen(cursor.x, cursor.y);
                    if rect.contains(at) {
                        let arrow = vec![
                            at,
                            at + egui::vec2(0.0, 14.0),
                            at + egui::vec2(4.0, 10.5),
                            at + egui::vec2(9.5, 10.5),
                        ];
                        painter.add(egui::Shape::convex_polygon(
                            arrow,
                            c,
                            Stroke::new(1.0, Color32::WHITE),
                        ));
                        let name = if p.is_agent() {
                            format!("{} (agent)", p.user.name)
                        } else {
                            p.user.name.clone()
                        };
                        let galley = painter.layout_no_wrap(
                            name,
                            egui::FontId::proportional(11.0),
                            Color32::WHITE,
                        );
                        let tag = egui::Rect::from_min_size(
                            at + egui::vec2(10.0, 12.0),
                            galley.size() + egui::vec2(8.0, 4.0),
                        );
                        painter.rect_filled(tag, 3.0, c);
                        painter.galley(tag.min + egui::vec2(4.0, 2.0), galley, Color32::WHITE);
                    }
                }
            }
        }
    }

    /// The version history window.
    pub fn history_window(&mut self, ctx: &egui::Context, palette: &Palette) {
        if !self.history.open {
            return;
        }
        if !self.history_available() {
            self.history.open = false;
            return;
        }
        let mut open = true;
        egui::Window::new("Version history")
            .id(egui::Id::unique("live-history"))
            .open(&mut open)
            .collapsible(false)
            .default_width(640.0)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(egui::pos2(
                ctx.content_rect().center().x,
                ctx.content_rect().top() + 80.0,
            ))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name current version:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.history.name)
                            .desired_width(220.0)
                            .char_limit(200),
                    );
                    let name = self.history.name.clone();
                    if ui
                        .add_enabled(!name.trim().is_empty(), egui::Button::new("Name"))
                        .clicked()
                    {
                        self.name_version(&name);
                    }
                    if ui.button("Refresh").clicked() {
                        self.load_history(false);
                    }
                });
                ui.separator();
                if self.history.versions.is_empty() {
                    let words = if self.history.loading {
                        "Loading"
                    } else {
                        "No versions."
                    };
                    ui.label(egui::RichText::new(words).color(palette.text_dim));
                }
                let mut action = None;
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        egui::Grid::new("versions")
                            .num_columns(4)
                            .spacing(egui::vec2(10.0, 6.0))
                            .striped(true)
                            .show(ui, |ui| {
                                for v in &self.history.versions {
                                    ui.label(
                                        egui::RichText::new(v.version.to_string())
                                            .font(crate::theme::bold(13.0))
                                            .color(palette.text),
                                    );
                                    ui.vertical(|ui| {
                                        ui.set_min_width(240.0);
                                        match &self.history.rename {
                                            Some((n, _)) if *n == v.version => {}
                                            _ => {
                                                if let Some(name) = &v.name {
                                                    ui.label(
                                                        egui::RichText::new(name)
                                                            .font(crate::theme::bold(13.0))
                                                            .color(palette.text),
                                                    );
                                                }
                                            }
                                        }
                                        let authors: Vec<String> =
                                            v.authors.iter().map(|a| a.words()).collect();
                                        let mut line = v.kind_words();
                                        if !authors.is_empty() {
                                            line.push_str(&format!(", {}", authors.join(", ")));
                                        }
                                        ui.label(
                                            egui::RichText::new(line)
                                                .color(palette.text_dim)
                                                .small(),
                                        );
                                    });
                                    ui.label(
                                        egui::RichText::new(short_time(&v.created_at))
                                            .color(palette.text_dim)
                                            .small(),
                                    );
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Rename").clicked() {
                                            action = Some(HistoryAction::StartRename(
                                                v.version,
                                                v.name.clone().unwrap_or_default(),
                                            ));
                                        }
                                        if v.name.is_some()
                                            && ui.small_button("Remove name").clicked()
                                        {
                                            action = Some(HistoryAction::Unname(v.version));
                                        }
                                        if ui.small_button("Restore").clicked() {
                                            action = Some(HistoryAction::AskRestore(v.version));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                        if self.history.more
                            && !self.history.loading
                            && ui.button("Load older").clicked()
                        {
                            action = Some(HistoryAction::Older);
                        }
                    });
                if let Some((version, mut text)) = self.history.rename.clone() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(format!("Name of version {version}:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .desired_width(220.0)
                                .char_limit(200),
                        );
                        if ui.button("Save name").clicked() {
                            action = Some(HistoryAction::Rename(version, text.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            action = Some(HistoryAction::CancelRename);
                        }
                    });
                    if !matches!(
                        action,
                        Some(HistoryAction::CancelRename | HistoryAction::Rename(..))
                    ) {
                        self.history.rename = Some((version, text));
                    }
                }
                if let Some(version) = self.history.confirm_restore {
                    ui.separator();
                    ui.label(format!(
                        "Restore version {version}? Its content becomes a new version for \
                         everyone editing; no version is deleted."
                    ));
                    ui.horizontal(|ui| {
                        if ui.button("Restore").clicked() {
                            action = Some(HistoryAction::Restore(version));
                        }
                        if ui.button("Cancel").clicked() {
                            action = Some(HistoryAction::CancelRestore);
                        }
                    });
                }
                match action {
                    Some(HistoryAction::StartRename(v, name)) => {
                        self.history.rename = Some((v, name))
                    }
                    Some(HistoryAction::Rename(v, name)) => {
                        self.history.rename = None;
                        self.rename_version(v, Some(&name));
                    }
                    Some(HistoryAction::CancelRename) => self.history.rename = None,
                    Some(HistoryAction::Unname(v)) => self.rename_version(v, None),
                    Some(HistoryAction::AskRestore(v)) => self.history.confirm_restore = Some(v),
                    Some(HistoryAction::Restore(v)) => self.restore_version(v),
                    Some(HistoryAction::CancelRestore) => self.history.confirm_restore = None,
                    Some(HistoryAction::Older) => self.load_history(true),
                    None => {}
                }
            });
        if !open {
            self.history.open = false;
            self.history.rename = None;
            self.history.confirm_restore = None;
        }
    }
}

enum HistoryAction {
    StartRename(u64, String),
    Rename(u64, String),
    CancelRename,
    Unname(u64),
    AskRestore(u64),
    Restore(u64),
    CancelRestore,
    Older,
}
