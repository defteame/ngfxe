// SPDX-License-Identifier: MPL-2.0

//! HLE mode is unchanged: the blocks that gain a DSP side in LLE mode keep their HLE-mode register tables and behaviour
//! byte for byte. Each block has two pins, recorded from the block without its DSP side, so a change to anything HLE
//! mode sees fails here first:
//!
//! - the table's digest: FNV-1a-64 over every slot of the constant table HLE mode dispatches through (absent, reserved,
//!   or a register with its offset, name, rung, contract, legal mask, reader and writer present);
//! - the behaviour's digest: FNV-1a-64 over a transcript of a fixed script of the MCU's accesses through the device
//!   bracket (every value read, every diagnostic line, every command the fabric saw, the context's counters, the hook
//!   calls where there is a hook, the times a timed block names) and the block's saved section bytes, the block built
//!   as HLE mode builds it.
//!
//! The blocks are DSPMIF, LEAD3MMI, the three PLLs, STI (the reset path's), TESTIF and ACCIF's F-UART (the registers
//! the DSP reaches). STI's behaviour pin covers its script's accesses, reads, lines and section bytes; the reset path
//! prints no report. The node pins the scratch store that stands for CODER, SCU, RxM, MFI, RHEA and the `0x06011000`
//! block in HLE mode (`ngfxe-node-upp`'s `tests/scratch.rs`). A digest that moves on purpose is a golden move, never a
//! re-pin in passing.

#![allow(
    clippy::print_stderr,
    clippy::disallowed_macros,
    reason = "the digests are printed for a deliberate re-pin"
)]

mod support;

use core::fmt::Write as _;
use ngfxe_device_bench::Bench;
use ngfxe_ip_upp::fixture;
use support::bench;

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_bus::{Device, RegTable, Slot};
use ngfxe_emu_core::{Effects, ResetKind, Timed};
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifHook};
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use ngfxe_ip_upp::pll::{self, Pll};
use ngfxe_ip_upp::resetpath::{self, ResetPath};
use ngfxe_ip_upp::sti;
use ngfxe_ip_upp::testif::TestIf;

/// A table's digest: every slot's shape, in order.
fn table_digest<T>(t: &RegTable<T>) -> u64 {
    let mut s = String::new();
    let _ = write!(s, "{}:{};", t.name, t.slots.len());
    for slot in t.slots {
        match slot {
            Slot::Absent => s.push_str("-;"),
            Slot::Reserved => s.push_str("R;"),
            Slot::Reg(r) => {
                let _ = write!(
                    s,
                    "{:03X} {} {:?} {:?} {:08X} {} {};",
                    r.off,
                    r.name,
                    r.rung,
                    r.contract,
                    r.legal_mask,
                    r.read.is_some(),
                    r.write.is_some()
                );
            }
        }
    }
    fnv1a64_of(s.as_bytes())
}

/// The fixture's news since the last call: its lines, the fabric's commands, the context's counters.
fn news(f: &mut Bench, t: &mut String) {
    for l in f.lines() {
        let _ = writeln!(t, "line {l}");
    }
    for c in f.fab.log.drain(..) {
        let _ = writeln!(t, "fab {c:?}");
    }
    let _ = writeln!(t, "counters {:?}", f.cx.fx.counters_mut());
}

fn digest(t: &str) -> u64 {
    fnv1a64_of(t.as_bytes())
}

/// The section bytes of `d`, as the snapshot saves them.
fn section<T: ngfxe_emu_state::Visit + ?Sized>(what: &str, d: &mut T, t: &mut String) {
    let b = ngfxe_emu_state::save(what, d).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let _ = writeln!(t, "section {what} {} {:016X}", b.len(), fnv1a64_of(&b));
}

#[derive(Default)]
struct Heard(String);

impl DspMifHook for Heard {
    fn dspmif_write(&mut self, off: u32, val: u32, size: u8, now: u64, _: &mut Effects) {
        let _ = writeln!(self.0, "hook {off:X} {val:X} {size} {now}");
    }
}

fn dspmif_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    f.pc = 0x013F_14E0;
    let mut m = DspMif::new(&DspMifConfig { asic_id: 0x1130 });
    let mut h = Heard::default();
    let w = |f: &mut Bench, m: &mut DspMif, h: &mut Heard, off: u32, v: u32| {
        f.wr_with(off, 2, v, |a, v, fx| m.write_with(a, v, fx, h));
    };
    // hw_conf_start_dsp, then hw_mdi's bank function on bank 8 both ways, a contract warning, R3
    w(&mut f, &mut m, &mut h, dspmif::CTRL2, 0);
    w(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    f.cx.now = 7;
    w(&mut f, &mut m, &mut h, dspmif::CTRL1, u32::from(dspmif::START));
    w(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x51FC);
    w(&mut f, &mut m, &mut h, dspmif::CTRL2, 0x50FC);
    w(&mut f, &mut m, &mut h, dspmif::CTRL1, 0xFFFF);
    w(&mut f, &mut m, &mut h, dspmif::CTRL3, 0x1234);
    w(&mut f, &mut m, &mut h, dspmif::UPPID, 0x5555);
    for off in (0..=0x0A).step_by(2) {
        let v = f.rd16(&mut m, off);
        let _ = writeln!(t, "rd {off:X} {v:X}");
    }
    t.push_str(&h.0);
    news(&mut f, &mut t);
    let _ = writeln!(
        t,
        "started {} owns8 {} ctrl2 {:X}",
        m.started(),
        m.dsp_owns(8),
        m.ctrl2()
    );
    let mut r = String::new();
    m.report(&mut r).unwrap();
    t.push_str(&r);
    section("upp.dspmif", &mut m, &mut t);
    Device::reset(&mut m, ResetKind::PowerOn, &mut f.cx);
    let _ = writeln!(
        t,
        "after reset {} {:?}",
        m.started(),
        Device::peek(&m, dspmif::CTRL1, ngfxe_emu_core::Width::W16)
    );
    section("upp.dspmif", &mut m, &mut t);
    t
}

fn lead3mmi_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    f.pc = 0x013F_1492;
    let mut m = Lead3Mmi::new();
    for (off, v) in [
        (lead3mmi::CR, 0),
        (lead3mmi::ACR0, 2),
        (lead3mmi::ACR1, 2),
        (lead3mmi::ACR2, 0),
        (lead3mmi::ACR3, 0),
        (lead3mmi::BSR, 0x77),
        (lead3mmi::DUMMY, 0x11),
        (lead3mmi::ACR0, 0xFFFF),
        (0x0E, 0x22),
    ] {
        f.wr16(&mut m, off, v);
    }
    for off in (0..=0x10).step_by(2) {
        let v = f.rd16(&mut m, off);
        let _ = writeln!(t, "rd {off:X} {v:X}");
    }
    news(&mut f, &mut t);
    let mut r = String::new();
    m.report(&mut r).unwrap();
    t.push_str(&r);
    section("upp.lead3mmi", &mut m, &mut t);
    Device::reset(&mut m, ResetKind::PowerOn, &mut f.cx);
    section("upp.lead3mmi", &mut m, &mut t);
    t
}

fn pll_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    for p in fixture::wiring::plls(64) {
        let mut pll = Pll::new(&p).unwrap();
        let name = fixture::wiring::section(&pll::SECTION, pll.name);
        let _ = writeln!(t, "{name} due {}", pll.tick_due());
        f.cx.now = 100;
        for (off, v) in [
            (pll::REG_PLLCR, u32::from(pll::PLLCR_BOOT_MCU)),
            (0x02, 0x33),
            (0x18, 0x44),
            (0x24, 0x55),
            (pll::REG_PLLFDIVR, 0x66),
            (pll::REG_PLLFDIVENR, 0x77),
        ] {
            f.wr16(&mut pll, off, v);
        }
        let _ = writeln!(t, "due {} next {:?}", pll.tick_due(), Timed::next_due(&pll));
        for now in [100, 163, 164, 165] {
            pll.tick(now);
            f.cx.now = now;
            let v = f.rd16(&mut pll, pll::REG_PLLCR);
            let _ = writeln!(t, "at {now} pllcr {v:X} locked {}", pll.locked);
        }
        f.cx.now = 200;
        f.wr16(&mut pll, pll::REG_PLLCR, u32::from(pll::pllcr_encode(10, 0, false)));
        f.wr16(&mut pll, pll::REG_PLLCR, 0xFFFF);
        for off in (0..pll::WINDOW_BYTES + 2).step_by(2) {
            let v = f.rd16(&mut pll, off);
            let _ = writeln!(t, "rd {off:X} {v:X}");
        }
        news(&mut f, &mut t);
        section(&name, &mut pll, &mut t);
        Device::reset(&mut pll, ResetKind::PowerOn, &mut f.cx);
        section(&name, &mut pll, &mut t);
    }
    t
}

fn sti_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    f.pc = 0x0135_0000;
    let mut s = ResetPath::new();
    for off in (0..sti::STI_SIZE + 2).step_by(2) {
        f.wr16(&mut s.sti, off, 0xA500 | off);
    }
    for off in (0..sti::STI_SIZE + 2).step_by(2) {
        let v = f.rd16(&mut s.sti, off);
        let _ = writeln!(t, "rd {off:X} {v:X}");
    }
    s.latch.note_reason(0x0C);
    s.latch.arr_write(0x0135_1234, 8);
    let _ = writeln!(t, "take {:?}", s.latch.take());
    news(&mut f, &mut t);
    section(&fixture::wiring::section(&resetpath::SECTION, ""), &mut s, &mut t);
    s.reset_state();
    section(&fixture::wiring::section(&resetpath::SECTION, ""), &mut s, &mut t);
    t
}

fn testif_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    let mut d = TestIf::new();
    for off in (0..0x16).step_by(2) {
        f.wr16(&mut d, off, 0x0F00 | off);
        f.wr(&mut d, off, 1, 0xEE);
    }
    for off in (0..0x16).step_by(2) {
        let v = f.rd16(&mut d, off);
        let _ = writeln!(t, "rd {off:X} {v:X}");
    }
    news(&mut f, &mut t);
    section("testif", &mut d, &mut t);
    Device::reset(&mut d, ResetKind::PowerOn, &mut f.cx);
    section("testif", &mut d, &mut t);
    t
}

fn accif_script() -> String {
    let mut t = String::new();
    let mut f = bench("hle-pins");
    let mut a = Accif::new(&fixture::wiring::accif(26_000_000));
    f.cx.now = 1000;
    for (off, v) in [
        (accif::FBRSR, 0x000D),
        (accif::FSSR, 0x0002),
        (accif::FSCR, 0x0001),
        (accif::CCR, 0x0010),
        (accif::FTXR, 0x4142),
        (accif::FRXR, 0x9999),
    ] {
        f.wr16(&mut a, off, v);
    }
    for now in [1000, 1500, 3000, 20_000] {
        f.cx.now = now;
        let _ = writeln!(t, "due {}", a.tick_due());
        a.tick(&mut f.cx.fx, now);
        f.cx.drain(&mut f.fab);
        for off in [
            accif::FTXR,
            accif::FRXR,
            accif::FSSR,
            accif::FSCR,
            accif::FBRSR,
            accif::CCR,
        ] {
            let v = f.rd16(&mut a, off);
            let _ = writeln!(t, "at {now} rd {off:X} {v:X}");
        }
    }
    news(&mut f, &mut t);
    section("upp.accif", &mut a, &mut t);
    t
}

/// Every pin: the name, the pinned digest and the digest now.
fn pins() -> Vec<(&'static str, u64, u64)> {
    vec![
        ("table DSPMIF", 0xCEDD_2D70_C149_C88D, table_digest(&dspmif::REGS)),
        ("table LEAD3MMI", 0xBD2A_2EF9_0665_2CEC, table_digest(&lead3mmi::REGS)),
        ("table pll", 0x5906_328F_8327_675C, table_digest(&pll::REGS)),
        ("table sti", 0x2B00_F827_E74F_5C8C, table_digest(&sti::STI_REGS)),
        ("behaviour DSPMIF", 0xF566_6CD0_00D4_F335, digest(&dspmif_script())),
        ("behaviour LEAD3MMI", 0xCAA6_CF90_9A7E_EFD2, digest(&lead3mmi_script())),
        ("behaviour pll", 0xC6A1_EEE4_96E1_D67C, digest(&pll_script())),
        ("behaviour sti", 0x2BC5_78A8_3ADA_7754, digest(&sti_script())),
        ("behaviour TESTIF", 0x8599_91D5_BBA6_98B6, digest(&testif_script())),
        ("behaviour ACCIF", 0x03F1_F3CA_F399_3136, digest(&accif_script())),
    ]
}

#[test]
fn hle_mode_tables_and_behaviour_are_pinned() {
    let mut bad = Vec::new();
    for (name, pinned, now) in pins() {
        eprintln!("{name}: 0x{now:016X}");
        if pinned != now {
            bad.push(format!("{name}: pinned 0x{pinned:016X}, now 0x{now:016X}"));
        }
    }
    assert!(bad.is_empty(), "HLE mode moved:\n{}", bad.join("\n"));
}

#[test]
fn a_digest_sees_one_changed_slot() {
    // the negative control: the digest of a table with one slot's contract changed differs
    let base = table_digest(&dspmif::REGS);
    let mut slots: Vec<Slot<DspMif>> = dspmif::REGS.slots.to_vec();
    if let Some(Slot::Reg(r)) = slots.get_mut(1) {
        r.legal_mask ^= 1;
    }
    let leaked: &'static [Slot<DspMif>] = Box::leak(slots.into_boxed_slice());
    assert_ne!(base, table_digest(&RegTable::new("DSPMIF", leaked)));
}
