// SPDX-License-Identifier: MPL-2.0

//! The bus of a machine's node whose DSP can go out ([`Near`]), and what is done on it alone: the DSP's accesses
//! performed and compared, the second node set back, the DSP's memory taken home. Some of it comes in the middle of an
//! access of the MCU's, where the bus is at hand and the rest of the node is not.

use alloc::boxed::Box;

use ngfxe_emu_core::IrqInputs;
use ngfxe_part_audio::{MIC_RATE, Mic};

use super::{Beside, BodyOf, Came, Ears, For, PAUSE, PAUSE_MAX, TruthOf};
use crate::ahead::{Kind, Place, Rec, Runner};
use crate::line::Wired;

/// The bus of a machine's node, with its blocks and memories.
pub trait Near: Sized + 'static {
    /// The second node, whose parts go to another thread.
    type Far: Wired<Side = Self> + Runner<Start: Send, Truth: Send, Body: Send, Ears = Ears> + 'static;
    /// What the node keeps beside it ([`Beside::own`]).
    type Own;
    /// What the DSP's clock follows ([`Near::marks`]).
    type Marks: Copy + PartialEq;
    /// The node's steps in a second of the phone's.
    const STEP_HZ: u64;
    /// How long the DSP is at work before it goes out, in microseconds of the phone's time ([`crate::gain::Stretch`]), and
    /// much twice over ([`crate::gain::Load`]); with 0 it goes out at its first work.
    const AT_WORK_US: u64;

    /// The common side, where the node's DSP can have a core of its own.
    fn beside(&self) -> Option<&Beside<Self>>;
    /// Its place.
    fn beside_at(&mut self) -> &mut Option<Box<Beside<Self>>>;
    /// The DSP is out.
    fn away(&self) -> bool;
    /// ... or home again.
    fn set_away(&mut self, away: bool);

    /// The context's step.
    fn now(&self) -> u64;
    /// ... put to `step`; the machine's count of steps stays.
    fn set_now(&mut self, step: u64);
    /// Whether an access touched what a step's end looks at.
    fn touched(&self) -> bool;
    /// ... forgotten.
    fn untouch(&mut self);
    /// Whether nothing waits for the step's end.
    fn clean(&self) -> bool;
    /// The quiet window's end by the blocks alone, whatever [`Near::cut`] put there.
    fn window(&self) -> u64;
    /// The quiet window ends at `due` where that is before its end by the blocks, else there.
    fn cut(&mut self, due: u64);

    /// Performs the access of record `r` on the machine's blocks and memory, as the DSP's; returns the value read.
    fn access(&mut self, r: &Rec) -> u16;
    /// Whether the data word `word` lies in memory others store into with nobody looking: each access to it needs its
    /// step.
    fn unseen(word: u32) -> bool;
    /// The blocks as the DSP finds them now, with the memory around data word `word` where one is named that lies in such;
    /// `None` where they cannot be copied.
    fn truth(&self, word: Option<u32>) -> Option<Box<TruthOf<Self>>>;
    /// `truth` with the microphone as it is now, which hears another sound than before.
    fn with_mic(&self, truth: &mut TruthOf<Self>);
    /// Takes the DSP's memory and counts of `body`; the rest of it still has to follow.
    fn take_body(&mut self, body: BodyOf<Self>) -> Came;

    /// The lines the blocks give the DSP.
    fn dsp_lines(&self) -> IrqInputs;
    /// What the DSP's clock follows: moved, the DSP comes home.
    fn marks(&self) -> Self::Marks;
    /// The frame on the air at the receiver, by the due of the one after it.
    fn air(&self) -> Option<u64>;
    /// A sum of what that frame sends.
    fn air_sum(&self) -> u64;
    /// The power chip's converters, which the codec interface follows.
    fn converters(&self) -> u16;
    /// The microphone.
    fn mic(&self) -> &Mic;
    /// ... for the host to speak into.
    fn mic_mut(&mut self) -> &mut Mic;

    /// The common side, to change.
    #[inline]
    fn beside_mut(&mut self) -> Option<&mut Beside<Self>> {
        self.beside_at().as_deref_mut()
    }

    /// Performs the DSP's accesses below step `step`, all of which could wait, each as of its step.
    #[inline(never)]
    fn beside_flush(&mut self, step: u64) {
        let now = self.now();
        wait(self, now, step);
        let Some(b) = self.beside_mut() else { return };
        if b.next().is_none_or(|r| r.step >= step) {
            return;
        }
        b.count.batches += 1;
        while let Some(r) = self
            .beside()
            .and_then(Beside::next)
            .filter(|r| r.step < step && r.quiet)
        {
            self.set_now(r.step);
            if let Some(b) = self.beside_mut() {
                b.loud = None;
            }
            perform(self, &r, Some(now));
        }
        self.set_now(now);
    }

    /// The DSP out no more for the reason `why` ([`For`] or the second node's own), its memory as at the top of step
    /// `step`, the records taken behind it. Its core follows before the node looks at it again
    /// ([`super::NearNode::beside_in`]).
    #[cold]
    #[inline(never)]
    fn beside_memory(&mut self, step: u64, why: usize) {
        self.beside_flush(step);
        let Some(mut b) = self.beside_at().take() else { return };
        self.set_away(false);
        b.count.homes[why] += 1;
        b.count.steps_out += step.saturating_sub(b.since);
        // a save asks nothing of the DSP, and one with nothing to do is out again when it works; the rest may come again
        // at once
        if why == For::Settle as usize || why == For::Idle as usize {
            b.rest = step + 1;
        } else {
            if step.saturating_sub(b.since) > 16 * b.pause {
                b.pause = PAUSE;
            } else {
                b.pause = (2 * b.pause).min(PAUSE_MAX);
            }
            b.rest = step + b.pause;
        }
        b.rest = b.rest.max(step + b.force.park);
        if why == For::Idle as usize {
            b.look = None;
        } else {
            b.stretch.worked(step);
        }
        let n = b.n;
        if let Some(p) = b.peer.as_mut() {
            let body = p.home(self, n, step);
            let came = self.take_body(body);
            b.count.places = [came.taken.most, came.taken.anew].map(u64::from);
            b.count.blocks[1] += came.made;
            b.came = Some(came);
        }
        *self.beside_at() = Some(b);
    }

    /// The host does `deed` to a live microphone at the context's step: where the DSP is out, the second node hears the
    /// same from here on. It has ended some of the next frames already: where the deed changes a sample of those, the
    /// next look at the blocks sets it back. A host pushes further ahead than that, so in a call that runs well none
    /// does.
    fn beside_hears<R>(&mut self, deed: impl FnOnce(&mut Mic, u64) -> R) -> R {
        let now = self.now();
        let was = self.away().then(|| self.mic().live_queued(now));
        let done = deed(self.mic_mut(), now);
        if let Some(was) = was {
            let ears = self.mic().live_queued(now);
            if let Some(b) = self.beside_mut().filter(|b| !b.deaf) {
                // the samples of its lead, twice: no frame it has ended is past them
                let n = (2 * b.lead * u64::from(MIC_RATE)).div_ceil(Self::STEP_HZ) as usize;
                let next = |e: &Ears| {
                    e.as_ref().map(|(from, pcm)| {
                        let mut pcm = pcm[..n.min(pcm.len())].to_vec();
                        pcm.resize(n, 0);
                        (*from, pcm)
                    })
                };
                b.hears |= next(&was) != next(&ears);
                b.count.ears += 1;
                if let Some(p) = b.peer.as_mut() {
                    p.hear(ears);
                }
            }
        }
        done
    }
}

/// Waits until every step below `step` is done in the second node. Where that is gone with its processor core, what came of
/// it stands, and the DSP comes home after it ([`crate::safe`]).
pub(super) fn wait<F: Near>(f: &mut F, now: u64, step: u64) {
    if f.beside_mut().is_none_or(|b| b.wait(now, step)) {
        return;
    }
    let Some(mut b) = f.beside_at().take() else { return };
    if let Some(p) = b.peer.as_mut() {
        b.count.held = p.ended(f);
    }
    // what was looked at of the step it was in may be gone
    b.seen = b.n;
    b.asks = None;
    *f.beside_at() = Some(b);
}

/// Performs the access of record `r`, the next, on `f`'s blocks at the context's step, `until` which it waited where it
/// was quiet and its own is past; where the value it reads is another than the DSP's, the DSP is set back to it.
pub(super) fn perform<F: Near>(f: &mut F, r: &Rec, until: Option<u64>) {
    let waited = until.is_some();
    let touched = f.touched();
    let clean = f.clean();
    let v = u64::from(f.access(r));
    let write = matches!(r.kind, Kind::PortWrite | Kind::Write);
    if waited && r.kind == Kind::Write && !touched {
        // a word of the API RAM no one looks at
        f.untouch();
    }
    let differs = !write && v != r.value;
    let moved = f.touched() != touched;
    let Some(b) = f.beside_mut() else { return };
    // while something of the MCU's step still waits no access shows itself quiet: only what this one did counts then
    let own = clean || b.loud.is_none_or(|q| q.moved || q.due < q.until);
    let late = waited && (differs || moved && own);
    b.n += 1;
    b.count.accesses += 1;
    if let Some(at) = until.filter(|_| late) {
        b.count_late(r, at, v);
    }
    let unseen = F::unseen(r.at);
    if matches!(r.kind, Kind::Read | Kind::Write) && !unseen {
        // a word of the API RAM: both have it now
        let k = b.written.of(r.at);
        b.written.take(k);
    }
    // one that waited is the DSP's own business, or the rule is wrong: nothing here says what the blocks were at its
    // step, so the DSP keeps the value it had
    let forced = !waited && !write && b.force.here();
    if !waited && (differs || forced) {
        let why = match r.kind {
            _ if !differs => 5,
            Kind::PortRead => 0,
            _ if unseen => 2,
            _ => 1,
        };
        if differs {
            b.count_differs((r.step, r.pc), r.kind, r.at, v, r.value);
        }
        let truth = f.truth((r.kind == Kind::Read).then_some(r.at));
        put_back(f, 1, Some(Rec { value: v, ..*r }), Place::Access, why, truth);
    }
}

/// Sets the second node back to the records taken, the last `less` replaced by `last`, to go on at `place` with `truth`;
/// `why`: the reason's place in [`super::TwoCoresStats::backs`].
pub(super) fn put_back<F: Near>(
    f: &mut F,
    less: u64,
    last: Option<Rec>,
    place: Place,
    why: usize,
    truth: Option<Box<TruthOf<F>>>,
) {
    let step = f.now();
    let Some(b) = f.beside_mut() else { return };
    b.count.backs[why] += 1;
    if less == 0
        && let Some(r) = b.next()
    {
        assert!(
            r.step >= step,
            "record {} left behind at step {step}, to {place:?} for {why}, due {}, asks {:?}: {r:?}",
            b.n,
            b.due,
            b.asks
        );
    }
    b.level();
    let at = b.n - less;
    let Some(mut b) = f.beside_at().take() else { return };
    if let (Some(p), Some(t)) = (b.peer.as_mut(), truth) {
        p.back(f, at, last, place, step, t);
    }
    *f.beside_at() = Some(b);
}
