// SPDX-License-Identifier: MPL-2.0

//! What the operator's picture server tells the host, as plain data: a picture the phone uploads, as it comes. The
//! server holds none (`ngfxe-ipnet`'s `pictures`); the assembly that owns the network passes them to the host
//! (`ngfxe-assembly`'s `World`), and the session carries them in its protocol.

use alloc::string::String;
use alloc::vec::Vec;

/// A picture the phone uploads. One comes at a time: the next word is about the same picture until it is here or broken
/// off.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Upload {
    /// It is coming.
    Coming {
        /// Its file's name, as the phone gives it.
        name: String,
        /// The octets of its request that are here.
        done: u32,
        /// Of.
        total: u32,
    },
    /// It is here, whole.
    Here {
        /// Its file's name, as the phone gives it.
        name: String,
        /// Its octets.
        data: Vec<u8>,
    },
    /// Not all of it came: the phone stopped, or its connection ended.
    Broken,
}
