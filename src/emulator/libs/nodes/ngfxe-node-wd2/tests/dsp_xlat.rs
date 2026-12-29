// SPDX-License-Identifier: MPL-2.0

//! The DSP's translated code (`ngfxe_node_wd2::dsp_xlat`) in the runs of the switch `dsp-batch`, against the machine's own
//! steps, on programs made here ([`support::two`]): every section the same at each point, and blocks really made and run.
//! The executor is the safe one, a block made at an address's first meeting.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use support::asm::Asm;
use support::mcu::restore;
use support::two::*;

use ngfxe_emu_bus::View;
use ngfxe_emu_core::inspect::{Inspect, Inspection, names};
use ngfxe_emu_core::{Node, PhoneIo};
use ngfxe_ip_upp::mfi;
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_node_wd2::dsp_views::{FLASH_WINDOW, LARGE_RAM, SDRAM_WINDOW};
use ngfxe_node_wd2::dsp_xlat::DspRam;
use ngfxe_node_wd2::levers::{self, DSP_BATCH, DSP_XLAT};
use ngfxe_node_wd2::{Wd2Node, Wd2Options};
use ngfxe_subsys_lead3::instance::IO;
use ngfxe_xlat::exec::{Caps, Code, Counted, Ctx, Executor, Job, Made, MadeBack, Safe};
use ngfxe_xlat::guest::Block as _;
use ngfxe_xlat::ir::Func;
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::front::Block;
use ngfxe_xlat_c55x::wire::{Copied, CopyBus, Maker};

/// The node of `make` step by step, against the batch interpreted and in blocks, every section the same at each of
/// `points`; the last, at least one in `share` of whose DSP's instructions ran in blocks.
fn same_in_blocks(make: &dyn Fn() -> Wd2Node, share: u64, points: &[u64]) -> Wd2Node {
    let [_, fast] = same(make, [&[], &[BLOCKS]], points);
    let (blocks, all, made) = ran(&fast);
    assert!(
        made > 1 && blocks > all / share,
        "{blocks} of {all} instructions in {made} blocks\n{}",
        fast.dsp_xlat_report().unwrap()
    );
    fast
}

/// The DSP at its memory, the words it shares with the MCU and a port, while the MCU waits for a timer.
#[test]
fn a_dsp_at_work_runs_in_blocks_as_in_the_steps() {
    let p = dsp();
    for (period, turns) in [(4_001, 30), (1_607, 5), (90_001, 200)] {
        let n = same_in_blocks(
            &|| stacked(build(&at_the_timer(period, turns, Meets::Waited), &p), CODE),
            2,
            &[2_001, 33_331, 80_003, 200_009],
        );
        assert!(own(&n, 0x3000) > 50, "{period}");
    }
}

/// The DSP's posts: the API RAM, whose words no block touches, and the head whose move wakes the MCU in its step.
#[test]
fn the_dsp_s_mail_is_the_interpreter_s_in_its_step() {
    let n = same_in_blocks(
        &|| stacked(build(&at_the_mail(5, Some(Meets::Waited)), &posts(60)), CODE),
        2,
        &[2_001, 33_331, 200_009, 600_011],
    );
    assert!(n.fab().word(0x0A00_1020).unwrap() > 5);
}

/// The DSP woken from its `IDLE` by the codec interface's frames, most of whose instructions there are the `NOP`s the core
/// passes as time, and interrupted by them at its work.
#[test]
fn the_codec_interface_s_frames_reach_the_blocks_at_their_steps() {
    let waits = at_the_timer(200_003, 9, Meets::Waited);
    let n = same_in_blocks(
        &|| codec_beside(&waits, 400),
        200,
        &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
    );
    assert!(own(&n, FRAMES) > 40);
    let n = same_in_blocks(
        &|| interrupted_beside(&waits, 0x1000, 0x1100),
        2,
        &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
    );
    assert!(own(&n, FRAMES) > 40 && own(&n, 0x3000) > 50);
}

/// The MCU writes the DSP's code while the DSP runs it: the blocks over it are dropped, as the core's decoded bundles are.
#[test]
fn the_mcu_s_write_to_the_dsp_s_code_drops_its_blocks() {
    let points: Vec<u64> = (1..12).map(|k| k * 20_011).collect();
    let n = same_in_blocks(&|| stacked(rewritten(30_011), LOOP), 2, &points);
    let (turns, sum) = (own(&n, TURNS), own(&n, SUM));
    assert!(turns > 500 && sum > 5 * turns, "{sum} in {turns} turns");
    let r = n.dsp_xlat_report().unwrap();
    assert!(!r.contains(" 0 dropped"), "{r}");
}

/// The MCU programs the die the DSP's code lies in: until the program ends the die answers its status, and a fill of the
/// instruction cache there is counted. The blocks' fills find the die as the steps' do.
#[test]
fn a_block_in_the_flash_window_finds_the_die_as_it_is() {
    let make = || stacked(beside_a_program(30_011), FLASH_LOOP);
    let points: Vec<u64> = (1..12).map(|k| k * 20_011).collect();
    let n = same_in_blocks(&make, 2, &points);
    let mut slow = make();
    run(&mut slow, points[10]);
    let busy = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().n_flash_fetch_busy;
    assert!(own(&n, TURNS) > 500 && busy(&n) > 0);
    assert_eq!(busy(&n), busy(&slow));
}

/// The transmit FIFO's port.
const TXSR: u32 = 0x8480 + mfi::tx::TXSR / 2;
/// AR0 among the registers' words.
const AR: u32 = 0x10;

/// Another page's words from `table` on copied to the transmit FIFO's port as the firmware's transmit refill does it,
/// `turns` + 1 at a time in a repeat and once beside it, for good.
fn refills(table: u32, turns: u32) -> Vec<u8> {
    let mut p = Vec::new();
    for k in 0..4 {
        put(&mut p, table + k, 0x1111 * (k + 1));
    }
    let top = CODE + p.len() as u32;
    ins(&mut p, "0001011E xxxxxkkk kkkk0001", &[(b'k', table >> 16)], None); // MOV #page, MDP05
    put(&mut p, AR + 2, table & 0xFFFF);
    put(&mut p, AR + 4, TXSR);
    // MOV *AR2+, port(*AR4)
    let fields = [(b'm', dual_indirect(2, 1)), (b'n', dual_indirect(4, 0))];
    let copy = encode_bits("10000000 mmmmmmnn nnnn01xx", &fields, false, None, &[Qual::PortWrite]).unwrap();
    p.extend_from_slice(copy.bytes());
    ins(&mut p, "0100110E kkkkkkkk", &[(b'k', turns)], None); // RPT #turns
    p.extend_from_slice(copy.bytes());
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(top));
    p
}

/// A bundle that reads another page's word and writes a port, in blocks as in the steps: alone, in a repeat the block
/// unrolls and in one it holds, its table in the DSP's two outer memories and in the MCU's, which waits.
#[test]
fn a_port_written_beside_a_far_read_runs_in_blocks() {
    let waits = at_the_timer(4_001, 30, Meets::Waited);
    for table in [0x2_0140, LARGE_RAM / 2 + 0x900, SDRAM_WINDOW / 2 + 0x140] {
        for turns in [3, 99] {
            // every bundle but the turn's few others is the pair: interpreted, they would be most
            let n = same_in_blocks(
                &|| stacked(build(&waits, &refills(table, turns)), CODE),
                2,
                &[2_001, 33_331, 80_003],
            );
            assert!(own(&n, 0x3000) > 20, "{table:#x}, {turns}");
        }
    }
}

/// A port that nothing answers at stops the DSP: a block leaves the bundle to the interpreter, the read beside it and its
/// waits taken back. Every port of this die has its row, so the DSP's view of them is emptied under a loop in blocks.
#[test]
fn a_port_refused_beside_a_far_read_takes_the_read_back() {
    for table in [LARGE_RAM / 2 + 0x900, SDRAM_WINDOW / 2 + 0x140] {
        let p = refills(table, 3);
        let make = || stacked(build(&at_the_timer(4_001, 30, Meets::Waited), &p), CODE);
        let [mut fast] = same(&make, [&[BLOCKS]], &[20_011]);
        let mut slow = make();
        run(&mut slow, 20_011);
        let turns = own(&fast, 0x3000);
        assert!(turns > 50 && ran(&fast).0 * 2 > ran(&fast).1, "{table:#x}: {turns}");
        let [one, other] = [&mut slow, &mut fast].map(|n| {
            let io = &mut n.fab_mut().dsp.as_deref_mut().unwrap().views[IO];
            *io = View::with_geometry(io.id(), io.space(), io.geometry());
            run_to_stop(n, 33_331).expect("the port's write stops the DSP")
        });
        assert_eq!(one, other, "{table:#x}");
        assert!(one.contains("nothing decodes it"), "{one}");
        assert!(state(&mut slow) == state(&mut fast), "{table:#x}, stopped");
        assert!(own(&fast, 0x3000) - turns < 2, "{table:#x}");
    }
}

/// The entries a profile's header counts, every translator's together.
fn entries(profile: &[u8]) -> u32 {
    assert_eq!(profile.get(..4), Some(&b"XLPD"[..]));
    u32::from_le_bytes(profile[4..8].try_into().unwrap())
}

/// The profile a run keeps, given to a second node: the DSP's blocks are made at their first meetings, where without it
/// none would be, the machine the same; the second node's own profile loses none of them.
#[test]
fn a_kept_profile_makes_a_later_node_s_blocks_at_their_first_meeting() {
    const END: u64 = 80_003;
    let code = at_the_timer(4_001, 30, Meets::Waited);
    let start = |kept: Option<Vec<u8>>, hot: u32| {
        let o = Wd2Options {
            xlat_profile: kept,
            ..Wd2Options::default()
        };
        let mut n = stacked(build_set(&code, &dsp(), None, &o), CODE);
        assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(Safe::new(), hot));
        run(&mut n, END);
        n
    };
    let kept = |n: &Wd2Node| match n.inspect("wd2.dsp", names::XLAT_PROFILE) {
        Some(Inspection::Bytes(b)) => b,
        other => panic!("{other:?}"),
    };
    let mut first = start(None, 1);
    let profile = kept(&first);
    assert!(entries(&profile) > 1);
    let (cold, mut warm) = (start(None, 60_000), start(Some(profile.clone()), 60_000));
    assert_eq!(ran(&cold).2, 0);
    assert_eq!(entries(&kept(&cold)), 0);
    let (blocks, all, made) = ran(&warm);
    assert!(made > 1 && blocks > all / 2, "{blocks} of {all} in {made} blocks");
    assert!(entries(&kept(&warm)) >= entries(&profile));
    assert!(state(&mut first) == state(&mut warm));
}

/// The safe executor with makings away, each done at once and handed back when the run next asks: the blocks of a kept
/// profile are made ahead of their first meeting, from the state it names.
#[derive(Default)]
struct Away {
    safe: Safe,
    /// The makings done, each with the asking it is handed back at.
    back: Vec<(u64, MadeBack<Block, Code>)>,
    /// How many askings each making stays away for beyond the next, and those there were.
    late: u64,
    asked: u64,
    /// None is handed back, and they count against the limit of the makings at once.
    kept: bool,
    /// The makings come as their copies, made by the maker of a page's second worker.
    copied: bool,
    /// A making has one round: it may not come back for more bundles.
    once: bool,
    /// How often it was asked for its caps, and the makings it took.
    told: Arc<[AtomicU64; 2]>,
}

impl Away {
    /// Making `id` done, to be handed back.
    fn take(&mut self, id: u64, made: Made<Block>) -> bool {
        self.told[1].fetch_add(1, Relaxed);
        let code = match &made {
            Made::Block(b, _) => Some(Executor::<Dsp>::compile(&mut self.safe, b.func())),
            _ => None,
        };
        self.back.push((self.asked + self.late, (id, made, code)));
        true
    }
}

type Dsp = C55x<DspRam>;

impl Executor<Dsp> for Away {
    type Code = Code;
    fn caps(&self) -> Caps {
        self.told[0].fetch_add(1, Relaxed);
        Caps {
            makes_away: true,
            // else no limit on the makings at once, which the run's own would fill here
            answers_soon: self.kept,
            makes_from_copies: self.copied,
            rounds_away: !self.once,
            ..Executor::<Dsp>::caps(&self.safe)
        }
    }
    fn compile(&mut self, f: &Func) -> Code {
        Executor::<Dsp>::compile(&mut self.safe, f)
    }
    fn run(&mut self, code: &Code, ctx: &mut Ctx<'_, Dsp>) -> u16 {
        self.safe.run(code, ctx)
    }
    fn make_away(&mut self, id: u64, job: Job<Block>) -> bool {
        assert!(!self.copied, "as its copies");
        self.take(id, job())
    }
    fn make_copied(&mut self, id: u64, copied: &Copied, _: &dyn Fn() -> Made<Block>) -> bool {
        assert!(copied.bundles.is_sorted_by(|a, b| a.pc < b.pc), "each bundle once");
        self.take(id, Maker::<CopyBus>::new().make(copied))
    }
    fn made(&mut self, out: &mut Vec<MadeBack<Block, Code>>) {
        if !self.kept {
            let now = self.asked;
            self.asked += 1;
            let all = core::mem::take(&mut self.back);
            let (back, stay): (Vec<_>, Vec<_>) = all.into_iter().partition(|b| b.0 <= now);
            self.back = stay;
            out.extend(back.into_iter().map(|b| b.1));
        }
    }
}

/// A kept profile names every register its blocks were made from: made ahead from it, they are the blocks the run enters, and
/// it makes no other. The DSP turns through the full-rate speech decoder's bundle, a circular pointer in it at rest on an
/// accumulator's word, which a block takes at its buffer's start and its index.
#[test]
fn the_blocks_of_a_kept_profile_are_the_ones_the_run_enters() {
    const END: u64 = 80_003;
    /// `MACR.CR *AR7, *CDP+, AC1 :: MACR *AR0+, *CDP+, AC3`.
    const FILTER: &str = "10000011 mmmmmmnn nnnn00cc uwddbbgr";
    let mut p = Vec::new();
    // the buffers' sizes and starts and the pointers, as registers in memory: AR7's word is AC3's high one, 29h
    for (word, v) in [
        (0x19, 8),      // BK03
        (0x30, 4),      // BK47
        (0x31, 8),      // BKC
        (0x32, 0x3100), // BSA01
        (0x35, 0x20),   // BSA67
        (0x36, 0x3200), // BSAC
        (0x10, 1),      // AR0
        (0x17, 0x09),   // AR7
        (0x27, 2),      // CDP
    ] {
        put(&mut p, word, v);
    }
    let top = CODE + p.len() as u32;
    let fields = [(b'm', 7 << 3), (b'n', 1), (b'c', 1), (b'd', 1), (b'b', 3), (b'r', 1)];
    for _ in 0..4 {
        let bundle = encode_bits(FILTER, &fields, false, None, &[Qual::Cr]).unwrap();
        p.extend_from_slice(bundle.bytes());
    }
    add_one(&mut p, TURNS);
    p.extend_from_slice(&far(top));
    let start = |kept: Option<Vec<u8>>| {
        let o = Wd2Options {
            xlat_profile: kept,
            ..Wd2Options::default()
        };
        let code = at_the_timer(4_001, 30, Meets::Waited);
        let mut n = stacked(build_set(&code, &p, None, &o), CODE);
        assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(Away::default(), 1));
        run(&mut n, END);
        let profile = n.xlat_profile().unwrap();
        let names = u64::from(entries(&profile));
        (n, profile, names)
    };
    let (mut first, profile, kept) = start(None);
    let (blocks, all, made) = ran(&first);
    assert!(
        made > 1 && made == kept && blocks > all / 2,
        "{blocks} of {all} in {made} of {kept}"
    );
    assert!(own(&first, TURNS) > 500);
    let (mut again, _, after) = start(Some(profile));
    let report = again.dsp_xlat_report().unwrap();
    assert!(
        report.contains("handed off ahead") && !report.contains("(0 handed off"),
        "{report}"
    );
    assert_eq!((ran(&again).2, after), (kept, kept), "{report}");
    assert!(state(&mut first) == state(&mut again));
}

/// Blocks made away take their places as they come back: one each, and one for every link they may be given.
#[test]
fn the_blocks_made_away_take_their_places() {
    let mut n = stacked(build(&at_the_timer(4_001, 30, Meets::Waited), &dsp()), CODE);
    let (exec, places) = Counted::new(Away::default());
    assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(exec, 1));
    run(&mut n, 80_003);
    let made = ran(&n).2;
    assert!(
        made > 1 && u64::from(places.taken()) > made,
        "{} of {made}",
        places.taken()
    );
}

/// A making's copies read on past its block's end. Words the DSP writes in a page that only they reached are no code: no
/// write there has a block looked at again, and each is looked at once, at its first entry.
#[test]
fn the_words_only_a_making_s_copies_reached_are_no_code() {
    const END: u64 = 200_009;
    const PAGE: usize = 256;
    assert_eq!(CODE as usize % PAGE, 0);
    let behind = (CODE + PAGE as u32) / 2;
    let mut p = vec![0x20; 100]; // NOPs
    work(&mut p, 20);
    add_one(&mut p, TURNS);
    add_one(&mut p, behind);
    p.extend_from_slice(&far(CODE));
    // to the page's end `MOV AR1, AR1`s, two bytes each: more than the block's own mark covers behind it, fewer than the
    // copies of a making reach
    p.resize(p.len().next_multiple_of(2), 0x20);
    assert!((PAGE - 130..PAGE - 70).contains(&p.len()), "{}", p.len());
    p.extend([0x22, 0x99].into_iter().cycle().take(PAGE - p.len()));
    let make = || stacked(build(&at_the_timer(4_001, 30, Meets::Waited), &p), CODE);
    let mut slow = make();
    run(&mut slow, END);
    let mut n = make();
    assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(Away::default(), 1));
    run(&mut n, END);
    let (blocks, all, made) = ran(&n);
    let report = n.dsp_xlat_report().unwrap();
    assert!(
        made > 1 && blocks > all / 2 && own(&n, behind) > 500,
        "{blocks} of {all} in {made}: {report}"
    );
    let checks = report
        .split(" content check(s)")
        .next()
        .and_then(|t| t.rsplit(' ').next());
    let checks: u64 = checks.unwrap().parse().unwrap();
    assert!(checks <= made, "{checks} looks at {made} blocks: {report}");
    assert!(state(&mut slow) == state(&mut n));
}

/// The executor is asked what it does once a making, and not at all for a place put off: in a page each asking is some
/// calls out of the module.
#[test]
fn a_making_asks_the_executor_once() {
    for kept in [false, true] {
        let mut n = stacked(build(&at_the_timer(4_001, 30, Meets::Waited), &dsp()), CODE);
        let exec = Away {
            kept,
            ..Away::default()
        };
        let told = Arc::clone(&exec.told);
        let (exec, _) = Counted::new(exec);
        assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(exec, 1));
        let before = told[0].load(Relaxed);
        run(&mut n, 80_003);
        let [asked, makings] = [told[0].load(Relaxed) - before, told[1].load(Relaxed)];
        let report = n.dsp_xlat_report().unwrap();
        // and once at the first block that came back, for its places
        assert!(
            makings > 1 && asked == makings + u64::from(!kept),
            "{asked} for {makings}: {report}"
        );
        assert_eq!(report.contains(" 0 put off"), !kept, "{report}");
    }
}

/// A making handed over as its copies, the way a page's goes to its second worker, gives the closure's blocks: where it
/// may come back for more bundles, and where its one round is its last. The shorter program's makings from its middle come
/// back for its top, and run from there into the bundles they have.
#[test]
fn a_making_handed_over_as_its_copies_is_the_closure_s() {
    let mut short = Vec::new();
    work(&mut short, 5);
    add_one(&mut short, 0x3000);
    work(&mut short, 2);
    short.extend_from_slice(&far(CODE));
    let long = dsp();
    for (p, once) in [(&long, false), (&long, true), (&short, false), (&short, true)] {
        let [mut closure, mut data] = [false, true].map(|copied| {
            let mut n = stacked(build(&at_the_timer(4_001, 30, Meets::Waited), p), CODE);
            let exec = Away {
                copied,
                once,
                ..Away::default()
            };
            assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(exec, 1));
            run(&mut n, 80_003);
            n
        });
        let (blocks, all, made) = ran(&data);
        assert!(made > 1 && blocks > all / 2, "{blocks} of {all} in {made} blocks");
        assert_eq!(ran(&closure), (blocks, all, made));
        let report = data.dsp_xlat_report().unwrap();
        assert_eq!(report.contains("(0 made again"), once, "{report}");
        assert!(state(&mut closure) == state(&mut data));
    }
}

/// Who writes the byte of code that [`two_ways`] turns on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Writer {
    /// The DSP, by a store.
    Store,
    /// Its DMA.
    Dma,
    /// The MCU, at each of its timer's zeros.
    Mcu,
}

/// Each writer with a page of code it reaches, by the page's end: in the DSP's internal RAM, in its large RAM and in the
/// part of that the MCU's window shows.
const WRITTEN: [(Writer, u32); 4] = [
    (Writer::Store, 0x1_3300),
    (Writer::Store, LARGE_RAM + 0x8100),
    (Writer::Dma, 0x1_3300),
    (Writer::Mcu, LOOP + 0x100),
];

/// The two ways of [`two_ways`], from its page's start.
const WAYS: [u32; 2] = [0x10, 0x50];

/// The DSP's memory from its program byte `at` on, in its internal RAM or its large one.
fn code_at(n: &mut Wd2Node, at: u32) -> &mut [u8] {
    let f = n.fab_mut();
    let (store, at) = match at.checked_sub(LARGE_RAM) {
        Some(at) => (f.dsp_ram, at as usize),
        None => (f.dsp.as_deref().unwrap().iram, at as usize),
    };
    &mut f.mem.stores.bytes_mut(store)[at..]
}

/// `bytes` laid at the DSP's program byte `at`.
fn lay(n: &mut Wd2Node, at: u32, bytes: &[u8]) {
    code_at(n, at)[..bytes.len()].copy_from_slice(bytes);
}

/// The MCU writes the DSP's word at program byte `at`, in the part of the large RAM its window shows, at each of Timer1's
/// zeros: the one of `words`, then the other.
fn writes_in_turn(at: u32, words: [u32; 2]) -> Vec<u32> {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(0, (0x0C03_0000 + (at - LOOP + 0x2000)) ^ 2) // the window exchanges a word's halfwords
        .lit(2, words[0])
        .lit(3, words[0] ^ words[1]);
    at_each_zero(&mut m, 1_607);
    m.op(0xE217_1001) // ANDS r1, r7, #1
        .op(0x11A0_1003) // MOVNE r1, r3
        .op(0xE021_1002) // EOR r1, r1, r2
        .op(0xE1C0_10B0) // STRH r1, [r0]
        .b(0xEA, "turn");
    m.done()
}

/// The node whose DSP turns through a loop that ends with its page, `edge`: the byte after its last jump says whether a
/// `NOP` runs beside that jump, and it does while the MCU has written so there.
fn beside_or_not(edge: u32) -> Wd2Node {
    let mut p = Vec::new();
    work(&mut p, 5);
    add_one(&mut p, TURNS);
    let at = edge - p.len() as u32 - 4;
    p.extend_from_slice(&far(at));
    p.push(0x20); // NOP
    let mut start = Vec::new();
    work(&mut start, 200);
    start.extend_from_slice(&far(at));
    let mut n = build(&writes_in_turn(edge, [0x2000, 0x2100]), &start);
    lay(&mut n, at, &p);
    stacked(n, CODE)
}

/// The node whose DSP turns through one page of code, a turn by one of two ways: the first counts in [`SUM`], and both go on
/// to the same work, which counts the turn in [`TURNS`] and jumps back. The jump's last byte says which way, and it is the
/// one byte of all this code in the next page, `edge`. `w` writes it: the DSP and its DMA the other way's in each turn, the
/// MCU in some.
fn two_ways(w: Writer, edge: u32) -> Wd2Node {
    const IN_THE_DIE: u32 = 0x20_0000;
    let page = edge - 0x100;
    let to = |way: usize| (page + WAYS[way]) << 8 & 0xFF00;
    let mut body = Vec::new();
    work(&mut body, if w == Writer::Dma { 60 } else { 5 });
    add_one(&mut body, TURNS);
    body.extend_from_slice(&far(page + WAYS[0]));
    let at = edge + 1 - body.len() as u32;
    let code = match w {
        Writer::Mcu => writes_in_turn(edge, [to(0), to(1)]),
        _ => at_the_timer(4_001, 30, Meets::Waited),
    };
    // the time a making ahead takes, then the first turn
    let mut start = Vec::new();
    work(&mut start, 200);
    start.extend_from_slice(&far(page + WAYS[0]));
    let mut n = build(&code, &start);
    for (way, other) in [(0, 1), (1, 0)] {
        let mut p = Vec::new();
        match w {
            Writer::Store => put(&mut p, edge / 2, to(other)),
            Writer::Dma => {
                let from = (FLASH_WINDOW + IN_THE_DIE) / 2 + 0x100 * other as u32;
                transfer(&mut p, way as u32, 100, edge / 2 - 0x8000, from, 0x0201);
                in_the_flash(
                    &mut n,
                    (IN_THE_DIE + 0x200 * other as u32) as usize,
                    &to(other).to_be_bytes()[2..],
                );
            }
            Writer::Mcu => {}
        }
        if way == 0 {
            add_one(&mut p, SUM);
        }
        p.extend_from_slice(&far(at));
        assert!(p.len() as u32 <= WAYS[1] - WAYS[0]);
        lay(&mut n, page + WAYS[way], &p);
    }
    lay(&mut n, at, &body);
    stacked(n, CODE)
}

/// Every section of a node at a step.
type Stood = (u64, Vec<(String, Vec<u8>)>);

/// The node of `make` step by step: how it stands at each of `points`.
fn stood(make: &dyn Fn() -> Wd2Node, points: &[u64]) -> Vec<Stood> {
    let mut n = make();
    let at = |&p| {
        run(&mut n, p);
        (p, state(&mut n))
    };
    points.iter().map(at).collect()
}

/// The node of `make` whose blocks `exec` makes, those of `kept`, where given, ahead of their first meeting and no other: it
/// stands as in `want` at each step there, and again set back at the last to what it was at the first.
fn same_by<E>(make: &dyn Fn() -> Wd2Node, exec: E, kept: Option<&[u8]>, want: &[Stood]) -> Wd2Node
where
    E: Executor<Dsp> + Send + 'static,
    E::Code: Send,
{
    let mut n = make();
    assert!(kept.is_none_or(|p| n.warm_xlat(p)));
    let hot = if kept.is_some() { 60_000 } else { 1 };
    assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(exec, hot));
    for again in [false, true] {
        for (p, want) in &want[usize::from(again)..] {
            run(&mut n, *p);
            for (w, g) in want.iter().zip(state(&mut n)) {
                assert!(
                    *w == g,
                    "section {} differs at step {p}, set back {again}, ahead {}\n{}",
                    w.0,
                    kept.is_some(),
                    n.dsp_xlat_report().unwrap()
                );
            }
        }
        if !again {
            restore(&mut n, &want[0].1);
        }
    }
    n
}

/// The points a node of `make` is looked at: at the last, the byte of code at `edge` is another than at the first, so that a
/// block of the one is not to run where the node is set back to the other.
fn points(make: &dyn Fn() -> Wd2Node, edge: u32) -> [u64; 3] {
    let mut n = make();
    run(&mut n, 3_001);
    let first = code_at(&mut n, edge)[0];
    let other = |&p: &u64| {
        run(&mut n, p);
        code_at(&mut n, edge)[0] != first
    };
    let last = (30_011..60_000).step_by(50).find(other);
    [3_001, 9_001, last.expect("the byte is written")]
}

/// The number before `what` in the DSP's translator's report.
fn told(n: &Wd2Node, what: &str) -> u64 {
    let r = n.dsp_xlat_report().unwrap();
    let at = r.find(what).unwrap_or_else(|| panic!("no {what:?}: {r}"));
    r[..at].trim_end().rsplit([' ', '(']).next().unwrap().parse().unwrap()
}

/// A profile of the blocks a run of `make` has.
fn profile_of(make: &dyn Fn() -> Wd2Node, until: u64) -> Vec<u8> {
    let mut n = make();
    assert!(n.set_speed(DSP_BATCH, true) && n.use_dsp_executor(Safe::new(), 1));
    run(&mut n, until);
    n.xlat_profile().unwrap()
}

/// Code written while its block is being made away, before the block's first entry and after it: the DSP goes on in the code
/// as it stands. The blocks of `make` are met as they come, or made ahead of the first turn, when no bundle of theirs has run
/// in the interpreter; the makings stay away for a short time or a long one.
fn runs_as_it_stands(make: &dyn Fn() -> Wd2Node, edge: u32) -> Wd2Node {
    let want = stood(make, &points(make, edge));
    let profile = profile_of(make, 9_001);
    assert!(entries(&profile) > 1);
    let (mut dropped, mut last) = (0, None);
    for late in [0, 1, 2, 5, 17, 60] {
        for (copied, kept) in [(false, None), (true, None), (true, Some(&profile[..]))] {
            let exec = Away {
                late,
                copied,
                ..Away::default()
            };
            let n = same_by(make, exec, kept, &want);
            dropped += told(&n, " dropped, ");
            last = Some(n);
        }
    }
    assert!(dropped > 10, "{dropped} blocks met changed code");
    last.unwrap()
}

/// ... whoever writes the code, though the byte written is the one of the block's in its page.
#[test]
fn a_block_made_away_runs_the_code_the_dsp_wrote() {
    for (w, edge) in WRITTEN.into_iter().filter(|w| w.0 == Writer::Store) {
        turned_both_ways(&runs_as_it_stands(&|| two_ways(w, edge), edge));
    }
}

#[test]
fn a_block_made_away_runs_the_code_the_dma_wrote() {
    for (w, edge) in WRITTEN.into_iter().filter(|w| w.0 == Writer::Dma) {
        turned_both_ways(&runs_as_it_stands(&|| two_ways(w, edge), edge));
    }
}

#[test]
fn a_block_made_away_runs_the_code_the_mcu_wrote() {
    for (w, edge) in WRITTEN.into_iter().filter(|w| w.0 == Writer::Mcu) {
        turned_both_ways(&runs_as_it_stands(&|| two_ways(w, edge), edge));
    }
}

/// ... and where the byte written is the one behind the block, which its last bundle looks at.
#[test]
fn a_block_made_away_runs_its_last_bundle_as_the_next_byte_has_it() {
    const EDGE: u32 = LOOP + 0x100;
    let n = runs_as_it_stands(&|| beside_or_not(EDGE), EDGE);
    assert!(own(&n, TURNS) > 50);
}

/// [`two_ways`] has turned, and by both.
fn turned_both_ways(n: &Wd2Node) {
    let (turns, sum) = (own(n, TURNS), own(n, SUM));
    assert!(turns > 50 && sum > turns / 4 && sum < turns, "{sum} of {turns}");
}

/// The same with the app's switches, the DSP on a processor core of its own among them.
#[test]
fn a_block_of_a_dsp_on_its_own_core_runs_the_code_as_it_stands() {
    for (w, edge) in WRITTEN {
        turned_both_ways(&same_in_blocks(&|| two_ways(w, edge), 200, &[3_001, 9_001, 60_013]));
    }
}

/// The bytes between [`beside_its_data`]'s loop and its page's end.
const GAP: u32 = 24;

/// A loop near a page's end, [`GAP`] bytes before it, so that none of its bundles looks into the next page, and a word there
/// that the loop writes, `behind` bytes after the bundle that writes it.
fn beside_its_data(behind: u32) -> Wd2Node {
    let end = 0x1_3300 - GAP;
    let mut p = Vec::new();
    work(&mut p, 5);
    add_one(&mut p, TURNS);
    put(&mut p, (end - 4 + behind) / 2, 0x2020);
    let at = end - p.len() as u32 - 4;
    p.extend_from_slice(&far(at));
    p.resize(p.len() + GAP as usize, 0x20); // NOPs
    let mut start = Vec::new();
    work(&mut start, 200);
    start.extend_from_slice(&far(at));
    let mut n = build(&at_the_timer(4_001, 30, Meets::Waited), &start);
    lay(&mut n, at, &p);
    stacked(n, CODE)
}

/// A write into the bytes the DSP has fetched already is counted ([`ngfxe_cpu_c55x::Trip`]), a block's as an interpreted
/// one, where those bytes are another page's than the block's: of a block made here, of one made away and of one made
/// ahead, and after the node is set back.
#[test]
fn a_block_s_write_behind_itself_is_counted() {
    let points = [3_001, 9_001, 20_011];
    // the page's first word, the last word that is fetched already, the first that is not
    for behind in [GAP + 4, 62, 64] {
        let make = || beside_its_data(behind);
        let n = same_in_blocks(&make, 200, &points);
        assert!(own(&n, TURNS) > 50);
        let want = stood(&make, &points);
        same_by(&make, Safe::new(), None, &want);
        let profile = profile_of(&make, 9_001);
        for kept in [None, Some(&profile[..])] {
            let n = same_by(&make, Away::default(), kept, &want);
            assert!(own(&n, TURNS) > 50, "{behind:#x}");
        }
    }
}

/// Data beside a block in the block's own page: each write has the block's bytes looked at again, and it stays.
#[test]
fn data_written_beside_a_block_leaves_it() {
    // the loop's own page: 0xA0 bytes before its end
    const WORD: u32 = (0x1_3300 - 0xA0) / 2;
    let make = || {
        let mut p = Vec::new();
        work(&mut p, 5);
        add_one(&mut p, TURNS);
        add_one(&mut p, WORD);
        let at = 0x1_3300 - p.len() as u32 - 4;
        p.extend_from_slice(&far(at));
        let mut start = Vec::new();
        work(&mut start, 200);
        start.extend_from_slice(&far(at));
        let mut n = build(&at_the_timer(4_001, 30, Meets::Waited), &start);
        lay(&mut n, at, &p);
        stacked(n, CODE)
    };
    let profile = profile_of(&make, 9_001);
    let want = stood(&make, &[3_001, 9_001, 20_011]);
    for kept in [None, Some(&profile[..])] {
        let n = same_by(&make, Away::default(), kept, &want);
        let turns = u64::from(own(&n, WORD));
        assert!(turns > 50 && own(&n, TURNS) == own(&n, WORD));
        assert_eq!(told(&n, " dropped, "), 0);
        assert!(
            told(&n, " content check(s)") > turns,
            "{}",
            n.dsp_xlat_report().unwrap()
        );
        assert!(ran(&n).2 * 10 < turns, "{}", n.dsp_xlat_report().unwrap());
    }
}

/// Another firmware's profile, a damaged one and none are not taken, and the machine is the same; one taken while the
/// translator is off waits for the switch, and one switched off leaves its own for the next.
#[test]
fn a_profile_is_taken_for_its_firmware_and_outlives_the_switch() {
    const END: u64 = 80_003;
    let node = |period: u32| {
        let code = at_the_timer(period, 30, Meets::Waited);
        stacked(build(&code, &dsp()), CODE)
    };
    let mut first = node(4_001);
    assert!(first.set_speed(DSP_BATCH, true) && first.use_dsp_executor(Safe::new(), 1));
    run(&mut first, END);
    let profile = first.xlat_profile().unwrap();
    let n = entries(&profile);
    assert!(n > 1);
    // another firmware's, a damaged one, one cut short, none
    let mut bad = profile.clone();
    *bad.last_mut().unwrap() ^= 1;
    for (period, p) in [
        (4_003, &profile[..]),
        (4_001, &bad),
        (4_001, &profile[..40]),
        (4_001, &[]),
    ] {
        let mut m = node(period);
        assert!(!m.warm_xlat(p));
        assert!(m.set_speed(DSP_BATCH, true) && m.use_dsp_executor(Safe::new(), 60_000));
        run(&mut m, END);
        assert_eq!((ran(&m).2, entries(&m.xlat_profile().unwrap())), (0, 0), "{period}");
    }
    // off: nothing to keep, until the switch; off again: its own waits for the next
    let mut m = node(4_001);
    assert!(m.warm_xlat(&profile) && m.xlat_profile().is_none());
    for _ in 0..2 {
        assert!(m.set_speed(DSP_XLAT, true));
        assert_eq!(entries(&m.xlat_profile().unwrap()), n);
        assert!(m.set_speed(DSP_XLAT, false) && m.xlat_profile().is_none());
    }
}

/// The switches the apps turn on, each by its name: without one of them nothing would differ but the speed.
#[test]
fn the_apps_turn_on_these_switches() {
    let n = build(&at_the_timer(4_001, 5, Meets::Waited), &dsp());
    assert_eq!(
        n.app_speed_switches(),
        [
            levers::QUIET_SOURCE,
            levers::MCU_BATCH,
            levers::DSP_SAMPLE,
            levers::MCU_WAIT,
            levers::MCU_STRETCH,
            levers::MCU_XLAT,
            DSP_BATCH,
            DSP_XLAT,
            levers::QUIET_PORTS,
            levers::MCU_LEAD,
            levers::MCU_LEAD_BLOCKS,
            levers::QUIET_WRITES,
            levers::CTSI_EDGES,
            levers::QUIET_TIMERS,
            levers::TWO_CORES,
        ]
    );
}

/// The switch: off as built, a translator while it is on, its report at the DSP's place then alone.
#[test]
fn the_switch_sets_a_translator_and_takes_it_away() {
    let mut n = build(&at_the_timer(4_001, 5, Meets::Waited), &dsp());
    let listed = |n: &Wd2Node| {
        let mut v = Vec::new();
        n.inspectors(&mut v);
        let at = |name| v.iter().any(|i| i.at == "wd2.dsp" && i.name == name);
        assert_eq!(at(names::XLAT_REPORT), at(names::XLAT_PROFILE));
        at(names::XLAT_REPORT)
    };
    assert!(!listed(&n) && n.inspect("wd2.dsp", names::XLAT_REPORT).is_none());
    assert!(!n.set_speed("dsp-xlat.other", true));
    assert!(n.set_speed("dsp-xlat.hot-1", true) && !listed(&n));
    assert!(n.set_speed(DSP_XLAT, true) && listed(&n));
    assert!(matches!(
        n.inspect("wd2.dsp", names::XLAT_REPORT),
        Some(Inspection::Text(t)) if t.contains("block(s) made")
    ));
    assert!(n.set_speed(DSP_XLAT, false) && !listed(&n));
    assert_eq!(n.kind(), "wd2");
}
