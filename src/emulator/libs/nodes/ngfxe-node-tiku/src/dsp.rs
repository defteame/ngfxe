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
//! - on the C-DSP, the radio's sources at the UPP's vectors: banks 5 to 7 as the UPP's DSP routes carry them
//!   (vector 9 reads `CTSIIIDR5`, 7 and 13 `CTSIIIDR6`, 15 acknowledges `CTSIIIDR6` bit 7, 10 enters the OS's
//!   interrupt `0x0E`, 05.50's handlers at `0x021748`, `0x022C0B`, `0x022C76`, `0x022029`), and MFI's requests on
//!   their own lines to vectors 2 and 3 (`0x020BEA`, `0x02192C`, which read no `IIDR`);
//! - on the A-DSP, bank 2 at vector 12 (`0x022DB6` reads `CTSIIIDR2`), bank 5 bit 5, `HW_AudioInt`, at vector 4
//!   (`0x024868` acknowledges it and reads `UIFCSTR`, as the UPP's handler does), bank 5 bit 15, its transfer block's
//!   end, at vector 6 (`0x023663` reads the block's `DONE` and acknowledges the bit, `crate::xfer`), and bank 5 bits
//!   8–11, the sleep controller's and the timing engine's, at vector 9 as on the UPP (the OS's interrupt `0x1E`; the
//!   A-DSP's deep idle unmasks bits 8, 10 and 11 to wake on them, `0x80ED9D`).
//!
//! `HW_AudioInt` asks at each codec frame's end, whether or not the A-DSP has served the last frame. The CTSI's pending
//! bit is a level and cannot say so, and the Lead3 takes edges, so its line carries a strobe that moves with every
//! frame while the request waits ([`lines`]). 05.50 needs it: its voice port's start, beside the running codec, sets
//! `IFR0`'s bit 5 with `OR #20h, mmap(@IFR0)` (`0x808D82`), which writes back and so clears every flag that waits there
//! (SPRU371F §2.8.2) \[C:doc\]. Where a codec frame's was among them, no later frame made an edge: the A-DSP's audio
//! stood still, the MCU waited in vain for the next ringing tone's start, and its software reset the phone \[C:run: a
//! headset's sound link taken at step 3,167.8 M\]. With the strobe one frame of 125 µs is lost. That the die asks once a
//! frame is read from this start and from the handler of bank 9 (`0x02357B`), which serves each source once and does
//! not look again \[S\].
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
use ngfxe_subsys_lead3::instance::{Ahead, RingsGate};
use ngfxe_subsys_lead3::routes::{self, Route};
use ngfxe_subsys_lead3::run::{DspObserver, Lead3Agent, observe, or_default_clock};

use crate::dsp_bus::RINGS_BIT;
use crate::fabric::{Fab, TPS, ticks};
use crate::node::TikuNode;
use crate::run_ends::End;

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

/// The A-DSP's vector of the codec interface's frames (`HW_AudioInt`).
const CODEC_VECTOR: u8 = 4;

/// The two DSPs' agents, C-DSP first.
pub type Agents = [Lead3Agent<Fab>; 2];

/// The master clock, Hz: a DSP's clock domain is a ratio of it.
const MASTER_HZ: u64 = crate::TIME_BASE.master_hz();

/// Each DSP's routes, C-DSP first; a group is a CTSI bank, counted from 0.
pub const ROUTES: [&[Route]; 2] = [
    &[
        Route {
            group: 8,
            bits: 0xFFFF,
            vector: 14,
            sources: "CTSIIIDR9 (the OS's interrupt 0x0C)",
        },
        Route {
            group: 4,
            bits: 0x0F00,
            vector: 9,
            sources: "HW_SleepInt, HW_DSPRegEventTimeInt, HW_LatchTimingInt, HW_LoadTimingInt (CTSIIIDR5 bits 8-11)",
        },
        Route {
            group: 5,
            bits: 0x001C,
            vector: 7,
            sources: "HW_MFITxFSMInt, HW_MFIRxFSMInt, HW_TxRampInt (CTSIIIDR6 bits 2-4)",
        },
        Route {
            group: 5,
            bits: 0x3003,
            vector: 13,
            sources: "HW_CoderInt, a DSP-only source, HW_CDViterbiDecoderInt, HW_RFBusAccessCompleteInt (CTSIIIDR6 bits \
                      0, 1, 12, 13)",
        },
        Route {
            group: 5,
            bits: 0x0180,
            vector: 15,
            sources: "HW_STIRxDInt, HW_STIBlockTInt (CTSIIIDR6 bits 7, 8)",
        },
        Route {
            group: 6,
            bits: 0x37FF,
            vector: 10,
            sources: "HW_GenFTCInt0..8, HW_FrameCounterInt, HW_FTCInt, HW_CDMiscInt, HW_FC2Int (CTSIIIDR7; the OS's \
                      interrupt 0x0E)",
        },
    ],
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
            vector: CODEC_VECTOR,
            sources: "HW_AudioInt (CTSIIIDR5 bit 5)",
        },
        Route {
            group: 4,
            bits: 0x8000,
            vector: 6,
            sources: "the A-DSP's transfer block's end (CTSIIIDR5 bit 15)",
        },
        Route {
            group: 5,
            bits: 0xC000,
            vector: 5,
            sources: "CTSIIIDR6 bits 14, 15",
        },
        Route {
            group: 4,
            bits: 0x0F00,
            vector: 9,
            sources: "HW_SleepInt, HW_DSPRegEventTimeInt, HW_LatchTimingInt, HW_LoadTimingInt (CTSIIIDR5 bits 8-11; \
                      the OS's interrupt 0x1E)",
        },
    ],
];

/// DSP `k`'s interrupt lines: the CTSI requests pending and unmasked on its side that a route carries ([`ROUTES`],
/// `ngfxe_subsys_lead3::routes::lines`), and on the C-DSP MFI's receive and transmit requests on their own lines
/// ([`crate::wiring::MFI_RX_VECTOR`], [`crate::wiring::MFI_TX_VECTOR`]). While a codec frame's request waits for the
/// A-DSP, its line's strobe moves with each frame that ends: each is a request of its own (`ngfxe_cpu_c55x::strobe`).
#[must_use]
pub fn lines(d: &crate::devs::Devs, k: usize) -> IrqInputs {
    let c = &d.ctsi;
    let masks = if k == 0 { &c.part.cdsp_mask } else { &c.part.adsp_mask };
    let mut lines = routes::lines(
        ROUTES[k],
        |g| c.pending_word(g) & !masks.get(g).copied().unwrap_or(0xFFFF),
        ngfxe_cpu_c55x::int_line,
    );
    if k == 0 {
        for (on, vector) in [
            (d.mfi.rx_request(), crate::wiring::MFI_RX_VECTOR),
            (d.mfi.tx_request(), crate::wiring::MFI_TX_VECTOR),
        ] {
            if on && let Some(v) = ngfxe_cpu_c55x::int_line(vector) {
                lines.set(v, true);
            }
        }
    } else if d.codec.frames & 1 != 0
        && let Some(v) = ngfxe_cpu_c55x::int_line(CODEC_VECTOR)
        && lines.any(v)
    {
        lines.set(ngfxe_cpu_c55x::strobe(v), true);
    }
    lines
}

/// The two agents at power-on, each core in its hardware-reset state and held; `None` without LLE mode.
pub(crate) fn agents() -> Option<lle::LlePart<Agents>> {
    if !lle::DSP_LLE {
        return None;
    }
    lle::part([Lead3Agent::new(Config::lead3()), Lead3Agent::new(Config::lead3())])
}

/// The cursors of DSP `k`'s mailbox (`crate::mail`) and of the DSPs' (`crate::mail::DSPS`) before a run.
pub(crate) fn mail_seen(f: &Fab, k: usize) -> [u16; 4] {
    let m = crate::mail::MAIL[k];
    let api = if k == 0 { f.ids.api_c } else { f.ids.api_a };
    let cur = |c| crate::mail::cursor(f.stores.bytes(api), m.cursors, c);
    let shared = |c| crate::mail::cursor(f.stores.bytes(f.ids.dsp_shared), crate::mail::DSPS.cursors, c);
    [
        cur(crate::mail::HEAD),
        cur(crate::mail::TOOK),
        shared(crate::mail::DSPS.side(k).post),
        shared(crate::mail::AWAKE),
    ]
}

/// After DSP `k`'s run from the cursors `seen`: one mail-line edge per run that posted or took.
pub(crate) fn mail_rang(f: &mut Fab, k: usize, seen: [u16; 4]) {
    let [head, took, posted_before, awake] = seen;
    let m = crate::mail::MAIL[k];
    let api = if k == 0 { f.ids.api_c } else { f.ids.api_a };
    let cur = |f: &Fab, c| crate::mail::cursor(f.stores.bytes(api), m.cursors, c);
    let d = crate::mail::DSPS.side(k);
    let shared = |f: &Fab, c| crate::mail::cursor(f.stores.bytes(f.ids.dsp_shared), crate::mail::DSPS.cursors, c);
    let posted = cur(f, crate::mail::HEAD);
    if posted != head && posted < m.rings.1 && posted != cur(f, crate::mail::TAIL) {
        let _ = f.d.ctsi.raise_at(m.d2m.0, m.d2m.1);
        f.d.mail[k].n_d2m += 1;
        f.lines_stale = true;
        f.levers.dsp_stale = true;
    }
    let taken = cur(f, crate::mail::TOOK);
    if taken != took && taken < m.rings.0 {
        let _ = f.d.ctsi.raise_at(m.m2d.0, m.m2d.1);
        f.d.mail[k].n_m2d += 1;
        f.lines_stale = true;
        f.levers.dsp_stale = true;
    }
    // and on the DSPs' mailbox, the peer's doorbell: a post, and the C-DSP's awake flag changed
    let (posted, awake) = (
        (posted_before, shared(f, d.post)),
        (awake, shared(f, crate::mail::AWAKE)),
    );
    if d.rings(posted, shared(f, d.peer_take), awake) {
        let _ = f.d.ctsi.raise_at(d.peer_in.0, d.peer_in.1);
        f.d.dsps_mail[k].n_in += 1;
        f.lines_stale = true;
        f.levers.dsp_stale = true;
    }
}

impl TikuNode {
    /// Samples each DSP's inputs at the node's time (hold, rings' gate, reset pulses, power, clock) and updates its
    /// `AgentInfo`: gate, clock domain, local time (the core's while it runs, else the node's).
    pub(crate) fn sample_dsps(&mut self) {
        if self.fab.second.is_some() {
            self.second_sample();
            return;
        }
        // the A-DSP out on a core of its own: its lines compared there, or it comes home for what moved; one whose
        // memory came home in the step so far takes its core back first
        self.beside_in();
        self.beside_sample();
        let out = self.beside_out();
        self.fab.levers.dsp_stale = false;
        self.fab.ends.samplings[2] += 1;
        self.fab.seen.dsps = Some(crate::marks::dsps_of(&self.fab.d));
        let on = self.on;
        let Some(ag) = self.dsps.as_deref_mut() else {
            return;
        };
        let f = &*self.fab;
        let t = Time(ticks(f.cx.now));
        let pll = &f.d.pll[0];
        let sssr = f.d.ctsi.ctsi.system_select();
        for (k, a) in ag.iter_mut().enumerate() {
            if k == 1 && out {
                self.agents[1 + k].local = t;
                continue;
            }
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
                lines: lines(&f.d, k),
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
        self.run_dsp_to(k, limit, limit)
    }

    /// [`TikuNode::run_dsp`], past the end `limit` of the step in progress where `horizon` lies beyond it: the core
    /// crosses the ends of pure steps up to the horizon, the node's clock with it (`crate::dsp_batch`), and what follows
    /// a run belongs to the step it ended in.
    pub(crate) fn run_dsp_to(&mut self, k: usize, limit: Time, mut horizon: Time) -> RunExit {
        let (Some(ag), f) = (self.dsps.as_deref_mut(), &mut *self.fab) else {
            return RunExit::Gated;
        };
        let a = &mut ag[k];
        if !a.agent.gate().is_open() {
            return RunExit::Gated;
        }
        f.sync_flash();
        // the mailboxes' cursors before the run
        let seen = mail_seen(f, k);
        f.running = 1 + k as u8;
        f.d.running = f.running;
        let ahead = horizon > limit;
        if ahead {
            f.dsps[k].ahead = Some(Ahead {
                events: f.dsps[k].events,
                cut: false,
                spin: true,
            });
        }
        // how the run ends (`crate::run_ends`): its event count and the step's touched mark at its start, a touch before
        // it the MCU's or the host's where no DSP's came first
        let (start, touched) = (f.dsps[k].events, f.cx.fx.touched());
        if touched {
            f.ends.touch(crate::run_ends::BY_MCU);
        }
        // whether the DSPs' inputs were marked stale before the run: a line the run raises itself is sampled after it
        let stale = f.levers.dsp_stale;
        f.ends.first = None;
        let mut cut = None;
        let exit = loop {
            f.hand_code(k, &mut a.agent);
            // the end of the step in progress; a step that met an event ends the run there
            let edge = if ahead {
                Time(ticks(f.cx.now.saturating_add(1)))
            } else {
                limit
            };
            let d = &mut f.dsps[k];
            if let Some(x) = d.ahead.as_mut()
                && x.events != d.events
            {
                x.cut = true;
                horizon = edge;
                if cut.is_none() {
                    cut = Some(f.ends.event_end(start, !touched && f.cx.fx.touched()));
                }
            }
            // the translator only in runs that cross steps: a step's end leaves a block no room
            let blocks = if ahead { a.xlat.as_deref_mut() } else { None };
            let blocks = blocks.map(|x| x as &mut dyn ngfxe_cpu_c55x::xlat::Blocks<Fab>);
            // beside a window apart, a stall ends the run before its bundle with the gate open, the bundle to run again
            // in the batch's step (`crate::dsps_apart::devices`)
            let e = if f.apart.second {
                a.agent.run_apart(f, horizon, edge, blocks)
            } else {
                a.agent.run_ahead_with(f, horizon, edge, blocks)
            };
            f.note_code();
            if let Some(o) = a.observer.as_deref_mut() {
                observe(o, &a.agent, f, e);
            }
            match e {
                RunExit::Yield if a.agent.local() < horizon && f.stop.is_none() => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        f.dsps[k].ahead = None;
        f.running = 0;
        f.d.running = 0;
        let end = match exit {
            RunExit::Gated => End::Idle,
            RunExit::Limit if f.stop.is_none() => match cut {
                Some(c) => c,
                // short of its horizon with no event: a step that may not be crossed
                None if a.agent.local() < horizon => End::Uncrossed,
                None => f.ends.bound,
            },
            _ => End::Halt,
        };
        f.ends.ended(k, end);
        mail_rang(f, k, seen);
        match exit {
            // stalled beside a window apart: no idle
            RunExit::Gated if f.apart.second && a.agent.core().stalled() => {}
            RunExit::Gated => a.note_gated(f.cx.steps),
            // a second run apart leaves its stop latched for the batch's step (`crate::dsps_apart`)
            RunExit::Stop if f.apart.second => {}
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
        // the DSPs sampled after a run that touched its step, or that raised a line by a post on a mailbox in memory
        // whose writes touch nothing (`crate::quiet_writes`): the other DSP's run in this step sees the line, as it did
        // when the post's write touched the step
        let now_touched = f.cx.fx.touched();
        if now_touched || (f.levers.dsp_stale && !stale) {
            if now_touched {
                // a touch the run's port events did not make: its writes another master sees
                f.ends.touch(crate::run_ends::BY_DSP);
            }
            f.ends.samplings[0] += 1;
            if let Some(s) = f.second.as_deref_mut() {
                s.after = true;
                self.sample_dsps();
                if let Some(s) = self.fab.second.as_deref_mut() {
                    s.after = false;
                }
            } else {
                self.sample_dsps();
            }
        } else {
            f.ends.follows[0] += 1;
            self.follow_dsp(k);
        }
        // code of the A-DSP's, out on a core of its own, written by the C-DSP in this step
        if k == 0 && self.fab.peer_code[1].owed() && self.beside_out() {
            self.beside_sample();
        }
        exit
    }

    /// Updates DSP `k`'s `AgentInfo` from its core without sampling (an untouched run moved no input).
    pub(crate) fn follow_dsp(&mut self, k: usize) {
        if k == 1 && self.beside_out() {
            self.agents[2].local = Time(ticks(self.fab.cx.now));
            return;
        }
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

    /// DSP `k`'s own step: the step its core's local time lies in (the node's step while the DSPs keep together).
    #[must_use]
    pub fn dsp_step(&self, k: usize) -> u64 {
        self.dsps
            .as_deref()
            .and_then(|ag| ag.get(k))
            .map_or(self.fab.cx.now, |a| a.agent.local().0 / TPS)
    }

    /// Sets both DSPs' rings' gate to `g` (for tests, before a run).
    pub fn set_rings_gate(&mut self, g: RingsGate) {
        for d in self.fab.dsps.iter_mut() {
            d.rings = g;
        }
        self.sample_dsps();
    }
}
