// SPDX-License-Identifier: MPL-2.0

//! A call in the sound stream: the output keeps rules of its own while one is connected (`sound_ring::talk`), so the
//! network's word for it goes to the sink in order with the sound ([`Host::audio_talk`]) and to the driver's model of
//! the ring.
//!
//! - It lands at a slice's end, after the slice's sound, as the motor's state does (`vibra`).
//! - A sink knows of no call: a call is said where it is connected and again to a new sink ([`Host::audio_sink`]), its
//!   end where the sink was told of it.
//! - A call on hold is none, unless the other one is connected. The phone's end ends its call.

use ngfxe_app_proto::status::CallView;
use ngfxe_hostlink::Opens;

use super::Phone;
use super::host::Host;

/// The sink last told of a call ([`Host::audio_sink`]); `None`: none is connected, for all the sink knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct TalkSaid(Option<u32>);

impl TalkSaid {
    /// Whether sink `sink` is to be told now that a call is connected, or that none is.
    fn next(&mut self, sink: u32, on: bool) -> bool {
        let knows = self.0 == Some(sink);
        self.0 = on.then_some(sink);
        on != knows
    }
}

impl<E: Opens> Phone<E> {
    /// At a slice's end: whether a call is connected, to the model ring, and to the sink where it does not know.
    pub(super) fn say_talk<H: Host>(&mut self, h: &mut H) {
        let s = &self.last_status;
        let on = !self.ended && !self.closed && [s.call, s.other_call].contains(&CallView::Active);
        self.tl.talk(h.wall_us(), on);
        if self.talk_said.next(h.audio_sink(), on) {
            self.post_pcm(h);
            h.audio_talk(on);
        }
    }

    /// A key, or a finger on the display, `down` or let go: said to the sound, so that what it starts or stops is heard
    /// at once. In a call only a press is: letting go would cut the tone it started, or words queued since.
    pub(super) fn say_key<H: Host>(&mut self, h: &mut H, down: bool) {
        if self.tl.takes_key(down) {
            h.audio_key();
            self.tl.key(h.wall_us());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TalkSaid;

    #[test]
    fn a_call_is_said_once_to_each_sink_and_its_end_where_it_was_said() {
        let mut s = TalkSaid::default();
        assert!(!s.next(1, false), "none so far, and the sink knows of none");
        assert!(s.next(1, true));
        assert!(!s.next(1, true), "said");
        assert!(s.next(2, true), "a new sink knows nothing");
        assert!(s.next(2, false));
        assert!(!s.next(2, false));
        assert!(s.next(2, true));
        assert!(!s.next(3, false), "over with a new sink: it was never told");
    }
}
