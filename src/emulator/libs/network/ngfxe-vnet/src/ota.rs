// SPDX-License-Identifier: MPL-2.0

//! The operator's over-the-air push service: WAP pushes to the phone in binary short messages, held at the service
//! centre ([`Ota`]) and delivered like its text messages. It carries:
//! - **the operator's settings**: internet settings (GPRS access point, gateway, home page), MMS settings, the
//!   push-to-talk client's, the mail program's, the Sync program's and the streaming player's, as provisioning
//!   documents the phone offers to
//!   save. With the internet option on (`--net internet=`) the operator queues all the settings the phone takes at its
//!   first registration and sends them [`WELCOME_S`] later (not to a phone that has had them, [`VnetCell::settings`]
//!   off), and settings on request ([`Vnet::settings_to_ms`] in a named form, [`Vnet::carry_to_ms`] in the form the
//!   phone takes); [`Vnet::settings_due`] says whether the phone has had them;
//! - **the MMSC's notifications and delivery reports** (`m-notification-ind`, `m-delivery-ind`, [`crate::mms`]), to
//!   the client-provisioning push port;
//! - **service messages** ([`service`]): a page's address, which the phone shows with a text or opens by itself.
//!
//! **The phone's form** ([`Handset`], from the build's descriptor) is what the operator knows of the phone's type, as
//! an operator's device database does.
//!
//! The layers, each module citing its specification: the document ([`browser`] and [`syncset`], the OTA settings
//! format, or [`prov`], OMA client provisioning), its binary form ([`wbxml`]), the push ([`wsp`]) and the datagram over
//! short messages ([`wdp`]), sent as SMS-DELIVERs (`ngfxe_gsm::sms::deliver_data`; 23.040, 24.011).
//!
//! **Delivery.** Each part is a separate SMS-DELIVER, and everything held goes on one connection: paged, then each
//! message on its own transaction (24.011 s5.4), TP-More-Messages-to-Send clear on all but the last, then released;
//! held text messages go first. A part whose connection is lost stays held for the next page.
//!
//! **State.** The section `net.ota` ([`state`]), registered only with the internet option on.

pub mod browser;
pub mod prov;
pub mod service;
pub mod state;
pub mod syncset;
pub mod wbxml;
pub mod wdp;
pub mod wsp;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use ngfxe_gsm::ie::cstr;
use ngfxe_gsm::sms::{self, RP_CAUSE_NO_ROOM, UD_MAX};
use ngfxe_ipnet::GATEWAY;
use ngfxe_media::mms as pdu;

use ngfxe_emu_core::net_options;
use ngfxe_emu_core::push::NoService;

use crate::{CStr, Effects, SC_RETRY_S, Vnet, inc, vlog, vout};
use crate::{Internet, VnetCell};

/// Parts held for the phone at once (two settings messages of four parts, or three of two or three).
pub const OTA_Q: usize = 8;
/// **\[S\]** The settings' sender: the operator's short code, which the phone may show.
pub const SENDER: &[u8] = b"1515";
/// The RP cause of a phone whose messaging is not up yet: 111, protocol error, unspecified (24.011 §8.2.5.4) \[C:run: a
/// 6230 (05.50) answers it to a push 12 seconds after power-on, 7 after it registered, its SMS-DELIVER-REPORT carrying
/// WCMP's Destination Unreachable, Port Unreachable for port 2948 (WAP-259); 12 seconds after it registered it takes the
/// same push\].
pub const RP_NOT_READY: u8 = 111;
/// **\[S\]** How long after the phone's first registration the operator sends its settings, in seconds of the network's
/// clock: an operator's device detection learns of a new phone from its registration and sends its settings seconds to
/// minutes later. Sooner, a 6230 (05.50) that is still starting refuses the push ([`RP_NOT_READY`]) and the service
/// centre tries again 30 seconds later ([`SC_RETRY_S`]). The settings are queued at the registration and held in the
/// service centre's wait, as a refused part is. A phone whose programs take longer gets them when those are up
/// ([`Handset::port_wait_s`], [`Handset::first_settings_s`]).
pub const WELCOME_S: u64 = 15;

/// The settings the operator sends: one access point and the browser's use of it (the fields both formats carry).
/// **\[S\]** The gateway is [`ngfxe_ipnet::GATEWAY`] (10.64.0.1), the access point `internet`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The name the phone lists them by (the network's name).
    pub name: Vec<u8>,
    /// The GPRS access point's name (24.008 s10.5.6.1).
    pub apn: Vec<u8>,
    /// The gateway's IPv4 address.
    pub proxy: [u8; 4],
    /// The gateway's port where not the format's default (9201: connection-oriented WSP, WAP-259 Appendix B).
    pub port: Option<u16>,
    /// The access point asks for PAP (the formats' `PPP_AUTHTYPE` and `AUTHTYPE`).
    pub pap: bool,
    /// The home page.
    pub home: Vec<u8>,
    /// The home page's bookmark name.
    pub home_name: Vec<u8>,
    /// Carry the push-to-talk application (`poc=on`; client-provisioning form only, [`prov::document_cp`]).
    pub poc: bool,
    /// Carry the MMS application (`w4`, the MMSC [`ngfxe_ipnet::mms::URL`]; [`SettingsFormat::CpMms`] only).
    pub mms: bool,
    /// Carry the mail program's applications (`25` and `143`, the mail service [`ngfxe_ipnet::mail`];
    /// client-provisioning form only, [`prov::document_cp`]).
    pub mail: bool,
    /// Carry the streaming player's application (`554`, the access point for the streaming server
    /// [`ngfxe_ipnet::stream`]; client-provisioning form only, [`prov::document_cp`]).
    pub stream: bool,
    /// Carry the Sync program's application (`w5`, the Sync service [`ngfxe_ipnet::sync`]; client-provisioning form
    /// only, the other has a message of its own for it: [`syncset`]).
    pub sync: bool,
    /// Give each part of the document a name of its own ([`Takes::CpByName`]; client-provisioning form only).
    pub by_name: bool,
    /// Leave the access point itself unmarked for the internet, so that a phone lists the proxy's alone
    /// ([`Takes::CpThroughProxy`]; client-provisioning form only).
    pub through_proxy: bool,
    /// Put a mail server's address in an `APPADDR` of its own ([`Takes::CpAppAddr`]; client-provisioning form only).
    pub appaddr: bool,
}

/// **\[S\]** The access point's name.
pub const APN: &[u8] = b"internet";
/// The connection-oriented WSP port, the WAP session service (WAP-259 Appendix B).
pub const PORT_CO_WSP: u16 = 9201;
/// The operator's HTTP proxy port (`ngfxe-ipnet`'s), named by the client-provisioning form: the phones that take it
/// have HTTP-proxy browsers **\[C\]**.
pub const PORT_HTTP_PROXY: u16 = 8080;
/// **\[S\]** The home page's name.
pub const HOME_NAME: &[u8] = b"Home";

impl Settings {
    /// The settings of `cell`'s operator.
    #[must_use]
    pub fn of(cell: &VnetCell) -> Settings {
        let home = format!("http://{}/", Ipv4Addr::from(GATEWAY)).into_bytes();
        Settings {
            name: Vec::from(cstr(&cell.name_long)),
            apn: Vec::from(APN),
            proxy: GATEWAY,
            port: Some(PORT_CO_WSP),
            pap: false,
            home,
            home_name: Vec::from(HOME_NAME),
            poc: cell.poc,
            mms: false,
            mail: false,
            stream: false,
            sync: false,
            by_name: false,
            through_proxy: false,
            appaddr: false,
        }
    }

    /// The gateway's address as the documents write it, dotted decimal.
    pub(crate) fn proxy_text(&self) -> Vec<u8> {
        format!("{}", Ipv4Addr::from(self.proxy)).into_bytes()
    }
}

/// Which provisioning format the operator sends.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SettingsFormat {
    /// The Nokia/Ericsson OTA settings format: `application/x-wap-prov.browser-settings` to port 49999.
    Browser,
    /// OMA client provisioning: `application/vnd.wap.connectivity-wbxml` to push port 2948, with a security method
    /// (`SEC`) and its `MAC`, or none. No phone reads this document ([`prov::document`]); it stays for the sessions
    /// recorded with it.
    Prov(prov::Sec),
    /// OMA client provisioning in the form the phones take ([`prov::document_cp`]), authenticated by the network PIN or
    /// the user PIN (never [`prov::Sec::None`]: an unauthenticated document is refused).
    Cp(prov::Sec),
    /// `cp-mms`: [`SettingsFormat::Cp`]'s document with the network PIN, plus the MMS application (`w4`: the operator's
    /// MMSC through its proxy). The 6220, 3220 and 5140 save it as their multimedia settings \[C:run\].
    CpMms,
    /// `ota-mms`: the OTA settings format's MMS settings (`TYPE=MMSURL`, OTA 7.0 §7.4: the MMSC's address, the gateway,
    /// the access point). The 6610i and 7250i announce it as *Multimedia settings received* and save it as their
    /// multimedia settings \[C:run\].
    OtaMms,
    /// `ota-sync`: the OTA settings format's Sync settings (`SyncSettings`, OTA 7.0 §11.1), to port 49996.
    OtaSync,
}

impl SettingsFormat {
    /// The format a `--settings-in STEP:FORMAT` choice names; `None` for the network's own and for [`Carry`] choices.
    #[must_use]
    pub const fn of(f: net_options::SettingsFormat) -> Option<SettingsFormat> {
        Some(match f {
            net_options::SettingsFormat::Network
            | net_options::SettingsFormat::Internet
            | net_options::SettingsFormat::Mms
            | net_options::SettingsFormat::Ptt
            | net_options::SettingsFormat::All
            | net_options::SettingsFormat::Mail
            | net_options::SettingsFormat::Sync => return None,
            net_options::SettingsFormat::Ota => SettingsFormat::Browser,
            net_options::SettingsFormat::Oma => SettingsFormat::Prov(prov::Sec::None),
            net_options::SettingsFormat::OmaNetwpin => SettingsFormat::Prov(prov::Sec::NetwPin),
            net_options::SettingsFormat::OmaUserpin => SettingsFormat::Prov(prov::Sec::UserPin),
            net_options::SettingsFormat::CpNetwpin => SettingsFormat::Cp(prov::Sec::NetwPin),
            net_options::SettingsFormat::CpUserpin => SettingsFormat::Cp(prov::Sec::UserPin),
            net_options::SettingsFormat::CpMms => SettingsFormat::CpMms,
            net_options::SettingsFormat::OtaMms => SettingsFormat::OtaMms,
            net_options::SettingsFormat::OtaSync => SettingsFormat::OtaSync,
        })
    }

    /// The choice that names it (an unauthenticated [`SettingsFormat::Cp`], never made, as the network PIN's).
    #[must_use]
    pub const fn option(self) -> net_options::SettingsFormat {
        match self {
            SettingsFormat::Browser => net_options::SettingsFormat::Ota,
            SettingsFormat::Prov(prov::Sec::None) => net_options::SettingsFormat::Oma,
            SettingsFormat::Prov(prov::Sec::NetwPin) => net_options::SettingsFormat::OmaNetwpin,
            SettingsFormat::Prov(prov::Sec::UserPin) => net_options::SettingsFormat::OmaUserpin,
            SettingsFormat::Cp(prov::Sec::UserPin) => net_options::SettingsFormat::CpUserpin,
            SettingsFormat::Cp(_) => net_options::SettingsFormat::CpNetwpin,
            SettingsFormat::CpMms => net_options::SettingsFormat::CpMms,
            SettingsFormat::OtaMms => net_options::SettingsFormat::OtaMms,
            SettingsFormat::OtaSync => net_options::SettingsFormat::OtaSync,
        }
    }

    /// Its name in `--settings-in STEP:FORMAT`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.option().name()
    }

    /// The format a host event's text names; `None` means the network's own.
    #[must_use]
    pub fn from_name(s: &[u8]) -> Option<SettingsFormat> {
        let named = core::str::from_utf8(s)
            .ok()
            .and_then(net_options::SettingsFormat::from_name)?;
        SettingsFormat::of(named)
    }
}

/// What the operator knows of the phone's type. A build fact (`NetConfig::handset`), never saved.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Handset {
    /// The form it takes ([`Takes::Nothing`] for a phone without a browser); `None`: unknown, so it is sent the
    /// network's own ([`FORMAT`]).
    pub takes: Option<Takes>,
    /// It has a push-to-talk client.
    pub poc: bool,
    /// It has a mail program that takes its settings from the document.
    pub mail: bool,
    /// It has a streaming player that takes its access point from the document.
    pub stream: bool,
    /// Seconds after it registers from off in which it takes a message for one of its programs and loses it, as the
    /// program is not up yet; the service centre holds one that long. 0: it loses none, or it is not known.
    pub port_wait_s: u8,
    /// The same for the settings the operator sends by itself after the first registration, where a new phone's programs
    /// take longer than on its later starts: whatever else is for its programs goes behind them then. 0: they wait as
    /// everything does, [`WELCOME_S`] at least.
    pub first_settings_s: u8,
    /// It has a Sync program that does.
    pub sync: bool,
    /// … and that is sent them by themselves alone, not with all the others (`NetProgram::SentAlone`).
    pub sync_alone: bool,
}

/// A form of settings a phone takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Takes {
    /// The OTA settings format: internet, MMS and Sync settings in separate messages (a document with the first two is
    /// taken as MMS settings alone \[C:run, rm37-0440\]); no push-to-talk application.
    Ota,
    /// OMA client provisioning in the form the phones take, network PIN: one document carries every application.
    Cp,
    /// As [`Takes::Cp`], by a phone that makes an access point of each part of the document and lists them by name
    /// where a person chooses one: each part carries a name of its own.
    CpByName,
    /// As [`Takes::CpByName`], by a phone that lists the access point with no proxy first: it is left unmarked for the
    /// internet, and the phone lists the proxy's alone.
    CpThroughProxy,
    /// As [`Takes::Cp`], by a phone whose mail program finds a server's address only in an `APPADDR` characteristic.
    CpAppAddr,
    /// None: the phone has no browser, so the operator sends it no settings, and a request for them is refused.
    Nothing,
}

/// Settings named by what they carry (`--settings-in STEP:internet|mms|ptt|mail|sync|all`): sent in the form the
/// phone takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Carry {
    /// The internet settings: the access point, the gateway, the browser's home page.
    Internet,
    /// The MMS settings: the operator's MMSC (with the access point and the gateway).
    Mms,
    /// The push-to-talk client's settings: the service's server and the user.
    Ptt,
    /// The mail program's settings: the operator's mail service and the phone's mailbox.
    Mail,
    /// The Sync program's settings: the operator's Sync service, its contacts and its calendar.
    Sync,
    /// Everything the phone takes on this network.
    All,
}

impl Carry {
    /// What a `--settings-in STEP:FORMAT` choice carries, where it is named by content.
    #[must_use]
    pub const fn of(f: net_options::SettingsFormat) -> Option<Carry> {
        match f {
            net_options::SettingsFormat::Internet => Some(Carry::Internet),
            net_options::SettingsFormat::Mms => Some(Carry::Mms),
            net_options::SettingsFormat::Ptt => Some(Carry::Ptt),
            net_options::SettingsFormat::Mail => Some(Carry::Mail),
            net_options::SettingsFormat::Sync => Some(Carry::Sync),
            net_options::SettingsFormat::All => Some(Carry::All),
            _ => None,
        }
    }

    /// Its name in `--settings-in STEP:FORMAT`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Carry::Internet => "internet",
            Carry::Mms => "mms",
            Carry::Ptt => "ptt",
            Carry::Mail => "mail",
            Carry::Sync => "sync",
            Carry::All => "all",
        }
    }
}

/// One message of settings named by content: its form and the applications its document names.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Part {
    format: SettingsFormat,
    mms: bool,
    poc: bool,
    mail: bool,
    stream: bool,
    sync: bool,
    by_name: bool,
    through_proxy: bool,
    appaddr: bool,
}

impl Part {
    /// Its name in the network's line: the form, plus the push-to-talk, the mail, the streaming and the Sync
    /// applications where carried.
    fn name(self) -> String {
        let form = match self.format {
            SettingsFormat::Cp(_) if self.mms => SettingsFormat::CpMms,
            SettingsFormat::Cp(_) => SettingsFormat::Cp(prov::Sec::NetwPin),
            f => f,
        };
        let mut name = String::from(form.name());
        for (carried, what) in [
            (self.poc, ", ptt"),
            (self.mail, ", mail"),
            (self.stream, ", stream"),
            (self.sync, ", sync"),
        ] {
            if carried {
                name.push_str(what);
            }
        }
        name
    }
}

/// The services a network has settings for beside its internet.
#[derive(Copy, Clone, Debug)]
struct Services {
    /// The MMSC.
    mmsc: bool,
    /// Push-to-talk.
    poc: bool,
    /// The mail service.
    mail: bool,
    /// The streaming server.
    stream: bool,
    /// The Sync service.
    sync: bool,
}

/// The messages, in order, that carry `c` to `h` on a network with the services `on`, or why there are none. A phone of
/// unknown form gets the network's own.
fn plan(h: Handset, c: Carry, on: Services) -> Result<Vec<Part>, &'static str> {
    const NO_MMSC: &str = "this network has no MMSC (--net gprs=1,internet=operator)";
    const NO_SYNC_PROGRAM: &str = "the phone takes no Sync settings";
    const NO_SYNC_SERVICE: &str = "this network has no Sync service (--net sync=on)";
    let Services {
        mmsc,
        poc,
        mail,
        sync,
        stream,
    } = on;
    let ota = |format| Part {
        format,
        mms: false,
        poc: false,
        mail: false,
        stream: false,
        sync: false,
        by_name: false,
        through_proxy: false,
        appaddr: false,
    };
    match h.takes.unwrap_or(Takes::Ota) {
        Takes::Ota => match c {
            Carry::Internet => Ok(vec![ota(FORMAT)]),
            Carry::Mms if mmsc => Ok(vec![ota(SettingsFormat::OtaMms)]),
            Carry::Mms => Err(NO_MMSC),
            Carry::Ptt => Err("the phone takes no push-to-talk settings"),
            Carry::Mail => Err("the phone takes no mail settings"),
            Carry::Sync if !h.sync => Err(NO_SYNC_PROGRAM),
            Carry::Sync if !sync => Err(NO_SYNC_SERVICE),
            Carry::Sync => Ok(vec![ota(SettingsFormat::OtaSync)]),
            Carry::All => {
                let mut all = vec![ota(FORMAT)];
                all.extend(mmsc.then(|| ota(SettingsFormat::OtaMms)));
                all.extend((sync && h.sync).then(|| ota(SettingsFormat::OtaSync)));
                Ok(all)
            }
        },
        Takes::Nothing => Err("the phone has no browser: it takes no settings"),
        takes @ (Takes::Cp | Takes::CpByName | Takes::CpThroughProxy | Takes::CpAppAddr) => {
            let none = (false, false, false, false);
            let (mms, poc, mail, sync) = match c {
                Carry::Internet => none,
                Carry::Mms if mmsc => (true, false, false, false),
                Carry::Mms => return Err(NO_MMSC),
                Carry::Ptt if !h.poc => return Err("the phone has no push-to-talk client"),
                Carry::Ptt if !poc => return Err("this network has no push-to-talk service (--net poc=on)"),
                Carry::Ptt => (false, true, false, false),
                Carry::Mail if !h.mail => return Err("the phone takes no mail settings"),
                Carry::Mail if !mail => return Err("this network has no mail service (--net mail=on)"),
                Carry::Mail => (false, false, true, false),
                Carry::Sync if !h.sync => return Err(NO_SYNC_PROGRAM),
                Carry::Sync if !sync => return Err(NO_SYNC_SERVICE),
                Carry::Sync => (false, false, false, true),
                Carry::All => (mmsc, poc && h.poc, mail && h.mail, sync && h.sync && !h.sync_alone),
            };
            Ok(vec![Part {
                format: SettingsFormat::Cp(prov::Sec::NetwPin),
                mms,
                poc,
                mail,
                // no message of its own: it goes with everything the phone takes
                stream: c == Carry::All && stream && h.stream,
                sync,
                by_name: matches!(takes, Takes::CpByName | Takes::CpThroughProxy),
                through_proxy: takes == Takes::CpThroughProxy,
                appaddr: takes == Takes::CpAppAddr,
            }])
        }
    }
}

/// A provisioning message: the WSP push to a port of the phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// The push PDU.
    pub pdu: Vec<u8>,
    /// The phone's port.
    pub dst: u16,
    /// The sender's port.
    pub src: u16,
}

/// The message carrying `s` in `format` with transaction id `tid`; the subscriber's `imsi` (digits) keys the network
/// PIN's `MAC`.
#[must_use]
pub fn message(s: &Settings, format: SettingsFormat, tid: u8, imsi: &[u8]) -> Message {
    match format {
        SettingsFormat::Browser => Message {
            pdu: browser::push(s, tid),
            dst: browser::PORT,
            src: browser::SRC_PORT,
        },
        SettingsFormat::Prov(sec) => Message {
            pdu: prov::push(s, sec, tid, imsi),
            dst: prov::PORT,
            src: prov::SRC_PORT,
        },
        SettingsFormat::CpMms => {
            // for the browser and the MMS client: the operator's proxy, with the MMSC behind it
            let http = Settings {
                port: Some(PORT_HTTP_PROXY),
                mms: true,
                ..s.clone()
            };
            Message {
                pdu: prov::push_cp(&http, prov::Sec::NetwPin, tid, imsi),
                dst: prov::PORT,
                src: prov::SRC_PORT,
            }
        }
        SettingsFormat::OtaMms => Message {
            pdu: browser::push_mms(s, tid),
            dst: browser::PORT,
            src: browser::SRC_PORT,
        },
        SettingsFormat::OtaSync => Message {
            pdu: syncset::push(s, tid),
            dst: syncset::PORT,
            src: browser::SRC_PORT,
        },
        SettingsFormat::Cp(sec) => {
            // an HTTP-proxy browser's settings: the operator's proxy, not its WSP gateway
            let http = Settings {
                port: Some(PORT_HTTP_PROXY),
                ..s.clone()
            };
            let sec = if sec == prov::Sec::UserPin {
                sec
            } else {
                prov::Sec::NetwPin
            };
            Message {
                pdu: prov::push_cp(&http, sec, tid, imsi),
                dst: prov::PORT,
                src: prov::SRC_PORT,
            }
        }
    }
}

/// One short message the service centre holds: an 8-bit TP-UD with its header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OtaPart {
    /// TP-DCS.
    pub dcs: u8,
    /// This part's number (from 1).
    pub seq: u8,
    /// Parts in the message.
    pub of: u8,
    /// Octets of `ud` in use.
    pub len: u8,
    /// TP-UD: the header length octet, the header, the datagram octets.
    pub ud: [u8; UD_MAX],
}

impl Default for OtaPart {
    fn default() -> Self {
        OtaPart {
            dcs: 0,
            seq: 0,
            of: 0,
            len: 0,
            ud: [0; UD_MAX],
        }
    }
}

/// The over-the-air push service: the binary short messages held for the phone, each a part of a settings push or an
/// MMS notification (section `net.ota`). `internet`, `format` and `handset` are build facts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ota {
    /// The internet option.
    pub internet: Internet,
    /// The format sent.
    pub format: SettingsFormat,
    /// What the operator knows of the phone (not in the section).
    pub handset: Handset,
    /// The parts held, in the order they go.
    pub q: [OtaPart; OTA_Q],
    /// Parts held.
    pub q_n: u32,
    /// The dedicated channel carrying the head part (−1: none).
    pub in_flight: i32,
    /// The next concatenation reference.
    pub reference: u8,
    /// The next push's transaction id.
    pub tid: u8,
    /// The settings after the phone first registered are queued, or the phone has had them ([`VnetCell::settings`] off).
    pub welcomed: bool,
    /// Settings messages queued.
    pub n_sent: u32,
    /// Parts the phone took.
    pub n_delivered: u32,
    /// Parts the phone refused.
    pub n_refused: u32,
}

/// The format the operator sends: the OTA settings format, which the handsets take **\[C\]** (six builds, HLE mode).
/// The four RM-37 builds announce it ("Service settings received"), show it and save it as their active service
/// settings. The two RH-20 builds take neither format: OMA client provisioning ends in "Failed to save received
/// connection settings" whatever the document, and this format passes unannounced (why: **\[U\]**).
pub const FORMAT: SettingsFormat = SettingsFormat::Browser;
/// TP-DCS of the settings messages: 8-bit data, class 1, as in OTA 7.0's worked example; the six builds took it
/// **\[C\]**.
pub const DCS: u8 = sms::DCS_8BIT_CLASS1;

/// The words for a message the phone refused with `cause` and the service centre keeps.
pub(crate) const fn refused(cause: u8) -> &'static str {
    if cause == RP_CAUSE_NO_ROOM {
        "refused by the phone: no room"
    } else {
        "refused by the phone"
    }
}

/// What a held part is of.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Carries {
    /// The operator's settings.
    Settings,
    /// The MMSC's notification.
    Notification,
    /// A delivery report on a multimedia message.
    Report,
    /// A service message.
    Service,
}

impl Carries {
    /// Its name in the network's lines.
    const fn name(self) -> &'static str {
        match self {
            Carries::Settings => "settings",
            Carries::Notification => "MMS notification",
            Carries::Report => "MMS delivery report",
            Carries::Service => "service message",
        }
    }
}

impl OtaPart {
    /// What it is of: a service message by its TP-DCS ([`service::DCS`], the other two have [`DCS`]), a notification
    /// and a delivery report by their push.
    fn what(&self) -> Carries {
        if self.dcs == service::DCS {
            Carries::Service
        } else {
            match self.notification().map(pdu::kind) {
                Some(Some(pdu::ty::DELIVERY_IND)) => Carries::Report,
                Some(_) => Carries::Notification,
                None => Carries::Settings,
            }
        }
    }

    /// The MMS notification or delivery report it begins, as far as it goes.
    fn notification(&self) -> Option<&[u8]> {
        crate::mms::notification(&self.ud[..usize::from(self.len)])
    }
}

impl Ota {
    /// Cuts `m` into short messages of TP-DCS `dcs` and queues them, using the next transaction id and reference;
    /// returns their count, or `None` (nothing queued) when they do not fit.
    pub(crate) fn queue(&mut self, m: &Message, dcs: u8) -> Option<u8> {
        let parts = wdp::parts(&m.pdu, m.dst, m.src, self.reference).unwrap_or_default();
        if parts.is_empty() || self.q_n as usize + parts.len() > OTA_Q {
            return None;
        }
        let of = parts.len() as u8;
        for (i, p) in parts.iter().enumerate() {
            let q = &mut self.q[self.q_n as usize];
            *q = OtaPart {
                dcs,
                seq: i as u8 + 1,
                of,
                len: p.len() as u8,
                ..OtaPart::default()
            };
            q.ud[..p.len()].copy_from_slice(p);
            self.q_n += 1;
        }
        self.tid = self.tid.wrapping_add(1);
        if of > 1 {
            self.reference = self.reference.wrapping_add(1);
        }
        Some(of)
    }

    /// Parts the service centre has room for.
    pub(crate) fn room(&self) -> usize {
        OTA_Q.saturating_sub(self.q_n as usize)
    }

    /// The service of a network with `internet` on, sending `format`, to `handset`; `by_itself` after its first
    /// registration, or only when asked for.
    #[must_use]
    pub fn new(internet: Internet, format: SettingsFormat, handset: Handset, by_itself: bool) -> Ota {
        Ota {
            internet,
            format,
            handset,
            q: [OtaPart::default(); OTA_Q],
            q_n: 0,
            in_flight: -1,
            reference: 0,
            tid: 0,
            welcomed: !by_itself,
            n_sent: 0,
            n_delivered: 0,
            n_refused: 0,
        }
    }

    /// The settings held whole are signed for the subscriber `was`: they are signed anew for `imsi`.
    pub(crate) fn sign_anew(&mut self, was: &[u8], imsi: &[u8]) {
        let mut held = &mut self.q[..(self.q_n as usize).min(OTA_Q)];
        while let Some(first) = held.first() {
            let (whole, left) = (first.seq == 1, usize::from(first.of.saturating_sub(first.seq)) + 1);
            let (parts, rest) = held.split_at_mut(left.min(held.len()));
            held = rest;
            if !whole {
                continue; // the phone has its first part, signed as it is
            }
            // the push, without each part's header
            let of = |p: &OtaPart| (1 + usize::from(p.ud[0])).min(p.len.into())..p.len.into();
            let mut pdu: Vec<u8> = parts.iter().flat_map(|p| p.ud[of(p)].iter().copied()).collect();
            prov::sign_anew(&mut pdu, was, imsi);
            let mut signed = &pdu[..];
            for p in parts {
                let at = of(p);
                let (own, next) = signed.split_at(at.len());
                p.ud[at].copy_from_slice(own);
                signed = next;
            }
        }
    }

    /// Whether a part of a settings message is held.
    fn holds_settings(&self) -> bool {
        self.q[..(self.q_n as usize).min(OTA_Q)]
            .iter()
            .any(|p| p.what() == Carries::Settings)
    }

    /// Drops the head part and clears the freed slot, so the section saves only what is held.
    fn pop(&mut self) {
        let n = self.q_n as usize;
        if (1..=OTA_Q).contains(&n) {
            self.q.copy_within(1..n, 0);
            self.q[n - 1] = OtaPart::default();
            self.q_n -= 1;
        }
        self.in_flight = -1;
    }
}

impl Vnet {
    /// Sends the phone the operator's settings in `format` (`None`: the network's own, [`FORMAT`]): queues the parts at
    /// the service centre and pages the phone (once registered). False, with a line, without the internet option or
    /// when the parts do not fit.
    pub fn settings_to_ms(&mut self, fx: &mut Effects, format: Option<SettingsFormat>) -> bool {
        let Some(o) = self.ota.as_deref() else {
            self.no_internet(fx);
            return false;
        };
        let format = format.unwrap_or(o.format);
        let sent = self.queue_settings(fx, &Settings::of(&self.cell), format, format.name());
        if sent {
            self.page_for_settings(fx);
        }
        sent
    }

    /// Sends the phone the settings that carry `c`, in the form it takes ([`Handset`]; the network's own if unknown):
    /// queues each message's parts and pages the phone. False, with a line, without the internet option, when no form
    /// the phone takes carries `c`, or when the parts do not all fit (then nothing is queued).
    pub fn carry_to_ms(&mut self, fx: &mut Effects, c: Carry) -> bool {
        let queued = self.carry_queue(fx, c);
        if queued {
            self.page_for_settings(fx);
        }
        queued
    }

    /// [`Vnet::carry_to_ms`]'s parts queued, no page.
    fn carry_queue(&mut self, fx: &mut Effects, c: Carry) -> bool {
        let Some(o) = self.ota.as_deref() else {
            self.no_internet(fx);
            return false;
        };
        let on = Services {
            mmsc: self.user_plane.ip.mms().is_some(),
            poc: self.cell.poc,
            mail: self.user_plane.ip.mail().is_some(),
            stream: self.user_plane.ip.stream().is_some(),
            sync: self.user_plane.ip.sync().is_some(),
        };
        let parts = match plan(o.handset, c, on) {
            Ok(p) => p,
            Err(why) => {
                vout!(self, fx, "NET  {} settings for the phone: {why}", c.name());
                return false;
            }
        };
        let all = Settings::of(&self.cell);
        let of = |p: &Part| Settings {
            mms: p.mms,
            poc: p.poc,
            mail: p.mail,
            stream: p.stream,
            sync: p.sync,
            by_name: p.by_name,
            through_proxy: p.through_proxy,
            appaddr: p.appaddr,
            ..all.clone()
        };
        let imsi = self.sub.imsi;
        let need: usize = parts
            .iter()
            .map(|p| {
                let m = message(&of(p), p.format, o.tid, cstr(&imsi));
                wdp::parts(&m.pdu, m.dst, m.src, o.reference).map_or(usize::MAX, |x| x.len())
            })
            .fold(0, usize::saturating_add);
        if need > o.room() {
            vout!(self, fx, "NET  settings for the phone: the service centre is full");
            return false;
        }
        for p in parts {
            self.queue_settings(fx, &of(&p), p.format, &p.name());
        }
        true
    }

    /// The line for settings asked of a network without the internet option.
    fn no_internet(&self, fx: &mut Effects) {
        vout!(
            self,
            fx,
            "NET  settings for the phone: this network has no internet (--net internet=operator|host)"
        );
    }

    /// Queues `s` in `format`, named `name` in its line; false, with a line, when it does not fit.
    fn queue_settings(&mut self, fx: &mut Effects, s: &Settings, format: SettingsFormat, name: &str) -> bool {
        let imsi = self.sub.imsi;
        let Some(o) = self.ota.as_deref_mut() else {
            return false;
        };
        let m = message(s, format, o.tid, cstr(&imsi));
        let Some(of) = o.queue(&m, DCS) else {
            vout!(self, fx, "NET  settings for the phone: the service centre is full");
            return false;
        };
        inc(&mut o.n_sent);
        vout!(
            self,
            fx,
            "NET  settings for the phone from {} ({name}): {} octets in {} message(s)",
            CStr(SENDER),
            m.pdu.len(),
            of
        );
        true
    }

    /// The operator's push server sends the phone a service message with the page `url` and `text` ([`service`]; `opens`:
    /// the phone opens the page by itself, and shows no text): queues its parts at the service centre and pages the
    /// phone. False, with a line, without the internet option, for an address or a text the network does not take
    /// ([`ngfxe_emu_core::push`]), or when the parts do not fit.
    pub fn service_to_ms(&mut self, fx: &mut Effects, opens: bool, url: &str, text: &str) -> bool {
        let why = match ngfxe_emu_core::push::service(url, text) {
            Err(NoService::Address) => Some("its address is not a page's"),
            Err(NoService::Long) => Some("its address and text are too long"),
            Ok(()) => None,
        };
        let queued = match (why, self.ota.as_deref_mut()) {
            (Some(why), _) => Err(why),
            (None, None) => Err("this network has no internet (--net internet=operator|host)"),
            (None, Some(o)) => {
                let m = service::message(o.tid, opens, url, text);
                o.queue(&m, service::DCS)
                    .map(|of| (m.pdu.len(), of))
                    .ok_or("the service centre is full")
            }
        };
        match queued {
            Ok((octets, of)) => vout!(
                self,
                fx,
                "NET  service message for the phone from {} ({url}): {octets} octets in {of} message(s)",
                CStr(SENDER)
            ),
            Err(why) => vout!(self, fx, "NET  service message for the phone: {why}"),
        }
        if queued.is_ok() {
            self.page_for_settings(fx);
        }
        queued.is_ok()
    }

    /// Pages the phone for the queued settings unless a page is under way. Settings asked for now end the service
    /// centre's wait: for a part the phone refused ([`RP_NOT_READY`]), or with the settings after the first
    /// registration. They do not end the one for the phone's programs ([`Vnet::settling`]), and begin it where those are
    /// not up yet.
    fn page_for_settings(&mut self, fx: &mut Effects) {
        self.hold_for_programs(fx, false);
        if !self.mnrf && !self.settling() {
            self.sc_retry_at = 0;
        }
        self.try_now();
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// Whether the phone has yet to get the operator's settings: it has not registered a first time, some of what was
    /// queued for it is still held, or it took none of it. A phone switched off now is sent them the next time it runs.
    /// Never for a phone that takes none; `None` without the internet option.
    #[must_use]
    pub fn settings_due(&self) -> Option<bool> {
        let o = self.ota.as_deref()?;
        let queued = o.n_sent != 0 && o.n_delivered == 0;
        Some(o.handset.takes != Some(Takes::Nothing) && (!o.welcomed || queued || o.holds_settings()))
    }

    /// Whether the service centre holds settings for the phone.
    pub(crate) fn ota_held(&self) -> bool {
        self.ota.as_deref().is_some_and(|o| o.q_n != 0)
    }

    /// Whether the service centre holds settings to send now: any, unless it waits to try a part again that the phone
    /// refused ([`RP_NOT_READY`]), or for the phone's programs ([`Vnet::settling`]).
    pub(crate) fn ota_due(&self) -> bool {
        self.ota_held() && self.push_may_go()
    }

    /// The phone registered: the first time, the operator queues all the settings it takes ([`Carry::All`]), or the
    /// network's own internet settings if its form is unknown, and nothing for a phone without a browser; the service
    /// centre holds what it queued [`Vnet::welcome_s`] in its wait (`sc_retry_at`, as for a part the phone refused):
    /// [`Vnet::sc_pump`] pages for them then. Whether that wait began.
    pub(crate) fn ota_registered(&mut self, fx: &mut Effects) -> bool {
        let Some(o) = self.ota.as_deref_mut().filter(|o| !o.welcomed) else {
            return false;
        };
        o.welcomed = true;
        let (takes, format, before) = (o.handset.takes, o.format, o.q_n as usize);
        let queued = match takes {
            Some(Takes::Nothing) => false,
            Some(_) => self.carry_queue(fx, Carry::All),
            None => self.queue_settings(fx, &Settings::of(&self.cell), format, format.name()),
        };
        if queued
            && self.first_settings_s() != 0
            && let Some(o) = self.ota.as_deref_mut()
        {
            o.q[..(o.q_n as usize).min(OTA_Q)].rotate_left(before); // before what was held for its programs already
        }
        let waits = queued && self.sc_retry_at == 0 && !self.mnrf;
        if waits {
            let wait = self.welcome_s().wrapping_mul(self.machine_hz);
            self.sc_retry_at = self.now.wrapping_add(wait).max(1);
            if self.welcome_s() > WELCOME_S {
                self.say_held(fx);
            }
        }
        waits
    }

    /// How long after the phone's first registration its settings go out, in seconds: [`WELCOME_S`], or until its
    /// programs are up where that takes longer ([`Handset::port_wait_s`], [`Handset::first_settings_s`]).
    pub(crate) fn welcome_s(&self) -> u64 {
        WELCOME_S
            .max(u64::from(self.port_wait_s))
            .max(u64::from(self.first_settings_s()))
    }

    /// The phone's [`Handset::first_settings_s`].
    pub(crate) fn first_settings_s(&self) -> u8 {
        self.ota.as_deref().map_or(0, |o| o.handset.first_settings_s)
    }

    /// Whether the settings queued at the first registration are still held, some of them at least, for a phone with a
    /// wait of its own for them ([`Handset::first_settings_s`]): they are at the head of the queue, and the phone has
    /// taken no part of another message before.
    pub(crate) fn first_settings_held(&self) -> bool {
        self.cell.settings
            && self.first_settings_s() != 0
            && self
                .ota
                .as_deref()
                .is_some_and(|o| o.welcomed && o.q_n != 0 && u32::from(o.q[0].seq) == o.n_delivered.wrapping_add(1))
    }

    /// Whether the service centre's wait is the one after the first registration ([`Vnet::ota_registered`]): the
    /// settings it queued then are held, none of them taken or refused yet, and nothing marks the phone not reachable.
    pub(crate) fn ota_welcome_held(&self) -> bool {
        !self.mnrf
            && self.sc_tries == 0
            && self
                .ota
                .as_deref()
                .is_some_and(|o| o.welcomed && o.q_n != 0 && o.n_delivered == 0 && o.n_refused == 0)
    }

    /// RP-DATA to the MS carrying the head part as an SMS-DELIVER, in CP-DATA on the connection's transaction (as `msc`
    /// sends a text message), TP-More-Messages-to-Send clear where more is held. False when nothing is held.
    pub(crate) fn ota_send(&mut self, fx: &mut Effects, di: usize, scts: &[u8; 7]) -> bool {
        let texts = self.mt_n != 0;
        let Some(o) = self.ota.as_deref_mut() else {
            return false;
        };
        if o.q_n == 0 {
            return false;
        }
        let p = o.q[0];
        o.in_flight = di as i32;
        let mut tpdu = [0u8; 180];
        let tl = sms::deliver_data(SENDER, 0x00, p.dcs, scts, true, &p.ud[..usize::from(p.len)], &mut tpdu) as usize;
        if o.q_n > 1 || texts {
            tpdu[0] &= !sms::TP_MMS; // more parts wait, or texts behind them (23.040 s9.2.3.2)
        }
        self.sms_rp_data(di, &tpdu[..tl]);
        vlog!(
            self,
            fx,
            "VNET msc: CP-DATA (RP-DATA, SMS-DELIVER, {} part {} of {})",
            p.what().name(),
            p.seq,
            p.of
        );
        true
    }

    /// The MS answered the RP-DATA on `di` (`ok`: RP-ACK, else RP-ERROR with `cause`). True when it answered a held
    /// part, which is dropped with a line; one refused with [`RP_NOT_READY`] stays at the head of the queue and is tried
    /// again after each of [`SC_RETRY_S`], then dropped too. One refused for want of room is kept ([`Vnet::keep`]).
    pub(crate) fn ota_answered(&mut self, fx: &mut Effects, di: usize, ok: bool, cause: u8) -> bool {
        let (kept, tries) = (self.keeps(), self.tries());
        let Some(o) = self.ota.as_deref_mut() else {
            return false;
        };
        if o.in_flight != di as i32 || o.q_n == 0 {
            return false;
        }
        let p = o.q[0];
        let what = p.what().name();
        let again = !ok && cause == RP_NOT_READY && !kept;
        if let Some(&s) = SC_RETRY_S.get(tries as usize).filter(|_| again) {
            inc(&mut o.n_refused);
            self.sc_retry_at = self.now.wrapping_add(s.wrapping_mul(self.machine_hz));
            vout!(
                self,
                fx,
                "NET  {what} refused by the phone (message {} of {}, RP cause {cause}); the service centre tries \
                 again in {s} s",
                p.seq,
                p.of
            );
            return true;
        }
        if !ok && (cause == RP_CAUSE_NO_ROOM || cause == RP_NOT_READY && kept) && self.keep(true, cause) {
            if let Some(o) = self.ota.as_deref_mut() {
                inc(&mut o.n_refused);
            }
            let why = refused(cause);
            let until = self.kept_until();
            vout!(
                self,
                fx,
                "NET  {what} {why} (message {} of {}, RP cause {cause}); {until}",
                p.seq,
                p.of
            );
            return true;
        }
        let Some(o) = self.ota.as_deref_mut() else {
            return true;
        };
        o.pop();
        inc(if ok { &mut o.n_delivered } else { &mut o.n_refused });
        self.push_over();
        if ok {
            vout!(
                self,
                fx,
                "NET  {what} delivered to the phone (message {} of {})",
                p.seq,
                p.of
            );
            if let Some(start) = p.notification() {
                self.mms_taken(start);
            }
        } else {
            vout!(
                self,
                fx,
                "NET  {what} refused by the phone (message {} of {}, RP cause {cause}); dropped",
                p.seq,
                p.of
            );
        }
        true
    }

    /// Channel `di` was freed: a part in flight on it stays held for the next page.
    pub(crate) fn ota_freed(&mut self, di: usize) {
        if let Some(o) = self.ota.as_deref_mut()
            && o.in_flight == di as i32
        {
            o.in_flight = -1;
        }
    }

    /// The report's line.
    pub(crate) fn ota_report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        if let Some(o) = self.ota.as_deref() {
            writeln!(
                f,
                "vnet: internet={} settings sent={} messages delivered={} refused={} (held {})",
                o.internet.name(),
                o.n_sent,
                o.n_delivered,
                o.n_refused,
                o.q_n
            )?;
        }
        Ok(())
    }
}
