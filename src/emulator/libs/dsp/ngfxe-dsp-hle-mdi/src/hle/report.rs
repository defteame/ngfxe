// SPDX-License-Identifier: MPL-2.0

//! **The end-of-run report**: its `dsp-l1:` lines, in their recorded text.

use super::*;

impl HleDsp {
    /// The end-of-run report. Its shape is held: it leads with `dsp-l1: arms= replies=`, and scenario logs match
    /// `dsp-l1: speech:`.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl Write) -> fmt::Result {
        if self.arms == 0 && !self.bank_written {
            return writeln!(f, "dsp-l1: never armed (DSPMIF +0x02 never saw 0x0AA9)");
        }
        write!(
            f,
            "dsp-l1: arms={} replies={} hellos={} drained={} consumed={} unhandled={} dropped={} last={:02X}/{:02X}  \
             bank=",
            self.arms,
            self.posted,
            self.hellos,
            self.drained,
            self.consumed,
            self.unhandled,
            self.dropped,
            self.last_res,
            self.last_msg
        )?;
        if self.bank_written {
            writeln!(f, "0x{:04X}", self.bank)?;
        } else {
            writeln!(f, "(never written)")?;
        }
        writeln!(
            f,
            "dsp-l1: scans={} searches={} sch={} no-psw={} configures={} blocks={} meas={} rach={} block-req={} \
             sends={} ul={} facch={}/{} probes={}  mode={} arfcn={}",
            self.scans,
            self.searches,
            self.sch_found,
            self.no_psw,
            self.configures,
            self.blocks_up,
            self.meas,
            self.rachs,
            self.block_reqs,
            self.sends,
            self.blocks_down,
            self.facch_down,
            self.facch_up,
            self.probes,
            self.mode as u32,
            self.serv_arfcn
        )?;
        if self.pdch_dl != 0 || self.pdch_ul != 0 || self.mode == Mode::Packet {
            writeln!(
                f,
                "dsp-l1: pdch: TN {} blocks received={} (data {}) usf-seen={} (0xA1) sent={} queued={}+{}  rlc: \
                 asked={} handed={} downlink-notes={}  configurations waited={}",
                self.pdch_tn,
                self.pdch_dl,
                self.gprs_dl,
                self.pdch_usf,
                self.pdch_ul,
                self.pdch_n,
                self.gprs_n,
                self.gprs_req,
                self.gprs_down,
                self.gprs_dl_notes,
                self.cfg_deferred
            )?;
        }
        // the line that says when each of the MCU's REG_EVENT timers fires
        if self.sleep.attached {
            writeln!(
                f,
                "dsp-l1: wake-ups registered={} arrived={} last-ret=0x{:05X} (RET from the L1 schedule: paging DRX \
                 [D], busy multiframe / idle 9 multiframes [S])",
                self.n_ev_registered, self.n_ev_arrived, self.ev_ret
            )?;
        } else {
            writeln!(f, "dsp-l1: wake-ups none (no sleep controller attached)")?;
        }
        write!(f, "dsp-l1: servers: sleep-clock calibrations={}", self.cals)?;
        if self.cals != 0 {
            // the only float, `%.1f` of a double: IEEE division and product, correctly rounded as Rust formats them
            let ppm = (SYSCLK_HZ as f64 * 2.0 / f64::from(self.cal_value) - 1.0) * 1e6;
            write!(f, " (last {} = {:.1} ppm from 32768 Hz)", self.cal_value, ppm)?;
        }
        if self.cals_stalled != 0 {
            write!(f, " stalled={} (no sleep clock)", self.cals_stalled)?;
        }
        writeln!(
            f,
            " audio-setups={} tones={} (ended {}) midi-opens={}",
            self.audio_setups, self.tones, self.tone_offs, self.midi_opens
        )?;
        let m = &self.midi;
        writeln!(
            f,
            "dsp-l1: midi: loads={} plays={} stops={} ended={} other={}  slices={} sounding={} bad={} polyphony={}",
            self.midi_loads,
            self.midi_plays,
            self.midi_stops,
            self.midi_ends,
            self.midi_other,
            m.k,
            m.synth.sounding(),
            m.bad,
            m.poly
        )?;
        let s = &self.speech;
        writeln!(
            f,
            "dsp-l1: speech: requests={} answers={} records={} (frames {} in {} E8/1D) plays={} (frames {}) tags={} \
             (taken {}, refused {}) aborts={} refused={} out-of-turn={} unknown={} last=E8/{:02X}",
            s.requests,
            s.answers,
            s.records,
            s.frames_out,
            s.chunks,
            s.plays,
            s.play_in,
            s.trains,
            s.train_oks,
            s.train_fails,
            s.aborts,
            s.refused,
            s.out_of_turn,
            s.unknown,
            s.last_msg
        )
    }
}
