// SPDX-License-Identifier: MPL-2.0

//! The CDMA NFP package key, by reference only: the key is a user-held secret supplied at run time
//! (`NGFXE_NFP_KEY_FILE`), never in the repository. The kb keeps its fingerprint, which a supplied key must match
//! before the check-byte self-test runs.

/// The SHA-256 of the NFP ZipCrypto passphrase \[C\] `prior:work` (one fixed key opens all 219 archive packages).
pub const KEY_SHA256: [u8; 32] = [
    0x53, 0xe1, 0x55, 0x76, 0x40, 0x51, 0xee, 0xd0, 0x49, 0x2f, 0x3d, 0x90, 0xdc, 0xac, 0x6a, 0xf9, 0x70, 0xa5, 0x3d,
    0xb3, 0x6c, 0x15, 0x8f, 0x98, 0x93, 0x67, 0x11, 0x95, 0xfa, 0xc8, 0x22, 0xd9,
];

/// The key's length in bytes \[C\] `prior:work`.
pub const KEY_LEN: usize = 12;
