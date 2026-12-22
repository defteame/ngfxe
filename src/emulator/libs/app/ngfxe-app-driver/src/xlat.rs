// SPDX-License-Identifier: MPL-2.0

//! The DSP's and MCU's translator inspectors: what a running phone's translators report of their work, read through the
//! session's `Inspect` seam (never a node's method): LLE mode's DSP translator profile and report, the MCU translator's
//! report and whether it is set. The phone keeps the profile and logs the reports; a probe folds them.

use ngfxe_emu_session::Session;
use ngfxe_emu_session::surface::{Inspection, names};

/// The running phone's DSP translator profile, when one is set: the first DSP slot's inspector of that name (a phone's
/// folder keeps one profile, [`ngfxe_app_shell::dsp::XLAT_PROFILE`]).
#[must_use]
pub(crate) fn xlat_profile(s: &Session) -> Option<Vec<u8>> {
    s.inspect_first(names::XLAT_PROFILE, |i| match i {
        Inspection::Bytes(b) => Some(b),
        _ => None,
    })
}

/// The running phone's DSP translators' reports (blocks entered, instructions run translated, blocks made, the warm
/// start: the process's work, never state), when one is set: every DSP slot's inspector of that name, one report after
/// another in the slots' order (a phone with two DSPs has two; the first's first line leads).
#[must_use]
pub(crate) fn xlat_report(s: &Session) -> Option<String> {
    let all: Vec<String> = s
        .inspect_all(names::XLAT_REPORT)
        .into_iter()
        .filter_map(|(_, i)| match i {
            Inspection::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    (!all.is_empty()).then(|| all.join("\n"))
}

/// The running phone's MCU translator's report (its runs and steps, the blocks made: the process's work, never state),
/// when one is set: the MCU slot's inspector of that name.
#[must_use]
pub(crate) fn mcu_xlat_report(s: &Session) -> Option<String> {
    text_of(s, names::MCU_XLAT_REPORT)
}

/// Whether the running phone's MCU code is translated: its MCU slot lists the translator's report while one is set (the
/// inspectors' names only; no report is made).
#[must_use]
pub(crate) fn mcu_xlat_set(s: &Session) -> bool {
    s.inspectors().iter().any(|i| i.info.name == names::MCU_XLAT_REPORT)
}

/// Why the host refused the running phone a translator, when it did.
#[must_use]
pub(crate) fn xlat_refused(s: &Session) -> Option<String> {
    text_of(s, names::XLAT_REFUSED)
}

/// The text of the first inspector named `name`, when one is set.
fn text_of(s: &Session, name: &str) -> Option<String> {
    s.inspect_first(name, |i| match i {
        Inspection::Text(t) => Some(t),
        _ => None,
    })
}
