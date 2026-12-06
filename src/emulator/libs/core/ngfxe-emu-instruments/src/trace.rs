// SPDX-License-Identifier: MPL-2.0

//! DR4T, the MMIO trace (`--trace`). Version 1: a 32-byte little-endian header (the magic `DR4T`, the version, the
//! record size, a reserved word, the firmware and machine-configuration hashes, both FNV-1a-64,
//! `docs/formats/hash-folds.md#fnv-1a-64-over-bytes`), then one 32-byte record per [`TraceRec`].
//!
//! Version 2 (LLE mode, where the DSP is a bus master; HLE mode writes version 1): the same header at version 2, and
//! 40-byte records: version 1's 32 bytes, the master at byte 32 ([`TraceRec::master`], the index in the node's master
//! table: MCU 0, BRAIN's DMA 1, DSP 2 on the UPP node), then seven reserved zero bytes. The reader takes both.
//!
//! # Record order
//!
//! Records queue on the context's trace channel ([`ngfxe_emu_core::Effects::trace`]) in the order the bus observer
//! writes them ([`crate::observer`]). A device writes its own records from inside its callback (the OSMO window's
//! closed message: tag OSMO, size 0, the message's length as the value, its class and bits as flags, its channel as
//! `aux`). DMA units' accesses carry pc 0. The node drains the channel into a [`Dr4tWriter`] at least once per step,
//! and the frontend appends the writer's bytes to the file ([`Dr4tWriter::take_bytes`]). The writer is not state: a
//! restored run's file holds only the records after the restore.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use ngfxe_emu_core::TraceRec;
pub use ngfxe_emu_core::trace::tag;

use ngfxe_bytes::endian::{le_u32, le_u64};
use ngfxe_digest::fnv::FNV1A64_OFFSET;
use ngfxe_digest::fold;

/// `DR4T`, little-endian.
pub const MAGIC: u32 = 0x5434_5244;
/// The version HLE mode writes.
pub const VERSION: u32 = 1;
/// The header's and each version-1 record's size on disk.
pub const RECORD_BYTES: usize = 32;
/// The version with the master byte, written in LLE mode.
pub const VERSION_2: u32 = 2;
/// A version-2 record's size on disk: version 1's, the master, seven reserved bytes.
pub const RECORD_BYTES_V2: usize = 40;

/// The header.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Header {
    /// The format version.
    pub version: u32,
    /// The record size on disk.
    pub rec_size: u32,
    /// Reserved (written 0; kept so a file re-writes byte for byte).
    pub reserved: u32,
    /// FNV-1a-64 of the MCU image.
    pub firmware_hash: u64,
    /// The machine configuration hash: FNV-1a-64 of `"<board>+<silicon>+<companion>"`.
    pub config_hash: u64,
}

impl Header {
    /// The version-1 header for a machine's two identities.
    #[must_use]
    pub const fn new(firmware_hash: u64, config_hash: u64) -> Header {
        Header {
            version: VERSION,
            rec_size: RECORD_BYTES as u32,
            reserved: 0,
            firmware_hash,
            config_hash,
        }
    }

    /// The version-2 header.
    #[must_use]
    pub const fn v2(firmware_hash: u64, config_hash: u64) -> Header {
        Header {
            version: VERSION_2,
            rec_size: RECORD_BYTES_V2 as u32,
            reserved: 0,
            firmware_hash,
            config_hash,
        }
    }

    /// Its 32 bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; RECORD_BYTES] {
        let mut h = [0u8; RECORD_BYTES];
        h[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        h[4..8].copy_from_slice(&self.version.to_le_bytes());
        h[8..12].copy_from_slice(&self.rec_size.to_le_bytes());
        h[12..16].copy_from_slice(&self.reserved.to_le_bytes());
        h[16..24].copy_from_slice(&self.firmware_hash.to_le_bytes());
        h[24..32].copy_from_slice(&self.config_hash.to_le_bytes());
        h
    }

    /// The magic and the header from a file's first 32 bytes ([`Header::encode`]'s layout); `None` when shorter.
    pub(crate) fn decode(b: &[u8]) -> Option<(u32, Header)> {
        let header = Header {
            version: le_u32(b, 4)?,
            rec_size: le_u32(b, 8)?,
            reserved: le_u32(b, 12)?,
            firmware_hash: le_u64(b, 16)?,
            config_hash: le_u64(b, 24)?,
        };
        Some((le_u32(b, 0)?, header))
    }

    /// The record size this header frames; `None` for a version and size the reader does not know.
    pub(crate) fn record_bytes(&self) -> Option<usize> {
        match (self.version, self.rec_size as usize) {
            (VERSION, RECORD_BYTES) => Some(RECORD_BYTES),
            (VERSION_2, RECORD_BYTES_V2) => Some(RECORD_BYTES_V2),
            _ => None,
        }
    }
}

/// A record's 32 bytes (packed, little-endian).
#[must_use]
pub fn encode(r: &TraceRec) -> [u8; RECORD_BYTES] {
    let mut b = [0u8; RECORD_BYTES];
    b[0..8].copy_from_slice(&r.ts.to_le_bytes());
    b[8..12].copy_from_slice(&r.pc.to_le_bytes());
    b[12..16].copy_from_slice(&r.addr.to_le_bytes());
    b[16..20].copy_from_slice(&r.value.to_le_bytes());
    b[20] = r.size;
    b[21] = u8::from(r.is_write);
    b[22] = r.tag;
    b[23] = r.flags;
    b[24..28].copy_from_slice(&r.aux.to_le_bytes());
    b[28..32].copy_from_slice(&r.lr.to_le_bytes());
    b
}

/// A record's 40 bytes in version 2.
#[must_use]
pub fn encode_v2(r: &TraceRec) -> [u8; RECORD_BYTES_V2] {
    let mut b = [0u8; RECORD_BYTES_V2];
    b[..RECORD_BYTES].copy_from_slice(&encode(r));
    b[RECORD_BYTES] = r.master.0;
    b
}

/// A record from its 32 bytes; `None` when `b` is shorter or the direction byte is neither 0 nor 1 (such a record
/// could not be re-written byte for byte).
#[must_use]
pub fn decode(b: &[u8]) -> Option<TraceRec> {
    if b.len() < RECORD_BYTES || b[21] > 1 {
        return None;
    }
    Some(TraceRec {
        ts: le_u64(b, 0)?,
        pc: le_u32(b, 8)?,
        addr: le_u32(b, 12)?,
        value: le_u32(b, 16)?,
        size: b[20],
        is_write: b[21] != 0,
        tag: b[22],
        flags: b[23],
        aux: le_u32(b, 24)?,
        lr: le_u32(b, 28)?,
        master: ngfxe_emu_core::MasterId::MCU,
    })
}

/// A version-2 record from its 40 bytes; `None` when `b` is shorter, the direction byte is neither 0 nor 1, or a
/// reserved byte is set.
#[must_use]
pub fn decode_v2(b: &[u8]) -> Option<TraceRec> {
    if b.len() < RECORD_BYTES_V2 || b[RECORD_BYTES + 1..RECORD_BYTES_V2].iter().any(|&x| x != 0) {
        return None;
    }
    let mut r = decode(b)?;
    r.master = ngfxe_emu_core::MasterId(b[RECORD_BYTES]);
    Some(r)
}

/// A record of `rec` bytes.
pub(crate) fn decode_sized(b: &[u8], rec: usize) -> Option<TraceRec> {
    if rec == RECORD_BYTES_V2 {
        decode_v2(b)
    } else {
        decode(b)
    }
}

/// A trace being written; the bytes wait here until the frontend takes them.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Dr4tWriter {
    buf: Vec<u8>,
    n: u64,
    v2: bool,
}

impl Dr4tWriter {
    /// A trace with `header` written first.
    #[must_use]
    pub fn new(header: &Header) -> Dr4tWriter {
        Dr4tWriter {
            buf: header.encode().to_vec(),
            n: 0,
            v2: header.version == VERSION_2,
        }
    }

    /// One record, in the header's version.
    pub fn record(&mut self, r: &TraceRec) {
        if self.v2 {
            self.buf.extend_from_slice(&encode_v2(r));
        } else {
            self.buf.extend_from_slice(&encode(r));
        }
        self.n += 1;
    }

    /// Records written (the end-of-run `trace     N record(s)`).
    #[must_use]
    pub const fn records(&self) -> u64 {
        self.n
    }

    /// The bytes not yet taken.
    #[must_use]
    pub fn pending(&self) -> &[u8] {
        &self.buf
    }

    /// Takes the bytes not yet taken (the header first, then records).
    pub fn take_bytes(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.buf)
    }
}

/// Why a DR4T file does not read.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Dr4tError {
    /// Shorter than its header.
    Short(usize),
    /// Not `DR4T`.
    Magic(u32),
    /// Another version or record size.
    Version {
        /// The file's version.
        version: u32,
        /// The file's record size.
        rec_size: u32,
    },
    /// Bytes after the last whole record.
    Trailing(usize),
    /// A record whose direction byte is neither 0 nor 1.
    Record(usize),
}

impl fmt::Display for Dr4tError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Dr4tError::Short(n) => write!(f, "a DR4T trace of {n} bytes has no header"),
            Dr4tError::Magic(m) => write!(f, "magic 0x{m:08X} is not DR4T"),
            Dr4tError::Version { version, rec_size } => write!(
                f,
                "DR4T version {version} with {rec_size}-byte records; this reader knows version {VERSION} with \
                 {RECORD_BYTES} and version {VERSION_2} with {RECORD_BYTES_V2}"
            ),
            Dr4tError::Trailing(n) => write!(f, "{n} trailing bytes after the last whole record"),
            Dr4tError::Record(i) => write!(f, "record {i}: a direction byte that is neither 0 nor 1"),
        }
    }
}

impl core::error::Error for Dr4tError {}

/// A DR4T file, read (every record checked; the records decode on demand).
#[derive(Clone, Copy, Debug)]
pub struct Dr4t<'a> {
    /// The header.
    pub header: Header,
    body: &'a [u8],
    /// The record size.
    rec: usize,
}

impl<'a> Dr4t<'a> {
    /// Reads a file of either version, whole records only.
    ///
    /// # Errors
    ///
    /// [`Dr4tError`].
    pub fn read(bytes: &'a [u8]) -> Result<Dr4t<'a>, Dr4tError> {
        if bytes.len() < RECORD_BYTES {
            return Err(Dr4tError::Short(bytes.len()));
        }
        let (magic, header) = Header::decode(bytes).ok_or(Dr4tError::Short(bytes.len()))?;
        if magic != MAGIC {
            return Err(Dr4tError::Magic(magic));
        }
        let rec = header.record_bytes().ok_or(Dr4tError::Version {
            version: header.version,
            rec_size: header.rec_size,
        })?;
        let body = &bytes[RECORD_BYTES..];
        if !body.len().is_multiple_of(rec) {
            return Err(Dr4tError::Trailing(body.len() % rec));
        }
        if let Some(i) = body.chunks_exact(rec).position(|b| decode_sized(b, rec).is_none()) {
            return Err(Dr4tError::Record(i));
        }
        Ok(Dr4t { header, body, rec })
    }

    /// How many records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.body.len() / self.rec
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.body.is_empty()
    }

    /// Record `i`.
    #[must_use]
    pub fn get(&self, i: usize) -> Option<TraceRec> {
        decode_sized(self.body.get(i * self.rec..(i + 1) * self.rec)?, self.rec)
    }

    /// Every record, in order.
    pub fn records(&self) -> impl Iterator<Item = TraceRec> + 'a {
        let rec = self.rec;
        self.body.chunks_exact(rec).filter_map(move |b| decode_sized(b, rec))
    }

    /// The file again, from its header and records: byte for byte what was read.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut w = Dr4tWriter::new(&self.header);
        for r in self.records() {
            w.record(&r);
        }
        w.take_bytes()
    }
}

/// The boot-order check over a boot's DR4T trace, and its fold
/// (`docs/formats/hash-folds.md#the-boot-order-trace-fold`), held to `tests/golden/boot-order-trace-fold.json`.
/// Order is the claim: the expectations are walked strictly forward, each searched for after the record that matched
/// the previous one. The fold is FNV-1a-64 over the MMIO records up to and including the last matched
/// expectation ([`fold::boot_order_record`]).
pub mod boot_order {
    use super::{Dr4t, TraceRec, fold, tag};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// A build the boot-order check holds to its golden fold.
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
    pub struct Profile {
        /// The golden's key.
        pub name: &'static str,
        /// The decrypted MCU image the golden was recorded on, relative to the corpus root.
        pub image: &'static str,
        /// The pc whose EBUSC+0x08 write carries the SRAM probe's outcome (the value alone passes a broken model: 06.34
        /// writes 0x0003 unconditionally at 0x011B7494 first) \[C\].
        pub deciding_pc: u32,
        /// Where the timer calibration stores K, a landmark per build \[C\]; the check reads it from the end
        /// snapshot's RAM ([`K_REFUSED`]).
        pub k_addr: u32,
        /// `hw_cbus_init`'s low pc where it is established \[C\] (carried; no expectation reads it).
        pub cbus_init_pc_lo: Option<u32>,
    }

    /// The check's two builds, in its order.
    pub const PROFILES: [Profile; 2] = [
        Profile {
            name: "0408",
            image: "2-firmware/decrypted/dec_0408.bin",
            deciding_pc: 0x013F_1182,
            k_addr: 0x0003_5078,
            cbus_init_pc_lo: Some(0x013F_1212),
        },
        Profile {
            name: "0634",
            image: "2-firmware/decrypted/dec_0634.bin",
            deciding_pc: 0x011B_74A0,
            k_addr: 0x0005_F644,
            cbus_init_pc_lo: None,
        },
    ];

    /// The check's budget, past the calibration's store (on 04.08 K reads the pre-seeded 0x20 at 300,000 steps and
    /// 0x19D at 500,000) \[C\].
    pub const STEPS: u64 = 6_000_000;

    /// The values of K the check refuses \[C\] (the calibration routine's disassembly, `0x0134C194` to `0x0134C1F0` on
    /// 04.08):
    /// - 0: no K at all;
    /// - 1: a wrong answer that passes a non-zero guard: when every MMIO read returns 0, both wait loops exit on their
    ///   first pass, the counting loop never runs, and K = `__rt_udiv(S, S)` = 1;
    /// - 0x20: the seed stored at `0x0134C1A4` before the loops, left by a calibration that never stores.
    ///
    /// No band around a predicted K: the timer's rate has not been measured on a phone.
    pub const K_REFUSED: [u32; 3] = [0, 1, 0x20];

    /// One expectation of the walk.
    #[derive(Copy, Clone, Debug)]
    pub struct Expectation {
        /// Its label.
        pub label: &'static str,
        /// Matching records wanted.
        pub want: u32,
        /// The predicate, given a record and the profile's deciding pc.
        pub pred: fn(&TraceRec, u32) -> bool,
    }

    fn is_w(r: &TraceRec, addr: u32, val: u32) -> bool {
        r.tag == tag::MMIO && r.is_write && r.addr == addr && r.size == 2 && r.value == val
    }

    /// The twelve expectations, in order. The EBUSC write is keyed on the profile's deciding pc, never on its value.
    pub const EXPECTATIONS: [Expectation; 12] = [
        Expectation {
            label: "BRAIN+0x00 <- 0x2800",
            want: 1,
            pred: |r, _| is_w(r, 0x0610_0000, 0x2800),
        },
        Expectation {
            label: "SRAM probe: 0x03000000 <- 0xAAAA",
            want: 1,
            pred: |r, _| r.tag == tag::MEM && r.is_write && r.addr == 0x0300_0000 && r.value == 0xAAAA,
        },
        Expectation {
            label: "SRAM probe: 0x03000002 <- 0x5555",
            want: 1,
            pred: |r, _| r.tag == tag::MEM && r.is_write && r.addr == 0x0300_0002 && r.value == 0x5555,
        },
        Expectation {
            label: "EBUSC+0x08 written at the deciding pc",
            want: 1,
            pred: |r, pc| r.tag == tag::MMIO && r.is_write && r.addr == 0x0600_C008 && r.pc.checked_sub(4) == Some(pc),
        },
        Expectation {
            label: "seven CTSI mask-set registers <- 0xFFFF",
            want: 7,
            pred: |r, _| {
                r.tag == tag::MMIO
                    && r.is_write
                    && r.value == 0xFFFF
                    && (0x0601_0008..=0x0601_0020).contains(&r.addr)
                    && (r.addr - 0x0601_0008) % 2 == 0
            },
        },
        Expectation {
            label: "CTSIMCUIMMR +0x24 <- 0x0010",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0024, 0x0010),
        },
        Expectation {
            label: "CTSIMCUIMMR +0x24 <- 0x0001",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0024, 0x0001),
        },
        Expectation {
            label: "CTSIMCUFMMR +0x28 <- 0x0010",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0028, 0x0010),
        },
        Expectation {
            label: "CTSIMCUFMMR +0x28 <- 0x0001",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0028, 0x0001),
        },
        Expectation {
            label: "hw_cbus_init: UIF+0x30 <- 0x4B",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0430, 0x004B),
        },
        Expectation {
            label: "hw_cbus_init: CTSI+0x36 <- 0x0040, after the divider",
            want: 1,
            pred: |r, _| is_w(r, 0x0601_0036, 0x0040),
        },
        Expectation {
            label: "the timer calibration: CTSI+0x0112 read",
            want: 1,
            pred: |r, _| r.tag == tag::MMIO && !r.is_write && r.addr == 0x0601_0112,
        },
    ];

    /// The walk's outcome.
    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    pub struct Outcome {
        /// Per expectation, `(found, want)`.
        pub found: Vec<(u32, u32)>,
        /// Expectations not met.
        pub failures: usize,
        /// Records folded: through the last matched expectation.
        pub fold_end: usize,
        /// The fold (the golden).
        pub fold: u64,
        /// Records in the trace.
        pub records: usize,
    }

    impl Outcome {
        /// The check's two lines: `TRACEFOLD <profile> <fold> over <n> records` and the summary.
        #[must_use]
        pub fn lines(&self, profile: &str) -> [String; 2] {
            let met = self.found.len() - self.failures;
            [
                format!("TRACEFOLD {profile} {:016x} over {} records", self.fold, self.fold_end),
                format!(
                    "boot order[{profile}]: {met}/{} ordered expectations met over {} records",
                    self.found.len(),
                    self.records
                ),
            ]
        }
    }

    /// Walks `trace` forward through [`EXPECTATIONS`] with the profile's deciding pc and folds its window.
    #[must_use]
    pub fn check(trace: &Dr4t<'_>, deciding_pc: u32) -> Outcome {
        let recs: Vec<TraceRec> = trace.records().collect();
        let (mut i, mut failures, mut fold_end) = (0usize, 0usize, 0usize);
        let mut found_all = Vec::with_capacity(EXPECTATIONS.len());
        for e in &EXPECTATIONS {
            let mut found = 0u32;
            let mut j = i;
            while j < recs.len() && found < e.want {
                if (e.pred)(&recs[j], deciding_pc) {
                    found += 1;
                    i = j + 1;
                }
                j += 1;
            }
            if found < e.want {
                failures += 1;
            } else {
                fold_end = i;
            }
            found_all.push((found, e.want));
        }
        let mut h = super::FNV1A64_OFFSET;
        for r in recs[..fold_end].iter().filter(|r| r.tag == tag::MMIO) {
            h = fold::boot_order_record(h, r.addr, r.value, r.size, r.is_write);
        }
        Outcome {
            found: found_all,
            failures,
            fold_end,
            fold: h,
            records: recs.len(),
        }
    }
}

/// A one-line description of a record, for diagnostics.
#[must_use]
pub fn describe(r: &TraceRec) -> String {
    format!(
        "ts={} pc=0x{:08X} {} 0x{:08X} = 0x{:08X} size {} tag {} flags 0x{:02X} aux {} lr=0x{:08X}",
        r.ts,
        r.pc,
        if r.is_write { "W" } else { "R" },
        r.addr,
        r.value,
        r.size,
        r.tag,
        r.flags,
        r.aux,
        r.lr
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ts: u64, addr: u32, value: u32, write: bool, t: u8) -> TraceRec {
        TraceRec {
            ts,
            pc: 0x0109_0046,
            addr,
            value,
            size: 2,
            is_write: write,
            tag: t,
            flags: 0,
            aux: 0,
            lr: 0x0134_BE1A,
            master: ngfxe_emu_core::MasterId::MCU,
        }
    }

    /// Version 2 carries the master at byte 32 and re-writes byte for byte; a set reserved byte is refused; version 1
    /// records read as the MCU's.
    #[test]
    fn version_2_carries_the_master() {
        let dsp = ngfxe_emu_core::MasterId(2);
        let mut w = Dr4tWriter::new(&Header::v2(5, 7));
        let hdr = w.pending().to_vec();
        assert_eq!(&hdr[4..16], &[2, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0]);
        let mcu = rec(16, 0x0601_0004, 0x80, true, tag::MMIO);
        let by_dsp = TraceRec {
            master: dsp,
            ..rec(17, 0x0001_0040, 0x0AA9, false, tag::MMIO)
        };
        w.record(&mcu);
        w.record(&by_dsp);
        let bytes = w.take_bytes();
        assert_eq!(bytes.len(), 32 + 2 * 40);
        assert_eq!(&bytes[32..64], &encode(&mcu), "version 1's bytes first");
        assert_eq!(bytes[32 + 40 + 32], 2, "the master");
        let t = Dr4t::read(&bytes).unwrap();
        assert_eq!((t.header.version, t.len()), (VERSION_2, 2));
        assert_eq!(t.records().collect::<Vec<_>>(), [mcu, by_dsp]);
        assert_eq!(t.write(), bytes, "re-written byte for byte");
        let mut bad = bytes.clone();
        bad[32 + 33] = 1;
        assert_eq!(Dr4t::read(&bad).unwrap_err(), Dr4tError::Record(0));
        // version 1 has no master column: every record reads as the MCU's
        let mut w1 = Dr4tWriter::new(&Header::new(5, 7));
        w1.record(&by_dsp);
        let t1 = w1.take_bytes();
        assert_eq!(
            Dr4t::read(&t1).unwrap().get(0).unwrap().master,
            ngfxe_emu_core::MasterId::MCU
        );
    }

    #[test]
    fn the_header_and_records_are_the_recorded_bytes() {
        let mut w = Dr4tWriter::new(&Header::new(0x6858_9435_82B3_AD4F, 7));
        let hdr = w.pending().to_vec();
        assert_eq!(&hdr[0..4], b"DR4T", "the magic reads DR4T on disk");
        assert_eq!(&hdr[4..16], &[1, 0, 0, 0, 32, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&hdr[16..24], &0x6858_9435_82B3_AD4Fu64.to_le_bytes());
        w.record(&rec(16, 0x0601_0004, 0x80, true, tag::MMIO));
        assert_eq!(w.records(), 1);
        let bytes = w.take_bytes();
        assert_eq!(bytes.len(), 64);
        assert_eq!(&bytes[32..40], &16u64.to_le_bytes());
        assert_eq!(&bytes[52..56], &[2, 1, 0, 0], "size, is_write, tag, flags");
        assert!(w.pending().is_empty(), "taken");
        let t = Dr4t::read(&bytes).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t.get(0), Some(rec(16, 0x0601_0004, 0x80, true, tag::MMIO)));
        assert_eq!(t.write(), bytes, "re-written byte for byte");
    }

    #[test]
    fn the_reader_refuses_what_it_does_not_know() {
        let mut w = Dr4tWriter::new(&Header::new(0, 0));
        w.record(&rec(1, 2, 3, false, tag::MMIO));
        let mut b = w.take_bytes();
        assert_eq!(Dr4t::read(&b[..5]).unwrap_err(), Dr4tError::Short(5));
        b.push(0);
        assert_eq!(Dr4t::read(&b).unwrap_err(), Dr4tError::Trailing(1));
        b.pop();
        b[32 + 21] = 2;
        assert_eq!(Dr4t::read(&b).unwrap_err(), Dr4tError::Record(0));
        b[32 + 21] = 0;
        b[4] = 2;
        assert!(
            matches!(
                Dr4t::read(&b),
                Err(Dr4tError::Version {
                    version: 2,
                    rec_size: 32
                })
            ),
            "version 2 has 40-byte records"
        );
        b[4] = 3;
        assert!(matches!(Dr4t::read(&b), Err(Dr4tError::Version { version: 3, .. })));
        b[0] = 0;
        assert!(matches!(Dr4t::read(&b), Err(Dr4tError::Magic(_))));
    }

    #[test]
    fn the_boot_order_walk_is_ordered_and_folds_its_window() {
        let mut w = Dr4tWriter::new(&Header::new(0, 0));
        let deciding = 0x013F_1182u32;
        let mut push = |r: TraceRec| w.record(&r);
        push(rec(1, 0x0601_0112, 0, false, tag::MMIO)); // the timer calibration's read, too early: not counted
        push(rec(2, 0x0610_0000, 0x2800, true, tag::MMIO));
        push(rec(3, 0x0300_0000, 0xAAAA, true, tag::MEM));
        push(rec(4, 0x0300_0002, 0x5555, true, tag::MEM));
        push(TraceRec {
            pc: deciding + 4,
            ..rec(5, 0x0600_C008, 3, true, tag::MMIO)
        });
        for k in 0..7u32 {
            push(rec(6, 0x0601_0008 + 2 * k, 0xFFFF, true, tag::MMIO));
        }
        push(rec(7, 0x0601_0024, 0x10, true, tag::MMIO));
        push(rec(8, 0x0601_0024, 0x01, true, tag::MMIO));
        push(rec(9, 0x0601_0028, 0x10, true, tag::MMIO));
        push(rec(10, 0x0601_0028, 0x01, true, tag::MMIO));
        push(rec(11, 0x0601_0430, 0x4B, true, tag::MMIO));
        push(rec(12, 0x0601_0036, 0x40, true, tag::MMIO));
        push(rec(13, 0x0601_0112, 0x9F, false, tag::MMIO));
        push(rec(14, 0x0601_0000, 0, false, tag::MMIO)); // past the window: not folded
        let bytes = w.take_bytes();
        let t = Dr4t::read(&bytes).unwrap();
        let o = boot_order::check(&t, deciding);
        assert_eq!(o.failures, 0);
        assert_eq!(o.fold_end, t.len() - 1);
        let mut h = FNV1A64_OFFSET;
        for r in t.records().take(o.fold_end).filter(|r| r.tag == tag::MMIO) {
            h = fold::boot_order_record(h, r.addr, r.value, r.size, r.is_write);
        }
        assert_eq!(o.fold, h);
        assert_eq!(
            o.lines("0408")[1],
            format!(
                "boot order[0408]: 12/12 ordered expectations met over {} records",
                t.len()
            )
        );
        // keyed on the deciding pc: another pc misses the EBUSC write, and the walk says so
        let miss = boot_order::check(&t, deciding + 2);
        assert_eq!(miss.failures, 1);
        assert_eq!(miss.found[3], (0, 1));
    }
}
