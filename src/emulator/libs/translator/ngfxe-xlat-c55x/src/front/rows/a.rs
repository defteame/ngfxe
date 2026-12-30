// SPDX-License-Identifier: MPL-2.0

//! **The A unit's rows** (`ngfxe_cpu_c55x::unit::a` registers them): the A-unit ALU (`AADD`/`ASUB`/`AMOV`, `AADD K8,
//! SP`, `BAND`), the CPU registers' loads and stores, the data moves (memory to memory, the bytes, `DELAY`, `SWAP`),
//! the stack, the bits of registers and memory (`BSET`/`BCLR`/`BNOT`/`BTST` and their kin); in three functions by the
//! core's families ([`registers`], [`moves`], [`bit_ops`]), since one function's stack frame would pass clippy's
//! threshold.

use super::*;

/// Whether data address `a` is an MMR's or a port's (no byte, no next word, no move of SP reaches them).
fn is_special(t: &Tx, a: Val) -> bool {
    matches!(a, Val::C(x) if x & MMR_TAG != 0) || t.io_kind(a).is_some() || t.is_far(a)
}

/// `load_reg`: a 16-bit value into a generic register, an accumulator extended by SXMD.
pub(super) fn load_reg(t: &mut Tx, r: Reg, v: Val) -> Translated<()> {
    match r {
        Reg::Ac(n) => {
            let e = extend16(t, v)?;
            acc_set(t, n, e);
        }
        Reg::T(n) => set_t(t, n, v),
        Reg::Ar(n) => set_ar(t, n, v),
    }
    Ok(())
}

/// The register-bit number `bit` (a value) of a register (`a::reg_bit`): an accumulator's six LSBs, in range when at
/// most 39; a T or AR register's four.
fn reg_bit(t: &mut Tx, r: Reg, addr: Val) -> (Val, Val) {
    match r {
        Reg::Ac(_) => {
            let b = t.b.and(addr, Val::C(0x3F));
            let ok = t.b.bin(ngfxe_xlat::ir::Bin::LeU, b, Val::C(39));
            (b, ok)
        }
        _ => (t.b.and(addr, Val::C(15)), Val::C(1)),
    }
}

/// A register's value for its bits (`a::reg_value`).
fn reg_value(t: &mut Tx, r: Reg) -> Val {
    match r {
        Reg::Ac(n) => ac(t, n),
        other => reg16(t, other),
    }
}

/// What a bit manipulation does (`a::BitOp`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum BitOp {
    Set,
    Clear,
    Not,
}

/// `BitOp::apply` with a bit number that is a value.
fn apply_bit(t: &mut Tx, op: BitOp, v: Val, bit: Val) -> Val {
    let one = t.b.bin(ngfxe_xlat::ir::Bin::Shl, Val::C(1), bit);
    match op {
        BitOp::Set => t.b.or(v, one),
        BitOp::Clear => {
            let m = t.b.xor(one, Val::C(-1));
            t.b.and(v, m)
        }
        BitOp::Not => t.b.xor(v, one),
    }
}

/// A data page register's bits (`Exec::set_page`).
const PAGE_BITS: i64 = ngfxe_cpu_c55x::regs::PAGE_MASK as i64;
/// PDP's bits (`Exec::set_page`).
const PDP_BITS: i64 = ngfxe_cpu_c55x::regs::PDP_MASK as i64;

/// The word `v` of the operand at `a` copied to the next one in its page (`DELAY`'s, `MACMZ`'s).
///
/// # Errors
/// An MMR or a port.
pub(super) fn delay(t: &mut Tx, a: Val, v: Val) -> Translated<()> {
    if is_special(t, a) {
        return Err(no("DELAY of an MMR or in I/O space"));
    }
    let n = t.b.add(a, Val::C(1));
    let n = t.b.zext(n, 16);
    let page = t.page_of(a);
    let next = t.data(page, n)?;
    t.write(next, v)
}

/// The 32-bit stack is the interpreter's.
pub(super) fn no_single32(t: &Tx) -> Translated<()> {
    if t.key.stack == ngfxe_cpu_c55x::StackMode::Single32 {
        return Err(no("the 32-bit stack"));
    }
    Ok(())
}

/// A push's slot under `s`: `s` − 1 on 16 bits and its data address (the caller moves SP).
fn push_slot(t: &mut Tx, sph: Val, s: Val) -> Translated<(Val, Val)> {
    let n = t.b.sub(s, Val::C(1));
    let n = t.b.zext(n, 16);
    let a = t.data(sph, n)?;
    Ok((n, a))
}

/// A pop's word at `s`, and `s` + 1 on 16 bits (the caller moves SP).
fn pop_slot(t: &mut Tx, sph: Val, s: Val) -> Translated<(Val, Val)> {
    let a = t.data(sph, s)?;
    let v = t.read(a);
    let n = t.b.add(s, Val::C(1));
    Ok((v, t.b.zext(n, 16)))
}

/// Two pushes' slots under SP, both formed before the caller moves SP: the data addresses of SP − 1 and SP − 2, and
/// SP − 2 on 16 bits.
fn push_two(t: &mut Tx, sph: Val) -> Translated<(Val, Val, Val)> {
    let sp = t.rd(Field::SP);
    let s1 = t.b.sub(sp, Val::C(1));
    let s1 = t.b.zext(s1, 16);
    let s2 = t.b.sub(sp, Val::C(2));
    let s2 = t.b.zext(s2, 16);
    let (a1, a2) = (t.data(sph, s1)?, t.data(sph, s2)?);
    Ok((a1, a2, s2))
}

/// Two pops' words, at SP and SP + 1, and SP + 2 on 16 bits (the caller moves SP).
fn pop_two(t: &mut Tx, sph: Val) -> Translated<(Val, Val, Val)> {
    let sp = t.rd(Field::SP);
    let a0 = t.data(sph, sp)?;
    let v1 = t.read(a0);
    let s1 = t.b.add(sp, Val::C(1));
    let s1 = t.b.zext(s1, 16);
    let a1 = t.data(sph, s1)?;
    let v2 = t.read(a1);
    let s2 = t.b.add(sp, Val::C(2));
    Ok((v1, v2, t.b.zext(s2, 16)))
}

/// `pop_to`: a popped word to `r`, an accumulator's low 16 bits.
fn pop_to(t: &mut Tx, r: Reg, v: Val) {
    match r {
        Reg::Ac(n) => acc_merge(t, n, v, 0xFFFF),
        r => set16(t, r, v),
    }
}

/// The stack rows with a memory or accumulator operand.
fn stack<B: C55xBus>(t: &mut Tx, o: &Op<B>, bits: &str) -> Translated<()> {
    no_single32(t)?;
    let sph = t.rd(Field::SPH);
    match bits {
        "11100100 MMMMMMMM SSSSx0xx" => {
            // PSH src, Smem: SP down by 2, src at SP, the word (read with SP moved) at SP + 1
            let a = ea::smem(t, o, Size::Word)?;
            let v = reg16(t, Reg::of(o.f(b'S')));
            if matches!(a, Val::C(x) if x & MMR_TAG != 0) {
                // an MMR: read with SP moved by 2 (`a::read_after_move`), the move made first so the member's read of
                // the register sees it
                let (a1, a2, s2) = push_two(t, sph)?;
                t.wr_ad(Field::SP, s2);
                let w = t.read(a);
                t.write(a1, w)?;
                return t.write(a2, v);
            }
            if is_special(t, a) {
                return Err(no("PSH src, Smem of an MMR or in I/O space (read with SP moved)"));
            }
            let w = t.read(a);
            let (a1, a2, s2) = push_two(t, sph)?;
            t.wr_ad(Field::SP, s2);
            t.write(a1, w)?;
            t.write(a2, v)
        }
        "11100100 MMMMMMMM DDDDx1xx" => {
            // POP dst, Smem: dst from SP, the word at SP + 1 to Smem, SP up by 2
            let a = ea::smem(t, o, Size::Word)?;
            let (v1, v2, s2) = pop_two(t, sph)?;
            t.wr_ad(Field::SP, s2);
            pop_to(t, Reg::of(o.f(b'D')), v1);
            t.write(a, v2)
        }
        "0101000E xxssx111" => {
            // PSH dbl(ACx): SP down by 2, bits 31-16 at SP, 15-0 at SP + 1
            let v = ac(t, o.f(b's') as u8 & 3);
            let lo = t.b.zext(v, 16);
            let hi = t.b.shru(v, 16);
            let hi = t.b.zext(hi, 16);
            let (a1, a2, s2) = push_two(t, sph)?;
            t.wr_ad(Field::SP, s2);
            t.write(a1, lo)?;
            t.write(a2, hi)
        }
        _ => {
            // POP dbl(ACx): bits 31-16 from SP, 15-0 from SP + 1, the guard bits kept
            let n = o.f(b'd') as u8 & 3;
            let (hi, lo, s2) = pop_two(t, sph)?;
            t.wr_ad(Field::SP, s2);
            let h = t.b.shl(hi, 16);
            let v = t.b.or(h, lo);
            acc_merge(t, n, v, 0xFFFF_FFFF);
            Ok(())
        }
    }
}

/// The A-unit ALU's rows (`AADD`/`ASUB`/`AMOV`, `AADD K8, SP`, `AMAR`, `BAND`) and the CPU registers' loads and
/// stores, an arm each; [`Unmade::Elsewhere`] for a row of another family's or unit's.
#[inline(never)]
pub(super) fn registers<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, src, dst, .. } = d;
    let made: Translated<()> = match bits {
        "10110100 MMMMMMMM" => ea::modify(t, o),
        // AMOV TAx, TAy (an address-phase row: as a pair's first only)
        "0001010E SSSSxxxx DDDD0001" | "0001010E SSSSxxxx DDDD1001" => {
            let (s, d) = (src, dst);
            if s.is_acc() || d.is_acc() {
                return Err(no("AMOV with an accumulator").into());
            }
            let v = reg16(t, s);
            set16(t, d, v);
            Ok(())
        }
        // MOV TAx, CDP (`ta_to`)
        "0101001E SSSS1010" => {
            if src.is_acc() {
                return Err(no("MOV ACx, CDP").into());
            }
            let v = reg16(t, src);
            t.wr(Field::CDP, v);
            Ok(())
        }
        // AADD K8, SP: the Lead3's moves SP alone (an address-phase row), revision 2's SSP too with the 32-bit stack
        "0100111E KKKKKKKK" => {
            if t.rev2() {
                no_single32(t)?;
            }
            let k = i64::from(o.fs(b'K') as i16);
            let sp = t.rd(Field::SP);
            let v = t.b.add(sp, Val::C(k));
            let v = t.b.zext(v, 16);
            t.wr_ad(Field::SP, v);
            Ok(())
        }
        // BAND Smem, k16, TCx
        "11110010 MMMMMMMM kkkkkkkk kkkkkkkk" | "11110011 MMMMMMMM kkkkkkkk kkkkkkkk" => {
            let w = word(t, o)?;
            let v = t.b.and(w, Val::C(i64::from(o.f(b'k') as u16)));
            let v = t.b.ne(v, Val::C(0));
            let tc = if bits.starts_with("11110010") {
                Mode::Tc1
            } else {
                Mode::Tc2
            };
            t.set_flag(tc, v)
        }
        // MOV k12 / Smem / TAx, BRC0, BRC1 and CSR (`a::cpu_set`): a BRC load is a change the tripwires' memory sees
        // (`Exec::set_brc`); a load of BRC1 loads BRS1 too
        "0001011E kkkkkkkk kkkk1001"
        | "0001011E kkkkkkkk kkkk1010"
        | "0001011E kkkkkkkk kkkk1000"
        | "11011100 MMMMMMMM x001xx11"
        | "11011100 MMMMMMMM x010xx11"
        | "11011100 MMMMMMMM x000xx11"
        | "0101001E SSSS1110" // not-a-model-name: an opcode bit pattern
        | "0101001E SSSS1101" // not-a-model-name: an opcode bit pattern
        | "0101001E SSSS1100" => { // not-a-model-name: an opcode bit pattern
            let v = if bits.starts_with("0001011E") {
                Val::C(i64::from(o.f(b'k') as u16))
            } else if bits.starts_with("11011100") {
                word(t, o)?
            } else {
                if src.is_acc() {
                    return Err(no("MOV ACx, reg").into());
                }
                reg16(t, src)
            };
            let which = match bits {
                "0001011E kkkkkkkk kkkk1001" | "11011100 MMMMMMMM x001xx11" | "0101001E SSSS1110" => Some(0), // not-a-model-name: an opcode bit pattern
                "0001011E kkkkkkkk kkkk1010" | "11011100 MMMMMMMM x010xx11" | "0101001E SSSS1101" => Some(1), // not-a-model-name: an opcode bit pattern
                _ => None,
            };
            match which {
                Some(l) => {
                    brc_load(t, l, v)?;
                    if l == 1 {
                        t.wr(Field::BRS1, v);
                    }
                }
                None => t.wr(Field::CSR, v),
            }
            Ok(())
        }
        // AADD/ASUB TAx, TAy; AADD/ASUB P8, TAx; AMOV P8, TAx (linear destinations: an ARnLC one is untranslated)
        "0001010E SSSSxxxx DDDD0000"
        | "0001010E SSSSxxxx DDDD1000"
        | "0001010E SSSSxxxx DDDD0010"
        | "0001010E SSSSxxxx DDDD1010"
        | "0001010E PPPPPPPP DDDD0100"
        | "0001010E PPPPPPPP DDDD1100" // not-a-model-name: an opcode bit pattern
        | "0001010E PPPPPPPP DDDD0110"
        | "0001010E PPPPPPPP DDDD1110" // not-a-model-name: an opcode bit pattern
        | "0001010E PPPPPPPP DDDD0101"
        | "0001010E PPPPPPPP DDDD1101" => { // not-a-model-name: an opcode bit pattern
            if dst.is_acc() {
                return Err(no("an accumulator for TAx").into());
            }
            let code = &bits[bits.len() - 3..];
            let p8 = bits.contains("PPPPPPPP");
            if code == "101" {
                set16(t, dst, Val::C(i64::from(o.f(b'P'))));
                return Ok(());
            }
            let sub = code == "010" || code == "110";
            let delta = if p8 {
                Val::C(i64::from(o.f(b'P')))
            } else {
                if src.is_acc() {
                    return Err(no("an accumulator for TAx").into());
                }
                let v = reg16(t, src);
                t.b.sext(v, 16)
            };
            if let Reg::Ar(n) = dst
                && t.mode(Mode::arlc(n))?
            {
                // `a::move_ta`: inside the AR's circular buffer
                let v = reg16(t, dst);
                let d = if sub { t.b.sub(Val::C(0), delta) } else { delta };
                let r = ea::circ_move(t, n, v, d)?;
                set16(t, dst, r);
                return Ok(());
            }
            let v = reg16(t, dst);
            let r = if sub { t.b.sub(v, delta) } else { t.b.add(v, delta) };
            set16(t, dst, r);
            Ok(())
        }
        // AMOV D16, TAx
        "01110111 AAAAAAAA AAAAAAAA DDDDxxxx" => {
            if dst.is_acc() {
                return Err(no("an accumulator for TAx").into());
            }
            set16(t, dst, Val::C(i64::from(o.f(b'A') as u16)));
            Ok(())
        }
        // MOV k16, CDP; MOV k16, DP (`k_to`, address-phase rows)
        "01111000 kkkkkkkk kkkkkkkk xxx0010x" | "01111000 kkkkkkkk kkkkkkkk xxx0000x" => {
            let f = if bits.contains("xxx0010x") {
                Field::CDP
            } else {
                Field::DP
            };
            t.wr(f, Val::C(i64::from(o.f(b'k') as u16)));
            Ok(())
        }
        // MOV SP, TAx; MOV SSP, TAx; MOV CDP, TAx; MOV BRC0, TAx; MOV BRC1, TAx; MOV RPTC, TAx (`to_ta`)
        "0100010E 1000DDDD" | "0100010E 1001DDDD" | "0100010E 1010DDDD" | "0100010E 1100DDDD" | "0100010E 1101DDDD" // not-a-model-name: an opcode bit pattern
        | "0100010E 1110DDDD" => { // not-a-model-name: an opcode bit pattern
            if dst.is_acc() {
                return Err(no("an accumulator for TAx").into());
            }
            let f = match &bits[9..13] {
                "1000" => Field::SP,
                "1001" => Field::SSP,
                "1010" => Field::CDP,
                "1100" => Field::BRC0, // not-a-model-name: an opcode bit pattern
                "1101" => Field::BRC1, // not-a-model-name: an opcode bit pattern
                _ => Field::RPTC,
            };
            let v = t.rd(f);
            set16(t, dst, v);
            Ok(())
        }
        // MOV Smem, reg (`a::smem_to`): DP, CDP, the BSAs, the BKs, CSR, TRN0, TRN1 (the pages and the stack pointers:
        // left to the interpreter, the translator's guards hold them)
        "11011100 MMMMMMMM 0000xx10"
        | "11011100 MMMMMMMM 0001xx10"
        | "11011100 MMMMMMMM 0010xx10"
        | "11011100 MMMMMMMM 0011xx10"
        | "11011100 MMMMMMMM 0100xx10"
        | "11011100 MMMMMMMM 0101xx10"
        | "11011100 MMMMMMMM 0110xx10"
        | "11011100 MMMMMMMM 1001xx10"
        | "11011100 MMMMMMMM 1010xx10"
        | "11011100 MMMMMMMM 1011xx10"
        | "11011100 MMMMMMMM x011xx11"
        | "11011100 MMMMMMMM x100xx11" => {
            let v = word(t, o)?;
            let f = match &bits[18..22] {
                "0000" => Field::DP,
                "0001" => Field::CDP,
                "0010" => Field::BSA[0],
                "0011" if bits.ends_with("xx10") => Field::BSA[1],
                "0100" if bits.ends_with("xx10") => Field::BSA[2],
                "0101" => Field::BSA[3],
                "0110" => Field::BSA[4],
                "1001" => Field::BK[0],
                "1010" => Field::BK[1],
                "1011" => Field::BK[2],
                "x011" => Field::TRN[0],
                _ => Field::TRN[1],
            };
            t.wr(f, v);
            Ok(())
        }
        // MOV reg, Smem (`a::to_smem`): DP, CDP, the BSAs, SP, SSP, the BKs, CSR, BRC0, BRC1, TRN0, TRN1; the register
        // read after the address phase
        "11100101 MMMMMMMM 000010xx"
        | "11100101 MMMMMMMM 000110xx"
        | "11100101 MMMMMMMM 001010xx"
        | "11100101 MMMMMMMM 001110xx"
        | "11100101 MMMMMMMM 010010xx"
        | "11100101 MMMMMMMM 010110xx"
        | "11100101 MMMMMMMM 011010xx"
        | "11100101 MMMMMMMM 011110xx"
        | "11100101 MMMMMMMM 100010xx"
        | "11100101 MMMMMMMM 100110xx"
        | "11100101 MMMMMMMM 101010xx"
        | "11100101 MMMMMMMM 101110xx"
        | "11100101 MMMMMMMM x00011xx"
        | "11100101 MMMMMMMM x00111xx"
        | "11100101 MMMMMMMM x01011xx"
        | "11100101 MMMMMMMM x01111xx"
        | "11100101 MMMMMMMM x10011xx" => {
            let a = ea::smem(t, o, Size::Word)?;
            let f = match &bits[18..24] {
                "000010" => Field::DP,
                "000110" => Field::CDP,
                "001010" => Field::BSA[0],
                "001110" => Field::BSA[1],
                "010010" => Field::BSA[2],
                "010110" => Field::BSA[3],
                "011010" => Field::BSA[4],
                "011110" => Field::SP,
                "100010" => Field::SSP,
                "100110" => Field::BK[0],
                "101010" => Field::BK[1],
                "101110" => Field::BK[2],
                "x00011" => Field::CSR,
                "x00111" => Field::BRC[0],
                "x01011" => Field::BRC[1],
                "x01111" => Field::TRN[0],
                _ => Field::TRN[1],
            };
            let v = t.rd(f);
            t.write(a, v)
        }
        // MOV k12, BK03 / BK47 / BKC (address-phase rows)
        "0001011E kkkkkkkk kkkk0100" | "0001011E kkkkkkkk kkkk0101" | "0001011E kkkkkkkk kkkk0110" => {
            let k = match &bits[bits.len() - 4..] {
                "0100" => 0,
                "0101" => 1,
                _ => 2,
            };
            let f = Field::BK[k];
            t.wr(f, Val::C(i64::from(o.f(b'k') as u16)));
            Ok(())
        }
        // MOV k16, BSAxx (address-phase rows)
        "01111000 kkkkkkkk kkkkkkkk xxx0011x"
        | "01111000 kkkkkkkk kkkkkkkk xxx0100x"
        | "01111000 kkkkkkkk kkkkkkkk xxx0101x"
        | "01111000 kkkkkkkk kkkkkkkk xxx0110x"
        | "01111000 kkkkkkkk kkkkkkkk xxx0111x" => {
            let k = match &bits[30..34] {
                "0011" => 0,
                "0100" => 1,
                "0101" => 2,
                "0110" => 3,
                _ => 4,
            };
            let f = Field::BSA[k];
            t.wr(f, Val::C(i64::from(o.f(b'k') as u16)));
            Ok(())
        }
        // MOV k, DPH/MDP05/MDP67/PDP (`a::k_to`): the constant cut to the register's bits
        "0001011E xxxxxkkk kkkk0000"
        | "0001011E xxxxxkkk kkkk0001"
        | "0001011E xxxxxkkk kkkk0010"
        | "0001011E xxxkkkkk kkkk0011" => {
            let (f, mask) = match &bits[bits.len() - 4..] {
                "0000" => (Field::DPH, PAGE_BITS),
                "0001" => (Field::MDP05, PAGE_BITS),
                "0010" => (Field::MDP67, PAGE_BITS),
                _ => (Field::PDP, PDP_BITS),
            };
            let k = i64::from(o.f(b'k') as u16) & mask;
            t.wr(f, Val::C(k));
            Ok(())
        }
        // MOV Smem, DPH/MDP05/MDP67/PDP (`a::smem_to`)
        "11011100 MMMMMMMM 1100xx10" // not-a-model-name: an opcode bit pattern
        | "11011100 MMMMMMMM 1101xx10" // not-a-model-name: an opcode bit pattern
        | "11011100 MMMMMMMM 1110xx10" // not-a-model-name: an opcode bit pattern
        | "11011100 MMMMMMMM 1111xx10" => {
            let (f, mask) = match &bits[18..22] {
                "1100" => (Field::DPH, PAGE_BITS), // not-a-model-name: an opcode bit pattern
                "1101" => (Field::MDP05, PAGE_BITS), // not-a-model-name: an opcode bit pattern
                "1110" => (Field::MDP67, PAGE_BITS), // not-a-model-name: an opcode bit pattern
                _ => (Field::PDP, PDP_BITS),
            };
            let w = word(t, o)?;
            let v = t.b.and(w, Val::C(mask));
            // on revision 2 the page part of each of the pointers (`a::smem_to_page`, `R2-MDP-LOAD`)
            let pointers = match f {
                Field::MDP05 if t.rev2() => 0..6,
                Field::MDP67 if t.rev2() => 6..8,
                _ => {
                    t.wr(f, v);
                    return Ok(());
                }
            };
            for n in pointers {
                t.wr(Field::ARH[n], v);
            }
            Ok(())
        }
        // MOV DPH/MDP05/MDP67/PDP, Smem (`a::to_smem`: the register read after the operand's address is formed)
        "11100101 MMMMMMMM 110010xx"
        | "11100101 MMMMMMMM 110110xx"
        | "11100101 MMMMMMMM 111010xx"
        | "11100101 MMMMMMMM 111110xx" => {
            let f = match &bits[18..24] {
                "110010" => Field::DPH,
                "110110" => Field::MDP05,
                "111010" => Field::MDP67,
                _ => Field::PDP,
            };
            let a = ea::smem(t, o, Size::Word)?;
            let v = t.rd(f);
            t.write(a, v)
        }
        // MOV TAx, SP; MOV TAx, SSP (`a::ta_to`: a load; software wrote it)
        "0101001E SSSS1000" | "0101001E SSSS1001" => {
            let s = Reg::of(o.f(b'S'));
            if matches!(s, Reg::Ac(_)) {
                return Err(no("an accumulator where the row takes TAx (the interpreter stops)").into());
            }
            let v = reg16(t, s);
            if bits.ends_with("1000") {
                t.wr(Field::SP, v);
                t.wr(Field::SP_INIT, Val::C(1));
            } else {
                t.wr(Field::SSP, v);
                t.wr(Field::SSP_INIT, Val::C(1));
            }
            Ok(())
        }
        // MOV k16, SP; MOV k16, SSP (`a::k_to`, address-phase rows: a load; software wrote it) and MOV Smem, SP;
        // MOV Smem, SSP (`a::smem_to`: beside `MOV SP, Smem` in a pair, a swap, the second reading the SP before the
        // pair), with the rule ([`Tx::context_switches`])
        "01111000 kkkkkkkk kkkkkkkk xxx1000x"
        | "01111000 kkkkkkkk kkkkkkkk xxx0001x"
        | "11011100 MMMMMMMM 0111xx10"
        | "11011100 MMMMMMMM 1000xx10" => {
            if !t.context_switches() {
                return Err(Unmade::Elsewhere);
            }
            let (v, sp) = if bits.starts_with("01111000") {
                (Val::C(i64::from(o.f(b'k') as u16)), bits.ends_with("xxx1000x"))
            } else {
                (word(t, o)?, bits.ends_with("0111xx10"))
            };
            if sp {
                t.wr(Field::SP, v);
                t.wr(Field::SP_INIT, Val::C(1));
            } else {
                t.wr(Field::SSP, v);
                t.wr(Field::SSP_INIT, Val::C(1));
            }
            // another stack: the words of a call the block followed are not at its top now, so a return pops what
            // the run finds (`ret_effects` follows none)
            t.rets.clear();
            Ok(())
        }
        // MOV dbl(Lmem), RETA (`a::mov_dbl_reta`): the high word's bits 15-8 to CFCT and 7-0 to RETA(23-16), the low
        // word to RETA(15-0); MOV RETA, dbl(Lmem) (`a::mov_reta_dbl`): the reverse, the registers read before the
        // operand's address is formed. Both flush the pipeline (`CostClass::Flush`), with the rule
        // ([`Tx::context_switches`])
        "11101101 MMMMMMMM xxxx011x" | "11101011 MMMMMMMM xxxx01xx" => {
            if !t.context_switches() {
                return Err(Unmade::Elsewhere);
            }
            t.bundle.flush = true;
            if bits.starts_with("11101101") {
                let (hi, lo) = lword(t, o)?;
                let cfct = t.b.shru(hi, 8);
                let cfct = t.b.and(cfct, Val::C(0xFF));
                let h = t.b.and(hi, Val::C(0xFF));
                let h = t.b.shl(h, 16);
                let reta = t.b.or(h, lo);
                t.wr(Field::CFCT, cfct);
                t.wr(Field::RETA, reta);
                Ok(())
            } else {
                let (reta, cfct) = (t.rd(Field::RETA), t.rd(Field::CFCT));
                let c = t.b.and(cfct, Val::C(0xFF));
                let c = t.b.shl(c, 8);
                let h = t.b.shru(reta, 16);
                let h = t.b.and(h, Val::C(0xFF));
                let hi = t.b.or(c, h);
                let lo = t.b.and(reta, Val::C(0xFFFF));
                let a = ea::smem(t, o, Size::Long)?;
                t.write(a, hi)?;
                let a1 = t.b.xor(a, Val::C(1));
                t.write(a1, lo)
            }
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}

/// The data moves (the generic registers' loads, stores and moves, memory to memory, the bytes, `DELAY`, `SWAP`) and
/// the stack, an arm each; [`Unmade::Elsewhere`] for a row of another family's or unit's.
#[inline(never)]
pub(super) fn moves<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, src, dst, .. } = d;
    let made: Translated<()> = match bits {
        "0011110E kkkkDDDD" | "0011111E kkkkDDDD" => {
            let k = i64::from(o.f(b'k'));
            let v = if bits.starts_with("0011111") { -k } else { k };
            set_reg(t, dst, Val::C(v));
            Ok(())
        }
        "01110110 KKKKKKKK KKKKKKKK DDDD10xx" => load_reg(t, dst, Val::C(i64::from(o.f(b'K') as u16))),
        "0010001E SSSSDDDD" => match dst {
            Reg::Ac(n) => {
                let v = match src {
                    Reg::Ac(m) => ac(t, m),
                    _ => {
                        let w = reg16(t, src);
                        extend16(t, w)?
                    }
                };
                let m40 = t.mode(Mode::M40)?;
                dp::acc_move(t, n, v, m40)
            }
            _ => {
                let v = reg16(t, src);
                load_reg(t, dst, v)
            }
        },
        "1010DDDD MMMMMMMM" => {
            let v = word(t, o)?;
            load_reg(t, dst, v)
        }
        "1100SSSS MMMMMMMM" /* not-a-model-name: an opcode bit pattern */ => {
            let a = ea::smem(t, o, Size::Word)?;
            let v = reg16(t, src);
            t.write(a, v)
        }
        "11100110 MMMMMMMM KKKKKKKK" | "11111011 MMMMMMMM KKKKKKKK KKKKKKKK" => {
            let v = Val::C(i64::from(o.fs(b'K') as u16));
            let a = ea::smem(t, o, Size::Word)?;
            t.write(a, v)
        }
        // MOV Xmem, Ymem
        "10000000 mmmmmmnn nnnn01xx" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let v = t.read(ax);
            t.write(ay, v)
        }
        "10110111 MMMMMMMM" | "10111000 MMMMMMMM" => {
            let push = bits.starts_with("10110111");
            no_single32(t)?;
            let sph = t.rd(Field::SPH);
            if push {
                // PSH dbl(Lmem): the long word, then the low half pushed, then the high half
                let (hi, lo) = lword(t, o)?;
                let sp = t.rd(Field::SP);
                let (s1, a1) = push_slot(t, sph, sp)?;
                t.wr_ad(Field::SP, s1);
                t.write(a1, lo)?;
                let (s2, a2) = push_slot(t, sph, s1)?;
                t.wr_ad(Field::SP, s2);
                t.write(a2, hi)
            } else {
                // POP dbl(Lmem): the address formed first, then two pops
                let a = ea::smem(t, o, Size::Long)?;
                let sp = t.rd(Field::SP);
                let (hi, s1) = pop_slot(t, sph, sp)?;
                let (lo, s2) = pop_slot(t, sph, s1)?;
                t.wr_ad(Field::SP, s2);
                t.write(a, hi)?;
                let a1 = t.b.xor(a, Val::C(1));
                t.write(a1, lo)
            }
        }
        // MOV Cmem, Smem; MOV Smem, Cmem (words)
        "11101111 MMMMMMMM xxxx00cc" | "11101111 MMMMMMMM xxxx01cc" => {
            let (es, ec) = ea::smem_cmem(t, o)?;
            let (from, to) = if bits.ends_with("00cc") { (ec, es) } else { (es, ec) };
            let v = t.read(from);
            t.write(to, v)
        }
        // PSH Smem (the word read after the address phase's move of SP, then pushed); POP Smem
        "10110101 MMMMMMMM" | "10111011 MMMMMMMM" => {
            no_single32(t)?;
            let a = ea::smem(t, o, Size::Word)?;
            let sph = t.rd(Field::SPH);
            let sp = t.rd(Field::SP);
            if bits.starts_with("10110101") {
                let v = t.read(a);
                let (s1, at) = push_slot(t, sph, sp)?;
                t.wr_ad(Field::SP, s1);
                t.write(at, v)
            } else {
                let (v, s1) = pop_slot(t, sph, sp)?;
                t.wr_ad(Field::SP, s1);
                t.write(a, v)
            }
        }
        // PSH src; POP dst (one word); PSH src1, src2; POP dst1, dst2
        "0101000E SSSSx110" | "0101000E DDDDx010" | "0011100E SSSSDDDD" | "0011101E SSSSDDDD" => {
            no_single32(t)?;
            let sph = t.rd(Field::SPH);
            let sp = t.rd(Field::SP);
            let push = bits.starts_with("0101000E SSSSx110") || bits.starts_with("0011100E");
            let two = bits.starts_with("00111");
            if push {
                // `psh_src2` pushes src2, then src1 (src1 ends at the top)
                let vals: Vec<Val> = if two {
                    let v1 = reg16(t, src);
                    let v2 = reg16(t, Reg::of(o.f(b'D')));
                    vec![v2, v1]
                } else {
                    vec![reg16(t, src)]
                };
                let mut s = sp;
                for v in vals {
                    let (n, a) = push_slot(t, sph, s)?;
                    t.wr_ad(Field::SP, n);
                    t.write(a, v)?;
                    s = n;
                }
                Ok(())
            } else {
                if two && o.f(b'S') == o.f(b'D') {
                    return Err(no("POP of one register twice").into());
                }
                let regs: Vec<Reg> = if two {
                    vec![src, Reg::of(o.f(b'D'))]
                } else {
                    vec![Reg::of(o.f(b'D'))]
                };
                let mut s = sp;
                let mut got = Vec::new();
                for _ in &regs {
                    let (v, n) = pop_slot(t, sph, s)?;
                    got.push(v);
                    s = n;
                }
                t.wr_ad(Field::SP, s);
                for (r, v) in regs.into_iter().zip(got) {
                    pop_to(t, r, v);
                }
                Ok(())
            }
        }
        // MOV dbl(Xmem), dbl(Ymem)
        "10000000 mmmmmmnn nnnn00xx" => {
            t.long_far = t.opts.bus.has(crate::front::BusRules::WORD_BESIDE_READ);
            let at = ea::dual(t, o, Size::Long);
            t.long_far = false;
            let (ax, ay) = at?;
            let (hi, lo) = long_at(t, ax);
            t.write_long(ay, hi, lo)
        }
        // MOV [uns(]high_byte(Smem)[)] / low_byte, dst
        "11011111 MMMMMMMM DDDD000u" | "11011111 MMMMMMMM DDDD001u" => {
            // `ea::read_byte`: no instruction reaches a byte of an MMR (refused: the interpreter's stop)
            let a = ea::smem(t, o, Size::Word)?;
            if matches!(a, Val::C(x) if x & MMR_TAG != 0) || t.io_kind(a).is_some() {
                return Err(no("a byte of an MMR or in I/O space (refused)").into());
            }
            let w = t.read(a);
            let b = if bits.ends_with("000u") { t.b.shru(w, 8) } else { w };
            let b = t.b.zext(b, 8);
            let uns = o.f(b'u') == 1;
            match dst {
                Reg::Ac(n) => {
                    let v = if uns || !t.mode(Mode::Sxmd)? {
                        b
                    } else {
                        let s = t.b.sext(b, 8);
                        t.b.and(s, Val::C(M40))
                    };
                    acc_set(t, n, v);
                    Ok(())
                }
                r => {
                    let v = if uns {
                        b
                    } else {
                        let s = t.b.sext(b, 8);
                        t.b.zext(s, 16)
                    };
                    load_reg(t, r, v)
                }
            }
        }
        // MOV src, high_byte(Smem) / low_byte: the word read, its byte replaced, written back
        "11100101 MMMMMMMM SSSS01x0" | "11100101 MMMMMMMM SSSS01x1" => {
            let a = ea::smem(t, o, Size::Word)?;
            if matches!(a, Val::C(x) if x & MMR_TAG != 0) || t.io_kind(a).is_some() {
                return Err(no("a byte of an MMR or in I/O space (refused)").into());
            }
            let v = reg16(t, src);
            let v = t.b.and(v, Val::C(0xFF));
            let w = t.read(a);
            let n = if bits.ends_with("01x0") {
                let keep = t.b.and(w, Val::C(0x00FF));
                let hi = t.b.shl(v, 8);
                t.b.or(keep, hi)
            } else {
                let keep = t.b.and(w, Val::C(0xFF00));
                t.b.or(keep, v)
            };
            t.write(a, n)
        }
        // MOV dbl(Lmem), pair(TAx); MOV pair(TAx), dbl(Lmem)
        "11101101 MMMMMMMM DDDD111x" | "11101011 MMMMMMMM SSSS1100" /* not-a-model-name: an opcode bit pattern */ => {
            let load = bits.starts_with("11101101");
            let r = if load { dst } else { src };
            let (hi, lo) = match r {
                Reg::T(n) if n % 2 == 0 => (Reg::T(n), Reg::T(n + 1)),
                Reg::Ar(n) if n % 2 == 0 => (Reg::Ar(n), Reg::Ar(n + 1)),
                _ => return Err(no("pair() of an odd register or an accumulator").into()),
            };
            if load {
                let (h, l) = lword(t, o)?;
                set16(t, hi, h);
                set16(t, lo, l);
                Ok(())
            } else {
                let a = ea::smem(t, o, Size::Long)?;
                let (h, l) = (reg16(t, hi), reg16(t, lo));
                t.write(a, h)?;
                let a1 = t.b.xor(a, Val::C(1));
                t.write(a1, l)
            }
        }
        // AMAR Xmem, Ymem, Cmem (`alu::amar3`)
        "10000101 mmmmmmnn nnnn10cc xxxxxxxx" if t.rev2() => ea::modify3(t, o),
        // DELAY Smem (`a::delay`): the word copied to the next in its page
        "10110110 MMMMMMMM" => {
            let a = ea::smem(t, o, Size::Word)?;
            if is_special(t, a) {
                return Err(no("DELAY of an MMR or in I/O space").into());
            }
            let v = t.read(a);
            delay(t, a, v)
        }
        // SWAP, SWAPP, SWAP4 (`a::swap`): exchanges on a dedicated datapath, no flag; a reserved code stops
        "0101111E 00zzzzzz" => {
            let Some(pairs) = core_x::swaps(o.f(b'z')) else {
                return Err(no("a reserved swap code (the interpreter stops)").into());
            };
            for &(a, b) in pairs {
                let (va, vb) = (reg_value(t, a), reg_value(t, b));
                for (r, v) in [(a, vb), (b, va)] {
                    set_reg(t, r, v);
                }
            }
            Ok(())
        }
        // PSH src, Smem; POP dst, Smem; PSH dbl(ACx); POP dbl(ACx) (`a::psh_src_smem`, `pop_dst_smem`,
        // `psh_dbl_acc`, `pop_dbl_acc`)
        "11100100 MMMMMMMM SSSSx0xx" | "11100100 MMMMMMMM DDDDx1xx" | "0101000E xxssx111" | "0101000E xxddx011" => {
            stack(t, o, bits)
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}

/// The bits of registers (`Baddr`) and of memory, an arm each; [`Unmade::Elsewhere`] for a row of another family's or
/// unit's.
#[inline(never)]
pub(super) fn bit_ops<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, src, .. } = d;
    let made: Translated<()> = match bits {
        // BTST k4, Smem, TCx
        "11011100 MMMMMMMM kkkkxx00" | "11011100 MMMMMMMM kkkkxx01" => {
            let bit = i64::from(o.f(b'k') & 15);
            let w = word(t, o)?;
            let v = t.b.shru(w, bit);
            let v = t.b.and(v, Val::C(1));
            let tc = if bits.ends_with("00") { Mode::Tc1 } else { Mode::Tc2 };
            t.set_flag(tc, v)
        }
        // BTST src, Smem, TCx
        "11100000 MMMMMMMM SSSSxxxq" => {
            let a = ea::smem(t, o, Size::Word)?;
            let b = reg16(t, src);
            let b = t.b.and(b, Val::C(15));
            let v = t.read(a);
            let r = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, b);
            let r = t.b.and(r, Val::C(1));
            let tc = if o.f(b'q') == 0 { Mode::Tc1 } else { Mode::Tc2 };
            t.set_flag(tc, r)
        }
        // BSET, BCLR, BNOT src, Smem (`a::bit_mem_src`): the bit src(3-0) names, in memory
        "11100011 MMMMMMMM SSSS1100" /* not-a-model-name: an opcode bit pattern */
        | "11100011 MMMMMMMM SSSS1101" /* not-a-model-name: an opcode bit pattern */
        | "11100011 MMMMMMMM SSSS111x" => {
            let a = ea::smem(t, o, Size::Word)?;
            let b = reg16(t, Reg::of(o.f(b'S')));
            let b = t.b.and(b, Val::C(15));
            let v = t.read(a);
            // the pattern's last two bits: BSET's 00, BCLR's 01, BNOT's 1x
            let op = match &bits[bits.len() - 2..] {
                "00" => BitOp::Set,
                "01" => BitOp::Clear,
                _ => BitOp::Not,
            };
            let n = apply_bit(t, op, v, b);
            let n = t.b.zext(n, 16);
            t.write(a, n)
        }
        // BSET, BCLR, BNOT Baddr, src (`a::bit_reg`)
        "11101100 MMMMMMMM SSSS000x" | "11101100 MMMMMMMM SSSS001x" | "11101100 MMMMMMMM SSSS011x" => {
            let op = if bits.ends_with("000x") {
                BitOp::Set
            } else if bits.ends_with("001x") {
                BitOp::Clear
            } else {
                BitOp::Not
            };
            let reg = Reg::of(o.f(b'S'));
            let addr = ea::baddr(t, o, Size::Word)?;
            let (bit, ok) = reg_bit(t, reg, addr);
            let v = reg_value(t, reg);
            let n = apply_bit(t, op, v, bit);
            let n = t.b.select(ok, n, v);
            set_reg(t, reg, n);
            Ok(())
        }
        // BTST Baddr, src, TCx (`a::btst_reg`)
        "11101100 MMMMMMMM SSSS100q" => {
            let reg = Reg::of(o.f(b'S'));
            let addr = ea::baddr(t, o, Size::Word)?;
            let (bit, ok) = reg_bit(t, reg, addr);
            let v = reg_value(t, reg);
            let b = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, bit);
            let b = t.b.and(b, Val::C(1));
            let b = t.b.and(b, ok);
            t.set_flag(tc(o.f(b'q')), b)
        }
        // BTSTP Baddr, src (`a::btstp`): bits Baddr and Baddr + 1 to TC1 and TC2
        "11101100 MMMMMMMM SSSS010x" => {
            let reg = Reg::of(o.f(b'S'));
            let addr = ea::baddr(t, o, Size::Long)?;
            let v = reg_value(t, reg);
            let (bit, top) = match reg {
                Reg::Ac(_) => (t.b.and(addr, Val::C(0x3F)), 39),
                _ => (t.b.and(addr, Val::C(15)), 15),
            };
            let at = |t: &mut Tx, b: Val| {
                let inside = t.b.bin(ngfxe_xlat::ir::Bin::LeU, b, Val::C(top));
                let s = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, b);
                let s = t.b.and(s, Val::C(1));
                t.b.and(s, inside)
            };
            let tc1 = at(t, bit);
            let b1 = t.b.add(bit, Val::C(1));
            let tc2 = at(t, b1);
            t.set_flag(Mode::Tc1, tc1)?;
            t.set_flag(Mode::Tc2, tc2)
        }
        // BTSTSET, BTSTCLR, BTSTNOT k4, Smem, TCx (`a::btst_k4` with a change)
        "11100011 MMMMMMMM kkkk000x"
        | "11100011 MMMMMMMM kkkk001x"
        | "11100011 MMMMMMMM kkkk010x"
        | "11100011 MMMMMMMM kkkk011x"
        | "11100011 MMMMMMMM kkkk100x"
        | "11100011 MMMMMMMM kkkk101x" => {
            let code = &bits[bits.len() - 4..bits.len() - 1];
            let (op, q) = match code {
                "000" => (BitOp::Set, 0),
                "001" => (BitOp::Set, 1),
                "010" => (BitOp::Clear, 0),
                "011" => (BitOp::Clear, 1),
                "100" => (BitOp::Not, 0),
                _ => (BitOp::Not, 1),
            };
            let bit = i64::from(o.f(b'k') & 15);
            let a = ea::smem(t, o, Size::Word)?;
            let v = t.read(a);
            let b = t.b.shru(v, bit);
            let b = t.b.and(b, Val::C(1));
            t.set_flag(tc(q), b)?;
            let n = apply_bit(t, op, v, Val::C(bit));
            let n = t.b.zext(n, 16);
            t.write(a, n)
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
