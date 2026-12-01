pub mod files;
pub mod library;
pub mod mobile;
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

/// Bottom sheet for the phone layout. Slides up with an eased curve, follows the
/// finger when dragged by its top edge, and flicks closed past a threshold.
/// Keep calling it with `open = false` until it has animated away.
/// Returns true when the user dismissed it (tap outside, drag down).
pub fn sheet(ctx: &egui::Context, id: &str, pal: &Palette, open: bool, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let t = widgets::smooth(ctx, Id::new(("sheet-t", id)), if open { 1.0 } else { 0.0 }, 0.34);
    let drag_id = Id::new(("sheet-drag", id));
    let h_id = Id::new(("sheet-h", id));
    if t < 0.003 {
        ctx.data_mut(|d| d.insert_temp(drag_id, 0.0f32));
        return false;
    }
    let safe = crate::platform::safe_area(ctx);
    let screen = ctx.screen_rect();
    let mut dismissed = false;
    let mut drag: f32 = ctx.data(|d| d.get_temp(drag_id)).unwrap_or(0.0);
    let max_h = screen.height() - safe.top as f32 - 24.0;
    let h: f32 = ctx.data(|d| d.get_temp::<f32>(h_id)).unwrap_or(screen.height() * 0.5).min(max_h);
    egui::Area::new(Id::new(("sheet", id)))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(0.0, 0.0))
        .show(ctx, |ui| {
            let bg = ui.allocate_rect(screen, Sense::click());
            if bg.clicked() && open {
                dismissed = true;
            }
            let fade = (t * (1.0 - (drag / h.max(1.0)).clamp(0.0, 1.0) * 0.6)).clamp(0.0, 1.0);
            ui.painter().rect_filled(screen, 0.0, alpha(Color32::from_black_alpha(140), fade));
            let top = screen.bottom() - h * t + drag;
            let rect = Rect::from_min_max(pos2(screen.left(), top), pos2(screen.right(), screen.bottom() + 40.0));
            let radius = CornerRadius { nw: 22, ne: 22, sw: 0, se: 0 };
            widgets::shadow(ui, pal, rect, t, 22);
            ui.painter().rect_filled(rect, radius, pal.surface);
            ui.painter().rect_stroke(rect, radius, Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
            ui.interact(rect, Id::new(("sheet-body", id)), Sense::click());
            // Grab handle: drag the top strip to pull the sheet down.
            let grab = Rect::from_min_size(rect.min, vec2(rect.width(), 34.0));
            let g = ui.interact(grab, Id::new(("sheet-grab", id)), Sense::drag());
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(rect.center().x, rect.top() + 12.0), vec2(38.0, 4.5)),
                CornerRadius::same(3),
                if g.dragged() { pal.dim } else { pal.border_strong },
            );
            if g.dragged() {
                drag = (drag + g.drag_delta().y).max(-8.0);
            } else if g.drag_stopped() {
                let vel = ui.input(|i| i.pointer.velocity().y);
                if drag > h * 0.28 || vel > 900.0 {
                    dismissed = true;
                }
            } else if drag != 0.0 && open {
                // spring back
                let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
                drag *= (-dt / 0.06).exp();
                if drag.abs() < 0.5 {
                    drag = 0.0;
                }
                ctx.request_repaint();
            }
            let inner = Rect::from_min_max(
                pos2(rect.left() + 20.0, rect.top() + 30.0),
                pos2(rect.right() - 20.0, rect.top() + 30.0 + max_h - 30.0),
            );
            let r = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.set_opacity(t.max(0.3));
                egui::ScrollArea::vertical().id_salt(("sheet-scroll", id)).max_height(max_h - 30.0 - safe.bottom as f32 - 16.0).show(ui, |ui| {
                    add(ui);
                });
            });
            let want = r.response.rect.height() + 30.0 + safe.bottom as f32 + 18.0;
            if (want - h).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(h_id, want));
                ctx.request_repaint();
            }
        });
    if dismissed {
        // continue the slide from where the finger left it
        drag = 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(drag_id, drag));
    dismissed
}

/// A row in a phone action sheet. Returns the response for the full-width row.
pub fn sheet_row(ui: &mut egui::Ui, pal: &Palette, icon: crate::icons::Icon, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    let t = widgets::hover_t(ui, resp.id, resp.is_pointer_button_down_on() || resp.hovered());
    ui.painter().rect_filled(rect, CornerRadius::same(12), alpha(pal.hover, t));
    crate::icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(18.0, 18.0)),
        icon,
        pal.text,
    );
    ui.painter().text(
        pos2(rect.left() + 48.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(16.0),
        pal.text,
    );
    resp
}
