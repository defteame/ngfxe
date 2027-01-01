// SPDX-License-Identifier: MPL-2.0

//! What a WD2 node is built from beside the board's facts ([`crate::BoardFacts`]): the command-line switches that shape
//! the node (the assembly's `NodeKnobs::Wd2`). The machine's options, the laid media and the host's executors are the
//! framework's (`ngfxe_emu_core::build`). Nothing here names a product.

use ngfxe_emu_instruments::knobs::RunKnobs;
use ngfxe_emu_instruments::landmarks::Landmarks;
use ngfxe_pmic_uem::RtcState;

/// The WD2 node's knobs.
#[derive(Clone, Debug)]
pub struct Wd2Options {
    /// The run's knobs every node crate takes (`ngfxe_emu_instruments::knobs`).
    pub run: RunKnobs,
    /// The SIM card in the holder (`--sim`): the built-in test card, with a PIN, or none.
    pub sim: ngfxe_part_sim::Holder,
    /// The burst front end's settings from the network options (`--net ber=`, `seed=`, `speech=`, `codec=`, `cs=`),
    /// for the cell's air (`crate::radio`).
    pub air: ngfxe_bts::AirConfig,
    /// `--dsp-log`: the messages between the phone's processors printed, the DSP's records ([`crate::mdi`]) and the ISA
    /// tap's frames.
    pub dsp_log: bool,
    /// The trace window's OSMO part mapped (the default; `--no-osmo` leaves the row a catch-all).
    pub osmo: bool,
    /// The landmarks the session resolved from the image: the ISA boundary's two entries arm the tap
    /// (`ngfxe-emu-instruments`'s `isa`); `None`, or either unresolved, leaves it unarmed.
    pub landmarks: Option<Landmarks>,
    /// The DSP program's mailbox layout (`ngfxe_desc::DspProgram::mailbox`), which lays out the MDI's rings
    /// (`crate::mdi`); `None`: the first layout's cells in the descriptor's API RAM.
    pub mailbox: Option<ngfxe_desc::MailboxLayout>,
    /// `--mic`: 16-bit mono PCM and its rate.
    pub mic: Option<(alloc::vec::Vec<i16>, u32)>,
    /// The microphone's default with no `--mic`: the built-in sample, asked of the host from the machine's start (the
    /// UPP node's rule). False (`--mic none`, a file, a live microphone, tests): silence.
    pub mic_sample: bool,
    /// `--battery PCT` as the state of charge in permille; `None`: the pack is full and never drains
    /// ([`crate::battery`]).
    pub battery_permille: Option<u32>,
    /// What the camera sees (`--camera`); `None`: no camera module answers.
    pub camera: Option<ngfxe_part_camera::Scene>,
    /// An earlier session's profile of the translators ([`crate::Wd2Node::xlat_profile`]'s bytes) for a warm start: its
    /// blocks are made at first meeting. Not state.
    pub xlat_profile: Option<alloc::vec::Vec<u8>>,
    /// `--rtc`'s backup cell, when the file held one: the clock of a kept phone, as its last session left it and the time
    /// since.
    pub rtc: Option<RtcState>,
    /// `--flash-id`, or the id the software lists (`ngfxe-emu-session`): the triple each flash bank's die answers, and
    /// where the position's alternatives hold a die of that id, that die. `None`: the board's own.
    pub flash_id: Option<ngfxe_part_mem::nor::NorJedec>,
}

impl Default for Wd2Options {
    /// The knobs for a node built without a run (tests, a blank machine): the run's defaults with a permissive
    /// watchdog, as the other node crates take them, the built-in test card in the holder, the trace window mapped, the
    /// test picture in front of the camera. A session's run passes its own.
    fn default() -> Self {
        Wd2Options {
            run: RunKnobs {
                wdt_strict: false,
                ..RunKnobs::default()
            },
            sim: ngfxe_part_sim::Holder::default(),
            air: ngfxe_bts::AirConfig::default(),
            dsp_log: false,
            osmo: true,
            landmarks: None,
            mailbox: None,
            mic: None,
            mic_sample: false,
            battery_permille: None,
            camera: Some(ngfxe_part_camera::Scene::Pattern),
            xlat_profile: None,
            rtc: None,
            flash_id: None,
        }
    }
}
