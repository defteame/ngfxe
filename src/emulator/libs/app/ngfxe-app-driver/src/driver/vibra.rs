// SPDX-License-Identifier: MPL-2.0

//! The motor in the sound stream (`@ngfxe/core`'s `src/motor.ts`): the vibra's state sent to the sink in order with the
//! sound ([`Host::audio_vibra`]), so the page's sink applies it where the sound made with it plays, behind its queue,
//! as heard rather than as made.
//!
//! - It lands at a slice's end, after the slice's sound (the unsent part of a chunk goes first), so a change lands at
//!   that slice's last sample (4 ms of machine time, 1 ms while a link is pumped).
//! - It is sent while the sound flows to a sink (the phone's sound on, running at real time, or ahead of a sound the sink
//!   still plays in a fast start): each change; to a new sink ([`Host::audio_sink`]: a page that recreated its context)
//!   the current state first; and once the sound stops flowing (a pause, full speed, the phone ended or closed) the
//!   stream's end (`None`), so the sink releases the motor rather than hold it.
//! - Nothing of it reaches the machine: it belongs to the sound, presentation only.

use ngfxe_hostlink::Opens;

use super::Phone;
use super::host::Host;
use super::start::Tail;

/// What the sink was last told of the motor: the sink's number ([`Host::audio_sink`]) and the state; `None`: nothing,
/// or the stream's end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct VibraSaid(Option<(u32, bool)>);

impl VibraSaid {
    /// What to send now, the sound flowing to sink `sink` (0: none) with the motor `on`: `Some(on)` a state, `None` the
    /// stream's end (sent only after something was), or nothing (outer `None`).
    fn next(&mut self, now: Option<(u32, bool)>) -> Option<Option<bool>> {
        let now = now.filter(|&(sink, _)| sink != 0);
        if now == self.0 {
            return None;
        }
        let was = self.0;
        self.0 = now;
        match now {
            Some((_, on)) => Some(Some(on)),
            None => was.map(|_| None),
        }
    }
}

impl<E: Opens> Phone<E> {
    /// The sound not sent yet, sent now: the chunk's rest, ahead of a state said after it.
    pub(super) fn post_pcm<H: Host>(&mut self, h: &mut H) {
        if self.pcm_out.is_empty() {
            return;
        }
        // one channel, unless the phone's two differ in it
        let apart = self.side_out.iter().any(|&s| s != 0);
        h.pcm(self.pcm_first, &self.pcm_out, if apart { &self.side_out } else { &[] });
        self.stats.parts.audio_posts += 1;
        self.pcm_first += self.pcm_out.len() as u64;
        self.pcm_out.clear();
        self.side_out.clear();
    }

    /// At a slice's end: the motor's state sent where it changed, or to a new sink, while the sound flows; the stream's
    /// end once it does not.
    pub(super) fn say_vibra<H: Host>(&mut self, h: &mut H) {
        // a fast start's sound still plays after the phone went ahead of it
        let plays = !self.unpaced() || (!self.fast && self.tail != Tail::Over);
        let flows = self.sound && plays && !self.paused && !self.ended && !self.closed;
        let now = flows.then(|| (h.audio_sink(), self.last_status.vibra));
        if let Some(said) = self.vibra_said.next(now) {
            self.post_pcm(h);
            h.audio_vibra(said);
        }
    }

    /// The sound stopped flowing (a pause, full speed, the close): the stream's end said, where a state was.
    pub(super) fn vibra_none<H: Host>(&mut self, h: &mut H) {
        if let Some(said) = self.vibra_said.next(None) {
            self.post_pcm(h);
            h.audio_vibra(said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VibraSaid;

    #[test]
    fn a_state_is_said_where_it_changes_again_to_a_new_sink_and_the_end_once() {
        let mut s = VibraSaid::default();
        // no sink yet: nothing said, nothing to end
        assert_eq!(s.next(Some((0, true))), None);
        assert_eq!(s.next(None), None);
        // a sink: the state as it stands first, then each change only
        assert_eq!(s.next(Some((1, false))), Some(Some(false)));
        assert_eq!(s.next(Some((1, false))), None);
        assert_eq!(s.next(Some((1, true))), Some(Some(true)));
        assert_eq!(s.next(Some((1, true))), None);
        // a new sink (the page's context made again): said again, though unchanged
        assert_eq!(s.next(Some((2, true))), Some(Some(true)));
        // the sound stops flowing: the end, once
        assert_eq!(s.next(None), Some(None));
        assert_eq!(s.next(None), None);
        // flowing again: the state said afresh
        assert_eq!(s.next(Some((2, true))), Some(Some(true)));
        // the sink gone while it flowed: the end said (to no one: the host drops it)
        assert_eq!(s.next(Some((0, true))), Some(None));
    }
}
