// SPDX-License-Identifier: MPL-2.0

//! The cell, as an operator would configure it. Every field is a host choice (`--net`). The machine's snapshot carries
//! the radio's and the names' as build facts (`state.rs`), so a snapshot taken on another cell is refused; the time's
//! fields (when the network's clock starts, its zone, whether MM INFORMATION carries it) are the run's input, so a
//! snapshot loads into a run started on another day.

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
    /// The network's default time at machine tick 0, seconds after 2000-01-01 00:00 UTC: 2026-01-01 00:00 UTC, where
    /// [`VnetCell::start`] is unless the host gives a clock. A build fact the snapshot carries.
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
    /// The timeslot of the cell's PDCH; of several, the one with the uplink and the control blocks.
    pub pdch_tn: u8,
    /// How many timeslots carry PDCHs (`slots=`), 1 to 4 ([`VnetCell::with_pdchs`], [`VnetCell::pdch_mask`]).
    pub pdchs: u8,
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
    /// The operator's streaming server (`stream=on`, off by default), with its internet on a GPRS cell: RTSP on the
    /// gateway's TCP 554 (`ngfxe_ipnet::stream`, section `net.stream`). Streams come from it alone, never the internet.
    pub stream: bool,
    /// The subscriber's services (`services=on`, off by default): what the phone's menus and service codes ask the
    /// network for ([`crate::services`], section `net.services`). Off, the network refuses the request.
    pub services: bool,
    /// Cell broadcast (`broadcast=on`, off by default): the cell has a CBCH, which SI4 announces, and sends its texts on
    /// it ([`crate::broadcast`], section `net.broadcast`).
    pub broadcast: bool,
    /// The operator's mail service (`mail=on`, off by default), with its internet on a GPRS cell: SMTP, POP3 and IMAP4
    /// on the gateway, one mailbox (`ngfxe_ipnet::mail`, section `net.mail`). Mail goes nowhere outside the machine.
    pub mail: bool,
    /// The operator's Sync service (`sync=on`, off by default), with its internet on a GPRS cell
    /// (`ngfxe_ipnet::sync`, section `net.sync`).
    pub sync: bool,
    /// … for a computer beside the phone alone: the phone's own Sync program is turned away
    /// (`ngfxe_ipnet::sync::Sync::by_pc`). A build fact, in no section.
    pub sync_by_pc: bool,
    /// The network's time at machine tick 0, seconds after 2000-01-01 00:00 UTC: [`VnetCell::epoch`] by default, or the
    /// clock given (`clock=`, the computer's clock as the phone starts in the apps), which is the time at the run's
    /// first tick instead ([`VnetCell::start_given`]). Its clock runs from here with the machine's
    /// ([`crate::Vnet::now`]): MM INFORMATION's time and the text messages' time stamps read it. The run's input, never
    /// a snapshot fact.
    pub start: u64,
    /// [`VnetCell::start`] is a clock given for the run (`clock=`), not the epoch: the network's clock reads it at the
    /// run's first tick, 0 from a boot and the restored clock from a snapshot, so a run restored from a snapshot starts
    /// at the computer's time as a booted one does. From the epoch, the clock counts from tick 0 whatever the run starts
    /// from, so a run from a boot's snapshot sees the times its boot did. The run's input.
    pub start_given: bool,
    /// The network's local time zone in quarter hours east of UTC, daylight saving included (`zone=`, UTC by default),
    /// −48..=56: MM INFORMATION's zones and the text messages' time stamps. The run's input.
    pub zone_q: i8,
    /// The hours of daylight saving the zone holds (`dst=`, 0 by default), 0 to 2: MM INFORMATION's 10.5.3.12. The run's
    /// input.
    pub dst: u8,
    /// MM INFORMATION carries the network's time after each registration (`time=`, on by default): the local time zone,
    /// the universal time with it and the daylight saving (24.008 10.5.3.8, 10.5.3.9, 10.5.3.12). A phone sets its clock
    /// from it where its own setting says so (*Auto-update of date and time*: Off as Nokia's phones left their factory,
    /// On as ngfxe's factory makes them). The run's input.
    pub time: bool,
    /// The operator sends its settings by itself after the phone first registers (`settings=`, on by default); off for a
    /// phone that has had them, which then gets them only when asked for ([`crate::Vnet::carry_to_ms`]). Read as the network
    /// is built, into the mark the section `net.ota` keeps ([`crate::ota::Ota::welcomed`]): the run's input, in no
    /// section itself.
    pub settings: bool,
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
    /// The cell with `n` timeslots of packet data, 1 to 4 (more is 4): one stays on TN3. More lie from TN3 up, past the
    /// SDCCH's and the TCH's, the last but one of them the uplink's ([`VnetCell::pdch_tn`]).
    #[must_use]
    pub const fn with_pdchs(mut self, n: u8) -> VnetCell {
        self.pdchs = match n {
            0 => 1,
            1..=4 => n,
            _ => 4,
        };
        self.pdch_tn = if self.pdchs < 2 { 3 } else { 1 + self.pdchs };
        self
    }

    /// The cell's PDCHs, a bit each timeslot (TN0 the lowest), without regard to [`VnetCell::gprs`].
    #[must_use]
    pub const fn pdch_mask(&self) -> u8 {
        if self.pdchs < 2 {
            1 << (self.pdch_tn & 7)
        } else {
            ((1 << self.pdchs) - 1) << 3
        }
    }

    /// How many timeslots of packet data a cell has whose uplink's is `tn` ([`VnetCell::with_pdchs`]): one where a cell
    /// with one and a cell with two have the same; `None` where no cell has it there.
    pub(crate) fn pdchs_at(tn: u64) -> Option<u8> {
        (1..=4).find(|&n| u64::from(VnetCell::default().with_pdchs(n).pdch_tn) == tn)
    }

    /// Sets the network's names (`--net name= short=`) as `strcpy` would: the bytes and a NUL, cut to fit, the tail
    /// past the NUL kept. A name shorter than the default keeps the default's stale tail, which the snapshot hashes.
    pub fn set_names(&mut self, long: &str, short: &str) {
        strcpy_cut(&mut self.name_long, long.as_bytes());
        strcpy_cut(&mut self.name_short, short.as_bytes());
    }
}

impl Default for VnetCell {
    /// The default cell: 001-01, ARFCN 62, BSIC 13, −62 dBm, the test network's names, the service centre +15550100 (a
    /// number reserved for fiction, NANP), epoch 2026-01-01, its clock starting there in UTC and MM INFORMATION carrying
    /// it, answer 3 s **\[S\]**, GPRS off.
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
            pdchs: 1,
            internet: Internet::Off,
            content: Content::Adapted,
            poc: false,
            relay: false,
            stream: false,
            services: false,
            broadcast: false,
            mail: false,
            sync: false,
            sync_by_pc: false,
            start: 9497 * 86400,
            start_given: false,
            zone_q: 0,
            dst: 0,
            time: true,
            settings: true,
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
