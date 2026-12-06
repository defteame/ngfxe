// SPDX-License-Identifier: MPL-2.0

//! The CBUS target's half, with the UEM as the target: the bounds a CBUS target is held to, and what the master hands
//! it when it retires a transfer. The master's half (the UIF's registers, READY and its timing, the poll budget, the
//! completion barrier, PURX dropping a transfer in flight, the system-type dispatch) and the port it retires into
//! belong to the UIF; here two calls into the UEM play the node's adapter.

mod support;

use ngfxe_emu_core::{AccessCtx, Ctx};
use ngfxe_pmic_uem::{CBUS_DEVICE, NREGS, STATUS_CHARGER, STATUS_PWRONX, Transfer, UemPorts, WDR_KICK, reg_bits};
use support::desc::{Desc, ctz16, desc_index, desc_mask, rw};
use support::{Bench, TPS, ac};

// --- the firmware's facts this test holds the target to ---

/// `MAX_CBUS_DEVICES`: a 3-bit field, asserted by name at `hw_cbus.c:302` and `:363` in all 20 assert-bearing images
/// \[C\].
const MAX_DEVICES: u8 = 8;
/// `MAX_CBUS_BITS`: a 5-bit field \[C\].
const MAX_BITS: u8 = 32;
/// The self-test's register: `ST_UEM_CBUS_IF_TEST` writes 0xAAA0 to UEM register 0x16 as a 16-bit transfer and reads
/// it back directly, comparing under 0xFFF0 (04.08 `0x01448C2C`) \[C\].
const SELFTEST_REG: u8 = 0x16;
/// The self-test's pattern.
const SELFTEST_VALUE: u16 = 0xAAA0;
/// The self-test's compare mask.
const SELFTEST_MASK: u16 = 0xFFF0;
/// The register the first CBUS transaction of every boot reads: `UEMStatusR`, from the `hw_misc` reset trace whose
/// literal `0x001F01FF` is a UEM descriptor (index 0x1F, mask 0x01FF) [C ×30].
const FIRST_TXN_REG: u8 = 0x1F;
/// The first transaction's width: a 16-bit read-only transfer.
const FIRST_TXN_BITS: u8 = 16;

/// The store that carries the start bit of a write (04.08 `hw_cbus_write` `0x0134B418`).
const PC_START_WRITE: u32 = 0x0134_B418;
/// The store that carries the start bit of a read (04.08 `hw_cbus_read` `0x0134B47A`).
const PC_START_READ: u32 = 0x0134_B47A;

/// What the target was handed, seen through `UemPorts::observe`: each access with the pc of its store and whether a
/// device callback was open when the probe ran.
#[derive(Default)]
struct Witness {
    seen: Vec<(u8, u32, bool, u32, bool)>,
}

/// The ports with the witness as the probe and nothing else bound.
impl UemPorts for Witness {
    fn observe(&mut self, cx: &Ctx, origin: &AccessCtx, reg: u8, value: u32, write: bool) {
        self.seen
            .push((reg, value, write, origin.origin.pc, cx.fx.in_callback()));
    }
}

fn transfer(reg: u8, bits: u8, pc: u32) -> Transfer {
    Transfer {
        origin: ac(pc),
        device: CBUS_DEVICE,
        reg,
        bits,
    }
}

/// The master's retirement: the target entered from the CBUS tick, outside any device callback (the tick refuses to
/// retire inside one: `docs/architecture/machine.md#effects`).
fn retire_write(b: &mut Bench, w: &mut Witness, t: &Transfer, value: u32) {
    assert!(
        !b.ctx.fx.in_callback(),
        "a CBUS target is never entered from inside an MMIO callback"
    );
    b.uem[0].cbus_write(&mut b.ctx, &mut b.sink, w, t, value);
}

fn retire_read(b: &mut Bench, w: &mut Witness, t: &Transfer) -> u32 {
    assert!(
        !b.ctx.fx.in_callback(),
        "a CBUS target is never entered from inside an MMIO callback"
    );
    b.uem[0].cbus_read(&mut b.ctx, &mut b.sink, w, t)
}

/// The bounds `hw_cbus.c` asserts by name (`:302-304`, `:363-365`, in all 20 assert-bearing images), and the UEM's
/// device number.
#[test]
fn test_bounds_and_device() {
    assert_eq!((MAX_DEVICES, NREGS, MAX_BITS), (8, 32, 32));
    // the UEM's device: `movs r0,#1` at both `hw_cbus_*` call sites in `hw_uem_read`/`hw_uem_write` [C ×30]
    assert_eq!(CBUS_DEVICE, 1);
    // Framing through the seam: the UEM is device 1 and only device 1, and a register number is 5 bits.
    let mut b = Bench::new("cbus-bounds", 1, true);
    let mut w = Witness::default();
    let bad_dev = b.uem[0].n_bad_device;
    let mut t = transfer(FIRST_TXN_REG, 16, PC_START_READ);
    t.device = 2;
    assert_eq!(retire_read(&mut b, &mut w, &t), 0);
    assert_eq!(b.uem[0].n_bad_device, bad_dev + 1);
    let bad_reg = b.uem[0].n_bad_reg;
    assert_eq!(
        retire_read(&mut b, &mut w, &transfer(NREGS as u8, 16, PC_START_READ)),
        0
    );
    assert_eq!(b.uem[0].n_bad_reg, bad_reg + 1);
    b.round_trip_at_end();
}

/// The self-test, the target's half: one 16-bit write of 0xAAA0 to 0x16 from outside any device callback, keyed on the
/// store that set the start bit, then a read that gives it back under 0xFFF0.
#[test]
fn test_selftest_transaction() {
    assert_eq!(SELFTEST_VALUE, 0xAAA0);
    assert_eq!(SELFTEST_REG, 0x16);
    assert_eq!(SELFTEST_MASK, 0xFFF0);
    assert_eq!(reg_bits(SELFTEST_REG), 16);
    let mut b = Bench::new("cbus-selftest", 1, true);
    let mut w = Witness::default();
    let writes = b.uem[0].n_cbus_writes;
    retire_write(
        &mut b,
        &mut w,
        &transfer(SELFTEST_REG, 16, PC_START_WRITE),
        u32::from(SELFTEST_VALUE),
    );
    assert_eq!(b.uem[0].n_cbus_writes, writes + 1);
    let got = retire_read(&mut b, &mut w, &transfer(SELFTEST_REG, 16, PC_START_READ));
    assert_eq!(got & u32::from(SELFTEST_MASK), u32::from(SELFTEST_VALUE));
    assert_eq!(got >> 16, 0, "a 16-bit transfer's high half is zero");
    assert_eq!(
        w.seen,
        [
            (SELFTEST_REG, u32::from(SELFTEST_VALUE), true, PC_START_WRITE, false),
            (SELFTEST_REG, got, false, PC_START_READ, false),
        ]
    );
    b.round_trip_at_end();
}

/// The first transaction of every boot, the target's half: the `hw_misc` reset trace's literal `0x001F01FF` (04.08
/// `0x0134C254`) names descriptor 0x1F under mask 0x01FF, a 16-bit read of `UEMStatusR`. With the key up and no
/// charger, nothing is set under the mask.
#[test]
fn test_first_boot_transaction() {
    let desc = 0x001F_01FF;
    assert_eq!(desc_index(desc), 0x1F);
    assert_eq!(desc_mask(desc), 0x01FF);
    assert_eq!(FIRST_TXN_REG, 0x1F);
    assert_eq!(FIRST_TXN_BITS, 16);
    assert_eq!(reg_bits(FIRST_TXN_REG), FIRST_TXN_BITS);
    let mut b = Bench::new("cbus-first", 1, true);
    let mut w = Witness::default();
    let st = retire_read(&mut b, &mut w, &transfer(FIRST_TXN_REG, FIRST_TXN_BITS, PC_START_READ));
    assert_eq!(st & u32::from(STATUS_PWRONX), 0, "key up");
    assert_eq!(st & u32::from(STATUS_CHARGER), 0, "no charger");
    assert_eq!(st & u32::from(desc_mask(desc)), 0);
    assert_eq!(w.seen, [(FIRST_TXN_REG, st, false, PC_START_READ, false)]);
    b.round_trip_at_end();
}

/// The target opens its own device bracket at completion, so a watchdog kick's wake-up is posted deferred and counted:
/// one post, drained when the bracket closes. Inside a bracket the queue has no cancel, so the power-on reset's wake-up
/// (63 s) stays and the kick's (32 s) joins it, the earlier one first.
#[test]
fn test_target_opens_its_own_bracket() {
    let mut b = Bench::new("cbus-bracket", 1, true);
    let mut w = Witness::default();
    assert_eq!(b.ctx.sched.pending(), 1, "the power-on reset's wake-up");
    let (posted, drained) = (b.posted(), b.drained());
    let now = b.ctx.now;
    retire_write(&mut b, &mut w, &transfer(0x12, 8, PC_START_WRITE), u32::from(WDR_KICK));
    assert_eq!(b.posted(), posted + 1, "the watchdog's wake-up, deferred and counted");
    assert_eq!(b.drained(), drained + 1, "drained as the target's bracket closes");
    assert!(!b.ctx.fx.in_callback());
    assert_eq!(b.ctx.sched.pending(), 2);
    assert_eq!(b.uem[0].wd_events, 2);
    assert_eq!(b.ctx.sched.next(), now + u64::from(WDR_KICK) * TPS);
    assert_eq!(w.seen, [(0x12, u32::from(WDR_KICK), true, PC_START_WRITE, false)]);
    b.round_trip_at_end();
}

/// The firmware's addressing layer (`support::desc`): a `uem_bits[]` row's fields, a descriptor's index and mask.
#[test]
fn the_decode_is_the_field_layout() {
    // A row synthesised from its fields round-trips (the words themselves are the image's).
    let w = ((16u32 - 1) << 27) | (2 << 24) | (0x10 << 19) | (0x1B << 13);
    assert_eq!(
        Desc::decode(w),
        Desc {
            bits: 16,
            rw: rw::WO_SH,
            shadow: 0x10,
            reg: 0x1B
        }
    );
    assert_eq!(
        Desc::decode(0).bits,
        1,
        "the null dummy decodes to a 1-bit field, as the table's row 0 holds"
    );
    assert_eq!((desc_index(0x0012_003F), desc_mask(0x0012_003F)), (0x12, 0x003F));
    assert_eq!((desc_index(0x0023_03FF), desc_mask(0x0023_03FF)), (0x23, 0x03FF));
    assert_eq!(ctz16(0xF800), 11);
    assert_eq!(ctz16(0), 0);
    assert_eq!(ctz16(0x8000), 15);
}
