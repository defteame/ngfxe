// SPDX-License-Identifier: MPL-2.0

//! Whether the phone was writing when its image was taken. The phone answers the cable, and shows a photo as taken,
//! seconds before its flash holds the file \[C:run: 2 to 7 s for 58 KB on a 6220\], so an image taken then holds a file
//! cut short; and an image taken while the phone clears a page for reuse holds some records twice.

use core::fmt;

/// The state the phone's stores were left in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Integrity {
    /// The files that stop before their end.
    pub cut_short: usize,
    /// The records, and the sectors of a volume, whose writing was not finished, and those being replaced by them: the files
    /// are read from the latter.
    pub unfinished: usize,
    /// The records, and the sectors of a volume, there are two live copies of.
    pub twice: usize,
}

impl Integrity {
    /// Whether the phone was not writing.
    #[must_use]
    pub const fn at_rest(&self) -> bool {
        self.cut_short == 0 && self.unfinished == 0 && self.twice == 0
    }
}

impl fmt::Display for Integrity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let plural = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
        match *self {
            Integrity {
                cut_short: 0,
                unfinished: 0,
                twice: 0,
            } => f.write_str("At rest"),
            Integrity { twice: n, .. } if n > 0 => write!(
                f,
                "Kept during a clean-up: {n} {} two copies",
                plural(n, "record has", "records have")
            ),
            Integrity { cut_short: 0, .. } => f.write_str("The phone was writing when this was kept"),
            Integrity { cut_short: n, .. } => write!(
                f,
                "The phone was writing when this was kept: {n} {} may be cut short",
                plural(n, "file", "files")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::Integrity;

    #[test]
    fn the_verdict_in_words() {
        let say = |cut_short, unfinished, twice| {
            let i = Integrity {
                cut_short,
                unfinished,
                twice,
            };
            assert_eq!(i.at_rest(), cut_short + unfinished + twice == 0);
            i.to_string()
        };
        assert_eq!(say(0, 0, 0), "At rest");
        assert_eq!(
            say(1, 2, 0),
            "The phone was writing when this was kept: 1 file may be cut short"
        );
        assert_eq!(say(0, 1, 0), "The phone was writing when this was kept");
        assert_eq!(say(2, 0, 1), "Kept during a clean-up: 1 record has two copies");
    }
}
