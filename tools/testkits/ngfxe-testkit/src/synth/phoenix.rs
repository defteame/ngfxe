// SPDX-License-Identifier: MPL-2.0

//! Phoenix flash containers: `u8 type`, `u32be L` (token-area length), `u32be N` (token count), N tokens
//! `{u8 id, LEN, data}`, then records to EOF. LEN is `u16be` for `F3` in any type, for `E1` in `A2`, and for
//! `E4`/`E5`/`EA` in `B0`/`B1`/`B3`; `u8` otherwise (including `E5` in `A6`). A `0x14` record is
//! `14 | u32be address | dchk = twos(payload) | u24be len | hchk = ones(+1..+8) | payload`. Validated by: with this
//! width table every measured container walks exactly N tokens to `5 + L` (8,682/8,682 `A2`), and both sums hold on all
//! 1,579,158 records. The other record builders — `0x2E`, the Bluetooth `0x25`, `0x26`, `0x21`, `0x20`, the disk
//! `0x28`, BB5's `0x54`/`0x5D` — and the loaders each name their measurement; the corpus re-measures them only where it
//! holds the type (`0x14` and the loaders: `ngfxe-fmt-phoenix`'s corpus trial).

use crate::reference::{ones, twos};

/// One token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// The id.
    pub id: u8,
    /// The value.
    pub value: Vec<u8>,
}

impl Token {
    /// A token whose value is `text` and a NUL (`C2`, `C3`).
    #[must_use]
    pub fn asciiz(id: u8, text: &str) -> Token {
        let mut value = text.as_bytes().to_vec();
        value.push(0);
        Token { id, value }
    }

    /// An erase-areas token (`C8`): inclusive `{u32be start, u32be end}` pairs.
    #[must_use]
    pub fn erase_areas(areas: &[(u32, u32)]) -> Token {
        let value = areas
            .iter()
            .flat_map(|(s, e)| s.to_be_bytes().into_iter().chain(e.to_be_bytes()))
            .collect();
        Token { id: 0xC8, value }
    }
}

/// Whether token `id` of container `kind` has a 16-bit length.
#[must_use]
pub fn wide(kind: u8, id: u8) -> bool {
    id == 0xF3
        || (kind == 0xA2 && id == 0xE1)
        || (matches!(kind, 0xB0 | 0xB1 | 0xB3) && matches!(id, 0xE4 | 0xE5 | 0xEA))
}

/// A `0x14` record.
#[must_use]
pub fn record14(address: u32, payload: &[u8]) -> Vec<u8> {
    let len = u32::try_from(payload.len()).expect("payload fits u24");
    assert!(len < 1 << 24, "a 0x14 payload length is u24");
    let mut hdr = Vec::with_capacity(10);
    hdr.push(0x14);
    hdr.extend_from_slice(&address.to_be_bytes());
    hdr.push(twos(payload));
    hdr.extend_from_slice(&len.to_be_bytes()[1..]);
    let hchk = ones(&hdr[1..9]);
    hdr.push(hchk);
    hdr.extend_from_slice(payload);
    hdr
}

/// `0x14` records covering `data` at `base`, cut at absolute multiples of `block` (the measured split rule), skipping
/// the `holes` (address ranges never written).
#[must_use]
pub fn records_from_image(base: u32, data: &[u8], block: u32, holes: &[core::ops::Range<u32>]) -> Vec<u8> {
    let mut out = Vec::new();
    let end = base + data.len() as u32;
    let mut a = base;
    while a < end {
        if let Some(h) = holes.iter().find(|h| h.contains(&a)) {
            a = h.end;
            continue;
        }
        let next_block = (a / block + 1) * block;
        let next_hole = holes
            .iter()
            .filter(|h| h.start > a)
            .map(|h| h.start)
            .min()
            .unwrap_or(u32::MAX);
        let stop = next_block.min(next_hole).min(end);
        let s = (a - base) as usize;
        let e = (stop - base) as usize;
        out.extend(record14(a, &data[s..e]));
        a = stop;
    }
    out
}

/// A `0x2E` mass-memory record: `2E | u8 device | u24be sector | dchk | u24be len | hchk | payload` (TriX's writer
/// layout, validated on 297,476 records and 835/835 FAT boot sectors at the lowest sector).
#[must_use]
pub fn record2e(device: u8, sector: u32, payload: &[u8]) -> Vec<u8> {
    assert!(sector < 1 << 24 && payload.len() < 1 << 24, "u24 fields");
    let mut h = vec![0x2E, device];
    h.extend_from_slice(&sector.to_be_bytes()[1..]);
    h.push(twos(payload));
    h.extend_from_slice(&(payload.len() as u32).to_be_bytes()[1..]);
    let c = ones(&h[1..9]);
    h.push(c);
    h.extend_from_slice(payload);
    h
}

/// A `0x25` Bluetooth version record: `25 | n | text[n - 1] | ones(n, text)`.
#[must_use]
pub fn bt_version(text: &[u8]) -> Vec<u8> {
    let n = u8::try_from(text.len() + 1).expect("a short version text");
    let mut r = vec![0x25, n];
    r.extend_from_slice(text);
    let c = ones(&r[1..]);
    r.push(c);
    r
}

/// A `0x26` Bluetooth image descriptor: `26 | u32be len | u32be xor | ones(+1..+8)` (7/7).
#[must_use]
pub fn bt_image(len: u32, xor: u32) -> Vec<u8> {
    let mut r = vec![0x26];
    r.extend_from_slice(&len.to_be_bytes());
    r.extend_from_slice(&xor.to_be_bytes());
    let c = ones(&r[1..9]);
    r.push(c);
    r
}

/// A `0x21` Bluetooth announce: `21 | u32be len | ones(+1..+4)`, six bytes with no payload (13/13; TriX's 16-byte
/// reading is wrong).
#[must_use]
pub fn bt_announce(len: u32) -> Vec<u8> {
    let mut r = vec![0x21];
    r.extend_from_slice(&len.to_be_bytes());
    let c = ones(&r[1..5]);
    r.push(c);
    r
}

/// A `0x20` Bluetooth chunk: `20 | u32be len | ones(+1..+4) | payload` (6,131/6,131).
#[must_use]
pub fn bt_chunk(payload: &[u8]) -> Vec<u8> {
    let mut r = vec![0x20];
    r.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let c = ones(&r[1..5]);
    r.push(c);
    r.extend_from_slice(payload);
    r
}

/// The XOR of the little-endian words of `bytes` (the `0x26` image XOR), word by word.
#[must_use]
pub fn xor32_le(bytes: &[u8]) -> u32 {
    let mut x = 0u32;
    for w in bytes.chunks(4) {
        let mut b = [0u8; 4];
        b[..w.len()].copy_from_slice(w);
        x ^= u32::from_le_bytes(b);
    }
    x
}

/// A `0x28` disk record: `28 | u32 0 | dchk | partition | op | u32be len | 00 00 00 | hchk | payload`
/// (a `u32` length; 7/7 header sums on the two real files walked).
#[must_use]
pub fn record28(partition: u8, op: u8, payload: &[u8]) -> Vec<u8> {
    let mut r = vec![0x28, 0, 0, 0, 0, twos(payload), partition, op];
    r.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    r.extend_from_slice(&[0, 0, 0]);
    let c = ones(&r[1..15]);
    r.push(c);
    r.extend_from_slice(payload);
    r
}

/// The XOR of the big-endian halfwords of `bytes` (BB5 data sums), halfword by halfword.
#[must_use]
pub fn xor16_be(bytes: &[u8]) -> u16 {
    let mut x = 0u16;
    for h in bytes.chunks(2) {
        x ^= (u16::from(h[0]) << 8) | u16::from(*h.get(1).unwrap_or(&0));
    }
    x
}

/// A BB5 `0x54` data block with a 19-byte header:
/// `54 | u16 subtype | 14 | asic | device | index 00 | u16be xor16 | 00 | u32be len | u32be address | hchk | payload`
/// (`hl = 5 + byte[3]`, len at `hl − 9`, address at `hl − 5`; 2,506/2,506).
#[must_use]
pub fn bb5_block(subtype: u16, asic: u8, device: u8, address: u32, payload: &[u8]) -> Vec<u8> {
    let mut r = vec![0x54];
    r.extend_from_slice(&subtype.to_be_bytes());
    r.extend_from_slice(&[14, asic, device, 0]);
    r.extend_from_slice(&xor16_be(payload).to_be_bytes());
    r.push(0);
    r.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    r.extend_from_slice(&address.to_be_bytes());
    let c = ones(&r[1..18]);
    r.push(c);
    r.extend_from_slice(payload);
    r
}

/// A BB5 `0x5D` certificate record of subtype `0x0127` (`hl` 50): a 20-byte field, a 12-byte name, the ASIC at
/// `+0x24` (device and index 0), the XOR16 at `+0x27`, length at `+0x29`, address at `+0x2D`, the header sum at
/// `hl − 1` (19/19, fixed offsets).
#[must_use]
pub fn bb5_cert(name: &[u8], asic: u8, address: u32, payload: &[u8]) -> Vec<u8> {
    let hl = 50usize;
    let mut r = vec![0u8; hl];
    r[0] = 0x5D;
    r[1..3].copy_from_slice(&0x0127u16.to_be_bytes());
    r[3] = (hl - 5) as u8;
    r[4..0x18].fill(0xA5); // a synthetic stand-in for the 20-byte field
    r[0x18..0x18 + name.len().min(12)].copy_from_slice(&name[..name.len().min(12)]);
    r[0x24] = asic;
    r[0x27..0x29].copy_from_slice(&xor16_be(payload).to_be_bytes());
    r[0x29..0x2D].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    r[0x2D..0x31].copy_from_slice(&address.to_be_bytes());
    r[hl - 1] = ones(&r[1..hl - 1]);
    r.extend_from_slice(payload);
    r
}

/// A loader of `kind` (`A0`, `A1`, `A6`, `B0`, `B1`, `B3`): tokens, then the opaque `dataBin` to EOF.
#[must_use]
pub fn loader(kind: u8, tokens: &[Token], data_bin: &[u8]) -> Vec<u8> {
    container(kind, tokens, data_bin)
}

/// A container of `kind` with `tokens` and the raw record stream `records`.
#[must_use]
pub fn container(kind: u8, tokens: &[Token], records: &[u8]) -> Vec<u8> {
    let mut area = Vec::new();
    for t in tokens {
        area.push(t.id);
        if wide(kind, t.id) {
            area.extend_from_slice(&(t.value.len() as u16).to_be_bytes());
        } else {
            area.push(u8::try_from(t.value.len()).expect("a u8-length token value fits u8"));
        }
        area.extend_from_slice(&t.value);
    }
    let l = (4 + area.len()) as u32; // L counts from +5: the N field and the tokens
    let mut out = vec![kind];
    out.extend_from_slice(&l.to_be_bytes());
    out.extend_from_slice(&(tokens.len() as u32).to_be_bytes());
    out.extend(area);
    out.extend_from_slice(records);
    out
}

/// The tokens of a typical DCT-4 MCU file (the RH-20 order `C8 C2 C3 DA C9 CA CB CD CE CF D1 D4 D3`) with synthetic
/// values where the real ones are per build.
#[must_use]
pub fn typical_mcu_tokens(erase: &[(u32, u32)]) -> Vec<Token> {
    vec![
        Token::erase_areas(erase),
        Token::asciiz(0xC2, "DCT4"),
        Token::asciiz(0xC3, "DCT4 ALGORITHM"),
        Token {
            id: 0xDA,
            value: vec![0x01],
        },
        Token {
            id: 0xC9,
            value: vec![0x09],
        },
        Token {
            id: 0xCA,
            value: vec![0x0D, 0x0C],
        },
        Token {
            id: 0xCB,
            value: vec![0xA5; 32],
        },
        Token {
            id: 0xCD,
            value: vec![0, 1, 0x86, 0xA0, 0, 0, 0, 0],
        },
        Token {
            id: 0xCE,
            value: vec![0, 0x63, 0x2E, 0xA0, 0, 0, 0, 0],
        },
        Token {
            id: 0xCF,
            value: vec![0, 0x63, 0x2E, 0xA0, 0, 0, 0, 0],
        },
        Token {
            id: 0xD1,
            value: vec![0, 0, 0xC7, 0x38, 0, 0, 0, 0],
        },
        Token {
            id: 0xD4,
            value: vec![0x01, 0x20, 0x11, 0x20],
        },
        Token {
            id: 0xD3,
            value: vec![0x5A; 64],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::{Token, container, record14, records_from_image, typical_mcu_tokens, wide};
    use crate::reference::{ones, twos};

    #[test]
    fn widths_follow_the_measured_table() {
        assert!(wide(0xA2, 0xF3) && wide(0xB2, 0xF3));
        assert!(wide(0xA2, 0xE1) && !wide(0xB2, 0xE1));
        assert!(wide(0xB0, 0xE5) && !wide(0xA6, 0xE5));
        assert!(!wide(0xA2, 0xC8));
    }

    #[test]
    fn records_carry_both_sums_and_skip_holes() {
        let r = record14(0x0100_0000, &[1, 2, 3]);
        assert_eq!(r[0], 0x14);
        assert_eq!(r[5], twos(&[1, 2, 3]));
        assert_eq!(&r[6..9], &[0, 0, 3]);
        assert_eq!(r[9], ones(&r[1..9]));
        let data = vec![0xEEu8; 0x100];
        let hole = core::iter::once(0x0100_002C..0x0100_0064).collect::<Vec<_>>();
        let recs = records_from_image(0x0100_0000, &data, 0x40, &hole);
        // [0,2C) then [64,80) [80,C0) [C0,100)
        let mut at = 0;
        let mut spans = Vec::new();
        while at < recs.len() {
            let addr = u32::from_be_bytes(recs[at + 1..at + 5].try_into().unwrap());
            let len = u32::from_be_bytes([0, recs[at + 6], recs[at + 7], recs[at + 8]]) as usize;
            spans.push((addr - 0x0100_0000, len));
            at += 10 + len;
        }
        assert_eq!(spans, vec![(0, 0x2C), (0x64, 0x1C), (0x80, 0x40), (0xC0, 0x40)]);
    }

    #[test]
    fn the_header_counts_tokens_and_the_area_length() {
        let toks = typical_mcu_tokens(&[(0x0100_0000, 0x0100_FFFF)]);
        let c = container(0xA2, &toks, &[]);
        let l = u32::from_be_bytes(c[1..5].try_into().unwrap()) as usize;
        let n = u32::from_be_bytes(c[5..9].try_into().unwrap()) as usize;
        assert_eq!(n, 13);
        assert_eq!(5 + l, c.len());
        let wide_one = container(
            0xA2,
            &[Token {
                id: 0xE1,
                value: vec![0; 0x23],
            }],
            &[],
        );
        assert_eq!(&wide_one[9..12], &[0xE1, 0x00, 0x23]);
    }
}
