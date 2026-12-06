// SPDX-License-Identifier: MPL-2.0

//! `--swi-log`: each SWI the core took and the `r0` its caller resumes with (the guest handler's answer), with its
//! semihosting reading. An observer: it reads the core between steps and guest memory through peeks, never the bus, so
//! it cannot perturb the machine.
//!
//! The node calls [`SwiLog::step`] at item 15, after the instruction, when the log is armed and the MCU clock runs,
//! before `--watch-pc`. Its lines go to stdout even under `--quiet`. Like `--watch`, it turns the plain steps off.
//!
//! Not state: the run holds it, started from the machine's SWI count, so a restored run logs only what it runs.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::{Diag, Stream};

use crate::observer::Lines;
use crate::panic::GuestPeek;

/// One SWI as the core recorded it on entry (a copy of `ngfxe-cpu-arm`'s `mgba::SwiEvent`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SwiEntry {
    /// 1-based: which SWI of the run.
    pub seq: u64,
    /// The SWI instruction's address.
    pub pc: u32,
    /// The immediate: 8 bits (Thumb) or 24 (ARM).
    pub imm: u32,
    /// `r0` at entry.
    pub r0: u32,
    /// `r1` at entry.
    pub r1: u32,
    /// Where the caller resumes.
    pub ret: u32,
    /// The caller's CPSR mode.
    pub mode: u8,
    /// The caller ran Thumb.
    pub thumb: bool,
}

/// What the core looks like after the step's instruction (item 15), as the log reads it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SwiCore {
    /// SWIs taken so far.
    pub n_swi: u64,
    /// The last one's record.
    pub last: SwiEntry,
    /// The pc the next instruction executes at.
    pub exec_pc: u32,
    /// CPSR.
    pub cpsr: u32,
    /// The core runs Thumb.
    pub thumb: bool,
    /// `r0`.
    pub r0: u32,
}

/// The log: the SWI count seen, and the SWI whose caller's resume is awaited.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SwiLog {
    seen: u64,
    wait: bool,
    ev: SwiEntry,
    ev_step: u64,
}

impl SwiLog {
    /// A log starting from the machine's SWI count, taken before the first step or at a restore.
    #[must_use]
    pub const fn new(n_swi: u64) -> SwiLog {
        SwiLog {
            seen: n_swi,
            wait: false,
            ev: SwiEntry {
                seq: 0,
                pc: 0,
                imm: 0,
                r0: 0,
                r1: 0,
                ret: 0,
                mode: 0,
                thumb: false,
            },
            ev_step: 0,
        }
    }

    /// Item 15; `steps` is the context's count (the step's own, before item 16). A new SWI is recorded, and the
    /// previous one is reported if its caller never resumed. A caller resuming at its return address, in its mode and
    /// state, prints the SWI's line with the `r0` it resumes with.
    pub fn step(&mut self, out: &mut impl Lines, core: &SwiCore, steps: u64, peek: &dyn GuestPeek) {
        if core.n_swi != self.seen {
            if self.wait {
                out.line(Diag::Line {
                    stream: Stream::Stdout,
                    text: format!(
                        "swi       #{} at 0x{:08X}: the caller never resumed before the next SWI",
                        self.ev.seq, self.ev.pc
                    ),
                });
            }
            self.seen = core.n_swi;
            self.ev = core.last;
            self.ev_step = steps;
            self.wait = true;
        }
        if self.wait
            && core.exec_pc == self.ev.ret & !1
            && (core.cpsr & 0x1F) as u8 == self.ev.mode
            && core.thumb == self.ev.thumb
        {
            let e = &self.ev;
            out.line(Diag::Line {
                stream: Stream::Stdout,
                text: format!(
                    "swi       #{} step {}: SWI 0x{:X} ({}) at 0x{:08X}  r0=0x{:08X} r1=0x{:08X}{}  -> r0=0x{:08X} after {} \
                     step(s)",
                    e.seq,
                    self.ev_step,
                    e.imm,
                    if e.thumb { "Thumb" } else { "ARM" },
                    e.pc,
                    e.r0,
                    e.r1,
                    semihosting(peek, e),
                    core.r0,
                    steps.wrapping_sub(self.ev_step)
                ),
            });
            self.wait = false;
        }
    }
}

/// An SWI read as ARM semihosting (Thumb `SWI 0xAB`, ARM `SWI 0x123456`; `r0` the operation, `r1` its argument or a
/// parameter block's address, read with peeks), or empty. Cut at 95 characters.
#[must_use]
pub fn semihosting(peek: &dyn GuestPeek, e: &SwiEntry) -> String {
    let semi = (e.thumb && e.imm == 0xAB) || (!e.thumb && e.imm == 0x0012_3456);
    if !semi {
        return String::new();
    }
    let printable = |b: u8| if (0x20..0x7F).contains(&b) { char::from(b) } else { '.' };
    let (op, arg) = (e.r0, e.r1);
    let mut s = match op {
        0x03 => match peek.peek8(arg) {
            Some(b) => format!("  [SYS_WRITEC '{}' 0x{b:02X}]", printable(b)),
            None => String::from("  [SYS_WRITEC ?]"),
        },
        0x01 => {
            let mut blk = [0u8; 12];
            let ok = blk
                .iter_mut()
                .enumerate()
                .all(|(i, x)| peek.peek8(arg.wrapping_add(i as u32)).map(|b| *x = b).is_some());
            if ok {
                let np = u32::from_be_bytes([blk[0], blk[1], blk[2], blk[3]]);
                let md = u32::from_be_bytes([blk[4], blk[5], blk[6], blk[7]]);
                let mut name = String::new();
                // the name: at most 39 bytes, up to its NUL
                for n in 0..39u32 {
                    match peek.peek8(np.wrapping_add(n)) {
                        Some(b) if b != 0 => name.push(printable(b)),
                        _ => break,
                    }
                }
                format!("  [SYS_OPEN \"{name}\" mode {md}]")
            } else {
                String::from("  [SYS_OPEN ?]")
            }
        }
        0x18 => format!(
            "  [SYS_EXIT reason 0x{arg:X}{}]",
            match arg {
                0x0002_0026 => " ADP_Stopped_ApplicationExit",
                0x0002_0023 => " ADP_Stopped_RunTimeErrorUnknown",
                _ => "",
            }
        ),
        _ => format!("  [semihosting op 0x{op:02X}]"),
    };
    s.truncate(95);
    s
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    /// Memory at 0x100: a parameter block pointing at ":tt" at 0x200, mode 4; a newline at 0x300.
    struct Mem;

    impl GuestPeek for Mem {
        fn peek8(&self, addr: u32) -> Option<u8> {
            match addr {
                0x100..=0x10B => Some([0, 0, 2, 0, 0, 0, 0, 4, 0, 0, 0, 3][(addr - 0x100) as usize]),
                0x200..=0x203 => Some([b':', b't', b't', 0][(addr - 0x200) as usize]),
                0x300 => Some(0x0A),
                _ => None,
            }
        }
    }

    fn lines(v: &[Diag]) -> Vec<String> {
        v.iter()
            .map(|d| match d {
                Diag::Line { text, .. } => text.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_call_and_its_answer_as_the_log_prints_them() {
        let mut log = SwiLog::new(0);
        let mut out = Vec::new();
        let open = SwiEntry {
            seq: 1,
            pc: 0x013F_5D12,
            imm: 0xAB,
            r0: 1,
            r1: 0x100,
            ret: 0x013F_5D14,
            mode: 0x13,
            thumb: true,
        };
        // the SWI's step: taken, the vector next
        let mut c = SwiCore {
            n_swi: 1,
            last: open,
            exec_pc: 0x08,
            cpsr: 0x93,
            thumb: false,
            r0: 1,
        };
        log.step(&mut out, &c, 98_269, &Mem);
        assert!(out.is_empty());
        // the handler returns in ARM state: not the caller's resume
        c.exec_pc = 0x013F_5D14;
        log.step(&mut out, &c, 98_280, &Mem);
        assert!(out.is_empty(), "the caller ran Thumb");
        c.thumb = true;
        c.cpsr = 0x33;
        c.r0 = 0xFFFF_FFFF;
        log.step(&mut out, &c, 98_289, &Mem);
        assert_eq!(
            lines(&out),
            vec![
                "swi       #1 step 98269: SWI 0xAB (Thumb) at 0x013F5D12  r0=0x00000001 r1=0x00000100  [SYS_OPEN \":tt\" \
                 mode 4]  -> r0=0xFFFFFFFF after 20 step(s)"
            ]
        );
    }

    #[test]
    fn a_caller_that_never_resumes_is_reported_at_the_next_swi() {
        let mut log = SwiLog::new(4);
        let mut out = Vec::new();
        let e = |seq, r0, r1| SwiEntry {
            seq,
            pc: 0x0100_0000,
            imm: 0x0012_3456,
            r0,
            r1,
            ret: 0x0100_0004,
            mode: 0x10,
            thumb: false,
        };
        let c = |n, last| SwiCore {
            n_swi: n,
            last,
            exec_pc: 0x08,
            cpsr: 0x93,
            thumb: false,
            r0: 0,
        };
        log.step(&mut out, &c(5, e(5, 0x18, 0x0002_0026)), 10, &Mem);
        log.step(&mut out, &c(6, e(6, 3, 0x300)), 20, &Mem);
        assert_eq!(
            lines(&out),
            vec!["swi       #5 at 0x01000000: the caller never resumed before the next SWI"]
        );
        let exit = e(5, 0x18, 0x0002_0026);
        assert_eq!(
            semihosting(&Mem, &exit),
            "  [SYS_EXIT reason 0x20026 ADP_Stopped_ApplicationExit]"
        );
        assert_eq!(semihosting(&Mem, &e(6, 3, 0x300)), "  [SYS_WRITEC '.' 0x0A]");
        assert_eq!(semihosting(&Mem, &e(7, 3, 0x999)), "  [SYS_WRITEC ?]");
        assert_eq!(semihosting(&Mem, &e(8, 1, 0x999)), "  [SYS_OPEN ?]");
        assert_eq!(semihosting(&Mem, &e(9, 0x16, 0)), "  [semihosting op 0x16]");
        let mut other = e(10, 3, 0x300);
        other.imm = 0xAB;
        assert_eq!(semihosting(&Mem, &other), "", "an ARM SWI 0xAB is not semihosting");
    }
}
