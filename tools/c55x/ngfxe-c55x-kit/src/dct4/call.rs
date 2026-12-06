// SPDX-License-Identifier: MPL-2.0

//! A call into the firmware from the core's bare harness — the kernel harness: an entry point (a codec or equaliser
//! kernel) called with the caller's inputs and run to its return, through the core's own `CALL` and `RET`.
//!
//! **The trampoline.** [`call`] maps a small RAM store at [`TRAMPOLINE`] — program bytes the die layout
//! ([`super::die`]) leaves free, between the internal RAM and PDRAM bank 3 (no firmware access reaches them: an access
//! there would be unmapped without it) — and writes two instructions there, assembled by `ngfxe-isa-c55x`'s encoder:
//! `CALL P24` to the entry and `B` to itself. The core starts at the trampoline with the caller's registers and memory;
//! the call returns when the pc reaches the `B` — the kernel's `RET` came back — and the report says how it ended:
//! returned, stopped (the unknown-access policy's report), idle, or out of its budget. On any other bus, or with
//! another step (a tracer's), the same call is [`prepare`] then [`run_to`].
//!
//! **The inputs are the caller's**: registers through [`Lead3::regs_mut`] (the stack pointers written, the modes the
//! kernel's code expects — the C context's `ST1_55` sets SXMD, CPL, ARMS, INTM), buffers through
//! [`BareBus::put_words`]. Nothing here guesses a kernel's signature: which registers carry which argument is the
//! caller's reading of the kernel's code \[S\].

use ngfxe_cpu_c55x::{BareBus, C55xBus, Lead3, Step, StopReport};
use ngfxe_isa_c55x::encode::encode_bits;

/// Where the trampoline goes: program byte `0x030000` (data word `0x018000`), a hole in the die layout.
pub const TRAMPOLINE: u32 = 0x03_0000;
/// The trampoline store's bytes.
pub const TRAMPOLINE_BYTES: usize = 0x100;

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The kernel returned to the trampoline.
    Returned,
    /// The core stopped (the unknown-access policy's report).
    Stopped(StopReport),
    /// The core idles.
    Idle,
    /// The budget ran out.
    Budget,
}

/// What a call did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallReport {
    /// The entry point.
    pub entry: u32,
    /// How it ended.
    pub ended: Ended,
    /// Instructions retired from the trampoline's `CALL` to the end.
    pub instructions: u64,
    /// Cycles by the cost model.
    pub cycles: u64,
    /// Where the pc stood at the end.
    pub pc: u32,
}

/// The trampoline's bytes: `CALL P24 entry`, then `B` to itself.
///
/// # Panics
/// Never: both rows are Table 6-1's and the fields fit (a failure is the encoder's defect).
#[must_use]
pub fn trampoline(entry: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = encode_bits(
        "01101100 PPPPPPPP PPPPPPPP PPPPPPPP",
        &[(b'P', entry & 0x00FF_FFFF)],
        false,
        None,
        &[],
    )
    .expect("CALL P24 encodes");
    out.extend_from_slice(enc.bytes());
    // B L7 to itself: the label counts from the instruction's end, two bytes on
    let enc = encode_bits("0100101E 0LLLLLLL", &[(b'L', 0x7E)], false, None, &[]).expect("B L7 encodes");
    out.extend_from_slice(enc.bytes());
    out
}

/// Maps the trampoline's store on a bare bus where nothing does, and loads `code` there.
pub fn map_trampoline(bus: &mut BareBus, code: &[u8]) {
    if bus.byte(TRAMPOLINE).is_none() {
        bus.map_ram("trampoline", TRAMPOLINE, TRAMPOLINE_BYTES);
    }
    bus.load(TRAMPOLINE, code);
}

/// **A call of `entry` made ready on any bus**: the trampoline's code put in place by `map` (on a bare bus,
/// [`map_trampoline`]; on a bus over one, the same on the bus inside), the core's pre-decoded code there dropped, the core
/// at the trampoline with the caller's registers. The address the call returns to, for [`run_to`].
pub fn prepare<B: C55xBus>(core: &mut Lead3<B>, bus: &mut B, map: impl FnOnce(&mut B, &[u8]), entry: u32) -> u32 {
    let code = trampoline(entry);
    map(bus, &code);
    core.invalidate(TRAMPOLINE, TRAMPOLINE + code.len() as u32);
    let back = TRAMPOLINE + code.len() as u32 - 2;
    core.force_pc(TRAMPOLINE);
    back
}

/// **A prepared call run** by `step` (the core's own, or a tracer's around it) until the pc reaches `back` — the
/// kernel returned to the trampoline — the core stops or idles, or `budget` instructions have run: how it ended.
pub fn run_to<B: C55xBus>(
    core: &mut Lead3<B>,
    bus: &mut B,
    back: u32,
    budget: u64,
    mut step: impl FnMut(&mut Lead3<B>, &mut B) -> Step,
) -> Ended {
    let i0 = core.instret();
    loop {
        if core.instret() - i0 >= budget {
            break Ended::Budget;
        }
        match step(core, bus) {
            Step::Ran => {}
            Step::Idle => break Ended::Idle,
            Step::Stopped => match core.take_stop() {
                Some(r) => break Ended::Stopped(r),
                None => break Ended::Idle,
            },
        }
        if core.regs().pc == back {
            break Ended::Returned;
        }
    }
}

/// Calls `entry` from the trampoline on a bare bus and runs until it returns, the core stops or idles, or `budget`
/// instructions have run ([`prepare`], [`run_to`] with the core's own step); the core's registers are the caller's
/// (set them first), its pre-decoded code at the trampoline dropped.
pub fn call(core: &mut Lead3<BareBus>, bus: &mut BareBus, entry: u32, budget: u64) -> CallReport {
    let back = prepare(core, bus, map_trampoline, entry);
    let (i0, c0) = (core.instret(), core.cycles());
    let ended = run_to(core, bus, back, budget, |c, b| c.step(b));
    CallReport {
        entry,
        ended,
        instructions: core.instret() - i0,
        cycles: core.cycles() - c0,
        pc: core.regs().pc,
    }
}
