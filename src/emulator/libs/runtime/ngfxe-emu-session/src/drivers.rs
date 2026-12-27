// SPDX-License-Identifier: MPL-2.0

//! The session's drivers: item 17's cadences on the assembled machine (`ngfxe-emu-machine`'s [`Runner`]), the run's
//! lines as events, and the ports the scripted twins reach the node through (`ngfxe-emu-script`'s `KeyPort`,
//! `ScenarioIo`, `HostUart`, `FbusPc`, `NetworkHost`). Each reaches the node that has the part through the framework's
//! `PhoneIo`, and the network through the assembly's world (`ngfxe_assembly::World`). The session names no node type
//! and reaches no node's internals (the generic-machine rule).
//!
//! | Cadence | What |
//! |---|---|
//! | 17a keys | `--keys`, the power-on press's release and the session's key commands ([`Keys`]), each on its node |
//! | 17b links | the host links' pump ([`Links`]); a flush every 100 pumps of a running phone |
//! | 17c outputs | the outputs' tick and the mixer to now, kept for `drain_audio` ([`SoundKeep`]) |
//! | 17d scenario | the scripted user's poll; its end ends the run |
//! | 17f FBUS | the scripted PC on the cable; `--fbus-until` / the walk end the run |
//! | 17g network | the network's host script, `--speed-every`'s mark |
//! | 17h screenshots | a frame copied out when the panel changed (`--shot-every`) |
//!
//! The rewind ring (`--rewind`) reports its failure triggers (the machine's: a starved watchdog, a model's stop; the
//! node's `Diag::Rewind`: an assert, an unplanned reset, an abort) as [`Event::Rewind`], with its oldest capture for
//! the frontend to write.
//!
//! The node's lines keep their order: they are drained right after each action that can print, before the runner's
//! line for it.
//!
//! Parts: `ports` (the scripted twins' ports, the first display's frame), `lines` (a printed line as its event),
//! `links` ([`Links`]) and `sound` ([`SoundKeep`]).

mod lines;
mod links;
mod ports;
mod sound;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::{AnyNode, machine_event_line};
use ngfxe_desc::{Connector, Keypad};
use ngfxe_emu_core::surface::{FrameSource, PhoneIo};
use ngfxe_emu_core::{Diag, DiagEvent, NodeId};
use ngfxe_emu_machine::{Cadence, Fire, Flow, InputEvent, InputFrom, MachineEvent, Runner};
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::payload::{Line, PowerEvent, PowerKind, RewindCapture, RewindFailure, RunEnd, ShotCause};
use ngfxe_emu_script::fbus::{FbusDriver, Replug};
use ngfxe_emu_script::keys;
use ngfxe_emu_script::scenario::{Board, Scenario, ScnStatus};
use ngfxe_emu_state::rewind::Rewind;

pub(crate) use lines::{line_event, stream_of};
pub(crate) use links::{Links, PortUart};
pub(crate) use ports::{Net, ScriptPc, frame_shot, net_event};
pub(crate) use sound::SoundKeep;

use lines::{diag_event, drain_node, said, said_with_shots};
use ports::{NodeKeys, ScnIo, display0};

use crate::command::Keys;

/// The session's drivers.
pub(crate) struct Drivers {
    /// `--quiet`: the key lines not printed.
    pub(crate) quiet: bool,
    /// The board's keypad.
    pub(crate) pad: Option<&'static Keypad>,
    /// The board's connectors: what the scenario's `plug` and `unplug` name.
    pub(crate) connectors: &'static [Connector],
    /// The image's build, if described: the scenario's `plug` of an identified accessory is checked against it.
    pub(crate) build: Option<&'static ngfxe_desc::Build>,
    /// The nodes' board ids, in the machine's order: a key's wire names its node by one.
    pub(crate) node_ids: Vec<&'static str>,
    /// The scripted user.
    pub(crate) scenario: Option<Box<Scenario>>,
    /// The scripted PC on the FBUS cable, and its PC end.
    pub(crate) fbus: Option<Box<(FbusDriver, ScriptPc)>>,
    /// The events, in order.
    pub(crate) events: Vec<Event>,
    /// The replay epoch.
    pub(crate) epoch: u32,
    /// The session's key commands between queueing and landing.
    pub(crate) keys: Keys,
    /// Why a cadence ended the run.
    pub(crate) end: Option<RunEnd>,
    /// The sound kept for `drain_audio`.
    pub(crate) sound: SoundKeep,
    /// The host links.
    pub(crate) links: Links,
    /// The rewind ring (`--rewind`), when one runs.
    pub(crate) ring: Option<Box<Rewind>>,
    /// `--speed-every`'s period (0: off).
    pub(crate) speed_every: u64,
    /// The next mark.
    pub(crate) speed_next: u64,
}

impl Drivers {
    /// Pushes a runner line.
    pub(crate) fn say(&mut self, step: u64, text: String) {
        self.events.push(line_event(step, Stream::Stdout, text));
    }

    /// Item 17a: the events due now, each on its node through the key driver; a session command is logged with this
    /// step.
    fn keys(&mut self, nodes: &mut [AnyNode], due: &[InputEvent], steps: u64) {
        for e in due {
            let mut out = Vec::new();
            {
                let mut port = NodeKeys {
                    nodes: &mut *nodes,
                    sink: Some(&mut self.events),
                };
                keys::run_key_events(&mut port, core::slice::from_ref(e), self.quiet, &mut out);
            }
            said(steps, out, &mut self.events);
            if e.from == InputFrom::Session {
                self.keys.landed(e, self.epoch, steps, &mut self.events);
            }
        }
    }

    /// A failure the ring rewinds before: an [`Event::Rewind`] with the ring's oldest capture as snapshot-file bytes,
    /// for the frontend to write. Nothing without a ring.
    pub(crate) fn rewind_failure_at(&mut self, what: &str, step: u64, reset: bool) {
        let Some(rw) = self.ring.as_deref_mut() else {
            return;
        };
        let capture = rw.oldest().and_then(|h| {
            let (cstep, seq) = rw.slot(h).map(|s| (s.step, s.capture))?;
            let bytes = rw.write(h).ok()?;
            Some(RewindCapture {
                step: cstep,
                seq,
                bytes,
            })
        });
        self.events.push(Event::Rewind(RewindFailure {
            what: String::from(what),
            step,
            reset,
            capture,
        }));
    }

    /// Item 17c: each node's outputs' tick, then its sound to now.
    fn outputs(&mut self, nodes: &mut [AnyNode]) {
        for node in nodes.iter_mut() {
            node.tick_outputs();
            drain_node(node, &mut self.events);
        }
        let sound = &mut self.sound;
        let mut rendered = false;
        for node in nodes.iter_mut() {
            for s in 0..node.sounds() {
                let channels = node.sound(s).map_or(1, |f| f.channels);
                node.render_sound(s, &mut |b| {
                    sound.take(b, channels);
                    rendered |= !b.is_empty();
                });
            }
        }
        sound.trim();
        if self.sound.keep && rendered {
            self.events.push(Event::Sound);
        }
    }

    /// Item 17d: the scripted user's poll. Its keys go straight to the nodes they are wired to, never through the
    /// input queue and never logged.
    fn scenario(&mut self, nodes: &mut [AnyNode], steps: u64) -> Flow {
        let (Some(scn), Some(pad)) = (self.scenario.as_deref_mut(), self.pad) else {
            return Flow::Go;
        };
        if nodes.is_empty() {
            return Flow::Go;
        }
        let fb_gen = display0(nodes).map_or(0, FrameSource::generation);
        let mut out = Vec::new();
        let mut shots = Vec::new();
        let status = {
            let mut io = ScnIo {
                nodes: &mut *nodes,
                ids: &self.node_ids,
                board: Board {
                    pad,
                    connectors: self.connectors,
                },
                build: self.build,
                steps,
                shots: &mut shots,
            };
            scn.poll(&mut io, steps, fb_gen, &mut out)
        };
        said_with_shots(steps, out, shots, &mut self.events);
        for node in nodes.iter_mut() {
            drain_node(node, &mut self.events);
        }
        match status {
            ScnStatus::Running => Flow::Go,
            s => {
                self.end = Some(RunEnd::Scenario {
                    passed: s == ScnStatus::Pass,
                });
                Flow::End
            }
        }
    }

    /// After a restore: re-plugs the scripted PC's cable at `step` (the script's [`Replug`]) and makes the PC end
    /// afresh, when a script runs on one of the phone's links. Used for a load and for `--snapshot-in`, beside
    /// `Links::replug_all`.
    pub(crate) fn replug_fbus(&mut self, nodes: &mut [AnyNode], step: u64) -> Option<Replug> {
        let (Some((script, pc)), Some((n, port))) = (self.fbus.as_deref_mut(), self.links.at[0]) else {
            return None;
        };
        let node = nodes.get_mut(n)?;
        let rp = script.replug(&mut PortUart { node, port }, step);
        *pc = ScriptPc::new();
        Some(rp)
    }

    /// Item 17f: the scripted PC on the FBUS cable.
    fn fbus(&mut self, nodes: &mut [AnyNode], steps: u64) -> Flow {
        let Some((script, pc)) = self.fbus.as_deref_mut() else {
            return Flow::Go;
        };
        let Some((node, port)) = self.links.at[0].and_then(|(n, port)| Some((nodes.get_mut(n)?, port))) else {
            return Flow::Go;
        };
        let mut out = Vec::new();
        script.pump(pc, &mut PortUart { node, port }, steps, &mut out);
        let done = script.done(steps);
        said(steps, out, &mut self.events);
        for node in nodes.iter_mut() {
            drain_node(node, &mut self.events);
        }
        if done {
            self.end = Some(RunEnd::FbusScript);
            Flow::End
        } else {
            Flow::Go
        }
    }

    /// Item 17g: each node's network host script, then `--speed-every`'s mark.
    fn network(&mut self, nodes: &mut [AnyNode], steps: u64) {
        for node in nodes.iter_mut() {
            node.world().pump();
            drain_node(node, &mut self.events);
        }
        if self.speed_every != 0 && steps >= self.speed_next {
            self.events.push(Event::Speed { steps, whole: false });
            while self.speed_next <= steps {
                self.speed_next = self.speed_next.saturating_add(self.speed_every);
            }
        }
    }

    /// Item 17h: the machine's first display's frame copied out when it changed since the last.
    fn screenshot(&mut self, nodes: &[AnyNode], steps: u64, shot_gen: &mut u64) {
        let d = display0(nodes);
        let g = d.map_or(0, FrameSource::generation);
        if g == *shot_gen {
            return;
        }
        *shot_gen = g;
        if let Some(shot) = d.and_then(|d| frame_shot(d, steps, ShotCause::Every)) {
            self.events.push(Event::Screenshot(shot));
        }
    }
}

impl Runner<AnyNode> for Drivers {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        let steps = f.steps;
        // inputs and the scripted user's keys go to the nodes they name; the other cadences run on each node that has
        // the part
        match f.cadence {
            Cadence::Keys => {
                self.keys(nodes, f.inputs, steps);
                Flow::Go
            }
            Cadence::Scenario => self.scenario(nodes, steps),
            Cadence::Links => {
                self.links.pump(nodes, (steps, f.tick), f.off, &mut self.events);
                Flow::Go
            }
            Cadence::Outputs => {
                self.outputs(nodes);
                Flow::Go
            }
            Cadence::Window => Flow::Go,
            Cadence::FbusScript => self.fbus(nodes, steps),
            Cadence::Network => {
                self.network(nodes, steps);
                Flow::Go
            }
            Cadence::Screenshot => {
                self.screenshot(nodes, steps, f.shot_gen);
                Flow::Go
            }
        }
    }

    fn scenario_running(&self) -> bool {
        self.scenario.as_deref().is_some_and(Scenario::running)
    }

    fn rewind_failure(&mut self, what: &str, step: u64) {
        self.rewind_failure_at(what, step, false);
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        if let Diag::Rewind { what, step, reset } = &d.diag {
            self.rewind_failure_at(what, *step, *reset);
            return;
        }
        self.events.push(diag_event(d));
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        let Some(p) = power_event(e) else {
            if let MachineEvent::ModelStop { step, report } = *e {
                self.events.push(line_event(step, Stream::Stdout, String::from(report)));
                self.end = Some(RunEnd::ModelStop(String::from(report)));
            }
            return;
        };
        let kind = p.kind;
        self.events.push(Event::Power(p));
        // a flush after each of these lines, except the one that ends the run (the exit flushes)
        if kind != PowerKind::NothingWakes {
            self.events.push(Event::Flush);
        }
    }
}

/// A machine event's power transition as the session's event, with the assembly's line (`machine_event_line`) and the
/// kind set here; `None` for a model's stop, which is a plain line.
fn power_event(e: &MachineEvent<'_>) -> Option<PowerEvent> {
    let (step, kind) = match *e {
        MachineEvent::PowerOff { step, .. } => (step, PowerKind::Off),
        MachineEvent::PowerOn { step, .. } => (step, PowerKind::On),
        MachineEvent::NothingWakes { step } => (step, PowerKind::NothingWakes),
        MachineEvent::Reset { step, .. } => (step, PowerKind::Reset),
        MachineEvent::ModelStop { .. } => return None,
    };
    Some(PowerEvent {
        step,
        kind,
        line: Line::out(machine_event_line(e)),
    })
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_machine::OffThen;

    use super::*;

    /// A power-off's reason ([`PowerEvent::reason`]) is its line after the step, whatever follows: the companion's
    /// cause (its own colon kept) and the rest, the text a die's stamp keeps. Other transitions have none.
    #[test]
    fn a_power_off_s_reason_is_its_cause_and_what_then() {
        let cause = "the companion's watchdog starved: no reload in time";
        for (then, tail) in [
            (
                OffThen::PowerUpAtOnce {
                    on_cause: "the charger",
                },
                " -- and the charger starts the power-up sequence at once",
            ),
            (
                OffThen::Until {
                    step: 9,
                    what: "the RTC alarm",
                },
                " -- off until the RTC alarm at step 9",
            ),
            (
                OffThen::Window,
                " -- off; the phone's power key or the charger switches it on",
            ),
            (OffThen::Scenario, " -- off; the scenario goes on"),
            (OffThen::Others, " -- off; the phone's other processor runs on"),
            (OffThen::RunEnds { what: None }, " -- the run ends here"),
            (
                OffThen::RunEnds {
                    what: Some("the RTC alarm"),
                },
                " -- the run ends here (the RTC alarm falls past --steps)",
            ),
        ] {
            let p = power_event(&MachineEvent::PowerOff {
                step: 1234,
                off_cause: cause,
                then,
            });
            let p = p.expect("a power-off is a power event");
            assert_eq!(p.line.text, format!("power     OFF at step 1234: {cause}{tail}"));
            assert_eq!(p.reason(), Some(format!("{cause}{tail}").as_str()));
        }
        let on = power_event(&MachineEvent::PowerOn {
            step: 5,
            cause: "the power key",
        });
        assert_eq!(on.as_ref().map(PowerEvent::reason), Some(None));
        assert!(
            power_event(&MachineEvent::ModelStop {
                step: 5,
                report: "stop"
            })
            .is_none()
        );
    }
}
