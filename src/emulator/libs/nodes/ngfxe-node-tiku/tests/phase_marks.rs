// SPDX-License-Identifier: MPL-2.0

//! The device phases' stale marks (`ngfxe_node_tiku::marks`) on programs made here. For each mark a device phase can
//! move (the MCU's lines, each DSP's lines, the DSP PLL's lock and rate) a program in which a phase moves that mark
//! alone: the machine with the rule on is the machine with the switch off, where every phase marks both stale, at every
//! point; with that mark's row taken out it is not. The DSPs' holds, the rings' bits and the power move only through an
//! access or the power path, which mark both stale themselves: with their rows out the machine is still the one with
//! the switch off.

#![allow(
    clippy::print_stderr,
    clippy::disallowed_macros,
    reason = "each program prints what its device phases marked"
)]

mod support;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{AgentId, Jump, Node, StepNode, Time};
use ngfxe_emu_state::{Loader, Visitor, save};
use ngfxe_ip_upp::accif::RBTXR;
use ngfxe_ip_upp::ctsi::{IRQ_MCU_TIMER, src_lookup, tdma, tiku};
use ngfxe_ip_upp::pll;
use ngfxe_ip_wd2::brain::{self, Row};
use ngfxe_ip_wd2::sdma::{START, reg};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_tiku::levers::{CTSI_EDGES, DSP_XLAT, GRID_WINDOW, PHASE_MARKS};
use ngfxe_node_tiku::map::{ACCIF, IRAM_BASE};
use ngfxe_node_tiku::wiring::SDMA_RING_REQUEST;
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_pmic_uem::mode;
use ngfxe_products_tiku::products::rh12::RH12_0660;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Where each DSP's entry lies in its block, and the program byte it is there: a branch to its program.
const CODE_IN_BLOCK: usize = 0x100;
const CODE: u32 = 0x0080_0100;
/// Where each DSP's program lies in its internal RAM, as a program byte.
const IN_RAM: u32 = 0x9000;
/// The reset vector's page in the block (`ngfxe_node_tiku::dsp_views::RESET_IN_BLOCK`).
const VECTOR_IN_BLOCK: usize = 0xFF00;
/// The CTSI through the MCU's window.
const CTSI: u32 = 0x0C34_8000;
/// The DSP PLL's control word through the MCU's window.
const DSPPLL: u32 = 0x0C30_5000;

// an absolute data word, and a port, as operands
const ABS23: u32 = 0x31;
const PORT16: u32 = 0x51;

// the ports, as the 2G body's blocks lie on a DSP's I/O view
const RHEA_ICR: u32 = 0x0001;
const FTC: u32 = 0x4072;

/// The data word a program counts its rounds in.
const ROUNDS: u32 = 0x3010;

/// The points the machines are compared at.
const POINTS: [u64; 5] = [5_003, 30_011, 90_001, 200_003, 320_009];

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #v, port(#port)`, `v` a byte.
fn port(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

/// `MOV port(#port), AR1`, then AR1 to data word `word`.
fn read_port(p: &mut Vec<u8>, port: u32, word: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(port));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(word));
}

/// `ADD #1, *(#word)`.
fn count(p: &mut Vec<u8>, word: u32) {
    ins(
        p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(word),
    );
}

/// A loop of `n` + 1 times 16 `NOP`s.
fn work(p: &mut Vec<u8>, n: u32) {
    ins(p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(p, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    for _ in 0..16 {
        ins(p, "0010000E", &[], None);
    }
}

/// `B` to program byte `at`.
fn to(p: &mut Vec<u8>, at: u32) {
    p.extend_from_slice(&[0x6A, (at >> 16) as u8, (at >> 8) as u8, at as u8]);
}

/// The stacks set (`MOV #7000h, SP`, `MOV #7400h, SSP`); the program byte after it.
fn stacks(p: &mut Vec<u8>) -> u32 {
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None);
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None);
    IN_RAM + p.len() as u32
}

/// `IDLE` for good, its CPU domain set first.
fn idle(p: &mut Vec<u8>) {
    let at = IN_RAM + p.len() as u32;
    port(p, RHEA_ICR, 1);
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
    to(p, at);
}

/// A DSP that sets its stacks and idles.
fn idler() -> Vec<u8> {
    let mut p = Vec::new();
    stacks(&mut p);
    idle(&mut p);
    p
}

/// A DSP that reads the timing engine's FTC once (the engine starts) and idles.
fn starts_the_engine() -> Vec<u8> {
    let mut p = Vec::new();
    stacks(&mut p);
    read_port(&mut p, FTC, 0x3000);
    idle(&mut p);
    p
}

/// A DSP that works and counts its rounds for good.
fn worker() -> Vec<u8> {
    let mut p = Vec::new();
    let round = stacks(&mut p);
    work(&mut p, 20);
    count(&mut p, ROUNDS);
    to(&mut p, round);
    p
}

/// The MCU's program: the half-words `writes` stored in order, both DSPs released first (each interface's hold bits
/// cleared, the system-select bits set); then its clock stopped at BRAIN, and on each wake R5 counted and the clock
/// stopped again.
fn mcu(writes: &[(u32, u16)]) -> Vec<u32> {
    let mut pool = Vec::new();
    let mut w = Vec::new();
    let mut lit = |w: &mut Vec<u32>, rd: u32, v: u32| {
        pool.push((w.len(), v));
        w.push(0xE59F_0000 | rd << 12);
    };
    let release = [(0x0C30_5504u32, 0x0400u16), (0x0C34_5504, 0x0400), (CTSI + 2, 0x0401)];
    for &(at, v) in release.iter().chain(writes) {
        lit(&mut w, 0, at);
        lit(&mut w, 1, u32::from(v));
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    lit(&mut w, 0, brain::BASE + Row::Ccr.offset() + 8);
    lit(&mut w, 1, brain::CCR_MCU_STOP);
    w.push(0xE580_1000); // STR r1, [r0]: the clock stops
    w.push(0xE285_5001); // ADD r5, r5, #1: a wake
    w.push(0xEAFF_FFFC); // B to the stop
    for (i, v) in pool {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

/// The node with the MCU's program `code` and the DSPs' `programs`, the C-DSP's then the A-DSP's, each in its internal
/// RAM and entered from its reset vector; `set` then applies the test's own state to its blocks.
fn build(code: &[u32], programs: [&[u8]; 2], set: &dyn Fn(&mut TikuNode)) -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in code.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    let mut n = TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap();
    let f = n.fab_mut();
    let ids = [(f.ids.cdsp, f.ids.cdsp_iram), (f.ids.adsp, f.ids.adsp_iram)];
    for ((block, iram), p) in ids.into_iter().zip(programs) {
        let b = f.stores.bytes_mut(block);
        let (mut enter, mut vector) = (Vec::new(), Vec::new());
        to(&mut enter, IN_RAM);
        to(&mut vector, CODE);
        b[CODE_IN_BLOCK..][..4].copy_from_slice(&enter);
        b[VECTOR_IN_BLOCK..][..4].copy_from_slice(&vector);
        f.stores.bytes_mut(iram)[IN_RAM as usize..][..p.len()].copy_from_slice(p);
    }
    set(&mut n);
    // as a host's change between steps: the window ends with the lines stale
    n.end_quiet(true);
    assert!(n.set_speed(DSP_XLAT, false));
    n
}

/// Runs to step `until` as the machine does: the node's plain batch where it would ask for one, else the general step.
fn run(n: &mut TikuNode, until: u64) {
    let mut out = Vec::new();
    while n.clock().steps < until {
        let mcu = n.agents()[0].gate().is_open();
        let dsp = n.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match (mcu, dsp) {
            (false, Some(a)) => n.run_plain(a, until, &[]),
            (true, None) => n.run_plain(AgentId(0), until, &[]),
            _ => ngfxe_emu_core::Plain::default(),
        };
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            for a in [AgentId(1), AgentId(2)] {
                if n.agents()[usize::from(a.0)].gate().is_open() {
                    let _ = n.run_agent(a, b);
                }
            }
            n.device_phase(b);
        }
        assert_eq!((p.halt, n.take_stop()), (None, None));
        n.take_diags(&mut out);
    }
    assert_eq!(n.clock().steps, until);
}

/// One section of the node.
struct Section<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// Every section's bytes, by name.
fn state(n: &mut TikuNode) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let bytes = save("test", &mut Section(n, i)).unwrap();
            (name, bytes)
        })
        .collect()
}

/// A change the test makes between steps, as a key or a host's raise reaches a model: at the top of step `.0`, by `.1`,
/// then the quiet window ended as the runner ends it.
type Change<'a> = Option<(u64, &'a dyn Fn(&mut TikuNode))>;

/// Runs to point `p`, making `change` on the way.
fn run_to(n: &mut TikuNode, p: u64, change: Change<'_>) {
    if let Some((at, f)) = change
        && n.clock().steps < at
        && at <= p
    {
        run(n, at);
        f(n);
        n.end_quiet(false);
    }
    run(n, p);
}

/// The first point at which `n` is not `want`, and the first section that differs there.
fn first_difference(n: &mut TikuNode, want: &[Vec<(String, Vec<u8>)>], change: Change<'_>) -> Option<(u64, String)> {
    for (&p, want) in POINTS.iter().zip(want) {
        run_to(n, p, change);
        if let Some((w, _)) = want.iter().zip(state(n)).find(|(w, g)| **w != *g) {
            return Some((p, w.0.clone()));
        }
    }
    None
}

/// The program on three machines: the switch off (the reference), the rule on, and the rule without `row`. The rule
/// on is the reference at every point; without the row it is the reference where `needed` is false, and differs from
/// it somewhere where `needed` holds. Returns the rule-on machine.
fn rule(
    name: &str,
    row: &str,
    needed: bool,
    code: &[u32],
    programs: [&[u8]; 2],
    set: &dyn Fn(&mut TikuNode),
) -> TikuNode {
    rule_with(name, row, needed, code, programs, set, None)
}

/// [`rule`], the test making `change` on the way.
fn rule_with(
    name: &str,
    row: &str,
    needed: bool,
    code: &[u32],
    programs: [&[u8]; 2],
    set: &dyn Fn(&mut TikuNode),
    change: Change<'_>,
) -> TikuNode {
    let mut off = build(code, programs, set);
    assert!(off.set_speed(PHASE_MARKS, false));
    let mut want = Vec::new();
    for &p in &POINTS {
        run_to(&mut off, p, change);
        want.push(state(&mut off));
    }
    let mut on = build(code, programs, set);
    assert_eq!(first_difference(&mut on, &want, change), None, "{name}: the rule on");
    let mut out = build(code, programs, set);
    assert!(out.set_speed(&format!("{PHASE_MARKS}.{row}"), false), "{row}");
    let d = first_difference(&mut out, &want, change);
    let [both, mcu, dsps, none] = on.fab().ends.marked;
    eprintln!(
        "{name}: the phases' stale marks with the rule: both {both}, the MCU's lines alone {mcu}, the DSPs alone \
         {dsps}, nothing {none}; without {row}: {d:?}"
    );
    if needed {
        assert!(
            d.is_some(),
            "{name}: the rule without its row {row} leaves the machine as the reference"
        );
    } else {
        assert_eq!(d, None, "{name}: the rule without its row {row}");
    }
    on
}

/// The MCU timer's source, masked on the MCU's side or not, and every DSP's mask of every bank set.
fn timer_to_the_mcu(n: &mut TikuNode) {
    let (g, b) = src_lookup(IRQ_MCU_TIMER).unwrap();
    let c = &mut n.fab_mut().d.ctsi;
    c.ctsi.mask[g as usize] &= !(1 << b);
    c.part.cdsp_mask = [0xFFFF; tiku::BANKS];
    c.part.adsp_mask = [0xFFFF; tiku::BANKS];
}

/// The MCU timer matches at the CTSI's acting tick: its source raised to the MCU alone, the MCU's lines move, both
/// DSPs idle. Without the row the MCU's lines are not looked at again and the controllers never take the raise.
#[test]
fn the_mcu_timer_s_match_moves_the_mcu_s_lines_alone() {
    // a match 30 input edges on (the prescaler each edge)
    let code = mcu(&[(CTSI + 0x114, 0), (CTSI + 0x118, 30)]);
    let n = rule(
        "the MCU timer's match",
        "mcu-lines",
        true,
        &code,
        [&idler(), &idler()],
        &timer_to_the_mcu,
    );
    assert!(n.fab().ends.marked[1] > 0, "a phase marked the MCU's lines alone");
}

/// A change made between device phases, as a key or a host's raise makes one: the test raises the MCU timer's source
/// at a step's top and the runner ends the quiet window. The next phase sees the MCU's lines moved since the MCU's last
/// look, as if it had made the change itself: the rule on is the reference; without the row the raise is never taken.
#[test]
fn a_change_between_phases_is_seen_at_the_next_one() {
    let raise = |n: &mut TikuNode| {
        let (g, b) = src_lookup(IRQ_MCU_TIMER).unwrap();
        n.fab_mut().d.ctsi.raise_at(g, b).unwrap();
    };
    let n = rule_with(
        "a raise between phases",
        "mcu-lines",
        true,
        &mcu(&[]),
        [&idler(), &idler()],
        // the change seen at the next phase: the grid point's own marking is
        // `a_grid_point_s_phase_is_light_where_nothing_is_due`'s
        &|n| {
            timer_to_the_mcu(n);
            assert!(n.set_speed(GRID_WINDOW, false));
        },
        Some((20_000, &raise)),
    );
    assert!(n.fab().ends.marked[1] > 0, "a phase marked the MCU's lines alone");
}

/// The timing engine's compare on FTC `k`'s value 100 each frame (FTC counting to 4999), the engine started by the
/// C-DSP's read of FTC; the MCU's masks all set and each DSP's every bank but what `open` leaves.
fn engine_compare(n: &mut TikuNode, reg: u32, open: &dyn Fn(&mut tiku::TikuCtsi)) {
    let c = &mut n.fab_mut().d.ctsi;
    c.ctsi.mask = [0xFFFF; ngfxe_ip_upp::ctsi::GROUPS];
    c.part.cdsp_mask = [0xFFFF; tiku::BANKS];
    c.part.adsp_mask = [0xFFFF; tiku::BANKS];
    let h = c.ctsi.dsp_half_mut().unwrap();
    h.latch[(tdma::FTCLR >> 1) as usize] = 4999;
    h.latch[(reg >> 1) as usize] = 100;
    open(c);
}

/// The engine's general compare 0 raises `HW_GenFTCInt0` (CTSIIIDR7 bit 0), which routes to the C-DSP alone; the
/// C-DSP's lines move. Without the row the C-DSP is not sampled and its core never sees the line.
#[test]
fn an_engine_compare_moves_the_c_dsp_s_lines_alone() {
    let n = rule(
        "the engine's compare to the C-DSP",
        "cdsp-lines",
        true,
        &mcu(&[]),
        [&starts_the_engine(), &idler()],
        &|n| {
            engine_compare(n, tdma::gpftcitr(0), &|c| c.part.cdsp_mask[6] = !1);
        },
    );
    assert!(n.fab().ends.marked[2] > 0, "a phase marked the DSPs alone");
}

/// The sleep clock arrives at RET (20 input edges on), a registered event: the engine captures its timing and raises
/// `HW_LatchTimingInt` (CTSIIIDR5 bit 10), which routes to both DSPs; the C-DSP's masked, the A-DSP's lines move
/// alone. Without the row the A-DSP is not sampled.
#[test]
fn the_sleep_clock_s_arrival_moves_the_a_dsp_s_lines_alone() {
    let n = rule(
        "the sleep clock's arrival to the A-DSP",
        "adsp-lines",
        true,
        &mcu(&[]),
        [&starts_the_engine(), &idler()],
        &|n| {
            let c = &mut n.fab_mut().d.ctsi;
            c.ctsi.mask = [0xFFFF; ngfxe_ip_upp::ctsi::GROUPS];
            c.part.cdsp_mask = [0xFFFF; tiku::BANKS];
            c.part.adsp_mask = [0xFFFF; tiku::BANKS];
            c.part.adsp_mask[4] = !0x0F00;
            c.ctsi.ret = 20;
        },
    );
    assert!(n.fab().ends.marked[2] > 0, "a phase marked the DSPs alone");
}

/// The MCU writes the DSP PLL's control word (multiplier 4); the PLL locks at the end of its settle, in a device phase,
/// and the DSPs' clock moves to its rate. The C-DSP works and counts its rounds: without the row it runs on the
/// unlocked clock.
#[test]
fn the_dsp_pll_s_lock_moves_the_dsps_clock_alone() {
    let v = 0x2010 | (4 << 7) | pll::PLLCR_CFGBIT;
    assert_eq!(pll::pllcr_mult(v), 4);
    let code = mcu(&[(DSPPLL + pll::REG_PLLCR, v)]);
    let n = rule("the DSP PLL's lock", "pll", true, &code, [&worker(), &idler()], &|_| {});
    assert!(n.fab().ends.marked[2] > 0, "a phase marked the DSPs alone");
}

/// The holds and the rings' bits move at the MCU's writes (the DSPs released), an access, which marks both stale
/// itself: with each of their rows out the machine is still the reference. So with the power's, which moves only on the
/// power path ([`a_power_off_marks_the_dsps_stale_on_its_own_path`]).
#[test]
fn the_holds_the_rings_and_the_power_move_only_through_their_own_paths() {
    for row in ["holds", "rings", "power"] {
        let _ = rule(
            "the DSPs released",
            row,
            false,
            &mcu(&[]),
            [&worker(), &worker()],
            &|_| {},
        );
    }
}

/// The power moves on the power path, which marks the DSPs stale itself: a power-off leaves them stale with the
/// power's row out too, so the next refresh samples them powered off.
#[test]
fn a_power_off_marks_the_dsps_stale_on_its_own_path() {
    for out in [false, true] {
        let mut n = build(&mcu(&[]), [&worker(), &worker()], &|_| {});
        if out {
            assert!(n.set_speed(&format!("{PHASE_MARKS}.power"), false));
        }
        run(&mut n, 30_011);
        n.fab_mut().levers.dsp_stale = false;
        let _ = n.power_off();
        assert!(
            n.fab().levers.dsp_stale,
            "the power's row out {out}: the DSPs stale after the power-off"
        );
    }
}

/// A phone that is off takes no device phase, so its CTSI stands where the last one left it. With the CTSI due at its
/// acting ticks only (`ctsi-edges`) a power-off takes the input edges passed over until then, and a save after it takes
/// none: ten seconds hold matches of the MCU timer, whose raise no phase would take and no save goes with. One step and
/// ten seconds after the power-off every section is the one with a phase at every edge, and stays so where the switch
/// goes off meanwhile.
#[test]
fn a_phone_that_is_off_saves_as_with_a_phase_at_every_edge() {
    const SECONDS_10: u64 = 10 * TIME_BASE.step_hz();
    // a match every 0x10000 input edges, two seconds
    let code = mcu(&[(CTSI + 0x114, 0), (CTSI + 0x118, 30)]);
    let machine = || build(&code, [&worker(), &idler()], &timer_to_the_mcu);
    let mut every = machine();
    assert!(every.set_speed(CTSI_EDGES, false));
    let mut on = machine();
    for n in [&mut every, &mut on] {
        run(n, 60_011);
    }
    let f = on.fab();
    assert!(
        f.d.ctsi.ctsi.next_edge <= f.cx.now,
        "no input edge was passed over by the power-off"
    );
    let same = |every: &mut TikuNode, on: &mut TikuNode, when: &str| {
        for (w, g) in state(every).iter().zip(state(on)) {
            assert!(*w == g, "section {} differs {when}", w.0);
        }
    };
    for n in [&mut every, &mut on] {
        let _ = n.power_off();
        n.jump(1, Jump::Off);
    }
    same(&mut every, &mut on, "a step after the power-off");
    for n in [&mut every, &mut on] {
        n.jump(SECONDS_10, Jump::Off);
    }
    same(&mut every, &mut on, "ten seconds after the power-off");
    assert!(on.set_speed(CTSI_EDGES, false));
    same(&mut every, &mut on, "with the switch turned off meanwhile");
}

/// A loaded machine is on or off as the saved one was, whichever the machine was that takes it: a phone saved while it
/// is off stays off until something switches it on, and runs no step more.
#[test]
fn a_load_brings_back_whether_the_phone_is_on() {
    let code = mcu(&[(CTSI + 0x114, 0), (CTSI + 0x118, 30)]);
    let machine = || {
        let mut n = build(&code, [&worker(), &idler()], &timer_to_the_mcu);
        n.fab_mut().d.uem.power_mode = mode::PWR_ON;
        run(&mut n, 60_011);
        n
    };
    let (mut on, mut off) = (machine(), machine());
    off.fab_mut().d.uem.power_mode = mode::PWR_OFF;
    let _ = off.power_off();
    off.jump(TIME_BASE.step_hz(), Jump::Off);
    // the runner's look at the power chip after each stretch off; the DSPs' gates close with it
    assert_eq!(off.off_tick(), None);
    let (was_on, was_off) = (state(&mut on), state(&mut off));
    for (saved, powered) in [(&was_off, false), (&was_on, true), (&was_off, false)] {
        for n in [&mut on, &mut off] {
            for (i, (name, bytes)) in saved.iter().enumerate() {
                let mut l = Loader::new("test", bytes);
                n.visit_section(i, &mut l);
                assert!(l.into_error().is_none(), "{name}");
            }
            n.loaded();
            assert_eq!(
                n.powered(),
                powered,
                "loaded from a phone that was {}",
                if powered { "on" } else { "off" }
            );
            assert!(state(n) == *saved, "the loaded machine saves other bytes");
        }
    }
}

/// Runs to step `until` with the runner's grid points: at the top of every multiple of `every` the quiet window ended
/// without stale lines, as the network's host pump ends it; at grid point `at`, `change` made first.
fn run_grid(n: &mut TikuNode, until: u64, every: u64, change: Change<'_>) {
    while n.clock().steps < until {
        let s = n.clock().steps;
        let next = ((s / every + 1) * every).min(until);
        run(n, next);
        if next.is_multiple_of(every) {
            if let Some((at, f)) = change
                && at == next
            {
                f(n);
            }
            n.end_quiet(false);
        }
    }
}

/// The runner's grid points (`grid-window`): every 4,096 steps the runner ends the quiet window without stale lines, as
/// the network's host pump does, and at one of them the test raises the MCU timer's source as a key would raise one.
/// With the switch on the phase after a grid point is light where nothing is due (the window weighed again, the raise
/// marked as a phase marks it); the machine is the one with the switch off at every point, while the C-DSP works and the
/// MCU timer matches.
#[test]
fn a_grid_point_s_phase_is_light_where_nothing_is_due() {
    let code = mcu(&[(CTSI + 0x114, 0), (CTSI + 0x118, 30)]);
    let raise = |n: &mut TikuNode| {
        let (g, b) = src_lookup(IRQ_MCU_TIMER).unwrap();
        n.fab_mut().d.ctsi.raise_at(g, b).unwrap();
    };
    let change: Change<'_> = Some((5 * 4096, &raise));
    let mut off = build(&code, [&worker(), &idler()], &timer_to_the_mcu);
    assert!(off.set_speed(GRID_WINDOW, false));
    let mut on = build(&code, [&worker(), &idler()], &timer_to_the_mcu);
    for &p in &POINTS {
        run_grid(&mut off, p, 4096, change);
        run_grid(&mut on, p, 4096, change);
        for (w, g) in state(&mut off).iter().zip(state(&mut on)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    let (a, b) = (on.fab().ends.grids, off.fab().ends.grids);
    eprintln!(
        "the grid points: with the switch {} light phases, {} full; without, {} light",
        a[0], a[1], b[0]
    );
    assert!(
        a[0] > 0 && b[0] == 0,
        "the switch takes the grid points: {a:?} against {b:?}"
    );
}

/// The infrared's transmitter powered, on and asking for words (armed, as by a word the MCU wrote into its ring), with
/// the MCU timer to the MCU.
fn ir_asks(n: &mut TikuNode) {
    timer_to_the_mcu(n);
    let a = &mut n.fab_mut().d.accif;
    a.ir_power(true);
    a.ir.tx_armed = true;
    assert!(a.ir_tx_dreq(), "the transmitter asks");
}

/// The sending ring's SDMA channel started: channel 0 moves 64 half-words from the on-chip RAM into the ring as it
/// asks.
fn ir_channel_starts(n: &mut TikuNode) {
    let f = n.fab_mut();
    f.d.brain.out[Row::Drsr as usize] = SDMA_RING_REQUEST;
    for (r, v) in [
        (reg::SRCP, IRAM_BASE + 0x1000),
        (reg::SRCI, 2),
        (reg::SRCS, 16),
        (reg::DSTP, ACCIF + RBTXR),
        (reg::COUNT, 63),
        (reg::COMMAND, START),
    ] {
        f.d.sdma.set_word(0, r, v);
    }
}

/// The ring's channel and the transmitter's words: the channel's count and command, the ring's words and bytes.
fn ir_of(n: &TikuNode) -> (u32, u32, u32, u32) {
    let d = &n.fab().d;
    (
        d.sdma.word(0, reg::COUNT),
        d.sdma.word(0, reg::COMMAND),
        d.accif.ir.tx_words,
        d.accif.ir.tx_n,
    )
}

/// The runner's grid points with the infrared's transmitter asking for words. With no ring channel running no
/// half-word would move, so a grid point's phase is light all the same. Where the ring's channel starts at a grid point
/// (as an access that marks nothing would leave it), a half-word would move at the next phase: that phase is full, and
/// the words move at the steps they move with the switch off. The ring's channel and words are those of the switch-off
/// machine at every grid point, the whole machine at the test's points.
#[test]
fn an_infrared_request_keeps_a_grid_point_s_phase_full_only_where_a_word_would_move() {
    let code = mcu(&[(CTSI + 0x114, 0), (CTSI + 0x118, 30)]);
    let starts: Change<'_> = Some((5 * 4096, &ir_channel_starts));
    for change in [None, starts] {
        let channel = change.is_some();
        let mut off = build(&code, [&worker(), &idler()], &ir_asks);
        assert!(off.set_speed(GRID_WINDOW, false));
        let mut on = build(&code, [&worker(), &idler()], &ir_asks);
        let start = ir_of(&on);
        let end = POINTS[POINTS.len() - 1];
        let mut at = 0;
        while at < end {
            let next = (at / 4096 + 1) * 4096;
            let p = POINTS
                .iter()
                .copied()
                .find(|&p| p > at && p < next)
                .unwrap_or(next)
                .min(end);
            run_grid(&mut off, p, 4096, change);
            run_grid(&mut on, p, 4096, change);
            assert_eq!(
                ir_of(&on),
                ir_of(&off),
                "the ring at step {p} (the channel started: {channel})"
            );
            if POINTS.contains(&p) {
                for (w, g) in state(&mut off).iter().zip(state(&mut on)) {
                    assert!(
                        *w == g,
                        "section {} differs at step {p} (the channel started: {channel})",
                        w.0
                    );
                }
            }
            at = p;
        }
        let (a, b) = (on.fab().ends.grids, off.fab().ends.grids);
        let ring = ir_of(&on);
        eprintln!(
            "the channel started: {channel}; light phases {} with the switch, {} without; the channel's count and \
             command {:?}",
            a[0],
            b[0],
            (ring.0, ring.1)
        );
        assert!(
            a[0] > 0 && b[0] == 0,
            "the switch takes the grid points: {a:?} against {b:?}"
        );
        assert_eq!(ring != start, channel, "words moved only through the channel");
    }
}

/// A row the rule has not is refused; the switch's rows are its marks.
#[test]
fn the_rows_are_the_marks() {
    let mut n = build(&mcu(&[]), [&idler(), &idler()], &|_| {});
    assert!(!n.set_speed(&format!("{PHASE_MARKS}.no-such-row"), false));
    for (row, _) in ngfxe_node_tiku::marks::ROWS {
        assert!(n.set_speed(&format!("{PHASE_MARKS}.{row}"), false), "{row}");
    }
}
