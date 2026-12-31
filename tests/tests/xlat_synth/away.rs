// SPDX-License-Identifier: MPL-2.0

//! Tests of blocks made off the machine's thread (one maker shared by several translators, as the browser's is), warm
//! starts and profiles, and links into closed resume points.

use std::cell::RefCell;
use std::rc::Rc;

use ngfxe_xlat::guest::Guest;
use ngfxe_xlat_c55x::cache::profile_bytes;
use ngfxe_xlat_wasm::exec::{Host, WasmExec, WasmOptions};

use super::*;

/// Blocks made off the machine's thread and taken back a few dispatcher polls later (at once, delayed or jittered),
/// the interpreter running those bundles meanwhile.
#[test]
fn blocks_made_away_translate_exactly() {
    let t = run_away(
        0x7810_A3A1,
        200,
        Shape::default(),
        Extra::None,
        false,
        Some(Schedule::Instant),
        1_500,
    );
    check(&t);
    assert!(t.translated_steps > 30_000, "too little ran translated: {t:?}");
    assert!(t.made_away > 500 && t.rounds > 0, "too few blocks made away: {t:?}");
    let d = run_away(
        0x7810_A3A2,
        150,
        Shape::default(),
        Extra::None,
        true,
        Some(Schedule::Delay(2)),
        1_500,
    );
    check(&d);
    let j = run_away(
        0x7810_A3A3,
        150,
        Shape::default(),
        Extra::Ports,
        false,
        Some(Schedule::Jitter { seed: 3, max: 4 }),
        1_500,
    );
    check(&j);
    assert!(
        d.translated_steps + j.translated_steps > 20_000,
        "too little ran translated: {d:?} {j:?}"
    );
}

/// Blocks made through the wire, as the browser's second worker makes them (copies and block as bytes): every making
/// must equal the closure's and every run the interpreter's. Half the cases make one round a making, so a block ends
/// before a bundle its copies lack.
#[test]
fn blocks_made_through_the_wire_translate_exactly() {
    let t = run_away_wire(
        0x7810_D1E0,
        200,
        Shape::default(),
        Extra::None,
        false,
        Some(Schedule::Instant),
        1_500,
        true,
        false,
    );
    check(&t);
    assert!(t.translated_steps > 30_000, "too little ran translated: {t:?}");
    assert!(
        t.wire > 500 && t.wire >= t.made_away,
        "too few makings through the wire: {t:?}"
    );
    assert_eq!(
        t.wire_differ, 0,
        "a making through the wire came to something else: {t:?}"
    );
    let j = run_away_wire(
        0x7810_D1E1,
        150,
        Shape::default(),
        Extra::Ports,
        true,
        Some(Schedule::Jitter { seed: 5, max: 4 }),
        1_500,
        true,
        false,
    );
    check(&j);
    assert_eq!(
        j.wire_differ, 0,
        "a making through the wire came to something else: {j:?}"
    );
    assert!(j.wire > 100, "too few makings through the wire: {j:?}");
}

/// A warm start's blocks made ahead through the wire: each case runs cold for its profile, then again with it, the
/// profile's entries handed off ahead of their first meeting. Every run must be the interpreter's and every making the
/// closure's.
#[test]
fn a_warm_start_made_ahead_through_the_wire_runs_as_the_interpreter() {
    let mut t = Tally::default();
    let (seed, cases) = (0x7810_3A2E, 80u32);
    for k in 0..cases {
        let mut cold = Tally::default();
        one_case(
            seed,
            k,
            Shape::default(),
            k % 2 == 1,
            1_200,
            Extra::None,
            false,
            None,
            false,
            None,
            false,
            &mut cold,
        );
        check(&cold);
        let profile = std::mem::take(&mut cold.profile);
        one_case(
            seed,
            k,
            Shape::default(),
            k % 2 == 1,
            1_200,
            Extra::None,
            false,
            Some(Schedule::Jitter { seed: 11, max: 3 }),
            true,
            Some(&profile),
            false,
            &mut t,
        );
    }
    println!(
        "xlat_synth: warm starts {} ({} makings handed off ahead), {} makings through the wire ({} differ), {} steps \
         translated of {}",
        t.warm_starts, t.warm_ahead, t.wire, t.wire_differ, t.translated_steps, t.steps
    );
    check(&t);
    assert_eq!(
        t.wire_differ, 0,
        "a making through the wire came to something else: {t:?}"
    );
    assert!(
        t.warm_starts > 40 && t.warm_ahead > 20,
        "too few makings handed off ahead: {t:?}"
    );
    assert!(t.translated_steps > 10_000, "too little ran translated: {t:?}");
}

#[test]
fn a_warm_start_from_a_profile_runs_as_the_interpreter() {
    // the cold run's profile, written and read back; a fresh translator made from it ahead of the run
    let (mut a, mut b, mut ba, mut bb) = loop_case(3);
    let mut cold = Dispatcher::new(Safe::new(), DispatchOptions::default());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 300).unwrap();
    let bytes = cold.cache.profile_bytes();
    let profile = ngfxe_xlat_c55x::cache::parse_profile(&bytes).expect("a profile");
    assert!(!profile.is_empty());
    let (mut a, mut b, mut ba, mut bb) = loop_case(3);
    let mut warm = Dispatcher::new(Safe::new(), DispatchOptions::default());
    let n = warm.warm(&mut b, &mut bb, &profile);
    assert_eq!(n as usize, profile.len(), "every profiled block made ahead");
    let ahead = warm.stats.translated;
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 300).unwrap();
    assert_eq!(warm.stats.translated, ahead, "nothing translated during the warm run");
    assert!(warm.stats.steps > 200, "the warm run ran translated: {:?}", warm.stats);
}

/// [`lockstep`] as run-ahead offers the core to the translator (`Blocks::run_blocks`: a budget in cycles to a limit).
fn lockstep_ahead(
    a: &mut Lead3<SynthBus>,
    b: &mut Lead3<SynthBus>,
    ba: &mut SynthBus,
    bb: &mut SynthBus,
    xl: &mut dyn Blocks<SynthBus>,
    steps: u64,
) -> Result<(), String> {
    let mut i = 0;
    while i < steps {
        let limit = b.clock().local + 400;
        let ran = xl.run_blocks(b, bb, limit, limit);
        let n = if ran > 0 {
            for _ in 0..ran {
                let _ = a.step(ba);
            }
            ran
        } else {
            let (sa, sb) = (a.step(ba), b.step(bb));
            if sa != sb {
                return Err(format!("step {i}: outcomes {sa:?} / {sb:?}"));
            }
            1
        };
        if a.regs() != b.regs() || a.instret() != b.instret() || a.cycles() != b.cycles() || ba.ram != bb.ram {
            return Err(format!(
                "step {i}: {:?}",
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs())
            ));
        }
        i += n;
    }
    Ok(())
}

#[test]
fn a_profile_handed_in_makes_its_blocks_at_their_first_meeting() {
    // run-ahead's entry; the cold run's profile through the trait, as a frontend keeps it beside the phone
    let opts = DispatchOptions {
        front: FrontOptions {
            unit: Unit::Cycles,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut cold = Dispatcher::new(Safe::new(), opts);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 300).unwrap();
    let bytes = Blocks::<SynthBus>::profile(&cold);
    assert_eq!(bytes, cold.cache.profile_bytes(), "the trait's profile is the cache's");
    assert!(cold.stats.steps > 200, "the cold run ran translated: {:?}", cold.stats);
    // fresh runs whose blocks are made at the thousandth meeting: without the profile none in 300 bundles; with it,
    // the loop's made at its first meeting; both the interpreter's throughout
    let hot = DispatchOptions { hot: 1_000, ..opts };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut plain = Dispatcher::new(Safe::new(), hot);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut plain, 300).unwrap();
    assert_eq!(
        plain.stats.translated, 0,
        "no block before the hot count: {:?}",
        plain.stats
    );
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut warm = Dispatcher::new(Safe::new(), hot);
    assert!(
        !Blocks::<SynthBus>::warm_from(&mut warm, b"XLP9\0\0\0\0"),
        "bytes that are not a profile are refused"
    );
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &bytes), "the profile taken");
    assert_eq!(
        Blocks::<SynthBus>::profile(&warm),
        bytes,
        "the profile's entries kept before they are made"
    );
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 300).unwrap();
    let r = report_of(&warm);
    assert!(r.contains("hot from the start, 1 of them made"), "{r}");
    assert!(warm.stats.steps > 200, "the warm run ran translated: {:?}", warm.stats);
    assert_eq!(Blocks::<SynthBus>::profile(&warm), bytes, "the same profile again");
}

/// Two translators of one program: a profile given later adds what is new, and each is told all the other knows once,
/// then what it has made since, no more at a time than there is room for.
#[test]
fn a_translator_is_told_what_another_knows_and_then_what_is_new() {
    let opts = DispatchOptions {
        front: FrontOptions {
            unit: Unit::Cycles,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut cold = Dispatcher::new(Safe::new(), opts);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 300).unwrap();
    let mut entries = cold.cache.profile().to_vec();
    let bytes = cold.cache.profile_bytes();
    // a block of a place this run never comes to
    let mut other = entries[0].clone();
    other.pc += 0x4000;

    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut warm = Dispatcher::new(Safe::new(), DispatchOptions { hot: 1_000, ..opts });
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &bytes));
    let later = profile_bytes(&[entries[0].clone(), other.clone()]);
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &later));
    entries.push(other);
    let since =
        |xl: &Dispatcher<_, _>, told: &mut Option<usize>, most| Blocks::<SynthBus>::profile_since(xl, told, most);
    let mut told = None;
    assert_eq!(
        since(&warm, &mut told, usize::MAX),
        profile_bytes(&entries),
        "both profiles, each entry once"
    );
    assert!(since(&warm, &mut told, usize::MAX).is_empty(), "nothing made yet");
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 300).unwrap();
    assert!(since(&warm, &mut told, 8).is_empty(), "no room for one");
    assert_eq!(since(&warm, &mut told, usize::MAX), bytes, "what it made");
    assert!(since(&warm, &mut told, usize::MAX).is_empty(), "and that once");
}

/// Profiles given one after another, a few entries to many known: each entry is taken once, whether it is new, given
/// before or of a block made, and one that differs in its key or its checks alone is another. The order is that they came
/// in.
#[test]
fn profiles_given_later_add_each_entry_once() {
    let opts = DispatchOptions {
        front: FrontOptions {
            unit: Unit::Cycles,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(5);
    let mut xl = Dispatcher::new(Safe::new(), opts);
    lockstep_ahead(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    let mut all = xl.cache.profile().to_vec();
    assert!(!all.is_empty(), "blocks made");
    // a few places, keys and checks, so that entries that differ in one of them alone are many
    let checks = xl.cache.profile().iter().find_map(|e| e.checks.first().copied());
    let field = checks.map_or(ngfxe_xlat::field::Field::new(0), |c| c.0);
    let mut seed = 0x7810_A3C7_u64;
    let mut any = move |n: u64| {
        seed = seed
            .wrapping_mul(0x5851_F42D_4C95_7F2D)
            .wrapping_add(0x1405_7B7E_F767_814F);
        (seed >> 33) % n
    };
    let (made, mut known) = (all.clone(), 0);
    for round in 0..400 {
        let p: Vec<_> = (0..1 + any(if round % 50 == 0 { 300 } else { 3 }))
            .map(|_| {
                let mut e = made[any(made.len() as u64) as usize].clone();
                if any(4) != 0 {
                    e.pc += 0x4000 * any(40) as u32;
                    let mut words = e.key.words();
                    words[any(5) as usize] ^= any(4) << 60;
                    e.key = ngfxe_xlat_c55x::front::Key::from_words(words);
                    e.checks.extend((0..any(3)).map(|k| (field, k as i64)));
                }
                e
            })
            .collect();
        for e in &p {
            let new = all.iter().all(|x| (x.pc, x.key, &x.checks) != (e.pc, e.key, &e.checks));
            if new {
                all.push(e.clone());
            } else {
                known += 1;
            }
        }
        assert!(Blocks::<SynthBus>::warm_from(&mut xl, &profile_bytes(&p)));
        assert!(
            Blocks::<SynthBus>::profile(&xl) == profile_bytes(&all),
            "round {round}: another list"
        );
        // the list hides an entry of a block made, so the count of those taken is looked at too
        let (taken, r) = (all.len() - made.len(), report_of(&xl));
        assert!(
            taken == 0 || r.contains(&format!("a profile of {taken} entries hot from the start")),
            "round {round}: {taken} entries were new\n{r}"
        );
    }
    assert!(all.len() > 500 && known > 100, "{} entries, {known} known", all.len());
}

/// A loop at `synth::CODE` on a tamed random state, both cores and buses: `ADD #1, AC0; ADD #2, AC0; ADD #3, AC0` (L1
/// the second), then `ADD #4, AC1; ADD #5, AC1; B L1`. With blocks of at most three bundles, the second block's end
/// links into the first block's resume point at `L1`, whose run ends at the second block.
fn resume_loop_case() -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    let (a, b, mut ba, _) = loop_case(1);
    // ADD #k, AC0 (0100000E kkkkDDDD), ADD #k, AC1; B L7 (0100101E 0LLLLLLL, relative to the next instruction: -10)
    let code = [0x40, 0x10, 0x40, 0x20, 0x40, 0x30, 0x40, 0x41, 0x40, 0x51, 0x4A, 0x76];
    let at = synth::CODE as usize;
    ba.ram[at..at + code.len()].copy_from_slice(&code);
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// A link into a resume point closed since finds its successor again (`dispatch::DispatchOptions::relink_closed`):
/// the second of two looping blocks links into the first's resume point, which is then closed, as the dispatcher closes
/// one that leaves at its first bundle in most runs. With the option the successor is found and linked again; without
/// it the chain ends there every pass.
#[test]
fn a_link_into_a_closed_resume_point_finds_its_successor_again() {
    let mut seen = Vec::new();
    for relink in [false, true] {
        let (mut a, mut b, mut ba, mut bb) = resume_loop_case();
        let mut xl = Dispatcher::new(
            Safe::new(),
            DispatchOptions {
                relink_closed: relink,
                front: FrontOptions {
                    max_bundles: 3,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
        );
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).unwrap();
        let into: Vec<(ngfxe_xlat::blocks::Ref, u16)> = xl
            .cache
            .variants()
            .flat_map(|v| v.exits.iter().filter_map(|e| e.link.filter(|l| l.1 != 0)))
            .collect();
        assert!(
            !into.is_empty(),
            "the second block's end linked into the first's resume point"
        );
        for (r, at) in into {
            xl.cache.close_resume(r, at);
        }
        let s0 = xl.stats.clone();
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 400).unwrap();
        let s = xl.stats.clone();
        seen.push((s.relinks_closed, s.firsts[0] - s0.firsts[0], s.linked - s0.linked));
    }
    let ((r0, f0, l0), (r1, f1, l1)) = (seen[0], seen[1]);
    println!(
        "xlat_synth a closed resume point: after the closing, without the option {f0} chains begun at the entry record, \
         {l0} links followed; with it {f1} and {l1}, {r1} link(s) found again"
    );
    assert_eq!(r0, 0, "no link found again without the option");
    assert!(r1 >= 1, "the closed resume point's link found again: {seen:?}");
    assert!(
        l1 > l0 && f1 < f0,
        "with the option the loop's links followed, fewer chains begun: {seen:?}"
    );
}

/// The browser's maker hook as the executors on a worker share it (`@ngfxe/core`'s `maker.ts`), natively: each host
/// opens a channel; a making is made at once by the second worker's own code (`ngfxe_xlat_wasm::maker::Maker` over the
/// C55x's wire) and its answer comes back at the next [`Hook::tick`] (another executor's turn), taken only on the
/// channel that posted it; a host gone closes its channel and its answers are dropped. Not `keyed`, every channel is
/// the guest's tag and none closes: the hook as it was before channels, the tests' control.
struct Hook {
    maker: ngfxe_xlat_wasm::maker::Maker<C55x, Maker<SynthBus>>,
    keyed: bool,
    opened: u32,
    /// The answers in the order posted: channel, making id, bytes, and whether back yet.
    answers: Vec<(u32, u64, Vec<u8>, bool)>,
    /// How often a host asked for one.
    asked: u32,
    /// How many there were at once, after each post.
    at_once: Vec<usize>,
    /// Its answers come between the runs alone.
    late: bool,
}

impl Hook {
    fn new(keyed: bool) -> Rc<RefCell<Hook>> {
        Rc::new(RefCell::new(Hook {
            maker: ngfxe_xlat_wasm::maker::Maker::new(),
            keyed,
            opened: 0,
            answers: Vec::new(),
            asked: 0,
            at_once: Vec::new(),
            late: false,
        }))
    }

    fn open(&mut self, tag: u8) -> u32 {
        self.opened += 1;
        if self.keyed {
            self.opened << 8 | u32::from(tag)
        } else {
            u32::from(tag)
        }
    }

    fn close(&mut self, channel: u32) {
        if self.keyed {
            self.answers.retain(|a| a.0 != channel);
        }
    }

    fn post(&mut self, channel: u32, id: u64, job: &[u8]) {
        let out = self.maker.make(job);
        self.answers.push((channel, id, out, false));
        self.at_once.push(self.answers.len());
    }

    fn take(&mut self, channel: u32) -> Option<(u64, Vec<u8>)> {
        self.asked += 1;
        let i = self.answers.iter().position(|a| a.0 == channel && a.3)?;
        let (_, id, out, _) = self.answers.remove(i);
        Some((id, out))
    }

    /// Another executor's turn: every answer posted so far is back.
    fn tick(&mut self) {
        for a in &mut self.answers {
            a.3 = true;
        }
    }
}

/// A host of the browser's executor over a [`Hook`], with no engine: every module is refused, so each block runs on the
/// safe executor, from the code its making came back with.
struct HookHost {
    hook: Rc<RefCell<Hook>>,
    channel: u32,
}

impl Drop for HookHost {
    fn drop(&mut self) {
        self.hook.borrow_mut().close(self.channel);
    }
}

impl Host<C55x> for HookHost {
    fn instantiate(&mut self, _: &[u8], _: u32) -> Result<u32, &'static str> {
        Err("no engine here: the safe executor runs the block")
    }

    fn call(&mut self, _: u32, _: u32, _: &mut ngfxe_xlat::exec::Ctx<'_, C55x>) -> i64 {
        // no module is placed, so no block is called here; site 0 leaves the bundles to the interpreter
        0
    }

    fn maker(&self) -> bool {
        true
    }

    fn maker_soon(&self) -> bool {
        !self.hook.borrow().late
    }

    fn make(&mut self, id: u64, job: Vec<u8>) -> bool {
        self.hook.borrow_mut().post(self.channel, id, &job);
        true
    }

    fn made(&mut self) -> Option<(u64, Vec<u8>)> {
        self.hook.borrow_mut().take(self.channel)
    }
}

type HookTranslator = Dispatcher<WasmExec<C55x, HookHost>>;

/// A translator over the browser's executor whose makings go to `hook`, on a channel opened for it, made at a block's
/// first meeting.
fn hook_translator(hook: &Rc<RefCell<Hook>>) -> HookTranslator {
    hook_translator_of(hook, WasmOptions::default(), 0)
}

/// ... with the executor's options `wasm`, a warm start's blocks ahead `every` ticks apart.
fn hook_translator_of(hook: &Rc<RefCell<Hook>>, wasm: WasmOptions, every: u64) -> HookTranslator {
    let options = DispatchOptions {
        hot: 1,
        warm_every: every,
        // the executor's count alone
        makings: 0,
        ..DispatchOptions::default()
    };
    hook_translator_with(hook, wasm, options)
}

/// ... with the dispatcher's options `options`.
fn hook_translator_with(hook: &Rc<RefCell<Hook>>, wasm: WasmOptions, options: DispatchOptions) -> HookTranslator {
    let channel = hook.borrow_mut().open(<C55x>::TAG.id);
    let host = HookHost {
        hook: Rc::clone(hook),
        channel,
    };
    Dispatcher::new(WasmExec::new(host, wasm), DispatchOptions { away: true, ..options })
}

/// Two loops in one memory, [`loop_case`]'s `ADD #1` at `synth::CODE` and its `ADD #2` 4 KiB on, both cores at the
/// first or at the second. Runs of one program that meet its places in another order number them differently, and a
/// block of the other place stands the check at its first entry: its own bytes lie there unchanged.
fn two_loops(second: bool) -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    const FURTHER: u32 = synth::CODE + 0x1000;
    let (mut a, mut b, mut ba, _) = loop_case(1);
    let (_, _, other, _) = loop_case(2);
    let (from, to) = (synth::CODE as usize, FURTHER as usize);
    ba.ram[to..to + 6].copy_from_slice(&other.ram[from..from + 6]);
    if second {
        for c in [&mut a, &mut b] {
            c.force_pc(FURTHER);
            c.regs_mut().pc = FURTHER;
        }
    }
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// Two translators of one guest share the maker, as two DSPs of one kind on a worker would: the same program, each at
/// another place of it ([`two_loops`]), each dispatcher numbering its makings from 0, each answer back while the other
/// runs. On channels of their own each takes only its own block and both run as their interpreters; keyed by the
/// guest's tag alone (the control) one takes the other's block, made at the other place, and runs it at its own.
#[test]
fn two_translators_on_one_maker_take_only_their_own_blocks() {
    let run = |keyed: bool| {
        let hook = Hook::new(keyed);
        let mut cases = [two_loops(false), two_loops(true)];
        let mut xls = [hook_translator(&hook), hook_translator(&hook)];
        let mut ends = [Ok(0), Ok(0)];
        for _ in 0..6 {
            for (k, ((a, b, ba, bb), xl)) in cases.iter_mut().zip(&mut xls).enumerate() {
                if ends[k].is_ok() {
                    ends[k] = lockstep(a, b, ba, bb, xl, 200);
                }
                hook.borrow_mut().tick();
            }
        }
        (ends, xls.map(|x| x.stats.made_away))
    };
    let (apart, made) = run(true);
    assert!(
        apart.iter().all(Result::is_ok),
        "on channels of their own a translator left its interpreter: {apart:?}"
    );
    assert!(
        made.iter().all(|&n| n > 0),
        "each translator ran a block made by the maker: {made:?}"
    );
    let (one, _) = run(false);
    println!(
        "xlat_synth one maker, two translators: on channels of their own {apart:?}; keyed by the tag alone {one:?}"
    );
    assert!(
        one.iter().any(Result::is_err),
        "keyed by the tag alone neither took the other's block: the test would not see the fault ({one:?})"
    );
}

/// A translator made again while its predecessor's makings are still with the maker (a phone restarted, a snapshot
/// restored, another phone started on the worker): the same program, begun at another place ([`two_loops`]), its makings
/// numbered from 0 again, the predecessor's answers back first. On a channel of its own it takes none of them (dropped
/// as the predecessor's host closed) and runs as its interpreter; keyed by the guest's tag alone (the control) it takes
/// the block made at the place before and runs it at its own.
#[test]
fn a_translator_made_again_takes_none_of_its_predecessors_blocks() {
    let run = |keyed: bool| {
        let hook = Hook::new(keyed);
        {
            let (mut a, mut b, mut ba, mut bb) = two_loops(false);
            let mut xl = hook_translator(&hook);
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200).expect("the translator before runs exactly");
            assert!(xl.stats.jobs > 0, "the translator before handed makings to the maker");
            assert_eq!(xl.stats.made_away, 0, "none came back before it went");
        }
        let kept = hook.borrow().answers.len();
        hook.borrow_mut().tick();
        let (mut a, mut b, mut ba, mut bb) = two_loops(true);
        let mut xl = hook_translator(&hook);
        let mut end = Ok(0);
        for _ in 0..6 {
            if end.is_ok() {
                end = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200);
            }
            hook.borrow_mut().tick();
        }
        (end, xl.stats.made_away, kept)
    };
    let (end, made, kept) = run(true);
    assert!(
        end.is_ok(),
        "on a channel of its own the translator made again left its interpreter: {end:?}"
    );
    assert!(made > 0, "it ran a block the maker made for it");
    assert_eq!(
        kept, 0,
        "the hook kept answers to a closed channel, which no one will take"
    );
    let (control, _, _) = run(false);
    println!(
        "xlat_synth one maker, a translator made again: on a channel of its own {end:?}; keyed by the tag alone {control:?}"
    );
    assert!(
        control.is_err(),
        "keyed by the tag alone the translator made again took none of the blocks before: the test would not see the \
         fault"
    );
}

/// A warm start whose entries are made at their first meeting alone, as the browser's are, asks the maker for blocks only
/// while one is away: an entry the run never meets does not keep it asking.
#[test]
fn an_entry_never_met_keeps_no_one_asking() {
    use ngfxe_xlat_c55x::cache::{parse_profile, profile_bytes};
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let mut cold = Dispatcher::new(Safe::new(), DispatchOptions::default());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 200).unwrap();
    let mut profile = parse_profile(&cold.cache.profile_bytes()).expect("a profile");
    let mut far = profile[0].clone();
    far.pc += 0x1000;
    profile.push(far);

    let hook = Hook::new(true);
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let mut warm = hook_translator(&hook);
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &profile_bytes(&profile)));
    for _ in 0..6 {
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 200).unwrap();
        hook.borrow_mut().tick();
    }
    assert!(
        warm.stats.made_away > 0,
        "the loop's blocks came back: {:?}",
        warm.stats
    );
    let (asked, jobs) = (hook.borrow().asked, warm.stats.jobs);
    // in many short runs: each is an offer at least, and the poll is due every 64
    for _ in 0..300 {
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 6).unwrap();
    }
    assert_eq!(warm.stats.jobs, jobs, "no block is made any more");
    assert_eq!(hook.borrow().asked, asked, "and none is asked for");
}

/// The profile of a warm start's `n` entries the loop of [`loop_case`] never meets.
fn never_met(n: u32) -> Vec<u8> {
    use ngfxe_xlat_c55x::cache::{parse_profile, profile_bytes};
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let mut cold = Dispatcher::new(Safe::new(), DispatchOptions::default());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut cold, 200).unwrap();
    let met = parse_profile(&cold.cache.profile_bytes()).expect("a profile");
    let far = (1..=n).map(|k| {
        let mut e = met[0].clone();
        e.pc += 0x100 * k;
        e
    });
    profile_bytes(&far.collect::<Vec<_>>())
}

/// The browser's executor told to make some of a warm start's blocks ahead ([`WasmOptions::warm_ahead`]): one is handed
/// off only while fewer than that many blocks are away, the run's own among them, and every entry's turn comes. Told
/// none, it makes those the run meets.
#[test]
fn no_more_of_a_warm_start_is_handed_off_ahead_than_the_executor_says() {
    const FAR: usize = 12;
    let bytes = never_met(FAR as u32);
    for ahead in [0, 1, 2, 5] {
        let hook = Hook::new(true);
        let (mut a, mut b, mut ba, mut bb) = loop_case(1);
        let mut warm = hook_translator_of(
            &hook,
            WasmOptions {
                warm_ahead: Some(ahead),
                ..WasmOptions::default()
            },
            0,
        );
        assert!(Blocks::<SynthBus>::warm_from(&mut warm, &bytes));
        // no answer comes: the run's own blocks are away
        for _ in 0..300 {
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 6).unwrap();
        }
        let handed = warm.stats.warm_ahead;
        let own = warm.stats.jobs - handed;
        assert!(own > 1, "{own}");
        assert_eq!(
            handed,
            u64::from(ahead).saturating_sub(own),
            "{ahead} ahead, {own} of the run's own"
        );
        for _ in 0..3_000 {
            hook.borrow_mut().tick();
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 6).unwrap();
        }
        let handed = warm.stats.warm_ahead as usize;
        let after = hook.borrow().at_once[own as usize..].iter().copied().max();
        println!("xlat_synth a warm start, {ahead} ahead: {own} of its own, {handed} handed off, {after:?} at once");
        if ahead == 0 {
            assert_eq!((handed, after), (0, None));
        } else {
            assert_eq!((handed, after), (FAR, Some(ahead as usize)), "{ahead} ahead");
        }
    }
}

/// A warm start's blocks ahead told to come apart ([`DispatchOptions::warm_every`]): one at a time, at least that much of
/// the machine's time from one to the next, and every entry's turn comes. A clock set back, as a restored machine's is,
/// holds none back.
#[test]
fn a_warm_start_s_blocks_ahead_come_apart_in_the_machine_s_time() {
    const FAR: u64 = 12;
    // over two polls of the offers apart, so that the polls alone don't keep them apart
    const EVERY: u64 = 50_000;
    let hook = Hook::new(true);
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let options = WasmOptions {
        warm_ahead: Some(2),
        ..WasmOptions::default()
    };
    let mut warm = hook_translator_of(&hook, options, EVERY);
    assert!(Blocks::<SynthBus>::warm_from(&mut warm, &never_met(FAR as u32)));
    // the time before and after each run that handed one off
    let mut at: Vec<(u64, u64)> = Vec::new();
    for _ in 0..4_000 {
        if at.len() == 6 {
            a.set_local(ngfxe_emu_core::Time(1));
            b.set_local(ngfxe_emu_core::Time(1));
            at.push((0, 0));
        }
        let (before, handed) = (b.local().0, warm.stats.warm_ahead);
        hook.borrow_mut().tick();
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut warm, 6).unwrap();
        match warm.stats.warm_ahead - handed {
            0 => {}
            1 => at.push((before, b.local().0)),
            n => panic!("{n} at once"),
        }
    }
    println!("xlat_synth a warm start's blocks ahead {EVERY} ticks apart: {at:?}");
    assert_eq!(at.len() as u64, FAR + 1, "every entry's turn, and the clock set back");
    for (k, w) in at.windows(2).enumerate().filter(|(k, _)| ![5, 6].contains(k)) {
        assert!(w[1].1 - w[0].0 >= EVERY, "{k}: {w:?}");
    }
    assert!(at[7].0 < EVERY, "none held back by the clock set back: {:?}", at[7]);
}

/// No more blocks are away at once than the dispatcher's option says ([`DispatchOptions::makings`]), a warm start's made
/// ahead taking half of them at most. A place put off asks again 64 meetings on, not at each, and gets its block
/// once there is room; without the option, or where the answers come late, all are away at once.
#[test]
fn a_block_waits_its_turn_while_enough_are_being_made() {
    const FAR: u32 = 12;
    // the bundles before any answer, and those after the last
    const FIRST: u64 = 40_000;
    const LAST: u64 = 600;
    let bytes = never_met(FAR);
    // a loop of five parts, each needing a block of its own and far from the next one's
    let mut p = Vec::new();
    for part in 1..=5 {
        links::add(&mut p, part);
        links::add(&mut p, part);
        if part < 5 {
            links::far_on(&mut p);
        }
    }
    links::back(&mut p);
    let run = |makings: u32, hot: u32, ahead: u32, late: bool| {
        let hook = Hook::new(true);
        hook.borrow_mut().late = late;
        let (mut a, mut b, mut ba, mut bb) = links::case_of(&p);
        let wasm = WasmOptions {
            warm_ahead: Some(ahead),
            ..WasmOptions::default()
        };
        let options = DispatchOptions {
            hot,
            makings,
            ..DispatchOptions::default()
        };
        let mut xl = hook_translator_with(&hook, wasm, options);
        if ahead != 0 {
            assert!(Blocks::<SynthBus>::warm_from(&mut xl, &bytes));
        }
        // no answer comes
        for _ in 0..200 {
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, FIRST / 200).unwrap();
        }
        let (most, off) = (hook.borrow().at_once.iter().copied().max(), xl.stats.put_off);
        for _ in 0..3_000 {
            hook.borrow_mut().tick();
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 6).unwrap();
        }
        let after = hook.borrow().at_once.iter().copied().max();
        let in_blocks = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, LAST).unwrap();
        println!(
            "xlat_synth {makings} makings at most, hot at {hot}, {ahead} ahead: {most:?} then {after:?} at once, {off} \
             put off, {in_blocks} of the last {LAST} bundles in blocks"
        );
        // the makings away as each of the last six was handed off
        let last = hook.borrow().at_once.iter().rev().take(6).copied().max();
        (most, after, off, (xl.stats.warm_ahead, last), in_blocks)
    };
    for hot in [1, 128] {
        let (most, _, off, _, all) = run(0, hot, 0, false);
        assert!(all > LAST / 2, "hot at {hot}: the loop runs in blocks: {all}");
        assert!(most > Some(2) && off == 0, "hot at {hot}: {most:?}, {off}");
        let (late, _, off, ..) = run(1, hot, 0, true);
        assert_eq!((late, off), (most, 0), "hot at {hot}: answers that come late");
        for makings in [1, 2] {
            let (few, after, off, _, in_blocks) = run(makings, hot, 0, false);
            assert_eq!((few, after), (Some(makings as usize), Some(makings as usize)));
            assert!(off > 0, "some waited");
            assert!(
                in_blocks * 10 >= all * 9,
                "each has its block in the end: {in_blocks} of {all}"
            );
            assert!(
                hot == 1 || off <= FIRST / u64::from(ngfxe_xlat::exec::LATER),
                "{off} asked in {FIRST} bundles"
            );
        }
    }
    // half the room is the run's own
    let (_, after, _, (ahead, last), _) = run(4, 128, 32, false);
    assert_eq!((after, ahead, last), (Some(4), u64::from(FAR), Some(2)));
    let (most, ..) = run(4, u32::MAX, 32, false);
    assert_eq!(most, None, "nothing is made ahead before the run's first making");
    // as built, and by the node's switch
    let mut d = Dispatcher::new(Safe::new(), DispatchOptions::default());
    assert_eq!(d.opts.makings, ngfxe_xlat::exec::MAKINGS);
    for (on, count) in [(false, 0), (true, ngfxe_xlat::exec::MAKINGS)] {
        Blocks::<SynthBus>::few_makings(&mut d, on);
        assert_eq!(d.opts.makings, count);
    }
}
