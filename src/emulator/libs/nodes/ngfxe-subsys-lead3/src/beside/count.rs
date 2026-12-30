// SPDX-License-Identifier: MPL-2.0

//! What the DSP on a core of its own did, counted, and the report's line of it.

use alloc::format;
use alloc::string::String;

use super::{Beside, Near};
use crate::ahead::{Kind, Rec};
use crate::peer::Peer;

/// What the DSP on a core of its own did, for the report.
#[derive(Copy, Clone, Debug, Default)]
pub struct TwoCoresStats {
    /// Times it went out.
    pub outs: u64,
    /// Times it came home: asked for (a save, a switch), then the second node's own reasons (code it does not hold, a
    /// read of the flash, a port it does not hold, an access refused), an input of the machine's, the MCU at its large
    /// RAM, a stop, nothing for it to do, neither side moving, a computer with no core to spare, its core gone.
    pub homes: [u64; 12],
    /// The points of its the second node had put by when it was lost with its core.
    pub held: u64,
    /// Set-backs: a value read of a port, of the API RAM, of the SDRAM, lines given, lines that never came; then forced:
    /// after a read, at a step's top, after the run in a step; then a frame heard otherwise, the power chip's converters
    /// switched, a block the MCU wrote, another sound at the microphone.
    pub backs: [u64; 12],
    /// Steps of the machine's that were the DSP's too: its accesses there performed in their step.
    pub slots: u64,
    /// The accesses performed, late ones among them.
    pub accesses: u64,
    /// Times the second node was told what a live microphone has queued while the DSP was out.
    pub ears: u64,
    /// Those that needed their step: ports read, ports written, source words read and masks written, the MDI's cursors
    /// written, the API RAM read where the MCU wrote, the SDRAM read, the SDRAM written.
    pub eager: [u64; 7],
    /// Times accesses that had waited were performed together.
    pub batches: u64,
    /// Accesses performed late whose value or effect was not the one the DSP had: none, or the rule is wrong.
    pub late: u64,
    /// Steps it was out.
    pub steps_out: u64,
    /// Instructions of its there, and at home, by the core's own count.
    pub insns: [u64; 2],
    /// Steps at home between two device phases that both found its core in its own `IDLE`, and that both found it held.
    pub shut: [u64; 2],
    /// Blocks the phone had kept from earlier sessions that its translator out there was told of, and those made out there
    /// that came home, for the phone to keep.
    pub blocks: [u64; 2],
    /// The most places its translator out there had taken at once, and the times it began anew for them, as it last came
    /// home.
    pub places: [u64; 2],
}

/// What made a port's access no quiet one, for the report: its marks moved, a line's words lowered, its due and the
/// quiet window's end, something left pending.
#[derive(Copy, Clone, Debug)]
pub struct Loud {
    /// Its block's marks moved, or a line's word was lowered.
    pub moved: bool,
    /// Its block's due after it.
    pub due: u64,
    /// The quiet window's end.
    pub until: u64,
    /// It left something for the step's end.
    pub pending: bool,
}

/// Accesses to one place that came out otherwise late: how many, the first, the step that was performed at, the value
/// there and what was no longer quiet.
pub(super) struct Late {
    pub(super) n: u64,
    pub(super) first: Rec,
    pub(super) at: u64,
    pub(super) value: u64,
    pub(super) loud: Option<Loud>,
}

/// Set-backs for one place's sake: how many, the first and the last with the machine's value and the one the DSP had.
pub(super) struct Differs {
    pub(super) n: u64,
    pub(super) kind: Kind,
    pub(super) at: u32,
    /// The step, the pc, the machine's value, the DSP's.
    pub(super) first: (u64, u32, u64, u64),
    pub(super) last: (u64, u32, u64, u64),
}

impl<F: Near> Beside<F> {
    /// The DSP is set back in step `step` for `kind` at `at`: the machine has `is`, the DSP had `had`.
    pub(super) fn count_differs(&mut self, (step, pc): (u64, u32), kind: Kind, at: u32, is: u64, had: u64) {
        let one = (step, pc, is, had);
        if let Some(d) = self.differs.iter_mut().find(|d| (d.kind, d.at) == (kind, at)) {
            d.n += 1;
            d.last = one;
        } else if self.differs.len() < 64 {
            self.differs.push(Differs {
                n: 1,
                kind,
                at,
                first: one,
                last: one,
            });
        }
    }

    /// Record `r`, performed at step `at` with value `value`, came out otherwise late.
    pub(super) fn count_late(&mut self, r: &Rec, at: u64, value: u64) {
        self.count.late += 1;
        let known = self
            .late
            .iter()
            .position(|l| (l.first.kind, l.first.at) == (r.kind, r.at));
        if let Some(l) = known.and_then(|k| self.late.get_mut(k)) {
            l.n += 1;
        } else if self.late.len() < 64 {
            self.late.push(Late {
                n: 1,
                first: *r,
                at,
                value,
                loud: self.loud,
            });
        }
    }

    /// The report's line, with its counts `c` ([`super::NearNode::beside_stats`]).
    pub(super) fn report(&self, c: &TwoCoresStats) -> String {
        let w = self.peer.as_ref().map(Peer::report).unwrap_or_default();
        let late: String = self
            .late
            .iter()
            .map(|l| {
                let r = l.first;
                let loud = l.loud.map(|q| {
                    let (moved, pending) = (
                        if q.moved { ", marks moved" } else { "" },
                        if q.pending { ", pending" } else { "" },
                    );
                    format!(", no quiet one: due {}, quiet to {}{moved}{pending}", q.due, q.until)
                });
                format!(
                    "\n  late {} at {:#X}: {}, first of step {} done at {}, pc {:#X}, {:#X} for {:#X}{}",
                    match r.kind {
                        Kind::PortRead => "read of port",
                        Kind::PortWrite => "write to port",
                        Kind::Read => "read",
                        _ => "write",
                    },
                    r.at,
                    l.n,
                    r.step,
                    l.at,
                    r.pc,
                    l.value,
                    r.value,
                    loud.unwrap_or_default()
                )
            })
            .collect();
        let differs: String = self
            .differs
            .iter()
            .map(|d| {
                let one = |(step, pc, is, had): (u64, u32, u64, u64)| {
                    format!("step {step} pc {pc:#X}, {is:#X} where it had {had:#X}")
                };
                format!(
                    "\n  set back {} time(s) by {} {:#X}: first {}, last {}",
                    d.n,
                    match d.kind {
                        Kind::PortRead => "port",
                        Kind::Read => "word",
                        Kind::Lines => "lines",
                        _ => "other",
                    },
                    d.at,
                    one(d.first),
                    one(d.last)
                )
            })
            .collect();
        format!(
            "two-cores out {} time(s), {} steps; instructions there {}, at home {}; at home asleep {}, held {}; {} slots, \
             {} accesses, {} batches, late {}, live sound {}; in their step: port {} {} \
             pending {} cursor {} api {} sdram {} {}; homes: asked {} fetch {} flash {} port {} access {} input {} window \
             {} stop {} idle {} still {} busy {} lost {}, with {} point(s) put by; backs: port {} api {} sdram {} line {} no line {}, forced: read {} top {} tail {}, air {} \
             audio {} block {} microphone {}; its translator {} place(s) at most, anew {} time(s), told of {} block(s), {} made there came home; {w}{differs}{late}",
            c.outs,
            c.steps_out,
            c.insns[0],
            c.insns[1],
            c.shut[0],
            c.shut[1],
            c.slots,
            c.accesses,
            c.batches,
            c.late,
            c.ears,
            c.eager[0],
            c.eager[1],
            c.eager[2],
            c.eager[3],
            c.eager[4],
            c.eager[5],
            c.eager[6],
            c.homes[0],
            c.homes[1],
            c.homes[2],
            c.homes[3],
            c.homes[4],
            c.homes[5],
            c.homes[6],
            c.homes[7],
            c.homes[8],
            c.homes[9],
            c.homes[10],
            c.homes[11],
            c.held,
            c.backs[0],
            c.backs[1],
            c.backs[2],
            c.backs[3],
            c.backs[4],
            c.backs[5],
            c.backs[6],
            c.backs[7],
            c.backs[8],
            c.backs[9],
            c.backs[10],
            c.backs[11],
            c.places[0],
            c.places[1],
            c.blocks[0],
            c.blocks[1]
        )
    }
}
