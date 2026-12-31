// SPDX-License-Identifier: MPL-2.0

//! Diagnostics as data: the core's stderr lines as values whose [`Display`](core::fmt::Display) is the exact line, so
//! `ngfxe run` prints them unchanged and a frontend renders them as it likes. Libraries never print: printing belongs
//! to the host.
//!
//! The core's lines are `INVARIANT …`, `[reg] …` and `[L1c] …`, all on stderr. A model's own lines (what it prints with
//! `printf` or `fprintf` from an access or a tick: the scratch announcer, OSMO, the UEM's power lines) are
//! [`Diag::Line`], verbatim, on their stream.

use alloc::string::String;
use core::fmt;

/// The process stream a model's line goes to.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Stream {
    /// `stdout` (`printf`).
    Stdout,
    /// `stderr` (`fprintf(stderr, …)`).
    Stderr,
}

/// A diagnostic a model or the core raised. Its text is the printed line without the trailing newline.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Diag {
    /// A broken invariant of the machine's own rules: printed the first eight times, counted always. Stamped with
    /// the machine's name and step when drained ([`DiagEvent`]).
    Invariant {
        /// What broke.
        what: &'static str,
    },
    /// An access to a hole the block map declares reserved; `write` holds the written value.
    RegReserved {
        /// The device's name.
        dev: &'static str,
        /// The device offset.
        off: u32,
        /// The written value, or `None` for a read.
        write: Option<u32>,
        /// The accessor's program counter.
        pc: u32,
    },
    /// A read of a declared write-only register.
    RegWriteOnlyRead {
        /// The device's name.
        dev: &'static str,
        /// The register's name.
        reg: &'static str,
        /// The device offset.
        off: u32,
        /// The accessor's program counter.
        pc: u32,
    },
    /// A write to a declared read-only register.
    RegReadOnlyWrite {
        /// The device's name.
        dev: &'static str,
        /// The register's name.
        reg: &'static str,
        /// The device offset.
        off: u32,
        /// The written value.
        value: u32,
        /// The accessor's program counter.
        pc: u32,
    },
    /// An L1c contract violation: a write with bits outside the register's legal mask.
    Contract {
        /// The device's name.
        dev: &'static str,
        /// The register's name.
        reg: &'static str,
        /// The device offset.
        off: u32,
        /// The written value.
        value: u32,
        /// The declared legal mask.
        legal_mask: u32,
        /// The accessor's program counter.
        pc: u32,
    },
    /// A line a model prints at its position, verbatim, without the trailing newline.
    Line {
        /// The stream it goes to.
        stream: Stream,
        /// The text.
        text: String,
    },
    /// A failure worth rewinding from, at its position among the lines (in the step: item 12's assert or unplanned
    /// reset, item 14's abort). Not a printed line: the runner's rewind ring writes its oldest capture and prints its
    /// own lines. A node raises it only while a ring is armed.
    Rewind {
        /// What failed (`assert hw.c:432`, the firmware's module and line; `reset 0x0E UNDEF_ABORT`, `data abort`,
        /// `prefetch abort`).
        what: String,
        /// The step it failed at (the context's step count, or the abort's step); a drained event's step is the
        /// drain's.
        step: u64,
        /// The firmware reset the phone by itself, for a reason of its own: no assert and no abort.
        reset: bool,
        /// The run goes on where it would have ended: the phone restarts by its own reset
        /// ([`Switch::Restarts`](crate::surface::Switch::Restarts)).
        restarts: bool,
    },
}

/// A drained diagnostic with the machine's name and the step count printed beside it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DiagEvent {
    /// The machine's name.
    pub machine: &'static str,
    /// The step count when it was raised.
    pub step: u64,
    /// The diagnostic.
    pub diag: Diag,
}

impl fmt::Display for DiagEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.diag {
            Diag::Invariant { what } => write!(f, "INVARIANT {}: {} (step {})", self.machine, what, self.step),
            _ => write!(f, "{}", self.diag),
        }
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Diag::Line { ref text, .. } => f.write_str(text),
            Diag::Rewind { ref what, step, .. } => write!(f, "rewind trigger: {what} at step {step}"),
            Diag::Invariant { what } => write!(f, "INVARIANT machine: {what} (step ?)"),
            Diag::RegReserved {
                dev,
                off,
                write: Some(v),
                pc,
            } => write!(
                f,
                "[reg] {dev} +0x{off:03X}: WROTE 0x{v:08X} into a hole the block map declares RESERVED (pc=0x{pc:08X})"
            ),
            Diag::RegReserved {
                dev,
                off,
                write: None,
                pc,
            } => {
                write!(
                    f,
                    "[reg] {dev} +0x{off:03X}: READ a hole the block map declares RESERVED (pc=0x{pc:08X})"
                )
            }
            Diag::RegWriteOnlyRead { dev, reg, off, pc } => {
                write!(
                    f,
                    "[reg] {dev}.{reg} (+0x{off:03X}): read of a write-only register (pc=0x{pc:08X})"
                )
            }
            Diag::RegReadOnlyWrite {
                dev,
                reg,
                off,
                value,
                pc,
            } => write!(
                f,
                "[reg] {dev}.{reg} (+0x{off:03X}): wrote 0x{value:08X} to a read-only register (pc=0x{pc:08X})"
            ),
            Diag::Contract {
                dev,
                reg,
                off,
                value,
                legal_mask,
                pc,
            } => write!(
                f,
                "[L1c] {dev}.{reg} (+0x{off:03X}): wrote 0x{value:08X}, bits 0x{:08X} are outside the declared \
                 contract 0x{legal_mask:08X}  (pc=0x{pc:08X})",
                value & !legal_mask
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn lines_are_the_recorded_ones() {
        let ev = |diag| DiagEvent {
            machine: "regfile",
            step: 42,
            diag,
        };
        assert_eq!(
            format!(
                "{}",
                ev(Diag::Invariant {
                    what: "nested device read -- a model re-entered the bus"
                })
            ),
            "INVARIANT regfile: nested device read -- a model re-entered the bus (step 42)"
        );
        assert_eq!(
            format!(
                "{}",
                ev(Diag::RegReserved {
                    dev: "fake",
                    off: 2,
                    write: Some(0x1234),
                    pc: 0x0109_0000
                })
            ),
            "[reg] fake +0x002: WROTE 0x00001234 into a hole the block map declares RESERVED (pc=0x01090000)"
        );
        assert_eq!(
            format!(
                "{}",
                ev(Diag::RegReserved {
                    dev: "fake",
                    off: 0x1A2,
                    write: None,
                    pc: 0
                })
            ),
            "[reg] fake +0x1A2: READ a hole the block map declares RESERVED (pc=0x00000000)"
        );
        assert_eq!(
            format!(
                "{}",
                ev(Diag::RegWriteOnlyRead {
                    dev: "fake",
                    reg: "FAKEDLR",
                    off: 0x20,
                    pc: 0x0134_B402
                })
            ),
            "[reg] fake.FAKEDLR (+0x020): read of a write-only register (pc=0x0134B402)"
        );
        assert_eq!(
            format!(
                "{}",
                ev(Diag::RegReadOnlyWrite {
                    dev: "fake",
                    reg: "FAKESTATUS",
                    off: 4,
                    value: 0x1234,
                    pc: 0x0109_0000
                })
            ),
            "[reg] fake.FAKESTATUS (+0x004): wrote 0x00001234 to a read-only register (pc=0x01090000)"
        );
        assert_eq!(
            format!(
                "{}",
                ev(Diag::Contract {
                    dev: "fake",
                    reg: "FAKECTRL",
                    off: 0,
                    value: 0xFF00,
                    legal_mask: 0x00FF,
                    pc: 0x0109_0000
                })
            ),
            "[L1c] fake.FAKECTRL (+0x000): wrote 0x0000FF00, bits 0x0000FF00 are outside the declared contract \
             0x000000FF  (pc=0x01090000)"
        );
    }
}
