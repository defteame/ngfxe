// SPDX-License-Identifier: MPL-2.0

//! The header every Phoenix container shares:
//!
//! ```text
//! +0x00 u8    type          A0 A1 A2 A3 A6 B0 B1 B2 B3
//! +0x01 u32be L             the token-area length, counted from +0x05: the payload starts at 5 + L
//! +0x05 u32be N             the exact number of tokens that follow (not a sub-type)
//! +0x09       N tokens      { u8 id; LEN; data[LEN] }
//! 5 + L       payload       A2/B2: records to EOF; loaders: one opaque dataBin to EOF; A3: nothing
//! ```
//!
//! LEN's width is a table keyed by (container type, id), the kb's `ngfxe_fw_kb::tokens::WIDE_TOKENS`: `u16be` for `F3`
//! in any type, `E1` in `A2`, `E4`/`E5`/`EA` in `B0`/`B1`/`B3`; `u8` otherwise (`E5` in `A6` included). With it every
//! measured container walks exactly N tokens and lands exactly on `5 + L` (8,682/8,682 `A2`, every loader type). The
//! BB5 corpus adds two `B2` rules of the same table: `EE` is `u16be`, and `FA` is a zero byte then a `u32be` length
//! (the embedded flash algorithm). TriX's "length 0 → read another byte" is this rule's special case for `E1` and must
//! never fire for other ids. The cheap sniff is `type ∈ {…}`, `L ≥ 4`, `5 + L ≤ size`, `N ≤ 0xFFFF`. `N = 0` is valid
//! (323 zero-token Symbian files in one sample, 1,469 archive-wide); the prior parser's sniff demands `N > 0` and skips
//! them silently.

use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_fw_core::FormatId;
use ngfxe_fw_kb::tokens::{self, LenField, Payload};

/// The container types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// `0xA0`: a secondary bootstrap (`.fia`).
    A0,
    /// `0xA1`: a flash algorithm or CBUS loader (`.fia`).
    A1,
    /// `0xA2`: a Nokia flash file (`.fls` and many names): records.
    A2,
    /// `0xA3`: a flash-ID alias list (`dev_list.fia`): tokens only.
    A3,
    /// `0xA6`: an OMAP1510 / TIKU-EDGE ADL algorithm file (`.adl`).
    A6,
    /// `0xB0`: a BB5-generation secondary bootstrap (`.fg`).
    B0,
    /// `0xB1`: a BB5-generation flash algorithm (`.fg`).
    B1,
    /// `0xB2`: a BB5 flash file (`.fpsx`): records.
    B2,
    /// `0xB3`: a signed ADL (`.adl`).
    B3,
}

impl Kind {
    /// Every kind, in type-byte order.
    pub const ALL: [Kind; 9] = [
        Kind::A0,
        Kind::A1,
        Kind::A2,
        Kind::A3,
        Kind::A6,
        Kind::B0,
        Kind::B1,
        Kind::B2,
        Kind::B3,
    ];

    /// The kind of a type byte.
    #[must_use]
    pub fn from_byte(b: u8) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.byte() == b)
    }

    /// The type byte.
    #[must_use]
    pub const fn byte(self) -> u8 {
        match self {
            Kind::A0 => 0xA0,
            Kind::A1 => 0xA1,
            Kind::A2 => 0xA2,
            Kind::A3 => 0xA3,
            Kind::A6 => 0xA6,
            Kind::B0 => 0xB0,
            Kind::B1 => 0xB1,
            Kind::B2 => 0xB2,
            Kind::B3 => 0xB3,
        }
    }

    /// The format id (`phoenix.a2`, …).
    #[must_use]
    pub const fn format_id(self) -> FormatId {
        match self {
            Kind::A0 => FormatId::new("phoenix.a0"),
            Kind::A1 => FormatId::new("phoenix.a1"),
            Kind::A2 => FormatId::new("phoenix.a2"),
            Kind::A3 => FormatId::new("phoenix.a3"),
            Kind::A6 => FormatId::new("phoenix.a6"),
            Kind::B0 => FormatId::new("phoenix.b0"),
            Kind::B1 => FormatId::new("phoenix.b1"),
            Kind::B2 => FormatId::new("phoenix.b2"),
            Kind::B3 => FormatId::new("phoenix.b3"),
        }
    }

    /// What follows the token area (the kb's container table).
    #[must_use]
    pub fn payload(self) -> Payload {
        tokens::container(self.byte()).map_or(Payload::DataBin, |c| c.payload)
    }
}

/// The header's fields: the type, `L` and `N` ([`sniff`] reads them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The type.
    pub kind: Kind,
    /// The token-area length `L`.
    pub l: u32,
    /// The token count `N`.
    pub n: u32,
}

impl Header {
    /// Where the payload starts: `5 + L`.
    #[must_use]
    pub fn payload_at(&self) -> u64 {
        u64::from(self.l).saturating_add(5)
    }
}

/// The largest token count the sniff accepts.
pub const MAX_TOKENS: u32 = 0xFFFF;

/// The header of a file of `len` bytes from its first bytes, when it is one: a known type, `L ≥ 4`, `5 + L ≤ len`,
/// `N ≤ 0xFFFF` (`N = 0` accepted).
#[must_use]
pub fn sniff(head: &[u8], len: u64) -> Option<Header> {
    let s = header_fields(head)?;
    (s.payload_at() <= len).then_some(s)
}

/// The header fields without the size rule (a truncated file still has them).
#[must_use]
pub fn header_fields(head: &[u8]) -> Option<Header> {
    let kind = Kind::from_byte(*head.first()?)?;
    let (l, n) = (be_u32(head, 1)?, be_u32(head, 5)?);
    (l >= 4 && n <= MAX_TOKENS).then_some(Header { kind, l, n })
}

/// The 8-byte `algerase.fia`: `A1`, `ERASE\0`, `00`, the prommer's erase algorithm marker, which carries no Phoenix
/// header.
pub const ALGERASE: [u8; 8] = [0xA1, b'E', b'R', b'A', b'S', b'E', 0, 0];

/// How a token's LEN field is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Width {
    /// `u8`.
    U8,
    /// `u16be`.
    U16,
    /// A zero byte, then `u32be` (`B2`'s `FA`).
    ZeroU32,
}

impl Width {
    /// The LEN field's size in bytes.
    #[must_use]
    pub const fn field_len(self) -> u64 {
        match self {
            Width::U8 => 1,
            Width::U16 => 2,
            Width::ZeroU32 => 5,
        }
    }
}

/// The LEN width of token `id` in a container of type `kind`: the kb's table (`ngfxe_fw_kb::tokens::WIDE_TOKENS`,
/// `B2`'s two rows among it), `u8` where it states none.
#[must_use]
pub fn width(kind: Kind, id: u8) -> Width {
    match tokens::len_field(kind.byte(), id) {
        Some(LenField::U16) => Width::U16,
        Some(LenField::ZeroU32) => Width::ZeroU32,
        None => Width::U8,
    }
}

/// One token, lossless: its id, its LEN width and where its bytes are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Token {
    /// The id.
    pub id: u8,
    /// How its LEN is encoded.
    pub width: Width,
    /// The file offset of the id byte.
    pub at: u64,
    /// The value's file range.
    pub value: Range<u64>,
}

impl Token {
    /// The value's bytes in `data` (the whole file).
    #[must_use]
    pub fn bytes<'a>(&self, data: &'a [u8]) -> &'a [u8] {
        let (Ok(a), Ok(b)) = (usize::try_from(self.value.start), usize::try_from(self.value.end)) else {
            return &[];
        };
        data.get(a..b).unwrap_or_default()
    }
}

/// How the token walk went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenArea {
    /// The tokens walked, in file order (duplicates kept: WD2 `.C1` files carry `C3` twice).
    pub tokens: Vec<Token>,
    /// Where the walk ended.
    pub end: u64,
    /// Whether exactly `N` tokens were walked.
    pub count_ok: bool,
    /// Whether the walk ended exactly on `5 + L`.
    pub lands: bool,
    /// A token whose value ran past `5 + L` (or the file), where it starts.
    pub overrun: Option<u64>,
}

/// Walks the `N` tokens of the header `s` over `data` (the whole file, or at least the token area).
#[must_use]
pub fn walk_tokens(data: &[u8], s: &Header) -> TokenArea {
    let area_end = s.payload_at().min(data.len() as u64);
    let mut tokens = Vec::new();
    let mut at = 9u64;
    let mut overrun = None;
    for _ in 0..s.n {
        if at >= area_end {
            break;
        }
        let Ok(i) = usize::try_from(at) else { break };
        let Some(&id) = data.get(i) else { break };
        let w = width(s.kind, id);
        let len = match w {
            Width::U8 => data.get(i.saturating_add(1)).map(|&l| u64::from(l)),
            Width::U16 => be_u16(data, i.saturating_add(1)).map(u64::from),
            // the zero byte is part of the field: a non-zero one is not this layout
            Width::ZeroU32 => match data.get(i.saturating_add(1)) {
                Some(0) => be_u32(data, i.saturating_add(2)).map(u64::from),
                _ => None,
            },
        };
        let Some(len) = len else {
            overrun = Some(at);
            break;
        };
        let hdr = w.field_len().saturating_add(1);
        let start = at.saturating_add(hdr);
        let end = start.saturating_add(len);
        if end > area_end {
            overrun = Some(at);
            break;
        }
        tokens.push(Token {
            id,
            width: w,
            at,
            value: start..end,
        });
        at = end;
    }
    TokenArea {
        count_ok: tokens.len() as u64 == u64::from(s.n),
        lands: at == s.payload_at(),
        end: at,
        tokens,
        overrun,
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, sniff, walk_tokens};

    fn container(kind: u8, tokens: &[(u8, &[u8], bool)]) -> alloc::vec::Vec<u8> {
        let mut area = alloc::vec::Vec::new();
        for (id, v, wide) in tokens {
            area.push(*id);
            if *wide {
                area.extend_from_slice(&(v.len() as u16).to_be_bytes());
            } else {
                area.push(v.len() as u8);
            }
            area.extend_from_slice(v);
        }
        let mut out = alloc::vec![kind];
        out.extend_from_slice(&(area.len() as u32).wrapping_add(4).to_be_bytes());
        out.extend_from_slice(&(tokens.len() as u32).to_be_bytes());
        out.extend(area);
        out
    }

    #[test]
    fn widths_follow_the_kb_table() {
        // E1 is u16 in A2 and u8 in B0; E5 is u16 in B0 and u8 in A6
        let a2 = container(0xA2, &[(0xC2, b"DCT4\0", false), (0xE1, &[7; 0x23], true)]);
        let s = sniff(&a2, a2.len() as u64).unwrap();
        let t = walk_tokens(&a2, &s);
        assert!(t.count_ok && t.lands && t.overrun.is_none(), "{t:?}");
        assert!(t.tokens[1].width == super::Width::U16 && t.tokens[1].bytes(&a2).len() == 0x23);
        let b0 = container(0xB0, &[(0xE1, &[1; 5], false), (0xE5, &[2; 300], true)]);
        let s = sniff(&b0, b0.len() as u64).unwrap();
        assert!(walk_tokens(&b0, &s).lands);
        let a6 = container(0xA6, &[(0xE5, &[3; 20], false)]);
        assert!(walk_tokens(&a6, &sniff(&a6, a6.len() as u64).unwrap()).lands);
    }

    #[test]
    fn b2_carries_a_u16_ee_and_a_zero_plus_u32_fa() {
        // B2: C2 "BB5", EE (u16) of 300 bytes, FA (00 + u32) of 70,000 bytes, F7 (u8)
        let mut area = alloc::vec![0xC2, 4, b'B', b'B', b'5', 0, 0xEE, 0x01, 0x2C];
        area.extend(core::iter::repeat_n(7u8, 300));
        area.extend_from_slice(&[0xFA, 0, 0, 0x01, 0x11, 0x70]);
        area.extend(core::iter::repeat_n(9u8, 70_000));
        area.extend_from_slice(&[0xF7, 6, 0, 0, 0, 1, 0, 0xFF]);
        let mut f = alloc::vec![0xB2];
        f.extend_from_slice(&(area.len() as u32 + 4).to_be_bytes());
        f.extend_from_slice(&4u32.to_be_bytes());
        f.extend(area);
        let s = sniff(&f, f.len() as u64).unwrap();
        let t = walk_tokens(&f, &s);
        assert!(t.count_ok && t.lands && t.overrun.is_none(), "{t:?}");
        let ids: alloc::vec::Vec<(u8, u64)> = t.tokens.iter().map(|k| (k.id, k.value.end - k.value.start)).collect();
        assert_eq!(ids, [(0xC2, 4), (0xEE, 300), (0xFA, 70_000), (0xF7, 6)]);
        assert_eq!(t.tokens[2].width, super::Width::ZeroU32);
        // the same bytes in an A2 read EE as u8 and do not land
        f[0] = 0xA2;
        let t = walk_tokens(&f, &sniff(&f, f.len() as u64).unwrap());
        assert!(!(t.count_ok && t.lands));
        // FA whose first LEN byte is not zero is not this layout: an overrun, never a guess
        f[0] = 0xB2;
        let fa = 9 + 6 + 3 + 300;
        f[fa + 1] = 1;
        let t = walk_tokens(&f, &sniff(&f, f.len() as u64).unwrap());
        assert_eq!(t.overrun, Some(fa as u64));
    }

    #[test]
    fn the_sniff_accepts_zero_tokens_and_refuses_the_rest() {
        let z = container(0xA2, &[]);
        let s = sniff(&z, z.len() as u64).unwrap();
        assert_eq!((s.kind, s.n, s.l), (Kind::A2, 0, 4));
        assert!(walk_tokens(&z, &s).lands);
        assert!(sniff(&[0xA2, 0, 0, 0, 3, 0, 0, 0, 0], 9).is_none(), "L < 4");
        assert!(sniff(&[0xA4, 0, 0, 0, 4, 0, 0, 0, 0], 9).is_none(), "not a type");
        assert!(
            sniff(&[0xA2, 0, 0, 0, 8, 0, 0, 0, 0], 9).is_none(),
            "5 + L past the end"
        );
        assert!(sniff(&[0xA2, 0, 0, 0, 4, 0, 1, 0, 0], 9).is_none(), "N > 0xFFFF");
    }

    #[test]
    fn short_counts_and_overruns_are_reported_not_trusted() {
        let mut c = container(0xA1, &[(0xC3, b"X\0", false), (0xDB, &[1, 2, 3], false)]);
        c[8] = 3; // N says three
        let t = walk_tokens(&c, &sniff(&c, c.len() as u64).unwrap());
        assert!(!t.count_ok && t.lands);
        let mut c = container(0xA1, &[(0xC3, b"X\0", false)]);
        c[10] = 0x40; // a value longer than the area
        let t = walk_tokens(&c, &sniff(&c, c.len() as u64).unwrap());
        assert_eq!(t.overrun, Some(9));
        assert!(t.tokens.is_empty() && !t.count_ok && !t.lands);
    }
}
