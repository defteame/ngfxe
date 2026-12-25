// SPDX-License-Identifier: MPL-2.0

//! L2CAP, the channels on a link (Bluetooth Core Specification 1.1, part D \[R\]): connection-oriented channels with
//! their signalling, in basic mode. No connectionless data, no quality of service: what a phone proposes for it is
//! taken as it stands.
//!
//! A packet is the length of its payload, the channel at the receiving side, and the payload (§3.1). It crosses the
//! link in pieces, the first of them marked; signalling is channel 1 (§5).

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// The service discovery's PSM.
pub const PSM_SDP: u16 = 0x0001;
/// RFCOMM's.
pub const PSM_RFCOMM: u16 = 0x0003;

/// The largest payload this side takes: five of the longest packets on the air hold it with its head.
pub const MTU_IN: u16 = 1691;
/// The largest a side takes that did not say (§6.1).
const MTU_DEFAULT: u16 = 672;

/// The signalling channel.
const SIGNALLING: u16 = 1;
/// The first channel number a side gives (§2.1).
const FIRST: u16 = 0x0040;

/// Signalling commands (§5).
mod code {
    pub(super) const REJECT: u8 = 0x01;
    pub(super) const CONNECT: u8 = 0x02;
    pub(super) const CONNECT_IS: u8 = 0x03;
    pub(super) const CONFIGURE: u8 = 0x04;
    pub(super) const CONFIGURE_IS: u8 = 0x05;
    pub(super) const DISCONNECT: u8 = 0x06;
    pub(super) const DISCONNECT_IS: u8 = 0x07;
    pub(super) const ECHO: u8 = 0x08;
    pub(super) const ECHO_IS: u8 = 0x09;
    pub(super) const INFORMATION: u8 = 0x0A;
    pub(super) const INFORMATION_IS: u8 = 0x0B;
}

/// Connection Response's results (§5.3).
mod result {
    pub(super) const OK: u16 = 0;
    pub(super) const PENDING: u16 = 1;
    pub(super) const NO_PSM: u16 = 2;
}

/// The option of Configuration Request that names the largest payload (§6.1).
const OPTION_MTU: u8 = 0x01;

/// Where a channel is.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Stage {
    /// Asked for, not answered.
    Asked,
    /// Both sides are to agree on it.
    Configuring,
    /// Open.
    Open,
    /// The end was asked for.
    Closing,
}

/// A channel.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Channel {
    /// Its number here.
    here: u16,
    /// Its number at the phone.
    there: u16,
    psm: u16,
    stage: Stage,
    /// The phone took this side's configuration.
    ours_taken: bool,
    /// This side took the phone's.
    theirs_taken: bool,
    /// The largest payload the phone takes.
    mtu: u16,
}

/// What became of a channel.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// Open: the channel's number, its PSM, and whether the phone asked for it.
    Opened {
        /// The channel.
        channel: u16,
        /// Its PSM.
        psm: u16,
        /// The phone asked for it.
        theirs: bool,
    },
    /// A payload.
    Data {
        /// The channel.
        channel: u16,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// Closed, or never opened.
    Closed {
        /// The channel.
        channel: u16,
        /// The phone's reason not to open it (§5.3), 0 for a channel that was open.
        result: u16,
    },
}

/// The channels of one link.
#[derive(Clone, Debug, Default)]
pub struct Channels {
    channels: Vec<Channel>,
    /// The channels the phone asked for.
    theirs: Vec<u16>,
    next: u16,
    id: u8,
    /// The packet that is coming in pieces.
    coming: Vec<u8>,
    /// Whole packets for the phone.
    out: VecDeque<Vec<u8>>,
    events: VecDeque<Event>,
}

/// `v` as two bytes, low first.
fn word(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

impl Channels {
    /// None yet.
    #[must_use]
    pub fn new() -> Channels {
        Channels::default()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    /// The next packet for the phone, whole.
    pub fn next_out(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    /// What happened next.
    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// The largest payload the phone takes on `channel`.
    #[must_use]
    pub fn mtu(&self, channel: u16) -> u16 {
        self.find(channel).map_or(MTU_DEFAULT, |c| c.mtu)
    }

    fn find(&self, here: u16) -> Option<&Channel> {
        self.channels.iter().find(|c| c.here == here)
    }

    fn find_mut(&mut self, here: u16) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|c| c.here == here)
    }

    /// A number no channel here has.
    fn number(&mut self) -> u16 {
        loop {
            let n = FIRST + self.next;
            self.next = (self.next + 1) % 0x1000;
            if self.find(n).is_none() {
                return n;
            }
        }
    }

    /// A payload for the channel `to` of the phone.
    fn packet(&mut self, to: u16, payload: &[u8]) {
        let mut p = Vec::with_capacity(4 + payload.len());
        p.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        p.extend_from_slice(&to.to_le_bytes());
        p.extend_from_slice(payload);
        self.out.push_back(p);
    }

    /// A signalling command; `id` is a request's own, or the request's it answers.
    fn signal(&mut self, code: u8, id: u8, words: &[u16], rest: &[u8]) {
        let mut data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        data.extend_from_slice(rest);
        let mut p = vec![code, id];
        p.extend_from_slice(&(data.len() as u16).to_le_bytes());
        p.extend(data);
        self.packet(SIGNALLING, &p);
    }

    /// A request's number, never 0 (§5).
    fn next_id(&mut self) -> u8 {
        self.id = self.id.checked_add(1).unwrap_or(1);
        self.id
    }

    /// Asks the phone for a channel to `psm`: its number here.
    pub fn open(&mut self, psm: u16) -> u16 {
        let here = self.number();
        self.channels.push(Channel {
            here,
            there: 0,
            psm,
            stage: Stage::Asked,
            ours_taken: false,
            theirs_taken: false,
            mtu: MTU_DEFAULT,
        });
        let id = self.next_id();
        self.signal(code::CONNECT, id, &[psm, here], &[]);
        here
    }

    /// Sends `payload` on `channel`, when it is open.
    pub fn send(&mut self, channel: u16, payload: &[u8]) {
        if let Some(there) = self.find(channel).filter(|c| c.stage == Stage::Open).map(|c| c.there) {
            self.packet(there, payload);
        }
    }

    /// Ends `channel`.
    pub fn close(&mut self, channel: u16) {
        let Some(c) = self.find_mut(channel) else { return };
        if c.stage == Stage::Closing {
            return;
        }
        c.stage = Stage::Closing;
        let words = [c.there, c.here];
        if words[0] == 0 {
            // never answered: nothing to end there
            self.gone(channel, 0);
            return;
        }
        let id = self.next_id();
        self.signal(code::DISCONNECT, id, &words, &[]);
    }

    /// `channel` is no more.
    fn gone(&mut self, channel: u16, result: u16) {
        let n = self.channels.len();
        self.channels.retain(|c| c.here != channel);
        self.theirs.retain(|&c| c != channel);
        if self.channels.len() < n {
            self.events.push_back(Event::Closed { channel, result });
        }
    }

    /// A piece of a packet from the phone, the `first` of it or a later one.
    pub fn hears(&mut self, first: bool, piece: &[u8]) {
        if first {
            self.coming.clear();
        } else if self.coming.is_empty() {
            return;
        }
        self.coming.extend_from_slice(piece);
        let Some(n) = word(&self.coming, 0).map(usize::from) else {
            return;
        };
        if self.coming.len() < 4 + n {
            return;
        }
        let p = core::mem::take(&mut self.coming);
        let to = word(&p, 2).unwrap_or(0);
        let payload = &p[4..4 + n];
        if to == SIGNALLING {
            self.signals(payload);
        } else if self.find(to).is_some_and(|c| c.stage == Stage::Open) {
            self.events.push_back(Event::Data {
                channel: to,
                bytes: payload.to_vec(),
            });
        }
    }

    /// The commands in one signalling packet.
    fn signals(&mut self, mut p: &[u8]) {
        while let (Some(&[code, id]), Some(n)) = (p.first_chunk::<2>(), word(p, 2)) {
            let Some(data) = p.get(4..4 + usize::from(n)) else {
                return;
            };
            self.command(code, id, data);
            p = &p[4 + usize::from(n)..];
        }
    }

    /// One command.
    fn command(&mut self, code: u8, id: u8, d: &[u8]) {
        let w = |k: usize| word(d, 2 * k).unwrap_or(0);
        match code {
            code::CONNECT => {
                let (psm, there) = (w(0), w(1));
                if !matches!(psm, PSM_SDP | PSM_RFCOMM) {
                    self.signal(code::CONNECT_IS, id, &[0, there, result::NO_PSM, 0], &[]);
                    return;
                }
                let here = self.number();
                self.channels.push(Channel {
                    here,
                    there,
                    psm,
                    stage: Stage::Configuring,
                    ours_taken: false,
                    theirs_taken: false,
                    mtu: MTU_DEFAULT,
                });
                self.theirs.push(here);
                self.signal(code::CONNECT_IS, id, &[here, there, result::OK, 0], &[]);
                self.configure(there);
            }
            code::CONNECT_IS => {
                let (there, here, result) = (w(0), w(1), w(2));
                let Some(c) = self.find_mut(here).filter(|c| c.stage == Stage::Asked) else {
                    return;
                };
                match result {
                    result::OK => {
                        (c.there, c.stage) = (there, Stage::Configuring);
                        self.configure(there);
                    }
                    result::PENDING => {}
                    no => self.gone(here, no),
                }
            }
            code::CONFIGURE => {
                let Some(c) = self.find_mut(w(0)) else {
                    self.reject(id);
                    return;
                };
                let mut o = d.get(4..).unwrap_or(&[]);
                while let Some(&[kind, n]) = o.first_chunk::<2>() {
                    let Some(v) = o.get(2..2 + usize::from(n)) else { break };
                    if kind & 0x7F == OPTION_MTU
                        && let Some(m) = word(v, 0)
                    {
                        c.mtu = m;
                    }
                    o = &o[2 + usize::from(n)..];
                }
                // more of it follows (§5.4): taken once it is whole
                let more = w(1) & 1;
                c.theirs_taken = more == 0;
                let (here, there) = (c.here, c.there);
                self.signal(code::CONFIGURE_IS, id, &[there, more, 0], &[]);
                self.agreed(here);
            }
            code::CONFIGURE_IS => {
                if let Some(c) = self.find_mut(w(0)) {
                    // refused or not, it stands: 1,691 bytes in is all this side asks
                    c.ours_taken = true;
                    self.agreed(w(0));
                }
            }
            code::DISCONNECT => {
                let (here, there) = (w(0), w(1));
                if self.find(here).is_some_and(|c| c.there == there) {
                    self.signal(code::DISCONNECT_IS, id, &[here, there], &[]);
                    self.gone(here, 0);
                } else {
                    self.reject(id);
                }
            }
            code::DISCONNECT_IS => self.gone(w(1), 0),
            code::ECHO => self.signal(code::ECHO_IS, id, &[], d),
            code::INFORMATION => self.signal(code::INFORMATION_IS, id, &[w(0), 1], &[]),
            code::REJECT | code::ECHO_IS | code::INFORMATION_IS => {}
            _ => self.reject(id),
        }
    }

    /// Command Reject, not understood.
    fn reject(&mut self, id: u8) {
        self.signal(code::REJECT, id, &[0], &[]);
    }

    /// This side's Configuration Request for the phone's channel `there`.
    fn configure(&mut self, there: u16) {
        let id = self.next_id();
        let [l, h] = MTU_IN.to_le_bytes();
        self.signal(code::CONFIGURE, id, &[there, 0], &[OPTION_MTU, 2, l, h]);
    }

    /// The channel is open once both configurations are taken.
    fn agreed(&mut self, here: u16) {
        let theirs = self.theirs.contains(&here);
        let Some(c) = self.find_mut(here) else { return };
        if c.stage == Stage::Configuring && c.ours_taken && c.theirs_taken {
            c.stage = Stage::Open;
            let psm = c.psm;
            self.events.push_back(Event::Opened {
                channel: here,
                psm,
                theirs,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything each side has for the other, across, in pieces of `n` bytes.
    fn cross(a: &mut Channels, b: &mut Channels, n: usize) {
        loop {
            let mut moved = false;
            for (from, to) in [(&mut *a, &mut *b)].into_iter() {
                while let Some(p) = from.next_out() {
                    moved = true;
                    for (k, piece) in p.chunks(n).enumerate() {
                        to.hears(k == 0, piece);
                    }
                }
            }
            while let Some(p) = b.next_out() {
                moved = true;
                for (k, piece) in p.chunks(n).enumerate() {
                    a.hears(k == 0, piece);
                }
            }
            if !moved {
                return;
            }
        }
    }

    fn events(c: &mut Channels) -> Vec<Event> {
        core::iter::from_fn(|| c.next_event()).collect()
    }

    #[test]
    fn a_channel_opens_carries_and_closes() {
        for n in [1, 27, 339] {
            let (mut a, mut b) = (Channels::new(), Channels::new());
            let at = a.open(PSM_RFCOMM);
            cross(&mut a, &mut b, n);
            assert_eq!(
                events(&mut a),
                [Event::Opened {
                    channel: at,
                    psm: PSM_RFCOMM,
                    theirs: false
                }]
            );
            let there = match events(&mut b)[..] {
                [
                    Event::Opened {
                        channel,
                        psm: PSM_RFCOMM,
                        theirs: true,
                    },
                ] => channel,
                ref e => panic!("{e:?}"),
            };
            assert_eq!((a.mtu(at), b.mtu(there)), (MTU_IN, MTU_IN));
            a.send(at, &[7; 1000]);
            b.send(there, b"");
            cross(&mut a, &mut b, n);
            assert_eq!(
                events(&mut b),
                [Event::Data {
                    channel: there,
                    bytes: vec![7; 1000]
                }]
            );
            assert_eq!(
                events(&mut a),
                [Event::Data {
                    channel: at,
                    bytes: Vec::new()
                }]
            );
            b.close(there);
            cross(&mut a, &mut b, n);
            assert_eq!(events(&mut a), [Event::Closed { channel: at, result: 0 }]);
            assert_eq!(
                events(&mut b),
                [Event::Closed {
                    channel: there,
                    result: 0
                }]
            );
            assert!(a.is_empty() && b.is_empty());
        }
    }

    #[test]
    fn a_service_that_is_not_there_is_refused() {
        let (mut a, mut b) = (Channels::new(), Channels::new());
        let at = a.open(0x0011);
        cross(&mut a, &mut b, 100);
        assert_eq!(events(&mut a), [Event::Closed { channel: at, result: 2 }]);
        assert!(events(&mut b).is_empty() && b.is_empty());
    }

    /// The bytes of the exchange as the specification's figures lay them out.
    #[test]
    fn the_bytes_of_a_connection() {
        let mut a = Channels::new();
        a.open(PSM_SDP);
        assert_eq!(a.next_out().unwrap(), [8, 0, 1, 0, 2, 1, 4, 0, 1, 0, 0x40, 0]);
        // the answer, its configuration in the same packet: a phone's MTU of 1,000, a flush timeout beside it
        let answer = [3, 1, 8, 0, 0x50, 0, 0x40, 0, 0, 0, 0, 0];
        let configure = [4, 9, 12, 0, 0x40, 0, 0, 0, 1, 2, 0xE8, 3, 2, 2, 0xFF, 0xFF];
        let p = [&[28, 0, 1, 0][..], &answer, &configure].concat();
        a.hears(true, &p[..5]);
        a.hears(false, &p[5..]);
        assert_eq!(
            a.next_out().unwrap(),
            [12, 0, 1, 0, 4, 2, 8, 0, 0x50, 0, 0, 0, 1, 2, 0x9B, 6]
        );
        assert_eq!(a.next_out().unwrap(), [10, 0, 1, 0, 5, 9, 6, 0, 0x50, 0, 0, 0, 0, 0]);
        assert!(a.next_event().is_none(), "its answer to ours is out");
        a.hears(true, &[10, 0, 1, 0, 5, 2, 6, 0, 0x40, 0, 0, 0, 0, 0]);
        assert!(matches!(a.next_event(), Some(Event::Opened { channel: 0x40, .. })));
        assert_eq!(a.mtu(0x40), 1000);
        // an echo, an information request, a command not known
        a.hears(true, &[6, 0, 1, 0, 8, 3, 2, 0, 1, 2]);
        assert_eq!(a.next_out().unwrap(), [6, 0, 1, 0, 9, 3, 2, 0, 1, 2]);
        a.hears(true, &[6, 0, 1, 0, 0x0A, 4, 2, 0, 1, 0]);
        assert_eq!(a.next_out().unwrap(), [8, 0, 1, 0, 0x0B, 4, 4, 0, 1, 0, 1, 0]);
        a.hears(true, &[4, 0, 1, 0, 0x33, 5, 0, 0]);
        assert_eq!(a.next_out().unwrap(), [6, 0, 1, 0, 1, 5, 2, 0, 0, 0]);
    }

    #[test]
    fn what_is_cut_or_foreign_is_passed_over() {
        let mut a = Channels::new();
        for p in [
            &[][..],
            &[1],
            &[0, 0, 1, 0],
            &[9, 0, 1, 0, 2, 1, 40, 0, 1, 0, 1, 0, 0],
            &[2, 0, 0x77, 0, 1, 2],
        ] {
            a.hears(true, p);
        }
        a.hears(false, &[1, 2, 3]);
        assert!(a.next_out().is_none() && a.next_event().is_none());
    }
}
