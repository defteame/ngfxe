// SPDX-License-Identifier: MPL-2.0

//! LSD1, the Lead3's instruction trace (`docs/formats/lsd1.md#the-records`). Per step it records the bundle (address
//! and program bytes), the vector entered, a software interrupt's vector record, the data and I/O accesses with their
//! values, the registers changed and how the step ended: enough to replay the step on another implementation with the
//! recorded reads injected (the trace replay on the N-version reference). Behind the `trace` feature. The core's step
//! is untouched: a [`TraceBus`] records the accesses, a [`Tracer`] the registers and [`crate::Lead3::last`].
//!
//! Traces are private: windows and reads are firmware bytes, so a trace is never committed or logged. The tests keep
//! traces in memory, hash them, and write them only outside a git tree when asked.
//!
//! The register file ([`registers`]) uses the debug port's numbering: ids 0–63 the debug port's registers in its order,
//! 64–71 the other architectural ones, 72–79 the hidden state a replay compares ([`id::LOOPCTX`] to [`id::XCC`]).
//! `docs/formats/lsd1.md` lists them all.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::Cursor;
use ngfxe_emu_core::{IrqInputs, Origin};
use ngfxe_isa_c55x::decode::decode;
use ngfxe_isa_c55x::table::Flow;

use crate::bus::{BusFault, C55xBus};
use crate::cpu::{Lead3, Step};
use crate::facts::{CoreFacts, VectorReturn};
use crate::regs::Regs;
use crate::stop::{BusError, LaterForm};
use crate::unit::p::vector_address;

/// The file's magic.
pub const MAGIC: [u8; 4] = *b"LSD1";
/// The format's version.
pub const VERSION: u16 = 1;
/// Program bytes a record keeps from its bundle's address, the fetch width of `ngfxe-c55x-ref`: a bundle and the head
/// of the next instruction, which decides whether they pair.
pub const WINDOW: usize = 16;
/// Registers in a trace's register file: the core's, by number.
pub const NREGS: usize = crate::regs::NREGS;
/// A record's tag.
pub const TAG_STEP: u8 = 0x01;
/// The trailer's tag.
pub const TAG_END: u8 = 0xFF;

/// Register ids a replay names.
pub mod id {
    /// AC0 (AC1–AC3 follow).
    pub const AC0: u8 = 0;
    /// T0 (T1–T3 follow).
    pub const T0: u8 = 4;
    /// AR0 (AR1–AR7 follow).
    pub const AR0: u8 = 8;
    /// AR0H (the revision-2 high parts follow).
    pub const AR0H: u8 = 16;
    /// CDP.
    pub const CDP: u8 = 24;
    /// CDPH.
    pub const CDPH: u8 = 25;
    /// DP.
    pub const DP: u8 = 26;
    /// DPH (the Lead3's MDP).
    pub const DPH: u8 = 27;
    /// MDP05.
    pub const MDP05: u8 = 28;
    /// MDP67.
    pub const MDP67: u8 = 29;
    /// PDP.
    pub const PDP: u8 = 30;
    /// SP.
    pub const SP: u8 = 31;
    /// SSP.
    pub const SSP: u8 = 32;
    /// SPH.
    pub const SPH: u8 = 33;
    /// BK03 (BK47, BKC follow).
    pub const BK03: u8 = 34;
    /// BSA01 (BSA23, BSA45, BSA67, BSAC follow).
    pub const BSA01: u8 = 37;
    /// TRN0 (TRN1 follows).
    pub const TRN0: u8 = 42;
    /// BRC0 (BRC1 follows).
    pub const BRC0: u8 = 44;
    /// BRS1.
    pub const BRS1: u8 = 46;
    /// RSA0 (RSA1 follows).
    pub const RSA0: u8 = 47;
    /// REA0 (REA1 follows).
    pub const REA0: u8 = 49;
    /// CSR.
    pub const CSR: u8 = 51;
    /// RPTC.
    pub const RPTC: u8 = 52;
    /// IER0 (IER1 follows).
    pub const IER0: u8 = 53;
    /// IFR0 (IFR1 follows).
    pub const IFR0: u8 = 55;
    /// IVPD.
    pub const IVPD: u8 = 57;
    /// IVPH.
    pub const IVPH: u8 = 58;
    /// ST0_55 (ST1_55–ST3_55 follow; ST0_55 with its DP field).
    pub const ST0: u8 = 59;
    /// PC.
    pub const PC: u8 = 63;
    /// RETA.
    pub const RETA: u8 = 64;
    /// CFCT.
    pub const CFCT: u8 = 65;
    /// DBIER0 (DBIER1 follows).
    pub const DBIER0: u8 = 66;
    /// DBSTAT.
    pub const DBSTAT: u8 = 68;
    /// XPC.
    pub const XPC: u8 = 69;
    /// MMR `0x37`'s latch.
    pub const MMR37: u8 = 70;
    /// MMR `0x5C`'s latch.
    pub const MMR5C: u8 = 71;
    /// The loop context (CFCT's form).
    pub const LOOPCTX: u8 = 72;
    /// The stack configuration (0 dual fast, 1 dual slow, 2 32-bit).
    pub const STACK: u8 = 73;
    /// The stack pointers written since the hardware reset (bit 0 SP, bit 1 SSP).
    pub const STACKINIT: u8 = 74;
    /// The gate (`IDLE`).
    pub const IDLE: u8 = 75;
    /// The INTM window: INTM's values in flight ([`crate::Regs::intm_window`]).
    pub const INTMWIN: u8 = 76;
    /// An NMI request not yet taken.
    pub const NMIPEND: u8 = 77;
    /// The interrupt inputs the last boundary sampled (bit `n`: vector `n`'s request).
    pub const LINES: u8 = 78;
    /// A standalone conditional execution's verdict for the next bundle (0 none, 1 runs, 2 skipped, 3 address phase
    /// only).
    pub const XCC: u8 = 79;
}

/// The register file of `r`, by id ([`crate::regs`]' numbering, `docs/formats/lsd1.md#the-register-file`).
#[must_use]
pub fn registers(r: &Regs) -> [u64; NREGS] {
    core::array::from_fn(|id| r.by_id(id).unwrap_or(0))
}

/// What an access was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    /// A data word read.
    DataRead = 0,
    /// A data word written.
    DataWrite = 1,
    /// A port read.
    IoRead = 2,
    /// A port written.
    IoWrite = 3,
}

impl Kind {
    const fn of(b: u8) -> Option<Kind> {
        Some(match b {
            0 => Kind::DataRead,
            1 => Kind::DataWrite,
            2 => Kind::IoRead,
            3 => Kind::IoWrite,
            _ => return None,
        })
    }
}

/// One data or I/O access of a step, in the order the bus saw it (a pair's writes after both halves ran).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Access {
    /// What.
    pub kind: Kind,
    /// The data word or the port.
    pub addr: u32,
    /// The value read or written.
    pub value: u16,
}

/// How a step ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Outcome {
    /// A bundle ran.
    Ran = 0,
    /// The core idles: nothing ran.
    Idle = 1,
    /// The core stopped.
    Stopped = 2,
}

/// A vector entered at a step's boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    /// The vector (0: the reset vector's fetch).
    pub vector: u8,
    /// The pc the entry left.
    pub from: u32,
    /// The vector record's first four bytes as the bus held them (stack configuration and handler).
    pub record: [u8; 4],
}

/// The bundle a step ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bundle {
    /// Its address.
    pub pc: u32,
    /// The program bytes from it, as the bus held them after the step ([`WINDOW`]; 0 past the mapped bytes).
    pub window: [u8; WINDOW],
}

/// A vector record a bundle read: a software interrupt's (`INTR`, `TRAP`) or the `RESET` instruction's (vector 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fetch {
    /// The vector.
    pub vector: u8,
    /// The record's first four bytes as the bus held them.
    pub record: [u8; 4],
}

/// One step.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Record {
    /// How it ended.
    pub outcome: Option<Outcome>,
    /// The vector it entered.
    pub entry: Option<Entry>,
    /// The vector record its bundle read (a software interrupt, the software reset).
    pub fetch: Option<Fetch>,
    /// The bundle it ran.
    pub bundle: Option<Bundle>,
    /// The stop's pc, if it stopped.
    pub stop: Option<u32>,
    /// Its data and I/O accesses.
    pub accesses: Vec<Access>,
    /// The registers it changed: id and new value.
    pub regs: Vec<(u8, u64)>,
}

/// A trace's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The page model (`crate::PageModel as u8`).
    pub page: u8,
    /// The status layout (`crate::StatusLayout as u8`).
    pub layout: u8,
    /// A label (the build and the run: public text only).
    pub label: String,
    /// Instructions the core had retired when the trace began.
    pub instret: u64,
    /// The register file when the trace began.
    pub regs: [u64; NREGS],
}

impl Header {
    /// The header of a trace labelled `label` from `core`'s state now, on any bus.
    #[must_use]
    pub fn of<B: C55xBus>(label: &str, core: &Lead3<B>) -> Header {
        let regs = registers(core.regs());
        let cfg = core.config();
        Header {
            page: cfg.page as u8,
            layout: cfg.status as u8,
            label: String::from(label),
            instret: core.instret(),
            regs,
        }
    }
}

/// Why bytes are not an LSD1 trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    /// Not the magic.
    Magic,
    /// Another version.
    Version(u16),
    /// Another register file.
    Registers(u16),
    /// The bytes end inside a field.
    Short,
    /// An unknown tag, access kind or outcome at this offset.
    Bad(usize),
    /// The trailer's count disagrees with the records (the count read).
    Count(u64),
}

// ---- writing ---------------------------------------------------------------------------------------------------------

fn put16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}

/// Encodes `h`.
#[must_use]
pub fn encode_header(h: &Header) -> Vec<u8> {
    let mut b = Vec::with_capacity(32 + h.label.len() + NREGS * 8);
    b.extend_from_slice(&MAGIC);
    put16(&mut b, VERSION);
    put16(&mut b, 0);
    b.push(h.page);
    b.push(h.layout);
    let label = h.label.as_bytes();
    put16(&mut b, u16::try_from(label.len()).unwrap_or(u16::MAX));
    b.extend_from_slice(&label[..label.len().min(usize::from(u16::MAX))]);
    put64(&mut b, h.instret);
    put16(&mut b, NREGS as u16);
    for v in h.regs {
        put64(&mut b, v);
    }
    b
}

/// Appends `r`'s encoding to `b`.
pub fn encode_record(b: &mut Vec<u8>, r: &Record) {
    b.push(TAG_STEP);
    let outcome = r.outcome.map_or(0, |o| o as u8);
    let flags = u8::from(r.entry.is_some())
        | u8::from(r.bundle.is_some()) << 1
        | u8::from(r.stop.is_some()) << 2
        | u8::from(r.fetch.is_some()) << 3
        | outcome << 4;
    b.push(flags);
    if let Some(e) = r.entry {
        b.push(e.vector);
        put32(b, e.from);
        b.extend_from_slice(&e.record);
    }
    if let Some(u) = r.bundle {
        put32(b, u.pc);
        b.extend_from_slice(&u.window);
    }
    if let Some(pc) = r.stop {
        put32(b, pc);
    }
    if let Some(f) = r.fetch {
        b.push(f.vector);
        b.extend_from_slice(&f.record);
    }
    put16(b, u16::try_from(r.accesses.len()).unwrap_or(u16::MAX));
    for a in r.accesses.iter().take(usize::from(u16::MAX)) {
        b.push(a.kind as u8);
        put32(b, a.addr);
        put16(b, a.value);
    }
    b.push(u8::try_from(r.regs.len()).unwrap_or(u8::MAX));
    for &(i, v) in r.regs.iter().take(usize::from(u8::MAX)) {
        b.push(i);
        put64(b, v);
    }
}

/// Appends the trailer: the records' count.
pub fn encode_end(b: &mut Vec<u8>, records: u64) {
    b.push(TAG_END);
    put64(b, records);
}

// ---- reading ---------------------------------------------------------------------------------------------------------

/// A cursor over a trace's bytes.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    c: Cursor<'a>,
    records: u64,
    done: bool,
}

impl<'a> Reader<'a> {
    fn field(&mut self, n: usize) -> Result<&'a [u8], Error> {
        self.c.take(n).ok_or(Error::Short)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.c.array().ok_or(Error::Short)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        self.c.u8().ok_or(Error::Short)
    }

    fn u16(&mut self) -> Result<u16, Error> {
        self.c.le_u16().ok_or(Error::Short)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        self.c.le_u32().ok_or(Error::Short)
    }

    fn u64(&mut self) -> Result<u64, Error> {
        self.c.le_u64().ok_or(Error::Short)
    }

    /// Opens `bytes`: the header, and a reader positioned at the first record.
    ///
    /// # Errors
    /// Not LSD1, another version or register file, or short.
    pub fn open(bytes: &'a [u8]) -> Result<(Header, Reader<'a>), Error> {
        let mut r = Reader {
            c: Cursor::new(bytes),
            records: 0,
            done: false,
        };
        if r.field(4)? != MAGIC {
            return Err(Error::Magic);
        }
        let version = r.u16()?;
        if version != VERSION {
            return Err(Error::Version(version));
        }
        let _flags = r.u16()?;
        let page = r.u8()?;
        let layout = r.u8()?;
        let n = usize::from(r.u16()?);
        let label = String::from_utf8_lossy(r.field(n)?).into_owned();
        let instret = r.u64()?;
        let nregs = r.u16()?;
        if usize::from(nregs) != NREGS {
            return Err(Error::Registers(nregs));
        }
        let mut regs = [0u64; NREGS];
        for v in &mut regs {
            *v = r.u64()?;
        }
        Ok((
            Header {
                page,
                layout,
                label,
                instret,
                regs,
            },
            r,
        ))
    }

    fn record(&mut self) -> Result<Option<Record>, Error> {
        if self.done {
            return Ok(None);
        }
        let at = self.c.pos();
        match self.u8()? {
            TAG_STEP => {}
            TAG_END => {
                let n = self.u64()?;
                self.done = true;
                return if n == self.records {
                    Ok(None)
                } else {
                    Err(Error::Count(n))
                };
            }
            _ => return Err(Error::Bad(at)),
        }
        let flags = self.u8()?;
        let outcome = match flags >> 4 {
            0 => Outcome::Ran,
            1 => Outcome::Idle,
            2 => Outcome::Stopped,
            _ => return Err(Error::Bad(at + 1)),
        };
        let mut rec = Record {
            outcome: Some(outcome),
            ..Record::default()
        };
        if flags & 1 != 0 {
            let vector = self.u8()?;
            let from = self.u32()?;
            let record = self.array()?;
            rec.entry = Some(Entry { vector, from, record });
        }
        if flags & 2 != 0 {
            let pc = self.u32()?;
            let window = self.array()?;
            rec.bundle = Some(Bundle { pc, window });
        }
        if flags & 4 != 0 {
            rec.stop = Some(self.u32()?);
        }
        if flags & 8 != 0 {
            let vector = self.u8()?;
            let record = self.array()?;
            rec.fetch = Some(Fetch { vector, record });
        }
        let na = self.u16()?;
        rec.accesses.reserve(usize::from(na));
        for _ in 0..na {
            let k = self.c.pos();
            let kind = Kind::of(self.u8()?).ok_or(Error::Bad(k))?;
            let addr = self.u32()?;
            let value = self.u16()?;
            rec.accesses.push(Access { kind, addr, value });
        }
        let nr = self.u8()?;
        rec.regs.reserve(usize::from(nr));
        for _ in 0..nr {
            let i = self.u8()?;
            if usize::from(i) >= NREGS {
                return Err(Error::Bad(self.c.pos() - 1));
            }
            rec.regs.push((i, self.u64()?));
        }
        self.records += 1;
        Ok(Some(rec))
    }
}

impl Iterator for Reader<'_> {
    type Item = Result<Record, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.record() {
            Ok(Some(r)) => Some(Ok(r)),
            Ok(None) => None,
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

// ---- tracing the core ------------------------------------------------------------------------------------------------

/// A bus over another that records a step's data and I/O accesses. Program fetches are not recorded: the record's
/// window carries the bytes.
#[derive(Clone, Debug, Default)]
pub struct TraceBus<B> {
    /// The bus traced.
    pub inner: B,
    acc: Vec<Access>,
}

impl<B> TraceBus<B> {
    /// Traces `inner`.
    pub const fn new(inner: B) -> TraceBus<B> {
        TraceBus { inner, acc: Vec::new() }
    }
}

impl<B: C55xBus> C55xBus for TraceBus<B> {
    /// The traced bus's facts, so the core runs as on its die.
    const CORE: CoreFacts = B::CORE;

    fn vector_return(&self) -> VectorReturn {
        self.inner.vector_return()
    }

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let v = self.inner.read(word, at)?;
        self.acc.push(Access {
            kind: Kind::DataRead,
            addr: word,
            value: v,
        });
        Ok(v)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.write(word, value, at)?;
        self.acc.push(Access {
            kind: Kind::DataWrite,
            addr: word,
            value,
        });
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        let v = self.inner.io_read(port, at)?;
        self.acc.push(Access {
            kind: Kind::IoRead,
            addr: u32::from(port),
            value: v,
        });
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)?;
        self.acc.push(Access {
            kind: Kind::IoWrite,
            addr: u32::from(port),
            value,
        });
        Ok(())
    }

    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        self.inner.bus_error(e)
    }

    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        self.inner.reads_on(f)
    }

    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        self.inner.irq_inputs()
    }

    fn idle(&mut self) -> Option<bool> {
        self.inner.idle()
    }

    fn rom_mode(&mut self) {
        self.inner.rom_mode();
    }

    /// The inner bus's coprocessor (TI's hardware extensions), unrecorded: LSD1 has no record for it.
    fn copr(&mut self, op: &crate::copr::CoprOp) -> Option<crate::copr::CoprResult> {
        self.inner.copr(op)
    }
}

/// A step's record, made from `core` after the step, on any bus: `outcome`, `accesses` (in bus order), the entry's and
/// the bundle's vector records (read at `ivp`, IVPD and IVPH as before the step), the bundle's [`WINDOW`], the stop's
/// pc, and the registers changed since `prev`, which then becomes the current file. `peek` fills a zeroed buffer with
/// program bytes from an address, counting nothing. Used by [`Tracer::step`] and by a machine's step observer.
pub fn record_step<B: C55xBus>(
    core: &Lead3<B>,
    outcome: Outcome,
    accesses: Vec<Access>,
    (ivpd, ivph): (u16, u16),
    prev: &mut [u64; NREGS],
    mut peek: impl FnMut(u32, &mut [u8]),
) -> Record {
    let last = core.last();
    let now = registers(core.regs());
    let mut rec = Record {
        outcome: Some(outcome),
        accesses,
        ..Record::default()
    };
    if let Some((vector, from)) = last.entry {
        let mut record = [0u8; 4];
        peek(vector_address(ivpd, ivph, vector), &mut record);
        rec.entry = Some(Entry { vector, from, record });
    }
    if let Some(pc) = last.bundle {
        let mut window = [0u8; WINDOW];
        peek(pc, &mut window);
        rec.bundle = Some(Bundle { pc, window });
        // a software interrupt or the software reset reads its vector record inside the bundle
        let insn = decode(&window);
        let vector = match insn.row().map(|r| r.flow) {
            Some(Flow::Trap) => insn.field(b'k').map(|(k, _)| (k & 31) as u8),
            Some(Flow::Reset) => Some(0),
            _ => None,
        };
        if let Some(vector) = vector {
            let mut record = [0u8; 4];
            peek(vector_address(ivpd, ivph, vector), &mut record);
            rec.fetch = Some(Fetch { vector, record });
        }
    }
    if outcome == Outcome::Stopped {
        rec.stop = core.stopped().map(|r| r.pc);
    }
    for (i, (&a, &b)) in prev.iter().zip(now.iter()).enumerate() {
        if a != b {
            rec.regs.push((i as u8, b));
        }
    }
    *prev = now;
    rec
}

/// Steps a core and writes the LSD1 trace of each step.
#[derive(Clone, Debug)]
pub struct Tracer {
    bytes: Vec<u8>,
    records: u64,
    prev: [u64; NREGS],
}

impl Tracer {
    /// A trace labelled `label` from `core`'s state now ([`Header::of`]).
    #[must_use]
    pub fn new<B: C55xBus>(label: &str, core: &Lead3<TraceBus<B>>) -> Tracer {
        let header = Header::of(label, core);
        Tracer {
            bytes: encode_header(&header),
            records: 0,
            prev: header.regs,
        }
    }

    /// Records written.
    #[must_use]
    pub const fn records(&self) -> u64 {
        self.records
    }

    /// The trace's bytes so far (without its trailer).
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Runs and records one step of `core` on `bus` ([`record_step`]).
    pub fn step<B: C55xBus>(&mut self, core: &mut Lead3<TraceBus<B>>, bus: &mut TraceBus<B>) -> Step {
        let ivp = (core.regs().ivpd, core.regs().ivph);
        bus.acc.clear();
        let s = core.step(bus);
        let outcome = match s {
            Step::Ran => Outcome::Ran,
            Step::Idle => Outcome::Idle,
            Step::Stopped => Outcome::Stopped,
        };
        let accesses = core::mem::take(&mut bus.acc);
        let rec = record_step(core, outcome, accesses, ivp, &mut self.prev, |at, buf| {
            bus.inner.fetch(at, buf);
        });
        encode_record(&mut self.bytes, &rec);
        self.records += 1;
        s
    }

    /// Ends the trace: its bytes, the trailer included.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        encode_end(&mut self.bytes, self.records);
        self.bytes
    }
}

impl<B: C55xBus> ngfxe_emu_core::StepCrossing for TraceBus<B> {
    fn yield_after_step(&mut self) -> bool {
        self.inner.yield_after_step()
    }
}

#[cfg(test)]
mod tests {
    use super::{NREGS, id};
    use crate::regs::REG_NAMES;

    /// Each id a replay names is its register's number in the register file (LSD1's ids are frozen).
    #[test]
    fn a_replays_ids_are_its_registers() {
        assert_eq!(NREGS, 80);
        for (at, name) in [
            (id::AC0, "AC0"),
            (id::T0, "T0"),
            (id::AR0, "AR0"),
            (id::AR0H, "AR0H"),
            (id::CDP, "CDP"),
            (id::CDPH, "CDPH"),
            (id::DP, "DP"),
            (id::DPH, "DPH"),
            (id::MDP05, "MDP05"),
            (id::MDP67, "MDP67"),
            (id::PDP, "PDP"),
            (id::SP, "SP"),
            (id::SSP, "SSP"),
            (id::SPH, "SPH"),
            (id::BK03, "BK03"),
            (id::BSA01, "BSA01"),
            (id::TRN0, "TRN0"),
            (id::BRC0, "BRC0"),
            (id::BRS1, "BRS1"),
            (id::RSA0, "RSA0"),
            (id::REA0, "REA0"),
            (id::CSR, "CSR"),
            (id::RPTC, "RPTC"),
            (id::IER0, "IER0"),
            (id::IFR0, "IFR0"),
            (id::IVPD, "IVPD"),
            (id::IVPH, "IVPH"),
            (id::ST0, "ST0_55"),
            (id::PC, "PC"),
            (id::RETA, "RETA"),
            (id::CFCT, "CFCT"),
            (id::DBIER0, "DBIER0"),
            (id::DBSTAT, "DBSTAT"),
            (id::XPC, "XPC"),
            (id::MMR37, "MMR37"),
            (id::MMR5C, "MMR5C"),
            (id::LOOPCTX, "LOOPCTX"),
            (id::STACK, "STACK"),
            (id::STACKINIT, "STACKINIT"),
            (id::IDLE, "IDLE"),
            (id::INTMWIN, "INTMWIN"),
            (id::NMIPEND, "NMIPEND"),
            (id::LINES, "LINES"),
            (id::XCC, "XCC"),
        ] {
            assert_eq!(REG_NAMES[usize::from(at)], name, "id {at}");
        }
    }
}
