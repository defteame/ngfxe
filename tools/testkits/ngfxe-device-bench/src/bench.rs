// SPDX-License-Identifier: MPL-2.0

//! The bench: a context, its recording fabric, and a model's accesses through the device bracket (a raise from inside
//! the access is deferred and drained into the fabric after it).

use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Ctx, Diag, Effects, FaultPolicy, MasterId, Origin, Time,
    Timed, Width,
};

use crate::Recorder;

/// One model's bench: a context named by the test and its fabric, and the master, space, origin and attributes every
/// access carries, which a test sets.
///
/// **When an access happens**: at the bench's own master time [`Bench::t`] (zero until a test sets it or
/// [`Bench::advance`] moves it), or — once [`Bench::ticks`] names a node's tick — at the context's `now` in that
/// node's ticks.
pub struct Bench {
    /// The context.
    pub cx: Ctx,
    /// Its fabric: what every bracket and drain applied.
    pub fab: Recorder,
    /// The program counter every access carries.
    pub pc: u32,
    /// The link register every access carries.
    pub lr: u32,
    /// The processor mode every access carries.
    pub mode: u8,
    /// The attributes every access carries: the CPU's unless a test sets others (a DMA's, none).
    pub attrs: AccessAttrs,
    /// The master every access carries: the MCU unless a test drives a block's DSP side ([`Bench::as_dsp`]).
    pub master: MasterId,
    /// The address space every access carries: the MCU's data, or a DSP's I/O.
    pub space: AddrSpace,
    /// The master time every access carries while no node tick is named ([`Bench::ticks`]).
    pub t: u64,
    /// Master ticks per node tick, once named: an access then happens at the context's `now` in them.
    per_tick: Option<u64>,
    /// Whether every access is held to no abort (under the abort policy: [`Bench::strict`]).
    strict: bool,
    /// Whether a read is masked to its access's width.
    masked: bool,
}

impl Bench {
    /// A bench whose context is named `name`: the MCU's CPU accesses to its data space from a zero origin, at master
    /// time zero, under the context's default fault policy.
    pub fn new(name: &'static str) -> Bench {
        Bench {
            cx: Ctx::new(name),
            fab: Recorder::default(),
            pc: 0,
            lr: 0,
            mode: 0,
            attrs: AccessAttrs::CPU,
            master: MasterId::MCU,
            space: AddrSpace::Data,
            t: 0,
            per_tick: None,
            strict: false,
            masked: false,
        }
    }

    /// From here on an access happens at the context's `now`, a node tick of `master_per_tick` master ticks.
    #[must_use]
    pub fn ticks(mut self, master_per_tick: u64) -> Bench {
        self.per_tick = Some(master_per_tick);
        self
    }

    /// Every access from `pc`, `lr`, in `mode`: a real call site, where a test asserts the lines that name it.
    #[must_use]
    pub fn origin(mut self, pc: u32, lr: u32, mode: u8) -> Bench {
        self.pc = pc;
        self.lr = lr;
        self.mode = mode;
        self
    }

    /// Under the abort policy (an access no register declares would abort), each access held to no abort.
    #[must_use]
    pub fn strict(mut self) -> Bench {
        self.cx.fx.set_fault_policy(FaultPolicy::Abort);
        self.strict = true;
        self
    }

    /// Every read masked to its access's width, as the bus hands it on.
    #[must_use]
    pub fn masked(mut self) -> Bench {
        self.masked = true;
        self
    }

    /// From here on the accesses are a DSP's: its master `dsp` and its I/O space (a block's DSP side on its RHEA dual
    /// view).
    pub fn as_dsp(&mut self, dsp: MasterId) -> &mut Bench {
        self.master = dsp;
        self.space = AddrSpace::Io;
        self
    }

    /// From here on the accesses are the MCU's again.
    pub fn as_mcu(&mut self) -> &mut Bench {
        self.master = MasterId::MCU;
        self.space = AddrSpace::Data;
        self
    }

    /// The master time an access carries now.
    fn time(&self) -> Time {
        match self.per_tick {
            Some(n) => Time(self.cx.now * n),
            None => Time(self.t),
        }
    }

    /// An access at `off` of `size` bytes (1, 2 or 4), stamped with the bench's time, master, space, origin and
    /// attributes.
    pub fn access(&self, off: u32, size: u8, kind: AccessKind) -> Access {
        let ac = AccessCtx {
            master: self.master,
            origin: Origin {
                pc: self.pc,
                lr: self.lr,
                mode: self.mode,
            },
            attrs: self.attrs,
            time: self.time(),
        };
        Access::new(
            &ac,
            self.space,
            off,
            Width::from_bytes(size).expect("a width of 1, 2 or 4"),
            kind,
        )
    }

    /// A read of `size` bytes at `off` through the device bracket, with the handler `f`.
    pub fn rd_with(&mut self, off: u32, size: u8, f: impl FnOnce(&Access, &mut Effects) -> u32) -> u32 {
        let a = self.access(off, size, AccessKind::Read);
        let v = self.cx.bracket(false, &mut self.fab, |fx| f(&a, fx));
        if self.strict {
            assert!(self.cx.fx.take_abort().is_none(), "+0x{off:03X} read aborted");
        }
        if self.masked { v & a.width.value_mask() } else { v }
    }

    /// A write of `v`, `size` bytes at `off`, through the device bracket, with the handler `f`.
    pub fn wr_with(&mut self, off: u32, size: u8, v: u32, f: impl FnOnce(&Access, u32, &mut Effects)) {
        let a = self.access(off, size, AccessKind::Write);
        self.cx.bracket(true, &mut self.fab, |fx| f(&a, v, fx));
        if self.strict {
            assert!(self.cx.fx.take_abort().is_none(), "+0x{off:03X} write aborted");
        }
    }

    /// A device read of `size` bytes through the bracket.
    pub fn rd<D: Device + ?Sized>(&mut self, d: &mut D, off: u32, size: u8) -> u32 {
        self.rd_with(off, size, |a, fx| d.read(a, fx))
    }

    /// A device write of `size` bytes through the bracket.
    pub fn wr<D: Device + ?Sized>(&mut self, d: &mut D, off: u32, size: u8, v: u32) {
        self.wr_with(off, size, v, |a, v, fx| d.write(a, v, fx));
    }

    /// A halfword read (most UPP blocks).
    pub fn rd16<D: Device + ?Sized>(&mut self, d: &mut D, off: u32) -> u32 {
        self.rd(d, off, 2)
    }

    /// A halfword write.
    pub fn wr16<D: Device + ?Sized>(&mut self, d: &mut D, off: u32, v: u32) {
        self.wr(d, off, 2, v);
    }

    /// A word read.
    pub fn rd32<D: Device + ?Sized>(&mut self, d: &mut D, off: u32) -> u32 {
        self.rd(d, off, 4)
    }

    /// A word write.
    pub fn wr32<D: Device + ?Sized>(&mut self, d: &mut D, off: u32, v: u32) {
        self.wr(d, off, 4, v);
    }

    /// The bench's master time to `t`, the timed model brought there and what it raised applied.
    pub fn advance<T: Timed + ?Sized>(&mut self, d: &mut T, t: u64) {
        self.t = t;
        d.advance(Time(t), &mut self.cx);
        self.drain();
    }

    /// Applies whatever the context queued outside a bracket to the fabric.
    pub fn drain(&mut self) {
        self.cx.drain(&mut self.fab);
    }

    /// The refusals counted: unknown reads and writes, reserved accesses, write-only reads, read-only writes.
    pub fn refused(&self) -> (u64, u64, u64, u64, u64) {
        let c = self.cx.fx.counters();
        (
            c.n_unknown_reads,
            c.n_unknown_writes,
            c.n_reserved_access,
            c.n_wo_reads,
            c.n_ro_writes,
        )
    }

    /// Every diagnostic raised since the last call, as the run prints it.
    pub fn lines(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.cx.fx.drain_diags(|d| out.push(d.to_string()));
        out
    }

    /// The lines the models reported since the last call (their `Diag::Line`s alone, the refusals' diagnostics left
    /// out), oldest first.
    pub fn said(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.cx.fx.drain_diags(|d| {
            if let Diag::Line { text, .. } = d {
                out.push(text);
            }
        });
        out
    }
}
