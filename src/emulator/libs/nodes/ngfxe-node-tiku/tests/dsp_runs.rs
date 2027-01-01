// SPDX-License-Identifier: MPL-2.0

//! The DSP batch against the machine's own steps, on programs made here: the MCU releases both DSPs and stops its clock,
//! and the DSPs run their own code with events in it. Every section's bytes are the same at each of several points,
//! whether the steps beside the waiting MCU run one by one or in the batch, and there whether the DSPs' code is interpreted
//! or translated.

mod support;

use support::asm::Asm;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_bus::{Backing, Region, kind, widths};
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::{PhoneIo, Switch};
use ngfxe_emu_core::{AgentId, Node, Plain, StepNode, Time};
use ngfxe_emu_state::{Visitor, save};
use ngfxe_ip_upp::ctsi;
use ngfxe_ip_wd2::brain::{self, Row};
use ngfxe_ip_wd2::{icv, timer};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_tiku::levers::{
    DSP_BATCH, DSP_CODE_OWN, DSP_MOVES, DSP_PLAIN_FETCH, DSP_WAITS, DSP_XLAT, DSPS_APART, DSPS_APART_BACK,
    DSPS_APART_FALL_BACK, DSPS_APART_FIRST_BLOCKS, DSPS_APART_RADIO, DSPS_APART_READS, DSPS_APART_RECENT, MCU_LEAD,
    MCU_LEAD_BACK, MCU_LEAD_BARE, MCU_LEAD_BUSY_CHIP, MCU_LEAD_CLOSED_LOOPS, MCU_LEAD_DIRECT_STEP, MCU_LEAD_DSPS,
    MCU_LEAD_LAZY_MASK, MCU_LEAD_LONE_WRITES, MCU_LEAD_MASK_CHECK, MCU_LEAD_PAIR_WRITES, MCU_LEAD_QUIET_DEVICES,
    MCU_LEAD_WAIT_CHECK, MCU_LEAD_WINDOW_WRITES, MCU_LEAD_XLAT, MCU_WAIT, QUIET_WRITES,
};
use ngfxe_node_tiku::mail::{DSPS, MAIL};
use ngfxe_node_tiku::map::{TRACE_BASE, TRACE_STRIDE};
use ngfxe_node_tiku::mcu_xlat::{McuXlatMode, McuXlatSetup};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_part_trace::osmo::CMD_PORT;
use ngfxe_products_tiku::products::rh12::RH12_0660;
use ngfxe_subsys_lead3::instance::{MEM, Role};
use ngfxe_xlat_c55x::cache::{ProfileEntry, parse_profiles};
use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Where each DSP's program lies in its block, and the program byte it is there.
const CODE_IN_BLOCK: usize = 0x100;
const CODE: u32 = 0x0080_0100;
/// The reset vector's page in the block (`ngfxe_node_tiku::dsp_views::RESET_IN_BLOCK`).
const VECTOR_IN_BLOCK: usize = 0xFF00;
/// The CTSI through the MCU's window.
const CTSI: u32 = 0x0C34_8000;
/// The UIF.
const UIF: u32 = 0x0C34_8400;
/// The cursor of the C-DSP's mail to the MCU, as a data word of its API RAM.
const HEAD: u32 = 0x1_6000 + MAIL[0].cursors + ngfxe_node_tiku::mail::HEAD;
/// Timer4's count: some 3,800 steps from a start to its interrupt.
const TICK: u32 = 2_999;
/// The RAM the DSPs share, as a data word.
const SHARED: u32 = 0x20_0000;

// an absolute data word, and a port, as operands
const ABS23: u32 = 0x31;
const PORT16: u32 = 0x51;

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #v, *(#word)`.
fn put(p: &mut Vec<u8>, word: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', v)],
        Some(word),
    );
}

/// `MOV #v, port(#port)`.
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

/// A loop of `n` + 1 times 16 `NOP`s: some hundred steps with nothing anyone sees.
fn work(p: &mut Vec<u8>, n: u32) {
    ins(p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(p, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    for _ in 0..16 {
        ins(p, "0010000E", &[], None);
    }
}

/// `B` to program byte `to`.
fn far(to: u32) -> [u8; 4] {
    [0x6A, (to >> 16) as u8, (to >> 8) as u8, to as u8]
}

/// `B` to the program's start.
fn again(p: &mut Vec<u8>) {
    p.extend_from_slice(&far(CODE));
}

/// `MOV #7000h, SP` and `MOV #7400h, SSP`: both stack pointers written, without which no block of the DSP's code is
/// entered.
fn stacks(p: &mut Vec<u8>) {
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None);
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None);
}

/// `IDLE`, its CPU domain set first.
fn idle(p: &mut Vec<u8>) {
    port(p, 1, 1);
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
}

/// The MCU releases both DSPs (each interface's hold bits cleared, the system-select bits set), starts Timer4 with its
/// interrupt enabled, enables the CTSI's cascade with the C-DSP's mail unmasked, and stops its clock at BRAIN. The timer
/// or mail wakes it, whatever a DSP is at: it acknowledges both, starts the count again, adds one to r5 and stops its
/// clock.
fn mcu() -> Vec<u32> {
    mcu_with(&[])
}

/// [`mcu`] with the halfwords `first` written where they say before anything else.
fn mcu_with(first: &[(u32, u32)]) -> Vec<u32> {
    let mut literals = Vec::new();
    let mut w = Vec::new();
    let mut lit = |w: &mut Vec<u32>, rd: u32, v: u32| {
        literals.push((w.len(), v));
        w.push(0xE59F_0000 | rd << 12);
    };
    for (at, v) in first.iter().copied().chain([
        (0x0C30_5504u32, 0x0400u32),
        (0x0C34_5504, 0x0400),
        (CTSI + 2, 0x0401),
        (CTSI + 0x12, 0x0400), // CTSIMCUIMCR3: the C-DSP's mail to the MCU unmasked
    ]) {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    lit(&mut w, 0, brain::BASE + Row::Ccr.offset() + 8);
    lit(&mut w, 1, brain::CCR_MCU_STOP);
    lit(&mut w, 2, timer::base(timer::TICK));
    lit(&mut w, 3, TICK);
    lit(&mut w, 4, icv::IRQ_BASE);
    lit(&mut w, 6, 0x0C00_0080); // Timer4's bit of bank 0, the CTSI's two cascades
    lit(&mut w, 8, CTSI + 0x100); // CTSIIIDR3
    lit(&mut w, 9, 0x0400);
    w.push(0xE3A0_7001); // MOV r7, #1
    w.push(0xE584_6008); // STR r6, [r4, #8]: enabled
    w.push(0xE582_3010); // STR r3, [r2, #0x10]: the count
    w.push(0xE582_7004); // STR r7, [r2, #4]: it runs
    w.push(0xE580_1000); // STR r1, [r0]: the clock stops
    w.push(0xE1C8_90B0); // STRH r9, [r8]: the mail acknowledged
    w.push(0xE584_6010); // STR r6, [r4, #0x10]: and the controller's lines
    w.push(0xE582_3010); // STR r3, [r2, #0x10]
    w.push(0xE285_5001); // ADD r5, r5, #1
    w.push(0xEAFF_FFF9); // B to the stop
    for (i, v) in literals {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

/// The node with `programs`, the C-DSP's then the A-DSP's, each entered from its reset vector.
fn build(programs: [&[u8]; 2]) -> TikuNode {
    build_with(&mcu(), &[], programs)
}

/// [`build`] with the MCU's code `code` and the words `extra` laid where they say (a vector's branch).
fn build_with(code: &[u32], extra: &[(u32, u32)], programs: [&[u8]; 2]) -> TikuNode {
    build_net(code, extra, programs, false)
}

/// [`build_with`], the default cell on the air where `air`.
fn build_net(code: &[u32], extra: &[(u32, u32)], programs: [&[u8]; 2], air: bool) -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in code.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    for &(at, w) in extra {
        die[at as usize..][..4].copy_from_slice(&w.to_le_bytes());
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
        if air {
            support::Quiet::on()
        } else {
            support::Quiet::off()
        },
        media,
        &Accel::default(),
    )
    .unwrap();
    let f = n.fab_mut();
    // both DSPs' mailbox sources unmasked on their sides
    f.d.ctsi.part.cdsp_mask[8] = 0;
    f.d.ctsi.part.adsp_mask[8] = 0;
    for (store, p) in [f.ids.cdsp, f.ids.adsp].into_iter().zip(programs) {
        let b = f.stores.bytes_mut(store);
        b[CODE_IN_BLOCK..][..p.len()].copy_from_slice(p);
        b[VECTOR_IN_BLOCK..][..4].copy_from_slice(&[0x6A, (CODE >> 16) as u8, (CODE >> 8) as u8, CODE as u8]);
    }
    n
}

/// Runs to step `until` as the machine does, batches where it would ask for one, the node's printed lines taken after
/// each into `lines`: the steps in a DSP batch.
fn run(n: &mut TikuNode, until: u64, lines: &mut Vec<String>) -> u64 {
    let mut batched = 0;
    let mut out = Vec::new();
    while n.clock().steps < until {
        let mcu = n.agents()[0].gate().is_open();
        let dsp = n.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match (mcu, dsp) {
            (false, Some(a)) => {
                let p = n.run_plain(a, until, &[]);
                batched += p.steps;
                p
            }
            (true, None) => n.run_plain(AgentId(0), until, &[]),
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
    batched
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

const POINTS: [u64; 4] = [2_001, 10_007, 33_331, 80_003];

/// `programs` with the batch off and on, the same at every point. The node the batch ran, and how many of its steps it
/// took.
fn same(programs: [&[u8]; 2]) -> (TikuNode, u64) {
    let mut slow = build(programs);
    assert!(slow.set_speed(DSP_BATCH, false));
    let mut fast = build(programs);
    let mut batched = 0;
    let (mut said, mut says) = (Vec::new(), Vec::new());
    for &p in &POINTS {
        assert_eq!(run(&mut slow, p, &mut said), 0);
        batched += run(&mut fast, p, &mut says);
        assert_eq!(said, says, "the lines by step {p}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut fast)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    (fast, batched)
}

/// Wherever a batch ends, the machine is as the steps one by one leave it there, not only at the points [`same`] looks at:
/// a snapshot may be taken at any step's top.
#[test]
fn every_batch_ends_where_the_steps_do() {
    let cursor = SHARED + DSPS.cursors;
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 60);
        put(&mut c, HEAD, head); // mail to the MCU, through the CTSI's cascade
        work(&mut c, 20);
        put(&mut c, cursor, head);
        work(&mut c, 20);
        port(&mut c, 0x4094, 1);
    }
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let (mut slow, mut fast) = (build([&c, &a]), build([&c, &a]));
    assert!(slow.set_speed(DSP_BATCH, false));
    let (mut said, mut says, mut out) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ends, mut woken) = (0, 0);
    while fast.clock().steps < 30_000 {
        let gated = !fast.agents()[0].gate().is_open();
        let dsp = fast.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match dsp {
            Some(d) if gated => fast.run_plain(d, 30_000, &[]),
            _ => Plain::default(),
        };
        fast.take_diags(&mut out);
        says.extend(out.drain(..).map(|d| format!("{d:?}")));
        if p.steps == 0 {
            let s = fast.clock().steps;
            run(&mut fast, s + 1, &mut says);
            continue;
        }
        let s = fast.clock().steps;
        let _ = run(&mut slow, s, &mut said);
        for (w, g) in state(&mut slow).iter().zip(state(&mut fast)) {
            assert!(*w == g, "section {} differs where a batch ended, at step {s}", w.0);
        }
        ends += 1;
        woken += u64::from(!fast.agents()[0].gate().is_open() && fast.core().gpr(5) > 0);
    }
    assert!(
        ends > 10 && woken > 0,
        "{ends} batches ended, {woken} after the timer woke the MCU"
    );
}

/// The C-DSP alone, at work and at a port in turns: the sleep clock's count it reads is its step's, far into a run that
/// crossed many. The MCU's timer falls due inside its work, and wakes the MCU at its own step.
#[test]
fn a_port_read_after_crossed_steps_is_at_its_own_step() {
    let mut c = Vec::new();
    work(&mut c, 300);
    read_port(&mut c, 0x401D, 0x3000); // CTSISCCLR through the body
    put(&mut c, 0x3001, 0x55AA);
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let (n, batched) = same([&c, &a]);
    let last = *POINTS.last().unwrap();
    assert!(batched > last / 2, "{batched} of {last} steps in the batch");
    let runs = n.dsp_agents().unwrap()[0].agent.stats().runs;
    assert!(
        runs < last / 20,
        "{runs} runs over {last} steps: the steps were crossed"
    );
    let ram = n.fab().stores.bytes(n.fab().ids.cdsp_iram);
    assert_ne!(&ram[0x6000..0x6002], &[0, 0], "the count was read");
    assert!(
        n.core().gpr(5) > 15,
        "the timer woke the MCU {} time(s)",
        n.core().gpr(5)
    );
}

/// The C-DSP posts mail to the idle A-DSP between stretches of work: the cursor's write ends its run in that step, the
/// line it raises wakes the A-DSP there, and both run their steps side by side until the A-DSP idles again.
#[test]
fn mail_between_the_dsps_wakes_the_other_in_its_step() {
    let cursor = SHARED + DSPS.cursors;
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 200);
        put(&mut c, cursor, head);
        put(&mut c, SHARED + 0x80, head);
        work(&mut c, 50);
        port(&mut c, 0x4094, 1); // CTSIIIDR9 bit 0, the source: its line down again
    }
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    work(&mut a, 20);
    again(&mut a);
    let (n, batched) = same([&c, &a]);
    assert!(batched > 0);
    assert!(
        n.fab().d.dsps_mail[0].n_in > 4,
        "the mail's line rose: {:?}",
        n.fab().d.dsps_mail
    );
    let g = n.dsp_agents().unwrap();
    assert!(g[1].agent.stats().wakes > 4, "the A-DSP woke: {:?}", g[1].agent.stats());
}

/// The A-DSP posts mail to the idle C-DSP between stretches of work: the C-DSP wakes in the step the mail is posted,
/// after its own item 16b there, and runs from the next step, its clock where the wake set it; the steps one by one and
/// the batch agree, the count of steps and the clock together.
#[test]
fn mail_to_the_c_dsp_wakes_it_for_the_next_step() {
    let cursor = SHARED + DSPS.cursors + ngfxe_node_tiku::mail::HEAD;
    let mut a = Vec::new();
    for head in [1, 2] {
        work(&mut a, 200);
        put(&mut a, cursor, head);
        put(&mut a, SHARED + 0x81, head);
        work(&mut a, 50);
        port(&mut a, 0x4094, 0x80); // CTSIIIDR9 bit 7, the source: its line down again
    }
    again(&mut a);
    let mut c = Vec::new();
    idle(&mut c);
    work(&mut c, 20);
    again(&mut c);
    let (n, batched) = same([&c, &a]);
    assert!(batched > 0);
    assert!(
        n.fab().d.dsps_mail[1].n_in > 4,
        "the mail's line rose: {:?}",
        n.fab().d.dsps_mail
    );
    let g = n.dsp_agents().unwrap();
    assert!(g[0].agent.stats().wakes > 4, "the C-DSP woke: {:?}", g[0].agent.stats());
}

/// Both DSPs at work all the time, each counting its rounds in the RAM they share and keeping the other's count as it
/// finds it: no run passes a step's end, where the other's count would be another.
#[test]
fn two_dsps_at_work_take_their_steps_in_order() {
    let program = |long: u32, mine: u32, other: u32| {
        let mut p = Vec::new();
        work(&mut p, long);
        // ADD #1, *(#mine); MOV *(#other), AR1; AR1 into a row of own words, by the count's low bits
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 1)],
            Some(SHARED + mine),
        );
        ins(
            &mut p,
            "1010DDDD MMMMMMMM",
            &[(b'D', 9), (b'M', ABS23)],
            Some(SHARED + other),
        );
        ins(&mut p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(0x3000));
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 3)],
            Some(0x3000),
        );
        again(&mut p);
        p
    };
    let (n, batched) = same([&program(3, 0x1000, 0x1001), &program(5, 0x1001, 0x1000)]);
    assert!(batched > *POINTS.last().unwrap() / 2, "{batched} steps in the batch");
    let g = n.dsp_agents().unwrap();
    assert!(g.iter().all(|d| d.agent.core().instret() > 10_000), "both ran");
}

/// Where [`at_work`]'s program lies in the internal RAM, as a program byte: its fetches cost nothing.
const IN_RAM: u32 = 0x9000;

/// A DSP at what its code is made of: multiply-adds over the internal RAM's pages 0 and 1 in a block repeat, calls inside
/// calls, words read from the block the program lies in, from the die's window and from the RAM the DSPs share, an instruction
/// rewritten in the internal RAM between two calls of it, a port, and mail to the MCU by the cursor at data word `head`.
fn at_work(head: u32) -> Vec<u8> {
    let at = |n: u32, m: u32| n << 5 | m << 1 | 1; // *ARn, or *ARn+ with m = 1
    let load = |p: &mut Vec<u8>, word: u32, to: u32| {
        ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(word));
        ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
    };
    // CALL P24 to program byte `to`
    let call = |p: &mut Vec<u8>, to: u32| p.extend_from_slice(&[0x6C, (to >> 16) as u8, (to >> 8) as u8, to as u8]);
    let ret = |p: &mut Vec<u8>| ins(p, "0100100E xxxxx100", &[], None);
    let outer = IN_RAM + 0x180;
    let mut p = Vec::new();
    stacks(&mut p);
    p.extend_from_slice(&[0x16, 0x00, 0x12]); // MOV #1, MDP67
    put(&mut p, 0x4001, 0x4804); // RET after the instruction at word 4000h
    for (n, v) in [(2, 0x2000), (3, 0x2000), (6, 0x0200)] {
        ins(
            &mut p,
            "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
            &[(b'K', v), (b'D', 8 + n)],
            None,
        );
    }
    ins(&mut p, "0001011E kkkkkkkk kkkk1001", &[(b'k', 63)], None);
    let mut body = Vec::new();
    ins(&mut body, "1010DDDD MMMMMMMM", &[(b'D', 4), (b'M', at(2, 1))], None); // MOV *AR2+, T0
    ins(
        &mut body,
        "0101011E ddsstt0r",
        &[(b'd', 1), (b's', 0), (b't', 0), (b'r', 0)],
        None,
    ); // MAC AC0, T0, AC1
    ins(&mut body, "1100SSSS MMMMMMMM", &[(b'S', 1), (b'M', at(6, 0))], None); // MOV AC1, *AR6
    ins(
        &mut body,
        "11010110 MMMMMMMM DDDDSSSS",
        &[(b'M', at(6, 1)), (b'D', 4), (b'S', 4)],
        None,
    ); // ADD *AR6+, T0, T0
    let last = body.len() as u32;
    ins(&mut body, "1100SSSS MMMMMMMM", &[(b'S', 4), (b'M', at(3, 1))], None); // MOV T0, *AR3+
    ins(&mut p, "0000111E llllllll llllllll", &[(b'l', last)], None);
    p.extend_from_slice(&body);
    call(&mut p, outer);
    load(&mut p, 0x40_0080, 0x3000); // its own code
    load(&mut p, 0x70_0010, 0x3001); // the die
    load(&mut p, SHARED + 0x20, 0x3002);
    read_port(&mut p, 0x401D, 0x3003);
    for n in [1, 2] {
        put(&mut p, head, n);
        put(&mut p, SHARED + 0x21, n);
        work(&mut p, 40);
        port(&mut p, 0x4094, 1);
    }
    p.extend_from_slice(&far(IN_RAM));
    assert!(p.len() < 0x180, "{} bytes before the routine", p.len());
    p.resize(0x180, 0x20);
    for add in [0x4012, 0x4023] {
        // ADD #1, AC2 and ADD #2, AC3 in turns at word 4000h, called there
        put(&mut p, 0x4000, add);
        call(&mut p, 0x8000);
        ins(&mut p, "0100000E kkkkDDDD", &[(b'k', 3), (b'D', 0)], None);
    }
    ret(&mut p);
    p
}

/// [`at_work`]'s program on each DSP while the other idles, with the steps one by one, in the batch interpreted, and there
/// translated from each address's first meeting: the same at every point, most of the instructions in blocks.
#[test]
fn translated_programs_end_as_interpreted_ones() {
    for (k, mail) in MAIL.iter().enumerate() {
        let program = at_work(0x1_6000 + mail.cursors + ngfxe_node_tiku::mail::HEAD);
        let mut rest = Vec::new();
        idle(&mut rest);
        again(&mut rest);
        let build = || {
            let mut programs = [rest.as_slice(); 2];
            let enter = far(IN_RAM);
            programs[k] = &enter;
            let mut n = build(programs);
            let f = n.fab_mut();
            let iram = [f.ids.cdsp_iram, f.ids.adsp_iram][k];
            f.stores.bytes_mut(iram)[IN_RAM as usize..][..program.len()].copy_from_slice(&program);
            n
        };
        let mut slow = build();
        assert!(slow.set_speed(DSP_BATCH, false));
        let mut plain = build();
        assert!(plain.set_speed(DSP_XLAT, false));
        let mut fast = build();
        assert!(fast.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
        let mut lines = [Vec::new(), Vec::new(), Vec::new()];
        for &p in &POINTS {
            run(&mut slow, p, &mut lines[0]);
            let want = state(&mut slow);
            for (n, (who, l)) in [&mut plain, &mut fast]
                .into_iter()
                .zip([("interpreted", 1), ("translated", 2)])
            {
                run(n, p, &mut lines[l]);
                assert_eq!(lines[0], lines[l], "DSP {k}: the lines by step {p}, {who}");
                for (w, g) in want.iter().zip(state(n)) {
                    assert!(*w == g, "DSP {k}: section {} differs at step {p}, {who}", w.0);
                }
            }
        }
        let ran = translated(&fast, k);
        let all = fast.dsp_agents().unwrap()[k].agent.core().instret();
        assert!(
            ran > all / 2,
            "DSP {k}: {ran} of {all} instructions in blocks
{}",
            fast.dsp_xlat_report(k).unwrap()
        );
    }
}

/// Both DSPs [`at_work`], the die's word at `0x170` (where a firmware keeps its checksum) `sum`, each address translated
/// after 40 meetings.
fn both_translated(sum: u32) -> TikuNode {
    let enter = far(IN_RAM);
    let mut n = build_with(&mcu(), &[(0x170, sum)], [&enter; 2]);
    let f = n.fab_mut();
    for (iram, mail) in [f.ids.cdsp_iram, f.ids.adsp_iram].into_iter().zip(&MAIL) {
        let program = at_work(0x1_6000 + mail.cursors + ngfxe_node_tiku::mail::HEAD);
        f.stores.bytes_mut(iram)[IN_RAM as usize..][..program.len()].copy_from_slice(&program);
    }
    for k in 0..2 {
        assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(40)));
    }
    n
}

/// The instructions DSP `k` ran translated.
fn translated(n: &TikuNode, k: usize) -> u64 {
    let r = n.dsp_xlat_report(k).unwrap();
    r.split(" instruction(s) run translated")
        .next()
        .and_then(|t| t.rsplit(' ').next())
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| panic!("{r}"))
}

/// The entries of DSP `k`'s warm start, as its report counts them.
fn warm_entries(n: &TikuNode, k: usize) -> usize {
    let r = n.dsp_xlat_report(k).unwrap();
    r.split("a profile of ")
        .nth(1)
        .and_then(|t| t.split(' ').next())
        .map_or(0, |t| t.parse().unwrap())
}

/// The bytes a profile knows the firmware of `n` by.
fn firmware(n: &mut TikuNode) -> Vec<u8> {
    let f = n.fab_mut();
    f.stores.bytes(f.ids.nor)[..0x1_0000].to_vec()
}

/// A session warm from an earlier one's profile is the cold one's machine at every point, and its DSPs run more of their
/// first instructions in blocks; each DSP is warmed with its own entries, which the next session's profile holds again.
#[test]
fn a_warm_start_ends_as_a_cold_one() {
    let mut cold = both_translated(1);
    let mut first = [0; 2];
    let mut want = Vec::new();
    let mut said = Vec::new();
    for &p in &POINTS {
        run(&mut cold, p, &mut said);
        want.push((state(&mut cold), said.clone()));
        if p == POINTS[0] {
            first = [0, 1].map(|k| translated(&cold, k));
        }
    }
    let kept = cold.dsp_xlat_profile().unwrap();
    let parts = phone_profile_parts::<2>(&kept, &firmware(&mut cold)).unwrap();
    let entries = parts.each_ref().map(|p| parse_profiles(p).unwrap());
    assert!(entries.iter().all(|e| !e.is_empty()));

    let mut warm = both_translated(1);
    assert!(warm.warm_dsp_xlat(&kept));
    assert_eq!([0, 1].map(|k| warm_entries(&warm, k)), entries.each_ref().map(Vec::len));
    let mut says = Vec::new();
    for (&p, (want, said)) in POINTS.iter().zip(&want) {
        run(&mut warm, p, &mut says);
        assert_eq!(*said, says, "the lines by step {p}");
        for (w, g) in want.iter().zip(state(&mut warm)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
        if p == POINTS[0] {
            for (k, cold) in first.iter().enumerate() {
                let got = translated(&warm, k);
                assert!(
                    got > *cold,
                    "DSP {k}: {got} instructions in blocks by step {p}, {cold} cold"
                );
            }
        }
    }
    let again = warm.dsp_xlat_profile().unwrap();
    let again = phone_profile_parts::<2>(&again, &firmware(&mut warm)).unwrap();
    // an entry's hints are the registers as its block was made, which a warm start makes sooner
    let same = |a: &ProfileEntry, b: &ProfileEntry| (a.pc, a.key, &a.checks) == (b.pc, b.key, &b.checks);
    for (k, (e, p)) in entries.iter().zip(&again).enumerate() {
        let now = parse_profiles(p).unwrap();
        let lost = e.iter().find(|e| !now.iter().any(|n| same(e, n)));
        assert!(lost.is_none(), "DSP {k} kept no {lost:?}");
    }
}

/// A profile that is not this phone's leaves both DSPs cold, and the node says so: another firmware's, a cut one, one
/// with a byte changed, and a single DSP's own, as a phone with one DSP keeps it. One with the A-DSP's entries alone
/// leaves the C-DSP cold.
#[test]
fn a_profile_not_of_this_phone_leaves_the_start_cold() {
    let mut n = both_translated(1);
    run(&mut n, POINTS[2], &mut Vec::new());
    let kept = n.dsp_xlat_profile().unwrap();
    let fw = firmware(&mut n);
    let [cdsp, adsp] = phone_profile_parts::<2>(&kept, &fw).unwrap();
    let mut damaged = kept.clone();
    damaged[kept.len() / 2] ^= 1;
    let mut other = both_translated(2);
    for (what, n, bytes) in [
        ("another firmware's", &mut other, kept.as_slice()),
        ("a cut one", &mut both_translated(1), &kept[..kept.len() - 1]),
        ("a damaged one", &mut both_translated(1), &damaged[..]),
        ("the C-DSP's own", &mut both_translated(1), &cdsp[..]),
        ("the A-DSP's own", &mut both_translated(1), &adsp[..]),
        ("nothing", &mut both_translated(1), &[][..]),
    ] {
        assert!(!n.warm_dsp_xlat(bytes), "{what}");
        assert_eq!([0, 1].map(|k| warm_entries(n, k)), [0, 0], "{what}");
    }
    let none = ngfxe_xlat_c55x::cache::profile_bytes(&[]);
    let mut n = both_translated(1);
    assert!(n.warm_dsp_xlat(&phone_profile_bytes(&fw, &[none, adsp.clone()])));
    assert_eq!(
        [0, 1].map(|k| warm_entries(&n, k)),
        [0, parse_profiles(&adsp).unwrap().len()]
    );
}

/// The builder takes a profile with the node's options, and a switch that begins the translators anew keeps them warm.
#[test]
fn the_builder_warms_the_dsps_and_a_switch_keeps_them_warm() {
    let mut n = both_translated(1);
    run(&mut n, POINTS[2], &mut Vec::new());
    let kept = n.dsp_xlat_profile().unwrap();
    let fw = firmware(&mut n);
    let entries = phone_profile_parts::<2>(&kept, &fw)
        .unwrap()
        .map(|p| parse_profiles(&p).unwrap().len());
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    die[..fw.len()].copy_from_slice(&fw);
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    let mut n = TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions {
            dsp_xlat_profile: Some(kept),
            ..TikuOptions::default()
        },
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap();
    assert_eq!([0, 1].map(|k| warm_entries(&n, k)), entries);
    assert!(n.set_speed(DSP_PLAIN_FETCH, true));
    assert_eq!([0, 1].map(|k| warm_entries(&n, k)), entries);
}

// --- the MCU virtual in its waiting loop beside an awake DSP (`ngfxe_node_tiku::mcu_wait`) ---------------------------

/// The SDRAM's base on the board, and the veto count's place in the window the DSPs have onto it.
const SDRAM: u32 = 0x0A00_0000;
const VETO: u32 = SDRAM + 0x40_0100;
/// The count as the DSPs' data word: their window's word over the SDRAM's `0x40_0000`.
const VETO_WORD: u32 = 0x60_0080;
/// BRAIN's `SCR.SET`: bit 0 selects the PLL as the MCU's clock.
const SCR_SET: u32 = 0x0C3A_0004;

/// The MCU selects the PLL as its clock, as the firmware does, after `pad` instructions that do nothing; then it
/// releases the A-DSP (which idles) as [`mcu`] does, enables Timer4's interrupt and the CTSI's cascade, and spins on a
/// veto count in the SDRAM the DSPs reach, as the 6230's idle task spins on its count. Timer4's interrupts release and
/// hold the C-DSP in turns, and each hold takes a veto off; the C-DSP's mail is acknowledged, and its store of 0 over
/// the count ends the spin at once. Each end is logged with Timer4's count, then the count is vetoed again.
fn spinning_mcu(pad: usize) -> (Vec<u32>, Vec<(u32, u32)>) {
    spin_on_release(pad, false, false)
}

/// As [`spinning_mcu`], optionally changing a register outside the spin when the interrupt releases the DSP (`change`),
/// or with the interrupt controller read in the spin (`polls`).
fn spin_on_release(pad: usize, change: bool, polls: bool) -> (Vec<u32>, Vec<(u32, u32)>) {
    let mut a = Asm::default();
    for _ in 0..pad {
        a.op(0xE1A0_B00B); // MOV r11, r11
    }
    a.lit(12, SCR_SET)
        .op(0xE3A0_B001) // MOV r11, #1
        .op(0xE58C_B000); // STR r11, [r12]: the PLL selected
    for (at, v) in [
        (0x0C34_5504u32, 0x0400u32),
        (CTSI + 2, 0x0401),
        (CTSI + 0x12, 0x0400), // CTSIMCUIMCR3: the C-DSP's mail to the MCU unmasked
    ] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(13, SDRAM + 0x8000)
        .op(0xE321_F0D2) // MSR CPSR_c, #0xD2: IRQ mode
        .lit(13, SDRAM + 0x9000)
        .op(0xE321_F0D3) // MSR CPSR_c, #0xD3: SVC, masked
        .lit(0, VETO)
        .op(0xE3A0_1003) // MOV r1, #3
        .op(0xE5C0_1000) // STRB r1, [r0]: three vetoes
        .lit(4, icv::IRQ_BASE)
        .lit(1, 0x0400_0080) // Timer4's bit of bank 0, the CTSI's IRQ cascade
        .op(0xE584_1008) // STR r1, [r4, #8]: enabled
        .lit(6, timer::base(timer::TICK))
        .lit(1, TICK)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: the count
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: it runs
        .lit(7, SDRAM + 0x2000)
        .op(0xE3A0_A000) // MOV r10, #0
        .op(0xE321_F013) // MSR CPSR_c, #0x13: interrupts on
        .label("spin");
    if polls {
        a.op(0xE594_3010); // LDR r3, [r4, #0x10]: ATTN
    }
    a.b(0xEB, "helper")
        .op(0xE5D0_2000) // LDRB r2, [r0]
        .op(0xE352_0000) // CMP r2, #0
        .b(0x1A, "spin")
        .op(0xE596_1010) // LDR r1, [r6, #0x10]: Timer4's count
        .op(0xE28A_A001) // ADD r10, r10, #1
        .op(0xE787_110A) // STR r1, [r7, r10, LSL #2]
        .op(0xE3A0_2003) // MOV r2, #3
        .op(0xE5C0_2000) // STRB r2, [r0]: vetoed again
        .b(0xEA, "spin")
        .label("helper")
        .op(0xE92D_4010) // STMDB sp!, {r4, lr}
        .op(0xE3A0_4001) // MOV r4, #1
        .op(0xE5C0_4010) // STRB r4, [r0, #0x10]
        .op(0xE8BD_8010) // LDMIA sp!, {r4, pc}
        .label("irq")
        .op(0xE92D_400F) // STMDB sp!, {r0-r3, lr}
        .lit(0, icv::IRQ_BASE)
        .op(0xE590_1010) // LDR r1, [r0, #0x10]: ATTN
        .op(0xE311_0080) // TST r1, #0x80: Timer4's
        .b(0x0A, "mail")
        .op(0xE3A0_1080) // MOV r1, #0x80
        .op(0xE580_1010) // STR r1, [r0, #0x10]: the timer acknowledged
        .lit(0, timer::base(timer::TICK))
        .lit(1, TICK)
        .op(0xE580_1010) // STR r1, [r0, #0x10]: the next count
        .lit(0, SDRAM + 0x3000) // the C-DSP released (1) or held (0), in memory the spin does not read
        .op(0xE590_3000) // LDR r3, [r0]
        .op(0xE233_3001) // EORS r3, r3, #1: released now, or held
        .op(0xE580_3000) // STR r3, [r0]
        .lit(0, 0x0C30_5504) // the C-DSP's DMIFCR2
        .lit(1, 0x0400)
        .lit(2, 0x06AA)
        .op(0x01A0_1002) // MOVEQ r1, r2: held
        .op(0xE1C0_10B0); // STRH r1, [r0]
    if change {
        a.op(0x128C_C001); // ADDNE r12, r12, #1: the handler leaves r12 changed
    }
    a.b(0x1A, "out")
        .lit(0, VETO)
        .op(0xE5D0_1000) // LDRB r1, [r0]
        .op(0xE251_1001) // SUBS r1, r1, #1
        .op(0x55C0_1000) // STRBPL r1, [r0]: one veto less, while any
        .b(0xEA, "out")
        .label("mail")
        .lit(0, CTSI + 0x100) // CTSIIIDR3
        .op(0xE3A0_1B01) // MOV r1, #0x400
        .op(0xE1C0_10B0) // STRH r1, [r0]: the mail acknowledged
        .label("out")
        .op(0xE8BD_400F) // LDMIA sp!, {r0-r3, lr}
        .op(0xE25E_F004); // SUBS pc, lr, #4
    let to = a.addr("irq");
    let vector = (0x18, 0xEA00_0000 | (to.wrapping_sub(0x18 + 8) >> 2) & 0x00FF_FFFF);
    (a.done(), vec![vector])
}

/// Runs to step `until` as the machine does with an interleaving node: the batch beside an awake DSP where the node
/// interleaves, the steps in it counted.
fn run_beside(n: &mut TikuNode, until: u64, lines: &mut Vec<String>) -> u64 {
    let mut beside = 0;
    let mut out = Vec::new();
    while n.clock().steps < until {
        let mcu = n.agents()[0].gate().is_open();
        let dsp = n.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match (mcu, dsp) {
            (false, Some(a)) => n.run_plain(a, until, &[]),
            (true, None) => n.run_plain(AgentId(0), until, &[]),
            (true, Some(_)) if n.plain_interleaves() => {
                let p = n.run_plain(AgentId(0), until, &[]);
                beside += p.steps;
                p
            }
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
    beside
}

/// The C-DSP's program for the spin: work, a mail to the MCU, work, the veto count cleared, work, again; each mail's
/// head the next.
fn mailing_cdsp() -> Vec<u8> {
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 40);
        put(&mut c, HEAD, head);
        work(&mut c, 30);
        put(&mut c, VETO_WORD, 0);
        work(&mut c, 30);
    }
    again(&mut c);
    c
}

/// The spin beside the C-DSP, its clock switch after `pad` instructions: the rule on with `off` of its rows off, against
/// the rule off; `Some` with the first section and step that differ, and the steps taken beside the DSP.
fn beside(pad: usize, off: &[&str], points: &[u64]) -> (Option<String>, u64, ngfxe_node_tiku::mcu_wait::McuWaitStats) {
    beside_of(spinning_mcu(pad), off, points)
}

/// ... and of the MCU's program `code` with `extra`.
fn beside_of(
    (code, extra): (Vec<u32>, Vec<(u32, u32)>),
    off: &[&str],
    points: &[u64],
) -> (Option<String>, u64, ngfxe_node_tiku::mcu_wait::McuWaitStats) {
    let c = mailing_cdsp();
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    // the rule alone: the MCU's lead, on as built, off in both
    let mut plain = build_with(&code, &extra, [&c, &a]);
    assert!(plain.set_speed(MCU_WAIT, false) && plain.set_speed(MCU_LEAD, false));
    let mut fast = build_with(&code, &extra, [&c, &a]);
    assert!(fast.set_speed(MCU_LEAD, false));
    for r in off {
        assert!(fast.set_speed(&format!("{MCU_WAIT}.{r}"), false));
    }
    let (mut said, mut says) = (Vec::new(), Vec::new());
    let mut steps = 0;
    for &p in points {
        assert_eq!(
            run_beside(&mut plain, p, &mut said),
            0,
            "the rule off takes no step beside a DSP"
        );
        steps += run_beside(&mut fast, p, &mut says);
        if said != says {
            return (Some(format!("the lines by step {p}")), steps, fast.mcu_wait_stats());
        }
        for (w, g) in state(&mut plain).iter().zip(state(&mut fast)) {
            if *w != g {
                return (
                    Some(format!("section {} at step {p}", w.0)),
                    steps,
                    fast.mcu_wait_stats(),
                );
            }
        }
    }
    (None, steps, fast.mcu_wait_stats())
}

/// The MCU's spin virtual beside the working C-DSP: every section the rule off's at every point, its interrupts taken
/// where they come, the DSP's store over the count waking it; without the cells' check or the count at a step's edge,
/// not so.
///
/// The row edge decides only where a step's top falls on the end of the first eighth of one of the loop's instructions:
/// every instruction takes an even number of eighths of a cycle, counted from the clock's switch, and on the PLL every
/// step's top falls at the same place among the eighths, which the switch's time sets. So the spin's switch comes a few
/// instructions later until the row decides, and there the rule with every row on is the rule off's.
#[test]
fn the_mcu_s_spin_is_virtual_beside_a_working_dsp() {
    const AT: [u64; 6] = [3_001, 20_011, 45_007, 80_021, 120_001, 160_003];
    let pad = (0..4)
        .find(|&pad| beside(pad, &["edge"], &AT).0.is_some())
        .expect("the row edge is needed");
    let (d, steps, w) = beside(pad, &[], &AT);
    assert_eq!(d, None, "{}", w.line());
    assert!(
        steps > 10_000 && w.entered > 20 && w.woken > 0,
        "{steps} steps beside the DSP: {}",
        w.line()
    );
    let (d, ..) = beside(pad, &["cells"], &AT);
    assert!(d.is_some(), "the row cells is needed");
}

/// A spin that reads a controller makes each of its reads beside a working DSP: the MCU isn't virtual in it, and it is
/// passed over by itself.
#[test]
fn a_spin_that_reads_a_controller_is_never_virtual() {
    let (d, _, w) = beside_of(spin_on_release(0, false, true), &[], &[3_001, 45_007, 90_001]);
    assert_eq!(d, None, "{}", w.line());
    assert!(w.polled > 100 && w.entered == 0, "{}", w.line());
}

// --- the MCU's lead beside an awake DSP (`ngfxe_node_tiku::mcu_lead`) ------------------------------------------------

/// Timer0's count (`ngfxe_ip_wd2::timer`: Timer0 at `0x0C3C0000`, its count at `+0x10`).
const TIMER0_COUNT: u32 = 0x0C3C_0010;
/// Where the DSPs' window shows the SDRAM, as an SDRAM offset (`ngfxe_node_tiku::dsp_views::SDRAM_WINDOW_AT`), and as a
/// DSP data word.
const WINDOW_AT: u32 = 0x40_0000;
const WINDOW_WORD: u32 = 0x60_0000;
/// The window's word the C-DSP writes and the MCU reads, as a word offset: past the registers each data page holds
/// below word 60h.
const WRITTEN: u32 = 0x90;

/// The SDRAM's address on the board.
fn sdram() -> u32 {
    let n = build([&[], &[]]);
    let f = n.fab();
    f.view
        .regions()
        .iter()
        .find(|r| r.backing.is_some_and(|b| b.store == f.ids.sdram))
        .unwrap()
        .base
}

/// The MCU beside the C-DSP: it releases the C-DSP alone (both DSPs with `both`), then loops. A turn is three times
/// `inner` rounds of plain work in the SDRAM (a word read where the C-DSP writes, a counter read, added to and written
/// back away from the DSPs' window, the write buffer drained), the User mode's r13 and r14 loaded and the mode changed
/// to System between the first and the second, back between the second and the third, then a read of Timer0's count (a
/// device), and every fourth turn a store to the C-DSP's API RAM and one where the C-DSP reads in the SDRAM. r5 counts
/// the turns.
fn mcu_beside(inner: u32, both: bool) -> Vec<u32> {
    mcu_beside_with(inner, both, false, false)
}

/// [`mcu_beside`], with `trace` a byte stored to the trace window's first port every turn after Timer0's count: a
/// device whose page (`0x0C40_0000`) takes the TLB entry of the window's first page (`0x0A40_0000`); with `regimes`
/// the MMU's regime moved every turn after that: the domains and the table's base written again as read, then the
/// whole TLB invalidated.
fn mcu_beside_with(inner: u32, both: bool, trace: bool, regimes: bool) -> Vec<u32> {
    let sd = sdram();
    let mut literals = Vec::new();
    let mut w = Vec::new();
    let mut lit = |w: &mut Vec<u32>, rd: u32, v: u32| {
        literals.push((w.len(), v));
        w.push(0xE59F_0000 | rd << 12);
    };
    // the C-DSP's interface without its hold bits (and the A-DSP's, with `both`), then their system-select bits
    let release: &[(u32, u32)] = if both {
        &[(0x0C30_5504, 0x0400), (0x0C34_5504, 0x0400), (CTSI + 2, 0x0401)]
    } else {
        &[(0x0C30_5504, 0x0400), (CTSI + 2, 0x0001)]
    };
    for &(at, v) in release {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    lit(&mut w, 2, sd + 0x1000);
    lit(&mut w, 3, TIMER0_COUNT);
    lit(&mut w, 8, ngfxe_node_tiku::map::API_CDSP + 0x100);
    lit(&mut w, 9, sd + WINDOW_AT + 0x100);
    lit(&mut w, 11, sd + WINDOW_AT + 2 * WRITTEN);
    if trace {
        lit(&mut w, 0, TRACE_BASE);
    }
    let outer = w.len();
    // `inner` rounds of plain work, twice, the mode changed between them and changed back
    let rounds = |w: &mut Vec<u32>| {
        w.push(0xE1A0_4000 | 12); // MOV r4, r12
        let round = w.len();
        w.push(0xE59B_A000); // LDR r10, [r11]: where the C-DSP writes
        w.push(0xE582_A004); // STR r10, [r2, #4]
        w.push(0xE592_6000); // LDR r6, [r2]
        w.push(0xE286_6001); // ADD r6, r6, #1
        w.push(0xE582_6000); // STR r6, [r2]
        w.push(0xEE07_0F9A); // MCR p15, 0, r0, c7, c10, 4: the write buffer drained
        w.push(0xE254_4001); // SUBS r4, r4, #1
        w.push(0x1A00_0000 | ((round as i32 - w.len() as i32 - 2) as u32 & 0xFF_FFFF)); // BNE round
    };
    lit(&mut w, 12, inner);
    rounds(&mut w);
    w.push(0xE8D2_6000); // LDMIA r2, {r13, r14}^: the User mode's r13 and r14 (the count), from Supervisor mode
    w.push(0xE321_F0DF); // MSR CPSR_c, #0xDF: System mode
    rounds(&mut w);
    w.push(0xE321_F0D3); // MSR CPSR_c, #0xD3: Supervisor mode again
    rounds(&mut w);
    w.push(0xE593_7000); // LDR r7, [r3]: Timer0's count
    w.push(0xE582_7008); // STR r7, [r2, #8]
    if trace {
        w.push(0xE5C0_5000); // STRB r5, [r0]: the trace window's first port
    }
    if regimes {
        w.push(0xEE13_1F10); // MRC p15, 0, r1, c3, c0, 0
        w.push(0xEE03_1F10); // MCR p15, 0, r1, c3, c0, 0: the domains written again
        w.push(0xEE12_1F10); // MRC p15, 0, r1, c2, c0, 0
        w.push(0xEE02_1F10); // MCR p15, 0, r1, c2, c0, 0: the table's base written again
        w.push(0xEE08_0F17); // MCR p15, 0, r0, c8, c7, 0: the TLB invalidated
    }
    w.push(0xE285_5001); // ADD r5, r5, #1
    w.push(0xE315_0003); // TST r5, #3
    w.push(0x01C8_50B0); // STRHEQ r5, [r8]: the API RAM
    w.push(0x0589_5000); // STREQ r5, [r9]: where the C-DSP reads
    w.push(0xEA00_0000 | ((outer as i32 - w.len() as i32 - 2) as u32 & 0xFF_FFFF)); // B outer
    for (i, v) in literals {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

/// The C-DSP beside the MCU: work, a word of the SDRAM the MCU reads written, work, a port, work, the word the MCU
/// writes read into its own RAM, a port read, again.
fn dsp_beside() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 30);
    put(&mut c, WINDOW_WORD + WRITTEN, 0x1234);
    work(&mut c, 20);
    port(&mut c, 0x4094, 1);
    work(&mut c, 25);
    ins(
        &mut c,
        "1010DDDD MMMMMMMM",
        &[(b'D', 9), (b'M', ABS23)],
        Some(WINDOW_WORD + 0x80),
    );
    ins(&mut c, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(0x3004));
    read_port(&mut c, 0x401D, 0x3005);
    again(&mut c);
    c
}

/// `code` and the DSPs' `programs` with the MCU's lead off (and the waiting rule off, the DSPs by turns), on, on with
/// every lead set back a step short, and on beside the waiting rule: every section and line the same at every point.
/// The three nodes with the lead, in that order.
fn lead_same(code: &[u32], programs: [&[u8]; 2]) -> [TikuNode; 3] {
    lead_same_with(code, programs, false, &[])
}

/// The MCU's translator made on the machine's thread at a block's second meeting, with resume points
/// (`mcu_runs.rs`'s).
const SOON: McuXlatSetup = McuXlatSetup {
    hot: 2,
    here: true,
    stands: 0,
    follow: 2,
    resumes: true,
    decline: 0,
    makings: 0,
};

/// [`lead_same`], with `xlat` the three nodes with the lead running the MCU's translated blocks in it
/// ([`MCU_LEAD_XLAT`]), and the switches `extra` on in them, against the same reference.
fn lead_same_with(code: &[u32], programs: [&[u8]; 2], xlat: bool, extra: &[&str]) -> [TikuNode; 3] {
    lead_same_switched(code, programs, xlat, extra, &[])
}

/// [`lead_same_with`], with the switches `off` off in the three nodes too.
fn lead_same_switched(code: &[u32], programs: [&[u8]; 2], xlat: bool, extra: &[&str], off: &[&str]) -> [TikuNode; 3] {
    lead_same_built(&|| build_with(code, &[], programs), xlat, extra, off)
}

/// [`lead_same_switched`] of the nodes `built` gives.
fn lead_same_built(built: &dyn Fn() -> TikuNode, xlat: bool, extra: &[&str], off: &[&str]) -> [TikuNode; 3] {
    let mut slow = built();
    assert!(slow.set_speed(MCU_WAIT, false) && slow.set_speed(DSPS_APART, false));
    let led = || {
        let mut n = built();
        assert!(n.set_speed(MCU_LEAD, true));
        if xlat {
            n.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
            assert!(n.set_speed(MCU_LEAD_XLAT, true));
        }
        for x in extra {
            assert!(n.set_speed(x, true));
        }
        for x in off {
            assert!(n.set_speed(x, false));
        }
        n
    };
    let mut on = led();
    assert!(on.set_speed(MCU_WAIT, false));
    let mut back = led();
    assert!(back.set_speed(MCU_WAIT, false) && back.set_speed(MCU_LEAD_BACK, true));
    let mut both = led();
    let mut lines = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        let want = state(&mut slow);
        for (n, (who, l)) in [&mut on, &mut back, &mut both].into_iter().zip([
            ("on", 1),
            ("set back", 2),
            ("beside the waiting rule", 3),
        ]) {
            run_beside(n, p, &mut lines[l]);
            assert_eq!(lines[0], lines[l], "the lines by step {p}, the lead {who}");
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, the lead {who}", w.0);
            }
        }
    }
    [on, back, both]
}

/// Program the last bank for `takes` steps while running code from the first. Each pass counts `rounds` times in RAM and
/// then reads the busy sector. A read on or after the completion edge can retire the program.
fn programming_node(both: bool, rounds: u32, takes: u64) -> TikuNode {
    use ngfxe_part_mem::nor::Cmdset;

    let n = build([&[], &[]]);
    let f = n.fab();
    let flash = &f.d.nor;
    let r = f.view.region(flash.region().unwrap().0).unwrap();
    let mut a = Asm::default();
    a.lit(6, sdram() + 0x1000)
        .lit(7, r.base + r.size - 0x1000)
        .lit(9, r.base + 0x0AAA)
        .lit(10, r.base + 0x0554)
        .lit(11, 0x0C30_5504)
        .lit(12, 0x0C34_5504)
        .lit(3, CTSI + 2)
        .lit(4, if both { 0x0401 } else { 1 });
    let command = |a: &mut Asm, rd: u32, byte: u32| {
        a.op(0xE3A0_1000 | byte).op(0xE1C0_10B0 | rd << 16); // MOV r1, #byte then STRH r1, [rd]
    };
    if flash.nor.cfg.cmdset == Cmdset::Amd {
        for (reg, byte) in [(9, 0xAA), (10, 0x55), (9, 0xA0)] {
            command(&mut a, reg, byte);
        }
    } else {
        command(&mut a, 7, 0x40);
    }
    command(&mut a, 7, 0x5A);
    command(&mut a, 7, 0xFF);
    a.op(0xE3A0_1B01).op(0xE1CB_10B0); // MOV r1, #0x400 then STRH r1, [r11]
    if both {
        a.op(0xE1CC_10B0);
    }
    a.op(0xE1C3_40B0) // STRH r4, [r3] releases the processors
        .label("poll")
        .op(0xE3A0_5000 | rounds) // MOV r5, #rounds
        .label("work")
        .op(0xE596_2000) // LDR r2, [r6]
        .op(0xE282_2001) // ADD r2, r2, #1
        .op(0xE586_2000) // STR r2, [r6]
        .op(0xE586_4004) // STR r4, [r6, #4]
        .op(0xE255_5001) // SUBS r5, r5, #1
        .b(0x1A, "work")
        .op(0xE1D7_40B0) // LDRH r4, [r7]
        .b(0xEA, "poll");
    let mut c = Vec::new();
    work(&mut c, 50);
    again(&mut c);
    let mut n = build_with(&a.done(), &[], [&c, &c]);
    n.fab_mut().d.nor.nor.cfg.t_program = takes;
    assert!(n.set_speed(MCU_WAIT, false));
    n
}

/// The lead goes on beside the busy chip, one DSP awake or both, the MCU's reads of its status kept in it, and ends at the
/// chip's edge; set back past such a read or not, every section is the steps' one by one.
#[test]
fn a_lead_beside_the_busy_chip_keeps_its_edge_and_its_status_reads() {
    use ngfxe_part_mem::nor::die::op;
    for (both, enabled, back, direct) in [
        (false, true, false, false),
        (false, true, true, false),
        (false, true, false, true),
        (false, false, false, false),
        (true, true, false, false),
        (true, true, true, false),
        (true, false, false, false),
    ] {
        let who = format!("both {both}, enabled {enabled}, back {back}, direct {direct}");
        let mut slow = programming_node(both, 16, 5001);
        let mut fast = programming_node(both, 16, 5001);
        assert!(fast.set_speed(MCU_LEAD_BUSY_CHIP, enabled));
        assert!(fast.set_speed(MCU_LEAD_BACK, back));
        assert!(fast.set_speed(MCU_LEAD_DIRECT_STEP, direct));
        let mut lines = [Vec::new(), Vec::new()];
        run(&mut slow, 2001, &mut lines[0]);
        run_beside(&mut fast, 2001, &mut lines[1]);
        let d = &slow.fab().d.nor.nor;
        assert_eq!((d.op, d.n_program), (op::PROGRAM, 1));
        let edge = d.busy_until;
        assert!(edge > 2001);
        let stats = fast.mcu_lead_stats();
        // 1,963 to 1,965 of the 2,001 steps, 8 reads
        assert_eq!(
            [stats.steps > 1_000, stats.devices[5] > 0, stats.both_steps > 1_000],
            [enabled, enabled, enabled && both],
            "{who}: {stats:?}"
        );
        assert_eq!(stats.xlat_runs, 0);
        for p in [2001, edge - 1, edge, edge + 1, edge + 2001] {
            run(&mut slow, p, &mut lines[0]);
            run_beside(&mut fast, p, &mut lines[1]);
            assert_eq!(lines[0], lines[1]);
            for (want, got) in state(&mut slow).iter().zip(state(&mut fast)) {
                assert!(*want == got, "section {} at {p}, {who}", want.0);
            }
        }
        assert_eq!(fast.fab().d.nor.nor.op, op::NONE);
        assert_eq!(fast.core().gpr(4), 0x5A);
    }
}

/// In each state of the busy chip the lead goes on, and every section is the steps' one by one; where a bank answers its
/// identifier, whose reads are reported, none starts.
#[test]
fn a_lead_beside_the_busy_chip_in_each_of_its_states() {
    use ngfxe_part_mem::nor::die::{fault, mode, op, pend};
    for case in [
        "plain",
        "suspend",
        "failure",
        "fault",
        "unlock",
        "command",
        "status",
        "erase",
        "identifier",
        "bank",
    ] {
        let mut nodes = [false, true].map(|lead| {
            let mut n = programming_node(false, 16, 5001);
            let mut lines = Vec::new();
            run(&mut n, 2001, &mut lines);
            let d = &mut n.fab_mut().d.nor.nor;
            assert_eq!(d.op, op::PROGRAM);
            match case {
                "plain" => {}
                "suspend" => d.suspended = true,
                "failure" => d.op_failed = true,
                "fault" => d.fault = fault::ERASE,
                "unlock" => d.unlock = 1,
                "command" => d.pending = pend::AMD_PROGRAM,
                "status" => d.mode = mode::STATUS,
                "erase" => d.op = op::ERASE,
                "identifier" => d.mode = mode::ID,
                "bank" => d.bank_modes = u64::from(mode::ID),
                _ => unreachable!(),
            }
            let before = n.mcu_lead_stats();
            if lead {
                run_beside(&mut n, 2401, &mut lines);
            } else {
                run(&mut n, 2401, &mut lines);
            }
            let after = n.mcu_lead_stats();
            let leads = lead && !matches!(case, "identifier" | "bank");
            assert_eq!(after.steps > before.steps, leads, "{case}: {after:?}");
            assert_eq!(after.no[3] > before.no[3], lead && !leads, "{case}: {after:?}");
            (state(&mut n), lines)
        });
        let (got, lines) = nodes[1].clone();
        let (want, said) = core::mem::take(&mut nodes[0]);
        assert_eq!(said, lines, "{case}");
        for (w, g) in want.iter().zip(got) {
            assert!(*w == g, "{case}: section {}", w.0);
        }
    }
}

/// The poll detector's line of a site belongs to the step of the read that brings it: the lead leaves that read to the
/// step by step run, one DSP awake or both.
#[test]
fn a_lead_beside_the_busy_chip_leaves_the_poll_detector_its_line() {
    for both in [false, true] {
        let mut slow = programming_node(both, 1, 60_001);
        let mut fast = programming_node(both, 1, 60_001);
        let mut lines = [Vec::new(), Vec::new()];
        for p in [2_001, 20_011, 40_009, 59_999] {
            run(&mut slow, p, &mut lines[0]);
            run_beside(&mut fast, p, &mut lines[1]);
            assert_eq!(lines[0], lines[1], "the lines by step {p}, both {both}");
            for (want, got) in state(&mut slow).iter().zip(state(&mut fast)) {
                assert!(*want == got, "section {} at {p}, both {both}", want.0);
            }
        }
        assert_eq!(fast.fab().obs.poll.n_d1, 1, "the site said, both {both}");
        let stats = fast.mcu_lead_stats();
        // 59,961 or 59,962 of the 59,999 steps, 3,197 reads
        assert!(
            stats.steps > 30_000 && stats.devices[5] > 1_000,
            "both {both}: {stats:?}"
        );
    }
}

/// A timer read or a trace write can stop a lead. Take the step that contains it in the usual order. The leads run over
/// one DSP or, with `both`, over the two; each has a test of its own, like [`private_reads_beside`]'s.
fn a_refused_access_beside(both: bool) {
    let (c, a) = (dsp_beside(), counting(13, 0x1001, 0x1000));
    let code = mcu_beside_with(40, both, true, false);
    for xlat in [false, true] {
        let programs = [c.as_slice(), a.as_slice()];
        let off: &[&str] = if xlat { &[] } else { &[MCU_LEAD_XLAT] };
        let [old, _, _] = lead_same_switched(&code, programs, xlat, &[], off);
        let baseline = old.mcu_lead_stats();
        let [new, back, _] = lead_same_switched(&code, programs, xlat, &[MCU_LEAD_DIRECT_STEP], off);
        let actual = new.mcu_lead_stats();
        assert_eq!(actual.xlat_runs > 0, xlat);
        assert!(
            actual.empty < baseline.empty,
            "both {both}, xlat {xlat}: {baseline:?} {actual:?}"
        );
        assert_eq!(actual.both_leads > 0, both);
        assert!(back.mcu_lead_stats().dropped > 0);
    }
}

/// [`a_refused_access_beside`] one DSP.
#[test]
fn a_refused_access_needs_no_second_lead() {
    a_refused_access_beside(false);
}

/// [`a_refused_access_beside`] both DSPs.
#[test]
fn a_refused_access_beside_both_dsps_needs_no_second_lead() {
    a_refused_access_beside(true);
}

/// The MCU at its quiet device accesses beside the C-DSP (with `both` the A-DSP released too), plain work before and
/// between them, interrupts masked: the IRQ controller's depth one deeper and read back; a byte, a word and a halfword
/// into the trace window's port 1; one shallower twice, the second a stray one; bank 1's depth; the requests, the CTSI's
/// MCU timer and the serial bus's status read; then from depth 1 the three depth registers in one store, the last of
/// which opens the line. Every fourth turn port 1's message is closed; every eighth Timer4's count is set again, its
/// request acknowledged, a transfer started on the serial bus, and a word stored where the C-DSP reads. Timer4 comes
/// round sooner, so for part of the time a request stands and the writes that open and shut the line move it. r5 counts
/// the turns.
fn mcu_at_devices(both: bool) -> Vec<u32> {
    let mut a = Asm::default();
    let release: &[(u32, u32)] = if both {
        &[(0x0C30_5504, 0x0400), (0x0C34_5504, 0x0400), (CTSI + 2, 0x0401)]
    } else {
        &[(0x0C30_5504, 0x0400), (CTSI + 2, 0x0001)]
    };
    for &(at, v) in release {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    let trace = TRACE_BASE;
    a.lit(0, sdram() + WINDOW_AT + 0x100)
        .lit(2, sdram() + 0x1000)
        .lit(3, timer::base(timer::TICK))
        .lit(4, icv::IRQ_BASE)
        .lit(6, 0x80) // Timer4's bit of bank 0
        .lit(8, trace + TRACE_STRIDE * u32::from(CMD_PORT))
        .lit(9, trace + TRACE_STRIDE)
        .lit(10, TICK)
        .lit(11, icv::IRQ_BASE + icv::reg::FORBID)
        .lit(13, UIF)
        .op(0xE3A0_100F) // MOV r1, #15
        .op(0xE1CD_12B0) // STRH r1, [r13, #0x20]: CBDLR, transfers of 16 bits
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE3A0_C000) // MOV r12, #0
        .op(0xE584_6008) // STR r6, [r4, #8]: enabled
        .op(0xE583_A010) // STR r10, [r3, #0x10]: the count
        .op(0xE583_1004) // STR r1, [r3, #4]: it runs
        .label("turn");
    let work = |a: &mut Asm, name: &'static str| {
        a.op(0xE3A0_E00C) // MOV r14, #12
            .label(name)
            .op(0xE592_7000) // LDR r7, [r2]
            .op(0xE287_7001) // ADD r7, r7, #1
            .op(0xE582_7000) // STR r7, [r2]
            .op(0xE25E_E001) // SUBS r14, r14, #1
            .b(0x1A, name);
    };
    work(&mut a, "first");
    a.op(0xE1DD_72B2) // LDRH r7, [r13, #0x22]: the serial bus's status
        .op(0xE582_7018) // STR r7, [r2, #24]
        .op(0xE584_1020) // STR r1, [r4, #0x20]: FORBID
        .op(0xE594_7028) // LDR r7, [r4, #0x28]: NESTCOUNT
        .op(0xE582_7008) // STR r7, [r2, #8]
        .op(0xE5C9_5000); // STRB r5, [r9]: port 1
    work(&mut a, "second");
    a.op(0xE589_5000) // STR r5, [r9]
        .op(0xE1C9_50B0) // STRH r5, [r9]
        .op(0xE584_1024) // STR r1, [r4, #0x24]: PERMIT
        .op(0xE584_1024) // again, a stray one
        .op(0xE584_1060) // STR r1, [r4, #0x60]: bank 1's FORBID
        .op(0xE594_7010) // LDR r7, [r4, #0x10]: ATTN
        .op(0xE582_700C); // STR r7, [r2, #12]
    for off in [ctsi::MTPCR, ctsi::MTPLR, ctsi::MTCR] {
        a.lit(7, CTSI + off)
            .op(0xE1D7_70B0) // LDRH r7, [r7]: the MCU timer
            .op(0xE5A2_7010); // STR r7, [r2, #16]!
    }
    a.op(0xE242_2030) // SUB r2, r2, #48
        .op(0xE1DD_72B2) // LDRH r7, [r13, #0x22]: the serial bus's status
        .op(0xE582_7010); // STR r7, [r2, #16]
    work(&mut a, "third");
    a.op(0xE584_1020) // STR r1, [r4, #0x20]: FORBID
        .op(0xE88B_100A) // STMIA r11, {r1, r3, r12}: FORBID, PERMIT, NESTCOUNT 0
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE315_0003) // TST r5, #3
        .op(0x05C8_1000) // STRBEQ r1, [r8]: OSMOCMD, port 1 closed
        .op(0xE315_0007) // TST r5, #7
        .op(0x0583_A010) // STREQ r10, [r3, #0x10]: the count again
        .op(0x0584_6010) // STREQ r6, [r4, #0x10]: ATTN acknowledged
        .op(0x0580_5000) // STREQ r5, [r0]
        .op(0x03A0_7E12) // MOVEQ r7, #0x120: a read of the power chip's register 0
        .op(0x01CD_72B2) // STRHEQ r7, [r13, #0x22]: started
        .b(0xEA, "turn");
    a.done()
}

/// The MCU at its quiet device accesses ([`mcu_at_devices`]) beside the C-DSP, or both DSPs, with those accesses kept in
/// its leads (`mcu-lead.quiet-devices`) and the switches `off` off, the trace window printing its messages where
/// `prints`: [`lead_same_built`].
fn devices_kept(both: bool, xlat: bool, prints: bool, kept: bool, off: &[&str]) -> [TikuNode; 3] {
    let code = mcu_at_devices(both);
    let (c, a) = (dsp_beside(), counting(13, 0x1001, 0x1000));
    let built = || {
        let mut n = build_with(&code, &[], [&c, &a]);
        n.fab_mut().d.osmo.as_mut().unwrap().print = prints;
        n
    };
    let mut off = off.to_vec();
    if !kept {
        off.push(MCU_LEAD_QUIET_DEVICES);
    }
    lead_same_built(&built, xlat, &[], &off)
}

/// The MCU's quiet device accesses in its leads beside the C-DSP, or both DSPs: each kind kept, the leads fewer and
/// longer, every section and line the steps' at every point, whether a lead is set back past them or not, interpreted and
/// translated, the trace window printing in the one that `prints` says.
fn the_quiet_device_accesses_are_kept(both: bool, prints: [bool; 2]) {
    let [without, ..] = devices_kept(both, false, false, false, &[]);
    let old = without.mcu_lead_stats();
    assert_eq!(old.devices, [0; 6], "off");
    for (xlat, prints) in [false, true].into_iter().zip(prints) {
        let what = format!("both {both}, xlat {xlat}, prints {prints}");
        let [on, back, _] = devices_kept(both, xlat, prints, true, &[]);
        let s = on.mcu_lead_stats();
        assert!(on.core().gpr(5) > 40, "{what}: {} turns", on.core().gpr(5));
        assert!(s.devices[..5].iter().all(|&n| n > 40), "{what}: {s:?}");
        assert!(s.refused[0] < old.refused[0] / 2, "{what}: {s:?}, without {old:?}");
        assert!(s.refused[0] > 10, "a line that moves is refused, {what}: {s:?}");
        assert!(s.steps > old.steps, "{what}: {s:?}, without {old:?}");
        assert!(back.mcu_lead_stats().dropped > 100, "{what}");
        let d = &on.fab().d;
        assert!(d.icv.n_stray_permits > 10 && d.icv.nest[1] > 40, "{what}: {:?}", d.icv);
        assert!(d.osmo.as_ref().unwrap().n_messages > 10, "{what}");
        assert!(d.uif.cbus.n_busy_polls > 4, "{what}: {}", d.uif.cbus.n_busy_polls);
    }
}

#[test]
fn the_lead_beside_the_c_dsp_keeps_the_quiet_device_accesses() {
    the_quiet_device_accesses_are_kept(false, [false, true]);
}

#[test]
fn the_lead_beside_both_dsps_keeps_the_quiet_device_accesses() {
    the_quiet_device_accesses_are_kept(true, [true, false]);
}

/// Each row of the MCU's quiet accesses that is off leaves its own refused in the leads.
#[test]
fn a_quiet_row_that_is_off_is_not_kept_in_a_lead() {
    let rows = [
        "mcu-quiet.icv",
        "mcu-quiet.icv-nest",
        "mcu-quiet.osmo",
        "mcu-quiet.ctsi",
        "mcu-quiet.cbus",
    ];
    for (k, row) in rows.into_iter().enumerate() {
        let [on, ..] = devices_kept(false, false, false, true, &[row]);
        let n = on.mcu_lead_stats().devices;
        for (i, &n) in n[..5].iter().enumerate() {
            assert_eq!(n == 0, i == k, "{row} off, kind {i}: {n}");
        }
    }
}

/// The MCU and the C-DSP side by side: most of the steps in leads, each kind of end met.
#[test]
fn the_mcu_s_lead_ends_where_the_steps_do() {
    let (code, c) = (mcu_beside(40, false), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let [on, back, _] = lead_same(&code, [&c, &a]);
    let last = *POINTS.last().unwrap();
    assert!(on.core().gpr(5) > 20, "{} turns", on.core().gpr(5));
    let (s, b) = (on.mcu_lead_stats(), back.mcu_lead_stats());
    assert!(s.leads > 100 && s.steps > last / 4, "{s:?}");
    assert!(s.refused[0] > 0 && s.refused[1] > 0 && s.set_back > 0, "{s:?}");
    assert!(b.leads > 100, "{b:?}");
    let runs = on.fab().ends.runs[0][ngfxe_node_tiku::run_ends::End::Lead as usize];
    assert!(runs > 100, "{runs} of the C-DSP's runs at a lead's end");
}

/// The C-DSP posts mail to the idle A-DSP inside the MCU's leads: the A-DSP wakes and runs in the step the mail is
/// posted, as in the steps one by one.
#[test]
fn the_mcu_s_lead_wakes_the_other_dsp_in_its_step() {
    let cursor = SHARED + DSPS.cursors;
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 50);
        put(&mut c, cursor, head);
        put(&mut c, SHARED + 0x80, head);
        work(&mut c, 30);
        port(&mut c, 0x4094, 1); // CTSIIIDR9 bit 0, the source: its line down again
    }
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    work(&mut a, 10);
    again(&mut a);
    let [on, ..] = lead_same(&mcu_beside(40, true), [&c, &a]);
    let s = on.mcu_lead_stats();
    assert!(s.leads > 100, "{s:?}");
    assert!(
        on.fab().d.dsps_mail[0].n_in > 4,
        "the mail's line rose: {:?}",
        on.fab().d.dsps_mail
    );
    let g = on.dsp_agents().unwrap();
    assert!(g[1].agent.stats().wakes > 4, "the A-DSP woke: {:?}", g[1].agent.stats());
}

/// The spin beside the C-DSP ([`spinning_mcu`]), its clock switch after `pad` instructions, with the MCU's lead on beside
/// the waiting rule (and every lead set back a step short with `back`), against the lead and the rule off: `Some` with
/// the first lines or section that differ, and the leads' counts.
fn led_spin(pad: usize, back: bool, points: &[u64]) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    led_spin_with(pad, back, false, points)
}

/// [`led_spin`], with `xlat` the lead running the MCU's translated blocks in it ([`MCU_LEAD_XLAT`]).
fn led_spin_with(
    pad: usize,
    back: bool,
    xlat: bool,
    points: &[u64],
) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    let (code, extra) = spinning_mcu(pad);
    let c = mailing_cdsp();
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let mut plain = build_with(&code, &extra, [&c, &a]);
    assert!(plain.set_speed(MCU_WAIT, false));
    let mut led = build_with(&code, &extra, [&c, &a]);
    assert!(led.set_speed(MCU_LEAD, true) && (!back || led.set_speed(MCU_LEAD_BACK, true)));
    if xlat {
        led.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
        assert!(led.set_speed(MCU_LEAD_XLAT, true));
    }
    let (mut said, mut says) = (Vec::new(), Vec::new());
    for &p in points {
        run_beside(&mut plain, p, &mut said);
        run_beside(&mut led, p, &mut says);
        if said != says {
            return (Some(format!("the lines by step {p}")), led.mcu_lead_stats());
        }
        for (w, g) in state(&mut plain).iter().zip(state(&mut led)) {
            if *w != g {
                return (Some(format!("section {} at step {p}", w.0)), led.mcu_lead_stats());
            }
        }
    }
    (None, led.mcu_lead_stats())
}

/// The spin with the MCU's lead on beside the waiting rule, its clock switch at four moments (on the PLL the row edge
/// decides at about half of them, [`the_mcu_s_spin_is_virtual_beside_a_working_dsp`]): every section and line the lead
/// and the rule off's at every point, every lead set back a step short too.
#[test]
fn the_mcu_s_lead_beside_the_spin_at_each_switch_moment() {
    const AT: [u64; 5] = [3_001, 20_011, 45_007, 80_021, 120_001];
    for pad in 0..4 {
        for back in [false, true] {
            let (d, s) = led_spin(pad, back, &AT);
            assert_eq!(d, None, "the clock switched after {pad}, set back {back}: {s:?}");
            assert!(s.leads > 10, "the clock switched after {pad}, set back {back}: {s:?}");
        }
    }
}

/// The loop is recorded while the DSP sleeps. The interrupt releases it and changes a register the loop
/// preserves. Returning to the same instruction can no longer make the MCU virtual with that recording.
#[test]
fn a_stale_wait_loop_does_not_end_the_lead() {
    let (code, extra) = spin_on_release(0, true, false);
    let mut c = Vec::new();
    work(&mut c, 40);
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let make = || build_with(&code, &extra, [&c, &a]);
    let mut plain = make();
    assert!(plain.set_speed(MCU_WAIT, false) && plain.set_speed(MCU_LEAD, false));
    let mut old = make();
    assert!(old.set_speed(MCU_LEAD_WAIT_CHECK, false));
    let mut checked = make();
    assert!(checked.set_speed(MCU_LEAD_WAIT_CHECK, true));
    let mut back = make();
    assert!(back.set_speed(MCU_LEAD_WAIT_CHECK, true) && back.set_speed(MCU_LEAD_BACK, true));
    let mut lines = Vec::new();
    for p in [3_001, 5_003, 7_007, 12_011, 20_011] {
        lines.clear();
        run_beside(&mut plain, p, &mut lines);
        let reference = state(&mut plain);
        for n in [&mut old, &mut checked, &mut back] {
            let mut actual = Vec::new();
            run_beside(n, p, &mut actual);
            assert_eq!(actual, lines, "lines at step {p}");
            for (want, got) in reference.iter().zip(state(n)) {
                assert!(*want == got, "section {} at step {p}", want.0);
            }
        }
    }
    let (before, after) = (old.mcu_lead_stats(), checked.mcu_lead_stats());
    assert!(
        old.mcu_wait_stats().confirmed > 0 && before.refused[3] > 0,
        "{before:?}"
    );
    assert!(
        after.refused[3] < before.refused[3] && after.steps > before.steps,
        "the stale head should let the MCU run on: {before:?} -> {after:?}"
    );
}

/// [`the_mcu_s_lead_ends_where_the_steps_do`] with the MCU's part of each lead translated where it can: the same at
/// every point, on, set back always, and beside the waiting rule; blocks ran in the leads and marked their step tops.
#[test]
fn the_mcu_s_translated_lead_ends_where_the_steps_do() {
    let (code, c) = (mcu_beside(40, false), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let [on, back, both] = lead_same_with(&code, [&c, &a], true, &[]);
    for (who, n) in [("on", &on), ("set back", &back), ("beside the rule", &both)] {
        let s = n.mcu_lead_stats();
        assert!(
            s.leads > 100 && s.xlat_runs > 100 && s.xlat_writes > 100,
            "{who}: {s:?}"
        );
        assert!(
            s.xlat_insns * 2 > s.insns,
            "{who}: most of the leads' instructions translated: {s:?}"
        );
    }
    assert!(on.mcu_lead_stats().set_back > 0, "{:?}", on.mcu_lead_stats());
}

/// The spin beside the C-DSP with the MCU's part of each lead translated, at each switch moment, set back or not:
/// every section and line the lead and the rule off's.
#[test]
fn the_mcu_s_translated_lead_beside_the_spin_at_each_switch_moment() {
    const AT: [u64; 5] = [3_001, 20_011, 45_007, 80_021, 120_001];
    for pad in 0..4 {
        for back in [false, true] {
            let (d, s) = led_spin_with(pad, back, true, &AT);
            assert_eq!(d, None, "the clock switched after {pad}, set back {back}: {s:?}");
            assert!(
                s.leads > 10 && s.xlat_runs > 1_000 && s.xlat_insns * 2 > s.insns,
                "the clock switched after {pad}, set back {back}: {s:?}"
            );
        }
    }
}

/// The lockstep over leads: with the MCU's translator checking, each lead whose MCU part ran blocks is run again
/// interpreted and compared (how it ended, its marks taken from the core, its end, the bytes written), and each set-back
/// to a top inside a translated run runs the MCU again from the run's start and is compared with the interpreted run's
/// mark: none differs, every lead set back or not, and every section is the reference's at every point. So with the quiet
/// device accesses kept.
#[test]
fn the_lockstep_checks_each_translated_lead() {
    for (code, c, devices) in [
        (mcu_beside(40, false), dsp_beside(), false),
        (mcu_reading(true), dsp_writing(), false),
        (mcu_at_devices(false), dsp_beside(), true),
    ] {
        let mut a = Vec::new();
        idle(&mut a);
        again(&mut a);
        let programs = [c.as_slice(), a.as_slice()];
        for back in [false, true] {
            let mut slow = build_with(&code, &[], programs);
            assert!(slow.set_speed(MCU_WAIT, false));
            let mut lock = build_with(&code, &[], programs);
            assert!(lock.set_speed(MCU_WAIT, false) && lock.set_speed(MCU_LEAD, true));
            assert!(!back || lock.set_speed(MCU_LEAD_BACK, true));
            lock.set_mcu_xlat_with(McuXlatMode::Check, SOON).unwrap();
            assert!(lock.set_speed(MCU_LEAD_XLAT, true) && lock.set_speed(MCU_LEAD_QUIET_DEVICES, devices));
            let mut lines = [Vec::new(), Vec::new()];
            for &p in &POINTS {
                run(&mut slow, p, &mut lines[0]);
                run_beside(&mut lock, p, &mut lines[1]);
                assert_eq!(lines[0], lines[1], "the lines by step {p}");
                for (w, g) in state(&mut slow).iter().zip(state(&mut lock)) {
                    assert!(*w == g, "section {} differs at step {p}", w.0);
                }
            }
            let s = lock.mcu_lead_stats();
            assert!(
                s.checks.0 > s.leads / 2 && s.reruns > 100 && s.checks.1 == 0,
                "set back always {back}: {s:?}\n{}",
                lock.mcu_lead_lines().join("\n")
            );
            assert!(!devices || s.devices[..5].iter().all(|&n| n > 40), "{s:?}");
            // the lockstep's verdict counts the leads' checks
            assert_eq!(lock.mcu_xlat_checks(), Some((s.checks.0, 0)));
        }
    }
}

/// A refused fill at the index of a live window entry: the MCU stores into the window every fourth turn ([`mcu_beside`])
/// and a byte to the trace window every turn, a device whose page (`0x0C40_0000`) takes the TLB entry of the window's
/// first page (`0x0A40_0000`) and which the TLB never holds. The run that leaves at the trace store fills nothing, so
/// the entry there stays the window's: every lead's run sees it masked, lazily or not (`mcu-lead.mask-check`: no run's
/// TLB differs from the one with no masking, the window's writes masked in the leads'), and every section and line is
/// the steps' one by one at every point.
#[test]
fn a_refused_fill_leaves_the_window_s_entry_masked_for_the_leads() {
    let (code, c) = (mcu_beside_with(40, false, true, false), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    for lazy in [true, false] {
        let off: &[&str] = if lazy { &[] } else { &[MCU_LEAD_LAZY_MASK] };
        let nodes = lead_same_switched(&code, [&c, &a], true, &[MCU_LEAD_MASK_CHECK], off);
        for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
            let m = n.mcu_xlat_mask().unwrap();
            assert!(
                m.lead_checked > 100 && m.differ == 0,
                "{who}, lazy {lazy}: {m:?}\n{}",
                n.mcu_xlat_report().unwrap_or_default()
            );
        }
    }
}

/// The window's writes in the lead's translated runs ([`MCU_LEAD_LAZY_MASK`]): masked as a lead's run starts and left
/// masked across the lead's runs (put back around each with the switch off), every run's TLB checked against the TLB
/// with no masking (`mcu-lead.mask-check`, the masking turned at random between runs): none differs, and every section
/// and line is the steps' one by one at every point. The MCU stores into the window every fourth turn, and with the
/// regime moved every turn (the domains and the table's base written again, the TLB invalidated) the TLB empties while
/// the writes are masked. The lead's runs alone touch the masked writes: the interpreter's stores the leads refuse, the
/// C-DSP's into the window and every section read at the points go past this TLB, and come out the steps' own.
#[test]
fn the_window_s_writes_are_masked_in_the_lead_s_runs_alone() {
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    for regimes in [false, true] {
        let (code, c) = (mcu_beside_with(40, false, false, regimes), dsp_beside());
        for (lazy, check) in [(true, "mcu-lead.mask-check.7"), (false, "mcu-lead.mask-check.11")] {
            let off: &[&str] = if lazy { &[] } else { &[MCU_LEAD_LAZY_MASK] };
            let nodes = lead_same_switched(&code, [&c, &a], true, &[check], off);
            for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
                let (m, s) = (n.mcu_xlat_mask().unwrap(), n.mcu_lead_stats());
                let report = n.mcu_xlat_report().unwrap_or_default();
                assert!(
                    m.lead_checked > 100 && m.differ == 0 && m.entries > 0,
                    "{who}, lazy {lazy}, regimes {regimes}: {m:?}\n{report}"
                );
                assert!(s.xlat_runs > 100 && s.xlat_writes > 100, "{who}: {s:?}");
            }
        }
    }
}

/// The step tops a translated run crosses in a lead take one mark for them all: fewer than two marks for three tops here,
/// where a mark for each would be as many. A lead set back a step short finds each top's count in them.
#[test]
fn a_translated_run_s_step_tops_take_one_mark() {
    let (code, c) = (mcu_beside(40, false), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let nodes = lead_same_switched(&code, [&c, &a], true, &[], &[]);
    for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
        let s = n.mcu_lead_stats();
        assert!(s.marks > 1_000 && s.marks * 3 < s.tops * 2, "{who}: {s:?}");
    }
    assert!(nodes[1].mcu_lead_stats().reruns > 100);
}

/// Lazily, the window's writes are masked once for many of the lead's runs, not around each: masked far fewer times
/// than the leads ran blocks, where with the switch off they are masked at every run. The window's entries are masked
/// as the writes are (none yet at the first lead here) or as they are filled while masked.
#[test]
fn the_window_s_writes_stay_masked_across_the_lead_s_runs() {
    let (code, c) = (mcu_beside(40, false), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let [lazy, ..] = lead_same_switched(&code, [&c, &a], true, &[], &[]);
    let [each, ..] = lead_same_switched(&code, [&c, &a], true, &[], &[MCU_LEAD_LAZY_MASK]);
    let (m, s) = (lazy.mcu_xlat_mask().unwrap(), lazy.mcu_lead_stats());
    assert!(
        s.xlat_runs > 100 && m.entries + m.masked_fills > 0 && m.masks * 10 < s.xlat_runs,
        "lazily: {m:?} {s:?}"
    );
    let (m, s) = (each.mcu_xlat_mask().unwrap(), each.mcu_lead_stats());
    assert!(m.masks == s.xlat_runs && m.unmasks == m.masks, "each run: {m:?} {s:?}");
}

/// The spin beside the C-DSP held and released in turns, the MCU's part of each lead translated, the waiting rule off:
/// translated runs outside the leads too (the C-DSP held), each putting the window's writes back. With the masking
/// checked (lazily or not): `Some` where a section or a line differs from the lead off's at a point; the masking's counts.
fn spin_masked(lazy: bool, check: &str) -> (Option<String>, ngfxe_node_tiku::mcu_xlat::MaskStats) {
    const AT: [u64; 5] = [3_001, 20_011, 45_007, 80_021, 120_001];
    let (code, extra) = spinning_mcu(0);
    let c = mailing_cdsp();
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let mut plain = build_with(&code, &extra, [&c, &a]);
    assert!(plain.set_speed(MCU_WAIT, false));
    let mut led = build_with(&code, &extra, [&c, &a]);
    assert!(led.set_speed(MCU_WAIT, false) && led.set_speed(MCU_LEAD, true));
    led.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
    assert!(
        led.set_speed(MCU_LEAD_XLAT, true) && led.set_speed(MCU_LEAD_LAZY_MASK, lazy) && led.set_speed(check, true)
    );
    let (mut said, mut says) = (Vec::new(), Vec::new());
    for &p in &AT {
        run_beside(&mut plain, p, &mut said);
        run_beside(&mut led, p, &mut says);
        if said != says {
            return (Some(format!("the lines by step {p}")), led.mcu_xlat_mask().unwrap());
        }
        for (w, g) in state(&mut plain).iter().zip(state(&mut led)) {
            if *w != g {
                return (
                    Some(format!("section {} at step {p}", w.0)),
                    led.mcu_xlat_mask().unwrap(),
                );
            }
        }
    }
    (None, led.mcu_xlat_mask().unwrap())
}

/// [`spin_masked`] lazily and not: the same as the lead off's at every point, the runs outside the leads seeing the
/// writes put back and the leads' masked (none differs), and lazily the writes put back between them.
#[test]
fn the_runs_outside_the_lead_write_through_the_window_s_entries() {
    for (lazy, check) in [(true, "mcu-lead.mask-check.3"), (false, "mcu-lead.mask-check.5")] {
        let (d, m) = spin_masked(lazy, check);
        assert!(d.is_none(), "lazy {lazy}: {d:?} {m:?}");
        assert!(
            m.lead_checked > 0 && m.checked > m.lead_checked && m.differ == 0 && m.entries > 0,
            "lazy {lazy}: {m:?}"
        );
        assert!(!lazy || m.unmasks > 0, "{m:?}");
    }
}

/// The lockstep over the leads (the translator checking) with the window's writes masked lazily and checked, the regime
/// moved and a byte stored to the trace window every turn: no lead and no run's TLB differs, and every section is the
/// reference's at every point.
#[test]
fn the_lockstep_checks_the_leads_with_the_window_masked_lazily() {
    let (code, c) = (mcu_beside_with(40, false, true, true), dsp_beside());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let programs = [c.as_slice(), a.as_slice()];
    let mut slow = build_with(&code, &[], programs);
    assert!(slow.set_speed(MCU_WAIT, false));
    let mut lock = build_with(&code, &[], programs);
    assert!(lock.set_speed(MCU_WAIT, false) && lock.set_speed(MCU_LEAD, true));
    lock.set_mcu_xlat_with(McuXlatMode::Check, SOON).unwrap();
    assert!(lock.set_speed(MCU_LEAD_XLAT, true) && lock.set_speed("mcu-lead.mask-check.13", true));
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut lock, p, &mut lines[1]);
        assert_eq!(lines[0], lines[1], "the lines by step {p}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut lock)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    let (s, m) = (lock.mcu_lead_stats(), lock.mcu_xlat_mask().unwrap());
    assert!(s.checks.0 > 100 && s.checks.1 == 0, "{s:?}");
    assert!(m.lead_checked > 100 && m.differ == 0 && m.entries > 0, "{m:?}");
}

/// The MCU beside the C-DSP reading the word the C-DSP writes, over and over: it releases the C-DSP alone, then loops
/// reading the word through the DSPs' window, adding it to r6 and storing r6 away from the window; with `write` it also
/// writes its count over the same word every 64th turn. r5 counts the turns.
fn mcu_reading(write: bool) -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(2, sd + 0x1000)
        .lit(11, sd + WINDOW_AT + 2 * WRITTEN)
        .label("turn")
        .op(0xE59B_A000) // LDR r10, [r11]: the word the C-DSP writes
        .op(0xE086_600A) // ADD r6, r6, r10
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE285_5001); // ADD r5, r5, #1
    if write {
        a.op(0xE315_003F) // TST r5, #63
            .op(0x058B_5000); // STREQ r5, [r11]: the same word
    }
    a.b(0xEA, "turn");
    a.done()
}

/// The C-DSP writing two values in turn over the word the MCU reads ([`mcu_reading`]), work between.
fn dsp_writing() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 12);
    put(&mut c, WINDOW_WORD + WRITTEN, 0x1111);
    work(&mut c, 9);
    put(&mut c, WINDOW_WORD + WRITTEN, 0x2222);
    again(&mut c);
    c
}

/// [`mcu_reading`] beside [`dsp_writing`] against the steps one by one, with the MCU's lead translated and `with` on:
/// `Some` with the first lines or section that differ, and the leads' counts.
fn reading_led(write: bool, with: &[&str]) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    reading_led_in(McuXlatMode::On, write, with)
}

/// [`reading_led`] with the MCU's translator in `mode` (checking: the lockstep over the leads).
fn reading_led_in(
    mode: McuXlatMode,
    write: bool,
    with: &[&str],
) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    led_beside_in(mode, &mcu_reading(write), &dsp_writing(), with, &|_| {})
}

/// The MCU's `code` beside the C-DSP's `c` (the A-DSP idle) against the steps one by one, with the MCU's lead translated,
/// `with` on and `fix` applied to both nodes: `Some` with the first lines or section that differ, and the leads' counts.
fn led_beside(
    code: &[u32],
    c: &[u8],
    with: &[&str],
    fix: &dyn Fn(&mut TikuNode),
) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    led_beside_in(McuXlatMode::On, code, c, with, fix)
}

/// The MCU's writes into the DSPs' window refused in its leads, as before [`MCU_LEAD_WINDOW_WRITES`], whatever the node's
/// default.
fn window_writes_off(n: &mut TikuNode) {
    assert!(n.set_speed(MCU_LEAD_WINDOW_WRITES, false));
}

/// [`reading_led`] with the MCU's window writes refused ([`window_writes_off`]).
fn reading_led_off(write: bool) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    led_beside_in(
        McuXlatMode::On,
        &mcu_reading(write),
        &dsp_writing(),
        &[],
        &window_writes_off,
    )
}

/// [`led_beside`] with the MCU's translator in `mode`.
fn led_beside_in(
    mode: McuXlatMode,
    code: &[u32],
    c: &[u8],
    with: &[&str],
    fix: &dyn Fn(&mut TikuNode),
) -> (Option<String>, ngfxe_node_tiku::mcu_lead::McuLeadStats) {
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let programs = [c, a.as_slice()];
    let mut slow = build_with(code, &[], programs);
    assert!(slow.set_speed(MCU_WAIT, false));
    fix(&mut slow);
    let mut led = build_with(code, &[], programs);
    assert!(led.set_speed(MCU_WAIT, false) && led.set_speed(MCU_LEAD, true));
    led.set_mcu_xlat_with(mode, SOON).unwrap();
    assert!(led.set_speed(MCU_LEAD_XLAT, true));
    for w in with {
        assert!(led.set_speed(w, true));
    }
    fix(&mut led);
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut led, p, &mut lines[1]);
        if lines[0] != lines[1] {
            return (Some(format!("the lines by step {p}")), led.mcu_lead_stats());
        }
        for (w, g) in state(&mut slow).iter().zip(state(&mut led)) {
            if *w != g {
                return (Some(format!("section {} at step {p}", w.0)), led.mcu_lead_stats());
            }
        }
    }
    (None, led.mcu_lead_stats())
}

/// The heart of the translated lead's set-back: the MCU reads, every few instructions, a word the C-DSP writes, and a
/// lead's DSP part ends at its step `t` with that write (an event). Run again from a run's start to the top of `t + 1`,
/// the MCU must read in `t` what it read before the DSP wrote, as in the machine's order: so the DSP's writes the MCU can
/// read are set aside for the run and put back after it. Exact so; without the setting aside (`mcu-lead.bare`), not.
#[test]
fn a_set_back_s_run_reads_what_the_mcu_read_before_the_dsp_wrote() {
    let (d, s) = reading_led(false, &[]);
    assert_eq!(d, None, "{s:?}");
    assert!(
        s.reruns > 100 && s.set_aside > 100 && s.xlat_insns * 2 > s.insns,
        "{s:?}"
    );
    let (d, s) = reading_led(false, &[MCU_LEAD_BARE]);
    assert!(d.is_some(), "without the DSP's writes set aside the run differs: {s:?}");
}

/// The MCU and the C-DSP both writing the word: the MCU's write into the DSPs' window ends its part of a lead, refused
/// (the DSP's part could read it), so in a step both write the MCU's comes in the batch's step and the DSP's after it,
/// as in the machine's order; and the set-backs' runs between still read what the MCU read before the DSP wrote.
#[test]
fn where_the_mcu_and_the_dsp_write_the_same_word_the_dsp_s_comes_after() {
    let (d, s) = reading_led_off(true);
    assert_eq!(d, None, "{s:?}");
    assert!(s.refused[0] > 10 && s.reruns > 100 && s.set_aside > 100, "{s:?}");
}

/// The MCU's writes into the DSPs' window kept in the leads ([`MCU_LEAD_WINDOW_WRITES`]) where the MCU and the C-DSP
/// write the same word ([`where_the_mcu_and_the_dsp_write_the_same_word_the_dsp_s_comes_after`]'s programs): the MCU's
/// write no longer ends its part, and where the DSP's part writes the word in a step before the MCU's write, the
/// set-back puts the MCU's write back beneath the DSP's (the DSP's set aside first, as it came after), and a set-back's
/// run reads what was there before either. Every section and line the steps' one by one, with every lead set back a step
/// short too; the switch off keeps none.
#[test]
fn the_window_s_writes_kept_in_a_lead_go_back_beneath_the_dsp_s() {
    let (d, off) = reading_led_off(true);
    assert_eq!(d, None, "{off:?}");
    assert_eq!((off.window_kept, off.window_leads), (0, 0), "{off:?}");
    for with in [&[MCU_LEAD_WINDOW_WRITES][..], &[MCU_LEAD_WINDOW_WRITES, MCU_LEAD_BACK]] {
        let (d, s) = reading_led(true, with);
        assert_eq!(d, None, "{with:?}: {s:?}");
        assert!(
            s.window_kept > 10 && s.window_leads > 10 && s.window_pages >= s.window_leads && s.reruns > 100,
            "{with:?}: {s:?}"
        );
        assert!(s.refused[0] < off.refused[0], "fewer refusals: {with:?}: {s:?}");
    }
}

/// The lockstep over the leads (the translator checking) with the window's writes kept, where the MCU and the C-DSP
/// write the same word: a set-back is checked against the interpreted run's mark, then run again from a translated
/// run's start with the DSP's writes set aside a second time. That second setting aside puts back what lies beneath each
/// DSP write after the first set-back (the MCU's later write put back), not what lay there when the DSP wrote: so the
/// run again reads what the MCU read before either, no check differs, and every section and line is the steps' one by
/// one.
#[test]
fn the_lockstep_checks_the_leads_with_the_window_s_writes_kept() {
    let (d, s) = reading_led_in(McuXlatMode::Check, true, &[MCU_LEAD_WINDOW_WRITES]);
    assert_eq!(d, None, "{s:?}");
    assert!(
        s.checks.0 > 100 && s.checks.1 == 0 && s.window_kept > 10 && s.reruns > 10,
        "{s:?}"
    );
}

/// [`dsp_writing`], reading a word of the window the MCU never writes, in the page of the one it does, into its own RAM
/// between its two writes.
fn dsp_writing_reading() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 12);
    put(&mut c, WINDOW_WORD + WRITTEN, 0x1111);
    work(&mut c, 9);
    ins(
        &mut c,
        "1010DDDD MMMMMMMM",
        &[(b'D', 9), (b'M', ABS23)],
        Some(WINDOW_WORD + 0x40),
    );
    ins(&mut c, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(0x3004));
    put(&mut c, WINDOW_WORD + WRITTEN, 0x2222);
    again(&mut c);
    c
}

/// The window's writes kept in the leads beside a C-DSP that writes the word the MCU writes and reads one beside it
/// ([`mcu_reading`], [`dsp_writing_reading`]): every section and line the steps' one by one at every point, the leads'
/// MCU part interpreted and translated, on, set back a step short and beside the waiting rule, each keeping writes.
#[test]
fn the_window_s_writes_kept_in_the_leads_are_the_steps_own() {
    let (code, c) = (mcu_reading(true), dsp_writing_reading());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    for xlat in [false, true] {
        let nodes = lead_same_with(&code, [&c, &a], xlat, &[MCU_LEAD_WINDOW_WRITES]);
        for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
            let s = n.mcu_lead_stats();
            assert!(s.window_kept > 10 && s.window_leads > 10, "{who}, xlat {xlat}: {s:?}");
        }
    }
}

/// The MCU counting in a word of the DSPs' window, a store each turn ([`window_counting`]); the C-DSP adding the word
/// to T0 between rounds of [`work`], T0 kept in its RAM. Its stacks set first, so its code may run in blocks.
fn window_adding() -> Vec<u8> {
    let mut c = Vec::new();
    ins(&mut c, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None); // MOV #7000h, SP
    ins(&mut c, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None); // MOV #7400h, SSP
    let round = CODE + c.len() as u32;
    work(&mut c, 5);
    // ADD *(#word), T0, T0; MOV T0, *(#3000h)
    ins(
        &mut c,
        "11010110 MMMMMMMM DDDDSSSS",
        &[(b'M', ABS23), (b'D', 4), (b'S', 4)],
        Some(WINDOW_WORD + WRITTEN),
    );
    ins(&mut c, "1100SSSS MMMMMMMM", &[(b'S', 4), (b'M', ABS23)], Some(0x3000));
    c.extend_from_slice(&far(round));
    c
}

/// The MCU releasing the C-DSP, then counting in r5 and storing the count into the window's word the C-DSP adds
/// ([`window_adding`]) each turn.
fn window_counting() -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(11, sd + WINDOW_AT + 2 * WRITTEN)
        .label("turn")
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE58B_5000) // STR r5, [r11]
        .op(0xE086_6005); // ADD r6, r6, r5
    a.b(0xEA, "turn");
    a.done()
}

/// The MCU storing into the DSPs' window every turn while the C-DSP reads that word: with the MCU's window writes kept,
/// a lead's DSP part reads at its step `d` a page the MCU wrote at a later step, before, at and after its own steps, so
/// the MCU's writes after `d` are taken back first and the DSP's part ends at `d`. Every section the steps' one by one at
/// every point, interpreted and with the C-DSP's code in blocks; without the switch the writes end the MCU's part.
#[test]
fn the_dsp_reads_a_kept_window_write_only_from_its_own_step_on() {
    let (code, c) = (window_counting(), window_adding());
    let (d, s) = led_beside(&code, &c, &[], &window_writes_off);
    assert_eq!(d, None, "{s:?}");
    assert!(s.refused[0] > 100 && s.window_kept == 0, "the switch off: {s:?}");
    let (d, s) = led_beside(&code, &c, &[MCU_LEAD_WINDOW_WRITES], &|_| {});
    assert_eq!(d, None, "{s:?}");
    assert!(s.window_kept > 100 && s.window_meets[0] > 10, "{s:?}");
    let blocks = |n: &mut TikuNode| assert!(n.use_dsp_executor(0, ngfxe_xlat::exec::Safe::new(), Some(1)));
    let (d, s) = led_beside(&code, &c, &[MCU_LEAD_WINDOW_WRITES], &blocks);
    assert_eq!(d, None, "in blocks: {s:?}");
    assert!(s.window_kept > 100 && s.window_meets[0] > 10, "in blocks: {s:?}");
}

/// The census of the accesses a lead refused (the leads' report): with the MCU's window writes refused, each counts once,
/// as a window write, not again as the full access it then goes on to (only the setup's few device writes count there).
#[test]
fn a_refused_window_write_counts_once() {
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let c = window_adding();
    let mut n = build_with(&window_counting(), &[], [c.as_slice(), a.as_slice()]);
    assert!(n.set_speed(MCU_WAIT, false) && n.set_speed(MCU_LEAD, true));
    window_writes_off(&mut n);
    let mut lines = Vec::new();
    run_beside(&mut n, POINTS[1], &mut lines);
    let l = n
        .mcu_lead_lines()
        .into_iter()
        .find(|l| l.contains("the accesses refused"))
        .unwrap();
    let count = |what: &str| -> u64 {
        l.split(what)
            .nth(1)
            .and_then(|t| t.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("{what}: {l}"))
    };
    assert!(count("window writes ") > 100 && count("full writes ") < 10, "{l}");
}

/// Where the C-DSP runs code in its window onto the SDRAM ([`window_code`]): a program byte there, and its SDRAM offset.
const IN_WINDOW: u32 = 0x00C0_2000;
const IN_WINDOW_AT: u32 = WINDOW_AT + 0x2000;

/// The C-DSP's code in the window: `ADD #1, AC0` (which the MCU turns into `ADD #2, AC0` and back) between rounds of
/// [`work`], in a loop; as the window's bytes hold it, each halfword in the MCU's order.
fn window_code() -> Vec<u8> {
    let mut r = Vec::new();
    ins(&mut r, "0100000E kkkkDDDD", &[(b'k', 1), (b'D', 0)], None);
    work(&mut r, 3);
    r.extend_from_slice(&far(IN_WINDOW));
    if r.len() % 2 == 1 {
        r.push(0x20);
    }
    r.chunks(2).flat_map(|h| [h[1], h[0]]).collect()
}

/// The MCU releasing the C-DSP, then turning the immediate of the C-DSP's `ADD #k, AC0` in the window between 1 and 2,
/// a store each turn ([`window_code`]).
fn window_rewriting() -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(0, sd + IN_WINDOW_AT)
        .lit(1, 0x4010)
        .label("turn")
        .op(0xE221_1030) // EOR r1, r1, #0x30
        .op(0xE1C0_10B0) // STRH r1, [r0]
        .op(0xE285_5001); // ADD r5, r5, #1
    a.b(0xEA, "turn");
    a.done()
}

/// The C-DSP running code in its window that the MCU rewrites every turn: with the MCU's window writes kept, a lead's DSP
/// part fetches at its step `d` a page the MCU wrote at a later step, so the MCU's writes after `d` are taken back first,
/// and AC0 adds what the steps one by one fetch. Every section the steps' one by one at every point.
#[test]
fn the_dsp_fetches_a_kept_window_write_only_from_its_own_step_on() {
    let code = window_rewriting();
    let routine = window_code();
    let lay = |n: &mut TikuNode| {
        let f = n.fab_mut();
        let sdram = f.ids.sdram;
        f.stores.bytes_mut(sdram)[IN_WINDOW_AT as usize..][..routine.len()].copy_from_slice(&routine);
    };
    let c = far(IN_WINDOW);
    let (d, s) = led_beside(&code, &c, &[MCU_LEAD_WINDOW_WRITES], &lay);
    assert_eq!(d, None, "{s:?}");
    assert!(s.window_kept > 100 && s.window_meets[1] > 0, "{s:?}");
}

/// The MCU beside the C-DSP running the 6230's delay loop (`SUBS r0, r0, #1; BHS`): it releases the C-DSP alone, starts
/// Timer0, then loops: delays of 0 to 63 turns, every eighth 16,384 turns longer, each followed by a read of the running
/// timer (a device, at which a lead's MCU part ends) kept in the SDRAM away from the DSPs' window.
fn delays_beside() -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(6, TIMER0_COUNT - 0x10)
        .lit(1, 0x00FF_FFFF)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: the count
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: it runs
        .lit(7, sd + 0x1000)
        .op(0xE3A0_8000) // MOV r8, #0
        .label("outer")
        .op(0xE288_8001) // ADD r8, r8, #1
        .op(0xE208_003F) // AND r0, r8, #0x3F
        .op(0xE318_0007) // TST r8, #7
        .op(0x0380_0901) // ORREQ r0, r0, #0x4000
        .label("delay")
        .op(0xE250_0001) // SUBS r0, r0, #1
        .b(0x2A, "delay") // BHS delay
        .op(0xE596_1010) // LDR r1, [r6, #0x10]: the timer
        .op(0xE208_20FF) // AND r2, r8, #0xFF
        .op(0xE787_1102) // STR r1, [r7, r2, LSL #2]
        .b(0xEA, "outer");
    a.done()
}

/// The C-DSP at work beside the MCU, nothing else: the A-DSP idle.
fn working_beside() -> [Vec<u8>; 2] {
    let mut c = Vec::new();
    work(&mut c, 40);
    again(&mut c);
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    [c, a]
}

/// The delay loop's turns in the leads taken in closed form, as the node is built ([`MCU_LEAD_CLOSED_LOOPS`],
/// [`delays_beside`]): every section and line the steps' one by one at every point, the leads' MCU part interpreted and
/// translated, on, set back a step short (into the loops' steps) and beside the waiting rule; loops taken in closed
/// form, over many steps. Translated with the waiting rule off the loop's block runs its turns itself, its head no stop,
/// so beside the rule is where they are taken there.
#[test]
fn a_delay_loop_in_a_lead_is_taken_in_closed_form() {
    let code = delays_beside();
    let [c, a] = working_beside();
    for xlat in [false, true] {
        let nodes = lead_same_with(&code, [&c, &a], xlat, &[]);
        for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
            let s = n.mcu_lead_stats();
            if !xlat || *who == "beside the rule" {
                assert!(
                    s.closed > 100 && s.closed_steps > 2 * s.closed,
                    "{who}, xlat {xlat}: {s:?}"
                );
                // the tops a loop crosses take one mark, not one each
                assert!(
                    s.marks <= s.tops - s.closed_steps + s.closed,
                    "{who}, xlat {xlat}: {s:?}"
                );
            }
        }
    }
}

/// The lockstep over the leads (the translator checking) with the delay loop taken in closed form: each lead's MCU part
/// run again interpreted, taking no loop in closed form, its step-top marks against those the closed form gives inside
/// the loops, and none differs; every section and line the steps' one by one at every point.
#[test]
fn the_lockstep_checks_the_closed_loops_against_the_interpreter() {
    let code = delays_beside();
    let [c, a] = working_beside();
    let programs = [c.as_slice(), a.as_slice()];
    let mut slow = build_with(&code, &[], programs);
    assert!(slow.set_speed(MCU_WAIT, false));
    let mut lock = build_with(&code, &[], programs);
    assert!(lock.set_speed(MCU_LEAD, true) && lock.set_speed(MCU_LEAD_CLOSED_LOOPS, true));
    lock.set_mcu_xlat_with(McuXlatMode::Check, SOON).unwrap();
    assert!(lock.set_speed(MCU_LEAD_XLAT, true) && lock.set_speed("mcu-lead.mask-check.17", true));
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut lock, p, &mut lines[1]);
        assert_eq!(lines[0], lines[1], "the lines by step {p}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut lock)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    let s = lock.mcu_lead_stats();
    assert!(
        s.checks.0 > 100 && s.checks.1 == 0 && s.closed > 10,
        "{s:?}\n{}",
        lock.mcu_lead_lines().join("\n")
    );
}

/// The MCU beside the C-DSP keeping a word of the DSPs' window across the 6230's delay loop: each turn it writes its count
/// into the word, runs 200 turns of the loop, reads the word (the C-DSP's where [`dsp_writing`] wrote it meanwhile) into
/// the SDRAM away from the window, writes the word again and reads Timer0's count (a device, at which a lead's MCU part
/// ends).
fn window_around_delays() -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(2, sd + 0x1000)
        .lit(3, TIMER0_COUNT)
        .lit(11, sd + WINDOW_AT + 2 * WRITTEN)
        .label("turn")
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE58B_5000) // STR r5, [r11]: the word, before the loop
        .op(0xE3A0_00C8) // MOV r0, #200
        .label("delay")
        .op(0xE250_0001) // SUBS r0, r0, #1
        .b(0x2A, "delay") // BHS delay
        .op(0xE59B_A000) // LDR r10, [r11]: the word after the loop
        .op(0xE582_A004) // STR r10, [r2, #4]
        .op(0xE385_6801) // ORR r6, r5, #0x10000
        .op(0xE58B_6000) // STR r6, [r11]: the word again
        .op(0xE593_7000) // LDR r7, [r3]: Timer0's count
        .b(0xEA, "turn");
    a.done()
}

/// Both of the lead's switches ([`MCU_LEAD_WINDOW_WRITES`], [`MCU_LEAD_CLOSED_LOOPS`]) over the MCU writing a word of the
/// DSPs' window before and after the delay loop and reading it after the loop, beside a C-DSP writing the same word
/// ([`window_around_delays`], [`dsp_writing`]): a set-back to a step inside a loop taken in closed form puts the MCU's
/// later writes back beneath the DSP's, so the read after the loop takes the DSP's word, as the steps one by one do.
/// Every section and line the steps' own at every point, the leads interpreted and translated, on, set back a step short
/// and beside the waiting rule; the writes kept and the loops taken.
#[test]
fn a_set_back_into_a_closed_loop_puts_the_window_s_writes_back_beneath_the_dsp_s() {
    let (code, c) = (window_around_delays(), dsp_writing());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    for xlat in [false, true] {
        let nodes = lead_same_with(&code, [&c, &a], xlat, &[MCU_LEAD_WINDOW_WRITES, MCU_LEAD_CLOSED_LOOPS]);
        for (who, n) in ["on", "set back", "beside the rule"].iter().zip(&nodes) {
            let s = n.mcu_lead_stats();
            assert!(s.window_kept > 10, "{who}, xlat {xlat}: {s:?}");
            if !xlat || *who == "beside the rule" {
                assert!(s.closed > 10, "{who}, xlat {xlat}: {s:?}");
            }
        }
    }
}

/// [`a_set_back_into_a_closed_loop_puts_the_window_s_writes_back_beneath_the_dsp_s`]'s programs under the lockstep over
/// the leads (the translator checking, the window's masking checked), both switches on: no check differs, and every
/// section and line is the steps' one by one at every point.
#[test]
fn the_lockstep_checks_closed_loops_beside_the_window_s_writes_kept() {
    let (code, c) = (window_around_delays(), dsp_writing());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let programs = [c.as_slice(), a.as_slice()];
    let mut slow = build_with(&code, &[], programs);
    assert!(slow.set_speed(MCU_WAIT, false));
    let mut lock = build_with(&code, &[], programs);
    assert!(
        lock.set_speed(MCU_LEAD, true)
            && lock.set_speed(MCU_LEAD_WINDOW_WRITES, true)
            && lock.set_speed(MCU_LEAD_CLOSED_LOOPS, true)
    );
    lock.set_mcu_xlat_with(McuXlatMode::Check, SOON).unwrap();
    assert!(lock.set_speed(MCU_LEAD_XLAT, true) && lock.set_speed("mcu-lead.mask-check.19", true));
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut lock, p, &mut lines[1]);
        assert_eq!(lines[0], lines[1], "the lines by step {p}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut lock)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    let s = lock.mcu_lead_stats();
    assert!(
        s.checks.0 > 100 && s.checks.1 == 0 && s.window_kept > 10 && s.closed > 10,
        "{s:?}"
    );
}

/// The ways [`apart_same`] runs a program: the batch by turns, then apart, and apart with the C-DSP set back in every
/// window; in each, the switches the way turns on (`dsps-apart` and `mcu-lead.dsps` off but where it does).
const WAYS: [(&str, &[&str]); 3] = [
    ("by turns", &[]),
    ("apart", &[DSPS_APART]),
    ("apart, always set back", &[DSPS_APART, DSPS_APART_BACK]),
];

/// `programs` each way of [`WAYS`] and with the steps one by one, each node from `build` (the hook `fix` on it first):
/// every section and line the same at every point. The nodes, in [`WAYS`]'s order.
fn apart_same(programs: [&[u8]; 2], fix: &dyn Fn(&mut TikuNode)) -> Vec<TikuNode> {
    apart_same_of(&|| {
        let mut n = build(programs);
        fix(&mut n);
        n
    })
}

/// [`apart_same`] with the nodes from `new`.
fn apart_same_of(new: &dyn Fn() -> TikuNode) -> Vec<TikuNode> {
    apart_same_at(new, &POINTS)
}

/// [`apart_same_of`] compared at `points` only.
fn apart_same_at(new: &dyn Fn() -> TikuNode, points: &[u64]) -> Vec<TikuNode> {
    ways_same_at(new, &WAYS, points)
}

/// The windows, the lead over both and what runs on in them off, for a way to turn on what it tests ([`ways_same_at`]).
fn apart_off(n: &mut TikuNode) {
    for l in [
        DSPS_APART,
        MCU_LEAD_DSPS,
        DSPS_APART_FIRST_BLOCKS,
        DSPS_APART_READS,
        DSPS_APART_RADIO,
        DSPS_APART_RECENT,
        MCU_LEAD_PAIR_WRITES,
        MCU_LEAD_LONE_WRITES,
    ] {
        assert!(n.set_speed(l, false));
    }
}

/// The nodes from `new` each of the `ways` (each a name and its switches, [`apart_off`] first) and with the steps one by
/// one, both DSPs interpreted: every section and line the same at each of `points`. The nodes, in `ways`' order.
fn ways_same_at(new: &dyn Fn() -> TikuNode, ways: &[(&str, &[&str])], points: &[u64]) -> Vec<TikuNode> {
    let make = |levers: &[&str]| {
        let mut n = new();
        apart_off(&mut n);
        for l in levers {
            assert!(n.set_speed(l, true));
        }
        n
    };
    let mut slow = make(&[]);
    for l in [DSP_BATCH, DSP_XLAT, DSP_WAITS, DSP_MOVES] {
        assert!(slow.set_speed(l, false));
    }
    let mut nodes: Vec<TikuNode> = ways.iter().map(|(_, l)| make(l)).collect();
    let mut said = Vec::new();
    let mut says = vec![Vec::new(); ways.len()];
    for &p in points {
        assert_eq!(run(&mut slow, p, &mut said), 0);
        let want = state(&mut slow);
        for ((n, l), (who, _)) in nodes.iter_mut().zip(says.iter_mut()).zip(ways) {
            let _ = run(n, p, l);
            assert_eq!(said, *l, "the lines by step {p}, {who}");
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, {who}", w.0);
            }
        }
    }
    nodes
}

/// The windows' census of [`apart_same`]'s node `i`.
fn census(nodes: &[TikuNode], i: usize) -> ngfxe_node_tiku::dsps_apart::DspsApartStats {
    nodes[i].dsps_apart_stats()
}

/// A DSP at work between counting its rounds in the RAM the DSPs share and keeping the other's count as it finds it:
/// `long` rounds of [`work`], one to the word `mine` there, the word `other` read into the internal RAM.
fn counting(long: u32, mine: u32, other: u32) -> Vec<u8> {
    let mut p = Vec::new();
    work(&mut p, long);
    // ADD #1, *(#mine); MOV *(#other), AR1; AR1 to data word 3000h; ADD #3, *(#3000h)
    ins(
        &mut p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(SHARED + mine),
    );
    ins(
        &mut p,
        "1010DDDD MMMMMMMM",
        &[(b'D', 9), (b'M', ABS23)],
        Some(SHARED + other),
    );
    ins(&mut p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(0x3000));
    ins(
        &mut p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 3)],
        Some(0x3000),
    );
    again(&mut p);
    p
}

/// Both DSPs at work, each counting in the RAM they share and reading the other's count: most steps in windows, the
/// C-DSP's first runs ended before its write there, the A-DSP's write setting it back where it came first; every section
/// the steps' one by one.
#[test]
fn two_dsps_apart_end_where_the_steps_do() {
    let nodes = apart_same([&counting(20, 0x1000, 0x1001), &counting(27, 0x1001, 0x1000)], &|_| {});
    let last = *POINTS.last().unwrap();
    assert_eq!(census(&nodes, 0).windows, 0);
    let s = census(&nodes, 1);
    assert!(s.windows > 100 && s.steps > last / 2, "{s:?}");
    assert!(s.first[1] > 0 && s.second[8] > 0 && s.back > 0, "{s:?}");
    let b = census(&nodes, 2);
    assert!(b.back > b.windows / 2, "{b:?}");
    let g = nodes[1].dsp_agents().unwrap();
    assert!(g.iter().all(|d| d.agent.core().instret() > 10_000), "both ran");
}

/// Both DSPs at work with ports between (a write on the C-DSP, a read of the sleep clock's count on the A-DSP, which the
/// step decides) and mail to each other: the ports at their own steps, each mail's line where it rises, in windows.
#[test]
fn two_dsps_apart_meet_at_ports_and_mail() {
    let to_a = SHARED + DSPS.cursors;
    let to_c = SHARED + DSPS.cursors + ngfxe_node_tiku::mail::HEAD;
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 30);
        port(&mut c, 0x4094, 0x80); // CTSIIIDR9 bit 7: the A-DSP's mail's line down
        work(&mut c, 12);
        put(&mut c, to_a, head);
        put(&mut c, SHARED + 0x80, head);
    }
    again(&mut c);
    let mut a = Vec::new();
    for head in [1, 2] {
        work(&mut a, 23);
        read_port(&mut a, 0x401D, 0x3000 + head);
        work(&mut a, 17);
        put(&mut a, to_c, head);
        put(&mut a, SHARED + 0x81, head);
        port(&mut a, 0x4094, 1); // bit 0: the C-DSP's mail's line down
    }
    again(&mut a);
    let nodes = apart_same([&c, &a], &|_| {});
    let s = census(&nodes, 1);
    assert!(s.windows > 50 && s.first[0] > 0, "{s:?}");
    let m = &nodes[1].fab().d.dsps_mail;
    assert!(m[0].n_in > 4 && m[1].n_in > 4, "the mails' lines rose: {m:?}");
}

/// Both DSPs meeting bus errors their cores go on from (`ngfxe_cpu_c55x::BusError`): each a line in its step, the
/// C-DSP's first runs ended before theirs, the A-DSP's ending its run.
#[test]
fn two_dsps_apart_say_their_bus_errors_in_their_steps() {
    let turn = |n: u32| {
        let mut p = Vec::new();
        work(&mut p, n);
        ins(&mut p, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 10)], None); // MOV #3, AR2
        // MOV *AR2, T0 || MOV *AR2, T1: the second member's Ymem at an MMR
        let load = |t| encode_bits("1010DDDD MMMMMMMM", &[(b'D', t)], false, None, &[]).unwrap();
        let packet = ngfxe_isa_c55x::soft_dual::encode_memory(&load(4), &load(5), 2 << 3, 2 << 3).unwrap();
        p.extend_from_slice(packet.bytes());
        again(&mut p);
        p
    };
    let nodes = apart_same([&turn(20), &turn(27)], &|_| {});
    let s = census(&nodes, 1);
    assert!(s.windows > 50 && s.first[4] > 0 && s.second[8] > 0, "{s:?}");
    for n in &nodes {
        let d = &n.fab().dsps;
        assert!(
            d.iter().all(|d| matches!(d.bus_errors[..], [(_, 50..)])),
            "both met them"
        );
    }
}

/// Both DSPs meeting an instruction a later core's manual has another for, in the reserved bits
/// (`ngfxe_cpu_c55x::LaterForm`), told to go on: a line in its step once for each, the C-DSP's first runs ended before it.
#[test]
fn two_dsps_apart_say_where_they_go_on_in_their_steps() {
    let turn = |n: u32| {
        let mut p = Vec::new();
        work(&mut p, n);
        p.extend_from_slice(&[0x14, 0x91, 0xB1]); // AMOV AR1, AR3, a reserved bit set
        again(&mut p);
        p
    };
    let nodes = apart_same([&turn(20), &turn(27)], &|n| {
        assert!(n.set_switch(Switch::DspReadsOn(true)));
    });
    let s = census(&nodes, 1);
    assert!(s.windows > 50 && s.first[4] > 0, "{s:?}");
    for n in &nodes {
        assert!(n.fab().dsps.iter().all(|d| d.read_on.len() == 1), "both met it");
    }
}

/// Wherever a batch with the DSPs apart ends, the machine is as the steps one by one leave it there: a snapshot may be
/// taken at any step's top.
#[test]
fn every_batch_apart_ends_where_the_steps_do() {
    let (c, a) = (counting(9, 0x1000, 0x1001), counting(13, 0x1001, 0x1000));
    let (mut slow, mut fast) = (build([&c, &a]), build([&c, &a]));
    assert!(slow.set_speed(DSP_BATCH, false) && fast.set_speed(DSPS_APART, true));
    let (mut said, mut says, mut out) = (Vec::new(), Vec::new(), Vec::new());
    let mut ends = 0;
    while fast.clock().steps < 60_000 {
        let gated = !fast.agents()[0].gate().is_open();
        let dsp = fast.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match dsp {
            Some(d) if gated => fast.run_plain(d, 60_000, &[]),
            _ => Plain::default(),
        };
        fast.take_diags(&mut out);
        says.extend(out.drain(..).map(|d| format!("{d:?}")));
        if p.steps == 0 {
            let s = fast.clock().steps;
            run(&mut fast, s + 1, &mut says);
            continue;
        }
        let s = fast.clock().steps;
        let _ = run(&mut slow, s, &mut said);
        assert_eq!(said, says, "the lines by step {s}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut fast)) {
            assert!(*w == g, "section {} differs where a batch ended, at step {s}", w.0);
        }
        ends += 1;
    }
    let st = fast.dsps_apart_stats();
    assert!(ends > 10 && st.windows > 100, "{ends} batches ended; {st:?}");
}

/// The C-DSP adding the A-DSP's count in the RAM the DSPs share (data word 1001h) to a sum, T0, kept at data word 3000h,
/// just before its own count's write there (1000h), where its first runs stop, in short rounds: a count read late stays
/// in the sum.
fn summing() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 2);
    // ADD *(#1001h), T0, T0; MOV T0, *(#3000h); ADD #1, *(#1000h)
    ins(
        &mut c,
        "11010110 MMMMMMMM DDDDSSSS",
        &[(b'M', ABS23), (b'D', 4), (b'S', 4)],
        Some(SHARED + 0x1001),
    );
    ins(&mut c, "1100SSSS MMMMMMMM", &[(b'S', 4), (b'M', ABS23)], Some(0x3000));
    count(&mut c, 0x1000);
    again(&mut c);
    c
}

/// `ADD #1, *(#mine)` in the RAM the DSPs share.
fn count(p: &mut Vec<u8>, mine: u32) {
    ins(
        p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(SHARED + mine),
    );
}

/// [`summing`] beside the A-DSP counting in rounds of another length: windows in which the A-DSP's count, an access
/// longer than a step, starts in the last step of its run, the one before the C-DSP's stop, and ends past its bound.
/// The count reaches the C-DSP in the step of the stop all the same, so the C-DSP is set back there; every section the
/// steps' one by one.
#[test]
fn the_a_dsp_s_event_in_its_last_step_sets_the_c_dsp_back() {
    let nodes = apart_same([&summing(), &counting(1, 0x1001, 0x1000)], &|_| {});
    let s = census(&nodes, 1);
    assert!(s.windows > 100 && s.event_at_bound > 0 && s.back > 0, "{s:?}");
}

/// [`summing`] beside the A-DSP, both from their internal RAM on 16 times the DSP PLL's reference, which the MCU sets
/// first: the A-DSP works a while, then after `pad` NOPs writes the word the C-DSP adds up and goes into its `IDLE`, for
/// good. Each way of [`WAYS`] with `levers` on too, every section the steps' one by one to the first point only: the
/// write and the IDLE come near step 70, and a sum that missed the write differs at once (at 16 times the clock, the
/// whole run would cost a minute).
fn write_then_idle(pad: u32, levers: &[&str]) -> Vec<TikuNode> {
    // DSPPLL's PLLCR (`ngfxe_ip_upp::pll`): 16 times 26 MHz, so that a write and an IDLE fit in a step
    let code = mcu_with(&[(0x0C30_5000, 0x2810)]);
    let (c, enter) = (summing(), far(IN_RAM));
    let mut a = Vec::new();
    port(&mut a, 1, 1); // its CPU domain for the IDLE
    work(&mut a, 14);
    for _ in 0..pad {
        ins(&mut a, "0010000E", &[], None); // NOP
    }
    put(&mut a, SHARED + 0x1001, 0x0101);
    ins(&mut a, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None); // IDLE
    apart_same_at(
        &|| {
            let mut n = build_with(&code, &[], [&enter, &enter]);
            let f = n.fab_mut();
            for (iram, p) in [(f.ids.cdsp_iram, &c), (f.ids.adsp_iram, &a)] {
                f.stores.bytes_mut(iram)[IN_RAM as usize..][..p.len()].copy_from_slice(p);
            }
            for l in levers {
                assert!(n.set_speed(l, true));
            }
            n
        },
        &POINTS[..1],
    )
}

/// [`write_then_idle`] with the write and the `IDLE` in one step, the write at two places in it: the A-DSP's run in that
/// window ends gated after its event, which reaches the C-DSP all the same.
#[test]
fn the_a_dsp_s_event_before_its_idle_sets_the_c_dsp_back() {
    for pad in [4, 6] {
        let s = census(&write_then_idle(pad, &[]), 1);
        assert!(
            s.event_then_idle > 0 && s.back > 0,
            "{pad} NOP(s) before the write: {s:?}"
        );
    }
}

/// [`write_then_idle`] with the write and the `IDLE` in different steps, and `dsps-apart.idle-reaches` on: the A-DSP's
/// run that ends gated is taken as ended by an event there all the same.
#[test]
fn every_idle_of_the_a_dsp_s_taken_as_an_event_ends_where_the_steps_do() {
    let s = census(
        &write_then_idle(0, &[ngfxe_node_tiku::levers::DSPS_APART_IDLE_REACHES]),
        1,
    );
    assert!(s.event_then_idle > 0 && s.second[6] == 0, "{s:?}");
}

/// [`at_work`]'s program on both DSPs, each with its translator from an address's first meeting: in windows the A-DSP
/// runs its blocks, and every section is the steps' one by one.
#[test]
fn two_dsps_apart_run_the_second_in_its_blocks() {
    let programs = [
        at_work(0x1_6000 + MAIL[0].cursors + ngfxe_node_tiku::mail::HEAD),
        at_work(0x1_6000 + MAIL[1].cursors + ngfxe_node_tiku::mail::HEAD),
    ];
    let enter = far(IN_RAM);
    let fix = |n: &mut TikuNode| {
        let f = n.fab_mut();
        for (iram, p) in [f.ids.cdsp_iram, f.ids.adsp_iram].into_iter().zip(&programs) {
            f.stores.bytes_mut(iram)[IN_RAM as usize..][..p.len()].copy_from_slice(p);
        }
        for k in 0..2 {
            assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
        }
    };
    let nodes = apart_same([&enter, &enter], &fix);
    let ran = |n: &TikuNode, k: usize| {
        let r = n.dsp_xlat_report(k).unwrap();
        r.split(" instruction(s) run translated")
            .next()
            .and_then(|t| t.rsplit(' ').next())
            .and_then(|t| t.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("{r}"))
    };
    let s = census(&nodes, 1);
    assert!(s.windows > 50, "{s:?}");
    assert!(
        ran(&nodes[1], 1) > ran(&nodes[0], 1),
        "the A-DSP's blocks: {} apart, {} by turns",
        ran(&nodes[1], 1),
        ran(&nodes[0], 1)
    );
}

/// The C-DSP in its blocks inside windows, their first bundle a port: rounds of words added to in its internal RAM, then
/// the sleep clock's count read; the A-DSP at work between writes where the DSPs share, which set the C-DSP back. Run
/// again, a block of the C-DSP's that meets the port leaves with nothing done and the interpreter's bundle stops before
/// it, every count the blocks made kept.
#[test]
fn the_dsps_blocks_meet_a_port_in_a_window() {
    let mut c = Vec::new();
    // MOV #23, BRC0; RPTBLOCAL over 16 times ADD #1, *(#3000h)
    ins(&mut c, "0001011E kkkkkkkk kkkk1001", &[(b'k', 23)], None);
    let mut body = Vec::new();
    for _ in 0..16 {
        ins(
            &mut body,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 1)],
            Some(0x3000),
        );
    }
    ins(
        &mut c,
        "0000111E llllllll llllllll",
        &[(b'l', body.len() as u32 - 1)],
        None,
    );
    c.extend_from_slice(&body);
    read_port(&mut c, 0x401D, 0x3001);
    again(&mut c);
    let mut a = Vec::new();
    work(&mut a, 90);
    put(&mut a, SHARED + 0x80, 1);
    again(&mut a);
    let fix = |n: &mut TikuNode| assert!(n.use_dsp_executor(0, ngfxe_xlat::exec::Safe::new(), Some(1)));
    let nodes = apart_same([&c, &a], &fix);
    let s = census(&nodes, 1);
    assert!(s.windows > 50 && s.first[0] > 0 && s.back > 0, "{s:?}");
}

/// The windows' first run interpreted and in the C-DSP's blocks (`dsps-apart.first-blocks`), each also set back in every
/// window.
const FIRST_WAYS: [(&str, &[&str]); 4] = [
    ("apart, the first run interpreted", &[DSPS_APART]),
    (
        "apart, the first run in its blocks",
        &[DSPS_APART, DSPS_APART_FIRST_BLOCKS],
    ),
    (
        "apart, the first run interpreted, always set back",
        &[DSPS_APART, DSPS_APART_BACK],
    ),
    (
        "apart, the first run in its blocks, always set back",
        &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_BACK],
    ),
];

/// The C-DSP's instructions its blocks ran.
fn cdsp_in_blocks(n: &TikuNode) -> u64 {
    let r = n.dsp_xlat_report(0).unwrap();
    r.split(" instruction(s) run translated")
        .next()
        .and_then(|t| t.rsplit(' ').next())
        .and_then(|t| t.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("{r}"))
}

/// The programs of the granules' world: the C-DSP adds to a word in each of 48 granules (32 words) of its own RAM in
/// turn, between rounds of [`work`] (its stacks set first, so its code may run in blocks); the A-DSP works between
/// writes where the DSPs share, which set the C-DSP back.
fn granules_programs() -> (Vec<u8>, Vec<u8>) {
    let mut c = Vec::new();
    stacks(&mut c);
    let round = IN_RAM + c.len() as u32;
    for g in 0..48 {
        // ADD #(g + 1), *(#(6000h + 33 g)): granule 300h + g + g / 32
        ins(
            &mut c,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', g + 1)],
            Some(0x6000 + 33 * g),
        );
    }
    work(&mut c, 3);
    c.extend_from_slice(&far(round));
    let mut a = Vec::new();
    work(&mut a, 70);
    put(&mut a, SHARED + 0x80, 1);
    again(&mut a);
    (c, a)
}

/// The granules' world's node: the C-DSP's program `c` in its internal RAM, the A-DSP's `a` in its block, both DSPs
/// with their translators from an address's first meeting.
fn granules_node(c: &[u8], a: &[u8]) -> TikuNode {
    let enter = far(IN_RAM);
    let mut n = build([&enter, a]);
    let f = n.fab_mut();
    let iram = f.ids.cdsp_iram;
    f.stores.bytes_mut(iram)[IN_RAM as usize..][..c.len()].copy_from_slice(c);
    for k in 0..2 {
        assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
    }
    n
}

/// The C-DSP's translated additions to a word in each of 48 granules (32 words) of its own RAM in turn, between rounds
/// of [`work`]; the A-DSP at work between writes where the DSPs share, which set the C-DSP back. With the windows' first
/// run in its blocks each granule is saved whole before its first write there and its blocks write the rest; set back,
/// every granule is put back: every section the steps' one by one at every point, the first run interpreted or in its
/// blocks, set back where the A-DSP reaches it or in every window, and its blocks ran more of the C-DSP's code.
#[test]
fn the_first_run_in_its_blocks_saves_each_granule_and_is_set_back_exactly() {
    let (c, a) = granules_programs();
    let nodes = ways_same_at(&|| granules_node(&c, &a), &FIRST_WAYS, &POINTS);
    let (interpreted, blocks) = (census(&nodes, 0), census(&nodes, 1));
    assert!(interpreted.windows > 50 && interpreted.granules == 0, "{interpreted:?}");
    assert!(blocks.windows > 50 && blocks.granules > 48, "{blocks:?}");
    let back = census(&nodes, 3);
    assert!(back.back > back.windows / 2 && back.granules > 48, "{back:?}");
    assert!(
        cdsp_in_blocks(&nodes[1]) > cdsp_in_blocks(&nodes[0]),
        "the C-DSP's blocks: {} with the first run in them, {} interpreted\n{}\n{}",
        cdsp_in_blocks(&nodes[1]),
        cdsp_in_blocks(&nodes[0]),
        nodes[1].dsp_xlat_report(0).unwrap(),
        nodes[0].dsp_xlat_report(0).unwrap()
    );
}

/// The granules' world with `dsps-apart.first-blocks.after`: past 2 steps the window's first run goes on in the C-DSP's
/// blocks, set back where the A-DSP reaches it or in every window, every section the steps' one by one at every point;
/// past more steps than any window holds, no first run ever does, and none saves a granule.
#[test]
fn the_first_run_goes_on_in_its_blocks_only_past_its_steps() {
    let (c, a) = granules_programs();
    let ways: [(&str, &[&str]); 3] = [
        (
            "apart, the first run in its blocks after 2 steps",
            &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, "dsps-apart.first-blocks.after.2"],
        ),
        (
            "apart, the first run in its blocks after 2 steps, always set back",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                "dsps-apart.first-blocks.after.2",
                DSPS_APART_BACK,
            ],
        ),
        (
            "apart, the first run in its blocks after 100000 steps",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                "dsps-apart.first-blocks.after.100000",
            ],
        ),
    ];
    let nodes = ways_same_at(&|| granules_node(&c, &a), &ways, &POINTS);
    let (after, back, never) = (census(&nodes, 0), census(&nodes, 1), census(&nodes, 2));
    assert!(
        after.windows > 50 && after.blocks_runs > 0 && after.granules > 0,
        "{after:?}"
    );
    assert!(back.back > back.windows / 2 && back.blocks_runs > 0, "{back:?}");
    assert!(
        never.windows > 50 && never.blocks_runs == 0 && never.granules == 0,
        "{never:?}"
    );
}

/// Where [`the_c_dsp_s_writes_into_a_granule_across_two_regions_keep_their_own_entries`] lays the two regions of the
/// C-DSP's own RAM, as a program byte: past its RAM, before the API RAM, at a granule's start.
const ACROSS: u32 = 0x2_A000;

/// The C-DSP's additions into a granule (32 words) two regions of its own RAM share, the boundary 48 bytes in and each
/// region backed by the C-DSP's RAM where the other's bytes do not go on, and into the next granule, wholly the second
/// region's, between rounds of [`work`] in its blocks; the A-DSP at work between writes where the DSPs share, which set
/// the C-DSP back. With the windows' first run in its blocks, the granule across the boundary is never saved whole (its
/// bytes in the store are not all its words'): each write there keeps its own entry and the translator is never told of
/// it, so its blocks never write it, while the next granule is saved whole. Every section the steps' one by one at every
/// point, the first run interpreted or in its blocks, set back where the A-DSP reaches it or in every window, and its
/// blocks ran more of the C-DSP's code.
#[test]
fn the_c_dsp_s_writes_into_a_granule_across_two_regions_keep_their_own_entries() {
    let word = ACROSS / 2;
    let mut c = Vec::new();
    stacks(&mut c);
    let round = IN_RAM + c.len() as u32;
    // ADD #k, *(#w): the second region's part of the granule first, then the first's, the next granule (the second
    // region's alone), the second's part again
    for (w, k) in [(word + 0x18, 1), (word + 4, 2), (word + 0x30, 3), (word + 0x1C, 4)] {
        ins(
            &mut c,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', k)],
            Some(w),
        );
    }
    work(&mut c, 3);
    c.extend_from_slice(&far(round));
    let mut a = Vec::new();
    work(&mut a, 70);
    put(&mut a, SHARED + 0x80, 1);
    again(&mut a);
    let enter = far(IN_RAM);
    let new = || {
        let mut n = build([&enter, &a]);
        let f = n.fab_mut();
        let iram = f.ids.cdsp_iram;
        f.stores.bytes_mut(iram)[IN_RAM as usize..][..c.len()].copy_from_slice(&c);
        // 48 bytes backed at word 8000h of the C-DSP's RAM, then 80 backed at word C000h
        let d = &mut f.dsps[0];
        for (name, base, size, offset) in [
            ("across.a", ACROSS, 0x30, 0x1_0000),
            ("across.b", ACROSS + 0x30, 0x50, 0x1_8000),
        ] {
            let r = Region {
                widths: widths::ALL,
                backing: Some(Backing { store: iram, offset }),
                ..Region::new(name, base, size, kind::RAM)
            };
            let i = d.views[MEM]
                .add(r, &f.stores)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert_eq!(usize::from(i), d.roles.len(), "{name}'s role");
            d.roles.push(Role::Iram);
        }
        for k in 0..2 {
            assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
        }
        n
    };
    let nodes = ways_same_at(&new, &FIRST_WAYS, &POINTS);
    let (interpreted, blocks, back) = (census(&nodes, 0), census(&nodes, 1), census(&nodes, 3));
    assert!(
        interpreted.windows > 50 && interpreted.granules == 0 && interpreted.granules_split == 0,
        "{interpreted:?}"
    );
    for s in [blocks, back] {
        assert!(s.windows > 50 && s.granules_split > 0 && s.granules > 0, "{s:?}");
    }
    assert!(back.back > back.windows / 2, "{back:?}");
    assert!(
        cdsp_in_blocks(&nodes[1]) > cdsp_in_blocks(&nodes[0]),
        "the C-DSP's blocks: {} with the first run in them, {} interpreted\n{}",
        cdsp_in_blocks(&nodes[1]),
        cdsp_in_blocks(&nodes[0]),
        nodes[1].dsp_xlat_report(0).unwrap()
    );
}

/// The C-DSP's idle configuration written to its own RHEA latch before each `IDLE` (port 1), and mail to it from the
/// A-DSP: the C-DSP passes its latch's cell, journaled, into its `IDLE`; set back, the cell as it was.
#[test]
fn the_first_passes_its_own_latch_into_idle() {
    let to_c = SHARED + DSPS.cursors + ngfxe_node_tiku::mail::HEAD;
    let mut a = Vec::new();
    for head in [1, 2] {
        work(&mut a, 40);
        put(&mut a, to_c, head);
        put(&mut a, SHARED + 0x81, head);
        work(&mut a, 25);
    }
    again(&mut a);
    let mut c = Vec::new();
    work(&mut c, 15);
    port(&mut c, 0x4094, 0x80); // CTSIIIDR9 bit 7: the mail's line down
    idle(&mut c);
    again(&mut c);
    let nodes = apart_same([&c, &a], &|_| {});
    let s = census(&nodes, 1);
    assert!(s.windows > 3 && s.first[6] > 0, "the C-DSP into its IDLE: {s:?}");
}

// the C-DSP's ports of the 2G body's blocks on its I/O view
const CODERCR: u32 = 0x4180;
const SCUAR: u32 = 0x4381;
const SCULDR: u32 = 0x4382;
const MFIRCSR: u32 = 0x4485;
const MFITXSR: u32 = 0x4488;
const MFIRXSR: u32 = 0x448A;
const MFITXPTR: u32 = 0x4494;

/// The cell on the air and heard, as the firmware leaves the radio in a receive window: the RF die out of reset and
/// tuned to the cell's carrier (ARFCN 62 of GSM900), MFI's receive window open from step 0 and the CTSI's RX bit set,
/// so the device phases keep it open. Each block of the window completes into MFI's FIFO at its due, and a write to MFI
/// or the SCU hears the samples before it into the running block first.
fn on_air(n: &mut TikuNode) {
    use ngfxe_part_rf::helgo::{self, Band, COMPARISON_HZ, REG_BAND};
    let f = n.fab_mut();
    let h = f.d.radio.helgo.as_mut().expect("the board's RF die");
    h.set_reset(false);
    let _ = h.transfer(REG_BAND << 1, h.transfer_bits(REG_BAND), 3 << 13);
    let hz = helgo::rx_hz(Band::Gsm900, 62).unwrap();
    let (addr, data) = helgo::synth_transfer((hz * Band::Gsm900.vco_multiple() / COMPARISON_HZ) as u32);
    let _ = h.transfer(addr, 16, data);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 62)));
    f.d.ctsi.ctsi.dsp_half_mut().expect("the CTSI's DSP half").rtc |= ctsi::dsp::RTC_RX;
    let r = &mut f.d.mfi.rx;
    (r.open, r.start, r.blocks, r.windows) = (true, 0, 0, 1);
}

/// The C-DSP's rounds of its work and its radio's ports: a word into MFI's transmit FIFO (the air heard to it first),
/// two words from the receive FIFO, the SCU's data latch written (heard to it first), its status and the coder's read,
/// an MFI latch read, the TX FSM's pointer written.
fn radio_rounds() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 6);
    port(&mut c, MFITXSR, 0x55);
    read_port(&mut c, MFIRXSR, 0x3000);
    read_port(&mut c, MFIRXSR, 0x3001);
    work(&mut c, 3);
    port(&mut c, SCULDR, 0x34);
    read_port(&mut c, SCUAR, 0x3002);
    read_port(&mut c, CODERCR, 0x3003);
    read_port(&mut c, MFIRCSR, 0x3004);
    port(&mut c, MFITXPTR, 0);
    again(&mut c);
    c
}

/// The cell's bursts heard in the C-DSP's windows ([`radio_rounds`]): rounds of its work, a word into MFI's transmit FIFO (the air heard
/// to it first), two words from the receive FIFO, the SCU's data latch written (heard to it first), its status and the
/// coder's read, an MFI latch read, the TX FSM's pointer written; the A-DSP at work between acknowledges, its events,
/// which set the C-DSP back where its window ran past them. Most of the C-DSP's accesses are passed in its private
/// runs, its first read of the receive FIFO after a block made and put back (it takes the request down); set back,
/// MFI, the cell's join and the SCU as they were; every section the steps' one by one.
#[test]
fn a_burst_heard_in_the_c_dsp_s_window_comes_back_with_its_set_back() {
    let c = radio_rounds();
    let mut a = Vec::new();
    work(&mut a, 40);
    port(&mut a, 0x4094, 1); // CTSIIIDR9 bit 0: an acknowledge, never quiet
    again(&mut a);
    let nodes = apart_same_of(&|| {
        let mut n = build_net(&mcu(), &[], [&c, &a], true);
        on_air(&mut n);
        n
    });
    let s = census(&nodes, 1);
    let [rx, tx, program, latch, coder_scu, _, _, _] = s.devices;
    assert!(
        rx > 100 && tx > 100 && program > 100 && latch > 100 && coder_scu > 100,
        "passed: {s:?}"
    );
    assert!(s.devices_back > 10 && s.back > 10, "{s:?}");
    let b = census(&nodes, 2);
    // set back, MFI, the cell's join and the SCU came back
    assert!(
        b.back_parts[0] > 10 && b.back_parts[1] > 10 && b.back_parts[4] > 10,
        "{b:?}"
    );
    let f = nodes[1].fab();
    let heard = f.d.radio.cell.as_deref().expect("the cell on the air").rx.n_burst;
    assert!(
        heard > 1_000 && f.d.mfi.rx.n_blocks > 20,
        "{heard} samples of bursts, {} blocks",
        f.d.mfi.rx.n_blocks
    );
}

/// The A-DSP at the blocks only the C-DSP's firmware reaches, beside its windows: an MFI latch read and the coder's
/// status between its work, while the C-DSP runs [`radio_rounds`]. Where the C-DSP's private run had changed them, the
/// A-DSP's access stalls and runs in the batch's step after the C-DSP's part of it; every section the steps' one by
/// one.
#[test]
fn the_a_dsp_at_the_c_dsp_s_blocks_beside_a_window_waits_for_it() {
    let c = radio_rounds();
    let mut a = Vec::new();
    work(&mut a, 20);
    read_port(&mut a, MFIRCSR, 0x3000);
    work(&mut a, 9);
    read_port(&mut a, CODERCR, 0x3001);
    again(&mut a);
    let nodes = apart_same_of(&|| {
        let mut n = build_net(&mcu(), &[], [&c, &a], true);
        on_air(&mut n);
        n
    });
    for i in [1, 2] {
        let s = census(&nodes, i);
        assert!(
            s.windows > 50 && s.a_stalled > 10 && s.a_reached >= s.a_stalled,
            "{s:?}"
        );
    }
}

/// [`the_a_dsp_at_the_c_dsp_s_blocks_beside_a_window_waits_for_it`]'s programs, the A-DSP's every stall there taken as
/// the fallback of a bundle that had made an access first (`dsps-apart.fall-back`): the C-DSP's changes taken back and
/// played again to the A-DSP's step, its access made then, the C-DSP set back and run again in lockstep with what was
/// played. Every section the steps' one by one; nothing played or taken other than as it was first made.
#[test]
fn the_a_dsp_s_fallback_beside_a_window_plays_the_c_dsp_s_part_again() {
    let c = radio_rounds();
    let mut a = Vec::new();
    work(&mut a, 20);
    read_port(&mut a, MFIRCSR, 0x3000);
    work(&mut a, 9);
    read_port(&mut a, CODERCR, 0x3001);
    again(&mut a);
    let nodes = apart_same_of(&|| {
        let mut n = build_net(&mcu(), &[], [&c, &a], true);
        on_air(&mut n);
        assert!(n.set_speed(DSPS_APART_FALL_BACK, true));
        n
    });
    for i in [1, 2] {
        let s = census(&nodes, i);
        assert!(
            s.windows > 50 && s.a_fell_back > 10 && s.a_stalled == 0 && s.replay_differs == 0,
            "{s:?}"
        );
    }
}

// the CTSI's ports on a DSP's I/O view
const CTSI_DSPIMSR7: u32 = 0x4035;
const CTSI_DSPIMCR7: u32 = 0x4036;
const CTSI_FTC: u32 = 0x4072;
const CTSI_FTCITR: u32 = 0x4074;
const CTSI_IIDR5: u32 = 0x4082;
const CTSI_IIDR6: u32 = 0x4083;
/// The codec interface's start (`UIFCRCR`) on the A-DSP's I/O view.
const UIFCRCR: u32 = 0x421D;
/// The steps of a codec frame.
const FRAME_STEPS: u64 = 3_250;
/// The data word [`at_the_codec`] counts its frames in.
const FRAMES: u32 = 0x3010;
const CTSI_ADSPOSTCR1: u32 = 0x40A1;
const CTSI_ADSPIMSR9: u32 = 0x40C2;
const CTSI_FTCLR: u32 = 0x4073;
const CTSI_ADSPIMCR9: u32 = 0x40C3;

/// `MOV #v, port(#port)` with a 16-bit `v`.
fn port16(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

/// The C-DSP's rounds at the CTSI: the timing engine's FTC and FTCITR read (the block synced to each), its bank-7 mask
/// set and cleared, IIDR5 and IIDR6 read.
fn ctsi_rounds() -> Vec<u8> {
    let mut c = Vec::new();
    work(&mut c, 5);
    read_port(&mut c, CTSI_FTC, 0x3000);
    port16(&mut c, CTSI_DSPIMSR7, 0x0100);
    port16(&mut c, CTSI_DSPIMCR7, 0x0100);
    read_port(&mut c, CTSI_IIDR5, 0x3001);
    work(&mut c, 2);
    read_port(&mut c, CTSI_IIDR6, 0x3002);
    read_port(&mut c, CTSI_FTCITR, 0x3003);
    again(&mut c);
    c
}

/// **The timing controller read by the first run's blocks** (`dsps-apart.reads`): each read's value stored, beside an
/// A-DSP that ends windows, or (`timed`) one that reads the timing engine itself, set back in every window and falling
/// back too: every section's bytes the steps'.
///
/// `which` ways are run, by their numbers in `modes`. A debug build runs them all past one test's limit, so the tests
/// below share them out: for each `timed`, every way is in exactly one test.
fn private_reads_beside(timed: bool, which: &[usize]) {
    let mut c = Vec::new();
    stacks(&mut c);
    let round = IN_RAM + c.len() as u32;
    read_port(&mut c, CTSI_FTC, 0x3000);
    read_port(&mut c, CTSI_IIDR5, 0x3001);
    read_port(&mut c, CTSI_FTCITR, 0x3002);
    c.extend_from_slice(&far(round));
    let modes: [(&str, &[&str]); 5] = [
        FIRST_WAYS[1],
        FIRST_WAYS[3],
        ("quiet reads", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_READS]),
        (
            "quiet reads with rollback",
            &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_READS, DSPS_APART_BACK],
        ),
        (
            "quiet reads with replay",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                DSPS_APART_READS,
                DSPS_APART_FALL_BACK,
            ],
        ),
    ];
    let a = if timed {
        a_at_the_ctsi(true)
    } else {
        granules_programs().1
    };
    let ways: Vec<_> = which.iter().map(|&i| modes[i]).collect();
    let nodes = ways_same_at(&|| granules_node(&c, &a), &ways, &POINTS);
    for (&i, n) in which.iter().zip(&nodes) {
        let s = n.dsps_apart_stats();
        if i < 2 {
            assert_eq!((s.private_reads, s.retry_reads, s.sure_reads), (0, 0, 0));
        } else {
            assert!(s.private_reads > 100, "timed {timed}, way {i}: {s:?}");
            assert!(
                s.sure_reads > 100,
                "timed {timed}, way {i}: known quiet beforehand: {s:?}"
            );
            assert_eq!(s.replay_differs, 0);
            if i == 4 && timed {
                assert!(s.a_fell_back > 5, "{s:?}");
            }
            if i == 3 {
                assert!(s.back > 5 && s.back_parts[7] > 5);
                if !timed {
                    assert!(s.retry_reads > 100, "{s:?}");
                }
            }
        }
    }
}

/// **The C-DSP's waits on the timing engine's counter passed as time** (`dsp-waits`): the counter wrapping at 40 and matching a compare at 12, the
/// C-DSP waits in a loop of a read and a branch until it reads 0, does some work, waits until it reads 25, works again;
/// beside an A-DSP that runs `a`, which reaches the engine itself where `timed`. By turns, apart, always set back,
/// falling back, and with the first run in its blocks: every section's bytes the steps', in which each read is made.
fn counter_waits_beside(a: &[u8], timed: bool) {
    let mut c = Vec::new();
    stacks(&mut c);
    port16(&mut c, CTSI_FTCLR, 40);
    port16(&mut c, CTSI_FTCITR, 12);
    let round = IN_RAM + c.len() as u32;
    // MOV port(#FTC), T0 and BCC back while T0 != 0
    ins(
        &mut c,
        "1010DDDD MMMMMMMM",
        &[(b'D', 4), (b'M', PORT16)],
        Some(CTSI_FTC),
    );
    ins(
        &mut c,
        "0000010E xCCCCCCC LLLLLLLL",
        &[(b'C', 0x14), (b'L', 0xF9)],
        None,
    );
    work(&mut c, 3);
    read_port(&mut c, CTSI_FTC, 0x3000);
    // CMP port(#FTC) == #25, TC1 and BCC back while !TC1
    ins(
        &mut c,
        "11110000 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', 25)],
        Some(CTSI_FTC),
    );
    ins(
        &mut c,
        "0000010E xCCCCCCC LLLLLLLL",
        &[(b'C', 0x74), (b'L', 0xF7)],
        None,
    );
    count(&mut c, 0x3001);
    c.extend_from_slice(&far(round));
    let ways: [(&str, &[&str]); 6] = [
        WAYS[0],
        WAYS[1],
        WAYS[2],
        ("in blocks", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_READS]),
        (
            "in blocks, set back",
            &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_READS, DSPS_APART_BACK],
        ),
        (
            "in blocks, falling back",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                DSPS_APART_READS,
                DSPS_APART_FALL_BACK,
            ],
        ),
    ];
    let nodes = ways_same_at(&|| granules_node(&c, a), &ways, &POINTS);
    for ((who, _), n) in ways.iter().zip(&nodes) {
        let s = n.dsps_apart_stats();
        assert!(s.waited[0] > 200 && s.waited[1] > 20, "timed {timed}, {who}: {s:?}");
        assert_eq!(s.replay_differs, 0, "timed {timed}, {who}");
        if timed && who.ends_with("falling back") {
            assert!(s.a_fell_back > 5, "{s:?}");
        }
    }
}

/// [`counter_waits_beside`] an A-DSP that ends windows.
#[test]
fn the_c_dsp_s_waits_on_the_counter_pass_as_time() {
    counter_waits_beside(&granules_programs().1, false);
}

/// [`counter_waits_beside`] an A-DSP that reads the timing engine itself.
#[test]
fn the_c_dsp_s_waits_on_the_counter_pass_beside_the_a_dsp_at_it() {
    counter_waits_beside(&a_at_the_ctsi(true), true);
}

/// [`counter_waits_beside`] an A-DSP that loads the counter, time and again in the middle of a pass, the counts awaited
/// among those it loads: the reads before its step give the old count, those from it on the new one, which may end the
/// wait.
#[test]
fn the_c_dsp_s_waits_on_the_counter_end_where_the_a_dsp_loads_it() {
    let mut a = Vec::new();
    for (k, count) in [38, 0, 25, 30, 0, 22, 25, 10, 0, 35, 25, 21].into_iter().enumerate() {
        work(&mut a, 60 + 13 * k as u32);
        port16(&mut a, CTSI_FTC, count);
    }
    again(&mut a);
    counter_waits_beside(&a, true);
}

/// `n` words copied from data word `from` to `to` by a repeated `MOV *AR2+, *AR5+`, the pages MDP05 and MDP67.
fn copying(p: &mut Vec<u8>, from: u32, to: u32, n: u32) {
    pages(p, from >> 16, to >> 16);
    // MOV #from, AR2; MOV #to, AR5
    for (x, word) in [(0xA, from & 0xFFFF), (0xD, to & 0xFFFF)] {
        ins(
            p,
            "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
            &[(b'K', word), (b'D', x)],
            None,
        );
    }
    ins(p, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', n - 1)], None);
    ins(p, "10000000 mmmmmmnn nnnn01xx", &[(b'm', 0x11), (b'n', 0x29)], None);
    pages(p, 0, 0);
}

/// `MOV #from, MDP05` and `MOV #to, MDP67`: the pages of AR0 to AR4 and of AR5 to AR7.
fn pages(p: &mut Vec<u8>, from: u32, to: u32) {
    ins(p, "0001011E xxxxxkkk kkkk0001", &[(b'k', from)], None);
    ins(p, "0001011E xxxxxkkk kkkk0010", &[(b'k', to)], None);
}

/// `n` words from data word `to` on filled with AR2 by a repeated `MOV AR2, *AR5+`, its page MDP67.
fn filling(p: &mut Vec<u8>, to: u32, n: u32) {
    pages(p, 0, to >> 16);
    ins(
        p,
        "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
        &[(b'K', to & 0xFFFF), (b'D', 0xD)],
        None,
    );
    ins(p, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', n - 1)], None);
    let through = ngfxe_isa_c55x::operand::ar_indirect(5, 1);
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 0xA), (b'M', through)], None);
    pages(p, 0, 0);
}

/// **The DSPs' repeated copies and fills made in one loop of the core** (`dsp-moves`): both DSPs copy and fill where
/// they share memory, each from words the other counts in while it copies, at work between. With the windows' first run
/// interpreted and in its blocks, set back where the A-DSP reaches it or in every window: every section the steps' one
/// by one, whose every iteration is a step of its own.
#[test]
fn repeated_copies_and_fills_are_made_as_their_steps() {
    let mut c = Vec::new();
    stacks(&mut c);
    let round = IN_RAM + c.len() as u32;
    copying(&mut c, 0x6000, SHARED + 0x100, 90);
    copying(&mut c, SHARED + 0x100, SHARED + 0x300, 150);
    filling(&mut c, SHARED + 0x500, 100);
    count(&mut c, 0x120);
    work(&mut c, 3);
    c.extend_from_slice(&far(round));
    let mut a = Vec::new();
    work(&mut a, 20);
    count(&mut a, 0x180);
    copying(&mut a, SHARED + 0x300, SHARED + 0x700, 130);
    filling(&mut a, SHARED + 0x900, 70);
    again(&mut a);
    let nodes = ways_same_at(&|| granules_node(&c, &a), &FIRST_WAYS, &POINTS);
    for ((who, _), n) in FIRST_WAYS.iter().zip(&nodes) {
        let made = [0, 1].map(|k| n.dsp_agents().unwrap()[k].agent.core().move_passes().iterations);
        assert!(made.iter().all(|&n| n > 5_000), "{who}: {made:?} iterations");
    }
}

/// [`private_reads_beside`] an A-DSP that ends windows.
#[test]
fn translated_private_reads_keep_their_clock_and_rollback() {
    private_reads_beside(false, &[0, 1, 2, 3, 4]);
}

/// [`private_reads_beside`] an A-DSP that reads the timing engine itself, all ways but the slowest.
#[test]
fn translated_private_reads_keep_their_clock_beside_the_a_dsp_s() {
    private_reads_beside(true, &[0, 2, 3, 4]);
}

/// [`private_reads_beside`] an A-DSP that reads the timing engine itself, the slowest way: the C-DSP's reads not quiet
/// and every window set back.
#[test]
fn first_runs_always_set_back_keep_their_clock_beside_the_a_dsp_s() {
    private_reads_beside(true, &[1]);
}

/// The A-DSP at its own CTSI words beside the C-DSP's [`ctsi_rounds`]: IIDR5 read and one of its pending bits
/// acknowledged a round (sixteen rounds, then the acknowledgements clear nothing), its bank-9 mask set and cleared, its
/// OS timer's store read; and where `ftc`, the timing engine's FTC read too, which the C-DSP's syncs reach.
fn a_at_the_ctsi(ftc: bool) -> Vec<u8> {
    let mut a = Vec::new();
    for bit in 0..16 {
        work(&mut a, 12);
        read_port(&mut a, CTSI_IIDR5, 0x3000);
        port16(&mut a, CTSI_IIDR5, 1 << bit);
        port(&mut a, CTSI_ADSPIMSR9, 0x0001);
        port(&mut a, CTSI_ADSPIMCR9, 0x0001);
        read_port(&mut a, CTSI_ADSPOSTCR1, 0x3001);
        if ftc {
            read_port(&mut a, CTSI_FTC, 0x3002);
        }
    }
    again(&mut a);
    a
}

/// The node for the CTSI's tests: bank 5's sixteen sources pending, masked on both sides.
fn ctsi_node(programs: [&[u8]; 2]) -> TikuNode {
    let mut n = build(programs);
    n.fab_mut().d.ctsi.ctsi.pending[4] = 0xFFFF;
    n
}

/// The C-DSP's CTSI words in its private runs beside the A-DSP's own: its masks, the IIDRs and the timing engine's
/// registers passed (the timed state its syncs move copied, the DSP half's counts taken back by its own), the A-DSP's
/// acknowledgements setting it back and set aside for its run again; every section the steps' one by one, apart and
/// always set back.
#[test]
fn the_c_dsp_s_ctsi_words_pass_beside_the_a_dsp_s() {
    let (c, a) = (ctsi_rounds(), a_at_the_ctsi(false));
    let nodes = apart_same_of(&|| ctsi_node([&c, &a]));
    let s = census(&nodes, 1);
    assert!(s.devices[6] > 100 && s.back > 5 && s.a_stalled == 0, "{s:?}");
    let b = census(&nodes, 2);
    assert!(
        b.back_parts[6] > 5 && b.back_parts[7] > 5,
        "set back, the masks and the timed state: {b:?}"
    );
}

/// [`the_c_dsp_s_ctsi_words_pass_beside_the_a_dsp_s`] with the A-DSP reading the timing engine's FTC too, which the
/// C-DSP's syncs moved: it stalls there, or falls back (`dsps-apart.fall-back`); every section the steps' one by one.
#[test]
fn the_a_dsp_at_the_ctsi_s_timed_state_waits_or_falls_back() {
    let (c, a) = (ctsi_rounds(), a_at_the_ctsi(true));
    for fall_back in [false, true] {
        let nodes = apart_same_of(&|| {
            let mut n = ctsi_node([&c, &a]);
            assert!(n.set_speed(DSPS_APART_FALL_BACK, fall_back));
            n
        });
        let s = census(&nodes, 1);
        let met = if fall_back { s.a_fell_back } else { s.a_stalled };
        assert!(met > 5 && s.replay_differs == 0, "fall back {fall_back}: {s:?}");
    }
}

/// The A-DSP at the codec interface's frames as its firmware's handler is: the interface started, then a loop: in its
/// `IDLE` until a frame's request (vector 4, which with INTM set ends it), the request cleared, the frame counted, `CSR`
/// + 1 `NOP`s and one more each turn, and the source acknowledged.
fn at_the_codec(delay: u32) -> Vec<u8> {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 4); // IER0: vector 4
    put(&mut a, 0x3B, delay); // CSR
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    let top = CODE + a.len() as u32;
    put(&mut a, 0x01, 1 << 4); // IFR0
    add_one(&mut a, FRAMES);
    ins(&mut a, "0100100E xxxxx000", &[], None); // RPT CSR
    ins(&mut a, "0010000E", &[], None);
    add_one(&mut a, 0x3B);
    port16(&mut a, CTSI_IIDR5, 1 << 5);
    ins(&mut a, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None); // IDLE
    a.extend_from_slice(&far(top));
    a
}

/// `ADD #1, *(#word)`.
fn add_one(p: &mut Vec<u8>, word: u32) {
    ins(
        p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(word),
    );
}

/// The A-DSP's acknowledge of a codec frame moving a cycle a frame over the end of the next ([`at_the_codec`]): in one
/// of the steps the line falls with the acknowledge and rises with the frame between two of its bundles, and that is a
/// request like any other (`ngfxe_cpu_c55x::LineFall`), so the frames go on. A core that missed it would wait in its
/// `IDLE` for good: no later frame can raise a source still pending.
#[test]
fn a_codec_frame_that_ends_in_the_step_of_the_last_one_s_acknowledge_is_a_request() {
    let mut c = Vec::new();
    idle(&mut c);
    again(&mut c);
    // the cycles of a frame at the A-DSP's rate, less what the turn's other bundles and the sweep before the end take
    let (num, den) = {
        let mut n = build([&c, &at_the_codec(0)]);
        run(&mut n, 100, &mut Vec::new());
        let k = *n.dsp_agents().unwrap()[1].agent.core().clock();
        (k.num, k.den)
    };
    let frame = TIME_BASE.master_hz() / ngfxe_ip_upp::uif::codec::FRAME_HZ * den / num;
    let a = at_the_codec(frame as u32 - 150);
    let points = [100_003, 400 * FRAME_STEPS];
    let nodes = apart_same_at(
        &|| {
            let mut n = build([&c, &a]);
            n.fab_mut().d.ctsi.part.adsp_mask[4] = !(1 << 5);
            n
        },
        &points,
    );
    let f = nodes[0].fab();
    let ram = f.stores.bytes(f.ids.adsp_iram);
    let at = 2 * FRAMES as usize;
    let frames = u16::from_be_bytes([ram[at], ram[at + 1]]);
    let csr = nodes[0].dsp_agents().unwrap()[1].agent.core().regs().csr;
    // each turn past the frame's end misses one, no more
    assert!(frames > 200, "{frames} frames of 400, CSR {csr} of {frame}");
    assert!(
        u64::from(csr) > frame,
        "the acknowledge went past the frame's end: CSR {csr} of {frame}"
    );
}

/// The A-DSP at the codec interface's frames, each acknowledged and its flag cleared at once, that writes back `IFR0`'s
/// flags as 05.50's voice port's start does (`OR #20h, mmap(@IFR0)`, `0x808D82`), `CSR` + 1 `NOP`s after each frame and
/// one more each turn.
fn writing_flags_back(delay: u32) -> Vec<u8> {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 4); // IER0: vector 4
    put(&mut a, 0x3B, delay); // CSR
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    let top = CODE + a.len() as u32;
    port16(&mut a, CTSI_IIDR5, 1 << 5);
    put(&mut a, 0x01, 1 << 4); // IFR0
    add_one(&mut a, FRAMES);
    ins(&mut a, "0100100E xxxxx000", &[], None); // RPT CSR
    ins(&mut a, "0010000E", &[], None);
    add_one(&mut a, 0x3B);
    // OR #20h, *(#1): IFR0
    ins(
        &mut a,
        "11110101 MMMMMMMM kkkkkkkk kkkkkkkk",
        &[(b'M', ABS23), (b'k', 0x20)],
        Some(1),
    );
    ins(&mut a, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None); // IDLE
    a.extend_from_slice(&far(top));
    a
}

/// A codec frame's flag cleared with others before it was served ([`writing_flags_back`], its store moving a cycle a
/// frame over the end of the next): that frame is lost and the next one's request is its own, though the line has been
/// high since (`ngfxe_node_tiku::dsp::lines`), so the frames go on. Without it the A-DSP would wait in its `IDLE` for
/// good.
#[test]
fn a_codec_frame_after_one_whose_flag_was_cleared_unserved_is_a_request() {
    let mut c = Vec::new();
    idle(&mut c);
    again(&mut c);
    let (num, den) = {
        let mut n = build([&c, &writing_flags_back(0)]);
        run(&mut n, 100, &mut Vec::new());
        let k = *n.dsp_agents().unwrap()[1].agent.core().clock();
        (k.num, k.den)
    };
    let frame = TIME_BASE.master_hz() / ngfxe_ip_upp::uif::codec::FRAME_HZ * den / num;
    let a = writing_flags_back(frame as u32 - 150);
    let nodes = apart_same_at(
        &|| {
            let mut n = build([&c, &a]);
            n.fab_mut().d.ctsi.part.adsp_mask[4] = !(1 << 5);
            n
        },
        &[100_003, 400 * FRAME_STEPS],
    );
    let f = nodes[0].fab();
    let ram = f.stores.bytes(f.ids.adsp_iram);
    let at = 2 * FRAMES as usize;
    let frames = u16::from_be_bytes([ram[at], ram[at + 1]]);
    // every one until the store meets the next one's flag, then every other one
    assert!((200..400).contains(&frames), "{frames} frames of 400");
    let csr = nodes[0].dsp_agents().unwrap()[1].agent.core().regs().csr;
    assert!(
        u64::from(csr) > frame,
        "the store went past the frame's end: CSR {csr} of {frame}"
    );
}

/// The MCU beside both DSPs at work ([`mcu_beside`] releasing both, the C-DSP's [`dsp_beside`], the A-DSP counting in
/// the RAM they share), with the MCU's lead over both (`mcu-lead.dsps`), interpreted or translated (`xlat`), and with
/// the window's C-DSP set back every time too: every section and line the steps' one by one, the lead on, set back a
/// step short and beside the waiting rule.
fn lead_both_same(xlat: bool) {
    let (code, c, a) = (mcu_beside(40, true), dsp_beside(), counting(13, 0x1001, 0x1000));
    for extra in [&[MCU_LEAD_DSPS][..], &[MCU_LEAD_DSPS, DSPS_APART_BACK]] {
        let [on, back, _] = lead_same_with(&code, [&c, &a], xlat, extra);
        let (s, w) = (on.mcu_lead_stats(), on.dsps_apart_stats());
        assert!(
            s.both_leads > 100 && s.both_steps > 1_000 && w.in_leads > 100,
            "{extra:?}: {s:?}
{w:?}"
        );
        assert!(back.mcu_lead_stats().both_leads > 100, "{extra:?}");
    }
}

/// [`lead_both_same`], the MCU interpreted in its leads.
#[test]
fn the_mcu_s_lead_over_both_dsps_ends_where_the_steps_do() {
    lead_both_same(false);
}

/// [`lead_both_same`], the MCU's part of each lead translated where it can.
#[test]
fn the_mcu_s_translated_lead_over_both_dsps_ends_where_the_steps_do() {
    lead_both_same(true);
}

/// Adds to the block's word `word` over and over; where `shared`, writes the RAM the DSPs share once a round too, an
/// event that ends the A-DSP's run and can set the C-DSP back over an addition.
fn block_writer(word: u32, shared: bool) -> Vec<u8> {
    let mut p = Vec::new();
    stacks(&mut p);
    let start = CODE + p.len() as u32;
    for _ in 0..4 {
        // ADD #1, *(#word)
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 1)],
            Some(word),
        );
        work(&mut p, 1);
    }
    if shared {
        put(&mut p, SHARED + 0x80, 1);
    }
    p.extend_from_slice(&far(start));
    p
}

/// [`block_writer`] at `word` on one DSP or both beside a busy MCU that reads the C-DSP's block through its window each
/// round, the same as the steps with the switch `writes` off, on, and on with every lead and window set back.
fn write_world(both: bool, word: u32, quiet: bool, writes: &str) -> Vec<TikuNode> {
    let mut code = mcu_beside(40, both);
    let timer = code.iter_mut().find(|v| **v == TIMER0_COUNT).unwrap();
    *timer = ngfxe_node_tiku::map::CDSP_WINDOW + 0x4000;
    let programs = [block_writer(word, false), block_writer(word, true)];
    let make = || {
        let mut n = build_with(&code, &[], [&programs[0], &programs[1]]);
        apart_off(&mut n);
        assert!(n.set_speed("quiet-writes.block", quiet));
        n
    };
    let mut steps = make();
    assert!(steps.set_speed(DSP_BATCH, false) && steps.set_speed(DSP_XLAT, false));
    let mut nodes = Vec::new();
    for (on, back) in [(false, false), (true, false), (true, true)] {
        let mut n = make();
        for lever in [
            MCU_LEAD,
            MCU_LEAD_DSPS,
            MCU_LEAD_WINDOW_WRITES,
            DSPS_APART,
            DSPS_APART_FIRST_BLOCKS,
        ] {
            assert!(n.set_speed(lever, true));
        }
        assert!(n.set_speed(writes, on));
        assert!(n.set_speed(MCU_LEAD_BACK, back) && n.set_speed(DSPS_APART_BACK, back));
        n.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
        for k in 0..2 {
            assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
        }
        nodes.push(n);
    }
    let mut said = Vec::new();
    let mut lines = [Vec::new(), Vec::new(), Vec::new()];
    for p in [2_001, 4_007, 10_013] {
        run(&mut steps, p, &mut said);
        let want = state(&mut steps);
        for (i, n) in nodes.iter_mut().enumerate() {
            run_beside(n, p, &mut lines[i]);
            assert_eq!(said, lines[i], "lines at {p}, way {i}");
            let got = state(n);
            assert_eq!(got.len(), want.len());
            for (w, g) in want.iter().zip(got) {
                assert!(*w == g, "section {} at {p}, way {i}", w.0);
            }
        }
    }
    nodes
}

/// **A DSP's writes to its own block run on in a window beside a leading MCU** (`mcu-lead.pair-writes`), both DSPs' runs
/// ending less often at them, and are undone where the window is set back. Not where one DSP runs alone.
#[test]
fn writes_to_a_dsp_s_own_block_run_on_in_a_window_and_are_undone_with_it() {
    let nodes = write_world(true, 0x40_2000, true, MCU_LEAD_PAIR_WRITES);
    let (off, on, back) = (census(&nodes, 0), census(&nodes, 1), census(&nodes, 2));
    assert_eq!(off.block_writes, [0; 2]);
    assert!(on.block_writes.iter().all(|n| *n > 0), "{on:?}");
    assert!(on.first[1] < off.first[1], "{off:?}, {on:?}");
    assert!(
        back.back > 0 && back.blocks_runs > 0 && back.block_writes[0] > 0,
        "{back:?}"
    );
    let nodes = write_world(false, 0x40_2000, true, MCU_LEAD_PAIR_WRITES);
    for i in 0..3 {
        assert_eq!(census(&nodes, i).block_writes, [0; 2], "way {i}");
    }
}

/// **One DSP's writes to its own block run on beside a leading MCU** (`mcu-lead.lone-writes`): the MCU set back less
/// often for them, the same as the steps with every lead set back too. Not in the windows, where both DSPs run.
#[test]
fn a_lone_dsp_s_writes_to_its_own_block_run_on_beside_a_leading_mcu() {
    let nodes = write_world(false, 0x40_2000, true, MCU_LEAD_LONE_WRITES);
    let writes = |i| census(&nodes, i).block_writes;
    let backs = |i: usize| nodes[i].mcu_lead_stats().set_back;
    assert_eq!(writes(0), [0; 2]);
    assert!(writes(1)[0] > 0 && writes(2)[0] > 0, "{:?}, {:?}", writes(1), writes(2));
    assert!(
        backs(1) * 2 < backs(0),
        "set back {} times, off {} times",
        backs(1),
        backs(0)
    );
    let nodes = write_world(true, 0x40_2000, true, MCU_LEAD_LONE_WRITES);
    let s = census(&nodes, 1);
    assert!(s.first[1] > 0, "a write ends a window's first run: {s:?}");
}

/// None runs on where another master may see it: the reset vector's page in the block and at its own address, the RAM the
/// DSPs share, the API RAM; nor with `quiet-writes.block` off.
#[test]
fn no_write_another_master_sees_runs_on() {
    use ngfxe_node_tiku::dsp_views::{BLOCK_BASE, RESET_IN_BLOCK, RESET_PAGE};
    for (word, quiet) in [
        ((BLOCK_BASE + RESET_IN_BLOCK + 0x30) / 2, true),
        ((RESET_PAGE + 0x30) / 2, true),
        (SHARED + 0x300, true),
        (0x1_6100, true), // the API RAM
        (0x40_2000, false),
    ] {
        let nodes = write_world(true, word, quiet, MCU_LEAD_PAIR_WRITES);
        for i in 0..3 {
            assert_eq!(census(&nodes, i).block_writes, [0; 2], "{word:#x}, way {i}");
        }
        assert!(census(&nodes, 1).first[1] > 0, "{word:#x}");
        let nodes = write_world(false, word, quiet, MCU_LEAD_LONE_WRITES);
        for (i, n) in nodes.iter().enumerate() {
            assert_eq!(census(&nodes, i).block_writes, [0; 2], "{word:#x} alone, way {i}");
            assert!(n.mcu_lead_stats().set_back > 0, "{word:#x} alone, way {i}");
        }
    }
}

/// Beside a sleeping MCU, whose window may cross at any step, each still ends its run.
#[test]
fn writes_to_a_dsp_s_own_block_end_its_run_beside_a_sleeping_mcu() {
    let c = block_writer(0x40_2000, false);
    let a = block_writer(0x40_2000, true);
    let nodes = ways_same_at(
        &|| build([&c, &a]),
        &[("asleep", &[DSPS_APART, MCU_LEAD_PAIR_WRITES, MCU_LEAD_LONE_WRITES])],
        &[2_001, 4_007],
    );
    let s = census(&nodes, 0);
    assert_eq!(s.in_leads, 0);
    assert!(s.first[1] > 0, "{s:?}");
    assert_eq!(s.block_writes, [0; 2]);
}

/// [`mcu_reading`] releasing both DSPs, the A-DSP writing the word the MCU reads ([`dsp_writing`]) beside the C-DSP at
/// work, with the MCU's lead over both translated: a lead's DSPs' part ends at the A-DSP's write (an event), and the
/// MCU set back to the top of the step after, run again from a run's start, reads in that step what it read before the
/// A-DSP wrote, as the steps one by one have it.
#[test]
fn a_set_back_beside_both_dsps_reads_what_the_mcu_read_before_the_a_dsp_wrote() {
    let sd = sdram();
    let mut m = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (0x0C34_5504, 0x0400), (CTSI + 2, 0x0401)] {
        m.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    m.lit(2, sd + 0x1000)
        .lit(11, sd + WINDOW_AT + 2 * WRITTEN)
        .label("turn")
        .op(0xE59B_A000) // LDR r10, [r11]: the word the A-DSP writes
        .op(0xE086_600A) // ADD r6, r6, r10
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE285_5001) // ADD r5, r5, #1
        .b(0xEA, "turn");
    let code = m.done();
    let c = counting(17, 0x1000, 0x1001);
    let a = dsp_writing();
    let programs = [c.as_slice(), a.as_slice()];
    let mut slow = build_with(&code, &[], programs);
    assert!(slow.set_speed(MCU_WAIT, false));
    let mut led = build_with(&code, &[], programs);
    assert!(led.set_speed(MCU_WAIT, false) && led.set_speed(MCU_LEAD, true));
    led.set_mcu_xlat_with(McuXlatMode::On, SOON).unwrap();
    assert!(led.set_speed(MCU_LEAD_XLAT, true));
    assert!(led.set_speed(MCU_LEAD_DSPS, true));
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut led, p, &mut lines[1]);
        assert_eq!(lines[0], lines[1], "the lines by step {p}");
        let differ: Vec<String> = state(&mut slow)
            .iter()
            .zip(state(&mut led))
            .filter(|(w, g)| **w != *g)
            .map(|(w, _)| w.0.clone())
            .collect();
        assert!(
            differ.is_empty(),
            "sections {differ:?} differ at step {p}
{:?}
{:?}",
            led.mcu_lead_stats(),
            led.dsps_apart_stats()
        );
    }
    let s = led.mcu_lead_stats();
    assert!(s.both_leads > 100 && s.reruns > 10 && s.set_aside > 10, "{s:?}");
}

// --- a DSP's writes into the SDRAM with no device phase of their own (`ngfxe_node_tiku::quiet_writes`) --------------

/// The MCU beside the C-DSP it wakes: it releases the C-DSP alone, then loops reading the word the C-DSP adds to through
/// the DSPs' window, adding it to r6 and storing r6 away from the window (a word read a step early or late moves the sum
/// for good), and every 32nd turn posts mail to the C-DSP: its head in the C-DSP's API RAM, which raises the C-DSP's
/// "there is mail" (`ngfxe_node_tiku::mail`). r5 counts the turns.
fn mcu_waking() -> Vec<u32> {
    let sd = sdram();
    let mut a = Asm::default();
    for (at, v) in [(0x0C30_5504u32, 0x0400u32), (CTSI + 2, 0x0001)] {
        a.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    a.lit(2, sd + 0x1000)
        .lit(
            8,
            ngfxe_node_tiku::map::API_CDSP + 2 * (MAIL[0].cursors + ngfxe_node_tiku::mail::POST),
        )
        .op(0xE3A0_9001) // MOV r9, #1: the head
        .lit(11, sd + WINDOW_AT + 2 * WRITTEN)
        .label("turn")
        .op(0xE59B_A000) // LDR r10, [r11]: the word the C-DSP adds to
        .op(0xE086_600A) // ADD r6, r6, r10
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE315_001F) // TST r5, #31
        .op(0x01C8_90B0) // STRHEQ r9, [r8]: a post
        .b(0xEA, "turn");
    a.done()
}

/// The C-DSP the MCU wakes ([`mcu_waking`]): its stack pointers set (so a request can be taken), vector 14, bank 9's,
/// enabled and its `IDLE`'s CPU domain chosen, then a loop: in its `IDLE` until the MCU's mail, which with INTM set ends
/// it, the source acknowledged and the request cleared, work, one added to the word the MCU reads, and its `IDLE` at
/// once, as a rule in the same step.
fn dsp_woken() -> Vec<u8> {
    let mut c = Vec::new();
    put(&mut c, 0x18, 0x1000); // SP
    put(&mut c, 0x4C, 0x1100); // SSP
    put(&mut c, 0x00, 1 << 14); // IER0: vector 14
    idle(&mut c);
    let top = CODE + c.len() as u32;
    // MOV #0x100, port(#0x4094): CTSIIIDR9 bit 8, the MCU's mail, acknowledged; then IFR0's bit 14 cleared
    ins(
        &mut c,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', 0x100)],
        Some(0x4094),
    );
    put(&mut c, 0x01, 1 << 14);
    work(&mut c, 12);
    // ADD #1, *(#word): the word the MCU reads; then `IDLE`, ICR as set
    ins(
        &mut c,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(WINDOW_WORD + WRITTEN),
    );
    ins(&mut c, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
    c.extend_from_slice(&far(top));
    c
}

/// [`mcu_waking`] beside [`dsp_woken`], the MCU's lead and `quiet-writes` on, against the steps one by one with both off,
/// at every point: the lines and every section the same. The node with the lead.
fn woken_led() -> TikuNode {
    let (code, c) = (mcu_waking(), dsp_woken());
    let mut a = Vec::new();
    idle(&mut a);
    again(&mut a);
    let programs = [c.as_slice(), a.as_slice()];
    let node = || {
        let mut n = build_with(&code, &[], programs);
        // the MCU's mail to the C-DSP raises the C-DSP's line alone
        n.fab_mut().d.ctsi.part.adsp_mask[8] = 1 << 8;
        assert!(n.set_speed(MCU_WAIT, false));
        n
    };
    let mut slow = node();
    assert!(slow.set_speed(MCU_LEAD, false) && slow.set_speed(QUIET_WRITES, false));
    let mut led = node();
    assert!(led.set_speed(MCU_LEAD, true) && led.set_speed(QUIET_WRITES, true));
    let mut lines = [Vec::new(), Vec::new()];
    for &p in &POINTS {
        run(&mut slow, p, &mut lines[0]);
        run_beside(&mut led, p, &mut lines[1]);
        assert_eq!(lines[0], lines[1], "the lines by step {p}");
        for (w, g) in state(&mut slow).iter().zip(state(&mut led)) {
            assert!(*w == g, "section {} differs at step {p}", w.0);
        }
    }
    assert_eq!(slow.fab().ends.quiet_writes, [[0; 4]; 2], "the rule off");
    led
}

/// A DSP's write into the SDRAM with `quiet-writes` on has no device phase of its own, and the MCU reads the word in the
/// steps' order all the same: the C-DSP adds to the word the MCU reads inside the MCU's leads, each write ends the
/// DSP's part in its step (its wait passes the step's end, so its `IDLE` falls in the next), and the MCU is set back to
/// the step after it. Exact against the steps one by one with the rule off.
#[test]
fn a_dsp_s_write_into_the_sdram_takes_no_phase_and_keeps_its_order() {
    let led = woken_led();
    let (s, quiet) = (led.mcu_lead_stats(), led.fab().ends.quiet_writes[0][0]);
    let woken = led.dsp_agents().unwrap()[0].agent.stats().wakes;
    assert!(
        woken > 100 && quiet >= woken,
        "{woken} wake(s), {quiet} write(s) that touched nothing"
    );
    assert!(s.leads > 100 && s.set_back > woken, "{woken} wake(s); {s:?}");
}

// --- one DSP's writes into the code the other runs (`ngfxe_node_tiku::dsp_bus`'s peer writes) -----------------------

/// A routine's one instruction at data word `routine`, in the memory both DSPs reach, rewritten by one DSP and called by
/// the other in a loop: the writer puts `RET` after it, then `ADD #1, AC2` and `ADD #2, AC3` there in turns, work
/// between; the caller sets its stacks up and calls it again and again. The programs, C-DSP first, the writer's first
/// with `c_writes`.
fn peer_programs(routine: u32, c_writes: bool) -> [Vec<u8>; 2] {
    let mut w = Vec::new();
    put(&mut w, routine + 1, 0x4804); // RET
    for add in [0x4012, 0x4023] {
        put(&mut w, routine, add);
        work(&mut w, 60);
    }
    again(&mut w);
    let mut c = Vec::new();
    ins(&mut c, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None); // MOV #7000h, SP
    ins(&mut c, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None); // MOV #7400h, SSP
    work(&mut c, 5);
    let top = CODE + c.len() as u32;
    let to = 2 * routine;
    c.extend_from_slice(&[0x6C, (to >> 16) as u8, (to >> 8) as u8, to as u8]); // CALL P24
    work(&mut c, 2);
    c.extend_from_slice(&far(top));
    if c_writes { [w, c] } else { [c, w] }
}

/// The caller's AC2 and AC3 (the routine's two forms' runs, the second's counted twice).
fn caller_counts(n: &TikuNode, c_writes: bool) -> (u64, u64) {
    let r = n.dsp_agents().unwrap()[usize::from(c_writes)].agent.core().regs();
    (r.ac[2], r.ac[3])
}

/// One DSP rewriting code the other runs, in the RAM they share and in the SDRAM window, each way round: the other runs
/// the code as rewritten, both forms by turns, the steps one by one, the batch by turns, apart and always set back
/// agreeing at every point; the writes were owed to the other's decoded code and met it. Without that
/// (`dsp-code.own`, the node before the fix) the caller runs the form it first decoded alone.
#[test]
fn code_the_other_dsp_rewrites_runs_as_rewritten() {
    for (memory, routine) in [
        ("the shared RAM", SHARED + 0x100),
        ("the SDRAM window", WINDOW_WORD + 0x100),
    ] {
        for c_writes in [true, false] {
            let [c, a] = peer_programs(routine, c_writes);
            let who = format!("{memory}, the {} writing", if c_writes { "C-DSP" } else { "A-DSP" });
            let nodes = apart_same([&c, &a], &|_| {});
            for n in &nodes {
                let (two, three) = caller_counts(n, c_writes);
                assert!(two > 100 && three > 100, "{who}: AC2 {two:#x}, AC3 {three:#x}");
                let e = &n.fab().ends;
                let k = usize::from(!c_writes);
                assert!(
                    e.peer[k] > 100 && e.peer_met[k ^ 1] > 100,
                    "{who}: {:?} {:?}",
                    e.peer,
                    e.peer_met
                );
            }
            let stale = apart_same([&c, &a], &|n| assert!(n.set_speed(DSP_CODE_OWN, true)));
            for n in &stale {
                let (two, three) = caller_counts(n, c_writes);
                assert!(
                    two > 100 && three == 0,
                    "{who}, as before: AC2 {two:#x}, AC3 {three:#x}"
                );
            }
        }
    }
}

// --- a DSP's writes another master sees, quiet (`ngfxe_node_tiku::quiet_writes`) ------------------------------------

/// DSP `k` adding one in turns, work between, to a word of its API RAM, of its block where the MCU's window shows it, of
/// the RAM the two share and of the SDRAM window, after the last two each keeping the other's word there as it finds it;
/// and posting mail each round, to the MCU (its head in its API RAM) and to the other DSP (its cursor in the DSPs'
/// mailbox), each post a line raised (`ngfxe_node_tiku::mail`).
fn writing(k: u32) -> Vec<u8> {
    let add = |p: &mut Vec<u8>, word: u32| {
        // ADD #1, *(#word)
        ins(
            p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 1)],
            Some(word),
        );
    };
    let mut p = Vec::new();
    for (word, theirs) in [
        (0x1_6100 + k, None),
        (0x40_2000 + k, None),
        (SHARED + 0x300 + k, Some(SHARED + 0x300 + (k ^ 1))),
        (WINDOW_WORD + 0x200 + k, Some(WINDOW_WORD + 0x200 + (k ^ 1))),
    ] {
        add(&mut p, word);
        if let Some(o) = theirs {
            // MOV *(#o), AR1; MOV AR1, *(#keep): the other's word, kept in its own RAM
            ins(&mut p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(o));
            ins(
                &mut p,
                "1100SSSS MMMMMMMM",
                &[(b'S', 9), (b'M', ABS23)],
                Some(0x3000 + (o & 0xF)),
            );
        }
        work(&mut p, 20);
    }
    add(
        &mut p,
        0x1_6000 + MAIL[k as usize].cursors + ngfxe_node_tiku::mail::HEAD,
    );
    let post = if k == 0 {
        ngfxe_node_tiku::mail::POST
    } else {
        ngfxe_node_tiku::mail::HEAD
    };
    add(&mut p, SHARED + DSPS.cursors + post);
    work(&mut p, 20);
    again(&mut p);
    p
}

/// `programs` beside the waiting MCU with `quiet-writes` on, and with each of its rows off in turn, each way of
/// [`WAYS`] ([`apart_off`] but for what it turns on): every section and line at every point as
/// the steps one by one with the rule off. That node, and the others with what they are, every row on by turns first.
fn quiet_writes_same(programs: [&[u8]; 2]) -> (TikuNode, Vec<(String, TikuNode)>) {
    let new = |levers: &[&str], rows_off: Option<&str>| {
        let mut n = build(programs);
        apart_off(&mut n);
        for l in levers {
            assert!(n.set_speed(l, true));
        }
        if let Some(r) = rows_off {
            assert!(n.set_speed(&format!("{QUIET_WRITES}.{r}"), false));
        }
        n
    };
    let mut slow = new(&[], None);
    assert!(slow.set_speed(DSP_BATCH, false) && slow.set_speed(QUIET_WRITES, false));
    let settings: Vec<Option<&str>> = core::iter::once(None)
        .chain(ngfxe_node_tiku::quiet_writes::ROWS.iter().map(|(r, _)| Some(*r)))
        .collect();
    let mut nodes: Vec<(String, TikuNode, Vec<String>)> = WAYS
        .iter()
        .flat_map(|(way, levers)| {
            settings.iter().map(move |off| {
                let who = format!(
                    "{way}, {}",
                    off.map_or(String::from("every row on"), |r| format!("{r} off"))
                );
                (who, new(levers, *off), Vec::new())
            })
        })
        .collect();
    let mut said = Vec::new();
    for &p in &POINTS {
        assert_eq!(run(&mut slow, p, &mut said), 0);
        let want = state(&mut slow);
        for (who, n, lines) in &mut nodes {
            let _ = run(n, p, lines);
            assert_eq!(said, *lines, "the lines by step {p}, {who}");
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, {who}", w.0);
            }
        }
    }
    (slow, nodes.into_iter().map(|(who, n, _)| (who, n)).collect())
}

/// Both DSPs [`writing`]: [`quiet_writes_same`], and with every row on, each row's writes touched nothing, from each DSP,
/// and fewer device phases ran.
#[test]
fn quiet_writes_leave_the_machine_as_the_rule_off() {
    let (c, a) = (writing(0), writing(1));
    let (slow, nodes) = quiet_writes_same([&c, &a]);
    let (_, on) = &nodes[0];
    let (e, base) = (&on.fab().ends, &slow.fab().ends);
    for (k, rows) in e.quiet_writes.iter().enumerate() {
        assert!(rows.iter().all(|&n| n > 50), "DSP {k}'s quiet writes by row: {rows:?}");
    }
    let phases = |e: &ngfxe_node_tiku::run_ends::RunEnds| e.phases.iter().sum::<u64>();
    assert!(
        phases(e) < phases(base),
        "device phases {} with the rule, {} without",
        phases(e),
        phases(base)
    );
}

/// One DSP posting mail to the other, idle, between stretches of work, each way round (the programs of
/// [`mail_between_the_dsps_wakes_the_other_in_its_step`] and [`mail_to_the_c_dsp_wakes_it_for_the_next_step`]): with
/// `quiet-writes` the post's write touches no step, and the line it raises wakes the other DSP where the rule off wakes
/// it ([`quiet_writes_same`]).
#[test]
fn a_post_wakes_the_other_dsp_where_it_did_with_quiet_writes() {
    for (k, ack) in [(0usize, 1), (1, 0x80)] {
        let cursor = SHARED + DSPS.cursors + if k == 0 { 0 } else { ngfxe_node_tiku::mail::HEAD };
        let mut poster = Vec::new();
        for head in [1, 2] {
            work(&mut poster, 200);
            put(&mut poster, cursor, head);
            put(&mut poster, SHARED + 0x80 + k as u32, head);
            work(&mut poster, 50);
            port(&mut poster, 0x4094, ack); // CTSIIIDR9: the other's line down again
        }
        again(&mut poster);
        // the idler wakes to run: its stacks set and vector 14, bank 9's, enabled, its request cleared after each wake
        let mut idler = Vec::new();
        put(&mut idler, 0x18, 0x1000); // SP
        put(&mut idler, 0x4C, 0x1100); // SSP
        put(&mut idler, 0x00, 1 << 14); // IER0
        let top = CODE + idler.len() as u32;
        idle(&mut idler);
        put(&mut idler, 0x01, 1 << 14); // IFR0
        work(&mut idler, 20);
        idler.extend_from_slice(&far(top));
        let programs = if k == 0 { [&poster, &idler] } else { [&idler, &poster] };
        let (_, nodes) = quiet_writes_same([programs[0].as_slice(), programs[1].as_slice()]);
        let (_, on) = &nodes[0];
        let g = &on.dsp_agents().unwrap()[1 - k].agent;
        let (woke, ran) = (g.stats().wakes, g.core().instret());
        assert!(
            woke > 4 && ran > 1_000,
            "the {} woke {woke} time(s), {ran} instruction(s)",
            if k == 0 { "A-DSP" } else { "C-DSP" }
        );
        assert!(on.fab().ends.quiet_writes[k][3] > 4, "{:?}", on.fab().ends.quiet_writes);
    }
}

/// The C-DSP posting mail to the A-DSP, which is at work, not idle: the A-DSP adds `IFR0` (vector 14's request, bank 9's
/// line, latched at its rise) to AC0 again and again, so AC0 counts its turns from the line's rise. With `quiet-writes`
/// the post's write touches no step, and the A-DSP sees the line in the step the rule off shows it, as the DSPs are
/// sampled after a run that raised one ([`quiet_writes_same`]).
#[test]
fn a_post_reaches_the_other_dsp_at_work_where_it_did_with_quiet_writes() {
    let cursor = SHARED + DSPS.cursors;
    let mut poster = Vec::new();
    for head in [1, 2, 3] {
        work(&mut poster, 200);
        put(&mut poster, cursor, head);
        work(&mut poster, 50);
        port(&mut poster, 0x4094, 1); // CTSIIIDR9 bit 0, the A-DSP's source: its line down again
    }
    again(&mut poster);
    let mut worker = Vec::new();
    // ADD *(#IFR0), AC0, AC0
    ins(
        &mut worker,
        "11010110 MMMMMMMM DDDDSSSS",
        &[(b'M', ABS23), (b'D', 0), (b'S', 0)],
        Some(0x0001),
    );
    work(&mut worker, 1);
    again(&mut worker);
    let (_, nodes) = quiet_writes_same([&poster, &worker]);
    let (_, on) = &nodes[0];
    let ac0 = on.dsp_agents().unwrap()[1].agent.core().regs().ac[0];
    assert!(ac0 > 0x4000 * 100, "AC0 {ac0:#x}");
    assert!(on.fab().ends.quiet_writes[0][3] > 2, "{:?}", on.fab().ends.quiet_writes);
}

/// The A-DSP posting mail to the C-DSP, which is at work, not idle: the C-DSP adds `IFR0` (vector 14's request, bank 9's
/// line, latched at its rise) to AC0 again and again, so AC0 counts its turns from the line's rise. In a window the post
/// reaches the C-DSP from the step after it, the C-DSP set back: it sees the line in that step, as by turns.
#[test]
fn a_post_from_the_a_dsp_reaches_the_c_dsp_at_work_in_the_step_after() {
    let cursor = SHARED + DSPS.cursors + ngfxe_node_tiku::mail::HEAD;
    let mut poster = Vec::new();
    for head in [1, 2, 3] {
        work(&mut poster, 200);
        put(&mut poster, cursor, head);
        put(&mut poster, SHARED + 0x81, head);
        work(&mut poster, 50);
        port(&mut poster, 0x4094, 0x80); // CTSIIIDR9: the C-DSP's line down again
    }
    again(&mut poster);
    let mut worker = Vec::new();
    // ADD *(#IFR0), AC0, AC0
    ins(
        &mut worker,
        "11010110 MMMMMMMM DDDDSSSS",
        &[(b'M', ABS23), (b'D', 0), (b'S', 0)],
        Some(0x0001),
    );
    work(&mut worker, 1);
    again(&mut worker);
    let nodes = apart_same([&worker, &poster], &|_| {});
    let ac0 = nodes[1].dsp_agents().unwrap()[0].agent.core().regs().ac[0];
    assert!(ac0 > 0x4000 * 100, "AC0 {ac0:#x}");
    let s = census(&nodes, 1);
    assert!(s.back > 0, "{s:?}");
}

/// The C-DSP writing its idle configuration into its RHEA bridge between stretches of work, the A-DSP's first access to
/// a port no block declares among its: that access prints a line and is an event, so the C-DSP is set back, and its run
/// again passes the bridge's accesses with the A-DSP's line waiting, as its first run did with nothing waiting; every
/// section and line the steps' one by one.
#[test]
fn the_c_dsp_s_run_again_passes_its_bridge_with_the_a_dsp_s_line_waiting() {
    let mut c = Vec::new();
    work(&mut c, 10);
    port(&mut c, 1, 1); // RHEA_ICR
    again(&mut c);
    let mut a = Vec::new();
    work(&mut a, 40);
    port(&mut a, 0x2B00, 1); // 0x0C345600: no row (its first access prints)
    work(&mut a, 25);
    again(&mut a);
    let nodes = apart_same([&c, &a], &|_| {});
    let s = census(&nodes, 1);
    assert!(s.back > 0 && s.bridge > 0, "{s:?}");
}

/// **The granules saved ahead** (`dsps-apart.recent`): the same as the steps, set back in every window and with the blocks
/// two steps late too, granules saved ahead in each.
#[test]
fn granules_saved_ahead_are_put_back_as_any() {
    let (c, a) = granules_programs();
    let ways: &[(&str, &[&str])] = &[
        ("normal", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS]),
        ("prepare", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_RECENT]),
        (
            "back",
            &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_RECENT, DSPS_APART_BACK],
        ),
        (
            "delayed",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                DSPS_APART_RECENT,
                DSPS_APART_BACK,
                "dsps-apart.first-blocks.after.2",
            ],
        ),
    ];
    let nodes = ways_same_at(&|| granules_node(&c, &a), ways, &POINTS);
    assert_eq!(census(&nodes, 0).prepared, 0);
    for i in 1..=3 {
        let s = census(&nodes, i);
        assert!(s.prepared > 0, "case {i}: {s:?}");
        if i != 1 {
            assert!(s.back > 0);
        }
    }
}

/// **MFI, the coder and the SCU reached from the first run's blocks** (`dsps-apart.radio`): every section and line the
/// steps', set back in every window too, and with every switch of the first run's blocks on.
#[test]
fn the_radio_s_ports_in_the_first_run_s_blocks_take_the_same_journal() {
    let mut c = Vec::new();
    stacks(&mut c);
    let round = IN_RAM + c.len() as u32;
    let mut ops = radio_rounds();
    ops.truncate(ops.len() - far(CODE).len());
    c.extend_from_slice(&ops);
    c.extend_from_slice(&far(round));
    let mut a = Vec::new();
    work(&mut a, 40);
    port(&mut a, 0x4094, 1);
    again(&mut a);
    let enter = far(IN_RAM);
    let new = || {
        let mut n = build_net(&mcu(), &[], [&enter, &a], true);
        on_air(&mut n);
        let f = n.fab_mut();
        let iram = f.ids.cdsp_iram;
        f.stores.bytes_mut(iram)[IN_RAM as usize..][..c.len()].copy_from_slice(&c);
        for k in 0..2 {
            assert!(n.use_dsp_executor(k, ngfxe_xlat::exec::Safe::new(), Some(1)));
        }
        n
    };
    let ways: &[(&str, &[&str])] = &[
        ("off", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS]),
        ("on", &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_RADIO]),
        (
            "back",
            &[DSPS_APART, DSPS_APART_FIRST_BLOCKS, DSPS_APART_RADIO, DSPS_APART_BACK],
        ),
        (
            "both",
            &[
                DSPS_APART,
                DSPS_APART_FIRST_BLOCKS,
                DSPS_APART_RADIO,
                DSPS_APART_READS,
                MCU_LEAD_PAIR_WRITES,
                DSPS_APART_RECENT,
                DSPS_APART_BACK,
            ],
        ),
    ];
    let nodes = ways_same_at(&new, ways, &POINTS);
    assert_eq!(census(&nodes, 0).port_blocks, [0, 0]);
    for i in 1..=3 {
        let s = census(&nodes, i);
        assert!(s.port_blocks.iter().all(|n| *n > 0), "case {i}: {s:?}");
        if i > 1 {
            assert!(s.back > 0 && s.devices_back > 0, "{s:?}");
        }
        assert_eq!(s.replay_differs, 0);
    }
}
