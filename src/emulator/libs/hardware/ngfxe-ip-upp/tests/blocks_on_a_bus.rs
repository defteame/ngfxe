// SPDX-License-Identifier: MPL-2.0

//! The UPP8M's CTSI and PLL tests with the recorded values. The blocks are built as the chip's build builds them (26 MHz,
//! the 32,768 Hz timer input, a 64-tick PLL settle) and reached at their bases through a small address decode standing
//! in for the node's. The tests cover the registered-event registers through the bus, and the round trip of the blocks'
//! sections in a state worth carrying.

mod support;

use ngfxe_device_bench::Bench;
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::ctsi::{self, Ctsi, CtsiConfig};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::pll::{self, Pll};
use support::bench;

/// The CTSI and the three PLLs, decoded by base as the node's region table decodes them.
struct Upp {
    bench: Bench,
    ctsi: Ctsi,
    pll: [Pll; 3],
}

enum Dev {
    Ctsi,
    Pll(usize),
}

impl Upp {
    fn build() -> Upp {
        let bench = bench("blocks_on_a_bus").masked();
        let ctsi = Ctsi::build(&CtsiConfig::machine(26_000_000), bench.cx.now).unwrap();
        let pll = fixture::wiring::plls(64).map(|p| Pll::new(&p).unwrap());
        Upp { bench, ctsi, pll }
    }

    fn decode(&self, addr: u32) -> (Dev, u32) {
        if (ctsi::BASE..ctsi::BASE + ctsi::SIZE).contains(&addr) {
            return (Dev::Ctsi, addr - ctsi::BASE);
        }
        for (i, p) in self.pll.iter().enumerate() {
            if (p.base..p.base + pll::WINDOW_BYTES).contains(&addr) {
                return (Dev::Pll(i), addr - p.base);
            }
        }
        panic!("nothing decodes {addr:#010x} here")
    }

    fn read16(&mut self, pc: u32, addr: u32) -> u32 {
        let (dev, off) = self.decode(addr);
        self.bench.pc = pc;
        match dev {
            Dev::Ctsi => self.bench.rd16(&mut self.ctsi, off),
            Dev::Pll(i) => self.bench.rd16(&mut self.pll[i], off),
        }
    }

    fn write16(&mut self, pc: u32, addr: u32, v: u32) {
        let (dev, off) = self.decode(addr);
        self.bench.pc = pc;
        match dev {
            Dev::Ctsi => self.bench.wr16(&mut self.ctsi, off, v),
            Dev::Pll(i) => self.bench.wr16(&mut self.pll[i], off, v),
        }
    }
}

/// `main`'s registered-event registers, through the bus the firmware uses: RET and DSPGPTR come up all-ones \[S\];
/// SCC counts the timer's input edges, so 1/8 s of machine time is 4096 clocks, SCCHR 256.
#[test]
fn the_regevent_registers_through_the_bus() {
    let mut u = Upp::build();
    assert_eq!(u.read16(0, 0x0601_0040), 0xFFFF);
    assert_eq!(u.read16(0, 0x0601_0042), 0x000F);
    assert_eq!(u.read16(0, 0x0601_00FE), 0xFFFF);
    assert_eq!(u.read16(0, 0x0601_0038), 0);
    u.bench.cx.now = 26_000_000 / 8;
    assert_eq!(u.read16(0, 0x0601_0038), 256);
}

/// The CTSI's and PLLs' sections round-trip: with the OS tick unmasked, MCUPLL settling and time at 1/8 s + 17 ticks,
/// the sections saved and loaded into a twin built the same way read back the same through the twin's bus.
#[test]
fn test_state_roundtrip() {
    let mut a = Upp::build();
    let mut b = Upp::build();
    let pc = 0x0123_4568;
    a.write16(pc, 0x0601_0012, 0x0080); // CTSI: unmask
    a.write16(pc, 0x0600_9000, 0x0111); // MCUPLL settling
    a.bench.cx.now = 26_000_000 / 8 + 17;
    b.bench.cx.now = a.bench.cx.now; // the context is its own section
    let sec = fixture::wiring::section(&ctsi::SECTION, "");
    assert_eq!(sec, "upp.ctsi");
    let bytes = save(&sec, &mut a.ctsi).unwrap();
    load(&sec, &mut b.ctsi, &bytes).unwrap();
    assert_eq!(save(&sec, &mut b.ctsi).unwrap(), bytes);
    for i in 0..3 {
        let sec = fixture::wiring::section(&pll::SECTION, a.pll[i].name);
        let bytes = save(&sec, &mut a.pll[i]).unwrap();
        load(&sec, &mut b.pll[i], &bytes).unwrap();
        assert_eq!(save(&sec, &mut b.pll[i]).unwrap(), bytes);
    }
    assert_eq!(b.read16(pc, 0x0601_0038), a.read16(pc, 0x0601_0038)); // SCC
    assert_eq!(b.pll[1].settling, a.pll[1].settling);
    assert!(b.pll[1].settling);
    assert_eq!(fixture::wiring::section(&pll::SECTION, b.pll[1].name), "upp.pll.MCUPLL");
}
