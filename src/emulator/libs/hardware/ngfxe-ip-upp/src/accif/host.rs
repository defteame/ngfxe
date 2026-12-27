// SPDX-License-Identifier: MPL-2.0

//! The host side: the bytes the host puts on the line and takes off it, and the report.

use super::*;

impl Accif {
    /// Bytes the host puts on the phone's RX line: how many were taken.
    pub fn host_send(&mut self, p: &[u8]) -> usize {
        p.iter().take_while(|&&b| self.from_host.put(b)).count()
    }

    /// Bytes the phone has transmitted, oldest first.
    pub fn host_recv(&mut self, out: &mut [u8]) -> usize {
        self.to_host.drain_into(out)
    }

    /// Bytes still waiting to enter the phone.
    #[must_use]
    pub const fn host_pending(&self) -> u32 {
        self.from_host.n
    }

    /// The block's lines of the end-of-run report: the F-UART's counters, and the IR side's when it was used.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "accif     fbus: tx writes={} bytes={} overlap={}  rx bytes={} reads={} wakes={}  fssr=0x{:04X} \
             fbrsr=0x{:04X} ({} ticks/byte)  host-drop={}",
            self.n_tx_writes,
            self.n_tx_bytes,
            self.n_tx_overlap,
            self.n_rx_bytes,
            self.n_rx_reads,
            self.n_wakes,
            self.fssr(),
            self.reg[(FBRSR >> 1) as usize],
            self.byte_ticks(),
            self.n_host_drop
        )?;
        if self.n_rx_overruns != 0 {
            writeln!(
                f,
                "accif     fbus: {} byte(s) overrun unread (the phone was not listening)",
                self.n_rx_overruns
            )?;
        }
        if self.n_ir_status_reads != 0 {
            writeln!(
                f,
                "accif     ir: ircsr=0x{:04X} irusr=0x{:04X} status-reads={}",
                self.reg[(IRCSR >> 1) as usize],
                self.irusr(),
                self.n_ir_status_reads
            )?;
        }
        if let Some(p) = self.wired.as_deref() {
            writeln!(
                f,
                "accif     xbus: tx bytes={} dropped={}  rx bytes={} lost={}  lssr=0x{:04X} lbrsr=0x{:04X} ({} \
                 ticks/byte)",
                p.n_tx,
                p.n_tx_dropped,
                p.n_rx,
                p.n_rx_lost,
                self.lssr(),
                self.reg[(LBRSR >> 1) as usize],
                self.l_byte_ticks()
            )?;
        }
        let r = &self.ir;
        if r.n_tx_bytes != 0 || r.n_rx_bytes != 0 || r.n_tx_dropped != 0 || r.n_rx_dropped != 0 {
            writeln!(
                f,
                "accif     ir: tx bytes={} dropped={}  rx bytes={} dropped={} overflow={} frames={} echo={} flushes={}  \
                 irbrsr=0x{:04X} ({} ticks/byte)",
                r.n_tx_bytes,
                r.n_tx_dropped,
                r.n_rx_bytes,
                r.n_rx_dropped,
                r.n_rx_overflow,
                r.n_rx_frames,
                r.n_echo,
                r.n_flushes,
                self.reg[(IRBRSR >> 1) as usize],
                self.ir_byte_ticks()
            )?;
        }
        Ok(())
    }
}
