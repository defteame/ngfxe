// SPDX-License-Identifier: MPL-2.0

//! The DSP as agent 1 ([`DspAgent`]): a Lead3 core behind its gate (`ngfxe_subsys_lead3::run::Lead3Agent`), run in item
//! 16b to the step's end with the fabric's bus serving it (`crate::dsp_bus`). LLE mode only (the feature `dsp-lle`):
//! without it the node runs as if the core were held.
//!
//! The start \[C:fw: 4.0421.4's DSP start at `0x528AFD48`\]: the MCU parks the DSP and hands its memory over (DSPMIF's
//! `R1` ← 2, `R2` ← `0x2A`), copies the program's vector table and boot block to its large RAM, and releases it with
//! `R2` ← `0x500`. So the DSP is held while the MCU's last `R2` carries a hold bit (`ngfxe_ip_upp::dspmif::wd2`); the
//! die's reset holds it. Released, the core takes its hardware reset: its vector fetched at program byte `0xFFFF00`,
//! the page the MCU wrote (`crate::dsp_views`), and runs the program's own reset handler.
//!
//! The clock is DSPPLL's rate at its rated lock, the PLL's reference before (the UPP8M's timing's bypass,
//! `crate::dsp_views::TIMING`); DSPPLL's formula is the descriptor's (13 MHz × mult / (div + 1)). The CTSI stops no
//! Lead3 clock \[S: the UPP's reading\].
//!
//! The rings' gate (the subsystem's reading (a), as the UPP's LLE mode takes it \[S\]): the DSP is held, on top of its
//! interface's hold, while the CTSI's system select bit 0 is clear, and boots once the MCU sets it. The cellular
//! software's MDI reset sets it as its last write, after zeroing the rings' cursors \[C:run: `CTSISSSR` ← 1 at
//! instruction 356,113,396 on 4.0421.4, right after its 36 writes of the API RAM; D: the UPP's `hw_mdi_reset`, whose
//! last write it is there\]; the bit is clear from reset, and nothing clears it before the DSP start. A DSP not held so
//! posts its first record before that reset, which then zeroes the cursors under it \[C:run\].
//!
//! Interrupts: the CTSI's DSP-side requests reach the Lead3's vectors through [`DSP_ROUTES`], read from the program's
//! own handlers, and the MFI's two requests reach vectors 2 and 3 on lines of their own, as the UPP's do
//! ([`MFI_RX_VECTOR`], [`MFI_TX_VECTOR`]); other requests reach none (known-limitations row
//! `ngfxe-node-wd2::dsp-routes`). The DSP runs its reset handler, its copies and `main` with none, as the UPP's Lead3
//! reaches its first d2m post with none \[C: the UPP's\].
//!
//! A run may go on past the end of the machine's step (`DspAgent::run_to`), while the MCU waits (`crate::node`'s
//! `dsp_batch`): across the ends of steps in which it met no event (`docs/architecture/machine.md#run-ahead`), the
//! node's count and clock with it.

use alloc::format;

use ngfxe_cpu_c55x::Config;
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::lle::{self, LlePart};
use ngfxe_emu_core::{AgentInfo, GateReasons, IrqInputs, RunExit, Stream, Time};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_subsys_lead3::agent::Inputs;
use ngfxe_subsys_lead3::instance::{Ahead, PROGRAM_SPACE};
use ngfxe_subsys_lead3::routes::{self, Route};
use ngfxe_subsys_lead3::run::{ClockInputs, Lead3Agent, observe};

use crate::fabric::{Fab, ticks};

/// The DSP's known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the core, held without LLE mode (feature `dsp-lle`)
    Fidelity {
        device: "dsp-held",
        rung: Rung::L0,
        target: Rung::L2,
    },
    // interrupt routes: the bits the program's handlers serve; the others reach no vector
    Fidelity {
        device: "dsp-routes",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the memory waits and the clock's bypass: the UPP8M's (`crate::dsp_views::TIMING`)
    Fidelity {
        device: "dsp-timing",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The master clock, Hz: the DSP's clock domain is a ratio of it.
const MASTER_HZ: u64 = crate::TIME_BASE.master_hz();

/// The bits `from` to `to` of a group's word.
const fn bits(from: u8, to: u8) -> u16 {
    let mut m = 0u16;
    let mut b = from;
    while b <= to {
        m |= 1 << b;
        b += 1;
    }
    m
}

/// Which CTSI requests interrupt the DSP through which vector, bit by bit \[C:fw\]: each live vector's handler masks
/// its bits of its group at entry (`CTSIDSPIMSR<group + 1>`), dispatches on or acknowledges them and restores its masks
/// at exit, as the UPP's builds' handlers do (the UPP node's nine routes, the same groups, bits and vectors). Read with
/// `ngfxe-isa-c55x` over the program as `ngfxe-fw-mcu`'s `wd2::dsp` lays it, on 4.0421.4 and 7.0642.0. The 4.0421.4
/// handlers: v4 `0x019EAC` (acknowledges group 4 bit 5), v6 `0x01AB3C` (group 4 bit 4), v7 `0x01A2C0` (tests group 5
/// bits 2–4), v9 `0x01AA58` (masks group 4's `0x4FC0`, dispatches on bits 8–11), v10 `0x01A5BE` (masks group 6's
/// `0x37FF`), v12 `0x0446BC` (tests group 1 bits 0–2), v13 `0x01A95C` (masks group 5's `0x3003`), v14 `0x01ABD8` (masks
/// group 4's `0x0003`: bit 0 the m2d ring's, whose cursors it compares), v15 `0x01A7EC` (masks group 5's `0x0180`);
/// 7.0642.0's the same, those in the internal RAM `0x12` or `0x18` bytes on. v2, v3, v24 and v27 read no IIDR. v11 is
/// the 6600's (5.53.0, `0x01A7BE`): it masks group 1's `0x0E00` and dispatches on bits 10, 9 and 11, a Bluetooth
/// headset's voice on the accessory interface's third port (`crate::voice`); the 7610's program unmasks none of them.
///
/// The sources are named as the UPP8M's at the same bits; this software numbers its sources one lower from the UPP's
/// group 2 bit 6 on (known-limitations row `ngfxe-node-wd2::ctsi`), so no id is given here.
pub const DSP_ROUTES: [Route; 10] = [
    Route {
        group: 1,
        bits: bits(0, 2),
        vector: 12,
        sources: "HW_AccFBusRxInt, HW_AccFBusTxInt, HW_AccFBusActivityInt",
    },
    Route {
        group: 1,
        bits: bits(9, 11),
        vector: 11,
        sources: "the accessory interface's third port's three",
    },
    Route {
        group: 4,
        bits: bits(0, 1),
        vector: 14,
        sources: "HW_M2DSMInt, HW_D2MSMInt",
    },
    Route {
        group: 4,
        bits: bits(4, 4),
        vector: 6,
        sources: "HW_DSPDMAInt",
    },
    Route {
        group: 4,
        bits: bits(5, 5),
        vector: 4,
        sources: "HW_AudioInt",
    },
    Route {
        group: 4,
        bits: bits(8, 11),
        vector: 9,
        sources: "HW_SleepInt, HW_DSPRegEventTimeInt, HW_LatchTimingInt, HW_LoadTimingInt",
    },
    Route {
        group: 5,
        bits: bits(2, 4),
        vector: 7,
        sources: "HW_MFITxFSMInt, HW_MFIRxFSMInt, HW_TxRampInt",
    },
    Route {
        group: 5,
        bits: bits(0, 1) | bits(12, 13),
        vector: 13,
        sources: "HW_CoderInt, a DSP-only source (bit 1), HW_CDViterbiDecoderInt, HW_RFBusAccessCompleteInt",
    },
    Route {
        group: 5,
        bits: bits(7, 8),
        vector: 15,
        sources: "HW_STIRxDInt, HW_STIBlockTInt",
    },
    Route {
        group: 6,
        bits: bits(0, 10) | bits(12, 13),
        vector: 10,
        sources: "HW_GenFTCInt0..8, HW_FrameCounterInt, HW_FTCInt, HW_CDMiscInt, HW_FC2Int",
    },
];

/// The MFI's receive request: a line of its own to vector 2 \[D: the UPP's reading (`ngfxe_ip_upp::mfi`); this
/// program's v2 reads no IIDR either \[C:fw\]\].
pub const MFI_RX_VECTOR: u8 = 2;
/// The MFI's transmit request: a line of its own to vector 3 \[D: the UPP's reading (`ngfxe_ip_upp::mfi::tx`); this
/// program's v3 reads no IIDR either \[C:fw\]\].
pub const MFI_TX_VECTOR: u8 = 3;

/// The request of the DSP's own serial port: vector 4 too, beside the codec interface's source, which the program masks
/// before it starts the port \[C:fw: `0x82E1EE`\]; the megacell's own request, through no controller \[D: the program
/// acknowledges none\].
pub const PCM_VECTOR: u8 = 4;

/// The Lead3's interrupt lines at `fab`'s state: the CTSI's DSP-side requests (its masks applied) through
/// [`DSP_ROUTES`], the MFI's two requests and the serial port's.
#[must_use]
pub fn lines(fab: &Fab) -> IrqInputs {
    let requests = fab.d.ctsi.dsp_requests();
    let mut l = routes::lines(
        &DSP_ROUTES,
        |g| requests.get(g).copied().unwrap_or(0),
        ngfxe_cpu_c55x::int_line,
    );
    if let Some(s) = fab.d.lle.as_deref() {
        for (on, vector) in [
            (s.mfi.rx_request(), MFI_RX_VECTOR),
            (s.mfi.tx_request(), MFI_TX_VECTOR),
            (s.pcm.request(), PCM_VECTOR),
        ] {
            if on && let Some(v) = ngfxe_cpu_c55x::int_line(vector) {
                l.set(v, true);
            }
        }
    }
    l
}

/// The DSP's agent: a Lead3 behind its gate in LLE mode, nothing without it. The node holds it beside the fabric, its
/// bus; a trial driving the MCU over the fabric itself runs it there too ([`DspAgent::run`]).
pub struct DspAgent(Option<LlePart<Lead3Agent<Fab>>>);

impl DspAgent {
    /// The agent at power-on, its core in its hardware-reset state and held; none without LLE mode.
    #[must_use]
    pub fn new() -> DspAgent {
        if !lle::DSP_LLE {
            return DspAgent(None);
        }
        DspAgent(lle::part(Lead3Agent::new(Config::lead3())))
    }

    /// No agent: the place of one lent elsewhere ([`crate::lead`]).
    #[must_use]
    pub(crate) const fn none() -> DspAgent {
        DspAgent(None)
    }

    /// The Lead3 as the node runs it, in LLE mode.
    #[must_use]
    pub fn lead3(&self) -> Option<&Lead3Agent<Fab>> {
        self.0.as_deref()
    }

    /// The Lead3, mutably (a debugger, a section's visit), in LLE mode.
    pub fn lead3_mut(&mut self) -> Option<&mut Lead3Agent<Fab>> {
        self.0.as_deref_mut()
    }

    /// Samples the DSP's inputs at `fab`'s time: held by the MCU's last `R2`, powered while the phone is on, its clock
    /// never stopped, its lines ([`lines`]); and applies its clock: DSPPLL's rate at its rated lock, else its reference
    /// (the timing's bypass).
    pub fn sample(&mut self, fab: &Fab) {
        let Some(a) = self.0.as_deref_mut() else { return };
        let pll = &fab.d.dsppll;
        let bypass = fab.dsp.as_deref().is_some_and(|d| d.timing.bypass);
        let inputs: ClockInputs = (
            bypass,
            pll.locked,
            pll.pllcr,
            pll.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
        );
        let clock = a.clock(inputs, || {
            if bypass {
                pll.dsp_clock(MASTER_HZ)
            } else {
                ngfxe_subsys_lead3::run::or_default_clock(pll.dsp_domain(MASTER_HZ))
            }
        });
        a.apply_clock(clock);
        // the rings' gate reads the CTSI's system select
        let sssr = fab.d.ctsi.system_select();
        let (rings_hold, rings_stall) = fab
            .dsp
            .as_deref()
            .map_or((false, false), |d| (d.rings_hold(sssr), d.rings_stall(sssr)));
        if sssr & ngfxe_subsys_lead3::instance::RINGS_READY != 0 {
            a.rings_ready_at.get_or_insert(fab.cx.steps);
        }
        let i = Inputs {
            hold: fab.d.dsp_hold.held() || rings_hold,
            resets: a.agent.resets_seen(),
            clock_stopped: false,
            powered: fab.on,
            lines: lines(fab),
            bus_held: rings_stall,
        };
        a.agent.sample(&i, Time(ticks(fab.cx.now)));
        if a.agent.stats().releases != 0 {
            a.released_at.get_or_insert(fab.cx.steps);
        }
    }

    /// The node's record of agent 1 after a sampling at node time `t`: the core's clock domain and gate, its local time
    /// while it runs, else `t`. Nothing without LLE mode.
    pub fn follow(&self, info: &mut AgentInfo, t: Time) {
        match self.0.as_deref() {
            Some(a) => a.follow(info, t),
            None => info.local = t,
        }
    }

    /// Whether the agent is gated by the MCU's hold and the hold still stands: nothing for a run to do or sample.
    #[must_use]
    pub fn held(&self, fab: &Fab) -> bool {
        self.0
            .as_deref()
            .is_none_or(|a| a.agent.gate().holds(GateReasons::HOLD) && fab.d.dsp_hold.held())
    }

    /// Item 16b for the DSP over `fab`: samples its inputs, runs its core to `limit` with the fabric's bus serving it,
    /// drains what its accesses queued. [`RunExit::Gated`] without an agent or with its gate closed. A core's stop stops
    /// the run in words (the DSP met what nothing models).
    pub fn run(&mut self, fab: &mut Fab, limit: Time) -> RunExit {
        self.run_to(fab, limit, limit)
    }

    /// [`DspAgent::run`], past the end `limit` of the step in progress where `horizon` lies beyond it: the core crosses
    /// the ends of pure steps up to the horizon, the node's count and clock with it (`crate::dsp_bus`), and what follows
    /// a run belongs to the step it ended in. An event ends the run with its step.
    pub(crate) fn run_to(&mut self, fab: &mut Fab, limit: Time, horizon: Time) -> RunExit {
        if self.held(fab) {
            return RunExit::Gated;
        }
        self.sample(fab);
        let Some(a) = self.0.as_deref_mut() else {
            return RunExit::Gated;
        };
        if !a.agent.gate().is_open() || a.agent.local() >= limit {
            return RunExit::Gated;
        }
        // the MDI's bracket's first half: the DSP's cursors and the tap before the run (crate::mdi)
        let before = fab.mdi_before();
        self.go(fab, limit, horizon, before)
    }

    /// The run itself, the inputs sampled and the gate open, the MDI's bracket's first half `before`: a run's, or the
    /// rest of one that stopped for the MCU ([`crate::lead`]).
    pub(crate) fn go(&mut self, fab: &mut Fab, limit: Time, mut horizon: Time, before: Option<(u16, u16)>) -> RunExit {
        let Some(a) = self.0.as_deref_mut() else {
            return RunExit::Gated;
        };
        fab.running = true;
        let clock = a.agent.core().clock();
        fab.dsp_rate = (clock.num, clock.den);
        let ahead = horizon > limit;
        if ahead && let Some(d) = fab.dsp.as_deref_mut() {
            d.ahead = Some(Ahead {
                events: d.events,
                cut: false,
                spin: true,
            });
        }
        let exit = loop {
            if let Some(d) = fab.dsp.as_deref_mut()
                && d.code_owed()
            {
                let agent = &mut a.agent;
                d.dsp_code.take(PROGRAM_SPACE, |r| agent.invalidate_code(r));
            }
            // the end of the step in progress; a step that met an event ends the run there
            let edge = if ahead {
                Time(ticks(fab.cx.now.saturating_add(1)))
            } else {
                limit
            };
            if let Some(d) = fab.dsp.as_deref_mut() {
                let events = d.events;
                if let Some(x) = d.ahead.as_mut()
                    && x.events != events
                {
                    x.cut = true;
                    horizon = edge;
                }
            }
            // the translator only in runs that cross steps: a step's end leaves a block no room
            let blocks = if ahead { a.xlat.as_deref_mut() } else { None };
            let blocks = blocks.map(|x| x as &mut dyn ngfxe_cpu_c55x::xlat::Blocks<Fab>);
            let e = a.agent.run_ahead_with(fab, horizon, edge, blocks);
            if let Some(o) = a.observer.as_deref_mut() {
                observe(o, &a.agent, fab, e);
            }
            match e {
                RunExit::Yield if a.agent.local() < horizon && fab.stop.is_none() => {}
                RunExit::Yield => break RunExit::Limit,
                e => break e,
            }
        };
        if let Some(d) = fab.dsp.as_deref_mut() {
            d.ahead = None;
        }
        fab.running = false;
        // before an access that waits for the MCU, the bundle undone: the run goes on there ([`crate::lead`])
        if fab.lead.met() {
            fab.lead.stats.entries += u64::from(a.agent.unstall());
            fab.lead.bracket = before;
            return RunExit::Gated;
        }
        fab.mdi_after(before);
        match exit {
            RunExit::Gated => a.note_gated(fab.cx.steps),
            RunExit::Stop => {
                let pc = a.agent.core().regs().pc;
                let text = a.take_stop_text();
                fab.cx.fx.print(
                    Stream::Stderr,
                    format_args!("lead3     dsp STOP at step {} (pc 0x{pc:06X}): {text}", fab.cx.steps),
                );
                if fab.stop.is_none() {
                    fab.stop = Some(format!("the DSP stopped at pc 0x{pc:06X}: {text}"));
                }
                a.last_stop = Some(text);
            }
            _ => {}
        }
        fab.drain();
        exit
    }

    /// The chip's reset: the core's hardware reset, held until the MCU releases it, and none of its decoded code kept
    /// (`crate::fabric`'s `reset` has the blocks beside it).
    pub(crate) fn reset(&mut self, fab: &mut Fab) {
        let Some(a) = self.0.as_deref_mut() else { return };
        let i = Inputs {
            hold: true,
            resets: a.agent.resets_seen().wrapping_add(1),
            clock_stopped: false,
            powered: fab.on,
            lines: IrqInputs::NONE,
            bus_held: false,
        };
        a.agent.sample(&i, Time(ticks(fab.cx.now)));
        a.agent.core_mut().flush_code();
        if let Some(d) = fab.dsp.as_deref_mut() {
            d.dsp_code.flush();
            d.wait = 0;
        }
    }

    /// After a restore: the core's lines back, its clock computed again at the next sampling.
    pub fn loaded(&mut self) {
        if let Some(a) = self.0.as_deref_mut() {
            a.agent.loaded();
            a.clock_memo = None;
        }
    }

    /// The core's section (`wd2.dsp.lead3`), in LLE mode.
    pub fn visit_core(&mut self, v: &mut dyn Visitor) {
        if let Some(a) = self.0.as_deref_mut() {
            ngfxe_emu_core::Processor::visit(a.agent.core_mut(), v);
        }
    }

    /// The agent's section (`wd2.dsp.c55x.agent`), in LLE mode.
    pub fn visit_agent(&mut self, v: &mut dyn Visitor) {
        if let Some(a) = self.0.as_deref_mut() {
            Visit::visit(&mut a.agent, v);
        }
    }
}

impl Default for DspAgent {
    fn default() -> Self {
        DspAgent::new()
    }
}
