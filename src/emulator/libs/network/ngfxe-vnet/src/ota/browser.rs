// SPDX-License-Identifier: MPL-2.0

//! The OTA settings format for a browser (Ericsson and Nokia, *Over The Air Settings Specification* 7.0, 2001: "OTA
//! 7.0"): a `CHARACTERISTIC-LIST` in WBXML 1.1 with an unknown public identifier (§8), pushed connectionless and
//! unsecured as `application/x-wap-prov.browser-settings` (§5.1.1) to port 49999 (§5).
//!
//! The document the operator sends for GPRS (OTA 7.0 §7.3.1 Table 1: `PROXY`, `PORT`, `GPRS_ACCESSPOINTNAME`, the PPP
//! and proxy logins; `PROXY_TYPE` is for USSD only, §7.3.7):
//!
//! ```text
//! <CHARACTERISTIC-LIST>
//!   <CHARACTERISTIC TYPE="ADDRESS">
//!     <PARM NAME="BEARER" VALUE="GPRS"/>
//!     <PARM NAME="PROXY" VALUE="10.64.0.1"/>
//!     <PARM NAME="PORT" VALUE="9201"/>
//!     <PARM NAME="GPRS_ACCESSPOINTNAME" VALUE="internet"/>
//!   </CHARACTERISTIC>
//!   <CHARACTERISTIC TYPE="URL" VALUE="http://10.64.0.1/"/>
//!   <CHARACTERISTIC TYPE="NAME"><PARM NAME="NAME" VALUE="…"/></CHARACTERISTIC>
//!   <CHARACTERISTIC TYPE="BOOKMARK">
//!     <PARM NAME="NAME" VALUE="…"/><PARM NAME="URL" VALUE="http://10.64.0.1/"/>
//!   </CHARACTERISTIC>
//! </CHARACTERISTIC-LIST>
//! ```
//!
//! A home page takes both the `URL` characteristic and a first `BOOKMARK` with the same URL (§7.6).

use alloc::vec::Vec;

use super::Settings;
use super::wbxml::{self, Writer};
use super::wsp::{self, Media, Value};

/// The browser settings port, on which handsets that take settings over the air always listen (OTA 7.0 §5).
pub const PORT: u16 = 49999;
/// The originator port of the specification's examples (OTA 7.0 §14's SMS headers).
pub const SRC_PORT: u16 = 0xC002;
/// The media type (OTA 7.0 §5.1.1), sent as text: the OMNA registry gives it no well-known code.
pub const MEDIA: &[u8] = b"application/x-wap-prov.browser-settings";
/// The media type of a bookmark by itself (OTA 7.0 §5.1.1).
pub const MEDIA_BOOKMARKS: &[u8] = b"application/x-wap-prov.browser-bookmarks";
/// WBXML 1.1 (OTA 7.0 §14's examples).
pub const WBXML_VERSION: u8 = 0x01;

/// Tag tokens, code page 0 (OTA 7.0 §8.1, Table 3).
pub mod tag {
    /// `CHARACTERISTIC-LIST`.
    pub const CHARACTERISTIC_LIST: u8 = 0x05;
    /// `CHARACTERISTIC`.
    pub const CHARACTERISTIC: u8 = 0x06;
    /// `PARM`.
    pub const PARM: u8 = 0x07;
}

/// Attribute start tokens, code page 0 (OTA 7.0 §8.2, Table 4), each an attribute and a prefix of its value; the
/// format has no attribute value tokens. The constants are the tokens the documents write; the rest of the table:
///
/// | token | the attribute start |
/// |---|---|
/// | `0x10` | `NAME`, no prefix |
/// | `0x16` | `NAME=PROXY_TYPE` |
/// | `0x18` | `NAME=PROXY_AUTHNAME` |
/// | `0x19` | `NAME=PROXY_AUTHSECRET` |
/// | `0x1A` | `NAME=SMS_SMSC_ADDRESS` |
/// | `0x1B` | `NAME=USSD_SERVICE_CODE` |
/// | `0x1D` | `NAME=PPP_LOGINTYPE` |
/// | `0x1E` | `NAME=PROXY_LOGINTYPE` |
/// | `0x21` | `NAME=CSD_DIALSTRING` |
/// | `0x23` | `NAME=PPP_AUTHNAME` |
/// | `0x24` | `NAME=PPP_AUTHSECRET` |
/// | `0x28` | `NAME=CSD_CALLTYPE` |
/// | `0x29` | `NAME=CSD_CALLSPEED` |
/// | `0x45` | `VALUE=GSM/CSD` |
/// | `0x46` | `VALUE=GSM/SMS` |
/// | `0x47` | `VALUE=GSM/USSD` |
/// | `0x48` | `VALUE=IS-136/CSD` |
/// | `0x64` | `VALUE=AUTOMATIC` |
/// | `0x65` | `VALUE=MANUAL` |
/// | `0x6A` | `VALUE=AUTO` |
/// | `0x6B` | `VALUE=9600` |
/// | `0x6C` | `VALUE=14400` |
/// | `0x71` | `VALUE=CHAP` |
/// | `0x72` | `VALUE=ANALOGUE` |
/// | `0x73` | `VALUE=ISDN` |
/// | `0x76` | `VALUE=MSISDN_NO` |
/// | `0x77` | `VALUE=IPV4` |
/// | `0x78` | `VALUE=MS_CHAP` |
/// | `0x7D` | `TYPE=ID` |
/// | `0x7E` | `NAME=ISP_NAME` |
pub mod attr {
    /// `TYPE=ADDRESS`.
    pub const TYPE_ADDRESS: u8 = 0x06;
    /// `TYPE=URL`.
    pub const TYPE_URL: u8 = 0x07;
    /// `TYPE=NAME`.
    pub const TYPE_NAME: u8 = 0x08;
    /// `VALUE`, no prefix.
    pub const VALUE: u8 = 0x11;
    /// `NAME=BEARER`.
    pub const NAME_BEARER: u8 = 0x12;
    /// `NAME=PROXY`.
    pub const NAME_PROXY: u8 = 0x13;
    /// `NAME=PORT`.
    pub const NAME_PORT: u8 = 0x14;
    /// `NAME=NAME`.
    pub const NAME_NAME: u8 = 0x15;
    /// `NAME=URL`.
    pub const NAME_URL: u8 = 0x17;
    /// `NAME=GPRS_ACCESSPOINTNAME`.
    pub const NAME_GPRS_ACCESSPOINTNAME: u8 = 0x1C;
    /// `NAME=PPP_AUTHTYPE`.
    pub const NAME_PPP_AUTHTYPE: u8 = 0x22;
    /// `VALUE=GPRS`.
    pub const VALUE_GPRS: u8 = 0x49;
    /// `VALUE=9200`: connectionless WSP (§7.3.11: the default).
    pub const VALUE_9200: u8 = 0x60;
    /// `VALUE=9201`: connection-oriented WSP.
    pub const VALUE_9201: u8 = 0x61;
    /// `VALUE=9202`: connectionless over WTLS.
    pub const VALUE_9202: u8 = 0x62;
    /// `VALUE=9203`: connection-oriented over WTLS.
    pub const VALUE_9203: u8 = 0x63;
    /// `VALUE=PAP`.
    pub const VALUE_PAP: u8 = 0x70;
    /// `TYPE=MMSURL`.
    pub const TYPE_MMSURL: u8 = 0x7C;
    /// `TYPE=BOOKMARK`.
    pub const TYPE_BOOKMARK: u8 = 0x7F;
}

/// The `PORT` value token for the four ports the format names (§7.3.11); `None` for any other.
#[must_use]
pub const fn port_token(port: u16) -> Option<u8> {
    match port {
        9200 => Some(attr::VALUE_9200),
        9201 => Some(attr::VALUE_9201),
        9202 => Some(attr::VALUE_9202),
        9203 => Some(attr::VALUE_9203),
        _ => None,
    }
}

/// `<PARM NAME=… VALUE="text"/>`.
fn parm_str(w: &mut Writer, name: u8, v: &[u8]) {
    w.tag(tag::PARM, true, false)
        .token(name)
        .token(attr::VALUE)
        .str_i(v)
        .end();
}

/// `<PARM NAME=… VALUE=…/>` with a value token.
fn parm_tok(w: &mut Writer, name: u8, v: u8) {
    w.tag(tag::PARM, true, false).token(name).token(v).end();
}

/// `<CHARACTERISTIC TYPE=ADDRESS>`: bearer GPRS, the gateway, its port unless the default, the access point, PAP if
/// `pap`.
fn address(w: &mut Writer, s: &Settings) {
    w.tag(tag::CHARACTERISTIC, true, true).token(attr::TYPE_ADDRESS).end();
    parm_tok(w, attr::NAME_BEARER, attr::VALUE_GPRS);
    parm_str(w, attr::NAME_PROXY, &s.proxy_text());
    if let Some(t) = s.port.and_then(port_token) {
        parm_tok(w, attr::NAME_PORT, t);
    }
    parm_str(w, attr::NAME_GPRS_ACCESSPOINTNAME, &s.apn);
    if s.pap {
        parm_tok(w, attr::NAME_PPP_AUTHTYPE, attr::VALUE_PAP);
    }
    w.end();
}

/// `<CHARACTERISTIC TYPE=BOOKMARK>`: a page under its name.
fn bookmark(w: &mut Writer, name: &[u8], url: &[u8]) {
    w.tag(tag::CHARACTERISTIC, true, true).token(attr::TYPE_BOOKMARK).end();
    parm_str(w, attr::NAME_NAME, name);
    parm_str(w, attr::NAME_URL, url);
    w.end();
}

/// `<CHARACTERISTIC TYPE=NAME>`: the settings' name.
fn name(w: &mut Writer, s: &Settings) {
    w.tag(tag::CHARACTERISTIC, true, true).token(attr::TYPE_NAME).end();
    parm_str(w, attr::NAME_NAME, &s.name);
    w.end();
}

/// The browser settings WBXML document for `s` (OTA 7.0 §7, §8), in §14.2's example order: the address, the home
/// page, the name, the home page's bookmark.
#[must_use]
pub fn document(s: &Settings) -> Vec<u8> {
    let mut w = Writer::new(WBXML_VERSION, wbxml::PUBLIC_UNKNOWN, wbxml::UTF8);
    w.tag(tag::CHARACTERISTIC_LIST, false, true);
    address(&mut w, s);
    w.tag(tag::CHARACTERISTIC, true, false)
        .token(attr::TYPE_URL)
        .token(attr::VALUE)
        .str_i(&s.home)
        .end();
    name(&mut w, s);
    bookmark(&mut w, &s.home_name, &s.home);
    w.end();
    w.finish()
}

/// The MMS settings WBXML document for `s` (OTA 7.0 §7.1, §7.4): the address, `TYPE=MMSURL` with the operator's MMSC
/// ([`ngfxe_ipnet::mms::URL`]) in place of the home page, and the name. The 6610i and 7250i announce it as
/// *Multimedia settings received* and save it as their active multimedia settings: the name, the MMSC as *Homepage*,
/// session mode *Permanent*, GPRS, the access point, the IP address \[C:run\].
#[must_use]
pub fn document_mms(s: &Settings) -> Vec<u8> {
    let mut w = Writer::new(WBXML_VERSION, wbxml::PUBLIC_UNKNOWN, wbxml::UTF8);
    w.tag(tag::CHARACTERISTIC_LIST, false, true);
    address(&mut w, s);
    w.tag(tag::CHARACTERISTIC, true, false)
        .token(attr::TYPE_MMSURL)
        .token(attr::VALUE)
        .str_i(ngfxe_ipnet::mms::URL.as_bytes())
        .end();
    name(&mut w, s);
    w.end();
    w.finish()
}

/// The connectionless push of the `media` document `doc` with transaction id `tid`, as [`push`]'s.
fn push_doc(tid: u8, media: &'static [u8], doc: &[u8]) -> Vec<u8> {
    let ct = wsp::content_type(
        Media::Text(media),
        &[(wsp::PARAM_CHARSET, Value::Short(wbxml::UTF8 as u8))],
    );
    wsp::push(tid, &ct, &[], doc)
}

/// The connectionless push of `s`'s MMS settings ([`document_mms`]) with transaction id `tid`, as [`push`]'s.
#[must_use]
pub fn push_mms(s: &Settings, tid: u8) -> Vec<u8> {
    push_doc(tid, MEDIA, &document_mms(s))
}

/// The connectionless push of `s` with transaction id `tid` (OTA 7.0 §5, §14: the content type as text with the
/// charset UTF-8, no other header).
#[must_use]
pub fn push(s: &Settings, tid: u8) -> Vec<u8> {
    push_doc(tid, MEDIA, &document(s))
}

/// The connectionless push of a bookmark by itself (OTA 7.0 §7.6), its page `url` under `name`, with transaction id
/// `tid`.
#[must_use]
pub fn push_bookmark(tid: u8, url: &str, name: &str) -> Vec<u8> {
    let mut w = Writer::new(WBXML_VERSION, wbxml::PUBLIC_UNKNOWN, wbxml::UTF8);
    w.tag(tag::CHARACTERISTIC_LIST, false, true);
    bookmark(&mut w, name.as_bytes(), url.as_bytes());
    w.end();
    push_doc(tid, MEDIA_BOOKMARKS, &w.finish())
}

#[cfg(test)]
mod tests {
    use super::super::wdp;
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let digits: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
        ngfxe_digest::unhex_vec(&digits).unwrap()
    }

    /// OTA 7.0 §14.2's example settings (no port: the default).
    fn example() -> Settings {
        Settings {
            name: Vec::from(&b"ABC"[..]),
            apn: Vec::from(&b"sonofon.com"[..]),
            proxy: [123, 45, 6, 7],
            port: None,
            pap: true,
            home: Vec::from(&b"http://wap.dk"[..]),
            home_name: Vec::from(&b"Wap"[..]),
            poc: false,
            mail: false,
            stream: false,
            sync: false,
            mms: false,
            by_name: false,
            through_proxy: false,
            appaddr: false,
        }
    }

    /// The user data of OTA 7.0 §14.2.2's two short messages, octet for octet as the specification's table gives them
    /// (header, push, document; the example's reference `04`).
    #[test]
    fn the_specifications_gprs_example() {
        let sms1 = hex("0B0504C34FC0020003040201 01062C1F2A \
             6170706C69636174696F6E2F782D7761702D70726F762E62726F777365722D73657474696E6773 0081EA \
             01016A00 45 C60601 87124901 87131103 3132332E34352E362E37 0001 871C1103 736F6E6F666F6E2E636F6D 0001 \
             87227001 01 86071103 687474703A2F2F7761702E646B 0001 C60801 87151103 414243 0001");
        let sms2 = hex(
            "0B0504C34FC0020003040202 01 C67F01 87151103 576170 0001 87171103 687474703A2F2F7761702E646B 0001 01 01",
        );
        assert_eq!((sms1.len(), sms2.len()), (140, 46));
        let pdu = push(&example(), 0x01);
        let parts = wdp::parts(&pdu, PORT, SRC_PORT, 0x04).unwrap();
        assert_eq!(parts, [sms1, sms2]);
    }

    #[test]
    fn the_operators_document_names_its_port() {
        let mut s = example();
        s.port = Some(9201);
        s.pap = false;
        let d = document(&s);
        // the address: bearer GPRS, the proxy, PORT=9201, the access point, and no PPP_AUTHTYPE
        let port = [0x87, attr::NAME_PORT, attr::VALUE_9201, 0x01];
        assert!(d.windows(4).any(|x| x == port));
        assert!(!d.windows(2).any(|x| x == [0x87, attr::NAME_PPP_AUTHTYPE]));
        assert_eq!(port_token(8080), None);
    }
}
