// SPDX-License-Identifier: MPL-2.0

//! The descent, the census and the coverage on synthetic images built here in code (never cut from firmware): a
//! DCT-4 flash with the MCU entry, the vector table and code at the vector targets, executed in place.
//!
//! Negative controls: a branch planted into the middle of an instruction is found as an overlap; a planted unassigned
//! head stops the descent; a port planted behind an AR is found by the census; the earlier rules land a call that
//! opens a pair two bytes short of its callee, and the Lead3's do not.

use ngfxe_fw_analyze::c55x::calls::{CallGraph, Root, mdi};
use ngfxe_fw_analyze::c55x::census::{block_of, census, mcu_of_port, status_census};
use ngfxe_fw_analyze::c55x::coverage::{BlockClass, coverage, linear};
use ngfxe_fw_analyze::c55x::{Open, Options, Rules, TableKind, descend, descend_with_tables};
use ngfxe_fw_mcu::dsp::boot::{Cinit, CinitRecord};
use ngfxe_fw_mcu::dsp::{Flash, Program, Vector, VectorClass};
use ngfxe_isa_c55x::decode::Unknown;
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::table::Qual;

const PROG: u32 = 0x0080_0000;
const END: u32 = 0x0100_8000;

/// An image whose vectors all point at `entry` and whose flash holds `code` at program address `at`.
fn image(entry: u32, code: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut img = vec![0xFFu8; (END - 0x0100_0000) as usize];
    let imm = (END - 0x0100_0108) >> 2;
    img[0x100..0x104].copy_from_slice(&(0xEA00_0000 | imm).to_be_bytes());
    img[0x104..0x106].copy_from_slice(&0x00FEu16.to_be_bytes());
    for v in 0..32usize {
        let at = 0x106 + 8 * v;
        img[at] = 0x6A;
        img[at + 1..at + 4].copy_from_slice(&entry.to_be_bytes()[1..]);
        img[at + 4..at + 8].copy_from_slice(&[0x20; 4]);
    }
    for (at, b) in code {
        let o = (at - PROG) as usize;
        img[o..o + b.len()].copy_from_slice(b);
    }
    img
}

/// Encodes one instruction.
fn e(bits: &str, f: &[(u8, u32)], par: bool, ext: Option<u32>, q: &[Qual]) -> Vec<u8> {
    encode_bits(bits, f, par, ext, q).unwrap().bytes().to_vec()
}

const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
const CALL_L16: &str = "0000100E LLLLLLLL LLLLLLLL";
const RET: &str = "0100100E xxxxx100";
const NOP: &str = "0010000E";
const MOV_K4: &str = "0011110E kkkkDDDD";
const MOV_K16_D: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const MOV_S_M: &str = "1100SSSS MMMMMMMM";
const MOV_M_D: &str = "1010DDDD MMMMMMMM";
const CMP_K16: &str = "11110000 MMMMMMMM KKKKKKKK KKKKKKKK";

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

#[test]
fn a_branch_into_an_instruction_is_found_as_an_overlap() {
    // at 0x801000: B +1 (into the second byte of the 4-byte CMP that follows the fall-through NOP)
    let start = PROG + 0x1000;
    let cmp = e(CMP_K16, &[(b'M', 0x02), (b'K', 0x1234)], false, None, &[]);
    // B to start+3+1+1: the NOP at +3, the CMP at +4, its second byte at +5
    let code = cat(&[
        e(
            "0000010E xCCCCCCC LLLLLLLL",
            &[(b'C', 0b110_0100), (b'L', 2)],
            false,
            None,
            &[],
        ),
        e(NOP, &[], false, None, &[]),
        cmp,
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let flash = Flash::of(&img).unwrap();
    let reach = descend(&Program::new(flash, &[]), &[start], &Options::LEAD3);
    assert_eq!(reach.overlaps(), vec![start + 5], "the planted overlap");
    // without the plant, none
    let code = cat(&[e(NOP, &[], false, None, &[]), e(RET, &[], false, None, &[])]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    assert!(reach.overlaps().is_empty());
    assert_eq!((reach.instructions(), reach.bytes()), (2, 3));
}

#[test]
fn a_call_that_opens_a_pair_counts_from_the_pair() {
    // CALL L16 || MOV #1, AR3 (the partner carries the parallel-enable bit); the callee at F, a RET at F-2
    let start = PROG + 0x2000;
    let callee = PROG + 0x2040;
    let partner = e(MOV_K4, &[(b'k', 1), (b'D', 11)], true, None, &[]);
    let off = callee - (start + 3 + partner.len() as u32);
    let code = cat(&[
        e(CALL_L16, &[(b'L', off)], false, None, &[]),
        partner.clone(),
        e(B_L16, &[(b'L', 0xFFFD)], false, None, &[]), // B to itself: 3 bytes, offset -3
    ]);
    let tail = cat(&[
        e(RET, &[], false, None, &[]),
        e(NOP, &[], false, None, &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code), (callee - 2, tail)]);
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    let lead3 = descend(&program, &[start], &Options::LEAD3);
    assert!(lead3.xrefs.contains_key(&callee), "the Lead3 rules land on the callee");
    let earlier = descend(
        &program,
        &[start],
        &Options {
            rules: Rules::EARLIER,
            decode: ngfxe_isa_c55x::decode::decode,
        },
    );
    assert!(
        earlier.xrefs.contains_key(&(callee - 2)),
        "the earlier rules land two bytes short, on the RET"
    );
    // RET || x: the partner is decoded with it under the Lead3 rules, not under the earlier ones
    let ret_pair = PROG + 0x3000;
    let code = cat(&[
        e(RET, &[], false, None, &[]),
        e(MOV_K4, &[(b'k', 2), (b'D', 8)], true, None, &[]),
    ]);
    let img = image(ret_pair, &[(ret_pair, code)]);
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    assert_eq!(descend(&program, &[ret_pair], &Options::LEAD3).instructions(), 2);
    let earlier_opts = Options {
        rules: Rules::EARLIER,
        decode: ngfxe_isa_c55x::decode::decode,
    };
    assert_eq!(descend(&program, &[ret_pair], &earlier_opts).instructions(), 1);
}

#[test]
fn the_census_resolves_ports_and_joins_them_to_the_block_map() {
    let start = PROG + 0x4000;
    let code = cat(&[
        // MOV #8025h, AR0 ; MOV T1, port(*AR0)  -- a write through the AR (CTSI +0x4A)
        e(MOV_K16_D, &[(b'K', 0x8025), (b'D', 8)], false, None, &[]),
        e(MOV_S_M, &[(b'S', 5), (b'M', 0x01)], false, None, &[Qual::PortWrite]),
        // MOV port(#0801h), T0  -- a read of an explicit port no MCU block holds
        e(MOV_M_D, &[(b'D', 4), (b'M', 0x51)], false, Some(0x0801), &[]),
        // MOV mmap(@37h), T1
        e(MOV_M_D, &[(b'D', 5), (b'M', 0x37 << 1)], false, None, &[Qual::Mmap]),
        // a branch forgets the AR: the next port access through AR0 is unresolved
        e(
            "0000010E xCCCCCCC LLLLLLLL",
            &[(b'C', 0b110_0100), (b'L', 0)],
            false,
            None,
            &[],
        ),
        e(MOV_S_M, &[(b'S', 5), (b'M', 0x01)], false, None, &[Qual::PortWrite]),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    let c = census(&reach.in_flash_order());
    assert_eq!(c.ports.keys().copied().collect::<Vec<_>>(), [0x0801, 0x8025]);
    assert_eq!((c.ports[&0x8025].writes, c.ports[&0x8025].reads), (1, 0));
    assert_eq!((c.ports[&0x0801].writes, c.ports[&0x0801].reads), (0, 1));
    assert_eq!(c.unresolved, (0, 1));
    assert_eq!(c.mmrs.get(&0x37), Some(&1));
    assert_eq!(c.joined(), (vec![0x8025], vec![0x0801]));
    assert_eq!(mcu_of_port(0x8025), 0x0601_004A);
    assert_eq!(block_of(mcu_of_port(0x8025)), Some(("CTSI", 0x4A)));
    assert_eq!(block_of(mcu_of_port(0x8480)), Some(("MFI", 0)));
    assert_eq!(block_of(mcu_of_port(0x0801)), None);
}

#[test]
fn coverage_classes_reached_blocks_as_code() {
    let start = PROG + 0x0800;
    let mut code = Vec::new();
    for _ in 0..200 {
        code.extend(e(NOP, &[], false, None, &[]));
    }
    code.extend(e(RET, &[], false, None, &[]));
    let img = image(start, &[(start, code)]);
    let flash = Flash::of(&img).unwrap();
    let reach = descend(&Program::new(flash, &[]), &[start], &Options::LEAD3);
    let blocks = coverage(&flash, &reach, &linear(&flash));
    let b = blocks.iter().find(|b| b.start == 0x0100_0800).unwrap();
    assert_eq!((b.reached, b.class), (202, BlockClass::Code));
    assert!(
        blocks
            .first()
            .is_some_and(|b| b.start == 0x0100_0000 && b.bytes == 0x400 - 0x104)
    );
    assert_eq!(blocks.len(), (END - 0x0100_0000) as usize / 0x400);
}

#[test]
fn a_planted_unassigned_head_stops_the_descent() {
    // NOP; 8Ah (a head SPRU374G leaves unassigned); NOP; RET: the descent stops at the 8A and goes no further
    let start = PROG + 0x5000;
    let mut code = e(NOP, &[], false, None, &[]);
    code.push(0x8A);
    code.extend(e(NOP, &[], false, None, &[]));
    code.extend(e(RET, &[], false, None, &[]));
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    assert_eq!(reach.stops(), vec![(start + 1, Unknown::Head(0x8A))]);
    assert_eq!(reach.instructions(), 1, "nothing after the stop is decoded");
    assert!(!reach.sites.contains_key(&(start + 2)));
}

const BSET_ST1: &str = "0100011E kkkk0011";
const BCLR_ST1: &str = "0100011E kkkk0010";
const BSET_ST3: &str = "0100011E kkkk0111";
const MOV_K_BSA23: &str = "01111000 kkkkkkkk kkkkkkkk xxx0100x";
const MOV_K_BSA45: &str = "01111000 kkkkkkkk kkkkkkkk xxx0101x";
const MOV_K_BK03: &str = "0001011E kkkkkkkk kkkk0100";
const MOV_K_BK47: &str = "0001011E kkkkkkkk kkkk0101";
const MOV_K16_M: &str = "11100110 MMMMMMMM KKKKKKKK";

#[test]
fn the_status_census_counts_bits_and_the_nops_after_them() {
    let start = PROG + 0x6000;
    let nop = || e(NOP, &[], false, None, &[]);
    let code = cat(&[
        e(BSET_ST1, &[(b'k', 10)], false, None, &[]),
        nop(),
        nop(),
        nop(),
        nop(),
        e(BCLR_ST1, &[(b'k', 10)], false, None, &[]),
        e(BSET_ST3, &[(b'k', 1)], false, None, &[]),
        // MOV #-1, mmap(@ST1): a whole write of the alias, every bit set
        e(
            MOV_K16_M,
            &[(b'M', 0x07 << 1), (b'K', 0xFF)],
            false,
            None,
            &[Qual::Mmap],
        ),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    let st = status_census(&reach);
    let intm = &st.bits[&(1, 10)];
    assert_eq!((intm.sets, intm.clears), (1, 1));
    assert_eq!(
        intm.set_nops.get(&4),
        Some(&1),
        "the set is followed by exactly four NOPs"
    );
    assert_eq!(intm.clear_nops.get(&0), Some(&1));
    assert_eq!((st.bits[&(3, 1)].sets, st.bits[&(3, 1)].clears), (1, 0));
    assert_eq!(st.writes[&0x07].get("MOV {K}, {M}"), Some(&1));
    assert!(
        (0..16).all(|b| st.masked[&(0x07, b)] == (1, 0, 0)),
        "K8 -1 sign-extends: every bit set"
    );
}

#[test]
fn the_mdi_is_two_rings_back_to_back_and_its_cursors_by_side() {
    // the m2d ring at 0x6000 and the d2m ring right after it, as circular buffers of 250 words; the code reads the
    // m2d head and writes the m2d tail and the d2m head (the MCU's layout of the four cursors after the rings)
    let start = PROG + 0x7000;
    let code = cat(&[
        e(MOV_K_BSA23, &[(b'k', 0x6000)], false, None, &[]),
        e(MOV_K_BK03, &[(b'k', 250)], false, None, &[]),
        e(MOV_K_BSA45, &[(b'k', 0x60FA)], false, None, &[]),
        e(MOV_K_BK47, &[(b'k', 250)], false, None, &[]),
        // MOV *abs16(#61F4h), T0 ; MOV T0, *abs16(#61F5h) ; MOV T0, *abs16(#61F6h)
        e(MOV_M_D, &[(b'D', 4), (b'M', 0x11)], false, Some(0x61F4), &[]),
        e(MOV_S_M, &[(b'S', 4), (b'M', 0x11)], false, Some(0x61F5), &[]),
        e(MOV_S_M, &[(b'S', 4), (b'M', 0x11)], false, Some(0x61F6), &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    let m = mdi(&reach).unwrap();
    assert_eq!((m.m2d, m.d2m, m.d2m_slots, m.setups.len()), (0x6000, 0x60FA, 250, 2));
    assert_eq!(m.cursor_base(), 0x61F4);
    let reads: Vec<usize> = m.cursors.iter().map(|c| c.0.len()).collect();
    let writes: Vec<usize> = m.cursors.iter().map(|c| c.1.len()).collect();
    assert_eq!((reads, writes), (vec![1, 0, 0, 0], vec![0, 1, 1, 0]));
    // the later layout: a d2m ring of 500, the cursors after it at 0x62EE
    let code = cat(&[
        e(MOV_K_BSA23, &[(b'k', 0x6000)], false, None, &[]),
        e(MOV_K_BK03, &[(b'k', 250)], false, None, &[]),
        e(MOV_K_BSA45, &[(b'k', 0x60FA)], false, None, &[]),
        e(MOV_K_BK47, &[(b'k', 500)], false, None, &[]),
        // MOV *abs16(#62EEh), T0 ; MOV T0, *abs16(#62EFh) ; MOV T0, *abs16(#62F0h); the first layout's d2m head unread
        e(MOV_M_D, &[(b'D', 4), (b'M', 0x11)], false, Some(0x62EE), &[]),
        e(MOV_S_M, &[(b'S', 4), (b'M', 0x11)], false, Some(0x62EF), &[]),
        e(MOV_S_M, &[(b'S', 4), (b'M', 0x11)], false, Some(0x62F0), &[]),
        e(MOV_M_D, &[(b'D', 4), (b'M', 0x11)], false, Some(0x61F6), &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    let m = mdi(&reach).unwrap();
    assert_eq!((m.m2d, m.d2m, m.d2m_slots, m.setups.len()), (0x6000, 0x60FA, 500, 2));
    assert_eq!(m.cursor_base(), 0x62EE);
    let reads: Vec<usize> = m.cursors.iter().map(|c| c.0.len()).collect();
    let writes: Vec<usize> = m.cursors.iter().map(|c| c.1.len()).collect();
    assert_eq!((reads, writes), (vec![1, 0, 0, 0], vec![0, 1, 1, 0]));
    // one ring alone is no MDI
    let code = cat(&[
        e(MOV_K_BSA23, &[(b'k', 0x6000)], false, None, &[]),
        e(MOV_K_BK03, &[(b'k', 250)], false, None, &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let img = image(start, &[(start, code)]);
    let reach = descend(&Program::new(Flash::of(&img).unwrap(), &[]), &[start], &Options::LEAD3);
    assert!(mdi(&reach).is_none());
}

#[test]
fn a_chain_of_calls_leads_from_a_root_to_a_site() {
    // v2 at A calls B; B writes a port. The chain from v2 names both; a root that does not call B has none.
    let a = PROG + 0x7400;
    let b = PROG + 0x7500;
    let other = PROG + 0x7600;
    let call = e(CALL_L16, &[(b'L', b - (a + 3))], false, None, &[]);
    let code_a = cat(&[call, e(RET, &[], false, None, &[])]);
    let code_b = cat(&[
        e(MOV_M_D, &[(b'D', 4), (b'M', 0x51)], false, Some(0x8020), &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let code_o = e(RET, &[], false, None, &[]);
    let img = image(a, &[(a, code_a), (b, code_b), (other, code_o)]);
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    let vector = |index: u8, target: u32, class: VectorClass| Vector {
        index,
        at: 0x0100_0106 + 8 * u32::from(index),
        first: 0x6A,
        target,
        class,
    };
    let vectors = [vector(2, a, VectorClass::Live), vector(3, other, VectorClass::Live)];
    let g = CallGraph::build(&program, &vectors, None, None);
    let from = g.reached_from(b);
    assert_eq!(from.len(), 1);
    assert_eq!(from[0].0, Root::Vector(2));
    let chain: Vec<(u32, Option<u32>)> = from[0].1.iter().map(|l| (l.function, l.call)).collect();
    assert_eq!(chain, vec![(a, Some(a)), (b, None)]);
    assert_eq!(g.holders(b), vec![b]);
}

/// The data word of the flash data view that holds program byte `p` (the flash window, `L3-MEM-VIEWS`).
fn word_of(p: u32) -> u32 {
    0x0040_0000 + (p - PROG) / 2
}

/// Big-endian 32-bit entries, each a program address.
fn dwords(entries: &[u32]) -> Vec<u8> {
    entries.iter().flat_map(|e| e.to_be_bytes()).collect()
}

const MOV_K16_HI: &str = "01111010 KKKKKKKK KKKKKKKK xxdd101x";
const OR_K16: &str = "01111110 kkkkkkkk kkkkkkkk DDDDSSSS";
const CMP_TC: &str = "0001001E SSSSRR00 DDDDxuxq";
const MOV_DBL_AC: &str = "11101111 MMMMMMMM xxxx11cc";
const B_AC: &str = "10010001 xxxxxxss";
const CALL_AC: &str = "10010010 xxxxxxss";

#[test]
fn a_bounded_switch_table_is_resolved_and_its_cases_reached() {
    // MOV #2, AR2; CMPU AR2 >= AR1, TC1 (three cases); the table's address (K16 << 16 | k16) into AC0; the entry
    // loaded; B AC0. The table, three entries in the flash data view, names three RETs; a fourth word after it names
    // a fourth RET the bound leaves out.
    let start = PROG + 0x5000;
    let cases = [PROG + 0x5100, PROG + 0x5110, PROG + 0x5120];
    let beyond = PROG + 0x5130;
    let table = PROG + 0x6000;
    let w = word_of(table);
    let code = cat(&[
        e(MOV_K4, &[(b'k', 2), (b'D', 10)], false, None, &[]),
        e(CMP_TC, &[(b'S', 10), (b'R', 2), (b'D', 9), (b'u', 1)], false, None, &[]),
        e(MOV_K16_HI, &[(b'K', w >> 16), (b'd', 0)], false, None, &[]),
        e(OR_K16, &[(b'k', w & 0xFFFF), (b'D', 0), (b'S', 0)], false, None, &[]),
        e(MOV_DBL_AC, &[(b'M', 0x61), (b'c', 0)], false, None, &[]),
        e(B_AC, &[(b's', 0)], false, None, &[]),
    ]);
    let ret = e(RET, &[], false, None, &[]);
    let mut parts = vec![(start, code), (table, dwords(&[cases[0], cases[1], cases[2], beyond]))];
    parts.extend(cases.iter().chain([&beyond]).map(|&c| (c, ret.clone())));
    let img = image(start, &parts);
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    // the descent alone stops at the B AC0; through the table it reaches the three cases and not the fourth word
    let plain = descend(&program, &[start], &Options::LEAD3);
    assert!(cases.iter().all(|c| !plain.sites.contains_key(c)));
    let (reach, ind) = descend_with_tables(&program, &[start], &Options::LEAD3, None);
    assert_eq!(ind.tables.len(), 1, "{ind:?}");
    let t = &ind.tables[0];
    assert_eq!((t.kind, t.base, t.bounded), (TableKind::Switch, w, true));
    assert_eq!(t.entries, cases);
    assert!(ind.open.is_empty());
    assert!(cases.iter().all(|c| reach.sites.contains_key(c)));
    assert!(
        !reach.sites.contains_key(&beyond),
        "the bound leaves the fourth word out"
    );
    // without the bound the table is read until the next word that is no program address
    let unbounded = cat(&[
        e(MOV_K16_HI, &[(b'K', w >> 16), (b'd', 0)], false, None, &[]),
        e(OR_K16, &[(b'k', w & 0xFFFF), (b'D', 0), (b'S', 0)], false, None, &[]),
        e(B_AC, &[(b's', 0)], false, None, &[]),
    ]);
    parts[0] = (start, unbounded);
    let img = image(start, &parts);
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    let (_, ind) = descend_with_tables(&program, &[start], &Options::LEAD3, None);
    assert_eq!(ind.tables.len(), 1);
    assert!(!ind.tables[0].bounded);
    assert_eq!(ind.tables[0].entries, [cases[0], cases[1], cases[2], beyond]);
}

#[test]
fn a_function_table_is_filled_from_its_initialisation_record() {
    // MOV #1234h, T0; MOV dbl(*AR3(T0)), AC0; CALL AC0: a table of two functions at data word 1234h, which an
    // initialisation record fills from the flash data view
    let start = PROG + 0x5400;
    let fns = [PROG + 0x5500, PROG + 0x5510];
    let init = PROG + 0x6200;
    let code = cat(&[
        e(MOV_K16_D, &[(b'K', 0x1234), (b'D', 4)], false, None, &[]),
        e(MOV_DBL_AC, &[(b'M', 0x6B), (b'c', 0)], false, None, &[]),
        e(CALL_AC, &[(b's', 0)], false, None, &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let ret = e(RET, &[], false, None, &[]);
    let img = image(
        start,
        &[
            (start, code),
            (init, dwords(&fns)),
            (fns[0], ret.clone()),
            (fns[1], ret),
        ],
    );
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    let record = |dst: u32| Cinit {
        table: 0,
        records: vec![CinitRecord {
            src: word_of(init),
            dst,
            words: 4,
            io: false,
        }],
    };
    let (reach, ind) = descend_with_tables(&program, &[start], &Options::LEAD3, Some(&record(0x1234)));
    assert_eq!(ind.tables.len(), 1, "{ind:?}");
    assert_eq!((ind.tables[0].kind, ind.tables[0].base), (TableKind::Functions, 0x1234));
    assert_eq!(ind.tables[0].entries, fns);
    assert!(fns.iter().all(|f| reach.sites.contains_key(f)));
    // no record for the constant: the call stays open, and so it does without the records at all
    for cinit in [Some(record(0x2000)), None] {
        let (reach, ind) = descend_with_tables(&program, &[start], &Options::LEAD3, cinit.as_ref());
        assert!(ind.tables.is_empty());
        assert_eq!(
            ind.open,
            vec![Open {
                site: start + 4 + 3,
                call: true
            }]
        );
        assert!(!reach.sites.contains_key(&fns[0]));
    }
}

#[test]
fn a_function_table_s_empty_slots_are_skipped() {
    // MOV #92C4h, T0 (a base past 7FFFh, printed signed); MOV dbl(*AR3(T0)), AC0; CALL AC0: a table of two functions
    // and two empty slots, the zeros a C table of function pointers leaves for slots nothing fills (the 3100's builds'
    // tables at 92C4h and 92CAh end in two)
    let start = PROG + 0x5600;
    let fns = [PROG + 0x5700, PROG + 0x5710];
    let init = PROG + 0x6400;
    let code = cat(&[
        e(MOV_K16_D, &[(b'K', 0x92C4), (b'D', 4)], false, None, &[]),
        e(MOV_DBL_AC, &[(b'M', 0x6B), (b'c', 0)], false, None, &[]),
        e(CALL_AC, &[(b's', 0)], false, None, &[]),
        e(RET, &[], false, None, &[]),
    ]);
    let ret = e(RET, &[], false, None, &[]);
    let img = image(
        start,
        &[
            (start, code),
            (init, dwords(&[fns[0], fns[1], 0, 0])),
            (fns[0], ret.clone()),
            (fns[1], ret),
        ],
    );
    let program = Program::new(Flash::of(&img).unwrap(), &[]);
    let cinit = Cinit {
        table: 0,
        records: vec![CinitRecord {
            src: word_of(init),
            dst: 0x92C4,
            words: 8,
            io: false,
        }],
    };
    let (reach, ind) = descend_with_tables(&program, &[start], &Options::LEAD3, Some(&cinit));
    assert_eq!(ind.tables.len(), 1, "{ind:?}");
    assert_eq!((ind.tables[0].kind, ind.tables[0].base), (TableKind::Functions, 0x92C4));
    assert_eq!(ind.tables[0].entries, fns, "the zeros are no entries");
    assert!(ind.open.is_empty());
    assert!(fns.iter().all(|f| reach.sites.contains_key(f)));
}
