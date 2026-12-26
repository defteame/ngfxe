// SPDX-License-Identifier: MPL-2.0

//! One endpoint of one direction with its FIFO, and the endpoints whose interrupts wait.

use ngfxe_emu_state::Visit;
use ngfxe_usb::bus::PACKET_MAX;

use super::{config, status};

/// The endpoints of a direction, the control one first.
pub(super) const ENDPOINTS: usize = 16;

/// One endpoint of one direction.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Endpoint {
    /// Its configuration register.
    #[state]
    pub(super) config: u16,
    /// The FIFO is the bus's: it takes the next packet, or holds one to go.
    #[state]
    pub(super) enabled: bool,
    /// It is halted.
    #[state]
    pub(super) halted: bool,
    /// The next packet is DATA1.
    #[state]
    pub(super) data1: bool,
    /// How its last transaction went: `STAT_FLG`'s three bits of it.
    #[state]
    pub(super) went: u16,
    /// The bytes the FIFO was filled with.
    #[state]
    pub(super) len: u8,
    /// Those read out of it.
    #[state]
    pub(super) at: u8,
    /// The FIFO.
    #[state]
    pub(super) fifo: [u8; PACKET_MAX],
}

impl Endpoint {
    pub(super) const NEW: Endpoint = Endpoint {
        config: 0,
        enabled: false,
        halted: false,
        data1: false,
        went: 0,
        len: 0,
        at: 0,
        fifo: [0; PACKET_MAX],
    };

    /// Its packet size.
    pub(super) const fn size(&self) -> usize {
        8 << ((self.config >> config::SIZE_SHIFT) & 3)
    }

    /// The bytes in the FIFO.
    pub(super) const fn held(&self) -> usize {
        (self.len - self.at) as usize
    }

    /// `CLR_EP`: the FIFO empty and the software's, the last transaction forgotten.
    pub(super) const fn clear(&mut self) {
        self.empty();
        self.enabled = false;
        self.went = 0;
    }

    /// `RESET_EP`: the same, and neither halted nor past DATA0.
    pub(super) const fn reset(&mut self) {
        self.clear();
        self.halted = false;
        self.data1 = false;
    }

    /// The FIFO empty.
    pub(super) const fn empty(&mut self) {
        self.len = 0;
        self.at = 0;
    }

    /// The next byte out of the FIFO; 0 where it is empty.
    pub(super) fn pull(&mut self) -> u8 {
        if self.at == self.len {
            return 0;
        }
        let v = self.fifo[usize::from(self.at)];
        self.at += 1;
        v
    }

    /// A byte into the FIFO; one too many is lost.
    pub(super) fn push(&mut self, v: u8) {
        if usize::from(self.len) < self.size() {
            self.fifo[usize::from(self.len)] = v;
            self.len += 1;
        }
    }

    /// A packet of the host's into the FIFO, which is the software's then.
    pub(super) fn fill(&mut self, bytes: &[u8]) {
        self.fifo[..bytes.len()].copy_from_slice(bytes);
        self.len = bytes.len() as u8;
        self.at = 0;
        self.passed();
    }

    /// The FIFO's packet to the host, and its length.
    pub(super) fn send(&mut self, out: &mut [u8; PACKET_MAX]) -> usize {
        let (at, len) = (usize::from(self.at), usize::from(self.len));
        out[..len - at].copy_from_slice(&self.fifo[at..len]);
        self.empty();
        self.passed();
        len - at
    }

    /// A packet went over the bus.
    const fn passed(&mut self) {
        self.enabled = false;
        self.data1 = !self.data1;
        self.went = status::ACK;
    }

    /// `STAT_FLG`.
    pub(super) const fn status(&self) -> u16 {
        let mut s = self.went;
        if self.held() == 0 {
            s |= status::EMPTY;
        }
        if self.held() == self.size() {
            s |= status::FULL;
        }
        if self.enabled {
            s |= status::ENABLED;
        }
        if self.halted {
            s |= status::HALTED;
        }
        s
    }
}

/// The endpoints with one kind of interrupt. The software is shown one, and the next once it has cleared that one's.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Waiting {
    /// All of them, a bit each.
    #[state]
    all: u16,
    /// The one it is shown; 0 for none.
    #[state]
    pub(super) shown: u8,
}

impl Waiting {
    pub(super) const NONE: Waiting = Waiting { all: 0, shown: 0 };

    /// Endpoint `n` has one.
    pub(super) const fn add(&mut self, n: u8) {
        self.all |= 1 << n;
        if self.shown == 0 {
            self.shown = n;
        }
    }

    /// Whether endpoint `n` has one the software has not cleared.
    pub(super) const fn has(&self, n: u8) -> bool {
        self.all & (1 << n) != 0
    }

    /// The software clears the one it is shown. Which is next is not documented: the lowest \[S\].
    pub(super) const fn clear(&mut self) {
        self.all &= !(1 << self.shown);
        self.shown = if self.all == 0 {
            0
        } else {
            self.all.trailing_zeros() as u8
        };
    }
}
