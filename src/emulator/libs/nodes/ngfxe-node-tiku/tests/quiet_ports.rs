// SPDX-License-Identifier: MPL-2.0

//! Quiet ports (`ngfxe_node_tiku::quiet`) on programs made here: the MCU releases both DSPs and stops its clock, and the
//! DSPs read and write the registers of every row of the rule between their work, while the test puts the MFI's receive
//! blocks into its FIFO and raises a CTSI source, as device phases would. Every section's bytes are the same at each of
//! several points with the rule on and off, interpreted and translated; the accesses that move a line are events, the
//! others not; and a translated chain goes on through a quiet access.

mod support;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{AgentId, Node, Plain, StepNode, Time};
use ngfxe_emu_state::{Visitor, save};
use ngfxe_ip_upp::mfi::BLOCK_SAMPLES;
use ngfxe_ip_wd2::brain::{self, Row};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_tiku::levers::{CTSI_EDGES, DSP_XLAT, DSPS_APART, MCU_LEAD_DSPS, QUIET_PORTS};
use ngfxe_node_tiku::run_ends::End;
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_products_tiku::products::rh12::RH12_0660;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Where each DSP's entry lies in its block, and the program byte it is there: a branch to its program.
const CODE_IN_BLOCK: usize = 0x100;
const CODE: u32 = 0x0080_0100;
/// Where each DSP's program lies in its internal RAM, as a program byte: its fetches cost nothing, so blocks are made
/// of it.
const IN_RAM: u32 = 0x9000;
/// The reset vector's page in the block (`ngfxe_node_tiku::dsp_views::RESET_IN_BLOCK`).
const VECTOR_IN_BLOCK: usize = 0xFF00;
/// The CTSI through the MCU's window.
const CTSI: u32 = 0x0C34_8000;

// an absolute data word, and a port, as operands
const ABS23: u32 = 0x31;
const PORT16: u32 = 0x51;

// the ports, as the 2G body's blocks lie on a DSP's I/O view
const RHEA_ICR: u32 = 0x0001;
const DSPIMSR7: u32 = 0x4035;
const DSPIMCR7: u32 = 0x4036;
const FTC: u32 = 0x4072;
const IIDR6: u32 = 0x4083;
const IIDR9: u32 = 0x4094;
const ADSPOSTCR1: u32 = 0x40A1;
const ADSPIMSR5: u32 = 0x40BA;
const CODERCR: u32 = 0x4180;
const UIFCTDB: u32 = 0x421B;
const UIFCRDB: u32 = 0x421C;
const UIFCSTR: u32 = 0x421F;
const SCUAR: u32 = 0x4381;
const SCULDR: u32 = 0x4382;
const MFIRCSR: u32 = 0x4485;
const MFITXSR: u32 = 0x4488;
const MFIRXSR: u32 = 0x448A;
const MFITXPTR: u32 = 0x4494;

/// The data word a program counts its rounds in.
const ROUNDS: u32 = 0x3010;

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

/// `B` to the program's start.
fn again(p: &mut Vec<u8>) {
    to(p, IN_RAM);
}

/// `B` to program byte `at`.
fn to(p: &mut Vec<u8>, at: u32) {
    p.extend_from_slice(&[0x6A, (at >> 16) as u8, (at >> 8) as u8, at as u8]);
}

/// The stacks set (`MOV #7000h, SP`, `MOV #7400h, SSP`), as a translated block needs them; the program byte after it.
fn stacks(p: &mut Vec<u8>) -> u32 {
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None);
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None);
    IN_RAM + p.len() as u32
}

/// `IDLE`, its CPU domain set first.
fn idle(p: &mut Vec<u8>) {
    port(p, RHEA_ICR, 1);
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
}

/// The MCU releases both DSPs (each interface's hold bits cleared, the system-select bits set) and stops its clock at
/// BRAIN for good.
fn mcu() -> Vec<u32> {
    let mut pool = Vec::new();
    let mut w = Vec::new();
    let mut lit = |w: &mut Vec<u32>, rd: u32, v: u32| {
        pool.push((w.len(), v));
        w.push(0xE59F_0000 | rd << 12);
    };
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (0x0C34_5504, 0x0400), (CTSI + 2, 0x0401)] {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    lit(&mut w, 0, brain::BASE + Row::Ccr.offset() + 8);
    lit(&mut w, 1, brain::CCR_MCU_STOP);
    w.push(0xE580_1000); // STR r1, [r0]: the clock stops
    w.push(0xEAFF_FFFD); // B to the stop
    for (i, v) in pool {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

/// The node with `programs`, the C-DSP's then the A-DSP's, each in its internal RAM and entered from its reset vector.
fn build(programs: [&[u8]; 2]) -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in mcu().iter().enumerate() {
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
    n
}

/// What the test does at the top of step `s`, a multiple of `every`, as a device phase would: a receive block into the
/// MFI's FIFO, its request raised; and at step 0 a CTSI source of bank 7 that the C-DSP's masks hold (vector 10's
/// route). As a host's change between steps, it ends the quiet window with the lines stale, so the step's end looks.
fn at_step(n: &mut TikuNode, s: u64, every: u64) {
    let f = n.fab_mut();
    let k = (s / every) as i16;
    f.d.mfi.rx.push(&[(k, -k); BLOCK_SAMPLES]);
    if s == 0 {
        let _ = f.d.ctsi.raise_at(6, 0);
    }
    n.end_quiet(true);
}

/// Runs to step `until` as the machine does, batches where it would ask for one, the node's printed lines taken after
/// each into `lines`, the test's own work ([`at_step`]) at the top of each multiple of `every`.
fn run(n: &mut TikuNode, until: u64, every: u64, lines: &mut Vec<String>) {
    let mut out = Vec::new();
    while n.clock().steps < until {
        let s = n.clock().steps;
        if s.is_multiple_of(every) {
            at_step(n, s, every);
        }
        let next = ((s / every + 1) * every).min(until);
        let mcu = n.agents()[0].gate().is_open();
        let dsp = n.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match (mcu, dsp) {
            (false, Some(a)) => n.run_plain(a, next, &[]),
            (true, None) => n.run_plain(AgentId(0), next, &[]),
            _ => Plain::default(),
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
        lines.extend(out.drain(..).map(|d| format!("{d:?}")));
    }
    assert_eq!((n.clock().steps, n.clock().now.0), (until, until * TPS));
}

struct Section<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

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

/// Data word `w` of DSP `k`'s internal RAM.
fn word(n: &TikuNode, k: usize, w: u32) -> u16 {
    let f = n.fab();
    let ram = f.stores.bytes([f.ids.cdsp_iram, f.ids.adsp_iram][k]);
    u16::from_be_bytes([ram[2 * w as usize], ram[2 * w as usize + 1]])
}

const POINTS: [u64; 4] = [2_001, 10_007, 33_331, 80_003];

/// `programs` with the rule off, then on (interpreted, and translated from each address's first meeting): the same at
/// every point. The three nodes, in that order.
fn same(programs: [&[u8]; 2], every: u64) -> [TikuNode; 3] {
    let mut off = build(programs);
    assert!(off.set_speed(QUIET_PORTS, false));
    assert!(off.set_speed(DSP_XLAT, false));
    let mut on = build(programs);
    assert!(on.set_speed(DSP_XLAT, false));
    let mut fast = build(programs);
    for k in 0..2 {
        assert!(fast.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
    }
    let mut lines = [Vec::new(), Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut off, p, every, &mut lines[0]);
        let want = state(&mut off);
        for (n, (who, l)) in [&mut on, &mut fast]
            .into_iter()
            .zip([("interpreted", 1), ("translated", 2)])
        {
            run(n, p, every, &mut lines[l]);
            assert_eq!(lines[0], lines[l], "the lines by step {p}, {who}");
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, {who}", w.0);
            }
        }
    }
    let quiet = |n: &TikuNode| n.fab().ends.quiet.iter().flatten().sum::<u64>();
    assert_eq!(quiet(&off), 0, "the rule off");
    assert!(quiet(&on) > 0 && quiet(&fast) > 0, "the rule on");
    [off, on, fast]
}

/// The C-DSP's program: its stacks, then rounds of its work and every row's registers, each round counted.
fn c_dsp() -> Vec<u8> {
    let mut c = Vec::new();
    let round = stacks(&mut c);
    work(&mut c, 30);
    for _ in 0..8 {
        read_port(&mut c, MFIRXSR, 0x3000);
    }
    read_port(&mut c, RHEA_ICR, 0x3001);
    port(&mut c, RHEA_ICR, 0);
    read_port(&mut c, FTC, 0x3002);
    read_port(&mut c, IIDR6, 0x3003);
    read_port(&mut c, CODERCR, 0x3004);
    read_port(&mut c, SCUAR, 0x3005);
    port(&mut c, SCULDR, 0x34);
    read_port(&mut c, MFIRCSR, 0x3006);
    port(&mut c, MFITXPTR, 0);
    port(&mut c, MFITXSR, 0x55);
    // bank 7's source: unmasked, its line up (an event); masked, its line down (an event); masked again (quiet)
    port(&mut c, DSPIMCR7, 1);
    port(&mut c, DSPIMSR7, 1);
    port(&mut c, DSPIMSR7, 1);
    // an acknowledge, never quiet
    port(&mut c, IIDR9, 0);
    count(&mut c, ROUNDS);
    to(&mut c, round);
    c
}

/// The A-DSP's program: its stacks, then rounds of its work, the codec interface's words and status, its bridge, its OS
/// timer's store and a mask.
fn a_dsp() -> Vec<u8> {
    let mut a = Vec::new();
    let round = stacks(&mut a);
    work(&mut a, 40);
    read_port(&mut a, UIFCSTR, 0x3000);
    read_port(&mut a, UIFCTDB, 0x3001);
    port(&mut a, UIFCRDB, 0x12);
    port(&mut a, UIFCRDB, 0x34);
    read_port(&mut a, RHEA_ICR, 0x3002);
    read_port(&mut a, ADSPOSTCR1, 0x3003);
    port(&mut a, ADSPIMSR5, 0);
    count(&mut a, ROUNDS);
    to(&mut a, round);
    a
}

/// Both DSPs at every row's registers side by side: the same with the rule on and off, interpreted and translated.
#[test]
fn quiet_accesses_leave_the_machine_as_events_do() {
    let [_, _, n] = same([&c_dsp(), &a_dsp()], 5_000);
    assert!(
        word(&n, 0, ROUNDS) > 100 && word(&n, 1, ROUNDS) > 100,
        "both went round"
    );
}

/// Each row of the rule off in turn (its switch `quiet-ports.ROW`), the others on: the same as with the rule off, and
/// that row's accesses events again. The DSPs by turns (`dsps-apart` and `mcu-lead.dsps` off), so that the census
/// counts each access once: a window's C-DSP set back runs some of its accesses again.
#[test]
fn each_row_off_in_turn_leaves_the_machine_as_the_rule_off() {
    let programs = [c_dsp(), a_dsp()];
    let by_turns = || {
        let mut n = build([&programs[0], &programs[1]]);
        assert!(n.set_speed(DSPS_APART, false) && n.set_speed(MCU_LEAD_DSPS, false));
        n
    };
    let mut off = by_turns();
    assert!(off.set_speed(QUIET_PORTS, false));
    let mut want = Vec::new();
    let mut said = Vec::new();
    for &p in &POINTS {
        run(&mut off, p, 5_000, &mut said);
        want.push(state(&mut off));
    }
    let all: u64 = {
        let mut on = by_turns();
        run(&mut on, *POINTS.last().unwrap(), 5_000, &mut Vec::new());
        on.fab().ends.quiet.iter().flatten().sum()
    };
    for (name, _) in ngfxe_node_tiku::quiet::ROWS {
        let mut n = by_turns();
        assert!(n.set_speed(&format!("{QUIET_PORTS}.{name}"), false), "{name}");
        let mut lines = Vec::new();
        for (&p, w) in POINTS.iter().zip(&want) {
            run(&mut n, p, 5_000, &mut lines);
            for (w, g) in w.iter().zip(state(&mut n)) {
                assert!(*w == g, "{name} off: section {} differs at step {p}", w.0);
            }
        }
        assert_eq!(lines, said, "{name} off: the lines");
        let quiet: u64 = n.fab().ends.quiet.iter().flatten().sum();
        assert!(quiet < all, "{name} off: {quiet} quiet accesses, {all} with every row");
    }
    assert!(
        !off.set_speed(&format!("{QUIET_PORTS}.no-such-row"), false),
        "a row the rule has not"
    );
}

/// The C-DSP alone, the A-DSP idle: its runs cross steps through its quiet accesses.
#[test]
fn a_dsp_alone_runs_on_through_its_quiet_accesses() {
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let [off, _, n] = same([&c_dsp(), &a], 5_000);
    let rounds = u64::from(word(&n, 0, ROUNDS));
    assert!(rounds > 100, "{rounds} rounds");
    let (was, is) = (off.fab().ends.runs[0], n.fab().ends.runs[0]);
    let blocks = POINTS.last().unwrap() / 5_000 + 1;
    // the runs a port's access ended: the request's fall once a block (F), the two mask writes that move the line and
    // the acknowledge (L), at most three a round; at a read or a latch written (N) the timing engine's start alone, its
    // first event the CTSI's next acting tick (`an_access_that_moves_a_line_is_an_event`)
    assert!(
        is[End::PortF as usize] <= blocks && is[End::PortN as usize] <= 1 && is[End::PortL as usize] <= 3 * rounds + 3,
        "the rule on: {is:?}, {rounds} rounds"
    );
    // with the rule off, the reads and latches end runs too (several in one step end one)
    assert!(
        was[End::PortN as usize] >= rounds,
        "the rule off: {was:?}, {rounds} rounds"
    );
    let all = |r: &[u64]| r.iter().sum::<u64>();
    assert!(2 * all(&is) < all(&was), "{} runs against {}", all(&is), all(&was));
    // translated with the rule off too: the same machine, its chains ended at every step with a port's access
    let mut x = build([&c_dsp(), &a]);
    assert!(x.set_speed(QUIET_PORTS, false));
    assert!(x.use_dsp_executor(0, ngfxe_xlat::exec::Safe::new(), Some(1)));
    let mut off = off;
    let last = *POINTS.last().unwrap();
    run(&mut x, last, 5_000, &mut Vec::new());
    for (w, g) in state(&mut off).iter().zip(state(&mut x)) {
        assert!(
            *w == g,
            "section {} differs at step {last}, translated with the rule off",
            w.0
        );
    }
    // a chain goes on through a quiet access: its chains end at the events alone, and most instructions run in blocks
    let (on_x, off_x) = (n.dsp_xlat_report(0).unwrap(), x.dsp_xlat_report(0).unwrap());
    let met = |r: &str| {
        r.lines()
            .find(|l| l.contains("chains ended: a block that met an event"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|t| t.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let events = is[End::PortF as usize] + is[End::PortL as usize];
    assert!(
        met(&on_x) <= events + rounds / 10 && 3 * met(&on_x) < met(&off_x),
        "chains that met an event: {} with the rule, {} without; {events} runs a port's event ended\n{on_x}",
        met(&on_x),
        met(&off_x)
    );
    let ran: u64 = on_x
        .split(" instruction(s) run translated")
        .next()
        .and_then(|t| t.rsplit(' ').next())
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| panic!("{on_x}"));
    let instret = n.dsp_agents().unwrap()[0].agent.core().instret();
    assert!(ran > instret / 2, "{ran} of {instret} instructions in blocks\n{on_x}");
}

/// Which accesses are events: the `MFIRXSR` read that takes the request down after a block, the mask writes that move
/// a line, the acknowledge; every other access of the rounds is quiet. With the CTSI's ticks at its acting edges alone
/// (`CTSI_EDGES`) one more: the first read of the timing engine's FTC starts the engine, whose first event brings the
/// CTSI's next acting tick in from none, inside the window; with a tick at every input edge the window ends at the next
/// edge, before it.
#[test]
fn an_access_that_moves_a_line_is_an_event() {
    for acting in [true, false] {
        let mut a = Vec::new();
        idle(&mut a);
        again(&mut a);
        let mut n = build([&c_dsp(), &a]);
        assert!(n.set_speed(CTSI_EDGES, acting));
        let every = 5_000;
        run(&mut n, 80_000, every, &mut Vec::new());
        let rounds = u64::from(word(&n, 0, ROUNDS));
        let e = &n.fab().ends;
        let (ports, quiet) = (e.ports[0], e.quiet[0]);
        // F: MFIRXSR's reads and MFITXSR's writes; the request falls at the first read after each block
        let blocks = 80_000 / every;
        assert_eq!(ports[0] - quiet[0], blocks, "F events: {ports:?} {quiet:?}");
        // N: every read and latch written quiet, but the engine's start where the CTSI ticks at its acting edges
        assert_eq!(
            ports[1] - quiet[1],
            u64::from(acting),
            "N, acting edges {acting}: {ports:?} {quiet:?}"
        );
        // L: the unmasking and the masking again move a line, the acknowledge is no quiet port: three a round; the
        // mask written as it was is quiet (a round the run left unfinished: up to three events and one quiet more)
        assert!(
            (3 * rounds..=3 * rounds + 3).contains(&(ports[2] - quiet[2])) && (rounds..=rounds + 1).contains(&quiet[2]),
            "L: {ports:?} {quiet:?}, {rounds} rounds"
        );
    }
}
