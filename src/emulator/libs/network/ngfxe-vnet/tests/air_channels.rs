// SPDX-License-Identifier: MPL-2.0

//! Every logical channel of the burst front end, through the seeded channel (`ngfxe_um::modem`) and the reference
//! receiver. Down, an engine's block (seeded random octets) decodes (`ngfxe_gsm::coding`) to itself on the BCCH, CCCH,
//! SDCCH/8, SACCH/C8, FACCH/F (stealing flags included), TCH/F speech, SACCH/TF and PDCH. Up, the handset's SDCCH,
//! SACCH, FACCH/F and PDCH blocks reach the engine, its speech comes back from the echo far end, and access bursts (8
//! and 11 bits) are taken only in the cell's colour. Uplink bursts go through the modem too (`air::over_the_air`),
//! though the machine's uplink carries bits.

#[path = "support/air.rs"]
mod air;

use std::collections::{BTreeMap, VecDeque};

use ngfxe_bts::access::{Access, Refused};
use ngfxe_bts::schedule::{self, Combination, Down, Up};
use ngfxe_bts::speech::{Codec, ECHO_DELAY, Frame, Speech};
use ngfxe_bts::{AirConfig, Bts, Carried, Engine, Layout};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::burst::AccessSync;
use ngfxe_gsm::coding::interleave::{BURST, CODED, DiagonalRx, DiagonalTx, stolen};
use ngfxe_gsm::coding::pdtch::{self, Cs};
use ngfxe_gsm::coding::tch_afs::{self, Mode};
use ngfxe_gsm::coding::{Soft, facch, tch_fs, xcch};
use ngfxe_testkit::Rng;
use ngfxe_um::burst::{AirBurst, Kind, Link, Slot};
use ngfxe_um::{AirClock, AirL2, L2Block, PdchBlock, UmBlock, UmChan};

use air::Toy;

/// The kind of burst on timeslot `tn`.
fn kind_of(bts: &Bts, tn: u8) -> Kind {
    let b = bts.burst(tn);
    b.kind
}

/// The handset's gathered bursts of a block, by (TN, channel, sub, first frame).
type Gathered = BTreeMap<(u8, u8, u8, u32), [[Soft; BURST]; 4]>;

/// A traffic group on the air: its first frame, whether its block was stolen, each burst's (hl, hu).
type Group = (u32, bool, [(u8, u8); 4]);

/// Uplink blocks waiting to go, by (TN, first frame): the octets and the four bursts' coded bits.
type Pending = BTreeMap<(u8, u32), (L2Block, [[u8; BURST]; 4])>;

fn random_frame(rng: &mut Rng) -> Frame {
    core::array::from_fn(|_| rng.u8() & 1)
}

/// Every downlink channel's blocks decode to the engine's, over the air.
#[test]
fn every_downlink_channel_round_trips_over_the_air() {
    let l = air::layout();
    let mut rng = Rng::salted(0xD53_0001, 1);
    let mut toy = Toy::new(l, rng.u64());
    toy.tch = true;
    toy.steal = 3;
    let cfg = AirConfig {
        seed: rng.u64(),
        speech: Speech::Sequence,
        ..AirConfig::default()
    };
    let mut bts = Bts::new(&l, &cfg);
    let mut fx = Effects::default();
    let fmt = air::format(2);
    let mut gathered: Gathered = BTreeMap::new();
    let mut frames_fed: VecDeque<Frame> = VecDeque::new();
    let mut played: BTreeMap<u32, Frame> = BTreeMap::new(); // speech by its group's first frame
    let mut rx = DiagonalRx::new();
    let mut group: [[Soft; BURST]; 4] = [[Soft::ERASED; BURST]; 4];
    let mut prev_first: Option<u32> = None;
    let mut got: BTreeMap<&str, u32> = BTreeMap::new();
    let start = 51 * 26 * 5; // a few multiframes into the hyperframe
    for k in start..start + 520 {
        // keep the sequence source fed
        while bts.far_end().waiting() < 4 {
            let f = random_frame(&mut rng);
            assert!(bts.far_end().push(&f));
            frames_fed.push_back(f);
        }
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = bts.frame().unwrap();
        for tn in 0..4u8 {
            let comb = l.combination(tn);
            let d = schedule::down(comb, tn, fn_);
            let kind = kind_of(&bts, tn);
            if kind == Kind::Dummy || matches!(d, Down::Fcch | Down::Sch) {
                continue;
            }
            let h = air::listen(&mut bts, l.arfcn, tn, kind, &fmt);
            let bits = h.bits.expect("a normal burst is received");
            assert_eq!(
                &bits[..],
                &h.sent.unwrap()[..],
                "FN {fn_} TN {tn}: the receiver decides every bit"
            );
            let e = air::coded(&bits);
            match d {
                Down::Block { chan, sub, pos, first } => {
                    let key = (tn, chan as u8, sub, first);
                    gathered.entry(key).or_insert([[Soft::ERASED; BURST]; 4])[usize::from(pos)] = e;
                    if pos == 3 {
                        let bursts = gathered.remove(&key).unwrap();
                        let block = UmBlock {
                            arfcn: l.arfcn,
                            tn,
                            chan,
                            sub,
                            frame: first,
                        };
                        let sent = toy.sent(&block).expect("the engine sent a block there");
                        let dec = if chan == UmChan::Pdch {
                            pdtch::decode(&bursts).good().map(|b| {
                                assert_eq!(b.cs, Cs::Cs1, "the stealing flags say CS-1");
                                let mut l2 = [0u8; 23];
                                l2.copy_from_slice(b.as_slice());
                                l2
                            })
                        } else {
                            xcch::decode(&bursts).good()
                        };
                        assert_eq!(dec, Some(sent), "FN {fn_} TN {tn}: {chan:?} {sub}");
                        let name = match (tn, chan) {
                            (0, UmChan::Bcch) => "BCCH",
                            (0, _) => "CCCH",
                            (1, UmChan::Sdcch) => "SDCCH/8",
                            (1, _) => "SACCH/C8",
                            (2, _) => "SACCH/TF",
                            _ => "PDCH",
                        };
                        *got.entry(name).or_default() += 1;
                    }
                }
                Down::Traffic { pos, first } => {
                    if pos == 0 && bts.on_air(tn).what == Carried::Speech {
                        played.insert(first, frames_fed.pop_front().unwrap());
                    }
                    group[usize::from(pos)] = e;
                    if pos == 3 {
                        let (c, flags) = rx.push(&group);
                        group = [[Soft::ERASED; BURST]; 4];
                        if let Some(began) = prev_first {
                            let block = UmBlock {
                                arfcn: l.arfcn,
                                tn,
                                chan: UmChan::Facch,
                                sub: 0,
                                frame: began,
                            };
                            if stolen(&flags) {
                                let sent = toy.sent(&block).expect("a FACCH block was stolen there");
                                assert_eq!(facch::decode_coded(&c).good(), Some(sent), "FACCH at {began}");
                                *got.entry("FACCH/F").or_default() += 1;
                            } else {
                                assert_eq!(toy.sent(&block), None, "no FACCH block at {began}");
                                let d = tch_fs::decode(&c).good().expect("the speech frame passes its CRC");
                                assert_eq!(Some(&d), played.get(&began), "speech at {began}");
                                *got.entry("TCH/FS").or_default() += 1;
                            }
                        }
                        prev_first = Some(first);
                    }
                }
                _ => unreachable!("FN {fn_} TN {tn}: {d:?}"),
            }
        }
    }
    // 520 frames: ten 51-multiframes, twenty 26-multiframes, five 104-frame SACCH/TF cycles, ten 52-multiframes
    for (name, least) in [
        ("BCCH", 10),
        ("CCCH", 90),
        ("SDCCH/8", 80),
        ("SACCH/C8", 40),
        ("SACCH/TF", 4),
        ("FACCH/F", 35),
        ("TCH/FS", 75),
        ("PDCH", 115),
    ] {
        let n = got.get(name).copied().unwrap_or(0);
        assert!(n >= least, "{name}: {n} blocks round tripped, want {least}");
    }
}

/// A FACCH/F block sets hu(B) = 1 in the four bursts carrying its even bits and hl(B) = 1 in the four carrying its odd
/// bits (45.003 §4.2.5); a speech block's flags are 0 (§3.1.4). Checked on the BTS's bursts and, through the modem, by
/// the handset's majority rule.
#[test]
fn facch_steals_with_its_flags() {
    let l = air::layout();
    let mut toy = Toy::new(l, 3);
    toy.tch = true;
    toy.steal = 2; // every other traffic block
    let mut bts = Bts::new(&l, &AirConfig::default());
    let mut fx = Effects::default();
    let fmt = air::format(2);
    let mut groups: Vec<Group> = Vec::new();
    let mut heard: [[Soft; BURST]; 4] = [[Soft::ERASED; BURST]; 4];
    let mut rx = DiagonalRx::new();
    let mut verdicts = Vec::new();
    for k in 0..26 * 8 {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = bts.frame().unwrap();
        if let Down::Traffic { pos, first } = schedule::down(Combination::I, 2, fn_) {
            let b = *bts.burst(2);
            let (hl, hu) = (b.bits[60], b.bits[87]);
            if pos == 0 {
                groups.push((first, bts.on_air(2).what == Carried::Block, [(0, 0); 4]));
            }
            groups.last_mut().unwrap().2[usize::from(pos)] = (hl, hu);
            let h = air::listen(&mut bts, l.arfcn, 2, b.kind, &fmt);
            heard[usize::from(pos)] = air::coded(&h.bits.unwrap());
            if pos == 3 {
                let (_, flags) = rx.push(&heard);
                verdicts.push(stolen(&flags));
            }
        }
    }
    assert!(groups.len() >= 40);
    for w in groups.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        // group b's bursts: hl flags the block begun in a (its odd bits), hu the block begun in b (its even bits)
        for &(hl, hu) in &b.2 {
            assert_eq!(hu, u8::from(b.1), "group {}: hu", b.0);
            assert_eq!(hl, u8::from(a.1), "group {}: hl", b.0);
        }
    }
    let stolen_blocks = groups.iter().filter(|g| g.1).count();
    assert!(stolen_blocks >= 15 && stolen_blocks < groups.len());
    // the verdict on the block each group completes is the previous group's stealing
    for (i, v) in verdicts.iter().enumerate().skip(1) {
        assert_eq!(*v, groups[i - 1].1, "the block begun in group {}", groups[i - 1].0);
    }
}

/// The handset's SDCCH/8, SACCH/C8, PDCH and SACCH/TF blocks reach the engine as sent, at the block's first frame. A
/// burst with another training sequence is not taken; a block missing its last burst is decoded with it erased once
/// its last frame has passed; a CS-2 block is decoded, but a CS-1 engine does not take it.
#[test]
fn uplink_blocks_reach_the_engine() {
    let l = air::layout();
    let mut rng = Rng::salted(0xD53_0003, 3);
    let mut toy = Toy::new(l, 4);
    toy.tch = true;
    let mut bts = Bts::new(&l, &AirConfig::default());
    let mut fx = Effects::default();
    let tsc = l.tsc();
    let mut sent: Vec<(UmBlock, L2Block)> = Vec::new();
    let mut pending: Pending = BTreeMap::new();
    let mut dropped = None;
    for k in 0..520u64 {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = bts.frame().unwrap();
        for tn in [1u8, 2, 3] {
            let comb = l.combination(tn);
            let Up::Block { chan, sub, pos, first } = schedule::up(comb, tn, fn_) else {
                continue;
            };
            if pos == 0 {
                let mut l2 = [0u8; 23];
                for o in &mut l2 {
                    *o = rng.u8();
                }
                pending.insert((tn, first), (l2, xcch::encode(&l2)));
                sent.push((
                    UmBlock {
                        arfcn: l.arfcn,
                        tn,
                        chan,
                        sub,
                        frame: first,
                    },
                    l2,
                ));
            }
            let Some((_, e)) = pending.get(&(tn, first)) else {
                continue; // a block begun before the run
            };
            // one SDCCH block goes without its last burst
            if tn == 1 && chan == UmChan::Sdcch && sub == 5 && pos == 3 && dropped.is_none() {
                dropped = Some(first);
                continue;
            }
            let b = air::up_normal(l.arfcn, tn, fn_, &e[usize::from(pos)], tsc);
            bts.uplink(&mut toy, &mut fx, &air::over_the_air(&b, k * 8 + u64::from(tn)));
        }
    }
    let ups = toy.ups();
    // every block whose last burst came by the run's last frame (519) is up as sent; the one missing its last burst
    // needs a frame more
    let done: Vec<_> = sent
        .iter()
        .filter(|(b, _)| {
            let last = schedule::last_frame(l.combination(b.tn), b.chan, b.frame);
            if b.tn == 1 && Some(b.frame) == dropped {
                last < 519
            } else {
                last <= 519
            }
        })
        .copied()
        .collect();
    let mut ups_sorted = ups.clone();
    ups_sorted.sort_by_key(|(b, _)| (b.frame, b.tn));
    let mut done_sorted = done.clone();
    done_sorted.sort_by_key(|(b, _)| (b.frame, b.tn));
    assert_eq!(ups_sorted, done_sorted, "every uplink block reached the engine as sent");
    assert!(
        ups.iter().any(|(b, _)| Some(b.frame) == dropped && b.tn == 1),
        "the block missing a burst"
    );
    assert!(ups.iter().filter(|(b, _)| b.chan == UmChan::Pdch).count() >= 100);
    assert!(ups.iter().filter(|(b, _)| b.tn == 2 && b.chan == UmChan::Sacch).count() >= 4);
    assert_eq!(bts.stats().ul_bad, 0);

    // a burst with another training sequence is not taken; a CS-2 block is decoded and handed on through
    // `AirL2::pdch_ul`, which the toy (CS-1 only) does not take
    let before = bts.stats().ul_lost;
    let k = 520u64;
    bts.advance(&mut toy, &mut fx, air::tick(&l, k));
    let fn_ = bts.frame().unwrap();
    let e = xcch::encode(&[0x55; 23]);
    let wrong = air::up_normal(l.arfcn, 1, fn_, &e[0], (tsc + 3) & 7);
    bts.uplink(&mut toy, &mut fx, &air::over_the_air(&wrong, 1));
    assert_eq!(bts.stats().ul_lost, before + 1, "the wrong training sequence");
    let mut k = k;
    let (mut first, mut n) = (None, 0);
    let cs2 = pdtch::encode(Cs::Cs2, &[0x0F; 34]);
    while n < 4 {
        k += 1;
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = bts.frame().unwrap();
        if let Up::Block { pos, first: f, .. } = schedule::up(Combination::Xiii, 3, fn_) {
            if first.is_none() && pos != 0 {
                continue;
            }
            first = Some(f);
            let b = air::up_normal(l.arfcn, 3, fn_, &cs2[usize::from(pos)], tsc);
            bts.uplink(&mut toy, &mut fx, &air::over_the_air(&b, k));
            n += 1;
        }
    }
    assert_eq!(bts.stats().ul_pdch_cs, 1);
    assert!(
        !toy.ups()
            .iter()
            .any(|(b, _)| b.chan == UmChan::Pdch && Some(b.frame) == first),
        "the CS-2 block is not the engine's"
    );
}

/// TCH/F up: the handset's stolen, diagonally interleaved FACCH/F blocks reach the engine; its speech comes back down
/// from the echo far end [`ECHO_DELAY`] blocks later, bit for bit.
#[test]
fn the_tch_f_up_and_the_echo_back_down() {
    let l = air::layout();
    let mut rng = Rng::salted(0xD53_0004, 4);
    let mut toy = Toy::new(l, 5);
    toy.tch = true;
    let cfg = AirConfig {
        speech: Speech::Echo,
        seed: 7,
        ..AirConfig::default()
    };
    let mut bts = Bts::new(&l, &cfg);
    let mut fx = Effects::default();
    let fmt = air::format(2);
    let tsc = l.tsc();
    let mut tx = DiagonalTx::new();
    let mut up_bursts = [[0u8; BURST]; 4];
    // the handset's speech, by its block's first group index
    let mut spoke: BTreeMap<u32, Frame> = BTreeMap::new();
    let mut facch_sent: Vec<(u32, L2Block)> = Vec::new();
    let mut rx = DiagonalRx::new();
    let mut heard: [[Soft; BURST]; 4] = [[Soft::ERASED; BURST]; 4];
    let mut prev: Option<u32> = None;
    let (mut echoed, mut idle) = (0u32, 0u32);
    for k in 0..26 * 30u64 {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = bts.frame().unwrap();
        // up: a FACCH block every fifth block, speech otherwise
        if let Up::Traffic { pos, first } = schedule::up(Combination::I, 2, fn_) {
            if pos == 0 {
                let idx = schedule::group_index(first);
                let steal = idx.is_multiple_of(5);
                let c: [u8; CODED] = if steal {
                    let l2: L2Block = core::array::from_fn(|_| rng.u8());
                    facch_sent.push((first, l2));
                    facch::encode_coded(&l2)
                } else {
                    let d: Frame = core::array::from_fn(|_| rng.u8() & 1);
                    spoke.insert(idx, d);
                    tch_fs::encode(&d)
                };
                up_bursts = tx.push(&c, steal);
            }
            let b = air::up_normal(l.arfcn, 2, fn_, &up_bursts[usize::from(pos)], tsc);
            bts.uplink(&mut toy, &mut fx, &air::over_the_air(&b, k));
        }
        // down: the echo
        if let Down::Traffic { pos, first } = schedule::down(Combination::I, 2, fn_) {
            let kind = bts.burst(2).kind;
            let h = air::listen(&mut bts, l.arfcn, 2, kind, &fmt);
            heard[usize::from(pos)] = air::coded(&h.bits.unwrap());
            if pos == 3 {
                let (c, flags) = rx.push(&heard);
                if let Some(began) = prev {
                    assert!(!stolen(&flags));
                    let d = tch_fs::decode(&c).good().unwrap();
                    let idx = schedule::group_index(began);
                    let want = idx
                        .checked_sub(ECHO_DELAY)
                        .and_then(|i| spoke.get(&i))
                        .copied()
                        .unwrap_or([0; 260]);
                    assert_eq!(d, want, "the downlink block begun at {began}");
                    if want == [0; 260] {
                        idle += 1;
                    } else {
                        echoed += 1;
                    }
                }
                prev = Some(first);
            }
        }
    }
    // FACCH up: every block reached the engine at its first frame, but the one begun in the run's last group (frame
    // 775), still incomplete
    let ups = toy.ups();
    let facch_up: Vec<(u32, L2Block)> = ups
        .iter()
        .filter(|(b, _)| b.chan == UmChan::Facch)
        .map(|(b, l2)| (b.frame, *l2))
        .collect();
    let expect: Vec<(u32, L2Block)> = facch_sent.iter().filter(|(f, _)| *f < 775).copied().collect();
    assert_eq!(facch_up, expect, "the FACCH/F blocks up, at their first frames");
    // 179 blocks down: the first eight and the 36 whose echo would be a FACCH block's are idle
    assert!(echoed >= 130, "{echoed} speech frames echoed");
    assert!(idle <= ECHO_DELAY + 37, "{idle} idle frames");
    assert_eq!(bts.stats().ul_speech_bad, 0);
}

/// TCH/F with AMR in one codec mode: the echo far end returns the handset's TCH/AFS frames in the same mode, in-band
/// data CODEC_MODE_1, bit for bit.
#[test]
fn the_tch_afs_up_and_the_echo_back_down() {
    for mode in [Mode::Afs12_2, Mode::Afs5_9, Mode::Afs4_75] {
        let l = air::layout();
        let mut rng = Rng::salted(0xD61_0001, 1);
        let mut toy = Toy::new(l, 5);
        toy.tch = true;
        let cfg = AirConfig {
            speech: Speech::Echo,
            codec: Codec::Amr(mode),
            seed: 7,
            ..AirConfig::default()
        };
        let mut bts = Bts::new(&l, &cfg);
        let mut fx = Effects::default();
        let fmt = air::format(2);
        let tsc = l.tsc();
        let kd = mode.bits();
        let mut tx = DiagonalTx::new();
        let mut up_bursts = [[0u8; BURST]; 4];
        let mut spoke: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        let mut rx = DiagonalRx::new();
        let mut heard: [[Soft; BURST]; 4] = [[Soft::ERASED; BURST]; 4];
        let mut prev: Option<u32> = None;
        let mut echoed = 0u32;
        for k in 0..26 * 20u64 {
            bts.advance(&mut toy, &mut fx, air::tick(&l, k));
            let fn_ = bts.frame().unwrap();
            if let Up::Traffic { pos, first } = schedule::up(Combination::I, 2, fn_) {
                if pos == 0 {
                    let s: Vec<u8> = (0..kd).map(|_| rng.u8() & 1).collect();
                    spoke.insert(schedule::group_index(first), s.clone());
                    up_bursts = tx.push(&tch_afs::encode_speech(mode, &s, 0), false);
                }
                let b = air::up_normal(l.arfcn, 2, fn_, &up_bursts[usize::from(pos)], tsc);
                bts.uplink(&mut toy, &mut fx, &air::over_the_air(&b, k));
            }
            if let Down::Traffic { pos, first } = schedule::down(Combination::I, 2, fn_) {
                let kind = bts.burst(2).kind;
                let h = air::listen(&mut bts, l.arfcn, 2, kind, &fmt);
                heard[usize::from(pos)] = air::coded(&h.bits.unwrap());
                if pos == 3 {
                    let (c, flags) = rx.push(&heard);
                    if let Some(began) = prev {
                        assert!(!stolen(&flags));
                        let d = tch_afs::decode_speech(mode, &c).good().unwrap();
                        assert_eq!((d.mode, d.id), (mode, 0), "CODEC_MODE_1 in {mode:?}");
                        let idx = schedule::group_index(began);
                        if let Some(want) = idx.checked_sub(ECHO_DELAY).and_then(|i| spoke.get(&i)) {
                            assert_eq!(d.bits(), want.as_slice(), "{mode:?}: the block begun at {began}");
                            echoed += 1;
                        }
                    }
                    prev = Some(first);
                }
            }
        }
        assert!(echoed >= 90, "{mode:?}: {echoed} frames echoed");
        assert_eq!(bts.stats().ul_speech_bad, 0, "{mode:?}");
        assert!(bts.stats().ul_speech >= 100, "{mode:?}");
    }
}

/// Access bursts: an 8-bit one in the cell's colour reaches the engine's RACH with its frame; one coloured for another
/// BSIC is refused, naming that BSIC; an 11-bit one (TS0, TS1, TS2) is decoded but kept from the engine, whose RACH
/// takes 8 bits; a non-access burst on the RACH, or any burst on another carrier, is lost.
#[test]
fn access_bursts_are_taken_in_the_cells_colour() {
    let l = air::layout();
    let mut toy = Toy::new(l, 6);
    let mut bts = Bts::new(&l, &AirConfig::default());
    let mut fx = Effects::default();
    let mut rng = Rng::salted(0xD53_0005, 5);
    let mut k = 1000u64;
    let mut next = |bts: &mut Bts, toy: &mut Toy| {
        k += 1;
        bts.advance(toy, &mut fx, air::tick(&l, k));
        bts.frame().unwrap()
    };
    let mut fx2 = Effects::default();
    for _ in 0..64 {
        let ra = rng.u8();
        let fn_ = next(&mut bts, &mut toy);
        let b = air::up_access(l.arfcn, fn_, ra, l.bsic);
        bts.uplink(&mut toy, &mut fx2, &air::over_the_air(&b, u64::from(fn_)));
        assert_eq!(toy.rachs().last(), Some(&(l.arfcn, fn_, ra)));
    }
    let n = toy.rachs().len();
    for other in [0u8, 12, 14, 63] {
        let fn_ = next(&mut bts, &mut toy);
        let b = air::up_access(l.arfcn, fn_, 0x05, other);
        bts.uplink(&mut toy, &mut fx2, &air::over_the_air(&b, u64::from(fn_)));
        assert_eq!(bts.last_access(), Some(Err(Refused::Colour { bsic: other })));
    }
    assert_eq!(toy.rachs().len(), n, "no burst of another colour reached the RACH");
    assert_eq!(bts.stats().rach_colour, 4);
    for (value, sync) in [
        (0x5A5, AccessSync::Ts0),
        (0x7FF, AccessSync::Ts1),
        (0x123, AccessSync::Ts2),
    ] {
        let fn_ = next(&mut bts, &mut toy);
        let b = air::up_access_ext(l.arfcn, fn_, value, l.bsic, sync);
        bts.uplink(&mut toy, &mut fx2, &air::over_the_air(&b, u64::from(fn_)));
        let v = bts.last_access().unwrap().unwrap();
        assert_eq!((v.access, v.sync, v.distance), (Access::Eleven(value), sync, 0));
    }
    assert_eq!(toy.rachs().len(), n, "11-bit bursts are not the engine's");
    assert_eq!(bts.stats().rach_11, 3);
    // a normal burst where an access burst belongs, and an access burst on another carrier
    let lost = bts.stats().ul_lost;
    let fn_ = next(&mut bts, &mut toy);
    let slot = Slot {
        arfcn: l.arfcn,
        tn: 0,
        frame: fn_,
        link: Link::Uplink,
    };
    bts.uplink(&mut toy, &mut fx2, &air::over_the_air(&AirBurst::dummy(slot), 2));
    assert!(matches!(bts.last_access(), Some(Err(Refused::NotAccess { .. }))));
    bts.uplink(&mut toy, &mut fx2, &air::up_access(l.arfcn + 1, fn_, 0x05, l.bsic));
    assert_eq!(bts.stats().ul_lost, lost + 2);
    assert_eq!(toy.rachs().len(), n);
}

/// An engine whose PDCH sends and takes blocks in coding scheme `cs` (random octets, bits past the block 0) and logs
/// them; the toy elsewhere.
struct Schemes {
    toy: Toy,
    cs: Cs,
    rng: Rng,
    sent: Vec<(UmBlock, PdchBlock)>,
    took: Vec<(UmBlock, PdchBlock)>,
}

impl AirL2 for Schemes {
    fn rxlev(&self, arfcn: u16) -> i32 {
        self.toy.rxlev(arfcn)
    }
    fn sync(&self, arfcn: u16) -> Option<u8> {
        self.toy.sync(arfcn)
    }
    fn clock(&mut self, now: u64) -> AirClock {
        self.toy.clock(now)
    }
    fn dl(&mut self, fx: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        self.toy.dl(fx, b, l2)
    }
    fn ul(&mut self, fx: &mut Effects, b: &UmBlock, l2: &L2Block) {
        self.toy.ul(fx, b, l2);
    }
    fn rach(&mut self, fx: &mut Effects, arfcn: u16, frame: u32, ra: u8) {
        self.toy.rach(fx, arfcn, frame, ra);
    }
    fn pdch_dl(&mut self, _: &mut Effects, b: &UmBlock, blk: &mut PdchBlock) -> bool {
        *blk = PdchBlock {
            cs: self.cs,
            ..PdchBlock::default()
        };
        let bits = self.cs.bits();
        for (k, o) in blk.octets[..self.cs.octets()].iter_mut().enumerate() {
            let keep = (bits - 8 * k).min(8); // bits past the block (the last octet's high ones, 44.004 §7.10) are 0
            *o = self.rng.u8() & (0xFF_u8 >> (8 - keep));
        }
        self.sent.push((*b, *blk));
        true
    }
    fn pdch_ul(&mut self, _: &mut Effects, b: &UmBlock, blk: &PdchBlock) {
        self.took.push((*b, *blk));
    }
}

impl Engine for Schemes {
    fn layout(&self) -> Layout {
        self.toy.layout()
    }
    fn tch_active(&self) -> bool {
        self.toy.tch_active()
    }
}

/// A front end goes on in the cell and the scheme it was kept with, and saves them again: one timeslot in CS-1 loaded
/// where a new one has three in CS-4, and the other way round. The network behind it is told the scheme. A cell with
/// GPRS and one without, or a timeslot another channel has, refuse.
#[test]
fn a_load_goes_on_on_the_timeslots_and_in_the_scheme_of_the_snapshot() {
    let of = |tn: Option<u8>, more: u8, cs: Cs| {
        let l = Layout {
            pdch_tn: tn,
            pdch_more: more,
            ..air::layout()
        };
        let cfg = AirConfig {
            cs,
            pdchs: 1 + more.count_ones() as u8,
            ..AirConfig::default()
        };
        let mut bts = Bts::new(&l, &cfg);
        let mut net = Toy::new(l, 7);
        let mut fx = Effects::default();
        for k in 0..60 {
            bts.advance(&mut net, &mut fx, air::tick(&l, k));
        }
        bts
    };
    let section = ngfxe_bts::state::SECTION.name;
    let one = || of(Some(3), 0, Cs::Cs1);
    let three = || of(Some(4), 0b10_1000, Cs::Cs4);
    let four = || of(Some(5), 0b101_1000, Cs::Cs4);
    let with = |slots: u8| match slots {
        1 => one(),
        3 => three(),
        _ => four(),
    };
    for (old, new) in [(1, 3), (3, 1), (4, 3), (1, 4)] {
        let (mut old, mut new) = (with(old), with(new));
        let bytes = ngfxe_emu_state::save(section, &mut old).unwrap();
        ngfxe_emu_state::load(section, &mut new, &bytes).unwrap_or_else(|e| panic!("{}", e.why));
        assert_eq!((new.layout(), new.config()), (old.layout(), old.config()));
        for tn in 0..8 {
            assert_eq!(new.burst(tn), old.burst(tn), "timeslot {tn}");
        }
        assert_eq!(
            ngfxe_emu_state::save(section, &mut new).unwrap(),
            bytes,
            "kept again as it runs"
        );
    }
    for (mut old, mut new) in [(of(None, 0, Cs::Cs1), one()), (one(), of(None, 0, Cs::Cs1))] {
        let bytes = ngfxe_emu_state::save(section, &mut old).unwrap();
        let why = ngfxe_emu_state::load(section, &mut new, &bytes).unwrap_err().why;
        assert!(why.contains("the cell's PDCH timeslot (--net gprs)"), "{why}");
    }
    let bytes = ngfxe_emu_state::save(section, &mut of(Some(2), 0, Cs::Cs1)).unwrap();
    let why = ngfxe_emu_state::load(section, &mut three(), &bytes).unwrap_err().why;
    assert!(why.contains("the cell's PDCH timeslot (--net gprs) is 2"), "{why}");

    // the network's own copy of the scheme, which it does not save
    let cell = ngfxe_vnet::VnetCell {
        gprs: true,
        stream: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..ngfxe_vnet::VnetCell::default()
    };
    let mut net = ngfxe_vnet::Vnet::new(&ngfxe_vnet::NetConfig {
        cs: Cs::Cs4,
        ..ngfxe_vnet::NetConfig::new(cell.with_pdchs(3), 26_000_000)
    });
    let clip = net.user_plane.ip.stream_mut().map(|s| s.clip.mode());
    let bytes = ngfxe_emu_state::save(section, &mut one()).unwrap();
    let mut v = ngfxe_emu_state::Loader::new(section, &bytes);
    three().visit_with(&mut net, &mut v);
    assert!(v.into_error().is_none());
    assert_eq!(net.pdch_cs, Cs::Cs1);
    assert_ne!(
        net.user_plane.ip.stream_mut().map(|s| s.clip.mode()),
        clip,
        "the clip's mode with it"
    );
}

/// A call under way goes on in the codec it was assigned, whatever the network assigns by now, and is kept again with it;
/// the next call has the network's. With no call the network's is assigned at once. The far end's speech is the
/// machine's own.
#[test]
fn a_call_goes_on_in_its_codec_and_the_next_has_the_networks() {
    let section = ngfxe_bts::state::SECTION.name;
    let mut net = ngfxe_vnet::Vnet::new(&ngfxe_vnet::NetConfig::new(ngfxe_vnet::VnetCell::default(), 26_000_000));
    let l = Engine::layout(&net);
    let of = |codec, speech| {
        let cfg = AirConfig {
            codec,
            speech,
            ..AirConfig::default()
        };
        Bts::new(&l, &cfg)
    };
    let run = |bts: &mut Bts, net: &mut ngfxe_vnet::Vnet, from: u64| {
        let mut fx = Effects::default();
        for k in from..from + 60 {
            bts.advance(net, &mut fx, air::tick(&l, k));
        }
    };
    let load = |bts: &mut Bts, net: &mut ngfxe_vnet::Vnet, bytes: &[u8]| {
        let mut v = ngfxe_emu_state::Loader::new(section, bytes);
        bts.visit_with(net, &mut v);
        assert_eq!(v.remaining(), 0);
        if let Some(e) = v.into_error() {
            panic!("{}", e.why);
        }
    };
    let now = Codec::Amr(Mode::Afs12_2);
    let up = |net: &mut ngfxe_vnet::Vnet, on: bool| {
        let d = &mut net.ded[ngfxe_vnet::SUBCH];
        (d.active, d.chan, d.tn) = (on, ngfxe_vnet::CHAN_TCHF, l.tch_tn);
    };
    up(&mut net, true);
    let mut old = of(Codec::Efr, Speech::Echo);
    run(&mut old, &mut net, 0);
    let kept = ngfxe_emu_state::save(section, &mut old).unwrap();
    let mut new = of(now, Speech::Idle);
    load(&mut new, &mut net, &kept);
    assert_eq!((new.codec(), new.config().codec), (Codec::Efr, now));
    assert_eq!(new.config().speech, Speech::Idle);
    // kept again, on a network that assigns a third
    let again = ngfxe_emu_state::save(section, &mut new).unwrap();
    let mut third = of(Codec::Fr, Speech::Idle);
    load(&mut third, &mut net, &again);
    assert_eq!(third.codec(), Codec::Efr);
    run(&mut third, &mut net, 60);
    assert_eq!(third.codec(), Codec::Efr, "the call goes on");
    // the call ends
    up(&mut net, false);
    run(&mut third, &mut net, 120);
    assert_eq!(third.codec(), Codec::Fr);
    // kept with no call
    run(&mut old, &mut net, 60);
    let kept = ngfxe_emu_state::save(section, &mut old).unwrap();
    let mut new = of(now, Speech::Idle);
    load(&mut new, &mut net, &kept);
    assert_eq!(new.codec(), now);
}

/// PDCH blocks in each coding scheme. Down, the engine's block is coded in its scheme (named by the stealing flags) and
/// read back from the bursts; up, a block is decoded, handed to the engine in its scheme and counted.
#[test]
fn pdch_blocks_go_in_each_coding_scheme() {
    for (k, cs) in Cs::ALL.into_iter().enumerate() {
        let l = air::layout();
        let mut net = Schemes {
            toy: Toy::new(l, 40 + k as u64),
            cs,
            rng: Rng::salted(9, k as u64),
            sent: Vec::new(),
            took: Vec::new(),
        };
        let mut fx = Effects::default();
        let mut bts = Bts::new(&l, &AirConfig::default());
        let tsc = l.tsc();
        let (mut checked, mut kk) = (0, 0u64);
        while checked < 6 {
            kk += 1;
            bts.advance(&mut net, &mut fx, air::tick(&l, kk));
            let fn_ = bts.frame().unwrap();
            // a block begun before the front end's first frame is not on the air
            if let Down::Block { pos: 3, first, .. } = schedule::down(Combination::Xiii, 3, fn_)
                && kk > 8
            {
                let o = bts.on_air(3);
                assert!(
                    o.what == Carried::Block && o.block.frame == first && o.pdch.cs == cs,
                    "{cs:?}"
                );
                let rx: [[Soft; BURST]; 4] =
                    core::array::from_fn(|b| core::array::from_fn(|i| Soft::from_bit(o.e[b][i])));
                let got = pdtch::decode(&rx).good().expect("the block decodes");
                let (_, sent) = net.sent.iter().rev().find(|(b, _)| b.frame == first).copied().unwrap();
                assert_eq!((got.cs, got.as_slice()), (cs, sent.as_slice()), "{cs:?} down");
                assert_eq!(o.l2[..], sent.octets[..23]);
                checked += 1;
            }
        }
        assert_eq!(
            bts.stats().dl_pdch_cs,
            if cs == Cs::Cs1 { 0 } else { net.sent.len() as u32 }
        );
        // up: one block of the scheme through the modem
        let mut blk = PdchBlock {
            cs,
            ..PdchBlock::default()
        };
        blk.octets[..cs.bits() / 8].fill(0x5A);
        let bursts = pdtch::encode(cs, blk.as_slice());
        let (mut first, mut n) = (None, 0);
        while n < 4 {
            kk += 1;
            bts.advance(&mut net, &mut fx, air::tick(&l, kk));
            let fn_ = bts.frame().unwrap();
            if let Up::Block { pos, first: f, .. } = schedule::up(Combination::Xiii, 3, fn_) {
                if first.is_none() && pos != 0 {
                    continue;
                }
                first = Some(f);
                let b = air::up_normal(l.arfcn, 3, fn_, &bursts[usize::from(pos)], tsc);
                bts.uplink(&mut net, &mut fx, &air::over_the_air(&b, kk));
                n += 1;
            }
        }
        bts.advance(&mut net, &mut fx, air::tick(&l, kk + 8));
        assert_eq!(net.took.len(), 1, "{cs:?} up");
        let (b, got) = net.took[0];
        assert_eq!((b.chan, Some(b.frame), got), (UmChan::Pdch, first, blk), "{cs:?} up");
        assert_eq!(bts.stats().ul_pdch_cs, u32::from(cs != Cs::Cs1));
        if cs != Cs::Cs1 {
            assert_eq!(bts.uplink_pdch_log(), &[(b, blk)]);
            // a load keeps nothing of the state before it: the front end equals a fresh one loaded alike
            let section = ngfxe_bts::state::SECTION.name;
            let mut fresh = Bts::new(&l, &AirConfig::default());
            let saved = ngfxe_emu_state::save(section, &mut fresh).unwrap();
            ngfxe_emu_state::load(section, &mut bts, &saved).unwrap();
            let mut twin = Bts::new(&l, &AirConfig::default());
            ngfxe_emu_state::load(section, &mut twin, &saved).unwrap();
            assert_eq!(bts.uplink_pdch_log(), &[], "{cs:?}: the log before the load");
            assert_eq!(bts, twin, "{cs:?}");
        }
    }
}
