// SPDX-License-Identifier: MPL-2.0

//! The key, hold, plug, sensor, pose and pointer commands. Each is queued in the machine's input queue for the next step, on the
//! node the board wires it to, and logged when it lands (item 17a, [`crate::drivers`]). [`Keys`] holds them in between.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use ngfxe_emu_core::NodeId;
use ngfxe_emu_core::surface::{Input, sensor};
use ngfxe_emu_machine::{InputEvent, InputFrom};
use ngfxe_emu_proto::api::{Command, Event, ReplayRecord};
use ngfxe_emu_proto::common::{DisplayId, KeyId, PlugAction, PlugAt, PoseId, SensorId};
use ngfxe_emu_script::keys;

use super::unsupported;
use crate::replay::entry_of;
use crate::session::Session;

/// A session command in the input queue, logged when it lands.
#[derive(Clone, Debug)]
pub(crate) struct Owed {
    /// The event it queued; for a key wired to several nodes, the first.
    pub(crate) event: InputEvent,
    /// The command, as the log keeps it.
    pub(crate) command: Command,
}

/// The session's key commands between queueing and landing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Keys {
    /// Commands in the input queue, logged when they land.
    pub(crate) owed: Vec<Owed>,
    /// The keys the session holds (by the board's key index).
    pub(crate) held: BTreeSet<u16>,
    /// Releases a `Hold` queued: (the release's event, the key).
    pub(crate) hold_ends: Vec<(InputEvent, u16)>,
}

impl Keys {
    /// A session event landed at `steps` (item 17a): logs the command that queued it at this step in `epoch`. A
    /// hold's release lets its key go.
    pub(crate) fn landed(&mut self, e: &InputEvent, epoch: u32, steps: u64, events: &mut Vec<Event>) {
        if let Some(i) = self.owed.iter().position(|o| o.event == *e) {
            let o = self.owed.remove(i);
            if let Some(entry) = entry_of(&o.command) {
                events.push(Event::Replay(ReplayRecord {
                    epoch,
                    step: steps,
                    entry,
                }));
            }
        }
        if let Some(i) = self.hold_ends.iter().position(|h| h.0 == *e) {
            let (_, k) = self.hold_ends.remove(i);
            self.held.remove(&k);
        }
    }

    /// After a load: the pending commands dropped, the held keys cleared without edges.
    pub(crate) fn clear(&mut self) {
        self.owed.clear();
        self.hold_ends.clear();
        self.held.clear();
    }
}

/// Marks the key driver's events as a session command's ([`InputFrom::Session`]).
fn from_session(mut events: Vec<InputEvent>) -> Vec<InputEvent> {
    for e in &mut events {
        e.from = InputFrom::Session;
    }
    events
}

impl Session {
    /// [`Command::Key`]: the edge on the nodes the key is wired to at the next step; a key-up for a key the session
    /// does not hold is dropped and counted.
    pub(super) fn key(&mut self, key: KeyId, down: bool, steps: u64) {
        let at = steps.saturating_add(1);
        let Some(pad) = self.drivers.pad else {
            self.drivers.events.push(unsupported(steps, "a key (no keypad)"));
            return;
        };
        if !down && !self.drivers.keys.held.contains(&key.0) {
            self.dropped_ups += 1;
            return;
        }
        let events = from_session(keys::inputs_of(pad, &self.drivers.node_ids, key, at, down));
        let Some(&first) = events.first() else {
            self.drivers
                .events
                .push(unsupported(steps, "a key the board does not have"));
            return;
        };
        if down {
            self.drivers.keys.held.insert(key.0);
        } else {
            self.drivers.keys.held.remove(&key.0);
        }
        for e in events {
            self.assembled.machine.push_input(e);
        }
        self.drivers.keys.owed.push(Owed {
            event: first,
            command: Command::Key { key, down },
        });
    }

    /// [`Command::Hold`]: the press at the next step, the release `ms` of guest time later.
    pub(super) fn hold(&mut self, key: KeyId, ms: u32, steps: u64) {
        let at = steps.saturating_add(1);
        let Some(pad) = self.drivers.pad else {
            self.drivers.events.push(unsupported(steps, "a key (no keypad)"));
            return;
        };
        let hold = u64::from(ms) * (self.assembled.facts.machine_hz / 1000);
        let ids = &self.drivers.node_ids;
        let downs = from_session(keys::inputs_of(pad, ids, key, at, true));
        let ups = from_session(keys::inputs_of(pad, ids, key, at.saturating_add(hold), false));
        let (Some(&down), Some(&up)) = (downs.first(), ups.first()) else {
            self.drivers
                .events
                .push(unsupported(steps, "a key the board does not have"));
            return;
        };
        self.drivers.keys.held.insert(key.0);
        for e in downs.into_iter().chain(ups) {
            self.assembled.machine.push_input(e);
        }
        self.drivers.keys.owed.push(Owed {
            event: down,
            command: Command::Hold { key, ms },
        });
        self.drivers.keys.hold_ends.push((up, key.0));
    }

    /// [`Command::Plug`]: the accessory at its connector at the next step: the board key that holds its function, on
    /// the nodes it is wired to, or an identified accessory on its line.
    pub(super) fn plug(&mut self, what: PlugAt, action: PlugAction, steps: u64) {
        let at = steps.saturating_add(1);
        let Some(connector) = self.assembled.surface.connector(&what.connector.0) else {
            self.drivers
                .events
                .push(unsupported(steps, "a connector the board does not have"));
            return;
        };
        let Some(function) = connector.plug(&what.accessory.0).map(|p| p.function) else {
            // an identified accessory goes on its line, channel 5 of the power chip's converter (the node that reads
            // the board's sensors), resolved when applied
            let resolved = &self.assembled.resolved;
            match crate::accessory::identified(
                resolved.board.connectors,
                resolved.build,
                &what.connector.0,
                &what.accessory.0,
            ) {
                Ok(_) if !self.options.board.fitted.iter().any(|f| f.connector == what.connector) => {
                    self.drivers.events.push(unsupported(
                        steps,
                        "an identified accessory at a Pop-Port the phone was made without (--fit pop-port=empty makes \
                         it with the port's line ready)",
                    ));
                }
                Ok(word) => {
                    let how = keys::plug_how(action);
                    let node = u8::try_from(self.assembled.surface.sensor_node()).unwrap_or(0);
                    let e = InputEvent {
                        at,
                        node: NodeId(node),
                        input: crate::accessory::input(word, how),
                        wake: None,
                        from: InputFrom::Session,
                    };
                    self.assembled.machine.push_input(e);
                    self.drivers.keys.owed.push(Owed {
                        event: e,
                        command: Command::Plug { what, action },
                    });
                }
                Err(why) => self.drivers.events.push(unsupported(steps, why)),
            }
            return;
        };
        let events = self
            .drivers
            .pad
            .map(|pad| from_session(keys::plug_inputs(pad, &self.drivers.node_ids, function, action, at)))
            .unwrap_or_default();
        let Some(&first) = events.first() else {
            self.drivers
                .events
                .push(unsupported(steps, "a plug the board does not have"));
            return;
        };
        for e in events {
            self.assembled.machine.push_input(e);
        }
        self.drivers.keys.owed.push(Owed {
            event: first,
            command: Command::Plug { what, action },
        });
    }

    /// [`Command::Sensor`]: the reading at the next step, in its event, to the node whose converter reads the board's
    /// sensors.
    pub(super) fn sensor(&mut self, id: SensorId, value: i32, steps: u64) {
        let at = steps.saturating_add(1);
        // a part's setting past the converter's channels (the 5140's compass): ids from 0x100, a signed value,
        // checked by the node that fits the part
        let input = if id.0 >= sensor::PARTS_FROM {
            Input::Sensor {
                id: id.0,
                value: value as u32,
            }
        } else {
            let (Ok(ch), Ok(v)) = (u8::try_from(id.0), u16::try_from(value)) else {
                self.drivers
                    .events
                    .push(unsupported(steps, "a sensor reading out of range"));
                return;
            };
            if u32::from(ch) >= crate::spec::AdcLimits::UEM.channels || u32::from(v) > crate::spec::AdcLimits::UEM.mask
            {
                self.drivers
                    .events
                    .push(unsupported(steps, "a sensor reading out of range"));
                return;
            }
            Input::Sensor {
                id: u16::from(ch),
                value: u32::from(v),
            }
        };
        // two equal readings at one step are two equal events, applied and logged in queue order
        let node = u8::try_from(self.assembled.surface.sensor_node()).unwrap_or(0);
        let e = InputEvent {
            at,
            node: NodeId(node),
            input,
            wake: None,
            from: InputFrom::Session,
        };
        self.assembled.machine.push_input(e);
        self.drivers.keys.owed.push(Owed {
            event: e,
            command: Command::Sensor { id, value },
        });
    }

    /// [`Command::Pose`]: the switch that tells the phone's software of the position, at the next step, on the node the
    /// board says has it. A phone of one shape has no switch to move.
    pub(super) fn pose_in(&mut self, id: PoseId, steps: u64) {
        let pose = ngfxe_desc::pose::find(self.poses(), &id.0).and_then(|(_, p)| p.at);
        let node = |at: &ngfxe_desc::SwitchAt| self.drivers.node_ids.iter().position(|n| *n == at.node);
        let Some((at, node)) = pose.and_then(|at| Some((at, u8::try_from(node(&at)?).ok()?))) else {
            self.drivers
                .events
                .push(unsupported(steps, "a position the phone does not have"));
            return;
        };
        let e = InputEvent {
            at: steps.saturating_add(1),
            node: NodeId(node),
            input: Input::Switch {
                id: at.switch,
                position: at.position,
            },
            wake: None,
            from: InputFrom::Session,
        };
        self.assembled.machine.push_input(e);
        self.drivers.keys.owed.push(Owed {
            event: e,
            command: Command::Pose(id),
        });
    }

    /// [`Command::Pointer`]: the touch at the next step, in the display's own pixels, on the node that has the displays.
    /// Its surface's number is the display's under it.
    pub(super) fn pointer(&mut self, display: DisplayId, (x, y): (u16, u16), down: bool, steps: u64) {
        let board = self.assembled.resolved.board;
        let touched = board.touch_display() == Some(display.0);
        let node = self.drivers.node_ids.iter().position(|n| *n == board.ui_node.id);
        let Some(node) = node.filter(|_| touched).and_then(|n| u8::try_from(n).ok()) else {
            self.drivers
                .events
                .push(unsupported(steps, "a touch on a display that takes none"));
            return;
        };
        let e = InputEvent {
            at: steps.saturating_add(1),
            node: NodeId(node),
            input: Input::Pointer {
                surface: display.0,
                contact: 0,
                x,
                y,
                down,
            },
            wake: None,
            from: InputFrom::Session,
        };
        self.assembled.machine.push_input(e);
        self.drivers.keys.owed.push(Owed {
            event: e,
            command: Command::Pointer { display, x, y, down },
        });
    }
}
