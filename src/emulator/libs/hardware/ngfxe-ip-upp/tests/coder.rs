// SPDX-License-Identifier: MPL-2.0

//! The coder's fire-code unit (`ngfxe_ip_upp::coder`), driven as the builds' code drives it: a block's check (good, a
//! burst trapped and repaired by the DSP's arithmetic, or refused), a block's encoding, the busy time and the section.
//! Every block here is synthetic.

use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Effects, MasterId, Origin, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::coder::{self, Coder, CoderUnit};

/// The DSP's bus master (the UPP node's).
const DSP: MasterId = MasterId(2);

/// A synthetic 23-octet block.
fn block(seed: u8) -> [u8; 23] {
    core::array::from_fn(|k| (k as u8).wrapping_mul(37).wrapping_add(seed) ^ 0x5A)
}

/// Octets as the DSP's words: two a word, the first in the low byte; `n` words.
fn words(octets: &[u8], n: usize) -> Vec<u16> {
    (0..n)
        .map(|w| {
            let lo = octets.get(2 * w).copied().unwrap_or(0);
            let hi = octets.get(2 * w + 1).copied().unwrap_or(0);
            u16::from(lo) | (u16::from(hi) << 8)
        })
        .collect()
}

/// The block's 40 parity bits as the unit holds them (the plain remainder), octets 23–27 of the checked word.
fn parity_octets(b: &[u8; 23]) -> [u8; 5] {
    let q = coder::parity_bits(coder::fire_remainder(&words(b, 12), coder::DATA_BITS));
    core::array::from_fn(|j| (q >> (8 * j)) as u8)
}

/// A block and its parity as the check takes them: fourteen words.
fn checked(b: &[u8; 23]) -> Vec<u16> {
    let mut o = b.to_vec();
    o.extend_from_slice(&parity_octets(b));
    words(&o, 14)
}

/// A DSP access to offset `off` at machine tick `tick`.
fn access(off: u32, kind: AccessKind, tick: u64) -> Access {
    let ctx = AccessCtx {
        master: DSP,
        origin: Origin::default(),
        attrs: AccessAttrs::CPU,
        time: clock::time(tick),
    };
    Access::new(&ctx, AddrSpace::Io, off, Width::W16, kind)
}

/// The DSP's protocol through the block at `tick`: `CODERRCR` ← `0x300`, the words, `CODERRCR` ← 1, the command.
fn run(c: &mut Coder, ws: &[u16], cmd: u16, tick: u64) {
    let mut fx = Effects::default();
    c.write(&access(coder::RCR, AccessKind::Write, tick), 0x300, &mut fx);
    for &w in ws {
        c.write(&access(coder::DR, AccessKind::Write, tick), u32::from(w), &mut fx);
    }
    c.write(&access(coder::RCR, AccessKind::Write, tick), 1, &mut fx);
    c.write(&access(coder::CR, AccessKind::Write, tick), u32::from(cmd), &mut fx);
}

/// `CODERCR` as the DSP reads it at `tick`, and its verdict as the DSP computes it (`0x42C8C2`).
fn verdict(c: &mut Coder, tick: u64) -> (u16, u16) {
    let mut fx = Effects::default();
    let cr = c.read(&access(coder::CR, AccessKind::Read, tick), &mut fx) as u16;
    (cr, ((cr ^ 0x6000) >> 13) & 7)
}

/// The DSP's repair of a trapped burst (`0x42C8D1`–`0x42C901`) over the fourteen words.
fn dsp_repair(ws: &mut [u16; 15], bepr: u16, bmr: u16) {
    let pos = i32::from(coder::BEPR_BASE) - i32::from(bepr);
    let w = (pos >> 4) as usize;
    let window = u32::from(ws[w]) | (u32::from(ws[w + 1]) << 16);
    let flipped = window ^ (u32::from(bmr) << (pos & 15));
    ws[w + 1] = (flipped >> 16) as u16;
    if pos < 208 {
        ws[w] = flipped as u16;
    }
}

/// A good block: the verdict 000 (the DSP's 3, good) once the unit is no longer busy; busy (bit 15) for a bit a system
/// clock from the command.
#[test]
fn a_good_block_checks_good_after_its_busy_time() {
    let mut c = Coder::new(DSP);
    let b = block(1);
    run(&mut c, &checked(&b), 0x1205, 1_000);
    let busy = 2 * 224;
    assert_eq!(verdict(&mut c, 1_000).0 & coder::CR_BUSY, coder::CR_BUSY);
    assert_eq!(verdict(&mut c, 1_000 + busy - 1).0 & coder::CR_BUSY, coder::CR_BUSY);
    let (cr, v) = verdict(&mut c, 1_000 + busy);
    assert_eq!((cr & 0xE000, v), (coder::CR_GOOD, 3));
    assert_eq!(cr & 0x1FFF, 0x1205 & 0x1FFF, "the command's low bits read back");
    assert_eq!((c.unit.n_checks, c.unit.n_good), (1, 1));
}

/// Every burst of at most twelve bits is trapped and the DSP's arithmetic repairs the block from `CODERBEPR` and
/// `CODERBMR`; the parity's last twelve places are named from place 212.
#[test]
fn a_short_burst_is_trapped_and_the_dsp_repairs_it() {
    let b = block(7);
    let good = checked(&b);
    for (first, pattern) in [
        (0usize, 1u16),
        (3, 0b1011),
        (100, 0xFFF),
        (177, 0x801),
        (183, 0x3),
        (190, 0x5),
        (212, 0xA01),
        (220, 0x7),
    ] {
        let mut bad = good.clone();
        for j in 0..12 {
            if pattern >> j & 1 != 0 && first + j < 224 {
                let k = first + j;
                bad[k / 16] ^= 1 << (k % 16);
            }
        }
        let mut c = Coder::new(DSP);
        run(&mut c, &bad, 0x1205, 0);
        let (_, v) = verdict(&mut c, 10_000);
        assert_eq!(v, 1, "burst at {first}: trapped");
        let mut fx = Effects::default();
        let bepr = c.read(&access(coder::BEPR, AccessKind::Read, 10_000), &mut fx) as u16;
        let bmr = c.read(&access(coder::BMR, AccessKind::Read, 10_000), &mut fx) as u16;
        let mut ws = [0u16; 15];
        ws[..14].copy_from_slice(&bad);
        dsp_repair(&mut ws, bepr, bmr);
        // the data always; the parity's last word only where the DSP writes it (below place 208)
        assert_eq!(&ws[..12], &good[..12], "burst at {first}: repaired");
        assert_eq!(c.unit.n_trapped, 1);
    }
}

/// Errors no short burst explains are refused: the verdict 011 (the DSP's 0).
#[test]
fn a_wide_error_is_refused() {
    let mut bad = checked(&block(9));
    bad[0] ^= 1;
    bad[8] ^= 0x8000;
    let mut c = Coder::new(DSP);
    run(&mut c, &bad, 0x1205, 0);
    let (cr, v) = verdict(&mut c, 10_000);
    assert_eq!((cr & 0xE000, v), (coder::CR_BAD, 0));
    assert_eq!(c.unit.n_bad, 1);
}

/// The encoding: twelve words in, three out after `CODERRCR` ← `0x200`; laid in place by the DSP's arithmetic
/// (complemented; octets 23–27 from the words' low, high, low, high and high bytes) they are 45.003's parity: the
/// block with them, un-complemented, checks good.
#[test]
fn an_encoded_block_checks_good() {
    let b = block(3);
    let mut c = Coder::new(DSP);
    run(&mut c, &words(&b, 12), 0x1106, 0);
    let mut fx = Effects::default();
    c.write(&access(coder::RCR, AccessKind::Write, 5_000), 0x200, &mut fx);
    let out: Vec<u16> = (0..3)
        .map(|_| c.read(&access(coder::DR, AccessKind::Read, 5_000), &mut fx) as u16)
        .collect();
    let w: Vec<u16> = out.iter().map(|w| !w).collect();
    let p = [
        w[0] as u8,
        (w[0] >> 8) as u8,
        w[1] as u8,
        (w[1] >> 8) as u8,
        (w[2] >> 8) as u8,
    ];
    // the check takes the plain remainder: the DSP complements the received parity first
    let q: [u8; 5] = p.map(|x| !x);
    assert_eq!(q, parity_octets(&b));
    let mut o = b.to_vec();
    o.extend_from_slice(&q);
    let mut c2 = Coder::new(DSP);
    run(&mut c2, &words(&o, 14), 0x1205, 0);
    assert_eq!(verdict(&mut c2, 10_000).1, 3);
    assert_eq!(c.unit.n_encodes, 1);
}

/// A command the unit does not model (the A5 keystream's) is counted and leaves nothing to read; a mode write (bit 12
/// clear) starts nothing.
#[test]
fn the_other_commands() {
    let mut c = Coder::new(DSP);
    run(&mut c, &[1, 2, 3, 4, 5, 6, 7], 0x1403, 0);
    assert_eq!(c.unit.n_other, 1);
    let mut fx = Effects::default();
    c.write(&access(coder::CR, AccessKind::Write, 10), 0x0800, &mut fx);
    assert_eq!((c.unit.n_checks, c.unit.n_encodes, c.unit.n_other), (0, 0, 1));
}

/// The unit's section round-trips; another saves differently.
#[test]
fn the_unit_section() {
    let mut c = Coder::new(DSP);
    run(&mut c, &checked(&block(5)), 0x1205, 77);
    let bytes = save(coder::UNIT_SECTION.name, &mut c.unit).unwrap();
    let mut back = CoderUnit::new(26_000_000, 13_000_000);
    load(coder::UNIT_SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, c.unit);
    assert_ne!(
        save(coder::UNIT_SECTION.name, &mut CoderUnit::new(26_000_000, 13_000_000)).unwrap(),
        bytes
    );
    let mut s = String::new();
    c.unit.report(&mut s).unwrap();
    assert!(s.contains("1 block(s) checked (1 good"), "{s}");
}
