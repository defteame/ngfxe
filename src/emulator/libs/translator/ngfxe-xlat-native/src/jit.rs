// SPDX-License-Identifier: MPL-2.0

//! **The module and the call** (with `arena`, this crate's `unsafe`, listed in `repo-policy.toml`): the blocks compiled
//! into the process by `cranelift-jit`, the call of a block's code, and the trampolines through which its port accesses
//! and its write log reach Rust.
//!
//! **Why the call is sound**: a block's code was built from the IR by [`crate::lower::build`] for the signature
//! `extern "C" fn(regs, mem, frame, cb) -> i64` and touches only the register file and the frame at their fields'
//! offsets, the run's memory as the guest's layout bounds it (`mem` holds the `Mem::bytes` the run asserts), the
//! frame's attribute table and fetch mirror, and the trampolines with `cb` (the argument in `crate::lower`'s head; the
//! guest's layout is checked when the first block is compiled). The run passes exactly those: the guest's `&mut Regs`,
//! the memory's slice, `&mut Frame` and a `Cb` on its stack, all alive and exclusively borrowed for the call. A
//! trampoline turns `cb` back into that `Cb`, which the run holds through a `&mut Cb` for the whole call and never
//! aliases (the code calls trampolines one at a time, on the same thread). The module's code lives as long as the
//! [`Native`] that compiled it, on its thread or on the compiler's thread ([`Native::background`]: the module moves
//! there whole and stays until the executor is dropped). Every [`Code`] is used only by that executor's
//! [`Executor::run`], through the pointer the compile handed back (sent over a channel once the code is complete and
//! executable).
//!
//! **Blocks chained** ([`NativeOptions::chain`]): an exit at a chain point carries the point
//! ([`ngfxe_xlat::exec::abi::chain_exit`]), and the run follows the link the executor holds for it ([`HeldLink`], set
//! by [`Native::set_link`] between runs): when it holds, the frame is updated as the dispatcher would and the
//! successor's code called next with the same four pointers. A link names only a block whose code has come back, so
//! every call is of code this module compiled for the signature, and the argument above holds for each.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: a block compiled into the process called as a function, its trampolines' context, the module Send, a prefetch hint

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{AbiParam, InstBuilder, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITMemoryProvider, JITModule};
use cranelift_module::{FuncId, Linkage, Module, ModuleError, ModuleResult};

use core::marker::PhantomData;

use ngfxe_xlat::exec::abi::{Cb, chain_point};
use ngfxe_xlat::exec::{Caps, Ctx, Executor, HeldLink, Job, Left, Link, LinkHead, Lookup, Made, MadeBack};
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::guest::{Block as _, Guest};
use ngfxe_xlat::ir::{Func, Inst};

use crate::NativeOptions;
use crate::arena::Arena;
use crate::host::{self, Barrier};
use crate::lower::{Imports, build};

/// A compiled block's code: the function the module holds.
type BlockFn = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut u8) -> i64;

/// A block as the executor's run reads it: sixteen bytes (four a cache line), so a call's hottest loads lie
/// together; its links and their heads are in the executor's flat arrays, from its base.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// Its code's address (0: not compiled yet).
    code: usize,
    /// Its chain points' first link in [`Native::links`] and [`Native::heads`] (one a way of each chain point, each the
    /// link as held with its successor's index; none held: generation 0).
    base: u32,
    /// The chain point its run left at last, plus one (0: none): the heads its next run's return reads are
    /// prefetched before its call ([`prefetch`]), so the block's own run hides the miss (a hop's read of its link's
    /// head is the run loop's hottest line).
    hint: u16,
    /// Its budget's counter (`Func::unit`).
    unit: u8,
}

const _: () = assert!(size_of::<Slot>() <= 16);

/// A compiled block ([`Native`]'s): its index among the executor's blocks, whose code the executor holds (valid while
/// it lives; none yet while the compiler's thread has not made it, [`Executor::ready`]).
#[derive(Clone, Copy, Debug)]
pub struct Code(u32);

/// What the executor did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Blocks compiled.
    pub blocks: u64,
    /// The machine code's bytes.
    pub code_bytes: u64,
    /// The IR instructions lowered.
    pub ir: u64,
    /// Time compiling, by the caller's clock (0 without one: [`Native::set_clock`]).
    pub compile: Duration,
    /// Links set in the blocks' code.
    pub links: u64,
    /// Blocks whose code the host refused (its memory, or its pages made executable): never ready, their bundles the
    /// interpreter's.
    pub failed: u64,
}

/// A port read ([`Cb::port_read`]).
extern "C" fn xl_port_read<G: Guest>(cb: *mut u8, port: i64, at: i64) -> i64 {
    // SAFETY: `cb` is the `Cb` the run passed the block, exclusively borrowed by it for the call (this module's head)
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.port_read(port, at)
}

/// A read outside the fast path ([`Cb::far_read`]).
extern "C" fn xl_far_read<G: Guest>(cb: *mut u8, word: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.far_read(word, at)
}

/// Two units read outside the fast path in one access ([`Cb::far_read2`]).
extern "C" fn xl_far_read2<G: Guest>(cb: *mut u8, word: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.far_read2(word, at)
}

/// A port write ([`Cb::port_write`]).
extern "C" fn xl_port_write<G: Guest>(cb: *mut u8, port: i64, value: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.port_write(port, value, at)
}

/// A fetch's own misses filled ([`Cb::fill`]).
extern "C" fn xl_fill<G: Guest>(cb: *mut u8, frame: *mut u8, lo: i64, hi: i64) -> i64 {
    // SAFETY: as `xl_port_read` for `cb`; `frame` is the frame the run passed the block (the same pointer, exclusively
    // borrowed for the call, which the block does not touch while it waits on this call)
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.fill(frame, lo, hi)
}

/// A write outside the fast path ([`Cb::far_write`]).
extern "C" fn xl_far_write<G: Guest>(cb: *mut u8, frame: *mut u8, word: i64, value: i64, at: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.far_write(frame, word, value, at)
}

/// A question to the guest's model ([`Cb::ask`]).
extern "C" fn xl_ask<G: Guest>(cb: *mut u8, frame: *mut u8, a: i64, b: i64, what: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.ask(frame, a, b, what)
}

/// A bundle's waits taken in the block ([`Cb::waits`]).
extern "C" fn xl_waits<G: Guest>(cb: *mut u8, frame: *mut u8) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.waits(frame)
}

/// The machine's step crossed inside a block ([`Cb::cross`]) — called past the frame's edge (the block's code checks the
/// edge itself first).
extern "C" fn xl_cross<G: Guest>(cb: *mut u8, frame: *mut u8, now: i64, cycles: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.cross(frame, now, cycles)
}

/// A coprocessor's operation ([`Cb::copr`]).
#[cfg(feature = "copr")]
extern "C" fn xl_copr<G: Guest>(cb: *mut u8, frame: *mut u8, op: i64, a: i64, b: i64, c: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.copr(frame, op, a, b, c)
}

/// A unit the block wrote, to the run's write log ([`Cb::log_write`]).
extern "C" fn xl_log_write<G: Guest>(cb: *mut u8, word: i64) {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.log_write(word as u32);
}

/// The module the blocks are compiled into, and what compiling one needs.
struct Compiler<G: Guest> {
    module: Box<JITModule>,
    ctx: Box<Context>,
    fctx: Box<FunctionBuilderContext>,
    read: FuncId,
    write: FuncId,
    far: FuncId,
    far2: FuncId,
    waits: FuncId,
    far_write: FuncId,
    ask: FuncId,
    log: FuncId,
    fill: FuncId,
    cross: FuncId,
    #[cfg(feature = "copr")]
    copr: FuncId,
    opts: NativeOptions,
    n: u32,
    clock: Option<fn() -> Duration>,
    /// The last block's listing, when asked for ([`Native::listing`]).
    listing: Option<String>,
    disasm: bool,
    guest: PhantomData<G>,
}

// SAFETY: the module's code and data are reached only through `&mut self` (compiling) and through the code pointers
// it hands out, which only the executor's `run(&mut self, ..)` calls: the compiler is used by one thread at a time —
// the executor's, or the compiler's thread it moves to whole — as `Send` requires; nothing is shared.
unsafe impl<G: Guest> Send for Compiler<G> {}

/// One block compiled.
struct Done {
    /// Its index.
    i: u32,
    /// Its code's address (0: the host refused its code, [`Compiler::function`]).
    p: usize,
    /// Its machine code's bytes.
    bytes: u64,
    /// Its IR's size.
    ir: u64,
    /// The time it took.
    took: Duration,
}

impl<G: Guest> Compiler<G> {
    /// A compiler with `opts`' settings, its code placed in `memory` when there is one (an arena's), else in
    /// `cranelift-jit`'s own.
    fn new(opts: NativeOptions, memory: Option<Box<dyn JITMemoryProvider + Send>>) -> Result<Compiler<G>, String> {
        let mut flags = settings::builder();
        for (k, v) in [
            ("opt_level", opts.opt_level),
            ("regalloc_algorithm", opts.regalloc),
            ("enable_verifier", "false"),
            ("use_colocated_libcalls", "false"),
            ("is_pic", "false"),
        ] {
            flags.set(k, v).map_err(|e| format!("{k}={v}: {e}"))?;
        }
        let isa = cranelift_native::builder()
            .map_err(|e| format!("no native ISA: {e}"))?
            .finish(settings::Flags::new(flags))
            .map_err(|e| format!("the ISA: {e}"))?;
        let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
        builder.symbol("xl_port_read", xl_port_read::<G> as *const u8);
        builder.symbol("xl_port_write", xl_port_write::<G> as *const u8);
        builder.symbol("xl_far_read", xl_far_read::<G> as *const u8);
        builder.symbol("xl_far_read2", xl_far_read2::<G> as *const u8);
        builder.symbol("xl_waits", xl_waits::<G> as *const u8);
        builder.symbol("xl_far_write", xl_far_write::<G> as *const u8);
        builder.symbol("xl_ask", xl_ask::<G> as *const u8);
        builder.symbol("xl_log_write", xl_log_write::<G> as *const u8);
        builder.symbol("xl_fill", xl_fill::<G> as *const u8);
        builder.symbol("xl_cross", xl_cross::<G> as *const u8);
        #[cfg(feature = "copr")]
        builder.symbol("xl_copr", xl_copr::<G> as *const u8);
        if let Some(m) = memory {
            builder.memory_provider(m);
        }
        let mut module = Box::new(JITModule::new(builder));
        let ptr = types::I64;
        let sig = |n: usize, ret: bool, m: &JITModule| {
            let mut s = m.make_signature();
            s.params.extend((0..n).map(|_| AbiParam::new(ptr)));
            if ret {
                s.returns.push(AbiParam::new(ptr));
            }
            s
        };
        let (rs, ws, ls) = (sig(3, true, &module), sig(4, true, &module), sig(2, false, &module));
        let wt = sig(2, true, &module);
        let fw = sig(5, true, &module);
        let decl = |m: &mut JITModule, name: &str, s| {
            m.declare_function(name, Linkage::Import, s)
                .map_err(|e| format!("{name}: {e}"))
        };
        let read = decl(&mut module, "xl_port_read", &rs)?;
        let far = decl(&mut module, "xl_far_read", &rs)?;
        let far2 = decl(&mut module, "xl_far_read2", &rs)?;
        let waits = decl(&mut module, "xl_waits", &wt)?;
        let far_write = decl(&mut module, "xl_far_write", &fw)?;
        let ask = decl(&mut module, "xl_ask", &fw)?;
        let write = decl(&mut module, "xl_port_write", &ws)?;
        let log = decl(&mut module, "xl_log_write", &ls)?;
        let fill = decl(&mut module, "xl_fill", &ws)?;
        let cross = decl(&mut module, "xl_cross", &ws)?;
        #[cfg(feature = "copr")]
        let copr = {
            let cs = sig(6, true, &module);
            decl(&mut module, "xl_copr", &cs)?
        };
        let ctx = Box::new(module.make_context());
        Ok(Compiler {
            module,
            ctx,
            fctx: Box::new(FunctionBuilderContext::new()),
            read,
            write,
            far,
            far2,
            waits,
            far_write,
            ask,
            log,
            fill,
            cross,
            #[cfg(feature = "copr")]
            copr,
            opts,
            n: 0,
            clock: None,
            listing: None,
            disasm: false,
            guest: PhantomData,
        })
    }

    /// Compiles `f` as block `i`: what [`Done`] says (no code where the host refused it its memory).
    ///
    /// # Panics
    /// As [`Compiler::function`].
    fn compile(&mut self, i: u32, f: &Func) -> Done {
        let t0 = self.clock.map(|c| c());
        let (p, bytes) = self.function(f).unwrap_or((0, 0));
        let took = match (self.clock, t0) {
            (Some(c), Some(t0)) => c().saturating_sub(t0),
            _ => Duration::ZERO,
        };
        Done {
            i,
            p,
            bytes,
            ir: f.size() as u64,
            took,
        }
    }

    /// `f` compiled as one block function: its code's address and its bytes.
    ///
    /// # Errors
    /// The host refused the code: its memory, or its pages made executable.
    ///
    /// # Panics
    /// On any other Cranelift error: a bug in the lowering (the IR is well formed by the builder's construction).
    fn function(&mut self, f: &Func) -> Result<(usize, u64), Box<ModuleError>> {
        self.module.clear_context(&mut self.ctx);
        self.ctx.set_disasm(self.disasm);
        let ptr = types::I64;
        let sig = &mut self.ctx.func.signature;
        sig.params.extend((0..4).map(|_| AbiParam::new(ptr)));
        sig.returns.push(AbiParam::new(ptr));
        let imports = Imports {
            read: self.module.declare_func_in_func(self.read, &mut self.ctx.func),
            write: self.module.declare_func_in_func(self.write, &mut self.ctx.func),
            far: self.module.declare_func_in_func(self.far, &mut self.ctx.func),
            far2: holds(f, |y| matches!(y, Inst::FarRead2 { .. }))
                .then(|| self.module.declare_func_in_func(self.far2, &mut self.ctx.func)),
            waits: holds(f, |y| matches!(y, Inst::Waits { .. }))
                .then(|| self.module.declare_func_in_func(self.waits, &mut self.ctx.func)),
            far_write: holds(f, |y| matches!(y, Inst::FarWrite { .. }))
                .then(|| self.module.declare_func_in_func(self.far_write, &mut self.ctx.func)),
            ask: holds(f, |y| matches!(y, Inst::Ask { .. }))
                .then(|| self.module.declare_func_in_func(self.ask, &mut self.ctx.func)),
            log: self.module.declare_func_in_func(self.log, &mut self.ctx.func),
            fill: self.module.declare_func_in_func(self.fill, &mut self.ctx.func),
            cross: self.module.declare_func_in_func(self.cross, &mut self.ctx.func),
            #[cfg(feature = "copr")]
            copr: holds(f, |y| matches!(y, Inst::Copr { .. }))
                .then(|| self.module.declare_func_in_func(self.copr, &mut self.ctx.func)),
            chain: chains(self.opts),
        };
        let fc = self.module.isa().frontend_config();
        build::<G>(&mut self.ctx.func, &mut self.fctx, f, imports, self.opts, fc);
        self.place()
    }

    /// The function in the context compiled and made executable: its code's address and its bytes.
    ///
    /// # Errors
    /// As [`Compiler::function`].
    ///
    /// # Panics
    /// As [`Compiler::function`].
    fn place(&mut self) -> Result<(usize, u64), Box<ModuleError>> {
        let name = format!("b{}", self.n);
        self.n += 1;
        let id = self
            .module
            .declare_function(&name, Linkage::Local, &self.ctx.func.signature)
            .expect("a block's declaration");
        host_only(
            self.module.define_function(id, &mut self.ctx),
            "a block's code (the lowering's IR is well formed)",
        )?;
        let mut bytes = 0;
        if let Some(c) = self.ctx.compiled_code() {
            bytes = c.code_buffer().len() as u64;
            if let Some(v) = &c.vcode {
                self.listing = Some(v.clone());
            }
        }
        self.module.clear_context(&mut self.ctx);
        // written already: what fails from here on is the host's refusal, whatever kind the module calls it
        self.module.finalize_definitions().map_err(Box::new)?;
        let p = self.module.get_finalized_function(id);
        Ok((p as usize, bytes))
    }

    /// Makes one function as every block is made, and runs it: whether this host lets the process run code it wrote. So
    /// a host that does not is known before the first block, and its reason said.
    ///
    /// # Errors
    /// The host's reason.
    fn try_out(&mut self) -> Result<(), String> {
        const SAYS: i64 = 0x1234_5678;
        self.module.clear_context(&mut self.ctx);
        self.ctx.func.signature.returns.push(AbiParam::new(types::I64));
        let mut b = FunctionBuilder::new(&mut self.ctx.func, &mut self.fctx);
        let entry = b.create_block();
        b.switch_to_block(entry);
        b.seal_block(entry);
        let v = b.ins().iconst(types::I64, SAYS);
        b.ins().return_(&[v]);
        b.finalize(self.module.isa().frontend_config());
        let (p, _) = self
            .place()
            .map_err(|e| format!("this system refused the translator its code: {e}"))?;
        // SAFETY: `p` is the address of the function just compiled for this very signature, executable, in a module
        // alive while `self` is; it reads and writes no memory
        let f = unsafe { core::mem::transmute::<usize, extern "C" fn() -> i64>(p) };
        match f() {
            SAYS => Ok(()),
            _ => Err(String::from("this system runs other code than the translator wrote")),
        }
    }
}

/// Whether block `f` holds an instruction `is` picks (a coprocessor's operation, a long far read, a bundle's waits, a
/// far write): only such a block declares the call.
fn holds(f: &Func, is: fn(&Inst) -> bool) -> bool {
    let mut found = false;
    for x in f.prologue.iter().chain(&f.body).chain(&f.epilogue) {
        x.walk(&mut |y| found |= is(y));
    }
    found
}

/// `r` where only the host may fail: its memory refused ([`ModuleError::Allocation`]) handed on, any other error — a
/// bug in the lowering — a panic naming `what`.
fn host_only<T>(r: ModuleResult<T>, what: &str) -> Result<T, Box<ModuleError>> {
    match r {
        Err(e @ ModuleError::Allocation { .. }) => Err(Box::new(e)),
        r => Ok(r.expect(what)),
    }
}

/// What the compiler's thread is asked to do ([`Native::background`]).
enum Work<G: Guest> {
    /// Compile a block's code, as block `i`.
    Compile(u32, Func),
    /// Make a block from copies, its code compiled next ([`Executor::make_away`]).
    Make(u64, Job<G::Block>),
}

/// What the compiler's thread sends back.
enum Back<G: Guest> {
    /// A block compiled.
    Compiled(Done),
    /// A block's making, under its id: what it came to, and the block's code compiled when it is one (its index given on
    /// the executor's thread, [`Executor::made`]).
    Made(u64, Made<G::Block>, Option<Done>),
}

/// Where the blocks are compiled.
enum Mode<G: Guest> {
    /// On the executor's thread, as each is asked for.
    Here(Box<Compiler<G>>),
    /// On the compiler's thread ([`Native::background`]): the work sent, what it did received.
    Away {
        jobs: Sender<Work<G>>,
        done: Receiver<Back<G>>,
    },
}

/// The desktop executor for guest `G`: blocks compiled by Cranelift into one in-process module, on the executor's
/// thread or on compiler threads ([`Native::background`]); each block's code is a function pointer it keeps
/// ([`Code`]).
pub struct Native<G: Guest> {
    mode: Mode<G>,
    /// Each block's slot: its code, its links' base ([`Slot`]).
    slots: Vec<Slot>,
    /// Every block's links, a block's from its slot's base (one array).
    links: Vec<HeldLink>,
    /// Their heads (`exec::LinkHead`): all a hop reads of nearly every link, a chain point's ways side by side; the
    /// link itself is read only for what its head cannot hold.
    heads: Vec<LinkHead>,
    opts: NativeOptions,
    /// The counts.
    pub stats: Stats,
    /// Blocks asked for and not compiled yet (on the compiler's thread), makings included.
    pub pending: u64,
    /// Makings back from the compiler's thread, not handed to the dispatcher yet ([`Executor::made`]).
    made_q: Vec<(u64, Made<G::Block>, Option<Done>)>,
    /// Blocks made on the compiler's thread.
    pub made_away: u64,
    /// The code arena its compilers use ([`NativeOptions::arena`]), if any.
    arena: Option<Arena>,
    /// How new code reaches the processor's other cores here.
    barrier: Barrier,
    /// The compiler's threads are gone while the executor lives (one panicked): no block comes any more.
    ended: bool,
}

impl<G: Guest> Native<G> {
    /// An executor compiling as `mode` has it.
    fn with_mode(mode: Mode<G>, opts: NativeOptions, arena: Option<Arena>, barrier: Barrier) -> Native<G> {
        Native {
            arena,
            barrier,
            ended: false,
            mode,
            slots: Vec::new(),
            links: Vec::new(),
            heads: Vec::new(),
            opts,
            stats: Stats::default(),
            pending: 0,
            made_q: Vec::new(),
            made_away: 0,
        }
    }

    /// An executor for this host's instruction set, compiling on the caller's thread.
    ///
    /// # Errors
    /// The host has no Cranelift backend, the backend refuses the settings, or the host does not let this process run
    /// code it wrote (a small function is made and run first).
    pub fn new(opts: NativeOptions) -> Result<Native<G>, String> {
        let barrier = host::barrier()?;
        let arena = arena(opts);
        let mut c = Box::new(Compiler::new(opts, arena.as_ref().map(Arena::provider))?);
        c.try_out()?;
        Ok(Native::with_mode(Mode::Here(c), opts, arena, barrier))
    }

    /// An executor that compiles on threads `spawn` starts (the host's; this crate starts none). The module moves
    /// there; a block runs once its code has come back ([`Executor::ready`]), and the interpreter runs its bundles
    /// meanwhile. `clock` times the compiles, if given.
    ///
    /// # Errors
    /// As [`Native::new`].
    pub fn background(
        opts: NativeOptions,
        clock: Option<fn() -> Duration>,
        spawn: &dyn Fn(Box<dyn FnOnce() + Send>),
    ) -> Result<Native<G>, String> {
        let barrier = host::barrier()?;
        let (jobs, rx) = channel::<Work<G>>();
        let (tx, done) = channel::<Back<G>>();
        // the threads take the work in turn (`NativeOptions::threads`), each into a module of its own
        let rx = Arc::new(Mutex::new(rx));
        // one arena for every thread's module
        let arena = arena(opts);
        for t in 0..opts.threads.max(1) {
            let mut c = Box::new(Compiler::<G>::new(opts, arena.as_ref().map(Arena::provider))?);
            // the first alone, before any thread is started: what the host lets one do it lets all
            if t == 0 {
                c.try_out()?;
            }
            c.clock = clock;
            let (rx, tx) = (Arc::clone(&rx), tx.clone());
            spawn(Box::new(move || {
                // until the executor is dropped (its sender with it): the module, and every block's code, live here
                loop {
                    let w = match rx.lock() {
                        Ok(r) => r.recv(),
                        Err(_) => break,
                    };
                    let Ok(w) = w else { break };
                    let back = match w {
                        Work::Compile(i, f) => Back::Compiled(c.compile(i, &f)),
                        // a block made from copies: nothing of the machine's reached here
                        Work::Make(id, job) => {
                            let made = job();
                            let d = match &made {
                                Made::Block(b, _) => Some(c.compile(u32::MAX, b.func())),
                                _ => None,
                            };
                            Back::Made(id, made, d)
                        }
                    };
                    if tx.send(back).is_err() {
                        break;
                    }
                }
                drop(c);
            }));
        }
        Ok(Native::with_mode(Mode::Away { jobs, done }, opts, arena, barrier))
    }

    /// Sets the clock that times compiles made here (the host's; this crate reads none).
    pub fn set_clock(&mut self, now: fn() -> Duration) {
        if let Mode::Here(c) = &mut self.mode {
            c.clock = Some(now);
        }
    }

    /// The options.
    #[must_use]
    pub const fn options(&self) -> NativeOptions {
        self.opts
    }

    /// `f`'s code as Cranelift lowers it (its instructions before register allocation are not kept): the machine code's
    /// listing — a diagnostic of the lowering (the block is compiled into the module like any other); empty for an
    /// executor compiling on its own thread.
    pub fn listing(&mut self, f: &Func) -> String {
        let i = self.index(f);
        let Mode::Here(c) = &mut self.mode else {
            return String::new();
        };
        c.disasm = true;
        let d = c.compile(i, f);
        c.disasm = false;
        let l = c.listing.take().unwrap_or_default();
        self.done(d);
        l
    }

    /// The next block's index, `f`'s chain points' links made (none set).
    fn index(&mut self, f: &Func) -> u32 {
        let n = if chains(self.opts) { f.chains.len() * WAYS } else { 0 };
        let base = u32::try_from(self.links.len()).unwrap_or(u32::MAX);
        self.links.resize(self.links.len() + n, HeldLink::default());
        self.heads.resize(self.heads.len() + n, LinkHead::default());
        self.slots.push(Slot {
            code: 0,
            base,
            hint: 0,
            unit: f.unit,
        });
        u32::try_from(self.slots.len() - 1).unwrap_or(u32::MAX)
    }

    /// Keeps a compiled block's code and counts it. A block the host refused memory is counted as a failure and is
    /// never ready ([`Executor::ready`]), so the interpreter runs its bundles.
    fn done(&mut self, d: Done) {
        if d.p == 0 {
            self.stats.failed += 1;
            return;
        }
        if let Some(s) = self.slots.get_mut(d.i as usize) {
            s.code = d.p;
        }
        self.stats.blocks += 1;
        self.stats.code_bytes += d.bytes;
        self.stats.ir += d.ir;
        self.stats.compile += d.took;
    }

    /// `f` compiled, here or on the compiler's thread.
    fn compile_here_or_away(&mut self, f: &Func) -> Code {
        let i = self.index(f);
        match &mut self.mode {
            Mode::Here(c) => {
                let d = c.compile(i, f);
                self.done(d);
            }
            Mode::Away { jobs, .. } => {
                // a compiler's thread gone (it panicked) leaves the block never ready: the interpreter runs it
                if jobs.send(Work::Compile(i, f.clone())).is_ok() {
                    self.pending += 1;
                }
            }
        }
        Code(i)
    }

    /// `job` sent to the compiler's thread: made there from its copies, its block's code compiled next.
    fn make_there(&mut self, id: u64, job: Job<G::Block>) -> bool {
        let Mode::Away { jobs, .. } = &self.mode else {
            return false;
        };
        // a compiler's thread gone (it panicked): the dispatcher makes the block itself
        if jobs.send(Work::Make(id, job)).is_err() {
            return false;
        }
        self.pending += 1;
        true
    }

    /// The run loop's lookup ([`Lookup`]), answered only with a block whose code is here.
    #[inline]
    fn look(
        &self,
        left: Left,
        site: u16,
        lookup: Option<&dyn Lookup<G>>,
        regs: &mut G::Regs,
        frame: &mut Frame<G::Part>,
    ) -> Option<usize> {
        let slots = &self.slots;
        let h = lookup?.next(left, site, regs, frame, &mut |h| {
            h.checked_sub(1)
                .and_then(|i| slots.get(usize::try_from(i).ok()?))
                .is_some_and(|s| s.code != 0)
        })?;
        usize::try_from(h - 1).ok()
    }

    /// What the compiler's thread has sent back since: the blocks compiled kept, the makings held for the dispatcher.
    fn receive(&mut self) {
        let mut got = Vec::new();
        let mut ended = false;
        if let Mode::Away { done, .. } = &self.mode {
            loop {
                match done.try_recv() {
                    Ok(d) => got.push(d),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            }
        }
        for b in got {
            self.back(b);
        }
        // the threads gone: what was asked of them never comes, and nothing waits for it
        if ended {
            self.ended = true;
            self.pending = 0;
        }
    }

    /// One answer of the compiler's thread taken in.
    fn back(&mut self, b: Back<G>) {
        self.pending = self.pending.saturating_sub(1);
        match b {
            Back::Compiled(d) => self.done(d),
            Back::Made(id, m, d) => self.made_q.push((id, m, d)),
        }
    }
}

impl<G: Guest> Executor<G> for Native<G> {
    type Code = Code;

    /// Resume points (`lower`'s `br_table` on the frame's entry); not the clean-up's width rules (slower under
    /// Cranelift, `ngfxe_xlat::opt`); links followed in the code, two a chain point ([`NativeOptions::chain`]); its own
    /// hot count ([`NativeOptions::hot`]); blocks made on the compiler's thread when it has one
    /// ([`Native::background`]).
    fn caps(&self) -> Caps {
        Caps {
            resumes: true,
            widths: false,
            chains: chains(self.opts),
            link_ways: WAYS as u8,
            hot: self.opts.hot,
            makes_away: matches!(self.mode, Mode::Away { .. }),
            ..Caps::PLAIN
        }
    }

    fn compile(&mut self, f: &Func) -> Code {
        self.compile_here_or_away(f)
    }

    /// Whether `code` has come back from the compiler's thread (always, compiling here).
    fn ready(&mut self, code: &Code) -> bool {
        if self.slots.get(code.0 as usize).is_some_and(|s| s.code != 0) {
            return true;
        }
        self.receive();
        self.slots.get(code.0 as usize).is_some_and(|s| s.code != 0)
    }

    /// Runs `code` over `ctx`.
    ///
    /// # Panics
    /// When the memory's slice is shorter than the guest's fast path's (`Mem::bytes`: the C55x's internal RAM whole), a
    /// write log is asked of code compiled without one ([`NativeOptions::log_writes`]), or the code is not compiled yet
    /// (the dispatcher asks [`Executor::ready`] first).
    fn run(&mut self, code: &Code, ctx: &mut Ctx<'_, G>) -> u16 {
        assert!(ctx.mem.len() >= G::MEM.bytes(), "the memory whole");
        assert!(
            ctx.writes.is_none() || self.opts.log_writes,
            "a write log of code compiled without one"
        );
        let mut i = code.0 as usize;
        assert!(
            self.slots.get(i).is_some_and(|s| s.code != 0),
            "a block run before its code was made"
        );
        let mut cb = Cb::<G> {
            ports: &mut *ctx.ports,
            writes: ctx.writes.as_deref_mut(),
        };
        let mem = ctx.mem.as_mut_ptr();
        loop {
            let regs = core::ptr::from_mut(&mut *ctx.regs).cast::<u8>();
            let frame = core::ptr::from_mut(&mut *ctx.frame).cast::<u8>();
            let cbp = core::ptr::from_mut(&mut cb).cast::<u8>();
            let Some(&s) = self.slots.get(i) else {
                return 0;
            };
            // the heads of the chain point this block left at last, asked for before its call: the block's own run
            // hides the line's miss its return would meet
            if s.hint != 0
                && let Some(h) = self.heads.get(s.base as usize + (usize::from(s.hint) - 1) * WAYS)
            {
                prefetch(h);
                prefetch(&h.compares);
            }
            // SAFETY: `s.code` is the address of a function the compiler made from `build`'s code for this very signature,
            // finalized (executable) before it was handed back, in a module alive while this executor is (this module's
            // head); a link names only a block whose code is there
            let f = unsafe { core::mem::transmute::<usize, BlockFn>(s.code) };
            // SAFETY: as argued in this module's head, the code was compiled from the IR for this signature and touches
            // only what these four exclusively borrowed, live pointers give it -- the register file, the memory's
            // `Mem::bytes` (asserted above), the frame, and the trampolines' context
            let r = unsafe { f(regs, mem, frame, cbp) };
            // a chain point: the first of its links that holds, the successor's code called next (two a point)
            let (site, point) = chain_point(r);
            if point == 0 {
                match self.look(Left::Aside, site, ctx.lookup, ctx.regs, ctx.frame) {
                    Some(to) => i = to,
                    None => return site,
                }
                continue;
            }
            if usize::from(s.hint) != point
                && let Some(t) = self.slots.get_mut(i)
            {
                t.hint = u16::try_from(point).unwrap_or(0);
            }
            let ways = WAYS;
            let unit = s.unit;
            let at = s.base as usize + (point - 1) * ways;
            // the ways set at this generation (the run loop's lookup only where every one is)
            let mut set = 0;
            // the heads together: a hop reads its link's head, the link only for what the head cannot hold
            let mut taken = None;
            for (k, h) in self.heads.get(at..at + ways).into_iter().flatten().enumerate() {
                if h.generation != ctx.frame.head.link_gen {
                    continue;
                }
                set += 1;
                let Some(l) = self.links.get(at + k) else { continue };
                // it holds -- or, past the step's edge into a block that reaches the I/O space, it holds once the step
                // is crossed here, as the dispatcher would between runs
                if !h.follows::<G>(l, ctx.regs, ctx.frame, &mut *cb.ports, unit) {
                    continue;
                }
                h.enter(&mut ctx.frame.head);
                taken = Some(h.to as usize);
                break;
            }
            let left = if set == ways { Left::Linked } else { Left::Free };
            match taken.or_else(|| self.look(left, site, ctx.lookup, ctx.regs, ctx.frame)) {
                Some(to) => i = to,
                None => return site,
            }
        }
    }

    /// A block's index plus one (the run loop's lookup's handle).
    fn handle(&self, code: &Code) -> u64 {
        u64::from(code.0) + 1
    }

    /// `job` sent to the compiler's thread: made there from its copies, its block's code compiled next.
    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        self.make_there(id, job)
    }

    /// The makings back: a block's code kept as the next block's (its index given here), its id and what it came to
    /// handed on.
    fn made(&mut self, out: &mut Vec<MadeBack<G::Block, Code>>) {
        self.receive();
        let q = core::mem::take(&mut self.made_q);
        for (id, m, d) in q {
            let code = match (&m, d) {
                (Made::Block(b, _), Some(d)) => {
                    let i = self.index(b.func());
                    self.done(Done { i, ..d });
                    self.made_away += 1;
                    Some(Code(i))
                }
                _ => None,
            };
            out.push((id, m, code));
        }
    }

    /// The blocks asked for and not compiled yet on the compiler's threads, makings included.
    fn in_flight(&self) -> usize {
        usize::try_from(self.pending).unwrap_or(usize::MAX)
    }

    /// Waits up to `budget_us` for the compiler's threads to send one back (a bounded wait on their channel, no clock
    /// read here), then takes in every one they have sent.
    fn settle(&mut self, budget_us: u64) -> usize {
        if self.pending != 0
            && budget_us != 0
            && let Mode::Away { done, .. } = &self.mode
            && let Ok(b) = done.recv_timeout(Duration::from_micros(budget_us))
        {
            self.back(b);
        }
        self.receive();
        self.in_flight()
    }

    /// Sets way `way` of block `code`'s chain point `point` to follow `link` (a successor whose code is ready), or none.
    fn set_link(&mut self, code: &Code, point: usize, way: usize, link: Option<Link<'_, Code>>) {
        let ways = WAYS;
        if way >= ways {
            return;
        }
        let held = link.and_then(|l| {
            self.slots
                .get(l.to.0 as usize)
                .is_some_and(|s| s.code != 0)
                .then(|| HeldLink {
                    to: l.to.0,
                    ..HeldLink::of(&l)
                })
        });
        if held.is_some() {
            self.stats.links += 1;
        }
        let held = held.unwrap_or_default();
        if let Some(s) = self.slots.get(code.0 as usize) {
            let at = s.base as usize + point * ways + way;
            if let Some(h) = self.heads.get_mut(at) {
                *h = LinkHead::of::<G>(&held);
            }
            if let Some(slot) = self.links.get_mut(at) {
                *slot = held;
            }
        }
    }

    /// The blocks compiled, their machine code, the compile time (when a clock was given), those still compiling.
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = &self.stats;
        let away = match self.mode {
            Mode::Here(_) => String::new(),
            Mode::Away { .. } => format!(
                " on the compiler's thread ({} not back yet; {} made there)",
                self.pending, self.made_away
            ),
        };
        writeln!(
            out,
            "xlat      native: {} block(s) compiled from {} IR instruction(s), {} byte(s) of machine code, {:.3} s \
             compiling{away}; {} link(s) set in the code",
            s.blocks,
            s.ir,
            s.code_bytes,
            s.compile.as_secs_f64(),
            s.links
        )?;
        if s.failed != 0 {
            writeln!(
                out,
                "xlat      native: {} block(s) whose code the host refused (their bundles interpreted)",
                s.failed
            )?;
        }
        if self.ended {
            writeln!(
                out,
                "xlat      native: the compiler's threads have ended: no block is made any more"
            )?;
        }
        if let Some(how) = self.barrier.words() {
            writeln!(out, "xlat      native: {how}")?;
        }
        if let Some(a) = &self.arena {
            let p = a.placed();
            writeln!(
                out,
                "xlat      native: the code arena: {} block(s), {} byte(s) in {} chunk(s) of {} KiB \
                 ({} advised to huge pages), {} byte(s) of alignment, {} refused",
                p.blocks,
                p.bytes,
                p.chunks,
                crate::arena::CHUNK >> 10,
                p.huge,
                p.padding,
                p.refused
            )?;
        }
        Ok(())
    }
}

/// Prefetches the cache line of `p` (the heads a block's run will read): a hint that reads nothing, a no-op on a host
/// without one.
#[inline(always)]
fn prefetch<T>(p: &T) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch only hints the caches -- it reads nothing the program sees and cannot fault -- of a live
    // reference's address; SSE, its instruction set, is the x86-64 baseline
    unsafe {
        core::arch::x86_64::_mm_prefetch::<{ core::arch::x86_64::_MM_HINT_T0 }>(core::ptr::from_ref(p).cast::<i8>());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

/// The code arena `opts` asks for ([`NativeOptions::arena`]): none when not asked, or where the host has none to give
/// (the blocks then in `cranelift-jit`'s own memory).
fn arena(opts: NativeOptions) -> Option<Arena> {
    Arena::new(opts.arena, opts.huge)
}

/// Whether blocks compiled under `opts` follow links in their code: chaining asked for, the fields in their homes (the
/// counters go on in the frame from block to block).
const fn chains(opts: NativeOptions) -> bool {
    opts.chain && opts.fields_in_memory
}

/// The links a chain point holds ([`Caps::link_ways`]), with [`NativeOptions::chain`].
const WAYS: usize = 2;

#[cfg(test)]
mod toy {
    use ngfxe_xlat_testkit::toy::{Toy, check};

    use super::Native;
    use crate::NativeOptions;

    /// The proof's desktop leg: the ARM-shaped toy guest — memory through a soft TLB read inline, a precise fault
    /// mid-block, blocks keyed by physical address over a flush, a DMA's invalidation, interrupts at block ends, both
    /// byte orders — through the toy's run loop and this executor's code, equal to its interpreter at every event;
    /// links followed in the code.
    #[test]
    fn the_toy_guest_runs_exactly_on_the_desktop_executor() {
        let Ok(e) = Native::<Toy>::new(NativeOptions::default()) else {
            return;
        };
        let c = check(e).expect("the toy guest exact on the desktop executor");
        assert!(c.stats.hops > 0, "{c:?}");
    }

    /// The same on the executor's every option that changes the code or where it lies: without the fields in their homes
    /// (no links), the packed code arena, `cranelift-jit`'s own memory.
    #[test]
    fn the_toy_guest_runs_exactly_on_every_lowering() {
        for opts in [
            NativeOptions {
                fields_in_memory: false,
                ..NativeOptions::default()
            },
            NativeOptions {
                arena: crate::CodeArena::Packed,
                ..NativeOptions::default()
            },
            NativeOptions {
                arena: crate::CodeArena::Off,
                ..NativeOptions::default()
            },
        ] {
            let Ok(e) = Native::<Toy>::new(opts) else { return };
            check(e).expect("the toy guest exact");
        }
    }
}

#[cfg(test)]
mod refused {
    use std::io;
    use std::time::Duration;

    use cranelift_jit::{BranchProtection, JITMemoryKind, JITMemoryProvider, SystemMemoryProvider};
    use cranelift_module::{ModuleError, ModuleResult};
    use ngfxe_xlat::exec::Executor;
    use ngfxe_xlat::ir::Func;
    use ngfxe_xlat_testkit::toy::{Toy, check_back};

    use super::{Code, Compiler, Done, Mode, Native, host_only};
    use crate::NativeOptions;
    use crate::host::Barrier;

    /// `cranelift-jit`'s own memory on a host that does not make its pages executable at the times `no` picks, counted
    /// from 1.
    struct Refusing {
        of: SystemMemoryProvider,
        no: fn(u32) -> bool,
        at: u32,
    }

    impl JITMemoryProvider for Refusing {
        fn allocate(&mut self, size: usize, align: u64, kind: JITMemoryKind) -> io::Result<*mut u8> {
            self.of.allocate(size, align, kind)
        }

        unsafe fn free_memory(&mut self) {
            // SAFETY: the caller's, the provider's own contract
            unsafe { self.of.free_memory() };
        }

        fn finalize(&mut self, branch_protection: BranchProtection) -> ModuleResult<()> {
            self.at += 1;
            if (self.no)(self.at) {
                return Err(ModuleError::Backend(io::Error::other("no executable pages").into()));
            }
            self.of.finalize(branch_protection)
        }
    }

    fn compiler(no: fn(u32) -> bool) -> Compiler<Toy> {
        let of = SystemMemoryProvider::new();
        Compiler::new(NativeOptions::default(), Some(Box::new(Refusing { of, no, at: 0 }))).expect("a compiler")
    }

    /// A host that never lets code run is known before the first block, with its reason.
    #[test]
    fn a_host_that_refuses_from_the_start_is_known_at_once() {
        let said = compiler(|_| true).try_out().unwrap_err();
        assert!(
            said.contains("refused the translator") && said.contains("no executable pages"),
            "{said}"
        );
    }

    /// One that refuses later on, once or for good: the machine goes on exactly, those blocks interpreted.
    #[test]
    fn a_host_that_refuses_later_on_leaves_the_blocks_to_the_interpreter() {
        for (no, for_good) in [((|n| n == 3 || n == 10) as fn(u32) -> bool, false), (|n| n > 12, true)] {
            let mut c = compiler(no);
            c.try_out().unwrap();
            let opts = NativeOptions::default();
            let e = Native::with_mode(Mode::Here(Box::new(c)), opts, None, Barrier::None);
            let (_, e) = check_back(e).expect("the toy guest exact");
            assert!(e.stats.failed == 2 || for_good && e.stats.failed > 2, "{:?}", e.stats);
        }
    }

    /// A block whose code the host refused its memory stays the interpreter's: the refusal handed on (any other
    /// error is the lowering's bug, a panic), the block never ready, the failure counted and reported.
    #[test]
    fn a_block_the_host_refused_is_never_ready() {
        let refused = ModuleError::Allocation {
            err: io::Error::other("no executable memory"),
        };
        assert!(host_only::<()>(Err(refused), "a block's code").is_err());
        assert_eq!(host_only(Ok(7), "a block's code").ok(), Some(7));
        let Ok(mut e) = Native::<Toy>::new(NativeOptions::default()) else {
            return;
        };
        let i = e.index(&Func::default());
        e.done(Done {
            i,
            p: 0,
            bytes: 0,
            ir: 0,
            took: Duration::ZERO,
        });
        assert!(!e.ready(&Code(i)));
        assert_eq!((e.stats.blocks, e.stats.failed), (0, 1));
        let mut report = String::new();
        e.report(&mut report).unwrap();
        assert!(report.contains("1 block(s) whose code the host refused"), "{report}");
    }
}
