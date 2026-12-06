// SPDX-License-Identifier: MPL-2.0

//! The MagIC (the Nokia 5140's compass, N302 MagIC 1.01 with the two-axis sensor N303 HMC1052L): a target of the CBUS
//! master beside the power chip, at the device number its board gives (7 on NPL-5). The MagIC converts the sensor's two
//! bridges into two counts, from which the phone computes the heading and its calibration.
//!
//! The registers, as 3.17's driver works them \[C:run\] (a scratch probe on the die `npl5-v0317`, a reading of the
//! driver's table and wrappers), are thirteen 16-bit registers:
//! - At every start the phone reads register 0 and takes the part as present when its bits 7–4 are 1
//!   ([`MagicConfig::id`]).
//! - The compass application powers it (register 6 ← `0x5F`), reads register 0 again, and writes register 4 ← 7,
//!   register 7 ← 0 and register 8 ← `0x23`.
//! - While it calibrates it starts a measurement every 24 ms or so (register 8 ← 1); once calibrated, every 146 ms or
//!   so with the sensor's set and reset pulses (register 8 ← `0x23` \[S: the pulses\]).
//! - After each it reads register 9 for the ready flag (1) and registers 10 and 11 for the X and Y counts, signed.
//! - Closing the application writes register 6 ← 0.
//!
//! In the model a write to register 8 with bit 0 set makes a measurement; every other register is a plain cell.
//!
//! The measurement \[S\]: the field in the phone's plane, `B` milligauss turned to the direction the phone points `h`,
//! gives X = B·cos h and Y = B·sin h, each times the part's counts per milligauss ([`MagicConfig::counts_per_mgauss`]),
//! with no offset. With it 3.17's calibration (the phone turned once, smoothly) ends near the identity: a heading set
//! afterwards reads back within a few degrees (the probe: 4°, 86°, 184°, 266°, 45° and 135° for 0°, 90°, 180°, 270°,
//! 45° and 135°) \[C:run\]. A real sensor's offsets, gains, cross-axis terms and noise are not modelled.
//!
//! A person sets ([`Sensor`]) the direction the phone points, the field's strength and a turn, which the heading
//! follows on the guest's clock until it is set to 0. The phone's calibration asks for the turn ("rotate the phone").
//! [`Magic::activity`] tells from the registers the software writes whether it is off, calibrating or measuring.
//!
//! State: the register file, the last counts, the person's settings and the measurements made (the `magic` section).
//! Its build facts (device, identity, scale, the node's clock) are compared on load.

use ngfxe_emu_state::Visit;

use crate::Sensor;

/// The model's key, as a board's part names it (`ngfxe_desc::CompassPart::model`; the node checks it).
pub const MODEL_KEY: &str = "magic";

/// The `magic` section's version.
pub const STATE_VERSION: u32 = 1;
/// The MagIC's section leaf (`magic` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("magic", STATE_VERSION);

/// Its registers.
pub const REGS: usize = 13;

/// The registers the driver gives a meaning to.
pub mod reg {
    /// The identity register: read at every start.
    pub const ID: u8 = 0;
    /// The power register: `0x5F` while the compass application has the part on, 0 once it closes.
    pub const POWER: u8 = 6;
    /// Bit 0 starts a measurement: 1 alone, or `0x23` with the sensor's set and reset pulses.
    pub const MEASURE: u8 = 8;
    /// The ready flag: 1 once a measurement is made.
    pub const READY: u8 = 9;
    /// The X count, signed.
    pub const X: u8 = 10;
    /// The Y count, signed.
    pub const Y: u8 = 11;
}

/// What the phone's software is doing with the part, read from the registers it writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Activity {
    /// Powered down (register 6 clear): the compass application closed.
    Off,
    /// Calibrating: its last measurement started alone (register 8 ← 1, every 24 ms or so) while the phone asks to be
    /// turned.
    Calibrating,
    /// Measuring: on, its measurements made with the sensor's pulses, every 146 ms or so.
    Measuring,
}

/// The field where no one sets one: 200 mG in the phone's plane \[S\] (the Earth's horizontal component is 0.1 to
/// 0.6 gauss, by place).
pub const FIELD_DEFAULT_MG: u16 = 200;

/// What the board and the part give the model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MagicConfig {
    /// The CBUS device number it answers at.
    pub device: u8,
    /// What register 0 answers.
    pub id: u16,
    /// Counts per milligauss of field on an axis.
    pub counts_per_mgauss: u16,
    /// The node's clock: ticks a second (the time its accesses carry).
    pub ticks_per_second: u64,
}

/// The MagIC.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Magic {
    /// The CBUS device it answers at.
    #[fact("the board's: the CBUS device number")]
    device: u8,
    /// What register 0 answers.
    #[fact("the part's: its identity register")]
    id: u16,
    /// Counts per milligauss.
    #[fact("the part's: counts per milligauss")]
    counts_per_mgauss: u16,
    /// The node's ticks a second.
    #[fact("the node's clock")]
    ticks_per_second: u64,
    /// The register file.
    #[state]
    reg: [u16; REGS],
    /// The last X count (its bits).
    #[state]
    x: u16,
    /// The last Y count (its bits).
    #[state]
    y: u16,
    /// The heading at `since`, tenths of a degree.
    #[state]
    heading: u32,
    /// The turn, tenths of a degree a second (an `i32`'s bits).
    #[state]
    turn: u32,
    /// The time the heading was last set or folded, in the node's ticks.
    #[state]
    since: u64,
    /// The field, milligauss.
    #[state]
    field: u16,
    /// Measurements started.
    #[state]
    measurements: u64,
}

/// A quarter-wave of sine, 64 steps, scaled to 32,767.
const SIN: [i32; 65] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793, 12539, 13279, 14010,
    14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787, 21403, 22005, 22594, 23170, 23731, 24279,
    24811, 25329, 25832, 26319, 26790, 27245, 27683, 28105, 28510, 28898, 29268, 29621, 29956, 30273, 30571, 30852,
    31113, 31356, 31580, 31785, 31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757, 32767,
];

/// The sine of `a` (a turn is 65,536 units), scaled to 32,767, linearly between the table's steps.
fn sin16(a: u32) -> i32 {
    let a = a & 0xFFFF;
    let quadrant = a >> 14;
    let r = a & 0x3FFF;
    let (i, f) = ((r >> 8) as usize, (r & 0xFF) as i32);
    let rising = |i: usize| SIN[i] + (SIN[i + 1] - SIN[i]) * f / 256;
    let falling = |i: usize| SIN[64 - i] + (SIN[63 - i] - SIN[64 - i]) * f / 256;
    match quadrant {
        0 => rising(i),
        1 => falling(i),
        2 => -rising(i),
        _ => -falling(i),
    }
}

/// A count, saturated to 16 bits.
fn count(v: i64) -> u16 {
    (v.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16) as u16
}

impl Magic {
    /// The MagIC of `cfg`: its registers cleared, the phone pointing north in the default field, not turning.
    #[must_use]
    pub const fn new(cfg: MagicConfig) -> Magic {
        Magic {
            device: cfg.device,
            id: cfg.id,
            counts_per_mgauss: cfg.counts_per_mgauss,
            ticks_per_second: cfg.ticks_per_second,
            reg: [0; REGS],
            x: 0,
            y: 0,
            heading: 0,
            turn: 0,
            since: 0,
            field: FIELD_DEFAULT_MG,
            measurements: 0,
        }
    }

    /// The CBUS device it answers at.
    #[must_use]
    pub const fn device(&self) -> u8 {
        self.device
    }

    /// Measurements started.
    #[must_use]
    pub const fn measurements(&self) -> u64 {
        self.measurements
    }

    /// The field, milligauss.
    #[must_use]
    pub const fn field(&self) -> u16 {
        self.field
    }

    /// The turn, tenths of a degree a second.
    #[must_use]
    pub const fn turn(&self) -> i32 {
        self.turn as i32
    }

    /// What the phone's software is doing with the part now.
    #[must_use]
    pub const fn activity(&self) -> Activity {
        if self.reg[reg::POWER as usize] == 0 {
            Activity::Off
        } else if self.reg[reg::MEASURE as usize] & 0x23 == 1 {
            Activity::Calibrating
        } else {
            Activity::Measuring
        }
    }

    /// The direction the phone points at `now` (the node's ticks), tenths of a degree in `0..3600`.
    #[must_use]
    pub fn heading_at(&self, now: u64) -> u32 {
        let turn = i64::from(self.turn as i32);
        if turn == 0 || self.ticks_per_second == 0 {
            return self.heading % 3600;
        }
        let elapsed = i64::try_from(now.saturating_sub(self.since)).unwrap_or(i64::MAX / 4);
        let turned = (i128::from(turn) * i128::from(elapsed) / i128::from(self.ticks_per_second)) % 3600;
        let h = (i128::from(self.heading) + turned).rem_euclid(3600);
        h as u32
    }

    /// The X and Y counts a measurement at `now` gives.
    #[must_use]
    pub fn counts(&self, now: u64) -> (i16, i16) {
        let b = i64::from(self.field) * i64::from(self.counts_per_mgauss);
        let a = self.heading_at(now) * 65_536 / 3600;
        let x = b * i64::from(sin16(a + 16_384)) / 32_767;
        let y = b * i64::from(sin16(a)) / 32_767;
        (count(x) as i16, count(y) as i16)
    }

    /// Applies a person's setting `value` for `what` at `now` (units: [`Sensor`]).
    pub fn set(&mut self, what: Sensor, value: i32, now: u64) {
        match what {
            Sensor::Heading => {
                self.heading = value.rem_euclid(3600) as u32;
                self.since = now;
            }
            Sensor::Field => self.field = u16::try_from(value.max(0)).unwrap_or(u16::MAX),
            Sensor::Turn => {
                self.heading = self.heading_at(now);
                self.since = now;
                self.turn = value as u32;
            }
            // the thermometer's (`crate::ntc`), not the compass's
            Sensor::Temperature => {}
        }
    }

    /// A CBUS read of register `r`.
    #[must_use]
    pub fn read(&self, r: u8) -> u16 {
        match r {
            reg::ID => self.id,
            reg::READY => u16::from(self.measurements > 0),
            reg::X => self.x,
            reg::Y => self.y,
            r => self.reg.get(usize::from(r)).copied().unwrap_or(0),
        }
    }

    /// A CBUS write of `value` to register `r` at `now`: a write to [`reg::MEASURE`] with bit 0 set makes a measurement.
    pub fn write(&mut self, r: u8, value: u16, now: u64) {
        if let Some(cell) = self.reg.get_mut(usize::from(r)) {
            *cell = value;
        }
        if r == reg::MEASURE && value & 1 != 0 {
            let (x, y) = self.counts(now);
            self.x = x as u16;
            self.y = y as u16;
            self.measurements += 1;
        }
    }

    /// A reset (the power chip's PURX): the registers and the last counts cleared; the person's settings kept.
    pub fn reset(&mut self) {
        self.reg = [0; REGS];
        self.x = 0;
        self.y = 0;
        self.measurements = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: MagicConfig = MagicConfig {
        device: 7,
        id: 0x0010,
        counts_per_mgauss: 2,
        ticks_per_second: 26_000_000,
    };

    /// The driver's presence test: register 0's bits 7–4 are 1.
    #[test]
    fn its_identity_passes_the_drivers_test() {
        let m = Magic::new(CFG);
        assert_eq!((m.read(reg::ID) >> 4) & 0xF, 1);
        assert_eq!(m.device(), 7);
        assert_eq!(m.read(reg::READY), 0);
    }

    /// A measurement: X along the heading's cosine, Y its sine, the field times the scale; signed.
    #[test]
    fn a_measurement_reads_the_field_turned_to_the_heading() {
        let mut m = Magic::new(CFG);
        for (h, want) in [(0, (400, 0)), (900, (0, 400)), (1800, (-400, 0)), (2700, (0, -400))] {
            m.set(Sensor::Heading, h, 0);
            m.write(reg::MEASURE, 1, 0);
            let (x, y) = (m.read(reg::X) as i16, m.read(reg::Y) as i16);
            assert!(
                (i32::from(x) - want.0).abs() <= 1 && (i32::from(y) - want.1).abs() <= 1,
                "{h}: {x}, {y}"
            );
        }
        assert_eq!(m.read(reg::READY), 1);
        m.set(Sensor::Field, 300, 0);
        m.set(Sensor::Heading, 450, 0);
        m.write(reg::MEASURE, 1, 0);
        let (x, y) = (m.read(reg::X) as i16, m.read(reg::Y) as i16);
        assert!(
            (i32::from(x) - 424).abs() <= 1 && (i32::from(y) - 424).abs() <= 1,
            "{x}, {y}"
        );
        // a measurement with the set/reset pulses (0x23) is one too; bit 0 clear is none; other registers are cells
        let n = m.measurements();
        m.write(reg::MEASURE, 0x23, 0);
        m.write(reg::MEASURE, 0x22, 0);
        m.write(6, 0x5F, 0);
        assert_eq!((m.measurements(), m.read(6), m.read(reg::MEASURE)), (n + 1, 0x5F, 0x22));
    }

    /// The activity follows the registers the software writes: off until it powers the part and once it powers it down,
    /// calibrating while it starts measurements alone, measuring once it starts them with the pulses.
    #[test]
    fn its_activity_follows_the_registers_the_software_writes() {
        let mut m = Magic::new(CFG);
        assert_eq!(m.activity(), Activity::Off);
        m.write(reg::POWER, 0x5F, 0);
        m.write(reg::MEASURE, 0x23, 0);
        assert_eq!(m.activity(), Activity::Measuring);
        m.write(reg::MEASURE, 1, 0);
        assert_eq!(m.activity(), Activity::Calibrating);
        m.write(reg::MEASURE, 0x23, 0);
        assert_eq!(m.activity(), Activity::Measuring);
        m.write(reg::POWER, 0, 0);
        assert_eq!(m.activity(), Activity::Off);
        m.write(reg::POWER, 0x5F, 0);
        m.write(reg::MEASURE, 1, 0);
        m.reset();
        assert_eq!(m.activity(), Activity::Off);
    }

    /// A turn: the heading follows the guest's clock, either way, and stops where it is when the turn is set to 0.
    #[test]
    fn a_turn_follows_the_clock_and_stops_where_it_is() {
        let mut m = Magic::new(CFG);
        m.set(Sensor::Heading, 100, 0);
        m.set(Sensor::Turn, 900, 0);
        assert_eq!(m.heading_at(26_000_000), 1000);
        assert_eq!(m.heading_at(26_000_000 * 4), 3700 % 3600);
        m.set(Sensor::Turn, 0, 26_000_000 * 2);
        assert_eq!(m.heading_at(26_000_000 * 9), 1900);
        m.set(Sensor::Turn, -450, 26_000_000 * 9);
        assert_eq!(m.heading_at(26_000_000 * 11), 1000);
    }

    /// The state saves and loads to the same model, its build facts compared.
    #[test]
    fn its_state_round_trips() {
        let mut m = Magic::new(CFG);
        m.set(Sensor::Heading, 1234, 5);
        m.set(Sensor::Turn, -77, 9);
        m.write(reg::MEASURE, 1, 1_000);
        let bytes = ngfxe_emu_state::save("magic", &mut m).unwrap();
        let mut back = Magic::new(CFG);
        ngfxe_emu_state::load("magic", &mut back, &bytes).unwrap();
        assert_eq!(back, m);
        let mut other = Magic::new(MagicConfig { device: 5, ..CFG });
        assert!(ngfxe_emu_state::load("magic", &mut other, &bytes).is_err());
    }
}
