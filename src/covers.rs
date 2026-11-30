//! Lazy, background-decoded cover textures with fade-in.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::model;

enum State {
    Loading,
    Ready(TextureHandle, f64),
    Missing,
}

pub struct CoverCache {
    map: HashMap<String, State>,
    req: Sender<(String, PathBuf, bool)>,
    res: Receiver<(String, Option<ColorImage>)>,
    pub gray: bool,
}

pub fn to_gray(img: &mut image::RgbaImage) {
    for px in img.pixels_mut() {
        let l = (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) as u8;
        px[0] = l;
        px[1] = l;
        px[2] = l;
    }
}

pub fn to_color_image(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

impl CoverCache {
    pub fn new(ctx: &egui::Context, gray: bool) -> Self {
        let (req_tx, req_rx) = channel::<(String, PathBuf, bool)>();
        let (res_tx, res_rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok((id, path, gray)) = req_rx.recv() {
                let img = image::open(&path).ok().map(|i| {
                    let mut i = i.to_rgba8();
                    if gray {
                        to_gray(&mut i);
                    }
                    to_color_image(&i)
                });
                if res_tx.send((id, img)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            map: HashMap::new(),
            req: req_tx,
            res: res_rx,
            gray,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        while let Ok((id, img)) = self.res.try_recv() {
            let st = match img {
                Some(img) => State::Ready(ctx.load_texture(format!("cover-{id}"), img, TextureOptions::LINEAR), now),
                None => State::Missing,
            };
            self.map.insert(id, st);
        }
    }

    /// Returns texture and fade-in alpha.
    pub fn get(&mut self, ctx: &egui::Context, id: &str, has_cover: bool) -> Option<(&TextureHandle, f32)> {
        if !has_cover {
            return None;
        }
        if !self.map.contains_key(id) {
            self.map.insert(id.to_string(), State::Loading);
            let _ = self.req.send((id.to_string(), model::cover_path(id), self.gray));
            return None;
        }
        match self.map.get(id) {
            Some(State::Ready(t, at)) => {
                let now = ctx.input(|i| i.time);
                let a = crate::util::progress_since(now, *at, 0.4);
                if a < 1.0 {
                    ctx.request_repaint();
                }
                Some((t, a))
            }
            _ => None,
        }
    }

    pub fn invalidate(&mut self, id: &str) {
        self.map.remove(id);
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn set_gray(&mut self, gray: bool) {
        if self.gray != gray {
            self.gray = gray;
            self.clear();
        }
    }

    #[allow(dead_code)]
    pub fn is_missing(&self, id: &str) -> bool {
        matches!(self.map.get(id), Some(State::Missing))
    }
}

/// Save a cover thumbnail to the cache. Returns true on success.
pub fn save_cover(id: &str, bytes: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else { return false };
    let img = if img.width() > 480 {
        img.resize(480, u32::MAX, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let _ = std::fs::create_dir_all(model::covers_dir());
    img.to_rgba8().save(model::cover_path(id)).is_ok()
}
