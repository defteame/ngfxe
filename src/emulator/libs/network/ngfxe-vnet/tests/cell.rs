// SPDX-License-Identifier: MPL-2.0

//! The network's device tests: the virtual cell driven through its radio boundary as a handset's layer 1 drives it,
//! each test ending with a `net` round trip. Expected values come from the specifications or a handset's recorded
//! frames; the codecs' cases are `ngfxe-gsm`'s unit tests.

#[path = "cell/beside.rs"]
mod beside;
#[path = "cell/broadcast.rs"]
mod broadcast;
#[path = "cell/calls.rs"]
mod calls;
#[path = "cell/clock.rs"]
mod clock;
#[path = "cell/comes.rs"]
mod comes;
#[path = "cell/gprs.rs"]
mod gprs;
#[path = "cell/mail.rs"]
mod mail;
#[path = "cell/messages.rs"]
mod messages;
#[path = "cell/mms.rs"]
mod mms;
#[path = "cell/options.rs"]
mod options;
#[path = "cell/position.rs"]
mod position;
#[path = "cell/registration.rs"]
mod registration;
#[path = "cell/second.rs"]
mod second;
#[path = "cell/service.rs"]
mod service;
#[path = "cell/services.rs"]
mod services;
#[path = "cell/settings.rs"]
mod settings;
#[path = "cell/state.rs"]
mod state;

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_emu_core::sms::PARTS_MAX;
use ngfxe_emu_core::surface::HostKind;
use ngfxe_emu_core::{Diag, Effects};
use ngfxe_gsm::csn1::CsnReader;
use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::rlcmac;
use ngfxe_gsm::sms;
use ngfxe_gsm::tdma;
use ngfxe_vnet::{
    AirL2, CALL_PAGE_TRIES, CallState, DlState, GmmState, HostEv, Lines, NetConfig, PAGE_TRIES, SC_RETRY_S, UmBlock,
    UmChan, Vnet, VnetCell,
};

/// Every device test ends here: `net` saved, loaded into a twin built the same way and saved again, byte for byte.
fn roundtrip(t: &mut T) {
    let mut twin = Vnet::new(&NetConfig::new(t.n.cell, 26_000_000));
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
}

/// The mobile's LAPDm state on one SAPI, enough for a text message.
#[derive(Clone)]
struct MsLink {
    vs: u8,
    vr: u8,
    rx: Vec<u8>,
    done: Option<Vec<u8>>,
}

impl MsLink {
    fn new() -> MsLink {
        MsLink {
            vs: 0,
            vr: 0,
            rx: Vec::new(),
            done: None,
        }
    }
}

/// The network under test and the handset's side of it.
struct T {
    n: Vnet,
    fx: Effects,
    vs: u8,
    vr: u8,
    ms: [MsLink; 2],
    ch: UmChan,
    tn: u8,
    sub: u8,
    pfn: u32,
}

impl T {
    fn fresh(c: Option<&VnetCell>) -> T {
        T::with(&NetConfig::new(c.copied().unwrap_or_default(), 26_000_000))
    }

    fn with(c: &NetConfig) -> T {
        T {
            n: Vnet::new(c),
            fx: Effects::default(),
            vs: 0,
            vr: 0,
            ms: [MsLink::new(), MsLink::new()],
            ch: UmChan::Sdcch,
            tn: 1,
            sub: 0,
            pfn: 0,
        }
    }

    /// A network that prints the host's lines ([`T::lines`]).
    fn telling() -> T {
        T::with(&NetConfig {
            lines: Lines {
                trace: false,
                host: true,
            },
            ..NetConfig::new(VnetCell::default(), 26_000_000)
        })
    }

    fn block(&self, chan: UmChan, tn: u8, sub: u8, fn_: u32) -> UmBlock {
        UmBlock {
            arfcn: self.n.cell.arfcn,
            tn,
            chan,
            sub,
            frame: fn_,
        }
    }

    fn dl(&mut self, chan: UmChan, tn: u8, sub: u8, fn_: u32, out: &mut [u8; 23]) -> bool {
        let b = self.block(chan, tn, sub, fn_);
        self.n.dl(&mut self.fx, &b, out)
    }

    fn ul(&mut self, chan: UmChan, tn: u8, sub: u8, fn_: u32, blk: &[u8; 23]) {
        let b = self.block(chan, tn, sub, fn_);
        self.n.ul(&mut self.fx, &b, blk);
    }

    fn rach(&mut self, arfcn: u16, fn_: u32, ra: u8) {
        self.n.rach(&mut self.fx, arfcn, fn_, ra);
    }

    // --- a mobile's side of the SDCCH, just enough to register ------------------------------------------------------

    fn ms_frame(&mut self, ctl: u8, info: &[u8], fn_: u32) {
        let mut f = [0x2Bu8; 23];
        f[0] = 0x01; // SAPI 0, command from MS
        f[1] = ctl;
        f[2] = ((info.len() as u8) << 2) | 0x01;
        f[3..3 + info.len()].copy_from_slice(info);
        self.ul(UmChan::Sdcch, 1, 0, fn_, &f);
    }

    /// Pulls downlink SDCCH blocks until an I frame arrives; acknowledges it with RR and returns its L3,
    /// reassembled across M-bit segments.
    fn ms_take_i(&mut self, fn_: &mut u32) -> Vec<u8> {
        let mut l3 = Vec::new();
        for _ in 0..40 {
            let mut b = [0u8; 23];
            *fn_ += 51;
            if !self.dl(UmChan::Sdcch, 1, 0, *fn_, &mut b) {
                return Vec::new();
            }
            if b[1] & 0x01 != 0 {
                continue; // not an I frame
            }
            assert_eq!((b[1] >> 1) & 7, self.vr, "N(S) = our V(R)");
            let len = usize::from(b[2] >> 2);
            l3.extend_from_slice(&b[3..3 + len]);
            self.vr = (self.vr + 1) & 7;
            let rr = (self.vr << 5) | 0x01;
            self.ms_frame(rr, &[], *fn_ + 15);
            if b[2] & 0x02 == 0 {
                return l3;
            }
        }
        Vec::new()
    }

    fn register_ms(&mut self, expect_auth: bool, good_sres: bool) {
        let mut b = [0u8; 23];
        // The access burst in frame 575 with RA 0x05 (location updating).
        self.rach(62, 575, 0x05);
        assert_eq!(self.n.n_assign, 1);
        // Not in a CCCH block before the BSC's delay (8 frames: 583) ...
        assert!(self.dl(UmChan::Ccch, 0, 2, 51 * 11 + 16, &mut b));
        assert_eq!(b[2], 0x21);
        // ... then in the next one.
        assert!(self.dl(UmChan::Ccch, 0, 3, 51 * 11 + 22, &mut b));
        assert!(b[0] == 0x2D && b[1] == 0x06 && b[2] == 0x3F);
        assert_eq!(b[4], 0x41); // SDCCH/8 sub 0, TN 1
        assert_eq!(b[5] >> 5, 5); // TSC = BCC
        assert_eq!((u32::from(b[5] & 3) << 8) | u32::from(b[6]), 62);
        assert_eq!(b[7], 0x05); // RA
        let (t1p, t3, t2) = (
            u32::from(b[8] >> 3),
            (u32::from(b[8] & 7) << 3) | u32::from(b[9] >> 5),
            u32::from(b[9] & 0x1F),
        );
        assert_eq!(tdma::fn_from_reduced(t1p, t3, t2, 600), 575);

        // SABM + LOCATION UPDATING REQUEST (IMSI 001010123456789).
        const LUR: [u8; 18] = [
            0x05, 0x08, 0x70, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x33, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 51 * 13;
        self.vs = 0;
        self.vr = 0;
        self.ms_frame(0x3F, &LUR, fn_ + 15);
        assert!(self.dl(UmChan::Sdcch, 1, 0, fn_ + 51, &mut b));
        fn_ += 51;
        assert_eq!(b[1], 0x73); // UA, F = 1
        assert_eq!(usize::from(b[2] >> 2), LUR.len());
        assert_eq!(b[3..3 + LUR.len()], LUR); // echoes the SABM

        if expect_auth {
            let l3 = self.ms_take_i(&mut fn_);
            assert!(l3.len() == 19 && l3[0] == 0x05 && l3[1] == 0x12); // AUTH REQ
            let resp = [0x05, 0x14, 0x5A, 0x5A, 0x5A, if good_sres { 0x5A } else { 0x00 }];
            let ctl = (self.vr << 5) | (self.vs << 1);
            self.ms_frame(ctl, &resp, fn_ + 15);
            self.vs = (self.vs + 1) & 7;
            if !good_sres {
                let l3 = self.ms_take_i(&mut fn_);
                assert!(l3.len() == 2 && l3[1] == 0x11); // AUTHENTICATION REJECT
                return;
            }
        }
        let l3 = self.ms_take_i(&mut fn_);
        assert!(l3.len() == 7 && l3[0] == 0x05 && l3[1] == 0x02); // LU ACCEPT
        assert!(l3[2] == 0x00 && l3[3] == 0xF1 && l3[4] == 0x10);
        let l3 = self.ms_take_i(&mut fn_); // MM INFORMATION
        // both names, "ngfxe" in 8 octets each, then the network's time: the zone (UTC), the universal time on the
        // epoch's day, 2026-01-01, with the zone, no daylight saving
        assert!(l3.len() == 31 && l3[0] == 0x05 && l3[1] == 0x32 && l3[2] == 0x43);
        assert_eq!(l3[18..20], [0x46, 0x00]);
        assert_eq!(l3[20..24], [0x47, 0x62, 0x10, 0x10]);
        assert_eq!(l3[27..31], [0x00, 0x49, 0x01, 0x00]);
        let mut name = [0u8; 40];
        let septets = u32::from(l3[3] - 1) * 8 / 7;
        ie::gsm7_unpack(&l3[5..], 0, septets, &mut name);
        assert!(cstr(&name).starts_with(b"ngfxe"));
        let l3 = self.ms_take_i(&mut fn_); // CHANNEL RELEASE
        assert!(l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D);
        assert!(self.n.sub.registered);
        assert_eq!(cstr(&self.n.sub.imsi), b"001010123456789");

        // DISC -> UA, and the subchannel is free again.
        self.ms_frame(0x53, &[], fn_ + 15);
        fn_ += 51;
        assert!(self.dl(UmChan::Sdcch, 1, 0, fn_, &mut b));
        assert_eq!(b[1], 0x73);
        assert!(!self.dl(UmChan::Sdcch, 1, 0, fn_ + 51, &mut b));
    }

    // --- a mobile's LAPDm on both SAPIs, for text messages and calls -------------------------------------------------

    fn ms_send(&mut self, sapi: u8, ctl: u8, info: &[u8], fn_: u32) {
        let mut f = [0x2Bu8; 23];
        f[0] = (sapi << 2) | 0x01; // a command from the MS
        f[1] = ctl;
        f[2] = ((info.len() as u8) << 2) | 0x01;
        f[3..3 + info.len()].copy_from_slice(info);
        let (ch, tn, sub) = (self.ch, self.tn, self.sub);
        self.ul(ch, tn, sub, fn_, &f);
    }

    fn ms_i(&mut self, sapi: u8, l3: &[u8], fn_: u32) {
        let m = usize::from(sapi != 0);
        let ctl = (self.ms[m].vr << 5) | (self.ms[m].vs << 1);
        self.ms_send(sapi, ctl, l3, fn_);
        self.ms[m].vs = (self.ms[m].vs + 1) & 7;
    }

    /// Pulls downlink blocks until a whole L3 message arrives on `sapi`, handling the rest as a mobile would; `Err(())`
    /// if the network's SABM for `sapi` came instead (answered with UA).
    fn ms_wait(&mut self, sapi: u8, fn_: &mut u32) -> Result<Vec<u8>, ()> {
        let me = usize::from(sapi != 0);
        if let Some(d) = self.ms[me].done.take() {
            return Ok(d);
        }
        for _ in 0..60 {
            let mut b = [0u8; 23];
            *fn_ += if self.ch == UmChan::Facch { 4 } else { 51 };
            let (ch, tn, sub) = (self.ch, self.tn, self.sub);
            if !self.dl(ch, tn, sub, *fn_, &mut b) {
                if self.ch == UmChan::Facch {
                    continue; // speech: no FACCH here
                }
                return Ok(Vec::new());
            }
            let s = (b[0] >> 2) & 7;
            let m = usize::from(s == 3);
            if b[1] & 0xEF == 0x2F {
                // SABM from the network
                self.ms[m] = MsLink::new();
                self.ms_send(s, 0x73, &[], *fn_ + 15); // UA, F = 1
                if s == sapi {
                    return Err(());
                }
                continue;
            }
            if b[1] & 0x01 != 0 {
                continue; // S or U frame: ignored
            }
            let len = usize::from(b[2] >> 2);
            self.ms[m].rx.extend_from_slice(&b[3..3 + len]);
            self.ms[m].vr = (self.ms[m].vr + 1) & 7;
            let rr = (self.ms[m].vr << 5) | 0x01;
            self.ms_send(s, rr, &[], *fn_ + 15);
            if b[2] & 0x02 != 0 {
                continue; // more segments
            }
            let msg = core::mem::take(&mut self.ms[m].rx);
            if s != sapi {
                self.ms[m].done = Some(msg); // the other link's: keep
                continue;
            }
            return Ok(msg);
        }
        Ok(Vec::new())
    }

    /// `ms` milliseconds go by; what is due then is done.
    fn waits(&mut self, ms: u64) {
        let _ = self.n.clock(self.n.now + ms * 26_000);
        self.n.cc_tick(&mut self.fx);
    }

    /// The access burst `ra` in frame `rach`, its grant, and the SABM carrying `l3`, answered by the UA that echoes
    /// it.
    fn ms_access(&mut self, ra: u8, rach: u32, l3: &[u8], fn_: &mut u32) {
        let mut b = [0u8; 23];
        self.rach(62, rach, ra);
        assert!(self.find_ia(ra, rach, &mut b), "granted");
        assert_eq!(b[4] & 0xC7, 0x41, "an SDCCH/8 on TN 1");
        self.ms = [MsLink::new(), MsLink::new()];
        self.ch = UmChan::Sdcch;
        self.tn = 1;
        self.sub = (b[4] >> 3) & 7;
        *fn_ = (rach / 51 + 6) * 51;
        self.ms_send(0, 0x3F, l3, *fn_ + 15);
        *fn_ += 51;
        assert!(self.dl(UmChan::Sdcch, 1, self.sub, *fn_, &mut b));
        assert!(b[1] == 0x73 && b[3..3 + l3.len()] == *l3);
    }

    /// The phone starts anew without a word on any channel it was on, and registers (access in frame `rach`): its
    /// LOCATION UPDATING REQUEST, the network's ACCEPT, MM INFORMATION and CHANNEL RELEASE, and the MS's DISC.
    fn ms_restarts(&mut self, rach: u32) {
        const LUR: [u8; 18] = [
            0x05, 0x08, 0x70, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x33, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 0;
        self.ms_access(0x05, rach, &LUR, &mut fn_);
        for mt in [0x02, 0x32, 0x0D] {
            let l3 = self.ms_wait(0, &mut fn_).unwrap();
            assert_eq!(l3[1], mt, "{l3:02X?}");
        }
        self.ms_send(0, 0x53, &[], fn_ + 15);
        let mut b = [0u8; 23];
        for _ in 0..3 {
            fn_ += 51;
            self.dl(UmChan::Sdcch, 1, self.sub, fn_, &mut b);
        }
    }

    /// The IMMEDIATE ASSIGNMENT for access burst `ra` in frame `rach`, on the CCCH within five multiframes.
    fn find_ia(&mut self, ra: u8, rach: u32, b: &mut [u8; 23]) -> bool {
        const START: [u32; 9] = [6, 12, 16, 22, 26, 32, 36, 42, 46];
        let mut f = rach - rach % 51 + 51;
        while f < rach + 5 * 51 {
            for (k, s) in START.iter().enumerate() {
                if self.dl(UmChan::Ccch, 0, k as u8, f + s, b) && b[2] == 0x3F && b[7] == ra {
                    return true;
                }
            }
            f += 51;
        }
        false
    }

    /// Takes the ASSIGNMENT COMMAND on the SDCCH, moves to the TCH/F it names and reports completion there: SABM (no
    /// information) on the FACCH, its UA, then ASSIGNMENT COMPLETE. The SDCCH is given back.
    fn ms_assignment(&mut self, fn_: &mut u32) {
        let mut b = [0u8; 23];
        let l3 = self.ms_wait(0, fn_).unwrap();
        assert!(l3[0] == 0x06 && l3[1] == 0x2E);
        assert_eq!(l3[2], 0x0A); // TCH/F + ACCHs, TN 2
        assert_eq!(l3[5], 0x05); // power level 5
        // speech: FR version 1 in HLE mode, or the version LLE mode's codec sets (version 3 with a one-mode MultiRate
        // configuration)
        assert!(l3[6] == 0x63 && l3[7] == self.n.codec.channel_mode());
        if let Some(set) = self.n.codec.amr_set() {
            assert_eq!(l3[8..], [0x03, 0x02, 0x20, set]);
        } else {
            assert_eq!(l3.len(), 8);
        }
        self.ms = [MsLink::new(), MsLink::new()];
        self.ch = UmChan::Facch;
        self.tn = 2;
        *fn_ = (*fn_ / 26 + 1) * 26; // a block boundary
        self.ms_send(0, 0x3F, &[], *fn_);
        let mut ua = false;
        for _ in 0..12 {
            if ua {
                break;
            }
            *fn_ += 4;
            ua = self.dl(UmChan::Facch, 2, 0, *fn_, &mut b) && b[1] == 0x73;
        }
        assert!(ua);
        self.ms_i(0, &[0x06, 0x29, 0x00], *fn_);
        // The SDCCH is gone; the call is on the TCH/F.
        assert!(!self.dl(UmChan::Sdcch, 1, 0, 51 * 200 + 3, &mut b));
        assert_eq!(self.n.n_tch_assign, 1);
    }

    /// One radio block period of the PDCH on TN 3: the MS's uplink block `up`, if any, then the downlink block. A
    /// `twin` is fed the same and must send the same block.
    fn pdch_period(&mut self, twin: Option<(&mut Vnet, &mut Effects)>, up: Option<&[u8; 23]>) -> [u8; 23] {
        let (blk, first) = loop {
            self.pfn += 1;
            if let Some(x) = tdma::pdch_block_end(self.pfn) {
                break x;
            }
        };
        if let Some(u) = up {
            self.ul(UmChan::Pdch, 3, blk, first, u);
        }
        let mut down = [0u8; 23];
        assert!(self.dl(UmChan::Pdch, 3, blk, first, &mut down));
        if let Some((tw, fx)) = twin {
            let pb = UmBlock {
                arfcn: tw.cell.arfcn,
                tn: 3,
                chan: UmChan::Pdch,
                sub: blk,
                frame: first,
            };
            let mut x = [0u8; 23];
            if let Some(u) = up {
                tw.ul(fx, &pb, u);
            }
            assert!(tw.dl(fx, &pb, &mut x) && x == down);
        }
        down
    }
}

fn a3a8_5a(_: &[u8; 16], sres: &mut [u8; 4], kc: &mut [u8; 8]) {
    sres.fill(0x5A);
    kc.fill(0x5A);
}

/// A handset's recorded frames (the development target's build): the ATTACH REQUEST's three uplink RLC data blocks
/// (TFI 3, CS-1, the TLLI in each), then its answers to polls (`PCA`, `PDAN`).
const UL_BLK: [[u8; 23]; 3] = [
    [
        0x08, 0x07, 0x01, 0x7C, 0x00, 0x00, 0x08, 0x01, 0xC0, 0x01, 0x08, 0x01, 0x02, 0xE5, 0x40, 0x71, 0x07, 0x02,
        0x08, 0x09, 0x10, 0x10, 0x10,
    ],
    [
        0x04, 0x07, 0x03, 0x7C, 0x00, 0x00, 0x08, 0x32, 0x54, 0x76, 0x98, 0x00, 0xF0, 0x00, 0x00, 0xFF, 0x00, 0x0B,
        0x15, 0xF3, 0x82, 0x33, 0x4C,
    ],
    [
        0x00, 0x07, 0x04, 0x2D, 0x7C, 0x00, 0x00, 0x08, 0x22, 0x32, 0x26, 0x44, 0xA1, 0x90, 0x17, 0x16, 0xC4, 0x60,
        0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    ],
];
const PCA: [u8; 23] = [
    0x40, 0x05, 0xF0, 0x00, 0x00, 0x23, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];
const PDAN: [u8; 23] = [
    0x40, 0x08, 0x30, 0x5F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xE0, 0x00, 0x00, 0x13, 0x2B, 0x2B, 0x2B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];

impl T {
    /// Takes one message on a new connection (access in frame `rach` with a PAGING RESPONSE) and returns its TPDU
    /// after the CP and RP acknowledgements, the CHANNEL RELEASE and the MS's DISC.
    fn ms_take_sms(&mut self, rach: u32) -> Vec<u8> {
        self.ms_answer_sms(rach, None)
    }

    /// [`T::ms_take_sms`], or the message refused: an RP-ERROR with `cause` for the RP-ACK.
    fn ms_answer_sms(&mut self, rach: u32, cause: Option<u8>) -> Vec<u8> {
        let mut fn_ = self.ms_sms_connect(rach);
        let tpdu = self.ms_sms_one(&mut fn_, 0, cause);
        self.ms_sms_release(&mut fn_);
        tpdu
    }

    /// Takes `n` messages on one connection (access in frame `rach` with a PAGING RESPONSE), each on the network's next
    /// transaction (24.011 s5.4), then the CHANNEL RELEASE and the MS's DISC; returns their TPDUs.
    fn ms_take_batch(&mut self, rach: u32, n: u8) -> Vec<Vec<u8>> {
        let mut fn_ = self.ms_sms_connect(rach);
        let tpdus = (0..n).map(|ti| self.ms_sms_one(&mut fn_, ti, None)).collect();
        self.ms_sms_release(&mut fn_);
        tpdus
    }

    /// The access in frame `rach` with a PAGING RESPONSE and the network's SABM on SAPI 3; the frame reached.
    fn ms_sms_connect(&mut self, rach: u32) -> u32 {
        const PR: [u8; 16] = [
            0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 0;
        self.ms_access(0x80, rach, &PR, &mut fn_);
        assert_eq!(self.ms_wait(3, &mut fn_), Err(()), "the network's SABM on SAPI 3");
        fn_
    }

    /// One message on the connection, on the network's transaction `ti`: its CP-DATA (RP-DATA), the MS's CP-ACK and
    /// RP-ACK (or RP-ERROR with `cause`), the network's CP-ACK; returns its TPDU.
    fn ms_sms_one(&mut self, fn_: &mut u32, ti: u8, cause: Option<u8>) -> Vec<u8> {
        let l3 = self.ms_wait(3, fn_).unwrap();
        assert!(
            l3.len() > 5 && l3[0] == (ti << 4) | 0x09 && l3[1] == 0x01 && l3[3] == 0x01,
            "CP-DATA (RP-DATA n->ms) on transaction {ti}: {l3:02X?}"
        );
        let oa = usize::from(l3[5]) + 1;
        let tpdu = l3[5 + oa + 2..].to_vec();
        let me = 0x89 | (ti << 4); // the MS answers with the flag set
        self.ms_i(3, &[me, 0x04], *fn_ + 15);
        *fn_ += 51;
        match cause {
            None => self.ms_i(3, &[me, 0x01, 0x02, 0x02, l3[4]], *fn_ + 15),
            Some(c) => self.ms_i(3, &[me, 0x01, 0x04, 0x04, l3[4], 0x01, c], *fn_ + 15),
        }
        assert_eq!(self.ms_wait(3, fn_).unwrap(), [(ti << 4) | 0x09, 0x04]); // CP-ACK
        tpdu
    }

    /// Sends the SMS-SUBMIT `tpdu` through the service centre +15550100 on a new connection (access in frame `rach`
    /// with a CM SERVICE REQUEST), as one RP-DATA over as many segments as it takes.
    fn ms_send_sms(&mut self, rach: u32, tpdu: &[u8]) {
        let mut m = vec![0x09, 0x01, tpdu.len() as u8 + 10]; // CP-DATA, TI 0
        m.extend_from_slice(&[0x00, 0x2A, 0x00, 0x05, 0x91, 0x51, 0x55, 0x10, 0x00]); // RP-DATA, MR 0x2A
        m.push(tpdu.len() as u8);
        m.extend_from_slice(tpdu);
        self.ms_sends_rp(rach, &m);
    }

    /// The phone says that it has room for messages again (24.011 s7.3.2): RP-SMMA, MR 0x2A, as [`T::ms_send_sms`]
    /// sends its text.
    fn ms_says_room(&mut self, rach: u32) {
        self.ms_sends_rp(rach, &[0x09, 0x01, 0x02, 0x06, 0x2A]);
    }

    /// The CP-DATA `m` with an RP message of reference 0x2A, on a new connection, and its RP-ACK.
    fn ms_sends_rp(&mut self, rach: u32, m: &[u8]) {
        const CSR: [u8; 16] = [
            0x05, 0x24, 0x74, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 0;
        self.ms_access(0xE0, rach, &CSR, &mut fn_);
        assert_eq!(self.ms_wait(0, &mut fn_).unwrap(), [0x05, 0x21]); // CM SERVICE ACCEPT
        let mut b = [0u8; 23];
        self.ms_send(3, 0x3F, &[], fn_ + 15);
        fn_ += 51;
        assert!(self.dl(UmChan::Sdcch, 1, 0, fn_, &mut b));
        assert!(b[0] == 0x0D && b[1] == 0x73); // UA on SAPI 3
        self.ms[1] = MsLink::new();
        let last = m.len().div_ceil(20) - 1;
        for (i, part) in m.chunks(20).enumerate() {
            let mut f = [0x2Bu8; 23];
            f[0] = 0x0D;
            f[1] = (self.ms[1].vr << 5) | (self.ms[1].vs << 1);
            f[2] = ((part.len() as u8) << 2) | if i < last { 0x02 } else { 0 } | 0x01;
            f[3..3 + part.len()].copy_from_slice(part);
            self.ul(UmChan::Sdcch, 1, 0, fn_ + 15, &f);
            self.ms[1].vs = (self.ms[1].vs + 1) & 7;
            fn_ += 51;
        }
        assert_eq!(self.ms_wait(3, &mut fn_).unwrap(), [0x89, 0x04]); // CP-ACK
        assert_eq!(self.ms_wait(3, &mut fn_).unwrap(), [0x89, 0x01, 2, 0x03, 0x2A]); // the service centre's RP-ACK
        self.ms_i(3, &[0x09, 0x04], fn_ + 15);
        self.ms_sms_release(&mut fn_);
    }

    /// The CHANNEL RELEASE, the MS's DISC, and the channel free again.
    fn ms_sms_release(&mut self, fn_: &mut u32) {
        let l3 = self.ms_wait(0, fn_).unwrap();
        assert!(
            l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D,
            "CHANNEL RELEASE: {l3:02X?}"
        );
        self.ms_send(0, 0x53, &[], *fn_ + 15); // DISC
        let mut b = [0u8; 23];
        for _ in 0..30 {
            *fn_ += 51;
            self.dl(UmChan::Sdcch, 1, 0, *fn_, &mut b);
        }
        assert!(!self.n.ded[0].active, "the channel is free again");
    }

    /// The lines the network printed since the last call; none but with [`Lines`] on.
    fn lines(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        self.fx.drain_diags(|d| {
            if let Diag::Line { text, .. } = d {
                lines.push(text);
            }
        });
        lines
    }
}
