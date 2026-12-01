use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, FontId, Id, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui};

use crate::app::App;
use crate::fonts::fam;
use crate::model::Status;
use crate::theme::{alpha, Palette};
use crate::util::{self, progress_since};
use crate::widgets;

fn tile(ui: &mut Ui, pal: &Palette, w: f32, label: &str, value: &str, sub: &str, appear: f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 108.0), Sense::hover());
    let h = crate::widgets::hover_t(ui, resp.id, resp.hovered());
    let r = rect.translate(vec2(0.0, (1.0 - appear) * 12.0 - h * 2.0));
    widgets::paint_scope(ui, rect, |ui| {
        ui.multiply_opacity(appear);
        crate::widgets::shadow(ui, pal, r, h * 0.6, 14);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(14), pal.surface);
        p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
        p.text(r.left_top() + vec2(18.0, 16.0), Align2::LEFT_TOP, label, FontId::proportional(12.5), pal.dim);
        p.text(r.left_top() + vec2(18.0, 38.0), Align2::LEFT_TOP, value, FontId::new(30.0, fam("serif")), pal.text);
        p.text(r.left_bottom() + vec2(18.0, -14.0), Align2::LEFT_BOTTOM, sub, FontId::proportional(12.0), pal.faint);
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let now = app.now;
    let t0 = app.view_t0;
    let stats = &app.lib.stats;
    let books = &app.lib.books;
    let year = util::current_year();

    ui.label(RichText::new("Reading statistics").font(FontId::new(30.0, fam("serif"))).color(pal.text));
    ui.label(RichText::new("Time is counted while a book is open and you are active.").size(13.0).color(pal.dim));
    ui.add_space(20.0);

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let today = stats.day(&util::today());
        let week = stats.last_days(7);
        let total = stats.total();
        let streak = stats.streak();
        let finished_year = books.iter().filter(|b| b.finished_at.map(|f| util::year_of(f) == year).unwrap_or(false)).count();
        let goal = app.lib.settings.yearly_goal.max(1);
        let daily_goal = app.lib.settings.daily_goal_min as u64 * 60;

        let avail = ui.available_width();
        let cols = if avail > 1000.0 { 4 } else { 2 };
        let gap = 16.0;
        let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
        let tiles = [
            ("Today", util::fmt_duration(today), format!("goal {} min · {:.0}%", app.lib.settings.daily_goal_min, (today as f32 / daily_goal.max(1) as f32 * 100.0).min(999.0))),
            ("Last 7 days", util::fmt_duration(week), format!("{} per day on average", util::fmt_duration(week / 7))),
            ("Current streak", format!("{streak} {}", if streak == 1 { "day" } else { "days" }), format!("longest {} days", stats.longest_streak())),
            ("All time", util::fmt_duration(total), format!("{} reading sessions", stats.sessions)),
        ];
        for (row, chunk) in tiles.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (k, (l, v, s)) in chunk.iter().enumerate() {
                    let i = row * cols + k;
                    tile(ui, &pal, w, l, v, s, progress_since(now, t0 + i as f64 * 0.05, 0.45));
                }
            });
            ui.add_space(gap);
        }
        ui.add_space(10.0);

        // 30-day bar chart
        ui.horizontal(|ui| {
            ui.label(RichText::new("Last 30 days").font(FontId::new(18.0, fam("serif"))).color(pal.text));
        });
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
        let days: Vec<(String, u64)> = (0..30).rev().map(|d| {
            let k = util::day_key(d);
            let v = stats.day(&k);
            (k, v)
        }).collect();
        let maxv = days.iter().map(|d| d.1).max().unwrap_or(0).max(daily_goal).max(600) as f32;
        let chart = Rect::from_min_max(rect.min + vec2(0.0, 10.0), rect.max - vec2(0.0, 24.0));
        let p = ui.painter();
        // goal line
        let gy = chart.bottom() - chart.height() * (daily_goal as f32 / maxv);
        let mut x = chart.left();
        while x < chart.right() {
            p.line_segment([pos2(x, gy), pos2((x + 4.0).min(chart.right()), gy)], Stroke::new(1.0_f32, pal.border_strong));
            x += 8.0;
        }
        p.text(pos2(chart.right(), gy - 4.0), Align2::RIGHT_BOTTOM, "daily goal", FontId::proportional(11.0), pal.faint);
        p.line_segment([chart.left_bottom(), chart.right_bottom()], Stroke::new(1.0_f32, pal.border));
        let bw = chart.width() / 30.0;
        let grow = progress_since(now, t0 + 0.1, 0.8);
        let hover = ui.input(|i| i.pointer.hover_pos());
        for (i, (k, v)) in days.iter().enumerate() {
            let stagger = progress_since(now, t0 + 0.1 + i as f64 * 0.012, 0.6);
            let h = chart.height() * (*v as f32 / maxv) * grow.min(stagger);
            let bx = chart.left() + i as f32 * bw;
            let bar = Rect::from_min_max(pos2(bx + bw * 0.18, chart.bottom() - h.max(if *v > 0 { 2.0 } else { 0.0 })), pos2(bx + bw * 0.82, chart.bottom()));
            let col_rect = Rect::from_min_max(pos2(bx, chart.top()), pos2(bx + bw, chart.bottom()));
            let hovered = hover.map(|h| col_rect.contains(h)).unwrap_or(false);
            let is_today = i == 29;
            let fill = if hovered || is_today { pal.text } else { alpha(pal.text, 0.55) };
            p.rect_filled(bar, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, fill);
            if i % 5 == 4 || is_today {
                let label = chrono::NaiveDate::parse_from_str(k, "%Y-%m-%d").map(|d| d.format("%b %-d").to_string()).unwrap_or_default();
                p.text(pos2(bx + bw / 2.0, chart.bottom() + 6.0), Align2::CENTER_TOP, if is_today { "Today".into() } else { label }, FontId::proportional(11.0), pal.faint);
            }
            if hovered {
                let tip = format!("{} · {}", k, util::fmt_duration(*v));
                let g = p.layout_no_wrap(tip, FontId::proportional(12.0), pal.inverse);
                let tr = Rect::from_center_size(pos2(bx + bw / 2.0, bar.top() - 18.0), g.size() + vec2(14.0, 8.0));
                let tr = tr.translate(vec2((chart.left() - tr.left()).max(0.0) + (chart.right() - tr.right()).min(0.0), 0.0));
                p.rect_filled(tr, CornerRadius::same(6), pal.text);
                p.galley(tr.center() - g.size() / 2.0, g, pal.inverse);
            }
        }
        if grow < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.add_space(26.0);

        // Goal ring + library breakdown
        ui.horizontal(|ui| {
            let (rr, _) = ui.allocate_exact_size(vec2(180.0, 180.0), Sense::hover());
            let c = rr.center();
            let rad = 70.0;
            let f = (finished_year as f32 / goal as f32).min(1.0) * progress_since(now, t0 + 0.2, 1.0);
            ui.painter().circle_stroke(c, rad, Stroke::new(8.0_f32, pal.border));
            if f > 0.0 {
                let n = 64;
                let pts: Vec<_> = (0..=n)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * f * i as f32 / n as f32;
                        c + vec2(a.cos(), a.sin()) * rad
                    })
                    .collect();
                ui.painter().add(Shape::line(pts, Stroke::new(8.0_f32, pal.text)));
            }
            ui.painter().text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, format!("{finished_year}/{goal}"), FontId::new(28.0, fam("serif")), pal.text);
            ui.painter().text(c + vec2(0.0, 18.0), Align2::CENTER_CENTER, format!("books in {year}"), FontId::proportional(12.0), pal.dim);
            ui.add_space(30.0);
            ui.vertical(|ui| {
                ui.add_space(20.0);
                ui.label(RichText::new("Library").font(FontId::new(18.0, fam("serif"))).color(pal.text));
                ui.add_space(6.0);
                let counts = [
                    ("Books", books.len()),
                    ("Reading", books.iter().filter(|b| b.status == Status::Reading).count()),
                    ("Finished", books.iter().filter(|b| b.status == Status::Finished).count()),
                    ("Unread", books.iter().filter(|b| b.status == Status::Unread).count()),
                    ("Highlights", books.iter().map(|b| b.highlights.len()).sum()),
                    ("Bookmarks", books.iter().map(|b| b.bookmarks.len()).sum()),
                ];
                egui::Grid::new("lib-counts").spacing(vec2(40.0, 6.0)).show(ui, |ui| {
                    for (l, n) in counts {
                        ui.label(RichText::new(l).color(pal.dim));
                        ui.label(RichText::new(n.to_string()).font(FontId::new(15.0, fam("ui-bold"))));
                        ui.end_row();
                    }
                });
            });
        });
        ui.add_space(26.0);

        // Most read
        let mut most: Vec<_> = books.iter().filter(|b| b.reading_secs > 0).collect();
        most.sort_by_key(|b| std::cmp::Reverse(b.reading_secs));
        if !most.is_empty() {
            ui.label(RichText::new("Most read").font(FontId::new(18.0, fam("serif"))).color(pal.text));
            ui.add_space(8.0);
            let top = most[0].reading_secs.max(1) as f32;
            for (i, b) in most.iter().take(8).enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let a = progress_since(now, t0 + 0.2 + i as f64 * 0.04, 0.6);
                let p = ui.painter();
                p.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, util::truncate(&b.title, 46), FontId::proportional(13.5), pal.text);
                let bar_x = r.left() + (r.width() * 0.42).min(380.0);
                let bw = (r.right() - 90.0 - bar_x) * (b.reading_secs as f32 / top) * a;
                p.rect_filled(Rect::from_min_size(pos2(bar_x, r.center().y - 3.0), vec2(bw.max(2.0), 6.0)), CornerRadius::same(3), pal.text);
                p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, util::fmt_duration(b.reading_secs), FontId::proportional(12.5), pal.dim);
            }
            ui.add_space(20.0);
        }

        // Recently finished
        let mut fin: Vec<_> = books.iter().filter(|b| b.finished_at.is_some()).collect();
        fin.sort_by_key(|b| std::cmp::Reverse(b.finished_at));
        if !fin.is_empty() {
            ui.label(RichText::new("Recently finished").font(FontId::new(18.0, fam("serif"))).color(pal.text));
            ui.add_space(8.0);
            for b in fin.iter().take(10) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(util::truncate(&b.title, 60)).color(pal.text));
                    ui.label(RichText::new(b.display_author()).color(pal.dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(util::fmt_date(b.finished_at.unwrap_or(0))).size(12.5).color(pal.faint));
                        for _ in 0..b.rating {
                            ui.label(RichText::new("★").size(11.0).color(pal.dim));
                        }
                    });
                });
            }
        }
        ui.add_space(if crate::platform::mobile() { crate::ui::mobile::TAB_H + 20.0 } else { 40.0 });
        let _ = Id::new("stats");
    });
}
