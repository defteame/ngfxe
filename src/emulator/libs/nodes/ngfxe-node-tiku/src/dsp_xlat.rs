// SPDX-License-Identifier: MPL-2.0

//! The two DSPs' translated code (`ngfxe-xlat-c55x`, `docs/architecture/processors-and-dsp.md#the-code-translator`): a
//! translator a DSP, since the two run different programs at the same addresses, in the runs that cross steps
//! (`crate::dsp_batch`); a step's end leaves a block no room.
//!
//! A block's memory is the DSP's own internal RAM ([`Ram`] for [`Fab`]): 80 K words, all of data page 0 and a quarter of page
//! 1, lent whole. Everything else goes through the interpreter's own calls on the fabric (`FabPorts`): a port, which is an
//! event on this node and ends the run in its step, so a block holds one in its first bundle only; a data word read
//! outside the internal RAM; and the A-DSP's hardware extensions for image and video (`copr()`), whose coprocessor no
//! other master sees, so a block may hold their bundles anywhere (`COPR_DSP`). An access the bus would refuse, stall,
//! count or print about is left to the interpreter with nothing done (`Fab::dsp_read_refused`). A write outside the
//! internal RAM is the interpreter's, and so is everything while
//! a step observer is set.
//!
//! Code written while it runs reaches the blocks as it reaches the core's pre-decoded bundles: the DSP's own writes by the
//! core's pages, the MCU's and the other DSP's by the ranges owed (`ngfxe_subsys_lead3::instance`), handed over before a run.
//!
//! The switch [`crate::levers::DSP_XLAT`]; not state.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult};
use ngfxe_cpu_c55x::{C55xBus, Config, ICacheModel};
use ngfxe_emu_bus::words;
use ngfxe_emu_core::StepCrossing;
use ngfxe_subsys_lead3::bus as lead3;
use ngfxe_subsys_lead3::instance::{Lead3Instance, MEM, Role};
use ngfxe_subsys_lead3::run::{DspXlat, XlatSend};
use ngfxe_xlat::exec::{Access, Caps, Ctx, Executor, Job, Link, Made, MadeBack};
use ngfxe_xlat::guest::Guest;
use ngfxe_xlat::ir::Func;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::{Geometry, MMR_END, Ram80K};
use ngfxe_xlat_c55x::front::{BusRules, FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};
use ngfxe_xlat_c55x::{C55x, Ports, origin};

use crate::fabric::Fab;
use crate::node::TikuNode;

/// The DSPs' internal RAM as the translator's fast path has it.
pub type DspRam = Ram80K;

/// The desktop's executor, compiling on `spawn`'s threads (the host's, as the builder lent them) when given, else on the
/// machine's.
#[cfg(not(target_arch = "wasm32"))]
fn dsp_executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
    stands: u32,
) -> Result<ngfxe_xlat_native::Native<C55x<DspRam>>, String> {
    let _ = stands;
    let opts = ngfxe_xlat_native::NativeOptions::default();
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor, blocks made on the second worker when the worker's script started
/// one (`crate::xlat_maker`), else in the core's worker.
#[cfg(target_arch = "wasm32")]
fn dsp_executor(
    spawn: Option<&ngfxe_emu_core::build::Spawner>,
    stands: u32,
) -> Result<ngfxe_xlat_wasm::exec::WasmExec<C55x<DspRam>, ngfxe_xlat_wasm::js::JsHost<C55x<DspRam>>>, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<C55x<DspRam>>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        host,
        ngfxe_xlat_wasm::exec::WasmOptions {
            here_after: stands,
            ..ngfxe_xlat_wasm::exec::WasmOptions::default()
        },
    ))
}

/// The places a DSP's translator has taken ([`Counted`]), read beside it.
pub(crate) type Places = Arc<AtomicU32>;

/// An executor and the places its tables have taken. A block it compiled has one, and one for every link it may be given;
/// it keeps them when it is dropped, so the tables grow with every block ever made and give nothing back before the
/// executor goes. A block told of ([`TikuNode::warm_dsp`]) counts as one more. With what the block's record holds
/// beside the tables a place takes about a kilobyte.
struct Counted<E> {
    exec: E,
    /// The links a chain point holds ([`Caps::link_ways`]), asked once.
    ways: usize,
    places: Places,
}

impl<E: Executor<C55x<DspRam>>> Counted<E> {
    /// `exec`, which has compiled nothing yet, its places told in `places`.
    fn new(exec: E, places: Places) -> Counted<E> {
        let ways = usize::from(exec.caps().link_ways);
        Counted { exec, ways, places }
    }

    /// The places of `f`'s block taken.
    fn take(&self, f: &Func) {
        let n = u32::try_from(1 + f.chains.len() * self.ways).unwrap_or(u32::MAX);
        self.places.fetch_add(n, Ordering::Relaxed);
    }
}

impl<E: Executor<C55x<DspRam>>> Executor<C55x<DspRam>> for Counted<E> {
    type Code = E::Code;
    #[inline]
    fn caps(&self) -> Caps {
        self.exec.caps()
    }
    fn compile(&mut self, f: &Func) -> E::Code {
        self.take(f);
        self.exec.compile(f)
    }
    #[inline]
    fn ready(&mut self, code: &E::Code) -> bool {
        self.exec.ready(code)
    }
    #[inline]
    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_, C55x<DspRam>>) -> u16 {
        self.exec.run(code, ctx)
    }
    #[inline]
    fn handle(&self, code: &E::Code) -> u64 {
        self.exec.handle(code)
    }
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.exec.report(out)
    }
    #[inline]
    fn set_link(&mut self, code: &E::Code, point: usize, way: usize, link: Option<Link<'_, E::Code>>) {
        self.exec.set_link(code, point, way, link);
    }
    fn make_away(&mut self, id: u64, job: Job<<C55x<DspRam> as Guest>::Block>) -> bool {
        self.exec.make_away(id, job)
    }
    fn made(&mut self, out: &mut Vec<MadeBack<<C55x<DspRam> as Guest>::Block, E::Code>>) {
        let n = out.len();
        self.exec.made(out);
        for m in &out[n..] {
            if let (_, Made::Block(b, _), Some(_)) = m {
                self.take(&b.func);
            }
        }
    }
    #[inline]
    fn whole(&mut self, on: bool) {
        self.exec.whole(on);
    }
    fn make_copied(
        &mut self,
        id: u64,
        copied: &<C55x<DspRam> as Guest>::Copied,
        job: &dyn Fn() -> Made<<C55x<DspRam> as Guest>::Block>,
    ) -> bool {
        self.exec.make_copied(id, copied, job)
    }
    #[inline]
    fn in_flight(&self) -> usize {
        self.exec.in_flight()
    }
    fn settle(&mut self, budget_us: u64) -> usize {
        self.exec.settle(budget_us)
    }
}

/// The meetings of an address before its block is made, unless the executor names its own count: the UPP node's.
const HOT: u32 = 1_024;

/// The meetings of a DSP's address before its block is made, fewer than both executors' own 1,024: much of TIKU's DSP
/// code is warm rather than hot \[C: under load, a held call's 10 guest seconds took 2 to 23 % less wall time at 128
/// than at 1,024 natively in three sets of runs and 8.7 % less in Chrome, paired by round; the race 4.5 % and 9.8 %
/// less, the games and the start about the same; twice the C-DSP's blocks made, the browser's maker busy 0.3 s more\].
const DSP_HOT: Option<u32> = Some(128);

/// The DSP whose bus carries TI's hardware extensions (`Fab::copr`: the A-DSP, the second): its translator takes their
/// bundles into blocks (`FrontOptions::copr`), the coprocessor called through [`FabPorts`].
const COPR_DSP: usize = 1;

/// The NOR's first bytes, which the running firmware is known by in a profile ([`TikuNode::dsp_xlat_profile`]): the
/// MCU image's header, with its stored checksum and its ends, and code after it. The phone writes far above them.
const FIRMWARE_BYTES: usize = 0x1_0000;

/// The blocks a part of a profile names ([`TikuNode::dsp_profile_since`]).
pub(crate) fn blocks_in(part: &[u8]) -> u64 {
    u64::from(ngfxe_xlat_c55x::phone_profile::entries_of(part))
}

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

/// What one DSP's translator is made with ([`translator`]).
struct Asked {
    /// The hardware extensions' bundles in blocks: its bus carries them.
    copr: bool,
    /// Blocks for runs apart: the DSP's windows' first runs may run in them (the C-DSP's, `crate::dsps_apart`; their
    /// write guards mind the granules such a run has not saved).
    apart: bool,
    /// Its fetches from plain memory charged in the code ([`crate::levers::DSP_PLAIN_FETCH`]).
    plain_fetch: bool,
    /// A useless block tried before it is dropped ([`crate::levers::DSP_CLOSE_TRIAL`]).
    close_trial: bool,
    /// A conditional repeat's failing pass made in the code ([`crate::levers::DSP_FAILING_PASS`]).
    failing_pass: bool,
    /// Checks of a register wider than 32 bits made by links in the code ([`crate::levers::DSP_WIDE_CHECKS`]).
    wide_checks: bool,
    /// The dispatcher's own ways on followed in the executor's run ([`crate::levers::DSP_LOOK`]).
    look: bool,
    /// The blocks being made at once, at most ([`crate::levers::XLAT_MAKINGS`]).
    makings: u32,
    /// The port whose polls are left to the core, which passes them as time ([`crate::levers::DSP_WAITS`]).
    waits: Option<u16>,
}

/// A translator over `exec` for a DSP core of knobs `cfg`, the words `slow` marked slow: run-ahead's budget in cycles, a port
/// access in a block's first bundle only, another page's words read in any bundle and as long words (`BusRules::FAR_READS`:
/// a read is no event, and [`FabPorts`] refuses one the bus would count, refuse or stall), a waited end's waits taken in
/// the block (`BusRules::WAITS_IN_CODE`: [`FabPorts`] holds every access's waits), another page's words written
/// (`BusRules::FAR_WRITES`: [`FabPorts`] writes a plain store of the DSP's own memory alone), and what `asked` adds.
fn translator<E: Executor<C55x<DspRam>>>(
    exec: E,
    cfg: &Config,
    slow: &[(u32, u32)],
    hot: Option<u32>,
    asked: &Asked,
) -> Dispatcher<E, DspRam> {
    let hot = hot.or(exec.caps().hot).unwrap_or(HOT);
    let mut rules = BusRules::ALL;
    for (on, rule) in [
        (asked.plain_fetch, BusRules::PLAIN_FETCH),
        (asked.failing_pass, BusRules::FAILING_PASS),
    ] {
        if on {
            rules = rules.with(rule);
        }
    }
    let mut x = Dispatcher::of(
        exec,
        DispatchOptions {
            front: FrontOptions {
                cost: cfg.cost,
                unit: Unit::Cycles,
                icache: cfg.icache == ICacheModel::Lead3,
                io: IoMode::FirstBundle,
                link_rechecks: true,
                copr: asked.copr,
                // the C-DSP's runs apart: its write guards mind the granules such a run has not saved
                bus: if asked.apart {
                    rules.with(BusRules::PRIVATE_RUNS)
                } else {
                    rules
                },
                poll_port: asked.waits,
                ..FrontOptions::default()
            },
            hot,
            close_trial: asked.close_trial,
            wide_checks: asked.wide_checks,
            look_far: asked.look,
            makings: asked.makings,
            ..DispatchOptions::default()
        },
    );
    for &(lo, hi) in slow {
        x.mark_slow(lo, hi);
    }
    x
}

impl TikuNode {
    /// Sets DSP `k`'s translator to one over `exec`, its blocks made after `hot` meetings (the executor's count or the
    /// node's without one); `false` without the DSPs or where a DSP's internal RAM cannot be lent whole. Not state.
    pub fn use_dsp_executor<E>(&mut self, k: usize, exec: E, hot: Option<u32>) -> bool
    where
        E: Executor<C55x<DspRam>> + XlatSend + 'static,
        E::Code: XlatSend,
    {
        let Some(a) = self.dsps.as_deref_mut().and_then(|d| d.get_mut(k)) else {
            return false;
        };
        let d = &self.fab.dsps[k & 1];
        if self.fab.stores.bytes(d.iram).len() < DspRam::WINDOW_BYTES {
            return false;
        }
        let x: DspXlat<Fab> = Box::new(translator(
            exec,
            a.agent.core().config(),
            &slow_words(d),
            hot,
            &Asked {
                copr: k == COPR_DSP,
                apart: k == crate::dsp_views::CDSP,
                plain_fetch: self.fab.levers.dsp_plain_fetch,
                close_trial: self.fab.levers.dsp_close_trial,
                failing_pass: self.fab.levers.dsp_failing_pass,
                wide_checks: self.fab.levers.dsp_wide_checks,
                look: self.fab.levers.dsp_look,
                makings: self.fab.levers.xlat_makings.dsps,
                waits: (k == crate::dsp_views::CDSP && self.fab.levers.dsp_waits)
                    .then(|| crate::dsps_apart::devices::waits::counter_port(d))
                    .flatten(),
            },
        ));
        a.xlat = Some(x);
        true
    }

    /// Turns the plain fetches (`dsp-xlat.plain-fetch`) on or off: the DSPs' translators begin anew, with no block made
    /// under the other setting. Whether they are as asked.
    pub(crate) fn set_plain_fetch(&mut self, on: bool) -> bool {
        self.fab.levers.dsp_plain_fetch = on;
        self.dsp_xlat_anew()
    }

    /// Turns the trial of a block about to be dropped (`dsp-xlat.close-trial`) on or off, the DSPs' translators
    /// beginning anew. Whether they are as asked.
    pub(crate) fn set_close_trial(&mut self, on: bool) -> bool {
        self.fab.levers.dsp_close_trial = on;
        self.dsp_xlat_anew()
    }

    /// Turns a conditional repeat's failing pass in the code (`dsp-xlat.failing-pass`) on or off, the DSPs' translators
    /// beginning anew. Whether they are as asked.
    pub(crate) fn set_failing_pass(&mut self, on: bool) -> bool {
        self.fab.levers.dsp_failing_pass = on;
        self.dsp_xlat_anew()
    }

    /// Turns links that check a register wider than 32 bits (`dsp-xlat.wide-checks`) on or off, the DSPs' translators
    /// beginning anew. Whether they are as asked.
    pub(crate) fn set_wide_checks(&mut self, on: bool) -> bool {
        self.fab.levers.dsp_wide_checks = on;
        self.dsp_xlat_anew()
    }

    /// Turns the run loop's wider lookup (`dsp-xlat.look`) on or off, the DSPs' translators beginning anew. Whether they
    /// are as asked.
    pub(crate) fn set_dsp_look(&mut self, on: bool) -> bool {
        self.fab.levers.dsp_look = on;
        self.dsp_xlat_anew()
    }

    /// Sets the steps the waiting blocks' stand-ins run before their blocks are compiled at once (`xlat-stands`): the
    /// MCU's translator and the DSPs' begin anew where theirs change. Whether they are as asked.
    pub(crate) fn set_stands(&mut self, to: crate::levers::Stands) -> bool {
        let was = core::mem::replace(&mut self.fab.levers.xlat_stands, to);
        self.counts_moved(was, to)
    }

    /// Sets the blocks each translator has made at once at most (`xlat-makings`), as [`TikuNode::set_stands`] does the
    /// steps.
    pub(crate) fn set_makings(&mut self, to: crate::levers::Stands) -> bool {
        let was = core::mem::replace(&mut self.fab.levers.xlat_makings, to);
        self.counts_moved(was, to)
    }

    /// The translators whose count moved from `was` to `to` begun anew; whether they are.
    fn counts_moved(&mut self, was: crate::levers::Stands, to: crate::levers::Stands) -> bool {
        let mode = self.mcu_xlat_mode();
        let mcu = was.mcu == to.mcu || {
            let off = self.set_mcu_xlat(crate::mcu_xlat_setup::McuXlatMode::Off);
            off.and_then(|()| self.set_mcu_xlat(mode)).is_ok()
        };
        let dsps = was.dsps == to.dsps || self.dsp_xlat_anew();
        mcu && dsps
    }

    /// The DSPs' translators that are on, begun anew under the switches as they stand, warm where they were. Whether
    /// they are.
    pub(crate) fn dsp_xlat_anew(&mut self) -> bool {
        (0..2).all(|k| {
            let Some(profile) = self.dsp_profile(k) else {
                return true;
            };
            let on = self.own_dsp_xlat(k);
            let _ = self.warm_dsp(k, &profile);
            on
        })
    }

    /// Gives DSP `k` a translator over the host's own executor, with no block made and none of its places taken.
    /// Whether there is one.
    fn own_dsp_xlat(&mut self, k: usize) -> bool {
        let places = Places::default();
        self.dsp_places[k & 1] = Arc::clone(&places);
        match dsp_executor(self.spawn.as_ref(), self.fab.levers.xlat_stands.dsps) {
            Ok(exec) => self.use_dsp_executor(k, Counted::new(exec, places), DSP_HOT),
            Err(why) => {
                self.xlat_refused = Some(why);
                false
            }
        }
    }

    /// The places DSP `k`'s translator has taken ([`Counted`]).
    pub(crate) fn dsp_places(&self, k: usize) -> u32 {
        self.dsp_places[k & 1].load(Ordering::Relaxed)
    }

    /// DSP `k`'s translator begun anew, the old one's memory given back first. It is told of none of the blocks that one
    /// made: it would make each at its next meeting, those of a call's start among them, and be as full again within a
    /// minute. Without an executor for it the interpreter goes on.
    pub(crate) fn dsp_xlat_afresh(&mut self, k: usize) {
        if let Some(a) = self.dsps.as_deref_mut().and_then(|d| d.get_mut(k)) {
            a.xlat = None;
        }
        let _ = self.own_dsp_xlat(k);
    }

    /// DSP `k`'s translator, when one is set.
    fn dsp_translator(&mut self, k: usize) -> Option<&mut DspXlat<Fab>> {
        self.dsps.as_deref_mut()?.get_mut(k)?.xlat.as_mut()
    }

    /// The bytes the running firmware is known by ([`FIRMWARE_BYTES`]).
    fn firmware_bytes(&self) -> &[u8] {
        let nor = self.fab.stores.bytes(self.fab.ids.nor);
        nor.get(..FIRMWARE_BYTES).unwrap_or(nor)
    }

    /// What both DSPs' translators translated, for a later session's warm start of the same firmware
    /// (`ngfxe_xlat_c55x::phone_profile`), when they are set. Not state.
    #[must_use]
    pub fn dsp_xlat_profile(&self) -> Option<Vec<u8>> {
        let parts = [self.dsp_profile(0)?, self.dsp_profile(1)?];
        Some(phone_profile_bytes(self.firmware_bytes(), &parts))
    }

    /// DSP `k`'s part of the profile, when its translator is set (`ngfxe_xlat_c55x::cache::profile_bytes`).
    pub(crate) fn dsp_profile(&self, k: usize) -> Option<Vec<u8>> {
        Some(self.dsps.as_deref()?.get(k)?.xlat.as_deref()?.profile())
    }

    /// What DSP `k`'s translator has made since the same DSP's in another node was told of it
    /// (`Blocks::profile_since`), at most `most` bytes; empty without one.
    pub(crate) fn dsp_profile_since(&self, k: usize, told: &mut Option<usize>, most: usize) -> Vec<u8> {
        let x = self.dsps.as_deref().and_then(|d| d.get(k)?.xlat.as_deref());
        x.map(|x| x.profile_since(told, most)).unwrap_or_default()
    }

    /// Warms each DSP's translator from its part of an earlier session's profiles ([`TikuNode::dsp_xlat_profile`]'s,
    /// back to back): the blocks it names are made at their first meeting. Whether one was taken; another firmware's, a
    /// damaged one or a single DSP's is not. Not state.
    pub fn warm_dsp_xlat(&mut self, profile: &[u8]) -> bool {
        let Some(parts) = phone_profile_parts::<2>(profile, self.firmware_bytes()) else {
            return false;
        };
        let mut taken = false;
        for (k, part) in parts.iter().enumerate() {
            taken |= self.warm_dsp(k, part);
        }
        taken
    }

    /// Warms DSP `k`'s translator from its part of a profile ([`TikuNode::dsp_profile`]); whether it was taken.
    pub(crate) fn warm_dsp(&mut self, k: usize, part: &[u8]) -> bool {
        if self.dsp_translator(k).is_none_or(|x| !x.warm_from(part)) {
            return false;
        }
        let n = u32::try_from(blocks_in(part)).unwrap_or(u32::MAX);
        self.dsp_places[k & 1].fetch_add(n, Ordering::Relaxed);
        true
    }

    /// Turns the DSPs' translators on (the desktop executor's, compiling on the host's threads when it lent them) or off.
    /// Whether they are as asked: `false` for a host the executor does not know, which interprets.
    pub fn set_dsp_xlat(&mut self, on: bool) -> bool {
        if !on {
            for a in self.dsps.as_deref_mut().into_iter().flatten() {
                a.xlat = None;
            }
            return true;
        }
        (0..2).all(|k| {
            if self.dsps.as_deref().is_some_and(|d| d[k].xlat.is_some()) {
                return true;
            }
            self.own_dsp_xlat(k)
        })
    }

    /// The report of DSP `k`'s translator, when one is set.
    #[must_use]
    pub fn dsp_xlat_report(&self, k: usize) -> Option<String> {
        let x = self.dsps.as_deref()?.get(k)?.xlat.as_deref()?;
        let mut s = String::new();
        let _ = x.report(&mut s);
        Some(s)
    }
}

/// The running DSP's internal RAM, lent to a block whole; its ports reach the rest meanwhile, and no port access touches the
/// internal RAM (the megacell's DMA moves its words at a device phase).
impl Ram for Fab {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let id = self.dsps[self.dsp_index()].iram;
        let mut ram = self.stores.lend(id);
        if ram.len() >= DspRam::WINDOW_BYTES {
            f(&mut ram, &mut FabPorts { fab: self, wait: 0 });
        }
        self.stores.put_back(id, ram);
    }

    /// The block's reads and writes of the internal RAM, counted as the bus counts them (the counts are state).
    fn counted(&mut self, reads: u64, writes: u64) {
        let k = self.dsp_index();
        let c = self.dsps[k].views[MEM].counters_mut();
        c.n_reads = c.n_reads.wrapping_add(reads);
        c.n_writes = c.n_writes.wrapping_add(writes);
    }
}

/// A block's ports over the fabric: the interpreter's own calls for the running DSP, and the waits they met, held for the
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
}

impl Ports for FabPorts<'_> {
    /// Every port answers on this node: a block's register or the RHEA's latch. In a private run (`crate::dsps_apart`)
    /// only a quiet one, where its switch is on (`Fab::apart_block_io`); at any other the block leaves with nothing done,
    /// and the interpreter's bundle stops before the port.
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        if self.fab.apart.on {
            if !(self.fab.levers.apart_reads || self.fab.levers.apart_radio) {
                return (0, Access::Refused);
            }
            return match self.fab.apart_block_io(port, None, at) {
                Some(v) => (v, self.done()),
                None => (0, Access::Refused),
            };
        }
        match C55xBus::io_read(self.fab, port, origin(at)) {
            Ok(v) => (v, self.done()),
            Err(_) => (0, Access::Refused),
        }
    }

    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        if self.fab.apart.on {
            if self.fab.levers.apart_radio && self.fab.apart_block_io(port, Some(value), at).is_some() {
                return self.done();
            }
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

    /// A plain store of the running DSP's own memory (`Fab::dsp_write_refused` lets nothing else through), as the
    /// interpreter's write makes it, then its waits.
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

    /// The A-DSP's hardware extensions: the bus's own call, as the interpreter makes it (`Fab::copr`; `None` for the
    /// C-DSP, which has none).
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        C55xBus::copr(self.fab, op)
    }
}
