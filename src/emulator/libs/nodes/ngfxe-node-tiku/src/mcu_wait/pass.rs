// SPDX-License-Identifier: MPL-2.0

//! The whole-pass check at a loop's head (rule 4 in `crate::mcu_wait`): the five phones' check (the UPP node's
//! `mcu_wait::pass`) over the TIKU fabric's log, whose bytes are in memory order.
//!
//! It stays a copy: sharing it would change the UPP node's code, which waits for the five phones' real-timing work
//! (GitHub issue #14).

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
        Cell::at(self, e.pa, e.n).map(|c| (c.store, c.off))
    }

    fn now(&self, k: Key) -> Option<u8> {
        self.stores.bytes(k.0).get(k.1 as usize).copied()
    }

    fn watched(&self, k: Key) -> bool {
        self.stores.watches(k.0).iter().any(|&(o, l)| k.1.wrapping_sub(o) < l)
    }
}

/// The access's `i`-th byte (at `pa + i`).
fn byte(e: &Access, i: u8) -> u8 {
    e.bytes[usize::from(i & 3)]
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
            let b = byte(e, i);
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
/// boundary differs from memory now, and `rows` with their values at each boundary, one row each (row 0 is memory now).
/// `starts` gives each boundary's first access in `log`; `moves` is scratch.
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
    // nothing moves where each write laid what memory holds now
    let lays_now = |e: &Access| {
        let at = mem.key(e);
        at.is_some_and(|(s, off)| (0..e.n).all(|i| mem.now((s, off.wrapping_add(u32::from(i)))) == Some(byte(e, i))))
    };
    if log.iter().filter(|e| e.write).all(lays_now) {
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
                    rows[p * m + j] = byte(e, i);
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

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use ngfxe_emu_core::Width;

    /// One store whose offsets are the physical addresses, with a watched range.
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
            Some((StoreId(0), e.pa))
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
    fn a_pass_that_pushes_a_frame_and_pops_it_is_confirmed_its_bytes_shown_by_boundary() {
        // a frame pushed over a slot, read back, the slot put back; the halfword little-endian, its low byte first
        let ram = Ram::new(&[(0x10, 1), (0x11, 2)]);
        let log = [
            Access::new(true, 0x10, Width::W16, 0x0909),
            Access::new(false, 0x10, Width::W16, 0x0909),
            Access::new(true, 0x10, Width::W16, 0x0201),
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
    fn a_byte_moved_after_the_pass_read_or_wrote_it_is_refused() {
        assert!(!check(&[rd(0x30, 7)], &Ram::new(&[(0x30, 8)])));
        assert!(check(&[rd(0x30, 8)], &Ram::new(&[(0x30, 8)])));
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
    fn a_byte_read_before_the_pass_writes_it_is_memory_s_and_after_it_the_pass_s() {
        let ram = Ram::new(&[(0x40, 1)]);
        assert!(check(&[rd(0x40, 1), wr(0x40, 2), rd(0x40, 2), wr(0x40, 1)], &ram));
        assert!(!check(&[rd(0x40, 1), wr(0x40, 2), rd(0x40, 1), wr(0x40, 1)], &ram));
        assert!(!check(&[rd(0x40, 2), wr(0x40, 2), wr(0x40, 1)], &ram));
    }

    #[test]
    fn a_byte_a_store_watches_is_refused_where_written() {
        let mut ram = Ram::new(&[(0x30, 3)]);
        ram.watch = (0x2C, 8);
        assert!(!check(&[wr(0x30, 3)], &ram));
        assert!(check(&[rd(0x30, 3)], &ram), "a read is no write a watch sees");
    }

    #[test]
    fn a_word_s_bytes_are_in_memory_order() {
        let e = Access::new(true, 0x52, Width::W32, 0x4433_2211);
        assert_eq!((e.pa, e.n), (0x50, 4));
        assert_eq!([byte(&e, 0), byte(&e, 3)], [0x11, 0x44]);
    }
}
