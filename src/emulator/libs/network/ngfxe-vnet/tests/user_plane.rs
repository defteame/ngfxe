// SPDX-License-Identifier: MPL-2.0

//! The GPRS user plane against a scripted handset on the radio boundary: PDP context activation, a DNS query through
//! SNDCP and the GGSN, downlink TBFs on the PACCH or the CCCH, two-phase access, `net.ip` saved mid-flow, and the
//! downlink's acknowledged mode.

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::net_options::Internet;
use ngfxe_emu_core::surface::HostKind;
use ngfxe_emu_core::sync::SyncStage;
use ngfxe_gsm::sndcp::{self, UnitHeader};
use ngfxe_gsm::{llc, tdma};
use ngfxe_um::Cs;
use ngfxe_vnet::{AirL2, HostEv, NetConfig, UmBlock, UmChan, Vnet, VnetCell};

const HZ: u64 = 26_000_000;
/// Ticks a TDMA frame.
const TPF: u64 = 120_000;
/// RH-20 04.08's request.
const ACTIVATE: [u8; 42] = [
    0x0A, 0x41, 0x05, 0x03, 0x03, 0x00, 0x00, 0x1F, 0x02, 0x01, 0x21, 0x27, 0x1D, 0x80, 0xC0, 0x23, 0x06, 0x01, 0x01,
    0x00, 0x06, 0x00, 0x00, 0x80, 0x21, 0x10, 0x01, 0x01, 0x00, 0x10, 0x81, 0x06, 0x00, 0x00, 0x00, 0x00, 0x83, 0x06,
    0x00, 0x00, 0x00, 0x00,
];
/// The handset's PACKET CONTROL ACKNOWLEDGEMENT.
const PCA: [u8; 23] = [
    0x40, 0x05, 0xF0, 0x00, 0x00, 0x23, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];
/// A DNS query for `home.operator` from 10.64.1.5:1025, shaped like the handset's.
fn dns_query() -> Vec<u8> {
    let mut q = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    q.extend_from_slice(b"\x04home\x08operator\x00\x00\x01\x00\x01");
    let e = ngfxe_ipnet::wire::Ends {
        src: [10, 64, 1, 5],
        dst: [10, 64, 0, 1],
        src_port: 1025,
        dst_port: 53,
    };
    ngfxe_ipnet::wire::udp_packet(&e, 1, &q)
}

/// The scripted handset and the network it camps on.
struct Ms {
    n: Vnet,
    fx: Effects,
    fn_: u32,
    vu: [u16; 16],
    /// Downlink LLC frames reassembled.
    frames: Vec<Vec<u8>>,
    part: Vec<u8>,
    /// The other PDCHs' blocks of the last [`Ms::pdch`], each with its timeslot.
    more: Vec<(u8, [u8; 23])>,
}

impl Ms {
    fn new() -> Ms {
        Ms::on(Internet::Operator)
    }

    /// On a GPRS cell with the internet option `internet`.
    fn on(internet: Internet) -> Ms {
        let c = VnetCell {
            gprs: true,
            internet,
            ..VnetCell::default()
        };
        Ms::in_cell(c)
    }

    /// In the cell `c`, registered.
    fn in_cell(c: VnetCell) -> Ms {
        let mut n = Vnet::new(&NetConfig::new(c, HZ));
        n.sub.registered = true;
        n.sub.imsi[..15].copy_from_slice(b"001010123456789");
        n.gprs.sgsn.tlli = 0xC000_0001;
        Ms {
            n,
            fx: Effects::default(),
            fn_: 1000,
            vu: [0; 16],
            frames: Vec::new(),
            part: Vec::new(),
            more: Vec::new(),
        }
    }

    fn block(&self, chan: UmChan, tn: u8, sub: u8, frame: u32) -> UmBlock {
        UmBlock {
            arfcn: 62,
            tn,
            chan,
            sub,
            frame,
        }
    }

    /// Advances one frame and runs the pump; returns the CCCH's IMMEDIATE ASSIGNMENT (off the PDCH) or the PDCH block
    /// (with `pdch`, `up` sent in it) ending in this frame.
    fn frame(&mut self, pdch: bool, up: Option<&[u8; 23]>) -> (Option<[u8; 23]>, Option<[u8; 23]>) {
        self.fn_ = tdma::fn_add(self.fn_, 1);
        let f = self.fn_;
        let _ = self.n.clock(u64::from(f) * TPF);
        let mut ccch = None;
        if !pdch && let (tdma::Mf51Slot::Ccch, blk, 3) = tdma::mf51_v_slot(f) {
            let first = tdma::fn_add(f, -3);
            let mut l2 = [0u8; 23];
            let b = self.block(UmChan::Ccch, 0, blk, first);
            if self.n.dl(&mut self.fx, &b, &mut l2) && l2[1] == 0x06 && l2[2] == 0x3F {
                ccch = Some(l2);
            }
        }
        let mut pd = None;
        if pdch && let Some((blk, first)) = tdma::pdch_block_end(f) {
            let main = self.n.cell.pdch_tn;
            let b = self.block(UmChan::Pdch, main, blk, first);
            if let Some(u) = up {
                self.n.ul(&mut self.fx, &b, u);
            }
            self.more.clear();
            let mask = self.n.cell.pdch_mask();
            for tn in (0..8).filter(|tn| mask >> tn & 1 != 0) {
                let mut l2 = [0u8; 23];
                let b = self.block(UmChan::Pdch, tn, blk, first);
                assert!(self.n.dl(&mut self.fx, &b, &mut l2));
                if tn == main {
                    pd = Some(l2);
                } else {
                    self.more.push((tn, l2));
                }
            }
        }
        self.n.pump(&mut self.fx, u64::from(f) * TPF);
        (ccch, pd)
    }

    /// Runs to the next PDCH block, sending `up` in it; returns the network's block.
    fn pdch(&mut self, up: Option<&[u8; 23]>) -> [u8; 23] {
        loop {
            if let (_, Some(d)) = self.frame(true, up) {
                return d;
            }
        }
    }

    /// An LLC UI frame on `sapi` with `info`, as the handset sends it.
    fn llc(&mut self, sapi: u8, info: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; info.len() + 6];
        let nu = self.vu[usize::from(sapi)];
        self.vu[usize::from(sapi)] = (nu + 1) & 0x1FF;
        let n = llc::ui(&mut f, sapi, nu, info) as usize;
        f.truncate(n);
        f[0] &= !0x40; // C/R 0: from the MS
        let fcs = llc::fcs(&f[..n - 3]);
        f[n - 3] = fcs as u8;
        f[n - 2] = (fcs >> 8) as u8;
        f[n - 1] = (fcs >> 16) as u8;
        f
    }

    /// An LLC frame's uplink RLC data blocks (TFI 3, CS-1): the TLLI in each when `tlli`, a length indicator on the
    /// last unless the frame fills it exactly (44.060 §10.4.14), CV down to 0.
    fn ul_blocks(frame: &[u8], tlli: Option<u32>) -> Vec<[u8; 23]> {
        let room = if tlli.is_some() { 16 } else { 20 };
        let mut out = Vec::new();
        let mut at = 0usize;
        let total = frame.len().div_ceil(room).max(1);
        let mut bsn = 0u8;
        while at < frame.len() {
            let left = frame.len() - at;
            let cv = (total - 1 - out.len()).min(15) as u8;
            let mut b = [0x2Bu8; 23];
            b[0] = cv << 2;
            b[1] = (3 << 1) | u8::from(tlli.is_some());
            let mut k = 3usize;
            let exact = left == room;
            let last = left <= room;
            if last && !exact {
                b[2] = bsn << 1; // E 0: a length indicator follows
                b[3] = ((left as u8) << 2) | 0x01;
                k = 4;
            } else {
                b[2] = (bsn << 1) | 1;
            }
            if let Some(t) = tlli {
                b[k..k + 4].copy_from_slice(&t.to_be_bytes());
                k += 4;
            }
            let n = left.min(23 - k);
            b[k..k + n].copy_from_slice(&frame[at..at + n]);
            at += n;
            bsn += 1;
            out.push(b);
        }
        out
    }

    /// Sends `frame` by one-phase access, through to the TBF's PACKET CONTROL ACKNOWLEDGEMENT.
    fn send_one_phase(&mut self, frame: &[u8]) {
        self.access();
        for b in Ms::ul_blocks(frame, Some(0xC000_0001)) {
            let _ = self.pdch(Some(&b));
        }
        self.finish_uplink();
    }

    /// A one-phase packet access: the burst, then the CCCH until its IMMEDIATE ASSIGNMENT.
    fn access(&mut self) {
        self.n.rach(&mut self.fx, 62, self.fn_, 0x78);
        for _ in 0..200 {
            if let (Some(ia), _) = self.frame(false, None)
                && ia[3] >> 4 == 1
            {
                return;
            }
        }
        panic!("no IMMEDIATE ASSIGNMENT for the access");
    }

    /// Answers the final PACKET UPLINK ACK/NACK's poll; takes the downlink data meanwhile.
    fn finish_uplink(&mut self) {
        let mut up = None;
        for _ in 0..40 {
            let d = self.pdch(up.as_ref());
            up = None;
            self.take(&d, &mut up);
            if d[0] >> 6 == 1 && d[1] >> 2 == 0x09 && d[0] & 0x08 != 0 {
                up = Some(PCA); // the final ack, polled
            }
            if !self.n.gprs.ul.active && up.is_none() {
                return;
            }
        }
        panic!("the uplink TBF did not end");
    }

    /// A downlink block: data taken into LLC frames; a poll answered with a PACKET DOWNLINK ACK/NACK (final with FBI).
    fn take(&mut self, d: &[u8; 23], up: &mut Option<[u8; 23]>) {
        if d[0] >> 6 != 0 {
            return;
        }
        let fbi = d[1] & 1 != 0;
        let mut k = 3usize;
        let mut lis = Vec::new();
        if d[2] & 1 == 0 {
            loop {
                let x = d[k];
                k += 1;
                lis.push(usize::from(x >> 2));
                if x & 1 != 0 {
                    break;
                }
            }
        }
        for li in lis {
            self.part.extend_from_slice(&d[k..k + li]);
            k += li;
            self.frames.push(std::mem::take(&mut self.part));
        }
        if d[2] & 1 != 0 {
            self.part.extend_from_slice(&d[3..]);
        }
        if d[0] & 0x08 != 0 {
            *up = Some(pdan(fbi, ((d[2] >> 1) + 1) & 0x7F, u64::MAX)); // every block up to the polled one taken
        }
    }

    /// Takes `k` PDCH blocks, answering polls.
    fn listen(&mut self, k: usize) {
        let mut up = None;
        for _ in 0..k {
            let d = self.pdch(up.as_ref());
            up = None;
            self.take(&d, &mut up);
        }
    }

    /// Takes PDCH blocks, answering polls, until the downlink TBF ends after its delayed release; then waits on the
    /// CCCH until the network may assign the TBF's TFI again (its T3193, past the handset's T3192).
    fn listen_out(&mut self) {
        let mut up = None;
        for _ in 0..300 {
            let d = self.pdch(up.as_ref());
            up = None;
            self.take(&d, &mut up);
            if self.n.gprs.dl.state == ngfxe_vnet::DlState::None && up.is_none() {
                let t3193 = ngfxe_vnet::gprs::dlassign::T3192_GUARD_MS * HZ / 1_000 / TPF;
                for _ in 0..=t3193 {
                    let _ = self.frame(false, None);
                }
                return;
            }
        }
        panic!("the downlink TBF did not end");
    }

    /// Runs up to `frames` frames on the CCCH; returns the first IMMEDIATE ASSIGNMENT.
    fn wait_ccch_assignment(&mut self, frames: usize) -> Option<[u8; 23]> {
        for _ in 0..frames {
            if let (Some(ia), _) = self.frame(false, None) {
                return Some(ia);
            }
        }
        None
    }

    /// The SNDCP N-PDUs taken on SAPI 3; frames failing their FCS (the delayed release's UI Dummy commands) are
    /// discarded, as LLC does (44.064).
    fn npdus(&mut self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for f in std::mem::take(&mut self.frames) {
            let Some(u) = llc::parse_ui(&f) else {
                assert_eq!(f.len(), 6, "only a UI Dummy fails its FCS: {f:02X?}");
                continue;
            };
            if u.sapi != 3 {
                continue;
            }
            let h = sndcp::parse_unitdata(u.info).expect("an SN-UNITDATA PDU");
            assert!(h.first && !h.more && h.nsapi == 5);
            out.push(u.info[h.data_at..].to_vec());
        }
        out
    }
}

/// A PACKET DOWNLINK ACK/NACK for downlink TFI 1: final ack indicator `fin`, starting sequence number `ssn`, received
/// block bitmap `rbb` (44.060 §12.3: bit `n - 1` is block `SSN - n`), no channel request.
fn pdan(fin: bool, ssn: u8, rbb: u64) -> [u8; 23] {
    let mut p = [0x2Bu8; 23];
    p[..15].copy_from_slice(&[
        0x40, 0x08, 0x20, 0x5F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xE0, 0x00, 0x00, 0x13,
    ]);
    let mut put = |at: usize, n: usize, v: u64| {
        for i in 0..n {
            let bit = 8 + at + i; // past the MAC header
            let m = 0x80u8 >> (bit % 8);
            if (v >> (n - 1 - i)) & 1 != 0 {
                p[bit / 8] |= m;
            } else {
                p[bit / 8] &= !m;
            }
        }
    };
    put(11, 1, u64::from(fin));
    put(12, 7, u64::from(ssn));
    put(19, 64, rbb);
    p
}

/// The handset's RLC receiver for one downlink TBF: blocks taken, by BSN.
#[derive(Default)]
struct Rx {
    got: std::collections::BTreeMap<u8, [u8; 23]>,
}

impl Rx {
    /// Takes a data block and answers its poll: V(R) one past the highest BSN, 0 in the bitmap for each block missing,
    /// final once the block with FBI and every block before it are in.
    fn take(&mut self, d: &[u8; 23], up: &mut Option<[u8; 23]>) {
        self.got.insert(d[2] >> 1, *d);
        if d[0] & 0x08 == 0 {
            return;
        }
        let vr = self.got.keys().max().map_or(0, |b| b + 1);
        let mut rbb = 0u64;
        for n in 1..=64u8 {
            let bsn = vr.wrapping_sub(n);
            if bsn >= vr || self.got.contains_key(&bsn) {
                rbb |= 1 << (n - 1); // before the TBF, or taken
            }
        }
        let whole = self.got.len() == usize::from(vr);
        let fin = whole && self.got.values().any(|b| b[1] & 1 != 0);
        *up = Some(pdan(fin, vr, rbb));
    }
}

fn sn_unitdata(npdu: u16, p: &[u8]) -> Vec<u8> {
    let h = UnitHeader {
        first: true,
        nsapi: 5,
        npdu,
        ..UnitHeader::default()
    };
    let mut o = vec![0u8; 4];
    let n = sndcp::write_unitdata(&h, &mut o);
    o.truncate(n);
    o.extend_from_slice(p);
    o
}

#[test]
fn the_context_and_a_name_through_the_user_plane() {
    let mut ms = Ms::new();
    // 42 octets of L3 make a 48-octet LLC frame: three blocks of exactly 16, no length indicator
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    assert_eq!(f.len(), 48);
    ms.send_one_phase(&f);
    assert_eq!(
        ms.n.user_plane.sm.n_activate, 1,
        "the frame that fills its final block ends there"
    );
    ms.listen(30); // the accept's downlink TBF
    let p = ms.n.user_plane.sm.active(5).expect("NSAPI 5 active");
    assert_eq!((p.addr, p.sapi), ([10, 64, 1, 5], 3));
    // its accept went on the uplink TBF's PACCH
    let accept: Vec<_> = ms
        .frames
        .drain(..)
        .filter_map(|f| llc::parse_ui(&f).map(|u| u.info.to_vec()))
        .collect();
    assert_eq!(&accept[0][..3], &[0x8A, 0x42, 0x03]);

    // T3192 and the guard pass on the CCCH; the DNS query goes up in a new TBF
    for _ in 0..200 {
        let _ = ms.frame(false, None);
    }
    let q = sn_unitdata(0, &dns_query());
    let f = ms.llc(3, &q);
    ms.access();
    for b in Ms::ul_blocks(&f, Some(0xC000_0001)) {
        let _ = ms.pdch(Some(&b));
    }
    // the answer goes on a downlink TBF assigned on the uplink TBF's PACCH
    ms.finish_uplink();
    assert_eq!(ms.n.user_plane.ip.n_dns, 1);
    ms.listen(30);
    let got = ms.npdus();
    let answer = if got.is_empty() {
        // too late for the PACCH: the CCCH assigns it in the handset's paging block
        for _ in 0..200 {
            let _ = ms.frame(false, None);
        }
        let ia = ms.wait_ccch_assignment(2000).expect("a downlink TBF on the CCCH");
        assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
        ms.listen(40);
        ms.npdus()
    } else {
        got
    };
    let ip = ngfxe_ipnet::wire::parse_ipv4(&answer[0]).unwrap();
    let u = ngfxe_ipnet::wire::parse_udp(&ip).unwrap();
    assert_eq!(
        &u.data[u.data.len() - 4..],
        &[10, 64, 0, 1],
        "home.operator is the gateway"
    );
    assert_eq!(u.data[3] & 0x80, 0x80, "recursion available");

    // net.ip round-trips mid-flow, byte for byte
    let a = ngfxe_emu_state::save(ngfxe_vnet::gprs::user::SECTION.name, &mut *ms.n.user_plane).unwrap();
    let mut twin = Ms::new();
    ngfxe_emu_state::load(ngfxe_vnet::gprs::user::SECTION.name, &mut *twin.n.user_plane, &a)
        .unwrap_or_else(|e| panic!("{}", e.why));
    assert_eq!(
        ngfxe_emu_state::save(ngfxe_vnet::gprs::user::SECTION.name, &mut *twin.n.user_plane).unwrap(),
        a
    );
}

/// A text message over GPRS is refused at once, each time it comes (24.011 §6.3.1), so that the handset sends it on a
/// dedicated channel; the handset's acknowledgement of the refusal ends the transaction. Its word that it has room for
/// messages again is taken (§7.3.2).
#[test]
fn a_text_message_over_gprs_is_refused_at_once() {
    // CP-DATA on the handset's transactions 3 and 4: RP-DATA (reference 1) with an SMS-SUBMIT of "Gm" to 5551234, and
    // RP-SMMA (reference 2)
    let submit = [
        0x39, 0x01, 0x18, 0x00, 0x01, 0x00, 0x05, 0x91, 0x51, 0x55, 0x10, 0x00, 0x0E, 0x11, 0x00, 0x07, 0x81, 0x55,
        0x15, 0x32, 0xF4, 0x00, 0x00, 0xA7, 0x02, 0xC7, 0x36,
    ];
    let room_again = [0x49, 0x01, 0x02, 0x06, 0x02];
    // CP-ACK, then CP-DATA: RP-ERROR with the message's reference, cause 69, or RP-ACK with it
    let refused = |head: u8, reference: u8| vec![vec![head, 0x04], vec![head, 0x01, 0x04, 0x05, reference, 0x01, 69]];
    let taken = vec![vec![0xC9, 0x04], vec![0xC9, 0x01, 0x02, 0x03, 2]];

    let mut ms = Ms::new();
    let mut say = |l3: &[u8]| {
        let f = ms.llc(llc::SAPI_SMS, l3);
        ms.send_one_phase(&f);
        ms.listen_out();
        let sms = |f: &Vec<u8>| {
            llc::parse_ui(f)
                .filter(|u| u.sapi == llc::SAPI_SMS)
                .map(|u| u.info.to_vec())
        };
        let got: Vec<_> = ms.frames.drain(..).filter_map(|f| sms(&f)).collect();
        (got, ms.n.n_sms_mo)
    };
    for _ in 0..2 {
        assert_eq!(
            say(&submit),
            (refused(0xB9, 1), 0),
            "and again when the handset repeats it"
        );
    }
    assert_eq!(say(&room_again), (taken, 0));
}

/// What needs no answer on the text messages' SAPI gets none: an acknowledgement, an error, another protocol, a
/// transaction of the network's, a message cut short.
#[test]
fn only_a_text_message_is_refused_over_gprs() {
    let quiet: [&[u8]; 7] = [
        &[0x39, 0x04],
        &[0x39, 0x10, 97],
        &[0x38, 0x01, 0x02, 0x06, 0x02],
        &[0xB9, 0x01, 0x02, 0x06, 0x02],
        &[0x39, 0x01, 0x02, 0x02, 0x01],
        &[0x39, 0x01, 0x02, 0x00],
        &[0x39],
    ];
    let mut ms = Ms::new();
    for l3 in quiet {
        let f = ms.llc(llc::SAPI_SMS, l3);
        ms.send_one_phase(&f);
        assert_eq!(ms.n.gprs.sgsn.n_llc_dl, 0, "{l3:02X?}");
    }
    assert_eq!((ms.n.gprs.sgsn.n_llc_ul, ms.n.gprs.sgsn.n_llc_bad), (7, 0));
}

/// A handset that deactivates its context, or leaves GPRS, has stopped the synchronisation it was in the middle of.
#[test]
fn a_handset_that_hangs_up_ends_its_synchronisation() {
    // DEACTIVATE PDP CONTEXT REQUEST, regular deactivation; DETACH REQUEST, power switched off
    for (what, l3) in [("deactivated", [0x0A, 0x46, 36]), ("detached", [0x08, 0x05, 0x09])] {
        let mut ms = Ms::in_cell(VnetCell {
            gprs: true,
            internet: Internet::Operator,
            sync: true,
            ..VnetCell::default()
        });
        let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
        ms.send_one_phase(&f);
        ms.listen(30);
        let sync = ms.n.user_plane.ip.sync_mut().expect("sync=on");
        sync.service.session.messages = 1;
        assert_eq!(sync.stage(), SyncStage::Running);
        let f = ms.llc(llc::SAPI_GMM, &l3);
        ms.send_one_phase(&f);
        let told = ms.n.sync_report().map(|r| r.stage);
        assert_eq!(told, Some(SyncStage::Ended), "{what}");
    }
}

/// A time the host gives while the phone has a data connection goes to it there, as GMM INFORMATION (24.008 §9.4.19), with
/// no page. Once the connection has ended it is paged for the next one.
#[test]
fn the_time_goes_on_the_data_connection() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen(30);
    ms.frames.clear();
    for _ in 0..200 {
        let _ = ms.frame(false, None);
    }
    ms.n.sub.registered = true;
    let gives = |ms: &mut Ms| {
        let at = ms.n.now;
        let kind = HostKind::Time {
            seconds: 857_451_967, // 2027-03-04 05:06:07 UTC
            zone_q: 8,
            dst: 0,
            page: true,
        };
        ms.n.host_add(&HostEv {
            at,
            kind,
            ..HostEv::default()
        })
        .unwrap();
        ms.n.pump(&mut ms.fx, at);
    };
    gives(&mut ms);
    assert_eq!((ms.n.page_left, ms.n.status().time_due), (0, false));
    let ia = ms.wait_ccch_assignment(2000).expect("a downlink TBF on the CCCH");
    assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
    ms.listen(10);
    let told = llc::parse_ui(&ms.frames[0]).expect("a UI frame").info.to_vec();
    assert_eq!(told[..2], [0x08, 0x21], "GMM INFORMATION");
    // after the two names the zone, +02:00; the universal time in it (§10.5.3.9); no daylight saving
    assert_eq!(
        told[18..],
        [
            0x46, 0x80, 0x47, 0x72, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x49, 0x01, 0x00
        ]
    );

    // DEACTIVATE PDP CONTEXT REQUEST, regular deactivation
    let f = ms.llc(llc::SAPI_GMM, &[0x0A, 0x46, 36]);
    ms.send_one_phase(&f);
    gives(&mut ms);
    assert_ne!(ms.n.page_left, 0);
}

/// With the internet option off (the default) the SGSN rejects the context (cause 33).
#[test]
fn without_the_internet_option_the_context_is_refused() {
    let mut ms = Ms::on(Internet::Off);
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    assert_eq!(ms.n.user_plane.sm.n_activate, 1);
    ms.listen(30);
    assert!(ms.n.user_plane.sm.active(5).is_none());
    let reject: Vec<_> = ms
        .frames
        .drain(..)
        .filter_map(|f| llc::parse_ui(&f).map(|u| u.info.to_vec()))
        .collect();
    assert_eq!(
        reject[0],
        [0x8A, 0x43, 33],
        "ACTIVATE PDP CONTEXT REJECT, requested service option not subscribed"
    );
}

#[test]
fn two_phase_access_gets_a_single_block_then_a_tbf_by_tlli() {
    let mut ms = Ms::new();
    ms.n.rach(&mut ms.fx, 62, ms.fn_, 0x75);
    assert_eq!(ms.n.user_plane.n_single_block, 1);
    assert_eq!(ms.n.agch_n, 1, "the IMMEDIATE ASSIGNMENT waits for the AGCH");
    let ia = ms.n.agch[0];
    assert_eq!((ia[3], ia[7]), (0x10, 0x75), "a TBF uplink, the burst's reference");
    // its rest octets: H H, 00 Packet Uplink Assignment, 0 Single Block Allocation
    let mut r = ngfxe_gsm::csn1::CsnReader::new(&ia[12..]);
    assert!(r.getH() && r.getH());
    assert_eq!((r.get(2), r.get(1)), (0, 0));
    // the PACKET RESOURCE REQUEST as RM-37 03.10 sent it
    let prr = [
        0x40, 0x16, 0x70, 0x00, 0x00, 0x00, 0x62, 0x7A, 0x70, 0x46, 0x69, 0x89, 0x89, 0x28, 0x13, 0x40, 0x00, 0x18,
        0x80, 0x0B, 0x2B, 0x2B, 0x2B,
    ];
    let _ = ms.pdch(Some(&prr));
    let mut pua = None;
    for _ in 0..8 {
        let d = ms.pdch(None);
        if d[0] >> 6 == 1 && d[1] >> 2 == 0x0A {
            pua = Some(d);
            break;
        }
    }
    let pua = pua.expect("a PACKET UPLINK ASSIGNMENT");
    // addressed by the TLLI: `0 | 10 | TLLI` after the message type and page mode
    let mut r = ngfxe_gsm::csn1::CsnReader::new(&pua[1..]);
    let _ = r.get(6 + 2 + 1);
    assert_eq!(r.get(2), 2);
    assert_eq!(r.get(32), 0xC000_0001);
    assert!(ms.n.gprs.ul.active && ms.n.gprs.ul.has_tlli);
}

/// A packet for a handset in packet idle gets a downlink TBF on the CCCH, in its paging block: here a resent SYN-ACK.
#[test]
fn a_packet_for_an_idle_handset_is_assigned_on_the_ccch() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen(30);
    ms.frames.clear();
    // a SYN to the operator's site
    let e = ngfxe_ipnet::wire::Ends {
        src: [10, 64, 1, 5],
        dst: [10, 64, 0, 1],
        src_port: 1026,
        dst_port: 80,
    };
    let h = ngfxe_ipnet::wire::SegHead {
        seq: 7,
        ack: 0,
        flags: ngfxe_ipnet::wire::flag::SYN,
        window: 4096,
        mss: Some(1460),
    };
    let syn = sn_unitdata(0, &ngfxe_ipnet::wire::tcp_packet(&e, 1, h, &[]));
    let f = ms.llc(3, &syn);
    ms.send_one_phase(&f);
    ms.listen(30);
    assert_eq!(ms.npdus().len(), 1, "the SYN-ACK on the PACCH's downlink TBF");
    // silent on the CCCH: the SYN-ACK is resent on a TBF the CCCH assigns
    let ia = ms.wait_ccch_assignment(3000).expect("a downlink TBF on the CCCH");
    assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
    let mut r = ngfxe_gsm::csn1::CsnReader::new(&ia[12..]);
    assert!(r.getH() && r.getH());
    assert_eq!(r.get(2), 1, "a Packet Downlink Assignment");
    assert_eq!(r.get(32), 0xC000_0001, "for the handset's TLLI");
    assert_eq!(ms.n.user_plane.dl.n_ia, 1);
    ms.listen(30);
    let again = ms.npdus();
    assert_eq!(again.len(), 1);
    let ip = ngfxe_ipnet::wire::parse_ipv4(&again[0]).unwrap();
    let t = ngfxe_ipnet::wire::parse_tcp(&ip).unwrap();
    assert_eq!(
        (t.flags, t.ack),
        (ngfxe_ipnet::wire::flag::SYN | ngfxe_ipnet::wire::flag::ACK, 8)
    );
}

/// An answer that comes to the network between its final PACKET UPLINK ACK/NACK and the handset's PACKET CONTROL
/// ACKNOWLEDGEMENT, 26 times over the 102 frames of a paging cycle. In CS-4 the CCCH assigns its downlink TBF only once
/// the handset has answered and is back on the CCCH (`BACK_FRAMES`), in the first paging block after that. In CS-1 some
/// assignments go out before the answer, unheard, as in the runs recorded in it.
#[test]
fn an_answer_after_the_last_block_waits_until_the_handset_is_back() {
    let after = |cs: Cs| -> Vec<i64> {
        let mut after = Vec::new();
        for phase in 0..26 {
            let mut ms = Ms::new();
            ms.n.pdch_cs = cs;
            let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
            ms.send_one_phase(&f);
            ms.listen_out();
            ms.frames.clear();
            for _ in 0..4 * phase {
                let _ = ms.frame(false, None);
            }
            // a GMM STATUS, which has no answer, up to the network's final ack
            ms.access();
            let f = ms.llc(llc::SAPI_GMM, &[0x08, 0x20, 0x6F]);
            for b in Ms::ul_blocks(&f, Some(0xC000_0001)) {
                let _ = ms.pdch(Some(&b));
            }
            while !ms.n.gprs.ul.fin {
                let _ = ms.pdch(None);
            }
            assert!(ms.n.gprs.ul.active, "its answer to come");
            // now a frame for the handset
            let g = &mut ms.n.gprs;
            g.dlq[0][..40].fill(0x55);
            (g.dlq_len[0], g.dlq_n) = (40, 1);
            // both channels as the network sends them, the handset's answer in the block polled
            let polled = g.poll_fn;
            let mut sent = None;
            while sent.is_none() {
                let end = tdma::fn_add(ms.fn_, 1);
                if let (tdma::Mf51Slot::Ccch, blk, 3) = tdma::mf51_v_slot(end) {
                    let b = ms.block(UmChan::Ccch, 0, blk, tdma::fn_add(end, -3));
                    let mut l2 = [0u8; 23];
                    if ms.n.dl(&mut ms.fx, &b, &mut l2) && l2[2] == 0x3F && l2[3] >> 4 == 3 {
                        sent = Some(b.frame);
                    }
                }
                let due = tdma::pdch_block_end(end).is_some_and(|b| b.1 == polled);
                let _ = ms.frame(true, due.then_some(&PCA));
            }
            // frames from the polled block to the assignment, below 0 before it
            after.push(i64::from(sent.unwrap()) - i64::from(polled));
        }
        after
    };
    let (cs1, cs4) = (after(Cs::Cs1), after(Cs::Cs4));
    let back = i64::from(ngfxe_vnet::gprs::dlassign::BACK_FRAMES);
    assert!(cs4.iter().all(|a| (back..back + 102).contains(a)), "CS-4: {cs4:?}");
    assert!(cs1.iter().any(|&a| a < 0), "CS-1: {cs1:?}");
}

/// The handset misses the first `missed` of the network's final PACKET UPLINK ACK/NACKs (the 7610 does now and then as
/// it reads a neighbour cell). In CS-4 the same goes again, three times at most, a few blocks after the answer was due
/// (44.060 §9.3.2.4.2); in CS-1 the uplink TBF ends unanswered, as in the runs recorded in it.
#[test]
fn a_final_uplink_ack_without_an_answer_goes_again() {
    // the final acks sent, the answers the network took, and the downlink blocks to the uplink TBF's end
    let run = |cs: Cs, missed: usize| {
        let mut ms = Ms::new();
        ms.n.pdch_cs = cs;
        ms.access();
        let f = ms.llc(llc::SAPI_GMM, &[0x08, 0x20, 0x6F]); // a GMM STATUS, which has no answer: one block
        let mut up = Ms::ul_blocks(&f, Some(0xC000_0001)).pop();
        let (mut sent, mut blocks) = (0, 0);
        while ms.n.gprs.ul.active {
            let d = ms.pdch(up.take().as_ref());
            blocks += 1;
            assert!(blocks < 100, "the uplink TBF does not end");
            if matches!(control(&d), Some(("PUAN", _))) && d[0] & 0x08 != 0 {
                sent += 1;
                up = (sent > missed).then_some(PCA);
            }
        }
        (sent, ms.n.gprs.n_pca, blocks)
    };
    assert_eq!(run(Cs::Cs4, 0).0, 1);
    for missed in 1..=3 {
        let (sent, answers, blocks) = run(Cs::Cs4, missed);
        assert_eq!((sent, answers), (missed + 1, 1), "CS-4, {missed} missed");
        assert!(blocks <= 7 * missed + 4, "{blocks} blocks for {missed} missed");
    }
    assert_eq!((run(Cs::Cs4, 9).0, run(Cs::Cs4, 9).1), (4, 0), "CS-4, never answered");
    assert_eq!((run(Cs::Cs1, 1).0, run(Cs::Cs1, 1).1), (1, 0), "CS-1");
}

/// Two frames whose downlink TBF is assigned on the CCCH in a paging block the handset does not read. Their blocks go out
/// all the same, to nobody: the first frame whole and a part of the second.
#[test]
fn frames_sent_to_nobody_go_again_on_the_next_tbf() {
    const SHORT: [u8; 45] = [0x55; 45];
    const LONG: [u8; 490] = [0xAA; 490];
    // how often the handset has each frame in the end, and the TDMA frames from the assignment to the last block
    let run = |cs: Cs, accesses: bool| {
        let mut ms = Ms::new();
        ms.n.pdch_cs = cs;
        let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
        ms.send_one_phase(&f);
        ms.listen_out();
        ms.frames.clear();
        let g = &mut ms.n.gprs;
        g.dlq[0][..45].copy_from_slice(&SHORT);
        g.dlq[1][..490].copy_from_slice(&LONG);
        (g.dlq_len[0], g.dlq_len[1], g.dlq_n) = (45, 490, 2);
        ms.n.user_plane.dl.want = true;
        let ia = ms.wait_ccch_assignment(300).expect("an assignment on the CCCH");
        assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
        let from = ms.fn_;
        // 7 blocks for the handset to get ready, 3 with the first frame, 6 of the second's 25
        for _ in 0..16 {
            let _ = ms.pdch(None);
        }
        assert_eq!(
            (ms.n.gprs.dlq_n, ms.n.gprs.dl.off != 0),
            (1, true),
            "the second frame begun"
        );
        let (mut up, mut on) = (None, false);
        let mut out = Vec::new();
        if accesses {
            // a GMM STATUS, which has no answer
            ms.access();
            let f = ms.llc(llc::SAPI_GMM, &[0x08, 0x20, 0x6F]);
            out = Ms::ul_blocks(&f, Some(0xC000_0001));
            out.reverse();
        } else {
            let ia = ms
                .wait_ccch_assignment(1_000)
                .expect("the assignment again, after the watch");
            assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
            on = true;
        }
        for _ in 0..200 {
            let send = up.take().or_else(|| out.pop());
            let d = ms.pdch(send.as_ref());
            match control(&d) {
                Some(("PDA", _)) => on = true,
                Some(("PUAN", _)) if d[0] & 0x08 != 0 => up = Some(PCA), // the final ack, polled
                None if on => ms.take(&d, &mut up),
                _ => {}
            }
            if ms.frames.iter().any(|f| f[..] == LONG) {
                break;
            }
        }
        assert_eq!(ms.n.user_plane.dl.n_unanswered, 1);
        let whole = |want: &[u8]| ms.frames.iter().filter(|f| f[..] == *want).count();
        (whole(&SHORT), whole(&LONG), tdma::fn_sub(ms.fn_, from))
    };
    // the handset accesses: its uplink TBF carries the next assignment, and both frames are there before the watch would
    // have ended the TBF it never heard of
    let (short, long, frames) = run(Cs::Cs4, true);
    assert_eq!((short, long), (1, 1), "each frame once");
    let watch = ngfxe_vnet::gprs::dlassign::ANSWER_MS * HZ / 1_000 / TPF;
    assert!(u64::from(frames) < watch, "{frames} frames of the watch's {watch}");
    // it stays on the CCCH: the same after the watch
    let (short, long, _) = run(Cs::Cs4, false);
    assert_eq!((short, long), (1, 1), "each frame once, after the watch");
    // in CS-1, as in the runs recorded in it, the frame sent to nobody is lost and the other goes whole
    let (short, long, _) = run(Cs::Cs1, false);
    assert_eq!((short, long), (0, 1), "CS-1");
}

/// The handset's TCP SYN to the operator's site, as an SN-UNITDATA PDU (N-PDU `npdu`).
fn syn(npdu: u16) -> Vec<u8> {
    let e = ngfxe_ipnet::wire::Ends {
        src: [10, 64, 1, 5],
        dst: [10, 64, 0, 1],
        src_port: 1026,
        dst_port: 80,
    };
    let h = ngfxe_ipnet::wire::SegHead {
        seq: 7,
        ack: 0,
        flags: ngfxe_ipnet::wire::flag::SYN,
        window: 4096,
        mss: Some(1460),
    };
    sn_unitdata(npdu, &ngfxe_ipnet::wire::tcp_packet(&e, 1, h, &[]))
}

/// A downlink control block's kind: PACKET UPLINK ACK/NACK (with its contention resolution TLLI, if any), PACKET
/// DOWNLINK ASSIGNMENT, or other.
fn control(d: &[u8; 23]) -> Option<(&'static str, Option<u32>)> {
    if d[0] >> 6 != 1 {
        return None;
    }
    match d[1] >> 2 {
        0x09 => {
            let mut r = ngfxe_gsm::csn1::CsnReader::new(&d[1..]);
            // type and page mode, 00, TFI, GPRS, CHANNEL_CODING_COMMAND, FINAL_ACK_INDICATION, SSN, the bitmap
            let _ = (r.get(8), r.get(2), r.get(5), r.get(1), r.get(2), r.get(1), r.get(7));
            let _ = (r.get(32), r.get(32));
            let tlli = (r.get(1) == 1).then(|| r.get(32));
            Some(("PUAN", tlli))
        }
        0x02 => Some(("PDA", None)),
        _ => Some(("other", None)),
    }
}

/// A handset in packet idle with frames waiting accesses first: their downlink TBF is assigned on its uplink TBF's
/// PACCH only after the PACKET UPLINK ACK/NACK that resolves its contention (44.060 §7.1.2.3a: "the mobile station
/// shall not accept a PACKET DOWNLINK ASSIGNMENT" before it; RM-37 04.40 took none sent before its first data block).
#[test]
fn a_downlink_assignment_waits_for_the_contention_resolution() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen_out();
    ms.frames.clear();
    let f = ms.llc(3, &syn(0));
    ms.send_one_phase(&f);
    ms.listen(30);
    assert_eq!(ms.npdus().len(), 1, "the SYN-ACK");
    // silent on the CCCH: the SYN-ACK is resent and waits for a downlink TBF
    let mut k = 0;
    while !ms.n.user_plane.dl.want {
        let _ = ms.frame(false, None);
        k += 1;
        assert!(k < 3000, "the SYN-ACK sent again");
    }
    assert_eq!(ms.n.gprs.dl.state, ngfxe_vnet::DlState::None);
    // past the old TBF's T3193 (44.060 §9.3.2.6) and before its paging block, the handset accesses (the SYN again,
    // the TLLI in its blocks)
    let t3193 = ms.n.user_plane.dl.ended_at + ngfxe_vnet::gprs::dlassign::T3192_GUARD_MS * HZ / 1_000;
    while u64::from(ms.fn_) * TPF < t3193 {
        assert!(ms.frame(false, None).0.is_none(), "no assignment on the CCCH yet");
    }
    ms.access();
    let f = ms.llc(3, &syn(1));
    let mut seen = Vec::new();
    for b in Ms::ul_blocks(&f, Some(0xC000_0001)) {
        let d = ms.pdch(Some(&b));
        seen.extend(control(&d));
    }
    for _ in 0..6 {
        let d = ms.pdch(None);
        seen.extend(control(&d));
    }
    let pda = seen
        .iter()
        .position(|c| c.0 == "PDA")
        .unwrap_or_else(|| panic!("a PACKET DOWNLINK ASSIGNMENT on the PACCH: {seen:?}"));
    let resolution = seen
        .iter()
        .position(|c| c.0 == "PUAN" && c.1 == Some(0xC000_0001))
        .unwrap_or_else(|| panic!("the contention resolution: {seen:?}"));
    assert!(
        resolution < pda,
        "the contention resolution before the assignment: {seen:?}"
    );
}

/// A downlink TBF the handset never takes up (assigned on its uplink TBF's PACCH after it went back to the CCCH) ends
/// after the network's watch, and its frames get a new TBF on the CCCH.
#[test]
fn an_unanswered_downlink_tbf_is_assigned_again() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen_out();
    ms.frames.clear();
    // the SYN-ACK's TBF is assigned on the uplink TBF's PACCH; the handset goes back to the CCCH
    let f = ms.llc(3, &syn(0));
    ms.send_one_phase(&f);
    assert_ne!(ms.n.gprs.dl.state, ngfxe_vnet::DlState::None, "assigned on the PACCH");
    assert!(ms.npdus().is_empty(), "not taken");
    let ia = ms
        .wait_ccch_assignment(3000)
        .expect("the frames assigned again, on the CCCH");
    assert_eq!(ia[3] >> 4, 3, "TBF, downlink");
    assert_eq!(ms.n.user_plane.dl.n_unanswered, 1);
    ms.listen(40);
    let got = ms.npdus();
    assert!(!got.is_empty(), "the SYN-ACK, at last");
    let ip = ngfxe_ipnet::wire::parse_ipv4(&got[0]).unwrap();
    let t = ngfxe_ipnet::wire::parse_tcp(&ip).unwrap();
    assert_eq!(
        (t.flags, t.ack),
        (ngfxe_ipnet::wire::flag::SYN | ngfxe_ipnet::wire::flag::ACK, 8)
    );
}

/// RM-37 04.40's PACKET DOWNLINK ACK/NACK asking for an uplink TBF (a Channel Request Description after the bitmap), as
/// received (`ngfxe run --dsp-log`).
const PDAN_CHREQ: [u8; 23] = [
    0x40, 0x08, 0x21, 0x1F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xF4, 0xD0, 0x02, 0xBC, 0x78, 0x00, 0x0B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];

/// The delayed release keeps a drained downlink TBF open, its fillers polled: the handset asks for an uplink TBF in its
/// answer and sends a DNS query on it, and the answer comes on the same downlink TBF with no new assignment.
#[test]
fn a_late_answer_rides_the_delayed_release() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen(12);
    assert!(ms.n.user_plane.sm.active(5).is_some(), "the accept taken");
    ms.frames.clear();
    assert_eq!(ms.n.gprs.n_pda, 1);
    // on the open TBF: the next poll answered with a channel request
    let mut up = None;
    let mut asked = false;
    for _ in 0..40 {
        let d = ms.pdch(up.as_ref());
        up = None;
        if !asked && d[0] >> 6 == 0 && d[0] & 0x08 != 0 {
            assert_eq!(d[1] & 1, 0, "the TBF open: no FBI");
            up = Some(PDAN_CHREQ);
            asked = true;
        }
        if ms.n.gprs.ul.active {
            break;
        }
    }
    assert!(
        asked && ms.n.gprs.ul.active,
        "an uplink TBF on the downlink TBF's PACCH"
    );
    // the query, no TLLI in its blocks (assigned by the downlink TFI)
    let q = sn_unitdata(0, &dns_query());
    let f = ms.llc(3, &q);
    for b in Ms::ul_blocks(&f, None) {
        let d = ms.pdch(Some(&b));
        ms.take(&d, &mut None);
    }
    ms.finish_uplink();
    ms.listen(20);
    assert_eq!(ms.n.user_plane.ip.n_dns, 1);
    let got = ms.npdus();
    assert_eq!(got.len(), 1, "the answer");
    assert_eq!(
        (ms.n.gprs.n_pda, ms.n.user_plane.dl.n_ia),
        (1, 0),
        "on the same downlink TBF"
    );
}

/// A downlink TBF that ends while the handset's uplink TBF is up is not assigned again on that uplink TBF's PACCH
/// before T3193 (44.060 §9.3.2.6): the handset is still in the old TBF's T3192, whose TFI the new TBF would take (RH-20
/// 04.08 answered such a TBF's polls with the old TBF's final ack \[C\]). The answer comes on a TBF assigned after it.
#[test]
fn no_downlink_tbf_is_assigned_during_the_handsets_t3192() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen(12);
    assert!(ms.n.user_plane.sm.active(5).is_some(), "the accept taken");
    ms.frames.clear();
    // an uplink TBF on the open downlink TBF's PACCH, asked for in a poll's answer
    let mut up = None;
    let mut asked = false;
    for _ in 0..40 {
        let d = ms.pdch(up.as_ref());
        up = None;
        if !asked && d[0] >> 6 == 0 && d[0] & 0x08 != 0 {
            up = Some(PDAN_CHREQ);
            asked = true;
        }
        if ms.n.gprs.ul.active {
            break;
        }
    }
    assert!(ms.n.gprs.ul.active, "an uplink TBF");
    // nothing goes up yet: the delayed release runs out, its final block answered with the final ack
    let mut up = None;
    for _ in 0..300 {
        let d = ms.pdch(up.as_ref());
        up = None;
        ms.take(&d, &mut up);
        if ms.n.gprs.dl.state == ngfxe_vnet::DlState::None && up.is_none() {
            break;
        }
    }
    assert_eq!(ms.n.gprs.dl.state, ngfxe_vnet::DlState::None, "the downlink TBF ended");
    assert!(ms.n.gprs.ul.active && !ms.n.gprs.ul.fin, "the uplink TBF still up");
    let ended = ms.fn_;
    // then a query goes up: its answer waits for a downlink TBF
    let q = sn_unitdata(0, &dns_query());
    let f = ms.llc(3, &q);
    let pca = [
        0x40, 0x05, 0xF0, 0x00, 0x00, 0x23, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
        0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    ];
    let mut blocks = Ms::ul_blocks(&f, None).into_iter();
    let (mut up, mut pda) = (None, None);
    for _ in 0..60 {
        let next = up.take().or_else(|| blocks.next());
        let d = ms.pdch(next.as_ref());
        if pda.is_none() && control(&d).is_some_and(|c| c.0 == "PDA") {
            pda = Some(ms.fn_ - ended);
        }
        if d[0] >> 6 == 1 && d[1] >> 2 == 0x09 && d[0] & 0x08 != 0 {
            up = Some(pca); // the final ack, polled
        }
        if !ms.n.gprs.ul.active && up.is_none() {
            break;
        }
    }
    let guard = ngfxe_vnet::gprs::dlassign::T3192_GUARD_MS * HZ / 1_000 / TPF;
    assert!(
        pda.is_none_or(|k| u64::from(k) >= guard),
        "a PACKET DOWNLINK ASSIGNMENT {pda:?} frames after the old TBF's end, within T3193 ({guard} frames)"
    );
    if pda.is_none() {
        ms.wait_ccch_assignment(3000).expect("the answer's TBF, on the CCCH");
    }
    ms.listen(30);
    assert_eq!(ms.npdus().len(), 1, "the answer");
}

/// A channel request in a PACKET DOWNLINK ACK/NACK is answered after the BSC's reaction time, as a PACKET RESOURCE
/// REQUEST is, never in the request's own block period (RM-37 04.40 drops an uplink TBF assigned there).
#[test]
fn a_channel_request_is_answered_a_reaction_time_later() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen(12);
    let mut up = None;
    let mut asked_at = None;
    let mut pua_at = None;
    for k in 0..40 {
        let d = ms.pdch(up.as_ref());
        up = None;
        if d[0] >> 6 == 1 && d[1] >> 2 == 0x0A {
            pua_at = Some(k);
            break;
        }
        if asked_at.is_none() && d[0] >> 6 == 0 && d[0] & 0x08 != 0 {
            up = Some(PDAN_CHREQ);
            asked_at = Some(k + 1); // the block the answer goes up in
        }
    }
    let (asked, pua) = (asked_at.expect("a poll"), pua_at.expect("a PACKET UPLINK ASSIGNMENT"));
    // the request's own period is the reaction's first block, as for a PACKET RESOURCE REQUEST
    assert_eq!(
        pua - asked,
        usize::from(ngfxe_vnet::gprs::twophase::PUA_AFTER_BLOCKS) - 1,
        "the reaction time"
    );
}

/// The handset changes to its new downlink TBF's timeslots as the network polls the final PACKET UPLINK ACK/NACK, and
/// leaves the poll unanswered. Its next PACKET DOWNLINK ACK/NACK asks for another uplink TBF: the old one ends there, and
/// the new one is assigned after the reaction time and carries the handset's next frame.
#[test]
fn a_channel_request_ends_the_uplink_tbf_whose_final_ack_was_not_answered() {
    for cs in [Cs::Cs1, Cs::Cs4] {
        let mut ms = Ms::new();
        ms.n.pdch_cs = cs;
        ms.access();
        let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
        for b in Ms::ul_blocks(&f, Some(0xC000_0001)) {
            let _ = ms.pdch(Some(&b));
        }
        let next = ms.llc(llc::SAPI_GMM, &[0x08, 0x20, 0x6F]); // a GMM STATUS: one block
        let (mut up, mut asked, mut assigned) = (None, None, None);
        for k in 0..60 {
            let d = ms.pdch(up.take().as_ref());
            if d[0] >> 6 == 1 && d[1] >> 2 == 0x0A {
                assigned = Some(k);
                break;
            }
            // the first poll on the downlink TBF; the final ack's go unanswered
            if asked.is_none() && d[0] >> 6 == 0 && d[0] & 0x08 != 0 {
                assert!(
                    ms.n.gprs.ul.active && ms.n.gprs.ul.fin,
                    "{cs:?}: the old TBF, its final ack sent"
                );
                up = Some(PDAN_CHREQ);
                asked = Some(k + 1); // the block the answer goes up in
            }
        }
        let (asked, assigned) = (asked.expect("a poll"), assigned.expect("a PACKET UPLINK ASSIGNMENT"));
        assert_eq!(
            assigned - asked,
            usize::from(ngfxe_vnet::gprs::twophase::PUA_AFTER_BLOCKS) - 1,
            "{cs:?}: the reaction time"
        );
        assert_eq!(
            (ms.n.gprs.n_ul_tbf, ms.n.gprs.n_pca),
            (1, 0),
            "{cs:?}: the old TBF ended"
        );
        let before = ms.n.gprs.n_llc_ul;
        let _ = ms.pdch(Some(&Ms::ul_blocks(&next, None)[0]));
        assert_eq!(ms.n.gprs.n_llc_ul - before, 1, "{cs:?}: the next frame");
    }
}

/// The handset asks for an uplink TBF in its answer to a poll, and misses the first `missed` assignments (the 6600 does
/// now and then as it reads a neighbour cell). In CS-4 the same goes again every 12 blocks, three times; then the
/// TBF ends, and the handset's next request, 65 blocks (1.2 s) after the first, gets another. In CS-1 it goes once, as in
/// the runs recorded in it.
#[test]
fn an_uplink_assignment_not_used_goes_again() {
    use ngfxe_vnet::gprs::{UL_UNUSED_TRIES, UL_UNUSED_WAIT};
    // the blocks between the assignments, and the handset's frames the network took
    let run = |cs: Cs, missed: usize| {
        let mut ms = Ms::new();
        ms.n.pdch_cs = cs;
        let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
        ms.send_one_phase(&f);
        ms.listen(12);
        let before = ms.n.gprs.n_llc_ul;
        let f = ms.llc(llc::SAPI_GMM, &[0x08, 0x20, 0x6F]); // a GMM STATUS: one block
        let block = Ms::ul_blocks(&f, None)[0];
        let (mut up, mut ask, mut at) = (None, 0, Vec::new());
        for k in 0..100u32 {
            let d = ms.pdch(up.take().as_ref());
            match control(&d) {
                Some(("PUAN", _)) if d[0] & 0x08 != 0 => up = Some(PCA),
                Some(_) if d[1] >> 2 == 0x0A => {
                    at.push(k);
                    up = (at.len() > missed).then_some(block);
                }
                None if d[0] & 0x08 != 0 && k >= ask && at.len() <= missed => {
                    up = Some(PDAN_CHREQ);
                    ask = k + 65;
                }
                _ => ms.take(&d, &mut up),
            }
        }
        let gaps: Vec<u32> = at.windows(2).map(|w| w[1] - w[0]).collect();
        (at.len(), gaps, ms.n.gprs.n_llc_ul - before)
    };
    for missed in 0..=UL_UNUSED_TRIES as usize {
        assert_eq!(
            run(Cs::Cs4, missed),
            (missed + 1, vec![UL_UNUSED_WAIT; missed], 1),
            "CS-4"
        );
    }
    let (n, gaps, taken) = run(Cs::Cs4, 4);
    assert_eq!((n, taken), (5, 1), "CS-4, the next request: {gaps:?}");
    assert_eq!(run(Cs::Cs1, 1), (1, vec![], 0), "CS-1");
}

/// A downlink block the handset misses is reported in the next PACKET DOWNLINK ACK/NACK and resent before any new
/// block, unchanged but for its MAC header, polled (44.060 §9.1); the frames arrive whole, the TBF ends acknowledged,
/// and `net` round-trips with the block waiting.
#[test]
fn a_downlink_block_the_handset_misses_goes_again() {
    let run = |miss: bool| {
        let mut ms = Ms::new();
        let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
        ms.send_one_phase(&f);
        let mut rx = Rx::default();
        let (mut up, mut missed, mut again) = (None, None::<[u8; 23]>, None);
        for _ in 0..300 {
            let d = ms.pdch(up.as_ref());
            up = None;
            if d[0] >> 6 != 0 {
                continue;
            }
            if miss && missed.is_none() {
                missed = Some(d); // the TBF's first block, not heard
                continue;
            }
            if missed.is_some_and(|m| m[2] == d[2]) {
                again = Some(d);
            }
            rx.take(&d, &mut up);
            if ms.n.gprs.dl.nacked != 0 {
                let mut twin = Vnet::new(&NetConfig::new(ms.n.cell, HZ));
                let a = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut ms.n).unwrap();
                ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &a).unwrap_or_else(|e| panic!("{}", e.why));
                assert_eq!(ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut twin).unwrap(), a);
                assert_eq!(twin.gprs.dl, ms.n.gprs.dl);
            }
            if ms.n.gprs.dl.state == ngfxe_vnet::DlState::None && up.is_none() {
                break;
            }
        }
        for d in rx.got.values() {
            ms.take(d, &mut None);
        }
        let frames: Vec<_> = ms.frames.into_iter().filter(|f| llc::parse_ui(f).is_some()).collect();
        (frames, missed, again, ms.n.gprs, ms.n.user_plane.dl.n_unanswered)
    };
    let (all, ..) = run(false);
    let (frames, missed, again, g, unanswered) = run(true);
    let (missed, again) = (missed.unwrap(), again.expect("the block again"));
    assert_eq!(&again[1..], &missed[1..], "as it was sent");
    assert_ne!(again[0] & 0x08, 0, "polled: no other missing");
    assert_eq!(g.n_dl_again, 1);
    assert_eq!(frames, all, "the frames whole");
    assert!(!frames.is_empty());
    assert_eq!((g.n_dl_tbf, unanswered), (1, 0), "the TBF ended acknowledged");
}

/// A lost block with FBI, its poll unanswered, is resent, polled, and that answer ends the TBF: the handset is never
/// left on its T3190 in a TBF the network has ended.
#[test]
fn the_final_block_goes_again_when_its_answer_does_not_come() {
    let mut ms = Ms::new();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    let mut rx = Rx::default();
    let (mut up, mut fbi) = (None, Vec::new());
    for _ in 0..300 {
        let d = ms.pdch(up.as_ref());
        up = None;
        if d[0] >> 6 != 0 {
            continue;
        }
        if d[1] & 1 != 0 {
            fbi.push(d);
            if fbi.len() == 1 {
                continue; // not heard
            }
        }
        rx.take(&d, &mut up);
        if ms.n.gprs.dl.state == ngfxe_vnet::DlState::None && up.is_none() {
            break;
        }
    }
    assert_eq!(fbi.len(), 2, "the block with FBI again");
    assert_eq!(&fbi[1][1..], &fbi[0][1..]);
    assert_ne!(fbi[1][0] & 0x08, 0, "polled");
    let g = &ms.n.gprs;
    assert_eq!(
        (g.n_dl_again, g.n_dl_tbf, g.dl.state),
        (1, 1, ngfxe_vnet::DlState::None)
    );
}

/// With no poll answered, the network sends no new block past the window (44.060 §9.1: V(S) = V(A) + 64), only the
/// oldest again, polled, every eighth block; an answer acknowledging them all releases the next new block.
#[test]
fn a_full_window_holds_new_blocks() {
    let mut ms = Ms::new();
    let g = &mut ms.n.gprs;
    g.dl = ngfxe_vnet::DlTbf {
        state: ngfxe_vnet::DlState::Data,
        tfi: 1,
        ..ngfxe_vnet::DlTbf::default()
    };
    g.dlq_len[0] = 1520; // 76 blocks
    g.dlq_n = 1;
    ms.n.user_plane.dl.heard_at = u64::from(ms.fn_) * TPF; // the watch's start
    let mut bsns = Vec::new();
    for _ in 0..90 {
        let d = ms.pdch(None);
        if d[0] >> 6 == 0 {
            bsns.push((d[2] >> 1, d[0] & 0x08 != 0));
        }
    }
    let new: Vec<u8> = bsns.iter().map(|b| b.0).take(64).collect();
    assert_eq!(new, (0..64).collect::<Vec<u8>>(), "the window's 64 new blocks");
    assert!(
        bsns[64..].iter().all(|&(b, poll)| b == 0 && poll),
        "then the oldest again, polled: {bsns:?}"
    );
    assert!(bsns.len() > 64);
    let d = ms.pdch(Some(&pdan(false, 64, u64::MAX)));
    let d = if d[0] >> 6 == 0 { d } else { ms.pdch(None) };
    assert_eq!(d[2] >> 1, 64, "the next new block");
}

/// A handset whose uplink TBF ended on its side (an abnormal release) asks for another by two-phase access: the network
/// ends the TBF it still holds and assigns a new one by the TLLI.
#[test]
fn a_resource_request_ends_the_uplink_tbf_the_handset_left() {
    let mut ms = Ms::new();
    ms.access();
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    let b = Ms::ul_blocks(&f, Some(0xC000_0001));
    let _ = ms.pdch(Some(&b[0]));
    let _ = ms.pdch(None);
    assert!(ms.n.gprs.ul.active && ms.n.gprs.ul.v_r == 1);
    ms.n.rach(&mut ms.fx, 62, ms.fn_, 0x75);
    let prr = [
        0x40, 0x16, 0x70, 0x00, 0x00, 0x00, 0x62, 0x7A, 0x70, 0x46, 0x69, 0x89, 0x89, 0x28, 0x13, 0x40, 0x00, 0x18,
        0x80, 0x0B, 0x2B, 0x2B, 0x2B,
    ];
    let _ = ms.pdch(Some(&prr));
    assert_eq!(ms.n.gprs.n_ul_tbf, 1, "the old TBF ended");
    let mut pua = false;
    for _ in 0..8 {
        let d = ms.pdch(None);
        if d[0] >> 6 == 1 && d[1] >> 2 == 0x0A {
            pua = true;
            break;
        }
    }
    assert!(pua, "a PACKET UPLINK ASSIGNMENT");
    let u = &ms.n.gprs.ul;
    assert!(
        u.active && u.has_tlli && u.tlli == 0xC000_0001 && u.v_r == 0,
        "a new TBF"
    );
}

/// The ATTACH REQUEST the 6600 5.53.0 and the 7610 4.0421.4 send in this network with the test SIM \[C:run\]. Both name
/// GPRS multislot class 6 in their radio access capability.
const ATTACHES: [&[u8]; 2] = [
    &[
        0x08, 0x01, 0x01, 0xE4, 0x71, 0x07, 0x02, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98, 0x00, 0xF0,
        0x00, 0x00, 0xFF, 0x00, 0x08, 0x13, 0xD7, 0x82, 0x33, 0x4C, 0x4C, 0x49, 0x40, 0x17, 0x16,
    ],
    &[
        0x08, 0x01, 0x02, 0xE5, 0x40, 0x71, 0x07, 0x02, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98, 0x00,
        0xF0, 0x00, 0xFF, 0xFE, 0x00, 0x0A, 0x14, 0xF7, 0x82, 0x30, 0xCC, 0x02, 0x26, 0x3C, 0xA0, 0x40, 0x17, 0x16,
    ],
];

/// A handset in a cell with `n` timeslots of packet data.
fn on_slots(n: u8) -> Ms {
    let c = VnetCell {
        gprs: true,
        internet: Internet::Operator,
        ..VnetCell::default()
    };
    Ms::in_cell(c.with_pdchs(n))
}

/// The network reads the multislot class out of the handset's own ATTACH REQUEST, in a cell with more than one timeslot
/// of packet data only.
#[test]
fn the_multislot_class_comes_from_the_attach_request() {
    for attach in ATTACHES {
        for (n, class) in [(1, None), (2, Some(6)), (4, Some(6))] {
            let mut ms = on_slots(n);
            let f = ms.llc(llc::SAPI_GMM, attach);
            ms.send_one_phase(&f);
            assert_eq!(ms.n.user_plane.multi.map(|m| m.class), class, "{n} timeslots");
        }
    }
}

/// The timeslots a PACKET DOWNLINK ASSIGNMENT names, a bit each (TN0 the lowest).
fn slots_named(d: &[u8; 23]) -> u8 {
    let mut r = ngfxe_gsm::csn1::CsnReader::new(&d[1..]);
    // up to TIMESLOT_ALLOCATION: type and page mode, persistence, the TFI, GPRS, the modes, CONTROL_ACK
    let _ = (r.get(8), r.get(1), r.get(7), r.get(1), r.get(2), r.get(1), r.get(1));
    (r.get(8) as u8).reverse_bits()
}

/// What a downlink showed ([`download`]).
struct Download {
    /// The timeslots its PACKET DOWNLINK ASSIGNMENTs named ([`slots_named`]).
    assigned: Vec<u8>,
    /// Its data blocks on each timeslot, the ones sent again too.
    blocks: [u32; 8],
    /// The block periods from the first data block to the last of the two frames'.
    periods: u32,
    ms: Box<Ms>,
}

/// The octets of each frame of [`download`]: 55 blocks of 20 and one that isn't full, so one TBF carries both frames.
/// The two take one timeslot longer than the two seconds or so the network lets it work alone.
const LONG: u32 = 1105;

/// Two LLC frames of `octets` for a handset of multislot class `class` in a cell with `n` timeslots of packet data,
/// assigned on its uplink TBF's PACCH. The `miss`-th data block off the uplink's timeslot isn't heard. The handset gets
/// both frames whole; every block off the uplink's timeslot names no uplink and asks no answer.
fn download(n: u8, class: u8, octets: u32, miss: Option<u32>) -> Download {
    // the blocks of the two frames; the delayed release's follow them
    let data = 2 * (octets / 20 + 1) as u8;
    let mut ms = Box::new(on_slots(n));
    if let Some(m) = &mut ms.n.user_plane.multi {
        m.class = class;
    }
    let frames: [Vec<u8>; 2] = [3u32, 5].map(|s| (0..octets).map(|i| ((i * s) >> 2) as u8).collect());
    let g = &mut ms.n.gprs;
    for (k, f) in frames.iter().enumerate() {
        g.dlq[k][..f.len()].copy_from_slice(f);
        g.dlq_len[k] = f.len() as u16;
    }
    g.dlq_n = 2;
    let f = ms.llc(llc::SAPI_GMM, &[0x08, 0x15, 0x00]);
    ms.access();
    for b in Ms::ul_blocks(&f, Some(0xC000_0001)) {
        let _ = ms.pdch(Some(&b));
    }
    let pca = {
        let mut p = [0x2Bu8; 23];
        p[..6].copy_from_slice(&[0x40, 0x05, 0xF0, 0x00, 0x00, 0x23]);
        p
    };
    let (mut rx, mut up) = (Rx::default(), None);
    let (mut assigned, mut blocks, mut others) = (Vec::new(), [0u32; 8], 0);
    let (mut from, mut last) = (None, 0);
    for period in 0..600 {
        let d = ms.pdch(up.as_ref());
        up = None;
        for (tn, m) in ms.more.clone() {
            assert_eq!(m[0] & 0x0F, 0x07, "no poll and no uplink on timeslot {tn}: {m:02X?}");
            if m[0] >> 6 != 0 {
                continue;
            }
            blocks[usize::from(tn)] += 1;
            others += 1;
            last = if m[2] >> 1 < data { period } else { last };
            if miss != Some(others) {
                rx.take(&m, &mut None);
            }
        }
        if d[0] >> 6 == 0 {
            blocks[usize::from(ms.n.cell.pdch_tn)] += 1;
            from = from.or(Some(period));
            last = if d[2] >> 1 < data { period } else { last };
            rx.take(&d, &mut up);
        } else if matches!(control(&d), Some(("PDA", _))) {
            assigned.push(slots_named(&d));
        } else if d[0] & 0x08 != 0 {
            up = Some(pca); // the final PACKET UPLINK ACK/NACK's poll
        }
        if from.is_some() && ms.n.gprs.dl.state == ngfxe_vnet::DlState::None && up.is_none() {
            break;
        }
    }
    for d in rx.got.values() {
        ms.take(d, &mut None);
    }
    assert_eq!(&ms.frames[..2], &frames, "both frames whole");
    assert_eq!(ms.n.gprs.dl.state, ngfxe_vnet::DlState::None, "the TBF ended");
    assert_eq!(ms.n.user_plane.dl.n_unanswered, 0);
    Download {
        assigned,
        blocks,
        periods: last - from.expect("data") + 1,
        ms,
    }
}

/// A long downlink takes as many of the cell's timeslots as the handset's class receives on (45.002 table B.1), its
/// data runs on all of them and comes down as many times faster; once it has run dry, it is on the uplink's alone
/// again. A handset that names no class, or one in a cell with one timeslot, gets the uplink's alone.
#[test]
fn a_downlink_takes_the_timeslots_of_the_handsets_class() {
    let one = download(1, 6, LONG, None);
    assert_eq!(
        (&one.assigned[..], one.blocks[3]),
        (&[0b0000_1000][..], one.blocks.iter().sum())
    );
    // the cell's timeslots, the handset's class, the timeslots of the downlink
    for (n, class, slots) in [
        (2, 0, 0b0000_1000u8),
        (2, 6, 0b0001_1000),
        (3, 6, 0b0011_1000),
        (4, 1, 0b0010_0000),
        (4, 2, 0b0011_0000),
        (4, 6, 0b0111_0000),
        (4, 10, 0b0111_1000),
    ] {
        let d = download(n, class, LONG, None);
        let own = 1 << d.ms.n.cell.pdch_tn;
        let what = format!("{n} timeslots, class {class}: {:?} in {}", d.blocks, d.periods);
        let assigned = [slots, own];
        assert_eq!(d.assigned, assigned[..if slots == own { 1 } else { 2 }], "{what}");
        for tn in 0..8 {
            assert_eq!(d.blocks[tn] != 0, slots >> tn & 1 != 0, "{what}");
        }
        // as many times fewer periods for the same blocks, a quarter given away
        let times = slots.count_ones();
        assert!(
            d.periods * times * 3 <= one.periods * 4,
            "{what}, one timeslot in {}",
            one.periods
        );
    }
}

/// A downlink one timeslot is through with in two seconds stays on the uplink's, whatever the handset's class.
#[test]
fn a_short_downlink_stays_on_one_timeslot() {
    let d = download(4, 10, 905, None);
    assert_eq!(d.assigned, [0b0010_0000]);
    assert_eq!(d.blocks[5], d.blocks.iter().sum::<u32>());
}

/// The further timeslots follow what waits for the handset, all on one TBF: a short frame goes on the uplink's alone,
/// more brings the others, half a second with nothing to send takes them back, and the next long wait brings them
/// again.
#[test]
fn the_further_timeslots_follow_what_waits() {
    let mut ms = on_slots(4);
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen_out();
    ms.n.user_plane.multi.as_mut().unwrap().class = 10;
    // the last block of each frame isn't full, so the TBF carries them all
    let wait = |ms: &mut Ms, frames: usize| {
        ms.n.gprs.dlq_len[..frames].fill(1205);
        ms.n.gprs.dlq_n = frames as u32;
    };
    wait(&mut ms, 1);
    ms.n.user_plane.dl.want = true;
    let _ = ms.wait_ccch_assignment(400).expect("an assignment on the CCCH");
    let (mut next, mut up, mut seen) = (0, None, Vec::new());
    // the frames that come, and the block periods until the next ones do: within the delayed release's two seconds
    for (frames, periods) in [(0, 90), (3, 110), (3, 90)] {
        if frames != 0 {
            assert_eq!(ms.n.gprs.dlq_n, 0, "the frames before are through");
            wait(&mut ms, frames);
        }
        for period in 0..periods {
            let d = ms.pdch(up.take().as_ref());
            // the handset hears every block: V(R) follows the highest BSN, past 127 from 0 again
            for m in ms.more.iter().map(|m| &m.1).chain([&d]).filter(|m| m[0] >> 6 == 0) {
                let bsn = m[2] >> 1;
                if bsn.wrapping_sub(next) & 0x7F < 64 {
                    next = (bsn + 1) & 0x7F;
                }
            }
            if matches!(control(&d), Some(("PDA", _))) {
                seen.push((frames, slots_named(&d), period));
            } else if d[0] & 0xC8 == 0x08 {
                up = Some(pdan(false, next, u64::MAX));
            }
        }
    }
    assert!(
        matches!(
            seen[..],
            [
                (3, 0b0111_1000, 0..=4),
                (3, 0b0010_0000, 60..),
                (3, 0b0111_1000, 0..=4),
                (3, 0b0010_0000, 60..)
            ]
        ),
        "{seen:?}"
    );
    // the accept's TBF ended before; the one the CCCH assigned carried it all
    assert_eq!((ms.n.user_plane.dl.n_ia, ms.n.gprs.n_dl_tbf), (1, 1), "one TBF");
}

/// A block the handset misses off the uplink's timeslot goes again and the frames arrive whole.
#[test]
fn a_block_missed_on_a_further_timeslot_goes_again() {
    assert_eq!(download(3, 6, LONG, None).ms.n.gprs.n_dl_again, 0);
    assert_eq!(download(3, 6, LONG, Some(7)).ms.n.gprs.n_dl_again, 1);
}

/// A long downlink's TBF assigned on the CCCH, which names one timeslot, is assigned the rest on its own PACCH once the
/// handset has answered on it.
#[test]
fn a_downlink_from_the_ccch_gets_its_timeslots_on_its_pacch() {
    let mut ms = on_slots(3);
    let f = ms.llc(llc::SAPI_GMM, &ACTIVATE);
    ms.send_one_phase(&f);
    ms.listen_out();
    ms.n.user_plane.multi.as_mut().unwrap().class = 6;
    let g = &mut ms.n.gprs;
    for k in 0..3 {
        g.dlq_len[k] = 1200;
    }
    g.dlq_n = 3;
    ms.n.user_plane.dl.want = true;
    let ia = ms.wait_ccch_assignment(400).expect("an assignment on the CCCH");
    assert_eq!(ia[4] & 7, 4, "one timeslot, the uplink's");
    let (mut rx, mut up, mut seen) = (Rx::default(), None, Vec::new());
    for period in 0..60 {
        let d = ms.pdch(up.as_ref());
        up = None;
        let more = ms.more.iter().filter(|(_, m)| m[0] >> 6 == 0).count();
        for (_, m) in ms.more.clone() {
            if m[0] >> 6 == 0 {
                rx.take(&m, &mut None);
            }
        }
        if matches!(control(&d), Some(("PDA", _))) {
            seen.push((period, "assigned"));
        } else if d[0] >> 6 == 0 {
            rx.take(&d, &mut up);
        }
        if more == 2 && seen.len() == 1 {
            seen.push((period, "on three"));
        }
    }
    assert!(
        matches!(seen[..], [(a, "assigned"), (b, "on three")] if a >= 8 && b >= a + 8),
        "after the first answer, then the handset's reaction time: {seen:?}"
    );
}

/// The two sections of a network that say which timeslots it has and what is under way on them.
fn saved(n: &mut Vnet) -> [Vec<u8>; 2] {
    [
        ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, n).unwrap(),
        ngfxe_emu_state::save(ngfxe_vnet::gprs::user::SECTION.name, &mut *n.user_plane).unwrap(),
    ]
}

/// A new network of the cell `c`, with `bytes` ([`saved`]) loaded into it.
fn restored(c: VnetCell, bytes: &[Vec<u8>; 2]) -> Result<Vnet, String> {
    let mut n = Vnet::new(&NetConfig::new(c, HZ));
    ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut n, &bytes[0]).map_err(|e| e.why)?;
    ngfxe_emu_state::load(ngfxe_vnet::gprs::user::SECTION.name, &mut *n.user_plane, &bytes[1]).map_err(|e| e.why)?;
    Ok(n)
}

/// A cell with several timeslots of packet data saves the downlink's, and reads them back; a cell with one saves what
/// it always did.
#[test]
fn the_further_timeslots_are_saved_with_their_cell() {
    let mut three = download(3, 6, LONG, None).ms;
    let bytes = saved(&mut three.n);
    let twin = restored(three.n.cell, &bytes).unwrap();
    assert_eq!(twin.user_plane.multi, three.n.user_plane.multi);
    assert!(twin.user_plane.multi.unwrap().n_blocks > 0);
    assert_eq!(on_slots(1).n.cell, on_slots(0).n.cell);
}

/// A phone goes on on the timeslots it was kept with, whatever a new network has, and is kept again with them. Two and
/// one, whose uplink is on the same timeslot, refuse each other's; so does a timeslot no cell has.
#[test]
fn a_load_goes_on_on_the_timeslots_of_the_snapshot() {
    for (was, now) in [(1, 3), (1, 4), (3, 1), (4, 1), (3, 4), (4, 3), (2, 3), (2, 4), (3, 2)] {
        let mut old = on_slots(was);
        let bytes = saved(&mut old.n);
        let new = on_slots(now).n.cell;
        assert_ne!(old.n.cell, new);
        let got = restored(new, &bytes);
        if was == 2 {
            let why = got.expect_err("a cell with two");
            assert!(why.contains("(--net)") || why.contains("machine clock"), "{why}");
            continue;
        }
        let mut got = got.unwrap_or_else(|why| panic!("{was} on {now}: {why}"));
        assert_eq!(got.cell, old.n.cell, "{was} on {now}");
        assert_eq!(got.user_plane.multi, old.n.user_plane.multi, "{was} on {now}");
        let again = saved(&mut got);
        assert_eq!(again, bytes, "{was} on {now}: kept again as it runs");
        assert_eq!(
            restored(new, &again).unwrap().cell,
            old.n.cell,
            "{was} on {now}: and once more"
        );
    }
    let mut odd = on_slots(1);
    odd.n.cell.pdch_tn = 6;
    let bytes = saved(&mut odd.n);
    let why = restored(on_slots(1).n.cell, &bytes).unwrap_err();
    assert!(why.contains("the cell's PDCH timeslot is 6"), "{why}");
}

/// A download that was under way on one timeslot comes whole in a network that has three.
#[test]
fn a_download_goes_on_after_a_load_into_a_cell_of_more_timeslots() {
    let mut ms = on_slots(1);
    let frame: Vec<u8> = (0..590u32).map(|i| (i * 7) as u8).collect();
    ms.n.gprs.dl.state = ngfxe_vnet::DlState::Data;
    ms.n.gprs.dl.tfi = 1;
    ms.n.gprs.dlq[0][..frame.len()].copy_from_slice(&frame);
    ms.n.gprs.dlq_len[0] = frame.len() as u16;
    ms.n.gprs.dlq_n = 1;
    ms.n.user_plane.dl.heard_at = u64::from(ms.fn_) * TPF; // the watch's start
    ms.listen(9);
    assert!(ms.frames.is_empty() && !ms.part.is_empty(), "in the middle of it");
    let bytes = saved(&mut ms.n);
    ms.n = restored(on_slots(3).n.cell, &bytes).unwrap();
    ms.listen(40);
    assert_eq!(ms.frames.first(), Some(&frame));
    assert!(ms.more.is_empty(), "one timeslot alone");
}
