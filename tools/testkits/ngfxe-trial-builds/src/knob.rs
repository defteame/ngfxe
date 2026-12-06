// SPDX-License-Identifier: MPL-2.0

//! **A trial's or an instrument's knobs**: a step budget, a count and a list of names read from the environment, the
//! one reading of each, which every trial and instrument with such a knob takes.

/// The step count `var` sets, a count as `ngfxe run --steps` spells it (`266.3M`, `40K`, `2G`, `0x100`; read exactly,
/// `ngfxe_emu_spec::count::parse_count_all`) with `_` separators allowed (`400_000_000`), else `default`.
#[must_use]
pub fn budget(var: &str, default: u64) -> u64 {
    std::env::var(var).ok().and_then(|v| count_of(&v)).unwrap_or(default)
}

/// The count `var` sets, as [`budget`] reads it, where it is not 0; else `default` (a repetitions' knob: none is no
/// measurement).
#[must_use]
pub fn count(var: &str, default: u64) -> u64 {
    match budget(var, default) {
        0 => default,
        n => n,
    }
}

/// The comma-separated names `var` lists (each trimmed, the empty ones dropped), or `None` when it is unset or empty.
#[must_use]
pub fn list(var: &str) -> Option<Vec<String>> {
    let v = std::env::var(var).ok().filter(|v| !v.trim().is_empty())?;
    Some(
        v.split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

/// A count as a knob spells it: `ngfxe run --steps`'s spelling, trimmed, its `_` separators dropped.
fn count_of(v: &str) -> Option<u64> {
    ngfxe_emu_spec::count::parse_count_all(&v.trim().replace('_', ""))
}

#[cfg(test)]
mod tests {
    use super::count_of;

    #[test]
    fn a_budget_is_a_count_as_the_runs_steps_spell_it_with_separators() {
        assert_eq!(count_of("400_000_000"), Some(400_000_000));
        assert_eq!(count_of(" 30000000 "), Some(30_000_000));
        assert_eq!(count_of("266.3M"), Some(266_300_000));
        assert_eq!(count_of("1_250M"), Some(1_250_000_000));
        // read exactly, not through a double (0.29 x 1e6 is 289999.99999999994)
        assert_eq!(count_of("0.29M"), Some(290_000));
        assert_eq!(count_of("2M"), Some(2_000_000));
        assert_eq!(count_of("40k"), Some(40_000));
        assert_eq!(count_of("1.5G"), Some(1_500_000_000));
        assert_eq!(count_of("0x100"), Some(256));
        // a fraction below one step rounds to the nearest; past nine decimals the digits are dropped
        assert_eq!(count_of("1.2345678M"), Some(1_234_568));
        assert_eq!(count_of("1.1234567891G"), Some(1_123_456_789));
        for bad in ["", "M", ".M", ".5M", "1e6", "-1M", "x", "0x", "12 M"] {
            assert_eq!(count_of(bad), None, "{bad}");
        }
    }
}
