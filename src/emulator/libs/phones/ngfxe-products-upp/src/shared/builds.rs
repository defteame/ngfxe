// SPDX-License-Identifier: MPL-2.0

//! How the family's verified builds are written: a build's own columns ([`Verified`]) and [`Verified::build`], which
//! adds what they all share: a retail build named by its images, with its pairing's landmark set and DSP rule, verified
//! on its reference die with its golden shard and the DSP both were recorded on.
//!
//! These are rules, not board facts, so no firmware table is measured for them. The first six builds (RH-20's two,
//! RM-37's four) were recorded on the stand-in DSP ([`STAND_IN`]), every later build on the DSP's own code
//! ([`OWN_CODE`]). That is a fact of their verification, not their default: every build starts on its own DSP code.
//! The family keeps one golden shard per menu set (`ngfxe-cli`'s `scenario::shards`).

use ngfxe_desc::content::ContentCaps;
use ngfxe_desc::{
    AccessoryTable, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, DspDefaults, DspImpl, DspProgram, Ev,
    ImageVersion, Variant,
};

/// The DSP the first six builds' goldens and dies were recorded on: the stand-in, the HLE that answers their DSP
/// programs.
pub const STAND_IN: DspDefaults = DspDefaults::All(DspImpl::Hle);

/// The DSP every later build's goldens and dies were recorded on: the DSP's own code.
pub const OWN_CODE: DspDefaults = DspDefaults::All(DspImpl::Lle);

/// The golden shard of the menu set `rm37`.
pub const SHARD_RM37: &str = "tests/golden/scenarios/upp/rm37.json";

/// A verified build's own columns: what [`Verified::build`] does not fix.
#[derive(Clone, Copy, Debug)]
pub struct Verified {
    /// Its id (`"rh20-0408"`; the first six builds' ids are frozen).
    pub id: &'static str,
    /// For people (`"6220 RH-20, MCU 04.08"`).
    pub title: &'static str,
    /// Its MCU image's identity ([`ImageVersion::mcu`]).
    pub images: &'static [ImageVersion],
    /// The sales packages the library holds for it.
    pub variants: &'static [&'static Variant],
    /// What it takes as content (`crate::content`).
    pub content: &'static ContentCaps,
    /// What its reference die is made from.
    pub pins: &'static BuildPins,
    /// The DSP its goldens and dies were recorded on (`BuildStatus::Verified`'s `dsp`).
    pub recorded_dsp: DspDefaults,
    /// Its DSP programs ([`super::dsp::program`]).
    pub dsp_programs: &'static [DspProgram],
    /// The accessory identities its firmware knows ([`super::accessory_ids`]).
    pub accessory_ids: &'static AccessoryTable,
    /// The SHA-256 (lower-case hex) of its reference die, on which the goldens were recorded.
    pub die: &'static str,
    /// The SHA-256 of its die laid without a product file, as `tests/tests/factory.rs`'s `built_bare` pins it; `None`
    /// where that test lays none.
    pub bare_die: Option<&'static str>,
    /// Its menu set's golden shard: the phone's own (its module's `SHARD`), or one here that two phones' menus share.
    pub shard: &'static str,
    /// How the build is known.
    pub ev: Ev,
}

impl Verified {
    /// The build these columns name: a retail build identified by its images, with its pairing's landmark set and DSP
    /// rule, verified on its die with its shard.
    pub const fn build(self) -> Build {
        Build {
            id: self.id,
            kind: BuildKind::Retail,
            title: self.title,
            identity: BuildIdentity::Images(self.images),
            variants: self.variants,
            content: Some(self.content),
            pins: Some(self.pins),
            landmarks: None,
            dsp: None,
            dsp_programs: self.dsp_programs,
            accessory_ids: Some(self.accessory_ids),
            status: BuildStatus::Verified {
                die: self.die,
                shard: self.shard,
                bare_die: self.bare_die,
                dsp: self.recorded_dsp,
            },
            ev: self.ev,
        }
    }
}
