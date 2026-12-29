// SPDX-License-Identifier: MPL-2.0

//! **What a block's native code and its executor's run agree on** (`ngfxe-xlat-native`, `ngfxe-xlat-wasm`): the context
//! a block's trampolines reach ([`Cb`]), with the helpers' safe bodies as its methods; a read helper's packed answer
//! ([`pack`], [`CODE_BITS`], [`CODE_MASK`]); a fill's end word ([`fill_end`], [`fill_end_of`]); the value a block
//! returns at a chain point ([`chain_exit`]) and how the run reads it back ([`chain_point`]).
//!
//! Each executor keeps its own `extern "C"` shim per helper: the single cast of the context pointer back into the
//! run's [`Cb`] (the `unsafe`, listed in `repo-policy.toml`), then the method here.

use alloc::vec::Vec;

use super::{Access, cross_in};
use crate::frame::Frame;
use crate::guest::Guest;

/// What a block's trampolines reach through the context pointer its code passes them (made by the executor's run
/// for the call): the run's ports ([`Guest::Ports`]) and its write log.
pub struct Cb<'a, 'b, G: Guest> {
    /// The run's ports ([`super::Ctx::ports`]).
    pub ports: &'a mut G::Ports<'b>,
    /// The run's write log ([`super::Ctx::writes`]), when it keeps one.
    pub writes: Option<&'a mut Vec<u32>>,
}

impl<G: Guest> Cb<'_, '_, G> {
    /// `port_read(cb, port, at)` ([`Guest::port_read`]): the value and the access's code, [`pack`]ed.
    #[inline(always)]
    pub fn port_read(&mut self, port: i64, at: i64) -> i64 {
        let (v, a) = G::port_read(self.ports, port, at as u32);
        pack(v, a)
    }

    /// `far_read(cb, word, at)` ([`Guest::far_read`]): a read outside the fast path, as [`Cb::port_read`].
    #[inline(always)]
    pub fn far_read(&mut self, word: i64, at: i64) -> i64 {
        let (v, a) = G::far_read(self.ports, word, at as u32);
        pack(v, a)
    }

    /// `far_read2(cb, word, at)` ([`Guest::far_read2`]): two units read in one access, as [`Cb::port_read`].
    #[inline(always)]
    pub fn far_read2(&mut self, word: i64, at: i64) -> i64 {
        let (v, a) = G::far_read2(self.ports, word, at as u32);
        pack(v, a)
    }

    /// `port_write(cb, port, value, at)` ([`Guest::port_write`]): the access's code.
    #[inline(always)]
    pub fn port_write(&mut self, port: i64, value: i64, at: i64) -> i64 {
        G::port_write(self.ports, port, value, at as u32).code()
    }

    /// `far_write(cb, frame, word, value, at)` ([`Guest::far_write`] over `frame` and the run's ports): the access's
    /// code.
    #[inline(always)]
    pub fn far_write(&mut self, frame: &mut Frame<G::Part>, word: i64, value: i64, at: i64) -> i64 {
        G::far_write(frame, self.ports, word, value, at as u32).code()
    }

    /// `fill(cb, frame, lo, end)` (`Inst::Fill`, [`Guest::fill`]): a fetch's own misses filled over `frame`, the end
    /// and whether the cache is frozen read from `end` ([`fill_end_of`]): the cycles it adds, or -1 refused.
    #[inline(always)]
    pub fn fill(&mut self, frame: &mut Frame<G::Part>, lo: i64, end: i64) -> i64 {
        let (hi, frozen) = fill_end_of(end);
        G::fill(frame, self.ports, lo as u32, hi, frozen)
    }

    /// `ask(cb, frame, a, b, what)` (`Inst::Ask`, [`Guest::ask`] over `frame` and the run's ports): the answer.
    #[inline(always)]
    pub fn ask(&mut self, frame: &mut Frame<G::Part>, a: i64, b: i64, what: i64) -> i64 {
        G::ask(frame, self.ports, a, b, what as u32)
    }

    /// `waits(cb, frame)` (`Inst::Waits`, [`Guest::waits`] over `frame` and the run's ports): the cycles a bundle's
    /// waits add, or −1 with nothing taken.
    #[inline(always)]
    pub fn waits(&mut self, frame: &mut Frame<G::Part>) -> i64 {
        G::waits(frame, self.ports)
    }

    /// `cross(cb, frame, now, cycles)` (`Inst::Cross`, [`cross_in`] over `frame` and the run's ports): 1 when the
    /// instruction after it may start where the run stands, else 0 — called past the frame's edge.
    #[inline(always)]
    pub fn cross(&mut self, frame: &mut Frame<G::Part>, now: i64, cycles: i64) -> i64 {
        cross_in::<G>(frame, self.ports, now as u64, cycles != 0)
    }

    /// `copr(cb, frame, op, a, b, c)` (`Inst::Copr`, [`Guest::copr`]): the coprocessor's first result and what it did,
    /// [`pack`]ed (the guest's results are narrower than 62 bits); the second is left in the frame, where the block's
    /// code reads it ([`Guest::COPR`]).
    #[cfg(feature = "copr")]
    #[inline(always)]
    pub fn copr(&mut self, frame: &mut Frame<G::Part>, op: i64, a: i64, b: i64, c: i64) -> i64 {
        let (x, _, acc) = G::copr(frame, self.ports, op as u32, a, b, c);
        pack(x, acc)
    }

    /// `log_write(cb, word)`: a unit the block wrote (its index or address as the lowering formed it,
    /// [`super::written`]), to the run's write log when it keeps one.
    #[inline(always)]
    pub fn log_write(&mut self, word: u32) {
        if let Some(w) = self.writes.as_deref_mut() {
            w.push(word);
        }
    }
}

/// The bits below a packed answer's value ([`pack`]): the access's code's ([`Access::code`]: 0, 1 or 2).
pub const CODE_BITS: u32 = 2;

/// A packed answer's code: the mask of its [`CODE_BITS`].
pub const CODE_MASK: i64 = (1 << CODE_BITS) - 1;

/// A read helper's answer (`port_read`, `far_read`, `far_read2`): the value shifted left by [`CODE_BITS`], or'ed with
/// the access's code — what a block's code unpacks into the IR's value and `ok` variables.
#[must_use]
#[inline(always)]
pub const fn pack(value: i64, a: Access) -> i64 {
    value << CODE_BITS | a.code()
}

/// A fill's end word (`fill(cb, frame, lo, end)`, `Inst::Fill`): the end in bits 0–30 (a program address: the
/// C55x's are 24 bits), the cache frozen in bit 31 — the constant a block's code passes.
#[must_use]
pub fn fill_end(hi: u32, frozen: bool) -> i64 {
    i64::from(hi | u32::from(frozen) << 31)
}

/// A fill's end word read back ([`fill_end`]'s inverse): the end, and whether the cache is frozen.
#[must_use]
#[inline(always)]
pub const fn fill_end_of(end: i64) -> (u32, bool) {
    (end as u32 & 0x7FFF_FFFF, end >> 31 & 1 != 0)
}

/// A chain point's exit ([`Func::chains`](crate::ir::Func::chains)): the exit site, and the point's index among the
/// block's chain points plus one above the site's 16 bits — what a block's code returns there for its executor's run to
/// follow the point's link.
#[must_use]
pub const fn chain_exit(site: u16, point: usize) -> i64 {
    (site as i64) | ((point as i64 + 1) << 16)
}

/// A block's exit read back ([`chain_exit`]'s inverse): the exit site, and its chain point's index plus one (0: not
/// a chain point) from the 16 bits above the site's — whatever lies above bit 32 left out (the browser's executor keeps
/// the slot of the block that left there).
#[must_use]
#[inline(always)]
pub const fn chain_point(r: i64) -> (u16, usize) {
    (r as u16, ((r >> 16) & 0xFFFF) as usize)
}

#[cfg(test)]
mod tests {
    use super::{Access, CODE_BITS, CODE_MASK, chain_exit, chain_point, fill_end, fill_end_of, pack};

    /// A chain point's exit reads back as its site and its point plus one; a plain site as no point; the bits above 32
    /// apart.
    #[test]
    fn a_chain_exit_reads_back() {
        assert_eq!(chain_point(chain_exit(7, 0)), (7, 1));
        assert_eq!(chain_point(chain_exit(0xFFFF, 0xFFFD)), (0xFFFF, 0xFFFE));
        assert_eq!(chain_point(5), (5, 0));
        assert_eq!(chain_point(chain_exit(3, 2) | 9 << 32), (3, 3));
    }

    /// A read's answer unpacks as a block's code unpacks it (the value shifted back logically, the code masked); a
    /// fill's end word reads back whole.
    #[test]
    fn the_packed_words_read_back() {
        for (v, a) in [(0x1234, Access::Done), (0, Access::Refused), (0xFFFF, Access::Waited)] {
            let r = pack(v, a);
            assert_eq!(((r as u64) >> CODE_BITS) as i64, v);
            assert_eq!(r & CODE_MASK, a.code());
        }
        for (hi, frozen) in [(0x00FF_FFFF, true), (0x2004, false), (0, true)] {
            assert_eq!(fill_end_of(fill_end(hi, frozen)), (hi, frozen));
        }
        assert_eq!(fill_end(0x2004, true), 0x8000_2004);
    }
}
