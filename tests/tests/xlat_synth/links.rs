// SPDX-License-Identifier: MPL-2.0

//! **The links in the blocks' code and the lookups' memo**, on small loops of short blocks run in lockstep against
//! the interpreter on the desktop executor: a block dropped as useless takes with it only the links into its own
//! entries, and one tried first with every pass counted stays where its links ran it well; an exit's lookup that found
//! nothing is made again once a block is placed at its pc, and not for a block placed elsewhere; a move of the code
//! epoch drops every link and every memo. And a loop that reads a port, run ahead over the machine's steps.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_xlat::field::Field;
use ngfxe_xlat_c55x::field::C55xFields as _;
use ngfxe_xlat_native::{Native, NativeOptions};
use ngfxe_xlat_testkit::sched::Order;

/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `MOV [rnd(]Smem << Tx[)], ACx`: a load through `*AR1` here.
const LOAD: &str = "11011101 MMMMMMMM xrddtt11";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";

/// `MOV #K16 << #16, ACx`; `MOV src, dst` and `ADD src, dst` (ACx's code x, ARx's 8 + x); `SUB #k4, dst`.
const MOV_K16_HI: &str = "01111010 KKKKKKKK KKKKKKKK xxdd101x";
const MOV_REG: &str = "0010001E SSSSDDDD";
const ADD_REG: &str = "0010010E SSSSDDDD";
const SUB_K4: &str = "0100001E kkkkDDDD";
/// `BCC L8, cond` (relative to the next instruction); the condition `ARx != #0`.
const BCC_L8: &str = "0000010E xCCCCCCC LLLLLLLL";

/// The data word AR1 points at in [`useless_case`], marked slow: every access there is the interpreter's.
const SLOW_WORD: u16 = 0x9000;

fn ins(p: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)]) {
    let enc = encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
    p.extend_from_slice(enc.bytes());
}

/// `ADD #k, AC0`.
pub(super) fn add(p: &mut Vec<u8>, k: u32) {
    ins(p, ADD_K4, &[(b'k', k), (b'D', 0)]);
}

/// A branch back to the program's start, then two NOPs (the memory's bytes after it never read as its parallel
/// second).
pub(super) fn back(p: &mut Vec<u8>) {
    let l = -(p.len() as i32 + 3);
    ins(p, B_L16, &[(b'L', l as u32 & 0xFFFF)]);
    p.extend_from_slice(&[0x20, 0x20]);
}

/// A branch over 80 one-byte NOPs: more than the bundles a making copies and holds from its start (72), so that what
/// follows keeps its own counters while it is away.
pub(super) fn far_on(p: &mut Vec<u8>) {
    const FAR: u32 = 80;
    ins(p, B_L16, &[(b'L', FAR)]);
    p.resize(p.len() + FAR as usize, 0x20);
}

/// The program's byte address `at` bytes from its start.
fn pc(at: usize) -> u32 {
    synth::CODE + at as u32
}

/// Both cores and their buses: the interpreter's, the translator's (as [`lockstep`] takes them).
pub(super) type Cores = (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus);

/// Both cores and buses of [`loop_case`]'s state with `code` at `synth::CODE` instead, AR1 at [`SLOW_WORD`] (page 0,
/// linear), run 300 bundles by the interpreter first (the tripwires' ages saturated: one key a pc).
pub(super) fn case_of(code: &[u8]) -> Cores {
    let (mut a, mut b, mut ba, _) = loop_case(1);
    let at = synth::CODE as usize;
    ba.ram[at..at + code.len()].copy_from_slice(code);
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        r.ar[1] = SLOW_WORD;
        r.arh[1] = 0;
        r.mdp05 = 0;
        r.mdp67 = 0;
        r.dph = 0;
        // AR1 linear (ST2_55's AR1LC)
        r.st[2] &= !(1 << 1);
    }
    let mut bb = ba.clone();
    for _ in 0..300 {
        let _ = a.step(&mut ba);
        let _ = b.step(&mut bb);
    }
    assert!(a.regs() == b.regs(), "the interpreter alike on both");
    (a, b, ba, bb)
}

/// The useless block's loop, blocks of at most two bundles: `A` = `ADD #1, AC0` twice; `X` = a load through AR1 (at a
/// slow word: its guard fails at its first bundle in every run), `ADD #2, AC0`; then `ADD #3, AC0` twice and a branch
/// back. The interpreter runs the load; `Y` (the `ADD #2` and the first `ADD #3`) and `Z` (the second `ADD #3` and the
/// branch) follow, so the code's links are `Y -> Z -> A -> X`. `X`'s side exit leads back into `X` (the entry record's
/// variant), each such run leaves at its first bundle, and `X` is dropped as useless. Returns the cores and buses and
/// the pcs of `A`, `X` (L1), `Y` and `Z`.
fn useless_case() -> (Cores, [u32; 4]) {
    let mut p = Vec::new();
    add(&mut p, 1);
    add(&mut p, 1);
    let l1 = p.len();
    ins(&mut p, LOAD, &[(b'M', 0x21), (b'r', 0), (b'd', 1), (b't', 0)]);
    let y = p.len();
    add(&mut p, 2);
    add(&mut p, 3);
    let z = p.len();
    add(&mut p, 3);
    back(&mut p);
    (case_of(&p), [pc(0), pc(l1), pc(y), pc(z)])
}

/// The live variant at `pc` (one here).
fn variant_at<E: Executor<C55x>>(xl: &Dispatcher<E>, pc: u32) -> Option<ngfxe_xlat::blocks::Ref> {
    (0..256)
        .filter_map(|s| xl.cache.at_slot(s))
        .find(|&r| xl.cache.get(r).is_some_and(|v| v.pc == pc))
}

/// The targets of `r`'s links in the code at the frame's generation, over all its chain points.
fn code_links<E: Executor<C55x>>(
    xl: &Dispatcher<E>,
    r: ngfxe_xlat::blocks::Ref,
) -> Vec<(ngfxe_xlat::blocks::Ref, u16)> {
    let generation = xl.frame.head.link_gen;
    xl.cache.get(r).map_or_else(Vec::new, |v| {
        v.code_links
            .iter()
            .flat_map(|c| c.ways.iter().filter(|w| w.0 == generation).filter_map(|w| w.1))
            .collect()
    })
}

/// The desktop executor, its writes logged (the lockstep compares the RAM).
fn native() -> Native<C55x> {
    Native::new(NativeOptions {
        log_writes: true,
        ..NativeOptions::default()
    })
    .unwrap()
}

/// A dispatcher over `exec` for blocks of at most two bundles, a useless one tried first with `close_trial`, the slow
/// word marked.
fn short_blocks_tried<E: Executor<C55x>>(exec: E, away: bool, close_trial: bool) -> Dispatcher<E> {
    let mut xl = Dispatcher::new(
        exec,
        DispatchOptions {
            away,
            // every start's making handed off at once
            makings: 0,
            close_trial,
            front: FrontOptions {
                max_bundles: 2,
                ..FrontOptions::default()
            },
            ..DispatchOptions::default()
        },
    );
    xl.mark_slow(u32::from(SLOW_WORD), u32::from(SLOW_WORD) + 1);
    xl
}

/// [`short_blocks_tried`], a useless block dropped untried.
fn short_blocks<E: Executor<C55x>>(exec: E, away: bool) -> Dispatcher<E> {
    short_blocks_tried(exec, away, false)
}

/// **A useless block's drop unsets exactly the links into its own entries**: `X` is dropped once its runs left at
/// their first bundle; the link `A -> X` goes with it, `Y -> Z` and `Z -> A` stay at the same generation, set once, and
/// are followed on every pass after.
#[test]
fn a_useless_blocks_drop_unsets_only_the_links_into_it() {
    let ((mut a, mut b, mut ba, mut bb), [pa, px, py, pz]) = useless_case();
    let mut xl = short_blocks(native(), false);
    // until X is dropped
    let mut x = None;
    for _ in 0..200 {
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 16).unwrap();
        x = x.or_else(|| variant_at(&xl, px));
        if xl.cache.dropped_useless != 0 {
            break;
        }
    }
    let x = x.expect("X made");
    assert_eq!(xl.cache.dropped_useless, 1, "X dropped as useless: {:?}", xl.stats);
    assert!(xl.cache.get(x).is_none(), "X gone");
    let (ra, ry, rz) = (
        variant_at(&xl, pa).unwrap(),
        variant_at(&xl, py).unwrap(),
        variant_at(&xl, pz).unwrap(),
    );
    assert_eq!(xl.frame.head.link_gen, 1, "the drop moved no generation");
    // no link in the code into X; the others where they were
    for s in 0..256 {
        if let Some(r) = xl.cache.at_slot(s) {
            assert!(
                code_links(&xl, r).iter().all(|t| xl.cache.get(t.0).is_some()),
                "a link in the code into a block that is gone"
            );
        }
    }
    assert!(code_links(&xl, ra).is_empty(), "A's link into X unset");
    assert_eq!(code_links(&xl, ry), vec![(rz, 0)], "Y -> Z kept");
    assert_eq!(code_links(&xl, rz), vec![(ra, 0)], "Z -> A kept");
    // and followed in the code on every pass, none set again
    let (set, hops) = (xl.stats.links_set, xl.stats.hops);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 400).unwrap();
    assert_eq!(xl.stats.links_set, set, "no link set again: {:?}", xl.stats);
    assert!(
        xl.stats.hops >= hops + 80,
        "Y -> Z and Z -> A followed in the code: {} hops then {}",
        hops,
        xl.stats.hops
    );
    assert_eq!(xl.frame.head.link_gen, 1);
}

/// [`useless_case`] with `X`'s load going on by two words a pass, `*(AR1 + T0)`, over data of which [`now_and_then`] marks
/// some slow. Returns the cores and buses and the pcs of `A` and `X`.
fn passing_case() -> (Cores, [u32; 2]) {
    let mut p = Vec::new();
    add(&mut p, 1);
    add(&mut p, 1);
    let l1 = p.len();
    ins(&mut p, LOAD, &[(b'M', 0x27), (b'r', 0), (b'd', 1), (b't', 0)]);
    add(&mut p, 2);
    add(&mut p, 3);
    add(&mut p, 3);
    back(&mut p);
    let (mut a, mut b, ba, bb) = case_of(&p);
    for c in [&mut a, &mut b] {
        c.regs_mut().ar[1] = SLOW_WORD;
        c.regs_mut().t[0] = 2;
    }
    ((a, b, ba, bb), [pc(0), pc(l1)])
}

/// The dispatcher of [`passing_case`], a useless block tried first or not: `X` leaves at its first bundle in 16 passes of
/// every 128 (a granule of its data slow), fewer than half of the passes a trial counts.
fn now_and_then(close_trial: bool) -> Dispatcher<Native<C55x>> {
    let mut xl = short_blocks_tried(native(), false, close_trial);
    for k in 1..80 {
        let lo = u32::from(SLOW_WORD) + 0x100 * k;
        xl.mark_slow(lo, lo + 32);
    }
    xl
}

/// **A block its links run well passes its trial** (`DispatchOptions::close_trial`): most passes of `X` come through
/// `A`'s link in the code, which the dispatcher does not count, so without the trial `X` is dropped in the first slow
/// words it meets. With it the link is taken out, `X`'s next 128 passes are counted, and it stays, linked again.
#[test]
fn a_block_the_links_run_well_passes_its_trial() {
    let mut ran = [0; 2];
    for (trial, ran) in [false, true].into_iter().zip(&mut ran) {
        let ((mut a, mut b, mut ba, mut bb), [pa, px]) = passing_case();
        let mut xl = now_and_then(trial);
        *ran = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 60_000).unwrap();
        let s = &xl.stats;
        if trial {
            assert_eq!(xl.cache.dropped_useless, 0, "{s:?}");
            assert!(s.trials >= 1 && s.trials_kept == s.trials, "{s:?}");
            let (ra, rx) = (variant_at(&xl, pa).unwrap(), variant_at(&xl, px).unwrap());
            assert_eq!(code_links(&xl, ra), vec![(rx, 0)], "A -> X set again");
        } else {
            assert_eq!(xl.cache.dropped_useless, 1, "{s:?}");
            assert_eq!(s.trials, 0);
        }
    }
    assert!(
        ran[1] > ran[0] + 5_000,
        "bundles in blocks without the trial and with it: {ran:?}"
    );
}

/// **A block that always leaves fails its trial**: [`useless_case`]'s `X` is tried once and dropped, every bundle as the
/// interpreter's.
#[test]
fn a_block_that_always_leaves_fails_its_trial() {
    let ((mut a, mut b, mut ba, mut bb), [_, px, ..]) = useless_case();
    let mut xl = short_blocks_tried(native(), false, true);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 3_000).unwrap();
    assert_eq!((xl.stats.trials, xl.stats.trials_kept), (1, 0), "{:?}", xl.stats);
    assert_eq!(xl.cache.dropped_useless, 1);
    assert!(variant_at(&xl, px).is_none(), "X gone");
}

/// **A move of the code epoch drops every link and every memo**: on [`useless_case`] once `X` is gone, `A`'s exit to
/// L1 finds nothing and its memo holds pass after pass; code rewritten in place (the same bytes, through
/// `Processor::invalidate_code`) moves the generation once, the links are set again, and `A`'s exit looks L1 up again
/// before anything is placed there.
#[test]
fn a_code_epoch_move_drops_every_link_and_every_memo() {
    let ((mut a, mut b, mut ba, mut bb), [pa, px, py, pz]) = useless_case();
    let mut xl = short_blocks(native(), false);
    for _ in 0..200 {
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 16).unwrap();
        if xl.cache.dropped_useless != 0 {
            break;
        }
    }
    assert_eq!(xl.cache.dropped_useless, 1);
    // the memo holds: A's exit looked L1 up once, then kept the miss
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
    let [missed, kept] = xl.stats.misses;
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
    assert_eq!(
        xl.stats.misses[0], missed,
        "no lookup made again: {:?}",
        xl.stats.misses
    );
    assert!(xl.stats.misses[1] >= kept + 20, "the miss kept: {:?}", xl.stats.misses);
    let set = xl.stats.links_set;
    let placed = xl.cache.placed_at(px);
    // to Y's pc, both cores through the interpreter
    for _ in 0..64 {
        if b.regs().pc == py {
            break;
        }
        let _ = a.step(&mut ba);
        let _ = b.step(&mut bb);
    }
    assert_eq!(b.regs().pc, py, "at Y");
    // the program's first bytes written again (unchanged) on both cores
    for c in [&mut a, &mut b] {
        c.invalidate_code(ngfxe_emu_core::AddrRange {
            start: u64::from(pa),
            end: u64::from(pa) + 2,
        });
    }
    // one chain, Y -> Z -> A: A's exit looks L1 up again (its memo did not outlive the move), nothing placed there
    let ran = xl.try_run(&mut b, &mut bb, 64, None).expect("Y ran");
    for _ in 0..ran {
        let _ = a.step(&mut ba);
    }
    assert!(a.regs() == b.regs(), "the chain as the interpreter");
    assert_eq!(
        xl.stats.misses[0],
        missed + 1,
        "L1 looked up again: {:?}",
        xl.stats.misses
    );
    assert_eq!(
        xl.cache.placed_at(px),
        placed,
        "nothing placed at L1 before that lookup"
    );
    assert_eq!(xl.frame.head.link_gen, 2, "the move dropped every link once");
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
    let (ry, rz) = (variant_at(&xl, py).unwrap(), variant_at(&xl, pz).unwrap());
    let ra = variant_at(&xl, pa).unwrap();
    assert!(xl.stats.links_set > set, "the links set again: {:?}", xl.stats);
    assert_eq!(
        code_links(&xl, ry),
        vec![(rz, 0)],
        "Y -> Z set again at the new generation"
    );
    assert_eq!(
        code_links(&xl, rz),
        vec![(ra, 0)],
        "Z -> A set again at the new generation"
    );
}

/// **A memoized miss turns into a hit once a block is placed at its pc, and only then**: a loop of three blocks, `U`
/// at L0, `V` at L1 and `W` at L2, made off the machine's thread and taken back the newest first (one compiler, its
/// queue LIFO): `W` first, whose exit to L0 finds nothing (`U` not back) and keeps the miss; `V` taken back at another
/// pc leaves the memo as it is; `U` taken back at L0 makes the next lookup, which links `W -> U`.
#[test]
fn a_memoized_miss_is_looked_up_again_only_once_a_block_is_placed_at_its_pc() {
    let mut p = Vec::new();
    add(&mut p, 1);
    add(&mut p, 1);
    let l1 = p.len();
    add(&mut p, 2);
    add(&mut p, 2);
    let l2 = p.len();
    add(&mut p, 3);
    back(&mut p);
    let (pu, pv, pw) = (pc(0), pc(l1), pc(l2));
    let (mut a, mut b, mut ba, mut bb) = case_of(&p);
    let exec = Scheduled::new(
        native(),
        Schedule::Queue {
            per: 12,
            order: Order::Lifo,
            seed: 0,
        },
    );
    let mut xl = short_blocks(exec, true);
    // the counts before the stretch in which V came back, and in which U came back
    let (mut at_v, mut at_u) = (None, None);
    for _ in 0..2_000 {
        let before = xl.stats.misses;
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 4).unwrap();
        if at_v.is_none() && xl.cache.variants_at(pv) != 0 {
            assert_eq!(xl.cache.variants_at(pu), 0, "V back before U (the newest first)");
            at_v = Some(before);
        }
        if at_v.is_some() && xl.cache.variants_at(pu) != 0 {
            at_u = Some(before);
            break;
        }
    }
    let (at_v, at_u) = (at_v.expect("V back"), at_u.expect("U back"));
    assert!(xl.cache.variants_at(pw) != 0, "W back first");
    assert!(at_v[0] >= 1, "W's exit looked L0 up and found nothing: {at_v:?}");
    assert_eq!(
        at_u[0], at_v[0],
        "V placed at another pc: no lookup made again ({at_v:?} then {at_u:?})"
    );
    assert!(at_u[1] > at_v[1], "the miss kept meanwhile: {at_v:?} then {at_u:?}");
    // U placed at L0: W's exit looks it up and links it
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
    let (rw, ru) = (variant_at(&xl, pw).unwrap(), variant_at(&xl, pu).unwrap());
    assert!(
        xl.cache
            .get(rw)
            .is_some_and(|v| v.exits.iter().any(|e| e.link == Some((ru, 0)))),
        "W's exit linked to U"
    );
    assert_eq!(xl.stats.misses[0], at_u[0], "found, not missed: {:?}", xl.stats.misses);
}

/// A loop entered in two ways with its accumulator the same or not. `L0` sets AC1 to `k << 16`, a constant of the block
/// made there, and `L1` adds it to AC0 in an inner loop of five passes: the block's end leads back to `L1`, a place
/// inside it whose code takes AC1 as known. After `ROUNDS` such rounds, and then after every third, AC1 comes from AC2
/// instead, which AC3 changes places with, and a branch leads to `L1` from outside: with `k << 16` one time, with that
/// value and the bits `differ` changed the next. Returns the cores and buses.
fn accumulator_case(k: u32, differ: u64) -> Cores {
    const ROUNDS: u16 = 250;
    let mut p = Vec::new();
    let to = |p: &mut Vec<u8>, at: usize, ar: u32| {
        let l = at as i32 - (p.len() as i32 + 3);
        ins(p, BCC_L8, &[(b'C', 0x18 + ar), (b'L', l as u32 & 0xFF)]);
    };
    let mov = |p: &mut Vec<u8>, from: u32, to: u32| ins(p, MOV_REG, &[(b'S', from), (b'D', to)]);
    ins(&mut p, MOV_K16_HI, &[(b'K', k), (b'd', 1)]);
    mov(&mut p, 8 + 3, 8 + 2);
    let l1 = p.len();
    ins(&mut p, ADD_REG, &[(b'S', 1), (b'D', 0)]);
    ins(&mut p, SUB_K4, &[(b'k', 1), (b'D', 8 + 2)]);
    to(&mut p, l1, 2);
    ins(&mut p, SUB_K4, &[(b'k', 1), (b'D', 8 + 4)]);
    to(&mut p, 0, 4);
    mov(&mut p, 8 + 6, 8 + 4);
    for (from, to) in [(2, 1), (3, 2), (1, 3)] {
        mov(&mut p, from, to);
    }
    mov(&mut p, 8 + 3, 8 + 2);
    // taken always (AR3 stays 5), an exit of its block; then a branch to itself
    to(&mut p, l1, 3);
    ins(&mut p, B_L16, &[(b'L', 0xFFFD)]);
    p.extend_from_slice(&[0x20, 0x20]);
    let (mut a, mut b, mut ba, mut bb) = case_of(&p);
    // AC1's constant as the core makes it
    for c in [&mut a, &mut b] {
        c.force_pc(synth::CODE);
    }
    let _ = (a.step(&mut ba), b.step(&mut bb));
    let known = a.regs().ac[1];
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        (r.ac[2], r.ac[3]) = (known, known ^ differ);
        (r.ar[2], r.ar[3], r.ar[4], r.ar[6]) = (5, 5, ROUNDS, 3);
        c.force_pc(synth::CODE);
    }
    assert!(a.regs() == b.regs(), "the interpreter alike on both");
    (a, b, ba, bb)
}

/// **A link into the middle of a block checks an accumulator whole**, in the code (`DispatchOptions::wide_checks`) or by
/// the run loop's lookup (`DispatchOptions::look_far`): entered from outside with a value that differs from the block's
/// in either half, by a guard bit, by the sign at the 32 bits' edge or in the lowest bit, the loop runs as in the
/// interpreter. While the value is the block's, the run goes on without the dispatcher with either, and with neither
/// every pass goes through it.
#[test]
fn a_link_into_a_block_checks_an_accumulator_whole() {
    for k in [0x8000, 0x7FFF, 0xFFFF, 0x0001] {
        for differ in [1 << 39, 0xFF << 32, 1 << 32, 1 << 31, 1, 0xFF_FFFF_FFFF] {
            let mut own = [0; 4];
            for (i, own) in own.iter_mut().enumerate() {
                let (mut a, mut b, mut ba, mut bb) = accumulator_case(k, differ);
                let mut xl = Dispatcher::new(
                    native(),
                    DispatchOptions {
                        away: false,
                        wide_checks: i & 1 != 0,
                        look_far: i & 2 != 0,
                        ..DispatchOptions::default()
                    },
                );
                let name = format!("{k:#x} {differ:#x} {i}");
                // the rounds before AC1 comes from elsewhere
                lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 3_000).unwrap_or_else(|e| panic!("{name}: {e}"));
                let s = &xl.stats;
                *own = s.entries - s.hops;
                // a link in the code to a point that takes AC1 as known
                let checked = |t: (ngfxe_xlat::blocks::Ref, u16)| {
                    let point = usize::from(t.1).checked_sub(1);
                    let v = xl.cache.get(t.0);
                    v.zip(point)
                        .and_then(|(v, i)| v.resumes.get(i)?.as_ref())
                        .is_some_and(|r| r.checks.iter().any(|c| c.0 == Field::AC1))
                };
                let inside = xl
                    .cache
                    .variants()
                    .flat_map(|v| v.code_links.iter().flat_map(|c| c.ways))
                    .any(|w| w.0 == xl.frame.head.link_gen && w.1.is_some_and(checked));
                assert_eq!(
                    inside,
                    i & 1 != 0,
                    "{name}: a link in the code into the block's middle: {s:?}"
                );
                assert!(i & 2 != 0 || s.lookups == 0, "{name}: {s:?}");
                lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 5_000).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
            assert!(
                own[1..].iter().all(|&n| n * 4 < own[0]),
                "{k:#x} {differ:#x}: blocks the dispatcher entered with neither, one, the other, both: {own:?}"
            );
        }
    }
}

/// **A side exit is followed inside the run, and never to a block that is gone or was made of other code**
/// (`DispatchOptions::look_far`): a loop of ninety `ADD #k, AC0` run by budgets that end inside its blocks' later
/// segments, whose guards then lead to the block made at that bundle before. Between the runs a bundle is written over
/// with another `k` (the block that holds it, a side exit's target among them, made anew at its next use) or a block is
/// dropped. Every bundle is the interpreter's; without the option no side exit is followed inside a run.
#[test]
fn a_side_exit_is_followed_to_the_block_that_stands_there_now() {
    let mut aside = [0; 2];
    for (look_far, aside) in [false, true].into_iter().zip(&mut aside) {
        let mut p = Vec::new();
        for _ in 0..90 {
            add(&mut p, 1);
        }
        back(&mut p);
        let (mut a, mut b, mut ba, mut bb) = case_of(&p);
        let mut xl = Dispatcher::new(
            native(),
            DispatchOptions {
                away: false,
                look_far,
                ..DispatchOptions::default()
            },
        );
        // the code at `at` changed, as both cores learn it
        let changed = |a: &mut Lead3<SynthBus>, b: &mut Lead3<SynthBus>, at: usize| {
            for c in [a, b] {
                c.invalidate_code(ngfxe_emu_core::AddrRange {
                    start: at as u64,
                    end: at as u64 + 2,
                });
            }
        };
        let (code, tail) = (synth::CODE as usize, synth::CODE as usize + p.len());
        let (mut rng, mut gone, mut anew) = (0x7825_51DEu32, 0, 0);
        for round in 0..6_000 {
            rng = rng.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            let (what, n) = (rng >> 29, (rng >> 8) as usize % 90);
            // three quiet rounds of four: the blocks are met again
            if round & 3 == 0 && what < 3 {
                let (at, k) = (code + 2 * n, 1 + (rng >> 20 & 7));
                for ram in [&mut ba.ram, &mut bb.ram] {
                    ram[at + 1] = (k << 4) as u8;
                }
                changed(&mut a, &mut b, at);
                anew += 1;
            } else if round & 3 == 0 && what == 3 {
                let live: Vec<_> = (0..256).filter_map(|s| xl.cache.at_slot(s)).collect();
                if let Some(&r) = live.get(n % live.len().max(1)) {
                    // the links in the code go with the epoch, the entry records keep naming it
                    xl.cache.drop_variant(r, true);
                    changed(&mut a, &mut b, tail);
                    gone += 1;
                }
            }
            let steps = 9 + u64::from(rng >> 16 & 63);
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, steps)
                .unwrap_or_else(|e| panic!("round {round}, look_far {look_far}: {e}"));
        }
        assert!(
            gone > 100 && anew > 300,
            "{gone} blocks dropped, {anew} bundles written over"
        );
        *aside = xl.stats.side_looks;
        assert!(xl.stats.side_follows > 1_000, "{:?}", xl.stats);
    }
    assert!(
        aside[0] == 0 && aside[1] > 500,
        "side exits followed inside a run: {aside:?}"
    );
}

/// **A link into a block that reads a port is followed only before the step's end**, whichever bundle of whichever block
/// the step ends at ([`ngfxe_xlat_testkit::steps`]): on the desktop executor, whose run follows the links, and on the
/// safe one, whose links are the dispatcher's.
#[test]
fn a_step_ends_at_every_bundle_of_linked_blocks() {
    let on = |name: &str, s: Result<ngfxe_xlat_testkit::steps::Stepped, String>, by_link: bool| {
        let s = s.unwrap_or_else(|why| panic!("{name}: {why}"));
        assert!(
            s.in_blocks * 10 > s.bundles * 9 && s.crossed > 1_000 && (s.hops > 1_000) == by_link,
            "{name}: {s:?}"
        );
    };
    on("safe", ngfxe_xlat_testkit::steps::check(&Safe::new, &mut |_| ()), false);
    on(
        "native",
        ngfxe_xlat_testkit::steps::check(&|| Native::new(NativeOptions::default()).unwrap(), &mut |_| ()),
        true,
    );
}
