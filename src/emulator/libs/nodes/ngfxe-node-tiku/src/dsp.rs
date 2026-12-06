// SPDX-License-Identifier: MPL-2.0

//! The C-DSP and the A-DSP as agents 1 and 2: each a Lead3 core behind its gate
//! (`ngfxe_subsys_lead3::run::Lead3Agent`), run in item 16b to the step's end with the fabric's selector on it
//! ([`crate::dsp_bus`]). LLE mode only: without it the node runs as if both cores were held.
//!
//! The start \[C:run: 05.50 on this node\]: at each cold start the MCU clears the DSP's system-select bit, hands its
//! memory over (`DMIFCR1`), copies the vector record, boot block and descriptor through the DSP's window, sets its
//! flash window (`SCR`'s nibble), and releases it by writing `DMIFCR2` without hold bits. After both releases it sets
//! the DSPs' clock bits and the DSP PLL, then each system-select bit once the mailbox is ready. So a DSP is held while
//! its `DMIFCR2` carries a hold bit ([`ngfxe_ip_upp::dspmif::tiku`]), and by its rings' gate while its system-select
//! bit is clear (the subsystem's reading (a), as on the UPP). The die's reset holds it ([`hold_at_reset`]) and pulses
//! the core's reset.
//!
//! The clock is the DSP PLL's rate once locked, the untimed default before
//! ([`DspTiming::NONE`](ngfxe_subsys_lead3::instance::DspTiming::NONE)). The CTSI stops no Lead3 clock \[S: the UPP's
//! reading\]. BRAIN's `DSPCCR` bits are not taken as a gate \[U: the MCU sets bits 4 and 10 after both releases\].
//!
//! Interrupt routes ([`ROUTES`]): a CTSI source pending and unmasked on a DSP's side (`ngfxe_ip_upp::ctsi::tiku`)
//! reaches the Lead3 vector whose handler serves it \[C:fw\]:
//!
//! - bank 9 (`CTSIIIDR9`) at vector 14 on both: the C-DSP's OS interrupt `0x0C` (handler `0x022A2B`, bits 9, 8, 6 and
//!   7) and the A-DSP's `0x17` (handler `0x02357B`, bits 2, 4, 1, 0 and 8);
//! - on the A-DSP, bank 2 at vector 12 (`0x022DB6` reads `CTSIIIDR2`), and bank 5 bit 5, `HW_AudioInt`, at vector 4
//!   (`0x024868` acknowledges it and reads `UIFCSTR`, as the UPP's handler does).
//!
//! A request no route carries reaches no vector (known-limitations row `ngfxe-node-tiku::dsp-routes`).

use alloc::boxed::Box;
use alloc::format;

use ngfxe_cpu_c55x::Config;
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::lle;
use ngfxe_emu_core::{IrqInputs, RunExit, Stream, Time};
use ngfxe_ip_upp::dspmif::tiku::{held, hold_at_reset};
use ngfxe_subsys_lead3::agent::Inputs;
use ngfxe_subsys_lead3::instance::{PROGRAM_SPACE, RingsGate};
use ngfxe_subsys_lead3::routes::{self, Route};
use ngfxe_subsys_lead3::run::{DspObserver, Lead3Agent, observe, or_default_clock};

use crate::dsp_bus::RINGS_BIT;
use crate::fabric::{Fab, ticks};
use crate::node::TikuNode;

/// The DSPs' known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // both cores, held in reset without LLE mode (feature `dsp-lle`)
    Fidelity {
        device: "dsps-held",
        rung: Rung::L0,
        target: Rung::L2,
    },
    // interrupt routes: only those read are wired (`ROUTES`)
    Fidelity {
        device: "dsp-routes",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// The two DSPs' agents, C-DSP first.
pub type Agents = [Lead3Agent<Fab>; 2];

/// The master clock, Hz: a DSP's clock domain is a ratio of it.
const MASTER_HZ: u64 = crate::TIME_BASE.master_hz();

/// Each DSP's routes, C-DSP first; a group is a CTSI bank, counted from 0.
pub const ROUTES: [&[Route]; 2] = [
    &[Route {
        group: 8,
        bits: 0xFFFF,
        vector: 14,
        sources: "CTSIIIDR9 (the OS's interrupt 0x0C)",
    }],
    &[
        Route {
            group: 8,
            bits: 0xFFFF,
            vector: 14,
            sources: "CTSIIIDR9 (the OS's interrupt 0x17)",
        },
        Route {
            group: 1,
            bits: 0xFFFF,
            vector: 12,
            sources: "CTSIIIDR2",
        },
        Route {
            group: 4,
            bits: 0x0020,
            vector: 4,
            sources: "HW_AudioInt (CTSIIIDR5 bit 5)",
        },
        Route {
            group: 5,
            bits: 0xC000,
            vector: 5,
            sources: "CTSIIIDR6 bits 14, 15",
        },
    ],
];

/// DSP `k`'s interrupt lines: the CTSI requests pending and unmasked on its side that a route carries ([`ROUTES`],
/// `ngfxe_subsys_lead3::routes::lines`).
#[must_use]
pub fn lines(c: &ngfxe_ip_upp::ctsi::tiku::TikuCtsi, k: usize) -> IrqInputs {
    let masks = if k == 0 { &c.part.cdsp_mask } else { &c.part.adsp_mask };
    routes::lines(
        ROUTES[k],
        |g| c.pending_word(g) & !masks.get(g).copied().unwrap_or(0xFFFF),
        ngfxe_cpu_c55x::int_line,
    )
}

/// The two agents at power-on, each core in its hardware-reset state and held; `None` without LLE mode.
pub(crate) fn agents() -> Option<lle::LlePart<Agents>> {
    if !lle::DSP_LLE {
        return None;
    }
    lle::part([Lead3Agent::new(Config::lead3()), Lead3Agent::new(Config::lead3())])
}

impl TikuNode {
    /// Samples each DSP's inputs at the node's time (hold, rings' gate, reset pulses, power, clock) and updates its
    /// `AgentInfo`: gate, clock domain, local time (the core's while it runs, else the node's).
    pub(crate) fn sample_dsps(&mut self) {
        let on = self.on;
        let Some(ag) = self.dsps.as_deref_mut() else {
            return;
        };
        let f = &*self.fab;
        let t = Time(ticks(f.cx.now));
        let pll = &f.d.pll[0];
        let sssr = f.d.ctsi.ctsi.system_select();
        for (k, a) in ag.iter_mut().enumerate() {
            // the DSP PLL's rate at its rated lock, else the core's default
            let inputs = (
                false,
                pll.locked,
                pll.pllcr,
                pll.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
            );
            let clock = a.clock(inputs, || or_default_clock(pll.dsp_domain(MASTER_HZ)));
            a.apply_clock(clock);
            // the rings' gate reads the DSP's system-select bit as the subsystem's bit 0
            let rings = (sssr >> RINGS_BIT[k]) & 1;
            let d = &f.dsps[k];
            if rings != 0 {
                a.rings_ready_at.get_or_insert(f.cx.steps);
            }
            let i = Inputs {
                hold: held(&f.d.dspmif[k]) || d.rings_hold(rings),
                resets: a.agent.resets_seen(),
                clock_stopped: false,
                powered: on,
                lines: lines(&f.d.ctsi, k),
                bus_held: d.rings_stall(rings),
            };
            a.agent.sample(&i, t);
            if a.agent.stats().releases != 0 {
                a.released_at.get_or_insert(f.cx.steps);
            }
            a.follow(&mut self.agents[1 + k], t);
        }
    }

    /// The die's reset for the DSPs: pulses each core's hardware reset (dropping its pre-decoded code) and holds it at
    /// its interface.
    pub(crate) fn reset_dsps(&mut self) {
        for m in &mut self.fab.d.dspmif {
            hold_at_reset(m);
        }
        let Some(ag) = self.dsps.as_deref_mut() else {
            return;
        };
        let t = Time(ticks(self.fab.cx.now));
        for a in ag.iter_mut() {
            let i = Inputs {
                hold: true,
                resets: a.agent.resets_seen().wrapping_add(1),
                clock_stopped: false,
                powered: self.on,
                lines: IrqInputs::NONE,
                bus_held: false,
            };
            a.agent.sample(&i, t);
            a.agent.core_mut().flush_code();
        }
    }

    /// Item 16b for DSP `k`: runs its core to `limit` under the fabric's selector, drains the device effects, and
    /// resamples the DSPs if a device was touched. [`RunExit::Gated`] without an agent or with its gate closed; a
    /// core's stop ends the run at the step's tail.
    pub(crate) fn run_dsp(&mut self, k: usize, limit: Time) -> RunExit {
        let (Some(ag), f) = (self.dsps.as_deref_mut(), &mut *self.fab) else {
            return RunExit::Gated;
        };
        let a = &mut ag[k];
        if !a.agent.gate().is_open() {
            return RunExit::Gated;
        }
        f.sync_flash();
        // mailbox cursors before the run (`crate::mail`)
        let m = crate::mail::MAIL[k];
        let api = if k == 0 { f.ids.api_c } else { f.ids.api_a };
        let cur = |f: &Fab, c| crate::mail::cursor(f.stores.bytes(api), m.cursors, c);
        let (head, took) = (cur(f, crate::mail::HEAD), cur(f, crate::mail::TOOK));
        f.running = 1 + k as u8;
        f.d.running = f.running;
        let exit = loop {
            if f.dsps[k].code_owed() {
                let agent = &mut a.agent;
                f.dsps[k].dsp_code.take(PROGRAM_SPACE, |r| agent.invalidate_code(r));
            }
            let e = a.agent.run(f, limit);
            if let Some(o) = a.observer.as_deref_mut() {
                observe(o, &a.agent, f, e);
            }
            match e {
                RunExit::Yield if a.agent.local() < limit && f.stop.is_none() => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        f.running = 0;
        f.d.running = 0;
        // one mail-line edge per run that posted or took (`crate::mail`)
        let posted = cur(f, crate::mail::HEAD);
        if posted != head && posted < m.rings.1 && posted != cur(f, crate::mail::TAIL) {
            let _ = f.d.ctsi.raise_at(m.d2m.0, m.d2m.1);
            f.d.mail[k].n_d2m += 1;
            f.lines_stale = true;
        }
        let taken = cur(f, crate::mail::TOOK);
        if taken != took && taken < m.rings.0 {
            let _ = f.d.ctsi.raise_at(m.m2d.0, m.m2d.1);
            f.d.mail[k].n_m2d += 1;
            f.lines_stale = true;
        }
        match exit {
            RunExit::Gated => a.note_gated(f.cx.steps),
            RunExit::Stop => {
                let pc = a.agent.core().regs().pc;
                let text = a.take_stop_text();
                let who = crate::AGENTS[1 + k];
                let r = a.agent.core().regs();
                f.cx.fx.print(
                    Stream::Stderr,
                    format_args!(
                        "lead3     {who} STOP at step {} (pc 0x{pc:06X}): {text}\n          ar {:04X?} mdp05 \
                         {:02X} mdp67 {:02X} t {:04X?} sp {:04X} csr {:04X} rptc {:04X} brc {:04X?} st {:04X?}",
                        f.cx.steps, r.ar, r.mdp05, r.mdp67, r.t, r.sp, r.csr, r.rptc, r.brc, r.st
                    ),
                );
                if f.stop.is_none() {
                    f.stop = Some(format!("the {who} stopped at pc 0x{pc:06X}: {text}"));
                }
                a.last_stop = Some(text);
            }
            _ => {}
        }
        f.drain();
        f.take_trace();
        if f.cx.fx.touched() {
            self.sample_dsps();
        } else {
            self.follow_dsp(k);
        }
        exit
    }

    /// Updates DSP `k`'s `AgentInfo` from its core without sampling (an untouched run moved no input).
    fn follow_dsp(&mut self, k: usize) {
        let Some(a) = self.dsps.as_deref().and_then(|ag| ag.get(k)) else {
            return;
        };
        let t = Time(ticks(self.fab.cx.now));
        let info = &mut self.agents[1 + k];
        info.domain.gate = a.agent.gate();
        info.local = if info.domain.gate.is_open() { a.agent.local() } else { t };
    }

    /// The two agents (for tests).
    #[must_use]
    pub fn dsp_agents(&self) -> Option<&Agents> {
        self.dsps.as_deref()
    }

    /// Sets DSP `k`'s step observer between steps (`None` removes it), returning the previous one. While one is set,
    /// the DSP's bus yields after every step and keeps the step's data and I/O accesses for it. Outside LLE mode it
    /// returns `o`.
    pub fn observe_dsp(
        &mut self,
        k: usize,
        o: Option<Box<dyn DspObserver<Fab> + Send>>,
    ) -> Option<Box<dyn DspObserver<Fab> + Send>> {
        let Some(a) = self.dsps.as_deref_mut().and_then(|ag| ag.get_mut(k)) else {
            return o;
        };
        self.fab.dsps[k].steps = o.is_some().then(alloc::vec::Vec::new);
        core::mem::replace(&mut a.observer, o)
    }

    /// Sets both DSPs' rings' gate to `g` (for tests, before a run).
    pub fn set_rings_gate(&mut self, g: RingsGate) {
        for d in self.fab.dsps.iter_mut() {
            d.rings = g;
        }
        self.sample_dsps();
    }
}
