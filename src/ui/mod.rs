pub mod library;
pub mod reader;
pub mod settings;
pub mod stats;

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind};

use crate::theme::{alpha, Palette};
use crate::util::progress_since;
use crate::widgets;

/// Animated modal dialog. Returns true when the user dismisses it by clicking outside / Esc.
pub fn modal(
    ctx: &egui::Context,
    id: &str,
    pal: &Palette,
    opened: f64,
    now: f64,
    width: f32,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let t = progress_since(now, opened, 0.24);
    if t < 1.0 {
        ctx.request_repaint();
    }
    let mut dismissed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Area::new(Id::new(("modal", id)))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(0.0, 0.0))
        .show(ctx, |ui| {
            let screen = ctx.screen_rect();
            let bg = ui.allocate_rect(screen, Sense::click());
            if bg.clicked() {
                dismissed = true;
            }
            ui.painter().rect_filled(screen, 0.0, alpha(Color32::from_black_alpha(130), t));
            let w = width.min(screen.width() - 32.0);
            // measure in a sizing pass: we use a fixed max height and let content decide
            let max_h = screen.height() - 80.0;
            let top = screen.top() + 40.0f32.max(screen.height() * 0.12) + (1.0 - t) * 14.0;
            let area_rect = Rect::from_min_size(pos2(screen.center().x - w / 2.0, top), vec2(w, max_h));
            let content_id = Id::new(("modal-h", id));
            let last_h: f32 = ctx.data(|d| d.get_temp(content_id)).unwrap_or(200.0);
            let rect = Rect::from_min_size(area_rect.min, vec2(w, last_h.min(max_h)));
            let rect = Rect::from_center_size(rect.center(), rect.size() * (0.96 + 0.04 * t));
            ui.set_opacity(t);
            widgets::shadow(ui, pal, rect, 1.0, 16);
            ui.painter().rect_filled(rect, CornerRadius::same(16), pal.surface);
            ui.painter().rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
            ui.interact(rect, Id::new(("modal-body", id)), Sense::click());
            let inner = Rect::from_min_size(rect.min + vec2(24.0, 22.0), vec2(w - 48.0, max_h - 44.0));
            let r = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                egui::ScrollArea::vertical().max_height(max_h - 44.0).show(ui, |ui| {
                    add(ui);
                });
            });
            let h = r.response.rect.height() + 44.0;
            if (h - last_h).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(content_id, h));
                ctx.request_repaint();
            }
        });
    dismissed
}
