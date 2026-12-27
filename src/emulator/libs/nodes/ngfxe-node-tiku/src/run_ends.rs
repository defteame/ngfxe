// SPDX-License-Identifier: MPL-2.0

//! The DSPs' runs counted by how each ended, beside the device phases and the DSPs' samplings: the run report's
//! `dsp-runs` section, for the speed work. Counted since the node was built; not state (a load leaves them).
//!
//! A run ends ([`End`]):
//!
//! - in a run across steps (`crate::dsp_batch`), at the end of the step in which it met its first event: an access to a
//!   port, by the port's class ([`class`]); a write to memory another master sees; or another event (a fault, the rings'
//!   gate, the shared RAM past the firmware's reach, the NOR busy); or, with no event, at a step it could not cross;
//! - where nothing ended it before: at the quiet window's end (a device falls due), at the batch's bound or the NOR's
//!   next edge, at its step's end beside the other DSP running, at the last step of the MCU's lead
//!   (`crate::mcu_lead`), or in a step the machine runs (the MCU's, or one the batch leaves);
//! - at the core's `IDLE`, or at a stop.
//!
//! A port's class, from the census of a call's accesses: **F** the access moves only its own FIFO or frame and its own
//! vector request (`MFITXSR` written, `MFIRXSR` read, the codec's `UIFCTDB` read and `UIFCRDB` written); **N** it moves
//! nothing at once (a read; a latch written before a start); **L** it can move a line, a due or another model at once.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::node::TikuNode;

/// How a DSP's run ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    /// An access to a port of class F in the run's last step.
    PortF,
    /// ... of class N.
    PortN,
    /// ... of class L.
    PortL,
    /// A write to memory another master sees, in the run's last step.
    Shared,
    /// Another event in the run's last step: a fault, the rings' gate, the shared RAM past its reach, the NOR busy.
    Other,
    /// No event, but a step it could not cross: something waits at the step's end (a store's watch, code owed, a
    /// line or record).
    Uncrossed,
    /// The quiet window's end: a device falls due.
    Due,
    /// The batch's bound or the NOR's next edge.
    Horizon,
    /// The step's end, the other DSP running.
    Peer,
    /// The last step of the MCU's lead (`crate::mcu_lead`).
    Lead,
    /// The step's end in a step the machine runs: the MCU's, or one the batch leaves.
    #[default]
    Step,
    /// The core's `IDLE`.
    Idle,
    /// A stop or a breakpoint.
    Halt,
}

impl End {
    /// Every end, in the report's order.
    pub const ALL: [End; 13] = [
        End::PortF,
        End::PortN,
        End::PortL,
        End::Shared,
        End::Other,
        End::Uncrossed,
        End::Due,
        End::Horizon,
        End::Peer,
        End::Lead,
        End::Step,
        End::Idle,
        End::Halt,
    ];

    /// Its name in the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            End::PortF => "port F",
            End::PortN => "port N",
            End::PortL => "port L",
            End::Shared => "shared write",
            End::Other => "other event",
            End::Uncrossed => "uncrossed step",
            End::Due => "due",
            End::Horizon => "horizon",
            End::Peer => "peer awake",
            End::Lead => "MCU's lead",
            End::Step => "machine's step",
            End::Idle => "IDLE",
            End::Halt => "stop",
        }
    }

    /// A port class's index (F 0, N 1, L 2); 2 for any other end.
    #[must_use]
    pub const fn class_index(self) -> usize {
        match self {
            End::PortF => 0,
            End::PortN => 1,
            _ => 2,
        }
    }
}

/// The census's class of an access to DSP port `port`, a write where `write` ([`End::PortF`], [`End::PortN`] or
/// [`End::PortL`]; the module doc).
#[must_use]
pub const fn class(port: u16, write: bool) -> End {
    match (port, write) {
        // MFITXSR written, MFIRXSR read; the codec's UIFCTDB read and UIFCRDB written
        (0x4488, true) | (0x448A, false) | (0x421B, false) | (0x421C, true) => End::PortF,
        // MFIFSMIIDR read takes the FSMs' request
        (0x44A7, false) => End::PortL,
        (_, false) => End::PortN,
        // latches written before a start: the RHEA bridge's ICR, the coder's data and its RCR, the SCU's data words,
        // MFI's TX control, SIO-A's data, the FSMs' pointers and program, the TX offsets
        (
            0x0001 | 0x4181 | 0x4184 | 0x4382 | 0x4383 | 0x4384 | 0x4386 | 0x4388 | 0x4489 | 0x4491 | 0x4493 | 0x4494
            | 0x4495 | 0x449F | 0x44A0 | 0x44A1,
            true,
        ) => End::PortN,
        _ => End::PortL,
    }
}

/// The counts. Not state.
#[derive(Clone, Debug, Default)]
pub struct RunEnds {
    /// Each DSP's runs by how they ended, C-DSP first, in [`End::ALL`]'s order.
    pub runs: [[u64; End::ALL.len()]; 2],
    /// Each DSP's port accesses by class: F, N, L.
    pub ports: [[u64; 3]; 2],
    /// Each DSP's port accesses that were no event (`crate::quiet`), by class: F, N, L.
    pub quiet: [[u64; 3]; 2],
    /// The MCU's loads and stores that touched nothing (`crate::mcu_quiet`), by the row of their device:
    /// [`crate::mcu_quiet::ROWS`]'s order.
    pub mcu_quiet: [u64; crate::mcu_quiet::ROWS.len()],
    /// Each DSP's writes another master sees that touched nothing (`crate::quiet_writes`), C-DSP first, by the row of
    /// their memory: [`crate::quiet_writes::ROWS`]'s order.
    pub quiet_writes: [[u64; crate::quiet_writes::ROWS.len()]; 2],
    /// Each DSP's writes into the memory both DSPs reach, owed to the other's decoded code (`crate::dsp_bus`'s peer
    /// writes), C-DSP first.
    pub peer: [u64; 2],
    /// The ranges of those handed to each DSP that met a page of its decoded code, C-DSP's first.
    pub peer_met: [u64; 2],
    /// The device phases that ran: at a due (the quiet window ended), on a touched step before it, forced.
    pub phases: [u64; 3],
    /// The phases on a touched step, by what touched it first ([`TOUCHED_BY`]'s order).
    pub touched_by: [u64; 4],
    /// The phases by what they marked stale (`crate::marks`): both, the MCU's lines alone, the DSPs alone, nothing.
    pub marked: [u64; 4],
    /// The runner's grid points by their next phase (`crate::levers::GRID_WINDOW`): light (the window weighed again),
    /// full.
    pub grids: [u64; 2],
    /// The DSPs' samplings (both each time): after a DSP's run that touched its step, at a refresh with an input
    /// marked stale, in all.
    pub samplings: [u64; 3],
    /// The DSPs' records only following their cores, where nothing marked an input stale: after a run, at a refresh.
    pub follows: [u64; 2],
    /// What touched the step first since the last device phase ([`TOUCHED_BY`]'s index; 0 nothing yet).
    pub(crate) toucher: usize,
    /// What ends the run being made where no event does: set by the batch, a machine's step else.
    pub(crate) bound: End,
    /// The class of the run's first port access that was an event, or of its first write into the SDRAM that touched
    /// nothing (a shared write), with the DSP's event count before it.
    pub(crate) first: Option<(End, u64)>,
}

/// What touches a step, as [`RunEnds::touched_by`] counts the phases: a quiet port (none: the rule leaves the step as
/// it was), a port's access that is an event, a DSP's write another master sees (or another event of its run), the
/// MCU or the host.
pub const TOUCHED_BY: [&str; 4] = [
    "a quiet port",
    "a port that moved something",
    "a DSP's write another master sees",
    "the MCU or the host",
];
/// [`TOUCHED_BY`]'s index of a port's event.
pub const BY_PORT: usize = 1;
/// ... of a DSP's other touch.
pub const BY_DSP: usize = 2;
/// ... of the MCU's or the host's.
pub const BY_MCU: usize = 3;

impl RunEnds {
    /// Notes that `by` touched the step, unless something did before it since the last device phase.
    #[inline(always)]
    pub(crate) fn touch(&mut self, by: usize) {
        if self.toucher == 0 {
            self.toucher = by;
        }
    }

    /// Counts DSP `k`'s access to a port of class `c`; `event` when it is one, the DSP's event count `before` it.
    #[inline(always)]
    pub(crate) fn port(&mut self, k: usize, c: End, event: bool, before: u64) {
        self.ports[k & 1][c.class_index()] += 1;
        if !event {
            self.quiet[k & 1][c.class_index()] += 1;
        } else if self.first.is_none() {
            self.first = Some((c, before));
        }
    }

    /// `n` more quiet accesses of DSP `k` to ports of `c`'s class.
    pub(crate) fn quiet_ports(&mut self, k: usize, c: End, n: u64) {
        self.ports[k & 1][c.class_index()] += n;
        self.quiet[k & 1][c.class_index()] += n;
    }

    /// A device phase that ran: `forced`, else at a due where `due`, else on a touched step, by what touched it first
    /// (the MCU or the host where no DSP did). It takes the step's touched mark.
    #[inline(always)]
    pub(crate) fn phase(&mut self, forced: bool, due: bool) {
        if forced {
            self.phases[2] += 1;
        } else if due {
            self.phases[0] += 1;
        } else {
            self.phases[1] += 1;
            self.touched_by[if self.toucher == 0 { BY_MCU } else { self.toucher }] += 1;
        }
        self.toucher = 0;
    }

    /// A phase's stale marks: the MCU's lines where `mcu`, the DSPs where `dsps`.
    #[inline(always)]
    pub(crate) fn marked(&mut self, mcu: bool, dsps: bool) {
        self.marked[match (mcu, dsps) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        }] += 1;
    }

    /// The end of a run that met its first event: a port's access where that came first (its event count `start` at
    /// the run's start), else a write another master sees where the run `touched` the step, else another event.
    #[must_use]
    pub(crate) fn event_end(&self, start: u64, touched: bool) -> End {
        match self.first {
            Some((c, before)) if before == start => c,
            _ if touched => End::Shared,
            _ => End::Other,
        }
    }

    /// Counts DSP `k`'s run as ended by `e`, and leaves the next run's bound to a machine's step.
    #[inline(always)]
    pub(crate) fn ended(&mut self, k: usize, e: End) {
        self.runs[k & 1][e as usize] += 1;
        self.bound = End::Step;
        self.first = None;
    }

    /// The report's lines.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (k, who) in ["C-DSP", "A-DSP"].iter().enumerate() {
            let runs = &self.runs[k];
            let mut s = format!("dsp-runs  {who}: {} run(s):", runs.iter().sum::<u64>());
            for (i, e) in End::ALL.iter().enumerate() {
                s.push_str(&format!("{} {} {}", if i == 0 { "" } else { "," }, e.name(), runs[i]));
            }
            out.push(s);
        }
        for (k, who) in ["C-DSP", "A-DSP"].iter().enumerate() {
            let (p, q) = (&self.ports[k], &self.quiet[k]);
            out.push(format!(
                "dsp-runs  {who}'s port accesses: F {}, N {}, L {}; no event: F {}, N {}, L {}",
                p[0], p[1], p[2], q[0], q[1], q[2]
            ));
        }
        let mut s = String::from("dsp-runs  the MCU's device accesses that touched nothing:");
        for (i, ((name, _), n)) in crate::mcu_quiet::ROWS.iter().zip(self.mcu_quiet).enumerate() {
            s.push_str(&format!("{} {name} {n}", if i == 0 { "" } else { "," }));
        }
        out.push(s);
        for (who, n) in ["C-DSP", "A-DSP"].iter().zip(self.quiet_writes) {
            let mut s = format!("dsp-runs  {who}'s writes another master sees that touched nothing:");
            for (i, ((name, _), n)) in crate::quiet_writes::ROWS.iter().zip(n).enumerate() {
                s.push_str(&format!("{} {name} {n}", if i == 0 { "" } else { "," }));
            }
            out.push(s);
        }
        out.push(format!(
            "dsp-runs  the DSPs' writes into the memory both reach, owed to the other's decoded code: C-DSP {}, \
             A-DSP {}; handed over where they met a page of it: to the C-DSP {}, to the A-DSP {}",
            self.peer[0], self.peer[1], self.peer_met[0], self.peer_met[1]
        ));
        let mut s = format!(
            "dsp-runs  device phases: {} at a due, {} forced, {} on a touched step:",
            self.phases[0], self.phases[2], self.phases[1]
        );
        for (i, (by, n)) in TOUCHED_BY.iter().zip(self.touched_by).enumerate() {
            s.push_str(&format!("{} {by} {n}", if i == 0 { "" } else { "," }));
        }
        out.push(s);
        out.push(format!(
            "dsp-runs  the runner's grid points: their phase light {}, full {}",
            self.grids[0], self.grids[1]
        ));
        let [both, mcu, dsps, none] = self.marked;
        out.push(format!(
            "dsp-runs  the phases' stale marks: both {both}, the MCU's lines alone {mcu}, the DSPs alone {dsps}, \
             nothing {none}"
        ));
        let [run, stale, all] = self.samplings;
        out.push(format!(
            "dsp-runs  the DSPs' inputs sampled {all} time(s), both each time: after a run that touched its step {run}, at \
             a refresh with an input marked stale {stale}, elsewhere {}; their records only following the cores: after a \
             run {}, at a refresh {}",
            all - run - stale,
            self.follows[0],
            self.follows[1]
        ));
        out
    }
}

impl TikuNode {
    /// What ends DSP `k`'s run in the batch where no event does: the other DSP running, else the nearest of the quiet
    /// window's end, the batch's bound `until_step` and the NOR's next edge (`dsp_horizon`'s terms).
    pub(crate) fn note_bound(&mut self, peer: bool, until_step: u64) {
        let f = &mut *self.fab;
        f.ends.bound = if peer {
            End::Peer
        } else {
            let next = f.cx.now.saturating_add(1);
            let steady =
                f.d.nor
                    .nor
                    .next_edge(f.cx.now)
                    .map_or(u64::MAX, |e| e.saturating_sub(next));
            let bound = until_step.saturating_sub(f.cx.steps).min(steady);
            if f.quiet_until.saturating_sub(next) <= bound {
                End::Due
            } else {
                End::Horizon
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_census_classes() {
        assert_eq!(class(0x4488, true), End::PortF, "MFITXSR written");
        assert_eq!(class(0x4488, false), End::PortN, "MFITXSR read");
        assert_eq!(class(0x448A, false), End::PortF, "MFIRXSR read");
        assert_eq!(class(0x421B, false), End::PortF, "UIFCTDB read");
        assert_eq!(class(0x421C, true), End::PortF, "UIFCRDB written");
        assert_eq!(class(0x44A7, false), End::PortL, "MFIFSMIIDR read");
        assert_eq!(class(0x4072, false), End::PortN, "FTC read");
        assert_eq!(class(0x0001, true), End::PortN, "the RHEA bridge's ICR written");
        assert_eq!(class(0x4494, true), End::PortN, "MFITXPTR written");
        assert_eq!(class(0x44A6, true), End::PortL, "MFIFSMCR written");
        assert_eq!(class(0x4094, true), End::PortL, "IIDR9 written");
        assert_eq!(class(0x4381, true), End::PortL, "SCUAR written");
    }

    #[test]
    fn a_run_s_first_event_names_its_end() {
        let mut e = RunEnds::default();
        assert_eq!(e.event_end(5, false), End::Other);
        assert_eq!(e.event_end(5, true), End::Shared);
        e.port(0, End::PortF, false, 5);
        assert_eq!(e.first, None, "no event");
        e.port(0, End::PortL, true, 5);
        e.port(0, End::PortF, true, 6);
        assert_eq!(e.event_end(5, true), End::PortL, "the first");
        assert_eq!(e.event_end(4, false), End::Other, "an event before the port");
        e.ended(0, End::PortL);
        assert_eq!((e.first, e.bound, e.runs[0][2]), (None, End::Step, 1));
        assert_eq!((e.ports[0], e.quiet[0]), ([2, 0, 1], [1, 0, 0]));
    }

    #[test]
    fn a_touched_phase_is_counted_by_what_touched_its_step_first() {
        let mut e = RunEnds::default();
        e.touch(BY_PORT);
        e.touch(BY_DSP);
        e.phase(false, false);
        // nothing a DSP did: the MCU's or the host's
        e.phase(false, false);
        // at a due: no touched phase, the mark taken
        e.touch(BY_DSP);
        e.phase(false, true);
        assert_eq!((e.phases, e.touched_by, e.toucher), ([1, 2, 0], [0, 1, 0, 1], 0));
    }
}
