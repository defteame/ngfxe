// SPDX-License-Identifier: MPL-2.0

//! The ring buffer's words, and the ring routed to the F-UART (RBCSR bits 2..1 = 3): the cable as a serial port, where
//! the phone answers modem commands. A PC asks for it over FBUS (message 0xD7) and leaves it with `AT*NOKIAFBUS`.
//!
//! The driver's use \[C\]: it sets one byte a word each way (FSSR bits 0 and 1), flushes both rings, routes them and
//! asks for the RX net at eight words (RBRXICWR; six in one build). It counts the words waiting from RBRXCR's
//! pointers, at the RX net and every 0.2 s from two seconds in, and reads them from RBRXR. It sends up to sixteen bytes
//! through RBTXR, their count in RBTXICWR first, and goes on at the TX net. Leaving, it routes the rings to none.
//!
//! The model \[D\]: a byte-time each, as without the ring. The TX net fires as the last word leaves: the driver counts
//! only the words it has just written. A received byte waits on the line while fifteen words are unread, since the
//! pointers show sixteen as none, and is lost after 10 ms, as behind a full FRXR. The rate detection (FSSR bit 3, its
//! own FIQ) is not modelled: the cable's bytes always come at the programmed rate.

use super::*;

impl AccifIr {
    /// A word into the RX ring: false when it is full.
    pub(super) const fn rx_put(&mut self, w: u16) -> bool {
        if self.rx_n as usize >= RB_WORDS {
            return false;
        }
        self.rx_w[(self.rx_head + self.rx_n) as usize % RB_WORDS] = w;
        self.rx_n += 1;
        self.rx_wp = (self.rx_wp + 1) & 0x0F;
        true
    }

    /// A word into a TX ring that has room: its high byte, then its low one if `n` is 2.
    pub(super) fn tx_put(&mut self, v: u16, n: u32) {
        for k in 0..n {
            let at = (self.tx_head + self.tx_n) as usize % (2 * RB_WORDS);
            self.tx_b[at] = if k == 0 { (v >> 8) as u8 } else { v as u8 };
            self.tx_eow[at] = k + 1 == n;
            self.tx_n += 1;
        }
        self.tx_words += 1;
        self.tx_wp = (self.tx_wp + 1) & 0x0F;
    }

    /// The oldest byte out of a TX ring that has one, and its word when it was the last.
    pub(super) const fn tx_take(&mut self) -> u8 {
        let head = self.tx_head as usize;
        let b = self.tx_b[head];
        if self.tx_eow[head] {
            self.tx_words -= 1;
            self.tx_rp = (self.tx_rp + 1) & 0x0F;
        }
        self.tx_head = (self.tx_head + 1) % (2 * RB_WORDS) as u32;
        self.tx_n -= 1;
        b
    }
}

impl Accif {
    /// The ring is the F-UART's.
    pub(super) const fn ring_fuart(&self) -> bool {
        self.reg[(RBCSR >> 1) as usize] & RB_ROUTE == RB_FUART
    }

    /// A write of RBTXR: a word for the cable, dropped when the ring is full.
    pub(super) fn ring_tx_word(&mut self, now: u64, v: u16) {
        let n: u32 = if self.fssr() & FS_TX8 != 0 { 1 } else { 2 };
        self.n_tx_writes += 1;
        if self.ir.tx_words as usize == RB_WORDS {
            self.ir.n_tx_dropped += u64::from(n);
            return;
        }
        if self.ir.tx_n == 0 {
            self.ir.tx_next_at = now.wrapping_add(self.byte_ticks());
            self.fs_status(FS_TXEMPTY | FS_TXNONE, false);
        }
        self.ir.tx_put(v, n);
    }

    /// The rings leave the F-UART: what is still to be sent is dropped.
    pub(super) const fn ring_unroute(&mut self) {
        self.ir.n_tx_dropped += self.ir.tx_n as u64;
        self.ir.tx_n = 0;
        self.ir.tx_words = 0;
        self.ir.tx_rp = self.ir.tx_wp;
        self.ring_sent();
    }

    /// Nothing is left to send: FSSR says so, unless an FTXR word is still on the wire.
    pub(super) const fn ring_sent(&mut self) {
        let bits = if self.tx_busy {
            FS_TXNONE
        } else {
            FS_TXNONE | FS_TXEMPTY
        };
        self.fs_status(bits, true);
    }

    /// The RX ring has no room the pointers can show.
    const fn ring_rx_full(&self) -> bool {
        self.ir.rx_n as usize >= RB_WORDS - 1
    }

    /// Advances the ring on the cable to `now`: the TX ring's bytes out at the byte-time, the next RX byte in.
    pub(super) fn ring_tick(&mut self, now: u64, fx: &mut Effects) {
        while self.ir.tx_n != 0 && now >= self.ir.tx_next_at {
            let b = self.ir.tx_take();
            self.tx_out(b);
            self.ir.tx_next_at = self.ir.tx_next_at.wrapping_add(self.byte_ticks());
            if self.ir.tx_n == 0 {
                self.ring_sent();
                fx.raise(self.nets.tx);
            }
        }
        if self.from_host.n == 0 {
            self.rx_burst = false;
            return;
        }
        if !self.rx_burst {
            self.rx_burst = true;
            self.rx_next_at = now.wrapping_add(self.byte_ticks());
            self.n_wakes += 1;
            fx.raise(self.nets.wake);
        }
        if now < self.rx_next_at {
            return;
        }
        if self.ring_rx_full() {
            if now.wrapping_sub(self.frx_loaded_at) < self.machine_hz / RX_STALE_DIV {
                return;
            }
            let _ = self.from_host.get();
            self.n_rx_overruns += 1;
            self.n_wakes += 1;
            fx.raise(self.nets.wake);
        } else if let Some(b) = self.from_host.get() {
            self.ring_rx_byte(b, fx);
        }
        self.frx_loaded_at = now;
        self.rx_next_at = now.wrapping_add(self.byte_ticks());
    }

    /// A byte from the cable into the RX ring; the RX net once the words waiting are as many as RBRXICWR asks.
    fn ring_rx_byte(&mut self, b: u8, fx: &mut Effects) {
        self.n_rx_bytes += 1;
        let w = if self.fssr() & FS_RX8 != 0 {
            u16::from(b) << 8
        } else if self.ir.rx_half {
            self.ir.rx_half = false;
            self.ir.rx_part | u16::from(b)
        } else {
            self.ir.rx_part = u16::from(b) << 8;
            self.ir.rx_half = true;
            return;
        };
        let _ = self.ir.rx_put(w);
        if self.ir.rx_n >= u32::from(self.reg[(RBRXICWR >> 1) as usize]) {
            fx.raise(self.nets.rx);
        }
    }

    /// The earliest `now` at which the cable's received bytes have work for [`Accif::ring_tick`].
    pub(super) const fn ring_rx_due(&self) -> u64 {
        if self.from_host.n == 0 {
            return if self.rx_burst { 0 } else { u64::MAX };
        }
        if !self.rx_burst {
            return 0;
        }
        if self.ring_rx_full() {
            let stale = self.frx_loaded_at.wrapping_add(self.machine_hz / RX_STALE_DIV);
            if stale > self.rx_next_at {
                return stale;
            }
        }
        self.rx_next_at
    }
}
