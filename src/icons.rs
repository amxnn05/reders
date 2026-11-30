//! Hand-drawn line icons, so the UI never depends on icon fonts.

use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum Icon {
    Search,
    Grid,
    List,
    Plus,
    Settings,
    Stats,
    Books,
    Back,
    Toc,
    Bookmark,
    BookmarkFilled,
    Note,
    Fullscreen,
    Close,
    Heart,
    HeartFilled,
    Folder,
    Trash,
    Edit,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Sun,
    Moon,
    Check,
    Clock,
    Sort,
    Collection,
    Tag,
    Text,
    External,
    Command,
    Highlight,
    Minus,
}

fn pt(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + r.width() * x, r.top() + r.height() * y)
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), vec2(s, s));
    let w = (s / 12.0).clamp(1.3, 2.0);
    let st = Stroke::new(w, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(r, x, y)).collect(), st));
    };
    let seg = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([pt(r, a.0, a.1), pt(r, b.0, b.1)], st);
    };
    match icon {
        Icon::Search => {
            p.circle_stroke(pt(r, 0.44, 0.44), s * 0.24, st);
            seg((0.62, 0.62), (0.82, 0.82));
        }
        Icon::Grid => {
            for (x, y) in [(0.2, 0.2), (0.56, 0.2), (0.2, 0.56), (0.56, 0.56)] {
                p.rect_stroke(
                    Rect::from_min_size(pt(r, x, y), vec2(s * 0.24, s * 0.24)),
                    2.0,
                    st,
                    StrokeKind::Middle,
                );
            }
        }
        Icon::List => {
            for y in [0.28, 0.5, 0.72] {
                seg((0.2, y), (0.8, y));
            }
        }
        Icon::Plus => {
            seg((0.5, 0.2), (0.5, 0.8));
            seg((0.2, 0.5), (0.8, 0.5));
        }
        Icon::Minus => seg((0.25, 0.5), (0.75, 0.5)),
        Icon::Settings => {
            let c = pt(r, 0.5, 0.5);
            p.circle_stroke(c, s * 0.13, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * s * 0.24, c + d * s * 0.34], Stroke::new(w * 1.3, color));
            }
            p.circle_stroke(c, s * 0.25, st);
        }
        Icon::Stats => {
            seg((0.25, 0.8), (0.25, 0.5));
            seg((0.5, 0.8), (0.5, 0.22));
            seg((0.75, 0.8), (0.75, 0.62));
        }
        Icon::Books => {
            p.rect_stroke(
                Rect::from_min_max(pt(r, 0.18, 0.2), pt(r, 0.38, 0.8)),
                1.5,
                st,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(r, 0.42, 0.2), pt(r, 0.6, 0.8)),
                1.5,
                st,
                StrokeKind::Middle,
            );
            line(&[(0.64, 0.26), (0.8, 0.22), (0.86, 0.76), (0.7, 0.8), (0.64, 0.26)]);
        }
        Icon::Back | Icon::ChevronLeft => {
            line(&[(0.6, 0.24), (0.34, 0.5), (0.6, 0.76)]);
            if icon == Icon::Back {
                seg((0.36, 0.5), (0.8, 0.5));
            }
        }
        Icon::ChevronRight => line(&[(0.4, 0.24), (0.66, 0.5), (0.4, 0.76)]),
        Icon::ChevronDown => line(&[(0.26, 0.4), (0.5, 0.64), (0.74, 0.4)]),
        Icon::Toc => {
            for (y, x) in [(0.28, 0.2), (0.5, 0.32), (0.72, 0.32)] {
                p.circle_filled(pt(r, x - 0.06, y), w * 0.8, color);
                seg((x + 0.04, y), (0.82, y));
            }
        }
        Icon::Bookmark | Icon::BookmarkFilled => {
            let pts: Vec<Pos2> = [(0.28, 0.16), (0.72, 0.16), (0.72, 0.84), (0.5, 0.66), (0.28, 0.84)]
                .iter()
                .map(|&(x, y)| pt(r, x, y))
                .collect();
            if icon == Icon::BookmarkFilled {
                p.add(Shape::convex_polygon(pts[..4].to_vec(), color, Stroke::NONE));
                p.add(Shape::convex_polygon(
                    vec![pts[0], pts[3], pts[4]],
                    color,
                    Stroke::NONE,
                ));
            }
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Note => {
            line(&[(0.22, 0.18), (0.62, 0.18), (0.78, 0.34), (0.78, 0.82), (0.22, 0.82), (0.22, 0.18)]);
            seg((0.34, 0.48), (0.66, 0.48));
            seg((0.34, 0.64), (0.58, 0.64));
        }
        Icon::Highlight => {
            line(&[(0.3, 0.7), (0.62, 0.22), (0.78, 0.34), (0.46, 0.8), (0.3, 0.7)]);
            seg((0.2, 0.86), (0.8, 0.86));
        }
        Icon::Fullscreen => {
            line(&[(0.2, 0.38), (0.2, 0.2), (0.38, 0.2)]);
            line(&[(0.62, 0.2), (0.8, 0.2), (0.8, 0.38)]);
            line(&[(0.8, 0.62), (0.8, 0.8), (0.62, 0.8)]);
            line(&[(0.38, 0.8), (0.2, 0.8), (0.2, 0.62)]);
        }
        Icon::Close => {
            seg((0.26, 0.26), (0.74, 0.74));
            seg((0.74, 0.26), (0.26, 0.74));
        }
        Icon::Heart | Icon::HeartFilled => {
            let mut pts = Vec::new();
            for i in 0..=40 {
                let t = i as f32 / 40.0 * std::f32::consts::TAU;
                let x = 16.0 * t.sin().powi(3);
                let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                pts.push(pos2(
                    r.center().x + x / 36.0 * s,
                    r.center().y - y / 36.0 * s + s * 0.04,
                ));
            }
            if icon == Icon::HeartFilled {
                // fill with triangle fan (heart is not convex)
                let c = r.center() + vec2(0.0, s * 0.02);
                for wnd in pts.windows(2) {
                    p.add(Shape::convex_polygon(vec![c, wnd[0], wnd[1]], color, Stroke::NONE));
                }
            }
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Folder => {
            line(&[(0.16, 0.28), (0.4, 0.28), (0.48, 0.36), (0.84, 0.36), (0.84, 0.78), (0.16, 0.78), (0.16, 0.28)]);
        }
        Icon::Trash => {
            seg((0.2, 0.28), (0.8, 0.28));
            line(&[(0.4, 0.28), (0.42, 0.18), (0.58, 0.18), (0.6, 0.28)]);
            line(&[(0.28, 0.28), (0.32, 0.84), (0.68, 0.84), (0.72, 0.28)]);
        }
        Icon::Edit => {
            line(&[(0.22, 0.78), (0.26, 0.62), (0.64, 0.24), (0.76, 0.36), (0.38, 0.74), (0.22, 0.78)]);
        }
        Icon::Sun => {
            let c = pt(r, 0.5, 0.5);
            p.circle_stroke(c, s * 0.15, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * s * 0.26, c + d * s * 0.36], st);
            }
        }
        Icon::Moon => {
            let mut pts = Vec::new();
            for i in 0..=30 {
                let a = (-45.0 - i as f32 / 30.0 * 270.0f32).to_radians();
                pts.push(pt(r, 0.5, 0.5) + vec2(a.cos(), a.sin()) * s * 0.3);
            }
            for i in 1..30 {
                let a = (131.6 + i as f32 / 30.0 * 96.8f32).to_radians();
                pts.push(pt(r, 0.9, 0.5) + vec2(a.cos(), a.sin()) * s * 0.283);
            }
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Check => line(&[(0.22, 0.52), (0.42, 0.72), (0.78, 0.3)]),
        Icon::Clock => {
            p.circle_stroke(pt(r, 0.5, 0.5), s * 0.32, st);
            line(&[(0.5, 0.3), (0.5, 0.5), (0.64, 0.6)]);
        }
        Icon::Sort => {
            line(&[(0.3, 0.22), (0.3, 0.78)]);
            line(&[(0.18, 0.34), (0.3, 0.22), (0.42, 0.34)]);
            line(&[(0.7, 0.22), (0.7, 0.78)]);
            line(&[(0.58, 0.66), (0.7, 0.78), (0.82, 0.66)]);
        }
        Icon::Collection => {
            p.rect_stroke(
                Rect::from_min_max(pt(r, 0.2, 0.34), pt(r, 0.8, 0.8)),
                2.0,
                st,
                StrokeKind::Middle,
            );
            seg((0.26, 0.26), (0.74, 0.26));
            seg((0.32, 0.18), (0.68, 0.18));
        }
        Icon::Tag => {
            line(&[(0.2, 0.2), (0.52, 0.2), (0.82, 0.5), (0.52, 0.8), (0.2, 0.48), (0.2, 0.2)]);
            p.circle_filled(pt(r, 0.36, 0.36), w, color);
        }
        Icon::Text => {
            line(&[(0.14, 0.78), (0.34, 0.22), (0.54, 0.78)]);
            seg((0.21, 0.6), (0.47, 0.6));
            p.circle_stroke(pt(r, 0.72, 0.66), s * 0.12, st);
            seg((0.84, 0.5), (0.84, 0.78));
        }
        Icon::External => {
            line(&[(0.46, 0.22), (0.22, 0.22), (0.22, 0.78), (0.78, 0.78), (0.78, 0.54)]);
            seg((0.5, 0.5), (0.8, 0.2));
            line(&[(0.6, 0.2), (0.8, 0.2), (0.8, 0.4)]);
        }
        Icon::Command => {
            p.rect_stroke(
                Rect::from_min_max(pt(r, 0.18, 0.26), pt(r, 0.82, 0.74)),
                3.0,
                st,
                StrokeKind::Middle,
            );
            line(&[(0.34, 0.42), (0.44, 0.5), (0.34, 0.58)]);
            seg((0.5, 0.6), (0.64, 0.6));
        }
    }
}

pub fn star(p: &Painter, center: Pos2, radius: f32, filled: bool, color: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rr = if i % 2 == 0 { radius } else { radius * 0.45 };
        pts.push(center + egui::vec2(a.cos(), a.sin()) * rr);
    }
    if filled {
        for i in 0..10 {
            p.add(Shape::convex_polygon(
                vec![center, pts[i], pts[(i + 1) % 10]],
                color,
                Stroke::NONE,
            ));
        }
    }
    p.add(Shape::closed_line(pts, Stroke::new(1.2_f32, color)));
}

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, n: usize, out: &mut Vec<Pos2>) {
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        out.push(pos2(
            u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x,
            u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y,
        ));
    }
}

/// Fill a polygon that is star-shaped around `c` with a triangle fan.
fn fill_fan(p: &Painter, c: Pos2, pts: &[Pos2], color: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, color);
    for q in pts {
        mesh.colored_vertex(*q, color);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(mesh);
}

/// The Reders mark (same geometry as assets/logo.svg, 512-unit grid).
pub fn logo(p: &Painter, rect: Rect, bg: Color32, fg: Color32) {
    let s = rect.width().min(rect.height()) / 512.0;
    let o = rect.center() - egui::vec2(256.0, 256.0) * s;
    let m = |x: f32, y: f32| o + egui::vec2(x, y) * s;
    p.rect_filled(Rect::from_min_size(o, egui::vec2(512.0, 512.0) * s), 116.0 * s, bg);
    for dir in [-1.0f32, 1.0] {
        let x = |v: f32| 256.0 + dir * (v - 256.0);
        let mut pts = Vec::new();
        cubic(m(x(248.0), 170.0), m(x(210.0), 146.0), m(x(160.0), 140.0), m(x(112.0), 148.0), 16, &mut pts);
        cubic(m(x(112.0), 352.0), m(x(160.0), 344.0), m(x(210.0), 350.0), m(x(248.0), 374.0), 16, &mut pts);
        fill_fan(p, m(x(180.0), 260.0), &pts, fg);
    }
    let ribbon = [m(334.0, 132.0), m(370.0, 132.0), m(370.0, 238.0), m(352.0, 222.0), m(334.0, 238.0)];
    fill_fan(p, m(352.0, 170.0), &ribbon, bg);
}
