// SPDX-License-Identifier: MPL-2.0

//! The D4SN snapshot file: a 64-byte little-endian header ([`HEADER_FIELDS`]), then the registry buffer
//! ([`crate::Registry`]).
//!
//! | offset | field |
//! |---|---|
//! | +0 | magic `D4SN` (`0x4E533444`) |
//! | +4 | version (2, 3 or 4) |
//! | +8 | machine configuration identity |
//! | +16 | firmware identity |
//! | +24 | options identity |
//! | +32 | die identity |
//! | +40 | tick (`now` at the save) |
//! | +48 | steps at the save |
//! | +56 | payload length |
//!
//! One container, three versions:
//!
//! - **version 2**: the HLE machine;
//! - **version 3**: every other machine with one medium (a `--dsp` mode other than the HLE, above all the LLE). Its
//!   registry lists the `machine` section at version 2: the node table and the identity list (`ngfxe-emu-machine`);
//! - **version 4**: a machine with more than one medium (the 6230's NOR and NAND). Its `machine` section, at version 3,
//!   adds **the media's identity rows** after the identity list (`ngfxe-emu-machine`'s `MediumRow`: slot, source,
//!   length and digest as the run started, or as the phone was made for a medium whose section holds only what differs
//!   from that), so a snapshot of one set of media is refused on another, naming the medium.
//!
//! A machine with one medium never writes version 4: its files stay version 3 or 2, byte for byte.
//!
//! A load checks the header's version and the `machine` section's (2 in version 3, 3 in version 4) before reading a
//! section; an older build refuses a newer version at its header ([`read_header`]). In every version the header's die
//! identity is the medium the image is laid in; the other media are in the rows alone.
//!
//! **Four refusals, before any model is touched**: a snapshot taken on a different machine, firmware, set of
//! machine-shaping options or die. Then the payload must be exactly the header's length. Libraries touch no files, so
//! these functions work on bytes, and `label` names the file in messages.
//!
//! [`File`] frames a file without a machine: the header and each section's name, version and place.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{ResultCode, VisitError};

use crate::registry::Framing;

/// The magic, `"D4SN"` little-endian.
pub const MAGIC: u32 = 0x4E53_3444;
/// The version the HLE machine reads and writes.
pub const VERSION_2: u32 = 2;
/// The version every other machine with one medium writes: its registry lists the `machine` section at version 2.
pub const VERSION_3: u32 = 3;
/// The version a machine with more than one medium writes: its `machine` section is at version 3, with the media's
/// identity rows after the identity list.
pub const VERSION_4: u32 = 4;

/// The version a machine writes its snapshots in, set when it is built (`ngfxe-emu-machine`'s `MachineConfig`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum D4snVersion {
    /// [`VERSION_2`]: the HLE machine.
    #[default]
    V2,
    /// [`VERSION_3`]: every other machine with one medium.
    V3,
    /// [`VERSION_4`]: a machine with more than one medium.
    V4,
}

/// The header's size.
pub const HEADER_BYTES: usize = 64;

/// The header's fields in order, each `(first byte, end, name)` and little-endian ([`field`]). The writer lays them
/// out, and a comparison names a differing byte by them.
pub const HEADER_FIELDS: [(usize, usize, &str); 9] = [
    (0, 4, "magic"),
    (4, 8, "version"),
    (8, 16, "machine-configuration identity"),
    (16, 24, "firmware identity"),
    (24, 32, "options identity"),
    (32, 40, "die identity"),
    (40, 48, "tick"),
    (48, 56, "steps"),
    (56, 64, "payload length"),
];

/// The little-endian value of `file[from..to]`, a field of [`HEADER_FIELDS`] (eight bytes at most); 0 where the file
/// is shorter.
#[must_use]
pub fn field(file: &[u8], from: usize, to: usize) -> u64 {
    file.get(from..to)
        .map_or(0, |b| b.iter().rev().fold(0u64, |x, &y| (x << 8) | u64::from(y)))
}

/// Which machine a snapshot belongs to: the four identities a load checks.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SnapId {
    /// The resolved board, silicon and companion (the catalogue's `machine_config_hash`).
    pub machine_config: u64,
    /// The MCU span.
    pub firmware: u64,
    /// The machine-shaping options.
    pub options: u64,
    /// The die as it was laid at the start of the run.
    pub die: u64,
}

/// A snapshot's header.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SnapInfo {
    /// Which machine.
    pub id: SnapId,
    /// The context's `now` at the save.
    pub tick: u64,
    /// The context's `steps` at the save.
    pub steps: u64,
    /// The registry buffer's length.
    pub payload_len: u64,
}

fn err(code: ResultCode, why: String) -> VisitError {
    VisitError { code, why }
}

/// The header of `version` ([`VERSION_2`], [`VERSION_3`] or [`VERSION_4`]) for `info` over a payload of `payload_len`
/// bytes.
pub(crate) fn header_v(version: u32, info: &SnapInfo, payload_len: u64) -> [u8; HEADER_BYTES] {
    let mut h = [0u8; HEADER_BYTES];
    // the values in the order of HEADER_FIELDS
    let values: [u64; 9] = [
        u64::from(MAGIC),
        u64::from(version),
        info.id.machine_config,
        info.id.firmware,
        info.id.options,
        info.id.die,
        info.tick,
        info.steps,
        payload_len,
    ];
    for (&(from, to, _), v) in HEADER_FIELDS.iter().zip(values) {
        h[from..to].copy_from_slice(&v.to_le_bytes()[..to - from]);
    }
    h
}

/// A version-2 snapshot file: `info`'s header, then `payload`. The header's payload length is `payload`'s, whatever
/// `info` says.
#[must_use]
pub fn write(info: &SnapInfo, payload: &[u8]) -> Vec<u8> {
    write_v(VERSION_2, info, payload)
}

/// [`write()`] of `version` ([`VERSION_2`], [`VERSION_3`] or [`VERSION_4`]).
#[must_use]
pub fn write_v(version: u32, info: &SnapInfo, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_BYTES + payload.len());
    out.extend_from_slice(&header_v(version, info, payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

/// The header's version of a file that starts with the magic; `None` otherwise. Checks nothing else
/// ([`read_header`] does).
#[must_use]
pub fn version_of(file: &[u8]) -> Option<u32> {
    (file.len() >= HEADER_BYTES && field(file, 0, 4) as u32 == MAGIC).then(|| field(file, 4, 8) as u32)
}

/// Reads a snapshot's header without restoring anything.
///
/// # Errors
///
/// Too short or not a snapshot (FORMAT); a version other than [`VERSION_2`], [`VERSION_3`] or [`VERSION_4`]
/// (MISMATCH, naming the versions this build reads).
pub fn read_header(file: &[u8], label: &str) -> Result<SnapInfo, VisitError> {
    if file.len() < HEADER_BYTES {
        return Err(err(
            ResultCode::ErrFormat,
            format!("{label} is too short for a snapshot"),
        ));
    }
    if field(file, 0, 4) as u32 != MAGIC {
        return Err(err(ResultCode::ErrFormat, format!("{label} is not a snapshot")));
    }
    let ver = field(file, 4, 8) as u32;
    if ver != VERSION_2 && ver != VERSION_3 && ver != VERSION_4 {
        return Err(err(
            ResultCode::ErrMismatch,
            format!("{label} is a version {ver} snapshot; this build reads versions {VERSION_2} to {VERSION_4}"),
        ));
    }
    Ok(SnapInfo {
        id: SnapId {
            machine_config: field(file, 8, 16),
            firmware: field(file, 16, 24),
            options: field(file, 24, 32),
            die: field(file, 32, 40),
        },
        tick: field(file, 40, 48),
        steps: field(file, 48, 56),
        payload_len: field(file, 56, 64),
    })
}

/// Each identity refusal's text, in [`SnapId`]'s field order.
const REFUSALS: [&str; 4] = [
    "a different machine (board, silicon or companion)",
    "a different firmware",
    "different machine options (--lcd, --sim, --camera, --battery, --net, --nor-instant, --no-irq-deliver, \
     --wdt-*, --bootrom-*, --no-osmo, --adc, --poll-k, --flash-id)",
    "a different die (--flash / --firmware / --pmm / --ppm content)",
];

/// Checks a snapshot's header and identities and returns its header and payload, touching no model. A restore then
/// loads the payload with [`Registry::load`](crate::Registry::load).
///
/// # Errors
///
/// In this order: the header's refusals, the four identities, the payload's length.
pub fn open<'a>(file: &'a [u8], expect: &SnapId, label: &str) -> Result<(SnapInfo, &'a [u8]), VisitError> {
    let got = read_header(file, label)?;
    let pairs = [
        (expect.machine_config, got.id.machine_config),
        (expect.firmware, got.id.firmware),
        (expect.options, got.id.options),
        (expect.die, got.id.die),
    ];
    for ((want, have), what) in pairs.into_iter().zip(REFUSALS) {
        if want != have {
            return Err(err(ResultCode::ErrMismatch, format!("{label} was taken on {what}")));
        }
    }
    let body = &file[HEADER_BYTES..];
    let Ok(plen) = usize::try_from(got.payload_len) else {
        return Err(err(
            ResultCode::ErrUnsupported,
            format!("{label}: payload too large for this host"),
        ));
    };
    if body.len() < plen {
        return Err(err(ResultCode::ErrFormat, format!("{label}: the payload is cut short")));
    }
    if body.len() > plen {
        return Err(err(ResultCode::ErrFormat, format!("{label}: bytes after the payload")));
    }
    Ok((got, body))
}

/// One section of a snapshot file: where its payload is in the file.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Section {
    /// Its registry name.
    pub name: String,
    /// Its version.
    pub version: u32,
    /// The payload's first byte, in the file.
    pub start: u64,
    /// The payload's length.
    pub length: u64,
}

/// A snapshot file framed without a machine: its header and its sections.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct File<'a> {
    /// The whole file.
    pub bytes: &'a [u8],
    /// Its header.
    pub info: SnapInfo,
    /// Its sections, in file order.
    pub sections: Vec<Section>,
}

impl<'a> File<'a> {
    /// Frames a snapshot file: the header, the payload's length, every section's frame and no byte after the last.
    ///
    /// # Errors
    ///
    /// The refusals of [`read_header`] and [`Framing`]; a payload length the file does not have.
    pub fn parse(bytes: &'a [u8], label: &str) -> Result<File<'a>, VisitError> {
        let info = read_header(bytes, label)?;
        let body = &bytes[HEADER_BYTES..];
        if info.payload_len != body.len() as u64 {
            return Err(VisitError {
                code: ResultCode::ErrFormat,
                why: format!(
                    "{label}: the header's payload length {} is not the file's {}",
                    info.payload_len,
                    body.len()
                ),
            });
        }
        let mut sections = Vec::new();
        for s in Framing::new(body) {
            let s = s.map_err(|e| VisitError {
                code: e.code,
                why: format!("{label}: {}", e.why),
            })?;
            sections.push(Section {
                name: s.name_lossy(),
                version: s.version,
                start: (HEADER_BYTES + s.range.start) as u64,
                length: s.range.len() as u64,
            });
        }
        Ok(File { bytes, info, sections })
    }

    /// The section named `name`.
    #[must_use]
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    /// A section's payload.
    #[must_use]
    pub fn payload(&self, s: &Section) -> &'a [u8] {
        let start = usize::try_from(s.start).unwrap_or(usize::MAX).min(self.bytes.len());
        let end = start
            .saturating_add(usize::try_from(s.length).unwrap_or(usize::MAX))
            .min(self.bytes.len());
        &self.bytes[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout_is_the_recorded_one() {
        let info = SnapInfo {
            id: SnapId {
                machine_config: 1,
                firmware: 2,
                options: 3,
                die: 4,
            },
            tick: 1000,
            steps: 500,
            payload_len: 0,
        };
        let f = write(&info, &[0xAA, 0xBB]);
        assert_eq!(&f[..8], &[0x44, 0x34, 0x53, 0x4E, 2, 0, 0, 0], "D4SN, version 2");
        assert_eq!(f[8], 1);
        assert_eq!(f[16], 2);
        assert_eq!(f[24], 3);
        assert_eq!(f[32], 4);
        assert_eq!(field(&f, 40, 48), 1000);
        assert_eq!(field(&f, 48, 56), 500);
        assert_eq!(field(&f, 56, 64), 2, "the payload's own length, whatever info says");
        let got = read_header(&f, "x.snap").unwrap();
        assert_eq!(got.payload_len, 2);
        assert_eq!(got.id, info.id);
        assert_eq!((got.tick, got.steps), (1000, 500));
    }

    #[test]
    fn the_fields_tile_the_header() {
        let mut at = 0;
        for (from, to, name) in HEADER_FIELDS {
            assert_eq!(from, at, "{name} starts where the field before it ends");
            assert!(to > from && to - from <= 8, "{name}: at most eight bytes");
            at = to;
        }
        assert_eq!(at, HEADER_BYTES);
        let h = [0xA5u8; HEADER_BYTES];
        assert_eq!(field(&h, 0, 4), 0xA5A5_A5A5);
        assert_eq!(field(&h[..63], 56, 64), 0, "a file too short for the field");
    }

    #[test]
    fn refusals_are_the_recorded_ones() {
        let id = SnapId {
            machine_config: 1,
            firmware: 2,
            options: 3,
            die: 4,
        };
        let f = write(
            &SnapInfo {
                id,
                tick: 1,
                steps: 1,
                payload_len: 0,
            },
            &[1, 2, 3],
        );
        assert_eq!(
            read_header(&f[..63], "p").unwrap_err().why,
            "p is too short for a snapshot"
        );
        let mut bad = f.clone();
        bad[0] = b'X';
        assert_eq!(read_header(&bad, "p").unwrap_err().why, "p is not a snapshot");
        let mut v5 = f.clone();
        v5[4] = 5;
        let e = read_header(&v5, "p").unwrap_err();
        assert_eq!(
            (e.code, e.why.as_str()),
            (
                ResultCode::ErrMismatch,
                "p is a version 5 snapshot; this build reads versions 2 to 4"
            )
        );
        let other = [
            SnapId {
                machine_config: 9,
                ..id
            },
            SnapId { firmware: 9, ..id },
            SnapId { options: 9, ..id },
            SnapId { die: 9, ..id },
        ];
        for (k, o) in other.iter().enumerate() {
            let e = open(&f, o, "p").unwrap_err();
            assert_eq!(e.code, ResultCode::ErrMismatch);
            assert_eq!(e.why, format!("p was taken on {}", REFUSALS[k]));
        }
        assert_eq!(
            open(&f[..f.len() - 1], &id, "p").unwrap_err().why,
            "p: the payload is cut short"
        );
        let mut long = f.clone();
        long.push(0);
        assert_eq!(open(&long, &id, "p").unwrap_err().why, "p: bytes after the payload");
        assert_eq!(open(&f, &id, "p").unwrap().1, &[1, 2, 3]);
        // version 3: the same container, read by the same refusals
        let v3 = write_v(
            VERSION_3,
            &SnapInfo {
                id,
                tick: 1,
                steps: 1,
                payload_len: 0,
            },
            &[1, 2, 3],
        );
        assert_eq!((version_of(&v3), version_of(&f)), (Some(3), Some(2)));
        assert_eq!(v3[..4], f[..4]);
        assert_eq!(v3[5..], f[5..], "only the version differs");
        assert_eq!(open(&v3, &id, "p").unwrap().1, &[1, 2, 3]);
        assert_eq!(
            open(&v3, &other[2], "p").unwrap_err().why,
            format!("p was taken on {}", REFUSALS[2])
        );
        assert_eq!(version_of(&bad), None);
        assert_eq!(version_of(&f[..63]), None);
        // version 4: the same container again, the same refusals; only the version word tells it from 3
        let v4 = write_v(
            VERSION_4,
            &SnapInfo {
                id,
                tick: 1,
                steps: 1,
                payload_len: 0,
            },
            &[1, 2, 3],
        );
        assert_eq!(version_of(&v4), Some(4));
        assert_eq!(v4[4], 4);
        assert_eq!(v4[5..], v3[5..], "only the version differs from version 3");
        assert_eq!(open(&v4, &id, "p").unwrap().1, &[1, 2, 3]);
        assert_eq!(
            open(&v4, &other[3], "p").unwrap_err().why,
            format!("p was taken on {}", REFUSALS[3])
        );
    }

    #[test]
    fn a_file_frames_its_sections_and_refuses_a_bad_frame() {
        // a registry buffer of one section, `dev` version 1, three bytes
        let mut reg = 1u32.to_le_bytes().to_vec();
        reg.extend_from_slice(&3u16.to_le_bytes());
        reg.extend_from_slice(b"dev");
        reg.extend_from_slice(&1u32.to_le_bytes());
        reg.extend_from_slice(&3u64.to_le_bytes());
        reg.extend_from_slice(&[1, 2, 3]);
        let f = write(&SnapInfo::default(), &reg);
        let file = File::parse(&f, "x").unwrap();
        let dev = file.section("dev").unwrap();
        assert_eq!((dev.version, dev.start, dev.length), (1, 64 + 4 + 2 + 3 + 4 + 8, 3));
        assert_eq!(file.payload(dev), &[1, 2, 3]);
        assert!(file.section("cpu").is_none());
        let mut long = f.clone();
        long.push(0);
        assert!(File::parse(&long, "x").unwrap_err().why.contains("payload length"));
        let mut g = f.clone();
        let n = g.len();
        g[56..64].copy_from_slice(&((n - 64 + 1) as u64).to_le_bytes());
        g.push(9);
        assert!(File::parse(&g, "x").unwrap_err().why.contains("after the last section"));
    }
}
