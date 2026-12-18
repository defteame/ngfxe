// SPDX-License-Identifier: MPL-2.0

//! The Lead3 on the bare harness: the tested builds' DSP code run from the reset vector to `main`'s first idle, then
//! each live vector's handler run from that idle to `RETI`.
//!
//! The harness has the bare peripherals (`ngfxe_c55x_kit::dct4::BARE_PERIPHERALS`) and log-and-latch I/O, and traces in
//! LSD1 (`docs/formats/lsd1.md`). The traces stay private: kept in memory and hashed, never written into the tree.

use std::collections::BTreeMap;

use ngfxe_c55x_kit::dct4::BARE_PERIPHERALS;
use ngfxe_c55x_kit::dct4::call::{TRAMPOLINE, map_trampoline};
use ngfxe_cpu_c55x::trace::{Kind, Reader, TraceBus, Tracer};
use ngfxe_cpu_c55x::{BareBus, Config, LEAD3_SECTION, Lead3, Mode, Step, StopReport, VectorReturn};
use ngfxe_emu_core::{IrqInputs, Processor};
use ngfxe_isa_c55x::decode::{Unknown, decode};
use ngfxe_isa_c55x::encode::{encode, row_of};
use ngfxe_isa_c55x::table::Flow;

/// The tested builds whose row names the kernels the bare-harness trials call.
pub fn kernel_builds() -> Vec<&'static str> {
    crate::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp_where(|f| f.kernels.is_some())
        .ids()
}

/// The live maskable vectors: v0 is the boot itself, v27 software-only.
pub const LIVE: [u8; 12] = [2, 3, 4, 6, 7, 9, 10, 12, 13, 14, 15, 24];

/// The software-only live vector (its handler records the stacked return address and ends in `B $`).
pub const SOFTWARE: u8 = 27;

/// The API RAM's data words.
pub const API_RAM: std::ops::RangeInclusive<u32> = 0x6000..=0x63F7;

/// How far a boot may run before it must have reached its first idle: the UPP8M's builds idle within 3 M instructions;
/// the UPP2M's reset handler copies and fills its RAM first, and the 1600's 7.02 idles at 4,852,696 \[C:run\]; the
/// budget leaves room over that. A rig that boots through the devices holds its boot to the same.
pub const BOOT_BUDGET: u64 = 8_000_000;

/// How far a handler may run.
const ISR_BUDGET: u64 = 2_000_000;

/// The core the trials run: the Lead3 preset on a traced bare bus.
pub type Core = Lead3<TraceBus<BareBus>>;

/// The return `build`'s DSP die keeps for the Lead3's vector bits `10` (`TestBuild::dsp_fast_return`): what its bare
/// bus answers the core and what the reference replays its traces with, as the machine's bus answers for its die.
#[must_use]
pub fn vector_return(build: &str) -> VectorReturn {
    if crate::builds().get(build).is_some_and(|b| b.dsp_fast_return()) {
        VectorReturn::Fast
    } else {
        VectorReturn::Slow
    }
}

/// A die's bare bus, traced: the DSP layout with the bare peripherals, the top bank whole where the die's DSP program
/// asks it ([`crate::rig::asks`]; the later generation's reset handler copies a section there), answering `build`'s
/// die's return ([`vector_return`]).
pub fn bare(build: &str, nor: &[u8]) -> TraceBus<BareBus> {
    TraceBus::new(die_bus(build, nor).with_peripherals(&BARE_PERIPHERALS))
}

/// [`bare`] without the peripherals and the tracer: the memory of the bare harness and the bare rig
/// (`crate::lle::DspBus`).
#[must_use]
pub(crate) fn die_bus(build: &str, nor: &[u8]) -> BareBus {
    let mut b = if crate::rig::asks(nor, true).is_ok_and(|a| a.top_bank) {
        with_top_bank(nor)
    } else {
        ngfxe_c55x_kit::dct4::die(nor)
    };
    lay_late(&mut b, nor);
    b.with_vector_return(vector_return(build))
}

/// In the later form of the DSP region (`ngfxe_fw_mcu::dsp::late`), what the MCU lays before it releases the DSP: the
/// vectors from their own place in the flash in the boot window, and the sections of its list, unpacked, in RAM at
/// their DSP addresses. The earlier form's die is left as it is.
fn lay_late(b: &mut BareBus, nor: &[u8]) {
    use ngfxe_fw_mcu::dsp::late;
    let Some(list) = late::list_of(nor) else { return };
    let at = (late::VECTORS_AT - 0x0100_0000) as usize;
    if let Some(v) = nor.get(at..at + usize::from(late::VECTOR_BYTES)) {
        let mut window = [0u8; 256];
        window[..v.len()].copy_from_slice(v);
        b.load(ngfxe_c55x_kit::dct4::BOOT_WINDOW, &window);
    }
    for s in late::sections(nor, list).unwrap_or_default() {
        b.load(s.dst, &s.bytes);
    }
}

/// `ngfxe_c55x_kit::dct4::die`'s layout with the top bank (`ngfxe_fw_mcu::dsp::boot::TOP_BANK`, the last 8 KiB of
/// program space) as RAM over the flash and the boot window, and the vector table in the boot window as the MCU copies
/// it: the bare twin of the one fabric's alias over the whole top bank (`DspFabricConfig::top_bank`).
fn with_top_bank(nor: &[u8]) -> BareBus {
    let die = ngfxe_c55x_kit::dct4::die(nor);
    let (lo, hi) = ngfxe_fw_mcu::dsp::boot::TOP_BANK;
    let mut b = BareBus::new();
    // the first store that covers an address answers it: the top bank before the flash and the boot window
    b.map_ram("top bank", lo, (hi - lo) as usize);
    for s in die.stores() {
        if s.writable {
            b.map_ram(&s.name, s.base, s.bytes.len());
        } else {
            b.map_rom(&s.name, s.base, s.bytes.clone());
        }
    }
    let (vt, n) = ngfxe_c55x_kit::dct4::VECTOR_TABLE;
    if let Some(v) = nor.get(vt as usize..vt as usize + n) {
        b.load(ngfxe_c55x_kit::dct4::BOOT_WINDOW, v);
    }
    b
}

/// An `IDLE` the core executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle {
    /// Instructions retired when it ran.
    pub instret: u64,
    /// Its address.
    pub pc: u32,
    /// INTM then.
    pub intm: bool,
    /// IER0, IER1 then.
    pub ier: [u16; 2],
    /// Whether ICR's CPU domain (bit 0) was set: the core idles only then.
    pub icr_cpu: bool,
}

/// The vectors `ier` enables (IER0 bits 2–15, IER1 bits 0–10 = vectors 16–26).
pub fn enabled(ier: [u16; 2]) -> Vec<u8> {
    let mut v = Vec::new();
    for n in 2..16u8 {
        if ier[0] & 1 << n != 0 {
            v.push(n);
        }
    }
    for n in 0..11u8 {
        if ier[1] & 1 << n != 0 {
            v.push(16 + n);
        }
    }
    v
}

/// A boot from the reset vector to the first idle that stops the core.
pub struct Boot {
    /// The core, at its first idle (or where it stopped).
    pub core: Core,
    /// The bus.
    pub bus: TraceBus<BareBus>,
    /// The boot's LSD1 trace.
    pub trace: Vec<u8>,
    /// Instructions retired when `init` was called and when `main` was entered.
    pub init: Option<u64>,
    /// See [`Boot::init`].
    pub main: Option<u64>,
    /// The `IDLE`s it executed, in order.
    pub idles: Vec<Idle>,
    /// The idle that stopped the core: `main`'s first.
    pub gate: Option<Idle>,
    /// The memory when `init` was called (the reset handler's tables done).
    pub at_init: Option<BareBus>,
    /// The stack words the reset handler's calls used before `init`: SP's and SSP's `[lowest, first loaded)`.
    pub stack_words: [(u16, u16); 2],
    /// The registers when `main` was entered.
    pub at_main: Option<ngfxe_cpu_c55x::Regs>,
    /// The stop, if the boot stopped.
    pub stop: Option<StopReport>,
}

/// Boots `nor` (whose reset handler calls `init` at `init` and enters `main` at `main`, `ngfxe-fw-mcu::dsp`'s walk)
/// from the reset vector until the core idles, stops, or retires [`BOOT_BUDGET`] instructions.
pub fn boot(build: &str, nor: &[u8], init: u32, main: u32) -> Box<Boot> {
    let mut bus = bare(build, nor);
    let mut core: Core = Lead3::new(Config::lead3());
    let mut t = Tracer::new(&format!("{build} boot"), &core);
    let mut b = Box::new(Boot {
        core: Lead3::new(Config::lead3()),
        bus: TraceBus::new(BareBus::new()),
        trace: Vec::new(),
        init: None,
        main: None,
        idles: Vec::new(),
        gate: None,
        at_init: None,
        stack_words: [(u16::MAX, 0); 2],
        at_main: None,
        stop: None,
    });
    while core.instret() < BOOT_BUDGET {
        let pc = core.regs().pc;
        if pc == init && b.init.is_none() {
            b.init = Some(core.instret());
            b.at_init = Some(bus.inner.clone());
        }
        if pc == main && b.main.is_none() {
            b.main = Some(core.instret());
            b.at_main = Some(*core.regs());
        }
        if b.init.is_none() {
            let r = core.regs();
            for (k, (init_done, v)) in [(r.sp_init, r.sp), (r.ssp_init, r.ssp)].into_iter().enumerate() {
                let w = &mut b.stack_words[k];
                if init_done {
                    if w.1 == 0 {
                        w.1 = v;
                    }
                    w.0 = w.0.min(v);
                }
            }
        }
        let s = t.step(&mut core, &mut bus);
        match s {
            Step::Ran => {
                let last = core.last();
                if let Some(at) = last.bundle {
                    let mut w = [0u8; 8];
                    ngfxe_cpu_c55x::C55xBus::fetch(&mut bus.inner, at, &mut w);
                    if decode(&w).row().is_some_and(|r| r.flow == Flow::Idle) {
                        let icr = bus.inner.ports().get(&0x0001).map_or(0, |p| p.value);
                        b.idles.push(Idle {
                            instret: core.instret(),
                            pc: at,
                            intm: core.intm(),
                            ier: core.regs().ier,
                            icr_cpu: icr & 1 != 0,
                        });
                    }
                }
            }
            Step::Idle => {
                b.gate = b.idles.last().copied();
                break;
            }
            Step::Stopped => {
                b.stop = core.stopped().copied();
                break;
            }
        }
    }
    b.trace = t.finish();
    b.core = core;
    b.bus = bus;
    b
}

/// How a handler's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// `RETI` at this address returned to the interrupted context's pc and SP.
    Reti(u32),
    /// A branch to itself at this address (v27's end).
    SelfLoop(u32),
    /// The core stopped.
    Stop(StopReport),
    /// The core idled before the handler returned.
    Idle(u32),
    /// Out of budget at this pc.
    Budget(u32),
}

/// A handler's run from the first idle.
pub struct Isr {
    /// The vector.
    pub vector: u8,
    /// Its IER bit was clear at the idle and the trial set it.
    pub forced: bool,
    /// Instructions from the request to the entry.
    pub to_entry: Option<u64>,
    /// The pc the entry left and SP before it.
    pub from: Option<(u32, u16)>,
    /// How it ended.
    pub end: End,
    /// Instructions from the entry to the end.
    pub instructions: u64,
    /// The run's LSD1 trace (from the request).
    pub trace: Vec<u8>,
    /// The index of the entry's record in the trace.
    pub entry_record: Option<u64>,
}

/// Restores the core `snap` (its `lead3` section) on a copy of `bus`.
pub fn restore(snap: &[u8], bus: &TraceBus<BareBus>) -> (Core, TraceBus<BareBus>) {
    let mut core: Core = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).expect("the lead3 section loads");
    (core, TraceBus::new(bus.inner.clone()))
}

/// The core's `lead3` section.
pub fn snapshot(core: &mut Core) -> Vec<u8> {
    ngfxe_emu_state::save(LEAD3_SECTION.name, core).expect("the lead3 section saves")
}

/// Raises maskable `vector` at the idle `snap` (setting its IER bit if clear) and runs until its handler's `RETI`
/// returns to the interrupted context, the core stops or idles, or the instruction budget is spent.
pub fn isr(build: &str, snap: &[u8], bus0: &TraceBus<BareBus>, vector: u8) -> Isr {
    let (mut core, mut bus) = restore(snap, bus0);
    let (i, m) = if vector < 16 {
        (0, 1u16 << vector)
    } else {
        (1, 1u16 << (vector - 16))
    };
    let forced = core.regs().ier[i] & m == 0;
    if forced {
        core.regs_mut().ier[i] |= m;
    }
    let mut t = Tracer::new(&format!("{build} v{vector}"), &core);
    core.set_irq_inputs(IrqInputs(1 << vector));
    run_handler(&mut core, &mut bus, t_step(&mut t), vector, forced).finish(t)
}

/// [`isr`] for the software interrupt `vector`: `INTR #vector` executed from the trampoline at the idle `snap`.
pub fn soft(build: &str, snap: &[u8], bus0: &TraceBus<BareBus>, vector: u8) -> Isr {
    let (mut core, mut bus) = restore(snap, bus0);
    let row = row_of("10010101 0xxkkkkk").expect("INTR k5 is a row");
    let intr = encode(row, &[(b'k', u32::from(vector))], false, None, &[]).expect("INTR encodes");
    map_trampoline(&mut bus.inner, intr.bytes());
    core.invalidate(TRAMPOLINE, TRAMPOLINE + 8);
    // the harness takes the idle core over: out of its gate, at the trampoline
    core.regs_mut().idle = false;
    core.force_pc(TRAMPOLINE);
    let mut t = Tracer::new(&format!("{build} v{vector}"), &core);
    run_handler(&mut core, &mut bus, t_step(&mut t), vector, false).finish(t)
}

/// The tracer's step as a closure.
fn t_step(t: &mut Tracer) -> impl FnMut(&mut Core, &mut TraceBus<BareBus>) -> (Step, u64) + '_ {
    move |c, b| {
        let s = t.step(c, b);
        (s, t.records() - 1)
    }
}

/// A handler's run in progress, its trace still open.
struct Run {
    isr: Isr,
}

impl Run {
    fn finish(mut self, t: Tracer) -> Isr {
        self.isr.trace = t.finish();
        self.isr
    }
}

fn run_handler(
    core: &mut Core,
    bus: &mut TraceBus<BareBus>,
    mut step: impl FnMut(&mut Core, &mut TraceBus<BareBus>) -> (Step, u64),
    vector: u8,
    forced: bool,
) -> Run {
    let i0 = core.instret();
    let mut isr = Isr {
        vector,
        forced,
        to_entry: None,
        from: None,
        end: End::Budget(0),
        instructions: 0,
        trace: Vec::new(),
        entry_record: None,
    };
    let mut entered_at = i0;
    let soft = vector >= 25;
    loop {
        let (pc0, sp0) = (core.regs().pc, core.regs().sp);
        let (s, rec) = step(core, bus);
        let last = core.last();
        if isr.from.is_none() {
            // the entry: the boundary took the vector, or the software interrupt ran
            let entered = match last.entry {
                Some((v, from)) if v == vector => Some(from),
                _ if soft && s == Step::Ran && last.bundle == Some(pc0) && core.regs().sp == sp0.wrapping_sub(3) => {
                    Some(pc0 + 2)
                }
                _ => None,
            };
            if let Some(from) = entered {
                isr.from = Some((from, sp0));
                isr.to_entry = Some(core.instret() - i0);
                isr.entry_record = Some(rec);
                entered_at = core.instret();
                core.set_irq_inputs(IrqInputs::NONE);
            }
        }
        match s {
            Step::Ran => {}
            Step::Idle => {
                isr.end = End::Idle(core.regs().pc);
                break;
            }
            Step::Stopped => {
                isr.end = End::Stop(core.stopped().copied().expect("a stop has its report"));
                break;
            }
        }
        if let (Some((from, sp)), Some(at)) = (isr.from, last.bundle) {
            let mut w = [0u8; 8];
            ngfxe_cpu_c55x::C55xBus::fetch(&mut bus.inner, at, &mut w);
            let row = decode(&w).row();
            if row.is_some_and(|r| r.flow == Flow::Reti) && core.regs().pc == from && core.regs().sp == sp {
                isr.end = End::Reti(at);
                break;
            }
            if core.regs().pc == at && row.is_some_and(|r| r.flow == Flow::Jump) {
                isr.end = End::SelfLoop(at);
                break;
            }
        }
        if core.instret() - i0 >= ISR_BUDGET {
            isr.end = End::Budget(core.regs().pc);
            break;
        }
    }
    isr.instructions = core.instret() - entered_at;
    Run { isr }
}

/// What a trace's records read and wrote ([`touched`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// Ports: reads and writes.
    pub ports: BTreeMap<u16, (u32, u32)>,
    /// API RAM words: reads and writes.
    pub api: BTreeMap<u32, (u32, u32)>,
    /// Data words written outside the API RAM.
    pub data_writes: u64,
}

/// What `trace`'s records from index `from` on touched.
pub fn touched(trace: &[u8], from: u64) -> Touched {
    let (_, r) = Reader::open(trace).expect("an LSD1 trace");
    let mut t = Touched::default();
    for (i, rec) in r.enumerate() {
        let rec = rec.expect("a record");
        if (i as u64) < from {
            continue;
        }
        for a in &rec.accesses {
            match a.kind {
                Kind::IoRead => t.ports.entry(a.addr as u16).or_default().0 += 1,
                Kind::IoWrite => t.ports.entry(a.addr as u16).or_default().1 += 1,
                Kind::DataRead if API_RAM.contains(&a.addr) => t.api.entry(a.addr).or_default().0 += 1,
                Kind::DataWrite if API_RAM.contains(&a.addr) => t.api.entry(a.addr).or_default().1 += 1,
                Kind::DataWrite => t.data_writes += 1,
                Kind::DataRead => {}
            }
        }
    }
    t
}

/// The idle state `snap` as a core on a plain copy of the bare bus (for `c55x::call`).
pub fn plain(snap: &[u8], bus: &TraceBus<BareBus>) -> (Lead3<BareBus>, BareBus) {
    let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).expect("the lead3 section loads");
    // the harness takes the idle core over: out of its gate
    core.regs_mut().idle = false;
    (core, bus.inner.clone())
}

// ---- the kernel harness's inputs (the speed baseline's call mix) ----

/// The codec and equaliser entry points in the build's row (`Kernels::harness`): known for family A's 04.08 and for
/// family B, none for 06.34.
pub fn kernels_of(build: &str) -> Option<&'static [(u32, &'static str)]> {
    crate::builds::upp::row(build).and_then(|f| f.kernels.and_then(|k| k.harness))
}

/// Synthetic inputs \[S\]: the C context's modes (SXMD, CPL, ARMS, INTM: the ISR's word), the pages 0, the pointers
/// AR0–AR7 into a 2 K-word buffer of small pseudo-random values at data words `0x6800`–`0x6FFF` (above the API RAM's
/// 4 KiB class, words the boot neither fills nor copies), counts in T0–T3.
pub fn inputs(core: &mut Lead3<BareBus>, bus: &mut BareBus) {
    let mut x: u32 = 0x1234_5678;
    let words: Vec<u16> = (0..0x800)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((x >> 16) as u16) & 0x0FFF
        })
        .collect();
    bus.put_words(0x6800, &words);
    core.flush_code();
    for m in [Mode::Sxmd, Mode::Cpl, Mode::Arms, Mode::Intm] {
        core.set_mode(m, true);
    }
    let r = core.regs_mut();
    r.st[2] = 0;
    (r.dph, r.mdp05, r.mdp67, r.dp) = (0, 0, 0, 0);
    r.ar = [0x6800, 0x6A00, 0x6C00, 0x6E00, 0x6F00, 0x6F80, 0x6FC0, 0x6FE0];
    r.t = [40, 10, 8, 4];
    r.ac = [0; 4];
}

/// INTM of `core`.
pub fn intm(core: &Core) -> bool {
    core.mode(Mode::Intm)
}

// ---- a descent's stops, as the DSP image's trials count them ----

/// The key a descent's stop is counted under in `dsp_image`'s and `dsp_tables`' reach rows: its head byte in hex, then
/// `.code` (an unassigned sub-code), `.stray` (a stray qualifier), `.trunc` (the bytes end inside it) or `.listed` (a
/// listed form whose decode is unknown); a head no row starts with is the byte alone.
pub fn stop_key(u: Unknown) -> String {
    match u {
        Unknown::Head(h) => format!("{h:02X}"),
        Unknown::Code(h) => format!("{h:02X}.code"),
        Unknown::StrayQualifier(h) => format!("{h:02X}.stray"),
        Unknown::Truncated(h) => format!("{h:02X}.trunc"),
        Unknown::Listed(h, _) => format!("{h:02X}.listed"),
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_isa_c55x::decode::Unknown;

    use super::stop_key;

    #[test]
    fn a_stop_s_key_is_its_head_in_hex_and_its_kind() {
        // the reach rows' goldens count the stops under these keys: a key that moved would move every row
        let keys = [
            Unknown::Head(0xB9),
            Unknown::Code(0x8A),
            Unknown::StrayQualifier(0x9C),
            Unknown::Truncated(0x0F),
            Unknown::Listed(0xEB, 7),
        ]
        .map(stop_key);
        assert_eq!(keys, ["B9", "8A.code", "9C.stray", "0F.trunc", "EB.listed"]);
    }
}
