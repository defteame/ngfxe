// SPDX-License-Identifier: MPL-2.0

//! When a product type was announced and released: `identity.announced` and `identity.released`, their summary
//! values, and the checks the schema cannot make.
//!
//! **A date is written as precisely as its source gives it**, in one of four forms, and its form is its precision: a
//! day (`2003-06-17`), a month (`2003-06`), a quarter (`2003-Q2`) or a year (`2003`). It stands for a span of days —
//! `2003-Q2` is 1 April to 30 June 2003 — and is compared as one: a release in `2003-Q1` is not before an
//! announcement of `2003-03-11`. Sorting by text would put `2003-Q3` after `2003-12`, so `index.yaml` also carries the
//! first day a value can mean ([`first_day`]).
//!
//! **A cell's first statement is the one the catalog publishes**, and the summary holds its value. A statement is
//! read on the web (`[W]`: its address and the day it was read in `source`), inherited (`[D]`: `source` is `the
//! catalog: <designator>`, the product type whose published value it takes — a variant with no date of its own), or
//! unknown (`[U]`: `value: null`, and a `note` that says where it was looked for).

use super::render::{Product, statements};
use super::yaml::Value;

/// The two cells, as `identity`'s keys and the summary's.
pub(crate) const CELLS: [&str; 2] = ["announced", "released"];
/// What an inherited date's `source` begins with; the designator follows.
pub(crate) const INHERITED: &str = "the catalog: ";
/// The opening of a release's note that allows a release wholly before the announcement (a phone sold in one market
/// before its announcement elsewhere), with the reason after it.
pub(crate) const BEFORE: &str = "before the announcement:";
/// The years a date of this catalog can fall in: the oldest product type is of the 1990s, the youngest of the 2010s.
const YEARS: std::ops::RangeInclusive<u32> = 1990..=2015;

/// A day as (year, month, day).
pub(crate) type Day = (u32, u32, u32);

/// The days of a month.
fn month_days(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => 29,
        _ => 28,
    }
}

/// A number of exactly `len` ASCII digits.
fn digits(s: &str, len: usize) -> Option<u32> {
    (s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// The first and the last day a date can mean; `None` when the text is none of the four forms, or names a month,
/// quarter or day that does not exist, or a year outside the catalog's.
pub(crate) fn span(text: &str) -> Option<(Day, Day)> {
    span_in(text, YEARS)
}

/// As [`span`], for a year in `years`: a web page's own date or the day it was read (`sources.web`).
pub(crate) fn span_in(text: &str, years: std::ops::RangeInclusive<u32>) -> Option<(Day, Day)> {
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4).filter(|y| years.contains(y))?;
    let span = match (parts.next(), parts.next()) {
        (None, _) => ((year, 1, 1), (year, 12, 31)),
        (Some(q), None) if q.len() == 2 && q.starts_with('Q') => {
            let q = digits(&q[1..], 1).filter(|q| (1..=4).contains(q))?;
            let last = q * 3;
            ((year, last - 2, 1), (year, last, month_days(year, last)))
        }
        (Some(m), None) => {
            let m = digits(m, 2).filter(|m| (1..=12).contains(m))?;
            ((year, m, 1), (year, m, month_days(year, m)))
        }
        (Some(m), Some(d)) => {
            let m = digits(m, 2).filter(|m| (1..=12).contains(m))?;
            let d = digits(d, 2).filter(|d| (1..=month_days(year, m)).contains(d))?;
            ((year, m, d), (year, m, d))
        }
    };
    parts.next().is_none().then_some(span)
}

/// The first day a date can mean, as `YYYY-MM-DD`: what sorts and compares as text.
pub(crate) fn first_day(text: &str) -> Option<String> {
    span(text).map(|((y, m, d), _)| format!("{y:04}-{m:02}-{d:02}"))
}

/// The value a cell publishes: its first statement's (`None` for an unknown or a missing cell).
pub(crate) fn published<'a>(p: &'a Product, key: &str) -> Option<&'a str> {
    let cell = p.facts.at(&["identity", key])?;
    statements(cell).first()?.get("value")?.as_str()
}

/// The designator an inherited first statement takes its value from.
pub(crate) fn inherited_from<'a>(p: &'a Product, key: &str) -> Option<&'a str> {
    let cell = p.facts.at(&["identity", key])?;
    let first = *statements(cell).first()?;
    if first.text("evidence") != "[D]" {
        return None;
    }
    first.text("source").strip_prefix(INHERITED)
}

/// Whether a statement of `identity.dates` speaks of the launch, which belongs in `announced` or `released`: the cell
/// keeps the documents' issue dates (a document's own statement, `[C:fw]`, may say that a manual's issue "is
/// announced").
fn launch_statement(st: &Value) -> bool {
    let evidence = st.text("evidence");
    if !(evidence == "[U]" || evidence.contains("[W]") || evidence.contains("[R]")) {
        return false;
    }
    let words = format!(
        "{} {}",
        st.get("value").and_then(Value::as_str).unwrap_or_default(),
        st.text("note")
    )
    .to_lowercase();
    [
        "announc",
        "release date",
        "released",
        "launch",
        "on sale",
        "sales start",
    ]
    .iter()
    .any(|w| words.contains(w))
}

/// The checks of one product's two cells: each statement's form and source, the summary against the cells, the
/// order of the two, and `identity.dates` without a launch statement. An inherited date's target is checked across
/// the products ([`check_inherited`]).
pub(crate) fn check(p: &Product) -> Vec<String> {
    let mut out = Vec::new();
    let summary = p.summary();
    for key in CELLS {
        let Some(cell) = p.facts.at(&["identity", key]) else {
            continue; // the schema refuses a missing cell
        };
        for (i, st) in statements(cell).iter().enumerate() {
            let at = format!("identity.{key}[{i}]");
            let evidence = st.text("evidence");
            let source = st.text("source");
            match st.get("value").and_then(Value::as_str) {
                None => {
                    if evidence != "[U]" || st.text("note").is_empty() {
                        out.push(format!(
                            "{at}: an unknown date is `null` with `[U]` and a note of where it was looked for"
                        ));
                    }
                }
                Some(v) => {
                    if span(v).is_none() {
                        out.push(format!(
                            "{at}: `{v}` is not a date of the four forms (`2003-06-17`, `2003-06`, `2003-Q2`, `2003`) \
                             in {}–{}",
                            YEARS.start(),
                            YEARS.end()
                        ));
                    }
                    match evidence {
                        "[D]" => {
                            if source.strip_prefix(INHERITED).is_none_or(str::is_empty) {
                                out.push(format!("{at}: an inherited date's source is `{INHERITED}<designator>`"));
                            } else if i > 0 {
                                out.push(format!("{at}: an inherited date is the cell's one statement"));
                            }
                        }
                        "[U]" => out.push(format!("{at}: `[U]` is for an unknown: its value is `null`")),
                        _ if source.is_empty() => out.push(format!("{at}: a date has its source")),
                        "[W]" if !(source.contains("http://") || source.contains("https://")) || !read_day(source) => {
                            out.push(format!(
                                "{at}: a date read on the web names its address and the day it was read \
                                 (`…, read YYYY-MM-DD`)"
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        let first = published(p, key);
        if summary.get(key).and_then(Value::as_str) != first {
            out.push(format!(
                "summary.{key} is {:?}; identity.{key}'s first statement says {first:?}",
                summary.get(key).and_then(Value::as_str)
            ));
        }
    }
    // the release is not wholly before the announcement, unless its note says why
    if let (Some(a), Some(r)) = (published(p, "announced"), published(p, "released"))
        && let (Some((a_first, _)), Some((_, r_last))) = (span(a), span(r))
        && r_last < a_first
    {
        let note = p
            .facts
            .at(&["identity", "released"])
            .and_then(|c| statements(c).first().map(|st| st.text("note")))
            .unwrap_or_default();
        if !note.starts_with(BEFORE) {
            out.push(format!(
                "identity.released `{r}` is before identity.announced `{a}`: a note beginning `{BEFORE}` says why, \
                 or one of them is wrong"
            ));
        }
    }
    if let Some(cell) = p.facts.at(&["identity", "dates"]) {
        for st in statements(cell) {
            if launch_statement(st) {
                out.push(
                    "identity.dates: the documents' issue dates only — the announcement and the release are \
                     identity.announced and identity.released"
                        .to_owned(),
                );
            }
        }
    }
    out
}

/// Whether a source names the day it was read: `read ` and a real day as `YYYY-MM-DD` (of any year: the day of the
/// reading, not of the phone).
fn read_day(source: &str) -> bool {
    source.match_indices("read ").any(|(i, w)| {
        let Some(day) = source.get(i + w.len()..i + w.len() + 10) else {
            return false;
        };
        let mut parts = day.split('-');
        match (
            parts.next().and_then(|y| digits(y, 4)),
            parts.next().and_then(|m| digits(m, 2)),
            parts.next(),
        ) {
            (Some(y), Some(m), Some(d)) => {
                (1..=12).contains(&m) && digits(d, 2).is_some_and(|d| (1..=month_days(y, m)).contains(&d))
            }
            _ => false,
        }
    })
}

/// The inherited dates across the products: the product type named exists, is another one, publishes the same value
/// in the same cell, and does not itself inherit it (no chains). `(the product's designator, finding)` pairs.
pub(crate) fn check_inherited(products: &[Product]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in products {
        for key in CELLS {
            let Some(from) = inherited_from(p, key) else { continue };
            let finding = match products.iter().find(|x| x.designator() == from) {
                None => format!("identity.{key}: inherited from `{from}`, which is no product type of the catalog"),
                Some(x) if x.designator() == p.designator() => format!("identity.{key}: inherited from itself"),
                Some(x) if inherited_from(x, key).is_some() => {
                    format!("identity.{key}: inherited from `{from}`, which inherits it in turn")
                }
                Some(x) if published(x, key) != published(p, key) => format!(
                    "identity.{key}: inherited from `{from}`, which publishes {:?}, not {:?}",
                    published(x, key),
                    published(p, key)
                ),
                Some(_) => continue,
            };
            out.push((p.designator().to_owned(), finding));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::render::Product;
    use super::super::yaml::parse;
    use super::{check, check_inherited, first_day, span};

    #[test]
    fn the_four_forms_and_their_spans() {
        assert_eq!(span("2003-06-17"), Some(((2003, 6, 17), (2003, 6, 17))));
        assert_eq!(span("2003-06"), Some(((2003, 6, 1), (2003, 6, 30))));
        assert_eq!(span("2003-Q2"), Some(((2003, 4, 1), (2003, 6, 30))));
        assert_eq!(span("2003-Q4"), Some(((2003, 10, 1), (2003, 12, 31))));
        assert_eq!(span("2003"), Some(((2003, 1, 1), (2003, 12, 31))));
        assert_eq!(span("2004-02"), Some(((2004, 2, 1), (2004, 2, 29))));
        assert_eq!(first_day("2004-Q3").as_deref(), Some("2004-07-01"));
        assert_eq!(first_day("1999").as_deref(), Some("1999-01-01"));
    }

    #[test]
    fn what_is_not_a_date_is_refused() {
        for bad in [
            "2003-13",
            "2003-00",
            "2003-02-29",
            "2003-06-31",
            "2003-Q5",
            "2003-Q0",
            "2003-q2",
            "03-06",
            "2003-6",
            "2003-06-1",
            "2003-06-17-1",
            "1975",
            "2030",
            "June 2003",
            "2003 ",
            "",
            "2003-Q2-01",
        ] {
            assert_eq!(span(bad), None, "{bad:?}");
        }
    }

    fn product(designator: &str, identity: &str, summary: &str) -> Product {
        let facts =
            format!("summary:\n  designator: \"{designator}\"\n  model: \"Abc 1\"\n{summary}identity:\n{identity}");
        Product {
            generation: "dct4".to_owned(),
            folder: format!("abc-1-{}", designator.to_lowercase().replace('-', "")),
            facts: parse(&facts).expect("facts"),
            builds: parse("builds: []\n").expect("builds"),
        }
    }

    const WEB_A: &str = "  announced:\n    value: \"2003-03-11\"\n    evidence: \"[W]\"\n    source: \
                         \"http://example.org/a, read 2026-10-10\"\n";
    const WEB_R: &str = "  released:\n    value: \"2003-Q3\"\n    evidence: \"[W]\"\n    source: \
                         \"https://example.org/r (http://web.archive.org/web/2003/x), read 2026-10-10\"\n";
    const SUMMARY: &str = "  announced: \"2003-03-11\"\n  released: \"2003-Q3\"\n";

    #[test]
    fn a_sourced_pair_in_order_passes() {
        assert_eq!(
            check(&product("ZZ-1", &format!("{WEB_A}{WEB_R}"), SUMMARY)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn each_broken_statement_is_named() {
        let cases = [
            // a value of no form
            (
                WEB_A.replace("2003-03-11", "March 2003"),
                "not a date of the four forms",
            ),
            // no source
            (
                "  announced:\n    value: \"2003-03-11\"\n    evidence: \"[W]\"\n".to_owned(),
                "a date has its source",
            ),
            // a web source without the day it was read
            (WEB_A.replace(", read 2026-10-10", ""), "the day it was read"),
            // a web source without an address
            (
                WEB_A.replace("http://example.org/a", "Nokia's release"),
                "names its address",
            ),
            // an unknown without its note
            (
                "  announced:\n    value: null\n    evidence: \"[U]\"\n".to_owned(),
                "a note of where it was looked for",
            ),
            // [U] beside a value
            (WEB_A.replace("[W]", "[U]"), "its value is `null`"),
            // an inherited date in another form
            (
                "  announced:\n    value: \"2003-03-11\"\n    evidence: \"[D]\"\n    source: \"RH-1\"\n".to_owned(),
                "the catalog: <designator>",
            ),
        ];
        for (announced, want) in cases {
            let summary = SUMMARY.replace(
                "\"2003-03-11\"",
                if announced.contains("null") {
                    "null"
                } else {
                    "\"2003-03-11\""
                },
            );
            let found = check(&product("ZZ-1", &format!("{announced}{WEB_R}"), &summary));
            assert!(found.iter().any(|f| f.contains(want)), "{want}: {found:?}");
        }
    }

    #[test]
    fn the_summary_holds_the_first_statements_value() {
        let found = check(&product(
            "ZZ-1",
            &format!("{WEB_A}{WEB_R}"),
            "  announced: \"2003-03\"\n  released: \"2003-Q3\"\n",
        ));
        assert!(found.iter().any(|f| f.starts_with("summary.announced")), "{found:?}");
    }

    #[test]
    fn a_release_before_the_announcement_needs_its_note() {
        let early = WEB_R.replace("2003-Q3", "2002");
        let summary = SUMMARY.replace("2003-Q3", "2002");
        let found = check(&product("ZZ-1", &format!("{WEB_A}{early}"), &summary));
        assert!(
            found.iter().any(|f| f.contains("is before identity.announced")),
            "{found:?}"
        );
        let explained = format!("{early}    note: \"before the announcement: sold in one market first\"\n");
        assert_eq!(
            check(&product("ZZ-1", &format!("{WEB_A}{explained}"), &summary)),
            Vec::<String>::new()
        );
        // a span that overlaps the announcement is not before it
        let overlap = WEB_R.replace("2003-Q3", "2003-Q1");
        let summary = SUMMARY.replace("2003-Q3", "2003-Q1");
        assert_eq!(
            check(&product("ZZ-1", &format!("{WEB_A}{overlap}"), &summary)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_documents_dates_hold_no_launch_statement() {
        let dates = "  dates:\n    - value: \"manual Issue 1 10/2003\"\n      evidence: \"[C:fw]\"\n    - value: null\n      \
                     evidence: \"[U]\"\n      note: \"announced/released\"\n";
        let found = check(&product("ZZ-1", &format!("{WEB_A}{WEB_R}{dates}"), SUMMARY));
        assert!(found.iter().any(|f| f.starts_with("identity.dates")), "{found:?}");
        let kept = "  dates:\n    value: \"manual Issue 1 10/2003\"\n    evidence: \"[C:fw]\"\n";
        assert_eq!(
            check(&product("ZZ-1", &format!("{WEB_A}{WEB_R}{kept}"), SUMMARY)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_inherited_date_names_a_product_that_publishes_it() {
        let inherit = |from: &str, value: &str| {
            format!(
                "  announced:\n    value: \"{value}\"\n    evidence: \"[D]\"\n    source: \"the catalog: {from}\"\n{WEB_R}"
            )
        };
        let parent = product("ZZ-1", &format!("{WEB_A}{WEB_R}"), SUMMARY);
        let good = product("ZZ-2", &inherit("ZZ-1", "2003-03-11"), SUMMARY);
        assert_eq!(check(&good), Vec::<String>::new());
        assert_eq!(check_inherited(&[parent, good]), Vec::new());
        let cases = [
            (inherit("ZZ-9", "2003-03-11"), "no product type"),
            (inherit("ZZ-1", "2003-03"), "which publishes"),
            (inherit("ZZ-2", "2003-03-11"), "from itself"),
        ];
        for (identity, want) in cases {
            let parent = product("ZZ-1", &format!("{WEB_A}{WEB_R}"), SUMMARY);
            let child = product("ZZ-2", &identity, SUMMARY);
            let found = check_inherited(&[parent, child]);
            assert!(found.iter().any(|(_, f)| f.contains(want)), "{want}: {found:?}");
        }
        // no chains: a product that inherits from one that inherits
        let parent = product("ZZ-1", &format!("{WEB_A}{WEB_R}"), SUMMARY);
        let middle = product("ZZ-2", &inherit("ZZ-1", "2003-03-11"), SUMMARY);
        let last = product("ZZ-3", &inherit("ZZ-2", "2003-03-11"), SUMMARY);
        let found = check_inherited(&[parent, middle, last]);
        assert!(
            found
                .iter()
                .any(|(d, f)| d == "ZZ-3" && f.contains("inherits it in turn")),
            "{found:?}"
        );
    }
}
