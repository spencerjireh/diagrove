//! The source panel of a live Mermaid block (docs/specs/10-ui.md, "Mermaid blocks
//! (M5-5)"): a plain multi-line editor beside the canvas.
//!
//! The text shown is the block's label. The panel keeps a copy for the text
//! field; what the person types becomes one `Command::SpliceSource` per change, and
//! a label that changed otherwise (another person, undo) is copied back with the
//! caret moved as the text around it moved.

use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::{Key, Modifiers};

use crate::editor::{Command, Editor};
use crate::mermaid;
use crate::text as t;
use crate::theme::{self, Palette};

/// What the panel asks the shell for.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    /// Hand the source to the user as a file: `(name, text)`.
    pub save: Option<(String, String)>,
}

/// Where the panel's controls are, for the browser checks.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub editor: Option<egui::Rect>,
    pub close: Option<egui::Rect>,
    pub save: Option<egui::Rect>,
}

#[derive(Default)]
pub struct SourcePanel {
    /// The block the copy below is of.
    block: Option<String>,
    /// The text field's copy of the source.
    buffer: String,
    /// The text field takes the keyboard on the next frame.
    focus: bool,
    pub places: Places,
}

fn text_id() -> egui::Id {
    egui::Id::unique("mermaid-source-text")
}

/// The name "Save source" downloads under.
pub fn file_name(page: &str) -> String {
    format!("{page}.mmd")
}

impl SourcePanel {
    /// True while the source editor has the keyboard.
    pub fn has_keyboard(&self, ctx: &egui::Context) -> bool {
        self.block.is_some() && ctx.memory(|m| m.has_focus(text_id()))
    }

    /// Moves the caret and selection of the text field through `splice`: with the
    /// text around them for someone else's change, to the end of the change for
    /// the person's own undo or redo.
    fn move_caret(ctx: &egui::Context, splice: &mermaid::Splice, own: bool) {
        let Some(mut state) = egui::TextEdit::load_state(ctx, text_id()) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let moved = |c: CCursor| CCursor {
            index: CharIndex(mermaid::moved_caret(c.index.0, splice)),
            ..c
        };
        let range = if own {
            let end = splice.at + splice.insert.chars().count();
            CCursorRange::one(CCursor::new(CharIndex(end)))
        } else {
            CCursorRange {
                primary: moved(range.primary),
                secondary: moved(range.secondary),
                h_pos: None,
            }
        };
        state.cursor.set_char_range(Some(range));
        state.store(ctx, text_id());
    }

    /// Replaces the selection with four spaces: what Tab does in the editor.
    fn indent(&mut self, ctx: &egui::Context) {
        let Some(mut state) = egui::TextEdit::load_state(ctx, text_id()) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let (a, b) = (range.primary.index.0, range.secondary.index.0);
        let splice = mermaid::Splice {
            at: a.min(b),
            delete: a.abs_diff(b),
            insert: mermaid::TAB.to_owned(),
        };
        if let Some(text) = mermaid::spliced(&self.buffer, &splice) {
            self.buffer = text;
            let caret = CCursor::new(CharIndex(splice.at + mermaid::TAB.chars().count()));
            state.cursor.set_char_range(Some(CCursorRange::one(caret)));
            state.store(ctx, text_id());
        }
    }

    /// Draws the panel when a block's source is open, and applies what was typed.
    pub fn show(&mut self, ui: &mut egui::Ui, editor: &mut Editor, palette: &Palette) -> Asked {
        let mut asked = Asked::default();
        self.places = Places::default();
        // Asked every frame, so that an undo made while the panel was closed is
        // not taken for the cause of a later change.
        let undone = editor.take_undone();
        let Some(view) = editor.source_panel() else {
            self.block = None;
            self.buffer.clear();
            return asked;
        };
        let (id, source) = (view.id.to_owned(), view.source.to_owned());
        let (error, kind) = (view.error.map(str::to_owned), view.kind);
        let read_only = editor.is_read_only();
        let page = editor
            .page_names()
            .get(editor.page_index())
            .cloned()
            .unwrap_or_default();
        let ctx = ui.ctx().clone();

        if self.block.as_deref() != Some(id.as_str()) {
            self.block = Some(id);
            self.buffer.clone_from(&source);
            self.focus = true;
        } else if self.buffer != source {
            // Changed by someone else, or by undo: the caret keeps its place in
            // the text around it, or goes to where the undone step ends.
            if let Some(splice) = mermaid::diff(&self.buffer, &source) {
                Self::move_caret(&ctx, &splice, undone);
            }
            self.buffer.clone_from(&source);
        }

        let mut close = false;
        egui::Panel::right("mermaid-source")
            .resizable(true)
            .default_size(340.0)
            .size_range(240.0..=640.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t::MERMAID_SOURCE).font(theme::bold(13.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = ui.button(t::MERMAID_CLOSE);
                        self.places.close = Some(button.rect);
                        close |= button.clicked();
                    });
                });
                ui.horizontal(|ui| {
                    let dim = |s: String| egui::RichText::new(s).color(palette.text_dim).small();
                    ui.label(dim(format!("{}: {kind}", t::MERMAID_TYPE)));
                    if read_only {
                        ui.label(dim(t::MERMAID_READ_ONLY.to_owned()));
                    }
                });
                egui::Panel::bottom("mermaid-source-foot")
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 6)))
                    .show(ui, |ui| {
                        if let Some(error) = &error {
                            ui.add(
                                egui::Label::new(egui::RichText::new(error).color(palette.warn))
                                    .wrap(),
                            );
                        }
                        let button = ui.button(t::MERMAID_SAVE_SOURCE);
                        self.places.save = Some(button.rect);
                        if button.clicked() {
                            asked.save = Some((file_name(&page), source.clone()));
                        }
                    });
                if !read_only
                    && ctx.memory(|m| m.has_focus(text_id()))
                    && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab))
                {
                    self.indent(&ctx);
                }
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let output = egui::TextEdit::multiline(&mut self.buffer)
                            .id(text_id())
                            .code_editor()
                            .interactive(!read_only)
                            .desired_width(f32::INFINITY)
                            .desired_rows(12)
                            .min_size(ui.available_size())
                            .show(ui);
                        self.places.editor = Some(output.response.rect);
                        if std::mem::take(&mut self.focus) && !read_only {
                            output.response.request_focus();
                        }
                    });
            });

        if close {
            editor.apply(Command::CloseSource);
        } else if !read_only {
            if let Some(splice) = mermaid::diff(&source, &self.buffer) {
                editor.apply(Command::SpliceSource {
                    at: splice.at,
                    delete: splice.delete,
                    insert: splice.insert,
                    now_ms: crate::now_ms(),
                });
            }
        }
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_file_is_named_after_the_page() {
        assert_eq!(file_name("Page-1"), "Page-1.mmd");
    }
}
