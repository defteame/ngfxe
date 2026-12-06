// SPDX-License-Identifier: MPL-2.0

//! The lab: instruments run by hand for the DSP's speed, LLE, GPRS, soak and sound measurements, coverage and
//! translator replays. The checks build and lint them but never run them as tests: what an instrument prints is a
//! finding, not a verdict.
//!
//! ```text
//! ngfxe-lab INSTRUMENT [FILTER] [--list] [--exact] [--test-threads N] …   a measurement's runs (libtest-mimic's
//!                                                                         arguments: a filter, --list, …)
//! ngfxe-lab worlds [--out DIR] [--only NAME,…] [--records N]              the recorded worlds the translator's gates
//!                                                                         replay (`cargo xtask xlat-web worlds`)
//! ngfxe-lab xlat COMMAND …                                                the translator over a world: replay, A/B,
//!                                                                         the blocks' code
//! ```
//!
//! The instruments ([`INSTRUMENTS`]) are `libtest-mimic` trials, so a filter picks a build or a kind (`ngfxe-lab soak
//! cadence`, `ngfxe-lab receive rm37-0310`), at most `NGFXE_JOBS` run at a time, and a build without its die is listed
//! as absent. Each module's docs say what it measures, its knobs and the profile a measurement takes; knobs are read by
//! the trials' readers ([`ngfxe_tests::knob`]: a step budget, a count, a list). One knob is the lab's:
//! `NGFXE_LAB_BUILDS` ([`builds`]).
//!
//! The rigs come from the trials' library (`ngfxe-tests`), so a gate and the instrument that measures around it read
//! one source.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the lab's commands print their usage and what they measured"
)]

use std::process::ExitCode;

use ngfxe_testkit::trial::{self, Arguments, Trial};
use ngfxe_tests::knob;

/// The runs a speed measurement takes the fastest of (`speed`, `dsp-speed`): `NGFXE_SPEED_REPS`, default 3.
fn speed_reps() -> u64 {
    knob::count("NGFXE_SPEED_REPS", 3)
}

/// The builds `receive`, `rf-traffic` and `mdi` run on: those `NGFXE_LAB_BUILDS` lists (a comma list, any build in the
/// dies' cache), else `default`. A filter picks among a run's trials; this names builds no default list holds.
fn builds(default: Vec<&str>) -> Vec<String> {
    knob::list("NGFXE_LAB_BUILDS").unwrap_or_else(|| default.into_iter().map(str::to_owned).collect())
}

// --- the instruments -------------------------------------------------------------------------------------------------

mod coverage;
mod dsp_speed;
mod gprs;
mod mdi;
mod receive;
mod rf_traffic;
mod soak;
mod sound;
mod speed;
mod worlds;
mod xlat;

/// An instrument: its command, what it measures, its runs.
struct Instrument {
    name: &'static str,
    what: &'static str,
    trials: fn() -> Vec<Trial>,
}

/// The instruments.
const INSTRUMENTS: [Instrument; 9] = [
    Instrument {
        name: "speed",
        what: "a step's cost while the DSP runs: the machine against the DSP core alone (on a quiet machine)",
        trials: speed::trials,
    },
    Instrument {
        name: "dsp-speed",
        what: "the DSP core's speed on the bare harness, with and without pre-decode (on a quiet machine)",
        trials: dsp_speed::trials,
    },
    Instrument {
        name: "receive",
        what: "the DSP's receive path at the noise floor (an experiment)",
        trials: receive::trials,
    },
    Instrument {
        name: "rf-traffic",
        what: "the RF front end's register traffic (a measurement)",
        trials: rf_traffic::trials,
    },
    Instrument {
        name: "mdi",
        what: "the MDI's interrupts, DMIfCtrlR1, the second API RAM window (an experiment)",
        trials: mdi::trials,
    },
    Instrument {
        name: "gprs",
        what: "a look at GPRS through the DSP's code (its NGFXE_GPRS_* knobs)",
        trials: gprs::trials,
    },
    Instrument {
        name: "soak",
        what: "beside the lle_soak trials: where the DSP-only batch runs, the F0/10 dialogue, the second cadence",
        trials: soak::trials,
    },
    Instrument {
        name: "sound",
        what: "beside the lle_sound trials: the audio chain after the synthesiser, stage by stage",
        trials: sound::trials,
    },
    Instrument {
        name: "coverage",
        what: "the core's coverage of the instruction table (a table's generator)",
        trials: coverage::trials,
    },
];

fn usage() -> ExitCode {
    println!("usage: ngfxe-lab INSTRUMENT [FILTER] [--list] [libtest-mimic's arguments]");
    println!("       ngfxe-lab worlds [--out DIR] [--only NAME,...] [--records N]");
    println!("       ngfxe-lab xlat replay|ab|abx|entry|hot|listing|wasm-of|trace|first|at|dis ...");
    println!("instruments:");
    for i in INSTRUMENTS {
        println!("  {:<11} {}", i.name, i.what);
    }
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Some(cmd) = args.get(1) else {
        return usage();
    };
    let rest = args.get(2..).unwrap_or_default();
    match cmd.as_str() {
        "worlds" => return worlds::main(rest),
        "xlat" => return xlat::main(rest),
        _ => {}
    }
    match INSTRUMENTS.iter().find(|i| i.name == cmd) {
        Some(i) => trial::run_args_within_jobs(
            Arguments::from_iter(std::iter::once(format!("ngfxe-lab {cmd}")).chain(rest.iter().cloned())),
            (i.trials)(),
        ),
        None => usage(),
    }
}
