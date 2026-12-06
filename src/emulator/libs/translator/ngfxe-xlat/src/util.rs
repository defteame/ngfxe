// SPDX-License-Identifier: MPL-2.0

//! Small things the modules share: [`Fx`], a multiplicative hasher for the tables' integer keys (SipHash costs more
//! than a block's entry). It is the engine's own rather than a crate's: thirty lines, no dependency, and no seed is
//! needed since no map's order reaches any output (the reports sort what they print). A block's content hash is its
//! guest's (FNV-1a, `ngfxe_digest`'s), which the engine carries and never computes.

use core::hash::{BuildHasherDefault, Hasher};

/// A multiplicative hasher for integer keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fx(u64);

const K: u64 = 0x517C_C1B7_2722_0A95;

impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }
    fn write_u16(&mut self, i: u16) {
        self.write_u64(u64::from(i));
    }
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(K);
    }
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64);
    }
}

/// [`Fx`] as a map's hasher.
pub type FxBuild = BuildHasherDefault<Fx>;

/// A hash map over [`Fx`].
pub type FxMap<K, V> = hashbrown::HashMap<K, V, FxBuild>;
