// SPDX-License-Identifier: MPL-2.0

//! The CBUS master against the firmware's recorded values, driven as `hw_cbus_write`, `hw_cbus_read` and `hw_cbus_wait`
//! drive it (the wait reads first and delays only on a retry).
//!
//! The tick domain is the test's: 13 MHz, so one CBUS bit and the driver's delay(1) are 13 ticks each. The slave is a
//! small fake, not the UEM.

mod support;

use ngfxe_device_bench::{Bench, round_trip, round_trip_bytes};
use ngfxe_emu_bus::{Device, Slot};
use ngfxe_emu_core::{Ctx, EffectSink, ResetKind, Width};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::uif::cbus::{self, Cbus, CbusConfig, CbusError, CbusForm, CbusTarget, CbusTransfer};
use support::bench;

// --- the firmware's values the test holds the master to -------------------------------------------------------------

/// `MAX_CBUS_DEVICES`: a 3-bit field (the firmware's `hw_cbus.c:302`) \[C\].
const MAX_DEVICES: usize = 8;
/// `MAX_CBUS_REGS`: a 5-bit field \[C\].
const MAX_REGS: u32 = 32;
/// `MAX_CBUS_BITS` \[C\].
const MAX_BITS: u32 = 32;
/// The UEM is CBUS device 1 \[C\].
const DEV_UEM: u8 = 1;
/// ST_UEM_CBUS_IF_TEST's register (body at `0x01448C2C`) \[C\].
const SELFTEST_REG: u8 = 0x16;
/// ... the value it writes and reads back ...
const SELFTEST_VALUE: u32 = 0xAAA0;
/// ... compared under this mask.
const SELFTEST_MASK: u32 = 0xFFF0;
/// The first CBUS transaction of every boot: `cbus[0x1F]`'s wire register (the hw_misc reset trace at
/// `0x0134C15C`) \[C\].
const FIRST_TXN_REG: u8 = 0x1F;
/// ... and its width.
const FIRST_TXN_BITS: u8 = 16;

const TEST_TICK_HZ: u64 = 13_000_000;
/// CBUSCLK on a GSM board, 1 MHz \[C\] (the RH-20 service manual's clock tree; the boards' clock graph holds it).
const CBUS_HZ: u32 = 1_000_000;
const BIT_TICKS: u64 = 13;
const POLL_TICKS: u64 = 13;

/// A fake slave that records what the master delivered.
#[derive(Default)]
struct FakeSlave {
    reg: [u16; MAX_REGS as usize],
    last_val: u32,
    last_origin_pc: u32,
    last_dev: u8,
    last_reg: u8,
    last_bits: u8,
    n_reads: u32,
    n_writes: u32,
    saw_in_dev_cb: bool,
}

impl CbusTarget for FakeSlave {
    fn attached(&self, device: u8) -> bool {
        device == DEV_UEM
    }
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, _: &mut S, t: &CbusTransfer) -> u32 {
        if cx.fx.in_callback() {
            self.saw_in_dev_cb = true;
        }
        (self.last_dev, self.last_reg, self.last_bits) = (t.device, t.reg, t.bits);
        self.last_origin_pc = t.origin.origin.pc;
        self.n_reads += 1;
        u32::from(self.reg[usize::from(t.reg) & (MAX_REGS as usize - 1)])
    }
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, _: &mut S, t: &CbusTransfer, v: u32) {
        if cx.fx.in_callback() {
            self.saw_in_dev_cb = true;
        }
        (self.last_dev, self.last_reg, self.last_bits, self.last_val) = (t.device, t.reg, t.bits, v);
        self.last_origin_pc = t.origin.origin.pc;
        self.n_writes += 1;
        self.reg[usize::from(t.reg) & (MAX_REGS as usize - 1)] = v as u16;
    }
}

struct T {
    f: Bench,
    cbus: Cbus,
    slave: FakeSlave,
}

fn fx_init() -> T {
    fx_init_form(CbusForm::Upp)
}

/// A master of `form`.
fn fx_init_form(form: CbusForm) -> T {
    let mut f = bench("cbus");
    f.pc = 0x0134_B418; // the store that carries the start bit
    f.lr = 0x0134_D6A8;
    Cbus::register(&mut f.cx.sched, fixture::wiring::CB_CBUS).expect("the barrier registers");
    let cbus = Cbus::new(&CbusConfig {
        cb: fixture::wiring::CB_CBUS,
        inst_id: 1,
        bit_ticks: BIT_TICKS as u32,
        form,
    })
    .expect("a bit period");
    T {
        f,
        cbus,
        slave: FakeSlave::default(),
    }
}

impl T {
    fn wr(&mut self, off: u32, v: u32) {
        self.f.wr16(&mut self.cbus, off, v);
    }
    fn rd(&mut self, off: u32) -> u32 {
        self.f.rd16(&mut self.cbus, off)
    }
    /// One step of the machine's run loop: advance time, fire due events, tick.
    fn advance(&mut self, d: u64) {
        self.f.cx.now += d;
        let _ = self.f.cx.run_due(|_, _| {});
        let now = self.f.cx.now;
        self.cbus.tick(&mut self.f.cx, &mut self.f.fab, now, &mut self.slave);
        self.f.cx.drain(&mut self.f.fab);
    }
    /// hw_cbus_wait, transcribed: `(polls, not_ready)`.
    fn poll_ready(&mut self) -> (u32, u32) {
        let (mut polls, mut nr) = (0, 0);
        for _ in 0..cbus::POLL_BUDGET {
            let st = self.rd(cbus::CBAR);
            polls += 1;
            if st & u32::from(cbus::AR_READY) != 0 {
                break;
            }
            nr += 1;
            self.advance(POLL_TICKS); // the driver's delay(1)
        }
        (polls, nr)
    }
    /// hw_cbus_write(device, reg, nbits_encoded, data): the store order of 0x0134B3B8 (data after the start bit).
    fn issue_write(&mut self, device: u32, reg: u32, enc_bits: u32, data: u32) {
        self.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | enc_bits);
        self.wr(
            cbus::CBAR,
            (device << cbus::AR_DEV_SHIFT) | reg | u32::from(cbus::AR_START_WRITE),
        );
        if enc_bits > 0x0F {
            self.wr(cbus::CBHDR, data >> 16);
        }
        self.wr(cbus::CBLDR, data & 0xFFFF);
    }
    /// hw_cbus_read(device, reg, nbits_encoded), including the delay(4) between the command and the wait.
    fn issue_read(&mut self, device: u32, reg: u32, enc_bits: u32) {
        self.wr(cbus::CBDLR, enc_bits);
        self.wr(
            cbus::CBAR,
            (device << cbus::AR_DEV_SHIFT) | reg | u32::from(cbus::AR_START_READ),
        );
        self.advance(4 * POLL_TICKS);
    }
    /// hw_cbus_read's tail: `(UIFCBHDR << 16) | UIFCBLDR`.
    fn collect(&mut self) -> u32 {
        let hi = self.rd(cbus::CBHDR);
        let lo = self.rd(cbus::CBLDR);
        (hi << 16) | lo
    }
}

const UEM: u32 = DEV_UEM as u32;

// The table declares the five registers at their offsets and nothing else.
#[test]
fn test_register_identity() {
    let mut t = fx_init();
    for (off, name) in [
        (cbus::CBDLR, "UIFCBDLR"),
        (cbus::CBAR, "UIFCBAR"),
        (cbus::CBHDR, "UIFCBHDR"),
        (cbus::CBLDR, "UIFCBLDR"),
        (cbus::CBCCR, "UIFCBCCR"),
    ] {
        match cbus::REGS.slot(off) {
            Some(Slot::Reg(s)) => {
                assert_eq!(s.name, name);
                assert_eq!(u32::from(s.off), off);
            }
            _ => panic!("+0x{off:02X} is declared"),
        }
    }
    // The table spans the UIF window at the block's offsets; every non-CBUS offset is absent, not reserved. Past its
    // last declared slot an offset is the same unknown access as an empty slot.
    assert_eq!(cbus::NREGS, 0x21);
    for off in (0..=0x40).step_by(2) {
        let declared = matches!(off, 0x20 | 0x22 | 0x24 | 0x26 | 0x30);
        assert_eq!(cbus::REGS.slot(off).is_some(), declared, "+0x{off:02X}");
    }
    assert!(cbus::REGS.slot(0x1A).is_none());
    assert!(cbus::REGS.slot(0x00).is_none());
    // A write-only register is not an absent one.
    let unk0 = t.f.cx.fx.counters().n_unknown_reads;
    let _ = t.rd(cbus::CBDLR);
    assert_eq!(t.f.cx.fx.counters().n_wo_reads, 1);
    assert_eq!(t.f.cx.fx.counters().n_unknown_reads, unk0);
    // The absent slot is the discovery hook; the default policy latches an abort.
    let _ = t.rd(0x00);
    assert_eq!(t.f.cx.fx.counters().n_unknown_reads, unk0 + 1);
    assert!(t.f.cx.fx.pending_abort().is_some());
}

// READY is set at reset, or the boot dies on the first CBUS call.
#[test]
fn test_reset_ready() {
    let mut t = fx_init();
    assert!(t.cbus.ready(), "idle engine must read READY");
    assert_eq!(t.rd(cbus::CBAR), u32::from(cbus::AR_READY));
    assert_eq!(t.poll_ready(), (1, 0)); // the pre-issue wait exits at once
}

// The self-test: a 16-bit write of 0xAAA0 to register 0x16 and its read back, READY after 16 bit periods.
#[test]
fn test_selftest_transaction() {
    let mut t = fx_init();
    assert_eq!(SELFTEST_VALUE, 0xAAA0);
    assert_eq!(SELFTEST_REG, 0x16);
    let t0 = t.f.cx.now;
    t.issue_write(UEM, u32::from(SELFTEST_REG), 0x0F, SELFTEST_VALUE);
    assert_eq!(t.cbus.completes_at(), t0 + 16 * BIT_TICKS);
    // The deferred-action rule: the barrier went through the deferred queue and is the next deadline.
    assert_eq!(t.f.cx.fx.counters().n_defer_posted, 1);
    assert_eq!(t.f.cx.fx.counters().n_defer_drained, 1);
    assert_eq!(t.f.cx.sched.pending(), 1);
    assert_eq!(t.f.cx.sched.next(), t0 + 16 * BIT_TICKS);
    // Nothing has reached the slave yet.
    assert_eq!(t.slave.n_writes, 0);
    assert!(!t.cbus.ready());
    // One tick short of the deadline it is still not ready.
    t.advance(16 * BIT_TICKS - 1);
    assert!(!t.cbus.ready(), "READY must not be early");
    assert_eq!(t.rd(cbus::CBAR) & u32::from(cbus::AR_READY), 0);
    t.advance(1);
    assert!(t.cbus.ready(), "READY at exactly 16 x bit_ns");
    assert_eq!(t.slave.n_writes, 1);
    assert_eq!(t.slave.last_reg, SELFTEST_REG);
    assert_eq!(t.slave.last_bits, 16);
    assert_eq!(t.slave.last_val, SELFTEST_VALUE);
    assert!(
        !t.slave.saw_in_dev_cb,
        "a CBUS target must never be entered from inside an MMIO callback"
    );
    // The transfer keeps the origin of the store that set the start bit.
    assert_eq!(t.slave.last_dev, DEV_UEM);
    assert_eq!(t.slave.last_origin_pc, t.f.pc);

    // Poison the high half first, or the "UIFCBHDR is zero" check below is vacuous.
    t.wr(cbus::CBHDR, 0x1234);
    t.issue_read(UEM, u32::from(SELFTEST_REG), 0x0F);
    let (polls, nr) = t.poll_ready();
    assert!(nr > 0, "READY was instantaneous -- the boot's READY poll goes untested");
    assert!(polls < cbus::POLL_BUDGET, "poll budget exhausted");
    // The delay(4) already consumed 4 of the 16 bit periods: 12 delay(1) iterations remain, the 13th read wins.
    assert_eq!(nr, 12);
    assert_eq!(polls, 13);
    let got = t.collect();
    assert_eq!(got, SELFTEST_VALUE);
    assert_eq!(got & SELFTEST_MASK, SELFTEST_VALUE);
    assert_eq!(t.rd(cbus::CBHDR), 0);
    assert_eq!(t.slave.n_reads, 1);
    assert_eq!(t.slave.last_bits, 16);
}

// A full poll loop: more than 0 polls, fewer than 1024.
#[test]
fn test_poll_loop_bounds() {
    let mut t = fx_init();
    t.issue_write(UEM, 0x14, 0x0F, 0xF999);
    // tick() must refuse to retire while a device callback is in flight.
    let cb = t.f.cx.fx.enter_callback(false);
    let due = t.cbus.completes_at();
    t.cbus.tick(&mut t.f.cx, &mut t.f.fab, due, &mut t.slave);
    assert_eq!(t.cbus.n_tick_reentrant, 1);
    assert!(
        !t.cbus.ready(),
        "tick() retired a transfer from inside a device callback"
    );
    assert_eq!(t.slave.n_writes, 0);
    let _ = t.f.cx.fx.leave_callback(cb);

    let (polls, nr) = t.poll_ready();
    assert!(nr > 0, "MORE than 0 polls");
    assert!(polls < cbus::POLL_BUDGET, "FEWER than 1024 polls");
    assert_eq!(nr, 16); // 16 bit periods / one delay(1) each
    assert_eq!(polls, 17);
    assert!(t.cbus.ready());
    assert_eq!(t.cbus.n_busy_polls, 16);
    assert_eq!(t.cbus.max_txn_polls, 16);
    // A 32-bit transfer takes twice as long and still nowhere near budget.
    t.issue_write(UEM, 0x15, 0x1F, 0x1234_5678);
    let (polls, nr) = t.poll_ready();
    assert_eq!(nr, 32);
    assert_eq!(polls, 33);
    assert!(polls < cbus::POLL_BUDGET);
    assert_eq!(t.cbus.n_busy_polls, 48);
    assert_eq!(t.cbus.max_txn_polls, 32);
    const { assert!(MAX_BITS + 1 < cbus::POLL_BUDGET) };
}

// The two traps: the payload sampled at completion, UIFCBHDR unused at 16 bits.
#[test]
fn test_data_sampled_at_completion() {
    let mut t = fx_init();
    t.wr(cbus::CBLDR, 0xDEAD); // residue
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x0F);
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x16 | u32::from(cbus::AR_START_WRITE),
    ); // start, decoy still loaded
    t.wr(cbus::CBLDR, 0xAAA0); // the real payload, after
    let _ = t.poll_ready();
    assert_eq!(t.slave.last_val, 0xAAA0);
    assert_ne!(t.slave.last_val, 0xDEAD, "payload latched at start -- trap 1");
}

// An FIQ between the start bit and the data, its handler longer than the transfer (6220 04.08, a watchdog write while
// a file comes by cable): the write waits for its data, where the register's old 0 switched the phone off.
#[test]
fn test_write_waits_for_its_data() {
    let mut t = fx_init();
    t.issue_write(UEM, 0x1B, 0x0F, 0); // residue
    let _ = t.poll_ready();
    assert_eq!((t.slave.n_writes, t.slave.last_val), (1, 0));
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x07);
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x12 | u32::from(cbus::AR_START_WRITE),
    );
    t.advance(20 * BIT_TICKS);
    assert_eq!(t.slave.n_writes, 1, "nothing goes out before the data");
    assert!(!t.cbus.ready());
    assert_eq!(t.cbus.tick_due(false), u64::MAX, "nothing to do until the store");
    t.wr(cbus::CBLDR, 0x3F);
    assert_eq!(t.cbus.completes_at(), t.f.cx.now + 8 * BIT_TICKS);
    let _ = t.poll_ready();
    assert_eq!((t.slave.n_writes, t.slave.last_reg, t.slave.last_val), (2, 0x12, 0x3F));
    // the next write waits for its own data, not for the last one's
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x12 | u32::from(cbus::AR_START_WRITE),
    );
    t.advance(20 * BIT_TICKS);
    assert_eq!(t.slave.n_writes, 2);
    // a read needs none
    t.issue_read(UEM, 0x1B, 0x0F);
    let _ = t.poll_ready();
    assert_eq!(t.slave.n_reads, 1);
}

// A write that waits is kept with a state and goes on from it, before its deadline and after it.
#[test]
fn test_waiting_write_is_kept() {
    for wait in [BIT_TICKS, 20 * BIT_TICKS] {
        let mut a = fx_init();
        a.issue_write(UEM, 0x1B, 0x0F, 0);
        let _ = a.poll_ready();
        a.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x07);
        a.wr(
            cbus::CBAR,
            (UEM << cbus::AR_DEV_SHIFT) | 0x12 | u32::from(cbus::AR_START_WRITE),
        );
        a.advance(wait);
        let mut b = fx_init();
        round_trip_bytes("ctx", &mut a.f.cx, &mut b.f.cx);
        round_trip("upp.cbus", &mut a.cbus, &mut b.cbus);
        for t in [&mut a, &mut b] {
            let n = t.slave.n_writes;
            t.advance(20 * BIT_TICKS);
            assert!(!t.cbus.ready());
            assert_eq!(t.slave.n_writes, n, "nothing goes out before the data");
            t.wr(cbus::CBLDR, 0x3F);
            let _ = t.poll_ready();
            assert_eq!(
                (t.slave.n_writes, t.slave.last_reg, t.slave.last_val),
                (n + 1, 0x12, 0x3F)
            );
        }
        assert_eq!(a.cbus, b.cbus);
    }
}

// A reset ends a write whose data never came: the bus is free, and the next write goes out as ever.
#[test]
fn test_reset_ends_a_waiting_write() {
    let mut t = fx_init();
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x07);
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x12 | u32::from(cbus::AR_START_WRITE),
    );
    t.advance(20 * BIT_TICKS);
    assert!(!t.cbus.ready());
    t.cbus.reset_with(&mut t.f.cx);
    assert!(t.cbus.ready());
    t.advance(20 * BIT_TICKS);
    assert_eq!(t.slave.n_writes, 0, "the write before the reset is lost");
    t.issue_write(UEM, 0x12, 0x07, 0x20);
    let _ = t.poll_ready();
    assert_eq!((t.slave.n_writes, t.slave.last_val), (1, 0x20));
}

#[test]
fn test_high_half_not_used_at_16_bits() {
    let mut t = fx_init();
    t.wr(cbus::CBHDR, 0x1234);
    t.issue_write(UEM, 0x18, 0x0F, 0x5555);
    let _ = t.poll_ready();
    assert_eq!(t.slave.last_bits, 16);
    assert_eq!(t.slave.last_val, 0x5555);
    assert_ne!(
        t.slave.last_val, 0x1234_5555,
        "stale UIFCBHDR folded into a 16-bit write -- trap 2"
    );
    // ...and the high half is used above 16 bits.
    t.issue_write(UEM, 0x19, 0x1F, 0x1234_5678);
    let _ = t.poll_ready();
    assert_eq!(t.slave.last_bits, 32);
    assert_eq!(t.slave.last_val, 0x1234_5678);
}

// The encoded length field, and the 8-bit path.
#[test]
fn test_length_encoding() {
    let mut t = fx_init();
    let t0 = t.f.cx.now;
    t.issue_write(UEM, 0x12, 0x07, 0x20); // WDR <- 0x20
    assert_eq!(t.cbus.completes_at(), t0 + 8 * BIT_TICKS);
    let (_, nr) = t.poll_ready();
    assert_eq!(t.slave.last_bits, 8);
    assert_eq!(t.slave.last_reg, 0x12);
    assert_eq!(t.slave.last_val, 0x20);
    assert_eq!(nr, 8);
    // An 8-bit transfer carries no more than 8 bits, whatever residue sits in the data register.
    t.wr(cbus::CBLDR, 0xBEEF);
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x07);
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x13 | u32::from(cbus::AR_START_WRITE),
    );
    let _ = t.poll_ready();
    assert_eq!(t.slave.last_val, 0xEF);
}

// The first CBUS transaction of every boot.
#[test]
fn test_first_boot_transaction() {
    let desc = 0x001F_01FFu32;
    let idx = (desc >> 16) & 0x3F;
    let mask = desc & 0xFFFF;
    assert_eq!(idx, 0x1F);
    assert_eq!(mask, 0x01FF);
    let entry = 0x7903_E000u32; // cbus[0x1F] @VA 0x016BB4A4
    assert_eq!(entry >> 27, 0x0F); // encoded -> 16 bits
    assert_eq!((entry >> 24) & 7, 1); // READ_ONLY
    assert_eq!((entry >> 13) & 0x3F, u32::from(FIRST_TXN_REG));
    assert_eq!(FIRST_TXN_BITS, 16);

    let mut t = fx_init();
    t.slave.reg[usize::from(FIRST_TXN_REG)] = 0x0000;
    t.issue_read(UEM, u32::from(FIRST_TXN_REG), entry >> 27);
    let (_, nr) = t.poll_ready();
    assert_eq!(t.slave.n_reads, 1);
    assert_eq!(t.slave.last_reg, FIRST_TXN_REG);
    assert_eq!(t.slave.last_bits, FIRST_TXN_BITS);
    assert_eq!(t.collect() & mask, 0);
    assert!(nr > 0);
}

// READY is engine state, not a software-writable bit.
#[test]
fn test_ready_not_forgeable() {
    let mut t = fx_init();
    t.issue_write(UEM, 0x0A, 0x07, 0x55);
    assert!(!t.cbus.ready());
    t.wr(cbus::CBAR, u32::from(cbus::AR_READY));
    assert!(!t.cbus.ready(), "READY forged by a write");
    assert_eq!(t.rd(cbus::CBAR) & u32::from(cbus::AR_READY), 0);
    assert_eq!(t.slave.n_writes, 0);
    let _ = t.poll_ready();
    assert!(t.cbus.ready());
    assert_eq!(t.slave.n_writes, 1);
}

// The device-5 encoding starts nothing.
#[test]
fn test_device5_quirk() {
    let mut t = fx_init();
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x07);
    t.wr(cbus::CBAR, 0xA0 | 0x03);
    t.wr(cbus::CBLDR, 0x00FF);
    assert_eq!(t.cbus.n_dev5_quirk, 1);
    assert!(t.cbus.ready(), "device 5 must not arm anything");
    assert_eq!(t.f.cx.sched.pending(), 0);
    assert_eq!(t.slave.n_writes, 0);
    assert_eq!(
        (0xA0 & cbus::AR_DEV_MASK) >> cbus::AR_DEV_SHIFT,
        u16::from(cbus::DEV_QUIRK)
    );
}

// A transfer to an unattached device still completes.
#[test]
fn test_no_target_still_completes() {
    let mut t = fx_init();
    t.issue_read(3, 0x05, 0x07);
    let (polls, _) = t.poll_ready();
    assert!(t.cbus.ready());
    assert!(polls < cbus::POLL_BUDGET);
    assert_eq!(t.cbus.n_no_target, 1);
    assert_eq!(t.slave.n_reads, 0); // device 1 untouched
    assert_eq!(t.collect(), 0); // the abort policy -> 0
}

// Clocking: the dividers hw_cbus_init writes, and a zero bit period refused.
#[test]
fn test_clock_configuration() {
    // types 1 to 6: GSM, DAMPS, PDC, CDMA, WCDMA, TETRA
    let [gsm, _, _, cdma, wcdma, _] = cbus::CCR_DIVS;
    assert_eq!(gsm, 0x4B);
    assert_ne!(gsm, cdma, "0x66 is CDMA/WCDMA, not GSM");
    assert_eq!((cdma, wcdma), (0x66, 0x66));

    let mut t = fx_init();
    // UIFCBCCR is latched, never interpreted, and it reads back (hw_buzzer_write).
    t.wr(cbus::CBCCR, u32::from(gsm));
    assert_eq!(t.cbus.peek(cbus::CBCCR, Width::W16), Some(u32::from(gsm)));
    let wo0 = t.f.cx.fx.counters().n_wo_reads;
    assert_eq!(t.rd(cbus::CBCCR), u32::from(gsm));
    assert_eq!(t.f.cx.fx.counters().n_wo_reads, wo0);
    // Latching the divider changes nothing about the modelled bit period.
    let t0 = t.f.cx.now;
    t.issue_write(UEM, 0x17, 0x0F, 0x0000);
    assert_eq!(t.cbus.completes_at(), t0 + 16 * BIT_TICKS);
    // The ratio the test's tick domain is built on.
    assert_eq!(u64::from(cbus::bit_ticks(TEST_TICK_HZ, CBUS_HZ)), BIT_TICKS);
    // A zero bit period is refused rather than defaulted.
    let zero = Cbus::new(&CbusConfig {
        cb: fixture::wiring::CB_CBUS,
        inst_id: 1,
        bit_ticks: 0,
        form: CbusForm::Upp,
    });
    assert_eq!(zero.err(), Some(CbusError::ZeroBitPeriod));
    assert_eq!(cbus::bit_ticks(0, CBUS_HZ), 0);
}

// The firmware's bounds and the register constants.
#[test]
fn test_measured_bounds() {
    assert_eq!(MAX_DEVICES, 8);
    assert_eq!(MAX_REGS, 32);
    assert_eq!(MAX_BITS, 32);
    assert_eq!(usize::from(cbus::AR_DEV_MASK >> cbus::AR_DEV_SHIFT), MAX_DEVICES - 1);
    assert_eq!(u32::from(cbus::AR_REG_MASK), MAX_REGS - 1);
    assert_eq!(u32::from(cbus::DLR_LEN_MASK), MAX_BITS - 1);
    assert_eq!(DEV_UEM, 1);
    assert_eq!(cbus::POLL_BUDGET, 1024);
    assert_eq!(cbus::AR_START_READ, 0x0100);
    assert_eq!(cbus::AR_START_WRITE, 0x0200);
    assert_eq!(cbus::AR_READY, 0x0400);
    assert_eq!(cbus::DLR_WRITE, 0x00E0);
    assert_eq!(cbus::AR_LEGAL, cbus::AR_START_WRITE * 2 - 1);
}

// Reset mid-flight, and two engines in one process.
#[test]
fn test_reset_and_two_instances() {
    let mut t = fx_init();
    t.issue_write(UEM, 0x0B, 0x07, 0x10);
    assert!(!t.cbus.ready());
    assert_eq!(t.f.cx.sched.pending(), 1);
    t.cbus.reset(ResetKind::Purx, &mut t.f.cx);
    // PURX drops the in-flight transfer and cancels its barrier; READY again.
    assert!(t.cbus.ready());
    assert_eq!(t.f.cx.sched.pending(), 0);
    assert_eq!(t.slave.n_writes, 0);
    // Counters survive a reset.
    assert_eq!(t.cbus.n_started, 1);
    // Two machines in one process: independent, scheduler and counters included.
    let mut g = fx_init();
    g.issue_write(UEM, 0x0B, 0x07, 0x11);
    assert!(!g.cbus.ready());
    assert!(t.cbus.ready());
    assert_eq!(t.f.cx.sched.pending(), 0);
    assert_eq!(g.f.cx.sched.pending(), 1);
    let _ = g.poll_ready();
    assert_eq!(g.slave.n_writes, 1);
    assert_eq!(t.slave.n_writes, 0);
}

// The direction cross-check.
#[test]
fn test_direction_cross_check() {
    let mut t = fx_init();
    t.wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 0x0F); // says write
    t.wr(
        cbus::CBAR,
        (UEM << cbus::AR_DEV_SHIFT) | 0x1C | u32::from(cbus::AR_START_READ),
    ); // says read
    assert_eq!(t.cbus.n_dir_mismatch, 1);
    let _ = t.poll_ready();
    // UIFCBAR wins: the start bit is what the engine acts on.
    assert_eq!(t.slave.n_reads, 1);
    assert_eq!(t.slave.n_writes, 0);
}

// 10,000 transfers without the driver's "CBUS Busy!" assert, the bus busy during each.
#[test]
fn test_ten_thousand_transfers() {
    let mut t = fx_init();
    let mut observed_busy = 0;
    for i in 0..10_000u32 {
        let reg = i % MAX_REGS;
        t.issue_write(UEM, reg, 0x0F, i & 0xFFFF);
        if !t.cbus.ready() {
            observed_busy += 1;
        }
        t.advance(16 * BIT_TICKS);
        assert!(t.cbus.ready());
    }
    assert_eq!(
        observed_busy, 10_000,
        "READY pinned: 10,000 clean transfers prove nothing"
    );
    assert_eq!(t.f.cx.fx.counters().n_unknown_writes, 0);
}

/// State: a transaction in flight, restored into a twin, completes at the same tick with the same payload.
#[test]
fn test_state_roundtrip_in_flight() {
    let mut a = fx_init();
    let mut b = fx_init();
    a.issue_write(UEM, 0x16, 0x0F, 0xAAA0);
    a.advance(BIT_TICKS);
    assert!(a.cbus.busy);
    round_trip_bytes("ctx", &mut a.f.cx, &mut b.f.cx);
    round_trip("upp.cbus", &mut a.cbus, &mut b.cbus);
    let pa = a.poll_ready();
    let pb = b.poll_ready();
    assert_eq!(pa, pb);
    assert_eq!(b.slave.n_writes, 1);
    assert_eq!(b.slave.last_val, 0xAAA0);
    assert_eq!(b.slave.last_origin_pc, a.slave.last_origin_pc);
    assert_eq!(b.cbus.last.completed, a.cbus.last.completed);
    assert_eq!(b.cbus.n_retired, a.cbus.n_retired);
    // The report line.
    let mut s = String::new();
    a.cbus.report(&mut s).unwrap();
    assert_eq!(
        s,
        "cbus      transfers=1 (13 ticks a bit)  busy-polls=15 (at most 15 in one transfer, of 1024)\n"
    );
}

/// A section of version 1 (0.4.6's snapshots) lacks one byte, whether the data register holds data: it loads, and the
/// write under way goes out at its deadline.
#[test]
fn test_version_1_section_loads() {
    let mut a = fx_init();
    let mut b = fx_init();
    a.issue_write(UEM, 0x16, 0x0F, 0xAAA0);
    a.advance(BIT_TICKS);
    round_trip_bytes("ctx", &mut a.f.cx, &mut b.f.cx);
    let mut then = ngfxe_emu_state::save("upp.cbus", &mut a.cbus).unwrap();
    // after the five registers
    assert_eq!(then.remove(10), 1);
    let mut l = ngfxe_emu_state::Loader::new("upp.cbus", &then).of_version(1);
    ngfxe_emu_state::Visit::visit(&mut b.cbus, &mut l);
    assert_eq!((l.remaining(), l.into_error()), (0, None));
    assert_eq!(a.cbus, b.cbus);
    assert_eq!(a.poll_ready(), b.poll_ready());
    assert_eq!((b.slave.n_writes, b.slave.last_val), (1, 0xAAA0));
}

// --- WD2's form ------------------------------------------------------------------------------------------------------

/// The 7610's boot code's CBUS write (`0x3E38`): the length, the address, the data, then READY polled.
fn wd2_write(t: &mut T, dlr: u32, ar: u32, data: u32) {
    t.wr(cbus::CBDLR, dlr);
    t.wr(cbus::CBAR, ar);
    t.wr(cbus::CBLDR, data);
}

// The default form is the UPP's, and a UPP board's master takes it.
#[test]
fn test_form_default_is_the_upp() {
    assert_eq!(CbusForm::default(), CbusForm::Upp);
    assert_eq!(fixture::wiring::cbus(TEST_TICK_HZ, CBUS_HZ).form, CbusForm::Upp);
    assert_eq!(fx_init().cbus.form(), CbusForm::Upp);
    assert_eq!(fx_init_form(CbusForm::Wd2).cbus.form(), CbusForm::Wd2);
}

// In WD2's form a write with no start bit starts at its data's store, its length the length field plus 1: the boot's
// write to the UEM's register 0x1B after its MMU's start (UIFCBDLR 0xF, UIFCBAR 0x3B, the data 0x29).
#[test]
fn test_wd2_write_starts_at_its_data() {
    let mut t = fx_init_form(CbusForm::Wd2);
    t.wr(cbus::CBDLR, 0x0F);
    t.wr(cbus::CBAR, 0x3B);
    assert!(t.cbus.ready(), "the address alone starts nothing");
    assert_eq!(t.cbus.n_started, 0);
    t.f.pc = 0x0000_3E4C;
    t.wr(cbus::CBLDR, 0x29);
    assert!(!t.cbus.ready(), "the data's store started it");
    assert_eq!(t.cbus.completes_at(), t.f.cx.now + 16 * BIT_TICKS);
    let _ = t.poll_ready();
    assert_eq!((t.slave.n_writes, t.slave.n_reads), (1, 0));
    assert_eq!(
        (t.slave.last_dev, t.slave.last_reg, t.slave.last_bits),
        (DEV_UEM, 0x1B, 16)
    );
    assert_eq!(t.slave.last_val, 0x29);
    assert_eq!(t.slave.last_origin_pc, 0x0000_3E4C, "the store that started it");
    assert_eq!(t.cbus.n_dir_mismatch, 0);
    // the same stores on the UPP's form start nothing
    let mut u = fx_init();
    wd2_write(&mut u, 0x0F, 0x3B, 0x29);
    let _ = u.poll_ready();
    assert_eq!((u.cbus.n_started, u.slave.n_writes), (0, 0));
}

// The boot's two early writes: lengths 0x10 and 8, so 17 and 9 bits, as written; the target takes what it is given.
#[test]
fn test_wd2_early_pair_lengths() {
    let mut t = fx_init_form(CbusForm::Wd2);
    wd2_write(&mut t, 0x10, 0x3B, 0x61);
    let _ = t.poll_ready();
    assert_eq!(
        (t.slave.last_reg, t.slave.last_bits, t.slave.last_val),
        (0x1B, 17, 0x61)
    );
    wd2_write(&mut t, 0x08, 0x2B, 0x81);
    let _ = t.poll_ready();
    assert_eq!((t.slave.last_reg, t.slave.last_bits, t.slave.last_val), (0x0B, 9, 0x81));
    assert_eq!((t.cbus.n_writes, t.cbus.n_dir_mismatch), (2, 0));
}

// A write with bit 9 starts at the address's store, as on the UPP, its data sampled at completion; its length
// register's bits 7:5 (here 100, the boot's A/D conversion: UIFCBDLR 0x8F, UIFCBAR 0x239, the data 0x6800) are kept and
// cross-check nothing; the data's store after it starts no second transfer.
#[test]
fn test_wd2_write_with_bit9() {
    let mut t = fx_init_form(CbusForm::Wd2);
    t.wr(cbus::CBDLR, 0x8F);
    t.wr(cbus::CBAR, 0x239);
    assert!(!t.cbus.ready(), "bit 9 started it");
    t.wr(cbus::CBLDR, 0x6800);
    assert_eq!(t.cbus.n_started, 1, "the data's store starts no second transfer");
    let _ = t.poll_ready();
    assert_eq!(
        (t.slave.last_dev, t.slave.last_reg, t.slave.last_bits),
        (DEV_UEM, 0x19, 16)
    );
    assert_eq!(t.slave.last_val, 0x6800);
    assert_eq!((t.cbus.n_writes, t.cbus.n_dir_mismatch), (1, 0));
    assert_eq!(t.cbus.peek(cbus::CBDLR, Width::W16), Some(0x8F), "the field kept");
    // the UPP's form counts the same stores' directions as a mismatch
    let mut u = fx_init();
    wd2_write(&mut u, 0x8F, 0x239, 0x6800);
    let _ = u.poll_ready();
    assert_eq!((u.cbus.n_dir_mismatch, u.slave.n_writes), (1, 1));
}

// A read starts at the address's store with bit 8, as on the UPP, and fills the data registers: the boot's A/D reading
// (UIFCBDLR 0xF, UIFCBAR 0x13A).
#[test]
fn test_wd2_read() {
    let mut t = fx_init_form(CbusForm::Wd2);
    t.slave.reg[0x1A] = 0x0180;
    t.wr(cbus::CBDLR, 0x0F);
    t.wr(cbus::CBAR, 0x13A);
    let _ = t.poll_ready();
    assert_eq!((t.slave.n_reads, t.slave.last_reg, t.slave.last_bits), (1, 0x1A, 16));
    assert_eq!(t.collect(), 0x0180);
    assert_eq!((t.cbus.n_writes, t.cbus.n_dir_mismatch), (0, 0));
}

// In WD2's form a store to UIFCBAR without a start bit is a write's address, not the UPP's device-5 encoding.
#[test]
fn test_wd2_device5_address_is_not_the_quirk() {
    let mut t = fx_init_form(CbusForm::Wd2);
    wd2_write(&mut t, u32::from(cbus::DLR_WRITE) | 0x07, 0xA0 | 0x03, 0x12);
    let _ = t.poll_ready();
    assert_eq!(t.cbus.n_dev5_quirk, 0);
    assert_eq!(
        (t.cbus.n_writes, t.cbus.n_no_target),
        (1, 1),
        "a write to a device nothing answers"
    );
}

// The form is wiring: a WD2 master's section is laid out as the UPP's, and it round-trips in flight.
#[test]
fn test_wd2_state_roundtrip() {
    let mut a = fx_init_form(CbusForm::Wd2);
    let mut b = fx_init_form(CbusForm::Wd2);
    wd2_write(&mut a, 0x0F, 0x3B, 0x29);
    a.advance(BIT_TICKS);
    assert!(a.cbus.busy);
    round_trip_bytes("ctx", &mut a.f.cx, &mut b.f.cx);
    let wd2 = round_trip("upp.cbus", &mut a.cbus, &mut b.cbus);
    let pa = a.poll_ready();
    let pb = b.poll_ready();
    assert_eq!(pa, pb);
    assert_eq!((b.slave.n_writes, b.slave.last_reg, b.slave.last_val), (1, 0x1B, 0x29));
    let mut u = fx_init();
    let mut v = fx_init();
    u.issue_write(UEM, 0x1B, 0x0F, 0x29);
    u.advance(BIT_TICKS);
    let upp = round_trip("upp.cbus", &mut u.cbus, &mut v.cbus);
    assert_eq!(wd2.len(), upp.len(), "the same section");
}
