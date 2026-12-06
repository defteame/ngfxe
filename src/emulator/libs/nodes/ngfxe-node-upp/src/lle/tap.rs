// SPDX-License-Identifier: MPL-2.0

//! The MDI tap as the node runs it ([`TapState`]) and the transcript's sink.

use super::*;

impl TapState {
    /// A tap standing at the DSP's cursors in `ram`, on the rings of the window `win` (the DSP program's layout).
    #[must_use]
    pub fn new(win: &MdiWin, ram: &[u8], log: bool) -> TapState {
        let rings = [win.window.m2d, win.window.d2m];
        TapState {
            tap: MdiTap::new(ram, win.window.mask, &rings[0], &rings[1]),
            rings,
            mask: win.window.mask,
            log,
            file: None,
        }
    }

    /// Stands the tap at the cursors in `ram` again (a load), keeping its counts.
    pub fn restand(&mut self, ram: &[u8]) {
        let [m2d, d2m] = &self.rings;
        let mut t = MdiTap::new(ram, self.mask, m2d, d2m);
        t.records = self.tap.records;
        t.wipes = self.tap.wipes;
        t.desyncs = self.tap.desyncs;
        self.tap = t;
    }

    /// Before the DSP runs at `at`, over `ram`; its wipes to `Shadow`'s slot when one is fed.
    pub(crate) fn before(&mut self, ram: &[u8], at: u64, fx: &mut Effects, shadow: Option<&mut ShadowFeed<'_, '_>>) {
        let mut sink = TapSink {
            fx,
            log: self.log,
            file: self.file.as_mut(),
            shadow,
        };
        let [m2d, d2m] = &self.rings;
        self.tap.before_dsp(ram, self.mask, m2d, d2m, at, &mut sink);
    }

    /// After it ran; its records to `Shadow`'s slot when one is fed.
    pub(crate) fn after(&mut self, ram: &[u8], at: u64, fx: &mut Effects, shadow: Option<&mut ShadowFeed<'_, '_>>) {
        let mut sink = TapSink {
            fx,
            log: self.log,
            file: self.file.as_mut(),
            shadow,
        };
        let [m2d, d2m] = &self.rings;
        self.tap.after_dsp(ram, self.mask, m2d, d2m, at, &mut sink);
    }
}

impl TranscriptSink for TapSink<'_, '_, '_> {
    fn entry(&mut self, e: &Entry<'_>) {
        if self.log && e.bytes.len() >= 10 {
            self.fx.print(Stream::Stdout, format_args!("{e}"));
        }
        if let Some(f) = self.file.as_deref_mut() {
            f.entry(e);
        }
        if let Some(s) = self.shadow.as_deref_mut() {
            s.slot.tap_entry(e, s.reads);
        }
    }

    fn wipe(&mut self, dir: Dir, at: u64) {
        if let Some(f) = self.file.as_deref_mut() {
            f.wipe(dir, at);
        }
        if let Some(s) = self.shadow.as_deref_mut() {
            s.slot.tap_wipe(dir, at, s.reads);
        }
    }

    fn desync(&mut self, dir: Dir, at: u64, from: u16, to: u16) {
        self.fx.print(
            Stream::Stderr,
            format_args!(
                "MDI tap   {} cursor moved from {from} to {to} at {at}, not a whole run of records: resynchronised",
                dir.name()
            ),
        );
        if let Some(f) = self.file.as_deref_mut() {
            f.desync(dir, at, from, to);
        }
    }
}
