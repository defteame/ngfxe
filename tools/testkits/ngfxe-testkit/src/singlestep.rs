// SPDX-License-Identifier: MPL-2.0

//! The SingleStepTests/ARM7TDMI dataset (MIT, generated from a GBA emulator; `NGFXE_SINGLESTEP`, never copied into
//! git), read for the trials that run it: the ARM core's (`ngfxe-cpu-arm`'s `tests/singlestep.rs`) and the
//! translator's (`ngfxe-xlat-arm`'s). Its 45 files ([`FILES`], in the reference leg's order), each a v1 `.json.bin`
//! container of vectors ([`parse`], `ss_read_test`'s reading: two states, the bus transactions, the opcode and its
//! address); the state's layout ([`STATE_WORDS`] words: r0–r15, the banked registers, CPSR, the five SPSRs, the
//! pipeline; [`bank_index`], [`spsr_index`]); a vector laid as a big-endian memory image ([`image`]); the cap on the
//! vectors a file gives ([`cap`]) and the dataset's root or its loud skip ([`dataset`]). Each trial loads a state into
//! its own core: no core is linked here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::corpus::{self, Root};
use crate::trial::{require_inputs, say};

/// The 45 files, in the reference leg's order.
pub const FILES: [&str; 45] = [
    "arm_b_bl",
    "arm_bx",
    "arm_cdp",
    "arm_data_proc_immediate",
    "arm_data_proc_immediate_shift",
    "arm_data_proc_register_shift",
    "arm_ldm_stm",
    "arm_ldr_str_immediate_offset",
    "arm_ldr_str_register_offset",
    "arm_ldrh_strh",
    "arm_ldrsb_ldrsh",
    "arm_mcr_mrc",
    "arm_mrs",
    "arm_msr_imm",
    "arm_msr_reg",
    "arm_mul_mla",
    "arm_mull_mlal",
    "arm_stc_ldc",
    "arm_swi",
    "arm_swp",
    "thumb_add_cmp_mov_hi",
    "thumb_add_sp_or_pc",
    "thumb_add_sub",
    "thumb_add_sub_sp",
    "thumb_b",
    "thumb_bcc",
    "thumb_bl_blx_prefix",
    "thumb_bl_suffix",
    "thumb_bx",
    "thumb_data_proc",
    "thumb_ldm_stm",
    "thumb_ldr_pc_rel",
    "thumb_ldr_str_imm_offset",
    "thumb_ldr_str_reg_offset",
    "thumb_ldr_str_sp_rel",
    "thumb_ldrb_strb_imm_offset",
    "thumb_ldrh_strh_imm_offset",
    "thumb_ldrh_strh_reg_offset",
    "thumb_ldrsb_strb_reg_offset",
    "thumb_ldrsh_ldrsb_reg_offset",
    "thumb_lsl_lsr_asr",
    "thumb_mov_cmp_add_sub",
    "thumb_push_pop",
    "thumb_swi",
    "thumb_undefined_bcc",
];

/// A v1 container's first word.
const MAGIC: u32 = 0xD33D_BAE0;
/// The words of a state.
pub const STATE_WORDS: usize = 40;
/// A state block's bytes, its header's first word.
const STATE_BYTES: u32 = 168;
/// The most transactions a vector holds.
const MAX_TXN: usize = 24;
/// The largest record.
const MAX_RECORD: u32 = 1024;

/// A state's index of the FIQ bank's r8 (r8–r14 follow).
pub const V_R_FIQ: usize = 16;
/// A state's index of the SVC bank's r13 (r14 follows).
pub const V_R_SVC: usize = 23;
/// A state's index of the ABT bank's r13 (r14 follows).
pub const V_R_ABT: usize = 25;
/// A state's index of the IRQ bank's r13 (r14 follows).
pub const V_R_IRQ: usize = 27;
/// A state's index of the UND bank's r13 (r14 follows).
pub const V_R_UND: usize = 29;
/// A state's index of CPSR.
pub const V_CPSR: usize = 31;
/// A state's index of the first SPSR (fiq, svc, abt, irq, und follow in that order).
pub const V_SPSR: usize = 32;
/// A state's index of the pipeline's two words.
pub const V_PIPE: usize = 37;

/// A bus transaction of a vector.
#[derive(Copy, Clone, Default, Debug)]
pub struct Txn {
    /// 0 a fetch, 1 a read, 2 a write.
    pub kind: u32,
    /// Its width in bytes.
    pub size: u32,
    /// Its address.
    pub addr: u32,
    /// The value read or written.
    pub data: u32,
}

/// A vector: the state before and after one instruction, its transactions, the opcode and where it sits.
#[derive(Clone, Debug)]
pub struct Test {
    /// The state before.
    pub initial: [u32; STATE_WORDS],
    /// The state after.
    pub fin: [u32; STATE_WORDS],
    /// The bus transactions, in order.
    pub txn: Vec<Txn>,
    /// The instruction.
    pub opcode: u32,
    /// Its address.
    pub base: u32,
}

fn rd32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// `ss_read_test` over a whole file: its vectors (at most `cap`, 0 all), or why the container is malformed.
///
/// # Errors
/// The words of what does not hold: not a v1 container, a record implausible or truncated, a state header, a
/// transaction block, an opcode block, a record of another size.
pub fn parse(bytes: &[u8], cap: usize) -> Result<Vec<Test>, String> {
    if bytes.len() < 8 || rd32(bytes, 0) != MAGIC {
        return Err("not a v1 .json.bin container".to_owned());
    }
    let mut out = Vec::new();
    let mut p = 8;
    while cap == 0 || out.len() < cap {
        if p + 4 > bytes.len() {
            break;
        }
        let full = rd32(bytes, p);
        if !(368..=MAX_RECORD).contains(&full) || p + full as usize > bytes.len() {
            return Err("implausible or truncated record".to_owned());
        }
        let rec = &bytes[p..p + full as usize];
        let mut off = 4;
        let mut st = [[0u32; STATE_WORDS]; 2];
        for (i, s) in st.iter_mut().enumerate() {
            if rd32(rec, off) != STATE_BYTES || rd32(rec, off + 4) != i as u32 + 1 {
                return Err("state header".to_owned());
            }
            for (k, w) in s.iter_mut().enumerate() {
                *w = rd32(rec, off + 8 + 4 * k);
            }
            off += STATE_BYTES as usize;
        }
        if rd32(rec, off + 4) != 3 {
            return Err("transaction tag".to_owned());
        }
        let n = rd32(rec, off + 8) as usize;
        if n > MAX_TXN || rd32(rec, off) as usize != 12 + 24 * n {
            return Err("transaction block".to_owned());
        }
        let txn = (0..n)
            .map(|i| {
                let q = off + 12 + 24 * i;
                Txn {
                    kind: rd32(rec, q),
                    size: rd32(rec, q + 4),
                    addr: rd32(rec, q + 8),
                    data: rd32(rec, q + 12),
                }
            })
            .collect();
        off += 12 + 24 * n;
        if rd32(rec, off) != 16 || rd32(rec, off + 4) != 4 {
            return Err("opcode block".to_owned());
        }
        let opcode = rd32(rec, off + 8);
        let base = rd32(rec, off + 12);
        if off + 16 != full as usize {
            return Err("record size mismatch".to_owned());
        }
        out.push(Test {
            initial: st[0],
            fin: st[1],
            txn,
            opcode,
            base,
        });
        p += full as usize;
    }
    Ok(out)
}

/// The vectors of the dataset's file `name` under `dir` (at most `cap`, 0 all).
///
/// # Panics
/// When the file cannot be read (the dataset must hold all 45) or its container is malformed.
#[must_use]
pub fn file(dir: &Path, name: &str, cap: usize) -> Vec<Test> {
    let path = dir.join(format!("{name}.json.bin"));
    let bytes = crate::files::read(&path)
        .unwrap_or_else(|e| panic!("{}: {e} (the dataset must hold all 45 files)", path.display()));
    parse(&bytes, cap).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Lays the vector into a big-endian memory image (BE-32: the bytes of a word at its address, most significant first),
/// or says why it cannot be expressed: the opcode at its own address (a halfword in Thumb state), and each read's bus
/// value at its lane — a byte at its address, a halfword at its own (`odd-halfword` at an odd one), a word at its
/// aligned address; `collision` when a byte would be laid twice with different values.
///
/// # Errors
/// `odd-halfword` or `collision`.
pub fn image(t: &Test, thumb: bool) -> Result<BTreeMap<u32, u8>, &'static str> {
    let mut m: BTreeMap<u32, u8> = BTreeMap::new();
    let mut put = |a: u32, b: u8| -> Result<(), &'static str> {
        match m.insert(a, b) {
            Some(old) if old != b => Err("collision"),
            _ => Ok(()),
        }
    };
    let op_bytes: &[u8] = if thumb {
        &(t.opcode as u16).to_be_bytes()
    } else {
        &t.opcode.to_be_bytes()
    };
    for (k, b) in op_bytes.iter().enumerate() {
        put(t.base.wrapping_add(k as u32), *b)?;
    }
    for x in t.txn.iter().filter(|x| x.kind == 1) {
        match x.size {
            1 => put(x.addr, x.data as u8)?,
            2 => {
                if x.addr & 1 != 0 {
                    return Err("odd-halfword");
                }
                for (k, b) in (x.data as u16).to_be_bytes().iter().enumerate() {
                    put(x.addr.wrapping_add(k as u32), *b)?;
                }
            }
            _ => {
                let a = x.addr & !3;
                for (k, b) in x.data.to_be_bytes().iter().enumerate() {
                    put(a.wrapping_add(k as u32), *b)?;
                }
            }
        }
    }
    Ok(m)
}

/// A state's index of bank `bank`'s SPSR (the banks by the core's numbering: 1 FIQ, 2 IRQ, 3 SVC, 4 ABT, 5 UND; the
/// dataset orders the SPSRs fiq, svc, abt, irq, und); `None` for the user bank's.
#[must_use]
pub fn spsr_index(bank: usize) -> Option<usize> {
    match bank {
        1 => Some(V_SPSR),
        3 => Some(V_SPSR + 1),
        4 => Some(V_SPSR + 2),
        2 => Some(V_SPSR + 3),
        5 => Some(V_SPSR + 4),
        _ => None,
    }
}

/// A state's index of bank `bank`'s r13 (r14 follows; the banks as [`spsr_index`] numbers them, the user bank's r13
/// the plain one).
#[must_use]
pub fn bank_index(bank: usize) -> usize {
    match bank {
        1 => V_R_FIQ + 5,
        3 => V_R_SVC,
        4 => V_R_ABT,
        2 => V_R_IRQ,
        5 => V_R_UND,
        _ => 13,
    }
}

/// The vectors a trial runs from each file: `NGFXE_SINGLESTEP_MAX` (`0` all 2.25 M, the long tier's), else 2,000 (the
/// 90 k tier).
#[must_use]
pub fn cap() -> usize {
    std::env::var("NGFXE_SINGLESTEP_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000)
}

/// The dataset's folder (`NGFXE_SINGLESTEP`, else `ngfxe-singlestep` beside the repository: [`Root::SingleStep`]), or
/// `None` with the loud skip printed when it is absent.
///
/// # Panics
/// When the root is set but missing, and when it is absent while `NGFXE_REQUIRE_CORPUS` is set.
#[must_use]
pub fn dataset() -> Option<PathBuf> {
    match corpus::resolve(Root::SingleStep) {
        Err(e) => panic!("{e}"),
        Ok(Some((p, _))) => Some(p),
        Ok(None) => {
            let why = "the SingleStepTests dataset is absent (set NGFXE_SINGLESTEP; it is never copied into git)";
            assert!(
                !require_inputs(),
                "NGFXE_REQUIRE_CORPUS is set and this trial cannot run: {why}"
            );
            say(&format!("SKIP: {why}"));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAGIC, STATE_BYTES, STATE_WORDS, Test, Txn, bank_index, image, parse, spsr_index};

    /// One record: two states, the transactions, the opcode block.
    fn record(txn: &[(u32, u32, u32, u32)], opcode: u32, base: u32) -> Vec<u8> {
        let mut r = Vec::new();
        let full = 4 + 2 * STATE_BYTES as usize + 12 + 24 * txn.len() + 16;
        r.extend((full as u32).to_le_bytes());
        for i in 1..=2u32 {
            r.extend(STATE_BYTES.to_le_bytes());
            r.extend(i.to_le_bytes());
            for k in 0..STATE_WORDS as u32 {
                r.extend((i * 1000 + k).to_le_bytes());
            }
        }
        r.extend((12 + 24 * txn.len() as u32).to_le_bytes());
        r.extend(3u32.to_le_bytes());
        r.extend((txn.len() as u32).to_le_bytes());
        for (kind, size, addr, data) in txn {
            for w in [*kind, *size, *addr, *data, 0, 0] {
                r.extend(w.to_le_bytes());
            }
        }
        for w in [16, 4, opcode, base] {
            r.extend(w.to_le_bytes());
        }
        r
    }

    #[test]
    fn a_container_reads_back_and_lays_its_image() {
        let mut file = MAGIC.to_le_bytes().to_vec();
        file.extend(1u32.to_le_bytes());
        file.extend(record(
            &[(0, 4, 0x100, 0), (1, 4, 0x2002, 0x1122_3344)],
            0xE591_0000,
            0x100,
        ));
        file.extend(record(&[(1, 2, 0x31, 0xBEEF)], 0x6808, 0x200));
        let tests = parse(&file, 0).unwrap();
        assert_eq!(tests.len(), 2);
        assert_eq!(parse(&file, 1).unwrap().len(), 1);
        let t: &Test = &tests[0];
        assert_eq!(
            (t.initial[3], t.fin[3], t.opcode, t.base),
            (1003, 2003, 0xE591_0000, 0x100)
        );
        let x: Txn = t.txn[1];
        assert_eq!((x.kind, x.size, x.addr, x.data), (1, 4, 0x2002, 0x1122_3344));
        let m = image(t, false).unwrap();
        assert_eq!(m.get(&0x100), Some(&0xE5));
        assert_eq!(m.get(&0x2000), Some(&0x11));
        assert_eq!(m.get(&0x2003), Some(&0x44));
        assert_eq!(image(&tests[1], true), Err("odd-halfword"));
        assert_eq!(
            parse(&file[..20], 0).map(|v| v.len()),
            Err("implausible or truncated record".to_owned())
        );
        assert!(parse(b"nope", 0).is_err());
    }

    #[test]
    fn the_banks_index_the_state() {
        assert_eq!((bank_index(0), bank_index(1), bank_index(2)), (13, 21, 27));
        assert_eq!(
            (spsr_index(0), spsr_index(1), spsr_index(2), spsr_index(5)),
            (None, Some(32), Some(35), Some(36))
        );
    }
}
