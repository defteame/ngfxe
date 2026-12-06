// SPDX-License-Identifier: MPL-2.0

//! The cell, as an operator would configure it. Every field is a host choice (`--net`) the machine's snapshot carries
//! as a build fact, so a snapshot taken on another cell is refused.

use ngfxe_emu_core::net_options::{Content, Internet};
use ngfxe_gsm::ie::{strcpy, strcpy_cut};
use ngfxe_gsm::sms::ADDR_MAX;

/// A3/A8 as the AuC runs it: SRES and Kc from RAND (and the card's key, which the implementation holds). A plain
/// function pointer: build wiring, never state.
pub type A3A8 = fn(rand: &[u8; 16], sres: &mut [u8; 4], kc: &mut [u8; 8]);

/// The AuC and its [`A3A8`]. Any two are equal (function addresses do not compare reliably), so cells compare by
/// whether they authenticate, not how.
#[derive(Clone, Copy, Debug)]
pub struct Auc(pub A3A8);

impl PartialEq for Auc {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Auc {}

/// The cell. The names and the service centre are fixed, NUL-terminated buffers: the snapshot hashes them whole,
/// bytes after the NUL included. Two cells are equal when every field is, and both authenticate or neither does
/// ([`Auc`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VnetCell {
    /// BCCH carrier; bit-map-0 range 1..124 (GSM 900).
    pub arfcn: u16,
    /// NCC << 3 | BCC.
    pub bsic: u8,
    /// The PLMN's MCC (001/01 is the ITU test network).
    pub mcc: u16,
    /// The PLMN's MNC.
    pub mnc: u16,
    /// The MNC has three digits.
    pub mnc3: bool,
    /// Location area code.
    pub lac: u16,
    /// Cell identity.
    pub ci: u16,
    /// The cell's level at the handset, dBm.
    pub rxlev_dbm: i32,
    /// The timeslot carrying SDCCH/8.
    pub sdcch_tn: u8,
    /// Periodic location update, decihours; 0 = off.
    pub t3212: u8,
    /// The network name for MM INFORMATION (24.008 10.5.3.5a).
    pub name_long: [u8; 32],
    /// The short network name.
    pub name_short: [u8; 16],
    /// The service centre's address.
    pub smsc: [u8; ADDR_MAX + 2],
    /// The network's time at machine tick 0, seconds after 2000-01-01 00:00 UTC (time stamps).
    pub epoch: u64,
    /// The timeslot carrying the cell's TCH/F.
    pub tch_tn: u8,
    /// A party the phone calls answers after this much ringing, ms; 0 = never answers.
    pub answer_ms: u32,
    /// The AuC; `None` = the network does not authenticate.
    pub auth: Option<Auc>,
    /// The cell offers GPRS: SI3/SI4 say so and SI13 is broadcast (44.018 §9.1.43a).
    pub gprs: bool,
    /// Routing area code (24.008 §10.5.5.15).
    pub rac: u8,
    /// The timeslot carrying the cell's PDCH.
    pub pdch_tn: u8,
    /// The internet option (`internet=`, off by default); when on, the operator sends the phone its settings over the
    /// air after registration and on demand ([`crate::ota`]).
    pub internet: Internet,
    /// How the operator's gateway passes on other sites' pages (`content=`): adapted for the phone (the default) or
    /// `served` as is. Read by the gateway alone (`ngfxe-ipnet`); in no section.
    pub content: Content,
    /// The operator's push-to-talk service (`poc=on`, off by default). With the internet on, the settings sent over the
    /// air carry its application (`ota::prov`) and the operator's network serves its ports (`ngfxe_ipnet::poc`, section
    /// `net.poc`).
    pub poc: bool,
    /// The relay (`relay=on`, off by default). With the internet through the host on a GPRS cell, the phone's
    /// connections to outside addresses go through the host (`ngfxe_ipnet::relay`, section `net.relay`).
    pub relay: bool,
}

/// The internet option's code in the `net.ota` section's facts: off 0, the operator's 1, the host's 2.
pub(crate) const fn internet_code(i: Internet) -> u8 {
    match i {
        Internet::Off => 0,
        Internet::Operator => 1,
        Internet::Host => 2,
    }
}

impl VnetCell {
    /// Sets the network's names (`--net name= short=`) as `strcpy` would: the bytes and a NUL, cut to fit, the tail
    /// past the NUL kept. A name shorter than the default keeps the default's stale tail, which the snapshot hashes.
    pub fn set_names(&mut self, long: &str, short: &str) {
        strcpy_cut(&mut self.name_long, long.as_bytes());
        strcpy_cut(&mut self.name_short, short.as_bytes());
    }
}

impl Default for VnetCell {
    /// The default cell: 001-01, ARFCN 62, BSIC 13, −62 dBm, the test network's names, the service centre +15550100 (a
    /// number reserved for fiction, NANP), epoch 2026-01-01, answer 3 s **\[S\]**, GPRS off.
    fn default() -> Self {
        let mut c = VnetCell {
            arfcn: 62, // GSM 900
            bsic: (1 << 3) | 5,
            mcc: 1,
            mnc: 1, // 001/01: the ITU-T test network
            mnc3: false,
            lac: 0x0001,
            ci: 0x0001,
            rxlev_dbm: -62,
            sdcch_tn: 1,
            t3212: 0,
            name_long: [0; 32],
            name_short: [0; 16],
            smsc: [0; ADDR_MAX + 2],
            epoch: 9497 * 86400, // 2026-01-01 00:00 UTC
            tch_tn: 2,
            answer_ms: 3000, // [S] a person picking up
            auth: None,
            gprs: false,
            rac: 0x01,
            pdch_tn: 3,
            internet: Internet::Off,
            content: Content::Adapted,
            poc: false,
            relay: false,
        };
        strcpy(&mut c.name_long, b"ngfxe");
        strcpy(&mut c.name_short, b"ngfxe");
        strcpy(&mut c.smsc, b"+15550100");
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The internet is opt-in and the gateway adapts unless asked; cells differing only in either are different cells.
    #[test]
    fn the_internet_is_off_and_the_content_adapted_unless_asked() {
        let c = VnetCell::default();
        assert_eq!((c.internet, c.content), (Internet::Off, Content::Adapted));
        let served = VnetCell {
            content: Content::Served,
            ..c
        };
        assert_ne!(c, served);
        let host = VnetCell {
            internet: Internet::Host,
            ..c
        };
        assert_ne!(c, host);
    }
}
