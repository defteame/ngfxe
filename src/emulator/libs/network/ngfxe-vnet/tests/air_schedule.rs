// SPDX-License-Identifier: MPL-2.0

//! The burst front end's scheduler against 3GPP TS 45.002's multiframe tables, typed here frame by frame from the
//! clause and independent of `schedule`'s arithmetic (clause 7 Table 3 for combinations IV and VII, Table 1 for TCH/F
//! and its SACCH/TF, §6.3.2.2 for the 52-multiframe). Checked: every frame of every cycle both ways; the engine asked
//! for each channel at each block's first frame only; its clock set at each frame's start; the FCCH and SCH in place,
//! the SCH giving its frame; dummy bursts wherever nothing is scheduled.

#[path = "support/air.rs"]
mod air;

use ngfxe_bts::schedule::{self, Combination, Down, Up};
use ngfxe_bts::{AirConfig, Bts};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::burst::Rfn;
use ngfxe_gsm::coding::sch;
use ngfxe_gsm::tdma;
use ngfxe_um::UmChan;
use ngfxe_um::burst::Kind;
use ngfxe_um::modem::demod;

use air::{Call, Toy};

/// Combination IV's TS0 downlink over one 51-multiframe (45.002 clause 7 Table 3): F the FCCH, S the SCH, B the
/// BCCH norm, Cn CCCH block n, - idle. Its uplink is the RACH in every frame.
const IV_DOWN: [&str; 51] = [
    "F", "S", "B", "B", "B", "B", "C0", "C0", "C0", "C0", // 0-9
    "F", "S", "C1", "C1", "C1", "C1", "C2", "C2", "C2", "C2", // 10-19
    "F", "S", "C3", "C3", "C3", "C3", "C4", "C4", "C4", "C4", // 20-29
    "F", "S", "C5", "C5", "C5", "C5", "C6", "C6", "C6", "C6", // 30-39
    "F", "S", "C7", "C7", "C7", "C7", "C8", "C8", "C8", "C8", // 40-49
    "-",  // 50
];

/// Combination VII downlink over the 102-frame cycle (Table 3): Dn SDCCH/8 subchannel n, An its SACCH/C8.
const VII_DOWN: [&str; 102] = [
    "D0", "D0", "D0", "D0", "D1", "D1", "D1", "D1", "D2", "D2", "D2", "D2", "D3", "D3", "D3", "D3", "D4", "D4", "D4",
    "D4", "D5", "D5", "D5", "D5", "D6", "D6", "D6", "D6", "D7", "D7", "D7", "D7", "A0", "A0", "A0", "A0", "A1", "A1",
    "A1", "A1", "A2", "A2", "A2", "A2", "A3", "A3", "A3", "A3", "-", "-", "-", // 0-50
    "D0", "D0", "D0", "D0", "D1", "D1", "D1", "D1", "D2", "D2", "D2", "D2", "D3", "D3", "D3", "D3", "D4", "D4", "D4",
    "D4", "D5", "D5", "D5", "D5", "D6", "D6", "D6", "D6", "D7", "D7", "D7", "D7", "A4", "A4", "A4", "A4", "A5", "A5",
    "A5", "A5", "A6", "A6", "A6", "A6", "A7", "A7", "A7", "A7", "-", "-", "-", // 51-101
];

/// Combination VII uplink over the 102-frame cycle (Table 3): the SACCH/C8 of the cycle before in frames 0–11.
const VII_UP: [&str; 102] = [
    "A5", "A5", "A5", "A5", "A6", "A6", "A6", "A6", "A7", "A7", "A7", "A7", "-", "-", "-", "D0", "D0", "D0", "D0",
    "D1", "D1", "D1", "D1", "D2", "D2", "D2", "D2", "D3", "D3", "D3", "D3", "D4", "D4", "D4", "D4", "D5", "D5", "D5",
    "D5", "D6", "D6", "D6", "D6", "D7", "D7", "D7", "D7", "A0", "A0", "A0", "A0", // 0-50
    "A1", "A1", "A1", "A1", "A2", "A2", "A2", "A2", "A3", "A3", "A3", "A3", "-", "-", "-", "D0", "D0", "D0", "D0",
    "D1", "D1", "D1", "D1", "D2", "D2", "D2", "D2", "D3", "D3", "D3", "D3", "D4", "D4", "D4", "D4", "D5", "D5", "D5",
    "D5", "D6", "D6", "D6", "D6", "D7", "D7", "D7", "D7", "A4", "A4", "A4", "A4", // 51-101
];

/// The TCH/F's traffic groups over one 26-multiframe (Table 1: the blocks B0–B5 of TCH/FS begin at frames 0, 4, 8,
/// 13, 17 and 21, each over eight bursts): Gn group n, A the SACCH/TF, - idle, for an even timeslot.
const I_EVEN: [&str; 26] = [
    "G0", "G0", "G0", "G0", "G1", "G1", "G1", "G1", "G2", "G2", "G2", "G2", "A", // 0-12
    "G3", "G3", "G3", "G3", "G4", "G4", "G4", "G4", "G5", "G5", "G5", "G5", "-", // 13-25
];

/// The SACCH/TF's four bursts by timeslot (Table 1), FN mod 104 in order B0..B3.
const SACCH_TF: [[u32; 4]; 8] = [
    [12, 38, 64, 90],
    [25, 51, 77, 103],
    [38, 64, 90, 12],
    [51, 77, 103, 25],
    [64, 90, 12, 38],
    [77, 103, 25, 51],
    [90, 12, 38, 64],
    [103, 25, 51, 77],
];

/// The 52-multiframe (§6.3.2.2): Bn radio block n, T the PTCCH, - idle.
const XIII: [&str; 52] = [
    "B0", "B0", "B0", "B0", "B1", "B1", "B1", "B1", "B2", "B2", "B2", "B2", "T", // 0-12
    "B3", "B3", "B3", "B3", "B4", "B4", "B4", "B4", "B5", "B5", "B5", "B5", "-", // 13-25
    "B6", "B6", "B6", "B6", "B7", "B7", "B7", "B7", "B8", "B8", "B8", "B8", "T", // 26-38
    "B9", "B9", "B9", "B9", "B10", "B10", "B10", "B10", "B11", "B11", "B11", "B11", "-", // 39-51
];

/// The table's token for a downlink burst.
fn token_of_down(d: Down) -> String {
    match d {
        Down::Fcch => String::from("F"),
        Down::Sch => String::from("S"),
        Down::Block { chan: UmChan::Bcch, .. } => String::from("B"),
        Down::Block {
            chan: UmChan::Ccch,
            sub,
            ..
        } => format!("C{sub}"),
        Down::Block {
            chan: UmChan::Sdcch,
            sub,
            ..
        } => format!("D{sub}"),
        Down::Block {
            chan: UmChan::Sacch,
            sub,
            ..
        } => format!("A{sub}"),
        Down::Block {
            chan: UmChan::Pdch,
            sub,
            ..
        } => format!("B{sub}"),
        Down::Block { chan, .. } => format!("{chan:?}?"),
        Down::Traffic { .. } => String::from("G"),
        Down::Ptcch => String::from("T"),
        Down::Idle => String::from("-"),
    }
}

fn token_of_up(u: Up) -> String {
    match u {
        Up::Rach => String::from("R"),
        Up::Block {
            chan: UmChan::Sdcch,
            sub,
            ..
        } => format!("D{sub}"),
        Up::Block {
            chan: UmChan::Sacch,
            sub,
            ..
        } => format!("A{sub}"),
        Up::Block {
            chan: UmChan::Pdch,
            sub,
            ..
        } => format!("B{sub}"),
        Up::Block { chan, .. } => format!("{chan:?}?"),
        Up::Traffic { .. } => String::from("G"),
        Up::Ptcch => String::from("T"),
        Up::Idle => String::from("-"),
    }
}

/// The start of the run of equal tokens holding entry `i`: a block's first frame in the table.
fn run_start(table: &[&str], i: usize) -> usize {
    let mut s = i;
    while s > 0 && table[s - 1] == table[i] {
        s -= 1;
    }
    s
}

/// Two cycles at the hyperframe's start, a few multiframes in, and across its end (every cycle divides the
/// hyperframe, so the tables wrap with it).
fn frames(cycle: u32) -> impl Iterator<Item = u32> {
    let bases = [0, 51 * 26 * 7, tdma::HYPERFRAME - cycle];
    bases
        .into_iter()
        .flat_map(move |b| (0..2 * cycle).map(move |k| (b + k) % tdma::HYPERFRAME))
}

#[test]
fn combinations_iv_and_vii_are_the_tables() {
    for fn_ in frames(102) {
        let t = IV_DOWN[(fn_ % 51) as usize];
        let d = schedule::down(Combination::Iv, 0, fn_);
        assert_eq!(token_of_down(d), t, "IV down, FN {fn_}");
        if let Down::Block { pos, first, .. } = d {
            let s = run_start(&IV_DOWN, (fn_ % 51) as usize) as u32;
            assert_eq!(u32::from(pos), fn_ % 51 - s, "IV down, FN {fn_}: the burst's place");
            assert_eq!(first, tdma::fn_add(fn_, -i64::from(pos)));
        }
        assert_eq!(schedule::up(Combination::Iv, 0, fn_), Up::Rach, "IV up, FN {fn_}");

        let i = (fn_ % 102) as usize;
        let d = schedule::down(Combination::Vii, 1, fn_);
        assert_eq!(token_of_down(d), VII_DOWN[i], "VII down, FN {fn_}");
        if let Down::Block { pos, first, .. } = d {
            assert_eq!(usize::from(pos), i - run_start(&VII_DOWN, i), "VII down, FN {fn_}");
            assert_eq!(first, tdma::fn_add(fn_, -i64::from(pos)));
        }
        let u = schedule::up(Combination::Vii, 1, fn_);
        assert_eq!(token_of_up(u), VII_UP[i], "VII up, FN {fn_}");
        if let Up::Block { pos, first, .. } = u {
            // no run of the tables straddles the cycle's frame 0
            assert_eq!(usize::from(pos), i - run_start(&VII_UP, i), "VII up, FN {fn_}");
            assert_eq!(first, tdma::fn_add(fn_, -i64::from(pos)));
        }
    }
}

#[test]
fn the_tch_f_and_its_sacch_tf_are_table_1() {
    for tn in 0..8u8 {
        for fn_ in frames(104) {
            let f26 = (fn_ % 26) as usize;
            let sacch_here = SACCH_TF[usize::from(tn)].iter().position(|&f| f == fn_ % 104);
            // an odd timeslot has its SACCH in frame 25 and idles in 12: the even table with the two swapped
            let token = if tn % 2 == 0 {
                I_EVEN[f26]
            } else {
                match f26 {
                    12 => "-",
                    25 => "A",
                    _ => I_EVEN[f26],
                }
            };
            for (dir, got) in [
                ("down", token_of_down(schedule::down(Combination::I, tn, fn_))),
                ("up", token_of_up(schedule::up(Combination::I, tn, fn_))),
            ] {
                let want = if token.starts_with('G') { "G" } else { token };
                // the SACCH/TF is subchannel 0 of the SACCH
                let got = if got == "A0" { String::from("A") } else { got };
                assert_eq!(got, want, "TCH/F TN {tn} {dir}, FN {fn_}");
            }
            match schedule::down(Combination::I, tn, fn_) {
                Down::Block { chan, pos, first, .. } => {
                    assert_eq!(chan, UmChan::Sacch);
                    assert_eq!(
                        sacch_here,
                        Some(usize::from(pos)),
                        "TN {tn} FN {fn_}: the SACCH/TF's burst"
                    );
                    assert_eq!(first % 104, SACCH_TF[usize::from(tn)][0], "TN {tn} FN {fn_}");
                    assert_eq!(tdma::fn_sub(fn_, first), 26 * u32::from(pos));
                }
                Down::Traffic { pos, first } => {
                    assert_eq!(sacch_here, None);
                    assert_eq!(usize::from(pos), f26 - run_start(&I_EVEN, f26), "TN {tn} FN {fn_}");
                    assert_eq!(first, tdma::fn_add(fn_, -i64::from(pos)));
                }
                _ => assert_eq!(sacch_here, None, "TN {tn} FN {fn_}: an idle frame"),
            }
        }
    }
}

#[test]
fn the_pdch_is_the_52_multiframe() {
    for fn_ in frames(52) {
        let i = (fn_ % 52) as usize;
        let d = schedule::down(Combination::Xiii, 3, fn_);
        assert_eq!(token_of_down(d), XIII[i], "XIII down, FN {fn_}");
        assert_eq!(
            token_of_up(schedule::up(Combination::Xiii, 3, fn_)),
            XIII[i],
            "XIII up, FN {fn_}"
        );
        if let Down::Block { pos, first, .. } = d {
            assert_eq!(usize::from(pos), i - run_start(&XIII, i));
            assert_eq!(first, tdma::fn_add(fn_, -i64::from(pos)));
            // `tdma`'s block ends (the HLE's) agree
            if pos == 3 {
                assert_eq!(tdma::pdch_block_end(fn_).map(|(_, f)| f), Some(first));
            }
        }
    }
    for fn_ in frames(51) {
        assert_eq!(schedule::down(Combination::None, 5, fn_), Down::Idle);
        assert_eq!(schedule::up(Combination::None, 5, fn_), Up::Idle);
    }
}

/// The BTS asks the engine for each channel at each block's first frame only, sets its clock at each frame's start,
/// and fills the carrier's other bursts as the tables say.
#[test]
fn every_channel_is_pushed_every_block_period() {
    let l = air::layout();
    let mut toy = Toy::new(l, 1);
    toy.tch = true;
    toy.steal = 3;
    let mut bts = Bts::new(&l, &AirConfig::default());
    let mut fx = Effects::default();
    // 5304 frames: every cycle (51, 102, 104, 52) whole, from frame 0
    let n = 5304u64;
    for k in 0..n {
        let before = toy.log.len();
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let fn_ = k as u32;
        let calls = &toy.log[before..];
        assert_eq!(calls[0], Call::Clock(air::tick(&l, k)), "FN {fn_}: the clock first");
        // the blocks the tables begin in this frame, in timeslot order
        let mut want = Vec::new();
        let t3 = (fn_ % 51) as usize;
        if run_start(&IV_DOWN, t3) == t3 && matches!(IV_DOWN[t3].as_bytes()[0], b'B' | b'C') {
            let chan = if IV_DOWN[t3] == "B" { UmChan::Bcch } else { UmChan::Ccch };
            let sub = IV_DOWN[t3][1..].parse::<u8>().unwrap_or(0);
            want.push((0u8, chan, sub));
        }
        let i = (fn_ % 102) as usize;
        if run_start(&VII_DOWN, i) == i && VII_DOWN[i] != "-" {
            let chan = if VII_DOWN[i].starts_with('D') {
                UmChan::Sdcch
            } else {
                UmChan::Sacch
            };
            want.push((1, chan, VII_DOWN[i][1..].parse().unwrap()));
        }
        if fn_ % 104 == SACCH_TF[2][0] {
            want.push((2, UmChan::Sacch, 0));
        }
        let f26 = (fn_ % 26) as usize;
        if I_EVEN[f26].starts_with('G') && run_start(&I_EVEN, f26) == f26 {
            want.push((2, UmChan::Facch, 0));
        }
        let j = (fn_ % 52) as usize;
        if XIII[j].starts_with('B') && run_start(&XIII, j) == j {
            want.push((3, UmChan::Pdch, XIII[j][1..].parse().unwrap()));
        }
        let got: Vec<(u8, UmChan, u8)> = calls[1..]
            .iter()
            .map(|c| match c {
                Call::Dl(b, _) => {
                    assert_eq!(b.frame, fn_, "FN {fn_}: a block is asked for at its first frame");
                    assert_eq!(b.arfcn, l.arfcn);
                    (b.tn, b.chan, b.sub)
                }
                other => panic!("FN {fn_}: {other:?}"),
            })
            .collect();
        assert_eq!(got, want, "FN {fn_}");
        // the bursts: the tables' kinds, dummies where nothing is scheduled
        for tn in 0..8u8 {
            let b = bts.burst(tn);
            assert_eq!((b.slot.tn, b.slot.frame, b.slot.arfcn), (tn, fn_, l.arfcn));
            let want = match tn {
                0 => match IV_DOWN[t3] {
                    "F" => Kind::FrequencyCorrection,
                    "S" => Kind::Synchronization,
                    "-" => Kind::Dummy,
                    _ => Kind::Normal { tsc: 5 },
                },
                1 if VII_DOWN[i] == "-" => Kind::Dummy,
                2 if !I_EVEN[f26].starts_with('G') && I_EVEN[f26] != "A" => Kind::Dummy,
                // the SACCH/TF's bursts before its first block has begun are dummies
                2 if I_EVEN[f26] == "A" && k < u64::from(SACCH_TF[2][0]) => Kind::Dummy,
                3 if !XIII[j].starts_with('B') => Kind::Dummy,
                1..=3 => Kind::Normal { tsc: 5 },
                _ => Kind::Dummy,
            };
            assert_eq!(b.kind, want, "FN {fn_} TN {tn}");
            assert_eq!(b.power_cdbm, -6150, "the cell's level, centred in its RXLEV class");
        }
    }
    let s = bts.stats();
    assert_eq!(s.frames, n as u32);
    // per 5304 frames: TS0 104 multiframes × 10 blocks, TS1 104 × 12, TS2 51 SACCH/TF blocks and a third of
    // 204 × 6 traffic groups stolen, TS3 102 × 12
    assert_eq!(s.dl_blocks, 1040 + 1248 + 51 + 1224 / 3 + 1224, "blocks coded");
    assert_eq!(s.dl_speech, 1224 - 1224 / 3);
}

/// The FCCH is an unmodulated tone 1625/24 kHz above the carrier; the SCH in the next frame carries the BSIC and its
/// own frame's reduced frame number, from which a mobile sets its frame counter (45.010 §4).
#[test]
fn fcch_and_sch_say_where_the_cell_and_the_frame_are() {
    let l = air::layout();
    let fmt = air::format(4);
    for base in [0u64, 51 * 26 * 2047 - 102, u64::from(tdma::HYPERFRAME) - 60] {
        let mut toy = Toy::new(l, 2);
        let mut bts = Bts::new(&l, &AirConfig::default());
        let mut fx = Effects::default();
        let mut schs = 0;
        for k in base..base + 102 {
            bts.advance(&mut toy, &mut fx, air::tick(&l, k));
            let fn_ = bts.frame().unwrap();
            assert_eq!(u64::from(fn_), k % u64::from(tdma::HYPERFRAME));
            match fn_ % 51 {
                t3 if t3 % 10 == 0 && t3 < 50 => {
                    assert_eq!(bts.burst(0).kind, Kind::FrequencyCorrection);
                    assert!(bts.burst(0).bits.iter().all(|&b| b == 0), "the FCCH's bits are 0");
                    let h = air::listen(&mut bts, l.arfcn, 0, Kind::FrequencyCorrection, &fmt);
                    let hz = demod::tone_hz(&h.iq, &fmt, h.start, 0);
                    assert!((hz - 67_708).abs() <= 10, "FN {fn_}: the FCCH's tone at {hz} Hz");
                }
                t3 if t3 % 10 == 1 => {
                    let h = air::listen(&mut bts, l.arfcn, 0, Kind::Synchronization, &fmt);
                    let bits = h.bits.expect("the SCH is received");
                    let mut s = [ngfxe_gsm::coding::Soft::from_bit(0); 148];
                    for (s, &b) in s.iter_mut().zip(&bits) {
                        *s = ngfxe_gsm::coding::Soft::from_bit(b);
                    }
                    let info = sch::decode(&ngfxe_gsm::burst::synchronization_rx(&s))
                        .good()
                        .expect("the SCH passes its parity");
                    assert_eq!(info.bsic, l.bsic);
                    assert_eq!(info.rfn, Rfn::of_frame(fn_).unwrap());
                    assert_eq!(info.rfn.frame(), fn_, "FN {fn_}: 45.010 §4's frame from the SCH");
                    schs += 1;
                }
                _ => {}
            }
        }
        assert_eq!(schs, 10);
    }
}

/// Set 1's training sequences are at least 5 bits apart and the access bursts' synch. sequences at least 21: the
/// margins under the uplink's acceptance rules (2 and 10 errors).
#[test]
fn the_sequences_margins_hold() {
    let d = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(x, y)| x != y).count();
    let t = &ngfxe_gsm::burst::TSC;
    let min_tsc = (0..8)
        .flat_map(|i| (i + 1..8).map(move |j| (i, j)))
        .map(|(i, j)| d(&t[i], &t[j]))
        .min();
    assert_eq!(min_tsc, Some(5));
    const { assert!(2 * ngfxe_bts::MAX_TSC_ERRORS < 5) };
    let s = &ngfxe_gsm::burst::ACCESS_SYNC;
    let min_sync = [(0, 1), (0, 2), (1, 2)].map(|(i, j)| d(&s[i], &s[j])).into_iter().min();
    assert_eq!(min_sync, Some(21));
    const { assert!(2 * ngfxe_bts::access::MAX_SYNC_ERRORS < 21) };
}
