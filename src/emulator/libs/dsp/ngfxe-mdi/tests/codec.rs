// SPDX-License-Identifier: MPL-2.0

//! The MDI ring codec: the pure arithmetic (`codec_*` below) and the record layer at the real geometry (`win_*`), with
//! the ring arithmetic's numbers, and property tests over a deterministic generator: round trips, records straddling
//! the wrap, the capacity of 249, first-in first-out.

use std::collections::VecDeque;

use ngfxe_mdi::{
    self as mdi, D2M_HEAD, D2M_TAIL, ELEM_BYTES, M2D_CAPACITY, M2D_HEAD, M2D_TAIL, MAX_MSG_WORDS, MdiResult, Ring,
    SLOTS, WIN_BASE, Window, isi,
};

// --- the ring arithmetic ------------------------------------------------------------------------------------------

/// 1 KiB of shared window and the mask that folds a guest address into it; a real base, to prove the mask.
const WIN_MASK: u32 = 0x3FF;
const T_M2D_BASE: u32 = WIN_BASE;
/// The cursors above the element area, so an off-by-one corrupts a cursor and the test notices.
const T_M2D_HEAD: u32 = WIN_BASE + 0x3F0;
const T_M2D_TAIL: u32 = WIN_BASE + 0x3F2;

fn mk_ring(slots: u16) -> Ring {
    Ring {
        base: T_M2D_BASE,
        head_addr: T_M2D_HEAD,
        tail_addr: T_M2D_TAIL,
        slots,
    }
}

#[test]
fn codec_cell_access() {
    let mut win = [0u8; 0x400];
    // BE-16: the high byte at the lower address
    mdi::wr16(&mut win, WIN_MASK, WIN_BASE + 0x10, 0xAA55);
    assert_eq!(win[0x10], 0xAA);
    assert_eq!(win[0x11], 0x55);
    assert_eq!(mdi::rd16(&win, WIN_MASK, WIN_BASE + 0x10), 0xAA55);
    // the mask, not the base, folds the address
    assert_eq!(mdi::off(WIN_MASK, WIN_BASE + 0x3FF), 0x3FF);
    assert_eq!(mdi::off(WIN_MASK, 0x0500_0400), 0);
}

#[test]
fn codec_cursor_domain() {
    // DCT-4's cursors are per-ring element indices from 0
    let r = mk_ring(SLOTS);
    assert_eq!(r.elem_addr(0), T_M2D_BASE);
    assert_eq!(r.elem_addr(1), T_M2D_BASE + 2);
    assert_eq!(r.elem_addr(249), T_M2D_BASE + 498);
    assert_eq!(ELEM_BYTES, 2);
}

#[test]
fn codec_geometry() {
    assert_eq!(SLOTS, 250);
    assert_eq!(M2D_CAPACITY, 249, "rule 3: one reserved");
    assert_eq!(MAX_MSG_WORDS, 248);
    let win = [0u8; 0x400];
    let r = mk_ring(SLOTS);
    assert!(r.empty(&win, WIN_MASK));
    assert_eq!(r.avail(&win, WIN_MASK), 0);
    assert_eq!(r.space(&win, WIN_MASK), M2D_CAPACITY);
}

#[test]
fn codec_occupancy_and_reserved_slot() {
    let mut win = [0u8; 0x400];
    let r = mk_ring(8);
    assert_eq!(r.space(&win, WIN_MASK), 7, "slots - 1");
    for i in 0..7u16 {
        assert_eq!(r.avail(&win, WIN_MASK), i);
        assert_eq!(r.space(&win, WIN_MASK), 7 - i);
        r.advance_head(&mut win, WIN_MASK, 1);
    }
    // rule 3: seven of eight usable; head == tail with eight would read as empty
    assert_eq!(r.avail(&win, WIN_MASK), 7);
    assert_eq!(r.space(&win, WIN_MASK), 0);
    assert!(
        !r.empty(&win, WIN_MASK),
        "a full ring must not alias to empty -- that IS rule 3"
    );
    r.advance_tail(&mut win, WIN_MASK, 7);
    assert!(r.empty(&win, WIN_MASK));
    assert_eq!(r.space(&win, WIN_MASK), 7);
}

#[test]
fn codec_faithful_producer() {
    let mut win = [0u8; 0x400];
    let r = mk_ring(8);
    // rule 1: advancing the producer leaves the consumer's cell bit-identical
    mdi::wr16(&mut win, WIN_MASK, r.tail_addr, 0x0003);
    let tail_before = r.tail(&win, WIN_MASK);
    r.advance_head(&mut win, WIN_MASK, 5);
    assert_eq!(r.tail(&win, WIN_MASK), tail_before, "CONSUMER CURSOR UNTOUCHED");
    let head_before = r.head(&win, WIN_MASK);
    r.advance_tail(&mut win, WIN_MASK, 2);
    assert_eq!(r.head(&win, WIN_MASK), head_before, "PRODUCER CURSOR UNTOUCHED");
    // both cursors wrap modulo slots, never past
    mdi::wr16(&mut win, WIN_MASK, r.head_addr, 6);
    r.advance_head(&mut win, WIN_MASK, 4);
    assert_eq!(r.head(&win, WIN_MASK), 2, "(6+4) % 8");
}

#[test]
fn codec_wrap_straddling_record() {
    let mut win = [0u8; 0x400];
    let r = mk_ring(8);
    // rule 2: a record from index 6 running 5 elements straddles the wrap, in two runs: 6, 7, then 0, 1, 2
    let rec = [0x1111u16, 0x2222, 0x3333, 0x4444, 0x5555];
    mdi::wr16(&mut win, WIN_MASK, r.head_addr, 6);
    for (&i, &e) in [6u16, 7, 0, 1, 2].iter().zip(&rec) {
        mdi::wr16(&mut win, WIN_MASK, r.elem_addr(i), e);
    }
    let mut got = [0u16; 5];
    r.read_elems(&win, WIN_MASK, 6, &mut got);
    assert_eq!(got, rec);
    // the producer advances its head after the record, modulo the slots
    r.advance_head(&mut win, WIN_MASK, 5);
    assert_eq!(r.head(&win, WIN_MASK), 3);
    assert_eq!(r.avail(&win, WIN_MASK), 3);
}

#[test]
fn codec_isi_record() {
    let mut msg = [0u8; 16];
    msg[isi::OFF_MEDIA] = isi::MEDIA_DSP;
    msg[isi::OFF_RECV_DEV] = 0x15; // PN_MTC
    msg[isi::OFF_SEND_DEV] = isi::DEV_DSP;
    msg[isi::OFF_RESOURCE] = 0x00;
    msg[isi::OFF_LEN_HI] = 0x00;
    msg[isi::OFF_LEN_LO] = 0x06;
    msg[isi::OFF_MSG_ID] = 0x01;
    assert_eq!(isi::MEDIA_DSP, 0x12);
    assert_eq!(isi::DEV_DSP, 0x7C);
    assert_eq!(isi::len(&msg), 6);
    // words = ((len & 0x7FFF) + 7) >> 1 (0x01356FCC), both parities
    assert_eq!(isi::words(0), 3);
    assert_eq!(isi::words(1), 4);
    assert_eq!(isi::words(2), 4);
    assert_eq!(isi::words(6), 6);
    assert_eq!(isi::words(7), 7);
    // bit 15 is masked off, not carried
    assert_eq!(isi::words(0x8006), isi::words(0x0006));
}

// --- the record layer at the real geometry ------------------------------------------------------------------------

const REAL_MASK: u32 = 0x3FF;

fn fresh() -> ([u8; 0x400], Window) {
    let mut ram = [0u8; 0x400];
    let w = Window::new(REAL_MASK);
    w.reset_cursors(&mut ram);
    (ram, w)
}

/// An ISI record with `len` counted bytes; the payload a ramp keyed on `seed`.
fn mk_msg(len: u16, seed: u8) -> Vec<u8> {
    let mut m = vec![0u8; isi::HDR_BYTES + usize::from(len)];
    m[isi::OFF_MEDIA] = isi::MEDIA_DSP;
    m[isi::OFF_SEND_DEV] = isi::DEV_DSP;
    m[isi::OFF_LEN_HI] = (len >> 8) as u8;
    m[isi::OFF_LEN_LO] = len as u8;
    for i in 0..usize::from(len) {
        m[isi::HDR_BYTES + i] = seed.wrapping_add(i as u8);
    }
    m
}

#[test]
fn win_test_geometry_closes() {
    assert_eq!(M2D_HEAD, 0x0500_03E8);
    assert_eq!(D2M_TAIL, 0x0500_03EE);
    let c = [M2D_HEAD, M2D_TAIL, D2M_HEAD, D2M_TAIL];
    for i in 0..4 {
        for j in i + 1..4 {
            assert_ne!(c[i], c[j], "cursor cells must be distinct");
        }
    }
    assert_eq!(M2D_CAPACITY, 249);
    assert_eq!(MAX_MSG_WORDS, 248);
}

#[test]
fn win_test_rings_are_independent() {
    let (mut ram, mut w) = fresh();
    let msg = mk_msg(8, 0xA0);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    assert!(w.d2m.empty(&ram, REAL_MASK), "an m2d send must not disturb d2m");
    let mut got = [0u8; 64];
    assert_eq!(w.d2m_take(&mut ram, &mut got).0, MdiResult::Empty);
    let (r, n) = w.m2d_take(&mut ram, &mut got);
    assert_eq!((r, n), (MdiResult::Sent, msg.len()));
    assert_eq!(&got[..n], &msg[..], "m2d record survived intact");
}

#[test]
fn win_test_wrap_straddling_record() {
    let (mut ram, mut w) = fresh();
    // both cursors at 247: empty, three slots from the wrap
    mdi::wr16(&mut ram, REAL_MASK, M2D_HEAD, 247);
    mdi::wr16(&mut ram, REAL_MASK, M2D_TAIL, 247);
    let msg = mk_msg(6, 0x40); // 12 bytes = 6 elements
    assert_eq!(isi::words(6), 6);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    // straddled: 247, 248, 249 then 0, 1, 2 -- the head wrapped to 3
    assert_eq!(w.m2d.head(&ram, REAL_MASK), 3);
    assert_eq!(w.m2d.avail(&ram, REAL_MASK), 6);
    // split, not relocated
    assert_eq!(
        mdi::rd16(&ram, REAL_MASK, w.m2d.elem_addr(247)),
        u16::from_be_bytes([msg[0], msg[1]])
    );
    assert_eq!(
        mdi::rd16(&ram, REAL_MASK, w.m2d.elem_addr(0)),
        u16::from_be_bytes([msg[6], msg[7]])
    );
    let mut got = [0u8; 64];
    let (r, n) = w.m2d_take(&mut ram, &mut got);
    assert_eq!((r, n), (MdiResult::Sent, msg.len()));
    assert_eq!(
        &got[..n],
        &msg[..],
        "wrap-straddling record must round-trip byte for byte"
    );
    assert!(w.m2d.empty(&ram, REAL_MASK));
}

#[test]
fn win_test_full_at_249_not_250() {
    let (mut ram, mut w) = fresh();
    let msg = mk_msg(0, 0x11); // 6 bytes = 3 elements
    assert_eq!(isi::words(0), 3);
    let mut sent = 0;
    while w.m2d_send(&mut ram, &msg) == MdiResult::Sent {
        sent += 1;
    }
    // 249 / 3 = 83 exactly: the boundary, not near it
    assert_eq!(sent, 83);
    assert_eq!(w.m2d.avail(&ram, REAL_MASK), 249);
    assert_eq!(w.m2d.space(&ram, REAL_MASK), 0);
    assert_eq!(w.counters.m2d_sent, 83);
    assert!(w.counters.m2d_full_rejects >= 1, "the 84th send was refused");
    assert_eq!(w.m2d.head(&ram, REAL_MASK), 249);
    assert_eq!(w.m2d.tail(&ram, REAL_MASK), 0);
    assert!(!w.m2d.empty(&ram, REAL_MASK), "a FULL ring must not report empty");
    assert_eq!(
        (249 + 1) % SLOTS,
        w.m2d.tail(&ram, REAL_MASK),
        "one more element would have aliased head onto tail"
    );
    let mut got = [0u8; 16];
    let mut took = 0;
    loop {
        let (r, n) = w.m2d_take(&mut ram, &mut got);
        if r != MdiResult::Sent {
            break;
        }
        assert_eq!(n, msg.len());
        took += 1;
    }
    assert_eq!(took, 83);
    assert!(w.m2d.empty(&ram, REAL_MASK), "drained");
}

#[test]
fn win_test_oversize_refused() {
    let (mut ram, mut w) = fresh();
    let mut msg = mk_msg(0, 0x22);
    msg.resize(16, 0);
    // a length field no ring can hold, bit 15 clear
    msg[isi::OFF_LEN_HI] = 0x7F;
    msg[isi::OFF_LEN_LO] = 0xFF;
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Oversize);
    assert_eq!(w.counters.oversize_rejects, 1);
    assert!(
        w.m2d.empty(&ram, REAL_MASK),
        "a refused record must leave the ring untouched"
    );
}

#[test]
fn win_test_d2m_direction() {
    let (mut ram, mut w) = fresh();
    let msg = mk_msg(10, 0x70);
    // interrupts off: the edge is not raised, and the path must not fault
    assert_eq!(w.d2m_post(&mut ram, &msg), MdiResult::Sent);
    assert_eq!(w.d2m_post(&mut ram, &msg), MdiResult::Sent);
    assert_eq!(w.counters.d2m_posted, 2);
    let mut got = [0u8; 64];
    let (r, n) = w.d2m_take(&mut ram, &mut got);
    assert_eq!((r, n), (MdiResult::Sent, msg.len()));
    assert_eq!(&got[..n], &msg[..], "d2m record round-trips");
    assert_eq!(w.d2m_take(&mut ram, &mut got).0, MdiResult::Sent);
    assert_eq!(w.d2m_take(&mut ram, &mut got).0, MdiResult::Empty);
}

#[test]
fn win_test_odd_length_pad() {
    let (mut ram, mut w) = fresh();
    // fill slot 0's low half with 0xFF through a long record, take it, then an odd-total record
    let long = mk_msg(8, 0xFF);
    assert_eq!(w.m2d_send(&mut ram, &long), MdiResult::Sent);
    let mut got = [0u8; 64];
    assert_eq!(w.m2d_take(&mut ram, &mut got).0, MdiResult::Sent);
    w.reset_cursors(&mut ram);
    let msg = mk_msg(1, 0x5A); // 7 bytes -> 4 elements
    assert_eq!(isi::words(1), 4);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    assert_eq!(
        mdi::rd16(&ram, REAL_MASK, w.m2d.elem_addr(3)) & 0xFF,
        0,
        "the pad byte is zero, not stale"
    );
    let (r, n) = w.m2d_take(&mut ram, &mut got);
    assert_eq!((r, n), (MdiResult::Sent, 7));
    assert_eq!(&got[..7], &msg[..], "odd-length record round-trips");
}

// --- properties ---------------------------------------------------------------------------------------------------

/// xorshift64*: a fixed seed, so every run draws the same cases.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A random record of `len` counted bytes.
fn random_msg(rng: &mut Rng, len: u16) -> Vec<u8> {
    let mut m = mk_msg(len, 0);
    for b in &mut m[isi::HDR_BYTES..] {
        *b = rng.next() as u8;
    }
    m[isi::OFF_RESOURCE] = rng.next() as u8;
    if let Some(id) = m.get_mut(isi::OFF_MSG_ID) {
        *id = rng.next() as u8;
    }
    m
}

/// Every record that fits round-trips byte for byte from any cursor position, occupies `words(len)` elements, and
/// moves only its own cursor.
#[test]
fn prop_round_trip_from_any_position() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..4000 {
        let (mut ram, mut w) = fresh();
        let at = rng.below(u64::from(SLOTS)) as u16;
        mdi::wr16(&mut ram, REAL_MASK, M2D_HEAD, at);
        mdi::wr16(&mut ram, REAL_MASK, M2D_TAIL, at);
        // every length whose record fits: words(len) <= 248 <=> len <= 490
        let len = rng.below(491) as u16;
        let msg = random_msg(&mut rng, len);
        let words = isi::words(len);
        assert!(words <= MAX_MSG_WORDS, "case {case}");
        let d2m_before = (w.d2m.head(&ram, REAL_MASK), w.d2m.tail(&ram, REAL_MASK));
        assert_eq!(
            w.m2d_send(&mut ram, &msg),
            MdiResult::Sent,
            "case {case}: len {len} at {at}"
        );
        assert_eq!(w.m2d.head(&ram, REAL_MASK), (at + words) % SLOTS, "case {case}");
        assert_eq!(
            w.m2d.tail(&ram, REAL_MASK),
            at,
            "case {case}: the producer moved the consumer"
        );
        assert_eq!(w.m2d.avail(&ram, REAL_MASK), words);
        let mut got = [0u8; 500];
        let (r, n) = w.m2d_take(&mut ram, &mut got);
        assert_eq!((r, n), (MdiResult::Sent, msg.len()), "case {case}");
        assert_eq!(&got[..n], &msg[..], "case {case}: len {len} at {at}");
        assert!(w.m2d.empty(&ram, REAL_MASK));
        assert_eq!(
            (w.d2m.head(&ram, REAL_MASK), w.d2m.tail(&ram, REAL_MASK)),
            d2m_before,
            "case {case}: d2m untouched"
        );
    }
}

/// A record placed across the wrap lands in two runs — the elements before the end, then from index 0 — and the
/// consumer reassembles it.
#[test]
fn prop_wrap_straddling_records() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut straddled = 0;
    for case in 0..3000 {
        let (mut ram, mut w) = fresh();
        let len = rng.below(490) as u16;
        let words = isi::words(len);
        // start so that the record runs past the last slot
        let start = SLOTS - 1 - (rng.below(u64::from(words) - 1) as u16);
        mdi::wr16(&mut ram, REAL_MASK, M2D_HEAD, start);
        mdi::wr16(&mut ram, REAL_MASK, M2D_TAIL, start);
        let msg = random_msg(&mut rng, len);
        assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent, "case {case}");
        let before_end = SLOTS - start;
        assert!(before_end < words, "case {case}: the record straddles");
        straddled += 1;
        // the element before the wrap and the one after it are where the split puts them
        let e = |i: u16| mdi::rd16(&ram, REAL_MASK, w.m2d.elem_addr(i));
        let k = usize::from(before_end);
        let byte = |i: usize| msg.get(i).copied().unwrap_or(0);
        assert_eq!(
            e(SLOTS - 1),
            u16::from_be_bytes([byte(2 * k - 2), byte(2 * k - 1)]),
            "case {case}"
        );
        assert_eq!(e(0), u16::from_be_bytes([byte(2 * k), byte(2 * k + 1)]), "case {case}");
        let mut got = [0u8; 500];
        let (r, n) = w.m2d_take(&mut ram, &mut got);
        assert_eq!((r, n), (MdiResult::Sent, msg.len()), "case {case}");
        assert_eq!(&got[..n], &msg[..], "case {case}");
    }
    assert_eq!(straddled, 3000);
}

/// Filled with records of random sizes until one is refused, the ring holds at most 249 elements, the refused one
/// would not have fitted, a full ring never reads as empty, and the records come back in order.
#[test]
fn prop_capacity_is_249() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    for case in 0..500 {
        let (mut ram, mut w) = fresh();
        let at = rng.below(u64::from(SLOTS)) as u16;
        mdi::wr16(&mut ram, REAL_MASK, M2D_HEAD, at);
        mdi::wr16(&mut ram, REAL_MASK, M2D_TAIL, at);
        let mut sent = VecDeque::new();
        let mut used = 0u16;
        loop {
            let len = rng.below(120) as u16;
            let msg = random_msg(&mut rng, len);
            let words = isi::words(len);
            match w.m2d_send(&mut ram, &msg) {
                MdiResult::Sent => {
                    used += words;
                    sent.push_back(msg);
                }
                MdiResult::Full => {
                    assert!(
                        used + words > M2D_CAPACITY,
                        "case {case}: refused {words} with {used} used"
                    );
                    break;
                }
                other => panic!("case {case}: {other:?}"),
            }
            assert!(used <= M2D_CAPACITY, "case {case}");
            assert_eq!(w.m2d.avail(&ram, REAL_MASK), used, "case {case}");
            assert!(
                !w.m2d.empty(&ram, REAL_MASK),
                "case {case}: a non-empty ring reads as empty"
            );
        }
        assert_eq!(w.m2d.space(&ram, REAL_MASK), M2D_CAPACITY - used);
        let mut got = [0u8; 500];
        while let Some(want) = sent.pop_front() {
            let (r, n) = w.m2d_take(&mut ram, &mut got);
            assert_eq!(r, MdiResult::Sent, "case {case}");
            assert_eq!(&got[..n], &want[..], "case {case}: first in, first out");
        }
        assert!(w.m2d.empty(&ram, REAL_MASK));
        assert_eq!(w.m2d_take(&mut ram, &mut got).0, MdiResult::Empty);
    }
}

/// Interleaved sends and takes against a queue: the ring is a FIFO of whole records whatever the interleaving, and
/// its occupancy is the queue's.
#[test]
fn prop_interleaved_fifo() {
    let mut rng = Rng(0xA5A5_5A5A_1234_5678);
    let (mut ram, mut w) = fresh();
    let mut model: VecDeque<Vec<u8>> = VecDeque::new();
    let mut used = 0u16;
    let mut got = [0u8; 500];
    for step in 0..50_000 {
        if rng.below(2) == 0 {
            let len = rng.below(200) as u16;
            let msg = random_msg(&mut rng, len);
            let words = isi::words(len);
            let fits = used + words <= M2D_CAPACITY;
            let r = w.m2d_send(&mut ram, &msg);
            assert_eq!(r == MdiResult::Sent, fits, "step {step}");
            if fits {
                used += words;
                model.push_back(msg);
            }
        } else {
            let (r, n) = w.m2d_take(&mut ram, &mut got);
            match model.pop_front() {
                Some(want) => {
                    assert_eq!(r, MdiResult::Sent, "step {step}");
                    assert_eq!(&got[..n], &want[..], "step {step}");
                    used -= isi::words(isi::len(&want));
                }
                None => assert_eq!(r, MdiResult::Empty, "step {step}"),
            }
        }
        assert_eq!(w.m2d.avail(&ram, REAL_MASK), used, "step {step}");
    }
}

/// The refusals, each with what the window counts: a buffer shorter than a header (uncounted), one shorter than its
/// header claims (uncounted), a word count past 248 (counted), a full ring (counted as `m2d_full_rejects`, even for
/// d2m).
#[test]
fn produce_refusals_are_counted_as_recorded() {
    let (mut ram, mut w) = fresh();
    assert_eq!(w.m2d_send(&mut ram, &[0x12, 0, 0, 0, 0]), MdiResult::Oversize);
    let mut short = mk_msg(20, 0);
    short.truncate(20);
    assert_eq!(w.m2d_send(&mut ram, &short), MdiResult::Oversize);
    assert_eq!(w.counters.oversize_rejects, 0, "neither is counted");
    // 490 counted bytes is 248 words, the largest record; 491 is 249: refused and counted
    let max = mk_msg(490, 0);
    assert_eq!(isi::words(490), MAX_MSG_WORDS);
    assert_eq!(isi::words(491), MAX_MSG_WORDS + 1);
    assert_eq!(w.m2d_send(&mut ram, &max), MdiResult::Sent);
    let too_big = mk_msg(491, 0);
    assert_eq!(w.m2d_send(&mut ram, &too_big), MdiResult::Oversize);
    assert_eq!(w.counters.oversize_rejects, 1);
    // the d2m ring's refusal for space goes into the window's only counter for it
    assert_eq!(w.d2m_post(&mut ram, &max), MdiResult::Sent);
    assert_eq!(w.d2m_post(&mut ram, &mk_msg(10, 0)), MdiResult::Full);
    assert_eq!(w.counters.m2d_full_rejects, 1);
}
