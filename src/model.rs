use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, Hash)]
pub enum Format {
    Epub,
    Pdf,
    Txt,
    Markdown,
    Html,
    Fb2,
    Cbz,
}

impl Format {
    pub fn from_path(p: &Path) -> Option<Self> {
        let ext = p.extension()?.to_string_lossy().to_lowercase();
        Some(match ext.as_str() {
            "epub" => Format::Epub,
            "pdf" => Format::Pdf,
            "txt" | "text" => Format::Txt,
            "md" | "markdown" => Format::Markdown,
            "html" | "htm" | "xhtml" => Format::Html,
            "fb2" => Format::Fb2,
            "cbz" => Format::Cbz,
            _ => return None,
        })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Format::Epub => "EPUB",
            Format::Pdf => "PDF",
            Format::Txt => "TXT",
            Format::Markdown => "Markdown",
            Format::Html => "HTML",
            Format::Fb2 => "FB2",
            Format::Cbz => "Comic",
        }
    }

    #[allow(dead_code)]
    pub fn is_paged(&self) -> bool {
        matches!(self, Format::Pdf | Format::Cbz)
    }

    pub const ALL_EXT: &'static [&'static str] = &[
        "epub", "pdf", "txt", "md", "markdown", "html", "htm", "xhtml", "fb2", "cbz",
    ];
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug, Hash)]
pub enum Status {
    #[default]
    Unread,
    Reading,
    Finished,
}

impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Status::Unread => "Unread",
            Status::Reading => "Reading",
            Status::Finished => "Finished",
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub struct Position {
    pub chapter: usize,
    pub block: usize,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Bookmark {
    pub id: u64,
    pub pos: Position,
    pub label: String,
    pub created: i64,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Highlight {
    pub id: u64,
    pub pos: Position,
    pub text: String,
    pub note: String,
    pub created: i64,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Book {
    pub id: String,
    pub path: PathBuf,
    pub format: Format,
    pub title: String,
    pub author: String,
    pub description: String,
    pub publisher: String,
    pub language: String,
    pub year: String,
    pub added: i64,
    pub last_opened: Option<i64>,
    pub status: Status,
    pub favorite: bool,
    pub rating: u8,
    pub tags: Vec<String>,
    pub progress: f32,
    pub position: Position,
    pub total_sections: usize,
    pub bookmarks: Vec<Bookmark>,
    pub highlights: Vec<Highlight>,
    pub reading_secs: u64,
    pub finished_at: Option<i64>,
    pub has_cover: bool,
    pub file_size: u64,
    pub pdf_reflow: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            id: String::new(),
            path: PathBuf::new(),
            format: Format::Txt,
            title: String::new(),
            author: String::new(),
            description: String::new(),
            publisher: String::new(),
            language: String::new(),
            year: String::new(),
            added: 0,
            last_opened: None,
            status: Status::Unread,
            favorite: false,
            rating: 0,
            tags: vec![],
            progress: 0.0,
            position: Position::default(),
            total_sections: 0,
            bookmarks: vec![],
            highlights: vec![],
            reading_secs: 0,
            finished_at: None,
            has_cover: false,
            file_size: 0,
            pdf_reflow: false,
        }
    }
}

impl Book {
    pub fn display_author(&self) -> &str {
        if self.author.trim().is_empty() {
            "Unknown author"
        } else {
            &self.author
        }
    }

    pub fn matches(&self, q: &str) -> bool {
        if q.is_empty() {
            return true;
        }
        let q = q.to_lowercase();
        q.split_whitespace().all(|w| {
            self.title.to_lowercase().contains(w)
                || self.author.to_lowercase().contains(w)
                || self.tags.iter().any(|t| t.to_lowercase().contains(w))
                || self.format.label().to_lowercase() == w
                || self.publisher.to_lowercase().contains(w)
        })
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub books: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum ReaderFont {
    Serif,
    Sans,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum SortBy {
    Recent,
    Added,
    Title,
    Author,
    Progress,
    Rating,
}

impl SortBy {
    pub const ALL: [SortBy; 6] = [
        SortBy::Recent,
        SortBy::Added,
        SortBy::Title,
        SortBy::Author,
        SortBy::Progress,
        SortBy::Rating,
    ];
    pub fn label(&self) -> &'static str {
        match self {
            SortBy::Recent => "Recently read",
            SortBy::Added => "Recently added",
            SortBy::Title => "Title",
            SortBy::Author => "Author",
            SortBy::Progress => "Progress",
            SortBy::Rating => "Rating",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePref,
    pub reader_font: ReaderFont,
    pub font_size: f32,
    pub line_spacing: f32,
    pub column_width: f32,
    pub paragraph_spacing: f32,
    pub justify: bool,
    pub indent: bool,
    pub auto_hide_chrome: bool,
    pub reduced_motion: bool,
    pub grayscale_covers: bool,
    pub invert_pages_dark: bool,
    pub grid_view: bool,
    pub sort: SortBy,
    pub yearly_goal: u32,
    pub daily_goal_min: u32,
    pub ui_scale: f32,
    pub folders: Vec<PathBuf>,
    pub scan_on_start: bool,
    pub page_zoom: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            reader_font: ReaderFont::Serif,
            font_size: 19.0,
            line_spacing: 1.6,
            column_width: 680.0,
            paragraph_spacing: 0.8,
            justify: false,
            indent: false,
            auto_hide_chrome: true,
            reduced_motion: false,
            grayscale_covers: true,
            invert_pages_dark: true,
            grid_view: true,
            sort: SortBy::Recent,
            yearly_goal: 12,
            daily_goal_min: 20,
            ui_scale: 1.0,
            folders: vec![],
            scan_on_start: true,
            page_zoom: 1.0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Stats {
    /// "YYYY-MM-DD" -> seconds read that day
    pub daily: BTreeMap<String, u64>,
    pub sessions: u64,
}

impl Stats {
    pub fn total(&self) -> u64 {
        self.daily.values().sum()
    }
    pub fn day(&self, key: &str) -> u64 {
        self.daily.get(key).copied().unwrap_or(0)
    }
    pub fn last_days(&self, n: i64) -> u64 {
        (0..n).map(|d| self.day(&util::day_key(d))).sum()
    }
    /// Consecutive days (ending today or yesterday) with reading activity.
    pub fn streak(&self) -> u32 {
        let mut start = 0;
        if self.day(&util::day_key(0)) < 60 {
            start = 1;
        }
        let mut n = 0;
        for d in start..3650 {
            if self.day(&util::day_key(d)) >= 60 {
                n += 1;
            } else {
                break;
            }
        }
        n
    }
    pub fn longest_streak(&self) -> u32 {
        let mut best = 0;
        let mut cur = 0;
        let mut prev: Option<chrono::NaiveDate> = None;
        for (k, v) in &self.daily {
            if *v < 60 {
                continue;
            }
            let Ok(d) = chrono::NaiveDate::parse_from_str(k, "%Y-%m-%d") else {
                continue;
            };
            cur = match prev {
                Some(p) if (d - p).num_days() == 1 => cur + 1,
                _ => 1,
            };
            best = best.max(cur);
            prev = Some(d);
        }
        best
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Library {
    pub books: Vec<Book>,
    pub collections: Vec<Collection>,
    pub settings: Settings,
    pub stats: Stats,
    pub next_id: u64,
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("reders")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("reders")
}

pub fn covers_dir() -> PathBuf {
    cache_dir().join("covers")
}

pub fn cover_path(id: &str) -> PathBuf {
    covers_dir().join(format!("{id}.png"))
}

impl Library {
    fn file() -> PathBuf {
        data_dir().join("library.json")
    }

    pub fn load() -> Self {
        let path = Self::file();
        match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("reders: library file is corrupt ({e}); backing it up");
                    let _ = std::fs::copy(&path, path.with_extension("json.bak"));
                    Library::default()
                }
            },
            Err(_) => Library::default(),
        }
    }

    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join("library.json.tmp");
        if let Ok(s) = serde_json::to_string(self) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, Self::file());
            }
        }
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn book(&self, id: &str) -> Option<&Book> {
        self.books.iter().find(|b| b.id == id)
    }

    pub fn book_mut(&mut self, id: &str) -> Option<&mut Book> {
        self.books.iter_mut().find(|b| b.id == id)
    }

    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for b in &self.books {
            for t in &b.tags {
                *m.entry(t.clone()).or_default() += 1;
            }
        }
        m.into_iter().collect()
    }

    pub fn add_reading_time(&mut self, book_id: &str, secs: u64) {
        if secs == 0 {
            return;
        }
        *self.stats.daily.entry(util::today()).or_default() += secs;
        if let Some(b) = self.book_mut(book_id) {
            b.reading_secs += secs;
        }
    }

    pub fn remove_book(&mut self, id: &str) {
        self.books.retain(|b| b.id != id);
        for c in &mut self.collections {
            c.books.retain(|b| b != id);
        }
        let _ = std::fs::remove_file(cover_path(id));
    }
}
