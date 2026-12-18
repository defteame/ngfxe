// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's transfer block's moves (`ngfxe_ip_tiku::xfer`, on the A-DSP's I/O view at port `0x1800`): a channel the
//! A-DSP starts moves its words at once, word by word through the A-DSP's own view of its data space, so its internal
//! RAM, its flash window, the MCU's SDRAM, its API RAM and the DSPs' shared RAM answer as they answer its core \[S: the
//! block's own path to those memories is unread\]. Then the channel ends: its bit in `DONE`, and the CTSI's bank 5
//! bit 15 ([`wiring::ADSP_XFER_END`]), which the A-DSP's vector 6 serves (`crate::dsp`'s routes) \[C:fw: the transfer
//! task unmasks that bit for the A-DSP at its start; the end handler, `0x023663` on vector 6, acknowledges it\].
//!
//! 05.50 uses it for video and for music \[C:run\]. A recording's first request loads 866 words of the encoder's table
//! from the flash window into the internal RAM, then the picture comes in 2,048-word pieces from the camera's buffer in
//! the SDRAM; a clip's playback loads the decoder's table, 2,634 words, the same way and puts each picture out to the
//! SDRAM in 2,048-word pieces. A track at 44.1 kHz has its output's table, 390 words, come from the flash window the
//! same way: the service task hands the block any copy longer than 120 words. A word the A-DSP's view does not reach
//! ends the move there, said in a line; the channel ends all the same, with no error raised \[S\]. The move takes no
//! time (the known-limitations row `ngfxe-ip-tiku::xfer`).

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_core::{Origin, Stream};

use crate::fabric::Fab;
use crate::wiring;

impl Fab {
    /// Runs the channels the running A-DSP's port write started, each at once, then ends each.
    pub(crate) fn xfer_started(&mut self, pc: u32) {
        while let Some(ch) = self.d.xfer.take_started() {
            let t = self.d.xfer.transfer(ch);
            let (from, to) = t.from_to();
            let at = Origin { pc, lr: 0, mode: 0 };
            let mut moved = 0u64;
            for i in 0..u32::from(t.count) {
                let (a, b) = (from.wrapping_add(i), to.wrapping_add(i));
                let r = C55xBus::read(self, a, at).and_then(|w| C55xBus::write(self, b, w, at));
                if r.is_err() {
                    self.cx.fx.print(
                        Stream::Stderr,
                        format_args!(
                            "XFER     the A-DSP's transfer channel {ch} stops at word {moved} of {}: data word 0x{a:06X} \
                             to 0x{b:06X} is out of its reach (pc=0x{pc:06X})",
                            t.count
                        ),
                    );
                    break;
                }
                moved += 1;
            }
            self.d.xfer.finished(ch, moved);
            self.d.raise(wiring::ADSP_XFER_END);
            self.lines_stale = true;
            self.levers.dsp_stale = true;
        }
    }
}
