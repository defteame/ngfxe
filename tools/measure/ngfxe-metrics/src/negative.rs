// SPDX-License-Identifier: MPL-2.0

//! The negative fixtures, as code. Each is a metric the checker must refuse at load (exit 3); the self-test requires
//! it, and a normal run never picks them up.

use crate::metric::CaseValue::Is;
use crate::metric::{CaseDef, Def, Measure};

/// Every fixture, sorted by name.
pub(crate) const ALL: &[Def] = &[NONZERO_GUARD, NO_FALSIFIER, TAUTOLOGY, UNSATISFIABLE];

/// `timer-k-nonzero-guard`, the fixture that matters most: the check one would write for the timer calibration before
/// its routine is read, "assert K is non-zero". A zero-returning MMIO model produces K = 1, which satisfies it: the
/// guard would have certified a model that measures nothing. The checker needs to know none of that; it evaluates the
/// declared falsifier against the declared rule: `1 != 0` is true, so the falsifier does not falsify, the rule cannot
/// fail, and the metric is refused. The boot-order golden trial refuses K's three failure values instead: 0, 1 and the
/// pre-seeded 0x20 (`ngfxe_emu_instruments::trace::boot_order::K_REFUSED`).
const NONZERO_GUARD: Def = Def {
    name: "negative-timer-k-nonzero-guard",
    title: "the 'K must be non-zero' guard that the calibration routine's disassembly overturned",
    basis: "[C] the calibration routine's disassembly",
    unit: "",
    measure: Measure::Cli { published_by: "" },
    rule: "K must be non-zero",
    expr: "v != 0",
    params: &[],
    falsifiers: &[CaseDef {
        name: "all-zero MMIO model",
        value: Is(1),
        why: "[C] the routine's disassembly: an all-zero model falls through both calibration loops and stores K = \
              __rt_udiv(S,S) = 1.  If this rule were sound, this value would break it.",
    }],
    witnesses: &[CaseDef {
        name: "an in-band calibration result",
        value: Is(0x2A1),
        why: "an ordinary measurement must pass.",
    }],
};

/// `no-falsifier`: a reasonable rule with no declared falsifier, refused all the same, as an undeclared falsifier is
/// unproven.
const NO_FALSIFIER: Def = Def {
    name: "negative-no-falsifier",
    title: "a rule whose author never said what would break it",
    basis: "[C] the discipline: every published rule proved able to fail",
    unit: "",
    measure: Measure::Cli { published_by: "" },
    rule: "the decoded entry target must be 0x01090000",
    expr: "v == 0x01090000",
    params: &[],
    falsifiers: &[],
    witnesses: &[CaseDef {
        name: "the RH-20 entry point",
        value: Is(0x0109_0000),
        why: "[C] measured from dec_0408.bin.",
    }],
};

/// `tautology`: a rule true of every value, a run that measures nothing: it takes a real number, prints a real verdict
/// and rules out nothing.
const TAUTOLOGY: Def = Def {
    name: "negative-tautology",
    title: "a rule no value can break",
    basis: "[C] the discipline: every published rule proved able to fail",
    unit: "",
    measure: Measure::Cli { published_by: "" },
    rule: "the boot produced a value",
    expr: "v == v or v != v",
    params: &[],
    falsifiers: &[CaseDef {
        name: "anything at all",
        value: Is(0),
        why: "no value can falsify a tautology, which is precisely what makes it useless.",
    }],
    witnesses: &[CaseDef {
        name: "anything at all",
        value: Is(1),
        why: "trivially satisfied, like everything else.",
    }],
};

/// `unsatisfiable`: the tautology's mirror. A rule no value satisfies always fails and distinguishes nothing; PASS must
/// be reachable, which the witness proves. Here the band's bounds are the wrong way round.
const UNSATISFIABLE: Def = Def {
    name: "negative-unsatisfiable",
    title: "a band whose bounds are the wrong way round",
    basis: "[C] the discipline: every published rule proved able to fail",
    unit: "",
    measure: Measure::Cli { published_by: "" },
    rule: "K must lie inside the band",
    expr: "k_lo <= v and v <= k_hi",
    params: &[("k_lo", 65535), ("k_hi", 2)],
    falsifiers: &[CaseDef {
        name: "the all-zero model",
        value: Is(1),
        why: "[C] the routine's disassembly: K = 1 must fail -- and it does, but so does everything else.",
    }],
    witnesses: &[CaseDef {
        name: "an in-band calibration result",
        value: Is(0x2A1),
        why: "this is the value that must PASS, and cannot.",
    }],
};
