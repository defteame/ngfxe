// SPDX-License-Identifier: MPL-2.0

//! BB5 flash files (`B2`), as the BB5 corpus measured them (`ngfxe-fmt-phoenix`'s BB5 reader):
//!
//! - the token area with BB5's length widths: `EE` a `u16be` length, `FA` a zero byte then a `u32be` length, `F3` a
//!   `u16be` length, every other token a `u8` (every one of the corpus's 4,210 distinct `B2` files walks exactly `N`
//!   tokens onto `5 + L` with this table);
//! - data blocks `54 · 01 · 17 · 0E · asic, device, index · u16be xor16 · 01 · u32be len · u32be address · hchk`;
//! - certificates `5D · 01 · 27 · 2D · 20-byte key digest · name[12] · asic, device, index · u16be xor16 · u32be len
//!   · u32be address · hchk`, whose payload is the partition's first `len` bytes (0x400 measured);
//! - the common header (`0x809795A3`): `u32le` version 2, key id, time, then `start` at `+0x1C`, `last` at `+0x20`
//!   and the SHA-1 of the partition's bytes `[start, last]` at `+0x24` — the partition's bytes counting the
//!   certificate's payload as its first kilobyte (a `start` of 0x3D0 hashes the payload's tail); a partition whose
//!   name carries `*` stores its bytes from `start` as raw DEFLATE and hashes them inflated; `last` 0 hashes a table
//!   of `{u32le start, u32le last, SHA-1}` entries at `start`, each entry a range of the partition; from mid-2009 the
//!   certificate's digest is stored with bit 7 of its first byte inverted ([`marked`]);
//! - a TOC of 32-byte entries `{u32le offset from the table, u32le size, 0, 0, u32le load, name[12]}`.
//!
//! Nothing here is cut from firmware: keys, names and contents are synthetic.

/// SHA-1 of `bytes`: the one home's, under the name the BB5 trials import it by.
pub use ngfxe_digest::sha1;

use crate::reference::ones;
use crate::synth::phoenix::{Token, xor16_be};

/// The common header's magic.
const COMMON_MAGIC: u32 = 0x8097_95A3;
/// KEYS' payload magic.
pub const KEYS_MAGIC: u32 = 0x337D_3C19;
/// PRIMAPP's payload magic.
pub const PRIMAPP_MAGIC: u32 = 0x5A99_1032;
/// The certificate payload's length.
const CERT_LEN: usize = 0x400;

/// A `B2` container: `tokens` with BB5's widths, then `records`.
///
/// # Panics
/// When a `u8`-length token's value exceeds 255 bytes (a builder misuse).
#[must_use]
pub fn b2(tokens: &[Token], records: &[u8]) -> Vec<u8> {
    let mut area = Vec::new();
    for t in tokens {
        area.push(t.id);
        match t.id {
            0xEE | 0xF3 => area.extend_from_slice(&(t.value.len() as u16).to_be_bytes()),
            0xFA => {
                area.push(0);
                area.extend_from_slice(&(t.value.len() as u32).to_be_bytes());
            }
            _ => area.push(u8::try_from(t.value.len()).expect("a u8-length token value fits u8")),
        }
        area.extend_from_slice(&t.value);
    }
    let l = (4 + area.len()) as u32;
    let mut out = vec![0xB2];
    out.extend_from_slice(&l.to_be_bytes());
    out.extend_from_slice(&(tokens.len() as u32).to_be_bytes());
    out.extend(area);
    out.extend_from_slice(records);
    out
}

/// A token of `id` whose value is `value`.
#[must_use]
pub fn token(id: u8, value: &[u8]) -> Token {
    Token {
        id,
        value: value.to_vec(),
    }
}

/// The `F7` token: the record count and two bytes.
#[must_use]
pub fn f7(records: u32) -> Token {
    let mut v = records.to_be_bytes().to_vec();
    v.extend_from_slice(&[0, 1]);
    token(0xF7, &v)
}

/// A device `(asic, device, index)` and its erase areas `(start, end_inclusive)`.
pub type EraseEntry<'a> = ((u8, u8, u8), &'a [(u32, u32)]);

/// The `C8` token of BB5: a count, then `{0x12, len, asic, device, index, (u32be start, u32be end)*}` entries.
#[must_use]
pub fn erase(entries: &[EraseEntry<'_>]) -> Token {
    let mut v = vec![entries.len() as u8];
    for ((a, d, i), areas) in entries {
        v.push(0x12);
        v.push((3 + areas.len() * 8) as u8);
        v.extend_from_slice(&[*a, *d, *i]);
        for (s, e) in *areas {
            v.extend_from_slice(&s.to_be_bytes());
            v.extend_from_slice(&e.to_be_bytes());
        }
    }
    token(0xC8, &v)
}

/// One data block (`0x54`, block type `0x17`).
#[must_use]
pub fn block(asic: u8, device: u8, address: u32, payload: &[u8]) -> Vec<u8> {
    let mut r = vec![0x54, 0x01, 0x17, 0x0E, asic, device, 0];
    r.extend_from_slice(&xor16_be(payload).to_be_bytes());
    r.push(0x01);
    r.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    r.extend_from_slice(&address.to_be_bytes());
    let c = ones(&r[1..]);
    r.push(c);
    r.extend_from_slice(payload);
    r
}

/// `bytes` at `address` as data blocks of at most `chunk` bytes.
#[must_use]
pub fn blocks(asic: u8, device: u8, address: u32, bytes: &[u8], chunk: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, c) in bytes.chunks(chunk.max(1)).enumerate() {
        out.extend(block(asic, device, address + (i * chunk.max(1)) as u32, c));
    }
    out
}

/// A certificate (`0x5D`, block type `0x27`) of the partition `name` at `address`, signed under `key`.
#[must_use]
pub fn cert(key: [u8; 20], name: &str, asic: u8, device: u8, address: u32, payload: &[u8]) -> Vec<u8> {
    let mut r = vec![0x5D, 0x01, 0x27, 0x2D];
    r.extend_from_slice(&key);
    let mut n = [0u8; 12];
    let k = name.len().min(12);
    n[..k].copy_from_slice(&name.as_bytes()[..k]);
    r.extend_from_slice(&n);
    r.extend_from_slice(&[asic, device, 0]);
    r.extend_from_slice(&xor16_be(payload).to_be_bytes());
    r.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    r.extend_from_slice(&address.to_be_bytes());
    let c = ones(&r[1..]);
    r.push(c);
    r.extend_from_slice(payload);
    r
}

/// `d` as the images built from mid-2009 on store it: bit 7 of the first byte inverted.
#[must_use]
pub fn marked(mut d: [u8; 20]) -> [u8; 20] {
    d[0] ^= 0x80;
    d
}

/// A certificate payload holding the common header: `start`, `last` (0 for a table) and the digest `sha1`, the
/// rest of the kilobyte `tail` (the partition's bytes where `start` lies inside the payload) or zero.
#[must_use]
pub fn common(start: u32, last: u32, sha1: [u8; 20], tail: &[u8]) -> Vec<u8> {
    let mut p = vec![0u8; CERT_LEN];
    p[0..4].copy_from_slice(&COMMON_MAGIC.to_le_bytes());
    p[4..8].copy_from_slice(&2u32.to_le_bytes());
    p[8..12].copy_from_slice(&0x93E0_3300u32.to_le_bytes());
    p[0x0C..0x10].copy_from_slice(&0x4A48_8940u32.to_le_bytes());
    p[0x1C..0x20].copy_from_slice(&start.to_le_bytes());
    p[0x20..0x24].copy_from_slice(&last.to_le_bytes());
    p[0x24..0x38].copy_from_slice(&sha1);
    let at = CERT_LEN - tail.len().min(CERT_LEN);
    p[at..].copy_from_slice(&tail[..CERT_LEN - at]);
    p
}

/// A security partition's payload: `magic` first, the rest synthetic.
#[must_use]
pub fn security(magic: u32) -> Vec<u8> {
    let mut p = vec![0u8; CERT_LEN];
    p[0..4].copy_from_slice(&magic.to_le_bytes());
    for (i, b) in p.iter_mut().enumerate().skip(4) {
        *b = (i as u8).wrapping_mul(29);
    }
    p
}

/// A hash table: `{u32le start, u32le last, SHA-1}` entries, then an empty one.
#[must_use]
pub fn table(entries: &[(u32, u32, [u8; 20])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (s, l, d) in entries.iter().chain(core::iter::once(&(0, 0, [0u8; 20]))) {
        out.extend_from_slice(&s.to_le_bytes());
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(d);
    }
    out
}

/// A TOC: `(name, offset from the table, size)` entries of 32 bytes, the rest of 0x200 bytes `0xFF`.
#[must_use]
pub fn toc(entries: &[(&str, u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, off, size) in entries {
        out.extend_from_slice(&off.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        let mut n = [0u8; 12];
        let k = name.len().min(12);
        n[..k].copy_from_slice(&name.as_bytes()[..k]);
        out.extend_from_slice(&n);
    }
    out.resize(out.len().max(0x200), 0xFF);
    out
}

#[cfg(test)]
mod tests {
    use super::{b2, block, cert, common, table, toc, token};
    use crate::reference::ones;

    #[test]
    fn records_carry_their_sums_and_the_token_area_its_widths() {
        let b = block(1, 3, 0x400, b"abcd");
        assert_eq!(b.len(), 19 + 4);
        assert_eq!(b[18], ones(&b[1..18]));
        let c = cert([7; 20], "SOS+CORE", 0, 3, 0x1000, &common(0x400, 0x7FF, [1; 20], &[]));
        assert_eq!(c.len(), 50 + 0x400);
        assert_eq!(&c[0x18..0x20], b"SOS+CORE");
        assert_eq!(c[49], ones(&c[1..49]));
        let f = b2(
            &[token(0xEE, &[1; 300]), token(0xFA, &[2; 5]), token(0xE6, &[0; 4])],
            &[],
        );
        // L counts N and the tokens: EE 1+2+300, FA 1+1+4+5, E6 1+1+4
        assert_eq!(u32::from_be_bytes(f[1..5].try_into().unwrap()), 4 + 303 + 11 + 6);
        assert_eq!(table(&[]).len(), 28);
        assert_eq!(toc(&[("NOLO", 0x2C0, 0x100)]).len(), 0x200);
    }
}
