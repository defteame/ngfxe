// SPDX-License-Identifier: MPL-2.0

//! The F-UART's transmission, the special reads and the reset state.

use super::*;

impl Accif {
    /// A CPU write of FTXR: the word's one or two bytes onto the wire, one byte-time each.
    pub(super) fn tx_start(&mut self, now: u64, v: u16) {
        let b = [(v >> 8) as u8, v as u8];
        let n: u32 = if self.fssr() & FS_TX8 != 0 { 1 } else { 2 };
        self.n_tx_writes += 1;
        if self.tx_busy {
            // The driver waits for FIQ 0x16 between words. A write while busy is counted and queued behind the word
            // in flight, up to four bytes in all; the time is charged for every byte (a quirk the model keeps).
            self.n_tx_overlap += 1;
            let mut k = 0;
            while k < n && (self.tx_n as usize) < self.tx_word.len() {
                self.tx_word[self.tx_n as usize] = b[k as usize];
                self.tx_n += 1;
                k += 1;
            }
            self.tx_done_at = self
                .tx_done_at
                .wrapping_add(u64::from(n).wrapping_mul(self.byte_ticks()));
            return;
        }
        self.tx_word[..n as usize].copy_from_slice(&b[..n as usize]);
        self.tx_n = n;
        self.tx_busy = true;
        self.tx_done_at = now.wrapping_add(u64::from(n).wrapping_mul(self.byte_ticks()));
        self.fs_status(FS_TXEMPTY, false);
    }

    /// A byte off the wire's far end, for the host; into a full FIFO, which loses its oldest.
    pub(super) fn tx_out(&mut self, b: u8) {
        if !self.to_host.put(b) {
            let _ = self.to_host.get();
            let _ = self.to_host.put(b);
            self.n_host_drop += 1;
        }
        self.n_tx_bytes += 1;
    }

    /// The special registers' read hooks: a read of these returns the hook's value, not the cell.
    pub(super) fn special_read(&mut self, off: u32) -> Option<u32> {
        Some(match off {
            FRXR => {
                self.frx_full = false;
                self.n_rx_reads += 1;
                u32::from(self.reg[(FRXR >> 1) as usize])
            }
            IRUSR => {
                self.n_ir_status_reads += 1;
                u32::from(self.irusr())
            }
            RBRXR => {
                let r = &mut self.ir;
                if r.rx_n == 0 {
                    return Some(0);
                }
                let w = r.rx_w[r.rx_head as usize % RB_WORDS];
                r.rx_head = (r.rx_head + 1) % RB_WORDS as u32;
                r.rx_n -= 1;
                r.rx_rp = (r.rx_rp + 1) & 0x0F;
                u32::from(w)
            }
            RBTXCR => (self.ir.tx_wp << 4) | self.ir.tx_rp,
            RBRXCR => (self.ir.rx_wp << 4) | self.ir.rx_rp,
            LSSR => u32::from(self.lssr()),
            LSCR | LRBRXR | LRBTXCR | LRBRXCR => return self.l_read(off),
            _ => return None,
        })
    }

    /// The block's reset, also run at build. The cells go to 0 except the ESIM reset values of the F-UART pair and
    /// divisor \[S\] and of the IR side \[S; R: ESIM\]; the TX word, the RX burst and the IrDA rings clear, and the
    /// third port where it is wired. The far end's bytes in the air, the host FIFOs, the transceiver's power and the
    /// counters stay.
    pub(super) fn reset_state(&mut self) {
        self.reg = [0; NREGS];
        self.reg[(FSSR >> 1) as usize] = 0x01C0;
        self.reg[(FSCR >> 1) as usize] = 0xFE3F;
        self.reg[(FBRSR >> 1) as usize] = 0x200E;
        self.reg[(IRCSR >> 1) as usize] = 0x0008;
        self.reg[(IRCCR >> 1) as usize] = 0xFFF7;
        self.reg[(IRBRSR >> 1) as usize] = 0x40A9;
        self.reg[(IRTXPR >> 1) as usize] = 0x0005;
        self.reg[(IRFER >> 1) as usize] = 0x00C1;
        self.tx_busy = false;
        self.tx_n = 0;
        self.frx_full = false;
        self.rx_burst = false;
        let r = &mut self.ir;
        r.tx_n = 0;
        r.tx_words = 0;
        r.tx_head = 0;
        r.tx_wp = 0;
        r.tx_rp = 0;
        r.tx_armed = false;
        r.rx_n = 0;
        r.rx_head = 0;
        r.rx_wp = 0;
        r.rx_rp = 0;
        r.rx_half = false;
        r.rx_frame_end = false;
        self.l_reset();
    }
}
