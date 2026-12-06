// SPDX-License-Identifier: MPL-2.0

//! The DSP's timing: its clock from DSPPLL, its accesses' wait states, the instruction cache, the rings' gate.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// Agent 1's stall (`ngfxe_subsys_lead3::agent::STALL`): the UPP node's gate reason 0.
const STALL: GateReasons = GateReasons(1 << 8);

/// The core's clock as `(num, den)` master ticks a cycle, and the node table's record of it, which must agree.
fn dsp_ticks(n: &UppNode) -> (u64, u64) {
    let c = n.lle().unwrap().agent.core().clock();
    assert_eq!(n.agents()[1].domain.ratio(), (c.num, c.den), "the node table's record");
    (c.num, c.den)
}

/// The MCU's PLLCR write of `(mult, 0)` to DSPPLL, then the device phases of one step each: the clock right after the
/// write (the settle running) and after the settle ran out.
fn program_dsppll(n: &mut UppNode, mult: u8) -> ((u64, u64), (u64, u64)) {
    n.fab_mut().write(
        By::Cpu(MCU_PC),
        2,
        0x0600_8000,
        u32::from(ngfxe_ip_upp::pll::pllcr_encode(mult, 0, true)),
    );
    let t = Time(now(n).0 + TPS);
    n.device_phase(t);
    let settling = dsp_ticks(n);
    // the settle runs out in a device phase at or after its deadline
    for _ in 0..200 {
        let t = Time(now(n).0 + TPS);
        n.device_phase(t);
    }
    (settling, dsp_ticks(n))
}

/// The DSP's clock follows DSPPLL: after a PLLCR write relocks (13 MHz × 10, then × 15), the core and the node table
/// run at the new rate. Before the first lock and while the PLL settles, LLE mode's timing (`DspTiming::UPP8M`) runs
/// the 13 MHz reference (180 master ticks a cycle); untimed (`DspTiming::NONE`), the core's default 130 MHz before the
/// first lock and the last rate while settling.
#[test]
fn the_dsp_clock_follows_dsppll() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    assert_eq!(dsp_ticks(&n), (180, 1), "the reference before any lock");
    assert_eq!(program_dsppll(&mut n, 10), ((180, 1), (18, 1)));
    assert_eq!(
        program_dsppll(&mut n, 15),
        ((180, 1), (12, 1)),
        "the reference again while it settles"
    );
    assert_eq!(
        n.lle().unwrap().rate_changes,
        4,
        "to the reference at the build, 18, the reference, 12"
    );
    let mut d = node(&bf, &lle_options(), false);
    d.set_dsp_timing(DspTiming::NONE);
    assert_eq!(dsp_ticks(&d), (18, 1), "untimed: the core's default before any lock");
    assert_eq!(program_dsppll(&mut d, 10), ((18, 1), (18, 1)));
    assert_eq!(
        program_dsppll(&mut d, 15),
        ((18, 1), (12, 1)),
        "the last rated rate while it settles"
    );
}

/// Under LLE mode's timing (`DspTiming::UPP8M`) the program runs the same instructions and post as untimed, its cycles
/// longer by exactly the waits: 270 master ticks per 16 bits of NOR fetch and 45 per API RAM write, in whole cycles of
/// the 13 MHz reference.
#[test]
fn the_dsps_accesses_wait_as_its_timing_says() {
    let bf = facts(BOARD);
    let run = |timing: DspTiming| {
        let mut n = node(&bf, &lle_options(), true);
        n.set_dsp_timing(timing);
        start(&mut n);
        assert_eq!(steps(&mut n, 2_000), RunExit::Gated);
        let l = n.lle().unwrap();
        assert!(l.first_idle.is_some());
        (
            l.agent.core().instret(),
            l.agent.core().cycles(),
            l.agent.local().0,
            n.mdi_tap_counts().unwrap().0,
        )
    };
    let (i0, c0, idle0, posts0) = run(DspTiming::NONE);
    let (i1, c1, idle1, posts1) = run(DspTiming::UPP8M);
    assert_eq!((i1, posts1), (i0, posts0), "the same instructions, the same post");
    // the waits, bundle by bundle: the fetch's 16-bit words at 270 ticks, an API RAM write at 45, in 180-tick cycles
    let (p, after_idle) = program(true);
    let t = DspTiming::UPP8M;
    let (mut at, mut waits) = (0usize, 0u64);
    while CODE + (at as u32) < after_idle {
        let insn = ngfxe_isa_c55x::decode(&p[at..]);
        let len = u64::from(insn.len);
        let writes = u64::from(p[at] == 0xFB); // MOV #k16, *(#k23): the API RAM's
        waits += (len.div_ceil(2) * u64::from(t.nor) + writes * u64::from(t.shared)).div_ceil(180);
        at += insn.len as usize;
    }
    assert_eq!(c1 - c0, waits, "the waits, whole cycles of the reference");
    assert!(idle1 > idle0, "the IDLE later: master tick {idle1} against {idle0}");
}

/// The instruction cache over the flash window: a program runs the firmware's enable sequence (`BSET CAEN`, 3 to port
/// `0x0801`, `BSET CACLR`) and a 16-byte body three times. Under `DspTiming::UPP8M` a fill costs one burst (the first
/// word 270 master ticks, each further 45), so each block is filled once and hit after; under
/// `DspTiming::UPP8M_UNCACHED` nothing is cached. The same instructions either way.
#[test]
fn the_instruction_cache_serves_the_flash_window_as_the_timing_says() {
    let bf = facts(BOARD);
    let run = |timing: DspTiming| {
        let mut n = node(&bf, &lle_options(), false);
        let mut p = Vec::new();
        // MOV #1, port(#1): RHEA_ICR's CPU domain, for the IDLE
        ins(
            &mut p,
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', PORT16), (b'K', 1)],
            Some(1),
        );
        ins(&mut p, "0100011E kkkk0111", &[(b'k', 14)], None); // BSET CAEN
        ins(
            &mut p,
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', PORT16), (b'K', 3)],
            Some(0x0801),
        );
        ins(&mut p, "0100011E kkkk0111", &[(b'k', 13)], None); // BSET CACLR
        ins(&mut p, "0001011E kkkkkkkk kkkk1001", &[(b'k', 2)], None); // MOV #2, BRC0
        ins(&mut p, "0000111E llllllll llllllll", &[(b'l', 15)], None); // RPTB over 16 NOPs
        for _ in 0..16 {
            ins(&mut p, "0010000E", &[], None);
        }
        ins(&mut p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
        ins(&mut p, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
        // the program laid in the die (the node's, before the DSP runs), its first bundle the vector's target
        let nor = n.fab().ids().nor;
        n.fab_mut().stores_mut().bytes_mut(nor)[CODE_DIE..CODE_DIE + p.len()].copy_from_slice(&p);
        n.set_dsp_timing(timing);
        start(&mut n);
        assert_eq!(steps(&mut n, 4_000), RunExit::Gated);
        let c = n.lle().unwrap().agent.core();
        assert!(n.lle().unwrap().first_idle.is_some(), "{timing:?}: the IDLE");
        (c.instret(), c.cycles(), c.icache().clone())
    };
    let (i0, c0, k0) = run(DspTiming::UPP8M_UNCACHED);
    let (i1, c1, k1) = run(DspTiming::UPP8M);
    assert_eq!(i1, i0, "the same instructions");
    assert_eq!(k0.hits + k0.misses, 0, "the uncached timing caches nothing");
    // the body's 16 bytes and the code beside them, a few blocks: each missed once, filled whole, then hit
    assert!(k1.misses > 0 && k1.misses <= 6, "{k1:?}");
    assert_eq!(
        k1.filled,
        4 * k1.misses,
        "a whole block a miss (the burst configuration's 3)"
    );
    assert!(k1.hits > 3 * k1.misses, "{k1:?}");
    let t = DspTiming::UPP8M;
    assert_eq!(
        k1.fill_ticks,
        k1.misses * (u64::from(t.nor) + 7 * u64::from(t.nor_burst)),
        "a block's burst: the first word's random access, seven further at the burst's"
    );
    assert!(c1 < c0, "cached {c1} cycles against {c0}");
}

/// The DSP's timing is a build fact of `lead3.space` (v2): a section saved under LLE mode's timing is refused untimed.
#[test]
fn the_dsps_timing_is_a_build_fact_of_its_sections() {
    let bf = facts(BOARD);
    let mut a = node(&bf, &lle_options(), false);
    let mut b = node(&bf, &lle_options(), false);
    b.set_dsp_timing(DspTiming::NONE);
    let bytes = save_section(&mut a, "lead3.space");
    let e = load_section(&mut b, "lead3.space", &bytes).unwrap_err();
    assert!(format!("{e:?}").contains("Mismatch"), "{e:?}");
    b.set_dsp_timing(DspTiming::UPP8M);
    load_section(&mut b, "lead3.space", &bytes).unwrap();
}

/// The first bundle of [`program`]'s post: past `MOV #1, port(#1)`.
fn post_pc() -> u32 {
    let mut p = Vec::new();
    ins(
        &mut p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', 1)],
        Some(1),
    );
    CODE + p.len() as u32
}

/// The rings' gate, reading (b) (`RingsGate::Access`): released while SSSR bit 0 is clear, the DSP stalls at its first
/// API RAM access (its post's first write), writing nothing. The MCU's "rings ready" (`CTSISSSR ← 1`) lets the access
/// through at the next sampling, and the DSP posts and idles: the same instructions and post as with the rings ready
/// before the release, later by the stall.
#[test]
fn the_rings_gate_stalls_the_dsps_api_ram_accesses_until_the_rings_are_ready() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), true);
    n.set_rings_gate(RingsGate::Access);
    n.set_dsp_timing(DspTiming::NONE);
    release(&mut n);
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let l = n.lle().unwrap();
    assert_eq!(l.agent.gate(), STALL, "stalled, not idle");
    assert_eq!(l.first_idle, None);
    let (step, pc) = l.first_stall.unwrap();
    assert_eq!(pc, post_pc(), "at the post's first write");
    assert_eq!(l.agent.core().instret(), 1, "MOV #1, port(#1) only");
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 0], "nothing posted");
    let d = n.fab().dsp_fabric().unwrap();
    assert!(d.n_stalled >= 1);
    let api = |n: &UppNode, word: u32| {
        let f = n.fab();
        let b = f.stores().bytes(f.ids().mdi);
        let o = 2 * (word - 0x6000) as usize;
        u16::from_be_bytes([b[o], b[o + 1]])
    };
    assert_eq!(api(&n, D2M_RING), 0, "no write while held");
    // the MCU's side meanwhile: a word of the ring (hw_mdi_reset's wipe is the MCU's to make; here a mark)
    n.fab_mut().write(By::Cpu(MCU_PC), 2, 0x0500_01F4, 0x5A5A);
    assert_eq!(api(&n, D2M_RING), 0x5A5A);
    let stalled_at = n.lle().unwrap().agent.local();
    let cycles = n.lle().unwrap().agent.core().cycles();
    // the rings ready: through at that sampling
    let _ = steps(&mut n, 1_000);
    rings_ready(&mut n);
    let through = now(&n);
    let l = n.lle().unwrap();
    assert!(n.agents()[1].gate().is_open(), "{:?}", l.agent.gate());
    // the node's step count stands still here (the MCU never steps): the first stall and its end at the same count
    assert_eq!(l.stall_through, Some(n.fab().ctx().steps));
    assert_eq!(l.stall_through, Some(step));
    let waited = l.agent.core().cycles() - cycles;
    assert_eq!(
        waited,
        (through.0 - stalled_at.0).div_ceil(18),
        "the stall's cycles, at 130 MHz"
    );
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let l = n.lle().unwrap();
    assert!(l.agent.gate().holds(GateReasons::IDLE), "{:?}", l.agent.gate());
    assert_eq!(l.agent.stats().stalls, 1);
    assert_eq!(api(&n, D2M_RING), RECORD[0], "the post, over the MCU's word");
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 1], "the post taken");
    assert_eq!(n.fab().devs().lle().unwrap().irq.n_d2m, 1, "0x405 raised for it");
    // against the rings ready before the release
    let mut m = node(&bf, &lle_options(), true);
    m.set_dsp_timing(DspTiming::NONE);
    start(&mut m);
    assert_eq!(steps(&mut m, 400), RunExit::Gated);
    let (a, b) = (n.lle().unwrap(), m.lle().unwrap());
    assert_eq!(
        a.agent.core().instret(),
        b.agent.core().instret(),
        "the same instructions"
    );
    assert_eq!(b.first_stall, None);
    assert_eq!(
        a.agent.core().cycles() - b.agent.core().cycles(),
        waited,
        "later by the stall"
    );
}

/// Reading (a) (`RingsGate::Run`, LLE mode's default) holds the whole DSP until the rings are ready (SSSR bit 0), even
/// after the MCU's start; with the gate off (`RingsGate::Off`) the DSP posts at once.
#[test]
fn reading_a_holds_the_whole_dsp_and_the_gate_off_holds_nothing() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), true);
    assert_eq!(n.rings_gate(), Some(RingsGate::Run), "LLE mode's default");
    release(&mut n);
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let l = n.lle().unwrap();
    assert_eq!(l.agent.gate(), GateReasons::HOLD, "held by the rings' gate");
    assert_eq!((l.agent.core().instret(), l.agent.stats().releases), (0, 0));
    rings_ready(&mut n);
    assert!(n.agents()[1].gate().is_open());
    assert_eq!(n.agents()[1].local, now(&n), "from the node's time");
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let l = n.lle().unwrap();
    assert!(l.agent.gate().holds(GateReasons::IDLE));
    assert_eq!((l.agent.stats().releases, l.agent.stats().stalls), (1, 0));
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 1]);
    // the gate off
    let mut o = node(&bf, &lle_options(), true);
    o.set_rings_gate(RingsGate::Off);
    release(&mut o);
    assert_eq!(steps(&mut o, 400), RunExit::Gated);
    let l = o.lle().unwrap();
    assert!(l.agent.gate().holds(GateReasons::IDLE));
    assert_eq!((l.first_stall, l.agent.stats().stalls), (None, 0));
    assert_eq!(o.mdi_tap_counts().unwrap().0, [0, 1], "posted, the bit clear");
    assert_eq!(o.fab().dsp_fabric().unwrap().n_stalled, 0);
}

/// The rings' gate is a build fact of `lead3.space` (v3): a section saved under reading (a) is refused under (b). The
/// sections carry a stalled agent: a twin loaded mid-stall ends in the same sections.
#[test]
fn the_rings_gate_is_a_build_fact_and_the_sections_carry_a_stall() {
    let bf = facts(BOARD);
    let mut a = node(&bf, &lle_options(), true);
    let mut b = node(&bf, &lle_options(), true);
    b.set_rings_gate(RingsGate::Access);
    let bytes = save_section(&mut a, "lead3.space");
    let e = load_section(&mut b, "lead3.space", &bytes).unwrap_err();
    assert!(format!("{e:?}").contains("Mismatch"), "{e:?}");
    b.set_rings_gate(RingsGate::Run);
    load_section(&mut b, "lead3.space", &bytes).unwrap();
    // mid-stall, under reading (b)
    a.set_rings_gate(RingsGate::Access);
    release(&mut a);
    let _ = steps(&mut a, 100);
    assert_eq!(a.lle().unwrap().agent.gate(), STALL);
    let mut c = node(&bf, &lle_options(), true);
    c.set_rings_gate(RingsGate::Access);
    carry(&mut a, &mut c);
    assert_eq!(c.agents()[1].gate(), a.agents()[1].gate());
    assert!(c.lle().unwrap().agent.core().stalled());
    for x in [&mut a, &mut c] {
        let _ = steps(x, 50);
        rings_ready(x);
        assert_eq!(steps(x, 400), RunExit::Gated);
    }
    assert_eq!(sections_of(&mut a), sections_of(&mut c));
    assert_eq!(c.mdi_tap_counts().unwrap().0, [0, 1]);
}
