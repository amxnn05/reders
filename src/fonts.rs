//! Discovers good system fonts via fontconfig and registers them with egui.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

#[derive(Clone, Default)]
pub struct FontSet {
    pub ui: String,
    pub serif: String,
    pub sans: String,
    pub serif_italic: bool,
    pub sans_italic: bool,
}

/// Fonts shipped inside the Android app (there is no fontconfig there).
#[cfg(target_os = "android")]
const EMBEDDED: &[(&str, &[u8])] = &[
    ("AdwaitaSans-Regular.ttf", include_bytes!("../android/fonts/AdwaitaSans-Regular.ttf")),
    ("NotoSans-Regular.ttf", include_bytes!("../android/fonts/NotoSans-Regular.ttf")),
    ("NotoSans-Bold.ttf", include_bytes!("../android/fonts/NotoSans-Bold.ttf")),
    ("NotoSans-Italic.ttf", include_bytes!("../android/fonts/NotoSans-Italic.ttf")),
    ("NotoSerif-Regular.ttf", include_bytes!("../android/fonts/NotoSerif-Regular.ttf")),
    ("NotoSerif-Bold.ttf", include_bytes!("../android/fonts/NotoSerif-Bold.ttf")),
    ("NotoSerif-Italic.ttf", include_bytes!("../android/fonts/NotoSerif-Italic.ttf")),
];

#[cfg(target_os = "android")]
fn fc(pattern: &str) -> Option<(String, PathBuf)> {
    let (family, style) = pattern.split_once(':').unwrap_or((pattern, ""));
    let base = match family {
        "Adwaita Sans" => "AdwaitaSans",
        "Noto Sans" => "NotoSans",
        "Noto Serif" => "NotoSerif",
        _ => return None,
    };
    let style = match style {
        "bold" => "Bold",
        "italic" => "Italic",
        _ => "Regular",
    };
    let want = format!("{base}-{style}.ttf");
    let file = if EMBEDDED.iter().any(|(n, _)| *n == want) { want } else { format!("{base}-Regular.ttf") };
    Some((family.to_string(), PathBuf::from(file)))
}

fn read_font(path: &PathBuf) -> std::io::Result<Vec<u8>> {
    #[cfg(target_os = "android")]
    {
        let name = path.to_string_lossy();
        if let Some((_, b)) = EMBEDDED.iter().find(|(n, _)| *n == name) {
            return Ok(b.to_vec());
        }
    }
    std::fs::read(path)
}

#[cfg(not(target_os = "android"))]
fn fc(pattern: &str) -> Option<(String, PathBuf)> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}\t%{file}", pattern])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let (fam, file) = s.split_once('\t')?;
    let file = PathBuf::from(file.trim());
    if file.exists() {
        Some((fam.to_string(), file))
    } else {
        None
    }
}

struct Found {
    name: String,
    regular: PathBuf,
    bold: Option<PathBuf>,
    italic: Option<PathBuf>,
}

fn find(candidates: &[&str]) -> Option<Found> {
    for c in candidates {
        let Some((fam, regular)) = fc(c) else { continue };
        if !fam.to_lowercase().contains(&c.to_lowercase()) {
            continue;
        }
        let bold = fc(&format!("{c}:bold")).map(|f| f.1).filter(|f| f != &regular);
        let italic = fc(&format!("{c}:italic")).map(|f| f.1).filter(|f| f != &regular);
        return Some(Found {
            name: fam,
            regular,
            bold,
            italic,
        });
    }
    None
}

fn load(defs: &mut FontDefinitions, key: &str, path: &PathBuf) -> bool {
    match read_font(path) {
        Ok(bytes) => {
            defs.font_data
                .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
            true
        }
        Err(_) => false,
    }
}

pub fn install(ctx: &egui::Context) -> FontSet {
    let mut defs = FontDefinitions::default();
    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut set = FontSet::default();

    let family = |defs: &mut FontDefinitions, name: &str, keys: Vec<String>| {
        let mut list = keys;
        list.extend(fallback.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), list);
    };

    // UI sans
    let ui = find(&["Inter", "Geist", "Adwaita Sans", "Noto Sans", "Liberation Sans", "DejaVu Sans"]);
    let bold_fallback = find(&["Noto Sans", "Liberation Sans", "DejaVu Sans"]);
    let mut ui_keys = vec![];
    let mut ui_bold_keys = vec![];
    if let Some(f) = &ui {
        set.ui = f.name.clone();
        if load(&mut defs, "ui-r", &f.regular) {
            ui_keys.push("ui-r".to_string());
        }
        let bold = f.bold.clone().or_else(|| bold_fallback.as_ref().and_then(|b| b.bold.clone()));
        if let Some(b) = bold {
            if load(&mut defs, "ui-b", &b) {
                ui_bold_keys.push("ui-b".to_string());
            }
        }
    }
    if ui_bold_keys.is_empty() {
        ui_bold_keys = ui_keys.clone();
    }
    if let Some(p) = defs.families.get_mut(&FontFamily::Proportional) {
        for (i, k) in ui_keys.iter().enumerate() {
            p.insert(i, k.clone());
        }
    }
    family(&mut defs, "ui-bold", ui_bold_keys);

    // Reading serif
    let serif = find(&[
        "Literata", "Source Serif 4", "Merriweather", "Crimson Pro", "EB Garamond", "Libre Baskerville",
        "Noto Serif", "Liberation Serif", "DejaVu Serif",
    ]);
    let regs = |defs: &mut FontDefinitions, prefix: &str, f: &Option<Found>| -> (Vec<String>, Vec<String>, Vec<String>, bool) {
        let (mut r, mut b, mut i) = (vec![], vec![], vec![]);
        let mut has_italic = false;
        if let Some(f) = f {
            if load(defs, &format!("{prefix}-r"), &f.regular) {
                r.push(format!("{prefix}-r"));
            }
            if let Some(p) = &f.bold {
                if load(defs, &format!("{prefix}-b"), p) {
                    b.push(format!("{prefix}-b"));
                }
            }
            if let Some(p) = &f.italic {
                if load(defs, &format!("{prefix}-i"), p) {
                    i.push(format!("{prefix}-i"));
                    has_italic = true;
                }
            }
        }
        if b.is_empty() {
            b = r.clone();
        }
        if i.is_empty() {
            i = r.clone();
        }
        (r, b, i, has_italic)
    };
    let (r, b, i, it) = regs(&mut defs, "serif", &serif);
    set.serif = serif.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| "Default".into());
    set.serif_italic = it;
    family(&mut defs, "serif", r);
    family(&mut defs, "serif-bold", b);
    family(&mut defs, "serif-italic", i);

    let sans = find(&["Inter", "Noto Sans", "Liberation Sans", "DejaVu Sans"]);
    let (r, b, i, it) = regs(&mut defs, "sans", &sans);
    set.sans = sans.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| "Default".into());
    set.sans_italic = it;
    family(&mut defs, "sans", r);
    family(&mut defs, "sans-bold", b);
    family(&mut defs, "sans-italic", i);

    if let Some(m) = find(&["JetBrains Mono", "JetBrainsMono Nerd Font", "Iosevka", "Liberation Mono", "DejaVu Sans Mono"]) {
        if load(&mut defs, "mono-r", &m.regular) {
            let mut list = vec!["mono-r".to_string()];
            list.extend(mono_fallback);
            defs.families.insert(FontFamily::Monospace, list);
        }
    }

    ctx.set_fonts(defs);
    set
}

pub fn fam(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}
