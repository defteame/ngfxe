// SPDX-License-Identifier: MPL-2.0

//! A snapshot file for the frontends, without a machine: the D4SN format, its schema and the compare
//! (`ngfxe-emu-state`'s [`d4sn`], [`schema`] and [`diff`], re-exported), and the die a snapshot restores onto.
//! Frontends reach them here, not through the framework's state crate.

pub use ngfxe_emu_state::{d4sn, diff, schema};

/// The length of a snapshot's header, which names its die.
pub const HEAD: usize = d4sn::HEADER_BYTES;

/// The die a snapshot restores onto, as the hash its head names (`d4sn`'s `die`: FNV-1a 64 over the laid die, the
/// medium the image is laid in, in every version), if `head` is a snapshot head this build reads.
#[must_use]
pub fn die_of(head: &[u8]) -> Option<u64> {
    d4sn::read_header(head, "the snapshot").ok().map(|h| h.id.die)
}
