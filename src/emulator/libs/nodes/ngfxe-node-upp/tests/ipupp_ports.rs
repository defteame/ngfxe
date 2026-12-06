// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-ip-upp`'s ports wired to the models behind them, with no firmware: the UEM as the CBUS master's
//! `uif::cbus::CbusTarget`, the SIM UART on `UemPorts::sim_supply`, the card as `SimContacts`, `CamHwa` as the UIF's
//! `CameraPort` and `Lcd` as its `PanelLink`. The card, camera and panel use the node's wrappers
//! (`ngfxe_node_upp::ports`); the CBUS and supply adapters are below.

use ngfxe_device_bench::Bench;
use ngfxe_emu_core::{AccessKind, Ctx, EffectSink, ResetKind};
use ngfxe_emu_state::save;
use ngfxe_ip_upp::clock::MASTER_PER_TICK;
use ngfxe_ip_upp::simif::{self, Simif, SimifCx};
use ngfxe_ip_upp::uif::cbus::{self, Cbus, CbusTarget, CbusTransfer};
use ngfxe_ip_upp::uif::{self, NoCamera, NoPanel, Uif, UifPorts};
use ngfxe_node_upp::ports::{Camera, Card, Contacts, Panel};
use ngfxe_node_upp::wiring;
use ngfxe_part_camera::{CAM_PARTS, CamConfig, CamHwa, Scene};
use ngfxe_part_display::panel::panel_by_name;
use ngfxe_part_display::{Lcd, LcdView};
use ngfxe_part_sim::{MiniSim, SimCard};
use ngfxe_pmic_uem::{Backend, CBUS_DEVICE, Transfer, Uem, UemPorts, WDR_KICK, reg_bits};

/// The board's clock.
const TPS: u64 = 26_000_000;
/// The board's CBUS clock (the boards' clock graph).
const CBUS_HZ: u32 = 1_000_000;
/// UEM register `SUGR` (bit 3: VSIM on).
const SUGR: u8 = 0x08;
/// UEM register `WDR` (its write side).
const WDR: u8 = 0x12;

/// The SIM UART behind the UEM's supply port.
struct SimUart<'a> {
    sif: &'a mut Simif,
    card: &'a mut Card,
}

impl UemPorts for SimUart<'_> {
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        let mut port = Contacts(self.card);
        self.sif.supply(cx, sugr, cbcreg, Some(&mut port));
    }
}

/// The UEM (CBUS device 1) behind the CBUS master's target port.
struct UemOnCbus<'a, P> {
    uem: &'a mut Uem,
    ports: P,
}

/// The master's transfer as the UEM takes it.
const fn transfer(t: &CbusTransfer) -> Transfer {
    Transfer {
        origin: t.origin,
        device: t.device,
        reg: t.reg,
        bits: t.bits,
    }
}

impl<P: UemPorts> CbusTarget for UemOnCbus<'_, P> {
    fn attached(&self, device: u8) -> bool {
        device == CBUS_DEVICE
    }
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32 {
        self.uem.cbus_read(cx, sink, &mut self.ports, &transfer(t))
    }
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32) {
        self.uem.cbus_write(cx, sink, &mut self.ports, &transfer(t), value);
    }
}

/// The UPP's CBUS master, the UEM on it, the SIM UART and the built-in card, on one bench. CPU accesses are halfwords
/// at the context's time, in UPP ticks.
struct Chain {
    bench: Bench,
    cbus: Cbus,
    uem: Box<Uem>,
    sif: Simif,
    card: Box<Card>,
}

/// A UEM on `cx`, its watchdog bound, reset at power-on.
fn uem_on(cx: &mut Ctx) -> Box<Uem> {
    cx.sched
        .register(wiring::CB_UEM_WDOG, "uem-wdog")
        .expect("the watchdog registers");
    let mut uem = Box::new(Uem::new(Backend::UemkEdge, TPS).expect("the UEM builds"));
    uem.bind_timer(wiring::CB_UEM_WDOG, 0);
    uem.reset(ResetKind::PowerOn, cx);
    uem
}

/// The built-in card, no PIN.
fn card() -> Box<Card> {
    Box::new(SimCard::new(MiniSim::new(None).expect("the card builds")))
}

impl Chain {
    fn new() -> Chain {
        let mut bench = Bench::new("upp-ports")
            .ticks(MASTER_PER_TICK)
            .origin(0x0134_B41C, 0x0134_B3FB, 0x13);
        Cbus::register(&mut bench.cx.sched, wiring::CB_CBUS).expect("the barrier registers");
        Simif::register(&mut bench.cx.sched, wiring::CB_SIMIF).expect("the SIM UART registers");
        let uem = uem_on(&mut bench.cx);
        bench.drain();
        Chain {
            bench,
            cbus: Cbus::new(&wiring::cbus(TPS, CBUS_HZ)).expect("the master builds"),
            uem,
            sif: Simif::new(&wiring::simif(TPS)).expect("the SIM UART builds"),
            card: card(),
        }
    }

    /// A CPU store to a CBUS register, through the CPU's bracket.
    fn cbus_store(&mut self, off: u32, v: u32) {
        self.bench.wr16(&mut self.cbus, off, v);
    }

    /// A UEM write in `hw_cbus_write`'s order: the length, the address with the start bit, then the data (sampled at
    /// completion).
    fn cbus_write(&mut self, reg: u8, value: u32) {
        let bits = u32::from(reg_bits(reg));
        self.cbus_store(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | (bits - 1));
        self.cbus_store(
            cbus::CBAR,
            (u32::from(CBUS_DEVICE) << cbus::AR_DEV_SHIFT) | u32::from(reg) | u32::from(cbus::AR_START_WRITE),
        );
        self.cbus_store(cbus::CBLDR, value);
    }

    /// Runs to the transfer's completion: the barrier fires, then the CBUS tick retires the transfer into the UEM.
    fn complete(&mut self) {
        let done = self.cbus.completes_at();
        self.bench.cx.now = done;
        self.fire_due();
        let sim = SimUart {
            sif: &mut self.sif,
            card: &mut self.card,
        };
        let mut target = UemOnCbus {
            uem: &mut self.uem,
            ports: sim,
        };
        self.cbus
            .tick(&mut self.bench.cx, &mut self.bench.fab, done, &mut target);
        assert!(self.cbus.ready(), "retired");
    }

    /// A CPU halfword access to the SIM UART, through the CPU's bracket.
    fn sim_rd(&mut self, off: u32) -> u32 {
        self.bench.rd16(&mut self.sif, off)
    }

    fn sim_wr(&mut self, off: u32, v: u32) {
        self.bench.wr16(&mut self.sif, off, v);
    }

    /// Fires the events due at `now` (the barrier's has no handler) and applies what they raised.
    fn fire_due(&mut self) {
        let (sif, card) = (&mut self.sif, &mut self.card);
        self.bench.cx.run_due(|cx, e| {
            if e.cb == wiring::CB_SIMIF {
                let mut port = Contacts(card);
                sif.event(cx, e.ctx_id, Some(&mut port));
            } else {
                assert_eq!(e.cb, wiring::CB_CBUS, "no watchdog is due in this test");
            }
        });
        self.bench.drain();
    }

    /// `n` ticks of events.
    fn run(&mut self, n: u64) {
        for _ in 0..n {
            self.bench.cx.now += 1;
            self.fire_due();
        }
    }

    fn posted(&self) -> u64 {
        self.bench.cx.fx.counters().n_defer_posted
    }
}

#[test]
fn a_watchdog_kick_costs_two_counted_posts_in_the_order_of_record() {
    let mut m = Chain::new();
    m.bench.cx.now = 1_000;
    let before = m.posted();
    m.cbus_write(WDR, u32::from(WDR_KICK));
    assert_eq!(m.posted() - before, 1, "the barrier, deferred in the CPU's bracket");
    let done = m.cbus.completes_at();
    assert_eq!(done, 1_000 + 8 * 26, "8 bits at 26 ticks a bit");
    let barrier = *m
        .bench
        .cx
        .sched
        .events()
        .iter()
        .find(|e| e.cb == wiring::CB_CBUS)
        .expect("the barrier is pending");
    assert_eq!(barrier.deadline, done);

    m.complete();
    assert_eq!(
        m.posted() - before,
        2,
        "and the watchdog's wake-up, deferred in the UEM's own bracket"
    );
    assert_eq!(m.bench.cx.fx.counters().n_defer_drained, m.posted(), "both drained");
    let wake = m
        .bench
        .cx
        .sched
        .events()
        .iter()
        .find(|e| e.cb == wiring::CB_UEM_WDOG && e.deadline == done + u64::from(WDR_KICK) * TPS)
        .expect("the watchdog's wake-up at the new deadline");
    assert!(wake.seq > barrier.seq, "posted after the barrier, in that order");
    assert_eq!(m.uem.reg[usize::from(WDR)], u16::from(WDR_KICK));
}

#[test]
fn vsim_through_the_cbus_powers_the_card_and_its_atr_comes_back() {
    let mut m = Chain::new();
    // The driver: RX mode, ICVR = 4 (the ATR's five bytes), the SIM clock from the CTSI, VSIM off.
    m.sim_wr(0x06, 0x0038 | 0x0002);
    m.sim_wr(0x08, 4);
    let mut port = Contacts(&mut m.card);
    m.sif.clock(&mut SimifCx::of(&mut m.bench.cx), 8, true, Some(&mut port));
    assert!(!m.card.engine().powered(), "the card waits for VSIM");

    let before = m.posted();
    m.cbus_write(SUGR, 0x0008);
    m.complete();
    assert!(
        m.card.engine().powered(),
        "the cold reset, through the UEM and the SIM UART"
    );
    assert_eq!((m.sif.sugr, m.sif.cbcreg), (0x0008, 0x0000));
    assert_eq!(
        m.posted() - before,
        3,
        "the barrier, then the SIM UART's two KICKs inside the UEM's bracket (its power evaluation)"
    );
    let kicks = m
        .bench
        .cx
        .sched
        .events()
        .iter()
        .filter(|e| e.cb == wiring::CB_SIMIF && e.ctx_id == simif::EV_KICK)
        .count();
    assert_eq!(kicks, 2);

    // The ATR through the FIFO, and the FIQ on the ICVR count.
    m.run(250_000);
    assert_eq!(m.sif.n_rx, 5);
    assert_eq!(m.sim_rd(0x00) & 0x0010, 0x0010, "RX count reached");
    assert!(m.bench.fab.raises(wiring::SIMIF_FIQ.0) >= 1);
    assert_eq!(m.sim_rd(0x0C), 0x3B, "TS, the ATR's first character");
}

#[test]
fn the_camera_answers_the_uifs_camera_port() {
    let mut f = Bench::new("upp-camera")
        .ticks(MASTER_PER_TICK)
        .origin(0x0144_76AC, 0, 0x13);
    let mut uif = Uif::new(&wiring::uif(TPS, CBUS_HZ)).expect("the UIF builds");
    uif.attach_cam();
    let cfg = CamConfig {
        part: CAM_PARTS[0],
        sensor_w: 160,
        sensor_h: 120,
        machine_hz: TPS as u32,
    };
    let mut hwa = CamHwa::new(&cfg, Scene::Pattern).expect("the camera builds");
    let mut twin = hwa.clone();

    // A command byte to UIFCAMCR, then a transfer and an abort through UIFUICR: one port call per store.
    f.cx.now = 5_000;
    for (off, v) in [
        (uif::CAMCR, 0x1B),
        (uif::UICR, uif::UICR_CAM_XFER),
        (uif::UICR, uif::UICR_CAM_ABORT),
    ] {
        let mut cam = Camera(&mut hwa);
        let mut ports = UifPorts::<NoPanel, Camera<'_>> {
            lcd: None,
            cam: Some(&mut cam),
        };
        f.wr_with(off, 2, v, |a, v, fx| uif.write_with(a, v, fx, &mut ports));
    }
    twin.command(5_000, 0x1B);
    twin.xfer_start(5_000);
    twin.xfer_abort(5_000);
    assert_eq!(hwa, twin, "the UIF's calls are the camera's own, one to one");
    assert_eq!((uif.n_cam_xfer, uif.n_cam_abort), (1, 1));
}

#[test]
fn the_panel_answers_the_uifs_nine_bit_link() {
    let mut f = Bench::new("upp-panel")
        .ticks(MASTER_PER_TICK)
        .origin(0x0134_F16A, 0, 0x13);
    let mut uif = Uif::new(&wiring::uif(TPS, CBUS_HZ)).expect("the UIF builds");
    let lds172 = panel_by_name("lds172").expect("the catalogue's LDS172");
    let mut lcd = Lcd::new(lds172, &LcdView::CENTRED).expect("the panel builds");
    let mut twin = lcd.clone();

    // lcd_write_cmd(0xDA), RDID1, through UIFLCDCR; then lcd_read_byte's status poll (UISTR bit 2, the panel's peek)
    // and its read of UIFCAMRDR (the panel's read), as the 04.08 panel probe does.
    f.cx.now = 9_000;
    let mut access = |off: u32, kind: AccessKind, v: u32, lcd: &mut Lcd| {
        let mut panel = Panel(lcd);
        let mut ports = UifPorts::<Panel<'_>, NoCamera> {
            lcd: Some(&mut panel),
            cam: None,
        };
        if kind == AccessKind::Write {
            f.wr_with(off, 2, v, |a, v, fx| uif.write_with(a, v, fx, &mut ports));
            0
        } else {
            f.rd_with(off, 2, |a, fx| uif.read_with(a, fx, &mut ports))
        }
    };
    access(uif::LCDCR, AccessKind::Write, 0xDA, &mut lcd);
    let status = access(uif::UISTR, AccessKind::Read, 0, &mut lcd);
    let id = access(uif::CAMRDR, AccessKind::Read, 0, &mut lcd);

    twin.write(false, 0xDA);
    let (waiting, _) = twin.peek();
    let (ok, want) = twin.read(&f.cx.fx);
    assert!(waiting && ok);
    assert_eq!(status & u32::from(uif::UISTR_RX_READY), u32::from(uif::UISTR_RX_READY));
    assert_eq!(id, u32::from(want));
    assert_eq!(id, 0x45, "the LDS172's ID1");
    let a = save("lcd", &mut lcd).expect("the panel saves");
    let b = save("lcd", &mut twin).expect("the twin saves");
    assert_eq!(a, b, "the UIF's calls are the panel's own, one to one");
}
