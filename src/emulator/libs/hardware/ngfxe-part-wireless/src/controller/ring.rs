// SPDX-License-Identifier: MPL-2.0

//! A ring of bytes, and packets in it: each behind its length, taken whole or not at all.

use ngfxe_emu_state::Visit;

/// A ring of `N` bytes.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ring<const N: usize> {
    /// The bytes.
    #[state]
    b: [u8; N],
    /// The oldest.
    #[state]
    head: u16,
    /// How many.
    #[state]
    n: u16,
}

impl<const N: usize> Default for Ring<N> {
    fn default() -> Self {
        Ring::new()
    }
}

impl<const N: usize> Ring<N> {
    /// An empty one.
    #[must_use]
    pub const fn new() -> Ring<N> {
        Ring {
            b: [0; N],
            head: 0,
            n: 0,
        }
    }

    /// The bytes that still fit.
    #[must_use]
    pub const fn room(&self) -> usize {
        N - self.n as usize
    }

    /// The bytes in it.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.n as usize
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Everything in it gone.
    pub const fn clear(&mut self) {
        self.head = 0;
        self.n = 0;
    }

    /// The byte `i` places behind the oldest.
    fn at(&self, i: usize) -> Option<u8> {
        (i < usize::from(self.n)).then(|| self.b[(usize::from(self.head) + i) % N])
    }

    /// `bytes` behind the last, whole or not at all.
    pub fn put(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() > self.room() {
            return false;
        }
        for &x in bytes {
            self.b[(usize::from(self.head) + usize::from(self.n)) % N] = x;
            self.n += 1;
        }
        true
    }

    /// The oldest bytes into `out`; how many.
    pub fn take(&mut self, out: &mut [u8]) -> usize {
        let n = out.len().min(usize::from(self.n));
        for o in out.iter_mut().take(n) {
            *o = self.b[usize::from(self.head)];
            self.head = ((usize::from(self.head) + 1) % N) as u16;
        }
        self.n -= n as u16;
        n
    }

    /// The packet `parts` make, whole or not at all.
    pub(super) fn put_packet(&mut self, parts: &[&[u8]]) -> bool {
        let n: usize = parts.iter().map(|p| p.len()).sum();
        if 2 + n > self.room() {
            return false;
        }
        self.put(&(n as u16).to_le_bytes());
        for p in parts {
            self.put(p);
        }
        true
    }

    /// The oldest packet's length; 0 when there is none.
    pub(super) fn packet_len(&self) -> usize {
        match (self.at(0), self.at(1)) {
            (Some(l), Some(h)) => usize::from(u16::from_le_bytes([l, h])),
            _ => 0,
        }
    }

    /// The oldest packet into `out`, its length; the bytes `out` has no room for are gone with it.
    pub(super) fn take_packet(&mut self, out: &mut [u8]) -> usize {
        let len = self.packet_len();
        if len == 0 {
            return 0;
        }
        self.take(&mut [0; 2]);
        let n = len.min(out.len());
        self.take(&mut out[..n]);
        for _ in n..len {
            self.take(&mut [0; 1]);
        }
        n
    }
}
