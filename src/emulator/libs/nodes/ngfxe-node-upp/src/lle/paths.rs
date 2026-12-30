// SPDX-License-Identifier: MPL-2.0

//! LLE mode's own blocks in the device phase: the codec, receive and transmit paths, their dues, and the RF's
//! catch-up before a DSP write.

use super::*;
use ngfxe_bts::Network;
use ngfxe_ip_upp::mfi::fsm::Raised;
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_part_rf::hagar;

impl LleDevs {
    /// The device phase's codec path at machine tick `now`, after the CTSI's tick. For each frame the interface ended
    /// by `now`, the earpiece's words go to the mixer's `dsp` source (a clip every `codec::BATCH` frames), the
    /// microphone's next sample (from `mic`) goes in through [`codec::mic_word`], and `HW_AudioInt` is raised. The
    /// frames run while either `uem_audio` bit is set ([`audio::CODEC_ON`], [`audio::MIC_ON`]) \[S\]; with bit 12 alone
    /// they would stop 2.4 M steps after the recorder's `E8/1C` while the MCU goes on recording (RH-20 04.08) \[D\].
    /// `uem_audio` is the companion's codec control (`ngfxe_pmic_uem::Uem::codec_control`), `gain` the volume the
    /// earpiece's words play at (Q16, `crate::sounds::volume_q16`). While the MCU has the interface (`wave`, on a die
    /// whose main processor sends sound), the DSP's words are counted there and not heard.
    #[allow(
        clippy::too_many_arguments,
        reason = "the phase lends each of the devices' fields apart"
    )]
    pub(crate) fn codec_tick(
        &mut self,
        now: u64,
        uem_audio: u16,
        gain: u32,
        level_q16: u32,
        mic: &Mic,
        audio: &mut Audio,
        wave: Option<&mut UifWave>,
        fx: &mut Effects,
    ) {
        if self.codec_unfitted {
            return;
        }
        let mut mcu = wave.filter(|w| w.on);
        while self.codec.due() <= now {
            let at = self.codec.due();
            let words = self.codec.tx_n;
            // the host's sample through the companion's microphone path
            let heard = self.mic_sample(mic, at);
            let clip = self.codec.end_frame(codec::mic_word(heard, uem_audio));
            if let Some(w) = mcu.as_deref_mut() {
                w.unheard(words, clip.is_some());
            } else if let Some(mut clip) = clip {
                // at the phone's volume, then the loudspeaker amplifier's level while it is on
                ngfxe_pmic_uem::level::scale(&mut clip, gain);
                crate::sounds::louder(&mut clip, level_q16);
                // a full queue refuses and counts the clip
                let _ = audio.pcm(crate::build::DSP_SOURCE, at, codec::OUT_RATE_HZ, &clip);
            }
            fx.raise(crate::wiring::UIF_CODEC);
        }
        self.codec
            .set_paths(now, uem_audio & audio::CODEC_ON != 0, uem_audio & audio::MIC_ON != 0);
    }

    /// What the microphone hears for the codec's frame that ends at `at`.
    fn mic_sample(&self, mic: &Mic, at: u64) -> i16 {
        let mut heard = [0i16];
        if mic.is_live() {
            mic.read_heard(at, 0, &mut heard);
        } else {
            mic.read(u32::try_from(self.codec.mic_sample()).unwrap_or(u32::MAX), &mut heard);
        }
        heard[0]
    }

    /// [`LleDevs::codec_tick`] where nobody hears its words: in the DSP's own node beside the machine's
    /// ([`crate::second`]), whose frames only ask the DSP for the next.
    pub(crate) fn codec_unheard(&mut self, now: u64, uem_audio: u16, mic: &Mic, fx: &mut Effects) {
        if self.codec_unfitted {
            return;
        }
        while self.codec.due() <= now {
            let heard = self.mic_sample(mic, self.codec.due());
            let _ = self.codec.end_frame(codec::mic_word(heard, uem_audio));
            fx.raise(crate::wiring::UIF_CODEC);
        }
        self.codec
            .set_paths(now, uem_audio & audio::CODEC_ON != 0, uem_audio & audio::MIC_ON != 0);
    }

    /// The megacell DMA's due: the end of the earliest transfer in flight (none while [`LleDevs::dma_unfitted`]).
    #[must_use]
    pub(crate) fn dma_due(&self) -> u64 {
        if self.dma_unfitted { u64::MAX } else { self.dma.due() }
    }

    /// The codec path's due: the running frame's end while the interface runs.
    #[must_use]
    pub(crate) fn codec_due(&self) -> u64 {
        self.codec.due()
    }

    /// The device phase's receive path at machine tick `now`, after the CTSI's tick. The MFI follows the RX window
    /// (`enabled`: `CTSIRTC` bit 0), its RX FSM the timing engine's strobes so far (`strobes`) and the window's close,
    /// and FSM entries due by `now` run ([`LleDevs::catch_up`]). With no network each completed block is drawn from the
    /// noise floor into the MFI's FIFO. With the network (`net`), its frames due by `now` are pushed too, and the
    /// window's samples are heard to `now` ([`LleDevs::hear_to`]).
    pub(crate) fn rx(
        &mut self,
        now: u64,
        enabled: bool,
        strobes: u32,
        net: Option<&mut dyn Network>,
        fx: &mut Effects,
    ) {
        let was_open = self.mfi.rx.open;
        self.mfi.rx.follow(now, enabled, strobes);
        // The timed program selects the receive phase before the strobe. Keep its event and CTSI timing
        // on the strobe and delay the MFI's first sample when the program includes the tracking write.
        if !was_open
            && self.mfi.rx.open
            && self.rf.die.as_deref().is_some_and(|d| d.hagar().is_some())
            && hagar::RX_TRACKING_WORDS
                .iter()
                .any(|&word| self.mfi.fsm.rf_writes(0, mfi::fsm::TX_BASE, hagar::REG_BAND, word))
        {
            let rx = &mut self.mfi.rx;
            rx.start = now.saturating_add(hagar::RX_TRACKING_DELAY * rx.period);
        }
        self.mfi.fsm.strobe(strobes, now);
        // the window's close sends a waiting RX run on (`ngfxe_ip_upp::mfi::fsm`), and drops the blocks still on their
        // way to the FIFO (`crate::lle::air::RxDelay`)
        self.mfi.fsm.rx_window(self.mfi.rx.open, now);
        if was_open
            && !self.mfi.rx.open
            && let Some(d) = self.rx_delay.as_deref_mut()
        {
            d.drop_all();
        }
        if self.cell.is_none() {
            self.catch_up(now, None, fx);
            let r = &mut self.mfi.rx;
            for _ in 0..r.blocks_due(now) {
                let b = self.air.block::<BLOCK_SAMPLES>();
                match self.rx_delay.as_deref_mut() {
                    Some(d) => {
                        d.push(r.sample_at((r.blocks + 1) * BLOCK_SAMPLES as u64 - 1), &b);
                        r.complete();
                    }
                    None => r.push(&b),
                }
            }
            self.deliver_due(now);
            return;
        }
        let mut net = net;
        // the air starts at the first device phase that sees it
        if let (Some(n), Some(c)) = (net.as_mut(), self.cell.as_deref_mut())
            && c.bts.frame().is_none()
        {
            c.bts.advance(&mut **n, fx, now);
        }
        self.catch_up(now, net, fx);
        // heard when the block's last sample is due or before an event that changes it, never earlier: a device phase
        // in a quiet window must change nothing (the full audit's rule 2)
        if self.mfi.rx.due() <= now {
            self.hear_to(now);
        }
        self.deliver_due(now);
    }

    /// The blocks the receive chain's delay line holds that are due by machine tick `now`, into the MFI's FIFO
    /// (`crate::lle::air::RxDelay`); nothing on a board with no delay.
    fn deliver_due(&mut self, now: u64) {
        if let Some(d) = self.rx_delay.as_deref_mut() {
            while let Some(b) = d.pop_due(now) {
                self.mfi.rx.deliver(&b);
            }
        }
    }

    /// The radio's due: the next block's end and the FSMs' next entry while they run, the transmit side's request, and
    /// the network's next frame.
    #[must_use]
    pub(crate) fn rx_due(&self) -> u64 {
        let net = self.cell.as_deref().and_then(|c| c.bts.next_due()).unwrap_or(u64::MAX);
        let fsm = self.mfi.fsm.next().unwrap_or(u64::MAX);
        let delay = self
            .rx_delay
            .as_deref()
            .and_then(air::RxDelay::next_due)
            .unwrap_or(u64::MAX);
        self.mfi.rx.due().min(net).min(fsm).min(self.mfi.tx.due()).min(delay)
    }

    /// The device phase's transmit path at machine tick `now`, after the receive path: the MFI's TX side takes its
    /// window's samples and follows the window (`line` and `CTSIRTC` bit 2, `enabled`). With the network on, a closed
    /// window's burst goes to the network's receiver (`ngfxe_bts::Bts::hear_uplink`) on the uplink of the channel the
    /// RF die transmits on (`ngfxe_part_rf::RfDie::tx_tuned`; a Helgo's is the channel it receives \[S: the measured
    /// TX programs (RM-37 03.10, RH-20 04.08) write no divider\]). The TX FSM saw the line first
    /// ([`LleDevs::tx_line`]).
    pub(crate) fn tx(&mut self, now: u64, line: bool, enabled: bool, net: Option<(&mut dyn Network, &mut Effects)>) {
        // taken when the FIFO's request is due, when the window closes, or before a DSP write to the MFI; never
        // earlier (as for the receive path)
        if self.mfi.tx.due() <= now || (self.mfi.tx.open && !(line && enabled)) {
            self.tx_take(now);
        }
        if self.mfi.tx.follow(now, line && enabled)
            && let Some(c) = self.cell.as_deref_mut()
        {
            c.tx.n = 0;
        }
        let Some((t0, _)) = self.mfi.tx.take_end() else { return };
        let (Some((net, fx)), Some(c)) = (net, self.cell.as_deref_mut()) else {
            return;
        };
        let programs = FsmPrograms(&self.mfi.fsm);
        let tuned = self.rf.die.as_deref().and_then(|d| d.tx_tuned(&programs));
        let layout = *c.bts.layout();
        let arfcn = match (tuned, cell_carrier(layout.arfcn)) {
            (Some(t), Some(cc)) if t == cc => layout.arfcn,
            _ => u16::MAX,
        };
        let mut iq = [Iq::default(); air::TX_WORDS];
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
    }

    /// Takes the transmit window's samples up to machine tick `upto` from the MFI's FIFO: into the join with the
    /// network on, dropped with it off.
    pub(super) fn tx_take(&mut self, upto: u64) {
        match self.cell.as_deref_mut() {
            Some(c) => {
                let tx = &mut c.tx;
                self.mfi.tx.take_to(upto, &mut |w| tx.push(w));
            }
            None => self.mfi.tx.take_to(upto, &mut |_| {}),
        }
    }

    /// The CTSI's TX line at machine tick `now`, for the TX FSM, before the FSMs' due entries run (as the RX strobes).
    pub(crate) fn tx_line(&mut self, now: u64, line: bool) {
        self.mfi.fsm.tx_line(line, now);
    }

    /// Runs everything that changes what the receive path hears up to machine tick `upto`, in time order: RX FSM
    /// entries (band, gain) and, with `net`, network frames, each after hearing the samples before it. An FSM event
    /// raises its interrupt through `fx` (`HW_MFIRxFSMInt` or `HW_MFITxFSMInt`, its id in `MFIFSMIIDR`:
    /// [`Mfi::fsm_step`]).
    pub(crate) fn catch_up(&mut self, upto: u64, mut net: Option<&mut dyn Network>, fx: &mut Effects) {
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
            } else if let Some(s) = self.mfi.fsm_step(t, &mut self.rf.rf_port()) {
                match s.raised() {
                    Some(Raised::Rx(_)) => fx.raise(crate::wiring::MFI_RX_FSM),
                    Some(Raised::Tx(_)) => fx.raise(crate::wiring::MFI_TX_FSM),
                    None => {}
                }
            }
        }
    }

    /// Hears the running window's samples up to machine tick `upto` into the running block, through the die as it
    /// stands (the caller runs earlier changes first). Sample `n` is one period after sample `n − 1`; the first is
    /// `MfiRx::lead` periods after the strobe. A completed block goes into the MFI's FIFO. Nothing with the network off
    /// or no window open.
    pub(crate) fn hear_to(&mut self, upto: u64) {
        let Some(c) = self.cell.as_deref_mut() else { return };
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
            let (tuned, gain) = match self.rf.die.as_deref() {
                Some(d) => (d.rx_tuned(&FsmPrograms(&self.mfi.fsm)), d.gain_db()),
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
                // into the FIFO at its last sample, or onto the receive chain's delay line
                match self.rx_delay.as_deref_mut() {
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

    /// The SCU's scheduled frame at a `SCSBFTCR` match at machine tick `now` (`ngfxe_ip_upp::scu::Scu::scheduled`): to
    /// a die whose model takes scheduled frames (`ngfxe_part_rf::RfDie::takes_scheduled`), the receive path heard up to
    /// it first, as for a DSP write; nothing for another die or when nothing is queued. A die that takes whole words
    /// gets the slot's word (`ngfxe_ip_upp::scu::Scu::scheduled_word`).
    pub(crate) fn scheduled_frame(&mut self, now: u64, fx: &mut Effects) {
        let Some(die) = self.rf.die.as_deref().filter(|d| d.takes_scheduled()) else {
            return;
        };
        if die.takes_words() {
            if let Some(word) = self.scu.scheduled_word() {
                self.before_rf_write(now, fx);
                if let Some(d) = self.rf.die.as_deref_mut() {
                    d.word(word);
                }
            }
            return;
        }
        let Some((addr, bits, data)) = self.scu.scheduled() else {
            return;
        };
        self.before_rf_write(now, fx);
        if let Some(d) = self.rf.die.as_deref_mut() {
            d.scheduled(addr, bits, data);
        }
    }

    /// Before a DSP write reaches the RF die or the MFI's FSMs at machine tick `now`: runs the RX FSM's due entries and
    /// hears the samples before it.
    pub(super) fn before_rf_write(&mut self, now: u64, fx: &mut Effects) {
        self.catch_up(now, None, fx);
        self.hear_to(now.saturating_sub(1));
    }
}

/// The MFI's FSM program memory as the RF die's tune reads it (`ngfxe_part_rf::Programs`): the RX program's entries
/// below `TX_BASE`, the TX program's from it.
struct FsmPrograms<'a>(&'a mfi::Fsm);

impl ngfxe_part_rf::Programs for FsmPrograms<'_> {
    fn rf_last(&self, tx: bool, reg: u8) -> Option<u16> {
        let (from, to) = program(tx);
        self.0.rf_last(from, to, reg)
    }

    fn rf_writes(&self, tx: bool, reg: u8, word: u32) -> bool {
        let (from, to) = program(tx);
        self.0.rf_writes(from, to, reg, word)
    }
}

/// The entries `[from, to)` of the TX program (`tx`) or the RX program.
const fn program(tx: bool) -> (u16, u16) {
    if tx {
        (mfi::fsm::TX_BASE, mfi::fsm::TX_END)
    } else {
        (0, mfi::fsm::TX_BASE)
    }
}
