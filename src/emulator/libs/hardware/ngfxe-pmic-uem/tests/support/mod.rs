// SPDX-License-Identifier: MPL-2.0

//! The device tests' machine: a context, a fabric that records what reaches it, and the UEMs, each bound to a
//! `(callback, ctx_id)` pair. The bench routes each scheduler event to its instance, never through a global.

#![allow(dead_code, reason = "each test file uses its own subset of the bench")]

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_emu_core::{AccessCtx, BusChange, CallbackId, Ctx, EffectSink, NetId, Origin, ResetKind, Time};
use ngfxe_pmic_uem::{Backend, Transfer, Uem, UemPorts, reg_bits, uemek};

pub(crate) mod desc;

/// One MCU tick per microsecond, an arbitrary clock (every deadline is written `N * TPS`).
pub(crate) const TPS: u64 = 1_000_000;
/// The bench's watchdog callback id.
pub(crate) const CB_WDOG: CallbackId = CallbackId(1);
/// The fabric source the SoC wires UEMINT to, CTSI 0x400; the UEM treats it as opaque.
pub(crate) const UEMINT_SRC: NetId = NetId(0x400);

/// The fabric as the UEM sees it: counts raises and lowers, the last source, the level they imply.
#[derive(Default, Debug)]
pub(crate) struct Sink {
    /// Raises.
    pub(crate) n: u32,
    /// Lowers.
    pub(crate) n_lower: u32,
    /// The last source.
    pub(crate) last: u16,
    /// The level the raises and lowers imply.
    pub(crate) level: bool,
}

impl EffectSink for Sink {
    fn raise(&mut self, net: NetId) {
        self.n += 1;
        self.last = net.0;
        self.level = true;
    }
    fn lower(&mut self, net: NetId) {
        self.n_lower += 1;
        self.last = net.0;
        self.level = false;
    }
    fn bus_change(&mut self, _: BusChange) {}
}

/// The access context of a CBUS transfer from the store at `pc`.
pub(crate) fn ac(pc: u32) -> AccessCtx {
    AccessCtx {
        origin: Origin {
            pc,
            lr: pc.wrapping_add(4),
            mode: 0,
        },
        ..AccessCtx::harness(Time(0))
    }
}

/// A CBUS transfer to register `reg` at its declared width.
pub(crate) fn xfer(reg: u8, pc: u32) -> Transfer {
    Transfer {
        origin: ac(pc),
        device: 1,
        reg,
        bits: reg_bits(reg),
    }
}

/// A CBUS transfer to the second device's register `reg` at its declared width (8 bits for one it does not declare).
pub(crate) fn xfer2(reg: u8, pc: u32) -> Transfer {
    Transfer {
        origin: ac(pc),
        device: uemek::SECOND_DEVICE,
        reg,
        bits: match uemek::reg_bits(reg) {
            0 => 8,
            b => b,
        },
    }
}

/// One machine holding UEMs.
pub(crate) struct Bench {
    /// The context.
    pub(crate) ctx: Ctx,
    /// The UEMs, instance `i` bound to `(CB_WDOG, i)`.
    pub(crate) uem: Vec<Uem>,
    /// The fabric.
    pub(crate) sink: Sink,
}

impl Bench {
    /// A machine of `n_uem` UEMs at `TPS`, each bound, in the given watchdog mode, reset at power-on.
    pub(crate) fn new(name: &'static str, n_uem: u16, destructive: bool) -> Bench {
        Bench::with_tps(name, n_uem, destructive, TPS)
    }

    /// As [`Bench::new`] at another clock.
    pub(crate) fn with_tps(name: &'static str, n_uem: u16, destructive: bool, tps: u64) -> Bench {
        Bench::of(Backend::UemkEdge, name, n_uem, destructive, tps)
    }

    /// As [`Bench::new`] with UEMs of another register model.
    pub(crate) fn with_backend(backend: Backend, name: &'static str, n_uem: u16, destructive: bool) -> Bench {
        Bench::of(backend, name, n_uem, destructive, TPS)
    }

    fn of(backend: Backend, name: &'static str, n_uem: u16, destructive: bool, tps: u64) -> Bench {
        let mut ctx = Ctx::new(name);
        ctx.sched.register(CB_WDOG, "uem_wdog").unwrap();
        let mut uem = Vec::new();
        for i in 0..n_uem {
            let mut u = Uem::new(backend, tps).unwrap();
            u.destructive_watchdog = destructive; // after new
            u.bind_timer(CB_WDOG, i);
            u.reset(ResetKind::PowerOn, &mut ctx);
            uem.push(u);
        }
        let mut b = Bench {
            ctx,
            uem,
            sink: Sink::default(),
        };
        b.drain();
        b
    }

    /// Applies whatever tick-context code queued (as if at once: nothing observes the fabric in between).
    pub(crate) fn drain(&mut self) {
        self.ctx.drain(&mut self.sink);
    }

    /// A CBUS read of UEM 0's register `reg` at its declared width.
    pub(crate) fn rd(&mut self, reg: u8, pc: u32) -> u32 {
        self.rd_on(0, reg, pc)
    }

    /// A CBUS read of instance `i`.
    pub(crate) fn rd_on(&mut self, i: usize, reg: u8, pc: u32) -> u32 {
        self.uem[i].cbus_read(&mut self.ctx, &mut self.sink, &mut (), &xfer(reg, pc))
    }

    /// A CBUS write to UEM 0.
    pub(crate) fn wr(&mut self, reg: u8, v: u32, pc: u32) {
        self.wr_on(0, reg, v, pc);
    }

    /// A CBUS write to instance `i`.
    pub(crate) fn wr_on(&mut self, i: usize, reg: u8, v: u32, pc: u32) {
        self.uem[i].cbus_write(&mut self.ctx, &mut self.sink, &mut (), &xfer(reg, pc), v);
    }

    /// A CBUS read of UEM 0's second device's register `reg` at its declared width (a UEMEK's device 2).
    pub(crate) fn rd2(&mut self, reg: u8, pc: u32) -> u32 {
        let t = xfer2(reg, pc);
        self.uem[0].cbus_read(&mut self.ctx, &mut self.sink, &mut (), &t)
    }

    /// A CBUS write to UEM 0's second device.
    pub(crate) fn wr2(&mut self, reg: u8, v: u32, pc: u32) {
        let t = xfer2(reg, pc);
        self.uem[0].cbus_write(&mut self.ctx, &mut self.sink, &mut (), &t, v);
    }

    /// A raw CBUS read (device, bits as given).
    pub(crate) fn cbus_read(&mut self, device: u8, reg: u8, bits: u8, pc: u32) -> u32 {
        let t = Transfer {
            origin: ac(pc),
            device,
            reg,
            bits,
        };
        self.uem[0].cbus_read(&mut self.ctx, &mut self.sink, &mut (), &t)
    }

    /// A raw CBUS write.
    pub(crate) fn cbus_write(&mut self, i: usize, device: u8, reg: u8, bits: u8, v: u32, pc: u32) {
        let t = Transfer {
            origin: ac(pc),
            device,
            reg,
            bits,
        };
        self.uem[i].cbus_write(&mut self.ctx, &mut self.sink, &mut (), &t, v);
    }

    /// Fires every due scheduler event with the bench's routing (`CB_WDOG` to its UEM); returns how many fired.
    pub(crate) fn run_due(&mut self) -> u32 {
        self.run_due_with(&mut ())
    }

    /// As [`Bench::run_due`], the watchdog's power-offs reaching `ports`.
    pub(crate) fn run_due_with<P: UemPorts>(&mut self, ports: &mut P) -> u32 {
        let (ctx, uems) = (&mut self.ctx, &mut self.uem);
        let n = ctx.run_due(|cx, e| {
            if e.cb == CB_WDOG
                && let Some(u) = uems.get_mut(usize::from(e.ctx_id))
            {
                u.wdog_service(cx, ports);
            }
        });
        self.drain();
        n
    }

    /// The deferred posts made so far (`ctx.n_defer_posted`).
    pub(crate) fn posted(&self) -> u64 {
        self.ctx.fx.counters().n_defer_posted
    }

    /// The deferred items drained so far.
    pub(crate) fn drained(&self) -> u64 {
        self.ctx.fx.counters().n_defer_drained
    }

    /// The diagnostic lines printed so far, as text.
    pub(crate) fn lines(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.ctx.drain_diags(|d| out.push(d.to_string()));
        out
    }

    /// The section round trip a device test ends with. Every UEM is saved, loaded into a twin with the same build facts
    /// ([`built_like`]) and saved again byte for byte; the twin then reads as the original (every register through the
    /// pure peek, the pending interrupts, UEMINT, the due time). The context round-trips too, unless an abort is
    /// latched (a context refuses to save then).
    pub(crate) fn round_trip_at_end(&mut self) {
        let now = self.ctx.now;
        for u in &mut self.uem {
            let mut twin = built_like(u);
            let _ = round_trip_bytes("uem", u, &mut twin);
            for reg in 0..32u32 {
                assert_eq!(
                    twin.peek_at(now, reg << 1),
                    u.peek_at(now, reg << 1),
                    "register {reg:#04x} after the round trip"
                );
            }
            assert_eq!(twin.int_pending(), u.int_pending());
            assert_eq!(twin.int_line(), u.int_line());
            assert_eq!(twin.tick_due(), u.tick_due());
            if u.uemek().is_some() {
                let _ = round_trip_bytes(
                    "uem.uemek",
                    u.uemek_mut().expect("a UEMEK"),
                    twin.uemek_mut().expect("a UEMEK twin"),
                );
                assert_eq!(twin.uemek(), u.uemek());
                assert_eq!(twin.lights(), u.lights());
            }
        }
        if self.ctx.fx.pending_abort().is_none() {
            let mut twin = Ctx::new("round-trip-twin");
            twin.sched.register(CB_WDOG, "uem_wdog").unwrap();
            let _ = round_trip_bytes("ctx", &mut self.ctx, &mut twin);
        }
    }
}

/// A UEM built as `u` was: the same backend and every build fact (the security response, the board's levels and
/// status bits, the versions, UEMINT's wiring, the clock, the watchdog's callback, scheduler id and mode).
pub(crate) fn built_like(u: &Uem) -> Uem {
    let mut t = Uem::new(u.backend(), u.ticks_per_second).unwrap();
    t.secr = u.secr;
    t.status_set = u.status_set;
    t.status_clear = u.status_clear;
    t.version_r = u.version_r;
    t.version_1a = u.version_1a;
    t.int_wired = u.int_wired;
    t.int_source = u.int_source;
    t.vchar_present = u.vchar_present;
    t.vchar_absent = u.vchar_absent;
    t.ichar_on = u.ichar_on;
    t.ichar_off = u.ichar_off;
    t.headset_in = u.headset_in;
    t.headset_out = u.headset_out;
    t.hook_open = u.hook_open;
    t.hook_up = u.hook_up;
    t.hook_down = u.hook_down;
    t.wd_cb = u.wd_cb;
    t.ctx_id = u.ctx_id;
    t.destructive_watchdog = u.destructive_watchdog;
    t
}
