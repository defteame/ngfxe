// SPDX-License-Identifier: MPL-2.0

//! Two DR4T traces compared (`ngfxe trace diff`): the headers first (the version, the firmware and configuration
//! hashes), then record by record, streamed so a trace of billions of records needs no memory. The result is the first
//! record that differs and its differing fields, or where one trace ends. The host hands each trace in as a
//! [`ByteStream`] with its length; records decode as [`crate::trace`] reads them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::ByteStream;

use crate::trace::{self, TraceRec};

/// A record's tag, by name ([`trace::tag::NAMES`]).
#[must_use]
pub fn tag_name(r: &TraceRec) -> &'static str {
    trace::tag::NAMES.get(usize::from(r.tag)).copied().unwrap_or("?")
}

/// The fields in which two records differ.
#[must_use]
pub fn fields(a: &TraceRec, b: &TraceRec) -> Vec<&'static str> {
    let pairs: [(&'static str, bool); 11] = [
        ("ts", a.ts != b.ts),
        ("pc", a.pc != b.pc),
        ("addr", a.addr != b.addr),
        ("value", a.value != b.value),
        ("size", a.size != b.size),
        ("write", a.is_write != b.is_write),
        ("tag", a.tag != b.tag),
        ("flags", a.flags != b.flags),
        ("aux", a.aux != b.aux),
        ("lr", a.lr != b.lr),
        ("master", a.master != b.master),
    ];
    pairs.iter().filter(|(_, d)| *d).map(|(n, _)| *n).collect()
}

/// Where two DR4T traces part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dr4tDiff {
    /// The headers differ (the version, the firmware or configuration identity).
    Header {
        /// What differs.
        what: String,
    },
    /// Record `index` differs, or one trace ends there.
    Record {
        /// Its index (0: the first after the header).
        index: u64,
        /// A's record (`None`: A ended).
        a: Option<TraceRec>,
        /// B's.
        b: Option<TraceRec>,
        /// The fields that differ, when both have it.
        fields: Vec<&'static str>,
    },
}

/// Two DR4T traces compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dr4tCompare {
    /// A's records.
    pub records_a: u64,
    /// B's.
    pub records_b: u64,
    /// Where they part; `None` when they are the same.
    pub first: Option<Dr4tDiff>,
}

/// Which trace a refusal is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    /// The first.
    A,
    /// The second.
    B,
}

/// Why two traces could not be compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotATrace {
    /// Which.
    pub which: Which,
    /// The reason.
    pub why: String,
}

/// The header's size, and version 1's record's.
const REC: usize = trace::RECORD_BYTES;
/// The largest record: version 2's.
const REC_MAX: usize = trace::RECORD_BYTES_V2;

/// Fills `buf` from `src`: `Ok(false)` at a clean end (nothing read).
fn fill(src: &mut dyn ByteStream, buf: &mut [u8]) -> Result<bool, String> {
    let mut got = 0;
    while got < buf.len() {
        let n = src.read(&mut buf[got..])?;
        if n == 0 {
            return if got == 0 {
                Ok(false)
            } else {
                Err(format!("{} bytes after the last whole record", got))
            };
        }
        got += n;
    }
    Ok(true)
}

/// A trace's header, checked, its record size and its record count from its length.
fn open(src: &mut dyn ByteStream, len: u64, which: Which) -> Result<(trace::Header, usize, u64), NotATrace> {
    let bad = |why: String| NotATrace { which, why };
    let mut h = [0u8; REC];
    let too_short = || bad(String::from("too short for a DR4T trace"));
    if !fill(src, &mut h).map_err(bad)? {
        return Err(too_short());
    }
    let (magic, head) = trace::Header::decode(&h).ok_or_else(too_short)?;
    let Some(rec) = head.record_bytes().filter(|_| magic == trace::MAGIC) else {
        return Err(bad(format!(
            "not a DR4T version {} trace with {REC}-byte records or version {} with {REC_MAX}",
            trace::VERSION,
            trace::VERSION_2
        )));
    };
    let body = len.saturating_sub(REC as u64);
    if !body.is_multiple_of(rec as u64) {
        return Err(bad(format!("{} bytes after the last whole record", body % rec as u64)));
    }
    Ok((head, rec, body / rec as u64))
}

/// Record `index` of a trace, read into `buf` (its record size) and decoded.
fn next(src: &mut dyn ByteStream, buf: &mut [u8], index: u64, which: Which) -> Result<TraceRec, NotATrace> {
    let bad = |why: String| NotATrace { which, why };
    if !fill(src, buf).map_err(bad)? {
        return Err(bad(format!("record {index} is missing")));
    }
    trace::decode_sized(buf, buf.len()).ok_or_else(|| {
        bad(format!(
            "record {index} is not a DR4T record (its direction byte is 0x{:02X}, or a reserved byte is set)",
            buf[21]
        ))
    })
}

/// The first record where two DR4T traces part, streamed: `a` and `b` with their lengths in bytes (the header
/// included).
///
/// # Errors
///
/// [`NotATrace`]: a source that does not read, or is not a DR4T trace.
pub fn compare(
    a: &mut dyn ByteStream,
    len_a: u64,
    b: &mut dyn ByteStream,
    len_b: u64,
) -> Result<Dr4tCompare, NotATrace> {
    let (ha, rec_a, na) = open(a, len_a, Which::A)?;
    let (hb, rec_b, nb) = open(b, len_b, Which::B)?;
    let mut out = Dr4tCompare {
        records_a: na,
        records_b: nb,
        first: None,
    };
    if ha != hb {
        let what = if ha.version != hb.version {
            format!("version {} vs {}", ha.version, hb.version)
        } else if ha.firmware_hash != hb.firmware_hash {
            format!(
                "firmware hash 0x{:016X} vs 0x{:016X}",
                ha.firmware_hash, hb.firmware_hash
            )
        } else if ha.config_hash != hb.config_hash {
            format!(
                "configuration hash 0x{:016X} vs 0x{:016X}",
                ha.config_hash, hb.config_hash
            )
        } else {
            String::from("the reserved word")
        };
        out.first = Some(Dr4tDiff::Header { what });
        return Ok(out);
    }
    let (mut xa, mut xb) = ([0u8; REC_MAX], [0u8; REC_MAX]);
    let (xa, xb) = (&mut xa[..rec_a], &mut xb[..rec_b]);
    for index in 0..na.max(nb) {
        let ga = (index < na).then(|| next(a, xa, index, Which::A)).transpose()?;
        let gb = (index < nb).then(|| next(b, xb, index, Which::B)).transpose()?;
        if ga.is_some() && gb.is_some() && xa == xb {
            continue;
        }
        let fields = match (&ga, &gb) {
            (Some(x), Some(y)) => fields(x, y),
            _ => Vec::new(),
        };
        out.first = Some(Dr4tDiff::Record {
            index,
            a: ga,
            b: gb,
            fields,
        });
        break;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Dr4tWriter, Header};

    fn rec(ts: u64, value: u32) -> TraceRec {
        TraceRec {
            ts,
            pc: 0x0100_0000,
            addr: 0x0601_0000,
            value,
            size: 2,
            is_write: true,
            tag: 0,
            flags: 0,
            aux: 0,
            lr: 0,
            master: ngfxe_emu_core::MasterId::MCU,
        }
    }

    fn file(recs: &[TraceRec]) -> Vec<u8> {
        let mut w = Dr4tWriter::new(&Header::new(1, 2));
        for r in recs {
            w.record(r);
        }
        w.take_bytes()
    }

    #[test]
    fn the_first_difference_is_named() {
        let a = file(&[rec(1, 5), rec(2, 6), rec(3, 7)]);
        let b = file(&[rec(1, 5), rec(2, 9), rec(3, 7)]);
        let r = compare(&mut a.as_slice(), a.len() as u64, &mut b.as_slice(), b.len() as u64).unwrap();
        assert_eq!((r.records_a, r.records_b), (3, 3));
        match r.first {
            Some(Dr4tDiff::Record { index, fields, .. }) => {
                assert_eq!(index, 1);
                assert_eq!(fields, ["value"]);
            }
            other => panic!("{other:?}"),
        }
        let same = compare(&mut a.as_slice(), a.len() as u64, &mut a.as_slice(), a.len() as u64).unwrap();
        assert_eq!(same.first, None);
        let short = file(&[rec(1, 5)]);
        let r = compare(
            &mut a.as_slice(),
            a.len() as u64,
            &mut short.as_slice(),
            short.len() as u64,
        )
        .unwrap();
        assert!(matches!(r.first, Some(Dr4tDiff::Record { index: 1, b: None, .. })));
        let bad = b"not a trace at all, not at all...";
        let e = compare(&mut &bad[..], bad.len() as u64, &mut a.as_slice(), a.len() as u64).unwrap_err();
        assert_eq!(e.which, Which::A);
    }
}
