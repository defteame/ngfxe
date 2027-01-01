// SPDX-License-Identifier: MPL-2.0

//! The codec's words taken late ([`Fab::words_to`]): a run-time switch ([`crate::levers::LATE_WORDS`]), never state.
//!
//! While the phone plays, the codec takes a word from its serial port every few microseconds and the DSP's DMA puts the
//! next one there; until a buffer ends nobody else hears of it. A device phase for each would cut the DSP's run each
//! time. So beside a sleeping MPU ([`Fab::dsp_alone`]) the DSP runs on over the words that tell nobody, and they go
//! before anything that could see them: the DSP's access to a port, its store into what the DMA has yet to send, its
//! `IDLE`, its own blocks' turn, the end of its run. Each goes at its own time with all that belongs to it, so the
//! machine is the same with the switch and without.
//!
//! **The order.** A device phase that finds the DSP within its beat ([`BEAT`]) leaves it alone, so a word goes before
//! the bundles of the beat it starts in and after those of the beats before. A late word goes as if it had gone there:
//! what a bundle could see is every word up to its beat's end ([`Fab::words_first`]).
//!
//! **Which words.** Those before the first whose piece of the DMA's work ends a block or brings an interrupt
//! ([`DspDma::untold`]), while the port sends without a pause ([`Mcbsp::steady`]) and its interrupt, where each word
//! raises it, is masked at both processors' handlers. The DSP reaches those as any port, and the MPU sleeps.
//!
//! [`BEAT`]: crate::dsp_run::BEAT
//! [`DspDma::untold`]: ngfxe_ip_omap::omap1::dsp::dma::DspDma::untold
//! [`Mcbsp::steady`]: ngfxe_ip_omap::omap1::mcbsp::Mcbsp::steady

use core::ops::Range;

use ngfxe_emu_core::{Time, Timed as _};
use ngfxe_ip_omap::omap1::dsp::dma::CHANNELS;

use crate::dsp_bus::holds;
use crate::dsp_run::BEAT;
use crate::fabric::Fab;
use crate::wiring::dma::MCBSP1;
use crate::wiring::{dsp, l2};

/// The transmitter's line at both DMAs.
const LINE: u16 = MCBSP1[0] as u16;
/// As many words may be late together at most, some hundred microseconds of them: a run beside the other node is
/// shorter. The DSP's stores into three times as many are not a block's to make, so these are few and seldom others.
const MOST: u64 = 32;

/// The words that may be late.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Late {
    /// The switch.
    pub(crate) on: bool,
    /// A word that starts before this may be late now; [`Time::ZERO`] where none may.
    until: Time,
    /// The DSP's words the DMA sends with them, and some before and after: a store there is not a block's to make.
    from: [Range<u32>; 2],
    /// Words that went late.
    n: u64,
}

impl Default for Late {
    fn default() -> Late {
        Late {
            on: true,
            until: Time::ZERO,
            from: [0..0, 0..0],
            n: 0,
        }
    }
}

impl Late {
    /// Whether the DMA may have the DSP's word at `word` yet to send.
    #[inline]
    pub(crate) fn sends(&self, word: u32) -> bool {
        self.from[0].contains(&word) || self.from[1].contains(&word)
    }

    /// Whether one of `words` is one of those.
    pub(crate) fn sends_of(&self, words: &Range<u32>) -> bool {
        self.from.iter().any(|f| f.start < words.end && words.start < f.end)
    }

    /// Whether each of `words` is one of those.
    fn has(&self, words: &[Range<u32>; 2]) -> bool {
        let within = |w: &Range<u32>, f: &Range<u32>| f.start <= w.start && w.end <= f.end;
        words.iter().zip(&self.from).all(|(w, f)| w.is_empty() || within(w, f))
    }

    /// The DSP's translator is another one, or starts anew: it is told what to watch again.
    pub(crate) fn unwatched(&mut self) {
        self.from = [0..0, 0..0];
    }
}

impl Fab {
    /// The earliest time a model beside the DSP and its blocks is due, the codec's words that may be late left out; from
    /// here to [`Fab::words_end`] they are.
    pub(crate) fn words_late(&mut self) -> Time {
        match self.words_untold() {
            Some(until) if until > self.devs_due => {
                self.late.until = until;
                until.min(self.rest_due)
            }
            _ => {
                if !self.late.from.iter().all(Range::is_empty) {
                    self.late.unwatched();
                    let _ = self.watches();
                }
                self.devs_due
            }
        }
    }

    /// The time before which each of the codec's words tells nobody anything; `None` where the next one may.
    fn words_untold(&mut self) -> Option<Time> {
        let port = &self.d.mcbsps[0];
        if !self.late.on || port.next_due() != self.devs_due {
            return None;
        }
        let side = &self.d.side;
        let (clock, untold) = (side.clock?, side.dma.untold(LINE, MOST)?);
        let word = port.steady(untold.events + 1)?;
        // a piece ends before the next word asks, and nobody else waits for the line
        let piece = clock.edge_time(Time::ZERO, untold.clocks + 1).0;
        let there = |r: &Range<u32>| r.is_empty() || holds(untold.port, r.start) && holds(untold.port, r.end - 1);
        if untold.events == 0
            || !untold.bytes.iter().all(there)
            || piece >= word.apart
            || side.asks != 0
            || self.d.dma.listens(LINE)
            || word.told && !self.words_masked()
        {
            return None;
        }
        let words = |bytes: [Range<u32>; 2]| bytes.map(|b| b.start >> 1..b.end.div_ceil(2));
        if !self.late.has(&words(untold.bytes)) {
            let more = words(side.dma.untold(LINE, 3 * MOST)?.bytes);
            self.late.from = more;
            if !self.watches() {
                self.late.unwatched();
                return None;
            }
        }
        Some(word.by)
    }

    /// The DSP's translator watches these words and those of its DMA's late rows ([`crate::late_rows`]), and no others.
    /// Whether it does.
    pub(crate) fn watches(&mut self) -> bool {
        let Some(x) = self.dsp_xlat.as_deref_mut() else {
            return true;
        };
        let sent = self.late.from.iter().map(|w| (w.start, w.end - w.start));
        let mut words = [(0, 0); 2 + 2 * CHANNELS];
        for (to, w) in words.iter_mut().zip(sent.chain(self.late_rows.words())) {
            *to = w;
        }
        x.watch(&words)
    }

    /// Whether the transmitter's interrupt moves no handler's output.
    fn words_masked(&self) -> bool {
        let n = u32::from(l2::MCBSP1[0]);
        self.d.level2.masks(n) && dsp::second(n).is_none_or(|n| self.d.side.level2.handler.masks(n))
    }

    /// No word is late from here on. Whether one was since [`Fab::words_late`].
    pub(crate) fn words_end(&mut self) -> bool {
        core::mem::replace(&mut self.late.until, Time::ZERO) != Time::ZERO
    }

    /// The words the bundle that runs could see: those up to its beat's end, the context's time.
    #[inline]
    pub(crate) fn words_first(&mut self) {
        self.words_to(Time(self.cx.now));
    }

    /// Whether there is such a word.
    #[cfg(mpu_xlat)]
    pub(crate) fn words_wait(&self) -> bool {
        self.d.mcbsps[0].next_due() < self.late.until.min(Time(self.cx.now))
    }

    /// The late words that start before `end`.
    #[inline]
    pub(crate) fn words_to(&mut self, end: Time) {
        let end = end.min(self.late.until);
        if self.d.mcbsps[0].next_due() < end {
            self.words_go(end);
        }
    }

    #[inline(never)]
    fn words_go(&mut self, end: Time) {
        // a bundle may be under way
        let (touched, moved, at) = (self.cx.fx.take_touched(), self.dsp_moved, self.d.side.at);
        // what a word brings waits for no other
        let until = core::mem::replace(&mut self.late.until, Time::ZERO);
        loop {
            let t = self.d.mcbsps[0].next_due();
            if t >= end {
                break;
            }
            // the DMA's late rows due before its beat go before it
            self.rows_to(Time((t.0 / BEAT * BEAT).saturating_sub(1)));
            self.d.mcbsps[0].advance(t, &mut self.cx);
            self.drain();
            self.codec_words();
            self.requests(t);
            self.moves_begin(t, true);
            self.dsp_dma(t);
            self.moves_end();
            self.late.n += 1;
        }
        self.late.until = until;
        // the port's side of the board is the next phase's
        self.d.stirred = true;
        self.d.side.at = at;
        self.dsp_moved = moved;
        if touched {
            self.cx.fx.touch();
        }
    }

    /// How many words went late.
    #[must_use]
    pub const fn words_were_late(&self) -> u64 {
        self.late.n
    }
}
