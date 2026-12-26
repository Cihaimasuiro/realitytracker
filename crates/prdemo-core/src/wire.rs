//! Low-level bounds-checked binary readers and compression envelope detection.

use std::borrow::Cow;
use std::io::Read;

use flate2::read::{GzDecoder, ZlibDecoder};
use thiserror::Error;

/// Errors returned when a `.PRdemo` buffer cannot be parsed at all.
#[derive(Debug, Error)]
pub enum ParseError {
    /// Input buffer was empty.
    #[error("empty .PRdemo input")]
    EmptyInput,
    /// Decompression failed before producing any usable payload bytes.
    #[error("failed to decompress {kind:?} stream: {message}")]
    Decompression {
        kind: CompressionKind,
        message: String,
    },
    /// Stream contained no `SERVERDETAILS (0x00)` message.
    #[error("missing SERVERDETAILS (0x00) header message")]
    MissingServerDetails,
    /// `SERVERDETAILS (0x00)` header was truncated or invalid.
    #[error("malformed SERVERDETAILS header: {0}")]
    MalformedServerDetails(String),
    /// Internal reader reached end of slice unexpectedly.
    #[error(
        "unexpected end of buffer at offset {offset} (needed {needed}, remaining {remaining})"
    )]
    UnexpectedEof {
        offset: usize,
        needed: usize,
        remaining: usize,
    },
}

/// Detected container compression format of a `.PRdemo` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionKind {
    /// Uncompressed binary frame stream (e.g. `.PRdemo.incomplete`).
    Raw,
    /// RFC 1950 zlib stream (standard finished `.PRdemo` output from `zlib.compressobj()`).
    Zlib,
    /// RFC 1952 gzip stream.
    Gzip,
}

/// Result of inspecting and (if needed) inflating a `.PRdemo` buffer.
#[derive(Debug)]
pub struct DecompressedStream<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub kind: CompressionKind,
    /// `true` if decompression hit an unexpected EOF after producing partial usable bytes.
    pub truncated: bool,
}

/// Returns `true` if `bytes` starts with a valid RFC 1950 zlib header.
///
/// Covers all compression levels (`0x78 0x01`, `0x78 0x5E`, `0x78 0x9C`, `0x78 0xDA`)
/// and valid deflate window sizes, fixing legacy JS's hardcoded `0x78 0x9C`-only check.
#[must_use]
pub fn is_zlib_header(bytes: &[u8]) -> bool {
    if bytes.len() < 2 {
        return false;
    }
    let cmf = bytes[0];
    let flg = bytes[1];
    let cm = cmf & 0x0F;
    let cinfo = cmf >> 4;
    let check = ((u16::from(cmf) << 8) | u16::from(flg)) % 31;
    cm == 8 && cinfo <= 7 && check == 0
}

/// Returns `true` if `bytes` starts with a valid RFC 1952 gzip magic header (`0x1F 0x8B`).
#[must_use]
pub fn is_gzip_header(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == 0x1F && bytes[1] == 0x8B
}

/// Auto-detects zlib, gzip, or raw uncompressed `.PRdemo` streams and inflates if compressed.
///
/// Tolerates truncated trailing deflate streams gracefully whenever at least one
/// decompressed chunk was recovered.
pub fn decompress_if_needed(bytes: &[u8]) -> Result<DecompressedStream<'_>, ParseError> {
    if bytes.is_empty() {
        return Err(ParseError::EmptyInput);
    }

    if is_gzip_header(bytes) {
        let (out, truncated) = read_lenient(GzDecoder::new(bytes), CompressionKind::Gzip)?;
        return Ok(DecompressedStream {
            bytes: Cow::Owned(out),
            kind: CompressionKind::Gzip,
            truncated,
        });
    }

    if is_zlib_header(bytes) {
        match read_lenient(ZlibDecoder::new(bytes), CompressionKind::Zlib) {
            Ok((out, truncated)) => {
                return Ok(DecompressedStream {
                    bytes: Cow::Owned(out),
                    kind: CompressionKind::Zlib,
                    truncated,
                });
            }
            Err(err) => {
                // Edge case: a raw uncompressed stream could theoretically start with a
                // 2-byte frame length whose bytes happen to satisfy RFC 1950 checksum mod 31.
                // If byte 2 is opcode 0x00 (SERVERDETAILS) and frame length fits the buffer,
                // fall back to treating the buffer as raw uncompressed.
                let raw_len = usize::from(u16::from_le_bytes([bytes[0], bytes[1]]));
                if bytes.len() >= 2 + raw_len && raw_len >= 1 && bytes[2] == 0x00 {
                    return Ok(DecompressedStream {
                        bytes: Cow::Borrowed(bytes),
                        kind: CompressionKind::Raw,
                        truncated: false,
                    });
                }
                return Err(err);
            }
        }
    }

    Ok(DecompressedStream {
        bytes: Cow::Borrowed(bytes),
        kind: CompressionKind::Raw,
        truncated: false,
    })
}

fn read_lenient<R: Read>(
    mut reader: R,
    kind: CompressionKind,
) -> Result<(Vec<u8>, bool), ParseError> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => return Ok((out, false)),
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(err) => {
                if !out.is_empty() {
                    return Ok((out, true));
                }
                return Err(ParseError::Decompression {
                    kind,
                    message: err.to_string(),
                });
            }
        }
    }
}

/// Strictly bounds-checked little-endian binary cursor.
#[derive(Debug, Clone)]
pub struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    #[must_use]
    pub const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[must_use]
    pub const fn position(&self) -> usize {
        self.pos
    }

    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], ParseError> {
        let rem = self.remaining();
        if rem < N {
            return Err(ParseError::UnexpectedEof {
                offset: self.pos,
                needed: N,
                remaining: rem,
            });
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.buf[self.pos..self.pos + N]);
        self.pos += N;
        Ok(out)
    }

    pub fn read_u8(&mut self) -> Result<u8, ParseError> {
        Ok(self.take::<1>()?[0])
    }

    pub fn read_i8(&mut self) -> Result<i8, ParseError> {
        Ok(self.take::<1>()?[0] as i8)
    }

    pub fn read_u16(&mut self) -> Result<u16, ParseError> {
        Ok(u16::from_le_bytes(self.take::<2>()?))
    }

    pub fn read_i16(&mut self) -> Result<i16, ParseError> {
        Ok(i16::from_le_bytes(self.take::<2>()?))
    }

    pub fn read_u32(&mut self) -> Result<u32, ParseError> {
        Ok(u32::from_le_bytes(self.take::<4>()?))
    }

    pub fn read_i32(&mut self) -> Result<i32, ParseError> {
        Ok(i32::from_le_bytes(self.take::<4>()?))
    }

    pub fn read_f32(&mut self) -> Result<f32, ParseError> {
        Ok(f32::from_le_bytes(self.take::<4>()?))
    }

    /// Reads a null-terminated single-byte Latin-1/ASCII string.
    ///
    /// Matches legacy JS `parseCString` (`String.fromCharCode` per byte up to `0x00` or slice end).
    pub fn read_cstr(&mut self) -> Result<String, ParseError> {
        let slice = &self.buf[self.pos..];
        let (raw, advance) = match slice.iter().position(|&b| b == 0) {
            Some(idx) => (&slice[..idx], idx + 1),
            None => (slice, slice.len()),
        };
        self.pos += advance;
        Ok(decode_latin1(raw))
    }
}

/// Decodes a Latin-1 byte slice losslessly into a Rust UTF-8 `String` (matching JS `fromCharCode`).
#[must_use]
pub fn decode_latin1(bytes: &[u8]) -> String {
    if bytes.is_ascii() {
        // ASCII is guaranteed valid UTF-8.
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|&b| char::from(b)).collect()
    }
}
