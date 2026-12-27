// SPDX-License-Identifier: MPL-2.0

//! **MMRs through a pointer in soft-dual packets, over the browser executor**: programs whose packets' first member
//! reads a memory-mapped register through an AR that does not move (an accumulator's or a T register's word,
//! `L3-SD-XMEM-MMR`), straight and in local block repeats, run by blocks lowered to wasm, compiled by the engine that
//! runs this module and called through its function table (`JsHost<C55x<Ram80K>>`, the A-DSP's geometry), each held to
//! a shadow interpreter after every block and step ([`crate::prog::lockstep`]). A block takes the pointer at its entry
//! value, checked there, and maps the read to its register, so nearly every bundle runs in blocks; on the guarded path
//! every such packet left its block. A word read through the second member's `Ymem` is a bus error the packet goes on
//! from (`L3-SD-YMEM-MMR`): it leaves its block, and both sides raise it alike. The accesses the interpreter stops at
//! (a write through either operand) stop alike. The programs are those of the native suite (`xlat_synth`'s `mmr`),
//! built with the encoder: no firmware, no recorded world.

use ngfxe_cpu_c55x::{Config, Lead3, Mode, StatusLayout};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::soft_dual;
use ngfxe_xlat_c55x::{Geometry, Ram80K};
use ngfxe_xlat_testkit::replay::start_regs;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::prog::{RamBus, Rng, Tally, ins, lockstep};

/// The bundles a case runs.
const STEPS: u64 = 1_200;
/// The cases whose packets read MMRs, and those ending in an access the interpreter stops at.
const CASES: u64 = 48;
const STOPPING: u64 = 16;
/// The cases with a packet whose access is a bus error.
const BUS_ERRORS: u64 = 16;

/// Where the program lies (program bytes).
const CODE: u32 = 0x8000;
/// `MOV [rnd(]Smem << Tx[)], ACx`: a packet's load.
const LOAD: &str = "11011101 MMMMMMMM xrddtt11";
/// `MOV src, Smem`: a packet's store.
const STORE: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
/// `MOV K16, dst` (an AR's code 8 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `ADD #k4, dst`, a plain instruction between the packets.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `BRC0 = #k12`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
/// `RPTBLOCAL pmad` (the offset of the body's last bundle from its start).
const RPTBLOCAL: &str = "0100101E 1lllllll";

/// The MMRs read through AR0: T0-T3, AC2's and AC3's low and high words.
const READ: [u32; 8] = [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x28, 0x29];
/// Those AR1 points at for the accesses the interpreter stops at: T2, T3, AC3's low and high words, AR5.
const OTHER: [u32; 5] = [0x22, 0x23, 0x28, 0x29, 0x15];
/// The RAM the other members move through (AR2, AR3), past the program and its stacks.
const DATA: [u32; 2] = [0x9000, 0xA400];

/// A packet's access to an MMR.
#[derive(Clone, Copy)]
enum Kind {
    /// The first member's `Xmem` read: the block's.
    XmemRead,
    /// The second member's `Ymem` read: a bus error.
    YmemRead,
    /// The second member's `Ymem` write: the interpreter stops.
    YmemWrite,
    /// The first member's `Xmem` write: the interpreter stops.
    XmemWrite,
}

/// A soft-dual packet of `kind`: a load and a store, the one reaching an MMR through AR0 (a read) or AR1, the other
/// through AR2 or AR3 moving in the RAM.
fn packet(rng: &mut Rng, kind: Kind, out: &mut Vec<u8>) {
    let ram = dual_indirect(2 + rng.below(2) as u32, 1) as u8;
    let fields = [(b'r', rng.bit()), (b'd', rng.bit()), (b't', rng.bit())];
    let load = encode_bits(LOAD, &fields, false, None, &[]).unwrap();
    // a source register the other member does not write: T2, T3 or AR4-AR7
    let src = [6, 7, 12, 13, 14, 15][rng.below(6) as usize];
    let store = encode_bits(STORE, &[(b'S', src)], false, None, &[]).unwrap();
    let (x0, x1) = (dual_indirect(0, 0) as u8, dual_indirect(1, 0) as u8);
    let p = match kind {
        Kind::XmemRead => soft_dual::encode_memory(&load, &store, x0, ram),
        Kind::YmemRead => soft_dual::encode_memory(&store, &load, ram, x1),
        Kind::YmemWrite => soft_dual::encode_memory(&load, &store, ram, x1),
        Kind::XmemWrite => soft_dual::encode_memory(&store, &load, x1, ram),
    };
    out.extend_from_slice(p.unwrap().bytes());
}

/// A program: AR0 at an MMR to read, AR1 at another, AR2 and AR3 in the RAM; then straight runs of packets that read
/// through AR0 and local block repeats over one to three of them, among plain instructions, and with `last` one packet
/// of that kind; then a branch back to the start.
fn program(rng: &mut Rng, last: Option<Kind>) -> Vec<u8> {
    let mut out = Vec::new();
    let read = READ[rng.below(READ.len() as u64) as usize];
    ins(&mut out, MOV_K16, &[(b'K', read), (b'D', 8)], false, &[]);
    let other = OTHER[rng.below(OTHER.len() as u64) as usize];
    ins(&mut out, MOV_K16, &[(b'K', other), (b'D', 9)], false, &[]);
    for (i, d) in DATA.iter().enumerate() {
        let at = d + rng.below(0x100) as u32;
        ins(&mut out, MOV_K16, &[(b'K', at), (b'D', 10 + i as u32)], false, &[]);
    }
    for _ in 0..5 {
        match rng.below(4) {
            0 => {
                for _ in 0..=rng.below(3) {
                    packet(rng, Kind::XmemRead, &mut out);
                }
            }
            1 | 2 => {
                let mut body = Vec::new();
                for _ in 0..rng.below(3) {
                    packet(rng, Kind::XmemRead, &mut body);
                }
                let l = body.len() as u32;
                packet(rng, Kind::XmemRead, &mut body);
                ins(&mut out, BRC0_K12, &[(b'k', 4 + rng.below(28) as u32)], false, &[]);
                ins(&mut out, RPTBLOCAL, &[(b'l', l)], false, &[]);
                out.extend_from_slice(&body);
            }
            _ => ins(&mut out, ADD_K4, &[(b'k', rng.bits(4)), (b'D', rng.bit())], false, &[]),
        }
    }
    if let Some(k) = last {
        packet(rng, k, &mut out);
    }
    // back to the start, then NOPs so that the memory's random bytes after it are never read as its parallel second
    let back = -(out.len() as i32 + 3);
    ins(&mut out, B_L16, &[(b'L', back as u32 & 0xFFFF)], false, &[]);
    out.extend_from_slice(&[0x20, 0x20]);
    out
}

/// Case `k`'s core and bus (of `seed`): its program at [`CODE`] over random memory, the accumulators drawn, the T
/// registers small, the status bits the loads read drawn, C54CM off, every pointer linear, the pages 0.
fn world(seed: u64, k: u64, last: Option<Kind>) -> (Box<Lead3<RamBus>>, RamBus) {
    let mut rng = Rng(seed ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ram = vec![0u8; Ram80K::WINDOW_BYTES];
    for b in ram.iter_mut() {
        *b = rng.bits(8) as u8;
    }
    let code = program(&mut rng, last);
    let at = CODE as usize;
    ram[at..at + code.len()].copy_from_slice(&code);
    let mut core: Box<Lead3<RamBus>> = Box::new(Lead3::new(Config::lead3()));
    {
        let r = core.regs_mut();
        start_regs(r);
        for a in &mut r.ac {
            *a = rng.next() & 0xFF_FFFF_FFFF;
        }
        for t in &mut r.t {
            *t = (rng.below(17) as u16).wrapping_sub(8);
        }
        let set = |r: &mut ngfxe_cpu_c55x::Regs, m, v| ngfxe_cpu_c55x::status::set(StatusLayout::Lead3, r, m, v);
        set(r, Mode::C54cm, false);
        for m in [Mode::Sxmd, Mode::M40, Mode::Satd, Mode::Rdm, Mode::Tc1, Mode::Carry] {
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

/// The cases over the wasm executor, as a JSON line `{"kind":"mmr","ok":…,"lines":[…],"failed":…}`: exact, none of
/// the reading cases stopped and at least 95 % of their bundles in blocks; no case of a bus error stopped; every case
/// of an access the interpreter stops at stopped, alike.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn mmr_gate() -> String {
    let mut lines = Vec::new();
    let mut failed = None;
    let mut reads = Tally::default();
    for k in 0..CASES {
        if let Err(why) = lockstep(k, STEPS, &|| world(0x3A3B_0101, k, None), &mut reads) {
            failed = Some(why);
            break;
        }
    }
    if failed.is_none() && reads.stopped != 0 {
        failed = Some(format!("{} of the reading cases stopped", reads.stopped));
    }
    if failed.is_none() && reads.in_blocks * 100 < reads.steps * 95 {
        failed = Some(format!(
            "too few bundles in blocks: {} of {}",
            reads.in_blocks, reads.steps
        ));
    }
    lines.push(format!(
        "soft-dual packets reading MMRs through a pointer: {} cases exact; {} of {} bundles in blocks",
        reads.cases, reads.in_blocks, reads.steps
    ));
    if failed.is_none() {
        let mut errors = Tally::default();
        for k in 0..BUS_ERRORS {
            if let Err(why) = lockstep(k, STEPS, &|| world(0x3A3B_0105, k, Some(Kind::YmemRead)), &mut errors) {
                failed = Some(why);
                break;
            }
        }
        if failed.is_none() && (errors.stopped != 0 || errors.bus_errors < errors.cases) {
            failed = Some(format!(
                "{} of {} cases of a bus error stopped, {} raised",
                errors.stopped, errors.cases, errors.bus_errors
            ));
        }
        lines.push(format!(
            "packets whose Ymem reads an MMR: {} cases exact, {} bus errors; {} of {} bundles in blocks",
            errors.cases, errors.bus_errors, errors.in_blocks, errors.steps
        ));
    }
    let mut stops = Tally::default();
    if failed.is_none() {
        for k in 0..STOPPING {
            let last = if k % 2 == 0 { Kind::YmemWrite } else { Kind::XmemWrite };
            if let Err(why) = lockstep(k, STEPS, &|| world(0x3A3B_0103, k, Some(last)), &mut stops) {
                failed = Some(why);
                break;
            }
        }
        if failed.is_none() && stops.stopped != stops.cases {
            failed = Some(format!(
                "{} of {} cases of an access the interpreter stops at stopped",
                stops.stopped, stops.cases
            ));
        }
        lines.push(format!(
            "the accesses the interpreter stops at: {} of {} cases stopped alike",
            stops.stopped, stops.cases
        ));
    }
    crate::gate_json("mmr", &lines, failed.as_deref())
}
