// SPDX-License-Identifier: MPL-2.0

//! **The rows' patterns against the core's table**: a mistyped pattern in an arm would never match and leave its row to
//! the interpreter, in silence, so the sources are read here: every full pattern a unit names is an instruction row of
//! the unit the core registers it under, and each is claimed by one arm alone.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::BareBus;
use ngfxe_cpu_c55x::xlat::Table;
use ngfxe_isa_c55x::encode::row_of;
use ngfxe_isa_c55x::table::{ROWS, Role};

/// The row units' sources: a file, the unit of the core that registers its rows ([`Table::owner`]), its text.
const UNITS: [(&str, &str, &str); 9] = [
    ("a.rs", "A unit", include_str!("a.rs")),
    ("p.rs", "P unit", include_str!("p.rs")),
    ("acc.rs", "D unit", include_str!("acc.rs")),
    ("alu.rs", "D unit", include_str!("alu.rs")),
    ("mac.rs", "D unit", include_str!("mac.rs")),
    ("mem.rs", "D unit", include_str!("mem.rs")),
    ("shift.rs", "D unit", include_str!("shift.rs")),
    ("special.rs", "D unit", include_str!("special.rs")),
    ("xregs.rs", "A unit", include_str!("xregs.rs")),
];

/// The string literals on a line of code, its comment aside.
fn literals(line: &str) -> Vec<&str> {
    let code = line.split("//").next().unwrap_or("");
    code.split('"').skip(1).step_by(2).collect()
}

/// A full pattern of two or more bytes: groups of eight bits or field letters. A one-byte literal may be a slice of a
/// longer pattern: those count only as an arm's own ([`claims`]).
fn is_full_pattern(s: &str) -> bool {
    s.split(' ').count() >= 2
        && s.split(' ')
            .all(|g| g.len() == 8 && g.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The patterns a unit's arms claim: the alternatives at the head of the top-level arms of the functions that answer an
/// `Arm`, a line of an arm's head at their match's indentation.
fn claims(src: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_unit = false;
    for line in src.lines() {
        if line.ends_with("-> Arm {") {
            in_unit = true;
        } else if line == "}" {
            in_unit = false;
        } else if in_unit
            && let Some(arm) = line.strip_prefix("        ")
            && (arm.starts_with('"') || arm.starts_with("| \""))
        {
            out.extend(literals(arm));
        }
    }
    out
}

/// Every full pattern a unit names is an instruction row, and the core registers it under that unit; no pattern is
/// claimed by two arms, each claimed pattern being a row of its unit too.
#[test]
fn every_row_pattern_is_an_instruction_row_claimed_once() {
    let table: Table<BareBus> = Table::new();
    let check = |file: &str, unit: &str, p: &str| {
        let row = row_of(p).unwrap_or_else(|| panic!("{file}: no row has the pattern {p:?}"));
        assert!(ROWS[row].role == Role::Insn, "{file}: {p:?} is not an instruction row");
        assert_eq!(
            table.owner(row as u16),
            Some(unit),
            "{file}: {p:?} is registered under another unit"
        );
    };
    let mut claimed: BTreeMap<&str, &str> = BTreeMap::new();
    let mut named = 0;
    for (file, unit, src) in UNITS {
        for line in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
            for p in literals(line).into_iter().filter(|p| is_full_pattern(p)) {
                check(file, unit, p);
                named += 1;
            }
        }
        for p in claims(src) {
            check(file, unit, p);
            if let Some(first) = claimed.insert(p, file) {
                panic!("{p:?} is claimed in {first} and again in {file}");
            }
        }
    }
    // the reading of the sources itself held: the arms are there to find
    assert!(claimed.len() > 300, "only {} patterns claimed", claimed.len());
    assert!(named >= claimed.len() / 2, "only {named} full patterns named");
}

/// What the test reads a source for.
#[test]
fn a_full_pattern_and_an_arm_s_claims_are_read_from_code() {
    assert!(is_full_pattern("0010010E SSSSDDDD"));
    assert!(!is_full_pattern("0010010E"));
    assert!(!is_full_pattern("10000010 "));
    assert!(!is_full_pattern("0100 xxhhhhhh"));
    assert_eq!(literals(r#"    "a" | "b" => { // "c""#), ["a", "b"]);
    let src = concat!(
        "fn helper() {\n",
        "        \"not a claim\" => {}\n",
        "}\n",
        "fn rows(t: &mut Tx) -> Arm {\n",
        "    let made: Translated<()> = match bits {\n",
        "        \"one\" | \"two\" => {\n",
        "            let f = match bits {\n",
        "                \"inner\" => 1,\n",
        "            };\n",
        "        }\n",
        "        \"three\"\n",
        "        | \"four\" => {}\n",
        "    };\n",
        "}\n",
    );
    assert_eq!(claims(src), ["one", "two", "three", "four"]);
}
