// SPDX-License-Identifier: MPL-2.0

//! The DSP's translated code (`ngfxe-xlat-c55x`, `docs/architecture/processors-and-dsp.md#the-code-translator`), in the
//! runs that cross steps ([`crate::dsp::DspAgent::run_to`]), after the MCU's lead too; a step's end leaves a block no
//! room.
//!
//! A block's memory is the DSP's internal RAM ([`Ram`] for [`Fab`]): 64 K words, all of data page 0, lent whole but for
//! the API RAM's words, which are marked slow. Everything else goes through the interpreter's own calls on the fabric
//! ([`FabPorts`]): a port, in a block's first bundle only; a data word outside the internal RAM, read or, in the DSP's
//! own memory, written. An access the bus would refuse, stall, count or print about is left to the interpreter with
//! nothing done ([`Fab::dsp_read_refused`], [`Fab::dsp_write_refused`]), and so is everything while a step observer is
//! set.
//!
//! After the MCU's lead ([`crate::lead`]) a read that waits for the MCU is left to the interpreter too, which stops there
//! with its bundle undone. A block's bundle cannot be, so no access of a block reaches a place where the bus stops one;
//! what the bus notes of its other accesses the next interpreted bundle forgets.
//!
//! Code written while it runs reaches the blocks as it reaches the core's pre-decoded bundles: the DSP's own writes by the
//! core's pages, the MCU's by the ranges owed (`ngfxe_subsys_lead3::instance`), handed over before a run.
//!
//! The switch [`crate::levers::DSP_XLAT`]; not state.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::{C55xBus, Config, ICacheModel};
use ngfxe_emu_bus::words;
use ngfxe_emu_core::StepCrossing;
use ngfxe_subsys_lead3::bus as lead3;
use ngfxe_subsys_lead3::instance::{Lead3Instance, MEM, Role};
use ngfxe_subsys_lead3::run::{DspXlat, XlatSend};
use ngfxe_xlat::exec::{Access, Executor};
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::{Geometry, MMR_END, Ram64K};
use ngfxe_xlat_c55x::front::{BusRules, FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};
use ngfxe_xlat_c55x::{C55x, Ports, origin};

use crate::fabric::Fab;
use crate::node::Wd2Node;

/// The DSP's internal RAM as the translator's fast path has it.
pub type DspRam = Ram64K;

/// The desktop's executor, compiling on `spawn`'s threads (the host's, as the builder lent them) when given, else on the
/// machine's.
#[cfg(not(target_arch = "wasm32"))]
fn dsp_executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
) -> Result<ngfxe_xlat_native::Native<C55x<DspRam>>, String> {
    let opts = ngfxe_xlat_native::NativeOptions::default();
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor, blocks made on the second worker when the worker's script started
/// one, else in the core's worker.
#[cfg(target_arch = "wasm32")]
fn dsp_executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
) -> Result<ngfxe_xlat_wasm::exec::WasmExec<C55x<DspRam>, ngfxe_xlat_wasm::js::JsHost<C55x<DspRam>>>, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<C55x<DspRam>>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        host,
        ngfxe_xlat_wasm::exec::WasmOptions::default(),
    ))
}

/// The meetings of an address before its block is made: TIKU's DSPs'.
const DSP_HOT: u32 = 128;

/// The parts of the phone's profile ([`Wd2Node::xlat_profile`]): the DSP's translator's, then the MCU's, empty while
/// that one keeps none.
pub(crate) const PARTS: usize = 2;
const DSP: usize = 0;

/// The boot flash's first bytes, which the running firmware is known by in a profile: Nokia's ROM digests lie there
/// (`ngfxe_fw_mcu::wd2`), and the phone writes far above them.
const FIRMWARE_BYTES: usize = 0x1_0000;

/// The data words of `d`'s fast path that are not plain internal RAM at their own offset.
fn slow_words(d: &Lead3Instance) -> Vec<(u32, u32)> {
    let view = &d.views[MEM];
    let plain = |w: u32| {
        let b = words::byte_of(w);
        view.region_fast(b).is_some_and(|i| {
            d.role(i) == Some(Role::Iram)
                && d.wait_of(i) == 0
                && view
                    .region(i)
                    .and_then(|r| r.backing.map(|k| (r.base, k)))
                    .is_some_and(|(base, k)| k.store == d.iram && k.offset == base)
        })
    };
    let mut out: Vec<(u32, u32)> = Vec::new();
    for w in MMR_END..DspRam::RAM_WORDS {
        if plain(w) {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.1 == w => r.1 = w + 1,
            _ => out.push((w, w + 1)),
        }
    }
    out
}

/// A translator over `exec` for a DSP core of knobs `cfg`, the words `slow` marked slow, its blocks made after `hot`
/// meetings: run-ahead's budget in cycles, a port access in a block's first bundle only, another page's words read and
/// written through [`FabPorts`] and a waited end's waits taken in the block (`BusRules::ALL`).
fn translator<E: Executor<C55x<DspRam>>>(
    exec: E,
    cfg: &Config,
    slow: &[(u32, u32)],
    hot: u32,
) -> Dispatcher<E, DspRam> {
    let mut x = Dispatcher::of(
        exec,
        DispatchOptions {
            front: FrontOptions {
                cost: cfg.cost,
                unit: Unit::Cycles,
                icache: cfg.icache == ICacheModel::Lead3,
                io: IoMode::FirstBundle,
                link_rechecks: true,
                bus: BusRules::ALL,
                ..FrontOptions::default()
            },
            hot,
            ..DispatchOptions::default()
        },
    );
    for &(lo, hi) in slow {
        x.mark_slow(lo, hi);
    }
    x
}

impl Wd2Node {
    /// Sets the DSP's translator to one over `exec`, its blocks made after `hot` meetings, those a profile names
    /// ([`Wd2Node::warm_xlat`]) at their first; `false` without the DSP or where its internal RAM cannot be lent whole.
    /// Not state.
    pub fn use_dsp_executor<E>(&mut self, exec: E, hot: u32) -> bool
    where
        E: Executor<C55x<DspRam>> + XlatSend + 'static,
        E::Code: XlatSend,
    {
        let (Some(a), Some(d)) = (self.dsp.lead3_mut(), self.fab.dsp.as_deref()) else {
            return false;
        };
        if self.fab.mem.stores.bytes(d.iram).len() < DspRam::WINDOW_BYTES {
            return false;
        }
        let mut x: DspXlat<Fab> = Box::new(translator(exec, a.agent.core().config(), &slow_words(d), hot));
        let _ = x.warm_from(&core::mem::take(&mut self.xlat_parts[DSP]));
        a.xlat = Some(x);
        true
    }

    /// Turns the DSP's translator on (the desktop executor's, compiling on the host's threads when it lent them) or off.
    /// Without the DSP there is none to turn on.
    ///
    /// # Errors
    ///
    /// The executor does not know this host: its code is interpreted.
    pub fn set_dsp_xlat(&mut self, on: bool) -> Result<(), String> {
        match self.dsp.lead3_mut() {
            Some(a) if !on => {
                if let Some(x) = a.xlat.take() {
                    self.xlat_parts[DSP] = x.profile();
                }
            }
            Some(a) if a.xlat.is_none() => {
                let hot = self.dsp_hot.unwrap_or(DSP_HOT);
                let exec = dsp_executor(self.spawn.as_ref())?;
                self.use_dsp_executor(exec, hot);
            }
            _ => {}
        }
        Ok(())
    }

    /// The bytes the running firmware is known by ([`FIRMWARE_BYTES`]).
    fn firmware_bytes(&self) -> &[u8] {
        let nor = self
            .fab
            .mem
            .banks
            .first()
            .map_or(&[][..], |b| self.fab.mem.stores.bytes(b.0));
        nor.get(..FIRMWARE_BYTES).unwrap_or(nor)
    }

    /// What the translators translated, for a later session's warm start of the same firmware
    /// (`ngfxe_xlat_c55x::phone_profile`), while one is on; with it the part of one that is off, as it was given or left.
    /// Not state.
    #[must_use]
    pub fn xlat_profile(&self) -> Option<Vec<u8>> {
        let dsp = self.dsp.lead3()?.xlat.as_deref()?.profile();
        let mut parts = self.xlat_parts.clone();
        parts[DSP] = dsp;
        Some(phone_profile_bytes(self.firmware_bytes(), &parts))
    }

    /// Warms the translators from earlier sessions' profiles ([`Wd2Node::xlat_profile`]'s, back to back), each from its
    /// part: the blocks it names are made at their first meeting; a translator that is off is warmed once a switch turns
    /// it on. Whether one was taken; another firmware's or a damaged one is not. Not state.
    pub fn warm_xlat(&mut self, profile: &[u8]) -> bool {
        let Some(parts) = phone_profile_parts::<PARTS>(profile, self.firmware_bytes()) else {
            return false;
        };
        self.xlat_parts = parts;
        if let Some(x) = self.dsp.lead3_mut().and_then(|a| a.xlat.as_mut()) {
            let _ = x.warm_from(&core::mem::take(&mut self.xlat_parts[DSP]));
        }
        true
    }

    /// The report of the DSP's translator, when one is set.
    #[must_use]
    pub fn dsp_xlat_report(&self) -> Option<String> {
        let x = self.dsp.lead3()?.xlat.as_deref()?;
        let mut s = String::new();
        let _ = x.report(&mut s);
        Some(s)
    }
}

/// The DSP's internal RAM, lent to a block whole; its ports reach the rest meanwhile, and no port access touches the
/// internal RAM.
impl Ram for Fab {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let Some(id) = self.dsp.as_deref().map(|d| d.iram) else {
            return;
        };
        let mut ram = self.mem.stores.lend(id);
        if ram.len() >= DspRam::WINDOW_BYTES {
            f(&mut ram, &mut FabPorts { fab: self, wait: 0 });
        }
        self.mem.stores.put_back(id, ram);
    }

    /// The block's reads and writes of the internal RAM, counted as the bus counts them (the counts are state).
    fn counted(&mut self, reads: u64, writes: u64) {
        if let Some(d) = self.dsp.as_deref_mut() {
            let c = d.views[MEM].counters_mut();
            c.n_reads = c.n_reads.wrapping_add(reads);
            c.n_writes = c.n_writes.wrapping_add(writes);
        }
    }
}

/// A block's ports over the fabric: the interpreter's own calls for the DSP, and the waits they met, held for the
/// dispatcher.
struct FabPorts<'a> {
    fab: &'a mut Fab,
    wait: u64,
}

impl FabPorts<'_> {
    /// An access the bus completed: `Waited` when it waited or the bus wants the core back, so the block leaves after this
    /// bundle.
    fn done(&mut self) -> Access {
        let w = C55xBus::take_wait(self.fab);
        self.wait += w;
        if w != 0 || StepCrossing::yield_after_step(self.fab) {
            Access::Waited
        } else {
            Access::Done
        }
    }

    /// Whether the DSP's I/O view decodes `port` (else an access faults, and a block leaves it to the interpreter).
    fn mapped(&self, port: u16) -> bool {
        self.fab
            .dsp
            .as_deref()
            .is_some_and(|d| d.io_region_peek(words::byte_of(u32::from(port))).is_some())
    }
}

impl Ports for FabPorts<'_> {
    /// A port no row of the view holds faults: the interpreter's.
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        if !self.mapped(port) || self.fab.dsp_stops_here() {
            return (0, Access::Refused);
        }
        match C55xBus::io_read(self.fab, port, origin(at)) {
            Ok(v) => (v, self.done()),
            Err(_) => (0, Access::Refused),
        }
    }

    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        if !self.mapped(port) || self.fab.dsp_stops_here() {
            return Access::Refused;
        }
        match C55xBus::io_write(self.fab, port, value, origin(at)) {
            Ok(()) => self.done(),
            Err(_) => Access::Refused,
        }
    }

    fn take_wait(&mut self) -> u64 {
        core::mem::take(&mut self.wait)
    }

    fn data_read(&mut self, word: u32, at: u32) -> (u16, Access) {
        if self.fab.dsp_read_refused(word) {
            return (0, Access::Refused);
        }
        match C55xBus::read(self.fab, word, origin(at)) {
            Ok(v) => (v, self.done()),
            Err(_) => (0, Access::Refused),
        }
    }

    /// A long word's two reads as the interpreter makes them (`Exec::read32`: the word at `word`, then the one at
    /// `word ^ 1`), both checked first: refused with nothing read where either would be.
    fn data_read2(&mut self, word: u32, at: u32) -> (u32, Access) {
        let second = word ^ 1;
        if self.fab.dsp_read_refused(word) || self.fab.dsp_read_refused(second) {
            return (0, Access::Refused);
        }
        let Ok(hi) = C55xBus::read(self.fab, word, origin(at)) else {
            return (0, Access::Refused);
        };
        let Ok(lo) = C55xBus::read(self.fab, second, origin(at)) else {
            return (0, Access::Refused);
        };
        (u32::from(hi) << 16 | u32::from(lo), self.done())
    }

    /// A plain store of the DSP's own memory (`Fab::dsp_write_refused` lets nothing else through), as the interpreter's
    /// write makes it, then its waits.
    fn data_write(&mut self, word: u32, value: u16, at: u32) -> Access {
        if self.fab.dsp_write_refused(word) {
            return Access::Refused;
        }
        match C55xBus::write(self.fab, word, value, origin(at)) {
            Ok(()) => self.done(),
            Err(_) => Access::Refused,
        }
    }

    fn cache_burst(&mut self) -> u8 {
        C55xBus::cache_burst(self.fab)
    }

    /// A cache fill, left to the interpreter where it would report.
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        (lead3::fetch_report_sites(self.fab, addr, bytes) == (None, None))
            .then(|| lead3::fill_ticks(self.fab, addr, bytes))
    }

    fn yield_after_step(&mut self) -> bool {
        StepCrossing::yield_after_step(self.fab)
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        StepCrossing::cross_step(self.fab, local)
    }
}
