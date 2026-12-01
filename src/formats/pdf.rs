//! PDF support. Desktop: poppler-utils (pdfinfo, pdftoppm, pdftotext).
//! Android: PDFium (libpdfium.so shipped in the APK).

use std::collections::HashMap;
use std::path::Path;

use super::{Block, Chapter, Content, Document, Meta, TocEntry};

pub use backend::{page_count_aspect, read_meta, render_rgba, text_pages};

#[cfg(not(target_os = "android"))]
mod backend {
    use std::collections::HashMap;
    use std::path::Path;
    use std::process::Command;

    use super::Meta;

    fn tool_missing(e: std::io::Error, tool: &str) -> String {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("`{tool}` not found. Install poppler (e.g. `sudo pacman -S poppler`) for PDF support.")
        } else {
            e.to_string()
        }
    }

    pub fn info(path: &Path) -> Result<HashMap<String, String>, String> {
        let out = Command::new("pdfinfo")
            .arg(path)
            .output()
            .map_err(|e| tool_missing(e, "pdfinfo"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        let s = String::from_utf8_lossy(&out.stdout);
        Ok(s.lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect())
    }

    pub fn page_count_aspect(path: &Path) -> Result<(usize, f32), String> {
        let i = info(path)?;
        let pages = i.get("Pages").and_then(|p| p.parse().ok()).unwrap_or(0);
        let aspect = i
            .get("Page size")
            .and_then(|s| {
                let mut it = s.split_whitespace();
                let w: f32 = it.next()?.parse().ok()?;
                it.next();
                let h: f32 = it.next()?.parse().ok()?;
                Some(h / w)
            })
            .unwrap_or(1.414);
        Ok((pages, aspect))
    }

    pub fn read_meta(path: &Path) -> Meta {
        let mut m = Meta::default();
        if let Ok(i) = info(path) {
            m.title = i
                .get("Title")
                .filter(|t| !t.is_empty() && !t.starts_with("Microsoft Word") && !t.ends_with(".pdf") && t.len() > 1)
                .cloned();
            m.author = i.get("Author").filter(|a| !a.is_empty()).cloned();
            m.publisher = i.get("Producer").filter(|_| false).cloned();
            m.year = i
                .get("CreationDate")
                .and_then(|d| d.split_whitespace().last().map(|y| y.to_string()))
                .filter(|y| y.len() == 4);
        }
        m.cover = render_png(path, 0, 480).ok();
        m
    }

    pub fn render_png(path: &Path, page: usize, width: u32) -> Result<Vec<u8>, String> {
        let p = (page + 1).to_string();
        let out = Command::new("pdftoppm")
            .args(["-f", &p, "-l", &p, "-scale-to-x", &width.to_string(), "-scale-to-y", "-1", "-png", "-singlefile", "-aa", "yes", "-aaVector", "yes"])
            .arg(path)
            .output()
            .map_err(|e| tool_missing(e, "pdftoppm"))?;
        if !out.status.success() || out.stdout.is_empty() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(out.stdout)
    }

    pub fn text_pages(path: &Path) -> Result<Vec<String>, String> {
        let out = Command::new("pdftotext")
            .args(["-enc", "UTF-8"])
            .arg(path)
            .arg("-")
            .output()
            .map_err(|e| tool_missing(e, "pdftotext"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        let s = String::from_utf8_lossy(&out.stdout);
        let mut pages: Vec<String> = s.split('\x0c').map(|p| p.to_string()).collect();
        if pages.last().map(|p| p.trim().is_empty()).unwrap_or(false) {
            pages.pop();
        }
        Ok(pages)
    }

    pub fn render_rgba(path: &Path, page: usize, width: u32) -> Result<image::RgbaImage, String> {
        let png = render_png(path, page, width)?;
        image::load_from_memory(&png).map(|i| i.to_rgba8()).map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "android")]
mod backend {
    use std::path::Path;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};

    use pdfium_render::prelude::*;

    use super::Meta;

    // PDFium is neither Send nor thread-safe, so one thread owns it and
    // every call is shipped to that thread.
    type Job = Box<dyn FnOnce(Option<&Pdfium>) + Send>;
    static JOBS: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

    fn with<R: Send + 'static>(f: impl FnOnce(&Pdfium) -> Result<R, String> + Send + 'static) -> Result<R, String> {
        let tx = JOBS.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            std::thread::spawn(move || {
                let pdfium = Pdfium::bind_to_library("libpdfium.so").ok().map(Pdfium::new);
                while let Ok(job) = rx.recv() {
                    job(pdfium.as_ref());
                }
            });
            Mutex::new(tx)
        });
        let (rtx, rrx) = channel();
        let job: Job = Box::new(move |p| {
            let r = match p {
                Some(p) => f(p),
                None => Err("PDF engine (libpdfium.so) is missing from this build.".into()),
            };
            let _ = rtx.send(r);
        });
        tx.lock().map_err(|_| "PDF engine stopped".to_string())?.send(job).map_err(|_| "PDF engine stopped".to_string())?;
        rrx.recv().map_err(|_| "PDF engine crashed".to_string())?
    }

    fn open<'a>(p: &'a Pdfium, path: &Path) -> Result<PdfDocument<'a>, String> {
        p.load_pdf_from_file(path, None).map_err(|e| format!("{e:?}"))
    }

    pub fn page_count_aspect(path: &Path) -> Result<(usize, f32), String> {
        let path = path.to_path_buf();
        with(move |p| {
            let doc = open(p, &path)?;
            let n = doc.pages().len() as usize;
            let aspect = doc
                .pages()
                .get(0)
                .map(|pg| pg.height().value / pg.width().value.max(1.0))
                .unwrap_or(1.414);
            Ok((n, aspect))
        })
    }

    pub fn read_meta(path: &Path) -> Meta {
        let owned = path.to_path_buf();
        let mut m = with(move |p| {
            let mut m = Meta::default();
            let doc = open(p, &owned)?;
            let meta = doc.metadata();
            let get = |t| meta.get(t).map(|v| v.value().trim().to_string()).filter(|v| !v.is_empty());
            m.title = get(PdfDocumentMetadataTagType::Title)
                .filter(|t| !t.starts_with("Microsoft Word") && !t.ends_with(".pdf") && t.len() > 1);
            m.author = get(PdfDocumentMetadataTagType::Author);
            m.year = get(PdfDocumentMetadataTagType::CreationDate)
                .and_then(|d| d.trim_start_matches("D:").get(0..4).map(|s| s.to_string()))
                .filter(|y| y.chars().all(|c| c.is_ascii_digit()));
            Ok(m)
        })
        .unwrap_or_default();
        if let Ok(img) = render_rgba(path, 0, 480) {
            let mut buf = std::io::Cursor::new(Vec::new());
            if image::DynamicImage::ImageRgba8(img).write_to(&mut buf, image::ImageFormat::Png).is_ok() {
                m.cover = Some(buf.into_inner());
            }
        }
        m
    }

    pub fn render_rgba(path: &Path, page: usize, width: u32) -> Result<image::RgbaImage, String> {
        let path = path.to_path_buf();
        with(move |p| {
            let doc = open(p, &path)?;
            let pg = doc.pages().get(page as u16).map_err(|e| format!("{e:?}"))?;
            let cfg = PdfRenderConfig::new().set_target_width(width as i32).render_form_data(true);
            let bmp = pg.render_with_config(&cfg).map_err(|e| format!("{e:?}"))?;
            let (w, h) = (bmp.width() as u32, bmp.height() as u32);
            image::RgbaImage::from_raw(w, h, bmp.as_rgba_bytes()).ok_or_else(|| "bad bitmap".to_string())
        })
    }

    pub fn text_pages(path: &Path) -> Result<Vec<String>, String> {
        let path = path.to_path_buf();
        with(move |p| {
            let doc = open(p, &path)?;
            let mut out = Vec::new();
            for pg in doc.pages().iter() {
                out.push(pg.text().map(|t| t.all()).unwrap_or_default());
            }
            Ok(out)
        })
    }
}

/// Reflow a page of extracted text into paragraphs.
pub fn reflow(page: &str) -> Vec<Block> {
    let lines: Vec<&str> = page.lines().map(|l| l.trim()).collect();
    let max_len = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(1);
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, blocks: &mut Vec<Block>| {
        let t = cur.trim();
        if !t.is_empty() {
            blocks.push(Block::para(t.to_string()));
        }
        cur.clear();
    };
    for l in lines {
        if l.is_empty() {
            flush(&mut cur, &mut blocks);
            continue;
        }
        if cur.ends_with('-') && l.chars().next().map(|c| c.is_lowercase()).unwrap_or(false) {
            cur.pop();
            cur.push_str(l);
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(l);
        }
        let short = (l.chars().count() as f32) < max_len as f32 * 0.7;
        if short && l.ends_with(['.', '?', '!', ':', '"', '”']) {
            flush(&mut cur, &mut blocks);
        }
    }
    flush(&mut cur, &mut blocks);
    blocks
}

pub fn load(path: &Path, reflow_mode: bool) -> Result<Document, String> {
    let (count, aspect) = page_count_aspect(path)?;
    if count == 0 {
        return Err("This PDF has no pages.".into());
    }
    if reflow_mode {
        let pages = text_pages(path)?;
        let chapters: Vec<Chapter> = pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut blocks = reflow(p);
                if blocks.is_empty() {
                    blocks.push(Block::para("(This page has no extractable text.)"));
                }
                Chapter::new(format!("Page {}", i + 1), blocks)
            })
            .collect();
        let toc = super::toc_from_chapters(&chapters);
        return Ok(Document {
            content: Content::Text(chapters),
            toc,
            images: HashMap::new(),
        });
    }
    let toc = (0..count)
        .map(|i| TocEntry {
            title: format!("Page {}", i + 1),
            chapter: i,
            block: 0,
            level: 0,
        })
        .collect();
    Ok(Document {
        content: Content::Pages { count, aspect },
        toc,
        images: HashMap::new(),
    })
}
