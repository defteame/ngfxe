// SPDX-License-Identifier: MPL-2.0

//! The record layer against a model, operation by operation: [`Window`] driven by long seeded streams of sends and
//! takes on both rings (well-formed records and short, oversize, past-the-ring and bit-15 ones, takes into short
//! destinations) against a model that knows only the rules (a record's words from its length field, 249 usable slots,
//! first in first out, the six counters' quirks). After every operation it compares the result, the bytes taken, the
//! cursors, the counters and the report's text.

use std::collections::VecDeque;
use std::fmt::Write as _;

use ngfxe_mdi::{Counters, MACHINE_MASK, MAX_MSG_WORDS, MdiResult, SLOTS, STORE_BYTES, Window, isi};

/// One ring as the model keeps it: the records in it, the words they occupy, the two cursors.
#[derive(Default)]
struct Lane {
    /// Each record: the bytes handed to the producer, its length field, its words.
    q: VecDeque<(Vec<u8>, u16, u16)>,
    used: u16,
    head: u16,
    tail: u16,
}

struct Model {
    lanes: [Lane; 2],
    c: Counters,
}

impl Model {
    fn send(&mut self, d2m: bool, msg: &[u8]) -> MdiResult {
        if msg.len() < isi::HDR_BYTES {
            return MdiResult::Oversize;
        }
        let len = isi::len(msg);
        let words = isi::words(len);
        if words == 0 || words > MAX_MSG_WORDS {
            self.c.oversize_rejects += 1;
            return MdiResult::Oversize;
        }
        if usize::from(words) * 2 > msg.len() + 1 {
            return MdiResult::Oversize;
        }
        let lane = &mut self.lanes[usize::from(d2m)];
        if SLOTS - 1 - lane.used < words {
            self.c.m2d_full_rejects += 1;
            return MdiResult::Full;
        }
        lane.q.push_back((msg.to_vec(), len, words));
        lane.used += words;
        lane.head = (lane.head + words) % SLOTS;
        if d2m {
            self.c.d2m_posted += 1;
        } else {
            self.c.m2d_sent += 1;
        }
        MdiResult::Sent
    }

    /// The result and the bytes a take into `cap` bytes copies.
    fn take(&mut self, d2m: bool, cap: usize) -> (MdiResult, Vec<u8>) {
        let lane = &mut self.lanes[usize::from(d2m)];
        let Some((msg, len, words)) = lane.q.pop_front() else {
            return (MdiResult::Empty, Vec::new());
        };
        lane.used -= words;
        lane.tail = (lane.tail + words) % SLOTS;
        if d2m {
            self.c.d2m_taken += 1;
        } else {
            self.c.m2d_drained += 1;
        }
        // 6 + len bytes (bit 15 kept), capped; a byte past the record's elements, or the odd record's pad, is 0
        let n = (isi::HDR_BYTES + usize::from(len)).min(cap);
        let bytes = (0..n)
            .map(|i| {
                if i >> 1 < usize::from(words) {
                    msg.get(i).copied().unwrap_or(0)
                } else {
                    0
                }
            })
            .collect();
        (MdiResult::Sent, bytes)
    }

    fn report(&self) -> String {
        let (m, d) = (&self.lanes[0], &self.lanes[1]);
        let mut s = String::new();
        writeln!(
            s,
            "MDI  m2d head={} tail={} avail={} space={}  d2m head={} tail={} avail={}",
            m.head,
            m.tail,
            m.used,
            SLOTS - 1 - m.used,
            d.head,
            d.tail,
            d.used
        )
        .unwrap();
        let c = &self.c;
        writeln!(
            s,
            "MDI  sent={} drained={} posted={} taken={} full-rejects={} oversize={}",
            c.m2d_sent, c.m2d_drained, c.d2m_posted, c.d2m_taken, c.m2d_full_rejects, c.oversize_rejects
        )
        .unwrap();
        s
    }
}

/// xorshift64, seeded: the test's own stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A record as a producer might hand one: mostly well formed, sometimes short, oversize, past the ring, or with bit
/// 15 of its length set.
fn record(r: &mut Rng) -> Vec<u8> {
    let body = match r.below(10) {
        0 => r.below(4) as usize,        // tiny
        1 => 480 + r.below(40) as usize, // about the largest record
        _ => r.below(64) as usize,       // the common sizes
    };
    let mut len = body as u16;
    match r.below(20) {
        0 => len |= 0x8000,                               // bit 15 set
        1 => len = len.wrapping_add(r.below(600) as u16), // a length past the bytes given
        _ => {}
    }
    let total = match r.below(25) {
        0 => r.below(isi::HDR_BYTES as u64) as usize, // shorter than a header
        _ => isi::HDR_BYTES + body,
    };
    let mut m: Vec<u8> = (0..total).map(|_| r.next() as u8).collect();
    if m.len() >= isi::HDR_BYTES {
        m[isi::OFF_MEDIA] = isi::MEDIA_DSP;
        m[isi::OFF_LEN_HI..=isi::OFF_LEN_LO].copy_from_slice(&len.to_be_bytes());
    }
    m
}

#[test]
fn the_record_layer_keeps_its_rules_operation_by_operation() {
    let mut seen = [0u32; 4];
    let mut wraps = 0u32;
    for seed in 1..=40u64 {
        let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
        let mut w = Window::new(MACHINE_MASK);
        let mut ram = vec![0u8; STORE_BYTES];
        w.reset_cursors(&mut ram);
        let mut model = Model {
            lanes: [Lane::default(), Lane::default()],
            c: Counters::ZERO,
        };
        let (mut sent, mut taken) = (0u32, 0u32);
        for k in 0..3_000 {
            let what = format!("seed {seed}, operation {k}");
            let d2m = r.below(2) == 1;
            // more sends than takes for a while, so the rings fill, wrap and refuse; then the other way
            let send = if (k / 500) % 2 == 0 {
                r.below(3) != 0
            } else {
                r.below(3) == 0
            };
            let got = if send {
                let m = record(&mut r);
                let before = model.lanes[usize::from(d2m)].head;
                let a = if d2m {
                    w.d2m_post(&mut ram, &m)
                } else {
                    w.m2d_send(&mut ram, &m)
                };
                assert_eq!(a, model.send(d2m, &m), "{what}: a record of {} bytes", m.len());
                if model.lanes[usize::from(d2m)].head < before {
                    wraps += 1;
                }
                sent += u32::from(a == MdiResult::Sent);
                a
            } else {
                let cap = match r.below(4) {
                    0 => r.below(12) as usize, // shorter than the record
                    _ => 520,
                };
                let mut dst = vec![0xA5u8; cap];
                let (a, n) = if d2m {
                    w.d2m_take(&mut ram, &mut dst)
                } else {
                    w.m2d_take(&mut ram, &mut dst)
                };
                let (b, want) = model.take(d2m, cap);
                assert_eq!((a, n), (b, want.len()), "{what}: a take into {cap} bytes");
                assert_eq!(&dst[..n], &want[..], "{what}: the bytes taken");
                assert!(dst[n..].iter().all(|&x| x == 0xA5), "{what}: nothing past them");
                taken += u32::from(a == MdiResult::Sent);
                a
            };
            seen[got as usize] += 1;
            assert_eq!(w.counters, model.c, "{what}: the counters");
            let mut report = String::new();
            w.report(&ram, &mut report).unwrap();
            assert_eq!(report, model.report(), "{what}: the report");
        }
        assert!(sent > 300 && taken > 300, "seed {seed}: {sent} sent, {taken} taken");
    }
    // every result met, the rings wrapped: what the streams covered
    assert!(seen.iter().all(|&n| n > 100), "sent, full, oversize, empty: {seen:?}");
    assert!(wraps > 100, "{wraps} wraps");
}
