// SPDX-License-Identifier: MPL-2.0

//! The MDI transcript, the tap's counts, and LLE mode's DSP report.

use super::*;

impl UppNode {
    /// Starts writing the MDI transcript with `header` (the frontend's `--mdi-transcript FILE`), in either mode. In LLE
    /// mode the tap already brackets agent 1, and the DSP's writes of the registers the MCU sees are logged too. In HLE
    /// mode a tap is made at the cursors now; it brackets the HLE's tick and writes only the transcript. Not state: a
    /// restored run's transcript holds what runs after the restore.
    pub fn record_mdi_transcript(&mut self, header: &mdit::Header) {
        let f = &mut *self.fab;
        let ram = f.stores.bytes(f.ids.mdi);
        let t = f
            .tap
            .get_or_insert_with(|| Box::new(TapState::new(&f.d.mdi, ram, false)));
        t.file = Some(mdit::Writer::new(header));
        if self.lle.is_some()
            && let Some(d) = f.dsp.as_deref_mut()
        {
            d.reg_log = Some(Vec::new());
        }
    }

    /// Hands `f` the transcript bytes written since the last call (the header first), for the host to append to its
    /// file; nothing when no transcript is written. Returns the items written so far.
    pub fn drain_mdi_transcript(&mut self, f: impl FnOnce(&[u8])) -> u64 {
        match self.fab.tap.as_deref_mut().and_then(|t| t.file.as_mut()) {
            Some(w) => {
                f(&w.take_bytes());
                w.items()
            }
            None => 0,
        }
    }

    /// The MDI tap's counts (records the DSP took and posted, wipes, desyncs), when a tap runs.
    #[must_use]
    pub fn mdi_tap_counts(&self) -> Option<([u64; 2], u64, u64)> {
        self.fab
            .tap
            .as_deref()
            .map(|t| (t.tap.records, t.tap.wipes, t.tap.desyncs))
    }

    /// LLE mode's DSP report: agent 1's line, the tap's, the blocks' DSP sides, LLE mode's own blocks and the one
    /// fabric's lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_lle_report(&self, mut f: &mut dyn Write) -> fmt::Result {
        let Some(a) = self.lle.as_deref() else {
            return Ok(());
        };
        a.report(f)?;
        if let Some((r, w, d)) = self.mdi_tap_counts() {
            writeln!(
                f,
                "mdi.tap   the DSP took {} m2d record(s) and posted {} d2m; {w} wipe(s), {d} desync(s)",
                r[0], r[1]
            )?;
        }
        let dv = &self.fab.d;
        dv.dspmif.report_lle(&mut f)?;
        for p in &dv.pll {
            p.report_lle(&mut f)?;
        }
        dv.resetpath.sti.report_lle(f)?;
        dv.accif.report_lle(&mut f)?;
        if let Some(l) = dv.lle.as_deref() {
            l.report(f)?;
        }
        self.write_dsp_fabric_report(f)
    }
}
