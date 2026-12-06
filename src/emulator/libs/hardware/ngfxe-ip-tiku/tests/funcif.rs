// SPDX-License-Identifier: MPL-2.0

//! FUNCIF's device tests, against Nokia's register tool's rows ("TikuEdge v1.1") and the 6230's 05.50.

use ngfxe_device_bench::{Bench, assert_tool_rows};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_tiku::funcif::{self, FIFCTLR, FIFPSR1, FIFPSR3, FIFRFIFR, Funcif, PIN_CONTROL, PIN_FUNCTION, REGS};

/// FUNCIF as the register tool lists the "TikuEdge v1.1" device's: `(offset, name, access code)`.
const TOOL_ROWS: [(u32, &str, u32); 20] = [
    (0x00, "FIFPSR1", 3),
    (0x02, "FIFPSR2", 3),
    (0x04, "FIFPSR3", 3),
    (0x06, "FIFPSR4", 3),
    (0x08, "FIFPSR5", 3),
    (0x0A, "FIFPSR6", 3),
    (0x0C, "FIFPSR7", 3),
    (0x0E, "FIFPSR8", 3),
    (0x10, "FIFRFIFR", 3),
    (0x12, "FIFCTLR", 3),
    (0x16, "FIFINT0", 3),
    (0x18, "FIFINT1", 3),
    (0x1A, "FIFINT2", 3),
    (0x1C, "FIFPUPD", 3),
    (0x1E, "FIFBURNIN", 3),
    (0x20, "FIFPSR9", 3),
    (0x22, "FIFPSR10", 3),
    (0x24, "FIFPSR11", 3),
    (0x26, "FIFPSR12", 3),
    (0x28, "FIFRAMSLP", 3),
];

/// The 6230's pad table (05.50, its early initialisation's 24 `(address, value)` stores, in order): thirteen to this
/// block, six to the 2G body's PUP, five to its UIF.
const PAD_TABLE: [(u32, u16); 24] = [
    (0x0C30_6004, 0x2A00),
    (0x0C30_601C, 0x001A),
    (0x0C34_8202, 0x2000),
    (0x0C34_8206, 0x0082),
    (0x0C34_8212, 0xEF7D),
    (0x0C34_8214, 0xFFFE),
    (0x0C34_820E, 0xEE50),
    (0x0C34_8210, 0xC8C6),
    (0x0C34_843A, 0x3C40),
    (0x0C34_8402, 0xFF00),
    (0x0C34_840E, 0xFF00),
    (0x0C34_840A, 0x00FF),
    (0x0C34_8416, 0x00FF),
    (0x0C30_6000, 0x0453),
    (0x0C30_6002, 0x0002),
    (0x0C30_6004, 0x0A40),
    (0x0C30_6006, 0x0402),
    (0x0C30_6008, 0x0000),
    (0x0C30_600A, 0xFC00),
    (0x0C30_600C, 0x1000),
    (0x0C30_600E, 0x0001),
    (0x0C30_6022, 0x0000),
    (0x0C30_6024, 0x0000),
    (0x0C30_6026, 0x0000),
];

/// The pad table's stores to this block, as offsets and values.
fn stores_here() -> Vec<(u32, u16)> {
    PAD_TABLE
        .iter()
        .filter(|&&(addr, _)| (funcif::BASE..funcif::BASE + funcif::SIZE).contains(&addr))
        .map(|&(addr, v)| (addr - funcif::BASE, v))
        .collect()
}

/// The block after the pad table's stores.
fn after_the_pad_table(b: &mut Bench) -> Funcif {
    let mut d = Funcif::new();
    for (off, v) in stores_here() {
        b.wr32(&mut d, off, u32::from(v));
    }
    d
}

/// The firmware's helper that sets or clears pin `pin`'s control bit (05.50 `0x0CE768`): one read-modify-write. It
/// returns whether the bit was set.
fn set_control(b: &mut Bench, d: &mut Funcif, pin: usize, on: bool) -> bool {
    let f = PIN_CONTROL[pin].unwrap();
    let v = b.rd32(d, f.reg) as u16;
    let was = v & f.mask != 0;
    let v = if on { v | f.mask } else { v & !f.mask };
    b.wr32(d, f.reg, u32::from(v));
    was
}

/// The firmware's helper that sets pin `pin`'s function (05.50 `0x0CE7C6`): two read-modify-writes, the field
/// cleared, then `value & mask` or'd in. It returns the field as it was, in place.
fn set_function(b: &mut Bench, d: &mut Funcif, pin: usize, value: u16) -> u16 {
    let f = PIN_FUNCTION[pin].unwrap();
    let was = b.rd32(d, f.reg) as u16 & f.mask;
    let v = b.rd32(d, f.reg) as u16;
    b.wr32(d, f.reg, u32::from(v & !f.mask));
    let v = b.rd32(d, f.reg) as u16;
    b.wr32(d, f.reg, u32::from(v | (value & f.mask)));
    was
}

fn writes(d: &Funcif) -> u64 {
    d.n_wr.iter().sum()
}

/// The table is the tool's: each row is a register of that name, reading and writing as its code says, and `+0x14`
/// holds none. The window is the image's; the registers run one word past it.
#[test]
fn the_table_is_the_tools() {
    assert_tool_rows(&REGS, &TOOL_ROWS);
    assert!(REGS.slot(0x14).is_none());
    assert_eq!((funcif::BASE, funcif::SIZE, funcif::SPAN), (0x0C30_6000, 0x28, 0x2A));
    for n in 1..=12 {
        assert_eq!(REGS.name_at(funcif::fifpsr(n)), Some(format!("FIFPSR{n}").as_str()));
    }
}

/// The pin tables name only the tool's registers, each field inside its register once.
#[test]
fn the_pin_tables_name_the_tools_registers() {
    for f in PIN_CONTROL.iter().flatten() {
        assert_eq!((f.reg, f.mask.count_ones()), (FIFCTLR, 1));
    }
    let mut seen = Vec::new();
    for f in PIN_FUNCTION.iter().flatten() {
        assert!(TOOL_ROWS.iter().any(|&(off, ..)| off == f.reg));
        assert!(!seen.iter().any(|&(r, m): &(u32, u16)| r == f.reg && m & f.mask != 0));
        seen.push((f.reg, f.mask));
    }
    assert_eq!((PIN_CONTROL.iter().flatten().count(), seen.len()), (13, 16));
}

/// The 6230's pad table: its thirteen stores here all land, none refused, and read back as the last store to each
/// register left it (`FIFPSR3` is stored twice); the pins' functions follow.
#[test]
fn the_pad_tables_stores_land_and_read_back() {
    let here = stores_here();
    assert_eq!(here.len(), 13);
    let mut b = Bench::new("funcif-pads").strict();
    let mut d = after_the_pad_table(&mut b);
    assert_eq!(writes(&d), 13);
    for &(off, _) in &here {
        let last = here.iter().rev().find(|&&(o, _)| o == off).unwrap().1;
        assert_eq!(b.rd32(&mut d, off), u32::from(last), "+0x{off:02X}");
    }
    assert_eq!(d.latch(FIFPSR3), 0x0A40);
    assert_eq!(d.switched(FIFPSR3), 2);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    assert!(b.said().is_empty());
    // FIFPSR1 = 0x0453: pins 0, 2, 3 and 5 carry functions 3, 1, 1 and 1
    let f: Vec<_> = (0..8).map(|p| d.function(p).unwrap()).collect();
    assert_eq!(f, [3, 0, 1, 1, 0, 1, 0, 0]);
    assert_eq!((d.function(10), d.control(11)), (None, None));
}

/// The TX loop self-tests switch their two pads to general pins and back (05.50 `ST_TX_IDP_LOOP_TEST`, pins 2 and 3;
/// `ST_TX_IQ_DP_LOOP_TEST`, pins 4 and 5), eight stores out and seven back. Each switch shows in the pins' bits and
/// functions and in the writes that changed a register.
#[test]
fn the_tx_loop_tests_switch_their_pads_and_back() {
    for (pins, rfifr) in [([2, 3], 0x0000), ([4, 5], 0x0000), ([2, 3], 0x0031)] {
        let mut b = Bench::new("funcif-tx-loop").strict();
        let mut d = after_the_pad_table(&mut b);
        b.wr32(&mut d, FIFRFIFR, rfifr);
        let before = d.clone();
        let (w0, s0) = (writes(&d), d.n_switched);
        // out
        let saved = b.rd32(&mut d, FIFRFIFR);
        for bit in [0x20, 0x10] {
            let v = b.rd32(&mut d, FIFRFIFR);
            b.wr32(&mut d, FIFRFIFR, v & !bit);
        }
        let ctl = pins.map(|p| set_control(&mut b, &mut d, p, true));
        let fun = pins.map(|p| set_function(&mut b, &mut d, p, 0));
        assert_eq!(writes(&d) - w0, 8, "pins {pins:?}: stores out");
        for p in pins {
            assert_eq!(
                (d.control(p), d.function(p)),
                (Some(true), Some(0)),
                "pin {p} a general pin"
            );
        }
        assert_eq!(d.latch(FIFRFIFR), rfifr as u16 & !0x30);
        let switched = |d: &Funcif, off: u32| d.switched(off) - s0[(off / 2) as usize];
        assert_eq!(switched(&d, FIFCTLR), 2, "pins {pins:?}: their control bits");
        let carried = pins.iter().filter(|&&p| before.function(p) != Some(0)).count() as u64;
        assert_eq!(
            switched(&d, FIFPSR1),
            carried,
            "pins {pins:?}: the fields that carried a function"
        );
        assert_eq!(
            switched(&d, FIFRFIFR),
            u64::from(rfifr & 0x20 != 0) + u64::from(rfifr & 0x10 != 0)
        );
        // back
        let w1 = writes(&d);
        for (p, f) in pins.into_iter().zip(fun) {
            set_function(&mut b, &mut d, p, f);
        }
        for (p, c) in pins.into_iter().zip(ctl) {
            set_control(&mut b, &mut d, p, c);
        }
        b.wr32(&mut d, FIFRFIFR, saved);
        assert_eq!(writes(&d) - w1, 7, "pins {pins:?}: stores back");
        assert_eq!(d.reg, before.reg, "pins {pins:?}: every pad as it was");
        assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    }
}

/// The section round-trips (`funcif`: 21 latches and three counts each); the reset clears the latches, the counts
/// stay.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("funcif-section").strict();
    let mut d = after_the_pad_table(&mut b);
    let bytes = save(funcif::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 21 * 2 + 3 * 21 * 8);
    let mut back = Funcif::new();
    load(funcif::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!(
        (back.latch(FIFPSR1), back.n_wr, back.n_switched),
        (0, d.n_wr, d.n_switched)
    );
    let mut line = String::new();
    d.report(&mut line).unwrap();
    assert!(
        line.starts_with("funcif     PSR1=0x0453 PSR2=0x0002 PSR3=0x0A40"),
        "{line}"
    );
    assert!(line.ends_with("writes 13, switches 9\n"), "{line}");
}
