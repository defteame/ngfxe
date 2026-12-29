// SPDX-License-Identifier: MPL-2.0

//! **The `upp` family's builds as the trials measured them**: one row a build ([`FACTS`], in the catalogue's order),
//! each fact beside its build with where it was measured. A trial takes what it needs from the row
//! (`ngfxe_trial_builds::builds().upp()`, `.having(|f| …)`); a build nobody measured a pin on has `None` there and the
//! trial that needs the pin does not run on it.
//!
//! The evidence tags are `CONTRIBUTING.md`'s: \[C\] read from the image's code or counted in a run, \[D\] derived,
//! its reasoning beside it, \[S\] a model's choice. A change that moves a pin moves it here with its reason.

/// The **program family** of a build's DSP program (the DSP programs one behaviour model serves),
/// as the trials name the two the first builds carry: "family A" and "family B". Which program a build's
/// image holds — its place and digest — is the catalogue's (`Build.dsp_programs`, `ngfxe_desc::DspProgram`); its family
/// is what the trials measured it to behave as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProgramFamily {
    /// RH-20's builds: 16 kHz audio and 16 voices, the speech server's clients, the adaptive multi-rate codec on the
    /// TCH/F; the L1's search answered before its band scans.
    A,
    /// RM-37's builds: 8 kHz audio, no speech server's client, no AMR.
    B,
}

impl ProgramFamily {
    /// Its letter, as the trials' reports write it.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            ProgramFamily::A => 'A',
            ProgramFamily::B => 'B',
        }
    }
}

// --- lle_batch: the DSP-only batch -----------------------------------------------------------------------------------

/// The DSP-only batch's stretches on a build (`lle_batch`: exact with and without the batch, the full audit, its
/// control, the speed smoke), each measured in the trial's runs.
///
/// The pins \[C:run\]: family B's prefix is 4 batches by the fork, of 476 steps on 04.10, 04.20 and 04.40 and 513 on
/// 03.10, on the dies of MACHINE_BEHAVIOUR 31 (the network's own name in the permanent memory, 2026-12-05). On the
/// earlier dies it was 4 of 476–482 — one cluster at ~196 M, 51, 74, 191 and 160 steps (03.10: 57, 74, 191, 160) —, but
/// on 04.10 and 04.20 the cluster's last 160 steps were two batches, 159 steps theirs and one the general path's (5
/// batches of 475): a boundary where a request waits behind a clear in flight is not quiet (`xlat::boundary_quiet`) is
/// the likely reason \[D\]. The RX FSM's entries are the receive path's dues, so a batch ends at each, and the first
/// sample's lead of eight periods moves every block's completion. 04.08's first stretch is its idle band scan (from
/// ~469.2 M: ~350 batches a million steps), forked at 468 M, the audit and the control from 470.0 M where the MCU is
/// asleep. 06.34's (found by `soak stretches` and look runs): the MCU sleeps through part of the start-up tune the DSP
/// plays (its play at 78.7 M) — the first stretch the batch takes, from ~122.3 M (~620 batches a million steps): it
/// forks 6 M steps before it (116 M), the end 12 M steps on; the audit and the control inside it where the MCU is
/// asleep and nearly every step is the batch's (126.0 M: at the stretch's very start the MCU is still awake, and a full
/// audit there checks thousands of its steps). The speed smoke's search runs from past the DSP's release (13.2 M on
/// 04.08, 17.5 M on 06.34) to the search's answer.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    /// The fork: the prefix's end, run once with the batch on.
    pub fork: u64,
    /// The comparison's end (the 16th point).
    pub end: u64,
    /// The full audit's stretch: `(from, to)`.
    pub audit: (u64, u64),
    /// The control's stretch: `(from, to)`.
    pub control: (u64, u64),
    /// The speed smoke's stretch of the DSP's search with the MCU awake: `(from, to)`.
    pub search: (u64, u64),
    /// Family B: the ignored comparison over its first three idle band scans runs.
    pub idle_scans: bool,
    /// The prefix's DSP-only batches and their steps, pinned (`lle_batch`'s module docs).
    pub prefix: (u64, u64),
}

/// Family B: the fork just before the second band scan (the MCU asleep since ~200 M; the scan from ~468.4 M, the MCU
/// awake for its first ~0.7 M steps, then asleep), the end 12 M steps on (~0.65 M of them the DSP's, in batches); the
/// full audit over the first 100 K steps of the scan with the MCU asleep (~6 K of them the DSP's, in batches), the
/// control over its first 500 K.
const fn batch_b(prefix: (u64, u64)) -> Batch {
    Batch {
        fork: 468_000_000,
        end: 480_000_000,
        audit: (469_100_000, 469_200_000),
        control: (469_100_000, 469_600_000),
        search: (20_000_000, 180_000_000),
        idle_scans: true,
        prefix,
    }
}

// --- lle_runs: the STI record, determinism and liveness
// ---------------------------------------------------------------

/// What liveness's probe clause is on a build.
#[derive(Clone, Copy, Debug)]
pub enum Probe {
    /// The MCU probes `PN_ALIVE` within the 200 s and the DSP's code answers it: the clause met.
    Answered,
    /// The clause is open: the MCU sends no probe in the 200 s, for the reason given — pinned: the trial fails when a
    /// probe comes, and the change that brings one updates the pin (no build has an open clause).
    Open(&'static str),
}

/// Where the LLE machine's runs go on a build (`lle_runs`), each measured in the trial's runs.
#[derive(Clone, Copy, Debug)]
pub struct LleRuns {
    /// `lle_runs sti`'s budget: past the DSP's boot, the device sync and the power-on dialogue — the MCU's first L1
    /// message and the first RX window (13.8 M, 17.5 M, 11.6 M steps) — and past the MCU's first band scan (`F0/55`):
    /// family B's first L1 message (11.2 M); on family A at 26.2 M and 29.9 M, where the DSP writes its first STI
    /// messages ~359 steps after taking it \[C:run\].
    pub sti_to: u64,
    /// The determinism's three save points: in the DSP's boot past the rings ready, in its dialogue or search, late in
    /// the run.
    pub saves: [u64; 3],
    /// Liveness's probe clause on this build.
    pub probe: Probe,
}

// --- lle_machine: the Lead3 inside the machine -----------------------------------------------------------------------

/// A build's steps under LLE mode's timing (`lle_machine`, measured in its runs).
#[derive(Clone, Copy, Debug)]
pub struct LleMachine {
    /// The control's reset `0x18`, the gate off (the MCU's DevSync timeout, 1,000 OS ticks, on both timings).
    pub control_reset: u64,
    /// A step in the DSP's boot under reading (a): past `hw_mdi_reset`'s end (10.48 M on 04.08, 13.71 M on 06.34,
    /// 8.26–8.27 M on family B) and before the registration (~560–567 K steps later).
    pub mid_boot: u64,
    /// The fast variants' stretch: past the DSP's first `IDLE` under reading (a) (11.04 M, 14.28 M, 8.83 M).
    pub variants_to: u64,
    /// The frontier's pin: the unheld machine's run to the budget \[C\].
    pub frontier: Frontier,
}

/// The unheld machine's run, pinned (`lle_machine`'s module docs) \[C\]: the budget reached with no stop, the L1's
/// answers counted — the search's (`3Ch/8Ah`) and the band scans' (`3Ch/8Bh`).
#[derive(Clone, Copy, Debug)]
pub struct Frontier {
    /// The search answered (`3Ch/8Ah`).
    pub search: usize,
    /// The band scans answered (`3Ch/8Bh`).
    pub scans: usize,
}

/// Family A's pin: the search answered once, then the two band scans.
const FRONTIER_A: Frontier = Frontier { search: 1, scans: 2 };
/// Family B's pin: two band scans answered.
const FRONTIER_B: Frontier = Frontier { search: 0, scans: 2 };

// --- lle_shadow (and lle_soak's 200 s clause): the comparator's tables in `Shadow`
// ------------------------------------

/// A class's row of the comparator's table: its name; predicted, posted, paired, mismatched, out of window, missing,
/// extra; pending predicted and posted. The DSP's `F3/02` — its answer to each audio set-up (`F3/01`) — is the class
/// `F3/02 set-up answered`, predicted by HLE mode's answer and paired.
pub type Row = (&'static str, [u64; 9]);
/// The records of no class the DSP posted: (resource, message id — none for a record too short to carry one —,
/// count).
pub type NoClass = (u8, Option<u8>, u64);

/// Where a run of the build stops and what the comparator found by then (pinned, \[C:run\]).
#[derive(Clone, Copy, Debug)]
pub struct ShadowPin {
    /// The run's budget in steps.
    pub budget: u64,
    /// The DSP's stop (`lle_machine`'s pin: its step and pc), or none (the budget reached).
    pub stop: Option<(u64, u32)>,
    /// The classes that saw a record.
    pub rows: &'static [Row],
    /// The records of no class the DSP posted: (resource, message id, count).
    pub extras: &'static [NoClass],
}

/// A build's pins in `Shadow` and the MCU's time server's addresses (`lle_shadow`; `lle_soak` holds its 200 s table
/// and its calibration's controls to the same).
#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    /// The default tier's run (04.08, 03.10), if any.
    pub default: Option<ShadowPin>,
    /// The run as far as the build goes: 200 s of phone time (no build stops).
    pub far: ShadowPin,
    /// The time server's `F2/03` builder (its entry) and the instruction after its `cm_send` call (`r0`: the send's
    /// result).
    pub calibration: (u32, u32),
    /// The MCU's PhoNet routing table (`pn_route_add`'s, indexed by device >> 2: the medium a device is reached on,
    /// 04.08's `0x0004057A`, the others' by 04.08's `pn_device_reachable`, `0x0145C464`) \[D\].
    pub routing: u32,
}

/// 04.08 at 200 M steps (the default tier): the announcement, the search's answer, two band scans answered, the MIDI
/// player's open, load, play and close — each answer's request id the model's, `n − 1`: the DSP's synthesiser takes the
/// song (the core's `L3-MOV-HI-TA` and `L3-MPYMU`) — and the song's end posted (unpredicted: on the one fabric the HLE
/// cannot read the song).
const A0408_200M_ROWS: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("NO_PSW_FOUND", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [2, 2, 2, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [4, 4, 4, 0, 0, 0, 0, 0, 0]),
];
const A0408_200M_EXTRAS: &[NoClass] = &[(0x23, Some(0x04), 18)];
/// 04.08 at 200 s: seven band scans, the `PN_ALIVE` probe at 188.0 s answered by the DSP's two-byte record, the
/// start-up tune opened, loaded, played and closed with no field mismatched, and its end (`E9/14`) posted by the DSP
/// — which the model does not predict: on the one fabric the HLE cannot read the song.
const A0408_200S: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("PN_ALIVE answer", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("NO_PSW_FOUND", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [7, 7, 7, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [4, 4, 4, 0, 0, 0, 0, 0, 0]),
];
const A0408_EXTRAS_200S: &[NoClass] = &[(0x23, Some(0x04), 18)];
/// 06.34 at 200 s: the time server's request and its three retries a minute apart, answered status 1 each time; nine
/// band scans; the start-up tune opened, loaded, played and closed once with no field mismatched and its end posted
/// (unpredicted); the `PN_ALIVE` probe at 160.0 s answered.
const A0634_200S: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("PN_ALIVE answer", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("F2/04 calibration", [4, 4, 4, 0, 0, 0, 0, 0, 0]),
    ("NO_PSW_FOUND", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [9, 9, 9, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [5, 5, 5, 0, 0, 0, 0, 0, 0]),
];
const A0634_EXTRAS_200S: &[NoClass] = &[(0x23, Some(0x04), 18)];
/// Family B at 200 s: eight band scans, the MIDI player's open, load, play and close with no field mismatched, the
/// song's end posted (unpredicted), and the `PN_ALIVE` probes at 124.0 s and 188.0 s answered.
const FAMILY_B_200S: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("PN_ALIVE answer", [2, 2, 2, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [8, 8, 8, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [6, 6, 6, 0, 0, 0, 0, 0, 0]),
];
const FAMILY_B_EXTRAS_200S: &[NoClass] = &[(0x23, Some(0x04), 15)];
/// Family B at 120 M steps (the default tier's 03.10): the first band scan answered (at 112.6 M), the second predicted
/// and not yet answered (an open window: pending); the MIDI player's open, load
/// and play paired with no field mismatched.
const FAMILY_B_120M_ROWS: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [2, 1, 1, 0, 0, 0, 0, 1, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("F3/02 set-up answered", [3, 3, 3, 0, 0, 0, 0, 0, 0]),
];
const FAMILY_B_120M_EXTRAS: &[NoClass] = &[(0x23, Some(0x04), 15)];

/// The default tier's budget for 04.08: `lle_machine`'s (no stop).
const SHADOW_DEFAULT_BUDGET: u64 = 200_000_000;
/// The six builds' budget: 200 s of phone time, liveness's span — past the `PN_ALIVE` probe at 188.0 s.
const SHADOW_FAR_BUDGET: u64 = 5_200_000_000;

const fn shadow_b(calibration: (u32, u32), routing: u32, default: Option<ShadowPin>) -> Shadow {
    Shadow {
        default,
        far: ShadowPin {
            budget: SHADOW_FAR_BUDGET,
            stop: None,
            rows: FAMILY_B_200S,
            extras: FAMILY_B_EXTRAS_200S,
        },
        calibration,
        routing,
    }
}

// --- lle_soak: the soaks and the second cadence
// -----------------------------------------------------------------------

/// What the soaks' trials pin on a build beside `Shadow`'s 200 s table ([`Shadow::far`]): the 30-minute soak's pins and,
/// where known, the L1 background task's addresses (`lle_soak`).
#[derive(Clone, Copy, Debug)]
pub struct Soak {
    /// The comparator's table at 30 minutes: the soak's pins (a change that moves them moves them here with its
    /// reason).
    pub rows_soak: &'static [Row],
    /// The records of no class at 30 minutes.
    pub extras_soak: &'static [NoClass],
    /// The `PN_ALIVE` probes in the 30 minutes, every one answered by the DSP's code.
    pub probes_soak: usize,
    /// Family A's L1 background task's addresses (`soak cadence`): 04.08's alone are known.
    pub background: Option<Background>,
}

/// 04.08 at 30 minutes \[C:run\]: 27 band scans (the pins' last move:
/// `tests/golden/moves/2026-12-26-receive-program-end.moves`), 19 `PN_ALIVE` probes answered, the start-up tune once,
/// no field mismatched; its end posted and unpredicted.
const A0408_SOAK: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("PN_ALIVE answer", [19, 19, 19, 0, 0, 0, 0, 0, 0]),
    ("NO_PSW_FOUND", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [27, 27, 27, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [4, 4, 4, 0, 0, 0, 0, 0, 0]),
];
const A0408_EXTRAS_SOAK: &[NoClass] = &[(0x23, Some(0x04), 18)];
/// 06.34 at 30 minutes \[C, as 04.08's\]: the time server's 31 requests a minute apart, each answered status 1; 32 band
/// scans and 15 probes answered (the pins' last move: `tests/golden/moves/2026-12-24-rh20-0634-soak-probe.moves`); the
/// tune as 04.08's.
const A0634_SOAK: &[Row] = &[
    ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("PN_ALIVE answer", [15, 15, 15, 0, 0, 0, 0, 0, 0]),
    ("F2/04 calibration", [31, 31, 31, 0, 0, 0, 0, 0, 0]),
    ("NO_PSW_FOUND", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("ALL_RSSI_RESULTS", [32, 32, 32, 0, 0, 0, 0, 0, 0]),
    ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
    ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
    ("F3/02 set-up answered", [5, 5, 5, 0, 0, 0, 0, 0, 0]),
];
const A0634_EXTRAS_SOAK: &[NoClass] = &[(0x23, Some(0x04), 18)];
/// Family B at 30 minutes \[C, as 04.08's\]: the tune as family A's, and the band scans and probes build by build —
/// 27 scans on 03.10, 26 on 04.10, 04.20 and 04.40 (04.10's and 04.20's last move:
/// `tests/golden/moves/2026-12-26-receive-program-end.moves`); 17 probes on 03.10, 18 on 04.10 and 04.20, 19 on 04.40,
/// moved with 0.4.6's machine changes, not bisected \[C:run\] (the move before:
/// `tests/golden/moves/2026-10-19-gd3-soak-pins.moves`).
const fn family_b_soak(scans: u64, probes: u64) -> [Row; 9] {
    [
        ("announcement", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
        ("PN_ALIVE answer", [probes, probes, probes, 0, 0, 0, 0, 0, 0]),
        ("ALL_RSSI_RESULTS", [scans, scans, scans, 0, 0, 0, 0, 0, 0]),
        ("E9/01 open", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
        ("E9/05 load", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
        ("E9/07 play", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
        ("E9/13 close", [1, 1, 1, 0, 0, 0, 0, 0, 0]),
        ("E9/14 song ended", [0, 1, 0, 0, 0, 0, 0, 0, 1]),
        ("F3/02 set-up answered", [6, 6, 6, 0, 0, 0, 0, 0, 0]),
    ]
}
const RM37_0310_SOAK: &[Row] = &family_b_soak(27, 17);
const RM37_0410_SOAK: &[Row] = &family_b_soak(26, 18);
const RM37_0440_SOAK: &[Row] = &family_b_soak(26, 19);
const FAMILY_B_EXTRAS_SOAK: &[NoClass] = &[(0x23, Some(0x04), 15)];

/// Family A's L1 scheduler, its background dispatch's call of the synthesiser's render and the render: 04.08's
/// addresses (\[C\]; the scheduler reads the frame timing counter and its limit and runs the background tasks only when
/// enough of the frame is left).
#[derive(Clone, Copy, Debug)]
pub struct Background {
    /// The scheduler.
    pub scheduler: u32,
    /// Its background dispatch's call of the synthesiser's render.
    pub render_call: u32,
    /// The render.
    pub render: u32,
}

/// 04.08's.
const BACKGROUND_0408: Background = Background {
    scheduler: 0x0086_0178,
    render_call: 0x0084_68BE,
    render: 0x0085_DFD0,
};

// --- the Gallery's keys (lle_melodies, lle_sound, hle_audio)
// -----------------------------------------------------------

/// The keys from the idle screen to a tone of the Gallery on a build (`gallery-tone`'s script,
/// `tests/scenarios/scenarios.toml`): what the tones' flow presses (`ngfxe_tests::sound::keys`: `lle_melodies`,
/// `lle_sound`, `hle_audio`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gallery {
    /// Menu › Gallery: the downs from the menu's first item.
    pub to_gallery: u32,
    /// Gallery › Tones: the downs from the folders' first.
    pub to_tones: u32,
}

// --- hle_audio: HLE mode's sound after the synthesiser ---------------------------------------------------------------

/// Where a build's audio chain is read and what its constants are (`hle_audio`: HLE mode's sound after the
/// synthesiser against LLE mode's), read from the image's code.
#[derive(Clone, Copy, Debug)]
pub struct HleAudio {
    /// Family A: the music path's ring write (the slice after the audio server's stages, before the call runs); 0 on
    /// family B.
    pub ring_write: u32,
    /// v4's interpolator's entry (its four samples at XAR2).
    pub interp: u32,
    /// Whether the build halves the interpolator's samples first.
    pub halve: bool,
    /// v4's dither (the build's code's constant): to take the dither off a word.
    pub dither: i16,
    /// v4's gain (the build's code's constant).
    pub gain: i16,
}

// --- lle_sound: the sound's pins and the audio chain after the synthesiser
// ---------------------------------------------

/// A pending count at the end of a flow: `(flow, class, pending predicted, pending posted)`.
pub type Pending = (&'static str, &'static str, u64, u64);

/// What the sound's trials pin on a build (`lle_sound`) and where its audio chain is read.
#[derive(Clone, Copy, Debug)]
pub struct Sound {
    /// The dialogues' pending counts at the end of each flow, `(class, pending predicted, pending posted)` — pinned as
    /// measured.
    pub pending: &'static [Pending],
    /// The tones' onset clause, as pre-registered, for the start-up tune and the Gallery tone: pinned as measured (a
    /// change that moves a verdict moves its pin with its reason).
    pub onsets_met: [bool; 2],
    /// Where its audio chain after the synthesiser is read (the lab's `sound`, the sound's measurement).
    pub chain: Chain,
}

/// The song's end, posted and predicted by no model (on the one fabric the HLE cannot read the song): the start-up
/// tune's and the Gallery tone's.
const TUNES_END: Pending = ("tones", "E9/14 song ended", 0, 2);
/// The synthesiser's light and vibra events during the Gallery tone, predicted by no model on the one fabric for the
/// same reason: family A's six, family B's eleven.
const LIGHTS_A: Pending = ("tones", "E9/17 light and vibra", 0, 6);
/// Family B's eleven.
const LIGHTS_B: Pending = ("tones", "E9/17 light and vibra", 0, 11);
/// The start-up tune's end in the speech flows' boots (family A).
const REC_END: Pending = ("recorder", "E9/14 song ended", 0, 1);
/// The start-up tune's end in the voice tag's boot (family A).
const TAG_END: Pending = ("voice-tag", "E9/14 song ended", 0, 1);
/// A voice tag's word: HLE mode's speech model (it answers as the DSP's code does) predicts 26 frames of it,
/// the DSP posts 28 — two pending at the end, in the speech server's open window.
const TAG_FRAMES: Pending = ("voice-tag", "E8/1D frames", 0, 2);

/// Where a build's chain is read (found by a throwaway probe): the stores of the synthesiser's last
/// writer of a slice (RH-20: `out0`'s, RM-37: the output stage's limiter), and on RH-20 the audio server's two stages —
/// the step after each one's argument set-up (its descriptor in AR0 or AR1, its shift in T0) and its stores.
#[derive(Clone, Copy, Debug)]
pub struct Chain {
    /// The stores of the synthesiser's last writer of a slice.
    pub synth_stores: &'static [u32],
    /// Stage 1: the step after `MOV *SP(#2), T0` (AR0 the descriptor, T0 the shift), its two stores.
    pub s1: Option<(u32, [u32; 2])>,
    /// Stage 2: the step after `MOV *AR1(#1), AR6` (AR1 the descriptor), its two stores.
    pub s2: Option<(u32, [u32; 2])>,
    /// Between them, the frequency-domain block's stores into the slice (its overlap-add's and its copy's, the downlink
    /// speech block's library).
    pub mid: &'static [u32],
    /// Stage 2's reads of its input (`MOV *AR2+, *AR7`, `MOV *AR2-, *AR6`).
    pub s2_in: &'static [u32],
}

/// 04.08's chain.
const CHAIN_0408: Chain = Chain {
    synth_stores: &[0x0083_1D59, 0x0083_1D6B, 0x0083_1D83, 0x0083_1D95],
    s1: Some((0x0086_6B9F, [0x0086_6BEF, 0x0086_6BF4])),
    s2: Some((0x0086_6CFD, [0x0086_6D37, 0x0086_6D3B])),
    mid: &[0x0001_F692, 0x0001_F85D],
    s2_in: &[0x0086_6D23, 0x0086_6D26],
};
/// 06.34's chain.
const CHAIN_0634: Chain = Chain {
    synth_stores: &[0x0083_1D59, 0x0083_1D6B, 0x0083_1D83, 0x0083_1D95],
    s1: Some((0x0086_6CAD, [0x0086_6CFD, 0x0086_6D02])),
    s2: Some((0x0086_6E0B, [0x0086_6E45, 0x0086_6E49])),
    mid: &[0x0001_F692, 0x0001_F85D],
    s2_in: &[0x0086_6E31, 0x0086_6E34],
};
/// RM-37's chain: the output stage's limiter alone.
const CHAIN_RM37: Chain = Chain {
    synth_stores: &[0x0004_7982],
    s1: None,
    s2: None,
    mid: &[],
    s2_in: &[],
};

// --- lle_interleave: the MCU's waits ---------------------------------------------------------------------------------

/// How a build's MCU waits through the interleaved batch's first stretches (`lle_interleave`: before its comparison's
/// end, 60 M steps, and in its second audit's stretch, 44–45 M) \[C:run\].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum McuWait {
    /// In a loop the waiting-loop skip passes over, reaching its idle loop after the search's answer (~35–42 M).
    IdleLoop,
    /// In a counting delay loop (its registers move each iteration: taken in closed form), reaching
    /// its idle loop later.
    CountingLoop,
}

// --- lle_codecs: where the DSP's decoders finish a frame -------------------------------------------------------------

/// Where a build's decoders have finished a frame (`lle_codecs`) \[C: the image's code, read\].
#[derive(Clone, Copy, Debug)]
pub struct Codecs {
    /// The full rate: the instruction after the post-processing loop (the frame is in the ring at BSA23).
    pub decoded: u32,
    /// The full rate: the instruction after the homing frame's answer (the frame ends at AR2).
    pub homed: u32,
    /// The enhanced full rate: the instruction after the fourth subframe's copy into the downlink's ring (the frame
    /// ends at AR1; the homing answer too); 0 where the build's EFR is not taken (06.22's runs through its adaptive
    /// multi-rate's drivers).
    pub efr_copied: u32,
    /// The adaptive multi-rate (family A): the `RET` of the drivers' 13-bit mask (`RPT #9Fh; AND #0FFF8h, *AR1+`), the
    /// frame ending at AR1 — the decode driver's output and the encode driver's input alike; 0 where the build offers
    /// no AMR on the TCH/F.
    pub amr_masked: u32,
}

// --- dsp_amr: the DSP's AMR codec ------------------------------------------------------------------------------------

/// A build's AMR codec's entry points (`dsp_amr`; its module docs say how each was found) \[C: the image's code\]:
/// family A's builds alone carry the codec.
#[derive(Clone, Copy, Debug)]
pub struct Amr {
    /// The encoder's entry.
    pub encode: u32,
    /// The decoder's entry.
    pub decode: u32,
    /// The mode switch.
    pub switch: u32,
    /// The encoder's `cod_amr`, called once a phase (`dsp_amr`'s module docs: MR475).
    pub cod_amr: u32,
}

// --- lle_ladder: the noisy-channel rung ------------------------------------------------------------------------------

/// The noisy-channel rung's results on a build (`lle_ladder`), measured and pinned beside the bands fixed before the
/// runs, which a run repeats exactly \[C: two runs of each\]: at 2,800 ppm the valid reports' RXQUAL-FULL, three of the
/// six in class 1, the band's half — every one within a class, the spread one reporting period's 1,368 bits give \[D\];
/// at 46,000 ppm 1 of 129 posted blocks lost (3 of 128 before 0.4.6) where the band asked 5–60 % — the coder's fire
/// code traps the Viterbi decoder's short error bursts \[D, C: the reference with trapping loses 2.6 %\]. Measured with
/// the network named `ngfxe`: its MM INFORMATION at the first registration takes one LAPDm frame where the earlier name
/// took two (`tests/golden/moves/2026-12-04-network-name.moves`), so the dedicated phase ends one reporting period
/// sooner — six valid reports at every rung, not seven, and the noise, fixed per frame, meets other blocks at 46,000
/// ppm. With the earlier name restored the same code gives the seven reports and 2 of 128 \[C: a run of each\]. The
/// rung runs with the network's time off: with it MM INFORMATION carries the time and the zone and takes two frames
/// again, and on RM-37 03.10 the seventh report is class 2, four of seven out of class 1 \[C: a run, 0.4.6\].
#[derive(Clone, Copy, Debug)]
pub struct Noisy {
    /// The valid reports' RXQUAL-FULL at 2,800 ppm.
    pub rxqual_2800: &'static [u8],
    /// The posted blocks lost, of the blocks posted, at 46,000 ppm.
    pub bler_46000: (u32, u32),
}

// --- the lab's `speed`: the speed measurement's stretches ------------------------------------------------------------

/// A build's stretches for the speed measurement (the lab's `speed`): the busy one `[from, to)` (the
/// MCU awake), the asleep one (the MCU asleep, where the DSP-only batch runs: family B's second band scan), the
/// gated one.
#[derive(Clone, Copy, Debug)]
pub struct SpeedStretches {
    /// The busy stretch.
    pub busy: (u64, u64),
    /// The asleep stretch, where the build has one.
    pub asleep: Option<(u64, u64)>,
    /// The gated stretch.
    pub gated: (u64, u64),
}

/// RM-37's stretches.
const SPEED_RM37: SpeedStretches = SpeedStretches {
    busy: (12_000_000, 42_000_000),
    asleep: Some((468_000_000, 480_000_000)),
    gated: (500_000, 8_000_000),
};

// --- xlat_schedules: the stretches the compile schedules are held over -----------------------------------------------

/// The stretches `xlat_schedules` holds the machine's state over, every compile schedule against the interpreter
/// (its module docs).
#[derive(Clone, Copy, Debug)]
pub enum Stretches {
    /// Family A's 04.08: boot and search, idle, the three calls.
    FamilyA,
    /// Family B's 03.10: boot and the first band scan, idle, the call at the full rate.
    FamilyB,
    /// Family B's 04.40: the start-up tune.
    Tune,
}

/// What `xlat_schedules` runs on a build: its trial's words and its stretches.
pub type Schedules = (&'static str, Stretches);

// --- the DSP programs' kernels (dsp_dual_pointer, dsp_soft_dual, dsp_bare_boot's kernel harness) ----------------------

/// Where a build's DSP program keeps the kernels the bare-harness trials call \[C: the image's code, read\].
#[derive(Clone, Copy, Debug)]
pub struct Kernels {
    /// The circular FIR's entry (v4's handler calls it): `dsp_dual_pointer`.
    pub circular_fir: u32,
    /// v2's discard path: `dsp_soft_dual`.
    pub discard: u32,
    /// The weighted-distance search: `dsp_soft_dual`.
    pub distance: u32,
    /// The decimating FIR, and the data word its output shift comes from (`T0 = word + 11`): `dsp_soft_dual`.
    pub decimating_fir: (u32, u32),
    /// The codec and equaliser entry points the kernel harness calls, each with its role \[S\] (`dsp_bare_boot`): A
    /// 04.08's and family B's (03.10's; the four B builds share their reached code) are known, family A's other
    /// build's not; `None` where none is known.
    pub harness: Option<&'static [(u32, &'static str)]>,
}

/// The kernel harness's entry points of A 04.08.
const HARNESS_A: [(u32, &str); 13] = [
    (0x82_2123, "speech subframe kernel"),
    (0x82_D782, "pitch search"),
    (0x82_0E88, "LPC order 10"),
    (0x82_C63F, "LPC/LSP second half"),
    (0x85_8598, "Viterbi add-compare-select"),
    (0x85_8616, "Viterbi add-compare-select"),
    (0x85_54A2, "FIR helper"),
    (0x85_5666, "FIR helper"),
    (0x01_CDB6, "burst squared-distance metric"),
    (0x01_D042, "burst energy and correlation"),
    (0x01_CF0F, "burst energy and correlation"),
    (0x01_D37A, "circular FIR"),
    (0x84_4226, "post-processing"),
];

/// The kernel harness's entry points of family B (the four B builds' reached code shared).
const HARNESS_B: [(u32, &str); 12] = [
    (0x82_2225, "speech subframe kernel"),
    (0x84_2B6D, "pitch search"),
    (0x82_0F8A, "LPC order 10"),
    (0x84_ADF1, "LPC/LSP second half"),
    (0x84_9903, "Viterbi add-compare-select"),
    (0x84_9981, "Viterbi add-compare-select"),
    (0x84_72CB, "FIR helper"),
    (0x84_748F, "FIR helper"),
    (0x01_9A70, "burst squared-distance metric"),
    (0x01_9CC0, "burst energy and correlation"),
    (0x01_9BC9, "burst energy and correlation"),
    (0x01_9FF8, "circular FIR"),
];

/// Family B's kernels: the four builds share their reached code.
const KERNELS_B: Kernels = Kernels {
    circular_fir: 0x01_9FF8,
    discard: 0x01_9A28,
    distance: 0x82_593F,
    decimating_fir: (0x84_75CC, 0x84A9),
    harness: Some(&HARNESS_B),
};

// --- dsp_image: the DSP image's record -------------------------------------------------------------------------------

/// What the measurements say of a build's DSP image, where they say it (`dsp_image`'s trials).
#[derive(Clone, Copy, Debug)]
pub struct DspFacts {
    /// The DSP region's end in flash.
    pub region_end: u32,
    /// Vector 0's target.
    pub vector0: u32,
    /// The copy table's flash address, its sections and bytes (04.08, 06.34).
    pub copy: Option<(u32, usize, u64)>,
    /// `main` (04.08).
    pub main: Option<u32>,
    /// The earlier analysis's reach: instructions, bytes summed, stops (06.34's bytes from its own run).
    pub earlier: Option<(usize, u64, usize)>,
    /// The differences from the earlier analysis in their order, on 04.08: per step, its change in instructions and in
    /// stops.
    pub categories: &'static [(&'static str, i64, i64)],
    /// The reading recorded at the time — the earlier analysis with its first three differences undone, the `b9-stop`
    /// step: instructions, stops.
    pub earlier_reading: Option<(usize, usize)>,
    /// The reset handler's zero-fill and paint ranges as recorded (04.08): the zero-fill `[start, mid]`, the paint
    /// `[mid, end]`.
    pub fills: Option<&'static [(u32, u32, u32)]>,
}

/// 04.08's zero-fill and paint ranges as recorded: the zero-fill `[start, mid]`, the paint `[mid, end]`.
const FILLS_0408: [(u32, u32, u32); 7] = [
    (0x80, 0x1A1E, 0x1FFF),
    (0x2000, 0x3FB6, 0x3FFF),
    (0x4000, 0x5F6D, 0x5FFF),
    (0x7000, 0xFECF, 0xFFFF),
    (0x2_0080, 0x2_1F33, 0x2_3FFF),
    (0x21_0080, 0x21_FBED, 0x21_FFFF),
    (0x20_8080, 0x20_F580, 0x20_FFFF),
];

/// Family B's: the region and vector 0 its builds share, nothing more recorded.
const DSP_IMAGE_B: DspFacts = DspFacts {
    region_end: 0x0108_0000,
    vector0: 0x0082_AB36,
    copy: None,
    main: None,
    earlier: None,
    categories: &[],
    earlier_reading: None,
    fills: None,
};

// --- xlat_offers ------------------------------------------------------------------------------------------------

/// A power-on tune the bench counts and its held point (`xlat_offers`).
#[derive(Clone, Copy, Debug)]
pub struct HeldTune {
    /// Whose tune, as text.
    pub tune: &'static str,
    /// The bench's held point: 0.2 guest seconds before the tune.
    pub held: u64,
}

// --- side_keys --------------------------------------------------------------------------------------------------

/// The walks of the side keys' trial and what they saw \[C:run\] (`side_keys`).
#[derive(Clone, Copy, Debug)]
pub struct SideKeys {
    /// Where the idle screen is looked at, its picture the one recorded: the idle screen from about 325 M.
    pub idle_at: u64,
    /// The idle screen's FNV-1a 64 over the glass's RGB888 rows.
    pub idle_fnv: u64,
    /// Right's presses.
    pub right: [u64; 3],
    /// The screen looked at after Right's second and third presses (a step and its FNV-1a 64): the clock's time with
    /// the hours selected (the second press took the note there), then the minutes selected (the third moved it).
    pub right_looks: [(u64, u64); 2],
    /// Left, End and Left again, each a step and its key.
    pub left_end_left: [(u64, &'static str); 3],
    /// The looks after each Left: the editor's soft keys (the bottom 16 rows: its cursor blinks above them).
    pub editor_at: [u64; 2],
    /// The look after End: the idle screen.
    pub back_at: u64,
}

// --- the internet row ---------------------------------------------------------------------------------------------

/// Where the internet row's cells end on one DSP (`internet_row`): the step each scenario's run passes at on the
/// build's die (its `SCN result PASS step=`), with the packet data the apps give the phone (`--net cs=4,slots=` as the
/// row says), as the row prints it. The row's budget for a cell is its end and two guest seconds, less than one TCP
/// retransmission stall; for Net test's connections nine more.
#[derive(Clone, Copy, Debug)]
pub struct InternetEnds {
    /// `internet-deck`: mix.test's deck, the content adapted.
    pub deck: u64,
    /// `internet-deck-served`: the same deck as served.
    pub served: u64,
    /// Where the firmware runs Java, Hello over the air: from the operator's server (`internet-ota`), and from a site
    /// of the internet, the content adapted (`internet-app`) and as served (`internet-app-served`).
    pub java: Option<[u64; 3]>,
    /// Where the firmware runs Java, Net test's connections to the canned echo, the relay on (`internet-jnet`).
    pub jnet: Option<u64>,
}

/// The internet row's ends on each DSP the build offers.
#[derive(Clone, Copy, Debug)]
pub struct Internet {
    /// Under the stand-in (`--dsp hle`); `None` where it is not offered.
    pub hle: Option<InternetEnds>,
    /// Under the DSP's own code (`--dsp lle`).
    pub lle: InternetEnds,
}

// --- lights -----------------------------------------------------------------------------------------------------

/// What the lights' trial holds a phone to (`lights`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightsCase {
    /// No lights of its own: the display's and the keypad's, lit together from power-on.
    Plain,
    /// Grips: its grips played while a call rings, and its keypad switched off.
    Grips,
    /// A torch: lit by holding `#`, and staying lit.
    Torch,
    /// A torch lit while `C` is held at the idle screen, and dark after it: the 1100's.
    HeldTorch,
    /// The display's and the keypad's, the keypad's switched on by the start-up a moment after the display's, lit
    /// together from then on: the 6020's keypad light is GenIO 19's, lit only with the display's, and its 05.22 sets
    /// the line 0.9 s after the display's light comes on \[C:run: the die rm30-v0522, LIGHTS at 27.6 M and 51.8 M
    /// steps\].
    Gated,
}

// --- the main loop's frame waits ---------------------------------------------------------------------------------

/// How the DSP's main loop waits for its frame compares (`lle_timing`): each wait arms `CTSIGPFTCITR1` ahead of FTC and
/// idles until v10's handler disarms it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameWaits {
    /// The waits a pass of the loop makes before it sleeps.
    pub per_pass: u64,
    /// The compare's matches before `main`'s first idle.
    pub before_idle: u64,
}

/// One build's row.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// The build's id in the catalogue (`"rh20-0408"`).
    pub id: &'static str,
    /// Its DSP program's family \[C: the images' code; every trial that tells the two apart\]; `None` for a program no
    /// trial's family models (the 7250's and the 5100's older generation of DSP software). A trial that branches on
    /// family A or B selects builds of A or B, never the rest.
    pub program: Option<ProgramFamily>,
    /// The die id `DSP_UPPIdR` answers on its default board's die (v3.01B2 `0x1131`, v3.5 `0x1130`, v2.2 `0x1120`,
    /// v1.1 `0x0120`) \[C\]: what the bare LLE rigs give the DSP (`lle_boot`, `lle_timing`).
    pub upp_id: u16,
    /// `DSP_DMIfCtrlR2`'s start value (v3 `0x50FC`; v2.2 `0x18FC`, or `0x187C` where the build keeps bank 7, as v1.1's
    /// does) \[C\]: what the MCU's start writes before the DSP's release (`lle_boot`, `lle_timing`).
    pub dmif_ctrl_r2: u16,
    /// The DSP-only batch's stretches (`lle_batch`).
    pub batch: Option<Batch>,
    /// Where the LLE machine's runs go (`lle_runs`).
    pub lle_runs: Option<LleRuns>,
    /// Its steps under LLE mode's timing and the frontier's pin (`lle_machine`).
    pub machine: Option<LleMachine>,
    /// Its pins in `Shadow` (`lle_shadow`; `lle_soak`'s 200 s table and its calibration's controls).
    pub shadow: Option<Shadow>,
    /// The 30-minute soak's pins and the L1 background task's addresses (`lle_soak`).
    pub soak: Option<Soak>,
    /// The keys to a tone of the Gallery (`lle_melodies`, `lle_sound`, `hle_audio`).
    pub gallery: Option<Gallery>,
    /// Where its audio chain is read and its constants (`hle_audio`).
    pub hle_audio: Option<HleAudio>,
    /// The sound's pins and where its audio chain is read (`lle_sound`).
    pub sound: Option<Sound>,
    /// How its MCU waits through the interleaved batch's first stretches (`lle_interleave`).
    pub mcu_wait: Option<McuWait>,
    /// Where its speech decoders finish a frame (`lle_codecs`).
    pub codecs: Option<Codecs>,
    /// Its AMR codec's entry points (`dsp_amr`); `None` where the build carries no AMR codec.
    pub amr: Option<Amr>,
    /// The noisy-channel rung's pins (`lle_ladder`): measured on RM-37 03.10 alone.
    pub noisy: Option<Noisy>,
    /// The pair-status tripwire in the GPRS attach (`lle_gprs`): its first site and the times it trips, where the
    /// build's packet path runs a pair whose two halves write one status bit (SPRU374G §2.2) \[C: the runs\]; `None`
    /// where it never trips or the attach does not run.
    pub pair_status: Option<(u32, u64)>,
    /// Where its uplink bursts reach the cell against their nominal instant, τ (64 a bit period), with its board's
    /// transmit lead (`lle_ladder`'s access rung, `lle_gprs` before the PDCH): `None` at it, timing 0; a build whose
    /// program places them elsewhere names where, its cause in its row.
    pub burst_timing: Option<i32>,
    /// Where its bursts on the PDCH reach the cell, τ (`lle_gprs`): 32, 2 quarter bits after the nominal instant, on
    /// the 8310's, the 3220's, the 5140's and the 6020's builds, whatever their other bursts' place \[C: the runs\]; the
    /// cause is not located \[U\]. `None`: at it, to within a sample.
    pub pdch_timing: Option<i32>,
    /// The speed measurement's stretches (the lab's `speed`).
    pub speed: Option<SpeedStretches>,
    /// The stretches `xlat_schedules` runs (`None`: the trial does not sample the build).
    pub schedules: Option<Schedules>,
    /// The web LLE boot's steps in LLE mode (`web_core`; and a family-B build), the cell on the air as the web app runs
    /// an LLE phone: past the DSP's release and its device sync (8–14 M steps), the MCU's start-up tune — the DSP's own
    /// synthesiser at work (RM-37 04.40's from 73.8 M to 193.5 M steps) — and the phone's registration through its own
    /// DSP code (the location update accepted at ~0.19–0.20 G steps) to the idle screen.
    pub web_lle_boot: Option<u64>,
    /// The snapshot plans sample it (`snapshot_plans`, and the A/B's `--long` leg: five plans on each of eleven builds
    /// — both RH-20 builds and RM-37's first on the DSP stand-in they were recorded on, and the 5140, the 7250i, the
    /// 3220, the 8310, both of the 3100's and both of the 6020's on the DSP's own code).
    pub snapshot_plans: bool,
    /// Where its DSP program keeps the kernels the bare-harness trials call; `None` until they are read (a build added
    /// has its row before its kernels are read, and the trials that call them run on the rows that have them).
    pub kernels: Option<Kernels>,
    /// The bench's held point before its power-on tune (`xlat_offers`); `None` where the bench holds none.
    pub held_tune: Option<HeldTune>,
    /// The side keys' walks and the screens recorded on them (`side_keys`): the 3220's two keys on one port line.
    pub side_keys: Option<SideKeys>,
    /// What `lights` holds the phone to: one build of each phone.
    pub lights: Option<LightsCase>,
    /// What the measurements say of its DSP image (`dsp_image`'s); `None` where none has read it.
    pub dsp_image: Option<DspFacts>,
    /// Where the internet row's cells end (`internet_row`); `None` where they were not measured.
    pub internet: Option<Internet>,
    /// The DSP's first receive window, its search's start, where it comes well after the DSP's release (the Series 30's
    /// MCU starts its stack after the power key's second) \[C:run\]: `lle_interleave` places its audits as far past it as
    /// the first generation's sit past 06.34's. `None`: placed by the release.
    pub search_at: Option<u64>,
    /// The main loop's frame waits where they are not the first generation's (one a pass, no match before `main`'s
    /// first idle) \[C:run: `lle_timing`\]. `None`: those.
    pub frame_waits: Option<FrameWaits>,
}

impl Facts {
    /// The row of a build with nothing measured on it: its id and its die's UPP generation's two values, no
    /// program family a trial models, no pin. Such a row may set over it what a trial holds the phone to — a case of
    /// the phone's own kind, not a value read on its die (`lights`). A row with something measured writes every field,
    /// so that a pin added to the table is decided on each such row.
    #[must_use]
    pub(crate) const fn unmeasured(id: &'static str, upp_id: u16, dmif_ctrl_r2: u16) -> Self {
        Facts {
            id,
            program: None,
            upp_id,
            dmif_ctrl_r2,
            batch: None,
            lle_runs: None,
            machine: None,
            shadow: None,
            soak: None,
            gallery: None,
            hle_audio: None,
            sound: None,
            mcu_wait: None,
            codecs: None,
            amr: None,
            noisy: None,
            pair_status: None,
            burst_timing: None,
            pdch_timing: None,
            speed: None,
            schedules: None,
            web_lle_boot: None,
            snapshot_plans: false,
            kernels: None,
            held_tune: None,
            side_keys: None,
            lights: None,
            dsp_image: None,
            internet: None,
            search_at: None,
            frame_waits: None,
        }
    }
}

/// NHL-4JX (the 7250i), MCU 05.41: its die's UPP generation's two values (UPP8M v2.2, the 6610i's), and the GPRS
/// attach's pair-status tripwire: its packet path is RM-37 03.10's two bytes later, the pair the same two instructions
/// (`SFTL AC0, #1` and `SFTL AR1, #-1` at `0x84D651` and `0x84D653`, 03.10's at `0x84D64F` and `0x84D651`, in the same
/// function with the same data addresses) \[C: the images' code\], tripped six times in the attach as on RM-37
/// \[C: `lle_gprs`\]. Its DSP program is laid out as family B's, but the trials that select family B's rows have not
/// measured it (it becomes `Some(B)` when they do: their pins name RM-37's addresses), and their pins are not read on
/// it. `lights` holds it as a plain phone.
pub static NHL4JX_0541: Facts = Facts {
    lights: Some(LightsCase::Plain),
    pair_status: Some((0x84_D653, 6)),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 3_202_088_960,
            served: 3_217_293_312,
            java: Some([2_935_750_656, 3_474_980_864, 3_474_980_864]),
            jnet: Some(4_106_223_616),
        },
    }),
    snapshot_plans: true,
    ..Facts::unmeasured("nhl4jx-v0541", 0x1120, 0x18FC)
};

/// NHM-7 (the 8310), MCU 06.20 (verified): its die's UPP generation's id (UPP8M v1.1) and the start value its MCU
/// writes to `DSP_DMIfCtrlR2` before the DSP's release, 0x187C, as the 3100's builds do \[C:run: the die nhm7-v0620\];
/// the internet row's ends, on a phone without Java; the GPRS attach's pair-status tripwire and its bursts' two places,
/// 16 τ (a quarter bit) after their nominal instant off the PDCH, whose cause is not located \[U\], and 32 on it
/// \[C: `lle_gprs`\]. Nothing else read. `lights` holds it as a plain phone.
pub static NHM7_0620: Facts = Facts {
    lights: Some(LightsCase::Plain),
    pair_status: Some((0x83_C758, 5)),
    burst_timing: Some(16),
    pdch_timing: Some(32),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_623_275_008,
            served: 2_646_605_824,
            java: None,
            jnet: None,
        },
    }),
    snapshot_plans: true,
    ..Facts::unmeasured("nhm7-v0620", 0x0120, 0x187C)
};

/// NPL-5 (the 5140), MCU 3.17 (brought up): its die's UPP generation's two values (UPP8M v3.5 in its 173-ball package,
/// the 3220's part, the 6220's v3 die), and where its bursts reach the cell: 32 τ (2 quarter bits) after their nominal
/// instant with the HELGO85's lead, which was fitted on the 3220's 06.22 \[C: `lle_ladder`\]. Its frame runs 2
/// quarter bits behind 06.22's against the same air (the CTSI's frame counter at the cell's frame boundary, camped:
/// 2 less in each of its two frame states) \[C: a run of each\], while it opens every transmit window at 06.22's
/// compare (`CTSITTR` 1,684: the same code reading the same initialised word, at `0x7093` against 06.22's `0x709A`)
/// and puts a burst's bits at the same sample of the stream: its 36 words of the ramp's lead (`0x70A1`, read at
/// `0x8636CE`) take the place of the first symbol's samples, which follow 06.22's 32 (`0x70A8`, at `0x864D53`)
/// \[C: the images' code; C: the lab's `rf-traffic`, the streams' phase steps aligned\]. The 2 quarter bits are its
/// receive alignment, whose constant is not located \[U\]. Its DSP program is the later generation's (the mailbox of
/// 250/500, the top bank), a family no trial models (`None`); the trials that need another pin select the rows that
/// have it. `lights` holds its torch.
pub static NPL5_0317: Facts = Facts {
    lights: Some(LightsCase::Torch),
    burst_timing: Some(32),
    pdch_timing: Some(32),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_571_370_496,
            served: 2_584_739_840,
            java: Some([2_599_419_904, 2_858_942_464, 2_858_942_464]),
            jnet: Some(3_322_675_200),
        },
    }),
    snapshot_plans: true,
    ..Facts::unmeasured("npl5-v0317", 0x1130, 0x50FC)
};

/// RH-18 (the 1100), MCU 8.11 (in bring-up): its die's id (UPP2M v1.0) and the start value its MCU writes to
/// `DSP_DMIfCtrlR2` before the DSP's release, 0x197C \[C:run: the die rh18-v0811, DSPMIF's writes logged: 0x0000, then
/// 0x197C and `DSP_DMIfCtrlR1` 0x0AA9\], as the 2300's 8.11 writes. Its DSP program is of a family no trial models
/// (`None`). Its DSP's first receive window at step 35,531,664, 16.3 M steps after its release (19,243,035) \[C:run:
/// `lle_rx`'s pace\]. Nothing else read: its torch has no light case yet.
pub static RH18_0811: Facts = Facts {
    lights: Some(LightsCase::HeldTorch),
    search_at: Some(35_531_664),
    ..Facts::unmeasured("rh18-v0811", 0x1201, 0x197C)
};

/// RH-19 (the 3100), MCU 06.31 (brought up): its die's UPP generation's id (UPP8M v2.2) and the start value its MCU
/// writes to `DSP_DMIfCtrlR2` before the DSP's release, 0x187C: bank 7 kept by the MCU, where the 6610i's and the
/// 7250i's 0x18FC give it to the DSP \[C:run: the die rh19-v0631, DSPMIF's writes logged\]; the internet row's ends; the
/// GPRS attach's pair-status tripwire \[C: `lle_gprs`\]. Nothing else read. `lights` holds it as a plain phone.
pub static RH19_0631: Facts = Facts {
    lights: Some(LightsCase::Plain),
    pair_status: Some((0x83_DEE7, 6)),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_858_156_032,
            served: 2_873_622_528,
            java: Some([2_593_652_736, 3_132_358_656, 3_132_358_656]),
            // This end moves by 7 s with any change that shifts the walk by some ms. The suite's first question is
            // awaited without the G of the browser's connection, and by the moment of the key that picture has settled
            // 6.3 to 6.5 s after it or 13.4 to 13.6 s. The question itself is up 0.6 to 0.7 s after the key in both
            // cases, so nothing is slower. The borders lie some 10 to 30 ms from the key [C:run: the key at each ms
            // from 30 before the picture to 60 after it].
            jnet: Some(3_612_606_464),
        },
    }),
    snapshot_plans: true,
    ..Facts::unmeasured("rh19-v0631", 0x1120, 0x187C)
};

/// RH-19 (the 3100), MCU 03.10 (brought up): as 06.31, the same start value \[C:run: the die rh19-v0310, DSPMIF's
/// writes logged\], the internet row's ends (Net test's the longest: it sets the app's connection first) and the GPRS
/// attach's pair-status tripwire \[C: `lle_gprs`\]. Nothing else read.
pub static RH19_0310: Facts = Facts {
    pair_status: Some((0x83_DC9E, 5)),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_869_428_224,
            served: 2_884_632_576,
            java: Some([2_529_951_744, 3_142_320_128, 3_142_320_128]),
            jnet: Some(4_404_019_200),
        },
    }),
    snapshot_plans: true,
    ..Facts::unmeasured("rh19-v0310", 0x1120, 0x187C)
};

/// RH-20 (the 6220), MCU 04.08.
pub static RH20_0408: Facts = Facts {
    id: "rh20-0408",
    program: Some(ProgramFamily::A),
    upp_id: 0x1131,
    dmif_ctrl_r2: 0x50FC,
    batch: Some(Batch {
        fork: 468_000_000,
        end: 480_000_000,
        audit: (470_000_000, 470_100_000),
        control: (470_000_000, 470_500_000),
        search: (14_000_000, 26_100_901),
        idle_scans: false,
        prefix: (0, 0),
    }),
    lle_runs: Some(LleRuns {
        sti_to: 27_000_000,
        saves: [10_700_000, 16_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 137_746_785,
        mid_boot: 10_750_000,
        variants_to: 11_500_000,
        frontier: FRONTIER_A,
    }),
    shadow: Some(Shadow {
        default: Some(ShadowPin {
            budget: SHADOW_DEFAULT_BUDGET,
            stop: None,
            rows: A0408_200M_ROWS,
            extras: A0408_200M_EXTRAS,
        }),
        far: ShadowPin {
            budget: SHADOW_FAR_BUDGET,
            stop: None,
            rows: A0408_200S,
            extras: A0408_EXTRAS_200S,
        },
        calibration: (0x0137_5732, 0x0137_5790),
        routing: 0x0004_057A,
    }),
    soak: Some(Soak {
        rows_soak: A0408_SOAK,
        extras_soak: A0408_EXTRAS_SOAK,
        probes_soak: 19,
        background: Some(BACKGROUND_0408),
    }),
    gallery: Some(Gallery {
        to_gallery: 4,
        to_tones: 3,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0x0084_690C,
        interp: 0x0001_E826,
        halve: false,
        dither: 0x0733,
        gain: 0x2D4F,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_A, REC_END, TAG_END, TAG_FRAMES],
        onsets_met: [false, false],
        chain: CHAIN_0408,
    }),
    mcu_wait: Some(McuWait::IdleLoop),
    codecs: Some(Codecs {
        amr_masked: 0x43_6415,
        decoded: 0x85_B6A2,
        homed: 0x85_B906,
        efr_copied: 0x82_AEA0,
    }),
    amr: Some(Amr {
        encode: 0x01_F8AB,
        decode: 0x01_FB61,
        switch: 0x85_187C,
        cod_amr: 0x43_6417,
    }),
    noisy: None,
    pair_status: None,
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SpeedStretches {
        busy: (14_000_000, 24_000_000),
        asleep: None,
        gated: (500_000, 8_000_000),
    }),
    schedules: Some((
        "boot and search, idle, the calls at FR, EFR and AMR 12.2",
        Stretches::FamilyA,
    )),
    web_lle_boot: Some(300_000_000),
    snapshot_plans: true,
    kernels: Some(Kernels {
        circular_fir: 0x01_D37A,
        discard: 0x01_CD6E,
        distance: 0x82_583D,
        decimating_fir: (0x85_57A3, 0x49B5),
        harness: Some(&HARNESS_A),
    }),
    held_tune: Some(HeldTune {
        tune: "the RH-20's 04.08",
        held: 88_400_000,
    }),
    side_keys: None,
    lights: Some(LightsCase::Plain),
    dsp_image: Some(DspFacts {
        region_end: 0x0109_0000,
        vector0: 0x0082_FE86,
        copy: Some((0x0101_F7E0, 7, 186_072)),
        main: Some(0x0084_B7C0),
        earlier: Some((34_819, 112_871, 19)),
        categories: &[
            ("compare-branch", 318, 2),
            ("reset-stops", -52, 0),
            ("b9-stop", -2, 0),
            ("guessed-lengths", 0, 0),
            // The soft-dual packets (`L3-SD-FAMILY`) open 387 instructions and close the 19 stops
            ("soft-dual", 387, -19),
        ],
        earlier_reading: Some((35_083, 21)),
        fills: Some(&FILLS_0408),
    }),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 2_900_885_504,
            served: 2_928_672_768,
            java: Some([3_168_272_384, 3_194_748_928, 3_194_748_928]),
            jnet: Some(3_641_442_304),
        }),
        lle: InternetEnds {
            deck: 2_892_234_752,
            served: 2_901_409_792,
            java: Some([3_175_088_128, 3_169_583_104, 3_169_583_104]),
            jnet: Some(3_590_586_368),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RH-20 (the 6220), MCU 06.34.
pub static RH20_0634: Facts = Facts {
    id: "rh20-0634",
    program: Some(ProgramFamily::A),
    upp_id: 0x1131,
    dmif_ctrl_r2: 0x50FC,
    batch: Some(Batch {
        fork: 116_000_000,
        end: 128_000_000,
        audit: (126_000_000, 126_100_000),
        control: (126_000_000, 126_500_000),
        search: (14_000_000, 29_792_244),
        idle_scans: false,
        prefix: (0, 0),
    }),
    lle_runs: Some(LleRuns {
        sti_to: 30_000_000,
        saves: [13_900_000, 20_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 141_047_820,
        mid_boot: 14_000_000,
        variants_to: 14_500_000,
        frontier: FRONTIER_A,
    }),
    shadow: Some(Shadow {
        default: None,
        far: ShadowPin {
            budget: SHADOW_FAR_BUDGET,
            stop: None,
            rows: A0634_200S,
            extras: A0634_EXTRAS_200S,
        },
        calibration: (0x0115_A874, 0x0115_A8E4),
        routing: 0x0301_68BA,
    }),
    soak: Some(Soak {
        rows_soak: A0634_SOAK,
        extras_soak: A0634_EXTRAS_SOAK,
        probes_soak: 15,
        background: None,
    }),
    gallery: Some(Gallery {
        to_gallery: 4,
        to_tones: 4,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0x0084_693A,
        interp: 0x0001_E8E4,
        halve: true,
        dither: 0x0733,
        gain: 0x2D4F,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_A, REC_END, TAG_END, TAG_FRAMES],
        onsets_met: [false, false],
        chain: CHAIN_0634,
    }),
    mcu_wait: Some(McuWait::CountingLoop),
    codecs: Some(Codecs {
        amr_masked: 0x43_64E3,
        decoded: 0x85_B719,
        homed: 0x85_B97D,
        efr_copied: 0x82_AEA0,
    }),
    amr: Some(Amr {
        encode: 0x01_F8E9,
        decode: 0x01_FB9F,
        switch: 0x84_F847,
        cod_amr: 0x43_64E5,
    }),
    noisy: None,
    pair_status: None,
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SpeedStretches {
        busy: (17_600_000, 27_600_000),
        asleep: None,
        gated: (500_000, 8_000_000),
    }),
    schedules: None,
    web_lle_boot: None,
    snapshot_plans: true,
    kernels: Some(Kernels {
        circular_fir: 0x01_D3A6,
        discard: 0x01_CD9A,
        distance: 0x82_583D,
        decimating_fir: (0x85_525C, 0x49B7),
        harness: None,
    }),
    held_tune: None,
    side_keys: None,
    lights: None,
    dsp_image: Some(DspFacts {
        region_end: 0x0109_0000,
        vector0: 0x0082_FE86,
        copy: Some((0x0101_F8B0, 7, 186_306)),
        main: None,
        earlier: Some((34_831, 112_955, 19)),
        categories: &[],
        earlier_reading: None,
        fills: None,
    }),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 2_901_934_080,
            served: 2_928_934_912,
            java: Some([3_211_526_144, 3_135_766_528, 3_135_242_240]),
            jnet: Some(3_616_538_624),
        }),
        lle: InternetEnds {
            deck: 2_910_060_544,
            served: 2_928_410_624,
            java: Some([3_253_993_472, 3_178_758_144, 3_178_758_144]),
            jnet: Some(3_602_907_136),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RH-37 (the 3220), MCU 06.22 (verified): its die's UPP generation's two values (UPP8M v3.5 in its 173-ball package,
/// the 6220's v3 die) and its decoders' ends (`lle_codecs`) — its DSP program is the later generation's (the mailbox of
/// 250/500, the top bank), a family no trial models (`None`); the trials that need another pin select the rows that
/// have it.
pub static RH37_0622: Facts = Facts {
    id: "rh37-v0622",
    program: None,
    upp_id: 0x1130,
    dmif_ctrl_r2: 0x50FC,
    batch: None,
    lle_runs: None,
    machine: None,
    shadow: None,
    soak: None,
    gallery: None,
    hle_audio: None,
    sound: None,
    mcu_wait: None,
    // the six's code at other addresses: the full rate's post-processing loop and homing answer, the drivers' 13-bit
    // mask; the enhanced full rate runs through the adaptive multi-rate's drivers, whose output is the AMR 12.2
    // decoder's, not 46.054's reference: none [C: the image's code, read; lle_codecs' runs]
    codecs: Some(Codecs {
        amr_masked: 0x43_62BF,
        decoded: 0x85_F42F,
        homed: 0x85_F693,
        efr_copied: 0,
    }),
    amr: None,
    noisy: None,
    pair_status: None,
    burst_timing: None,
    pdch_timing: Some(32),
    speed: None,
    schedules: None,
    web_lle_boot: None,
    snapshot_plans: true,
    kernels: None,
    held_tune: Some(HeldTune {
        tune: "the 3220's v06.22",
        held: 130_000_000,
    }),
    side_keys: Some(SideKeys {
        idle_at: 395_000_000,
        idle_fnv: 0x01DB_188B_A3FF_7EC8,
        right: [400_000_000, 420_000_000, 440_000_000],
        right_looks: [
            (435_000_000, 0x8A12_5E63_5857_8F32),
            (455_000_000, 0x5F19_8645_3442_4CA4),
        ],
        left_end_left: [(400_000_000, "left"), (430_000_000, "end"), (450_000_000, "left")],
        editor_at: [415_000_000, 465_000_000],
        back_at: 445_000_000,
    }),
    lights: Some(LightsCase::Grips),
    dsp_image: None,
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_609_381_376,
            served: 2_621_702_144,
            java: Some([2_639_265_792, 2_912_681_984, 2_912_681_984]),
            jnet: Some(3_241_410_560),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RH-64 (the 1600), MCU 07.02 (brought up): its die's UPP generation's id (UPP2M v2) and the start value its MCU
/// writes to `DSP_DMIfCtrlR2` before the DSP's release, 0x197C: bank 8 given to the DSP from the start, bank 7 kept
/// \[C:run: the die rh64-v0702, DSPMIF's writes logged\]. Its DSP's main loop waits for two frame compares a pass before
/// it sleeps: it arms `CTSIGPFTCITR1` 449 or 450 quarter bits ahead (`0x40652B`), idles, takes v10, arms it again and
/// idles once more, and each compare matches at the FTC it was armed for; the compare has matched once before `main`'s
/// first idle \[C:run: `lle_timing`'s compare trace, phases A and B\]. The MCU releases its DSP at step 19,898,658;
/// the DSP's boot reaches `main`'s first idle at step 45,768,155 (4,852,696 instructions), and its first receive
/// window opens at step 49,652,977 \[C:run: `c55x_replay`'s machine-boot and machine-sync traces\]. `lights` holds it as a
/// plain phone.
pub static RH64_0702: Facts = Facts {
    lights: Some(LightsCase::Plain),
    search_at: Some(49_652_977),
    frame_waits: Some(FrameWaits {
        per_pass: 2,
        before_idle: 1,
    }),
    ..Facts::unmeasured("rh64-v0702", 0x2201, 0x197C)
};

/// RM-30 (the 6020), MCU 05.22 (brought up): its die's UPP generation's id (UPP8M v4.3) and the start value its MCU
/// writes to `DSP_DMIfCtrlR2` before the DSP's release, 0x50FC, as the 3220's and the 5140's builds do \[C:run: the die
/// rm30-v0522, DSPMIF's writes logged\]. `lights` holds its keypad's light to the display's once its start-up has set
/// the keypad's line. Its internet cells run under the DSP's own code alone: the stand-in has not been admitted for its
/// DSP program \[C:run: the internet row's cells on its die, each `SCN result PASS step=`\].
pub static RM30_0522: Facts = Facts {
    lights: Some(LightsCase::Gated),
    snapshot_plans: true,
    pdch_timing: Some(32),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_584_215_552,
            served: 2_596_012_032,
            java: Some([2_612_002_816, 2_880_438_272, 2_880_438_272]),
            jnet: Some(3_518_234_624),
        },
    }),
    ..Facts::unmeasured("rm30-v0522", 0x2142, 0x50FC)
};

/// RM-30 (the 6020), MCU 03.52 (brought up): as 05.22, the same start value \[C:run: the die rm30-v0352, DSPMIF's
/// writes logged\]. Its internet cells run under the DSP's own code alone, as 05.22's \[C:run: their scenarios on its
/// die, each `SCN result PASS step=`\]. Nothing else read.
pub static RM30_0352: Facts = Facts {
    snapshot_plans: true,
    pdch_timing: Some(32),
    internet: Some(Internet {
        hle: None,
        lle: InternetEnds {
            deck: 2_606_759_936,
            served: 2_618_818_560,
            java: Some([2_647_130_112, 2_907_176_960, 2_907_176_960]),
            jnet: Some(3_553_361_920),
        },
    }),
    ..Facts::unmeasured("rm30-v0352", 0x2142, 0x50FC)
};

/// RM-37 (the 6610i), MCU 03.10.
pub static RM37_0310: Facts = Facts {
    id: "rm37-0310",
    program: Some(ProgramFamily::B),
    upp_id: 0x1120,
    dmif_ctrl_r2: 0x18FC,
    batch: Some(batch_b((4, 482))),
    lle_runs: Some(LleRuns {
        sti_to: 12_000_000,
        saves: [8_500_000, 150_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 135_588_609,
        mid_boot: 8_550_000,
        variants_to: 9_000_000,
        frontier: FRONTIER_B,
    }),
    shadow: Some(shadow_b(
        (0x0137_1C6E, 0x0137_1CCC),
        0x0004_31CA,
        Some(ShadowPin {
            budget: 120_000_000,
            stop: None,
            rows: FAMILY_B_120M_ROWS,
            extras: FAMILY_B_120M_EXTRAS,
        }),
    )),
    soak: Some(Soak {
        rows_soak: RM37_0310_SOAK,
        extras_soak: FAMILY_B_EXTRAS_SOAK,
        probes_soak: 17,
        background: None,
    }),
    gallery: Some(Gallery {
        to_gallery: 7,
        to_tones: 2,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0,
        interp: 0x0001_B340,
        halve: false,
        dither: 0x16C8,
        gain: 0x32D6,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_B],
        onsets_met: [false, true],
        chain: CHAIN_RM37,
    }),
    mcu_wait: Some(McuWait::IdleLoop),
    codecs: Some(Codecs {
        amr_masked: 0,
        decoded: 0x84_C160,
        homed: 0x84_C3C4,
        efr_copied: 0x84_67AE,
    }),
    amr: None,
    noisy: Some(Noisy {
        rxqual_2800: &[1, 1, 2, 0, 1, 0],
        // one block more in the run with 0.4.6, not bisected [C:run]
        bler_46000: (1, 129),
    }),
    pair_status: Some((0x84_D651, 6)),
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SPEED_RM37),
    schedules: Some(("boot and the first band scan, idle, the call at FR", Stretches::FamilyB)),
    web_lle_boot: None,
    snapshot_plans: true,
    kernels: Some(KERNELS_B),
    held_tune: None,
    side_keys: None,
    lights: Some(LightsCase::Plain),
    dsp_image: Some(DSP_IMAGE_B),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 3_138_650_112,
            served: 3_164_864_512,
            java: Some([2_867_855_360, 3_419_668_480, 3_419_668_480]),
            jnet: Some(3_884_449_792),
        }),
        lle: InternetEnds {
            deck: 3_202_088_960,
            served: 3_217_293_312,
            java: Some([2_922_643_456, 3_474_194_432, 3_474_194_432]),
            jnet: Some(4_105_961_472),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RM-37 (the 6610i), MCU 04.10.
pub static RM37_0410: Facts = Facts {
    id: "rm37-0410",
    program: Some(ProgramFamily::B),
    upp_id: 0x1120,
    dmif_ctrl_r2: 0x18FC,
    batch: Some(batch_b((4, 476))),
    lle_runs: Some(LleRuns {
        sti_to: 12_000_000,
        saves: [8_500_000, 150_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 135_588_609,
        mid_boot: 8_550_000,
        variants_to: 9_000_000,
        frontier: FRONTIER_B,
    }),
    shadow: Some(shadow_b((0x0137_261A, 0x0137_2678), 0x0004_31CE, None)),
    soak: Some(Soak {
        rows_soak: RM37_0410_SOAK,
        extras_soak: FAMILY_B_EXTRAS_SOAK,
        probes_soak: 18,
        background: None,
    }),
    gallery: Some(Gallery {
        to_gallery: 7,
        to_tones: 2,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0,
        interp: 0x0001_B340,
        halve: false,
        dither: 0x16C8,
        gain: 0x32D6,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_B],
        onsets_met: [false, true],
        chain: CHAIN_RM37,
    }),
    mcu_wait: Some(McuWait::IdleLoop),
    codecs: Some(Codecs {
        amr_masked: 0,
        decoded: 0x84_C160,
        homed: 0x84_C3C4,
        efr_copied: 0x84_67AE,
    }),
    amr: None,
    noisy: None,
    pair_status: Some((0x84_D651, 6)),
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SPEED_RM37),
    schedules: None,
    web_lle_boot: None,
    snapshot_plans: false,
    kernels: Some(KERNELS_B),
    held_tune: None,
    side_keys: None,
    lights: None,
    dsp_image: Some(DSP_IMAGE_B),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 3_138_650_112,
            served: 3_164_864_512,
            java: Some([2_867_593_216, 3_419_668_480, 3_419_668_480]),
            jnet: Some(3_884_449_792),
        }),
        lle: InternetEnds {
            deck: 3_202_088_960,
            served: 3_217_293_312,
            java: Some([2_922_643_456, 3_474_194_432, 3_474_194_432]),
            jnet: Some(4_105_961_472),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RM-37 (the 6610i), MCU 04.20.
pub static RM37_0420: Facts = Facts {
    id: "rm37-0420",
    program: Some(ProgramFamily::B),
    upp_id: 0x1120,
    dmif_ctrl_r2: 0x18FC,
    batch: Some(batch_b((4, 476))),
    lle_runs: Some(LleRuns {
        sti_to: 12_000_000,
        saves: [8_500_000, 150_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 135_588_609,
        mid_boot: 8_550_000,
        variants_to: 9_000_000,
        frontier: FRONTIER_B,
    }),
    shadow: Some(shadow_b((0x0137_461E, 0x0137_467C), 0x0004_3386, None)),
    soak: Some(Soak {
        rows_soak: RM37_0410_SOAK,
        extras_soak: FAMILY_B_EXTRAS_SOAK,
        probes_soak: 18,
        background: None,
    }),
    gallery: Some(Gallery {
        to_gallery: 7,
        to_tones: 2,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0,
        interp: 0x0001_B340,
        halve: false,
        dither: 0x16C8,
        gain: 0x32D6,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_B],
        onsets_met: [false, true],
        chain: CHAIN_RM37,
    }),
    mcu_wait: Some(McuWait::IdleLoop),
    codecs: Some(Codecs {
        amr_masked: 0,
        decoded: 0x84_C160,
        homed: 0x84_C3C4,
        efr_copied: 0x84_67AE,
    }),
    amr: None,
    noisy: None,
    pair_status: Some((0x84_D651, 6)),
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SPEED_RM37),
    schedules: None,
    web_lle_boot: None,
    snapshot_plans: false,
    kernels: Some(KERNELS_B),
    held_tune: None,
    side_keys: None,
    lights: None,
    dsp_image: Some(DSP_IMAGE_B),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 3_139_174_400,
            served: 3_165_388_800,
            java: Some([2_868_117_504, 3_420_717_056, 3_420_717_056]),
            jnet: Some(3_884_711_936),
        }),
        lle: InternetEnds {
            deck: 3_202_088_960,
            served: 3_217_555_456,
            java: Some([2_935_750_656, 3_474_980_864, 3_474_980_864]),
            jnet: Some(4_106_223_616),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RM-37 (the 6610i), MCU 04.40.
pub static RM37_0440: Facts = Facts {
    id: "rm37-0440",
    program: Some(ProgramFamily::B),
    upp_id: 0x1120,
    dmif_ctrl_r2: 0x18FC,
    batch: Some(batch_b((4, 476))),
    lle_runs: Some(LleRuns {
        sti_to: 12_000_000,
        saves: [8_500_000, 150_000_000, 300_000_000],
        probe: Probe::Answered,
    }),
    machine: Some(LleMachine {
        control_reset: 135_588_609,
        mid_boot: 8_550_000,
        variants_to: 9_000_000,
        frontier: FRONTIER_B,
    }),
    shadow: Some(shadow_b((0x0137_4596, 0x0137_45F4), 0x0004_3386, None)),
    soak: Some(Soak {
        rows_soak: RM37_0440_SOAK,
        extras_soak: FAMILY_B_EXTRAS_SOAK,
        probes_soak: 19,
        background: None,
    }),
    gallery: Some(Gallery {
        to_gallery: 7,
        to_tones: 2,
    }),
    hle_audio: Some(HleAudio {
        ring_write: 0,
        interp: 0x0001_B340,
        halve: false,
        dither: 0x16C8,
        gain: 0x32D6,
    }),
    sound: Some(Sound {
        pending: &[TUNES_END, LIGHTS_B],
        onsets_met: [false, true],
        chain: CHAIN_RM37,
    }),
    mcu_wait: Some(McuWait::IdleLoop),
    codecs: Some(Codecs {
        amr_masked: 0,
        decoded: 0x84_C160,
        homed: 0x84_C3C4,
        efr_copied: 0x84_67AE,
    }),
    amr: None,
    noisy: None,
    pair_status: Some((0x84_D651, 6)),
    burst_timing: None,
    pdch_timing: None,
    speed: Some(SPEED_RM37),
    schedules: Some(("the start-up tune", Stretches::Tune)),
    web_lle_boot: Some(260_000_000),
    snapshot_plans: false,
    kernels: Some(KERNELS_B),
    held_tune: None,
    side_keys: None,
    lights: None,
    dsp_image: Some(DSP_IMAGE_B),
    internet: Some(Internet {
        hle: Some(InternetEnds {
            deck: 3_139_174_400,
            served: 3_165_388_800,
            java: Some([2_868_117_504, 3_420_717_056, 3_420_717_056]),
            jnet: Some(3_884_711_936),
        }),
        lle: InternetEnds {
            deck: 3_202_088_960,
            served: 3_217_293_312,
            java: Some([2_935_750_656, 3_474_980_864, 3_474_980_864]),
            jnet: Some(4_106_223_616),
        },
    }),
    search_at: None,
    frame_waits: None,
};

/// RM-4 (the 2300), MCU 8.11 (in bring-up): its die's id (UPP2M v1.0) and the start value its MCU writes to
/// `DSP_DMIfCtrlR2` before the DSP's release, 0x197C \[C:run: the die rm4-v0811, DSPMIF's writes logged: 0x0000, then
/// 0x197C and `DSP_DMIfCtrlR1` 0x0AA9\], as the 1600's 7.02 writes. Its DSP program is the Series 30's later head
/// (`ngfxe_fw_mcu::dsp::late`), a family no trial models (`None`). Its DSP's first receive window at step 40,737,881,
/// 16.4 M steps after its release (24,356,984) \[C:run: `c55x_replay`'s machine-sync trace\]. `lights` holds it as a
/// plain phone.
pub static RM4_0811: Facts = Facts {
    lights: Some(LightsCase::Plain),
    search_at: Some(40_737_881),
    ..Facts::unmeasured("rm4-v0811", 0x1201, 0x197C)
};

/// The row of the build `id`, where the family has one.
#[must_use]
pub fn row(id: &str) -> Option<&'static Facts> {
    FACTS.iter().copied().find(|f| f.id == id)
}

/// The program family of the build `id`'s DSP program, where its row says it (`None`: no row, or a program no trial's
/// family models): what a trial that branches on family A or B reads, never the build's product.
#[must_use]
pub fn family_of(id: &str) -> Option<ProgramFamily> {
    row(id).and_then(|f| f.program)
}

/// The row of the build `id`, which a trial running on it needs.
///
/// # Panics
/// When the family has no row for it (`src/upp.rs` here is where it goes).
#[must_use]
pub fn facts(id: &str) -> &'static Facts {
    row(id).unwrap_or_else(|| panic!("{id}: no row in ngfxe-trial-builds' src/upp.rs"))
}

/// The family's rows, in the catalogue's order.
pub static FACTS: &[&Facts] = &[
    &NHL4JX_0541,
    &NHM7_0620,
    &NPL5_0317,
    &RH18_0811,
    &RH19_0631,
    &RH19_0310,
    &RH20_0408,
    &RH20_0634,
    &RH37_0622,
    &RH64_0702,
    &RM30_0522,
    &RM30_0352,
    &RM37_0310,
    &RM37_0410,
    &RM37_0420,
    &RM37_0440,
    &RM4_0811,
];
