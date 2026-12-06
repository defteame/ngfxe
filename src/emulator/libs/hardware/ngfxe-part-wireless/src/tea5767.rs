// SPDX-License-Identifier: MPL-2.0

//! The TEA5767 FM tuner (Philips TEA5767HN, N356 on the TIKU EDGE boards and on the UPP boards that fit it: the 6220,
//! 6610i, 7250i and 5140), on a three-wire bus the firmware bit-bangs over pins. The TIKU boards wire the bus's enable
//! to a separate pin; the UPP boards have none, and their node holds the enable on.
//!
//! What the firmware does \[C:fw: the 6230's 05.50\]: its presence test (`0x7207C`) is the 6220's. It enables the bus
//! (its line 1), raises W/R, writes `3A AA 60 10 00` most significant bit first (DATA set, then CLOCK up and down),
//! lowers W/R to open the read frame, samples forty bits each after CLOCK rises, and wants the PLL word back:
//! `(read[0] & 0x3F) == 0x3A` and `read[1] == 0xAA`. A pass writes a standby frame (the fourth byte's STBY) and lowers
//! the enable. The self-test (`0x987D6`) sends a wake-up frame (`0x7226A`), runs the presence test, then on a pass
//! sends the standby frame twice. Every exchange raises the enable first and lowers it last.
//!
//! The model is the chip's five write registers behind the pin kit's three-wire decoder
//! ([`ngfxe_emu_core::pins::three_wire`]; W/R's write level is the board's, frames are five bytes). A closed write
//! frame stores its whole bytes (a short frame its first ones). The read frame is the air's ([`Air`]): a function of
//! the five registers and, off-station, the board's two status bytes, which the node lends. The air is a plain function
//! \[S\] because the read frame follows from the registers alone; the stations are [`crate::air`]'s
//! ([`crate::air::read_frame`]).
//!
//! While the enable is off the chip ignores the lines and drives nothing. When it comes on the chip starts afresh from
//! the lines as they stand: in a write frame if W/R is at its write level, else answering its read frame on DATA \[S:
//! the enable gates the chip's inputs, so it sees lines it had not seen as edges from idle; 05.50's radio self-test
//! opens with a wake-up frame (`0x7226A`, STBY cleared) whose enable rises with W/R high since the boot, a frame the
//! 6220's ungated receiver takes\]. A node with no enable line fits the chip enabled and feeds it each edge
//! ([`Tea5767::edge`]) as its pins' observer sees them.
//!
//! State: the decoder's bit state is the kit's section (`three_wire`); the chip's registers, enable and counts are
//! [`SECTION`] ([`Chip`]'s visit). The board's status bytes are a fact compared on load.

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::three_wire::{Config, Lines, Role, ThreeWire, ThreeWireTarget};
use ngfxe_emu_state::Visit;

/// The read frame the air answers for the five write registers and the board's two status bytes off the air.
pub type Air = fn(&[u8; 5], [u8; 2]) -> [u8; 5];

/// The frame's length: five bytes each way (the part's).
pub const FRAME: u8 = 5;

/// The `tea5767` section's version.
pub const STATE_VERSION: u32 = 1;
/// The chip's section leaf (`tiku.tea5767` on the TIKU node; `tea5767` on a one-node UPP board).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tea5767", STATE_VERSION);

/// The presence test's write frame \[C:fw\].
pub const PRESENCE: [u8; 5] = [0x3A, 0xAA, 0x60, 0x10, 0x00];

/// The air as a chip holds it (wiring): two compare equal whatever they point at, so a chip's equality is its state's.
#[derive(Copy, Clone)]
pub struct Lent(pub Air);

impl PartialEq for Lent {
    fn eq(&self, _: &Lent) -> bool {
        true
    }
}

impl Eq for Lent {}

impl core::fmt::Debug for Lent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Lent(..)")
    }
}

/// How a board fits the chip.
#[derive(Copy, Clone, Debug)]
pub struct TunerConfig {
    /// The level of W/R that opens a write frame.
    pub write_level: bool,
    /// The level of the enable line that turns the bus on.
    pub enable_level: bool,
    /// The read frame's status bytes 3 and 4 off the air (the part's literal).
    pub status: [u8; 2],
    /// The air, lent by the node.
    pub air: Air,
}

/// The chip behind the decoder: its registers and the air.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Chip {
    /// The read frame's status bytes off the air.
    #[fact("the part's: the read frame's status bytes off the air")]
    #[wire(bytes)]
    status: [u8; 2],
    /// The air (wiring).
    #[skip(wiring)]
    air: Lent,
    /// The five write registers.
    #[state]
    reg: [u8; 5],
    /// Five-byte write frames taken.
    #[state]
    frames: u64,
    /// Shorter ones.
    #[state]
    short: u64,
    /// The bus is on.
    #[state]
    enabled: bool,
    /// Edges the chip ignored, its bus off.
    #[state]
    ignored: u64,
    /// W/R as [`Tea5767::sense`] last saw it.
    #[state]
    seen_wr: bool,
    /// CLOCK as it last saw it.
    #[state]
    seen_clk: bool,
    /// DATA as it last saw it.
    #[state]
    seen_data: bool,
}

impl Chip {
    /// The lines as [`Tea5767::sense`] last saw them.
    const fn seen(&self) -> Lines {
        Lines {
            wr: self.seen_wr,
            clk: self.seen_clk,
            data: self.seen_data,
        }
    }
}

impl ThreeWireTarget for Chip {
    fn write_frame(&mut self, bytes: &[u8], _fx: &mut Effects) {
        let n = bytes.len().min(self.reg.len());
        self.reg[..n].copy_from_slice(&bytes[..n]);
        if n == self.reg.len() {
            self.frames = self.frames.wrapping_add(1);
        } else {
            self.short = self.short.wrapping_add(1);
        }
    }

    fn read_frame(&mut self, out: &mut [u8]) {
        let frame = (self.air.0)(&self.reg, self.status);
        let n = out.len().min(frame.len());
        out[..n].copy_from_slice(&frame[..n]);
    }
}

/// The tuner: the chip, its bus's decoder and the bus's enable. Two sections: the chip's ([`SECTION`]) and the
/// decoder's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tea5767 {
    /// The chip: its section.
    pub chip: Chip,
    /// The bus's decoder: its section.
    pub bus: ThreeWire,
    /// The enable line's level that turns the bus on (wiring).
    enable_level: bool,
}

impl Tea5767 {
    /// The tuner of `cfg`, its registers cleared, the lines standing at `lines` and the enable line at `enable`.
    #[must_use]
    pub fn new(cfg: &TunerConfig, lines: Lines, enable: bool) -> Tea5767 {
        let mut chip = Chip {
            status: cfg.status,
            air: Lent(cfg.air),
            reg: [0; 5],
            frames: 0,
            short: 0,
            enabled: enable == cfg.enable_level,
            ignored: 0,
            seen_wr: lines.wr,
            seen_clk: lines.clk,
            seen_data: lines.data,
        };
        let bus = match ThreeWire::new(
            Config {
                write_level: cfg.write_level,
                frame: FRAME,
            },
            lines,
            &mut chip,
        ) {
            Some(b) => b,
            None => unreachable!("a five-byte frame is within the decoder's"),
        };
        Tea5767 {
            chip,
            bus,
            enable_level: cfg.enable_level,
        }
    }

    /// The bus is on.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.chip.enabled
    }

    /// The five write registers.
    #[must_use]
    pub const fn registers(&self) -> &[u8; 5] {
        &self.chip.reg
    }

    /// Edges ignored while the bus was off.
    #[must_use]
    pub const fn ignored(&self) -> u64 {
        self.chip.ignored
    }

    /// The master moved `role`'s line; `lines` are the three as it now leaves them (the kit's decoder's rule). Ignored
    /// while the bus is off.
    pub fn edge(&mut self, role: Role, lines: Lines, fx: &mut Effects) {
        if self.chip.enabled {
            self.bus.edge(role, lines, &mut self.chip, fx);
        } else {
            self.chip.ignored = self.chip.ignored.wrapping_add(1);
        }
    }

    /// The enable line moved to `level`, the three lines standing at `lines`. Coming on, the chip starts afresh from
    /// them, the decoder's counts kept.
    pub fn enable(&mut self, level: bool, lines: Lines) {
        let on = level == self.enable_level;
        if on && !self.chip.enabled {
            let b = &self.bus;
            let counts = (b.n_write_frames, b.n_short_frames, b.n_read_frames);
            if let Some(fresh) = ThreeWire::new(b.config, lines, &mut self.chip) {
                self.bus = fresh;
                (self.bus.n_write_frames, self.bus.n_short_frames, self.bus.n_read_frames) = counts;
            }
        }
        self.chip.enabled = on;
    }

    /// The board's lines after a write that may have moved them: `now` the three bus lines as the master leaves them,
    /// `enable` the enable line's level. Each line that moved since the last call is an edge, in the order W/R, CLOCK,
    /// DATA (the pins' order on the board); an enable coming on applies before them, one going off after \[S: no block
    /// moves the enable and a bus line in one write on the boards read\]. Returns what the chip drives on DATA.
    pub fn sense(&mut self, now: Lines, enable: bool, fx: &mut Effects) -> Option<bool> {
        let on = enable == self.enable_level;
        let seen = self.chip.seen();
        if on && !self.chip.enabled {
            self.enable(enable, seen);
        }
        for (role, moved) in [
            (Role::WriteRead, now.wr != seen.wr),
            (Role::Clock, now.clk != seen.clk),
            (Role::Data, now.data != seen.data),
        ] {
            if moved {
                self.edge(role, now, fx);
            }
        }
        (self.chip.seen_wr, self.chip.seen_clk, self.chip.seen_data) = (now.wr, now.clk, now.data);
        if !on && self.chip.enabled {
            self.enable(enable, now);
        }
        self.drive()
    }

    /// What the chip drives on DATA: the decoder's bit in a read frame, nothing while the bus is off.
    #[must_use]
    pub const fn drive(&self) -> Option<bool> {
        if self.chip.enabled { self.bus.drive() } else { None }
    }

    /// A reset of the chip's supply: the registers cleared; the counts kept, as a run's record.
    pub const fn reset(&mut self) {
        self.chip.reg = [0; 5];
    }

    /// The tuner's report line: its frames and registers.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let r = &self.chip.reg;
        writeln!(
            f,
            "tea5767: write-frames={} short={} read-frames={} ignored={} enabled={} reg={:02X} {:02X} {:02X} {:02X} {:02X}",
            self.chip.frames,
            self.chip.short,
            self.bus.n_read_frames,
            self.chip.ignored,
            u8::from(self.chip.enabled),
            r[0],
            r[1],
            r[2],
            r[3],
            r[4]
        )
    }
}
