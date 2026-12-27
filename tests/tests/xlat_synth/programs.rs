// SPDX-License-Identifier: MPL-2.0

//! The program generators: ports, pages, loops, flags, calls, and their random operand bytes.

use super::*;

/// A main program of port accesses among plain instructions: rows with one `Smem` operand (no coefficient, dual,
/// long, byte or stack operand) reaching the I/O space by `*port(#k16)` or under the port qualifier its direction takes
/// (`readport()` after a load, `writeport()` after a store or a read-modify-write), the operand direct (PDP's page)
/// or AR-indirect; dual-operand rows under either qualifier; with `repeats`, port accesses in single repeats; ending in
/// a branch to itself.
pub(super) fn port_main(rng: &mut Rng, dec: &Decoder, model: RefModel, repeats: bool) -> Vec<u8> {
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let plain = synth::plain_rows(model);
    let ports: Vec<u16> = plain
        .iter()
        .copied()
        .filter(|&r| {
            let s = syn(r);
            s.contains("Smem")
                && !["Cmem", "Xmem", "Lmem", "byte", "push", "pop", "delay", "dbl"]
                    .iter()
                    .any(|w| s.contains(w))
        })
        .collect();
    let duals: Vec<u16> = plain.iter().copied().filter(|&r| syn(r).contains("Xmem")).collect();
    let mut main = Vec::new();
    for _ in 0..8 {
        if rng.chance(1, 3) {
            let r = rng.pick(&plain);
            main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
        } else if rng.chance(1, 3) {
            // a dual-operand row: `readport()` moves its read Xmem, `writeport()` its written Ymem
            let r = rng.pick(&duals);
            let s = syn(r);
            let writes_y = s.contains("Ymem =") || s.contains("Ymem) =");
            main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            main.push(if writes_y && rng.chance(1, 2) { 0x9A } else { 0x99 });
        } else {
            if repeats && rng.chance(1, 2) {
                // the port access repeated (I/O in a single repeat): `repeat(#k)`, or `CSR = k` and `repeat(CSR)`, a
                // count the block knows or one it does not
                let k = rng.below(12) as u32;
                if rng.chance(1, 2) {
                    main.extend(ngfxe_c55x_ref::encode::encode(dec, 98, &[0, k]).unwrap());
                } else {
                    main.extend(ngfxe_c55x_ref::encode::encode(dec, 47, &[0, k]).unwrap());
                    main.extend(ngfxe_c55x_ref::encode::encode(dec, 90, &[0]).unwrap());
                }
            } else if rng.chance(1, 4) {
                // a standalone XCC or XCCPART first: the port access under its verdict
                let c = loop {
                    let c = rng.bits(7) as u8;
                    if !matches!(c, 0x67 | 0x6C..=0x6F | 0x77) {
                        break c;
                    }
                };
                main.extend([0x96, (rng.bits(1) as u8) << 7 | c]);
            }
            let r = rng.pick(&ports);
            let s = syn(r);
            let write = s.contains('=') && s.split('=').next().is_some_and(|l| l.contains("Smem"));
            if rng.chance(1, 3) {
                main.extend(synth::insn_with(rng, dec, r, 0, |_| 0x51));
            } else {
                main.extend(synth::insn_with(rng, dec, r, 0, port_byte));
                main.push(if write { 0x9A } else { 0x99 });
            }
        }
    }
    // goto L7 with L = -2: a branch to itself
    main.extend(ngfxe_c55x_ref::encode::encode(dec, 96, &[0, 0x7E]).unwrap());
    main
}

/// A main program of plain instructions among the rows a program draws from no pool: the page registers' loads and
/// stores (the delta register's rows, which the reference decodes as such, so encoded here by their bit patterns) and
/// `MOV TAx, SP`; ending in a branch to itself.
pub(super) fn page_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> Vec<u8> {
    let plain = synth::plain_rows(model);
    let mut main = Vec::new();
    for _ in 0..8 {
        if rng.chance(1, 2) {
            let r = rng.pick(&plain);
            main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            continue;
        }
        // a page 0 now and then, so the fast path stays in reach
        let k = if rng.chance(1, 2) { 0 } else { rng.bits(7) as u8 };
        let m = indirect_byte(rng) as u8;
        main.extend(match rng.below(6) {
            // MOV k7, MDP05 / MDP67: 0001011E xxxxxkkk kkkk0001 / 0010
            0 => vec![0x16, k >> 4, (k & 15) << 4 | 1],
            1 => vec![0x16, k >> 4, (k & 15) << 4 | 2],
            // MOV Smem, MDP05 / MDP67: 11011100 MMMMMMMM 1101xx10 / 1110xx10
            2 => vec![0xDC, m, 0xD2],
            3 => vec![0xDC, m, 0xE2],
            // MOV MDP05 / MDP67, Smem: 11100101 MMMMMMMM 110110xx / 111010xx
            4 => vec![0xE5, m, if rng.chance(1, 2) { 0xD8 } else { 0xE8 }],
            // MOV TAx, SP: 0101001E SSSS1000 (a T or AR register)
            _ => vec![0x52, (4 + rng.below(12) as u8) << 4 | 8],
        });
    }
    main.extend(ngfxe_c55x_ref::encode::encode(dec, 96, &[0, 0x7E]).unwrap());
    main
}

/// A main program of loops (a loop's guards checked once, before it): single repeats of 32 to 95 iterations
/// (`repeat(#k)`, past the unrolling) and block repeats of up to 63 (`BRC0 = #k`, then `localrepeat` or `blockrepeat`)
/// over one to three repeatable instructions with AR-indirect operands, among plain instructions; ending in a branch to
/// itself.
pub(super) fn loop_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> Vec<u8> {
    let enc = |r: u16, v: &[u32]| ngfxe_c55x_ref::encode::encode(dec, r, v).unwrap();
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let plain = synth::plain_rows(model);
    let mem: Vec<u16> = plain
        .iter()
        .copied()
        .filter(|&r| {
            let s = syn(r);
            (s.contains("Smem") || s.contains("Xmem"))
                && !ngfxe_c55x_ref::model::machine::not_repeatable(r)
                && !ngfxe_c55x_ref::model::machine::uses_stack(r)
                && !["byte", "delay", "port"].iter().any(|w| s.contains(w))
        })
        .collect();
    let body = |rng: &mut Rng| -> Vec<u8> {
        let r = rng.pick(&mem);
        synth::insn_with(rng, dec, r, 0, indirect_byte)
    };
    let mut main = Vec::new();
    for _ in 0..4 {
        match rng.below(3) {
            0 => {
                // repeat(#k): 32..=95 iterations' count, a loop the block holds
                let k = 31 + rng.below(64) as u32;
                main.extend(enc(98, &[0, k]));
                main.extend(body(rng));
            }
            1 => {
                // BRC0 = #k, localrepeat { one to three bodies }
                let k = rng.below(64) as u32;
                main.extend(enc(48, &[0, k]));
                let mut b = Vec::new();
                for _ in 0..rng.below(3) {
                    b.extend(body(rng));
                }
                let l = b.len() as u32;
                b.extend(body(rng));
                if l > 0x7F {
                    main.extend(enc(7, &[0, l]));
                } else {
                    main.extend(enc(97, &[0, l]));
                }
                main.extend(b);
            }
            _ => {
                let r = rng.pick(&plain);
                main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            }
        }
    }
    main.extend(enc(96, &[0, 0x7E]));
    main
}

/// A main program of flags written and read in runs (a status bit written again before it is read, an overflow that
/// cannot happen): D-unit arithmetic and comparisons, each writing CARRY, an ACOVx or a TCx, between readers (a
/// conditional execution on a flag, an addition with the carry, `ST0` read whole); ending in a branch to itself.
pub(super) fn flag_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> Vec<u8> {
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let plain = synth::plain_rows(model);
    let writers: Vec<u16> = plain
        .iter()
        .copied()
        .filter(|&r| {
            let s = syn(r);
            s.starts_with("ACx = ")
                || s.starts_with("ACy = ")
                || s.contains("TC1")
                || s.contains("TC2")
                || s.contains("CARRY")
                || s.contains("rnd(")
                || s.contains("<< ")
        })
        .collect();
    let readers: Vec<u16> = plain
        .iter()
        .copied()
        .filter(|&r| {
            let s = syn(r);
            s.contains("CARRY") || s.contains("ST0") || s.contains("BORROW")
        })
        .collect();
    let mut main = Vec::new();
    for _ in 0..12 {
        match rng.below(8) {
            0..=4 => {
                let r = rng.pick(&writers);
                main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            }
            5 if !readers.is_empty() => {
                let r = rng.pick(&readers);
                main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            }
            _ => {
                // a conditional execution on a flag's condition (Table 6-2's codes but the reserved), then a writer
                let c = loop {
                    let c = rng.bits(7) as u8;
                    if !matches!(c, 0x67 | 0x6C..=0x6F | 0x77) {
                        break c;
                    }
                };
                main.extend([0x96, (rng.bits(1) as u8) << 7 | c]);
                let r = rng.pick(&writers);
                main.extend(synth::insn_with(rng, dec, r, 0, indirect_byte));
            }
        }
    }
    main.extend(ngfxe_c55x_ref::encode::encode(dec, 96, &[0, 0x7E]).unwrap());
    main
}

/// A main program of calls: a loop calling the subroutine from three to five sites, so the return leads to more blocks
/// than a chain point holds links (two) and the run loop looks the others up. It starts at a return site, so the first
/// block made (the cache's first variant) is entered by a link or a lookup mid-chain, where a fault would read its
/// reference as "none". Returns main's bytes, its start's offset and the subroutine's bytes.
pub(super) fn call_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> (Vec<u8>, u32, Vec<u8>) {
    let enc = |r: u16, v: &[u32]| ngfxe_c55x_ref::encode::encode(dec, r, v).unwrap();
    // the stack left alone between the calls (their return addresses stay where the returns read them); single
    // operands, drawn to run (no dual-MAC operand the sign mode leaves undefined), so a case loops its whole length
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let quiet: Vec<u16> = synth::plain_rows(model)
        .into_iter()
        .filter(|&r| {
            !ngfxe_c55x_ref::model::machine::uses_stack(r)
                && !["Xmem", "Cmem", "port", "delay", "byte"]
                    .iter()
                    .any(|w| syn(r).contains(w))
        })
        .collect();
    let calls = 3 + rng.below(3) as usize;
    let first = rng.below(calls as u64) as usize;
    let mut main = Vec::new();
    let mut returns = Vec::new();
    for c in 0..=calls {
        if c > 0 {
            returns.push(main.len() as u32);
        }
        for _ in 0..1 + rng.below(2) {
            let r = rng.pick(&quiet);
            main.extend(synth::insn_sane(rng, dec, r, 0, indirect_byte));
        }
        if c < calls {
            // call L16: relative to the next instruction
            let at = synth::CODE + main.len() as u32;
            let call = enc(5, &[0, synth::SUB.wrapping_sub(at + 3) & 0xFFFF]);
            assert_eq!(call.len(), 3, "call L16's length");
            main.extend(call);
        }
    }
    // goto L16 back to the top
    let at = synth::CODE + main.len() as u32;
    let back = enc(4, &[0, synth::CODE.wrapping_sub(at + 3) & 0xFFFF]);
    assert_eq!(back.len(), 3, "goto L16's length");
    main.extend(back);
    let mut sub = Vec::new();
    for _ in 0..1 + rng.below(3) {
        let r = rng.pick(&quiet);
        sub.extend(synth::insn_sane(rng, dec, r, 0, indirect_byte));
    }
    sub.extend(enc(94, &[0]));
    (main, returns[first], sub)
}

/// An AR-indirect addressing byte with no extension.
pub(super) fn indirect_byte(rng: &mut Rng) -> u32 {
    loop {
        let a = (rng.bits(7) as u32) << 1 | 1;
        if a & 0x1E != 0x10 && a & 0x1E != 0x0C && a & 0x1E != 0x0E {
            return a;
        }
    }
}

/// An addressing byte a port qualifier may move to the I/O space: direct, or AR-indirect with no extension.
fn port_byte(rng: &mut Rng) -> u32 {
    if rng.chance(1, 3) {
        (rng.bits(7) as u32) << 1
    } else {
        indirect_byte(rng)
    }
}
