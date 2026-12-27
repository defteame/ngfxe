// SPDX-License-Identifier: MPL-2.0

//! The instruments' snapshot sections (`polldet` v2 with the seen-set's pages by number, `panic` v1, the boot guard's
//! part of `runner`) load what they saved and save it again byte for byte. Their facts refuse a machine built
//! otherwise (another `--poll-k`, other landmarks), and a corrupt count is refused.

use ngfxe_emu_core::{ResultCode, Visit, Visitor};
use ngfxe_emu_instruments::bootguard::BootGuard;
use ngfxe_emu_instruments::panic::{GuestPeek, Panic, PanicRegs};
use ngfxe_emu_instruments::polldet::PollDet;
use ngfxe_emu_state::{load, save};

fn busy_detector() -> PollDet {
    let mut d = PollDet::new();
    d.k = 5;
    let mut out = Vec::new();
    for pc in [0x0109_0000u32, 0x0109_0002, 0x0134_0000, 0x0000_1000] {
        d.block(pc);
    }
    for i in 0..9u32 {
        d.block(0x0109_0002);
        d.read(&mut out, 0x0109_0004, 0x0601_0000 + 2 * (i % 3), i, 2, 0);
    }
    d.sleep();
    d
}

#[test]
fn polldet_round_trips_and_its_facts_refuse() {
    let mut a = busy_detector();
    let bytes = save("polldet", &mut a).unwrap();
    let mut b = PollDet::new();
    b.k = 5;
    load("polldet", &mut b, &bytes).unwrap();
    assert_eq!(b, a);
    assert_eq!(save("polldet", &mut b).unwrap(), bytes, "saved again byte for byte");
    assert_eq!(b.pages(), 3, "three 64 KiB pages of executed code");

    let mut other_k = PollDet::new(); // K = 1000: another machine
    let e = load("polldet", &mut other_k, &bytes).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("the poll threshold (--poll-k)"), "{}", e.why);

    let mut bad = bytes.clone();
    bad[0..4].copy_from_slice(&65u32.to_le_bytes());
    let mut c = PollDet::new();
    c.k = 5;
    let e = load("polldet", &mut c, &bad).unwrap_err();
    assert_eq!((e.code, e.why.as_str()), (ResultCode::ErrFormat, "65 poll sites"));
}

#[test]
fn polldet_refuses_a_page_twice() {
    let mut d = PollDet::new();
    d.block(0x10);
    d.block(0x2_0000);
    let mut bytes = save("polldet", &mut d).unwrap();
    // the sites (none), the K fact, the page count 2, then page 0 (4 + 4096 bytes), then page 2's number
    let second = 4 + 8 + 4 + 4 + 4096;
    assert_eq!(&bytes[second..second + 4], &2u32.to_le_bytes());
    bytes[second..second + 4].copy_from_slice(&0u32.to_le_bytes());
    let e = load("polldet", &mut PollDet::new(), &bytes).unwrap_err();
    assert_eq!(e.why, "seen-set page 0 (twice, or past the space)");
}

struct Strings;

impl GuestPeek for Strings {
    fn peek8(&self, addr: u32) -> Option<u8> {
        b"a.c\0".get(addr.wrapping_sub(0x100) as usize).copied()
    }
}

#[test]
fn panic_round_trips_and_its_landmarks_are_facts() {
    let mut p = Panic::bind(0x0135_C00F, 0x0134_CF3C);
    let regs = PanicRegs {
        pc: 0x0135_C00E,
        r0: 0x100,
        r1: 0x100,
        r2: 9,
        ..PanicRegs::default()
    };
    let _ = p.check(&regs, &Strings, 77).unwrap();
    let bytes = save("panic", &mut p).unwrap();
    assert_eq!(
        bytes.len(),
        4 * 8 + 2 * 8 + 4 + 7 * 4 + 8 + 4 + 64 + 128 + 4,
        "the section's layout"
    );
    let mut q = Panic::bind(0x0135_C00F, 0x0134_CF3C);
    load("panic", &mut q, &bytes).unwrap();
    assert_eq!(q, p);
    assert_eq!(q.last.file(), "a.c");
    assert_eq!(save("panic", &mut q).unwrap(), bytes);
    // a landmark the snapshot knew refuses where the machine has another, or none
    for (assert_va, reset_va, which) in [
        (
            0,
            0x0134_CF3C,
            "the assert landmark (--signatures) is 20299790 (0x135C00E) in the snapshot and 0 (0x0)",
        ),
        (
            0x0135_C010,
            0x0134_CF3C,
            "the assert landmark (--signatures) is 20299790 (0x135C00E)",
        ),
        (
            0x0135_C00E,
            0,
            "the reset landmark (--signatures) is 20238140 (0x134CF3C) in the snapshot and 0 (0x0)",
        ),
        (
            0x0135_C00E,
            0x0134_CF3E,
            "the reset landmark (--signatures) is 20238140 (0x134CF3C)",
        ),
    ] {
        let mut other = Panic::bind(assert_va, reset_va);
        let e = load("panic", &mut other, &bytes).unwrap_err();
        assert_eq!(e.code, ResultCode::ErrMismatch);
        assert!(e.why.contains(which), "{}", e.why);
    }
}

/// A snapshot saved before the software's landmarks were known holds 0 for them: it loads, and the machine keeps the
/// ones it has. Each of the two for itself.
#[test]
fn a_landmark_unknown_to_the_snapshot_does_not_refuse_it() {
    const ASSERT: u32 = 0x0135_C00E;
    const RESET: u32 = 0x0134_CF3C;
    for (assert_va, reset_va) in [(0, 0), (ASSERT, 0), (0, RESET)] {
        let mut before = Panic::bind(assert_va, reset_va);
        (before.n_assert, before.n_reset) = (1, 3);
        let bytes = save("panic", &mut before).unwrap();
        let mut now = Panic::bind(ASSERT, RESET);
        load("panic", &mut now, &bytes).unwrap();
        assert_eq!((now.assert_va, now.reset_va), (ASSERT, RESET), "the machine's own");
        assert_eq!((now.n_assert, now.n_reset), (1, 3), "the snapshot's state");
        // saved again, the snapshot holds them, and loads
        let again = save("panic", &mut now).unwrap();
        assert_ne!(again, bytes);
        load("panic", &mut Panic::bind(ASSERT, RESET), &again).unwrap();
    }
}

/// The boot guard's part of `runner`, alone.
struct Folds(BootGuard);

impl Visit for Folds {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_taken(v);
    }
}

#[test]
fn the_folds_taken_round_trip_by_step() {
    let mut g = BootGuard::new();
    for s in [10, 20, 30] {
        g.at(s).unwrap();
    }
    g.step(20, 0x1000, &[7; 16], 0xD3);
    g.step(10, 0x1000, &[8; 16], 0xD3);
    let mut a = Folds(g.clone());
    let bytes = save("runner", &mut a).unwrap();
    assert_eq!(bytes.len(), 4 + 2 * 16);
    // a restored run asking for the same steps reports the history's folds; a step it does not ask for is dropped
    let mut h = BootGuard::new();
    h.at(20).unwrap();
    h.at(99).unwrap();
    let mut b = Folds(h);
    load("runner", &mut b, &bytes).unwrap();
    assert!(b.0.points()[0].taken);
    assert_eq!(b.0.points()[0].fold, g.points()[1].fold);
    assert!(!b.0.points()[1].taken);
}
