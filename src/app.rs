use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Rect, Sense, Stroke, StrokeKind};

use crate::covers::CoverCache;
use crate::fonts::{self, fam, FontSet};
use crate::icons::{self, Icon};
use crate::model::{Library, Status, ThemePref};
use crate::theme::{self, alpha, Palette};
use crate::ui::library::LibraryUi;
use crate::ui::reader::ReaderState;
use crate::util::{self, progress_since};
use crate::widgets::{self, smooth};
use crate::worker::{self, Msg, PageRenderer};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Library,
    Reader,
    Stats,
    Settings,
}

pub struct Toast {
    pub text: String,
    pub born: f64,
}

#[derive(Default)]
pub struct PaletteState {
    pub query: String,
    pub sel: usize,
    pub opened: f64,
}

pub struct App {
    pub lib: Library,
    pub dirty: bool,
    last_save: f64,
    pub view: View,
    pub view_t0: f64,
    pub pal: Palette,
    applied_dark: f32,
    pub fonts: FontSet,
    pub covers: CoverCache,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub lui: LibraryUi,
    pub reader: Option<ReaderState>,
    pub loading: Option<(String, f64)>,
    pub importing: Option<(usize, usize)>,
    pub toasts: Vec<Toast>,
    pub palette: Option<PaletteState>,
    pub pages: PageRenderer,
    last_tick: Instant,
    read_accum: f64,
    pub last_activity: f64,
    pub now: f64,
    fullscreen: bool,
    picking: bool,
    last_frame: Instant,
    no_vsync: bool,
    wheel_pending: egui::Vec2,
    /// Built-in file browser (phone layout).
    pub browser: Option<crate::ui::files::FileBrowser>,
    pub mobile: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        let fonts = fonts::install(ctx);
        let mut lib = Library::load();
        util::REDUCED_MOTION.store(lib.settings.reduced_motion, std::sync::atomic::Ordering::Relaxed);
        ctx.set_zoom_factor(lib.settings.ui_scale);
        let dark = Self::want_dark(ctx, lib.settings.theme);
        let pal = Palette::lerp(if dark { 1.0 } else { 0.0 });
        theme::apply(ctx, &pal);
        // Prime the theme animation so the first frame does not fade.
        smooth(ctx, Id::new("theme-dark"), pal.dark, 0.0);
        let (tx, rx) = channel();
        let covers = CoverCache::new(ctx, lib.settings.grayscale_covers);
        let pages = PageRenderer::new(tx.clone(), ctx.clone());
        // Drop books whose files disappeared? Keep them but flag as missing in the UI.
        lib.books.iter_mut().for_each(|b| {
            if b.status == Status::Unread && b.progress > 0.0 {
                b.status = Status::Reading;
            }
        });
        let mut app = Self {
            lib,
            dirty: false,
            last_save: 0.0,
            view: View::Library,
            view_t0: 0.0,
            pal,
            applied_dark: pal.dark,
            fonts,
            covers,
            tx,
            rx,
            lui: LibraryUi::default(),
            reader: None,
            loading: None,
            importing: None,
            toasts: vec![],
            palette: None,
            pages,
            last_tick: Instant::now(),
            read_accum: 0.0,
            last_activity: 0.0,
            now: 0.0,
            fullscreen: false,
            picking: false,
            last_frame: Instant::now(),
            no_vsync: std::env::var_os("REDERS_NO_VSYNC").is_some(),
            wheel_pending: egui::Vec2::ZERO,
            browser: None,
            mobile: crate::platform::mobile(),
        };
        ctx.options_mut(|o| o.line_scroll_speed = 64.0);
        // Files passed on the command line: import & open the first one.
        let files: Vec<PathBuf> = args.into_iter().filter(|p| p.exists()).collect();
        if let Some(first) = files.first().cloned() {
            let canon = first.canonicalize().unwrap_or(first.clone());
            if let Some(b) = app.lib.books.iter().find(|b| b.path == canon) {
                let id = b.id.clone();
                app.open_book(ctx, &id);
            } else {
                app.import(ctx, files, Some(canon));
            }
        } else if app.lib.settings.scan_on_start && !app.lib.settings.folders.is_empty() {
            let folders = app.lib.settings.folders.clone();
            app.import_quiet(ctx, folders);
        }
        app
    }

    fn want_dark(ctx: &egui::Context, pref: ThemePref) -> bool {
        match pref {
            ThemePref::Dark => true,
            ThemePref::Light => false,
            ThemePref::System => ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(true),
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            born: self.now,
        });
    }

    pub fn set_view(&mut self, v: View) {
        if self.view != v {
            self.view = v;
            self.view_t0 = self.now;
            if v == View::Library {
                self.lui.appear_t0 = self.now;
            }
        }
    }

    fn known_paths(&self) -> HashSet<PathBuf> {
        self.lib.books.iter().map(|b| b.path.clone()).collect()
    }

    pub fn import(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, open: Option<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.importing = Some((0, 0));
        worker::spawn_import(paths, self.known_paths(), open, self.tx.clone(), ctx.clone());
    }

    fn import_quiet(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        worker::spawn_import(paths, self.known_paths(), None, self.tx.clone(), ctx.clone());
    }

    pub fn import_dialog(&mut self, ctx: &egui::Context, folder: bool) {
        self.pick(ctx, if folder { worker::Pick::BookFolder } else { worker::Pick::Books });
    }

    /// Open a file dialog without blocking the UI thread.
    pub fn pick(&mut self, ctx: &egui::Context, kind: worker::Pick) {
        if crate::platform::in_app_picker() {
            match kind {
                worker::Pick::ExportNotes { name, content } => {
                    let dir = crate::platform::export_dir();
                    let path = dir.join(name.replace(['/', '\\', ':'], "-"));
                    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, content)) {
                        Ok(_) => self.toast(format!("Saved to {}", dir.display().to_string().replace("/storage/emulated/0/", ""))),
                        Err(e) => self.toast(format!("Export failed: {e}")),
                    }
                }
                kind => self.browser = Some(crate::ui::files::FileBrowser::new(kind, self.now)),
            }
            return;
        }
        if self.picking {
            return;
        }
        self.picking = true;
        worker::spawn_pick(kind, self.tx.clone(), ctx.clone());
    }

    pub fn on_picked(&mut self, ctx: &egui::Context, kind: worker::Pick, paths: Vec<PathBuf>) {
        self.picking = false;
        let Some(first) = paths.first().cloned() else { return };
        match kind {
            worker::Pick::Books | worker::Pick::BookFolder => self.import(ctx, paths, None),
            worker::Pick::Cover(id) => {
                let ok = std::fs::read(&first).map(|b| crate::covers::save_cover(&id, &b)).unwrap_or(false);
                if ok {
                    if let Some(b) = self.lib.book_mut(&id) {
                        b.has_cover = true;
                    }
                    self.covers.invalidate(&id);
                    self.dirty = true;
                    self.toast("Cover updated");
                } else {
                    self.toast("Couldn't read that image");
                }
            }
            worker::Pick::LibraryFolder => {
                if !self.lib.settings.folders.contains(&first) {
                    self.lib.settings.folders.push(first.clone());
                    self.dirty = true;
                    self.import(ctx, vec![first], None);
                }
            }
            worker::Pick::ExportNotes { content, .. } => match std::fs::write(&first, content) {
                Ok(_) => self.toast("Notes exported"),
                Err(e) => self.toast(format!("Export failed: {e}")),
            },
        }
    }

    pub fn open_book(&mut self, ctx: &egui::Context, id: &str) {
        let Some(book) = self.lib.book(id) else { return };
        if !book.path.exists() {
            self.toast("That file has moved or been deleted.");
            return;
        }
        self.loading = Some((id.to_string(), self.now));
        worker::spawn_load(book, self.tx.clone(), ctx.clone());
    }

    pub fn reload_book(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.reader.take() {
            r.save_position(&mut self.lib);
            let id = r.book_id.clone();
            self.open_book(ctx, &id);
        }
    }

    pub fn close_reader(&mut self) {
        if let Some(r) = self.reader.take() {
            r.save_position(&mut self.lib);
            self.dirty = true;
        }
        self.set_view(View::Library);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.covers.poll(ctx);
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Imported(b) => {
                    if !self.lib.books.iter().any(|x| x.id == b.id) {
                        self.lib.books.push(*b);
                        self.dirty = true;
                    }
                }
                Msg::ImportProgress(d, t) => {
                    if self.importing.is_some() {
                        self.importing = Some((d, t));
                    }
                }
                Msg::ImportDone { added, open } => {
                    if self.importing.is_some() {
                        self.toast(match added {
                            0 => "No new books found".to_string(),
                            1 => "Added 1 book".to_string(),
                            n => format!("Added {n} books"),
                        });
                    }
                    self.importing = None;
                    self.lib.save();
                    if let Some(p) = open {
                        if let Some(id) = self.lib.books.iter().find(|b| b.path == p).map(|b| b.id.clone()) {
                            self.open_book(ctx, &id);
                        }
                    }
                }
                Msg::DocLoaded { book_id, result } => {
                    if self.loading.as_ref().map(|l| l.0 != book_id).unwrap_or(true) {
                        continue;
                    }
                    self.loading = None;
                    match result {
                        Ok(doc) => {
                            if let Some(b) = self.lib.book_mut(&book_id) {
                                b.last_opened = Some(util::now_ts());
                                if b.status == Status::Unread {
                                    b.status = Status::Reading;
                                }
                                b.total_sections = doc.sections();
                                let book = b.clone();
                                self.pages.set_active(&book_id);
                                self.reader = Some(ReaderState::new(&book, doc, self.now));
                                self.lib.stats.sessions += 1;
                                self.dirty = true;
                                self.set_view(View::Reader);
                            }
                        }
                        Err(e) => self.toast(format!("Couldn't open: {e}")),
                    }
                }
                Msg::Page { book_id, page, width, image } => {
                    if let Some(r) = self.reader.as_mut().filter(|r| r.book_id == book_id) {
                        r.on_page(ctx, page, width, image, self.now);
                    }
                }
                Msg::Image { book_id, key, image } => {
                    if let Some(r) = self.reader.as_mut().filter(|r| r.book_id == book_id) {
                        r.on_image(ctx, key, image, self.now);
                    }
                }
                Msg::Picked(kind, paths) => self.on_picked(ctx, kind, paths),
                Msg::PdfText { book_id, pages } => {
                    if let Some(r) = self.reader.as_mut().filter(|r| r.book_id == book_id) {
                        r.pdf_text = Some(pages);
                        r.run_search();
                    }
                }
            }
        }
    }

    fn track_reading(&mut self, ctx: &egui::Context) {
        let elapsed = self.last_tick.elapsed().as_secs_f64();
        self.last_tick = Instant::now();
        let focused = ctx.input(|i| i.focused);
        if self.view == View::Reader && focused && self.now - self.last_activity < 180.0 {
            self.read_accum += elapsed.min(2.0);
            if self.read_accum >= 1.0 {
                let secs = self.read_accum.floor();
                self.read_accum -= secs;
                if let Some(id) = self.reader.as_ref().map(|r| r.book_id.clone()) {
                    self.lib.add_reading_time(&id, secs as u64);
                    self.dirty = true;
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    /// Replace egui's short linear wheel smoothing with an eased glide:
    /// each notch of a mouse wheel is spread over ~0.25 s (exponential ease-out),
    /// frame-rate independent so it stays silky at 144 Hz. Touchpads pass through.
    fn smooth_wheel(&mut self, ctx: &egui::Context) {
        let (raw, zoom, dt) = ctx.input(|i| (i.raw_scroll_delta, i.modifiers.command, i.unstable_dt));
        if zoom {
            self.wheel_pending = egui::Vec2::ZERO;
            return;
        }
        let touchpad = raw != egui::Vec2::ZERO && raw.length() < 8.0;
        if touchpad || util::reduced_motion() {
            let flush = self.wheel_pending + raw;
            self.wheel_pending = egui::Vec2::ZERO;
            if flush != egui::Vec2::ZERO {
                ctx.input_mut(|i| i.smooth_scroll_delta = flush);
            }
            return;
        }
        self.wheel_pending += raw;
        if self.wheel_pending == egui::Vec2::ZERO {
            return;
        }
        // dt of the first frame after idling can be huge; clamp to one 60-240 Hz frame.
        let dt = dt.clamp(1.0 / 240.0, 1.0 / 60.0);
        let k = 1.0 - (-dt / 0.075).exp();
        let mut emit = self.wheel_pending * k;
        if self.wheel_pending.length() < 0.6 {
            emit = self.wheel_pending;
        }
        self.wheel_pending -= emit;
        ctx.input_mut(|i| i.smooth_scroll_delta = emit);
        ctx.request_repaint();
    }

    fn theme_tick(&mut self, ctx: &egui::Context) {
        let target = if Self::want_dark(ctx, self.lib.settings.theme) { 1.0 } else { 0.0 };
        let t = smooth(ctx, Id::new("theme-dark"), target, 0.45);
        if (t - self.applied_dark).abs() > 0.001 || self.applied_dark < 0.0 {
            self.pal = Palette::lerp(t);
            theme::apply(ctx, &self.pal);
            self.applied_dark = t;
        }
    }

    pub fn force_restyle(&mut self) {
        self.applied_dark = -1.0;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let (cmd_k, cmd_o, cmd_comma, f11, esc, cmd_shift_l) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::K),
                i.modifiers.command && i.key_pressed(Key::O),
                i.modifiers.command && i.key_pressed(Key::Comma),
                i.key_pressed(Key::F11),
                i.key_pressed(Key::Escape),
                i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::L),
            )
        });
        if cmd_k {
            self.palette = if self.palette.is_some() {
                None
            } else {
                Some(PaletteState {
                    opened: self.now,
                    ..Default::default()
                })
            };
        }
        if cmd_o {
            self.import_dialog(ctx, false);
        }
        if cmd_comma {
            if self.view == View::Reader {
                self.close_reader();
            }
            self.set_view(View::Settings);
        }
        if cmd_shift_l {
            self.toggle_theme();
        }
        if f11 {
            self.toggle_fullscreen(ctx);
        }
        if esc && self.palette.is_some() {
            self.palette = None;
        } else if esc && !typing && self.view != View::Reader {
            if self.lui.selected.is_some() {
                self.lui.selected = None;
            } else if self.view != View::Library {
                self.set_view(View::Library);
            }
        }
    }

    pub fn toggle_theme(&mut self) {
        let dark = self.pal.dark > 0.5;
        self.lib.settings.theme = if dark { ThemePref::Light } else { ThemePref::Dark };
        self.dirty = true;
    }

    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.import(ctx, dropped, None);
        }
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let t = smooth(ctx, Id::new("drop-hover"), if hovering { 1.0 } else { 0.0 }, 0.2);
        if t > 0.01 {
            let pal = self.pal;
            egui::Area::new(Id::new("drop-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(0.0, 0.0))
                .interactable(false)
                .show(ctx, |ui| {
                    let screen = ctx.screen_rect();
                    let p = ui.painter();
                    p.rect_filled(screen, 0.0, alpha(pal.bg, 0.85 * t));
                    let r = screen.shrink(24.0 + 8.0 * (1.0 - t));
                    dashed_rect(p, r, alpha(pal.text, t));
                    p.text(
                        r.center() - vec2(0.0, 12.0),
                        Align2::CENTER_CENTER,
                        "Drop to add to your library",
                        FontId::new(26.0, fam("serif")),
                        alpha(pal.text, t),
                    );
                    p.text(
                        r.center() + vec2(0.0, 22.0),
                        Align2::CENTER_CENTER,
                        "EPUB · PDF · FB2 · CBZ · TXT · Markdown · HTML · folders",
                        FontId::proportional(13.0),
                        alpha(pal.dim, t),
                    );
                });
        }
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let life = 2.8;
        self.toasts.retain(|t| self.now - t.born < life + 0.4);
        let pal = self.pal;
        let screen = ctx.screen_rect();
        let mut y = screen.bottom() - 28.0;
        if self.mobile {
            let safe = crate::platform::safe_area(ctx);
            y -= safe.bottom as f32 + if self.view == View::Reader { 64.0 } else { crate::ui::mobile::TAB_H };
        }
        let toasts: Vec<(String, f64)> = self.toasts.iter().rev().map(|t| (t.text.clone(), t.born)).collect();
        for (i, (text, born)) in toasts.into_iter().enumerate() {
            let age = self.now - born;
            let t_in = progress_since(self.now, born, 0.35);
            let t_out = if age > life { progress_since(self.now, born + life, 0.3) } else { 0.0 };
            let a = t_in * (1.0 - t_out);
            ctx.request_repaint();
            egui::Area::new(Id::new(("toast", i)))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos2(0.0, 0.0))
                .interactable(false)
                .show(ctx, |ui| {
                    let galley = ui.painter().layout_no_wrap(text, FontId::proportional(14.0), pal.inverse);
                    let size = galley.size() + vec2(36.0, 20.0);
                    let off = (1.0 - t_in) * 18.0 + t_out * 8.0;
                    let rect = Rect::from_center_size(pos2(screen.center().x, y - size.y / 2.0 + off), size);
                    widgets::shadow(ui, &pal, rect, a, 20);
                    ui.painter().rect_filled(rect, CornerRadius::same(20), alpha(pal.text, a));
                    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, alpha(pal.inverse, a));
                    y -= size.y + 8.0;
                });
        }
    }

    fn loading_ui(&mut self, ctx: &egui::Context) {
        let Some((id, since)) = self.loading.clone() else { return };
        if self.now - since < 0.15 {
            ctx.request_repaint();
            return;
        }
        let pal = self.pal;
        let title = self.lib.book(&id).map(|b| b.title.clone()).unwrap_or_default();
        let a = progress_since(self.now, since + 0.15, 0.3);
        egui::Area::new(Id::new("loading"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(screen, 0.0, alpha(pal.bg, 0.8 * a));
                widgets::spinner(ui, screen.center() - vec2(0.0, 20.0), 14.0, alpha(pal.text, a));
                ui.painter().text(
                    screen.center() + vec2(0.0, 18.0),
                    Align2::CENTER_CENTER,
                    format!("Opening {}", util::truncate(&title, 50)),
                    FontId::new(15.0, fam("serif")),
                    alpha(pal.dim, a),
                );
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        egui::SidePanel::left("nav")
            .exact_width(232.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin { left: 14, right: 14, top: 18, bottom: 14 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                crate::ui::library::sidebar(self, ui);
            });
        // thin vertical divider
        let r = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::background()).line_segment(
            [pos2(232.0, r.top()), pos2(232.0, r.bottom())],
            Stroke::new(1.0_f32, pal.border),
        );
    }

    fn command_palette(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.palette.take() else { return };
        let pal = self.pal;
        let t = progress_since(self.now, st.opened, 0.22);
        if t < 1.0 {
            ctx.request_repaint();
        }
        #[derive(Clone)]
        enum Act {
            Open(String),
            Import,
            ImportFolder,
            Theme,
            Stats,
            Settings,
            Library,
            Fullscreen,
        }
        let mut items: Vec<(Icon, String, String, Act)> = vec![
            (Icon::Plus, "Add books…".into(), "Ctrl+O".into(), Act::Import),
            (Icon::Folder, "Add a folder…".into(), String::new(), Act::ImportFolder),
            (Icon::Books, "Go to library".into(), String::new(), Act::Library),
            (Icon::Stats, "Reading statistics".into(), String::new(), Act::Stats),
            (Icon::Settings, "Settings".into(), "Ctrl+,".into(), Act::Settings),
            (Icon::Moon, "Toggle light / dark".into(), "Ctrl+Shift+L".into(), Act::Theme),
            (Icon::Fullscreen, "Toggle fullscreen".into(), "F11".into(), Act::Fullscreen),
        ];
        let q = st.query.to_lowercase();
        items.retain(|i| q.is_empty() || i.1.to_lowercase().contains(&q));
        let mut books: Vec<_> = self.lib.books.iter().filter(|b| b.matches(&st.query)).collect();
        books.sort_by_key(|b| std::cmp::Reverse(b.last_opened.unwrap_or(b.added)));
        for b in books.into_iter().take(8) {
            items.push((Icon::Books, b.title.clone(), b.display_author().to_string(), Act::Open(b.id.clone())));
        }
        let n = items.len();
        let (up, down, enter) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter)));
        if down && n > 0 {
            st.sel = (st.sel + 1) % n;
        }
        if up && n > 0 {
            st.sel = (st.sel + n - 1) % n;
        }
        st.sel = st.sel.min(n.saturating_sub(1));
        let mut chosen: Option<Act> = if enter { items.get(st.sel).map(|i| i.3.clone()) } else { None };
        let mut close = false;

        egui::Area::new(Id::new("palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                let bg = ui.allocate_rect(screen, Sense::click());
                if bg.clicked() {
                    close = true;
                }
                ui.painter().rect_filled(screen, 0.0, alpha(Color32::from_black_alpha(120), t));
                let w = 560.0f32.min(screen.width() - 32.0);
                let h = 58.0 + (n.min(9) as f32) * 44.0 + 12.0;
                let top = screen.top() + screen.height() * 0.16 - (1.0 - t) * 12.0;
                let rect = Rect::from_min_size(pos2(screen.center().x - w / 2.0, top), vec2(w, h));
                let rect = Rect::from_center_size(rect.center(), rect.size() * (0.97 + 0.03 * t));
                ui.set_opacity(t);
                widgets::shadow(ui, &pal, rect, 1.0, 14);
                ui.painter().rect_filled(rect, CornerRadius::same(14), pal.surface);
                ui.painter().rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
                ui.interact(rect, Id::new("palette-body"), Sense::click());
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(10.0)), |ui| {
                    let id = Id::new("palette-input");
                    let r = widgets::search_field(ui, &pal, &mut st.query, "Search books and commands…", rect.width() - 20.0, id);
                    if !r.has_focus() {
                        r.request_focus();
                    }
                    if r.changed() {
                        st.sel = 0;
                    }
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(9.0 * 44.0).show(ui, |ui| {
                        for (i, (icon, title, sub, act)) in items.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                            if resp.hovered() && ui.input(|i| i.pointer.delta().length() > 0.0) {
                                st.sel = i;
                            }
                            let selected = st.sel == i;
                            let a = smooth(ui.ctx(), Id::new(("pal-sel", i)), if selected { 1.0 } else { 0.0 }, 0.12);
                            ui.painter().rect_filled(r, CornerRadius::same(8), alpha(pal.hover, a));
                            icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(16.0, 16.0)), *icon, pal.dim);
                            ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, util::truncate(title, 52), FontId::proportional(14.0), pal.text);
                            ui.painter().text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, util::truncate(sub, 28), FontId::proportional(12.0), pal.faint);
                            if selected && (up || down) {
                                resp.scroll_to_me(None);
                            }
                            if resp.clicked() {
                                chosen = Some(act.clone());
                            }
                        }
                    });
                });
            });
        if let Some(act) = chosen {
            close = true;
            match act {
                Act::Open(id) => self.open_book(ctx, &id),
                Act::Import => self.import_dialog(ctx, false),
                Act::ImportFolder => self.import_dialog(ctx, true),
                Act::Theme => self.toggle_theme(),
                Act::Stats => {
                    self.close_reader_if_open();
                    self.set_view(View::Stats)
                }
                Act::Settings => {
                    self.close_reader_if_open();
                    self.set_view(View::Settings)
                }
                Act::Library => {
                    self.close_reader_if_open();
                    self.set_view(View::Library)
                }
                Act::Fullscreen => self.toggle_fullscreen(ctx),
            }
        }
        if !close {
            self.palette = Some(st);
        }
    }

    /// Android Back (mapped to Escape): close the top-most layer, step out of
    /// the reader / tabs, and finally send the app to the background.
    fn mobile_back(&mut self, ctx: &egui::Context) {
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            return;
        }
        if crate::ui::files::is_open(self) {
            crate::ui::files::back(self);
        } else if self.lui.edit.is_some() {
            self.lui.edit = None;
        } else if self.lui.confirm_remove.is_some() {
            self.lui.confirm_remove = None;
        } else if self.lui.rename_collection.is_some() {
            self.lui.rename_collection = None;
        } else if self.view == View::Reader && self.reader.is_some() {
            if !crate::ui::reader::back(self) {
                self.close_reader();
            }
        } else if crate::ui::mobile::close_top_sheet(self) {
        } else if self.view != View::Library {
            self.set_view(View::Library);
        } else if self.lui.filter != crate::ui::library::Filter::All {
            self.lui.filter = crate::ui::library::Filter::All;
            self.lui.appear_t0 = self.now;
        } else {
            crate::platform::background();
        }
    }

    fn mobile_frame(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let safe = crate::platform::safe_area(ctx);
        crate::platform::set_immersive(false);
        let t = progress_since(self.now, self.view_t0, 0.3);
        if t < 1.0 {
            ctx.request_repaint();
        }
        let side = if ctx.screen_rect().width() > 600.0 { 32 } else { 18 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin {
                left: side + safe.left,
                right: side + safe.right,
                top: 12 + safe.top,
                bottom: 0,
            }))
            .show(ctx, |ui| {
                ui.multiply_opacity(t);
                ui.add_space((1.0 - t) * 12.0);
                match self.view {
                    View::Library => crate::ui::mobile::library(self, ui),
                    View::Stats => crate::ui::stats::show(self, ui),
                    View::Settings => crate::ui::settings::show(self, ui),
                    View::Reader => {}
                }
            });
        crate::ui::mobile::tab_bar(self, ctx);
        crate::ui::mobile::sheets(self, ctx);
    }

    fn close_reader_if_open(&mut self) {
        if self.reader.is_some() {
            self.close_reader();
        }
    }

    fn import_progress_ui(&mut self, ctx: &egui::Context) {
        let Some((done, total)) = self.importing else { return };
        let pal = self.pal;
        egui::Area::new(Id::new("import-progress"))
            .order(egui::Order::Foreground)
            .anchor(
                if self.mobile { Align2::CENTER_TOP } else { Align2::RIGHT_BOTTOM },
                if self.mobile { vec2(0.0, crate::platform::safe_area(ctx).top as f32 + 12.0) } else { vec2(-20.0, -20.0) },
            )
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(240.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            widgets::spinner(ui, r.center(), 7.0, pal.text);
                            ui.label(if total == 0 {
                                "Scanning…".to_string()
                            } else {
                                format!("Importing {} of {}", (done + 1).min(total), total)
                            });
                        });
                        let (r, _) = ui.allocate_exact_size(vec2(240.0, 3.0), Sense::hover());
                        let f = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                        widgets::progress_line(ui, &pal, r, f, Id::new("import-bar"));
                    });
            });
    }
}

fn dashed_rect(p: &egui::Painter, r: Rect, c: Color32) {
    let st = Stroke::new(1.5_f32, c);
    let dash = 10.0;
    let gap = 7.0;
    let edge = |a: egui::Pos2, b: egui::Pos2| {
        let len = (b - a).length();
        let dir = (b - a) / len;
        let mut d = 0.0;
        while d < len {
            let e = (d + dash).min(len);
            p.line_segment([a + dir * d, a + dir * e], st);
            d += dash + gap;
        }
    };
    edge(r.left_top(), r.right_top());
    edge(r.right_top(), r.right_bottom());
    edge(r.right_bottom(), r.left_bottom());
    edge(r.left_bottom(), r.left_top());
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.no_vsync {
            // Without vsync, cap animation frames at ~144 fps (sleeps at most ~7 ms).
            let budget = std::time::Duration::from_micros(6_944);
            let spent = self.last_frame.elapsed();
            if spent < budget {
                std::thread::sleep(budget - spent);
            }
        }
        self.last_frame = Instant::now();
        self.smooth_wheel(ctx);
        self.now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.delta().length_sq() > 0.0 || !i.events.is_empty()) {
            self.last_activity = self.now;
        }
        self.poll(ctx);
        self.theme_tick(ctx);
        self.track_reading(ctx);
        if self.mobile {
            crate::platform::frame_tick();
            crate::platform::set_light_bars(self.pal.dark < 0.5);
            self.mobile_back(ctx);
        } else {
            self.shortcuts(ctx);
        }
        self.covers.set_gray(self.lib.settings.grayscale_covers);

        match self.view {
            View::Reader if self.reader.is_some() => {
                crate::ui::reader::show(self, ctx);
            }
            View::Reader => self.set_view(View::Library),
            _ if self.mobile => self.mobile_frame(ctx),
            _ => {
                self.sidebar(ctx);
                if self.view == View::Library {
                    crate::ui::library::detail_panel(self, ctx);
                }
                let pal = self.pal;
                let t = progress_since(self.now, self.view_t0, 0.32);
                if t < 1.0 {
                    ctx.request_repaint();
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin { left: 36, right: 36, top: 26, bottom: 0 }))
                    .show(ctx, |ui| {
                        ui.multiply_opacity(t);
                        ui.add_space((1.0 - t) * 14.0);
                        match self.view {
                            View::Library => crate::ui::library::show(self, ui),
                            View::Stats => crate::ui::stats::show(self, ui),
                            View::Settings => crate::ui::settings::show(self, ui),
                            View::Reader => {}
                        }
                    });
            }
        }

        crate::ui::library::dialogs(self, ctx);
        crate::ui::files::show(self, ctx);
        if !self.mobile {
            self.handle_drops(ctx);
        }
        self.loading_ui(ctx);
        self.import_progress_ui(ctx);
        if !self.mobile {
            self.command_palette(ctx);
        }
        self.toasts_ui(ctx);

        let save_every = if self.mobile { 1.5 } else { 4.0 };
        if self.dirty && self.now - self.last_save > save_every {
            if let Some(r) = &self.reader {
                r.save_position(&mut self.lib);
            }
            self.lib.save();
            self.dirty = false;
            self.last_save = self.now;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(r) = &self.reader {
            r.save_position(&mut self.lib);
        }
        self.lib.save();
    }
}
