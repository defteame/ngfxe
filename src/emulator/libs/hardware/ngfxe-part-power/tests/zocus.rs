// SPDX-License-Identifier: MPL-2.0

//! The battery-current gauge as the 6230's 05.50 drives it: its two accessors over the driver's table (a handle
//! `register << 16 | mask`; a read masked and shifted down, a write read-modify-written, a write to `0x17` preceded by
//! its byte lane in `0x16`), and the sequences its callers make — a measurement's set-up and start, the counter's
//! restart, the period, the trim — each answered; the computation's three checks passed by the counters; the section's
//! round trip. A level-2 test: no machine.

use ngfxe_emu_state::{load, save};
use ngfxe_part_power::zocus::{REGS, ROWS, TICKS_PER_UNIT, ZERO_POINT, reg};
use ngfxe_part_power::{Zocus, zocus};

/// The driver's read accessor (`0x2B34`): the register's bits under the mask, shifted down to bit 0.
fn read(z: &mut Zocus, handle: u32) -> u16 {
    let (r, mask) = ((handle >> 16) as u8, handle as u16);
    let mut v = z.read(r) & mask;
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
    let merged = (v & mask) | (z.read(r) & !mask);
    if r == reg::TRIM {
        z.write(reg::LANE, if mask & 0xFF != 0 { 1 } else { 2 });
    }
    z.write(r, merged);
}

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
    assert_eq!(z.read(reg::SETUP), 0x0040);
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
    assert_eq!(z.read(reg::ENABLE), 0x1230);
}

/// The period (`0xBF50E`): 1000 ms is 19 units of 50 less one, written and read back; the register is 8 bits wide.
#[test]
fn the_period_reads_back() {
    let mut z = Zocus::new(4);
    let units = |ms: u32| -> u16 { ((ms + 25) / 50).saturating_sub(1).min(0xFF) as u16 };
    write(&mut z, PERIOD, units(1000));
    assert_eq!(read(&mut z, PERIOD), 19);
    z.write(reg::PERIOD, 0x1FF);
    assert_eq!(z.read(reg::PERIOD), 0xFF);
}

/// The trim (`0xBF574`): `0x17`'s high byte written — its lane, 2, in `0x16` first — and read back.
#[test]
fn the_trim_reads_back_its_high_byte() {
    let mut z = Zocus::new(4);
    write(&mut z, TRIM_HIGH, 0xA5);
    assert_eq!(read(&mut z, TRIM_HIGH), 0xA5);
    assert_eq!(z.read(reg::LANE), 2);
    assert_eq!(z.read(reg::TRIM), 0xA500);
}

/// The computation (`0xBF404`) answers an error for `0x15` zero (32766), for `0x0F` outside `0x449..0xA6F` (32765)
/// and, in its accumulated mode, for `0x0E` zero or past `0xFFFF − 0x0F` (32767): the counters pass all three, and the
/// accumulated count is the zero point.
#[test]
fn the_counters_pass_the_computations_checks() {
    let mut z = Zocus::new(4);
    let (count, reference, samples) = (read(&mut z, COUNT), read(&mut z, REFERENCE), read(&mut z, SAMPLES));
    assert_ne!(samples, 0);
    assert!(u32::from(reference).wrapping_add(0xFFFF_FBB7) < 0x626);
    assert!(count != 0 && u32::from(count) <= 0xFFFF - u32::from(reference));
    assert_eq!(
        (count, reference, samples),
        (ZERO_POINT, TICKS_PER_UNIT, TICKS_PER_UNIT)
    );
    // the period changes no counter
    write(&mut z, PERIOD, 9);
    assert_eq!(read(&mut z, COUNT), ZERO_POINT);
}

/// A write to a read-only register is dropped and counted; a register with no row reads 0 and drops writes, counted.
#[test]
fn read_only_and_unknown_registers() {
    let mut z = Zocus::new(4);
    z.write(reg::COUNT, 0x1234);
    z.write(0x00, 0x5555);
    assert_eq!((z.read(reg::COUNT), z.read(0x00), z.refused()), (ZERO_POINT, 0, 2));
    z.write(0x03, 7);
    z.write(0x1F, 7);
    assert_eq!((z.read(0x03), z.read(0x18), z.unknown()), (0, 0, 4));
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
