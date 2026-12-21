//! The shell's own look: two palettes and the widget styling built from them.

use egui::{Color32, CornerRadius, Stroke};

/// Colours the shell paints with directly, on top of what the widgets use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Bars and side panels.
    pub panel: Color32,
    /// A panel one step further back: the toolbar row, tab strip.
    pub panel_alt: Color32,
    /// The area around the page sheets.
    pub canvas: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    /// Text and marks on an accent fill.
    pub on_accent: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub warn: Color32,
}

impl Palette {
    pub const LIGHT: Palette = Palette {
        dark: false,
        panel: Color32::from_rgb(0xf6, 0xf5, 0xf1),
        panel_alt: Color32::from_rgb(0xec, 0xea, 0xe4),
        canvas: Color32::from_rgb(0xdf, 0xdd, 0xd6),
        border: Color32::from_rgb(0xcf, 0xcc, 0xc3),
        text: Color32::from_rgb(0x22, 0x26, 0x2b),
        text_dim: Color32::from_rgb(0x6a, 0x6f, 0x76),
        accent: Color32::from_rgb(0x0b, 0x7d, 0x73),
        accent_soft: Color32::from_rgb(0xcb, 0xe8, 0xe3),
        on_accent: Color32::WHITE,
        grid_minor: Color32::from_rgb(0xee, 0xee, 0xee),
        grid_major: Color32::from_rgb(0xdc, 0xdc, 0xdc),
        warn: Color32::from_rgb(0xa8, 0x5a, 0x00),
    };

    pub const DARK: Palette = Palette {
        dark: true,
        panel: Color32::from_rgb(0x1f, 0x22, 0x26),
        panel_alt: Color32::from_rgb(0x18, 0x1a, 0x1e),
        canvas: Color32::from_rgb(0x10, 0x12, 0x14),
        border: Color32::from_rgb(0x34, 0x38, 0x3e),
        text: Color32::from_rgb(0xe6, 0xe3, 0xdc),
        text_dim: Color32::from_rgb(0x9a, 0x9e, 0xa5),
        accent: Color32::from_rgb(0x45, 0xc4, 0xb3),
        accent_soft: Color32::from_rgb(0x1c, 0x4a, 0x45),
        on_accent: Color32::from_rgb(0x08, 0x1c, 0x1a),
        grid_minor: Color32::from_rgb(0xee, 0xee, 0xee),
        grid_major: Color32::from_rgb(0xdc, 0xdc, 0xdc),
        warn: Color32::from_rgb(0xe6, 0xa9, 0x4a),
    };

    pub fn of(dark: bool) -> Palette {
        if dark {
            Self::DARK
        } else {
            Self::LIGHT
        }
    }

    fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let radius = CornerRadius::same(5);
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(7);
        v.extreme_bg_color = if self.dark {
            Color32::from_rgb(0x14, 0x16, 0x19)
        } else {
            Color32::WHITE
        };
        v.faint_bg_color = self.panel_alt;
        v.hyperlink_color = self.accent;
        v.warn_fg_color = self.warn;
        v.selection.bg_fill = self.accent_soft;
        v.selection.stroke = Stroke::new(1.0, self.accent);
        v.override_text_color = None;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        w.noninteractive.corner_radius = radius;
        w.inactive.bg_fill = self.panel_alt;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, self.text);
        w.inactive.corner_radius = radius;
        w.hovered.bg_fill = self.accent_soft;
        w.hovered.weak_bg_fill = self.accent_soft;
        w.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.fg_stroke = Stroke::new(1.0, self.text);
        w.hovered.corner_radius = radius;
        w.active.bg_fill = self.accent;
        w.active.weak_bg_fill = self.accent;
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.fg_stroke = Stroke::new(1.0, self.on_accent);
        w.active.corner_radius = radius;
        w.open.bg_fill = self.accent_soft;
        w.open.weak_bg_fill = self.accent_soft;
        w.open.bg_stroke = Stroke::new(1.0, self.border);
        w.open.fg_stroke = Stroke::new(1.0, self.text);
        w.open.corner_radius = radius;
        v
    }
}

/// Installs both palettes and the fonts. Called once at start-up.
pub fn install(ctx: &egui::Context) {
    use diagrove_text::{bundled_face_data, Family};

    let mut fonts = egui::FontDefinitions::empty();
    for (name, family, bold) in [
        ("sans", Family::Sans, false),
        ("sans-bold", Family::Sans, true),
        ("mono", Family::Mono, false),
    ] {
        fonts.font_data.insert(
            name.to_owned(),
            std::sync::Arc::new(egui::FontData::from_static(bundled_face_data(
                family, bold, false,
            ))),
        );
    }
    fonts
        .families
        .insert(egui::FontFamily::Proportional, vec!["sans".to_owned()]);
    fonts
        .families
        .insert(egui::FontFamily::Monospace, vec!["mono".to_owned()]);
    fonts.families.insert(
        egui::FontFamily::Name("bold".into()),
        vec!["sans-bold".to_owned()],
    );
    ctx.set_fonts(fonts);

    ctx.set_visuals_of(egui::Theme::Light, Palette::LIGHT.visuals());
    ctx.set_visuals_of(egui::Theme::Dark, Palette::DARK.visuals());
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 5.0);
        style.spacing.button_padding = egui::vec2(7.0, 3.0);
        style.spacing.interact_size.y = 24.0;
        style.spacing.menu_margin = egui::Margin::same(6);
        for (text_style, size) in [
            (egui::TextStyle::Small, 11.0),
            (egui::TextStyle::Body, 13.0),
            (egui::TextStyle::Button, 13.0),
            (egui::TextStyle::Monospace, 12.0),
            (egui::TextStyle::Heading, 16.0),
        ] {
            let family = if text_style == egui::TextStyle::Monospace {
                egui::FontFamily::Monospace
            } else {
                egui::FontFamily::Proportional
            };
            style
                .text_styles
                .insert(text_style, egui::FontId::new(size, family));
        }
    });
    // The page zoom keys belong to the canvas, not to the size of the interface.
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
}

/// The bold face at the body size.
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("bold".into()))
}
