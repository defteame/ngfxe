// SPDX-License-Identifier: MPL-2.0

//! The program generators: ports, pages, loops, flags, calls, filters, extended registers, and their random operand bytes.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::soft_dual;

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

/// A main program of filters: a multiplication or two (the dual and the single multiply-accumulates, the squares, FIRS,
/// LMS and the squared distance), alone or with a move beside it or in a soft-dual packet, in single repeats and local
/// block repeats of up to 63 passes, whose counter a condition may load anew, among loads into the accumulators and
/// stores from them, and with `rings` the pointers' own moves (`AADD`, `ASUB`, `AMAR`), beside another instruction or
/// not; then back to its start, so a case goes on for its whole length.
pub(super) fn filter_main(rng: &mut Rng, dec: &Decoder, model: RefModel, rings: bool) -> Vec<u8> {
    let enc = |r: u16, v: &[u32]| ngfxe_c55x_ref::encode::encode(dec, r, v).unwrap();
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let plain = synth::plain_rows(model);
    let of = |f: &dyn Fn(&str) -> bool| -> Vec<u16> {
        plain
            .iter()
            .copied()
            .filter(|&r| {
                let s = syn(r);
                f(s) && !ngfxe_c55x_ref::model::machine::not_repeatable(r)
                    && !ngfxe_c55x_ref::model::machine::uses_stack(r)
                    && !["byte", "port"].iter().any(|w| s.contains(w))
            })
            .collect()
    };
    let macs = of(&|s| {
        (s.contains(" * ") && s.contains("mem")) || ["firs", "lms(", "sqdst", "abdst"].iter().any(|w| s.starts_with(w))
    });
    let loads = of(&|s| (s.starts_with("AC") || s.starts_with("dst =")) && s.contains("mem") && !s.contains(" * "));
    let stores = of(&|s| s.starts_with("Smem =") || s.starts_with("dbl(Lmem) =") || s.starts_with("HI("));
    let moves = of(&|s| s.starts_with("mar(TA") || s == "mar(Smem)");
    let one = |rng: &mut Rng, rows: &[u16]| {
        let r = rng.pick(rows);
        synth::insn_sane(rng, dec, r, 0, indirect_byte)
    };
    // a filter's bundle: a multiplication, sometimes with a store or a load beside it (its enable bit set)
    let pass = |rng: &mut Rng| -> Vec<u8> {
        let mut x = one(rng, &macs);
        if rng.chance(1, 3) {
            let beside = if rng.chance(1, 2) { &stores } else { &loads };
            let r = rng.pick(beside);
            let y = synth::insn_sane(rng, dec, r, 1, indirect_byte);
            if dec.layout(r).has_e() && x.len() + y.len() <= 6 {
                x.extend(y);
            }
        }
        x
    };
    let mut main = Vec::new();
    for _ in 0..4 {
        for _ in 0..rng.below(3) {
            main.extend(one(rng, &loads));
        }
        for _ in 0..if rings { rng.below(3) } else { 0 } {
            let mut x = one(rng, &moves);
            if rng.chance(1, 2) {
                let beside = if rng.chance(1, 2) { &stores } else { &loads };
                let r = rng.pick(beside);
                let y = synth::insn_sane(rng, dec, r, 1, indirect_byte);
                if dec.layout(r).has_e() && x.len() + y.len() <= 6 {
                    x.extend(y);
                }
            }
            main.extend(x);
        }
        if rng.chance(1, 2) {
            // a single repeat of one bundle: repeat(#k), or repeat(CSR) by a word of the memory's low five bits
            // (MOV *ARn+, T2; AND #1Fh, T2; MOV T2, CSR; RPT CSR), a count no translation knows; or the count before
            // it with the next one loaded beside the repeat (MOV T2, *ARm; MOV *ARm, CSR || RPT CSR)
            if rng.chance(1, 2) {
                main.extend(enc(98, &[0, rng.below(64) as u32]));
            } else {
                let word = (rng.below(8) as u8) << 5 | 3;
                main.extend([0xA6, word, 0x18, 0x1F, 0x66, 0x52, 0x6C]);
                if rng.chance(1, 2) {
                    main.extend([0x48, 0x00]);
                } else {
                    let there = (rng.below(8) as u8) << 5 | 1;
                    main.extend([0xC6, there, 0xDC, there, 0x03, 0x49, 0x00]);
                }
            }
            main.extend(pass(rng));
        } else {
            // BRC0 = #k, localrepeat { one to four bundles }
            main.extend(enc(48, &[0, rng.below(32) as u32]));
            if rng.chance(1, 3) {
                let k = rng.below(32) as u8;
                main.extend(counted_if(rng, k));
            }
            let mut b = Vec::new();
            for _ in 0..rng.below(4) {
                let x = match rng.below(8) {
                    0 => counted_if(rng, 0),
                    1 => one(rng, &loads),
                    _ => pass(rng),
                };
                b.extend(x);
            }
            main.extend(enc(97, &[0, b.len() as u32]));
            b.extend(pass(rng));
            main.extend(b);
        }
        for _ in 0..1 + rng.below(2) {
            main.extend(one(rng, &stores));
        }
    }
    back_to_the_top(&enc, main)
}

/// Every pointer circular three times in four, in a buffer of any size (no words, a few, many), its index anywhere the
/// size's bits reach; the steps T0 and T1 small, or about a buffer's size, and now and then past it.
pub(super) fn rings(rng: &mut Rng, model: RefModel, st: &mut ngfxe_c55x_ref::shared::MachineState) {
    for bk in &mut st.bk {
        *bk = match rng.below(8) {
            0 => 0,
            1 => 1 + rng.below(3) as u16,
            2 => 0x0FFF,
            _ => 4 + rng.below(28) as u16,
        };
    }
    for p in st.ar.iter_mut().chain(core::iter::once(&mut st.cdp)) {
        *p = *p & !0x3F | rng.bits(6) as u16;
    }
    let sizes = st.bk;
    for t in &mut st.t[0..2] {
        let size = rng.pick(&sizes[..2]);
        let step = match rng.below(6) {
            0..=2 => *t,
            3 => size,
            4 => size.wrapping_add(rng.below(4) as u16),
            _ => rng.below(u64::from(size) + 3) as u16,
        };
        *t = if rng.chance(1, 2) { step } else { step.wrapping_neg() };
    }
    for n in 0..8 {
        ngfxe_c55x_ref::model::status::set_flag(model, st, Flag::Arlc(n), rng.chance(3, 4));
    }
    ngfxe_c55x_ref::model::status::set_flag(model, st, Flag::Cdplc, rng.chance(3, 4));
}

/// `MOV #k, BRC0 || XCC cond`: the loop's counter loaded where a register's comparison with 0 holds.
fn counted_if(rng: &mut Rng, k: u8) -> Vec<u8> {
    let cond = (rng.below(6) as u8) << 4 | rng.below(16) as u8;
    vec![0x16, k >> 4, k << 4 | 9, 0x9E, cond]
}

/// One bundle of [`pair_main`]'s: its bytes, and where its second is a branch the bundle it goes to.
struct Step {
    bytes: Vec<u8>,
    to: Option<usize>,
}

/// The parts [`pair_main`] draws from: the first of a pair, a bundle alone, and a condition.
struct PairParts<'a> {
    dec: &'a Decoder,
    rows: Vec<u16>,
}

impl PairParts<'_> {
    fn enc(&self, r: u16, v: &[u32]) -> Vec<u8> {
        ngfxe_c55x_ref::encode::encode(self.dec, r, v).unwrap()
    }

    /// A row's bytes, at most `most` of them.
    fn one(&self, rng: &mut Rng, most: usize) -> Vec<u8> {
        loop {
            let r = rng.pick(&self.rows);
            let x = synth::insn_sane(rng, self.dec, r, 0, indirect_byte);
            if x.len() <= most {
                return x;
            }
        }
    }

    /// A pair's first of at most `most` bytes: any row, a small register counted down, or a stack pointer read
    /// (`MOV XSP, XARn`, `MOV XSSP, XARn`).
    fn first(&self, rng: &mut Rng, most: usize) -> Vec<u8> {
        match rng.below(8) {
            0 | 1 => vec![0x42, 0x10 | rng.below(8) as u8],
            2 => vec![0x90, (4 + rng.below(2) as u8) << 4 | (8 + rng.below(8) as u8)],
            _ => self.one(rng, most),
        }
    }

    /// A condition's code: a register against 0 (the accumulators and the temporaries mostly), TC1, TC2 or CARRY.
    fn cond(rng: &mut Rng) -> u8 {
        if rng.chance(1, 4) {
            rng.pick(&[0x64, 0x65, 0x66, 0x74, 0x75, 0x76])
        } else {
            let of = if rng.chance(3, 4) { 8 } else { 16 };
            (rng.below(6) as u8) << 4 | rng.below(of) as u8
        }
    }

    /// `n` bundles, `inside` a block repeat: pairs whose second is a branch to one of them or past them (in a `local`
    /// loop forward and inside, nearly always), an `XCC` for the bundle after, or a push or a pop of both stacks, among
    /// instructions alone. The bytes, and the last bundle's offset.
    fn bundles(&self, rng: &mut Rng, n: usize, inside: bool, local: bool) -> (Vec<u8>, usize) {
        let mut steps: Vec<Step> = Vec::new();
        for i in 0..n {
            let mut to = None;
            let bytes = match rng.below(8) {
                0 | 1 if i + 1 < n || !local => {
                    let ahead = i + 1 + rng.below((n - i) as u64) as usize;
                    let there = if local {
                        ahead.min(n - 1)
                    } else if inside && rng.chance(1, 6) {
                        rng.below(n as u64) as usize
                    } else {
                        ahead
                    };
                    to = Some(if local && rng.chance(1, 16) { n } else { there });
                    let mut x = self.first(rng, 3);
                    if rng.chance(1, 6) && !local {
                        x.extend([0x07, 0, 0]);
                    } else {
                        x.extend([0x05, Self::cond(rng), 0]);
                    }
                    x
                }
                2 | 3 if i + 1 < n || !inside => {
                    let mut x = self.first(rng, 4);
                    x.extend([0x9F, (rng.bits(1) as u8) << 7 | Self::cond(rng)]);
                    x
                }
                4 => {
                    let mut x = self.first(rng, 4);
                    let reg = if rng.chance(1, 2) {
                        rng.below(4)
                    } else {
                        8 + rng.below(8)
                    } as u8;
                    x.extend([0x51, reg << 4 | if rng.chance(1, 2) { 5 } else { 4 }]);
                    x
                }
                5 => self.first(rng, 6),
                _ => self.one(rng, 6),
            };
            steps.push(Step { bytes, to });
        }
        let mut at = vec![0i32];
        for s in &steps {
            at.push(at[at.len() - 1] + s.bytes.len() as i32);
        }
        for (i, s) in steps.iter_mut().enumerate() {
            let Some(to) = s.to else { continue };
            let by = at[to] - at[i + 1];
            let len = s.bytes.len();
            if s.bytes[len - 3] == 0x07 {
                s.bytes[len - 2] = (by >> 8) as u8;
            }
            s.bytes[len - 1] = by as u8;
        }
        let last = at[n - 1] as usize;
        (steps.into_iter().flat_map(|s| s.bytes).collect(), last)
    }

    /// A block repeat over some of them: `BRC0 = #k`, then `localrepeat` or `blockrepeat`; now and then another inside
    /// it, on BRC1.
    fn repeat(&self, rng: &mut Rng) -> Vec<u8> {
        let local = rng.chance(1, 2);
        let over = |rng: &mut Rng, local: bool| {
            let n = 1 + rng.below(6) as usize;
            let (b, last) = self.bundles(rng, n, true, local);
            let head = if local && last < 0x40 {
                self.enc(97, &[0, last as u32])
            } else {
                self.enc(7, &[0, last as u32])
            };
            [head, b].concat()
        };
        let mut x = self.enc(48, &[0, rng.below(12) as u32]);
        if rng.chance(1, 4) {
            // BRC1 = #k; the outer: a bundle, the inner loop, a bundle
            let k = rng.below(4) as u8;
            x.extend([0x16, k >> 4, k << 4 | 0xA]);
            let (mut b, _) = self.bundles(rng, 1, false, false);
            b.extend(over(rng, local));
            let last = b.len();
            b.extend(self.one(rng, 6));
            x.extend(self.enc(7, &[0, last as u32]));
            x.extend(b);
        } else {
            x.extend(over(rng, local));
        }
        x
    }
}

/// A main program of pairs whose second decides the flow, the bundle after them or both stacks: `BCC L8` and `B L16`,
/// `XCC` and `XCCPART` with head `0x9F`, `PSHBOTH` and `POPBOTH`, beside any row, in local and external block repeats,
/// at their ends and outside; small counts in the registers their conditions ask; then back to its start.
pub(super) fn pair_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> Vec<u8> {
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let rows = synth::plain_rows(model)
        .into_iter()
        .filter(|&r| {
            !ngfxe_c55x_ref::model::machine::uses_stack(r)
                && !["port", "delay", "byte"].iter().any(|w| syn(r).contains(w))
        })
        .collect();
    let parts = PairParts { dec, rows };
    let mut main = Vec::new();
    for _ in 0..4 {
        // MOV #k4, dst: a count for the conditions
        for _ in 0..2 {
            main.extend([0x3C, (rng.bits(4) as u8) << 4 | rng.below(8) as u8]);
        }
        if rng.chance(1, 4) {
            let n = 2 + rng.below(4) as usize;
            main.extend(parts.bundles(rng, n, false, false).0);
        } else {
            main.extend(parts.repeat(rng));
        }
        main.extend(parts.one(rng, 6));
    }
    back_to_the_top(&|r, v| parts.enc(r, v), main)
}

/// `main`, then `goto L16` back to its first byte.
fn back_to_the_top(enc: &dyn Fn(u16, &[u32]) -> Vec<u8>, mut main: Vec<u8>) -> Vec<u8> {
    let at = synth::CODE + main.len() as u32;
    let back = enc(4, &[0, synth::CODE.wrapping_sub(at + 3) & 0xFFFF]);
    assert_eq!(back.len(), 3, "goto L16's length");
    main.extend(back);
    main
}

/// A main program of revision 2's extended registers: a pointer given an address (`XAdst = #k23`, a page the pointers
/// mostly keep to now and then another), an operand's address, a pair of words of the memory or another register's, and
/// stored, pushed or popped; the page registers loaded; among memory operands through every pointer, alone and in local
/// block repeats; then back to its start.
pub(super) fn xreg_main(rng: &mut Rng, dec: &Decoder, model: RefModel) -> Vec<u8> {
    let enc = |r: u16, v: &[u32]| ngfxe_c55x_ref::encode::encode(dec, r, v).unwrap();
    let syn = |r: u16| ngfxe_c55x_ref::table::row(r).map_or("", |x| x.syn);
    let mem: Vec<u16> = synth::plain_rows(model)
        .into_iter()
        .filter(|&r| {
            syn(r).contains("mem")
                && !ngfxe_c55x_ref::model::machine::uses_stack(r)
                && !["port", "delay"].iter().any(|w| syn(r).contains(w))
        })
        .collect();
    // a pointer's code (XCDP, XAR0-XAR7) mostly, any 23-bit register's now and then, an accumulator's where one may be
    let xreg = |rng: &mut Rng, acc: bool| match rng.below(12) {
        0 => 4 + rng.below(3) as u8,
        1 | 2 if acc => rng.below(4) as u8,
        _ => 7 + rng.below(9) as u8,
    };
    let page = |rng: &mut Rng| match rng.below(8) {
        0 => 1,
        1 => rng.bits(7) as u8,
        _ => 0,
    };
    // an operand that moves no pointer: *ARn, or direct
    let still = |rng: &mut Rng| {
        if rng.chance(2, 3) {
            (rng.below(8) as u8) << 5 | 1
        } else {
            (rng.bits(7) as u8) << 1
        }
    };
    // AMAR Xmem, XAdst || AMAR Ymem, XAdst: two addresses in a soft-dual packet, *ARn or *ARn(T0) (now and then an
    // operand that moves its pointer, which stops)
    let two = |rng: &mut Rng| {
        let one = |rng: &mut Rng| {
            let to = [(b'Y', 7 + rng.below(9) as u32)];
            let amar = encode_bits("11101100 MMMMMMMM YYYY1110", &to, false, None, &[]).unwrap();
            let m = if rng.chance(1, 40) { 1 } else { rng.pick(&[0, 7]) };
            (amar, dual_indirect(rng.below(8) as u32, m) as u8)
        };
        let ((a, x), (b, y)) = (one(rng), one(rng));
        soft_dual::encode_memory(&a, &b, x, y).unwrap().bytes().to_vec()
    };
    let mut main = Vec::new();
    for _ in 0..10 {
        let bytes = match rng.below(13) {
            12 => two(rng),
            // AMOV #k23, XAdst: 11101100 00110001 YYYY1110, then the address
            0 | 1 => {
                let low = rng.u16_edge();
                vec![
                    0xEC,
                    0x31,
                    xreg(rng, false) << 4 | 0xE,
                    page(rng),
                    (low >> 8) as u8,
                    low as u8,
                ]
            }
            // AMAR Smem, XAdst: 11101100 MMMMMMMM YYYY1110
            2 => vec![0xEC, still(rng), xreg(rng, false) << 4 | 0xE],
            // MOV dbl(Lmem), XAdst: 11101101 MMMMMMMM YYYY1111
            3 => vec![0xED, indirect_byte(rng) as u8, xreg(rng, false) << 4 | 0xF],
            // MOV XAsrc, dbl(Lmem): 11101101 or, the tools' form, 11101011 MMMMMMMM XXXX0101
            4 | 5 => {
                let head = if rng.chance(1, 2) { 0xED } else { 0xEB };
                vec![head, indirect_byte(rng) as u8, xreg(rng, false) << 4 | 5]
            }
            // MOV xsrc, xdst: 10010000 XXXXYYYY
            6 => vec![0x90, xreg(rng, true) << 4 | xreg(rng, true)],
            // PSHBOTH xsrc, POPBOTH xdst: 0101000E XXXX0101, YYYY0100
            7 => vec![0x50, xreg(rng, true) << 4 | 5, 0x50, xreg(rng, true) << 4 | 4],
            // MOV #k, *ARn; MOV *ARn, MDP05 or MDP67: the pages of AR0-AR5, or of AR6 and AR7
            8 if rng.chance(1, 2) => {
                let there = (rng.below(8) as u8) << 5 | 1;
                let which = if rng.chance(1, 2) { 0xD2 } else { 0xE2 };
                vec![0xE6, there, page(rng), 0xDC, there, which]
            }
            // MOV k7, DPH: 0001011E xxxxxkkk kkkk0000
            8 => {
                let k = page(rng);
                vec![0x16, k >> 4, (k & 15) << 4]
            }
            // BRC0 = #k, localrepeat { one or two operands }
            9 | 10 => {
                let mut b = Vec::new();
                if rng.chance(1, 2) {
                    let r = rng.pick(&mem);
                    b.extend(synth::insn_sane(rng, dec, r, 0, indirect_byte));
                }
                let head = [enc(48, &[0, rng.below(24) as u32]), enc(97, &[0, b.len() as u32])].concat();
                let r = rng.pick(&mem);
                b.extend(synth::insn_sane(rng, dec, r, 0, indirect_byte));
                [head, b].concat()
            }
            _ => {
                let r = rng.pick(&mem);
                synth::insn_sane(rng, dec, r, 0, indirect_byte)
            }
        };
        main.extend(bytes);
    }
    back_to_the_top(&enc, main)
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
