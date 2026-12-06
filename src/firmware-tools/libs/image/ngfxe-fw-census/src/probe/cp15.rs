// SPDX-License-Identifier: MPL-2.0

//! The coprocessor-15 census: which system-control operations an image's ARM code holds, and what they tell of the
//! core.
//!
//! An ARM7TDMI has no system-control coprocessor, an ARM9 with an MMU and caches cannot run without one, and each
//! ARM9 has operations of its own (TI's TI925T: the `c15` configuration, cache-index and status registers; ARM's
//! ARM926EJ-S: test-and-clean, the TCM region registers). So the operations a build holds, the value it loads into
//! the control register and whether it tests the main id register's part number are the image's own statement of the
//! core it runs on \[C:fw for the counts; the core they imply is the reader's derivation, `[D]`\].
//!
//! The rules (ARM mode only: neither ARMv4T's nor ARMv5T's Thumb can reach a coprocessor):
//! - *A site*: a word at a 4-byte boundary with the always condition whose bits are `MRC` or `MCR` on coprocessor 15:
//!   `(w & 0xFF000F10) == 0xEE000F10`. Its operation is `(read?, opc1, CRn, CRm, opc2)`.
//! - *A control value*: for a write of the control register (`MCR p15, 0, Rd, c1, c0, 0`), the literal an
//!   always-condition `LDR Rd, [PC, #±imm]` loads into the same register within the [`LOOK`] words before it.
//! - *A part-number test*: after a read of the main id register (`MRC p15, 0, Rd, c0, c0, 0`), within the next
//!   [`LOOK`] words, a data-processing instruction with an immediate of the form `0x9xx` (a part number: `0x920`,
//!   `0x925`, `0x926`, `0x946`); the immediate is recorded.
//!
//! Data words that happen to match are possible (one in a million words by chance), so the per-operation counts are
//! kept: a real use repeats, and the reader weighs a single site as such.

use core::ops::Range;
use std::collections::BTreeMap;

use ngfxe_fw_kb::census::CoreClass;
use ngfxe_isa_arm::is_arm_ldr_literal;

use super::Words;
use crate::push_unique;
use crate::record::{Cp15, Cp15Op};

/// How many words before or after a site a related instruction is looked for.
pub const LOOK: usize = 8;

/// One site's fields: `(read, opc1, crn, crm, opc2, rd)`.
fn site(w: u32) -> Option<(bool, u8, u8, u8, u8, u8)> {
    if w & 0xFF00_0F10 != 0xEE00_0F10 {
        return None;
    }
    Some((
        w >> 20 & 1 == 1,
        (w >> 21 & 7) as u8,
        (w >> 16 & 0xF) as u8,
        (w & 0xF) as u8,
        (w >> 5 & 7) as u8,
        (w >> 12 & 0xF) as u8,
    ))
}

/// The immediate of an always-condition data-processing instruction with an immediate operand.
fn dp_immediate(w: u32) -> Option<u32> {
    if w >> 28 != 0xE || w >> 25 & 7 != 1 {
        return None;
    }
    let rot = (w >> 8 & 0xF).wrapping_mul(2);
    Some((w & 0xFF).rotate_right(rot))
}

/// The counts over the code `ranges` of `w`: its operations, its control values, its part-number tests.
#[must_use]
pub fn count(w: &Words<'_>, ranges: &[Range<usize>]) -> Cp15 {
    let mut ops: BTreeMap<(bool, u8, u8, u8, u8), u32> = BTreeMap::new();
    let mut out = Cp15::default();
    for r in ranges {
        let mut at = r.start.saturating_add(3) & !3;
        while at.saturating_add(4) <= r.end {
            let word = w.u32(at).unwrap_or(0);
            if let Some((read, opc1, crn, crm, opc2, rd)) = site(word) {
                out.sites = out.sites.saturating_add(1);
                let n = ops.entry((read, opc1, crn, crm, opc2)).or_insert(0);
                *n = n.saturating_add(1);
                if !read && (opc1, crn, crm, opc2) == (0, 1, 0, 0) {
                    for k in 1..=LOOK {
                        let Some(prev) = at.checked_sub(k.saturating_mul(4)) else {
                            break;
                        };
                        let p = w.u32(prev).unwrap_or(0);
                        if p >> 28 == 0xE && is_arm_ldr_literal(p) && (p >> 12 & 0xF) as u8 == rd {
                            if let Some(v) = super::arm_literal_at(p, prev).and_then(|l| w.u32(l)) {
                                push_unique(&mut out.control_values, v);
                            }
                            break;
                        }
                    }
                }
                if read && (opc1, crn, crm, opc2) == (0, 0, 0, 0) {
                    for k in 1..=LOOK {
                        let imm = w.u32(at.saturating_add(k.saturating_mul(4))).and_then(dp_immediate);
                        if let Some(v) = imm.filter(|v| (0x900..=0x9FF).contains(v)) {
                            out.midr_part_tests = out.midr_part_tests.saturating_add(1);
                            push_unique(&mut out.midr_parts, v);
                            break;
                        }
                    }
                }
            }
            at = at.saturating_add(4);
        }
    }
    out.ops = ops
        .into_iter()
        .map(|((read, opc1, crn, crm, opc2), n)| Cp15Op {
            read,
            opc1,
            crn,
            crm,
            opc2,
            n,
        })
        .collect();
    out.control_values.sort_unstable();
    out.midr_parts.sort_unstable();
    out
}

/// The core class a census implies, as the kb's census word the roll-up writes: [`CoreClass::None`] (the code sets up
/// no MMU: a core without a system-control coprocessor, the ARM7TDMI class), [`CoreClass::Ti925t`] (TI's `c15`
/// registers written or read with `opc1` 0 and `CRm` 1, 2, 3, 4 or 8), [`CoreClass::Arm9ByPart`] (the main id
/// register's part number tested: one image for two cores), [`CoreClass::Arm9`] (an MMU set up, nothing that tells
/// which core). `[D]` from the counts.
///
/// An MMU is set up when the code writes the control register and the translation table base or the domain access
/// register: a megabyte of data holds a few words that read as coprocessor-15 operations by chance (one word in eight
/// thousand has the bits), never that trio.
#[must_use]
pub fn core_class(c: &Cp15) -> CoreClass {
    let writes = |crn: u8| {
        c.ops
            .iter()
            .any(|o| !o.read && o.opc1 == 0 && o.crn == crn && o.crm == 0 && o.opc2 == 0)
    };
    if !(writes(1) && (writes(2) || writes(3))) {
        return CoreClass::None;
    }
    if c.midr_part_tests > 0 {
        return CoreClass::Arm9ByPart;
    }
    let ti = c
        .ops
        .iter()
        .any(|o| o.opc1 == 0 && o.crn == 15 && matches!(o.crm, 1..=4 | 8) && o.opc2 == 0);
    if ti { CoreClass::Ti925t } else { CoreClass::Arm9 }
}

/// The core class of a BB5 build's cellular software, where `core_class`'s TI925T test does not apply: the RAP
/// families' ARM11 class programs its own coprocessor-15 registers at the same encodings. `"arm11"` when the code reads
/// the performance monitor at `c15, c12` with `opc2` 0 to 3 (the ARM11 cores' monitor control, cycle counter and two
/// event counters, an encoding the ARM9 cores do not define); `"arm9"` when it sets up an MMU and does not; `"none"`
/// when it sets up none. `[D]` from the counts. Two companions say which: [`uses_tcm`] (the tightly-coupled memory
/// region registers, `c9, c1`, read or written) and [`uses_remap`] (`c15, c2`: the ARM11 memory remap registers).
///
/// A word, not a [`CoreClass`]: the kb's census words hold no ARM11 class (`gen census` refuses a BB5 row by name until
/// the kb's types grow); the two words it shares with them are theirs.
#[must_use]
pub fn core_class_bb5(c: &Cp15) -> &'static str {
    let pmu = (0..=3u8).all(|opc2| {
        c.ops
            .iter()
            .any(|o| o.read && o.opc1 == 0 && o.crn == 15 && o.crm == 12 && o.opc2 == opc2)
    });
    if pmu {
        return "arm11";
    }
    match core_class(c) {
        CoreClass::None => CoreClass::None.name(),
        _ => CoreClass::Arm9.name(),
    }
}

/// Whether the code uses the tightly-coupled memory region registers (`c9, c1`).
#[must_use]
pub fn uses_tcm(c: &Cp15) -> bool {
    c.ops.iter().any(|o| o.opc1 == 0 && o.crn == 9 && o.crm == 1)
}

/// Whether the code uses `c15, c2` (on an ARM11 core, the memory remap registers).
#[must_use]
pub fn uses_remap(c: &Cp15) -> bool {
    c.ops.iter().any(|o| o.opc1 == 0 && o.crn == 15 && o.crm == 2)
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};

    use ngfxe_fw_kb::census::CoreClass;

    use super::{core_class, core_class_bb5, count, uses_remap, uses_tcm};

    fn mrc(crn: u32, crm: u32, opc2: u32, rd: u32) -> u32 {
        0xEE10_0F10 | crn << 16 | rd << 12 | opc2 << 5 | crm
    }
    fn mcr(crn: u32, crm: u32, opc2: u32, rd: u32) -> u32 {
        0xEE00_0F10 | crn << 16 | rd << 12 | opc2 << 5 | crm
    }

    fn image(words: &[u32], be: bool) -> Vec<u8> {
        words
            .iter()
            .flat_map(|w| if be { w.to_be_bytes() } else { w.to_le_bytes() })
            .collect()
    }

    #[test]
    fn sites_are_counted_by_operation_and_the_control_literal_is_read() {
        let mut words = vec![0xE1A0_0000u32; 64];
        words[4] = 0xE59F_0010; // LDR r0, [pc, #0x10] -> literal at word 10
        words[6] = mcr(1, 0, 0, 0); // MCR p15, 0, r0, c1, c0, 0
        words[10] = 0x0005_E27A;
        words[19] = mcr(2, 0, 0, 3);
        words[20] = mcr(7, 10, 0, 0);
        words[21] = mrc(15, 2, 0, 1);
        words[22] = mrc(15, 3, 0, 2);
        words[23] = mrc(15, 2, 0, 1);
        let b = image(&words, false);
        let c = count(&Words::new(&b, Order::Little), &[0..b.len()]);
        assert_eq!(c.sites, 6);
        assert_eq!(c.control_values, vec![0x0005_E27A]);
        let n = |read, crn, crm| {
            c.ops
                .iter()
                .find(|o| o.read == read && o.crn == crn && o.crm == crm)
                .map(|o| o.n)
        };
        assert_eq!(
            (n(false, 1, 0), n(true, 15, 2), n(true, 15, 3), n(false, 7, 10)),
            (Some(1), Some(2), Some(1), Some(1))
        );
        assert_eq!(core_class(&c), CoreClass::Ti925t);
    }

    #[test]
    fn a_part_number_test_after_the_id_read_is_found() {
        let mut words = vec![0xE1A0_0000u32; 32];
        words[3] = mrc(0, 0, 0, 0); // MRC p15, 0, r0, c0, c0, 0
        words[4] = 0xE1A0_0800; // MOV r0, r0, LSL #16
        words[5] = 0xE1A0_0A20; // MOV r0, r0, LSR #20
        words[6] = 0xE240_0E92; // SUB r0, r0, #0x920
        words[7] = 0xE350_0006; // CMP r0, #6
        words[9] = mcr(1, 0, 0, 1);
        words[10] = mcr(3, 0, 0, 1);
        let b = image(&words, false);
        let c = count(&Words::new(&b, Order::Little), &[0..b.len()]);
        assert_eq!((c.midr_part_tests, c.midr_parts.clone()), (1, vec![0x920]));
        assert_eq!(core_class(&c), CoreClass::Arm9ByPart);
        assert!(c.control_values.is_empty(), "no literal load feeds the control write");
    }

    #[test]
    fn code_without_the_coprocessor_is_the_class_none_and_ranges_bound_the_scan() {
        let mut words = vec![0xE1A0_0000u32; 32];
        words[30] = mrc(0, 0, 0, 0);
        let b = image(&words, true);
        let w = Words::new(&b, Order::Big);
        let c = count(&w, &[0..64]);
        assert_eq!((c.sites, core_class(&c)), (0, CoreClass::None));
        // stray sites are not an MMU set up: a megabyte of data holds a few
        let c = count(&w, &[0..b.len()]);
        assert_eq!((c.sites, core_class(&c)), (1, CoreClass::None));
        let stray = image(
            &[mcr(7, 10, 0, 0), mcr(7, 10, 4, 0), mcr(1, 0, 0, 0), mrc(0, 0, 0, 0)],
            true,
        );
        let c = count(&Words::new(&stray, Order::Big), &[0..16]);
        assert_eq!((c.sites, core_class(&c)), (4, CoreClass::None));
        // a conditional or a coprocessor-14 word is not a site
        let other = image(&[0x1E10_0F10, 0xEE10_0E10], false);
        assert_eq!(count(&Words::new(&other, Order::Little), &[0..8]).sites, 0);
    }

    #[test]
    fn a_bb5_core_is_told_by_its_performance_monitor() {
        let op = |read: bool, crn: u8, crm: u8, opc2: u8| crate::record::Cp15Op {
            read,
            opc1: 0,
            crn,
            crm,
            opc2,
            n: 1,
        };
        let mmu = vec![op(false, 1, 0, 0), op(false, 2, 0, 0), op(false, 3, 0, 0)];
        let mut c = crate::record::Cp15 {
            sites: 3,
            ops: mmu.clone(),
            ..Default::default()
        };
        assert_eq!(core_class_bb5(&c), "arm9");
        c.ops.extend([op(true, 9, 1, 0), op(false, 9, 1, 1)]);
        assert!(uses_tcm(&c) && !uses_remap(&c));
        assert_eq!(core_class_bb5(&c), "arm9");
        // the monitor's four registers read; a remap register beside them: ARM11's, and not TI's `c15` set
        c.ops.extend((0..=3).map(|k| op(true, 15, 12, k)));
        c.ops.push(op(false, 15, 2, 0));
        assert_eq!(core_class_bb5(&c), "arm11");
        assert_eq!(
            core_class(&c),
            CoreClass::Ti925t,
            "the DCT-4 rule reads the remap register as TI's"
        );
        assert!(uses_remap(&c));
        // three of the four are no monitor
        c.ops.retain(|o| !(o.crn == 15 && o.crm == 12 && o.opc2 == 3));
        assert_eq!(core_class_bb5(&c), "arm9");
        assert_eq!(core_class_bb5(&crate::record::Cp15::default()), "none");
    }
}
