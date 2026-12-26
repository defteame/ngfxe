// SPDX-License-Identifier: MPL-2.0

//! A headset's side of its line to a phone, whose words are a modem's, by either of two profiles, the phone's choice:
//!
//! - Headset 1.1 (Bluetooth profiles, part K:6): the phone says when it rings and what the volumes are; the headset has
//!   one button, and what that means is the phone's to know;
//! - Hands-Free 1.0: the headset asks at the line's start what the phone tells of itself (4.2), follows its calls by
//!   that, and says itself what the button means: it takes a call (4.13), ends one (4.14, 4.15), and with none dials
//!   the last number (4.18).
//!
//! The headset may turn the volumes itself.
//!
//! The call's sound is no part of it: that has a link of its own beside the data
//! ([`Body::Voice`](ngfxe_bluetooth::air::Body::Voice)).

use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec::Vec;

/// The highest volume (4.7).
pub const VOLUME_MAX: u8 = 15;
/// The longest line kept: the phone's are a dozen bytes.
const LINE_MAX: usize = 80;
/// The most commands that wait for the answer to the one before them.
const WAITING_MAX: usize = 4;

/// What a headset does or is told, for the person.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The phone has a line to it.
    Connected,
    /// The phone's line to it is over.
    Gone,
    /// The phone rings.
    Ring,
    /// The loudspeaker's volume, 0 to [`VOLUME_MAX`].
    Speaker(u8),
    /// The microphone's gain, 0 to [`VOLUME_MAX`].
    Microphone(u8),
    /// A call's sound comes and goes over it, or no more.
    Voice(bool),
}

/// What the headset says first on a Hands-Free line (4.2.1): what it can do (its volumes set from the phone), then
/// which numbers the phone tells, what they are now, and that it wants to hear when one changes.
const FIRST: [&[u8]; 4] = [b"AT+BRSF=16\r", b"AT+CIND=?\r", b"AT+CIND?\r", b"AT+CMER=3,0,0,1\r"];

/// The phone's calls, as its Hands-Free line tells them.
#[derive(Clone, Debug, Default)]
struct Calls {
    /// Which of the phone's numbers, counted from 1, is whether a call is up, and which how far one has got; 0: not said.
    places: (usize, usize),
    /// A call is up.
    up: bool,
    /// How far one has got: 1 the phone rings, 2 and 3 it calls somebody.
    setup: u8,
}

impl Calls {
    /// The phone's number at `place` is `n`.
    const fn set(&mut self, place: usize, n: u8) {
        if place == self.places.0 {
            self.up = n != 0;
        }
        if place == self.places.1 {
            self.setup = n;
        }
    }

    /// `+CIND:`'s words: the names of the numbers, or the numbers.
    fn told(&mut self, l: &[u8]) {
        let words = l.split(|&b| b == b'"');
        if l.contains(&b'"') {
            // every second piece is a name, the first of them the first number's
            for (k, name) in words.skip(1).step_by(2).enumerate() {
                match name {
                    b"call" => self.places.0 = k + 1,
                    b"callsetup" | b"call_setup" => self.places.1 = k + 1,
                    _ => {}
                }
            }
            return;
        }
        for (k, n) in l.split(|&b| b == b',').enumerate() {
            if let Some(n) = number(n) {
                self.set(k + 1, n);
            }
        }
    }
}

/// `l` as a number.
fn number(l: &[u8]) -> Option<u8> {
    core::str::from_utf8(l.trim_ascii()).ok()?.parse().ok()
}

/// The headset's end of the line.
#[derive(Clone, Debug, Default)]
pub struct Headset {
    line: Vec<u8>,
    /// A command is without its answer.
    asked: bool,
    waiting: VecDeque<Vec<u8>>,
    /// The line is Hands-Free's.
    calls: Option<Calls>,
}

impl Headset {
    /// The end of a Hands-Free line, and what it says first.
    #[must_use]
    pub fn hands_free() -> (Headset, Vec<u8>) {
        let [first, rest @ ..] = FIRST;
        let h = Headset {
            asked: true,
            waiting: rest.map(<[u8]>::to_vec).into(),
            calls: Some(Calls::default()),
            ..Headset::default()
        };
        (h, first.to_vec())
    }

    /// The button: it takes a call and ends one.
    pub fn press(&mut self) -> Option<Vec<u8>> {
        let command: &[u8] = match &self.calls {
            None => b"AT+CKPD=200\r",
            Some(Calls { setup: 1, .. }) => b"ATA\r",
            Some(Calls {
                up: false, setup: 0, ..
            }) => b"AT+BLDN\r",
            Some(_) => b"AT+CHUP\r",
        };
        self.command(command.to_vec())
    }

    /// The loudspeaker's volume was turned to `volume` at the headset.
    pub fn speaker(&mut self, volume: u8) -> Option<Vec<u8>> {
        self.command(format!("AT+VGS={}\r", volume.min(VOLUME_MAX)).into_bytes())
    }

    /// The microphone's gain was turned to `gain` at the headset.
    pub fn microphone(&mut self, gain: u8) -> Option<Vec<u8>> {
        self.command(format!("AT+VGM={}\r", gain.min(VOLUME_MAX)).into_bytes())
    }

    /// `command`, to be sent now, or after the answer to the one before it: a modem takes one at a time.
    fn command(&mut self, command: Vec<u8>) -> Option<Vec<u8>> {
        if !self.asked {
            self.asked = true;
            return Some(command);
        }
        if self.waiting.len() < WAITING_MAX {
            self.waiting.push_back(command);
        }
        None
    }

    /// Bytes from the phone: what they say, and the command that may go now.
    pub fn feed(&mut self, bytes: &[u8]) -> (Vec<Heard>, Option<Vec<u8>>) {
        let (mut heard, mut next) = (Vec::new(), None);
        for &b in bytes {
            if b != b'\r' && b != b'\n' {
                if self.line.len() < LINE_MAX {
                    self.line.push(b);
                }
                continue;
            }
            let line = core::mem::take(&mut self.line);
            match line.trim_ascii() {
                b"RING" => {
                    heard.push(Heard::Ring);
                    // a phone that doesn't tell how far a call has got rings until it is up
                    if let Some(c) = self.calls.as_mut().filter(|c| c.places.1 == 0) {
                        c.setup = 1;
                    }
                }
                b"OK" | b"ERROR" if self.asked => {
                    self.asked = false;
                    if let Some(c) = self.waiting.pop_front() {
                        next = self.command(c);
                    }
                }
                l => {
                    // Headset writes a volume with "=", Hands-Free its own words with ":"
                    let Some(at) = l.iter().position(|b| matches!(b, b'=' | b':')) else {
                        continue;
                    };
                    let (head, rest) = (&l[..at], &l[at + 1..]);
                    let level = || number(rest).filter(|&n| n <= VOLUME_MAX);
                    match (head, &mut self.calls) {
                        (b"+VGS", _) => heard.extend(level().map(Heard::Speaker)),
                        (b"+VGM", _) => heard.extend(level().map(Heard::Microphone)),
                        (b"+CIND", Some(c)) => c.told(rest),
                        (b"+CIEV", Some(c)) => {
                            let mut two = rest.splitn(2, |&b| b == b',').map(number);
                            if let (Some(Some(place)), Some(Some(n))) = (two.next(), two.next()) {
                                c.set(place.into(), n);
                                if c.up && c.places.1 == 0 {
                                    c.setup = 0;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        (heard, next)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec;

    use super::*;

    #[test]
    fn the_phones_words() {
        let mut h = Headset::default();
        let (heard, next) =
            h.feed(b"\r\nRING\r\n\r\n+VGS=9\r\n\r\n+VGM= 15\r\n\r\n+VGS=16\r\n\r\n+CIEV: 1,1\r\n\r\nRI");
        assert_eq!(heard, [Heard::Ring, Heard::Speaker(9), Heard::Microphone(15)]);
        assert_eq!(next, None);
        assert_eq!(h.feed(b"NG\r\n").0, [Heard::Ring], "a word in two pieces");
        // no end of it, and then a word
        h.feed(&[b'x'; 5000]);
        assert_eq!(h.feed(b"\r\nRING\r\n").0, [Heard::Ring]);
    }

    /// The words of a Hands-Free line: the start, a call that rings and is taken, one that is ended, the last number.
    #[test]
    fn the_button_by_the_phones_calls() {
        let (mut h, first) = Headset::hands_free();
        assert_eq!(first, b"AT+BRSF=16\r");
        let mut says = |words: &[u8]| {
            let (heard, next) = h.feed(words);
            (heard, next.map(|c| String::from_utf8(c).unwrap()))
        };
        let next = |c: &str| (Vec::new(), Some(String::from(c)));
        // an older phone doesn't know the first
        assert_eq!(says(b"\r\nERROR\r\n"), next("AT+CIND=?\r"));
        let names = b"\r\n+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3))\r\n\r\nOK\r\n";
        assert_eq!(says(names), next("AT+CIND?\r"));
        assert_eq!(says(b"\r\n+CIND: 1,0,0\r\n\r\nOK\r\n"), next("AT+CMER=3,0,0,1\r"));
        assert_eq!(says(b"\r\nOK\r\n\r\n+VGS: 7\r\n"), (vec![Heard::Speaker(7)], None));
        assert_eq!(says(b"\r\n+CIEV: 3,1\r\n\r\nRING\r\n"), (vec![Heard::Ring], None));

        let mut pressed = |words: &[u8]| {
            h.feed(words);
            let c = h.press().map(|c| String::from_utf8(c).unwrap());
            h.feed(b"\r\nOK\r\n");
            c.unwrap()
        };
        assert_eq!(pressed(b""), "ATA\r");
        assert_eq!(pressed(b"\r\n+CIEV: 2,1\r\n\r\n+CIEV: 3,0\r\n"), "AT+CHUP\r");
        assert_eq!(pressed(b"\r\n+CIEV: 2,0\r\n"), "AT+BLDN\r");
        // it calls somebody
        assert_eq!(pressed(b"\r\n+CIEV: 3,2\r\n"), "AT+CHUP\r");
        // no number, no such number
        h.feed(b"\r\n+CIEV: 3\r\n\r\n+CIEV: x,1\r\n\r\n+CIEV: 9,1\r\n\r\n+CIEV: 300,300\r\n");
        assert_eq!(h.calls.as_ref().map(|c| (c.up, c.setup)), Some((false, 2)));
    }

    /// A phone that tells whether a call is up and no more: its RING says that one waits.
    #[test]
    fn a_phone_that_tells_less() {
        let (mut h, _) = Headset::hands_free();
        h.feed(b"\r\nOK\r\n\r\n+CIND: (\"call\",(0,1))\r\n\r\nOK\r\n\r\n+CIND: 0\r\n\r\nOK\r\n\r\nOK\r\n");
        h.feed(b"\r\nRING\r\n");
        assert_eq!(h.press().as_deref(), Some(&b"ATA\r"[..]));
        h.feed(b"\r\nOK\r\n\r\n+CIEV: 1,1\r\n");
        assert_eq!(h.press().as_deref(), Some(&b"AT+CHUP\r"[..]));
    }

    #[test]
    fn one_command_at_a_time() {
        let mut h = Headset::default();
        assert_eq!(h.press().as_deref(), Some(&b"AT+CKPD=200\r"[..]));
        assert_eq!((h.speaker(3), h.microphone(200)), (None, None));
        assert_eq!(h.feed(b"\r\nOK\r\n").1.as_deref(), Some(&b"AT+VGS=3\r"[..]));
        assert_eq!(h.feed(b"\r\nERROR\r\n").1.as_deref(), Some(&b"AT+VGM=15\r"[..]));
        assert_eq!(h.feed(b"\r\nOK\r\n\r\nOK\r\n").1, None);
        assert!(h.press().is_some());
        for _ in 0..100 {
            assert_eq!(h.press(), None);
        }
        assert_eq!(h.waiting.len(), WAITING_MAX);
    }
}
