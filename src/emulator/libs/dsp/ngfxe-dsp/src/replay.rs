// SPDX-License-Identifier: MPL-2.0

//! `ReplayDsp`: a recorded transcript driven into the mailbox (bring-up and regression).
//!
//! The script is the DSP's side of a transcript a tap wrote (`ngfxe_mdi::tap`): the records the DSP took from m2d and
//! posted to d2m, each with its tick. At each record's tick the replay does what the DSP did, through the same
//! [`MdiPort`] operations, so the same `0x406`/`0x405` edges are raised and counted:
//!
//! - an m2d record: it takes the next record from m2d and compares it with the script's; an empty ring holds the
//!   replay until the MCU writes one;
//! - a d2m record: it posts the script's bytes; a full ring holds it until the MCU reads.
//!
//! It starts and answers nothing by itself and saves no section, so a replaying machine's snapshot is not an HLE
//! machine's.

use alloc::vec::Vec;

use ngfxe_emu_core::Leaf;
use ngfxe_emu_state::Visitor;
use ngfxe_mdi::transcript::{Dir, Record, Transcript};
use ngfxe_mdi::{MdiResult, RECORD_BYTES};

use crate::mdi::MdiPort;
use crate::model::MailboxModel;
use crate::ports::{DspPorts, Wiring};
use ngfxe_emu_core::DspImpl;

/// Where a replay stands.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ReplayStats {
    /// m2d records taken.
    pub taken: u64,
    /// d2m records posted.
    pub posted: u64,
    /// m2d records that differed from the script's.
    pub mismatched: u64,
    /// The first of them: the script's index.
    pub first_mismatch: Option<usize>,
    /// Ticks at which a due record had to wait (an empty m2d, a full d2m).
    pub waits: u64,
}

/// A recorded transcript, replayed.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ReplayDsp {
    script: Vec<Record>,
    next: usize,
    buf: [u8; RECORD_BYTES],
    /// Where it stands.
    pub stats: ReplayStats,
}

impl ReplayDsp {
    /// A replay of `script`'s records, in order (wipes and desyncs are the MCU's and the tap's, not the DSP's).
    #[must_use]
    pub fn new(script: &Transcript) -> ReplayDsp {
        ReplayDsp {
            script: script.records().cloned().collect(),
            next: 0,
            buf: [0; RECORD_BYTES],
            stats: ReplayStats::default(),
        }
    }

    /// Records not yet replayed.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.script.len() - self.next
    }
}

impl MailboxModel for ReplayDsp {
    fn kind(&self) -> DspImpl {
        DspImpl::Replay
    }

    fn dspmif_write<W: Wiring + ?Sized>(&mut self, _: u32, _: u32, _: u64, _: &mut DspPorts<'_, W>) -> bool {
        false
    }

    fn regevent(&mut self, _: u32) {}

    fn silence<W: Wiring + ?Sized>(&mut self, _: u64, _: &mut DspPorts<'_, W>) {}

    fn reset<W: Wiring + ?Sized>(&mut self, _: u64, _: &mut DspPorts<'_, W>) {}

    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        while let Some(r) = self.script.get(self.next) {
            if r.at > now {
                return;
            }
            match r.dir {
                Dir::M2d => {
                    let (res, n) = p.mdi.m2d_take(p.fx, &mut self.buf);
                    if res != MdiResult::Sent {
                        self.stats.waits += 1;
                        return;
                    }
                    self.stats.taken += 1;
                    if self.buf[..n] != r.bytes[..] {
                        self.stats.mismatched += 1;
                        self.stats.first_mismatch.get_or_insert(self.next);
                    }
                }
                Dir::D2m => {
                    if p.mdi.d2m_post(p.fx, &r.bytes) != MdiResult::Sent {
                        self.stats.waits += 1;
                        return;
                    }
                    self.stats.posted += 1;
                }
            }
            self.next += 1;
        }
    }

    fn tick_due<M: MdiPort + ?Sized>(&self, _: &M, _: Option<u16>) -> u64 {
        self.script.get(self.next).map_or(u64::MAX, |r| r.at)
    }

    fn section(&self) -> Option<Leaf> {
        None
    }

    fn visit(&mut self, _: &mut dyn Visitor) {}
}
