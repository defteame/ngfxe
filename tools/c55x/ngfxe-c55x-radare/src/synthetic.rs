// SPDX-License-Identifier: MPL-2.0

//! Synthetic byte strings for `dsp r2-compare --synthetic`: every row of `ngfxe-isa-c55x`'s table that the Lead3's
//! reading has (the comparison decodes with it), encoded with seeded field values by the crate's own encoder (never a
//! firmware byte), so radare2's behaviour on each row — and on each of the comparison layer's categories — is shown on
//! bytes anyone can make and publish.

use ngfxe_isa_c55x::encode::encode;
use ngfxe_isa_c55x::field;
use ngfxe_isa_c55x::operand::mem_ext;
use ngfxe_isa_c55x::table::{Cite, Qual, ROWS, Role};
use ngfxe_testkit::Rng;

/// The single memory operand bytes worth meeting on purpose (SPRU374G Table 6-2): the absolute, I/O and coefficient
/// forms, and for AR3 the direct, `*ARn(#K16)`, `*+ARn(#K16)` and the special forms; the rest of a row's samples draw
/// the byte at random.
const MEM_BYTES: [u8; 16] = [
    0x11, 0x31, 0x51, 0x71, 0x91, 0xB1, 0xD1, 0xF1, 0x6D, 0x6F, 0x61, 0x63, 0x79, 0x7B, 0x28, 0x7F,
];

/// Byte strings that show a behaviour of radare2's that no random sample is sure to meet: `AMOV #0D163h, AR2`, on which
/// radare2 6.2.2 crashes (the comparison reads it as `r2-crash`).
const PROBES: [[u8; 4]; 1] = [[0x77, 0xD1, 0x63, 0xA0]];

/// One sample: its row and its bytes.
pub(crate) struct Sample {
    pub(crate) row: usize,
    pub(crate) bytes: Vec<u8>,
}

/// `per_row` seeded samples of every instruction row (Table 6-1's and the Lead3's; the qualifier, stop and soft-dual
/// rows have no fields of their own to vary, and the form TI's tools write for a revision-2 core is not in the Lead3's
/// reading), each with no qualifier and its reserved (`x`) bits 0, as the assembler writes them; with `quals`, a second
/// set carrying one qualifier byte after the instruction, the five in turn, and a third with the reserved bits drawn at
/// random.
pub(crate) fn samples(per_row: usize, seed: u64, quals: bool) -> Vec<Sample> {
    const QUALS: [Qual; 5] = [Qual::Mmap, Qual::PortRead, Qual::PortWrite, Qual::Lr, Qual::Cr];
    let mut rng = Rng::seeded(seed);
    let mut out = Vec::new();
    for (id, r) in ROWS.iter().enumerate() {
        if !matches!(r.role, Role::Insn | Role::Stop) || matches!(r.cite, Cite::Tools(_)) {
            continue;
        }
        let (letters, n) = field::letters(r);
        let xmask = super::compare::reserved_mask(r);
        let passes = match (quals, xmask) {
            (false, _) => 1,
            (true, 0) => 2,
            (true, _) => 3,
        };
        for pass in 0..passes {
            for s in 0..per_row {
                let mut fields = Vec::new();
                for &l in &letters[..n] {
                    let (_, w) = field::positions(r, l);
                    let mask = if w >= 32 { u32::MAX } else { (1u32 << w) - 1 };
                    let v = if l == b'M' && s % 2 == 0 {
                        u32::from(MEM_BYTES[(s / 2) % MEM_BYTES.len()])
                    } else {
                        rng.u64() as u32 & mask
                    };
                    fields.push((l, v));
                }
                let par = r.e_bit.is_some() && rng.u64() & 1 == 1;
                let mem = fields.iter().find(|(l, _)| *l == b'M').map(|&(_, v)| v as u8);
                let ext = match mem.map(mem_ext) {
                    Some(2) => Some(rng.u64() as u32 & 0xFFFF),
                    Some(3) => Some(rng.u64() as u32 & 0x7F_FFFF),
                    _ => None,
                };
                let q: Vec<Qual> = if pass == 1 {
                    vec![QUALS[s % QUALS.len()]]
                } else {
                    Vec::new()
                };
                let Ok(e) = encode(id, &fields, par, ext, &q) else {
                    continue;
                };
                let mut bytes = e.bytes().to_vec();
                if pass == 2 {
                    // the reserved bits at random, at least one set
                    let x = (rng.u64() & xmask).max(xmask & xmask.wrapping_neg());
                    for (i, b) in bytes.iter_mut().take(usize::from(r.len)).enumerate() {
                        *b |= (x >> (56 - 8 * i)) as u8;
                    }
                }
                out.push(Sample { row: id, bytes });
            }
        }
    }
    for p in PROBES {
        if let Some(k) = ngfxe_isa_c55x::decode(&p).known() {
            out.push(Sample {
                row: usize::from(k.row),
                bytes: p.to_vec(),
            });
        }
    }
    out
}

/// The stride between samples in the synthetic region, and the byte that fills the gap: a `NOP` (`0x20`), never a
/// qualifier, so no sample runs into the next.
pub(crate) const STRIDE: usize = 16;
pub(crate) const FILL: u8 = 0x20;

/// Where radare2 maps a laid-out region ([`region`]).
pub(crate) const BASE: u32 = 0x80_0000;

/// A region of byte strings (the samples', or instructions with their reserved bits cleared): each at `STRIDE` bytes
/// from the last, `FILL` between.
pub(crate) fn region<'a>(strings: impl ExactSizeIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = vec![FILL; strings.len() * STRIDE];
    for (i, s) in strings.enumerate() {
        let at = i * STRIDE;
        out[at..at + s.len()].copy_from_slice(s);
    }
    out
}

/// The address each of a region's `n` strings stands at, the region mapped at [`BASE`].
pub(crate) fn addresses(n: usize) -> Vec<u32> {
    (0..n).map(|i| BASE + (i * STRIDE) as u32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_isa_c55x::decode::decode;

    #[test]
    fn every_sample_decodes_as_its_row_or_its_stop() {
        let s = samples(8, 1, true);
        assert!(s.len() > 8 * 390);
        let r = region(s.iter().map(|x| x.bytes.as_slice()));
        for (i, x) in s.iter().enumerate() {
            let d = decode(&r[i * STRIDE..]);
            if ROWS[x.row].role == Role::Insn && d.known().is_some() {
                assert_eq!(usize::from(d.len), x.bytes.len(), "row {}: {:02X?}", x.row, x.bytes);
                // an overlapping pair's other row, or a Lead3 stop, may take the bytes (tests/table.rs)
                let got = d.known().map(|k| usize::from(k.row));
                assert!(
                    got == Some(x.row) || got.is_none() || ROWS[got.unwrap_or(0)].bits.starts_with("11101101"),
                    "row {}: {:?}",
                    x.row,
                    d.form
                );
            }
        }
    }

    #[test]
    fn a_region_lays_each_string_at_its_stride() {
        let r = region([&[0x11_u8, 0x22][..], &[0x33]].into_iter());
        let mut want = vec![FILL; 2 * STRIDE];
        want[..2].copy_from_slice(&[0x11, 0x22]);
        want[STRIDE] = 0x33;
        assert_eq!(r, want);
        assert_eq!(addresses(3), vec![BASE, BASE + 16, BASE + 32]);
    }
}
