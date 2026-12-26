// SPDX-License-Identifier: MPL-2.0

//! The IrDA data path: the rings, the flushes, the tick, the DMA request lines, the transceiver's power and the far
//! end's side of the air. The rings routed to the F-UART are `ring`'s.

use super::*;

impl Accif {
    /// SIR on, the ring routed to IR, the transceiver powered.
    const fn ir_on(&self) -> bool {
        self.ir.powered
            && self.reg[(CSR >> 1) as usize] & CS_SIROFF == 0
            && self.reg[(RBCSR >> 1) as usize] & RB_ROUTE == 0
    }

    /// Whether the phone listens for another device: infrared has power, SIR and the ring, the driver has switched it on,
    /// and it is deaf to its own LED. The first three hold from the reset and as a driver loads, long before anyone switches
    /// infrared on; the start's own test of the transceiver switches it on too, to hear itself ([`IR_NOECHO`]). Switching
    /// off sets [`CS_SIROFF`] and leaves [`IR_RXON`] \[C:fw\].
    #[must_use]
    pub const fn ir_hears(&self) -> bool {
        const LISTENS: u16 = IR_RXON | IR_NOECHO;
        self.ir_on() && self.reg[(IRCSR >> 1) as usize] & LISTENS == LISTENS
    }

    /// One entry into the RX ring; HW_AccIRRxInt1 pulses for every entry, the ring full or not. In a ring served from
    /// interrupts, once the words waiting are as many as RBRXICWR asks; its sixteenth word is lost, since the pointers its
    /// driver counts by show sixteen as none \[D\].
    fn ir_rx_push(&mut self, w: u16, fx: &mut Effects) {
        let served = self.ir_served.is_some();
        let full = served && self.ir.rx_n as usize == RB_WORDS - 1;
        if full || !self.ir.rx_put(w) {
            self.ir.n_rx_overflow += 1;
        }
        if !served || self.ir.rx_n >= u32::from(self.reg[(RBRXICWR >> 1) as usize]) {
            fx.raise(self.nets.ir_rx);
        }
    }

    /// A byte from the air, into words; the frame-end byte completes a half-filled word and is otherwise not stored.
    fn ir_rx_byte(&mut self, b: u8, fx: &mut Effects) {
        let eof = b == self.reg[(IRFER >> 1) as usize] as u8;
        self.ir.n_rx_bytes += 1;
        if self.reg[(IRCSR >> 1) as usize] & IR_RX8 != 0 {
            self.ir_rx_push(u16::from(b) << 8, fx);
        } else if !self.ir.rx_half {
            if !eof {
                self.ir.rx_part = u16::from(b) << 8;
                self.ir.rx_half = true;
            }
        } else {
            let w = self.ir.rx_part | u16::from(b);
            self.ir_rx_push(w, fx);
            self.ir.rx_half = false;
        }
        if let Some(n) = self.ir_served {
            fx.raise(n.heard);
        }
        if eof {
            self.ir.n_rx_frames += 1;
            if self.ir_served.is_some() {
                fx.raise(self.nets.ir_frame_end);
            } else {
                self.ir.rx_frame_end = true;
            }
        }
    }

    /// A word into the TX ring, from the CPU (which arms the DMA request) or from the DMA.
    pub(super) fn ir_tx_word(&mut self, now: u64, v: u16, by_dma: bool) {
        let (v, n) = if self.reg[(IRCSR >> 1) as usize] & IR_TX8 != 0 {
            // The CPU writes the first byte in the high half; BRAIN DMA delivers each byte right-aligned.
            // An IrLAP discovery response starts with a CPU store of 0xFF00, then DMA stores 0x00FF, 0x00C0, etc.
            (if by_dma { v << 8 } else { v }, 1)
        } else {
            (v, 2)
        };
        if !by_dma {
            self.ir.tx_armed = true;
        }
        if !self.ir_on() || self.ir.tx_words as usize == RB_WORDS {
            self.ir.n_tx_dropped += u64::from(n);
            return;
        }
        if self.ir.tx_n == 0 {
            self.ir.tx_next_at = now.wrapping_add(self.ir_byte_ticks());
        }
        self.ir.tx_put(v, n);
    }

    /// RBCSR bits 3 / 4, the flush pulses, whichever the ring's route.
    pub(super) const fn ir_flush(&mut self, bits: u16) {
        if bits & RB_TXFLUSH != 0 && self.ring_fuart() {
            self.ring_sent();
        }
        let r = &mut self.ir;
        if bits & RB_TXFLUSH != 0 {
            r.tx_n = 0;
            r.tx_words = 0;
            r.tx_rp = r.tx_wp;
            r.tx_armed = false;
            r.n_flushes += 1;
        }
        if bits & RB_RXFLUSH != 0 {
            r.rx_n = 0;
            r.rx_rp = r.rx_wp;
            r.rx_half = false;
            r.rx_frame_end = false;
            r.n_flushes += 1;
        }
    }

    /// Advances the IrDA side to `now`: the TX ring's words into the air at the byte-time, the far end's bytes into the
    /// RX ring, the frame-end interrupt once the ring has drained, and an interrupt-served TX ring's as it runs empty.
    pub(super) fn ir_tick(&mut self, now: u64, fx: &mut Effects) {
        let bt = self.ir_byte_ticks();
        while self.ir.tx_n != 0 && now >= self.ir.tx_next_at && !self.ring_fuart() {
            let b = self.ir.tx_take();
            self.ir.n_tx_bytes += 1;
            if !self.ir.to_host.put(b) {
                let _ = self.ir.to_host.get();
                let _ = self.ir.to_host.put(b);
            }
            if self.reg[(IRCSR >> 1) as usize] & IR_NOECHO == 0 && self.ir_on() {
                self.ir.n_echo += 1;
                self.ir_rx_byte(b, fx);
            }
            self.ir.tx_next_at = self.ir.tx_next_at.wrapping_add(bt);
            if self.ir.tx_n == 0
                && let Some(n) = self.ir_served
            {
                fx.raise(n.tx);
            }
        }
        while self.ir.from_host.n != 0 && now >= self.ir.rx_next_at {
            let b = self.ir.from_host.get().unwrap_or(0);
            if self.ir_on() {
                self.ir_rx_byte(b, fx);
            } else {
                self.ir.n_rx_dropped += 1;
            }
            self.ir.rx_next_at = self.ir.rx_next_at.wrapping_add(bt);
        }
        if self.ir.rx_frame_end && self.ir.rx_n == 0 {
            self.ir.rx_frame_end = false;
            fx.raise(self.nets.ir_frame_end);
        }
    }

    /// The TX ring's DMA request line: armed by a CPU write, fewer than two words queued, and the IrDA side on.
    /// Consumes nothing.
    #[must_use]
    pub const fn ir_tx_dreq(&self) -> bool {
        self.ir.tx_armed && self.ir.tx_words < IR_TX_DEPTH && self.ir_on()
    }

    /// The RX ring's DMA request line: a received word waits.
    #[must_use]
    pub const fn ir_rx_dreq(&self) -> bool {
        self.ir.rx_n != 0
    }

    /// The transceiver's power, as the board's SD line has it.
    pub const fn ir_power(&mut self, on: bool) {
        self.ir.powered = on;
    }

    /// The far end's bytes into the air at machine tick `now`: into a quiet air the first lands a byte-time later.
    /// Returns how many were taken.
    pub fn ir_host_send(&mut self, now: u64, p: &[u8]) -> usize {
        if self.ir.from_host.n == 0 && !p.is_empty() {
            self.ir.rx_next_at = now.wrapping_add(self.ir_byte_ticks());
        }
        p.iter().take_while(|&&b| self.ir.from_host.put(b)).count()
    }

    /// The phone's bytes out of the air, oldest first.
    pub fn ir_host_recv(&mut self, out: &mut [u8]) -> usize {
        self.ir.to_host.drain_into(out)
    }

    /// The far end's bytes still in the air.
    #[must_use]
    pub const fn ir_host_pending(&self) -> u32 {
        self.ir.from_host.n
    }
}
