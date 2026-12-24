// SPDX-License-Identifier: MPL-2.0

//! The whole-pass check at a loop's head (rule 3 in `crate::mcu_wait`).

use super::*;

/// Memory as the loop-head check sees it.
pub(super) trait Mem {
    /// The key of the access's first byte, when one region's backing holds all its bytes.
    fn key(&self, e: &Access) -> Option<Key>;
    /// The byte's value now.
    fn now(&self, k: Key) -> Option<u8>;
    /// Whether a store's write watch covers it (a watch sees every write).
    fn watched(&self, k: Key) -> bool;
}

impl Mem for Fab {
    fn key(&self, e: &Access) -> Option<Key> {
        Cell::at(self, e.a, e.n).map(|c| (c.store, c.off))
    }

    fn now(&self, k: Key) -> Option<u8> {
        self.stores.bytes(k.0).get(k.1 as usize).copied()
    }

    fn watched(&self, k: Key) -> bool {
        self.stores.watches(k.0).iter().any(|&(o, l)| k.1.wrapping_sub(o) < l)
    }
}

/// Whether a pass from here would read what the recorded `log` read and leave memory as it finds it: each byte read
/// equals memory as the pass's earlier writes left it, and each byte written holds its last value now, unwatched.
/// `keys` gets the written bytes, sorted; `vals` their last values.
pub(super) fn replay(log: &[Access], mem: &impl Mem, keys: &mut Vec<Key>, vals: &mut Vec<Option<u8>>) -> bool {
    keys.clear();
    for e in log.iter().filter(|e| e.write) {
        let Some((s, off)) = mem.key(e) else {
            return false;
        };
        keys.extend((0..u32::from(e.n)).map(|i| (s, off.wrapping_add(i))));
    }
    keys.sort_unstable();
    keys.dedup();
    if keys.iter().any(|&k| mem.watched(k)) {
        return false;
    }
    vals.clear();
    vals.resize(keys.len(), None);
    for e in log {
        let Some((s, off)) = mem.key(e) else {
            return false;
        };
        for i in 0..e.n {
            let k = (s, off.wrapping_add(u32::from(i)));
            let b = e.byte(i);
            match keys.binary_search(&k) {
                Ok(j) if e.write => vals[j] = Some(b),
                // written: the last value written before, else memory's
                Ok(j) if vals[j].or_else(|| mem.now(k)) != Some(b) => return false,
                // only read
                Err(_) if mem.now(k) != Some(b) => return false,
                _ => {}
            }
        }
    }
    keys.iter().zip(vals.iter()).all(|(&k, &v)| mem.now(k) == v)
}

/// The bytes the pass changes and puts back: fills `trans` with the `keys` (written bytes, sorted) whose value at some
/// step's top differs from memory now, and `rows` with their values at each step's top, one row a step (row 0 is memory
/// now). `starts` gives each step's first access in `log`; `moves` is scratch.
pub(super) fn transients(
    log: &[Access],
    starts: impl Iterator<Item = usize>,
    mem: &impl Mem,
    keys: &[Key],
    moves: &mut Vec<Option<u8>>,
    trans: &mut Vec<Key>,
    rows: &mut Vec<u8>,
) {
    trans.clear();
    rows.clear();
    let m = keys.len();
    if m == 0 {
        return;
    }
    rows.extend(keys.iter().map(|&k| mem.now(k).unwrap_or(0)));
    let mut from = 0;
    let mut p = 1;
    for to in starts.skip(1) {
        rows.extend_from_within((p - 1) * m..p * m);
        for e in log.get(from..to).unwrap_or(&[]).iter().filter(|e| e.write) {
            let Some((s, off)) = mem.key(e) else { continue };
            for i in 0..e.n {
                if let Ok(j) = keys.binary_search(&(s, off.wrapping_add(u32::from(i)))) {
                    rows[p * m + j] = e.byte(i);
                }
            }
        }
        from = to;
        p += 1;
    }
    // keep the moving columns, compacted in place (a kept byte never moves right)
    moves.clear();
    moves.extend((0..m).map(|j| rows.chunks(m).any(|row| row[j] != rows[j]).then_some(1)));
    let mut w = 0;
    for r in 0..p {
        for j in (0..m).filter(|&j| moves[j].is_some()) {
            rows[w] = rows[r * m + j];
            w += 1;
        }
    }
    rows.truncate(w);
    trans.extend((0..m).filter(|&j| moves[j].is_some()).map(|j| keys[j]));
}

/// The memory the pass writes: fills `at` with the ranges `[lo, hi)` of MCU addresses the writes in `log` reach, in
/// order, those that meet joined.
pub(super) fn stretches(log: &[Access], at: &mut Vec<(u64, u64)>) {
    at.clear();
    at.extend(log.iter().filter(|e| e.write).map(|e| {
        let a = u64::from(e.a);
        (a, a + u64::from(e.n))
    }));
    at.sort_unstable();
    at.dedup_by(|next, last| {
        let meet = next.0 <= last.1;
        if meet {
            last.1 = last.1.max(next.1);
        }
        meet
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// One store whose offsets are the MCU's addresses, with a watched range.
    struct Ram {
        bytes: [u8; 256],
        watch: (u32, u32),
    }

    impl Ram {
        fn new(at: &[(u32, u8)]) -> Ram {
            let mut bytes = [0u8; 256];
            for &(a, b) in at {
                bytes[a as usize] = b;
            }
            Ram { bytes, watch: (0, 0) }
        }
    }

    impl Mem for Ram {
        fn key(&self, e: &Access) -> Option<Key> {
            Some((StoreId(0), e.a))
        }
        fn now(&self, k: Key) -> Option<u8> {
            self.bytes.get(k.1 as usize).copied()
        }
        fn watched(&self, k: Key) -> bool {
            k.1.wrapping_sub(self.watch.0) < self.watch.1
        }
    }

    fn rd(a: u32, v: u32) -> Access {
        Access::new(false, a, Width::W8, v)
    }

    fn wr(a: u32, v: u32) -> Access {
        Access::new(true, a, Width::W8, v)
    }

    fn check(log: &[Access], ram: &Ram) -> bool {
        replay(log, ram, &mut Vec::new(), &mut Vec::new())
    }

    #[test]
    fn a_pass_that_pushes_a_frame_and_pops_it_is_confirmed_its_bytes_shown_step_by_step() {
        // the idle spin: a frame pushed over a slot, read back, the slot put back
        let ram = Ram::new(&[(0x10, 1), (0x11, 2)]);
        let w = Access::new(true, 0x10, Width::W16, 0x0909);
        let log = [
            w,
            Access::new(false, 0x10, Width::W16, 0x0909),
            Access::new(true, 0x10, Width::W16, 0x0102),
        ];
        let (mut keys, mut vals) = (Vec::new(), Vec::new());
        assert!(replay(&log, &ram, &mut keys, &mut vals));
        let (mut trans, mut rows) = (Vec::new(), Vec::new());
        transients(
            &log,
            [0, 1, 2].into_iter(),
            &ram,
            &keys,
            &mut vals,
            &mut trans,
            &mut rows,
        );
        assert_eq!(trans, [(StoreId(0), 0x10), (StoreId(0), 0x11)]);
        // at the head, after the push, after the read
        assert_eq!(rows, [1, 2, 9, 9, 9, 9]);
    }

    #[test]
    fn a_counter_is_refused() {
        // it read 5 and wrote 6: from here it would read 6
        assert!(!check(&[rd(0x20, 5), wr(0x20, 6)], &Ram::new(&[(0x20, 6)])));
    }

    #[test]
    fn a_byte_a_device_moved_after_the_pass_read_it_is_refused() {
        assert!(!check(&[rd(0x30, 7)], &Ram::new(&[(0x30, 8)])));
        assert!(check(&[rd(0x30, 8)], &Ram::new(&[(0x30, 8)])));
    }

    #[test]
    fn a_byte_a_device_moved_after_the_pass_wrote_it_is_refused() {
        // the pass leaves 1, memory holds 2
        assert!(!check(&[wr(0x30, 1)], &Ram::new(&[(0x30, 2)])));
    }

    #[test]
    fn a_byte_only_written_holds_its_value_and_moves_nothing() {
        let ram = Ram::new(&[(0x30, 3)]);
        let log = [wr(0x30, 3)];
        let (mut keys, mut vals) = (Vec::new(), Vec::new());
        assert!(replay(&log, &ram, &mut keys, &mut vals));
        let (mut trans, mut rows) = (vec![(StoreId(9), 9)], vec![9]);
        transients(&log, [0, 1].into_iter(), &ram, &keys, &mut vals, &mut trans, &mut rows);
        assert!(trans.is_empty() && rows.is_empty());
    }

    #[test]
    fn the_writes_make_a_range_a_stretch_and_none_over_what_lies_between() {
        let word = |a: u32| Access::new(true, a, Width::W32, 0);
        // a frame of three words pushed downwards, one of them again as a byte, a byte far off, and reads
        let log = [
            word(0x48),
            word(0x44),
            word(0x40),
            wr(0x41, 0),
            wr(0x9000, 0),
            rd(0x4C, 0),
            rd(0x500, 0),
        ];
        let mut at = vec![(7, 9)];
        stretches(&log, &mut at);
        assert_eq!(at, [(0x40, 0x4C), (0x9000, 0x9001)]);
        stretches(&[rd(0x40, 0)], &mut at);
        assert!(at.is_empty());
    }

    #[test]
    fn a_byte_read_before_the_pass_writes_it_is_memory_s_and_after_it_the_pass_s() {
        let ram = Ram::new(&[(0x40, 1)]);
        assert!(check(&[rd(0x40, 1), wr(0x40, 2), rd(0x40, 2), wr(0x40, 1)], &ram));
        assert!(!check(&[rd(0x40, 1), wr(0x40, 2), rd(0x40, 1), wr(0x40, 1)], &ram));
        assert!(!check(&[rd(0x40, 2), wr(0x40, 2), wr(0x40, 1)], &ram));
    }

    #[test]
    fn a_byte_a_store_watches_is_refused() {
        let mut ram = Ram::new(&[(0x30, 3)]);
        ram.watch = (0x2C, 8);
        assert!(!check(&[wr(0x30, 3)], &ram));
        assert!(check(&[rd(0x30, 3)], &ram), "a read is no write a watch sees");
    }

    #[test]
    fn the_observer_s_last_set_and_clear_come_from_the_pass_or_the_pass_before() {
        // a pass of 10 steps from step 1000: set at 1002 (pc 0x40), clear at 1007 (pc 0x80)
        let first = Ibit {
            prev: 0,
            sets: 5,
            clears: 5,
            set: (990, 0x10, 0x11),
            clear: (995, 0x20),
        };
        let at5 = Ibit {
            prev: 1,
            sets: 6,
            set: (1002, 0x40, 0x41),
            ..first
        };
        let head = Ibit {
            prev: 0,
            sets: 6,
            clears: 6,
            set: (1002, 0x40, 0x41),
            clear: (1007, 0x80),
        };
        // 35 steps from the confirming visit (step 1010): step 1045, pass 4's step 5
        let o = at5.shifted(4, 10, &first, &head);
        assert_eq!(
            o,
            Ibit {
                prev: 1,
                sets: 10,
                clears: 9,
                set: (1042, 0x40, 0x41),
                clear: (1037, 0x80),
            }
        );
        // a pass that moves no I bit leaves the observer as it was
        assert_eq!(first.shifted(7, 10, &first, &first), first);
    }
}
