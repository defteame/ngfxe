// SPDX-License-Identifier: MPL-2.0

//! LST1, the lockstep trace (`docs/formats/lst1.md`): its records, byte for byte, a writer, a streaming reader and a
//! replayer that re-executes a trace on this core. The `S` record's fold is `ngfxe_digest::fold::lst1`.
//!
//! The core hands the writer ([`Lst1Writer`]) `S` and the `A`, `P`, `F`, `I` events through its bus while the bus
//! keeps them ([`MgbaBus::lst1`]: the step's item 14, [`Arm7tdmi::traced_step`], the delivery), and the tap hands it
//! the data records. The node adds `Q`, its CPU reset ([`Lst1Writer::event`]); the harness adds `H`, a byte written
//! on the boot ROM's behalf ([`Lst1Writer::harness_byte`]).
//!
//! The replayer ([`replay`]) injects every data read from the trace and compares everything the core produces with it
//! as bytes: the `S` record before each instruction, each data record (a write's value included), the state (and
//! banked registers) after every event. An access the part refuses is refused here by the same rule
//! ([`ReplayBus::new`]), so this core takes the data abort itself and its base-updated registers are compared, not
//! adopted. Fetches read the header's memory, kept current by the core's writes and the harness's bytes. What the
//! header does not carry, the replayer does without: no wait states, refusals named in its own words, steps counted
//! from 0 at the trace's start.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_bytes::ByteStream;
use ngfxe_bytes::endian::le_u32;

use crate::abort::SourceBuf;
use crate::bus::{Ack, ArmBus, Data, FetchRegion, WaitStates};
use crate::mgba::cpu::Arm7tdmi;
use crate::mgba::lst1cmp::Lst1Rec;
use crate::mgba::{MgbaBus, TapKind};
use crate::regs::{PC, StepResult, psr};
use crate::variant::CoreVariant;
use ngfxe_emu_core::Origin;

/// The size of an `S` record.
pub const STEP_RECORD_LEN: usize = 9;
/// The size of a state record (`Z`, `I`, `F`, `Q`, `A`, `P`).
pub const STATE_RECORD_LEN: usize = 1 + 19 * 4;
/// The size of a `B` record.
pub const BANKED_RECORD_LEN: usize = 1 + 49 * 4;
/// The size of an `R`/`W`/`H` record.
pub const DATA_RECORD_LEN: usize = 10;

/// The region kinds, as the header carries them.
pub mod kind {
    /// Nothing decodes it.
    pub const UNMAPPED: u32 = 0;
    /// RAM.
    pub const RAM: u32 = 1;
    /// ROM: a write is dropped.
    pub const ROM: u32 = 2;
    /// Flash: a backing and a command state machine that takes the writes.
    pub const FLASH: u32 = 3;
    /// A device, no backing.
    pub const MMIO: u32 = 4;
}

#[inline(always)]
fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Word `at` of a record or header (the 0 fallback is never read: every record holds all its words).
#[inline(always)]
pub(crate) fn word(b: &[u8], at: usize) -> u32 {
    le_u32(b, at).unwrap_or(0)
}

/// A 10-byte record: `tag`, size, address, value.
fn sized_record(tag: u8, size: u8, addr: u32, value: u32) -> [u8; DATA_RECORD_LEN] {
    let mut b = [0u8; DATA_RECORD_LEN];
    b[0] = tag;
    b[1] = size;
    put(&mut b, 2, addr);
    put(&mut b, 6, value);
    b
}

/// An `R`/`W` record: kind, size, address, value.
#[must_use]
pub fn data_record(kind: TapKind, size: u8, addr: u32, value: u32) -> [u8; DATA_RECORD_LEN] {
    sized_record(kind.tag(), size, addr, value)
}

/// An `H` record: a byte the harness wrote on the boot ROM's behalf.
#[must_use]
pub(crate) fn harness_byte_record(addr: u32, value: u8) -> [u8; DATA_RECORD_LEN] {
    sized_record(b'H', 1, addr, u32::from(value))
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The `S` record's fold of r0–r14 and `CPSR & 0xF00000FF` ([`ngfxe_digest::fold::lst1`]).
    #[must_use]
    pub fn lst1_fold(&self) -> u32 {
        let r: [u32; 15] = core::array::from_fn(|k| self.core.gprs[k]);
        ngfxe_digest::fold::lst1(&r, self.core.cpsr)
    }

    /// The next instruction's address with bit 0 = Thumb.
    #[must_use]
    pub fn lst1_pc_t(&self) -> u32 {
        self.exec_pc() | u32::from(self.core.thumb)
    }

    /// The `S` record before an executed instruction at `pc_t` (the runner passes `exec_pc | T`).
    #[must_use]
    pub fn lst1_step_record(&self, pc_t: u32) -> [u8; STEP_RECORD_LEN] {
        let mut b = [0u8; STEP_RECORD_LEN];
        b[0] = b'S';
        put(&mut b, 1, pc_t);
        put(&mut b, 5, self.lst1_fold());
        b
    }

    /// A state record with `tag` (`Z`, `I`, `F`, `Q`, `A`, `P`).
    #[must_use]
    pub fn lst1_state_record(&self, tag: u8) -> [u8; STATE_RECORD_LEN] {
        let mut b = [0u8; STATE_RECORD_LEN];
        b[0] = tag;
        for k in 0..15 {
            put(&mut b, 1 + 4 * k, self.core.gprs[k]);
        }
        put(&mut b, 1 + 4 * 15, self.lst1_pc_t());
        put(&mut b, 1 + 4 * 16, self.core.cpsr);
        put(&mut b, 1 + 4 * 17, self.core.spsr);
        put(&mut b, 1 + 4 * 18, self.core.gprs[PC]);
        b
    }

    /// The `B` record: 6 × 7 banked registers, 6 banked SPSRs, the privilege mode.
    #[must_use]
    pub fn lst1_banked_record(&self) -> [u8; BANKED_RECORD_LEN] {
        let mut b = [0u8; BANKED_RECORD_LEN];
        b[0] = b'B';
        let mut q = 0;
        for bank in &self.core.banked_registers {
            for &r in bank {
                put(&mut b, 1 + 4 * q, r);
                q += 1;
            }
        }
        for &s in &self.core.banked_spsrs {
            put(&mut b, 1 + 4 * q, s);
            q += 1;
        }
        put(&mut b, 1 + 4 * q, self.core.privilege_mode);
        b
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The header

/// A region as the header carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct Lst1Region {
    /// Its first address.
    pub base: u32,
    /// Its size.
    pub size: u32,
    /// Its kind ([`kind`]).
    pub kind: u32,
    /// The CPU may fetch here (a fetch also needs a backing).
    pub exec_ok: bool,
    /// An alias's distance to its target.
    pub alias_delta: i32,
    /// Stores land.
    pub writable: bool,
    /// Its name, NUL-padded (at most 15 bytes are kept).
    pub name: [u8; 16],
    /// Its bytes at the trace's start, when it has a backing of its own.
    pub bytes: Option<Vec<u8>>,
}

impl Lst1Region {
    /// Its name up to the first NUL.
    #[must_use]
    pub fn name(&self) -> &str {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(16);
        core::str::from_utf8(&self.name[..n]).unwrap_or("?")
    }

    /// Whether `addr` lies inside (`addr - base < size`, wrapping).
    #[must_use]
    pub fn contains(&self, addr: u32) -> bool {
        addr.wrapping_sub(self.base) < self.size
    }
}

impl fmt::Debug for Lst1Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lst1Region")
            .field("name", &self.name())
            .field("base", &format_args!("{:#010x}", self.base))
            .field("size", &format_args!("{:#x}", self.size))
            .field("kind", &self.kind)
            .field("exec_ok", &self.exec_ok)
            .field("alias_delta", &self.alias_delta)
            .field("writable", &self.writable)
            .field("bytes", &self.bytes.as_ref().map(Vec::len))
            .finish()
    }
}

/// A region the writer puts in the header, borrowed from the machine.
#[derive(Copy, Clone, Debug)]
pub struct Lst1RegionRef<'a> {
    /// Its first address.
    pub base: u32,
    /// Its size.
    pub size: u32,
    /// Its kind ([`kind`]).
    pub kind: u32,
    /// The CPU may fetch here.
    pub exec_ok: bool,
    /// An alias's distance to its target.
    pub alias_delta: i32,
    /// Stores land.
    pub writable: bool,
    /// Its name (at most 15 bytes are kept).
    pub name: &'a str,
    /// Its backing, when it has one of its own (an alias's is not carried).
    pub bytes: Option<&'a [u8]>,
}

// ---------------------------------------------------------------------------------------------------------------
// The writer

/// The LST1 writer, as a byte buffer the host drains to a file, with the trace's counts.
#[derive(Clone, Debug, Default)]
pub struct Lst1Writer {
    buf: Vec<u8>,
    /// `S` records written.
    pub n_steps: u64,
    /// `R`/`W` records written.
    pub n_data: u64,
    /// State events written (`I`, `F`, `Q`, `A`, `P`).
    pub n_events: u64,
}

impl Lst1Writer {
    /// Opens a trace: the header with every region (and its bytes when it has its own), then the registers of `cpu` as
    /// they are now (`Z` and `B`).
    #[must_use]
    pub fn open<V: CoreVariant, B: MgbaBus>(regions: &[Lst1RegionRef<'_>], cpu: &Arm7tdmi<V, B>) -> Self {
        let mut w = Self::default();
        w.buf.extend_from_slice(b"LST1");
        w.buf.extend_from_slice(&(regions.len() as u32).to_le_bytes());
        for r in regions {
            let bytes = r.bytes.filter(|_| r.alias_delta == 0);
            let mut h = [0u8; 28 + 16];
            put(&mut h, 0, r.base);
            put(&mut h, 4, r.size);
            put(&mut h, 8, r.kind);
            put(&mut h, 12, u32::from(r.exec_ok));
            put(&mut h, 16, r.alias_delta as u32);
            put(&mut h, 20, u32::from(bytes.is_some()));
            put(&mut h, 24, u32::from(r.writable));
            let name = r.name.as_bytes();
            let n = name.iter().position(|&b| b == 0).unwrap_or(name.len()).min(15);
            h[28..28 + n].copy_from_slice(&name[..n]);
            w.buf.extend_from_slice(&h);
            if let Some(b) = bytes {
                w.buf.extend_from_slice(b);
            }
        }
        w.buf.extend_from_slice(&cpu.lst1_state_record(b'Z'));
        w.buf.extend_from_slice(&cpu.lst1_banked_record());
        w
    }

    /// A record the run loop made ([`MgbaBus::lst1`]), counted.
    pub fn record(&mut self, rec: &[u8]) {
        match rec.first() {
            Some(b'S') => self.n_steps += 1,
            Some(b'R' | b'W') => self.n_data += 1,
            Some(b'I' | b'F' | b'Q' | b'A' | b'P') => self.n_events += 1,
            _ => {}
        }
        self.buf.extend_from_slice(rec);
    }

    /// A data access (the tap's).
    pub fn data(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        self.buf.extend_from_slice(&data_record(kind, size, addr, value));
        self.n_data += 1;
    }

    /// A byte the harness wrote (not counted).
    pub fn harness_byte(&mut self, addr: u32, value: u8) {
        self.buf.extend_from_slice(&harness_byte_record(addr, value));
    }

    /// A state event of the node's (`Q`, a CPU reset), with `B` after `Q`.
    pub fn event<V: CoreVariant, B: MgbaBus>(&mut self, tag: u8, cpu: &Arm7tdmi<V, B>) {
        self.buf.extend_from_slice(&cpu.lst1_state_record(tag));
        if tag == b'Q' {
            self.buf.extend_from_slice(&cpu.lst1_banked_record());
        }
        self.n_events += 1;
    }

    /// Takes the bytes written so far (the host appends them to its file), keeping the counts.
    pub fn drain(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.buf)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The reader

/// A trace that does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lst1Error {
    /// It does not start with `LST1`.
    NotLst1,
    /// It ends inside a record, at this offset (the writer's disk filled, or a copy was cut).
    Cut(u64),
    /// A record tag the format does not have, at this offset.
    UnknownRecord(u8, u64),
    /// A record where the format has none of its kind (a `Z` after the start, a `B` after no event, data outside a
    /// step), at this offset.
    Misplaced(u8, u64),
    /// The source failed.
    Source(String),
}

impl fmt::Display for Lst1Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLst1 => f.write_str("not an LST1 trace"),
            Self::Cut(at) => write!(f, "the trace ends inside a record at offset {at}"),
            Self::UnknownRecord(t, at) => write!(f, "an unknown record {t:#04x} at offset {at}"),
            Self::Misplaced(t, at) => write!(f, "a `{}` record out of place at offset {at}", char::from(*t)),
            Self::Source(why) => f.write_str(why),
        }
    }
}

impl core::error::Error for Lst1Error {}

/// One record after the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lst1Record {
    /// `S`.
    Step([u8; STEP_RECORD_LEN]),
    /// `R` or `W`.
    Data([u8; DATA_RECORD_LEN]),
    /// `H`.
    Harness([u8; DATA_RECORD_LEN]),
    /// `Z`, `I`, `F`, `Q`, `A` or `P`.
    State([u8; STATE_RECORD_LEN]),
    /// `B`.
    Banked([u8; BANKED_RECORD_LEN]),
}

impl Lst1Record {
    /// The record decoded: its tag and words by name.
    #[must_use]
    pub fn decode(&self) -> Lst1Rec {
        match self {
            Lst1Record::Step(b) => Lst1Rec::Step {
                pc_t: word(b, 1),
                fold: word(b, 5),
            },
            Lst1Record::Data(b) | Lst1Record::Harness(b) => Lst1Rec::Data {
                tag: char::from(b[0]),
                size: b[1],
                addr: word(b, 2),
                value: word(b, 6),
            },
            Lst1Record::State(b) => Lst1Rec::State {
                tag: char::from(b[0]),
                words: core::array::from_fn(|k| word(b, 1 + 4 * k)),
            },
            Lst1Record::Banked(b) => Lst1Rec::Banked {
                words: (0..49).map(|k| word(b, 1 + 4 * k)).collect(),
            },
        }
    }
}

/// A streaming reader: the header, then records one by one, with a bounded buffer.
pub struct Lst1Reader<S> {
    src: S,
    buf: Vec<u8>,
    lo: usize,
    hi: usize,
    offset: u64,
    eof: bool,
}

impl<S> fmt::Debug for Lst1Reader<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lst1Reader")
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}

/// The reader's buffer.
const CHUNK: usize = 1 << 20;

impl<S: ByteStream> Lst1Reader<S> {
    /// Reads the header (every region with its bytes).
    ///
    /// # Errors
    ///
    /// [`Lst1Error`] when the header does not read.
    pub fn open(src: S) -> Result<(Vec<Lst1Region>, Self), Lst1Error> {
        let mut r = Self {
            src,
            buf: vec![0; CHUNK],
            lo: 0,
            hi: 0,
            offset: 0,
            eof: false,
        };
        let mut h = [0u8; 8];
        r.take_into(&mut h)?;
        if &h[..4] != b"LST1" {
            return Err(Lst1Error::NotLst1);
        }
        let n = word(&h, 4);
        let mut regions = Vec::new();
        for _ in 0..n {
            let mut d = [0u8; 28 + 16];
            r.take_into(&mut d)?;
            let mut name = [0u8; 16];
            name.copy_from_slice(&d[28..44]);
            let size = word(&d, 4);
            let bytes = if word(&d, 20) != 0 {
                Some(r.take_vec(size as usize)?)
            } else {
                None
            };
            regions.push(Lst1Region {
                base: word(&d, 0),
                size,
                kind: word(&d, 8),
                exec_ok: word(&d, 12) != 0,
                alias_delta: word(&d, 16) as i32,
                writable: word(&d, 24) != 0,
                name,
                bytes,
            });
        }
        Ok((regions, r))
    }

    /// Bytes consumed so far (the offset of the next record).
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Makes at least `need` bytes available; `false` at the end.
    fn fill(&mut self, need: usize) -> Result<bool, Lst1Error> {
        while self.hi - self.lo < need {
            if self.eof {
                return Ok(false);
            }
            if self.lo > 0 {
                self.buf.copy_within(self.lo..self.hi, 0);
                self.hi -= self.lo;
                self.lo = 0;
            }
            let n = self.src.read(&mut self.buf[self.hi..]).map_err(Lst1Error::Source)?;
            if n == 0 {
                self.eof = true;
            } else {
                self.hi += n;
            }
        }
        Ok(true)
    }

    /// Takes `len` bytes into a vector that grows a chunk at a time as they arrive: a header declaring more than the
    /// source holds is a cut, never an allocation of the declared size.
    fn take_vec(&mut self, len: usize) -> Result<Vec<u8>, Lst1Error> {
        let mut v = Vec::with_capacity(len.min(CHUNK));
        while v.len() < len {
            let at = v.len();
            v.resize(at + (len - at).min(CHUNK), 0);
            self.take_into(&mut v[at..])?;
        }
        Ok(v)
    }

    /// Fills `out` whole (a large one straight from the source).
    fn take_into(&mut self, out: &mut [u8]) -> Result<(), Lst1Error> {
        let have = (self.hi - self.lo).min(out.len());
        out[..have].copy_from_slice(&self.buf[self.lo..self.lo + have]);
        self.lo += have;
        let mut at = have;
        while at < out.len() {
            if out.len() - at >= CHUNK {
                let n = self.src.read(&mut out[at..]).map_err(Lst1Error::Source)?;
                if n == 0 {
                    return Err(Lst1Error::Cut(self.offset + at as u64));
                }
                at += n;
            } else {
                if !self.fill(out.len() - at)? {
                    return Err(Lst1Error::Cut(self.offset + at as u64));
                }
                let k = out.len() - at;
                out[at..].copy_from_slice(&self.buf[self.lo..self.lo + k]);
                self.lo += k;
                at += k;
            }
        }
        self.offset += out.len() as u64;
        Ok(())
    }

    /// The next record's tag without taking it; `None` at the end.
    ///
    /// # Errors
    ///
    /// The source failed.
    pub fn peek_tag(&mut self) -> Result<Option<u8>, Lst1Error> {
        if !self.fill(1)? {
            return Ok(None);
        }
        Ok(Some(self.buf[self.lo]))
    }

    /// The next record; `None` at the end.
    ///
    /// # Errors
    ///
    /// [`Lst1Error::Cut`] inside a record, [`Lst1Error::UnknownRecord`] for a tag the format lacks.
    pub fn next_record(&mut self) -> Result<Option<Lst1Record>, Lst1Error> {
        let Some(tag) = self.peek_tag()? else {
            return Ok(None);
        };
        let at = self.offset;
        let len = match tag {
            b'S' => STEP_RECORD_LEN,
            b'R' | b'W' | b'H' => DATA_RECORD_LEN,
            b'Z' | b'I' | b'F' | b'Q' | b'A' | b'P' => STATE_RECORD_LEN,
            b'B' => BANKED_RECORD_LEN,
            t => return Err(Lst1Error::UnknownRecord(t, at)),
        };
        if !self.fill(len)? {
            return Err(Lst1Error::Cut(at));
        }
        let s = &self.buf[self.lo..self.lo + len];
        let rec = match tag {
            b'S' => Lst1Record::Step(s.try_into().unwrap_or([0; STEP_RECORD_LEN])),
            b'R' | b'W' => Lst1Record::Data(s.try_into().unwrap_or([0; DATA_RECORD_LEN])),
            b'H' => Lst1Record::Harness(s.try_into().unwrap_or([0; DATA_RECORD_LEN])),
            b'B' => Lst1Record::Banked(s.try_into().unwrap_or([0; BANKED_RECORD_LEN])),
            _ => Lst1Record::State(s.try_into().unwrap_or([0; STATE_RECORD_LEN])),
        };
        self.lo += len;
        self.offset += len as u64;
        Ok(Some(rec))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The replayer

/// The replayer's bus: the trace's regions, the step's data records to hand out and check, and the part's refusal
/// rule.
#[derive(Clone, Debug)]
pub struct ReplayBus {
    regions: Vec<Lst1Region>,
    silent: Vec<(u32, u32)>,
    last_refused: u32,
    pending: Vec<[u8; DATA_RECORD_LEN]>,
    next: usize,
    bad: Option<String>,
}

impl ReplayBus {
    /// A bus over `regions`. An address no region decodes is refused unless it lies in one of the `silent` windows
    /// `(base, size)`, decoded on the part but answering nothing (the UPP's OSMO trace window).
    #[must_use]
    pub fn new(regions: Vec<Lst1Region>, silent: &[(u32, u32)]) -> Self {
        Self {
            regions,
            silent: silent.to_vec(),
            last_refused: 0,
            pending: Vec::new(),
            next: 0,
            bad: None,
        }
    }

    /// The region at `pa`: nothing at or above 256 MiB.
    fn find(&self, pa: u32) -> Option<usize> {
        if pa >= 0x1000_0000 {
            return None;
        }
        self.regions.iter().position(|r| r.contains(pa))
    }

    /// Whether the part refuses `pa`: the UPP's bus-fault rule over the trace's table.
    fn refused(&self, pa: u32) -> bool {
        let decoded = matches!(self.find(pa), Some(i) if self.regions[i].kind != kind::UNMAPPED);
        !decoded && !self.silent.iter().any(|&(b, s)| pa.wrapping_sub(b) < s)
    }

    /// A store as the address space makes it: a device region (MMIO, the flash's command machine) takes it, a read-only
    /// one drops it, otherwise it lands big-endian at the aligned address, through an alias to its target.
    fn store(&mut self, pa: u32, size: u8, v: u32) {
        let Some(i) = self.find(pa) else {
            return;
        };
        let r = &self.regions[i];
        if matches!(r.kind, kind::MMIO | kind::FLASH) || !r.writable {
            return;
        }
        let a = (pa & !(u32::from(size) - 1)).wrapping_add(r.alias_delta as u32);
        let t = if r.alias_delta == 0 { Some(i) } else { self.find(a) };
        let Some(t) = t else {
            return;
        };
        let base = self.regions[t].base;
        let Some(bytes) = self.regions[t].bytes.as_mut() else {
            return;
        };
        let o = a.wrapping_sub(base) as usize;
        let be = v.to_be_bytes();
        let lanes = &be[4 - usize::from(size)..];
        if let Some(dst) = bytes.get_mut(o..o + lanes.len()) {
            dst.copy_from_slice(lanes);
        }
    }

    fn fail(&mut self, why: String) {
        if self.bad.is_none() {
            self.bad = Some(why);
        }
    }

    /// A write's answer by the refusal rule.
    fn ack(&mut self, pa: u32) -> Ack {
        if self.refused(pa) {
            self.last_refused = pa;
            Ack::ABORT
        } else {
            Ack::OK
        }
    }

    /// `N` bytes of region `id`'s memory from `off` (0 past its end): a fetch.
    fn code_bytes<const N: usize>(&self, id: u32, off: u32) -> [u8; N] {
        let b = self.regions[id as usize].bytes.as_deref().unwrap_or(&[]);
        core::array::from_fn(|k| b.get(off as usize + k).copied().unwrap_or(0))
    }

    /// A read: the step's next record must be this read; its value is the machine's.
    fn read(&mut self, pa: u32, size: u8) -> Data {
        match self.pending.get(self.next) {
            Some(r) if r[0] == b'R' && r[1] == size && word(r, 2) == pa => {
                let v = word(r, 6);
                if self.refused(pa) {
                    self.last_refused = pa;
                    Data::aborted(v)
                } else {
                    Data::ok(v)
                }
            }
            other => {
                let why = format!(
                    "a {}-byte read at {pa:#010x} where the trace has {}",
                    size,
                    describe_data(other)
                );
                self.fail(why);
                Data::ok(0)
            }
        }
    }
}

fn describe_data(r: Option<&[u8; DATA_RECORD_LEN]>) -> String {
    match r {
        None => "no more data records for this step".into(),
        Some(r) => format!(
            "{} of {} byte(s) at {:#010x} = {:#x}",
            if r[0] == b'W' { "a write" } else { "a read" },
            r[1],
            word(r, 2),
            word(r, 6)
        ),
    }
}

impl ArmBus for ReplayBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let i = self.find(pa)?;
        let r = &self.regions[i];
        (r.exec_ok && r.bytes.is_some()).then_some(FetchRegion {
            base: r.base,
            mask: r.size.wrapping_sub(1),
            id: i as u32,
            waits: WaitStates::ZERO,
        })
    }

    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        self.code_bytes(id, off)
    }

    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        self.code_bytes(id, off)
    }

    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 4)
    }

    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 2)
    }

    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 1)
    }

    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        self.store(pa, 4, value);
        self.ack(pa)
    }

    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        self.store(pa, 2, u32::from(value));
        self.ack(pa)
    }

    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.store(pa, 1, u32::from(value));
        self.ack(pa)
    }

    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set("refused on the machine the trace recorded");
    }

    fn fetch_fault_source(&mut self, _pa: u32, _size: u8, _ctx: &Origin, out: &mut SourceBuf) {
        out.set("no executable region of the trace backs it");
    }
}

impl MgbaBus for ReplayBus {
    const TAP: bool = true;

    /// Every access the core makes must be the step's next record, byte for byte.
    fn tap(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        let mine = data_record(kind, size, addr, value);
        match self.pending.get(self.next) {
            Some(r) if *r == mine => {}
            other => {
                let why = format!(
                    "the core made {} of {size} byte(s) at {addr:#010x} = {value:#x} where the trace has {}",
                    if kind == TapKind::Write { "a write" } else { "a read" },
                    describe_data(other)
                );
                self.fail(why);
            }
        }
        self.next += 1;
    }
}

/// What a replay re-executed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplayStats {
    /// Instructions (`S` records).
    pub steps: u64,
    /// Data records.
    pub data: u64,
    /// State events (`I`, `F`, `Q`, `A`, `P`).
    pub events: u64,
    /// IRQ entries.
    pub irqs: u64,
    /// FIQ entries.
    pub fiqs: u64,
    /// Data aborts.
    pub dabts: u64,
    /// Prefetch aborts.
    pub pabts: u64,
    /// CPU resets.
    pub resets: u64,
    /// Harness bytes.
    pub harness: u64,
    /// The trace's length in bytes.
    pub bytes: u64,
}

/// Where the core and the trace part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    /// The instructions replayed before it.
    pub step: u64,
    /// The trace offset of the record that disagrees.
    pub offset: u64,
    /// What disagrees, both sides.
    pub what: String,
    /// The last instructions replayed, oldest first: `(step, pc | T, opcode)`.
    pub recent: Vec<(u64, u32, u32)>,
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "the core and the trace part after {} instruction(s), at trace offset {}: {}",
            self.step, self.offset, self.what
        )?;
        for (n, pc_t, op) in &self.recent {
            let thumb = pc_t & 1 != 0;
            let pc = pc_t & !1;
            if thumb {
                writeln!(
                    f,
                    "  #{n:<10} {pc:#010x} T {:04x}      {}",
                    op & 0xFFFF,
                    ngfxe_isa_arm::disasm::thumb(*op as u16, pc)
                )?;
            } else {
                writeln!(
                    f,
                    "  #{n:<10} {pc:#010x} A {op:08x}  {}",
                    ngfxe_isa_arm::disasm::arm(*op, pc)
                )?;
            }
        }
        Ok(())
    }
}

/// Why a replay stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    /// The trace does not read.
    Format(Lst1Error),
    /// The core and the trace part.
    Diverged(Divergence),
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(e) => write!(f, "{e}"),
            Self::Diverged(d) => write!(f, "{d}"),
        }
    }
}

impl core::error::Error for ReplayError {}

impl From<Lst1Error> for ReplayError {
    fn from(e: Lst1Error) -> Self {
        Self::Format(e)
    }
}

/// The state words' names, for a divergence.
const STATE_NAMES: [&str; 19] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc|T", "CPSR",
    "SPSR", "raw r15",
];

/// The words of two state records that differ.
fn diff_state(mine: &[u8], theirs: &[u8]) -> String {
    let mut s = String::new();
    for (k, name) in STATE_NAMES.iter().enumerate() {
        let (a, b) = (word(mine, 1 + 4 * k), word(theirs, 1 + 4 * k));
        if a != b {
            s.push_str(&format!(" {name}: core {a:#010x}, trace {b:#010x};"));
        }
    }
    s
}

/// The words of two banked records that differ.
fn diff_banked(mine: &[u8], theirs: &[u8]) -> String {
    let mut s = String::new();
    for k in 0..49 {
        let (a, b) = (word(mine, 1 + 4 * k), word(theirs, 1 + 4 * k));
        if a != b {
            let name = match k {
                0..=41 => format!("banked[{}][{}]", k / 7, k % 7),
                42..=47 => format!("banked SPSR[{}]", k - 42),
                _ => "privilegeMode".into(),
            };
            s.push_str(&format!(" {name}: core {a:#010x}, trace {b:#010x};"));
        }
    }
    s
}

/// A replay in progress: the core, its bus, the reader.
pub struct Replay<V: CoreVariant, S> {
    /// The core.
    pub cpu: Arm7tdmi<V, ReplayBus>,
    /// Its bus.
    pub bus: ReplayBus,
    reader: Lst1Reader<S>,
    stats: ReplayStats,
    /// The steps the core has taken since the trace's start (instructions and prefetch aborts), stamped on aborts and
    /// tripwire hits.
    n: u64,
    recent: [(u64, u32, u32); 8],
    at: usize,
}

impl<V: CoreVariant, S> fmt::Debug for Replay<V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Replay")
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

/// Opens `src` and replays it on a fresh core of variant `V`, until its end or `max_steps` instructions: the core must
/// produce every record the trace holds.
///
/// # Errors
///
/// [`ReplayError::Format`] when the trace does not read, [`ReplayError::Diverged`] at the first record the core
/// does not produce.
pub fn replay<V: CoreVariant, S: ByteStream>(
    src: S,
    silent: &[(u32, u32)],
    max_steps: Option<u64>,
) -> Result<ReplayStats, ReplayError> {
    let mut r = Replay::<V, S>::open(src, silent)?;
    r.run(max_steps)?;
    Ok(r.stats())
}

impl<V: CoreVariant, S: ByteStream> Replay<V, S> {
    /// Reads the header and the first state (`Z`, `B`) and sets the core to it, the pipeline refilled from the header's
    /// memory.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Format`] when the start does not read; [`ReplayError::Diverged`] when the core cannot hold
    /// the state the trace starts from.
    pub fn open(src: S, silent: &[(u32, u32)]) -> Result<Self, ReplayError> {
        let (regions, mut reader) = Lst1Reader::open(src)?;
        let z = match reader.next_record()? {
            Some(Lst1Record::State(z)) if z[0] == b'Z' => z,
            _ => return Err(Lst1Error::Misplaced(b'Z', reader.offset()).into()),
        };
        let b = match reader.next_record()? {
            Some(Lst1Record::Banked(b)) => b,
            _ => return Err(Lst1Error::Misplaced(b'B', reader.offset()).into()),
        };
        let mut cpu = Arm7tdmi::<V, ReplayBus>::new();
        let mut bus = ReplayBus::new(regions, silent);
        {
            let k = cpu.core_mut();
            for i in 0..15 {
                k.gprs[i] = word(&z, 1 + 4 * i);
            }
            let pc_t = word(&z, 1 + 4 * 15);
            k.cpsr = word(&z, 1 + 4 * 16);
            k.spsr = word(&z, 1 + 4 * 17);
            k.thumb = pc_t & 1 != 0;
            let mut q = 0;
            for bank in &mut k.banked_registers {
                for r in bank {
                    *r = word(&b, 1 + 4 * q);
                    q += 1;
                }
            }
            for s in &mut k.banked_spsrs {
                *s = word(&b, 1 + 4 * q);
                q += 1;
            }
            k.privilege_mode = word(&b, 1 + 4 * q);
            k.gprs[PC] = pc_t & !1;
        }
        cpu.refill(&mut bus);
        let rp = Self {
            cpu,
            bus,
            reader,
            stats: ReplayStats::default(),
            n: 0,
            recent: [(0, 0, 0); 8],
            at: 0,
        };
        let at = rp.reader.offset();
        rp.check_state(&z, b'Z', at)?;
        rp.check_banked(&b, at)?;
        Ok(rp)
    }

    /// What it has re-executed.
    #[must_use]
    pub fn stats(&self) -> ReplayStats {
        let mut s = self.stats.clone();
        s.bytes = self.reader.offset();
        s
    }

    fn diverge(&self, offset: u64, what: String) -> ReplayError {
        let mut recent = Vec::new();
        for k in 0..self.recent.len() {
            let e = self.recent[(self.at + k) % self.recent.len()];
            if e != (0, 0, 0) {
                recent.push(e);
            }
        }
        ReplayError::Diverged(Divergence {
            step: self.stats.steps,
            offset,
            what,
            recent,
        })
    }

    fn check_state(&self, theirs: &[u8; STATE_RECORD_LEN], tag: u8, at: u64) -> Result<(), ReplayError> {
        let mine = self.cpu.lst1_state_record(tag);
        if mine == *theirs {
            return Ok(());
        }
        Err(self.diverge(at, format!("after `{}`:{}", char::from(tag), diff_state(&mine, theirs))))
    }

    fn check_banked(&self, theirs: &[u8; BANKED_RECORD_LEN], at: u64) -> Result<(), ReplayError> {
        let mine = self.cpu.lst1_banked_record();
        if mine == *theirs {
            return Ok(());
        }
        Err(self.diverge(at, format!("the banked registers:{}", diff_banked(&mine, theirs))))
    }

    fn banked_next(&mut self) -> Result<([u8; BANKED_RECORD_LEN], u64), ReplayError> {
        let at = self.reader.offset();
        match self.reader.next_record()? {
            Some(Lst1Record::Banked(b)) => Ok((b, at)),
            _ => Err(Lst1Error::Misplaced(b'B', at).into()),
        }
    }

    /// Replays until the trace ends or `max_steps` instructions have run.
    ///
    /// # Errors
    ///
    /// As [`replay`].
    pub fn run(&mut self, max_steps: Option<u64>) -> Result<(), ReplayError> {
        loop {
            if max_steps.is_some_and(|m| self.stats.steps >= m) {
                return Ok(());
            }
            let at = self.reader.offset();
            let Some(rec) = self.reader.next_record()? else {
                return Ok(());
            };
            self.record(rec, at)?;
        }
    }

    /// One record after the start.
    fn record(&mut self, rec: Lst1Record, at: u64) -> Result<(), ReplayError> {
        match rec {
            Lst1Record::Step(s) => self.step(&s, at),
            Lst1Record::State(st) => self.event(&st, at),
            Lst1Record::Harness(h) => {
                self.stats.harness += 1;
                self.bus.store(word(&h, 2), 1, word(&h, 6) & 0xFF);
                Ok(())
            }
            Lst1Record::Data(d) => Err(Lst1Error::Misplaced(d[0], at).into()),
            Lst1Record::Banked(_) => Err(Lst1Error::Misplaced(b'B', at).into()),
        }
    }

    /// An `S` record: the instruction with its data records, then its abort's `A` if any. It counts only once every
    /// record agrees, so a divergence names its instruction.
    fn step(&mut self, s: &[u8; STEP_RECORD_LEN], at: u64) -> Result<(), ReplayError> {
        let n = self.n;
        let pc_t = self.cpu.lst1_pc_t();
        self.recent[self.at] = (self.stats.steps, pc_t, self.cpu.core().prefetch[0]);
        self.at = (self.at + 1) % self.recent.len();
        if self.cpu.pabt_due(n) {
            return Err(self.diverge(
                at,
                "the trace runs an instruction where the core has a prefetch abort due".into(),
            ));
        }
        let mine = self.cpu.lst1_step_record(pc_t);
        if mine != *s {
            return Err(self.diverge(
                at,
                format!(
                    "before the instruction: core pc|T {:#010x} fold {:#010x}, trace pc|T {:#010x} fold {:#010x}",
                    word(&mine, 1),
                    word(&mine, 5),
                    word(s, 1),
                    word(s, 5)
                ),
            ));
        }
        self.bus.pending.clear();
        self.bus.next = 0;
        self.bus.bad = None;
        while matches!(self.reader.peek_tag()?, Some(b'R' | b'W')) {
            if let Some(Lst1Record::Data(d)) = self.reader.next_record()? {
                self.bus.pending.push(d);
            }
        }
        // the runner's tripwire sees the instruction first (the step's item 14)
        self.cpu.trip_insn(&mut self.bus, n);
        let r = self.cpu.step(&mut self.bus, n);
        self.n += 1;
        if let Some(why) = self.bus.bad.take() {
            return Err(self.diverge(at, why));
        }
        if self.bus.next != self.bus.pending.len() {
            let why = format!(
                "the core made {} data access(es); the trace has {}",
                self.bus.next,
                self.bus.pending.len()
            );
            return Err(self.diverge(at, why));
        }
        let aborted = self.reader.peek_tag()? == Some(b'A');
        match (aborted, r) {
            (true, StepResult::DataAbort) => {
                let at = self.reader.offset();
                let Some(Lst1Record::State(a)) = self.reader.next_record()? else {
                    return Err(Lst1Error::Misplaced(b'A', at).into());
                };
                let (b, bat) = self.banked_next()?;
                self.check_state(&a, b'A', at)?;
                self.check_banked(&b, bat)?;
                self.stats.events += 1;
                self.stats.dabts += 1;
            }
            (false, StepResult::Ran) => {}
            (true, _) => {
                return Err(self.diverge(at, "the trace takes a data abort here; the core does not".into()));
            }
            (false, _) => return Err(self.diverge(at, format!("the core took a {r:?}; the trace goes on"))),
        }
        self.stats.steps += 1;
        self.stats.data += self.bus.pending.len() as u64;
        Ok(())
    }

    /// A state event: the core does what the runner did, then its state must be the record's.
    fn event(&mut self, st: &[u8; STATE_RECORD_LEN], at: u64) -> Result<(), ReplayError> {
        let tag = st[0];
        self.stats.events += 1;
        match tag {
            b'P' => {
                let n = self.n;
                self.recent[self.at] = (self.stats.steps, self.cpu.lst1_pc_t(), self.cpu.core().prefetch[0]);
                self.at = (self.at + 1) % self.recent.len();
                if !self.cpu.pabt_due(n) {
                    return Err(self.diverge(at, "the trace takes a prefetch abort; none is due on the core".into()));
                }
                let r = self.cpu.step(&mut self.bus, n);
                self.n += 1;
                self.stats.pabts += 1;
                if r != StepResult::PrefetchAbort {
                    return Err(self.diverge(at, format!("the core's step was a {r:?}, not the prefetch abort")));
                }
                self.check_state(st, tag, at)
            }
            b'F' => {
                if self.cpu.cpsr() & psr::F != 0 {
                    return Err(self.diverge(at, "the trace takes an FIQ the core has masked".into()));
                }
                self.stats.fiqs += 1;
                self.cpu.take_fiq(&mut self.bus);
                self.check_state(st, tag, at)
            }
            b'I' => {
                if self.cpu.cpsr() & psr::I != 0 {
                    return Err(self.diverge(at, "the trace takes an IRQ the core has masked".into()));
                }
                self.stats.irqs += 1;
                self.cpu.take_irq(&mut self.bus);
                self.check_state(st, tag, at)
            }
            b'Q' => {
                let (b, bat) = self.banked_next()?;
                self.stats.resets += 1;
                self.cpu.reset(&mut self.bus, word(st, 1 + 4 * 15) & !1);
                self.check_state(st, tag, at)?;
                self.check_banked(&b, bat)
            }
            t => Err(Lst1Error::Misplaced(t, at).into()),
        }
    }
}

impl ngfxe_emu_core::StepCrossing for ReplayBus {}
