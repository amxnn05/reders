//! Phone layout: bottom tab bar, library home, and the "add" / collection sheets.
//! Uses the same palette, type, covers, cards and motion as the desktop UI.

use eframe::egui::{self, pos2, vec2, Align, Align2, CornerRadius, FontId, Id, Layout, Rect, RichText, Sense, Ui};

use crate::app::{App, View};
use crate::fonts::fam;
use crate::icons::{self, Icon};
use crate::model::{SortBy, Status};
use crate::platform;
use crate::theme::lerp_color;
use crate::ui::files::chip;
use crate::ui::library::{self, apply_acts, book_card, book_row, continue_card, filter_label, visible_books, Filter};
use crate::util::{self, progress_since};
use crate::widgets::{self, smooth};
use crate::worker::Pick;

/// Space the floating tab bar occupies above the bottom safe area (bar + gap).
pub const TAB_H: f32 = 86.0;
const BAR_H: f32 = 64.0;

/// Spring step (critically-ish damped), frame-rate independent. Returns (pos, vel).
fn spring(ctx: &egui::Context, id: Id, target: f32) -> (f32, f32) {
    let (mut x, mut v): (f32, f32) = ctx.data(|d| d.get_temp(id)).unwrap_or((target, 0.0));
    if util::reduced_motion() {
        return (target, 0.0);
    }
    let dt = ctx.input(|i| i.stable_dt).clamp(1.0 / 240.0, 1.0 / 30.0);
    // integrate in small steps for stability at low frame rates
    let steps = (dt / (1.0 / 240.0)).ceil() as i32;
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = 420.0 * (target - x) - 34.0 * v;
        v += a * h;
        x += v * h;
    }
    if (target - x).abs() < 0.05 && v.abs() < 1.0 {
        x = target;
        v = 0.0;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v)));
    (x, v)
}

/// Floating "liquid glass" tab bar: a capsule of blurred, refracting glass that
/// hovers over the content, with a glass droplet that springs between tabs.
pub fn tab_bar(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let safe = platform::safe_area(ctx);
    let screen = ctx.screen_rect();
    let tabs = [(View::Library, Icon::Books, "Library"), (View::Stats, Icon::Stats, "Statistics"), (View::Settings, Icon::Settings, "Settings")];
    let mut go: Option<View> = None;
    // Hide while a sheet covers the screen.
    let covered = app.lui.selected.is_some() || app.lui.add_open || app.lui.sort_open || app.lui.chip_menu.is_some() || crate::ui::files::is_open(app);
    let show = smooth(ctx, Id::new("tabbar-show"), if covered { 0.0 } else { 1.0 }, 0.3);
    if show < 0.01 {
        return;
    }
    let w = (screen.width() - 48.0).min(360.0);
    let bottom = screen.bottom() - safe.bottom as f32 - 14.0 + (1.0 - show) * 40.0;
    let bar = Rect::from_min_size(pos2(screen.center().x - w / 2.0, bottom - BAR_H), vec2(w, BAR_H));
    let radius = BAR_H / 2.0;
    egui::Area::new(Id::new("tabbar"))
        .order(egui::Order::Middle)
        .fixed_pos(bar.min)
        .interactable(show > 0.5)
        .show(ctx, |ui| {
            ui.set_opacity(show);
            let p = ui.painter();
            widgets::shadow(ui, &pal, bar, 0.9, 32);
            let dark = pal.dark;
            let tint = lerp_color(egui::Color32::from_gray(255), egui::Color32::from_gray(18), dark);
            crate::glass::liquid(p, bar, radius, tint, 0.26 + dark * 0.14, 0.45, 0.55);
            crate::glass::rim(p, &pal, bar, radius, 1.0);

            // Droplet indicator. Press and slide along the bar: the droplet follows
            // the finger and swells into a magnifying glass bubble; release picks the tab.
            let n = tabs.len();
            let cell_w = bar.width() / n as f32;
            let hit = ui.interact(bar, Id::new("tabbar-hit"), Sense::click_and_drag());
            let pressing = hit.is_pointer_button_down_on() || hit.dragged();
            let px_id = Id::new("tabbar-px");
            let lo = bar.left() + cell_w / 2.0;
            let hi = bar.right() - cell_w / 2.0;
            if let Some(p) = hit.interact_pointer_pos().filter(|_| pressing) {
                ctx.data_mut(|d| d.insert_temp(px_id, p.x.clamp(lo, hi)));
            }
            let last_px: Option<f32> = ctx.data(|d| d.get_temp(px_id));
            let cur = tabs.iter().position(|t| t.0 == app.view).unwrap_or(0) as f32;
            let rest = bar.left() + cell_w * (cur + 0.5);
            let target = if pressing { last_px.unwrap_or(rest) } else { rest };
            let (x, v) = spring(ctx, Id::new("tab-drop"), target);
            if hit.drag_stopped() || hit.clicked() {
                if let Some(px) = last_px {
                    let i = (((px - bar.left()) / cell_w).floor() as usize).min(n - 1);
                    go = Some(tabs[i].0);
                }
                ctx.data_mut(|d| d.remove::<f32>(px_id));
            }
            let hover = hit.hovered() && !pressing && !cfg!(target_os = "android");
            let lift = smooth(ctx, Id::new("tab-lift"), if pressing { 1.0 } else if hover { 0.25 } else { 0.0 }, if pressing { 0.16 } else { 0.32 });
            let stretch = (v.abs() * 0.03).min(26.0);
            let squash = (v.abs() * 0.005).min(4.0);
            let drop = Rect::from_center_size(
                pos2(x, bar.center().y),
                vec2(cell_w - 14.0 + stretch + 26.0 * lift, BAR_H - 12.0 - squash + 22.0 * lift),
            );
            let dr = drop.height() / 2.0;
            let resting_fill = if dark > 0.5 { egui::Color32::from_white_alpha(12) } else { egui::Color32::from_black_alpha(10) };
            if lift < 0.05 {
                p.rect_filled(drop, CornerRadius::same(dr as u8), resting_fill);
            }

            for (i, (_view, icon, label)) in tabs.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(bar.left() + cell_w * i as f32, bar.top()), vec2(cell_w, BAR_H));
                // Highlight follows the droplet, so sliding lights up each tab in turn.
                let on = (1.0 - ((cell.center().x - x).abs() / cell_w)).clamp(0.0, 1.0);
                let col = lerp_color(pal.dim, pal.text, on);
                let ic = Rect::from_center_size(pos2(cell.center().x, cell.top() + 24.0), vec2(21.0, 21.0) * (1.0 + on * 0.04));
                icons::paint(p, ic, *icon, col);
                let font = if on > 0.5 { FontId::new(11.0, fam("ui-bold")) } else { FontId::proportional(11.0) };
                p.text(pos2(cell.center().x, cell.top() + 47.0), Align2::CENTER_CENTER, *label, font, col);
            }

            // The bubble: a clear water drop over the icons. Nothing is blurred;
            // what is behind is magnified and bent at the rim, like a drop of water.
            if lift >= 0.05 {
                widgets::shadow(ui, &pal, drop, lift * 0.35, dr as u8);
                crate::glass::lens(p, drop, dr, 1.0 - 0.10 * lift, 0.16 * lift, 0.18);
            }
        });
    if let Some(v) = go {
        if v == View::Library && app.view == View::Library && app.lui.filter != Filter::All {
            // tapping the active tab returns to the top-level shelf
            app.lui.filter = Filter::All;
            app.lui.appear_t0 = app.now;
        }
        app.set_view(v);
    }
}

// ───────────────────────────── Library home ─────────────────────────────

pub fn library(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let now = app.now;

    // Header: wordmark + search / add
    ui.horizontal(|ui| {
        let (lr, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        icons::logo(ui.painter(), lr, pal.text, pal.bg);
        ui.add_space(2.0);
        ui.label(RichText::new("Reders").font(FontId::new(26.0, fam("serif-bold"))).color(pal.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if widgets::icon_button_sized(ui, &pal, Icon::Plus, "Add books", app.lui.add_open, 42.0).clicked() {
                app.lui.add_open = true;
            }
            let searching = app.lui.search_open;
            if widgets::icon_button_sized(ui, &pal, if searching { Icon::Close } else { Icon::Search }, "Search", searching, 42.0).clicked() {
                app.lui.search_open = !searching;
                app.lui.search_t0 = now;
                if searching {
                    app.lui.search.clear();
                }
            }
        });
    });

    // Search field slides open under the header.
    let st = smooth(&ctx, Id::new("m-search"), if app.lui.search_open { 1.0 } else { 0.0 }, 0.28);
    if st > 0.01 {
        ui.add_space(10.0 * st);
        let h = 44.0 * st;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min, vec2(r.width(), 44.0))));
        child.set_clip_rect(r.expand2(vec2(4.0, 0.0)));
        child.multiply_opacity(st);
        let id = Id::new("m-lib-search");
        let resp = widgets::search_field(&mut child, &pal, &mut app.lui.search, "Title, author or #tag", r.width(), id);
        if app.lui.search_open && now - app.lui.search_t0 < 0.1 {
            resp.request_focus();
        }
        if resp.changed() {
            app.lui.appear_t0 = now;
        }
    }
    ui.add_space(12.0);

    // Shelf chips
    let mut new_filter: Option<Filter> = None;
    egui::ScrollArea::horizontal().id_salt("m-chips").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let shelves = [
                (Filter::All, "All".to_string()),
                (Filter::Reading, "Reading".to_string()),
                (Filter::Unread, "Want to read".to_string()),
                (Filter::Finished, "Finished".to_string()),
                (Filter::Favorites, "Favorites".to_string()),
            ];
            let mut all: Vec<(Filter, String)> = shelves.into_iter().collect();
            for c in &app.lib.collections {
                all.push((Filter::Collection(c.id), c.name.clone()));
            }
            for (t, _) in app.lib.all_tags().into_iter().take(12) {
                all.push((Filter::Tag(t.clone()), format!("#{t}")));
            }
            for (i, (f, label)) in all.into_iter().enumerate() {
                let on = app.lui.filter == f;
                let r = chip(ui, &pal, &label, on, Id::new(("m-chip", i, &label)));
                if r.secondary_clicked() {
                    if let Filter::Collection(id) = f {
                        app.lui.chip_menu = Some(id);
                        app.lui.chip_menu_last = Some(id);
                    }
                } else if r.clicked() && !on {
                    new_filter = Some(f);
                }
                if on && app.now - app.lui.appear_t0 < 0.05 {
                    r.scroll_to_me(Some(Align::Center));
                }
            }
            // new collection
            let r = chip(ui, &pal, "+  Collection", false, Id::new("m-chip-new"));
            if r.clicked() {
                app.lui.rename_collection = Some((0, String::new(), now));
            }
        });
    });
    if let Some(f) = new_filter {
        app.lui.filter = f;
        app.lui.appear_t0 = now;
    }
    ui.add_space(14.0);

    if app.lib.books.is_empty() {
        empty_state(app, ui);
        return;
    }

    let idx = visible_books(app);
    let mut acts = vec![];
    egui::ScrollArea::vertical().id_salt("m-lib").auto_shrink([false, false]).show(ui, |ui| {
        // Continue reading: horizontally swipeable cards
        if app.lui.filter == Filter::All && app.lui.search.is_empty() {
            let mut reading: Vec<usize> = (0..app.lib.books.len())
                .filter(|&i| app.lib.books[i].status == Status::Reading && app.lib.books[i].last_opened.is_some())
                .collect();
            reading.sort_by_key(|&i| std::cmp::Reverse(app.lib.books[i].last_opened));
            reading.truncate(5);
            if !reading.is_empty() {
                widgets::section_title(ui, &pal, "Continue reading");
                ui.add_space(8.0);
                let avail = ui.available_width();
                let w = if reading.len() == 1 { avail } else { (avail - 36.0).min(360.0) };
                egui::ScrollArea::horizontal()
                    .id_salt("m-continue")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for (k, &i) in reading.iter().enumerate() {
                                let a = progress_since(now, app.lui.appear_t0 + k as f64 * 0.05, 0.45);
                                if let Some(act) = continue_card(ui, &pal, &mut app.covers, &app.lib.books[i], w, a) {
                                    acts.push(act);
                                }
                            }
                        });
                    });
                ui.add_space(24.0);
            }
        }

        // Shelf header with sort + layout toggles
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(filter_label(app, &app.lui.filter)).font(FontId::new(22.0, fam("serif"))).color(pal.text));
                let n = idx.len();
                let sub = if app.lui.search.is_empty() {
                    format!("{n} {}", if n == 1 { "book" } else { "books" })
                } else {
                    format!("{n} {} for “{}”", if n == 1 { "result" } else { "results" }, util::truncate(&app.lui.search, 20))
                };
                ui.label(RichText::new(sub).size(12.5).color(pal.dim));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let grid = app.lib.settings.grid_view;
                if widgets::icon_button_sized(ui, &pal, if grid { Icon::List } else { Icon::Grid }, "Layout", false, 40.0).clicked() {
                    app.lib.settings.grid_view = !grid;
                    app.lui.appear_t0 = now;
                    app.dirty = true;
                }
                let sort = widgets::icon_button_sized(ui, &pal, Icon::Sort, "Sort", false, 40.0);
                if sort.clicked() {
                    app.lui.sort_open = true;
                }
            });
        });
        ui.add_space(14.0);

        if idx.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing here yet").font(FontId::new(20.0, fam("serif"))).color(pal.text));
                ui.label(RichText::new(if app.lui.search.is_empty() { "Books on this shelf will appear here." } else { "Try a different search." }).color(pal.dim));
            });
            return;
        }

        if app.lib.settings.grid_view {
            let avail = ui.available_width();
            let gap = 16.0;
            let cols = if avail >= 520.0 { 4 } else if avail >= 300.0 { 3 } else { 2 };
            let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            for (row, chunk) in idx.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (c, &i) in chunk.iter().enumerate() {
                        let n = row * cols + c;
                        let a = progress_since(now, app.lui.appear_t0 + (n.min(24) as f64) * 0.025, 0.45);
                        let selected = app.lui.selected.as_deref() == Some(app.lib.books[i].id.as_str());
                        if let Some(act) = book_card(ui, &pal, &mut app.covers, &app.lib.books[i], &app.lib.collections, card_w, selected, a) {
                            acts.push(act);
                        }
                    }
                });
                ui.add_space(18.0);
            }
        } else {
            for (n, &i) in idx.iter().enumerate() {
                let a = progress_since(now, app.lui.appear_t0 + (n.min(24) as f64) * 0.018, 0.4);
                let selected = app.lui.selected.as_deref() == Some(app.lib.books[i].id.as_str());
                if let Some(act) = book_row(ui, &pal, &mut app.covers, &app.lib.books[i], &app.lib.collections, selected, a) {
                    acts.push(act);
                }
            }
        }
        ui.add_space(TAB_H + 12.0);
        if progress_since(now, app.lui.appear_t0, 1.2) < 1.0 {
            ui.ctx().request_repaint();
        }
    });
    apply_acts(app, &ctx, acts);
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    ui.add_space((ui.available_height() * 0.14).max(10.0));
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
        let bob = (ui.input(|i| i.time) as f32 * 1.6).sin() * 3.0;
        icons::paint(ui.painter(), r.translate(vec2(0.0, bob)), Icon::Books, pal.text);
        ctx.request_repaint();
        ui.add_space(12.0);
        ui.label(RichText::new("Your library is empty").font(FontId::new(26.0, fam("serif"))).color(pal.text));
        ui.add_space(6.0);
        ui.label(RichText::new("Add e-books from your phone's storage.").size(14.5).color(pal.dim));
        ui.label(RichText::new("EPUB · PDF · FB2 · CBZ · TXT · Markdown · HTML").size(12.5).color(pal.faint));
        ui.add_space(22.0);
        if widgets::primary_button(ui, &pal, "Choose books").clicked() {
            app.pick(&ctx, Pick::Books);
        }
        ui.add_space(10.0);
        if widgets::ghost_button(ui, &pal, Some(Icon::Search), "Find books on this phone").clicked() {
            scan_phone(app, &ctx);
        }
    });
}

/// Import everything in the usual book folders (Books, Download, Documents).
fn scan_phone(app: &mut App, ctx: &egui::Context) {
    if !platform::has_storage_access() {
        app.pick(ctx, Pick::Books); // the browser shows the permission prompt
        return;
    }
    let dirs: Vec<_> = platform::shortcut_dirs().into_iter().filter(|(n, _)| n != "Home").map(|(_, p)| p).collect();
    if dirs.is_empty() {
        app.toast("No Books, Download or Documents folder found");
        return;
    }
    for d in &dirs {
        if !app.lib.settings.folders.contains(d) {
            app.lib.settings.folders.push(d.clone());
        }
    }
    app.dirty = true;
    app.import(ctx, dirs, None);
}

// ───────────────────────────── Sheets ─────────────────────────────

pub fn sheets(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;

    // Add books
    let mut choice: Option<usize> = None;
    let open = app.lui.add_open;
    if crate::ui::sheet(ctx, "add", &pal, open, |ui| {
        ui.label(RichText::new("Add to your library").font(FontId::new(20.0, fam("serif"))).color(pal.text));
        ui.add_space(10.0);
        let rows = [
            (Icon::Plus, "Choose books"),
            (Icon::Folder, "Add a whole folder"),
            (Icon::Search, "Find books on this phone"),
            (Icon::Collection, "New collection"),
        ];
        for (i, (icon, label)) in rows.iter().enumerate() {
            if crate::ui::sheet_row(ui, &pal, *icon, label).clicked() {
                choice = Some(i);
            }
        }
    }) {
        app.lui.add_open = false;
    }
    if let Some(c) = choice {
        app.lui.add_open = false;
        match c {
            0 => app.pick(ctx, Pick::Books),
            1 => app.pick(ctx, Pick::BookFolder),
            2 => scan_phone(app, ctx),
            _ => app.lui.rename_collection = Some((0, String::new(), app.now)),
        }
    }

    // Sort
    let mut pick_sort: Option<SortBy> = None;
    let cur = app.lib.settings.sort;
    if crate::ui::sheet(ctx, "sort", &pal, app.lui.sort_open, |ui| {
        ui.label(RichText::new("Sort by").font(FontId::new(20.0, fam("serif"))).color(pal.text));
        ui.add_space(10.0);
        for s in SortBy::ALL {
            let r = crate::ui::sheet_row(ui, &pal, if s == cur { Icon::Check } else { Icon::Sort }, s.label());
            if r.clicked() {
                pick_sort = Some(s);
            }
        }
    }) {
        app.lui.sort_open = false;
    }
    if let Some(s) = pick_sort {
        app.lib.settings.sort = s;
        app.lui.sort_open = false;
        app.lui.appear_t0 = app.now;
        app.dirty = true;
    }

    // Collection actions (long-press a collection chip)
    let mut act: Option<usize> = None;
    let name = app
        .lui
        .chip_menu_last
        .and_then(|id| app.lib.collections.iter().find(|c| c.id == id))
        .map(|c| c.name.clone())
        .unwrap_or_default();
    if crate::ui::sheet(ctx, "collection", &pal, app.lui.chip_menu.is_some(), |ui| {
        ui.label(RichText::new(&name).font(FontId::new(20.0, fam("serif"))).color(pal.text));
        ui.add_space(10.0);
        if crate::ui::sheet_row(ui, &pal, Icon::Edit, "Rename").clicked() {
            act = Some(0);
        }
        if crate::ui::sheet_row(ui, &pal, Icon::Trash, "Delete collection").clicked() {
            act = Some(1);
        }
    }) {
        app.lui.chip_menu = None;
    }
    if let (Some(a), Some(id)) = (act, app.lui.chip_menu) {
        app.lui.chip_menu = None;
        if a == 0 {
            app.lui.rename_collection = Some((id, name, app.now));
        } else {
            app.lib.collections.retain(|c| c.id != id);
            if app.lui.filter == Filter::Collection(id) {
                app.lui.filter = Filter::All;
            }
            app.dirty = true;
            app.toast("Collection deleted");
        }
    }

    library::detail_sheet(app, ctx);
}

/// Is any phone sheet open (used by the Back button)?
pub fn close_top_sheet(app: &mut App) -> bool {
    if app.lui.sort_open {
        app.lui.sort_open = false;
    } else if app.lui.add_open {
        app.lui.add_open = false;
    } else if app.lui.chip_menu.is_some() {
        app.lui.chip_menu = None;
    } else if app.lui.selected.is_some() {
        app.lui.selected = None;
    } else if app.lui.search_open {
        app.lui.search_open = false;
        app.lui.search.clear();
    } else {
        return false;
    }
    true
}
