// SPDX-License-Identifier: MPL-2.0

//! What the phone's SIM holder holds (`--sim`), and the card built for it.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::minisim::{Make, NAMES};
use crate::{MiniSim, SimCard};

/// What the SIM holder holds (`--sim`). Every node with a holder takes it as it is.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Holder {
    /// The built-in test card, CHV1 off (`mini`, the default).
    #[default]
    Mini,
    /// The built-in test card with this PIN (`pin:NNNN`).
    Pin(Vec<u8>),
    /// The built-in test card with its holder's codes and fixed dialling (`full`), its PIN asked for where one is given
    /// (`full:NNNN`).
    Full(Option<Vec<u8>>),
    /// No card (`none`).
    Empty,
}

impl Holder {
    /// The card in the holder where a board asks for nothing more; `None` when the holder is empty.
    ///
    /// # Errors
    ///
    /// [`Holder::card_with_names`]'s.
    pub fn card(&self) -> Result<Option<Box<SimCard<MiniSim>>>, String> {
        self.card_with_names(NAMES)
    }

    /// The card in the holder, its phone book of `names` records, built into its box; `None` when the holder is empty.
    ///
    /// # Errors
    ///
    /// The words a node's refusal prints: `SIM: <code>` when the built-in card cannot be made, `--sim wants mini,
    /// none, pin:NNNN or full[:NNNN]` for a PIN it does not take.
    pub fn card_with_names(&self, names: u16) -> Result<Option<Box<SimCard<MiniSim>>>, String> {
        let (pin, codes) = match self {
            Holder::Empty => return Ok(None),
            Holder::Mini => (None, false),
            Holder::Pin(p) => (Some(p.as_slice()), false),
            Holder::Full(p) => (p.as_deref(), true),
        };
        match MiniSim::made(pin, Make { names, codes }) {
            Ok(m) => Ok(Some(Box::new(SimCard::new(m)))),
            Err(e) if pin.is_none() => Err(format!("SIM: {e:?}")),
            Err(_) => Err("--sim wants mini, none, pin:NNNN or full[:NNNN]".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holder_fits_the_built_in_card_or_none() {
        assert!(Holder::Empty.card().unwrap().is_none());
        assert!(Holder::Mini.card().unwrap().is_some());
        assert!(Holder::Pin(b"1234".to_vec()).card().unwrap().is_some());
        assert_eq!(Holder::default(), Holder::Mini);
        // a PIN the card does not take: the command line's words
        for holder in [
            Holder::Pin(b"123456789".to_vec()),
            Holder::Full(Some(b"123456789".to_vec())),
        ] {
            assert_eq!(
                holder.card().map(|c| c.is_some()),
                Err(String::from("--sim wants mini, none, pin:NNNN or full[:NNNN]"))
            );
        }
    }

    /// Both cards have the phone book that a board asks for; the full one has fixed dialling as well.
    #[test]
    fn a_full_card_has_the_boards_names_and_its_codes() {
        let book = |h: &Holder, names| {
            let card = h.card_with_names(names).unwrap().unwrap();
            let files = card.backend().files();
            let size = |fid| files.iter().find(|f| f.fid == fid).map(|f| f.size / 28);
            (size(0x6F3A), size(0x6F3B), card.backend().chv1_enabled())
        };
        for names in [10, 100, 250] {
            assert_eq!(book(&Holder::Full(None), names), (Some(names), Some(10), false));
            assert_eq!(book(&Holder::Mini, names), (Some(names), None, false));
        }
        assert_eq!(
            book(&Holder::Full(Some(b"2468".to_vec())), 10),
            (Some(10), Some(10), true)
        );
    }
}
