// SPDX-License-Identifier: MPL-2.0

//! **The P unit's rows** (`ngfxe_cpu_c55x::unit::p` registers them): `NOP`, the status bits' `BSET`/`BCLR k4`, the
//! branches, calls and returns (the two stack configurations with two stacks, `RETI`), `BCC` on a pointer's modification and
//! on a compare, the repeats (`RPT`, `RPTB`/`RPTBLOCAL`, `RPTADD`/`RPTSUB CSR`).

use super::*;
use ngfxe_cpu_c55x::cost::CostClass;

/// A label's target (`unit::p::flow::target`): `L` signed from the bundle's end, `l` unsigned, `P` absolute.
fn target<B: C55xBus>(t: &Tx, o: &Op<B>) -> i64 {
    let next = t.bundle.next;
    let v = if o.has(b'L') {
        next.wrapping_add(o.fs(b'L') as u32)
    } else if o.has(b'l') {
        next.wrapping_add(o.f(b'l'))
    } else {
        o.f(b'P')
    };
    i64::from(v & 0xFF_FFFF)
}

/// `BSET`/`BCLR k4, STx_55` (`Exec::set_status_bit`, `store_status`): one bit of a status register, the read-only bits
/// kept. A change of INTM flips the INTM window's values in flight (six boundaries, the bundle's own `after` shifting
/// one out: `ngfxe_cpu_c55x::regs::INTM_FLIP`); a clear ends the block, the next boundary being the dispatcher's to
/// judge. `ST3_55` (the cache's bits, MPNMC, the idle handshake) and the bits whose writes have side effects (CACLR,
/// CBERR, BRAF) are the interpreter's.
fn status_bit(t: &mut Tx, reg: u8, bit: u8, set: bool) -> Translated<()> {
    use ngfxe_cpu_c55x::status::{self, Place};
    let layout = t.opts.model.status();
    let here = Place::At { reg, bit };
    let at = |m: Mode| status::place(layout, m) == here;
    // ST3_55's bits too (`bit_st`'s `st3_bit` matters only to MPNMC's tripwire memory, and MPNMC is refused below):
    // the cache's bits and MPNMC have side effects
    if [
        Mode::Caclr,
        Mode::Cberr,
        Mode::Braf,
        Mode::Caen,
        Mode::Cafrz,
        Mode::Mpnmc,
    ]
    .into_iter()
    .any(at)
    {
        return Err(no("a status bit whose write has side effects"));
    }
    if t.rev2() && set && at(Mode::C54cm) {
        return Err(no(C54X));
    }
    let m = 1i64 << bit;
    if status::read_only(reg) & (1 << bit) != 0 {
        // kept: the write changes nothing
        return Ok(());
    }
    if reg == 0 {
        if bit < 9 {
            // ST0_55's DP field is DP(15-7)
            let dp = t.rd(Field::DP);
            let b = 1i64 << (7 + bit);
            let n = if set {
                t.b.or(dp, Val::C(b))
            } else {
                t.b.and(dp, Val::C(!b & 0xFFFF))
            };
            t.wr(Field::DP, n);
        } else {
            let s = t.rd(Field::ST0);
            let n = if set {
                t.b.or(s, Val::C(m))
            } else {
                t.b.and(s, Val::C(!m & 0xFFFF))
            };
            t.wr(Field::ST0, n);
            t.member().st0_mask |= 1 << bit;
        }
        return Ok(());
    }
    let f = Field::ST[usize::from(reg)];
    let Val::C(s) = t.rd(f) else {
        return Err(no("a status register not known at translation"));
    };
    let n = if set { s | m } else { s & !m & 0xFFFF };
    if at(Mode::Intm) {
        let (before, after) = (s & m != 0, n & m != 0);
        if before != after {
            // SPRU371F §2.10.2.8: the change reaches acceptance five packets on, either way (`store_status`)
            let flip = i64::from(ngfxe_cpu_c55x::regs::INTM_FLIP);
            let w = match t.rd(Field::INTM_WINDOW) {
                Val::C(w) => Val::C(w ^ flip),
                w => t.b.xor(w, Val::C(flip)),
            };
            t.wr(Field::INTM_WINDOW, w);
        }
        if before && !after {
            t.bundle.end_after = true;
        }
    }
    t.wr(f, Val::C(n));
    Ok(())
}

/// Whether the stack configuration's calls keep the return address in RETA and the loop context in CFCT (the fast return,
/// `StackMode::fast_return`). The 32-bit stack's are the interpreter's.
fn fast_return(t: &Tx) -> Translated<bool> {
    match t.key.stack {
        ngfxe_cpu_c55x::StackMode::DualFast => Ok(true),
        ngfxe_cpu_c55x::StackMode::DualSlow => Ok(false),
        ngfxe_cpu_c55x::StackMode::Single32 => Err(no("a call or a return on the 32-bit stack")),
    }
}

/// [`Tx::rets`]' entry of a call whose saved words the block does not know (a fast return's, RETA or CFCT from before it).
const UNKNOWN_SAVE: (u32, i64) = (u32::MAX, 0);

/// A call's save (`flow::save_return`): SP and SSP down by one, `ctx:ret(23-16)` on the system stack, `ret(15-0)` on the data
/// stack, the loop context cleared. The fast return saves CFCT and RETA there instead and keeps the new return address and
/// context in them.
fn call_effects(t: &mut Tx) -> Translated<()> {
    let fast = fast_return(t)?;
    let ret = i64::from(t.bundle.next & 0xFF_FFFF);
    let Val::C(ctx) = t.rd(Field::LOOP_CTX) else {
        return Err(no("the loop context unknown"));
    };
    let sph = t.rd(Field::SPH);
    let (sp, ssp) = (t.rd(Field::SP), t.rd(Field::SSP));
    let sp1 = t.b.sub(sp, Val::C(1));
    let sp1 = t.b.zext(sp1, 16);
    let ssp1 = t.b.sub(ssp, Val::C(1));
    let ssp1 = t.b.zext(ssp1, 16);
    let (ad, as_) = (t.data(sph, sp1)?, t.data(sph, ssp1)?);
    let (data, system, saved) = if fast {
        let (reta, cfct) = (t.rd(Field::RETA), t.rd(Field::CFCT));
        let saved = match (reta, cfct) {
            (Val::C(r), Val::C(c)) => (r as u32, ((c & 0xFF) << 8) | ((r >> 16) & 0xFF)),
            _ => UNKNOWN_SAVE,
        };
        let data = t.b.and(reta, Val::C(0xFFFF));
        let hi = t.b.shru(reta, 16);
        let hi = t.b.and(hi, Val::C(0xFF));
        let c = t.b.shl(cfct, 8);
        (data, t.b.or(c, hi), saved)
    } else {
        let sys = ((ctx & 0xFF) << 8) | ((ret >> 16) & 0xFF);
        (Val::C(ret & 0xFFFF), Val::C(sys), (ret as u32, sys))
    };
    t.wr_ad(Field::SP, sp1);
    t.wr_ad(Field::SSP, ssp1);
    t.bundle.call_push = Some(saved);
    t.write(as_, system)?;
    t.write(ad, data)?;
    if fast {
        t.wr(Field::RETA, Val::C(ret));
        t.wr(Field::CFCT, Val::C(ctx & 0xFF));
    }
    t.wr(Field::LOOP_CTX, Val::C(0));
    if t.calls_in_loops() {
        // a conditional call's context after it, the cleared or the one before: no single repeat set up
        // (`Tx::setup_due`)
        t.bundle.no_setup = true;
    }
    Ok(())
}

/// A return's restore (`flow::restore_return`): the system stack's word then the data stack's, SP and SSP up by one, the loop
/// context restored (`rpt::restored`'s rules guarded; a restored block repeat is left to the interpreter, which computes its
/// queue). The slow return's address and context are the stacks' words; the fast return's RETA and CFCT, which then take
/// those. Returns the return address.
fn ret_effects(t: &mut Tx, follow: bool, taken: Option<Val>) -> Translated<Val> {
    let fast = fast_return(t)?;
    let kept = if fast {
        // copies: both registers are written below
        let (reta, cfct) = (t.rd(Field::RETA), t.rd(Field::CFCT));
        Some((t.b.copy(reta), t.b.copy(cfct)))
    } else {
        None
    };
    let sph = t.rd(Field::SPH);
    let (sp, ssp) = (t.rd(Field::SP), t.rd(Field::SSP));
    let (as_, ad) = (t.data(sph, ssp)?, t.data(sph, sp)?);
    let mut s = t.read(as_);
    let mut d = t.read(ad);
    if let Some((ra, sys)) = if follow { t.ret_top() } else { None }
        && (ra, sys) != UNKNOWN_SAVE
    {
        // the return from a call the block followed: the words it saved, guarded; then all is known
        let a = t.b.eq(s, Val::C(sys));
        let b = t.b.eq(d, Val::C(i64::from(ra) & 0xFFFF));
        let ok = t.b.and(a, b);
        t.guard(ok)?;
        (s, d) = (Val::C(sys), Val::C(i64::from(ra) & 0xFFFF));
    }
    let word_ctx = t.b.shru(s, 8);
    let ctx = kept.map_or(word_ctx, |(_, cfct)| cfct);
    // the restored context guarded to hold no block repeat and no single repeat (`rpt::restored` then drops bits 5-4
    // alone), so the loop context after the return is 0, a constant the block and its exit's key hold (else only the
    // run knows it, and the next bundle's fetch and set-up and the successor's key are unknown). With calls inside
    // loops (`Tx::calls_in_loops`), external levels may come back running (codes 0, 2 and 7: no local loop, so the
    // queue stays empty; no single repeat): the context then a value of the run unless the block followed the call,
    // and a conditional return's guard holds only where it returns
    let calls = t.calls_in_loops();
    let ok = if calls {
        let single = t.b.and(ctx, Val::C(i64::from(SINGLE | COND)));
        let no_single = t.b.eqz(single);
        let code = t.b.and(ctx, Val::C(i64::from(BLOCK)));
        let none = t.b.eqz(code);
        let one = t.b.eq(code, Val::C(2));
        let two = t.b.eq(code, Val::C(7));
        let ext = t.b.or(none, one);
        let ext = t.b.or(ext, two);
        let ok = t.b.and(no_single, ext);
        match taken {
            Some(c) => {
                let stays = t.b.eqz(c);
                t.b.or(ok, stays)
            }
            None => ok,
        }
    } else {
        let rest = t.b.and(ctx, Val::C(i64::from(SINGLE | COND | BLOCK)));
        t.b.eqz(rest)
    };
    t.guard(ok)?;
    let restored = if calls {
        // no single repeat set up after it, the queue empty (`Tx::setup_due`)
        t.bundle.no_setup = true;
        let c = t.b.and(ctx, Val::C(i64::from(BLOCK)));
        t.b.copy(c)
    } else {
        Val::C(0)
    };
    let hi = t.b.and(s, Val::C(0xFF));
    let hi = t.b.shl(hi, 16);
    let word_ret = t.b.or(hi, d);
    let sp1 = t.b.add(sp, Val::C(1));
    let sp1 = t.b.zext(sp1, 16);
    let ssp1 = t.b.add(ssp, Val::C(1));
    let ssp1 = t.b.zext(ssp1, 16);
    t.wr_ad(Field::SP, sp1);
    t.wr_ad(Field::SSP, ssp1);
    t.wr(Field::LOOP_CTX, restored);
    let Some((reta, _)) = kept else { return Ok(word_ret) };
    t.wr(Field::RETA, word_ret);
    t.wr(Field::CFCT, word_ctx);
    Ok(reta)
}

/// `Exec::pop_both` (a return's restore, `RETI`'s, `POPBOTH`): the words at the system and the data stacks' tops (SPH:SSP, then
/// SPH:SP), then SP and SSP up by one; returns (the data stack's, the system stack's).
pub(super) fn pop_both(t: &mut Tx) -> Translated<(Val, Val)> {
    let sph = t.rd(Field::SPH);
    let (sp, ssp) = (t.rd(Field::SP), t.rd(Field::SSP));
    let (as_, ad) = (t.data(sph, ssp)?, t.data(sph, sp)?);
    let s = t.read(as_);
    let d = t.read(ad);
    let sp1 = t.b.add(sp, Val::C(1));
    let sp1 = t.b.zext(sp1, 16);
    let ssp1 = t.b.add(ssp, Val::C(1));
    let ssp1 = t.b.zext(ssp1, 16);
    t.wr_ad(Field::SP, sp1);
    t.wr_ad(Field::SSP, ssp1);
    Ok((d, s))
}

/// The P unit's rows, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, acs, src, .. } = d;
    let made: Translated<()> = match bits {
        "0010000E" | "0101111E 10000000" => Ok(()),
        // BCLR/BSET k4, STx_55 (`p::bit_st`, `Exec::set_status_bit`)
        "0100011E kkkk0000" | "0100011E kkkk0001" | "0100011E kkkk0010" | "0100011E kkkk0011" | "0100011E kkkk0100"
        | "0100011E kkkk0101" | "0100011E kkkk0110" | "0100011E kkkk0111" => {
            let code = bits.as_bytes()[bits.len() - 4..]
                .iter()
                .fold(0u8, |a, &c| a << 1 | u8::from(c == b'1'));
            status_bit(t, code >> 1, (o.f(b'k') & 15) as u8, code & 1 == 1)
        }
        "0100101E 0LLLLLLL" | "0000011E LLLLLLLL LLLLLLLL" => {
            let tg = target(t, o);
            t.charge_flow(CostClass::Branch, Val::C(1), Val::C(tg), CostClass::Branch)
        }
        // B P24 (the far branch's dearer class; under C54CM it clears BRAF, `flow::far`: the interpreter's)
        "01101010 PPPPPPPP PPPPPPPP PPPPPPPP" => {
            if t.mode(Mode::C54cm)? {
                return Err(no("a far branch under C54CM (BRAF)").into());
            }
            let tg = target(t, o);
            t.charge_flow(CostClass::BranchFar, Val::C(1), Val::C(tg), CostClass::BranchFar)
        }
        "01100lll lCCCCCCC" | "0000010E xCCCCCCC LLLLLLLL" | "01101101 xCCCCCCC LLLLLLLL LLLLLLLL" => {
            let c = cond(t, o.f(b'C'))?;
            let tg = target(t, o);
            t.charge_flow(CostClass::CondTaken, c, Val::C(tg), CostClass::CondNotTaken)
        }
        // BCC P24, cond (`flow::bcc` with the far class)
        "01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP" => {
            let c = cond(t, o.f(b'C'))?;
            let tg = target(t, o);
            t.charge_flow(CostClass::CondTakenFar, c, Val::C(tg), CostClass::CondNotTaken)
        }
        // B ACx (`flow::branch_acc`): ACx's 24 bits, a target known only as the block runs
        "10010001 xxxxxxss" => {
            let a = ac(t, acs);
            let tg = t.b.and(a, Val::C(0xFF_FFFF));
            let tg = t.b.copy(tg);
            t.charge_flow(CostClass::BranchInd, Val::C(1), tg, CostClass::BranchInd)
        }
        // RPT k8, RPT k16, RPT CSR (`rpt::single`): RPTC loaded, the single repeat marked
        "0100110E kkkkkkkk" | "0000110E kkkkkkkk kkkkkkkk" | "0100100E xxxxx000" => {
            let count = if bits.starts_with("0100100E") {
                t.rd(Field::CSR)
            } else {
                Val::C(i64::from(o.f(b'k') as u16))
            };
            let lc = t.rd(Field::LOOP_CTX);
            let Val::C(lc) = lc else {
                return Err(no("the loop context unknown").into());
            };
            t.wr(Field::RPTC, count);
            t.wr(
                Field::LOOP_CTX,
                Val::C((lc & !i64::from(SINGLE | COND)) | i64::from(SINGLE)),
            );
            t.bundle.repeat_set = true;
            Ok(())
        }
        // RPTCC k8, cond (`rpt::rptcc`): RPTC's high byte the condition, its low byte the count; the conditional
        // single repeat marked
        "0000000E xCCCCCCC kkkkkkkk" => {
            let count = i64::from(o.f(b'C') & 0x7F) << 8 | i64::from(o.f(b'k') & 0xFF);
            let Val::C(lc) = t.rd(Field::LOOP_CTX) else {
                return Err(no("the loop context unknown").into());
            };
            t.wr(Field::RPTC, Val::C(count));
            t.wr(
                Field::LOOP_CTX,
                Val::C((lc & !i64::from(SINGLE | COND)) | i64::from(SINGLE | COND)),
            );
            t.bundle.repeat_set = true;
            Ok(())
        }
        // RPTBLOCAL, RPTB (`rpt::rptb`): the loop's addresses, its level
        "0100101E 1lllllll" | "0000111E llllllll llllllll" => {
            let local = bits.starts_with("0100101E");
            t.bundle.repeat_set = true;
            let start = t.bundle.next & 0xFF_FFFF;
            let end = start.wrapping_add(o.f(b'l')) & 0xFF_FFFF;
            if t.mode(Mode::C54cm)? {
                return Err(no("C54CM's block repeat").into());
            }
            let Val::C(lc) = t.rd(Field::LOOP_CTX) else {
                return Err(no("the loop context unknown").into());
            };
            let lc = lc as u8;
            // `rpt::rptb`'s level (`Levels::push`): the interpreter stops at a third, or at an external loop inside a
            // local one
            let kind = if local { Kind::Local } else { Kind::External };
            let pushed = Levels::of(lc).and_then(|l| l.push(kind));
            let Ok((level, lv, code)) = pushed.and_then(|(level, lv)| Ok((usize::from(level), lv, lv.code()?))) else {
                return Err(no("a block repeat's level the translator does not take").into());
            };
            t.wr(Field::LOOP_CTX, Val::C(i64::from((lc & !BLOCK) | code)));
            t.wr(Field::RSA[level], Val::C(i64::from(start)));
            t.wr(Field::REA[level], Val::C(i64::from(end)));
            if level == 1 {
                // the live BRS1: a pair's first member's write of it whatever its phase
                if t.cur == 1
                    && t.m[0]
                        .writes
                        .iter()
                        .any(|w| matches!(w, super::super::Wr::Reg(f, _) if *f == Field::BRS1))
                {
                    return Err(no("BRS1 written beside the block repeat that loads BRC1 from it").into());
                }
                let b = t.rd(Field::BRS1);
                t.wr(Field::BRC[1], b);
                t.wr(Field::BRC_SEEN[1], b);
            }
            // the queue a local loop occupies (`rpt::queue`): the outermost local level's, when it is this one
            if lv.local() == Some(level) {
                let a = start & !3;
                t.wr(Field::IBQ[0], Val::C(i64::from(a)));
                t.wr(Field::IBQ[1], Val::C(i64::from(a + 64)));
            }
            if local {
                t.local_check = Some((start, end));
            }
            Ok(())
        }
        // CALL L16, CALL P24: the return address and the loop context saved
        "0000100E LLLLLLLL LLLLLLLL" | "01101100 PPPPPPPP PPPPPPPP PPPPPPPP" => {
            if bits.starts_with("01101100") && t.mode(Mode::C54cm)? {
                return Err(no("a far call under C54CM (BRAF)").into());
            }
            let tg = target(t, o);
            call_effects(t)?;
            let class = if bits.starts_with("01101100") {
                CostClass::CallFar
            } else {
                CostClass::Call
            };
            t.charge_flow(class, Val::C(1), Val::C(tg), class)
        }
        // CALLCC L16, cond; CALLCC P24, cond (`flow::callcc`: no BRAF change)
        "01101110 xCCCCCCC LLLLLLLL LLLLLLLL" | "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP" => {
            let c = cond(t, o.f(b'C'))?;
            let tg = target(t, o);
            let mark = t.mark();
            call_effects(t)?;
            t.conditional_since(mark, c);
            let class = if bits.starts_with("01101001") {
                CostClass::CallFar
            } else {
                CostClass::Call
            };
            t.charge_flow(class, c, Val::C(tg), CostClass::CondNotTaken)
        }
        // CALL ACx (`flow::call_acc`): a target known only as the block runs
        "10010010 xxxxxxss" => {
            let a = ac(t, acs);
            let tg = t.b.and(a, Val::C(0xFF_FFFF));
            let tg = t.b.copy(tg);
            call_effects(t)?;
            t.charge_flow(CostClass::CallInd, Val::C(1), tg, CostClass::CallInd)
        }
        // RET: the return address and the loop context restored
        "0100100E xxxxx100" => {
            let tg = ret_effects(t, true, None)?;
            t.charge_flow(CostClass::Return, Val::C(1), tg, CostClass::Return)
        }
        // RETI (`intr::reti`): the return address and the loop context, then ST1_55 and DBSTAT, then ST2_55 and
        // ST0_55's flags from the stacks (the read-only bits kept, the INTM window ended); the block ends there, since
        // restoring INTM changes what an entry is checked by
        "0100100E xxxxx101" => {
            let tg = ret_effects(t, false, None)?;
            let (st1, dbstat) = pop_both(t)?;
            let (st2, st0) = pop_both(t)?;
            for (i, v) in [(1u8, st1), (2u8, st2)] {
                let f = Field::ST[usize::from(i)];
                let ro = i64::from(ngfxe_cpu_c55x::status::read_only(i));
                let s = t.rd(f);
                let keep = t.b.and(s, Val::C(ro));
                let take = t.b.and(v, Val::C(!ro & 0xFFFF));
                let n = t.b.or(keep, take);
                t.wr(f, n);
            }
            let s0 = t.b.and(st0, Val::C(0xFE00));
            t.wr(Field::ST0, s0);
            t.member().st0_mask |= 0xFE00;
            t.wr(Field::DBSTAT, dbstat);
            t.wr(Field::INTM_WINDOW, Val::C(0));
            t.bundle.end_after = true;
            t.charge_flow(CostClass::ReturnInt, Val::C(1), tg, CostClass::ReturnInt)
        }
        // RETCC cond
        "0000001E xCCCCCCC xxxxxxxx" => {
            let c = cond(t, o.f(b'C'))?;
            let mark = t.mark();
            let tg = ret_effects(t, false, Some(c))?;
            t.conditional_since(mark, c);
            t.charge_flow(CostClass::Return, c, tg, CostClass::CondNotTaken)
        }
        // BCC L16, ARn_mod != #0 (`flow::bcc_ar`): the operand's pointer modified whatever the outcome
        "11111100 MMMMMMMM LLLLLLLL LLLLLLLL" => {
            let Some(ngfxe_isa_c55x::operand::MemMode::Ar { n, code }) = o.mem_form() else {
                return Err(no("BCC ARn_mod without an AR operand").into());
            };
            let arf = Field::AR[usize::from(n & 7)];
            let before = t.rd(arf);
            ea::modify(t, o)?;
            let pre = code == 0b0111 || (!t.mode(Mode::Arms)? && matches!(code, 0b1100 | 0b1101));
            let v = if pre { t.rd(arf) } else { before };
            let c = t.b.ne(v, Val::C(0));
            let tg = target(t, o);
            t.charge_flow(CostClass::CondTaken, c, Val::C(tg), CostClass::CondNotTaken)
        }
        // BCC[U] L8, src RELOP K8 (`compare_branch`)
        "01101111 SSSSRRxu KKKKKKKK LLLLLLLL" => {
            let uns = o.f(b'u') == 1;
            let k = o.f(b'K') & 0xFF;
            let (s, kv) = match src {
                Reg::Ac(n) => {
                    let v = ac(t, n);
                    let wide = t.mode(Mode::M40)? || t.mode(Mode::C54cm)?;
                    let kv = if uns { i64::from(k) } else { i64::from(k as u8 as i8) };
                    let s = match (wide, uns) {
                        (true, false) => t.b.sext(v, 40),
                        (true, true) => t.b.and(v, Val::C(M40)),
                        (false, false) => t.b.sext(v, 32),
                        (false, true) => t.b.zext(v, 32),
                    };
                    (s, kv)
                }
                r => {
                    let v = reg16(t, r);
                    if uns {
                        (v, i64::from(k))
                    } else {
                        (t.b.sext(v, 16), i64::from(k as u8 as i8))
                    }
                }
            };
            let kv = Val::C(kv);
            let c = match o.f(b'R') & 3 {
                0 => t.b.eq(s, kv),
                1 => t.b.lts(s, kv),
                2 => t.b.ge_s(s, kv),
                _ => t.b.ne(s, kv),
            };
            let tg = target(t, o);
            t.charge_flow(CostClass::CompareTaken, c, Val::C(tg), CostClass::CompareNotTaken)
        }
        // RPTADD CSR, TAx; RPTADD CSR, k4; RPTSUB CSR, k4 (`rpt::rptadd_reg`, `rpt_csr_k`): `RPT CSR`'s single repeat,
        // then CSR moved
        "0100100E SSSSx001" | "0100100E kkkkx010" | "0100100E kkkkx011" => {
            let csr = t.rd(Field::CSR);
            let d = if bits.ends_with("x001") {
                let r = Reg::of(o.f(b'S'));
                if r.is_acc() {
                    return Err(no("RPTADD CSR, TAx names an accumulator (the interpreter stops)").into());
                }
                reg16(t, r)
            } else if bits.ends_with("x010") {
                Val::C(i64::from(o.f(b'k') as u16 & 15))
            } else {
                Val::C(-i64::from(o.f(b'k') as u16 & 15))
            };
            let Val::C(lc) = t.rd(Field::LOOP_CTX) else {
                return Err(no("the loop context unknown").into());
            };
            t.wr(Field::RPTC, csr);
            t.wr(
                Field::LOOP_CTX,
                Val::C((lc & !i64::from(SINGLE | COND)) | i64::from(SINGLE)),
            );
            t.bundle.repeat_set = true;
            let n = t.b.add(csr, d);
            let n = t.b.zext(n, 16);
            t.wr(Field::CSR, n);
            Ok(())
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
