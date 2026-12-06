// SPDX-License-Identifier: MPL-2.0

//! A product type's account (`about`), specification (`spec`) and web sources: the checks the schema cannot make,
//! and the summary's keys written from the cells.
//!
//! - **Forms**: `spec.form_factor` from its set; `spec.dimensions` `107 x 45 x 19 mm`, its volume after it where a
//!   source gives one (`; 76 cc`); `spec.weight` `92 g`; `spec.price` a currency's code, an amount and the kind of
//!   price; `spec.side_keys` `power top; volume left`; `identity.category` `car-phone` or `terminal`.
//! - **Web sources**: each entry once, by a key of lower-case letters, digits and `-`; its address `http(s)`; its date
//!   and the day it was read real days. A statement cites them by key in its `source`; a `[W]` statement names a key or
//!   an address; every key it names is an entry of the folder's list or, under `same_as`, of that product type's; an
//!   entry nothing cites is stale.
//! - **A section's `same_as`**: another product type that shares the model or is named in `identity.relations`, and
//!   whose own section names none (no chains); `about.variant` is written exactly where `about.same_as` is.
//! - **The summary's keys** ([`SUMMARY_KEYS`]) come from the cells, through `same_as`.

use super::dates;
use super::photos;
use super::render::{Product, statements};
use super::schema::{CATEGORIES, FORM_FACTORS, SIDE_KEYS, SIDES, cells};
use super::yaml::Value;

/// The summary's keys the generator writes from the cells, in the schema's order.
pub(crate) const SUMMARY_KEYS: [&str; 9] = [
    "category",
    "form_factor",
    "line",
    "weight_g",
    "size_mm",
    "volume_cc",
    "display_in",
    "battery_mah",
    "photos",
];
/// The sections a `same_as` may name another product type's of.
const INHERITING: [&str; 2] = ["about", "spec"];
/// What a source's part that names one of the catalog's own cells begins with.
const CATALOG_CELLS: &str = "the catalog: ";

/// A number as a specification writes it: digits, and a decimal part after a `.`.
fn number(s: &str) -> bool {
    let (whole, part) = s.split_once('.').unwrap_or((s, "0"));
    !whole.is_empty()
        && !part.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && part.bytes().all(|b| b.is_ascii_digit())
}

/// `107 x 45 x 19 mm` and, after `; `, a whole number of `cc`: the three sides as written and the volume.
pub(crate) fn dimensions(v: &str) -> Option<(String, Option<i64>)> {
    let (sides, volume) = match v.split_once("; ") {
        Some((a, b)) => (a, Some(b)),
        None => (v, None),
    };
    let sides = sides.strip_suffix(" mm")?;
    let parts: Vec<&str> = sides.split(" x ").collect();
    if parts.len() != 3 || !parts.iter().all(|p| number(p)) {
        return None;
    }
    let volume = match volume {
        None => None,
        Some(cc) => {
            let n = cc.strip_suffix(" cc")?;
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(n.parse().ok()?)
        }
    };
    Some((sides.to_owned(), volume))
}

/// `92 g`: the whole grams.
pub(crate) fn weight(v: &str) -> Option<i64> {
    let n = v.strip_suffix(" g")?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// `EUR 220, expected, before taxes and subsidies`: a currency's code (three capitals), an amount, and words after
/// it that say what kind of price it is.
pub(crate) fn price(v: &str) -> bool {
    let Some((code, rest)) = v.split_once(' ') else {
        return false;
    };
    let amount_end = rest.find([',', ' ']).unwrap_or(rest.len());
    let (amount, kind) = rest.split_at(amount_end);
    code.len() == 3
        && code.bytes().all(|b| b.is_ascii_uppercase())
        && number(amount)
        && kind.trim_start_matches([',', ' ']).chars().any(char::is_alphabetic)
}

/// The inches a display's statement begins with (`2.0 in, 240 x 320 pixels` → `2.0`).
pub(crate) fn display_inches(v: &str) -> Option<String> {
    let (n, rest) = v.split_once(" in")?;
    (number(n) && (rest.is_empty() || rest.starts_with([',', ';', ' ']))).then(|| n.to_owned())
}

/// The first capacity in mAh a battery's statement names (`BL-5B, Li-Ion, 890 mAh` → 890).
pub(crate) fn battery_mah(v: &str) -> Option<i64> {
    let (before, _) = v.split_once(" mAh")?;
    let digits: String = before
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// Whether `s` is a web source's key: lower-case letters and digits in words joined by `-`, two words at least.
pub(crate) fn is_key(s: &str) -> bool {
    let words: Vec<&str> = s.split('-').collect();
    words.len() >= 2
        && words
            .iter()
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// The keys a statement's `source` cites: its parts (`;` between them), each without its `(…)` remark, that are keys
/// in form; the catalog's own cells (`the catalog: …`) and every other source are not.
pub(crate) fn cited_keys(source: &str) -> Vec<&str> {
    source
        .split(';')
        .map(str::trim)
        .filter(|part| !part.starts_with(CATALOG_CELLS))
        .map(|part| part.split_once(" (").map_or(part, |(head, _)| head).trim())
        .filter(|part| is_key(part))
        .collect()
}

/// The statements of a section, cell by cell: `(section.key, statement)`.
fn section_statements<'a>(p: &'a Product, section: &'static str) -> Vec<(String, &'a Value)> {
    let mut out = Vec::new();
    for field in cells(section) {
        if let Some(cell) = p.facts.at(&[section, field.key]) {
            for st in statements(cell) {
                out.push((format!("{section}.{}", field.key), st));
            }
        }
    }
    out
}

/// The keys of the folder's `sources.web`.
fn web_keys(p: &Product) -> Vec<&str> {
    p.facts
        .at(&["sources", "web"])
        .map(Value::items)
        .unwrap_or_default()
        .iter()
        .map(|e| e.text("key"))
        .collect()
}

/// Whether `s` is a real day written `YYYY-MM-DD`.
fn day(s: &str) -> bool {
    s.len() == 10 && dates::span_in(s, 1990..=2100).is_some_and(|(a, b)| a == b)
}

/// The checks of one product's account, specification and web sources that need no other product.
pub(crate) fn check(p: &Product) -> Vec<String> {
    let mut out = Vec::new();
    // the variant's paragraph, exactly where a same_as is
    let about = p.facts.get("about");
    match (
        about.and_then(|a| a.get("same_as")).is_some(),
        about.and_then(|a| a.get("variant")).is_some(),
    ) {
        (true, false) => out.push(
            "about.variant: missing (a section that names a `same_as` says what makes this product type its own)"
                .to_owned(),
        ),
        (false, true) => out.push("about.variant: with `about.same_as` only (a variant's own paragraph)".to_owned()),
        _ => {}
    }
    // the forms of the specification
    for (cell, st) in section_statements(p, "spec") {
        let Some(v) = st.get("value").and_then(Value::as_str) else {
            continue;
        };
        let bad = match cell.as_str() {
            "spec.form_factor" if !FORM_FACTORS.contains(&v) => Some(format!("one of {}", FORM_FACTORS.join(", "))),
            "spec.dimensions" if dimensions(v).is_none() => {
                Some("`107 x 45 x 19 mm`, its volume after it where a source gives one (`; 76 cc`)".to_owned())
            }
            "spec.weight" if weight(v).is_none() => Some("`92 g`: whole grams".to_owned()),
            "spec.side_keys" if !side_keys(v) => Some(format!(
                "`<key> <side>` joined by `; ` (keys {}; sides {})",
                SIDE_KEYS.join(", "),
                SIDES.join(", ")
            )),
            "spec.price" if !price(v) => Some(
                "a currency's code, an amount and what kind of price (`EUR 220, expected, before taxes and subsidies`)"
                    .to_owned(),
            ),
            _ => None,
        };
        if let Some(form) = bad {
            out.push(format!("{cell}: `{v}` is not {form}"));
        }
    }
    // the category: a phone's is left out
    let category = p
        .facts
        .at(&["identity", "category"])
        .map(statements)
        .unwrap_or_default();
    for st in category {
        let v = st.get("value").and_then(Value::as_str);
        if !v.is_some_and(|v| v != "phone" && CATEGORIES.contains(&v)) {
            out.push(format!(
                "identity.category: `{}` is not one of {} (a phone leaves the cell out)",
                v.unwrap_or("null"),
                CATEGORIES[1..].join(", ")
            ));
        }
    }
    // a statement read on the web names where
    for section in INHERITING {
        for (cell, st) in section_statements(p, section) {
            let source = st.text("source");
            let web = st.text("evidence").split(' ').any(|t| t == "[W]");
            if web && cited_keys(source).is_empty() && !(source.contains("http://") || source.contains("https://")) {
                out.push(format!(
                    "{cell}: a statement read on the web (`[W]`) cites a key of `sources.web` or an address"
                ));
            }
        }
    }
    // the web sources' entries
    let entries = p.facts.at(&["sources", "web"]).map(Value::items).unwrap_or_default();
    let mut seen: Vec<&str> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let at = format!("sources.web[{i}]");
        let key = e.text("key");
        if !is_key(key) {
            out.push(format!(
                "{at}.key: `{key}` is not a key (lower-case letters and digits, words joined by `-`: \
                 `nokia-2003-03-11`)"
            ));
        }
        if seen.contains(&key) {
            out.push(format!("{at}.key: `{key}` twice"));
        }
        seen.push(key);
        for field in ["url", "archived"] {
            if let Some(u) = e.get(field).and_then(Value::as_str)
                && (!(u.starts_with("http://") || u.starts_with("https://")) || u.contains(char::is_whitespace))
            {
                out.push(format!(
                    "{at}.{field}: an address, `http(s)://` and no space (found `{u}`)"
                ));
            }
        }
        if let Some(d) = e.get("date").and_then(Value::as_str)
            && dates::span_in(d, 1980..=2100).is_none()
        {
            out.push(format!(
                "{at}.date: `{d}` is not a date of the four forms (`2003-03-11`, `2003-03`, `2003-Q1`, `2003`)"
            ));
        }
        if !day(e.text("read")) {
            out.push(format!("{at}.read: `{}` is not a day (`YYYY-MM-DD`)", e.text("read")));
        }
    }
    out
}

/// Whether `v` is the side keys' grammar: `<key> <side>` joined by `; ` (`power top; volume left`), each key once.
pub(crate) fn side_keys(v: &str) -> bool {
    let mut seen = Vec::new();
    v.split("; ").all(|part| {
        let ok = part
            .rsplit_once(' ')
            .is_some_and(|(key, side)| SIDE_KEYS.contains(&key) && SIDES.contains(&side) && !seen.contains(&key));
        if let Some((key, _)) = part.rsplit_once(' ') {
            seen.push(key);
        }
        ok
    })
}

/// The product type a section of `p` names by `same_as`, and the designator it names.
fn target<'a>(p: &Product, section: &str, all: &'a [Product]) -> Option<(&'a Product, String)> {
    let d = p.facts.at(&[section, "same_as"]).and_then(Value::as_str)?;
    all.iter().find(|x| x.designator() == d).map(|x| (x, d.to_owned()))
}

/// The checks across products: a section's `same_as`, and the keys the statements cite against the web sources (the
/// folder's, or under a `same_as` the product type's it names): `(the product's designator, finding)` pairs.
pub(crate) fn check_across(products: &[Product]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in products {
        let mut say = |finding: String| out.push((p.designator().to_owned(), finding));
        for section in INHERITING {
            let Some(d) = p.facts.at(&[section, "same_as"]).and_then(Value::as_str) else {
                continue;
            };
            match products.iter().find(|x| x.designator() == d) {
                None => say(format!("{section}.same_as: `{d}` is no product type of the catalog")),
                Some(x) if x.designator() == p.designator() => say(format!("{section}.same_as: another product type")),
                Some(x) if x.facts.at(&[section, "same_as"]).is_some() => {
                    say(format!(
                        "{section}.same_as: `{d}`, which shows another's in turn (no chains)"
                    ));
                }
                Some(x) => {
                    let related = x.model() == p.model()
                        || p.facts
                            .at(&["identity", "relations"])
                            .map(statements)
                            .unwrap_or_default()
                            .iter()
                            .any(|st| st.text("value").contains(d));
                    if !related {
                        say(format!(
                            "{section}.same_as: `{d}` shares neither the model nor a mention in identity.relations"
                        ));
                    }
                }
            }
        }
        // the keys cited, and the entries no statement cites
        let own = web_keys(p);
        let mut cited: Vec<&str> = Vec::new();
        for section in INHERITING {
            let theirs = target(p, section, products)
                .map(|(x, _)| web_keys(x))
                .unwrap_or_default();
            for (cell, st) in section_statements(p, section) {
                for key in cited_keys(st.text("source")) {
                    cited.push(key);
                    if !own.contains(&key) && !theirs.contains(&key) {
                        say(format!("{cell}: cites `{key}`, which is no key of sources.web"));
                    }
                }
            }
        }
        for key in own {
            if !cited.contains(&key) {
                say(format!(
                    "sources.web: `{key}` is cited by no statement of the folder (a stale entry)"
                ));
            }
        }
    }
    out
}

/// The first statement's value of a cell of `spec`, the product's own or, under `spec.same_as`, the one it names.
fn spec_value<'a>(p: &'a Product, key: &str, all: &'a [Product]) -> Option<&'a str> {
    let first = |x: &'a Product| {
        x.facts
            .at(&["spec", key])
            .and_then(|c| statements(c).first().copied())
            .and_then(|st| st.get("value"))
            .and_then(Value::as_str)
    };
    if p.facts.at(&["spec", key]).is_some() {
        return first(p);
    }
    target(p, "spec", all).and_then(|(x, _)| first(x))
}

fn int(n: Option<i64>) -> Value {
    n.map_or(Value::Null, Value::Int)
}

fn text(s: Option<String>) -> Value {
    s.map_or(Value::Null, Value::Str)
}

/// The summary's keys as the cells give them ([`SUMMARY_KEYS`], in order).
pub(crate) fn summary(p: &Product, all: &[Product]) -> Vec<(&'static str, Value)> {
    let value = |key: &str| spec_value(p, key, all);
    let dims = value("dimensions").and_then(dimensions);
    let photos = i64::try_from(photos::count(p, all)).unwrap_or(i64::MAX);
    let category = p
        .facts
        .at(&["identity", "category"])
        .and_then(|c| statements(c).first().copied())
        .and_then(|st| st.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("phone");
    let values = [
        Value::Str(category.to_owned()),
        text(
            value("form_factor")
                .filter(|v| FORM_FACTORS.contains(v))
                .map(str::to_owned),
        ),
        text(value("line").map(str::to_owned)),
        int(value("weight").and_then(weight)),
        text(dims.as_ref().map(|(s, _)| s.clone())),
        int(dims.and_then(|(_, v)| v)),
        text(value("display").and_then(display_inches)),
        int(value("battery").and_then(battery_mah)),
        Value::Int(photos),
    ];
    SUMMARY_KEYS.into_iter().zip(values).collect()
}

/// The facts with the summary's keys set to `keys` (each where the summary has it, or after the summary's last key).
pub(crate) fn with_summary(facts: &Value, keys: &[(&'static str, Value)]) -> Value {
    let Value::Map(top) = facts else {
        return facts.clone();
    };
    Value::Map(
        top.iter()
            .map(|(k, v)| {
                if k != "summary" {
                    return (k.clone(), v.clone());
                }
                let mut entries: Vec<(String, Value)> = v.entries().to_vec();
                for (key, value) in keys {
                    match entries.iter_mut().find(|(k, _)| k == key) {
                        Some(slot) => slot.1 = value.clone(),
                        None => entries.push(((*key).to_owned(), value.clone())),
                    }
                }
                (k.clone(), Value::Map(entries))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::super::render::Product;
    use super::super::yaml::{Value, parse};
    use super::{
        battery_mah, check, check_across, cited_keys, dimensions, display_inches, is_key, price, side_keys, summary,
        weight, with_summary,
    };

    #[test]
    fn the_side_keys_have_their_grammar() {
        for ok in [
            "power top",
            "power top; volume left",
            "volume right; push-to-talk right; power top",
        ] {
            assert!(side_keys(ok), "{ok}");
        }
        for bad in [
            "",
            "power",
            "power bottom",
            "power top;volume left",
            "volume left; volume right",
            "menu top",
        ] {
            assert!(!side_keys(bad), "{bad}");
        }
    }

    fn product(designator: &str, model: &str, body: &str) -> Product {
        let facts = format!("summary:\n  designator: \"{designator}\"\n  model: \"{model}\"\n{body}");
        Product {
            generation: "bb5".to_owned(),
            folder: format!("x-{}", designator.to_lowercase().replace('-', "")),
            facts: parse(&facts).expect("facts"),
            builds: parse("builds: []\n").expect("builds"),
        }
    }

    #[test]
    fn the_forms_of_the_specification() {
        assert_eq!(dimensions("107 x 45 x 19 mm"), Some(("107 x 45 x 19".to_owned(), None)));
        assert_eq!(
            dimensions("108 x 46 x 15.5 mm; 67 cc"),
            Some(("108 x 46 x 15.5".to_owned(), Some(67)))
        );
        for bad in [
            "107x45x19 mm",
            "107 x 45 mm",
            "107 x 45 x 19",
            "107 x 45 x 19 mm; 76",
            "a x 45 x 19 mm",
            "1. x 2 x 3 mm",
        ] {
            assert_eq!(dimensions(bad), None, "{bad}");
        }
        assert_eq!(weight("92 g"), Some(92));
        for bad in ["92g", "92.5 g", "92 grams", " g"] {
            assert_eq!(weight(bad), None, "{bad}");
        }
        assert!(price("EUR 220, expected, before taxes and subsidies"));
        assert!(price("USD 220 at its release"));
        for bad in [
            "EUR 220",
            "220 EUR",
            "eur 220, expected",
            "EURO 220, expected",
            "EUR, expected",
        ] {
            assert!(!price(bad), "{bad}");
        }
        assert_eq!(display_inches("2.0 in, 240 x 320 pixels").as_deref(), Some("2.0"));
        assert_eq!(display_inches("2 in"), Some("2".to_owned()));
        assert_eq!(display_inches("128 x 128 pixels, 4,096 colours"), None);
        assert_eq!(display_inches("128 x 128 pixels in a 1.5 in screen"), None);
        assert_eq!(battery_mah("BLD-3, Li-Ion, 720 mAh"), Some(720));
        assert_eq!(battery_mah("Li-Ion, 850 mAh, later 900 mAh"), Some(850));
        assert_eq!(battery_mah("Li-Ion"), None);
    }

    #[test]
    fn keys_and_what_cites_them() {
        for ok in ["nokia-2003-03-11", "gsmarena-2004", "mobile-review-2003-05-26", "a-1"] {
            assert!(is_key(ok), "{ok}");
        }
        for bad in ["nokia", "Nokia-2003", "nokia--1", "-a", "a-", "a b-c", "doc:n0165"] {
            assert!(!is_key(bad), "{bad}");
        }
        assert_eq!(
            cited_keys("nokia-2003-03-11; gsmarena-2004 (the size); the catalog: parts.keypad"),
            ["nokia-2003-03-11", "gsmarena-2004"]
        );
        assert_eq!(
            cited_keys("the Abc 1's user guide by doc:n0165 section 2.6 (the name); the catalog: ZZ-37 parts.battery"),
            Vec::<&str>::new()
        );
    }

    const WEB: &str = "sources:\n  web:\n    - key: \"nokia-2003-03-11\"\n      kind: \"nokia\"\n      publisher: \"Nokia\"\n      \
                       title: \"t\"\n      date: \"2003-03-11\"\n      url: \"http://press.nokia.com/PR/a.html\"\n      archived: \
                       null\n      read: \"2026-10-11\"\n";

    fn spec(cells: &str) -> String {
        format!("spec:\n{cells}")
    }

    /// Each rule of a product's own checks fails its negative control.
    #[test]
    fn each_rule_of_the_account_and_the_specification() {
        let weight = "  weight:\n    value: \"92 g\"\n    evidence: \"[W]\"\n    source: \"nokia-2003-03-11\"\n";
        let good = product("ZZ-1", "Abc 1", &format!("{}{WEB}", spec(weight)));
        assert_eq!(check(&good), Vec::<String>::new());
        assert_eq!(check_across(std::slice::from_ref(&good)), Vec::new());
        for (from, to, want) in [
            ("\"92 g\"", "\"92 grams\"", "spec.weight: `92 grams` is not"),
            (
                "source: \"nokia-2003-03-11\"",
                "source: \"Nokia's release\"",
                "cites a key of `sources.web` or an address",
            ),
            ("key: \"nokia-2003-03-11\"", "key: \"Nokia 2003\"", "is not a key"),
            ("url: \"http://press", "url: \"press", "an address"),
            ("date: \"2003-03-11\"", "date: \"March 2003\"", "four forms"),
            ("read: \"2026-10-11\"", "read: \"2026-10\"", "not a day"),
        ] {
            let text = format!("{}{WEB}", spec(weight)).replacen(from, to, 1);
            let p = product("ZZ-1", "Abc 1", &text);
            let got = check(&p);
            assert!(got.iter().any(|f| f.contains(want)), "{want}: {got:?}");
        }
        for (cell, value, want) in [
            ("form_factor", "brick", "is not one of bar"),
            ("dimensions", "107 x 45 mm", "is not `107 x 45 x 19 mm`"),
            ("price", "EUR 220", "is not a currency's code"),
        ] {
            let text = spec(&format!(
                "  {cell}:\n    value: \"{value}\"\n    evidence: \"[C:fw]\"\n    source: \"s\"\n"
            ));
            let got = check(&product("ZZ-1", "Abc 1", &text));
            assert!(got.iter().any(|f| f.contains(want)), "{cell}: {got:?}");
        }
        // a key listed twice
        let entry = WEB.trim_start_matches("sources:\n  web:\n");
        let twice = product("ZZ-1", "Abc 1", &format!("{}{WEB}{entry}", spec(weight)));
        assert!(
            check(&twice).iter().any(|f| f.contains("`nokia-2003-03-11` twice")),
            "{:?}",
            check(&twice)
        );
        // a key cited and not listed; an entry no statement cites
        let p = product(
            "ZZ-1",
            "Abc 1",
            &format!(
                "{}{WEB}",
                spec(&weight.replace("source: \"nokia-2003-03-11\"", "source: \"gsmarena-2004\""))
            ),
        );
        let got = check_across(std::slice::from_ref(&p));
        assert!(got.iter().any(|(_, f)| f.contains("cites `gsmarena-2004`")), "{got:?}");
        assert!(got.iter().any(|(_, f)| f.contains("a stale entry")), "{got:?}");
    }

    /// A section's `same_as` names a related product type that names none in turn; a variant cites its model's
    /// sources; `about.variant` is there exactly with `about.same_as`.
    #[test]
    fn a_variant_inherits_a_section() {
        let weight = "  weight:\n    value: \"90 g\"\n    evidence: \"[W]\"\n    source: \"nokia-2003-03-11\"\n";
        let model = || product("ZZ-409", "Abc 5", &format!("{}{WEB}", spec(weight)));
        let variant = |same_as: &str, relations: &str| {
            product(
                "ZZ-417",
                if relations.is_empty() { "Abc 5" } else { "Other" },
                &format!(
                    "about:\n  same_as: \"{same_as}\"\n  variant:\n    value: \"v\"\n    evidence: \"[W]\"\n    source: \
                     \"nokia-2003-03-11\"\nspec:\n  same_as: \"{same_as}\"\n  market:\n    value: \"Latin America\"\n    \
                     evidence: \"[W]\"\n    source: \"nokia-2003-03-11\"\nidentity:\n  relations:\n    value: \"{relations}\"\n    \
                     evidence: \"[C:fw]\"\nsources:\n  web: []\n"
                ),
            )
        };
        let set = [model(), variant("ZZ-409", "")];
        assert_eq!(check(&set[1]), Vec::<String>::new());
        assert_eq!(check_across(&set), Vec::new());
        // the summary takes the model's weight through same_as
        let keys = summary(&set[1], &set);
        assert!(keys.contains(&("weight_g", Value::Int(90))), "{keys:?}");
        // named in identity.relations instead of sharing the model
        let set = [model(), variant("ZZ-409", "the Latin American type of ZZ-409")];
        assert_eq!(check_across(&set), Vec::new());
        for (set, want) in [
            ([model(), variant("ZZ-999", "")], "no product type"),
            ([model(), variant("ZZ-417", "")], "another product type"),
            ([model(), variant("ZZ-409", "nothing of it")], "shares neither"),
        ] {
            let got = check_across(&set);
            assert!(
                got.iter().any(|(d, f)| d == "ZZ-417" && f.contains(want)),
                "{want}: {got:?}"
            );
        }
        // no chains
        let chain = [model(), variant("ZZ-409", ""), {
            let mut p = variant("ZZ-417", "");
            p.facts = parse("summary:\n  designator: \"ZZ-418\"\n  model: \"Abc 5\"\nspec:\n  same_as: \"ZZ-417\"\n")
                .expect("facts");
            p
        }];
        let got = check_across(&chain);
        assert!(
            got.iter().any(|(d, f)| d == "ZZ-418" && f.contains("no chains")),
            "{got:?}"
        );
        // the variant's paragraph without a same_as, and a same_as without it
        let p = product(
            "ZZ-1",
            "Abc 1",
            "about:\n  variant:\n    value: \"v\"\n    evidence: \"[D]\"\n",
        );
        assert!(check(&p).iter().any(|f| f.contains("with `about.same_as` only")));
        let p = product("ZZ-1", "Abc 1", "about:\n  same_as: \"ZZ-2\"\n");
        assert!(check(&p).iter().any(|f| f.contains("about.variant: missing")));
    }

    /// The summary's keys are the cells' (the negative control: a summary that says otherwise is rewritten, so
    /// `--check` finds the file stale).
    #[test]
    fn the_summary_keys_are_the_cells() {
        let cells = "  form_factor:\n    value: \"bar\"\n    evidence: \"[W]\"\n    source: \"s\"\n  dimensions:\n    value: \
                     \"107 x 45 x 19 mm; 76 cc\"\n    evidence: \"[W]\"\n    source: \"s\"\n  weight:\n    value: \"92 g\"\n    \
                     evidence: \"[W]\"\n    source: \"s\"\n  display:\n    value: \"2.0 in, QVGA\"\n    evidence: \"[W]\"\n    \
                     source: \"s\"\n  battery:\n    - value: \"BLD-3, Li-Ion, 720 mAh\"\n      evidence: \"[W]\"\n      source: \
                     \"s\"\n    - value: \"Li-Ion, 850 mAh\"\n      evidence: \"[W]\"\n      source: \"s\"\n  line:\n    value: \
                     null\n    evidence: \"[U]\"\n";
        let p = product("ZZ-1", "Abc 1", &format!("{}photos: []\n", spec(cells)));
        let keys = summary(&p, std::slice::from_ref(&p));
        assert_eq!(
            keys,
            [
                ("category", Value::Str("phone".to_owned())),
                ("form_factor", Value::Str("bar".to_owned())),
                ("line", Value::Null),
                ("weight_g", Value::Int(92)),
                ("size_mm", Value::Str("107 x 45 x 19".to_owned())),
                ("volume_cc", Value::Int(76)),
                ("display_in", Value::Str("2.0".to_owned())),
                ("battery_mah", Value::Int(720)),
                ("photos", Value::Int(0)),
            ]
        );
        // a summary that says otherwise is rewritten with the cells' values
        let stale = p.facts.clone();
        let fixed = with_summary(&stale, &keys);
        assert_eq!(fixed.at(&["summary", "weight_g"]), Some(&Value::Int(92)));
        assert_eq!(
            fixed.at(&["summary", "designator"]).and_then(Value::as_str),
            Some("ZZ-1")
        );
        let wrong = with_summary(&stale, &[("weight_g", Value::Int(91))]);
        assert_ne!(with_summary(&wrong, &keys), wrong);
    }
}
