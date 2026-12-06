// SPDX-License-Identifier: MPL-2.0

//! The operator's over-the-air push service: WAP pushes to the phone in binary short messages, held at the service
//! centre ([`Ota`]) and delivered like its text messages. It carries:
//! - **the operator's settings**: internet settings (GPRS access point, gateway, home page), MMS settings and the
//!   push-to-talk client's, as provisioning documents the phone offers to save. With the internet option on
//!   (`--net internet=`) the operator sends all the settings the phone takes after its first registration, and
//!   settings on request ([`Vnet::settings_to_ms`] in a named form, [`Vnet::carry_to_ms`] in the form the phone takes);
//! - **the MMSC's notifications** (`m-notification-ind`, [`crate::mms`]), to the client-provisioning push port.
//!
//! **The phone's form** ([`Handset`], from the build's descriptor) is what the operator knows of the phone's type, as
//! an operator's device database does.
//!
//! The layers, each module citing its specification: the document ([`browser`], the OTA settings format, or [`prov`],
//! OMA client provisioning), its binary form ([`wbxml`]), the push ([`wsp`]) and the datagram over short messages
//! ([`wdp`]), sent as SMS-DELIVERs (`ngfxe_gsm::sms::deliver_data`; 23.040, 24.011).
//!
//! **Delivery.** Each part is a separate SMS-DELIVER on a separate connection (paged, delivered, acknowledged,
//! released); held text messages go first. A part whose connection is lost stays held for the next page.
//!
//! **State.** The section `net.ota` ([`state`]), registered only with the internet option on.

pub mod browser;
pub mod prov;
pub mod state;
pub mod wbxml;
pub mod wdp;
pub mod wsp;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use ngfxe_gsm::ie::cstr;
use ngfxe_gsm::sms::{self, UD_MAX};
use ngfxe_ipnet::GATEWAY;

use ngfxe_emu_core::net_options;

use crate::{CStr, Effects, Vnet, inc, vlog, vout};
use crate::{Internet, VnetCell};

/// Parts held for the phone at once (two settings messages of four parts).
pub const OTA_Q: usize = 8;
/// **\[S\]** The settings' sender: the operator's short code, which the phone may show.
pub const SENDER: &[u8] = b"1515";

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
            | net_options::SettingsFormat::All => return None,
            net_options::SettingsFormat::Ota => SettingsFormat::Browser,
            net_options::SettingsFormat::Oma => SettingsFormat::Prov(prov::Sec::None),
            net_options::SettingsFormat::OmaNetwpin => SettingsFormat::Prov(prov::Sec::NetwPin),
            net_options::SettingsFormat::OmaUserpin => SettingsFormat::Prov(prov::Sec::UserPin),
            net_options::SettingsFormat::CpNetwpin => SettingsFormat::Cp(prov::Sec::NetwPin),
            net_options::SettingsFormat::CpUserpin => SettingsFormat::Cp(prov::Sec::UserPin),
            net_options::SettingsFormat::CpMms => SettingsFormat::CpMms,
            net_options::SettingsFormat::OtaMms => SettingsFormat::OtaMms,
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
    /// The form it takes; `None`: unknown, so it is sent the network's own ([`FORMAT`]).
    pub takes: Option<Takes>,
    /// It has a push-to-talk client.
    pub poc: bool,
}

/// A form of settings a phone takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Takes {
    /// The OTA settings format: internet and MMS settings in separate messages (a document with both is taken as MMS
    /// settings alone \[C:run, rm37-0440\]); no push-to-talk application.
    Ota,
    /// OMA client provisioning in the form the phones take, network PIN: one document carries every application.
    Cp,
}

/// Settings named by what they carry (`--settings-in STEP:internet|mms|ptt|all`): sent in the form the phone takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Carry {
    /// The internet settings: the access point, the gateway, the browser's home page.
    Internet,
    /// The MMS settings: the operator's MMSC (with the access point and the gateway).
    Mms,
    /// The push-to-talk client's settings: the service's server and the user.
    Ptt,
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
}

impl Part {
    /// Its name in the network's line: the form, plus the push-to-talk application where carried.
    fn name(self) -> &'static str {
        match (self.format, self.mms, self.poc) {
            (SettingsFormat::Cp(_), false, false) => "cp-netwpin",
            (SettingsFormat::Cp(_), false, true) => "cp-netwpin, ptt",
            (SettingsFormat::Cp(_), true, false) => "cp-mms",
            (SettingsFormat::Cp(_), true, true) => "cp-mms, ptt",
            (f, ..) => f.name(),
        }
    }
}

/// The messages, in order, that carry `c` to `h` on a network with or without the MMSC (`mmsc`) and push-to-talk
/// (`poc`), or why there are none. A phone of unknown form gets the network's own.
fn plan(h: Handset, c: Carry, mmsc: bool, poc: bool) -> Result<Vec<Part>, &'static str> {
    const NO_MMSC: &str = "this network has no MMSC (--net gprs=1,internet=operator)";
    let ota = |format| Part {
        format,
        mms: false,
        poc: false,
    };
    match h.takes.unwrap_or(Takes::Ota) {
        Takes::Ota => match c {
            Carry::Internet => Ok(vec![ota(FORMAT)]),
            Carry::Mms if mmsc => Ok(vec![ota(SettingsFormat::OtaMms)]),
            Carry::Mms => Err(NO_MMSC),
            Carry::Ptt => Err("the phone takes no push-to-talk settings"),
            Carry::All if mmsc => Ok(vec![ota(FORMAT), ota(SettingsFormat::OtaMms)]),
            Carry::All => Ok(vec![ota(FORMAT)]),
        },
        Takes::Cp => {
            let (mms, poc) = match c {
                Carry::Internet => (false, false),
                Carry::Mms if mmsc => (true, false),
                Carry::Mms => return Err(NO_MMSC),
                Carry::Ptt if !h.poc => return Err("the phone has no push-to-talk client"),
                Carry::Ptt if !poc => return Err("this network has no push-to-talk service (--net poc=on)"),
                Carry::Ptt => (false, true),
                Carry::All => (mmsc, poc && h.poc),
            };
            Ok(vec![Part {
                format: SettingsFormat::Cp(prov::Sec::NetwPin),
                mms,
                poc,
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
    /// The settings went out after the phone first registered.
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

impl Ota {
    /// Cuts `m` into short messages and queues them, using the next transaction id and reference; returns their count,
    /// or `None` (nothing queued) when they do not fit.
    pub(crate) fn queue(&mut self, m: &Message) -> Option<u8> {
        let parts = wdp::parts(&m.pdu, m.dst, m.src, self.reference).unwrap_or_default();
        if parts.is_empty() || self.q_n as usize + parts.len() > OTA_Q {
            return None;
        }
        let of = parts.len() as u8;
        for (i, p) in parts.iter().enumerate() {
            let q = &mut self.q[self.q_n as usize];
            *q = OtaPart {
                dcs: DCS,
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

    /// The service of a network with `internet` on, sending `format`, to `handset`.
    #[must_use]
    pub fn new(internet: Internet, format: SettingsFormat, handset: Handset) -> Ota {
        Ota {
            internet,
            format,
            handset,
            q: [OtaPart::default(); OTA_Q],
            q_n: 0,
            in_flight: -1,
            reference: 0,
            tid: 0,
            welcomed: false,
            n_sent: 0,
            n_delivered: 0,
            n_refused: 0,
        }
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
        let Some(o) = self.ota.as_deref() else {
            self.no_internet(fx);
            return false;
        };
        let mmsc = self.user_plane.ip.mms().is_some();
        let parts = match plan(o.handset, c, mmsc, self.cell.poc) {
            Ok(p) => p,
            Err(why) => {
                vout!(self, fx, "NET  {} settings for the phone: {why}", c.name());
                return false;
            }
        };
        let s = Settings::of(&self.cell);
        let imsi = self.sub.imsi;
        let need: usize = parts
            .iter()
            .map(|p| {
                let m = message(
                    &Settings {
                        mms: p.mms,
                        poc: p.poc,
                        ..s.clone()
                    },
                    p.format,
                    o.tid,
                    cstr(&imsi),
                );
                wdp::parts(&m.pdu, m.dst, m.src, o.reference).map_or(usize::MAX, |x| x.len())
            })
            .fold(0, usize::saturating_add);
        if need > o.room() {
            vout!(self, fx, "NET  settings for the phone: the service centre is full");
            return false;
        }
        for p in parts {
            let s = Settings {
                mms: p.mms,
                poc: p.poc,
                ..s.clone()
            };
            self.queue_settings(fx, &s, p.format, p.name());
        }
        self.page_for_settings(fx);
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
        let Some(of) = o.queue(&m) else {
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

    /// Pages the phone for the queued settings unless a page is under way.
    fn page_for_settings(&mut self, fx: &mut Effects) {
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// Whether the service centre holds settings for the phone.
    pub(crate) fn ota_held(&self) -> bool {
        self.ota.as_deref().is_some_and(|o| o.q_n != 0)
    }

    /// The phone registered: the first time, the operator sends all the settings it takes ([`Carry::All`]), or the
    /// network's own internet settings if its form is unknown.
    pub(crate) fn ota_registered(&mut self, fx: &mut Effects) {
        if let Some(o) = self.ota.as_deref_mut()
            && !o.welcomed
        {
            o.welcomed = true;
            if o.handset.takes.is_some() {
                self.carry_to_ms(fx, Carry::All);
            } else {
                self.settings_to_ms(fx, None);
            }
        }
    }

    /// RP-DATA to the MS carrying the head part as an SMS-DELIVER, in CP-DATA on the network's transaction 0 (as `msc`
    /// sends a text message). False when nothing is held.
    pub(crate) fn ota_send(&mut self, fx: &mut Effects, di: usize, scts: &[u8; 7]) -> bool {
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
        self.sms_rp_data(di, &tpdu[..tl]);
        vlog!(
            self,
            fx,
            "VNET msc: CP-DATA (RP-DATA, SMS-DELIVER, {} part {} of {})",
            if crate::mms::is_notification(&p.ud[..usize::from(p.len)]) {
                "MMS notification"
            } else {
                "settings"
            },
            p.seq,
            p.of
        );
        true
    }

    /// The MS answered the RP-DATA on `di` (`ok`: RP-ACK, else RP-ERROR with `cause`). True when it answered a held
    /// part, which is dropped with a line.
    pub(crate) fn ota_answered(&mut self, fx: &mut Effects, di: usize, ok: bool, cause: u8) -> bool {
        let Some(o) = self.ota.as_deref_mut() else {
            return false;
        };
        if o.in_flight != di as i32 || o.q_n == 0 {
            return false;
        }
        let p = o.q[0];
        o.pop();
        let what = if crate::mms::is_notification(&p.ud[..usize::from(p.len)]) {
            "MMS notification"
        } else {
            "settings"
        };
        if ok {
            inc(&mut o.n_delivered);
            vout!(
                self,
                fx,
                "NET  {what} delivered to the phone (message {} of {})",
                p.seq,
                p.of
            );
        } else {
            inc(&mut o.n_refused);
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
