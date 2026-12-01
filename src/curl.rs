//! Page curl for flip mode.
//!
//! Works on snapshots of the real page: a paint callback copies the rendered
//! page out of the framebuffer into a texture slot; later frames draw that
//! texture rolled around a cylinder (front, back flap with a faint mirror of
//! the print, shading and a cast shadow) over the page underneath.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Color32, Painter, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

static BROKEN: AtomicBool = AtomicBool::new(false);

/// Whether the GPU curl works here (otherwise flips fall back to a slide).
pub fn available() -> bool {
    !BROKEN.load(Ordering::Relaxed)
}

struct Gl {
    prog: glow::Program,
    vao: glow::VertexArray,
    slots: [glow::Texture; 2],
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

const FS: &str = r#"
uniform sampler2D u_curl;   // the page being turned
uniform sampler2D u_under;  // flat page underneath (if u_has_under)
uniform float u_has_under;
uniform vec2 u_size;        // pixels
uniform float u_fold;       // fold line x (pixels from the left) at mid height
uniform float u_tilt;       // fold x shift per pixel of y (slanted fold)
uniform float u_radius;     // curl radius in pixels
uniform vec3 u_paper;       // colour of the paper's back
in vec2 v_uv;
out vec4 o_color;
const float PI = 3.14159265;

vec3 page(sampler2D t, float x, float y) {
    return texture(t, vec2(x / u_size.x, 1.0 - y / u_size.y)).rgb;
}

void main() {
    vec2 p = vec2(v_uv.x, 1.0 - v_uv.y) * u_size;   // y down
    float W = u_size.x;
    float R = u_radius;
    float fx = u_fold + (p.y - u_size.y * 0.5) * u_tilt;
    float d = p.x - fx;
    vec4 under = vec4(0.0);
    if (u_has_under > 0.5) {
        under = vec4(texture(u_under, v_uv).rgb, 1.0);
    }
    vec4 o = under;
    if (d > R) {
        // Past the roll: the next page, darkened by the curl's shadow.
        float sh = exp(-(d - R) / (R * 1.4)) * 0.38;
        o = vec4(o.rgb * (1.0 - sh), max(o.a, sh));
    } else if (d >= 0.0) {
        // On the cylinder.
        float a = asin(clamp(d / R, 0.0, 1.0));
        float xf = fx + a * R;          // front of the paper
        float xb = fx + (PI - a) * R;   // back of the paper, rolled over the top
        if (xb < W) {
            vec3 print = page(u_curl, xb, p.y);
            vec3 back = mix(u_paper, print, 0.10);
            float shade = 0.80 + 0.20 * cos(a);
            o = vec4(back * shade, 1.0);
        } else if (xf < W) {
            float shade = 1.0 - 0.45 * pow(d / R, 2.0);
            o = vec4(page(u_curl, xf, p.y) * shade, 1.0);
        } else {
            float sh = 0.30 * (1.0 - d / R);
            o = vec4(o.rgb * (1.0 - sh), max(o.a, sh));
        }
    } else {
        // Flat part: either the page itself or the back flap lying on it.
        float xb = fx + PI * R - d;
        if (xb < W) {
            vec3 print = page(u_curl, xb, p.y);
            vec3 back = mix(u_paper, print, 0.10) * 0.95;
            // darker toward the roll, where the flap lifts
            back *= 1.0 - 0.10 * exp(d / (R * 1.5));
            o = vec4(back, 1.0);
        } else {
            vec3 front = page(u_curl, p.x, p.y);
            // soft shadow the flap casts onto the page near its edge
            float edge = 2.0 * fx - W + PI * R;
            float sh = 0.22 * exp(-max(p.x - edge, 0.0) / 18.0) * step(edge, p.x);
            front *= 1.0 - sh - 0.08 * exp(d / R);
            o = vec4(front, 1.0);
        }
    }
    o_color = vec4(o.rgb * o.a, o.a);
}
"#;

unsafe fn init(gl: &glow::Context) -> Result<Gl, String> {
    let ver = egui_glow::ShaderVersion::get(gl);
    if !ver.is_new_shader_interface() {
        return Err("old GLSL".into());
    }
    let header = if ver.is_embedded() {
        format!("{}precision highp float;\n", ver.version_declaration())
    } else {
        ver.version_declaration().to_string()
    };
    let prog = gl.create_program()?;
    let mut shaders = vec![];
    for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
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
    let mut slots = [gl.create_texture()?, gl.create_texture()?];
    for t in &mut slots {
        gl.bind_texture(glow::TEXTURE_2D, Some(*t));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    }
    Ok(Gl { prog, vao: gl.create_vertex_array()?, slots })
}

fn with_gl<R>(gl: &glow::Context, f: impl FnOnce(&Gl) -> Result<R, String>) -> Result<R, String> {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.is_none() {
            *st = Some(unsafe { init(gl)? });
        }
        f(st.as_ref().unwrap())
    })
}

fn report(r: Result<(), String>) {
    if let Err(e) = r {
        log::warn!("page curl disabled: {e}");
        BROKEN.store(true, Ordering::Relaxed);
    }
}

/// Snapshot what has been painted inside `rect` so far into texture `slot` (0 or 1).
pub fn capture(painter: &Painter, rect: Rect, slot: usize) {
    if !available() {
        return;
    }
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        let gl = painter.gl();
        report(with_gl(gl, |s| unsafe {
            let vp = info.viewport_in_pixels();
            if vp.width_px < 2 || vp.height_px < 2 {
                return Ok(());
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(s.slots[slot.min(1)]));
            gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB, vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px, 0);
            Ok(())
        }));
    });
    painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
}

/// Draw the snapshot in `curl_slot` turning over: the fold line sits at `fold`
/// (points from the left edge of `rect`), slanted by `tilt`. If `under_slot`
/// is set, that snapshot is drawn flat beneath it (turning back to an earlier page).
pub fn draw(painter: &Painter, rect: Rect, curl_slot: usize, under_slot: Option<usize>, fold: f32, tilt: f32, radius: f32, paper: Color32) {
    if !available() {
        return;
    }
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        let gl = painter.gl();
        report(with_gl(gl, |s| unsafe {
            let vp = info.viewport_in_pixels();
            let ppp = info.pixels_per_point;
            gl.disable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(s.prog));
            gl.bind_vertex_array(Some(s.vao));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(s.slots[under_slot.unwrap_or(0).min(1)]));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(s.slots[curl_slot.min(1)]));
            let loc = |n: &str| gl.get_uniform_location(s.prog, n);
            gl.uniform_1_i32(loc("u_curl").as_ref(), 0);
            gl.uniform_1_i32(loc("u_under").as_ref(), 1);
            gl.uniform_1_f32(loc("u_has_under").as_ref(), if under_slot.is_some() { 1.0 } else { 0.0 });
            gl.uniform_2_f32(loc("u_size").as_ref(), vp.width_px as f32, vp.height_px as f32);
            gl.uniform_1_f32(loc("u_fold").as_ref(), fold * ppp);
            gl.uniform_1_f32(loc("u_tilt").as_ref(), tilt);
            gl.uniform_1_f32(loc("u_radius").as_ref(), radius * ppp);
            let f = |v: u8| v as f32 / 255.0;
            gl.uniform_3_f32(loc("u_paper").as_ref(), f(paper.r()), f(paper.g()), f(paper.b()));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            Ok(())
        }));
    });
    painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
}
