// SPDX-License-Identifier: MPL-2.0

//! C54x code inside a big-endian MCU image: is there DSP code in a DCT-3 package, and where.
//!
//! A DCT-3 phone's DSP boots from its own mask ROM; whether a package carries DSP code at all is a question of bytes. A
//! C54x program is a stream of 16-bit words, and five of its opcodes are whole words that occur all over any program
//! \[C: the instruction set's encoding, TI SPRU172\]:
//!
//! | Word | Instruction |
//! |---|---|
//! | `0xF495` | `NOP` |
//! | `0xFC00` | `RET` |
//! | `0xF073` | `B pmad` (a program address follows) |
//! | `0xF074` | `CALL pmad` (a program address follows) |
//! | `0xF4EB` | `RETE` |
//!
//! The rule (`[D]`: a density, not a parse): the image is read as big-endian halfwords in windows of [`WINDOW`] bytes.
//! A window is dense when it holds [`DENSE`] of the words or more; a region runs from a dense window to the last dense
//! window that follows within [`GAP`] windows of the one before. A region is kept when it holds [`MIN_HITS`] words in
//! all, [`MIN_EACH`] of them `NOP` and as many `RET`: code has both; data that happens to repeat one word has one.
//!
//! What is not counted: the MCU's own code is Thumb, and a Thumb `BL` is two halfwords of which the first is
//! `0xF000`–`0xF7FF`; `0xF073` and `0xF074` are such first halves. They are counted only when the next halfword is
//! below `0xF800` (a C54x program address, never a `BL`'s second half).
//!
//! A region's bounds are whole windows: its start and length are good to [`WINDOW`] bytes, and its `CodeId` (the
//! SHA-256 of those bytes) names "this code as this image holds it", which is what tells two builds' DSP code apart or
//! the same.

use ngfxe_bytes::endian::be_u16;

use crate::record::C54xRegion;

/// The scan's window, in bytes.
pub const WINDOW: usize = 512;
/// The opcode words a window must hold to be dense.
pub const DENSE: u32 = 5;
/// The windows below [`DENSE`] a region may span between two dense ones.
pub const GAP: usize = 8;
/// The opcode words a region must hold.
pub const MIN_HITS: u32 = 200;
/// The `NOP`s and the `RET`s a region must hold, each.
pub const MIN_EACH: u32 = 16;

/// The opcode words, in the order of [`C54xRegion::hits`].
pub const OPCODES: [u16; 5] = [0xF495, 0xFC00, 0xF073, 0xF074, 0xF4EB];

/// The opcode words of one window of `b` at `at`, per [`OPCODES`].
fn window_hits(b: &[u8], at: usize) -> [u32; 5] {
    let mut hits = [0u32; 5];
    let mut o = at;
    let end = at.saturating_add(WINDOW).min(b.len());
    while o.saturating_add(2) <= end {
        if let Some(w) = be_u16(b, o)
            && let Some(k) = OPCODES.iter().position(|x| *x == w)
        {
            // a branch or a call carries its target next: a Thumb `BL`'s second half is not one
            let branch = k == 2 || k == 3;
            let target_ok = be_u16(b, o.saturating_add(2)).is_some_and(|t| t < 0xF800);
            if (!branch || target_ok)
                && let Some(n) = hits.get_mut(k)
            {
                *n = n.saturating_add(1);
            }
        }
        o = o.saturating_add(2);
    }
    hits
}

/// The C54x code regions of the big-endian image `b`, whose first byte is at flash address `base`, lowest first.
#[must_use]
pub fn find(b: &[u8], base: u32) -> Vec<C54xRegion> {
    let windows: Vec<[u32; 5]> = (0..b.len()).step_by(WINDOW).map(|at| window_hits(b, at)).collect();
    let dense = |h: &[u32; 5]| h.iter().sum::<u32>() >= DENSE;
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < windows.len() {
        if !windows.get(i).is_some_and(dense) {
            i = i.saturating_add(1);
            continue;
        }
        // a region: from this dense window to the last dense one reached without a gap over GAP windows
        let mut last = i;
        let mut j = i.saturating_add(1);
        while j < windows.len() && j.saturating_sub(last) <= GAP.saturating_add(1) {
            if windows.get(j).is_some_and(dense) {
                last = j;
            }
            j = j.saturating_add(1);
        }
        let mut hits = [0u32; 5];
        for w in windows.get(i..=last).unwrap_or_default() {
            for (sum, n) in hits.iter_mut().zip(w) {
                *sum = sum.saturating_add(*n);
            }
        }
        let [nop, ret, ..] = hits;
        if hits.iter().sum::<u32>() >= MIN_HITS && nop >= MIN_EACH && ret >= MIN_EACH {
            let start = i.saturating_mul(WINDOW);
            let end = last.saturating_add(1).saturating_mul(WINDOW).min(b.len());
            let bytes = b.get(start..end).unwrap_or_default();
            out.push(C54xRegion {
                at: base.wrapping_add(u32::try_from(start).unwrap_or(u32::MAX)),
                len: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                hits,
                code_id: ngfxe_digest::sha256_hex(bytes).to_string(),
            });
        }
        i = last.saturating_add(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{WINDOW, find};

    fn push(b: &mut Vec<u8>, w: u16) {
        b.extend_from_slice(&w.to_be_bytes());
    }

    /// `windows` windows of made-up C54x code: a run of `RET`, `NOP` stubs, then calls, branches and other words.
    fn code(windows: usize) -> Vec<u8> {
        let mut b = Vec::new();
        for k in 0..windows * WINDOW / 2 {
            let w = match k % 16 {
                0 => 0xF074, // CALL
                1 => 0x1234, // its target
                4 => 0xF495, // NOP
                7 => 0xFC00, // RET
                9 => 0xF073, // B
                10 => 0x0456,
                _ => 0x7700 | (k as u16 & 0xFF),
            };
            push(&mut b, w);
        }
        b
    }

    /// `windows` windows of made-up Thumb code: `BL` pairs whose first halves are the C54x branch and call words.
    fn thumb(windows: usize) -> Vec<u8> {
        let mut b = Vec::new();
        for k in 0..windows * WINDOW / 4 {
            push(&mut b, if k % 2 == 0 { 0xF074 } else { 0xF073 });
            push(&mut b, 0xF800 | (k as u16 & 0x7FF));
        }
        b
    }

    #[test]
    fn a_run_of_c54x_code_is_found_with_its_bounds_and_identity() {
        let mut img = thumb(8);
        img.extend(code(24));
        img.extend(thumb(40));
        let found = find(&img, 0x0020_0000);
        assert_eq!(found.len(), 1);
        let r = &found[0];
        assert_eq!(r.at, 0x0020_0000 + 8 * WINDOW as u32);
        assert_eq!(r.len as usize, 24 * WINDOW);
        let [nop, ret, b, call, rete] = r.hits;
        assert!(nop >= 16 && ret >= 16 && b > 0 && call > 0 && rete == 0);
        assert_eq!(
            r.code_id,
            ngfxe_digest::sha256_hex(&img[8 * WINDOW..32 * WINDOW]).to_string()
        );
        // the same code in another image has the same identity
        let mut other = thumb(2);
        other.extend(code(24));
        other.extend(thumb(2));
        assert_eq!(find(&other, 0)[0].code_id, r.code_id);
    }

    #[test]
    fn thumb_calls_and_short_runs_are_not_code() {
        assert!(find(&thumb(64), 0).is_empty(), "BL pairs are not C54x branches");
        let mut img = thumb(8);
        img.extend(code(2));
        img.extend(thumb(8));
        assert!(find(&img, 0).is_empty(), "two windows hold too few words");
        // a word repeated is data: no RET beside the NOPs
        let nops: Vec<u8> = (0..16 * WINDOW / 2).flat_map(|_| 0xF495u16.to_be_bytes()).collect();
        assert!(find(&nops, 0).is_empty());
        assert!(find(&[], 0).is_empty());
    }

    #[test]
    fn a_gap_inside_a_program_does_not_split_it_and_a_long_one_does() {
        let table = vec![0x11u8; 6 * WINDOW];
        let mut img = code(16);
        img.extend(&table);
        img.extend(code(16));
        assert_eq!(find(&img, 0).len(), 1, "a table of six windows lies inside the program");
        let mut far = code(16);
        far.extend(vec![0x11u8; 40 * WINDOW]);
        far.extend(code(16));
        assert_eq!(find(&far, 0).len(), 2);
    }
}
