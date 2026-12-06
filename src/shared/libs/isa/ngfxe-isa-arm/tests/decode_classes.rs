// SPDX-License-Identifier: MPL-2.0

//! The exhaustive decode-class differential against mGBA's dispatch tables.
//!
//! The reference is what `tests/oracle/mgba_tables.c` writes, built from a copy of mGBA's sources at the pinned commit
//! (not in the repository): it expands mGBA's emitter tables a second time with the handler names stringised, checks
//! that equal names are equal function pointers in `_armTable` and `_thumbTable`, and writes
//!
//! - `mgba-arm-classes.tsv`: for every condition (16) and every table index (4,096), ARMStep's `conditionLut` entry
//!   and the handler the index dispatches to (`NEVER` when no flags pass);
//! - `mgba-thumb-classes.tsv`: for every halfword (65,536), the handler `_thumbTable[halfword >> 6]` holds.
//!
//! Here the same two texts are produced from this crate (the condition table through [`cond::passes`] over all 16
//! flag values, the classes through [`ArmClass::of_opcode`] on a full opcode, every bit outside the index filled
//! from a hash so a decoder that looked at a don't-care bit would fail, and [`ThumbClass::of_opcode`] on every
//! halfword), and their SHA-256 must equal the pinned digests of the generated files. The generated files are
//! outside git (`<NGFXE_CACHE>/oracle/mgba-tables/`); when present they are diffed line by line on a
//! mismatch.

use std::fmt::Write as _;

use ngfxe_isa_arm::arm::ArmClass;
use ngfxe_isa_arm::cond;
use ngfxe_isa_arm::thumb::ThumbClass;

/// SHA-256 of `mgba-arm-classes.tsv` as `mgba_tables.c` writes it (LF line ends).
const MGBA_ARM_SHA256: &str = "f003cdedb7fc2bcd151d7b7d31679290dba0ac734653b0c04f9779dc40c33edb";
/// SHA-256 of `mgba-thumb-classes.tsv`.
const MGBA_THUMB_SHA256: &str = "7657217df6827c96f5ff048cab722db0d09a62688e480cc0ad6e0281cc3f3d2d";

fn sha256(text: &str) -> String {
    ngfxe_digest::sha256_hex(text.as_bytes()).to_string()
}

/// A deterministic fill for the bits outside the dispatch index (splitmix-style).
fn noise(k: u32) -> u32 {
    let mut z = k.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15);
    z = (z ^ (z >> 16)).wrapping_mul(0x85EB_CA6B);
    z = (z ^ (z >> 13)).wrapping_mul(0xC2B2_AE35);
    z ^ (z >> 16)
}

/// The ARM text: `cond index lut name`, 65,536 lines.
fn arm_text(mutate: Option<usize>) -> String {
    let mut out = String::with_capacity(1 << 20);
    for c in 0..16u32 {
        let mut lut = 0u32;
        for nzcv in 0..16u32 {
            if cond::passes(c, nzcv << 28) {
                lut |= 1 << nzcv;
            }
        }
        for index in 0..0x1000u32 {
            let fields = ((index & 0xFF0) << 16) | ((index & 0xF) << 4);
            let dont_care = noise((c << 12) | index) & 0x000F_FF0F;
            let op = (c << 28) | fields | dont_care;
            let line = (c * 0x1000 + index) as usize;
            if lut == 0 {
                let _ = writeln!(out, "{c:X}\t{index:03X}\t{lut:04X}\tNEVER");
            } else if mutate == Some(line) {
                let _ = writeln!(out, "{c:X}\t{index:03X}\t{lut:04X}\tMUTATED");
            } else {
                let _ = writeln!(
                    out,
                    "{c:X}\t{index:03X}\t{lut:04X}\t{}",
                    ArmClass::of_opcode(op).mgba_name()
                );
            }
        }
    }
    out
}

/// The Thumb text: `halfword name`, 65,536 lines.
fn thumb_text() -> String {
    let mut out = String::with_capacity(700_000);
    for h in 0..=0xFFFFu16 {
        let _ = writeln!(out, "{h:04X}\t{}", ThumbClass::of_opcode(h).mgba_name());
    }
    out
}

/// The generated reference, when the cache holds it (diagnostics only; the cache root is the test kit's).
#[allow(clippy::disallowed_methods)] // test support: reads the oracle cache, never required
fn reference(name: &str) -> Option<String> {
    let path = ngfxe_testkit::corpus::cache_root()
        .ok()?
        .join("oracle/mgba-tables")
        .join(name);
    std::fs::read_to_string(path).ok()
}

fn explain(ours: &str, name: &str) -> String {
    let Some(theirs) = reference(name) else {
        return format!("(no {name} in <NGFXE_CACHE>/oracle/mgba-tables to diff against)");
    };
    let diffs: Vec<String> = ours
        .lines()
        .zip(theirs.lines())
        .filter(|(a, b)| a != b)
        .take(20)
        .map(|(a, b)| format!("  ngfxe {a:<32} mgba {b}"))
        .collect();
    format!(
        "{} differing lines shown (first 20):\n{}",
        diffs.len(),
        diffs.join("\n")
    )
}

#[test]
fn arm_classes_equal_mgba_under_every_condition() {
    let text = arm_text(None);
    assert_eq!(text.lines().count(), 16 * 4096);
    let got = sha256(&text);
    assert!(
        got == MGBA_ARM_SHA256,
        "ARM classes differ from mGBA's (sha256 {got}):\n{}",
        explain(&text, "mgba-arm-classes.tsv")
    );
}

#[test]
fn thumb_classes_equal_mgba_for_every_halfword() {
    let text = thumb_text();
    assert_eq!(text.lines().count(), 65_536);
    let got = sha256(&text);
    assert!(
        got == MGBA_THUMB_SHA256,
        "Thumb classes differ from mGBA's (sha256 {got}):\n{}",
        explain(&text, "mgba-thumb-classes.tsv")
    );
}

/// The instrument can fail: one changed entry moves the digest.
#[test]
fn negative_control_one_entry_moves_the_digest() {
    assert_ne!(sha256(&arm_text(Some(0xE123))), MGBA_ARM_SHA256);
}

/// The table has exactly mGBA's number of distinct handlers (counted in the generated files: 411 ARM, 87 Thumb).
#[test]
fn distinct_handler_counts() {
    let mut arm: Vec<String> = (0..0x1000u16)
        .map(|i| ArmClass::of_index(i).mgba_name().to_string())
        .collect();
    arm.sort();
    arm.dedup();
    assert_eq!(arm.len(), 411);
    let mut thumb: Vec<String> = (0..0x400u16)
        .map(|i| ThumbClass::of_index(i).mgba_name().to_string())
        .collect();
    thumb.sort();
    thumb.dedup();
    assert_eq!(thumb.len(), 87);
}
