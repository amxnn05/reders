//! "Liquid glass": a real backdrop blur for floating surfaces.
//!
//! egui cannot read what is behind a shape, so this hooks into egui_glow with a
//! paint callback: it copies the framebuffer under the surface, blurs it on the
//! GPU (downsampled, separable Gaussian, two iterations), and draws it back
//! through a rounded-rect mask with a lens-like bend at the rim. Highlights and
//! borders are then drawn on top with ordinary egui shapes.
//! If shaders are unavailable it falls back to a translucent fill.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Mesh, Painter, Rect, Shape, Stroke, StrokeKind};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

use crate::theme::{alpha, Palette};

static BROKEN: AtomicBool = AtomicBool::new(false);

struct Target {
    tex: glow::Texture,
    fbo: glow::Framebuffer,
    w: i32,
    h: i32,
}

struct Gl {
    blur: glow::Program,
    comp: glow::Program,
    vao: glow::VertexArray,
    src: glow::Texture,
    a: Option<Target>,
    b: Option<Target>,
}

thread_local! {
    static STATE: RefCell<Option<Gl>> = const { RefCell::new(None) };
}

const VS: &str = r#"
out vec2 v_uv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// 9-tap Gaussian using linear filtering (5 fetches).
const BLUR_FS: &str = r#"
uniform sampler2D u_tex;
uniform vec2 u_dir;
in vec2 v_uv;
out vec4 o_color;
void main() {
    vec4 c = texture(u_tex, v_uv) * 0.2270270270;
    c += (texture(u_tex, v_uv + u_dir * 1.3846153846) + texture(u_tex, v_uv - u_dir * 1.3846153846)) * 0.3162162162;
    c += (texture(u_tex, v_uv + u_dir * 3.2307692308) + texture(u_tex, v_uv - u_dir * 3.2307692308)) * 0.0702702703;
    o_color = c;
}
"#;

const COMP_FS: &str = r#"
uniform sampler2D u_tex;   // sharp backdrop
uniform sampler2D u_blur;  // lightly blurred backdrop
uniform float u_frost;     // 0 = clear, 1 = fully frosted
uniform vec4 u_map;     // xy: offset, zw: scale from surface uv to blurred-texture uv
uniform vec2 u_size;    // surface size in pixels
uniform float u_radius; // corner radius in pixels
uniform vec4 u_tint;    // rgb tint (gamma space), a = amount
uniform float u_bend;   // rim refraction strength
uniform float u_zoom;   // < 1 magnifies what is behind (a lens)
in vec2 v_uv;
out vec4 o_color;
void main() {
    vec2 px = v_uv * u_size;
    vec2 h = u_size * 0.5;
    vec2 q = abs(px - h) - (h - vec2(u_radius));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - u_radius;
    float mask = clamp(0.5 - d, 0.0, 1.0);
    // 0 inside, rising to 1 at the rim: the glass thickens and bends light there.
    float rim = clamp(1.0 + d / max(u_radius * 0.85, 1.0), 0.0, 1.0);
    rim = rim * rim * rim;
    // Surface normal of the rounded rect: from the nearest point on its inner core.
    vec2 core = clamp(px, vec2(u_radius), u_size - vec2(u_radius));
    vec2 dv = px - core;
    vec2 n = length(dv) > 0.001 ? normalize(dv) : vec2(0.0);
    // Light bends toward the middle near the rim (a convex drop), by up to
    // u_bend * radius pixels; the core is magnified by u_zoom.
    vec2 uv = 0.5 + (v_uv - 0.5) * u_zoom - n * rim * u_bend * u_radius / u_size;
    // Faint static ripple: the tiny waviness of real glass.
    vec2 ripple = vec2(sin(px.y * 0.12 + px.x * 0.03), cos(px.x * 0.10 - px.y * 0.04)) * 0.45 / u_size;
    vec2 tuv = u_map.xy + (uv + ripple) * u_map.zw;
    vec3 c = mix(texture(u_tex, tuv).rgb, texture(u_blur, tuv).rgb, u_frost);
    c = mix(c, u_tint.rgb, u_tint.a);
    c += rim * 0.06;
    o_color = vec4(c * mask, mask);
}
"#;

unsafe fn program(gl: &glow::Context, fs: &str) -> Result<glow::Program, String> {
    let ver = egui_glow::ShaderVersion::get(gl);
    if !ver.is_new_shader_interface() {
        return Err("old GLSL".into());
    }
    let header = format!("{}precision highp float;\n", ver.version_declaration());
    let header = if ver.is_embedded() { header } else { ver.version_declaration().to_string() };
    let prog = gl.create_program()?;
    let mut shaders = vec![];
    for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, fs)] {
        let sh = gl.create_shader(kind)?;
        gl.shader_source(sh, &format!("{header}{src}"));
        gl.compile_shader(sh);
        if !gl.get_shader_compile_status(sh) {
            return Err(gl.get_shader_info_log(sh));
        }
        gl.attach_shader(prog, sh);
        shaders.push(sh);
    }
    gl.link_program(prog);
    for sh in shaders {
        gl.detach_shader(prog, sh);
        gl.delete_shader(sh);
    }
    if !gl.get_program_link_status(prog) {
        return Err(gl.get_program_info_log(prog));
    }
    Ok(prog)
}

unsafe fn texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    let t = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(t));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    Ok(t)
}

unsafe fn target(gl: &glow::Context, slot: &mut Option<Target>, w: i32, h: i32) -> Result<(), String> {
    if let Some(t) = slot {
        if t.w == w && t.h == h {
            return Ok(());
        }
        gl.delete_texture(t.tex);
        gl.delete_framebuffer(t.fbo);
        *slot = None;
    }
    let tex = texture(gl)?;
    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
    let fbo = gl.create_framebuffer()?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
        return Err("incomplete framebuffer".into());
    }
    *slot = Some(Target { tex, fbo, w, h });
    Ok(())
}

unsafe fn init(gl: &glow::Context) -> Result<Gl, String> {
    Ok(Gl {
        blur: program(gl, BLUR_FS)?,
        comp: program(gl, COMP_FS)?,
        vao: gl.create_vertex_array()?,
        src: texture(gl)?,
        a: None,
        b: None,
    })
}

#[derive(Clone, Copy)]
struct Params {
    radius: f32,
    tint: [f32; 4],
    bend: f32,
    zoom: f32,
    /// 0 = clear like water, 1 = frosted. Values in between give a light frost.
    frost: f32,
    /// true = a light blur (small radius) instead of the heavy frosted one
    light: bool,
}

unsafe fn blur_passes(gl: &glow::Context, s: &mut Gl, rw: i32, rh: i32, light: bool) -> Result<glow::Texture, String> {
    let div = if light { 2 } else { 4 };
    let (bw, bh) = ((rw / div).max(2), (rh / div).max(2));
    target(gl, &mut s.a, bw, bh)?;
    target(gl, &mut s.b, bw, bh)?;
    let (a, b) = (s.a.as_ref().unwrap(), s.b.as_ref().unwrap());
    gl.use_program(Some(s.blur));
    let u_tex = gl.get_uniform_location(s.blur, "u_tex");
    let u_dir = gl.get_uniform_location(s.blur, "u_dir");
    gl.uniform_1_i32(u_tex.as_ref(), 0);
    gl.viewport(0, 0, bw, bh);
    let all: [(glow::Texture, &Target, [f32; 2]); 4] = [
        (s.src, a, [1.0 / bw as f32, 0.0]),
        (a.tex, b, [0.0, 1.0 / bh as f32]),
        (b.tex, a, [1.6 / bw as f32, 0.0]),
        (a.tex, b, [0.0, 1.6 / bh as f32]),
    ];
    let passes = if light { &all[..2] } else { &all[..] };
    for &(from, to, dir) in passes {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(to.fbo));
        gl.bind_texture(glow::TEXTURE_2D, Some(from));
        gl.uniform_2_f32(u_dir.as_ref(), dir[0], dir[1]);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }
    Ok(b.tex)
}

unsafe fn render(info: &egui::PaintCallbackInfo, gl: &glow::Context, p: Params) -> Result<(), String> {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.is_none() {
            *st = Some(init(gl)?);
        }
        let s = st.as_mut().unwrap();
        let vp = info.viewport_in_pixels();
        let [sw, sh] = [info.screen_size_px[0] as i32, info.screen_size_px[1] as i32];
        let ppp = info.pixels_per_point;
        // Copy a margin around the surface so the blur and rim bend have context.
        let m = (20.0 * ppp) as i32;
        let x0 = (vp.left_px - m).max(0);
        let y0 = (vp.from_bottom_px - m).max(0);
        let x1 = (vp.left_px + vp.width_px + m).min(sw);
        let y1 = (vp.from_bottom_px + vp.height_px + m).min(sh);
        let (rw, rh) = (x1 - x0, y1 - y0);
        if rw < 4 || rh < 4 || vp.width_px < 2 || vp.height_px < 2 {
            return Ok(());
        }
        let prev_fb = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
        let prev_fb = std::num::NonZeroU32::new(prev_fb as u32).map(glow::NativeFramebuffer);

        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(s.src));
        gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB, x0, y0, rw, rh, 0);

        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.bind_vertex_array(Some(s.vao));
        let blurred = if p.frost > 0.0 { blur_passes(gl, s, rw, rh, p.light)? } else { s.src };

        // Composite back into the surface's rect.
        gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fb);
        gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
        let clip = info.clip_rect_in_pixels();
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px, clip.height_px);
        gl.enable(glow::BLEND);
        gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        gl.use_program(Some(s.comp));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(blurred));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(s.src));
        let loc = |n: &str| gl.get_uniform_location(s.comp, n);
        gl.uniform_1_i32(loc("u_tex").as_ref(), 0);
        gl.uniform_1_i32(loc("u_blur").as_ref(), 1);
        gl.uniform_1_f32(loc("u_frost").as_ref(), p.frost);
        gl.uniform_4_f32(
            loc("u_map").as_ref(),
            (vp.left_px - x0) as f32 / rw as f32,
            (vp.from_bottom_px - y0) as f32 / rh as f32,
            vp.width_px as f32 / rw as f32,
            vp.height_px as f32 / rh as f32,
        );
        gl.uniform_2_f32(loc("u_size").as_ref(), vp.width_px as f32, vp.height_px as f32);
        gl.uniform_1_f32(loc("u_radius").as_ref(), p.radius * ppp);
        gl.uniform_4_f32(loc("u_tint").as_ref(), p.tint[0], p.tint[1], p.tint[2], p.tint[3]);
        gl.uniform_1_f32(loc("u_bend").as_ref(), p.bend);
        gl.uniform_1_f32(loc("u_zoom").as_ref(), p.zoom);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        Ok(())
    })
}

/// Paint a frosted, refracting glass slab. `tint` is mixed over the blurred backdrop.
fn paint(painter: &Painter, rect: Rect, p: Params) {
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        if let Err(e) = unsafe { render(&info, painter.gl(), p) } {
            log::warn!("glass disabled: {e}");
            BROKEN.store(true, Ordering::Relaxed);
        }
    });
    painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
}

fn tint4(tint: Color32, amount: f32) -> [f32; 4] {
    let f = |v: u8| v as f32 / 255.0;
    [f(tint.r()), f(tint.g()), f(tint.b()), amount]
}

/// Frosted glass: blurred backdrop. `bend` bends light at the rim; `zoom` < 1 magnifies.
#[allow(dead_code)]
pub fn backdrop(painter: &Painter, rect: Rect, radius: f32, tint: Color32, tint_amount: f32, bend: f32, zoom: f32) {
    let rect = Rect::from_min_max(rect.min.round(), rect.max.round());
    if BROKEN.load(Ordering::Relaxed) {
        painter.rect_filled(rect, CornerRadius::same(radius as u8), alpha(tint, (tint_amount + 0.35).min(0.94)));
        return;
    }
    paint(painter, rect, Params { radius, tint: tint4(tint, tint_amount), bend, zoom, frost: 1.0, light: false });
}

/// Liquid glass: a nearly clear material. What is behind stays readable, softened
/// by a light `frost` (0..1), with a faint ripple, and bent near the rim like a
/// thick lens; a light tint keeps text on top legible.
pub fn liquid(painter: &Painter, rect: Rect, radius: f32, tint: Color32, tint_amount: f32, bend: f32, frost: f32) {
    let rect = Rect::from_min_max(rect.min.round(), rect.max.round());
    if BROKEN.load(Ordering::Relaxed) {
        painter.rect_filled(rect, CornerRadius::same(radius as u8), alpha(tint, (tint_amount + 0.35).min(0.94)));
        return;
    }
    paint(painter, rect, Params { radius, tint: tint4(tint, tint_amount), bend, zoom: 1.0, frost, light: true });
}

/// A clear water drop: no blur and no tint; the backdrop is magnified by `zoom`
/// (< 1) and bent strongly near the rim.
pub fn lens(painter: &Painter, rect: Rect, radius: f32, zoom: f32, bend: f32, frost: f32) {
    let rect = Rect::from_min_max(rect.min.round(), rect.max.round());
    if BROKEN.load(Ordering::Relaxed) {
        return;
    }
    paint(painter, rect, Params { radius, tint: [1.0, 1.0, 1.0, 0.0], bend, zoom, frost, light: true });
}

/// Rim light and edges that sell the glass: a bright specular line along the
/// top, a softer one at the bottom, and a hairline border.
pub fn rim(painter: &Painter, pal: &Palette, rect: Rect, radius: f32, strength: f32) {
    let dark = pal.dark;
    let cr = CornerRadius::same(radius as u8);
    let hi = Color32::from_white_alpha((lerp(150.0, 210.0, dark) * strength) as u8);
    let edge = if dark > 0.5 { Color32::from_white_alpha((34.0 * strength) as u8) } else { Color32::from_black_alpha((26.0 * strength) as u8) };
    painter.rect_stroke(rect, cr, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    // Specular highlights: inner strokes clipped to the top / bottom bands.
    let top = painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + radius * 0.5)));
    top.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1.0_f32, alpha(hi, 0.38)), StrokeKind::Inside);
    let bottom = painter.with_clip_rect(Rect::from_min_max(pos2(rect.left(), rect.bottom() - radius * 0.35), rect.max));
    bottom.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1.0_f32, alpha(hi, 0.14)), StrokeKind::Inside);
    // A soft sheen across the upper half.
    let sheen = Rect::from_min_max(rect.min + vec2(radius * 0.5, 1.5), pos2(rect.right() - radius * 0.5, rect.center().y));
    let mut m = Mesh::default();
    let a = alpha(Color32::WHITE, lerp(0.07, 0.035, dark) * strength);
    m.colored_vertex(sheen.left_top(), a);
    m.colored_vertex(sheen.right_top(), a);
    m.colored_vertex(sheen.right_bottom(), Color32::TRANSPARENT);
    m.colored_vertex(sheen.left_bottom(), Color32::TRANSPARENT);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(m));
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
