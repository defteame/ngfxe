// SPDX-License-Identifier: MPL-2.0

//! Fixed-size message buffers: a message written into a `size`-byte buffer keeps at most `size - 1` bytes. The
//! resolver's refusals pass through three of them and the configuration id through a fourth, so the texts stay
//! byte-identical to the recorded ones.

use alloc::string::String;

/// A refusal's reason: 256 bytes.
pub(crate) const WHY: usize = 256;
/// The board list of a pairing refusal: 160 bytes.
pub(crate) const LIST: usize = 160;
/// The default board's refusal inside "no board of product … admits …": 224 bytes.
pub(crate) const FIRST: usize = 224;
/// The machine configuration id: 192 bytes.
pub(crate) const CFG_ID: usize = 192;

/// What a `size`-byte buffer keeps of a message: the first `size - 1` bytes, backed off to a character boundary (every
/// string the resolver formats is ASCII).
pub(crate) fn fit(mut s: String, size: usize) -> String {
    let max = size.saturating_sub(1);
    if s.len() > max {
        let mut cut = max;
        while cut > 0 && !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::fit;
    use alloc::string::String;

    #[test]
    fn keeps_size_minus_one() {
        assert_eq!(fit(String::from("abcdef"), 4), "abc");
        assert_eq!(fit(String::from("abc"), 4), "abc");
        assert_eq!(fit(String::from("abcd"), 4), "abc");
        assert_eq!(fit(String::from("ab"), 0), "");
        assert_eq!(fit(String::from("aé"), 3), "a");
    }
}
