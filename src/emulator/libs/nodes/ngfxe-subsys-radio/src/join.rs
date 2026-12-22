// SPDX-License-Identifier: MPL-2.0

//! The join over the parts a node lends ([`Join`]): the device phase's receive and transmit paths, their due, and what
//! runs before a DSP write that reaches the RF die or the sequencers.

use ngfxe_bts::Network;
use ngfxe_emu_core::{Effects, NetId};
use ngfxe_ip_upp::mfi::fsm::{self, Raised};
use ngfxe_ip_upp::mfi::{self, BLOCK_SAMPLES, Fsm, Mfi};
use ngfxe_ip_upp::scu::RfBusTarget;
use ngfxe_part_rf::RfDie;
use ngfxe_subsys_lead3::rx::RxAir;
use ngfxe_um::iq::Iq;

use crate::cell::{CellAir, TX_FORMAT, TX_WORDS, cell_carrier, cell_format};
use crate::delay::RxDelay;

/// The node's lines for the sequencers' events.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Events {
    /// The receive sequencer's (`HW_MFIRxFSMInt`).
    pub rx: NetId,
    /// The transmit sequencer's (`HW_MFITxFSMInt`).
    pub tx: NetId,
}

/// The radio's parts, lent by the node for a call.
#[derive(Debug)]
pub struct Join<'a> {
    /// The modem front end.
    pub mfi: &'a mut Mfi,
    /// The board's RF die on its serial bus; `None` where none is fitted.
    pub die: Option<&'a mut RfDie>,
    /// The noise floor the receiver hears with no cell on the air.
    pub floor: &'a mut RxAir,
    /// The cell's air, with a cell on the air.
    pub cell: Option<&'a mut CellAir>,
    /// The receive chain's delay line, on a board whose RF die names a delay.
    pub delay: Option<&'a mut RxDelay>,
    /// Where the sequencers' events go.
    pub events: Events,
}

/// The sequencers' RF-bus port: the die, or nothing.
struct RfPort<'a>(Option<&'a mut RfDie>);

impl RfBusTarget for RfPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.as_deref_mut().and_then(|d| d.transfer(addr, bits, data))
    }
}

impl Join<'_> {
    /// The device phase's receive path at machine tick `now`, after the CTSI's tick. The MFI follows the receive window
    /// (`enabled`: `CTSIRTC` bit 0), its receive sequencer the timing engine's strobes so far (`strobes`) and the
    /// window's close, and the sequencers' entries due by `now` run ([`Join::catch_up`]). With no cell on the air each
    /// completed block is drawn from the noise floor into the MFI's FIFO. With one, the frames `net` has due by `now`
    /// are pushed too, and the window's samples are heard to `now` ([`Join::hear_to`]).
    pub fn rx(&mut self, now: u64, enabled: bool, strobes: u32, mut net: Option<&mut dyn Network>, fx: &mut Effects) {
        let m = &mut *self.mfi;
        let was_open = m.rx.open;
        m.rx.follow(now, enabled, strobes);
        m.fsm.strobe(strobes, now);
        // the window's close sends a waiting receive run on (`ngfxe_ip_upp::mfi::fsm`)
        m.fsm.rx_window(m.rx.open, now);
        // and drops the blocks still on their way to the FIFO
        if was_open
            && !m.rx.open
            && let Some(d) = self.delay.as_deref_mut()
        {
            d.drop_all();
        }
        if self.cell.is_none() {
            self.catch_up(now, None, fx);
            for _ in 0..self.mfi.rx.blocks_due(now) {
                let b = self.floor.block::<BLOCK_SAMPLES>();
                self.completed(&b);
            }
            self.deliver_due(now);
            return;
        }
        // the air starts at the first device phase that sees it
        if let (Some(n), Some(c)) = (net.as_mut(), self.cell.as_deref_mut())
            && c.bts.frame().is_none()
        {
            c.bts.advance(&mut **n, fx, now);
        }
        self.catch_up(now, net, fx);
        // heard when the block's last sample is due or before an event that changes it, never earlier: a device phase
        // in a quiet window must change nothing
        if self.mfi.rx.due() <= now {
            self.hear_to(now);
        }
        self.deliver_due(now);
    }

    /// The running window's next block, complete: into the MFI's FIFO, or onto the delay line at its last sample's
    /// instant.
    fn completed(&mut self, block: &[(i16, i16); BLOCK_SAMPLES]) {
        let r = &mut self.mfi.rx;
        match self.delay.as_deref_mut() {
            Some(d) => {
                d.push(r.sample_at((r.blocks + 1) * BLOCK_SAMPLES as u64 - 1), block);
                r.complete();
            }
            None => r.push(block),
        }
    }

    /// The blocks the delay line holds that are due by machine tick `now`, into the MFI's FIFO; nothing without a line.
    fn deliver_due(&mut self, now: u64) {
        if let Some(d) = self.delay.as_deref_mut() {
            while let Some(b) = d.pop_due(now) {
                self.mfi.rx.deliver(&b);
            }
        }
    }

    /// The device phase's transmit path at machine tick `now`, after the receive path: the MFI's transmit side takes its
    /// window's samples and follows the window (`open`: the timing engine's TX line with `CTSIRTC` bit 2). With a cell
    /// on the air, a closed window's burst goes to `net`'s receiver (`ngfxe_bts::Bts::hear_uplink`) on the uplink of
    /// the channel the RF die transmits on. The transmit sequencer saw the line first ([`Join::tx_line`]). Returns
    /// whether a window opened.
    pub fn tx(&mut self, now: u64, open: bool, net: Option<&mut dyn Network>, fx: &mut Effects) -> bool {
        // taken when the FIFO's request is due, when the window closes, or before a DSP write to the MFI
        if self.mfi.tx.due() <= now || (self.mfi.tx.open && !open) {
            self.tx_take(now);
        }
        let opened = self.mfi.tx.follow(now, open);
        if opened && let Some(c) = self.cell.as_deref_mut() {
            c.tx.n = 0;
        }
        let Some((t0, _)) = self.mfi.tx.take_end() else {
            return opened;
        };
        let (Some(net), Some(c)) = (net, self.cell.as_deref_mut()) else {
            return opened;
        };
        let tuned = self.die.as_deref().and_then(|d| d.tx_tuned(&Programs(&self.mfi.fsm)));
        let layout = *c.bts.layout();
        let arfcn = match (tuned, cell_carrier(layout.arfcn)) {
            (Some(t), Some(cc)) if t == cc => layout.arfcn,
            _ => u16::MAX,
        };
        let mut iq = [Iq::default(); TX_WORDS];
        let n = usize::from(c.tx.n).min(iq.len());
        for (s, &w) in iq.iter_mut().zip(&c.tx.words[..n]) {
            let (i, q) = mfi::tx::word_iq(w);
            *s = Iq {
                i: i16::from(i),
                q: i16::from(q),
            };
        }
        let samples = ngfxe_bts::uplink::Samples {
            arfcn,
            t0,
            step: self.mfi.tx.period,
            iq: &iq[..n],
            fmt: TX_FORMAT,
        };
        let _ = c.bts.hear_uplink(net, fx, &samples);
        c.tx.n_bursts = c.tx.n_bursts.wrapping_add(1);
        opened
    }

    /// The CTSI's TX line at machine tick `now`, for the transmit sequencer, before the sequencers' due entries run.
    pub fn tx_line(&mut self, now: u64, line: bool) {
        self.mfi.fsm.tx_line(line, now);
    }

    /// Takes the transmit window's samples up to machine tick `upto` from the MFI's FIFO: into the join with a cell on
    /// the air, dropped without.
    pub fn tx_take(&mut self, upto: u64) {
        match self.cell.as_deref_mut() {
            Some(c) => {
                let tx = &mut c.tx;
                self.mfi.tx.take_to(upto, &mut |w| tx.push(w));
            }
            None => self.mfi.tx.take_to(upto, &mut |_| {}),
        }
    }

    /// Runs everything that changes what the receive path hears up to machine tick `upto`, in time order: the
    /// sequencers' entries (band, gain) and, with `net` and a cell on the air, the network's frames, each after hearing
    /// the samples before it. A sequencer's event raises its line ([`Join::events`]).
    pub fn catch_up(&mut self, upto: u64, mut net: Option<&mut dyn Network>, fx: &mut Effects) {
        loop {
            let t_fsm = self.mfi.fsm.next().filter(|&t| t <= upto);
            let t_net = if net.is_some() {
                self.cell
                    .as_deref()
                    .and_then(|c| c.bts.next_due())
                    .filter(|&t| t <= upto)
            } else {
                None
            };
            let (t, frame) = match (t_fsm, t_net) {
                (Some(a), Some(b)) if b <= a => (b, true),
                (Some(a), _) => (a, false),
                (None, Some(b)) => (b, true),
                (None, None) => break,
            };
            self.hear_to(t.saturating_sub(1));
            if frame {
                if let (Some(n), Some(c)) = (net.as_mut(), self.cell.as_deref_mut()) {
                    c.bts.advance(&mut **n, fx, t);
                }
            } else if let Some(s) = self.mfi.fsm_step(t, &mut RfPort(self.die.as_deref_mut())) {
                match s.raised() {
                    Some(Raised::Rx(_)) => fx.raise(self.events.rx),
                    Some(Raised::Tx(_)) => fx.raise(self.events.tx),
                    None => {}
                }
            }
        }
    }

    /// Hears the running window's samples up to machine tick `upto` into the running block, through the die as it
    /// stands (the caller runs earlier changes first). A completed block goes into the MFI's FIFO. Nothing with no cell
    /// on the air or no window open.
    pub fn hear_to(&mut self, upto: u64) {
        let Some(c) = self.cell.as_deref_mut() else {
            return;
        };
        let r = &mut self.mfi.rx;
        if !r.open {
            c.rx.n_staged = 0;
            return;
        }
        if c.rx.window != r.windows {
            c.rx.window = r.windows;
            c.rx.n_staged = 0;
        }
        let per = BLOCK_SAMPLES as u64;
        // block `blocks`'s first sample, `blocks × per`, saturating by a bound test (in wasm `saturating_mul` is a
        // 128-bit library multiply even by a constant)
        let start_of = |blocks: u64| {
            if blocks <= u64::MAX / per {
                blocks * per
            } else {
                u64::MAX
            }
        };
        loop {
            let first = start_of(r.blocks) + u64::from(c.rx.n_staged);
            let t_first = r.sample_at(first);
            if t_first > upto {
                return;
            }
            // the samples of the running block with instants up to `upto`
            let last = ((upto - r.start) / r.period.max(1))
                .saturating_sub(r.lead)
                .min(start_of(r.blocks) + per - 1);
            let n = usize::try_from(last + 1 - first).unwrap_or(0);
            let (tuned, gain) = match self.die.as_deref() {
                Some(d) => (d.rx_tuned(&Programs(&self.mfi.fsm)), d.gain_db()),
                None => (None, None),
            };
            let layout = *c.bts.layout();
            let arfcn = match (tuned, cell_carrier(layout.arfcn)) {
                (Some(t), Some(cc)) if t == cc => layout.arfcn,
                _ => u16::MAX,
            };
            let fmt = cell_format(gain.unwrap_or(0));
            let mut iq = [Iq::default(); BLOCK_SAMPLES];
            let at = usize::from(c.rx.n_staged);
            let h = c.bts.hear(arfcn, &fmt, t_first, r.period, &mut iq[..n]);
            c.rx.count(h, gain.is_none());
            for (k, s) in iq[..n].iter().enumerate() {
                c.rx.staged[2 * (at + k)] = s.i as u16;
                c.rx.staged[2 * (at + k) + 1] = s.q as u16;
            }
            c.rx.n_staged += n as u16;
            if usize::from(c.rx.n_staged) == BLOCK_SAMPLES {
                let block: [(i16, i16); BLOCK_SAMPLES] =
                    core::array::from_fn(|k| (c.rx.staged[2 * k] as i16, c.rx.staged[2 * k + 1] as i16));
                match self.delay.as_deref_mut() {
                    Some(d) => {
                        d.push(r.sample_at(start_of(r.blocks) + per - 1), &block);
                        r.complete();
                    }
                    None => r.push(&block),
                }
                c.rx.n_staged = 0;
                c.rx.n_blocks = c.rx.n_blocks.wrapping_add(1);
            }
        }
    }

    /// Before a DSP write reaches the RF die or the sequencers at machine tick `now`: runs the sequencers' due entries
    /// and hears the samples before it.
    pub fn before_write(&mut self, now: u64, fx: &mut Effects) {
        self.catch_up(now, None, fx);
        self.hear_to(now.saturating_sub(1));
    }
}

/// The radio's due, in machine ticks: the next block's end, the sequencers' next entry while they run, the transmit
/// side's request, the cell's next frame, and the delay line's next block.
#[must_use]
pub fn due(mfi: &Mfi, cell: Option<&CellAir>, delay: Option<&RxDelay>) -> u64 {
    let net = cell.and_then(|c| c.bts.next_due()).unwrap_or(u64::MAX);
    let fsm = mfi.fsm.next().unwrap_or(u64::MAX);
    let late = delay.and_then(RxDelay::next_due).unwrap_or(u64::MAX);
    mfi.rx.due().min(net).min(fsm).min(mfi.tx.due()).min(late)
}

/// The sequencers' program memory as the RF die's tune reads it (`ngfxe_part_rf::Programs`): the receive program's
/// entries below `TX_BASE`, the transmit program's from it.
struct Programs<'a>(&'a Fsm);

impl ngfxe_part_rf::Programs for Programs<'_> {
    fn rf_last(&self, tx: bool, reg: u8) -> Option<u16> {
        let (from, to) = program(tx);
        self.0.rf_last(from, to, reg)
    }

    fn rf_writes(&self, tx: bool, reg: u8, word: u32) -> bool {
        let (from, to) = program(tx);
        self.0.rf_writes(from, to, reg, word)
    }
}

/// The entries `[from, to)` of the transmit program (`tx`) or the receive program.
const fn program(tx: bool) -> (u16, u16) {
    if tx {
        (fsm::TX_BASE, fsm::TX_END)
    } else {
        (0, fsm::TX_BASE)
    }
}
