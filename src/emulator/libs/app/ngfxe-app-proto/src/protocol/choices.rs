// SPDX-License-Identifier: MPL-2.0

//! A page's choices of the host: where the core keeps the phones ([`StoreChoice`]) and what sits behind a phone's DSP
//! mailbox ([`DspMode`]).

use serde::{Deserialize, Serialize};

/// Where the core keeps the phones.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StoreChoice {
    /// OPFS where its synchronous access handles work, else IndexedDB, else memory.
    #[default]
    Auto,
    /// The origin-private file system, through synchronous access handles (in the worker).
    Opfs,
    /// IndexedDB, a record a file (the fallback; a page's `?store=idb` tries it).
    Idb,
    /// Memory: nothing outlives the core (Node, tests).
    Memory,
}

/// What sits behind a phone's DSP mailbox: the launcher's choice on either host (the browser's per browser, the
/// desktop's in its `dsp.toml`), never in a phone's options; the session's `--dsp`
/// (`ngfxe_emu_proto::options::DspChoice`). The app runs these two: `Shadow` is a native instrument, `null` and
/// `replay:FILE` are for tests. A field left out or null means the stand-in: a page names the DSP it starts a phone
/// with.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DspMode {
    /// The stand-in does the DSP's work (HLE mode, `--dsp hle`): the protocol's default, in the machine module (the LLE
    /// module runs it too).
    #[default]
    Hle,
    /// The phone's own DSP code runs on the emulated Lead3 (LLE mode, `--dsp lle`): the launchers' default, in the LLE
    /// module only (`ngfxe_web_core_lle`, the page's first download unless the person chooses the stand-in).
    Lle,
}

impl DspMode {
    /// How the log, the notices and the page name the DSP of this mode, or `None` for the stand-in (the driver's
    /// `dsp::running` covers every session choice; the page reads `gen ts`'s `DSP_RUNNING`).
    #[must_use]
    pub const fn running(self) -> Option<&'static str> {
        match self {
            DspMode::Hle => None,
            DspMode::Lle => Some("the phone's own DSP code"),
        }
    }

    /// The session's choice.
    #[must_use]
    pub fn choice(self) -> ngfxe_emu_proto::options::DspChoice {
        match self {
            DspMode::Hle => ngfxe_emu_proto::options::DspChoice::Hle,
            DspMode::Lle => ngfxe_emu_proto::options::DspChoice::Lle,
        }
    }
}
