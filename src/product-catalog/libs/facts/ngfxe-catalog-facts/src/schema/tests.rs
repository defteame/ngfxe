// SPDX-License-Identifier: MPL-2.0

use super::super::yaml::{emit, parse};
use super::{FACT, FACTS, Field, HARDWARE, Req, Ty, canonical, cell_keys, cells, check, is_evidence, section};

const SMALL: &[Field] = &[
    super::f("name", Ty::Str, Req::Must, "", ""),
    super::f("kind", Ty::Enum(&["a", "b"]), Req::Null, "", ""),
    super::f("cell", Ty::Facts, Req::May, "", ""),
    super::f("rows", Ty::Maps(FACT), Req::Must, "", ""),
];

#[test]
fn evidence_strings() {
    for ok in ["[C]", "[C:fw]", "[U]", "[D] [U]", "[U] [C:fw]", "[W]"] {
        assert!(is_evidence(ok), "{ok}");
    }
    for bad in ["", "C", "[X]", "[D]  [U]", "[D] [D]", "[C:fw],[D]", "[D: because]"] {
        assert!(!is_evidence(bad), "{bad}");
    }
}

#[test]
fn a_document_is_held_to_its_schema() {
    let good = "name: \"x\"\nkind: null\ncell:\n  value: \"v\"\n  evidence: \"[C:fw]\"\n  source: \"p. 1\"\nrows: []\n";
    assert_eq!(check(&parse(good).expect("parses"), SMALL), Vec::<String>::new());
    for (text, why) in [
        ("kind: null\nrows: []\n", "name: missing"),
        ("name: null\nkind: null\nrows: []\n", "name: null"),
        ("name: \"x\"\nrows: []\n", "kind: missing"),
        ("name: \"x\"\nkind: \"c\"\nrows: []\n", "not one of"),
        ("name: 3\nkind: null\nrows: []\n", "name: not a string"),
        ("name: \"x\"\nkind: null\nrows: []\nmore: 1\n", "unknown key `more`"),
        (
            "name: \"x\"\nkind: null\ncell:\n  value: null\n  evidence: \"[D]\"\nrows: []\n",
            "null value is an unknown",
        ),
        (
            "name: \"x\"\nkind: null\ncell:\n  value: \"v\"\n  evidence: \"[U]\"\nrows: []\n",
            "has a null value",
        ),
        (
            "name: \"x\"\nkind: null\ncell:\n  value: \"v\"\n  evidence: \"[Q]\"\nrows: []\n",
            "not an evidence tag",
        ),
        (
            "name: \"x\"\nkind: null\ncell:\n  - value: \"v\"\n    evidence: \"[D]\"\nrows: []\n",
            "two or more",
        ),
        (
            "name: \"x\"\nkind: null\nrows:\n  - value: \"v\"\n",
            "rows[0].evidence: missing",
        ),
    ] {
        let errs = check(&parse(text).expect(text), SMALL);
        assert!(errs.iter().any(|e| e.contains(why)), "{text:?}: {errs:?}");
    }
}

#[test]
fn another_generations_keys_are_in_the_schema() {
    // the optional cells of the BB5 and DCT-3 libraries
    assert!(cell_keys().contains(&"memory.eeprom".to_owned()));
    assert!(cell_keys().contains(&"firmware.layout".to_owned()));
    assert!(cell_keys().contains(&"firmware.loaders".to_owned()));
    // a library row of another library has no row of the record
    let good = "schema: 2\ndesignator: \"ZZ-1\"\ncensus: \"joined\"\nlibrary:\n  - row: null\n    designator: \
                    \"ZZ-1\"\n    packages: 7\n    mcu_sw_versions: null\n    first_version: null\n    last_version: \
                    null\n    source: \"s\"\nbuilds: []\n";
    assert_eq!(
        check(&parse(good).expect("parses"), super::BUILDS),
        Vec::<String>::new()
    );
}

#[test]
fn the_canonical_form_is_the_schemas_order_without_optional_nulls() {
    let v = parse("rows: []\ncell:\n  note: null\n  evidence: \"[U]\"\n  value: null\nkind: null\nname: \"x\"\n")
        .expect("parses");
    assert_eq!(
        emit(&canonical(&v, SMALL)),
        "name: \"x\"\nkind: null\n\ncell:\n  value: null\n  evidence: \"[U]\"\n\nrows: []\n"
    );
}

#[test]
fn every_section_has_cells() {
    assert!(FACTS.len() > 8);
    assert!(section("silicon").iter().any(|x| x.key == "main_asic"));
    assert!(cell_keys().contains(&"memory.flash".to_owned()));
    assert!(cell_keys().contains(&"sources.documents".to_owned()));
    // the pictures are a list of their own, no cell; the account and the specification are cells
    assert!(FACTS.iter().any(|x| x.key == "photos"));
    assert!(section("identity").iter().all(|x| x.key != "photo"));
    assert!(!cell_keys().iter().any(|k| k.contains("photo")));
    assert_eq!(cells("about").count(), 8);
    assert_eq!(cells("spec").count(), 19);
    assert!(cell_keys().contains(&"spec.weight".to_owned()));
    // the file's order: the summary, the account, the specification, the pictures, then the engineering
    let order: Vec<&str> = FACTS.iter().map(|x| x.key).take(6).collect();
    assert_eq!(order, ["schema", "summary", "about", "spec", "photos", "identity"]);
}

const ABOUT: &[Field] = &[
    super::f("same_as", Ty::Str, Req::May, "", ""),
    super::f("overview", Ty::Paragraph, Req::Own, "", ""),
    super::f("variant", Ty::Paragraph, Req::May, "", ""),
    super::f("notable", Ty::Notable, Req::Own, "", ""),
];

/// A paragraph: held to its rules on its unwrapped text, written as a block; a notable fact is known; a cell is
/// required unless its section names a `same_as`.
#[test]
fn a_paragraph_and_a_section_that_inherits() {
    let good = "overview:\n  value: \"The Abc 1 was a bar phone.\"\n  evidence: \"[W]\"\n  source: \"s\"\nnotable:\n  - \
                    value: \"A first.\"\n    evidence: \"[D]\"\n";
    let v = parse(good).expect("parses");
    assert_eq!(check(&v, ABOUT), Vec::<String>::new());
    // written back as blocks: the paragraph and the notable fact
    assert_eq!(
        emit(&canonical(&v, ABOUT)),
        "overview:\n  value: >-\n    The Abc 1 was a bar phone.\n  evidence: \"[W]\"\n  source: \"s\"\n\nnotable:\n  - \
             value: >-\n      A first.\n    evidence: \"[D]\"\n"
    );
    // an unknown paragraph is a null, and an empty list of notable facts is allowed
    let unknown = "overview:\n  value: null\n  evidence: \"[U]\"\nnotable: []\n";
    assert_eq!(check(&parse(unknown).expect("parses"), ABOUT), Vec::<String>::new());
    assert_eq!(
        emit(&canonical(&parse(unknown).expect("parses"), ABOUT)),
        "overview:\n  value: null\n  evidence: \"[U]\"\n\nnotable: []\n"
    );
    let long = "x ".repeat(451);
    let word = "y".repeat(101);
    for (from, to, why) in [
        ("bar phone.", long.trim_end(), "at most 900"),
        ("bar phone.", "*bar* phone.", "no Markdown"),
        ("bar phone.", "bar phone, http://example.org", "an address"),
        ("bar phone.", "bar  phone.", "two together"),
        ("bar phone.", word.as_str(), "no line of the block"),
        ("A first.", "z ".repeat(121).trim_end(), "at most 240"),
    ] {
        let bad = good.replacen(from, to, 1);
        let errs = check(&parse(&bad).expect("parses"), ABOUT);
        assert!(errs.iter().any(|e| e.contains(why)), "{why}: {errs:?}");
    }
    // a line break inside a paragraph (written as a quoted string, it cannot be folded back)
    let mut v = parse(good).expect("parses");
    if let super::Value::Map(m) = &mut v
        && let Some((_, super::Value::Map(cell))) = m.first_mut()
        && let Some((_, value)) = cell.first_mut()
    {
        *value = super::Value::Str("two\nlines".to_owned());
    }
    assert!(check(&v, ABOUT).iter().any(|e| e.contains("a line break")));
    // a notable fact that is not known
    let bad = good.replace(
        "value: \"A first.\"\n    evidence: \"[D]\"",
        "value: null\n    evidence: \"[U]\"",
    );
    assert!(
        check(&parse(&bad).expect("parses"), ABOUT)
            .iter()
            .any(|e| e.contains("a notable fact is known"))
    );
    // without a same_as the cells are required; with one they may be left out
    let errs = check(&parse("notable: []\n").expect("parses"), ABOUT);
    assert!(
        errs.iter()
            .any(|e| e.contains("overview: missing (or the section names a `same_as`)")),
        "{errs:?}"
    );
    assert_eq!(
        check(&parse("same_as: \"ZZ-1\"\n").expect("parses"), ABOUT),
        Vec::<String>::new()
    );
}

/// The pictures' and the web sources' sets: a view, a pose, a kind, a confidence and a web source's kind of their
/// own sets (the view names every kind of product picture).
#[test]
fn the_sets_of_the_pictures_and_the_web_sources() {
    let photos = FACTS.iter().find(|x| x.key == "photos").expect("photos");
    let Ty::Maps(entry) = photos.ty else {
        panic!("photos is a list of mappings");
    };
    let good = "view: \"box\"\npose: \"slide-open\"\nkind: \"Nokia press photo\"\nconfidence: \"low\"\n";
    assert_eq!(check(&parse(good).expect("parses"), entry), Vec::<String>::new());
    for (from, to) in [
        ("\"box\"", "\"side\""),
        ("\"slide-open\"", "\"opened\""),
        ("\"Nokia press photo\"", "\"a photograph of a unit\""),
        ("\"low\"", "\"certain\""),
    ] {
        let bad = good.replacen(from, to, 1);
        assert!(!check(&parse(&bad).expect("parses"), entry).is_empty(), "{to}");
    }
    let sources = section("sources");
    let web = sources.iter().find(|x| x.key == "web").expect("web");
    let Ty::Maps(web) = web.ty else {
        panic!("web is a list of mappings");
    };
    let good = "key: \"a-1\"\nkind: \"museum\"\npublisher: \"p\"\ntitle: \"t\"\ndate: null\nurl: \"https://a\"\narchived: \
                    null\nread: \"2026-10-11\"\n";
    assert_eq!(check(&parse(good).expect("parses"), web), Vec::<String>::new());
    let bad = good.replace("\"museum\"", "\"blog\"");
    assert!(!check(&parse(&bad).expect("parses"), web).is_empty());
    let bad = good.replace("read: \"2026-10-11\"\n", "");
    assert!(
        check(&parse(&bad).expect("parses"), web)
            .iter()
            .any(|e| e.contains("read: missing"))
    );
}

#[test]
fn the_inventory_is_held_to_its_schema() {
    let good = "schema: 7\nfamilies: []\nnodes: []\nkinds:\n  - id: \"soc\"\n    title: \"SoCs\"\n  - id: \"driver\"\n    \
                    title: \"Drivers\"\nitems:\n  - id: \"x1\"\n    kind: \"soc\"\n    name: \"X1\"\n    names: []\n    \
                    part_numbers: []\n    what: \"a die\"\n    processor:\n      isa: null\n      program: \"on-chip\"\n      \
                    interface: \"a bus\"\n      needed_for: \"keys\"\n    evidence: \"[D]\"\n    source: \"s\"\n    \
                    products: []\n";
    assert_eq!(check(&parse(good).expect("parses"), HARDWARE), Vec::<String>::new());
    for (from, to, why) in [
        ("    title: \"Drivers\"\n", "", "kinds[1].title: missing"),
        ("\"on-chip\"", "\"somewhere\"", "items[0].processor.program"),
        (
            "    what: \"a die\"\n",
            "    what: \"a die\"\n    status: \"modelled\"\n",
            "items[0]: unknown key `status`",
        ),
        (
            "      needed_for: \"keys\"\n",
            "",
            "items[0].processor.needed_for: missing",
        ),
    ] {
        let bad = good.replace(from, to);
        assert_ne!(bad, good, "{from}");
        let errs = check(&parse(&bad).expect("parses"), HARDWARE);
        assert!(errs.iter().any(|e| e.contains(why)), "{why}: {errs:?}");
    }
}

/// A DSP program's slot is an agent id of a fixed set: a partition's name or an ISA's, which the BB5 and DCT-3 rows
/// carried, is refused; and every file says the one schema version.
#[test]
fn a_dsp_slot_is_an_agent_id_and_the_version_is_one() {
    let build = |slot: &str| {
        format!(
            "schema: 3\ndesignator: \"ZZ-1\"\ncensus: \"joined\"\nlibrary: []\nbuilds:\n  - build: \"b\"\n    \
                 version: null\n    version_source: null\n    date: null\n    variant: null\n    status: null\n    \
                 decrypt: \"plain\"\n    designators: []\n    asic_ids: []\n    block_table: null\n    images: []\n    \
                 dsp_programs:\n      - slot: \"{slot}\"\n        size: 1\n        code_id: \"c\"\n    packages: []\n"
        )
    };
    for slot in ["dsp", "cdsp", "adsp"] {
        assert_eq!(
            check(&parse(&build(slot)).expect("parses"), super::BUILDS),
            Vec::<String>::new()
        );
    }
    for slot in ["dsp0", "c54x", "ape"] {
        let errs = check(&parse(&build(slot)).expect("parses"), super::BUILDS);
        assert!(
            errs.iter().any(|e| e.contains("builds[0].dsp_programs[0].slot")),
            "{slot}: {errs:?}"
        );
    }
    for fields in [FACTS, super::BUILDS, HARDWARE, super::CORRECTIONS, super::SOURCES_FILE] {
        let schema = fields.iter().find(|x| x.key == "schema").expect("a schema key");
        assert!(schema.doc.ends_with(&format!(": {}", super::VERSION)), "{}", schema.doc);
    }
}
