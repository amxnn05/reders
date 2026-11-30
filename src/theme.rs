//! Monochrome palette, interpolated between light and dark for smooth theme changes.

use eframe::egui::{self, Color32, CornerRadius, FontId, Shadow, Stroke, TextStyle, Visuals};

use crate::fonts::fam;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub highlight: Color32,
    pub shadow: Color32,
    pub inverse: Color32,
    pub dark: f32,
}

fn g(v: u8) -> Color32 {
    Color32::from_rgb(v, v, v)
}

impl Palette {
    pub fn light() -> Self {
        Palette {
            bg: g(250),
            surface: g(255),
            hover: g(240),
            active: g(229),
            border: g(229),
            border_strong: g(200),
            text: g(10),
            dim: g(110),
            faint: g(165),
            highlight: g(226),
            shadow: Color32::from_black_alpha(22),
            inverse: g(250),
            dark: 0.0,
        }
    }
    pub fn dark() -> Self {
        Palette {
            bg: g(9),
            surface: g(16),
            hover: g(26),
            active: g(36),
            border: g(34),
            border_strong: g(60),
            text: g(242),
            dim: g(158),
            faint: g(95),
            highlight: g(46),
            shadow: Color32::from_black_alpha(140),
            inverse: g(9),
            dark: 1.0,
        }
    }
    pub fn lerp(t: f32) -> Self {
        let a = Self::light();
        let b = Self::dark();
        let l = |x: Color32, y: Color32| lerp_color(x, y, t);
        Palette {
            bg: l(a.bg, b.bg),
            surface: l(a.surface, b.surface),
            hover: l(a.hover, b.hover),
            active: l(a.active, b.active),
            border: l(a.border, b.border),
            border_strong: l(a.border_strong, b.border_strong),
            text: l(a.text, b.text),
            dim: l(a.dim, b.dim),
            faint: l(a.faint, b.faint),
            highlight: l(a.highlight, b.highlight),
            shadow: l(a.shadow, b.shadow),
            inverse: l(a.inverse, b.inverse),
            dark: t,
        }
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut style = (*ctx.style()).clone();
    let mut v = if p.dark > 0.5 { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.hover;
    v.code_bg_color = p.hover;
    v.override_text_color = Some(p.text);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_shadow = Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: p.shadow,
    };
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = p.highlight;
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    v.hyperlink_color = p.text;
    v.text_cursor.stroke = Stroke::new(1.5_f32, p.text);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.striped = false;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let w = &mut v.widgets;
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = CornerRadius::same(8);
        s.expansion = 0.0;
    }
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.inactive.bg_fill = p.active;
    w.inactive.weak_bg_fill = p.hover;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.hovered.bg_fill = p.border_strong;
    w.hovered.weak_bg_fill = p.active;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);

    w.active.bg_fill = p.text;
    w.active.weak_bg_fill = p.border_strong;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.text);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);

    w.open.bg_fill = p.hover;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);

    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.slider_rail_height = 4.0;
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.scroll.bar_width = 6.0;
    style.scroll_animation = egui::style::ScrollAnimation::new(2600.0, egui::Rangef::new(0.2, 0.45));
    style.animation_time = if crate::util::reduced_motion() { 0.0 } else { 0.18 };
    style.interaction.selectable_labels = false;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, fam("ui-bold"))),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    ctx.set_style(style);
}
