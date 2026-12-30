// SPDX-License-Identifier: MPL-2.0

//! The MPU translator's switch and setup, defined in every build so that callers compile without the translator.

/// How the MPU's code runs; a run-time switch, never state. A build without the translator refuses all but
/// [`MpuXlatMode::Off`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MpuXlatMode {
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
pub struct MpuXlatSetup {
    /// The meetings of a key before its block is made.
    pub hot: u32,
    /// Make and compile blocks on the machine's thread, each ready at once.
    pub here: bool,
    /// The static branches the blocks follow (`ngfxe_xlat_arm::front::FrontOptions::follow`).
    pub follow: u8,
    /// Resume points: a key inside a live block's code enters it there.
    pub resumes: bool,
    /// The makings away at the most while a block that a kept profile names ([`crate::Omap1Node::warm_xlat`]) is made
    /// ahead of its first meeting; 0: each is made at its first.
    pub ahead: u8,
    /// The short ways to a run's start: a context takes the page entries another found, and cold code is passed over
    /// before the checks of a run. Off, to compare: only a context that empties takes them, and each start is checked.
    pub quick: bool,
    /// Count where the runs leave and why none starts, by address, for the report.
    pub sites: bool,
}

impl Default for MpuXlatSetup {
    fn default() -> MpuXlatSetup {
        MpuXlatSetup {
            hot: 1024,
            here: false,
            follow: 2,
            resumes: true,
            ahead: 0,
            quick: true,
            sites: false,
        }
    }
}
