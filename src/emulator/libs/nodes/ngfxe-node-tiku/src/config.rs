// SPDX-License-Identifier: MPL-2.0

//! What a TIKU node is built from beside the board's facts ([`crate::BoardFacts`]): the command-line switches that
//! shape the node (the assembly's `NodeKnobs::Tiku`). The machine's options, the laid media and the host's executors
//! are the framework's (`ngfxe_emu_core::build`). Nothing here names a product.

use ngfxe_emu_instruments::knobs::RunKnobs;
use ngfxe_pmic_uem::RtcState;

/// The TIKU node's knobs.
#[derive(Clone, Debug)]
pub struct TikuOptions {
    /// The run's knobs every node crate takes (`ngfxe_emu_instruments::knobs`); `--quiet` also silences the trace
    /// window.
    pub run: RunKnobs,
    /// The SIM card in the holder (`--sim`): the UPP boards' built-in test card, with a PIN, or none.
    pub sim: ngfxe_part_sim::Holder,
    /// `--battery PCT` as the state of charge in permille; `None`: the pack is full and never drains
    /// (`crate::battery`).
    pub battery_permille: Option<u32>,
    /// What the camera sees (`--camera`); `None`: no camera module answers.
    pub camera: Option<ngfxe_part_camera::Scene>,
    /// The identified accessory fitted at the Pop-Port (`--fit pop-port=`, `crate::accline`); `None`: the port has no
    /// line.
    pub accessory: Option<crate::accline::AccessoryFit>,
    /// The burst front end's settings from the network options (`--net ber=`, `seed=`, `speech=`, `codec=`, `cs=`),
    /// for the cell's air (`crate::radio`).
    pub air: ngfxe_bts::AirConfig,
    /// `--mic`: 16-bit mono PCM and its rate.
    pub mic: Option<(alloc::vec::Vec<i16>, u32)>,
    /// The microphone's default with no `--mic`: the built-in sample, asked of the host from the machine's start (the
    /// UPP node's rule). False (`--mic none`, a file, a live microphone, tests): silence.
    pub mic_sample: bool,
    /// An earlier session's profile of both DSPs' translators (`TikuNode::dsp_xlat_profile`'s bytes) for a warm start:
    /// its blocks are made at first meeting. Not state.
    pub dsp_xlat_profile: Option<alloc::vec::Vec<u8>>,
    /// `--rtc`'s backup cell, when the file held one: the clock of a kept phone, as its last session left it and the time
    /// since.
    pub rtc: Option<RtcState>,
}

impl Default for TikuOptions {
    /// The knobs for a node built without a run (tests, the bench, a blank machine): the run's defaults with a
    /// permissive watchdog. A session's run passes its own, strict unless `--wdt-permissive`.
    fn default() -> Self {
        TikuOptions {
            run: RunKnobs {
                wdt_strict: false,
                ..RunKnobs::default()
            },
            sim: ngfxe_part_sim::Holder::default(),
            camera: Some(ngfxe_part_camera::Scene::Pattern),
            accessory: None,
            air: ngfxe_bts::AirConfig::default(),
            mic: None,
            mic_sample: false,
            battery_permille: None,
            dsp_xlat_profile: None,
            rtc: None,
        }
    }
}
