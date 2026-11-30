//! Comic book archives (.cbz): a zip of images, one page each.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use zip::ZipArchive;

use super::{Content, Document, Meta, TocEntry};

fn pages(zip: &ZipArchive<BufReader<File>>) -> Vec<String> {
    let mut names: Vec<String> = zip
        .file_names()
        .filter(|n| {
            let l = n.to_lowercase();
            !l.contains("__macosx")
                && [".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp"].iter().any(|e| l.ends_with(e))
        })
        .map(|s| s.to_string())
        .collect();
    names.sort_by_key(|n| crate::util::natural_key(n));
    names
}

fn open(path: &Path) -> Result<ZipArchive<BufReader<File>>, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    ZipArchive::new(BufReader::new(f)).map_err(|e| e.to_string())
}

pub fn page_bytes(path: &Path, page: usize) -> Result<Vec<u8>, String> {
    let mut zip = open(path)?;
    let names = pages(&zip);
    let name = names.get(page).ok_or("page out of range")?;
    let mut f = zip.by_name(name).map_err(|e| e.to_string())?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

pub fn read_meta(path: &Path) -> Meta {
    Meta {
        cover: page_bytes(path, 0).ok(),
        ..Default::default()
    }
}

pub fn load(path: &Path) -> Result<Document, String> {
    let zip = open(path)?;
    let count = pages(&zip).len();
    if count == 0 {
        return Err("No images found in this comic archive.".into());
    }
    let aspect = page_bytes(path, 0)
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok())
        .map(|i| i.height() as f32 / i.width().max(1) as f32)
        .unwrap_or(1.5);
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
