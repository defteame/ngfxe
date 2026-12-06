// SPDX-License-Identifier: MPL-2.0

//! **The push-to-talk link's wire facts**, read by the machine's service (`ngfxe-ipnet`'s `poc::link`, which builds
//! and reads the frames) and by the host (`ngfxe-hostlink`'s `poc`, which carries them between two sessions). A frame
//! is a type octet and its fields. The host's own message ([`TIME`]) uses the same type octet but never reaches a
//! machine, so [`TYPES`] lists every type and none repeats.

/// The link's version, the hello's first field.
pub const VERSION: u8 = 1;
/// A hello's type.
pub const HELLO: u8 = b'H';
/// A join's type.
pub const JOIN: u8 = b'J';
/// A leave's type.
pub const LEAVE: u8 = b'L';
/// A burst start's type.
pub const START: u8 = b'S';
/// A voice packet's type.
pub const VOICE: u8 = b'V';
/// A burst end's type.
pub const END: u8 = b'E';
/// The host's own message: a side's guest time (`ngfxe-hostlink`'s lockstep), never passed to a machine.
pub const TIME: u8 = b'T';
/// Every frame type, the host's included.
pub const TYPES: [u8; 7] = [HELLO, JOIN, LEAVE, START, VOICE, END, TIME];

/// A voice packet's octets at most.
pub const PACKET_MAX: usize = 512;
/// The longest frame: a voice packet's type, sequence and payload.
pub const FRAME_MAX: usize = 2 + PACKET_MAX;

/// A host's hello: [`HELLO`], [`VERSION`] and an empty user (users come with their groups).
pub const HOST_HELLO: [u8; 3] = [HELLO, VERSION, 0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_once() {
        for (i, a) in TYPES.iter().enumerate() {
            assert!(!TYPES.iter().skip(i + 1).any(|b| b == a), "{}", char::from(*a));
        }
    }
}
