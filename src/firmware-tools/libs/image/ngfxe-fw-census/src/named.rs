// SPDX-License-Identifier: MPL-2.0

//! What a package's own name spells (the type designator, the software version, the data package's version, the variant
//! words, a model number), for the packages the census does not open.
//!
//! A name is not a fact of the firmware: it is where a library files a package and what its publisher called it. The
//! census reads images, and a name only where nothing else can be read: a package listed from its archive's directory
//! without its data (`depth: listed`), a CDMA package whose members are enciphered (its `.NFP` archive's name carries
//! the model), a package that opened to nothing that names a product. Everything here is `[D]`, and the records and
//! exports that carry it say `name`.
//!
//! The grammar is Nokia's data-package naming, as the libraries spell it \[C: the libraries' listings\]:
//!
//! | Shape | Read as |
//! |---|---|
//! | `RM-356_EMEA_30.0.011_v7.02.exe` | designator, variant word, software version, package version |
//! | `RM-84_dp_v2.0_SW2.0537.1.7_EURO.exe` | designator, package version, software version (after `SW`), variant word |
//! | `RM-1_dp_v_11.02_MCUSW6.050308_EURO.exe` | the same with `v_` and `MCUSW` |
//! | `rm443_CareDP_9.13_OperatorDP.exe`, `rm495_CareDP_15.30_06.94.exe` | designator, package version (after `CareDP`), then a variant word or the software version |
//! | `RM-272_DP20_1.00__sw-05.51.exe` | designator, package version (after `DP20`), software version (after `sw-`) |
//! | `RM_247_EMEA_20.050_v05.00.exe`, `RM38_EMEA_11.03.exe` | a designator written in two tokens or without its hyphen |
//! | `BPT_A100V0400_6385_E1.NFP.exe` | an NFP package: operator code, software id, model number, variant |
//! | `nsm5_540.exe`, `Nse-1_v5.04.exe`, `3310_6.33.EXE` | a DCT-3 designator; a version; a model number |
//!
//! A name is split at `_`, spaces and brackets. A token is a designator when the designator grammars take it
//! (`ngfxe_fw_kb::normalise_any`: the general one, then DCT-3's); a version when it is digits and dots (two fields or
//! more), bare or after `SW`, `MCUSW`, `sw-`, `mcu`; a package version when it follows `v`, `CareDP` or `DP<n>`; a
//! variant word when it is letters (one or two digits may end it) and the name has spelled its designator before
//! it; a model when it is four digits and at most two letters. A `v` version in a name that spells no other
//! version is the software's (the DCT-3 packages' way).

use crate::push_unique;
use crate::record::NameFacts;

/// The words that are not variant words.
const STOP: &[&str] = &[
    "DP", "CAREDP", "V", "SW", "MCUSW", "MCU", "NFP", "EXE", "ZIP", "PART", "ONLY", "FOR", "INSTALL", "PDA",
];

/// Appends a word the name spells to `v`, once; an empty one is none.
fn push_word(v: &mut Vec<String>, x: String) {
    if !x.is_empty() {
        push_unique(v, x);
    }
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

/// Digits and dots, a digit first and last, at least one dot: `30.0.011`, `05.50`.
fn dotted(s: &str) -> bool {
    s.contains('.')
        && s.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        && s.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && s.as_bytes().last().is_some_and(u8::is_ascii_digit)
        && !s.contains("..")
}

/// Letters, then digits or nothing: a variant word (`EMEA`, `EURO2`).
fn word(s: &str) -> bool {
    let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    (2..=12).contains(&letters)
        && s.get(letters..)
            .is_some_and(|d| d.len() <= 2 && d.bytes().all(|c| c.is_ascii_digit()))
}

/// Four digits and at most two letters: a model number (`6385`, `5170i`).
fn model(s: &str) -> bool {
    let d = s.bytes().take_while(u8::is_ascii_digit).count();
    d == 4
        && s.get(d..)
            .is_some_and(|l| l.len() <= 2 && l.bytes().all(|c| c.is_ascii_alphabetic()))
}

/// A type designator `t` spells, by either grammar.
fn designator(t: &str) -> Option<String> {
    ngfxe_fw_kb::normalise_any(t).map(String::from)
}

/// The designator a name's first token spells when no table knows its prefix: two to four letters, a hyphen, one
/// to three digits, up to three letters (`DTE-1`, `HF-20`). Only a name's first token is read this way, and only
/// with its hyphen: that is where a data package's name carries its type.
fn leading_designator(t: &str) -> Option<String> {
    let letters = t.bytes().take_while(u8::is_ascii_alphabetic).count();
    let rest = t.get(letters..)?.strip_prefix('-')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let suffix = rest.get(digits..)?;
    ((2..=4).contains(&letters)
        && (1..=3).contains(&digits)
        && suffix.len() <= 3
        && suffix.bytes().all(|c| c.is_ascii_alphabetic()))
    .then(|| t.to_ascii_uppercase())
}

/// `name` without a final extension of one to four letters (`.exe`, `.zip`), twice (`.NFP.exe`).
fn stem(name: &str) -> &str {
    let mut s = name;
    for _ in 0..2 {
        match s.rsplit_once('.') {
            Some((head, ext)) if (1..=4).contains(&ext.len()) && ext.bytes().all(|c| c.is_ascii_alphabetic()) => {
                s = head;
            }
            _ => break,
        }
    }
    s
}

/// An NFP package's name: `[<digits>_]<operator>_<software id>_<model>_<variant>`, the software id one or two
/// capitals, three digits, `V`, four digits (`A100V0400`). Its operator code, software id and model.
fn nfp(tokens: &[&str]) -> Option<(String, String, String)> {
    let at = tokens.iter().position(|t| {
        let b = t.as_bytes();
        let letters = b.iter().take_while(|c| c.is_ascii_uppercase()).count();
        (1..=2).contains(&letters)
            && b.len() == letters.saturating_add(8)
            && b.get(letters..letters.saturating_add(3))
                .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
            && b.get(letters.saturating_add(3)) == Some(&b'V')
            && b.get(letters.saturating_add(4)..)
                .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    })?;
    let operator = at.checked_sub(1).and_then(|i| tokens.get(i))?;
    let m = tokens.get(at.saturating_add(1)).filter(|m| model(m))?;
    Some((
        (*operator).to_owned(),
        (*tokens.get(at)?).to_owned(),
        m.to_ascii_uppercase(),
    ))
}

/// What the file name `name` spells (the module's grammar). `name` is a last path segment.
#[must_use]
pub fn of_name(name: &str) -> NameFacts {
    let mut out = NameFacts {
        name: name.to_owned(),
        ..NameFacts::default()
    };
    let upper_nfp = name.to_ascii_uppercase();
    let tokens: Vec<&str> = stem(name)
        .split(['_', ' ', '(', ')', '[', ']'])
        .filter(|t| !t.is_empty())
        .collect();
    if (upper_nfp.contains(".NFP") || upper_nfp.contains("_NFP"))
        && let Some((operator, software, m)) = nfp(&tokens)
    {
        out.models.push(m);
        out.nfp = Some((software, operator));
        return out;
    }
    let mut v_versions: Vec<String> = Vec::new();
    // what the next version token is: the package's (after `v`, `CareDP`, `DP<n>`) or the software's
    let mut package_next = false;
    let mut i = 0usize;
    while let Some(&t) = tokens.get(i) {
        i = i.saturating_add(1);
        // a designator: one token, or its prefix and its number in two (`RM_247`)
        if let Some(d) = designator(t).or_else(|| if i == 1 { leading_designator(t) } else { None }) {
            push_word(&mut out.designators, d);
            continue;
        }
        if t.len() <= 3
            && t.bytes().all(|c| c.is_ascii_alphabetic())
            && let Some(next) = tokens.get(i).filter(|n| is_digits(n))
            && let Some(d) = designator(&format!("{t}-{next}"))
        {
            push_word(&mut out.designators, d);
            i = i.saturating_add(1);
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower == "caredp" || (lower.starts_with("dp") && is_digits(lower.get(2..).unwrap_or_default())) {
            package_next = true;
            continue;
        }
        if lower == "v" || lower == "v." {
            // `v_11.02`, `v_5_01`: the version follows, in one token or in several of digits
            let mut parts: Vec<&str> = Vec::new();
            while let Some(&n) = tokens.get(i) {
                if dotted(n) && parts.is_empty() {
                    parts.push(n);
                    i = i.saturating_add(1);
                    break;
                }
                if is_digits(n) && n.len() <= 3 {
                    parts.push(n);
                    i = i.saturating_add(1);
                } else {
                    break;
                }
            }
            push_word(&mut v_versions, parts.join("."));
            continue;
        }
        // a version after its prefix: `SW2.0537.1.7`, `MCUSW6.050308`, `sw-05.51`, `mcusw04.17`, `mcu0639`, `v7.02`
        let prefixed = ["mcusw", "sw-", "sw", "mcu", "v."]
            .iter()
            .find_map(|p| lower.strip_prefix(p).map(|rest| (*p, rest)))
            .filter(|(_, rest)| rest.as_bytes().first().is_some_and(u8::is_ascii_digit));
        if let Some((_, rest)) = prefixed {
            let mut version = rest.to_owned();
            // `MCUSW4_41_0`: the fields follow as tokens
            if is_digits(&version) && version.len() <= 2 {
                while let Some(n) = tokens.get(i).filter(|n| is_digits(n) && n.len() <= 3) {
                    version.push('.');
                    version.push_str(n);
                    i = i.saturating_add(1);
                }
            }
            if dotted(&version) || is_digits(&version) {
                push_word(&mut out.versions, version);
            }
            package_next = false;
            continue;
        }
        if let Some(rest) = lower.strip_prefix('v').filter(|r| dotted(r)) {
            push_word(&mut v_versions, rest.to_owned());
            continue;
        }
        if dotted(t) {
            if package_next && out.package_version.is_empty() {
                out.package_version = t.to_owned();
            } else {
                push_word(&mut out.versions, t.to_owned());
            }
            package_next = false;
            continue;
        }
        if model(t) {
            push_word(&mut out.models, t.to_ascii_lowercase());
            continue;
        }
        // what is left: a variant word, once the name has spelled its designator (`EMEA`, `Europe`, `EURO2`)
        let up = t.to_ascii_uppercase();
        if !out.designators.is_empty() && word(t) && !STOP.contains(&up.as_str()) {
            push_word(&mut out.groups, up);
        }
    }
    // a `v` version beside another version is the package's; alone, it is the software's
    if out.versions.is_empty() {
        out.versions = v_versions;
    } else if out.package_version.is_empty() {
        out.package_version = v_versions.into_iter().next().unwrap_or_default();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::of_name;

    #[test]
    fn care_and_data_package_names() {
        let n = of_name("RH-9940_EMEA_30.0.011_v7.02.exe");
        assert!(n.designators.is_empty(), "four digits are not a designator");
        let n = of_name("RH-940_EMEA_30.0.011_v7.02.exe");
        assert_eq!(
            (
                n.designators.as_slice(),
                n.versions.as_slice(),
                n.package_version.as_str(),
                n.groups.as_slice()
            ),
            (
                &["RH-940".to_owned()][..],
                &["30.0.011".to_owned()][..],
                "7.02",
                &["EMEA".to_owned()][..]
            )
        );
        let n = of_name("RH-940_dp_v2.0_SW2.0537.1.7_EURO.exe");
        assert_eq!(
            (n.versions.as_slice(), n.package_version.as_str(), n.groups.as_slice()),
            (&["2.0537.1.7".to_owned()][..], "2.0", &["EURO".to_owned()][..])
        );
        let n = of_name("RH-940_dp_v_11.02_MCUSW6.050308_EURO.exe");
        assert_eq!(
            (n.versions.as_slice(), n.package_version.as_str()),
            (&["6.050308".to_owned()][..], "11.02")
        );
        let n = of_name("rh940_CareDP_9.13_OperatorDP.exe");
        assert_eq!(
            (
                n.designators.as_slice(),
                n.versions.is_empty(),
                n.package_version.as_str(),
                n.groups.as_slice()
            ),
            (&["RH-940".to_owned()][..], true, "9.13", &["OPERATORDP".to_owned()][..])
        );
        let n = of_name("rh940_CareDP_15.30_06.94.exe");
        assert_eq!(
            (n.versions.as_slice(), n.package_version.as_str()),
            (&["06.94".to_owned()][..], "15.30")
        );
        let n = of_name("RH-940_DP20_1.00__sw-05.51.exe");
        assert_eq!(
            (n.versions.as_slice(), n.package_version.as_str(), n.groups.is_empty()),
            (&["05.51".to_owned()][..], "1.00", true)
        );
        let n = of_name("RH_940_EMEA_20.050_v05.00.exe");
        assert_eq!(
            (
                n.designators.as_slice(),
                n.versions.as_slice(),
                n.package_version.as_str()
            ),
            (&["RH-940".to_owned()][..], &["20.050".to_owned()][..], "05.00")
        );
        let n = of_name("rh-940_AMERICA_v_5_01_MCUSW4_41_0.exe");
        assert_eq!(
            (n.versions.as_slice(), n.package_version.as_str(), n.groups.as_slice()),
            (&["4.41.0".to_owned()][..], "5.01", &["AMERICA".to_owned()][..])
        );
        let n = of_name("RH-940_EURO2_042.007_v1.0 (2).exe");
        assert_eq!(
            (n.versions.as_slice(), n.groups.as_slice()),
            (&["042.007".to_owned()][..], &["EURO2".to_owned()][..])
        );
    }

    #[test]
    fn an_nfp_name_gives_its_model_and_software_id() {
        let n = of_name("24300332_XYZ_G101V0803_9970_03.NFP.exe");
        assert_eq!(n.models, ["9970"]);
        assert_eq!(n.nfp, Some(("G101V0803".to_owned(), "XYZ".to_owned())));
        let n = of_name("XYZ_HL190V0800_9965I_03_NFP.exe");
        assert_eq!(n.models, ["9965I"]);
        assert!(of_name("XYZ_no_software_id.NFP.exe").nfp.is_none());
    }

    #[test]
    fn older_names_give_a_designator_a_version_or_a_model() {
        let n = of_name("Nse-91_v5.04.exe");
        assert_eq!(
            (
                n.designators.as_slice(),
                n.versions.as_slice(),
                n.package_version.as_str()
            ),
            (&["NSE-91".to_owned()][..], &["5.04".to_owned()][..], ""),
            "a `v` version alone is the software's"
        );
        let n = of_name("nhm91_mcu0639.exe");
        assert_eq!(
            (n.designators.as_slice(), n.versions.as_slice()),
            (&["NHM-91".to_owned()][..], &["0639".to_owned()][..])
        );
        let n = of_name("9990_6.33.EXE");
        assert_eq!(
            (n.models.as_slice(), n.versions.as_slice()),
            (&["9990".to_owned()][..], &["6.33".to_owned()][..])
        );
        let n = of_name("XYZ-91_dp_v_2_0_MCUSW4_01.exe");
        assert_eq!(
            (
                n.designators.as_slice(),
                n.versions.as_slice(),
                n.package_version.as_str()
            ),
            (&["XYZ-91".to_owned()][..], &["4.01".to_owned()][..], "2.0"),
            "a first token of a designator's shape is one, whatever its prefix"
        );
        assert!(
            of_name("dp_XYZ-91_v1.0.exe").designators.is_empty(),
            "only the first token"
        );
        let n = of_name("nsm91_540-Dec31-143314.exe");
        assert_eq!(
            (n.designators.as_slice(), n.groups.is_empty()),
            (&["NSM-91".to_owned()][..], true)
        );
        assert_eq!(
            of_name("readme.txt"),
            crate::record::NameFacts {
                name: "readme.txt".to_owned(),
                ..Default::default()
            }
        );
    }
}
