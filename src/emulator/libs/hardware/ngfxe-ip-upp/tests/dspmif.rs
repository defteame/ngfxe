// SPDX-License-Identifier: MPL-2.0

//! DSPMIF's device tests: the block driven as the firmware drives it (`hw_conf_start_dsp`'s writes, `hw_mdi`'s bank
//! hand-over), with the id, reset, peek and the state round trip.
//!
//! The hook cannot borrow the block inside its own write to prove the latch took the value first, so it records what
//! it heard and the test reads the latch right after. The order is structural: [`DspMif::write_with`] calls the hook
//! after the table's writer returns.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::{Device, Slot};
use ngfxe_emu_core::{Effects, ResetKind, ResultCode, Width};
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifHook};
use support::bench;

#[derive(Default)]
struct Heard {
    n: u32,
    off: [u32; 8],
    val: [u32; 8],
    size: [u8; 8],
}

impl DspMifHook for Heard {
    fn dspmif_write(&mut self, off: u32, val: u32, size: u8, _: u64, _: &mut Effects) {
        if self.n < 8 {
            self.off[self.n as usize] = off;
            self.val[self.n as usize] = val;
            self.size[self.n as usize] = size;
        }
        self.n += 1;
    }
}

fn setup(id: u16) -> (Bench, DspMif, Heard) {
    let mut f = bench("dspmif");
    f.pc = 0x013F_14E0;
    let m = DspMif::new(&DspMifConfig { asic_id: id });
    (f, m, Heard::default())
}

fn wr(f: &mut Bench, m: &mut DspMif, h: &mut Heard, off: u32, v: u32) {
    f.wr_with(off, 2, v, |a, v, fx| m.write_with(a, v, fx, h));
}

fn spec_of(off: u32) -> Option<&'static ngfxe_emu_bus::RegSpec<DspMif>> {
    match dspmif::REGS.slot(off) {
        Some(Slot::Reg(s)) => Some(s),
        _ => None,
    }
}

#[test]
fn test_names_and_id() {
    let (mut f, mut m, mut h) = setup(0x1130);
    assert_eq!(spec_of(dspmif::UPPID).map(|s| s.name), Some("DSP_UPPIdR"));
    assert_eq!(spec_of(dspmif::CTRL1).map(|s| s.name), Some("DSP_DMIfCtrlR1"));
    assert_eq!(spec_of(dspmif::CTRL2).map(|s| s.name), Some("DSP_DMIfCtrlR2"));
    assert_eq!(spec_of(dspmif::CTRL3).map(|s| s.name), Some("DSP_DMIfCtrlR3"));
    assert!(spec_of(dspmif::SPAN).is_none());

    // The id readers and hw_mdi's family gate: (id & 0x0FF0) == 0x130.
    assert_eq!(f.rd16(&mut m, dspmif::UPPID), 0x1130);
    assert_eq!(f.rd16(&mut m, dspmif::UPPID) & 0x0FF0, 0x0130);
    assert_eq!(m.n_id_reads, 2);
    // Read-only: refused and reported, the id unchanged, nobody told.
    wr(&mut f, &mut m, &mut h, dspmif::UPPID, 0x0000);
    assert_eq!(f.cx.fx.counters().n_ro_writes, 1);
    assert_eq!(f.rd16(&mut m, dspmif::UPPID), 0x1130);
    assert_eq!(h.n, 0);
    // Another die answers its own.
    let (mut f, mut m, _) = setup(0x1120);
    assert_eq!(f.rd16(&mut m, dspmif::UPPID), 0x1120);
}

#[test]
fn test_start() {
    let (mut f, mut m, mut h) = setup(0x1130);
    assert!(!m.started());
    // hw_conf_start_dsp, 04.08 0x013F14A0..0x013F14DE.
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x0000);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    assert!(!m.started());
    wr(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    assert!(m.started());
    assert_eq!(m.n_starts, 1);
    assert_eq!(
        m.reg[(dspmif::CTRL1 >> 1) as usize],
        0x0AA9,
        "the latch took it, before the hook's call"
    );
    assert_eq!(f.rd16(&mut m, dspmif::CTRL1), 0x0AA9);
    // The hook heard all three, in order, each after its latch.
    assert_eq!(h.n, 3);
    assert_eq!(h.off[1], dspmif::CTRL2);
    assert_eq!(h.val[1], 0x50FC);
    assert_eq!(h.off[2], dspmif::CTRL1);
    assert_eq!(h.val[2], 0x0AA9);
    assert_eq!(h.size, [2, 2, 2, 0, 0, 0, 0, 0]);
    // Banks 2..7 the DSP's, bank 8 the MCU's.
    for b in 2..=7 {
        assert!(m.dsp_owns(b));
    }
    assert!(!m.dsp_owns(8));
    assert!(!m.dsp_owns(1));
    assert!(!m.dsp_owns(9));
    let c = f.cx.fx.counters();
    assert_eq!(c.n_unknown_writes + c.n_unknown_reads, 0);
}

#[test]
fn test_banks() {
    let (mut f, mut m, mut h) = setup(0x1130);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    let to_dsp0 = m.n_to_dsp;
    // hw_mdi's bank function, mode 4 (bank 8 to the DSP), then mode 3: a read-modify-write of bit 8
    // (04.08 0x01357688..0x0135769A).
    let v = f.rd16(&mut m, dspmif::CTRL2) | 0x0100;
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, v);
    assert!(m.dsp_owns(8));
    assert_eq!(m.ctrl2(), 0x51FC);
    assert_eq!(m.n_to_dsp, to_dsp0 + 1);
    let v = f.rd16(&mut m, dspmif::CTRL2) & !0x0100;
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, v);
    assert!(!m.dsp_owns(8));
    assert_eq!(m.n_to_mcu, 1);
    // Giving the DSP a bank it holds already is no hand-over.
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    assert_eq!(m.n_to_mcu, 1);
    assert_eq!(m.n_to_dsp, to_dsp0 + 1);
    // The other generation's start value is inside the contract; a bit neither writes is not, and is stored anyway
    // (L1c warn).
    let c2 = spec_of(dspmif::CTRL2).expect("CTRL2 is declared");
    assert_eq!(0x19FC & !c2.legal_mask, 0);
    assert_eq!(0x51FC & !c2.legal_mask, 0);
    assert_ne!(0x0001 & !c2.legal_mask, 0);
    let _ = f.lines();
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x0001);
    assert_eq!(f.rd16(&mut m, dspmif::CTRL2), 0x0001);
    assert_eq!(f.lines().len(), 1, "one [L1c] line");
    assert!(f.cx.fx.pending_abort().is_none());
}

#[test]
fn test_reset_and_peek() {
    let (mut f, mut m, mut h) = setup(0x1130);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    wr(&mut f, &mut m, &mut h, dspmif::CTRL3, 0x0003);
    let reads = m.n_id_reads;
    assert_eq!(m.peek(dspmif::UPPID, Width::W16), Some(0x1130));
    assert_eq!(m.peek(dspmif::CTRL2, Width::W16), Some(0x50FC));
    assert_eq!(m.n_id_reads, reads, "peek counts nothing");
    m.reset(ResetKind::PowerOn, &mut f.cx);
    assert!(!m.started());
    assert_eq!(f.rd16(&mut m, dspmif::CTRL1), 0);
    assert_eq!(f.rd16(&mut m, dspmif::CTRL2), 0);
    assert_eq!(f.rd16(&mut m, dspmif::CTRL3), 0);
    assert_eq!(f.rd16(&mut m, dspmif::UPPID), 0x1130);
    assert_eq!(m.n_starts, 1, "the start count survives a reset");
}

/// The state round trip: with the DSP started and bank 8 handed to it, a twin restored from the saved state reads back
/// the same and is started too; a die with another id refuses the state.
#[test]
fn test_state_roundtrip() {
    let (mut f, mut m, mut h) = setup(0x1130);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    wr(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    wr(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x51FC);
    let _ = f.rd16(&mut m, dspmif::UPPID);
    let (_, mut t, _) = setup(0x1130);
    let bytes = round_trip("upp.dspmif", &mut m, &mut t);
    assert!(t.started());
    assert!(t.dsp_owns(8));
    assert_eq!(t.n_to_dsp, m.n_to_dsp);
    f.pc = 0;
    assert_eq!(f.rd16(&mut t, dspmif::CTRL2), 0x51FC);
    // A die with another id refuses the state.
    let (_, mut other, _) = setup(0x1120);
    let e = ngfxe_emu_state::load("upp.dspmif", &mut other, &bytes).expect_err("another die's id");
    assert_eq!(e.code, ResultCode::ErrMismatch);
}
