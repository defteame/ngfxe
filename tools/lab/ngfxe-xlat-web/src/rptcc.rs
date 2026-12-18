// SPDX-License-Identifier: MPL-2.0

//! **Conditional single repeats over the browser executor** (`RPTCC k8, cond`): programs that repeat a bundle while a
//! condition holds, the condition one the bundle moves (an AR or a T register counted down, an accumulator stepped) or
//! one it leaves alone (TC1, CARRY), the count running out first in some and the condition failing first, at any
//! iteration, in others; over plain rows, a soft-dual packet that reads an MMR through a pointer and a parallel pair; in
//! straight runs and local block repeats. Blocks lowered to wasm, compiled by the engine that runs this module and
//! called through its function table (`JsHost<C55x<Ram80K>>`, the A-DSP's geometry) run the iterations while the
//! condition holds and leave where it fails, each block and step held to a shadow interpreter
//! ([`crate::prog::lockstep`]). The programs are those of the native suite (`xlat_synth`'s `rptcc`), built with the
//! encoder: no firmware, no recorded world.

use ngfxe_cpu_c55x::{Config, Lead3, Mode, StatusLayout};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::soft_dual;
use ngfxe_xlat_c55x::{Geometry, Ram80K};
use ngfxe_xlat_testkit::replay::start_regs;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::prog::{RamBus, Rng, Tally, ins, lockstep};

/// The bundles a case runs.
const STEPS: u64 = 1_500;
/// The cases.
const CASES: u64 = 64;

/// Where the program lies (program bytes).
const CODE: u32 = 0x8000;
/// `RPTCC k8, cond`.
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
/// `SUB #k4, dst`.
const SUB_K4: &str = "0100001E kkkkDDDD";
/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `MOV [rnd(]Smem << Tx[)], ACx`, a packet's load.
const LOAD: &str = "11011101 MMMMMMMM xrddtt11";
/// `MOV src, Smem`, a packet's store.
const STORE: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
/// `MOV K16, dst` (an AR's code 8 + n, a T register's 4 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `BRC0 = #k12`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
/// `RPTBLOCAL pmad` (the offset of the body's last bundle from its start).
const RPTBLOCAL: &str = "0100101E 1lllllll";
/// The RAM the pointers move through (AR2, AR3).
const DATA: [u32; 2] = [0x9000, 0xA400];

/// A condition's code: `src RELOP #0` (group 0-5, the register's code), or one of TC1, CARRY (group 6, low 4 and 6)
/// and their negations (group 7).
const fn relop(group: u32, reg: u32) -> u32 {
    group << 4 | reg
}

/// `RPTCC` over one bundle, its condition and the bundle drawn together: a register counted down while it is not 0 (or
/// above 0), an accumulator stepped while it is below 0, a packet reading an MMR while TC1 holds (or not), a pair while
/// AR4 is not 0, a T register stepped while CARRY holds (or not).
fn repeat(rng: &mut Rng, out: &mut Vec<u8>) {
    let k = rng.below(40) as u32;
    match rng.below(5) {
        0 => {
            // AR4 or T2 counted down: the condition fails when it reaches 0, unless the count runs out first
            let reg = if rng.bit() == 1 { 12 } else { 6 };
            let group = if rng.bit() == 1 { 1 } else { 4 };
            ins(out, RPTCC, &[(b'k', k), (b'C', relop(group, reg))], false, &[]);
            ins(out, SUB_K4, &[(b'k', 1 + rng.below(3) as u32), (b'D', reg)], false, &[]);
        }
        1 => {
            // AC0 stepped up from below 0: fails at or past 0 (AC0 < 0)
            ins(out, RPTCC, &[(b'k', k), (b'C', relop(2, 0))], false, &[]);
            ins(out, ADD_K4, &[(b'k', 1 + rng.below(8) as u32), (b'D', 0)], false, &[]);
        }
        2 => {
            // a soft-dual packet reading an MMR through AR0 while TC1 (or its negation) holds: the bundle leaves the
            // condition alone, so the count ends the repeat, or the first test fails
            let code = if rng.bit() == 1 { 0x74 } else { 0x64 };
            ins(out, RPTCC, &[(b'k', k), (b'C', code)], false, &[]);
            let fields = [(b'r', rng.bit()), (b'd', rng.bit()), (b't', rng.bit())];
            let load = encode_bits(LOAD, &fields, false, None, &[]).unwrap();
            let src = [6, 7, 13, 14, 15][rng.below(5) as usize];
            let store = encode_bits(STORE, &[(b'S', src)], false, None, &[]).unwrap();
            let y = dual_indirect(2 + rng.below(2) as u32, 1) as u8;
            let p = soft_dual::encode_memory(&load, &store, dual_indirect(0, 0) as u8, y).unwrap();
            out.extend_from_slice(p.bytes());
        }
        3 => {
            // a parallel pair: AR4 counted down beside AC1 stepped, while AR4 is not 0
            ins(out, RPTCC, &[(b'k', k), (b'C', relop(1, 12))], false, &[]);
            ins(out, SUB_K4, &[(b'k', 1), (b'D', 12)], false, &[]);
            ins(out, ADD_K4, &[(b'k', 1 + rng.below(4) as u32), (b'D', 1)], true, &[]);
        }
        _ => {
            // CARRY (or not): left alone by the bundle
            let code = if rng.bit() == 1 { 0x76 } else { 0x66 };
            ins(out, RPTCC, &[(b'k', k), (b'C', code)], false, &[]);
            ins(out, ADD_K4, &[(b'k', rng.bits(4)), (b'D', 7)], false, &[]);
        }
    }
}

/// A program: the counted registers and pointers set (AR0 at an MMR, AR2 and AR3 in the RAM, AR4 and T2 small), then
/// conditional repeats straight and inside local block repeats, among plain instructions; then a branch back to the
/// start.
fn program(rng: &mut Rng) -> Vec<u8> {
    let mut out = Vec::new();
    let mmr = [0x22, 0x23, 0x24, 0x25][rng.below(4) as usize];
    ins(&mut out, MOV_K16, &[(b'K', mmr), (b'D', 8)], false, &[]);
    for (i, d) in DATA.iter().enumerate() {
        let at = d + rng.below(0x100) as u32;
        ins(&mut out, MOV_K16, &[(b'K', at), (b'D', 10 + i as u32)], false, &[]);
    }
    ins(
        &mut out,
        MOV_K16,
        &[(b'K', rng.below(30) as u32), (b'D', 12)],
        false,
        &[],
    );
    ins(
        &mut out,
        MOV_K16,
        &[(b'K', rng.below(30) as u32), (b'D', 6)],
        false,
        &[],
    );
    for _ in 0..5 {
        match rng.below(4) {
            0 | 1 => repeat(rng, &mut out),
            2 => {
                let mut body = Vec::new();
                ins(
                    &mut body,
                    MOV_K16,
                    &[(b'K', rng.below(12) as u32), (b'D', 12)],
                    false,
                    &[],
                );
                repeat(rng, &mut body);
                // the body's last bundle a plain one (a repeat set up there stops the core)
                let l = body.len() as u32;
                ins(&mut body, ADD_K4, &[(b'k', 1), (b'D', 13)], false, &[]);
                ins(&mut out, BRC0_K12, &[(b'k', 2 + rng.below(10) as u32)], false, &[]);
                ins(&mut out, RPTBLOCAL, &[(b'l', l)], false, &[]);
                out.extend_from_slice(&body);
            }
            _ => ins(&mut out, ADD_K4, &[(b'k', rng.bits(4)), (b'D', rng.bit())], false, &[]),
        }
    }
    let back = -(out.len() as i32 + 3);
    ins(&mut out, B_L16, &[(b'L', back as u32 & 0xFFFF)], false, &[]);
    out.extend_from_slice(&[0x20, 0x20]);
    out
}

/// Case `k`'s core and bus: its program at [`CODE`] over random memory, the accumulators drawn (AC0 a little below 0 in
/// half the cases, so that a repeat stepping it ends on its condition), the T registers small, the status bits the rows
/// and the conditions read drawn, C54CM off, every pointer linear, the pages 0.
fn world(k: u64) -> (Box<Lead3<RamBus>>, RamBus) {
    let mut rng = Rng(0x2C2C_0101 ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ram = vec![0u8; Ram80K::WINDOW_BYTES];
    for b in ram.iter_mut() {
        *b = rng.bits(8) as u8;
    }
    let code = program(&mut rng);
    let at = CODE as usize;
    ram[at..at + code.len()].copy_from_slice(&code);
    let mut core: Box<Lead3<RamBus>> = Box::new(Lead3::new(Config::lead3()));
    {
        let r = core.regs_mut();
        start_regs(r);
        for a in &mut r.ac {
            *a = rng.next() & 0xFF_FFFF_FFFF;
        }
        if rng.bit() == 1 {
            r.ac[0] = 0u64.wrapping_sub(1 + rng.below(60)) & 0xFF_FFFF_FFFF;
        }
        for t in &mut r.t {
            *t = (rng.below(17) as u16).wrapping_sub(8);
        }
        let set = |r: &mut ngfxe_cpu_c55x::Regs, m, v| ngfxe_cpu_c55x::status::set(StatusLayout::Lead3, r, m, v);
        set(r, Mode::C54cm, false);
        for m in [
            Mode::Sxmd,
            Mode::M40,
            Mode::Satd,
            Mode::Rdm,
            Mode::Tc1,
            Mode::Tc2,
            Mode::Carry,
        ] {
            set(r, m, rng.bit() == 1);
        }
        for m in [
            Mode::Ar0lc,
            Mode::Ar1lc,
            Mode::Ar2lc,
            Mode::Ar3lc,
            Mode::Ar4lc,
            Mode::Ar5lc,
            Mode::Ar6lc,
            Mode::Ar7lc,
            Mode::Cdplc,
        ] {
            set(r, m, false);
        }
    }
    core.force_pc(CODE);
    (core, RamBus::new(ram))
}

/// The cases over the wasm executor, as a JSON line `{"kind":"rptcc","ok":…,"lines":[…],"failed":…}`: exact, at most a
/// tenth of the cases stopped, at least 80 % of the bundles in blocks.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn rptcc_gate() -> String {
    let mut t = Tally::default();
    let mut failed = None;
    for k in 0..CASES {
        if let Err(why) = lockstep(k, STEPS, &|| world(k), &mut t) {
            failed = Some(why);
            break;
        }
    }
    if failed.is_none() && t.stopped * 10 > t.cases {
        failed = Some(format!("{} of {} cases stopped", t.stopped, t.cases));
    }
    if failed.is_none() && t.in_blocks * 100 < t.steps * 80 {
        failed = Some(format!("too few bundles in blocks: {} of {}", t.in_blocks, t.steps));
    }
    let lines = [format!(
        "conditional single repeats: {} cases exact ({} stopped alike); {} of {} bundles in blocks",
        t.cases, t.stopped, t.in_blocks, t.steps
    )];
    crate::gate_json("rptcc", &lines, failed.as_deref())
}
