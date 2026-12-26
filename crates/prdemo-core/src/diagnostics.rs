//! Non-fatal parse diagnostics and replay summary report.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::CompressionKind;

/// Non-fatal diagnostic emitted while parsing a `.PRdemo` file.
#[derive(Debug, Clone, PartialEq)]
pub enum Diagnostic {
    /// Compressed stream hit EOF early; partial decompressed bytes were recovered.
    TruncatedCompressedStream,
    /// Raw frame stream had leftover bytes shorter than the declared frame length (e.g. server crash).
    TruncatedTrailingBytes { bytes: usize },
    /// Replay did not end with `ROUNDEND (0xF0)`; final frame was dropped for crash safety.
    MissingRoundEnd { last_opcode: u8 },
    /// Header declared a protocol version other than `3`.
    UnexpectedProtocolVersion { expected: i32, found: i32 },
    /// Encountered an unrecognized opcode; frame was skipped safely using its `u16` length prefix.
    UnknownOpcode { opcode: u8, count: usize },
    /// Map size was absent from `SERVERDETAILS` and not found in the built-in 93-map catalog.
    UnknownMapSize { map_name: String, fallback_km: f32 },
    /// A single frame payload was malformed or truncated; skipped without aborting replay parse.
    MalformedFrame {
        frame_index: usize,
        opcode: u8,
        reason: String,
    },
}

/// Summary report produced alongside every parsed [`crate::Replay`].
#[derive(Debug, Clone)]
pub struct ParseReport {
    pub compression: CompressionKind,
    pub raw_bytes: usize,
    pub decompressed_bytes: usize,
    pub total_frames: usize,
    pub total_ticks: usize,
    pub keyframe_count: usize,
    pub ended_cleanly: bool,
    pub truncated_trailing_bytes: usize,
    pub dropped_last_incomplete_frame: bool,
    pub unknown_opcodes: BTreeMap<u8, usize>,
    pub unknown_vehicles: BTreeSet<String>,
    pub unknown_kits: BTreeSet<String>,
    pub warnings: Vec<Diagnostic>,
}

impl ParseReport {
    #[must_use]
    pub fn new(compression: CompressionKind, raw_bytes: usize, decompressed_bytes: usize) -> Self {
        Self {
            compression,
            raw_bytes,
            decompressed_bytes,
            total_frames: 0,
            total_ticks: 0,
            keyframe_count: 0,
            ended_cleanly: false,
            truncated_trailing_bytes: 0,
            dropped_last_incomplete_frame: false,
            unknown_opcodes: BTreeMap::new(),
            unknown_vehicles: BTreeSet::new(),
            unknown_kits: BTreeSet::new(),
            warnings: Vec::new(),
        }
    }

    pub fn record_unknown_opcode(&mut self, opcode: u8) {
        *self.unknown_opcodes.entry(opcode).or_insert(0) += 1;
    }

    pub fn finalize_unknown_opcode_warnings(&mut self) {
        for (&opcode, &count) in &self.unknown_opcodes {
            self.warnings
                .push(Diagnostic::UnknownOpcode { opcode, count });
        }
    }
}
