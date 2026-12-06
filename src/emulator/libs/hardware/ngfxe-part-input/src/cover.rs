// SPDX-License-Identifier: MPL-2.0

//! The 3220's clip-on functional cover (the Fun Shell, CC-140D), as the phone's side of its contacts reads it.
//!
//! The contacts \[C:fw, C:run\]: a clock and a data line the phone works by hand (SCL on GenIO 2, SDA on GenIO 22), an
//! interrupt line both may drive (FCINT, GenIO 25) and the cover's supply, switched by the phone (VOUT, GenIO 18). The
//! phone is the only master. A line is low where the phone drives it low (its direction bit an output, its latch low),
//! else high on the board's 2 kΩ pull-ups, which are switched with VOUT. FCINT idles high on an unswitched 100 kΩ
//! pull-up to VIO. The pull-ups are the phone's (its IP4501 interface chip), so a phone made with the cover fitted has
//! them whether the cover is clipped on or not ([`Pins`] and [`Cover::lines`] carry them).
//!
//! What the cover does (its side of the link is [`link`]):
//! - While clipped on it holds FCINT low \[S\]: "detection is the cover pulling INT low" (the 5140's and the 6230's
//!   documents). The 3220's driver reads the cover when it finds FCINT low once the cover's supply has been on 1.95 s
//!   \[C:run\].
//! - Powered by VOUT, it answers its [`ADDRESS`] and asks for the link: the phone reads its negotiation request, and
//!   the cover takes the phone's frames as they are written ([`link::Link`]). It pulls FCINT low while a frame waits to
//!   be read; past a frame's end a read finds the bus released, each byte `0xFF`.
//! - Unpowered, or at another address, it answers nothing.
//! - Linked, its processor pushes the suite in its memory when it is fitted with one ([`push`]): over the link, the
//!   phone's file-system messages make the suite's folder and its two files in the phone's Applications folder, as a PC
//!   does over the cable \[S\].
//!
//! Not modelled: the cover's `lcif` server, its twelve LEDs, its motion sensor, and clock stretching (the cover never
//! holds SCL).
//!
//! The target is a bit-level I²C slave with 7-bit and 10-bit addressing, stepped on every change of the lines
//! ([`Cover::lines`]). It samples a bit on SCL's rise and drives its acknowledge after the eighth bit's fall.
//!
//! Its state is the `cover` section; a snapshot of an older version is refused. The suite in its memory is the
//! fitting's input, given again on a restore. Its SHA-256 is the section's fact, so a snapshot restores only into a
//! cover fitted with the same suite.

use ngfxe_emu_state::Visit;

pub mod link;
pub mod push;

use link::Link;
use push::{Push, Suite};

/// The cover's address on its bus: 10-bit `0x1FC`, which the 3220's link reads first \[C:run\]. That it is the
/// cover's own is \[S\].
pub const ADDRESS: u16 = 0x1FC;

/// Which shell the cover is. Both have the same link and push; the shell names the cover in the report.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Shell {
    /// The 3220's Xpress-on Fun Shell (CC-140D).
    #[default]
    Fun,
    /// The 5140's Xpress-on GPS shell (CC-70D).
    Gps,
}

impl Shell {
    /// The shell of the accessory's catalogue id (`fun-shell`, `gps-shell`).
    #[must_use]
    pub fn of(accessory: &str) -> Option<Shell> {
        match accessory {
            "fun-shell" => Some(Shell::Fun),
            "gps-shell" => Some(Shell::Gps),
            _ => None,
        }
    }

    /// Its name in the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Shell::Fun => "the Fun Shell",
            Shell::Gps => "the GPS shell",
        }
    }
}

/// The `cover` section's version.
pub const STATE_VERSION: u32 = 3;
/// The cover's section leaf (`cover` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("cover", STATE_VERSION);

/// What the phone drives on the cover's four lines, read off its pin block: for each bus line and FCINT, `Some(level)`
/// while the phone drives it (its direction bit an output, the level its latch), `None` while it has released it; and
/// whether the cover's supply is switched on.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pins {
    /// SCL as the phone drives it.
    pub scl: Option<bool>,
    /// SDA as the phone drives it.
    pub sda: Option<bool>,
    /// FCINT as the phone drives it.
    pub fcint: Option<bool>,
    /// VOUT: the cover's supply and the bus's pull-ups.
    pub vout: bool,
}

/// The levels the cover's lines settle at: what the phone's pin block reads.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct CoverLines {
    /// SCL.
    pub scl: bool,
    /// SDA.
    pub sda: bool,
    /// FCINT.
    pub fcint: bool,
}

/// The target's phase: no transfer.
const IDLE: u8 = 0;
/// A byte coming from the master, bit by bit.
const RX: u8 = 1;
/// The acknowledge slot after a byte from the master: the target pulls SDA if it acknowledges.
const ACK: u8 = 2;
/// A byte going to the master (the target releases SDA: every bit a 1).
const TX: u8 = 3;
/// The master's acknowledge slot after a byte read.
const MACK: u8 = 4;

/// No address byte is expected.
const ADDR_NONE: u8 = 0;
/// The next byte is the first after a start: an address.
const ADDR_FIRST: u8 = 1;
/// The next byte is a 10-bit address's low byte.
const ADDR_LOW: u8 = 2;

/// The cover, and its state visit: the `cover` section.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
pub struct Cover {
    /// Clipped on.
    #[state]
    attached: bool,
    /// The supply was on at the last step.
    #[state]
    powered: bool,
    /// SCL's level at the last step.
    #[state]
    scl: bool,
    /// SDA's level at the last step.
    #[state]
    sda: bool,
    /// The target's phase.
    #[state]
    phase: u8,
    /// The bits of the byte in flight.
    #[state]
    bits: u8,
    /// The byte coming in.
    #[state]
    shift: u8,
    /// Whether the next byte from the master is an address byte, and which.
    #[state]
    addr: u8,
    /// The last 10-bit address's high bits (the first byte's bits 2–1).
    #[state]
    hi: u8,
    /// The transfer addresses this target.
    #[state]
    selected: bool,
    /// The transfer is a read.
    #[state]
    read: bool,
    /// The last 10-bit write addressed this target (a read after a repeated start may follow).
    #[state]
    last10: bool,
    /// The target pulls SDA low.
    #[state]
    pull: bool,
    /// The master acknowledged the byte read.
    #[state]
    master_ack: bool,
    /// The supply switched on, a count.
    #[state]
    n_power_ups: u64,
    /// Transfers that addressed this target.
    #[state]
    n_selected: u64,
    /// Address bytes the cover did not acknowledge while powered.
    #[state]
    n_naks: u64,
    /// Bytes the master read from the cover.
    #[state]
    n_read: u64,
    /// Bytes the master wrote to the cover after its address.
    #[state]
    n_written: u64,
    /// The byte going out to the master.
    #[state]
    tx: u8,
    /// The cover's side of the link.
    #[state]
    link: Link,
    /// The push of the suite in its memory.
    #[state]
    push: Push,
    /// The suite in its memory, and where the phone keeps suites: the fitting's input, given again on a restore.
    #[skip(input)]
    suite: Option<Suite>,
    /// The suite's SHA-256 (all zero without one).
    #[fact("the suite in the cover's memory")]
    #[wire(bytes)]
    suite_sha: [u8; 32],
    /// The machine's tick at the last step, for the link's log.
    #[skip(transient)]
    now: u64,
    /// The shell it is (the options' fit; a restore into another shell is refused by the options' identity).
    #[skip(wiring)]
    shell: Shell,
}

impl Cover {
    /// A cover, clipped on or not.
    #[must_use]
    pub fn new(attached: bool) -> Cover {
        Cover {
            attached,
            ..Cover::default()
        }
    }

    /// The cover as `shell`.
    #[must_use]
    pub const fn with_shell(mut self, shell: Shell) -> Cover {
        self.shell = shell;
        self
    }

    /// The shell it is.
    #[must_use]
    pub const fn shell(&self) -> Shell {
        self.shell
    }

    /// The cover fitted with `suite` in its memory, which it pushes once linked ([`push`]).
    #[must_use]
    pub fn with_suite(mut self, suite: Suite) -> Cover {
        self.suite_sha = suite_sha(&suite);
        self.suite = Some(suite);
        self
    }

    /// Whether it is clipped on.
    #[must_use]
    pub const fn attached(&self) -> bool {
        self.attached
    }

    /// Whether it is powered (clipped on, its supply switched on) at the last step.
    #[must_use]
    pub const fn powered(&self) -> bool {
        self.powered
    }

    /// Clip it on (`true`) or take it off. The lines change at the next [`Cover::lines`].
    pub const fn set_attached(&mut self, on: bool) {
        self.attached = on;
    }

    /// The lines' levels with the phone driving `pins` at the machine's tick `now`, the target stepped on the change
    /// since the last call. Call it after every change of the phone's drive and after the cover is clipped on or taken
    /// off.
    pub fn lines(&mut self, pins: Pins, now: u64) -> CoverLines {
        self.now = now;
        let powered = self.attached && pins.vout;
        if powered != self.powered {
            self.powered = powered;
            self.phase = IDLE;
            self.addr = ADDR_NONE;
            self.pull = false;
            self.selected = false;
            self.last10 = false;
            if powered {
                self.n_power_ups = self.n_power_ups.wrapping_add(1);
                self.link.power_on();
            } else {
                self.link.power_off();
            }
            let (scl, sda) = self.bus(pins);
            self.scl = scl;
            self.sda = sda;
        } else {
            self.step(pins);
        }
        CoverLines {
            scl: self.scl,
            sda: self.sda,
            fcint: pins.fcint.unwrap_or(!self.fcint_low()),
        }
    }

    /// Whether the cover pulls FCINT low: clipped on and unpowered (its detection), or powered with a frame waiting to
    /// be read.
    fn fcint_low(&self) -> bool {
        self.attached && (!self.powered || self.link.wants_read())
    }

    /// The cover's side of the link.
    #[must_use]
    pub const fn link(&self) -> &Link {
        &self.link
    }

    /// SCL and SDA as the phone, the board's pull-ups and the target's pull make them.
    fn bus(&self, pins: Pins) -> (bool, bool) {
        let up = pins.vout;
        let scl = pins.scl.unwrap_or(up);
        let sda = pins.sda.unwrap_or(up && !(self.powered && self.pull));
        (scl, sda)
    }

    /// One step of the target on the lines' change.
    fn step(&mut self, pins: Pins) {
        let (scl, sda) = self.bus(pins);
        let (scl0, sda0) = (self.scl, self.sda);
        self.scl = scl;
        self.sda = sda;
        if !self.powered {
            return;
        }
        if scl0 && scl && sda0 && !sda {
            // a start, or a repeated start: a write under way ends here
            self.end_transfer();
            self.phase = RX;
            self.bits = 0;
            self.shift = 0;
            self.addr = ADDR_FIRST;
            self.selected = false;
            self.pull = false;
            return;
        }
        if scl0 && scl && !sda0 && sda {
            // a stop
            self.end_transfer();
            self.phase = IDLE;
            self.addr = ADDR_NONE;
            self.selected = false;
            self.pull = false;
            return;
        }
        if !scl0 && scl {
            match self.phase {
                RX => {
                    self.shift = (self.shift << 1) | u8::from(sda);
                    self.bits = self.bits.wrapping_add(1);
                }
                MACK => self.master_ack = !sda,
                _ => {}
            }
            return;
        }
        if scl0 && !scl {
            self.fall();
            // the target's pull moves SDA at once
            self.sda = self.bus(pins).1;
        }
    }

    /// SCL's fall: the end of a bit, of a byte or of an acknowledge slot.
    fn fall(&mut self) {
        match self.phase {
            RX if self.bits >= 8 => {
                let ack = self.byte_in(self.shift);
                self.pull = ack;
                self.phase = ACK;
            }
            ACK => {
                self.pull = false;
                if self.selected && self.read && self.addr == ADDR_NONE {
                    // the first byte out: its first bit on SDA
                    self.n_read = self.n_read.wrapping_add(1);
                    self.byte_out();
                } else if self.selected || self.addr == ADDR_LOW {
                    self.phase = RX;
                    self.bits = 0;
                    self.shift = 0;
                } else {
                    self.phase = IDLE;
                }
            }
            TX => {
                self.bits = self.bits.wrapping_add(1);
                if self.bits >= 8 {
                    self.phase = MACK;
                    self.pull = false;
                } else {
                    self.pull = (self.tx >> (7 - self.bits)) & 1 == 0;
                }
            }
            MACK => {
                if self.master_ack {
                    self.n_read = self.n_read.wrapping_add(1);
                    self.byte_out();
                } else {
                    self.phase = IDLE;
                }
            }
            _ => {}
        }
    }

    /// A byte from the master: an address byte or data. Whether the target acknowledges it.
    fn byte_in(&mut self, b: u8) -> bool {
        match self.addr {
            ADDR_FIRST => {
                self.addr = ADDR_NONE;
                let ack = if b & 0xF8 == 0xF0 {
                    let hi = (b >> 1) & 3;
                    if b & 1 == 0 {
                        // a 10-bit write's first byte: the low byte follows
                        self.hi = hi;
                        self.addr = ADDR_LOW;
                        self.read = false;
                        u16::from(hi) == ADDRESS >> 8
                    } else {
                        // a read after a repeated start: the address the write before it set
                        self.read = true;
                        self.selected = self.last10 && u16::from(hi) == ADDRESS >> 8;
                        self.selected
                    }
                } else {
                    // a 7-bit address: not this target's
                    self.last10 = false;
                    false
                };
                if self.addr == ADDR_NONE {
                    self.count_address(ack);
                }
                ack
            }
            ADDR_LOW => {
                self.addr = ADDR_NONE;
                let addr = (u16::from(self.hi) << 8) | u16::from(b);
                self.selected = addr == ADDRESS;
                self.last10 = self.selected;
                self.count_address(self.selected);
                self.selected
            }
            _ => {
                if self.selected {
                    self.n_written = self.n_written.wrapping_add(1);
                    self.link.byte_in(b);
                }
                self.selected
            }
        }
    }

    /// The next byte out: the link's, its first bit put on SDA.
    fn byte_out(&mut self) {
        self.tx = self.link.byte_out();
        self.phase = TX;
        self.bits = 0;
        self.pull = self.tx & 0x80 == 0;
    }

    /// A transfer ended (a stop, or a repeated start): a read's frame sent, a write's bytes a frame.
    fn end_transfer(&mut self) {
        if !self.powered {
            return;
        }
        if self.selected && self.read {
            self.link.read_end(self.now);
        } else {
            self.link.write_end(self.now);
        }
        self.push.serve(&mut self.link, self.suite.as_ref());
    }

    /// An address phase ended, acknowledged or not.
    const fn count_address(&mut self, ack: bool) {
        if ack {
            self.n_selected = self.n_selected.wrapping_add(1);
        } else {
            self.n_naks = self.n_naks.wrapping_add(1);
        }
    }

    /// The report: one line (`cover …`).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "cover     attached={} powered={} power-ups={} addressed={} unanswered={} bytes read={} written={}",
            u8::from(self.attached),
            u8::from(self.powered),
            self.n_power_ups,
            self.n_selected,
            self.n_naks,
            self.n_read,
            self.n_written
        )?;
        self.link.report(f)?;
        match &self.suite {
            Some(s) => self.push.report(f, s),
            None => Ok(()),
        }
    }
}

/// The SHA-256 of what the cover is fitted with: each field, a string or bytes after its length (32 bits, big-endian),
/// the numbers big-endian.
fn suite_sha(s: &Suite) -> [u8; 32] {
    let mut b = alloc::vec::Vec::new();
    for n in [s.folder, s.jad_type, s.jar_type] {
        b.extend_from_slice(&n.to_be_bytes());
    }
    for part in [
        s.name.as_bytes(),
        s.jad_name.as_bytes(),
        &s.jad,
        s.jar_name.as_bytes(),
        &s.jar,
    ] {
        b.extend_from_slice(&(part.len() as u32).to_be_bytes());
        b.extend_from_slice(part);
    }
    ngfxe_digest::sha256(&b)
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    extern crate std;

    use alloc::vec::Vec;

    use super::*;

    /// A master on the cover's bus, working the lines as the 3220's driver does: a line driven low or released.
    struct Master {
        c: Cover,
        p: Pins,
        out: CoverLines,
    }

    impl Master {
        fn new(attached: bool) -> Master {
            let mut m = Master {
                c: Cover::new(attached),
                p: Pins {
                    scl: None,
                    sda: None,
                    fcint: None,
                    vout: true,
                },
                out: CoverLines::default(),
            };
            m.out = m.c.lines(m.p, 0);
            m
        }
        fn set(&mut self, scl: Option<bool>, sda: Option<bool>) {
            if let Some(v) = scl {
                self.p.scl = (!v).then_some(false);
            }
            self.out = self.c.lines(self.p, 0);
            if let Some(v) = sda {
                self.p.sda = (!v).then_some(false);
            }
            self.out = self.c.lines(self.p, 0);
        }
        fn scl(&mut self, v: bool) {
            self.p.scl = (!v).then_some(false);
            self.out = self.c.lines(self.p, 0);
        }
        fn sda(&mut self, v: bool) {
            self.p.sda = (!v).then_some(false);
            self.out = self.c.lines(self.p, 0);
        }
        fn start(&mut self) {
            self.set(None, Some(true));
            self.scl(true);
            self.sda(false);
            self.scl(false);
        }
        fn stop(&mut self) {
            self.sda(false);
            self.scl(true);
            self.sda(true);
        }
        /// A byte out, MSB first; whether it was acknowledged.
        fn write(&mut self, b: u8) -> bool {
            for i in (0..8).rev() {
                self.sda((b >> i) & 1 != 0);
                self.scl(true);
                self.scl(false);
            }
            self.sda(true);
            self.scl(true);
            let ack = !self.out.sda;
            self.scl(false);
            ack
        }
        /// A byte in; the master acknowledges it or not.
        fn read(&mut self, ack: bool) -> u8 {
            self.sda(true);
            let mut b = 0u8;
            for _ in 0..8 {
                self.scl(true);
                b = (b << 1) | u8::from(self.out.sda);
                self.scl(false);
            }
            self.sda(!ack);
            self.scl(true);
            self.scl(false);
            self.sda(true);
            b
        }
    }

    /// The 3220's first contact: `0x1FC` written as a 10-bit address, a repeated start, the read address, then 26 bytes
    /// read: the cover's negotiation request, then `0xFF` (the bus released). FCINT is released once the request is
    /// read.
    #[test]
    fn the_first_read_at_0x1fc_reads_the_cover_s_request() {
        let mut m = Master::new(true);
        m.start();
        assert!(m.write(0xF2), "the 10-bit address's first byte");
        assert!(m.write(0xFC), "its low byte");
        m.scl(false);
        m.sda(true);
        m.scl(true);
        m.sda(false);
        m.scl(false); // a repeated start
        assert!(m.write(0xF3), "the read address");
        assert!(!m.out.fcint, "a frame waits: FCINT low");
        let got: Vec<u8> = (0..26).map(|i| m.read(i < 25)).collect();
        m.stop();
        assert_eq!(
            (got[0], got[1], got[3], got[6]),
            (link::NEGOTIATE, link::VERSION, 14, 5),
            "{got:x?}"
        );
        assert_eq!(got[13], link::check(link::CHECK_XOR, &got[..13])[0]);
        assert!(got[14..].iter().all(|b| *b == 0xFF), "{got:x?}");
        assert_eq!(m.c.link().state(), link::AWAITING);
        assert!(m.out.fcint, "read whole: FCINT released");
        assert_eq!((m.c.n_selected, m.c.n_read, m.c.n_naks), (2, 26, 0));
        let mut s = alloc::string::String::new();
        m.c.report(&mut s).unwrap();
        assert!(s.contains("addressed=2 unanswered=0 bytes read=26"), "{s}");
    }

    /// Another address, a 7-bit one, or the cover off its contacts or unpowered: no acknowledge.
    #[test]
    fn another_address_or_no_cover_is_not_answered() {
        let mut m = Master::new(true);
        m.start();
        assert!(!m.write(0xF0), "a 10-bit address with other high bits");
        m.stop();
        m.start();
        assert!(m.write(0xF2));
        assert!(!m.write(0xFD), "another low byte");
        m.stop();
        m.start();
        assert!(!m.write(0x3A), "a 7-bit address");
        m.stop();
        let mut off = Master::new(false);
        off.start();
        assert!(!off.write(0xF2), "no cover");
        off.stop();
        assert_eq!(off.c.n_naks, 0, "counted only while powered");
        let mut dark = Master::new(true);
        dark.p.vout = false;
        dark.out = dark.c.lines(dark.p, 0);
        assert!(!dark.c.powered());
        assert!(!dark.out.scl && !dark.out.sda, "the pull-ups are switched with VOUT");
    }

    /// FCINT: low while the cover is clipped on and the phone has released it, high on its pull-up without it; the
    /// phone's own drive wins.
    #[test]
    fn fcint_is_pulled_low_by_a_cover_and_driven_by_the_phone() {
        let mut m = Master::new(true);
        assert!(!m.out.fcint);
        m.c.set_attached(false);
        m.out = m.c.lines(m.p, 0);
        assert!(m.out.fcint);
        m.p.fcint = Some(false);
        m.out = m.c.lines(m.p, 0);
        assert!(!m.out.fcint);
    }

    /// A `cover` section of version 1 is refused at a restore: the reason names the section and both versions, and no
    /// model is touched.
    #[test]
    fn a_version_1_cover_section_is_refused_in_words() {
        use ngfxe_emu_state::registry::Registry;
        use ngfxe_emu_state::{Visit as _, Visitor};
        let mut old = Registry::new();
        old.register("cover", 1).unwrap();
        let mut c = Cover::new(true);
        let buf = old.save(&mut |_: usize, v: &mut dyn Visitor| c.visit(v)).unwrap();
        let mut now = Registry::new();
        now.register("cover", STATE_VERSION).unwrap();
        let mut c2 = Cover::new(false);
        let e = now
            .load(&mut |_: usize, v: &mut dyn Visitor| c2.visit(v), &buf)
            .unwrap_err();
        assert_eq!(e.why, "'cover' was saved by version 1 of its model; this build's is 3");
        assert!(!c2.attached(), "no model touched");
    }

    /// A power cut mid-transfer leaves the target idle; the next power-up is counted.
    #[test]
    fn a_power_cut_resets_the_target() {
        let mut m = Master::new(true);
        m.start();
        assert!(m.write(0xF2));
        m.p.vout = false;
        m.out = m.c.lines(m.p, 0);
        m.p.vout = true;
        m.out = m.c.lines(m.p, 0);
        assert_eq!(m.c.n_power_ups, 2);
        assert_eq!(m.c.phase, IDLE);
    }
}
