//! Pure-Rust DDS (DXT1/DXT3/DXT5/BGRA/BGR), TGA (raw + RLE 24/32-bit), and PNG decoders
//! plus crisp box-downsampling for faction banners.

use std::io::Cursor;

#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbaImage {
    pub fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; (width as usize) * (height as usize) * 4],
        }
    }

    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Self {
        let mut out = Self::empty(w, h);
        for row in 0..h {
            let sy = y + row;
            if sy >= self.height {
                break;
            }
            for col in 0..w {
                let sx = x + col;
                if sx >= self.width {
                    break;
                }
                let src = ((sy * self.width + sx) * 4) as usize;
                let dst = ((row * w + col) * 4) as usize;
                out.data[dst..dst + 4].copy_from_slice(&self.data[src..src + 4]);
            }
        }
        out
    }

    pub fn blit(&mut self, src: &Self, dst_x: u32, dst_y: u32) {
        for row in 0..src.height {
            let ty = dst_y + row;
            if ty >= self.height {
                break;
            }
            let src_start = (row * src.width * 4) as usize;
            let dst_start = ((ty * self.width + dst_x) * 4) as usize;
            let copy_w = src.width.min(self.width.saturating_sub(dst_x)) as usize * 4;
            self.data[dst_start..dst_start + copy_w]
                .copy_from_slice(&src.data[src_start..src_start + copy_w]);
        }
    }

    /// Area-averaged downsample for crisp scaled UI banners (e.g., 228x128 -> 76x42).
    pub fn resize_area(&self, new_w: u32, new_h: u32) -> Self {
        let mut out = Self::empty(new_w, new_h);
        let scale_x = self.width as f32 / new_w as f32;
        let scale_y = self.height as f32 / new_h as f32;
        for dy in 0..new_h {
            let y0 = (dy as f32 * scale_y).floor() as u32;
            let y1 = (((dy + 1) as f32 * scale_y).ceil() as u32)
                .min(self.height)
                .max(y0 + 1);
            for dx in 0..new_w {
                let x0 = (dx as f32 * scale_x).floor() as u32;
                let x1 = (((dx + 1) as f32 * scale_x).ceil() as u32)
                    .min(self.width)
                    .max(x0 + 1);
                let mut acc = [0u32; 4];
                let mut count = 0u32;
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let i = ((sy * self.width + sx) * 4) as usize;
                        acc[0] += u32::from(self.data[i]);
                        acc[1] += u32::from(self.data[i + 1]);
                        acc[2] += u32::from(self.data[i + 2]);
                        acc[3] += u32::from(self.data[i + 3]);
                        count += 1;
                    }
                }
                let o = ((dy * new_w + dx) * 4) as usize;
                let c = count.max(1);
                out.data[o] = (acc[0] / c) as u8;
                out.data[o + 1] = (acc[1] / c) as u8;
                out.data[o + 2] = (acc[2] / c) as u8;
                out.data[o + 3] = (acc[3] / c) as u8;
            }
        }
        out
    }

    pub fn to_rgb_bytes(&self) -> Vec<u8> {
        let mut rgb = Vec::with_capacity((self.width * self.height * 3) as usize);
        for &[r, g, b, _] in self.data.as_chunks::<4>().0 {
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
        rgb
    }
}

pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("png info: {e}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png frame: {e}"))?;
    buf.truncate(info.buffer_size());

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &[r, g, b] in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &[g, a] in buf.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in &buf {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => return Err(format!("unsupported png color type {other:?}")),
    };
    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        data: rgba,
    })
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, img.width, img.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Best);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(&img.data)
            .map_err(|e| format!("png data: {e}"))?;
    }
    Ok(out)
}

pub fn decode_dds(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 128 || &bytes[0..4] != b"DDS " {
        return Err("invalid DDS magic".to_owned());
    }
    let height = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let width = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    let pf_flags = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    let fourcc = &bytes[84..88];
    let bpp = u32::from_le_bytes(bytes[88..92].try_into().unwrap());
    let r_mask = u32::from_le_bytes(bytes[92..96].try_into().unwrap());
    let g_mask = u32::from_le_bytes(bytes[96..100].try_into().unwrap());
    let b_mask = u32::from_le_bytes(bytes[100..104].try_into().unwrap());
    let a_mask = u32::from_le_bytes(bytes[104..108].try_into().unwrap());
    let payload = &bytes[128..];

    if (pf_flags & 0x4) != 0 {
        match fourcc {
            b"DXT1" => decode_dxt1(width, height, payload),
            b"DXT3" => decode_dxt3(width, height, payload),
            b"DXT5" => decode_dxt5(width, height, payload),
            other => Err(format!("unsupported DDS FourCC {other:?}")),
        }
    } else if bpp == 32 {
        let mut out = RgbaImage::empty(width, height);
        let pixels = (width as usize) * (height as usize);
        if payload.len() < pixels * 4 {
            return Err("truncated 32-bit DDS".to_owned());
        }
        let r_shift = r_mask.trailing_zeros();
        let g_shift = g_mask.trailing_zeros();
        let b_shift = b_mask.trailing_zeros();
        let a_shift = a_mask.trailing_zeros();
        for i in 0..pixels {
            let v = u32::from_le_bytes(payload[i * 4..i * 4 + 4].try_into().unwrap());
            out.data[i * 4] = if r_mask != 0 {
                ((v & r_mask) >> r_shift) as u8
            } else {
                0
            };
            out.data[i * 4 + 1] = if g_mask != 0 {
                ((v & g_mask) >> g_shift) as u8
            } else {
                0
            };
            out.data[i * 4 + 2] = if b_mask != 0 {
                ((v & b_mask) >> b_shift) as u8
            } else {
                0
            };
            out.data[i * 4 + 3] = if a_mask != 0 {
                ((v & a_mask) >> a_shift) as u8
            } else {
                255
            };
        }
        Ok(out)
    } else if bpp == 24 {
        let mut out = RgbaImage::empty(width, height);
        let pixels = (width as usize) * (height as usize);
        if payload.len() < pixels * 3 {
            return Err("truncated 24-bit DDS".to_owned());
        }
        for i in 0..pixels {
            out.data[i * 4] = payload[i * 3 + 2];
            out.data[i * 4 + 1] = payload[i * 3 + 1];
            out.data[i * 4 + 2] = payload[i * 3];
            out.data[i * 4 + 3] = 255;
        }
        Ok(out)
    } else {
        Err(format!("unsupported uncompressed DDS bpp={bpp}"))
    }
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = (((c >> 11) & 31) as u32 * 255 / 31) as u8;
    let g = (((c >> 5) & 63) as u32 * 255 / 63) as u8;
    let b = ((c & 31) as u32 * 255 / 31) as u8;
    [r, g, b]
}

fn decode_dxt1(width: u32, height: u32, payload: &[u8]) -> Result<RgbaImage, String> {
    let mut out = RgbaImage::empty(width, height);
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 8;
            if off + 8 > payload.len() {
                return Err("truncated DXT1".to_owned());
            }
            let c0 = u16::from_le_bytes([payload[off], payload[off + 1]]);
            let c1 = u16::from_le_bytes([payload[off + 2], payload[off + 3]]);
            let bits = u32::from_le_bytes(payload[off + 4..off + 8].try_into().unwrap());
            let p0 = rgb565(c0);
            let p1 = rgb565(c1);
            let palette: [[u8; 4]; 4] = if c0 > c1 {
                [
                    [p0[0], p0[1], p0[2], 255],
                    [p1[0], p1[1], p1[2], 255],
                    [
                        ((2 * u16::from(p0[0]) + u16::from(p1[0])) / 3) as u8,
                        ((2 * u16::from(p0[1]) + u16::from(p1[1])) / 3) as u8,
                        ((2 * u16::from(p0[2]) + u16::from(p1[2])) / 3) as u8,
                        255,
                    ],
                    [
                        ((u16::from(p0[0]) + 2 * u16::from(p1[0])) / 3) as u8,
                        ((u16::from(p0[1]) + 2 * u16::from(p1[1])) / 3) as u8,
                        ((u16::from(p0[2]) + 2 * u16::from(p1[2])) / 3) as u8,
                        255,
                    ],
                ]
            } else {
                [
                    [p0[0], p0[1], p0[2], 255],
                    [p1[0], p1[1], p1[2], 255],
                    [
                        ((u16::from(p0[0]) + u16::from(p1[0])) / 2) as u8,
                        ((u16::from(p0[1]) + u16::from(p1[1])) / 2) as u8,
                        ((u16::from(p0[2]) + u16::from(p1[2])) / 2) as u8,
                        255,
                    ],
                    [0, 0, 0, 0],
                ]
            };
            for ly in 0..4usize {
                let py = by * 4 + ly;
                if py >= height as usize {
                    continue;
                }
                for lx in 0..4usize {
                    let px = bx * 4 + lx;
                    if px >= width as usize {
                        continue;
                    }
                    let code = ((bits >> (2 * (ly * 4 + lx))) & 3) as usize;
                    let dst = (py * width as usize + px) * 4;
                    out.data[dst..dst + 4].copy_from_slice(&palette[code]);
                }
            }
        }
    }
    Ok(out)
}

fn decode_dxt3(width: u32, height: u32, payload: &[u8]) -> Result<RgbaImage, String> {
    let mut out = RgbaImage::empty(width, height);
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            if off + 16 > payload.len() {
                return Err("truncated DXT3".to_owned());
            }
            let alpha_bits = u64::from_le_bytes(payload[off..off + 8].try_into().unwrap());
            let c0 = u16::from_le_bytes([payload[off + 8], payload[off + 9]]);
            let c1 = u16::from_le_bytes([payload[off + 10], payload[off + 11]]);
            let cbits = u32::from_le_bytes(payload[off + 12..off + 16].try_into().unwrap());
            let p0 = rgb565(c0);
            let p1 = rgb565(c1);
            let palette = [
                p0,
                p1,
                [
                    ((2 * u16::from(p0[0]) + u16::from(p1[0])) / 3) as u8,
                    ((2 * u16::from(p0[1]) + u16::from(p1[1])) / 3) as u8,
                    ((2 * u16::from(p0[2]) + u16::from(p1[2])) / 3) as u8,
                ],
                [
                    ((u16::from(p0[0]) + 2 * u16::from(p1[0])) / 3) as u8,
                    ((u16::from(p0[1]) + 2 * u16::from(p1[1])) / 3) as u8,
                    ((u16::from(p0[2]) + 2 * u16::from(p1[2])) / 3) as u8,
                ],
            ];
            for ly in 0..4usize {
                let py = by * 4 + ly;
                if py >= height as usize {
                    continue;
                }
                for lx in 0..4usize {
                    let px = bx * 4 + lx;
                    if px >= width as usize {
                        continue;
                    }
                    let idx = ly * 4 + lx;
                    let code = ((cbits >> (2 * idx)) & 3) as usize;
                    let a4 = ((alpha_bits >> (4 * idx)) & 0xF) as u8;
                    let a = (a4 << 4) | a4;
                    let dst = (py * width as usize + px) * 4;
                    out.data[dst] = palette[code][0];
                    out.data[dst + 1] = palette[code][1];
                    out.data[dst + 2] = palette[code][2];
                    out.data[dst + 3] = a;
                }
            }
        }
    }
    Ok(out)
}

fn decode_dxt5(width: u32, height: u32, payload: &[u8]) -> Result<RgbaImage, String> {
    let mut out = RgbaImage::empty(width, height);
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            if off + 16 > payload.len() {
                return Err("truncated DXT5".to_owned());
            }
            let a0 = payload[off];
            let a1 = payload[off + 1];
            let mut a_lut = [0u8; 8];
            a_lut[0] = a0;
            a_lut[1] = a1;
            if a0 > a1 {
                for i in 1..7usize {
                    a_lut[i + 1] =
                        (((7 - i) as u16 * u16::from(a0) + i as u16 * u16::from(a1)) / 7) as u8;
                }
            } else {
                for i in 1..5usize {
                    a_lut[i + 1] =
                        (((5 - i) as u16 * u16::from(a0) + i as u16 * u16::from(a1)) / 5) as u8;
                }
                a_lut[6] = 0;
                a_lut[7] = 255;
            }
            let mut abits: u64 = 0;
            for i in 0..6usize {
                abits |= u64::from(payload[off + 2 + i]) << (8 * i);
            }

            let c0 = u16::from_le_bytes([payload[off + 8], payload[off + 9]]);
            let c1 = u16::from_le_bytes([payload[off + 10], payload[off + 11]]);
            let cbits = u32::from_le_bytes(payload[off + 12..off + 16].try_into().unwrap());
            let p0 = rgb565(c0);
            let p1 = rgb565(c1);
            let palette = [
                p0,
                p1,
                [
                    ((2 * u16::from(p0[0]) + u16::from(p1[0])) / 3) as u8,
                    ((2 * u16::from(p0[1]) + u16::from(p1[1])) / 3) as u8,
                    ((2 * u16::from(p0[2]) + u16::from(p1[2])) / 3) as u8,
                ],
                [
                    ((u16::from(p0[0]) + 2 * u16::from(p1[0])) / 3) as u8,
                    ((u16::from(p0[1]) + 2 * u16::from(p1[1])) / 3) as u8,
                    ((u16::from(p0[2]) + 2 * u16::from(p1[2])) / 3) as u8,
                ],
            ];
            for ly in 0..4usize {
                let py = by * 4 + ly;
                if py >= height as usize {
                    continue;
                }
                for lx in 0..4usize {
                    let px = bx * 4 + lx;
                    if px >= width as usize {
                        continue;
                    }
                    let idx = ly * 4 + lx;
                    let code = ((cbits >> (2 * idx)) & 3) as usize;
                    let acode = ((abits >> (3 * idx)) & 7) as usize;
                    let dst = (py * width as usize + px) * 4;
                    out.data[dst] = palette[code][0];
                    out.data[dst + 1] = palette[code][1];
                    out.data[dst + 2] = palette[code][2];
                    out.data[dst + 3] = a_lut[acode];
                }
            }
        }
    }
    Ok(out)
}

pub fn decode_tga(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 18 {
        return Err("truncated TGA header".to_owned());
    }
    let id_len = bytes[0] as usize;
    let color_map_type = bytes[1];
    let img_type = bytes[2];
    let cm_len = u16::from_le_bytes([bytes[5], bytes[6]]) as usize;
    let cm_bits = bytes[7] as usize;
    let width = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let height = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
    let bpp = bytes[16] as usize;
    let desc = bytes[17];
    let top_origin = (desc & 0x20) != 0;

    if color_map_type != 0 || !matches!(bpp, 24 | 32) {
        return Err(format!("unsupported TGA format type={img_type} bpp={bpp}"));
    }
    let bpp_bytes = bpp / 8;
    let cm_bytes = if color_map_type == 1 {
        cm_len * cm_bits.div_ceil(8)
    } else {
        0
    };
    let mut pos = 18 + id_len + cm_bytes;
    let total_px = (width as usize) * (height as usize);
    let mut pixels = Vec::with_capacity(total_px * 4);

    let read_px = |b: &[u8]| -> [u8; 4] {
        if bpp_bytes == 4 {
            [b[2], b[1], b[0], b[3]]
        } else {
            [b[2], b[1], b[0], 255]
        }
    };

    match img_type {
        2 => {
            if pos + total_px * bpp_bytes > bytes.len() {
                return Err("truncated uncompressed TGA".to_owned());
            }
            for _ in 0..total_px {
                pixels.extend_from_slice(&read_px(&bytes[pos..pos + bpp_bytes]));
                pos += bpp_bytes;
            }
        }
        10 => {
            while pixels.len() < total_px * 4 && pos < bytes.len() {
                let hdr = bytes[pos];
                pos += 1;
                let count = usize::from((hdr & 0x7F) + 1);
                if (hdr & 0x80) != 0 {
                    if pos + bpp_bytes > bytes.len() {
                        break;
                    }
                    let px = read_px(&bytes[pos..pos + bpp_bytes]);
                    pos += bpp_bytes;
                    for _ in 0..count {
                        if pixels.len() >= total_px * 4 {
                            break;
                        }
                        pixels.extend_from_slice(&px);
                    }
                } else {
                    for _ in 0..count {
                        if pos + bpp_bytes > bytes.len() || pixels.len() >= total_px * 4 {
                            break;
                        }
                        pixels.extend_from_slice(&read_px(&bytes[pos..pos + bpp_bytes]));
                        pos += bpp_bytes;
                    }
                }
            }
        }
        _ => return Err(format!("unsupported TGA image type {img_type}")),
    }

    let mut out = RgbaImage::empty(width, height);
    let row_bytes = (width as usize) * 4;
    for y in 0..height as usize {
        let dst_y = if top_origin {
            y
        } else {
            (height as usize) - 1 - y
        };
        let src_off = y * row_bytes;
        let dst_off = dst_y * row_bytes;
        if src_off + row_bytes <= pixels.len() {
            out.data[dst_off..dst_off + row_bytes]
                .copy_from_slice(&pixels[src_off..src_off + row_bytes]);
        }
    }
    Ok(out)
}

pub fn decode_any(path_lower: &str, bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() >= 4 && &bytes[0..4] == b"DDS " {
        decode_dds(bytes)
    } else if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        decode_png(bytes)
    } else if path_lower.ends_with(".tga") {
        decode_tga(bytes)
    } else {
        Err(format!("unsupported image magic/extension: {path_lower}"))
    }
}
