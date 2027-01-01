// SPDX-License-Identifier: MPL-2.0

//! **The phones the apps offer, in the places a person reads them**: the README's table and its count, the known
//! limitations' list, the guides, the issue form and the pre-built images' listings (`deploy/images/listings.toml`).
//! The tests hold them to the catalogue's support table (`ngfxe_catalogue::support::table`), to the models of the
//! families with modules of their own, where the flag [`EARLY`] offers them ([`families`]), and to the models the apps
//! hold back (`ngfxe_catalogue::held::HELD_FROM_APPS`): a phone offered is in every place, one held back in none of
//! them and among the README's phones in the works. So a phone is offered, or taken back, in all of them at once. The
//! models of a family with no phone in a release yet (`ngfxe_catalogue::held::UNRELEASED`, offered by the flag [`NEXT`])
//! are neither.
//!
//! The other places have their own: the gateway's list `ngfxe-app-factory`'s tests, the page's tables `cargo xtask gen
//! ts --check`, the quick guide's words the page's test.

use super::listings::{LISTINGS, Listings};

/// The flag that offers the models of the families with modules of their own.
const EARLY: &str = "models.early";
/// The flag that offers those of a family with no phone in a release yet.
const NEXT: &str = "models.next";
/// The page's list of the families, each with the flag that offers it.
const FAMILIES: &str = "src/emulator/libs/app/ngfxe-core/src/families.ts";
/// The folder of those families' tables, `firmware-<family>.json` each, as `cargo xtask gen ts` writes them.
const TABLES: &str = "src/emulator/libs/app/ngfxe-core/src/generated";

/// A phone: its type designator (`ZZ-1`) and its marketing name (`Nokia 9999`).
struct Phone {
    product: String,
    model: String,
}

impl Phone {
    /// Its designator as the lists write it, `(ZZ-1)`.
    fn tag(&self) -> String {
        format!("({})", self.product)
    }

    /// Its name as a sentence says it, `9999`.
    fn short(&self) -> &str {
        self.model.strip_prefix("Nokia ").unwrap_or(&self.model)
    }
}

/// The places, as text.
struct Places {
    readme: String,
    limits: String,
    form: String,
    running: String,
    content: String,
    changes: String,
    /// The designators of the products with a build dev's offer lists.
    listed: Vec<String>,
}

/// The numbers the sentences spell out.
const NUMBERS: [&str; 21] = [
    "no",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// `text` from the end of the line `from` to the line that starts with `to`, or to its end.
fn part<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let at = text
        .find(&format!("\n{from}\n"))
        .unwrap_or_else(|| panic!("no line {from:?}"));
    let rest = &text[at + from.len() + 1..];
    &rest[..rest.find(&format!("\n{to}")).unwrap_or(rest.len())]
}

/// Whether `text` has `name` as a word.
fn says(text: &str, name: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == name)
}

/// Whether `text` has `words`, wherever its lines break.
fn has(text: &str, words: &str) -> bool {
    text.split_whitespace().collect::<Vec<_>>().join(" ").contains(words)
}

/// What the running text says wrong of `x`, a phone held back; `runs` the README's part of what runs.
fn held_findings(p: &Places, x: &Phone, runs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let latest = p.changes.split("\n## ").nth(1).unwrap_or_default();
    for (place, text) in [
        ("the README says what runs on it", runs),
        ("the guide to running ngfxe names it", &p.running),
        ("the guide to the phones' content names it", &p.content),
        ("the changelog's latest release names it", latest),
    ] {
        if says(text, x.short()) {
            out.push(format!("{} is held back: {place}", x.model));
        }
    }
    let limits = part(&p.limits, &format!("### The {}", x.model), "### ");
    if !has(limits, "The apps do not offer it yet") {
        out.push(format!("{} is held back: its known limitations do not say so", x.model));
    }
    out
}

/// What the places say wrong of the phones `offered` and those `held` back, each in words.
fn findings(p: &Places, offered: &[Phone], held: &[Phone]) -> Vec<String> {
    let mut out = Vec::new();
    let runs = part(&p.readme, "## What runs today", "### In the works");
    let works = part(&p.readme, "### In the works", "## ");
    let phones = part(&p.limits, "## The phones", "### ");
    let form = part(&p.form, "    id: phone", "  - type: ");
    let lists = [
        ("the README's table", runs),
        ("the known limitations' list", phones),
        ("the issue form's list", form),
    ];
    let dev_lists = |x: &Phone| p.listed.contains(&x.product);
    for x in offered {
        for (place, text) in lists {
            if !text.contains(&x.tag()) {
                out.push(format!("{} is offered: {place} leaves it out", x.model));
            }
        }
        if works.contains(&x.tag()) {
            out.push(format!("{} is offered: the README has it in the works", x.model));
        }
        if !dev_lists(x) {
            out.push(format!(
                "{} is offered: {LISTINGS} lists no build of it for dev",
                x.model
            ));
        }
    }
    for x in held {
        out.extend(held_findings(p, x, runs));
        for (place, text) in lists {
            if text.contains(&x.tag()) {
                out.push(format!("{} is held back: {place} has it", x.model));
            }
        }
        if !works.contains(&x.tag()) {
            out.push(format!("{} is held back: the README has it not in the works", x.model));
        }
        if dev_lists(x) {
            out.push(format!("{} is held back: {LISTINGS} lists a build of it", x.model));
        }
    }
    let n = NUMBERS[offered.len()];
    let rows = runs.lines().filter(|l| l.starts_with("| Nokia ")).count();
    if rows != offered.len() {
        out.push(format!(
            "{} phones are offered: the README's table has {rows}",
            offered.len()
        ));
    }
    let upper = format!("{}{}", n[..1].to_uppercase(), &n[1..]);
    for (place, text, words) in [
        ("the README", runs, format!("ngfxe runs {n} Nokia phones today")),
        (
            "the known limitations",
            phones,
            format!("{upper} phones are offered in both apps"),
        ),
        (
            "the guide to running ngfxe",
            &p.running,
            format!("the firmware Nokia made for its {n} phones"),
        ),
    ] {
        if !has(text, &words) {
            out.push(format!(
                "{} phones are offered: {place} does not say {words:?}",
                offered.len()
            ));
        }
    }
    out
}

/// The repository's places.
fn places() -> Places {
    let root = crate::util::tree::repo_root();
    let read = |at: &str| {
        std::fs::read_to_string(root.join(at))
            .unwrap_or_else(|e| panic!("{at}: {e}"))
            .replace("\r\n", "\n")
    };
    let listings = Listings::parse(&read(LISTINGS)).unwrap();
    let listed = listings.listed("dev").filter_map(|(id, _)| {
        ngfxe_catalogue::catalogue::IMAGE_CATALOGUE
            .build(ngfxe_catalogue::ids::read_die_id(id).build)
            .map(|(p, _)| p.designator.to_owned())
    });
    Places {
        listed: listed.collect(),
        readme: read("README.md"),
        limits: read("docs/reference/known-limitations.md"),
        form: read(".github/ISSUE_TEMPLATE/report.yml"),
        running: read("docs/guide/running-ngfxe.md"),
        content: read("docs/guide/phone-content.md"),
        changes: read("CHANGELOG.md"),
    }
}

/// The phones of the families with modules of their own that have a phone in a release.
fn families() -> Vec<Phone> {
    let folder = crate::util::tree::repo_root().join(TABLES);
    let mut out = Vec::new();
    for f in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{TABLES}: {e}")) {
        let path = f.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let family = name.strip_prefix("firmware-").and_then(|n| n.strip_suffix(".json"));
        if family.is_none_or(|f| ngfxe_catalogue::held::UNRELEASED.contains(&f)) {
            continue;
        }
        let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for m in table["models"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: no models"))
        {
            let of = |k: &str| m[k].as_str().unwrap_or_else(|| panic!("{name}: no {k}")).to_owned();
            out.push(Phone {
                product: of("product"),
                model: of("model"),
            });
        }
    }
    out
}

/// The phones the apps offer, and those they hold back.
fn phones() -> (Vec<Phone>, Vec<Phone>) {
    let early = ngfxe_app_model::flags::find(EARLY).expect("the flag");
    let own = if early.default_value() == serde_json::Value::Bool(true) {
        families()
    } else {
        Vec::new()
    };
    let table = ngfxe_catalogue::support::table().models.into_iter().map(|m| Phone {
        product: m.product,
        model: m.model,
    });
    let offered = table.chain(own);
    let held = ngfxe_catalogue::held::HELD_FROM_APPS.iter().map(|h| Phone {
        product: h.product.to_owned(),
        model: h.model.to_owned(),
    });
    (offered.collect(), held.collect())
}

#[test]
fn every_place_has_the_phones_the_apps_offer_and_no_other() {
    let (offered, held) = phones();
    assert!(!offered.is_empty());
    let found = findings(&places(), &offered, &held);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The page offers each family by the flag the catalogue's list says: [`NEXT`] for one with no phone in a release yet,
/// [`EARLY`] for the others.
#[test]
fn the_page_offers_each_family_by_its_flag() {
    let text = std::fs::read_to_string(crate::util::tree::repo_root().join(FAMILIES)).unwrap();
    let rows = text.split("export const FAMILIES").nth(1).expect("the list");
    let rows = &rows[..rows.find("];").expect("its end")];
    let word = |row: &str, before: &str| {
        let rest = row
            .split(before)
            .nth(1)
            .unwrap_or_else(|| panic!("no {before} in {row}"));
        rest.split('"').next().unwrap_or_default().to_owned()
    };
    let mut seen = 0;
    for row in rows.split('{').skip(1) {
        let (family, flag) = (word(row, "name: \""), word(row, "flag: \""));
        let next = ngfxe_catalogue::held::UNRELEASED.contains(&family.as_str());
        assert_eq!(flag, if next { NEXT } else { EARLY }, "{family}");
        seen += 1;
    }
    assert!(seen > 1, "{seen} families read");
    for f in [EARLY, NEXT] {
        let on = ngfxe_app_model::flags::find(f).expect("the flag").default_value();
        assert_eq!(on, serde_json::Value::Bool(f == EARLY), "{f}");
    }
}

/// The counter-checks: a phone offered and named nowhere is missed in every place, and one taken back and left in them
/// is found in every place.
#[test]
fn a_place_forgotten_is_found() {
    let (mut offered, held) = phones();
    offered.push(Phone {
        product: "ZZ-99".to_owned(),
        model: "Nokia 9999".to_owned(),
    });
    let found = findings(&places(), &offered, &held).join("\n");
    for place in [
        "the README's table leaves it out",
        "the known limitations' list leaves it out",
        "the issue form's list leaves it out",
        "lists no build of it for dev",
        "the README's table has",
        "the README does not say",
        "the known limitations does not say",
        "the guide to running ngfxe does not say",
    ] {
        assert!(found.contains(place), "{place}: {found}");
    }
    offered.pop();
    let back = offered.pop().expect("a phone offered");
    let mut p = places();
    p.changes = format!(
        "# Changelog\n\n## 9.9.9 — a day\n\n- The {} runs.\n\n## 9.9.8 — another\n",
        back.model
    );
    p.limits.push_str(&format!("\n### The {}\n\n- A limit.\n", back.model));
    let found = findings(&p, &offered, &[back]).join("\n");
    for place in [
        "the README's table has it",
        "the known limitations' list has it",
        "the issue form's list has it",
        "the README says what runs on it",
        "the guide to running ngfxe names it",
        "the guide to the phones' content names it",
        "the changelog's latest release names it",
        "the README has it not in the works",
        "its known limitations do not say so",
        "lists a build of it",
    ] {
        assert!(found.contains(place), "{place}: {found}");
    }
}
