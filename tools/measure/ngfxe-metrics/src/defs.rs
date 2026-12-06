// SPDX-License-Identifier: MPL-2.0

//! ngfxe's metrics, as code. What decides a verdict is the rule, its parameters, the falsifiers' and witnesses'
//! values; each metric is measured in process by [`probes`] over a corpus image.
//!
//! Adding a metric: take the number from the page or note that publishes it and copy its basis (an evidence tag and its
//! source); write the rule so it would have caught the specific wrong model you worry about, and declare that model's
//! value as a falsifier — a measured historical wrong answer where one exists; add a witness; run `cargo xtask metrics
//! --self-test`, which takes every definition of [`ALL`].

use crate::metric::CaseValue::{Expr, Is};
use crate::metric::{CaseDef, Def, Measure};
use crate::probes;

/// Every metric, sorted by name.
pub(crate) const ALL: &[Def] = &[ENTRY_TARGET, MCU_CHECKSUM, MMIO_BLOCKS];

/// The entry point is decoded, never hard-coded: flash `0x01000100` holds a big-endian always-condition ARM `B`; the
/// target is `0x01000108 + (sign_extend(word & 0xFFFFFF) << 2)`; 30/30 decrypted images follow the rule and all five
/// RH-20 builds land on `0x01090000`.
///
/// No `v % 4 == 0` clause: `expected` is word-aligned, so the first clause implies it and no falsifier isolates it. A
/// compound rule earns its second clause only when a falsifier isolates it.
const ENTRY_TARGET: Def = Def {
    name: "entry-target-rh20-0408",
    title: "Decoded ARM entry target of dec_0408.bin",
    basis: "[C] the entry-point rule; re-derived from dec_0408.bin (word@0x100 = 0xEA023FBE)",
    unit: "",
    measure: Measure::Probe(probes::ENTRY_TARGET_0408),
    rule: "the decoded target must be 0x01090000",
    expr: "v == expected",
    // [C] measured: the entry probe over dec_0408.bin -> 0x01090000 (the same from dec_0634.bin)
    params: &[("expected", 0x0109_0000)],
    falsifiers: &[
        CaseDef {
            name: "pipeline offset omitted (vector + imm<<2, not vector + 8 + imm<<2)",
            value: Is(0x0108_FFF8),
            why: "[D] arithmetic on the measured word 0xEA023FBE: dropping the ARM prefetch offset lands 8 bytes \
                  short.  A decoder with this bug still produces a plausible-looking address in the right region.",
        },
        CaseDef {
            name: "image read little-endian",
            value: Is(0x01FC_0CB0),
            why: "[C] measured: the word at 0x100 read LE is 0xBE3F02EA; a decoder that ignores the condition byte \
                  and sign-extends that immediate yields 0x01FC0CB0.  BE-32 word-invariant is the whole memory model \
                  -- getting it wrong here must not pass.",
        },
        CaseDef {
            name: "off-by-two decode (unaligned)",
            value: Is(0x0109_0002),
            why: "[D] a decoder that shifts or slices the 24-bit immediate wrongly can land near, but not on, the \
                  target; an ARM branch target is always word-aligned, so this value is impossible and must not pass.",
        },
    ],
    witnesses: &[CaseDef {
        name: "the decoded RH-20 entry point",
        value: Is(0x0109_0000),
        why: "[C] measured from dec_0408.bin and dec_0634.bin alike.",
    }],
};

/// The closed bound reproduces `0x4FBB` (04.08), `0x60E4` (04.07) and `0x094B` (06.34) and matches the stored
/// halfword at `0x01000026` in every image. Measured with `ngfxe-fw-mcu`'s checksum, the one the tools and the emulator
/// use.
///
/// The sum of big-endian halfwords over the **closed** interval `[0x01000100, u32be@0x010000FC]`, compared against the
/// stored halfword at `0x01000026`: inclusive matches 30/30 images, exclusive 10/30.
const MCU_CHECKSUM: Def = Def {
    name: "mcu-checksum-rh20-0408",
    title: "MCU checksum of dec_0408.bin over the closed interval",
    basis: "[C] the MCU checksum's closed bound; reproduced on dec_0408.bin (see the falsifiers)",
    unit: "",
    measure: Measure::Probe(probes::MCU_CHECKSUM_0408),
    rule: "the computed checksum must equal the halfword stored at 0x01000026",
    expr: "v == stored",
    // [C] measured: the halfword at 0x26 of dec_0408.bin is 0x4FBB, and so is the closed-interval sum over
    // [0x100, 0x6F138B] (both re-derived when the metric was written, not copied from prose)
    params: &[("stored", 0x4FBB)],
    falsifiers: &[
        CaseDef {
            name: "exclusive bound (drops the last halfword)",
            value: Is(0x4F99),
            why: "[C] measured on dec_0408.bin: dropping the final halfword of the interval gives 0x4F99 -- the \
                  wrong answer an 'exclusive' reading of the bound produces.  \
                  On dec_0634.bin the same mistake gives 0x092A against a stored 0x094B.",
        },
        CaseDef {
            name: "nothing summed",
            value: Is(0),
            why: "a checksum tool that walked an empty range, or returned its initialiser, prints 0.  Zero must never \
                  be mistaken for agreement.",
        },
    ],
    witnesses: &[CaseDef {
        name: "the closed interval, correctly summed",
        value: Is(0x4FBB),
        why: "[C] measured on dec_0408.bin: sum of BE halfwords over the closed interval [0x01000100, 0x016F148B] = \
              0x4FBB, equal to the stored halfword.",
    }],
};

/// The MMIO decode is 22 blocks, read from the firmware's own access-control table, records
/// `{u32 base, u32 size, u8 flags = 3, u8 pad[3]}`. The documented trap: the third word reads `0x03000000` big-endian,
/// so a parser filtering `word == 3` finds nothing — the first falsifier, and not a hypothetical one (the probe with
/// the flags word read little-endian measured 0; the gate re-measures it).
///
/// The table address `0x016CC318` is build-specific: in `dec_0634.bin` that address holds no table, and the same 22
/// records live at `0x016EA26C`, byte-identical, all 264 bytes. The address is a per-build constant, so this metric is
/// named for the build it measures (\[C\] measured on both images).
const MMIO_BLOCKS: Def = Def {
    name: "mmio-block-count-0408",
    title: "Rows in the firmware's own MMIO access-control table (dec_0408.bin)",
    basis: "[C] the firmware's MMIO access-control table; re-derived from dec_0408.bin at flash 0x016CC318",
    unit: "blocks",
    measure: Measure::Probe(probes::MMIO_BLOCKS_0408),
    rule: "the table must yield exactly 22 blocks",
    expr: "v == expected",
    // [C] measured: the MMIO probe over dec_0408.bin at 0x016CC318 -> 22 (dec_0634.bin at 0x016EA26C -> 22)
    params: &[("expected", 22)],
    falsifiers: &[
        CaseDef {
            name: "flags word filtered as little-endian 3",
            value: Is(0),
            why: "[C] measured: the flags word read little-endian finds 0 rows on dec_0408.bin.  The documented \
                  trap -- and a parser that finds nothing would otherwise be indistinguishable from a table that is \
                  not there.",
        },
        CaseDef {
            name: "terminator counted as a row",
            value: Expr("expected + 1"),
            why: "[D] the record after the 22nd is all-zero; a walker that stops on a bad flags word instead of the \
                  terminator, or that counts one past the end, reports 23.",
        },
        CaseDef {
            name: "stopped at the first record",
            value: Is(1),
            why: "a stride or bounds error that reads one record and gives up still returns a non-zero, plausible \
                  count.",
        },
    ],
    witnesses: &[CaseDef {
        name: "the 22-block map",
        value: Is(22),
        why: "[C] measured on dec_0408.bin at 0x016CC318 and on dec_0634.bin at 0x016EA26C.",
    }],
};
