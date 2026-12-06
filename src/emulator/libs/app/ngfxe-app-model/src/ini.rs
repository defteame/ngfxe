// SPDX-License-Identifier: MPL-2.0

//! The INI text the key map is written in: read line by line, each line carrying its number, so a caller's error
//! names the line.
//!
//! ```text
//! ; a comment (';' or '#' first on its line)
//! [section]
//! key = value
//! ```
//!
//! and nothing else: no quoting, no continuation lines, no escapes. A value runs to the end of its line, trimmed; what
//! it means, and whether a trailing `; comment` may follow, is the caller's business. A UTF-8 byte-order mark before
//! the first line is skipped (Notepad writes one). Section and key names are kept as written; callers compare them
//! without regard to ASCII case. Nothing is truncated.

/// One `key = value` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IniLine {
    /// The 1-based line number.
    pub line: u32,
    /// The section it is in; empty before the first section header.
    pub section: String,
    /// The key, trimmed.
    pub key: String,
    /// The value, trimmed.
    pub value: String,
}

/// What [`IniReader`]'s [`Iterator::next`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IniNext {
    /// A `key = value` line.
    Pair(IniLine),
    /// A line that is none of a comment, a section header or a pair: its number and its text, trimmed.
    Bad {
        /// The 1-based line number.
        line: u32,
        /// The line's text, trimmed.
        text: String,
    },
}

/// Reads INI text a line at a time.
#[derive(Clone, Debug)]
pub struct IniReader<'a> {
    rest: &'a str,
    line: u32,
    section: String,
}

/// A blank: space, tab and carriage return.
fn blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r'
}

impl<'a> IniReader<'a> {
    /// A reader at the start of `text`.
    #[must_use]
    pub fn new(text: &'a str) -> IniReader<'a> {
        IniReader {
            rest: text,
            line: 0,
            section: String::new(),
        }
    }
}

impl Iterator for IniReader<'_> {
    type Item = IniNext;

    /// The next pair or bad line, skipping blank lines and comments; a section header sets the section of the lines
    /// after it. `None` at the end of the text.
    fn next(&mut self) -> Option<IniNext> {
        while !self.rest.is_empty() {
            let (raw, rest) = match self.rest.find('\n') {
                Some(i) => (&self.rest[..i], &self.rest[i + 1..]),
                None => (self.rest, ""),
            };
            self.rest = rest;
            self.line += 1;
            let raw = if self.line == 1 {
                raw.strip_prefix('\u{FEFF}').unwrap_or(raw)
            } else {
                raw
            };
            let b = raw.trim_start_matches(blank);
            if b.is_empty() || b.starts_with(';') || b.starts_with('#') {
                continue;
            }
            if let Some(inner) = b.strip_prefix('[') {
                let Some(close) = inner.find(']') else {
                    return Some(IniNext::Bad {
                        line: self.line,
                        text: b.trim_matches(blank).to_owned(),
                    });
                };
                self.section = inner[..close].trim_matches(blank).to_owned();
                continue;
            }
            let Some(eq) = b.find('=') else {
                return Some(IniNext::Bad {
                    line: self.line,
                    text: b.trim_matches(blank).to_owned(),
                });
            };
            return Some(IniNext::Pair(IniLine {
                line: self.line,
                section: self.section.clone(),
                key: b[..eq].trim_matches(blank).to_owned(),
                value: b[eq + 1..].trim_matches(blank).to_owned(),
            }));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(n: IniNext) -> IniLine {
        match n {
            IniNext::Pair(p) => p,
            IniNext::Bad { line, text } => panic!("line {line} is bad: {text}"),
        }
    }

    #[test]
    fn pairs_sections_comments_and_numbers() {
        let text =
            "\u{FEFF}; first\r\n[keys]\r\n  F1 = lsk ; left\r\n# c\r\n\r\n[ other ]\nk=v\n=\nno equals here\n[open";
        let mut r = IniReader::new(text);
        let a = pair(r.next().unwrap());
        assert_eq!((a.line, a.section.as_str(), a.key.as_str()), (3, "keys", "F1"));
        assert_eq!(
            a.value, "lsk ; left",
            "the value's own comment is the caller's business"
        );
        let b = pair(r.next().unwrap());
        assert_eq!(
            (b.line, b.section.as_str(), b.key.as_str(), b.value.as_str()),
            (7, "other", "k", "v")
        );
        let c = pair(r.next().unwrap());
        assert_eq!((c.line, c.key.as_str(), c.value.as_str()), (8, "", ""));
        assert_eq!(
            r.next(),
            Some(IniNext::Bad {
                line: 9,
                text: "no equals here".into()
            })
        );
        assert_eq!(
            r.next(),
            Some(IniNext::Bad {
                line: 10,
                text: "[open".into()
            })
        );
        assert_eq!(r.next(), None);
    }

    #[test]
    fn a_bom_only_counts_on_the_first_line() {
        let mut r = IniReader::new("a=1\n\u{FEFF}b=2\n");
        assert_eq!(pair(r.next().unwrap()).key, "a");
        assert_eq!(pair(r.next().unwrap()).key, "\u{FEFF}b");
    }
}
