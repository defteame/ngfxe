// SPDX-License-Identifier: MPL-2.0

//! The mode matrices for the D unit: the arithmetic classes across the mode bits that apply to them, every combination
//! of a matrix's modes on both machines. A matrix's expectation is a decision table over the modes its page says the
//! row depends on, each arm literal values hand-derived from that page. The table ignores the matrix's other modes, so
//! a dependence the page does not state fails.
//!
//! As with the vectors, a combination the Lead3's layout cannot hold (a mode it has no place for, at 1) runs on the
//! revision-2 machine only ([`super::the_lead3_layout_places_the_d_unit_modes`] lists the modes).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{BASE, MACHINES, asm, machine, poke, set};
use crate::status::Mode as M;
use crate::{Config, Step};

/// One combination: the value of each mode of the matrix.
#[derive(Clone, Copy, Debug)]
struct Combo {
    m40: bool,
    sxmd: bool,
    satd: bool,
    sata: bool,
    c54cm: bool,
    c16: bool,
    frct: bool,
    rdm: bool,
    smul: bool,
}

impl Combo {
    fn get(&self, m: M) -> bool {
        match m {
            M::M40 => self.m40,
            M::Sxmd => self.sxmd,
            M::Satd => self.satd,
            M::Sata => self.sata,
            M::C54cm => self.c54cm,
            M::C16 => self.c16,
            M::Frct => self.frct,
            M::Rdm => self.rdm,
            M::Smul => self.smul,
            _ => false,
        }
    }

    fn with(mut self, m: M, v: bool) -> Combo {
        match m {
            M::M40 => self.m40 = v,
            M::Sxmd => self.sxmd = v,
            M::Satd => self.satd = v,
            M::Sata => self.sata = v,
            M::C54cm => self.c54cm = v,
            M::C16 => self.c16 = v,
            M::Frct => self.frct = v,
            M::Rdm => self.rdm = v,
            M::Smul => self.smul = v,
            _ => {}
        }
        self
    }
}

/// What a combination must leave: an accumulator's or a T register's value and flags, or a stop.
struct Want {
    ac: Option<(u8, u64)>,
    t: Option<(u8, u16)>,
    flags: Vec<(M, bool)>,
    stops: bool,
}

/// Accumulator `n` at `v`, and `flags`.
fn want(n: u8, v: u64, flags: &[(M, bool)]) -> Want {
    Want {
        ac: Some((n, v)),
        t: None,
        flags: flags.to_vec(),
        stops: false,
    }
}

/// T register `n` at `v`, and `flags`.
fn want_t(n: u8, v: u16, flags: &[(M, bool)]) -> Want {
    Want {
        ac: None,
        t: Some((n, v)),
        flags: flags.to_vec(),
        stops: false,
    }
}

/// A stop with a report.
fn stops() -> Want {
    Want {
        ac: None,
        t: None,
        flags: Vec::new(),
        stops: true,
    }
}

/// A matrix: a row, its fields, the state before, the modes to vary, the expectation per combination.
struct Matrix {
    cite: &'static str,
    row: &'static str,
    f: &'static [(u8, u32)],
    ext: Option<u32>,
    ac: &'static [(u8, u64)],
    t: &'static [(u8, u16)],
    mem: &'static [(u32, u16)],
    flags: &'static [(M, bool)],
    vary: &'static [M],
    expect: fn(Combo) -> Want,
}

/// Runs `mx` over every combination on both machines: the failures, and the (combination, machine) runs made.
fn run(mx: &Matrix) -> (Vec<String>, usize) {
    let mut bad = Vec::new();
    let mut runs = 0;
    let base = Combo {
        m40: false,
        sxmd: true,
        satd: false,
        sata: false,
        c54cm: false,
        c16: false,
        frct: false,
        rdm: false,
        smul: false,
    };
    for bits in 0..(1u32 << mx.vary.len()) {
        let combo = mx
            .vary
            .iter()
            .enumerate()
            .fold(base, |c, (i, &m)| c.with(m, bits >> i & 1 == 1));
        for (name, cfg) in MACHINES {
            let (mut c, mut bus) = machine(cfg(), &asm(mx.row, mx.f, mx.ext));
            let modes = BASE
                .iter()
                .copied()
                .chain(mx.vary.iter().map(|&m| (m, combo.get(m))))
                .chain(mx.flags.iter().copied());
            if !modes.into_iter().all(|(m, v)| set(&mut c, &mut bus, m, v)) {
                if name == "rev2" {
                    bad.push(format!("{}: revision 2 cannot hold {combo:?}", mx.cite));
                }
                continue;
            }
            runs += 1;
            for &(n, v) in mx.ac {
                c.regs_mut().ac[usize::from(n)] = v;
            }
            for &(n, v) in mx.t {
                c.regs_mut().t[usize::from(n)] = v;
            }
            for &(w, v) in mx.mem {
                poke(&mut bus, w, v);
            }
            let w = (mx.expect)(combo);
            let s = c.step(&mut bus);
            if w.stops {
                if s != Step::Stopped {
                    bad.push(format!("{} {combo:?} on {name}: {s:?}, expected a stop", mx.cite));
                }
                continue;
            }
            if s != Step::Ran {
                bad.push(format!("{} {combo:?} on {name}: {:?}", mx.cite, c.stopped()));
                continue;
            }
            if let Some((n, v)) = w.ac {
                let got = c.regs().ac[usize::from(n)];
                if got != v {
                    bad.push(format!(
                        "{} {combo:?} on {name}: AC{n} = {got:010X}h, expected {v:010X}h",
                        mx.cite
                    ));
                }
            }
            if let Some((n, v)) = w.t {
                let got = c.regs().t[usize::from(n)];
                if got != v {
                    bad.push(format!(
                        "{} {combo:?} on {name}: T{n} = {got:04X}h, expected {v:04X}h",
                        mx.cite
                    ));
                }
            }
            for (m, v) in w.flags {
                if c.mode(m) != v {
                    bad.push(format!("{} {combo:?} on {name}: {m:?} = {}, expected {v}", mx.cite, !v));
                }
            }
        }
    }
    (bad, runs)
}

/// `*abs16(#k16)`.
const ABS: u32 = 0x11;

/// The matrices.
const MATRICES: &[Matrix] = &[
    Matrix {
        cite: "ADD AC1, AC0 (p. 5-14): 7FFF FFFFh + 1 by M40 and SATD; SATA, SXMD and C54CM play no part",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ext: None,
        ac: &[(0, 0x00_7FFF_FFFF), (1, 1)],
        t: &[],
        mem: &[],
        flags: &[(M::Acov0, false), (M::Carry, true)],
        vary: &[M::M40, M::Satd, M::Sata, M::Sxmd, M::C54cm],
        expect: |c| match (c.m40, c.satd) {
            (false, false) => want(0, 0x00_8000_0000, &[(M::Acov0, true), (M::Carry, false)]),
            (false, true) => want(0, 0x00_7FFF_FFFF, &[(M::Acov0, true), (M::Carry, false)]),
            (true, _) => want(0, 0x00_8000_0000, &[(M::Acov0, false), (M::Carry, false)]),
        },
    },
    Matrix {
        cite: "ADD T0, AC0 (p. 5-14): the T source by SXMD; M40, SATD, C54CM play no part",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 0)],
        ext: None,
        ac: &[(0, 0)],
        t: &[(0, 0x8000)],
        mem: &[],
        flags: &[(M::Acov0, false), (M::Carry, true)],
        vary: &[M::Sxmd, M::M40, M::Satd, M::C54cm],
        expect: |c| {
            let v = if c.sxmd { 0xFF_FFFF_8000 } else { 0x00_0000_8000 };
            want(0, v, &[(M::Acov0, false), (M::Carry, false)])
        },
    },
    Matrix {
        cite: "SUB AC1, AC0 (p. 5-459): FF 8000 0000h - 1 by M40 and SATD",
        row: "0010011E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ext: None,
        ac: &[(0, 0xFF_8000_0000), (1, 1)],
        t: &[],
        mem: &[],
        flags: &[(M::Acov0, false), (M::Carry, false)],
        vary: &[M::M40, M::Satd, M::Sxmd, M::C54cm],
        expect: |c| match (c.m40, c.satd) {
            (false, false) => want(0, 0xFF_7FFF_FFFF, &[(M::Acov0, true), (M::Carry, true)]),
            (false, true) => want(0, 0xFF_8000_0000, &[(M::Acov0, true), (M::Carry, true)]),
            (true, _) => want(0, 0xFF_7FFF_FFFF, &[(M::Acov0, false), (M::Carry, true)]),
        },
    },
    Matrix {
        cite: "SFTS AC0, #1, AC1 (p. 5-428): 00 C000 0000h by M40, SXMD, SATD, C54CM",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        ext: None,
        ac: &[(0, 0x00_C000_0000)],
        t: &[],
        mem: &[],
        flags: &[(M::Acov1, false)],
        vary: &[M::M40, M::Sxmd, M::Satd, M::C54cm],
        expect: |c| match (c.m40 || c.c54cm, c.sxmd, c.satd) {
            // M40 = 0: the guard bits by SXMD; SXMD = 1 makes -2^30, doubled to -2^31, in range
            (false, true, _) => want(1, 0xFF_8000_0000, &[(M::Acov1, false)]),
            // SXMD = 0: +C000 0000h doubled overflows bit 31
            (false, false, false) => want(1, 0x01_8000_0000, &[(M::Acov1, true)]),
            (false, false, true) => want(1, 0x00_7FFF_FFFF, &[(M::Acov1, true)]),
            // M40 = 1 (or C54CM = 1, as if M40 = 1, nothing detected): 40-bit, in range
            (true, _, _) => want(1, 0x01_8000_0000, &[(M::Acov1, false)]),
        },
    },
    Matrix {
        cite: "SFTS AC0, #-4, AC1 (p. 5-428): FF 8000 0000h by M40, SXMD, C54CM; SATD plays no part",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3C)],
        ext: None,
        ac: &[(0, 0xFF_8000_0000)],
        t: &[],
        mem: &[],
        flags: &[],
        vary: &[M::M40, M::Sxmd, M::Satd, M::C54cm],
        expect: |c| match (c.m40 || c.c54cm, c.sxmd) {
            (_, true) => want(1, 0xFF_F800_0000, &[]),
            (false, false) => want(1, 0x00_0800_0000, &[]),
            (true, false) => want(1, 0x0F_F800_0000, &[]),
        },
    },
    Matrix {
        cite: "SFTL AC0, #1, AC1 (p. 5-419): 7F 8000 0001h by M40; SXMD, SATD, C54CM play no part",
        row: "0001000E ddss0111 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        ext: None,
        ac: &[(0, 0x7F_8000_0001)],
        t: &[],
        mem: &[],
        flags: &[(M::Carry, false)],
        vary: &[M::M40, M::Sxmd, M::Satd, M::C54cm],
        expect: |c| {
            if c.m40 {
                want(1, 0xFF_0000_0002, &[(M::Carry, false)])
            } else {
                want(1, 0x00_0000_0002, &[(M::Carry, true)])
            }
        },
    },
    Matrix {
        cite: "MAC AC1, T0, AC0 (p. 5-164): 18000h * 18000h + (-1) by FRCT, SMUL, SATD; M40, RDM play no part",
        row: "0101011E ddsstt0r",
        f: &[(b's', 1), (b'd', 0), (b't', 0)],
        ext: None,
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 0xFF_8000_0000)],
        t: &[(0, 0x8000)],
        mem: &[],
        flags: &[(M::Acov0, false)],
        vary: &[M::Frct, M::Smul, M::Satd, M::M40, M::Rdm],
        expect: |c| match (c.frct, c.smul && c.satd) {
            (false, _) => want(0, 0x00_3FFF_FFFF, &[(M::Acov0, false)]),
            (true, false) => want(0, 0x00_7FFF_FFFF, &[(M::Acov0, false)]),
            // the product saturated to 7FFF FFFFh before the accumulation (§1.3.10)
            (true, true) => want(0, 0x00_7FFF_FFFE, &[(M::Acov0, false)]),
        },
    },
    Matrix {
        cite: "MACR AC1, T0, AC0 (p. 5-164, §1.3.7): a product of 8000h by FRCT and RDM; M40, SATD, SMUL play no part",
        row: "0101011E ddsstt0r",
        f: &[(b's', 1), (b'd', 0), (b't', 0), (b'r', 1)],
        ext: None,
        ac: &[(0, 0), (1, 0x00_0002_0000)],
        t: &[(0, 0x4000)],
        mem: &[],
        flags: &[],
        vary: &[M::Frct, M::Rdm, M::M40, M::Satd, M::Smul],
        expect: |c| match (c.frct, c.rdm) {
            // 8000h: to the infinite rounds up, to the nearest ties to the even 0
            (false, false) => want(0, 0x0001_0000, &[]),
            (false, true) => want(0, 0, &[]),
            // 1 0000h: nothing to round
            (true, _) => want(0, 0x0001_0000, &[]),
        },
    },
    Matrix {
        cite: "MPY AC1, AC0 (p. 5-325): 7FFFh * 7FFFh << 1 by FRCT; the accumulator unaffected by M40, SATD, SXMD",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        ext: None,
        ac: &[(0, 0x00_7FFF_0000), (1, 0x00_7FFF_0000)],
        t: &[],
        mem: &[],
        flags: &[(M::Acov0, false)],
        vary: &[M::Frct, M::M40, M::Satd, M::Sxmd],
        expect: |c| {
            let v = if c.frct { 0x00_7FFE_0002 } else { 0x00_3FFF_0001 };
            want(0, v, &[(M::Acov0, false)])
        },
    },
    Matrix {
        cite: "MOV Smem << #16, AC1 (p. 5-243): 8000h by SXMD, M40, SATD; C54CM plays no part",
        row: "101100dd MMMMMMMM",
        f: &[(b'd', 1), (b'M', ABS)],
        ext: Some(0x260),
        ac: &[],
        t: &[],
        mem: &[(0x260, 0x8000)],
        flags: &[(M::Acov1, false)],
        vary: &[M::Sxmd, M::M40, M::Satd, M::C54cm],
        expect: |c| match (c.sxmd, c.m40, c.satd) {
            (true, _, _) => want(1, 0xFF_8000_0000, &[(M::Acov1, false)]),
            (false, true, _) => want(1, 0x00_8000_0000, &[(M::Acov1, false)]),
            (false, false, false) => want(1, 0x00_8000_0000, &[(M::Acov1, true)]),
            (false, false, true) => want(1, 0x00_7FFF_FFFF, &[(M::Acov1, true)]),
        },
    },
    Matrix {
        cite: "ADD dual(Lmem), AC1, AC0 (p. 5-34): 7FFFh + 1 in both parts by SATD and C54CM; M40, SXMD play no part",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x262),
        ac: &[(1, 0x0001_0001)],
        t: &[],
        mem: &[(0x262, 0x7FFF), (0x263, 0x7FFF)],
        flags: &[(M::Acov0, false)],
        vary: &[M::Satd, M::C54cm, M::M40, M::Sxmd],
        expect: |c| {
            if c.satd && !c.c54cm {
                want(0, 0x00_7FFF_7FFF, &[(M::Acov0, true)])
            } else {
                want(0, 0x00_8000_8000, &[(M::Acov0, true)])
            }
        },
    },
    Matrix {
        cite: "ADD dual(Lmem), AC1, AC0 (p. 5-34): a high word 8000h by SXMD and SATD",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x262),
        ac: &[(1, 0)],
        t: &[],
        mem: &[(0x262, 0x8000), (0x263, 0)],
        flags: &[(M::Acov0, false)],
        vary: &[M::Sxmd, M::Satd],
        expect: |c| match (c.sxmd, c.satd) {
            (true, _) => want(0, 0xFF_8000_0000, &[(M::Acov0, false)]),
            (false, false) => want(0, 0x00_8000_0000, &[(M::Acov0, true)]),
            (false, true) => want(0, 0x00_7FFF_0000, &[(M::Acov0, true)]),
        },
    },
    Matrix {
        cite: "CMP AC0 == AC1, TC1 (p. 5-137): 01 0000 0005h against 5 by M40 and C54CM",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'q', 0)],
        ext: None,
        ac: &[(0, 0x01_0000_0005), (1, 5)],
        t: &[],
        mem: &[],
        flags: &[(M::Tc1, false)],
        vary: &[M::M40, M::C54cm, M::Sxmd, M::Satd],
        expect: |c| {
            let eq = !(c.m40 || c.c54cm);
            want(0, 0x01_0000_0005, &[(M::Tc1, eq)])
        },
    },
    Matrix {
        cite: "ROUND AC1, AC0 (p. 5-387): 00 7FFF 8000h by RDM, M40, SATD, C54CM",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        ext: None,
        ac: &[(1, 0x00_7FFF_8000)],
        t: &[],
        mem: &[],
        flags: &[(M::Acov0, false)],
        vary: &[M::Rdm, M::M40, M::Satd, M::C54cm],
        // RDM = 1: bits 15-0 = 8000h with bit 16 set, a tie rounded up to 8000 0000h as RDM = 0 rounds; that overflows
        // bit 31 with M40 = 0, saturates with SATD, and bits 15-0 are then cleared unless C54CM = 1
        expect: |c| match (c.m40, c.satd, c.c54cm) {
            (false, true, false) => want(0, 0x00_7FFF_0000, &[(M::Acov0, true)]),
            (false, true, true) => want(0, 0x00_7FFF_FFFF, &[(M::Acov0, true)]),
            _ => want(0, 0x00_8000_0000, &[(M::Acov0, !c.m40)]),
        },
    },
    Matrix {
        cite: "ADD T1, T0 (p. 5-14): 7FFFh + 1 in the A-unit ALU by SATA; SATD, M40, SXMD, C54CM play no part, CARRY and \
               ACOV0 untouched",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 5), (b'D', 4)],
        ext: None,
        ac: &[],
        t: &[(0, 0x7FFF), (1, 1)],
        mem: &[],
        flags: &[(M::Acov0, false), (M::Carry, true)],
        vary: &[M::Sata, M::Satd, M::M40, M::Sxmd, M::C54cm],
        expect: |c| {
            let v = if c.sata { 0x7FFF } else { 0x8000 };
            want_t(0, v, &[(M::Acov0, false), (M::Carry, true)])
        },
    },
    Matrix {
        cite: "ADD dbl(Lmem), AC1, AC0 (p. 5-30): 7FFF FFFFh + 1 by M40 and SATD; C16 = 1 under C54CM = 1 stops (the \
               dual 16-bit reading of the row is unknown); SXMD plays no part",
        row: "11101101 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x262),
        ac: &[(1, 1)],
        t: &[],
        mem: &[(0x262, 0x7FFF), (0x263, 0xFFFF)],
        flags: &[(M::Acov0, false), (M::Carry, true)],
        vary: &[M::C16, M::C54cm, M::M40, M::Satd, M::Sxmd],
        expect: |c| match (c.c54cm && c.c16, c.m40, c.satd) {
            (true, _, _) => stops(),
            (false, false, false) => want(0, 0x00_8000_0000, &[(M::Acov0, true), (M::Carry, false)]),
            (false, false, true) => want(0, 0x00_7FFF_FFFF, &[(M::Acov0, true), (M::Carry, false)]),
            (false, true, _) => want(0, 0x00_8000_0000, &[(M::Acov0, false), (M::Carry, false)]),
        },
    },
];

#[test]
fn the_mode_matrices_hold_on_both_machines() {
    let mut bad = Vec::new();
    let mut runs = 0;
    for mx in MATRICES {
        let (b, n) = run(mx);
        bad.extend(b);
        runs += n;
    }
    assert!(bad.is_empty(), "{} failing:\n{}", bad.len(), bad.join("\n"));
    // every combination ran on revision 2, and the Lead3 ran the ones its layout holds
    let combos: usize = MATRICES.iter().map(|m| 1usize << m.vary.len()).sum();
    assert!(
        runs > combos,
        "{runs} runs over {combos} combinations: the Lead3 ran none"
    );
}

#[test]
fn a_matrix_depending_on_an_unplaced_mode_runs_on_revision_2_only() {
    // with C54CM = 1 the Lead3's layout cannot run the combination (M40 has ST1_55 bit 2 there, `L3-ST1-LAYOUT`)
    let (mut c, mut bus) = machine(Config::lead3(), &[]);
    assert!(!set(&mut c, &mut bus, M::C54cm, true));
    assert!(set(&mut c, &mut bus, M::M40, true));
    let (mut c, mut bus) = machine(Config::rev2(), &[]);
    assert!(set(&mut c, &mut bus, M::C54cm, true));
}
