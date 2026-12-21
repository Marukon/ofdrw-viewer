//! Crisp vector icons painted via `egui::Painter`.
//! Avoids missing-emoji tofu boxes on Windows/Linux CJK fonts.

use std::f32::consts::PI;

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    FolderOpen,
    Sidebar,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Minus,
    Plus,
    FitWidth,
    RotateCw,
    SinglePage,
    Continuous,
    Search,
    Export,
    Sun,
    Moon,
    Thumbnails,
    Outline,
    Layers,
    Attachment,
    ShieldCheck,
    Info,
    Close,
}

/// Paint a vector icon centered in `rect` using `color`.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let u = s / 16.0; // design grid: 16x16 centered at (0,0) -> offset from c
    let p = |x: f32, y: f32| Pos2::new(c.x + (x - 8.0) * u, c.y + (y - 8.0) * u);
    let sw = (1.45 * u).max(1.1);
    let stroke = Stroke::new(sw, color);

    match icon {
        Icon::FolderOpen => {
            let pts = vec![
                p(2.0, 12.5),
                p(2.0, 4.0),
                p(6.2, 4.0),
                p(7.6, 5.6),
                p(13.8, 5.6),
                p(13.8, 8.0),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            let flap = vec![
                p(2.0, 12.5),
                p(3.6, 8.0),
                p(14.5, 8.0),
                p(12.8, 12.5),
                p(2.0, 12.5),
            ];
            painter.add(egui::Shape::line(flap, stroke));
        }
        Icon::Sidebar => {
            let r = Rect::from_two_pos(p(2.0, 2.8), p(14.0, 13.2));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.line_segment([p(6.0, 2.8), p(6.0, 13.2)], stroke);
        }
        Icon::ChevronLeft => {
            painter.add(egui::Shape::line(vec![p(10.0, 3.5), p(5.5, 8.0), p(10.0, 12.5)], stroke));
        }
        Icon::ChevronRight => {
            painter.add(egui::Shape::line(vec![p(6.0, 3.5), p(10.5, 8.0), p(6.0, 12.5)], stroke));
        }
        Icon::ChevronDown => {
            painter.add(egui::Shape::line(vec![p(4.0, 6.2), p(8.0, 10.2), p(12.0, 6.2)], stroke));
        }
        Icon::Minus => {
            painter.line_segment([p(3.5, 8.0), p(12.5, 8.0)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(3.5, 8.0), p(12.5, 8.0)], stroke);
            painter.line_segment([p(8.0, 3.5), p(8.0, 12.5)], stroke);
        }
        Icon::FitWidth => {
            painter.line_segment([p(2.2, 3.2), p(2.2, 12.8)], stroke);
            painter.line_segment([p(13.8, 3.2), p(13.8, 12.8)], stroke);
            painter.line_segment([p(4.4, 8.0), p(11.6, 8.0)], stroke);
            painter.add(egui::Shape::line(vec![p(6.5, 5.8), p(4.3, 8.0), p(6.5, 10.2)], stroke));
            painter.add(egui::Shape::line(vec![p(9.5, 5.8), p(11.7, 8.0), p(9.5, 10.2)], stroke));
        }
        Icon::RotateCw => {
            let radius = 4.6 * u;
            let mut pts = Vec::new();
            let steps = 18;
            let start = -0.35 * PI;
            let end = 1.15 * PI;
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                pts.push(Pos2::new(c.x + radius * a.cos(), c.y + radius * a.sin()));
            }
            painter.add(egui::Shape::line(pts, stroke));
            // Arrowhead
            let tip = p(12.5, 6.2);
            painter.add(egui::Shape::line(vec![p(10.0, 3.4), tip, p(13.2, 3.0)], stroke));
        }
        Icon::SinglePage => {
            let r = Rect::from_two_pos(p(3.8, 2.2), p(12.2, 13.8));
            painter.rect_stroke(r, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
            painter.line_segment([p(5.8, 6.0), p(10.2, 6.0)], stroke);
            painter.line_segment([p(5.8, 9.0), p(10.2, 9.0)], stroke);
        }
        Icon::Continuous => {
            let r1 = Rect::from_two_pos(p(3.8, 2.0), p(12.2, 7.2));
            let r2 = Rect::from_two_pos(p(3.8, 9.0), p(12.2, 14.0));
            painter.rect_stroke(r1, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(r2, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
        }
        Icon::Search => {
            painter.circle_stroke(p(7.0, 7.0), 4.0 * u, stroke);
            painter.line_segment([p(9.9, 9.9), p(13.5, 13.5)], stroke);
        }
        Icon::Export => {
            painter.line_segment([p(8.0, 2.4), p(8.0, 10.2)], stroke);
            painter.add(egui::Shape::line(vec![p(5.0, 7.2), p(8.0, 10.2), p(11.0, 7.2)], stroke));
            painter.add(egui::Shape::line(
                vec![p(2.8, 10.5), p(2.8, 13.2), p(13.2, 13.2), p(13.2, 10.5)],
                stroke,
            ));
        }
        Icon::Sun => {
            painter.circle_stroke(c, 2.7 * u, stroke);
            for i in 0..8 {
                let a = (i as f32) * (PI / 4.0);
                let inner = 4.6 * u;
                let outer = 6.2 * u;
                painter.line_segment(
                    [
                        Pos2::new(c.x + inner * a.cos(), c.y + inner * a.sin()),
                        Pos2::new(c.x + outer * a.cos(), c.y + outer * a.sin()),
                    ],
                    stroke,
                );
            }
        }
        Icon::Moon => {
            let mut pts = Vec::new();
            for i in 0..=16 {
                let a = 0.2 * PI + (1.65 * PI) * (i as f32 / 16.0);
                pts.push(Pos2::new(c.x + 5.0 * u * a.cos(), c.y + 5.0 * u * a.sin()));
            }
            for i in (0..=12).rev() {
                let a = 0.25 * PI + (1.55 * PI) * (i as f32 / 12.0);
                pts.push(Pos2::new(
                    c.x + 2.0 * u + 3.6 * u * a.cos(),
                    c.y - 1.2 * u + 3.6 * u * a.sin(),
                ));
            }
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Thumbnails => {
            for (x, y) in [(2.6, 2.6), (9.0, 2.6), (2.6, 9.0), (9.0, 9.0)] {
                let r = Rect::from_two_pos(p(x, y), p(x + 4.4, y + 4.4));
                painter.rect_stroke(r, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
            }
        }
        Icon::Outline => {
            for y in [4.0, 8.0, 12.0] {
                let x0 = if y == 8.0 { 5.2 } else { 2.8 };
                painter.line_segment([p(x0, y), p(13.4, y)], stroke);
            }
        }
        Icon::Layers => {
            let top = vec![p(8.0, 2.6), p(13.8, 6.0), p(8.0, 9.2), p(2.2, 6.0), p(8.0, 2.6)];
            painter.add(egui::Shape::line(top, stroke));
            painter.add(egui::Shape::line(vec![p(2.2, 9.4), p(8.0, 12.6), p(13.8, 9.4)], stroke));
            painter.add(egui::Shape::line(vec![p(2.2, 12.0), p(8.0, 14.6), p(13.8, 12.0)], stroke));
        }
        Icon::Attachment => {
            let pts = vec![
                p(9.8, 5.2),
                p(5.2, 9.8),
                p(4.4, 10.6),
                p(4.8, 12.2),
                p(6.4, 12.6),
                p(7.2, 11.8),
                p(12.2, 6.8),
                p(12.8, 4.6),
                p(11.4, 3.2),
                p(9.2, 3.8),
                p(3.8, 9.2),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::ShieldCheck => {
            let pts = vec![
                p(8.0, 2.0),
                p(13.2, 4.0),
                p(12.8, 9.2),
                p(8.0, 14.0),
                p(3.2, 9.2),
                p(2.8, 4.0),
                p(8.0, 2.0),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            painter.add(egui::Shape::line(vec![p(5.6, 8.0), p(7.4, 9.8), p(10.8, 6.2)], stroke));
        }
        Icon::Info => {
            painter.circle_stroke(c, 5.8 * u, stroke);
            painter.circle_filled(p(8.0, 5.1), 0.9 * u, color);
            painter.line_segment([p(8.0, 7.6), p(8.0, 11.4)], stroke);
        }
        Icon::Close => {
            painter.line_segment([p(4.0, 4.0), p(12.0, 12.0)], stroke);
            painter.line_segment([p(12.0, 4.0), p(4.0, 12.0)], stroke);
        }
    }
}

/// Square icon-only toolbar button with crisp hover & active styling.
pub fn icon_button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, tooltip: &str) -> Response {
    let size = Vec2::splat(26.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let visuals = ui.visuals();
    let accent = Color32::from_rgb(37, 99, 235);

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), accent.gamma_multiply(0.16));
    } else if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), visuals.widgets.hovered.bg_fill);
    }

    let color = if !enabled {
        visuals.weak_text_color().gamma_multiply(0.55)
    } else if active {
        accent
    } else {
        visuals.text_color()
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    paint_icon(ui.painter(), icon_rect, icon, color);

    resp.on_hover_text(tooltip)
}

/// Toolbar button with vector icon + concise label.
pub fn icon_text_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    enabled: bool,
    badge_color: Option<Color32>,
) -> Response {
    let font_id = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font_id, ui.visuals().text_color());
    let desired = Vec2::new(15.0 + 5.0 + galley.size().x + 14.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, if enabled { Sense::click() } else { Sense::hover() });
    let visuals = ui.visuals();
    let accent = Color32::from_rgb(37, 99, 235);

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), accent.gamma_multiply(0.16));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, accent.gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
    } else if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), visuals.widgets.hovered.bg_fill);
    }

    let color = if !enabled {
        visuals.weak_text_color().gamma_multiply(0.55)
    } else if active {
        accent
    } else {
        visuals.text_color()
    };

    let icon_center = Pos2::new(rect.left() + 14.0, rect.center().y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(icon_center, Vec2::splat(14.5)),
        icon,
        color,
    );
    let text_pos = Pos2::new(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5);
    let galley_colored = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), color);
    ui.painter().galley(text_pos, galley_colored, color);

    if let Some(bc) = badge_color {
        ui.painter()
            .circle_filled(Pos2::new(rect.right() - 6.0, rect.top() + 6.0), 3.3, bc);
    }

    resp
}

/// Toolbar dropdown button with leading vector icon, label, and trailing vector chevron.
pub fn icon_dropdown_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    enabled: bool,
) -> Response {
    let font_id = egui::FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, ui.visuals().text_color());
    let desired = Vec2::new(26.0 + galley.size().x + 20.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(
        desired,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let visuals = ui.visuals();
    let accent = Color32::from_rgb(37, 99, 235);

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), accent.gamma_multiply(0.16));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, accent.gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
    } else if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), visuals.widgets.hovered.bg_fill);
    }

    let color = if !enabled {
        visuals.weak_text_color().gamma_multiply(0.55)
    } else if active {
        accent
    } else {
        visuals.text_color()
    };

    let icon_center = Pos2::new(rect.left() + 14.0, rect.center().y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(icon_center, Vec2::splat(14.5)),
        icon,
        color,
    );
    let text_pos = Pos2::new(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5);
    let galley_colored =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), color);
    ui.painter().galley(text_pos, galley_colored, color);

    let chevron_center = Pos2::new(rect.right() - 10.0, rect.center().y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(chevron_center, Vec2::splat(11.0)),
        Icon::ChevronDown,
        color,
    );

    resp
}
