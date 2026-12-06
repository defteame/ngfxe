// SPDX-License-Identifier: MPL-2.0

//! `MDIT`, the MDI transcript file: a [`Transcript`] on disk, written by `ngfxe run --mdi-transcript FILE` (any `--dsp`
//! mode) and read back by `--dsp replay:FILE` (`ngfxe_dsp::ReplayDsp`).
//!
//! **Private**: its records are what crossed the mailbox (SIM, SMS and call data among them), so a file never goes in
//! git; a golden over one is a hash.
//!
//! **The layout**, little-endian throughout:
//!
//! | Bytes | What |
//! |---|---|
//! | 0–3 | the magic `MDIT` |
//! | 4–5 | the version, 1 ([`VERSION`]) |
//! | 6 | the `--dsp` mode that wrote it ([`Mode`]) |
//! | 7 | reserved, 0 |
//! | 8–15 | the firmware's identity (the options identity's FNV-1a-64 of the image; 0 when not known) |
//!
//! then the items in order, each its kind (one byte), its tick (u64: the machine's `now` when it happened) and its
//! payload:
//!
//! | Kind | Item | Payload |
//! |---|---|---|
//! | 1 | an m2d record the DSP took | length (u16), the bytes |
//! | 2 | a d2m record the DSP posted | length (u16), the bytes |
//! | 3 | a ring reset by the MCU (a wipe) | the ring (u8: 0 m2d, 1 d2m) |
//! | 4 | a desync the tap resynchronised | the ring (u8), the cursor it stood at (u16), the cursor it found (u16) |
//! | 5 | the DSP's write of a register the MCU sees | the register's MCU byte (u32; on the RHEA bus `0x06000000 + 2p`), the value (u16) |
//! | 6 | an MDI interrupt raised from what the DSP did | the MCU's source (u16) |
//!
//! A record is at most [`MAX_RECORD_BYTES`] bytes (the longest ring any layout has, whole). Its bytes are the ISI
//! message as it crossed: the 6-byte header — media, receiving device, sending device, resource, length (big-endian) —
//! then the receiving and sending objects, the transaction and message ids and the payload.
//!
//! **Who writes it.** The session (`Session::record_mdi_transcript`), from the node's MDI tap ([`crate::tap`]). The tap
//! reads the API RAM alone, so the file is the same whatever sits behind the mailbox; it runs around the HLE's tick in
//! HLE mode and around each run of the DSP agent in LLE mode. Only LLE mode writes kinds 5 and 6 (the CTSI's and
//! DSPMIF's registers, `MdiIrq`'s `0x405`/`0x406`), so a reader can re-apply them through the DSP master's register
//! path. A replay drives the records alone: it reproduces the mailbox, nothing behind it.
//!
//! **Order.** Items come in the order the tap met them. In LLE mode all of one run's items carry that step's tick, in
//! this order: a wipe the MCU caused before the run, the DSP's register writes of the run, the records it took and
//! posted (with a desync met while decoding them), then the interrupts raised from them; within one run the register
//! writes are not interleaved with the records by the instruction that made them.
//!
//! **Reading.** The reader takes the file whole and refuses what it cannot take whole ([`MditError`], naming the byte
//! it stopped at). A mode byte it does not know is kept as [`Mode::Other`]. `--dsp replay:FILE`
//! (`SessionInputs::dsp_script`) names the file and the refusal at the option's stage, before anything else is read.

use alloc::vec::Vec;
use core::fmt;

use ngfxe_bytes::endian::Cursor;

use crate::MAX_RECORD_BYTES;
use crate::transcript::{Dir, Entry, Item, Record, Transcript, TranscriptSink};

/// The magic.
pub const MAGIC: [u8; 4] = *b"MDIT";
/// The version this crate writes and reads.
pub const VERSION: u16 = 1;
/// The header's bytes.
pub const HEADER_BYTES: usize = 16;

const KIND_M2D: u8 = 1;
const KIND_D2M: u8 = 2;
const KIND_WIPE: u8 = 3;
const KIND_DESYNC: u8 = 4;
const KIND_REG: u8 = 5;
const KIND_IRQ: u8 = 6;

/// The `--dsp` mode that wrote a file.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Mode {
    /// The HLE behind the mailbox: records, wipes and desyncs only (its register writes are back doors, not the DSP's).
    Hle = 0,
    /// Nothing behind the mailbox.
    Null = 1,
    /// A replay.
    Replay = 2,
    /// The Lead3: the records and the DSP's register writes and the interrupts raised from them.
    Lle = 3,
    /// `Shadow`: the Lead3 drives, the stand-in predicts beside it.
    Shadow = 4,
    /// A mode this reader does not know (kept, not refused: the items are the same).
    Other = 255,
}

impl Mode {
    const fn of(b: u8) -> Mode {
        match b {
            0 => Mode::Hle,
            1 => Mode::Null,
            2 => Mode::Replay,
            3 => Mode::Lle,
            4 => Mode::Shadow,
            _ => Mode::Other,
        }
    }
}

/// A file's header.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Header {
    /// The mode that wrote it.
    pub mode: Mode,
    /// The firmware's identity (0: not known).
    pub firmware: u64,
}

impl Header {
    /// The header's bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; HEADER_BYTES] {
        let mut h = [0u8; HEADER_BYTES];
        h[0..4].copy_from_slice(&MAGIC);
        h[4..6].copy_from_slice(&VERSION.to_le_bytes());
        h[6] = self.mode as u8;
        h[8..16].copy_from_slice(&self.firmware.to_le_bytes());
        h
    }
}

/// Why a file was refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum MditError {
    /// Not an `MDIT` file.
    Magic,
    /// A version this reader does not know.
    Version(u16),
    /// An item cut short at this byte.
    Truncated(usize),
    /// A kind this reader does not know, at this byte.
    Kind(u8, usize),
    /// A ring other than 0 or 1, at this byte.
    Ring(u8, usize),
    /// A record longer than [`MAX_RECORD_BYTES`], at this byte.
    TooLong(u16, usize),
}

impl fmt::Display for MditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            MditError::Magic => f.write_str("not an MDI transcript (no MDIT magic)"),
            MditError::Version(v) => write!(f, "MDI transcript version {v}: this build reads version {VERSION}"),
            MditError::Truncated(at) => write!(f, "MDI transcript cut short at byte {at}"),
            MditError::Kind(k, at) => write!(f, "MDI transcript: unknown item kind {k} at byte {at}"),
            MditError::Ring(r, at) => write!(f, "MDI transcript: unknown ring {r} at byte {at}"),
            MditError::TooLong(n, at) => write!(
                f,
                "MDI transcript: a record of {n} bytes at byte {at} (at most {MAX_RECORD_BYTES})"
            ),
        }
    }
}

impl core::error::Error for MditError {}

/// A transcript written as a file: the header, then each item as it comes. [`Writer::take_bytes`] hands the bytes to
/// the frontend, which appends them to its file.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Writer {
    buf: Vec<u8>,
    items: u64,
}

impl Writer {
    /// A file with `header`.
    #[must_use]
    pub fn new(header: &Header) -> Writer {
        Writer {
            buf: header.encode().to_vec(),
            items: 0,
        }
    }

    /// Items written.
    #[must_use]
    pub const fn items(&self) -> u64 {
        self.items
    }

    /// The bytes written since the last call (the header first).
    pub fn take_bytes(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.buf)
    }

    fn head(&mut self, kind: u8, at: u64) {
        self.items += 1;
        self.buf.push(kind);
        self.buf.extend_from_slice(&at.to_le_bytes());
    }
}

const fn ring(d: Dir) -> u8 {
    match d {
        Dir::M2d => 0,
        Dir::D2m => 1,
    }
}

impl TranscriptSink for Writer {
    fn entry(&mut self, e: &Entry<'_>) {
        let n = e.bytes.len().min(MAX_RECORD_BYTES);
        self.head(
            match e.dir {
                Dir::M2d => KIND_M2D,
                Dir::D2m => KIND_D2M,
            },
            e.at,
        );
        self.buf.extend_from_slice(&(n as u16).to_le_bytes());
        self.buf.extend_from_slice(&e.bytes[..n]);
    }

    fn wipe(&mut self, dir: Dir, at: u64) {
        self.head(KIND_WIPE, at);
        self.buf.push(ring(dir));
    }

    fn desync(&mut self, dir: Dir, at: u64, from: u16, to: u16) {
        self.head(KIND_DESYNC, at);
        self.buf.push(ring(dir));
        self.buf.extend_from_slice(&from.to_le_bytes());
        self.buf.extend_from_slice(&to.to_le_bytes());
    }

    fn reg_write(&mut self, at: u64, addr: u32, value: u16) {
        self.head(KIND_REG, at);
        self.buf.extend_from_slice(&addr.to_le_bytes());
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn irq(&mut self, at: u64, net: u16) {
        self.head(KIND_IRQ, at);
        self.buf.extend_from_slice(&net.to_le_bytes());
    }
}

/// A reader over a file's bytes: a field cut short is [`MditError::Truncated`] at its first byte.
struct Rd<'a>(Cursor<'a>);

impl<'a> Rd<'a> {
    fn short(&self) -> MditError {
        MditError::Truncated(self.0.pos())
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], MditError> {
        self.0.take(n).ok_or_else(|| self.short())
    }
    fn u8(&mut self) -> Result<u8, MditError> {
        self.0.u8().ok_or_else(|| self.short())
    }
    fn u16(&mut self) -> Result<u16, MditError> {
        self.0.le_u16().ok_or_else(|| self.short())
    }
    fn u32(&mut self) -> Result<u32, MditError> {
        self.0.le_u32().ok_or_else(|| self.short())
    }
    fn u64(&mut self) -> Result<u64, MditError> {
        self.0.le_u64().ok_or_else(|| self.short())
    }
    fn dir(&mut self) -> Result<Dir, MditError> {
        let at = self.0.pos();
        match self.u8()? {
            0 => Ok(Dir::M2d),
            1 => Ok(Dir::D2m),
            r => Err(MditError::Ring(r, at)),
        }
    }
}

/// Reads a whole file: its header and its transcript.
///
/// # Errors
///
/// [`MditError`] for what it cannot take whole.
pub fn decode(bytes: &[u8]) -> Result<(Header, Transcript), MditError> {
    if bytes.len() < HEADER_BYTES {
        return Err(if bytes.starts_with(&MAGIC) || bytes.len() < MAGIC.len() {
            MditError::Truncated(bytes.len())
        } else {
            MditError::Magic
        });
    }
    if bytes[0..4] != MAGIC {
        return Err(MditError::Magic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != VERSION {
        return Err(MditError::Version(version));
    }
    let mut fw = [0u8; 8];
    fw.copy_from_slice(&bytes[8..16]);
    let header = Header {
        mode: Mode::of(bytes[6]),
        firmware: u64::from_le_bytes(fw),
    };
    let mut r = Rd(Cursor::at(bytes, HEADER_BYTES));
    let mut t = Transcript::new();
    while r.0.remaining() > 0 {
        let start = r.0.pos();
        let kind = r.u8()?;
        let at = r.u64()?;
        let item = match kind {
            KIND_M2D | KIND_D2M => {
                let n = r.u16()?;
                if usize::from(n) > MAX_RECORD_BYTES {
                    return Err(MditError::TooLong(n, start));
                }
                Item::Record(Record {
                    dir: if kind == KIND_M2D { Dir::M2d } else { Dir::D2m },
                    at,
                    bytes: r.take(usize::from(n))?.to_vec(),
                })
            }
            KIND_WIPE => Item::Wipe { dir: r.dir()?, at },
            KIND_DESYNC => Item::Desync {
                dir: r.dir()?,
                at,
                from: r.u16()?,
                to: r.u16()?,
            },
            KIND_REG => Item::RegWrite {
                at,
                addr: r.u32()?,
                value: r.u16()?,
            },
            KIND_IRQ => Item::Irq { at, net: r.u16()? },
            k => return Err(MditError::Kind(k, start)),
        };
        t.items.push(item);
    }
    Ok((header, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every item kind written and read back; each refusal named.
    #[test]
    fn a_file_round_trips_and_a_bad_one_is_refused() {
        let h = Header {
            mode: Mode::Lle,
            firmware: 0x0123_4567_89AB_CDEF,
        };
        let mut w = Writer::new(&h);
        // synthetic records: a header's worth of counting bytes, one short one
        let rec: Vec<u8> = (0u8..14).collect();
        w.entry(&Entry {
            dir: Dir::M2d,
            at: 5,
            bytes: &rec,
        });
        w.entry(&Entry {
            dir: Dir::D2m,
            at: 6,
            bytes: &rec[..3],
        });
        w.wipe(Dir::D2m, 7);
        w.desync(Dir::M2d, 8, 3, 9);
        w.reg_write(9, 0x0601_0040, 0xBEEF);
        w.irq(10, 0x405);
        assert_eq!(w.items(), 6);
        let bytes = w.take_bytes();
        assert!(w.take_bytes().is_empty(), "taken");
        let (h2, t) = decode(&bytes).unwrap();
        assert_eq!(h2, h);
        let mut want = Transcript::new();
        want.entry(&Entry {
            dir: Dir::M2d,
            at: 5,
            bytes: &rec,
        });
        want.entry(&Entry {
            dir: Dir::D2m,
            at: 6,
            bytes: &rec[..3],
        });
        want.wipe(Dir::D2m, 7);
        want.desync(Dir::M2d, 8, 3, 9);
        want.reg_write(9, 0x0601_0040, 0xBEEF);
        want.irq(10, 0x405);
        assert_eq!(t, want);
        // refusals
        assert_eq!(decode(b"MDIX").unwrap_err(), MditError::Magic);
        assert_eq!(decode(b"MDIT").unwrap_err(), MditError::Truncated(4));
        let mut v2 = bytes.clone();
        v2[4] = 2;
        assert_eq!(decode(&v2).unwrap_err(), MditError::Version(2));
        let cut = &bytes[..bytes.len() - 1];
        // the last item's net cut short: refused at that field's first byte
        assert_eq!(decode(cut).unwrap_err(), MditError::Truncated(bytes.len() - 2));
        let mut odd = h.encode().to_vec();
        odd.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(decode(&odd).unwrap_err(), MditError::Kind(9, HEADER_BYTES));
        let mut ring = h.encode().to_vec();
        ring.extend_from_slice(&[KIND_WIPE, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        assert_eq!(decode(&ring).unwrap_err(), MditError::Ring(2, HEADER_BYTES + 9));
        let mut long = h.encode().to_vec();
        long.extend_from_slice(&[KIND_M2D, 0, 0, 0, 0, 0, 0, 0, 0]);
        long.extend_from_slice(&(MAX_RECORD_BYTES as u16 + 1).to_le_bytes());
        assert_eq!(
            decode(&long).unwrap_err(),
            MditError::TooLong(MAX_RECORD_BYTES as u16 + 1, HEADER_BYTES)
        );
        // an empty transcript is a header
        let (_, e) = decode(&Writer::new(&h).take_bytes()).unwrap();
        assert_eq!(e, Transcript::new());
        assert_eq!(Mode::of(9), Mode::Other);
    }

    /// The longest record the later layout's d2m ring holds (499 elements: a length of 991, 997 bytes) is written and
    /// read back whole.
    #[test]
    fn the_longest_rings_record_is_carried_whole() {
        let rec: Vec<u8> = (0..997u16).map(|i| i.to_le_bytes()[0]).collect();
        let mut w = Writer::new(&Header {
            mode: Mode::Lle,
            firmware: 0,
        });
        w.entry(&Entry {
            dir: Dir::D2m,
            at: 1,
            bytes: &rec,
        });
        let (_, t) = decode(&w.take_bytes()).unwrap();
        let got: Vec<_> = t.records().map(|r| &r.bytes).collect();
        assert_eq!(got, [&rec]);
    }
}
