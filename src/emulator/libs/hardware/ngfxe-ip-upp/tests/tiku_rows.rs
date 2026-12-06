// SPDX-License-Identifier: MPL-2.0

//! TIKU's 2G body on the UPP's blocks where no revision is needed: PUP's, ACCIF's and LEAD3 MMI's windows are TIKU's
//! register for register (Nokia's register tool, its device "TikuEdge v1.1"), so the UPP's models answer every row of
//! TIKU's.

mod support;

use ngfxe_emu_bus::Slot;
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_upp::fixture::wiring;
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use ngfxe_ip_upp::pup::{self, Pup};
use support::bench;

// --- PUP -------------------------------------------------------------------------------------------------------------

/// TIKU's PUP as the register tool lists it (`+0x00` … `+0x32`).
const PUP_ROWS: [(u32, &str); 26] = [
    (0x00, "PUPCR"),
    (0x02, "PUPGENIOPSR1"),
    (0x04, "PUPGENIOPCR1"),
    (0x06, "PUPGENIOPSR2"),
    (0x08, "PUPGENIOPCR2"),
    (0x0A, "PUPGENIOPSTR1"),
    (0x0C, "PUPGENIOPSTR2"),
    (0x0E, "PUPGENIODCR1"),
    (0x10, "PUPGENIODCR2"),
    (0x12, "PUPGENIOPUPDR1"),
    (0x14, "PUPGENIOPUPDR2"),
    (0x16, "PUPGENIOESR"),
    (0x18, "PUPGENIOPISR1"),
    (0x1A, "PUPGENIOPISR2"),
    (0x1C, "PUPMBUSUSARTCR2"),
    (0x1E, "PUPMBUSUSARTSR"),
    (0x20, "PUPMBUSUSARTCR1"),
    (0x22, "PUPMBUSUSARTDR"),
    (0x24, "PUPGENIOUSARTCR2"),
    (0x26, "PUPGENIOUSARTSR"),
    (0x28, "PUPGENIOUSARTCR1"),
    (0x2A, "PUPGENIOUSARTDR"),
    (0x2C, "PUPGENIOPSR3"),
    (0x2E, "PUPGENIOPCR3"),
    (0x30, "PUPGENIOPSTR3"),
    (0x32, "PUPGENIODCR3"),
];

/// The five registers past the tool's last row the 6230 uses, named nowhere (`+0x34` … `+0x44`): on the UPP node the
/// accessory line's engine's when an accessory is fitted (`accline`), here PUP's stores.
const PUP_PAST: [u32; 5] = [0x34, 0x36, 0x3C, 0x3E, 0x44];

/// PUP answers TIKU's rows, by the tool's names, and the five past them as stores; the 6230's pad writes (05.50's
/// early initialisation: `PSR1`, `PSR2`, `PUPDR1`, `PUPDR2`, `DCR1`, `DCR2`) answer and hold.
#[test]
fn pup_answers_tikus_rows() {
    let mut b = bench("tiku-pup").strict().masked();
    let mut p = Pup::new();
    for &(off, name) in &PUP_ROWS {
        let Some(Slot::Reg(s)) = pup::REGS.slot(off) else {
            panic!("+0x{off:02X} {name} is not PUP's")
        };
        assert_eq!(s.name, name, "+0x{off:02X}");
        b.rd16(&mut p, off);
        b.wr16(&mut p, off, 0);
    }
    for (k, &off) in PUP_PAST.iter().enumerate() {
        b.wr16(&mut p, off, 0x5A00 | k as u32);
        assert_eq!(b.rd16(&mut p, off), 0x5A00 | k as u32, "+0x{off:02X} a store");
    }
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));

    let mut p = Pup::new();
    let pads = [
        (0x02, 0x2000),
        (0x06, 0x0082),
        (0x12, 0xEF7D),
        (0x14, 0xFFFE),
        (0x0E, 0xEE50),
        (0x10, 0xC8C6),
    ];
    for &(off, v) in &pads {
        b.wr16(&mut p, off, v);
    }
    for &(off, v) in &pads[2..] {
        assert_eq!(b.rd16(&mut p, off), v, "+0x{off:02X}");
    }
    assert_eq!(b.rd16(&mut p, 0x02) & 0x2000, 0x2000, "PSR1 sets its output");
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

// --- ACCIF -----------------------------------------------------------------------------------------------------------

/// TIKU's ACCIF as the register tool lists it: `(offset, name, read-only)`.
const ACCIF_ROWS: [(u32, &str, bool); 71] = [
    (0x00, "ACCIFFTXR", false),
    (0x02, "ACCIFFRXR", true),
    (0x04, "ACCIFFSSR", false),
    (0x06, "ACCIFFSCR", false),
    (0x08, "ACCIFFBRSR", false),
    (0x0A, "ACCIFPECR", false),
    (0x0C, "ACCIFFSR", false),
    (0x0E, "ACCIFIRRXR", true),
    (0x10, "ACCIFIRCSR", false),
    (0x12, "ACCIFIRCCR", false),
    (0x14, "ACCIFIRUSR", false),
    (0x16, "ACCIFIRSVR", false),
    (0x18, "ACCIFIRBRSR", false),
    (0x1A, "ACCIFIRDTXWR", false),
    (0x1C, "ACCIFIRDRXWR", false),
    (0x1E, "ACCIFIRMTXWR", false),
    (0x20, "ACCIFIRMRXWR", false),
    (0x22, "ACCIFMTX1R", false),
    (0x24, "ACCIFMTX2R", false),
    (0x26, "ACCIFIRHMRR", false),
    (0x28, "ACCIFIRHSR", false),
    (0x2A, "ACCIFIRHAACR", false),
    (0x2C, "ACCIFIRTXPR", false),
    (0x2E, "ACCIFFIRRXR", true),
    (0x30, "ACCIFFIRSVR", false),
    (0x32, "ACCIFFIRTXWR", false),
    (0x34, "ACCIFFIRTXFR", false),
    (0x36, "ACCIFFIRSSR", false),
    (0x38, "ACCIFFIRSCR", false),
    (0x3A, "ACCIFCSR", false),
    (0x3C, "ACCIFCCR", false),
    (0x3E, "ACCIFFCR", false),
    (0x40, "ACCIFNTITXR", false),
    (0x42, "ACCIFNTIRXR", true),
    (0x44, "ACCIFNTIMSR", false),
    (0x46, "ACCIFMRX1R", true),
    (0x48, "ACCIFMRX2R", true),
    (0x4A, "ACCIFIRFER", false),
    (0x4C, "ACCIFFIRTXMCR", false),
    (0x4E, "ACCIFFIRTXPR", false),
    (0x50, "ACCIFFIRSR", true),
    (0x52, "ACCIFFIRRCCR", false),
    (0x54, "ACCIFRBTXR", false),
    (0x56, "ACCIFRBRXR", true),
    (0x58, "ACCIFRBTXDCWR", false),
    (0x5A, "ACCIFRBTXICWR", false),
    (0x5C, "ACCIFRBTXCR", true),
    (0x5E, "ACCIFRBRXDCWR", false),
    (0x60, "ACCIFRBRXICWR", false),
    (0x62, "ACCIFRBRXCR", true),
    (0x64, "ACCIFIRSR", true),
    (0x66, "ACCIFFIRCWR", true),
    (0x68, "ACCIFFIRDR", true),
    (0x6A, "ACCIFRBCSR", false),
    (0x6C, "ACCIFRBCCR", false),
    (0x6E, "ACCIFLTXR", false),
    (0x70, "ACCIFLRXR", true),
    (0x72, "ACCIFLSSR", false),
    (0x74, "ACCIFLSCR", false),
    (0x76, "ACCIFLBRSR", false),
    (0x78, "ACCIFLSR", true),
    (0x7A, "ACCIFLRBTXR", false),
    (0x7C, "ACCIFLRBRXR", true),
    (0x7E, "ACCIFLRBTXDCWR", false),
    (0x80, "ACCIFLRBTXICWR", false),
    (0x82, "ACCIFLRBTXCR", true),
    (0x84, "ACCIFLRBRXDCWR", false),
    (0x86, "ACCIFLRBRXICWR", false),
    (0x88, "ACCIFLRBRXCR", true),
    (0x8A, "ACCIFLRBCSR", true),
    (0x8C, "ACCIFLRBCCR", true),
];

fn accif_row(name: &str) -> u32 {
    ACCIF_ROWS
        .iter()
        .find(|r| r.1 == name)
        .map(|r| r.0)
        .unwrap_or_else(|| panic!("{name} is not a row"))
}

/// ACCIF answers TIKU's 71 rows at its 71 cells, nothing refused; the fast infrared's and the third port's names are
/// the tool's offsets; the set/clear pairs the tool names (the fast infrared's, the third port's and its ring's)
/// behave as pairs.
#[test]
fn accif_answers_tikus_rows() {
    let mut b = bench("tiku-accif").strict().masked();
    let mut a = Accif::new(&wiring::accif(26_000_000));
    assert_eq!(ACCIF_ROWS.len(), accif::NREGS);
    for (k, &(off, name, ro)) in ACCIF_ROWS.iter().enumerate() {
        assert_eq!(off, 2 * k as u32, "{name}: one row a cell, in order");
        b.rd16(&mut a, off);
        if !ro {
            b.wr16(&mut a, off, 0);
        }
    }
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    for (name, off) in [
        ("ACCIFFIRRXR", accif::FIRRXR),
        ("ACCIFFIRSVR", accif::FIRSVR),
        ("ACCIFFIRTXWR", accif::FIRTXWR),
        ("ACCIFFIRTXFR", accif::FIRTXFR),
        ("ACCIFFIRSSR", accif::FIRSSR),
        ("ACCIFFIRSCR", accif::FIRSCR),
        ("ACCIFFIRTXMCR", accif::FIRTXMCR),
        ("ACCIFFIRTXPR", accif::FIRTXPR),
        ("ACCIFFIRSR", accif::FIRSR),
        ("ACCIFFIRRCCR", accif::FIRRCCR),
        ("ACCIFFIRCWR", accif::FIRCWR),
        ("ACCIFFIRDR", accif::FIRDR),
        ("ACCIFLTXR", accif::LTXR),
        ("ACCIFLRXR", accif::LRXR),
        ("ACCIFLSSR", accif::LSSR),
        ("ACCIFLSCR", accif::LSCR),
        ("ACCIFLBRSR", accif::LBRSR),
        ("ACCIFLSR", accif::LSR),
        ("ACCIFLRBTXR", accif::LRBTXR),
        ("ACCIFLRBRXR", accif::LRBRXR),
        ("ACCIFLRBTXDCWR", accif::LRBTXDCWR),
        ("ACCIFLRBTXICWR", accif::LRBTXICWR),
        ("ACCIFLRBTXCR", accif::LRBTXCR),
        ("ACCIFLRBRXDCWR", accif::LRBRXDCWR),
        ("ACCIFLRBRXICWR", accif::LRBRXICWR),
        ("ACCIFLRBRXCR", accif::LRBRXCR),
        ("ACCIFLRBCSR", accif::LRBCSR),
        ("ACCIFLRBCCR", accif::LRBCCR),
        ("ACCIFFTXR", accif::FTXR),
        ("ACCIFRBTXR", accif::RBTXR),
        ("ACCIFRBCSR", accif::RBCSR),
    ] {
        assert_eq!(accif_row(name), off, "{name}");
    }
    for (set, clr) in [
        ("ACCIFFIRSSR", "ACCIFFIRSCR"),
        ("ACCIFLSSR", "ACCIFLSCR"),
        ("ACCIFLRBCSR", "ACCIFLRBCCR"),
    ] {
        let (s, c) = (accif_row(set), accif_row(clr));
        b.wr16(&mut a, c, 0xFFFF);
        b.wr16(&mut a, s, 0x00F0);
        b.wr16(&mut a, c, 0x0030);
        assert_eq!(
            (b.rd16(&mut a, s), b.rd16(&mut a, c)),
            (0x00C0, 0xFF3F),
            "{set}/{clr}: a pair"
        );
    }
}

// --- LEAD3 MMI -------------------------------------------------------------------------------------------------------

/// TIKU's LEAD3 MMI as the register tool lists it, once on each DSP's page (`0x0C302000`, `0x0C342000`).
const MMI_ROWS: [(u32, &str); 6] = [
    (0x02, "MMI_CR"),
    (0x04, "MMI_BSR"),
    (0x06, "MMI_ACR0"),
    (0x08, "MMI_ACR1"),
    (0x0A, "MMI_ACR2"),
    (0x0C, "MMI_ACR3"),
];

/// LEAD3 MMI's two rows are two instances: each answers the tool's six names (`MMI_BSR` the model's read-only zero,
/// which the tool marks read-write \[U\]), each keeps its own words, and each saves its own section.
#[test]
fn lead3mmi_two_rows_apart() {
    let mut b = bench("tiku-lead3mmi").strict().masked();
    let (mut c, mut d) = (Lead3Mmi::new(), Lead3Mmi::new());
    for &(off, name) in &MMI_ROWS {
        assert_eq!(lead3mmi::REGS.name_at(off), Some(name), "+0x{off:02X}");
    }
    for (m, k) in [(&mut c, 1u32), (&mut d, 2)] {
        b.wr16(m, 0x02, 0x0100 * k);
        b.wr16(m, 0x06, 0x0002 * (k - 1));
        b.wr16(m, 0x0A, 0x0010 * k);
        b.wr16(m, 0x0C, 0x0020 * k);
    }
    assert_eq!(
        [0x02, 0x04, 0x06, 0x0A, 0x0C].map(|o| b.rd16(&mut c, o)),
        [0x0100, 0, 0x0000, 0x0010, 0x0020]
    );
    assert_eq!(
        [0x02, 0x04, 0x06, 0x0A, 0x0C].map(|o| b.rd16(&mut d, o)),
        [0x0200, 0, 0x0002, 0x0020, 0x0040]
    );
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    let name = lead3mmi::SECTION.name;
    let (bc, bd) = (save(name, &mut c).unwrap(), save(name, &mut d).unwrap());
    assert_ne!(bc, bd);
    let mut back = Lead3Mmi::new();
    load(name, &mut back, &bd).unwrap();
    assert_eq!(back, d);
}
