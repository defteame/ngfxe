// SPDX-License-Identifier: MPL-2.0

//! The P unit on the firmware's own code, on the dies (`NGFXE_CACHE/dies`; skipped loudly without them). Only public
//! facts are asserted: counts, bit positions, addresses; no firmware byte.
//!
//! - The critical sections. Every `BSET #10, ST1_55` followed by four `NOP`s in the die's flash (the Lead3's INTM set
//!   and its pre-2.2 pad, found by the encoder's bytes for those five instructions) runs where the flash holds it, once
//!   for each boundary with an interrupt raised there. Raised in the pre-2.2 window (the pad's four NOPs and the
//!   boundary before the section's first instruction, the five after the set), it is taken there, the window the pad
//!   exists for. Raised after it, it is taken only once INTM is 0 again (the ST1_55 image the entry saves has INTM
//!   clear), until the run meets the section's clear, a row no unit implements, an access the bare harness does not
//!   map, software withdrawing the request (IFR0) or disabling it (IER0), or its budget; each outcome is counted and
//!   reported. A request pending, enabled and INTM clear at the budget's end fails the trial. With revision 2.2's
//!   knob, a request raised at the window's first boundary is taken in none, and the INTM-window tripwire reports
//!   every section where the pre-2.2 window would have let it in.
//! - The vectors. Each live vector of the image (v2–v4, v6, v7, v9, v10, v12–v15, v24) raised once the reset
//!   handler has written both stack pointers (INTM cleared and IER set by the trial): the entry goes through the boot
//!   window's vector table (IVPD = IVPH = FFFFh after the reset) to the record's handler, saving the return address
//!   where the handler was.

#![allow(clippy::disallowed_methods)]

mod support;

use ngfxe_c55x_kit::dct4::{BOOT_WINDOW, FLASH_PROGRAM, VECTOR_TABLE};
use ngfxe_cpu_c55x::{BareBus, Config, IntmWindow, Lead3, Mode, Step, Stop, Trip};
use ngfxe_emu_core::{IrqInputs, Processor};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use support::p_unit;
use support::{Asm, BUILDS, die};

/// The live maskable vectors.
const LIVE: [u8; 12] = [2, 3, 4, 6, 7, 9, 10, 12, 13, 14, 15, 24];

/// Steps a critical-section run may take before it is given up.
const BUDGET: usize = 400;

/// Where the trial's handler stubs go: a RAM page no code of the bare harness is copied to.
const STUB_PAGE: u16 = 0x01F0;

fn fail(e: impl std::fmt::Display) -> Failed {
    Failed::from(e.to_string())
}

/// The boundaries after an INTM set at which the pre-2.2 window still takes an interrupt: the pad's four NOPs and the
/// one before the section's own first instruction (SPRU371F §2.10.2.8).
const WINDOW: usize = 5;

/// The encoder's bytes for `BSET #10, ST1_55` and four `NOP`s.
fn pattern() -> Vec<u8> {
    let mut a = Asm::default();
    a.ins("0100011E kkkk0011", &[(b'k', 10)], None, &[]);
    for _ in 0..4 {
        a.ins("0010000E", &[], None, &[]);
    }
    a.bytes
}

/// A core with the knobs `cfg` on the die at `pc`: stacks in internal RAM, interrupts takeable, every vector's record in
/// [`STUB_PAGE`] pointing at a `NOP; RETI` stub.
fn at_section_with(nor: &[u8], pc: u32, cfg: Config) -> (Lead3<BareBus>, BareBus) {
    let mut bus = ngfxe_c55x_kit::dct4::die(nor);
    let mut stub = Asm::default();
    stub.ins("0010000E", &[], None, &[]);
    stub.ins("0100100E xxxxx101", &[], None, &[]);
    let base = u32::from(STUB_PAGE) << 8;
    for n in 0..32u8 {
        p_unit::vector(&mut bus, STUB_PAGE, n, base + 0x100 + u32::from(n) * 4);
        bus.load(base + 0x100 + u32::from(n) * 4, &stub.bytes);
    }
    let mut c: Lead3<BareBus> = Lead3::new(cfg);
    c.force_pc(pc);
    let r = c.regs_mut();
    r.sp = 0x7000;
    r.ssp = 0x7800;
    r.sp_init = true;
    r.ssp_init = true;
    r.ivpd = STUB_PAGE;
    r.ivph = STUB_PAGE;
    r.ier = [0xFFFC, 0x07FF];
    p_unit::set(&mut c, Mode::Intm, false);
    (c, bus)
}

/// Whether the stub of the last step's entry is where the pc is.
fn in_stub(c: &Lead3<BareBus>) -> bool {
    let base = u32::from(STUB_PAGE) << 8;
    (base + 0x100..base + 0x180).contains(&c.regs().pc)
}

/// How a run of one section with an interrupt raised at boundary `i` ended.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Taken at boundary `b`, INTM clear in the saved image (or in the pad's window).
    Taken(usize),
    /// Taken at boundary `b` with INTM set in the saved image, outside the window: the defect this trial exists for.
    Inside(usize),
    /// The run stopped before the interrupt was taken.
    Stopped(Stop, u32),
    /// The budget ran out with the request still pending and INTM set: held (a polling loop inside the section).
    Held,
    /// The budget ran out after software withdrew the request (a write-1-to-clear of IFR0).
    Withdrawn,
    /// The budget ran out with the request pending but disabled by software (its IER0 bit cleared: the firmware's
    /// initialisation writes IER0 = 0 inside some sections).
    Disabled,
    /// The budget ran out with the request pending, enabled and INTM clear: a request the core failed to take.
    Missed,
}

fn stopped(c: &mut Lead3<BareBus>) -> Outcome {
    let rep = c.take_stop().unwrap();
    if trial::flag("NGFXE_PFW_DEBUG") {
        say(&format!("  stop: {rep}"));
    }
    Outcome::Stopped(rep.stop, rep.pc)
}

fn run_once(nor: &[u8], pc: u32, i: usize) -> Outcome {
    run_once_with(nor, pc, i, Config::lead3()).0
}

/// [`run_once`] with the core's knobs `cfg`: the outcome and the INTM-window tripwire's count at its end.
fn run_once_with(nor: &[u8], pc: u32, i: usize, cfg: Config) -> (Outcome, u64) {
    let (mut c, mut bus) = at_section_with(nor, pc, cfg);
    let o = run_on(&mut c, &mut bus, i);
    (o, c.tripwires().count(Trip::IntmWindow))
}

fn run_on(c: &mut Lead3<BareBus>, bus: &mut BareBus, i: usize) -> Outcome {
    for _ in 0..i {
        match c.step(bus) {
            Step::Ran => {}
            Step::Stopped => return stopped(c),
            Step::Idle => return Outcome::Held,
        }
    }
    c.set_irq_inputs(ngfxe_cpu_c55x::int_line(5).unwrap());
    let mut b = i;
    while b < i + BUDGET {
        let sp = c.regs().sp;
        match c.step(bus) {
            Step::Ran => {}
            Step::Stopped => return stopped(c),
            Step::Idle => return Outcome::Held,
        }
        if in_stub(c) {
            // the ST1_55 image the entry saved: the second word below the data stack's top
            let st1 = bus.word(u32::from(sp) - 2).unwrap();
            let intm = st1 & 1 << 10 != 0;
            return if intm && !(1..=WINDOW).contains(&b) {
                Outcome::Inside(b)
            } else {
                Outcome::Taken(b)
            };
        }
        b += 1;
    }
    let r = c.regs();
    match (r.ifr[0] & 1 << 5 != 0, r.ier[0] & 1 << 5 != 0, c.intm()) {
        (false, _, _) => Outcome::Withdrawn,
        (true, false, _) => Outcome::Disabled,
        (true, true, true) => Outcome::Held,
        (true, true, false) => Outcome::Missed,
    }
}

fn sections(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let nor = std::fs::read(die(build).ok_or_else(|| fail("the die vanished"))?).map_err(fail)?;
    let pat = pattern();
    let flash = &nor[..nor.len().min((BOOT_WINDOW - FLASH_PROGRAM) as usize)];
    let starts: Vec<u32> = flash
        .windows(pat.len())
        .enumerate()
        .filter(|(_, w)| *w == pat.as_slice())
        .map(|(o, _)| FLASH_PROGRAM + o as u32)
        .collect();
    c.ok("the dies hold padded INTM sets", starts.len() >= 30)?;
    let (mut runs, mut held, mut in_pad, mut stopped, mut budget, mut cleared) = (0, 0, 0, 0, 0, 0);
    let (mut withdrawn, mut disabled) = (0, 0);
    let mut reasons: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for &pc in &starts {
        // the window: raised before each of the pad's four NOPs and before the section's first instruction, taken there
        for i in 1..=WINDOW {
            runs += 1;
            let o = run_once(&nor, pc, i);
            c.eq(
                &format!("{pc:06X}: raised at the window's boundary {i}"),
                &o,
                &Outcome::Taken(i),
            )?;
            in_pad += 1;
        }
        // the body: raised at each boundary until the run ends
        let mut i = WINDOW + 1;
        loop {
            runs += 1;
            match run_once(&nor, pc, i) {
                Outcome::Taken(b) => {
                    held += 1;
                    if b > i {
                        cleared += 1;
                    }
                    if b == i {
                        // taken at once: INTM was already clear, the section is over
                        break;
                    }
                }
                Outcome::Inside(b) => {
                    return Err(fail(format!(
                        "{build} {pc:06X}: raised at boundary {i}, taken at {b} with INTM set"
                    )));
                }
                Outcome::Stopped(s, at) => {
                    stopped += 1;
                    let why = match s {
                        // the RAM stores of the die layout (internal RAM, PDRAM banks 3-6 and 8, 7, 2): zeros until the
                        // reset handler copies the sections there, which the bare harness does not run
                        _ if at < 0x2_0000
                            || (0x4_0000..0x4_8000).contains(&at)
                            || (0x40_0000..0x44_0000).contains(&at) =>
                        {
                            "code in RAM the bare harness leaves uncopied".to_owned()
                        }
                        Stop::Unimplemented(_) => "a row no unit implements".to_owned(),
                        Stop::Unmapped { .. } => "an access the bare harness does not map".to_owned(),
                        other => format!("{other}"),
                    };
                    *reasons.entry(why).or_default() += 1;
                    break;
                }
                Outcome::Held => {
                    budget += 1;
                    break;
                }
                Outcome::Withdrawn => {
                    withdrawn += 1;
                    break;
                }
                Outcome::Disabled => {
                    disabled += 1;
                    break;
                }
                Outcome::Missed => {
                    return Err(fail(format!(
                        "{build} {pc:06X}: raised at boundary {i}, pending and enabled with INTM clear, never taken"
                    )));
                }
            }
            i += 1;
            if i > 60 {
                break;
            }
        }
    }
    // revision 2.2's knob: no interrupt in the window, and the tripwire reports each section where the pre-2.2 window
    // would have let in a request raised at the window's first boundary
    let mut reported = 0;
    for &pc in &starts {
        let rev22 = Config {
            intm: IntmWindow::Rev22,
            ..Config::lead3()
        };
        let (o, trips) = run_once_with(&nor, pc, 1, rev22);
        if let Outcome::Taken(b) | Outcome::Inside(b) = o {
            c.ok(
                &format!("{pc:06X}: revision 2.2 takes no request in the window (taken at {b})"),
                b > WINDOW,
            )?;
        }
        c.ok(&format!("{pc:06X}: the tripwire reports the window"), trips >= 1)?;
        reported += 1;
    }
    say(&format!(
        "{build}: revision 2.2's knob: {reported} of {} sections reported by the INTM-window tripwire, none taking the \
         request inside the window",
        starts.len()
    ));
    say(&format!(
        "{build}: {} padded INTM sets in the flash; {runs} runs: {in_pad} raised in the window and taken there, {held} raised \
         after it and taken once INTM was clear ({cleared} of them across the section's clear), {budget} held by INTM \
         through {BUDGET} steps, {withdrawn} withdrawn by software, {disabled} disabled by software (IER0), {stopped} \
         ended by a stop before the interrupt was taken {reasons:?}",
        starts.len()
    ));
    c.ok("no interrupt taken inside a section", true)?;
    Ok(())
}

fn vectors(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let nor = std::fs::read(die(build).ok_or_else(|| fail("the die vanished"))?).map_err(fail)?;
    let (vt, _) = VECTOR_TABLE;
    for n in LIVE {
        let rec = &nor[vt as usize + usize::from(n) * 8..vt as usize + usize::from(n) * 8 + 4];
        let target = u32::from(rec[1]) << 16 | u32::from(rec[2]) << 8 | u32::from(rec[3]);
        let mut bus = ngfxe_c55x_kit::dct4::die(&nor);
        let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
        let mut steps = 0;
        while !(core.regs().sp_init && core.regs().ssp_init) {
            let s = core.step(&mut bus);
            if s != Step::Ran || steps > 100 {
                return Err(fail(format!(
                    "{build}: the reset handler did not write both stack pointers"
                )));
            }
            steps += 1;
        }
        p_unit::set(&mut core, Mode::Intm, false);
        core.regs_mut().ier = [0xFFFC, 0x07FF];
        let (ret, sp, ssp) = (core.regs().pc, core.regs().sp, core.regs().ssp);
        core.set_irq_inputs(IrqInputs(1 << n));
        let s = core.step(&mut bus);
        let r = core.regs();
        c.eq(
            &format!("v{n}: through IVPD/IVPH = FFFFh"),
            (r.ivpd, r.ivph),
            (0xFFFF, 0xFFFF),
        )?;
        let entered = r.pc >= target && r.pc < target + 16
            || (s == Step::Stopped && core.stopped().is_some_and(|st| st.pc >= target && st.pc < target + 16));
        c.ok(&format!("v{n}: the record's handler entered"), entered)?;
        let (d, sy) = (bus.word(u32::from(sp) - 3), bus.word(u32::from(ssp) - 3));
        c.eq(
            &format!("v{n}: the return address saved"),
            (d, sy.map(|w| w & 0xFF)),
            (Some(ret as u16), Some((ret >> 16) as u16)),
        )?;
        c.ok(&format!("v{n}: INTM set for the handler"), core.intm())?;
    }
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for (build, _) in BUILDS {
        for (what, f) in [
            (
                "the INTM critical sections under interrupt injection",
                sections as fn(&str, &mut Checks) -> Result<(), Failed>,
            ),
            ("the live vectors' entry through the boot window", vectors),
        ] {
            let name = format!("p-unit {build}: {what}");
            trials.push(trial::on_die(&name, build, false, move |c| f(build, c)));
        }
    }
    trial::run(trials);
}
