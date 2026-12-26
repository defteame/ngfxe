// SPDX-License-Identifier: MPL-2.0

//! A call's sound through a Bluetooth headset, in LLE mode, a word a sample both ways, by the board's Bluetooth part:
//!
//! - the frames of the DSP's own serial port (`ngfxe_ip_lead3::pcm`), which the 7610's board wires to its Bluetooth
//!   chip's voice pins \[C: the schematics, GenIO 11, 12, 14 and 15\]. The DSP makes them, link or no link;
//! - the words of the accessory interface's third port (`ngfxe_ip_upp::accif::lvoice`), which the 6600's DSP exchanges
//!   with its Bluetooth module \[C:fw: 5.53.0\]. The module makes them, while its voice link is up.
//!
//! The headset's loudspeaker and microphone are the host's, as the phone's own are: while the chip has a voice link up
//! the DSP's words go to the node's mixer, on a source beside the codec interface's, and the microphone's samples to the
//! DSP as they are, for no part of the phone amplifies them. So the voice never crosses the air's port
//! (`crate::bluetooth`), only the voice link's rise and fall do. Without a voice link the serial port's pins carry
//! silence, and what the DSP says there is lost.

use ngfxe_emu_bus::DeviceSet;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_upp::accif::lvoice::LVoice;
use ngfxe_ip_upp::accif::{LBRSR, LRBCCR, LRXR, LSCR, LSSR, LTXR};
use ngfxe_part_audio::Mic;

use crate::devs::Devs;
use crate::fabric::Fab;
use crate::wiring;

/// The registers of the accessory interface's third port that the 6600's DSP drives itself
/// (`ngfxe_ip_upp::accif::lvoice`).
const PORT: [u32; 6] = [LTXR, LRXR, LSSR, LSCR, LBRSR, LRBCCR];

/// Whether the accessory interface's register at `off` is one of the voice's, which go with the DSP (`crate::second`).
pub(crate) fn owns(off: u32) -> bool {
    PORT.contains(&(off & !1))
}

/// The third port as the DSP finds it, copied: its registers, and the module's words in time where the board has one.
pub(crate) struct VoicePort([u16; PORT.len()], Option<LVoice>);

impl VoicePort {
    /// Its bytes, for a DSP's node with memory of its own (`crate::wire`); both sides have the same board.
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        for r in &mut self.0 {
            v.u16(r);
        }
        if let Some(words) = &mut self.1 {
            words.visit(v);
        }
    }
}

/// What the headset's microphone hears at node tick `at`, sample `n` of the voice's run.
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

    /// The third port, copied.
    pub(crate) fn voice_port(&self) -> VoicePort {
        VoicePort(
            PORT.map(|r| self.accif.reg[(r >> 1) as usize]),
            self.bluetooth.as_deref().map(|b| b.voice.clone()),
        )
    }

    /// Takes such a copy for its own.
    pub(crate) fn set_voice_port(&mut self, p: VoicePort) {
        for (r, v) in PORT.into_iter().zip(p.0) {
            self.accif.reg[(r >> 1) as usize] = v;
        }
        if let (Some(b), Some(v)) = (self.bluetooth.as_deref_mut(), p.1) {
            b.voice = v;
        }
    }

    /// Whether the DSP listens to a Bluetooth headset's microphone.
    #[must_use]
    pub(crate) fn headset_listens(&self) -> bool {
        let port = self.lle.as_deref().is_some_and(|l| l.pcm.on()) && self.voice_link();
        port || self.bluetooth.as_deref().is_some_and(|b| b.chip.voice())
    }
}

impl Fab {
    /// Whether a Bluetooth headset is at the DSP's serial port. The DSP's own node (`crate::second`) is told, for its
    /// Bluetooth chip never runs.
    pub(crate) fn voice_link(&self) -> bool {
        match self.second.as_deref() {
            Some(s) => s.voice,
            None => self.d.voice_link(),
        }
    }

    /// The voice's words both ways up to `now`.
    pub(crate) fn voice_tick(&mut self, now: u64) {
        self.serial_voice(now);
        self.accessory_voice(now);
    }

    /// The serial port's frames that ended by `now`: a word each way, the DSP's vector requested by the port
    /// (`crate::dsp::lines`).
    fn serial_voice(&mut self, now: u64) {
        if self.d.lle.as_deref().is_none_or(|l| l.pcm.due() > now) {
            return;
        }
        let link = self.voice_link();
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

    /// The third port's words that came by `now`, each in `LRXR` with the port's receive interrupt, `LTXR`'s taken for
    /// it.
    fn accessory_voice(&mut self, now: u64) {
        let d = &mut *self.d;
        let Some(b) = d.bluetooth.as_deref_mut().filter(|b| b.voice.due() <= now) else {
            return;
        };
        while b.voice.due() <= now {
            let at = b.voice.due();
            let heard = heard(&d.mic, at, b.voice.words);
            let (word, clip) = b.voice.exchange(d.accif.reg[(LTXR >> 1) as usize], heard);
            d.accif.reg[(LRXR >> 1) as usize] = word;
            if let Some(clip) = clip {
                d.sound.headset(at, &clip);
            }
        }
        self.d.raise(wiring::LPORT_RX);
        self.drain();
    }
}
