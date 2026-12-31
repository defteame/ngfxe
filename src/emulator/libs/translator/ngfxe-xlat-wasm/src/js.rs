// SPDX-License-Identifier: MPL-2.0

//! **The browser's half** (wasm32-unknown-unknown only): [`JsHost`], the [`Host`] of a wasm-bindgen module (the web
//! core's LLE module, or a measurement harness built the same way). The engine compiles a generated module
//! (`new WebAssembly.Module`) and instantiates it against **this module's memory and function table** (v86's pattern:
//! the blocks work on the core's registers and the DSP's memory in place), its blocks put into the table the host grew
//! for them. A block is called through the table (`call_indirect`) like a function pointer of this module, and its
//! trampolines reach the run's ports.
//!
//! **Why `unsafe`** (listed in `repo-policy.toml` `[unsafe]`): a table index is turned into a function pointer and
//! called, and the trampolines turn the context pointer a block hands back into the run's `Cb`. Sound because (1) every
//! index called is one [`JsHost::instantiate`] (or [`JsHost::place`]) filled with a function of the block type
//! `(i32, i32, i32, i32, i32) -> i64` (a mismatch would trap in the engine, not run; an entry past a group's blocks
//! runs its first; one emptied, [`Host::release`], is no block's any more, and no link's cell names it); (2) a block writes only within the three
//! regions it is handed — the register file and the frame at their fields' offsets, the guest's memory at an address
//! its lowering masks inside the `Mem::bytes` the call checks the slice holds (`crate::lower`'s ABI: a window's unit,
//! the C55x's internal RAM's 128 KiB; a soft TLB's unit) — which are live, exclusive borrows for the call, and besides
//! them only reads: its links' cells (`crate::lower::Cell` — boxed slices the executor owns for as long as it enters
//! their block, not borrowed during the call) and four bytes at a register's offset in the register file for a link's
//! check; a link it follows is a tail call of its own function, or by the jump ([`JsHost::with_jumps`]) of another one of
//! point (1) at the index in the cell, over the same three regions; (3) the context pointer is
//! a `Cb` on this call's stack, alive until the block returns, and the trampolines are called only by the block, during
//! the call.
//!
//! **The maker on a second worker** (`crate::maker_hook`, the global scope's `ngfxeXlatMaker`): when the worker's
//! script has started one, the host offers it to the executor ([`Host::maker`]) and hands it its makings on a channel
//! of its own (its guest's tag, [`Guest::TAG`], beside a number the hook gives no other host); without one, blocks are
//! made in this worker.
//!
//! **Warming**: an engine compiles a generated function at its first call, on the thread that calls it, so the first
//! entry into a module's functions held the phone's run up (a regroup's module of 60 to 80 functions of about 96 KB:
//! 0.35 s of the 8310's call in Chrome). Where the hook warms modules, [`Host::submit`] hands each module's bytes to a
//! maker, which compiles them, calls each function once with [`crate::lower::WARM_ENTRY`] (back at once, touching
//! nothing) over stand-in imports, and sends the compiled `WebAssembly.Module` back; [`Host::poll`] places it
//! ([`JsHost::place`]), and the engine, which keeps one compiled module for a page's workers, runs here the code
//! compiled there. Point (1) above holds: the module is the one these bytes make, compiled by the engine.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: a generated block called through the table, its trampolines' context

use alloc::vec::Vec;
use core::marker::PhantomData;

use js_sys::{Function, Object, Reflect, Uint8Array, WebAssembly};
use ngfxe_xlat::exec::Ctx;
use ngfxe_xlat::exec::abi::Cb;
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::guest::Guest;
use wasm_bindgen::{JsCast, JsValue};

use crate::exec::{Host, Submit, jumps_in};
use crate::lower::{IMPORT_MODULE, IMPORTED_FUNCS, JUMP_FUNC, TABLE, export_name, jumper};
use crate::maker_hook::MakerHook;

/// A module whose one function calls itself by a tail call: an engine without them (Safari before 18.2, Chrome before
/// 112, Firefox before 121) does not validate it.
const TAIL_CALL: [u8; 26] = [
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // the header
    0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // the type: () -> ()
    0x03, 0x02, 0x01, 0x00, // one function of it
    0x0a, 0x06, 0x01, 0x04, 0x00, 0x12, 0x00, 0x0b, // its body: return_call 0
];

/// A generated function as this module calls it: `(regs, mem, frame, cb, entry) -> exit site`.
type BlockFn = extern "C" fn(*mut u8, *mut u8, *mut u8, *mut u8, u32) -> i64;

/// `port_read(cb, port, at)` ([`Cb::port_read`]).
extern "C" fn xl_port_read<G: Guest>(cb: *mut u8, port: i64, at: i64) -> i64 {
    // SAFETY: `cb` is the `Cb` the running block was called with (`JsHost::call`), alive and not otherwise borrowed
    // for the call; only that block calls this, during it
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.port_read(port, at)
}

/// `port_write(cb, port, value, at)` ([`Cb::port_write`]).
extern "C" fn xl_port_write<G: Guest>(cb: *mut u8, port: i64, value: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.port_write(port, value, at)
}

/// `far_read(cb, word, at)` ([`Cb::far_read`]).
extern "C" fn xl_far_read<G: Guest>(cb: *mut u8, word: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.far_read(word, at)
}

/// `far_read2(cb, word, at)` ([`Cb::far_read2`]).
extern "C" fn xl_far_read2<G: Guest>(cb: *mut u8, word: i64, at: i64) -> i64 {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.far_read2(word, at)
}

/// `far_write(cb, frame, word, value, at)` ([`Cb::far_write`]).
extern "C" fn xl_far_write<G: Guest>(cb: *mut u8, frame: *mut u8, word: i64, value: i64, at: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.far_write(frame, word, value, at)
}

/// `ask(cb, frame, a, b, what)` ([`Cb::ask`]).
extern "C" fn xl_ask<G: Guest>(cb: *mut u8, frame: *mut u8, a: i64, b: i64, what: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.ask(frame, a, b, what)
}

/// `waits(cb, frame)` ([`Cb::waits`]).
extern "C" fn xl_waits<G: Guest>(cb: *mut u8, frame: *mut u8) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.waits(frame)
}

/// `fill(cb, frame, lo, end)` ([`Cb::fill`]).
extern "C" fn xl_fill<G: Guest>(cb: *mut u8, frame: *mut u8, lo: i64, hi: i64) -> i64 {
    // SAFETY: as `xl_port_read` for `cb`; `frame` is the frame the running block was called with (`JsHost::call`: the
    // same pointer, exclusively borrowed for the call), which the block does not touch while it waits on this call
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.fill(frame, lo, hi)
}

/// `cross(cb, frame, now, cycles)` ([`Cb::cross`]): called past the frame's edge.
extern "C" fn xl_cross<G: Guest>(cb: *mut u8, frame: *mut u8, now: i64, cycles: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.cross(frame, now, cycles)
}

/// `copr(cb, frame, op, a, b, c)` ([`Cb::copr`]).
#[cfg(feature = "copr")]
extern "C" fn xl_copr<G: Guest>(cb: *mut u8, frame: *mut u8, op: i64, a: i64, b: i64, c: i64) -> i64 {
    // SAFETY: as `xl_fill`
    let (cb, frame) = unsafe { (&mut *cb.cast::<Cb<'_, '_, G>>(), &mut *frame.cast::<Frame<G::Part>>()) };
    cb.copr(frame, op, a, b, c)
}

/// `log_write(cb, word)` ([`Cb::log_write`]).
extern "C" fn xl_log_write<G: Guest>(cb: *mut u8, word: i32) {
    // SAFETY: as `xl_port_read`
    let cb = unsafe { &mut *cb.cast::<Cb<'_, '_, G>>() };
    cb.log_write(word as u32);
}

/// The [`Host`] of a wasm-bindgen module in a browser's worker (or Node, Bun): this module's memory and table, for guest
/// `G`'s blocks (its trampolines the guest's).
pub struct JsHost<G: Guest> {
    table: WebAssembly::Table,
    /// The imports: the namespace `x` with the memory and the trampolines.
    imports: Object,
    /// `performance.now`, when the global scope has it.
    now: Option<(JsValue, Function)>,
    /// Whether the engine has tail calls ([`TAIL_CALL`]).
    tail_calls: bool,
    /// Whether the jump into another function is among the imports ([`JsHost::with_jumps`]).
    jumps: bool,
    /// The table's ranges this host filled: emptied when it goes, so the engine can free their modules (a table entry
    /// keeps its instance alive).
    filled: Vec<(u32, u32)>,
    /// The maker on a second worker, when the worker's script started one, and this host's channel on it.
    maker: Option<MakerHook>,
    /// The modules handed to the maker to be warmed ([`Host::submit`]): each one's ticket, bytes (compiled here after
    /// all where the maker sends no module back) and count of functions.
    warming: Vec<(u32, Vec<u8>, u32)>,
    /// The last ticket given.
    ticket: u32,
    guest: PhantomData<G>,
}

impl<G: Guest> Drop for JsHost<G> {
    fn drop(&mut self) {
        // the makings still with the maker answered to no one: its channel closed
        if let Some(m) = &self.maker {
            m.close();
        }
        self.empty(self.filled.iter().flat_map(|&(base, n)| base..base + n));
    }
}

impl<G: Guest> JsHost<G> {
    /// Empties the table's entries `which`.
    fn empty(&self, which: impl Iterator<Item = u32>) {
        let Ok(set) = Reflect::get(&self.table, &"set".into()).and_then(JsCast::dyn_into::<Function>) else {
            return;
        };
        for i in which {
            let _ = set.call2(&self.table, &JsValue::from(i), &JsValue::NULL);
        }
    }

    /// The host of this module: its memory and function table, the trampolines found in the table.
    ///
    /// # Errors
    /// What the engine refused (no table exported, a table that cannot grow, a trampoline not in it).
    pub fn new() -> Result<JsHost<G>, JsValue> {
        let table: WebAssembly::Table = wasm_bindgen::function_table().dyn_into()?;
        // a table that cannot grow (linked without `--growable-table`) would refuse every module, leaving each block to
        // the safe executor, slower than the interpreter: no host, and the machine interprets
        table.grow(1)?;
        let x = Object::new();
        Reflect::set(&x, &"m".into(), &wasm_bindgen::memory())?;
        // on wasm32 a function pointer is its index in the function table
        let fns: [usize; 6] = [
            xl_port_read::<G> as extern "C" fn(*mut u8, i64, i64) -> i64 as usize,
            xl_port_write::<G> as extern "C" fn(*mut u8, i64, i64, i64) -> i64 as usize,
            xl_far_read::<G> as extern "C" fn(*mut u8, i64, i64) -> i64 as usize,
            xl_log_write::<G> as extern "C" fn(*mut u8, i32) as usize,
            xl_fill::<G> as extern "C" fn(*mut u8, *mut u8, i64, i64) -> i64 as usize,
            xl_cross::<G> as extern "C" fn(*mut u8, *mut u8, i64, i64) -> i64 as usize,
        ];
        for (name, f) in IMPORTED_FUNCS.iter().zip(fns) {
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &(*name).into(), &func)?;
        }
        // the coprocessor's call, which only a module whose blocks call it imports (the engine ignores an import a
        // module does not declare)
        #[cfg(feature = "copr")]
        {
            let f = xl_copr::<G> as extern "C" fn(*mut u8, *mut u8, i64, i64, i64, i64) -> i64 as usize;
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &crate::lower::COPR_FUNC.into(), &func)?;
        }
        // the long far read's, which only a module whose blocks call it imports
        {
            let f = xl_far_read2::<G> as extern "C" fn(*mut u8, i64, i64) -> i64 as usize;
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &crate::lower::FAR_READ2_FUNC.into(), &func)?;
        }
        // a bundle's waits', which only a module whose blocks take them imports
        {
            let f = xl_waits::<G> as extern "C" fn(*mut u8, *mut u8) -> i64 as usize;
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &crate::lower::WAITS_FUNC.into(), &func)?;
        }
        // a far write's, which only a module whose blocks write outside the fast path imports
        {
            let f = xl_far_write::<G> as extern "C" fn(*mut u8, *mut u8, i64, i64, i64) -> i64 as usize;
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &crate::lower::FAR_WRITE_FUNC.into(), &func)?;
        }
        // the model's, which only a module whose blocks ask it imports
        {
            let f = xl_ask::<G> as extern "C" fn(*mut u8, *mut u8, i64, i64, i64) -> i64 as usize;
            let func: JsValue = table.get(f as u32)?.into();
            Reflect::set(&x, &crate::lower::ASK_FUNC.into(), &func)?;
        }
        let imports = Object::new();
        Reflect::set(&imports, &IMPORT_MODULE.into(), &x)?;
        let now = Reflect::get(&js_sys::global(), &"performance".into())
            .ok()
            .filter(|p| p.is_object())
            .and_then(|p| {
                let f = Reflect::get(&p, &"now".into()).ok()?.dyn_into::<Function>().ok()?;
                Some((p, f))
            });
        Ok(JsHost {
            table,
            imports,
            now,
            tail_calls: WebAssembly::validate(&Uint8Array::from(&TAIL_CALL[..])).unwrap_or(false),
            jumps: false,
            filled: Vec::new(),
            maker: MakerHook::find(G::TAG.id),
            warming: Vec::new(),
            ticket: 0,
            guest: PhantomData,
        })
    }

    /// This host with the jump into another function among its imports ([`jumper`]), for an executor that follows links
    /// there ([`crate::exec::WasmOptions::through`]). As it was in the browsers that go without it ([`jumps_in`]), and
    /// where the engine refuses the jump's module (one without tail calls does): the executor's run follows those links
    /// then.
    #[must_use]
    pub fn with_jumps(mut self) -> JsHost<G> {
        self.jumps = self.tail_calls && jumps_in(&user_agent()) && self.import_jump().is_ok();
        self
    }

    /// Adds the jump to the imports. Its module is made over this module's table once and its function kept as the
    /// table's property, so every host has the same: V8 up to 12.9 keeps a copy of the table for each module that
    /// imports it.
    fn import_jump(&self) -> Result<(), JsValue> {
        let name = JsValue::from(JUMP_FUNC);
        let mut jump = Reflect::get(&self.table, &name)?;
        if jump.is_undefined() {
            let x = Object::new();
            Reflect::set(&x, &TABLE.into(), &self.table)?;
            let imports = Object::new();
            Reflect::set(&imports, &IMPORT_MODULE.into(), &x)?;
            let module = WebAssembly::Module::new(&Uint8Array::from(&jumper()[..]))?;
            jump = Reflect::get(&WebAssembly::Instance::new(&module, &imports)?.exports(), &name)?;
            Reflect::set(&self.table, &name, &jump)?;
        }
        Reflect::set(&Reflect::get(&self.imports, &IMPORT_MODULE.into())?, &name, &jump)?;
        Ok(())
    }

    /// The imports a generated module takes (`x`) — what a compile worker's module is instantiated with in this
    /// worker ([`JsHost::place`]).
    #[must_use]
    pub fn imports(&self) -> &Object {
        &self.imports
    }

    /// Instantiates a compiled module of `n` blocks (one a compile worker made, `WebAssembly.Module` transferred here)
    /// at a fresh base of the table: that base.
    ///
    /// # Errors
    /// What the engine refused.
    pub fn place(&mut self, module: &WebAssembly::Module, n: u32) -> Result<u32, JsValue> {
        let instance = WebAssembly::Instance::new(module, &self.imports)?;
        let exports = instance.exports();
        let base = self.table.grow(n)?;
        self.filled.push((base, n));
        for i in 0..n {
            let f: Function = Reflect::get(&exports, &export_name(i).into())?.dyn_into()?;
            self.table.set(base + i, &f)?;
        }
        Ok(base)
    }
}

/// The browser's user agent as this worker's global scope gives it; empty where it names none.
fn user_agent() -> alloc::string::String {
    Reflect::get(&js_sys::global(), &"navigator".into())
        .and_then(|n| Reflect::get(&n, &"userAgent".into()))
        .ok()
        .and_then(|a| a.as_string())
        .unwrap_or_default()
}

impl<G: Guest> Host<G> for JsHost<G> {
    fn instantiate(&mut self, module: &[u8], n: u32) -> Result<u32, &'static str> {
        let t0 = self.now();
        let bytes = Uint8Array::from(module);
        let m = WebAssembly::Module::new(&bytes).map_err(|_| "the engine refused a generated module")?;
        let r = self
            .place(&m, n)
            .map_err(|_| "the engine did not instantiate a generated module");
        // the engine's compile and instantiation on this thread, told the makers' hook for the host's timeline
        if let Some(m) = &self.maker {
            m.compiled((self.now() - t0) * 1_000.0);
        }
        r
    }

    /// To the maker to be warmed where it warms modules: it compiles the module, calls each function once with the
    /// warming entry ([`crate::lower::WARM_ENTRY`]), and sends the compiled module back, so the engine has compiled
    /// every function before this worker first enters one (it compiles a function at its first call, on the thread
    /// that calls it: the phone's, here). Else, or where the maker does not take it, compiled now.
    fn submit(&mut self, module: Vec<u8>, n: u32) -> Submit {
        let Some(m) = self.maker.as_ref().filter(|m| m.warms()) else {
            return Submit::Done(self.instantiate(&module, n));
        };
        self.ticket = self.ticket.wrapping_add(1);
        let ticket = self.ticket;
        if !m.warm(ticket, &module) {
            return Submit::Done(self.instantiate(&module, n));
        }
        self.warming.push((ticket, module, n));
        Submit::Later(ticket)
    }

    /// A module the maker warmed, placed in the table; one it sent back without a module (it could not compile or warm
    /// it, or stopped) compiled here.
    fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
        let (ticket, module) = self.maker.as_ref()?.warmed()?;
        let i = self.warming.iter().position(|w| w.0 == ticket)?;
        let (_, bytes, n) = self.warming.swap_remove(i);
        let r = match module {
            Some(compiled) => {
                let t0 = self.now();
                let r = self
                    .place(&compiled, n)
                    .map_err(|_| "the engine did not instantiate a generated module");
                if let Some(m) = &self.maker {
                    m.compiled((self.now() - t0) * 1_000.0);
                }
                r
            }
            None => self.instantiate(&bytes, n),
        };
        Some((ticket, r))
    }

    /// Its entry emptied: the engine frees a module when no entry holds a function of it.
    fn release(&mut self, index: u32) {
        self.empty(core::iter::once(index));
    }

    fn call(&mut self, index: u32, entry: u32, ctx: &mut Ctx<'_, G>) -> i64 {
        // a block addresses the guest's memory as its layout bounds it (point (2) of the module's safety argument):
        // never hand one a shorter slice; site 0, "not this variant", leaves the bundles to the interpreter
        if ctx.mem.len() < G::MEM.bytes() {
            return 0;
        }
        let mut cb = Cb::<G> {
            ports: &mut *ctx.ports,
            writes: ctx.writes.as_deref_mut(),
        };
        // SAFETY: on wasm32 a function pointer is its table index, and `index` is one `instantiate` or `place` filled
        // with a generated block of exactly this type (point (1) of the module's safety argument); the block writes
        // only within the register file, the frame and the guest's memory it is handed here, exclusive borrows alive
        // for the call (2); `cb` lives on this stack until it returns (3)
        let f: BlockFn = unsafe { core::mem::transmute::<usize, BlockFn>(index as usize) };
        f(
            core::ptr::from_mut(ctx.regs).cast::<u8>(),
            ctx.mem.as_mut_ptr(),
            core::ptr::from_mut(ctx.frame).cast::<u8>(),
            core::ptr::from_mut(&mut cb).cast::<u8>(),
            entry,
        )
    }

    fn tail_calls(&self) -> bool {
        self.tail_calls
    }

    fn jumps(&self) -> bool {
        self.jumps
    }

    fn now(&self) -> f64 {
        self.now
            .as_ref()
            .and_then(|(p, f)| f.call0(p).ok())
            .and_then(|v| v.as_f64())
            .map_or(0.0, |ms| ms / 1000.0)
    }

    fn maker(&self) -> bool {
        self.maker.as_ref().is_some_and(MakerHook::alive)
    }

    fn maker_rounds(&self) -> bool {
        self.maker.as_ref().is_some_and(MakerHook::rounds)
    }

    fn maker_soon(&self) -> bool {
        self.maker.as_ref().is_none_or(MakerHook::ring)
    }

    fn maker_warm_ahead(&self) -> Option<u32> {
        self.maker.as_ref().and_then(MakerHook::warm_ahead)
    }

    fn make(&mut self, id: u64, job: Vec<u8>) -> bool {
        self.maker.as_ref().is_some_and(|m| m.post(id, &job))
    }

    fn made(&mut self) -> Option<(u64, Vec<u8>)> {
        self.maker.as_ref()?.take()
    }
}
