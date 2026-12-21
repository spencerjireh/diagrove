//! The shell's icons, drawn as vector strokes so that they are sharp at any pixel
//! density and need no image or icon-font asset. The designs are our own.

use egui::{Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Open,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    Fit,
    Grid,
    PanelLeft,
    PanelRight,
    Notes,
    Theme,
}

/// A square toolbar button showing `icon`. `selected` draws it as switched on.
pub fn button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    let response = response.on_hover_text(tooltip);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, tooltip)
    });
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        if selected || response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect(
                rect,
                visuals.corner_radius,
                visuals.weak_bg_fill,
                visuals.bg_stroke,
                StrokeKind::Inside,
            );
        }
        let color = if ui.is_enabled() {
            visuals.fg_stroke.color
        } else {
            ui.visuals().weak_text_color()
        };
        paint(ui.painter(), icon, rect.center(), Stroke::new(1.5, color));
    }
    response
}

/// Paints `icon` in a 16 by 16 box centred on `c`.
pub fn paint(painter: &egui::Painter, icon: Icon, c: Pos2, stroke: Stroke) {
    let p = |x: f32, y: f32| Pos2::new(c.x + x, c.y + y);
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], stroke);
    };
    let poly = |points: &[Pos2]| {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
    };
    let arc = |centre: Pos2, radius: f32, from: f32, to: f32| {
        let points: Vec<Pos2> = (0..=12)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 12.0).to_radians();
                Pos2::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
            })
            .collect();
        painter.add(egui::Shape::line(points, stroke));
    };
    match icon {
        Icon::Open => {
            poly(&[
                p(-7.0, 5.5),
                p(-7.0, -5.5),
                p(-2.5, -5.5),
                p(-1.0, -3.5),
                p(6.0, -3.5),
                p(6.0, -1.0),
            ]);
            poly(&[
                p(-7.0, 5.5),
                p(-4.5, -1.0),
                p(7.5, -1.0),
                p(5.0, 5.5),
                p(-7.0, 5.5),
            ]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = if icon == Icon::Undo { 1.0 } else { -1.0 };
            let q = |x: f32, y: f32| p(x * flip, y);
            poly(&[q(-6.5, -2.0), q(2.0, -2.0)]);
            poly(&[q(-3.0, -5.5), q(-6.5, -2.0), q(-3.0, 1.5)]);
            let points: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 10.0).to_radians();
                    q(2.0 + 4.0 * a.cos(), 2.0 + 4.0 * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
            line(q(2.0, 6.0), q(-3.0, 6.0));
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            painter.circle_stroke(p(-1.5, -1.5), 5.0, stroke);
            line(p(2.2, 2.2), p(7.0, 7.0));
            line(p(-4.0, -1.5), p(1.0, -1.5));
            if icon == Icon::ZoomIn {
                line(p(-1.5, -4.0), p(-1.5, 1.0));
            }
        }
        Icon::Fit => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                poly(&[
                    p(sx * 6.5, sy * 2.5),
                    p(sx * 6.5, sy * 6.5),
                    p(sx * 2.5, sy * 6.5),
                ]);
            }
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(5.0, 5.0)),
                1.0,
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Grid => {
            for t in [-2.5, 2.5] {
                line(p(t, -6.5), p(t, 6.5));
                line(p(-6.5, t), p(6.5, t));
            }
        }
        Icon::PanelLeft | Icon::PanelRight => {
            let frame = Rect::from_center_size(c, Vec2::new(14.0, 11.0));
            painter.rect_stroke(frame, 2.0, stroke, StrokeKind::Middle);
            let x = if icon == Icon::PanelLeft { -2.5 } else { 2.5 };
            line(p(x, -5.5), p(x, 5.5));
            let side = if icon == Icon::PanelLeft {
                Rect::from_min_max(p(-7.0, -5.5), p(x, 5.5))
            } else {
                Rect::from_min_max(p(x, -5.5), p(7.0, 5.5))
            };
            painter.rect_filled(side.shrink(1.5), 0.5, stroke.color.gamma_multiply(0.45));
        }
        Icon::Notes => {
            poly(&[p(0.0, -6.5), p(7.0, 5.5), p(-7.0, 5.5), p(0.0, -6.5)]);
            line(p(0.0, -2.0), p(0.0, 1.5));
            painter.circle_filled(p(0.0, 3.6), 0.9, stroke.color);
        }
        Icon::Theme => {
            painter.circle_stroke(c, 6.0, stroke);
            arc(c, 3.0, 90.0, 270.0);
            let half: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 12.0).to_radians();
                    Pos2::new(c.x + 6.0 * a.cos(), c.y + 6.0 * a.sin())
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(
                half,
                stroke.color,
                Stroke::NONE,
            ));
        }
    }
}
