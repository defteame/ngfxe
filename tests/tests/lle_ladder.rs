// SPDX-License-Identifier: MPL-2.0

//! The radio ladder on the tested builds' dies (long tier, `--ignored`; up to 400 M steps a run, 1 G a scenario; a loud
//! skip without the dies). The machine is `Rig::on_air`'s (LLE mode, the network on, the MDI transcript recorded) on
//! the default cell (GSM900 ARFCN 62, BSIC 13, −62 dBm; combination IV on TS0, the SDCCH/8 on TS1). The DSP hears the
//! cell where its RF die is tuned (`ngfxe_node_upp::lle::air`) and transmits through its own modulator to the
//! network's receiver (`ngfxe_bts::uplink`). Each rung checks what the DSP tells the MCU and what the network heard
//! against what the network sent and the MCU handed the DSP:
//!
//! 1. heard: the cell's bursts reach the MFI, none outside the frame on the air;
//! 2. the band scan (`ALL_RSSI_RESULTS`): the cell's carrier first, within ±4 dB of its level; every other carrier at
//!    the floor (−100 dBm or below);
//! 3. FCCH and SCH: the search list names the carrier first; an SCH record (`RECEIVED_BLOCK` LC `0x40`, status 0) with
//!    the cell's BSIC, its reduced frame number agreeing with an SCH frame number at most two frames before the air's
//!    at the post;
//! 4. BCCH: the MCU configures the carrier's BCCH; SI 1–4 each reach the MCU intact (the network's 23 octets);
//! 5. camped: the MCU's `MSI` after the system information, the paging fill intact, `RSSI_RESULTS` within ±3 dB of
//!    the cell's level (the bars);
//! 6. access: the MCU's `IDLE_RA`; the network decodes that RA from the access burst, every burst at timing 0 (a
//!    handset at no distance); the DSP's `RA_INFO` with that RA;
//! 7. assignment: the IMMEDIATE ASSIGNMENT for that RA reaches the MCU intact, and the MCU configures the SDCCH/8 it
//!    names;
//! 8. the registration: every block the MCU hands the DSP (`SEND_BLOCK`, the SDCCH and its SACCH) reaches the network
//!    as exactly that block; LU ACCEPT, MM INFORMATION and the CHANNEL RELEASE reach the MCU intact, then its DISC,
//!    and it goes back on the CCCH;
//! 9. the measurement reports: every valid one reports the cell's RXLEV (49, within 2) and RXQUAL 0;
//! 10. idle, DRX: the MCU configures its paging block; the DSP reads it early, from two of its four bursts, labels it
//!     with the block's last frame and posts it in the frame of its second (pinned);
//! 11. paged: on the host's short message at [`SMS_AT`], the PAGING REQUEST reaches the MCU intact in its paging
//!     block, the MCU answers (`IDLE_RA` with a paging cause), its PAGING RESPONSE reaches the network, and the message
//!     is delivered (the MCU's RP-ACK);
//! 12. the UEM's Tx-synchronised VBAT sample: a burst takes an armed sample (`UEMID1R` bit 12).
//!
//! Two machines a build climb every rung: LLE mode's own timing (`DspTiming::UPP8M`, `own_machine`) and the comparison
//! machine with no memory waits (`DspTiming::NONE`, the core's default clock before DSPPLL locks).
//! `NGFXE_LLE_TIMING` (`ngfxe_tests::timing`, for region scans) replaces LLE mode's own timing; the pins hold for that
//! timing only. The other trials: `noisy`, `shadow_air`, `fast_path` and `scenario`.
//!
//! The trials print only counts, steps, frame numbers, carriers, levels and blocks of the virtual cell and test SIM.

#[path = "lle_ladder/ladder.rs"]
mod ladder;
#[path = "lle_ladder/noisy.rs"]
mod noisy;
#[path = "lle_ladder/report.rs"]
mod report;
#[path = "lle_ladder/rungs.rs"]
mod rungs;
#[path = "lle_ladder/variants.rs"]
mod variants;

use ladder::{run, run_with};
use noisy::noisy;
use report::{report, report_net, tune_schedule, tune_secs};
use rungs::{comparison, own_machine};
use variants::{fast_path, scenario, shadow_air};

use ngfxe_tests::scn;
use ngfxe_tests::timing;

use ngfxe_assembly::Assembled;
use ngfxe_bts::AirConfig;
use ngfxe_dsp::shadow::{Class, Key};
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_emu_machine::{Audit, RunStop};
use ngfxe_gsm::coding::sch::SchInfo;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, lc, midi, res};
use ngfxe_mdi::transcript::{Dir, Record};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::Noisy;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{self, Keeping, Rig, upp};
use ngfxe_um::modem::channel::rxqual;
use ngfxe_vnet::{AirL2, Effects, L2Block, NetConfig, UmBlock, UmChan, Vnet, VnetCell};

/// A frame of the step clock (26 MHz).
const FRAME: u64 = 120_000;
/// The level the floor reads at most, dBm.
const FLOOR_DBM: i16 = -100;
/// The test SIM's IMSI as a mobile identity (44.018 §10.5.1.4: 001010123456789, the length octet first).
const IMSI_IE: [u8; 9] = [0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98];
/// The cell's RXLEV: −62 dBm (45.008 §8.1.4).
const CELL_RXLEV: u8 = 49;

/// How far a run goes: past the registration and the paged short message on both machines (06.34's is the latest: its
/// access request at 154.2 M steps, its message delivered by 290 M).
const BUDGET: u64 = 400_000_000;
/// The host's short message (`--sms-in`): after every build's registration and paging block configure.
const SMS_AT: u64 = 260_000_000;
/// The noisy-channel rung's runs, and their short message.
const NOISY_BUDGET: u64 = 400_000_000;
const NOISY_SMS_AT: u64 = 240_000_000;
/// The noisy-channel rung's raw bit-error rates, ppm, fixed before the runs: none, then the middle of each RXQUAL
/// class's test range (`ngfxe_um::modem::channel::RXQUAL_TEST_PPM`, 45.008 §8.2.4).
const NOISY_PPM: [u32; 9] = [0, 500, 2_800, 5_750, 11_500, 23_000, 46_000, 93_000, 175_000];

/// A measurement report the MCU handed the DSP (44.018 §9.1.21, its Measurement Results §10.5.2.20).
#[derive(Copy, Clone, Debug)]
struct Meas {
    at: u64,
    valid: bool,
    rxlev_full: u8,
    rxqual_full: u8,
    rxqual_sub: u8,
}

/// What a run told the MCU, by rung.
#[derive(Default, Debug)]
struct Ladder {
    /// Samples of the cell's bursts heard, and samples heard outside the frame on the air.
    heard: (u64, u64),
    /// The first band scan's answer: its step, its first carrier and level, the highest other level.
    scan: Option<(u64, u16, i16, i16)>,
    /// The search list after the scan: its first carrier.
    search: Option<u16>,
    /// The first good SCH record: step, BSIC, frame number, whether its reduced frame number agrees, the air's frame
    /// at its post.
    sch: Option<(u64, u8, u32, bool, u64)>,
    /// SCH records with another status.
    sch_bad: u32,
    /// The MCU's configuration of the BCCH (step).
    bcch_cfg: Option<u64>,
    /// BCCH blocks reported and intact; the step each of SI 1–4 first arrived intact.
    bcch: (u32, u32),
    si: [Option<u64>; 4],
    /// The MCU's `MSI` (step).
    msi: Option<u64>,
    /// The start-up tune: the MCU's first play request, and the DSP's first song end after it.
    tune: (Option<u64>, Option<u64>),
    /// CCCH blocks: reported, intact (the fill, or an assignment or a page for this handset).
    ccch: (u32, u32),
    /// The serving level of every `RSSI_RESULTS`.
    rssi: Vec<i8>,
    /// The MCU's `IDLE_RA`s: step, RA, mode and delay (`[?][mode][RA][delay]`, `ngfxe_dsp_hle_mdi::hle`'s reading).
    idle_ra: Vec<(u64, u8, u8, u8)>,
    /// The DSP's `RA_INFO`s: step, RA, frame number.
    ra_info: Vec<(u64, u8, u32)>,
    /// Each IMMEDIATE ASSIGNMENT reaching the MCU intact for one of the handset's access bursts: step, RA, the
    /// SDCCH's timeslot and subchannel.
    ia: Vec<(u64, u8, u8, u8)>,
    /// The MCU's configurations of an SDCCH/8: step, timeslot, subchannel.
    sdcch_cfg: Vec<(u64, u8, u8)>,
    /// The blocks the MCU handed the DSP: step, logical channel, the 23 octets.
    sends: Vec<(u64, u8, L2Block)>,
    /// Layer-3 messages on the SDCCH, down to the MCU and up from `SEND_BLOCK`: step, protocol discriminator,
    /// message type.
    dl_l3: Vec<(u64, u8, u8)>,
    ul_l3: Vec<(u64, u8, u8)>,
    /// The MCU's DISC on the SDCCH (step).
    disc: Option<u64>,
    /// The MCU's configurations back on the CCCH after an SDCCH, and of its paging block (with the block).
    back_cfg: Vec<u64>,
    paging_cfg: Vec<(u64, u8)>,
    /// Each PAGING REQUEST for the subscriber reaching the MCU intact (step).
    pages: Vec<u64>,
    /// The measurement reports.
    meas: Vec<Meas>,
    /// The frame numbers the DSP gave its BCCH and CCCH blocks less the air's at their post: each new difference, with
    /// the step it first held at.
    offsets: Vec<(i64, u64)>,
    /// The same blocks against the network's block ending in the frame on the air at the post (a block is posted in
    /// the frame of its last burst): blocks that end there, those intact, and blocks posted in a frame that ends none
    /// (the DSP's window straddling the air's blocks).
    air: (u32, u32, u32),
    /// Blocks posted after the second change in `offsets` (the paging block read early in DRX, or LLE mode's second
    /// slip), left out of `air`.
    air_later: u32,
}

/// The network's side and the handset's transmitter at a run's end.
#[derive(Default, Debug)]
struct Net {
    /// The burst front end's counts.
    stats: ngfxe_bts::AirStats,
    /// The uplink blocks it handed the engine (the last 64, oldest first).
    ups: Vec<(UmBlock, L2Block)>,
    /// The uplink bursts' timing range, τ.
    timing: Option<(i32, i32)>,
    /// The last access burst's RA.
    last_ra: Option<u8>,
    /// The engine's counts.
    rach: u32,
    assign: u32,
    lu_accept: u32,
    release: u32,
    page: u32,
    sms_mt: u32,
    /// The UEM's bursts reported and burst samples taken.
    tx_bursts: u64,
    adc_samples: u64,
    /// The MFI's TX windows and samples from an empty FIFO; the coder's blocks checked, good, encoded.
    tx_windows: u64,
    tx_underrun: u64,
    coder: (u64, u64, u64),
}

/// A `Shadow` run's comparator at its end: for each class that saw a record, its name, whether it is a radio class
/// (`radio_class`) and its counts (predicted, posted, paired, mismatched, out of the window, missing, extra, pending
/// predicted and posted); whether a record fell in a class the evidence map lacks; the node's report.
#[derive(Default, Debug)]
struct Table {
    rows: Vec<(String, bool, [u64; 9])>,
    unmapped: bool,
    report: String,
}

/// The builds whose rungs aren't read yet: the 8310, whose DSP program is older than every family's here. It labels the
/// paging block's frames otherwise, its bursts come at two instants a quarter bit apart, and its receiver's absolute gain
/// isn't measured, so its scan reads the cell 5 dB weak \[C:run\]. Nor does the stand-in know the program, for `Shadow`.
/// The scenarios run on them on both timings: the registration and a short message each way.
const NO_RUNGS: &[&str] = &["nhm7-v0620"];

fn main() {
    let mut trials = Vec::new();
    for build in rig::builds().into_iter().filter(|b| !NO_RUNGS.contains(b)) {
        for (kind, name) in [
            (
                0u8,
                format!(
                    "lle_ladder {build}: LLE mode's timing -- SI 1-4, camped, the access burst, the assignment, the \
                     registration, DRX, paged; the start-up tune on time (--ignored)"
                ),
            ),
            (
                1,
                format!(
                    "lle_ladder {build}: the no-wait timing -- SI 1-4, camped, the access burst, the assignment, the \
                     registration, DRX, paged (--ignored)"
                ),
            ),
        ] {
            trials.push(trial::on_die(&name, build, true, move |c| {
                if kind == 0 {
                    own_machine(build, c)?;
                } else {
                    comparison(build, c)?;
                }
                Ok(())
            }));
        }
    }
    // the noisy-channel rung on the builds with its pins (RM-37 03.10)
    let pinned = ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.noisy.as_ref());
    for (b, ppm) in pinned.iter().flat_map(|b| NOISY_PPM.map(|ppm| (*b, ppm))) {
        let build = b.name;
        let name = format!(
            "lle_ladder {build}: the noisy-channel rung at {ppm} ppm raw bit errors -- the block error rate, the \
             reported RXQUAL (--ignored)"
        );
        let pins = *b.pins;
        trials.push(trial::on_die(&name, build, true, move |c| noisy(build, pins, ppm, c)));
    }
    // Shadow over the air: the builds the stand-in can run beside (the first DSP generation's)
    for build in ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_dsp_generation()
        .ids()
        .into_iter()
        .filter(|b| !NO_RUNGS.contains(b))
    {
        let name = format!(
            "lle_ladder {build}: Shadow over the air, the no-wait timing -- the radio-independent classes paired, \
             no field mismatched (--ignored)"
        );
        trials.push(trial::on_die(&name, build, true, move |c| shadow_air(build, c)));
    }
    // the fast path over the air: the first build of each DSP program
    for build in ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_per_program()
        .ids()
    {
        let name = format!(
            "lle_ladder {build}: the fast path over the air -- the variants past the SDCCH, the full audit across the \
             access burst (--ignored)"
        );
        trials.push(trial::on_die(&name, build, true, move |c| fast_path(build, c)));
    }
    // the scenarios on both machines
    for (timing, which) in [
        (DspTiming::UPP8M, "LLE mode's timing"),
        (DspTiming::NONE, "the no-wait timing"),
    ] {
        for build in rig::builds() {
            for name in ["boot-idle", "sms-in", "sms-out"] {
                let title = format!(
                    "lle_ladder {build}: the scenarios on {which} -- {name} against the scenarios' goldens (--ignored)"
                );
                trials.push(trial::on_die(&title, build, true, move |c| {
                    scenario(build, name, timing, c)
                }));
            }
        }
    }
    trial::run_within_jobs(trials);
}
