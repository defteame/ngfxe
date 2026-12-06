// SPDX-License-Identifier: MPL-2.0

//! A Huffman table's codes, made from its specification as T.81 Annex C makes them.

use crate::HuffmanTable;

/// A Huffman table's code and code length by symbol, as T.81 Annex C assigns them (C.1, C.2; figures C.1 to C.3): the
/// codes of one length count up by one, and the next length's first code is the code after the last, shifted left one
/// bit. A symbol the table does not hold has the code 0 of length 0, which writes nothing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Codes {
    code: [u16; 256],
    size: [u8; 256],
}

impl Codes {
    /// The codes of `table`. Where `values` holds fewer symbols than `bits` counts, the codes stop at its last symbol.
    #[must_use]
    pub fn new(table: &HuffmanTable) -> Codes {
        let mut codes = Codes {
            code: [0; 256],
            size: [0; 256],
        };
        let mut symbols = table.values.iter().map(|&v| usize::from(v));
        let mut code = 0u32;
        for (len, &count) in (1u8..=16).zip(&table.bits) {
            for _ in 0..count {
                let Some(symbol) = symbols.next() else {
                    return codes;
                };
                if let (Some(c), Some(s)) = (codes.code.get_mut(symbol), codes.size.get_mut(symbol)) {
                    // a length-`len` code is below 2^len: 16 bits at most
                    *c = u16::try_from(code).unwrap_or(u16::MAX);
                    *s = len;
                }
                code = code.wrapping_add(1);
            }
            code = code.wrapping_shl(1);
        }
        codes
    }

    /// `symbol`'s code and its length in bits.
    #[must_use]
    pub fn get(&self, symbol: u8) -> (u16, u8) {
        let at = usize::from(symbol);
        (
            self.code.get(at).copied().unwrap_or(0),
            self.size.get(at).copied().unwrap_or(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AC_CHROMA, AC_LUMA, DC_CHROMA, DC_LUMA};

    #[test]
    fn every_table_holds_the_symbols_it_counts() {
        for t in [DC_LUMA, DC_CHROMA, AC_LUMA, AC_CHROMA] {
            let counted: usize = t.bits.iter().map(|&b| usize::from(b)).sum();
            assert_eq!(counted, t.values.len());
        }
        assert_eq!(DC_LUMA.values.len(), 12);
        assert_eq!(AC_LUMA.values.len(), 162);
    }

    #[test]
    fn the_codes_are_annex_cs() {
        let dc = Codes::new(&DC_LUMA);
        // K.3: category 0 is 00, 1 is 010, 2 is 011, ..., 11 is 111111110
        assert_eq!(dc.get(0), (0b00, 2));
        assert_eq!(dc.get(1), (0b010, 3));
        assert_eq!(dc.get(11), (0b1_1111_1110, 9));
        // a category the table does not hold writes nothing
        assert_eq!(dc.get(12), (0, 0));
        let ac = Codes::new(&AC_LUMA);
        assert_eq!(ac.get(0x00), (0b1010, 4), "EOB");
        assert_eq!(ac.get(0xF0), (0b111_1111_1001, 11), "ZRL");
        assert_eq!(ac.get(0xFA), (0xFFFE, 16), "the last code");
        let ac = Codes::new(&AC_CHROMA);
        assert_eq!(ac.get(0x00), (0b00, 2), "EOB");
        assert_eq!(ac.get(0xF0), (0b11_1111_1010, 10), "ZRL");
        assert_eq!(Codes::new(&DC_CHROMA).get(11), (0b111_1111_1110, 11));
    }

    #[test]
    fn a_short_table_stops_at_its_last_symbol() {
        let t = HuffmanTable {
            bits: [0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            values: &[7, 9],
        };
        let c = Codes::new(&t);
        assert_eq!((c.get(7), c.get(9)), ((0b00, 2), (0b01, 2)));
    }
}
