//! HD sprite atlas, PR:BF2 v1.9.0.1 asset catalog, and lazy on-demand map image loader.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod maps;

use std::io::Cursor;

use thiserror::Error;

pub use catalog::{AssetCatalog, AtlasRect, MapAssetEntry, ResolvedVehicleMeta, VehicleAssetEntry};
#[cfg(target_arch = "wasm32")]
pub use maps::fetch_map_image;
#[cfg(not(target_arch = "wasm32"))]
pub use maps::{LayeredMapLoader, MapLoader};

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("manifest JSON parse failed: {0}")]
    ManifestParse(String),
    #[error("image decode failed: {0}")]
    ImageDecode(String),
    #[error("map image not found for '{map_name}'")]
    MapNotFound { map_name: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("network fetch failed: {0}")]
    Fetch(String),
}

/// Decoded RGBA8 texture buffer ready for GPU upload.
#[derive(Debug, Clone)]
pub struct RgbaTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Auto-detects WebP (`RIFF....WEBP`) or PNG (`\x89PNG`) and decodes to RGBA8.
pub fn decode_map_image(bytes: &[u8]) -> Result<RgbaTexture, AssetError> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes)
    } else if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        decode_png(bytes)
    } else {
        Err(AssetError::ImageDecode(
            "unsupported image magic (expected WebP or PNG)".to_owned(),
        ))
    }
}

/// Decodes a WebP image (RGB or RGBA) into RGBA8 using pure-Rust `image-webp`.
pub fn decode_webp(bytes: &[u8]) -> Result<RgbaTexture, AssetError> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes))
        .map_err(|e| AssetError::ImageDecode(format!("webp header: {e}")))?;
    let (width, height) = decoder.dimensions();
    let has_alpha = decoder.has_alpha();
    let buf_size = decoder
        .output_buffer_size()
        .ok_or_else(|| AssetError::ImageDecode("webp output buffer overflow".to_owned()))?;
    let mut raw = vec![0u8; buf_size];
    decoder
        .read_image(&mut raw)
        .map_err(|e| AssetError::ImageDecode(format!("webp decode: {e}")))?;

    let rgba = if has_alpha {
        raw
    } else {
        let mut out = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for &[r, g, b] in raw.as_chunks::<3>().0 {
            out.extend_from_slice(&[r, g, b, 255]);
        }
        out
    };
    Ok(RgbaTexture {
        width,
        height,
        rgba,
    })
}

/// Decodes a PNG image into RGBA8.
pub fn decode_png(bytes: &[u8]) -> Result<RgbaTexture, AssetError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| AssetError::ImageDecode(format!("png header: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| AssetError::ImageDecode(format!("png frame: {e}")))?;
    buf.truncate(info.buffer_size());

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &[r, g, b] in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &[g, a] in buf.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &g in &buf {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => {
            return Err(AssetError::ImageDecode(format!(
                "unsupported png color type {other:?}"
            )));
        }
    };

    Ok(RgbaTexture {
        width: info.width,
        height: info.height,
        rgba,
    })
}
