// SPDX-License-Identifier: MPL-2.0

//! A call's sound through a Bluetooth headset, in LLE mode: the frames of the DSP's own serial port
//! (`ngfxe_ip_lead3::pcm`), which the 7610's board wires to its Bluetooth chip's voice pins \[C: the schematics, GenIO
//! 11, 12, 14 and 15\].
//!
//! The headset's loudspeaker and microphone are the host's, as the phone's own are: while the chip has a voice link up
//! the DSP's words go to the node's mixer, on a source beside the codec interface's, and the microphone's samples to the
//! DSP as they are, for no part of the phone amplifies them. So the voice never crosses the air's port
//! (`crate::bluetooth`), only the voice link's rise and fall do. Without a voice link the pins carry silence, and what
//! the DSP says is lost.
//!
//! The 6600's DSP uses no serial port: its Bluetooth module's voice comes over the accessory interface's third port
//! \[C:fw: 5.53.0\], which is not joined to the module here.

use ngfxe_part_audio::Mic;

use crate::devs::Devs;
use crate::fabric::Fab;

/// What the headset's microphone hears at node tick `at`, sample `n` of the port's run.
fn heard(mic: &Mic, at: u64, n: u64) -> i16 {
    let mut s = [0i16];
    if mic.is_live() {
        mic.read_heard(at, 0, &mut s);
    } else {
        mic.read(u32::try_from(n).unwrap_or(u32::MAX), &mut s);
    }
    s[0]
}

impl Devs {
    /// Whether the board's Bluetooth chip has a voice link up on the DSP's serial port.
    fn voice_link(&self) -> bool {
        self.bluetooth_uart.as_deref().is_some_and(|b| b.chip.voice())
    }

    /// Whether the DSP listens to a Bluetooth headset's microphone.
    #[must_use]
    pub(crate) fn headset_listens(&self) -> bool {
        self.lle.as_deref().is_some_and(|l| l.pcm.on()) && self.voice_link()
    }
}

impl Fab {
    /// The serial port's frames that ended by `now`: a word each way, the DSP's vector requested by the port
    /// (`crate::dsp::lines`).
    pub(crate) fn voice_tick(&mut self, now: u64) {
        if self.d.lle.as_deref().is_none_or(|l| l.pcm.due() > now) {
            return;
        }
        let link = self.d.voice_link();
        let d = &mut *self.d;
        let Some(l) = d.lle.as_deref_mut() else { return };
        while l.pcm.due() <= now {
            let at = l.pcm.due();
            let word = if link { heard(&d.mic, at, l.pcm.frames) } else { 0 };
            if let Some(clip) = l.pcm.end_frame(word)
                && link
            {
                d.sound.headset(at, &clip);
            }
        }
    }
}
