// SPDX-License-Identifier: MPL-2.0

//! The MDI tap: writes the canonical [transcript](crate::transcript) from the API RAM alone, **whatever implementation
//! is behind the mailbox**: the HLE, a replay, or in LLE mode the DSP's own code, which does its own ring arithmetic
//! and calls no Rust function a tap could hook.
//!
//! **What it watches.** The two cursors the DSP owns: the m2d tail (the DSP's consumption) and the d2m head (its
//! production). When the DSP moves one, the records between where the tap last stood and where the cursor now stands
//! are the ones the DSP took or posted. The tap decodes them from the ring, header first, stepping from record to
//! record by the length's word count ([`isi::words`]), and hands each to a [`TranscriptSink`]. Records are decoded into
//! the tap's own buffer ([`MAX_RECORD_BYTES`], the longest ring any layout has), never an allocation.
//!
//! **Who moved it.** The node calls the tap twice around the DSP's run in the device phase. [`MdiTap::before_dsp`]: a
//! DSP-owned cursor that moved while only the MCU ran was the MCU's doing (its `hw_mdi_reset` zeroes all four
//! cursors), a wipe, reported and resynchronised, never decoded. [`MdiTap::after_dsp`]: what moved now, the DSP moved.
//! In LLE mode the node calls the pair around each of the agent's quanta, or on each write to a cursor cell from the
//! DSP's master.
//!
//! **What it cannot decode.** A cursor that moved by a distance that is not a whole run of records (a model defect,
//! or a cursor written with nothing behind it) is reported as a desync and resynchronised; the records around it are
//! not guessed.

use crate::transcript::{Dir, Entry, TranscriptSink};
use crate::{MAX_RECORD_BYTES, Ring, isi};

/// The tap: where it last saw the DSP's two cursors.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MdiTap {
    m2d_tail: u16,
    d2m_head: u16,
    buf: [u8; MAX_RECORD_BYTES],
    /// Records decoded, each way (m2d, d2m).
    pub records: [u64; 2],
    /// Wipes seen.
    pub wipes: u64,
    /// Desyncs seen.
    pub desyncs: u64,
}

impl MdiTap {
    /// A tap standing where the DSP's cursors stand now.
    #[must_use]
    pub fn new(ram: &[u8], mask: u32, m2d: &Ring, d2m: &Ring) -> MdiTap {
        MdiTap {
            m2d_tail: m2d.tail(ram, mask),
            d2m_head: d2m.head(ram, mask),
            buf: [0; MAX_RECORD_BYTES],
            records: [0; 2],
            wipes: 0,
            desyncs: 0,
        }
    }

    /// Before the DSP runs, at `at`: a DSP-owned cursor that moved since the tap last looked was moved by the MCU —
    /// a wipe, resynchronised.
    pub fn before_dsp(
        &mut self,
        ram: &[u8],
        mask: u32,
        m2d: &Ring,
        d2m: &Ring,
        at: u64,
        sink: &mut impl TranscriptSink,
    ) {
        let t = m2d.tail(ram, mask);
        if t != self.m2d_tail {
            self.m2d_tail = t;
            self.wipes += 1;
            sink.wipe(Dir::M2d, at);
        }
        let h = d2m.head(ram, mask);
        if h != self.d2m_head {
            self.d2m_head = h;
            self.wipes += 1;
            sink.wipe(Dir::D2m, at);
        }
    }

    /// After the DSP ran, at `at`: the records it took from m2d and posted to d2m since the tap last looked, in that
    /// order (a DSP takes before it posts in one run: the HLE's tick drains m2d before it posts). The Lead3's own code
    /// answers a record before it moves its m2d tail, a run or more earlier — 06.34's `F2/04` 66 steps before its
    /// `F2/03`'s take, family B's `E9/01` 62 steps before its `E9/00`'s \[C\] — so its answer can reach a sink before
    /// the request it answers.
    pub fn after_dsp(
        &mut self,
        ram: &[u8],
        mask: u32,
        m2d: &Ring,
        d2m: &Ring,
        at: u64,
        sink: &mut impl TranscriptSink,
    ) {
        let t = m2d.tail(ram, mask);
        if t != self.m2d_tail {
            let from = self.m2d_tail;
            self.m2d_tail = t;
            self.walk(ram, mask, m2d, Dir::M2d, from, t, at, sink);
        }
        let h = d2m.head(ram, mask);
        if h != self.d2m_head {
            let from = self.d2m_head;
            self.d2m_head = h;
            self.walk(ram, mask, d2m, Dir::D2m, from, h, at, sink);
        }
    }

    /// Decodes the records from `from` to `to` on `ring`.
    #[allow(
        clippy::too_many_arguments,
        reason = "one ring walk: the store, the ring and its two ends"
    )]
    fn walk(
        &mut self,
        ram: &[u8],
        mask: u32,
        ring: &Ring,
        dir: Dir,
        from: u16,
        to: u16,
        at: u64,
        sink: &mut impl TranscriptSink,
    ) {
        let slots = u32::from(ring.slots);
        if u32::from(from) >= slots || u32::from(to) >= slots {
            self.desyncs += 1;
            sink.desync(dir, at, from, to);
            return;
        }
        let mut left = (u32::from(to) + slots - u32::from(from)) % slots;
        let mut pos = from;
        while left > 0 {
            if left < 3 {
                self.desyncs += 1;
                sink.desync(dir, at, pos, to);
                return;
            }
            let len = ring.elem(ram, mask, pos, 2);
            let words = isi::words(len);
            if words == 0 || u32::from(words) > left {
                self.desyncs += 1;
                sink.desync(dir, at, pos, to);
                return;
            }
            // 6 + len bytes, as the consumer unpacks them, within the record's own elements
            let total = (isi::HDR_BYTES + usize::from(len)).min(2 * usize::from(words));
            let bytes = &mut self.buf[..total];
            ring.unpack(ram, mask, pos, words, bytes);
            self.records[usize::from(dir == Dir::D2m)] += 1;
            sink.entry(&Entry { dir, at, bytes });
            pos = ring.wrapped(pos, usize::from(words));
            left -= u32::from(words);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;
    use crate::transcript::Transcript;
    use crate::{Layout, MdiResult, Window, wr16};

    /// A record from the DSP of `len` counted bytes, its header's and then counting ones.
    fn record(len: u16) -> Vec<u8> {
        let mut r = vec![isi::MEDIA_DSP, 0x00, isi::DEV_DSP, 0xF0];
        r.extend_from_slice(&len.to_be_bytes());
        r.extend((0..len).map(|i| i.to_le_bytes()[0]));
        r
    }

    /// Posts `rec` to `win`'s d2m ring as the DSP's own code does, bounded by the ring alone (the HLE's producer stops
    /// at the longest record the MCU's send path takes): its elements from the head, wrapping, then the head past them.
    fn post(ram: &mut [u8], win: &Window, rec: &[u8]) {
        let (ring, mask) = (win.d2m, win.mask);
        let head = u32::from(ring.head(ram, mask));
        let words = isi::words(isi::len(rec));
        for (i, pair) in rec.chunks(2).take(usize::from(words)).enumerate() {
            let at = ((head + i as u32) % u32::from(ring.slots)) as u16;
            let e = u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]);
            wr16(ram, mask, ring.elem_addr(at), e);
        }
        ring.advance_head(ram, mask, words);
    }

    /// The later layout, rh37's and npl5's DSP programs' (a d2m ring of 500): a record the DSP posts past the first
    /// layout's 250 elements is decoded whole, as the MCU's reader takes it — up to the longest the ring holds, 499
    /// elements, straddling the wrap.
    #[test]
    fn the_later_layouts_long_d2m_records_decode_whole() {
        let layout = Layout::RINGS_250_500;
        let mask = layout.mask();
        let mut win = Window::of(&layout, mask);
        let mut ram = vec![0u8; layout.store_bytes()];
        let mut tap = MdiTap::new(&ram, mask, &win.m2d, &win.d2m);
        let mut seen = Transcript::new();
        // 600 counted bytes in 303 elements, then the ring's longest: 991 in 499, from element 303 round the wrap
        let recs = [record(600), record(991)];
        assert_eq!((isi::words(600), isi::words(991)), (303, 499));
        let mut taken = [0u8; 1000];
        for (at, rec) in (1..).zip(&recs) {
            post(&mut ram, &win, rec);
            tap.after_dsp(&ram, mask, &win.m2d, &win.d2m, at, &mut seen);
            let (r, n) = win.d2m_take(&mut ram, &mut taken);
            assert_eq!(
                (r, &taken[..n]),
                (MdiResult::Sent, &rec[..]),
                "the MCU's reader takes it whole"
            );
        }
        let got: Vec<_> = seen.records().map(|r| (r.at, &r.bytes)).collect();
        assert_eq!(got, [(1, &recs[0]), (2, &recs[1])]);
        assert_eq!(seen.items.len(), 2, "no desync, no wipe");
        assert_eq!(tap.records, [0, 2]);
    }
}
