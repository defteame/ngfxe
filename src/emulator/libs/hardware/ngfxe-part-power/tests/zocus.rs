// SPDX-License-Identifier: MPL-2.0

//! The battery-current gauge as the 6230's 05.50 drives it: its two accessors over the driver's table (a handle
//! `register << 16 | mask`; a read masked and shifted down, a write read-modify-written, a write to `0x17` preceded by
//! its byte lane in `0x16`), and the sequences its callers make — a measurement's set-up and start, the counter's
//! restart, the period, the trim — each answered; the computation's three checks passed and the battery's current
//! computed back from the counters; the section's round trip. Then the part where its board wires the interrupt, as the
//! 7610's cellular software drives it: the periods, the status cleared by a 1, the mask, the interrupt's level, the
//! periods' section. A level-2 test: no machine.

use ngfxe_emu_state::{load, save};
use ngfxe_part_power::zocus::{NEVER, PERIOD_END, Period, REGS, ROWS, SLEEP_HZ, TICKS_PER_UNIT, ZERO_POINT, reg};
use ngfxe_part_power::{Zocus, ZocusConfig, zocus};

/// The driver's read accessor (`0x2B34`): the register's bits under the mask, shifted down to bit 0.
fn read(z: &mut Zocus, handle: u32) -> u16 {
    let (r, mask) = ((handle >> 16) as u8, handle as u16);
    let mut v = z.read(r, 0) & mask;
    let mut m = mask;
    while m & 1 == 0 {
        v >>= 1;
        m >>= 1;
    }
    v
}

/// The driver's write accessor (`0x2B6E`): the value shifted up to the mask, merged into the register as read, the
/// byte lane written first for register `0x17`.
fn write(z: &mut Zocus, handle: u32, value: u16) {
    let (r, mask) = ((handle >> 16) as u8, handle as u16);
    let (mut v, mut m) = (value, mask);
    while m & 1 == 0 {
        v <<= 1;
        m >>= 1;
    }
    let merged = (v & mask) | (z.read(r, 0) & !mask);
    if r == reg::TRIM {
        z.write(reg::LANE, if mask & 0xFF != 0 { 1 } else { 2 });
    }
    z.write(r, merged);
}

/// A gauge whose identity reads the 7610's value, its interrupt not wired.
const THE_7610_S_IDENTITY: ZocusConfig = ZocusConfig {
    device: 4,
    id: 0x0400,
    interrupt: false,
};

/// The 7610's gauge: its identity, its interrupt wired.
const WIRED: ZocusConfig = ZocusConfig {
    device: 4,
    id: 0x0400,
    interrupt: true,
};

/// The handles 05.50's callers load \[C:fw\].
const SETUP_BIT: u32 = 0x0001_0040;
const START_BIT: u32 = 0x0002_0040;
const ENABLE_BIT: u32 = 0x0005_0004;
const PERIOD: u32 = 0x000D_00FF;
const COUNT: u32 = 0x000E_FFFF;
const REFERENCE: u32 = 0x000F_FFFF;
const SAMPLES: u32 = 0x0015_FFFF;
const TRIM_HIGH: u32 = 0x0017_FF00;

/// The driver's table as read in the image: ten registers, their widths and their accesses.
#[test]
fn the_table_is_the_drivers() {
    let rows: Vec<(usize, u8, bool)> = ROWS
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.map(|r| (i, r.width, r.writable)))
        .collect();
    assert_eq!(
        rows,
        [
            (0x00, 16, false),
            (0x01, 16, true),
            (0x02, 16, true),
            (0x05, 16, true),
            (0x0D, 8, true),
            (0x0E, 16, false),
            (0x0F, 16, false),
            (0x15, 16, false),
            (0x16, 16, true),
            (0x17, 16, true),
        ]
    );
    assert_eq!(REGS, 0x18);
}

/// A measurement's set-up (`0xC0596`): bit 6 of `0x01` written 1, bit 6 of `0x02` written 0; then (`0xC09C0`) `0x01`'s
/// bit read back — 1, so the start, not the failure path — and bit 6 of `0x02` written 1.
#[test]
fn a_measurement_is_set_up_and_started() {
    let mut z = Zocus::new(4);
    // what the run read before the part: zero, the failure path
    assert_eq!(read(&mut z, SETUP_BIT), 0);
    write(&mut z, SETUP_BIT, 1);
    write(&mut z, START_BIT, 0);
    assert_eq!(read(&mut z, SETUP_BIT), 1);
    write(&mut z, START_BIT, 1);
    assert_eq!(read(&mut z, START_BIT), 1);
    assert_eq!(z.read(reg::STATUS, 0), 0x0040);
}

/// The counter's restart (`0xBF584`, `0xC05E2`): its enable read, cleared and set; read back 1.
#[test]
fn the_counter_restarts() {
    let mut z = Zocus::new(4);
    assert_eq!(read(&mut z, ENABLE_BIT), 0);
    write(&mut z, ENABLE_BIT, 0);
    write(&mut z, ENABLE_BIT, 1);
    assert_eq!(read(&mut z, ENABLE_BIT), 1);
    // the other bits of the register untouched
    write(&mut z, 0x0005_FFFF, 0x1234);
    write(&mut z, ENABLE_BIT, 0);
    assert_eq!(z.read(reg::ENABLE, 0), 0x1230);
}

/// The period (`0xBF50E`): 1000 ms is 19 units of 50 less one, written and read back; the register is 8 bits wide.
#[test]
fn the_period_reads_back() {
    let mut z = Zocus::new(4);
    let units = |ms: u32| -> u16 { ((ms + 25) / 50).saturating_sub(1).min(0xFF) as u16 };
    write(&mut z, PERIOD, units(1000));
    assert_eq!(read(&mut z, PERIOD), 19);
    z.write(reg::PERIOD, 0x1FF);
    assert_eq!(z.read(reg::PERIOD, 0), 0xFF);
}

/// The trim (`0xBF574`): `0x17`'s high byte written — its lane, 2, in `0x16` first — and read back.
#[test]
fn the_trim_reads_back_its_high_byte() {
    let mut z = Zocus::new(4);
    write(&mut z, TRIM_HIGH, 0xA5);
    assert_eq!(read(&mut z, TRIM_HIGH), 0xA5);
    assert_eq!(z.read(reg::LANE, 0), 2);
    assert_eq!(z.read(reg::TRIM, 0), 0xA500);
}

/// The computation (`0xBF404`) as the driver makes it: the accumulated current in mA, and one unit's; `None` where it
/// answers an error (`0x15` zero, `0x0F` outside `0x449..0xA6F`, `0x0E` zero or past `0xFFFF − 0x0F`).
fn computed(z: &mut Zocus, ma: i32) -> Option<(i32, i32)> {
    let get = |z: &mut Zocus, r| z.read(r, ma);
    let (count, reference) = (get(z, reg::COUNT), get(z, reg::REFERENCE));
    let (samples, period) = (get(z, reg::SAMPLES), get(z, reg::PERIOD));
    if samples == 0
        || !(0x449..0xA6F).contains(&reference)
        || count == 0
        || u32::from(count) > 0xFFFF - u32::from(reference)
    {
        return None;
    }
    let round = |x: f64| if x > 0.0 { (x + 0.5) as i32 } else { (x - 0.5) as i32 };
    let n = f64::from((u32::from(period) + 1) * u32::from(reference));
    let long = (f64::from(count) - f64::from(0x7FFF)) * 1100.0 / n - 1100.0 / 1024.0;
    let short = (f64::from(samples) / f64::from(reference) - 0.5) * 2200.0 - 1100.0 / 1024.0;
    Some((round(long), round(short)))
}

/// The counters pass the computation's checks and give it back the battery's current, out of the battery and into it,
/// whatever the period; one unit's count is coarser, a count in 1.3 mA.
#[test]
fn the_driver_computes_the_current_the_battery_has() {
    let mut z = Zocus::new(4);
    for units in [1u16, 20] {
        write(&mut z, PERIOD, units - 1);
        for ma in [0, 1, 15, 250, 900, -1, -54, -543] {
            let (long, short) = computed(&mut z, ma).expect("no error");
            assert_eq!(long, ma, "over {units} unit(s)");
            assert!((short - ma).abs() <= 2, "{short} of {ma} from one unit");
        }
    }
    // past its range it stays inside what the driver takes
    for ma in [5000, -5000] {
        assert!(computed(&mut z, ma).is_some());
    }
    assert_eq!(read(&mut z, REFERENCE), TICKS_PER_UNIT);
    assert!(read(&mut z, COUNT) > ZERO_POINT, "the gauge's own offset");
    assert!(read(&mut z, SAMPLES) >= TICKS_PER_UNIT / 2);
}

/// A write to a read-only register is dropped and counted; a register with no row reads 0 and drops writes, counted.
#[test]
fn read_only_and_unknown_registers() {
    let mut z = Zocus::new(4);
    z.write(reg::COUNT, 0x1234);
    z.write(0x00, 0x5555);
    assert_ne!(z.read(reg::COUNT, 0), 0x1234);
    assert_eq!((z.read(0x00, 0), z.refused()), (0, 2));
    z.write(0x03, 7);
    z.write(0x1F, 7);
    assert_eq!((z.read(0x03, 0), z.read(0x18, 0), z.unknown()), (0, 0, 4));
    assert_eq!(z.device(), 4);
    let mut line = String::new();
    z.report(&mut line).unwrap();
    assert!(line.starts_with("zocus: device 4 "), "{line}");
}

/// A reset clears the registers; the state saves and loads to the same model, its device compared.
#[test]
fn reset_and_the_section() {
    let mut z = Zocus::new(4);
    write(&mut z, SETUP_BIT, 1);
    write(&mut z, PERIOD, 19);
    let bytes = save("zocus", &mut z).unwrap();
    // the device (a build fact, as a u64), the 24 registers, the four counts
    assert_eq!(bytes.len(), 8 + 24 * 2 + 4 * 8);
    assert_eq!(u64::from_le_bytes(bytes[..8].try_into().unwrap()), 4);
    assert_eq!(&bytes[8 + 2 * 0x0D..8 + 2 * 0x0D + 2], &[19u8, 0][..]);
    let mut back = Zocus::new(4);
    load("zocus", &mut back, &bytes).unwrap();
    assert_eq!(back, z);
    assert_eq!(save("zocus", &mut back).unwrap(), bytes);
    let mut other = Zocus::new(5);
    assert!(load("zocus", &mut other, &bytes).is_err());
    z.reset();
    assert_eq!((read(&mut z, SETUP_BIT), read(&mut z, PERIOD)), (0, 0));
    assert_eq!(zocus::STATE_VERSION, 1);
}

/// The identity, register `0x00`, reads what the board configures and nothing else: 0 where the board's software never
/// reads it (the 6230's, `Zocus::new`), the 7610's value where its driver tests the high byte (`(r & 0xFF00) == 0x400`);
/// a write to it is refused; the section is the same bytes whatever the id, so a board that reads 0 saves as before.
#[test]
fn the_identity_is_the_board_s() {
    let mut plain = Zocus::new(4);
    assert_eq!((plain.read(reg::ID, 0), plain.id()), (0, 0));
    let mut z = Zocus::build(&THE_7610_S_IDENTITY);
    assert_eq!((z.device(), z.id()), (4, 0x0400));
    assert_eq!(z.read(reg::ID, 0) & 0xFF00, 0x0400);
    z.write(reg::ID, 0);
    assert_eq!((z.read(reg::ID, 0), z.refused()), (0x0400, 1));
    // the 7610's driver's write-and-read test of the period register, 0x55 then 0xAA under the mask 0xFF
    for v in [0x55, 0xAA] {
        z.write(reg::PERIOD, v);
        assert_eq!(z.read(reg::PERIOD, 0), v);
    }
    z.write(reg::PERIOD, 0);
    let a = save("zocus", &mut z).unwrap();
    let mut b = Zocus::new(4);
    b.read(reg::ID, 0);
    b.read(reg::ID, 0);
    b.write(reg::ID, 0);
    b.read(reg::PERIOD, 0);
    b.read(reg::PERIOD, 0);
    b.write(reg::PERIOD, 0x55);
    b.write(reg::PERIOD, 0xAA);
    b.write(reg::PERIOD, 0);
    assert_eq!(save("zocus", &mut b).unwrap(), a, "the id is no part of the section");
    let mut back = Zocus::build(&THE_7610_S_IDENTITY);
    load("zocus", &mut back, &a).unwrap();
    assert_eq!(back.read(reg::ID, 0), 0x0400, "a load keeps the board's id");
}

/// Node ticks a second in these tests: the UPP's 26 MHz.
const HZ: u64 = 26_000_000;

/// A gauge without its interrupt wired keeps the plain register file whatever is written: the status reads back its
/// 1, the counter's enable starts nothing, the interrupt stays low.
#[test]
fn without_the_pin_the_file_is_plain() {
    let mut z = Zocus::new(4);
    assert!(!z.wired());
    write(&mut z, SETUP_BIT, 1);
    write(&mut z, START_BIT, 0);
    write(&mut z, ENABLE_BIT, 1);
    assert_eq!(
        (z.read(reg::STATUS, 0), z.take_started(), z.interrupt()),
        (0x0040, false, false)
    );
    z.write(reg::STATUS, 0x0040);
    assert_eq!(z.read(reg::STATUS, 0), 0x0040, "a 1 written is kept, not cleared");
}

/// The 7610's driver's start (`0x529A4BA8`): the status's bit 6 cleared by a 1, the mask's bit 6 opened, the period
/// 50 ms, the counter restarted; one period later the bit is set and the interrupt high; its client's 1 (`0x529A5080`)
/// clears it and the interrupt falls; the mask's 1 (`0x529A4C04`) holds the next periods' bits from the interrupt.
#[test]
fn with_the_pin_a_period_s_end_raises_the_interrupt() {
    let mut z = Zocus::build(&WIRED);
    let mut p = Period::new();
    assert!(z.wired());
    z.period_end();
    write(&mut z, SETUP_BIT, 1);
    assert_eq!(z.read(reg::STATUS, 0), 0, "a 1 clears the bit");
    write(&mut z, START_BIT, 0);
    write(&mut z, PERIOD, 0);
    write(&mut z, ENABLE_BIT, 0);
    write(&mut z, ENABLE_BIT, 1);
    let t0 = 1_000;
    p.advance(&mut z, t0, HZ);
    let unit = u64::from(TICKS_PER_UNIT) * HZ / SLEEP_HZ;
    assert_eq!((p.due(), z.interrupt()), (t0 + unit, false));
    p.advance(&mut z, t0 + unit - 1, HZ);
    assert!(!z.interrupt());
    p.advance(&mut z, t0 + unit, HZ);
    assert_eq!(
        (z.read(reg::STATUS, 0), z.interrupt(), p.ended()),
        (PERIOD_END, true, 1)
    );
    // the handler's read-modify-write of the bit: read 1, written 1, cleared
    write(&mut z, SETUP_BIT, 1);
    assert_eq!((read(&mut z, SETUP_BIT), z.interrupt()), (0, false));
    // the measurement: the bit masked, the period one second
    write(&mut z, START_BIT, 1);
    write(&mut z, PERIOD, 19);
    p.advance(&mut z, t0 + 3 * unit, HZ);
    assert_eq!(
        (z.read(reg::STATUS, 0), z.interrupt(), p.ended()),
        (PERIOD_END, false, 2)
    );
    let twenty = 20 * u64::from(TICKS_PER_UNIT) * HZ / SLEEP_HZ;
    assert_eq!(
        p.due(),
        t0 + 2 * unit + twenty,
        "the next period at the register as it stands"
    );
    // the counter off: no period runs
    write(&mut z, ENABLE_BIT, 0);
    p.advance(&mut z, t0 + 100 * unit, HZ);
    assert_eq!((p.due(), p.ended()), (NEVER, 2));
}

/// Several periods ended between two calls each count; the bit set stays set until a 1 clears it; other status bits
/// written 1 clear only what is set.
#[test]
fn periods_count_and_the_status_clears_by_its_ones() {
    let mut z = Zocus::build(&WIRED);
    let mut p = Period::new();
    write(&mut z, ENABLE_BIT, 1);
    p.advance(&mut z, 0, HZ);
    let unit = u64::from(TICKS_PER_UNIT) * HZ / SLEEP_HZ;
    p.advance(&mut z, 5 * unit, HZ);
    assert_eq!((p.ended(), p.due()), (5, 6 * unit));
    z.write(reg::STATUS, 0xFFBF);
    assert_eq!(z.read(reg::STATUS, 0), PERIOD_END);
    z.write(reg::STATUS, 0xFFFF);
    assert_eq!(z.read(reg::STATUS, 0), 0);
}

/// The periods' section: their end and count, saved and loaded; the gauge's own section is the same bytes wired or
/// not, and its version stays.
#[test]
fn the_periods_section() {
    let mut z = Zocus::build(&WIRED);
    let mut p = Period::new();
    write(&mut z, ENABLE_BIT, 1);
    p.advance(&mut z, 0, HZ);
    p.advance(&mut z, 30_000_000, HZ);
    let bytes = save("zocus.period", &mut p).unwrap();
    assert_eq!(bytes.len(), 2 * 8);
    let mut back = Period::new();
    load("zocus.period", &mut back, &bytes).unwrap();
    assert_eq!(back, p);
    let (mut plain, mut wired) = (Zocus::build(&THE_7610_S_IDENTITY), Zocus::build(&WIRED));
    for g in [&mut plain, &mut wired] {
        write(g, ENABLE_BIT, 1);
    }
    assert_eq!(
        save("zocus", &mut plain).unwrap(),
        save("zocus", &mut wired).unwrap(),
        "the wiring is no part of the gauge's section"
    );
    assert_eq!((zocus::STATE_VERSION, zocus::PERIOD_STATE_VERSION), (1, 1));
}
