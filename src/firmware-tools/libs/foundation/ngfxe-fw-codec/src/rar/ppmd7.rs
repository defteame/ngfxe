// SPDX-License-Identifier: MPL-2.0

//! PPMd variant H (`Ppmd7`) and RAR's range decoder: the model RAR 2.9's PPMd blocks are coded with
//! ([`super::unpack29`]), decoding only.
//!
//! Ported from the public-domain PPMd var.H code as libarchive carries it (`libarchive/archive_ppmd7.c`,
//! `archive_ppmd7_private.h`, `archive_ppmd_private.h`, libarchive 3.8.9: "Ppmd7.c -- PPMdH codec, 2010-03-12 : Igor
//! Pavlov : Public domain. This code is based on PPMd var.H (2001): Dmitry Shkarin : Public domain"): the model's
//! arena, its allocator (units of twelve bytes, free lists, the glue of free blocks), its contexts and states, the
//! successors' creation, the model's update and rescale, the SEE contexts, the symbol's decode — restated over a byte
//! arena whose places are 32-bit offsets (the code's own non-32-bit form, `PPMD_32BIT` unset), every read and write of
//! it bounded and every unsigned sum the original lets wrap wrapping here too, its loops over a context's states bounded by
//! the 256 a context can hold — and the range decoder's RAR form (`PpmdRAR_RangeDec`: `Range_Decode_RAR`,
//! `Range_DecodeBit_RAR`, the normalisation with its bottom). The encoder is not here.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use super::DecodeError;

/// The highest order RAR asks for (`PPMD7_MAX_ORDER`).
pub(crate) const MAX_ORDER: u32 = 64;

const INT_BITS: u32 = 7;
const PERIOD_BITS: u32 = 7;
const BIN_SCALE: u32 = 1 << (INT_BITS + PERIOD_BITS);
const N1: usize = 4;
const N2: usize = 4;
const N3: usize = 4;
const N4: usize = (128 + 3 - N1 - 2 * N2 - 3 * N3) / 4;
const NUM_INDEXES: usize = N1 + N2 + N3 + N4;
const TOP: u32 = 1 << 24;
const MAX_FREQ: u32 = 124;
const UNIT_SIZE: u32 = 12;
/// A state's bytes: Symbol u8, Freq u8, SuccessorLow u16, SuccessorHigh u16.
const STATE: u32 = 6;
/// The most states a context holds: the bound of every walk over them.
const MAX_STATES: u32 = 256;

const INIT_BIN_ESC: [u16; 8] = [0x3CDD, 0x1F3F, 0x59BF, 0x48F3, 0x64A1, 0x5ABC, 0x6632, 0x6051];
const EXP_ESCAPE: [u8; 16] = [25, 14, 9, 7, 5, 5, 4, 4, 4, 3, 3, 3, 2, 2, 2, 2];

/// A SEE context (`CPpmd_See`).
#[derive(Clone, Copy, Default)]
struct See {
    summ: u16,
    shift: u8,
    count: u8,
}

impl See {
    /// `Ppmd_See_Update`.
    fn update(&mut self) {
        if u32::from(self.shift) < PERIOD_BITS {
            self.count = self.count.wrapping_sub(1);
            if self.count == 0 {
                self.summ = self.summ.wrapping_shl(1);
                self.count = (3u32 << self.shift) as u8;
                self.shift = self.shift.wrapping_add(1);
            }
        }
    }
}

/// Which SEE context a symbol's escape used: the dummy one, or one of the table.
#[derive(Clone, Copy)]
enum SeeAt {
    Dummy,
    At(usize, usize),
}

/// A state's six bytes, by value (`CPpmd_State`).
#[derive(Clone, Copy, Default)]
struct State {
    symbol: u8,
    freq: u8,
    successor: u32,
}

/// The byte source the range decoder reads (RAR's stream, through its bit reader).
pub(crate) trait ByteIn {
    /// The next byte, zero past the end.
    fn byte(&mut self) -> u8;
}

/// RAR's range decoder (`CPpmd7z_RangeDec` with the RAR functions).
pub(crate) struct RangeDec {
    range: u32,
    code: u32,
    low: u32,
    bottom: u32,
}

impl RangeDec {
    /// The decoder started over `src` (`PpmdRAR_RangeDec_Init`).
    ///
    /// # Errors
    /// [`DecodeError`] where the first code is all ones.
    pub(crate) fn new(src: &mut impl ByteIn) -> Result<RangeDec, DecodeError> {
        let mut code = 0u32;
        for _ in 0..4 {
            code = (code << 8) | u32::from(src.byte());
        }
        if code == 0xFFFF_FFFF {
            return Err(DecodeError::Data("a PPMd block's range decoder does not start"));
        }
        Ok(RangeDec {
            range: 0xFFFF_FFFF,
            code,
            low: 0,
            bottom: 0x8000,
        })
    }

    /// `Range_GetThreshold`.
    fn threshold(&mut self, total: u32) -> Result<u32, DecodeError> {
        self.range = self
            .range
            .checked_div(total)
            .ok_or(DecodeError::Data("a PPMd frequency total of zero"))?;
        self.code
            .wrapping_sub(self.low)
            .checked_div(self.range)
            .ok_or(DecodeError::Data("a PPMd range of zero"))
    }

    /// `Range_Normalize`.
    fn normalize(&mut self, src: &mut impl ByteIn) {
        loop {
            if (self.low ^ self.low.wrapping_add(self.range)) >= TOP {
                if self.range >= self.bottom {
                    break;
                }
                self.range = self.low.wrapping_neg() & self.bottom.wrapping_sub(1);
            }
            self.code = (self.code << 8) | u32::from(src.byte());
            self.range <<= 8;
            self.low <<= 8;
        }
    }

    /// `Range_Decode_RAR`.
    fn decode(&mut self, start: u32, size: u32, src: &mut impl ByteIn) {
        self.low = self.low.wrapping_add(start.wrapping_mul(self.range));
        self.range = self.range.wrapping_mul(size);
        self.normalize(src);
    }

    /// `Range_DecodeBit_RAR`.
    fn decode_bit(&mut self, size0: u32, src: &mut impl ByteIn) -> Result<u32, DecodeError> {
        let value = self.threshold(BIN_SCALE)?;
        Ok(if value < size0 {
            self.decode(0, size0, src);
            0
        } else {
            self.decode(size0, BIN_SCALE.wrapping_sub(size0), src);
            1
        })
    }
}

/// The model (`CPpmd7`): its places are offsets into `mem` (module docs).
pub(crate) struct Ppmd7 {
    mem: Vec<u8>,
    size: u32,
    align: u32,
    min_context: u32,
    max_context: u32,
    found_state: u32,
    order_fall: u32,
    init_esc: u32,
    prev_success: u32,
    max_order: u32,
    hi_bits_flag: u32,
    run_length: i32,
    init_rl: i32,
    glue_count: u32,
    lo_unit: u32,
    hi_unit: u32,
    text: u32,
    units_start: u32,
    index2units: [u8; NUM_INDEXES],
    units2index: [u8; 128],
    free_list: [u32; NUM_INDEXES],
    ns2index: [u8; 256],
    ns2bsindex: [u8; 256],
    hb2flag: [u8; 256],
    dummy_see: See,
    see: [[See; 16]; 25],
    bin_summ: Vec<[u16; 64]>,
}

/// A byte of a 256-entry table, by a byte.
fn at256(t: &[u8; 256], i: u8) -> u8 {
    t.get(usize::from(i)).copied().unwrap_or(0)
}

impl Ppmd7 {
    /// A model of `size` bytes (`Ppmd7_Construct`, `Ppmd7_Alloc`), started at `max_order` (`Ppmd7_Init`), its
    /// `InitEsc` carried from the model it replaces (`init_esc`: libarchive's RAR reader keeps the context's field).
    ///
    /// # Errors
    /// [`DecodeError`]: a size below one unit, or memory not had.
    pub(crate) fn new(size: u32, max_order: u32, init_esc: u32) -> Result<Box<Ppmd7>, DecodeError> {
        if size < UNIT_SIZE {
            return Err(DecodeError::Data("a PPMd model smaller than one unit"));
        }
        let align = 4u32.wrapping_sub(size & 3);
        let total = (align as usize)
            .saturating_add(size as usize)
            .saturating_add(UNIT_SIZE as usize);
        let mut mem = Vec::new();
        mem.try_reserve_exact(total)
            .map_err(|_| DecodeError::Limit("memory for a PPMd model"))?;
        mem.resize(total, 0);
        let mut p = Box::new(Ppmd7 {
            mem,
            size,
            align,
            min_context: 0,
            max_context: 0,
            found_state: 0,
            order_fall: 0,
            init_esc,
            prev_success: 0,
            max_order,
            hi_bits_flag: 0,
            run_length: 0,
            init_rl: 0,
            glue_count: 0,
            lo_unit: 0,
            hi_unit: 0,
            text: 0,
            units_start: 0,
            index2units: [0; NUM_INDEXES],
            units2index: [0; 128],
            free_list: [0; NUM_INDEXES],
            ns2index: [0; 256],
            ns2bsindex: [0; 256],
            hb2flag: [0; 256],
            dummy_see: See::default(),
            see: [[See::default(); 16]; 25],
            bin_summ: vec![[0u16; 64]; 128],
        });
        let mut k = 0usize;
        for i in 0..NUM_INDEXES {
            let step = if i >= 12 { 4 } else { (i >> 2).wrapping_add(1) };
            for _ in 0..step {
                if let Some(u) = p.units2index.get_mut(k) {
                    *u = i as u8;
                }
                k = k.wrapping_add(1);
            }
            if let Some(x) = p.index2units.get_mut(i) {
                *x = k as u8;
            }
        }
        for (i, x) in p.ns2bsindex.iter_mut().enumerate() {
            *x = match i {
                0 => 0,
                1 => 2,
                2..=10 => 4,
                _ => 6,
            };
        }
        let (mut m, mut k) = (3u32, 1u32);
        for (i, x) in p.ns2index.iter_mut().enumerate() {
            if i < 3 {
                *x = i as u8;
                continue;
            }
            *x = m as u8;
            k = k.wrapping_sub(1);
            if k == 0 {
                m = m.wrapping_add(1);
                k = m.wrapping_sub(2);
            }
        }
        for (i, x) in p.hb2flag.iter_mut().enumerate() {
            *x = if i < 0x40 { 0 } else { 8 };
        }
        p.restart();
        p.dummy_see = See {
            summ: 0,
            shift: PERIOD_BITS as u8,
            count: 64,
        };
        Ok(p)
    }

    // ---- the arena (module docs): bounded reads and writes at offsets ----------------------------------------

    fn u8_at(&self, at: u32) -> u8 {
        self.mem.get(at as usize).copied().unwrap_or(0)
    }

    fn set_u8(&mut self, at: u32, v: u8) {
        if let Some(x) = self.mem.get_mut(at as usize) {
            *x = v;
        }
    }

    fn u16_at(&self, at: u32) -> u16 {
        u16::from(self.u8_at(at)) | (u16::from(self.u8_at(at.wrapping_add(1))) << 8)
    }

    fn set_u16(&mut self, at: u32, v: u16) {
        self.set_u8(at, v as u8);
        self.set_u8(at.wrapping_add(1), (v >> 8) as u8);
    }

    fn u32_at(&self, at: u32) -> u32 {
        u32::from(self.u16_at(at)) | (u32::from(self.u16_at(at.wrapping_add(2))) << 16)
    }

    fn set_u32(&mut self, at: u32, v: u32) {
        self.set_u16(at, v as u16);
        self.set_u16(at.wrapping_add(2), (v >> 16) as u16);
    }

    // a context: NumStats u16, SummFreq u16, Stats u32, Suffix u32; its one state overlays SummFreq at +2
    fn num_stats(&self, c: u32) -> u32 {
        u32::from(self.u16_at(c))
    }
    fn set_num_stats(&mut self, c: u32, v: u32) {
        self.set_u16(c, v as u16);
    }
    fn summ_freq(&self, c: u32) -> u32 {
        u32::from(self.u16_at(c.wrapping_add(2)))
    }
    fn set_summ_freq(&mut self, c: u32, v: u32) {
        self.set_u16(c.wrapping_add(2), v as u16);
    }
    fn stats(&self, c: u32) -> u32 {
        self.u32_at(c.wrapping_add(4))
    }
    fn set_stats(&mut self, c: u32, v: u32) {
        self.set_u32(c.wrapping_add(4), v);
    }
    fn suffix(&self, c: u32) -> u32 {
        self.u32_at(c.wrapping_add(8))
    }
    fn set_suffix(&mut self, c: u32, v: u32) {
        self.set_u32(c.wrapping_add(8), v);
    }
    fn one_state(c: u32) -> u32 {
        c.wrapping_add(2)
    }

    // a state (`STATE` bytes)
    fn sym(&self, s: u32) -> u8 {
        self.u8_at(s)
    }
    fn freq(&self, s: u32) -> u32 {
        u32::from(self.u8_at(s.wrapping_add(1)))
    }
    fn set_freq(&mut self, s: u32, v: u32) {
        self.set_u8(s.wrapping_add(1), v as u8);
    }
    fn successor(&self, s: u32) -> u32 {
        u32::from(self.u16_at(s.wrapping_add(2))) | (u32::from(self.u16_at(s.wrapping_add(4))) << 16)
    }
    fn set_successor(&mut self, s: u32, v: u32) {
        self.set_u16(s.wrapping_add(2), v as u16);
        self.set_u16(s.wrapping_add(4), (v >> 16) as u16);
    }
    fn state(&self, s: u32) -> State {
        State {
            symbol: self.sym(s),
            freq: self.freq(s) as u8,
            successor: self.successor(s),
        }
    }
    fn set_state(&mut self, s: u32, v: State) {
        self.set_u8(s, v.symbol);
        self.set_u8(s.wrapping_add(1), v.freq);
        self.set_successor(s, v.successor);
    }
    fn swap_states(&mut self, a: u32, b: u32) {
        let (x, y) = (self.state(a), self.state(b));
        self.set_state(a, y);
        self.set_state(b, x);
    }
    /// The state `n` places after `s`.
    fn next(s: u32, n: u32) -> u32 {
        s.wrapping_add(n.wrapping_mul(STATE))
    }
    /// The state before `s`.
    fn prev(s: u32) -> u32 {
        s.wrapping_sub(STATE)
    }

    // a free node: Stamp u16, NU u16, Next u32, Prev u32
    fn i2u(&self, i: usize) -> u32 {
        u32::from(self.index2units.get(i).copied().unwrap_or(0))
    }
    fn u2i(&self, nu: u32) -> usize {
        usize::from(
            self.units2index
                .get((nu as usize).wrapping_sub(1))
                .copied()
                .unwrap_or(0),
        )
    }
    fn free(&self, i: usize) -> u32 {
        self.free_list.get(i).copied().unwrap_or(0)
    }
    fn set_free(&mut self, i: usize, v: u32) {
        if let Some(x) = self.free_list.get_mut(i) {
            *x = v;
        }
    }

    /// `InsertNode`.
    fn insert_node(&mut self, node: u32, index: usize) {
        let head = self.free(index);
        self.set_u32(node, head);
        self.set_free(index, node);
    }

    /// `RemoveNode`.
    fn remove_node(&mut self, index: usize) -> u32 {
        let node = self.free(index);
        let next = self.u32_at(node);
        self.set_free(index, next);
        node
    }

    /// `SplitBlock`.
    fn split_block(&mut self, ptr: u32, old: usize, new: usize) {
        let nu = self.i2u(old).wrapping_sub(self.i2u(new));
        let ptr = ptr.wrapping_add(self.i2u(new).wrapping_mul(UNIT_SIZE));
        let mut i = self.u2i(nu);
        if self.i2u(i) != nu {
            i = i.wrapping_sub(1);
            let k = self.i2u(i);
            self.insert_node(
                ptr.wrapping_add(k.wrapping_mul(UNIT_SIZE)),
                nu.wrapping_sub(k).wrapping_sub(1) as usize,
            );
        }
        self.insert_node(ptr, i);
    }

    /// `GlueFreeBlocks`.
    fn glue_free_blocks(&mut self) {
        let head = self.align.wrapping_add(self.size);
        let mut n = head;
        self.glue_count = 255;
        // a doubly-linked list of the free blocks
        for i in 0..NUM_INDEXES {
            let nu = self.i2u(i) as u16;
            let mut next = self.free(i);
            self.set_free(i, 0);
            while next != 0 {
                let node = next;
                self.set_u32(node.wrapping_add(4), n);
                self.set_u32(n.wrapping_add(8), next);
                n = next;
                next = self.u32_at(node);
                self.set_u16(node, 0);
                self.set_u16(node.wrapping_add(2), nu);
            }
        }
        self.set_u16(head, 1);
        self.set_u32(head.wrapping_add(4), n);
        self.set_u32(n.wrapping_add(8), head);
        if self.lo_unit != self.hi_unit {
            self.set_u16(self.lo_unit, 1);
        }
        // glue the free blocks
        while n != head {
            let node = n;
            let mut nu = u32::from(self.u16_at(node.wrapping_add(2)));
            loop {
                let node2 = node.wrapping_add(nu.wrapping_mul(UNIT_SIZE));
                nu = nu.wrapping_add(u32::from(self.u16_at(node2.wrapping_add(2))));
                if self.u16_at(node2) != 0 || nu >= 0x1_0000 {
                    break;
                }
                let (prev2, next2) = (self.u32_at(node2.wrapping_add(8)), self.u32_at(node2.wrapping_add(4)));
                self.set_u32(prev2.wrapping_add(4), next2);
                self.set_u32(next2.wrapping_add(8), prev2);
                self.set_u16(node.wrapping_add(2), nu as u16);
            }
            n = self.u32_at(node.wrapping_add(4));
        }
        // the lists of free blocks again
        n = self.u32_at(head.wrapping_add(4));
        while n != head {
            let mut node = n;
            let next = self.u32_at(node.wrapping_add(4));
            let mut nu = u32::from(self.u16_at(node.wrapping_add(2)));
            while nu > 128 {
                self.insert_node(node, NUM_INDEXES - 1);
                nu = nu.wrapping_sub(128);
                node = node.wrapping_add(128 * UNIT_SIZE);
            }
            let mut i = self.u2i(nu);
            if self.i2u(i) != nu {
                i = i.wrapping_sub(1);
                let k = self.i2u(i);
                self.insert_node(
                    node.wrapping_add(k.wrapping_mul(UNIT_SIZE)),
                    nu.wrapping_sub(k).wrapping_sub(1) as usize,
                );
            }
            self.insert_node(node, i);
            n = next;
        }
    }

    /// `AllocUnitsRare`.
    fn alloc_units_rare(&mut self, index: usize) -> u32 {
        if self.glue_count == 0 {
            self.glue_free_blocks();
            if self.free(index) != 0 {
                return self.remove_node(index);
            }
        }
        let mut i = index;
        loop {
            i = i.wrapping_add(1);
            if i >= NUM_INDEXES {
                let bytes = self.i2u(index).wrapping_mul(UNIT_SIZE);
                self.glue_count = self.glue_count.wrapping_sub(1);
                return if self.units_start.wrapping_sub(self.text) > bytes {
                    self.units_start = self.units_start.wrapping_sub(bytes);
                    self.units_start
                } else {
                    0
                };
            }
            if self.free(i) != 0 {
                break;
            }
        }
        let r = self.remove_node(i);
        self.split_block(r, i, index);
        r
    }

    /// `AllocUnits`.
    fn alloc_units(&mut self, index: usize) -> u32 {
        if self.free(index) != 0 {
            return self.remove_node(index);
        }
        let bytes = self.i2u(index).wrapping_mul(UNIT_SIZE);
        if bytes <= self.hi_unit.wrapping_sub(self.lo_unit) {
            let r = self.lo_unit;
            self.lo_unit = self.lo_unit.wrapping_add(bytes);
            return r;
        }
        self.alloc_units_rare(index)
    }

    /// PPMd's copy of whole units: `units` units of twelve bytes.
    fn copy_units(&mut self, dst: u32, src: u32, units: u32) {
        for k in 0..units.wrapping_mul(UNIT_SIZE).min(self.size) {
            let b = self.u8_at(src.wrapping_add(k));
            self.set_u8(dst.wrapping_add(k), b);
        }
    }

    /// `ShrinkUnits`.
    fn shrink_units(&mut self, old: u32, old_nu: u32, new_nu: u32) -> u32 {
        let (i0, i1) = (self.u2i(old_nu), self.u2i(new_nu));
        if i0 == i1 {
            return old;
        }
        if self.free(i1) != 0 {
            let ptr = self.remove_node(i1);
            self.copy_units(ptr, old, new_nu);
            self.insert_node(old, i0);
            return ptr;
        }
        self.split_block(old, i0, i1);
        old
    }

    /// `RestartModel`.
    fn restart(&mut self) {
        self.free_list = [0; NUM_INDEXES];
        self.text = self.align;
        self.hi_unit = self.text.wrapping_add(self.size);
        self.lo_unit = self
            .hi_unit
            .wrapping_sub((self.size / 8 / UNIT_SIZE).wrapping_mul(7 * UNIT_SIZE));
        self.units_start = self.lo_unit;
        self.glue_count = 0;
        self.order_fall = self.max_order;
        self.init_rl = (-1i32).wrapping_sub(self.max_order.min(12) as i32);
        self.run_length = self.init_rl;
        self.prev_success = 0;
        self.hi_unit = self.hi_unit.wrapping_sub(UNIT_SIZE);
        self.min_context = self.hi_unit;
        self.max_context = self.hi_unit;
        let c = self.min_context;
        self.set_suffix(c, 0);
        self.set_num_stats(c, 256);
        self.set_summ_freq(c, 257);
        self.found_state = self.lo_unit;
        self.lo_unit = self.lo_unit.wrapping_add((256 / 2) * UNIT_SIZE);
        let fs = self.found_state;
        self.set_stats(c, fs);
        for i in 0..256u32 {
            self.set_state(
                Self::next(fs, i),
                State {
                    symbol: i as u8,
                    freq: 1,
                    successor: 0,
                },
            );
        }
        for (i, row) in self.bin_summ.iter_mut().enumerate() {
            for (k, esc) in INIT_BIN_ESC.iter().enumerate() {
                let val =
                    BIN_SCALE.wrapping_sub(u32::from(*esc).checked_div((i as u32).wrapping_add(2)).unwrap_or(0)) as u16;
                for x in row.iter_mut().skip(k).step_by(8) {
                    *x = val;
                }
            }
        }
        for (i, row) in self.see.iter_mut().enumerate() {
            for s in row.iter_mut() {
                s.shift = (PERIOD_BITS - 4) as u8;
                s.summ = ((i as u32).wrapping_mul(5).wrapping_add(10) << s.shift) as u16;
                s.count = 4;
            }
        }
    }

    /// The state of context `c` whose symbol is `sym` (a walk of at most [`MAX_STATES`]).
    fn find(&self, c: u32, sym: u8) -> u32 {
        let mut s = self.stats(c);
        let mut n = 0;
        while self.sym(s) != sym && n < MAX_STATES {
            s = Self::next(s, 1);
            n = n.wrapping_add(1);
        }
        s
    }

    /// `CreateSuccessors`.
    fn create_successors(&mut self, skip: bool) -> u32 {
        let mut c = self.min_context;
        let up_branch = self.successor(self.found_state);
        let mut ps: Vec<u32> = Vec::new();
        if !skip {
            ps.push(self.found_state);
        }
        let fsym = self.sym(self.found_state);
        while self.suffix(c) != 0 {
            c = self.suffix(c);
            let s = if self.num_stats(c) != 1 {
                self.find(c, fsym)
            } else {
                Self::one_state(c)
            };
            let succ = self.successor(s);
            if succ != up_branch {
                c = succ;
                if ps.is_empty() {
                    return c;
                }
                break;
            }
            ps.push(s);
            if ps.len() > MAX_ORDER as usize {
                return 0;
            }
        }
        let up_symbol = self.u8_at(up_branch);
        let mut up = State {
            symbol: up_symbol,
            freq: 0,
            successor: up_branch.wrapping_add(1),
        };
        if self.num_stats(c) == 1 {
            up.freq = self.freq(Self::one_state(c)) as u8;
        } else {
            let s = self.find(c, up_symbol);
            let cf = self.freq(s).wrapping_sub(1);
            let s0 = self.summ_freq(c).wrapping_sub(self.num_stats(c)).wrapping_sub(cf);
            let add = if cf.wrapping_mul(2) <= s0 {
                u32::from(cf.wrapping_mul(5) > s0)
            } else if s0 == 0 {
                0
            } else {
                cf.wrapping_mul(2)
                    .wrapping_add(s0.wrapping_mul(3))
                    .wrapping_sub(1)
                    .checked_div(s0.wrapping_mul(2).max(1))
                    .unwrap_or(0)
            };
            up.freq = add.wrapping_add(1) as u8;
        }
        while let Some(s) = ps.pop() {
            let c1 = if self.hi_unit != self.lo_unit {
                self.hi_unit = self.hi_unit.wrapping_sub(UNIT_SIZE);
                self.hi_unit
            } else if self.free(0) != 0 {
                self.remove_node(0)
            } else {
                let r = self.alloc_units_rare(0);
                if r == 0 {
                    return 0;
                }
                r
            };
            self.set_num_stats(c1, 1);
            self.set_state(Self::one_state(c1), up);
            self.set_suffix(c1, c);
            self.set_successor(s, c1);
            c = c1;
        }
        c
    }

    /// `UpdateModel`.
    fn update_model(&mut self) {
        let fs = self.found_state;
        let f_sym = self.sym(fs);
        let f_freq = self.freq(fs);
        let mut f_successor = self.successor(fs);
        if f_freq < MAX_FREQ / 4 && self.suffix(self.min_context) != 0 {
            let c = self.suffix(self.min_context);
            if self.num_stats(c) == 1 {
                let s = Self::one_state(c);
                if self.freq(s) < 32 {
                    self.set_freq(s, self.freq(s).wrapping_add(1));
                }
            } else {
                let mut s = self.stats(c);
                if self.sym(s) != f_sym {
                    let mut n = 0u32;
                    loop {
                        s = Self::next(s, 1);
                        n = n.wrapping_add(1);
                        if self.sym(s) == f_sym || n > MAX_STATES {
                            break;
                        }
                    }
                    if self.freq(s) >= self.freq(Self::prev(s)) {
                        self.swap_states(s, Self::prev(s));
                        s = Self::prev(s);
                    }
                }
                if self.freq(s) < MAX_FREQ - 9 {
                    self.set_freq(s, self.freq(s).wrapping_add(2));
                    self.set_summ_freq(c, self.summ_freq(c).wrapping_add(2));
                }
            }
        }
        if self.order_fall == 0 {
            let c = self.create_successors(true);
            self.min_context = c;
            self.max_context = c;
            if c == 0 {
                self.restart();
                return;
            }
            self.set_successor(self.found_state, c);
            return;
        }
        self.set_u8(self.text, f_sym);
        self.text = self.text.wrapping_add(1);
        let mut successor = self.text;
        if self.text >= self.units_start {
            self.restart();
            return;
        }
        if f_successor != 0 {
            if f_successor <= successor {
                let cs = self.create_successors(false);
                if cs == 0 {
                    self.restart();
                    return;
                }
                f_successor = cs;
            }
            self.order_fall = self.order_fall.wrapping_sub(1);
            if self.order_fall == 0 {
                successor = f_successor;
                if self.max_context != self.min_context {
                    self.text = self.text.wrapping_sub(1);
                }
            }
        } else {
            self.set_successor(self.found_state, successor);
            f_successor = self.min_context;
        }
        let ns = self.num_stats(self.min_context);
        let s0 = self
            .summ_freq(self.min_context)
            .wrapping_sub(ns)
            .wrapping_sub(self.freq(self.found_state).wrapping_sub(1));
        let mut c = self.max_context;
        let mut n = 0;
        while c != self.min_context && n <= MAX_ORDER {
            n = n.wrapping_add(1);
            let ns1 = self.num_stats(c);
            if ns1 != 1 {
                if ns1 & 1 == 0 {
                    let old_nu = ns1 >> 1;
                    let i = self.u2i(old_nu);
                    if i != self.u2i(old_nu.wrapping_add(1)) {
                        let ptr = self.alloc_units(i.wrapping_add(1));
                        if ptr == 0 {
                            self.restart();
                            return;
                        }
                        let old = self.stats(c);
                        self.copy_units(ptr, old, old_nu);
                        self.insert_node(old, i);
                        self.set_stats(c, ptr);
                    }
                }
                let sf = self.summ_freq(c);
                let add = u32::from(ns1.wrapping_mul(2) < ns)
                    .wrapping_add(u32::from((ns1.wrapping_mul(4) <= ns) & (sf <= ns1.wrapping_mul(8))).wrapping_mul(2));
                self.set_summ_freq(c, sf.wrapping_add(add));
            } else {
                let s = self.alloc_units(0);
                if s == 0 {
                    self.restart();
                    return;
                }
                let mut one = self.state(Self::one_state(c));
                self.set_stats(c, s);
                if u32::from(one.freq) < MAX_FREQ / 4 - 1 {
                    one.freq <<= 1;
                } else {
                    one.freq = (MAX_FREQ - 4) as u8;
                }
                self.set_state(s, one);
                self.set_summ_freq(
                    c,
                    u32::from(one.freq)
                        .wrapping_add(self.init_esc)
                        .wrapping_add(u32::from(ns > 3)),
                );
            }
            let mut cf = self
                .freq(self.found_state)
                .wrapping_mul(2)
                .wrapping_mul(self.summ_freq(c).wrapping_add(6));
            let sf = s0.wrapping_add(self.summ_freq(c));
            if cf < sf.wrapping_mul(6) {
                cf = 1u32
                    .wrapping_add(u32::from(cf > sf))
                    .wrapping_add(u32::from(cf >= sf.wrapping_mul(4)));
                self.set_summ_freq(c, self.summ_freq(c).wrapping_add(3));
            } else {
                cf = 4u32
                    .wrapping_add(u32::from(cf >= sf.wrapping_mul(9)))
                    .wrapping_add(u32::from(cf >= sf.wrapping_mul(12)))
                    .wrapping_add(u32::from(cf >= sf.wrapping_mul(15)));
                self.set_summ_freq(c, self.summ_freq(c).wrapping_add(cf));
            }
            let s = Self::next(self.stats(c), ns1);
            self.set_successor(s, successor);
            self.set_u8(s, f_sym);
            self.set_freq(s, cf);
            self.set_num_stats(c, ns1.wrapping_add(1));
            c = self.suffix(c);
        }
        self.max_context = f_successor;
        self.min_context = f_successor;
    }

    /// `Rescale`.
    fn rescale(&mut self) {
        let mc = self.min_context;
        let stats = self.stats(mc);
        let mut s = self.found_state;
        {
            let tmp = self.state(s);
            let mut n = 0;
            while s != stats && s > stats && n < MAX_STATES {
                let prev = self.state(Self::prev(s));
                self.set_state(s, prev);
                s = Self::prev(s);
                n = n.wrapping_add(1);
            }
            self.set_state(s, tmp);
        }
        let mut esc_freq = self.summ_freq(mc).wrapping_sub(self.freq(s));
        self.set_freq(s, self.freq(s).wrapping_add(4));
        let adder = u32::from(self.order_fall != 0);
        self.set_freq(s, self.freq(s).wrapping_add(adder) >> 1);
        let mut sum_freq = self.freq(s);
        let mut i = self.num_stats(mc).wrapping_sub(1).min(MAX_STATES);
        while i > 0 {
            s = Self::next(s, 1);
            esc_freq = esc_freq.wrapping_sub(self.freq(s));
            self.set_freq(s, self.freq(s).wrapping_add(adder) >> 1);
            sum_freq = sum_freq.wrapping_add(self.freq(s));
            if self.freq(s) > self.freq(Self::prev(s)) {
                let mut s1 = s;
                let tmp = self.state(s1);
                let mut n = 0u32;
                loop {
                    let prev = self.state(Self::prev(s1));
                    self.set_state(s1, prev);
                    s1 = Self::prev(s1);
                    n = n.wrapping_add(1);
                    if s1 == stats || u32::from(tmp.freq) <= self.freq(Self::prev(s1)) || n >= MAX_STATES {
                        break;
                    }
                }
                self.set_state(s1, tmp);
            }
            i = i.wrapping_sub(1);
        }
        if self.freq(s) == 0 {
            let num_stats = self.num_stats(mc);
            let mut i = 0u32;
            loop {
                i = i.wrapping_add(1);
                s = Self::prev(s);
                if self.freq(s) != 0 || s <= stats || i >= MAX_STATES {
                    break;
                }
            }
            esc_freq = esc_freq.wrapping_add(i);
            self.set_num_stats(mc, num_stats.wrapping_sub(i));
            if self.num_stats(mc) == 1 {
                let mut tmp = self.state(stats);
                loop {
                    tmp.freq = tmp.freq.wrapping_sub(tmp.freq >> 1);
                    esc_freq >>= 1;
                    if esc_freq <= 1 {
                        break;
                    }
                }
                let idx = self.u2i(num_stats.wrapping_add(1) >> 1);
                self.insert_node(stats, idx);
                self.found_state = Self::one_state(mc);
                self.set_state(self.found_state, tmp);
                return;
            }
            let n0 = num_stats.wrapping_add(1) >> 1;
            let n1 = self.num_stats(mc).wrapping_add(1) >> 1;
            if n0 != n1 {
                let shrunk = self.shrink_units(stats, n0, n1);
                self.set_stats(mc, shrunk);
            }
        }
        self.set_summ_freq(mc, sum_freq.wrapping_add(esc_freq).wrapping_sub(esc_freq >> 1));
        self.found_state = self.stats(mc);
    }

    /// `Ppmd7_MakeEscFreq`: the SEE context and the escape's frequency.
    fn make_esc_freq(&mut self, num_masked: u32) -> (SeeAt, u32) {
        let mc = self.min_context;
        let ns = self.num_stats(mc);
        if ns == 256 {
            return (SeeAt::Dummy, 1);
        }
        let non_masked = ns.wrapping_sub(num_masked);
        let row = usize::from(
            self.ns2index
                .get((non_masked as usize).wrapping_sub(1))
                .copied()
                .unwrap_or(0),
        );
        let suffix_ns = self.num_stats(self.suffix(mc));
        let col = u32::from(non_masked < suffix_ns.wrapping_sub(ns))
            .wrapping_add(u32::from(self.summ_freq(mc) < ns.wrapping_mul(11)).wrapping_mul(2))
            .wrapping_add(u32::from(num_masked > non_masked).wrapping_mul(4))
            .wrapping_add(self.hi_bits_flag);
        let see = self.see.get_mut(row).and_then(|r| r.get_mut(col as usize));
        let r = see.map_or(0, |see| {
            let r = u32::from(see.summ) >> see.shift;
            see.summ = see.summ.wrapping_sub(r as u16);
            r
        });
        (SeeAt::At(row, col as usize), r.wrapping_add(u32::from(r == 0)))
    }

    /// The SEE context's update after a symbol (`add` none: `Ppmd_See_Update`) or an escape (`add`: the total).
    fn see_update(&mut self, at: SeeAt, add: Option<u32>) {
        let see = match at {
            SeeAt::Dummy => &mut self.dummy_see,
            SeeAt::At(r, c) => match self.see.get_mut(r).and_then(|x| x.get_mut(c)) {
                Some(s) => s,
                None => return,
            },
        };
        match add {
            None => see.update(),
            Some(f) => see.summ = see.summ.wrapping_add(f as u16),
        }
    }

    /// `NextContext`.
    fn next_context(&mut self) {
        let c = self.successor(self.found_state);
        if self.order_fall == 0 && c > self.text {
            self.min_context = c;
            self.max_context = c;
        } else {
            self.update_model();
        }
    }

    /// `Ppmd7_Update1`.
    fn update1(&mut self) {
        let mut s = self.found_state;
        self.set_freq(s, self.freq(s).wrapping_add(4));
        let mc = self.min_context;
        self.set_summ_freq(mc, self.summ_freq(mc).wrapping_add(4));
        if self.freq(s) > self.freq(Self::prev(s)) {
            self.swap_states(s, Self::prev(s));
            s = Self::prev(s);
            self.found_state = s;
            if self.freq(s) > MAX_FREQ {
                self.rescale();
            }
        }
        self.next_context();
    }

    /// `Ppmd7_Update1_0`.
    fn update1_0(&mut self) {
        let mc = self.min_context;
        self.prev_success = u32::from(self.freq(self.found_state).wrapping_mul(2) > self.summ_freq(mc));
        self.run_length = self.run_length.wrapping_add(self.prev_success as i32);
        self.set_summ_freq(mc, self.summ_freq(mc).wrapping_add(4));
        let fs = self.found_state;
        self.set_freq(fs, self.freq(fs).wrapping_add(4));
        if self.freq(fs) > MAX_FREQ {
            self.rescale();
        }
        self.next_context();
    }

    /// `Ppmd7_UpdateBin`.
    fn update_bin(&mut self) {
        let fs = self.found_state;
        let f = self.freq(fs);
        self.set_freq(fs, f.wrapping_add(u32::from(f < 128)));
        self.prev_success = 1;
        self.run_length = self.run_length.wrapping_add(1);
        self.next_context();
    }

    /// `Ppmd7_Update2`.
    fn update2(&mut self) {
        let mc = self.min_context;
        self.set_summ_freq(mc, self.summ_freq(mc).wrapping_add(4));
        let fs = self.found_state;
        self.set_freq(fs, self.freq(fs).wrapping_add(4));
        if self.freq(fs) > MAX_FREQ {
            self.rescale();
        }
        self.run_length = self.init_rl;
        self.update_model();
    }

    /// The next symbol (`Ppmd7_DecodeSymbol`): a byte, or `None` at the model's end (no suffix left: `Ppmd7_DecodeSymbol`'s `-1`).
    ///
    /// # Errors
    /// [`DecodeError`] where the stream decodes outside the model's frequencies (its `-2`).
    pub(crate) fn decode(&mut self, rc: &mut RangeDec, src: &mut impl ByteIn) -> Result<Option<u8>, DecodeError> {
        let mut mask = [true; 256];
        let unmask = |mask: &mut [bool; 256], sym: u8| {
            if let Some(m) = mask.get_mut(usize::from(sym)) {
                *m = false;
            }
        };
        let mc = self.min_context;
        let ns = self.num_stats(mc);
        if ns == 0 || ns > MAX_STATES {
            return Err(DecodeError::Data("a PPMd context's states"));
        }
        if ns != 1 {
            let mut s = self.stats(mc);
            let count = rc.threshold(self.summ_freq(mc))?;
            let mut hi = self.freq(s);
            if count < hi {
                rc.decode(0, self.freq(s), src);
                self.found_state = s;
                let symbol = self.sym(s);
                self.update1_0();
                return Ok(Some(symbol));
            }
            self.prev_success = 0;
            for _ in 1..ns {
                s = Self::next(s, 1);
                hi = hi.wrapping_add(self.freq(s));
                if hi > count {
                    rc.decode(hi.wrapping_sub(self.freq(s)), self.freq(s), src);
                    self.found_state = s;
                    let symbol = self.sym(s);
                    self.update1();
                    return Ok(Some(symbol));
                }
            }
            if count >= self.summ_freq(mc) {
                return Err(DecodeError::Data("a PPMd symbol outside its context"));
            }
            self.hi_bits_flag = u32::from(at256(&self.hb2flag, self.sym(self.found_state)));
            rc.decode(hi, self.summ_freq(mc).wrapping_sub(hi), src);
            unmask(&mut mask, self.sym(s));
            for _ in 1..ns {
                s = Self::prev(s);
                unmask(&mut mask, self.sym(s));
            }
        } else {
            let one = Self::one_state(mc);
            let suffix_ns = self.num_stats(self.suffix(mc));
            self.hi_bits_flag = u32::from(at256(&self.hb2flag, self.sym(self.found_state)));
            let row = (self.freq(one) as usize).wrapping_sub(1);
            let col = (self.prev_success as usize)
                .wrapping_add(usize::from(
                    self.ns2bsindex
                        .get((suffix_ns as usize).wrapping_sub(1))
                        .copied()
                        .unwrap_or(0),
                ))
                .wrapping_add(self.hi_bits_flag as usize)
                .wrapping_add(usize::from(at256(&self.hb2flag, self.sym(one))).wrapping_mul(2))
                .wrapping_add(((self.run_length >> 26) & 0x20) as usize);
            let prob = self
                .bin_summ
                .get(row)
                .and_then(|r| r.get(col))
                .copied()
                .ok_or(DecodeError::Data("a PPMd binary context"))?;
            let bit = rc.decode_bit(u32::from(prob), src)?;
            let mean = |p: u16| (u32::from(p) + (1 << (PERIOD_BITS - 2))) >> PERIOD_BITS;
            let np = if bit == 0 {
                u32::from(prob).wrapping_add(1 << INT_BITS).wrapping_sub(mean(prob)) as u16
            } else {
                u32::from(prob).wrapping_sub(mean(prob)) as u16
            };
            if let Some(x) = self.bin_summ.get_mut(row).and_then(|r| r.get_mut(col)) {
                *x = np;
            }
            if bit == 0 {
                self.found_state = one;
                let symbol = self.sym(one);
                self.update_bin();
                return Ok(Some(symbol));
            }
            self.init_esc = u32::from(EXP_ESCAPE.get(usize::from(np >> 10)).copied().unwrap_or(2));
            unmask(&mut mask, self.sym(one));
            self.prev_success = 0;
        }
        loop {
            let num_masked = self.num_stats(self.min_context);
            let mut n = 0u32;
            loop {
                self.order_fall = self.order_fall.wrapping_add(1);
                let sfx = self.suffix(self.min_context);
                if sfx == 0 {
                    return Ok(None);
                }
                self.min_context = sfx;
                n = n.wrapping_add(1);
                if self.num_stats(self.min_context) != num_masked {
                    break;
                }
                if n > MAX_ORDER {
                    return Err(DecodeError::Data("a PPMd context's suffixes"));
                }
            }
            let mc = self.min_context;
            let mut hi = 0u32;
            let mut s = self.stats(mc);
            let num = self.num_stats(mc).wrapping_sub(num_masked);
            if num > MAX_STATES {
                return Err(DecodeError::Data("a PPMd context's states"));
            }
            let mut ps: Vec<u32> = Vec::with_capacity(num as usize);
            let mut walked = 0u32;
            while (ps.len() as u32) != num {
                if mask.get(usize::from(self.sym(s))).copied().unwrap_or(false) {
                    hi = hi.wrapping_add(self.freq(s));
                    ps.push(s);
                }
                s = Self::next(s, 1);
                walked = walked.wrapping_add(1);
                if walked > MAX_STATES {
                    return Err(DecodeError::Data("a PPMd context's states"));
                }
            }
            let (see, esc) = self.make_esc_freq(num_masked);
            let freq_sum = esc.wrapping_add(hi);
            let count = rc.threshold(freq_sum)?;
            if count < hi {
                let mut acc = 0u32;
                let mut pick = 0u32;
                for &x in &ps {
                    acc = acc.wrapping_add(self.freq(x));
                    pick = x;
                    if acc > count {
                        break;
                    }
                }
                rc.decode(acc.wrapping_sub(self.freq(pick)), self.freq(pick), src);
                self.see_update(see, None);
                self.found_state = pick;
                let symbol = self.sym(pick);
                self.update2();
                return Ok(Some(symbol));
            }
            if count >= freq_sum {
                return Err(DecodeError::Data("a PPMd symbol outside its context"));
            }
            rc.decode(hi, freq_sum.wrapping_sub(hi), src);
            self.see_update(see, Some(freq_sum));
            for &x in &ps {
                unmask(&mut mask, self.sym(x));
            }
        }
    }

    /// The model's `InitEsc`, which a block's escape byte sets (libarchive's RAR reader writes the context's field).
    pub(crate) fn init_esc(&self) -> u32 {
        self.init_esc
    }

    /// Sets `InitEsc`.
    pub(crate) fn set_init_esc(&mut self, esc: u8) {
        self.init_esc = u32::from(esc);
    }
}
