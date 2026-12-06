// SPDX-License-Identifier: MPL-2.0

//! The reset latch: CTSIARR's write decode, the request it latches and the reason the request is tagged with.
//!
//! The firmware \[C: the two RH-20 builds, disassembled\]: `hw_reset_generate` saves its reason byte, polls STI+0x0000
//! bit 8 at most 0x400 times (1025 loop heads, 1024 reads: the test is on the pre-decrement counter), then stores 8
//! (reason 0x0C) or 4 (any other) to CTSIARR and branches to itself.
//!
//! A register write may not reset the machine: the decode latches a request ([`ResetLatch::arr_write`], through the
//! CTSI's [`ResetPathPort`]), and the machine takes it at the next instruction boundary ([`ResetLatch::take`]). The
//! panic harness notes the reason byte it intercepted ([`ResetLatch::note_reason`]); a request takes and clears it.
//!
//! On the UPP the latch saves with the STI window in `upp.resetpath` ([`crate::resetpath`]). On TIKU, whose STI lies
//! elsewhere and whose latch sits behind the CTSI's port \[C:fw\], it is a block with its own section, [`SECTION`].

use ngfxe_emu_state::Visit;

use crate::ctsi::ResetPathPort;

/// The halfword stored for every reason but one \[C\].
pub const CODE_COMMON: u16 = 0x0004;
/// The halfword stored for reason 0x0C alone \[C\].
pub const CODE_ALT: u16 = 0x0008;
/// The reason the firmware singles out (`cmp r0,#0xc`) \[C\]: the MTC's restart into a saved mode.
pub const REASON_ALT: u32 = 0x0C;

/// Which halfword `hw_reset_generate` stores for a reason: only the low byte is compared (`ldrb r0,[sp,#3]`).
#[must_use]
pub const fn code_for_reason(reason: u32) -> u16 {
    if reason & 0xFF == REASON_ALT {
        CODE_ALT
    } else {
        CODE_COMMON
    }
}

/// Whether a CTSIARR value is a reset request: exactly 4 or 8 (a decode that masked would take 0x0204).
#[must_use]
pub const fn is_code(v: u32) -> bool {
    matches!(v & 0xFFFF, 0x0004 | 0x0008)
}

/// The code's name for a log line.
#[must_use]
pub const fn code_str(code: u16) -> &'static str {
    match code {
        CODE_COMMON => "CTSIARR=4",
        CODE_ALT => "CTSIARR=8",
        _ => "CTSIARR=?",
    }
}

/// One latched reset request.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
#[schema(prefix = "p->last.")]
pub struct ResetEvent {
    /// The halfword written: 4 or 8.
    #[state]
    pub code: u16,
    /// The reason byte, meaningful only when `reason_known`.
    #[state]
    pub reason: u32,
    /// The panic harness noted the reason.
    #[state]
    pub reason_known: bool,
    /// The storing instruction's pc (the access's).
    #[state]
    pub pc: u32,
    /// 1 for the run's first reset, then 2, 3, …
    #[state]
    pub seq: u64,
}

/// The latch. Its fields are TIKU's section, in order; the UPP's section interleaves them with the STI window's
/// ([`crate::resetpath::ResetPath`]).
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "l->")]
pub struct ResetLatch {
    /// A request latched and not yet taken.
    #[state]
    pub pending: bool,
    /// The last request (valid once `n_reset > 0`; survives [`ResetLatch::take`]).
    #[state]
    pub last: ResetEvent,
    /// The reason the panic harness last noted.
    #[state]
    pub noted_reason: u32,
    /// Whether the noted reason is unconsumed.
    #[state]
    pub noted_valid: bool,
    /// CTSIARR writes of 4 or 8.
    #[state]
    pub n_reset: u64,
    /// CTSIARR writes that were neither.
    #[state]
    pub n_arr_other: u64,
    /// Reasons noted.
    #[state]
    pub n_reason_notes: u64,
    /// Requests with no reason noted.
    #[state]
    pub n_reset_without_reason: u64,
    /// Requests whose code contradicts the noted reason (a model bug, never the guest's).
    #[state]
    pub n_reason_mismatch: u64,
    /// Requests the machine took.
    #[state]
    pub n_taken: u64,
}

/// TIKU's latch section's version.
pub const STATE_VERSION: u32 = 1;
/// TIKU's latch section leaf (`tiku.resetlatch` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("resetlatch", STATE_VERSION);

impl Default for ResetLatch {
    fn default() -> Self {
        ResetLatch::new()
    }
}

impl ResetLatch {
    /// The latch at power-on: no request, no reason, nothing counted.
    #[must_use]
    pub const fn new() -> ResetLatch {
        ResetLatch {
            pending: false,
            last: ResetEvent {
                code: 0,
                reason: 0,
                reason_known: false,
                pc: 0,
                seq: 0,
            },
            noted_reason: 0,
            noted_valid: false,
            n_reset: 0,
            n_arr_other: 0,
            n_reason_notes: 0,
            n_reset_without_reason: 0,
            n_reason_mismatch: 0,
            n_taken: 0,
        }
    }

    /// The panic harness intercepted `hw_reset_generate(reason)`: the low byte, until a request takes it.
    pub fn note_reason(&mut self, reason: u32) {
        self.n_reason_notes = self.n_reason_notes.wrapping_add(1);
        self.noted_reason = reason & 0xFF;
        self.noted_valid = true;
    }

    /// Decodes a CTSIARR store: 4 or 8 latches a request tagged with the noted reason (a missing or contradicting
    /// reason is counted); anything else is counted and ignored.
    pub fn arr_write(&mut self, pc: u32, v: u32) {
        let code = (v & 0xFFFF) as u16;
        if !is_code(u32::from(code)) {
            self.n_arr_other = self.n_arr_other.wrapping_add(1);
            return;
        }
        self.n_reset = self.n_reset.wrapping_add(1);
        self.last = ResetEvent {
            code,
            reason: if self.noted_valid { self.noted_reason } else { 0 },
            reason_known: self.noted_valid,
            pc,
            seq: self.n_reset,
        };
        if !self.noted_valid {
            self.n_reset_without_reason = self.n_reset_without_reason.wrapping_add(1);
        } else if code_for_reason(self.noted_reason) != code {
            self.n_reason_mismatch = self.n_reason_mismatch.wrapping_add(1);
        }
        self.pending = true;
    }

    /// The latched request, consumed with its reason; `None` when none is pending.
    #[must_use = "a request taken and dropped is a reset lost"]
    pub fn take(&mut self) -> Option<ResetEvent> {
        if !self.pending {
            return None;
        }
        self.pending = false;
        self.noted_valid = false;
        self.n_taken = self.n_taken.wrapping_add(1);
        Some(self.last)
    }

    /// The reset: voids an untaken request and the noted reason, and keeps the counts and the last request (the latch
    /// is reset by the resets it requests).
    pub const fn reset_state(&mut self) {
        self.pending = false;
        self.noted_valid = false;
    }
}

/// The CTSI's reset-path port: the node hands this block to the CTSI as it is.
impl ResetPathPort for ResetLatch {
    fn arr_write(&mut self, pc: u32, value: u32) {
        ResetLatch::arr_write(self, pc, value);
    }
}
