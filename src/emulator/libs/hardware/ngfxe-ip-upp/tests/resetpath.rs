// SPDX-License-Identifier: MPL-2.0

//! The reset path's device tests, with the recorded values: the pure decode, the reason tagging and the stale-latch
//! trap, the STI register itself, the model's side of the bounded poll (bit 8 set: one read; bit 8 clear: 1024 reads,
//! then the store latches the request), the round trip of a request latched and not taken, and TIKU's STI and latch,
//! each a block with its own section.
//!
//! The poll run on an ARM core is the node's test (`ngfxe-node-upp`'s `tests/resetpath.rs`). The reason names are the
//! panic harness's, not this model's. The control is the CTSI's reset-path port left unrouted: the CTSIARR store then
//! reaches no reset path.

mod support;

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::{Device, Slot};
use ngfxe_emu_core::{FaultPolicy, ResetKind, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::ctsi::{self, Ctsi};
use ngfxe_ip_upp::reset_latch::{self, ResetEvent, ResetLatch};
use ngfxe_ip_upp::resetpath::{self, ResetPath};
use ngfxe_ip_upp::sti::{self, tiku};
use support::bench;

/// The panic harness's reason bytes for a software reset and a failed assertion.
const FTD_SW_RESET: u32 = 0x04;
const FTD_ASSERTION_FAILED: u32 = 0x0D;
/// The bound the firmware seeds its down-counter with \[C\].
const POLL_BOUND: u64 = 0x400;

// --- the pure decode -------------------------------------------------------------------------------------------------

#[test]
fn test_decode_and_reason_mapping() {
    assert!(reset_latch::is_code(4));
    assert!(reset_latch::is_code(8));
    for v in [0, 1, 2, 0x0C, 0x0200, 0x0204] {
        assert!(!reset_latch::is_code(v), "{v:#x}");
    }
    assert_eq!(reset_latch::code_for_reason(0x0C), reset_latch::CODE_ALT);
    assert_eq!(reset_latch::code_for_reason(0x04), reset_latch::CODE_COMMON);
    assert_eq!(reset_latch::code_for_reason(0x0D), reset_latch::CODE_COMMON);
    assert_eq!(reset_latch::code_for_reason(0x18), reset_latch::CODE_COMMON);
    assert_eq!(reset_latch::code_for_reason(0x1234_560C), reset_latch::CODE_ALT);
    assert_eq!(reset_latch::code_for_reason(0x0000_0C00), reset_latch::CODE_COMMON);
}

// --- reason tagging, and the stale-latch trap ------------------------------------------------------------------------

#[test]
fn test_reason_tagging() {
    let mut rp = ResetLatch::new();
    let pc = 0x0134_CF9A;
    rp.arr_write(pc, 4);
    let ev = rp.take().unwrap();
    assert_eq!(ev.code, reset_latch::CODE_COMMON);
    assert!(!ev.reason_known);
    assert_eq!(ev.pc, 0x0134_CF9A);
    assert_eq!(rp.n_reset_without_reason, 1);
    assert_eq!(rp.n_reason_mismatch, 0);

    rp.note_reason(FTD_ASSERTION_FAILED);
    rp.arr_write(pc, 4);
    let ev = rp.take().unwrap();
    assert!(ev.reason_known);
    assert_eq!(ev.reason, 0x0D);
    assert_eq!(rp.n_reason_mismatch, 0);
    assert_eq!(ev.seq, 2);

    rp.note_reason(reset_latch::REASON_ALT);
    rp.arr_write(pc, 8);
    let ev = rp.take().unwrap();
    assert_eq!(ev.code, reset_latch::CODE_ALT);
    assert_eq!(ev.reason, reset_latch::REASON_ALT);
    assert_eq!(rp.n_reason_mismatch, 0);

    rp.note_reason(FTD_SW_RESET); // 0x04 -> code 4
    rp.arr_write(pc, 8);
    let ev = rp.take().unwrap();
    assert_eq!(rp.n_reason_mismatch, 1);
    assert_eq!(
        ev.code,
        reset_latch::CODE_ALT,
        "ev.code must come from the bus, not from the reason"
    );

    rp.arr_write(pc, 4);
    let ev = rp.take().unwrap();
    assert!(
        !ev.reason_known,
        "an untagged reset must not inherit the previous reason"
    );
    assert_eq!(rp.n_reset_without_reason, 2);

    let before = rp.n_reset;
    rp.arr_write(pc, 0x0200);
    rp.arr_write(pc, 0x0000);
    assert_eq!(rp.n_reset, before);
    assert_eq!(rp.n_arr_other, 2);
    assert!(rp.take().is_none());
    assert_eq!(rp.n_taken, 5);
}

// --- the STI register itself -----------------------------------------------------------------------------------------

struct Sti {
    bench: Bench,
    rp: ResetPath,
}

impl Sti {
    fn new(bit8: bool) -> Sti {
        let mut rp = ResetPath::new();
        rp.sti.set_bit8(bit8);
        Sti {
            bench: bench("resetpath").masked(),
            rp,
        }
    }

    fn rd(&mut self, off: u32) -> u32 {
        self.bench.rd16(&mut self.rp.sti, off)
    }

    fn wr(&mut self, off: u32, v: u32) {
        self.bench.wr16(&mut self.rp.sti, off, v);
    }
}

#[test]
fn test_sti_register() {
    // the shipped default, on an instance nobody set the polarity of
    let mut fresh = Sti {
        bench: bench("resetpath-fresh").masked(),
        rp: ResetPath::new(),
    };
    assert!(fresh.rp.sti.bit8, "the default is bit 8 SET");
    assert_eq!(fresh.rd(sti::STI_STATUS), u32::from(sti::STI_BIT8));

    let mut f = Sti::new(true);
    f.wr(sti::STI_STATUS, 0x0000);
    assert_eq!(f.rd(sti::STI_STATUS), u32::from(sti::STI_BIT8));
    f.rp.sti.set_bit8(false);
    f.wr(sti::STI_STATUS, 0xFFFF);
    let v = f.rd(sti::STI_STATUS);
    assert_eq!(v & u32::from(sti::STI_BIT8), 0);
    assert_eq!(
        v & !u32::from(sti::STI_BIT8),
        0xFFFF & !u32::from(sti::STI_BIT8),
        "every bit but 8 is storage"
    );
    f.wr(0x0008, 0xA5A5);
    assert_eq!(f.rd(0x0008), 0xA5A5);
    assert_eq!(f.rp.sti.n_sti_reads, 2);
    assert_eq!(f.rp.sti.n_sti_reads_other, 1);
    let polls = f.rp.sti.n_sti_reads;
    assert_eq!(f.rp.sti.peek(sti::STI_STATUS, Width::W16), Some(v));
    assert_eq!(f.rp.sti.n_sti_reads, polls, "peek must not move the poll counter");
    assert_eq!(f.rp.sti.peek(sti::STI_SIZE, Width::W16), Some(0));
    assert_eq!(f.rp.sti.peek(0x1000, Width::W16), Some(0));

    f.rp.sti.set_bit8(true);
    f.rp.latch.arr_write(0, u32::from(reset_latch::CODE_COMMON));
    // the UPP's reset of the path: the window's device reset, the latch's untaken request void
    f.rp.sti.reset(ResetKind::PowerOn, &mut f.bench.cx);
    f.rp.latch.reset_state();
    assert!(f.rp.sti.bit8, "reset() must keep the configured polarity");
    assert_eq!(f.rp.sti.n_sti_reads, 0);
    assert_eq!(f.rd(0x0008), 0);
    assert_eq!(f.rp.latch.n_reset, 1);
    assert_eq!(f.rp.latch.last.code, reset_latch::CODE_COMMON);
    assert!(!f.rp.latch.pending, "a request nobody took does not outlive a reset");
    assert_eq!(f.bench.cx.fx.counters().n_unknown_writes, 0);
}

// --- the poll, the model's side --------------------------------------------------------------------------------------

/// The UPP's two blocks the tail of `hw_reset_generate` touches: STI and the CTSI, the CTSI's reset-path port routed
/// to the reset latch as the node routes it (or left unrouted, the control).
struct Tail {
    bench: Bench,
    rp: ResetPath,
    ctsi: Ctsi,
    routed: bool,
}

/// What one run of the poll and the store did, seen from the bus.
#[derive(Debug, Default)]
struct PollRun {
    loop_heads: u64,
    took: Option<ResetEvent>,
}

impl Tail {
    fn new(bit8: bool, routed: bool) -> Tail {
        let mut rp = ResetPath::new();
        rp.sti.set_bit8(bit8);
        Tail {
            bench: bench("resetpath").masked(),
            rp,
            ctsi: Ctsi::new(),
            routed,
        }
    }

    fn sti_read(&mut self, pc: u32) -> u32 {
        self.bench.pc = pc;
        self.bench.rd16(&mut self.rp.sti, sti::STI_STATUS)
    }

    fn arr_store(&mut self, pc: u32, code: u16) {
        let (ctsi, rp, routed) = (&mut self.ctsi, &mut self.rp.latch, self.routed);
        self.bench.pc = pc;
        self.bench.wr_with(ctsi::ARR, 2, u32::from(code), |a, v, fx| {
            if routed {
                // the CTSI's reset-path port is the reset latch itself, as the node binds it
                let mut ports = ctsi::Ports {
                    ack: (),
                    sim_clock: (),
                    regevent: (),
                    resetpath: rp,
                };
                ctsi.write_with(a, v, fx, &mut ports);
            } else {
                ctsi.write_with(a, v, fx, &mut ());
            }
        });
    }

    /// The loop at `0x0134CF78..0x0134CF88` as the bus sees it: the counter's copy tested before the poll, bit 8 read
    /// into N, then the store; the consumer at the boundary after it.
    fn run(&mut self, code: u16) -> PollRun {
        let mut r = PollRun::default();
        let mut r3 = POLL_BOUND;
        loop {
            r.loop_heads += 1;
            let r1 = r3;
            r3 = r3.wrapping_sub(1);
            if r1 == 0 {
                break; // beq -> the store, without polling
            }
            if self.sti_read(0x0000_1024) & u32::from(sti::STI_BIT8) != 0 {
                break; // bpl falls through
            }
        }
        self.arr_store(0x0000_102C, code);
        r.took = self.rp.latch.take();
        r
    }
}

#[test]
fn test_bit8_set_exits_immediately() {
    let mut f = Tail::new(true, true);
    f.rp.latch.note_reason(FTD_SW_RESET);
    let st = f.run(reset_latch::CODE_COMMON);
    let ev = st.took.expect("the store must reach the reset latch");
    assert_eq!(st.loop_heads, 1);
    assert_eq!(f.rp.sti.n_sti_reads, 1);
    assert_eq!(ev.code, reset_latch::CODE_COMMON);
    assert_eq!(ev.reason, FTD_SW_RESET);
    assert!(ev.reason_known);
    assert_eq!(f.rp.latch.n_reason_mismatch, 0);
    assert_eq!(f.ctsi.n_arr_writes, 1);
    assert_eq!(ev.pc, 0x0000_102C, "the pc the store carried");
}

#[test]
fn test_bit8_clear_is_bounded_at_1025() {
    let mut f = Tail::new(false, true);
    f.rp.latch.note_reason(reset_latch::REASON_ALT);
    let st = f.run(reset_latch::CODE_ALT);
    let ev = st.took.expect("a bit-8-clear model must still reach the store");
    assert_eq!(st.loop_heads, POLL_BOUND + 1); // 1025
    assert_eq!(f.rp.sti.n_sti_reads, POLL_BOUND); // 1024
    assert_eq!(st.loop_heads, f.rp.sti.n_sti_reads + 1, "heads = polls + 1");
    assert_eq!(ev.code, reset_latch::CODE_ALT);
    assert_eq!(ev.reason, reset_latch::REASON_ALT);
    assert_eq!(f.rp.latch.n_reason_mismatch, 0);
}

#[test]
fn test_self_branch_control() {
    // the control: the store lands on the CTSI, whose hook nobody routes -- nothing can latch a reset
    let mut ctl = Tail::new(true, false);
    let cs = ctl.run(reset_latch::CODE_COMMON);
    assert!(cs.took.is_none(), "no route, so nothing can latch a reset");
    assert_eq!(ctl.rp.latch.n_reset, 0);
    assert_eq!(ctl.ctsi.n_arr_writes, 1, "the CTSI took the store");
    assert_eq!(ctl.bench.cx.fx.counters().n_unknown_writes, 0);
    // the model: routed, with a consumer at the boundary -- taken once
    let mut f = Tail::new(true, true);
    let st = f.run(reset_latch::CODE_COMMON);
    assert!(st.took.is_some());
    assert_eq!(f.rp.latch.n_reset, 1);
    assert_eq!(f.rp.latch.n_taken, 1);
}

// --- the state -------------------------------------------------------------------------------------------------------

#[test]
fn test_state_roundtrip() {
    let mut a = ResetPath::new();
    let mut b = ResetPath::new();
    a.latch.note_reason(0x0D);
    a.latch.arr_write(0x0134_CF90, 8);
    let bytes = save(resetpath::SECTION.name, &mut a).unwrap();
    load(resetpath::SECTION.name, &mut b, &bytes).unwrap();
    assert_eq!(save(resetpath::SECTION.name, &mut b).unwrap(), bytes);
    assert_eq!(a, b);
    let ea = a.latch.take().unwrap();
    let eb = b.latch.take().unwrap();
    assert_eq!(eb.code, ea.code);
    assert_eq!(eb.reason, ea.reason);
    assert_eq!(eb.reason_known, ea.reason_known);
    assert_eq!(eb.pc, 0x0134_CF90);
    assert_eq!(eb.seq, ea.seq);
    assert!(b.latch.take().is_none());
}

/// The section, byte for byte as recorded: 127 bytes, the fact at 22.
#[test]
fn the_section_is_the_recorded_one() {
    let mut a = ResetPath::new();
    let bytes = save(resetpath::SECTION.name, &mut a).unwrap();
    assert_eq!(bytes.len(), 22 + 8 + 1 + (2 + 4 + 1 + 4 + 8) + (4 + 1) + 9 * 8);
    assert_eq!(bytes[22..30], 1u64.to_le_bytes(), "bit 8 set, as a fact");
    let mut clear = ResetPath::new();
    clear.sti.set_bit8(false);
    let e = load(resetpath::SECTION.name, &mut clear, &bytes).unwrap_err();
    assert!(e.why.contains("what STI bit 8 reads"), "{}", e.why);
}

// --- TIKU: STI apart from the latch ----------------------------------------------------------------------------------

/// TIKU's STI as Nokia's register tool lists the "TikuEdge v1.1" device's STI rows: `(offset, name, read-only)`.
const TIKU_STI_ROWS: [(u32, &str, bool); 13] = [
    (0x00, "STICR0", false),
    (0x02, "STITER0", false),
    (0x04, "STITER1", false),
    (0x06, "STIDBWR", false),
    (0x08, "STIRBSR", false),
    (0x0A, "STIDOAR", false),
    (0x0C, "STIDODR", false),
    (0x0E, "STIURXDRR", true),
    (0x10, "STIUSRR", true),
    (0x12, "STITxSpace", true),
    (0x14, "STIIOTSR", false),
    (0x16, "STITestport", false),
    (0x18, "STIRxDLLR", true),
];

/// TIKU's STI, its own block on the device bracket.
struct TikuSti {
    bench: Bench,
    sti: tiku::TikuSti,
}

impl TikuSti {
    fn new() -> TikuSti {
        TikuSti {
            bench: bench("tiku-sti").masked(),
            sti: tiku::TikuSti::new(),
        }
    }

    fn rd(&mut self, off: u32) -> u32 {
        self.bench.rd16(&mut self.sti, off)
    }

    fn wr(&mut self, off: u32, v: u32) {
        self.bench.wr16(&mut self.sti, off, v);
    }
}

/// TIKU's table is the tool's 13 rows (the read-only ones without a writer), its window `0x1A`; the UPP's keeps its 11
/// and its size.
#[test]
fn tiku_sti_table_is_the_tools() {
    for &(off, name, ro) in &TIKU_STI_ROWS {
        let Some(Slot::Reg(s)) = tiku::STI_REGS.slot(off) else {
            panic!("+0x{off:02X} {name} is not in TIKU's table")
        };
        assert_eq!(
            (s.name, s.read.is_some(), s.write.is_none()),
            (name, true, ro),
            "+0x{off:02X}"
        );
    }
    assert_eq!(tiku::STI_REGS.slots.len(), 13);
    assert_eq!((sti::STI_SIZE, tiku::STI_SIZE), (0x16, 0x1A));
    assert_eq!(sti::STI_REGS.slots.len(), 11);
}

/// Every row answers on TIKU's STI under the abort policy, the four read-only ones refusing a write (counted); bit 8
/// driven as the UPP's; the stores keep what is written; the peeks are the reads; the 6230's early accesses (`STITER0`,
/// `STITER1`, `STIRBSR` written, `STIURXDRR` and `STIUSRR` read) answer.
#[test]
fn tiku_sti_every_row_answers() {
    let mut f = TikuSti::new();
    f.bench.cx.fx.set_fault_policy(FaultPolicy::Abort);
    for &(off, name, ro) in &TIKU_STI_ROWS {
        if !ro {
            f.wr(off, 0x1200 | off);
        }
        let v = f.rd(off);
        let want = match (off, ro) {
            (0, _) => 0x1200 | u32::from(sti::STI_BIT8),
            (_, true) => 0,
            _ => 0x1200 | off,
        };
        assert_eq!(v, want, "+0x{off:02X} {name}");
        assert_eq!(f.sti.peek(off, Width::W16), Some(v), "+0x{off:02X}'s peek");
        assert!(f.bench.cx.fx.take_abort().is_none(), "+0x{off:02X} {name}");
    }
    let c = *f.bench.cx.fx.counters();
    assert_eq!(
        (c.n_unknown_reads, c.n_unknown_writes, c.n_ro_writes, c.n_wo_reads),
        (0, 0, 0, 0)
    );
    for &(off, _, _) in TIKU_STI_ROWS.iter().filter(|r| r.2) {
        f.wr(off, 0xFFFF);
    }
    assert_eq!(f.bench.cx.fx.counters().n_ro_writes, 4);
    assert_eq!(f.sti.n_sti_reads, 1);
    // the 6230's early accesses, on a fresh block
    let mut f = TikuSti::new();
    f.bench.cx.fx.set_fault_policy(FaultPolicy::Abort);
    f.wr(0x02, 0x4300);
    f.wr(0x04, 0x020D);
    f.wr(0x08, 0x0000);
    assert_eq!((f.rd(0x0E), f.rd(0x10)), (0, 0));
    assert_eq!((f.rd(0x02), f.rd(0x04)), (0x4300, 0x020D));
    let c = *f.bench.cx.fx.counters();
    assert_eq!((c.n_unknown_reads, c.n_unknown_writes, c.n_ro_writes), (0, 0, 0));
    assert!(f.bench.cx.fx.take_abort().is_none());
    // past the window: unknown
    f.rd(0x1A);
    assert_eq!(f.bench.cx.fx.counters().n_unknown_reads, 1);
    f.sti.reset(ResetKind::PowerOn, &mut f.bench.cx);
    assert_eq!(f.rd(0x02), 0);
}

/// TIKU's STI has its own section (`sti`, 58 bytes: the 13 stores, bit 8 as a fact, three counters), and so has TIKU's
/// latch (`resetlatch`, 73 bytes). Both round-trip, and the latch alone decodes, tags and hands its request over as the
/// UPP's does, also through the CTSI's port.
#[test]
fn tiku_sti_and_latch_are_sections_of_their_own() {
    let mut f = TikuSti::new();
    f.wr(0x16, 0x5A5A);
    f.rd(0x00);
    let bytes = save(tiku::SECTION.name, &mut f.sti).unwrap();
    assert_eq!(bytes.len(), 13 * 2 + 8 + 3 * 8);
    let mut back = tiku::TikuSti::new();
    load(tiku::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, f.sti);
    assert_eq!(back.store[0x16 >> 1], 0x5A5A);

    let mut l = ResetLatch::new();
    l.note_reason(FTD_ASSERTION_FAILED);
    ctsi::ResetPathPort::arr_write(&mut l, 0x0010_2030, 4);
    let bytes = save(reset_latch::SECTION.name, &mut l).unwrap();
    assert_eq!(bytes.len(), 1 + (2 + 4 + 1 + 4 + 8) + (4 + 1) + 6 * 8);
    let mut back = ResetLatch::new();
    load(reset_latch::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, l);
    let e = back.take().unwrap();
    assert_eq!(
        (e.code, e.reason, e.reason_known, e.pc, e.seq),
        (4, FTD_ASSERTION_FAILED, true, 0x0010_2030, 1)
    );
    assert!(back.take().is_none());
    assert_eq!((back.n_reset, back.n_taken, back.n_reason_mismatch), (1, 1, 0));
}
