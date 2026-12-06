// SPDX-License-Identifier: MPL-2.0

//! The A unit's test helpers: a few instructions on a core over RAM pages, the data accesses recorded. Modes are set
//! where the layout places them; a mode with no place fails the test.

#![allow(dead_code, unused_imports, unreachable_pub)]

use ngfxe_cpu_c55x::status::{Mode, Place, place};
use ngfxe_cpu_c55x::{BareBus, Config, Lead3, StatusLayout, Step, Stop};
use ngfxe_isa_c55x::table::Qual;

use super::{Asm, CODE, Recorder};

/// The core the tests run.
pub type Core = Lead3<Recorder<BareBus>>;

/// The pages of RAM the harness maps besides page 0 (which holds the code at [`CODE`]).
pub const PAGES: [u32; 8] = [0x01, 0x05, 0x10, 0x13, 0x16, 0x17, 0x40, 0x7F];

/// A bus of RAM: main data page 0 and [`PAGES`], `code` at [`CODE`].
#[must_use]
pub fn ram(code: &[u8]) -> Recorder<BareBus> {
    let mut bus = BareBus::new();
    bus.map_ram("page 0", 0, 0x2_0000);
    for p in PAGES {
        bus.map_ram("a page", p << 17, 0x2_0000);
    }
    bus.load(CODE, code);
    Recorder::new(bus)
}

/// A core with `cfg` at [`CODE`] over [`ram`], C54CM clear (T0 serves the T0 modes; the Lead3's layout has no C54CM
/// and reads it 0, `L3-ST1-BIT5`).
#[must_use]
pub fn core(cfg: Config, a: &Asm) -> (Core, Recorder<BareBus>) {
    let bus = ram(&a.bytes);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    if matches!(place(cfg.status, Mode::C54cm), Place::At { .. }) {
        set(&mut c, Mode::C54cm, false);
    }
    assert!(!c.mode(Mode::C54cm), "{:?}: C54CM reads 1", cfg.status);
    (c, bus)
}

/// A core as [`core`] with C54CM = `c54cm`; for 1, revision 2's status layout, which places the mode, with `cfg`'s
/// page model.
#[must_use]
pub fn core_c54cm(cfg: Config, c54cm: bool, a: &Asm) -> (Core, Recorder<BareBus>) {
    if !c54cm {
        return core(cfg, a);
    }
    let (mut c, bus) = core(
        Config {
            status: StatusLayout::Rev2,
            ..cfg
        },
        a,
    );
    set(&mut c, Mode::C54cm, true);
    (c, bus)
}

/// Sets mode `m` where the core's layout places it.
///
/// # Panics
/// When the layout gives `m` no place.
pub fn set(c: &mut Core, m: Mode, v: bool) {
    let layout = c.config().status;
    assert!(c.set_mode(m, v), "{m:?} has no place in the {layout:?} layout");
}

/// Steps once; the step must run.
pub fn step(c: &mut Core, bus: &mut Recorder<BareBus>) {
    let s = c.step(bus);
    assert_eq!(s, Step::Ran, "{:?}", c.stopped().map(ToString::to_string));
}

/// Steps once, which must stop; takes the stop and returns it.
pub fn stop(c: &mut Core, bus: &mut Recorder<BareBus>) -> Stop {
    assert_eq!(c.step(bus), Step::Stopped);
    c.take_stop().unwrap().stop
}

/// Clears the recorded accesses.
pub fn forget(bus: &mut Recorder<BareBus>) {
    bus.reads.clear();
    bus.writes.clear();
}

/// The ISA's operand encoders: AR `n` with modifier code `code`, a direct operand `@dma`, a dual operand field
/// `XXX MMM`.
pub use ngfxe_isa_c55x::operand::{ar_indirect as ar, direct as dma, dual_indirect as xy};

/// `*abs16(#k16)`.
pub const ABS16: u32 = 0x11;
/// `*(#k23)`.
pub const ABS23: u32 = 0x31;
/// `*CDP`, `*CDP+`, `*CDP-`, `*CDP(#K16)`, `*+CDP(#K16)`.
pub const CDP: [u32; 5] = [0x71, 0x91, 0xB1, 0xD1, 0xF1];

/// `MOV Smem, dst`.
pub const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";
/// `MOV src, Smem`.
pub const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
/// `MOV dbl(Lmem), pair(TAx)`.
pub const MOV_DBL_PAIR: &str = "11101101 MMMMMMMM DDDD111x";
/// `MOV Xmem, Ymem`.
pub const MOV_X_Y: &str = "10000000 mmmmmmnn nnnn01xx";
/// `MOV dbl(Xmem), dbl(Ymem)`.
pub const MOV_DBL_X_Y: &str = "10000000 mmmmmmnn nnnn00xx";

/// `MOV Smem, T3` with operand `m` (extension `ext`, qualifiers `q`): a word read.
#[must_use]
pub fn read_word(m: u32, ext: Option<u32>, q: &[Qual]) -> Asm {
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', m), (b'D', 7)], ext, q);
    a
}

/// `MOV dbl(Lmem), pair(T0)` with operand `m`: a long read (T0 the high word, T1 the low).
#[must_use]
pub fn read_long(m: u32, ext: Option<u32>, q: &[Qual]) -> Asm {
    let mut a = Asm::default();
    a.ins(MOV_DBL_PAIR, &[(b'M', m), (b'D', 4)], ext, q);
    a
}
