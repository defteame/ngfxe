// SPDX-License-Identifier: MPL-2.0

//! Synthetic IMEIs generated at run time: Luhn-valid 15-digit values from a seed, never committed (the guard refuses
//! IMEI-shaped literals, `imei-number`).

use crate::rng::Rng;

/// The Luhn check digit for `digits` (the 14 digits before it). The PMM writer (`ngfxe-fw-write`) keeps its own copy on
/// purpose: this one is the oracle its virgin IMEI is checked against, so it shares no code with it.
#[must_use]
pub fn luhn_digit(digits: &[u8]) -> u8 {
    let mut sum = 0u32;
    for (i, &d) in digits.iter().rev().enumerate() {
        let mut v = u32::from(d);
        if i % 2 == 0 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    ((10 - sum % 10) % 10) as u8
}

/// A Luhn-valid 15-digit IMEI from `rng`.
#[must_use]
pub fn synthetic(rng: &mut Rng) -> String {
    let mut d: Vec<u8> = (0..14).map(|_| (rng.below(10)) as u8).collect();
    let c = luhn_digit(&d);
    d.push(c);
    d.iter().map(|x| char::from(b'0' + x)).collect()
}

/// Whether a 15-digit string passes the Luhn check.
#[must_use]
pub fn is_luhn_valid(s: &str) -> bool {
    let digits: Vec<u8> = s.bytes().map(|b| b.wrapping_sub(b'0')).collect();
    digits.len() == 15
        && digits.iter().all(|d| *d < 10)
        && digits.split_last().is_some_and(|(c, rest)| luhn_digit(rest) == *c)
}

#[cfg(test)]
mod tests {
    use super::{is_luhn_valid, synthetic};
    use crate::rng::Rng;

    #[test]
    fn generated_values_are_luhn_valid() {
        let mut r = Rng::seeded(99);
        for _ in 0..20 {
            let s = synthetic(&mut r);
            assert_eq!(s.len(), 15);
            assert!(is_luhn_valid(&s), "{s}");
        }
        let mut bad = synthetic(&mut r).into_bytes();
        let last = bad.len() - 1;
        bad[last] = b'0' + (bad[last] - b'0' + 1) % 10;
        assert!(!is_luhn_valid(std::str::from_utf8(&bad).unwrap()));
    }
}
