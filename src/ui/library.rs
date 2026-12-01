use eframe::egui::{
    self, pos2, vec2, Align, Align2, CornerRadius, FontId, Id, Layout, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};

use crate::app::{App, View};
use crate::fonts::fam;
use crate::icons::{self, Icon};
use crate::model::{Book, Collection, SortBy, Status};
use crate::theme::{alpha, lerp_color, Palette};
use crate::util::{self, progress_since};
use crate::widgets::{self, smooth};

#[derive(Clone, PartialEq, Debug)]
pub enum Filter {
    All,
    Reading,
    Unread,
    Finished,
    Favorites,
    Collection(u64),
    Tag(String),
}

pub struct EditState {
    pub id: String,
    pub title: String,
    pub author: String,
    pub tags: String,
    pub description: String,
    pub publisher: String,
    pub year: String,
    pub language: String,
    pub opened: f64,
}

pub struct LibraryUi {
    pub filter: Filter,
    pub search: String,
    pub selected: Option<String>,
    pub detail_last: Option<String>,
    pub appear_t0: f64,
    pub edit: Option<EditState>,
    pub confirm_remove: Option<(String, f64)>,
    pub new_collection: Option<String>,
    pub rename_collection: Option<(u64, String, f64)>,
    // phone layout
    pub search_open: bool,
    pub search_t0: f64,
    pub add_open: bool,
    pub sort_open: bool,
    pub chip_menu: Option<u64>,
    pub chip_menu_last: Option<u64>,
}

impl Default for LibraryUi {
    fn default() -> Self {
        Self {
            filter: Filter::All,
            search: String::new(),
            selected: None,
            detail_last: None,
            appear_t0: 0.0,
            edit: None,
            confirm_remove: None,
            new_collection: None,
            rename_collection: None,
            search_open: false,
            search_t0: 0.0,
            add_open: false,
            sort_open: false,
            chip_menu: None,
            chip_menu_last: None,
        }
    }
}

pub(crate) enum Act {
    Select(String),
    Open(String),
    ToggleFav(String),
    SetStatus(String, Status),
    ToggleCollection(String, u64),
    Edit(String),
    ShowInFolder(String),
    OpenExternal(String),
    Remove(String),
}

pub(crate) fn filter_label(app: &App, f: &Filter) -> String {
    match f {
        Filter::All => "All books".into(),
        Filter::Reading => "Currently reading".into(),
        Filter::Unread => "Want to read".into(),
        Filter::Finished => "Finished".into(),
        Filter::Favorites => "Favorites".into(),
        Filter::Collection(id) => app
            .lib
            .collections
            .iter()
            .find(|c| c.id == *id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Collection".into()),
        Filter::Tag(t) => format!("#{t}"),
    }
}

fn passes(app: &App, b: &Book, f: &Filter) -> bool {
    match f {
        Filter::All => true,
        Filter::Reading => b.status == Status::Reading,
        Filter::Unread => b.status == Status::Unread,
        Filter::Finished => b.status == Status::Finished,
        Filter::Favorites => b.favorite,
        Filter::Collection(id) => app
            .lib
            .collections
            .iter()
            .find(|c| c.id == *id)
            .map(|c| c.books.contains(&b.id))
            .unwrap_or(false),
        Filter::Tag(t) => b.tags.contains(t),
    }
}

pub(crate) fn visible_books(app: &App) -> Vec<usize> {
    let mut v: Vec<usize> = app
        .lib
        .books
        .iter()
        .enumerate()
        .filter(|(_, b)| passes(app, b, &app.lui.filter) && b.matches(&app.lui.search))
        .map(|(i, _)| i)
        .collect();
    let books = &app.lib.books;
    match app.lib.settings.sort {
        SortBy::Recent => v.sort_by_key(|&i| std::cmp::Reverse((books[i].last_opened.unwrap_or(0), books[i].added))),
        SortBy::Added => v.sort_by_key(|&i| std::cmp::Reverse(books[i].added)),
        SortBy::Title => v.sort_by_key(|&i| books[i].title.to_lowercase()),
        SortBy::Author => v.sort_by_key(|&i| {
            let a = &books[i].author;
            let last = a.split(',').next().unwrap_or("").split_whitespace().last().unwrap_or("").to_lowercase();
            (a.is_empty(), last, books[i].title.to_lowercase())
        }),
        SortBy::Progress => v.sort_by(|&a, &b| books[b].progress.partial_cmp(&books[a].progress).unwrap_or(std::cmp::Ordering::Equal)),
        SortBy::Rating => v.sort_by_key(|&i| (std::cmp::Reverse(books[i].rating), books[i].title.to_lowercase())),
    }
    v
}

// ───────────────────────────── Sidebar ─────────────────────────────

fn nav_item(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, count: Option<usize>, selected: bool, id: Id) -> (egui::Response, Rect) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let t = widgets::hover_t(ui, id, resp.hovered() && !selected);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), alpha(pal.hover, t * 0.8));
    let col = if selected { pal.text } else { lerp_color(pal.dim, pal.text, t) };
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0)), icon, col);
    let font = if selected { FontId::new(14.0, fam("ui-bold")) } else { FontId::proportional(14.0) };
    p.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, util::truncate(label, 22), font, col);
    if let Some(c) = count {
        p.text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, c.to_string(), FontId::proportional(12.0), pal.faint);
    }
    (resp, rect)
}

pub fn sidebar(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    // Wordmark
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let (lr, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        icons::logo(ui.painter(), lr, pal.text, pal.bg);
        ui.add_space(2.0);
        ui.label(RichText::new("Reders").font(FontId::new(26.0, fam("serif-bold"))).color(pal.text));
    });
    ui.add_space(14.0);
    // Command palette trigger
    {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        let t = widgets::hover_t(ui, resp.id, resp.hovered());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(9), lerp_color(pal.hover, pal.active, t * 0.6));
        icons::paint(p, Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(15.0, 15.0)), Icon::Search, pal.dim);
        p.text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, "Quick find", FontId::proportional(13.5), pal.dim);
        p.text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, "Ctrl K", FontId::proportional(11.5), pal.faint);
        if resp.clicked() {
            app.palette = Some(crate::app::PaletteState { opened: app.now, ..Default::default() });
        }
    }
    ui.add_space(16.0);

    let indicator = ui.painter().add(Shape::Noop);
    let mut sel_rect: Option<Rect> = None;
    let in_lib = app.view == View::Library;
    let books = &app.lib.books;
    let counts = [
        books.len(),
        books.iter().filter(|b| b.status == Status::Reading).count(),
        books.iter().filter(|b| b.status == Status::Unread).count(),
        books.iter().filter(|b| b.status == Status::Finished).count(),
        books.iter().filter(|b| b.favorite).count(),
    ];
    let mut new_filter: Option<Filter> = None;
    let mut nav_to: Option<View> = None;

    let bottom_h = 120.0;
    let scroll_h = (ui.available_height() - bottom_h).max(80.0);
    egui::ScrollArea::vertical().max_height(scroll_h).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        widgets::section_title(ui, &pal, "   Library");
        ui.add_space(4.0);
        let entries = [
            (Icon::Books, Filter::All, "All books"),
            (Icon::Clock, Filter::Reading, "Reading"),
            (Icon::Bookmark, Filter::Unread, "Want to read"),
            (Icon::Check, Filter::Finished, "Finished"),
            (Icon::Heart, Filter::Favorites, "Favorites"),
        ];
        for (i, (icon, f, label)) in entries.into_iter().enumerate() {
            let selected = in_lib && app.lui.filter == f;
            let (resp, rect) = nav_item(ui, &pal, icon, label, Some(counts[i]), selected, Id::new(("nav", i)));
            if selected {
                sel_rect = Some(rect);
            }
            if resp.clicked() {
                new_filter = Some(f);
            }
        }

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            widgets::section_title(ui, &pal, "   Collections");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button_sized(ui, &pal, Icon::Plus, "New collection", false, 24.0).clicked() {
                    app.lui.new_collection = Some(String::new());
                }
            });
        });
        ui.add_space(2.0);
        let mut rename: Option<(u64, String)> = None;
        let mut delete: Option<u64> = None;
        for c in &app.lib.collections {
            let f = Filter::Collection(c.id);
            let selected = in_lib && app.lui.filter == f;
            let (resp, rect) = nav_item(ui, &pal, Icon::Collection, &c.name, Some(c.books.len()), selected, Id::new(("col", c.id)));
            if selected {
                sel_rect = Some(rect);
            }
            if resp.clicked() {
                new_filter = Some(f);
            }
            resp.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    rename = Some((c.id, c.name.clone()));
                    ui.close_menu();
                }
                if ui.button("Delete collection").clicked() {
                    delete = Some(c.id);
                    ui.close_menu();
                }
            });
        }
        if let Some((id, name)) = rename {
            app.lui.rename_collection = Some((id, name, app.now));
        }
        if let Some(id) = delete {
            app.lib.collections.retain(|c| c.id != id);
            if app.lui.filter == Filter::Collection(id) {
                new_filter = Some(Filter::All);
            }
            app.dirty = true;
        }
        if let Some(name) = app.lui.new_collection.as_mut() {
            let id = Id::new("new-collection");
            let r = ui.add(
                egui::TextEdit::singleline(name)
                    .id(id)
                    .hint_text("Collection name")
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(10, 6)),
            );
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter && !name.trim().is_empty() {
                let n = name.trim().to_string();
                let id = app.lib.new_id();
                app.lib.collections.push(Collection { id, name: n, books: vec![] });
                app.dirty = true;
                app.lui.new_collection = None;
            } else if r.lost_focus() {
                app.lui.new_collection = None;
            }
        } else if app.lib.collections.is_empty() {
            ui.label(RichText::new("      Group books into shelves").size(12.0).color(pal.faint));
        }

        let tags = app.lib.all_tags();
        if !tags.is_empty() {
            ui.add_space(18.0);
            widgets::section_title(ui, &pal, "   Tags");
            ui.add_space(2.0);
            for (t, n) in tags.iter().take(20) {
                let f = Filter::Tag(t.clone());
                let selected = in_lib && app.lui.filter == f;
                let (resp, rect) = nav_item(ui, &pal, Icon::Tag, t, Some(*n), selected, Id::new(("tag", t)));
                if selected {
                    sel_rect = Some(rect);
                }
                if resp.clicked() {
                    new_filter = Some(f);
                }
            }
        }
    });

    // Bottom section
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            let dark = pal.dark > 0.5;
            if widgets::icon_button(ui, &pal, if dark { Icon::Sun } else { Icon::Moon }, if dark { "Light mode" } else { "Dark mode" }, false).clicked() {
                app.toggle_theme();
            }
            if widgets::icon_button(ui, &pal, Icon::Plus, "Add books (Ctrl+O)", false).clicked() {
                app.import_dialog(&ctx, false);
            }
            if widgets::icon_button(ui, &pal, Icon::Folder, "Add a folder", false).clicked() {
                app.import_dialog(&ctx, true);
            }
        });
        ui.add_space(6.0);
        let (r, rect) = nav_item(ui, &pal, Icon::Settings, "Settings", None, app.view == View::Settings, Id::new("nav-settings"));
        if app.view == View::Settings {
            sel_rect = Some(rect);
        }
        if r.clicked() {
            nav_to = Some(View::Settings);
        }
        let (r, rect) = nav_item(ui, &pal, Icon::Stats, "Statistics", None, app.view == View::Stats, Id::new("nav-stats"));
        if app.view == View::Stats {
            sel_rect = Some(rect);
        }
        if r.clicked() {
            nav_to = Some(View::Stats);
        }
    });

    // Sliding selection indicator
    if let Some(r) = sel_rect {
        let top = smooth(&ctx, Id::new("ind-top"), r.top(), 0.3);
        let h = smooth(&ctx, Id::new("ind-h"), r.height(), 0.3);
        let rect = Rect::from_min_size(pos2(r.left(), top), vec2(r.width(), h));
        ui.painter().set(
            indicator,
            Shape::Vec(vec![
                Shape::rect_filled(rect, CornerRadius::same(8), pal.active),
                Shape::rect_filled(
                    Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0), vec2(2.5, rect.height() - 16.0)),
                    CornerRadius::same(2),
                    pal.text,
                ),
            ]),
        );
    }

    if let Some(f) = new_filter {
        if app.lui.filter != f || app.view != View::Library {
            app.lui.filter = f;
            app.lui.appear_t0 = app.now;
        }
        app.set_view(View::Library);
    }
    if let Some(v) = nav_to {
        app.set_view(v);
    }
}

// ───────────────────────────── Main view ─────────────────────────────

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let idx = visible_books(app);
    let mut acts: Vec<Act> = vec![];

    // Header
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(filter_label(app, &app.lui.filter)).font(FontId::new(30.0, fam("serif"))).color(pal.text));
            let n = idx.len();
            let hours = app.lib.books.iter().map(|b| b.reading_secs).sum::<u64>();
            let sub = if app.lui.search.is_empty() {
                format!("{} {} · {} read in total", n, if n == 1 { "book" } else { "books" }, util::fmt_duration(hours))
            } else {
                format!("{} {} for “{}”", n, if n == 1 { "result" } else { "results" }, app.lui.search)
            };
            ui.label(RichText::new(sub).size(13.0).color(pal.dim));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::primary_button(ui, &pal, "Add books").clicked() {
                app.import_dialog(&ctx, false);
            }
            ui.add_space(6.0);
            let grid = app.lib.settings.grid_view;
            if widgets::icon_button(ui, &pal, Icon::List, "List view", !grid).clicked() && grid {
                app.lib.settings.grid_view = false;
                app.lui.appear_t0 = app.now;
                app.dirty = true;
            }
            if widgets::icon_button(ui, &pal, Icon::Grid, "Grid view", grid).clicked() && !grid {
                app.lib.settings.grid_view = true;
                app.lui.appear_t0 = app.now;
                app.dirty = true;
            }
            // Sort menu
            let sort_resp = widgets::icon_button(ui, &pal, Icon::Sort, &format!("Sort: {}", app.lib.settings.sort.label()), false);
            let popup_id = Id::new("sort-popup");
            if sort_resp.clicked() {
                ui.memory_mut(|m| m.toggle_popup(popup_id));
            }
            egui::popup::popup_below_widget(ui, popup_id, &sort_resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(170.0);
                for s in SortBy::ALL {
                    let sel = app.lib.settings.sort == s;
                    if ui.selectable_label(sel, s.label()).clicked() {
                        app.lib.settings.sort = s;
                        app.lui.appear_t0 = app.now;
                        app.dirty = true;
                    }
                }
            });
            ui.add_space(4.0);
            let r = widgets::search_field(ui, &pal, &mut app.lui.search, "Search title, author, tag", 260.0, Id::new("lib-search"));
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
                r.request_focus();
            }
        });
    });
    ui.add_space(18.0);

    if app.lib.books.is_empty() {
        empty_state(app, ui);
        return;
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // Continue reading strip
        if app.lui.filter == Filter::All && app.lui.search.is_empty() {
            let mut reading: Vec<usize> = app
                .lib
                .books
                .iter()
                .enumerate()
                .filter(|(_, b)| b.status == Status::Reading && b.last_opened.is_some())
                .map(|(i, _)| i)
                .collect();
            reading.sort_by_key(|&i| std::cmp::Reverse(app.lib.books[i].last_opened));
            reading.truncate(3);
            if !reading.is_empty() {
                widgets::section_title(ui, &pal, "Continue reading");
                ui.add_space(8.0);
                let avail = ui.available_width();
                let n = reading.len();
                let w = ((avail - 16.0 * (n as f32 - 1.0).max(0.0)) / 3.0).max(260.0).min(avail);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
                    for (k, &i) in reading.iter().enumerate() {
                        let b = &app.lib.books[i];
                        let a = progress_since(app.now, app.lui.appear_t0 + k as f64 * 0.04, 0.45);
                        if let Some(act) = continue_card(ui, &pal, &mut app.covers, b, w, a) {
                            acts.push(act);
                        }
                    }
                });
                ui.add_space(26.0);
                widgets::section_title(ui, &pal, "Library");
                ui.add_space(8.0);
            }
        }

        if idx.is_empty() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing here yet").font(FontId::new(22.0, fam("serif"))).color(pal.text));
                ui.label(RichText::new(if app.lui.search.is_empty() { "Books you add to this shelf will appear here." } else { "Try a different search." }).color(pal.dim));
            });
            return;
        }

        if app.lib.settings.grid_view {
            let avail = ui.available_width();
            let gap = 28.0;
            let cols = (((avail + gap) / (150.0 + gap)).floor() as usize).max(1);
            let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).min(210.0);
            for (row, chunk) in idx.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (c, &i) in chunk.iter().enumerate() {
                        let n = row * cols + c;
                        let a = progress_since(app.now, app.lui.appear_t0 + (n.min(30) as f64) * 0.022, 0.45);
                        let selected = app.lui.selected.as_deref() == Some(app.lib.books[i].id.as_str());
                        let cols_ids = &app.lib.collections;
                        if let Some(act) = book_card(ui, &pal, &mut app.covers, &app.lib.books[i], cols_ids, card_w, selected, a) {
                            acts.push(act);
                        }
                    }
                });
                ui.add_space(26.0);
            }
        } else {
            for (n, &i) in idx.iter().enumerate() {
                let a = progress_since(app.now, app.lui.appear_t0 + (n.min(30) as f64) * 0.015, 0.4);
                let selected = app.lui.selected.as_deref() == Some(app.lib.books[i].id.as_str());
                if let Some(act) = book_row(ui, &pal, &mut app.covers, &app.lib.books[i], &app.lib.collections, selected, a) {
                    acts.push(act);
                }
            }
        }
        ui.add_space(40.0);
        if progress_since(app.now, app.lui.appear_t0, 1.2) < 1.0 {
            ui.ctx().request_repaint();
        }
    });

    apply_acts(app, &ctx, acts);
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    ui.add_space((ui.available_height() * 0.22).max(20.0));
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
        let t = ui.input(|i| i.time) as f32;
        let bob = (t * 1.6).sin() * 3.0;
        icons::paint(ui.painter(), r.translate(vec2(0.0, bob)), Icon::Books, pal.text);
        ui.ctx().request_repaint();
        ui.add_space(10.0);
        ui.label(RichText::new("Your library is empty").font(FontId::new(28.0, fam("serif"))).color(pal.text));
        ui.add_space(4.0);
        ui.label(RichText::new("Drop books anywhere in this window, or add them from disk.").color(pal.dim));
        ui.label(RichText::new("EPUB, PDF, FB2, CBZ, TXT, Markdown and HTML are supported.").size(12.5).color(pal.faint));
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(vec2(330.0, 40.0), Layout::left_to_right(Align::Center), |ui| {
            if widgets::primary_button(ui, &pal, "Add books").clicked() {
                app.import_dialog(&ctx, false);
            }
            ui.add_space(8.0);
            if widgets::ghost_button(ui, &pal, Some(Icon::Folder), "Add a folder").clicked() {
                app.import_dialog(&ctx, true);
            }
        });
    });
}

fn book_menu(ui: &mut Ui, b: &Book, collections: &[Collection], acts: &mut Vec<Act>) {
    ui.set_min_width(200.0);
    if ui.button(if b.progress > 0.0 && b.status != Status::Finished { "Continue reading" } else { "Read" }).clicked() {
        acts.push(Act::Open(b.id.clone()));
        ui.close_menu();
    }
    if ui.button("Details").clicked() {
        acts.push(Act::Select(b.id.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui.button(if b.favorite { "Remove from favorites" } else { "Add to favorites" }).clicked() {
        acts.push(Act::ToggleFav(b.id.clone()));
        ui.close_menu();
    }
    ui.menu_button("Mark as", |ui| {
        for s in [Status::Unread, Status::Reading, Status::Finished] {
            if ui.selectable_label(b.status == s, s.label()).clicked() {
                acts.push(Act::SetStatus(b.id.clone(), s));
                ui.close_menu();
            }
        }
    });
    if !collections.is_empty() {
        ui.menu_button("Collections", |ui| {
            for c in collections {
                let mut on = c.books.contains(&b.id);
                if ui.checkbox(&mut on, &c.name).clicked() {
                    acts.push(Act::ToggleCollection(b.id.clone(), c.id));
                }
            }
        });
    }
    ui.separator();
    if ui.button("Edit details…").clicked() {
        acts.push(Act::Edit(b.id.clone()));
        ui.close_menu();
    }
    if ui.button("Show in folder").clicked() {
        acts.push(Act::ShowInFolder(b.id.clone()));
        ui.close_menu();
    }
    if ui.button("Open with default app").clicked() {
        acts.push(Act::OpenExternal(b.id.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Remove from library…").clicked() {
        acts.push(Act::Remove(b.id.clone()));
        ui.close_menu();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn book_card(
    ui: &mut Ui,
    pal: &Palette,
    covers: &mut crate::covers::CoverCache,
    b: &Book,
    collections: &[Collection],
    w: f32,
    selected: bool,
    appear: f32,
) -> Option<Act> {
    let cover_h = w * 1.5;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, cover_h + 58.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let mut act = None;
    let id = resp.id;
    let hover = widgets::hover_t(ui, id, resp.hovered());
    let press = smooth(ui.ctx(), id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 0.12);
    let sel = smooth(ui.ctx(), id.with("sel"), if selected { 1.0 } else { 0.0 }, 0.25);
    let lift = hover * 5.0 - press * 2.0;
    let enter = (1.0 - appear) * 18.0;
    let mut cover = Rect::from_min_size(rect.min + vec2(0.0, enter - lift), vec2(w, cover_h));
    cover = Rect::from_center_size(cover.center(), cover.size() * (1.0 - press * 0.015));
    let painter_opacity = appear;
    widgets::paint_scope(ui, rect, |ui| {
        ui.multiply_opacity(painter_opacity);
        widgets::shadow(ui, pal, cover, 0.25 + hover * 0.75, 6);
        let tex = covers.get(ui.ctx(), &b.id, b.has_cover);
        widgets::paint_cover(ui, pal, cover, tex, &b.title, &b.author, 6);
        if sel > 0.01 {
            ui.painter().rect_stroke(
                cover.expand(4.0),
                CornerRadius::same(9),
                Stroke::new(1.5_f32, alpha(pal.text, sel)),
                StrokeKind::Middle,
            );
        }
        // progress
        if b.progress > 0.005 && b.status != Status::Finished {
            let pr = Rect::from_min_size(pos2(cover.left() + 8.0, cover.bottom() - 10.0), vec2(cover.width() - 16.0, 3.0));
            ui.painter().rect_filled(pr.expand(3.0), CornerRadius::same(4), alpha(pal.bg, 0.85));
            widgets::progress_line(ui, pal, pr, b.progress, id.with("prog"));
        }
        if b.status == Status::Finished {
            let c = pos2(cover.right() - 14.0, cover.top() + 14.0);
            ui.painter().circle_filled(c, 10.0, pal.text);
            icons::paint(ui.painter(), Rect::from_center_size(c, vec2(13.0, 13.0)), Icon::Check, pal.inverse);
        }
        if b.favorite {
            let c = pos2(cover.left() + 14.0, cover.top() + 14.0);
            ui.painter().circle_filled(c, 10.0, alpha(pal.bg, 0.9));
            icons::paint(ui.painter(), Rect::from_center_size(c, vec2(12.0, 12.0)), Icon::HeartFilled, pal.text);
        }
        let ty = rect.top() + cover_h + 12.0 + enter;
        let title = ui.painter().layout(util::truncate(&b.title, 60), FontId::new(14.0, fam("ui-bold")), pal.text, w);
        let rows = title.rows.len();
        let title = if rows > 2 {
            ui.painter().layout(util::truncate(&b.title, 30), FontId::new(14.0, fam("ui-bold")), pal.text, w)
        } else {
            title
        };
        let th = title.size().y;
        ui.painter().galley(pos2(rect.left(), ty), title, pal.text);
        let meta = if b.status == Status::Reading && b.progress > 0.0 {
            format!("{} · {:.0}%", util::truncate(b.display_author(), 22), b.progress * 100.0)
        } else {
            util::truncate(b.display_author(), 30)
        };
        ui.painter().text(pos2(rect.left(), ty + th + 3.0), Align2::LEFT_TOP, meta, FontId::proportional(12.5), pal.dim);
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if crate::platform::mobile() {
        // Touch: tap reads, long-press shows details.
        if resp.secondary_clicked() {
            return Some(Act::Select(b.id.clone()));
        } else if resp.clicked() {
            return Some(Act::Open(b.id.clone()));
        }
        return None;
    }
    if resp.double_clicked() {
        act = Some(Act::Open(b.id.clone()));
    } else if resp.clicked() {
        act = Some(Act::Select(b.id.clone()));
    }
    let mut menu_acts = vec![];
    resp.context_menu(|ui| book_menu(ui, b, collections, &mut menu_acts));
    if let Some(a) = menu_acts.pop() {
        act = Some(a);
    }
    act
}

pub(crate) fn book_row(
    ui: &mut Ui,
    pal: &Palette,
    covers: &mut crate::covers::CoverCache,
    b: &Book,
    collections: &[Collection],
    selected: bool,
    appear: f32,
) -> Option<Act> {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let id = resp.id;
    let hover = widgets::hover_t(ui, id, resp.hovered());
    let sel = smooth(ui.ctx(), id.with("sel"), if selected { 1.0 } else { 0.0 }, 0.2);
    let mut act = None;
    widgets::paint_scope(ui, rect, |ui| {
        ui.multiply_opacity(appear);
        let r = rect.translate(vec2((1.0 - appear) * 16.0, 0.0));
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(10), alpha(pal.hover, (hover * 0.7).max(sel)));
        let cover = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 8.0), vec2(37.0, 56.0));
        let tex = covers.get(ui.ctx(), &b.id, b.has_cover);
        widgets::paint_cover(ui, pal, cover, tex, &b.title, "", 3);
        let x = cover.right() + 16.0;
        let p = ui.painter();
        p.text(pos2(x, r.top() + 22.0), Align2::LEFT_CENTER, util::truncate(&b.title, 70), FontId::new(14.5, fam("ui-bold")), pal.text);
        p.text(pos2(x, r.top() + 44.0), Align2::LEFT_CENTER, util::truncate(b.display_author(), 60), FontId::proportional(13.0), pal.dim);

        let right = r.right() - 16.0;
        let last = b.last_opened.map(util::fmt_relative).unwrap_or_else(|| "Never opened".into());
        p.text(pos2(right, r.center().y), Align2::RIGHT_CENTER, last, FontId::proportional(12.5), pal.faint);
        let prog_x = right - 270.0;
        if r.width() > 760.0 {
            let pr = Rect::from_min_size(pos2(prog_x, r.center().y - 1.5), vec2(110.0, 3.0));
            if b.status == Status::Finished {
                p.text(pos2(prog_x, r.center().y), Align2::LEFT_CENTER, "Finished", FontId::proportional(12.5), pal.dim);
            } else {
                widgets::progress_line(ui, pal, pr, b.progress, id.with("prog"));
                ui.painter().text(pos2(pr.right() + 10.0, r.center().y), Align2::LEFT_CENTER, format!("{:.0}%", b.progress * 100.0), FontId::proportional(12.5), pal.dim);
            }
            let fx = prog_x - 110.0;
            ui.painter().text(pos2(fx, r.center().y), Align2::LEFT_CENTER, b.format.label(), FontId::proportional(12.0), pal.faint);
            for s in 0..b.rating {
                icons::star(ui.painter(), pos2(fx - 80.0 + s as f32 * 13.0, r.center().y), 5.0, true, pal.dim);
            }
        }
        if b.favorite {
            icons::paint(ui.painter(), Rect::from_center_size(pos2(cover.right() + 2.0, cover.top() + 2.0), vec2(12.0, 12.0)), Icon::HeartFilled, pal.text);
        }
    });
    if crate::platform::mobile() {
        // Touch: tap reads, long-press shows details.
        if resp.secondary_clicked() {
            return Some(Act::Select(b.id.clone()));
        } else if resp.clicked() {
            return Some(Act::Open(b.id.clone()));
        }
        return None;
    }
    if resp.double_clicked() {
        act = Some(Act::Open(b.id.clone()));
    } else if resp.clicked() {
        act = Some(Act::Select(b.id.clone()));
    }
    let mut menu_acts = vec![];
    resp.context_menu(|ui| book_menu(ui, b, collections, &mut menu_acts));
    if let Some(a) = menu_acts.pop() {
        act = Some(a);
    }
    act
}

pub(crate) fn continue_card(ui: &mut Ui, pal: &Palette, covers: &mut crate::covers::CoverCache, b: &Book, w: f32, appear: f32) -> Option<Act> {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 132.0), Sense::click());
    let id = resp.id;
    let hover = widgets::hover_t(ui, id, resp.hovered());
    let r = rect.translate(vec2(0.0, (1.0 - appear) * 14.0 - hover * 3.0));
    widgets::paint_scope(ui, rect, |ui| {
        ui.multiply_opacity(appear);
        widgets::shadow(ui, pal, r, hover * 0.8, 14);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(14), pal.surface);
        p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0_f32, lerp_color(pal.border, pal.border_strong, hover)), StrokeKind::Inside);
        let cover = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(69.0, 104.0));
        let tex = covers.get(ui.ctx(), &b.id, b.has_cover);
        widgets::paint_cover(ui, pal, cover, tex, &b.title, "", 4);
        let x = cover.right() + 16.0;
        let tw = r.right() - x - 16.0;
        let p = ui.painter();
        let g = p.layout(util::truncate(&b.title, 60), FontId::new(17.0, fam("serif")), pal.text, tw);
        let gh = g.size().y.min(44.0);
        p.galley(pos2(x, r.top() + 16.0), g, pal.text);
        p.text(pos2(x, r.top() + 22.0 + gh), Align2::LEFT_TOP, util::truncate(b.display_author(), 36), FontId::proportional(12.5), pal.dim);
        let pr = Rect::from_min_size(pos2(x, r.bottom() - 30.0), vec2(tw - 50.0, 3.0));
        widgets::progress_line(ui, pal, pr, b.progress, id.with("prog"));
        ui.painter().text(pos2(r.right() - 16.0, pr.center().y), Align2::RIGHT_CENTER, format!("{:.0}%", b.progress * 100.0), FontId::new(12.5, fam("ui-bold")), pal.text);
        let label = b.last_opened.map(util::fmt_relative).unwrap_or_default();
        ui.painter().text(pos2(x, r.bottom() - 16.0), Align2::LEFT_CENTER, label, FontId::proportional(11.5), pal.faint);
        // arrow nudges on hover
        let ax = r.right() - 22.0 + hover * 4.0;
        icons::paint(ui.painter(), Rect::from_center_size(pos2(ax, r.top() + 24.0), vec2(14.0, 14.0)), Icon::ChevronRight, alpha(pal.text, hover));
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        Some(Act::Open(b.id.clone()))
    } else {
        None
    }
}

pub(crate) fn apply_acts(app: &mut App, ctx: &egui::Context, acts: Vec<Act>) {
    for a in acts {
        match a {
            Act::Select(id) => {
                app.lui.selected = if app.lui.selected.as_deref() == Some(id.as_str()) { None } else { Some(id) };
            }
            Act::Open(id) => app.open_book(ctx, &id),
            Act::ToggleFav(id) => {
                if let Some(b) = app.lib.book_mut(&id) {
                    b.favorite = !b.favorite;
                    app.dirty = true;
                }
            }
            Act::SetStatus(id, s) => set_status(app, &id, s),
            Act::ToggleCollection(id, cid) => {
                if let Some(c) = app.lib.collections.iter_mut().find(|c| c.id == cid) {
                    if let Some(p) = c.books.iter().position(|b| *b == id) {
                        c.books.remove(p);
                    } else {
                        c.books.push(id);
                    }
                    app.dirty = true;
                }
            }
            Act::Edit(id) => {
                if let Some(b) = app.lib.book(&id) {
                    app.lui.edit = Some(EditState {
                        id: id.clone(),
                        title: b.title.clone(),
                        author: b.author.clone(),
                        tags: b.tags.join(", "),
                        description: b.description.clone(),
                        publisher: b.publisher.clone(),
                        year: b.year.clone(),
                        language: b.language.clone(),
                        opened: app.now,
                    });
                }
            }
            Act::ShowInFolder(id) => {
                if let Some(b) = app.lib.book(&id) {
                    crate::platform::reveal(&b.path);
                }
            }
            Act::OpenExternal(id) => {
                if let Some(b) = app.lib.book(&id) {
                    crate::platform::open_external(&b.path);
                }
            }
            Act::Remove(id) => app.lui.confirm_remove = Some((id, app.now)),
        }
    }
}

pub fn set_status(app: &mut App, id: &str, s: Status) {
    if let Some(b) = app.lib.book_mut(id) {
        b.status = s;
        match s {
            Status::Finished => {
                b.finished_at = Some(util::now_ts());
                b.progress = 1.0;
            }
            Status::Unread => {
                b.finished_at = None;
            }
            Status::Reading => {
                b.finished_at = None;
                if b.progress >= 1.0 {
                    b.progress = 0.0;
                    b.position = Default::default();
                }
            }
        }
        app.dirty = true;
    }
}

// ───────────────────────────── Detail panel ─────────────────────────────

pub fn detail_panel(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    if let Some(s) = &app.lui.selected {
        if app.lib.book(s).is_none() {
            app.lui.selected = None;
        } else {
            app.lui.detail_last = Some(s.clone());
        }
    }
    let open = app.lui.selected.is_some();
    let Some(id) = app.lui.detail_last.clone() else { return };
    let mut acts = vec![];
    egui::SidePanel::right("detail")
        .exact_width(360.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(pal.surface).inner_margin(egui::Margin::same(0)))
        .show_animated(ctx, open, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0_f32, pal.border));
            let Some(b) = app.lib.books.iter().find(|b| b.id == id).cloned() else { return };
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 18, bottom: 28 }).show(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if widgets::icon_button(ui, &pal, Icon::Close, "Close", false).clicked() {
                            app.lui.selected = None;
                        }
                    });
                    detail_body(app, ui, &b, &mut acts);
                });
            });
        });
    apply_acts(app, ctx, acts);
}

pub(crate) fn divider(ui: &mut Ui, pal: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, pal.border);
}

fn chip(ui: &mut Ui, pal: &Palette, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.5), pal.text);
    let (r, _) = ui.allocate_exact_size(g.size() + vec2(18.0, 10.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(12), pal.hover);
    ui.painter().galley(r.center() - g.size() / 2.0, g, pal.text);
}

fn toggle_chip(ui: &mut Ui, pal: &Palette, text: &str, on: bool, id: Id) -> egui::Response {
    let t = smooth(ui.ctx(), id, if on { 1.0 } else { 0.0 }, 0.2);
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.5), pal.text);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 10.0), Sense::click());
    let h = widgets::hover_t(ui, id, resp.hovered());
    let fill = lerp_color(lerp_color(pal.surface, pal.hover, h), pal.text, t);
    ui.painter().rect_filled(r, CornerRadius::same(12), fill);
    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0_f32, lerp_color(pal.border_strong, pal.text, t)), StrokeKind::Inside);
    let tc = lerp_color(pal.text, pal.inverse, t);
    ui.painter().galley(r.center() - g.size() / 2.0, g, tc);
    resp
}

/// Everything in the book details view (desktop side panel and phone sheet).
pub(crate) fn detail_body(app: &mut App, ui: &mut Ui, b: &Book, acts: &mut Vec<Act>) {
    let pal = app.pal;
    ui.vertical_centered(|ui| {
        let (cr, _) = ui.allocate_exact_size(vec2(180.0, 270.0), Sense::hover());
        widgets::shadow(ui, &pal, cr, 1.0, 6);
        let tex = app.covers.get(ui.ctx(), &b.id, b.has_cover);
        widgets::paint_cover(ui, &pal, cr, tex, &b.title, &b.author, 6);
        ui.add_space(18.0);
        ui.label(RichText::new(&b.title).font(FontId::new(22.0, fam("serif"))).color(pal.text));
        ui.add_space(2.0);
        ui.label(RichText::new(b.display_author()).size(14.0).color(pal.dim));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let label = match (b.status, b.progress > 0.0) {
                (Status::Finished, _) => "Read again",
                (_, true) => "Continue reading",
                _ => "Start reading",
            };
            let bw = 250.0;
            ui.add_space((ui.available_width() - bw).max(0.0) / 2.0);
            if widgets::primary_button(ui, &pal, label).clicked() {
                acts.push(Act::Open(b.id.clone()));
            }
            let fav = widgets::icon_button_sized(ui, &pal, if b.favorite { Icon::HeartFilled } else { Icon::Heart }, if b.favorite { "Unfavorite" } else { "Favorite" }, false, 38.0);
            if fav.clicked() {
                acts.push(Act::ToggleFav(b.id.clone()));
            }
        });
    });
    ui.add_space(20.0);

    // progress
    let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
    widgets::progress_line(ui, &pal, pr, b.progress, Id::new(("detail-prog", &b.id)));
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{:.0}% complete", b.progress * 100.0)).size(12.5).color(pal.dim));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{} read", util::fmt_duration(b.reading_secs))).size(12.5).color(pal.dim));
        });
    });
    ui.add_space(14.0);

    let mut st_idx = match b.status {
        Status::Unread => 0,
        Status::Reading => 1,
        Status::Finished => 2,
    };
    if widgets::segmented(ui, &pal, Id::new(("status", &b.id)), &mut st_idx, &["Unread", "Reading", "Finished"], ui.available_width()) {
        let s = [Status::Unread, Status::Reading, Status::Finished][st_idx];
        acts.push(Act::SetStatus(b.id.clone(), s));
    }
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Rating").color(pal.dim));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut r = b.rating;
            if widgets::stars(ui, &pal, &mut r, 16.0) {
                if let Some(bm) = app.lib.book_mut(&b.id) {
                    bm.rating = r;
                    app.dirty = true;
                }
            }
        });
    });
    ui.add_space(12.0);
    divider(ui, &pal);
    ui.add_space(12.0);

    let rows: Vec<(&str, String)> = vec![
        ("Format", b.format.label().to_string()),
        ("Size", util::fmt_size(b.file_size)),
        ("Added", util::fmt_date(b.added)),
        ("Last read", b.last_opened.map(util::fmt_relative).unwrap_or_else(|| "—".into())),
        ("Publisher", if b.publisher.is_empty() { "—".into() } else { b.publisher.clone() }),
        ("Year", if b.year.is_empty() { "—".into() } else { b.year.clone() }),
        ("Language", if b.language.is_empty() { "—".into() } else { b.language.clone() }),
        ("Sections", if b.total_sections == 0 { "—".into() } else { b.total_sections.to_string() }),
        ("Bookmarks", b.bookmarks.len().to_string()),
        ("Highlights", b.highlights.len().to_string()),
    ];
    egui::Grid::new(("meta", &b.id)).num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).size(13.0).color(pal.faint));
            ui.label(RichText::new(v).size(13.0).color(pal.text));
            ui.end_row();
        }
    });
    if !b.path.exists() {
        ui.add_space(8.0);
        ui.label(RichText::new("File is missing from disk").size(12.5).color(pal.text).strong());
    }

    if !b.tags.is_empty() {
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            for t in &b.tags {
                chip(ui, &pal, &format!("#{t}"));
            }
        });
    }
    if !app.lib.collections.is_empty() {
        ui.add_space(14.0);
        widgets::section_title(ui, &pal, "Collections");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for c in &app.lib.collections {
                let on = c.books.contains(&b.id);
                if toggle_chip(ui, &pal, &c.name, on, Id::new(("cchip", c.id, &b.id))).clicked() {
                    acts.push(Act::ToggleCollection(b.id.clone(), c.id));
                }
            }
        });
    }
    if !b.description.trim().is_empty() {
        ui.add_space(16.0);
        divider(ui, &pal);
        ui.add_space(12.0);
        ui.label(RichText::new(util::truncate(&b.description, 1200)).font(FontId::new(14.0, fam("serif"))).color(pal.dim));
    }
    ui.add_space(16.0);
    divider(ui, &pal);
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if widgets::ghost_button(ui, &pal, Some(Icon::Edit), "Edit").clicked() {
            acts.push(Act::Edit(b.id.clone()));
        }
        if !cfg!(target_os = "android") {
            if widgets::ghost_button(ui, &pal, Some(Icon::Folder), "Folder").clicked() {
                acts.push(Act::ShowInFolder(b.id.clone()));
            }
            if widgets::ghost_button(ui, &pal, Some(Icon::External), "Open").clicked() {
                acts.push(Act::OpenExternal(b.id.clone()));
            }
        }
        if widgets::ghost_button(ui, &pal, Some(Icon::Trash), "Remove").clicked() {
            acts.push(Act::Remove(b.id.clone()));
        }
    });
}

/// Phone layout: book details in a bottom sheet (long-press a book).
pub fn detail_sheet(app: &mut App, ctx: &egui::Context) {
    if let Some(s) = &app.lui.selected {
        if app.lib.book(s).is_none() {
            app.lui.selected = None;
        } else {
            app.lui.detail_last = Some(s.clone());
        }
    }
    let open = app.lui.selected.is_some();
    let Some(id) = app.lui.detail_last.clone() else { return };
    let Some(b) = app.lib.books.iter().find(|b| b.id == id).cloned() else { return };
    let mut acts = vec![];
    let pal = app.pal;
    let dismissed = crate::ui::sheet(ctx, "detail", &pal, open, |ui| {
        detail_body(app, ui, &b, &mut acts);
        ui.add_space(8.0);
    });
    if dismissed {
        app.lui.selected = None;
    }
    // Reading, editing or removing closes the sheet first.
    if acts.iter().any(|a| matches!(a, Act::Open(_) | Act::Edit(_) | Act::Remove(_))) {
        app.lui.selected = None;
    }
    apply_acts(app, ctx, acts);
}

// ───────────────────────────── Dialogs ─────────────────────────────

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let now = app.now;

    if let Some(mut e) = app.lui.edit.take() {
        let mut save = false;
        let mut cancel = false;
        let dismissed = crate::ui::modal(ctx, "edit", &pal, e.opened, now, 520.0, |ui| {
            ui.label(RichText::new("Edit details").font(FontId::new(22.0, fam("serif"))).color(pal.text));
            ui.add_space(12.0);
            let field = |ui: &mut Ui, label: &str, v: &mut String| {
                ui.label(RichText::new(label).size(12.5).color(pal.dim));
                ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                ui.add_space(6.0);
            };
            field(ui, "Title", &mut e.title);
            field(ui, "Author", &mut e.author);
            field(ui, "Tags (comma separated)", &mut e.tags);
            ui.columns(3, |c| {
                field(&mut c[0], "Publisher", &mut e.publisher);
                field(&mut c[1], "Year", &mut e.year);
                field(&mut c[2], "Language", &mut e.language);
            });
            ui.label(RichText::new("Description").size(12.5).color(pal.dim));
            ui.add(egui::TextEdit::multiline(&mut e.description).desired_rows(4).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, &pal, Some(Icon::Books), "Change cover…").clicked() {
                    app.pick(ctx, crate::worker::Pick::Cover(e.id.clone()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::primary_button(ui, &pal, "Save").clicked() {
                        save = true;
                    }
                    if widgets::ghost_button(ui, &pal, None, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if save {
            if let Some(b) = app.lib.book_mut(&e.id) {
                b.title = e.title.trim().to_string();
                b.author = e.author.trim().to_string();
                b.tags = e
                    .tags
                    .split(',')
                    .map(|t| t.trim().trim_start_matches('#').to_lowercase())
                    .filter(|t| !t.is_empty())
                    .collect();
                b.tags.dedup();
                b.description = e.description.clone();
                b.publisher = e.publisher.trim().to_string();
                b.year = e.year.trim().to_string();
                b.language = e.language.trim().to_string();
            }
            app.dirty = true;
            app.toast("Saved");
        } else if !(cancel || dismissed) {
            app.lui.edit = Some(e);
        }
    }

    if let Some((id, opened)) = app.lui.confirm_remove.clone() {
        let title = app.lib.book(&id).map(|b| b.title.clone()).unwrap_or_default();
        let mut close = false;
        let mut remove = false;
        let mut delete_file = false;
        let dismissed = crate::ui::modal(ctx, "remove", &pal, opened, now, 440.0, |ui| {
            ui.label(RichText::new("Remove this book?").font(FontId::new(22.0, fam("serif"))).color(pal.text));
            ui.add_space(6.0);
            ui.label(RichText::new(format!("“{}” will be removed from your library, along with its bookmarks and highlights.", title)).color(pal.dim));
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, &pal, Some(Icon::Trash), "Also delete file").clicked() {
                    remove = true;
                    delete_file = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::primary_button(ui, &pal, "Remove").clicked() {
                        remove = true;
                    }
                    if widgets::ghost_button(ui, &pal, None, "Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        if remove {
            if delete_file {
                if let Some(b) = app.lib.book(&id) {
                    let _ = std::fs::remove_file(&b.path);
                }
            }
            app.lib.remove_book(&id);
            app.covers.invalidate(&id);
            if app.lui.selected.as_deref() == Some(id.as_str()) {
                app.lui.selected = None;
            }
            app.dirty = true;
            app.toast(if delete_file { "Book and file deleted" } else { "Removed from library" });
        }
        if remove || close || dismissed {
            app.lui.confirm_remove = None;
        }
    }

    if let Some((cid, mut name, opened)) = app.lui.rename_collection.take() {
        let mut done = false;
        let dismissed = crate::ui::modal(ctx, "rename", &pal, opened, now, 400.0, |ui| {
            ui.label(RichText::new(if cid == 0 { "New collection" } else { "Rename collection" }).font(FontId::new(20.0, fam("serif"))).color(pal.text));
            ui.add_space(10.0);
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            if now - opened < 0.1 {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = true;
            }
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, &pal, if cid == 0 { "Create" } else { "Rename" }).clicked() {
                    done = true;
                }
            });
        });
        if done && !name.trim().is_empty() && cid == 0 {
            let id = app.lib.new_id();
            app.lib.collections.push(Collection { id, name: name.trim().to_string(), books: vec![] });
            app.lui.filter = Filter::Collection(id);
            app.lui.appear_t0 = now;
            app.dirty = true;
        } else if done && !name.trim().is_empty() {
            if let Some(c) = app.lib.collections.iter_mut().find(|c| c.id == cid) {
                c.name = name.trim().to_string();
                app.dirty = true;
            }
        } else if !dismissed && !done {
            app.lui.rename_collection = Some((cid, name, opened));
        }
    }
}
