// SPDX-License-Identifier: MPL-2.0

//! A build's data file (a language pack, a content pack) deciphered under the key of the build's own MCU image.
//!
//! A data file has no anchor and no checksum of its own to recover a key from. Where its build's MCU header marks its
//! base as enciphered ([`crate::region`]'s rule), the whole file is, each halfword at its own flash address, under that
//! image's key \[C: the 48 language packs of NHM-7's 4.04, 6.04 and 6.20\]. Nothing here proves the result: the caller
//! knows what the file is and reads it (a pack starts with its window's magic).

use alloc::vec::Vec;

use ngfxe_bytes::Source;
use ngfxe_fw_core::{CipherId, Error};

use crate::dct4crypt::{Key, SPEC};
use crate::lqc::Engine;
use crate::region::materialise;

/// Deciphers the data file `src`, whose first byte lies at flash address `base`, with what its build's MCU image was
/// deciphered with: its `cipher` and its `key`. Holes read as their fill.
///
/// # Errors
/// [`Error::InvalidArg`] for a cipher other than DCT4Crypt (no other's data files are enciphered) and for an odd
/// `base`; what reading `src` fails with.
pub fn decrypt_data(src: &Source, base: u32, cipher: CipherId, key: Key) -> Result<Vec<u8>, Error> {
    if cipher != CipherId::DCT4CRYPT {
        return Err(Error::InvalidArg {
            what: "a data file of a build whose data files are not enciphered",
        });
    }
    if !base.is_multiple_of(2) {
        return Err(Error::InvalidArg {
            what: "a data file starts at an even flash address",
        });
    }
    let mut m = materialise(src)?;
    let mut plain = core::mem::take(&mut m.bytes);
    Engine::new(&SPEC).decrypt(&mut plain, base, key.expose());
    m.refill(&mut plain);
    Ok(plain)
}
