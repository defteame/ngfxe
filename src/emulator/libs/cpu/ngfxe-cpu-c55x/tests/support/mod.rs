// SPDX-License-Identifier: MPL-2.0

//! Test support: an assembler over `ngfxe-isa-c55x`'s encoder (programs are built in code, never cut from firmware),
//! a core on RAM, a bus that records the data accesses, and the firmware trials' dies.

#![allow(dead_code, unreachable_pub)]

pub mod a_unit;
pub mod p_unit;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Regs, StatusLayout, Step, status};
use ngfxe_emu_core::{IrqInputs, Origin};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::table::Qual;

/// A program under construction.
#[derive(Default)]
pub struct Asm {
    pub bytes: Vec<u8>,
}

impl Asm {
    /// Appends the row with pattern `bits`, `fields` as (letter, value), the operand's extension and qualifiers.
    pub fn ins(&mut self, bits: &str, fields: &[(u8, u32)], ext: Option<u32>, quals: &[Qual]) -> &mut Self {
        self.raw(bits, fields, false, ext, quals)
    }

    /// As [`Asm::ins`], with the parallel-enable bit set (the second half of a pair).
    pub fn par(&mut self, bits: &str, fields: &[(u8, u32)]) -> &mut Self {
        self.raw(bits, fields, true, None, &[])
    }

    fn raw(&mut self, bits: &str, fields: &[(u8, u32)], e: bool, ext: Option<u32>, quals: &[Qual]) -> &mut Self {
        let enc = encode_bits(bits, fields, e, ext, quals).unwrap_or_else(|err| panic!("{bits}: {err:?}"));
        self.bytes.extend_from_slice(enc.bytes());
        self
    }

    /// The address the next instruction goes to, from `base`.
    pub fn here(&self, base: u32) -> u32 {
        base + self.bytes.len() as u32
    }
}

/// Where the test programs start.
pub const CODE: u32 = 0x1000;

/// `port(#k16)`'s operand byte (the port's absolute address in the extension).
pub const PORT16: u32 = 0x51;

/// A core with `cfg` on 128 KiB of RAM at byte 0 (and page 40h), `code` at [`CODE`].
pub fn core_with(cfg: Config, code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.map_ram("page 40h", 0x80_0000, 0x2_0000);
    bus.load(CODE, code);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    (c, bus)
}

/// Sets mode `m` in `r` where the Lead3 layout places it; a mode with no place fails the test.
pub fn set_lead3(r: &mut Regs, m: Mode, v: bool) {
    assert!(status::set(StatusLayout::Lead3, r, m, v), "{m:?} has a place");
}

/// Runs `n` bundles, each of which must run.
pub fn run(c: &mut Lead3<BareBus>, bus: &mut BareBus, n: usize) {
    for i in 0..n {
        let s = c.step(bus);
        assert_eq!(s, Step::Ran, "bundle {i}: {:?}", c.stopped());
    }
}

/// A bus that records the data words read and written, over another.
pub struct Recorder<B> {
    pub inner: B,
    pub reads: Vec<u32>,
    pub writes: Vec<(u32, u16)>,
}

impl<B> Recorder<B> {
    pub fn new(inner: B) -> Self {
        Recorder {
            inner,
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }
}

impl<B: C55xBus> C55xBus for Recorder<B> {
    /// The inner bus's die.
    const CORE: ngfxe_cpu_c55x::CoreFacts = B::CORE;

    fn vector_return(&self) -> ngfxe_cpu_c55x::VectorReturn {
        self.inner.vector_return()
    }
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.reads.push(word);
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.writes.push((word, value));
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
    fn bus_error(&mut self, e: &ngfxe_cpu_c55x::BusError) -> Result<(), BusFault> {
        self.inner.bus_error(e)
    }
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        self.inner.irq_inputs()
    }
    fn idle(&mut self) -> Option<bool> {
        self.inner.idle()
    }
}

impl<B: C55xBus> ngfxe_emu_core::StepCrossing for Recorder<B> {}

/// The die of `build` from `ngfxe factory`'s newest revision (`NGFXE_CACHE/dies`, else the user's cache directory),
/// found by `ngfxe_testkit::corpus::die`.
pub fn die(build: &str) -> Option<std::path::PathBuf> {
    ngfxe_testkit::corpus::die(build)
}

/// The builds whose DSP images the firmware trials run the core on (the LSD1 golden's rows), each with the data word
/// of its zero-fill start table.
pub const BUILDS: [(&str, u32); 6] = [
    ("rh20-0408", 0x40_FC1C),
    ("rh20-0634", 0x40_FC84),
    ("rm37-0310", 0x40_F52C),
    ("rm37-0410", 0x40_F52C),
    ("rm37-0420", 0x40_F52C),
    ("rm37-0440", 0x40_F52C),
];
