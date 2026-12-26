// SPDX-License-Identifier: MPL-2.0

//! What the phone's charging algorithm can observe of the scenario's cell — the count↔volt and count↔amp scales are the
//! ROM calibration's (0x300 is 4584 mV, 0x180 is 544 mA); charge integrates current over machine time and clamps at
//! empty and full; the terminal voltage is OCV + I × R; a cell restored part-charged integrates on exactly as the
//! original. A level-2 test: no machine.

use ngfxe_device_bench::round_trip;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{load, save};
use ngfxe_part_power::{Battery, BatteryConfig, BatteryWire, ChargeSwitch, battery, ichar_ma, vbat_mv, vbat_raw};

/// One tick per microsecond, arbitrary.
const TPS: u64 = 1_000_000;

fn pack(soc: u32) -> BatteryConfig {
    BatteryConfig {
        capacity_mah: 780,
        soc_permille: soc,
        r_int_mohm: 150,
        load_ma: 15,
    }
}

/// The scales read the firmware's way, the CV target and the "low" threshold as counts, the round trip and the rails.
#[test]
fn test_scales() {
    // The board's pinned VBAT and charger current, read the firmware's way.
    assert_eq!(vbat_mv(0x300), 4584);
    assert_eq!(ichar_ma(0x180), 544);
    assert_eq!(ichar_ma(0x004), 6);
    // The CV target and the "low" note's threshold, as counts.
    assert_eq!(vbat_raw(4180), 613);
    assert_eq!(vbat_raw(3730), 441);
    // Round trip within one count, and the rails.
    for raw in (0u32..=0x3FF).step_by(31) {
        let back = u32::from(vbat_raw(vbat_mv(raw as u16)));
        assert!(back + 1 >= raw && back <= raw + 1, "raw {raw} came back as {back}");
    }
    assert_eq!(vbat_raw(1000), 0);
    assert_eq!(vbat_raw(9000), 0x3FF);
}

/// The charge integrated and clamped, I × R on the OCV, and the curve monotonic.
#[test]
fn test_charge_and_voltage() {
    let mut b = Battery::new(&pack(500), TPS, 1000);
    assert_eq!(b.soc_permille(), 500);
    assert_eq!(b.ocv_mv(), 3820);

    // I × R: 544 mA through 150 mΩ is 81 mV on top of the OCV; drawn out, below it.
    assert_eq!(b.terminal_mv(544), 3820 + 81);
    assert_eq!(b.terminal_mv(-15), 3820 - 2);

    // 78 mA for one hour is 10 % of 780 mAh.
    b.advance(1000 + 3600 * TPS, 78);
    assert_eq!(b.soc_permille(), 600);
    assert_eq!(b.ocv_mv(), 3860);
    // Time that does not move changes nothing.
    b.advance(1000 + 3600 * TPS, 5000);
    assert_eq!(b.soc_permille(), 600);

    // Full clamps: a day at 1 A is not 3 Ah in a 780 mAh cell.
    b.advance(1000 + 27 * 3600 * TPS, 1000);
    assert_eq!(b.soc_permille(), 1000);
    assert_eq!(b.ocv_mv(), 4180);
    // ...and empty.
    b.advance(1000 + 60 * 3600 * TPS, -1000);
    assert_eq!(b.soc_permille(), 0);
    assert_eq!(b.ocv_mv(), 3_100);

    // The OCV is monotonic in the state of charge.
    let mut last = 0;
    for s in (0..=1000).step_by(25) {
        let q = BatteryConfig {
            capacity_mah: 780,
            soc_permille: s,
            ..BatteryConfig::default()
        };
        let v = Battery::new(&q, TPS, 0).ocv_mv();
        assert!(v >= last, "OCV {v} mV at {s} permille falls below {last}");
        last = v;
    }
}

/// A cell restored part-charged integrates on exactly as the original.
#[test]
fn test_state_roundtrip() {
    let mut a = Battery::new(&pack(500), TPS, 1000);
    let mut b = Battery::new(&pack(500), TPS, 1000);
    a.advance(1000 + 1234 * TPS, 544);
    round_trip("battery", &mut a, &mut b);
    a.advance(1000 + 2000 * TPS, -15);
    b.advance(1000 + 2000 * TPS, -15);
    assert_eq!(b.soc_permille(), a.soc_permille());
    assert_eq!(b.charge_q(), a.charge_q());
    assert_eq!(b.in_q(), a.in_q());
    assert_eq!(b.out_q(), a.out_q());
    assert_eq!(battery::STATE_VERSION, 1);
}

/// The section's layout, field by field: six build facts as `u64`, then the four `u64` of state — 80 bytes.
#[test]
fn the_section_is_laid_out_field_by_field() {
    let mut a = Battery::new(&pack(500), TPS, 1000);
    a.advance(1000 + 7 * TPS, 544);
    let s = save("battery", &mut a).unwrap();
    assert_eq!(s.len(), 80);
    let u64_at = |i: usize| u64::from_le_bytes(s[i * 8..i * 8 + 8].try_into().unwrap());
    let full = 780 * 3600 * TPS;
    assert_eq!(
        [u64_at(0), u64_at(1), u64_at(2), u64_at(3), u64_at(4), u64_at(5)],
        [780, 500, 150, 15, TPS, full]
    );
    assert_eq!(u64_at(6), full / 1000 * 500 + 544 * 7 * TPS);
    assert_eq!([u64_at(7), u64_at(8), u64_at(9)], [1000 + 7 * TPS, 544 * 7 * TPS, 0]);

    // A changed build fact refuses the section and changes nothing.
    let mut other = Battery::new(&pack(400), TPS, 1000);
    let before = other.clone();
    let e = load("battery", &mut other, &s).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(
        e.why,
        "battery: the charge the pack started at (--battery) is 500 (0x1F4) in the snapshot and 400 (0x190) in this \
         machine"
    );
    assert_eq!(other, before);
}

/// The runner's wire: the averaged current integrates, the instantaneous one reads; the phone draws only while on;
/// every channel but VBAT reads what is stored.
#[test]
fn the_wire_integrates_and_reads() {
    let w = BatteryWire::new(0x180, 15);
    assert_eq!(w.charger_ma, 544);
    let on_half = ChargeSwitch {
        closed: true,
        avg_q8: 128,
        powered_on: true,
    };
    assert_eq!(w.ma(on_half, true), 544 - 15);
    assert_eq!(w.ma(on_half, false), 272 - 15);
    let off = ChargeSwitch {
        closed: false,
        avg_q8: 0,
        powered_on: false,
    };
    assert_eq!((w.ma(off, true), w.ma(off, false)), (0, 0));

    let mut cell = Battery::new(&pack(500), TPS, 0);
    let got = w.adc(&mut cell, 3600 * TPS, 12, 12, 0x155, on_half);
    // one hour at 257 mA averaged: 500 permille + 257/780 of the capacity
    assert_eq!(cell.soc_permille(), 829);
    assert_eq!(got, vbat_raw(cell.terminal_mv(529)));
    assert_eq!(w.adc(&mut cell, 7200 * TPS, 1, 12, 0x155, on_half), 0x155);
    assert_eq!(cell.last(), 3600 * TPS, "a channel other than VBAT does not integrate");
    w.on_charge(&mut cell, 7200 * TPS, off);
    assert_eq!(cell.last(), 7200 * TPS);
    assert_eq!(cell.soc_permille(), 829);
}
