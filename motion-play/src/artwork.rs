//! Cover art and icons: decoded on background threads, shrunk to the size
//! they're drawn at, then handed to the GPU. The UI asks every frame and gets
//! the picture once it's ready (and fades it in). Only cards on screen ask,
//! and textures nobody has drawn for a while are dropped again, so a library
//! of hundreds of games stays light on memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const WORKERS: usize = 3;
const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;
/// Keep at most this many pictures before dropping ones not drawn recently.
const KEEP: usize = 160;
/// ...and drop those not drawn for this many seconds.
const UNUSED_SECS: f64 = 20.0;

/// Smooth when drawn smaller than the image (mipmaps), and when scaled up.
pub fn texture_options() -> TextureOptions {
    TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

pub enum Art {
    Loading,
    /// The texture and when it became ready (for fading it in).
    Ready(TextureHandle, f64),
    Failed,
}

#[derive(Clone)]
enum Job {
    /// An image file, shrunk to fit in (w, h) pixels.
    Image { key: String, path: PathBuf, w: u32, h: u32 },
    /// The icon Windows shows for a file (an exe's own icon, a shortcut's target's).
    Icon { key: String, path: PathBuf, size: u32 },
    /// A picture on the web (artwork picker thumbnails), cached on disk.
    Remote { key: String, url: String, w: u32, h: u32 },
}

struct Done {
    key: String,
    image: Option<ColorImage>,
}

enum State {
    Loading,
    Ready(TextureHandle, f64),
    Failed,
}

struct Slot {
    state: State,
    last_used: f64,
}

pub struct Artwork {
    slots: HashMap<String, Slot>,
    jobs: Sender<Job>,
    done: Receiver<Done>,
    now: f64,
}

impl Artwork {
    pub fn new(ctx: &egui::Context) -> Self {
        let (job_tx, job_rx) = channel::<Job>();
        let (done_tx, done_rx) = channel::<Done>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..WORKERS {
            let job_rx = job_rx.clone();
            let done_tx = done_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                crate::shellicon::init_thread();
                loop {
                    let job = match job_rx.lock().unwrap().recv() {
                        Ok(job) => job,
                        Err(_) => return,
                    };
                    let (key, image) = match job {
                        Job::Image { key, path, w, h } => (key, load_image(&path, w, h)),
                        Job::Icon { key, path, size } => {
                            // Windows' icon reader sometimes fails when several run at
                            // once (busy at start-up): try a few times before giving up.
                            let mut icon = None;
                            for attempt in 0..4 {
                                icon = crate::shellicon::file_icon(&path, size);
                                if icon.is_some() || !path.exists() {
                                    break;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(150 * (attempt + 1)));
                            }
                            (key, icon)
                        }
                        Job::Remote { key, url, w, h } => {
                            let file = crate::paths::cache_dir().join("thumbs").join(crate::metadata::cache_name(&url));
                            let ok = file.is_file() || crate::net::download_image(&url, &file).is_ok();
                            (key, if ok { load_image(&file, w, h) } else { None })
                        }
                    };
                    if done_tx.send(Done { key, image }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self {
            slots: HashMap::new(),
            jobs: job_tx,
            done: done_rx,
            now: 0.0,
        }
    }

    /// Picks up finished pictures and lets go of unused ones. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.now = ctx.input(|i| i.time);
        while let Ok(done) = self.done.try_recv() {
            let Some(slot) = self.slots.get_mut(&done.key) else { continue };
            slot.state = match done.image {
                Some(image) => State::Ready(ctx.load_texture(&done.key, image, texture_options()), self.now),
                None => State::Failed,
            };
        }
        if self.slots.len() > KEEP {
            let cutoff = self.now - UNUSED_SECS;
            self.slots.retain(|_, s| s.last_used >= cutoff || matches!(s.state, State::Loading));
        }
    }

    /// An image file, shrunk to fit in `w` x `h` pixels.
    pub fn image(&mut self, path: &Path, w: u32, h: u32) -> Art {
        // Sizes are rounded up so small layout changes reuse the same texture.
        let (w, h) = (round_up(w), round_up(h));
        let key = format!("img|{w}x{h}|{}", path.display());
        self.get(key.clone(), || Job::Image { key, path: path.to_path_buf(), w, h })
    }

    /// A picture from the web, shrunk to fit in `w` x `h` pixels.
    pub fn remote(&mut self, url: &str, w: u32, h: u32) -> Art {
        let (w, h) = (round_up(w), round_up(h));
        let key = format!("web|{w}x{h}|{url}");
        self.get(key.clone(), || Job::Remote { key, url: url.to_string(), w, h })
    }

    /// The icon Windows shows for a file, about `size` pixels.
    pub fn icon(&mut self, path: &Path, size: u32) -> Art {
        let key = format!("icon|{size}|{}", path.display());
        self.get(key.clone(), || Job::Icon { key, path: path.to_path_buf(), size })
    }

    fn get(&mut self, key: String, job: impl FnOnce() -> Job) -> Art {
        let now = self.now;
        match self.slots.get_mut(&key) {
            Some(slot) => {
                slot.last_used = now;
                match &slot.state {
                    State::Ready(tex, since) => Art::Ready(tex.clone(), *since),
                    State::Loading => Art::Loading,
                    State::Failed => Art::Failed,
                }
            }
            None => {
                self.slots.insert(key, Slot { state: State::Loading, last_used: now });
                let _ = self.jobs.send(job());
                Art::Loading
            }
        }
    }

    /// Forget everything loaded from `path` (its file changed).
    pub fn forget(&mut self, path: &Path) {
        let suffix = format!("|{}", path.display());
        self.slots.retain(|k, _| !k.ends_with(&suffix));
    }
}

fn round_up(v: u32) -> u32 {
    v.max(16).div_ceil(32) * 32
}

fn load_image(path: &Path, w: u32, h: u32) -> Option<ColorImage> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?;
    // Shrink so the picture still covers a w x h box (the card crops the rest).
    let scale = (w as f32 / img.width() as f32).max(h as f32 / img.height() as f32);
    if scale < 1.0 {
        let nw = ((img.width() as f32 * scale).ceil() as u32).max(1);
        let nh = ((img.height() as f32 * scale).ceil() as u32).max(1);
        img = img.resize_exact(nw, nh, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_up_in_steps() {
        assert_eq!(round_up(1), 32);
        assert_eq!(round_up(200), 224);
        assert_eq!(round_up(224), 224);
    }

    #[test]
    fn images_shrink_to_cover_the_box() {
        let dir = std::env::temp_dir().join(format!("motionplay-art-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cover.png");
        image::RgbaImage::from_pixel(600, 900, image::Rgba([10, 20, 30, 255])).save(&file).unwrap();
        let img = load_image(&file, 200, 200).unwrap();
        assert_eq!(img.size, [200, 300]);
        // Smaller than the box: left as it is.
        let img = load_image(&file, 1000, 1000).unwrap();
        assert_eq!(img.size, [600, 900]);
        assert!(load_image(&dir.join("missing.png"), 10, 10).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
