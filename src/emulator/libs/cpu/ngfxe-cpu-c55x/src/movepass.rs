// SPDX-License-Identifier: MPL-2.0

//! The repeated move: a single repeat of a lone `MOV Xmem, Ymem` or `MOV src, Smem` made word by word in one loop. A
//! starting phone's DSPs copy their code and tables out of the flash chip and fill their memories so. A translator
//! runs such a repeat where its words lie in the DSP's internal RAM; one that reads and writes other memory (a copy
//! from the flash window into a DSP's own block: two bus accesses in one bundle) stays the interpreter's, and so does
//! one whose block is still being made. The rule is a shape, never an address list:
//!
//! 1. A candidate (`Lead3::repeated_move`): the core before an iteration of a plain single repeat, not the last (the
//!    repeated-NOP wait's rule 1, [`crate::nopwait`]), of one pre-decoded move with no qualifier, stop or pair. Its
//!    pointers are linear auxiliary registers, unchanged or stepped by one after the access; no register is both
//!    pointers, nor a fill's pointer and its source.
//! 2. The boundary before the first iteration is the step's own. If it took and changed nothing, every later one of
//!    the repeat does the same with the same inputs (the repeated-NOP wait's rule 2).
//! 3. Each iteration then asks the bus what the interpreted one asks, in its order: whether the bundle may stall, the
//!    word read, the word written, the waits, whether the bus wants the core back, the step's end crossed. It moves the
//!    pointers, RPTC, the counts, the clock and the ages as [`Lead3::bundle`] does, and drops the decoded code under
//!    the word written. An MMR, a word in the bytes the core has fetched (a tripwire's) and the last iteration are the
//!    interpreter's.
//! 4. A refused access ends the run as the bundle's own does: a stall the bus can undo leaves the bundle to run again,
//!    any other fault stops the core with the pointers stepped.
//!
//! It runs inside a run ([`crate::Lead3::run_ahead_with`]) where the translator declined the repeat and the bus allows
//! it ([`C55xBus::pass_nops`], [`C55xBus::pass_moves`]), at most [`MOST`] iterations at a time, so the translator is
//! asked again between them. Nothing here is state.

use ngfxe_emu_core::{AddrSpace, Origin, RunExit};
use ngfxe_isa_c55x::operand::MemMode;

use crate::bus::{BusFault, C55xBus};
use crate::config::Unmapped;
use crate::cost::CostClass;
use crate::cpu::{Last, Lead3, Pending};
use crate::exec::{Ea, Seen, data_ea};
use crate::predecode::Bundle;
use crate::regs::Reg;
use crate::status::Mode;
use crate::stop::Stop;
use crate::tripwire::FETCHED_WINDOW;
use crate::unit::ea::{Modifier, ar_modifier, ar_page, dual_modifier};

/// The iterations of a pass at most.
pub const MOST: u16 = 64;

/// What the repeated moves did ([`Lead3::move_passes`]); not state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MovePasses {
    /// Passes made.
    pub passes: u64,
    /// The iterations (instructions) they made.
    pub iterations: u64,
}

/// A move's pointer: the auxiliary register, and what an access adds to it (0, 1 or -1 as a word).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Step {
    ar: u8,
    by: u16,
}

impl Step {
    /// Register `ar`'s pointer under `m`, if it stays or steps by one after the access.
    const fn of(ar: u8, m: Modifier) -> Option<Step> {
        let by = match m {
            Modifier::None => 0,
            Modifier::PostInc => 1,
            Modifier::PostDec => u16::MAX,
            _ => return None,
        };
        Some(Step { ar: ar & 7, by })
    }
}

/// Where a move's word comes from.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum From {
    Memory(Step),
    Register(Reg),
}

/// A candidate ([`Lead3::repeated_move`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RepeatedMove {
    from: From,
    to: Step,
    /// The program bytes the core has fetched: a word written there is the interpreter's.
    fetched: [u32; 2],
}

/// Bundle `b`'s move, if it is one of rule 1's shapes.
fn shape<B: C55xBus>(b: &Bundle<B>) -> Option<(From, Step)> {
    let o = &b.a;
    if b.b().is_some()
        || b.stop().is_some()
        || b.rule != 0
        || b.second_alone
        || b.xcc
        || !o.insn.quals().is_empty()
        || o.handler.is_none()
    {
        return None;
    }
    let (from, to) = match o.row().syntax {
        "MOV {m}, {n}" => {
            let dual = |f: u8| Step::of(f >> 3, dual_modifier(u32::from(f)));
            let (x, y) = (dual(o.xyc[0])?, dual(o.xyc[1])?);
            if x.ar == y.ar {
                return None;
            }
            (From::Memory(x), y)
        }
        "MOV {S}, {M}" => {
            let Some(MemMode::Ar { n, code: code @ 0..=2 }) = o.mem_form() else {
                return None;
            };
            let to = Step::of(n, ar_modifier(code, false, 0).ok()?)?;
            let src = Reg::of(o.f(b'S'));
            if src == Reg::Ar(to.ar) {
                return None;
            }
            (From::Register(src), to)
        }
        _ => return None,
    };
    Some((from, to))
}

/// What came of a repeated move ([`Lead3::try_move`]).
pub(crate) enum Moved {
    /// The core stands at none.
    No,
    /// The boundary was taken and nothing was moved: the bundle follows.
    Bounded,
    /// Passes were made, up to this edge.
    On(u64),
    /// The run ends here.
    Exit(RunExit),
}

impl<B: C55xBus> Lead3<B> {
    /// What the repeated moves did since the core was made; not state.
    #[must_use]
    pub fn move_passes(&self) -> MovePasses {
        self.run.moves
    }

    /// The candidate the core stands at, if any (rule 1). The boundary itself is not asked.
    pub(crate) fn repeated_move(&self) -> Option<RepeatedMove> {
        if !self.plain_repeat() || self.core.cfg.unmapped != Unmapped::Stop {
            return None;
        }
        let pc = self.core.regs.pc;
        let b = self.cache.peek(pc)?;
        let (from, to) = shape(b)?;
        let linear = |s: Step| !self.mode(Mode::arlc(s.ar));
        if !linear(to) || matches!(from, From::Memory(x) if !linear(x)) {
            return None;
        }
        Some(RepeatedMove {
            from,
            to,
            fetched: [pc, b.end.max(b.next.wrapping_add(FETCHED_WINDOW))],
        })
    }

    /// The data word pointer `p` names, unless it is an MMR's.
    #[inline(always)]
    fn move_word(&self, p: Step) -> Option<u32> {
        let r = &self.core.regs;
        let model = self.core.cfg.page;
        let page = ar_page(model, Seen::of(r), p.ar);
        match data_ea!(B, u32::from(page) << 16 | u32::from(r.ar[usize::from(p.ar)]), model) {
            Ea::Data(w) => Some(w),
            _ => None,
        }
    }

    /// The repeated move the core stands at, if any, made when the boundary before its iteration changed nothing. Out of
    /// the loop it is called from: in line it makes every bundle's own way through that loop longer.
    #[cold]
    #[inline(never)]
    pub(crate) fn try_move(&mut self, bus: &mut B, limit: u64, mut edge: u64) -> Moved {
        let Some(w) = self.repeated_move() else {
            return Moved::No;
        };
        match self.wait_boundary(bus) {
            Err(exit) => Moved::Exit(exit),
            Ok(false) => Moved::Bounded,
            Ok(true) => match self.move_pass(bus, w, limit, &mut edge) {
                Err(exit) => Moved::Exit(exit),
                Ok(0) => Moved::Bounded,
                Ok(_) => Moved::On(edge),
            },
        }
    }

    /// Makes the iterations of candidate `w` that start before the run's `limit`, crossing the step's ends (`edge` is
    /// the current one's), at most [`MOST`] and never the last: how many. The caller has taken the boundary the core
    /// stands at, which took and changed nothing. The run's exit where an iteration ended it.
    pub(crate) fn move_pass(
        &mut self,
        bus: &mut B,
        w: RepeatedMove,
        limit: u64,
        edge: &mut u64,
    ) -> Result<u16, RunExit> {
        let pc = self.core.regs.pc;
        let at = Origin { pc, lr: 0, mode: 0 };
        let plain = u64::from(self.core.cfg.cost.of(CostClass::Plain));
        let most = self.core.regs.rptc.min(MOST);
        let mut n = 0;
        let mut exit = None;
        while n < most {
            let from = match w.from {
                From::Memory(x) => match self.move_word(x) {
                    Some(a) => Some(a),
                    None => break,
                },
                From::Register(_) => None,
            };
            let Some(to) = self.move_word(w.to) else { break };
            let (lo, ibq) = (to << 1, self.core.regs.flow.ibq);
            let met = |a: u32, b: u32| lo + 2 > a && lo < b;
            if met(w.fetched[0], w.fetched[1]) || met(ibq[0], ibq[1]) {
                break;
            }
            let undone = bus.may_stall();
            let read = match (from, w.from) {
                (Some(a), _) => bus.read(a, at).map_err(|f| (a, false, f)),
                (None, From::Register(r)) => Ok(Seen::of(&self.core.regs).reg16(r)),
                (None, From::Memory(_)) => break,
            };
            let made = read.and_then(|v| bus.write(to, v, at).map_err(|f| (to, true, f)));
            if let Err((addr, write, fault)) = made {
                if undone && fault == BusFault::Stall {
                    // the bundle undone, to run again with no boundary before it
                    let _ = bus.take_wait();
                    self.run.pending = Pending::Stalled;
                    exit = Some(RunExit::Gated);
                } else {
                    self.move_pointers(w);
                    let insn = self.cache.peek(pc).map(|b| b.insn_at(pc));
                    let stop = Stop::Unmapped {
                        space: AddrSpace::Data,
                        addr,
                        write,
                        fault,
                    };
                    let _ = self.latch(pc, stop, insn);
                    exit = Some(RunExit::Stop);
                }
                break;
            }
            self.move_pointers(w);
            self.cache.invalidate(lo, lo + 2);
            self.core.regs.rptc -= 1;
            self.core.instret += 1;
            let c = plain + self.clock.cycles_of_whole(bus.take_wait());
            self.core.cycles += c;
            self.clock.advance_whole(c);
            n += 1;
            if bus.yield_after_step() {
                exit = Some(RunExit::Yield);
                break;
            }
            if self.clock.local >= *edge {
                if self.clock.local >= limit {
                    break;
                }
                match bus.cross_step(self.clock.local) {
                    Some(e) => *edge = e.min(limit),
                    None => {
                        exit = Some(RunExit::Limit);
                        break;
                    }
                }
            }
        }
        if n != 0 {
            // the ages count instructions since BRC0, BRC1 and MPNMC last changed, saturating
            self.core.regs.flow.age(n as u8);
            self.run.moves.passes += 1;
            self.run.moves.iterations += u64::from(n);
        }
        if n != 0 || exit.is_some() {
            self.run.last = Last {
                entry: None,
                bundle: Some(pc),
            };
        }
        exit.map_or(Ok(n), Err)
    }

    /// The pointers of candidate `w` stepped, as its address phase does.
    #[inline(always)]
    fn move_pointers(&mut self, w: RepeatedMove) {
        let ar = &mut self.core.regs.ar;
        for p in [Some(w.to), if let From::Memory(x) = w.from { Some(x) } else { None }]
            .into_iter()
            .flatten()
        {
            let r = &mut ar[usize::from(p.ar)];
            *r = r.wrapping_add(p.by);
        }
    }
}

const _: () = assert!(MOST <= u8::MAX as u16, "a pass's iterations age the memory in one call");
