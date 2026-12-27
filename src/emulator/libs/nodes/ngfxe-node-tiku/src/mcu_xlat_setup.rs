// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's switch and setup, defined in every build so that callers compile without the translator.

/// How the MCU's code runs; a run-time switch, never state. A build without the translator refuses all but
/// [`McuXlatMode::Off`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McuXlatMode {
    /// The interpreter alone.
    Off,
    /// Translated blocks wherever they may run.
    On,
    /// The lockstep: every translated run is undone and the interpreter runs its instructions, the two compared.
    Check,
}

/// How the translator makes its blocks. The machine's state never depends on it.
#[derive(Clone, Copy, Debug)]
pub struct McuXlatSetup {
    /// The meetings of a key before its block is made.
    pub hot: u32,
    /// Make and compile blocks on the machine's thread, each ready at once.
    pub here: bool,
    /// In the browser: the steps a block's stand-in runs while its code is made elsewhere before the block is compiled
    /// there and then (`ngfxe_xlat_wasm::exec::WasmOptions::here_after`); 0: never.
    pub stands: u32,
    /// The static branches the blocks follow (`ngfxe_xlat_arm::front::FrontOptions::follow`).
    pub follow: u8,
    /// Resume points: a key inside a live block's code enters it there.
    pub resumes: bool,
    /// A key whose runs average fewer instructions than this is left to the interpreter for a while; 0: never.
    pub decline: u16,
    /// The blocks being made off the machine's thread at once, at most
    /// (`ngfxe_xlat_arm::dispatch::DispatchOptions::makings`); 0: no limit.
    pub makings: u32,
}

impl Default for McuXlatSetup {
    fn default() -> McuXlatSetup {
        McuXlatSetup {
            hot: 1024,
            here: false,
            stands: 0,
            follow: 2,
            resumes: true,
            decline: 0,
            makings: 0,
        }
    }
}

/// What the masking of the window's writes in the leads' runs did (`mcu_xlat`'s `mask`; this process's counts, never
/// state).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaskStats {
    /// The writes masked: a lead run's start with them not masked.
    pub masks: u64,
    /// The writes put back: a run outside the lead with them masked.
    pub unmasks: u64,
    /// The entries masked, over every mask.
    pub entries: u64,
    /// The window entries filled while masked.
    pub masked_fills: u64,
    /// Kept writes cleared as their pages turned code.
    pub retagged: u64,
    /// The runs whose TLB was checked against the TLB with no masking (`mcu-lead.mask-check`), the leads' among them,
    /// and those that differed.
    pub checked: u64,
    /// See `checked`.
    pub lead_checked: u64,
    /// See `checked`.
    pub differ: u64,
}
