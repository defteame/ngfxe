// SPDX-License-Identifier: MPL-2.0

//! A datagram to a port of the phone over short messages (WAP-259-WDP-20010614-a, the GSM SMS adaptation). Each
//! message's user data starts with a header carrying 16-bit application port addressing (3GPP TS 23.040
//! s9.2.3.24.4); a datagram longer than one message is cut into parts whose headers also carry the concatenation
//! element (s9.2.3.24.1), with one reference for all.

use alloc::vec::Vec;

use ngfxe_gsm::sms::{UD_MAX, ie_concat8, ie_ports16};

/// A part's TP-UD: the header length octet, the header, the datagram octets.
pub type Part = Vec<u8>;

/// Datagram octets in a single message: the user data less the header (length octet and ports element).
pub const ONE: usize = UD_MAX - 1 - 6;
/// Datagram octets in each part of a cut datagram: less the concatenation element too.
pub const EACH: usize = UD_MAX - 1 - 6 - 5;
/// Parts a datagram may take (the concatenation element counts them in one octet; the network holds fewer).
pub const PARTS_MAX: usize = 255;

/// The TP-UD of each short message, in order, carrying `data` to port `dst` from port `src`; with more than one part,
/// every concatenation element carries `reference`. `None` past [`PARTS_MAX`] parts.
#[must_use]
pub fn parts(data: &[u8], dst: u16, src: u16, reference: u8) -> Option<Vec<Part>> {
    let ports = ie_ports16(dst, src);
    if data.len() <= ONE {
        let mut p = Vec::with_capacity(1 + ports.len() + data.len());
        p.push(ports.len() as u8);
        p.extend_from_slice(&ports);
        p.extend_from_slice(data);
        return Some(alloc::vec![p]);
    }
    let n = data.len().div_ceil(EACH);
    if n > PARTS_MAX {
        return None;
    }
    Some(
        data.chunks(EACH)
            .enumerate()
            .map(|(i, c)| {
                let concat = ie_concat8(reference, n as u8, (i + 1) as u8);
                let mut p = Vec::with_capacity(UD_MAX);
                p.push((ports.len() + concat.len()) as u8);
                p.extend_from_slice(&ports);
                p.extend_from_slice(&concat);
                p.extend_from_slice(c);
                p
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_message() {
        let p = parts(&[1, 2, 3], 2948, 9200, 7).unwrap();
        assert_eq!(p, [[6u8, 0x05, 0x04, 0x0B, 0x84, 0x23, 0xF0, 1, 2, 3]]);
        let p = parts(&[0; ONE], 2948, 9200, 7).unwrap();
        assert_eq!((p.len(), p[0].len()), (1, UD_MAX));
    }

    #[test]
    fn cut_into_parts() {
        let data: Vec<u8> = (0..=255u8).chain(0..=43).collect(); // 300 octets
        let p = parts(&data, 49999, 49154, 0x2A).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(
            &p[0][..12],
            &[11, 0x05, 0x04, 0xC3, 0x4F, 0xC0, 0x02, 0x00, 0x03, 0x2A, 0x03, 0x01]
        );
        assert_eq!(p[1][11], 2);
        assert_eq!(p[2][11], 3);
        assert_eq!((p[0].len(), p[1].len()), (UD_MAX, UD_MAX));
        let back: Vec<u8> = p.iter().flat_map(|x| x[12..].iter().copied()).collect();
        assert_eq!(back, data, "the parts carry the datagram in order");
        assert!(parts(&alloc::vec![0; EACH * PARTS_MAX + 1], 1, 2, 3).is_none());
    }
}
