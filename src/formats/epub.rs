use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;

use zip::ZipArchive;

use super::{html, BlockKind, Chapter, Content, Document, Meta, TocEntry};

type Zip = ZipArchive<BufReader<File>>;

struct Item {
    href: String,
    media: String,
    props: String,
}

struct Opf {
    dir: String,
    meta: Meta,
    manifest: HashMap<String, Item>,
    spine: Vec<String>,
    ncx: Option<String>,
    nav: Option<String>,
    cover_href: Option<String>,
}

fn read_entry(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let candidates = [name.to_string(), percent_decode(name)];
    for n in candidates.iter() {
        if let Ok(mut f) = zip.by_name(n) {
            let mut v = Vec::with_capacity(f.size() as usize);
            if f.read_to_end(&mut v).is_ok() {
                return Some(v);
            }
        }
    }
    // case-insensitive fallback
    let lower = percent_decode(name).to_lowercase();
    let found = zip.file_names().find(|f| f.to_lowercase() == lower).map(|s| s.to_string());
    if let Some(f) = found {
        let mut file = zip.by_name(&f).ok()?;
        let mut v = Vec::new();
        file.read_to_end(&mut v).ok()?;
        return Some(v);
    }
    None
}

fn read_string(zip: &mut Zip, name: &str) -> Option<String> {
    read_entry(zip, name).map(|b| {
        let s = String::from_utf8_lossy(&b).to_string();
        s.trim_start_matches('\u{feff}').to_string()
    })
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(Ok(v)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16)) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Join a relative href to a base directory inside the zip, normalizing `..`.
pub fn join(dir: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or("");
    let href = percent_decode(href);
    let mut parts: Vec<&str> = if href.starts_with('/') {
        vec![]
    } else {
        dir.split('/').filter(|p| !p.is_empty()).collect()
    };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..i].to_string(),
        None => String::new(),
    }
}

fn parse_xml(s: &str) -> Option<roxmltree::Document<'_>> {
    let opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(s, opts).ok()
}

fn open(path: &Path) -> Result<(Zip, Opf), String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(BufReader::new(f)).map_err(|e| format!("Not a valid EPUB: {e}"))?;
    let container = read_string(&mut zip, "META-INF/container.xml").ok_or("Missing container.xml")?;
    let opf_path = {
        let doc = parse_xml(&container).ok_or("Bad container.xml")?;
        doc.descendants()
            .find(|n| n.tag_name().name() == "rootfile")
            .and_then(|n| n.attribute("full-path"))
            .ok_or("No rootfile")?
            .to_string()
    };
    let opf_src = read_string(&mut zip, &opf_path).ok_or("Missing package file")?;
    let doc = parse_xml(&opf_src).ok_or("Unreadable package file")?;
    let dir = dir_of(&opf_path);

    let text_of = |name: &str| -> Option<String> {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == name && n.parent().map(|p| p.tag_name().name() == "metadata").unwrap_or(true))
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    let authors: Vec<String> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "creator")
        .filter_map(|n| n.text().map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
        .collect();
    let mut meta = Meta {
        title: text_of("title"),
        author: if authors.is_empty() { None } else { Some(authors.join(", ")) },
        description: text_of("description").map(|d| super::strip_html(&d)),
        publisher: text_of("publisher"),
        language: text_of("language"),
        year: text_of("date").map(|d| d.chars().take(4).collect()),
        cover: None,
    };

    let mut manifest = HashMap::new();
    let mut nav = None;
    let mut cover_props = None;
    for n in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "item") {
        let (Some(id), Some(href)) = (n.attribute("id"), n.attribute("href")) else { continue };
        let item = Item {
            href: join(&dir, href),
            media: n.attribute("media-type").unwrap_or("").to_string(),
            props: n.attribute("properties").unwrap_or("").to_string(),
        };
        if item.props.split_whitespace().any(|p| p == "nav") {
            nav = Some(item.href.clone());
        }
        if item.props.split_whitespace().any(|p| p == "cover-image") {
            cover_props = Some(item.href.clone());
        }
        manifest.insert(id.to_string(), item);
    }
    let spine_node = doc.descendants().find(|n| n.tag_name().name() == "spine");
    let ncx = spine_node
        .and_then(|s| s.attribute("toc"))
        .and_then(|id| manifest.get(id))
        .map(|i| i.href.clone())
        .or_else(|| {
            manifest
                .values()
                .find(|i| i.media == "application/x-dtbncx+xml")
                .map(|i| i.href.clone())
        });
    let spine: Vec<String> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "itemref")
        .filter_map(|n| n.attribute("idref"))
        .filter_map(|id| manifest.get(id))
        .filter(|i| i.media.contains("html") || i.media.contains("xml") || i.media.is_empty())
        .map(|i| i.href.clone())
        .collect();

    let cover_href = cover_props
        .or_else(|| {
            doc.descendants()
                .find(|n| n.tag_name().name() == "meta" && n.attribute("name") == Some("cover"))
                .and_then(|n| n.attribute("content"))
                .and_then(|id| manifest.get(id).or_else(|| manifest.values().find(|i| i.href.ends_with(id))))
                .filter(|i| i.media.starts_with("image"))
                .map(|i| i.href.clone())
        })
        .or_else(|| {
            manifest
                .iter()
                .find(|(id, i)| i.media.starts_with("image") && (id.to_lowercase().contains("cover") || i.href.to_lowercase().contains("cover")))
                .map(|(_, i)| i.href.clone())
        });
    meta.cover = None;
    Ok((
        zip,
        Opf {
            dir,
            meta,
            manifest,
            spine,
            ncx,
            nav,
            cover_href,
        },
    ))
}

pub fn read_meta(path: &Path) -> Meta {
    let Ok((mut zip, opf)) = open(path) else {
        return Meta::default();
    };
    let mut meta = opf.meta;
    meta.cover = opf.cover_href.as_ref().and_then(|h| read_entry(&mut zip, h));
    if meta.cover.is_none() {
        // Fall back to first image referenced by the first spine document
        if let Some(first) = opf.spine.first() {
            if let Some(src) = read_string(&mut zip, first) {
                let d = dir_of(first);
                let parsed = html::parse(&src, html::Dialect::Html, &|s| Some(join(&d, s)));
                if let Some(img) = parsed.images.first() {
                    meta.cover = read_entry(&mut zip, img);
                }
            }
        }
    }
    let _ = (&opf.dir, &opf.manifest);
    meta
}

pub fn load(path: &Path) -> Result<Document, String> {
    let (mut zip, opf) = open(path)?;
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut anchors: Vec<HashMap<String, usize>> = Vec::new();
    // map spine href -> new chapter index (empty chapters dropped)
    let mut href_map: HashMap<String, usize> = HashMap::new();
    let mut pending_hrefs: Vec<String> = Vec::new();
    let mut all_images: Vec<String> = Vec::new();

    for href in &opf.spine {
        let Some(src) = read_string(&mut zip, href) else { continue };
        let d = dir_of(href);
        let parsed = html::parse(&src, html::Dialect::Html, &|s| {
            if s.starts_with("data:") || s.starts_with("http") {
                None
            } else {
                Some(join(&d, s))
            }
        });
        let has_content = parsed.blocks.iter().any(|b| b.is_text() || matches!(b.kind, BlockKind::Image(_)));
        pending_hrefs.push(href.clone());
        if !has_content {
            continue;
        }
        for h in pending_hrefs.drain(..) {
            href_map.insert(h, chapters.len());
        }
        all_images.extend(parsed.images.iter().cloned());
        let title = parsed
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::Heading(_)))
            .map(|b| crate::util::truncate(b.plain().trim(), 80))
            .or(parsed.title.clone())
            .unwrap_or_else(|| format!("Section {}", chapters.len() + 1));
        chapters.push(Chapter::new(title, parsed.blocks));
        anchors.push(parsed.anchors);
    }
    if chapters.is_empty() {
        return Err("This EPUB contains no readable text.".into());
    }

    // Table of contents
    let mut toc: Vec<TocEntry> = Vec::new();
    let mut raw: Vec<(String, String, u8)> = Vec::new(); // (label, full href w/ fragment, level)
    if let Some(nav) = &opf.nav {
        if let Some(src) = read_string(&mut zip, nav) {
            raw = parse_nav(&src, &dir_of(nav));
        }
    }
    if raw.is_empty() {
        if let Some(ncx) = &opf.ncx {
            if let Some(src) = read_string(&mut zip, ncx) {
                raw = parse_ncx(&src, &dir_of(ncx));
            }
        }
    }
    for (label, target, level) in raw {
        let (file, frag) = match target.split_once('#') {
            Some((f, fr)) => (f.to_string(), Some(fr.to_string())),
            None => (target.clone(), None),
        };
        let Some(&ch) = href_map.get(&file) else { continue };
        let block = frag
            .and_then(|f| anchors[ch].get(&f).copied())
            .unwrap_or(0)
            .min(chapters[ch].blocks.len().saturating_sub(1));
        toc.push(TocEntry {
            title: label,
            chapter: ch,
            block,
            level,
        });
    }
    // Use TOC labels as chapter titles where possible
    for (i, c) in chapters.iter_mut().enumerate() {
        if let Some(e) = toc.iter().find(|e| e.chapter == i) {
            c.title = e.title.clone();
        }
    }
    if toc.is_empty() {
        toc = super::toc_from_chapters(&chapters);
    }

    let mut images = HashMap::new();
    for key in all_images {
        if images.contains_key(&key) {
            continue;
        }
        if let Some(b) = read_entry(&mut zip, &key) {
            images.insert(key, Arc::new(b));
        }
    }
    let chapters = super::chunk_long(chapters, 1500);
    Ok(Document {
        content: Content::Text(chapters),
        toc,
        images,
    })
}

fn parse_nav(src: &str, dir: &str) -> Vec<(String, String, u8)> {
    let Some(doc) = parse_xml(src) else {
        return parse_nav_loose(src, dir);
    };
    let navs: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "nav").collect();
    let toc_nav = navs
        .iter()
        .find(|n| n.attributes().any(|a| a.name() == "type" && a.value().contains("toc")))
        .or(navs.first());
    let Some(nav) = toc_nav else { return vec![] };
    let mut out = Vec::new();
    for a in nav.descendants().filter(|n| n.tag_name().name() == "a") {
        let Some(href) = a.attribute("href") else { continue };
        let label: String = a
            .descendants()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .collect::<Vec<_>>()
            .join("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if label.is_empty() {
            continue;
        }
        let depth = a.ancestors().filter(|n| n.tag_name().name() == "ol").count();
        let frag = href.split_once('#').map(|(_, f)| format!("#{f}")).unwrap_or_default();
        out.push((label, format!("{}{}", join(dir, href), frag), depth.saturating_sub(1).min(4) as u8));
    }
    out
}

/// Nav docs sometimes contain HTML entities that strict XML rejects.
fn parse_nav_loose(src: &str, dir: &str) -> Vec<(String, String, u8)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find("<a ") {
        rest = &rest[i..];
        let Some(end) = rest.find("</a>") else { break };
        let tag = &rest[..end];
        let href = tag
            .find("href=\"")
            .map(|h| &tag[h + 6..])
            .and_then(|h| h.find('"').map(|e| &h[..e]));
        let label_start = tag.find('>').map(|g| g + 1).unwrap_or(end);
        let label = super::strip_html(&tag[label_start..]);
        if let Some(href) = href {
            if !label.trim().is_empty() {
                let frag = href.split_once('#').map(|(_, f)| format!("#{f}")).unwrap_or_default();
                out.push((label.trim().to_string(), format!("{}{}", join(dir, href), frag), 0));
            }
        }
        rest = &rest[end + 4..];
    }
    out
}

fn parse_ncx(src: &str, dir: &str) -> Vec<(String, String, u8)> {
    let Some(doc) = parse_xml(src) else { return vec![] };
    let mut out = Vec::new();
    for np in doc.descendants().filter(|n| n.tag_name().name() == "navPoint") {
        let label = np
            .children()
            .find(|n| n.tag_name().name() == "navLabel")
            .and_then(|l| l.descendants().find(|n| n.tag_name().name() == "text"))
            .and_then(|t| t.text())
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        let src_attr = np
            .children()
            .find(|n| n.tag_name().name() == "content")
            .and_then(|c| c.attribute("src"));
        if let Some(s) = src_attr {
            if label.is_empty() {
                continue;
            }
            let depth = np.ancestors().filter(|n| n.tag_name().name() == "navPoint").count();
            let frag = s.split_once('#').map(|(_, f)| format!("#{f}")).unwrap_or_default();
            out.push((label, format!("{}{}", join(dir, s), frag), depth.saturating_sub(1).min(4) as u8));
        }
    }
    out
}
