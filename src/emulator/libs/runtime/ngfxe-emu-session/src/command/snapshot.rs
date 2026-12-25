// SPDX-License-Identifier: MPL-2.0

//! Screenshots and snapshots taken at a stop, and the two-phase snapshot load.

use alloc::format;

use ngfxe_emu_machine::{InputFrom, LoadError};
use ngfxe_emu_proto::api::{Command, Event, ReplayEntry, ReplayRecord};
use ngfxe_emu_proto::common::{DisplayId, Stream};
use ngfxe_emu_proto::payload::{Shot, ShotCause, SnapshotCause, SnapshotTaken};

use super::unsupported;
use crate::drivers::line_event;
use crate::replay::sha256;
use crate::session::{ScnSection, Session};

impl Session {
    /// [`Command::Screenshot`]: the main display's frame now, logged.
    pub(super) fn screenshot(&mut self, c: &Command, steps: u64) {
        self.copy_frame();
        let (w, h) = self.frame_size;
        if w != 0 {
            self.drivers.events.push(Event::Screenshot(Shot {
                display: DisplayId(0),
                step: steps,
                width: w,
                height: h,
                rgb: self.frame.clone(),
                cause: ShotCause::Command,
            }));
        }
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
        // a snapshot of another --dsp mode, or with a memory card in or out, is refused before the machine is touched
        let refusal = crate::open::dsp_mode_refusal(&self.options, &self.assembled, bytes, "the snapshot")
            .or_else(|| crate::open::card_refusal(&self.assembled, bytes, "the snapshot"));
        if let Some(why) = refusal {
            self.drivers
                .events
                .push(line_event(steps, Stream::Stderr, format!("refusing snapshot: {why}")));
            return;
        }
        let id = self.assembled.id;
        let r = {
            let mut x = ScnSection(self.drivers.scenario.as_deref_mut());
            // one taken when the die answered the UPP8M v3 pair's other id: tried once more with that id
            let dsp = &self.options.machine.dsp;
            crate::die_ids::restore_either(&mut self.assembled, dsp, &id, bytes, "the snapshot", &mut x)
        };
        match r {
            Ok((_, other)) => {
                self.drivers.events.push(Event::Replay(ReplayRecord {
                    epoch,
                    step: steps,
                    entry: ReplayEntry::Load { sha256: sha256(bytes) },
                }));
                if let Some(t) = other {
                    let line = format!("restored  the snapshot: {}", t.words());
                    self.drivers.events.push(line_event(steps, Stream::Stdout, line));
                }
                self.assembled.machine.retain_inputs(|e| e.from != InputFrom::Session);
                self.drivers.keys.clear();
                self.drivers.sound.pcm.clear();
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
                self.copy_frame();
                self.drivers.events.push(Event::Restored { epoch: epoch + 1 });
                // ask the host again for the loaded machine's waiting requests and the built-in sounds its state needs
                self.internet_requests();
                self.sounds_after_load();
            }
            Err(LoadError::Broken { refused, undo }) => {
                let why = format!("refusing snapshot: {}; and the undo failed: {}", refused.why, undo.why);
                self.broken = Some(why.clone());
                self.drivers.events.push(line_event(steps, Stream::Stderr, why));
            }
            Err(e) => {
                if let LoadError::Refused(v) = &e {
                    let behaviour = self.assembled.behaviour();
                    self.load_taken_by = crate::identity::taken_by(bytes, &id, behaviour, v);
                }
                self.drivers
                    .events
                    .push(line_event(steps, Stream::Stderr, format!("{e}")));
            }
        }
    }
}
