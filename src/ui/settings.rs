use eframe::egui::{self, vec2, Align, FontId, Id, Layout, RichText, Sense, Ui};

use crate::app::App;
use crate::fonts::fam;
use crate::icons::Icon;
use crate::model::{self, ReaderFont, ThemePref};
use crate::theme::Palette;
use crate::util;
use crate::widgets;

fn card(ui: &mut Ui, pal: &Palette, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(title).font(FontId::new(18.0, fam("serif"))).color(pal.text));
    ui.add_space(8.0);
    egui::Frame::new()
        .fill(pal.surface)
        .stroke(egui::Stroke::new(1.0_f32, pal.border))
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            add(ui);
        });
    ui.add_space(26.0);
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    ui.label(RichText::new("Settings").font(FontId::new(30.0, fam("serif"))).color(pal.text));
    ui.label(RichText::new("Changes are saved automatically.").size(13.0).color(pal.dim));
    ui.add_space(20.0);
    let fonts = app.fonts.clone();
    let mut rescan = false;
    let mut add_folder = false;
    let mut remove_folder: Option<usize> = None;
    let mut restyle = false;

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(760.0));
        let s = &mut app.lib.settings;
        let mut changed = false;

        card(ui, &pal, "Appearance", |ui| {
            widgets::setting_row(ui, &pal, "Theme", "Pure black & white. Auto follows your system.", |ui| {
                let mut i = match s.theme {
                    ThemePref::Light => 0,
                    ThemePref::Dark => 1,
                    ThemePref::System => 2,
                };
                if widgets::segmented(ui, &pal, Id::new("set-theme"), &mut i, &["Light", "Dark", "Auto"], 220.0) {
                    s.theme = [ThemePref::Light, ThemePref::Dark, ThemePref::System][i];
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Interface scale", "Zoom the whole interface.", |ui| {
                let mut v = s.ui_scale;
                if ui.add(egui::Slider::new(&mut v, 0.8..=1.6).step_by(0.05).show_value(true)).drag_stopped() || (ui.input(|i| !i.pointer.any_down()) && (v - s.ui_scale).abs() > 0.001) {
                    s.ui_scale = v;
                    ctx.set_zoom_factor(v);
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Grayscale covers", "Keep the library strictly monochrome.", |ui| {
                if widgets::switch(ui, &pal, &mut s.grayscale_covers).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Reduce motion", "Turn off animations and transitions.", |ui| {
                if widgets::switch(ui, &pal, &mut s.reduced_motion).changed() {
                    util::REDUCED_MOTION.store(s.reduced_motion, std::sync::atomic::Ordering::Relaxed);
                    restyle = true;
                    changed = true;
                }
            });
        });

        card(ui, &pal, "Reading", |ui| {
            widgets::setting_row(ui, &pal, "Typeface", &format!("Serif uses {}, sans uses {}.", fonts.serif, fonts.sans), |ui| {
                let mut i = if s.reader_font == ReaderFont::Serif { 0 } else { 1 };
                if widgets::segmented(ui, &pal, Id::new("set-font"), &mut i, &["Serif", "Sans"], 160.0) {
                    s.reader_font = if i == 0 { ReaderFont::Serif } else { ReaderFont::Sans };
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Text size", "", |ui| {
                if ui.add(egui::Slider::new(&mut s.font_size, 12.0..=36.0).step_by(1.0)).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Line spacing", "", |ui| {
                if ui.add(egui::Slider::new(&mut s.line_spacing, 1.1..=2.4).step_by(0.05)).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Column width", "Comfortable reading is 60–75 characters per line.", |ui| {
                if ui.add(egui::Slider::new(&mut s.column_width, 420.0..=1100.0).step_by(10.0)).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Justify text", "", |ui| {
                if widgets::switch(ui, &pal, &mut s.justify).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Indent paragraphs", "Book-style first-line indents.", |ui| {
                if widgets::switch(ui, &pal, &mut s.indent).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Auto-hide toolbars", "Hide the reader chrome while you read.", |ui| {
                if widgets::switch(ui, &pal, &mut s.auto_hide_chrome).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Invert PDF pages in dark mode", "White text on black for scanned pages.", |ui| {
                if widgets::switch(ui, &pal, &mut s.invert_pages_dark).changed() {
                    changed = true;
                }
            });
        });

        card(ui, &pal, "Goals", |ui| {
            widgets::setting_row(ui, &pal, "Books per year", "", |ui| {
                if ui.add(egui::DragValue::new(&mut s.yearly_goal).range(1..=365).speed(0.2)).changed() {
                    changed = true;
                }
            });
            widgets::setting_row(ui, &pal, "Minutes per day", "", |ui| {
                if ui.add(egui::DragValue::new(&mut s.daily_goal_min).range(1..=600).speed(0.5)).changed() {
                    changed = true;
                }
            });
        });

        card(ui, &pal, "Library folders", |ui| {
            ui.label(RichText::new("Books in these folders are added automatically.").size(12.5).color(pal.dim));
            for (i, f) in s.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    crate::icons::paint(ui.painter(), r, Icon::Folder, pal.dim);
                    ui.label(RichText::new(f.display().to_string()).size(13.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(ui, &pal, Icon::Close, "Remove folder", false, 24.0).clicked() {
                            remove_folder = Some(i);
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, &pal, Some(Icon::Plus), "Add folder").clicked() {
                    add_folder = true;
                }
                if !s.folders.is_empty() && widgets::ghost_button(ui, &pal, Some(Icon::Search), "Scan now").clicked() {
                    rescan = true;
                }
            });
            widgets::setting_row(ui, &pal, "Scan on startup", "", |ui| {
                if widgets::switch(ui, &pal, &mut s.scan_on_start).changed() {
                    changed = true;
                }
            });
        });

        card(ui, &pal, "Keyboard", |ui| {
            let rows = [
                ("Ctrl K", "Quick find & commands"),
                ("Ctrl O", "Add books"),
                ("Ctrl F", "Search library / in book"),
                ("← →", "Previous / next chapter or page"),
                ("↑ ↓  ·  J K", "Scroll"),
                ("Space · Shift Space", "Page down / up (continues to next chapter)"),
                ("T · N · B", "Contents · notes · bookmark"),
                ("Ctrl + / −", "Text size or zoom"),
                ("D · F", "Toggle theme · fullscreen"),
                ("Esc", "Back"),
            ];
            egui::Grid::new("keys").spacing(vec2(30.0, 8.0)).show(ui, |ui| {
                for (k, d) in rows {
                    ui.label(RichText::new(k).font(FontId::new(13.0, fam("ui-bold"))));
                    ui.label(RichText::new(d).size(13.0).color(pal.dim));
                    ui.end_row();
                }
            });
        });

        card(ui, &pal, "About", |ui| {
            ui.label(RichText::new(format!("Reders {} · library stored in {}", env!("CARGO_PKG_VERSION"), model::data_dir().display())).size(12.5).color(pal.dim));
            ui.label(
                RichText::new(if cfg!(target_os = "android") { "PDF rendering uses PDFium." } else { "PDF rendering uses poppler (pdftoppm / pdftotext)." })
                    .size(12.5)
                    .color(pal.dim),
            );
        });
        if crate::platform::mobile() {
            ui.add_space(crate::ui::mobile::TAB_H);
        }

        if changed {
            app.dirty = true;
        }
    });

    if restyle {
        app.force_restyle();
    }
    if add_folder {
        app.pick(&ctx, crate::worker::Pick::LibraryFolder);
    }
    if let Some(i) = remove_folder {
        app.lib.settings.folders.remove(i);
        app.dirty = true;
    }
    if rescan {
        let f = app.lib.settings.folders.clone();
        app.import(&ctx, f, None);
    }
}
