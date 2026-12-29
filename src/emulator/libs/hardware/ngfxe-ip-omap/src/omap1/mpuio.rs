// SPDX-License-Identifier: MPL-2.0

//! The MPU's own pins and the keyboard's lines at [`BASE`] \[C:doc: SPRU679A §2\]. It runs on the sleep clock, so its
//! interrupts can wake a chip whose other clocks stand.
//!
//! **The keyboard.** `KBC_REG` drives the eight open-drain columns, a 0 pulling its column low; `KBR_LATCH` reads the
//! eight rows, pulled high. Any low row, seen for one sleep clock, asks for the keyboard's interrupt while
//! `KBD_MASKIT` is clear; `KBD_INT` reads 1 while that request stands \[C:fw: the keypad drivers of the 9500 (05.22) and
//! the 7710 (4.58.0), whose interrupt routines take 0 for no request and leave; TI's table 19 calls the bit active low\].
//! The rows are the board's: the node gives them each time the columns or the keys change ([`Mpuio::drive_rows`]).
//!
//! **The pins.** `IO_CNTL`'s ones are inputs. An input's change that lasts `GPIO_DEBOUNCING_REG` sleep clocks passes
//! the debouncing. Two sleep clocks later, the third after the change where there is no debouncing \[C:doc: figure 5 on
//! page 19\], it is an event if it goes the way `GPIO_INT_EDGE_REG` asks by then (1 rising) \[S: by then, not when it
//! passes\]. Unmasked events hold the pins' interrupt until `GPIO_INT` is read, which clears them; masked ones wait for
//! their mask to go \[C:doc: §2.5 and §2.6\]. A mask acts from the second sleep clock after its write on, so that an
//! event may still ask until then, and goes at once \[C:doc: §2.6 on page 19 and figure 6 on page 20\]. With the event
//! mode on, an edge of the chosen pin latches all the pins in `GPIO_LATCH_REG` as it passes \[C:doc: §2.7\].
//!
//! `INPUT_LATCH` reads the pins without the debouncing \[C:doc: figure 4\], an output pin as its own level \[S\]. The
//! clocks of a read are not counted, nor any for the keyboard's mask: both act at once \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::since::SinceTwo;

/// Its base \[C:doc: SPRU679A table 11\].
pub const BASE: u32 = 0xFFFB_5000;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The pins the registers have.
pub const PINS: usize = 16;

/// `INPUT_LATCH`, read-only.
pub const INPUT_LATCH: u32 = 0x00;
/// `OUTPUT_REG`.
pub const OUTPUT: u32 = 0x04;
/// `IO_CNTL`: 1 an input.
pub const IO_CNTL: u32 = 0x08;
/// `KBR_LATCH`, read-only.
pub const KBR_LATCH: u32 = 0x10;
/// `KBC_REG`.
pub const KBC: u32 = 0x14;
/// `GPIO_EVENT_MODE_REG`.
pub const EVENT_MODE: u32 = 0x18;
/// `GPIO_INT_EDGE_REG`: 1 a rising edge.
pub const INT_EDGE: u32 = 0x1C;
/// `KBD_INT`, read-only.
pub const KBD_INT: u32 = 0x20;
/// `GPIO_INT`: a read clears what it returns.
pub const GPIO_INT: u32 = 0x24;
/// `KBD_MASKIT`.
pub const KBD_MASKIT: u32 = 0x28;
/// `GPIO_MASKIT`.
pub const GPIO_MASKIT: u32 = 0x2C;
/// `GPIO_DEBOUNCING_REG`.
pub const DEBOUNCING: u32 = 0x30;
/// `GPIO_LATCH_REG`, read-only.
pub const GPIO_LATCH: u32 = 0x34;

/// `GPIO_EVENT_MODE_REG`'s `SET_GPIO_EVENT_MODE`; the pin is in bits 4:1.
pub const SET_EVENT_MODE: u16 = 1 << 0;

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf. It reads version 1, which had an event and a mask act at once and lacks [`Passing`] alone.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mpuio", STATE_VERSION).reading_from(1);

/// What a sleep clock still has to move on, all 0 at rest: the pins' changes from the debouncing to an event, and the
/// masks from their register to the interrupt.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "m->passing.")]
pub struct Passing {
    /// The pins whose change passed the debouncing at the last sleep clock, and at the one before it.
    #[state]
    pub changes: [u16; 2],
    /// `GPIO_MASKIT`'s ones that no sleep clock has seen, and those one has. Neither act yet.
    #[state]
    pub masks: [u16; 2],
    /// The sleep clock that moves them on, 0 for none.
    #[state]
    pub next: u64,
}

impl Passing {
    /// Nothing on its way.
    const NONE: Passing = Passing {
        changes: [0; 2],
        masks: [0; 2],
        next: 0,
    };
}

/// The block.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Mpuio {
    /// The net the keyboard's interrupt drives (wiring).
    #[skip(wiring)]
    pub key_irq: Option<NetId>,
    /// The net the pins' interrupt drives (wiring).
    #[skip(wiring)]
    pub pin_irq: Option<NetId>,
    /// The sleep clock (wiring).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// `OUTPUT_REG`.
    #[state]
    pub out: u16,
    /// `IO_CNTL`.
    #[state]
    pub dir: u16,
    /// `KBC_REG`.
    #[state]
    pub columns: u8,
    /// `GPIO_EVENT_MODE_REG`.
    #[state]
    pub event_mode: u16,
    /// `GPIO_INT_EDGE_REG`.
    #[state]
    pub rising: u16,
    /// `KBD_MASKIT`.
    #[state]
    pub key_mask: bool,
    /// `GPIO_MASKIT`.
    #[state]
    pub pin_mask: u16,
    /// `GPIO_DEBOUNCING_REG`.
    #[state]
    pub debounce: u16,
    /// `GPIO_LATCH_REG`.
    #[state]
    pub latch: u16,
    /// The levels the board drives on the pins.
    #[state]
    pub input: u16,
    /// The pins' levels after the debouncing.
    #[state]
    pub settled: u16,
    /// The pins' events not yet read.
    #[state]
    pub events: u16,
    /// The sleep clock (counted from power-on) each pin's change settles at, 0 for a settled pin.
    #[state]
    pub due: [u64; PINS],
    /// What is on its way from the debouncing and from the mask's register.
    #[state]
    pub passing: SinceTwo<Passing>,
    /// The rows' levels.
    #[state]
    pub rows: u8,
    /// Whether a low row has passed the filter.
    #[state]
    pub pressed: bool,
    /// The sleep clock the filter passes the rows' change at, 0 for none.
    #[state]
    pub rows_due: u64,
    /// Whether the keyboard's interrupt stands.
    #[state]
    pub key_line: bool,
    /// Whether the pins' does.
    #[state]
    pub pin_line: bool,
    /// Whether a write moved the columns since the node last asked.
    #[skip(transient)]
    columns_moved: bool,
}

impl Mpuio {
    /// The block at its reset \[C:doc: tables 12 to 24\], every row high and no pin driven. `OUTPUT_REG`, undefined
    /// after a reset, is 0 \[S\].
    #[must_use]
    pub const fn new(clock: ClockDomain, key_irq: Option<NetId>, pin_irq: Option<NetId>) -> Mpuio {
        Mpuio {
            key_irq,
            pin_irq,
            clock,
            out: 0,
            dir: 0xFFFF,
            columns: 0,
            event_mode: 0,
            rising: 0,
            key_mask: false,
            pin_mask: 0,
            debounce: 0,
            latch: 0,
            input: 0,
            settled: 0,
            events: 0,
            due: [0; PINS],
            passing: SinceTwo(Passing::NONE),
            rows: 0xFF,
            pressed: false,
            rows_due: 0,
            key_line: false,
            pin_line: false,
            columns_moved: false,
        }
    }

    fn clocks_by(&self, t: Time) -> u64 {
        self.clock.edges_by(Time::ZERO, t)
    }

    /// How the chip drives pin `pin`: its level, or `None` for an input.
    #[must_use]
    pub const fn driven(&self, pin: u32) -> Option<bool> {
        let bit = 1u16 << (pin & 15);
        if self.dir & bit == 0 {
            Some(self.out & bit != 0)
        } else {
            None
        }
    }

    /// Whether a write moved the columns since the last call: the node then resolves the matrix again.
    pub const fn take_columns_moved(&mut self) -> bool {
        let m = self.columns_moved;
        self.columns_moved = false;
        m
    }

    /// The board has held pin `pin` at `level` since before the power came: no change to debounce.
    pub const fn stands(&mut self, pin: u32, level: bool) {
        let bit = 1u16 << (pin & 15);
        if level {
            self.input |= bit;
        } else {
            self.input &= !bit;
        }
        self.settled = self.settled & !bit | self.input & bit;
        let p = &mut self.passing.0;
        p.changes = [p.changes[0] & !bit, p.changes[1] & !bit];
    }

    /// The board drives pin `pin` to `level` at `t`.
    pub fn drive(&mut self, pin: u32, level: bool, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        let n = (pin & 15) as usize;
        let bit = 1u16 << n;
        if (self.input & bit != 0) == level {
            return;
        }
        self.input ^= bit;
        self.due[n] = if (self.input ^ self.settled) & bit != 0 {
            self.clocks_by(t) + 1 + u64::from(self.debounce)
        } else {
            0
        };
    }

    /// The matrix gives the rows `rows` at `t`, a 0 a row pulled low.
    pub fn drive_rows(&mut self, rows: u8, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        self.rows = rows;
        self.rows_due = match ((rows != 0xFF) == self.pressed, self.rows_due) {
            (true, _) => 0,
            (false, 0) => self.clocks_by(t) + 1,
            (false, due) => due,
        };
    }

    /// The next sleep clock something settles at, 0 for none.
    fn next_clock(&self) -> u64 {
        self.due
            .iter()
            .copied()
            .chain([self.rows_due, self.passing.0.next])
            .filter(|d| *d != 0)
            .min()
            .unwrap_or(0)
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let now = self.clocks_by(t);
        let mut next = self.next_clock();
        if next == 0 || now < next {
            return;
        }
        while next != 0 && next <= now {
            self.clock_at(next);
            next = self.next_clock();
        }
        self.settle(fx);
    }

    /// What sleep clock `clock` does.
    fn clock_at(&mut self, clock: u64) {
        let p = &mut self.passing.0;
        if p.next == clock {
            // the levels as they stood a clock ago
            let level = self.settled ^ p.changes[0];
            self.events |= p.changes[1] & !(level ^ self.rising) & self.dir;
            p.changes = [0, p.changes[0]];
            p.masks = [0, p.masks[0]];
        }
        for n in 0..PINS {
            if self.due[n] != clock {
                continue;
            }
            self.due[n] = 0;
            let bit = 1u16 << n;
            self.settled ^= bit;
            self.passing.0.changes[0] ^= bit;
            let asked = (self.settled ^ self.rising) & bit == 0 && self.dir & bit != 0;
            if asked && self.event_mode & SET_EVENT_MODE != 0 && usize::from(self.event_mode >> 1 & 15) == n {
                self.latch = self.pins();
            }
        }
        if self.rows_due == clock {
            self.rows_due = 0;
            self.pressed = self.rows != 0xFF;
        }
        let p = &mut self.passing.0;
        let rests = p.changes == [0; 2] && p.masks == [0; 2];
        p.next = if rests { 0 } else { clock + 1 };
    }

    /// The two interrupt lines follow their requests.
    fn settle(&mut self, fx: &mut Effects) {
        let asking = self.events & !self.masks() != 0;
        let mut to = |line: &mut bool, on: bool, net: Option<NetId>| {
            if *line == on {
                return;
            }
            *line = on;
            match net {
                Some(net) if on => fx.raise(net),
                Some(net) => fx.lower(net),
                None => {}
            }
        };
        to(&mut self.key_line, self.pressed && !self.key_mask, self.key_irq);
        to(&mut self.pin_line, asking, self.pin_irq);
    }

    /// The masks that act.
    const fn masks(&self) -> u16 {
        let on_their_way = self.passing.0.masks;
        self.pin_mask & !(on_their_way[0] | on_their_way[1])
    }

    /// The pins as `INPUT_LATCH` reads them.
    const fn pins(&self) -> u16 {
        self.input & self.dir | self.out & !self.dir
    }

    /// The register at `off`, with no read's effect.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        (match off & !3 {
            INPUT_LATCH => self.pins(),
            OUTPUT => self.out,
            IO_CNTL => self.dir,
            KBR_LATCH => self.rows as u16,
            KBC => self.columns as u16,
            EVENT_MODE => self.event_mode,
            INT_EDGE => self.rising,
            KBD_INT => self.key_line as u16,
            GPIO_INT => self.events & !self.masks(),
            KBD_MASKIT => self.key_mask as u16,
            GPIO_MASKIT => self.pin_mask,
            DEBOUNCING => self.debounce,
            GPIO_LATCH => self.latch,
            _ => 0,
        }) as u32
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let v = self.value(a.off);
        if a.off & !3 == GPIO_INT {
            self.events &= self.masks();
            self.settle(fx);
        }
        lanes::read(v, a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let v = lanes::merge(self.value(a.off), a, v) as u16;
        match a.off & !3 {
            OUTPUT => self.out = v,
            IO_CNTL => self.dir = v,
            KBC => {
                self.columns = v as u8;
                self.columns_moved = true;
            }
            EVENT_MODE => self.event_mode = v & 0x1F,
            INT_EDGE => self.rising = v,
            KBD_MASKIT => self.key_mask = v & 1 != 0,
            GPIO_MASKIT => self.mask_pins(v, a.time),
            _ => self.debounce = v & 0x1FF,
        }
        self.settle(fx);
    }

    /// `GPIO_MASKIT` written: a pin masked now stops waiting for its debouncing \[C:doc: §2.6\], and a mask taken away
    /// acts no longer.
    fn mask_pins(&mut self, v: u16, t: Time) {
        let next = self.clocks_by(t) + 1;
        for (n, due) in self.due.iter_mut().enumerate() {
            if v & !self.pin_mask & 1 << n != 0 && *due != 0 {
                *due = next;
            }
        }
        let p = &mut self.passing.0;
        p.masks = [(p.masks[0] | !self.pin_mask) & v, p.masks[1] & v];
        self.pin_mask = v;
        if p.next == 0 && p.masks != [0; 2] {
            p.next = next;
        }
    }
}

regs! {
    /// The block's registers.
    pub const REGS: RegTable<Mpuio> = "OMAP1 MPUIO" {
        0x00 INPUT_LATCH         L1 off r(Mpuio::rd);
        0x04 OUTPUT_REG          L1 off rw(Mpuio::rd, Mpuio::wr);
        0x08 IO_CNTL             L1 off rw(Mpuio::rd, Mpuio::wr);
        0x10 KBR_LATCH           L1 off r(Mpuio::rd);
        0x14 KBC_REG             L1 off rw(Mpuio::rd, Mpuio::wr);
        0x18 GPIO_EVENT_MODE_REG L1 off rw(Mpuio::rd, Mpuio::wr);
        0x1C GPIO_INT_EDGE_REG   L1 off rw(Mpuio::rd, Mpuio::wr);
        0x20 KBD_INT             L1 off r(Mpuio::rd);
        0x24 GPIO_INT            L1 off r(Mpuio::rd);
        0x28 KBD_MASKIT          L1 off rw(Mpuio::rd, Mpuio::wr);
        0x2C GPIO_MASKIT         L1 off rw(Mpuio::rd, Mpuio::wr);
        0x30 GPIO_DEBOUNCING_REG L1 off rw(Mpuio::rd, Mpuio::wr);
        0x34 GPIO_LATCH_REG      L1 off r(Mpuio::rd);
    }
}

impl Device for Mpuio {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.mpuio`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.mpuio",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(self.value(off), off, w))
    }

    /// The registers' reset; the board and the keys drive on. A warm reset leaves `OUTPUT_REG` and `IO_CNTL`
    /// \[C:doc: SPRU678A §3.9\].
    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        let new = Mpuio::new(self.clock, self.key_irq, self.pin_irq);
        let warm = kind != ResetKind::PowerOn;
        *self = Mpuio {
            out: if warm { self.out } else { new.out },
            dir: if warm { self.dir } else { new.dir },
            input: self.input,
            settled: self.settled,
            due: self.due,
            passing: SinceTwo(Passing {
                masks: [0; 2],
                ..self.passing.0
            }),
            rows: self.rows,
            pressed: self.pressed,
            rows_due: self.rows_due,
            key_line: self.key_line,
            pin_line: self.pin_line,
            columns_moved: true,
            ..new
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Mpuio {
    fn next_due(&self) -> Time {
        match self.next_clock() {
            0 => Time::NEVER,
            n => self.clock.edge_time(Time::ZERO, n),
        }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
