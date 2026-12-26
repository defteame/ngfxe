// SPDX-License-Identifier: MPL-2.0

//! An identified accessory at the Pop-Port (`--fit pop-port=ACCESSORY`): the line's engine and the accessory on it are
//! `ngfxe_subsys_accline`'s, shared with TIKU's node. Here PUP's accesses of the engine's registers and the power
//! chip's conversions of the line reach it (`crate::ports`), the engine is ticked at its due (`crate::fabric`), the line
//! given back to HEADINT raises the power chip's HEAD event ([`AccLineFit::given_back`]), and its section comes after
//! the cover's.

pub use ngfxe_subsys_accline::{
    AccLineFit, AccessoryFit, EMPTY_ID, LINE_CHANNEL, PopPort, SECTION, STATE_VERSION, Vout,
};

impl crate::devs::Devs {
    /// Whether an accessory line is fitted and taken off HEADINT for the engine.
    #[inline]
    pub(crate) fn line_taken(&self) -> bool {
        self.accline.is_some() && self.uem.line_taken()
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_part_input::aci;

    /// The descriptors' identity word (`AccessoryIdentity::word`) is the line model's (`aci::word`) for every class,
    /// type and version.
    #[test]
    fn the_descriptors_word_is_the_lines() {
        for class in 0..=63u8 {
            for ty in 0..=31u8 {
                for version in [0u8, 1, 2, 17, 31] {
                    let id = ngfxe_desc::AccessoryIdentity { class, ty, version };
                    assert_eq!(id.word(), aci::word(class, ty, version), "{id:?}");
                }
            }
        }
    }
}
