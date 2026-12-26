// SPDX-License-Identifier: MPL-2.0

//! What the web core's handle (`CoreHandle`, held by its content and sounds layers) and `@ngfxe/core`'s worker script
//! exchange beside the protocol, with generated TypeScript: the running phone as the PC's module needs it ([`PcPhone`])
//! and a built-in sound the machine asks for ([`SoundAsk`]). The PC module's per-slice exchange stays positional
//! (`ngfxe-web-pc`'s `VirtualPc::exchange`).

use ngfxe_app_model::content::cable::PcIdent;
use serde::{Deserialize, Serialize};

/// The running phone as the PC's module needs it (`CoreHandle::pc_ident`): its image's identity, its board's links, and
/// its number since the core started (a new phone is a new PC's).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PcPhone {
    /// The image's type designator as the identity spells it (empty: not identified).
    pub product: String,
    /// Its firmware version, as the identity spells it.
    pub version: String,
    /// The board's links, bits: [`PcPhone::FBUS`], [`PcPhone::IRDA`], [`PcPhone::BLUETOOTH`] (as the PC module's
    /// `VirtualPc` has them).
    pub links: u8,
    /// The phone's number since the core started.
    pub phone: u32,
}

impl PcPhone {
    /// The bit of [`PcPhone::links`] for FBUS.
    pub const FBUS: u8 = 1;
    /// The bit of [`PcPhone::links`] for IrDA.
    pub const IRDA: u8 = 2;
    /// The bit of [`PcPhone::links`] for Bluetooth.
    pub const BLUETOOTH: u8 = 4;

    /// The phone `ident` names, the core's `phone`th.
    #[must_use]
    pub fn new(ident: PcIdent, phone: u32) -> PcPhone {
        let [fbus, irda, bluetooth] = ident.links;
        let bit = |has, bit| if has { bit } else { 0 };
        PcPhone {
            product: ident.product,
            version: ident.version,
            links: bit(fbus, PcPhone::FBUS) | bit(irda, PcPhone::IRDA) | bit(bluetooth, PcPhone::BLUETOOTH),
            phone,
        }
    }
}

/// A built-in sound the machine asks for, handed to the sounds layer's hook; the layer answers later with the decoded
/// samples or the frames file's bytes (`CoreHandle::supply_sound`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SoundAsk {
    /// The SHA-256 the machine named, 64 hexadecimal digits: what the answer is checked against.
    pub sha256: String,
    /// The file's path under the sounds' folder.
    pub file: String,
    /// The file's own SHA-256, 64 hexadecimal digits.
    pub file_sha256: String,
    /// The file's length, bytes.
    pub bytes: u32,
    /// A decoding's rate, Hz; 0 for a call's frames (the file itself is the answer).
    pub rate: u32,
    /// A decoding's channels; 0 for a call's frames.
    pub channels: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phones_links_are_the_pc_modules_bits() {
        let ident = |links| PcIdent {
            product: "XX-1".into(),
            version: "4.08".into(),
            links,
        };
        assert_eq!(PcPhone::new(ident([true, false, false]), 3).links, 1);
        assert_eq!(PcPhone::new(ident([false, true, false]), 3).links, 2);
        assert_eq!(PcPhone::new(ident([false, true, true]), 3).links, 6);
        let both = PcPhone::new(ident([true, true, false]), 3);
        assert_eq!((both.links, both.phone, both.product.as_str()), (3, 3, "XX-1"));
        assert_eq!(
            serde_json::to_string(&both).unwrap(),
            r#"{"product":"XX-1","version":"4.08","links":3,"phone":3}"#
        );
    }
}
