use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, ColorImage, CornerRadius, FontId, Id, Key, Label, Layout,
    Rect, RichText, Sense, Shape, Stroke, StrokeKind, TextFormat, TextureHandle, TextureOptions, Ui,
};

use crate::app::App;
use crate::fonts::fam;
use crate::formats::{Block, BlockKind, Content, Document};
use crate::icons::{self, Icon};
use crate::model::{Book, Bookmark, Format, Highlight, Position, ReaderFont, Settings, Status, ThemePref};
use crate::theme::{alpha, lerp_color, Palette};
use crate::util::{self, ease_out_cubic, progress_since};
use crate::widgets::{self, smooth};
use crate::worker::{self, PageReq};

const TOP_PAD_DESKTOP: f32 = 88.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drawer {
    Contents,
    Bookmarks,
    Notes,
    Search,
}

pub struct PageTex {
    tex: TextureHandle,
    width: u32,
    at: f64,
}

pub struct SearchHit {
    chapter: usize,
    block: usize,
    snippet: String,
    match_start: usize,
    match_len: usize,
}

pub struct ReaderState {
    pub book_id: String,
    pub title: String,
    pub format: Format,
    pub path: PathBuf,
    pub doc: Document,
    pub chapter: usize,
    pending_jump: Option<usize>,
    flash: Option<(usize, usize, f64)>,
    pub top_block: usize,
    visible: (usize, usize),
    frac: f32,
    chapter_t0: f64,
    pub drawer: Option<Drawer>,
    drawer_last: Drawer,
    drawer_t0: f64,
    typo_open: bool,
    pub search: String,
    results: Vec<SearchHit>,
    last_query: String,
    images: HashMap<String, (TextureHandle, f64)>,
    img_req: HashSet<String>,
    pages: HashMap<usize, PageTex>,
    page_req: HashSet<(usize, u32)>,
    page_jump: Option<(usize, bool)>,
    current_page: usize,
    pages_inverted: bool,
    offset: f32,
    viewport_h: f32,
    content_h: f32,
    scroll_anim: Option<(f32, f32, f64)>,
    chars_before: Vec<usize>,
    total_chars: usize,
    pub pdf_text: Option<Vec<String>>,
    pdf_text_requested: bool,
    note_edit: Option<(Position, String, String, f64)>,
    goto: String,
    opened: f64,
    pub progress: f32,
    last_pointer_move: f64,
    finished_marked: bool,
    /// Space reserved above the text for the top bar (bigger on phones: status bar).
    top_pad: f32,
    safe_top: f32,
    // phone layout
    chrome_on: bool,
    chrome_anchor: f32,
    action: Option<usize>,
    action_last: usize,
    pinch: f32,
    // phone PDF / comic view
    pz: f32,
    pz_anim: Option<(f32, f32, f64, egui::Pos2)>,
    pan: egui::Vec2,
    set_pan: bool,
    pending_tap: Option<(egui::Pos2, f64)>,
    last_zoom_at: f64,
    pill_at: f64,
    last_page_seen: usize,
    // phone flip mode
    flip: Option<Flip>,
    flip_page: usize,
    flip_chapter: usize,
    flip_pages: Vec<f32>,
    flip_rows: Vec<(f32, f32)>,
    flip_block_tops: Vec<f32>,
    flip_block_rects: Vec<(usize, Rect)>,
    flip_want_last: bool,
    /// the page drawn this frame is not the one flip mode will show (re-paginating)
    flip_stale: bool,
    /// tallest page area seen; pagination uses it so showing / hiding the
    /// status bar never re-paginates the chapter
    stable_h: f32,
}

/// A page turn in progress (phone flip mode).
#[derive(Clone, Copy)]
struct Flip {
    /// +1 = to the next page, -1 = back
    dir: i32,
    /// 0 = snapshot of the old page taken this frame, 1 = turning, 2 = one last frame
    stage: u8,
    /// how far the curling sheet has turned over (0 flat .. 1 gone)
    turn: f32,
    drag: bool,
    anim: Option<(f32, f32, f64)>,
    from: (usize, usize),
    tilt: f32,
    back_captured: bool,
    horizontal: bool,
}

impl ReaderState {
    pub fn new(book: &Book, doc: Document, now: f64) -> Self {
        let mut chars_before = vec![];
        let mut total = 0;
        if let Content::Text(ch) = &doc.content {
            for c in ch {
                chars_before.push(total);
                total += c.chars;
            }
        }
        let sections = doc.sections().max(1);
        let chapter = book.position.chapter.min(sections - 1);
        let paged = matches!(doc.content, Content::Pages { .. });
        Self {
            book_id: book.id.clone(),
            title: book.title.clone(),
            format: book.format,
            path: book.path.clone(),
            chapter: if paged { 0 } else { chapter },
            pending_jump: if !paged && book.position.block > 0 { Some(book.position.block) } else { None },
            flash: None,
            top_block: book.position.block,
            visible: (0, 0),
            frac: 0.0,
            chapter_t0: now,
            drawer: None,
            drawer_last: Drawer::Contents,
            drawer_t0: 0.0,
            typo_open: false,
            search: String::new(),
            results: vec![],
            last_query: String::new(),
            images: HashMap::new(),
            img_req: HashSet::new(),
            pages: HashMap::new(),
            page_req: HashSet::new(),
            page_jump: if paged { Some((chapter, false)) } else { None },
            current_page: if paged { chapter } else { 0 },
            pages_inverted: false,
            offset: 0.0,
            viewport_h: 600.0,
            content_h: 0.0,
            scroll_anim: None,
            chars_before,
            total_chars: total.max(1),
            pdf_text: None,
            pdf_text_requested: false,
            note_edit: None,
            goto: String::new(),
            opened: now,
            progress: book.progress,
            last_pointer_move: now,
            finished_marked: book.status == Status::Finished,
            top_pad: TOP_PAD_DESKTOP,
            safe_top: 0.0,
            chrome_on: true,
            chrome_anchor: 0.0,
            action: None,
            action_last: 0,
            pinch: 1.0,
            pz: 1.0,
            pz_anim: None,
            pan: egui::Vec2::ZERO,
            set_pan: false,
            pending_tap: None,
            last_zoom_at: -10.0,
            pill_at: -10.0,
            last_page_seen: usize::MAX,
            flip: None,
            flip_page: 0,
            flip_chapter: usize::MAX,
            flip_pages: vec![0.0],
            flip_rows: vec![],
            flip_block_tops: vec![],
            flip_block_rects: vec![],
            flip_want_last: false,
            flip_stale: false,
            stable_h: 0.0,
            doc,
        }
    }

    fn paged(&self) -> bool {
        matches!(self.doc.content, Content::Pages { .. })
    }

    pub fn position(&self) -> Position {
        if self.paged() {
            Position { chapter: self.current_page, block: 0 }
        } else {
            Position { chapter: self.chapter, block: self.top_block }
        }
    }

    pub fn save_position(&self, lib: &mut crate::model::Library) {
        let pos = self.position();
        let progress = self.progress;
        if let Some(b) = lib.book_mut(&self.book_id) {
            b.position = pos;
            if b.status != Status::Finished || progress > b.progress {
                b.progress = progress;
            }
            b.total_sections = self.doc.sections();
        }
    }

    fn chapters(&self) -> &[crate::formats::Chapter] {
        match &self.doc.content {
            Content::Text(c) => c,
            _ => &[],
        }
    }

    fn chapter_title(&self, i: usize) -> String {
        match &self.doc.content {
            Content::Text(c) => c.get(i).map(|c| c.title.clone()).unwrap_or_default(),
            Content::Pages { .. } => format!("Page {}", i + 1),
        }
    }

    fn block_text(&self, pos: Position) -> String {
        match &self.doc.content {
            Content::Text(c) => c
                .get(pos.chapter)
                .and_then(|c| c.blocks.get(pos.block))
                .map(|b| b.plain())
                .unwrap_or_default(),
            Content::Pages { .. } => self
                .pdf_text
                .as_ref()
                .and_then(|p| p.get(pos.chapter))
                .map(|t| t.split_whitespace().take(30).collect::<Vec<_>>().join(" "))
                .unwrap_or_default(),
        }
    }

    pub fn go_to(&mut self, pos: Position, flash: bool, now: f64) {
        if self.paged() {
            self.page_jump = Some((pos.chapter, true));
            return;
        }
        let n = self.chapters().len();
        let ch = pos.chapter.min(n.saturating_sub(1));
        if ch != self.chapter {
            self.chapter = ch;
            self.chapter_t0 = now;
            self.scroll_anim = None;
            self.top_block = 0;
        }
        self.pending_jump = Some(pos.block);
        if pos.block == 0 && !flash {
            self.pending_jump = None;
            self.scroll_anim = Some((self.offset, 0.0, now));
        }
        self.flash = if flash { Some((ch, pos.block, now)) } else { None };
    }

    fn next_section(&mut self, now: f64) {
        if self.paged() {
            let count = self.doc.sections();
            let p = (self.current_page + 1).min(count.saturating_sub(1));
            self.page_jump = Some((p, true));
        } else if self.chapter + 1 < self.chapters().len() {
            self.chapter += 1;
            self.chapter_t0 = now;
            self.pending_jump = None;
            self.scroll_anim = None;
            self.top_block = 0;
        }
    }

    fn prev_section(&mut self, now: f64) {
        if self.paged() {
            self.page_jump = Some((self.current_page.saturating_sub(1), true));
        } else if self.chapter > 0 {
            self.chapter -= 1;
            self.chapter_t0 = now;
            self.pending_jump = None;
            self.scroll_anim = None;
            self.top_block = 0;
        }
    }

    fn anim_offset(&self, now: f64) -> Option<f32> {
        self.scroll_anim.map(|(from, to, start)| {
            let t = if util::reduced_motion() { 1.0 } else { ease_out_cubic(((now - start) as f32 / 0.32).clamp(0.0, 1.0)) };
            from + (to - from) * t
        })
    }

    fn max_offset(&self) -> f32 {
        (self.content_h - self.viewport_h).max(0.0)
    }

    fn scroll_by(&mut self, delta: f32, now: f64) {
        let cur = self.anim_offset(now).unwrap_or(self.offset);
        let base = self.scroll_anim.map(|a| a.1).unwrap_or(self.offset);
        let target = (base + delta).clamp(0.0, self.max_offset());
        self.scroll_anim = Some((cur, target, now));
    }

    fn scroll_to(&mut self, target: f32, now: f64) {
        let cur = self.anim_offset(now).unwrap_or(self.offset);
        self.scroll_anim = Some((cur, target.clamp(0.0, self.max_offset().max(target)), now));
    }

    pub fn on_page(&mut self, ctx: &egui::Context, page: usize, width: u32, image: ColorImage, now: f64) {
        self.page_req.remove(&(page, width));
        let tex = ctx.load_texture(format!("page-{}-{page}", self.book_id), image, TextureOptions::LINEAR);
        let at = if self.pages.contains_key(&page) { now - 1.0 } else { now };
        self.pages.insert(page, PageTex { tex, width, at });
    }

    pub fn on_image(&mut self, ctx: &egui::Context, key: String, image: ColorImage, now: f64) {
        let tex = ctx.load_texture(format!("img-{key}"), image, TextureOptions::LINEAR);
        self.images.insert(key, (tex, now));
    }

    pub fn run_search(&mut self) {
        let q = self.search.trim().to_lowercase();
        self.last_query = self.search.clone();
        self.results.clear();
        if q.chars().count() < 2 {
            return;
        }
        let mut hits = Vec::new();
        let mut push = |chapter: usize, block: usize, text: &str| -> usize {
            let lower = text.to_lowercase();
            // One hit per block keeps the list readable; map byte offset to a char index.
            if let Some(abs) = lower.find(&q) {
                let char_idx = lower[..abs].chars().count();
                let chars: Vec<char> = text.chars().collect();
                let s = char_idx.saturating_sub(40);
                let e = (char_idx + q.chars().count() + 60).min(chars.len());
                let mut snippet: String = chars[s..e].iter().collect();
                let mut ms = char_idx - s;
                if s > 0 {
                    snippet = format!("…{snippet}");
                    ms += 1;
                }
                if e < chars.len() {
                    snippet.push('…');
                }
                hits.push(SearchHit {
                    chapter,
                    block,
                    snippet: snippet.replace('\n', " "),
                    match_start: ms,
                    match_len: q.chars().count(),
                });
            }
            hits.len()
        };
        match &self.doc.content {
            Content::Text(chs) => {
                'outer: for (ci, c) in chs.iter().enumerate() {
                    for (bi, b) in c.blocks.iter().enumerate() {
                        if push(ci, bi, &b.plain()) >= 500 {
                            break 'outer;
                        }
                    }
                }
            }
            Content::Pages { .. } => {
                if let Some(pages) = &self.pdf_text {
                    for (pi, t) in pages.iter().enumerate() {
                        let flat = t.split_whitespace().collect::<Vec<_>>().join(" ");
                        if push(pi, 0, &flat) >= 500 {
                            break;
                        }
                    }
                }
            }
        }
        self.results = hits;
    }
}

// ───────────────────────────── Typography ─────────────────────────────

fn families(s: &Settings) -> (&'static str, &'static str, &'static str) {
    match s.reader_font {
        ReaderFont::Serif => ("serif", "serif-bold", "serif-italic"),
        ReaderFont::Sans => ("sans", "sans-bold", "sans-italic"),
    }
}

fn block_job(block: &Block, s: &Settings, pal: &Palette, has_italic: bool, highlight: bool, width: f32) -> LayoutJob {
    let (reg, bold, ital) = families(s);
    let base = s.font_size;
    let (size, force_bold, color, italic_all) = match block.kind {
        BlockKind::Heading(l) => {
            let k = [1.75, 1.45, 1.25, 1.12, 1.05, 1.0][(l.clamp(1, 6) - 1) as usize];
            (base * k, true, pal.text, false)
        }
        BlockKind::Quote => (base * 0.97, false, lerp_color(pal.text, pal.dim, 0.35), false),
        BlockKind::Pre => (base * 0.8, false, pal.text, false),
        _ => (base, false, pal.text, false),
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.justify = s.justify && matches!(block.kind, BlockKind::Paragraph | BlockKind::Quote);
    if matches!(block.kind, BlockKind::Heading(_)) {
        job.halign = Align::LEFT;
    }
    let line_h = match block.kind {
        BlockKind::Heading(_) => size * 1.3,
        BlockKind::Pre => size * 1.45,
        _ => size * s.line_spacing,
    };
    let bg = if highlight { pal.highlight } else { Color32::TRANSPARENT };
    let mut first = true;
    if block.kind == BlockKind::ListItem {
        job.append(
            "•   ",
            0.0,
            TextFormat {
                font_id: FontId::new(size, fam(reg)),
                color: pal.dim,
                line_height: Some(line_h),
                ..Default::default()
            },
        );
        first = false;
    }
    for span in &block.spans {
        let (family, synth_italic) = if span.mono || block.kind == BlockKind::Pre {
            (egui::FontFamily::Monospace, false)
        } else if span.bold || force_bold {
            (fam(bold), span.italic || italic_all)
        } else if span.italic || italic_all {
            if has_italic {
                (fam(ital), false)
            } else {
                (fam(reg), true)
            }
        } else {
            (fam(reg), false)
        };
        let fsize = if span.mono && block.kind != BlockKind::Pre { size * 0.88 } else { size };
        let lead = if first && s.indent && block.kind == BlockKind::Paragraph { base * 1.6 } else { 0.0 };
        first = false;
        job.append(
            &span.text,
            lead,
            TextFormat {
                font_id: FontId::new(fsize, family),
                color,
                italics: synth_italic,
                background: bg,
                line_height: Some(line_h),
                ..Default::default()
            },
        );
    }
    job
}

enum BlockAct {
    Action(usize),
    Highlight(usize),
    Unhighlight(usize),
    Note(usize),
    Bookmark(usize),
    Copy(String),
}

// ───────────────────────────── Main entry ─────────────────────────────

pub fn show(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let now = app.now;
    if ctx.input(|i| i.pointer.delta().length_sq() > 0.0) {
        if let Some(r) = app.reader.as_mut() {
            r.last_pointer_move = now;
        }
    }
    keyboard(app, ctx);
    if app.reader.is_none() {
        return;
    }
    let mobile = app.mobile;
    if let Some(r) = app.reader.as_mut() {
        if mobile {
            // The status bar hides while reading; keep the layout from jumping.
            r.safe_top = r.safe_top.max(crate::platform::safe_area(ctx).top as f32);
            r.top_pad = r.safe_top + 66.0;
        } else {
            r.top_pad = TOP_PAD_DESKTOP;
        }
    }
    if mobile {
        pinch_zoom(app, ctx);
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(pal.bg))
        .show(ctx, |ui| {
            let paged = app.reader.as_ref().map(|r| r.paged()).unwrap_or(false);
            if paged && app.mobile {
                pages_view_mobile(app, ui);
            } else if paged {
                pages_view(app, ui);
            } else {
                text_view(app, ui);
            }
        });

    chrome(app, ctx);
    drawer(app, ctx);
    typography(app, ctx);
    if mobile {
        block_sheet(app, ctx);
    }
    note_dialog(app, ctx);
    check_finished(app);
}

/// Android Back inside the reader: close the top-most layer. False = nothing open.
pub fn back(app: &mut App) -> bool {
    let Some(r) = app.reader.as_mut() else { return false };
    if r.note_edit.is_some() {
        r.note_edit = None;
    } else if r.action.is_some() {
        r.action = None;
    } else if r.typo_open {
        r.typo_open = false;
    } else if r.drawer.is_some() {
        r.drawer = None;
    } else {
        return false;
    }
    true
}

/// Two-finger pinch: text size in books, zoom in PDFs / comics.
fn pinch_zoom(app: &mut App, ctx: &egui::Context) {
    let z = ctx.input(|i| if i.multi_touch().is_some() { i.zoom_delta() } else { 1.0 });
    let Some(r) = app.reader.as_mut() else { return };
    if r.paged() {
        return; // the page view zooms around the fingers itself
    }
    if (z - 1.0).abs() < 0.001 {
        // commit the gesture to whole font sizes when fingers lift
        r.pinch = 1.0;
        return;
    }
    r.pinch *= z;
    let s = &mut app.lib.settings;
    if r.paged() {
        s.page_zoom = (s.page_zoom * z).clamp(0.5, 4.0);
    } else if r.pinch > 1.08 || r.pinch < 0.926 {
        let step = if r.pinch > 1.0 { 1.0 } else { -1.0 };
        s.font_size = (s.font_size + step).clamp(12.0, 40.0);
        r.pinch = 1.0;
    }
    app.dirty = true;
}

/// A tap in the reader: left / right edges turn the page, the middle toggles the toolbars.
fn tap(r: &mut ReaderState, x: f32, width: f32, now: f64) {
    let page = (r.viewport_h - r.top_pad - 90.0).max(120.0);
    if x < width * 0.28 {
        if r.paged() {
            r.prev_section(now);
        } else if r.offset <= 1.0 && r.chapter > 0 {
            r.prev_section(now);
        } else {
            r.scroll_by(-page, now);
        }
        r.chrome_on = false;
    } else if x > width * 0.72 {
        if r.paged() {
            r.next_section(now);
        } else if r.offset >= r.max_offset() - 2.0 && r.scroll_anim.is_none() {
            r.next_section(now);
        } else {
            r.scroll_by(page, now);
        }
        r.chrome_on = false;
    } else {
        r.chrome_on = !r.chrome_on;
        r.chrome_anchor = r.offset;
    }
}

/// Long-press a paragraph (phone): highlight, note, bookmark, copy.
fn block_sheet(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let Some(r) = app.reader.as_mut() else { return };
    if let Some(b) = r.action {
        r.action_last = b;
    }
    let bi = r.action_last;
    let open = r.action.is_some();
    let ch = r.chapter;
    let text = r.block_text(Position { chapter: ch, block: bi });
    let book_id = r.book_id.clone();
    let is_hl = app
        .lib
        .book(&book_id)
        .map(|b| b.highlights.iter().any(|h| h.pos.chapter == ch && h.pos.block == bi))
        .unwrap_or(false);
    let mut pick: Option<BlockAct> = None;
    let dismissed = crate::ui::sheet(ctx, "para", &pal, open, |ui| {
        ui.horizontal(|ui| {
            let (bar, _) = ui.allocate_exact_size(vec2(2.0, 46.0), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, pal.border_strong);
            ui.add_space(8.0);
            ui.label(RichText::new(util::truncate(&text, 140)).font(FontId::new(14.0, fam("serif"))).color(pal.dim));
        });
        ui.add_space(10.0);
        if is_hl {
            if crate::ui::sheet_row(ui, &pal, Icon::Highlight, "Remove highlight").clicked() {
                pick = Some(BlockAct::Unhighlight(bi));
            }
        } else if crate::ui::sheet_row(ui, &pal, Icon::Highlight, "Highlight").clicked() {
            pick = Some(BlockAct::Highlight(bi));
        }
        if crate::ui::sheet_row(ui, &pal, Icon::Note, if is_hl { "Edit note" } else { "Add a note" }).clicked() {
            pick = Some(BlockAct::Note(bi));
        }
        if crate::ui::sheet_row(ui, &pal, Icon::Bookmark, "Bookmark here").clicked() {
            pick = Some(BlockAct::Bookmark(bi));
        }
        if crate::ui::sheet_row(ui, &pal, Icon::Text, "Copy text").clicked() {
            pick = Some(BlockAct::Copy(text.clone()));
        }
    });
    if dismissed || pick.is_some() {
        if let Some(r) = app.reader.as_mut() {
            r.action = None;
        }
    }
    if let Some(a) = pick {
        apply_block_acts(app, ctx, vec![a]);
    }
}

fn keyboard(app: &mut App, ctx: &egui::Context) {
    if ctx.wants_keyboard_input() || app.palette.is_some() {
        return;
    }
    let now = app.now;
    let Some(r) = app.reader.as_mut() else { return };
    if r.note_edit.is_some() {
        return;
    }
    let paged = r.paged();
    let keys = ctx.input(|i| {
        let m = i.modifiers;
        (
            i.key_pressed(Key::ArrowRight) || (!m.command && i.key_pressed(Key::L)),
            i.key_pressed(Key::ArrowLeft) || (!m.command && i.key_pressed(Key::H)),
            i.key_pressed(Key::ArrowDown) || (!m.command && i.key_pressed(Key::J)),
            i.key_pressed(Key::ArrowUp) || (!m.command && i.key_pressed(Key::K)),
            (i.key_pressed(Key::Space) && !m.shift) || i.key_pressed(Key::PageDown),
            (i.key_pressed(Key::Space) && m.shift) || i.key_pressed(Key::PageUp),
            i.key_pressed(Key::Home),
            i.key_pressed(Key::End),
            i.key_pressed(Key::Escape),
            !m.command && i.key_pressed(Key::B),
            !m.command && i.key_pressed(Key::T),
            (m.command && i.key_pressed(Key::F)) || i.key_pressed(Key::Slash),
            !m.command && i.key_pressed(Key::N),
            m.command && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)),
            m.command && i.key_pressed(Key::Minus),
            !m.command && i.key_pressed(Key::F),
            !m.command && i.key_pressed(Key::D),
        )
    });
    let (right, left, down, up, pgdn, pgup, home, end, esc, bm, toc, find, notes, zin, zout, full, theme) = keys;
    let vh = r.viewport_h - r.top_pad;
    if right {
        r.next_section(now);
    }
    if left {
        r.prev_section(now);
    }
    if down {
        r.scroll_by(90.0, now);
    }
    if up {
        r.scroll_by(-90.0, now);
    }
    if pgdn {
        let at_end = r.offset >= r.max_offset() - 2.0 && r.scroll_anim.is_none();
        if at_end && !paged {
            r.next_section(now);
        } else {
            r.scroll_by(vh * 0.9, now);
        }
    }
    if pgup {
        if r.offset <= 1.0 && !paged && r.chapter > 0 {
            r.prev_section(now);
        } else {
            r.scroll_by(-vh * 0.9, now);
        }
    }
    if home {
        r.scroll_to(0.0, now);
    }
    if end {
        let m = r.max_offset();
        r.scroll_to(m, now);
    }
    let toggle_drawer = |r: &mut ReaderState, d: Drawer| {
        if r.drawer == Some(d) {
            r.drawer = None;
        } else {
            r.drawer = Some(d);
            r.drawer_last = d;
            r.drawer_t0 = now;
        }
    };
    if toc {
        toggle_drawer(r, Drawer::Contents);
    }
    if find {
        r.drawer = Some(Drawer::Search);
        r.drawer_last = Drawer::Search;
        r.drawer_t0 = now;
    }
    if notes {
        toggle_drawer(r, Drawer::Notes);
    }
    let mut do_bookmark = false;
    if bm {
        do_bookmark = true;
    }
    if esc {
        if r.drawer.is_some() {
            r.drawer = None;
        } else if r.typo_open {
            r.typo_open = false;
        } else {
            app.close_reader();
            return;
        }
    }
    let s = &mut app.lib.settings;
    if zin {
        if paged {
            s.page_zoom = (s.page_zoom + 0.1).min(3.0);
        } else {
            s.font_size = (s.font_size + 1.0).min(36.0);
        }
        app.dirty = true;
    }
    if zout {
        if paged {
            s.page_zoom = (s.page_zoom - 0.1).max(0.4);
        } else {
            s.font_size = (s.font_size - 1.0).max(12.0);
        }
        app.dirty = true;
    }
    if do_bookmark {
        toggle_bookmark(app);
    }
    if full {
        app.toggle_fullscreen(ctx);
    }
    if theme {
        app.toggle_theme();
    }
}

fn toggle_bookmark(app: &mut App) {
    let Some(r) = app.reader.as_ref() else { return };
    let pos = r.position();
    let (lo, hi) = if r.paged() { (pos.chapter, pos.chapter) } else { r.visible };
    let paged = r.paged();
    let label = r.chapter_title(pos.chapter);
    let id_new = app.lib.new_id();
    let Some(b) = app.lib.book_mut(&r.book_id) else { return };
    let before = b.bookmarks.len();
    b.bookmarks.retain(|bm| {
        if paged {
            bm.pos.chapter != pos.chapter
        } else {
            !(bm.pos.chapter == pos.chapter && bm.pos.block >= lo && bm.pos.block <= hi.max(lo))
        }
    });
    let removed = b.bookmarks.len() != before;
    if !removed {
        b.bookmarks.push(Bookmark { id: id_new, pos, label, created: util::now_ts() });
        b.bookmarks.sort_by_key(|b| (b.pos.chapter, b.pos.block));
    }
    app.dirty = true;
    app.toast(if removed { "Bookmark removed" } else { "Bookmarked" });
}

fn is_bookmarked(app: &App) -> bool {
    let Some(r) = app.reader.as_ref() else { return false };
    let Some(b) = app.lib.book(&r.book_id) else { return false };
    let pos = r.position();
    if r.paged() {
        b.bookmarks.iter().any(|bm| bm.pos.chapter == pos.chapter)
    } else {
        let (lo, hi) = r.visible;
        b.bookmarks.iter().any(|bm| bm.pos.chapter == pos.chapter && bm.pos.block >= lo && bm.pos.block <= hi.max(lo))
    }
}

fn check_finished(app: &mut App) {
    let Some(r) = app.reader.as_mut() else { return };
    let last = r.doc.sections().saturating_sub(1);
    let at_end = if r.paged() { r.current_page >= last } else { r.chapter >= last && r.frac >= 0.995 };
    if at_end && r.offset > 10.0 && !r.finished_marked && app.now - r.opened > 2.0 {
        r.finished_marked = true;
        r.progress = 1.0;
        let title = r.title.clone();
        if let Some(b) = app.lib.book_mut(&r.book_id) {
            if b.status != Status::Finished {
                b.status = Status::Finished;
                b.finished_at = Some(util::now_ts());
                b.progress = 1.0;
                app.dirty = true;
                app.toast(format!("Finished “{}”", util::truncate(&title, 40)));
            }
        }
    }
}

// ───────────────────────────── Text view ─────────────────────────────

fn text_view(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let now = app.now;
    let s = app.lib.settings.clone();
    let has_italic = match s.reader_font {
        ReaderFont::Serif => app.fonts.serif_italic,
        ReaderFont::Sans => app.fonts.sans_italic,
    };
    let tx = app.tx.clone();
    let gray = app.lib.settings.grayscale_covers;
    let mobile = app.mobile;
    let flip = mobile && app.lib.settings.page_flip;
    let safe_bottom = crate::platform::safe_area(ui.ctx()).bottom as f32;
    let ctx = ui.ctx().clone();
    let view = ui.max_rect();
    let Some(r) = app.reader.as_mut() else { return };
    // Flip mode geometry: the text area of a page (relative to the view top).
    r.stable_h = r.stable_h.max(view.height());
    let page_top = r.safe_top + 22.0;
    let page_bottom = r.stable_h - safe_bottom - 30.0;
    if flip {
        if r.flip_chapter != r.chapter {
            r.flip_chapter = r.chapter;
            r.flip_page = 0;
            r.flip_pages = vec![0.0];
            r.flip_rows.clear();
            r.flip_block_tops.clear();
        }
        r.scroll_anim = None;
        r.chapter_t0 = now - 10.0; // no fade: the curl is the transition
    }
    let shown_page = r.flip_page;
    let flip_offset = r.flip_pages.get(r.flip_page).copied().unwrap_or(0.0);
    let flip_cut = r.flip_pages.get(r.flip_page + 1).map(|n| n + page_top - flip_offset).unwrap_or(f32::INFINITY);
    let mut rows: Vec<(f32, f32)> = vec![];
    let mut block_tops: Vec<f32> = vec![];
    let mut block_rects: Vec<(usize, Rect)> = vec![];
    let book = app.lib.books.iter().find(|b| b.id == r.book_id).cloned().unwrap_or_default();
    // Taps that land between paragraphs (phone): page turns / toolbar toggle.
    let mut tapped: Option<f32> = None;
    if mobile {
        let bg = ui.interact(ui.max_rect(), Id::new("reader-tap"), Sense::click());
        if bg.clicked() {
            tapped = bg.interact_pointer_pos().map(|p| p.x);
        }
    }
    let chapter_idx = r.chapter;
    let highlights: HashMap<usize, &Highlight> = book
        .highlights
        .iter()
        .filter(|h| h.pos.chapter == chapter_idx)
        .map(|h| (h.pos.block, h))
        .collect();
    let bookmarks: HashSet<usize> = book.bookmarks.iter().filter(|b| b.pos.chapter == chapter_idx).map(|b| b.pos.block).collect();
    let mut acts: Vec<BlockAct> = vec![];

    let t = progress_since(now, r.chapter_t0, 0.4);
    if t < 1.0 {
        ctx.request_repaint();
    }

    let mut sa = egui::ScrollArea::vertical()
        .id_salt(("chapter", &r.book_id, chapter_idx))
        .auto_shrink([false, false]);
    if flip {
        sa = sa
            .enable_scrolling(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .vertical_scroll_offset(flip_offset);
    } else if let Some(v) = r.anim_offset(now) {
        sa = sa.vertical_scroll_offset(v);
        if r.scroll_anim.map(|a| now - a.2 > 0.34).unwrap_or(false) {
            r.scroll_anim = None;
        } else {
            ctx.request_repaint();
        }
    }

    let avail_w = ui.available_width();
    let margin = if mobile { if avail_w > 600.0 { 48.0 } else { 44.0 } } else { 64.0 };
    let col_w = s.column_width.min(avail_w - margin).max(240.0f32.min(avail_w - 24.0));
    let pad = ((avail_w - col_w) / 2.0).max(0.0);
    let mut top_block = None;
    let mut last_visible = 0;
    let chapters_len = r.chapters().len();
    let next_title = if chapter_idx + 1 < chapters_len { Some(r.chapter_title(chapter_idx + 1)) } else { None };
    let mut go_next = false;
    let mut go_prev = false;
    let mut mark_finished = false;
    let mut close = false;

    let out = sa.show(ui, |ui| {
        let content_top = ui.min_rect().top();
        if flip {
            // only the lines that fit on this page
            let c = ui.clip_rect();
            // Only this page's lines: hide the previous page's tail above the
            // text area and the next page's head below it.
            let top = if r.flip_page == 0 { 0.0 } else { page_top - 1.0 };
            ui.set_clip_rect(c.intersect(Rect::from_min_max(pos2(c.left() - 100.0, c.top() + top), pos2(c.right() + 100.0, c.top() + flip_cut))));
        }
        ui.multiply_opacity(t);
        ui.add_space(r.top_pad + (1.0 - t) * 24.0);
        let clip = ui.clip_rect();
        let threshold = clip.top() + 70.0;
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let Content::Text(chs) = &r.doc.content else { return };
                let ch = &chs[chapter_idx];
                let para_gap = s.font_size * s.paragraph_spacing;
                for (bi, block) in ch.blocks.iter().enumerate() {
                    let before = match block.kind {
                        BlockKind::Heading(_) if bi > 0 => s.font_size * 1.6,
                        BlockKind::Image(_) | BlockKind::Rule => s.font_size * 0.6,
                        _ => 0.0,
                    };
                    ui.add_space(before);
                    block_tops.push(ui.cursor().top() - content_top);
                    let bg_idx = ui.painter().add(Shape::Noop);
                    let resp_rect: Rect;
                    let mut resp_opt: Option<egui::Response> = None;
                    let rows_before = rows.len();
                    match &block.kind {
                        BlockKind::Rule => {
                            let (rect, rr) = ui.allocate_exact_size(vec2(col_w, s.font_size * 2.0), if mobile { Sense::click() } else { Sense::hover() });
                            if rr.clicked() {
                                tapped = rr.interact_pointer_pos().map(|p| p.x);
                            }
                            for k in -1..=1 {
                                ui.painter().circle_filled(rect.center() + vec2(k as f32 * 14.0, 0.0), 1.6, pal.dim);
                            }
                            resp_rect = rect;
                        }
                        BlockKind::Image(key) => {
                            if let Some((tex, at)) = r.images.get(key) {
                                let sz = tex.size_vec2();
                                let ppp = ctx.pixels_per_point();
                                let w = (sz.x / ppp * 1.4).min(col_w);
                                let h = w * sz.y / sz.x.max(1.0);
                                let (rect, rr) = ui.allocate_exact_size(vec2(col_w, h), if mobile { Sense::click() } else { Sense::hover() });
                                if rr.clicked() {
                                    tapped = rr.interact_pointer_pos().map(|p| p.x);
                                }
                                let ir = Rect::from_center_size(rect.center(), vec2(w, h));
                                let a = progress_since(now, *at, 0.4);
                                if a < 1.0 {
                                    ctx.request_repaint();
                                }
                                let tint = if pal.dark > 0.5 { Color32::from_gray(225) } else { Color32::WHITE };
                                ui.painter().image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint.gamma_multiply(a));
                                resp_rect = rect;
                            } else {
                                let (rect, _) = ui.allocate_exact_size(vec2(col_w, 120.0), Sense::hover());
                                if ui.is_rect_visible(rect.expand(800.0)) && !r.img_req.contains(key) {
                                    if let Some(bytes) = r.doc.images.get(key) {
                                        r.img_req.insert(key.clone());
                                        worker::spawn_image(r.book_id.clone(), key.clone(), bytes.clone(), gray, tx.clone(), ctx.clone());
                                    }
                                }
                                if r.img_req.contains(key) {
                                    ui.painter().rect_filled(rect.shrink2(vec2(col_w * 0.3, 10.0)), CornerRadius::same(6), pal.hover);
                                }
                                resp_rect = rect;
                            }
                        }
                        _ => {
                            let hl = highlights.get(&bi);
                            let (indent, w) = match block.kind {
                                BlockKind::Quote => (22.0, col_w - 22.0),
                                BlockKind::ListItem => (8.0, col_w - 8.0),
                                BlockKind::Pre => (14.0, col_w - 28.0),
                                _ => (0.0, col_w),
                            };
                            let job = block_job(block, &s, &pal, has_italic, hl.is_some(), w);
                            let resp = ui
                                .horizontal(|ui| {
                                    ui.add_space(indent);
                                    if mobile {
                                        // Lay out here so flip mode knows where each line is.
                                        let galley = ui.fonts(|f| f.layout_job(job));
                                        let row_rects: Vec<Rect> = galley.rows.iter().map(|r| r.rect).collect();
                                        let resp = ui.add(Label::new(galley).selectable(false).sense(Sense::click()));
                                        for rr in row_rects {
                                            rows.push((resp.rect.top() + rr.top() - content_top, resp.rect.top() + rr.bottom() - content_top));
                                        }
                                        resp
                                    } else {
                                        ui.add(Label::new(job).selectable(true).wrap())
                                    }
                                })
                                .inner;
                            let rect = resp.rect;
                            if block.kind == BlockKind::Quote {
                                ui.painter().line_segment(
                                    [pos2(rect.left() - 14.0, rect.top() + 4.0), pos2(rect.left() - 14.0, rect.bottom() - 4.0)],
                                    Stroke::new(2.0_f32, pal.border_strong),
                                );
                            }
                            if block.kind == BlockKind::Pre {
                                ui.painter().set(
                                    bg_idx,
                                    Shape::rect_filled(rect.expand2(vec2(14.0, 10.0)), CornerRadius::same(8), pal.hover),
                                );
                            }
                            if let Some(h) = hl {
                                if !h.note.is_empty() {
                                    let (dx, sz) = if mobile { (13.0, 12.0) } else { (26.0, 16.0) };
                                    let ir = Rect::from_center_size(pos2(rect.left() - indent - dx, rect.top() + s.font_size * 0.7), vec2(sz, sz));
                                    let nr = ui.interact(ir.expand(4.0), Id::new(("note-mark", chapter_idx, bi)), Sense::click());
                                    icons::paint(ui.painter(), ir, Icon::Note, if nr.hovered() { pal.text } else { pal.dim });
                                    let note = h.note.clone();
                                    if nr.clicked() {
                                        acts.push(BlockAct::Note(bi));
                                    }
                                    nr.on_hover_ui(|ui| {
                                        ui.set_max_width(300.0);
                                        ui.label(note);
                                    });
                                }
                            }
                            resp_rect = rect;
                            resp_opt = Some(resp);
                        }
                    }
                    if bookmarks.contains(&bi) {
                        let ir = if mobile {
                            Rect::from_min_size(pos2(ui.max_rect().right() + 6.0, resp_rect.top() + 2.0), vec2(11.0, 13.0))
                        } else {
                            Rect::from_min_size(pos2(ui.max_rect().right() + 18.0, resp_rect.top() + 2.0), vec2(16.0, 18.0))
                        };
                        icons::paint(ui.painter(), ir, Icon::BookmarkFilled, pal.text);
                    }
                    // flash animation for search jumps
                    if let Some((fc, fb, ft)) = r.flash {
                        if fc == chapter_idx && fb == bi {
                            let age = (now - ft) as f32;
                            if age < 2.0 {
                                let a = if age < 0.25 { age / 0.25 } else { 1.0 - ((age - 0.25) / 1.75) };
                                ui.painter().set(
                                    bg_idx,
                                    Shape::rect_filled(resp_rect.expand2(vec2(10.0, 6.0)), CornerRadius::same(6), alpha(pal.highlight, a.clamp(0.0, 1.0))),
                                );
                                ctx.request_repaint();
                            } else {
                                r.flash = None;
                            }
                        }
                    }
                    if rows.len() == rows_before {
                        // images, rules: one unbreakable "line"
                        rows.push((resp_rect.top() - content_top, resp_rect.bottom() - content_top));
                    }
                    block_rects.push((bi, resp_rect));
                    if r.pending_jump == Some(bi) && !flip {
                        ui.scroll_to_rect(Rect::from_min_size(resp_rect.min - vec2(0.0, r.top_pad), resp_rect.size()), Some(Align::TOP));
                        r.pending_jump = None;
                    }
                    if top_block.is_none() && resp_rect.bottom() > threshold {
                        top_block = Some(bi);
                    }
                    if resp_rect.top() < clip.bottom() - 40.0 {
                        last_visible = bi;
                    }
                    if let (true, Some(resp)) = (mobile, &resp_opt) {
                        if resp.secondary_clicked() {
                            acts.push(BlockAct::Action(bi));
                        } else if resp.clicked() {
                            tapped = resp.interact_pointer_pos().map(|p| p.x);
                        }
                    }
                    if let (false, Some(resp)) = (mobile, resp_opt) {
                        let plain = block.plain();
                        let is_hl = highlights.contains_key(&bi);
                        resp.context_menu(|ui| {
                            ui.set_min_width(190.0);
                            if is_hl {
                                if ui.button("Remove highlight").clicked() {
                                    acts.push(BlockAct::Unhighlight(bi));
                                    ui.close_menu();
                                }
                            } else if ui.button("Highlight paragraph").clicked() {
                                acts.push(BlockAct::Highlight(bi));
                                ui.close_menu();
                            }
                            if ui.button(if is_hl { "Edit note…" } else { "Add note…" }).clicked() {
                                acts.push(BlockAct::Note(bi));
                                ui.close_menu();
                            }
                            if ui.button("Bookmark here").clicked() {
                                acts.push(BlockAct::Bookmark(bi));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Copy paragraph").clicked() {
                                acts.push(BlockAct::Copy(plain.clone()));
                                ui.close_menu();
                            }
                        });
                    }
                    let after = match block.kind {
                        BlockKind::Heading(_) => s.font_size * 0.7,
                        BlockKind::ListItem => para_gap * 0.4,
                        BlockKind::Pre => para_gap + 10.0,
                        _ => para_gap,
                    };
                    ui.add_space(after);
                }

                // Chapter end
                ui.add_space(56.0);
                let end = ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let (rr, _) = ui.allocate_exact_size(vec2(60.0, 1.0), Sense::hover());
                    ui.painter().rect_filled(rr, 0.0, pal.border_strong);
                    ui.add_space(18.0);
                    if let Some(nt) = &next_title {
                        ui.label(RichText::new("Next").size(12.0).color(pal.faint));
                        let g = widgets::text_button(ui, &pal, &util::truncate(nt, 60), s.font_size * 1.05, pal.text);
                        if g.clicked() {
                            go_next = true;
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if mobile { "or tap the right edge at the end of a chapter" } else { "→  or press Space at the end of a chapter" })
                                .size(11.5)
                                .color(pal.faint),
                        );
                    } else {
                        ui.label(RichText::new("The End").font(FontId::new(s.font_size * 1.4, fam("serif"))).color(pal.text));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let w = 300.0;
                            ui.add_space((ui.available_width() - w).max(0.0) / 2.0);
                            if book.status != Status::Finished {
                                if widgets::primary_button(ui, &pal, "Mark as finished").clicked() {
                                    mark_finished = true;
                                }
                            }
                            if widgets::ghost_button(ui, &pal, Some(Icon::Books), "Back to library").clicked() {
                                close = true;
                            }
                        });
                    }
                    if chapter_idx > 0 {
                        ui.add_space(8.0);
                        if widgets::text_button(ui, &pal, "← Previous chapter", 12.5, pal.faint).clicked() {
                            go_prev = true;
                        }
                    }
                });
                rows.push((end.response.rect.top() - content_top - 40.0, end.response.rect.bottom() - content_top));
                ui.add_space(if flip { view.height() + 160.0 } else { 160.0 });
            });
        });
    });

    r.offset = out.state.offset.y;
    r.viewport_h = out.inner_rect.height();
    r.content_h = out.content_size.y;
    if flip {
        r.flip_pages = paginate(&rows, page_top, page_bottom);
        r.flip_rows = rows;
        r.flip_block_tops = block_tops;
        r.flip_block_rects = block_rects;
        if r.flip_want_last {
            r.flip_want_last = false;
            r.flip_page = r.flip_pages.len().saturating_sub(1);
        }
        if let Some(b) = r.pending_jump.take() {
            let y = r.flip_block_tops.get(b).copied().unwrap_or(0.0) - page_top;
            r.flip_page = r.flip_pages.iter().rposition(|&o| o <= y + 1.0).unwrap_or(0);
        }
        r.flip_page = r.flip_page.min(r.flip_pages.len().saturating_sub(1));
        r.flip_stale = r.flip_page != shown_page;
    }
    r.top_block = top_block.unwrap_or(0);
    r.visible = (r.top_block, last_visible.max(r.top_block));
    let max = r.max_offset();
    r.frac = if max <= 1.0 { 1.0 } else { (r.offset / max).clamp(0.0, 1.0) };
    if flip {
        let n = r.flip_pages.len();
        r.frac = if r.flip_rows.is_empty() { 0.0 } else if n <= 1 { 1.0 } else { r.flip_page as f32 / (n - 1) as f32 };
    }
    if let Some(&before) = r.chars_before.get(chapter_idx) {
        let chars = r.chapters()[chapter_idx].chars;
        let p = (before as f32 + chars as f32 * r.frac) / r.total_chars as f32;
        r.progress = p.clamp(0.0, 1.0);
    }
    if go_next {
        r.next_section(now);
    }
    if go_prev {
        r.prev_section(now);
    }
    if let (Some(x), false) = (tapped, flip) {
        let w = ui.max_rect().width();
        tap(r, x - ui.max_rect().left(), w, now);
    }
    // Reading on (scrolling) tucks the phone toolbars away.
    if mobile && r.chrome_on && (r.offset - r.chrome_anchor).abs() > 48.0 {
        r.chrome_on = false;
    }
    if !r.chrome_on {
        r.chrome_anchor = r.offset;
    }
    if out.state.offset.y > 0.0 || go_next || go_prev {
        app.dirty = true;
    }
    if mark_finished {
        r.finished_marked = true;
        let id = r.book_id.clone();
        crate::ui::library::set_status(app, &id, Status::Finished);
        app.toast("Marked as finished");
    }
    apply_block_acts(app, &ctx, acts);
    if close {
        app.close_reader();
        return;
    }
    if flip {
        let paper = pal.bg;
        flip_layer(app, ui, view, paper);
    }
}

fn apply_block_acts(app: &mut App, ctx: &egui::Context, acts: Vec<BlockAct>) {
    for a in acts {
        let Some(r) = app.reader.as_mut() else { return };
        let ch = r.chapter;
        let id = r.book_id.clone();
        match a {
            BlockAct::Action(bi) => r.action = Some(bi),
            BlockAct::Copy(t) => {
                ctx.copy_text(t);
                app.toast("Copied");
            }
            BlockAct::Highlight(bi) => {
                let text = r.block_text(Position { chapter: ch, block: bi });
                let nid = app.lib.new_id();
                if let Some(b) = app.lib.book_mut(&id) {
                    b.highlights.push(Highlight { id: nid, pos: Position { chapter: ch, block: bi }, text, note: String::new(), created: util::now_ts() });
                    b.highlights.sort_by_key(|h| (h.pos.chapter, h.pos.block));
                }
                app.dirty = true;
            }
            BlockAct::Unhighlight(bi) => {
                if let Some(b) = app.lib.book_mut(&id) {
                    b.highlights.retain(|h| !(h.pos.chapter == ch && h.pos.block == bi));
                }
                app.dirty = true;
            }
            BlockAct::Note(bi) => {
                let pos = Position { chapter: ch, block: bi };
                let text = r.block_text(pos);
                let existing = app
                    .lib
                    .book(&id)
                    .and_then(|b| b.highlights.iter().find(|h| h.pos == pos))
                    .map(|h| h.note.clone())
                    .unwrap_or_default();
                let now = app.now;
                if let Some(r) = app.reader.as_mut() {
                    r.note_edit = Some((pos, text, existing, now));
                }
            }
            BlockAct::Bookmark(bi) => {
                let pos = Position { chapter: ch, block: bi };
                let label = r.chapter_title(ch);
                let nid = app.lib.new_id();
                if let Some(b) = app.lib.book_mut(&id) {
                    if !b.bookmarks.iter().any(|x| x.pos == pos) {
                        b.bookmarks.push(Bookmark { id: nid, pos, label, created: util::now_ts() });
                        b.bookmarks.sort_by_key(|b| (b.pos.chapter, b.pos.block));
                    }
                }
                app.dirty = true;
                app.toast("Bookmarked");
            }
        }
    }
}

// ───────────────────────────── Page view (PDF / comics) ─────────────────────────────

fn pages_view(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let now = app.now;
    let zoom = app.lib.settings.page_zoom;
    let invert = pal.dark > 0.5 && app.lib.settings.invert_pages_dark && app.reader.as_ref().map(|r| r.format == Format::Pdf).unwrap_or(false);
    let ctx = ui.ctx().clone();
    let mobile = app.mobile;
    let Some(r) = app.reader.as_mut() else { return };
    let Content::Pages { count, aspect } = r.doc.content else { return };
    let mut tapped: Option<f32> = None;
    if mobile {
        let bg = ui.interact(ui.max_rect(), Id::new("pages-tap"), Sense::click());
        if bg.clicked() {
            tapped = bg.interact_pointer_pos().map(|p| p.x - ui.max_rect().left());
        }
    }
    if r.pages_inverted != invert {
        r.pages_inverted = invert;
        r.pages.clear();
        r.page_req.clear();
    }
    let avail = ui.available_size();
    let side = if mobile { 12.0 } else { 96.0 };
    let base_w = ((avail.x - side).min(920.0) * zoom).max(160.0);
    let page_h = base_w * aspect;
    let gap = if mobile { 12.0 } else { 22.0 };
    let slot = page_h + gap;
    let total_h = r.top_pad + count as f32 * slot + 120.0;
    let content_w = avail.x.max(base_w + side);
    let ppp = ctx.pixels_per_point();
    let bucket = ((((base_w * ppp) / 256.0).ceil() * 256.0) as u32).clamp(512, 3584);

    let mut sa = egui::ScrollArea::both().id_salt(("pages", &r.book_id)).auto_shrink([false, false]);
    if let Some((p, animate)) = r.page_jump.take() {
        let target = r.top_pad - 16.0 + p as f32 * slot;
        if animate && (target - r.offset).abs() < slot * 6.0 {
            r.scroll_anim = Some((r.anim_offset(now).unwrap_or(r.offset), target, now));
        } else {
            r.scroll_anim = None;
            sa = sa.vertical_scroll_offset(target);
            r.current_page = p;
        }
    }
    if let Some(v) = r.anim_offset(now) {
        sa = sa.vertical_scroll_offset(v);
        if r.scroll_anim.map(|a| now - a.2 > 0.34).unwrap_or(false) {
            r.scroll_anim = None;
        } else {
            ctx.request_repaint();
        }
    }
    let mut wanted: Vec<usize> = vec![];
    let out = sa.show_viewport(ui, |ui, vp| {
        let origin = ui.min_rect().min;
        ui.set_min_size(vec2(content_w, total_h));
        let first = (((vp.min.y - r.top_pad) / slot).floor().max(0.0)) as usize;
        let last = ((((vp.max.y - r.top_pad) / slot).ceil()) as usize).min(count.saturating_sub(1));
        let mid = vp.center().y;
        r.current_page = (((mid - r.top_pad) / slot).floor().max(0.0) as usize).min(count.saturating_sub(1));
        for i in first..=last.max(first) {
            if i >= count {
                break;
            }
            let rect = Rect::from_min_size(
                origin + vec2((content_w - base_w) / 2.0, r.top_pad + i as f32 * slot),
                vec2(base_w, page_h),
            );
            widgets::shadow(ui, &pal, rect, 0.35, 2);
            let paper = if invert { Color32::from_gray(12) } else { Color32::WHITE };
            ui.painter().rect_filled(rect, CornerRadius::same(2), if r.format == Format::Pdf { paper } else { pal.surface });
            match r.pages.get(&i) {
                Some(pt) => {
                    let a = progress_since(now, pt.at, 0.3);
                    if a < 1.0 {
                        ctx.request_repaint();
                    }
                    let sz = pt.tex.size_vec2();
                    let fit = (rect.width() / sz.x).min(rect.height() / sz.y);
                    let ir = Rect::from_center_size(rect.center(), sz * fit);
                    ui.painter().image(pt.tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
                    if pt.width != bucket {
                        wanted.push(i);
                    }
                }
                None => {
                    widgets::spinner(ui, rect.center(), 10.0, pal.faint);
                    wanted.push(i);
                }
            }
            ui.painter().rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0_f32, alpha(pal.text, 0.06)), StrokeKind::Outside);
        }
        // prefetch neighbours
        for i in [last + 1, last + 2, first.saturating_sub(1)] {
            if i < count && !r.pages.contains_key(&i) {
                wanted.push(i);
            }
        }
    });
    r.offset = out.state.offset.y;
    r.viewport_h = out.inner_rect.height();
    r.content_h = out.content_size.y;
    r.progress = if count <= 1 { 1.0 } else { (r.current_page as f32 / (count - 1) as f32).clamp(0.0, 1.0) };
    r.chapter = r.current_page;
    if let Some(x) = tapped {
        tap(r, x, avail.x, now);
    }
    if mobile && r.chrome_on && (r.offset - r.chrome_anchor).abs() > 48.0 {
        r.chrome_on = false;
    }
    if !r.chrome_on {
        r.chrome_anchor = r.offset;
    }
    if out.state.offset.y > 0.0 {
        app.dirty = true;
    }

    for p in wanted {
        if r.page_req.contains(&(p, bucket)) {
            continue;
        }
        r.page_req.insert((p, bucket));
        app.pages.request(PageReq {
            book_id: r.book_id.clone(),
            path: r.path.clone(),
            format: r.format,
            page: p,
            width: bucket,
            invert,
        });
    }
    // evict far pages
    let cur = r.current_page;
    r.pages.retain(|&k, _| (k as i64 - cur as i64).abs() <= 12);
}

// ───────────────────────────── Flip mode (phone) ─────────────────────────────

/// Split a chapter into pages at line boundaries. `rows` are (top, bottom) of
/// every line in content coordinates; a page shows content y from
/// `offset + top` to `offset + bottom` of the view. Returns page start offsets.
fn paginate(rows: &[(f32, f32)], top: f32, bottom: f32) -> Vec<f32> {
    let h = (bottom - top).max(40.0);
    let mut pages = vec![0.0];
    let mut o = 0.0f32;
    while pages.len() < 20_000 {
        let limit = o + bottom;
        let Some(&(rt, _)) = rows.iter().find(|r| r.1 > limit + 0.5) else { break };
        let mut n = rt - top;
        if n <= o + 1.0 {
            n = o + h; // a single line taller than a page
        }
        pages.push(n);
        o = n;
    }
    pages
}

/// Begin turning a page (`dir` +1 next, -1 back). Snapshots the page shown this
/// frame and moves the reader to the new page for the next frame.
fn start_flip(r: &mut ReaderState, dir: i32, drag: bool, tilt: f32, horizontal: bool, now: f64, painter: &egui::Painter, view: Rect) -> bool {
    let from;
    if r.paged() {
        let count = r.doc.sections();
        let cur = r.flip_page.min(count.saturating_sub(1));
        let next = cur as i64 + dir as i64;
        if next < 0 || next >= count as i64 {
            return false;
        }
        from = (0, cur);
        r.flip_page = next as usize;
        r.current_page = r.flip_page;
    } else {
        let chapters = r.chapters().len();
        from = (r.chapter, r.flip_page);
        if dir > 0 {
            if r.flip_page + 1 < r.flip_pages.len() {
                r.flip_page += 1;
            } else if r.chapter + 1 < chapters {
                r.chapter += 1;
            } else {
                return false;
            }
        } else if r.flip_page > 0 {
            r.flip_page -= 1;
        } else if r.chapter > 0 {
            r.chapter -= 1;
            r.flip_want_last = true;
        } else {
            return false;
        }
    }
    crate::curl::capture(painter, view, 0);
    let (a, b) = if dir > 0 { (0.0, 1.0) } else { (1.0, 0.0) };
    r.flip = Some(Flip {
        dir,
        stage: 0,
        turn: a,
        drag,
        anim: if drag { None } else { Some((a, b, now)) },
        from,
        tilt,
        back_captured: false,
        horizontal,
    });
    r.chrome_on = false;
    true
}

/// Gestures and the page-curl overlay for flip mode. Call after the page content.
fn flip_layer(app: &mut App, ui: &mut Ui, view: Rect, paper: Color32) {
    let now = app.now;
    let ctx = ui.ctx().clone();
    let painter = ui.painter().clone();
    let Some(r) = app.reader.as_mut() else { return };
    let (w, h) = (view.width(), view.height());
    let radius = (w * 0.1).clamp(24.0, 64.0);
    let hit = ui.interact(view, Id::new("flip-hit"), Sense::click_and_drag());
    let busy = r.flip.is_some();

    if hit.secondary_clicked() && !busy && !r.paged() {
        // long-press a paragraph
        if let Some(p) = hit.interact_pointer_pos() {
            if let Some(&(bi, _)) = r.flip_block_rects.iter().find(|(_, rc)| rc.expand(6.0).contains(p)) {
                r.action = Some(bi);
            }
        }
    } else if hit.clicked() && !busy {
        if let Some(p) = hit.interact_pointer_pos() {
            let x = p.x - view.left();
            let tilt = ((p.y - view.center().y) / h) * 0.3;
            if x < w * 0.28 {
                start_flip(r, -1, false, tilt, true, now, &painter, view);
            } else if x > w * 0.72 {
                start_flip(r, 1, false, tilt, true, now, &painter, view);
            } else {
                r.chrome_on = !r.chrome_on;
                r.chrome_anchor = r.offset;
            }
        }
    }

    // Drag: the sheet follows the finger.
    if hit.dragged() {
        let (origin, cur) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
        if let (Some(o), Some(c)) = (origin, cur) {
            let d = c - o;
            if r.flip.is_none() && d.length() > 14.0 {
                let horizontal = d.x.abs() >= d.y.abs();
                let dir = if horizontal { if d.x < 0.0 { 1 } else { -1 } } else if d.y < 0.0 { 1 } else { -1 };
                let tilt = ((o.y - view.center().y) / h) * 0.45;
                start_flip(r, dir, true, tilt, horizontal, now, &painter, view);
            }
            if let Some(f) = r.flip.as_mut().filter(|f| f.drag) {
                let amt = if f.horizontal { -d.x / (w * 0.85) } else { -d.y / (h * 0.55) };
                f.turn = if f.dir > 0 { amt.clamp(0.0, 1.0) } else { (1.0 + amt).clamp(0.0, 1.0) };
            }
        }
    }
    if hit.drag_stopped() {
        if let Some(f) = r.flip.as_mut().filter(|f| f.drag) {
            f.drag = false;
            let v = ctx.input(|i| i.pointer.velocity());
            let v_axis = if f.horizontal { v.x } else { v.y };
            // positive = moving the way this flip goes
            let along = -v_axis * f.dir as f32;
            let progress = if f.dir > 0 { f.turn } else { 1.0 - f.turn };
            let complete = (progress > 0.33 || along > 450.0) && along > -450.0;
            let target = if complete == (f.dir > 0) { 1.0 } else { 0.0 };
            f.anim = Some((f.turn, target, now));
        }
    }

    // Animate and draw.
    let Some(mut f) = r.flip else { return };
    ctx.request_repaint();
    if f.stage == 0 {
        // This frame still shows the old page; it was just captured.
        f.stage = 1;
        r.flip = Some(f);
        return;
    }
    let mut finished = false;
    if let Some((a, b, t0)) = f.anim {
        let dur = 0.46 * (b - a).abs().max(0.35);
        let k = if util::reduced_motion() { 1.0 } else { ease_out_cubic(((now - t0) as f32 / dur).clamp(0.0, 1.0)) };
        f.turn = a + (b - a) * k;
        finished = k >= 1.0;
    }
    if f.dir < 0 && !f.back_captured {
        if r.flip_stale {
            // The earlier page is still being laid out: keep the old page on screen.
            let slant = f.tilt.abs() * h * 0.5;
            crate::curl::draw(&painter, view, 0, None, w + radius + slant, f.tilt, radius, paper);
            r.flip = Some(f);
            return;
        }
        // turning back: snapshot the earlier page (drawn live this frame)
        crate::curl::capture(&painter, view, 1);
        f.back_captured = true;
        if let Some((_, b, _)) = f.anim {
            f.anim = Some((f.turn, b, now)); // start the turn from here
        }
    }
    let slant = f.tilt.abs() * h * 0.5;
    let fold = (w + radius + slant) + (-radius - 4.0 - slant - (w + radius + slant)) * f.turn;
    if f.dir > 0 {
        crate::curl::draw(&painter, view, 0, None, fold, f.tilt, radius, paper);
    } else {
        crate::curl::draw(&painter, view, 1, Some(0), fold, f.tilt, radius, paper);
    }
    if f.stage == 2 {
        r.flip = None;
        return;
    }
    if finished {
        let completed = (f.dir > 0 && f.turn >= 1.0) || (f.dir < 0 && f.turn <= 0.0);
        if completed {
            r.flip = None;
            return;
        }
        // Cancelled: go back to the original page under the cover of one more frame.
        if r.paged() {
            r.flip_page = f.from.1;
            r.current_page = f.from.1;
        } else {
            r.chapter = f.from.0;
            r.flip_chapter = f.from.0;
            r.flip_page = f.from.1;
            r.flip_want_last = false;
        }
        f.stage = 2;
    }
    r.flip = Some(f);
}

// ───────────────────────────── Phone page view (PDF / comics) ─────────────────────────────

const PZ_MAX: f32 = 5.0;
const PZ_DOUBLE: f32 = 2.5;

/// Re-anchor the scroll position so the content point under `focal` (viewport
/// coordinates) stays put when the page zoom goes from `z0` to `z1`.
#[allow(clippy::too_many_arguments)]
fn anchor_zoom(pan: egui::Vec2, focal: egui::Vec2, z0: f32, z1: f32, fit_w: f32, aspect: f32, gap: f32, top: f32, view_w: f32, side: f32) -> egui::Vec2 {
    let geom = |z: f32| {
        let w = fit_w * z;
        let slot = w * aspect + gap;
        let content_w = view_w.max(w + side);
        let x0 = (content_w - w) / 2.0;
        (w, slot, x0)
    };
    let (w0, slot0, x00) = geom(z0);
    let (w1, slot1, x01) = geom(z1);
    let cy = pan.y + focal.y;
    let idx = (cy - top) / slot0;
    let ny = top + idx * slot1 - focal.y;
    let cx = pan.x + focal.x;
    let u = (cx - x00) / w0.max(1.0);
    let nx = x01 + u * w1 - focal.x;
    vec2(nx, ny)
}

fn pages_view_mobile(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let now = app.now;
    let flip_mode = app.lib.settings.page_flip;
    let invert = pal.dark > 0.5 && app.lib.settings.invert_pages_dark && app.reader.as_ref().map(|r| r.format == Format::Pdf).unwrap_or(false);
    let ctx = ui.ctx().clone();
    let Some(r) = app.reader.as_mut() else { return };
    let Content::Pages { count, aspect } = r.doc.content else { return };
    if r.pages_inverted != invert {
        r.pages_inverted = invert;
        r.pages.clear();
        r.page_req.clear();
    }
    let view = ui.max_rect();
    let avail = view.size();
    let side = 12.0;
    let gap = 12.0;
    let fit_w = (avail.x - side).min(920.0).max(160.0);
    let top = r.top_pad;

    // ── gestures ──
    let pinch = ctx.input(|i| i.multi_touch());
    let mut zoom_to: Option<(f32, egui::Pos2)> = None;
    if let Some(mt) = pinch {
        if (mt.zoom_delta - 1.0).abs() > 0.0005 {
            let z1 = (r.pz * mt.zoom_delta).clamp(1.0, PZ_MAX);
            zoom_to = Some((z1, mt.center_pos));
        }
        r.pz_anim = None;
        r.pending_tap = None;
    }
    if let Some((from, to, start, focal)) = r.pz_anim {
        let t = if util::reduced_motion() { 1.0 } else { ease_out_cubic(((now - start) as f32 / 0.32).clamp(0.0, 1.0)) };
        zoom_to = Some((from + (to - from) * t, focal));
        if t >= 1.0 {
            r.pz_anim = None;
        }
        ctx.request_repaint();
    }
    if let Some((z1, focal)) = zoom_to {
        if (z1 - r.pz).abs() > 0.0001 {
            let f = focal - view.min;
            let mut p = anchor_zoom(r.pan, f, r.pz, z1, fit_w, aspect, gap, top, avail.x, side);
            if let Some(mt) = pinch {
                p -= mt.translation_delta;
            }
            r.pz = z1;
            r.pan = p;
            r.set_pan = true;
            r.last_zoom_at = now;
            r.pill_at = now;
        } else if let Some(mt) = pinch {
            r.pan -= mt.translation_delta;
            r.set_pan = true;
        }
    }

    // ── flip mode: one page per screen (pinch in to pan around a page) ──
    if flip_mode && r.pz <= 1.001 && r.pz_anim.is_none() {
        let safe_bottom = crate::platform::safe_area(&ctx).bottom as f32;
        r.stable_h = r.stable_h.max(view.height());
        let area = Rect::from_min_max(
            pos2(view.left() + 8.0, view.top() + r.safe_top + 10.0),
            pos2(view.right() - 8.0, view.top() + r.stable_h - safe_bottom - 14.0),
        );
        let pw = area.width().min(area.height() / aspect);
        let rect = Rect::from_center_size(area.center(), vec2(pw, pw * aspect));
        if r.flip.is_none() && r.page_jump.is_some() {
            if let Some((p, _)) = r.page_jump.take() {
                r.flip_page = p;
            }
        }
        let i = r.flip_page.min(count.saturating_sub(1));
        r.flip_page = i;
        r.current_page = i;
        let bucket = ((((pw * ctx.pixels_per_point()) / 256.0).ceil() * 256.0) as u32).clamp(512, 2816);
        let paper = if invert { Color32::from_gray(12) } else { Color32::WHITE };
        ui.painter().rect_filled(view, 0.0, pal.bg);
        widgets::shadow(ui, &pal, rect, 0.3, 2);
        ui.painter().rect_filled(rect, CornerRadius::same(2), if r.format == Format::Pdf { paper } else { pal.surface });
        let mut wanted = vec![];
        match r.pages.get(&i) {
            Some(pt) => {
                let sz = pt.tex.size_vec2();
                let fit = (rect.width() / sz.x).min(rect.height() / sz.y);
                let ir = Rect::from_center_size(rect.center(), sz * fit);
                ui.painter().image(pt.tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                if pt.width != bucket {
                    wanted.push(i);
                }
            }
            None => {
                widgets::spinner(ui, rect.center(), 10.0, pal.faint);
                wanted.push(i);
            }
        }
        for j in [i + 1, i.saturating_sub(1), i + 2] {
            if j < count && !r.pages.contains_key(&j) {
                wanted.push(j);
            }
        }
        r.progress = if count <= 1 { 1.0 } else { (i as f32 / (count - 1) as f32).clamp(0.0, 1.0) };
        r.chapter = i;
        r.offset = 100.0; // not at the "top": toolbars stay tucked away
        if i != r.last_page_seen {
            r.last_page_seen = i;
            app.dirty = true;
        }
        for p in wanted {
            if r.page_req.insert((p, bucket)) {
                app.pages.request(PageReq { book_id: r.book_id.clone(), path: r.path.clone(), format: r.format, page: p, width: bucket, invert });
            }
        }
        r.pages.retain(|&k, _| (k as i64 - i as i64).abs() <= 4);
        r.pan = egui::Vec2::ZERO;
        let back = if r.format == Format::Pdf { paper } else { pal.surface };
        flip_layer(app, ui, view, back);
        return;
    }
    if flip_mode && r.flip_page != r.current_page && r.pz > 1.001 && now - r.last_zoom_at < 0.05 && r.page_jump.is_none() {
        // just pinched in from a single page: show that page in the pan view
        r.page_jump = Some((r.flip_page, false));
    }

    // ── layout ──
    let base_w = fit_w * r.pz;
    let page_h = base_w * aspect;
    let slot = page_h + gap;
    let total_h = top + count as f32 * slot + 140.0;
    let content_w = avail.x.max(base_w + side);
    let max_pan = vec2((content_w - avail.x).max(0.0), (total_h - avail.y).max(0.0));
    let ppp = ctx.pixels_per_point();
    let zooming = pinch.is_some() || r.pz_anim.is_some() || now - r.last_zoom_at < 0.25;
    let bucket = ((((base_w * ppp) / 256.0).ceil() * 256.0) as u32).clamp(512, 2816);

    // Page jumps (tap zones, contents, scrubber) animate vertically.
    if let Some((p, animate)) = r.page_jump.take() {
        // page top lands just under the top bar
        let target = (p as f32 * slot).clamp(0.0, max_pan.y);
        if animate && (target - r.offset).abs() < slot * 6.0 && !util::reduced_motion() {
            r.scroll_anim = Some((r.anim_offset(now).unwrap_or(r.offset), target, now));
        } else {
            r.scroll_anim = None;
            r.pan.y = target;
            r.set_pan = true;
            r.current_page = p;
        }
    }
    let mut sa = egui::ScrollArea::both()
        .id_salt(("pages-m", &r.book_id))
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .enable_scrolling(pinch.is_none());
    if let Some(v) = r.anim_offset(now) {
        r.pan.y = v;
        r.set_pan = true;
        if r.scroll_anim.map(|a| now - a.2 > 0.34).unwrap_or(false) {
            r.scroll_anim = None;
        } else {
            ctx.request_repaint();
        }
    }
    if r.set_pan {
        r.pan = vec2(r.pan.x.clamp(0.0, max_pan.x), r.pan.y.clamp(0.0, max_pan.y));
        sa = sa.scroll_offset(r.pan);
        r.set_pan = false;
    }

    let mut wanted: Vec<usize> = vec![];
    let out = sa.show_viewport(ui, |ui, vp| {
        let origin = ui.min_rect().min;
        ui.set_min_size(vec2(content_w, total_h));
        let first = (((vp.min.y - top) / slot).floor().max(0.0)) as usize;
        let last = ((((vp.max.y - top) / slot).ceil()) as usize).min(count.saturating_sub(1));
        r.current_page = (((vp.center().y - top) / slot).floor().max(0.0) as usize).min(count.saturating_sub(1));
        for i in first..=last.max(first) {
            if i >= count {
                break;
            }
            let rect = Rect::from_min_size(origin + vec2((content_w - base_w) / 2.0, top + i as f32 * slot), vec2(base_w, page_h));
            widgets::shadow(ui, &pal, rect, 0.3, 2);
            let paper = if invert { Color32::from_gray(12) } else { Color32::WHITE };
            ui.painter().rect_filled(rect, CornerRadius::same(2), if r.format == Format::Pdf { paper } else { pal.surface });
            match r.pages.get(&i) {
                Some(pt) => {
                    let a = progress_since(now, pt.at, 0.3);
                    if a < 1.0 {
                        ctx.request_repaint();
                    }
                    let sz = pt.tex.size_vec2();
                    let fit = (rect.width() / sz.x).min(rect.height() / sz.y);
                    let ir = Rect::from_center_size(rect.center(), sz * fit);
                    ui.painter().image(pt.tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
                    if pt.width != bucket && !zooming {
                        wanted.push(i);
                    }
                }
                None => {
                    widgets::spinner(ui, rect.center(), 10.0, pal.faint);
                    wanted.push(i);
                }
            }
        }
        for i in [last + 1, first.saturating_sub(1), last + 2] {
            if i < count && !r.pages.contains_key(&i) {
                wanted.push(i);
            }
        }
    });
    if (out.state.offset - r.pan).length() > 0.5 {
        r.pill_at = now;
    }
    // Taps: single (delayed so a second tap can make it a double), double = zoom.
    // Registered after the scroll area so it sits on top: egui routes clicks
    // here and drags (scrolling, flings) to the scroll area underneath.
    let bg = ui.interact(view, Id::new("pages-tap"), Sense::click());
    if bg.clicked() && pinch.is_none() {
        if let Some(p) = bg.interact_pointer_pos() {
            match r.pending_tap {
                Some((q, t)) if now - t < 0.3 && (p - q).length() < 60.0 => {
                    r.pending_tap = None;
                    let to = if r.pz > 1.05 { 1.0 } else { PZ_DOUBLE };
                    r.pz_anim = Some((r.pz, to, now, p));
                }
                _ => r.pending_tap = Some((p, now)),
            }
        }
    }
    if let Some((p, t)) = r.pending_tap {
        if now - t >= 0.3 {
            r.pending_tap = None;
            if r.pz > 1.02 {
                // zoomed in: taps only show / hide the toolbars
                r.chrome_on = !r.chrome_on;
                r.chrome_anchor = r.offset;
            } else {
                tap(r, p.x - view.left(), avail.x, now);
            }
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
    }


    r.pan = out.state.offset;
    r.offset = out.state.offset.y;
    r.viewport_h = out.inner_rect.height();
    r.content_h = out.content_size.y;
    r.progress = if count <= 1 { 1.0 } else { (r.current_page as f32 / (count - 1) as f32).clamp(0.0, 1.0) };
    r.chapter = r.current_page;
    r.flip_page = r.current_page;
    if r.current_page != r.last_page_seen {
        r.last_page_seen = r.current_page;
        r.pill_at = now;
        app.dirty = true;
    }
    if r.chrome_on && (r.offset - r.chrome_anchor).abs() > 48.0 {
        r.chrome_on = false;
    }
    if !r.chrome_on {
        r.chrome_anchor = r.offset;
    }

    // Page / zoom pill, in liquid glass, while scrolling or zooming.
    let age = (now - r.pill_at) as f32;
    let pill_a = if age < 1.1 { 1.0 } else { (1.0 - (age - 1.1) / 0.35).max(0.0) };
    if pill_a > 0.0 {
        ctx.request_repaint();
        let text = if now - r.last_zoom_at < 1.1 { format!("{:.0}%", r.pz * 100.0) } else { format!("{} / {}", r.current_page + 1, count) };
        let galley = ui.painter().layout_no_wrap(text, FontId::new(13.5, fam("ui-bold")), Color32::PLACEHOLDER);
        let size = galley.size() + vec2(28.0, 14.0);
        let y = view.bottom() - crate::platform::safe_area(&ctx).bottom as f32 - 90.0;
        let pr = Rect::from_center_size(pos2(view.center().x, y + (1.0 - pill_a) * 6.0), size);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("page-pill")));
        let painter = painter.with_clip_rect(view);
        let tint = lerp_color(Color32::WHITE, Color32::from_gray(18), pal.dark);
        if pill_a > 0.99 {
            crate::glass::liquid(&painter, pr, size.y / 2.0, tint, 0.55, 0.4, 0.8);
            crate::glass::rim(&painter, &pal, pr, size.y / 2.0, 0.8);
        } else {
            painter.rect_filled(pr, CornerRadius::same((size.y / 2.0) as u8), alpha(tint, 0.85 * pill_a));
        }
        painter.galley(pr.center() - galley.size() / 2.0, galley, alpha(pal.text, pill_a));
    }

    // Render requests; while zooming the old texture is stretched instead.
    for p in wanted {
        if r.page_req.contains(&(p, bucket)) {
            continue;
        }
        r.page_req.insert((p, bucket));
        app.pages.request(PageReq {
            book_id: r.book_id.clone(),
            path: r.path.clone(),
            format: r.format,
            page: p,
            width: bucket,
            invert,
        });
    }
    // Big zoomed pages are heavy on a phone: keep fewer of them around.
    let keep = if bucket > 1600 { 3 } else { 8 };
    let cur = r.current_page;
    r.pages.retain(|&k, _| (k as i64 - cur as i64).abs() <= keep);
}

// ───────────────────────────── Chrome (top & bottom bars) ─────────────────────────────

fn chrome(app: &mut App, ctx: &egui::Context) {
    if app.mobile {
        chrome_mobile(app, ctx);
        return;
    }
    let pal = app.pal;
    let now = app.now;
    let screen = ctx.screen_rect();
    let Some(r) = app.reader.as_ref() else { return };
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let near_edge = pointer.map(|p| p.y < 90.0 || p.y > screen.bottom() - 70.0).unwrap_or(false);
    let visible = !app.lib.settings.auto_hide_chrome
        || now - r.last_pointer_move < 2.5
        || near_edge
        || r.drawer.is_some()
        || r.typo_open
        || now - r.opened < 3.0
        || r.offset < 20.0;
    let t = smooth(ctx, Id::new("chrome"), if visible { 1.0 } else { 0.0 }, 0.3);
    if !visible && t > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    } else if visible && app.lib.settings.auto_hide_chrome {
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    let bookmarked = is_bookmarked(app);
    let mut acts: Vec<&str> = vec![];
    let r = app.reader.as_ref().unwrap();
    let paged = r.paged();
    let sections = r.doc.sections();
    let section_idx = if paged { r.current_page } else { r.chapter };
    let chapter_title = r.chapter_title(section_idx);
    let title = r.title.clone();
    let progress = r.progress;
    let frac = r.frac;
    let chars_left = if paged { 0 } else { r.chapters().get(r.chapter).map(|c| (c.chars as f32 * (1.0 - frac)) as usize).unwrap_or(0) };
    let typo_open = r.typo_open;
    let drawer = r.drawer;

    // Top bar
    if t > 0.01 {
        egui::Area::new(Id::new("reader-top"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(0.0, -(1.0 - t) * 12.0))
            .interactable(t > 0.5)
            .show(ctx, |ui| {
                ui.set_opacity(t);
                let bar = Rect::from_min_size(screen.min, vec2(screen.width(), 60.0));
                // fade-out gradient under the bar so text slides beneath it
                let mut mesh = egui::Mesh::default();
                let bottom = Rect::from_min_max(pos2(bar.left(), bar.bottom()), pos2(bar.right(), bar.bottom() + 28.0));
                mesh.colored_vertex(bottom.left_top(), pal.bg);
                mesh.colored_vertex(bottom.right_top(), pal.bg);
                mesh.colored_vertex(bottom.right_bottom(), Color32::TRANSPARENT);
                mesh.colored_vertex(bottom.left_bottom(), Color32::TRANSPARENT);
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().rect_filled(bar, 0.0, pal.bg);
                ui.painter().add(mesh);
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(16.0, 14.0))), |ui| {
                    ui.horizontal(|ui| {
                        if widgets::icon_button(ui, &pal, Icon::Back, "Library (Esc)", false).clicked() {
                            acts.push("back");
                        }
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(util::truncate(&title, 60)).font(FontId::new(13.5, fam("ui-bold"))).color(pal.text));
                            ui.label(RichText::new(util::truncate(&chapter_title, 70)).size(12.0).color(pal.dim));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if widgets::icon_button(ui, &pal, Icon::Fullscreen, "Fullscreen (F)", false).clicked() {
                                acts.push("full");
                            }
                            let dark = pal.dark > 0.5;
                            if widgets::icon_button(ui, &pal, if dark { Icon::Sun } else { Icon::Moon }, "Toggle theme (D)", false).clicked() {
                                acts.push("theme");
                            }
                            if widgets::icon_button(ui, &pal, Icon::Text, "Display settings", typo_open).clicked() {
                                acts.push("typo");
                            }
                            if widgets::icon_button(ui, &pal, if bookmarked { Icon::BookmarkFilled } else { Icon::Bookmark }, "Bookmark (B)", false).clicked() {
                                acts.push("bookmark");
                            }
                            if widgets::icon_button(ui, &pal, Icon::Note, "Notes & highlights (N)", drawer == Some(Drawer::Notes)).clicked() {
                                acts.push("notes");
                            }
                            if widgets::icon_button(ui, &pal, Icon::Search, "Search (Ctrl+F)", drawer == Some(Drawer::Search)).clicked() {
                                acts.push("search");
                            }
                            if widgets::icon_button(ui, &pal, Icon::Toc, "Contents (T)", drawer == Some(Drawer::Contents)).clicked() {
                                acts.push("toc");
                            }
                        });
                    });
                });
            });
    }

    // Bottom bar: progress line is always present; details fade with chrome
    let mut seek: Option<f32> = None;
    let mut prev = false;
    let mut next = false;
    let mut goto_page: Option<usize> = None;
    egui::Area::new(Id::new("reader-bottom"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(0.0, screen.bottom() - 52.0))
        .show(ctx, |ui| {
            let bar = Rect::from_min_size(pos2(0.0, screen.bottom() - 52.0), vec2(screen.width(), 52.0));
            let line = Rect::from_min_size(pos2(0.0, screen.bottom() - 3.0), vec2(screen.width(), 3.0));
            if t > 0.01 {
                // solid bar with a soft fade above it so text slides underneath
                let fade = Rect::from_min_max(pos2(bar.left(), bar.top() - 28.0), pos2(bar.right(), bar.top()));
                let mut mesh = egui::Mesh::default();
                let solid = alpha(pal.bg, t);
                mesh.colored_vertex(fade.left_top(), Color32::TRANSPARENT);
                mesh.colored_vertex(fade.right_top(), Color32::TRANSPARENT);
                mesh.colored_vertex(fade.right_bottom(), solid);
                mesh.colored_vertex(fade.left_bottom(), solid);
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(mesh);
                ui.painter().rect_filled(bar, 0.0, solid);
            }
            let hit =ui.interact(line.expand2(vec2(0.0, 6.0)), Id::new("seek"), Sense::click());
            let pf = smooth(ctx, Id::new("reader-prog"), progress, 0.4);
            let lh = if hit.hovered() { 5.0 } else { 2.0 + t };
            let lr = Rect::from_min_max(pos2(line.left(), screen.bottom() - lh), line.right_bottom());
            ui.painter().rect_filled(lr, 0.0, alpha(pal.border, 0.6 + 0.4 * t));
            ui.painter().rect_filled(Rect::from_min_size(lr.min, vec2(lr.width() * pf, lh)), 0.0, alpha(pal.text, 0.5 + 0.5 * t));
            if hit.hovered() {
                if let Some(p) = hit.hover_pos() {
                    let f = (p.x / screen.width()).clamp(0.0, 1.0);
                    ui.painter().text(pos2(p.x, lr.top() - 12.0), Align2::CENTER_BOTTOM, format!("{:.0}%", f * 100.0), FontId::proportional(12.0), pal.text);
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            if hit.clicked() {
                if let Some(p) = hit.interact_pointer_pos() {
                    seek = Some((p.x / screen.width()).clamp(0.0, 1.0));
                }
            }
            if t > 0.01 {
                ui.set_opacity(t);
                let inner = Rect::from_min_max(bar.min + vec2(20.0, 8.0), bar.max - vec2(20.0, 10.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    ui.horizontal_centered(|ui| {
                        if widgets::icon_button_sized(ui, &pal, Icon::ChevronLeft, if paged { "Previous page" } else { "Previous chapter (←)" }, false, 28.0).clicked() {
                            prev = true;
                        }
                        if paged {
                            ui.label(RichText::new("Page").size(12.5).color(pal.dim));
                            let id = Id::new("goto-page");
                            let focused = ui.memory(|m| m.has_focus(id));
                            let r = app.reader.as_mut().unwrap();
                            if !focused {
                                r.goto = (section_idx + 1).to_string();
                            }
                            let resp = ui.add(egui::TextEdit::singleline(&mut r.goto).id(id).desired_width(42.0).horizontal_align(Align::Center));
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                if let Ok(n) = r.goto.trim().parse::<usize>() {
                                    goto_page = Some(n.clamp(1, sections) - 1);
                                }
                            }
                            ui.label(RichText::new(format!("of {sections}")).size(12.5).color(pal.dim));
                        } else {
                            ui.label(RichText::new(format!("Chapter {} of {}", section_idx + 1, sections)).size(12.5).color(pal.dim));
                        }
                        if widgets::icon_button_sized(ui, &pal, Icon::ChevronRight, if paged { "Next page" } else { "Next chapter (→)" }, false, 28.0).clicked() {
                            next = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mins = (chars_left as f32 / 5.5 / 230.0).ceil() as u32;
                            let left = if paged {
                                String::new()
                            } else if mins <= 1 {
                                " · under a minute left in chapter".into()
                            } else {
                                format!(" · {mins} min left in chapter")
                            };
                            ui.label(RichText::new(format!("{:.0}%{}", progress * 100.0, left)).size(12.5).color(pal.dim));
                        });
                    });
                });
            }
        });

    let r = app.reader.as_mut().unwrap();
    if prev {
        r.prev_section(now);
    }
    if next {
        r.next_section(now);
    }
    if let Some(p) = goto_page {
        r.page_jump = Some((p, true));
    }
    if let Some(f) = seek {
        seek_to(r, f, now);
    }
    for a in acts {
        let r = app.reader.as_mut().unwrap();
        match a {
            "back" => {
                app.close_reader();
                return;
            }
            "full" => app.toggle_fullscreen(ctx),
            "theme" => app.toggle_theme(),
            "typo" => r.typo_open = !r.typo_open,
            "bookmark" => toggle_bookmark(app),
            d @ ("notes" | "search" | "toc") => {
                let want = match d {
                    "notes" => Drawer::Notes,
                    "search" => Drawer::Search,
                    _ => Drawer::Contents,
                };
                if r.drawer == Some(want) {
                    r.drawer = None;
                } else {
                    r.drawer = Some(want);
                    r.drawer_last = want;
                    r.drawer_t0 = now;
                }
            }
            _ => {}
        }
    }
}

/// Phone toolbars: tap the middle of the page to show / hide them. While hidden
/// the status bar is hidden too, for an immersive page.
fn chrome_mobile(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let now = app.now;
    let screen = ctx.screen_rect();
    let safe = crate::platform::safe_area(ctx);
    let bookmarked = is_bookmarked(app);
    let flip_mode = app.lib.settings.page_flip;
    let Some(r) = app.reader.as_ref() else { return };
    let visible = r.chrome_on || r.drawer.is_some() || r.typo_open || r.action.is_some() || now - r.opened < 2.5 || (r.offset < 20.0 && !flip_mode);
    let t = smooth(ctx, Id::new("chrome"), if visible { 1.0 } else { 0.0 }, 0.3);
    if now - r.opened < 2.6 {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    crate::platform::set_immersive(!visible);
    let paged = r.paged();
    let sections = r.doc.sections();
    let section_idx = if paged { r.current_page } else { r.chapter };
    let chapter_title = r.chapter_title(section_idx);
    let title = r.title.clone();
    let progress = r.progress;
    let typo_open = r.typo_open;
    let drawer = r.drawer;
    let safe_top = r.safe_top;
    let top_h = safe_top + 56.0;
    let mut acts: Vec<&str> = vec![];

    if t > 0.01 {
        egui::Area::new(Id::new("reader-top"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(0.0, -(1.0 - t) * top_h))
            .interactable(t > 0.5)
            .show(ctx, |ui| {
                let bar = Rect::from_min_size(screen.min, vec2(screen.width(), top_h));
                ui.painter().rect_filled(bar, 0.0, pal.bg);
                ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0_f32, alpha(pal.border, t)));
                let row = Rect::from_min_max(pos2(bar.left() + 6.0, bar.top() + safe_top + 6.0), pos2(bar.right() - 6.0, bar.bottom() - 6.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if widgets::icon_button_sized(ui, &pal, Icon::Back, "Library", false, 44.0).clicked() {
                            acts.push("back");
                        }
                        let icons_w = 4.0 * 44.0;
                        let tw = (ui.available_width() - icons_w - 4.0).max(40.0);
                        ui.allocate_ui_with_layout(vec2(tw, 44.0), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add_space(3.0);
                            let max_c = (tw / 7.6) as usize;
                            ui.label(RichText::new(util::truncate(&title, max_c)).font(FontId::new(14.0, fam("ui-bold"))).color(pal.text));
                            ui.label(RichText::new(util::truncate(&chapter_title, max_c + 4)).size(12.0).color(pal.dim));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if widgets::icon_button_sized(ui, &pal, Icon::Text, "Display", typo_open, 44.0).clicked() {
                                acts.push("typo");
                            }
                            if widgets::icon_button_sized(ui, &pal, if bookmarked { Icon::BookmarkFilled } else { Icon::Bookmark }, "Bookmark", false, 44.0).clicked() {
                                acts.push("bookmark");
                            }
                            if widgets::icon_button_sized(ui, &pal, Icon::Search, "Search", drawer == Some(Drawer::Search), 44.0).clicked() {
                                acts.push("search");
                            }
                            if widgets::icon_button_sized(ui, &pal, Icon::Toc, "Contents", drawer == Some(Drawer::Contents), 44.0).clicked() {
                                acts.push("toc");
                            }
                        });
                    });
                });
            });
    }

    // Bottom: a thin progress line always; the full bar (scrubber + chapter nav) with the chrome.
    let bar_h = 64.0 + safe.bottom as f32;
    let mut seek: Option<f32> = None;
    let mut prev = false;
    let mut next = false;
    egui::Area::new(Id::new("reader-bottom"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(0.0, screen.bottom() - bar_h))
        .interactable(t > 0.5)
        .show(ctx, |ui| {
            let slide = (1.0 - t) * bar_h;
            let bar = Rect::from_min_size(pos2(0.0, screen.bottom() - bar_h + slide), vec2(screen.width(), bar_h));
            let pf = smooth(ctx, Id::new("reader-prog"), progress, 0.4);
            if t < 0.99 {
                // resting progress hairline at the very bottom
                let a = 1.0 - t;
                let lr = Rect::from_min_size(pos2(0.0, screen.bottom() - 2.0), vec2(screen.width(), 2.0));
                ui.painter().rect_filled(lr, 0.0, alpha(pal.border, a));
                ui.painter().rect_filled(Rect::from_min_size(lr.min, vec2(lr.width() * pf, 2.0)), 0.0, alpha(pal.dim, a));
            }
            if t <= 0.01 {
                return;
            }
            ui.painter().rect_filled(bar, 0.0, pal.bg);
            ui.painter().line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, alpha(pal.border, t)));
            // Scrubber
            let track = Rect::from_min_max(pos2(bar.left() + 64.0, bar.top() + 30.0), pos2(bar.right() - 64.0, bar.top() + 34.0));
            let hit = ui.interact(track.expand2(vec2(10.0, 18.0)), Id::new("m-seek"), Sense::click_and_drag());
            let scrub = hit.interact_pointer_pos().filter(|_| hit.dragged() || hit.is_pointer_button_down_on()).map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0));
            let shown = scrub.unwrap_or(pf);
            let k = smooth(ctx, Id::new("m-seek-active"), if scrub.is_some() { 1.0 } else { 0.0 }, 0.15);
            let th = 3.0 + k * 2.0;
            let tr = Rect::from_center_size(track.center(), vec2(track.width(), th));
            ui.painter().rect_filled(tr, CornerRadius::same(3), pal.border);
            ui.painter().rect_filled(Rect::from_min_size(tr.min, vec2(tr.width() * shown, th)), CornerRadius::same(3), pal.text);
            let knob = pos2(tr.left() + tr.width() * shown, tr.center().y);
            ui.painter().circle_filled(knob, 6.0 + k * 3.0, pal.text);
            if let Some(f) = scrub {
                ui.painter().text(knob - vec2(0.0, 18.0), Align2::CENTER_BOTTOM, format!("{:.0}%", f * 100.0), FontId::new(12.5, fam("ui-bold")), pal.text);
            }
            if hit.drag_stopped() || hit.clicked() {
                seek = scrub.or_else(|| hit.interact_pointer_pos().map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0)));
            }
            let cy = tr.center().y;
            let lb = Rect::from_center_size(pos2(bar.left() + 32.0, cy), vec2(44.0, 44.0));
            let rb = Rect::from_center_size(pos2(bar.right() - 32.0, cy), vec2(44.0, 44.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(lb), |ui| {
                if widgets::icon_button_sized(ui, &pal, Icon::ChevronLeft, "Previous", false, 44.0).clicked() {
                    prev = true;
                }
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(rb), |ui| {
                if widgets::icon_button_sized(ui, &pal, Icon::ChevronRight, "Next", false, 44.0).clicked() {
                    next = true;
                }
            });
            let label = if paged { format!("Page {} of {}", section_idx + 1, sections) } else { format!("Chapter {} of {}", section_idx + 1, sections) };
            ui.painter().text(pos2(track.left(), bar.top() + 12.0), Align2::LEFT_CENTER, label, FontId::proportional(12.0), pal.dim);
            ui.painter().text(pos2(track.right(), bar.top() + 12.0), Align2::RIGHT_CENTER, format!("{:.0}%", progress * 100.0), FontId::proportional(12.0), pal.dim);
        });

    let r = app.reader.as_mut().unwrap();
    if prev {
        r.prev_section(now);
    }
    if next {
        r.next_section(now);
    }
    if let Some(f) = seek {
        seek_to(r, f, now);
    }
    for a in acts {
        let r = app.reader.as_mut().unwrap();
        match a {
            "back" => {
                app.close_reader();
                return;
            }
            "typo" => r.typo_open = !r.typo_open,
            "bookmark" => toggle_bookmark(app),
            d => {
                let want = if d == "search" { Drawer::Search } else { Drawer::Contents };
                if r.drawer == Some(want) {
                    r.drawer = None;
                } else {
                    r.drawer = Some(want);
                    r.drawer_last = want;
                    r.drawer_t0 = now;
                }
            }
        }
    }
}

/// Jump to a fraction (0..1) of the whole book.
fn seek_to(r: &mut ReaderState, f: f32, now: f64) {
    if r.paged() {
        let count = r.doc.sections();
        r.page_jump = Some((((count as f32 - 1.0) * f).round() as usize, true));
    } else {
        let target = (f * r.total_chars as f32) as usize;
        let ch = r.chars_before.iter().rposition(|&c| c <= target).unwrap_or(0);
        let within = (target - r.chars_before[ch]) as f32 / r.chapters()[ch].chars.max(1) as f32;
        let blocks = r.chapters()[ch].blocks.len();
        let block = ((blocks as f32 * within) as usize).min(blocks.saturating_sub(1));
        r.go_to(Position { chapter: ch, block }, false, now);
        if block > 0 {
            r.pending_jump = Some(block);
        }
    }
}

// ───────────────────────────── Drawer (contents, bookmarks, notes, search) ─────────────────────────────

fn drawer(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let now = app.now;
    let Some(r) = app.reader.as_ref() else { return };
    let open = r.drawer.is_some();
    let t = smooth(ctx, Id::new("drawer"), if open { 1.0 } else { 0.0 }, 0.32);
    if t < 0.005 {
        return;
    }
    let tab = r.drawer.unwrap_or(r.drawer_last);
    let screen = ctx.screen_rect();
    let mobile = app.mobile;
    let safe = crate::platform::safe_area(ctx);
    let w = if mobile { (screen.width() - 44.0).min(420.0) } else { 380.0f32.min(screen.width() - 40.0) };
    let mut close = false;
    let mut jump: Option<(Position, bool)> = None;
    let mut new_tab: Option<Drawer> = None;
    let mut delete_bm: Option<u64> = None;
    let mut delete_hl: Option<u64> = None;
    let mut edit_hl: Option<Position> = None;
    let mut export = false;
    let mut add_bm = false;

    egui::Area::new(Id::new("drawer-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(0.0, 0.0))
        .show(ctx, |ui| {
            let bg = ui.allocate_rect(screen, Sense::click());
            if bg.clicked() {
                close = true;
            }
            ui.painter().rect_filled(screen, 0.0, alpha(Color32::from_black_alpha(90), t));
            let x = -w * (1.0 - t);
            let panel = Rect::from_min_size(pos2(x, 0.0), vec2(w, screen.height()));
            widgets::shadow(ui, &pal, panel, t, 0);
            ui.painter().rect_filled(panel, 0.0, pal.surface);
            ui.painter().line_segment([panel.right_top(), panel.right_bottom()], Stroke::new(1.0_f32, pal.border));
            ui.interact(panel, Id::new("drawer-panel"), Sense::click());
            let inner = if mobile {
                Rect::from_min_max(panel.min + vec2(18.0, safe.top as f32 + 14.0), panel.max - vec2(18.0, safe.bottom as f32 + 10.0))
            } else {
                panel.shrink2(vec2(20.0, 18.0))
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                let r = app.reader.as_mut().unwrap();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(util::truncate(&r.title, 34)).font(FontId::new(18.0, fam("serif"))).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(ui, &pal, Icon::Close, "Close", false, 28.0).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);
                let tabs = [Drawer::Contents, Drawer::Bookmarks, Drawer::Notes, Drawer::Search];
                let mut idx = tabs.iter().position(|d| *d == tab).unwrap_or(0);
                if widgets::segmented(ui, &pal, Id::new("drawer-tabs"), &mut idx, if mobile { &["Contents", "Marks", "Notes", "Search"] } else { &["Contents", "Bookmarks", "Notes", "Search"] }, inner.width()) {
                    new_tab = Some(tabs[idx]);
                }
                ui.add_space(12.0);
                let book = app.lib.books.iter().find(|b| b.id == r.book_id).cloned().unwrap_or_default();
                let cur_pos = r.position();
                let just_opened = now - r.drawer_t0 < 0.05;
                match tab {
                    Drawer::Contents => {
                        let toc = &r.doc.toc;
                        let current = toc
                            .iter()
                            .rposition(|e| (e.chapter, e.block) <= (cur_pos.chapter, cur_pos.block))
                            .unwrap_or(0);
                        let row_h = 36.0;
                        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("toc");
                        if just_opened {
                            sa = sa.vertical_scroll_offset((current as f32 * row_h - 160.0).max(0.0));
                        }
                        sa.show_rows(ui, row_h, toc.len(), |ui, range| {
                            for i in range {
                                let e = &toc[i];
                                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                                let h = widgets::hover_t(ui, resp.id, resp.hovered());
                                let is_cur = i == current;
                                ui.painter().rect_filled(rect, CornerRadius::same(8), alpha(pal.hover, h.max(if is_cur { 1.0 } else { 0.0 })));
                                let indent = 12.0 + e.level as f32 * 16.0;
                                if is_cur {
                                    ui.painter().circle_filled(pos2(rect.left() + indent - 4.0, rect.center().y), 2.5, pal.text);
                                }
                                let font = if e.level == 0 { FontId::proportional(14.0) } else { FontId::proportional(13.0) };
                                let col = if is_cur { pal.text } else if e.level == 0 { lerp_color(pal.text, pal.dim, 0.2) } else { pal.dim };
                                ui.painter().text(pos2(rect.left() + indent + 6.0, rect.center().y), Align2::LEFT_CENTER, util::truncate(&e.title, 44 - e.level as usize * 3), font, col);
                                if resp.clicked() {
                                    jump = Some((Position { chapter: e.chapter, block: e.block }, false));
                                }
                            }
                        });
                    }
                    Drawer::Bookmarks => {
                        if widgets::ghost_button(ui, &pal, Some(Icon::Plus), "Bookmark this place").clicked() {
                            add_bm = true;
                        }
                        ui.add_space(10.0);
                        if book.bookmarks.is_empty() {
                            empty_hint(ui, &pal, "No bookmarks yet", if mobile { "Tap the bookmark icon while reading." } else { "Press B while reading to drop one." });
                        }
                        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("bms").show(ui, |ui| {
                            for bm in &book.bookmarks {
                                let snippet = util::truncate(&r.block_text(bm.pos), 110);
                                let act = list_item(ui, &pal, Id::new(("bm", bm.id)), &bm.label, &snippet, &util::fmt_relative(bm.created), false);
                                match act {
                                    ListAct::Open => jump = Some((bm.pos, true)),
                                    ListAct::Delete => delete_bm = Some(bm.id),
                                    _ => {}
                                }
                            }
                        });
                    }
                    Drawer::Notes => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{} highlights", book.highlights.len())).size(12.5).color(pal.dim));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !book.highlights.is_empty() && widgets::text_button(ui, &pal, "Export as Markdown", 12.5, pal.dim).clicked() {
                                    export = true;
                                }
                            });
                        });
                        ui.add_space(8.0);
                        if book.highlights.is_empty() {
                            empty_hint(ui, &pal, "No highlights yet", if r.paged() { "Highlights are available in text books and PDF text mode." } else if mobile { "Press and hold a paragraph to highlight it or add a note." } else { "Right-click any paragraph to highlight it or add a note." });
                        }
                        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("hls").show(ui, |ui| {
                            for h in &book.highlights {
                                let title = r.chapter_title(h.pos.chapter);
                                let quote = format!("“{}”", util::truncate(&h.text, 180));
                                let act = list_item(ui, &pal, Id::new(("hl", h.id)), &title, &quote, &h.note, true);
                                match act {
                                    ListAct::Open => jump = Some((h.pos, true)),
                                    ListAct::Delete => delete_hl = Some(h.id),
                                    ListAct::Edit => edit_hl = Some(h.pos),
                                    ListAct::None => {}
                                }
                            }
                        });
                    }
                    Drawer::Search => {
                        let id = Id::new("book-search");
                        let resp = widgets::search_field(ui, &pal, &mut r.search, "Search in this book", inner.width(), id);
                        if just_opened || (now - r.drawer_t0 < 0.4 && !resp.has_focus()) {
                            resp.request_focus();
                        }
                        if r.paged() && r.pdf_text.is_none() && !r.pdf_text_requested && r.format == Format::Pdf {
                            r.pdf_text_requested = true;
                            if let Some(b) = app.lib.book(&r.book_id) {
                                worker::spawn_pdf_text(b, app.tx.clone(), ctx.clone());
                            }
                        }
                        if r.search != r.last_query {
                            r.run_search();
                        }
                        ui.add_space(8.0);
                        if r.paged() && r.format == Format::Cbz {
                            empty_hint(ui, &pal, "No text to search", "Comic pages are images.");
                        } else if r.paged() && r.pdf_text.is_none() {
                            ui.horizontal(|ui| {
                                let (rr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                widgets::spinner(ui, rr.center(), 7.0, pal.dim);
                                ui.label(RichText::new("Indexing text…").color(pal.dim));
                            });
                        } else if r.search.trim().chars().count() >= 2 {
                            ui.label(RichText::new(format!("{}{} results", r.results.len(), if r.results.len() >= 500 { "+" } else { "" })).size(12.5).color(pal.dim));
                        }
                        ui.add_space(6.0);
                        let row_h = 70.0;
                        let n = r.results.len();
                        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("search-res").show_rows(ui, row_h, n, |ui, range| {
                            for i in range {
                                let hit = &r.results[i];
                                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h - 4.0), Sense::click());
                                let h = widgets::hover_t(ui, resp.id, resp.hovered());
                                ui.painter().rect_filled(rect, CornerRadius::same(8), alpha(pal.hover, h));
                                ui.painter().text(rect.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP, util::truncate(&r.chapter_title(hit.chapter), 48), FontId::proportional(11.5), pal.faint);
                                let mut job = LayoutJob::default();
                                job.wrap.max_width = rect.width() - 20.0;
                                job.wrap.max_rows = 2;
                                let chars: Vec<char> = hit.snippet.chars().collect();
                                let a: String = chars[..hit.match_start.min(chars.len())].iter().collect();
                                let m: String = chars[hit.match_start.min(chars.len())..(hit.match_start + hit.match_len).min(chars.len())].iter().collect();
                                let z: String = chars[(hit.match_start + hit.match_len).min(chars.len())..].iter().collect();
                                let f = |c: Color32, bold: bool| TextFormat {
                                    font_id: FontId::new(13.0, if bold { fam("ui-bold") } else { egui::FontFamily::Proportional }),
                                    color: c,
                                    background: if bold { pal.highlight } else { Color32::TRANSPARENT },
                                    ..Default::default()
                                };
                                job.append(&a, 0.0, f(pal.dim, false));
                                job.append(&m, 0.0, f(pal.text, true));
                                job.append(&z, 0.0, f(pal.dim, false));
                                let g = ui.fonts(|fo| fo.layout_job(job));
                                ui.painter().galley(rect.left_top() + vec2(10.0, 26.0), g, pal.text);
                                if resp.clicked() {
                                    jump = Some((Position { chapter: hit.chapter, block: hit.block }, true));
                                }
                            }
                        });
                    }
                }
            });
        });

    let r = app.reader.as_mut().unwrap();
    if let Some(t) = new_tab {
        r.drawer = Some(t);
        r.drawer_last = t;
        r.drawer_t0 = now;
    }
    if let Some((pos, flash)) = jump {
        r.go_to(pos, flash, now);
        r.drawer = None;
    }
    if close {
        r.drawer = None;
    }
    let id = r.book_id.clone();
    if let Some(pos) = edit_hl {
        let text = r.block_text(pos);
        let note = app.lib.book(&id).and_then(|b| b.highlights.iter().find(|h| h.pos == pos)).map(|h| h.note.clone()).unwrap_or_default();
        r.note_edit = Some((pos, text, note, now));
    }
    if let Some(bid) = delete_bm {
        if let Some(b) = app.lib.book_mut(&id) {
            b.bookmarks.retain(|x| x.id != bid);
        }
        app.dirty = true;
    }
    if let Some(hid) = delete_hl {
        if let Some(b) = app.lib.book_mut(&id) {
            b.highlights.retain(|x| x.id != hid);
        }
        app.dirty = true;
    }
    if add_bm && !is_bookmarked(app) {
        toggle_bookmark(app);
    }
    if export {
        export_notes(app, ctx);
    }
}

#[derive(PartialEq)]
enum ListAct {
    None,
    Open,
    Delete,
    Edit,
}

fn list_item(ui: &mut Ui, pal: &Palette, id: Id, title: &str, body: &str, foot: &str, editable: bool) -> ListAct {
    let mut act = ListAct::None;
    let w = ui.available_width();
    let top = ui.cursor().min;
    let inner_w = w - 56.0;
    let body_g = ui.painter().layout(body.to_string(), FontId::new(14.0, fam("serif")), pal.text, inner_w);
    let foot_g = if foot.is_empty() { None } else { Some(ui.painter().layout(foot.to_string(), FontId::proportional(12.5), pal.dim, inner_w)) };
    let h = 30.0 + body_g.size().y + foot_g.as_ref().map(|g| g.size().y + 6.0).unwrap_or(0.0) + 12.0;
    let rect = Rect::from_min_size(top, vec2(w, h));
    let resp = ui.interact(rect, id, Sense::click());
    let t = widgets::hover_t(ui, id, resp.hovered());
    ui.painter().rect_filled(rect, CornerRadius::same(10), alpha(pal.hover, t));
    ui.painter().text(rect.left_top() + vec2(12.0, 10.0), Align2::LEFT_TOP, util::truncate(title, 50), FontId::proportional(11.5), pal.faint);
    ui.painter().galley(rect.left_top() + vec2(12.0, 28.0), body_g.clone(), pal.text);
    if let Some(g) = foot_g {
        ui.painter().galley(rect.left_top() + vec2(12.0, 34.0 + body_g.size().y), g, pal.dim);
    }
    ui.allocate_rect(rect, Sense::hover());
    // hover actions (always visible on touch screens, which have no hover)
    let t = if crate::platform::mobile() { 1.0 } else { t };
    if t > 0.02 {
        let dr = Rect::from_center_size(pos2(rect.right() - 20.0, rect.top() + 18.0), vec2(22.0, 22.0));
        let d = ui.interact(dr, id.with("del"), Sense::click());
        icons::paint(ui.painter(), dr.shrink(4.0), Icon::Trash, alpha(if d.hovered() { pal.text } else { pal.dim }, t));
        if d.clicked() {
            act = ListAct::Delete;
        }
        if editable {
            let er = dr.translate(vec2(-26.0, 0.0));
            let e = ui.interact(er, id.with("edit"), Sense::click());
            icons::paint(ui.painter(), er.shrink(4.0), Icon::Edit, alpha(if e.hovered() { pal.text } else { pal.dim }, t));
            if e.clicked() {
                act = ListAct::Edit;
            }
        }
    }
    if act == ListAct::None && resp.clicked() {
        act = ListAct::Open;
    }
    ui.add_space(4.0);
    act
}

fn empty_hint(ui: &mut Ui, pal: &Palette, title: &str, sub: &str) {
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).font(FontId::new(17.0, fam("serif"))).color(pal.text));
        ui.label(RichText::new(sub).size(12.5).color(pal.dim));
    });
}

fn export_notes(app: &mut App, ctx: &egui::Context) {
    let Some(r) = app.reader.as_ref() else { return };
    let Some(b) = app.lib.book(&r.book_id) else { return };
    let mut md = format!("# {}\n\n*{}*\n\n", b.title, b.display_author());
    let mut last_ch = usize::MAX;
    for h in &b.highlights {
        if h.pos.chapter != last_ch {
            md.push_str(&format!("## {}\n\n", r.chapter_title(h.pos.chapter)));
            last_ch = h.pos.chapter;
        }
        md.push_str(&format!("> {}\n\n", h.text.replace('\n', "\n> ")));
        if !h.note.is_empty() {
            md.push_str(&format!("{}\n\n", h.note));
        }
    }
    let name = format!("{} — notes.md", b.title.replace('/', "-"));
    app.pick(ctx, crate::worker::Pick::ExportNotes { name, content: md });
}

// ───────────────────────────── Display settings popover ─────────────────────────────

fn typography(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let Some(r) = app.reader.as_ref() else { return };
    let open = r.typo_open;
    let t = smooth(ctx, Id::new("typo"), if open { 1.0 } else { 0.0 }, 0.25);
    if t < 0.005 && !app.mobile {
        return;
    }
    let paged = r.paged();
    let is_pdf = r.format == Format::Pdf;
    let screen = ctx.screen_rect();
    let w = 320.0;
    let mut reload = false;
    let mut close = false;
    let fonts = app.fonts.clone();
    let mobile = app.mobile;
    let inner_w = if mobile { screen.width() - 40.0 } else { w - 36.0 };
    let mut body = |ui: &mut Ui| {
            let s = &mut app.lib.settings;
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Display").font(FontId::new(16.0, fam("ui-bold"))));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button_sized(ui, &pal, Icon::Close, "", false, 24.0).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            let mut th = match s.theme {
                ThemePref::Light => 0,
                ThemePref::Dark => 1,
                ThemePref::System => 2,
            };
            if widgets::segmented(ui, &pal, Id::new("typo-theme"), &mut th, &["Light", "Dark", "Auto"], inner_w) {
                s.theme = [ThemePref::Light, ThemePref::Dark, ThemePref::System][th];
                changed = true;
            }
            ui.add_space(10.0);
            if mobile {
                ui.label(RichText::new("Page turning").size(12.5).color(pal.dim));
                let mut m = if s.page_flip { 1 } else { 0 };
                if widgets::segmented(ui, &pal, Id::new("typo-flip"), &mut m, &["Scroll", "Flip"], inner_w) {
                    s.page_flip = m == 1;
                    changed = true;
                }
                ui.add_space(10.0);
            }
            if paged {
                ui.label(RichText::new("Zoom").size(12.5).color(pal.dim));
                ui.horizontal(|ui| {
                    if widgets::icon_button_sized(ui, &pal, Icon::Minus, "Zoom out", false, 28.0).clicked() {
                        s.page_zoom = (s.page_zoom - 0.1).max(0.4);
                        changed = true;
                    }
                    ui.label(RichText::new(format!("{:.0}%", s.page_zoom * 100.0)).size(13.0));
                    if widgets::icon_button_sized(ui, &pal, Icon::Plus, "Zoom in", false, 28.0).clicked() {
                        s.page_zoom = (s.page_zoom + 0.1).min(3.0);
                        changed = true;
                    }
                    if widgets::text_button(ui, &pal, "Fit width", 12.5, pal.dim).clicked() {
                        s.page_zoom = 1.0;
                        changed = true;
                    }
                });
                if is_pdf {
                    ui.add_space(8.0);
                    widgets::setting_row(ui, &pal, "Invert pages in dark mode", "", |ui| {
                        if widgets::switch(ui, &pal, &mut s.invert_pages_dark).changed() {
                            changed = true;
                        }
                    });
                }
            } else {
                let mut f = if s.reader_font == ReaderFont::Serif { 0 } else { 1 };
                let labels = [format!("Serif · {}", util::truncate(&fonts.serif, 12)), format!("Sans · {}", util::truncate(&fonts.sans, 12))];
                if widgets::segmented(ui, &pal, Id::new("typo-font"), &mut f, &[labels[0].as_str(), labels[1].as_str()], inner_w) {
                    s.reader_font = if f == 0 { ReaderFont::Serif } else { ReaderFont::Sans };
                    changed = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Size").size(12.5).color(pal.dim));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(ui, &pal, Icon::Plus, "Larger (Ctrl +)", false, 28.0).clicked() {
                            s.font_size = (s.font_size + 1.0).min(36.0);
                            changed = true;
                        }
                        ui.label(RichText::new(format!("{:.0}", s.font_size)).size(13.0));
                        if widgets::icon_button_sized(ui, &pal, Icon::Minus, "Smaller (Ctrl −)", false, 28.0).clicked() {
                            s.font_size = (s.font_size - 1.0).max(12.0);
                            changed = true;
                        }
                    });
                });
                let mut slider = |ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64| {
                    ui.label(RichText::new(label).size(12.5).color(pal.dim));
                    ui.spacing_mut().slider_width = inner_w - 50.0;
                    if ui.add(egui::Slider::new(v, range).step_by(step).show_value(true)).changed() {
                        changed = true;
                    }
                    ui.add_space(4.0);
                };
                slider(ui, "Line spacing", &mut s.line_spacing, 1.1..=2.4, 0.05);
                slider(ui, "Paragraph spacing", &mut s.paragraph_spacing, 0.0..=2.0, 0.1);
                if !mobile {
                    slider(ui, "Column width", &mut s.column_width, 420.0..=1100.0, 10.0);
                }
                widgets::setting_row(ui, &pal, "Justify text", "", |ui| {
                    if widgets::switch(ui, &pal, &mut s.justify).changed() {
                        changed = true;
                    }
                });
                ui.add_space(4.0);
                widgets::setting_row(ui, &pal, "Indent paragraphs", "", |ui| {
                    if widgets::switch(ui, &pal, &mut s.indent).changed() {
                        changed = true;
                    }
                });
            }
            if !mobile {
                ui.add_space(4.0);
                widgets::setting_row(ui, &pal, "Auto-hide toolbars", "", |ui| {
                    if widgets::switch(ui, &pal, &mut s.auto_hide_chrome).changed() {
                        changed = true;
                    }
                });
            }
            if is_pdf {
                ui.add_space(10.0);
                ui.label(RichText::new("PDF layout").size(12.5).color(pal.dim));
                let mut m = if paged { 0 } else { 1 };
                if widgets::segmented(ui, &pal, Id::new("pdf-mode"), &mut m, &["Original pages", "Reflowed text"], inner_w) {
                    reload = true;
                }
            }
            if changed {
                app.dirty = true;
            }
    };
    if mobile {
        if crate::ui::sheet(ctx, "typo", &pal, open, |ui| body(ui)) {
            close = true;
        }
    } else {
    egui::Area::new(Id::new("typo-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(screen.right() - w - 16.0, 60.0 - (1.0 - t) * 8.0))
        .show(ctx, |ui| {
            ui.set_opacity(t);
            egui::Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(14)
                .shadow(egui::epaint::Shadow { offset: [0, 10], blur: 30, spread: 0, color: pal.shadow })
                .inner_margin(egui::Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(w - 36.0);
                    body(ui);
                });
        });
    }
    if close {
        if let Some(r) = app.reader.as_mut() {
            r.typo_open = false;
        }
    }
    if reload {
        let id = app.reader.as_ref().map(|r| r.book_id.clone()).unwrap_or_default();
        let paged_now = app.reader.as_ref().map(|r| r.paged()).unwrap_or(false);
        if let Some(r) = app.reader.as_ref() {
            r.save_position(&mut app.lib);
        }
        if let Some(b) = app.lib.book_mut(&id) {
            b.pdf_reflow = paged_now;
        }
        app.reload_book(ctx);
    }
}

// ───────────────────────────── Note editor ─────────────────────────────

fn note_dialog(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let now = app.now;
    let Some(r) = app.reader.as_mut() else { return };
    let Some((pos, text, mut note, opened)) = r.note_edit.take() else { return };
    let mut save = false;
    let mut cancel = false;
    let dismissed = crate::ui::modal(ctx, "note", &pal, opened, now, 520.0, |ui| {
        ui.label(RichText::new("Note").font(FontId::new(20.0, fam("serif"))).color(pal.text));
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(vec2(2.0, 0.0), Sense::hover());
        let _ = rect;
        ui.horizontal(|ui| {
            let (bar, _) = ui.allocate_exact_size(vec2(2.0, 54.0), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, pal.border_strong);
            ui.add_space(8.0);
            ui.label(RichText::new(util::truncate(&text, 260)).font(FontId::new(14.0, fam("serif"))).color(pal.dim));
        });
        ui.add_space(12.0);
        let id = Id::new("note-text");
        let resp = ui.add(egui::TextEdit::multiline(&mut note).id(id).hint_text("Write your thoughts…").desired_rows(5).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
        if now - opened < 0.1 {
            resp.request_focus();
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)) {
            save = true;
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if !crate::platform::mobile() {
                ui.label(RichText::new("Ctrl+Enter to save").size(12.0).color(pal.faint));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, &pal, "Save note").clicked() {
                    save = true;
                }
                if widgets::ghost_button(ui, &pal, None, "Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    });
    let id = r.book_id.clone();
    if save {
        let nid = app.lib.new_id();
        if let Some(b) = app.lib.book_mut(&id) {
            if let Some(h) = b.highlights.iter_mut().find(|h| h.pos == pos) {
                h.note = note.trim().to_string();
            } else {
                b.highlights.push(Highlight { id: nid, pos, text, note: note.trim().to_string(), created: util::now_ts() });
                b.highlights.sort_by_key(|h| (h.pos.chapter, h.pos.block));
            }
        }
        app.dirty = true;
        app.toast("Note saved");
    } else if !(cancel || dismissed) {
        if let Some(r) = app.reader.as_mut() {
            r.note_edit = Some((pos, text, note, opened));
        }
    }
}
