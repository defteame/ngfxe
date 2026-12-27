// SPDX-License-Identifier: MPL-2.0

//! SHA-256 (`ngfxe_digest::sha256`) against FIPS 180-4's examples, the million-byte one among them, and a long message
//! fed in one call against the same message fed in small ones.

use ngfxe_digest::{Hex, Sha256, sha256, sha256_hex};

#[test]
fn sha256_meets_the_standards_examples() {
    let cases: [(Vec<u8>, &str); 4] = [
        (
            Vec::new(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc".to_vec(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".to_vec(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            vec![b'a'; 1_000_000],
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ];
    for (k, (msg, want)) in cases.iter().enumerate() {
        assert_eq!(Hex(&sha256(msg)).to_string(), *want, "case {k}");
        assert_eq!(&*sha256_hex(msg), *want, "case {k}");
    }
}

#[test]
fn a_message_in_one_call_hashes_as_in_many() {
    let long: Vec<u8> = (0..100_003u32)
        .map(|i| (i.wrapping_mul(0x9E37_79B9) >> 24) as u8)
        .collect();
    // about a block's and about 16 KiB's edges, and past several of them
    for len in [1, 63, 64, 65, 16_383, 16_384, 16_385, 32_768, 49_153, long.len()] {
        let msg = &long[..len];
        let mut h = Sha256::new();
        for part in msg.chunks(37) {
            h.update(part);
        }
        assert_eq!(h.finalize(), sha256(msg), "{len} bytes");
        // a call that starts within a block
        let mut h = Sha256::new();
        h.update(&msg[..1]);
        h.update(&msg[1..]);
        assert_eq!(h.finalize(), sha256(msg), "{len} bytes after one");
    }
}
