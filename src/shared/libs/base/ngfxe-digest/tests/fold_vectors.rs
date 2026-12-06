// SPDX-License-Identifier: MPL-2.0

//! The folds against vectors recorded on the reference implementation
//! (`docs/architecture/overview.md#the-reference-implementation`): each fold's outputs over synthetic inputs, all from
//! one LCG, regenerated here (`docs/formats/hash-folds.md#test-vectors` gives it and each fold's seed).

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_of, fnv1a64_u16_le, fnv1a64_u32_le};
use ngfxe_digest::fold::{boot_guard, boot_order_record, lst1, screen_hash};
use ngfxe_digest::sum::be16_sum;

/// The inputs' generator: `x = x * 6364136223846793005 + 1442695040888963407`, a byte is `x >> 56`.
struct Lcg(u64);

impl Lcg {
    fn byte(&mut self) -> u8 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 56) as u8
    }
    fn u32(&mut self) -> u32 {
        (0..4).fold(0, |v, _| (v << 8) | u32::from(self.byte()))
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
}

#[test]
fn fnv1a64_over_bytes() {
    assert_eq!(fnv1a64(FNV1A64_OFFSET, b""), 0xcbf29ce484222325);
    assert_eq!(fnv1a64(FNV1A64_OFFSET, b"a"), 0xaf63dc4c8601ec8c);
    assert_eq!(fnv1a64(FNV1A64_OFFSET, b"foobar"), 0x85944171f73967e8);
    let ramp: Vec<u8> = (0..=255u8).collect();
    assert_eq!(fnv1a64(FNV1A64_OFFSET, &ramp), 0x4242dc5249c33625);
    let buf = Lcg(1).bytes(4096);
    assert_eq!(fnv1a64(FNV1A64_OFFSET, &buf), 0x5d8091b4d2676e80);
    let chained = fnv1a64(fnv1a64(FNV1A64_OFFSET, &buf[..1000]), &buf[1000..]);
    assert_eq!(chained, 0x5d8091b4d2676e80, "a fold continues from any prefix");
    assert_eq!(fnv1a64_of(&buf), 0x5d8091b4d2676e80, "the one-argument form");
    const FOOBAR: u64 = fnv1a64_of(b"foobar");
    assert_eq!(FOOBAR, 0x85944171f73967e8, "a constant's");
}

/// The HLE's layout digest folds its 16-bit words least-significant byte first; the values were recorded from
/// `ngfxe-dsp-hle-mdi`'s earlier copy of the fold.
#[test]
fn fnv1a64_over_little_endian_halfwords() {
    let fold = |words: &[u16]| words.iter().fold(FNV1A64_OFFSET, |h, &w| fnv1a64_u16_le(h, w));
    assert_eq!(fold(&[0x1122]), 0x07cca307b494ea9c);
    assert_eq!(fold(&[0, 0xFFFF]), 0x4a3d077f9b55736b);
    let mut g = Lcg(9);
    let words: Vec<u16> = (0..60).map(|_| u16::from_be_bytes([g.byte(), g.byte()])).collect();
    assert_eq!(fold(&words), 0xc3bf96ce40a11c2d);
}

#[test]
fn fnv1a64_over_little_endian_words() {
    assert_eq!(fnv1a64_u32_le(FNV1A64_OFFSET, 0), 0x4d25767f9dce13f5);
    assert_eq!(fnv1a64_u32_le(FNV1A64_OFFSET, 0x1122_3344), 0x3c1b247411d7b2b5);
    let three = [0xFFFF_FFFF, 0, 0x8000_0000]
        .iter()
        .fold(FNV1A64_OFFSET, |h, &w| fnv1a64_u32_le(h, w));
    assert_eq!(three, 0xb18eb186e4a2a6f1);
    let mut g = Lcg(2);
    let h = (0..64).fold(FNV1A64_OFFSET, |h, _| fnv1a64_u32_le(h, g.u32()));
    assert_eq!(h, 0x92b7da02d01dcdf5);
}

#[test]
fn the_boot_guard_fold() {
    assert_eq!(boot_guard(0, &[0; 16], 0), 0x3ecb33e15783bec5);
    let ramp: [u32; 16] = core::array::from_fn(|i| 0x0101_0101u32.wrapping_mul(i as u32 + 1));
    assert_eq!(boot_guard(0x0109_0000, &ramp, 0x6000_00D3), 0xbc48abf1ae1b82aa);
    let want = [
        0x28830f2b62e1708c_u64,
        0x05932f340bd25756,
        0x4ae30393c5bc6104,
        0xff0d54c69441d1be,
    ];
    let mut g = Lcg(3);
    for (n, w) in want.iter().enumerate() {
        let pc = g.u32();
        let gprs: [u32; 16] = core::array::from_fn(|_| g.u32());
        let cpsr = g.u32();
        assert_eq!(boot_guard(pc, &gprs, cpsr), *w, "case {n}");
    }
}

#[test]
fn the_lst1_fold() {
    assert_eq!(lst1(&[0; 15], 0), 0x69691905);
    let ramp: [u32; 15] = core::array::from_fn(|k| 0x0101_0101u32.wrapping_mul(k as u32 + 1));
    assert_eq!(lst1(&ramp, 0x6000_00D3), 0xd4d38ec6);
    assert_eq!(
        lst1(&ramp, 0x6FFF_FFD3),
        0xd4d38ec6,
        "CPSR bits 8..27 do not reach the fold"
    );
    let want = [0xcb8d294e_u32, 0xb3b14a78, 0x105c27a1, 0x88444fe4];
    let mut g = Lcg(4);
    for (n, w) in want.iter().enumerate() {
        let r: [u32; 15] = core::array::from_fn(|_| g.u32());
        let cpsr = g.u32();
        assert_eq!(lst1(&r, cpsr), *w, "case {n}");
    }
}

#[test]
fn the_boot_order_trace_fold() {
    assert_eq!(FNV1A64_OFFSET, 0xcbf29ce484222325);
    let one = boot_order_record(FNV1A64_OFFSET, 0x0601_0000, 1, 2, true);
    assert_eq!(one, 0xadc11e678a9deb8e);
    let two = boot_order_record(one, 0x0601_002A, 0xBEEF, 4, false);
    assert_eq!(two, 0x85e102a6904c420a);
    let mut g = Lcg(6);
    let mut f = FNV1A64_OFFSET;
    for _ in 0..100 {
        let addr = g.u32();
        let value = g.u32();
        let size = [1u8, 2, 4][usize::from(g.byte() % 3)];
        let write = g.byte() & 1 == 1;
        f = boot_order_record(f, addr, value, size, write);
    }
    assert_eq!(f, 0xef0d52dd740920f5);
}

#[test]
fn the_screen_hash() {
    const COLS: u16 = 16;
    const ROWS: u16 = 12;
    let rgb = Lcg(5).bytes(usize::from(COLS) * usize::from(ROWS) * 3);
    assert_eq!(screen_hash(&rgb, COLS, 0, 0, COLS, ROWS), Some(0x06e728b6d34f690c));
    assert_eq!(screen_hash(&rgb, COLS, 3, 2, 5, 7), Some(0xc0fa036c59000750));
    assert_eq!(screen_hash(&rgb, COLS, 15, 11, 1, 1), Some(0x79adf51c2c822440));
    assert_eq!(screen_hash(&rgb, COLS, 4, 4, 0, 3), Some(0xcbf29ce484222325));
    assert_eq!(screen_hash(&rgb, COLS, 4, 4, 3, 0), Some(0xcbf29ce484222325));
    assert_eq!(
        screen_hash(&rgb, COLS, 0, 65535, 2, 2),
        Some(0xcbf29ce484222325),
        "y + h wraps a u16: no row"
    );
}

#[test]
fn the_be16_sum() {
    assert_eq!(be16_sum(&[0x12, 0x34]), 0x1234);
    assert_eq!(be16_sum(&[0xFF, 0xFF, 0x00, 0x02]), 0x0001);
    let data = Lcg(7).bytes(4096);
    assert_eq!(be16_sum(&data), 0x1092);
    assert_eq!(be16_sum(&data[..4095]), 0xaf89, "2,047 whole halfwords");
}

#[test]
fn sha256_and_md5_known_answers() {
    // FIPS 180-2 and RFC 1321 test vectors
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::sha256(b"abc")).to_string(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::sha256(b"")).to_string(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::md5(b"")).to_string(),
        "d41d8cd98f00b204e9800998ecf8427e"
    );
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::md5(b"message digest")).to_string(),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );
    let mut s = ngfxe_digest::Sha256::new();
    s.update(b"a");
    s.update(b"bc");
    assert_eq!(s.finalize(), ngfxe_digest::sha256(b"abc"));
    let mut m = ngfxe_digest::Md5::new();
    m.update(b"message ");
    m.update(b"digest");
    assert_eq!(m.finalize(), ngfxe_digest::md5(b"message digest"));
    let d = ngfxe_digest::sha256(b"abc");
    let text = ngfxe_digest::Hex(&d).to_string();
    assert_eq!(ngfxe_digest::unhex::<32>(&text), Some(d));
    assert_eq!(ngfxe_digest::unhex::<32>(&text.to_uppercase()), Some(d));
    assert_eq!(ngfxe_digest::unhex::<32>(&text[1..]), None);
    assert_eq!(ngfxe_digest::unhex::<2>("0g0g"), None);
}

/// SHA-256 past one block: FIPS 180-4's two-block messages (448 and 896 bits), its million `a`s, and the padding's
/// edges -- 55 bytes, the longest message that pads into one block, and 64, a whole block that pads into a second.
#[test]
fn sha256_multi_block_and_padding_vectors() {
    let hex = ngfxe_digest::sha256_hex;
    assert_eq!(
        hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        hex(
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
        ),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
    assert_eq!(
        hex(&vec![b'a'; 1_000_000]),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
    assert_eq!(
        hex(&[b'a'; 55]),
        "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"
    );
    assert_eq!(
        hex(&[b'a'; 64]),
        "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
    );
}

/// The SHA-256 in hex and SHA-1: the FIPS 180-2 vectors, and a generated buffer's digest recorded from the skin
/// crate's earlier `sha256_hex`.
#[test]
fn sha256_hex_and_sha1_known_answers() {
    let abc = ngfxe_digest::sha256_hex(b"abc");
    assert_eq!(abc, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(
        abc.to_string(),
        ngfxe_digest::Hex(&ngfxe_digest::sha256(b"abc")).to_string()
    );
    assert_eq!(
        ngfxe_digest::sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let buf = Lcg(10).bytes(4096);
    assert_eq!(
        ngfxe_digest::sha256_hex(&buf),
        "6451ea25ea7ac0102ee31575786e96b8d3c5afdf839338a5d74995a360fc990b"
    );
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::sha1(b"abc")).to_string(),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        ngfxe_digest::Hex(&ngfxe_digest::sha1(b"")).to_string(),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    let mut s = ngfxe_digest::Sha1::new();
    s.update(b"a");
    s.update(b"bc");
    assert_eq!(s.finalize(), ngfxe_digest::sha1(b"abc"));
}

/// CRC-32: the CRC catalogue's check value, PNG's `IEND`, and a generated buffer's CRC recorded from the content
/// crate's earlier table and the host's bitwise PNG CRC.
#[test]
fn crc32_known_answers() {
    assert_eq!(ngfxe_digest::crc32(b"123456789"), 0xcbf43926);
    assert_eq!(ngfxe_digest::crc32(b"IEND"), 0xae426082);
    let buf = Lcg(10).bytes(4096);
    assert_eq!(ngfxe_digest::crc32(&buf), 0xc73bc36d);
    let mut c = ngfxe_digest::Crc32::new();
    c.update(&buf[..1000]);
    c.update(&buf[1000..]);
    assert_eq!(c.finalize(), 0xc73bc36d, "fed in two parts");
}

/// The table's CRC-32 is `crc32fast`'s, which the formats stream large members through: every length to 300 and some
/// long buffers.
#[test]
fn crc32_is_crc32fast_s() {
    let mut g = Lcg(11);
    for len in (0..300).chain([1000, 4096, 65_537]) {
        let data = g.bytes(len);
        assert_eq!(ngfxe_digest::crc32(&data), crc32fast::hash(&data), "{len} bytes");
    }
}
