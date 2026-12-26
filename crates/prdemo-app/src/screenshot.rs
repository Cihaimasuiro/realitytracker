//! One-frame PNG screenshot capture for visual verification (`shots` feature).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, ScreenshotCallback, ViewportCommand};

const SETTLE_FRAMES: u32 = 12;

pub struct ScreenshotCapture {
    path: PathBuf,
    frames: u32,
    saved: Arc<AtomicBool>,
}

impl ScreenshotCapture {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            frames: 0,
            saved: Arc::default(),
        }
    }

    pub fn tick(&mut self, ctx: &Context, ready: bool) {
        ctx.request_repaint();
        if !ready {
            return;
        }
        self.frames += 1;
        if self.frames == SETTLE_FRAMES {
            let path = self.path.clone();
            let saved = Arc::clone(&self.saved);
            let cb = ScreenshotCallback::new(move |image| {
                if let Err(err) = write_png(&path, &image) {
                    eprintln!("screenshot write error: {err}");
                }
                saved.store(true, Ordering::Release);
            });
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(cb));
        }
        if self.saved.load(Ordering::Acquire) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

fn push_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let check = crc32(&png[start..]);
    png.extend_from_slice(&check.to_be_bytes());
}

fn write_png(path: &Path, image: &ColorImage) -> io::Result<()> {
    let [width, height] = image.resolution();
    let mut rows = Vec::with_capacity(height * (width * 3 + 1));
    for row in image.pixels().chunks(width.max(1)) {
        rows.push(0);
        rows.extend(row.iter().flat_map(|p| [p.r(), p.g(), p.b()]));
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(
        &mut png,
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6),
    );
    push_chunk(&mut png, b"IEND", &[]);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, png)
}
