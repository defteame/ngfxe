// SPDX-License-Identifier: MPL-2.0

//! The blocks' dues kept between device phases (the switch [`crate::levers::KEPT_DUES`]). The quiet window ends at the
//! earliest of the blocks' next dues and the scheduler's (`Fab::tick_due`); each block's is kept as the last phase
//! worked it out, and worked out again only where the block may have moved since:
//!
//! - an access reached it, or reached a block whose access moves it: the dispatch marks them (`of`), the panel's
//!   tearing for a write to the IRQ controller's mask, the card's slot for a GPIO line that supplies it, the blocks on
//!   PUP's outputs (the infrared, the panel, the radio's lines, the camera, the Bluetooth module), the power chip for
//!   MFI's frames to it, the SDMA's moves for its channels;
//! - something falls due: the phase's ticks act, and what one raises or moves may move another, so every due is worked
//!   out again; and so at a forced phase, after the runner ends the quiet window (its keys, plugs, network and the
//!   rest reach the blocks there), a load, a reset and a switch.
//!
//! So a phase on a touched step before the window's end works out again only what the step's accesses reached. A
//! block's tick before its due changes nothing (the machine's full audit, rule 2), its due with it, but for the CTSI's:
//! a tick that takes an input edge of its sleep clock may start the timing engine (LLE mode, on the first edge), whose
//! events its next acting tick then counts, so a phase whose CTSI took an edge works its due out again; and for the
//! radio's: its paths hear the cell and send to it up to the phase's tick in every phase (the receive window's samples,
//! the FSMs' entries, the network's frames), and its due moves with them, so every phase works it out again. The nets an
//! access raises move no due: they land in the controllers' pending words, which the CTSI's next acting tick is not
//! worked out from (`ngfxe_ip_upp::ctsi::Ctsi::acting_due`), and the IRQ controller's mask, which the tearing's is,
//! moves only by a write.
//!
//! With `kept-dues.check` on (for the tests) every phase works every due out again, counts each kept one that is not the
//! one worked out, and takes the one worked out. Not state.

use ngfxe_emu_bus::DevId;

use crate::devs::id;
use crate::map::{Answer, BLOCKS};

/// The blocks with a due, each a bit.
pub(crate) mod block {
    /// The three PLLs.
    pub(crate) const PLL: u16 = 1 << 0;
    /// The CTSI.
    pub(crate) const CTSI: u16 = 1 << 1;
    /// The power chip.
    pub(crate) const UEM: u16 = 1 << 2;
    /// The UIF's CBUS master.
    pub(crate) const CBUS: u16 = 1 << 3;
    /// The UIF.
    pub(crate) const UIF: u16 = 1 << 4;
    /// The accessory interface (and the infrared on it).
    pub(crate) const ACCIF: u16 = 1 << 5;
    /// The codec interface.
    pub(crate) const CODEC: u16 = 1 << 6;
    /// The radio: MFI's paths, its FSMs, the network's cell.
    pub(crate) const RADIO: u16 = 1 << 7;
    /// The panel's tearing pulse.
    pub(crate) const TEARING: u16 = 1 << 8;
    /// The camera.
    pub(crate) const CAMERA: u16 = 1 << 9;
    /// The Bluetooth module.
    pub(crate) const BT: u16 = 1 << 10;
    /// The memory card's slot.
    pub(crate) const SLOT: u16 = 1 << 11;
    /// The counters (timers).
    pub(crate) const COUNTERS: u16 = 1 << 12;
    /// The accessory line's engine.
    pub(crate) const ACCLINE: u16 = 1 << 13;
    /// The A-DSP's serial port.
    pub(crate) const PCM: u16 = 1 << 14;
    /// USB: the bus and the controller's DMA requests.
    pub(crate) const USB: u16 = 1 << 15;
    /// Every one.
    pub(crate) const ALL: u16 = u16::MAX;
}

/// The blocks with a due.
pub(crate) const BLOCKS_N: usize = 16;

/// The blocks whose due an access to device `dev` may move (a write where `write`).
#[must_use]
pub(crate) fn of(dev: DevId, write: bool) -> u16 {
    use block::*;
    match dev {
        // the NOR, the NAND, the trace window, the A-DSP's RHEA bridge and transfer block: no due; the API RAM's mail
        // raises the CTSI's pending words
        id::OSMO | id::NOR | id::NAND | id::RHEA_ADSP | id::XFER_ADSP => 0,
        d if d == id::API_RAM[0] || d == id::API_RAM[1] => 0,
        _ => match BLOCKS.get(usize::from(dev.0)).map(|b| b.answer) {
            Some(Answer::Ctsi) => CTSI,
            // the GENIO lines: the infrared's shutdown, the panel, the radio's lines, the camera, the Bluetooth module,
            // the accessory line's engine, the USB pull-up
            Some(Answer::Pup) => ACCIF | TEARING | RADIO | CAMERA | BT | ACCLINE | USB,
            Some(Answer::Uif) => UIF | CBUS | CODEC,
            Some(Answer::Accif) => ACCIF | BT,
            Some(Answer::Pll(_)) => PLL,
            // the clock's selection and the SDMA's routing
            Some(Answer::Brain) => ALL,
            Some(Answer::Icv) if write => TEARING,
            // the SDMA's channels: the display port's, the infrared's rings, the card's blocks, the camera's picture, USB's
            Some(Answer::Sdma) => ACCIF | TEARING | CAMERA | SLOT | USB,
            // FUNCIF tells the controller of the cable
            Some(Answer::Usb | Answer::Funcif) => USB,
            Some(Answer::Counter(_)) => COUNTERS,
            // the FM tuner's lines and the card's supply
            Some(Answer::Gpio(_)) => SLOT,
            Some(Answer::Mmc) => SLOT,
            Some(Answer::Ccp) => CAMERA,
            Some(Answer::Dif) => TEARING,
            // MFI's frames to the power chip's DBUS target
            Some(Answer::Mfi) => RADIO | UEM,
            Some(Answer::Scu | Answer::Coder) => RADIO,
            Some(Answer::Pcm) if write => PCM,
            Some(
                Answer::Icv
                | Answer::Ficv
                | Answer::Simif
                | Answer::Sti
                | Answer::DspMif(_)
                | Answer::Mmi(_)
                | Answer::Api(_)
                | Answer::Rhea(_)
                | Answer::DspTimer
                | Answer::DspSio
                | Answer::Pcm
                | Answer::Tc
                | Answer::Gprscip
                | Answer::C349
                | Answer::Latches(_)
                | Answer::Refused(_),
            ) => 0,
            None => ALL,
        },
    }
}

/// The dues kept. Not state.
#[derive(Clone, Debug)]
pub struct Dues {
    /// Each block's due as last worked out, in [`block`]'s order.
    due: [u64; BLOCKS_N],
    /// The blocks whose kept due may have moved: worked out again at the next [`crate::fabric::Fab::tick_due`].
    pub(crate) stale: u16,
    /// The switch: off, every due is worked out at every phase.
    pub(crate) on: bool,
    /// `kept-dues.check`: every due worked out at every phase, and a kept one that differs counted.
    pub(crate) check: bool,
    /// The windows weighed: with every due worked out again, with some kept.
    pub n_weighed: [u64; 2],
    /// With the check on, the kept dues that were not the ones worked out.
    pub n_wrong: u64,
    /// The first of them: the block's index, its kept due and the one worked out.
    pub first_wrong: Option<(usize, u64, u64)>,
    /// Each block's: kept earlier than the one worked out (a phase before it is needed), later.
    pub wrong: [[u64; 2]; BLOCKS_N],
}

impl Default for Dues {
    fn default() -> Dues {
        Dues {
            due: [u64::MAX; BLOCKS_N],
            stale: block::ALL,
            on: true,
            check: false,
            n_weighed: [0; 2],
            n_wrong: 0,
            first_wrong: None,
            wrong: [[0; 2]; BLOCKS_N],
        }
    }
}

impl Dues {
    /// The report's line.
    #[must_use]
    pub fn line(&self) -> alloc::string::String {
        let [all, some] = self.n_weighed;
        let mut s = alloc::format!(
            "dsp-runs  the quiet window weighed {} time(s): every block's due worked out {all}, some kept {some}",
            all + some
        );
        if self.check {
            s.push_str(&alloc::format!(
                "; with the check, {} kept due(s) not the one worked out",
                self.n_wrong
            ));
            if let Some((k, kept, worked)) = self.first_wrong {
                s.push_str(&alloc::format!(
                    " (the first: block {k}, kept {kept}, worked out {worked})"
                ));
            }
            for (k, [early, late]) in self.wrong.iter().enumerate() {
                if early + late != 0 {
                    s.push_str(&alloc::format!("; block {k}: {early} earlier, {late} later"));
                }
            }
        }
        s
    }

    /// Every kept due may have moved.
    pub(crate) fn all_stale(&mut self) {
        self.stale = block::ALL;
    }

    /// The due of block `k` (its bit's index): `worked`, where it was worked out (the block may have moved, `stale`, or
    /// the check is on), else as kept; kept from here. A kept one the check finds not the one worked out is counted.
    #[inline]
    pub(crate) fn take(&mut self, k: usize, worked: Option<u64>, stale: bool) -> u64 {
        let Some(v) = worked else {
            return self.due[k];
        };
        if !stale && v != self.due[k] {
            self.n_wrong += 1;
            self.first_wrong.get_or_insert((k, self.due[k], v));
            self.wrong[k][usize::from(self.due[k] > v)] += 1;
        }
        self.due[k] = v;
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_has_its_bit() {
        assert_eq!(block::ALL.count_ones() as usize, BLOCKS_N);
        let mut d = Dues::default();
        assert_eq!(d.take(3, Some(7), true), 7, "worked out");
        assert_eq!(d.take(3, None, false), 7, "kept");
        assert_eq!(d.take(3, Some(7), false), 7, "the check finds it the same");
        assert_eq!(d.n_wrong, 0);
        assert_eq!(d.take(3, Some(9), false), 9, "the check takes the one worked out");
        assert_eq!(d.n_wrong, 1);
        assert_eq!(d.take(3, Some(5), true), 5, "a block that moved is no wrong one");
        assert_eq!(d.n_wrong, 1);
    }

    #[test]
    fn a_write_to_the_controllers_mask_moves_the_tearing_and_a_read_nothing() {
        let icv = BLOCKS.iter().position(|b| b.answer == Answer::Icv).unwrap();
        let icv = DevId(u16::try_from(icv).unwrap());
        assert_eq!(of(icv, true), block::TEARING);
        assert_eq!(of(icv, false), 0);
        assert_eq!(of(id::NOR, true), 0);
        assert_eq!(of(DevId(u16::MAX), false), block::ALL, "a device the map has not");
    }
}
