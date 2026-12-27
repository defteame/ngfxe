// SPDX-License-Identifier: MPL-2.0

//! The dispatcher's tests over the front end's code images (`crate::front::tests`), on the safe executor and the
//! desktop one (whose blocks follow links): the hot count, runs within a budget, static and computed exits linked and
//! looked up, stops never run into, code written, makings away with their rounds.

extern crate std;

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Caps, Ctx, Executor, Job, Made, MadeBack, Safe};
use ngfxe_xlat::frame::{CYCLES, STEPS};
use ngfxe_xlat::guest::{Block as _, Guest};
use ngfxe_xlat::ir::Func;
use ngfxe_xlat_native::{Native, NativeOptions};

use super::{Block, DispatchOptions, Dispatcher, PATIENCE, Probe, hc_slot, jc_slot, key};
use crate::copies::{CodePage, Copier, page_as};
use crate::front::tests::{Code, thumb_code};
use crate::front::{Src, Window};
use crate::guest::{ARENA, Arm7};
use crate::ti915t::{Ports, Ti915t};

fn native() -> Native<Arm7> {
    Native::new(NativeOptions {
        threads: 1,
        ..NativeOptions::default()
    })
    .expect("the desktop executor")
}

/// A dispatcher whose blocks are made at their `hot`-th meeting.
pub(super) fn dispatcher<E: Executor<Arm7>>(e: E, hot: u32) -> Dispatcher<E> {
    Dispatcher::new(
        e,
        DispatchOptions {
            hot,
            ..DispatchOptions::default()
        },
    )
}

/// Plays the machine's part: runs from `pc` in Thumb for `budget` steps, each run from where the last left, until the
/// budget is spent or no block is there. Returns the steps run and where they left.
fn drive<E: Executor<Arm7>>(d: &mut Dispatcher<E>, c: &dyn Copier, mut pc: u32, budget: u64) -> (u64, u32) {
    let mut mem = vec![0u8; ARENA];
    let mut left = budget;
    while left != 0 {
        let Some(r) = d.find(pc, true, c) else { break };
        d.regs.pc = pc;
        d.regs.thumb = true;
        let ran = d.run(r, &mut mem, left);
        if ran.counters[STEPS] == 0 {
            break;
        }
        left -= ran.counters[STEPS];
        pc = ran.pc;
    }
    (budget - left, pc)
}

/// A counting loop in Thumb at 0x2000: `SUBS r0, #1; BNE 0x2000; BX lr` — the loop one block, its back edge a chain
/// point to itself.
pub(super) fn count_loop() -> Code {
    thumb_code(0x2000, &[0x3801, 0xD1FD, 0x4770])
}

/// The hot count: no block before the key's `hot`-th meeting, made at it (here: the safe executor makes none away).
#[test]
fn a_block_is_made_at_the_hot_count() {
    let c = count_loop();
    let mut d = dispatcher(Safe::new(), 3);
    assert!(d.find(0x2000, true, &c).is_none());
    assert!(d.find(0x2000, true, &c).is_none());
    let r = d.find(0x2000, true, &c).expect("made at the third meeting");
    assert_eq!((d.len(), d.stats.made), (1, 1));
    assert_eq!(d.find(0x2000, true, &c), Some(r), "found again, from the jump cache");
    assert!(d.find(0x2000, false, &c).is_none(), "the other state is another key");
}

/// A block entered before is there again with nothing else asked; not one never met, the other state's, another that
/// shares its place in the jump cache, or one whose code was written.
#[test]
fn a_block_met_before_is_there_again() {
    let c = count_loop();
    let mut d = dispatcher(Safe::new(), 1);
    assert_eq!(d.again(0x2000, true), None);
    let r = d.find(0x2000, true, &c).expect("made");
    assert_eq!(d.find(0x2000, true, &c), Some(r));
    assert_eq!(d.again(0x2000, true), Some((r, 0)));
    assert_eq!(d.again(0x2000, false), None);
    // another key with the same place in the jump cache
    let place = |pc| jc_slot(key(pc, true));
    let other = (0x3000..).step_by(2).find(|&pc| place(pc) == place(0x2000));
    assert_eq!(d.again(other.expect("one in 16,384"), true), None);
    d.invalidate(0x2000, 0x2002);
    assert_eq!(d.again(0x2000, true), None);
}

/// The count loop at 0x2000, and again at the next address whose key has the same slot of the heat table.
fn loops_at_one_slot() -> (Code, u32) {
    let mut c = count_loop();
    let other = (0x2003..)
        .step_by(2)
        .find(|&k| hc_slot(k) == hc_slot(0x2001))
        .expect("a slot is many keys'")
        - 1;
    c.windows[0].end = other + 0x1000;
    c.lay(other, &[0x38, 0x01, 0xD1, 0xFD, 0x47, 0x70]);
    (c, other)
}

/// Two keys that share a slot of the heat table and are met in turn both get their blocks: the first at its hot count,
/// the other at its own after that. Did each start the other's count again, neither ever would.
#[test]
fn keys_met_in_turn_at_one_heat_slot_both_get_their_blocks() {
    let (c, other) = loops_at_one_slot();
    let mut d = dispatcher(Safe::new(), 20);
    let mut at = [0; 2];
    for turn in 1..=50 {
        for (at, pc) in at.iter_mut().zip([0x2000, other]) {
            if d.find(pc, true, &c).is_some() && *at == 0 {
                *at = turn;
            }
        }
    }
    assert_eq!(at, [20, 39]);
}

/// A key met no more gives its heat slot up, once others were there twice as often as it and [`PATIENCE`] times more.
#[test]
fn a_heat_slot_passes_on_once_its_key_is_met_no_more() {
    let (c, other) = loops_at_one_slot();
    let mut d = dispatcher(Safe::new(), 20);
    for _ in 0..10 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    let met = (1..).find(|_| d.find(other, true, &c).is_some());
    assert_eq!(met, Some(2 * 10 + PATIENCE + 20));
}

/// A run within a budget on the desktop executor: the loop's back edge followed in the code (hops), the run ending at
/// the budget's check with exactly the steps it allowed; run out, the loop leaves through `BX lr`'s computed exit.
#[test]
fn a_loop_runs_linked_to_itself_within_the_budget() {
    let c = count_loop();
    let mut d = dispatcher(native(), 1);
    let r = d.find(0x2000, true, &c).expect("made");
    let mut mem = vec![0u8; ARENA];
    d.regs.r[0] = 100;
    // the first run links the back edge; the second follows it
    let first = d.run(r, &mut mem, 1000);
    assert_eq!(
        (first.counters[STEPS], first.pc, first.kind),
        (2, 0x2000, ExitKind::End)
    );
    let ran = d.run(r, &mut mem, 51);
    assert_eq!(
        (ran.counters[STEPS], ran.pc, ran.kind),
        (51, 0x2002, ExitKind::Recheck),
        "stopped before the BNE"
    );
    assert_eq!(d.regs.r[0], 100 - 1 - 26);
    assert!(d.stats.hops >= 25 && d.stats.links >= 1);
    // the BNE pending, then 73 passes (the last falls through), then BX lr: 1 + 2 * 73 + 1 steps
    d.regs.r[14] = 0x3001;
    let (steps, pc) = drive(&mut d, &c, 0x2002, 1 + 2 * 73 + 1);
    assert_eq!((d.regs.r[0], pc, steps), (0, 0x3000, 148));
    assert!(d.regs.thumb);
}

/// A stop is never run into: the back edge to a stop is no link, and a run ends there whatever its budget.
#[test]
fn a_stop_is_never_run_into() {
    let c = count_loop();
    let mut d = dispatcher(native(), 1);
    let r = d.find(0x2000, true, &c).expect("made");
    d.set_stops(&[key(0x2000, true)]);
    let mut mem = vec![0u8; ARENA];
    d.regs.r[0] = 100;
    for _ in 0..3 {
        let ran = d.run(r, &mut mem, 1_000);
        assert_eq!(
            (ran.counters[STEPS], ran.pc),
            (2, 0x2000),
            "one pass a run: the head is the interpreter's"
        );
    }
    assert_eq!(d.regs.r[0], 97);
    d.set_stops(&[]);
    let _ = d.run(r, &mut mem, 1_000);
    let ran = d.run(r, &mut mem, 1_000);
    assert!(ran.counters[STEPS] > 2, "no stop: linked again");
}

/// A loop calling a routine that returns with `BX lr`: the return a computed exit linked with its checks, the whole
/// budget spent in the blocks' code.
#[test]
fn computed_exits_are_linked_with_checks() {
    // 0x2000: BL 0x2100 (the pair) / 0x2004: B 0x2000 / 0x2100: ADDS r0, #1; BX lr
    let mut c = thumb_code(0x2000, &[0xF000, 0xF87E, 0xE7FC]);
    c.lay(0x2100, &[0x30, 0x01, 0x47, 0x70]);
    let mut d = dispatcher(native(), 1);
    d.regs.r[0] = 0;
    // warm: the blocks made and their exits linked
    let _ = drive(&mut d, &c, 0x2000, 200);
    let hops = d.stats.hops;
    let runs = d.stats.runs;
    let (steps, _) = drive(&mut d, &c, 0x2004, 1_000);
    assert_eq!(steps, 1_000);
    assert_eq!(d.stats.runs - runs, 1, "one run: the return followed in the code");
    assert!(d.stats.hops - hops > 150);
    assert_eq!(d.regs.r[0], (200 + 1_000) / 5);
}

/// Code written: the blocks over it dropped, the links into them dead; the next meetings make them again.
#[test]
fn written_code_drops_its_blocks() {
    let c = count_loop();
    let mut d = dispatcher(Safe::new(), 1);
    let r = d.find(0x2000, true, &c).expect("made");
    assert_eq!(d.spans(r), &[(0x2000, 0x2006)]);
    assert_eq!(d.find(0x2000, true, &c), Some(r));
    d.invalidate(0x3000, 0x3004);
    assert_eq!(d.len(), 1, "another page: kept");
    assert_eq!(d.again(0x2000, true), Some((r, 0)), "and where it was");
    d.invalidate(0x2004, 0x2006);
    assert_eq!((d.len(), d.stats.dropped), (0, 1));
    assert!(d.find(0x2000, true, &c).is_some(), "made again");
    d.flush();
    assert_eq!((d.len(), d.stats.flushes), (0, 1));
}

/// A new stop inside a block made before it: the block is dropped and made again ending there; a stop at a block's own
/// start keeps it (no run enters it anyway).
#[test]
fn a_new_stop_inside_a_block_drops_it() {
    let mut c = count_loop();
    let mut d = dispatcher(Safe::new(), 1);
    assert!(d.find(0x2000, true, &c).is_some(), "made");
    d.set_stops(&[key(0x2000, true)]);
    assert_eq!((d.len(), d.stats.through_stop), (1, 0), "a stop at its start: kept");
    d.set_stops(&[key(0x2000, true), key(0x2002, true)]);
    assert_eq!((d.len(), d.stats.through_stop), (0, 1), "the BNE a stop: dropped");
    // the source's stops as the machine's are the dispatcher's (`NodeSrc` reads the wait detector's)
    d.set_stops(&[key(0x2002, true)]);
    c.stops.push((0x2002, true));
    let r = d.find(0x2000, true, &c).expect("made again");
    assert_eq!(d.spans(r), &[(0x2000, 0x2002)], "ending before the stop");
}

/// The safe executor whose makings lie done until it is asked for them, wanting to be asked once in 4 runs.
#[derive(Default)]
struct Seldom {
    safe: Safe,
    done: Vec<(u64, Made<Block>)>,
    asked: u32,
    /// The makings come back with their code.
    whole: bool,
}

impl<G: Guest<Block = Block>> Executor<G> for Seldom {
    type Code = <Safe as Executor<G>>::Code;

    fn caps(&self) -> Caps {
        Caps {
            resumes: true,
            makes_away: true,
            ask_every: 4,
            ..Caps::PLAIN
        }
    }

    fn compile(&mut self, f: &Func) -> Self::Code {
        Executor::<G>::compile(&mut self.safe, f)
    }

    fn run(&mut self, code: &Self::Code, ctx: &mut Ctx<'_, G>) -> u16 {
        Executor::<G>::run(&mut self.safe, code, ctx)
    }

    fn make_away(&mut self, id: u64, job: Job<Block>) -> bool {
        self.done.push((id, job()));
        true
    }

    fn made(&mut self, out: &mut Vec<MadeBack<Block, Self::Code>>) {
        self.asked += 1;
        for (id, m) in core::mem::take(&mut self.done) {
            let code = match &m {
                Made::Block(b, _) if self.whole => Some(Executor::<G>::compile(self, b.func())),
                _ => None,
            };
            out.push((id, m, code));
        }
    }
}

/// An executor that says so is asked for its makings once in a number of runs, and never while none is away.
#[test]
fn a_dear_asking_is_made_once_in_a_number_of_runs() {
    let mut d = dispatcher(Seldom::default(), 1);
    let c = count_loop();
    for _ in 0..8 {
        d.collect(&c);
    }
    assert_eq!(d.exec.asked, 0, "nothing is away");
    assert!(d.find(0x2000, true, &c).is_none(), "handed away");
    for _ in 0..3 {
        d.collect(&c);
    }
    assert_eq!((d.exec.asked, d.len()), (0, 0), "not yet");
    d.collect(&c);
    assert_eq!((d.exec.asked, d.len()), (1, 1), "asked, and the block taken in");
    assert!(d.find(0x2000, true, &c).is_some());
    // a run that asks nothing else counts toward the next asking, and is not to be had when that one is due
    assert!(d.find(0x2002, true, &c).is_none(), "another away");
    for _ in 0..3 {
        assert!(d.again(0x2000, true).is_some());
    }
    assert!(d.again(0x2000, true).is_none(), "the fourth asks");
    d.collect(&c);
    assert_eq!((d.exec.asked, d.len()), (2, 2));
    assert!((0..8).all(|_| d.again(0x2000, true).is_some()), "nothing is away");
}

/// A place that comes to ask the run's devices, or stops, takes the blocks that hold it, and the making that was away
/// without it; the others stay.
#[test]
fn a_place_that_asks_the_devices_takes_its_blocks() {
    let c = count_loop();
    let whole = Seldom {
        whole: true,
        ..Seldom::default()
    };
    let mut d = dispatcher(whole, 1);
    let away = |d: &mut Dispatcher<Seldom>| assert!(d.find(0x2000, true, &c).is_none(), "handed away");
    let asked = |d: &mut Dispatcher<Seldom>| {
        for _ in 0..4 {
            d.collect(&c);
        }
        (d.stats.stale, d.len())
    };
    away(&mut d);
    d.set_far(0x2002, true);
    assert_eq!(asked(&mut d), (1, 0), "made without it");
    away(&mut d);
    d.set_far(0x3000, true);
    assert_eq!(asked(&mut d), (1, 1), "another's place");
    assert!(d.is_far(0x2002) && d.is_far(0x3000) && !d.is_far(0x2000));
    d.set_far(0x3000, false);
    d.set_far(0x2002, true);
    assert_eq!(d.len(), 1, "nothing of it moved");
    d.set_far(0x2002, false);
    assert_eq!(d.len(), 0, "made with it");
    away(&mut d);
    d.set_far(0x2004, true);
    d.set_far(0x2004, false);
    assert_eq!(asked(&mut d), (1, 1), "as it was when it was handed away");
}

/// A code image with the TI915T's byte order.
struct Little(Code);

impl Src for Little {
    fn code32(&self, pc: u32) -> u32 {
        self.0.word(pc).swap_bytes()
    }

    fn code16(&self, pc: u32) -> u16 {
        self.0.code16(pc).swap_bytes()
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.0.window(pc)
    }

    fn windows(&self) -> Vec<Window> {
        self.0.windows()
    }

    fn ok(&self, pc: u32) -> bool {
        self.0.ok(pc)
    }

    fn literal(&self, a: u32) -> Option<u32> {
        self.0.literal(a).map(u32::swap_bytes)
    }
}

impl Copier for Little {
    fn page(&self, a: u32) -> Option<CodePage> {
        page_as::<Ti915t>(self, a)
    }

    fn stops(&self) -> Vec<u32> {
        Vec::new()
    }
}

/// A device that answers `left` reads: what each asked, and when.
#[derive(Default)]
struct Device {
    before: u64,
    left: u32,
    asked: Vec<(u32, u32, u64)>,
}

impl Ports for Device {
    fn starts(&mut self, before: u64) {
        self.before = before;
    }

    fn word(&mut self, va: u32, r15: u32, now: u64) -> Option<u32> {
        self.asked.push((va, r15, now - self.before));
        self.left = self.left.checked_sub(1)?;
        Some(7)
    }
}

/// A load that is known to read a device asks the run's: its address, the r15 it reads and its time in the run, from a
/// block's start, from a resume point and over links; what it answers is loaded, and a refusal leaves before the load.
fn asks<E: Executor<Ti915t>>(e: E) {
    // LDR r0, [r1, #0x14]; ADDS r2, r2, r0; ADDS r3, #1; B 0x2000
    let c = Little(thumb_code(
        0x2000,
        &[0x6948u16, 0x1812, 0x3301, 0xE7FB].map(u16::swap_bytes),
    ));
    let options = DispatchOptions {
        hot: 1,
        resumes: true,
        ..DispatchOptions::default()
    };
    let mut d: Dispatcher<E, Ti915t> = Dispatcher::new(e, options);
    let mut mem = vec![0u8; crate::ti915t::ARENA];
    d.regs.r[1] = 0x9000_0100;
    // a making handed away is back at the asking
    let made = |d: &mut Dispatcher<E, Ti915t>| {
        for _ in 0..8 {
            if let Some(r) = d.find(0x2000, true, &c) {
                return r;
            }
            d.collect(&c);
        }
        panic!("no block")
    };
    let r = made(&mut d);
    let mut dev = Device::default();
    let ran = d.run_with(r, 0, &mut mem, &mut dev, 1 << 20);
    assert_eq!((ran.kind, ran.pc, ran.counters[STEPS]), (ExitKind::Side, 0x2000, 0));
    assert_eq!(dev.asked, [], "not known yet");
    d.set_far(0x2000, true);
    let _ = made(&mut d);
    for (from, answers) in [(0x2000, 0), (0x2000, 3), (0x2002, 3), (0x2004, 40)] {
        (d.regs.r[2], d.regs.r[3]) = (0, 0);
        d.regs.r[0] = 7;
        (dev.left, dev.asked) = (answers, Vec::new());
        // on from where a run leaves, until one leaves at the load
        let (mut pc, mut steps, mut time) = (from, 0, 0);
        let mut at = Vec::new();
        loop {
            let Probe::Ready(r, entry) = d.probe(pc, true) else {
                panic!("no block at {pc:#x}")
            };
            let met = dev.asked.len();
            d.regs.va = 0;
            let ran = d.run_with(r, entry, &mut mem, &mut dev, 1 << 20);
            for a in &mut dev.asked[met..] {
                at.push(time + a.2);
            }
            pc = ran.pc;
            steps += ran.counters[STEPS];
            time += ran.counters[CYCLES];
            if ran.kind == ExitKind::Side {
                break;
            }
        }
        let first = u64::from(from != 0x2000) * (4 - u64::from(from - 0x2000) / 2);
        assert_eq!((pc, steps), (0x2000, first + 4 * u64::from(answers)));
        assert!(dev.asked.iter().all(|a| (a.0, a.1) == (0x9000_0114, 0x2004)));
        assert_eq!(d.regs.va, 0x9000_0114);
        assert_eq!(
            (d.regs.r[2], d.regs.r[3]),
            (
                7 * (answers + u32::from(from == 0x2002)),
                answers + u32::from(from != 0x2000)
            )
        );
        // the last asked at the run's end; a turn between two
        assert_eq!((at.len(), at.last()), (answers as usize + 1, Some(&time)));
        let turn = at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
        assert!(turn.iter().all(|&t| t == turn[0] && t > 4 * 8), "{turn:?}");
    }
}

/// [`asks`] on the safe executor, on one whose blocks are made away from their copies, and on the desktop's, whose blocks
/// follow their links.
#[test]
fn a_load_that_reads_a_device_asks_the_run_s() {
    asks(Safe::new());
    asks(Seldom::default());
    let options = NativeOptions {
        threads: 1,
        ..NativeOptions::default()
    };
    asks(Native::<Ti915t>::new(options).expect("the desktop executor"));
}

/// Code mapped elsewhere while a making is away: the making is dropped when it comes back, though its bytes are the
/// same, and the blocks of the addresses that went, no others. With none gone, all of it is kept.
#[test]
#[allow(clippy::disallowed_methods)] // a test's own compiler thread and its waits for it: the host's, in a test only
fn code_mapped_elsewhere_takes_its_blocks_and_the_makings_in_flight() {
    let spawn = |job: alloc::boxed::Box<dyn FnOnce() + Send>| {
        std::thread::spawn(job);
    };
    let options = NativeOptions {
        threads: 1,
        ..NativeOptions::default()
    };
    let e = Native::<Arm7>::background(options, None, &spawn).expect("a compiler thread");
    let mut d = Dispatcher::new(
        e,
        DispatchOptions {
            hot: 1,
            ..DispatchOptions::default()
        },
    );
    let c = count_loop();
    // the making away comes back: kept, or dropped as stale
    let back = |d: &mut Dispatcher<Native<Arm7>, Arm7>| {
        let before = (d.stats.stale, d.len());
        for _ in 0..5_000 {
            d.collect(&c);
            if (d.stats.stale, d.len()) != before {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        (d.stats.stale, d.len())
    };
    assert!(d.find(0x2000, true, &c).is_none(), "handed away");
    d.remapped(&[(0x9000, 0xA000)]);
    assert_eq!(back(&mut d), (1, 0), "dropped, wherever the code went");
    assert!(d.find(0x2000, true, &c).is_none(), "handed away again");
    d.remapped(&[]);
    assert_eq!(back(&mut d), (1, 1), "kept: nothing went");
    d.remapped(&[(0x1000, 0x2000), (0x3000, 0x4000)]);
    assert_eq!(d.len(), 1, "its neighbours went");
    d.remapped(&[(0x1000, 0x2000), (0x2000, 0x3000)]);
    assert_eq!(d.len(), 0, "its own page went");
}

/// Makings away on the desktop executor's compiler thread: the block comes back from its copies; one whose code runs
/// into a page the copies lack takes a further round; one whose code was written meanwhile comes back stale.
#[test]
#[allow(clippy::disallowed_methods)] // a test's own compiler thread and its waits for it: the host's, in a test only
fn blocks_are_made_away_from_their_copies() {
    let spawn = |job: alloc::boxed::Box<dyn FnOnce() + Send>| {
        std::thread::spawn(job);
    };
    let e = Native::<Arm7>::background(
        NativeOptions {
            threads: 1,
            ..NativeOptions::default()
        },
        None,
        &spawn,
    )
    .expect("a compiler thread");
    let mut d = Dispatcher::new(
        e,
        DispatchOptions {
            hot: 1,
            rounds: true,
            ..DispatchOptions::default()
        },
    );
    // MOVS r0, #1; BL 0x5000 (a page the first copies lack) / 0x5000: MOVS r1, #2; BX lr
    let mut c = thumb_code(0x2F00, &[0x2001, 0xF002, 0xF87D]);
    c.windows[0].base = 0;
    c.windows[0].end = 0x1_0000;
    c.lay(0x5000, &[0x21, 0x02, 0x47, 0x70]);
    assert!(d.find(0x2F00, true, &c).is_none(), "handed away");
    let mut got = None;
    for _ in 0..5_000 {
        d.collect(&c);
        if let Some(r) = d.find(0x2F00, true, &c) {
            got = Some(r);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let r = got.expect("the block back");
    assert!(
        d.stats.rounds >= 1,
        "a further round for the page the first copies lack"
    );
    assert_eq!(d.stats.made_away, 1);
    let spans: Vec<(u32, u32)> = d.spans(r).to_vec();
    assert_eq!(spans, [(0x2F00, 0x2F06), (0x5000, 0x5004)]);
    // a making whose code is written before it comes back: stale
    let c2 = count_loop();
    assert!(d.find(0x2000, true, &c2).is_none());
    let mut c3 = c2.clone();
    c3.lay(0x2000, &[0x38, 0x02]);
    d.invalidate(0x2000, 0x2002);
    for _ in 0..5_000 {
        d.collect(&c3);
        if d.stats.stale != 0 || d.len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!((d.stats.stale, d.len()), (1, 1), "the stale block dropped");
    // with no further rounds (as built): the first making's block kept, its branch into the page its copies lacked a
    // chain point there, not followed
    let e = Native::<Arm7>::background(
        NativeOptions {
            threads: 1,
            ..NativeOptions::default()
        },
        None,
        &spawn,
    )
    .expect("a compiler thread");
    let mut d = Dispatcher::new(
        e,
        DispatchOptions {
            hot: 1,
            rounds: false,
            ..DispatchOptions::default()
        },
    );
    assert!(d.find(0x2F00, true, &c).is_none(), "handed away");
    let mut got = None;
    for _ in 0..5_000 {
        d.collect(&c);
        if let Some(r) = d.find(0x2F00, true, &c) {
            got = Some(r);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let r = got.expect("the block back");
    assert_eq!((d.stats.rounds, d.stats.made_away), (0, 1));
    assert_eq!(d.spans(r), [(0x2F00, 0x2F06)], "the branch not followed");
}

/// Resume points: with them on, a key inside a live block's code is entered there with no block of its
/// own, and the run equals that of a block made from the key (registers, counters, where it leaves), counting only its
/// own steps; a block made at the key later is entered at its own start; a link into a resume point follows it.
#[test]
fn a_key_inside_a_block_is_entered_at_its_resume_point() {
    // MOVS r0, #1; ADDS r0, #2; ADDS r0, #3; ADDS r0, #4; LSLS r1, r0, #1; BX lr
    let c = thumb_code(0x2000, &[0x2001, 0x3002, 0x3003, 0x3004, 0x0041, 0x4770]);
    let mut d = Dispatcher::new(
        native(),
        DispatchOptions {
            hot: 1,
            resumes: true,
            ..DispatchOptions::default()
        },
    );
    let a = d.find(0x2000, true, &c).expect("made");
    let (r, e) = d.probe(0x2004, true).ready().expect("entered inside the block");
    assert_eq!(r, a);
    assert!(e > 0, "at a resume point");
    let mut mem = vec![0u8; ARENA];
    d.regs.r[0] = 100;
    d.regs.r[14] = 0x2101;
    let ran = d.run_at(r, e, &mut mem, 1_000);
    let got = (d.regs.r[0], d.regs.r[1], ran.counters, ran.pc, ran.kind);
    // the same run from a block made at that key, by a dispatcher with no resume points
    let mut b = dispatcher(native(), 1);
    let s = b.find(0x2004, true, &c).expect("made");
    let mut mem2 = vec![0u8; ARENA];
    b.regs.r[0] = 100;
    b.regs.r[14] = 0x2101;
    let want = b.run(s, &mut mem2, 1_000);
    assert_eq!(got, (b.regs.r[0], b.regs.r[1], want.counters, want.pc, want.kind));
    assert_eq!((got.0, got.2[STEPS]), (107, 4), "ADDS #3, ADDS #4, LSLS, BX lr");
    assert_eq!(
        (d.len(), d.stats.made, d.stats.resumed),
        (1, 1, 1),
        "no block of its own"
    );
    // within a budget too: the point's steps counted from it
    d.regs.r[0] = 100;
    let short = d.run_at(r, e, &mut mem, 2);
    assert_eq!(
        (short.counters[STEPS], short.pc, short.kind),
        (2, 0x2008, ExitKind::Recheck)
    );
    assert_eq!(d.regs.r[0], 107);
}

/// A run entered at a resume point counts alike on every executor: the safe executor's counters start at 0 in the
/// prologue, the desktop one keeps them in the frame; the run from the point, whole and within a budget, leaves the
/// same registers, counters and pc on both, and its hops' records count from the block's start (`Ran::owed` the
/// point's part). The browser's executor runs a waiting block on the safe one, so this covers it too.
#[test]
fn a_run_from_a_resume_point_counts_alike_on_every_executor() {
    // MOVS r0, #1; ADDS r0, #2; ADDS r0, #3; ADDS r0, #4; LSLS r1, r0, #1; BX lr
    let c = thumb_code(0x2000, &[0x2001, 0x3002, 0x3003, 0x3004, 0x0041, 0x4770]);
    fn runs<E: Executor<Arm7>>(e: E, c: &Code) -> Vec<(u32, u32, [u64; ngfxe_xlat::frame::NCTR], u32, ExitKind, u64)> {
        let mut d = Dispatcher::new(
            e,
            DispatchOptions {
                hot: 1,
                resumes: true,
                ..DispatchOptions::default()
            },
        );
        let a = d.find(0x2000, true, c).expect("made");
        let (r, e) = d.probe(0x2004, true).ready().expect("entered inside the block");
        assert_eq!(r, a);
        let mut mem = vec![0u8; ARENA];
        let mut out = Vec::new();
        for budget in [1_000, 2, 1] {
            d.regs.r[0] = 100;
            d.regs.r[1] = 0;
            d.regs.r[14] = 0x2101;
            let ran = d.run_at(r, e, &mut mem, budget);
            out.push((d.regs.r[0], d.regs.r[1], ran.counters, ran.pc, ran.kind, ran.owed));
        }
        out
    }
    let safe = runs(Safe::new(), &c);
    assert_eq!(safe, runs(native(), &c));
    assert_eq!(
        (safe[0].2[STEPS], safe[0].5),
        (4, 2),
        "ADDS #3, ADDS #4, LSLS, BX lr; MOVS, ADDS #2 before it"
    );
    assert_eq!((safe[1].2[STEPS], safe[1].3), (2, 0x2008));
    assert_eq!((safe[2].2[STEPS], safe[2].3, safe[2].0), (1, 0x2006, 103));
}

/// The meetings a declined key at `pc` (Thumb) waits, counted down to its try.
fn waits<E: Executor<Arm7>>(d: &mut Dispatcher<E>, pc: u32) -> usize {
    let mut n = 0;
    while d.declined(pc, true) {
        n += 1;
    }
    n
}

/// A key whose runs are short is declined for a while: eight runs under the bar on average decline it for its
/// wait, whose last meeting is a try; then it is on probation (two runs weighed), and declined again its wait doubles,
/// while runs that pay their way reset its weighing and waits. Another key, a dispatcher with no bar and a flush
/// decline nothing.
#[test]
fn a_key_whose_runs_are_short_is_declined_for_a_while() {
    let mut d = Dispatcher::new(
        Safe::new(),
        DispatchOptions {
            decline: 4,
            ..DispatchOptions::default()
        },
    );
    for _ in 0..7 {
        d.ran_from(0x2000, true, 3);
    }
    assert_eq!(waits(&mut d, 0x2000), 0, "seven runs: not weighed yet");
    d.ran_from(0x2000, true, 0);
    assert_eq!(d.stats.declined, 1, "21 steps in eight runs: under 4 each");
    assert_eq!(waits(&mut d, 0x2000), 255, "its wait's meetings, the 256th a try");
    assert_eq!(waits(&mut d, 0x2000), 0, "tried: not declined until weighed again");
    d.ran_from(0x2000, true, 0);
    assert_eq!(waits(&mut d, 0x2000), 0, "on probation: one run is not weighed");
    d.ran_from(0x2000, true, 0);
    assert_eq!(
        waits(&mut d, 0x2000),
        511,
        "two short runs on probation: declined again, the wait doubled"
    );
    d.ran_from(0x2000, true, 4);
    d.ran_from(0x2000, true, 4);
    assert_eq!(waits(&mut d, 0x2000), 0, "four steps a run pay their way");
    for _ in 0..7 {
        d.ran_from(0x2000, true, 1);
    }
    assert_eq!(
        waits(&mut d, 0x2000),
        0,
        "off probation: weighed eight runs at a time again"
    );
    d.ran_from(0x2000, true, 1);
    assert_eq!(waits(&mut d, 0x2000), 255, "the waits from the first again");
    assert_eq!(d.stats.declined, 3);
    assert_eq!(waits(&mut d, 0x3000), 0, "a key never weighed");
    for _ in 0..8 {
        d.ran_from(0x2000, true, 0);
    }
    assert!(!d.declined(0x2000, false), "the other state is another key");
    d.flush();
    assert_eq!(waits(&mut d, 0x2000), 0, "a flush forgets the declines");
    let mut none = Dispatcher::new(Safe::new(), DispatchOptions::default());
    for _ in 0..64 {
        none.ran_from(0x2000, true, 0);
    }
    assert_eq!(
        (waits(&mut none, 0x2000), none.stats.declined),
        (0, 0),
        "no bar, no decline"
    );
}

/// Kept by content: after the code epoch moves ([`Dispatcher::revalidate`], a load) a block stays and is checked at its
/// first entry: run where its bytes hash the same (no making, no hot count), dropped where they changed with no write
/// heard, and its key made again from the code as it stands.
#[test]
fn a_block_kept_across_a_load_runs_where_its_bytes_are_the_same() {
    let mut c = count_loop();
    let mut d = dispatcher(native(), 3);
    for _ in 0..2 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    let r = d.find(0x2000, true, &c).expect("made at the third meeting");
    d.revalidate();
    assert_eq!(d.probe(0x2000, true), Probe::Unchecked(r, 0), "unchecked until entered");
    assert_eq!(
        d.find(0x2000, true, &c),
        Some(r),
        "checked at its first meeting: the same block"
    );
    assert_eq!((d.stats.made, d.stats.checked, d.stats.changed), (1, 1, 0));
    assert_eq!(d.find(0x2000, true, &c), Some(r), "checked once an epoch");
    assert_eq!(d.stats.checked, 1);
    // the loop's count changed under it with no write heard (a load of other bytes): dropped at its check
    d.revalidate();
    c.lay(0x2000, &0x3802u16.to_be_bytes());
    assert!(d.find(0x2000, true, &c).is_none(), "dropped: its bytes changed");
    assert_eq!((d.len(), d.stats.changed), (0, 1));
    for _ in 0..2 {
        assert!(
            d.find(0x2000, true, &c).is_none(),
            "its key counts toward the hot count again"
        );
    }
    let s = d.find(0x2000, true, &c).expect("made again");
    let (steps, _) = drive(&mut d, &c, 0x2000, 3);
    assert_eq!(steps, 3);
    assert_ne!(s, r);
    assert_eq!(d.stats.made, 2);
}

/// A block's windows hold where each lies, with its wait states, inside one of the source's now: a window gained keeps
/// it, one whose wait states changed drops it at its check.
#[test]
fn a_block_whose_window_changed_is_dropped_at_its_check() {
    let mut c = count_loop();
    let mut d = dispatcher(native(), 1);
    let r = d.find(0x2000, true, &c).expect("made");
    c.windows.push(Window {
        base: 0x10_0000,
        end: 0x11_0000,
        ws: c.windows[0].ws,
    });
    d.revalidate();
    assert_eq!(d.find(0x2000, true, &c), Some(r), "a window gained: kept");
    c.windows[0].ws[0] = c.windows[0].ws[0].wrapping_add(1);
    d.revalidate();
    assert!(d.find(0x2000, true, &c).is_none(), "dropped at its check");
    let s = d
        .find(0x2000, true, &c)
        .expect("made again at its next meeting (hot 1)");
    assert_ne!(s, r);
    assert_eq!((d.stats.checked, d.stats.changed, d.stats.made), (2, 1, 2));
}

/// A block one of whose instructions the source does not let run translated yet ([`crate::front::Src::ok`]: the UPP's
/// poll detector reset by a load, its instructions not seen since) is held, not run and not dropped, until the source
/// lets it; a block held for a hot count's worth of checks is dropped and its key made again from what may run.
#[test]
fn a_block_whose_instructions_may_not_run_yet_is_held() {
    let mut c = count_loop();
    let mut d = dispatcher(native(), 3);
    for _ in 0..2 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    let r = d.find(0x2000, true, &c).expect("made");
    d.revalidate();
    c.not_ok.push(0x2002);
    assert!(d.find(0x2000, true, &c).is_none(), "held");
    assert_eq!((d.len(), d.stats.not_yet), (1, 1));
    c.not_ok.clear();
    assert_eq!(d.find(0x2000, true, &c), Some(r), "run once the source lets it");
    // held for three checks (the hot count): dropped, and made again shorter, before the instruction refused
    d.revalidate();
    c.not_ok.push(0x2002);
    for _ in 0..3 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    assert_eq!((d.len(), d.stats.given_up), (0, 1));
    for _ in 0..2 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    let s = d.find(0x2000, true, &c).expect("made again");
    assert_eq!(d.spans(s), [(0x2000, 0x2002)], "SUBS alone");
}

/// A making away that comes back after the code epoch moved is kept unchecked and checked at its first entry; a block
/// carried into another machine ([`Dispatcher::carried_in`]) runs there from its first meeting, its spans handed out
/// to be marked again, while the new machine's own keys start cold.
#[test]
#[allow(clippy::disallowed_methods)] // a test's own compiler thread and its waits for it: the host's, in a test only
fn a_making_back_after_a_load_and_a_carried_block_are_checked_first() {
    let c = count_loop();
    let mut d = dispatcher(
        Native::background(
            NativeOptions {
                threads: 1,
                ..NativeOptions::default()
            },
            None,
            &|job| {
                std::thread::spawn(job);
            },
        )
        .expect("the desktop executor"),
        1,
    );
    assert!(d.find(0x2000, true, &c).is_none(), "handed away");
    assert_eq!(d.in_flight(), 1);
    d.revalidate();
    let r = loop {
        d.collect(&c);
        if let Some(r) = d.probe(0x2000, true).ready() {
            break Some(r);
        }
        if d.in_flight() == 0 && d.len() == 1 {
            break None;
        }
        std::thread::yield_now();
    };
    assert_eq!(r, None, "back after the epoch moved: not ready until checked");
    let r = loop {
        if let Some(r) = d.find(0x2000, true, &c) {
            break r;
        }
        std::thread::yield_now();
    };
    assert_eq!((d.stats.checked, d.stats.made_away), (1, 1));
    let _ = d.take_fresh_spans().count();
    d.carried_in();
    assert_eq!(
        d.take_fresh_spans().collect::<Vec<_>>(),
        [(0x2000, 0x2006)],
        "marked again"
    );
    assert_eq!(d.stats.carried, 1);
    assert_eq!(d.find(0x2000, true, &c), Some(r), "run from its first meeting");
    assert!(d.find(0x2006, true, &c).is_none(), "another key: made at its hot count");
}

/// A store's records: a dispatcher keeping records gives its blocks as bytes (another guest's reader refuses them); a
/// new dispatcher takes them in, compiles them at its next run's top and runs each from its first meeting once its
/// bytes are found the same, its record going on with it; a record of other bytes is dropped at its check.
#[test]
fn a_stores_records_are_taken_into_a_new_dispatcher_and_checked_at_first_entry() {
    let c = count_loop();
    let mut d = dispatcher(Safe::new(), 3);
    d.record(true);
    for _ in 0..2 {
        assert!(d.find(0x2000, true, &c).is_none());
    }
    d.find(0x2000, true, &c).expect("made at the third meeting");
    let recs = d.records();
    assert_eq!(recs.len(), 1);
    assert_eq!((recs[0].key, recs[0].first), (key(0x2000, true), 0));
    let bytes = super::records_bytes::<Arm7>(&recs);
    assert!(
        super::records_of::<crate::ti925t::guest::Ti925t>(&bytes).is_none(),
        "another guest's reader refuses them"
    );
    let back = super::records_of::<Arm7>(&bytes).expect("read back");
    assert_eq!(back, recs);
    // a new dispatcher: the record taken in at the next run's top, run at its key's first meeting
    let mut e = dispatcher(Safe::new(), 3);
    e.preload(back);
    assert_eq!(e.pending(), 1);
    e.collect(&c);
    assert_eq!((e.pending(), e.len(), e.stats.loaded), (0, 1, 1));
    assert!(e.find(0x2000, true, &c).is_some(), "run at its first meeting");
    assert_eq!((e.stats.made, e.stats.checked, e.stats.changed), (0, 1, 0));
    let (steps, _) = drive(&mut e, &c, 0x2000, 3);
    assert_eq!(steps, 3);
    let again = e.records();
    assert_eq!(again.len(), 1, "its record goes on with it");
    assert_eq!((&again[0].block, again[0].first), (&recs[0].block, 0));
    // its key met before the record came in: the meetings go to the block, which runs at the next
    let mut g = dispatcher(Safe::new(), 3);
    assert!(g.find(0x2000, true, &c).is_none());
    assert!(g.cold_meet(0x2000, true), "counting toward the hot count");
    g.preload(recs.clone());
    g.collect(&c);
    assert!(!g.cold_meet(0x2000, true), "the key's meetings are its block's");
    assert!(g.find(0x2000, true, &c).is_some());
    assert_eq!(g.stats.made, 0);
    // while records wait, a block met before is not had without the asking that takes them in
    let mut h = dispatcher(Safe::new(), 1);
    let r = h.find(0x2002, true, &c).expect("made");
    assert_eq!(h.find(0x2002, true, &c), Some(r));
    assert_eq!(h.again(0x2002, true), Some((r, 0)));
    h.preload(recs.clone());
    assert_eq!(h.again(0x2002, true), None);
    h.collect(&c);
    assert_eq!((h.pending(), h.again(0x2002, true)), (0, Some((r, 0))));
    // a record of other bytes: compiled, then dropped at its check
    let mut other = count_loop();
    other.lay(0x2000, &0x3802u16.to_be_bytes());
    let mut f = dispatcher(Safe::new(), 3);
    f.preload(recs);
    f.collect(&other);
    assert!(f.find(0x2000, true, &other).is_none(), "dropped: its bytes differ");
    assert_eq!((f.len(), f.stats.changed), (0, 1));
}
