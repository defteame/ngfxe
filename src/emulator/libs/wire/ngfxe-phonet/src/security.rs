// SPDX-License-Identifier: MPL-2.0

//! The security service's message (resource `0x08`) that says how far the phone is with its SIM card: whether it asks for
//! the PIN, has found no card, or is still at it.
//!
//! The codes are those the phones answer \[C:run, on 6220 06.34, 6610i 04.40, 7250i 05.41, 3220 06.22 and 5140 03.17\]: a
//! start with a card, with one whose PIN is asked for, and with none. `Accepted` comes before the card's contacts and
//! messages can be read, by up to eight seconds. A 6220 whose card was taken out and put back goes on saying `NoCard`.

use alloc::vec::Vec;

use crate::isi;

/// The security service's resource (the FBUS frame's type).
pub const PN_SECURITY: u8 = 0x08;
/// How far the phone is (answer `0x12`).
pub const STATE: u8 = 0x11;

/// How far the phone is with its SIM card.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CardState {
    /// It asks for the PIN.
    Pin,
    /// It took the card: no code is asked for, or it was given.
    Accepted,
    /// It looks for the card.
    Looking,
    /// It found none.
    NoCard,
    /// Another answer, by its code.
    Other(u8),
}

/// `0x11`: how far the phone is.
#[must_use]
pub fn state() -> Vec<u8> {
    isi::request(STATE, &[0, 0])
}

/// Reads [`state`]'s answer; `None` when it is another, or cut short.
#[must_use]
pub fn state_answer(p: &[u8]) -> Option<CardState> {
    if *p.get(isi::BODY_MSG_ID)? != STATE + 1 {
        return None;
    }
    Some(match *p.get(4)? {
        0x02 => CardState::Pin,
        0x05 => CardState::Accepted,
        0x07 => CardState::Looking,
        0x16 => CardState::NoCard,
        c => CardState::Other(c),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phones_answers_are_told_apart() {
        assert_eq!(state(), [0, 1, 0, 0x11, 0, 0]);
        let of = |c: u8| state_answer(&[1, 0x5C, 0, 0x12, c, 0x63, 0, 0]);
        assert_eq!(
            [0x02, 0x05, 0x07, 0x16, 0x33].map(of),
            [
                Some(CardState::Pin),
                Some(CardState::Accepted),
                Some(CardState::Looking),
                Some(CardState::NoCard),
                Some(CardState::Other(0x33)),
            ]
        );
        assert_eq!(state_answer(&[1, 0x5C, 0, 0x12]), None);
        assert_eq!(state_answer(&[1, 0x5C, 0, 0x13, 5]), None);
    }
}
