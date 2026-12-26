// SPDX-License-Identifier: MPL-2.0

//! The controller's three DMA channels each way. The system DMA carries the bytes, through `DATA_DMA`; here are the
//! requests to it, the counts and the ends.

use ngfxe_emu_state::Visit;

use super::{W2fc, rxdma, txdma};

/// The channels a direction has.
pub const CHANNELS: usize = 3;

/// A channel from the host.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct FromHost {
    /// Its endpoint; 0 for none.
    #[state]
    pub(super) endpoint: u8,
    /// It is to have none once its FIFO is read.
    #[state]
    pub(super) closing: bool,
    /// The transfer ends with the count.
    #[state]
    stop: bool,
    /// The packets before the count's interrupt, less one.
    #[state]
    left: u8,
    /// The count as it was written.
    #[state]
    count: u8,
}

/// A channel to the host.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct ToHost {
    /// Its endpoint; 0 for none.
    #[state]
    pub(super) endpoint: u8,
    /// It is to have none once its FIFO has gone.
    #[state]
    pub(super) closing: bool,
    /// A transfer is under way.
    #[state]
    active: bool,
    /// The size is in bytes and ends with a short packet; else in full packets.
    #[state]
    bytes: bool,
    /// The bytes or packets left.
    #[state]
    left: u16,
}

impl FromHost {
    pub(super) const NEW: FromHost = FromHost {
        endpoint: 0,
        closing: false,
        stop: false,
        left: 0,
        count: 0,
    };

    /// `RXDMAn` written.
    pub(super) const fn write(&mut self, v: u16) {
        self.stop = v & rxdma::STOP != 0;
        self.count = (v & rxdma::COUNT) as u8;
        self.left = self.count;
    }

    /// `RXDMAn`.
    pub(super) const fn read(&self) -> u16 {
        (if self.stop { rxdma::STOP } else { 0 }) | self.left as u16
    }
}

impl ToHost {
    pub(super) const NEW: ToHost = ToHost {
        endpoint: 0,
        closing: false,
        active: false,
        bytes: false,
        left: 0,
    };

    /// `TXDMAn`.
    pub(super) const fn read(&self) -> u16 {
        (if self.bytes { txdma::BYTES } else { 0 }) | self.left & txdma::SIZE
    }
}

impl W2fc {
    /// The channel from the host that has endpoint `n`.
    pub(super) fn channel_from(&self, n: u8) -> Option<usize> {
        self.rxdma.iter().position(|c| n != 0 && c.endpoint == n)
    }

    /// The channel to the host that has endpoint `n`.
    pub(super) fn channel_to(&self, n: u8) -> Option<usize> {
        self.txdma.iter().position(|c| n != 0 && c.endpoint == n)
    }

    /// `RXDMA_CFG` written: a channel whose FIFO holds unread data keeps its endpoint until it is read.
    pub(super) fn assign_from(&mut self, v: u16) {
        for (i, c) in self.rxdma.iter_mut().enumerate() {
            let n = (v >> (4 * i) & 0xF) as u8;
            c.closing = n == 0 && c.endpoint != 0;
            if !c.closing {
                c.endpoint = n;
            }
        }
        self.let_go();
    }

    /// `TXDMA_CFG` written: a channel whose FIFO holds a packet keeps its endpoint until it has gone.
    pub(super) fn assign_to(&mut self, v: u16) {
        for (i, c) in self.txdma.iter_mut().enumerate() {
            let n = (v >> (4 * i) & 0xF) as u8;
            c.closing = n == 0 && c.endpoint != 0;
            if !c.closing && c.endpoint != n {
                *c = ToHost {
                    endpoint: n,
                    ..ToHost::NEW
                };
            }
        }
        self.let_go();
    }

    /// The channels that are to have no endpoint, once their FIFOs are done with.
    pub(super) fn let_go(&mut self) {
        for c in &mut self.rxdma {
            if c.closing && self.out[usize::from(c.endpoint)].held() == 0 {
                *c = FromHost::NEW;
            }
        }
        for c in &mut self.txdma {
            if c.closing && !self.inn[usize::from(c.endpoint)].enabled {
                *c = ToHost::NEW;
            }
        }
    }

    /// `TXDMAn` written: with the start bit a transfer begins, of nothing where it is 0 bytes.
    pub(super) fn begin(&mut self, ch: usize, v: u16) {
        let c = &mut self.txdma[ch];
        c.bytes = v & txdma::BYTES != 0;
        c.left = v & txdma::SIZE;
        if v & txdma::START == 0 {
            return;
        }
        c.active = true;
        if !c.bytes && c.left == 0 {
            c.left = txdma::SIZE + 1;
        }
        if c.bytes && c.left == 0 && c.endpoint != 0 {
            self.inn[usize::from(c.endpoint)].enabled = true;
        }
    }

    /// Whether any channel has a byte for the system DMA, or room for one.
    #[must_use]
    pub fn dma_asks(&self) -> bool {
        (0..CHANNELS).any(|ch| self.dma_has(ch) != 0 || self.dma_wants(ch) != 0)
    }

    /// The bytes channel `ch` from the host has for the system DMA.
    #[must_use]
    pub fn dma_has(&self, ch: usize) -> usize {
        match self.rxdma[ch].endpoint {
            0 => 0,
            n => self.out[usize::from(n)].held(),
        }
    }

    /// The next of them; the last ends the packet.
    pub fn dma_read(&mut self, ch: usize) -> u8 {
        if self.dma_has(ch) == 0 {
            return 0;
        }
        let n = self.rxdma[ch].endpoint;
        let v = self.out[usize::from(n)].pull();
        if self.dma_has(ch) == 0 {
            self.packet_read(ch);
        }
        v
    }

    /// The bytes channel `ch` to the host has room for, of those its transfer still lacks.
    #[must_use]
    pub fn dma_wants(&self, ch: usize) -> usize {
        let c = &self.txdma[ch];
        let e = &self.inn[usize::from(c.endpoint)];
        if c.endpoint == 0 || !c.active || c.closing || e.enabled || c.left == 0 {
            return 0;
        }
        let room = e.size() - e.held();
        if c.bytes { room.min(usize::from(c.left)) } else { room }
    }

    /// The next of them. A full packet goes to the bus, and a transfer's last.
    pub fn dma_write(&mut self, ch: usize, v: u8) {
        if self.dma_wants(ch) == 0 {
            return;
        }
        let c = &mut self.txdma[ch];
        let e = &mut self.inn[usize::from(c.endpoint)];
        e.push(v);
        let full = e.held() == e.size();
        if c.bytes || full {
            c.left -= 1;
        }
        e.enabled = full || (c.bytes && c.left == 0);
    }

    /// Channel `ch`'s packet from the host is read, or had nothing to read: the count, and with a short packet or the
    /// count's stop the end. Else the FIFO takes the next \[C:doc: 17.1\].
    pub(super) fn packet_read(&mut self, ch: usize) {
        let c = &mut self.rxdma[ch];
        let (n, e) = (c.endpoint, &mut self.out[usize::from(c.endpoint)]);
        let short = usize::from(e.len) < e.size();
        let counted = c.left == 0;
        if counted {
            c.left = c.count;
            self.counted.add(n);
        } else {
            c.left -= 1;
        }
        if short || (counted && c.stop) {
            self.ended.add(n);
            self.odd = self.odd & !(1 << n) | u16::from(e.len & 1) << n;
        } else {
            e.enabled = !c.closing;
        }
        e.empty();
        self.let_go();
    }

    /// Channel `ch`'s packet of `len` bytes went to the host. The transfer is over with its last; one of bytes that
    /// fill their packets has an empty one yet to go \[C:doc: 12.18.1\].
    pub(super) fn packet_sent(&mut self, ch: usize, len: usize) {
        let c = &mut self.txdma[ch];
        let e = &mut self.inn[usize::from(c.endpoint)];
        if c.active && c.left == 0 && !c.closing {
            if c.bytes && len == e.size() {
                e.enabled = true;
            } else {
                c.active = false;
                self.done.add(c.endpoint);
            }
        }
        self.let_go();
    }
}
