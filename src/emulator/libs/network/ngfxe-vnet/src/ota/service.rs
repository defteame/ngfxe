// SPDX-License-Identifier: MPL-2.0

//! A service message: the operator's word of a page. Two documents, each in WBXML 1.2 with its own public identifier,
//! pushed connectionless to port 2948 for the browser (`X-Wap-Application-Id` 2, `x-wap-application:wml.ua`):
//!
//! - **Service Indication** (WAP-167-ServiceInd-20010731-a) carries the page's address and a text. The phone shows the
//!   text, and the page when its user asks for it. Sent with `signal-medium`, which is what a message that names no
//!   action has (§5.2.1).
//! - **Service Loading** (WAP-168-ServiceLoad-20010731-a) carries the address alone. The phone opens the page by
//!   itself. Sent with `execute-high`: the page comes up at once, where a phone asks its user first or waits for an idle
//!   moment for a message that names no action (`execute-low`, §5.2.1).
//!
//! Many phones have a setting for them (service messages on or off, opened by themselves or not).

use alloc::vec::Vec;

use ngfxe_gsm::sms;

use super::wbxml::{UTF8, Writer};
use super::{Message, prov, wsp};

/// TP-DCS of a service message's parts: 8-bit data of no class. The settings and the notifications have class 1
/// ([`super::DCS`]), so the service centre knows by it which part is whose.
pub const DCS: u8 = sms::DCS_8BIT;
/// `application/vnd.wap.sic`, a compiled Service Indication, as a short integer (OMNA's well-known number `0x2E`).
pub const MEDIA_SIC: u8 = 0x80 | 0x2E;
/// `application/vnd.wap.slc`, a compiled Service Loading, as a short integer (`0x30`).
pub const MEDIA_SLC: u8 = 0x80 | 0x30;
/// `X-Wap-Application-Id` (WAP-230 table 39: `0x2F`) with the browser's id (OMNA's push application ids:
/// `x-wap-application:wml.ua` is 2), both short integers.
const APP_ID_WML: [u8; 2] = [0x80 | 0x2F, 0x80 | 0x02];
/// WBXML 1.2, as both specifications' compiled examples.
const WBXML_VERSION: u8 = 0x02;

/// The Service Indication's tokens (WAP-167 §8.2).
mod si {
    /// `-//WAPFORUM//DTD SI 1.0//EN` (WAP-192 §7.2, Table 2).
    pub(super) const PUBLIC_ID: u32 = 0x05;
    /// The element `si`.
    pub(super) const SI: u8 = 0x05;
    /// The element `indication`.
    pub(super) const INDICATION: u8 = 0x06;
    /// `action=signal-medium`.
    pub(super) const SIGNAL_MEDIUM: u8 = 0x07;
    /// `href`: no prefix, then `http://`, `http://www.`, `https://`, `https://www.` in the next four.
    pub(super) const HREF: u8 = 0x0B;
}

/// The Service Loading's tokens (WAP-168 §8.2).
mod sl {
    /// `-//WAPFORUM//DTD SL 1.0//EN` (WAP-192 §7.2, Table 2).
    pub(super) const PUBLIC_ID: u32 = 0x06;
    /// The element `sl`.
    pub(super) const SL: u8 = 0x05;
    /// `action=execute-high`.
    pub(super) const EXECUTE_HIGH: u8 = 0x06;
    /// `href`: no prefix, then the same four as the Service Indication's.
    pub(super) const HREF: u8 = 0x08;
}

/// The prefixes that have an attribute token of their own, each with its token's place after `href`'s: the longer of
/// two that both match first.
const PREFIXES: [(&str, u8); 4] = [("http://www.", 2), ("http://", 1), ("https://www.", 4), ("https://", 3)];

/// The address `url` as the attribute whose bare token is `href`: the token of the longest prefix it has, and the rest.
fn address(w: &mut Writer, href: u8, url: &str) {
    let (after, rest) = PREFIXES
        .iter()
        .find_map(|&(p, after)| url.strip_prefix(p).map(|r| (after, r)))
        .unwrap_or((0, url));
    w.token(href + after).str_i(rest.as_bytes());
}

/// The compiled Service Indication of the page `url` with `text`.
#[must_use]
pub fn indication(url: &str, text: &str) -> Vec<u8> {
    let mut w = Writer::new(WBXML_VERSION, si::PUBLIC_ID, UTF8);
    w.tag(si::SI, false, true).tag(si::INDICATION, true, true);
    address(&mut w, si::HREF, url);
    w.token(si::SIGNAL_MEDIUM).end().str_i(text.as_bytes()).end().end();
    w.finish()
}

/// The compiled Service Loading of the page `url`.
#[must_use]
pub fn loading(url: &str) -> Vec<u8> {
    let mut w = Writer::new(WBXML_VERSION, sl::PUBLIC_ID, UTF8);
    w.tag(sl::SL, true, false);
    address(&mut w, sl::HREF, url);
    w.token(sl::EXECUTE_HIGH).end();
    w.finish()
}

/// The push of the page `url`, transaction `tid`: opened by the phone itself (`opens`), or shown with `text`.
#[must_use]
pub fn message(tid: u8, opens: bool, url: &str, text: &str) -> Message {
    let (media, document) = if opens {
        (MEDIA_SLC, loading(url))
    } else {
        (MEDIA_SIC, indication(url, text))
    };
    Message {
        pdu: wsp::push(tid, &[media], &APP_ID_WML, &document),
        dst: prov::PORT,
        src: prov::SRC_PORT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two documents, octet for octet: a header (WBXML 1.2, the public identifier, UTF-8, no string table), then
    /// the elements with the address behind its prefix's token.
    #[test]
    fn both_documents_octet_for_octet() {
        let mut want = alloc::vec![0x02, 0x05, 0x6A, 0x00, 0x45, 0xC6, 0x0C, 0x03];
        want.extend_from_slice(b"a.operator/n\0");
        want.extend_from_slice(&[0x07, 0x01, 0x03]);
        want.extend_from_slice("Привіт\0".as_bytes());
        want.extend_from_slice(&[0x01, 0x01]);
        assert_eq!(indication("http://a.operator/n", "Привіт"), want);

        let mut want = alloc::vec![0x02, 0x06, 0x6A, 0x00, 0x85, 0x09, 0x03];
        want.extend_from_slice(b"a.operator/n\0");
        want.extend_from_slice(&[0x06, 0x01]);
        assert_eq!(loading("http://a.operator/n"), want);
    }

    #[test]
    fn an_address_takes_the_token_of_its_longest_prefix() {
        for (url, token, rest) in [
            ("http://www.example.com/", 0x0D, "example.com/"),
            ("http://example.com/", 0x0C, "example.com/"),
            ("https://www.example.com/", 0x0F, "example.com/"),
            ("https://example.com/", 0x0E, "example.com/"),
            ("example.com", 0x0B, "example.com"),
        ] {
            let d = indication(url, "");
            assert_eq!((d[6], d[7]), (token, 0x03), "{url}");
            assert_eq!(&d[8..8 + rest.len()], rest.as_bytes(), "{url}");
        }
    }

    #[test]
    fn a_push_to_the_browser() {
        let m = message(7, false, "http://a/", "Hi");
        assert_eq!((m.dst, m.src), (2948, 9200));
        assert_eq!(&m.pdu[..6], &[7, 0x06, 3, 0xAE, 0xAF, 0x82]);
        assert_eq!(
            &message(8, true, "http://a/", "").pdu[..6],
            &[8, 0x06, 3, 0xB0, 0xAF, 0x82]
        );
    }
}
