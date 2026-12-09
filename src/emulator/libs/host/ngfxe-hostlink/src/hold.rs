// SPDX-License-Identifier: MPL-2.0

//! The hold: guest time waits for a PC tool's late ACK, briefly, so the phone does not send its frame again.
//!
//! The phone sends an unacknowledged frame again after about 0.5 s of its own time, and gives up after two repeats
//! \[C:run\] (RH-20, RM-37, NHL-4JX, RH-37, NPL-5: 486 to 500 ms). Gammu keeps a repeated frame as a new one and loses the
//! answer ("Missed part of multiframe msg"). The tool is not slow on a cable; here its ACK comes through a socket, a
//! container's proxy and a pty, and a busy computer can make it wait longer than that.
//!
//! So when a frame that answers the tool's request has waited [`AFTER_US`] of guest time, no further slice runs until the
//! ACK comes. Only the frontend's pacing changes: the phone sees an ACK a little sooner in its own time, and a replay,
//! which holds bytes at steps and no wall clock, is exact. A tool that does not answer must not freeze the phone, so a
//! hold lasts [`EACH_US`] at most, holds take at most [`SHARE_US`] of any [`WINDOW_US`], and after one that ran out there
//! is no other until the tool ACKs again.
//!
//! What is never waited for: the frames tools do not ACK (the trace, 0x00, and RLP, 0xF1), a frame for every device, an
//! indication the tool did not ask for, and ngfxe's own PC, which hears the phone only between slices.

use std::collections::VecDeque;

use ngfxe_phonet::fbus::{DEV_PHONE, SEQ_COUNTER_MASK, TYPE_ACK, TYPE_TRACE};
use ngfxe_phonet::scan::Scan;

/// Guest time a frame waits for its ACK before the wall does, microseconds: short of the phone's own 486 ms.
pub const AFTER_US: u64 = 400_000;
/// The longest one hold lasts, wall microseconds.
pub const EACH_US: u64 = 600_000;
/// The most wall time held in any [`WINDOW_US`].
pub const SHARE_US: u64 = 3_000_000;
/// The window [`SHARE_US`] is counted over.
pub const WINDOW_US: u64 = 10_000_000;
/// How soon to look again, wall microseconds.
pub const LOOK_US: u64 = 1_000;

/// RLP frames (data calls), which tools leave unACKed.
const TYPE_RLP: u8 = 0xF1;
/// Every device's address: the phone's broadcasts.
const DEV_ALL: u8 = 0xFF;
/// Gammu's model request, and the type it is answered with.
const MODEL: (u8, u8) = (0xD1, 0xD2);

/// A frame of the phone's that waits for the tool's ACK.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Waiting {
    typ: u8,
    seq: u8,
    /// When the phone sent it, guest ticks.
    at: u64,
}

/// What a link does next.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// Nothing to wait for: run on.
    No,
    /// Run no slice; look again after this many microseconds.
    Wait(u64),
    /// A hold has just ended, after this many microseconds of wall: guest time follows the wall from here.
    Over(u64),
}

/// A cable watched for ACKs that are late.
#[derive(Clone, Debug)]
pub struct Hold {
    hz: u64,
    phone: Scan,
    tool: Scan,
    /// The type of the tool's last request, while its answer is not whole.
    asked: Option<u8>,
    waiting: Option<Waiting>,
    /// The wall at which the hold in progress began.
    since: Option<u64>,
    /// Holds that ended, by when and how long.
    past: VecDeque<(u64, u64)>,
    /// A hold ran out: none until the tool ACKs again.
    given_up: bool,
}

impl Hold {
    /// A cable nobody has talked on, at `hz` guest ticks a second.
    #[must_use]
    pub fn new(hz: u64) -> Hold {
        Hold {
            hz: hz.max(1),
            phone: Scan::default(),
            tool: Scan::of(DEV_PHONE),
            asked: None,
            waiting: None,
            since: None,
            past: VecDeque::new(),
            given_up: false,
        }
    }

    /// A new tool, or none: nothing it left unACKed is waited for.
    pub fn reset(&mut self) {
        *self = Hold::new(self.hz);
    }

    /// Bytes the phone sent the tool at guest tick `tick`.
    pub fn from_phone(&mut self, bytes: &[u8], tick: u64) {
        self.phone.push(bytes);
        while let Some(f) = self.phone.next_frame() {
            let Some((_, seq)) = f.trailer() else { continue };
            let answers = self.asked.is_some_and(|t| f.typ == t || (t, f.typ) == MODEL);
            if matches!(f.typ, TYPE_ACK | TYPE_TRACE | TYPE_RLP) || f.dest == DEV_ALL || !answers {
                continue;
            }
            self.waiting = Some(Waiting {
                typ: f.typ,
                seq: seq & SEQ_COUNTER_MASK,
                at: tick,
            });
        }
    }

    /// Bytes the tool sent, as they arrive (the phone has not seen them yet).
    pub fn from_tool(&mut self, bytes: &[u8]) {
        self.tool.push(bytes);
        while let Some(f) = self.tool.next_frame() {
            if f.typ != TYPE_ACK {
                self.asked = Some(f.typ);
                continue;
            }
            self.given_up = false;
            if let (Some(w), &[typ, seq, ..]) = (self.waiting, f.block.as_slice())
                && w.typ == typ
                && w.seq == seq & SEQ_COUNTER_MASK
            {
                self.waiting = None;
            }
        }
    }

    /// Whether to wait, at guest tick `tick` and wall `wall_us`. `allowed` is false where the phone must not stop: the
    /// person is pressing a key.
    pub fn look(&mut self, tick: u64, wall_us: u64, allowed: bool) -> Held {
        let late = self.waiting.is_some_and(|w| {
            let us = u128::from(tick.saturating_sub(w.at)) * 1_000_000 / u128::from(self.hz);
            us >= u128::from(AFTER_US)
        });
        let held = self.since.map(|s| wall_us.saturating_sub(s));
        let out = held.is_some_and(|h| h >= EACH_US);
        if late && allowed && !self.given_up && !out && self.room(wall_us, held.unwrap_or(0)) {
            let _ = self.since.get_or_insert(wall_us);
            return Held::Wait(LOOK_US);
        }
        let Some(held) = held else { return Held::No };
        // over: the ACK came, the caps were reached, or the person pressed a key
        self.since = None;
        self.past.push_back((wall_us, held));
        self.given_up |= late && allowed;
        Held::Over(held)
    }

    /// Whether the window has room for more than `now_held`.
    fn room(&mut self, wall_us: u64, now_held: u64) -> bool {
        while self
            .past
            .front()
            .is_some_and(|(end, _)| end.saturating_add(WINDOW_US) < wall_us)
        {
            self.past.pop_front();
        }
        let past: u64 = self.past.iter().map(|(_, h)| h).sum();
        past.saturating_add(now_held) < SHARE_US
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_phonet::fbus::{DEV_PC, FRAME_ID, encode_frame};

    use super::*;

    const HZ: u64 = 1_000_000; // a tick is a microsecond

    fn frame(dest: u8, src: u8, typ: u8, block: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; block.len() + 16];
        let n = encode_frame(&mut f, FRAME_ID, dest, src, typ, block);
        f.truncate(n as usize);
        f
    }
    /// The tool asks for `typ`.
    fn ask(h: &mut Hold, typ: u8) {
        h.from_tool(&frame(DEV_PHONE, DEV_PC, typ, &[0, 1, 0, 1, 0x40]));
    }
    /// The phone's frame of `typ`, sequence `seq`, at `tick`.
    fn says(h: &mut Hold, typ: u8, seq: u8, tick: u64) {
        h.from_phone(&frame(DEV_PC, DEV_PHONE, typ, &[9, 9, 2, seq]), tick);
    }
    fn acks(h: &mut Hold, typ: u8, seq: u8) {
        h.from_tool(&frame(DEV_PHONE, DEV_PC, TYPE_ACK, &[typ, seq]));
    }

    #[test]
    fn a_late_ack_is_waited_for_and_the_phone_runs_on_once_it_comes() {
        let mut h = Hold::new(HZ);
        ask(&mut h, 0x6D);
        says(&mut h, 0x6D, 0x41, 1_000);
        assert_eq!(h.look(1_000 + AFTER_US - 1, 10, true), Held::No, "not late yet");
        assert_eq!(h.look(1_000 + AFTER_US, 20, true), Held::Wait(LOOK_US));
        assert_eq!(h.look(1_000 + AFTER_US, 90_020, true), Held::Wait(LOOK_US));
        acks(&mut h, 0x6D, 0x02);
        assert_eq!(
            h.look(1_000 + AFTER_US, 95_020, true),
            Held::Wait(LOOK_US),
            "another frame's"
        );
        acks(&mut h, 0x6D, 0x01);
        assert_eq!(h.look(1_000 + AFTER_US, 100_020, true), Held::Over(100_000));
        assert_eq!(h.look(9_000_000, 100_030, true), Held::No);
    }

    #[test]
    fn what_tools_never_ack_and_did_not_ask_for_is_not_waited_for() {
        let mut h = Hold::new(HZ);
        says(&mut h, 0x0A, 0x41, 0); // nothing asked yet: the phone's own news
        assert_eq!(h.look(AFTER_US * 2, 0, true), Held::No);
        ask(&mut h, 0x14);
        for typ in [0x0A, TYPE_TRACE, TYPE_RLP, TYPE_ACK] {
            says(&mut h, typ, 0x41, 0);
        }
        h.from_phone(&frame(DEV_ALL, DEV_PHONE, 0x14, &[0, 1, 0x41]), 0);
        assert_eq!(h.look(AFTER_US * 2, 0, true), Held::No);
        // Gammu's model request is answered under another type
        ask(&mut h, 0xD1);
        says(&mut h, 0xD2, 0x41, 0);
        assert_eq!(h.look(AFTER_US, 0, true), Held::Wait(LOOK_US));
        // never with a key down
        assert_eq!(h.look(AFTER_US, 10, false), Held::Over(10));
        assert_eq!(h.look(AFTER_US, 20, false), Held::No);
    }

    /// A tool that never ACKs costs the phone one hold; its next ACK allows them again.
    #[test]
    fn a_dead_tool_costs_one_hold() {
        let mut h = Hold::new(HZ);
        ask(&mut h, 0x6D);
        let (mut guest, mut wall, mut held) = (0u64, 0u64, 0u64);
        for k in 0..100u8 {
            says(&mut h, 0x6D, 0x40 | (k & 7), guest);
            guest += AFTER_US;
            wall += AFTER_US;
            loop {
                match h.look(guest, wall, true) {
                    Held::Wait(us) => {
                        wall += us;
                        held += us;
                    }
                    Held::Over(us) => assert!(us <= EACH_US + LOOK_US, "{us}"),
                    Held::No => break,
                }
            }
            guest += 100_000;
            wall += 100_000;
        }
        assert_eq!(held, EACH_US);
        acks(&mut h, 0x6D, 0x00);
        says(&mut h, 0x6D, 0x43, guest);
        assert_eq!(h.look(guest + AFTER_US, wall, true), Held::Wait(LOOK_US), "it is back");
    }

    /// A tool that ACKs everything far too late never takes more than three tenths of the wall.
    #[test]
    fn a_slow_tool_takes_three_tenths_at_most() {
        let mut h = Hold::new(HZ);
        ask(&mut h, 0x6D);
        let (mut guest, mut wall, mut held) = (0u64, 0u64, 0u64);
        let mut k = 0u8;
        while wall < 60_000_000 {
            says(&mut h, 0x6D, 0x40 | (k & 7), guest);
            let sent = wall;
            let mut acked = false;
            while !acked {
                match h.look(guest, wall, true) {
                    Held::Wait(us) => {
                        wall += us;
                        held += us;
                    }
                    Held::Over(_) | Held::No => {
                        guest += 1_000;
                        wall += 1_000;
                    }
                }
                if wall >= sent + 900_000 {
                    acks(&mut h, 0x6D, k & 7);
                    acked = true;
                }
            }
            k = k.wrapping_add(1);
        }
        assert!(held * 10 <= wall * 3 + EACH_US * 10, "{held} of {wall}");
        assert!(guest * 10 >= wall * 6, "{guest} of {wall}");
    }
}
