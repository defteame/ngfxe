// SPDX-License-Identifier: MPL-2.0

//! The UART advanced to `now`, and when it is next due.

use super::*;

impl Accif {
    /// Advances the UART to `now`: finishes a TX word, delivers the next RX byte, then runs the IrDA side and the third
    /// port. It raises FIQs, so it runs outside any device callback (the device phase).
    pub fn tick(&mut self, fx: &mut Effects, now: u64) {
        if self.tx_busy && now >= self.tx_done_at {
            for k in 0..self.tx_n as usize {
                self.tx_out(self.tx_word[k]);
            }
            self.tx_n = 0;
            self.tx_busy = false;
            self.fs_status(FS_TXEMPTY, true);
            fx.raise(self.nets.tx);
        }
        if self.ring_fuart() {
            self.ring_tick(now, fx);
        } else if self.from_host.n != 0 {
            if !self.rx_burst {
                self.rx_burst = true;
                self.rx_next_at = now.wrapping_add(self.byte_ticks());
                self.n_wakes += 1;
                fx.raise(self.nets.wake);
            }
            let stale = self.machine_hz / RX_STALE_DIV;
            if self.frx_full && stale != 0 && now.wrapping_sub(self.frx_loaded_at) >= stale {
                self.frx_full = false;
                self.n_rx_overruns += 1;
                self.n_wakes += 1;
                fx.raise(self.nets.wake);
            }
            if !self.frx_full && now >= self.rx_next_at {
                let b0 = self.from_host.get().unwrap_or(0);
                let mut b1 = 0u8;
                let mut n = 1u64;
                if self.fssr() & FS_RX8 == 0
                    && let Some(b) = self.from_host.get()
                {
                    b1 = b;
                    n = 2;
                }
                self.reg[(FRXR >> 1) as usize] = (u16::from(b0) << 8) | u16::from(b1);
                self.frx_full = true;
                self.frx_loaded_at = now;
                self.n_rx_bytes += n;
                self.rx_next_at = now.wrapping_add(n.wrapping_mul(self.byte_ticks()));
                fx.raise(self.nets.rx);
            }
        } else if self.rx_burst && !self.frx_full {
            self.rx_burst = false;
        }
        self.ir_tick(now, fx);
        self.l_tick(now);
    }

    /// The earliest `now` at which the IrDA side has work.
    const fn ir_tick_due(&self) -> u64 {
        let r = &self.ir;
        if r.rx_frame_end && r.rx_n == 0 {
            return 0;
        }
        let mut due = if r.tx_n != 0 { r.tx_next_at } else { u64::MAX };
        if r.from_host.n != 0 && r.rx_next_at < due {
            due = r.rx_next_at;
        }
        due
    }

    /// The earliest `now` at which [`Accif::tick`] does anything.
    #[must_use]
    pub const fn tick_due(&self) -> u64 {
        let mut due = if self.tx_busy { self.tx_done_at } else { u64::MAX };
        if self.ring_fuart() {
            let ring = self.ring_rx_due();
            if ring < due {
                due = ring;
            }
        } else if self.from_host.n != 0 {
            if !self.rx_burst {
                return 0;
            }
            if !self.frx_full && self.rx_next_at < due {
                due = self.rx_next_at;
            }
            let stale = self.machine_hz / RX_STALE_DIV;
            if self.frx_full && stale != 0 && self.frx_loaded_at.wrapping_add(stale) < due {
                due = self.frx_loaded_at.wrapping_add(stale);
            }
        } else if self.rx_burst && !self.frx_full {
            return 0;
        }
        let ir = self.ir_tick_due();
        if ir < due {
            due = ir;
        }
        let l = self.l_due();
        if l < due { l } else { due }
    }
}
