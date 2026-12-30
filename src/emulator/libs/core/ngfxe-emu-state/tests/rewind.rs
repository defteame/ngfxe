// SPDX-License-Identifier: MPL-2.0

//! A capture taken at step N and restored (into the same machine, into a REBUILT one, or written out and loaded as a
//! snapshot file) runs on to the uninterrupted run's state bit for bit. The oldest capture, the one a failure writes
//! out, reaches back before a panic or is plainly after it. Scheduler callbacks survive a rebuild (stable ids, no
//! pointers), and what is not a state is refused.
//!
//! The machine is the context, a RAM model and a small register machine standing in for the ARM core. Its program
//! reads RAM, mixes the value into an accumulator and writes it back at a walking cursor. A scheduler callback fires
//! every 7 ticks and read-modify-writes a word inside the cursor's walk, so the pending event's deadline, `arg` and the
//! queue's `seq` all reach guest memory. The callback derives its value from machine state only.

use ngfxe_device_bench::NullSink;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_of, fnv1a64_u32_le};
use ngfxe_emu_core::{CTX_STATE_VERSION, CallbackId, Ctx, Deferred, NetId, ResultCode, VisitError};
use ngfxe_emu_state::d4sn::{self, SnapId};
use ngfxe_emu_state::rewind::{MAX_SLOTS, Rewind};
use ngfxe_emu_state::{Packed, Registry, SectionSource, SlotRef};
use ngfxe_emu_state::{Visit, Visitor};

const RAM_SIZE: usize = 0x1_0000;
const CB_WORD: usize = 0x2080;
const CB_TICKLE: CallbackId = CallbackId(7);
const CB_PERIOD: u64 = 7;

const K_ID: SnapId = SnapId {
    machine_config: 0xC0FF_EE00_0123_4567,
    firmware: 0xF00D_FACE_89AB_CDEF,
    options: 0x0123,
    die: 0x4567,
};

/// The RAM model: its region count is a build fact, as the bus's space states its region list.
#[derive(ngfxe_emu_state::Visit)]
struct Ram {
    #[fact("the number of regions")]
    nregions: u8,
    #[whole]
    bytes: Box<[u8; RAM_SIZE]>,
    #[state]
    n_reads: u64,
    #[state]
    n_writes: u64,
}

impl Ram {
    fn rd32(&mut self, a: usize) -> u32 {
        self.n_reads += 1;
        u32::from_be_bytes(self.bytes[a..a + 4].try_into().unwrap())
    }
    fn wr32(&mut self, a: usize, v: u32) {
        self.n_writes += 1;
        self.bytes[a..a + 4].copy_from_slice(&v.to_be_bytes());
    }
}

/// The register machine: a small guest loop.
#[derive(ngfxe_emu_state::Visit, Default)]
struct Cpu {
    #[state]
    regs: [u32; 16],
    #[state]
    pc: u32,
}

impl Cpu {
    fn start(&mut self) {
        *self = Cpu { regs: [0; 16], pc: 0 };
    }
    /// One instruction: `r0 = r4 + r3; r2 = [r0]; r1 += r2; r1 ^= 0x5A; r1 += 1; [r0+4] = r1; r3 = (r3+4) & 0xFF0`.
    fn step(&mut self, ram: &mut Ram) {
        let r = &mut self.regs;
        match self.pc {
            0 => r[4] = 0x2000,
            1 => r[3] = 0,
            2 => r[1] = 0,
            3 => r[0] = r[4].wrapping_add(r[3]),
            4 => r[2] = ram.rd32(r[0] as usize),
            5 => r[1] = r[1].wrapping_add(r[2]),
            6 => r[1] ^= 0x5A,
            7 => r[1] = r[1].wrapping_add(1),
            8 => ram.wr32(r[0] as usize + 4, r[1]),
            9 => r[3] = r[3].wrapping_add(4),
            10 => r[3] &= 0xFF0,
            _ => {
                self.pc = 3;
                return;
            }
        }
        self.pc += 1;
    }
}

struct Mach {
    ctx: Ctx,
    ram: Ram,
    cpu: Cpu,
    fold: u64,
    cb_calls: u64,
}

impl SectionSource for Mach {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match index {
            0 => self.ctx.visit(v),
            1 => self.ram.visit(v),
            2 => self.cpu.visit(v),
            _ => v.fail(ResultCode::ErrInval, "no such section".into()),
        }
    }
}

struct Fix {
    m: Mach,
    reg: Registry,
}

fn machine(name: &'static str, nregions: u8) -> Mach {
    let mut ctx = Ctx::new(name);
    ctx.sched.register(CB_TICKLE, "tickle").unwrap();
    Mach {
        ctx,
        ram: Ram {
            nregions,
            bytes: vec![0; RAM_SIZE].into_boxed_slice().try_into().unwrap(),
            n_reads: 0,
            n_writes: 0,
        },
        cpu: Cpu::default(),
        fold: FNV1A64_OFFSET,
        cb_calls: 0,
    }
}

fn registry(cpu_version: u32) -> Registry {
    let mut reg = Registry::new();
    reg.register("ctx", CTX_STATE_VERSION).unwrap();
    reg.register("space", 1).unwrap();
    reg.register("cpu", cpu_version).unwrap();
    reg
}

fn build(name: &'static str) -> Fix {
    Fix {
        m: machine(name, 1),
        reg: registry(4),
    }
}

fn start(f: &mut Fix) {
    f.m.cpu.start();
    f.m.ctx.sched.post(f.m.ctx.now, CB_PERIOD, CB_TICKLE, 3, 0).unwrap();
}

fn fold_regs(h: u64, cpu: &Cpu) -> u64 {
    let h = cpu.regs.iter().fold(h, |h, r| fnv1a64_u32_le(h, *r));
    fnv1a64_u32_le(h, cpu.pc)
}

fn fold_u64(h: u64, v: u64) -> u64 {
    fnv1a64_u32_le(fnv1a64_u32_le(h, v as u32), (v >> 32) as u32)
}

/// Everything a capture could silently omit, folded: RAM, every pending event, the queue's seq, time, counters.
fn fold_state(m: &Mach) -> u64 {
    let mut h = fnv1a64_of(&m.ram.bytes[..]);
    h = fnv1a64_u32_le(h, m.ctx.sched.pending());
    for e in m.ctx.sched.events() {
        h = fold_u64(h, e.deadline);
        h = fold_u64(h, e.seq);
        h = fnv1a64_u32_le(h, u32::from(e.cb.0));
        h = fnv1a64_u32_le(h, u32::from(e.ctx_id));
        h = fnv1a64_u32_le(h, e.arg);
    }
    h = fold_u64(h, m.ctx.sched.seq());
    h = fold_u64(h, m.ctx.now);
    h = fold_u64(h, m.ctx.steps);
    h = fold_u64(h, m.ram.n_reads);
    h = fold_u64(h, m.ram.n_writes);
    h = fold_u64(h, m.ctx.fx.counters().n_unknown_reads);
    fold_u64(h, m.ctx.fx.counters().n_unknown_writes)
}

/// One machine step, in a fixed order: instruction, time, due events, fold.
fn step_once(m: &mut Mach) {
    m.cpu.step(&mut m.ram);
    m.ctx.steps += 1;
    m.ctx.now += 1;
    let (ram, calls) = (&mut m.ram, &mut m.cb_calls);
    m.ctx.run_due(|ctx, e| {
        *calls += 1;
        let old = u32::from_be_bytes(ram.bytes[CB_WORD..CB_WORD + 4].try_into().unwrap());
        let v = old
            .wrapping_mul(33)
            .wrapping_add(ctx.now as u32)
            .wrapping_add(e.arg.wrapping_mul(0x9E37_79B9))
            .wrapping_add(u32::from(e.ctx_id));
        ram.bytes[CB_WORD..CB_WORD + 4].copy_from_slice(&v.to_be_bytes());
        ctx.sched
            .post(ctx.now, CB_PERIOD, CB_TICKLE, e.ctx_id, e.arg + 1)
            .unwrap();
    });
    m.fold = fold_regs(m.fold, &m.cpu);
}

/// A capture as the session takes one: measured, saved into the ring's buffer, pushed; a refusal is counted and returned.
fn take(rr: &mut Rewind, f: &mut Fix) -> Result<(), VisitError> {
    let (step, tick) = (f.m.ctx.steps, f.m.ctx.now);
    let asked = f.reg.measure(&mut f.m);
    match asked.and_then(|_| f.reg.save_packed(&mut f.m, rr.take_buffer())) {
        Ok(buf) => {
            rr.push(buf, step, tick);
            Ok(())
        }
        Err(e) => {
            rr.refused();
            Err(e)
        }
    }
}

/// Restores a capture into `m` (the ring's machine or one built the same way) with the registry's load, as a snapshot
/// file would.
fn restore<S: SectionSource + ?Sized>(rr: &Rewind, h: SlotRef, reg: &Registry, m: &mut S) -> Result<(), VisitError> {
    reg.load(m, &rr.slot(h).expect("a capture of this ring").buf.to_vec())
}

/// Whether `step` has reached the ring's next automatic capture, as the machine's step asks it.
fn due(rr: &Rewind, step: u64) -> bool {
    step >= rr.next_due()
}

#[test]
fn continuity_across_a_rebuild() {
    const K: u64 = 4000;
    const N: u64 = 1500;
    let mut a = build("A");
    start(&mut a);
    a.m.ram.bytes[RAM_SIZE - 1] = 0x5A; // a marked byte at the very top, outside the walk
    let mut rr = Rewind::new(K_ID, 8).unwrap();
    let (mut fold_at_n, mut state_at_n, mut cb_at_n) = (0, 0, 0);
    for _ in 0..K {
        step_once(&mut a.m);
        if a.m.ctx.steps == N {
            take(&mut rr, &mut a).unwrap();
            fold_at_n = a.m.fold;
            state_at_n = fold_state(&a.m);
            cb_at_n = a.m.cb_calls;
        }
    }
    let (fold_k, state_k) = (a.m.fold, fold_state(&a.m));
    assert_ne!(fold_at_n, fold_k, "the program must change the fold");
    assert_ne!(state_at_n, state_k, "the program must change guest state");
    assert!(a.m.cb_calls > 100, "the scheduler callback must have fired");

    // B: built from scratch and NOT started (no reset, no posted event); everything comes out of the ring
    let mut b = build("B");
    let e = rr.newest().expect("the ring must hold the capture at N");
    assert_eq!(rr.slot(e).unwrap().step, N);
    restore(&rr, e, &b.reg, &mut b.m).unwrap();
    assert_eq!(b.m.ctx.steps, N);
    b.m.fold = fold_at_n;
    assert_eq!(fold_state(&b.m), state_at_n);
    assert_eq!(b.m.ram.bytes[RAM_SIZE - 1], 0x5A);
    for _ in N..K {
        step_once(&mut b.m);
    }
    // THE ACCEPTANCE
    assert_eq!(b.m.fold, fold_k);
    assert_eq!(fold_state(&b.m), state_k);
    assert!(
        a.m.ram.bytes[..] == b.m.ram.bytes[..],
        "guest RAM must be byte-identical after a rewind"
    );
    assert_eq!(
        b.m.cb_calls,
        a.m.cb_calls - cb_at_n,
        "the scheduler resumed on the same tick"
    );
    assert!(b.m.cb_calls > 50);
    assert_eq!((rr.n_taken, rr.n_refused), (1, 0));
}

#[test]
fn rewind_to_before_a_panic() {
    const INTERVAL: u64 = 250;
    const PANIC_AT: u64 = 1337;
    const K: u64 = 2000;
    // deliberately TOO SHALLOW first: two slots at 250-step spacing cannot reach back to 1337
    let mut a = build("panic-A");
    start(&mut a);
    let mut rr = Rewind::new(K_ID, 2).unwrap();
    rr.set_interval(INTERVAL, 0);
    let (mut fold_at_panic, mut state_at_panic) = (0, 0);
    for _ in 0..K {
        step_once(&mut a.m);
        if due(&rr, a.m.ctx.steps) {
            take(&mut rr, &mut a).unwrap();
        }
        if a.m.ctx.steps == PANIC_AT {
            fold_at_panic = a.m.fold;
            state_at_panic = fold_state(&a.m);
        }
    }
    assert_eq!(rr.n_taken, K / INTERVAL);
    assert_eq!(rr.n_evicted, K / INTERVAL - 2);
    assert!(
        rr.slot(rr.oldest().unwrap()).unwrap().step > PANIC_AT,
        "an evicted step: the ring's oldest capture is after the panic, never a wrong one before it"
    );
    assert_eq!(rr.slot(rr.oldest().unwrap()).unwrap().step, 1750);
    assert!(
        rr.report(0)
            .starts_with("rewind    every 250 steps, 2/2 slot(s) holding steps 1750..2000 ("),
        "two slots are held, and only two: {}",
        rr.report(0)
    );

    // deep enough: the oldest capture, which a failure writes out, is before the panic and runs on to it
    let mut c = build("panic-C");
    start(&mut c);
    let mut rc = Rewind::new(K_ID, 16).unwrap();
    rc.set_interval(INTERVAL, 0);
    let mut fold_of = [0u64; 16];
    for _ in 0..K {
        step_once(&mut c.m);
        if due(&rc, c.m.ctx.steps) {
            take(&mut rc, &mut c).unwrap();
            fold_of[(c.m.ctx.steps / INTERVAL - 1) as usize] = c.m.fold;
        }
    }
    let mut d = build("panic-D");
    let e = rc.oldest().expect("a 16-slot ring holds every capture");
    let step = rc.slot(e).unwrap().step;
    assert_eq!(step, INTERVAL);
    restore(&rc, e, &d.reg, &mut d.m).unwrap();
    d.m.fold = fold_of[(step / INTERVAL - 1) as usize];
    while d.m.ctx.steps < PANIC_AT {
        step_once(&mut d.m); // 1087 steps, not 1337
    }
    assert_eq!(d.m.fold, fold_at_panic);
    assert_eq!(fold_state(&d.m), state_at_panic);
}

#[test]
fn a_written_slot_is_a_snapshot() {
    const K: u64 = 3000;
    const N: u64 = 1000;
    let mut a = build("file-A");
    start(&mut a);
    let mut rr = Rewind::new(K_ID, 4).unwrap();
    let mut fold_at_n = 0;
    for _ in 0..K {
        step_once(&mut a.m);
        if a.m.ctx.steps == N {
            take(&mut rr, &mut a).unwrap();
            fold_at_n = a.m.fold;
        }
    }
    let o = rr.oldest().unwrap();
    assert!(!rr.slot(o).unwrap().written);
    // the host's own copy of a capture is the same file, and counts for no one's snapshot
    let number = rr.slot(o).unwrap().capture;
    let own = rr.file(number).unwrap();
    assert_eq!(rr.file(number + 1), None);
    assert!(!rr.slot(o).unwrap().written);
    assert_eq!(rr.n_written, 0);
    let file = rr.write(o).unwrap();
    assert!(rr.slot(o).unwrap().written);
    assert_eq!(rr.n_written, 1);
    assert_eq!(own, file);

    // the header is the ring's machine, at the slot's step
    let got = d4sn::read_header(&file, "rw.snap").unwrap();
    assert_eq!(got.steps, N);
    assert_eq!(got.id, K_ID);
    assert_eq!(got.payload_len, rr.slot(o).unwrap().buf.len() as u64);

    // another machine's identity is refused before a model is touched ...
    let other = SnapId {
        firmware: K_ID.firmware ^ 1,
        ..K_ID
    };
    let e = d4sn::open(&file, &other, "rw.snap").unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);

    // ... and the ring's own restores a rebuilt one, which runs on alike
    let mut e = build("file-E");
    let (_, payload) = d4sn::open(&file, &K_ID, "rw.snap").unwrap();
    e.reg.load(&mut e.m, payload).unwrap();
    assert_eq!(e.m.ctx.steps, N);
    e.m.fold = fold_at_n;
    for _ in N..K {
        step_once(&mut e.m);
    }
    assert_eq!(e.m.fold, a.m.fold);
    assert_eq!(fold_state(&e.m), fold_state(&a.m));
}

/// A capture in a used buffer is the bytes of a fresh one, over one whose memory was full and over one whose was empty, and
/// takes no more room than a fresh one.
#[test]
fn a_used_buffer_holds_what_a_fresh_one_does() {
    let mut a = build("used");
    start(&mut a);
    step_once(&mut a.m);
    let empty = *a.m.ram.bytes;
    let mut full = empty;
    for (i, b) in full.iter_mut().enumerate() {
        *b = (i * 7 + i / 251) as u8;
    }
    for (before, now) in [(&full, &empty), (&empty, &full), (&full, &full)] {
        let mut rr = Rewind::new(K_ID, 2).unwrap();
        *a.m.ram.bytes = *before;
        for _ in 0..2 {
            take(&mut rr, &mut a).unwrap();
        }
        *a.m.ram.bytes = *now;
        let fresh = a.reg.save_packed(&mut a.m, Packed::default()).unwrap();
        take(&mut rr, &mut a).unwrap();
        let held = &rr.slot(rr.newest().unwrap()).unwrap().buf;
        assert!(*held == fresh && held.to_vec() == a.reg.save(&mut a.m).unwrap());
        assert_eq!(held.held() / RAM_SIZE, fresh.held() / RAM_SIZE);
    }
}

/// A capture takes the memory its machine has written, not the memory it has.
#[test]
fn an_empty_page_takes_no_room() {
    let mut a = build("empty");
    start(&mut a);
    let len = a.reg.measure(&mut a.m).unwrap();
    let mut held = |fill: usize| {
        a.m.ram.bytes.fill(0xFF);
        for (i, b) in a.m.ram.bytes[..fill].iter_mut().enumerate() {
            *b = (i * 7 + i / 251) as u8;
        }
        let p = a.reg.save_packed(&mut a.m, Packed::default()).unwrap();
        assert_eq!((p.len(), p.to_vec() == a.reg.save(&mut a.m).unwrap()), (len, true));
        p.kept()
    };
    let (empty, half, full) = (held(0), held(RAM_SIZE / 2), held(RAM_SIZE));
    assert!(empty <= 0x2000, "{empty}");
    assert!((half - empty).abs_diff(RAM_SIZE / 2) <= 0x1000, "{half}");
    assert!((full - empty).abs_diff(RAM_SIZE) <= 0x1000, "{full}");
}

/// Over many captures the ring makes a buffer a slot and no more: each save stays in the one it was given, which is new
/// while the ring fills and the oldest capture's from then on.
#[test]
fn a_ring_makes_a_buffer_for_each_slot_and_keeps_it() {
    const SLOTS: u32 = 4;
    let mut a = build("buffers");
    start(&mut a);
    let mut rr = Rewind::new(K_ID, SLOTS).unwrap();
    let mut made = 0;
    for k in 0..10 * SLOTS {
        step_once(&mut a.m);
        let oldest = rr.oldest().map(|h| rr.slot(h).unwrap().buf.held());
        let (step, tick) = (a.m.ctx.steps, a.m.ctx.now);
        let len = a.reg.measure(&mut a.m).unwrap();
        let given = rr.take_buffer();
        let room = given.held();
        assert!(given.is_empty());
        if room == 0 {
            made += 1;
        } else {
            assert_eq!(Some(room), oldest, "capture {k}: the oldest one's room");
        }
        let buf = a.reg.save_packed(&mut a.m, given).unwrap();
        assert_eq!((buf.len(), room == 0 || buf.held() == room), (len, true), "capture {k}");
        rr.push(buf, step, tick);
    }
    assert_eq!(made, SLOTS);
    assert_eq!(
        (rr.n_taken, rr.n_evicted),
        (u64::from(10 * SLOTS), u64::from(9 * SLOTS))
    );
}

/// A ring that may hold less than its slots would has fewer, further apart, and reaches as far back; one that fits is
/// left as it was made, and so is one with more than its first capture.
#[test]
fn a_ring_is_made_to_fit_by_its_first_capture() {
    const EVERY: u64 = 100;
    let started = || {
        let mut a = build("fit");
        start(&mut a);
        a
    };
    let mut a = started();
    let len = a.reg.measure(&mut a.m).unwrap() as u64;
    // slots asked for, bytes allowed, then the slots and the interval it has
    for (asked, bytes, slots, every) in [
        (4, 4 * len, 4, EVERY),
        (4, 4 * len - 1, 2, 2 * EVERY),
        (8, 2 * len, 2, 4 * EVERY),
        (3, 2 * len, 2, 2 * EVERY),
        (4, 0, 2, 2 * EVERY),
        (2, 0, 2, EVERY),
        (1, 0, 1, EVERY),
    ] {
        let mut a = started();
        let mut rr = Rewind::new(K_ID, asked).unwrap();
        rr.set_interval(EVERY, a.m.ctx.steps);
        take(&mut rr, &mut a).unwrap();
        let first = rr.slot(rr.newest().unwrap()).unwrap().step;
        rr.fit(bytes);
        assert_eq!(
            (rr.nslots(), rr.next_due()),
            (slots, first + every),
            "{asked} slots in {bytes} bytes"
        );
        for _ in 0..asked {
            step_once(&mut a.m);
            take(&mut rr, &mut a).unwrap();
        }
        // full, by its own number of slots: with more than one capture it stays as it is
        rr.fit(0);
        assert_eq!(rr.nslots(), slots);
        let line = rr.report(0);
        assert!(
            line.contains(&format!(" every {every} steps, {slots}/{slots} slot(s)")),
            "{line}"
        );
    }
}

/// What the ring holds: the steps of its captures from the oldest to the newest, each restored to the state it was taken
/// in.
fn holds(rr: &Rewind, states: &[(u64, u64)]) {
    let ends = [rr.oldest(), rr.newest()].map(|h| h.expect("a capture"));
    for (h, (step, state)) in ends.into_iter().zip([states[0], states[states.len() - 1]]) {
        assert_eq!(rr.slot(h).unwrap().step, step);
        let mut b = build("held");
        restore(rr, h, &b.reg, &mut b.m).unwrap();
        assert_eq!(fold_state(&b.m), state);
    }
    let line = rr.report(0);
    assert!(
        line.contains(&format!(
            " {}/{} slot(s) holding steps {}..{} (",
            states.len(),
            rr.nslots(),
            states[0].0,
            states[states.len() - 1].0
        )),
        "{line}"
    );
}

/// A machine that refuses to be saved is asked before the ring gives up a buffer: it keeps every capture. A save that
/// fails half way costs a full ring its oldest and nothing else: from the moment the buffer is taken it offers the others,
/// whole, and a later capture fills the slot.
#[test]
fn a_failed_save_costs_the_oldest_capture_at_most() {
    let mut a = build("half");
    start(&mut a);
    let mut rr = Rewind::new(K_ID, 3).unwrap();
    let mut states = Vec::new();
    for _ in 0..3 {
        step_once(&mut a.m);
        take(&mut rr, &mut a).unwrap();
        states.push((a.m.ctx.steps, fold_state(&a.m)));
    }
    let cb = a.m.ctx.fx.enter_callback(false);
    take(&mut rr, &mut a).unwrap_err();
    let _ = a.m.ctx.fx.leave_callback(cb);
    holds(&rr, &states);

    // a fourth section, which the machine does not have, after its memory: refused when asked, and half way
    let mut late = registry(4);
    late.register("late", 1).unwrap();
    for e in [late.measure(&mut a.m).unwrap_err(), {
        let given = rr.take_buffer();
        holds(&rr, &states[1..]);
        late.save_packed(&mut a.m, given).unwrap_err()
    }] {
        assert_eq!(
            (e.code, e.why.as_str()),
            (ResultCode::ErrInval, "saving late: no such section")
        );
    }
    rr.refused();
    holds(&rr, &states[1..]);
    assert_eq!((rr.n_taken, rr.n_evicted, rr.n_refused), (3, 1, 2));

    step_once(&mut a.m);
    take(&mut rr, &mut a).unwrap();
    states.push((a.m.ctx.steps, fold_state(&a.m)));
    holds(&rr, &states[1..]);
}

/// A ring of one offers its capture until the next one is whole: a save that fails half way costs it none.
#[test]
fn a_ring_of_one_keeps_its_capture_until_the_next_is_whole() {
    let mut a = build("one");
    start(&mut a);
    let mut rr = Rewind::new(K_ID, 1).unwrap();
    for _ in 0..3 {
        step_once(&mut a.m);
        take(&mut rr, &mut a).unwrap();
        let state = [(a.m.ctx.steps, fold_state(&a.m))];
        drop(rr.take_buffer());
        holds(&rr, &state);
    }
    assert_eq!((rr.n_taken, rr.n_evicted), (3, 2));
}

/// Machine P binds id 5 to one handler, machine Q to another: a capture from P restored into Q fires Q's, as the id
/// resolves through the live table. A machine that registers nothing under the id refuses.
#[test]
fn callbacks_survive_a_rebuild() {
    let mut p = Ctx::new("P");
    let mut q = Ctx::new("Q");
    let mut z = Ctx::new("Z");
    p.sched.register(CallbackId(5), "alpha").unwrap();
    q.sched.register(CallbackId(5), "beta").unwrap();
    let mut reg = Registry::new();
    reg.register("ctx", CTX_STATE_VERSION).unwrap();
    p.now = 100;
    p.steps = 42;
    p.sched.post(p.now, 10, CallbackId(5), 0x1234, 0x77).unwrap();

    let mut rr = Rewind::new(K_ID, 2).unwrap();
    let (step, tick) = (p.steps, p.now);
    let buf = reg.save_packed(&mut [&mut p as &mut dyn Visit][..], Packed::default());
    rr.push(buf.unwrap(), step, tick);
    let n = rr.newest().unwrap();
    assert_eq!((rr.slot(n).unwrap().step, rr.slot(n).unwrap().tick), (42, 100));
    restore(&rr, n, &reg, &mut [&mut q as &mut dyn Visit][..]).unwrap();
    let ev = q.sched.events()[0];
    assert_eq!(
        (ev.cb, ev.ctx_id, ev.arg, ev.deadline, q.now),
        (CallbackId(5), 0x1234, 0x77, 110, 100)
    );
    assert_eq!(
        q.sched.handler(CallbackId(5)),
        Some("beta"),
        "restore must not overwrite the live table"
    );
    assert_eq!(p.sched.handler(CallbackId(5)), Some("alpha"));
    q.now = 110;
    let mut fired = Vec::new();
    q.run_due(|c, e| fired.push((c.sched.handler(e.cb), e.arg)));
    assert_eq!(fired, [(Some("beta"), 0x77)], "the id resolves through the LIVE table");

    // Z registers nothing under 5: the capture names a callback it lacks
    let e = restore(&rr, n, &reg, &mut [&mut z as &mut dyn Visit][..]).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("callback id 5"), "the refusal names the id: {}", e.why);
}

#[test]
fn refusals() {
    let mut a = build("refuse");
    start(&mut a);
    for _ in 0..100 {
        step_once(&mut a.m);
    }
    // --- the ring's own arguments
    assert_eq!(Rewind::new(K_ID, 0).unwrap_err().code, ResultCode::ErrInval);
    assert_eq!(Rewind::new(K_ID, MAX_SLOTS + 1).unwrap_err().code, ResultCode::ErrInval);
    let mut rr = Rewind::new(K_ID, 2).unwrap();
    assert!(rr.oldest().is_none() && rr.newest().is_none(), "empty");
    assert!(!due(&rr, 1000), "manual until an interval is set");

    // --- not at an instruction boundary: the context's visit refuses
    let cb = a.m.ctx.fx.enter_callback(false);
    let e = take(&mut rr, &mut a).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrState);
    assert!(e.why.contains("instruction boundary"), "{}", e.why);
    // deferred work queued
    a.m.ctx.fx.defer(Deferred::Raise(NetId(0x2A))).unwrap();
    let _ = a.m.ctx.fx.leave_callback(cb);
    assert_eq!(take(&mut rr, &mut a).unwrap_err().code, ResultCode::ErrState);
    a.m.ctx.drain(&mut NullSink);
    // an abort pending
    a.m.ctx.fx.abort(ngfxe_emu_core::Abort {
        addr: 0x0600_0042,
        pc: 0x0109_0000,
        size: 2,
        ..Default::default()
    });
    let e = take(&mut rr, &mut a).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrState);
    assert!(e.why.contains("abort"), "{}", e.why);
    let _ = a.m.ctx.fx.take_abort();
    assert_eq!(rr.n_refused, 3);
    assert!(
        rr.report(0)
            .starts_with("rewind    every 0 steps, 0/2 slot(s) (0.0 MB, peak 0.0 MB);"),
        "nothing changed: {}",
        rr.report(0)
    );

    take(&mut rr, &mut a).unwrap();
    let e = rr.newest().unwrap();

    // --- a handle from another ring
    let mut other = Rewind::new(K_ID, 1).unwrap();
    take(&mut other, &mut a).unwrap();
    let foreign = other.newest().unwrap();
    assert!(rr.slot(foreign).is_none(), "a slot of another ring");
    assert_eq!(rr.write(foreign).unwrap_err().code, ResultCode::ErrInval);

    // --- a machine without the CPU: the capture has a section it has no model for
    let mut b = build("refuse-B");
    let mut nocpu = Registry::new();
    nocpu.register("ctx", CTX_STATE_VERSION).unwrap();
    nocpu.register("space", 1).unwrap();
    assert_eq!(
        restore(&rr, e, &nocpu, &mut b.m).unwrap_err().code,
        ResultCode::ErrMismatch
    );
    // another version of a model
    assert_eq!(
        restore(&rr, e, &registry(5), &mut b.m).unwrap_err().code,
        ResultCode::ErrMismatch
    );
    // a machine laid out differently is another machine: the build fact refuses
    let mut c = Fix {
        m: machine("refuse-C", 2),
        reg: registry(4),
    };
    let refused = restore(&rr, e, &c.reg, &mut c.m).unwrap_err();
    assert_eq!(refused.code, ResultCode::ErrMismatch);
    assert!(
        refused.why.contains("regions"),
        "the geometry refusal says so: {}",
        refused.why
    );

    // the good path, for contrast
    let mut g = build("refuse-G");
    restore(&rr, e, &g.reg, &mut g.m).unwrap();
    assert_eq!(g.m.ctx.steps, 100);
}

#[test]
fn ring_eviction_and_search() {
    let mut f = build("ring");
    start(&mut f);
    let mut rr = Rewind::new(K_ID, 4).unwrap();
    for s in (100..=700).step_by(100) {
        f.m.ram.bytes[0x8000] = (s / 100) as u8; // a distinct byte per capture: a restore proves which came back
        f.m.ctx.steps = s;
        f.m.ctx.now = s * 2;
        take(&mut rr, &mut f).unwrap();
    }
    assert_eq!((rr.n_taken, rr.n_evicted), (7, 3));
    let step = |r: Option<SlotRef>| r.map(|r| rr.slot(r).unwrap().step);
    assert_eq!(step(rr.newest()), Some(700));
    assert_eq!(step(rr.oldest()), Some(400), "steps 100..300 were evicted");
    let one = rr.slot(rr.newest().unwrap()).unwrap().buf.len() as u64;
    assert!(one > RAM_SIZE as u64);
    assert!(
        rr.report(0)
            .starts_with("rewind    every 0 steps, 4/4 slot(s) holding steps 400..700 ("),
        "{}",
        rr.report(0)
    );

    // restore the 400 capture into the ring's own machine
    f.m.ram.bytes[0x8000] = 0xEE;
    let e = rr.oldest().unwrap();
    restore(&rr, e, &f.reg, &mut f.m).unwrap();
    assert_eq!((f.m.ram.bytes[0x8000], f.m.ctx.steps, f.m.ctx.now), (4, 400, 800));

    // the interval gate, on its own
    rr.set_interval(100, 700);
    assert!(!due(&rr, 799));
    assert!(due(&rr, 800));
    f.m.ctx.steps = 800;
    take(&mut rr, &mut f).unwrap();
    assert!(!due(&rr, 850));
    assert!(due(&rr, 900));
    rr.set_interval(0, 900);
    assert!(!due(&rr, 1_000_000), "interval 0 is manual-only");
    let report = rr.report(0);
    assert!(
        report.starts_with("rewind    every 0 steps, 4/4 slot(s) holding steps 500..800 ("),
        "{report}"
    );
    assert!(report.contains(", restored 0, refused 0, written 0"), "{report}");
}

/// The counters no register fold sees round-trip: one left ahead of the guest by a rewind would skew the next
/// discovery report.
#[test]
fn quiet_state_round_trips() {
    let mut f = build("quiet");
    start(&mut f);
    {
        let c = f.m.ctx.fx.counters_mut();
        c.n_unknown_reads = 11;
        c.n_unknown_writes = 12;
        c.n_ro_writes = 13;
        c.n_wo_reads = 14;
        c.n_reserved_access = 15;
    }
    f.m.ram.n_reads = 1000;
    f.m.ram.n_writes = 2000;
    f.m.ctx.now = 777;
    f.m.ctx.steps = 888;
    let mut rr = Rewind::new(K_ID, 2).unwrap();
    take(&mut rr, &mut f).unwrap();
    {
        let c = f.m.ctx.fx.counters_mut();
        c.n_unknown_reads = 999;
        c.n_unknown_writes = 999;
        c.n_ro_writes = 999;
        c.n_wo_reads = 999;
        c.n_reserved_access = 999;
    }
    f.m.ram.n_reads = 999;
    f.m.ram.n_writes = 999;
    f.m.ctx.now = 0;
    f.m.ctx.steps = 0;
    let n = rr.newest().unwrap();
    restore(&rr, n, &f.reg, &mut f.m).unwrap();
    let c = *f.m.ctx.fx.counters();
    assert_eq!(
        (
            c.n_unknown_reads,
            c.n_unknown_writes,
            c.n_ro_writes,
            c.n_wo_reads,
            c.n_reserved_access
        ),
        (11, 12, 13, 14, 15)
    );
    assert_eq!(
        (f.m.ram.n_reads, f.m.ram.n_writes, f.m.ctx.now, f.m.ctx.steps),
        (1000, 2000, 777, 888)
    );
}
