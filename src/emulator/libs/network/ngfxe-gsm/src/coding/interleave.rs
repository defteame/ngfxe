// SPDX-License-Identifier: MPL-2.0

//! Reordering, interleaving and burst mapping for the channels with a 456-bit coded block: block rectangular over 4
//! bursts (SACCH and channels coded like it, §4.1.4), block diagonal over 8 bursts (TCH/FS and channels interleaved
//! like it, §3.1.3), and a normal burst's 116 coded bits e(B,0..115) with the stealing flags hl(B) and hu(B) (§3.1.4,
//! §4.1.5).
//!
//! Both interleavers put coded bit k at [`position`]`(k)` of sub-block B (45.003 Table 1 lists the same map). They
//! differ in B: k mod 4 for rectangular (4 sub-blocks of 114 bits), k mod 8 for diagonal (8 sub-blocks of 57; block
//! n's even positions in bursts 4n..4n+3, its odd ones in 4n+4..4n+7). Burst numbers are relative to the block's first
//! burst; their TDMA frames are 45.002 clause 7's ([`crate::tdma`]).

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Visit, Visitor};

use super::Soft;

/// The coded bits of a block (§2.1).
pub const CODED: usize = 456;
/// The interleaved data bits of a burst, i(B,0..113).
pub const DATA: usize = 114;
/// A normal burst's coded bits, e(B,0..115): the data bits and the two stealing flags.
pub const BURST: usize = 116;

/// The position j of coded bit k in its sub-block: 2((49k) mod 57) + ((k mod 8) div 4) (§3.1.3, §4.1.4).
#[must_use]
pub const fn position(k: usize) -> usize {
    2 * ((49 * k) % 57) + ((k % 8) / 4)
}

/// The block-rectangular interleaving of §4.1.4: i(B,j) = c(k) with B = k mod 4, j = [`position`]`(k)`.
#[must_use]
pub fn rectangular(c: &[u8; CODED]) -> [[u8; DATA]; 4] {
    let mut i = [[0u8; DATA]; 4];
    for (k, &b) in c.iter().enumerate() {
        i[k % 4][position(k)] = b;
    }
    i
}

/// The inverse of [`rectangular`] for received bits.
#[must_use]
pub fn rectangular_rx(i: &[[Soft; DATA]; 4]) -> [Soft; CODED] {
    core::array::from_fn(|k| i[k % 4][position(k)])
}

/// The block-diagonal interleaving of §3.1.3 for one block: c(k) into sub-block B = k mod 8 at j =
/// [`position`]`(k)`. Only the block's own positions are written (the even ones of sub-blocks 0..3, the odd ones of
/// 4..7); the rest belong to the blocks before and after.
pub fn diagonal(c: &[u8; CODED], i: &mut [[u8; DATA]; 8]) {
    for (k, &b) in c.iter().enumerate() {
        i[k % 8][position(k)] = b;
    }
}

/// The inverse of [`diagonal`] for received bits: block n's bits from its eight sub-blocks.
#[must_use]
pub fn diagonal_rx(i: &[[Soft; DATA]; 8]) -> [Soft; CODED] {
    core::array::from_fn(|k| i[k % 8][position(k)])
}

/// A burst's 116 coded bits from its data bits and stealing flags: e(B,j) = i(B,j) and e(B,59+j) = i(B,57+j) for
/// j = 0..56, e(B,57) = hl(B), e(B,58) = hu(B) (§3.1.4, §4.1.5).
#[must_use]
pub fn to_burst(i: &[u8; DATA], hl: u8, hu: u8) -> [u8; BURST] {
    let mut e = [0u8; BURST];
    e[..57].copy_from_slice(&i[..57]);
    e[57] = hl & 1;
    e[58] = hu & 1;
    e[59..].copy_from_slice(&i[57..]);
    e
}

/// The inverse of [`to_burst`] for received bits: the data bits, hl(B) and hu(B).
#[must_use]
pub fn from_burst(e: &[Soft; BURST]) -> ([Soft; DATA], Soft, Soft) {
    let mut i = [Soft::ERASED; DATA];
    i[..57].copy_from_slice(&e[..57]);
    i[57..].copy_from_slice(&e[59..]);
    (i, e[57], e[58])
}

/// A rectangularly interleaved block's four bursts with the flags e(B+m,57) = q(2m), e(B+m,58) = q(2m+1), as
/// §5.1.2.5 writes them (a SACCH's q are all 1, an AMR SID_UPDATE's all 0).
#[must_use]
pub fn rectangular_bursts(c: &[u8; CODED], q: &[u8; 8]) -> [[u8; BURST]; 4] {
    let i = rectangular(c);
    core::array::from_fn(|m| to_burst(&i[m], q[2 * m], q[2 * m + 1]))
}

/// The inverse of [`rectangular_bursts`]: the block's coded bits and its eight flags q(0..7).
#[must_use]
pub fn rectangular_bursts_rx(e: &[[Soft; BURST]; 4]) -> ([Soft; CODED], [Soft; 8]) {
    let mut i = [[Soft::ERASED; DATA]; 4];
    let mut q = [Soft::ERASED; 8];
    for (m, burst) in e.iter().enumerate() {
        let (d, hl, hu) = from_burst(burst);
        i[m] = d;
        q[2 * m] = hl;
        q[2 * m + 1] = hu;
    }
    (rectangular_rx(&i), q)
}

/// A TCH's block-diagonal interleaver with stealing flags, transmit side (§3.1.3, §3.1.4, §4.2.5): block n fills the
/// even positions of bursts 4n..4n+3; its odd bits wait for block n+1.
///
/// Each burst's hu(B) flags the block of its even bits and hl(B) the block of its odd bits: 1 for a FACCH/F block
/// stolen from the traffic (§4.2.5), 0 for traffic (§3.1.4). Before the first block the waiting odd bits and their
/// flag are 0 **\[S\]** (45.003 does not cover a channel's first bursts).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DiagonalTx {
    /// The odd positions of the next four bursts, from the last block.
    odd: [[u8; DATA]; 4],
    /// Their hl(B): whether the last block was stolen.
    odd_hl: u8,
}

impl Default for DiagonalTx {
    fn default() -> Self {
        DiagonalTx::new()
    }
}

impl DiagonalTx {
    /// An interleaver with nothing waiting.
    #[must_use]
    pub const fn new() -> DiagonalTx {
        DiagonalTx {
            odd: [[0; DATA]; 4],
            odd_hl: 0,
        }
    }

    /// Takes block n's coded bits (`stolen`: a FACCH block stolen from the traffic) and returns the bursts it
    /// completes, 4n..4n+3, as e(B,0..115).
    pub fn push(&mut self, c: &[u8; CODED], stolen: bool) -> [[u8; BURST]; 4] {
        let mut i = [[0u8; DATA]; 8];
        diagonal(c, &mut i);
        let flag = u8::from(stolen);
        let mut out = [[0u8; BURST]; 4];
        for (b, burst) in out.iter_mut().enumerate() {
            let mut data = self.odd[b];
            for j in (0..DATA).step_by(2) {
                data[j] = i[b][j];
            }
            *burst = to_burst(&data, self.odd_hl, flag);
            self.odd[b] = [0; DATA];
            for j in (1..DATA).step_by(2) {
                self.odd[b][j] = i[b + 4][j];
            }
        }
        self.odd_hl = flag;
        out
    }
}

/// The receive side of [`DiagonalTx`]: four bursts in, the block they complete out.
///
/// Bursts 4n+4..4n+7 complete block n. [`DiagonalRx::push`] returns its 456 received bits and eight stealing flags:
/// hu(B) of bursts 4n..4n+3 (flags 0..3, its even bits) and hl(B) of bursts 4n+4..4n+7 (flags 4..7, its odd bits).
/// The first push returns erasures for the half that was never received.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DiagonalRx {
    /// The last four bursts' data bits.
    held: [[Soft; DATA]; 4],
    /// Their hu(B).
    held_hu: [Soft; 4],
}

impl Default for DiagonalRx {
    fn default() -> Self {
        DiagonalRx::new()
    }
}

impl DiagonalRx {
    /// A deinterleaver with nothing received.
    #[must_use]
    pub const fn new() -> DiagonalRx {
        DiagonalRx {
            held: [[Soft::ERASED; DATA]; 4],
            held_hu: [Soft::ERASED; 4],
        }
    }

    /// Takes four more bursts; returns the block they complete and its stealing flags.
    pub fn push(&mut self, e: &[[Soft; BURST]; 4]) -> ([Soft; CODED], [Soft; 8]) {
        let mut sub = [[Soft::ERASED; DATA]; 8];
        let mut flags = [Soft::ERASED; 8];
        sub[..4].copy_from_slice(&self.held);
        flags[..4].copy_from_slice(&self.held_hu);
        for (b, burst) in e.iter().enumerate() {
            let (d, hl, hu) = from_burst(burst);
            sub[b + 4] = d;
            flags[b + 4] = hl;
            self.held[b] = d;
            self.held_hu[b] = hu;
        }
        (diagonal_rx(&sub), flags)
    }
}

/// Visits bits as bytes. On load, a value other than 0 or 1 fails the load, as it would reach the air.
fn visit_bits(v: &mut dyn Visitor, bits: &mut [u8]) {
    v.bytes(bits);
    if v.ok()
        && v.loading()
        && let Some(b) = bits.iter().find(|&&b| b > 1)
    {
        let why = format!("section {}: an interleaved bit reads {b}", v.section());
        v.fail(ResultCode::ErrFormat, why);
    }
}

/// Snapshot layout, in the section of whatever runs the interleaver: the four waiting odd halves, 114 bits each as
/// bytes, then their hl flag.
impl Visit for DiagonalTx {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("tx.odd");
        for b in &mut self.odd {
            visit_bits(v, b);
        }
        let mut hl = [self.odd_hl];
        v.field("tx.odd_hl");
        visit_bits(v, &mut hl);
        self.odd_hl = hl[0];
    }
}

/// Snapshot layout: the last four bursts' data bits as `i8` soft values, then their four hu.
impl Visit for DiagonalRx {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("rx.held");
        for b in &mut self.held {
            for s in b.iter_mut() {
                v.i8(&mut s.0);
            }
        }
        v.field("rx.held_hu");
        for s in &mut self.held_hu {
            v.i8(&mut s.0);
        }
    }
}

/// Whether a TCH block's eight stealing flags mark it stolen (FACCH): more than half of the non-erased flags read 1
/// **\[S\]**. 45.003 sets the flags (§4.2.5) and leaves reading them to the receiver.
#[must_use]
pub fn stolen(flags: &[Soft; 8]) -> bool {
    let ones = flags.iter().filter(|f| f.hard() == Some(1)).count();
    let zeros = flags.iter().filter(|f| f.hard() == Some(0)).count();
    ones > zeros
}
