//! Background jobs: importing, loading documents, rendering pages, decoding images.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage};

use crate::covers::{save_cover, to_color_image, to_gray};
use crate::formats::{self, Document};
use crate::model::{Book, Format, Status};
use crate::util;

pub enum Msg {
    Imported(Box<Book>),
    ImportProgress(usize, usize),
    ImportDone { added: usize, open: Option<PathBuf> },
    DocLoaded { book_id: String, result: Result<Document, String> },
    Page { book_id: String, page: usize, width: u32, image: ColorImage },
    Image { book_id: String, key: String, image: ColorImage },
    PdfText { book_id: String, pages: Vec<String> },
    Picked(Pick, Vec<PathBuf>),
}

/// File dialogs run on their own thread: a modal portal dialog on the UI thread
/// would stop the app from answering the compositor's pings ("not responding").
pub enum Pick {
    Books,
    BookFolder,
    Cover(String),
    LibraryFolder,
    ExportNotes { name: String, content: String },
}

#[cfg(target_os = "android")]
pub fn spawn_pick(kind: Pick, tx: Sender<Msg>, ctx: egui::Context) {
    // Android uses the in-app file browser; there are no system dialogs to run.
    let _ = tx.send(Msg::Picked(kind, vec![]));
    ctx.request_repaint();
}

#[cfg(not(target_os = "android"))]
pub fn spawn_pick(kind: Pick, tx: Sender<Msg>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let paths: Vec<PathBuf> = match &kind {
            Pick::Books => rfd::FileDialog::new()
                .set_title("Add books")
                .add_filter("E-books", Format::ALL_EXT)
                .pick_files()
                .unwrap_or_default(),
            Pick::BookFolder => rfd::FileDialog::new().set_title("Add a folder of books").pick_folder().into_iter().collect(),
            Pick::Cover(_) => rfd::FileDialog::new()
                .set_title("Choose a cover image")
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
                .into_iter()
                .collect(),
            Pick::LibraryFolder => rfd::FileDialog::new().set_title("Choose a library folder").pick_folder().into_iter().collect(),
            Pick::ExportNotes { name, .. } => rfd::FileDialog::new()
                .set_file_name(name.as_str())
                .add_filter("Markdown", &["md"])
                .save_file()
                .into_iter()
                .collect(),
        };
        let _ = tx.send(Msg::Picked(kind, paths));
        ctx.request_repaint();
    });
}

fn collect(path: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    if path.is_dir() {
        let Ok(rd) = std::fs::read_dir(path) else { return };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for e in entries {
            let hidden = e.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false);
            if !hidden {
                collect(&e, out, depth + 1);
            }
        }
    } else if Format::from_path(path).is_some() {
        out.push(path.to_path_buf());
    }
}

pub fn build_book(path: &Path) -> Option<Book> {
    let format = Format::from_path(path)?;
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let id = util::hash_id(&path);
    let meta = formats::read_meta(&path, format);
    let has_cover = meta.cover.as_ref().map(|c| save_cover(&id, c)).unwrap_or(false);
    Some(Book {
        id,
        title: meta.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| util::title_from_stem(&path)),
        author: meta.author.unwrap_or_default(),
        description: meta.description.unwrap_or_default(),
        publisher: meta.publisher.unwrap_or_default(),
        language: meta.language.unwrap_or_default(),
        year: meta.year.unwrap_or_default(),
        added: util::now_ts(),
        status: Status::Unread,
        has_cover,
        file_size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        format,
        path,
        ..Default::default()
    })
}

pub fn spawn_import(
    inputs: Vec<PathBuf>,
    known: HashSet<PathBuf>,
    open: Option<PathBuf>,
    tx: Sender<Msg>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let mut files = Vec::new();
        for p in &inputs {
            collect(p, &mut files, 0);
        }
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|f| {
                let c = f.canonicalize().unwrap_or_else(|_| f.clone());
                !known.contains(&c)
            })
            .collect();
        let total = files.len();
        let mut added = 0;
        for (i, f) in files.iter().enumerate() {
            let _ = tx.send(Msg::ImportProgress(i, total));
            ctx.request_repaint();
            if let Ok(Some(b)) = std::panic::catch_unwind(|| build_book(f)) {
                added += 1;
                let _ = tx.send(Msg::Imported(Box::new(b)));
            }
        }
        let _ = tx.send(Msg::ImportDone { added, open });
        ctx.request_repaint();
    });
}

pub fn spawn_load(book: &Book, tx: Sender<Msg>, ctx: egui::Context) {
    let path = book.path.clone();
    let fmt = book.format;
    let id = book.id.clone();
    let reflow = book.pdf_reflow;
    std::thread::spawn(move || {
        let result = if path.exists() {
            formats::load(&path, fmt, reflow)
        } else {
            Err(format!("File not found: {}", path.display()))
        };
        let _ = tx.send(Msg::DocLoaded { book_id: id, result });
        ctx.request_repaint();
    });
}

pub fn spawn_pdf_text(book: &Book, tx: Sender<Msg>, ctx: egui::Context) {
    let path = book.path.clone();
    let id = book.id.clone();
    std::thread::spawn(move || {
        if let Ok(pages) = formats::pdf::text_pages(&path) {
            let _ = tx.send(Msg::PdfText { book_id: id, pages });
            ctx.request_repaint();
        }
    });
}

pub fn spawn_image(book_id: String, key: String, bytes: Arc<Vec<u8>>, gray: bool, tx: Sender<Msg>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let Ok(img) = image::load_from_memory(&bytes) else { return };
        let img = if img.width() > 1400 {
            img.resize(1400, u32::MAX, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let mut rgba = img.to_rgba8();
        if gray {
            to_gray(&mut rgba);
        }
        let _ = tx.send(Msg::Image { book_id, key, image: to_color_image(&rgba) });
        ctx.request_repaint();
    });
}

pub struct PageReq {
    pub book_id: String,
    pub path: PathBuf,
    pub format: Format,
    pub page: usize,
    pub width: u32,
    pub invert: bool,
}

/// One worker thread that renders the most recently requested page first.
pub struct PageRenderer {
    tx: Sender<PageReq>,
    active: Arc<Mutex<String>>,
}

impl PageRenderer {
    pub fn new(out: Sender<Msg>, ctx: egui::Context) -> Self {
        let (tx, rx) = channel::<PageReq>();
        let active = Arc::new(Mutex::new(String::new()));
        let act = active.clone();
        std::thread::spawn(move || {
            let mut queue: VecDeque<PageReq> = VecDeque::new();
            loop {
                if queue.is_empty() {
                    match rx.recv() {
                        Ok(r) => queue.push_back(r),
                        Err(_) => break,
                    }
                }
                while let Ok(r) = rx.try_recv() {
                    queue.push_back(r);
                }
                let Some(req) = queue.pop_back() else { continue };
                if *act.lock().unwrap() != req.book_id {
                    continue;
                }
                if let Ok(mut img) = formats::render_page(&req.path, req.format, req.page, req.width) {
                    if req.invert {
                        for px in img.pixels_mut() {
                            px[0] = 255 - px[0];
                            px[1] = 255 - px[1];
                            px[2] = 255 - px[2];
                        }
                    }
                    let _ = out.send(Msg::Page {
                        book_id: req.book_id,
                        page: req.page,
                        width: req.width,
                        image: to_color_image(&img),
                    });
                    ctx.request_repaint();
                }
            }
        });
        Self { tx, active }
    }

    pub fn set_active(&self, id: &str) {
        *self.active.lock().unwrap() = id.to_string();
    }

    pub fn request(&self, r: PageReq) {
        let _ = self.tx.send(r);
    }
}
