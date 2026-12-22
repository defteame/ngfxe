// SPDX-License-Identifier: MPL-2.0

//! The DSP's translated code over the one fabric (`docs/architecture/machine.md#where-it-lives`): the internal RAM
//! and ports `ngfxe-xlat-c55x`'s blocks run over ([`Ram`](ngfxe_xlat_c55x::dispatch::Ram) for
//! [`Fab`](crate::fabric::Fab), [`FabPorts`](crate::lle::crates::xlat::FabPorts)), and the
//! [`translator`](crate::lle::crates::xlat::translator) for this node's memory map.
//!
//! Exactness \[D, tests hold it\]: a block runs only between the core's steps, in the steady state its translation
//! assumed. Its bundles are the interpreter's; its accesses are the bus's own calls, or internal RAM the interpreter
//! would reach through [`C55xBus::read`](ngfxe_cpu_c55x::C55xBus::read) and
//! [`C55xBus::write`](ngfxe_cpu_c55x::C55xBus::write) with nothing but the memory view's two counts. With a
//! step observer set, the bus yields after every step and no block runs. The core's run caps a block that may meet an
//! event at the step's edge, and asks the bus to yield after it as after a bundle.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::{C55xBus, Config, ICacheModel};
use ngfxe_emu_bus::words;
use ngfxe_xlat::exec::{Access, Executor};
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::{MMR_END, RAM_BYTES, RAM_WORDS};
use ngfxe_xlat_c55x::front::{self, Unit};
use ngfxe_xlat_c55x::{C55x, Ports, origin};

use crate::fabric::Fab;
use crate::lle::XlatSend;
use crate::lle::one_fabric::{Lead3Instance, MEM, Role};

/// The word ranges `[lo, hi)` of page 0 of `d`'s internal RAM (`[MMR_END, RAM_WORDS)`) that are not plain internal
/// RAM at their own offset (the API RAM's window, other mappings, unmapped words). Every access there is the
/// interpreter's.
#[must_use]
pub fn xlat_slow_words(d: &Lead3Instance) -> Vec<(u32, u32)> {
    let view = &d.views[MEM];
    let plain = |w: u32| {
        let b = words::byte_of(w);
        view.region_fast(b).is_some_and(|i| {
            d.role(i) == Some(Role::Iram)
                && view
                    .region(i)
                    .and_then(|r| r.backing.map(|k| (r.base, k)))
                    .is_some_and(|(base, k)| k.store == d.iram && k.offset == base)
        })
    };
    let mut out: Vec<(u32, u32)> = Vec::new();
    for w in MMR_END..RAM_WORDS {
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

/// The (pc, key) meetings before the translator makes a block there ([`DispatchOptions::hot`]) unless the executor
/// names its own (`Caps::hot`): 1,024, measured faster than 4,096 with the blocks made on a second worker.
pub const HOT: u32 = 1_024;

/// [`HOT`] of a modem beside an application engine, whatever the executor's own: as few as the other lines' DSPs'. Such
/// a phone's machine has no time to spare while it rings, and much of the modem's code is warm rather than hot. The
/// price is up to two thirds more of the modem's blocks.
const BESIDE_HOT: u32 = 128;

/// The meetings before a block is made on an ARM host, unless the executor names fewer, with [`ARM_MAX_BUNDLES`].
///
/// Shorter blocks made sooner \[C: the 6610i's held call from a cold translator, M steps a second in each 100 M steps
/// (real time is 26). A phone's Cortex-A76 at 1.8 GHz: 9.4, 12.3, 13.6, 15.4 with 1,024 meetings and 64 bundles; 10.4,
/// 15.6, 15.6, 16.1 with 256 and 24. An Apple M2: 55, 76, 82, 92 and 61, 90, 91, 94. On the A76, 128 meetings gave less
/// in the first 100 M steps, 16 bundles less from the second on\].
const ARM_HOT: u32 = 256;

/// The longest block on an ARM host, in bundles (`FrontOptions::max_bundles`), with [`ARM_HOT`].
const ARM_MAX_BUNDLES: u32 = 24;

/// A translator over `exec` for a DSP core of knobs `cfg`, with the page-0 words `slow` ([`xlat_slow_words`]) marked
/// slow: run-ahead's budget in cycles; a port access in a block's first bundle only (a block that reaches the I/O
/// space is held to the step's edge; the rest of its bundles go in further blocks, run to the run's limit); blocks
/// made after `hot` meetings (`None`: the executor's own, else [`HOT`]), on an ARM host after `ARM_HOT` at most and no
/// longer than `ARM_MAX_BUNDLES`; the polls of `poll_port` left to the core (with `None`, a poll of any port translates
/// as any loop does).
pub fn translator<E: Executor<C55x>>(
    exec: E,
    cfg: &Config,
    slow: &[(u32, u32)],
    poll_port: Option<u16>,
    hot: Option<u32>,
) -> Dispatcher<E> {
    let mut hot = hot.or(exec.caps().hot).unwrap_or(HOT);
    let mut max_bundles = front::FrontOptions::default().max_bundles;
    if cfg!(target_arch = "aarch64") {
        hot = hot.min(ARM_HOT);
        max_bundles = ARM_MAX_BUNDLES;
    }
    let mut x = Dispatcher::new(
        exec,
        DispatchOptions {
            front: front::FrontOptions {
                cost: cfg.cost,
                unit: Unit::Cycles,
                icache: cfg.icache == ICacheModel::Lead3,
                io: front::IoMode::FirstBundle,
                poll_port,
                max_bundles,
                ..front::FrontOptions::default()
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

impl crate::UppNode {
    /// A translator over `exec` for agent 1 ([`translator`]), or `None` outside LLE mode or where the internal RAM
    /// cannot be lent to a block whole.
    pub fn dsp_translator<E: Executor<C55x>>(&self, exec: E) -> Option<Dispatcher<E>> {
        let a = self.lle.as_deref()?;
        let d = self.fab.dsp.as_deref()?;
        if !self.fab.xlat_ram_fits() {
            return None;
        }
        // no poll port: the machine's first read of the polled port hands it on (`hand_poll` in `crate::lle`'s run)
        let hot = (!self.sole_node).then_some(BESIDE_HOT);
        Some(translator(
            exec,
            a.agent.core().config(),
            &xlat_slow_words(d),
            None,
            hot,
        ))
    }

    /// Sets agent 1's translator to one over `exec` ([`crate::UppNode::dsp_translator`]); returns whether one was set.
    pub fn use_dsp_executor<E>(&mut self, exec: E) -> bool
    where
        E: Executor<C55x> + XlatSend + 'static,
        E::Code: XlatSend,
    {
        let Some(x) = self.dsp_translator(exec) else {
            return false;
        };
        let _ = self.set_dsp_xlat(Some(Box::new(x)));
        true
    }
}

/// LLE mode's translator with `xlat-native`: the desktop executor (`ngfxe-xlat-native`), compiling on the frontend's
/// threads when it hands a spawner in (the builder's `Accel`), else on the machine's.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
impl crate::UppNode {
    pub(crate) fn default_dsp_xlat(&mut self, spawn: Option<&ngfxe_emu_core::build::Spawner>) {
        let opts = ngfxe_xlat_native::NativeOptions::default();
        let exec = match spawn {
            Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
            None => ngfxe_xlat_native::Native::new(opts),
        };
        // a host with no Cranelift backend, or one that refuses the code, runs the interpreter alone
        match exec {
            Ok(e) => {
                let _ = self.use_dsp_executor(e);
            }
            Err(why) => self.xlat_refused = Some(why),
        }
    }
}

/// LLE mode's translator in the browser, with `xlat-wasm`: `ngfxe-xlat-wasm`'s `WasmExec` over `JsHost`. Blocks are
/// made on a second worker when the worker's script started one ([`XlatMaker`] there), else in the core's worker, and
/// compiled in the core's worker (compiling elsewhere does not pay). A module whose table cannot grow (linked without
/// `--growable-table`) or a scope with no `WebAssembly` runs the interpreter alone.
#[cfg(all(feature = "xlat-wasm", target_arch = "wasm32", target_os = "unknown"))]
impl crate::UppNode {
    pub(crate) fn default_dsp_xlat(&mut self, spawn: Option<&ngfxe_emu_core::build::Spawner>) {
        // the worker has one thread: no compiler thread to hand blocks to
        let _ = spawn;
        if let Ok(host) = ngfxe_xlat_wasm::js::JsHost::<C55x>::new() {
            let exec = ngfxe_xlat_wasm::exec::WasmExec::new(host, ngfxe_xlat_wasm::exec::WasmOptions::default());
            let _ = self.use_dsp_executor(exec);
        }
    }
}

/// The block maker on a second worker (`xlat-wasm`): the module, instantiated again in a worker beside the core's,
/// makes the blocks the browser executor hands it as jobs (`ngfxe-xlat-wasm`'s `maker`). Each job goes to its guest's
/// maker by its tag (`ngfxe_xlat_wasm::maker::guest_of`): the MCU's (with `mcu-xlat-wasm`) to the ARM guest's, every
/// other to the DSP's. Its unit tests build it natively too.
#[cfg(all(feature = "xlat-wasm", any(test, all(target_arch = "wasm32", target_os = "unknown"))))]
#[derive(Default)]
pub struct XlatMaker {
    dsp: ngfxe_xlat_wasm::maker::Maker<C55x, ngfxe_xlat_c55x::wire::Maker<Fab>>,
    #[cfg(feature = "mcu-xlat-wasm")]
    mcu: ngfxe_xlat_wasm::maker::Maker<ngfxe_xlat_arm::guest::Arm7, ngfxe_xlat_arm::wire::Maker>,
}

#[cfg(all(feature = "xlat-wasm", any(test, all(target_arch = "wasm32", target_os = "unknown"))))]
impl XlatMaker {
    /// The answer to `job`, made by its guest's maker (`ngfxe_xlat_wasm::maker::Maker::make`).
    pub fn make(&mut self, job: &[u8]) -> Vec<u8> {
        #[cfg(feature = "mcu-xlat-wasm")]
        if ngfxe_xlat_wasm::maker::guest_of(job)
            == Some(<ngfxe_xlat_arm::guest::Arm7 as ngfxe_xlat::guest::Guest>::TAG.id)
        {
            return self.mcu.make(job);
        }
        self.dsp.make(job)
    }
}

impl Fab {
    /// Whether the fabric's [`C55xBus::read`] of data word `word` would be refused or stall (nothing decodes or backs
    /// it, the rings' gate holds the API RAM, or the die answers anything but its array), with nothing counted or
    /// noted. A block leaves such a read to the interpreter. It mirrors `read`'s refusals in `crate::lle::one_fabric`'s
    /// bus; `tests/lle/bus_copy.rs` holds the two equal.
    #[must_use]
    pub fn dsp_read_refused(&self, word: u32) -> bool {
        let b = words::byte_of(word);
        let Some(d) = self.dsp.as_deref() else { return true };
        let Some(i) = d.mem_region_peek(b) else {
            return true;
        };
        let Some((base, back)) = d.views[MEM].region(i).and_then(|r| r.backing.map(|k| (r.base, k))) else {
            return true;
        };
        let off = back.offset.wrapping_add(b - base);
        let role = d.role(i);
        (role == Some(Role::Api) && d.rings_stall(self.d.ctsi.system_select()))
            || (role == Some(Role::Flash) && !self.d.nor.nor.reads_array(off, self.cx.now))
            || self
                .stores
                .bytes(back.store)
                .get(off as usize..off as usize + 2)
                .is_none()
    }

    /// A translated block's cache fill ([`FabPorts`]' `Ports::fill`): its wait ([`C55xBus::fill_wait`]), or `None` with
    /// nothing done where the fill would report (`Fab::fetch_report_sites`), leaving that to the interpreter.
    pub fn xlat_fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        if self.fetch_report_sites(addr, bytes) != (None, None) {
            return None;
        }
        Some(self.fill_ticks(addr, bytes))
    }

    /// Whether the DSP's I/O view decodes `port` (else an access faults, and a block leaves it to the interpreter).
    #[must_use]
    pub fn dsp_port_mapped(&self, port: u16) -> bool {
        self.dsp
            .as_deref()
            .is_some_and(|d| d.io_region_peek(words::byte_of(u32::from(port))).is_some())
    }

    /// Whether the internal RAM's store can be lent to a block whole: the fast path's words, `RAM_BYTES` of them.
    #[must_use]
    pub fn xlat_ram_fits(&self) -> bool {
        self.dsp
            .as_deref()
            .is_some_and(|d| self.stores.bytes(d.iram).len() >= RAM_BYTES)
    }
}

impl Ram for Fab {
    /// Lends the internal RAM's store (`dsp-iram`, word `w` at byte `2w`) to the block whole. The fabric's ports reach
    /// the rest meanwhile: no device touches the internal RAM at an I/O access (the megacell's DMA moves its words at
    /// a device phase, `crate::lle::dma`). With no DSP, or a RAM shorter than the fast path's, the block does not run.
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let Some(id) = self.dsp.as_deref().map(|d| d.iram) else {
            return;
        };
        let mut ram = self.stores.lend(id);
        if ram.len() >= RAM_BYTES {
            let mut ports = FabPorts { fab: self, wait: 0 };
            f(&mut ram, &mut ports);
        }
        self.stores.put_back(id, ram);
    }

    /// Agent 1's run-ahead run, and why it began (the runs' census, `crate::census`).
    fn run_start(&self) -> Option<(u64, &'static str)> {
        Some((self.runs.seq, self.runs.why.text()))
    }

    /// The block's reads and writes of the internal RAM, counted in the memory view as `read` and `write` count them
    /// (the counts are state, `lead3.space`).
    fn counted(&mut self, reads: u64, writes: u64) {
        if let Some(d) = self.dsp.as_deref_mut() {
            let c = d.views[MEM].counters_mut();
            c.n_reads = c.n_reads.wrapping_add(reads);
            c.n_writes = c.n_writes.wrapping_add(writes);
        }
    }
}

/// A block's ports over the fabric: I/O and another page's words through the interpreter's own [`C55xBus`] calls, and
/// the waits its accesses met, held for the dispatcher. An access the bus would refuse or stall is left to the
/// interpreter with nothing done ([`Fab::dsp_read_refused`], [`Fab::dsp_port_mapped`]).
pub struct FabPorts<'a> {
    fab: &'a mut Fab,
    wait: u64,
}

impl FabPorts<'_> {
    /// An access the bus completed: its waits taken from the bus, and `Waited` when it waited (the interpreter takes
    /// waits after the bundle) or the bus wants the core back (an event in a run-ahead run, a device's write where
    /// code lies), so the block leaves after this bundle.
    fn done(&mut self) -> Access {
        let w = C55xBus::take_wait(self.fab);
        self.wait += w;
        if w != 0 || ngfxe_emu_core::StepCrossing::yield_after_step(self.fab) {
            Access::Waited
        } else {
            Access::Done
        }
    }
}

impl Ports for FabPorts<'_> {
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        if !self.fab.dsp_port_mapped(port) {
            return (0, Access::Refused);
        }
        // a translated read (the poll wait's hint, `crate::lle::one_fabric::PollHint`)
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.poll.translated = true;
        }
        let r = C55xBus::io_read(self.fab, port, origin(at));
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.poll.translated = false;
        }
        match r {
            Ok(v) => (v, self.done()),
            Err(_) => (0, Access::Refused),
        }
    }

    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        if !self.fab.dsp_port_mapped(port) {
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

    /// The cache's burst configuration ([`C55xBus::cache_burst`]).
    fn cache_burst(&mut self) -> u8 {
        C55xBus::cache_burst(self.fab)
    }

    /// A cache fill ([`Fab::xlat_fill`](crate::fabric::Fab::xlat_fill)).
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        self.fab.xlat_fill(addr, bytes)
    }

    /// Whether the bus wants the core back after the step (`StepCrossing::yield_after_step`), asked by an executor's
    /// run before it crosses the step itself.
    fn yield_after_step(&mut self) -> bool {
        ngfxe_emu_core::StepCrossing::yield_after_step(self.fab)
    }

    /// Crosses to the step holding `local` (`StepCrossing::cross_step`), in an executor's run at a link into a block
    /// that reaches the I/O space.
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        ngfxe_emu_core::StepCrossing::cross_step(self.fab, local)
    }
}

/// The maker's routing: a DSP's job, or one the codec cannot read, gets the DSP maker's answer byte for byte; an MCU's
/// job goes to the ARM guest's maker with `mcu-xlat-wasm`, else the DSP's refuses it (another guest's tag).
#[cfg(all(test, feature = "xlat-wasm"))]
mod maker_tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_cpu_c55x::PageModel;
    use ngfxe_cpu_c55x::regs::Regs;
    use ngfxe_xlat::exec::Made;
    use ngfxe_xlat::wire::Reasons;
    use ngfxe_xlat_c55x::C55x;
    use ngfxe_xlat_c55x::wire::{BundleCopy, Copied};
    use ngfxe_xlat_wasm::lower::Lowering;
    use ngfxe_xlat_wasm::maker::{Maker, answer, job};

    use super::{Fab, XlatMaker};

    /// A DSP's job at 0x2000: four `NOP`s as the machine's decode copies them (`last`: the block ends before a bundle
    /// the copies lack; else the making asks for it).
    fn dsp_job(last: bool) -> Vec<u8> {
        let mut snap = Regs::zero();
        snap.pc = 0x2000;
        let c = Copied {
            page: PageModel::Lead3Mdp,
            opts: ngfxe_xlat_c55x::front::FrontOptions::default(),
            snap,
            bundles: (0..4)
                .map(|k| BundleCopy {
                    pc: 0x2000 + k,
                    bytes: vec![0x20; 8],
                    fetch_wait: 0,
                    cacheable: false,
                })
                .collect(),
            copies: vec![(0x2000, vec![0x20; 12])],
            last,
        };
        let mut out = Vec::new();
        job::<C55x>(Lowering::default(), &c, &mut out);
        out
    }

    #[test]
    fn a_dsp_job_is_answered_as_the_dsp_s_maker_answers_it() {
        let mut both = XlatMaker::default();
        let mut dsp = Maker::<C55x, ngfxe_xlat_c55x::wire::Maker<Fab>>::new();
        let mut reasons = Reasons::default();
        let mut blocks = 0;
        for j in [
            dsp_job(true),
            dsp_job(false),
            Vec::new(),
            vec![6, 0, 0, 9],
            vec![6, 0, 0, 9, 1, 7],
        ] {
            let a = both.make(&j);
            assert_eq!(a, dsp.make(&j), "the DSP's maker's answer, byte for byte");
            if let Ok((Made::Block(..), _)) = answer::<C55x>(&a, &mut reasons) {
                blocks += 1;
            }
        }
        assert!(blocks >= 1, "a DSP job made a block");
    }

    #[cfg(feature = "mcu-xlat-wasm")]
    #[test]
    fn an_mcu_job_is_made_by_the_arm_guest_s_maker() {
        use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copied as ArmCopied, Copier, Copies, page_of};
        use ngfxe_xlat_arm::front::{FrontOptions, Src, Window};
        use ngfxe_xlat_arm::guest::Arm7;

        /// Thumb code at 0x1000: MOVS r0, #1; ADDS r0, #2; BX lr.
        struct Code;
        impl Src for Code {
            fn code32(&self, pc: u32) -> u32 {
                u32::from(self.code16(pc)) << 16 | u32::from(self.code16(pc + 2))
            }
            fn code16(&self, pc: u32) -> u16 {
                match pc {
                    0x1000 => 0x2001,
                    0x1002 => 0x3002,
                    0x1004 => 0x4770,
                    _ => 0,
                }
            }
            fn window(&self, pc: u32) -> Option<Window> {
                self.windows().into_iter().find(|w| w.holds(pc, 1))
            }
            fn windows(&self) -> Vec<Window> {
                vec![Window {
                    base: 0,
                    end: 2 * CODE_PAGE,
                    ws: [1, 2, 3, 5],
                }]
            }
            fn ok(&self, _pc: u32) -> bool {
                true
            }
            fn literal(&self, a: u32) -> Option<u32> {
                Some(self.code32(a))
            }
        }
        impl Copier for Code {
            fn page(&self, a: u32) -> Option<CodePage> {
                page_of(self, a)
            }
            fn stops(&self) -> Vec<u32> {
                Vec::new()
            }
        }
        let c = ArmCopied {
            pc: 0x1000,
            thumb: true,
            opts: FrontOptions {
                resumes: true,
                ..FrontOptions::default()
            },
            rounds: false,
            copies: Copies::take(&Code, 0x1000),
        };
        let mut j = Vec::new();
        job::<Arm7>(Lowering::default(), &c, &mut j);
        let a = XlatMaker::default().make(&j);
        assert_eq!(
            a,
            Maker::<Arm7, ngfxe_xlat_arm::wire::Maker>::new().make(&j),
            "the ARM guest's maker's answer"
        );
        let (made, frag) = answer::<Arm7>(&a, &mut Reasons::default()).expect("an answer");
        match made {
            Made::Block(b, _) => assert!(b.len == 3 && !b.resumes.is_empty() && frag.is_some(), "{b:?}"),
            m => panic!("{m:?}"),
        }
    }
}
