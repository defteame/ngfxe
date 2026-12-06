// SPDX-License-Identifier: MPL-2.0

//! The virtual network through its burst front end, as a handset meets it on the air. A test handset in place of the
//! DSP finds the FCCH by its tone, decodes the SCH (BSIC and frame), reads SI 1–4, sends an access burst, takes its
//! IMMEDIATE ASSIGNMENT and, on the SDCCH/8, registers, reads SI 5 and SI 6 on the SACCH/C8 and is released. Every
//! block goes through 45.003's coding, the seeded channel and the reference receiver; the engine is unchanged. Two
//! runs match byte for byte, and the front end's section saved mid-way restores into a twin that goes on the same.

#[path = "support/air.rs"]
mod air;

use std::collections::BTreeMap;

use ngfxe_bts::schedule::{self, Combination, Down, Up};
use ngfxe_bts::{AirConfig, Bts, Engine};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::coding::interleave::BURST;
use ngfxe_gsm::coding::{Soft, sch, xcch};
use ngfxe_gsm::{burst as layout, tdma};
use ngfxe_um::burst::Kind;
use ngfxe_um::iq::IqFormat;
use ngfxe_um::modem::demod;
use ngfxe_um::{L2Block, UmChan};
use ngfxe_vnet::{NetConfig, Vnet, VnetCell};

/// Where the handset is on the ladder.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Rung {
    /// Listening on TS0 for the FCCH's tone.
    Fcch,
    /// The frame after the FCCH: the SCH.
    Sch,
    /// Reading the BCCH until SI 1–4 have come.
    Bcch,
    /// Sending the access burst.
    Rach,
    /// Reading the CCCH for its IMMEDIATE ASSIGNMENT.
    Agch,
    /// On the SDCCH/8 subchannel the assignment named.
    Sdcch,
    /// Released.
    Done,
}

/// The test handset: its receiver, what it has learnt, a LAPDm link on SAPI 0 (enough to register), and what it read.
struct Ms {
    fmt: IqFormat,
    rung: Rung,
    /// The frame counter, set from the SCH (45.010 §4) and counted on.
    fn_ms: Option<u32>,
    bsic: Option<u8>,
    si: [bool; 5],
    rach_fn: u32,
    sub: u8,
    tn: u8,
    /// Downlink bursts gathered, by (TN, channel, sub, first frame).
    rx: BTreeMap<(u8, u8, u8, u32), [[Soft; BURST]; 4]>,
    /// The uplink block being sent (its coded bursts), by its first frame.
    tx: Option<(u32, [[u8; BURST]; 4])>,
    /// LAPDm, SAPI 0 (the handset sends no I frame): V(R), the next frame to send, the L3 message being
    /// reassembled, the messages taken.
    vr: u8,
    send: Option<L2Block>,
    l3: Vec<u8>,
    msgs: Vec<Vec<u8>>,
    ua: bool,
    released: bool,
    sacch: [u32; 2],
    /// Downlink blocks decoded (none may fail).
    blocks: u32,
}

/// An MS command frame on SAPI 0: control `ctl`, information `info`.
fn frame(ctl: u8, info: &[u8]) -> L2Block {
    let mut f = [0x2Bu8; 23];
    f[0] = 0x01;
    f[1] = ctl;
    f[2] = ((info.len() as u8) << 2) | 0x01;
    f[3..3 + info.len()].copy_from_slice(info);
    f
}

/// LOCATION UPDATING REQUEST, IMSI 001010123456789 (`cell`'s).
const LUR: [u8; 18] = [
    0x05, 0x08, 0x70, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x33, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];

/// An idle uplink SACCH block, as HLE mode sends: the layer-1 header (power level 5, timing advance 0) and a fill
/// frame.
const SACCH_IDLE: L2Block = [
    0x05, 0x00, 0x01, 0x03, 0x01, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];

impl Ms {
    fn new() -> Ms {
        Ms {
            fmt: air::format(2),
            rung: Rung::Fcch,
            fn_ms: None,
            bsic: None,
            si: [false; 5],
            rach_fn: 0,
            sub: 0,
            tn: 0,
            rx: BTreeMap::new(),
            tx: None,
            vr: 0,
            send: None,
            l3: Vec::new(),
            msgs: Vec::new(),
            ua: false,
            released: false,
            sacch: [0; 2],
            blocks: 0,
        }
    }

    /// Takes one burst of a block on `tn`; returns the block's 23 octets once all four are in (a block whose first
    /// burst was missed is skipped).
    fn gather(&mut self, bts: &mut Bts, tn: u8, chan: UmChan, sub: u8, pos: u8, first: u32) -> Option<L2Block> {
        let key = (tn, chan as u8, sub, first);
        if pos != 0 && !self.rx.contains_key(&key) {
            return None;
        }
        let kind = bts.burst(tn).kind;
        assert!(
            matches!(kind, Kind::Normal { .. }),
            "a {chan:?} burst on TN {tn}: {kind:?}"
        );
        let arfcn = bts.layout().arfcn;
        let h = air::listen(bts, arfcn, tn, kind, &self.fmt);
        self.rx.entry(key).or_insert([[Soft::ERASED; BURST]; 4])[usize::from(pos)] = air::coded(&h.bits?);
        if pos != 3 {
            return None;
        }
        let bursts = self.rx.remove(&key)?;
        let l2 = xcch::decode(&bursts).good();
        assert!(l2.is_some(), "the {chan:?} block begun at {first} decodes");
        self.blocks += 1;
        l2
    }

    /// A downlink SDCCH frame from the network: UA, I frames (acknowledged with RR, reassembled), fill.
    fn lapdm(&mut self, b: &L2Block) {
        let ctl = b[1];
        if ctl & 0xEF == 0x63 {
            // UA
            if self.released {
                self.rung = Rung::Done;
            } else {
                assert_eq!(&b[3..3 + LUR.len()], &LUR, "the UA echoes the SABM's information");
                self.ua = true;
            }
            return;
        }
        if ctl & 0x01 != 0 {
            return; // S frames and U frames with nothing for us (the fill is a UI frame)
        }
        assert_eq!((ctl >> 1) & 7, self.vr, "N(S) = V(R)");
        let len = usize::from(b[2] >> 2);
        self.l3.extend_from_slice(&b[3..3 + len]);
        self.vr = (self.vr + 1) & 7;
        self.send = Some(frame((self.vr << 5) | 0x01, &[])); // RR
        if b[2] & 0x02 == 0 {
            let m = core::mem::take(&mut self.l3);
            if m.len() >= 2 && m[0] == 0x06 && m[1] == 0x0D {
                // CHANNEL RELEASE: after the RR, DISC
                self.released = true;
            }
            self.msgs.push(m);
        }
    }

    /// One frame of the handset: what it hears and sends.
    fn frame(&mut self, bts: &mut Bts, net: &mut Vnet, fx: &mut Effects) {
        let l = *bts.layout();
        let fn_ = bts.frame().unwrap();
        if let Some(f) = self.fn_ms.as_mut() {
            *f = tdma::fn_add(*f, 1);
            assert_eq!(*f, fn_, "the handset's frame counter keeps the network's");
        }
        match self.rung {
            Rung::Fcch => {
                let h = air::listen(bts, l.arfcn, 0, Kind::FrequencyCorrection, &self.fmt);
                let hz = demod::tone_hz(&h.iq, &self.fmt, h.start, 0);
                if (hz - 67_708).abs() <= 200 {
                    self.rung = Rung::Sch;
                }
            }
            Rung::Sch => {
                let h = air::listen(bts, l.arfcn, 0, Kind::Synchronization, &self.fmt);
                let mut s = [Soft::ERASED; 148];
                for (s, &b) in s.iter_mut().zip(&h.bits.expect("the SCH")) {
                    *s = Soft::from_bit(b);
                }
                let info = sch::decode(&layout::synchronization_rx(&s))
                    .good()
                    .expect("the SCH decodes");
                self.bsic = Some(info.bsic);
                // the counter is advanced at the top of the next frame: set it to this one
                self.fn_ms = Some(info.rfn.frame());
                assert_eq!(info.rfn.frame(), fn_, "45.010 §4: the SCH's frame");
                self.rung = Rung::Bcch;
            }
            Rung::Bcch | Rung::Agch => {
                if let Down::Block { chan, sub, pos, first } = schedule::down(Combination::Iv, 0, fn_) {
                    let want = if self.rung == Rung::Bcch {
                        UmChan::Bcch
                    } else {
                        UmChan::Ccch
                    };
                    if chan == want
                        && let Some(b) = self.gather(bts, 0, chan, sub, pos, first)
                    {
                        if self.rung == Rung::Bcch {
                            let t = match b[2] {
                                0x19 => 1,
                                0x1A => 2,
                                0x1B => 3,
                                0x1C => 4,
                                other => panic!("an SI type 0x{other:02X} on the BCCH"),
                            };
                            if t == 3 {
                                // SI 3: the cell identity 1, the LAI 001-01 LAC 1 (44.018 §9.1.35)
                                assert_eq!(&b[3..10], &[0x00, 0x01, 0x00, 0xF1, 0x10, 0x00, 0x01]);
                            }
                            self.si[t] = true;
                            if self.si[1..].iter().all(|&s| s) {
                                self.rung = Rung::Rach;
                            }
                        } else if b[2] == 0x3F && b[7] == 0x05 {
                            // IMMEDIATE ASSIGNMENT for our RA, the request reference our frame (44.018 §10.5.2.30)
                            let (t1p, t3, t2) = (
                                u32::from(b[8] >> 3),
                                (u32::from(b[8] & 7) << 3) | u32::from(b[9] >> 5),
                                u32::from(b[9] & 0x1F),
                            );
                            assert_eq!(tdma::fn_from_reduced(t1p, t3, t2, fn_), self.rach_fn);
                            assert_eq!(b[5] >> 5, l.bsic & 7, "TSC = BCC");
                            self.sub = (b[4] >> 3) & 7;
                            self.tn = b[4] & 7;
                            assert_eq!(self.tn, l.sdcch_tn);
                            self.send = Some(frame(0x3F, &LUR)); // SABM with the LU REQUEST
                            self.rung = Rung::Sdcch;
                        }
                    }
                }
            }
            Rung::Rach => {
                let b = air::up_access(l.arfcn, fn_, 0x05, self.bsic.unwrap());
                bts.uplink(net, fx, &air::over_the_air(&b, u64::from(fn_)));
                self.rach_fn = fn_;
                self.rung = Rung::Agch;
            }
            Rung::Sdcch => self.dedicated(bts, net, fx, fn_),
            Rung::Done => {}
        }
    }

    fn dedicated(&mut self, bts: &mut Bts, net: &mut Vnet, fx: &mut Effects, fn_: u32) {
        let l = *bts.layout();
        let tsc = l.tsc();
        if let Down::Block { chan, sub, pos, first } = schedule::down(Combination::Vii, self.tn, fn_)
            && sub == self.sub
            && let Some(b) = self.gather(bts, self.tn, chan, sub, pos, first)
        {
            match chan {
                UmChan::Sdcch => self.lapdm(&b),
                _ => {
                    // SI 5 or SI 6 in a UI frame behind the layer-1 header (44.018 §9.1.37, §9.1.40)
                    assert_eq!((b[0], b[1]), (0x05, 0x00), "the SACCH's layer-1 header");
                    match b[6] {
                        0x1D => self.sacch[0] += 1,
                        0x1E => self.sacch[1] += 1,
                        other => panic!("SACCH message 0x{other:02X}"),
                    }
                }
            }
        }
        if let Up::Block { chan, sub, pos, first } = schedule::up(Combination::Vii, self.tn, fn_)
            && sub == self.sub
        {
            if pos == 0 {
                let l2 = if chan == UmChan::Sacch {
                    Some(SACCH_IDLE)
                } else if let Some(f) = self.send.take() {
                    if self.released && f[1] & 0x0F == 0x01 {
                        // the RR of the CHANNEL RELEASE goes; the DISC follows it
                        self.send = Some(frame(0x53, &[]));
                    }
                    Some(f)
                } else {
                    None
                };
                self.tx = l2.map(|l2| (first, xcch::encode(&l2)));
            }
            if let Some((f, bursts)) = self.tx
                && f == first
            {
                let b = air::up_normal(l.arfcn, self.tn, fn_, &bursts[usize::from(pos)], tsc);
                bts.uplink(net, fx, &air::over_the_air(&b, u64::from(fn_)));
            }
        }
    }
}

/// Runs the ladder for up to `frames` frames from absolute frame `start`, with `ber_ppm` raw bit errors; returns the
/// handset, the network and the front end.
fn ladder(start: u64, frames: u64, ber_ppm: u32) -> (Box<Ms>, Box<Vnet>, Box<Bts>) {
    let cell = VnetCell::default();
    let mut net = Box::new(Vnet::new(&NetConfig::new(cell, 26_000_000)));
    let cfg = AirConfig {
        ber_ppm,
        seed: 0x5EED,
        ..AirConfig::default()
    };
    let mut bts = Box::new(Bts::new(&net.layout(), &cfg));
    let mut fx = Effects::default();
    let mut ms = Box::new(Ms::new());
    let l = *bts.layout();
    for k in start..start + frames {
        bts.advance(&mut *net, &mut fx, air::tick(&l, k));
        ms.frame(&mut bts, &mut net, &mut fx);
        if ms.rung == Rung::Done {
            break;
        }
    }
    (ms, net, bts)
}

#[test]
fn a_handset_registers_over_the_air() {
    let (ms, net, bts) = ladder(51 * 26 * 3 + 17, 51 * 40, 0);
    assert_eq!(
        ms.rung,
        Rung::Done,
        "the ladder's last rung: the channel released and the DISC answered"
    );
    assert_eq!(ms.bsic, Some(VnetCell::default().bsic));
    assert!(ms.ua, "the SABM was answered");
    // the network's side
    assert!(net.sub.registered);
    assert_eq!(ngfxe_gsm::ie::cstr(&net.sub.imsi), b"001010123456789");
    assert_eq!((net.n_rach, net.n_assign, net.n_lu_accept), (1, 1, 1));
    let types: Vec<(u8, u8)> = ms.msgs.iter().map(|m| (m[0], m[1])).collect();
    assert_eq!(
        types,
        [(0x05, 0x02), (0x05, 0x32), (0x06, 0x0D)],
        "LOCATION UPDATING ACCEPT, MM INFORMATION, CHANNEL RELEASE"
    );
    assert!(
        ms.sacch[0] >= 1 && ms.sacch[1] >= 1,
        "SI 5 and SI 6 on the SACCH: {:?}",
        ms.sacch
    );
    let s = bts.stats();
    assert_eq!(s.rach, 1);
    assert_eq!(s.ul_bad, 0);
    assert!(s.ul_blocks >= 6, "the handset's blocks up: {}", s.ul_blocks);
    // the subchannel is free again
    assert!(!net.ded.iter().any(|d| d.active));
    // SI 1-4, the CCCH until the grant, the SDCCH's UA, three messages, fill and the last UA, the SACCH's
    assert!(ms.blocks >= 15, "{} blocks decoded on the way", ms.blocks);
}

/// Two runs of the ladder match: the handset's messages, the network, and the front end with its section. The front
/// end saved mid-way restores into a twin that goes on the same; a section of another cell is refused.
#[test]
fn the_ladder_is_deterministic_and_its_state_restores() {
    let (a_ms, a_net, a_bts) = ladder(51 * 26 * 9 + 5, 51 * 40, 0);
    let (b_ms, b_net, b_bts) = ladder(51 * 26 * 9 + 5, 51 * 40, 0);
    assert_eq!(a_ms.msgs, b_ms.msgs);
    assert_eq!(a_net, b_net);
    assert_eq!(a_bts, b_bts);
    let sec = |b: &mut Bts| ngfxe_emu_state::save(ngfxe_bts::state::SECTION.name, b).unwrap();
    let (mut a_bts, mut b_bts) = (a_bts, b_bts);
    assert_eq!(sec(&mut a_bts), sec(&mut b_bts));
    drop((a_ms, a_net, a_bts, b_ms, b_net, b_bts));

    // saved mid-way, restored into a twin, both run on
    let cell = VnetCell::default();
    let l = Vnet::new(&NetConfig::new(cell, 26_000_000)).layout();
    let cfg = AirConfig {
        ber_ppm: 20_000,
        seed: 99,
        ..AirConfig::default()
    };
    let mut toy_a = air::Toy::new(l, 11);
    toy_a.tch = true;
    toy_a.steal = 4;
    let mut a = Bts::new(&l, &cfg);
    let mut fx = Effects::default();
    let fmt = air::format(2);
    for k in 0..300 {
        a.advance(&mut toy_a, &mut fx, air::tick(&l, k));
        let mut iq = vec![ngfxe_um::iq::Iq::default(); 316];
        a.receive(l.arfcn, (k % 4) as u8, &fmt, 0, &mut iq);
    }
    let saved = ngfxe_emu_state::save(ngfxe_bts::state::SECTION.name, &mut a).unwrap();
    let mut b = Bts::new(&l, &cfg);
    ngfxe_emu_state::load(ngfxe_bts::state::SECTION.name, &mut b, &saved).unwrap();
    assert_eq!(a, b, "the twin holds what was saved, the bursts on the air rebuilt");
    let mut toy_b = toy_a.clone();
    for k in 300..700 {
        a.advance(&mut toy_a, &mut fx, air::tick(&l, k));
        b.advance(&mut toy_b, &mut fx, air::tick(&l, k));
        let (mut ia, mut ib) = (
            vec![ngfxe_um::iq::Iq::default(); 316],
            vec![ngfxe_um::iq::Iq::default(); 316],
        );
        a.receive(l.arfcn, (k % 4) as u8, &fmt, 0, &mut ia);
        b.receive(l.arfcn, (k % 4) as u8, &fmt, 0, &mut ib);
        assert_eq!(air::digest(&ia), air::digest(&ib), "frame {k}: the same samples");
    }
    assert_eq!(a, b);
    // another cell's section is refused, naming the BSIC
    let other = ngfxe_bts::Layout { bsic: 12, ..l };
    let mut c = Bts::new(&other, &cfg);
    let e = ngfxe_emu_state::load(ngfxe_bts::state::SECTION.name, &mut c, &saved).unwrap_err();
    assert!(e.why.contains("BSIC"), "{}", e.why);
}

/// `Vnet` as an `Engine`: its layout is its cell's (a PDCH only with GPRS), and its TCH/F is up exactly while a TCH/F
/// dedicated channel is active on the cell's TCH timeslot.
#[test]
fn the_network_is_an_engine() {
    let mut cell = VnetCell::default();
    let net = Vnet::new(&NetConfig::new(cell, 26_000_000));
    let l = net.layout();
    assert_eq!(
        (
            l.arfcn,
            l.bsic,
            l.sdcch_tn,
            l.tch_tn,
            l.pdch_tn,
            l.rxlev_dbm,
            l.ticks_per_frame
        ),
        (62, 13, 1, 2, None, -62, 120_000)
    );
    assert_eq!(l.combination(0), Combination::Iv);
    assert_eq!(l.combination(1), Combination::Vii);
    assert_eq!(l.combination(2), Combination::I);
    assert_eq!(l.combination(3), Combination::None);
    cell.gprs = true;
    cell.rxlev_dbm = -95;
    let mut net = Vnet::new(&NetConfig::new(cell, 26_000_000));
    assert_eq!((net.layout().pdch_tn, net.layout().rxlev_dbm), (Some(3), -95));
    assert_eq!(net.layout().combination(3), Combination::Xiii);
    assert!(!net.tch_active());
    // an SDCCH/8 subchannel up is not the TCH/F; a TCH/F up is
    net.ded[0].active = true;
    net.ded[0].chan = ngfxe_vnet::CHAN_SDCCH8;
    net.ded[0].tn = 1;
    assert!(!net.tch_active());
    net.ded[4].active = true;
    net.ded[4].chan = ngfxe_vnet::CHAN_TCHF;
    net.ded[4].tn = 2;
    assert!(net.tch_active());
    net.ded[4].tn = 5;
    assert!(!net.tch_active(), "a TCH/F on another timeslot is not the cell's");
}
