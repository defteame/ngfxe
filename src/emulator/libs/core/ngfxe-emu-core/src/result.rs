// SPDX-License-Identifier: MPL-2.0

//! The return convention and the abort record, and the fault policy.

use alloc::format;
use alloc::string::String;
use core::fmt;

/// A fallible entry point's code, with the name a refusal prints (`ERR_FORMAT …`).
///
/// Typed errors carry one of these where the code and its name must be printed. Nothing stores a code's number; a
/// run's stops are the machine's own types.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum ResultCode {
    /// Success.
    Ok,
    /// A bad argument.
    ErrInval,
    /// Out of memory, or a fixed table is full.
    ErrNomem,
    /// A host I/O failure.
    ErrIo,
    /// A data file did not parse.
    ErrFormat,
    /// A hash, profile or version refused to match.
    ErrMismatch,
    /// Not supported.
    ErrUnsupported,
    /// Called in a state where it is not legal.
    ErrState,
}

impl ResultCode {
    /// The code's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ResultCode::Ok => "OK",
            ResultCode::ErrInval => "ERR_INVAL",
            ResultCode::ErrNomem => "ERR_NOMEM",
            ResultCode::ErrIo => "ERR_IO",
            ResultCode::ErrFormat => "ERR_FORMAT",
            ResultCode::ErrMismatch => "ERR_MISMATCH",
            ResultCode::ErrUnsupported => "ERR_UNSUPPORTED",
            ResultCode::ErrState => "ERR_STATE",
        }
    }
}

impl fmt::Display for ResultCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A recorded abort of a load or a store: the bus or a register table fills it in and latches it; the processor
/// consumes it at the next instruction boundary. The first abort wins ([`crate::Effects::abort`]).
///
/// `bus` distinguishes "the silicon aborts it" (the CPU takes a data abort into the guest's vector; that an undecoded
/// address aborts at all is **\[S\]**, `docs/reference/known-limitations.md#the-table`) from the model's own stops (the
/// ABORT fault policy, a register contract), which end the run instead. `unmodelled` distinguishes "we have not
/// modelled this" from "the guest did something wrong".
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Abort {
    /// The address (a device offset for a register-table abort).
    pub addr: u32,
    /// The accessor's program counter.
    pub pc: u32,
    /// The accessor's link register.
    pub lr: u32,
    /// 1, 2 or 4.
    pub size: u8,
    /// A write.
    pub is_write: bool,
    /// Decoded, but no model answered.
    pub unmodelled: bool,
    /// The bus aborted it, as the silicon would.
    pub bus: bool,
    /// The region's or device's name; for a bus abort, the source as the part names it.
    pub region: &'static str,
}

impl Abort {
    /// The line a node's run ends with when this abort is the model's own stop, at step `steps`: what was accessed,
    /// from where, and in which region (`?` when it has no name).
    #[must_use]
    pub fn stop_line(&self, steps: u64) -> String {
        format!(
            "abort     step {}, {} 0x{:08X} at pc 0x{:08X}{} -- a stop of the model's own ({}), not an abort of the part's: \
             the run ends",
            steps,
            if self.is_write { "write" } else { "read" },
            self.addr,
            self.pc,
            if self.unmodelled { "  [UNMODELLED]" } else { "" },
            if self.region.is_empty() { "?" } else { self.region }
        )
    }
}

/// Where an unmodelled access goes. The discriminants are fixed: the policy is a build fact of the `ctx` section.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum FaultPolicy {
    /// Unknowns are loud: a model stop (the default).
    #[default]
    Abort = 0,
    /// Read zero, drop writes (the runner's policy).
    Zero = 1,
    /// Read all ones at the access width.
    Ones = 2,
    /// Stop in the debugger.
    Break = 3,
}

impl FaultPolicy {
    /// What an unmodelled access of `size` bytes yields under this policy.
    #[must_use]
    pub const fn value(self, size: u8) -> u32 {
        match self {
            FaultPolicy::Ones => {
                if size >= 4 {
                    0xFFFF_FFFF
                } else if size == 2 {
                    0xFFFF
                } else {
                    0xFF
                }
            }
            FaultPolicy::Zero | FaultPolicy::Abort | FaultPolicy::Break => 0,
        }
    }

    /// The policy with discriminant `v`.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<FaultPolicy> {
        match v {
            0 => Some(FaultPolicy::Abort),
            1 => Some(FaultPolicy::Zero),
            2 => Some(FaultPolicy::Ones),
            3 => Some(FaultPolicy::Break),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_recorded_ones() {
        assert_eq!(ResultCode::Ok.name(), "OK");
        assert_eq!(ResultCode::ErrState.name(), "ERR_STATE");
        assert_eq!(ResultCode::ErrFormat.name(), "ERR_FORMAT");
    }

    #[test]
    fn fault_values_are_width_correct() {
        assert_eq!(FaultPolicy::Ones.value(1), 0xFF);
        assert_eq!(FaultPolicy::Ones.value(2), 0xFFFF);
        assert_eq!(FaultPolicy::Ones.value(4), 0xFFFF_FFFF);
        assert_eq!(FaultPolicy::Ones.value(3), 0xFF, "anything but 2 and >=4 is a byte");
        assert_eq!(FaultPolicy::Zero.value(4), 0);
        assert_eq!(FaultPolicy::Abort.value(2), 0);
        assert_eq!(FaultPolicy::from_u32(1), Some(FaultPolicy::Zero));
        assert_eq!(FaultPolicy::from_u32(4), None);
    }

    #[test]
    fn a_stop_line_names_the_access_and_its_region() {
        let a = Abort {
            addr: 0x0C00_1234,
            pc: 0x0020_0010,
            is_write: true,
            unmodelled: true,
            region: "scratch",
            ..Abort::default()
        };
        assert_eq!(
            a.stop_line(7),
            "abort     step 7, write 0x0C001234 at pc 0x00200010  [UNMODELLED] -- a stop of the model's own (scratch), \
             not an abort of the part's: the run ends"
        );
        let r = Abort {
            is_write: false,
            unmodelled: false,
            region: "",
            ..a
        };
        assert_eq!(
            r.stop_line(0),
            "abort     step 0, read 0x0C001234 at pc 0x00200010 -- a stop of the model's own (?), not an abort of the \
             part's: the run ends"
        );
    }
}
