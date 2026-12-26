// SPDX-License-Identifier: MPL-2.0

//! The FM radio in stereo, on a phone whose accessory line is fitted (`crate::accline`: a stereo headset names itself
//! there):
//!
//! - the headset's amplifier, the LM4855 of the 6220, the 6610i and the 7250i, on its three GenIO lines ([`HeadsetAmp`],
//!   the `lm4855` section). It takes the receiver's left and right by itself, so its paths say whether the headset has
//!   them. On the 5140 the power chip's registers do (`ngfxe_pmic_uem::Uem::fm_stereo`);
//! - a second mixer, for half the difference of left and right ([`Side`], the `audio.side` section). The first keeps
//!   the mean, which is what a phone without the line plays, sample for sample.
//!
//! Both sections are optional: a snapshot made without them restores, the amplifier with every path off until the
//! phone next sets it, so a radio playing then is heard as the mean until it does.

use alloc::boxed::Box;

use ngfxe_emu_core::{Leaf, leaf};
use ngfxe_emu_state::Visitor;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_part_audio::{Audio, Lm4855};

/// The second mixer's section.
pub const SIDE_SECTION: Leaf = leaf!("audio", "side", ngfxe_part_audio::mixer::STATE_VERSION);

/// The GenIO lines of a board's headset amplifier.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct HeadsetAmpPins {
    /// ENB.
    pub enable: u8,
    /// CLK.
    pub clk: u8,
    /// DATA.
    pub data: u8,
}

/// The amplifier on its lines.
#[derive(Clone, Debug)]
pub struct HeadsetAmp {
    chip: Lm4855,
    pins: HeadsetAmpPins,
    /// A load visited the section.
    loaded: bool,
}

impl HeadsetAmp {
    /// The amplifier at power-on, its lines as `pup` has them.
    #[must_use]
    pub const fn new(pins: HeadsetAmpPins, pup: &Pup) -> HeadsetAmp {
        HeadsetAmp {
            chip: Lm4855::new(pup.out(pins.enable as u32), pup.out(pins.clk as u32)),
            pins,
            loaded: false,
        }
    }

    /// GenIO `pin` moved on `pup`; a pin that isn't the amplifier's is ignored.
    pub(crate) fn pin(&mut self, pin: u32, pup: &Pup) {
        let p = self.pins;
        if [p.enable, p.clk, p.data].map(u32::from).contains(&pin) {
            self.chip.lines(
                pup.out(u32::from(p.enable)),
                pup.out(u32::from(p.clk)),
                pup.out(u32::from(p.data)),
            );
        }
    }

    /// The chip.
    #[must_use]
    pub const fn chip(&self) -> &Lm4855 {
        &self.chip
    }

    /// The `lm4855` section.
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        ngfxe_emu_state::Visit::visit(&mut self.chip, v);
        self.loaded |= v.loading();
    }
}

/// The second mixer: half the difference of the phone's left and right.
#[derive(Clone, Debug)]
pub struct Side {
    /// The mixer, with the first one's sources.
    pub mixer: Audio,
    /// A load visited the section.
    loaded: bool,
}

impl Side {
    /// A mixer beside `mean`, empty.
    #[must_use]
    pub fn new(mean: &Audio) -> Side {
        Side {
            mixer: mean.beside(),
            loaded: false,
        }
    }

    /// The `audio.side` section.
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        ngfxe_emu_state::Visit::visit(&mut self.mixer, v);
        self.loaded |= v.loading();
    }
}

/// What a phone that can play its radio in stereo has beside its mixer.
#[derive(Clone, Debug)]
pub struct Stereo {
    /// The headset's amplifier, where the board has one; without it the power chip has both outputs.
    pub amp: Option<HeadsetAmp>,
    /// The second mixer.
    pub side: Side,
}

impl Stereo {
    /// The parts of a board with the amplifier's lines `pins`, beside the mixer `mean`.
    #[must_use]
    pub fn new(pins: Option<HeadsetAmpPins>, pup: &Pup, mean: &Audio) -> Box<Stereo> {
        Box::new(Stereo {
            amp: pins.map(|p| HeadsetAmp::new(p, pup)),
            side: Side::new(mean),
        })
    }

    /// A load begins.
    pub(crate) fn loading(&mut self) {
        self.side.loaded = false;
        if let Some(a) = &mut self.amp {
            a.loaded = false;
        }
    }

    /// A load ended: what it held no section of is as at power-on, the mixer as far as `mean`.
    pub(crate) fn loaded(&mut self, pup: &Pup, mean: &Audio) {
        if !core::mem::take(&mut self.side.loaded) {
            self.side = Side::new(mean);
        }
        if let Some(a) = &mut self.amp
            && !core::mem::take(&mut a.loaded)
        {
            *a = HeadsetAmp::new(a.pins, pup);
        }
    }

    /// The amplifier's `lm4855` report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let Some(a) = &self.amp else { return Ok(()) };
        let on = |x: bool| if x { "on" } else { "off" };
        let p = a.chip.paths();
        writeln!(
            f,
            "lm4855    loudspeaker {}, headset {}, the radio's left and right {}, volume step {}",
            on(p.loudspeaker),
            on(p.headset),
            on(p.pair),
            a.chip.step()
        )
    }
}
