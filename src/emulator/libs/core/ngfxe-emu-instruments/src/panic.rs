// SPDX-License-Identifier: MPL-2.0

//! Panic-landmark interception. At the firmware's `assert_fail` or `hw_reset_generate` (landmarks resolved
//! structurally, never by address: [`crate::landmarks`]), the arguments are captured **before** the instruction, since
//! the sink clobbers them one instruction later. A planned reset (a mode change the firmware makes by resetting) lets
//! the run go on; an assert or any other reset halts it and triggers the rewind. In an app a phone whose assertion failed
//! goes on into its own reset instead, as a real one does ([`Restarts`]). The counts and the last event are
//! state (`panic` v1, [`Panic::visit`]); the landmarks and the halt policy are facts, and a landmark the snapshot holds
//! as unresolved is no reason to refuse it: the machine goes on with the one it has.
//!
//! # Where the node calls it (item 12)
//!
//! ```text
//! if panic.at(exec_pc) {                                  // cheap: two compares
//!     if let Some(hit) = panic.check(&regs, &peek, steps) {
//!         print hit.lines (stdout; not under --quiet)      // the report, then the planned-reset line
//!         if let Some(r) = hit.note_reason { reset path: note_reason(r) }
//!         if hit.rewind_what.is_some() and a ring runs { rewind_failure(what, steps) }
//!         if hit.halt { stop before the instruction }
//!     }
//! }
//! ```
//!
//! The plain batch stops before a landmark pc and the sleep skip does not skip one ([`Panic::at`]). Guest strings are
//! read with peeks (no device, no counter, no trace), so a diagnostic cannot perturb what it describes ([`GuestPeek`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{Visit, Visitor};

use crate::landmarks::Landmarks;

/// The `panic` section's version.
pub const STATE_VERSION: u32 = 1;
/// The interception's section: its leaf, which the node composes the name from.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("panic", STATE_VERSION);

/// The power-off routine's reset into CHARGING (one of the planned resets).
pub const HWRESET_POWER_OFF_CHARGER: u32 = 0x02;
/// The power-off routine's reset into ALARM.
pub const HWRESET_POWER_OFF_RTC: u32 = 0x15;
/// The MTC's restart into a saved mode.
pub const HWRESET_MTC_RESTART: u32 = 0x0C;

/// The reset a failed assertion ends in.
const ASSERTION_FAILED: u32 = 0x0D;

/// The name of a reset code (the five FTD reasons, the undefined-instruction handler's 0x0E, the three planned
/// resets), or `None`. The **whole** `u32` is matched.
#[must_use]
pub const fn ftd_reason_str(code: u32) -> Option<&'static str> {
    match code {
        0x04 => Some("SW_RESET"),
        0x06 => Some("STACK_OVERFLOW"),
        0x09 => Some("DSP_NO_RESPONSE"),
        ASSERTION_FAILED => Some("ASSERTION_FAILED"),
        0x18 => Some("DSP_STARTUP_FAILED"),
        0x0E => Some("UNDEF_ABORT (not an FTD code)"),
        HWRESET_POWER_OFF_CHARGER => Some("POWER_OFF_CHARGER_CONNECTED"),
        HWRESET_POWER_OFF_RTC => Some("POWER_OFF_RTC"),
        HWRESET_MTC_RESTART => Some("PRODUCTION_RESET (the MTC's restart into a saved mode)"),
        _ => None,
    }
}

/// Whether the firmware plans a reset with this reason, whoever asks for it. Only the **low byte** is matched, unlike [`ftd_reason_str`]; keep both as
/// they are.
#[must_use]
pub const fn reset_is_planned(reason: u32) -> bool {
    matches!(
        reason & 0xFF,
        HWRESET_POWER_OFF_CHARGER | HWRESET_POWER_OFF_RTC | HWRESET_MTC_RESTART
    )
}

/// Whether the reset at the landmark takes its reason from memory (`ldrb r0, [rn, #imm]` right before the `bl`): it was
/// asked for earlier, with the mode the phone is to come up in, and the boot takes that mode up. So the mode manager of
/// the 1100, the 1600 and the 2300 restarts the phone where the others' passes [`HWRESET_MTC_RESTART`]; the reason it
/// kept is 0x04 or 0x1F. A handler that found a fault passes its own reason, a constant [C:fw].
fn reason_was_kept(regs: &PanicRegs, peek: &dyn GuestPeek) -> bool {
    /// `ldrb r0, [rn, #imm]`, its register and offset left out.
    const LDRB_R0: u16 = 0x7800;
    const LDRB_R0_MASK: u16 = 0xF807;
    // a Thumb `bl` is four bytes, and bit 0 of the address it leaves in lr is set
    let before = (regs.lr & !1).wrapping_sub(6);
    regs.lr & 1 == 1
        && peek
            .peek8(before)
            .zip(peek.peek8(before.wrapping_add(1)))
            .is_some_and(|(hi, lo)| u16::from_be_bytes([hi, lo]) & LDRB_R0_MASK == LDRB_R0)
}

/// What was intercepted (stored as a `u32`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u32)]
pub enum PanicKind {
    /// Nothing.
    #[default]
    None = 0,
    /// `assert_fail(expr, file, line)`.
    Assert = 1,
    /// `hw_reset_generate(reason)`.
    Reset = 2,
}

/// The registers at the landmark, before the instruction, as the node reads them from its core.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PanicRegs {
    /// The exec pc (the instruction about to run).
    pub pc: u32,
    /// `r0`: the expression (assert) or the reason (reset).
    pub r0: u32,
    /// `r1`: the file (assert).
    pub r1: u32,
    /// `r2`: the line (assert).
    pub r2: u32,
    /// `r13`.
    pub sp: u32,
    /// `r14`.
    pub lr: u32,
    /// CPSR.
    pub cpsr: u32,
}

/// Guest memory as a debugger reads it: side-effect free, never a device, never counted.
pub trait GuestPeek {
    /// The byte at `addr`, or `None` when nothing backs it.
    fn peek8(&self, addr: u32) -> Option<u8>;
}

impl<D, O> GuestPeek for ngfxe_emu_bus::Bus<'_, D, O>
where
    D: ngfxe_emu_bus::DeviceSet + ?Sized,
    O: ngfxe_emu_bus::BusObserver + ?Sized,
{
    fn peek8(&self, addr: u32) -> Option<u8> {
        let mut b = [0u8];
        ngfxe_emu_bus::Bus::peek(self, addr, &mut b).then_some(b[0])
    }
}

/// What was captured at the sink.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PanicInfo {
    /// The kind, as a `u32` (a snapshot may carry any value; the load checks only its width).
    pub kind: u32,
    /// The landmark's pc.
    pub pc: u32,
    /// `lr`.
    pub lr: u32,
    /// CPSR.
    pub cpsr: u32,
    /// `sp`.
    pub sp: u32,
    /// `r0`.
    pub r0: u32,
    /// `r1`.
    pub r1: u32,
    /// `r2`.
    pub r2: u32,
    /// The step count.
    pub step: u64,
    /// Reset: the reason (`r0`).
    pub reason: u32,
    /// Assert: the file, read from guest flash (a C string in a fixed buffer, NUL-padded).
    pub file: [u8; 64],
    /// Assert: the expression.
    pub expr: [u8; 128],
    /// Assert: the line (`r2`).
    pub line: u32,
}

impl Default for PanicInfo {
    fn default() -> Self {
        PanicInfo {
            kind: 0,
            pc: 0,
            lr: 0,
            cpsr: 0,
            sp: 0,
            r0: 0,
            r1: 0,
            r2: 0,
            step: 0,
            reason: 0,
            file: [0; 64],
            expr: [0; 128],
            line: 0,
        }
    }
}

/// A C string in a fixed buffer, up to its NUL.
fn cstr(b: &[u8]) -> &str {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    // only printable ASCII or '?' is ever stored (guest_str), so this is always UTF-8; a loaded snapshot's bytes may
    // not be, and then print as `?`
    core::str::from_utf8(&b[..n]).unwrap_or("?")
}

impl PanicInfo {
    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> PanicKind {
        match self.kind {
            0 => PanicKind::None,
            1 => PanicKind::Assert,
            _ => PanicKind::Reset,
        }
    }

    /// The file, as the report prints it.
    #[must_use]
    pub fn file(&self) -> &str {
        cstr(&self.file)
    }

    /// The expression, as the report prints it.
    #[must_use]
    pub fn expr(&self) -> &str {
        cstr(&self.expr)
    }
}

/// Reads a NUL-terminated guest string through the peek into `out`: printable ASCII kept, anything else `?`, at most
/// `out.len() - 1` characters, NUL-padded.
fn guest_str(peek: &dyn GuestPeek, addr: u32, out: &mut [u8]) {
    out.fill(0);
    if addr == 0 || out.is_empty() {
        return;
    }
    let cap = out.len();
    for (i, o) in out[..cap - 1].iter_mut().enumerate() {
        match peek.peek8(addr.wrapping_add(i as u32)) {
            None | Some(0) => break,
            Some(c) => *o = if (0x20..0x7F).contains(&c) { c } else { b'?' },
        }
    }
}

/// An interception and what the runner does with it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PanicHit {
    /// What was caught.
    pub kind: PanicKind,
    /// Stdout lines (not under `--quiet`): the report ([`Panic::report`]), then, for a planned reset, a line saying the
    /// machine performs it.
    pub lines: Vec<String>,
    /// A reset's reason: the node hands it to the reset path.
    pub note_reason: Option<u32>,
    /// A reset the firmware plans: the machine performs it and the run goes on.
    pub planned: bool,
    /// The rewind's trigger text when the ring runs (`assert FILE:LINE`, `reset 0xRR NAME`); `None` for a planned
    /// reset, and for the one a phone restarts by.
    pub rewind_what: Option<String>,
    /// The run halts here, before the instruction: an assert, or an unplanned reset.
    pub halt: bool,
    /// A failed assertion after which the run goes on into the software's own reset ([`Restarts`]).
    pub restarts: bool,
}

/// How a phone whose software stops itself restarts: a failed assertion ends in the software's own reset, and the phone
/// boots again. A run halts at the assertion, so that no fault is passed over; an app lets the phone go on. A phone that
/// stops again and again without getting going halts there too: at the assertion after [`Restarts::MOST`] restarts, each
/// less than [`Restarts::RUNS_ON_S`] after the one before.
///
/// Not state: the count starts anew with a snapshot loaded, for a session played again as for the one that was logged.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Restarts {
    /// The steps after which a phone that restarted counts as running; 0: a failed assertion halts the run.
    runs_on: u64,
    /// The restarts so far, each soon after the one before.
    in_a_row: u32,
    /// The step of the last one.
    last: u64,
}

impl Restarts {
    /// The restarts in a row that a phone is given. A start that fails by its timing alone, as one with settings of an
    /// unlucky length does, succeeds at the first: the boot after a reset has another timing.
    pub const MOST: u32 = 3;
    /// How long a phone runs, in seconds of its own time, until its restarts are forgotten: past the end of every start,
    /// and past the 100 s at which the software of some phones resets a second time.
    pub const RUNS_ON_S: u64 = 300;

    /// Restarts on a machine of `hz` steps a second.
    #[must_use]
    pub const fn at(hz: u64) -> Restarts {
        Restarts {
            runs_on: hz.saturating_mul(Self::RUNS_ON_S),
            in_a_row: 0,
            last: 0,
        }
    }

    /// Another state was loaded: the restarts before it are another phone's.
    pub const fn forget(&mut self) {
        (self.in_a_row, self.last) = (0, 0);
    }

    /// Whether the phone whose assertion failed at `step` goes on into its reset, counted if so.
    fn again(&mut self, step: u64) -> bool {
        if self.runs_on == 0 {
            return false;
        }
        if step.saturating_sub(self.last) >= self.runs_on {
            self.in_a_row = 0;
        }
        if self.in_a_row == Self::MOST {
            return false;
        }
        (self.in_a_row, self.last) = (self.in_a_row + 1, step);
        true
    }
}

/// The interception.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Panic {
    /// The assert landmark (even); 0 = unresolved, interception off for it.
    pub assert_va: u32,
    /// The reset landmark (even); 0 = unresolved.
    pub reset_va: u32,
    /// An assert halts the run (the default; no flag changes it).
    pub halt_on_assert: bool,
    /// An unplanned reset halts the run (the default; no flag changes it).
    pub halt_on_reset: bool,
    /// Asserts caught.
    pub n_assert: u64,
    /// Resets caught.
    pub n_reset: u64,
    /// The last event.
    pub last: PanicInfo,
    /// Whether, and how often, a phone whose assertion failed restarts. Neither state nor a fact.
    pub restarts: Restarts,
}

impl Default for Panic {
    fn default() -> Self {
        Panic::bind(0, 0)
    }
}

impl Panic {
    /// Binds explicitly: a Thumb landmark's bit 0 is dropped; both halt policies on.
    #[must_use]
    pub fn bind(assert_va: u32, reset_va: u32) -> Panic {
        Panic {
            assert_va: assert_va & !1,
            reset_va: reset_va & !1,
            halt_on_assert: true,
            halt_on_reset: true,
            n_assert: 0,
            n_reset: 0,
            last: PanicInfo::default(),
            restarts: Restarts::default(),
        }
    }

    /// Binds to what the signature resolver found: `assert_fail` and `hw_reset_generate`, 0 for either that did not
    /// resolve; unbound without landmarks.
    #[must_use]
    pub fn from_landmarks(l: Option<&Landmarks>) -> Panic {
        match l {
            None => Panic::bind(0, 0),
            Some(l) => Panic::bind(
                l.value("assert_fail").unwrap_or(0),
                l.value("hw_reset_generate").unwrap_or(0),
            ),
        }
    }

    /// Whether [`Panic::check`] would intercept an instruction at `pc`; side-effect free.
    #[inline]
    #[must_use]
    pub const fn at(&self, pc: u32) -> bool {
        (self.assert_va != 0 && pc == self.assert_va) || (self.reset_va != 0 && pc == self.reset_va)
    }

    /// Captures the event at a landmark and returns what the runner does with it; `None` off a landmark. Strings are
    /// read through `peek`.
    pub fn check(&mut self, regs: &PanicRegs, peek: &dyn GuestPeek, step: u64) -> Option<PanicHit> {
        let pc = regs.pc;
        let kind = if self.assert_va != 0 && pc == self.assert_va {
            PanicKind::Assert
        } else if self.reset_va != 0 && pc == self.reset_va {
            PanicKind::Reset
        } else {
            return None;
        };
        let mut info = PanicInfo {
            kind: kind as u32,
            pc,
            step,
            lr: regs.lr,
            sp: regs.sp,
            cpsr: regs.cpsr,
            r0: regs.r0,
            r1: regs.r1,
            r2: regs.r2,
            ..PanicInfo::default()
        };
        if kind == PanicKind::Assert {
            self.n_assert = self.n_assert.wrapping_add(1);
            guest_str(peek, info.r0, &mut info.expr);
            guest_str(peek, info.r1, &mut info.file);
            info.line = info.r2;
        } else {
            self.n_reset = self.n_reset.wrapping_add(1);
            info.reason = info.r0;
        }
        let before = core::mem::replace(&mut self.last, info).kind();

        let mut lines = self.report();
        let reset = kind == PanicKind::Reset;
        let planned = reset && (reset_is_planned(self.last.reason) || reason_was_kept(regs, peek));
        // the reset an assertion ended in after which the run went on: one event with it, already told
        let ends = reset && before == PanicKind::Assert && self.restarts.runs_on != 0;
        // some software's assertions are caught at that reset alone, its handler not known
        let failed = !reset || (self.last.reason == ASSERTION_FAILED && !planned);
        let restarts = !ends && failed && self.restarts.again(step);
        if restarts {
            lines.push(format!(
                "         the phone restarts by its own reset, as a real one does: {} of at most {} in a row",
                self.restarts.in_a_row,
                Restarts::MOST
            ));
        } else if failed && !ends && self.restarts.runs_on != 0 {
            lines.push(format!(
                "         {} restarts, none of which ran for {} s: the run ends here",
                Restarts::MOST,
                Restarts::RUNS_ON_S
            ));
        }
        if planned {
            lines.push(String::from(
                "         a planned reset (a mode change the firmware makes by resetting): the machine performs it and \
                 the run goes on",
            ));
        }
        let rewind_what = (!planned && !ends).then(|| {
            if kind == PanicKind::Assert {
                format!("assert {}:{}", self.last.file(), self.last.line)
            } else {
                let nm = ftd_reason_str(self.last.reason);
                format!(
                    "reset 0x{:02X}{}{}",
                    self.last.reason,
                    if nm.is_some() { " " } else { "" },
                    nm.unwrap_or("")
                )
            }
        });
        let halts = (kind == PanicKind::Assert && self.halt_on_assert) || (reset && self.halt_on_reset && !planned);
        Some(PanicHit {
            kind,
            lines,
            note_reason: reset.then_some(self.last.reason),
            planned,
            rewind_what,
            halt: halts && !restarts && !ends,
            restarts,
        })
    }

    /// The report, one line per element: interception disabled, nothing caught, or the last event (its headline, then
    /// the registers).
    #[must_use]
    pub fn report(&self) -> Vec<String> {
        if self.assert_va == 0 && self.reset_va == 0 {
            return alloc::vec![String::from(
                "panic: interception DISABLED -- neither assert_fail nor hw_reset_generate resolved from signatures"
            )];
        }
        let i = &self.last;
        if i.kind() == PanicKind::None {
            return alloc::vec![format!(
                "panic: none  (watching assert_fail=0x{:08X} reset=0x{:08X})",
                self.assert_va, self.reset_va
            )];
        }
        let head = if i.kind() == PanicKind::Assert {
            let file = i.file();
            let expr = i.expr();
            format!(
                "ASSERT   {}:{}: {}",
                if file.is_empty() { "(file?)" } else { file },
                i.line,
                if expr.is_empty() { "(expr?)" } else { expr }
            )
        } else {
            match ftd_reason_str(i.reason) {
                Some(nm) => format!("RESET    reason 0x{:02X} {nm}", i.reason),
                None => format!("RESET    reason 0x{:02X} (not in the FTD table)", i.reason),
            }
        };
        alloc::vec![
            head,
            format!(
                "         step {}  pc 0x{:08X}  lr 0x{:08X}  sp 0x{:08X}  cpsr 0x{:08X}",
                i.step, i.pc, i.lr, i.sp, i.cpsr
            ),
            format!("         r0 0x{:08X}  r1 0x{:08X}  r2 0x{:08X}", i.r0, i.r1, i.r2),
        ]
    }
}

impl Visit for Panic {
    /// The `panic` section, v1.
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("p->assert_va");
        v.fact_if_known(u64::from(self.assert_va), "the assert landmark (--signatures)");
        v.field("p->reset_va");
        v.fact_if_known(u64::from(self.reset_va), "the reset landmark (--signatures)");
        v.field("p->halt_on_assert");
        v.fact(u64::from(self.halt_on_assert), "whether an assert halts the run");
        v.field("p->halt_on_reset");
        v.fact(u64::from(self.halt_on_reset), "whether a reset halts the run");
        v.field("p->n_assert");
        v.u64(&mut self.n_assert);
        v.field("p->n_reset");
        v.u64(&mut self.n_reset);
        let l = &mut self.last;
        v.field("l->kind");
        v.enum_bits(&mut l.kind, 4);
        v.field("l->pc");
        v.u32(&mut l.pc);
        v.field("l->lr");
        v.u32(&mut l.lr);
        v.field("l->cpsr");
        v.u32(&mut l.cpsr);
        v.field("l->sp");
        v.u32(&mut l.sp);
        v.field("l->r0");
        v.u32(&mut l.r0);
        v.field("l->r1");
        v.u32(&mut l.r1);
        v.field("l->r2");
        v.u32(&mut l.r2);
        v.field("l->step");
        v.u64(&mut l.step);
        v.field("l->reason");
        v.u32(&mut l.reason);
        v.field("l->file");
        v.bytes(&mut l.file);
        v.field("l->expr");
        v.bytes(&mut l.expr);
        v.field("l->line");
        v.u32(&mut l.line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flash with two strings at 0x0100_0000 ("x != NULL") and 0x0100_0100 ("hw\x01.c").
    struct Flash;

    impl GuestPeek for Flash {
        fn peek8(&self, addr: u32) -> Option<u8> {
            let s0 = b"x != NULL\0";
            let s1 = b"hw\x01.c\0";
            match addr {
                0x0100_0000..=0x0100_0009 => Some(s0[(addr - 0x0100_0000) as usize]),
                0x0100_0100..=0x0100_0105 => Some(s1[(addr - 0x0100_0100) as usize]),
                _ => None,
            }
        }
    }

    #[test]
    fn reasons_and_plans_are_the_recorded_ones() {
        assert_eq!(ftd_reason_str(0x0D), Some("ASSERTION_FAILED"));
        assert_eq!(ftd_reason_str(0x0E), Some("UNDEF_ABORT (not an FTD code)"));
        assert_eq!(ftd_reason_str(0x10D), None, "the whole u32 is matched");
        assert!(reset_is_planned(0x115), "the low byte is matched");
        assert!(reset_is_planned(0x0C) && reset_is_planned(0x02) && !reset_is_planned(0x04));
    }

    #[test]
    fn an_assert_is_captured_reported_and_halts() {
        let mut p = Panic::bind(0x0135_C00F, 0x0134_CF3C);
        assert_eq!(p.assert_va, 0x0135_C00E, "a Thumb bit is dropped");
        assert!(p.at(0x0135_C00E) && p.at(0x0134_CF3C) && !p.at(0x0135_C010));
        assert_eq!(
            p.report(),
            ["panic: none  (watching assert_fail=0x0135C00E reset=0x0134CF3C)"]
        );
        let regs = PanicRegs {
            pc: 0x0135_C00E,
            r0: 0x0100_0000,
            r1: 0x0100_0100,
            r2: 432,
            sp: 0x9000,
            lr: 0x0134_B3B5,
            cpsr: 0x6000_0033,
        };
        let hit = p.check(&regs, &Flash, 1234).unwrap();
        assert!(!hit.restarts, "only an app's phone does");
        assert_eq!(hit.kind, PanicKind::Assert);
        assert_eq!(
            hit.lines,
            [
                "ASSERT   hw?.c:432: x != NULL",
                "         step 1234  pc 0x0135C00E  lr 0x0134B3B5  sp 0x00009000  cpsr 0x60000033",
                "         r0 0x01000000  r1 0x01000100  r2 0x000001B0",
            ]
        );
        assert!(hit.halt && !hit.planned && hit.note_reason.is_none());
        assert_eq!(hit.rewind_what.as_deref(), Some("assert hw?.c:432"));
        assert_eq!(p.n_assert, 1);
        assert_eq!(&p.last.file[..6], b"hw?.c\0", "the buffer is NUL-padded");
        assert!(p.check(&PanicRegs { pc: 1, ..regs }, &Flash, 1).is_none());
    }

    const ASSERT_VA: u32 = 0x0135_C00E;
    const RESET_VA: u32 = 0x0134_CF3C;

    /// The software stops itself at `step`: a failed assertion, then the reset it ends in.
    fn stops_itself(p: &mut Panic, step: u64) -> (PanicHit, PanicHit) {
        let at = |pc, r0| PanicRegs {
            pc,
            r0,
            ..PanicRegs::default()
        };
        let failed = p.check(&at(ASSERT_VA, 0), &Flash, step).unwrap();
        let reset = p.check(&at(RESET_VA, ASSERTION_FAILED), &Flash, step + 5_000);
        (failed, reset.unwrap())
    }

    /// An app's phone goes on into its own reset after a failed assertion, which is told once; after the third restart
    /// in a row it halts at the assertion. One that ran for five minutes in between, or that a snapshot was loaded into,
    /// has its three again.
    #[test]
    fn a_phone_that_stops_itself_restarts_and_one_that_never_gets_going_halts() {
        const HZ: u64 = 1_000;
        let mut p = Panic::bind(ASSERT_VA, RESET_VA);
        p.restarts = Restarts::at(HZ);
        let mut step = 477;
        let mut restarts = |p: &mut Panic, from: u64| {
            step = from;
            for n in 1..=Restarts::MOST {
                let (failed, reset) = stops_itself(p, step);
                assert!(failed.restarts && !failed.halt && failed.rewind_what.is_some(), "{n}");
                let said = format!(
                    "         the phone restarts by its own reset, as a real one does: {n} of at most 3 in a row"
                );
                assert_eq!(failed.lines.last(), Some(&said));
                assert!(
                    !reset.halt && !reset.restarts && !reset.planned && reset.rewind_what.is_none(),
                    "{n}"
                );
                assert_eq!(reset.note_reason, Some(ASSERTION_FAILED));
                step += Restarts::RUNS_ON_S * HZ - 1;
            }
            step
        };
        let next = restarts(&mut p, 477);
        let mut other = p.clone();
        let (failed, _) = stops_itself(&mut p, next);
        assert!(failed.halt && !failed.restarts && failed.rewind_what.is_some());
        assert_eq!(
            failed.lines.last().map(String::as_str),
            Some("         3 restarts, none of which ran for 300 s: the run ends here")
        );
        // the same phone had it run a step longer
        let mut ran = other.clone();
        let _ = restarts(&mut ran, next + 1);
        other.restarts.forget();
        let _ = restarts(&mut other, next);
    }

    /// Software whose assertion handler is not known: its assertions are caught at the reset they end in. Any other
    /// reset halts as in every run.
    #[test]
    fn an_assertion_caught_at_its_reset_restarts_the_phone_too() {
        let mut p = Panic::bind(0, RESET_VA);
        let at = |r0| PanicRegs {
            pc: RESET_VA,
            r0,
            ..PanicRegs::default()
        };
        assert!(
            p.check(&at(ASSERTION_FAILED), &Flash, 1).unwrap().halt,
            "a run that halts"
        );
        p.restarts = Restarts::at(1_000);
        for step in 2..5 {
            let hit = p.check(&at(ASSERTION_FAILED), &Flash, step).unwrap();
            assert!(hit.restarts && !hit.halt && hit.rewind_what.is_some());
        }
        let hit = p.check(&at(ASSERTION_FAILED), &Flash, 5).unwrap();
        assert!(hit.halt && !hit.restarts);
        p.restarts.forget();
        let hit = p.check(&at(0x04), &Flash, 6).unwrap();
        assert!(hit.halt && !hit.restarts && hit.rewind_what.is_some());
        assert_eq!(hit.lines.len(), 3, "nothing said of a restart");
    }

    #[test]
    fn resets_planned_and_not() {
        let mut p = Panic::bind(0, 0x0134_CF3C);
        let regs = |r0| PanicRegs {
            pc: 0x0134_CF3C,
            r0,
            ..PanicRegs::default()
        };
        let hit = p.check(&regs(0x15), &Flash, 7).unwrap();
        assert!(hit.planned && !hit.halt);
        assert_eq!(hit.note_reason, Some(0x15));
        assert_eq!(hit.rewind_what, None);
        assert_eq!(hit.lines[0], "RESET    reason 0x15 POWER_OFF_RTC");
        assert!(hit.lines[3].starts_with("         a planned reset"));
        let hit = p.check(&regs(0x0E), &Flash, 8).unwrap();
        assert!(hit.halt);
        assert_eq!(
            hit.rewind_what.as_deref(),
            Some("reset 0x0E UNDEF_ABORT (not an FTD code)")
        );
        let hit = p.check(&regs(0x77), &Flash, 9).unwrap();
        assert_eq!(hit.lines[0], "RESET    reason 0x77 (not in the FTD table)");
        assert_eq!(hit.rewind_what.as_deref(), Some("reset 0x77"));
        assert_eq!(p.n_reset, 3);
        assert_eq!(
            Panic::bind(0, 0).report(),
            ["panic: interception DISABLED -- neither assert_fail nor hw_reset_generate resolved from signatures"]
        );
    }

    /// A reset whose reason comes from memory is the mode manager's restart, whatever the reason; the same reason as a
    /// constant is a handler's.
    #[test]
    fn a_reset_with_a_kept_reason_is_planned() {
        /// Two calls of the reset: `ldrb r0, [r0]` then `bl` at 0x0100_1000, `movs r0, #4` then `bl` at 0x0100_2000.
        struct Calls;
        impl GuestPeek for Calls {
            fn peek8(&self, addr: u32) -> Option<u8> {
                match addr & !0xF {
                    0x0100_1000 => [0x78, 0x00, 0xF0, 0x17, 0xFC, 0xE1].get((addr & 0xF) as usize).copied(),
                    0x0100_2000 => [0x20, 0x04, 0xF0, 0x17, 0xFC, 0xE1].get((addr & 0xF) as usize).copied(),
                    _ => None,
                }
            }
        }
        let mut p = Panic::bind(0, 0x0134_CF3C);
        let mut at = |lr, r0| {
            let regs = PanicRegs {
                pc: 0x0134_CF3C,
                lr,
                r0,
                ..PanicRegs::default()
            };
            p.check(&regs, &Calls, 7).unwrap()
        };
        for reason in [0x04, 0x1F] {
            let hit = at(0x0100_1007, reason);
            assert!(hit.planned && !hit.halt && hit.rewind_what.is_none(), "{reason:#04X}");
            assert_eq!(hit.note_reason, Some(reason));
            assert!(hit.lines[3].starts_with("         a planned reset"));
        }
        let hit = at(0x0100_2007, 0x04);
        assert!(!hit.planned && hit.halt, "a constant");
        assert_eq!(hit.rewind_what.as_deref(), Some("reset 0x04 SW_RESET"));
        assert!(at(0x0100_1006, 0x04).halt, "not from Thumb");
        assert!(at(0x0100_3007, 0x04).halt, "nothing there to read");
    }

    #[test]
    fn landmarks_bind_it() {
        let l = Landmarks {
            entries: alloc::vec![crate::landmarks::Landmark {
                name: "hw_reset_generate".into(),
                value: Some(0x0134_CF3D),
            }],
        };
        let p = Panic::from_landmarks(Some(&l));
        assert_eq!((p.assert_va, p.reset_va), (0, 0x0134_CF3C));
        assert_eq!(Panic::from_landmarks(None), Panic::bind(0, 0));
    }
}
