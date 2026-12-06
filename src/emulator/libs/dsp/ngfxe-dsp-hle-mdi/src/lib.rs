// SPDX-License-Identifier: MPL-2.0

//! The HLE: a fast stand-in for the DSP at the MDI mailbox, with GSM layer 1, tones, MIDI, speech and the audio chain.
//! The DSP's own code runs by default (LLE mode, on `ngfxe-cpu-c55x`). The HLE answers the MCU behind `MailboxModel`
//! for layer 1 (cell search, camping and paging, SDCCH and TCH, GPRS packet transfer), the sleep-clock calibration,
//! tones (`F3`), the MIDI player's synthesiser (`E9`) and the speech functions (`E8`). It behaves step for step as
//! recorded on the reference implementation (`docs/architecture/overview.md#the-reference-implementation`), but for the
//! golden moves listed in [`hle`]'s docs.
//!
//! - [`HleDsp`] (`hle`): the entry points at the machine's call points ([`MailboxModel`](ngfxe_dsp::MailboxModel):
//!   the DSPMIF write hook, the CTSI's registered event, the device-phase tick and its due time, silence and reset),
//!   the `--dsp-log` lines and the end-of-run report in their recorded text, and the `dsp` section.
//! - [`midi`] over [`synth`]: the MIDI player and the DSP's own synthesiser (Beatnik's miniBAE as Nokia ported it),
//!   which renders a song slice by slice from the bank the DSP shares with the MCU ([`bank`]).
//! - [`speech`]: the recorder, its player, voice tags and the recogniser's decisions.
//! - [`audio`]: the sound after the synthesiser.
//! - [`evidence`] and [`predict`]: for LLE mode's `Shadow`, the map of what the MCU reads of each record this model
//!   posts, and the model run as a predictor beside the DSP's own code, fed from the tap. Only LLE mode builds the
//!   predictor (`ngfxe_emu_core::lle`), so a build without LLE mode (the web's machine module) links neither.
//!
//! **Back doors and quirks**: each back door goes through [`ngfxe_dsp::DspPorts`] and is a [`Fidelity`] in
//! [`backdoor`] and a row of `docs/reference/known-limitations.md#the-table`; the kept quirks are listed in [`hle`].
//! Converting either is a golden move, proven by a snapshot bisect.
//!
//! `no_std` + `alloc`; no host access, no global state. The one floating-point expression is in the report text, which
//! must stay the recorded one.

#![no_std]

extern crate alloc;

pub mod audio;
pub mod bank;
mod c55x;
pub mod evidence;
pub mod hle;
pub mod midi;
pub mod predict;
pub mod speech;
pub mod synth;

pub use hle::{HleDsp, Mode, SleepWiring};

use ngfxe_digest::CodeId;
use ngfxe_emu_core::{Fidelity, Rung};

/// Whether this stand-in knows the DSP program `program`: it is offered only for the programs its audio layouts were
/// measured on ([`audio::layout::Layout::programs`], the six target builds';
/// `docs/architecture/processors-and-dsp.md#which-runs-by-default`). A run still finds its layout by the image's words
/// (`audio::layout::find`), so the list changes no sound.
#[must_use]
pub fn knows(program: &CodeId) -> bool {
    audio::layout::LAYOUTS.iter().any(|l| l.programs.contains(program))
}

/// The model's fidelity (the `dsp_l1` row): layer 1's MCU-facing behaviour is transaction-correct; its durations are
/// **\[S\]**.
pub const FIDELITY: Fidelity = Fidelity {
    device: "dsp_l1",
    rung: Rung::L1,
    target: Rung::L2,
};

/// The back doors this crate keeps, each a row of `docs/reference/known-limitations.md#the-table` that
/// `cargo xtask check-debt` holds to its literal; the crate's README says what each one is and its hardware path. The
/// DSPMIF hook and the interrupts are the UPP blocks' doors (`ngfxe-ip-upp::dspmif::DspMifHook`,
/// `ngfxe-ip-upp::mdi::MdiWin`), with no literal here. HLE mode reports no transmit burst (the `dsp_l1` row).
pub mod backdoor {
    use ngfxe_emu_core::{Fidelity, Rung};

    /// The API RAM: the HLE reads and writes it directly in its tick — d2m records and head, m2d tail, the frame
    /// counter at `+0x650/+0x652` — bypassing the bus (no counters, no DR4T, no `notify`).
    pub const API_RAM: Fidelity = Fidelity {
        device: "dsp_l1.api-ram",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The bank peek: the MIDI synthesiser reads its songs in the shared bank, and the audio chain its tables in the
    /// DSP image in flash, through a peek of the MCU's view.
    pub const BANK_PEEK: Fidelity = Fidelity {
        device: "dsp_l1.bank-peek",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The SSSR latch: the HLE reads the CTSI's system-select latch through a pointer into the CTSI.
    pub const SSSR_LATCH: Fidelity = Fidelity {
        device: "dsp_l1.sssr-latch",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The sleep port: the registered wake-up is written through private calls into the CTSI's sleep controller.
    pub const SLEEP_PORT: Fidelity = Fidelity {
        device: "dsp_l1.sleep-port",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// All four, in order.
    pub const ALL: [Fidelity; 4] = [API_RAM, BANK_PEEK, SSSR_LATCH, SLEEP_PORT];
}
