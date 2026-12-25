// SPDX-License-Identifier: MPL-2.0

//! **What a cell broadcast holds**: a topic, by its number, a language, if it says one, and a text in [`pages`]. The
//! network (`ngfxe-vnet`) sends it to every phone in the cell; the command line and the apps check it with the same
//! rules before they give it to the network, the apps' page by its twin of them.
//!
//! A page holds 82 octets (23.041 s9.4.1.2.5): 93 characters of the default alphabet, or 41 of UCS-2, which a text goes
//! in as a whole as soon as one of its characters is not in the default alphabet. A language the coding has no number
//! for stands before the text and takes some of that room (23.038 s5).

use crate::sms::{Alphabet, Parts, parts_of};

/// The highest topic a phone's menu takes: 23.041 s9.4.1.2.2 has the 1000 lowest message identifiers entered by their
/// decimal numbers, 000 to 999.
pub const TOPIC_MAX: u16 = 999;

/// The topic of the area's name, which a phone shows by its operator's name with its cell information on (Phase 2+
/// networks' channel 050).
pub const TOPIC_AREA: u16 = 50;

/// The most pages of a text (23.041 s9.4.1.2.4: four bits).
pub const PAGES_MAX: usize = 15;

/// The languages a coding in the default alphabet names by its number, from 0 (23.038 s5): German, English, Italian,
/// French, Spanish, Dutch, Swedish, Danish, Portuguese, Finnish, Norwegian, Greek, Turkish, Hungarian, Polish.
pub const LANGUAGES: [&str; 15] = [
    "de", "en", "it", "fr", "es", "nl", "sv", "da", "pt", "fi", "no", "el", "tr", "hu", "pl",
];

/// Why a cell broadcast is not sent ([`broadcast`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum NoBroadcast {
    /// The topic is past [`TOPIC_MAX`].
    Topic,
    /// The language is not two small letters (ISO 639).
    Language,
    /// The text is empty, or spaces alone.
    Blank,
    /// The text takes more than [`PAGES_MAX`] pages.
    Long,
}

/// The places of `alphabet` a page of a text in `language` holds (none said: empty): the language's two letters take
/// three of the default alphabet's 93 where the coding has no number for it, and one of UCS-2's 41.
#[must_use]
pub fn page_room(alphabet: Alphabet, language: &str) -> usize {
    match alphabet {
        Alphabet::Gsm7 if language.is_empty() || LANGUAGES.contains(&language) => 93,
        Alphabet::Gsm7 => 90,
        Alphabet::Ucs2 if language.is_empty() => 41,
        Alphabet::Ucs2 => 40,
    }
}

/// Cuts `text` in `language` into the pages it goes in, filled one after the other. No character is cut in two.
#[must_use]
pub fn pages<'t>(language: &str, text: &'t str) -> Parts<'t> {
    let alphabet = Alphabet::of(text);
    parts_of(text, alphabet, page_room(alphabet, language))
}

/// Whether the network can send `text` in `language` (empty: none said) on `topic`.
///
/// # Errors
///
/// [`NoBroadcast`]: why not.
pub fn broadcast(topic: u16, language: &str, text: &str) -> Result<(), NoBroadcast> {
    if topic > TOPIC_MAX {
        return Err(NoBroadcast::Topic);
    }
    if !language.is_empty() && !matches!(language.as_bytes(), [b'a'..=b'z', b'a'..=b'z']) {
        return Err(NoBroadcast::Language);
    }
    if text.trim().is_empty() {
        return Err(NoBroadcast::Blank);
    }
    if pages(language, text).count() > PAGES_MAX {
        return Err(NoBroadcast::Long);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn a_text_goes_in_pages() {
        let lengths = |t: &str| -> Vec<usize> { pages("", t).map(|p| p.chars().count()).collect() };
        assert_eq!(lengths("Area 1"), [6]);
        assert_eq!(lengths(&"a".repeat(93)), [93]);
        assert_eq!(lengths(&"a".repeat(94)), [93, 1]);
        assert_eq!(lengths(&"€".repeat(47)), [46, 1], "two places each, none cut in two");
        assert_eq!(lengths(&"ї".repeat(42)), [41, 1]);
        let of = |language: &str, t: &str| pages(language, t).count();
        assert_eq!(
            (of("en", &"a".repeat(93)), of("cs", &"a".repeat(93))),
            (1, 2),
            "no number for Czech"
        );
        assert_eq!((of("uk", &"ї".repeat(40)), of("uk", &"ї".repeat(41))), (1, 2));
    }

    #[test]
    fn a_broadcast_has_a_topic_and_a_text() {
        assert_eq!(broadcast(TOPIC_AREA, "", "Area 1"), Ok(()));
        assert_eq!(broadcast(0, "en", "x"), Ok(()));
        assert_eq!(broadcast(TOPIC_MAX + 1, "", "x"), Err(NoBroadcast::Topic));
        for bad in ["e", "eng", "EN", "e1", "ї"] {
            assert_eq!(broadcast(1, bad, "x"), Err(NoBroadcast::Language), "{bad}");
        }
        assert_eq!(broadcast(1, "", "  "), Err(NoBroadcast::Blank));
        assert_eq!(broadcast(1, "", &"a".repeat(93 * PAGES_MAX)), Ok(()));
        assert_eq!(
            broadcast(1, "", &"a".repeat(93 * PAGES_MAX + 1)),
            Err(NoBroadcast::Long)
        );
    }
}
