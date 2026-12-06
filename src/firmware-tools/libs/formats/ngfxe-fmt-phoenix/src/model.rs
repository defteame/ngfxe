// SPDX-License-Identifier: MPL-2.0

//! A parsed Phoenix container: header, tokens, records, spaces, payload role, checks and diagnostics. Parsing is
//! bounded and typed: every read is checked, the record count is capped by the caller's limits, and hostile input
//! yields diagnostics and a partial result, never a panic.

use alloc::format;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::be_u32;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::read::{bad_magic, short};
use ngfxe_fw_core::{Check, CheckKind, Diagnostic, Error, Limits, Outcome, Span, Verdict};
use ngfxe_fw_kb::ciphers;
use ngfxe_fw_kb::tokens::Payload;

use crate::header::{self, ALGERASE, Header, Kind, TokenArea, walk_tokens};
use crate::record::{Body, Record, Stop, Walk, walk};
use crate::space::{SpaceId, Spaces, assemble};

/// What an `A2`/`B2` file's payload is: container type → `C2`/`C3` → first record → payload magic. File
/// names are never evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlashContent {
    /// A DCT-4 MCU image: first record at `0x01000000`, 44 bytes (up to `PeaK`), then the 56-byte hole.
    McuDct4,
    /// A TIKU (DCT-4.5) MCU image: first record at 0, `0x12C` bytes.
    McuTiku,
    /// A WD2 (Symbian DCT-4) image: first record at 0, `0x12C` bytes, `C2 WD2 BT2`.
    McuWd2,
    /// A PPM/UCP window: `PPM\0` (big-endian) at the space base.
    Ppm,
    /// A TIKU language pack's window: `\0MPP` (word-swapped), its header naming a banner or a letter.
    PpmLe,
    /// A TIKU content package's window: `\0MPP` with no banner and no letter in its header (the header's bytes 4 to
    /// `0x2C` zero). The phone unpacks this content pack into its file stores; it is flashed into the language pack's
    /// window before the language pack \[C:fw: the 6230's packages\]. A big-endian content package keeps
    /// [`FlashContent::Ppm`].
    UcpLe,
    /// A CNT content image: `F0F0 0001` (BE) or `F0F0 0100` (LE).
    ContentImage,
    /// PMM pages: `F0F0 0002` (BE) or `F0F0 0200` (LE).
    PmmImage,
    /// A mass-memory disk image (`0x2E` records; a FAT volume at sector 0).
    MassMemory,
    /// Zero-token Symbian disk partitions (`0x28` records).
    ApeDisk,
    /// Bluetooth chip firmware only.
    Bluetooth,
    /// BB5 data blocks (`0x54`).
    Bb5,
    /// No records: `C8` names what to wipe (a maintenance package, never firmware).
    EraseOnly,
    /// A data file without plaintext magic at its base: DCT4Crypt ciphertext when the sibling MCU header's
    /// unencrypted-range rule says so, or content not recognised here.
    DataFile,
    /// A loader's opaque `dataBin` (`A0`/`A1`/`A6`/`B0`/`B1`/`B3`), or none (`A3`).
    Loader,
    /// The 8-byte `algerase.fia` erase-algorithm marker.
    EraseAlgorithm,
}

impl FlashContent {
    /// Its name, as the tools print it and the census records a container's role (`McuDct4`, `Ppm`, …).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            FlashContent::McuDct4 => "McuDct4",
            FlashContent::McuTiku => "McuTiku",
            FlashContent::McuWd2 => "McuWd2",
            FlashContent::Ppm => "Ppm",
            FlashContent::PpmLe => "PpmLe",
            FlashContent::UcpLe => "UcpLe",
            FlashContent::ContentImage => "ContentImage",
            FlashContent::PmmImage => "PmmImage",
            FlashContent::MassMemory => "MassMemory",
            FlashContent::ApeDisk => "ApeDisk",
            FlashContent::Bluetooth => "Bluetooth",
            FlashContent::Bb5 => "Bb5",
            FlashContent::EraseOnly => "EraseOnly",
            FlashContent::DataFile => "DataFile",
            FlashContent::Loader => "Loader",
            FlashContent::EraseAlgorithm => "EraseAlgorithm",
        }
    }
}

/// The header bytes a content package's window has zero from byte 4: a v0 header's banner and letter.
const UCP_HEAD: usize = 0x2C;

/// A parsed container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phoenix {
    /// The type.
    pub kind: Kind,
    /// The file length.
    pub len: u64,
    /// The header fields (zeros for the `algerase.fia` marker).
    pub header: Header,
    /// The token walk.
    pub tokens: TokenArea,
    /// The token area's bytes (`[0, 5 + L)`, or what the file holds of it): token values are ranges of it.
    pub head: Vec<u8>,
    /// The record walk (`A2`, `B2`).
    pub records: Option<Walk>,
    /// The address spaces.
    pub spaces: Spaces,
    /// What the payload is.
    pub role: FlashContent,
    /// The checks behind the node's integrity.
    pub checks: Vec<Check>,
    /// Findings.
    pub diagnostics: Vec<Diagnostic>,
}

/// Diagnostics of one kind beyond this many are counted in a note, not listed (per container).
const DIAG_CAP: usize = 16;

fn push_capped(out: &mut Vec<Diagnostic>, d: Diagnostic, seen: &mut usize) {
    *seen = seen.saturating_add(1);
    if *seen <= DIAG_CAP {
        out.push(d);
    }
}

impl Phoenix {
    /// Parses `data`, a whole container. `limits.max_entries` caps the records kept.
    ///
    /// # Errors
    /// `Error::Format` when `data` is not a Phoenix container (no header).
    pub fn parse(data: &[u8], limits: &Limits) -> Result<Phoenix, Error> {
        let len = data.len() as u64;
        if data == ALGERASE {
            return Ok(Phoenix::algerase());
        }
        let s = header::header_fields(data).ok_or_else(|| bad_magic(Kind::A2.format_id(), 0))?;
        let mut diagnostics = Vec::new();
        let mut checks = Vec::new();
        let area_end = s.payload_at().min(len);
        if s.payload_at() > len {
            return Err(short(s.kind.format_id(), 1, s.payload_at().saturating_sub(len)));
        }
        let tokens = walk_tokens(data, &s);
        let token_ok = tokens.count_ok && tokens.lands && tokens.overrun.is_none();
        checks.push(Check {
            kind: CheckKind::FlsTokenCount,
            verdict: if token_ok { Verdict::Pass } else { Verdict::Fail },
            span: Some(Span::here(5..area_end)),
        });
        if !tokens.count_ok {
            diagnostics.push(codes::FLS0001.diag(format!("N = {} tokens, {} walked", s.n, tokens.tokens.len())));
        }
        if !tokens.lands {
            diagnostics.push(
                codes::FLS0002
                    .diag(format!(
                        "the walk ends at {:#x}, 5 + L = {:#x}",
                        tokens.end,
                        s.payload_at()
                    ))
                    .at(Span::here(tokens.end.min(area_end)..area_end)),
            );
        }
        if let Some(at) = tokens.overrun {
            diagnostics.push(
                codes::FLS0007
                    .diag("a token's value runs past the token area")
                    .at(Span::here(at..area_end)),
            );
        }
        let head = data
            .get(..usize::try_from(area_end).unwrap_or(0))
            .unwrap_or_default()
            .to_vec();
        let mut p = Phoenix {
            kind: s.kind,
            len,
            header: s,
            tokens,
            head,
            records: None,
            spaces: Spaces::default(),
            role: FlashContent::Loader,
            checks,
            diagnostics,
        };
        if s.kind.payload() == Payload::Records {
            p.walk_records(data, limits);
        }
        p.role = p.classify(data);
        if p.role == FlashContent::EraseOnly {
            p.diagnostics
                .push(codes::FLS0006.diag("no records: an erase-only (maintenance) file"));
        }
        Ok(p)
    }

    fn algerase() -> Phoenix {
        Phoenix {
            kind: Kind::A1,
            len: ALGERASE.len() as u64,
            header: Header {
                kind: Kind::A1,
                l: 0,
                n: 0,
            },
            tokens: TokenArea {
                tokens: Vec::new(),
                end: 0,
                count_ok: true,
                lands: true,
                overrun: None,
            },
            head: ALGERASE.to_vec(),
            records: None,
            spaces: Spaces::default(),
            role: FlashContent::EraseAlgorithm,
            checks: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn walk_records(&mut self, data: &[u8], limits: &Limits) {
        let w = walk(data, self.header.payload_at(), self.kind, limits.max_entries);
        let to_eof = w.stop.is_none() && w.end == self.len;
        self.checks.push(Check {
            kind: CheckKind::ChainToEof,
            verdict: if to_eof { Verdict::Pass } else { Verdict::Fail },
            span: Some(Span::here(w.end..self.len)),
        });
        match w.stop {
            Some(Stop::Unknown { at, ty }) => self.diagnostics.push(
                codes::FLS0003
                    .diag(format!("record type {ty:#04X} at {at:#x}: the walk stops there"))
                    .at(Span::here(at..at.saturating_add(1))),
            ),
            Some(s) => self.diagnostics.push(
                codes::FLS0004
                    .diag(format!(
                        "the record walk stops at {:#x} of {:#x}: {}",
                        s.at(),
                        self.len,
                        match s {
                            Stop::Truncated { .. } => "a record runs past the end of the file",
                            Stop::Limit { .. } => "more records than the limit allows",
                            _ => "a record header holds an impossible value",
                        }
                    ))
                    .at(Span::here(s.at()..self.len)),
            ),
            None => {}
        }
        let (mut hs, mut ds) = (0usize, 0usize);
        let (mut h_first, mut d_first) = (None, None);
        let (mut bb5_bad, mut rec28_bad) = (None, None);
        let (mut any_twos, mut any_bb5, mut any_28, mut any_cert) = (false, false, false, false);
        for r in &w.records {
            let span = Span::here(r.at..r.end());
            if !r.hsum.ok() {
                h_first.get_or_insert(span.clone());
                push_capped(
                    &mut self.diagnostics,
                    codes::FLS1001
                        .diag(format!(
                            "record {:#04X} at {:#x}: stored {:#04X}, computed {:#04X}",
                            r.ty, r.at, r.hsum.stored, r.hsum.computed
                        ))
                        .at(span.clone()),
                    &mut hs,
                );
            }
            match (r.ty, r.dsum.ok()) {
                (0x54 | 0x5D, Some(ok)) => {
                    any_bb5 = true;
                    any_cert |= r.ty == 0x5D;
                    if !ok {
                        bb5_bad.get_or_insert(span.clone());
                    }
                }
                (0x28, Some(ok)) => {
                    any_28 = true;
                    if !ok {
                        rec28_bad.get_or_insert(span.clone());
                    }
                }
                (_, Some(ok)) => {
                    any_twos = true;
                    if !ok {
                        d_first.get_or_insert(span.clone());
                        push_capped(
                            &mut self.diagnostics,
                            codes::FLS1002
                                .diag(format!("record {:#04X} at {:#x}: the data sum differs", r.ty, r.at))
                                .at(span.clone()),
                            &mut ds,
                        );
                    }
                }
                (_, None) => {}
            }
        }
        for (n, code) in [(hs, codes::FLS1001), (ds, codes::FLS1002)] {
            if n > DIAG_CAP {
                self.diagnostics
                    .push(code.diag(format!("{n} records in all ({} listed)", DIAG_CAP)));
            }
        }
        let verdict = |first: &Option<Span>| {
            if first.is_some() { Verdict::Fail } else { Verdict::Pass }
        };
        if !w.records.is_empty() {
            self.checks.push(Check {
                kind: CheckKind::FlsHeaderSum,
                verdict: verdict(&h_first),
                span: h_first.clone(),
            });
        }
        if any_twos {
            self.checks.push(Check {
                kind: CheckKind::FlsDataSum,
                verdict: verdict(&d_first),
                span: d_first.clone(),
            });
        }
        if any_28 {
            if rec28_bad.is_some() {
                self.diagnostics
                    .push(codes::APE1001.diag("a 0x28 record's data sum differs"));
            }
            self.checks.push(Check {
                kind: CheckKind::Rec28DataSum,
                verdict: verdict(&rec28_bad),
                span: rec28_bad,
            });
        }
        if any_bb5 {
            if bb5_bad.is_some() {
                self.diagnostics
                    .push(codes::BB51001.diag("a BB5 record's XOR16 data sum differs"));
            }
            self.checks.push(Check {
                kind: CheckKind::Bb5Xor16,
                verdict: verdict(&bb5_bad),
                span: bb5_bad,
            });
        }
        if any_cert {
            self.diagnostics
                .push(codes::BB50001.diag("certificate records (0x5D): shown, never verified"));
            self.checks.push(Check::new(CheckKind::Bb5Cert, Verdict::Unverifiable));
        }
        let spaces = assemble(&w.records, data);
        for &(first, ok) in &spaces.bt_checks {
            let span = w
                .records
                .get(usize::try_from(first).unwrap_or(usize::MAX))
                .map(|r| Span::here(r.at..r.end()));
            self.checks.push(Check {
                kind: CheckKind::BtLenXor,
                verdict: match ok {
                    Some(true) => Verdict::Pass,
                    Some(false) => Verdict::Fail,
                    None => Verdict::NotApplicable,
                },
                span,
            });
        }
        self.diagnostics.extend(spaces.diagnostics.iter().cloned());
        self.spaces = spaces;
        self.records = Some(w);
    }

    fn classify(&self, data: &[u8]) -> FlashContent {
        let Some(w) = &self.records else {
            return FlashContent::Loader;
        };
        if w.records.is_empty() {
            return FlashContent::EraseOnly;
        }
        let has = |f: fn(&Body) -> bool| w.records.iter().any(|r| f(&r.body));
        if self.kind == Kind::B2 {
            return FlashContent::Bb5;
        }
        if has(|b| matches!(b, Body::MassMemory { .. })) {
            return FlashContent::MassMemory;
        }
        if has(|b| matches!(b, Body::Disk { .. })) {
            return FlashContent::ApeDisk;
        }
        let first = w.records.iter().find(|r| matches!(r.body, Body::Flash { .. }));
        let Some(first) = first else {
            return FlashContent::Bluetooth;
        };
        let Body::Flash { address } = first.body else {
            return FlashContent::DataFile;
        };
        let c2 = self.token_value(0xC2).unwrap_or_default();
        let c2 = c2.strip_suffix(&[0]).unwrap_or(c2);
        let magic = data
            .get(usize::try_from(first.payload.start).unwrap_or(usize::MAX)..)
            .and_then(|p| p.get(..4))
            .unwrap_or_default();
        match (address, first.len(), c2) {
            (0x0100_0000, 0x2C, _) if ciphers::is_dct4_mcu_magic(magic) => return FlashContent::McuDct4,
            (0, 0x12C, b"WD2 BT2") => return FlashContent::McuWd2,
            (0, 0x12C, _) => return FlashContent::McuTiku,
            _ => {}
        }
        match magic {
            b"PPM\0" => FlashContent::Ppm,
            b"\0MPP" => {
                // a content package's header has no banner and no letter: its bytes 4 to 0x2C are zero (a v1
                // header's banner starts at byte 4 too)
                let head = usize::try_from(first.payload.start)
                    .ok()
                    .and_then(|a| data.get(a.checked_add(4)?..a.checked_add(UCP_HEAD)?))
                    .filter(|_| first.len() >= 0x2C);
                if head.is_some_and(|h| h.iter().all(|b| *b == 0)) {
                    FlashContent::UcpLe
                } else {
                    FlashContent::PpmLe
                }
            }
            [0xF0, 0xF0, 0x00, 0x01] | [0xF0, 0xF0, 0x01, 0x00] => FlashContent::ContentImage,
            [0xF0, 0xF0, 0x00, 0x02] | [0xF0, 0xF0, 0x02, 0x00] => FlashContent::PmmImage,
            _ => FlashContent::DataFile,
        }
    }

    /// The first value of token `id`, as bytes of the token area.
    #[must_use]
    pub fn token_value(&self, id: u8) -> Option<&[u8]> {
        self.tokens
            .tokens
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.bytes(&self.head))
    }

    /// Every value of token `id`, in file order (`C3` repeats in WD2 `.C1` files).
    pub fn token_values(&self, id: u8) -> impl Iterator<Item = &[u8]> {
        self.tokens
            .tokens
            .iter()
            .filter(move |t| t.id == id)
            .map(|t| t.bytes(&self.head))
    }

    /// The `C8` erase areas `{u32be start, u32be end_inclusive}` (the DCT-4/TIKU layout; BB5's `C8` differs and
    /// yields none).
    #[must_use]
    pub fn erase_areas(&self) -> Vec<(u32, u32)> {
        if self.kind == Kind::B2 {
            return Vec::new();
        }
        let Some(v) = self.token_value(0xC8) else {
            return Vec::new();
        };
        v.chunks_exact(8)
            .filter_map(|c| Some((be_u32(c, 0)?, be_u32(c, 4)?)))
            .collect()
    }

    /// The `D4` ASIC ids (`u16be`; BB5's list starts with a count byte).
    #[must_use]
    pub fn asic_ids(&self) -> Vec<u16> {
        let Some(v) = self.token_value(0xD4) else {
            return Vec::new();
        };
        let v = if self.kind == Kind::B2 {
            v.get(1..).unwrap_or_default()
        } else {
            v
        };
        v.chunks_exact(2)
            .filter_map(|c| <[u8; 2]>::try_from(c).ok().map(u16::from_be_bytes))
            .collect()
    }

    /// The records, when the container has a record stream.
    #[must_use]
    pub fn records(&self) -> &[Record] {
        self.records.as_ref().map_or(&[], |w| &w.records)
    }

    /// A loader's `dataBin`: `[5 + L, EOF)`, when the container is a loader with one.
    #[must_use]
    pub fn data_bin(&self) -> Option<Range<u64>> {
        (self.kind.payload() == Payload::DataBin && self.role != FlashContent::EraseAlgorithm)
            .then(|| self.header.payload_at()..self.len)
            .filter(|r| r.start < r.end)
    }

    /// The `Cpu` space's view, when there is one.
    #[must_use]
    pub fn cpu(&self) -> Option<&crate::space::SpaceView> {
        self.spaces.get(SpaceId::Cpu)
    }

    /// How much of the container is understood: `Supported` when the walk reached the end of the file, `Partial`
    /// with the offset where it stopped otherwise.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        match self.records.as_ref().and_then(|w| w.stop) {
            Some(s) => Outcome::partial(&format!("the records after offset {:#x}", s.at())),
            None => Outcome::Supported,
        }
    }
}
