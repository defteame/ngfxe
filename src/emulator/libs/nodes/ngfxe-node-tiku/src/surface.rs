// SPDX-License-Identifier: MPL-2.0

//! The node's part of the user's surface and its inspectors: its display (the panel on the display port), its keys
//! (`crate::keys`) and its sound, the mixer's only stream (`crate::codec`). A run reads its media (the NOR, then the
//! NAND's array), its report (the run's counts, `--watch-pc`'s capture, the probes' tables, the folds, the coverage
//! table and the sound's: the codec interface, the mixer, the fold) and the DR4T bus trace (`--trace`). The instruction
//! trace (`--lstrace`, LST1) and the MDI transcript are the UPP node's; `ngfxe run` refuses them for a TIKU image.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, TraceCounts, names};
use ngfxe_emu_core::surface::{
    Applied, FrameSource, Input, MediaView, PhoneIo, ReportAsk, ReportSection, ReportValue, SoundStream,
};
use ngfxe_emu_instruments::probe::Probe;

use crate::{NAND_SLOT, NOR_SLOT, TikuNode};

/// The node's only sound stream, the mixer's (`crate::codec`).
pub(crate) const SOUND: &str = "sound";

impl TikuNode {
    /// The run's counts, the `steps` section's lines: the core's, the ROM's entries and the second flash's.
    fn steps_lines(&self) -> Vec<String> {
        let f = self.fab();
        let c = self.core().counts();
        let mut lines = alloc::vec![
            format!(
                "steps     {} step(s), {} instruction(s), irq {} fiq {} swi {} undef {} pabt {} dabt {}",
                f.cx.steps, c.steps, c.irq, c.fiq, c.swi, c.undef, c.pabt, c.dabt
            ),
            format!(
                "nand      {} command(s), {} not modelled",
                f.d.nand.n_commands, f.d.nand.n_unmodelled
            ),
        ];
        for (e, n) in crate::bootrom::ENTRIES.iter().zip(f.rom_calls) {
            lines.push(format!("rom       0x{:03X} ({}): {n} call(s)", e.off, e.name));
        }
        // the parts beside the power chip and on the pins, where the board fits them
        let mut part = String::new();
        if let Some(z) = f.d.zocus.as_ref() {
            let _ = z.report(&mut part);
        }
        if let Some(t) = f.d.tuner.as_ref() {
            let _ = t.tuner.report(&mut part);
        }
        lines.extend(part.lines().map(String::from));
        lines
    }
}

impl PhoneIo for TikuNode {
    /// A key of the board's set moved (`crate::keys`); any other input is unsupported.
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.key_input(id, down),
            _ => Applied::Unsupported,
        }
    }

    /// The panel on the display port, where the board fits one.
    fn displays(&self) -> usize {
        usize::from(self.fab().d.panel.is_some())
    }

    /// The panel's glass ([`ngfxe_part_display::Lcd`]'s frame source).
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        match i {
            0 => self.fab().d.panel.as_deref().map(|p| &p.lcd as &dyn FrameSource),
            _ => None,
        }
    }

    fn media(&self) -> usize {
        crate::MEDIA.len()
    }

    /// The NOR die, then the NAND's array ([`crate::MEDIA`]).
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        let f = self.fab();
        match i {
            0 => Some(MediaView::new(NOR_SLOT, f.stores.source(f.ids.nor)?)),
            1 => Some(MediaView::new(NAND_SLOT, f.stores.source(f.d.nand.array_store())?)),
            _ => None,
        }
    }

    /// One: the mixer's, at `ngfxe-part-audio`'s rate, mono.
    fn sounds(&self) -> usize {
        1
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i == 0).then_some(SoundStream {
            name: SOUND,
            rate: ngfxe_part_audio::AUDIO_RATE,
            channels: 1,
        })
    }

    /// Renders the mixer up to the node's time.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        if stream == 0 {
            let f = self.fab_mut();
            let now = f.cx.now;
            f.d.audio.render(now, |b| sink(b));
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        if stream == 0 { self.fab().d.audio.pos() } else { 0 }
    }

    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        match ask {
            ReportAsk::Run { top } => {
                out.push(ReportSection::of("steps", self.steps_lines()));
                if let Some(w) = self.fab().run.watch_pc_report() {
                    out.push(w.section());
                }
                if let Some(r) = self.fab().obs.probe.get().map(|p| p.report(*top)) {
                    out.extend(r.sections());
                }
            }
            ReportAsk::Folds => out.push(ReportSection::of("fold", self.fab().run.guard.report().collect())),
            // the codec interface and the mixer: the sound the host heard (`crate::codec`)
            ReportAsk::Outputs => {
                let d = &self.fab().d;
                let mut text = String::new();
                let _ = d.codec.report(&mut text);
                let _ = d.audio.report(&mut text);
                let _ = core::fmt::Write::write_fmt(
                    &mut text,
                    format_args!(
                        "stereo    {} pair(s) folded, {} lone word(s) dropped\n",
                        d.stereo.n_pairs, d.stereo.n_lone
                    ),
                );
                out.push(ReportSection::of("audio", text.lines().map(String::from).collect()));
            }
            ReportAsk::Coverage => {
                if let Some(c) = self.fab().obs.probe.get().and_then(Probe::coverage) {
                    let mut rows = c.rows().join("\n");
                    rows.push('\n');
                    let mut s = ReportSection::of("coverage", c.lines());
                    s.values = alloc::vec![(String::from("rows"), ReportValue::Text(rows))];
                    out.push(s);
                }
            }
            _ => {}
        }
    }
}

impl Inspect for TikuNode {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        let _ = out;
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        let _ = (at, name);
        None
    }

    /// The DR4T bus trace (`--trace`): its bytes since the last drain, the header first, and its records.
    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        if name != names::BUS_TRACE {
            return None;
        }
        let f = self.fab_mut();
        f.take_trace();
        let w = f.dr4t.as_mut()?;
        out.extend_from_slice(&w.take_bytes());
        Some(TraceCounts {
            records: w.records(),
            ..TraceCounts::default()
        })
    }

    fn trace_counts(&self, name: &str) -> Option<TraceCounts> {
        let w = self.fab().dr4t.as_ref().filter(|_| name == names::BUS_TRACE)?;
        Some(TraceCounts {
            records: w.records(),
            ..TraceCounts::default()
        })
    }
}
