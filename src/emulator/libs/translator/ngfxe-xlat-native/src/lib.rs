// SPDX-License-Identifier: MPL-2.0

//! **The translator's desktop executor**: the engine's IR compiled with Cranelift into the process at run time. Blocks
//! run under the guest's dispatcher (the C55x's, the ARM's) like every other executor's.
//!
//! ```text
//! the IR (ngfxe_xlat::ir::Func)
//!       │  lower: one Cranelift function a block (fields at their offsets, the guest's memory through its lowering)
//!       ▼
//! jit: compiled into the process (cranelift-jit), its port accesses calling back into Rust through trampolines
//!       ▼
//! a function pointer: extern "C" fn(regs, mem, frame, cb) -> exit site (with chaining, the chain point too)
//! ```
//!
//! | Module | Holds |
//! |---|---|
//! | `lower` | the lowering: what a block's code may touch, by construction |
//! | `jit` | [`Native`]: the module the blocks are compiled into, the call, the trampolines (`unsafe`, listed in `repo-policy.toml`) |
//! | `arena` | [`CodeArena`]: where the blocks' code lies — in shared chunks, sealed (the default) or packed (`unsafe`, listed) |
//! | `host` | how new code reaches the processor's other cores, asked before the first block (`unsafe`, listed) |
//!
//! **A host that refuses** the translator its code is known at once: [`Native::new`] makes one small function and runs
//! it, and gives the host's reason where that fails. A block refused later is the interpreter's
//! ([`Stats::failed`]).
//!
//! **Exact**: a block's code has the IR's own semantics (`ngfxe_xlat::ir::fold_bin`, `fold_un`; the safe executor's
//! masks). The lockstep tests hold it to the interpreter: the recorded worlds block by block with the write log
//! ([`NativeOptions::log_writes`], `tests/tests/xlat_lockstep.rs`), the synthetic differential and the machine's runs.
//!
//! **Safe by construction**: a block's code touches only its fields, the guest's memory through its lowering, the
//! frame's tables and the trampolines, and nothing in the IR (a translator's bug included) can make it touch anything
//! else; the argument is `lower`'s, and `jit`'s for the call. The code arena (`arena`) and the question to the host
//! (`host`) are the crate's other `unsafe`, each with its own argument.
//!
//! Native targets only (Cranelift's code generator and executable memory); no host access but that memory, no global
//! state.

mod arena;
mod host;
mod jit;
mod lower;

pub use arena::CodeArena;
pub use jit::{Code, Native, Stats};

/// How the executor compiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeOptions {
    /// Every data word a block writes is also reported to the run's write log (`ngfxe_xlat::exec::Ctx::writes`, for the
    /// lockstep), at a call a store; the machine's blocks make none.
    pub log_writes: bool,
    /// Cranelift's optimisation level: `"none"`, `"speed"` or `"speed_and_size"`.
    pub opt_level: &'static str,
    /// Cranelift's register allocator: `"backtracking"` (its default: better code) or `"single_pass"` (quicker to
    /// compile, more spills and moves).
    pub regalloc: &'static str,
    /// The fields a block caches and writes back live in their homes (the register file, the frame) rather than in
    /// variables (`lower`'s `homes`): smaller code, quicker to compile.
    pub fields_in_memory: bool,
    /// Blocks chained: at a chain point (`ngfxe_xlat::ir::Func::chains`) the run follows the link the dispatcher
    /// set (`Executor::set_link`) and calls the successor's code without the dispatcher. A run of linked blocks returns
    /// only at a side exit, a block with I/O, the budget's end, a failed check or an unset link. Only with
    /// [`NativeOptions::fields_in_memory`] (the counters go on from block to block in the frame).
    pub chain: bool,
    /// Compiler threads ([`crate::Native::background`]): blocks are made and compiled on this many threads, each
    /// with its own module. [`default_threads`] by default.
    pub threads: u8,
    /// The hot count (`Caps::hot`): a block is made after this many meetings, or at the machine's count (`None`).
    /// [`HOT`] by default.
    pub hot: Option<u32>,
    /// The code arena ([`CodeArena`]): the blocks' code placed one after another in large chunks shared by the
    /// executor's compilers, sealed (each page made executable once, a block's pages its own: no page writable and
    /// executable at once) or packed (writable and executable), rather than each block at a page's start in
    /// `cranelift-jit`'s memory (the arena runs the calls 6-9 % faster). x86-64 only; elsewhere, or where the host
    /// refuses such memory, `cranelift-jit`'s own memory. **Sealed by default**: W^X at no measured cost against
    /// packed.
    pub arena: CodeArena,
    /// The arena's chunks on huge pages (with [`CodeArena::Packed`] alone: the sealed arena protects page by page,
    /// and a huge page is not split): on Linux each chunk 2 MiB-aligned and advised to the kernel's transparent huge
    /// pages (`madvise`); nothing elsewhere (Windows' large pages need a privilege accounts lack by default). On by
    /// default: the AMR call ran ~6 % faster on Linux than with the packed arena alone.
    pub huge: bool,
}

/// The desktop executor's hot count ([`NativeOptions::hot`]): a block is made after 1,024 meetings (measured faster
/// than 512 or 4,096). The browser's executor uses the machine's count, also 1,024.
pub const HOT: u32 = 1024;

/// Compiler threads by default ([`NativeOptions::threads`]): two where the host runs four or more threads at once,
/// else one (two ran the calls' starts ~12-15 % faster, but slower on two cores alone). The machine's state does not
/// depend on when or where a block's compile finishes (`tests/tests/xlat_schedules.rs`).
#[must_use]
pub fn default_threads() -> u8 {
    match std::thread::available_parallelism() {
        Ok(n) if n.get() >= 4 => 2,
        _ => 1,
    }
}

impl Default for NativeOptions {
    fn default() -> NativeOptions {
        NativeOptions {
            log_writes: false,
            opt_level: "speed",
            regalloc: "backtracking",
            fields_in_memory: true,
            chain: true,
            threads: default_threads(),
            hot: Some(HOT),
            arena: CodeArena::Sealed,
            huge: true,
        }
    }
}
