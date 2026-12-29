// SPDX-License-Identifier: MPL-2.0

//! Whether the telephone of a two-node phone is on, as the modem's own software tells the other processor.
//!
//! On such a phone the modem runs from the battery on, and the power key switches its radio alone
//! (`ngfxe_desc::PowerKey::Telephone`): no register of the node says which it is. Its software sends the other
//! processor a message at each change, and one as it comes up. The node reads those as they leave through the
//! inter-processor UART ([`crate::xbus`]); nothing is asked, answered or held up for it. Until the software has told a
//! state since the modem's last reset, none is known: an earlier one counts for nothing, and a modem that tells it in
//! another way is never taken for one whose telephone is off.
//!
//! **On the line** \[C:run: every one of 10,371 sendings of the 9500's software and the 7710's, restarts among them\]:
//! a header of four bytes: its kind, two bytes and a check byte over the three (CRC-8, polynomial `0x07`). The kinds
//! `0x20` and `0x28` bring a message, whose length is the two bytes, the high one first. Any other header stands alone,
//! whatever its two bytes say: the go-ahead for the far end's next message (`0x30`, with that one's kind), the ones of
//! a start (`0x10`, and `0xF0` with `02 03` after a restart).
//!
//! **What follows** \[C:run, the names R: Nokia's published message headers\]: a message of the phone's own network:
//! media, receiver, sender, resource, length (two bytes), the two objects, a transaction, the message's number, its
//! contents. The resource `0x15` is the modem's state, its message `0xC0` tells it: the state, then how far the modem
//! is on the way there. State 1 is a working telephone, `0x0A` one with its radio switched off.
//!
//! A reader that starts in the middle, or meets a damaged header, moves on byte by byte until a header checks.

/// A header's bytes.
const HEADER: usize = 4;
/// The kinds of the headers a message follows.
const MESSAGE: [u8; 2] = [0x20, 0x28];
/// The resource's place in what follows the header, and the modem's state among the resources.
const RESOURCE_AT: u8 = 3;
const MODEM_STATE: u8 = 0x15;
/// The message number's place, and the message that tells the state.
const MESSAGE_AT: u8 = 9;
const STATE_TOLD: u8 = 0xC0;
/// The state's place in it, and a working telephone's.
const STATE_AT: u8 = 10;
const NORMAL: u8 = 0x01;

/// The state the modem told last, and the message on its way out.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "x->telephone.")]
pub(crate) struct Telephone {
    /// The last bytes sent outside of what follows a header: a header, once four of them check.
    #[whole]
    header: [u8; HEADER],
    /// How many of them count.
    #[state]
    n_header: u8,
    /// What of the message is still to come.
    #[state]
    left: u16,
    /// The next byte's place in it, no further than a byte counts.
    #[state]
    at: u8,
    /// It tells the state, as far as it is known.
    #[state]
    tells: bool,
    /// The software told a state since the reset.
    #[state]
    told: bool,
    /// The state told last.
    #[state]
    state: u8,
}

/// The header's check byte.
fn check(bytes: [u8; HEADER - 1]) -> u8 {
    bytes.iter().fold(0, |crc, b| {
        (0..8).fold(crc ^ b, |c: u8, _| if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 })
    })
}

impl Telephone {
    /// Nothing told yet.
    pub(crate) const fn new() -> Telephone {
        Telephone {
            header: [0; HEADER],
            n_header: 0,
            left: 0,
            at: 0,
            tells: false,
            told: false,
            state: 0,
        }
    }

    /// Whether the telephone works, by the state told last; `None` until one was told.
    pub(crate) const fn on(&self) -> Option<bool> {
        if self.told { Some(self.state == NORMAL) } else { None }
    }

    /// The byte `b` left the node.
    pub(crate) fn sent(&mut self, b: u8) {
        if self.left != 0 {
            self.left -= 1;
            match self.at {
                RESOURCE_AT => self.tells = b == MODEM_STATE,
                MESSAGE_AT => self.tells &= b == STATE_TOLD,
                STATE_AT if self.tells => (self.told, self.state) = (true, b),
                _ => {}
            }
            self.at = self.at.saturating_add(1);
            return;
        }
        self.header.rotate_left(1);
        self.header[HEADER - 1] = b;
        self.n_header += 1;
        if usize::from(self.n_header) < HEADER {
            return;
        }
        let [kind, high, low, sum] = self.header;
        if check([kind, high, low]) != sum {
            self.n_header -= 1;
            return;
        }
        self.n_header = 0;
        if MESSAGE.contains(&kind) {
            (self.left, self.at, self.tells) = (u16::from_be_bytes([high, low]), 0, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A message of kind `0x28` with its header.
    fn message(body: &[u8]) -> Vec<u8> {
        let len = u16::try_from(body.len()).unwrap().to_be_bytes();
        let header = [0x28, len[0], len[1]];
        [&header[..], &[check(header)], body].concat()
    }

    /// The modem's state message as the 9500's software sends it.
    fn told(state: u8, way: u8) -> Vec<u8> {
        message(&[0, 0, 0, 0x15, 6, 0, 0x4A, 0x2F, 0, 0xC0, state, way])
    }

    fn after(sent: &[u8]) -> Telephone {
        let mut t = Telephone::new();
        sent.iter().for_each(|b| t.sent(*b));
        t
    }

    /// The headers of the 9500's runs check: a message of twelve bytes, a go-ahead, the one after a restart.
    #[test]
    fn a_header_checks_as_the_modem_sends_it() {
        assert_eq!(told(0x0A, 0x12)[..4], [0x28, 0x00, 0x0C, 0x36]);
        assert_eq!(check([0x30, 0x20, 0x00]), 0x4F);
        assert_eq!(check([0xF0, 0x02, 0x03]), 0x4F);
    }

    /// Not known until the modem tells a state; on with a working telephone, off with any other; the way there doesn't
    /// count.
    #[test]
    fn it_is_what_the_modem_told_last() {
        assert_eq!(Telephone::new().on(), None);
        let mut sent = told(0x0A, 0x04);
        assert_eq!(after(&sent[..HEADER + usize::from(STATE_AT)]).on(), None);
        assert_eq!(after(&sent).on(), Some(false));
        sent.extend(told(0x01, 0x03));
        assert_eq!(after(&sent).on(), Some(true));
        sent.extend(told(0x0A, 0x03));
        assert_eq!(after(&sent).on(), Some(false));
    }

    /// Nothing else on the line is taken for it, or keeps the next from being read: a go-ahead, the header after a
    /// restart, another resource's message, another message of the same resource, one too short to tell a state, one of
    /// the greatest length.
    #[test]
    fn no_other_message_tells_it() {
        let on = told(0x01, 0x04);
        let go_ahead = [0x30, 0x20, 0x00, 0x4F];
        let restarted = [0xF0, 0x02, 0x03, 0x4F];
        let mut other = [0, 0, 0, 0x0A, 6, 0, 0x4A, 0x2F, 0, 0xC0, 0x0A, 0];
        let resource = message(&other);
        (other[3], other[9]) = (0x15, 0x65);
        let answer = message(&other);
        let short = message(&[0, 0, 0, 0x15, 0, 0, 0, 0, 0, 0xC0]);
        let mut long = alloc::vec![0; 0xFFFF];
        (long[3], long[9 + 256], long[10 + 256]) = (0x15, 0xC0, 0x0A);
        for sent in [&go_ahead[..], &restarted, &resource, &answer, &short, &message(&long)] {
            let t = after(&[&on[..], sent].concat());
            assert_eq!((t.on(), t.left, t.n_header), (Some(true), 0, 0), "{:02X?}", &sent[..4]);
            assert_eq!(after(sent).on(), None);
            assert_eq!(after(&[sent, &told(0x0A, 0x04)].concat()).on(), Some(false));
            assert_eq!(after(&[sent, &on].concat()).on(), Some(true), "the next is read");
        }
    }

    /// Begun anywhere in what goes by, the reader finds the next header by its check byte.
    #[test]
    fn it_finds_its_place_again() {
        let line = [told(0x0A, 0x04), told(0x0A, 0x04), told(0x01, 0x03), told(0x01, 0x04)].concat();
        for from in 0..line.len() / 2 {
            assert_eq!(after(&line[from..]).on(), Some(true), "from byte {from}");
        }
    }
}
