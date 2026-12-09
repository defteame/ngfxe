// SPDX-License-Identifier: MPL-2.0

//! What the records of a DCT-4 phone's permanent memory are for, by record id, and the ones a phone writes again at every
//! start.
//!
//! The ids are the same on every DCT-4 build read, with the same counts or close to them in each build's own directory of
//! record types \[C:fw: the 6220 06.34, 6610i 04.40, 7250i 05.41, 5140 03.17 and 3220 06.22\]; what a record holds is laid
//! out differently in each, so a row names the record's use and nothing inside it. A record without a row is called by its
//! number: no use is guessed.
//!
//! A row says which builds it was measured on: one thing was done on the phone, and the store compared with one that only
//! started. On another build the same id is taken for the same use.

/// What a record id is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordUse {
    /// The record id.
    pub id: u16,
    /// Its use in a few words.
    pub words: &'static str,
    /// The builds it was measured on, by product and version, as their MCU's identity spells them.
    pub measured: &'static [(&'static str, &'static str)],
    /// How.
    pub src: &'static str,
}

/// The build whose store was compared action by action.
const B6220: &[(&str, &str)] = &[("RH-20", "6.34")];

/// The FileManager's records: each file of five builds' factory images read through them.
const FILES: &[(&str, &str)] = &[
    ("NHL-4JX", "5.41"),
    ("NPL-5", "3.17"),
    ("RH-20", "6.34"),
    ("RH-37", "06.22"),
    ("RM-37", "4.40"),
];

/// The uses known, by id.
pub const USES: &[RecordUse] = &[
    RecordUse {
        id: 18,
        words: "Java apps' files",
        measured: &[("RH-37", "06.22")],
        src: "[C:run] the 3220's Java apps read out of its factory image, equal to its content pack's",
    },
    RecordUse {
        id: 19,
        words: "Messages' files",
        measured: B6220,
        src: "[C:run] a multimedia message received: its data as the network sent them",
    },
    RecordUse {
        id: 51,
        words: "Calendar, to-do and notes",
        measured: B6220,
        src: "[C:run] a to-do note made in the menu: one record more, its text and dates in it",
    },
    RecordUse {
        id: 58,
        words: "Contacts",
        measured: B6220,
        src: "[C:run] a contact written over the cable: one record more, its name and number in it",
    },
    RecordUse {
        id: 66,
        words: "Contacts' index",
        measured: B6220,
        src: "[C:run] a contact written over the cable: nine records of it changed with the contact's own",
    },
    RecordUse {
        id: 150,
        words: "Text messages' words",
        measured: B6220,
        src: "[C:run] a text message received: one record more, its words in it without sender or time",
    },
    RecordUse {
        id: 157,
        words: "Files' names and folders",
        measured: FILES,
        src: "[C:run] the FileManager's objects, held to the phones' own listing over the cable",
    },
    RecordUse {
        id: 158,
        words: "Files' contents",
        measured: FILES,
        src: "[C:run] the FileManager's data, equal to the content packs' files byte for byte",
    },
];

/// The records a build writes again at every start, with nothing done on the phone, by id and sub-index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StartUp {
    /// The product.
    pub product: &'static str,
    /// The version.
    pub version: &'static str,
    /// The records.
    pub records: &'static [(u16, u16)],
    /// How it was measured.
    pub src: &'static str,
}

/// The builds whose start-up was measured.
pub const START_UP: &[StartUp] = &[StartUp {
    product: "RH-20",
    version: "6.34",
    records: &[(8, 7), (11, 14), (50, 1), (50, 2), (53, 1), (55, 0), (181, 1)],
    src: "[C:run] a start from the factory image and nothing else, and every other run's difference from it",
}];

/// The use of record `id`.
#[must_use]
pub fn use_of(id: u16) -> Option<&'static RecordUse> {
    USES.iter().find(|u| u.id == id)
}

/// The records the build of `product` and `version` writes again at every start; none where it was not measured.
#[must_use]
pub fn start_up(product: &str, version: &str) -> &'static [(u16, u16)] {
    START_UP
        .iter()
        .find(|s| s.product == product && s.version == version)
        .map_or(&[], |s| s.records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_in_order_each_with_its_evidence() {
        assert!(USES.is_sorted_by(|a, b| a.id < b.id));
        for u in USES {
            assert!(
                !u.words.is_empty() && !u.measured.is_empty() && u.src.starts_with("[C:run] "),
                "{u:?}"
            );
            assert!(u.measured.is_sorted());
        }
        for s in START_UP {
            assert!(s.records.is_sorted() && s.src.starts_with("[C:run] "));
        }
    }

    #[test]
    fn a_use_and_a_start_up_are_looked_up() {
        assert_eq!(use_of(158).map(|u| u.words), Some("Files' contents"));
        assert_eq!(use_of(5), None);
        assert!(start_up("RH-20", "6.34").contains(&(53, 1)));
        assert!(start_up("RH-20", "4.08").is_empty());
    }
}
