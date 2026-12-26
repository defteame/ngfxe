// SPDX-License-Identifier: MPL-2.0

//! The OTA settings format for a Sync program (Ericsson and Nokia, *Over The Air Settings Specification* 7.0, 2001:
//! "OTA 7.0"; §11.1): a `SyncSettings` document in WBXML 1.1 with an unknown public identifier, pushed connectionless
//! and unsecured to port 49996, its media type by the number registered for it. For a phone that takes this format's
//! browser settings ([`super::browser`]) and has a Sync program: it saves them for the program beside those, and
//! synchronises over the internet settings it has.
//!
//! ```text
//! <SyncSettings>
//!   <Version>1.0</Version>
//!   <HostAddr>http://sync.operator/</HostAddr>
//!   <RemoteDB>
//!     <CTType>text/x-vcard</CTType><CTVer>2.1</CTVer><URI>contacts</URI><Name>Contacts</Name>
//!   </RemoteDB>
//!   <RemoteDB>
//!     <CTType>text/x-vcalendar</CTType><CTVer>1.0</CTVer><URI>calendar</URI><Name>Calendar</Name>
//!   </RemoteDB>
//!   <Name>…</Name>
//!   <Auth>
//!     <AuthLevel>1</AuthLevel><AuthScheme>1</AuthScheme><Username>…</Username><Cred>…</Cred>
//!   </Auth>
//! </SyncSettings>
//! ```

use alloc::vec::Vec;

use ngfxe_ipnet::sync;

use super::Settings;
use super::wbxml::{self, Writer};
use super::wsp::{self, Media, Value};

/// The Sync settings' port, three below the browser settings'.
pub const PORT: u16 = 49996;
/// The media type's registered number: `application/vnd.nokia.syncset+wbxml`.
pub const MEDIA: u16 = 0x020B;

/// Tag tokens, code page 0 (OTA 7.0 §11.1): the elements in the order of their names. The ones the document has none of:
/// `Addr` `0x05`, `AddrType` `0x06`, `Bearer` `0x0A`, `ConRef` `0x0B`, `ConType` `0x0C`, `Port` `0x12`, `RefID` `0x13`.
pub mod tag {
    /// `Auth`.
    pub const AUTH: u8 = 0x07;
    /// `AuthLevel`.
    pub const AUTH_LEVEL: u8 = 0x08;
    /// `AuthScheme`.
    pub const AUTH_SCHEME: u8 = 0x09;
    /// `Cred`.
    pub const CRED: u8 = 0x0D;
    /// `CTType`.
    pub const CT_TYPE: u8 = 0x0E;
    /// `CTVer`.
    pub const CT_VER: u8 = 0x0F;
    /// `HostAddr`.
    pub const HOST_ADDR: u8 = 0x10;
    /// `Name`.
    pub const NAME: u8 = 0x11;
    /// `RemoteDB`.
    pub const REMOTE_DB: u8 = 0x14;
    /// `SyncSettings`.
    pub const SYNC_SETTINGS: u8 = 0x15;
    /// `URI`.
    pub const URI: u8 = 0x16;
    /// `Username`.
    pub const USERNAME: u8 = 0x17;
    /// `Version`.
    pub const VERSION: u8 = 0x18;
}

/// `<…>text</…>`.
fn text(w: &mut Writer, tag: u8, s: &[u8]) {
    w.tag(tag, false, true).str_i(s).end();
}

/// The Sync settings' WBXML document for `s`: the operator's service, a store for each kind of entry with its media
/// type, the settings' name, the user and the password (basic authentication, its credential in base64).
#[must_use]
pub fn document(s: &Settings) -> Vec<u8> {
    let mut w = Writer::new(super::browser::WBXML_VERSION, wbxml::PUBLIC_UNKNOWN, wbxml::UTF8);
    w.tag(tag::SYNC_SETTINGS, false, true);
    text(&mut w, tag::VERSION, b"1.0");
    text(&mut w, tag::HOST_ADDR, sync::URL.as_bytes());
    for (kind, version, store, name) in [
        ("text/x-vcard", "2.1", sync::CONTACTS, "Contacts"),
        ("text/x-vcalendar", "1.0", sync::CALENDAR, "Calendar"),
    ] {
        w.tag(tag::REMOTE_DB, false, true);
        text(&mut w, tag::CT_TYPE, kind.as_bytes());
        text(&mut w, tag::CT_VER, version.as_bytes());
        text(&mut w, tag::URI, store.as_bytes());
        text(&mut w, tag::NAME, name.as_bytes());
        w.end();
    }
    text(&mut w, tag::NAME, &s.name);
    w.tag(tag::AUTH, false, true);
    text(&mut w, tag::AUTH_LEVEL, b"1");
    text(&mut w, tag::AUTH_SCHEME, b"1");
    text(&mut w, tag::USERNAME, sync::LOGIN.as_bytes());
    text(
        &mut w,
        tag::CRED,
        ngfxe_digest::base64(sync::PASSWORD.as_bytes()).as_bytes(),
    );
    w.end();
    w.end();
    w.finish()
}

/// The connectionless push of `s`'s Sync settings with transaction id `tid`: the media type's number with the charset
/// UTF-8, no other header.
#[must_use]
pub fn push(s: &Settings, tid: u8) -> Vec<u8> {
    let ct = wsp::content_type(
        Media::Number(MEDIA),
        &[(wsp::PARAM_CHARSET, Value::Short(wbxml::UTF8 as u8))],
    );
    wsp::push(tid, &ct, &[], &document(s))
}

#[cfg(test)]
mod tests {
    use super::super::{UD_MAX, wdp};
    use super::*;
    use crate::VnetCell;

    #[test]
    fn the_head_of_the_push_and_the_document() {
        let pdu = push(&Settings::of(&VnetCell::default()), 0x34);
        // transaction 0x34, Push, six octets of headers: the media type 0x020B with the charset; WBXML 1.1, an unknown
        // public identifier, UTF-8, no string table; SyncSettings, its Version
        let head = [
            0x34, 0x06, 0x06, 0x05, 0x02, 0x02, 0x0B, 0x81, 0xEA, 0x01, 0x01, 0x6A, 0x00, 0x55, 0x58, 0x03, b'1', b'.',
            b'0', 0x00, 0x01, 0x50, 0x03, b'h',
        ];
        assert_eq!(pdu[..head.len()], head);
        assert_eq!(pdu[pdu.len() - 3..], [0x01; 3], "Cred, Auth and SyncSettings end");
        let parts = wdp::parts(&pdu, PORT, super::super::browser::SRC_PORT, 0).unwrap();
        assert_eq!(parts.len(), 2, "two short messages");
        assert!(parts.iter().all(|p| p.len() <= UD_MAX));
        assert_eq!(parts[0][..7], [0x0B, 0x05, 0x04, 0xC3, 0x4C, 0xC0, 0x02]);
    }

    #[test]
    fn it_names_the_service_and_both_stores() {
        let d = document(&Settings::of(&VnetCell::default()));
        for s in [
            sync::URL,
            "contacts",
            "text/x-vcard",
            "calendar",
            "text/x-vcalendar",
            "phone",
            "cGhvbmU=",
        ] {
            let s = [&[wbxml::STR_I], s.as_bytes(), &[0]].concat();
            assert!(d.windows(s.len()).any(|w| w == s), "{s:?}");
        }
    }
}
