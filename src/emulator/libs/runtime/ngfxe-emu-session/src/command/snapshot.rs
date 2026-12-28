// SPDX-License-Identifier: MPL-2.0

//! Screenshots and snapshots taken at a stop, and the two-phase snapshot load.

use alloc::format;

use ngfxe_emu_machine::{InputFrom, LoadError};
use ngfxe_emu_proto::api::{Command, Event, ReplayEntry, ReplayRecord};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::payload::{Shot, ShotCause, SnapshotCause, SnapshotTaken};

use super::unsupported;
use crate::drivers::line_event;
use crate::replay::sha256;
use crate::restore::NotRestored;
use crate::screen::Screen;
use crate::session::{ScnSection, Session};

impl Session {
    /// [`Command::Screenshot`]: the frame now of the display that is seen ([`Session::display_seen`]), logged.
    pub(super) fn screenshot(&mut self, c: &Command, steps: u64) {
        self.copy_frames(Screen::copy);
        let seen = self.display_seen();
        let frame = self.frames().into_iter().find(|f| f.display == seen);
        let shot = frame.map(|f| Shot {
            display: f.display,
            step: steps,
            width: f.width,
            height: f.height,
            rgb: f.rgb.to_vec(),
            cause: ShotCause::Command,
        });
        self.drivers.events.extend(shot.map(Event::Screenshot));
        self.log_now(c, steps);
    }

    /// [`Command::SaveSnapshot`]: the whole machine now as a D4SN file, logged.
    pub(super) fn save_snapshot(&mut self, c: &Command, steps: u64) {
        match self.snapshot_bytes() {
            Ok(b) => self.drivers.events.push(Event::Snapshot(SnapshotTaken {
                step: steps,
                cause: SnapshotCause::Command,
                bytes: b,
            })),
            Err(why) => self
                .drivers
                .events
                .push(unsupported(steps, &format!("a snapshot here ({why})"))),
        }
        self.log_now(c, steps);
    }

    /// Two-phase load: the machine checks everything first and undoes a refusal; a failed undo breaks the session.
    /// After a load the session drops its pending key commands, clears its held keys without edges, flushes the sound,
    /// re-plugs the host links and starts a new epoch. A refusal of another version's snapshot is told apart
    /// ([`Session::load_taken_by`]).
    pub(super) fn load(&mut self, bytes: &[u8], steps: u64, epoch: u32) {
        self.load_taken_by = None;
        self.load_apart = None;
        let mut x = ScnSection(self.drivers.scenario.as_deref_mut());
        match crate::restore::restore(&self.options, &mut self.assembled, bytes, "the snapshot", &mut x) {
            Ok(words) => {
                self.drivers.events.push(Event::Replay(ReplayRecord {
                    epoch,
                    step: steps,
                    entry: ReplayEntry::Load { sha256: sha256(bytes) },
                }));
                for w in words {
                    let line = format!("restored  the snapshot: {w}");
                    self.drivers.events.push(line_event(steps, Stream::Stdout, line));
                }
                self.assembled.machine.retain_inputs(|e| e.from != InputFrom::Session);
                self.drivers.keys.clear();
                self.drivers.sound.clear();
                // the live microphone's stream belongs to the time before the load
                if let Some((n, m)) = self.mic_at() {
                    self.live.restored((&mut self.assembled.machine.nodes_mut()[n], m));
                }
                // the host links re-plugged: what had left the phone's pin went down the old cable
                let _ = self.drivers.links.replug_all(self.assembled.machine.nodes_mut());
                let s = self.assembled.machine.steps();
                let _ = self.drivers.replug_fbus(self.assembled.machine.nodes_mut(), s);
                // a load replaces state but not the speed switches: set them again
                if let Err(why) = crate::open::apply_speed(&mut self.assembled, &self.speed) {
                    self.drivers.events.push(line_event(steps, Stream::Stderr, why));
                }
                self.drivers.epoch = epoch + 1;
                self.ended = None;
                self.powered_off = false;
                self.copy_frames(Screen::copy);
                self.drivers.events.push(Event::Restored { epoch: epoch + 1 });
                // ask the host again for the loaded machine's waiting requests and the built-in sounds its state needs
                self.internet_requests();
                self.sounds_after_load();
            }
            Err(NotRestored {
                error: LoadError::Broken { refused, undo },
                ..
            }) => {
                let why = format!("refusing snapshot: {}; and the undo failed: {}", refused.why, undo.why);
                self.broken = Some(why.clone());
                self.drivers.events.push(line_event(steps, Stream::Stderr, why));
            }
            Err(NotRestored { error, by }) => {
                self.load_taken_by = by;
                self.load_apart = crate::identity::apart(bytes, &self.assembled.id);
                self.drivers
                    .events
                    .push(line_event(steps, Stream::Stderr, format!("{error}")));
            }
        }
    }
}
