// SPDX-License-Identifier: MPL-2.0

//! The launcher's DSP choice on disk (the desktop app's): [`FILE`] in the configuration folder, one key, `dsp = "lle"`
//! (the phone's own DSP code) or `dsp = "hle"` (the stand-in). The launcher's preference for every phone it starts,
//! never a phone's option: a kept phone's `options.toml` holds no machine option. A missing file, one that does not
//! read, or a mode the launcher does not offer reads as the phone's own DSP code, the default; a kept `hle` stands.

use std::path::Path;

use ngfxe_emu_proto::options::DspChoice;
use serde::{Deserialize, Serialize};

use crate::native::folders::write_atomic;

/// The file's name in the configuration folder.
pub const FILE: &str = "dsp.toml";

/// The file's shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct DspFile {
    /// `hle` or `lle` (`--dsp`'s spelling).
    #[serde(default)]
    dsp: String,
}

/// The choice `text` holds: the launchers' default ([`crate::dsp::DEFAULT`]) unless it names a mode the launcher
/// offers.
#[must_use]
pub fn from_toml(text: &str) -> DspChoice {
    toml::from_str::<DspFile>(text)
        .ok()
        .and_then(|f| DspChoice::parse(f.dsp.trim()))
        .filter(|d| crate::dsp::offered().contains(d))
        .unwrap_or(crate::dsp::DEFAULT)
}

/// The file's text for a choice.
#[must_use]
pub fn to_toml(dsp: &DspChoice) -> String {
    let f = DspFile {
        dsp: dsp.name().to_owned(),
    };
    let mut s = String::from(
        "# ngfxe: the DSP every phone the launcher powers on runs with -- lle, the phone's own DSP code (the \
         default), or hle, the stand-in. The launcher writes this file.\n",
    );
    s.push_str(&toml::to_string(&f).unwrap_or_default());
    s
}

/// The choice kept in the configuration folder `config`.
#[must_use]
pub fn read(config: &Path) -> DspChoice {
    std::fs::read_to_string(config.join(FILE)).map_or(crate::dsp::DEFAULT, |t| from_toml(&t))
}

/// Keeps a choice in the configuration folder `config` (through a temporary file and a rename).
///
/// # Errors
/// The host's; the message names the file.
pub fn save(config: &Path, dsp: &DspChoice) -> Result<(), String> {
    write_atomic(&config.join(FILE), to_toml(dsp).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_round_trips_and_anything_else_is_the_phone_s_own_dsp_code() {
        for d in crate::dsp::offered() {
            assert_eq!(from_toml(&to_toml(&d)), d);
        }
        assert!(to_toml(&DspChoice::Lle).contains("dsp = \"lle\""));
        for text in [
            "",
            "dsp = 3",
            "dsp = \"shadow\"",
            "dsp = \"replay:x\"",
            "dsp = \"null\"",
            "not toml [",
        ] {
            assert_eq!(from_toml(text), DspChoice::Lle, "{text:?}");
        }
        // a kept choice of the stand-in stands
        assert_eq!(from_toml("dsp = \"hle\""), DspChoice::Hle);
        // a folder not yet made, as a new phone's
        let scratch = ngfxe_testkit::scratch::TempDir::new("core-dspfile").unwrap();
        let d = scratch.path().join("phone");
        assert_eq!(read(&d), DspChoice::Lle, "no folder, no file: the phone's own DSP code");
        save(&d, &DspChoice::Lle).unwrap();
        assert_eq!(read(&d), DspChoice::Lle);
        save(&d, &DspChoice::Hle).unwrap();
        assert_eq!(read(&d), DspChoice::Hle);
    }
}
