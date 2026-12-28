// SPDX-License-Identifier: MPL-2.0

//! The CPU registers' loads and stores: `MOV k7/k9/k12/k16, reg` (SPRU374G p. 5-268), `MOV Smem, reg` and
//! `MOV dbl(Lmem), RETA` (5-265), `MOV reg, Smem` and `MOV RETA, dbl(Lmem)` (5-316), `MOV TAx, SP/SSP/CDP/CSR/BRCx`
//! (5-276), `MOV SP/SSP/CDP/BRCx/RPTC, TAx` (5-278) \[C:doc\], with the Lead3's MDP05/MDP67 forms (`L3-MDP-K7`,
//! `L3-MDP-LOAD`, `L3-MDP-STORE`), of which revision 2 has the loads (`R2-MDP-LOAD`).

use crate::bus::C55xBus;
use crate::config::PageModel;
use crate::cost::CostClass;
use crate::exec::{Exec, field};
use crate::predecode::Op;
use crate::regs::{PAGE_MASK, PROG_MASK};
use crate::stop::Stop;
use crate::unit::{Table, ea};

use super::{Cpu, cpu_get, cpu_set, ta, ta_get, ta_set};

/// The CPU registers' rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- CPU registers: MOV k7/k9/k12, reg (Table 5-2) and the Lead3's MOV k7, MDP05/MDP67
    t.on("0001011E xxxxxkkk kkkk0000", |x, o| k_to(x, o, Cpu::Dph));
    t.on("0001011E xxxxxkkk kkkk0001", |x, o| k_to(x, o, Cpu::Mdp05));
    t.on("0001011E xxxxxkkk kkkk0010", |x, o| k_to(x, o, Cpu::Mdp67));
    t.on("0001011E xxxkkkkk kkkk0011", |x, o| k_to(x, o, Cpu::Pdp));
    t.on("0001011E kkkkkkkk kkkk0100", |x, o| k_to(x, o, Cpu::Bk(0)));
    t.on("0001011E kkkkkkkk kkkk0101", |x, o| k_to(x, o, Cpu::Bk(1)));
    t.on("0001011E kkkkkkkk kkkk0110", |x, o| k_to(x, o, Cpu::Bk(2)));
    t.on("0001011E kkkkkkkk kkkk1000", |x, o| k_to(x, o, Cpu::Csr));
    t.on("0001011E kkkkkkkk kkkk1001", |x, o| k_to(x, o, Cpu::Brc(0)));
    t.on("0001011E kkkkkkkk kkkk1010", |x, o| k_to(x, o, Cpu::Brc(1)));
    // MOV k16, reg
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0000x", |x, o| k_to(x, o, Cpu::Dp));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0001x", |x, o| k_to(x, o, Cpu::Ssp));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0010x", |x, o| k_to(x, o, Cpu::Cdp));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0011x", |x, o| k_to(x, o, Cpu::Bsa(0)));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0100x", |x, o| k_to(x, o, Cpu::Bsa(1)));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0101x", |x, o| k_to(x, o, Cpu::Bsa(2)));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0110x", |x, o| k_to(x, o, Cpu::Bsa(3)));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx0111x", |x, o| k_to(x, o, Cpu::Bsa(4)));
    t.on("01111000 kkkkkkkk kkkkkkkk xxx1000x", |x, o| k_to(x, o, Cpu::Sp));
    // MOV Smem, reg (Table 5-1) and MOV Smem, MDP05/MDP67
    t.on("11011100 MMMMMMMM 0000xx10", |x, o| smem_to(x, o, Cpu::Dp));
    t.on("11011100 MMMMMMMM 0001xx10", |x, o| smem_to(x, o, Cpu::Cdp));
    t.on("11011100 MMMMMMMM 0010xx10", |x, o| smem_to(x, o, Cpu::Bsa(0)));
    t.on("11011100 MMMMMMMM 0011xx10", |x, o| smem_to(x, o, Cpu::Bsa(1)));
    t.on("11011100 MMMMMMMM 0100xx10", |x, o| smem_to(x, o, Cpu::Bsa(2)));
    t.on("11011100 MMMMMMMM 0101xx10", |x, o| smem_to(x, o, Cpu::Bsa(3)));
    t.on("11011100 MMMMMMMM 0110xx10", |x, o| smem_to(x, o, Cpu::Bsa(4)));
    t.on("11011100 MMMMMMMM 0111xx10", |x, o| smem_to(x, o, Cpu::Sp));
    t.on("11011100 MMMMMMMM 1000xx10", |x, o| smem_to(x, o, Cpu::Ssp));
    t.on("11011100 MMMMMMMM 1001xx10", |x, o| smem_to(x, o, Cpu::Bk(0)));
    t.on("11011100 MMMMMMMM 1010xx10", |x, o| smem_to(x, o, Cpu::Bk(1)));
    t.on("11011100 MMMMMMMM 1011xx10", |x, o| smem_to(x, o, Cpu::Bk(2)));
    t.on("11011100 MMMMMMMM 1100xx10", |x, o| smem_to(x, o, Cpu::Dph)); // not-a-model-name: an opcode bit pattern
    t.on("11011100 MMMMMMMM 1101xx10", |x, o| smem_to_page(x, o, 0..6)); // not-a-model-name: an opcode bit pattern
    t.on("11011100 MMMMMMMM 1110xx10", |x, o| smem_to_page(x, o, 6..8)); // not-a-model-name: an opcode bit pattern
    t.on("11011100 MMMMMMMM 1111xx10", |x, o| smem_to(x, o, Cpu::Pdp));
    t.on("11011100 MMMMMMMM x000xx11", |x, o| smem_to(x, o, Cpu::Csr));
    t.on("11011100 MMMMMMMM x001xx11", |x, o| smem_to(x, o, Cpu::Brc(0)));
    t.on("11011100 MMMMMMMM x010xx11", |x, o| smem_to(x, o, Cpu::Brc(1)));
    t.on("11011100 MMMMMMMM x011xx11", |x, o| smem_to(x, o, Cpu::Trn(0)));
    t.on("11011100 MMMMMMMM x100xx11", |x, o| smem_to(x, o, Cpu::Trn(1)));
    t.on("11101101 MMMMMMMM xxxx011x", mov_dbl_reta);
    // MOV reg, Smem (Table 5-5) and the Lead3's MOV MDP05/MDP67, Smem
    t.on("11100101 MMMMMMMM 000010xx", |x, o| to_smem(x, o, Cpu::Dp));
    t.on("11100101 MMMMMMMM 000110xx", |x, o| to_smem(x, o, Cpu::Cdp));
    t.on("11100101 MMMMMMMM 001010xx", |x, o| to_smem(x, o, Cpu::Bsa(0)));
    t.on("11100101 MMMMMMMM 001110xx", |x, o| to_smem(x, o, Cpu::Bsa(1)));
    t.on("11100101 MMMMMMMM 010010xx", |x, o| to_smem(x, o, Cpu::Bsa(2)));
    t.on("11100101 MMMMMMMM 010110xx", |x, o| to_smem(x, o, Cpu::Bsa(3)));
    t.on("11100101 MMMMMMMM 011010xx", |x, o| to_smem(x, o, Cpu::Bsa(4)));
    t.on("11100101 MMMMMMMM 011110xx", |x, o| to_smem(x, o, Cpu::Sp));
    t.on("11100101 MMMMMMMM 100010xx", |x, o| to_smem(x, o, Cpu::Ssp));
    t.on("11100101 MMMMMMMM 100110xx", |x, o| to_smem(x, o, Cpu::Bk(0)));
    t.on("11100101 MMMMMMMM 101010xx", |x, o| to_smem(x, o, Cpu::Bk(1)));
    t.on("11100101 MMMMMMMM 101110xx", |x, o| to_smem(x, o, Cpu::Bk(2)));
    t.on("11100101 MMMMMMMM 110010xx", |x, o| to_smem(x, o, Cpu::Dph));
    t.on("11100101 MMMMMMMM 110110xx", |x, o| to_smem(x, o, Cpu::Mdp05));
    t.on("11100101 MMMMMMMM 111010xx", |x, o| to_smem(x, o, Cpu::Mdp67));
    t.on("11100101 MMMMMMMM 111110xx", |x, o| to_smem(x, o, Cpu::Pdp));
    t.on("11100101 MMMMMMMM x00011xx", |x, o| to_smem(x, o, Cpu::Csr));
    t.on("11100101 MMMMMMMM x00111xx", |x, o| to_smem(x, o, Cpu::Brc(0)));
    t.on("11100101 MMMMMMMM x01011xx", |x, o| to_smem(x, o, Cpu::Brc(1)));
    t.on("11100101 MMMMMMMM x01111xx", |x, o| to_smem(x, o, Cpu::Trn(0)));
    t.on("11100101 MMMMMMMM x10011xx", |x, o| to_smem(x, o, Cpu::Trn(1)));
    t.on("11101011 MMMMMMMM xxxx01xx", mov_reta_dbl);
    // MOV TAx, reg (Table 5-3) and MOV reg, TAx (Table 5-4)
    t.on("0101001E SSSS1000", |x, o| ta_to(x, o, Cpu::Sp));
    t.on("0101001E SSSS1001", |x, o| ta_to(x, o, Cpu::Ssp));
    t.on("0101001E SSSS1010", |x, o| ta_to(x, o, Cpu::Cdp));
    t.on("0101001E SSSS1100", |x, o| ta_to(x, o, Cpu::Csr)); // not-a-model-name: an opcode bit pattern
    t.on("0101001E SSSS1101", |x, o| ta_to(x, o, Cpu::Brc(1))); // not-a-model-name: an opcode bit pattern
    t.on("0101001E SSSS1110", |x, o| ta_to(x, o, Cpu::Brc(0))); // not-a-model-name: an opcode bit pattern
    t.on("0100010E 1000DDDD", |x, o| to_ta(x, o, Cpu::Sp));
    t.on("0100010E 1001DDDD", |x, o| to_ta(x, o, Cpu::Ssp));
    t.on("0100010E 1010DDDD", |x, o| to_ta(x, o, Cpu::Cdp));
    t.on("0100010E 1100DDDD", |x, o| to_ta(x, o, Cpu::Brc(0))); // not-a-model-name: an opcode bit pattern
    t.on("0100010E 1101DDDD", |x, o| to_ta(x, o, Cpu::Brc(1))); // not-a-model-name: an opcode bit pattern
    t.on("0100010E 1110DDDD", |x, o| to_ta(x, o, Cpu::Rptc)); // not-a-model-name: an opcode bit pattern
}

/// `MOV kx, reg`: the constant, zero-extended or cut to the register's width.
fn k_to<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Cpu) -> Result<(), Stop> {
    cpu_set(x, c, o.f(b'k') as u16);
    Ok(())
}

/// `MOV Smem, reg`.
fn smem_to<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Cpu) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.read16(ea)?;
    cpu_set(x, c, v);
    Ok(())
}

/// `MOV Smem, MDP05/MDP67`: the page of AR0–AR5 or of AR6 and AR7 (`pointers`). The Lead3 keeps each in a register
/// (`L3-MDP-LOAD`). On revision 2 every pointer has a page part of its own, and the load sets those of its pointers:
/// concluded from the picture coders of an OMAP1510 phone, which behind it load a pointer's low half alone and read the
/// whole pointer (`R2-MDP-LOAD` \[D\]).
fn smem_to_page<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    pointers: core::ops::Range<u8>,
) -> Result<(), Stop> {
    if x.cfg().page == PageModel::Lead3Mdp {
        return smem_to(x, o, if pointers.start == 0 { Cpu::Mdp05 } else { Cpu::Mdp67 });
    }
    let ea = ea::smem(x, o)?;
    let page = x.read16(ea)? as u8 & PAGE_MASK;
    for n in pointers {
        x.wrote(field::arh(n));
        x.put_arh(n, page);
    }
    Ok(())
}

/// `MOV reg, Smem`: the register zero-extended to 16 bits, read after the operand's address is formed
/// (`moves::mov_src_smem`: `MOV CDP, *CDP+` stores CDP + 1).
fn to_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Cpu) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = cpu_get(x, c);
    x.write16(ea, v)
}

/// `MOV TAx, reg` (p. 5-276): SP and SSP are loaded, not moved (SSP stays in every stack configuration \[S\]).
fn ta_to<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Cpu) -> Result<(), Stop> {
    let v = ta_get(x.r(), ta(o.f(b'S'))?);
    cpu_set(x, c, v);
    Ok(())
}

/// `MOV reg, TAx` (p. 5-278).
fn to_ta<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Cpu) -> Result<(), Stop> {
    let d = ta(o.f(b'D'))?;
    let v = cpu_get(x, c);
    ta_set(x, d, v);
    Ok(())
}

/// `MOV dbl(Lmem), RETA` (p. 5-265): the high word's bits 15–8 to CFCT and 7–0 to RETA(23–16), the low word to
/// RETA(15–0); the pipeline is flushed (5 cycles: [`CostClass::Flush`]).
fn mov_dbl_reta<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::lmem(x, o)?;
    let v = x.read32(ea)?;
    x.wrote(field::CFCT);
    x.wrote(field::RETA);
    x.put_cfct((v >> 24) as u8);
    x.put_reta(v & PROG_MASK);
    x.charge(CostClass::Flush);
    Ok(())
}

/// `MOV RETA, dbl(Lmem)` (p. 5-317): CFCT and RETA(23–16) to the high word, RETA(15–0) to the low.
fn mov_reta_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = u32::from(x.r().cfct()) << 24 | (x.r().reta() & PROG_MASK);
    let ea = ea::lmem(x, o)?;
    x.charge(CostClass::Flush);
    x.write32(ea, v)
}
