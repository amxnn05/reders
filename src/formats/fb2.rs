//! FictionBook 2 (.fb2) — XML with embedded base64 images.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use base64::Engine;

use super::{html, Content, Document, Meta};

fn read(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

fn tag_text<'a>(src: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let start = src.find(&open)?;
    let gt = src[start..].find('>')? + start + 1;
    let end = src[gt..].find(&format!("</{tag}>"))? + gt;
    Some(&src[gt..end])
}

fn binaries(src: &str) -> HashMap<String, Arc<Vec<u8>>> {
    let mut out = HashMap::new();
    let mut rest = src;
    while let Some(i) = rest.find("<binary") {
        rest = &rest[i..];
        let Some(gt) = rest.find('>') else { break };
        let head = &rest[..gt];
        let id = head
            .find("id=\"")
            .map(|p| &head[p + 4..])
            .and_then(|p| p.find('"').map(|e| p[..e].to_string()));
        let Some(end) = rest.find("</binary>") else { break };
        let data: String = rest[gt + 1..end].chars().filter(|c| !c.is_whitespace()).collect();
        if let Some(id) = id {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()) {
                out.insert(id, Arc::new(bytes));
            }
        }
        rest = &rest[end + 9..];
    }
    out
}

pub fn read_meta(path: &Path) -> Meta {
    let Ok(src) = read(path) else { return Meta::default() };
    let mut m = Meta::default();
    if let Some(ti) = tag_text(&src, "title-info") {
        m.title = tag_text(ti, "book-title").map(|t| html::decode_entities(t.trim()));
        if let Some(a) = tag_text(ti, "author") {
            let parts: Vec<String> = ["first-name", "middle-name", "last-name"]
                .iter()
                .filter_map(|t| tag_text(a, t))
                .map(|t| html::decode_entities(t.trim()))
                .filter(|t| !t.is_empty())
                .collect();
            if !parts.is_empty() {
                m.author = Some(parts.join(" "));
            }
        }
        m.description = tag_text(ti, "annotation").map(super::strip_html);
        m.language = tag_text(ti, "lang").map(|t| t.trim().to_string());
        m.year = tag_text(ti, "date").map(|t| super::strip_html(t).chars().take(4).collect());
        if let Some(cp) = tag_text(ti, "coverpage") {
            let id = cp
                .find("href=\"#")
                .map(|p| &cp[p + 7..])
                .and_then(|p| p.find('"').map(|e| p[..e].to_string()));
            if let Some(id) = id {
                m.cover = binaries(&src).get(&id).map(|b| b.as_ref().clone());
            }
        }
    }
    if let Some(pi) = tag_text(&src, "publish-info") {
        m.publisher = tag_text(pi, "publisher").map(|t| html::decode_entities(t.trim()));
    }
    m
}

pub fn load(path: &Path) -> Result<Document, String> {
    let src = read(path)?;
    let images = binaries(&src);
    let body_start = src.find("<body").unwrap_or(0);
    let body = &src[body_start..];
    let parsed = html::parse(body, html::Dialect::Fb2, &|s| {
        let id = s.trim_start_matches('#').to_string();
        if images.contains_key(&id) {
            Some(id)
        } else {
            None
        }
    });
    if parsed.blocks.is_empty() {
        return Err("No readable text in this FB2 file.".into());
    }
    let chapters = super::chunk_long(super::split_by_headings(parsed.blocks, 2, "Section"), 1500);
    let toc = super::toc_from_chapters(&chapters);
    Ok(Document {
        content: Content::Text(chapters),
        toc,
        images,
    })
}
