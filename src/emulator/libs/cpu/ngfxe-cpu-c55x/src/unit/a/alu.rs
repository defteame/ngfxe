// SPDX-License-Identifier: MPL-2.0

//! The A-unit ALU: `AADD`/`ASUB`/`AMOV TAx, TAy` and `P8, TAx` (SPRU374G pp. 5-2, 5-68, 5-81), `AMOV D16, TAx`
//! (5-71), `AADD K8, SP` (5-6), `AMAR Smem` (5-54), `AMAR Xmem, Ymem, Cmem` (5-57); the bit-field comparison that
//! feeds TCx there, `BAND Smem, k16` (5-89) \[C:doc\].

use crate::bus::C55xBus;
use crate::exec::{Exec, field};
use crate::fault::Fault;
use crate::predecode::Op;
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::Table;
use crate::unit::ea::{self, Ptr};

use super::{Ta, ta, ta_get, ta_set};

/// The A-unit ALU's rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- the A-unit ALU: AADD/ASUB/AMOV (SPRU374G pp. 5-2, 5-68, 5-81); each has a second opcode for the other
    // position of a parallel pair
    t.on("0001010E SSSSxxxx DDDD0000", |x, o| a_add(x, o, false));
    t.on("0001010E SSSSxxxx DDDD1000", |x, o| a_add(x, o, false));
    t.on("0001010E SSSSxxxx DDDD0010", |x, o| a_add(x, o, true));
    t.on("0001010E SSSSxxxx DDDD1010", |x, o| a_add(x, o, true));
    t.on("0001010E SSSSxxxx DDDD0001", amov_ta);
    t.on("0001010E SSSSxxxx DDDD1001", amov_ta);
    t.on("0001010E PPPPPPPP DDDD0100", |x, o| a_add_p8(x, o, false));
    t.on("0001010E PPPPPPPP DDDD1100", |x, o| a_add_p8(x, o, false)); // not-a-model-name: an opcode bit pattern
    t.on("0001010E PPPPPPPP DDDD0110", |x, o| a_add_p8(x, o, true));
    t.on("0001010E PPPPPPPP DDDD1110", |x, o| a_add_p8(x, o, true)); // not-a-model-name: an opcode bit pattern
    t.on("0001010E PPPPPPPP DDDD0101", amov_p8);
    t.on("0001010E PPPPPPPP DDDD1101", amov_p8); // not-a-model-name: an opcode bit pattern
    t.on("01110111 AAAAAAAA AAAAAAAA DDDDxxxx", amov_d16);
    t.on("0100111E KKKKKKKK", aadd_k8_sp);
    t.on("10110100 MMMMMMMM", amar);
    t.on("10000101 mmmmmmnn nnnn10cc xxxxxxxx", amar3);
    t.on("11110010 MMMMMMMM kkkkkkkk kkkkkkkk", |x, o| band(x, o, Mode::Tc1));
    t.on("11110011 MMMMMMMM kkkkkkkk kkkkkkkk", |x, o| band(x, o, Mode::Tc2));
}

/// Moves destination `t` by `delta` as `AADD`/`ASUB` do: an AR whose ARnLC is set moves inside its circular buffer
/// under SPRU371F §6.11.2's rules ([`ea::circ_check`]), anything else modulo 64K (SPRU374G pp. 5-3, 5-82) \[C:doc\].
fn move_ta<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, t: Ta, delta: i32) -> Result<(), Stop> {
    let v = ta_get(x.r(), t);
    let n = match t {
        Ta::Ar(n) if x.mode(Mode::arlc(n)) => {
            let (bk, _) = ea::buffer(x.r(), x.mode(Mode::C54cm), Ptr::Ar(n));
            ea::circ_check(x.cfg().page, v, delta, bk, true)?;
            ea::circ_step(v, delta, bk)
        }
        _ => v.wrapping_add(delta as u16),
    };
    ta_set(x, t, n);
    Ok(())
}

/// `AADD TAx, TAy` / `ASUB TAx, TAy`: TAy ± TAx, TAx signed.
fn a_add<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let (s, d) = (ta(o.f(b'S'))?, ta(o.f(b'D'))?);
    let v = i32::from(ta_get(x.r(), s) as i16);
    move_ta(x, d, if sub { -v } else { v })
}

/// The unsigned `P8` of `AADD`/`ASUB`/`AMOV P8, TAx` (the mutation tests' sign fault sign-extends it).
fn p8<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, o: &Op<B>) -> i32 {
    if x.fault(Fault::OffsetSign) {
        o.fs(b'P')
    } else {
        o.f(b'P') as i32
    }
}

/// `AADD P8, TAx` / `ASUB P8, TAx`.
fn a_add_p8<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let d = ta(o.f(b'D'))?;
    let k = p8(x, o);
    move_ta(x, d, if sub { -k } else { k })
}

/// `AMOV TAx, TAy` (p. 5-69): a plain move, no circular management ("affected by none").
fn amov_ta<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (s, d) = (ta(o.f(b'S'))?, ta(o.f(b'D'))?);
    let v = ta_get(x.r(), s);
    ta_set(x, d, v);
    Ok(())
}

/// `AMOV P8, TAx` (p. 5-70): the unsigned P8.
fn amov_p8<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = ta(o.f(b'D'))?;
    let k = p8(x, o);
    ta_set(x, d, k as u16);
    Ok(())
}

/// `AMOV D16, TAx` (p. 5-71).
fn amov_d16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = ta(o.f(b'D'))?;
    ta_set(x, d, o.f(b'A') as u16);
    Ok(())
}

/// `AADD K8, SP` (p. 5-6): SP plus the sign-extended constant, and SSP too in revision 2's 32-bit configuration
/// \[C:doc\]. The Lead3 (the MDP page model) moves SP alone \[D\]: in its 32-bit configuration SSP follows the stack
/// operations (pushes, pops, calls, returns, the interrupt context), never a write of SP. The memory-mapped write and
/// `MOV TAx, SP` leave SSP in both models (Table 4-2's note; the `MOV` pages name no SSP). The firmware decides, as it
/// does wherever it contradicts a revision-2 manual on a core property:
///
/// - the compiled handler of vector 10 (A 04.08 `0x01DA42`, every build) aligns SP around a call with
///   `AND #0FFFEh, mmap(@SP)` and `AADD #1, SP` and restores it with `MOV TAx, SP`; it returns to its interrupted
///   context, for either parity of SP, only if those three writes of SP move SSP alike, all of them or none; vector
///   9's handler (`0x01E12C`), which aligns and restores without the `AADD`, agrees;
/// - with all of them moving SSP, the system stack stays a fixed distance above SP (75 words on A 04.08), and in
///   `main`'s 518-word frame (`0x42422B`, `ADD #-206h, mmap(@SP)`) a callee's return address lands on the local the
///   loop around the call (`0x424307`) reads back: the firmware would corrupt its own data;
///
/// so none of them does. The manuals' reading (the `AADD` alone moving SSP) leaves vector 10 returning a word off its
/// system stack, to page 0.
fn aadd_k8_sp<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let k = o.fs(b'K') as i16;
    if x.cfg().page == crate::config::PageModel::Lead3Mdp {
        let sp = x.r().sp();
        x.wrote(field::SP);
        x.put_sp(sp.wrapping_add(k as u16));
    } else {
        x.move_sp(k);
    }
    Ok(())
}

/// `AMAR Smem` (p. 5-54).
fn amar<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    ea::modify(x, o)
}

/// `AMAR Xmem, Ymem, Cmem` (p. 5-57).
fn amar3<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    ea::modify3(x, o)
}

/// `BAND Smem, k16, TCx` (p. 5-89): TCx = 1 when the word and the mask share a set bit.
fn band<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, tc: Mode) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.read16(ea)?;
    x.set_mode(tc, v & (o.f(b'k') as u16) != 0);
    Ok(())
}
