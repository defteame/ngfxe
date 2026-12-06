// SPDX-License-Identifier: MPL-2.0

//! The short identifiers an image spells: its hardware drivers, its OS tasks, its self-tests, its product strings.
//!
//! Nokia's cellular software names things in its own text, and those names are an inventory of what the build was
//! made to drive \[C:fw\]:
//!
//! | Identifier | Grammar | What it tells |
//! |---|---|---|
//! | a hardware driver's source name | `hw_` (either case), 1–40 letters, digits or `_`, then `.c` | which drivers the build links, and often the part: `hw_lcd_color_lds172.c`, `hw_lm4851.c`. Kept by builds with assertions; retail TIKU builds of 2004 on drop them |
//! | an OS task's name | capitals, digits and `_` from a capital, at least three, ending `_TASK` | which subsystems run: `CAMERA_TASK`, `USB_MGR_TASK`, `MADI_RCV_TASK` |
//! | a self-test's name | `ST_` not after a capital, digit or `_`, then capitals, digits and `_`, ending `_TEST` | the power-up self-test list: `ST_NAND_FLASH_ID_TEST` |
//! | a product string | `Nokia `, a model (four digits and at most one lower-case letter), then at once a type designator | the model names and designators one image serves: `Nokia 6230` + `RH-12`, `Nokia 6230` + `RH-28` |
//! | a maker's name | one of [`MAKERS`] as a whole NUL-ended string | the panel or part makers the build tells apart |
//! | a Java profile | `MIDP-d.d`, `CLDC-d.d` | the MIDP and CLDC levels |
//! | a platform token | `Series60/…`, `Series80/…`, `Series90/…`, `SymbianOS/…` and its version | the UI platform a Symbian build announces |
//!
//! Each is a name of a few characters, lower-cased where the image's case varies (driver names), sorted and listed
//! once. Nothing else of the image's text is read.

use std::collections::BTreeSet;

/// Makers a build names as whole strings (display and memory makers of the era).
pub const MAKERS: &[&str] = &[
    "CASIO", "EPSON", "HITACHI", "PHILIPS", "SAMSUNG", "SANYO", "SEIKO", "SHARP", "SONY", "TOSHIBA",
];

/// What a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Hardware driver source names, lower case.
    pub hw: Vec<String>,
    /// OS task names.
    pub tasks: Vec<String>,
    /// Self-test names.
    pub selftests: Vec<String>,
    /// Product strings: `(model name, designator)` as spelled (`("Nokia 6230", "RH-12")`).
    pub products: Vec<(String, String)>,
    /// Makers named.
    pub makers: Vec<String>,
    /// MIDP versions.
    pub midp: Vec<String>,
    /// CLDC versions.
    pub cldc: Vec<String>,
    /// Platform tokens.
    pub ua: Vec<String>,
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn upper_word(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'
}

fn text(b: &[u8]) -> String {
    b.iter().map(|c| char::from(*c)).collect()
}

/// The bytes from `at` that satisfy `f`, at most `max`.
fn run(b: &[u8], at: usize, max: usize, f: fn(u8) -> bool) -> usize {
    b.get(at..)
        .map_or(0, |r| r.iter().take(max).take_while(|c| f(**c)).count())
}

/// `d.d` at `at`.
fn version(b: &[u8], at: usize) -> Option<String> {
    match b.get(at..at.checked_add(3)?)? {
        [a, b'.', c] if a.is_ascii_digit() && c.is_ascii_digit() => {
            Some(format!("{}.{}", char::from(*a), char::from(*c)))
        }
        _ => None,
    }
}

/// A type designator at `at`: 2–4 capitals, `-`, 1–3 digits, up to three capitals; its length.
fn designator(b: &[u8], at: usize) -> Option<usize> {
    let letters = run(b, at, 5, |c| c.is_ascii_uppercase());
    if !(2..=4).contains(&letters) || b.get(at.checked_add(letters)?) != Some(&b'-') {
        return None;
    }
    let d0 = at.checked_add(letters)?.checked_add(1)?;
    let digits = run(b, d0, 4, |c| c.is_ascii_digit());
    if !(1..=3).contains(&digits) {
        return None;
    }
    let suffix = run(b, d0.checked_add(digits)?, 3, |c| c.is_ascii_uppercase());
    letters.checked_add(1)?.checked_add(digits)?.checked_add(suffix)
}

/// Scans `b` for every identifier of the module's table.
#[must_use]
pub fn scan(b: &[u8]) -> Found {
    let mut hw = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    let mut selftests = BTreeSet::new();
    let mut products = BTreeSet::new();
    let mut makers = BTreeSet::new();
    let mut midp = BTreeSet::new();
    let mut cldc = BTreeSet::new();
    let mut ua = BTreeSet::new();
    let before = |i: usize| i.checked_sub(1).and_then(|p| b.get(p)).copied();
    let mut i = 0usize;
    while i < b.len() {
        let Some(&c) = b.get(i) else { break };
        match c {
            b'h' | b'H' => {
                // hw_<name>.c
                if matches!(b.get(i.saturating_add(1)), Some(b'w' | b'W')) && b.get(i.saturating_add(2)) == Some(&b'_')
                {
                    let n0 = i.saturating_add(3);
                    let n = run(b, n0, 41, word);
                    let end = n0.saturating_add(n);
                    if (1..=40).contains(&n)
                        && b.get(end..end.saturating_add(2)) == Some(&b".c"[..])
                        && !b.get(end.saturating_add(2)).is_some_and(|x| word(*x) || *x == b'.')
                    {
                        let name = b.get(i..end.saturating_add(2)).unwrap_or_default();
                        hw.insert(text(name).to_ascii_lowercase());
                        i = end.saturating_add(2);
                        continue;
                    }
                }
            }
            b'_' => {
                // <NAME>_TASK, found at its last underscore
                if b.get(i..i.saturating_add(5)) == Some(&b"_TASK"[..])
                    && !b.get(i.saturating_add(5)).is_some_and(|x| word(*x))
                {
                    let mut s = i;
                    while s > 0 && i.saturating_sub(s) < 30 && before(s).is_some_and(upper_word) {
                        s = s.saturating_sub(1);
                    }
                    // a name starts at a capital: digits or underscores before it are another string's end
                    while s < i && !b.get(s).is_some_and(u8::is_ascii_uppercase) {
                        s = s.saturating_add(1);
                    }
                    if i.saturating_sub(s) >= 3 {
                        tasks.insert(text(b.get(s..i.saturating_add(5)).unwrap_or_default()));
                    }
                }
            }
            b'S' => {
                if b.get(i..i.saturating_add(3)) == Some(&b"ST_"[..]) && !before(i).is_some_and(upper_word) {
                    let n = run(b, i, 48, upper_word);
                    let name = b.get(i..i.saturating_add(n)).unwrap_or_default();
                    if (9..48).contains(&n)
                        && name.ends_with(b"_TEST")
                        && !b.get(i.saturating_add(n)).is_some_and(|x| word(*x))
                    {
                        selftests.insert(text(name));
                        i = i.saturating_add(n);
                        continue;
                    }
                }
                for head in [&b"Series60/"[..], b"Series80/", b"Series90/", b"SymbianOS/"] {
                    if b.get(i..i.saturating_add(head.len())) == Some(head) {
                        let v0 = i.saturating_add(head.len());
                        let n = run(b, v0, 8, |x| x.is_ascii_digit() || x == b'.');
                        let n = n.saturating_add(run(b, v0.saturating_add(n), 1, |x| x.is_ascii_lowercase()));
                        let token = b.get(i..v0.saturating_add(n)).unwrap_or_default();
                        if n >= 1 && b.get(v0).is_some_and(u8::is_ascii_digit) {
                            ua.insert(text(token).trim_end_matches('.').to_owned());
                        }
                    }
                }
            }
            b'N' => {
                // Nokia <model><designator>
                if b.get(i..i.saturating_add(6)) == Some(&b"Nokia "[..]) {
                    let m0 = i.saturating_add(6);
                    let digits = run(b, m0, 5, |x| x.is_ascii_digit());
                    let letter = run(b, m0.saturating_add(digits), 1, |x| x.is_ascii_lowercase());
                    let d0 = m0.saturating_add(digits).saturating_add(letter);
                    if digits == 4
                        && let Some(dl) = designator(b, d0)
                        && !b.get(d0.saturating_add(dl)).is_some_and(|x| word(*x))
                    {
                        products.insert((
                            text(b.get(i..d0).unwrap_or_default()),
                            text(b.get(d0..d0.saturating_add(dl)).unwrap_or_default()),
                        ));
                    }
                }
            }
            b'M' | b'C' => {
                for (head, set) in [(&b"MIDP-"[..], &mut midp), (&b"CLDC-"[..], &mut cldc)] {
                    if b.get(i..i.saturating_add(5)) == Some(head)
                        && let Some(v) = version(b, i.saturating_add(5))
                    {
                        set.insert(v);
                    }
                }
            }
            _ => {}
        }
        // a maker: a whole string between two bytes that are not text (a NUL ends a C string)
        if c.is_ascii_uppercase() && !before(i).is_some_and(|x| x.is_ascii_graphic() || x == b' ') {
            for m in MAKERS {
                let end = i.saturating_add(m.len());
                if b.get(i..end) == Some(m.as_bytes()) && b.get(end) == Some(&0) {
                    makers.insert((*m).to_owned());
                }
            }
        }
        i = i.saturating_add(1);
    }
    Found {
        hw: hw.into_iter().collect(),
        tasks: tasks.into_iter().collect(),
        selftests: selftests.into_iter().collect(),
        products: products.into_iter().collect(),
        makers: makers.into_iter().collect(),
        midp: midp.into_iter().collect(),
        cldc: cldc.into_iter().collect(),
        ua: ua.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn every_identifier_of_the_table_is_found_once_as_a_whole_word() {
        let text: &[u8] = b"\x001hw_lcd_color_sed15g10ITO.c\0Hw_Mbus.c\0hw_.c\0hw_x.cpp\0\
            MDI_RCV_TASK\0xMADI_SEND_TASK \0AB_TASK\0CAMERA_TASK\0CAMERA_TASK\0a_TASK\0USB_TASKS\0\
            ST_NAND_FLASH_ID_TEST\0ST_TEST\0XST_RADIO_TEST\0ST_UEM_CBUS_IF_TEST!ST_lower_TEST\0\
            Nokia 9990RH-900\0Nokia 9990RH-901\0Nokia 9991cRM-901\0Nokia 9990 RH-900\0Nokia 62RH-1\0\
            \0SHARP\0 SEIKO\0\0SEIKO\0SHARPER\0\
            Profile/MIDP-2.0 Configuration/CLDC-1.1 MIDP-1.0 MIDP-x.y\0\
            Mozilla/4.0 SymbianOS/7.0s Series60/2.1 Series60/ Series80/2.0.\0";
        let f = scan(text);
        assert_eq!(f.hw, ["hw_lcd_color_sed15g10ito.c", "hw_mbus.c"]);
        assert_eq!(f.tasks, ["CAMERA_TASK", "MADI_SEND_TASK", "MDI_RCV_TASK"]);
        assert_eq!(f.selftests, ["ST_NAND_FLASH_ID_TEST", "ST_UEM_CBUS_IF_TEST"]);
        assert_eq!(
            f.products,
            [
                ("Nokia 9990".to_owned(), "RH-900".to_owned()),
                ("Nokia 9990".to_owned(), "RH-901".to_owned()),
                ("Nokia 9991c".to_owned(), "RM-901".to_owned())
            ]
        );
        assert_eq!(f.makers, ["SEIKO", "SHARP"]);
        assert_eq!(
            (f.midp, f.cldc),
            (vec!["1.0".to_owned(), "2.0".to_owned()], vec!["1.1".to_owned()])
        );
        assert_eq!(f.ua, ["Series60/2.1", "Series80/2.0", "SymbianOS/7.0s"]);
    }

    #[test]
    fn an_image_without_text_gives_nothing() {
        let b: Vec<u8> = (0..4096u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let f = scan(&b);
        assert!(f.hw.is_empty() && f.tasks.is_empty() && f.selftests.is_empty() && f.products.is_empty());
        assert_eq!(scan(&[]), super::Found::default());
    }
}
