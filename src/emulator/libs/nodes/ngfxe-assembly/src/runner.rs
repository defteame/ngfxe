// SPDX-License-Identifier: MPL-2.0

//! [`BasicRunner`]: the item-17 cadences (`docs/architecture/machine.md#the-step`) for a machine with no host
//! attached: scripted inputs, the outputs tick and sound on every node that has the part, the network's pump and the
//! machine-level lines. The session's runner adds host links, the scenario and screenshots.
//!
//! [`machine_event_line`]: the machine-level lines' text, shared with the session.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::surface::{Applied, PhoneIo};
use ngfxe_emu_core::{DiagEvent, NodeId, Stream};
use ngfxe_emu_machine::{Cadence, Fire, Flow, MachineEvent, OffThen, Runner};

use crate::any::AnyNode;

/// One line the run printed, and where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Line {
    /// stdout or stderr.
    pub stream: Stream,
    /// The text, without its newline.
    pub text: String,
}

/// A runner for a machine with no host attached.
#[derive(Clone, Debug, Default)]
pub struct BasicRunner {
    /// `--quiet`: key lines are not printed (a plug resolved when applied still prints its line).
    pub quiet: bool,
    /// Every line, in order.
    pub lines: Vec<Line>,
    /// Samples the mixer rendered (a WAV's length).
    pub samples: u64,
    /// Keep the rendered PCM, for a WAV.
    pub keep_pcm: bool,
    /// The PCM, when kept: mono, a stream in stereo as the mean of its channels.
    pub pcm: Vec<i16>,
}

impl BasicRunner {
    fn out(&mut self, text: String) {
        self.lines.push(Line {
            stream: Stream::Stdout,
            text,
        });
    }

    /// The stdout lines.
    pub fn stdout(&self) -> impl Iterator<Item = &str> {
        self.lines
            .iter()
            .filter(|l| l.stream == Stream::Stdout)
            .map(|l| l.text.as_str())
    }

    /// The stderr lines.
    pub fn stderr(&self) -> impl Iterator<Item = &str> {
        self.lines
            .iter()
            .filter(|l| l.stream == Stream::Stderr)
            .map(|l| l.text.as_str())
    }
}

impl Runner<AnyNode> for BasicRunner {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        // each input on the node it names; its line goes before what the node printed meanwhile (the machine hands
        // that on after the cadence)
        if f.cadence == Cadence::Keys {
            for e in f.inputs {
                let Some(node) = nodes.get_mut(usize::from(e.node.0)) else {
                    continue;
                };
                if let Applied::Done { line: Some(line) } = node.input(&e.input)
                    && (!self.quiet || e.input.is_resolved())
                {
                    self.out(line);
                }
            }
            return Flow::Go;
        }
        // the other cadences on every node that has the part
        match f.cadence {
            Cadence::Outputs => {
                for n in nodes.iter_mut() {
                    n.tick_outputs();
                }
                let keep = self.keep_pcm;
                let mut got = 0u64;
                let pcm = &mut self.pcm;
                for n in nodes.iter_mut() {
                    for s in 0..n.sounds() {
                        let stereo = n.sound(s).is_some_and(|f| f.channels == 2);
                        n.render_sound(s, &mut |b| {
                            got += b.len() as u64 / if stereo { 2 } else { 1 };
                            if keep && stereo {
                                let mean = |p: &[i16]| ((i32::from(p[0]) + i32::from(p[1])) >> 1) as i16;
                                pcm.extend(b.chunks_exact(2).map(mean));
                            } else if keep {
                                pcm.extend_from_slice(b);
                            }
                        });
                    }
                }
                self.samples += got;
            }
            Cadence::Network => {
                for n in nodes.iter_mut() {
                    n.world().pump();
                }
            }
            _ => {}
        }
        Flow::Go
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        if let ngfxe_emu_core::Diag::Rewind { .. } = d.diag {
            return; // no ring here
        }
        let stream = match &d.diag {
            ngfxe_emu_core::Diag::Line { stream, .. } => *stream,
            _ => Stream::Stderr,
        };
        let text = match &d.diag {
            ngfxe_emu_core::Diag::Line { text, .. } => text.clone(),
            _ => format!("{d}"),
        };
        self.lines.push(Line { stream, text });
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        self.out(machine_event_line(e));
    }
}

/// A machine event's line. The power and reset texts name the UPP board's power-up sequence and chips.
#[must_use]
pub fn machine_event_line(e: &MachineEvent<'_>) -> String {
    match *e {
        MachineEvent::PowerOff { step, off_cause, then } => {
            let tail = match then {
                OffThen::PowerUpAtOnce { on_cause } => {
                    format!(" -- and {on_cause} starts the power-up sequence at once")
                }
                OffThen::Until { step: w, what } => format!(" -- off until {what} at step {w}"),
                OffThen::Window => String::from(" -- off; the phone's power key or the charger switches it on"),
                OffThen::Scenario => String::from(" -- off; the scenario goes on"),
                OffThen::Others => String::from(" -- off; the phone's other processor runs on"),
                OffThen::RunEnds { what } => match what {
                    Some(w) => format!(" -- the run ends here ({w} falls past --steps)"),
                    None => String::from(" -- the run ends here"),
                },
            };
            format!("power     OFF at step {step}: {off_cause}{tail}")
        }
        MachineEvent::PowerOn { step, cause } => format!(
            "power     ON  at step {step}: {cause} -- PURX released after the 240.5 ms power-up sequence; the phone \
             boots"
        ),
        MachineEvent::NothingWakes { step } => {
            format!("power     nothing left to switch the phone on -- the run ends at step {step}")
        }
        MachineEvent::Reset { step, note } => {
            let reason = match note.reason {
                Some((r, nm)) => format!(", reason 0x{r:02X} {}", nm.unwrap_or("")),
                None => String::new(),
            };
            format!(
                "reset     step {step}: {} at pc 0x{:08X}{reason} -- the UPP resets; RAM, the UEM and the panel keep \
                 going",
                note.what, note.pc
            )
        }
        MachineEvent::ModelStop { report, .. } => String::from(report),
    }
}
