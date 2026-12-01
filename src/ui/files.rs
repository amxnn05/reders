//! Built-in file browser, used on Android (and in the desktop phone preview)
//! in place of system file dialogs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

use crate::app::App;
use crate::fonts::fam;
use crate::icons::{self, Icon};
use crate::model::Format;
use crate::platform;
use crate::theme::{alpha, lerp_color};
use crate::util::{self, progress_since};
use crate::widgets::{self, smooth};
use crate::worker::Pick;

struct Entry {
    path: PathBuf,
    name: String,
    dir: bool,
    size: u64,
}

pub struct FileBrowser {
    pub kind: Pick,
    dir: PathBuf,
    entries: Vec<Entry>,
    selected: HashSet<PathBuf>,
    pub opened: f64,
    dir_t0: f64,
    error: Option<String>,
    access: bool,
    last_check: f64,
    closing: Option<f64>,
}

fn wants(kind: &Pick, path: &Path) -> bool {
    match kind {
        Pick::Cover(_) => matches!(
            path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(),
            Some("png" | "jpg" | "jpeg" | "webp")
        ),
        Pick::Books => Format::from_path(path).is_some(),
        _ => false,
    }
}

impl FileBrowser {
    pub fn new(kind: Pick, now: f64) -> Self {
        let start = platform::shortcut_dirs()
            .into_iter()
            .find(|(n, _)| n == "Books" || n == "Download")
            .map(|(_, p)| p)
            .unwrap_or_else(platform::home_dir);
        let mut b = Self {
            kind,
            dir: start,
            entries: vec![],
            selected: HashSet::new(),
            opened: now,
            dir_t0: now,
            error: None,
            access: platform::has_storage_access(),
            last_check: now,
            closing: None,
        };
        b.load(now);
        b
    }

    fn load(&mut self, now: f64) {
        self.entries.clear();
        self.error = None;
        self.dir_t0 = now;
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let path = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let dir = path.is_dir();
                    if !dir && !wants(&self.kind, &path) {
                        continue;
                    }
                    let size = if dir { 0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
                    self.entries.push(Entry { path, name, dir, size });
                }
                self.entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| util::natural_key(&a.name).cmp(&util::natural_key(&b.name))));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn go(&mut self, dir: PathBuf, now: f64) {
        self.dir = dir;
        self.selected.clear();
        self.load(now);
    }

    fn picks_folder(&self) -> bool {
        matches!(self.kind, Pick::BookFolder | Pick::LibraryFolder)
    }

    fn title(&self) -> &'static str {
        match self.kind {
            Pick::Books => "Add books",
            Pick::BookFolder => "Add a folder",
            Pick::LibraryFolder => "Choose a library folder",
            Pick::Cover(_) => "Choose a cover",
            Pick::ExportNotes { .. } => "Export",
        }
    }
}

/// Draws the browser if open. Picked paths are delivered through `App::on_picked`.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut fb) = app.browser.take() else { return };
    let pal = app.pal;
    let now = app.now;
    let safe = platform::safe_area(ctx);
    let screen = ctx.screen_rect();
    let t_in = progress_since(now, fb.opened, 0.36);
    let t_out = fb.closing.map(|c| progress_since(now, c, 0.28)).unwrap_or(0.0);
    let t = t_in * (1.0 - t_out);
    if t_in < 1.0 || fb.closing.is_some() {
        ctx.request_repaint();
    }
    if fb.closing.is_some() && t_out >= 1.0 {
        return; // fully closed: drop it
    }
    // Re-check storage permission while waiting for the user to grant it in Settings.
    if !fb.access {
        if now - fb.last_check > 0.8 {
            fb.last_check = now;
            fb.access = platform::has_storage_access();
            if fb.access {
                fb.load(now);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
    }

    let mut result: Option<Vec<PathBuf>> = None;
    let mut close = false;
    let mut go_to: Option<PathBuf> = None;

    egui::Area::new(Id::new("file-browser"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(0.0, 0.0))
        .show(ctx, |ui| {
            let off = (1.0 - t) * 60.0;
            let panel = screen.translate(vec2(0.0, off));
            ui.allocate_rect(screen, Sense::click());
            ui.set_opacity(t);
            ui.painter().rect_filled(panel, 0.0, pal.bg);
            let inner = Rect::from_min_max(
                panel.min + vec2(18.0, safe.top as f32 + 10.0),
                panel.max - vec2(18.0, safe.bottom as f32 + 12.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                // Header
                ui.horizontal(|ui| {
                    if widgets::icon_button_sized(ui, &pal, Icon::Close, "Close", false, 40.0).clicked() {
                        close = true;
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(fb.title()).font(FontId::new(22.0, fam("serif"))).color(pal.text));
                });
                ui.add_space(10.0);

                if !fb.access {
                    permission_card(ui, &pal);
                    return;
                }

                // Shortcuts
                egui::ScrollArea::horizontal().id_salt("fb-shortcuts").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for (name, p) in platform::shortcut_dirs() {
                            let on = fb.dir == p;
                            if chip(ui, &pal, &name, on, Id::new(("fb-sc", &name))).clicked() && !on {
                                go_to = Some(p);
                            }
                        }
                    });
                });
                ui.add_space(10.0);

                // Path row with an up button
                ui.horizontal(|ui| {
                    let can_up = fb.dir.parent().is_some() && fb.dir != Path::new("/storage/emulated/0") && fb.dir != Path::new("/");
                    ui.add_enabled_ui(can_up, |ui| {
                        if widgets::icon_button_sized(ui, &pal, Icon::Back, "Up", false, 36.0).clicked() {
                            go_to = fb.dir.parent().map(|p| p.to_path_buf());
                        }
                    });
                    let shown = fb.dir.to_string_lossy().replace("/storage/emulated/0", "Phone");
                    ui.label(RichText::new(util::truncate(&shown, 48)).size(13.0).color(pal.dim));
                });
                ui.add_space(6.0);

                let footer_h = if matches!(fb.kind, Pick::Cover(_)) { 0.0 } else { 64.0 };
                let list_h = (ui.available_height() - footer_h).max(80.0);
                let appear = progress_since(now, fb.dir_t0, 0.3);
                if appear < 1.0 {
                    ctx.request_repaint();
                }
                egui::ScrollArea::vertical()
                    .id_salt(("fb-list", &fb.dir))
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.multiply_opacity(appear);
                        ui.add_space((1.0 - appear) * 10.0);
                        if let Some(e) = &fb.error {
                            empty(ui, &pal, "Can't open this folder", e);
                            return;
                        }
                        let files = fb.entries.iter().filter(|e| !e.dir).count();
                        if fb.entries.is_empty() {
                            empty(ui, &pal, "Nothing here", if fb.picks_folder() { "This folder is empty." } else { "No books or sub-folders in this folder." });
                        }
                        let mut toggle: Option<PathBuf> = None;
                        for e in &fb.entries {
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let sel = fb.selected.contains(&e.path);
                            let h = widgets::hover_t(ui, resp.id, resp.is_pointer_button_down_on());
                            let s = smooth(ctx, resp.id.with("sel"), if sel { 1.0 } else { 0.0 }, 0.18);
                            ui.painter().rect_filled(rect, CornerRadius::same(12), alpha(pal.hover, h.max(s * 0.8)));
                            let ir = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(20.0, 20.0));
                            icons::paint(ui.painter(), ir, if e.dir { Icon::Folder } else { Icon::Books }, if e.dir { pal.text } else { pal.dim });
                            let name_w = rect.width() - 110.0;
                            let g = ui.painter().layout(util::truncate(&e.name, 80), FontId::proportional(15.0), pal.text, name_w);
                            let g = if g.rows.len() > 1 {
                                ui.painter().layout_no_wrap(util::truncate(&e.name, (name_w / 8.5) as usize), FontId::proportional(15.0), pal.text)
                            } else {
                                g
                            };
                            let ty = if e.dir { rect.center().y - g.size().y / 2.0 } else { rect.top() + 10.0 };
                            ui.painter().galley(pos2(rect.left() + 50.0, ty), g, pal.text);
                            if !e.dir {
                                let ext = e.path.extension().map(|x| x.to_string_lossy().to_uppercase()).unwrap_or_default();
                                ui.painter().text(
                                    pos2(rect.left() + 50.0, rect.bottom() - 12.0),
                                    Align2::LEFT_BOTTOM,
                                    format!("{ext} · {}", util::fmt_size(e.size)),
                                    FontId::proportional(12.0),
                                    pal.faint,
                                );
                            }
                            let right = pos2(rect.right() - 22.0, rect.center().y);
                            if e.dir {
                                icons::paint(ui.painter(), Rect::from_center_size(right, vec2(14.0, 14.0)), Icon::ChevronRight, pal.faint);
                            } else if matches!(fb.kind, Pick::Books) {
                                // selection circle
                                ui.painter().circle_stroke(right, 10.0, Stroke::new(1.5_f32, lerp_color(pal.border_strong, pal.text, s)));
                                ui.painter().circle_filled(right, 10.0 * s, pal.text);
                                if s > 0.3 {
                                    icons::paint(ui.painter(), Rect::from_center_size(right, vec2(12.0, 12.0)), Icon::Check, alpha(pal.inverse, s));
                                }
                            }
                            if resp.clicked() {
                                if e.dir {
                                    go_to = Some(e.path.clone());
                                } else if matches!(fb.kind, Pick::Cover(_)) {
                                    result = Some(vec![e.path.clone()]);
                                } else {
                                    toggle = Some(e.path.clone());
                                }
                            }
                        }
                        if let Some(p) = toggle {
                            if !fb.selected.remove(&p) {
                                fb.selected.insert(p);
                            }
                        }
                        if files > 1 && matches!(fb.kind, Pick::Books) {
                            ui.add_space(6.0);
                            ui.vertical_centered(|ui| {
                                let all = fb.selected.len() == files;
                                if widgets::text_button(ui, &pal, if all { "Clear selection" } else { "Select all books here" }, 13.5, pal.dim).clicked() {
                                    if all {
                                        fb.selected.clear();
                                    } else {
                                        fb.selected = fb.entries.iter().filter(|e| !e.dir).map(|e| e.path.clone()).collect();
                                    }
                                }
                            });
                        }
                        ui.add_space(20.0);
                    });

                if footer_h > 0.0 {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        match fb.kind {
                            Pick::Books => {
                                if widgets::ghost_button(ui, &pal, Some(Icon::Folder), "Whole folder").clicked() {
                                    result = Some(vec![fb.dir.clone()]);
                                }
                                let n = fb.selected.len();
                                let label = match n {
                                    0 => "Select books".to_string(),
                                    1 => "Add 1 book".to_string(),
                                    n => format!("Add {n} books"),
                                };
                                ui.add_enabled_ui(n > 0, |ui| {
                                    if widgets::primary_button(ui, &pal, &label).clicked() {
                                        let mut v: Vec<PathBuf> = fb.selected.iter().cloned().collect();
                                        v.sort();
                                        result = Some(v);
                                    }
                                });
                            }
                            _ => {
                                if widgets::primary_button(ui, &pal, "Use this folder").clicked() {
                                    result = Some(vec![fb.dir.clone()]);
                                }
                            }
                        }
                    });
                }
            });
        });

    if let Some(p) = go_to {
        fb.go(p, now);
    }
    if fb.closing.is_none() {
        if let Some(paths) = result {
            let kind = std::mem::replace(&mut fb.kind, Pick::Books);
            fb.closing = Some(now);
            app.browser = Some(fb);
            app.on_picked(ctx, kind, paths);
            return;
        }
        if close {
            fb.closing = Some(now);
        }
    }
    app.browser = Some(fb);
}

/// Back button: go up a folder, or close at the top.
pub fn back(app: &mut App) {
    let now = app.now;
    let Some(fb) = app.browser.as_mut() else { return };
    if fb.closing.is_some() {
        return;
    }
    let top = platform::shortcut_dirs().iter().any(|(_, p)| *p == fb.dir) || fb.dir.parent().is_none();
    if !top && fb.access {
        if let Some(p) = fb.dir.parent().map(|p| p.to_path_buf()) {
            fb.go(p, now);
            return;
        }
    }
    fb.closing = Some(now);
}

pub fn is_open(app: &App) -> bool {
    app.browser.as_ref().map(|b| b.closing.is_none()).unwrap_or(false)
}

fn permission_card(ui: &mut Ui, pal: &crate::theme::Palette) {
    ui.add_space(ui.available_height() * 0.16);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        icons::paint(ui.painter(), r, Icon::Folder, pal.text);
        ui.add_space(14.0);
        ui.label(RichText::new("Allow access to your books").font(FontId::new(22.0, fam("serif"))).color(pal.text));
        ui.add_space(6.0);
        ui.label(RichText::new("Reders reads e-books straight from your phone's storage: Downloads, Books, Documents. Nothing leaves your device.").size(14.0).color(pal.dim));
        ui.add_space(20.0);
        if widgets::primary_button(ui, pal, "Allow access").clicked() {
            platform::request_storage_access();
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Turn on “Allow access to manage all files”, then come back.").size(12.5).color(pal.faint));
    });
}

fn empty(ui: &mut Ui, pal: &crate::theme::Palette, title: &str, sub: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).font(FontId::new(18.0, fam("serif"))).color(pal.text));
        ui.label(RichText::new(sub).size(13.0).color(pal.dim));
    });
}

/// Pill-shaped toggle chip (also used for library filters on the phone).
pub fn chip(ui: &mut Ui, pal: &crate::theme::Palette, text: &str, on: bool, id: Id) -> egui::Response {
    let t = smooth(ui.ctx(), id, if on { 1.0 } else { 0.0 }, 0.22);
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::new(14.0, if on { fam("ui-bold") } else { egui::FontFamily::Proportional }), egui::Color32::PLACEHOLDER);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 36.0), Sense::click());
    let press = smooth(ui.ctx(), id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 0.1);
    let r = Rect::from_center_size(r.center(), r.size() * (1.0 - press * 0.04));
    let fill = lerp_color(lerp_color(pal.surface, pal.hover, press), pal.text, t);
    ui.painter().rect_filled(r, CornerRadius::same(18), fill);
    ui.painter().rect_stroke(r, CornerRadius::same(18), Stroke::new(1.0_f32, lerp_color(pal.border_strong, pal.text, t)), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, lerp_color(pal.text, pal.inverse, t));
    resp
}
