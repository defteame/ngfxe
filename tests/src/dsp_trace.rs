// SPDX-License-Identifier: MPL-2.0

//! The DSP of an LLE machine traced step by step in LSD1 (`docs/formats/lsd1.md`), as
//! `ngfxe_cpu_c55x::trace::Tracer` traces a core on the bare harness.
//!
//! The traced core is agent 1, the Lead3 on the one fabric, beside the MCU's unmodified boot. [`MachineTracer`] writes
//! each step's record through the same `trace::record_step` as `Tracer::step`, reading the program window without
//! counting.
//!
//! The trace holds firmware bytes, so it stays private: kept in memory, hashed, never written into the tree.

use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_assembly::Assembled;
use ngfxe_cpu_c55x::Lead3;
use ngfxe_cpu_c55x::trace::{
    Access, Header, Kind, NREGS, Outcome, encode_end, encode_header, encode_record, id, record_step,
};
use ngfxe_emu_machine::RunStop;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::lle::one_fabric::{DspAccess, DspAccessKind};
use ngfxe_node_upp::lle::{DspObserver, DspStep};

use crate::rig::Rig;
/// The machine's UPP node and a quiet runner, from the rig.
pub use crate::rig::{runner, upp};

/// When the tracer stops recording.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Until {
    /// At the core's first `IDLE` that gates it (`main`'s first idle), that step recorded.
    FirstIdle,
    /// At the first step after the MFI's receive path has opened its first RX window: the boot, the device sync and the
    /// power-on dialogue recorded.
    FirstRxWindow,
    /// After this many records.
    Records(u64),
}

/// What the tracer has written, shared with the trial (the observer is the machine's while it runs).
#[derive(Debug, Default)]
pub struct Traced {
    /// The trace's bytes (the header, the records; the trailer once [`finish`]ed).
    pub bytes: Vec<u8>,
    /// Records written.
    pub records: u64,
    /// Steps by outcome: ran, idle, stalled, stopped.
    pub steps: [u64; 4],
    /// The recording ended ([`Until`] reached).
    pub done: bool,
    /// The machine's step at the first record and at the last.
    pub span: Option<(u64, u64)>,
    /// The core's instructions retired at the last record.
    pub instret: u64,
}

/// The LSD1 writer over the machine's DSP core.
pub struct MachineTracer {
    out: Arc<Mutex<Traced>>,
    prev: [u64; NREGS],
    until: Until,
}

fn kind(k: DspAccessKind) -> Kind {
    match k {
        DspAccessKind::DataRead => Kind::DataRead,
        DspAccessKind::DataWrite => Kind::DataWrite,
        DspAccessKind::IoRead => Kind::IoRead,
        DspAccessKind::IoWrite => Kind::IoWrite,
    }
}

impl MachineTracer {
    /// A trace labelled `label` (public text) from `core`'s state now, recording until `until`; what it writes goes to
    /// the returned handle too.
    pub fn new(label: &str, core: &Lead3<Fab>, until: Until) -> (MachineTracer, Arc<Mutex<Traced>>) {
        let header = Header::of(label, core);
        let out = Arc::new(Mutex::new(Traced {
            bytes: encode_header(&header),
            ..Traced::default()
        }));
        (
            MachineTracer {
                out: Arc::clone(&out),
                prev: header.regs,
                until,
            },
            out,
        )
    }
}

impl DspObserver<Fab> for MachineTracer {
    fn step(&mut self, core: &Lead3<Fab>, fab: &Fab, accesses: &[DspAccess], how: DspStep) {
        let mut t = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        if t.done {
            return;
        }
        // the vector pointers before the step, as the last record left them (once the DSP is released, only a step
        // changes them)
        let (ivpd, ivph) = (
            self.prev[usize::from(id::IVPD)] as u16,
            self.prev[usize::from(id::IVPH)] as u16,
        );
        let outcome = match how {
            DspStep::Ran => Outcome::Ran,
            DspStep::Idle | DspStep::Stalled => Outcome::Idle,
            DspStep::Stopped => Outcome::Stopped,
        };
        let accesses = accesses
            .iter()
            .map(|a| Access {
                kind: kind(a.kind),
                addr: a.addr,
                value: a.value,
            })
            .collect();
        let rec = record_step(core, outcome, accesses, (ivpd, ivph), &mut self.prev, |at, buf| {
            let _ = fab.dsp_peek_program(at, buf);
        });
        encode_record(&mut t.bytes, &rec);
        t.records += 1;
        let k = match how {
            DspStep::Ran => 0,
            DspStep::Idle => 1,
            DspStep::Stalled => 2,
            DspStep::Stopped => 3,
        };
        t.steps[k] += 1;
        let step = fab.ctx().steps;
        t.span = Some(t.span.map_or((step, step), |(s, _)| (s, step)));
        t.instret = core.instret();
        t.done = match self.until {
            Until::FirstIdle => how == DspStep::Idle,
            Until::FirstRxWindow => fab.devs().lle().is_some_and(|l| l.mfi.rx.windows != 0),
            Until::Records(n) => t.records >= n,
        } || how == DspStep::Stopped;
    }
}

/// Ends a trace: its bytes with the trailer.
pub fn finish(t: &Mutex<Traced>) -> Vec<u8> {
    let mut g = t.lock().unwrap_or_else(PoisonError::into_inner);
    let mut b = core::mem::take(&mut g.bytes);
    encode_end(&mut b, g.records);
    b
}

/// `ngfxe run --dsp lle --net off --wdt-permissive` on the die (`Rig::lle`).
pub fn machine(image: &[u8]) -> Result<Box<Assembled>, String> {
    Rig::lle().machine(image).map_err(|e| e.to_string())
}

/// What a traced boot came to.
pub struct TracedBoot {
    /// The trace (private: in memory only).
    pub trace: Vec<u8>,
    /// Records written.
    pub records: u64,
    /// Steps by outcome: ran, idle, stalled, stopped.
    pub steps: [u64; 4],
    /// The machine's steps of the first and last records.
    pub span: Option<(u64, u64)>,
    /// The core's instructions retired at the last record.
    pub instret: u64,
    /// Whether the recording reached its end ([`Until`]).
    pub done: bool,
    /// How the machine's run ended.
    pub stop: RunStop,
    /// The machine where the run left it, its observer removed.
    pub machine: Box<Assembled>,
}

/// Runs the LLE machine on `image` from power-on with agent 1 traced from its first step until `until`, in chunks of
/// `chunk` steps to `budget` or the recording's end.
pub fn traced_boot(label: &str, image: &[u8], until: Until, chunk: u64, budget: u64) -> Result<TracedBoot, String> {
    let mut a = machine(image)?;
    let (tracer, out) = {
        let n = upp(&mut a);
        let core = n.lle().ok_or("no agent 1")?.agent.core();
        MachineTracer::new(label, core, until)
    };
    let _ = upp(&mut a).observe_dsp(Some(Box::new(tracer)));
    let mut r = runner();
    let mut at = 0;
    let stop = loop {
        at += chunk;
        let s = a.machine.run(&mut r, at.min(budget));
        let done = out.lock().unwrap_or_else(PoisonError::into_inner).done;
        if done || !matches!(s, RunStop::Reached) || at >= budget {
            break s;
        }
    };
    let _ = upp(&mut a).observe_dsp(None);
    let (records, steps, span, instret, done) = {
        let g = out.lock().unwrap_or_else(PoisonError::into_inner);
        (g.records, g.steps, g.span, g.instret, g.done)
    };
    Ok(TracedBoot {
        trace: finish(&out),
        records,
        steps,
        span,
        instret,
        done,
        stop,
        machine: a,
    })
}
