// SPDX-License-Identifier: MPL-2.0

//! The DSP's code translated (`ngfxe-xlat-c55x`, `docs/architecture/processors-and-dsp.md#the-code-translator`), in the
//! core's own runs ([`crate::dsp_run`]). A run-time switch ([`Omap1Node::set_dsp_xlat`]), never state.
//!
//! **Memory.** A block has the subsystem's RAM whole, the DSP's words big-endian in it whatever the MPU's port does
//! ([`crate::dsp_bus`]). What lies behind the DSP's memory management unit, and the boot ROM's tables, which the speech
//! coder of a film's sound reads at every step, are reached through the fabric as the interpreter reaches them
//! ([`FabPorts`]); an access the unit has no entry for, one with no memory behind it and a word of the ROM that is not
//! known are left to the interpreter with nothing done.
//!
//! **Ports.** A block reaches one in its first bundle only. The fabric is told when that bundle starts, as it is of each
//! interpreted one, and the core returns after it ([`crate::fabric`]). Where words of the codec's have to go first
//! ([`crate::late_words`]) the access is the interpreter's: the DMA reads them from the RAM the block has.
//!
//! **TI's extensions for image and video** (`copr()`), which the phones' coders of pictures and films drive, lie on no bus
//! another master sees: a block may hold their bundles anywhere, each operation the fabric's own call.
//!
//! **Code** the MPU loads reaches the blocks as it reaches the core's decoded bundles: by the words of the subsystem's RAM
//! it wrote, by the unit's changed entries, by the program's own clear of the cache (`Fab::dsp_sees`). What the DSP's own
//! DMA lays in that RAM reaches them after each of its moves (`Fab::dsp_sees_dma`). Code outside that RAM the MPU may write
//! until the DSP gets there, so no block takes it in ahead, over a branch, a call or a return
//! ([`C55xBus::UNTOLD_CODE`]).

use alloc::boxed::Box;
use alloc::string::String;

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult};
use ngfxe_cpu_c55x::xlat::{Blocks, Ran};
use ngfxe_cpu_c55x::{C55xBus, Config, ICacheModel};
use ngfxe_emu_core::StepCrossing;
use ngfxe_xlat::exec::{Access, Executor};
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::{Geometry, Ram80K};
use ngfxe_xlat_c55x::front::{BusRules, FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::{C55x, Ports, READ_BESIDE, origin};

use crate::fabric::Fab;
use crate::node::Omap1Node;

/// The RAM the blocks reach themselves: the subsystem's 160 KiB, in a window of 256.
pub(crate) type DspRam = Ram80K;
const _: () = assert!(DspRam::RAM_WORDS * 2 == crate::dsp_bus::RAM);

/// The translator as the fabric holds it: `Send` where the machine may go to another thread; the browser's holds the
/// engine's handles in its one thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type DspXlat = Box<dyn Blocks<Fab> + Send>;
/// The translator as the fabric holds it.
#[cfg(target_arch = "wasm32")]
pub(crate) type DspXlat = Box<dyn Blocks<Fab>>;

/// The meetings of an address before its block is made: the other phones' DSPs'.
const HOT: u32 = 128;

/// The cycles left that a chain of blocks starts with at least. The core's run ends with each beat
/// ([`crate::dsp_run::BEAT`]), so what a chain leaves of it to the interpreter counts each time.
const LEFT: u32 = 2;

/// The desktop's executor, compiling on `spawn`'s threads when given, else on the machine's. Its blocks go straight on
/// whatever `jumps` says.
#[cfg(not(target_arch = "wasm32"))]
fn executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
    jumps: bool,
) -> Result<ngfxe_xlat_native::Native<C55x<DspRam>>, String> {
    let _ = jumps;
    let opts = ngfxe_xlat_native::NativeOptions::default();
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor, its blocks compiled in the core's worker; with `jumps`, links into
/// other functions are followed in their code ([`crate::levers::XLAT_JUMPS`]).
#[cfg(target_arch = "wasm32")]
fn executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
    jumps: bool,
) -> Result<ngfxe_xlat_wasm::exec::WasmExec<C55x<DspRam>, ngfxe_xlat_wasm::js::JsHost<C55x<DspRam>>>, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<C55x<DspRam>>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        if jumps { host.with_jumps() } else { host },
        ngfxe_xlat_wasm::exec::WasmOptions {
            through: jumps,
            ..ngfxe_xlat_wasm::exec::WasmOptions::default()
        },
    ))
}

/// A translator over `exec` for a core of knobs `cfg`: the run's budget in cycles, a port in a block's first bundle, the
/// words outside and the extensions for image and video through [`FabPorts`].
fn translator<E: Executor<C55x<DspRam>>>(exec: E, cfg: &Config) -> Dispatcher<E, DspRam> {
    Dispatcher::of(
        exec,
        DispatchOptions {
            front: FrontOptions {
                cost: cfg.cost,
                unit: Unit::Cycles,
                icache: cfg.icache == ICacheModel::Lead3,
                io: IoMode::FirstBundle,
                link_rechecks: true,
                copr: true,
                bus: BusRules::ALL
                    .with(BusRules::PORT_BESIDE_READ)
                    .with(BusRules::WORD_BESIDE_READ),
                ..FrontOptions::default()
            },
            hot: HOT,
            min_start: LEFT,
            ..DispatchOptions::default()
        },
    )
}

/// Lays the subsystem's RAM at the start of a box of the blocks' window, unless it lies in one: once a machine, and for
/// one that translates only. The machine is the same with it.
fn window(f: &mut Fab) {
    let id = f.dsp_ram;
    if f.stores.arena_of(id).is_none() && f.stores.make_arena_spanning(id, &[], DspRam::WINDOW_BYTES).is_ok() {
        f.memories_moved();
    }
}

/// The second fabric `f` ([`crate::ahead`]) has a translator for its DSP's code, the blocks made on `spawn`'s threads.
/// With `jumps` they follow links into other functions, as the machine's do.
pub(crate) fn second_xlat(f: &mut Fab, spawn: Option<&ngfxe_emu_core::build::Spawner>, jumps: bool) {
    if let Some(core) = f.dsp.as_deref()
        && let Ok(exec) = executor(spawn, jumps)
    {
        let x: DspXlat = Box::new(translator(exec, core.config()));
        window(f);
        f.dsp_xlat = Some(x);
    }
}

/// The blocks `f`'s translator made since `told`, for the other fabric's, `most` bytes of them at most; those that ran
/// since [`blocks_anew`] where that has been told of none.
pub(crate) fn blocks_since(f: &Fab, told: &mut Option<usize>, most: usize) -> alloc::vec::Vec<u8> {
    let Some(x) = f.dsp_xlat.as_deref() else {
        return alloc::vec::Vec::new();
    };
    if told.is_none() {
        // counts them
        let _ = x.profile_since(told, 0);
        return x.ran(most).profile;
    }
    x.profile_since(told, most)
}

/// `f`'s translator makes the blocks that the other fabric's told of when it first meets them.
pub(crate) fn blocks_told(f: &mut Fab, blocks: &[u8]) {
    if !blocks.is_empty()
        && let Some(x) = f.dsp_xlat.as_deref_mut()
    {
        let _ = x.warm_from(blocks);
    }
}

/// Work of the DSP's begins: the blocks that run from here on are those it needs.
pub(crate) fn blocks_anew(f: &mut Fab) {
    if let Some(x) = f.dsp_xlat.as_deref_mut() {
        x.runs_anew();
    }
}

/// The blocks that `f`'s translator ran since, `most` bytes of them at most, for the other fabric's to make.
pub(crate) fn blocks_ran(f: &Fab, most: usize) -> Ran {
    f.dsp_xlat.as_deref().map(|x| x.ran(most)).unwrap_or_default()
}

/// How many blocks `f`'s translator has.
pub(crate) fn blocks_here(f: &Fab) -> u32 {
    f.dsp_xlat.as_deref().map_or(0, |x| x.blocks() as u32)
}

/// `f`'s translator makes some of the blocks it was told of, with nothing run: whether there are more.
pub(crate) fn blocks_made(f: &mut Fab) -> bool {
    let (mut core, mut x, missed) = (f.dsp.take(), f.dsp_xlat.take(), f.dsp_missed);
    let more = match (core.as_deref_mut(), x.as_deref_mut()) {
        (Some(core), Some(x)) => {
            // how the memories have their bytes, as at a run
            f.dsp_sees(core);
            x.make_named(core, f)
        }
        _ => false,
    };
    (f.dsp, f.dsp_xlat, f.dsp_missed) = (core, x, missed);
    more
}

impl Omap1Node {
    /// Turns the DSP's translator on or off.
    ///
    /// # Errors
    ///
    /// No executor for this host: the DSP's code is interpreted.
    pub fn set_dsp_xlat(&mut self, on: bool) -> Result<(), String> {
        self.fab.out_whole(crate::beside::Why::Whole);
        let done = self.dsp_xlat_turned(on);
        self.two_cores_xlat();
        done
    }

    fn dsp_xlat_turned(&mut self, on: bool) -> Result<(), String> {
        self.fab.late.unwatched();
        self.fab.rows_forget();
        if !on {
            // its profile goes to the next one
            if let Some(x) = self.fab.dsp_xlat.take() {
                self.dsp_ahead.profile = x.profile();
            }
        } else if self.fab.dsp_xlat.is_none()
            && let Some(core) = self.fab.dsp.as_deref()
        {
            let mut x: DspXlat = match self.dsp_ahead.carried() {
                Some(mut x) => {
                    x.rebind();
                    x
                }
                None => Box::new(translator(
                    executor(self.accel.spawn.as_ref(), self.xlat_jumps)?,
                    core.config(),
                )),
            };
            self.dsp_ahead.give(&mut x);
            window(&mut self.fab);
            self.fab.dsp_xlat = Some(x);
        }
        Ok(())
    }

    /// The DSP's translator's counts as lines, when there is one.
    #[must_use]
    pub fn dsp_xlat_report(&self) -> Option<String> {
        let x = self.fab.dsp_xlat.as_deref()?;
        let mut s = String::new();
        // writing to a string does not fail
        let _ = x.report(&mut s);
        Some(s)
    }
}

/// The subsystem's RAM lent to a block with the window it lies in; no block reaches past the RAM.
impl Ram for Fab {
    /// Not what the DMA's late rows have yet to lay (`crate::late_rows`).
    fn fetch_quiet(&mut self, lo: u32, hi: u32) -> bool {
        !self.rows_lay(lo, hi)
    }

    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let id = self.dsp_ram;
        let mut ram = self.stores.lend_arena(id);
        if ram.len() == DspRam::WINDOW_BYTES {
            f(&mut ram, &mut FabPorts { fab: self });
        }
        self.stores.arena_back(id, ram);
    }
}

/// A block's accesses outside the RAM: the interpreter's own calls on the fabric. A read counts nothing and waits for
/// nothing here, so a write refused beside one has nothing to take back.
struct FabPorts<'a> {
    fab: &'a mut Fab,
}

impl FabPorts<'_> {
    /// An access the bus completed: `Waited` where it wants the core back, so the block leaves after this bundle.
    fn done(&mut self) -> Access {
        if StepCrossing::yield_after_step(self.fab) {
            Access::Waited
        } else {
            Access::Done
        }
    }
}

impl Ports for FabPorts<'_> {
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        if self.fab.words_wait() || self.fab.rows_wait() {
            return (0, Access::Refused);
        }
        match C55xBus::io_read(self.fab, port, origin(at)) {
            Ok(v) => (v, self.done()),
            Err(_) => (0, Access::Refused),
        }
    }

    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        if self.fab.words_wait() || self.fab.rows_wait() {
            return Access::Refused;
        }
        match C55xBus::io_write(self.fab, port, value, origin(at & !READ_BESIDE)) {
            Ok(()) => self.done(),
            Err(_) => Access::Refused,
        }
    }

    fn data_read(&mut self, word: u32, _: u32) -> (u16, Access) {
        self.fab
            .dsp_gives(word)
            .map_or((0, Access::Refused), |v| (v, Access::Done))
    }

    fn data_read2(&mut self, word: u32, _: u32) -> (u32, Access) {
        match (self.fab.dsp_gives(word), self.fab.dsp_gives(word ^ 1)) {
            (Some(hi), Some(lo)) => (u32::from(hi) << 16 | u32::from(lo), Access::Done),
            _ => (0, Access::Refused),
        }
    }

    fn data_write(&mut self, word: u32, value: u16, at: u32) -> Access {
        if self.fab.dsp_takes(word) && C55xBus::write(self.fab, word, value, origin(at)).is_ok() {
            Access::Done
        } else {
            Access::Refused
        }
    }

    fn data_write2(&mut self, word: u32, value: u32, at: u32) -> Access {
        let words = [(word, (value >> 16) as u16), (word ^ 1, value as u16)];
        // both asked before either is written
        let taken = words.iter().all(|&(w, _)| self.fab.dsp_takes(w))
            && words
                .iter()
                .all(|&(w, v)| C55xBus::write(self.fab, w, v, origin(at)).is_ok());
        if taken { Access::Done } else { Access::Refused }
    }

    fn yield_after_step(&mut self) -> bool {
        StepCrossing::yield_after_step(self.fab)
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        StepCrossing::cross_step(self.fab, local)
    }

    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        C55xBus::copr(self.fab, op)
    }
}
