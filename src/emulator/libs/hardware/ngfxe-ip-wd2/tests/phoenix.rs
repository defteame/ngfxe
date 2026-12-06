// SPDX-License-Identifier: MPL-2.0

//! The blocks' register tables against Nokia's register database, whose rows for the TIKU EDGE device are restated
//! here as data (offset, name, access), and their windows against the 6230 image's register-block table. Every row is
//! a register at its offset with its name, readable and writable as the row says. Nothing else is in the window but
//! CCP's `+0x3C`, which the firmware uses and the database does not name.

use ngfxe_emu_bus::{RegTable, Slot};
use ngfxe_ip_wd2::{ccp, dif, gpio, mmc, rtc, timer};

/// A row's access: read-write, read-only, write-only.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Acc {
    Rw,
    R,
    W,
}

use Acc::{R, Rw, W};

/// The counter's rows: Timer0–4 and RTC0/RTC1 alike.
const COUNTER: &[(u32, &str, Acc)] = &[
    (0x00, "ID", Rw),
    (0x04, "MODE", Rw),
    (0x08, "STATE", Rw),
    (0x0C, "PRESCALER", Rw),
    (0x10, "COUNT", Rw),
    (0x14, "DELTA", W),
    (0x18, "PERIOD", Rw),
];

/// A GPIO bank's rows.
const GPIO: &[(u32, &str, Acc)] = &[
    (0x00, "ID", Rw),
    (0x04, "DATAIN", R),
    (0x08, "DATAOUT", Rw),
    (0x0C, "DATASET", W),
    (0x10, "DATACLEAR", W),
    (0x14, "DATADIR", Rw),
    (0x18, "PWRDNCTRL", Rw),
];

/// MMC's rows.
const MMC: &[(u32, &str, Acc)] = &[
    (0x00, "ID", Rw),
    (0x04, "CONTROL", Rw),
    (0x08, "DATABLOCKSIZE", Rw),
    (0x0C, "BUSYTIMEOUT", Rw),
    (0x10, "DATATIMEOUT", Rw),
    (0x14, "RESPONSETIMEOUT", Rw),
    (0x18, "STATUS", Rw),
    (0x1C, "COMMAND", Rw),
    (0x20, "ARGUMENT", Rw),
    (0x24, "DATA", Rw),
];

/// CCP's rows, and the register at `+0x3C` the database does not name.
const CCP: &[(u32, &str, Acc)] = &[
    (0x00, "LNR", Rw),
    (0x04, "CLR", Rw),
    (0x08, "FSCMR", Rw),
    (0x0C, "FSCLR", Rw),
    (0x10, "FECMR", Rw),
    (0x14, "FECLR", Rw),
    (0x18, "LSCMR", Rw),
    (0x1C, "LSCLR", Rw),
    (0x20, "LECMR", Rw),
    (0x24, "LECLR", Rw),
    (0x28, "CR", Rw),
    (0x2C, "FIFODATAR", R),
    (0x30, "STATUSR", R),
    (0x34, "STATUSMASKR", Rw),
    (0x38, "BUSCLKENR", Rw),
    (0x3C, "R3C", Rw),
];

/// DIF's rows.
const DIF: &[(u32, &str, Acc)] = &[(0x00, "INIT1", Rw), (0x04, "INIT2", Rw), (0x08, "FIFO", Rw)];

/// `table` holds exactly `rows` within `span` bytes.
fn holds<T>(table: &RegTable<T>, rows: &[(u32, &str, Acc)], span: u32) {
    for off in (0..span).step_by(2) {
        let row = rows.iter().find(|r| r.0 == off);
        match (table.slot(off), row) {
            (Some(Slot::Reg(r)), Some(&(_, name, acc))) => {
                assert_eq!(r.name, name, "{}: +{off:#04X}", table.name);
                let got = match (r.read.is_some(), r.write.is_some()) {
                    (true, true) => Rw,
                    (true, false) => R,
                    (false, true) => W,
                    (false, false) => panic!("{}: {name} neither reads nor writes", table.name),
                };
                assert_eq!(got, acc, "{}: {name}'s access", table.name);
            }
            (None, None) => {}
            (s, r) => panic!("{}: +{off:#04X}: the table's {s:?} against the row {r:?}", table.name),
        }
    }
    assert!(table.slot(span).is_none(), "{}: nothing past the window", table.name);
}

#[test]
fn the_tables_are_the_databases_rows() {
    holds(&timer::REGS, COUNTER, timer::SPAN);
    holds(&gpio::REGS, GPIO, gpio::SPAN);
    holds(&mmc::REGS, MMC, mmc::SPAN);
    holds(&ccp::REGS, CCP, ccp::SPAN);
    holds(&dif::REGS, DIF, dif::SPAN);
}

#[test]
fn the_windows_are_the_images_block_table() {
    // base, extent: the 6230 image's register-block table (05.50)
    let mut blocks = vec![];
    blocks.extend((0..timer::TIMERS).map(|n| (timer::base(n), timer::SPAN)));
    blocks.extend((0..rtc::RTCS).map(|n| (rtc::base(n), timer::SPAN)));
    blocks.extend((0..gpio::BANKS).map(|n| (gpio::base(n), gpio::SPAN)));
    blocks.extend([(mmc::BASE, mmc::SPAN), (ccp::BASE, ccp::SPAN), (dif::BASE, dif::SPAN)]);
    assert_eq!(
        blocks,
        [
            (0x0C3C_0000, 0x1C),
            (0x0C3C_0020, 0x1C),
            (0x0C3C_0040, 0x1C),
            (0x0C3C_0060, 0x1C),
            (0x0C3C_0080, 0x1C),
            (0x0C3C_5000, 0x1C),
            (0x0C3C_5020, 0x1C),
            (0x0C3C_7000, 0x1C),
            (0x0C3C_7020, 0x1C),
            (0x0C3C_8000, 0x28),
            (0x0C3C_A000, 0x40),
            (0x0C3C_B000, 0x0C),
        ]
    );
}
