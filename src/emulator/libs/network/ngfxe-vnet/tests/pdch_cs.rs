// SPDX-License-Identifier: MPL-2.0

//! The PDCH's coding schemes through the radio boundary: `cell`'s `test_gprs_attach` with the network's data blocks in
//! CS-2, CS-3 and CS-4 ([`Vnet::pdch_cs`], LLE mode's `--net cs=`). The IMMEDIATE ASSIGNMENT commands the scheme (for
//! the TLLI blocks too), as do the PACKET UPLINK ACK/NACKs; the ATTACH REQUEST goes up and the ATTACH ACCEPT comes down
//! in the scheme's blocks, the same frame as in CS-1; control blocks stay CS-1. CS-1 matches the 23-octet boundary's
//! run block for block.

use ngfxe_emu_core::Effects;
use ngfxe_gsm::rlcmac;
use ngfxe_gsm::tdma;
use ngfxe_um::{Cs, PdchBlock};
use ngfxe_vnet::{AirL2, GmmState, Lines, NetConfig, UmBlock, UmChan, Vnet, VnetCell};

/// The handset's ATTACH REQUEST as an LLC frame (the data of `cell`'s three CS-1 blocks, 43 octets), its TLLI and its
/// PACKET CONTROL ACKNOWLEDGEMENT.
const FRAME: [u8; 43] = [
    0x01, 0xC0, 0x01, 0x08, 0x01, 0x02, 0xE5, 0x40, 0x71, 0x07, 0x02, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76,
    0x98, 0x00, 0xF0, 0x00, 0x00, 0xFF, 0x00, 0x0B, 0x15, 0xF3, 0x82, 0x33, 0x4C, 0x22, 0x32, 0x26, 0x44, 0xA1, 0x90,
    0x17, 0x16, 0xC4, 0x60, 0x2B,
];
const TLLI: u32 = 0x7C00_0008;
const PCA: [u8; 23] = [
    0x40, 0x05, 0xF0, 0x00, 0x00, 0x23, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    0x2B, 0x2B, 0x2B, 0x2B,
];

/// A block's whole octets in `cs` (45.003 §5.1's bits over eight).
fn whole(cs: Cs) -> usize {
    cs.bits() / 8
}

/// The ATTACH REQUEST in uplink data blocks of `cs` as the handset cuts it: TFI 3, the TLLI in the first, the
/// countdown to 0, a length indicator where the frame ends (CS-1: `cell`'s three blocks, byte for byte).
fn blocks(cs: Cs) -> Vec<PdchBlock> {
    let n = whole(cs);
    let mut cuts = Vec::new();
    let mut off = 0usize;
    while off < FRAME.len() {
        let room = n - 3 - if off == 0 { 4 } else { 0 };
        let take = (FRAME.len() - off).min(room);
        // a frame that would end exactly at the block's end goes on into the next (no singular length indicator)
        let take = if take == room && off + take == FRAME.len() {
            take - 1
        } else {
            take
        };
        cuts.push((off, take));
        off += take;
    }
    let last = cuts.len() - 1;
    cuts.iter()
        .enumerate()
        .map(|(k, &(off, take))| {
            let mut b = PdchBlock {
                cs,
                ..PdchBlock::default()
            };
            b.octets[..n].fill(0x2B);
            b.octets[0] = ((last - k).min(15) as u8) << 2; // CV
            b.octets[1] = (3 << 1) | u8::from(k == 0); // TFI 3, TI
            let ends = k == last;
            b.octets[2] = ((k as u8) << 1) | u8::from(!ends); // BSN, E (0: a length indicator follows)
            let mut p = 3;
            if ends {
                b.octets[3] = ((take as u8) << 2) | 1;
                p = 4;
            }
            if k == 0 {
                b.octets[p..p + 4].copy_from_slice(&TLLI.to_be_bytes());
                p += 4;
            }
            b.octets[p..p + take].copy_from_slice(&FRAME[off..off + take]);
            b
        })
        .collect()
}

/// What one attach showed.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    /// The IMMEDIATE ASSIGNMENT's CHANNEL_CODING_COMMAND and TLLI_BLOCK_CHANNEL_CODING, and the PACKET UPLINK
    /// ACK/NACKs' command.
    ia_ccc: u8,
    ia_tlli: u8,
    puan_ccc: Vec<u8>,
    /// The downlink data blocks' schemes, and the LLC frame they carried.
    dl_cs: Vec<Cs>,
    frame: Vec<u8>,
    /// Every downlink control block went in CS-1.
    ctl_cs1: bool,
    /// The acks and assignments, in order.
    order: Vec<&'static str>,
    /// The IMMEDIATE ASSIGNMENT but for its coding fields.
    ia: [u8; 23],
}

fn attach(cs: Cs) -> Seen {
    let c = VnetCell {
        gprs: true,
        ..VnetCell::default()
    };
    let mut n = Vnet::new(&NetConfig::new(c, 26_000_000));
    n.pdch_cs = cs;
    let mut fx = Effects::default();
    n.rach(&mut fx, 62, 2206, 0x79);
    assert_eq!(n.agch_n, 1);
    let mut ia = n.agch[0];
    // the IA Rest Octets from octet 12: H H 00, 1, TFI (5), POLLING, 0, USF (3), USF_GRANULARITY, P0: then the command
    // and the TLLI blocks' coding
    let (ia_ccc, ia_tlli) = ((ia[14] >> 5) & 3, (ia[14] >> 4) & 1);
    ia[14] &= !0x70;
    let mut pfn = 2230u32;
    let mut period = |n: &mut Vnet, up: Option<PdchBlock>| -> PdchBlock {
        let (sub, first) = loop {
            pfn += 1;
            if let Some(end) = tdma::pdch_block_end(pfn) {
                break end;
            }
        };
        let b = UmBlock {
            arfcn: 62,
            tn: 3,
            chan: UmChan::Pdch,
            sub,
            frame: first,
        };
        if let Some(u) = up {
            n.pdch_ul(&mut fx, &b, &u);
        }
        let mut d = PdchBlock::default();
        assert!(n.pdch_dl(&mut fx, &b, &mut d));
        d
    };
    let mut seen = Seen {
        ia_ccc,
        ia_tlli,
        puan_ccc: Vec::new(),
        dl_cs: Vec::new(),
        frame: Vec::new(),
        ctl_cs1: true,
        order: Vec::new(),
        ia,
    };
    let look = |d: &PdchBlock, seen: &mut Seen| {
        if d.octets[0] >> 6 == 1 {
            seen.ctl_cs1 &= d.cs == Cs::Cs1;
            if d.octets[1] >> 2 == rlcmac::PUAN {
                seen.puan_ccc.push(d.octets[3] >> 6);
                // FINAL_ACK_INDICATION follows the command
                seen.order
                    .push(if d.octets[3] & 0x20 != 0 { "PUAN final" } else { "PUAN" });
            } else if d.octets[1] >> 2 == rlcmac::PDA {
                seen.order.push("PDA");
            }
        } else if d.octets[0] >> 6 == 0 {
            seen.dl_cs.push(d.cs);
            let b = &d.octets[..whole(d.cs)];
            if b[2] & 1 == 1 {
                seen.frame.extend_from_slice(&b[3..]);
            } else {
                let li = usize::from(b[3] >> 2);
                seen.frame.extend_from_slice(&b[4..4 + li]);
            }
        }
    };
    let ups = blocks(cs);
    for b in &ups {
        let d = period(&mut n, Some(*b)); // the first answered: contention resolution
        look(&d, &mut seen);
    }
    // the last block again, twice, as the handset sends it while its final ack is owed (the TLLI in a CS-4 one)
    for _ in 0..2 {
        let d = period(&mut n, ups.last().copied());
        look(&d, &mut seen);
    }
    let g = &n.gprs;
    assert_eq!(g.n_llc_ul, 1, "{cs:?}: the ATTACH REQUEST whole");
    assert!(g.sgsn.gmm == GmmState::Accepted && g.sgsn.n_attach == 1, "{cs:?}");
    let mut pca = false;
    for _ in 0..40 {
        let up = (!pca && n.gprs.ul.fin).then(|| {
            pca = true;
            PdchBlock::cs1(&PCA)
        });
        let d = period(&mut n, up);
        look(&d, &mut seen);
        if n.gprs.n_llc_dl == 1 {
            break;
        }
    }
    assert_eq!(n.gprs.n_llc_dl, 1, "{cs:?}: the ATTACH ACCEPT sent");
    seen
}

#[test]
fn the_attach_runs_in_each_coding_scheme() {
    let cs1 = attach(Cs::Cs1);
    assert_eq!(
        (cs1.ia_ccc, cs1.ia_tlli, cs1.dl_cs.len(), cs1.frame.len()),
        (0, 0, 2, 26)
    );
    // contention resolution, downlink assignment, final ack; in CS-4 too, whose one block holds the whole ATTACH
    // REQUEST (the resolution first and not final, then the assignment the ATTACH ACCEPT waits for)
    assert_eq!(cs1.order[..3], ["PUAN", "PDA", "PUAN final"]);
    assert!(cs1.puan_ccc.iter().all(|&c| c == 0) && !cs1.puan_ccc.is_empty());
    for (k, cs) in [Cs::Cs2, Cs::Cs3, Cs::Cs4].into_iter().enumerate() {
        let s = attach(cs);
        let code = k as u8 + 1;
        assert_eq!(
            (s.ia_ccc, s.ia_tlli),
            (code, 1),
            "{cs:?}: the IMMEDIATE ASSIGNMENT commands the scheme, the TLLI blocks' too"
        );
        assert_eq!(s.ia, cs1.ia, "{cs:?}: and differs in nothing else");
        assert!(
            !s.puan_ccc.is_empty() && s.puan_ccc.iter().all(|&c| c == code),
            "{cs:?}: the acks command it"
        );
        assert_eq!(
            s.dl_cs,
            vec![cs],
            "{cs:?}: the ATTACH ACCEPT in one data block of the scheme"
        );
        assert_eq!(s.frame, cs1.frame, "{cs:?}: the same frame");
        assert!(s.ctl_cs1, "{cs:?}: control blocks in CS-1");
        assert_eq!(s.order[..3], ["PUAN", "PDA", "PUAN final"], "{cs:?}");
    }
}

/// CS-1 through the scheme-carrying calls is the 23-octet boundary's run, block for block.
#[test]
fn cs1_through_the_pdch_calls_is_the_l2_boundary_s() {
    let c = VnetCell {
        gprs: true,
        ..VnetCell::default()
    };
    let traced = NetConfig {
        lines: Lines {
            trace: true,
            host: false,
        },
        ..NetConfig::new(c, 26_000_000)
    };
    let (mut a, mut b) = (Vnet::new(&traced), Vnet::new(&traced));
    let (mut fa, mut fb) = (Effects::default(), Effects::default());
    a.rach(&mut fa, 62, 2206, 0x79);
    b.rach(&mut fb, 62, 2206, 0x79);
    let mut pfn = 2230u32;
    let ups: Vec<[u8; 23]> = blocks(Cs::Cs1).iter().map(|b| b.l2().unwrap()).collect();
    for k in 0..30 {
        let (sub, first) = loop {
            pfn += 1;
            if let Some(end) = tdma::pdch_block_end(pfn) {
                break end;
            }
        };
        let blk = UmBlock {
            arfcn: 62,
            tn: 3,
            chan: UmChan::Pdch,
            sub,
            frame: first,
        };
        let up = ups.get(k).copied().or_else(|| a.gprs.ul.fin.then_some(PCA));
        if let Some(u) = up {
            a.ul(&mut fa, &blk, &u);
            b.pdch_ul(&mut fb, &blk, &PdchBlock::cs1(&u));
        }
        let (mut x, mut y) = ([0u8; 23], PdchBlock::default());
        assert_eq!(a.dl(&mut fa, &blk, &mut x), b.pdch_dl(&mut fb, &blk, &mut y));
        assert_eq!((y.cs, y.l2()), (Cs::Cs1, Some(x)), "block {k}");
    }
    assert_eq!(a.gprs, b.gprs);
    let lines = |fx: &mut Effects| {
        let mut v = Vec::new();
        fx.drain_diags(|d| v.push(format!("{d:?}")));
        v
    };
    let (la, lb) = (lines(&mut fa), lines(&mut fb));
    assert!(la.len() > 30, "the protocol trace: {}", la.len());
    assert_eq!(la, lb, "the same trace");
}
