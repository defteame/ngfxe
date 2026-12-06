// SPDX-License-Identifier: MPL-2.0

//! The push-to-talk link's frames, which two services in separate sessions exchange so two phones talk in one group
//! \[S\]. A frame is a type octet and its fields; a text is a length octet and up to [`TEXT_MAX`] UTF-8 octets. No SIP
//! and no timing cross the link: each service plays what it is told on its own machine's time. Between the hosts each
//! frame follows its length, two octets big-endian (`ngfxe-hostlink`'s `poc`); the machine sees only these octets,
//! which the replay log keeps with their step.
//!
//! | type | frame | fields |
//! |---|---|---|
//! | `H` | hello | the version ([`VERSION`]), the side's user (empty from `ngfxe-hostlink`: users come with groups) |
//! | `J` | join | a group's address (`team&me@operator`), the user who joined it |
//! | `L` | leave | the group's address, the user |
//! | `S` | a burst starts | the group's address, the talker |
//! | `V` | voice | the sequence number, the AMR payload as the client sent it (at most [`PACKET_MAX`]) |
//! | `E` | the burst ends | — |
//!
//! Groups only: 3.17 declines an `INVITE` from the service (`603 Decline`), so a one-to-one call has no frame.

use alloc::vec::Vec;

/// The link's version, frame types and longest frame: `ngfxe-net-vocab`'s `poc` through the framework, which the host
/// reads too (and adds its own `T`).
pub use ngfxe_emu_core::poc::{END, FRAME_MAX, HELLO, JOIN, LEAVE, START, VERSION, VOICE};

use super::{PACKET_MAX, TEXT_MAX};

/// A link frame, decoded or to encode.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Frame<'a> {
    /// A side's hello: its version and its phone's user.
    Hello {
        /// The link version ([`VERSION`] on this side).
        version: u8,
        /// The user.
        user: &'a [u8],
    },
    /// A user joined a group.
    Join {
        /// The group's address.
        group: &'a [u8],
        /// The user.
        user: &'a [u8],
    },
    /// A user left a group.
    Leave {
        /// The group's address.
        group: &'a [u8],
        /// The user.
        user: &'a [u8],
    },
    /// A burst starts in a group.
    Start {
        /// The group's address.
        to: &'a [u8],
        /// Who talks.
        talker: &'a [u8],
    },
    /// A voice packet of the burst.
    Voice {
        /// Its sequence number.
        seq: u8,
        /// Its AMR payload.
        payload: &'a [u8],
    },
    /// The burst ends.
    End,
}

fn put(out: &mut Vec<u8>, t: &[u8]) {
    let t = &t[..t.len().min(TEXT_MAX)];
    out.push(t.len() as u8);
    out.extend_from_slice(t);
}

fn take<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (&n, rest) = b.split_first()?;
    let n = usize::from(n);
    if n > TEXT_MAX || rest.len() < n {
        return None;
    }
    let (t, rest) = rest.split_at(n);
    core::str::from_utf8(t).ok()?;
    *b = rest;
    Some(t)
}

impl<'a> Frame<'a> {
    /// The frame's octets; a text is cut at [`TEXT_MAX`] octets and a payload at [`PACKET_MAX`].
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match *self {
            Frame::Hello { version, user } => {
                out.extend_from_slice(&[HELLO, version]);
                put(&mut out, user);
            }
            Frame::Join { group, user } | Frame::Leave { group, user } => {
                out.push(if matches!(self, Frame::Join { .. }) {
                    JOIN
                } else {
                    LEAVE
                });
                put(&mut out, group);
                put(&mut out, user);
            }
            Frame::Start { to, talker } => {
                out.push(START);
                put(&mut out, to);
                put(&mut out, talker);
            }
            Frame::Voice { seq, payload } => {
                out.extend_from_slice(&[VOICE, seq]);
                out.extend_from_slice(&payload[..payload.len().min(PACKET_MAX)]);
            }
            Frame::End => out.push(END),
        }
        out
    }

    /// The frame in `b`, or `None` for an unknown type, a text too long or not UTF-8, octets left over, or a payload
    /// empty or past [`PACKET_MAX`].
    #[must_use]
    pub fn decode(b: &'a [u8]) -> Option<Frame<'a>> {
        let (&t, mut rest) = b.split_first()?;
        let f = match t {
            HELLO => {
                let (&version, r) = rest.split_first()?;
                rest = r;
                Frame::Hello {
                    version,
                    user: take(&mut rest)?,
                }
            }
            JOIN | LEAVE => {
                let group = take(&mut rest)?;
                let user = take(&mut rest)?;
                if t == JOIN {
                    Frame::Join { group, user }
                } else {
                    Frame::Leave { group, user }
                }
            }
            START => Frame::Start {
                to: take(&mut rest)?,
                talker: take(&mut rest)?,
            },
            VOICE => {
                let (&seq, payload) = rest.split_first()?;
                if payload.is_empty() || payload.len() > PACKET_MAX {
                    return None;
                }
                return Some(Frame::Voice { seq, payload });
            }
            END => Frame::End,
            _ => return None,
        };
        rest.is_empty().then_some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The host's hello (`HOST_HELLO`, which `ngfxe-hostlink` sends) decodes and encodes as this service's hello at the
    /// link's version with no user, within [`FRAME_MAX`].
    #[test]
    fn the_hosts_hello_is_the_links() {
        use ngfxe_emu_core::poc::HOST_HELLO;
        let hello = Frame::Hello {
            version: VERSION,
            user: b"",
        };
        assert_eq!(Frame::decode(&HOST_HELLO), Some(hello));
        assert_eq!(hello.encode(), HOST_HELLO);
        assert!(HOST_HELLO.len() <= FRAME_MAX);
    }

    #[test]
    fn every_frame_reads_back_as_it_was_written() {
        let payload = [7u8; 110];
        for f in [
            Frame::Hello {
                version: VERSION,
                user: b"bob",
            },
            Frame::Join {
                group: b"team&me@operator",
                user: b"bob",
            },
            Frame::Leave {
                group: b"team&me@operator",
                user: b"",
            },
            Frame::Start {
                to: b"team&me@operator",
                talker: b"me",
            },
            Frame::Voice {
                seq: 9,
                payload: &payload,
            },
            Frame::End,
        ] {
            let b = f.encode();
            assert!(b.len() <= FRAME_MAX);
            assert_eq!(Frame::decode(&b), Some(f));
        }
    }

    #[test]
    fn the_hello_and_the_join_are_their_octets() {
        let h = Frame::Hello {
            version: 1,
            user: b"me",
        };
        assert_eq!(h.encode(), b"H\x01\x02me");
        let j = Frame::Join {
            group: b"t&me@op",
            user: b"me",
        };
        assert_eq!(j.encode(), b"J\x07t&me@op\x02me");
    }

    #[test]
    fn what_is_not_a_frame_is_refused() {
        for b in [
            &b""[..],
            b"X",
            b"H",
            b"H\x01\x05me",
            b"J\x02me",
            b"E!",
            b"V\x01",
            b"S\x01a\x01b!",
            b"J\x02\xff\xfe\x01a",
        ] {
            assert_eq!(Frame::decode(b), None, "{b:?}");
        }
        let long = [1u8; PACKET_MAX + 2];
        let mut v = alloc::vec![VOICE];
        v.extend_from_slice(&long);
        assert_eq!(Frame::decode(&v), None);
        let mut t = alloc::vec![JOIN, (TEXT_MAX + 1) as u8];
        t.extend_from_slice(&[b'a'; TEXT_MAX + 1]);
        t.extend_from_slice(b"\x01a");
        assert_eq!(Frame::decode(&t), None);
    }

    #[test]
    fn a_text_past_the_bound_is_cut_there() {
        let long = [b'a'; TEXT_MAX + 40];
        let b = Frame::Hello {
            version: 1,
            user: &long,
        }
        .encode();
        assert_eq!(b.len(), 3 + TEXT_MAX);
        assert_eq!(
            Frame::decode(&b),
            Some(Frame::Hello {
                version: 1,
                user: &long[..TEXT_MAX]
            })
        );
    }
}
