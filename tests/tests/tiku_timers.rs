// SPDX-License-Identifier: MPL-2.0

//! The 6230's timer table (`ngfxe-fw-mcu::tiku::chip`) against `ngfxe-ip-wd2`'s counters, on 03.14, 04.44 and 05.50.
//! Firmware trials, skipped without `NGFXE_FIRMWARES`. Every row is a timer or an RTC the crate places at that base,
//! with the crate's count and prescaler widths (a row's seventh word is its largest prescaler), at a rate the crate's
//! clock counts to within one count a second on the 6230's 2.34 GHz master base. Timer4, the tick, is in the older
//! line's table only. No firmware byte is kept.

use ngfxe_emu_core::Time;
use ngfxe_fw_mcu::tiku::chip;
use ngfxe_ip_wd2::{rtc, timer};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{self, Package, V03_14, V04_44, V05_50, ZIP};

/// The 6230's master base: 2.34 GHz (its board's clock graph).
const MASTER_HZ: u64 = 2_340_000_000;

/// One build: its package, and whether its table has Timer4.
struct Build {
    package: Package,
    tick_in_table: bool,
}

const BUILDS: [Build; 3] = [
    Build {
        package: V05_50,
        tick_in_table: false,
    },
    Build {
        package: V04_44,
        tick_in_table: true,
    },
    Build {
        package: V03_14,
        tick_in_table: true,
    },
];

/// A row's seventh word: the driver's largest prescaler.
fn largest_prescaler(img: &[u8], at: u32, k: usize) -> Option<u32> {
    let o = usize::try_from(at).ok()? + 32 * k + 24;
    Some(u32::from_le_bytes(img.get(o..o + 4)?.try_into().ok()?))
}

fn build(fw: &Corpus, b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let v = b.package.version;
    let (img, _) = tiku::decrypted(fw, &b.package)?;
    let table = chip::timers(&img).ok_or_else(|| fail(format!("{v}: no timer table")))?;
    let mut timers = 0;
    let mut rtcs = 0;
    for (k, row) in table.timers.iter().enumerate() {
        let base = row.base;
        let largest = largest_prescaler(&img, table.at, k).ok_or_else(|| fail("a row past the image"))?;
        // the crate's configuration at that base: its widths, and its clock in the table's unit
        let (cfg, per_unit, stated) = if (0..timer::TIMERS).any(|n| timer::base(n) == base) {
            timers += 1;
            (timer::config(MASTER_HZ, None), 1.0e6, "MHz")
        } else if (0..rtc::RTCS).any(|n| rtc::base(n) == base) {
            rtcs += 1;
            (rtc::config(MASTER_HZ, None), 1.0e3, "kHz")
        } else {
            return Err(fail(format!(
                "{v}: a timer row at {base:#010X}, which no counter of the crate is at"
            )));
        };
        let cfg = cfg.ok_or_else(|| fail("the clock on the master base"))?;
        c.eq(
            &format!("{v}: {base:#010X}: the count's width"),
            row.width(),
            u32::from(cfg.width),
        )?;
        c.eq(
            &format!("{v}: {base:#010X}: the largest prescaler is the prescaler's width"),
            largest,
            (1u32 << cfg.prescaler_bits) - 1,
        )?;
        let counts = cfg.clock.edges_by(Time::ZERO, Time(MASTER_HZ));
        let table_hz = f64::from(row.clock()) * per_unit;
        c.ok(
            &format!(
                "{v}: {base:#010X}: {counts} counts a second against the table's {} {stated}",
                row.clock()
            ),
            (counts as f64 - table_hz).abs() < 1.0 + table_hz * f64::from(f32::EPSILON),
        )?;
    }
    let tick = usize::from(b.tick_in_table);
    c.eq(
        &format!("{v}: timers and RTCs in the table"),
        (timers, rtcs),
        (4 + tick, 2),
    )?;
    c.eq(
        &format!("{v}: the tick in the table"),
        table.timers.iter().any(|t| t.base == timer::base(timer::TICK)),
        b.tick_in_table,
    )?;
    Ok(())
}

fn main() {
    let trials = BUILDS
        .iter()
        .map(|b| {
            trial::root_trial(
                &format!(
                    "tiku: the 6230's {} timer table is ngfxe-ip-wd2's counters",
                    b.package.version
                ),
                Root::Firmwares,
                &[ZIP],
                move |fw, c| build(fw, b, c),
            )
        })
        .collect();
    trial::run(trials);
}
