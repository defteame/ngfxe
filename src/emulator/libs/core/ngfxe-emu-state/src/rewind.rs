// SPDX-License-Identifier: MPL-2.0

//! The rewind ring.
//!
//! A slot is a whole machine: the registry's save, kept in memory, its empty pages as one byte each ([`Packed`]). It
//! restores exactly what a snapshot file would, and the registry's refusals apply (a capture off an instruction
//! boundary; a restore into a machine with another model set, version or build fact). [`Rewind::write`] writes a slot
//! out as a snapshot file. The ring never touches the run: the caller saves the machine and hands the buffer to
//! [`Rewind::push`]. The ring is an instrument, not part of a snapshot. Libraries read no clocks, so the caller passes a
//! capture's host time to [`Rewind::report`].
//!
//! The ring makes a buffer for each slot and keeps it: the caller saves into [`Rewind::take_buffer`]'s, and once the ring
//! is full that is the oldest capture's own. From then until the push the ring holds one capture less, and its oldest is
//! the next one; a save that fails meanwhile leaves it so, which is why the caller measures the machine first: what
//! refuses, refuses there. No handle names a buffer being written. A ring of one makes a new buffer for each capture and
//! holds the old one until the push.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{ResultCode, VisitError};

use crate::d4sn::{HEADER_BYTES, SnapId, SnapInfo, VERSION_2, header_v};
use crate::packed::{Packed, Room};

/// Slots a ring may hold: a slot is a whole machine (~2.4 MB on RH-20).
pub const MAX_SLOTS: u32 = 64;

/// What the ring an app gives a phone of more than one node may hold, about ([`Rewind::fit`]): one capture of a phone
/// whose application engine has 64 MB of memory is over 64, had it no empty page.
pub const APP_BYTES: u64 = 128 << 20;

/// One capture.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Slot {
    /// Holds a capture.
    pub valid: bool,
    /// The steps at the capture.
    pub step: u64,
    /// The context's `now` at the capture.
    pub tick: u64,
    /// The monotone capture number: the ring's order, oldest to newest.
    pub capture: u64,
    /// Already written out.
    pub written: bool,
    /// The registry buffer.
    pub buf: Packed,
}

/// A handle to one capture of one ring: it names the slot, its capture and its buffer, so a handle from another ring
/// or to an evicted capture is refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SlotRef {
    index: u8,
    capture: u64,
    key: usize,
}

/// The ring.
#[derive(Clone, Debug)]
pub struct Rewind {
    id: SnapId,
    /// The D4SN version its files are written in ([`Rewind::set_version`]).
    version: u32,
    slots: Vec<Slot>,
    nvalid: u32,
    cursor: u32,
    capture_seq: u64,
    interval: u64,
    next_due: u64,
    held: u64,
    held_peak: u64,
    /// Captures taken.
    pub n_taken: u64,
    /// Captures evicted to make room.
    pub n_evicted: u64,
    /// Captures refused.
    pub n_refused: u64,
    /// Slots written out.
    pub n_written: u64,
}

impl Rewind {
    /// An empty ring of `nslots` (1..=[`MAX_SLOTS`]) for the machine whose identity is `id` (it heads every slot
    /// written out). Allocates nothing until the first capture. Manual until an interval is set.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a slot count outside 1..=[`MAX_SLOTS`].
    pub fn new(id: SnapId, nslots: u32) -> Result<Rewind, VisitError> {
        if nslots == 0 || nslots > MAX_SLOTS {
            return Err(VisitError {
                code: ResultCode::ErrInval,
                why: format!("a rewind ring holds 1..{MAX_SLOTS} slots, not {nslots}"),
            });
        }
        let mut slots = Vec::new();
        slots.resize_with(nslots as usize, Slot::default);
        Ok(Rewind {
            id,
            version: VERSION_2,
            slots,
            nvalid: 0,
            cursor: 0,
            capture_seq: 0,
            interval: 0,
            next_due: u64::MAX,
            held: 0,
            held_peak: 0,
            n_taken: 0,
            n_evicted: 0,
            n_refused: 0,
            n_written: 0,
        })
    }

    /// Captures automatically every `steps` steps, the first at `from_step + steps`; 0 is manual only.
    pub fn set_interval(&mut self, steps: u64, from_step: u64) {
        self.interval = steps;
        self.next_due = if steps != 0 {
            from_step.wrapping_add(steps)
        } else {
            u64::MAX
        };
    }

    /// Makes the ring hold about `bytes` at most, judged by its first capture while that is its only one; later it
    /// changes nothing. The capture counts with its empty pages, which a machine that has just started may fill later.
    /// Until the ring fits, its slots halve and its interval doubles, so it reaches about as far back. Two slots stay
    /// whatever they take: a ring of one holds its old capture while the next is saved, so it needs as much.
    pub fn fit(&mut self, bytes: u64) {
        if self.n_taken != 1 {
            return;
        }
        let mut n = self.nslots();
        let whole = self.slots[0].buf.len() as u64;
        while n > 2 && whole.saturating_mul(u64::from(n)) > bytes {
            n = (n / 2).max(2);
            self.interval = self.interval.saturating_mul(2);
        }
        self.slots.truncate(n as usize);
        self.cursor %= n.max(1);
        if self.interval != 0 {
            self.next_due = self.slots[0].step.wrapping_add(self.interval);
        }
    }

    /// Slots in the ring.
    #[must_use]
    pub fn nslots(&self) -> u32 {
        self.slots.len() as u32
    }

    /// The buffer to save the next capture into ([`crate::Registry::save_packed`]): the next slot's own, whose capture, the
    /// oldest once the ring is full, is evicted here; in a ring of one a new buffer. The capture then goes to
    /// [`Rewind::push`].
    pub fn take_buffer(&mut self) -> Packed {
        if self.slots.len() == 1 {
            return Packed::default();
        }
        self.evict();
        let mut buf = core::mem::take(&mut self.slots[self.cursor as usize].buf);
        buf.empty();
        buf
    }

    /// Gives up the capture in the next slot, if there is one.
    fn evict(&mut self) {
        let e = &mut self.slots[self.cursor as usize];
        if core::mem::take(&mut e.valid) {
            self.n_evicted += 1;
            self.nvalid -= 1;
            self.held -= e.buf.held() as u64;
        }
    }

    /// Stores a registry buffer the caller saved at an instruction boundary ([`Rewind::take_buffer`]'s), with the
    /// context's `steps` and `now` at the save, in the next slot; evicts the oldest when full.
    pub fn push(&mut self, buf: Packed, step: u64, tick: u64) {
        self.evict();
        let held = buf.held() as u64;
        self.nvalid += 1;
        self.capture_seq += 1;
        self.slots[self.cursor as usize] = Slot {
            valid: true,
            step,
            tick,
            capture: self.capture_seq,
            written: false,
            buf,
        };
        self.held += held;
        self.held_peak = self.held_peak.max(self.held);
        self.cursor = (self.cursor + 1) % self.nslots();
        self.n_taken += 1;
        if self.interval != 0 {
            self.next_due = step.wrapping_add(self.interval);
        }
    }

    /// Counts a capture the registry refused; the ring is unchanged, and the caller shows the refusal.
    pub fn refused(&mut self) {
        self.n_refused += 1;
    }

    /// The next automatic capture's step (`u64::MAX` when manual).
    #[must_use]
    pub const fn next_due(&self) -> u64 {
        self.next_due
    }

    fn handle(&self, index: usize) -> SlotRef {
        let s = &self.slots[index];
        SlotRef {
            index: index as u8,
            capture: s.capture,
            key: s.buf.place(),
        }
    }

    fn pick(&self, better: impl Fn(&Slot, &Slot) -> bool) -> Option<SlotRef> {
        let mut best: Option<usize> = None;
        for (i, e) in self.slots.iter().enumerate() {
            if !e.valid {
                continue;
            }
            if best.is_none_or(|b| better(e, &self.slots[b])) {
                best = Some(i);
            }
        }
        best.map(|i| self.handle(i))
    }

    /// The newest capture.
    #[must_use]
    pub fn newest(&self) -> Option<SlotRef> {
        self.pick(|e, b| e.capture > b.capture)
    }

    /// The oldest capture: the one a failure writes out (the session's trigger).
    #[must_use]
    pub fn oldest(&self) -> Option<SlotRef> {
        self.pick(|e, b| e.capture < b.capture)
    }

    /// The slot a handle names, if it is still this ring's capture.
    #[must_use]
    pub fn slot(&self, r: SlotRef) -> Option<&Slot> {
        let s = self.slots.get(usize::from(r.index))?;
        (s.valid && s.capture == r.capture && s.buf.place() == r.key).then_some(s)
    }

    /// The file [`Rewind::write`] would write of the capture `number` ([`Slot::capture`]), the ring as it was: for a host
    /// that keeps the newest of its own accord. `None` once it is evicted.
    #[must_use]
    pub fn file(&self, number: u64) -> Option<Vec<u8>> {
        let s = self.slots.iter().find(|s| s.valid && s.capture == number)?;
        Some(self.file_of(s))
    }

    /// The capture `s` as a snapshot file, its empty pages whole again.
    fn file_of(&self, s: &Slot) -> Vec<u8> {
        let info = SnapInfo {
            id: self.id,
            tick: s.tick,
            steps: s.step,
            payload_len: s.buf.len() as u64,
        };
        let mut out = Vec::with_capacity(HEADER_BYTES + s.buf.len());
        out.extend_from_slice(&header_v(self.version, &info, info.payload_len));
        s.buf.write_to(&mut out);
        out
    }

    /// Sets the D4SN version of the ring's files (2 by default) to the machine's, so a capture written out is the file
    /// the machine's snapshot would be.
    pub fn set_version(&mut self, version: u32) {
        self.version = version;
    }

    /// A capture as a snapshot file under the ring's identity; the caller writes it where `--rewind-out` says.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a handle that is not this ring's capture.
    pub fn write(&mut self, r: SlotRef) -> Result<Vec<u8>, VisitError> {
        let Some(s) = self.slot(r) else {
            return Err(VisitError {
                code: ResultCode::ErrInval,
                why: String::from("not a capture of this ring"),
            });
        };
        let out = self.file_of(s);
        self.slots[usize::from(r.index)].written = true;
        self.n_written += 1;
        Ok(out)
    }

    /// The report line, with the capture time the caller measured (0 if it did not).
    #[must_use]
    pub fn report(&self, take_ns: u64) -> String {
        let mut s = format!(
            "rewind    every {} steps, {}/{} slot(s)",
            self.interval,
            self.nvalid,
            self.nslots()
        );
        if let (Some(o), Some(n)) = (
            self.oldest().and_then(|r| self.slot(r)),
            self.newest().and_then(|r| self.slot(r)),
        ) {
            s.push_str(&format!(" holding steps {}..{}", o.step, n.step));
        }
        // "restored 0" keeps the recorded line's field: the ring restores nothing (the machine restores a written slot
        // as a file)
        s.push_str(&format!(
            " ({:.1} MB, peak {:.1} MB); taken {} in {:.0} ms, evicted {}, restored 0, refused {}, written {}",
            self.held as f64 / 1e6,
            self.held_peak as f64 / 1e6,
            self.n_taken,
            take_ns as f64 / 1e6,
            self.n_evicted,
            self.n_refused,
            self.n_written
        ));
        s
    }
}
