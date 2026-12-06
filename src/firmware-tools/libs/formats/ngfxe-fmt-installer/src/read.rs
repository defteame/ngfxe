// SPDX-License-Identifier: MPL-2.0

//! The installers' own bounded readers: NUL-ended strings of a header in one byte or in UTF-16LE units. The shared
//! bounded reads are `ngfxe_fw_core::read`'s, and a slice's integers `ngfxe_bytes::endian`'s.

/// The bytes from `at` up to (not including) the first NUL within `max` bytes, and the index after the NUL.
pub(crate) fn cstr(b: &[u8], at: usize, max: usize) -> Option<(&[u8], usize)> {
    let end = at.checked_add(max)?.min(b.len());
    let window = b.get(at..end)?;
    let z = window.iter().position(|&c| c == 0)?;
    Some((window.get(..z)?, at.checked_add(z)?.checked_add(1)?))
}

/// The UTF-16LE units from `at` up to (not including) the first `0x0000` unit within `max` bytes, and the index
/// after it.
pub(crate) fn wstr(b: &[u8], at: usize, max: usize) -> Option<(&[u8], usize)> {
    let end = at.checked_add(max)?.min(b.len());
    let mut q = at;
    while q.checked_add(1)? < end {
        if b.get(q) == Some(&0) && b.get(q.saturating_add(1)) == Some(&0) {
            return Some((b.get(at..q)?, q.saturating_add(2)));
        }
        q = q.saturating_add(2);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{cstr, wstr};

    #[test]
    fn readers_are_bounded() {
        let b = [1u8, 2, 3, 4, 5, 6, 7, 8, 0, b'x'];
        assert_eq!(cstr(&b, 5, 64), Some((&b[5..8], 9)));
        assert_eq!(cstr(&b, 9, 64), None, "no NUL before the end");
        assert_eq!(cstr(&b, 0, 3), None, "no NUL within max");
        let w = [b'a', 0, b'b', 0, 0, 0, b'c'];
        assert_eq!(wstr(&w, 0, 64), Some((&w[..4], 6)));
        assert_eq!(wstr(&w, 6, 64), None);
    }
}
