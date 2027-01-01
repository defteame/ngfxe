// SPDX-License-Identifier: MPL-2.0

//! The rows of the DSP's DMA moved late ([`Fab::rows_due`]): a run-time switch ([`crate::levers::LATE_ROWS`]), never
//! state.
//!
//! The phones' coders of films have the DMA copy blocks of a picture beside the DSP's core, a row every few dozen
//! clocks. A stop of the core for each would cut its run into pieces of some twenty instructions. Where a block's rows
//! raise no interrupt before its end nobody but the core could see one, so the core runs on to the block's end. The
//! rows due go before anything that could see them: the core's access to a port, its `IDLE`, its load from the words
//! they write and its store into those they read or write, its fetch there, the end of its run. Each goes at its own
//! time, in the order of their times with the codec's late words ([`crate::late_words`]), so the machine is the same
//! with the switch and without. No row is late at the end of a run, so none is in a snapshot either.
//!
//! **Which rows.** Those of a channel that waits for no event, with memory at both ends and all of it there, whose
//! interrupts tell the block's end at most ([`DspDma::rest`]). A block that writes where the core has decoded code is
//! not late: each of its rows drops what it changes. The core's code may turn up there later, so its fetch there has the
//! blocks looked at again, and the translator makes and checks none from those bytes meanwhile ([`Fab::rows_lay`]).
//!
//! **How the core's access is seen.** The interpreter's comes by the fabric. The translated blocks' does outside the
//! subsystem; in its RAM they leave the words to the interpreter ([`Blocks::hold`], [`Blocks::watch`]).
//!
//! [`DspDma::rest`]: ngfxe_ip_omap::omap1::dsp::dma::DspDma::rest
//! [`Blocks::hold`]: ngfxe_cpu_c55x::xlat::Blocks::hold
//! [`Blocks::watch`]: ngfxe_cpu_c55x::xlat::Blocks::watch

use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_emu_core::{StoreId, Time};
use ngfxe_ip_omap::omap1::dsp::dma::{CHANNELS, Port, Rest};

use crate::dsp::DMA_DOMAIN;
use crate::dsp_bus::{RAM, holds};
use crate::dsp_run::{BEAT, Core};
use crate::fabric::{Fab, Needs};

/// The fewest rows left of a block for them to be late.
const FEWEST: u16 = 2;
/// The bytes outside that one end of a block may span.
const MOST_OUTSIDE: u32 = 64 << 10;

/// What is left of each channel's block, where its rows may be late.
type Plans = [Option<Rest>; CHANNELS];
/// Words of the DSP's by channel, `(first, count)`.
type Words = [(u32, u32); CHANNELS];

/// The rows that may be late.
#[derive(Clone, Debug)]
pub(crate) struct LateRows {
    /// The switch.
    pub(crate) on: bool,
    plans: Plans,
    /// Whether there is a plan.
    any: bool,
    /// When the next late row is due; never where none is late.
    next: Time,
    /// The plans are looked at again before the core's next run ...
    look: bool,
    /// ... and made anew: the core has code where a row writes.
    anew: bool,
    /// The words of the subsystem's RAM that the plans read, and those they write.
    words: [Words; 2],
    /// The bytes outside that they read, or write (`true`).
    outside: Vec<(StoreId, Range<u32>, bool)>,
    /// Rows that went late.
    n: u64,
}

impl Default for LateRows {
    fn default() -> LateRows {
        LateRows {
            on: true,
            plans: [const { None }; CHANNELS],
            any: false,
            next: Time::NEVER,
            look: true,
            anew: false,
            words: [[(0, 0); CHANNELS]; 2],
            outside: Vec::new(),
            n: 0,
        }
    }
}

impl LateRows {
    /// A block may have begun, gone on or ended.
    #[inline]
    pub(crate) const fn look(&mut self) {
        self.look = true;
    }

    /// The words of the subsystem's RAM that late rows read or write.
    pub(crate) fn words(&self) -> impl Iterator<Item = (u32, u32)> {
        self.words.iter().flatten().copied()
    }

    /// Whether a late row reads or writes one of the bytes `at` of `store` outside: a load minds those written alone.
    fn meets(&self, store: StoreId, at: &Range<u32>, write: bool) -> bool {
        self.outside
            .iter()
            .any(|(s, r, written)| *s == store && (write || *written) && at.start < r.end && r.start < at.end)
    }
}

impl Fab {
    /// The time the core has to stop at for the DSP's own blocks: the earliest at which one of them changes by itself,
    /// late rows left out. The late rows due by `by`, where the core stands, go.
    #[inline]
    pub(crate) fn rows_due(&mut self, core: &mut Core, by: Time) -> Time {
        // a second fabric notes each row in its run
        if !self.late_rows.on || self.log.is_some() {
            return self.d.side.next_due();
        }
        if self.late_rows.look {
            self.rows_look(core);
        }
        if !self.late_rows.any || self.d.side.asks != 0 {
            return self.d.side.next_due();
        }
        let plans = &self.late_rows.plans;
        let due = self.d.side.due_with(|n| plans[n].as_ref().map(|p| p.end));
        let by = by.min(Time(due.0.saturating_sub(1)));
        if self.late_rows.next <= by {
            self.rows_go(by);
            self.dsp_sees_dma(core);
        }
        due
    }

    /// Finds the blocks whose rows may be late from here on.
    fn rows_look(&mut self, core: &Core) {
        self.late_rows.look = false;
        let anew = core::mem::take(&mut self.late_rows.anew);
        if anew {
            // the look the fetch had asked for
            self.needs = Needs::Nothing;
        }
        if self.late_rows.any || self.d.side.dma.runs_on() {
            self.rows_plan(core, anew);
        }
    }

    #[inline(never)]
    fn rows_plan(&mut self, core: &Core, anew: bool) {
        let (side, late) = (&self.d.side, &self.late_rows);
        let clock = side.clock.filter(|_| side.s.istr & DMA_DOMAIN == 0);
        let plans: Plans = core::array::from_fn(|n| {
            let fewest = if late.plans[n].is_some() { 0 } else { FEWEST };
            side.dma.rest(n, fewest, clock?)
        });
        let goes_on = |(now, was): (&Option<Rest>, &Option<Rest>)| match (now, was) {
            (Some(now), Some(was)) => was.holds(now),
            (now, was) => now.is_none() && was.is_none(),
        };
        if anew || !plans.iter().zip(&late.plans).all(goes_on) {
            self.rows_take(core, plans);
        }
        self.rows_next();
    }

    /// The blocks of `plans` are late, but for those whose memory does not let them.
    fn rows_take(&mut self, core: &Core, mut plans: Plans) {
        let mut words = [[(0, 0); CHANNELS]; 2];
        let mut outside = core::mem::take(&mut self.late_rows.outside);
        outside.clear();
        for (n, plan) in plans.iter_mut().enumerate() {
            let Some(p) = plan else { continue };
            let before = outside.len();
            let read = self.rows_there(core, &p.from, false, &mut outside);
            let written = read.and_then(|_| self.rows_there(core, &p.to, true, &mut outside));
            if let (Some(read), Some(written)) = (read, written) {
                (words[0][n], words[1][n]) = (read, written);
            } else {
                outside.truncate(before);
                *plan = None;
            }
        }
        let late = &mut self.late_rows;
        late.any = plans.iter().any(Option::is_some);
        (late.plans, late.outside) = (plans, outside);
        if !self.rows_keep(words) {
            self.rows_forget();
        }
    }

    /// The translated blocks leave `words` to the interpreter, and those kept before no longer. Whether they do.
    fn rows_keep(&mut self, words: [Words; 2]) -> bool {
        let was = core::mem::replace(&mut self.late_rows.words, words);
        let held = self.dsp_xlat.as_deref_mut().is_none_or(|x| x.hold(&was[1], &words[1]));
        self.watches() && held
    }

    /// The words of the subsystem's RAM among the DMA's `bytes`, read or written; the bytes outside are put to
    /// `outside`. `None` where the rows may not be late: there is something other than memory, or decoded code to be
    /// written over.
    fn rows_there(
        &mut self,
        core: &Core,
        (port, bytes): &(Port, Range<u32>),
        write: bool,
        outside: &mut Vec<(StoreId, Range<u32>, bool)>,
    ) -> Option<(u32, u32)> {
        if bytes.is_empty() {
            return Some((0, 0));
        }
        if !holds(*port, bytes.start) || !holds(*port, bytes.end - 1) {
            return None;
        }
        if bytes.end <= RAM {
            let words = bytes.start >> 1..bytes.end.div_ceil(2);
            let pages = core.code_pages();
            let code = |p: u32| pages.get(p as usize / 64).is_some_and(|w| w >> (p % 64) & 1 != 0);
            let coded = write && (bytes.start >> 8..=(bytes.end - 1) >> 8).any(code);
            let sent = write && self.late.sends_of(&words);
            return (!coded && !sent).then_some((words.start, words.end - words.start));
        }
        if bytes.end - bytes.start > MOST_OUTSIDE {
            return None;
        }
        for (at, end) in pages(bytes.clone()) {
            let (store, from) = self.dsp_page(at, write)?;
            if write {
                // a row of single bytes reads the word it writes one of
                self.dsp_page(at, false)?;
            }
            outside.push((store, whole(from, end - at), write));
        }
        Some((0, 0))
    }

    /// Whether late rows have yet to lay one of the program's bytes from `lo` to `hi`.
    pub(crate) fn rows_lay(&mut self, lo: u32, hi: u32) -> bool {
        if self.late_rows.next == Time::NEVER {
            return false;
        }
        pages(lo..hi).any(|(at, end)| {
            if at < RAM {
                let words = &self.late_rows.words[1];
                words.iter().any(|&(w, n)| w << 1 < end && at < (w + n) << 1)
            } else if let Some((store, from)) = self.dsp_page(at, false) {
                self.late_rows.meets(store, &whole(from, end - at), false)
            } else {
                !self.dsp_rom(at) && self.late_rows.outside.iter().any(|o| o.2)
            }
        })
    }

    /// The core is about to fetch the program's bytes from `lo` to `hi`. Where rows lay some, those due go first; in
    /// the subsystem's RAM the core stops at each of the others, from its next bundle on.
    #[inline]
    pub(crate) fn rows_fetched(&mut self, lo: u32, hi: u32) {
        if self.late_rows.next != Time::NEVER && self.rows_lay(lo, hi) {
            self.rows_first();
            if lo < RAM {
                (self.late_rows.look, self.late_rows.anew) = (true, true);
                self.needs = self.needs.max(Needs::Look);
            }
        }
    }

    /// When the next late row is due. A block's last row ends with it, which is no late row's.
    fn rows_next(&mut self) {
        let (dma, late) = (&self.d.side.dma, &mut self.late_rows);
        let due = |(n, plan): (usize, &Option<Rest>)| {
            let ends = dma.piece_ends(n)?;
            plan.as_ref().is_some_and(|p| ends < p.end).then_some(ends)
        };
        late.next = late
            .plans
            .iter()
            .enumerate()
            .filter_map(due)
            .min()
            .unwrap_or(Time::NEVER);
    }

    /// Whether a late row is due that the bundle that runs could see.
    #[inline]
    pub(crate) fn rows_wait(&self) -> bool {
        self.late_rows.next <= self.d.side.at
    }

    /// Whether that row has to do with the word at `at` of `store`, outside the subsystem, that the bundle reads or
    /// writes.
    #[inline]
    pub(crate) fn rows_meet(&self, store: StoreId, at: u32, write: bool) -> bool {
        self.rows_wait() && self.late_rows.meets(store, &(at..at + 2), write)
    }

    /// The late rows go that the bundle that runs could see.
    #[inline]
    pub(crate) fn rows_first(&mut self) {
        self.rows_to(self.d.side.at);
    }

    /// The same before the bundle reads or writes the word at `at` of `store`: none where they have nothing to do with
    /// it, which is not looked at for the subsystem's RAM.
    #[inline]
    pub(crate) fn rows_before(&mut self, store: StoreId, at: u32, write: bool) {
        if self.rows_wait() && (store == self.dsp_ram || self.rows_meet(store, at, write)) {
            self.rows_first();
        }
    }

    /// The late rows due by `end` go.
    #[inline]
    pub(crate) fn rows_to(&mut self, end: Time) {
        if self.late_rows.next <= end {
            self.rows_go(end);
        }
    }

    #[inline(never)]
    fn rows_go(&mut self, end: Time) {
        // a bundle may be under way
        let (touched, moved, at) = (self.cx.fx.take_touched(), self.dsp_moved, self.d.side.at);
        while self.late_rows.next <= end {
            let t = self.late_rows.next;
            // the codec's words of its beat and before go before it
            self.words_to(Time((t.0 / BEAT + 1) * BEAT));
            self.d.side.advance(t, &mut self.cx);
            self.drain();
            self.dsp_dma(t);
            self.late_rows.n += 1;
        }
        self.d.side.at = at;
        self.dsp_moved = moved;
        if touched {
            self.cx.fx.touch();
        }
    }

    /// The DMA is at work, all that was due before done: no row is late meanwhile.
    #[inline]
    pub(crate) const fn rows_begin(&mut self) {
        self.late_rows.next = Time::NEVER;
    }

    /// It has worked.
    #[inline]
    pub(crate) fn rows_end(&mut self) {
        if self.late_rows.any {
            self.rows_next();
        }
    }

    /// The core is another or stands elsewhere, or its memories or its translator do: no row is late until the next
    /// look.
    pub(crate) fn rows_forget(&mut self) {
        let late = &mut self.late_rows;
        (late.next, late.look) = (Time::NEVER, true);
        if core::mem::take(&mut late.any) {
            late.plans = [const { None }; CHANNELS];
            late.outside.clear();
            let _ = self.rows_keep([[(0, 0); CHANNELS]; 2]);
        }
    }

    /// How many rows went late.
    #[must_use]
    pub const fn rows_were_late(&self) -> u64 {
        self.late_rows.n
    }
}

/// `bytes` by the pages of 4 KB they lie in, each part's start and end.
fn pages(bytes: Range<u32>) -> impl Iterator<Item = (u32, u32)> {
    let mut at = bytes.start;
    core::iter::from_fn(move || {
        let start = at;
        at = bytes.end.min((start | 0xFFF) + 1);
        (start < bytes.end).then_some((start, at))
    })
}

/// The 32-bit words that hold `len` bytes from `at` on: a memory outside may keep the halfwords of one exchanged.
fn whole(at: u32, len: u32) -> Range<u32> {
    at & !3..(at + len).next_multiple_of(4)
}
