// SPDX-License-Identifier: MPL-2.0

//! **The mutation tests' fault table, each site live**: for every row of [`FAULTS`], one case that gives the manuals'
//! value with the fault off and another with it on — the table's negative control. Whether the suites catch each
//! planted defect is the core's fault driver's question (the core's `tests/faults.rs`: the N-version differential
//! against the core); here only that the defect is planted where its row says. Each case's expected value is SPRU375G's
//! or SPRU371F's, as the page each cites gives it.

mod support;

use ngfxe_c55x_ref::decode::{Decoder, delta_form};
use ngfxe_c55x_ref::fault::{FAULTS, Fault, Faults};
use ngfxe_c55x_ref::model::status::Flag;
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Lines, MachineState, Memory, Outcome, PageModel, RowId};
use support::*;

const R: PageModel = PageModel::Rev2;
const L3: PageModel = PageModel::Lead3Mdp;

/// The controls, in the table's order (each a test below).
const CONTROLS: [&str; 23] = [
    "page_mask",
    "intm_bit",
    "branch_sign",
    "sat_bound",
    "sign_extend",
    "acov_index",
    "carry_bit",
    "shift_count",
    "round_const",
    "repeat_count",
    "block_count",
    "context_order",
    "ifr_not_cleared",
    "vector_pointer",
    "call_keeps_loop",
    "circ_wrap",
    "bit_rev_width",
    "page_choice",
    "circ_bsa",
    "dual_order",
    "c54cm_bk",
    "long_step",
    "frct_product",
];

#[test]
fn the_table_lists_each_fault_once_with_its_control() {
    for (i, r) in FAULTS.iter().enumerate() {
        assert_eq!(r.fault as usize, i);
        assert!(!r.site.is_empty());
        assert_eq!(r.control, CONTROLS[i], "{:?}", r.fault);
    }
}

/// Two machines over `code` at [`CODE`] from `st` and `mem`: the clean one, and one with `f` planted.
fn pair(f: Fault, model: PageModel, st: &MachineState, mem: &Memory, code: &[u8]) -> [Reference; 2] {
    let mut bytes = code.to_vec();
    bytes.extend_from_slice(&[NOP; 8]);
    let mut m = mem.clone();
    m.put_prog(CODE, &bytes);
    [Faults::NONE, Faults::NONE.with(f)].map(|faults| {
        let mut cfg = Config::new(model);
        cfg.faults = faults;
        Reference::new(cfg, st.clone(), m.clone())
    })
}

/// Runs `n` boundaries on each with `lines`.
fn run(ms: &mut [Reference; 2], n: usize, lines: &Lines) {
    for m in ms.iter_mut() {
        for _ in 0..n {
            let o = m.step(lines);
            assert!(!matches!(o, Outcome::Stop(_)), "{o:?}");
        }
    }
}

fn quiet() -> Lines {
    Lines::default()
}

fn mem() -> Memory {
    Memory::new(0x5EED)
}

#[test]
fn page_mask() {
    // MDP05 = #40h (the delta register's L3-MDP-K7, DPH = k7's form, SPRU375G p. 5-218): the page's 7 bits
    let dec = Decoder::new(L3);
    let row = dec
        .delta_rows()
        .into_iter()
        .find(|r| delta_form(RowId(*r)).is_some_and(|f| f.id == "L3-MDP-K7" && f.form == 0))
        .unwrap();
    let mut ms = pair(Fault::PageMask, L3, &state(L3), &mem(), &enc(L3, row, &[0, 0x40]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.mdp05, ms[1].st.mdp05], [0x40, 0x00]);
}

#[test]
fn intm_bit() {
    // the Lead3's INTM at ST1_55 bit 10 set holds a request (SPRU371F §5.3.2, L3-INTM-BIT10); bit 11 clear
    let mut st = state(L3);
    st.ivpd = 0x0100;
    st.ier[0] = 1 << 5;
    st.stack_mode = 1;
    assert!(getf(L3, &st, Flag::Intm) && st.st[1] & 1 << 11 == 0);
    let mut mm = mem();
    mm.put_prog(0x01_0028, &[0x00, 0x00, 0x90, 0x00]);
    let req = Lines {
        request: [1 << 5, 0],
        ..Lines::default()
    };
    let mut ms = pair(Fault::IntmBit, L3, &st, &mm, &[NOP; 4]);
    let got = ms.each_mut().map(|m| m.step(&req));
    assert_eq!(got, [Outcome::Retired, Outcome::Interrupt { vector: 5 }]);
}

#[test]
fn branch_sign() {
    // goto L7 with L = -2 (p. 5-72): back to itself
    let mut ms = pair(Fault::BranchSign, R, &state(R), &mem(), &enc(R, 96, &[0, 0x7E]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.pc, ms[1].st.pc], [CODE, CODE + 2 + 0x7E]);
}

#[test]
fn sat_bound() {
    // AC0 = AC0 + AC1 overflowing bit 31 under SATD = 1, M40 = 0: 00 7FFF FFFFh (SPRU371F §2.10.2.9)
    let mut st = state(R);
    (st.ac[0], st.ac[1]) = (0x00_7FFF_FFFF, 1);
    setf(R, &mut st, Flag::Satd, true);
    let mut ms = pair(Fault::SatBound, R, &st, &mem(), &enc(R, 57, &[0, acr(1), acr(0)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ac[0], ms[1].st.ac[0]], [0x00_7FFF_FFFF, 0x00_7FFF_FFFE]);
}

#[test]
fn sign_extend() {
    // AC0 = AC0 + T0 with T0 = 8000h under SXMD = 1: the register sign-extended (p. 5-9)
    let mut st = state(R);
    (st.ac[0], st.t[0]) = (0, 0x8000);
    assert!(getf(R, &st, Flag::Sxmd));
    let mut ms = pair(Fault::SignExtend, R, &st, &mem(), &enc(R, 57, &[0, tr(0), acr(0)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ac[0], ms[1].st.ac[0]], [0xFF_FFFF_8000, 0x00_0000_8000]);
}

#[test]
fn acov_index() {
    // AC0 = AC0 + AC1 overflowing bit 31: ACOV0 (SPRU371F §2.10.1.1)
    let mut st = state(R);
    (st.ac[0], st.ac[1]) = (0x00_7FFF_FFFF, 1);
    let mut ms = pair(Fault::AcovIndex, R, &st, &mem(), &enc(R, 57, &[0, acr(1), acr(0)]));
    run(&mut ms, 1, &quiet());
    let flags = ms
        .each_ref()
        .map(|m| (getf(R, &m.st, Flag::Acov(0)), getf(R, &m.st, Flag::Acov(1))));
    assert_eq!(flags, [(true, false), (false, true)]);
}

#[test]
fn carry_bit() {
    // AC0 = AC0 + AC1, 00 8000 0000h twice under M40 = 0: a carry out of bit 31, none out of bit 32 (§2.10.1.2)
    let mut st = state(R);
    (st.ac[0], st.ac[1]) = (0x00_8000_0000, 0x00_8000_0000);
    let mut ms = pair(Fault::CarryBit, R, &st, &mem(), &enc(R, 57, &[0, acr(1), acr(0)]));
    run(&mut ms, 1, &quiet());
    assert_eq!(ms.each_ref().map(|m| getf(R, &m.st, Flag::Carry)), [true, false]);
}

#[test]
fn shift_count() {
    // AC1 = AC0 << T1 with T1 = 40 under C54CM = 0: the count saturates to 31 (p. 5-398)
    let mut st = state(R);
    (st.ac[0], st.t[1]) = (1, 40);
    let mut ms = pair(Fault::ShiftCount, R, &st, &mem(), &enc(R, 130, &[0, 1, 0, 1]));
    run(&mut ms, 1, &quiet());
    assert_eq!(ms[0].st.ac[1], 0x00_8000_0000);
    assert_eq!(ms[1].st.ac[1], 0, "six low bits: -8");
}

#[test]
fn round_const() {
    // AC1 = rnd(AC1 + (AC0 * T0)) with a zero product, RDM = 0: 8000h added and bits 15-0 cleared (p. 5-273)
    let mut st = state(R);
    (st.ac[0], st.ac[1], st.t[0]) = (0, 0x00_1234_8000, 5);
    let mut ms = pair(Fault::RoundConst, R, &st, &mem(), &enc(R, 122, &[0, 1, 0, 0, 1]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ac[1], ms[1].st.ac[1]], [0x00_1235_0000, 0x00_1234_0000]);
}

#[test]
fn frct_product() {
    // AC1 = AC0 * T0 under FRCT = 1: the product doubled (p. 5-258; SPRU371F §2.10.2.5)
    let mut st = state(R);
    (st.ac[0], st.t[0]) = (0x00_0001_0000, 3);
    setf(R, &mut st, Flag::Frct, true);
    let mut ms = pair(Fault::FrctProduct, R, &st, &mem(), &enc(R, 124, &[0, 1, 0, 0, 0]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ac[1], ms[1].st.ac[1]], [6, 3]);
}

#[test]
fn repeat_count() {
    // repeat(#3), then AC0 = AC0 + AC1: four runs (p. 5-361)
    let mut st = state(R);
    (st.ac[0], st.ac[1]) = (0, 1);
    let code = [enc(R, 98, &[0, 3]), enc(R, 57, &[0, acr(1), acr(0)])].concat();
    let end = CODE + code.len() as u32;
    let mut ms = pair(Fault::RepeatCount, R, &st, &mem(), &code);
    for m in &mut ms {
        while m.st.pc != end {
            assert_eq!(m.step(&quiet()), Outcome::Retired);
        }
    }
    assert_eq!([ms[0].st.ac[0], ms[1].st.ac[0]], [4, 3]);
}

#[test]
fn block_count() {
    // BRC0 = #2; blockrepeat { AC0 = AC0 + AC1; AC0 = AC0 + AC1 }: three iterations (p. 5-354)
    let mut st = state(R);
    (st.ac[0], st.ac[1]) = (0, 1);
    let body = [enc(R, 57, &[0, acr(1), acr(0)]), enc(R, 57, &[0, acr(1), acr(0)])].concat();
    let code = [enc(R, 48, &[0, 2]), enc(R, 7, &[0, 2]), body].concat();
    let end = CODE + code.len() as u32;
    let mut ms = pair(Fault::BlockCount, R, &st, &mem(), &code);
    for m in &mut ms {
        while m.st.pc != end {
            assert_eq!(m.step(&quiet()), Outcome::Retired);
        }
    }
    assert_eq!([ms[0].st.ac[0], ms[1].st.ac[0]], [6, 4]);
}

/// A state whose interrupts are taken: vectors at IVPD = 0100h, the stacks at 4000h/5000h, the 32-bit-free dual stack.
fn armed(model: PageModel) -> (MachineState, Memory) {
    let mut st = state(model);
    st.ivpd = 0x0100;
    st.ivph = 0x0200;
    st.stack_mode = 1;
    setf(model, &mut st, Flag::Intm, false);
    let mut mm = mem();
    for v in 0..32u32 {
        mm.put_prog(0x01_0000 | v << 3, &[0x00, 0x00, 0x90, 0x00]);
        mm.put_prog(0x02_0000 | v << 3, &[0x00, 0x00, 0xA0, 0x00]);
    }
    mm.put_prog(0x9000, &[NOP; 8]);
    mm.put_prog(0xA000, &[NOP; 8]);
    (st, mm)
}

#[test]
fn context_order() {
    // intr(#3): ST2_55 at SP - 1, ST1_55 at SP - 2 (SPRU371F §5.2's context save, Figure 4-5)
    let (st, mm) = armed(R);
    let (st1, st2) = (st.st[1], st.st[2]);
    assert_ne!(st1, st2);
    let mut ms = pair(Fault::ContextOrder, R, &st, &mm, &enc(R, 216, &[3]));
    run(&mut ms, 1, &quiet());
    let words = ms
        .each_ref()
        .map(|m| (m.mem.data_word(0x3FFF), m.mem.data_word(0x3FFE)));
    assert_eq!(words, [(st2, st1), (st1, st2)]);
}

#[test]
fn ifr_not_cleared() {
    // a maskable request taken clears its IFR bit (SPRU371F Table 5-3)
    let (mut st, mm) = armed(R);
    st.ier[0] = 1 << 5;
    let req = Lines {
        request: [1 << 5, 0],
        ..Lines::default()
    };
    let mut ms = pair(Fault::IfrNotCleared, R, &st, &mm, &[NOP; 4]);
    for m in &mut ms {
        assert_eq!(m.step(&req), Outcome::Interrupt { vector: 5 });
    }
    assert_eq!([ms[0].st.ifr[0], ms[1].st.ifr[0]], [0, 1 << 5]);
}

#[test]
fn vector_pointer() {
    // intr(#20): vectors 16-23 through IVPH (SPRU371F Table 2-12)
    let (st, mm) = armed(R);
    let mut ms = pair(Fault::VectorPointer, R, &st, &mm, &enc(R, 216, &[20]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.pc, ms[1].st.pc], [0xA000, 0x9000]);
}

#[test]
fn call_keeps_loop() {
    // call L16 clears the loop context for the callee (SPRU371F §4.4)
    let mut st = state(R);
    st.stack_mode = 1;
    st.loop_ctx = 0x02;
    (st.rsa[0], st.rea[0]) = (0x00_7000, 0x00_7100);
    let sub = 0x9000u32;
    let mut mm = mem();
    mm.put_prog(sub, &[NOP; 8]);
    let mut ms = pair(
        Fault::CallKeepsLoop,
        R,
        &st,
        &mm,
        &enc(R, 5, &[0, (sub - (CODE + 3)) & 0xFFFF]),
    );
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.loop_ctx, ms[1].st.loop_ctx], [0, 0x02]);
}

#[test]
fn circ_wrap() {
    // T0 = *AR1+ in a 3-word circular buffer: index 2 wraps to 0 (SPRU371F §6.11.2)
    let mut st = state(R);
    setf(R, &mut st, Flag::Arlc(1), true);
    (st.bk[0], st.bsa[0], st.ar[1]) = (3, 0x0400, 2);
    let mut ms = pair(Fault::CircWrap, R, &st, &mem(), &enc(R, 229, &[tr(0), ar_inc(1)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ar[1], ms[1].st.ar[1]], [0, 3]);
}

#[test]
fn bit_rev_width() {
    // T2 = *(AR1 + T0B) with T0 = 4, an 8-point sequence: 7 -> 0 (SPRU375G p. 3-10); a circular AR1 moves so too,
    // held to no buffer (the delta register's L3-REV-CIRC and R2-REV-CIRC)
    for (model, circular) in [(R, false), (R, true), (L3, true)] {
        let mut st = state(model);
        (st.ar[1], st.t[0], st.bsa[0]) = (0x0007, 4, 0x0400);
        setf(model, &mut st, Flag::Arlc(1), circular);
        // `*(AR1 + T0B)`: PPP 1, b4 1, MMM 110 (Table 6-2, ARMS = 0)
        let mut ms = pair(
            Fault::BitRevWidth,
            model,
            &st,
            &mem(),
            &enc(model, 229, &[tr(2), 1 << 5 | 0x1D]),
        );
        run(&mut ms, 1, &quiet());
        assert_eq!(
            [ms[0].st.ar[1], ms[1].st.ar[1]],
            [0, 1],
            "{model:?} circular {circular}"
        );
    }
}

#[test]
fn page_choice() {
    // T0 = *AR5 on the Lead3: page MDP05 (US 6,658,578's pointers, L3-MDP-PAGES)
    let mut st = state(L3);
    (st.ar[5], st.mdp05, st.mdp67) = (0x1234, 0, 1);
    let mut mm = mem();
    mm.set_data(0x00_1234, 0xAAAA);
    mm.set_data(0x01_1234, 0x5555);
    let mut ms = pair(Fault::PageChoice, L3, &st, &mm, &enc(L3, 229, &[tr(0), ar(5)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.t[0], ms[1].st.t[0]], [0xAAAA, 0x5555]);
}

#[test]
fn circ_bsa() {
    // T0 = *AR1, AR1 circular at index F1h of a 100h-word buffer: BSA01 + AR1 (SPRU371F §6.11.2)
    let mut st = state(R);
    setf(R, &mut st, Flag::Arlc(1), true);
    (st.bk[0], st.bsa[0], st.ar[1]) = (0x100, 0x0200, 0x00F1);
    let mut mm = mem();
    mm.set_data(0x02F1, 0x1111);
    mm.set_data(0x00F1, 0x2222);
    let mut ms = pair(Fault::CircBsa, R, &st, &mm, &enc(R, 229, &[tr(0), ar(1)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.t[0], ms[1].st.t[0]], [0x1111, 0x2222]);
}

#[test]
fn dual_order() {
    // *AR1 = *AR1+ (Ymem = Xmem, p. 5-254): both addresses from AR1 before the instruction (SPRU371F §6.4.2)
    let mut st = state(R);
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0xBEEF);
    mm.set_data(0x0301, 0);
    let mut ms = pair(Fault::DualOrder, R, &st, &mm, &enc(R, 175, &[1, 1, 1, 0]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].mem.data_word(0x0301), ms[1].mem.data_word(0x0301)], [0, 0xBEEF]);
}

#[test]
fn c54cm_bk() {
    // T0 = *AR4+ under C54CM = 1: AR4 in BK03's 4-word buffer (SPRU371F §6.11.3), not BK47's 16
    let mut st = state(R);
    setf(R, &mut st, Flag::C54cm, true);
    setf(R, &mut st, Flag::Arlc(4), true);
    (st.bk[0], st.bk[1], st.ar[4]) = (4, 16, 3);
    let mut ms = pair(Fault::C54cmBk, R, &st, &mem(), &enc(R, 229, &[tr(0), ar_inc(4)]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ar[4], ms[1].st.ar[4]], [0, 4]);
}

#[test]
fn long_step() {
    // pair(HI(AC0)) = *AR1+: a long operand steps by 2 (p. 5-188)
    let mut st = state(R);
    st.ar[1] = 0x0200;
    let mut ms = pair(Fault::LongStep, R, &st, &mem(), &enc(R, 360, &[ar_inc(1), 0]));
    run(&mut ms, 1, &quiet());
    assert_eq!([ms[0].st.ar[1], ms[1].st.ar[1]], [0x0202, 0x0201]);
}
