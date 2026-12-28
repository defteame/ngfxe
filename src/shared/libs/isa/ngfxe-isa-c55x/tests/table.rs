// SPDX-License-Identifier: MPL-2.0

//! The encoding table's structure (SPRU374G Table 6-1 as data) and its round trip: every instruction row round-trips
//! through the encoder and the decoder on 256 seeded samples; the first-byte × qualifier length table; no two rows
//! match one byte string but the three overlapping extended-register pairs, which the round trip lists; every Lead3 row
//! and every form TI's tools write otherwise is a row of the delta register (`ngfxe-c55x-deltas`).

use ngfxe_isa_c55x::decode::{self, Form, MAX_QUALS, Rows, Unknown, decode, decode_with};
use ngfxe_isa_c55x::encode::{encode, encode_bits};
use ngfxe_isa_c55x::field::{self, Kind};
use ngfxe_isa_c55x::operand::mem_ext;
use ngfxe_isa_c55x::table::{Cite, N_TABLE61, Qual, ROWS, Role};
use ngfxe_testkit::Rng;

/// The first bytes SPRU374G Table 6-1 leaves unassigned \[C\].
const UNASSIGNED: [u8; 19] = [
    0x0A, 0x0B, 0x6B, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x93, 0x97, 0x9B, 0xB9, 0xBA, 0xFD, 0xFE, 0xFF,
];

fn table61_heads() -> Vec<u8> {
    (0..=255u8)
        .filter(|&h| {
            ROWS[..N_TABLE61].iter().any(|r| {
                let m = (r.mask >> 56) as u8;
                let v = (r.value >> 56) as u8;
                h & m == v
            })
        })
        .collect()
}

#[test]
fn the_table_holds_the_manuals_393_rows_in_page_order_then_the_deltas() {
    assert_eq!(N_TABLE61, 393);
    let mut last = 2;
    for (i, r) in ROWS.iter().enumerate() {
        match r.cite {
            Cite::Table61 { page } => {
                assert!(i < N_TABLE61, "row {i} cites Table 6-1 after the deltas began");
                assert!((2..=14).contains(&page) && page >= last, "row {i}: page 6-{page}");
                last = page;
            }
            Cite::Delta(d) => {
                assert!(i >= N_TABLE61, "row {i} is a delta among Table 6-1's rows");
                assert!(d.starts_with("L3-"), "{d}");
            }
            Cite::Tools(d) => {
                assert!(i >= N_TABLE61, "row {i} is the tools' form among Table 6-1's rows");
                assert!(d.starts_with("R2-"), "{d}");
            }
        }
    }
    // the manual's first and last rows
    assert_eq!(ROWS[0].syntax, "RPTCC {k}, {C}");
    assert_eq!(ROWS[N_TABLE61 - 1].syntax, "BCC {L}, {M} != #0");
    assert!(ROWS.len() > N_TABLE61);
}

#[test]
fn the_manual_assigns_237_first_bytes_and_leaves_19_free() {
    let heads = table61_heads();
    assert_eq!(heads.len(), 237);
    let free: Vec<u8> = (0..=255u8).filter(|h| !heads.contains(h)).collect();
    assert_eq!(free, UNASSIGNED);
    // and the decoder says so, byte for byte, each head followed by zeros (no soft-dual packet there either): in the
    // revision-2 reading every one, in the Lead3's every one but 9Bh, the hardware extensions' copr() qualifier
    for h in UNASSIGNED {
        let i = decode_with(&[h, 0, 0, 0, 0, 0, 0, 0], Rows::Rev2);
        assert_eq!(i.form, Form::Unknown(Unknown::Head(h)), "{h:02X}");
        assert_eq!(i.len, 1);
        let lead3 = decode(&[h, 0, 0, 0, 0, 0, 0, 0]);
        let want = if h == 0x9B {
            Unknown::StrayQualifier(h)
        } else {
            Unknown::Head(h)
        };
        assert_eq!(lead3.form, Form::Unknown(want), "{h:02X}");
        assert_eq!(lead3.len, 1);
    }
}

#[test]
fn every_template_names_only_fields_its_row_has() {
    for (i, r) in ROWS.iter().enumerate() {
        let s = r.syntax;
        let mut at = 0;
        while let Some(o) = s[at..].find(['{', '[']) {
            let start = at + o;
            let close = if s.as_bytes()[start] == b'{' { '}' } else { ']' };
            let end = start
                + s[start..]
                    .find(close)
                    .unwrap_or_else(|| panic!("row {i}: unclosed {s:?}"));
            let letter = s.as_bytes()[start + 1];
            let has = r.bits.bytes().any(|c| c == letter);
            assert!(
                has,
                "row {i} ({}): template names {} it does not have",
                r.bits, letter as char
            );
            if close == ']' {
                let (_, w) = field::positions(r, letter);
                assert_eq!(w, 1, "row {i}: an optional text keyed on a field wider than a bit");
            }
            at = end + 1;
        }
    }
}

#[test]
fn the_memory_operand_extensions_are_table_6_2s() {
    for a in 0..=255u8 {
        let want = if a & 1 == 0 {
            0
        } else {
            match a {
                0x11 | 0x51 | 0xD1 | 0xF1 => 2,
                0x31 => 3,
                0x71 | 0x91 | 0xB1 => 0,
                _ if (a >> 1) & 0x0F == 0b0110 || (a >> 1) & 0x0F == 0b0111 => 2,
                _ => 0,
            }
        };
        assert_eq!(mem_ext(a), want, "{a:02X}");
    }
}

/// The pattern scan the core builds its per-row field table from when it is built (`field::letters`,
/// `field::positions`) is the extraction's: a row lists each field letter `field::extract` finds in it, once, and a
/// field's positions gathered from an opcode word give `extract`'s value and width -- for each single bit of the word
/// (the extraction is a gathering of bits, so the 64 decide it), all ones and none.
#[test]
fn the_scan_is_the_extraction() {
    for r in ROWS {
        let (letters, n) = field::letters(r);
        for l in field::ALPHABET.iter().map(|l| l.ch).filter(|&c| c != b'x') {
            let listed = letters[..n].iter().filter(|&&c| c == l).count();
            let found = field::extract(r, 0, l).is_some();
            assert_eq!(listed, usize::from(found), "{} {}", r.bits, l as char);
        }
        let words = (0..64).map(|b| 1u64 << b).chain([0, u64::MAX]);
        for w in words {
            for &l in &letters[..n] {
                let (at, width) = field::positions(r, l);
                let v = at[..usize::from(width)]
                    .iter()
                    .fold(0u32, |v, &p| v << 1 | ((w >> (63 - u32::from(p))) & 1) as u32);
                assert_eq!(
                    Some((v, width)),
                    field::extract(r, w, l),
                    "{} {} {w:#x}",
                    r.bits,
                    l as char
                );
            }
        }
    }
}

/// Whether two rows can match one byte string (their fixed bits agree over the shorter row's bytes).
fn overlap(a: usize, b: usize) -> bool {
    let (ra, rb) = (&ROWS[a], &ROWS[b]);
    let n = ra.len.min(rb.len) as u32;
    let keep: u64 = if n >= 8 { !0 } else { !0 << (64 - 8 * n) };
    let common = ra.mask & rb.mask & keep;
    (ra.value ^ rb.value) & common == 0
}

#[test]
fn three_overlaps_resolved_by_specificity_and_no_other() {
    let insn: Vec<usize> = (0..ROWS.len()).filter(|&i| ROWS[i].role == Role::Insn).collect();
    let mut found = Vec::new();
    for (x, &a) in insn.iter().enumerate() {
        for &b in &insn[x + 1..] {
            if overlap(a, b) {
                found.push((ROWS[a].bits, ROWS[b].bits));
            }
        }
    }
    assert_eq!(
        found,
        vec![
            ("11101011 MMMMMMMM xxxx01xx", "11101011 MMMMMMMM XXXX0101"),
            ("11101101 MMMMMMMM ssdd010x", "11101101 MMMMMMMM XXXX0101"),
            ("11101101 MMMMMMMM DDDD111x", "11101101 MMMMMMMM YYYY1111"),
        ],
        "the rows two byte strings can match"
    );
    // the more specific row wins: SUB ACx, dbl(Lmem), ACy with its x bit 0, XAsrc on 0101; pair(TAx) with its x bit 0,
    // XAdst on 1111
    // (on the Lead3 the XA rows are listed stops, so their side of each pair reports instead of decoding)
    let a = decode(&[0xED, 0x00, 0x04]);
    assert_eq!(a.row().map(|r| r.syntax), Some("SUB {s}, dbl({M}), {d}"));
    let b = decode(&[0xED, 0x00, 0x85]);
    assert!(
        matches!(b.form, Form::Unknown(Unknown::Listed(0xED, _))),
        "{:?}",
        b.form
    );
    let x = decode(&[0xED, 0x00, 0x8E]);
    assert_eq!(x.row().map(|r| r.syntax), Some("MOV dbl({M}), pair({D})"));
    assert!(!x.known().unwrap().ambiguous);
    let y = decode(&[0xED, 0x00, 0x8F]);
    assert!(
        matches!(y.form, Form::Unknown(Unknown::Listed(0xED, _))),
        "{:?}",
        y.form
    );
    // the tools' store of a 23-bit register lies in the reserved bits of RETA's: a row of revision 2's reading alone,
    // so the Lead3 reads RETA's store whatever those bits hold
    let store = |b: u8, rows| decode_with(&[0xEB, 0x00, b], rows).row().map(|r| r.syntax);
    assert_eq!(store(0xB5, Rows::Rev2), Some("MOV {X}, dbl({M})"));
    assert_eq!(store(0xB5, Rows::Lead3), Some("MOV RETA, dbl({M})"));
    assert_eq!(store(0x04, Rows::Rev2), Some("MOV RETA, dbl({M})"));
    // qualifier rows are never instructions; the hardware extensions' copr() (9Bh) is one in the Lead3's reading only
    for q in [0x98u8, 0x99, 0x9A, 0x9B, 0x9C, 0x9D] {
        assert_eq!(decode(&[q, 0x20]).form, Form::Unknown(Unknown::StrayQualifier(q)));
        assert!(decode::rows_for(q).is_empty());
    }
    assert_eq!(
        decode_with(&[0x9B, 0x20], Rows::Rev2).form,
        Form::Unknown(Unknown::Head(0x9B))
    );
}

/// Whether a Lead3 stop row shadows row `id` (the same bits).
fn shadowed(id: usize) -> bool {
    ROWS.iter().any(|s| s.role == Role::Stop && s.bits == ROWS[id].bits)
}

#[test]
fn the_six_extended_register_rows_are_lead3_stops() {
    let shadowed_rows: Vec<&str> = (0..N_TABLE61)
        .filter(|&i| shadowed(i))
        .map(|i| ROWS[i].syntax)
        .collect();
    assert_eq!(
        shadowed_rows,
        [
            "POPBOTH {Y}",
            "PSHBOTH {X}",
            "MOV {X}, {Y}",
            "AMAR {M}, {Y}",
            "MOV dbl({M}), {Y}",
            "MOV {X}, dbl({M})"
        ]
    );
    // every row with an X or Y field is one of them, and each decodes as a listed stop
    for (i, r) in ROWS[..N_TABLE61].iter().enumerate() {
        let xar = r.bits.bytes().any(|c| c == b'X' || c == b'Y');
        assert_eq!(xar, shadowed(i), "{}", r.bits);
        if xar {
            let e = encode(i, &[], false, None, &[]).unwrap();
            let mut bytes = e.bytes().to_vec();
            bytes.push(0x20);
            assert!(
                matches!(decode(&bytes).form, Form::Unknown(Unknown::Listed(..))),
                "{}",
                r.bits
            );
        }
    }
}

/// The round trip's samples a row (256 \[S\]).
const ROUND_TRIP_SAMPLES: usize = 256;

/// The five qualifiers, in byte order.
const QUALS: [Qual; 5] = [Qual::Mmap, Qual::PortRead, Qual::PortWrite, Qual::Lr, Qual::Cr];

/// A seeded permutation of `0..256`: a field of up to eight bits takes its value in sample `s` from its own
/// permutation, so over 256 samples each of its values appears `256 / 2^w` times and the fields vary independently.
fn permutation(rng: &mut Rng) -> [u8; 256] {
    let mut p = [0u8; 256];
    for (i, v) in p.iter_mut().enumerate() {
        *v = i as u8;
    }
    for i in (1..256).rev() {
        let j = (rng.u64() % (i as u64 + 1)) as usize;
        p.swap(i, j);
    }
    p
}

/// A value of a field wider than eight bits: the edges (0, 1, the sign boundary on both sides, all ones and one
/// less) in the samples `k` points them at, else a seeded random value.
fn wide(rng: &mut Rng, w: u8, k: usize) -> u32 {
    let mask = if w >= 32 { u32::MAX } else { (1 << w) - 1 };
    let edges = [0, 1, mask >> 1, (mask >> 1) + 1, mask, mask - 1];
    edges.get(k).map_or(rng.u64() as u32 & mask, |e| e & mask)
}

/// The qualifiers a sample carries: none (half the samples), one, or two distinct ones ([`MAX_QUALS`]).
fn quals_for(rng: &mut Rng) -> Vec<Qual> {
    let pick = rng.u64();
    let a = QUALS[(pick >> 8) as usize % 5];
    let b = QUALS[((pick >> 16) as usize % 4 + 1 + (pick >> 8) as usize % 5) % 5];
    match pick % 10 {
        0..=4 => vec![],
        5..=8 => vec![a],
        _ => vec![a, b],
    }
}

/// Every instruction row (Table 6-1's and the Lead3 deltas', not the stops) round-trips on 256 seeded samples:
/// encode → decode → the same row, fields, parallel bit, extension, qualifiers and length → encode from what was
/// decoded → identical bytes. Every value of every field up to eight bits wide is met (the memory operand byte's 256
/// included, with its 2- and 3-byte extensions at their edges); wider fields meet their edges and random values.
/// The rows a reading decodes: the Lead3's, Table 6-1's instruction rows less the six extended-register rows its stops
/// shadow, plus the Lead3 rows; revision 2's, Table 6-1's instruction rows, the extended-register rows among them, plus
/// the tools' form and `NOP_16`.
fn rows_of(reading: Rows) -> Vec<usize> {
    (0..ROWS.len())
        .filter(|&id| ROWS[id].role == Role::Insn)
        .filter(|&id| match reading {
            Rows::Lead3 => !shadowed(id) && ROWS[id].is_in(reading),
            Rows::Rev2 => ROWS[id].is_in(reading),
        })
        .collect()
}

/// The encoding round trip of every row `reading` decodes, 256 seeded samples a row: the rows checked. The
/// seed is fixed, not `NGFXE_TEST_SEED`'s: the table is small enough that one covers it.
fn round_trip(reading: Rows, seed: u64) -> usize {
    let mut rng = Rng::seeded(seed);
    let ids = rows_of(reading);
    for &id in &ids {
        let r = &ROWS[id];
        let (letters, n) = field::letters(r);
        let perms: Vec<[u8; 256]> = (0..n).map(|_| permutation(&mut rng)).collect();
        let mut seen = vec![[0u64; 4]; n];
        let mut ext_edge = 0;
        for s in 0..ROUND_TRIP_SAMPLES {
            let mut fields = Vec::new();
            for (f, &l) in letters[..n].iter().enumerate() {
                let (_, w) = field::positions(r, l);
                let v = if w <= 8 {
                    u32::from(perms[f].get(s).copied().unwrap_or(0)) & ((1 << w) - 1)
                } else {
                    wide(&mut rng, w, (s + 3 * f) % ROUND_TRIP_SAMPLES)
                };
                if w <= 8 {
                    seen[f][(v >> 6) as usize] |= 1 << (v & 63);
                }
                fields.push((l, v));
            }
            let par = r.e_bit.is_some() && rng.u64() & 1 == 1;
            let mem = fields.iter().find(|(l, _)| *l == b'M').map(|&(_, v)| v as u8);
            let ext = match mem.map(mem_ext) {
                Some(n @ (2 | 3)) => {
                    ext_edge += 1;
                    Some(wide(&mut rng, 8 * n - u8::from(n == 3), ext_edge - 1))
                }
                _ => None,
            };
            let quals = quals_for(&mut rng);
            let enc = encode(id, &fields, par, ext, &quals).unwrap_or_else(|e| panic!("row {id} ({}): {e:?}", r.bits));
            let mut bytes = enc.bytes().to_vec();
            bytes.extend_from_slice(&[0x20, 0x20]); // a NOP after, never a qualifier
            let d = decode_with(&bytes, reading);
            let k = d
                .known()
                .unwrap_or_else(|| panic!("row {id} ({}): {:?} from {bytes:02X?}", r.bits, d.form));
            assert_eq!(
                k.row as usize, id,
                "row {id} ({}) decoded as {}",
                r.bits, ROWS[k.row as usize].bits
            );
            assert!(!k.ambiguous, "row {id}: ambiguous");
            assert_eq!(d.len as usize, enc.bytes().len(), "row {id}: length");
            assert_eq!(d.parallel(), par, "row {id}: the parallel bit");
            for &(l, v) in &fields {
                assert_eq!(d.field(l).map(|f| f.0), Some(v), "row {id}: field {}", l as char);
            }
            assert_eq!(ext.map(|_| k.ext), ext, "row {id}: extension");
            assert_eq!(usize::from(k.nquals), quals.len(), "row {id}: qualifiers");
            assert!(quals.iter().all(|&q| d.quals().has(q)), "row {id}: qualifiers");
            // the bytes again, from what was decoded
            let decoded: Vec<(u8, u32)> = letters[..n].iter().map(|&l| (l, d.field(l).unwrap().0)).collect();
            let again = encode(id, &decoded, d.parallel(), (k.ext_len > 0).then_some(k.ext), &quals).unwrap();
            assert_eq!(again.bytes(), enc.bytes(), "row {id}: bytes");
        }
        for (f, &l) in letters[..n].iter().enumerate() {
            let (_, w) = field::positions(r, l);
            if w <= 8 {
                let met: u32 = seen[f].iter().map(|b| b.count_ones()).sum();
                assert_eq!(met, 1 << w, "row {id}: field {} met {met} of its values", l as char);
            }
        }
    }
    ids.len()
}

/// Every instruction row (Table 6-1's and the Lead3 deltas', not the stops) round-trips on 256 seeded samples:
/// encode → decode → the same row, fields, parallel bit, extension, qualifiers and length → encode from what was
/// decoded → identical bytes. Every value of every field up to eight bits wide is met (the memory operand byte's 256
/// included, with its 2- and 3-byte extensions at their edges); wider fields meet their edges and random values.
#[test]
fn every_row_round_trips_on_256_seeded_samples() {
    // Table 6-1's 393 rows less the 6 extended-register stops and the 5 qualifiers, plus the 9 delta rows
    assert_eq!(round_trip(Rows::Lead3, 0x0D11_C55E), 393 - 6 - 5 + 9);
}

/// The encoding round trip in the revision-2 reading: every Table 6-1 instruction row, the six extended-register rows
/// among them, the tools' form, `NOP_16` and the two loads of MDP05 and MDP67 round-trip the same way; the Lead3's
/// other rows are no rows there.
#[test]
fn every_table_6_1_row_round_trips_in_the_revision_2_reading() {
    assert_eq!(round_trip(Rows::Rev2, 0x0D11_2E72), 393 - 5 + 4);
    // the Lead3's own rows: an MDP constant or store and copr(k6) are unassigned sub-codes in revision 2; an MDP load
    // (R2-MDP-LOAD), NOP_16 (R2-NOP16) and an extended-register row decode
    let k7 = |bits: &str| encode_bits(bits, &[(b'k', 0x40)], false, None, &[]).unwrap();
    let smem = |bits: &str| encode_bits(bits, &[(b'M', 0x61)], false, None, &[]).unwrap();
    for (mdp, rev2) in [
        (k7("0001011E xxxxxkkk kkkk0001"), false),
        (k7("0001011E xxxxxkkk kkkk0010"), false),
        (smem("11011100 MMMMMMMM 1101xx10"), true), // not-a-model-name: an opcode bit pattern
        (smem("11011100 MMMMMMMM 1110xx10"), true), // not-a-model-name: an opcode bit pattern
        (smem("11100101 MMMMMMMM 110110xx"), false),
        (smem("11100101 MMMMMMMM 111010xx"), false),
    ] {
        let mut b = mdp.bytes().to_vec();
        b.push(0x20);
        assert!(decode(&b).known().is_some());
        if rev2 {
            assert_eq!(decode_with(&b, Rows::Rev2), decode(&b));
        } else {
            assert_eq!(decode_with(&b, Rows::Rev2).form, Form::Unknown(Unknown::Code(b[0])));
        }
    }
    assert_eq!(
        decode_with(&[0x5E, 0x40, 0x20], Rows::Rev2).form,
        Form::Unknown(Unknown::Code(0x5E))
    );
    let nop = [0x5E, 0x80, 0x20];
    assert_eq!(decode_with(&nop, Rows::Rev2), decode(&nop));
    let xar = [0x90, 0x12, 0x20];
    assert!(matches!(decode(&xar).form, Form::Unknown(Unknown::Listed(0x90, _))));
    let rev2 = decode_with(&xar, Rows::Rev2);
    assert_eq!(rev2.row().map(|r| r.syntax), Some("MOV {X}, {Y}"));
    assert_eq!(decode(&[0x20]), decode_with(&[0x20], Rows::default()));
}

/// The row ids are stable (the table's module docs): the count, the pages' order, the other rows after Table 6-1's, and
/// a digest of every row's id, pattern and template. A change to any row changes the digest; the digest is then
/// updated in the same commit, which says what changed, so no pattern changes unannounced.
#[test]
fn row_ids_are_stable() {
    assert_eq!(
        ROWS.len(),
        411,
        "393 Table 6-1 rows, 7 Lead3 rows that decode, 6 Lead3 stops, the soft-dual packet, then the hardware \
         extensions' qualifier and two rows, and the tools' store of a 23-bit register"
    );
    assert!(
        ROWS[N_TABLE61..]
            .iter()
            .all(|r| !matches!(r.cite, Cite::Table61 { .. }))
    );
    let pages: Vec<u8> = ROWS[..N_TABLE61]
        .iter()
        .map(|r| match r.cite {
            Cite::Table61 { page } => page,
            Cite::Delta(_) | Cite::Tools(_) => 0,
        })
        .collect();
    let per_page: Vec<usize> = (2..=14).map(|p| pages.iter().filter(|&&q| q == p).count()).collect();
    assert_eq!(
        per_page,
        [27, 33, 31, 33, 31, 29, 22, 29, 33, 33, 33, 33, 26],
        "the rows per page"
    );
    // FNV-1a over "id pattern template" lines
    let h = ROWS
        .iter()
        .enumerate()
        .fold(ngfxe_digest::fnv::FNV1A64_OFFSET, |h, (id, r)| {
            ngfxe_digest::fnv::fnv1a64(h, format!("{id} {} {}\n", r.bits, r.syntax).as_bytes())
        });
    // Rows 407-409 appended: the hardware extensions' qualifier copr() (`10011011`, `L3-COPR-QUAL`), the 24-bit store
    // (`11101011 MMMMMMMM kkss00kk`, `L3-COPR-STORE`) and copr(k6) (`0101111E 01kkkkkk`, `L3-COPR-K6`); row 410: the
    // store of a 23-bit register as TI's tools write it (`11101011 MMMMMMMM XXXX0101`, `R2-XA-STORE`)
    assert_eq!(
        h, 0x6A4B_F4B5_BE64_726D,
        "the rows changed: say what changed and update the digest"
    );
}

/// The first-byte × qualifier length table: for every first byte and every qualifier (none or one
/// of the five), the length the engine takes is the row's opcode, its extension and the qualifier; a byte no row starts
/// with, a stray qualifier and a listed stop take one byte and consume no qualifier.
#[test]
fn the_first_byte_by_qualifier_length_table() {
    // lengths[head][q]: the longest instruction a head starts (fields zero: the memory operand @0, no extension), with
    // no qualifier (q = 0) or one of the five after it; 1 for a head that starts none
    let mut lengths = [[0u8; 6]; 256];
    let mut pairs = 0;
    for h in 0..=255u8 {
        let rows: Vec<usize> = decode::rows_for(h)
            .iter()
            .map(|&id| id as usize)
            .filter(|&id| ROWS[id].role == Role::Insn && !shadowed(id))
            .collect();
        for (qi, q) in core::iter::once(None)
            .chain(QUALS.iter().copied().map(Some))
            .enumerate()
        {
            let quals: Vec<Qual> = q.into_iter().collect();
            let mut longest = 0;
            for &id in &rows {
                let mut bytes = encode(id, &[], false, None, &quals).unwrap().bytes().to_vec();
                bytes[0] = h; // the head's E and field bits
                bytes.extend_from_slice(&[0x20, 0x20]);
                let d = decode(&bytes);
                let Some(k) = d.known().filter(|k| k.row as usize == id) else {
                    continue; // a more specific row takes these bytes
                };
                assert_eq!(
                    usize::from(d.len),
                    usize::from(ROWS[id].len) + quals.len(),
                    "{h:02X} {}",
                    ROWS[id].bits
                );
                assert_eq!(
                    (k.nquals, k.ext_len),
                    (quals.len() as u8, 0),
                    "{h:02X} {}",
                    ROWS[id].bits
                );
                longest = longest.max(d.len);
                pairs += 1;
            }
            if rows.is_empty() {
                let mut bytes = vec![h];
                bytes.extend(q.map(Qual::byte));
                bytes.extend_from_slice(&[0x20; 7]);
                let d = decode(&bytes);
                assert!(
                    d.known().is_none() && d.len == 1 && d.quals().is_empty(),
                    "{h:02X}: {:?}",
                    d.form
                );
                longest = 1;
            }
            lengths[h as usize][qi] = longest;
        }
    }
    // the table's shape: a qualifier adds one byte after every instruction and none to an unknown; no opcode is longer
    // than five bytes (the longest row, before an extension); every assigned head starts an instruction
    for (h, row) in lengths.iter().enumerate() {
        let unknown = decode::rows_for(h as u8)
            .iter()
            .all(|&id| ROWS[id as usize].role != Role::Insn || shadowed(id as usize));
        for &l in &row[1..] {
            assert_eq!(l, if unknown { 1 } else { row[0] + 1 }, "{h:02X}: {row:?}");
        }
        assert!((1..=5).contains(&row[0]), "{h:02X}: {row:?}");
    }
    assert!(pairs > 6 * 380, "{pairs}");
    assert_eq!(MAX_QUALS, 2);
}

/// Every row outside Table 6-1 is a row of the delta register, and where the register says the row stands agrees with
/// its role: an adopted encoding decodes, a stop reports.
#[test]
fn every_row_outside_the_manual_is_a_register_row() {
    use ngfxe_c55x_deltas::{Standing, entry};
    for r in ROWS {
        let (Cite::Delta(d) | Cite::Tools(d)) = r.cite else {
            continue;
        };
        let e = entry(d).unwrap_or_else(|| panic!("{d}: no register row"));
        match r.role {
            Role::Insn | Role::SoftDual | Role::Qualifier(Qual::Copr) => {
                assert_eq!(e.standing, Standing::Adopted, "{d}");
            }
            Role::Stop => assert_eq!(e.standing, Standing::Stop, "{d}"),
            Role::Qualifier(_) => panic!("{d}: a delta qualifier other than copr()"),
        }
    }
}

/// Every head the decoder reports as unknown ([`Unknown::Head`]) is covered by a register row: a stop, a hypothesis
/// under test or a retired candidate whose pattern starts with that byte (`E` either value).
#[test]
fn every_unassigned_head_has_a_register_row() {
    use ngfxe_c55x_deltas::ENTRIES;
    let heads_of = |pattern: &str| -> Vec<u8> {
        let mut out = Vec::new();
        for alt in pattern.split([';', '/']) {
            let bits: String = alt.split_whitespace().take(2).collect();
            if bits.len() != 8 || !bits.bytes().all(|c| matches!(c, b'0' | b'1' | b'E' | b'x')) {
                continue;
            }
            for h in 0..=255u8 {
                let fits = bits.bytes().enumerate().all(|(i, c)| {
                    let b = (h >> (7 - i)) & 1;
                    match c {
                        b'0' => b == 0,
                        b'1' => b == 1,
                        _ => true,
                    }
                });
                if fits {
                    out.push(h);
                }
            }
        }
        out
    };
    for h in UNASSIGNED {
        // four bytes: a soft-dual head (8A-8F) reads its second opcode from the fourth, here no instruction's; 9Bh is
        // the Lead3's copr() qualifier (L3-COPR-QUAL)
        let unknown = if h == 0x9B {
            Unknown::StrayQualifier(h)
        } else {
            Unknown::Head(h)
        };
        assert_eq!(decode(&[h, 0x20, 0x20, 0x20]).form, Form::Unknown(unknown));
        let rows: Vec<&str> = ENTRIES
            .iter()
            .filter(|e| heads_of(e.pattern).contains(&h))
            .map(|e| e.id)
            .collect();
        assert!(!rows.is_empty(), "{h:02X}: no register row");
    }
}

#[test]
fn the_alphabet_kinds_cover_every_letter_used() {
    for r in ROWS {
        for c in r.bits.bytes() {
            if matches!(c, b' ' | b'0' | b'1' | b'E') {
                continue;
            }
            assert!(field::kind_of(c).is_some(), "{}: {}", r.bits, c as char);
        }
        if let Some(m) = r.mem {
            assert_eq!(field::kind_of(b'M'), Some(Kind::Mem));
            assert_eq!(
                m, 1,
                "every memory operand byte follows the first opcode byte: {}",
                r.bits
            );
        }
    }
}
