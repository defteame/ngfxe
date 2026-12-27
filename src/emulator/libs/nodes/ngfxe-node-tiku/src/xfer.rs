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
use ngfxe_emu_bus::words;
use ngfxe_emu_core::{Origin, Stream};

use crate::dsp_bus::in_sdram;
use crate::fabric::Fab;
use crate::second::Why;
use crate::wiring;

impl Fab {
    /// Runs the channels the running A-DSP's port write started, each at once, then ends each.
    ///
    /// In the A-DSP's second node (`crate::second`) the words that others see go on its record, after the port write, and
    /// so do those read where others write. The SDRAM's are as it last had them: the camera's picture, new in each move,
    /// sets it back once, and the machine's node hands it all the words the move still reads (`Beside::moves`). It goes
    /// home for a move that ends early.
    pub(crate) fn xfer_started(&mut self, pc: u32) {
        while let Some(ch) = self.d.xfer.take_started() {
            let t = self.d.xfer.transfer(ch);
            let (from, to) = t.from_to();
            if self
                .second
                .as_deref()
                .is_some_and(|s| !s.transfers || (!s.moves_in && in_sdram(words::byte_of(from))))
            {
                self.second_home(Why::Transfer, from);
                return;
            }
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
            self.xfer_ends(ch, moved);
        }
    }

    /// The same where the A-DSP is out: its own node has moved all the words, and those others see are the records that
    /// follow the port write's (`crate::beside`). A move that ends early is not on the record.
    pub(crate) fn xfer_moved(&mut self) {
        while let Some(ch) = self.d.xfer.take_started() {
            let t = self.d.xfer.transfer(ch);
            if let Some(b) = self.beside.as_deref_mut() {
                b.moves = (t.from_to().0, u32::from(t.count));
            }
            self.xfer_ends(ch, u64::from(t.count));
        }
    }

    fn xfer_ends(&mut self, ch: usize, moved: u64) {
        self.d.xfer.finished(ch, moved);
        self.d.raise(wiring::ADSP_XFER_END);
        self.lines_stale = true;
        self.levers.dsp_stale = true;
    }
}
