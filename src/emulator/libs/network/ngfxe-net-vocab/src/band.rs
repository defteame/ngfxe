// SPDX-License-Identifier: MPL-2.0

//! The bands' carriers (3GPP TS 45.005 §2): each band's ARFCNs in runs, in the order layer 1's power scan sweeps them.
//! The radio (`ngfxe-gsm`) and the RF part (`ngfxe-part-rf`) both read them here.

use core::ops::RangeInclusive;

/// A band's ARFCNs as runs `(first, last)`, both ends included.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Arfcns(pub &'static [(u16, u16)]);

impl Arfcns {
    /// Whether one of the runs holds `arfcn`.
    #[must_use]
    pub const fn holds(self, arfcn: u16) -> bool {
        let mut runs = self.0;
        while let [(first, last), rest @ ..] = runs {
            if arfcn >= *first && arfcn <= *last {
                return true;
            }
            runs = rest;
        }
        false
    }

    /// The ARFCNs in order, run by run.
    pub fn iter(self) -> impl Iterator<Item = u16> {
        self.0
            .iter()
            .flat_map(|&(first, last)| -> RangeInclusive<u16> { first..=last })
    }
}

/// GSM 900 with its extension band (E-GSM): 0–124, then 975–1023.
pub const GSM900: Arfcns = Arfcns(&[(0, 124), (975, 1023)]);
/// DCS 1800: 512–885.
pub const DCS1800: Arfcns = Arfcns(&[(512, 885)]);
/// PCS 1900: 512–810.
pub const PCS1900: Arfcns = Arfcns(&[(512, 810)]);

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// Each band holds the runs 45.005 §2 gives, in sweep order, at every run's edges.
    #[test]
    fn the_bands_hold_their_carriers_in_the_scans_order() {
        let gsm: Vec<u16> = GSM900.iter().collect();
        assert_eq!(
            (gsm.len(), gsm.first(), gsm.get(124), gsm.get(125), gsm.last()),
            (174, Some(&0), Some(&124), Some(&975), Some(&1023))
        );
        assert_eq!((DCS1800.iter().count(), PCS1900.iter().count()), (374, 299));
        for (a, held) in [
            (0, [true, false, false]),
            (124, [true, false, false]),
            (125, [false, false, false]),
            (511, [false, false, false]),
            (512, [false, true, true]),
            (810, [false, true, true]),
            (811, [false, true, false]),
            (885, [false, true, false]),
            (886, [false, false, false]),
            (974, [false, false, false]),
            (975, [true, false, false]),
            (1023, [true, false, false]),
            (1024, [false, false, false]),
        ] {
            assert_eq!([GSM900.holds(a), DCS1800.holds(a), PCS1900.holds(a)], held, "{a}");
        }
    }
}
