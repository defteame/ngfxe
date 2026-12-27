// SPDX-License-Identifier: MPL-2.0

//! The location notification of 3GPP TS 24.080 s4.2.2.24: the network tells a phone that somebody asks where it is, and
//! may leave the answer to the person. The procedure is 24.030 s4.1, the types 29.002's.
//!
//! Only the request and its answer: no measurement and no place is coded here.

pub use ngfxe_emu_core::position::Notice;

use crate::ie::bcd_encode;
use crate::ss::{Ber, USSD_GSM7, UssdData, find, octet, tag};

/// The most characters of an asker's name (29.002 maxNameStringLength, in octets of packed septets: 63 hold 72).
pub const NAME_MAX: usize = 72;

/// Whether a phone of classmark 2 `value` takes location notifications: its LCS VA capability (24.008 s10.5.1.6, octet
/// 5 of the element, bit 6). A classmark cut short says it does not.
#[must_use]
pub fn takes_notifications(value: &[u8]) -> bool {
    value.get(2).is_some_and(|o| o & 0x20 != 0)
}

/// The parameter of a location notification (24.080 LocationNotificationArg): `notice`, the present place, and who
/// asks, a `number` in digits with or without its plus, or a `name`; an empty one is left out.
#[must_use]
pub fn notification(notice: Notice, number: &[u8], name: &str) -> Ber {
    let mut b = Ber::default(); // written from its end
    if !name.is_empty() {
        let since = b.len();
        let d = UssdData::gsm7(name, NAME_MAX);
        b.tlv(0x82, &d.octets[..usize::from(d.len)]); // nameString
        b.tlv(0x80, &[USSD_GSM7]); // dataCodingScheme: the default alphabet, the only one 29.002 has here
        b.wrap(0xA3, since); // lcsClientName
    }
    if !number.is_empty() {
        let mut digits = [0u8; 11];
        let (plan, digits_of) = match number.strip_prefix(b"+") {
            Some(n) => (0x91, n),
            None => (0x81, number),
        };
        digits[0] = plan;
        let n = 1 + bcd_encode(&digits_of[..digits_of.len().min(20)], &mut digits[1..]) as usize;
        let since = b.len();
        b.tlv(0x80, &digits[..n]); // externalAddress
        b.wrap(0xA2, since); // lcsClientExternalID
    }
    let since = b.len();
    b.tlv(0x80, &[0]); // locationEstimateType: currentLocation
    b.wrap(0xA1, since); // locationType
    b.tlv(0x80, &[notice as u8]);
    b.wrap(tag::SEQUENCE, 0);
    b
}

/// The person's answer in a result's parameter (24.080 LocationNotificationRes): whether the place may be given. `None`
/// without one, as after [`Notice::Tell`]; a value not known refuses (24.080's exception handling).
#[must_use]
pub fn answer(arg: &[u8]) -> Option<bool> {
    octet(find(arg, tag::SEQUENCE)?, 0x80).map(|v| v == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The octets of 24.080's types for an asker with a name, one with a number, and one with neither.
    #[test]
    fn a_request_names_who_asks() {
        let of = |n, number: &[u8], name| notification(n, number, name).done().unwrap().to_vec();
        assert_eq!(
            of(Notice::AskElseNo, b"", "Taxi"),
            [
                0x30, 0x13, 0x80, 1, 2, 0xA1, 3, 0x80, 1, 0, 0xA3, 9, 0x80, 1, 0x0F, 0x82, 4, 0xD4, 0x30, 0x3E, 0x0D
            ]
        );
        assert_eq!(
            of(Notice::Tell, b"+15551234", ""),
            [
                0x30, 0x11, 0x80, 1, 0, 0xA1, 3, 0x80, 1, 0, 0xA2, 7, 0x80, 5, 0x91, 0x51, 0x55, 0x21, 0x43
            ]
        );
        assert_eq!(
            of(Notice::AskElseYes, b"", ""),
            [0x30, 8, 0x80, 1, 1, 0xA1, 3, 0x80, 1, 0]
        );
        let long = of(Notice::Tell, b"", &"a".repeat(80));
        assert_eq!(long[15..17], [0x82, 63], "the most a name may have");
    }

    /// The answer: yes, no, none, and one of a later version, which refuses.
    #[test]
    fn the_answer_is_read() {
        assert_eq!(answer(&[0x30, 3, 0x80, 1, 1]), Some(true));
        assert_eq!(answer(&[0x30, 3, 0x80, 1, 0]), Some(false));
        assert_eq!(answer(&[0x30, 3, 0x80, 1, 7]), Some(false));
        assert_eq!((answer(&[0x30, 0]), answer(&[])), (None, None));
    }

    /// The capability is bit 6 of the classmark's last octet.
    #[test]
    fn the_classmark_tells() {
        assert!(takes_notifications(&[0x33, 0x19, 0xA1]));
        assert!(!takes_notifications(&[0x33, 0x19, 0x81]));
        assert!(!takes_notifications(&[0x33]));
    }
}
