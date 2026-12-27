// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's switch and setup, defined in every build so that callers compile without the translator.

/// How the MCU's code runs; a run-time switch, never state. A build without the translator refuses all but
/// [`McuXlatMode::Off`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McuXlatMode {
    /// The interpreter alone.
    #[default]
    Off,
    /// Translated blocks wherever they may run.
    On,
    /// The lockstep: every translated run is undone and the interpreter runs its instructions, the two compared.
    Check,
}

/// How the translator makes its blocks. The machine's state never depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McuXlatSetup {
    /// The meetings of a key before its block is made.
    pub hot: u32,
    /// Make and compile blocks on the machine's thread, each ready at once.
    pub here: bool,
    /// The static branches the blocks follow (`ngfxe_xlat_arm::front::FrontOptions::follow`).
    pub follow: u8,
    /// Resume points: a key inside a live block's code enters it there.
    pub resumes: bool,
    /// How long, in the core's count, a program that runs from pages only its own domain opens may stay away before
    /// another's takes its place in blocks. 0: such code is the interpreter's.
    pub program: u64,
    /// Read an interrupt controller's empty SOURCE, and a timer, without leaving a block, at the places that were seen to.
    pub sources: bool,
    /// Count where the runs leave and why none starts, by address, for the report.
    pub sites: bool,
    /// The compiler's optimisation setting in place of the translator's own (`none`), for a comparison on the desktop.
    pub opt_level: Option<&'static str>,
}

impl Default for McuXlatSetup {
    fn default() -> McuXlatSetup {
        McuXlatSetup {
            hot: 1024,
            here: false,
            follow: 2,
            resumes: true,
            program: 8 * crate::MCU_HZ,
            sources: true,
            sites: false,
            opt_level: None,
        }
    }
}
