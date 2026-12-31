// SPDX-License-Identifier: MPL-2.0

//! A function's name as the compiler writes it (Rust's v0 mangling, RFC 2603), read far enough to give a crate in it
//! another number ([`renumbered`]): a name holds each crate as `Cs`, its number in base 62, `_` and its own name, and
//! says a part it has already said by the place where that stood, so a number of another length moves the places after
//! it.

use std::collections::BTreeMap;

/// The digits of a base-62 number.
const DIGITS: &[u8; 62] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The name `name` with each crate's number replaced as `number` says (the crate's name and its number in; `None`: it
/// stays), the places it names moved along. A name that is no v0 name, or a part of the grammar not read here, is
/// `None`. A function kept to its module has the module's file before its name (`FILE;NAME`), which stays.
pub(super) fn renumbered(name: &str, number: &dyn Fn(&str, &str) -> Option<String>) -> Option<String> {
    let (file, own) = name.rsplit_once(';').map_or(("", name), |(f, n)| (f, n));
    let mut r = Reader::new(own, number)?;
    r.path()?;
    // the crate it was made in, then what the compiler's back end hangs on (`.llvm.…`)
    if matches!(r.peek(), Some(b'C' | b'M' | b'X' | b'Y' | b'N' | b'I' | b'B')) {
        r.path()?;
    }
    let tail = r.text.get(r.at..)?;
    r.out.push_str(tail);
    let sep = if file.is_empty() { "" } else { ";" };
    Some(format!("{file}{sep}_R{}", r.out))
}

/// The function `name` is of, a closure's the one it stands in: its crate and its own name.
pub(super) fn function(name: &str) -> Option<(&str, &str)> {
    let own = name.rsplit_once(';').map_or(name, |(_, n)| n);
    let mut r = Reader::new(own, &|_, _| None)?;
    r.path()?;
    Some((r.krate?, r.function?))
}

struct Reader<'a> {
    /// The name after `_R`: the places count from here.
    text: &'a str,
    at: usize,
    out: String,
    /// Where each part that can be named again began, and where it begins now.
    moved: BTreeMap<usize, usize>,
    number: &'a dyn Fn(&str, &str) -> Option<String>,
    /// The first crate named: the one the name's path begins in.
    krate: Option<&'a str>,
    /// The function named last on the way out of the path.
    function: Option<&'a str>,
}

impl<'a> Reader<'a> {
    fn new(name: &'a str, number: &'a dyn Fn(&str, &str) -> Option<String>) -> Option<Reader<'a>> {
        Some(Reader {
            text: name.strip_prefix("_R")?,
            at: 0,
            out: String::with_capacity(name.len()),
            moved: BTreeMap::new(),
            number,
            krate: None,
            function: None,
        })
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn take(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    /// Takes `c` where it is next, and says it.
    fn say(&mut self, c: u8) -> bool {
        let here = self.peek() == Some(c);
        if here {
            self.at += 1;
            self.out.push(char::from(c));
        }
        here
    }

    /// Takes the next `n` bytes and says them.
    fn copy(&mut self, n: usize) -> Option<&'a str> {
        let s = self.text.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        self.out.push_str(s);
        Some(s)
    }

    /// A base-62 number and its `_`, said by nobody yet.
    fn base62(&mut self) -> Option<&'a str> {
        let len = self.text.get(self.at..)?.find('_')?;
        let s = &self.text[self.at..self.at + len];
        self.at += len + 1;
        Some(s)
    }

    /// The same, said as it stands.
    fn base62_kept(&mut self) -> Option<()> {
        let from = self.at;
        self.base62()?;
        let s = &self.text[from..self.at];
        self.out.push_str(s);
        Some(())
    }

    /// The tag a part begins with; its place is one that can be named again.
    fn tag(&mut self) -> Option<u8> {
        self.moved.insert(self.at, self.out.len());
        self.take()
    }

    /// After `B`: a part said before, by its place.
    fn again(&mut self) -> Option<()> {
        let place = value(self.base62()?)?;
        let now = *self.moved.get(&place)?;
        self.out.push('B');
        self.out.push_str(&base62_of(now));
        Some(())
    }

    /// `T…E`: parts up to the end mark.
    fn until_end(&mut self, part: fn(&mut Self) -> Option<()>) -> Option<()> {
        while !self.say(b'E') {
            part(self)?;
        }
        Some(())
    }

    fn undisambiguated(&mut self) -> Option<&'a str> {
        self.say(b'u');
        let digits = self.text.get(self.at..)?.bytes().take_while(u8::is_ascii_digit).count();
        let n: usize = self.copy(digits)?.parse().ok()?;
        self.say(b'_');
        self.copy(n)
    }

    fn identifier(&mut self) -> Option<&'a str> {
        if self.say(b's') {
            self.base62_kept()?;
        }
        self.undisambiguated()
    }

    /// After `C`: a crate, its number and its name.
    fn krate(&mut self) -> Option<()> {
        if self.peek() != Some(b's') {
            return self.undisambiguated().map(|_| ());
        }
        self.at += 1;
        let old = self.base62()?.to_owned();
        let rest = self.text.get(self.at..)?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let n: usize = rest[..digits].parse().ok()?;
        let name = rest[digits..].strip_prefix('_').unwrap_or(&rest[digits..]).get(..n)?;
        let new = (self.number)(name, &old).unwrap_or(old);
        self.krate.get_or_insert(name);
        self.out.push('s');
        self.out.push_str(&new);
        self.out.push('_');
        self.undisambiguated().map(|_| ())
    }

    fn path(&mut self) -> Option<()> {
        let c = self.tag()?;
        if c == b'B' {
            return self.again();
        }
        self.out.push(char::from(c));
        match c {
            b'C' => self.krate(),
            b'M' | b'X' => {
                if self.say(b's') {
                    self.base62_kept()?;
                }
                self.path()?;
                self.kind()?;
                if c == b'X' { self.path() } else { Some(()) }
            }
            b'Y' => {
                self.kind()?;
                self.path()
            }
            b'N' => {
                let of = self.copy(1)?;
                self.path()?;
                let name = self.identifier()?;
                // `v`: a value's name, a function's; a closure and what the compiler makes are of the one around them
                if of == "v" {
                    self.function = Some(name);
                }
                Some(())
            }
            b'I' => {
                self.path()?;
                let function = self.function;
                self.until_end(Self::argument)?;
                self.function = function;
                Some(())
            }
            _ => None,
        }
    }

    fn argument(&mut self) -> Option<()> {
        if self.say(b'L') {
            self.base62_kept()
        } else if self.say(b'K') {
            self.constant()
        } else {
            self.kind()
        }
    }

    /// A type.
    fn kind(&mut self) -> Option<()> {
        if matches!(self.peek()?, b'C' | b'M' | b'X' | b'Y' | b'N' | b'I') {
            return self.path();
        }
        let c = self.tag()?;
        if c == b'B' {
            return self.again();
        }
        self.out.push(char::from(c));
        match c {
            b'a'..=b'z' => Some(()),
            b'A' => {
                self.kind()?;
                self.constant()
            }
            b'S' | b'P' | b'O' => self.kind(),
            b'R' | b'Q' => {
                if self.say(b'L') {
                    self.base62_kept()?;
                }
                self.kind()
            }
            b'T' => self.until_end(Self::kind),
            b'F' => {
                self.binder()?;
                self.say(b'U');
                if self.say(b'K') && !self.say(b'C') {
                    self.undisambiguated()?;
                }
                self.until_end(Self::kind)?;
                self.kind()
            }
            b'D' => {
                self.binder()?;
                self.until_end(|r| {
                    r.path()?;
                    while r.say(b'p') {
                        r.undisambiguated()?;
                        r.kind()?;
                    }
                    Some(())
                })?;
                if self.say(b'L') { self.base62_kept() } else { None }
            }
            _ => None,
        }
    }

    fn binder(&mut self) -> Option<()> {
        if self.say(b'G') { self.base62_kept() } else { Some(()) }
    }

    fn constant(&mut self) -> Option<()> {
        let c = self.tag()?;
        if c == b'B' {
            return self.again();
        }
        self.out.push(char::from(c));
        match c {
            b'p' => Some(()),
            b'R' | b'Q' => self.constant(),
            b'A' | b'T' => self.until_end(Self::constant),
            b'V' => {
                self.path()?;
                match self.take()? {
                    b'U' => self.out.push('U'),
                    b'T' => {
                        self.out.push('T');
                        self.until_end(Self::constant)?;
                    }
                    b'S' => {
                        self.out.push('S');
                        self.until_end(|r| {
                            r.identifier()?;
                            r.constant()
                        })?;
                    }
                    _ => return None,
                }
                Some(())
            }
            // a value: `n` for a negative one, hexadecimal digits, `_`
            _ => self.base62_kept(),
        }
    }
}

/// A base-62 number's value, its `_` taken off: none is 0, and each other one more than its digits say.
fn value(digits: &str) -> Option<usize> {
    if digits.is_empty() {
        return Some(0);
    }
    let mut n = 0usize;
    for d in digits.bytes() {
        let d = DIGITS.iter().position(|&x| x == d)?;
        n = n.checked_mul(62)?.checked_add(d)?;
    }
    n.checked_add(1)
}

/// `n` as a base-62 number with its `_`.
fn base62_of(n: usize) -> String {
    let mut out = vec![b'_'];
    if let Some(mut n) = n.checked_sub(1) {
        loop {
            out.push(DIGITS[n % 62]);
            n /= 62;
            if n == 0 {
                break;
            }
        }
    }
    out.reverse();
    out.into_iter().map(char::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The crate `core` numbered `new`; every other as it was.
    fn core_as(name: &str, new: &str) -> Option<String> {
        renumbered(name, &|krate, _| (krate == "core").then(|| new.to_owned()))
    }

    #[test]
    fn a_function_is_known_by_its_crate_and_its_own_name() {
        let closure =
            "a.1-cgu.0;_RNCINvMNtNtCs1_3foo8dispatch5exitsINtB7_10DispatcherNtB9_1XE11run_variantNvB9_3fabEs0_0B9_";
        assert_eq!(function(closure), Some(("foo", "run_variant")));
        assert_eq!(function("_RNvXCs1_3fooNtCs2_3bar1XNtB2_1Y4read"), Some(("foo", "read")));
        assert_eq!(function("main"), None);
    }

    #[test]
    fn a_crate_s_number_changes_and_the_places_named_later_move_along() {
        // the impl's path named again (`NtB4_`) stands behind the number, which grows by two letters
        let name = "_RNvMs_NtNtCsabcdefghi_4core3num7dec2fltNtB4_7Decimal5parse";
        let longer = core_as(name, "abcdefghiXY").unwrap();
        assert_eq!(longer, "_RNvMs_NtNtCsabcdefghiXY_4core3num7dec2fltNtB4_7Decimal5parse");
        // what stands behind the number is named by a place that moves with it, what stands before it is not
        let name = "_RINvCs1_3foo3barNtCs1_4core3FooNtBg_3BazBt_E";
        assert_eq!(
            core_as(name, "123").as_deref(),
            Some("_RINvCs1_3foo3barNtCs123_4core3FooNtBg_3BazBv_E")
        );
        // a function kept to its module
        assert_eq!(
            core_as("foo.1a2b-cgu.0;_RNvNtCs1_4core3fmt5write", "22").as_deref(),
            Some("foo.1a2b-cgu.0;_RNvNtCs22_4core3fmt5write")
        );
    }

    #[test]
    fn base_62_numbers_are_read_as_they_are_written() {
        for n in [0, 1, 2, 11, 62, 63, 64, 3_844, 3_907, 1_000_000] {
            let s = base62_of(n);
            assert_eq!(value(s.strip_suffix('_').unwrap()), Some(n), "{s}");
        }
        assert_eq!(
            (base62_of(0).as_str(), base62_of(1).as_str(), base62_of(63).as_str()),
            ("_", "0_", "10_")
        );
    }

    #[test]
    fn a_name_of_another_kind_is_left_alone() {
        for name in [
            "main",
            "_ZN4core3fmt5Write9write_fmt17h0123456789abcdefE",
            "_R",
            "_RNvCs1_4co",
        ] {
            assert_eq!(core_as(name, "2"), None, "{name}");
        }
    }
}
