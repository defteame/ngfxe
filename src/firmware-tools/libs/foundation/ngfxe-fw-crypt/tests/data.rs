// SPDX-License-Identifier: MPL-2.0

//! A data file under its build's key, against the testkit's slow reference.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};
use ngfxe_fw_core::{CipherId, Error};
use ngfxe_fw_crypt::Key;
use ngfxe_fw_crypt::data::decrypt_data;
use ngfxe_testkit::synth::crypt;

/// A pack's base, below the range the phone reads in the clear.
const BASE: u32 = 0x0158_0000;
/// A key of the test's.
const KEY: u16 = 0x1D2C;

/// The whole file is ciphertext, from its first halfword on, each at its own flash address; what its container never
/// writes stays the fill.
#[test]
fn a_data_file_is_deciphered_whole_at_its_own_addresses() {
    let plain: Vec<u8> = (0..0x3000u32)
        .map(|i| (i.wrapping_mul(0x9E37_79B9) >> 24) as u8)
        .collect();
    let mut cipher = plain.clone();
    crypt::encrypt(&mut cipher, BASE, KEY, 0, &[]);
    let file: Source = Arc::new(Memory::new(cipher));
    let run = |range: core::ops::Range<u64>, seg: u32| SparseExtent {
        src_off: range.start,
        range,
        src: file.clone(),
        seg,
    };
    let src: Source = Arc::new(Sparse::new(vec![run(0..0x1000, 0), run(0x1800..0x3000, 1)], 0xFF, 0x3000).unwrap());
    let read = |base: u32, key: u16| decrypt_data(&src, base, CipherId::DCT4CRYPT, Key::new(key)).unwrap();

    let out = read(BASE, KEY);
    assert_eq!(out.len(), plain.len());
    assert_eq!(out[..0x1000], plain[..0x1000]);
    assert!(out[0x1000..0x1800].iter().all(|b| *b == 0xFF));
    assert_eq!(out[0x1800..], plain[0x1800..]);

    // another address or another key gives other bytes
    assert_ne!(read(BASE + 0x1_0000, KEY)[..0x1000], plain[..0x1000]);
    assert_ne!(read(BASE, KEY ^ 1)[..0x1000], plain[..0x1000]);
}

#[test]
fn what_is_no_data_file_of_the_cipher_is_refused() {
    let src: Source = Arc::new(Memory::new(vec![0u8; 0x40]));
    let key = Key::new(KEY);
    for (base, cipher) in [(BASE, CipherId::TIKU_MCU), (BASE + 1, CipherId::DCT4CRYPT)] {
        assert!(matches!(
            decrypt_data(&src, base, cipher, key),
            Err(Error::InvalidArg { .. })
        ));
    }
}
