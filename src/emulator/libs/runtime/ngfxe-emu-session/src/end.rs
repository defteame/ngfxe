// SPDX-License-Identifier: MPL-2.0

//! The end of the run, in order: `--speed-every`'s whole-run mark; the `--snapshot-out` snapshot at the step the loop
//! stopped on (before the last sound is rendered, so it equals a `--snapshot-at` there); the sound to the end; the
//! reports and end-of-run lines; the boot guard's folds. Each piece is a [`ReportSection`], sent as [`Report`] events
//! in parts. Between the parts come the host's points: [`HostPoint::AudioEnd`] (`--audio-out` closed),
//! [`HostPoint::LinksEnd`] (the host links' reports), a failed scenario's rewind ([`Event::Rewind`]) and
//! `--screenshot`'s last frame ([`Event::Screenshot`], [`ShotCause::End`]). What follows the folds (`--rtc`, the
//! `snapshot … (end of run)` line, the rewind ring's line, `--nor-out`, the `lstrace` line) is the frontend's.
//!
//! | Section | `--quiet` |
//! |---|---|
//! | `outputs`, `audio` | not printed |
//! | `power` (the run ends with the phone off) | printed |
//! | `battery` | printed |
//! | `power` (the history) | printed |
//! | `aborts` | printed |
//! | [`HostPoint::AudioEnd`], [`HostPoint::LinksEnd`] | the frontend's lines, as recorded |
//! | `scenario` | printed |
//! | a failed scenario's rewind | printed |
//! | `steps` … `irq`, `watch-pc`, `upp8m`, `camera`, `fbus-host`, `dsp`, `vnet`, `mdi`, `bootrom`, `lcd`, the probes (`mmio-log`, `mmio-hist`, `watch`, `pc-hist`) | not printed |
//! | `--screenshot`'s last frame | the frontend's line, as recorded |
//! | `fold` | printed |
//! | `coverage` (`--coverage`, `--coverage-out`) | printed |

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::surface::{PhoneIo, ReportAsk};
use ngfxe_emu_proto::api::{Event, Report};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::payload::{ExitKind, HostPoint, ReportSection, ShotCause, SnapshotCause, SnapshotTaken};
use ngfxe_emu_script::fbus::FbusPc;
use ngfxe_emu_script::scenario::ScnStatus;

use crate::drivers::line_event;
use crate::session::{Session, node_report, section};

impl Session {
    /// Ends the run: its events in order, and the report kept for [`Session::finish`]. A second call does nothing.
    pub fn end(&mut self) {
        if self.ended_run {
            return;
        }
        self.ended_run = true;
        let quiet = self.options.outputs.quiet;
        let steps = self.steps();
        let ev = &mut self.drivers.events;
        // --speed-every: the whole run
        if self.options.instruments.speed_every != 0 {
            ev.push(Event::Speed { steps, whole: true });
            let s = self.assembled.machine.stats();
            ev.push(line_event(
                steps,
                Stream::Stdout,
                alloc::format!(
                    "speed     the sleep skipped {} time(s), {} steps in all; {} plain step(s)",
                    s.sleep_skips,
                    s.sleep_skipped,
                    s.plain_steps
                ),
            ));
        }
        // --snapshot-out, at the step the loop stopped on
        if self.options.snapshots.out.is_some() {
            match self.snapshot_bytes() {
                Ok(bytes) => {
                    self.drivers.events.push(Event::Snapshot(SnapshotTaken {
                        step: steps,
                        cause: SnapshotCause::End,
                        bytes,
                    }));
                    self.end_snapshot_step = Some(steps);
                }
                Err(why) => {
                    self.end_snapshot_error = Some(why);
                    self.end_snapshot_step = Some(steps);
                }
            }
        }
        // the sound to the end of the run: the outputs' last tick, then each node's sound to now
        {
            let sound = &mut self.drivers.sound;
            for n in self.assembled.machine.nodes_mut() {
                n.tick_outputs();
                for s in 0..n.sounds() {
                    let channels = n.sound(s).map_or(1, |f| f.channels);
                    n.render_sound(s, &mut |b| sound.take(b, channels));
                }
            }
        }
        let lines = self.assembled.drain_lines();
        for l in lines {
            self.drivers
                .events
                .push(line_event(steps, crate::drivers::stream_of(l.stream), l.text));
        }
        let mut all: Vec<ReportSection> = Vec::new();
        // the outputs and the mixer, then the host's: the WAV closed, the links reported
        let mut sections: Vec<ReportSection> = Vec::new();
        if !quiet {
            sections.extend(node_report(&mut self.assembled, &ReportAsk::Outputs));
        }
        self.report_part(steps, sections, &mut all);
        if self.options.outputs.audio_out.is_some() {
            self.drivers.events.push(Event::Host(HostPoint::AudioEnd));
        }
        if self.drivers.links.on.iter().any(|&on| on) {
            self.drivers.events.push(Event::Host(HostPoint::LinksEnd));
        }
        // the power, the battery, the aborts: under --quiet too
        let mut sections: Vec<ReportSection> = Vec::new();
        if !self.assembled.machine.powered() && !self.powered_off {
            sections.push(section(
                "power",
                alloc::vec![String::from(
                    "power     the run ends with the phone OFF (--steps reached)"
                )],
            ));
        }
        sections.extend(node_report(&mut self.assembled, &ReportAsk::Power));
        // the scripted user's verdict; a failure is a rewind trigger
        let mut scenario_failed = false;
        if let Some(scn) = self.drivers.scenario.as_deref_mut() {
            let mut out = Vec::new();
            let status = scn.finish(steps, self.powered_off, &mut out);
            let lines = out
                .into_iter()
                .filter_map(|d| match d {
                    ngfxe_emu_core::Diag::Line { text, .. } => Some(text),
                    _ => None,
                })
                .collect();
            sections.push(section("scenario", lines));
            if status != ScnStatus::Pass {
                scenario_failed = true;
                if self.exit == ExitKind::Ok {
                    self.exit = ExitKind::ScenarioFailed;
                }
            }
        }
        self.report_part(steps, sections, &mut all);
        if scenario_failed {
            self.drivers.rewind_failure_at("scenario failed", steps, false);
        }
        let mut sections: Vec<ReportSection> = Vec::new();
        if !quiet {
            let run = ReportAsk::Run {
                top: self.options.instruments.probes.report_top,
            };
            sections = node_report(&mut self.assembled, &run);
            // the FBUS script's report goes after the camera's
            if let Some((script, pc)) = self.drivers.fbus.as_deref() {
                let at = sections
                    .iter()
                    .position(|s| s.name == "camera")
                    .map_or(sections.len(), |i| i + 1);
                sections.insert(at, section("fbus-host", alloc::vec![script.report(&pc.counts())]));
            }
        }
        self.report_part(steps, sections, &mut all);
        // --screenshot: the screen as the run leaves it
        if self.options.outputs.screenshot.is_some()
            && let Some(shot) = (self.assembled.machine.display(0))
                .and_then(|(_, d)| crate::drivers::frame_shot(d, steps, ShotCause::End))
        {
            self.drivers.events.push(Event::Screenshot(shot));
        }
        // the boot guard's folds: under --quiet too
        let folds = node_report(&mut self.assembled, &ReportAsk::Folds);
        self.report_part(steps, folds, &mut all);
        // the coverage table, last, under --quiet too
        let probes = &self.options.instruments.probes;
        if probes.coverage || probes.coverage_out.is_some() {
            let coverage = node_report(&mut self.assembled, &ReportAsk::Coverage);
            self.report_part(steps, coverage, &mut all);
        }
        self.report = Report { steps, sections: all };
    }

    /// A part of the report: its non-empty sections as a [`Report`] event (none when all are empty), kept in `all`.
    fn report_part(&mut self, steps: u64, mut sections: Vec<ReportSection>, all: &mut Vec<ReportSection>) {
        sections.retain(|s| !s.lines.is_empty());
        if sections.is_empty() {
            return;
        }
        all.extend(sections.iter().cloned());
        self.drivers.events.push(Event::Report(Report { steps, sections }));
    }

    /// Why the `--snapshot-out` snapshot could not be taken, when it could not (the frontend prints
    /// `ngfxe: cannot write snapshot FILE: WHY`).
    #[must_use]
    pub fn end_snapshot_error(&self) -> Option<&str> {
        self.end_snapshot_error.as_deref()
    }
}
