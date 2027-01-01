// SPDX-License-Identifier: MPL-2.0

//! The P unit: the flow, the repeats, interrupts, `IDLE`, conditional execution, the status-bit rows, and the
//! executor's hooks, from SPRU374G's pages and SPRU371F's chapters 2, 4 and 5 \[C:doc\], with the Lead3's firmware
//! deltas tagged where they are decided.
//!
//! | Module | Holds |
//! |---|---|
//! | `flow` | branches, calls, returns in the three stack configurations; the compare-and-branch and the branch on an auxiliary register |
//! | `rpt` | `RPT`, `RPTADD`, `RPTSUB`, `RPTCC`, `RPTB`, `RPTBLOCAL`: the loop context, two nesting levels, the C54x-compatible level 0 |
//! | `intr` | the 32 vectors through IVPD/IVPH, acceptance and priorities, the context save and `RETI`, `INTR`/`TRAP`/`RESET`, `IDLE` and ICR's CPU domain |
//! | `xcc` | `XCC`/`XCCPART` and their three opcode positions |
//! | `rows` | the per-row flags the unit asks (control, repeatable, address phase, pairable, long operand) |
//!
//! The executor's step calls `boundary_due` and [`boundary`] before each bundle, [`gate`] as a bundle is about to run,
//! and [`after`] once it ran.
//!
//! The tripwires hooked here ([`crate::tripwire`]):
//! - [`crate::Trip::BrcNearLoopEnd`] (SPRU371F §2.9.2 note): an instruction's write of BRC0/BRC1 counts whatever its
//!   value ([`Exec::set_brc`]);
//! - [`crate::Trip::MpnmcBranch`] (Tables 2-14 and 2-15): separations are counted in instructions, each at least one
//!   cycle, so the count can only report more \[S\];
//! - [`crate::Trip::IntmWindow`], for the requests revision 2.2 masks ([`crate::regs::intm_protected`]);
//! - [`crate::Trip::FetchedWindowWrite`], for a data write into the queue a running local loop occupies.

mod flow;
mod intr;
pub(crate) mod rows;
mod rpt;
pub(crate) mod xcc;

pub use intr::{PRIORITY, vector_address};
pub(crate) use intr::{reset_record, vector_record};
pub(crate) use rpt::{local_body, stops_in_local};
pub(crate) use xcc::overflow_clear as xcc_overflow_clear;

use ngfxe_isa_c55x::decode::RowId;

use crate::bus::C55xBus;
use crate::cost::CostClass;
use crate::exec::{Exec, Seen};
use crate::predecode::{Bundle, Op};
use crate::regs::loop_ctx::{Kind, SINGLE};
use crate::regs::{FlowState, PROG_MASK};
use crate::status::{Mode, Place};
use crate::stop::Stop;
use crate::tripwire::Trip;
use crate::unit::Table;

/// The P unit's rows.
pub(crate) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    t.on("0010000E", |_, _| Ok(()));
    t.on("0101111E 10000000", |_, _| Ok(()));
    // BCLR/BSET k4, STx_55
    t.on("0100011E kkkk0000", |x, o| bit_st(x, o, 0, false));
    t.on("0100011E kkkk0001", |x, o| bit_st(x, o, 0, true));
    t.on("0100011E kkkk0010", |x, o| bit_st(x, o, 1, false));
    t.on("0100011E kkkk0011", |x, o| bit_st(x, o, 1, true));
    t.on("0100011E kkkk0100", |x, o| bit_st(x, o, 2, false));
    t.on("0100011E kkkk0101", |x, o| bit_st(x, o, 2, true));
    t.on("0100011E kkkk0110", |x, o| bit_st(x, o, 3, false));
    t.on("0100011E kkkk0111", |x, o| bit_st(x, o, 3, true));
    // branches
    t.on("0100101E 0LLLLLLL", |x, o| flow::branch(x, o, CostClass::Branch));
    t.on("0000011E LLLLLLLL LLLLLLLL", |x, o| {
        flow::branch(x, o, CostClass::Branch)
    });
    t.on("01101010 PPPPPPPP PPPPPPPP PPPPPPPP", |x, o| {
        flow::branch(x, o, CostClass::BranchFar)
    });
    t.on("10010001 xxxxxxss", flow::branch_acc);
    t.on("01100lll lCCCCCCC", |x, o| flow::bcc(x, o, CostClass::CondTaken));
    t.on("0000010E xCCCCCCC LLLLLLLL", |x, o| {
        flow::bcc(x, o, CostClass::CondTaken)
    });
    t.on("01101101 xCCCCCCC LLLLLLLL LLLLLLLL", |x, o| {
        flow::bcc(x, o, CostClass::CondTaken)
    });
    t.on("01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP", |x, o| {
        flow::bcc(x, o, CostClass::CondTakenFar)
    });
    t.on("01101111 SSSSRRxu KKKKKKKK LLLLLLLL", flow::compare_branch);
    t.on("11111100 MMMMMMMM LLLLLLLL LLLLLLLL", flow::bcc_ar);
    // calls and returns
    t.on("0000100E LLLLLLLL LLLLLLLL", |x, o| flow::call(x, o, CostClass::Call));
    t.on("01101100 PPPPPPPP PPPPPPPP PPPPPPPP", |x, o| {
        flow::call(x, o, CostClass::CallFar)
    });
    t.on("10010010 xxxxxxss", flow::call_acc);
    t.on("01101110 xCCCCCCC LLLLLLLL LLLLLLLL", |x, o| {
        flow::callcc(x, o, CostClass::Call)
    });
    t.on("01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP", |x, o| {
        flow::callcc(x, o, CostClass::CallFar)
    });
    t.on("0100100E xxxxx100", |x, _| flow::ret(x));
    t.on("0000001E xCCCCCCC xxxxxxxx", flow::retcc);
    t.on("0100100E xxxxx101", |x, _| intr::reti(x));
    // software interrupts, the software reset, IDLE
    t.on("10010101 0xxkkkkk", |x, o| intr::soft(x, o, false));
    t.on("10010101 1xxkkkkk", |x, o| intr::soft(x, o, true));
    t.on("10010100 xxxxxxxx", |x, _| intr::reset(x));
    t.on("01111010 xxxxxxxx xxxxxxxx xxxx110x", |x, _| intr::idle(x));
    // conditional execution
    for bits in [
        "10010110 0CCCCCCC",
        "10010110 1CCCCCCC",
        "10011110 0CCCCCCC",
        "10011110 1CCCCCCC",
        "10011111 0CCCCCCC",
        "10011111 1CCCCCCC",
    ] {
        t.on(bits, xcc::row);
    }
    // the repeats
    t.on("0100110E kkkkkkkk", rpt::rpt_k);
    t.on("0000110E kkkkkkkk kkkkkkkk", rpt::rpt_k);
    t.on("0100100E xxxxx000", |x, _| rpt::rpt_csr(x));
    t.on("0100100E SSSSx001", rpt::rptadd_reg);
    t.on("0100100E kkkkx010", |x, o| rpt::rpt_csr_k(x, o, false));
    t.on("0100100E kkkkx011", |x, o| rpt::rpt_csr_k(x, o, true));
    t.on("0000000E xCCCCCCC kkkkkkkk", rpt::rptcc);
    t.on("0000111E llllllll llllllll", |x, o| rpt::rptb(x, o, Kind::External));
    t.on("0100101E 1lllllll", |x, o| rpt::rptb(x, o, Kind::Local));
}

/// `BSET`/`BCLR k4, STx_55` (pp. 5-102, 5-112): one bit, whatever the layout names it, with its effects
/// ([`Exec::write_status`]). A cache bit (CAFRZ, CAEN, CACLR) costs the pipeline flush (5 cycles).
fn bit_st<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, reg: u8, set: bool) -> Result<(), Stop> {
    let k = (o.f(b'k') & 15) as u8;
    x.set_status_bit(reg, k, set);
    let here = Place::At { reg, bit: k };
    if [Mode::Cafrz, Mode::Caen, Mode::Caclr]
        .iter()
        .any(|&m| x.place(m) == here)
    {
        x.charge(CostClass::Flush);
    }
    if reg == 3 {
        x.put_st3_bit(true);
    }
    Ok(())
}

/// Whether [`boundary`] has work before the next bundle (the executor skips it otherwise): the interrupt inputs
/// changed, an NMI or an enabled maskable request is pending, or the core idles. Branch-free; nearly always false.
#[must_use]
#[inline(always)]
pub(crate) fn boundary_due(r: Seen<'_>, lines: u64) -> bool {
    (lines != r.lines()) | r.nmi_pending() | r.idle() | intr::pending(r)
}

/// The boundary before each bundle (and while the core idles). The interrupt inputs `lines` (bit `n` the hardware
/// request of vector `n`: 1 NMI, 2–23 the maskable INTn, 24 BERRINT, 25 DLOGINT, 26 RTOSINT; [`crate::processor`])
/// latch on their rising edges \[S: a request is an edge, as TI's external interrupt inputs are\] (from where the core
/// last saw them low: [`crate::facts::LineFall`]) into IFR0/IFR1
/// (IF2–IF15 in IFR0; IF16–IF23, BERRINTF, DLOGINTF, RTOSINTF in IFR1: SPRU371F §2.8.2) or as an NMI request; then at
/// most one interrupt is accepted, its entry charged. Returns the vector taken, if any.
///
/// # Errors
/// The stops an interrupt's vector fetch and context save raise.
#[inline(never)]
pub fn boundary<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, lines: u64) -> Result<Option<u8>, Stop> {
    let rise = lines & !x.live().lines();
    x.put_lines(lines);
    if rise != 0 {
        for n in 1..=26u32 {
            if rise & (1 << n) == 0 {
                continue;
            }
            match n {
                1 => x.put_nmi_pending(true),
                2..=15 => {
                    let v = x.live().ifr(0) | 1 << n;
                    x.put_ifr(0, v);
                }
                _ => {
                    let v = x.live().ifr(1) | 1 << (n - 16);
                    x.put_ifr(1, v);
                }
            }
        }
    }
    let took = intr::accept(x)?;
    if took.is_some() {
        // a handler starts with no local loop in the queue
        let q = rpt::queue(x);
        x.put_ibq(q);
    }
    Ok(took)
}

/// Whether a bundle's first and second instruction run, by the pair rules (SPRU374G §2.2), a single repeat's
/// iteration, a block repeat's end, a local loop's flow rules and a conditional execution's verdict.
///
/// # Errors
/// A bundle these rules refuse.
pub fn gate<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(bool, bool), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    // the rules found at decode ([`static_rule`])
    if bundle.rule != 0 {
        ruled(x, bundle)?;
    }
    begins(x, bundle)
}

/// A bundle one of [`static_rule`]'s rules is for: it stops, but for the last rule where the bus says to go on with the
/// older manual's instruction ([`C55xBus::reads_on`]). That is asked whatever condition or repeat decides of the bundle:
/// the later instruction may be of another length.
#[cold]
#[inline(never)]
fn ruled<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop> {
    if let Some(s) = static_stop(bundle.rule) {
        return Err(s);
    }
    match later_form(bundle) {
        Some(row) if !x.reads_on(bundle.a.pc, row)? => Err(Stop::Later(row)),
        _ => Ok(()),
    }
}

/// The row of the bundle's first instruction with a reserved bit set that a later manual gives a meaning
/// ([`ngfxe_isa_c55x::later`]), if one has any.
fn later_form<B: C55xBus>(bundle: &Bundle<B>) -> Option<RowId> {
    let mut members = [Some(&bundle.a), bundle.b()].into_iter().flatten();
    members.find(|o| o.insn.later_bits() != 0).map(|o| o.row)
}

/// [`gate`] without the rules a bundle's bytes break.
///
/// # Errors
/// As [`gate`]'s.
#[inline(always)]
pub(crate) fn begins<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    bundle: &Bundle<B>,
) -> Result<(bool, bool), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    let mut run = (true, true);
    let mut single_goes_on = false;
    if x.r().loop_ctx() & SINGLE != 0 {
        let (runs, goes_on) = rpt::iteration(x, bundle)?;
        if !runs {
            run = (false, false);
        }
        single_goes_on = goes_on;
    }
    if !single_goes_on {
        rpt::loop_end(x, bundle)?;
    }
    rpt::local_rules(x, bundle)?;
    xcc::gate(x, bundle, run)
}

/// The first rule a bundle's bytes break, as a code for [`static_stop`], 0 for none; if they break none, whether an
/// instruction of it has a reserved bit set that a later manual gives a meaning ([`RULE_LATER`]). Found once at decode,
/// not at every execution (~3 % of LLE mode's busy time).
#[must_use]
pub(crate) fn static_rule<B: C55xBus>(bundle: &Bundle<B>) -> u8 {
    match broken_rule(bundle) {
        0 if later_form(bundle).is_some() => RULE_LATER,
        r => r,
    }
}

/// The first rule a bundle's bytes break: each member's qualifiers, then the pair's partners, stack pointers and size.
fn broken_rule<B: C55xBus>(bundle: &Bundle<B>) -> u8 {
    for o in [Some(&bundle.a), bundle.b()].into_iter().flatten() {
        let r = qualifier_fits(o);
        if r != 0 {
            return r;
        }
    }
    let Some(b) = bundle.b() else { return 0 };
    if rows::has(bundle.a.row, rows::NO_PAIR) || rows::has(b.row, rows::NO_PAIR) {
        return RULE_NO_PAIR;
    }
    // "Modifying the data stack pointer (SP) or system stack pointer (SSP) in combination with" the pushes, the pops,
    // the calls, the returns and the software interrupts (SPRU374G §2.2) \[C:doc\]; a load of XSP or XSSP by an
    // extended-register row counts too
    let stack = |r| rows::has(r, rows::STACK);
    let sp = |o: &Op<B>| rows::has(o.row, rows::SP_WRITE) || rows::loads_xsp(o);
    if (stack(bundle.a.row) && sp(b)) || (sp(&bundle.a) && stack(b.row)) {
        return RULE_STACK_SP;
    }
    // "Total size of both instructions may not exceed 6 bytes" (SPRU374G §2.2) \[C:doc\]
    if u32::from(bundle.a.insn.len) + u32::from(b.insn.len) > 6 {
        return RULE_PAIR_SIZE;
    }
    0
}

/// [`static_rule`]'s codes.
const RULE_CR_LR: u8 = 1;
const RULE_MMAP: u8 = 2;
const RULE_PORT: u8 = 3;
const RULE_NO_PAIR: u8 = 4;
const RULE_STACK_SP: u8 = 5;
const RULE_PAIR_SIZE: u8 = 6;
/// An instruction with a reserved bit set that a later manual gives a meaning: the gate asks the bus ([`ruled`]).
const RULE_LATER: u8 = 7;

/// The stop of [`static_rule`]'s code `rule`, `None` for 0 and for [`RULE_LATER`].
#[must_use]
pub(crate) const fn static_stop(rule: u8) -> Option<Stop> {
    Some(match rule {
        RULE_CR_LR => Stop::Invalid(".CR or .LR on an instruction with no memory operand (SPRU374G pp. 5-149, 5-161)"),
        RULE_MMAP => Stop::Invalid("mmap() on an instruction with no Smem or Lmem operand (SPRU374G p. 5-237)"),
        RULE_PORT => Stop::Invalid("port() on an instruction with no Smem, Xmem or Ymem operand (SPRU374G p. 5-363)"),
        RULE_NO_PAIR => {
            Stop::Pair("BCC P24, CALLCC P24, IDLE, INTR, RESET and TRAP cannot be in parallel (SPRU374G §2.2)")
        }
        RULE_STACK_SP => Stop::Pair("a stack instruction paired with an SP or SSP update (SPRU374G §2.2)"),
        RULE_PAIR_SIZE => Stop::Pair("a parallel pair longer than 6 bytes (SPRU374G §2.2)"),
        _ => return None,
    })
}

/// A qualifier needs the operand it qualifies \[C:doc\]: `.CR`/`.LR` "can be paralleled only with any instruction
/// making an indirect Smem, Xmem, Ymem, Lmem, Baddr, or Cmem addressing" (SPRU374G pp. 5-149, 5-161), `mmap()`
/// qualifies a direct Smem or Lmem (p. 5-237), `port()` "a word single data memory access Smem or Xmem" or "Smem or
/// Ymem" (p. 5-363). Without one it is no form the pages allow. Returns the rule's code, 0 when the qualifiers fit.
fn qualifier_fits<B: C55xBus>(o: &Op<B>) -> u8 {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    let (single, dual, coef) = (o.mem().is_some(), o.has(b'm'), o.has(b'c'));
    if (q.has(Qual::Cr) || q.has(Qual::Lr)) && !(single || dual || coef) {
        return RULE_CR_LR;
    }
    if q.has(Qual::Mmap) && !single {
        return RULE_MMAP;
    }
    if (q.has(Qual::PortRead) || q.has(Qual::PortWrite)) && !(single || dual) {
        return RULE_PORT;
    }
    0
}

/// After a bundle ran: the tripwires' memory, the next pc (the repeated bundle, a flow change's target, a block
/// repeat's start or the bundle's end) and the INTM window, shifted by one packet ([`crate::Regs::intm_window`]).
///
/// # Errors
/// A branch a local loop forbids; a loop context the levels cannot encode.
pub fn after<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop> {
    x.port_direction()?;
    xcc::late(x, bundle)?;
    let n: u8 = if bundle.b().is_some() { 2 } else { 1 };
    let flow = x.flow();
    let wrote_brc0 = tripwires(x, n, flow.is_some());
    let mut pc = flow.unwrap_or(bundle.next);
    let mut repeating = false;
    if x.r().rpt_new() {
        x.put_rpt_new(false);
    } else if flow.is_none() && x.r().loop_ctx() & SINGLE != 0 {
        // an iteration; the gate refuses flow changes under a single repeat, so a bundle that changed the flow (a RETI
        // restoring an interrupted repeat's mark) is not one
        if let Some(p) = rpt::next_iteration(x) {
            pc = p;
            repeating = true;
        }
    }
    if !repeating {
        match flow {
            // a branch leaves the loops it lands outside; a call or an interrupt saved and cleared the loop context,
            // a return restored the one its target belongs to
            Some(t) if branched_only(bundle) => {
                let from = x.bundle_pc();
                rpt::leave(x, t, from)?;
            }
            Some(_) => {}
            None => {
                if let Some(p) = rpt::loop_back(x) {
                    pc = p;
                }
            }
        }
    }
    rpt::c54_brc_zero(x, wrote_brc0);
    let q = rpt::queue(x);
    x.put_loop_back(0);
    x.put_branch_cat(0);
    x.put_st3_bit(false);
    x.put_ibq(q);
    let w = x.live().intm_window();
    x.put_intm_window(w >> 1);
    x.put_pc(pc & PROG_MASK);
    Ok(())
}

/// Whether the bundle's flow change is a branch's: it holds no call, return, software interrupt or reset.
fn branched_only<B: C55xBus>(bundle: &Bundle<B>) -> bool {
    use ngfxe_isa_c55x::table::Flow;
    [Some(&bundle.a), bundle.b()].into_iter().flatten().all(|o| {
        !matches!(
            o.row().flow,
            Flow::Call
                | Flow::CondCall
                | Flow::CallInd
                | Flow::Ret
                | Flow::CondRet
                | Flow::Reti
                | Flow::Trap
                | Flow::Reset
        )
    })
}

/// The BRC and MPNMC tripwires' memory after a bundle of `n` instructions (`branched` if it changed the flow): whether
/// BRC0 changed in it.
fn tripwires<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, branched: bool) -> bool {
    let (brc, mpnmc) = ([x.r().brc(0), x.r().brc(1)], x.mode(Mode::Mpnmc));
    let f = x.flow_memory();
    // the steady state: BRC0, BRC1 and MPNMC unchanged long enough for their ages to saturate. No tripwire can count
    // and [`remember`] is the identity there (`tests::the_steady_state_changes_nothing`).
    if steady(f, brc, mpnmc) {
        return false;
    }
    // the common lone bundle (a pair takes the whole path): nothing changed, no loop's last bundle, no branch the MPNMC
    // tripwire weighs. [`remember`] only ages the memory there (`tests::an_unchanged_bundle_only_ages_the_memory`).
    if !P && ages_only(f, brc, mpnmc, n, branched) {
        return false;
    }
    // with C54CM = 1 the loop is level 0 alone and loop_back's bit 1 is its decision (`rpt::C54_GOES_ON`)
    let loop_back = f.loop_back;
    let last = if loop_back != 0 && x.mode(Mode::C54cm) {
        loop_back & 1
    } else {
        loop_back
    };
    if mpnmc != x.flow_memory().mpnmc_seen {
        x.rom_mode();
    }
    // updated in place, not copied out and back at every bundle
    let (wrote_brc0, brc_trips, mpnmc_trip) = remember(x.flow_memory(), brc, mpnmc, last, n, branched);
    for _ in 0..brc_trips {
        x.trip(Trip::BrcNearLoopEnd);
    }
    if mpnmc_trip {
        x.trip(Trip::MpnmcBranch);
    }
    wrote_brc0
}

/// Whether the tripwires' memory `f` is steady at `brc` and `mpnmc`: each unchanged, its age saturated.
fn steady(f: &FlowState, brc: [u16; 2], mpnmc: bool) -> bool {
    brc == f.brc_seen && f.brc_age == [u8::MAX; 2] && mpnmc == f.mpnmc_seen && f.mpnmc_age == u8::MAX
}

/// [`remember`] where it only ages the memory `f` by `n`: BRC0, BRC1 and MPNMC as seen, no loop level's last bundle
/// (`loop_back` 0, whatever C54CM says) and no branch the MPNMC tripwire weighs. `false`, nothing changed, otherwise.
#[inline(always)]
fn ages_only(f: &mut FlowState, brc: [u16; 2], mpnmc: bool, n: u8, branched: bool) -> bool {
    if f.loop_back != 0 || brc != f.brc_seen || mpnmc != f.mpnmc_seen || (branched && f.branch_cat != 0) {
        return false;
    }
    f.age(n);
    true
}

/// [`tripwires`]' memory after a bundle of `n` instructions, `last` the loop levels whose last bundle it was: whether
/// BRC0 changed, how many times the BRC tripwire counts and whether the MPNMC one does.
fn remember(f: &mut FlowState, brc: [u16; 2], mpnmc: bool, last: u8, n: u8, branched: bool) -> (bool, u8, bool) {
    let mut wrote_brc0 = false;
    let mut brc_trips = 0;
    for (l, (&now, (seen, age))) in brc
        .iter()
        .zip(f.brc_seen.iter_mut().zip(f.brc_age.iter_mut()))
        .enumerate()
    {
        if now == *seen {
            *age = age.saturating_add(n);
        } else {
            *age = 0;
            *seen = now;
            wrote_brc0 |= l == 0;
        }
        // a level's last bundle: BRCx written within its last three instructions (SPRU371F §2.9.2 note)
        if last & (1 << l) != 0 && *age < 3 {
            brc_trips += 1;
        }
    }
    let changed = mpnmc != f.mpnmc_seen;
    if changed {
        f.mpnmc_seen = mpnmc;
        f.mpnmc_age = 0;
        f.mpnmc_mmr = !f.st3_bit;
    }
    let mut mpnmc_trip = false;
    if branched && f.branch_cat != 0 {
        // SPRU371F Table 2-15: the cycles a category I/II/III branch needs after a bit instruction or an MMR write
        let need = match (f.mpnmc_mmr, f.branch_cat) {
            (false, 1) => 4,
            (true, 1) => 5,
            (true, 2) => 1,
            _ => 0,
        };
        mpnmc_trip = f.mpnmc_age < need;
    }
    if !changed {
        f.mpnmc_age = f.mpnmc_age.saturating_add(n);
    }
    (wrote_brc0, brc_trips, mpnmc_trip)
}

#[cfg(test)]
mod tests {
    use super::{ages_only, remember, steady};
    use crate::regs::FlowState;

    /// Where [`ages_only`] takes a bundle it matches [`remember`], and it takes every bundle that changes nothing, ends
    /// no loop level and has no branch it weighs (over pseudo-random memories, bundle sizes and branches).
    #[test]
    fn an_unchanged_bundle_only_ages_the_memory() {
        let mut s = 0x7827_A6E5_0F1C_E5EDu64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut taken = 0;
        for _ in 0..200_000 {
            let (r, q) = (next(), next());
            let seen = [r as u16 & 7, (r >> 16) as u16 & 7];
            let f = FlowState {
                rpt_new: r & (1 << 33) != 0,
                xcc: ((r >> 34) & 3) as u8,
                loop_back: if q & 3 == 0 { ((r >> 36) & 3) as u8 } else { 0 },
                branch_cat: ((r >> 38) % 4) as u8,
                st3_bit: r & (1 << 40) != 0,
                brc_seen: seen,
                brc_age: [(q >> 8) as u8, (q >> 16) as u8],
                mpnmc_seen: r & (1 << 32) != 0,
                mpnmc_age: (q >> 24) as u8,
                mpnmc_mmr: r & (1 << 41) != 0,
                ibq: [0; 2],
            };
            // BRC and MPNMC as seen most of the time
            let brc = if q & (1 << 40) != 0 {
                [seen[0] ^ ((q >> 41) as u16 & 1), seen[1]]
            } else {
                seen
            };
            let mpnmc = f.mpnmc_seen ^ (q & (3 << 42) == 3 << 42);
            let n = 1 + ((q >> 44) % 6) as u8;
            let branched = q & (1 << 47) != 0;
            let mut a = f;
            if ages_only(&mut a, brc, mpnmc, n, branched) {
                taken += 1;
                let mut b = f;
                assert_eq!(
                    remember(&mut b, brc, mpnmc, f.loop_back, n, branched),
                    (false, 0, false)
                );
                assert_eq!(a, b, "{f:?} {brc:?} {mpnmc} {n} {branched}");
            } else {
                assert_eq!(a, f, "a bundle not taken changes nothing");
                assert!(
                    f.loop_back != 0 || brc != f.brc_seen || mpnmc != f.mpnmc_seen || (branched && f.branch_cat != 0)
                );
            }
        }
        assert!(taken > 50_000, "{taken} taken");
    }

    /// In the steady state [`remember`] changes nothing and counts no tripwire, for any last bundle, size or branch.
    #[test]
    fn the_steady_state_changes_nothing() {
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..20_000 {
            let r = next();
            let brc = [r as u16, (r >> 16) as u16];
            let mpnmc = r & (1 << 32) != 0;
            let f = FlowState {
                rpt_new: r & (1 << 33) != 0,
                xcc: ((r >> 34) & 3) as u8,
                loop_back: ((r >> 36) & 3) as u8,
                branch_cat: ((r >> 38) % 4) as u8,
                st3_bit: r & (1 << 40) != 0,
                brc_seen: brc,
                brc_age: [u8::MAX; 2],
                mpnmc_seen: mpnmc,
                mpnmc_age: u8::MAX,
                mpnmc_mmr: r & (1 << 41) != 0,
                ibq: [(r >> 42) as u32 & 0xFF, (r >> 42) as u32 & 0xFF],
            };
            assert!(steady(&f, brc, mpnmc));
            for (last, n, branched) in [(0, 1, false), (1, 2, true), (2, 1, true), (3, 2, false), (3, 1, true)] {
                let mut g = f;
                assert_eq!(remember(&mut g, brc, mpnmc, last, n, branched), (false, 0, false));
                assert_eq!(g, f);
            }
        }
    }
}
