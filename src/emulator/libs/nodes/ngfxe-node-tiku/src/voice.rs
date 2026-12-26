// SPDX-License-Identifier: MPL-2.0

//! A call's sound through a Bluetooth headset: the frames of the A-DSP's own serial port (`ngfxe_ip_lead3::pcm`), which
//! the board wires to its Bluetooth module's voice pins, a word a sample both ways.
//!
//! What 05.50's A-DSP does \[C:fw\]: it starts the port when the call's sound goes to a headset (`0x808D58`), with the
//! frame sync left to the module, so there are frames only while the module has a voice link up \[S: BlueCore2 clocks its
//! voice pins for a voice link alone\]. The port's two interrupts are the CTSI's ([`RECEIVED`], [`SENT`]): the program
//! unmasks the first (`CTSIADSPIMCR6` ← `0x4000`, port `0x40BD`), and vector 5's handler, which the A-DSP copies into its
//! memory for a call (flash `0x83C0BB`), tests it in `CTSIIIDR6`, moves one word each way and acknowledges both.
//!
//! A word carries thirteen bits, its sign carried up: the handler moves what it says three bits down before
//! `DSPSIODXR` (`0x83BF67`) and what it read from `DSPSIODRR` three up (`0x83BF82`) \[C:fw\].
//!
//! The headset's loudspeaker and microphone are the host's, as the phone's own are: the A-DSP's words go to the node's
//! mixer, on the codec interface's source, which is silent meanwhile (a source of its own would move the mixer's
//! section), and the microphone's samples to the A-DSP with the headset's own faint noise ([`headset_mic`]), else as they
//! are, for no part of the phone amplifies them. So the voice never crosses the air's port (`crate::bluetooth`), only the
//! voice link's rise and fall do.

use ngfxe_ip_lead3::pcm::{CLIP, RATE_HZ};
use ngfxe_part_audio::headset_mic;

use crate::devs::Devs;
use crate::fabric::Fab;

/// A frame's word received: (bank, bit) of the CTSI, `CTSIIIDR6` bit 14 \[C:fw\].
pub const RECEIVED: (u32, u32) = (5, 14);
/// A frame's word sent: `CTSIIIDR6` bit 15 \[C:fw: masked, and acknowledged at each frame; S: which of the two it is\].
pub const SENT: (u32, u32) = (5, 15);
/// The bits of a sample a word on the pins leaves out \[C:fw\].
const SHIFT: u32 = 3;

/// The pins' word for the sample `heard`.
pub(crate) const fn to_pins(heard: i16) -> i16 {
    heard >> SHIFT
}

/// The sample of the pins' word `said`; one past thirteen bits is held at the end of the range.
pub(crate) fn from_pins(said: i16) -> i16 {
    said.saturating_mul(1 << SHIFT)
}

impl Devs {
    /// Whether the A-DSP listens to a Bluetooth headset's microphone.
    #[must_use]
    pub(crate) fn headset_listens(&self) -> bool {
        self.pcm.on() && self.pcm.synced()
    }

    /// Ends the port's running frame with what the headset's microphone makes of the sound `heard`, and raises its two
    /// interrupts. The clip of what the headset says, once this frame fills it, behind the sample before.
    pub(crate) fn voice_frame(&mut self, heard: i16) -> Option<[i16; CLIP + 1]> {
        let word = to_pins(headset_mic(heard, self.pcm.frames));
        let clip = self.pcm.end_frame(word);
        for (bank, bit) in [RECEIVED, SENT] {
            let _ = self.ctsi.raise_at(bank, bit);
        }
        clip.map(|c| c.map(from_pins))
    }
}

impl Fab {
    /// The voice's words both ways up to `now`, and the module's voice link followed. A board without a module has none.
    pub(crate) fn voice_tick(&mut self, now: u64) {
        const { assert!(2 * RATE_HZ == ngfxe_part_audio::AUDIO_RATE) }
        let d = &mut *self.d;
        let Some(link) = d.bt.as_deref().map(|b| b.chip.voice()) else {
            return;
        };
        let mut any = false;
        while d.pcm.due() <= now {
            let at = d.pcm.due();
            let heard = d.mic.sample(at, d.pcm.frames);
            if let Some(clip) = d.voice_frame(heard) {
                // a full queue refuses the clip and counts it
                let _ = d.audio.stream(crate::codec::SOURCE, at, &clip);
            }
            any = true;
        }
        any |= d.pcm.synced() != link;
        d.pcm.sync(now, link);
        if any {
            // its due moved with no access to it
            self.dues.stale |= crate::dues::block::PCM;
            self.beside_hears_on();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{from_pins, to_pins};

    #[test]
    fn a_word_carries_thirteen_bits() {
        assert_eq!((to_pins(-32_768), to_pins(32_767), to_pins(-1)), (-4_096, 4_095, -1));
        assert_eq!((from_pins(-4_096), from_pins(4_095)), (-32_768, 32_760));
        assert_eq!((from_pins(4_096), from_pins(i16::MIN)), (i16::MAX, i16::MIN));
    }
}
