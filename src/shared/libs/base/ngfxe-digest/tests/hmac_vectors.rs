// SPDX-License-Identifier: MPL-2.0

//! HMAC-SHA-256 (`ngfxe_digest::hmac_sha256`) against RFC 4231 §4's test vectors: cases 1–4, 6 and 7, and case 5's
//! truncated output; HMAC-SHA1 (`ngfxe_digest::hmac_sha1`) against RFC 2202 §3's seven.

use ngfxe_digest::{Hex, hmac_sha1, hmac_sha256, unhex_vec};

#[test]
fn hmac_sha1_meets_rfc_2202() {
    let aa = |n| vec![0xAAu8; n];
    let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
        (
            vec![0x0B; 20],
            b"Hi There".to_vec(),
            "b617318655057264e28bc0b6fb378c8ef146be00",
        ),
        (
            b"Jefe".to_vec(),
            b"what do ya want for nothing?".to_vec(),
            "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79",
        ),
        (aa(20), vec![0xDD; 50], "125d7342b9ac11cd91a39af48aa17b4f63f175d3"),
        (
            unhex_vec(b"0102030405060708090a0b0c0d0e0f10111213141516171819").unwrap(),
            vec![0xCD; 50],
            "4c9007f4026250c6bc8414f9bf50c86c2d7235da",
        ),
        (
            aa(80),
            b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
            "aa4ae5e15272d00e95705637ce8a3b55ed402112",
        ),
        (
            aa(80),
            b"Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data".to_vec(),
            "e8e99d0f45237d786d6bbaa7965c7808bbff1a91",
        ),
    ];
    for (k, (key, msg, want)) in cases.iter().enumerate() {
        assert_eq!(Hex(&hmac_sha1(key, msg)).to_string(), *want, "case {k}");
    }
    assert_eq!(
        Hex(&hmac_sha1(&[0x0C; 20], b"Test With Truncation")).to_string(),
        "4c1a03424b55e07fe7f27be1d58bb9324a9a5a04",
        "case 5"
    );
}

#[test]
fn hmac_sha256_meets_rfc_4231() {
    let aa = |n| vec![0xAAu8; n];
    let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
        (vec![0x0B; 20], b"Hi There".to_vec(), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
        (
            b"Jefe".to_vec(),
            b"what do ya want for nothing?".to_vec(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        ),
        (aa(20), vec![0xDD; 50], "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"),
        (
            unhex_vec(b"0102030405060708090a0b0c0d0e0f10111213141516171819").unwrap(),
            vec![0xCD; 50],
            "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
        ),
        (
            aa(131),
            b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
        ),
        (
            aa(131),
            b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
            "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
        ),
    ];
    for (k, (key, msg, want)) in cases.iter().enumerate() {
        assert_eq!(Hex(&hmac_sha256(key, msg)).to_string(), *want, "case {k}");
    }
    let t = hmac_sha256(&[0x0C; 20], b"Test With Truncation");
    assert_eq!(
        Hex(&t[..16]).to_string(),
        "a3b6167473100ee06e0c796c2955552b",
        "case 5, truncated to 128 bits"
    );
}
