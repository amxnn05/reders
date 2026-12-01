//! Small custom widgets with motion: buttons, segmented controls, switches, stars.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};

use crate::fonts::fam;
use crate::icons::{self, Icon};
use crate::theme::{alpha, lerp_color, Palette};
use crate::util::{ease_out_cubic, reduced_motion};

#[derive(Clone, Copy)]
struct AnimState {
    from: f32,
    to: f32,
    start: f64,
}

/// Animate towards `target` with an ease-out curve; retargets smoothly mid-flight.
pub fn smooth(ctx: &egui::Context, id: Id, target: f32, dur: f32) -> f32 {
    if reduced_motion() || dur <= 0.0 {
        ctx.data_mut(|d| d.insert_temp(id, AnimState { from: target, to: target, start: 0.0 }));
        return target;
    }
    let now = ctx.input(|i| i.time);
    let st = ctx.data_mut(|d| d.get_temp::<AnimState>(id));
    let eval = |s: &AnimState| {
        let t = ((now - s.start) as f32 / dur).clamp(0.0, 1.0);
        s.from + (s.to - s.from) * ease_out_cubic(t)
    };
    let st = match st {
        None => {
            let s = AnimState { from: target, to: target, start: now - dur as f64 };
            ctx.data_mut(|d| d.insert_temp(id, s));
            s
        }
        Some(s) if (s.to - target).abs() > 1e-4 => {
            let ns = AnimState { from: eval(&s), to: target, start: now };
            ctx.data_mut(|d| d.insert_temp(id, ns));
            ns
        }
        Some(s) => s,
    };
    if now - st.start < dur as f64 {
        ctx.request_repaint();
    }
    eval(&st)
}

pub fn hover_t(ui: &Ui, id: Id, hovered: bool) -> f32 {
    smooth(ui.ctx(), id.with("hover"), if hovered { 1.0 } else { 0.0 }, 0.16)
}

pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str, active: bool) -> Response {
    icon_button_sized(ui, pal, icon, tip, active, 32.0)
}

pub fn icon_button_sized(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str, active: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let t = hover_t(ui, resp.id, resp.hovered());
    let press = smooth(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 0.1);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if active { pal.active } else { alpha(pal.hover, t) };
        let r = rect.shrink(press * 1.5);
        p.rect_filled(r, CornerRadius::same(8), bg);
        let col = if active { pal.text } else { lerp_color(pal.dim, pal.text, t) };
        icons::paint(p, Rect::from_center_size(r.center(), vec2(size * 0.56, size * 0.56)), icon, col);
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Solid black (or white in dark mode) pill button.
pub fn primary_button(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    let font = FontId::new(14.0, fam("ui-bold"));
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, pal.inverse);
    let size = vec2(galley.size().x + 36.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let t = hover_t(ui, resp.id, resp.hovered());
    let press = smooth(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 0.1);
    if ui.is_rect_visible(rect) {
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * press));
        let fill = lerp_color(pal.text, pal.dim, t * 0.25);
        ui.painter().rect_filled(r, CornerRadius::same(19), fill);
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, pal.inverse);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Outlined button with optional icon.
pub fn ghost_button(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, text: &str) -> Response {
    let font = FontId::proportional(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, pal.text);
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let size = vec2(galley.size().x + 28.0 + icon_w, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let t = hover_t(ui, resp.id, resp.hovered());
    let press = smooth(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 0.1);
    if ui.is_rect_visible(rect) {
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * press));
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(17), alpha(pal.hover, t));
        p.rect_stroke(r, CornerRadius::same(17), Stroke::new(1.0_f32, lerp_color(pal.border, pal.border_strong, t)), StrokeKind::Inside);
        let mut x = r.left() + 14.0;
        if let Some(ic) = icon {
            icons::paint(p, Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(16.0, 16.0)), ic, pal.text);
            x += icon_w;
        }
        p.galley(pos2(x, r.center().y - galley.size().y / 2.0), galley, pal.text);
    }
    resp
}

/// Text-only button used in lists and menus.
pub fn text_button(ui: &mut Ui, pal: &Palette, text: &str, size: f32, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(4.0, 4.0), Sense::click());
    let t = hover_t(ui, resp.id, resp.hovered());
    let c = lerp_color(color, pal.text, t);
    ui.painter().galley(rect.min + vec2(2.0, 2.0), galley, c);
    if t > 0.01 {
        let y = rect.bottom() - 1.0;
        let w = rect.width() * t;
        ui.painter().line_segment([pos2(rect.left(), y), pos2(rect.left() + w, y)], Stroke::new(1.0_f32, alpha(pal.text, t)));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Segmented control with a sliding thumb.
pub fn segmented(ui: &mut Ui, pal: &Palette, id: Id, selected: &mut usize, labels: &[&str], width: f32) -> bool {
    let h = 32.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let n = labels.len().max(1);
    let seg_w = (width - 4.0) / n as f32;
    let x = smooth(ui.ctx(), id.with("seg"), *selected as f32, 0.25);
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(9), pal.hover);
    let thumb = Rect::from_min_size(pos2(rect.left() + 2.0 + x * seg_w, rect.top() + 2.0), vec2(seg_w, h - 4.0));
    p.rect_filled(thumb, CornerRadius::same(7), pal.surface);
    p.rect_stroke(thumb, CornerRadius::same(7), Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
    let mut changed = false;
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 2.0 + i as f32 * seg_w, rect.top()), vec2(seg_w, h));
        let resp = ui.interact(r, id.with(i), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        let active = (x - i as f32).abs() < 0.5;
        let c = if active { pal.text } else if resp.hovered() { lerp_color(pal.dim, pal.text, 0.5) } else { pal.dim };
        p.text(r.center(), Align2::CENTER_CENTER, *l, FontId::proportional(13.0), c);
    }
    changed
}

/// iOS-style switch, in monochrome.
pub fn switch(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = smooth(ui.ctx(), resp.id, if *on { 1.0 } else { 0.0 }, 0.2);
    let p = ui.painter();
    let track = lerp_color(pal.border_strong, pal.text, t);
    p.rect_filled(rect, CornerRadius::same(11), track);
    let knob_x = rect.left() + 11.0 + t * (rect.width() - 22.0);
    p.circle_filled(pos2(knob_x, rect.center().y), 8.5, pal.inverse);
    resp
}

/// Labeled row: text on the left, control on the right.
/// A settings line: title + subtitle on the left, a control on the right.
/// On the phone the text wraps beside small controls, and wide controls
/// (segmented, sliders) drop onto their own line below the text.
pub fn setting_row(ui: &mut Ui, pal: &Palette, title: &str, sub: &str, add: impl FnOnce(&mut Ui)) {
    if !crate::platform::mobile() {
        // Desktop: the original single-line layout.
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(title).size(14.0).color(pal.text));
                if !sub.is_empty() {
                    ui.label(egui::RichText::new(sub).size(12.0).color(pal.dim));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
        });
        return;
    }
    let key = ui.id().with(("setting-row-w", title));
    let ctrl_w: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(56.0);
    let avail = ui.available_width();
    let text = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(egui::RichText::new(title).size(14.0).color(pal.text));
        if !sub.is_empty() {
            ui.label(egui::RichText::new(sub).size(12.0).color(pal.dim));
        }
    };
    let measured = if avail - ctrl_w < 170.0 {
        ui.vertical(|ui| {
            text(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| add(ui)).response.rect.width()
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            let tw = (avail - ctrl_w - 16.0).max(80.0);
            ui.allocate_ui_with_layout(vec2(tw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(tw);
                text(ui);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add).response.rect.width()
        })
        .inner
    };
    // Remember the control's width (only shrinks/grows when it actually changes).
    if (measured - ctrl_w).abs() > 1.0 && measured < avail - 4.0 {
        ui.data_mut(|d| d.insert_temp(key, measured));
        ui.ctx().request_repaint();
    }
}

pub fn stars(ui: &mut Ui, pal: &Palette, rating: &mut u8, size: f32) -> bool {
    let mut changed = false;
    let (rect, resp) = ui.allocate_exact_size(vec2(size * 5.0 + 16.0, size), Sense::click());
    let hover_val = resp
        .hover_pos()
        .map(|p| (((p.x - rect.left()) / (size + 4.0)).floor() as i32 + 1).clamp(1, 5) as u8);
    if resp.clicked() {
        if let Some(v) = hover_val {
            *rating = if *rating == v { 0 } else { v };
            changed = true;
        }
    }
    let shown = hover_val.unwrap_or(*rating);
    for i in 0..5u8 {
        let c = pos2(rect.left() + size / 2.0 + i as f32 * (size + 4.0), rect.center().y);
        let filled = i < shown;
        let col = if hover_val.is_some() && filled { pal.dim } else if filled { pal.text } else { pal.faint };
        let pop = smooth(ui.ctx(), resp.id.with(i), if filled { 1.0 } else { 0.0 }, 0.25);
        icons::star(ui.painter(), c, size * 0.45 * (0.9 + 0.1 * pop), filled, col);
    }
    changed
}

pub fn progress_line(ui: &Ui, pal: &Palette, rect: Rect, frac: f32, id: Id) {
    let f = smooth(ui.ctx(), id, frac.clamp(0.0, 1.0), 0.5);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), pal.border);
    if f > 0.0 {
        let r = Rect::from_min_size(rect.min, vec2(rect.width() * f, rect.height()));
        p.rect_filled(r, CornerRadius::same(2), pal.text);
    }
}

pub fn spinner(ui: &Ui, center: egui::Pos2, radius: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let start = t * 5.0;
    let sweep = 1.2 + (t * 2.2).sin() * 0.8;
    let pts: Vec<_> = (0..=24)
        .map(|i| {
            let a = start + sweep * 1.6 * i as f32 / 24.0;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    ui.painter().add(egui::Shape::line(pts, Stroke::new(2.0_f32, color)));
    ui.ctx().request_repaint();
}

/// Search field with icon and animated focus ring.
pub fn search_field(ui: &mut Ui, pal: &Palette, text: &mut String, hint: &str, width: f32, id: Id) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let t = smooth(ui.ctx(), id.with("focus"), if focused { 1.0 } else { 0.0 }, 0.18);
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(17), lerp_color(pal.hover, pal.surface, t));
    p.rect_stroke(
        rect,
        CornerRadius::same(17),
        Stroke::new(1.0_f32, lerp_color(pal.hover, pal.border_strong, t)),
        StrokeKind::Inside,
    );
    icons::paint(&p, Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0)), crate::icons::Icon::Search, pal.dim);
    let inner = Rect::from_min_max(pos2(rect.left() + 32.0, rect.top() + 2.0), pos2(rect.right() - 28.0, rect.bottom() - 2.0));
    let resp = ui
        .scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.centered_and_justified(|ui| {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .hint_text(egui::RichText::new(hint).color(pal.faint))
                        .frame(false)
                        .vertical_align(egui::Align::Center)
                        .desired_width(inner.width()),
                )
            })
            .inner
        })
        .inner;
    if !text.is_empty() {
        let cr = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
        let c = ui.interact(cr, id.with("clear"), Sense::click());
        icons::paint(&p, cr.shrink(3.0), crate::icons::Icon::Close, if c.hovered() { pal.text } else { pal.dim });
        if c.clicked() {
            text.clear();
        }
    }
    resp
}

/// Draw a book cover (texture or typographic placeholder) into `rect`.
pub fn paint_cover(
    ui: &Ui,
    pal: &Palette,
    rect: Rect,
    tex: Option<(&egui::TextureHandle, f32)>,
    title: &str,
    author: &str,
    radius: u8,
) {
    let p = ui.painter();
    match tex {
        Some((t, a)) => {
            if a < 1.0 {
                placeholder(ui, pal, rect, title, author, radius, 1.0 - a);
            }
            let img_size = t.size_vec2();
            // cover-fit the image into rect
            let ra = rect.width() / rect.height();
            let ia = img_size.x / img_size.y.max(1.0);
            let uv = if ia > ra {
                let w = ra / ia;
                Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
            } else {
                let h = ia / ra;
                Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
            };
            let mut mesh = egui::Mesh::with_texture(t.id());
            mesh.add_rect_with_uv(rect, uv, Color32::WHITE.gamma_multiply(a));
            if radius == 0 {
                p.add(mesh);
            } else {
                p.add(egui::epaint::RectShape::filled(rect, CornerRadius::same(radius), Color32::WHITE.gamma_multiply(a)).with_texture(t.id(), uv));
            }
            p.rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0_f32, alpha(pal.text, 0.08)), StrokeKind::Inside);
        }
        None => placeholder(ui, pal, rect, title, author, radius, 1.0),
    }
}

fn placeholder(ui: &Ui, pal: &Palette, rect: Rect, title: &str, author: &str, radius: u8, a: f32) {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(radius), alpha(pal.surface, a));
    p.rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0_f32, alpha(pal.border_strong, a)), StrokeKind::Inside);
    let inner = rect.shrink(rect.width() * 0.1);
    let fs = (rect.width() / 8.0).clamp(9.0, 26.0);
    let galley = ui.painter().layout(
        title.to_string(),
        FontId::new(fs, fam("serif")),
        alpha(pal.text, a),
        inner.width(),
    );
    let top = inner.top() + inner.height() * 0.12;
    p.galley(pos2(inner.center().x - galley.size().x / 2.0, top), galley.clone(), alpha(pal.text, a));
    let ly = top + galley.size().y + fs * 0.6;
    p.line_segment(
        [pos2(inner.center().x - fs, ly), pos2(inner.center().x + fs, ly)],
        Stroke::new(1.0_f32, alpha(pal.dim, a)),
    );
    if !author.is_empty() && rect.height() > 80.0 {
        let ag = ui.painter().layout(
            author.to_string(),
            FontId::proportional((fs * 0.55).max(8.0)),
            alpha(pal.dim, a),
            inner.width(),
        );
        p.galley(pos2(inner.center().x - ag.size().x / 2.0, inner.bottom() - ag.size().y), ag, alpha(pal.dim, a));
    }
}

pub fn shadow(ui: &Ui, pal: &Palette, rect: Rect, lift: f32, radius: u8) {
    if lift <= 0.01 {
        return;
    }
    let s = egui::epaint::Shadow {
        offset: [0, (4.0 + 8.0 * lift) as i8],
        blur: (10.0 + 18.0 * lift) as u8,
        spread: 0,
        color: alpha(pal.shadow, lift),
    };
    ui.painter().add(s.as_shape(rect, CornerRadius::same(radius)));
}

pub fn section_title(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).size(12.0).color(pal.faint));
}

/// Paint into a child Ui that does not take layout space (used for opacity/offset effects).
pub fn paint_scope<R>(ui: &mut Ui, rect: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    f(&mut child)
}
