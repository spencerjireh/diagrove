//! The account interface: the account menu in the menu bar and the windows for
//! sign-in, documents, sharing, tokens and the account (docs/specs/10-ui.md,
//! "Accounts"). Drawn with egui on the canvas like the rest of the editor.

use super::api::{bytes_words, short_time, Role};
use super::{Account, Expiry, Scope};
use crate::text as t;
use crate::theme::{self, Palette};

/// What the account interface asks of the shell, which has the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// Save the editor's document as a new server document with this title.
    SaveAsNew(String),
}

/// What the windows need to know about the editor.
pub struct EditorFacts {
    pub has_document: bool,
    pub dirty: bool,
    pub document_name: Option<String>,
    /// Unix seconds, for expiry times.
    pub now: i64,
}

fn role_choice(ui: &mut egui::Ui, salt: &str, role: &mut Role, roles: &[Role]) -> bool {
    let before = *role;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(role.label())
        .width(96.0)
        .show_ui(ui, |ui| {
            for r in roles {
                ui.selectable_value(role, *r, r.label());
            }
        });
    *role != before
}

fn expiry_choice(ui: &mut egui::Ui, salt: &str, expiry: &mut Expiry) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(expiry.label())
        .width(110.0)
        .show_ui(ui, |ui| {
            for e in Expiry::ALL {
                ui.selectable_value(expiry, e, e.label());
            }
        });
}

/// How long information (not errors) stays on screen, in milliseconds.
const NOTICE_MS: f64 = 4000.0;

/// Where a large window first opens: centred, below the toolbar.
fn top_centre(ctx: &egui::Context) -> egui::Pos2 {
    let rect = ctx.content_rect();
    egui::pos2(rect.center().x, rect.top() + 80.0)
}

fn dim(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text.into())
        .color(palette.text_dim)
        .small()
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).font(theme::bold(13.0)));
}

/// The circle with initials that stands for the signed-in person. The avatar
/// picture is not fetched: it lives on the provider's host, which the page's
/// content security policy does not let it load.
fn avatar(ui: &mut egui::Ui, initials: &str, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 10.0, palette.accent);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        theme::bold(10.0),
        palette.on_accent,
    );
}

impl Account {
    /// The account menu at the right of the menu bar, laid out right to left.
    /// Nothing without a server.
    pub fn menu(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        if !self.available() {
            return;
        }
        let busy = self.busy();
        let Some(me) = self.me.clone() else {
            ui.menu_button(t::SIGN_IN, |ui| {
                self.provider_buttons(ui);
            });
            if busy {
                ui.add(egui::Spinner::new().size(12.0));
            }
            return;
        };
        let name = me.display_name().to_owned();
        ui.menu_button(name, |ui| {
            ui.label(dim(me.email.clone(), palette));
            ui.separator();
            if ui.button(t::MY_DOCUMENTS).clicked() {
                self.windows.documents_tab = Some(Scope::Owned);
                self.show_documents();
                ui.close();
            }
            if ui.button(t::SHARED_WITH_ME).clicked() {
                self.windows.documents_tab = Some(Scope::Shared);
                self.show_documents();
                ui.close();
            }
            ui.separator();
            if ui.button(t::TOKENS).clicked() {
                self.show_tokens();
                ui.close();
            }
            if ui.button(t::ACCOUNT).clicked() {
                self.show_account();
                ui.close();
            }
            ui.separator();
            if ui.button(t::SIGN_OUT).clicked() {
                self.sign_out();
                ui.close();
            }
        });
        avatar(ui, &me.initials(), palette);
        if busy {
            ui.add(egui::Spinner::new().size(12.0));
        }
    }

    fn provider_buttons(&mut self, ui: &mut egui::Ui) {
        if self.providers.is_empty() {
            ui.label(t::NO_PROVIDERS);
        }
        for provider in self.providers.clone() {
            if ui
                .button(format!("{} {}", t::SIGN_IN_WITH, provider.name))
                .clicked()
            {
                self.sign_in(&provider.id);
                ui.close();
            }
        }
    }

    /// The entries this adds to the File menu.
    pub fn file_menu(&mut self, ui: &mut egui::Ui, facts: &EditorFacts) {
        if !self.available() {
            return;
        }
        ui.separator();
        let signed_in = self.signed_in();
        if ui
            .add_enabled(signed_in, egui::Button::new(t::MY_DOCUMENTS))
            .clicked()
        {
            self.windows.documents_tab = Some(Scope::Owned);
            self.show_documents();
            ui.close();
        }
        if ui
            .add_enabled(
                signed_in && facts.has_document,
                egui::Button::new(t::SAVE_TO_SERVER),
            )
            .clicked()
        {
            let title = self
                .opened
                .as_ref()
                .map(|o| o.title.clone())
                .or_else(|| facts.document_name.clone())
                .unwrap_or_default();
            let title = title
                .strip_suffix(".drawio")
                .map(str::to_owned)
                .unwrap_or(title);
            self.windows.save_as = Some(title);
            ui.close();
        }
        let opened = self.opened.clone();
        let can_edit = opened.as_ref().is_some_and(|o| o.can_edit());
        let owner = can_edit && opened.as_ref().is_some_and(|o| o.role.is_owner());
        if ui
            .add_enabled(can_edit, egui::Button::new(t::RENAME))
            .clicked()
        {
            self.windows.rename = opened.as_ref().map(|o| o.title.clone());
            ui.close();
        }
        let share = if owner { t::SHARE } else { t::WHO_HAS_ACCESS };
        if ui.add_enabled(can_edit, egui::Button::new(share)).clicked() {
            self.show_share();
            ui.close();
        }
        if ui
            .add_enabled(owner, egui::Button::new(t::DELETE_FROM_SERVER))
            .clicked()
        {
            if let Some(o) = &opened {
                self.windows.confirm_delete = Some((o.id.clone(), o.title.clone()));
            }
            ui.close();
        }
    }

    /// Where the document comes from, for the status bar.
    pub fn origin_label(&self) -> Option<String> {
        let opened = self.opened.as_ref()?;
        Some(if opened.link.is_some() {
            t::ORIGIN_LINK.to_owned()
        } else if opened.can_edit() {
            format!(
                "{} ({})",
                t::ORIGIN_SERVER,
                opened.role.label().to_lowercase()
            )
        } else {
            t::ORIGIN_READ_ONLY.to_owned()
        })
    }

    /// Every account window that is open, and the notice.
    pub fn windows(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        facts: &EditorFacts,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        self.notice_bar(ctx, palette);
        self.refused_window(ctx);
        self.sign_in_window(ctx, palette, facts);
        self.documents_window(ctx, palette, facts);
        self.save_as_window(ctx, &mut actions);
        self.rename_window(ctx);
        self.confirm_delete_window(ctx, palette);
        self.conflict_window(ctx, palette);
        self.share_window(ctx, palette, facts);
        self.tokens_window(ctx, palette, facts);
        self.account_window(ctx, palette);
        actions
    }

    fn notice_bar(&mut self, ctx: &egui::Context, palette: &Palette) {
        let now = crate::now_ms();
        let Some(notice) = self.notice.as_mut() else {
            return;
        };
        let shown = *notice.shown_ms.get_or_insert(now);
        if !notice.error {
            if now - shown > NOTICE_MS {
                self.notice = None;
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let notice = notice.clone();
        let mut close = false;
        egui::Area::new(egui::Id::unique("account-notice"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -72.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let colour = if notice.error {
                    palette.warn
                } else {
                    palette.accent
                };
                egui::Frame::popup(ui.style())
                    .stroke(egui::Stroke::new(1.0, colour))
                    .show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.horizontal_wrapped(|ui| {
                            let text = egui::RichText::new(&notice.text);
                            ui.label(if notice.error {
                                text.color(colour)
                            } else {
                                text
                            });
                            if ui.button(t::DISMISS).clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.notice = None;
        }
    }

    fn refused_window(&mut self, ctx: &egui::Context) {
        let Some(reason) = self.refused.clone() else {
            return;
        };
        let mut open = true;
        let mut retry = false;
        egui::Window::new(t::SIGN_IN_REFUSED)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(reason);
                ui.add_space(6.0);
                ui.label(t::KEEP_LOCAL);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.available() && ui.button(t::TRY_AGAIN).clicked() {
                        retry = true;
                    }
                    if ui.button(t::CONTINUE_SIGNED_OUT).clicked() {
                        self.refused = None;
                    }
                });
            });
        if retry {
            self.refused = None;
            self.windows.sign_in = true;
        }
        if !open {
            self.refused = None;
        }
    }

    fn sign_in_window(&mut self, ctx: &egui::Context, palette: &Palette, facts: &EditorFacts) {
        if !self.windows.sign_in || !self.available() || self.signed_in() {
            return;
        }
        let mut open = true;
        egui::Window::new(t::SIGN_IN)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(340.0);
                ui.label(t::SIGN_IN_WHY);
                if facts.dirty {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(t::SIGN_IN_LEAVES).color(palette.warn));
                }
                ui.add_space(8.0);
                ui.vertical_centered_justified(|ui| self.provider_buttons(ui));
            });
        if !open {
            self.windows.sign_in = false;
        }
    }

    fn documents_window(&mut self, ctx: &egui::Context, palette: &Palette, facts: &EditorFacts) {
        if !self.windows.documents || !self.signed_in() {
            return;
        }
        let mut open = true;
        let tab = self.windows.documents_tab.unwrap_or(Scope::Owned);
        egui::Window::new(t::DOCUMENTS)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(top_centre(ctx))
            .open(&mut open)
            .collapsible(false)
            .default_width(560.0)
            .default_height(380.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(tab == Scope::Owned, t::MY_DOCUMENTS)
                        .clicked()
                    {
                        self.windows.documents_tab = Some(Scope::Owned);
                    }
                    if ui
                        .selectable_label(tab == Scope::Shared, t::SHARED_WITH_ME)
                        .clicked()
                    {
                        self.windows.documents_tab = Some(Scope::Shared);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t::REFRESH).clicked() {
                            self.refresh_documents();
                            self.refresh_me();
                        }
                    });
                });
                if let Some(me) = &self.me {
                    ui.label(dim(
                        format!(
                            "{} of {} documents, {} of {} used",
                            me.usage.documents,
                            me.quota.documents,
                            bytes_words(me.usage.bytes),
                            bytes_words(me.quota.bytes)
                        ),
                        palette,
                    ));
                    let full = me.quota.documents > 0 && me.usage.documents >= me.quota.documents
                        || me.quota.bytes > 0 && me.usage.bytes >= me.quota.bytes;
                    if full {
                        ui.label(egui::RichText::new(t::QUOTA_FULL).color(palette.warn));
                    }
                }
                ui.separator();
                let list = match tab {
                    Scope::Owned => self.owned.clone(),
                    Scope::Shared => self.shared.clone(),
                };
                if list.is_empty() {
                    ui.label(dim(
                        match tab {
                            Scope::Owned => t::NO_OWNED,
                            Scope::Shared => t::NO_SHARED,
                        },
                        palette,
                    ));
                }
                if tab == Scope::Owned
                    && facts.has_document
                    && self.opened.is_none()
                    && ui.button(t::SAVE_OPEN_HERE).clicked()
                {
                    self.windows.save_as = facts
                        .document_name
                        .as_ref()
                        .map(|n| n.trim_end_matches(".drawio").to_owned());
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("documents")
                        .striped(true)
                        .num_columns(5)
                        .spacing(egui::vec2(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.label(dim(t::TITLE, palette));
                            ui.label(dim(
                                if tab == Scope::Owned {
                                    t::SIZE
                                } else {
                                    t::OWNER
                                },
                                palette,
                            ));
                            ui.label(dim(t::ACCESS, palette));
                            ui.label(dim(t::UPDATED, palette));
                            ui.label("");
                            ui.end_row();
                            for doc in &list {
                                let title = if doc.title.trim().is_empty() {
                                    t::UNTITLED.to_owned()
                                } else {
                                    doc.title.clone()
                                };
                                if ui.link(title).clicked() {
                                    self.open_document(&doc.id);
                                }
                                if tab == Scope::Owned {
                                    ui.label(bytes_words(doc.size));
                                } else {
                                    ui.label(
                                        doc.owner
                                            .as_ref()
                                            .map(|o| o.name.clone())
                                            .unwrap_or_default(),
                                    );
                                }
                                ui.label(doc.role.label());
                                ui.label(short_time(&doc.updated_at));
                                if doc.role.is_owner() {
                                    if ui.small_button(t::DELETE).clicked() {
                                        self.windows.confirm_delete =
                                            Some((doc.id.clone(), doc.title.clone()));
                                    }
                                } else {
                                    ui.label("");
                                }
                                ui.end_row();
                            }
                        });
                });
                if facts.dirty {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(t::OPEN_REPLACES)
                            .color(palette.warn)
                            .small(),
                    );
                }
            });
        if !open {
            self.windows.documents = false;
        }
    }

    fn save_as_window(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let Some(mut title) = self.windows.save_as.clone() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        egui::Window::new(t::SAVE_TO_SERVER)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(t::TITLE);
                let field = ui.add(egui::TextEdit::singleline(&mut title).desired_width(280.0));
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                ui.add_space(6.0);
                if ui.button(t::SAVE).clicked() {
                    save = true;
                }
            });
        if save {
            actions.push(UiAction::SaveAsNew(title.clone()));
        }
        self.windows.save_as = if open { Some(title) } else { None };
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut title) = self.windows.rename.clone() else {
            return;
        };
        let mut open = true;
        let mut rename = false;
        egui::Window::new(t::RENAME)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut title).desired_width(280.0));
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    rename = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(!title.trim().is_empty(), egui::Button::new(t::RENAME))
                    .clicked()
                {
                    rename = true;
                }
            });
        self.windows.rename = if open { Some(title.clone()) } else { None };
        if rename && !title.trim().is_empty() {
            self.rename(&title);
        }
    }

    fn confirm_delete_window(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some((id, title)) = self.windows.confirm_delete.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new(t::DELETE_DOCUMENT)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(340.0);
                ui.label(format!("Delete \"{title}\" from the server?"));
                ui.label(egui::RichText::new(t::DELETE_DOCUMENT_DETAIL).color(palette.warn));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(t::DELETE).clicked() {
                        self.delete_document(&id);
                    }
                    if ui.button(t::CANCEL).clicked() {
                        self.windows.confirm_delete = None;
                    }
                });
            });
        if !open {
            self.windows.confirm_delete = None;
        }
    }

    fn conflict_window(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new(t::CONFLICT)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(400.0);
                ui.label(format!(
                    "\"{}\" was saved elsewhere after you opened it (by someone else, or \
                     by you in another tab or window), so your save was not made. Nothing \
                     is lost yet: choose what to keep.",
                    conflict.title
                ));
                ui.add_space(8.0);
                if ui.button(t::RELOAD_THEIRS).clicked() {
                    self.reload_theirs();
                }
                ui.label(dim(t::RELOAD_THEIRS_DETAIL, palette));
                ui.add_space(4.0);
                if ui.button(t::SAVE_MINE_AS_COPY).clicked() {
                    self.save_mine_as_copy();
                }
                ui.label(dim(t::SAVE_MINE_DETAIL, palette));
            });
        if !open {
            self.conflict = None;
        }
    }

    fn share_window(&mut self, ctx: &egui::Context, palette: &Palette, facts: &EditorFacts) {
        if !self.windows.share {
            return;
        }
        let Some(opened) = self.opened.clone() else {
            self.windows.share = false;
            return;
        };
        let owner = opened.role.is_owner();
        let mut open = true;
        let title = if owner { t::SHARE } else { t::WHO_HAS_ACCESS };
        egui::Window::new(format!("{title}: {}", opened.title))
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(top_centre(ctx))
            .id(egui::Id::unique("share-window"))
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                heading(ui, t::PEOPLE);
                if !owner {
                    ui.label(dim(t::ONLY_OWNER_SHARES, palette));
                }
                if let Some(owner_person) = self.owned_owner(&opened.id) {
                    ui.label(format!("{owner_person}  ({})", Role::Owner.label()));
                }
                let roles = [Role::Editor, Role::Viewer];
                egui::Grid::new("grants")
                    .num_columns(3)
                    .spacing(egui::vec2(10.0, 4.0))
                    .show(ui, |ui| {
                        for grant in self.grants.clone() {
                            ui.label(grant.who());
                            if owner {
                                let mut role = grant.role;
                                if role == Role::Commenter {
                                    role = Role::Viewer;
                                }
                                if role_choice(
                                    ui,
                                    &format!("grant-{}", grant.id),
                                    &mut role,
                                    &roles,
                                ) {
                                    self.change_grant(&grant.id, role);
                                }
                            } else {
                                ui.label(grant.role.label());
                            }
                            ui.horizontal(|ui| {
                                if grant.pending {
                                    ui.label(dim(t::PENDING, palette))
                                        .on_hover_text(t::PENDING_DETAIL);
                                }
                                if owner && ui.small_button(t::REMOVE).clicked() {
                                    self.remove_grant(&grant.id);
                                }
                            });
                            ui.end_row();
                        }
                    });
                if self.grants.is_empty() {
                    ui.label(dim(t::NO_GRANTS, palette));
                }
                if owner {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.windows.grant_email)
                                .hint_text(t::EMAIL_HINT)
                                .desired_width(220.0),
                        );
                        let mut role = self.windows.grant_role.unwrap_or(Role::Editor);
                        role_choice(ui, "new-grant-role", &mut role, &roles);
                        self.windows.grant_role = Some(role);
                        if ui.button(t::ADD).clicked() {
                            let email = self.windows.grant_email.clone();
                            self.add_grant(&email, role);
                        }
                    });

                    ui.add_space(6.0);
                    ui.separator();
                    heading(ui, t::LINKS);
                    ui.label(dim(t::LINKS_DETAIL, palette));
                    for link in self.links.clone() {
                        ui.horizontal(|ui| {
                            ui.label(link.role.label());
                            let expires = link
                                .expires_at
                                .as_deref()
                                .map_or(t::NEVER_EXPIRES.to_owned(), |e| {
                                    format!("expires {}", short_time(e))
                                });
                            ui.label(dim(expires, palette));
                            if link.revoked {
                                ui.label(dim(t::REVOKED, palette));
                            } else {
                                if ui.small_button(t::COPY_LINK).clicked() {
                                    self.copy(&link.url);
                                }
                                if ui.small_button(t::REVOKE).clicked() {
                                    self.revoke_link(&link.id);
                                }
                            }
                        });
                        if !link.revoked {
                            ui.label(dim(link.url.clone(), palette));
                        }
                    }
                    ui.horizontal(|ui| {
                        let mut role = self.windows.link_role.unwrap_or(Role::Viewer);
                        role_choice(
                            ui,
                            "new-link-role",
                            &mut role,
                            &[Role::Viewer, Role::Editor],
                        );
                        self.windows.link_role = Some(role);
                        let mut expiry = self.windows.link_expiry;
                        expiry_choice(ui, "new-link-expiry", &mut expiry);
                        self.windows.link_expiry = expiry;
                        if ui.button(t::CREATE_LINK).clicked() {
                            self.create_link(role, expiry, facts.now);
                        }
                    });
                }
            });
        if !open {
            self.windows.share = false;
        }
    }

    /// The owner of a document, as shown, when it is the signed-in user.
    fn owned_owner(&self, id: &str) -> Option<String> {
        let opened = self.opened.as_ref().filter(|o| o.id == id)?;
        if opened.role.is_owner() {
            let me = self.me.as_ref()?;
            Some(format!("{} <{}> ({})", me.display_name(), me.email, t::YOU))
        } else {
            self.shared
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.owner.as_ref())
                .map(|o| o.name.clone())
        }
    }

    fn tokens_window(&mut self, ctx: &egui::Context, palette: &Palette, facts: &EditorFacts) {
        if !self.windows.tokens || !self.signed_in() {
            return;
        }
        let mut open = true;
        egui::Window::new(t::TOKENS)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(top_centre(ctx))
            .open(&mut open)
            .collapsible(false)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(dim(t::TOKENS_DETAIL, palette));
                if let Some(token) = self.new_token.clone() {
                    ui.add_space(6.0);
                    egui::Frame::group(ui.style())
                        .stroke(egui::Stroke::new(1.0, palette.accent))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(t::TOKEN_ONCE).font(theme::bold(13.0)));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(egui::RichText::new(&token).monospace())
                                        .wrap(),
                                );
                            });
                            ui.horizontal(|ui| {
                                if ui.button(t::COPY).clicked() {
                                    self.copy(&token);
                                }
                                if ui.button(t::DONE).clicked() {
                                    self.new_token = None;
                                }
                            });
                        });
                }
                heading(ui, t::NEW_TOKEN);
                egui::Grid::new("new-token")
                    .num_columns(2)
                    .spacing(egui::vec2(10.0, 6.0))
                    .show(ui, |ui| {
                        ui.label(t::NAME);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.windows.token_name)
                                .hint_text(t::TOKEN_NAME_HINT)
                                .desired_width(260.0),
                        );
                        ui.end_row();
                        ui.label(t::SCOPE);
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut self.windows.token_edit, false, t::SCOPE_READ);
                            ui.radio_value(&mut self.windows.token_edit, true, t::SCOPE_EDIT);
                        });
                        ui.end_row();
                        ui.label(t::DOCUMENTS);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut self.windows.token_all, true, t::ALL_DOCUMENTS);
                                ui.radio_value(
                                    &mut self.windows.token_all,
                                    false,
                                    t::CHOSEN_DOCUMENTS,
                                );
                            });
                            if !self.windows.token_all {
                                egui::ScrollArea::vertical()
                                    .max_height(120.0)
                                    .show(ui, |ui| {
                                        let docs: Vec<_> = self
                                            .owned
                                            .iter()
                                            .chain(self.shared.iter())
                                            .map(|d| (d.id.clone(), d.title.clone()))
                                            .collect();
                                        if docs.is_empty() {
                                            ui.label(dim(t::NO_OWNED, palette));
                                        }
                                        for (id, title) in docs {
                                            let mut on = self.windows.token_documents.contains(&id);
                                            if ui.checkbox(&mut on, title).changed() {
                                                if on {
                                                    self.windows.token_documents.insert(id);
                                                } else {
                                                    self.windows.token_documents.remove(&id);
                                                }
                                            }
                                        }
                                    });
                            }
                        });
                        ui.end_row();
                        ui.label(t::EXPIRES);
                        let mut expiry = self.windows.token_expiry;
                        expiry_choice(ui, "token-expiry", &mut expiry);
                        self.windows.token_expiry = expiry;
                        ui.end_row();
                    });
                if ui.button(t::CREATE_TOKEN).clicked() {
                    let documents = (!self.windows.token_all)
                        .then(|| self.windows.token_documents.iter().cloned().collect());
                    let (name, edit, expiry) = (
                        self.windows.token_name.clone(),
                        self.windows.token_edit,
                        self.windows.token_expiry,
                    );
                    self.create_token(&name, edit, documents, expiry, facts.now);
                }
                ui.separator();
                heading(ui, t::YOUR_TOKENS);
                if self.tokens.is_empty() {
                    ui.label(dim(t::NO_TOKENS, palette));
                }
                egui::Grid::new("tokens")
                    .striped(true)
                    .num_columns(5)
                    .spacing(egui::vec2(10.0, 4.0))
                    .show(ui, |ui| {
                        for token in self.tokens.clone() {
                            ui.label(&token.name);
                            let docs = match &token.documents {
                                None => t::ALL_DOCUMENTS.to_owned(),
                                Some(d) => format!("{} documents", d.len()),
                            };
                            ui.label(format!("{}, {docs}", token.scope));
                            ui.label(dim(
                                format!(
                                    "made {}; {}",
                                    short_time(&token.created_at),
                                    token.last_used_at.as_deref().map_or(
                                        t::NEVER_USED.to_owned(),
                                        |u| format!("last used {}", short_time(u))
                                    )
                                ),
                                palette,
                            ));
                            ui.label(dim(
                                token
                                    .expires_at
                                    .as_deref()
                                    .map_or(t::NEVER_EXPIRES.to_owned(), |e| {
                                        format!("expires {}", short_time(e))
                                    }),
                                palette,
                            ));
                            if ui.small_button(t::REVOKE).clicked() {
                                self.revoke_token(&token.id);
                            }
                            ui.end_row();
                        }
                    });
            });
        if !open {
            self.windows.tokens = false;
            self.new_token = None;
        }
    }

    fn account_window(&mut self, ctx: &egui::Context, palette: &Palette) {
        if !self.windows.account {
            return;
        }
        let Some(me) = self.me.clone() else {
            self.windows.account = false;
            return;
        };
        let mut open = true;
        egui::Window::new(t::ACCOUNT)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(top_centre(ctx))
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    avatar(ui, &me.initials(), palette);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(me.display_name()).font(theme::bold(13.0)));
                        ui.label(dim(me.email.clone(), palette));
                    });
                });
                ui.label(dim(
                    format!(
                        "{} of {} documents, {} of {} used",
                        me.usage.documents,
                        me.quota.documents,
                        bytes_words(me.usage.bytes),
                        bytes_words(me.quota.bytes)
                    ),
                    palette,
                ));
                heading(ui, t::SIGN_IN_METHODS);
                for identity in &me.identities {
                    let name = self
                        .providers
                        .iter()
                        .find(|p| p.id == identity.provider)
                        .map_or(identity.provider.clone(), |p| p.name.clone());
                    let email = identity.email.clone().unwrap_or_default();
                    ui.label(format!("{name}  {email}"));
                }
                let unlinked: Vec<_> = self
                    .providers
                    .iter()
                    .filter(|p| !me.identities.iter().any(|i| i.provider == p.id))
                    .cloned()
                    .collect();
                if !unlinked.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for provider in unlinked {
                            if ui
                                .button(format!("{} {}", t::LINK_PROVIDER, provider.name))
                                .clicked()
                            {
                                self.link_provider(&provider.id);
                            }
                        }
                    });
                }
                ui.separator();
                heading(ui, t::EXPORT);
                ui.label(dim(t::EXPORT_DETAIL, palette));
                if ui.button(t::EXPORT_BUTTON).clicked() {
                    self.export();
                }
                ui.separator();
                heading(ui, t::DELETE_ACCOUNT);
                ui.label(egui::RichText::new(t::DELETE_ACCOUNT_DETAIL).color(palette.warn));
                ui.label(format!("Type {} to confirm:", me.email));
                ui.add(
                    egui::TextEdit::singleline(&mut self.windows.delete_email)
                        .hint_text(me.email.clone())
                        .desired_width(280.0),
                );
                let typed = self.windows.delete_email.clone();
                let confirmed = self.deletion_confirmed(&typed);
                if ui
                    .add_enabled(confirmed, egui::Button::new(t::DELETE_ACCOUNT_BUTTON))
                    .clicked()
                {
                    self.delete_account(&typed);
                }
            });
        if !open {
            self.windows.account = false;
        }
    }
}
