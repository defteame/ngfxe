// SPDX-License-Identifier: MPL-2.0

//! Why a build did not give a die.

use core::fmt;

/// The stage a failure happened in.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Taking the inputs out of the package and the corpus.
    Inputs,
    /// Stage A: the first boot and the content extraction.
    StageA,
    /// The FileManager held against the UCP.
    Verify,
    /// FINAL: the window erased, the language pack laid.
    Final,
    /// The procedure `dct4-image`'s lay: the language pack and the content image laid where the layout puts them.
    Lay,
    /// Stage C: the factory set and the switch-off.
    StageC,
    /// The first boot: the phone started from its factory state, its C: drive formatted by its own code, then switched
    /// off (the WD2 procedure's).
    FirstBoot,
    /// Writing the die cache.
    Cache,
}

impl Stage {
    /// Its name in lines and the stamp.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Inputs => "inputs",
            Stage::StageA => "stage A",
            Stage::Verify => "verify",
            Stage::Final => "final",
            Stage::Lay => "lay",
            Stage::StageC => "stage C",
            Stage::FirstBoot => "first boot",
            Stage::Cache => "cache",
        }
    }
}

/// Why a build did not give a die.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactoryError {
    /// An input is absent (a root, an installer, a `.pm`): the build is skipped (exit 77 when nothing could be
    /// built).
    Absent(String),
    /// A stage failed: the die is not made (exit 1).
    Failed {
        /// Where.
        stage: Stage,
        /// Why.
        why: String,
    },
}

impl FactoryError {
    /// A failure of `stage`.
    #[must_use]
    pub fn failed(stage: Stage, why: impl Into<String>) -> FactoryError {
        FactoryError::Failed { stage, why: why.into() }
    }
}

impl fmt::Display for FactoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FactoryError::Absent(why) => write!(f, "skipped: {why}"),
            FactoryError::Failed { stage, why } => write!(f, "{}: {why}", stage.name()),
        }
    }
}

impl std::error::Error for FactoryError {}
