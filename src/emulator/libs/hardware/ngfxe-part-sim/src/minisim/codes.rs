// SPDX-License-Identifier: MPL-2.0

//! The holder's codes and fixed dialling, on a card made with them ([`super::Make::codes`]), as GSM 11.11 V8.14.0 states
//! them \[S\].
//!
//! - The **PIN** (CHV1) and **PIN2** (CHV2) are verified, changed and unblocked, and the request for the PIN is switched
//!   on and off (§8.9 to §8.13). Three wrong tries in a row block a code, ten its unblocking code.
//! - A file's **access conditions** hold (§7.3, §10): with the request on, what the PIN protects is read once it was
//!   given.
//! - **Fixed dialling** (service 3) is on while the phone book is invalidated, which takes PIN2 (§11.5.1). The IMSI and
//!   the location are then invalidated at each power-on, so that only a phone that knows the service goes on the network
//!   (§10.3.7). The phone book can still be read (§9.3).
//!
//! The codes are made up, and the same on every card: [`PIN`], [`PIN2`] and their unblocking codes. They and the tries
//! are kept with the card ([`super::MiniSim::kept`]).

use alloc::vec::Vec;

use ngfxe_card::sim;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visitor};

use super::MiniSim;

/// A code as the card has it: up to eight ASCII digits, then `FF` (§9.3).
type Code = [u8; 8];

/// The PIN of a card made without one; its request is then off.
pub const PIN: &str = "1234";
/// PIN2.
pub const PIN2: &str = "5678";
/// The code that unblocks the PIN.
pub const UNBLOCK: &str = "12345678";
/// The code that unblocks PIN2.
pub const UNBLOCK2: &str = "87654321";

/// How often in a row a code can be wrong before it is blocked, and an unblocking code (§8.9, §8.13).
const TRIES: u8 = 3;
const UNBLOCK_TRIES: u8 = 10;

/// The length of what a kept card's file has of them ([`sim::CODES`]).
const KEPT: usize = 30;

const ADN: u16 = sim::CONTACTS.1;
const IMSI: u16 = 0x6F07;
const LOCI: u16 = 0x6F7E;

// §9.4
const DONE: u16 = 0x9000;
const NO_FILE: u16 = 0x9400;
const NOT_FULFILLED: u16 = 0x9804;
const AGAINST_CODE_STATUS: u16 = 0x9808;
const AGAINST_INVALIDATION: u16 = 0x9810;
const BLOCKED: u16 = 0x9840;
const WRONG_LENGTH: u16 = 0x6700;
const WRONG_PARAMETER: u16 = 0x6B00;

/// `digits` as the card has a code; `None` for more than eight.
pub(super) fn code(digits: &[u8]) -> Option<Code> {
    let mut c = [0xFF; 8];
    c.get_mut(..digits.len())?.copy_from_slice(digits);
    Some(c)
}

/// [`code`] of one of this file's.
fn made_up(digits: &str) -> Code {
    code(digits.as_bytes()).unwrap_or([0xFF; 8])
}

/// Who may do something with a file (§7.3), as its access condition is coded (§9.3).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Level {
    Always = 0,
    Pin = 1,
    Pin2 = 2,
    /// The operator: nothing that a phone does fulfils it.
    Operator = 4,
    Never = 15,
}

/// What each thing that is done with a file takes.
struct Access {
    read: Level,
    update: Level,
    invalidate: Level,
    rehabilitate: Level,
}

/// The access conditions of the EF `fid`, each from its own clause of §10.
const fn access(fid: u16) -> Access {
    use Level::{Always, Never, Operator, Pin, Pin2};
    let (read, update) = match fid {
        0x2FE2 => (Always, Never),
        0x6F05 => (Always, Pin),
        // the provider's name, the administrative data, the phase, the emergency numbers
        0x6F46 | 0x6FAD | 0x6FAE | 0x6FB7 => (Always, Operator),
        // the IMSI, the search period, the services, the download topics, the access class
        IMSI | 0x6F31 | 0x6F38 | 0x6F48 | 0x6F78 => (Pin, Operator),
        0x6F3B => (Pin, Pin2),
        _ => (Pin, Pin),
    };
    let (invalidate, rehabilitate) = match fid {
        ADN => (Pin2, Pin2),
        IMSI | LOCI => (Operator, Pin),
        _ => (Operator, Operator),
    };
    Access {
        read,
        update,
        invalidate,
        rehabilitate,
    }
}

/// The state of the two codes beside the PIN itself and its request (`MiniSim`'s `pin1`, `chv1_enabled`), and of the
/// files. An array has the PIN's first, then PIN2's.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Codes {
    /// The PIN the card was asked for with; eight `FF` where it was asked for without one.
    asked: Code,
    pin2: Code,
    /// The tries left.
    tries: [u8; 2],
    /// The unblocking codes' tries left.
    unblock: [u8; 2],
    /// Given since power-on.
    given: [bool; 2],
    /// The files invalidated, a bit each by its place in the table.
    invalid: u32,
    /// The phone book its board asks for ([`super::Make::names`]): the plain card's in this holder.
    names: u16,
}

impl Codes {
    /// As made, for a card asked for with the PIN `asked` (eight `FF` for none) on a board that asks for `names` names.
    pub(super) fn new(asked: Code, names: u16) -> Codes {
        Codes {
            asked,
            pin2: made_up(PIN2),
            tries: [TRIES; 2],
            unblock: [UNBLOCK_TRIES; 2],
            given: [false; 2],
            invalid: 0,
            names,
        }
    }

    /// What [`Codes::new`] was given.
    pub(super) fn made_as(&self) -> (Code, u16) {
        (self.asked, self.names)
    }

    /// The PIN counts as given since power-on.
    pub(super) fn let_in(&mut self) {
        self.given[0] = true;
    }

    /// The status bytes of the PIN, its unblocking code, PIN2 and its unblocking code (§9.2.1: each there, with its tries
    /// left).
    pub(super) fn status(&self) -> [u8; 4] {
        [self.tries[0], self.unblock[0], self.tries[1], self.unblock[1]].map(|n| 0x80 | n)
    }

    /// The section's fields. Tries that no card has are refused.
    pub(super) fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("m->asked");
        v.bytes(&mut self.asked);
        v.field("m->pin2");
        v.bytes(&mut self.pin2);
        let mut left = [self.tries[0], self.unblock[0], self.tries[1], self.unblock[1]];
        v.field("m->tries");
        v.bytes(&mut left);
        if v.loading() && v.ok() && !tries_read(left) {
            let why = alloc::format!("section {}: the codes' tries read {left:?}", v.section());
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        (self.tries, self.unblock) = ([left[0], left[2]], [left[1], left[3]]);
        for given in &mut self.given {
            v.field("m->given");
            v.bool(given);
        }
        v.field("m->invalid");
        v.u32(&mut self.invalid);
        v.field("m->names");
        v.skip(Skip::Wiring);
    }
}

/// Whether `left` (as in [`Codes::status`]) are tries a card can have left.
fn tries_read(left: [u8; 4]) -> bool {
    left.iter()
        .zip([TRIES, UNBLOCK_TRIES, TRIES, UNBLOCK_TRIES])
        .all(|(n, most)| *n <= most)
}

impl MiniSim {
    /// Whether what `level` asks for is fulfilled (§7.3): the PIN's also while its request is off.
    fn granted(&self, codes: &Codes, level: Level) -> bool {
        match level {
            Level::Always => true,
            Level::Pin => !self.chv1_enabled || codes.given[0],
            Level::Pin2 => codes.given[1],
            Level::Operator | Level::Never => false,
        }
    }

    /// The access conditions and the status of the EF `i` in its SELECT response (bytes 9, 11 and 12: §9.2.1, §9.3).
    pub(super) fn access_bytes(&self, i: i32) -> Option<[u8; 3]> {
        let codes = self.codes.as_ref()?;
        let fid = self.f[i as usize].fid;
        let a = access(fid);
        let valid = u8::from(codes.invalid & (1 << i) == 0);
        let readable = if fid == ADN { 0x04 } else { 0x00 };
        Some([
            ((a.read as u8) << 4) | a.update as u8,
            ((a.rehabilitate as u8) << 4) | a.invalidate as u8,
            readable | valid,
        ])
    }

    /// Why the selected EF is not read, or not updated (`update`): its access condition, or that it is invalidated.
    pub(super) fn refused(&self, update: bool) -> Option<u16> {
        let codes = self.codes.as_ref()?;
        let fid = self.f[self.cur_ef as usize].fid;
        let a = access(fid);
        if !self.granted(codes, if update { a.update } else { a.read }) {
            Some(NOT_FULFILLED)
        } else if codes.invalid & (1 << self.cur_ef) != 0 && fid != ADN {
            Some(AGAINST_INVALIDATION)
        } else {
            None
        }
    }

    /// One of the commands with a code, INVALIDATE or REHABILITATE: its status word. `None` for any other command, and on
    /// a card without them.
    pub(super) fn code_command(&mut self, ins: u8, p2: u8, p3: u8, d: &[u8]) -> Option<u16> {
        let mut codes = self.codes.take()?;
        let sw = match ins {
            0x20 | 0x24 | 0x26 | 0x28 | 0x2C => Some(self.with_code(&mut codes, ins, p2, p3, d)),
            0x04 | 0x44 => Some(self.valid(&mut codes, ins == 0x44)),
            _ => None,
        };
        self.codes = Some(codes);
        sw
    }

    /// VERIFY, CHANGE, DISABLE, ENABLE or UNBLOCK CHV (§8.9 to §8.13).
    fn with_code(&mut self, codes: &mut Codes, ins: u8, p2: u8, p3: u8, d: &[u8]) -> u16 {
        let unblock = ins == 0x2C;
        // the PIN is 01, but 00 in UNBLOCK CHV (§9.2.13); its request alone is switched
        let k = match p2 {
            0 if unblock => 0,
            1 if !unblock => 0,
            2 if !matches!(ins, 0x26 | 0x28) => 1,
            _ => return WRONG_PARAMETER,
        };
        let two = matches!(ins, 0x24 | 0x2C);
        if p3 != if two { 16 } else { 8 } {
            return WRONG_LENGTH;
        }
        let (Some(told), new) = (d.first_chunk::<8>(), d[8..].first_chunk::<8>()) else {
            return WRONG_LENGTH;
        };
        let left = if unblock {
            &mut codes.unblock[k]
        } else {
            &mut codes.tries[k]
        };
        if *left == 0 {
            return BLOCKED;
        }
        // ENABLE CHV takes the PIN while its request is off, every other command while it is on
        if k == 0 && !unblock && self.chv1_enabled == (ins == 0x28) {
            return AGAINST_CODE_STATUS;
        }
        let value = if k == 0 { &mut self.pin1 } else { &mut codes.pin2 };
        let right = match (unblock, k) {
            (false, _) => *value,
            (true, 0) => made_up(UNBLOCK),
            (true, _) => made_up(UNBLOCK2),
        };
        if *told != right {
            *left -= 1;
            if *left > 0 {
                return NOT_FULFILLED;
            }
            // what the code had opened is closed at once (§7.3)
            codes.given[k] &= unblock;
            return BLOCKED;
        }
        if let (true, Some(new)) = (two, new) {
            *value = *new;
        }
        codes.tries[k] = TRIES;
        if unblock {
            codes.unblock[k] = UNBLOCK_TRIES;
        }
        if k == 0 {
            self.chv1_enabled = ins != 0x26;
        }
        codes.given[k] = true;
        DONE
    }

    /// INVALIDATE or REHABILITATE (§8.14, §8.15) of the selected EF.
    fn valid(&mut self, codes: &mut Codes, rehabilitate: bool) -> u16 {
        if self.cur_ef < 0 {
            return NO_FILE;
        }
        let a = access(self.f[self.cur_ef as usize].fid);
        let bit = 1 << self.cur_ef;
        if !self.granted(codes, if rehabilitate { a.rehabilitate } else { a.invalidate }) {
            return NOT_FULFILLED;
        }
        if (codes.invalid & bit != 0) != rehabilitate {
            return AGAINST_INVALIDATION;
        }
        codes.invalid ^= bit;
        DONE
    }

    /// The bits of the phone book, and of the IMSI and the location, among the files invalidated.
    fn fixed_dialling_bits(&self) -> (u32, u32) {
        let bit = |fid| {
            let i = self.find(fid, 0xFFFF);
            if i < 0 { 0 } else { 1 << i }
        };
        (bit(ADN), bit(IMSI) | bit(LOCI))
    }

    /// Power-on: no code was given yet; the IMSI and the location are invalidated while fixed dialling is on.
    pub(super) fn codes_at_power_on(&mut self) {
        let (book, network) = self.fixed_dialling_bits();
        let Some(codes) = &mut self.codes else { return };
        codes.given = [false; 2];
        codes.invalid &= !network;
        if codes.invalid & book != 0 {
            codes.invalid |= network;
        }
    }

    /// What a kept card's file has of the codes: the PIN the card was asked for with, whether the request is on, the PIN,
    /// PIN2, the tries as [`Codes::status`] orders them, and whether fixed dialling is on.
    pub(super) fn codes_kept(&self) -> Option<Vec<u8>> {
        let codes = self.codes.as_ref()?;
        let on = codes.invalid & self.fixed_dialling_bits().0 != 0;
        let mut out = Vec::with_capacity(KEPT);
        out.extend_from_slice(&codes.asked);
        out.push(self.chv1_enabled.into());
        out.extend_from_slice(&self.pin1);
        out.extend_from_slice(&codes.pin2);
        out.extend(codes.status().map(|n| n & 0x7F));
        out.push(on.into());
        Some(out)
    }

    /// Lays [`MiniSim::codes_kept`]'s back. A card asked for with another PIN than then, or without one where it had one,
    /// stays as it is asked for; so it does where `kept` is not such a state.
    pub(super) fn lay_codes(&mut self, kept: &[u8]) {
        let book = self.fixed_dialling_bits().0;
        let Some(codes) = &mut self.codes else { return };
        let Ok(kept) = <&[u8; KEPT]>::try_from(kept) else {
            return;
        };
        let part = |at: usize| core::array::from_fn::<u8, 8, _>(|i| kept[at + i]);
        let left = [kept[25], kept[26], kept[27], kept[28]];
        if part(0) != codes.asked || !tries_read(left) || kept[8] > 1 || kept[29] > 1 {
            return;
        }
        self.chv1_enabled = kept[8] == 1;
        self.pin1 = part(9);
        codes.pin2 = part(17);
        (codes.tries, codes.unblock) = ([left[0], left[2]], [left[1], left[3]]);
        codes.invalid = if kept[29] == 1 { book } else { 0 };
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_state::{Loader, Saver, Visit, VisitError};

    use super::super::Make;
    use super::*;
    use crate::card::{ApduBackend, CMD_MAX, DATA_MAX};

    const CARD: Make = Make { names: 10, codes: true };
    const BOOK: [u16; 2] = [0x7F10, ADN];
    const FIXED: [u16; 2] = [0x7F10, 0x6F3B];

    fn card(pin: Option<&[u8]>) -> MiniSim {
        let mut m = MiniSim::made(pin, CARD).unwrap();
        m.reset();
        m
    }

    /// One command and its status word, with what it answered.
    fn told(m: &mut MiniSim, ins: u8, p2: u8, p3: u8, data: &[u8]) -> (u16, Vec<u8>) {
        let (mut cmd, mut rsp) = ([0u8; CMD_MAX], [0u8; DATA_MAX]);
        let p1 = u8::from(matches!(ins, 0xB2 | 0xDC));
        cmd[..5].copy_from_slice(&[0xA0, ins, p1, p2, p3]);
        cmd[5..5 + data.len()].copy_from_slice(data);
        let (sw, n) = m.apdu(&cmd, 5 + data.len(), &mut rsp);
        (sw, rsp[..n].to_vec())
    }

    /// A command with codes: its status word.
    fn with(m: &mut MiniSim, ins: u8, p2: u8, codes: &[&str]) -> u16 {
        let data: Vec<u8> = codes.iter().flat_map(|c| made_up(c)).collect();
        told(m, ins, p2, data.len() as u8, &data).0
    }

    /// The files selected one after the other; the last one's SELECT response.
    fn select(m: &mut MiniSim, path: &[u16]) -> Vec<u8> {
        let mut n = 0;
        for fid in path {
            let (sw, _) = told(m, 0xA4, 0, 2, &fid.to_be_bytes());
            assert_eq!(sw >> 8, 0x9F, "{fid:04X}: {sw:04X}");
            n = sw as u8;
        }
        told(m, 0xC0, 0, n, &[]).1
    }

    /// The status bytes: CHV1 disabled, and the four codes' tries.
    fn status(m: &mut MiniSim) -> (bool, [u8; 4]) {
        let r = told(m, 0xF2, 0, 22, &[]).1;
        assert!(r[18..22].iter().all(|b| b & 0x80 != 0), "a code is not there");
        (r[13] & 0x80 != 0, [18, 19, 20, 21].map(|i| r[i] & 0x0F))
    }

    fn read(m: &mut MiniSim, path: &[u16]) -> u16 {
        select(m, path);
        match m.f[m.cur_ef as usize].structure {
            0 => told(m, 0xB0, 0, 1, &[]).0,
            _ => told(m, 0xB2, 4, 28, &[]).0,
        }
    }

    /// The card's section.
    fn save_section(m: &mut MiniSim) -> Vec<u8> {
        let mut v = Saver::new("sim.minisim");
        m.visit(&mut v);
        v.finish().unwrap()
    }

    /// `section` loaded to its last byte.
    fn load_section(m: &mut MiniSim, section: &[u8]) -> Result<(), VisitError> {
        let mut v = Loader::new("sim.minisim", section);
        m.visit(&mut v);
        assert!(
            v.error().is_some() || v.remaining() == 0,
            "{} bytes left",
            v.remaining()
        );
        v.into_error().map_or(Ok(()), Err)
    }

    /// The phone switched off and on: the kept card laid on a new one.
    fn again(m: &MiniSim, pin: Option<&[u8]>) -> MiniSim {
        let mut next = MiniSim::made(pin, CARD).unwrap();
        next.lay(&m.kept()).unwrap();
        next.reset();
        next
    }

    /// VERIFY CHV opens what the PIN protects; a wrong one is counted, the right one starts the count again.
    #[test]
    fn a_code_is_verified_and_its_tries_counted() {
        let mut m = card(Some(b"2580"));
        assert_eq!(status(&mut m), (false, [3, 10, 3, 10]));
        assert_eq!(read(&mut m, &BOOK), 0x9804, "before the PIN");
        assert_eq!(
            read(&mut m, &[0x3F00, 0x2FE2]),
            0x9000,
            "the card's number is always read"
        );
        assert_eq!(with(&mut m, 0x20, 1, &["2581"]), 0x9804);
        assert_eq!(status(&mut m).1, [2, 10, 3, 10]);
        assert_eq!(with(&mut m, 0x20, 1, &["2580"]), 0x9000);
        assert_eq!(status(&mut m).1, [3, 10, 3, 10]);
        assert_eq!(read(&mut m, &BOOK), 0x9000);
        // off and on: to be given again
        m.reset();
        assert_eq!(read(&mut m, &BOOK), 0x9804);
        // PIN2 has tries of its own
        assert_eq!(with(&mut m, 0x20, 2, &["2580"]), 0x9804);
        assert_eq!(status(&mut m).1, [3, 10, 2, 10]);
        assert_eq!(with(&mut m, 0x20, 2, &[PIN2]), 0x9000);
        assert_eq!(with(&mut m, 0x20, 3, &[PIN2]), 0x6B00);
        assert_eq!(told(&mut m, 0x20, 1, 4, b"2580").0, 0x6700);
    }

    /// Three wrong in a row block a code, also over a restart; the right one is then refused too, until UNBLOCK CHV.
    #[test]
    fn a_blocked_code_is_unblocked_with_a_new_one() {
        let mut m = card(Some(b"2580"));
        assert_eq!(with(&mut m, 0x20, 1, &["2580"]), 0x9000);
        for sw in [0x9804, 0x9804, 0x9840] {
            m = again(&m, Some(b"2580"));
            m.codes.as_mut().unwrap().given[0] = true;
            assert_eq!(with(&mut m, 0x20, 1, &["1111"]), sw);
        }
        assert_eq!(read(&mut m, &BOOK), 0x9804, "what it had opened is closed");
        assert_eq!(with(&mut m, 0x20, 1, &["2580"]), 0x9840);
        assert_eq!(with(&mut m, 0x24, 1, &["2580", "3690"]), 0x9840);
        assert_eq!(with(&mut m, 0x26, 1, &["2580"]), 0x9840);
        assert_eq!(status(&mut m).1, [0, 10, 3, 10]);
        assert_eq!(with(&mut m, 0x2C, 0, &["11111111", "3690"]), 0x9804);
        assert_eq!(status(&mut m).1, [0, 9, 3, 10]);
        // PIN2's is another, and the PIN is 0 here
        assert_eq!(with(&mut m, 0x2C, 0, &[UNBLOCK2, "3690"]), 0x9804);
        assert_eq!(with(&mut m, 0x2C, 1, &[UNBLOCK, "3690"]), 0x6B00);
        assert_eq!(with(&mut m, 0x2C, 0, &[UNBLOCK, "3690"]), 0x9000);
        assert_eq!(status(&mut m), (false, [3, 10, 3, 10]));
        assert_eq!(read(&mut m, &BOOK), 0x9000);
        assert_eq!(with(&mut m, 0x20, 1, &["3690"]), 0x9000);
        // ten wrong unblocking codes, and that way is closed as well
        for left in (0..10).rev() {
            let sw = with(&mut m, 0x2C, 2, &["11111111", "3690"]);
            assert_eq!(sw, if left > 0 { 0x9804 } else { 0x9840 });
            assert_eq!(status(&mut m).1, [3, 10, 3, left]);
        }
        assert_eq!(with(&mut m, 0x2C, 2, &[UNBLOCK2, "3690"]), 0x9840);
        assert_eq!(with(&mut m, 0x20, 2, &[PIN2]), 0x9000, "PIN2 itself is as it was");
    }

    /// CHANGE CHV takes the old code and a new one, for the PIN only while its request is on.
    #[test]
    fn a_code_is_changed() {
        let mut m = card(Some(b"2580"));
        assert_eq!(with(&mut m, 0x24, 1, &["1111", "3690"]), 0x9804);
        assert_eq!(status(&mut m).1, [2, 10, 3, 10]);
        assert_eq!(with(&mut m, 0x24, 1, &["2580", "3690"]), 0x9000);
        assert_eq!(status(&mut m).1, [3, 10, 3, 10]);
        assert_eq!(with(&mut m, 0x24, 2, &[PIN2, "1470"]), 0x9000);
        let mut m = again(&m, Some(b"2580"));
        assert_eq!(with(&mut m, 0x20, 1, &["2580"]), 0x9804);
        assert_eq!(with(&mut m, 0x20, 1, &["3690"]), 0x9000);
        assert_eq!(with(&mut m, 0x20, 2, &["1470"]), 0x9000);
        assert_eq!(with(&mut card(None), 0x24, 1, &[PIN, "3690"]), 0x9808);
    }

    /// DISABLE CHV and ENABLE CHV take the PIN, and what they did is there after a restart.
    #[test]
    fn the_request_for_the_pin_is_switched() {
        let mut m = card(None);
        assert_eq!(status(&mut m), (true, [3, 10, 3, 10]));
        assert_eq!(read(&mut m, &BOOK), 0x9000);
        assert_eq!(with(&mut m, 0x26, 1, &[PIN]), 0x9808, "it is off");
        assert_eq!(with(&mut m, 0x20, 1, &[PIN]), 0x9808);
        assert_eq!(with(&mut m, 0x28, 1, &["1111"]), 0x9804);
        assert_eq!(status(&mut m), (true, [2, 10, 3, 10]));
        assert_eq!(with(&mut m, 0x28, 1, &[PIN]), 0x9000);
        assert_eq!(with(&mut m, 0x28, 1, &[PIN]), 0x9808, "it is on");
        let mut m = again(&m, None);
        assert_eq!(status(&mut m), (false, [3, 10, 3, 10]));
        assert_eq!(read(&mut m, &BOOK), 0x9804);
        assert_eq!(with(&mut m, 0x26, 1, &["1111"]), 0x9804);
        assert_eq!(with(&mut m, 0x26, 1, &[PIN]), 0x9000);
        assert_eq!(read(&mut again(&m, None), &BOOK), 0x9000);
        // the request is the PIN's alone
        assert_eq!(with(&mut m, 0x28, 2, &[PIN2]), 0x6B00);
        // blocked while off: what it protects stays open
        for sw in [0x9804, 0x9804, 0x9840] {
            assert_eq!(with(&mut m, 0x28, 1, &["1111"]), sw);
        }
        assert_eq!(read(&mut m, &BOOK), 0x9000);
    }

    /// Another PIN asked for than the kept card had, or none: a card as asked for, its contents kept.
    #[test]
    fn a_card_asked_for_anew_has_the_pin_asked_for() {
        let mut m = card(Some(b"2580"));
        with(&mut m, 0x24, 1, &["2580", "3690"]);
        let mut other = again(&m, Some(b"9999"));
        assert_eq!(with(&mut other, 0x20, 1, &["9999"]), 0x9000);
        assert!(status(&mut again(&m, None)).0);
        // a card without codes leaves them out
        let mut plain = MiniSim::new(None).unwrap();
        plain.lay(&m.kept()).unwrap();
        assert_eq!(plain, MiniSim::new(None).unwrap());
        // and a state that no card has is not laid
        let kept = m.kept();
        let mut bad = kept.clone();
        let at = kept.len() - 5;
        bad[at] = 4;
        let mut next = MiniSim::made(Some(b"2580"), CARD).unwrap();
        next.lay(&bad).unwrap();
        assert_eq!(with(&mut next, 0x20, 1, &["2580"]), 0x9000);
    }

    /// INVALIDATE and REHABILITATE of the phone book, with PIN2, are fixed dialling on and off; while it is on, the IMSI
    /// and the location are to be rehabilitated in each session.
    #[test]
    fn fixed_dialling_is_switched_with_pin2() {
        let mut m = card(None);
        select(&mut m, &[0x7F20, 0x6F38]);
        assert_eq!(told(&mut m, 0xB0, 0, 1, &[]).1, [0xFF], "services 1 to 4");
        assert_eq!(select(&mut m, &BOOK)[8..12], [0x11, 0x00, 0x22, 0x05]);
        assert_eq!(told(&mut m, 0x04, 0, 0, &[]).0, 0x9804);
        assert_eq!(with(&mut m, 0x20, 2, &[PIN2]), 0x9000);
        assert_eq!(told(&mut m, 0x44, 0, 0, &[]).0, 0x9810, "it is valid");
        assert_eq!(told(&mut m, 0x04, 0, 0, &[]).0, 0x9000);
        assert_eq!(told(&mut m, 0x04, 0, 0, &[]).0, 0x9810);
        assert_eq!(select(&mut m, &BOOK)[11], 0x04);
        assert_eq!(read(&mut m, &BOOK), 0x9000, "readable all the same");
        let mut m = again(&m, None);
        assert_eq!(select(&mut m, &BOOK)[11], 0x04);
        for fid in [IMSI, LOCI] {
            assert_eq!(select(&mut m, &[0x7F20, fid])[11], 0x00);
            assert_eq!(told(&mut m, 0xB0, 0, 1, &[]).0, 0x9810);
            assert_eq!(told(&mut m, 0x44, 0, 0, &[]).0, 0x9000);
            assert_eq!(told(&mut m, 0xB0, 0, 1, &[]).0, 0x9000);
        }
        m.reset();
        assert_eq!(read(&mut m, &[0x7F20, IMSI]), 0x9810, "in each session");
        with(&mut m, 0x20, 2, &[PIN2]);
        select(&mut m, &BOOK);
        assert_eq!(told(&mut m, 0x44, 0, 0, &[]).0, 0x9000);
        m.reset();
        assert_eq!(read(&mut m, &[0x7F20, IMSI]), 0x9000);
        m.cur_ef = -1;
        assert_eq!(told(&mut m, 0x04, 0, 0, &[]).0, 0x9400);
    }

    /// The numbers that fixed dialling allows are written with PIN2, and kept with the card.
    #[test]
    fn the_fixed_numbers_take_pin2() {
        let mut m = card(None);
        assert_eq!(select(&mut m, &FIXED)[8..12], [0x12, 0x00, 0x44, 0x01]);
        assert_eq!(told(&mut m, 0xDC, 4, 28, &[0x41; 28]).0, 0x9804);
        with(&mut m, 0x20, 2, &[PIN2]);
        assert_eq!(told(&mut m, 0xDC, 4, 28, &[0x41; 28]).0, 0x9000);
        let mut m = again(&m, None);
        select(&mut m, &FIXED);
        assert_eq!(told(&mut m, 0xB2, 4, 28, &[]), (0x9000, [0x41; 28].to_vec()));
        // what no phone may write
        select(&mut m, &[0x7F20, IMSI]);
        assert_eq!(told(&mut m, 0xD6, 0, 1, &[0]).0, 0x9804);
    }

    /// The section of a phone made with the plain card loads onto the full one: what the phone read stands, what is on the
    /// card is there, and the phone goes on without giving its PIN again. A plain card takes no full one's section.
    #[test]
    fn a_plain_card_s_section_loads_onto_a_full_one() {
        for (pin, names) in [(None, 10), (Some(&b"2580"[..]), 10), (None, 100)] {
            let mut plain = MiniSim::made(pin, Make { names, codes: false }).unwrap();
            select(&mut plain, &[0x7F10, 0x6F3C]);
            assert_eq!(told(&mut plain, 0xDC, 4, 176, &[0x07; 176]).0, 0x9000);
            select(&mut plain, &BOOK);
            assert_eq!(told(&mut plain, 0xDC, 4, 28, &[0x41; 28]).0, 0x9000);
            let section = save_section(&mut plain);
            // the full card has another card's names on it, and fixed dialling on
            let mut full = MiniSim::made(pin, Make { names, codes: true }).unwrap();
            with(&mut full, 0x20, 2, &[PIN2]);
            select(&mut full, &BOOK);
            assert_eq!(told(&mut full, 0x04, 0, 0, &[]).0, 0x9000);
            assert_eq!(load_section(&mut full, &section), Ok(()));
            // the phone book is still selected, and the PIN given
            assert_eq!(told(&mut full, 0xB2, 4, 28, &[]), (0x9000, [0x41; 28].to_vec()));
            assert_eq!(read(&mut full, &[0x7F20, IMSI]), 0x9000);
            assert_eq!(status(&mut full), (pin.is_none(), [3, 10, 3, 10]));
            let mut laid = MiniSim::made(pin, Make { names, codes: true }).unwrap();
            laid.lay(&plain.kept()).unwrap();
            assert_eq!(full.kept(), laid.kept());
            // from the next power-on it is the full card
            full.reset();
            assert_eq!(read(&mut full, &BOOK), if pin.is_some() { 0x9804 } else { 0x9000 });
            let own = save_section(&mut full);
            assert_eq!(load_section(&mut laid, &own), Ok(()));
            assert_eq!(laid, full);
            assert!(load_section(&mut plain, &own).is_err());
            // cut short, it is refused and the card is as it was
            let before = full.clone();
            assert!(load_section(&mut full, &section[..section.len() - 1]).is_err());
            assert_eq!(full, before);
        }
    }

    /// A card without them is as it was: it takes any code but a wrong PIN, and has no fixed numbers.
    #[test]
    fn a_card_without_codes_is_as_before() {
        let mut m = MiniSim::new(Some(b"2580")).unwrap();
        for _ in 0..4 {
            assert_eq!(with(&mut m, 0x20, 1, &["1111"]), 0x9804);
        }
        assert_eq!(status(&mut m), (false, [3, 10, 3, 10]));
        assert_eq!(with(&mut m, 0x2C, 0, &["1", "2"]), 0x9000);
        assert_eq!(read(&mut m, &BOOK), 0x9000);
        assert_eq!(select(&mut m, &BOOK)[8..12], [0x14, 0x00, 0x44, 0x01]);
        assert_eq!(told(&mut m, 0xA4, 0, 2, &[0x6F, 0x3B]).0, 0x9404);
        assert_eq!(m.pool().len(), 3200);
    }
}
