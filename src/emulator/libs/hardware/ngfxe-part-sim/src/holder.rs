// SPDX-License-Identifier: MPL-2.0

//! What the phone's SIM holder holds (`--sim`), and the card built for it.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{MiniSim, SimCard};

/// What the SIM holder holds (`--sim`). Every node with a holder takes it as it is.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Holder {
    /// The built-in test card, CHV1 off (`mini`, the default).
    #[default]
    Mini,
    /// The built-in test card with this PIN (`pin:NNNN`).
    Pin(Vec<u8>),
    /// No card (`none`).
    Empty,
}

impl Holder {
    /// The card in the holder, built into its box (the card is 4.7 KiB); `None` when the holder is empty.
    ///
    /// # Errors
    ///
    /// The words a node's refusal prints: `SIM: <code>` when the built-in card cannot be made, `--sim wants mini,
    /// none or pin:NNNN` for a PIN it does not take.
    pub fn card(&self) -> Result<Option<Box<SimCard<MiniSim>>>, String> {
        let pin = match self {
            Holder::Empty => return Ok(None),
            Holder::Mini => None,
            Holder::Pin(p) => Some(p.as_slice()),
        };
        match MiniSim::new(pin) {
            Ok(m) => Ok(Some(Box::new(SimCard::new(m)))),
            Err(e) if pin.is_none() => Err(format!("SIM: {e:?}")),
            Err(_) => Err("--sim wants mini, none or pin:NNNN".into()),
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
        assert_eq!(
            Holder::Pin(b"123456789".to_vec()).card().map(|c| c.is_some()),
            Err(String::from("--sim wants mini, none or pin:NNNN"))
        );
    }
}
