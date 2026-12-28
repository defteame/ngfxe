// SPDX-License-Identifier: MPL-2.0

//! Interrupts, the software interrupts, the software reset and `IDLE` (SPRU371F §2.8, §4.4, chapter 5; SPRU374G pp.
//! 5-156, 5-157, 5-373, 5-381, 5-505) \[C:doc unless tagged\].
//!
//! Vector `n`'s eight-byte record is at `IVPD:(n × 8)`, or `IVPH:(n × 8)` for `n` = 16–23 (Table 2-12); bytes 1–3 hold
//! the handler's 24-bit address, byte 0 only the reset vector's stack configuration (§5.2).
//!
//! Acceptance at a boundary (Figure 5-1, Table 5-3; §5.4):
//! - Nothing is taken until software has loaded both stack pointers after a hardware reset (§5.1 note 2): a move, a
//!   pop or `POPBOTH` into one, or an MMR store, not the pointer's own arithmetic (`AADD K8, SP`, the stack
//!   instructions' moves) \[S: the note names initialisation; the N-version reference reads it so too\].
//! - Nothing is taken between a standalone `XCC` and its conditional instruction \[S\].
//! - A pending NMI is taken first.
//! - A maskable request is taken when its IFR and IER bits are set and INTM, as acceptance reads it, is 0; Table 5-2's
//!   priorities decide among several ([`PRIORITY`]).
//!
//! INTM "is updated in the execute phase of the pipeline" (§2.10.2.8) \[C:doc\], five packets behind the decode where
//! an interrupt is taken (Figure 1-7: the decode, address, two access and read phases) \[D\]. A change of INTM thus
//! reaches acceptance at the sixth boundary after its bundle: the INTM window ([`crate::Regs::intm_window`]), a pair
//! passing as one packet \[S\].
//!
//! After a set, the pre-2.2 window (the default knob) still takes requests at the next five boundaries ("an interrupt
//! can be taken in between any of the 5 instructions following the INTM set instruction" \[C:doc\]). The firmware pads
//! its critical sections with four `NOP`s, the least such a window needs, the fifth boundary being before the
//! section's first instruction \[D\]. Revision 2.2 takes none ("no interrupt is taken after the INTM set instruction"
//! \[C:doc\]).
//!
//! After a clear, under both knobs, those five boundaries take none \[D: the same pipeline; revision 2.2's protection
//! names the set alone\]. The firmware's six `NOP`s between a clear and a set after the light idle's `IDLE` are its
//! pad for it (A 06.34 `0x01F5A4`–`0x01F5B4`) \[C:fw\]. The light idle's `BCLR INTM; IDLE` relies on it: a request
//! raised between the two waits for the `IDLE`, which wakes on it (below). With a clear that takes effect at once
//! (the reading the wait loops of `L3-INTM-BIT10` suggest, which open two boundaries this way), a handler taken there
//! returns into the `IDLE` and sleeps with the work it posted: a lost wakeup in RH-20 06.34's LLE call \[C:run\].
//!
//! [`crate::Trip::IntmWindow`] counts the requests the two readings take differently; under the revision-2.2 knob, once
//! per window. DBIER0/1 matter only while the CPU is halted in real-time emulation, which the core does not model
//! (§2.8.4): they are kept and ignored.
//!
//! The entry clears the request's IFR bit and saves the context: ST2_55 and ST0_55(15–9) with nine zeros (the DP
//! field is not saved), then ST1_55 and DBSTAT, then the return address and the loop context as a call saves them
//! (`flow::save_return`). Each pair of words goes to the data and the system stack, both pointers decremented first
//! (§4.4.2, §4.4.4; the INTR page's order). Then a fresh context: INTM = 1 (not for `TRAP`), DBGM = 1, EALLOW = 0, no
//! active loop (Table 5-3). The context image carries the bits as the layout keeps them, whatever their names. An
//! interrupt ends `IDLE`.
//!
//! `RETI` restores in the opposite order (p. 5-381); the read-only bits keep their value. The restore opens no INTM
//! window and ends one, as an entry does, the return's refill coming behind it (the N-version reference reads it so
//! too). It trips no BRAF write \[S: a restore, not a set; SPRU371F §2.10.2.2 names this save and restore of BRAF\].
//!
//! `INTR k5` takes vector `k5` (any of the 32) with the same context save, setting INTM after ST1_55 is saved
//! (p. 5-157); `TRAP k5` leaves INTM (p. 5-505). Neither touches IFR \[S: the pages say nothing of it\]. `RESET` is
//! the software reset (IFR0/1, ST0_55–ST2_55, T2; §5.5.2, p. 5-373) and a jump through vector 0 at the current IVPD,
//! whose bits 29–28 choose the stack configuration again ([`reset_record`]; `L3-STACK`). Where the bus's core runs a
//! vector's slot (`crate::facts::VectorSlot`), its bytes 4–7 run after the entry's context save
//! (`crate::Lead3::boundary`).
//!
//! `IDLE` (p. 5-156): the instruction "forces the program being executed to wait until an interrupt or a reset
//! occurs"; "the power-down mode … depends on a configuration register accessible through the peripheral access
//! mechanism", the idle configuration register ICR, I/O port `0x0001` (SPRS076's C55x map) \[C\]. The manuals' machine
//! ([`crate::PageModel::Rev2`]) waits whatever ICR holds, as the text says \[C:doc\]. The Lead3 reads ICR as `IDLE`
//! executes, and its CPU idles only when ICR's bit 0 is set \[D: the firmware writes ICR = 0 before the `IDLE` on
//! `main`'s initialisation path, clears bits 0 and 4 before two others it follows at once with code that restores
//! ICR, and sets bits 0–4 before the one that waits on the idle handshake (an `IDLE` with ICR = 0 and no interrupt
//! enabled must not stop the core); S: bit 0 is TI's CPU domain on its C55x devices\]. Otherwise `IDLE` is a one-cycle
//! no-op. A chip whose papers give the rule answers for itself ([`C55xBus::idle`]): the OMAP5910's DSP subsystem copies
//! ICR to its status register ISTR as `IDLE` executes, and the CPU stops only where ICR selects its domain
//! \[C:doc: SPRU890A §12.3.2.2\]. An idle core wakes when an NMI or an enabled maskable request is pending (INTM aside:
//! with INTM = 1 it resumes after `IDLE` and the request stays pending) \[S: SPRU374G says only "affected by INTM";
//! C54x's `IDLE` behaves so\].
//!
//! An `IDLE` that waits ends the INTM window \[D\]. It acts in the decode phase (p. 5-156's pipeline column), and the
//! packets ahead of it complete before the core sleeps. A clear of INTM among them takes effect, so the light idle's
//! `BCLR INTM; IDLE` sleeps with interrupts enabled, and a request already pending wakes it at once and is taken.

use crate::bus::C55xBus;
use crate::config::{IntmWindow, PageModel};
use crate::cost::CostClass;
use crate::exec::{Ea, Exec, Seen};
use crate::facts::VectorReturn;
use crate::fault::Fault;
use crate::predecode::Op;
use crate::regs::{PROG_MASK, StackMode, intm_protected, intm_seen};
use crate::status::{self, Mode};
use crate::stop::Stop;
use crate::tripwire::Trip;

use super::flow;

/// The idle configuration register's port (SPRS076's I/O map, `0x0001` ICR).
const ICR_PORT: u16 = 0x0001;
/// ICR's CPU-domain bit \[D, S\].
const ICR_CPU: u16 = 1 << 0;

/// The maskable vectors by priority, highest first (SPRU371F Table 5-2; NMI, vector 1, precedes them).
pub const PRIORITY: [u8; 25] = [
    24, 2, 16, 3, 4, 5, 17, 6, 7, 8, 18, 9, 10, 11, 19, 12, 13, 20, 21, 14, 15, 22, 23, 25, 26,
];

/// The address of vector `n`'s record.
#[must_use]
pub fn vector_address(ivpd: u16, ivph: u16, n: u8) -> u32 {
    let base = if (16..=23).contains(&n) { ivph } else { ivpd };
    (u32::from(base) << 8) | (u32::from(n & 31) << 3)
}

/// Four bytes of a vector's record from program byte `at` (its first four, or the slot of bytes 4–7), read by `fetch`
/// (which returns the bytes it filled).
///
/// # Errors
/// [`Stop::program_fetch`] at `at`.
pub(crate) fn vector_record(at: u32, fetch: impl FnOnce(u32, &mut [u8]) -> usize) -> Result<[u8; 4], Stop> {
    let mut v = [0u8; 4];
    if fetch(at, &mut v) < 4 {
        return Err(Stop::program_fetch(at));
    }
    Ok(v)
}

/// Vector 0 at IVPD `ivpd` (every reset), read by `fetch`: the stack configuration its bits 29–28 select as the die
/// reads them (Table 4-2; [`StackMode::of_vector_on`] in `page` with the bus's [`crate::VectorReturn`] `ret`), and the
/// reset handler's address in bytes 1–3 (§5.2).
///
/// # Errors
/// A record short of its four bytes ([`Stop::program_fetch`]); the reserved stack configuration
/// ([`Stop::StackConfig`]).
pub(crate) fn reset_record(
    ivpd: u16,
    page: PageModel,
    ret: VectorReturn,
    fetch: impl FnOnce(u32, &mut [u8]) -> usize,
) -> Result<(StackMode, u32), Stop> {
    let v = vector_record(u32::from(ivpd) << 8, fetch)?;
    let Some(mode) = StackMode::of_vector_on(v[0] >> 4, page, ret) else {
        return Err(Stop::StackConfig);
    };
    Ok((mode, u32::from(v[1]) << 16 | u32::from(v[2]) << 8 | u32::from(v[3])))
}

/// The handler address in vector `n`'s record (bytes 1–3).
fn handler<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8) -> Result<u32, Stop> {
    let r = x.r();
    let ivph = if x.fault(Fault::VectorPointer) {
        r.ivpd()
    } else {
        r.ivph()
    };
    let at = vector_address(r.ivpd(), ivph, n);
    let v = vector_record(at, |a, b| x.fetch_program(a, b))?;
    Ok((u32::from(v[1]) << 16 | u32::from(v[2]) << 8 | u32::from(v[3])) & PROG_MASK)
}

/// The IFR bit of maskable vector `n`: (register, bit).
const fn ifr_bit(n: u8) -> (u8, u16) {
    if n <= 15 { (0, 1 << n) } else { (1, 1 << (n - 16)) }
}

/// Enters vector `n`'s handler, returning to `ret`; INTM is set unless `keep_intm` (`TRAP`). Returns the handler's
/// address, read before the context save: SPRU371F Table 5-3 lists both as actions "while branching", in no order, so
/// a save over the vector's record is \[U\]; the core reads the record as it was \[S, shared with the N-version
/// reference\].
///
/// # Errors
/// The vector's fetch and the stack writes' stops.
pub(crate) fn enter<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    ret: u32,
    keep_intm: bool,
) -> Result<u32, Stop> {
    let target = handler(x, n)?;
    let r = x.r();
    let (st0, st1, st2, dbstat) = (r.st(0) & 0xFE00, r.status(1), r.status(2), r.dbstat());
    if x.fault(Fault::ContextOrder) {
        x.push_both(st1, st0)?;
        x.push_both(st2, dbstat)?;
    } else {
        x.push_both(st2, st0)?;
        x.push_both(st1, dbstat)?;
    }
    flow::save_return(x, ret)?;
    if !keep_intm {
        x.set_mode(Mode::Intm, true);
    }
    x.set_mode(Mode::Dbgm, true);
    x.set_mode(Mode::Eallow, false);
    // the INTM window ends: the handler's first packet is fetched after the branch, behind every value in flight
    x.put_intm_window(0);
    x.put_idle(false);
    Ok(target)
}

/// Under revision 2.2's knob, after a request met the pre-2.2 window: the window `line` (INTM `intm`) with the values
/// in flight from before its set read as set, so the rest of the window reports nothing and masks the same.
fn window_reported(intm: bool, line: u8) -> u8 {
    // INTM's values in flight, the next boundary's at bit 0; those before the set are the low run of zeros
    let to_values = if intm { 0x1F } else { 0 };
    let values = line ^ to_values;
    let before_set = values.trailing_zeros().min(5);
    (values | ((1u8 << before_set) - 1)) ^ to_values
}

/// Whether a maskable request is pending and enabled.
#[must_use]
pub(crate) fn pending(r: Seen<'_>) -> bool {
    (r.ifr(0) & r.ier(0)) | (r.ifr(1) & r.ier(1)) != 0
}

/// The boundary's acceptance: the vector taken, if one was.
pub(crate) fn accept<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<Option<u8>, Stop> {
    let r = x.r();
    if r.xcc() != 0 || !(r.sp_init() && r.ssp_init()) {
        return Ok(None);
    }
    let pc = r.pc();
    if r.nmi_pending() {
        x.put_nmi_pending(false);
        let t = enter(x, 1, pc, false)?;
        x.put_pc(t);
        x.charge(CostClass::Interrupt);
        return Ok(Some(1));
    }
    if !pending(r) {
        return Ok(None);
    }
    // INTM as the pre-2.2 acceptance reads it, and whether revision 2.2 masks the request (the INTM window)
    let (intm, line) = (x.mode(Mode::Intm), x.r().intm_window());
    let (seen, protected) = (intm_seen(intm, line), intm_protected(intm, line));
    let masked = match x.cfg().intm {
        IntmWindow::Pre22 => seen,
        IntmWindow::Rev22 => protected,
    };
    if masked {
        if !seen {
            // revision 2.2's knob: the pre-2.2 window would have let this one in
            x.trip(Trip::IntmWindow);
            x.put_intm_window(window_reported(intm, line));
        }
        // a masked request still ends IDLE; execution resumes after it
        x.put_idle(false);
        return Ok(None);
    }
    if protected {
        // the pre-2.2 window let it in
        x.trip(Trip::IntmWindow);
    }
    let r = x.r();
    let Some(&n) = PRIORITY.iter().find(|&&n| {
        let (i, m) = ifr_bit(n);
        r.ifr(i) & r.ier(i) & m != 0
    }) else {
        return Ok(None);
    };
    if !x.fault(Fault::IfrNotCleared) {
        let (i, m) = ifr_bit(n);
        let v = x.live().ifr(i) & !m;
        x.put_ifr(i, v);
    }
    let t = enter(x, n, pc, false)?;
    x.put_pc(t);
    x.charge(CostClass::Interrupt);
    Ok(Some(n))
}

/// `RETI` (p. 5-381).
pub(crate) fn reti<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(), Stop> {
    let (t, cat) = flow::restore_return(x)?;
    let (st1, dbstat) = x.pop_both()?;
    let (st2, st0) = x.pop_both()?;
    for (i, v) in [(1u8, st1), (2u8, st2)] {
        let ro = status::read_only(i);
        let s = x.live().st(i);
        x.put_st(i, (s & ro) | (v & !ro));
    }
    x.put_st(0, st0 & 0xFE00);
    x.put_dbstat(dbstat);
    // the restore ends the INTM window, as an entry does
    x.put_intm_window(0);
    x.put_branch_cat(cat);
    x.charge(CostClass::ReturnInt);
    x.jump(t)
}

/// `INTR k5` (p. 5-157) and `TRAP k5` (p. 5-505).
pub(crate) fn soft<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, trap: bool) -> Result<(), Stop> {
    let n = (o.f(b'k') & 31) as u8;
    let ret = x.next();
    let t = enter(x, n, ret, trap)?;
    x.charge(CostClass::Interrupt);
    x.jump(t)
}

/// `RESET` (p. 5-373): the software reset, then vector 0 through the current IVPD.
pub(crate) fn reset<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(), Stop> {
    x.software_reset();
    let (ivpd, page) = (x.r().ivpd(), x.cfg().page);
    let ret = x.vector_return();
    let (mode, t) = reset_record(ivpd, page, ret, |a, b| x.fetch_program(a, b))?;
    x.put_stack(mode);
    x.charge(CostClass::Interrupt);
    x.jump(t)
}

/// `IDLE` (p. 5-156): the chip says whether the CPU's domain idles ([`C55xBus::idle`]); where it says nothing, the
/// manuals' machine waits and the Lead3 waits when ICR selects that domain. A wait ends the INTM window.
pub(crate) fn idle<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(), Stop> {
    let waits = match (x.chip_idles(), x.cfg().page) {
        (Some(cpu), _) => cpu,
        (None, PageModel::Rev2) => true,
        (None, PageModel::Lead3Mdp) => x.read16(Ea::Io(ICR_PORT))? & ICR_CPU != 0,
    };
    if waits {
        x.put_idle(true);
        x.put_intm_window(0);
    }
    Ok(())
}
