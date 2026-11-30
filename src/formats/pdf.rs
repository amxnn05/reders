//! PDF support through poppler-utils (pdfinfo, pdftoppm, pdftotext).

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use super::{Block, Chapter, Content, Document, Meta, TocEntry};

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

fn page_count_aspect(path: &Path) -> Result<(usize, f32), String> {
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
