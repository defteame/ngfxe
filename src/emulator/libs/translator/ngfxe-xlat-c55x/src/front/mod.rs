// SPDX-License-Identifier: MPL-2.0

//! **The frontend**: the bundles the core would run from a pc, turned into one block of IR, the modes it assumes as
//! translation-time constants, with exits wherever the interpreter must take over. A row it does not know (`rows`)
//! ends the block.
//!
//! **Exactness by construction**: a block is entered only between bundles in the steady state it assumes
//! ([`entry_state`]) and under the variant key it was made for ([`Key`]). Each bundle checks every guard (the fast
//! path, no MMR, no code page written, no word written twice, a circular buffer's rules, a value a handler stops on)
//! before it writes anything, so a side exit hands the interpreter the bundle as it would have met it. Every row
//! follows the interpreter's handler (`ngfxe-cpu-c55x::unit`), held to it in lockstep (`xlat_lockstep`).
//!
//! - **Blocks** run until a bundle they cannot translate (the block ends before it), a flow change they cannot follow
//!   (an exit with the new pc), or [`FrontOptions::max_bundles`]. An unconditional branch or call to a static target
//!   outside the block is followed (a superblock), and so is the return from a followed call, the two words it saved
//!   checked; not one to code that changes untold ([`C55xBus::UNTOLD_CODE`]), which the core would first look at when it
//!   gets there: it has a block of its own, compared with the memory then. **Loops run inside the block**: a single
//!   repeat over its bundle, a block repeat over its body; a block entered inside a loop exits at the loop's end to its
//!   start.
//! - **Pairs** are decided at translation: each member's writes are held, the second reads the registers before the
//!   pair plus the first's address-phase writes, and a register or status bit both write is the interpreter's.
//!   **Soft-dual packets** (`L3-SD-FAMILY`) form both addresses from the registers before the packet. **A paired
//!   `XCC`/`XCCPART`** (`0x9E`) makes its first member's writes conditional.
//! - **Also translated**: a circular bit-reversed pointer (`L3-REV-CIRC`, `ea::stage`); `RET`/`RETCC` with a known loop
//!   context; signed left shifts past bit 23 (`dp::sfts_wide`, `dp::shl_wide`); `MPYMK`, `MACMK`,
//!   `RPTADD`/`RPTSUB CSR`, `BSET`/`BCLR`/`BNOT src, Smem`; a loop's last bundle under a standalone `XCC`;
//!   `PSH src, Smem` of an MMR; I/O in a single repeat (each iteration checked against the step's edge,
//!   [`ngfxe_xlat::ir::Inst::Cross`]); `RETI`; with the feature `copr`, where the bus carries their coprocessor, TI's
//!   hardware extensions' bundles (`rows::copr`: the coprocessor's call made at the bundle's commit).
//!
//! This module holds the entry ([`translate`]), a block's sealing and the shared vocabulary.

mod block;
mod bundle;
mod commit;
mod dp;
mod ea;
mod fetch;
mod key;
mod loops;
mod options;
mod rows;
mod sums;
mod tx;
mod tx_mem;

pub use block::{Block, ResumeSite};
pub use key::{
    HINT_FIELDS, KEY_FIELDS, Key, PAGE_HINTS, entry_state, hints_of, key_checks, plain_hints, state_of, value_checks,
};
pub use options::{BusRules, CoreModel, FrontOptions, IoMode, Unit};
pub(crate) use tx::Tx;

use block::{assume_key, budget_holds, budget_mark, budget_marks, budget_ok, resume_site, segment_need};
use bundle::bundle;
use commit::{commit, row_checked};
use fetch::{fill_here, local_fits, setup_fetches};
use key::{C54X, Unpacked};
use loops::{age_now, block_loop, ends_at_last, innermost, leave_levels, loop_end, remember, repeat};
use tx::{BundleState, FetchState, Jump, Member, Wr};

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::config::StatusLayout;
use ngfxe_cpu_c55x::cost::{CostClass, CostModel};
use ngfxe_cpu_c55x::regs::loop_ctx::{BLOCK, COND, Kind, Levels, SINGLE};
use ngfxe_cpu_c55x::regs::{Regs, StackMode};
use ngfxe_cpu_c55x::status::{self, Mode, Place};
use ngfxe_cpu_c55x::xlat::{self as core_x, Bundle, Op};
use ngfxe_cpu_c55x::{C55xBus, CoreFacts};
use ngfxe_isa_c55x::operand::MemMode;
use ngfxe_isa_c55x::table::{Flow, Qual};

use crate::C55x;
use crate::field::COUNT;
use crate::frame::{HITS, READS, WRITES};
use ngfxe_xlat::build::{ExitKind, ExitSite, Translated, no};
use ngfxe_xlat::frame::{CYCLES, INSTR, STEPS};

/// The engine's block builder over the C55x's fields.
pub(crate) type Builder = ngfxe_xlat::build::Builder<C55x, COUNT>;
use crate::field::{C55xFields, Field};
use crate::frame::{CODE, MMR, MMR_END, SLOW};
use ngfxe_xlat::ir::{Acc, Bin, Func, Val};

/// The comparison that fails where `op` holds (`Tx::guards_or`).
const fn invert(op: Bin) -> Option<Bin> {
    Some(match op {
        Bin::Eq => Bin::Ne,
        Bin::Ne => Bin::Eq,
        Bin::LtS => Bin::GeS,
        Bin::GeS => Bin::LtS,
        Bin::LtU => Bin::GeU,
        Bin::GeU => Bin::LtU,
        Bin::LeS => Bin::GtS,
        Bin::GtS => Bin::LeS,
        Bin::LeU => Bin::GtU,
        Bin::GtU => Bin::LeU,
        _ => return None,
    })
}

/// The cycles of cost class `class` under the core's model `cost` (`ngfxe_cpu_c55x::Config::cost`).
fn cycles_of(cost: &CostModel, class: CostClass) -> i64 {
    i64::from(cost.of(class))
}

/// A key check on a register, made by a link at run time ([`key_checks`]).
pub(crate) use ngfxe_xlat::exec::KeyCheck;

/// A block of the instruction cache a fetch takes: index (program address bits 11–4), tag (bits 23–12) and lines (bit
/// `n` for line `n`).
type CacheBlock = (u8, u16, u8);

/// Why a single repeat of one `NOP` ends a block: the core passes its iterations as time (`ngfxe_cpu_c55x::nopwait`).
pub const REPEATED_NOP: &str = "a repeated NOP (the core passes its iterations as time)";

/// Why a poll's head ends a block: a two-bundle loop testing the port [`FrontOptions::poll_port`] names, whose
/// iterations the core passes as time (`ngfxe_cpu_c55x::pollwait`). No block starts at its head; a block may start at
/// its branch, which the core counts as its visit of the head.
pub const POLL: &str = "a poll of a port (the core passes its iterations as time)";

/// Why a bundle holding an `XCC`/`XCCPART` with head `0x9F` is not translated: its verdict, read as its pair starts,
/// decides for the bundle after the pair (the delta register's `L3-XCC-9F`), which the front end does not carry out of
/// a bundle. The interpreter runs it; its verdict then enters the next block as a standalone `XCC`'s does (the key's
/// `xcc`).
pub const XCC_9F: &str =
    "an XCC or XCCPART with head 9Fh, whose verdict decides for the bundle after its pair (the interpreter runs it)";

/// Why a bundle holding one of TI's hardware extensions' encodings (`copr()`, `ngfxe_cpu_c55x::copr`) is not translated:
/// its operation is the coprocessor's, which the bus carries and the interpreter asks for each one. The interpreter
/// runs it, and a block ends before it.
pub const COPR: &str = "a copr() bundle of TI's hardware extensions, the bus's coprocessor's (the interpreter runs it)";

/// Why a bundle holding one of TI's hardware extensions' encodings is not translated where the bus carries their
/// coprocessor ([`FrontOptions::copr`]): a conditional execution decides it (a paired `XCC` or `XCCPART`, or a
/// standalone one's verdict), which the front end does not carry into the operation. The interpreter runs it.
#[cfg(feature = "copr")]
pub const COPR_XCC: &str = "a copr() bundle under a conditional execution (the interpreter runs it)";

/// Why a bundle is not decoded for a block: fetching its bytes would leave a trace on the bus (`decode` gave none).
pub const LOUD: &str = "code whose fetch would leave a trace on the bus (a busy die, a bank the MCU holds)";

/// Translates the block at `snap`'s pc under its key. `decode` gives the core's bundle at an address
/// (`ngfxe_cpu_c55x::Lead3::decode_copy`), or none where fetching it would leave a trace on the bus.
///
/// # Errors
/// [`Untranslatable`](ngfxe_xlat::build::Untranslatable) when not even the first bundle translates.
pub fn translate<B: C55xBus>(
    opts: FrontOptions,
    snap: &Regs,
    mut decode: impl FnMut(u32) -> Option<Bundle<B>>,
) -> Translated<Block> {
    let pc = snap.pc;
    let mut t = Box::new(Tx::new(opts, B::CORE, snap));
    t.b.clean = opts.clean;
    t.b.widths = opts.widths;
    t.b.forward = opts.clean;
    assume_key(&mut t);
    if opts.model.is_rev2() && t.mode(Mode::C54cm)? {
        return Err(no(C54X));
    }
    // the instruction cache serves fetches from memory that waits while CAEN is set (the key's ST3_55)
    t.cache_on = opts.icache && t.mode(Mode::Caen).unwrap_or(false);
    let lo = pc;
    let mut pc = pc;
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut end = "the longest block";
    let mut ended = false;
    let mut loop_tried: Option<u32> = None;
    if t.key.loop_ctx & SINGLE != 0 {
        // entered between a single repeat's iterations: the block starts with the rest of them
        let rb = decode(pc).ok_or(no(LOUD))?;
        if core_x::lone_nop(&rb) {
            return Err(no(REPEATED_NOP));
        }
        repeat(&mut t, &rb)?;
        ranges.push((rb.a.pc, rb.end));
        pc = rb.next;
    }
    while t.bundles < opts.max_bundles {
        // a resume point, where a run may begin (after a side exit, or a branch from elsewhere): between two top-level
        // bundles, with no standalone XCC's verdict pending
        if opts.resumes
            && t.bundles > 0
            && t.xcc_next.is_none()
            && let Some(k) = t.b.resume_point()
        {
            if t.resume_pcs.len() <= k {
                t.resume_pcs.resize(k + 1, (0, 0));
            }
            t.resume_pcs[k] = (pc, t.bundles);
        }
        let sp = t.save_point();
        // a block repeat whose first bundle this is: the loop, translated whole
        let lc = t.b.known(Field::LOOP_CTX).unwrap_or(0) as u8;
        let level = innermost(lc);
        if let Some(l) = level
            && let (Some(rsa), Some(rea)) = (t.b.known(Field::RSA[l]), t.b.known(Field::REA[l]))
            && i64::from(pc) == rsa
            && loop_tried != Some(pc)
            && t.xcc_next.is_none()
        {
            match block_loop(&mut t, l, rsa as u32, rea as u32, lc, &mut decode) {
                Ok((next, span_hi)) => {
                    ranges.push((pc, span_hi));
                    pc = next;
                    continue;
                }
                Err(_) => {
                    // the loop whole failed: its body straight, the interpreter deciding each iteration at its end
                    t.roll(&sp);
                    loop_tried = Some(pc);
                    continue;
                }
            }
        }
        let Some(bd) = decode(pc) else {
            end = LOUD;
            break;
        };
        // a poll's head: the bundle after it is decoded only for a head testing the polled port
        if let Some(port) = opts.poll_port
            && core_x::poll_head_port(&bd) == Some(port)
            && decode(bd.next).is_some_and(|j| core_x::poll_port_of(&bd, &j) == Some(port))
        {
            if t.bundles == 0 {
                return Err(no(POLL));
            }
            end = POLL;
            break;
        }
        t.local_check = None;
        if let Some(l) = level
            && let Some(rea) = t.b.known(Field::REA[l])
            && bd.a.pc <= rea as u32
            && (rea as u32) < bd.next
        {
            // the innermost loop's last bundle, the block entered within the loop: its decision, then an exit back to
            // RSA (where the loop's own block is entered) or on past the loop
            match loop_end(&mut t, l, lc, &bd, false, false) {
                Ok(()) => {
                    ranges.push((bd.a.pc, bd.end));
                    pc = bd.next;
                    continue;
                }
                Err(e) => {
                    t.roll(&sp);
                    end = e.0;
                    break;
                }
            }
        }
        t.setup_here = true;
        let res = bundle_checked(&mut t, &bd, &mut decode);
        t.setup_here = false;
        match res {
            Ok(Next::Fall) => {
                // a repeat set up in memory that waits: its set-up fetches are the bundle's, so their lines are found
                // and the bundle is made again with them among its guards (a line not held leaves the bundle to the
                // interpreter); else the block ends before it
                if t.bundle.fetch.setup_owed {
                    t.bundle.fetch.setup_owed = false;
                    let setup = setup_fetches(&mut t, &mut decode, bd.next);
                    t.roll(&sp);
                    let Ok((n, blocks)) = setup else {
                        end = "a repeat's set-up fetches the translator cannot take";
                        break;
                    };
                    t.setup_guards = blocks;
                    t.setup_here = true;
                    let again = bundle_checked(&mut t, &bd, &mut decode);
                    t.setup_here = false;
                    t.setup_guards.clear();
                    match again {
                        Ok(Next::Fall) if t.bundle.fetch.setup_owed => {
                            t.bundle.fetch.setup_owed = false;
                            t.b.count(HITS, n);
                        }
                        _ => {
                            t.roll(&sp);
                            end = "a repeat's set-up fetches the translator cannot take";
                            break;
                        }
                    }
                }
                ranges.push((bd.a.pc, bd.end));
                pc = bd.next;
                t.waited_exit(pc);
                t.filled_exit(pc);
                // a single repeat set up: the next bundle repeats
                if t.b.known(Field::LOOP_CTX).is_some_and(|c| c & i64::from(SINGLE) != 0) {
                    let Some(rb) = decode(pc) else {
                        end = LOUD;
                        break;
                    };
                    if core_x::lone_nop(&rb) {
                        end = REPEATED_NOP;
                        break;
                    }
                    let sp = t.save_point();
                    match repeat(&mut t, &rb) {
                        Ok(()) => {
                            ranges.push((rb.a.pc, rb.end));
                            pc = rb.next;
                        }
                        Err(e) => {
                            // the block ends after the repeat's setup: the interpreter iterates
                            t.roll(&sp);
                            end = e.0;
                            break;
                        }
                    }
                }
            }
            Ok(Next::Exit) => {
                ranges.push((bd.a.pc, bd.end));
                end = "a flow change";
                ended = true;
                break;
            }
            Ok(Next::Goto(target)) => {
                // an unconditional static branch or call: the block goes on at its target, unless the target is
                // already in the block (a loop by branches, which the dispatcher runs), its code may change untold or a
                // single repeat waits
                ranges.push((bd.a.pc, bd.end));
                if let Some(c) = t.bundle.call_push.take() {
                    t.rets.push(c);
                }
                if t.bundle.ret_pop {
                    t.rets.pop();
                }
                let back = target == lo || ranges.iter().any(|&(a, _)| a == target);
                let untold = B::UNTOLD_CODE.is_some_and(|from| target >= from);
                if back || untold || t.b.known(Field::LOOP_CTX).is_none_or(|c| c & i64::from(SINGLE) != 0) {
                    t.bundle.fetch.fill_cycles = None;
                    t.b.exit_with(ExitKind::End, Val::C(i64::from(target)), |_| {});
                    end = if back {
                        "a branch back into the block"
                    } else {
                        "a flow change"
                    };
                    ended = true;
                    break;
                }
                t.filled_exit(target);
                pc = target;
            }
            Err(e) => {
                t.roll(&sp);
                end = e.0;
                break;
            }
        }
    }
    if t.bundles == 0 {
        return Err(no(end));
    }
    if !ended {
        t.b.exit_with(ExitKind::End, Val::C(i64::from(pc)), |_| {});
    }
    Ok(seal(t, snap, lo, ranges, end))
}

/// A bundle of the block's own ([`bundle()`]), then the local loop it set up held to the queue it must fit.
fn bundle_checked<B: C55xBus>(
    t: &mut Tx,
    bd: &Bundle<B>,
    decode: &mut impl FnMut(u32) -> Option<Bundle<B>>,
) -> Translated<Next> {
    let n = bundle(t, bd, None)?;
    match t.local_check.take() {
        Some((start, end)) if !decode(end).is_some_and(|e| local_fits(start, &e)) => {
            Err(no("a local loop that does not fit the queue"))
        }
        _ => Ok(n),
    }
}

/// The block `t` made, sealed: its function, exits, resume points, key mask and exit keys.
fn seal(mut t: Box<Tx>, snap: &Regs, lo: u32, ranges: Vec<(u32, u32)>, end: &'static str) -> Block {
    let (bundles, instrs) = (t.bundles, t.instrs);
    let rows = core::mem::take(&mut t.rows);
    let marks = budget_marks(&t, bundles);
    let need = u32::try_from(segment_need(&t, 0, bundles)).unwrap_or(u32::MAX);
    // each resume point's pc, static bundle and budget, by its index among the builder's marks
    let points: Vec<(u32, u32, i64)> = t
        .resume_pcs
        .iter()
        .map(|&(pc, s)| (pc, s, segment_need(&t, s, bundles)))
        .collect();
    let deps = t.b.deps();
    let fin = t.b.finish(&marks);
    let resumes = fin
        .resumes
        .iter()
        .map(|(k, m)| resume_site(&points, *k, m, &fin.checks, bundles, &deps))
        .collect();
    let key_deps: [u64; 21] = core::array::from_fn(|i| deps[KEY_FIELDS[i].index()]);
    let mask = Key::mask_from(&key_deps);
    let exit_keys = fin
        .exits
        .iter()
        .map(|e| {
            let fixed: [u64; 21] =
                core::array::from_fn(|i| if e.written >> i & 1 != 0 { u64::MAX } else { key_deps[i] });
            Key::partial(&e.known, &fixed)
        })
        .collect();
    let ngfxe_xlat::build::Finished {
        mut func,
        exits,
        checks,
        ..
    } = fin;
    // the chain points, where an executor that links blocks may enter the successor itself (a computed end linked with
    // a check of the pc it wrote): every end of a block with no I/O; under `IoMode::FirstBundle`, every end but those a
    // waited access leaves by for the dispatcher (past its first bundle such a block meets no event, so the dispatcher
    // would follow the link at once anyway; a waited end the block takes itself, `BusRules::WAITS_IN_CODE`, is a
    // chain point but where the bus wants the core back)
    let io = t.io_bundles != 0;
    if !io || t.opts.io == IoMode::FirstBundle {
        func.chains = exits
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == ExitKind::End)
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .filter(|i| !t.waited_sites.contains(i))
            .collect();
    }
    func.unit = match t.opts.unit {
        Unit::Bundles => STEPS as u8,
        Unit::Cycles => CYCLES as u8,
    };
    Block {
        rows,
        func,
        exits,
        checks,
        resumes,
        hints: hints_of(t.opts.model, snap),
        mask,
        exit_keys,
        need,
        io,
        pc: lo,
        span: merge(ranges),
        bundles,
        instrs,
        end,
    }
}

/// How a bundle ends.
enum Next {
    /// The next bundle follows.
    Fall,
    /// The block ends after it (its flow change made the exit).
    Exit,
    /// An unconditional branch or call to a static target: the block may go on there.
    Goto(u32),
}

/// Ranges sorted and merged where they touch.
fn merge(mut r: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    r.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (a, b) in r {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{KEY_FIELDS, Key};

    /// A key's values: the status registers, the pages, the stack, a block repeat running at both levels, the queue,
    /// one age saturated.
    const V: [i64; 21] = [
        0x5D80, 0x7111, 0x040D, 3, 4, 5, 6, 1, 0x09, 0x01_D3E9, 0x01_D400, 0x01_D432, 0x01_D500, 7, 9, 255, 12, 255, 1,
        2, 0,
    ];

    /// Every bit fixed: the partial key is the key; no bit: an empty mask that every key matches.
    #[test]
    fn a_key_known_whole_or_not_at_all() {
        let known: [Option<i64>; 21] = V.map(Some);
        let (k, m) = Key::partial(&known, &[u64::MAX; 21]);
        assert_eq!(k, Key::pack(&V));
        assert!(Key::pack(&V).matches(k, m));
        let (_, none) = Key::partial(&known, &[0; 21]);
        assert_eq!(none.words(), [0; 5]);
        assert!(Key::from_words([u64::MAX; 5]).matches(Key::pack(&V), none));
        assert_eq!(KEY_FIELDS.len(), 21);
    }

    /// A status register's bits one by one; any other field's whole slot; a block repeat's address with the loop
    /// context; an age by its saturation bit.
    #[test]
    fn masks_hold_what_a_block_consulted() {
        let mut bits = [0u64; 21];
        bits[0] = 1 << 9; // ST1's SATD alone
        let m = Key::mask_from(&bits);
        let mut w = V;
        w[0] ^= 0x0400; // another ST1 bit
        assert!(Key::pack(&V).matches(Key::pack(&w), m));
        w[0] ^= 1 << 9;
        assert!(!Key::pack(&V).matches(Key::pack(&w), m));
        bits[10] = 1; // RSA1 consulted: its slot and the loop context's
        let m = Key::mask_from(&bits);
        let mut w = V;
        w[8] = 0x0A;
        assert!(!Key::pack(&V).matches(Key::pack(&w), m));
        assert!(Key::mask_from(&[0; 21]).within(m) && !m.within(Key::mask_from(&[0; 21])));
        bits = [0; 21];
        bits[16] = u64::MAX; // BRC1's age: saturated or not
        let m = Key::mask_from(&bits);
        let mut w = V;
        w[16] = 13;
        assert!(Key::pack(&V).matches(Key::pack(&w), m));
        w[16] = 255;
        assert!(!Key::pack(&V).matches(Key::pack(&w), m));
    }

    /// **A poll is the core's** (`ngfxe_cpu_c55x::pollwait`). On the frame-sync wait's shape (`MOV #40h, MDP05`;
    /// `BAND port(#821Fh), #4, TC1` and `BCC` back to it; `B` to itself), with the options naming that port, a block
    /// from the `MOV` ends before the `BAND`, none is made at the `BAND`, and one is at the `BCC`. With no port named,
    /// or another, the poll translates like any loop; a `BAND` followed by a branch elsewhere is no poll, and
    /// translates.
    #[test]
    fn a_poll_ends_a_block_and_starts_none() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{encode, row_of};

        fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
            let row = row_of(bits).unwrap();
            out.extend_from_slice(encode(row, fields, false, ext, &[]).unwrap().bytes());
        }
        let block_of = |code: &[u8], at: u32, poll_port: Option<u16>| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, code);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(at);
            let snap = *core.regs();
            let opts = super::FrontOptions {
                poll_port,
                ..super::FrontOptions::default()
            };
            super::translate(opts, &snap, |pc| Some(core.decode_at(&mut bus, pc)))
        };
        let block = |code: &[u8], at: u32| block_of(code, at, Some(0x821F));
        let band = "11110010 MMMMMMMM kkkkkkkk kkkkkkkk";
        let bcc = "0000010E xCCCCCCC LLLLLLLL";
        let mut c = Vec::new();
        asm(&mut c, "0001011E xxxxxkkk kkkk0001", &[(b'k', 0x40)], None); // MOV #40h, MDP05: 0x1000-0x1003
        asm(&mut c, band, &[(b'M', 0x51), (b'k', 4)], Some(0x821F)); // 0x1003-0x1009
        asm(&mut c, bcc, &[(b'C', 0x64), (b'L', 0xF7)], None); // 0x1009-0x100C: TC1, to 0x1003
        asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None); // B to itself
        let b = block(&c, 0x1000).unwrap();
        assert_eq!(
            (b.end, b.bundles),
            (super::POLL, 1),
            "the block from the MOV ends at the poll"
        );
        assert_eq!(block(&c, 0x1003).unwrap_err().0, super::POLL, "none at the BAND");
        assert!(
            block(&c, 0x1009).is_ok_and(|b| b.pc == 0x1009),
            "a block at the BCC (the core counts it its visit of the head)"
        );
        // no port named, or another: the poll's blocks as any loop's
        for other in [None, Some(0x8001)] {
            let b = block_of(&c, 0x1000, other).unwrap();
            assert!(
                b.end != super::POLL && b.bundles > 1,
                "{other:?}: the block from the MOV runs on"
            );
            assert!(block_of(&c, 0x1003, other).is_ok(), "{other:?}: a block at the BAND");
            assert!(block_of(&c, 0x1009, other).is_ok(), "{other:?}: a block at the BCC");
        }
        // the branch after the BAND elsewhere (forward, over the B): a test of a port, no poll
        let mut d = c.clone();
        d[0x09..0x0C].copy_from_slice(&{
            let mut x = Vec::new();
            asm(&mut x, bcc, &[(b'C', 0x64), (b'L', 0x02)], None);
            x
        });
        assert!(
            block(&d, 0x1003).is_ok_and(|b| b.end != super::POLL),
            "a BAND and a branch elsewhere translate"
        );
    }

    /// A bundle holding an `XCC` with head `0x9F` is the interpreter's: paired with the instruction before it
    /// ([`super::XCC_9F`]), a block from the bundle before the pair ends before it and none starts at the pair; entered
    /// on its own (a branch into its pair) it is a bundle the gate decides; the bundle after the pair starts a block.
    #[test]
    fn a_9f_bundle_is_the_interpreters() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{encode, row_of};

        fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)]) {
            let row = row_of(bits).unwrap();
            out.extend_from_slice(encode(row, fields, false, None, &[]).unwrap().bytes());
        }
        let mov = "0011110E kkkkDDDD";
        let mut c = Vec::new();
        asm(&mut c, mov, &[(b'k', 2), (b'D', 10)]); // MOV #2, AR2: 0x1000-0x1002
        asm(&mut c, mov, &[(b'k', 1), (b'D', 9)]); // MOV #1, AR1: 0x1002-0x1004
        asm(&mut c, "10011111 0CCCCCCC", &[(b'C', 0x64)]); // || XCC TC1 (9Fh): 0x1004-0x1006
        asm(&mut c, mov, &[(b'k', 3), (b'D', 12)]); // MOV #3, AR4: 0x1006-0x1008
        asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)]); // B to itself
        let block = |at: u32| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(at);
            let snap = *core.regs();
            super::translate(super::FrontOptions::default(), &snap, |pc| {
                Some(core.decode_at(&mut bus, pc))
            })
        };
        let b = block(0x1000).unwrap();
        assert_eq!(
            (b.end, b.bundles),
            (super::XCC_9F, 1),
            "the block from the move before the pair"
        );
        assert_eq!(block(0x1002).unwrap_err().0, super::XCC_9F, "none at the pair");
        assert_eq!(
            block(0x1004).unwrap_err().0,
            "a bundle the gate decides",
            "none at the 9Fh alone"
        );
        assert!(block(0x1006).is_ok_and(|b| b.pc == 0x1006), "one after the pair");
    }

    /// A bundle holding one of the hardware extensions' encodings is the interpreter's ([`super::COPR`]): a block from
    /// the bundle before ends before it, none starts at it, and the bundle after it starts one.
    #[test]
    fn a_copr_bundle_is_the_interpreters() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{encode, row_of};
        use ngfxe_isa_c55x::table::Qual;

        fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], quals: &[Qual]) {
            let row = row_of(bits).unwrap();
            out.extend_from_slice(encode(row, fields, false, None, quals).unwrap().bytes());
        }
        let mov = "0011110E kkkkDDDD";
        let mut c = Vec::new();
        asm(&mut c, mov, &[(b'k', 2), (b'D', 10)], &[]); // MOV #2, AR2: 0x1000-0x1002
        // AC0 = copr(#0x20, AC0, *AR2, *AR1): 0x1002-0x1007
        asm(
            &mut c,
            "10000110 mmmmmmnn nnnnssdd 010guwUr",
            &[(b'm', 0x10), (b'n', 0x08)],
            &[Qual::Copr],
        );
        asm(&mut c, mov, &[(b'k', 3), (b'D', 12)], &[]); // MOV #3, AR4: 0x1007-0x1009
        asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], &[]); // B to itself
        let block = |at: u32| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(at);
            let snap = *core.regs();
            super::translate(super::FrontOptions::default(), &snap, |pc| {
                Some(core.decode_at(&mut bus, pc))
            })
        };
        let b = block(0x1000).unwrap();
        assert_eq!(
            (b.end, b.bundles),
            (super::COPR, 1),
            "the block from the move before it"
        );
        assert_eq!(block(0x1002).unwrap_err().0, super::COPR, "none at the copr() bundle");
        assert!(block(0x1007).is_ok_and(|b| b.pc == 0x1007), "one after it");
    }

    /// With the bus's coprocessor ([`super::FrontOptions::copr`]) the extensions' bundles are the block's: a block from
    /// the bundle before runs through one, its operation a coprocessor's call in the block's code, and a block starts at
    /// one.
    #[cfg(feature = "copr")]
    #[test]
    fn a_copr_bundle_is_the_blocks_where_the_bus_has_the_coprocessor() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{encode, row_of};
        use ngfxe_isa_c55x::table::Qual;
        use ngfxe_xlat::ir::Inst;

        fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], quals: &[Qual]) {
            let row = row_of(bits).unwrap();
            out.extend_from_slice(encode(row, fields, false, None, quals).unwrap().bytes());
        }
        let mov = "0011110E kkkkDDDD";
        let mut c = Vec::new();
        asm(&mut c, mov, &[(b'k', 2), (b'D', 10)], &[]); // MOV #2, AR2: 0x1000-0x1002
        // AC0 = copr(#0x20, AC0, *AR2, *AR1): 0x1002-0x1007
        asm(
            &mut c,
            "10000110 mmmmmmnn nnnnssdd 010guwUr",
            &[(b'm', 0x10), (b'n', 0x08)],
            &[Qual::Copr],
        );
        asm(&mut c, mov, &[(b'k', 3), (b'D', 12)], &[]); // MOV #3, AR4: 0x1007-0x1009
        asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], &[]); // B to itself
        let block = |at: u32| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(at);
            let snap = *core.regs();
            let opts = super::FrontOptions {
                copr: true,
                ..super::FrontOptions::default()
            };
            super::translate(opts, &snap, |pc| Some(core.decode_at(&mut bus, pc)))
        };
        let calls = |b: &super::Block| {
            let mut n = 0;
            for x in &b.func.body {
                x.walk(&mut |y| n += usize::from(matches!(y, Inst::Copr { .. })));
            }
            n
        };
        let b = block(0x1000).unwrap();
        assert!(
            b.bundles >= 3 && b.end != super::COPR,
            "{} bundles, ended by {}",
            b.bundles,
            b.end
        );
        assert_eq!(
            calls(&b),
            1,
            "the block from the move before it calls the coprocessor once"
        );
        let b = block(0x1002).unwrap();
        assert_eq!((b.pc, calls(&b)), (0x1002, 1), "a block at the copr() bundle");
    }

    /// A soft-dual packet of the extensions (`ADD dbl(Xmem)` and the 24-bit store on the Ymem: one encoding, both
    /// members at its pc) is one operation in the block: the first member computes, the second stores.
    #[cfg(feature = "copr")]
    #[test]
    fn a_soft_dual_copr_packet_is_one_operation_in_the_block() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{Encoded, encode_bits};
        use ngfxe_isa_c55x::operand::dual_indirect;
        use ngfxe_isa_c55x::soft_dual;
        use ngfxe_xlat::ir::Inst;

        let enc =
            |bits: &str, fields: &[(u8, u32)]| -> Encoded { encode_bits(bits, fields, false, None, &[]).unwrap() };
        let mov = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
        let mut c = Vec::new();
        c.extend_from_slice(enc(mov, &[(b'K', 0x9000), (b'D', 10)]).bytes()); // MOV #9000h, AR2: 0x1000-0x1004
        c.extend_from_slice(enc(mov, &[(b'K', 0xA400), (b'D', 11)]).bytes()); // MOV #0A400h, AR3: 0x1004-0x1008
        // ADD dbl(*AR2), AC0, AC1 :: dbl(*AR3) = AC2, copr(): from 0x1008
        let add = enc("11101101 MMMMMMMM ssdd000x", &[(b's', 0), (b'd', 1)]);
        let store = enc("11101011 MMMMMMMM kkss00kk", &[(b'k', 5), (b's', 2)]);
        let x = dual_indirect(2, 0) as u8;
        let y = dual_indirect(3, 0) as u8;
        let p = soft_dual::encode_memory(&add, &store, x, y).unwrap();
        c.extend_from_slice(p.bytes());
        c.extend_from_slice(enc(mov, &[(b'K', 3), (b'D', 12)]).bytes()); // MOV #3, AR4
        c.extend_from_slice(enc("0100101E 0LLLLLLL", &[(b'L', 0x7E)]).bytes()); // B to itself
        let block = |at: u32| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(at);
            let snap = *core.regs();
            let opts = super::FrontOptions {
                copr: true,
                ..super::FrontOptions::default()
            };
            super::translate(opts, &snap, |pc| Some(core.decode_at(&mut bus, pc)))
        };
        let count = |b: &super::Block, f: &dyn Fn(&Inst) -> bool| {
            let mut n = 0;
            for x in &b.func.body {
                x.walk(&mut |y| n += usize::from(f(y)));
            }
            n
        };
        let b = block(0x1000).unwrap();
        assert!(
            b.bundles >= 4 && b.end != super::COPR,
            "{} bundles, ended by {}",
            b.bundles,
            b.end
        );
        assert_eq!(
            count(&b, &|y| matches!(y, Inst::Copr { .. })),
            1,
            "the block from the moves before it calls the coprocessor once"
        );
        let b = block(0x1008).unwrap();
        assert_eq!(
            (b.pc, count(&b, &|y| matches!(y, Inst::Copr { .. }))),
            (0x1008, 1),
            "a block at the packet"
        );
    }

    /// A soft-dual member whose pointer reaches an MMR at the block's entry (a loop reading an accumulator's word through
    /// a pointer that does not move) reads the register, the pointer taken at its entry value and checked there; a
    /// pointer into the RAM keeps the guarded fast path.
    #[test]
    fn a_soft_dual_member_reads_an_mmr_through_a_pointer_known_at_entry() {
        use crate::field::{C55xFields as _, Field};
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{Encoded, encode_bits};
        use ngfxe_isa_c55x::operand::dual_indirect;
        use ngfxe_isa_c55x::soft_dual;

        let enc =
            |bits: &str, fields: &[(u8, u32)]| -> Encoded { encode_bits(bits, fields, false, None, &[]).unwrap() };
        // MOV *AR0 << T1, AC0 :: MOV AR4, *AR2+ at 0x1000
        let load = enc("11011101 MMMMMMMM xrddtt11", &[(b't', 1), (b'd', 0)]);
        let store = enc("1100SSSS MMMMMMMM", &[(b'S', 12)]); // not-a-model-name: an opcode bit pattern
        let p = soft_dual::encode_memory(&load, &store, dual_indirect(0, 0) as u8, dual_indirect(2, 1) as u8).unwrap();
        let mut c = Vec::new();
        c.extend_from_slice(p.bytes());
        c.extend_from_slice(enc("0011110E kkkkDDDD", &[(b'k', 3), (b'D', 12)]).bytes()); // MOV #3, AR4
        c.extend_from_slice(enc("0100101E 0LLLLLLL", &[(b'L', 0x7E)]).bytes()); // B to itself
        let block = |ar0: u16| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(0x1000);
            core.regs_mut().ar[0] = ar0;
            core.regs_mut().ar[2] = 0x1200;
            let snap = *core.regs();
            super::translate(super::FrontOptions::default(), &snap, |pc| {
                Some(core.decode_at(&mut bus, pc))
            })
        };
        // AR0 at AC2's low word: the register read, AR0 checked at the entry
        let b = block(0x0024).unwrap();
        assert!(b.bundles >= 2, "{} bundles, ended by {}", b.bundles, b.end);
        assert!(
            b.checks.contains(&(Field::AR[0], 0x24)),
            "AR0 taken at its entry value: {:?}",
            b.checks
        );
        // AR0 into the RAM: no check, the fast path's guard as before
        let b = block(0x1100).unwrap();
        assert!(b.bundles >= 2, "{} bundles, ended by {}", b.bundles, b.end);
        assert!(
            !b.checks.iter().any(|(f, _)| *f == Field::AR[0]),
            "no check of AR0: {:?}",
            b.checks
        );
    }

    /// `RPTCC` is the block's: a block from the bundle before runs through the conditional repeat and on past it, the
    /// repeated bundle a loop in its code whose iterations each test the condition first.
    #[test]
    fn a_conditional_repeat_is_the_blocks() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{Encoded, encode_bits};

        let enc =
            |bits: &str, fields: &[(u8, u32)]| -> Encoded { encode_bits(bits, fields, false, None, &[]).unwrap() };
        let mut c = Vec::new();
        c.extend_from_slice(enc("0011110E kkkkDDDD", &[(b'k', 9), (b'D', 12)]).bytes()); // MOV #9, AR4: 0x1000
        // RPTCC #20, AR4 != #0: 0x1002
        c.extend_from_slice(enc("0000000E xCCCCCCC kkkkkkkk", &[(b'k', 20), (b'C', 0x1C)]).bytes());
        c.extend_from_slice(enc("0100001E kkkkDDDD", &[(b'k', 1), (b'D', 12)]).bytes()); // SUB #1, AR4: 0x1005
        c.extend_from_slice(enc("0011110E kkkkDDDD", &[(b'k', 3), (b'D', 13)]).bytes()); // MOV #3, AR5: 0x1007
        c.extend_from_slice(enc("0100101E 0LLLLLLL", &[(b'L', 0x7E)]).bytes()); // B to itself
        let mut bus = BareBus::new();
        bus.map_ram("ram", 0, 0x2_0000);
        bus.load(0x1000, &c);
        let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
        core.force_pc(0x1000);
        let snap = *core.regs();
        let b = super::translate(super::FrontOptions::default(), &snap, |pc| {
            Some(core.decode_at(&mut bus, pc))
        })
        .unwrap();
        assert!(
            b.bundles >= 4,
            "the block runs through RPTCC: {} bundles, ended by {}",
            b.bundles,
            b.end
        );
    }

    /// An exit that left a block repeat's context known with none running holds the addresses determined (as none).
    #[test]
    fn no_block_repeat_fixes_its_addresses() {
        let mut known: [Option<i64>; 21] = [None; 21];
        known[8] = Some(0x00);
        let mut fixed = [0u64; 21];
        fixed[8] = u64::MAX;
        let (k, m) = Key::partial(&known, &fixed);
        assert_eq!(k.words()[2] & m.words()[2], 0);
        assert_eq!(m.words()[2], 0xFFFF_FFFF_FFFF);
    }

    /// **A waited end taken in the block** (`BusRules::WAITS_IN_CODE`): after a first bundle whose port read may
    /// wait, two ends at the next bundle, one where the bus wants the core back (no chain point: the dispatcher asks
    /// the bus) and one after the waits are counted (a chain point); without the option, one end and no chain point.
    #[test]
    fn a_waited_end_taken_in_the_block_chains_but_where_the_bus_wants_the_core_back() {
        use alloc::vec::Vec;
        use ngfxe_cpu_c55x::{BareBus, Config, Lead3};
        use ngfxe_isa_c55x::encode::{encode, row_of};
        use ngfxe_xlat::build::ExitKind;

        fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
            let row = row_of(bits).unwrap();
            out.extend_from_slice(encode(row, fields, false, ext, &[]).unwrap().bytes());
        }
        let mut c = Vec::new();
        asm(&mut c, "1010DDDD MMMMMMMM", &[(b'D', 0), (b'M', 0x51)], Some(0x0010)); // MOV *port(#10h), AC0: 0x1000
        asm(&mut c, "0100000E kkkkDDDD", &[(b'k', 1), (b'D', 1)], None); // ADD #1, AC1: 0x1004
        asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x78)], None); // B to 0x1000: 0x1006
        for in_code in [false, true] {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &c);
            let mut core: Lead3<BareBus> = Lead3::new(Config::lead3());
            core.force_pc(0x1000);
            let snap = *core.regs();
            let opts = super::FrontOptions {
                io: super::IoMode::FirstBundle,
                unit: super::Unit::Cycles,
                bus: if in_code {
                    super::BusRules::WAITS_IN_CODE
                } else {
                    super::BusRules::NONE
                },
                ..super::FrontOptions::default()
            };
            let b = super::translate(opts, &snap, |pc| Some(core.decode_at(&mut bus, pc))).unwrap();
            let waited: Vec<u16> = (0..b.exits.len() as u16)
                .filter(|&i| {
                    b.exits[usize::from(i)].kind == ExitKind::End && b.exits[usize::from(i)].pc == Some(0x1004)
                })
                .collect();
            let chained = waited.iter().filter(|i| b.func.chains.contains(i)).count();
            assert_eq!(
                (waited.len(), chained),
                (1 + usize::from(in_code), usize::from(in_code)),
                "waits in the block {in_code}: the ends after the port read, and those that are chain points"
            );
        }
    }
}
