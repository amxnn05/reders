//! Book format parsing. Every format is turned into a `Document`:
//! either reflowable text (chapters of blocks) or fixed pages (PDF / comics).

pub mod cbz;
pub mod epub;
pub mod fb2;
pub mod html;
pub mod pdf;
pub mod text;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::model::Format;

#[derive(Clone, Debug, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    Quote,
    ListItem,
    Pre,
    Rule,
    Image(String),
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: BlockKind,
    pub spans: Vec<Span>,
}

impl Block {
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
    pub fn para(text: impl Into<String>) -> Self {
        Block {
            kind: BlockKind::Paragraph,
            spans: vec![Span {
                text: text.into(),
                ..Default::default()
            }],
        }
    }
    pub fn heading(level: u8, text: impl Into<String>) -> Self {
        Block {
            kind: BlockKind::Heading(level),
            spans: vec![Span {
                text: text.into(),
                ..Default::default()
            }],
        }
    }
    pub fn is_text(&self) -> bool {
        !matches!(self.kind, BlockKind::Rule | BlockKind::Image(_))
    }
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
    pub chars: usize,
}

impl Chapter {
    pub fn new(title: String, blocks: Vec<Block>) -> Self {
        let chars = blocks.iter().map(|b| b.plain().len()).sum::<usize>().max(1);
        Chapter {
            title,
            blocks,
            chars,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TocEntry {
    pub title: String,
    pub chapter: usize,
    pub block: usize,
    pub level: u8,
}

pub enum Content {
    Text(Vec<Chapter>),
    Pages { count: usize, aspect: f32 },
}

pub struct Document {
    pub content: Content,
    pub toc: Vec<TocEntry>,
    pub images: HashMap<String, Arc<Vec<u8>>>,
}

impl Document {
    pub fn sections(&self) -> usize {
        match &self.content {
            Content::Text(c) => c.len(),
            Content::Pages { count, .. } => *count,
        }
    }
}

#[derive(Default, Debug)]
pub struct Meta {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub year: Option<String>,
    pub cover: Option<Vec<u8>>,
}

pub fn read_meta(path: &Path, fmt: Format) -> Meta {
    let r = std::panic::catch_unwind(|| match fmt {
        Format::Epub => epub::read_meta(path),
        Format::Pdf => pdf::read_meta(path),
        Format::Fb2 => fb2::read_meta(path),
        Format::Cbz => cbz::read_meta(path),
        Format::Html => text::read_meta_html(path),
        Format::Txt | Format::Markdown => Meta::default(),
    });
    r.unwrap_or_default()
}

pub fn load(path: &Path, fmt: Format, pdf_reflow: bool) -> Result<Document, String> {
    let r = std::panic::catch_unwind(|| match fmt {
        Format::Epub => epub::load(path),
        Format::Pdf => pdf::load(path, pdf_reflow),
        Format::Fb2 => fb2::load(path),
        Format::Cbz => cbz::load(path),
        Format::Html => text::load_html(path),
        Format::Txt => text::load_txt(path),
        Format::Markdown => text::load_md(path),
    });
    match r {
        Ok(r) => r,
        Err(_) => Err("The parser crashed while reading this file.".into()),
    }
}

/// Render one fixed page to RGBA at roughly `width` pixels wide.
pub fn render_page(path: &Path, fmt: Format, page: usize, width: u32) -> Result<image::RgbaImage, String> {
    match fmt {
        Format::Pdf => {
            let png = pdf::render_png(path, page, width)?;
            image::load_from_memory(&png)
                .map(|i| i.to_rgba8())
                .map_err(|e| e.to_string())
        }
        Format::Cbz => {
            let bytes = cbz::page_bytes(path, page)?;
            let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
            let img = if img.width() > width {
                img.resize(width, u32::MAX, image::imageops::FilterType::Triangle)
            } else {
                img
            };
            Ok(img.to_rgba8())
        }
        _ => Err("not a paged format".into()),
    }
}

/// Split a long flat list of blocks into chapters at headings <= `max_level`.
pub fn split_by_headings(blocks: Vec<Block>, max_level: u8, fallback: &str) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut cur: Vec<Block> = Vec::new();
    let mut has_body = false;
    for b in blocks {
        let is_split = matches!(b.kind, BlockKind::Heading(l) if l <= max_level);
        if is_split && has_body {
            chapters.push(make_chapter(std::mem::take(&mut cur), chapters.len(), fallback));
            has_body = false;
        }
        if !matches!(b.kind, BlockKind::Heading(_)) {
            has_body = true;
        }
        cur.push(b);
    }
    if !cur.is_empty() {
        chapters.push(make_chapter(cur, chapters.len(), fallback));
    }
    chapters
}

fn make_chapter(blocks: Vec<Block>, idx: usize, fallback: &str) -> Chapter {
    let title = blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::Heading(_)))
        .map(|b| crate::util::truncate(b.plain().trim(), 80))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("{fallback} {}", idx + 1));
    Chapter::new(title, blocks)
}

/// Turn chapter list into a basic table of contents.
pub fn toc_from_chapters(chapters: &[Chapter]) -> Vec<TocEntry> {
    chapters
        .iter()
        .enumerate()
        .map(|(i, c)| TocEntry {
            title: c.title.clone(),
            chapter: i,
            block: 0,
            level: 0,
        })
        .collect()
}

/// Break very long chapters (e.g. plain text) into chunks for smooth rendering.
pub fn chunk_long(chapters: Vec<Chapter>, max_blocks: usize) -> Vec<Chapter> {
    let mut out = Vec::new();
    for c in chapters {
        if c.blocks.len() <= max_blocks {
            out.push(c);
            continue;
        }
        let parts = c.blocks.len().div_ceil(max_blocks);
        for (i, chunk) in c.blocks.chunks(max_blocks).enumerate() {
            let title = if parts > 1 {
                format!("{} ({}/{})", c.title, i + 1, parts)
            } else {
                c.title.clone()
            };
            out.push(Chapter::new(title, chunk.to_vec()));
        }
    }
    out
}

pub fn strip_html(s: &str) -> String {
    let parsed = html::parse(s, html::Dialect::Html, &|_| None);
    parsed
        .blocks
        .iter()
        .map(|b| b.plain())
        .filter(|t| !t.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests;
