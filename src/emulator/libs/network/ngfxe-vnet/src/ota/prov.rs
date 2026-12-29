// SPDX-License-Identifier: MPL-2.0

//! OMA client provisioning (OMA-WAP-TS-ProvCont-V1_1, "ProvCont"; OMA-WAP-TS-ProvBoot-V1_1, "ProvBoot"): a
//! `wap-provisioningdoc` in WBXML 1.3 with the public identifier `-//WAPFORUM//DTD PROV 1.0//EN` (0x0B, ProvCont
//! §4.1.1), pushed connectionless as `application/vnd.wap.connectivity-wbxml` (well-known 0x36) to push port 2948
//! (ProvBoot §5.1; WAP-259 Appendix B). Its content type carries the security method `SEC` and the document's `MAC`
//! (ProvCont §4.3; ProvBoot §5.3: HMAC-SHA1 over the WBXML document, keyed by the subscriber's IMSI for the network
//! PIN, ProvBoot §6.1, or by the user's PIN).
//!
//! The document the operator sends for GPRS (ProvCont §4.6: the access point; the logical proxy with its start page,
//! physical proxy and port; the browser's application characteristic, OMNA's `w2`):
//!
//! ```text
//! <wap-provisioningdoc version="1.0">
//!   <characteristic type="NAPDEF">
//!     <parm name="NAPID" value="NAP1"/> <parm name="BEARER" value="GSM-GPRS"/> <parm name="NAME" value="…"/>
//!     <parm name="NAP-ADDRESS" value="internet"/> <parm name="NAP-ADDRTYPE" value="APN"/>
//!   </characteristic>
//!   <characteristic type="PXLOGICAL">
//!     <parm name="PROXY-ID" value="10.64.0.1"/> <parm name="NAME" value="…"/>
//!     <parm name="STARTPAGE" value="http://10.64.0.1/"/>
//!     <characteristic type="PXPHYSICAL">
//!       <parm name="PHYSICAL-PROXY-ID" value="PX1"/> <parm name="PXADDR" value="10.64.0.1"/>
//!       <parm name="PXADDRTYPE" value="IPV4"/> <parm name="TO-NAPID" value="NAP1"/>
//!       <characteristic type="PORT"><parm name="PORTNBR" value="9201"/><parm name="SERVICE" value="CO-WSP"/></characteristic>
//!     </characteristic>
//!   </characteristic>
//!   <characteristic type="APPLICATION">
//!     <parm name="APPID" value="w2"/> <parm name="TO-PROXY" value="10.64.0.1"/> <parm name="NAME" value="…"/>
//!     <characteristic type="RESOURCE">
//!       <parm name="URI" value="http://10.64.0.1/"/> <parm name="NAME" value="Home"/> <parm name="STARTPAGE"/>
//!     </characteristic>
//!   </characteristic>
//! </wap-provisioningdoc>
//! ```
//!
//! **The form the phones take** ([`document_cp`], [`push_cp`]). No phone reads the application in the document above:
//! its `SWITCH_PAGE` precedes the characteristic's tag, where WAP-192 §5.8.1 makes it switch only the tag page, so the
//! application's attribute tokens read as page 0 names. That document stays octet for octet for recorded sessions
//! (`oma`, `oma-netwpin`, `oma-userpin`). The form the WAP 2.0 phones save and browse through **\[C\]** (RH-20 04.08
//! and 06.34, both DSP modes: *Connection settings received*, saved and activated, *Services › Home* through the
//! proxy) switches inside the attribute list before the `type` token (`C6 00 01 55 01`), names the set in BOOTSTRAP,
//! puts the HTTP proxy's port beside its physical proxy and the home page as the browser's start page. It is sent
//! authenticated only (unauthenticated: *Failed to save received connection settings*):
//!
//! ```text
//! <wap-provisioningdoc version="1.0">
//!   <characteristic type="BOOTSTRAP"> <parm name="NAME" value="…"/> </characteristic>
//!   <characteristic type="PXLOGICAL">
//!     <parm name="PROXY-ID" value="10.64.0.1"/> <parm name="NAME" value="…"/>
//!     <characteristic type="PORT"> <parm name="PORTNBR" value="8080"/> </characteristic>
//!     <characteristic type="PXPHYSICAL">
//!       <parm name="PHYSICAL-PROXY-ID" value="PX1"/> <parm name="PXADDR" value="10.64.0.1"/>
//!       <parm name="PXADDRTYPE" value="IPV4"/> <parm name="TO-NAPID" value="NAP1"/>
//!     </characteristic>
//!   </characteristic>
//!   <characteristic type="NAPDEF">
//!     <parm name="NAPID" value="NAP1"/> <parm name="BEARER" value="GSM-GPRS"/> <parm name="NAME" value="…"/>
//!     <parm name="NAP-ADDRESS" value="internet"/> <parm name="NAP-ADDRTYPE" value="APN"/> <parm name="INTERNET"/>
//!   </characteristic>
//!   <characteristic type="APPLICATION">
//!     <parm name="APPID" value="w2"/> <parm name="TO-PROXY" value="10.64.0.1"/> <parm name="NAME" value="…"/>
//!     <characteristic type="RESOURCE"> <parm name="URI" value="http://10.64.0.1/"/> <parm name="STARTPAGE"/> </characteristic>
//!   </characteristic>
//! </wap-provisioningdoc>
//! ```
//!
//! **The access point is marked for the internet** (`NAPDEF` parameter `INTERNET`, no value): a phone may use it
//! directly, not only through the proxy. The 3220 (RH-37 06.22) offers only such an access point as *Preferred access
//! point*, and its Java apps use no other: without the mark the list is empty and every MIDlet connection fails at
//! once, with no PDP context requested; with it, `http://` reaches the host directly and `socket://` connects
//! **\[C:run\]**. Browsers and MMS clients still use their applications' proxy (`TO-PROXY`).
//!
//! **A name for each part** ([`Settings::by_name`]). The 7610 (RH-51 4.0421.4) and the 6600 (NHL-10 5.53.0) make three
//! access points of the document **\[C:run\]**: one of the `NAPDEF`, with no proxy; one for the browser, of the logical
//! proxy, by whose `NAME` they call it; one for the MMS client, by the `NAME` of its application or, without one, the
//! logical proxy's. Their Java apps have the person choose from the list. With one name throughout it reads `ngfxe`,
//! `ngfxe(01)` and `ngfxe(01)` again. So for these phones the logical proxy's name ends in [`WEB`] and the MMS
//! client's application has a name, which ends in [`MMS`].
//!
//! **The proxy's access point alone** ([`Settings::through_proxy`]). The 9500 (RA-2 4.55.01) and the 7710 (RM-12
//! 2.300) make the same three, but where a person connects they list the one with no proxy first and start with it,
//! whatever its name and wherever the `NAPDEF` stands in the document **\[C:run\]**. Their browser then opens each site
//! itself, and most of today's refuse its old encryption. Without `INTERNET` on the `NAPDEF`, which says that an
//! access point may be used with no proxy, they list the proxy's alone **\[C:run\]**.

use alloc::format;
use alloc::vec::Vec;

use ngfxe_digest::hmac_sha1;
use ngfxe_gsm::ie;
use ngfxe_media::wsp as encodings;

use super::Settings;
use super::wbxml::{self, Writer};
use super::wsp::{self, Media, Value};

/// The push port: the WAP Push connectionless session service, client side (WAP-259 Appendix B).
pub const PORT: u16 = 2948;
/// The originator port: the connectionless WSP server's (WAP-259 Appendix B).
pub const SRC_PORT: u16 = 9200;
/// `application/vnd.wap.connectivity-wbxml`'s well-known code (the OMNA registry; ProvCont Appendix C).
pub const MEDIA: u8 = encodings::CONNECTIVITY_WBXML;
/// WBXML 1.3 (ProvCont Appendix C).
pub const WBXML_VERSION: u8 = 0x03;
/// The public identifier `-//WAPFORUM//DTD PROV 1.0//EN` (ProvCont §4.1.1; WAP-192 Table 5).
pub const PUBLIC_ID: u32 = 0x0B;
/// **\[S\]** The user PIN of [`Sec::UserPin`] (ProvBoot §5.2.1: ASCII decimal digits).
pub const USER_PIN: &[u8] = b"1234";

/// The security method, the content type's `SEC` (ProvCont §4.3).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sec {
    /// No `SEC` and no `MAC`: unauthenticated.
    None,
    /// `NETWPIN` (0): the key is the subscriber's IMSI (ProvBoot §6.1).
    NetwPin,
    /// `USERPIN` (1): the key is a PIN the user is told and types ([`USER_PIN`]).
    UserPin,
}

impl Sec {
    /// Its value in `SEC` (ProvCont §4.3).
    #[must_use]
    pub const fn code(self) -> Option<u8> {
        match self {
            Sec::None => None,
            Sec::NetwPin => Some(0),
            Sec::UserPin => Some(1),
        }
    }
}

/// Tag tokens (ProvCont §7.1: the same on code pages 0 and 1, `wap-provisioningdoc` on 0 only).
pub mod tag {
    /// `wap-provisioningdoc`.
    pub const DOC: u8 = 0x05;
    /// `characteristic`.
    pub const CHARACTERISTIC: u8 = 0x06;
    /// `parm`.
    pub const PARM: u8 = 0x07;
}

/// Attribute start and value tokens of code page 0 (ProvCont §7.2, §7.3). `name` and `value` with no prefix are the
/// same on code page 1.
pub mod attr {
    /// `name`, no prefix: a parameter whose name has no token.
    pub const NAME: u8 = 0x05;
    /// `value`, no prefix.
    pub const VALUE: u8 = 0x06;
    /// `name=NAME`.
    pub const NAME_NAME: u8 = 0x07;
    /// `name=NAP-ADDRESS`.
    pub const NAME_NAP_ADDRESS: u8 = 0x08;
    /// `name=NAP-ADDRTYPE`.
    pub const NAME_NAP_ADDRTYPE: u8 = 0x09;
    /// `name=CALLTYPE`.
    pub const NAME_CALLTYPE: u8 = 0x0A;
    /// `name=AUTHTYPE`.
    pub const NAME_AUTHTYPE: u8 = 0x0C;
    /// `name=AUTHNAME`.
    pub const NAME_AUTHNAME: u8 = 0x0D;
    /// `name=AUTHSECRET`.
    pub const NAME_AUTHSECRET: u8 = 0x0E;
    /// `name=BEARER`.
    pub const NAME_BEARER: u8 = 0x10;
    /// `name=NAPID`.
    pub const NAME_NAPID: u8 = 0x11;
    /// `name=COUNTRY`.
    pub const NAME_COUNTRY: u8 = 0x12;
    /// `name=NETWORK`.
    pub const NAME_NETWORK: u8 = 0x13;
    /// `name=INTERNET`.
    pub const NAME_INTERNET: u8 = 0x14;
    /// `name=PROXY-ID`.
    pub const NAME_PROXY_ID: u8 = 0x15;
    /// `name=DOMAIN`.
    pub const NAME_DOMAIN: u8 = 0x17;
    /// `name=PXAUTH-TYPE`.
    pub const NAME_PXAUTH_TYPE: u8 = 0x19;
    /// `name=PXAUTH-ID`.
    pub const NAME_PXAUTH_ID: u8 = 0x1A;
    /// `name=PXAUTH-PW`.
    pub const NAME_PXAUTH_PW: u8 = 0x1B;
    /// `name=STARTPAGE`.
    pub const NAME_STARTPAGE: u8 = 0x1C;
    /// `name=PXADDR`.
    pub const NAME_PXADDR: u8 = 0x20;
    /// `name=PXADDRTYPE`.
    pub const NAME_PXADDRTYPE: u8 = 0x21;
    /// `name=TO-NAPID`.
    pub const NAME_TO_NAPID: u8 = 0x22;
    /// `name=PORTNBR`.
    pub const NAME_PORTNBR: u8 = 0x23;
    /// `name=SERVICE`.
    pub const NAME_SERVICE: u8 = 0x24;
    /// `name=PHYSICAL-PROXY-ID`.
    pub const NAME_PHYSICAL_PROXY_ID: u8 = 0x2F;
    /// `version=1.0`.
    pub const VERSION_1_0: u8 = 0x46;
    /// `type=PXLOGICAL`.
    pub const TYPE_PXLOGICAL: u8 = 0x51;
    /// `type=PXPHYSICAL`.
    pub const TYPE_PXPHYSICAL: u8 = 0x52;
    /// `type=PORT`.
    pub const TYPE_PORT: u8 = 0x53;
    /// `type=VALIDITY`.
    pub const TYPE_VALIDITY: u8 = 0x54;
    /// `type=NAPDEF`.
    pub const TYPE_NAPDEF: u8 = 0x55;
    /// `type=BOOTSTRAP`.
    pub const TYPE_BOOTSTRAP: u8 = 0x56;
    /// `type=PXAUTHINFO`.
    pub const TYPE_PXAUTHINFO: u8 = 0x59;
    /// `type=NAPAUTHINFO`.
    pub const TYPE_NAPAUTHINFO: u8 = 0x5A;
    /// The value `IPV4` (ADDRTYPE).
    pub const V_IPV4: u8 = 0x85;
    /// The value `E164`.
    pub const V_E164: u8 = 0x87;
    /// The value `APN`.
    pub const V_APN: u8 = 0x89;
    /// The value `ANALOG-MODEM` (CALLTYPE).
    pub const V_ANALOG_MODEM: u8 = 0x90;
    /// The value `PAP` (AUTHTYPE).
    pub const V_PAP: u8 = 0x9A;
    /// The value `HTTP-BASIC`.
    pub const V_HTTP_BASIC: u8 = 0x9C;
    /// The value `GSM-CSD` (BEARER).
    pub const V_GSM_CSD: u8 = 0xAA;
    /// The value `GSM-GPRS`.
    pub const V_GSM_GPRS: u8 = 0xAB;
    /// The value `CO-WSP` (SERVICE).
    pub const V_CO_WSP: u8 = 0xCB;
}

/// Attribute start tokens of code page 1 (ProvCont §7.2): the application characteristics.
pub mod attr1 {
    /// `name=NAME`.
    pub const NAME_NAME: u8 = 0x07;
    /// `name=STARTPAGE`.
    pub const NAME_STARTPAGE: u8 = 0x1C;
    /// `name=AACCEPT`.
    pub const NAME_AACCEPT: u8 = 0x2E;
    /// `name=APPID`.
    pub const NAME_APPID: u8 = 0x36;
    /// `name=TO-PROXY`.
    pub const NAME_TO_PROXY: u8 = 0x39;
    /// `name=URI`.
    pub const NAME_URI: u8 = 0x3A;
    /// `type=APPLICATION`.
    pub const TYPE_APPLICATION: u8 = 0x55;
    /// `type=RESOURCE`.
    pub const TYPE_RESOURCE: u8 = 0x59;
    /// `name=TO-NAPID`.
    pub const NAME_TO_NAPID: u8 = 0x22;
    /// `name=AAUTHNAME`.
    pub const NAME_AAUTHNAME: u8 = 0x31;
    /// `name=AAUTHSECRET`.
    pub const NAME_AAUTHSECRET: u8 = 0x32;
    /// `name=ADDR`.
    pub const NAME_ADDR: u8 = 0x34;
    /// `name=PROVIDER-ID`.
    pub const NAME_PROVIDER_ID: u8 = 0x38;
    /// `type=APPADDR`.
    pub const TYPE_APPADDR: u8 = 0x56;
    /// `type=APPAUTH`.
    pub const TYPE_APPAUTH: u8 = 0x57;
}

/// The browser's application identifier (an OMNA-registered application characteristic).
pub const APPID_BROWSER: &[u8] = b"w2";
/// The MMS client's application identifier (an OMNA-registered application characteristic).
pub const APPID_MMS: &[u8] = b"w4";
/// The push-to-talk client's application identifier **\[C:fw\]**: of the applications 5140 3.17 takes settings for
/// (`INTERNET`, `w0`, `w2`, `w4`, `w5`, `wa`, `wA`, `110`, `143`, `25`, `w9002`), the only one no other feature claims.
/// A set carrying it becomes the client's settings **\[C:run\]**: without it, *Unable to switch PTT on, check
/// settings*; with it, *Push to talk › Switch PTT on* registers.
pub const APPID_POC: &[u8] = b"w9002";
/// **\[S\]** The push-to-talk password the operator gives (the service asks for none).
pub const POC_SECRET: &[u8] = b"ptt";
/// The application identifier of the server a mail program sends by, SMTP (an OMNA-registered application
/// characteristic).
pub const APPID_SMTP: &[u8] = b"25";
/// The application identifier of the server it fetches from, IMAP4 (an OMNA-registered application characteristic).
pub const APPID_IMAP: &[u8] = b"143";
/// **\[S\]** The operator's identifier in both of them (`PROVIDER-ID`), by which a phone joins the two into a mailbox.
pub const PROVIDER_ID: &[u8] = ngfxe_ipnet::mail::DOMAIN.as_bytes();
/// The application identifier of a streaming player, RTSP (an OMNA-registered application characteristic).
pub const APPID_STREAM: &[u8] = b"554";
/// What the streaming player's name ends in where each part has its own ([`Settings::by_name`]).
pub const STREAM: &[u8] = b" Streaming";
/// What the mailbox's name ends in where each part has its own ([`Settings::by_name`]).
pub const MAIL: &[u8] = b" E-mail";
/// The application identifier of a Sync service by SyncML (an OMNA-registered application characteristic).
pub const APPID_SYNC: &[u8] = b"w5";
/// What the Sync profile's name ends in where each part has its own.
pub const SYNC: &[u8] = b" Sync";
/// What the logical proxy's name ends in where each part has its own ([`Settings::by_name`]).
pub const WEB: &[u8] = b" Web";
/// What the name of the MMS client's application ends in there.
pub const MMS: &[u8] = b" MMS";
/// The access point and physical proxy identifiers, scoped to the document.
const NAPID: &[u8] = b"NAP1";
const PXID: &[u8] = b"PX1";

/// `<parm name=… value="text"/>`.
pub fn parm_str(w: &mut Writer, name: u8, v: &[u8]) {
    w.tag(tag::PARM, true, false)
        .token(name)
        .token(attr::VALUE)
        .str_i(v)
        .end();
}

/// `<parm name=… value=…/>` with a value token.
pub fn parm_tok(w: &mut Writer, name: u8, v: u8) {
    w.tag(tag::PARM, true, false)
        .token(name)
        .token(attr::VALUE)
        .token(v)
        .end();
}

/// `<parm name="name" value="text"/>` for a name without a token.
pub fn parm_named(w: &mut Writer, name: &[u8], v: &[u8]) {
    w.tag(tag::PARM, true, false)
        .token(attr::NAME)
        .str_i(name)
        .token(attr::VALUE)
        .str_i(v)
        .end();
}

/// `<characteristic type=…>`, its content to follow.
pub fn characteristic(w: &mut Writer, ty: u8) {
    w.tag(tag::CHARACTERISTIC, true, true).token(ty).end();
}

/// `<characteristic type=NAPDEF>` and its head (the access point's id, bearer GPRS, the set's name, the APN), its
/// content to follow.
fn napdef_head(w: &mut Writer, s: &Settings) {
    characteristic(w, attr::TYPE_NAPDEF);
    parm_str(w, attr::NAME_NAPID, NAPID);
    parm_tok(w, attr::NAME_BEARER, attr::V_GSM_GPRS);
    parm_str(w, attr::NAME_NAME, &s.name);
    parm_str(w, attr::NAME_NAP_ADDRESS, &s.apn);
    parm_tok(w, attr::NAME_NAP_ADDRTYPE, attr::V_APN);
}

/// `<characteristic type=NAPAUTHINFO>` with PAP if `s.pap`.
fn napauthinfo(w: &mut Writer, s: &Settings) {
    if s.pap {
        characteristic(w, attr::TYPE_NAPAUTHINFO);
        parm_tok(w, attr::NAME_AUTHTYPE, attr::V_PAP);
        w.end();
    }
}

/// `<characteristic type=PXPHYSICAL>` with its id, the IPv4 address `proxy` and the access point it uses, its content
/// to follow.
fn pxphysical(w: &mut Writer, proxy: &[u8]) {
    characteristic(w, attr::TYPE_PXPHYSICAL);
    parm_str(w, attr::NAME_PHYSICAL_PROXY_ID, PXID);
    parm_str(w, attr::NAME_PXADDR, proxy);
    parm_tok(w, attr::NAME_PXADDRTYPE, attr::V_IPV4);
    parm_str(w, attr::NAME_TO_NAPID, NAPID);
}

/// The provisioning document for `s` (the module's first outline).
#[must_use]
pub fn document(s: &Settings) -> Vec<u8> {
    let proxy = s.proxy_text();
    let mut w = Writer::new(WBXML_VERSION, PUBLIC_ID, wbxml::UTF8);
    w.tag(tag::DOC, true, true).token(attr::VERSION_1_0).end();
    napdef_head(&mut w, s);
    napauthinfo(&mut w, s);
    w.end();
    characteristic(&mut w, attr::TYPE_PXLOGICAL);
    parm_str(&mut w, attr::NAME_PROXY_ID, &proxy);
    parm_str(&mut w, attr::NAME_NAME, &s.name);
    parm_str(&mut w, attr::NAME_STARTPAGE, &s.home);
    pxphysical(&mut w, &proxy);
    if let Some(p) = s.port {
        characteristic(&mut w, attr::TYPE_PORT);
        parm_str(&mut w, attr::NAME_PORTNBR, format!("{p}").as_bytes());
        if p == super::PORT_CO_WSP {
            parm_tok(&mut w, attr::NAME_SERVICE, attr::V_CO_WSP);
        }
        w.end();
    }
    w.end(); // PXPHYSICAL
    w.end(); // PXLOGICAL
    w.page(1);
    characteristic(&mut w, attr1::TYPE_APPLICATION);
    parm_str(&mut w, attr1::NAME_APPID, APPID_BROWSER);
    parm_str(&mut w, attr1::NAME_TO_PROXY, &proxy);
    parm_str(&mut w, attr1::NAME_NAME, &s.name);
    characteristic(&mut w, attr1::TYPE_RESOURCE);
    parm_str(&mut w, attr1::NAME_URI, &s.home);
    parm_str(&mut w, attr1::NAME_NAME, &s.home_name);
    w.tag(tag::PARM, true, false).token(attr1::NAME_STARTPAGE).end();
    w.end(); // RESOURCE
    w.end(); // APPLICATION
    w.end(); // wap-provisioningdoc
    w.finish()
}

/// `<characteristic type=…>` with a code page 1 type: the attribute page switched inside its attribute list and left
/// on page 1; its content to follow.
pub fn characteristic_p1(w: &mut Writer, ty: u8) {
    w.tag(tag::CHARACTERISTIC, true, true).page(1).token(ty).end();
}

/// The provisioning document for `s` in the form the phones take (the module's second outline): `s.port` is the
/// HTTP proxy's.
#[must_use]
pub fn document_cp(s: &Settings) -> Vec<u8> {
    let proxy = s.proxy_text();
    let mut w = Writer::new(WBXML_VERSION, PUBLIC_ID, wbxml::UTF8);
    w.tag(tag::DOC, true, true).token(attr::VERSION_1_0).end();
    // the set's name on the phone
    characteristic(&mut w, attr::TYPE_BOOTSTRAP);
    parm_str(&mut w, attr::NAME_NAME, &s.name);
    w.end();
    characteristic(&mut w, attr::TYPE_PXLOGICAL);
    parm_str(&mut w, attr::NAME_PROXY_ID, &proxy);
    let web = if s.by_name { WEB } else { b"" };
    parm_str(&mut w, attr::NAME_NAME, &[&s.name, web].concat());
    if let Some(p) = s.port {
        characteristic(&mut w, attr::TYPE_PORT);
        parm_str(&mut w, attr::NAME_PORTNBR, format!("{p}").as_bytes());
        w.end();
    }
    pxphysical(&mut w, &proxy);
    w.end(); // PXPHYSICAL
    w.end(); // PXLOGICAL
    napdef_head(&mut w, s);
    // marked for the internet: the 3220's Java apps use no other access point
    if !s.through_proxy {
        w.tag(tag::PARM, true, false).token(attr::NAME_INTERNET).end();
    }
    napauthinfo(&mut w, s);
    w.end();
    // the browser, on code page 1 from its type on
    characteristic_p1(&mut w, attr1::TYPE_APPLICATION);
    parm_str(&mut w, attr1::NAME_APPID, APPID_BROWSER);
    parm_str(&mut w, attr1::NAME_TO_PROXY, &proxy);
    parm_str(&mut w, attr1::NAME_NAME, &s.name);
    characteristic(&mut w, attr1::TYPE_RESOURCE);
    parm_str(&mut w, attr1::NAME_URI, &s.home);
    w.tag(tag::PARM, true, false).token(attr1::NAME_STARTPAGE).end();
    w.end(); // RESOURCE
    w.end(); // APPLICATION
    if s.poc {
        poc_application(&mut w, s, &proxy);
    }
    if s.mms {
        mms_application(&mut w, s, &proxy);
    }
    if s.mail {
        mail_applications(&mut w, s);
    }
    if s.stream {
        stream_application(&mut w, s);
    }
    if s.sync {
        sync_application(&mut w, s);
    }
    w.end(); // wap-provisioningdoc
    w.finish()
}

/// The MMS client's application (OMNA's `w4`): the set's proxy (`TO-PROXY`) and the operator's MMSC (`ADDR`, the
/// client's *Homepage* \[C:run\]), the two parameters Forum Nokia's *OMA Client Provisioning for Series 40* (v1.1,
/// §2.2, §3.1, §3.6) gives it \[W\]. A name too where each part has its own ([`Settings::by_name`]).
fn mms_application(w: &mut Writer, s: &Settings, proxy: &[u8]) {
    characteristic_p1(w, attr1::TYPE_APPLICATION);
    parm_str(w, attr1::NAME_APPID, APPID_MMS);
    if s.by_name {
        parm_str(w, attr1::NAME_NAME, &[&s.name, MMS].concat());
    }
    parm_str(w, attr1::NAME_TO_PROXY, proxy);
    parm_str(w, attr1::NAME_ADDR, ngfxe_ipnet::mms::URL.as_bytes());
    w.end(); // APPLICATION
}

/// The mail program's two applications (OMA's application characteristics for SMTP, `25`, and IMAP4, `143`), on the
/// set's access point, directly: the server to send by with the phone's own address (`FROM`, which has no token), and
/// the server to fetch from with the mailbox's user and password. The 7610 (RH-51 7.0642.0) reads of them `NAME`,
/// `PROVIDER-ID`, `ADDR`, `PORTNBR`, `SERVICE` (`STARTTLS` alone), `FROM`, `AAUTHNAME` and `AAUTHSECRET`, takes the two
/// for one mailbox where their `PROVIDER-ID` is the same, and needs a name, both addresses and `FROM` \[C:fw\]. The
/// servers are on their protocols' own ports, so no port is named. A server's address stands in the application itself,
/// where the 5140, the 6230, the 7610 and the 6600 read it, or in an `APPADDR` ([`Settings::appaddr`]): the 3220's and
/// the 6020's program is given one from the application under another name than it reads (`APPLICATION/ADDR`, 3220 06.22
/// at 0x010FDD56 \[C:fw\]) and says "E-mail settings are incomplete" \[C:run\].
fn mail_applications(w: &mut Writer, s: &Settings) {
    use ngfxe_ipnet::mail;
    let ending = if s.by_name { MAIL } else { b"" };
    let name = [&s.name, ending].concat();
    for appid in [APPID_SMTP, APPID_IMAP] {
        characteristic_p1(w, attr1::TYPE_APPLICATION);
        parm_str(w, attr1::NAME_APPID, appid);
        parm_str(w, attr1::NAME_PROVIDER_ID, PROVIDER_ID);
        parm_str(w, attr1::NAME_NAME, &name);
        parm_str(w, attr1::NAME_TO_NAPID, NAPID);
        if s.appaddr {
            characteristic(w, attr1::TYPE_APPADDR);
        }
        parm_str(w, attr1::NAME_ADDR, mail::HOST.as_bytes());
        if s.appaddr {
            w.end(); // APPADDR
        }
        if appid == APPID_SMTP {
            parm_named(w, b"FROM", mail::MAILBOX.as_bytes());
        } else {
            characteristic(w, attr1::TYPE_APPAUTH);
            parm_str(w, attr1::NAME_AAUTHNAME, mail::LOGIN.as_bytes());
            parm_str(w, attr1::NAME_AAUTHSECRET, mail::LOGIN.as_bytes());
            w.end(); // APPAUTH
        }
        w.end(); // APPLICATION
    }
}

/// The streaming player's application (OMA's application characteristic for RTSP, `554`): its access point, the set's own,
/// directly, for the server is on the operator's network. The 7610 (RH-51 7.0642.0) reads of it `NAME`, `TO-NAPID` or
/// `TO-PROXY`, `MAX-BANDWIDTH`, `MIN-UDP-PORT` and `MAX-UDP-PORT`, and needs the access point alone \[C:fw\]; the others
/// are left to the player's own.
fn stream_application(w: &mut Writer, s: &Settings) {
    let ending = if s.by_name { STREAM } else { b"" };
    characteristic_p1(w, attr1::TYPE_APPLICATION);
    parm_str(w, attr1::NAME_APPID, APPID_STREAM);
    parm_str(w, attr1::NAME_NAME, &[&s.name, ending].concat());
    parm_str(w, attr1::NAME_TO_NAPID, NAPID);
    w.end(); // APPLICATION
}

/// The Sync program's application (OMA's application characteristic for SyncML data synchronisation, `w5`), on the
/// set's access point, directly: the service's address, the user and the password, and a store for each kind of entry
/// with its media type. The 7610 (RH-51 7.0642.0) reads of it `NAME`, `ADDR`, `PORTNBR` (80 without one), `AAUTHNAME`
/// before `AAUTHSECRET`, and in each `RESOURCE` the `URI` before the `AACCEPT`, at which it switches its own entries of
/// that type on \[C:fw\]. The Sync programs of the 6230, 5140, 3220 and 6020 list the kinds they have a store for, and
/// keep notes too \[C:run\]; those of the phones whose parts have names have no notes.
fn sync_application(w: &mut Writer, s: &Settings) {
    use ngfxe_ipnet::sync;
    let ending = if s.by_name { SYNC } else { b"" };
    characteristic_p1(w, attr1::TYPE_APPLICATION);
    parm_str(w, attr1::NAME_APPID, APPID_SYNC);
    parm_str(w, attr1::NAME_NAME, &[&s.name, ending].concat());
    parm_str(w, attr1::NAME_TO_NAPID, NAPID);
    parm_str(w, attr1::NAME_ADDR, sync::URL.as_bytes());
    characteristic(w, attr1::TYPE_APPAUTH);
    parm_str(w, attr1::NAME_AAUTHNAME, sync::LOGIN.as_bytes());
    parm_str(w, attr1::NAME_AAUTHSECRET, sync::PASSWORD.as_bytes());
    w.end(); // APPAUTH
    let stores = [
        (sync::CONTACTS, "text/x-vcard"),
        (sync::CALENDAR, "text/x-vcalendar"),
        (sync::NOTES, "text/plain"),
    ];
    for (store, kind) in &stores[..if s.by_name { 2 } else { 3 }] {
        characteristic(w, attr1::TYPE_RESOURCE);
        parm_str(w, attr1::NAME_URI, store.as_bytes());
        parm_str(w, attr1::NAME_AACCEPT, kind.as_bytes());
        w.end(); // RESOURCE
    }
    w.end(); // APPLICATION
}

/// The push-to-talk application, on the set's access point: the server is the operator's gateway (`ADDR`, the client's
/// *Server address*); `AAUTHNAME` is `user@domain` (the client takes the part before `@` as *PTT user name* and
/// *Default nickname*, the rest as *Domain* **\[C:run\]**); `AAUTHSECRET` is the password.
fn poc_application(w: &mut Writer, s: &Settings, server: &[u8]) {
    characteristic_p1(w, attr1::TYPE_APPLICATION);
    parm_str(w, attr1::NAME_APPID, APPID_POC);
    parm_str(w, attr1::NAME_NAME, &s.name);
    parm_str(w, attr1::NAME_TO_NAPID, NAPID);
    parm_str(w, attr1::NAME_ADDR, server);
    characteristic(w, attr1::TYPE_APPAUTH);
    let mut user = Vec::from(ngfxe_ipnet::poc::USER.as_bytes());
    user.push(b'@');
    user.extend_from_slice(ngfxe_ipnet::poc::DOMAIN.as_bytes());
    parm_str(w, attr1::NAME_AAUTHNAME, &user);
    parm_str(w, attr1::NAME_AAUTHSECRET, POC_SECRET);
    w.end(); // APPAUTH
    w.end(); // APPLICATION
}

/// The shared secret of `sec` (ProvBoot §5.2.1, §6.1): for the network PIN, the IMSI in semi-octet form (the SIM's
/// `EF_IMSI` less its length octet, 0xF-filled: the mobile identity's value part, 24.008 s10.5.1.4); for the user PIN,
/// the user's PIN.
#[must_use]
pub fn key(sec: Sec, imsi: &[u8]) -> Vec<u8> {
    match sec {
        Sec::None => Vec::new(),
        Sec::NetwPin => {
            let mut o = [0u8; 8];
            let n = ie::mi_imsi(imsi, &mut o) as usize;
            Vec::from(&o[..n])
        }
        Sec::UserPin => Vec::from(USER_PIN),
    }
}

/// The content type with `SEC` and the document's `MAC` (ProvCont §4.3, Appendix C), or the media alone.
#[must_use]
pub fn content_type(sec: Sec, doc: &[u8], imsi: &[u8]) -> Vec<u8> {
    match sec.code() {
        None => wsp::content_type(Media::Known(MEDIA), &[]),
        Some(code) => {
            // the parameter carries the digest as upper-case hexadecimal text (ProvBoot §5.3)
            let mac = ngfxe_digest::HexDigits::<40>::upper(&hmac_sha1(&key(sec, imsi), doc));
            wsp::content_type(
                Media::Known(MEDIA),
                &[
                    (wsp::PARAM_SEC, Value::Short(code)),
                    (wsp::PARAM_MAC, Value::Text(mac.as_bytes())),
                ],
            )
        }
    }
}

/// Signs `pdu`, a push of these signed by the network PIN of the subscriber `was`, by that of `imsi` instead. The new
/// `MAC` takes the old one's place, and nothing else changes; nor does any other push.
pub(crate) fn sign_anew(pdu: &mut [u8], was: &[u8], imsi: &[u8]) {
    let &[_, wsp::PDU_PUSH, headers @ 0..=0x7F, ..] = &*pdu else {
        return;
    };
    let Some((head, doc)) = pdu.split_at_mut_checked(3 + usize::from(headers)) else {
        return;
    };
    let mac = |of: &[u8]| ngfxe_digest::HexDigits::<40>::upper(&hmac_sha1(&key(Sec::NetwPin, of), doc));
    if let Some(at) = head.windows(40).position(|w| w == mac(was).as_bytes()) {
        head[at..at + 40].copy_from_slice(mac(imsi).as_bytes());
    }
}

/// The connectionless push of `doc` with transaction id `tid`, authenticated by `sec` (`imsi`: the subscriber's
/// digits, for the network PIN).
fn push_of(doc: &[u8], sec: Sec, tid: u8, imsi: &[u8]) -> Vec<u8> {
    wsp::push(tid, &content_type(sec, doc, imsi), &[], doc)
}

/// The connectionless push of `s` ([`document`]) with transaction id `tid`, authenticated by `sec` ([`content_type`];
/// `imsi`: the subscriber's digits, for the network PIN).
#[must_use]
pub fn push(s: &Settings, sec: Sec, tid: u8, imsi: &[u8]) -> Vec<u8> {
    push_of(&document(s), sec, tid, imsi)
}

/// The connectionless push of `s` in the form the phones take ([`document_cp`]), as [`push`]'s.
#[must_use]
pub fn push_cp(s: &Settings, sec: Sec, tid: u8, imsi: &[u8]) -> Vec<u8> {
    push_of(&document_cp(s), sec, tid, imsi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let digits: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
        ngfxe_digest::unhex_vec(&digits).unwrap()
    }

    /// ProvCont Appendix C's encoding of §6.1's Example 1, octet for octet (the encoding has `pxuserpasswd` where the
    /// example's XML has `pxuserpassw`; the MAC is over the encoding).
    const EXAMPLE_1: &str = "03 0b 6a 05 4e41503100 c5 46 01 c65101 871506 03 3137302e3138372e35312e34 0001 \
        8707 06 03 42616e6b4d61696e50726f7879 0001 \
        871c06 03 687474703a2f2f7777772e62616e6b2e636f6d2f7374617274706167652e776d6c 0001 \
        c65901 8719069c01 871a06 03 7078757365726e616d65 0001 871b06 03 707875736572706173737764 0001 01 \
        c65201 872f06 03 50524f58592031 0001 871706 03 7777772e62616e6b2e636f6d2f 0001 \
        872006 03 3137302e3138372e35312e33 0001 8721068501 872206 03 494e5445524e4554 0001 872206830001 \
        c65301 872306 03 39323033 0001 01 01 01 \
        c65501 871106830001 871006aa01 870706 03 4d592049535020435344 0001 870806 03 2b3335383038313234303032 0001 \
        8709068701 870a069001 c65a01 870c069a01 870d06 03 7777776d6d6d75736572 0001 \
        870e06 03 7777776d6d6d736563726574 0001 01 c65401 871206 03 323238 0001 871306 03 303031 0001 01 01 01";

    /// Example 1 written with this module's tokens and the WBXML writer.
    fn example_1() -> Vec<u8> {
        let mut w = Writer::with_strings(WBXML_VERSION, PUBLIC_ID, wbxml::UTF8, b"NAP1\0");
        let nap1 = |w: &mut Writer, name: u8| {
            w.tag(tag::PARM, true, false)
                .token(name)
                .token(attr::VALUE)
                .str_t(0)
                .end();
        };
        w.tag(tag::DOC, true, true).token(attr::VERSION_1_0).end();
        characteristic(&mut w, attr::TYPE_PXLOGICAL);
        parm_str(&mut w, attr::NAME_PROXY_ID, b"170.187.51.4");
        parm_str(&mut w, attr::NAME_NAME, b"BankMainProxy");
        parm_str(&mut w, attr::NAME_STARTPAGE, b"http://www.bank.com/startpage.wml");
        characteristic(&mut w, attr::TYPE_PXAUTHINFO);
        parm_tok(&mut w, attr::NAME_PXAUTH_TYPE, attr::V_HTTP_BASIC);
        parm_str(&mut w, attr::NAME_PXAUTH_ID, b"pxusername");
        parm_str(&mut w, attr::NAME_PXAUTH_PW, b"pxuserpasswd");
        w.end();
        characteristic(&mut w, attr::TYPE_PXPHYSICAL);
        parm_str(&mut w, attr::NAME_PHYSICAL_PROXY_ID, b"PROXY 1");
        parm_str(&mut w, attr::NAME_DOMAIN, b"www.bank.com/");
        parm_str(&mut w, attr::NAME_PXADDR, b"170.187.51.3");
        parm_tok(&mut w, attr::NAME_PXADDRTYPE, attr::V_IPV4);
        parm_str(&mut w, attr::NAME_TO_NAPID, b"INTERNET");
        nap1(&mut w, attr::NAME_TO_NAPID);
        characteristic(&mut w, attr::TYPE_PORT);
        parm_str(&mut w, attr::NAME_PORTNBR, b"9203");
        w.end().end().end();
        characteristic(&mut w, attr::TYPE_NAPDEF);
        nap1(&mut w, attr::NAME_NAPID);
        parm_tok(&mut w, attr::NAME_BEARER, attr::V_GSM_CSD);
        parm_str(&mut w, attr::NAME_NAME, b"MY ISP CSD");
        parm_str(&mut w, attr::NAME_NAP_ADDRESS, b"+35808124002");
        parm_tok(&mut w, attr::NAME_NAP_ADDRTYPE, attr::V_E164);
        parm_tok(&mut w, attr::NAME_CALLTYPE, attr::V_ANALOG_MODEM);
        characteristic(&mut w, attr::TYPE_NAPAUTHINFO);
        parm_tok(&mut w, attr::NAME_AUTHTYPE, attr::V_PAP);
        parm_str(&mut w, attr::NAME_AUTHNAME, b"wwwmmmuser");
        parm_str(&mut w, attr::NAME_AUTHSECRET, b"wwwmmmsecret");
        w.end();
        characteristic(&mut w, attr::TYPE_VALIDITY);
        parm_str(&mut w, attr::NAME_COUNTRY, b"228");
        parm_str(&mut w, attr::NAME_NETWORK, b"001");
        w.end().end().end();
        w.finish()
    }

    /// ProvCont Appendix C: the document, the push's header and its MAC (SEC=USERPIN, the PIN 1234).
    #[test]
    fn the_specifications_example_1() {
        let doc = hex(EXAMPLE_1);
        assert_eq!(
            example_1(),
            doc,
            "the tokens and the writer encode Example 1 as the specification does"
        );
        let ct = content_type(Sec::UserPin, &doc, b"");
        let mut want = hex("1f2d b6 9181 92");
        want.extend_from_slice(b"0BB3BB551F0A93359EC29E6CEAC1440E4A617489");
        want.push(0);
        assert_eq!(ct, want);
        let pdu = wsp::push(0x01, &ct, &[], &doc);
        assert_eq!(&pdu[..3], &[0x01, 0x06, 0x2F]);
    }

    /// ProvBoot §6.1: the network PIN's key is the IMSI in the SIM's semi-octet form, 0xF-filled when even.
    #[test]
    fn the_network_pins_key() {
        assert_eq!(key(Sec::NetwPin, b"001010123456789"), hex("09 10 10 10 32 54 76 98"));
        assert_eq!(key(Sec::NetwPin, b"00101012345678"), hex("01 10 10 10 32 54 76 f8"));
        assert_eq!(key(Sec::UserPin, b"001010123456789"), b"1234");
        assert!(key(Sec::None, b"1").is_empty());
    }

    #[test]
    fn the_operators_document() {
        let s = Settings {
            name: Vec::from(&b"Net"[..]),
            apn: Vec::from(&b"internet"[..]),
            proxy: [10, 64, 0, 1],
            port: Some(9201),
            pap: false,
            home: Vec::from(&b"http://10.64.0.1/"[..]),
            home_name: Vec::from(&b"Home"[..]),
            poc: false,
            mms: false,
            mail: false,
            stream: false,
            sync: false,
            by_name: false,
            through_proxy: false,
            appaddr: false,
        };
        let d = document(&s);
        assert_eq!(&d[..7], &[0x03, 0x0B, 0x6A, 0x00, 0xC5, attr::VERSION_1_0, 0x01]);
        assert!(
            d.windows(4)
                .any(|x| x == [0x87, attr::NAME_BEARER, attr::VALUE, attr::V_GSM_GPRS])
        );
        assert!(
            d.windows(4)
                .any(|x| x == [0x87, attr::NAME_SERVICE, attr::VALUE, attr::V_CO_WSP])
        );
        assert!(
            d.windows(2).any(|x| x == [0x00, 0x01]),
            "the application on code page 1"
        );
        assert_eq!(d.last(), Some(&0x01));
        let unsigned = push(&s, Sec::None, 7, b"");
        assert_eq!(&unsigned[..4], &[7, 0x06, 0x01, 0xB6]);
        // the switch before the application's tag sets the tag page, so no phone reads the application
        assert!(
            d.windows(5)
                .any(|x| x == [0x01, 0x00, 0x01, 0xC6, attr1::TYPE_APPLICATION])
        );
    }

    /// Forum Nokia's *OMA Client Provisioning for Series 40* v1.1 (21 October 2003), Appendix B: a document the Series
    /// 40 phones of the 6220's generation take (an access point marked INTERNET, the browser using it with its start
    /// page, the set's name in a BOOTSTRAP), its WBXML octet for octet, and its MAC by the user PIN 1234. The test
    /// writes it with this module's tokens and writer, switching the application's code page inside the
    /// characteristic's attribute list (`C6 00 01 55 01`, and `00 00` back to page 0 before a value) as
    /// [`document_cp`] does.
    const SERIES_40_EXAMPLE: &str = "03 0b 6a 05 696e657400 c5 46 01 \
        c65501 871106830001 870706 03 496e7465726e65744e4150444546 0001 871006ab01 870806 03 696e7465726e6574 0001 \
        8709068901 871401 01 \
        c6000155 01 87360000 06 03 7732 0001 872206830001 \
        c6000159 01 873a0000 06 03 687474703a2f2f7761702e6b72616b2e646b 0001 871c01 01 01 \
        c65601 870706 03 536f6e6f666f6e2042726f77736572 0001 01 01";

    #[test]
    fn the_series_40_example() {
        let mut w = Writer::with_strings(WBXML_VERSION, PUBLIC_ID, wbxml::UTF8, b"inet\0");
        w.tag(tag::DOC, true, true).token(attr::VERSION_1_0).end();
        characteristic(&mut w, attr::TYPE_NAPDEF);
        w.tag(tag::PARM, true, false)
            .token(attr::NAME_NAPID)
            .token(attr::VALUE)
            .str_t(0)
            .end();
        parm_str(&mut w, attr::NAME_NAME, b"InternetNAPDEF");
        parm_tok(&mut w, attr::NAME_BEARER, attr::V_GSM_GPRS);
        parm_str(&mut w, attr::NAME_NAP_ADDRESS, b"internet");
        parm_tok(&mut w, attr::NAME_NAP_ADDRTYPE, attr::V_APN);
        w.tag(tag::PARM, true, false).token(attr::NAME_INTERNET).end();
        w.end();
        characteristic_p1(&mut w, attr1::TYPE_APPLICATION);
        w.tag(tag::PARM, true, false)
            .token(attr1::NAME_APPID)
            .page(0)
            .token(attr::VALUE)
            .str_i(APPID_BROWSER)
            .end();
        w.tag(tag::PARM, true, false)
            .token(attr::NAME_TO_NAPID)
            .token(attr::VALUE)
            .str_t(0)
            .end();
        characteristic_p1(&mut w, attr1::TYPE_RESOURCE);
        w.tag(tag::PARM, true, false)
            .token(attr1::NAME_URI)
            .page(0)
            .token(attr::VALUE)
            .str_i(b"http://wap.krak.dk")
            .end();
        w.tag(tag::PARM, true, false).token(attr::NAME_STARTPAGE).end();
        w.end().end();
        characteristic(&mut w, attr::TYPE_BOOTSTRAP);
        parm_str(&mut w, attr::NAME_NAME, b"Sonofon Browser");
        w.end().end();
        let doc = w.finish();
        assert_eq!(
            doc,
            hex(SERIES_40_EXAMPLE),
            "the tokens and the writer encode the example as published"
        );
        // its push's content type and MAC by the user PIN 1234
        let ct = content_type(Sec::UserPin, &doc, b"");
        let mut want = hex("1f2d b6 9181 92");
        want.extend_from_slice(b"D0E034C0864E5E72DFEA6E3B43022A32B239AF76");
        want.push(0);
        assert_eq!(ct, want);
        assert_eq!(&wsp::push(0x01, &ct, &[], &doc)[..3], &[0x01, 0x06, 0x2F]);
    }

    #[test]
    fn the_document_the_phones_take() {
        let s = Settings {
            name: Vec::from(&b"Net"[..]),
            apn: Vec::from(&b"internet"[..]),
            proxy: [10, 64, 0, 1],
            port: Some(8080),
            pap: false,
            home: Vec::from(&b"http://10.64.0.1/"[..]),
            home_name: Vec::from(&b"Home"[..]),
            poc: false,
            mms: false,
            mail: false,
            stream: false,
            sync: false,
            by_name: false,
            through_proxy: false,
            appaddr: false,
        };
        let d = document_cp(&s);
        let has = |x: &[u8]| d.windows(x.len()).any(|w| w == x);
        // the header, the document's element, then the set's name: BOOTSTRAP's NAME
        assert_eq!(&d[..7], &[0x03, 0x0B, 0x6A, 0x00, 0xC5, attr::VERSION_1_0, 0x01]);
        assert_eq!(&d[7..10], &[0xC6, attr::TYPE_BOOTSTRAP, 0x01]);
        assert_eq!(
            &d[10..19],
            &[0x87, attr::NAME_NAME, attr::VALUE, 0x03, b'N', b'e', b't', 0x00, 0x01]
        );
        assert!(has(&[0x87, attr::NAME_BEARER, attr::VALUE, attr::V_GSM_GPRS]));
        // the access point marked for the internet: INTERNET, a parameter with no value, after its address type
        assert!(has(&[
            0x87,
            attr::NAME_NAP_ADDRTYPE,
            attr::VALUE,
            attr::V_APN,
            0x01,
            0x87,
            attr::NAME_INTERNET,
            0x01
        ]));
        // the HTTP proxy's port, beside the physical proxy, naming no service
        assert!(has(b"8080\0") && !has(&[0x87, attr::NAME_SERVICE]));
        // the application: the attribute page switched once, inside the characteristic's attribute list (WAP-192
        // s5.8.1), never where a tag is expected
        assert!(has(&[
            0x01,
            0xC6,
            0x00,
            0x01,
            attr1::TYPE_APPLICATION,
            0x01,
            0x87,
            attr1::NAME_APPID
        ]));
        assert_eq!(d.windows(3).filter(|x| *x == [0xC6, 0x00, 0x01]).count(), 1);
        assert!(
            !has(&[0x01, 0x00, 0x01, 0xC6]),
            "a switch before a tag is the tags' page"
        );
        // the start page: the browser's resource
        assert!(has(&[
            0xC6,
            attr1::TYPE_RESOURCE,
            0x01,
            0x87,
            attr1::NAME_URI,
            attr::VALUE,
            0x03,
            b'h'
        ]));
        assert!(d.ends_with(&[0x87, attr1::NAME_STARTPAGE, 0x01, 0x01, 0x01, 0x01]));
        // authenticated: the content type carries SEC and the MAC over this document
        let pdu = push_cp(&s, Sec::NetwPin, 1, b"001010123456789");
        assert_eq!(&pdu[..7], &[0x01, 0x06, 0x2F, 0x1F, 0x2D, 0xB6, 0x91]);
        assert_eq!(pdu[7], 0x80);
        assert!(pdu.ends_with(&d));
    }
}
