// SPDX-License-Identifier: MPL-2.0

//! The reference machine: one [`Reference::step`] per instruction boundary — a hardware reset, an interrupt taken,
//! a boundary spent in IDLE, or one execution packet retired (one iteration inside a single repeat). A step that
//! stops changes nothing.
//!
//! Sequencing, with its sources:
//!
//! - **Interrupts** (SPRU371F chapter 5): requests latch into IFR0/IFR1; at a boundary NMI is taken, else the
//!   highest-priority pending interrupt enabled in IER when INTM — as acceptance sees it, the INTM the packet five back
//!   found (§2.10.2.8: the pre-2.2 window after a set, the latency of a clear) — is 0 (Table 5-2's order). None is
//!   taken between an execute-conditionally and the packet it controls \[S\], nor after a hardware reset until SP and
//!   SSP are written (§5.5.1 note 2). Taking one clears its IFR flag, saves the context (§4.4, SPRU375G p. 5-412: ST0
//!   bits 15-9 only), clears the loop context, sets INTM and DBGM, clears EALLOW, and jumps to the vector (8 bytes at
//!   IVPD:n<<3, IVPH for 16-23; bytes 1-3 the ISR address, §5.2).
//! - **Stacks** (SPRU371F chapter 4): a reset reads the configuration from vector 0's bits 29-28 (Table 4-2 \[C\]),
//!   revision 2's three; under `Lead3Mdp` the delta register's `L3-STACK` \[D\] reads 10b, every build's value, as the
//!   dual 16-bit stack with slow return, so no Lead3 reset selects the 32-bit stack. In a dual configuration SP and SSP
//!   are independent (§4.1 \[C\]; US 6,658,578 §4.15 \[R\]): a call, an interrupt taken, `intr()`, `trap()` and the
//!   returns move both -- one word a stack for the return address and its loop context, three for an interrupt's
//!   context (§4.4) -- and every push and pop (a dual push's two words both on the data stack), `SP = SP + K8`, a load
//!   of SP and a memory-mapped write of it move SP alone. In the 32-bit configuration the pushes, the pops and revision
//!   2's `SP = SP + K8` move SSP alike (Table 4-2).
//! - **IDLE** (SPRU375G p. 5-172; US 6,658,578 §9 \[R\]): the CPU waits, the packets ahead of it retired (no INTM in
//!   flight \[D\]); an interrupt enabled in IER (or NMI, or reset) wakes it; with INTM = 1 execution resumes after
//!   `idle` without an ISR.
//! - **Execute conditionally** (pp. 5-159..5-165, the delta register's `L3-XCC-9E` and `L3-XCC-9F`): the form alone
//!   (0x96) decides for the packet after it; the paired head the decode knob names (0x9E) is a pair's second and
//!   decides for the instruction before it, the AD-unit form from the address phase and the D-unit form from the
//!   execute phase, on the state before the packet \[S\]; the other paired head (0x9F) is a pair's second too, its
//!   partner running whatever the condition, and decides on the state before its packet for the packet after it as
//!   the form alone does -- a reading adopted from the firmware's evidence, not from TI's text, which names the use
//!   ("with a previous instruction") and no opcode for it \[D\]; a 0x96 form that an enable bit pairs with the
//!   instruction after it is a placement no source gives and no build uses \[U\]: the packet stops; a 0x9E entered on
//!   its own (a branch into its pair) makes nothing conditional, a 0x9F entered on its own decides for the packet after
//!   it as the form alone does \[S\].
//! - **Soft-dual packets** (the delta register's `L3-SD-FAMILY`, `R2-SOFT-DUAL`): a parallel pair by the pipeline's
//!   phases like any other, in the packet's stages below: both members' address stages on the state before the packet
//!   -- with a memory second the first's operand is the Xmem and the second's the Ymem, dual AR indirect (`L3-SD-MEM`),
//!   and `L3-DUAL-ONE-MOD` (`R2-DUAL-ONE-MOD`) applies across them; with a MAR second the `mar()` row runs whole there on the registers
//!   before the packet and the first's execute stage reads what it wrote (`L3-SD-MAR`) -- then both execute stages; one
//!   write a phase, the memory writes held to the packet's end, every stop at the packet's address. An MMR reached
//!   through a memory second's packet's operand stops (`L3-SD-UNDECIDED` (8)) but for the first member's word read,
//!   which reaches it (`L3-SD-XMEM-MMR`), and the second's, a bus error the packet goes on from (`L3-SD-YMEM-MMR`).
//! - **Single repeats** (pp. 5-357..5-369): RPTC is decremented in the decode phase of each iteration while it is
//!   not 0; the iteration that finds it 0 is the last. The conditional repeat tests its condition before each
//!   iteration; a false condition leaves in RPTC(7-0) the iterations not performed and in CSR the table's value
//!   (p. 5-358), and the failing iteration still stores to memory (the `rptcc_exit_store` knob).
//! - **Block repeats** (pp. 5-346..5-356; SPRU371F §2.9.2): level 0, and level 1 inside an active level 0 (BRC1
//!   reloaded from BRS1); BRCn is decremented in the address phase of the packet at REAn while not 0, and the loop
//!   branches back to RSAn; at 0 the level ends. A branch outside the loop clears it. With C54CM = 1 only level 0
//!   exists, BRAF is the loop's status in place of the loop context (SPRU371F §2.10.2.2: "If C54CM = 1: Reading BRAF
//!   indicates the status of a block-repeat operation"): the instruction sets it; at the last instruction BRC0 > 0 is
//!   decremented and the loop goes on, BRC0 = 0 ends it, and BRC0 at 0 there -- found or decremented -- clears BRAF
//!   "one cycle later" than that instruction's decode, before the packet reads its operands (its own writes land
//!   after); a write of 0 to BRC0 and a far branch or call (FB, FCALL: `goto P24`, `call P24`) clear BRAF, no other
//!   branch does. With C54CM = 0 "BRAF is not used" and nothing touches it.
//!
//! **The parts**: here the vocabulary, the construction, the step and the packet (`packet`, the reference's long
//! function, whole); the rest in parts:
//!
//! | Part | What |
//! |---|---|
//! | `intr` | the boundary and its interrupts: a reset, the requests, IDLE, an interrupt taken, INTM's window, IFR/IER |
//! | `flow` | the stacks: a stack word, a call's context save, the returns, the `reset` instruction |
//! | `rules` | the packet's rules: the qualifiers, a soft-dual's MMR, the reserved bits a later manual uses, SP's and SSP's writers, a decode's stop |
//! | `stages` | the packet's address stage: a condition, the operands resolved, the pointers modified, the stacks moved |
//! | `repeat` | the repeats: a local loop, the conditional repeat, a block repeat and its levels |
//! | `writes` | a packet's writes: two to one word, one write a phase, the writes applied, their effects |

mod flow;
mod intr;
mod repeat;
mod rules;
mod stages;
mod writes;

use rules::{BERRINTF, decode_stop, field, later_form, member, qualifier, soft_mmr, soft_mmr_done, vec_of, writes_sp};
use writes::{apply, conflicts, side_effects, stack_loads};

pub use rules::reserved_bits;

use alloc::vec::Vec;

use crate::decode::{Decoder, Join, Packet, SoftClass, XCC_PAIRED_ROWS, is_copr, xcc_paired_head};
use crate::fault::Fault;
use crate::model::addr::{self, Access, Mode, Qual, Target};
use crate::model::config::Config;
use crate::model::ctx::{Ctx, Flow, Loc, Log, Ops, Phase, Wr, port_direction};
use crate::model::regs::{self, Reg};
use crate::model::sem::{self, Stage};
use crate::model::status::{self, Flag, flag, place, set_flag};
use crate::shared::{Lines, MachineState, Memory, Outcome, PageModel, RawDecode, RawInsn, Stop, Sym};

/// Why a packet holding one of TI's hardware extensions' encodings stops (`L3-COPR-QUAL`, `L3-COPR-STORE`,
/// `L3-COPR-K6`): the extensions are a coprocessor beside the core, which this reference does not model.
const COPR: &str = "copr(): TI's hardware extensions, a coprocessor this reference does not model";

/// A stop raised while a packet's flow change is applied (a call's or an interrupt's context save, a return's restore,
/// the software reset's vector) names the packet's address, as the packet's other stops do: the flow stage runs after
/// the PC has moved on, and a step that stops changes nothing \[S\].
fn at_packet(s: Stop, pc: u32) -> Stop {
    match s {
        Stop::Unspecified { what, .. } => Stop::Unspecified { pc, what },
        Stop::Illegal { what, .. } => Stop::Illegal { pc, what },
        Stop::UnknownMmr { addr, .. } => Stop::UnknownMmr { pc, addr },
        other => other,
    }
}

/// The stack configuration vector 0's bits 29-28 (`bits`) select under `model`, as [`MachineState::stack_mode`] holds
/// it (0 the dual 16-bit stack with fast return, 1 the dual 16-bit stack with slow return, 2 the 32-bit stack with slow
/// return), or `None` for the reserved 11b ("do not set bits 29 and 28 both to 1", SPRU371F Table 4-2 \[C\]).
///
/// `Rev2` reads the manuals' three configurations, 00b, 01b and 10b in turn (Table 4-2 \[C\]). `Lead3Mdp` reads them as
/// the delta register's `L3-STACK` \[D for the stacks, S for the return\] (adopted): the Lead3's stack is US 6,658,578
/// §4.15's, SP and SSP two independent pointers -- the interrupts, `intr()`, `trap()`, `call()` and `return()` move
/// both, `push()` and `pop()` SP alone \[R\]; the patent describes no configuration -- so 10b, the value every build's
/// vector records carry (their first byte 6Ah \[C\]), selects revision 2's dual 16-bit stack with slow return, whose
/// SSP "will be modified only during automatic context switching" (SPRU371F §4.1 \[C\]), not the 32-bit stack; its
/// return is the slow one 10b selects in revision 2 \[S\]; 00b and 01b keep revision 2's reading \[S: no build sets
/// them\]. Read as the 32-bit stack, A 04.08's interrupt handlers pushed SSP down into the data stack's words and a
/// function returned into the middle of the code \[C\]; read so, the six builds run 200 M steps with the system stack
/// at most 16 words deep \[D\] (the register's evidence). No Lead3 reset selects the 32-bit stack. On a die that keeps
/// the fast return (`fast`, the knob [`crate::model::config::Knobs::lead3_fast_return`]), `Lead3Mdp`'s 10b is the dual 16-bit
/// stack with fast return.
fn stack_config(model: PageModel, bits: u8, fast: bool) -> Option<u8> {
    match (model, bits & 3) {
        (_, 3) => None,
        (PageModel::Lead3Mdp, 2) if fast => Some(0),
        (PageModel::Lead3Mdp, 2) => Some(1),
        (_, b) => Some(b),
    }
}

/// The interrupt vectors in hardware priority order (SPRU371F Table 5-2): reset and NMI first, then the maskable
/// ones.
pub const PRIORITY: [u8; 27] = [
    0, 1, 24, 2, 16, 3, 4, 5, 17, 6, 7, 8, 18, 9, 10, 11, 19, 12, 13, 20, 21, 14, 15, 22, 23, 25, 26,
];

/// The idle configuration register's I/O address (`L3-IDLE-ICR0`).
pub const ICR: u32 = 0x0001;

/// The rows no single repeat may repeat (SPRU375G Table 1-4, pp. 1-20..1-22); the `†` rows only with `*(#k23)`.
const NOT_REPEATABLE: &[u16] = &[
    1, 2, 3, 4, 5, 6, 7, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 120, 133, 134, 135,
    136, 137, 138, 139, 140, 151, 168, 213, 214, 215, 216, 217, 218, 219, 225, 226, 227, 228, 260, 342, 358, 393,
];
const NOT_REPEATABLE_K23: &[u16] = &[
    377, 378, 379, 380, 381, 382, 383, 384, 385, 386, 387, 388, 389, 390, 391, 392,
];

/// Does `row` use the stack (push, pop, the calls and returns, `intr`, `trap`)?
#[must_use]
pub fn uses_stack(row: u16) -> bool {
    STACK_ROWS.contains(&row)
}

/// May `row` not be repeated by a single repeat (Table 1-4; the `k23` rows only with `*(#k23)`, which this answer
/// leaves out)?
#[must_use]
pub fn not_repeatable(row: u16) -> bool {
    NOT_REPEATABLE.contains(&row)
}

/// The rows that may not be a pair's member (SPRU375G §2.2).
const NOT_PARALLEL: &[u16] = &[134, 135, 168, 215, 216, 217];

/// The rows that use the stack (push, pop, popboth, pshboth, calls, returns, intr, trap).
const STACK_ROWS: &[u16] = &[
    2, 5, 67, 68, 94, 95, 102, 103, 104, 105, 106, 107, 135, 137, 139, 214, 216, 217, 232, 234, 235, 236, 311, 312,
];

/// The rows an execute-conditionally cannot control (pp. 5-159..5-164).
const NOT_CONTROLLABLE: &[u16] = &[
    1, 2, 3, 4, 5, 6, 7, 90, 91, 92, 93, 94, 95, 96, 97, 98, 133, 134, 135, 136, 137, 138, 139, 140, 168, 213, 214,
    215, 216, 217, 218, 219, 225, 226, 227, 228, 393,
];

/// The control rows a running local loop's code may not hold: the calls, the returns, the software interrupts, `reset`,
/// `idle` and the branches to an accumulator. SPRU375G p. 5-349: "The only branch instructions allowed in a localrepeat
/// structure are the branch instructions with a target branch address pointing to an instruction included within the
/// loop code and being at a higher address than the branching instruction", and the instructions "that cannot be used
/// in the local loop code" are section 1.5's (p. 5-348), whose Table 1-4 lists these \[C\]; the loop's code runs from
/// the instruction buffer queue, which a routine elsewhere would displace. The static branches are checked where they
/// land ([`Reference::local_branch`]); a `blockrepeat` stops where it starts (no loop-context code nests a block loop
/// in a local one). Table 1-4's other rows run in a local loop \[S\]: the table is titled for the single repeat, and
/// the page's pointer to it names no subset. This reference ran them; the core stopped.
const LOCAL_FORBIDDEN: &[u16] = &[2, 5, 94, 95, 135, 137, 139, 168, 213, 214, 215, 216, 217];

/// The rows in whose reserved bits (`x` in the pattern) the manual of revision 3 prints another instruction
/// (SWPU067E Table 6-1 \[C\], the delta register's `R2-LATER-FORMS`): `mar(TAy + TAx)`, `mar(TAy = TAx)`, `mar(TAy -
/// TAx)` in both their codes (p. 6-3: the same between two extended registers), `call ACx` (p. 6-9), `reset`, `intr(k5)`
/// and `trap(k5)` (p. 6-10: two multiplies at once, two bytes longer) and the MAC with a `delay(Smem)` (p. 6-11: a
/// multiply by an unsigned coefficient). Which of the two these cores run with such a bit set no source says, so a
/// packet holding one stops \[U\], whichever of the bits it is; bits set in code the PC only passes over stop nothing.
pub const LATER_FORMS: &[u16] = &[30, 31, 32, 36, 37, 38, 214, 215, 216, 217, 239];

/// One member of a packet as the stages see it.
#[derive(Clone, Copy)]
struct Member {
    insn: RawInsn,
    /// A soft-dual packet's memory operand, which stands for the member's operand byte (`L3-SD-MEM`): the auxiliary
    /// register and the dual modifier code of the Xmem (the first member) or the Ymem (the second).
    soft: Option<(u8, u8)>,
    /// Run its address stage.
    ad: bool,
    /// Run its execute stage.
    x: bool,
}

/// The reference machine.
#[derive(Clone, Debug)]
pub struct Reference {
    /// The configuration.
    pub cfg: Config,
    /// The architectural state.
    pub st: MachineState,
    /// The memory.
    pub mem: Memory,
    dec: Decoder,
}

impl Reference {
    /// A machine in state `st` over memory `mem`.
    #[must_use]
    pub fn new(cfg: Config, st: MachineState, mem: Memory) -> Self {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        Reference { cfg, st, mem, dec }
    }

    /// The decoder this machine uses.
    #[must_use]
    pub fn decoder(&self) -> &Decoder {
        &self.dec
    }

    /// Replaces the state and the memory, keeping the configuration (and the decoder it built).
    pub fn reload(&mut self, st: MachineState, mem: Memory) {
        self.st = st;
        self.mem = mem;
    }

    /// One boundary.
    pub fn step(&mut self, lines: &Lines) -> Outcome {
        let mut st = self.st.clone();
        let mut w = Writes::default();
        match self.step_in(&mut st, &mut w, lines) {
            Ok(o) => {
                self.st = st;
                for (loc, v) in w.mem {
                    match loc {
                        Loc::Data(a) => self.mem.set_data(a, v),
                        Loc::Io(a) => self.mem.set_io(u32::from(a), v),
                    }
                }
                o
            }
            Err(s) => Outcome::Stop(s),
        }
    }

    /// One execution packet, its sequence kept in one place to read in order.
    fn packet(&self, st: &mut MachineState, w: &mut Writes) -> Result<Outcome, Stop> {
        let pc = st.pc & 0xFF_FFFF;
        let undef = |what: &'static str| Stop::Unspecified { pc, what };
        if pc < 0xC0 {
            return Err(undef("an instruction fetch from the MMR block (SPRU371F §3.1)"));
        }
        let bytes: Vec<u8> = (0..16).map(|i| self.prog(pc + i)).collect();
        let packet = self.dec.decode_packet(&bytes);
        if later_form(&packet, &bytes) {
            return Err(undef(
                "a reserved bit set in which a later core's manual has another instruction (R2-LATER-FORMS)",
            ));
        }
        let (mut members, qual, join, len) = match packet {
            Packet::One(a) => (vec_of(a, None), Qual::default(), None, usize::from(a.len)),
            Packet::Two(a, b, j) => {
                if j == Join::Qualifier {
                    if is_copr(b.row) {
                        return Err(undef(COPR));
                    }
                    self.qualifier_legal(&a, b.row.0, pc)?;
                    let q = qualifier(b.row.0);
                    (vec_of(a, None), q, Some(j), usize::from(a.len) + usize::from(b.len))
                } else {
                    let mut m = vec_of(a, None);
                    m.push(member(b, None));
                    (m, Qual::default(), Some(j), usize::from(a.len) + usize::from(b.len))
                }
            }
            // a soft-dual packet (`L3-SD-FAMILY`): a parallel pair by the pipeline's phases, as the stages below run
            // every pair; with a memory second the operands are the Xmem and the Ymem (`L3-SD-MEM`), with a MAR second
            // the first reads its own operand byte and the MAR row runs in the address phase (`L3-SD-MAR`)
            Packet::SoftDual(a, b, class) => {
                let (x, y) = match class {
                    SoftClass::Mem { x, y } => (Some(x), Some(y)),
                    SoftClass::Mar => (None, None),
                };
                let mut m = vec_of(a, x);
                m.push(member(b, y));
                (m, Qual::default(), None, usize::from(a.len) + usize::from(b.len))
            }
            Packet::Stop(d) => return Err(decode_stop(pc, d)),
            Packet::Illegal(what) => return Err(Stop::Illegal { pc, what }),
        };
        if members.iter().any(|m| is_copr(m.insn.row)) {
            return Err(undef(COPR));
        }
        let next = (pc + len as u32) & 0xFF_FFFF;
        if join == Some(Join::EnableBit) {
            for m in &members {
                let l = self.dec.layout(m.insn.row.0);
                if NOT_PARALLEL.contains(&m.insn.row.0) {
                    return Err(Stop::Illegal {
                        pc,
                        what: "an instruction that cannot be in a parallel pair (SPRU375G §2.2)",
                    });
                }
                if m.insn.len > l.len {
                    return Err(Stop::Illegal {
                        pc,
                        what: "a parallel pair with a 16- or 23-bit addressing constant (SPRU375G §2.2)",
                    });
                }
            }
        }
        if members.len() == 2 {
            // one member a stack instruction, the other an SP or SSP update: "in combination with" -- a member that is
            // both (`xdst = popboth()` into XSP) combines with nothing by itself
            let (r0, r1) = (members[0].insn.row.0, members[1].insn.row.0);
            let (stack0, stack1) = (STACK_ROWS.contains(&r0), STACK_ROWS.contains(&r1));
            if (stack0 && writes_sp(&members[1].insn)) || (writes_sp(&members[0].insn) && stack1) {
                return Err(Stop::Illegal {
                    pc,
                    what: "a stack instruction paired with an SP or SSP update (SPRU375G §2.2)",
                });
            }
        }

        // an execute-conditionally's placements no source gives (`L3-XCC-9E`), and the other paired head where the knob
        // does not adopt its reading (`L3-XCC-9F`)
        let second = self.dec.knobs().xcc_second_head;
        let after = self.dec.knobs().xcc_after_previous;
        for (i, m) in members.iter().enumerate() {
            let r = m.insn.row.0;
            if xcc_paired_head(r).is_some_and(|h| h != second) && !after {
                return Err(undef(
                    "an execute-conditionally with the paired head the decode knob does not name (by default 0x9F): its \
                     placement is unknown (L3-XCC-9E)",
                ));
            }
            if i == 0 && matches!(r, 218 | 219) && join == Some(Join::EnableBit) {
                return Err(undef(
                    "an execute-conditionally (0x96) paired by an enable bit with the instruction after it: the \
                     placement is unknown (L3-XCC-9E)",
                ));
            }
        }

        // a running local loop's code (SPRU375G pp. 5-348, 5-349)
        if self.local_level(st).is_some() && members.iter().any(|m| LOCAL_FORBIDDEN.contains(&m.insn.row.0)) {
            return Err(undef(
                "a call, a return, a software interrupt, reset, idle or a branch to an accumulator in a local loop's \
                 code (SPRU375G p. 5-349)",
            ));
        }

        // an execute-conditionally pending from the packet before
        let pending = st.xcc;
        st.xcc = 0;
        if pending & 0x80 != 0 {
            for m in &mut members {
                if NOT_CONTROLLABLE.contains(&m.insn.row.0) {
                    return Err(undef(
                        "an execute-conditionally controlling a program-control instruction",
                    ));
                }
                m.ad = pending & 1 != 0;
                m.x = pending & 2 != 0;
            }
        }

        // the single repeat: this packet is the repeated one
        let repeating = st.loop_ctx & 0x80 != 0;
        let mut again = false;
        if repeating {
            for m in &members {
                let r = m.insn.row.0;
                let k23 = NOT_REPEATABLE_K23.contains(&r) && m.insn.len > self.dec.layout(r).len + 2;
                if NOT_REPEATABLE.contains(&r) || k23 {
                    return Err(undef(
                        "a repeated instruction that cannot be repeated (SPRU375G Table 1-4)",
                    ));
                }
            }
            if st.loop_ctx & 0x40 != 0 {
                let code = u32::from(st.rptc >> 8) & 0x7F;
                let mut log = Log::default();
                let ok = self.eval_cond(st, &mut log, code, pc, next)?;
                apply(self.cfg.model, st, &log.regs)?;
                if !ok {
                    return self.rptcc_exit(st, w, &members, qual, pc, next);
                }
            }
            let count = if st.loop_ctx & 0x40 != 0 {
                st.rptc & 0xFF
            } else {
                st.rptc
            };
            // The mutation tests' RepeatCount (the `faults` feature only): the last iteration at a count of 1
            if count > u16::from(self.cfg.fault(Fault::RepeatCount)) {
                st.rptc = st.rptc.wrapping_sub(1);
                again = true;
            }
        }

        // the block repeat: this packet is a loop's last
        let mut back: Option<u32> = None;
        let mut ended: Vec<u8> = Vec::new();
        if !again {
            self.block_end(st, pc, &mut back, &mut ended)?;
        }

        let mut pre = st.clone();
        if again {
            // a read of RPTC by the repeated packet finds the iterations left after this one (`L3-RPTC-READ` [S])
            pre.rptc = pre.rptc.wrapping_add(1);
        }
        let c54 = flag(self.cfg.model, &pre, Flag::C54cm);
        let mut logs: Vec<Log> = members.iter().map(|_| Log::default()).collect();
        let mut ops: Vec<Ops> = members.iter().map(|_| Ops::default()).collect();

        // an execute-conditionally paired with the instruction before it decides for that instruction first (the
        // AD-unit form in the address phase, the D-unit form in the execute phase, both on the state before the packet
        // [S]; `L3-XCC-9E`)
        if join == Some(Join::XccSecond) && members.len() == 2 {
            let adf = matches!(members[1].insn.row.0, 225 | 227);
            let mut c = Ctx {
                cfg: &self.cfg,
                st: &pre,
                mem: &self.mem,
                insn: &members[1].insn,
                ops: &ops[1],
                pc,
                next,
                phase: if adf { Phase::Ad } else { Phase::X },
                log: &mut logs[1],
            };
            sem::run(&mut c)?;
            let Some(Flow::Xcc(_, v)) = logs[1].flow.take() else {
                return Err(undef("a paired execute-conditionally without its decision"));
            };
            if NOT_CONTROLLABLE.contains(&members[0].insn.row.0) {
                return Err(undef(
                    "an execute-conditionally controlling a program-control instruction",
                ));
            }
            if !v {
                members[0].x = false;
                if adf {
                    members[0].ad = false;
                }
            }
            members[1].ad = false;
            members[1].x = false;
        }
        // the other paired head (0x9F) decides for the packet after the pair, on the state before its own, its partner
        // running whatever the condition (`L3-XCC-9F`: adopted from the firmware's evidence [D])
        let mut after_pair: Option<(bool, bool)> = None;
        if join == Some(Join::XccAfter) && members.len() == 2 {
            if NOT_CONTROLLABLE.contains(&members[0].insn.row.0) {
                return Err(undef(
                    "an execute-conditionally with the head 0x9F paired with an execute-conditionally or a \
                     program-control instruction",
                ));
            }
            let adf = matches!(members[1].insn.row.0, 225 | 227);
            let mut c = Ctx {
                cfg: &self.cfg,
                st: &pre,
                mem: &self.mem,
                insn: &members[1].insn,
                ops: &ops[1],
                pc,
                next,
                phase: if adf { Phase::Ad } else { Phase::X },
                log: &mut logs[1],
            };
            sem::run(&mut c)?;
            let Some(Flow::Xcc(adf, v)) = logs[1].flow.take() else {
                return Err(undef("a paired execute-conditionally without its decision"));
            };
            after_pair = Some((adf, v));
            members[1].ad = false;
            members[1].x = false;
        }

        // ---- the address stage ----
        self.address_stage(&pre, &mut members, qual, (pc, next), &mut logs, &mut ops)?;
        let mut mid = pre.clone();
        let ad_writes: Vec<Wr> = logs
            .iter()
            .flat_map(|l| l.regs.iter().copied())
            .filter(|w| w.phase == Phase::Ad)
            .collect();
        conflicts(self.cfg.model, &logs, Phase::Ad, pc)?;
        apply(self.cfg.model, &mut mid, &ad_writes)?;

        // ---- the execute stage ----
        for (i, m) in members.iter().enumerate() {
            if !m.x {
                continue;
            }
            soft_mmr(&self.cfg, i == 0, m, &mut ops[i], pc)?;
            let mut c = Ctx {
                cfg: &self.cfg,
                st: &mid,
                mem: &self.mem,
                insn: &m.insn,
                ops: &ops[i],
                pc,
                next,
                phase: Phase::X,
                log: &mut logs[i],
            };
            sem::run(&mut c)?;
            port_direction(&ops[i], &logs[i], pc)?;
            soft_mmr_done(&self.cfg, m, &ops[i], &mut logs[i], pc)?;
        }
        conflicts(self.cfg.model, &logs, Phase::X, pc)?;
        conflicts(self.cfg.model, &logs, Phase::W, pc)?;
        let mut post = mid.clone();
        if again {
            post.rptc = st.rptc; // the count as decremented: the repeated packet never writes it (`Ctx::wr`)
        }
        let late: Vec<Wr> = logs
            .iter()
            .flat_map(|l| l.regs.iter().copied())
            .filter(|w| w.phase != Phase::Ad)
            .collect();
        let mut xw: Vec<Wr> = late.iter().copied().filter(|w| w.phase == Phase::X).collect();
        xw.extend(late.iter().copied().filter(|w| w.phase == Phase::W));
        apply(self.cfg.model, &mut post, &xw)?;
        // the memory writes (the same word twice in one packet is undefined) -- but the delta register's
        // L3-PAIR-ONE-WORD [D] (adopted): under the Lead3 a data word both members write with one value is written once
        // (the downlink speech processing's clearing loop meets its two pointers in the middle of its band); two
        // values, an I/O word written twice, one member's own two writes of a word (a lone instruction's dual write
        // included: SPRU371F §1.6's undefined case, which the row does not reach) and revision 2 stay undefined -- each
        // write kept with its member, so a lone instruction's Xmem/Ymem write of one word with one value stops, as the
        // core does
        let mut mems: Vec<(usize, Loc, u16)> = Vec::new();
        for (m, a) in logs
            .iter()
            .enumerate()
            .flat_map(|(m, l)| l.mem.iter().map(move |&w| (m, w)))
        {
            match mems.iter().find(|b| b.1 == a.0) {
                None => mems.push((m, a.0, a.1)),
                Some(b)
                    if self.cfg.model == PageModel::Lead3Mdp
                        && matches!(a.0, Loc::Data(_))
                        && b.2 == a.1
                        && b.0 != m => {}
                Some(_) => return Err(undef("one memory word written twice in a packet")),
            }
        }
        side_effects(self.cfg.model, &pre, &mut post, &logs, &ad_writes, &xw, pc)?;
        post.stack_init |= stack_loads(&members, &logs);
        w.mem.extend(mems.into_iter().map(|(_, l, v)| (l, v)));

        // ---- control flow ----
        let mut xcc_set: Option<(bool, bool)> = after_pair;
        let mut flow: Option<Flow> = None;
        for (i, f) in logs.iter().enumerate().filter_map(|(i, l)| l.flow.map(|f| (i, f))) {
            match f {
                // a 0x9F entered on its own (a branch into the middle of its pair) decides for the packet after it as
                // the form alone does, a 0x9E nothing [S]
                Flow::Xcc(adf, v)
                    if members.len() == 1
                        && after
                        && xcc_paired_head(members[i].insn.row.0).is_some_and(|h| h != second) =>
                {
                    xcc_set = Some((adf, v));
                }
                Flow::Xcc(..) if XCC_PAIRED_ROWS.contains(&members[i].insn.row.0) => {}
                Flow::Xcc(adf, v) => xcc_set = Some((adf, v)),
                other => {
                    if flow.is_some() {
                        return Err(undef("two control-flow instructions in one packet"));
                    }
                    flow = Some(other);
                }
            }
        }
        let loop_end = back.is_some() || !ended.is_empty();
        if loop_end
            && matches!(
                flow,
                Some(Flow::Call(_) | Flow::Return | Flow::ReturnInt | Flow::Intr(..) | Flow::SoftReset)
            )
        {
            return Err(undef(
                "a call, return or software interrupt as the last instruction of a block-repeat loop",
            ));
        }
        // the repeat instructions and an execute-conditionally "cannot be used as the last instruction" of a loop
        // (SPRU375G pp. 5-348, 5-355)
        if loop_end
            && (xcc_set.is_some() || matches!(flow, Some(Flow::Repeat(_) | Flow::RepeatCond(..) | Flow::Block(..))))
        {
            return Err(undef(
                "a repeat or an execute-conditionally as the last instruction of a block-repeat loop",
            ));
        }
        *st = post;
        st.pc = next;
        let mut intm_flushed = false;
        match flow {
            None => {}
            Some(Flow::Goto(t)) => {
                self.local_branch(st, t, pc)?;
                self.leave_loops(st, t, pc)?;
                // FB: the unconditional far branch, in the C54x-compatible mode (SPRU371F §2.10.2.2)
                if c54 && members.iter().any(|m| m.insn.row.0 == 136) {
                    set_flag(self.cfg.model, st, Flag::Braf, false);
                }
                st.pc = t;
            }
            Some(Flow::Call(t)) => {
                self.call(st, w, next).map_err(|s| at_packet(s, pc))?;
                // FCALL: the unconditional far call, likewise
                if c54 && members.iter().any(|m| m.insn.row.0 == 137) {
                    set_flag(self.cfg.model, st, Flag::Braf, false);
                }
                st.pc = t;
            }
            Some(Flow::Return) => self.ret(st).map_err(|s| at_packet(s, pc))?,
            Some(Flow::ReturnInt) => {
                self.reti(st).map_err(|s| at_packet(s, pc))?;
                intm_flushed = true;
            }
            Some(Flow::Intr(k, set)) => {
                self.take(st, w, k & 31, set, next).map_err(|s| at_packet(s, pc))?;
                intm_flushed = true;
            }
            Some(Flow::SoftReset) => {
                self.soft_reset(st).map_err(|s| at_packet(s, pc))?;
                intm_flushed = true;
            }
            Some(Flow::Idle) => {
                if !(self.cfg.knobs.idle_icr_cpu_bit && self.mem.io_word(ICR) & 1 == 0) {
                    st.idle = true;
                    // `idle` acts in its decode phase (SPRU375G p. 5-172's pipeline column) and the packets ahead of it
                    // retire before the CPU waits: no INTM left in flight [D]
                    intm_flushed = true;
                }
            }
            Some(Flow::Repeat(n)) => {
                st.rptc = n;
                st.loop_ctx = (st.loop_ctx | 0x80) & !0x40;
            }
            Some(Flow::RepeatCond(code, k)) => {
                st.rptc = u16::from(code & 0x7F) << 8 | u16::from(k);
                st.loop_ctx |= 0xC0;
            }
            Some(Flow::Block(rea, local)) => self.block_start(st, next, rea, local, pc)?,
            Some(Flow::Xcc(..)) => {}
        }
        if flow.is_none() || matches!(flow, Some(Flow::Idle | Flow::Xcc(..))) {
            if again {
                st.pc = pc;
            } else if repeating {
                // the last iteration of a single repeat; a conditional one that never failed leaves RPTC(7-0) and CSR
                // at 0 (p. 5-358's "Never" row) and RPTC(15-8), its condition, "untouched during the while/repeat
                // structure execution" (p. 5-357) [C] -- p. 5-359's example shows RPTC 0000h after, against its own
                // page: erratum E13 (the example followed, RPTC(15-8) would be cleared)
                if st.loop_ctx & 0x40 != 0 {
                    st.rptc &= 0xFF00;
                    st.csr = 0;
                }
                st.loop_ctx &= !0xC0;
                self.block_end_after(st, back, &ended);
            } else {
                self.block_end_after(st, back, &ended);
            }
        }
        if let Some((adf, v)) = xcc_set {
            st.xcc = 0x80 | u8::from(v || !adf) | u8::from(v) << 1;
        }
        w.twice(pc)?;
        self.intm_window(&pre, st, intm_flushed);
        if self.cfg.model == PageModel::Lead3Mdp {
            // the idle handshake acknowledged at once (Lead3Acks::Immediate) [S]
            st.idle_ack = (st.st[3] & 0x3) as u8;
        }
        Ok(Outcome::Retired)
    }
}

/// A packet's pending memory writes, applied when it retires (nothing in the packet reads them back).
#[derive(Default)]
struct Writes {
    mem: Vec<(Loc, u16)>,
}

/// The stop of the one-write-a-phase rule (SPRU375G p. 2-3): one register or status bit written twice in one phase.
pub const WRITTEN_TWICE: &str = "one register (or status bit) written twice in one pipeline phase";
