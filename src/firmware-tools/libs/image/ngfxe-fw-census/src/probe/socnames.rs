// SPDX-License-Identifier: MPL-2.0

//! The SoC and companion-chip names an image spells: which baseband ASIC, which application processor, which
//! energy-management chip the software says it was built for.
//!
//! A BB5 phone's software names its silicon in its own text: a driver's source name (`hw_mdi_rap3g.c`), a partition
//! (`RAP3NAND`), a loader's message, an algorithm token (`OMAP1710 …`) \[C:fw\]. The probe reads the image's words
//! (runs of letters and digits) and keeps those of a small vocabulary, upper-cased:
//!
//! | Family | Words kept |
//! |---|---|
//! | the cellular engine's ASIC | a word that starts `RAPGSM`, `RAP3G`, `RAPIDO` or `RAPUYAMA`, 14 characters at most; `RAP3` and `RAP3NAND` |
//! | the application processor | `OMAP` and three or four digits (a letter or two may follow); `HELEN`, `HELEN2`, `HELEN3`; `NOMADIK`; `STN` and four digits; `MXC` and three digits; `BCM` and four digits |
//! | energy management | `RETU`, `TAHVO`, `VILMA`, `AVILMA`, `BETTY`, `GAZOO`; `TWL` and four digits; the UEM and its variants in capitals (`UEM`, `UEMK`, `UEMC`, `UEME`, `UEMEK`, `UEMS`, `UEMB`, `UEMR`, `UEMCR`, `UEMCLITE`) |
//!
//! A word is kept only whole: `RETURN` is not `RETU`. The names are identifiers, a few characters each; nothing
//! around them is read. The list tells what the build's text mentions: a driver that tells several chips apart names
//! them all, so a name is evidence that the software knows the chip, not that the board carries it (`[C:fw]` for the
//! name, `[D]` for any reading of it).

use std::collections::BTreeSet;

/// The most names one image's list holds.
pub const MAX_NAMES: usize = 48;

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

/// Whether the upper-cased word `w` is one of the vocabulary; `as_spelled` is the word in the image's own case.
fn kept(w: &str, as_spelled: &str) -> bool {
    const EXACT: &[&str] = &[
        "RAP3", "RAP3NAND", "HELEN", "HELEN2", "HELEN3", "NOMADIK", "RETU", "TAHVO", "VILMA", "AVILMA", "BETTY",
        "GAZOO",
    ];
    if EXACT.contains(&w) {
        return true;
    }
    if ["RAPGSM", "RAP3G", "RAPIDO", "RAPUYAMA"]
        .iter()
        .any(|p| w.starts_with(p))
    {
        return w.len() <= 14;
    }
    if let Some(rest) = w.strip_prefix("OMAP") {
        let d = rest.bytes().take_while(u8::is_ascii_digit).count();
        return (3..=4).contains(&d) && rest.len() <= d.saturating_add(2);
    }
    for (prefix, n) in [("STN", 4usize), ("MXC", 3), ("BCM", 4), ("TWL", 4)] {
        if let Some(rest) = w.strip_prefix(prefix) {
            return rest.len() == n && digits(rest);
        }
    }
    // the UEM's variants are spelled in capitals (`UEMK`, `UEMCLITE`): a mixed-case word is another word
    const UEM: &[&str] = &[
        "UEM", "UEMK", "UEMC", "UEME", "UEMEK", "UEMS", "UEMB", "UEMR", "UEMCR", "UEMCLITE",
    ];
    UEM.contains(&w) && as_spelled.bytes().all(|c| c.is_ascii_uppercase())
}

/// The SoC and companion-chip names `b` spells, upper-cased, sorted, each once (at most [`MAX_NAMES`]).
#[must_use]
pub fn scan(b: &[u8]) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut i = 0usize;
    while i < b.len() {
        let Some(&c) = b.get(i) else { break };
        if !c.is_ascii_alphabetic() {
            i = i.saturating_add(1);
            continue;
        }
        // a word starts here only when no letter or digit comes before it
        let start = i;
        let len = b.get(start..).map_or(0, |r| {
            r.iter().take(17).take_while(|x| x.is_ascii_alphanumeric()).count()
        });
        let whole = start
            .checked_sub(1)
            .and_then(|p| b.get(p))
            .is_none_or(|p| !p.is_ascii_alphanumeric());
        // only the vocabulary's first letters start a candidate
        let first = c.to_ascii_uppercase();
        if whole
            && (3..=16).contains(&len)
            && matches!(
                first,
                b'R' | b'O' | b'H' | b'N' | b'S' | b'M' | b'B' | b'T' | b'V' | b'A' | b'G' | b'U'
            )
            && let Some(word) = b.get(start..start.saturating_add(len))
        {
            let spelled: String = word.iter().map(|x| char::from(*x)).collect();
            let upper = spelled.to_ascii_uppercase();
            if kept(&upper, &spelled) && out.len() < MAX_NAMES {
                out.insert(upper);
            }
        }
        // skip the rest of this run of letters and digits: a word is taken whole or not at all
        i = start.saturating_add(
            b.get(start..)
                .map_or(1, |r| r.iter().take_while(|x| x.is_ascii_alphanumeric()).count())
                .max(1),
        );
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn the_vocabulary_is_read_as_whole_words() {
        let text = b"\0hw_mdi_rap3g.c\0RAP3NAND\0OMAP1710 UNISTORE-II ALG\0Retu and TAHVO\0UEMK\0UEMCLITE\0";
        assert_eq!(
            scan(text),
            ["OMAP1710", "RAP3G", "RAP3NAND", "RETU", "TAHVO", "UEMCLITE", "UEMK"]
        );
        assert_eq!(
            scan(b"RAPIDOYAWE_V11 BCM2727 STN8815 MXC300 TWL5031 omap2420es helen3"),
            [
                "BCM2727",
                "HELEN3",
                "MXC300",
                "OMAP2420ES",
                "RAPIDOYAWE",
                "STN8815",
                "TWL5031"
            ]
        );
    }

    #[test]
    fn longer_words_and_other_cases_are_not_names() {
        assert!(scan(b"RETURN TAHVOX BETTYS OMAP OMAP12 OMAP12345 Uemk uemk UEMGAIN XRETU RAP RAP4").is_empty());
        assert!(scan(b"TRAP3G WRAPGSM").is_empty(), "a name is a whole word");
        assert!(scan(&[]).is_empty());
    }
}
