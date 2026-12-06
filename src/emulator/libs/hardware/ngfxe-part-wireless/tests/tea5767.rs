// SPDX-License-Identifier: MPL-2.0

//! The FM tuner as the 6230's 05.50 drives it, edge by edge: the presence test (`0x7207C`), the standby frame and the
//! bus disabled; the bus ignored and DATA undriven while the enable is off; a short frame; the sections' round trip
//! mid-frame. The air here is a stand-in shaped like the off-air frame (the RF flag, the PLL word, the board's status
//! bytes); `air`'s tests cover the stations.

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::three_wire::{Lines, Role};
use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::tea5767::{PRESENCE, STATE_VERSION};
use ngfxe_part_wireless::{Tea5767, TunerConfig};

/// The off-air frame's shape: ready, the PLL word as written, the board's status bytes.
fn off_air(reg: &[u8; 5], status: [u8; 2]) -> [u8; 5] {
    [0x80 | (reg[0] & 0x3F), reg[1], status[0], status[1], 0]
}

const CFG: TunerConfig = TunerConfig {
    write_level: true,
    enable_level: true,
    status: [0x00, 0x00],
    air: off_air,
};

/// The board around the tuner: the four lines' levels as the master leaves them.
struct Pins {
    lines: Lines,
    enable: bool,
    fx: Effects,
}

impl Pins {
    fn new() -> Pins {
        Pins {
            lines: Lines::default(),
            enable: false,
            fx: Effects::default(),
        }
    }
    fn set(&mut self, t: &mut Tea5767, role: Role, level: bool) {
        match role {
            Role::WriteRead => self.lines.wr = level,
            Role::Clock => self.lines.clk = level,
            Role::Data => self.lines.data = level,
        }
        t.edge(role, self.lines, &mut self.fx);
    }
    fn enable(&mut self, t: &mut Tea5767, level: bool) {
        self.enable = level;
        t.enable(level, self.lines);
    }
    /// 05.50's write frame (`0x71B7C`): DATA set, CLOCK up, CLOCK down, most significant bit first; DATA left high.
    fn write(&mut self, t: &mut Tea5767, bytes: &[u8]) {
        for b in bytes {
            for k in (0..8).rev() {
                self.set(t, Role::Data, (b >> k) & 1 != 0);
                self.set(t, Role::Clock, true);
                self.set(t, Role::Clock, false);
            }
        }
        self.set(t, Role::Data, true);
    }
    /// 05.50's read frame (`0x71C52`): W/R lowered, each bit sampled after CLOCK rises.
    fn read(&mut self, t: &mut Tea5767) -> [u8; 5] {
        self.set(t, Role::WriteRead, false);
        let mut out = [0u8; 5];
        for byte in &mut out {
            for _ in 0..8 {
                self.set(t, Role::Clock, true);
                *byte = (*byte << 1) | u8::from(t.drive().unwrap_or(false));
                self.set(t, Role::Clock, false);
            }
        }
        out
    }
}

/// The presence test passes: the PLL word comes back; then the standby frame and the bus off.
#[test]
fn the_presence_test_reads_its_pll_word_back() {
    let mut p = Pins::new();
    let mut t = Tea5767::new(&CFG, p.lines, p.enable);
    assert!(!t.enabled());
    p.enable(&mut t, true);
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &PRESENCE);
    let rd = p.read(&mut t);
    assert_eq!((rd[0] & 0x3F, rd[1]), (0x3A, 0xAA), "{rd:02X?}");
    assert_eq!(rd, [0xBA, 0xAA, 0, 0, 0]);
    assert_eq!(t.registers(), &PRESENCE);
    // the standby frame (`0x7202E`): STBY in the fourth byte, then W/R low and the bus off
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &[0, 0, 0, 0x40, 0]);
    p.set(&mut t, Role::WriteRead, false);
    assert!(t.drive().is_some());
    p.enable(&mut t, false);
    assert_eq!(t.drive(), None);
    assert_eq!(t.registers(), &[0, 0, 0, 0x40, 0]);
    let mut line = String::new();
    t.report(&mut line).unwrap();
    assert!(
        line.starts_with("tea5767: write-frames=2 short=0 read-frames=2 ignored=0 enabled=0 "),
        "{line}"
    );
}

/// With its bus off the chip ignores the lines and drives nothing; on again, it decodes from the lines as they stand.
#[test]
fn the_bus_off_is_ignored() {
    let mut p = Pins::new();
    let mut t = Tea5767::new(&CFG, p.lines, p.enable);
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &PRESENCE);
    p.set(&mut t, Role::WriteRead, false);
    assert_eq!((t.registers(), t.drive()), (&[0u8; 5], None));
    assert_eq!(t.ignored(), 1 + 40 * 3 + 1 + 1);
    // on, with W/R and CLOCK low: a frame decodes
    p.enable(&mut t, true);
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &PRESENCE);
    assert_eq!(p.read(&mut t)[..2], [0xBA, 0xAA]);
}

/// A frame cut short stores its whole bytes; the write level is the board's.
#[test]
fn a_short_frame_and_the_write_level() {
    let mut p = Pins::new();
    let mut t = Tea5767::new(&CFG, p.lines, true);
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &[0x12, 0x34]);
    p.set(&mut t, Role::WriteRead, false);
    assert_eq!(t.registers(), &[0x12, 0x34, 0, 0, 0]);
    // W/R low selects writing on a board that wires it so
    let low = TunerConfig {
        write_level: false,
        ..CFG
    };
    let mut p = Pins::new();
    p.lines.wr = true;
    let mut t = Tea5767::new(&low, p.lines, true);
    p.set(&mut t, Role::WriteRead, false);
    p.write(&mut t, &PRESENCE);
    p.set(&mut t, Role::WriteRead, true);
    assert_eq!(t.registers(), &PRESENCE);
}

/// The chip's section and the decoder's resume mid-frame; the status bytes are a fact compared on load.
#[test]
fn the_sections_resume_mid_frame() {
    let mut p = Pins::new();
    let mut t = Tea5767::new(&CFG, p.lines, p.enable);
    p.enable(&mut t, true);
    p.set(&mut t, Role::WriteRead, true);
    p.write(&mut t, &PRESENCE[..2]);
    let chip = save("tea5767", &mut t.chip).unwrap();
    // the status bytes (a fact: their length and digest), the five registers, two frame counts, the enable, the edges
    // ignored
    assert_eq!(chip.len(), 16 + 5 + 8 + 8 + 1 + 8 + 3, "{chip:02X?}");
    // mid-frame: no frame closed, the registers as they were; the bus on
    assert_eq!((&chip[16..21], chip[37]), (&[0u8; 5][..], 1));
    let bus = save("three_wire", &mut t.bus).unwrap();
    let mut back = Tea5767::new(&CFG, Lines::default(), false);
    load("tea5767", &mut back.chip, &chip).unwrap();
    load("three_wire", &mut back.bus, &bus).unwrap();
    assert_eq!(back, t);
    // both finish the frame alike
    let mut q = Pins {
        lines: p.lines,
        enable: true,
        fx: Effects::default(),
    };
    p.write(&mut t, &PRESENCE[2..]);
    q.write(&mut back, &PRESENCE[2..]);
    assert_eq!(p.read(&mut t), q.read(&mut back));
    assert_eq!(back, t);
    let other = TunerConfig {
        status: [0x12, 0x34],
        ..CFG
    };
    let mut o = Tea5767::new(&other, Lines::default(), false);
    assert!(load("tea5767", &mut o.chip, &chip).is_err());
    assert_eq!(STATE_VERSION, 1);
}

/// The board's way in: after each write the lines as they stand and the enable's level, the edges found by what moved;
/// the presence test through it, then a write that moves W/R and DATA together (each an edge, W/R first).
#[test]
fn sensing_the_lines_after_each_write() {
    let mut t = Tea5767::new(&CFG, Lines::default(), false);
    let mut fx = Effects::default();
    let mut lines = Lines::default();
    let mut step = |t: &mut Tea5767, lines: &mut Lines, f: &dyn Fn(&mut Lines), enable: bool| {
        f(lines);
        t.sense(*lines, enable, &mut fx)
    };
    // the enable up, alone (another bank's write): W/R low, the chip in its read frame drives DATA; then W/R up
    assert_eq!(step(&mut t, &mut lines, &|_| {}, true), Some(true));
    step(&mut t, &mut lines, &|l| l.wr = true, true);
    for b in PRESENCE {
        for k in (0..8).rev() {
            let bit = (b >> k) & 1 != 0;
            step(&mut t, &mut lines, &|l| l.data = bit, true);
            step(&mut t, &mut lines, &|l| l.clk = true, true);
            step(&mut t, &mut lines, &|l| l.clk = false, true);
        }
    }
    // W/R down and DATA released in one write: the frame closes, the read frame's first bit is driven
    let first = step(
        &mut t,
        &mut lines,
        &|l| {
            l.wr = false;
            l.data = false;
        },
        true,
    );
    assert_eq!(t.registers(), &PRESENCE);
    assert_eq!(first, Some(true));
    let mut read = [0u8; 5];
    for byte in &mut read {
        for _ in 0..8 {
            let d = step(&mut t, &mut lines, &|l| l.clk = true, true);
            *byte = (*byte << 1) | u8::from(d.unwrap());
            step(&mut t, &mut lines, &|l| l.clk = false, true);
        }
    }
    assert_eq!(read, [0xBA, 0xAA, 0, 0, 0]);
    // the enable down: DATA released; nothing it saw while off counts as an edge it took
    assert_eq!(step(&mut t, &mut lines, &|_| {}, false), None);
    step(&mut t, &mut lines, &|l| l.wr = true, false);
    assert_eq!((t.ignored(), t.registers()), (1, &PRESENCE));
}

/// The enable coming on with W/R already at its write level opens a write frame: 05.50's radio self-test opens with its
/// wake-up frame (`0x7226A`), the enable rising with W/R high since the boot.
#[test]
fn the_enable_coming_on_at_the_write_level_opens_a_frame() {
    let mut p = Pins::new();
    let mut t = Tea5767::new(&CFG, p.lines, p.enable);
    p.set(&mut t, Role::WriteRead, true);
    assert_eq!(t.ignored(), 1);
    p.enable(&mut t, true);
    p.write(&mut t, &[0x29, 0xC8, 0x39, 0x90, 0x00]);
    p.set(&mut t, Role::WriteRead, false);
    assert_eq!(t.registers(), &[0x29, 0xC8, 0x39, 0x90, 0x00]);
    assert_eq!((t.bus.n_write_frames, t.bus.n_read_frames), (1, 1));
}
