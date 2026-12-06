// SPDX-License-Identifier: MPL-2.0

//! `--dsp shadow`: LLE mode's machine, with the HLE beside it as a predictor and a comparator between them. The machine
//! is LLE mode's byte for byte: the slot's timed-model half answers the hooks as in LLE mode, and the rest only reads
//! the machine.
//!
//! The slot ([`ShadowSlot`], [`crate::DspSlot`]'s `Shadow`) holds `ngfxe-dsp-hle-mdi`'s [`Predictor`] (the HLE on its
//! private mailbox and sleep controller) and `ngfxe-dsp`'s [`Comparator`]. Its inputs:
//!
//! | What | Where | To |
//! |---|---|---|
//! | an m2d record the DSP took | the MDI tap after agent 1's run | the predictor's mailbox |
//! | a d2m record the DSP posted | the same | the comparator's actual side |
//! | a wipe by the MCU | the tap before agent 1's run | the predictor's rings; for d2m, the comparator |
//! | the MCU's DSPMIF control writes | the next device phase or tap bracket, by DSPMIF's write counts (LLE mode calls no hook) | the predictor, with the register's value then |
//! | the device phase | the HLE's slot (item 18) | the predictor and the comparator advanced to `now` |
//! | the UPP's reset, the power going | the slot's `reset` / `silence` | the predictor; a reset, the comparator too |
//!
//! Findings print as [`LINE_PREFIX`] lines, the counts as [`REPORT_PREFIX`] lines. Not state: a snapshot of a `shadow`
//! run holds the LLE machine alone, and the session refuses a load into `Shadow`; the predictor's state stays out of
//! D4SN v3.

use core::fmt::{self, Write};

use ngfxe_dsp::ports::{McuPeek, MicPort};
use ngfxe_dsp::shadow::Comparator;
use ngfxe_dsp::{DspPorts, MdiPort, ShadowHalf, Wiring};
use ngfxe_dsp_hle_mdi::evidence;
use ngfxe_dsp_hle_mdi::predict::{Predictor, Reads};
use ngfxe_emu_core::{Effects, Stream};
use ngfxe_mdi::transcript::{Dir, Entry};

/// The prefix of a finding's line, which the session makes an event.
pub const LINE_PREFIX: &str = "SHADOW ";
/// The prefix of the report's lines.
pub const REPORT_PREFIX: &str = "dsp-shadow  ";

/// `Shadow`'s part of the DSP slot.
pub struct ShadowSlot {
    /// The HLE as the predictor.
    pub predictor: Predictor,
    /// The comparator over the DCT-4 evidence map.
    pub cmp: Comparator,
    /// DSPMIF's MCU write counts as last seen, per register.
    dspmif_seen: [u64; 4],
    /// The planted write of [`ShadowSlot::control_leak_api_ram`]. Tests only; not state.
    leak: Option<(u32, u8)>,
}

impl fmt::Debug for ShadowSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShadowSlot")
            .field("predictor", &self.predictor)
            .finish_non_exhaustive()
    }
}

impl ShadowSlot {
    /// The predictor on a machine of `machine_hz` whose CTSI counts the sleep clock at `sleep_ratio`, and the
    /// comparator.
    #[must_use]
    pub fn new(machine_hz: u64, sleep_ratio: (u64, u32)) -> ShadowSlot {
        ShadowSlot {
            predictor: Predictor::new(machine_hz, sleep_ratio),
            cmp: Comparator::new(&evidence::MAP),
            dspmif_seen: [0; 4],
            leak: None,
        }
    }

    /// A negative control: at the next device phase, writes `value` at byte `off` of the machine's API RAM (masked to
    /// the window) through the lent mailbox port, the predictor's only path to the machine. A `shadow` run never takes
    /// it, and comparing its sections with an `lle` run's must catch it (`lle_soak same`). Tests only; not state.
    pub fn control_leak_api_ram(&mut self, off: u32, value: u8) {
        self.leak = Some((off, value));
    }

    /// Takes the planted write.
    pub(crate) const fn take_leak(&mut self) -> Option<(u32, u8)> {
        self.leak.take()
    }

    /// Feeds the predictor, at `now`, the MCU's DSPMIF control writes since the last look (counts `n_wr`, latches
    /// `reg`: MCU side, `+0x00`..`+0x06` by halfword). A register written twice between looks is heard once, with its
    /// last value \[S\]: the MCU writes `R1` once per start (`0x0AA9`, the last write of `hw_conf_start_dsp`) and `R2`
    /// at the start and at each bank hand-over.
    pub(crate) fn hear_dspmif<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        n_wr: &[u64],
        reg: &[u16],
        now: u64,
        r: &Reads<'_, B, K>,
    ) {
        for k in 1..self.dspmif_seen.len() {
            let (Some(&n), Some(&v)) = (n_wr.get(k), reg.get(k)) else {
                continue;
            };
            // a UPP reset clears the counts
            if n == self.dspmif_seen[k] {
                continue;
            }
            self.dspmif_seen[k] = n;
            if n != 0 {
                self.dspmif_write(2 * k as u32, u32::from(v), now, r);
            }
        }
    }

    /// Prints the findings since the last flush to stdout.
    fn flush(&mut self, fx: &mut Effects) {
        if !self.cmp.has_findings() {
            return;
        }
        for x in self.cmp.take_findings() {
            let mut line = alloc::string::String::from(LINE_PREFIX);
            if self.cmp.write_finding(&mut line, &x).is_ok() {
                fx.print(Stream::Stdout, format_args!("{line}"));
            }
        }
    }

    /// The device phase at `now`: advances the predictor (its posts go to the comparator), then the comparator. The tap
    /// has already run in this step.
    pub(crate) fn advance<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        now: u64,
        r: &Reads<'_, B, K>,
        fx: &mut Effects,
    ) {
        let cmp = &mut self.cmp;
        self.predictor.advance(now, r, &mut |t, b| cmp.predicted(t, b));
        self.cmp.advance(now);
        self.flush(fx);
    }

    /// A record the tap decoded after agent 1's run: m2d to the predictor, d2m to the comparator's actual side.
    pub(crate) fn tap_entry<B: McuPeek + ?Sized, K: MicPort + ?Sized>(&mut self, e: &Entry<'_>, r: &Reads<'_, B, K>) {
        match e.dir {
            Dir::M2d => {
                let cmp = &mut self.cmp;
                self.predictor.feed(e.at, e.bytes, r, &mut |t, b| cmp.predicted(t, b));
            }
            Dir::D2m => self.cmp.actual(e.at, e.bytes),
        }
    }

    /// A ring the MCU reset, seen by the tap: reset in the predictor; a d2m reset makes each side's next record the
    /// first.
    pub(crate) fn tap_wipe<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        dir: Dir,
        at: u64,
        r: &Reads<'_, B, K>,
    ) {
        let cmp = &mut self.cmp;
        self.predictor.wipe(dir, at, r, &mut |t, b| cmp.predicted(t, b));
        if dir == Dir::D2m {
            self.cmp.wipe();
        }
    }

    /// DSPMIF's write at `now`, heard by the predictor through private ports.
    pub(crate) fn dspmif_write<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        off: u32,
        value: u32,
        now: u64,
        r: &Reads<'_, B, K>,
    ) {
        let cmp = &mut self.cmp;
        self.predictor
            .dspmif_write(off, value, now, r, &mut |t, b| cmp.predicted(t, b));
    }

    /// The UPP's reset at `now`: a fresh predictor, its wiring kept; both sides' next record is the first.
    pub(crate) fn reset<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        now: u64,
        r: &Reads<'_, B, K>,
        fx: &mut Effects,
    ) {
        let cmp = &mut self.cmp;
        self.predictor.reset(now, r, &mut |t, b| cmp.predicted(t, b));
        self.cmp.wipe();
        self.flush(fx);
    }

    /// The power goes at `now`.
    pub(crate) fn silence<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        now: u64,
        r: &Reads<'_, B, K>,
        fx: &mut Effects,
    ) {
        let cmp = &mut self.cmp;
        self.predictor.silence(now, r, &mut |t, b| cmp.predicted(t, b));
        self.flush(fx);
    }

    /// A copy of the comparator finished at `now` with the predictor's decided but unposted records
    /// (`Comparator::finish`).
    #[must_use]
    pub fn finished(&self, now: u64) -> Comparator {
        let mut c = self.cmp.clone();
        c.finish(now, self.predictor.queued());
        c
    }

    /// The end-of-run report's lines at `now`: the predictor's counts, then the comparator's.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_report(&self, now: u64, f: &mut dyn Write) -> fmt::Result {
        let h = self.predictor.hle();
        let p = &self.predictor.counts;
        writeln!(
            f,
            "{REPORT_PREFIX}the HLE predicts beside the Lead3, hearing no network: {} release(s), {} \
             announcement(s), {} m2d record(s) fed ({} refused), {} d2m predicted, {} unhandled, {} wake-up(s) \
             registered, {} arrived on its own sleep counter; {} ring reset(s) forwarded",
            h.arms, h.hellos, p.fed, p.refused, p.posted, h.unhandled, h.n_ev_registered, h.n_ev_arrived, p.wipes
        )?;
        self.finished(now).write_report(f, REPORT_PREFIX)
    }
}

/// What the predictor reads through the lent ports, without side effects.
fn reads<'a, W: Wiring + ?Sized>(p: &DspPorts<'a, W>) -> Reads<'a, W::Peek, W::Mic> {
    Reads {
        sssr: p.sys_select.unwrap_or(0),
        mcu_peek: p.mcu_peek,
        mic: p.mic,
    }
}

/// The slot's `Shadow` arm (`crate::slot`): the predictor hears the hooks through private ports.
impl ShadowHalf for ShadowSlot {
    fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, value: u32, now: u64, p: &mut DspPorts<'_, W>) {
        ShadowSlot::dspmif_write(self, off, value, now, &reads(p));
    }

    fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        let r = reads(p);
        ShadowSlot::silence(self, now, &r, p.fx);
    }

    fn reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        let r = reads(p);
        ShadowSlot::reset(self, now, &r, p.fx);
    }

    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        // the negative control, planted only by a test
        if let Some((off, v)) = self.take_leak() {
            let at = (off & p.mdi.mask()) as usize;
            if let Some(b) = p.mdi.ram_mut().get_mut(at) {
                *b = v;
            }
        }
        let r = reads(p);
        self.advance(now, &r, p.fx);
    }
}
