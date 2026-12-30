// SPDX-License-Identifier: MPL-2.0

//! The chip's devices ([`Devs`]): their dispatch by the map's rows, and their nets into the two interrupt handlers and
//! the system DMA ([`crate::wiring`]).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_bus::{BusFault, BusFaultKind, DevId, Device, DeviceSet, Fidelity, Le, Rung, Stores, View};
use ngfxe_emu_core::{Access, AccessCtx, BusChange, Ctx, EffectSink, Effects, NetId, ResetKind, Time, Timed, Width};
use ngfxe_ip_omap::omap1::camera::{Camera, CameraNets};
use ngfxe_ip_omap::omap1::clocks::{Clkm, Dpll};
use ngfxe_ip_omap::omap1::dma::Dma;
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_ip_omap::omap1::i2c::{I2c, I2cNets};
use ngfxe_ip_omap::omap1::intc::{FIQ, IRQ, Intc};
use ngfxe_ip_omap::omap1::latches::{Latches, MOD_CONF_CTRL_0};
use ngfxe_ip_omap::omap1::lcd::Lcd;
use ngfxe_ip_omap::omap1::mailbox::Mailbox;
use ngfxe_ip_omap::omap1::mcbsp::{Far, Mcbsp, McbspNets};
use ngfxe_ip_omap::omap1::mcsi::{Mcsi, McsiNets};
use ngfxe_ip_omap::omap1::mmc::{Mmc, MmcNets};
use ngfxe_ip_omap::omap1::mpuio::Mpuio;
use ngfxe_ip_omap::omap1::rtc::Rtc;
use ngfxe_ip_omap::omap1::timer::MpuTimer;
use ngfxe_ip_omap::omap1::timer32k::Timer32k;
use ngfxe_ip_omap::omap1::uart::{Uart, UartNets};
use ngfxe_ip_omap::omap1::ulpd::Ulpd;
use ngfxe_ip_omap::omap1::uwire::Uwire;
use ngfxe_ip_omap::omap1::watchdog::{self, Watchdog};
use ngfxe_ip_omap::w2fc::W2fc;
use ngfxe_part_audio::{Aic23b, Lm4855};
use ngfxe_part_input::{KeyController, TouchController};
use ngfxe_part_mem::docg3::DocG3;

use crate::bluetooth::{self, Bluetooth};
use crate::board::KeyboardFacts;
use crate::camera;
use crate::card::Slot;
use crate::catchall::CatchAll;
use crate::clocks::Tree;
use crate::dsp::Side;
use crate::infrared::Infrared;
use crate::keys::Matrix;
use crate::line::LineIn;
use crate::links::Links;
use crate::map::{Answer, BLOCKS, CONFIG, KEPT};
use crate::screens::Screens;
use crate::sound::{self, Clocked, Sound};
use crate::usb::{self, Socket};
use crate::wiring::{self, Net, dma, dsp, l1, l2, level1, level2, request};
use crate::wlan::Wlan;

/// The devices' known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // an access no block or memory decodes: counted, a read zero, where the chip's bridges and its traffic controller
    // end one that times out with an abort and an interrupt
    Fidelity {
        device: "bus-abort",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // level 2's IRQ and FIQ both at level 1's source 0: TI's texts name one or the other
    Fidelity {
        device: "cascade",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// Runs `$body` on the model `$d` holds for `$answer`, or `$none` where the block has none.
macro_rules! on {
    ($d:expr, [$($r:tt)+], $answer:expr, $m:ident => $body:expr, else $none:expr) => {
        match $answer {
            Answer::Level1 => { let $m = $($r)+ $d.level1; $body }
            Answer::Level2 => { let $m = $($r)+ $d.level2; $body }
            Answer::Timer(n) => { let $m = $($r)+ $d.timers[usize::from(n) % 3]; $body }
            Answer::Timer32k => { let $m = $($r)+ $d.timer32k; $body }
            Answer::Rtc => { let $m = $($r)+ $d.rtc; $body }
            Answer::Watchdog => { let $m = $($r)+ $d.watchdog; $body }
            Answer::Clkm => { let $m = $($r)+ $d.clkm; $body }
            Answer::Dpll => { let $m = $($r)+ $d.dpll; $body }
            Answer::Ulpd => { let $m = $($r)+ $d.ulpd; $body }
            Answer::Kept(n) => { let $m = $($r)+ $d.kept[usize::from(n) % KEPT.len()]; $body }
            Answer::Gpio => { let $m = $($r)+ $d.gpio; $body }
            Answer::Mpuio => { let $m = $($r)+ $d.mpuio; $body }
            Answer::Uart(n) => { let $m = $($r)+ $d.uarts[usize::from(n) % 3]; $body }
            Answer::Dma => { let $m = $($r)+ $d.dma; $body }
            Answer::Uwire => { let $m = $($r)+ $d.uwire; $body }
            Answer::I2c => { let $m = $($r)+ $d.i2c; $body }
            Answer::Usb => { let $m = $($r)+ *$d.usb; $body }
            Answer::Camera => { let $m = $($r)+ *$d.camera_port; $body }
            Answer::Mmc => { let $m = $($r)+ *$d.mmc; $body }
            Answer::Lcd => { let $m = $($r)+ $d.lcd; $body }
            Answer::Mailbox => { let $m = $($r)+ $d.mailbox; $body }
            Answer::DspMmu => { let $m = $($r)+ $d.side.mmu; $body }
            Answer::Mcbsp(n) => { let $m = $($r)+ $d.mcbsps[usize::from(n) % 3]; $body }
            Answer::Mcsi(n) => { let $m = $($r)+ $d.mcsis[usize::from(n) % 2]; $body }
            Answer::BootDevice => match $($r)+ $d.doc { Some($m) => $body, None => $none },
            Answer::Wlan => match $($r)+ $d.wlan {
                Some(w) => { let $m = $($r)+ w.chip; $body }
                None => $none,
            },
            Answer::CatchAll => $none,
        }
    };
}

/// Runs `$body` on each model with a time of its own but the camera's module, in the node's fixed order.
macro_rules! each_timed {
    ($d:expr, [$($r:tt)+], $m:ident => $body:expr) => { each_timed!($d, [$($r)+], $m => $body, $body) };
    // the codec's port, the MicroWire and the system DMA apart
    ($d:expr, [$($r:tt)+], $m:ident => $body:expr, $port:stmt) => {
        for $m in $($r)+ $d.timers { $body }
        { let $m = $($r)+ $d.timer32k; $body }
        { let $m = $($r)+ $d.rtc; $body }
        { let $m = $($r)+ $d.watchdog; $body }
        { let $m = $($r)+ $d.ulpd; $body }
        { let $m = $($r)+ $d.mpuio; $body }
        for $m in $($r)+ $d.uarts { $body }
        { let $m = $($r)+ $d.uwire; $port }
        { let $m = $($r)+ $d.i2c; $body }
        { let $m = $($r)+ *$d.mmc; $body }
        { let $m = $($r)+ $d.mcbsps[0]; $port }
        for $m in $($r)+ $d.mcbsps[1..] { $body }
        for $m in $($r)+ *$d.mcsis { $body }
        { let $m = $($r)+ $d.lcd; $body }
        { let $m = $($r)+ $d.dma; $port }
        if let Some($m) = $($r)+ $d.doc { $body }
        if let Some($m) = $($r)+ $d.keyboard { $body }
        if let Some(w) = $($r)+ $d.wlan { let $m = $($r)+ w.chip; $body }
    };
}

/// The models. Boxed by the fabric: no build frame holds them by value.
pub struct Devs {
    /// The level 1 interrupt handler, whose outputs are the MPU's IRQ and FIQ.
    pub level1: Intc,
    /// The level 2 one.
    pub level2: Intc,
    /// The MPU's three timers.
    pub timers: [MpuTimer; 3],
    /// The 32 kHz timer.
    pub timer32k: Timer32k,
    /// The real-time clock.
    pub rtc: Rtc,
    /// The watchdog.
    pub watchdog: Watchdog,
    /// The clock manager.
    pub clkm: Clkm,
    /// DPLL1.
    pub dpll: Dpll,
    /// ULPD.
    pub ulpd: Ulpd,
    /// The blocks whose registers are kept, as [`KEPT`] orders them.
    pub kept: [Latches; KEPT.len()],
    /// The GPIO.
    pub gpio: Gpio,
    /// MPUIO.
    pub mpuio: Mpuio,
    /// The three UARTs.
    pub uarts: [Uart; 3],
    /// The system DMA.
    pub dma: Dma,
    /// The MicroWire.
    pub uwire: Uwire,
    /// I²C.
    pub i2c: I2c,
    /// The USB function controller.
    pub usb: Box<W2fc>,
    /// The board's connector on it, where it has one ([`mod@crate::usb`]).
    pub socket: Option<Box<Socket>>,
    /// The camera interface.
    pub camera_port: Box<Camera>,
    /// The board's camera module on it and on the I²C, where the board fits one and the run one ([`mod@camera`]).
    pub camera: camera::Fitted,
    /// The memory card controller.
    pub mmc: Box<Mmc>,
    /// The slot on its bus.
    pub slot: Slot,
    /// The LCD controller.
    pub lcd: Lcd,
    /// The displays on it and on the MicroWire.
    pub screens: Screens,
    /// The touch screen's controller, on the MicroWire, where the board has one.
    pub touch: Option<Touch>,
    /// The mailboxes.
    pub mailbox: Mailbox,
    /// McBSP1, 2 and 3.
    pub mcbsps: [Mcbsp; 3],
    /// MCSI1 and MCSI2.
    pub mcsis: Box<[Mcsi; 2]>,
    /// The DSP's own blocks.
    pub side: Box<Side>,
    /// The board's DiskOnChip, on chip select 0.
    pub doc: Option<DocG3>,
    /// The GPIO line its interrupt output is on, where the board wires it.
    pub doc_line: Option<u32>,
    /// The board's audio codec, on the I²C.
    pub codec: Option<Aic23b>,
    /// What it plays, where the board has one.
    pub sound: Option<Box<Sound>>,
    /// The amplifier behind the codec, and the serial port that sets it.
    pub amplifier: Option<(u8, Lm4855)>,
    /// What the board's other node sends to the codec's line inputs, where the board wires them to it.
    pub line: Option<Box<LineIn>>,
    /// What the clocks it gives McBSP1 were last worked out from.
    clocked: Option<Clocked>,
    /// The board's keys on the keyboard's matrix, where it has any.
    pub matrix: Option<Matrix>,
    /// The controller of the board's keyboard, on the I²C.
    pub keyboard: Option<KeyController>,
    /// The pins it is on.
    pub(crate) keyboard_lines: Option<KeyboardFacts>,
    /// The board's Bluetooth chip, on UART1.
    pub bluetooth: Option<Box<Bluetooth>>,
    /// The board's infrared transceiver, on UART3.
    pub infrared: Option<Box<Infrared>>,
    /// The board's wireless network controller, on chip select 2.
    pub wlan: Option<Box<Wlan>>,
    /// The MPUIO line the battery door's switch is on, where the board has one.
    pub door: Option<u32>,
    /// The GPIO lines the board pulls up, a bit each.
    pub pulled_up: u16,
    /// What the node last told the board's other node ([`crate::links`]), where the board has one.
    pub links: Option<Box<Links>>,
    /// What answers the other blocks.
    pub catch: CatchAll,
    /// What the nets left for the fabric.
    pub asked: Asked,
    /// The last access moved nothing a device phase looks at (`crate::quiet`): nothing between two accesses.
    pub(crate) rested: bool,
    /// It reached a model that a near phase looks at ([`Fab::device_phase`](crate::fabric::Fab::device_phase)): as
    /// little.
    pub(crate) near: bool,
    /// Another model was reached since a whole phase last looked at them all.
    pub(crate) stirred: bool,
    /// A timer's due moved since the models' were last asked.
    pub(crate) retimed: bool,
    /// The MPU waits for an interrupt and the timers' clock stands with its own: after a load worked out from the core
    /// and the registers.
    pub(crate) waits: bool,
}

/// The touch screen's controller as the board has it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Touch {
    /// The controller and the film.
    pub chip: TouchController,
    /// Its chip select on the MicroWire.
    pub(crate) cs: u8,
    /// The MPUIO line its pen output is on.
    pub(crate) pen_line: u32,
}

/// What the nets ask of the fabric, which takes it before it returns to the core: nothing between two runs.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Asked {
    /// The DMA request lines that rose, in order.
    pub requests: Vec<u16>,
    /// The watchdog reset the chip.
    pub bite: bool,
    /// The DSP's did.
    pub dsp_bite: bool,
}

/// The memory card controller at power-on, with a block of its own: in a box, and built out of [`Devs::new`]'s frame.
fn mmc() -> Box<Mmc> {
    let [tx_dma, rx_dma] = dma::MMC.map(|n| Some(request(n)));
    Box::new(Mmc::new(MmcNets {
        irq: Some(level2(l2::MMC)),
        tx_dma,
        rx_dma,
    }))
}

/// The camera interface at power-on, likewise.
fn camera_port() -> Box<Camera> {
    Box::new(Camera::new(CameraNets {
        irq: Some(level1(l1::CAMERA)),
        dma: Some(request(dma::CAMERA)),
    }))
}

/// MCSI1 and MCSI2 at power-on, likewise.
pub(crate) fn mcsis() -> Box<[Mcsi; 2]> {
    let asks = [dma::MCSI1.map(request), dsp::MCSI2_EVENTS.map(wiring::event)];
    Box::new(core::array::from_fn(|n| {
        let [tx_dma, rx_dma] = asks[n].map(Some);
        Mcsi::new(McsiNets {
            dsp: dsp::MCSI[n].map(|s| Some(wiring::second(s))),
            mpu: Some(level2(l2::MCSI[n])),
            tx_dma,
            rx_dma,
        })
    }))
}

impl Devs {
    /// The chip's devices at power-on.
    #[must_use]
    pub fn new() -> Devs {
        let pair = |lines: [u8; 2], to: fn(u8) -> NetId| lines.map(|n| Some(to(n)));
        let mcbsp = |irqs: [Option<NetId>; 2], asks: [u8; 2]| {
            let [tx_dma, rx_dma] = pair(asks, request);
            Mcbsp::new(McbspNets {
                tx_irq: irqs[0],
                rx_irq: irqs[1],
                tx_dma,
                rx_dma,
            })
        };
        let uart = |n: usize, irq: NetId| {
            let [tx_dma, rx_dma] = pair(dma::UART[n], request);
            Uart::new(UartNets {
                irq: Some(irq),
                tx_dma,
                rx_dma,
            })
        };
        let slow = ngfxe_emu_core::ClockDomain::new(crate::REFERENCE_TICKS * watchdog::CLOCK_DIV, 1);
        Devs {
            level1: Intc::new(),
            level2: Intc::new(),
            timers: l1::TIMER.map(|n| MpuTimer::new(Some(level1(n)))),
            timer32k: Timer32k::new(crate::SLEEP, Some(level2(l2::TIMER_32K))),
            rtc: Rtc::new(crate::SLEEP, Some(level2(l2::RTC_TIMER)), Some(level2(l2::RTC_ALARM))),
            watchdog: Watchdog::new(
                slow.unwrap_or(crate::REFERENCE),
                Some(level1(l1::WATCHDOG)),
                Some(wiring::BITE),
            ),
            clkm: Clkm::new(),
            dpll: Dpll::new(),
            ulpd: Ulpd::new(crate::SLEEP, crate::REFERENCE, Some(level2(l2::ULPD))),
            kept: KEPT.map(Latches::new),
            gpio: Gpio::new(Some(level1(l1::GPIO))),
            mpuio: Mpuio::new(crate::SLEEP, Some(level2(l2::KEYBOARD)), Some(level2(l2::MPUIO))),
            uarts: [
                uart(0, level2(l2::UART[0])),
                uart(1, level2(l2::UART[1])),
                uart(2, level1(l1::UART3)).with_infrared(),
            ],
            dma: Dma::new(l1::DMA.map(|n| Some(level1(n)))),
            uwire: Uwire::new(pair(l2::UWIRE, level2), Some(request(dma::UWIRE_TX))),
            i2c: I2c::new(I2cNets {
                irq: Some(level2(l2::I2C)),
                tx_dma: Some(request(dma::I2C_TX)),
                rx_dma: Some(request(dma::I2C_RX)),
            }),
            usb: usb::controller(),
            socket: None,
            camera_port: camera_port(),
            camera: None,
            mmc: mmc(),
            slot: Slot::default(),
            lcd: Lcd::new(Some(level1(l1::LCD))),
            screens: Screens::default(),
            touch: None,
            mailbox: Mailbox::new(pair(l1::MAILBOX, level1)),
            mcbsps: [
                mcbsp(pair(l2::MCBSP1, level2), dma::MCBSP1),
                mcbsp(pair(l1::MCBSP2, level1), dma::MCBSP2),
                mcbsp(pair(l2::MCBSP3, level2), dma::MCBSP3),
            ],
            mcsis: mcsis(),
            side: Box::default(),
            doc: None,
            doc_line: None,
            codec: None,
            sound: None,
            amplifier: None,
            line: None,
            clocked: None,
            matrix: None,
            keyboard: None,
            keyboard_lines: None,
            bluetooth: None,
            infrared: None,
            wlan: None,
            door: None,
            pulled_up: 0,
            links: None,
            catch: CatchAll::new(),
            asked: Asked::default(),
            rested: false,
            near: false,
            stirred: false,
            retimed: false,
            waits: false,
        }
    }

    /// The nets, apart from the models that drive them.
    pub(crate) const fn nets(&mut self) -> Nets<'_> {
        Nets {
            level1: &mut self.level1,
            level2: &mut self.level2,
            side: &mut self.side,
            asked: &mut self.asked,
        }
    }

    /// The earliest time a model changes by itself that is none of those a near phase looks at nor the codec's port.
    #[must_use]
    #[inline(never)]
    pub(crate) fn next_due_far(&self) -> Time {
        let mut due = Time::NEVER;
        each_timed!(self, [&], m => due = due.min(m.next_due()), let _ = m);
        if let Some(b) = self.bluetooth.as_deref() {
            due = due.min(b.next_due(&self.uarts[bluetooth::UART]));
        }
        if let Some(i) = self.infrared.as_deref() {
            due = due.min(i.next_due());
        }
        if let Some(s) = self.socket.as_deref() {
            due = due.min(s.next_due(&self.usb));
        }
        due
    }

    /// The earliest time a model but the codec's port, McBSP1, changes by itself, `far` as [`Devs::next_due_far`] says.
    pub(crate) fn next_due_beside(&self, far: Time) -> Time {
        let due = far.min(self.dma.next_due()).min(self.uwire.next_due());
        self.camera.as_deref().map_or(due, |c| due.min(c.due()))
    }

    /// The earliest time a model changes by itself.
    #[must_use]
    pub fn next_due(&self) -> Time {
        self.next_due_from(self.next_due_beside(self.next_due_far()))
    }

    /// The same, `beside` what the codec's port leaves.
    pub(crate) fn next_due_from(&self, beside: Time) -> Time {
        beside.min(self.mcbsps[0].next_due())
    }

    /// Every model with something due by `now` brought to it, its nets applied before the next one's turn.
    #[inline(never)]
    pub(crate) fn advance(&mut self, now: Time, view: &mut View<Le>, cx: &mut Ctx) {
        macro_rules! turn {
            ($m:expr) => {
                if $m.next_due() <= now {
                    $m.advance(now, cx);
                    let nets = Nets {
                        level1: &mut self.level1,
                        level2: &mut self.level2,
                        side: &mut self.side,
                        asked: &mut self.asked,
                    };
                    cx.drain(&mut Sink { view, nets });
                }
            };
        }
        each_timed!(self, [&mut], m => turn!(m));
    }

    /// The MicroWire and the system DMA alone brought to `now`, where nothing else is due.
    pub(crate) fn advance_near(&mut self, now: Time, view: &mut View<Le>, cx: &mut Ctx) {
        if self.uwire.next_due() <= now {
            self.uwire.advance(now, cx);
            let nets = self.nets();
            cx.drain(&mut Sink { view, nets });
        }
        if self.dma.next_due() <= now {
            self.dma.advance(now, cx);
            let nets = self.nets();
            cx.drain(&mut Sink { view, nets });
        }
    }

    /// An access reached the model `what`, `rested` as [`Devs::rest`] has it: what it leaves for a device phase.
    #[inline]
    fn reached(&mut self, what: Answer, rested: bool) {
        self.rested = rested;
        match what {
            _ if rested => {}
            Answer::Timer(_) | Answer::Timer32k => (self.near, self.retimed) = (true, true),
            Answer::Camera
            | Answer::Dma
            | Answer::Uwire
            | Answer::Level1
            | Answer::Level2
            | Answer::Mailbox
            | Answer::DspMmu
            | Answer::CatchAll => self.near = true,
            _ => self.stirred = true,
        }
    }

    /// The clocks the registers give now.
    #[must_use]
    pub fn tree(&self) -> Tree {
        let idles = self.waits || self.clkm.sleeps();
        Tree::of(&self.clkm, &self.dpll, self.kept[CONFIG].get(MOD_CONF_CTRL_0), idles)
    }

    /// The MPU timers' clock is `t`'s from `at` on.
    pub(crate) fn set_timers(&mut self, t: &Tree, at: Time, fx: &mut Effects) {
        for m in &mut self.timers {
            m.set_clock(at, t.timers, fx);
        }
    }

    /// Every block's clock is `t`'s, from `at` on.
    pub(crate) fn set_clocks(&mut self, t: &Tree, at: Time, fx: &mut Effects) {
        self.set_timers(t, at, fx);
        self.watchdog.set_clocked(at, t.watchdog, fx);
        for (m, clock) in self.uarts.iter_mut().zip(t.uarts) {
            m.set_clock(clock, at, fx);
        }
        self.lcd.set_clock(t.lcd, at, fx);
        self.give_clocks(t);
        self.give_dsp_clocks(at);
    }

    /// The same after a load, where the models' times are the section's: no time passes.
    pub(crate) fn wire_clocks(&mut self, t: &Tree) {
        for m in &mut self.timers {
            m.down.clock = t.timers;
        }
        self.watchdog.clocked = t.watchdog;
        self.watchdog.wire();
        for (m, clock) in self.uarts.iter_mut().zip(t.uarts) {
            m.clock = clock;
        }
        self.lcd.clock = t.lcd;
        self.give_clocks(t);
        let clock = self.dsp_clock();
        for n in [0, 2] {
            self.mcbsps[n].clock = clock;
        }
        for m in &mut *self.mcsis {
            m.clock = clock;
        }
        self.clocked = None;
        if let Some(far) = self.codec_clocks() {
            self.mcbsps[0].far = far;
        }
        let (ckctl, idlect2) = crate::dsp::clock_registers(self);
        self.side.wire_clocks(t.dsp, ckctl, idlect2);
    }

    /// The clocks of the models that take a new one with their next transfer.
    fn give_clocks(&mut self, t: &Tree) {
        self.dma.clock = Some(t.traffic);
        self.uwire.clock = t.reference;
        self.i2c.clock = t.reference;
        self.mmc.clock = t.mmc;
        self.mcbsps[1].clock = t.peripheral;
    }

    /// The clock of the serial and voice ports among the DSP's peripherals: the 12 MHz reference while `DSP_IDLECT2`'s
    /// `EN_XORPCK` lets it through \[C:doc: SPRS197 §3.9, SPRU678A table 20\].
    fn dsp_clock(&self) -> Option<ngfxe_emu_core::ClockDomain> {
        const EN_XORPCK: u32 = 1 << 1;
        let (_, idlect2) = crate::dsp::clock_registers(self);
        (idlect2 & EN_XORPCK != 0).then_some(crate::REFERENCE)
    }

    /// The ports have that clock as it is now, from `at` on.
    pub(crate) fn give_dsp_clocks(&mut self, at: Time) {
        let clock = self.dsp_clock();
        for n in [0, 2] {
            self.mcbsps[n].clock = clock;
        }
        for m in &mut *self.mcsis {
            m.set_clock(clock, at);
        }
    }

    /// The clocks the codec gives McBSP1 now, where they may have changed since they were last asked for.
    pub(crate) fn codec_clocks(&mut self) -> Option<Far> {
        let codec = self.codec.as_ref()?;
        let from = Clocked::of(codec, &self.mcbsps[2]);
        if self.clocked.replace(from) == Some(from) {
            return None;
        }
        Some(sound::clocks(codec, &self.mcbsps[2]))
    }

    /// The way from the codec's line inputs to a person, as it stands from `now` on.
    pub(crate) fn line_way(&mut self, now: Time) {
        if let (Some(line), Some(codec), Some(sound)) = (&mut self.line, &self.codec, &self.sound) {
            let amp = self.amplifier.as_ref().map(|(_, chip)| chip);
            line.look(sound.sample_of(now), codec, amp);
        }
    }

    /// The chip out of its reset at the context's time: every block but the real-time clock, which its own supply
    /// keeps, starts there. `warm`: a reset from inside the chip, by the cause `ARM_SYSST` shows for it; it also leaves
    /// level 2's handler, the configuration module, and what MPUIO and ULPD keep \[C:doc: SPRU678A §3.9, §3.9.4\]. TI
    /// names of the configuration module the pins' functions and pulls: the whole module is kept \[S\].
    pub(crate) fn start(&mut self, warm: Option<u16>, cx: &mut Ctx) {
        let kind = if warm.is_some() {
            ResetKind::Software
        } else {
            ResetKind::PowerOn
        };
        self.level1.reset(kind, cx);
        self.waits = false;
        match warm {
            Some(cause) => self.clkm.restarted(cause),
            None => {
                self.level2.reset(kind, cx);
                self.kept[CONFIG].reset(kind, cx);
                self.clkm.reset(kind, cx);
            }
        }
        self.dpll.reset(kind, cx);
        for (n, m) in self.kept.iter_mut().enumerate() {
            if n != CONFIG {
                m.reset(kind, cx);
            }
        }
        self.gpio.reset(kind, cx);
        self.mailbox.reset(kind, cx);
        self.side.mmu.reset(kind, cx);
        self.side.reset(cx);
        for m in &mut self.timers {
            m.reset(kind, cx);
        }
        self.timer32k.reset(kind, cx);
        self.watchdog.reset(kind, cx);
        self.ulpd.reset(kind, cx);
        self.mpuio.reset(kind, cx);
        for m in &mut self.uarts {
            m.reset(kind, cx);
        }
        self.uwire.reset(kind, cx);
        self.i2c.reset(kind, cx);
        self.usb.reset(kind, cx);
        self.camera_port.reset(kind, cx);
        self.mmc.reset(kind, cx);
        for m in &mut self.mcbsps {
            m.reset(kind, cx);
        }
        for m in &mut *self.mcsis {
            m.reset(kind, cx);
        }
        self.lcd.reset(kind, cx);
        self.dma.reset(kind, cx);
        if let Some(doc) = &mut self.doc {
            doc.reset(kind, cx);
        }
        // the Bluetooth chip's reset line falls with the chip's own; the network controller's does too, and it keeps
        // what its supply does
        if let Some(b) = &mut self.bluetooth {
            b.reset();
        }
        if let Some(i) = &mut self.infrared {
            i.reset();
        }
        if let (None, Some(w)) = (warm, &mut self.wlan) {
            w.chip.reset(kind, cx);
        }
        // the chip's reset is not the codec's nor the amplifier's, which have no pin for one
        if let (None, Some(codec)) = (warm, &mut self.codec) {
            codec.power_on();
            if let Some(sound) = &mut self.sound {
                sound.reset(Time(cx.now));
            }
        }
        if let (None, Some((_, chip))) = (warm, &mut self.amplifier) {
            *chip = Lm4855::default();
        }
    }

    /// The peripherals' reset by the clock manager's `PER_EN`: the blocks of the MPU's public peripherals' bus
    /// \[C:doc: SPRU678A table 14, SPRU671 §18; of the pins' block SPRU679A §2.2\]. An operating system's start that
    /// pulses it finds no pin's event from before \[C:fw: the 9500's core, `0x50000568` to `0x50000588`\]. The
    /// real-time clock goes on \[C:doc: SPRU678A §3.9.4, of a warm reset\]. The GPIO and the mailboxes, which the
    /// DSP shares, stay as they are: TI names no reset of theirs by it \[S\].
    pub(crate) fn reset_peripherals(&mut self, cx: &mut Ctx) {
        for m in &mut self.uarts {
            m.reset(ResetKind::Block, cx);
        }
        self.uwire.reset(ResetKind::Block, cx);
        self.i2c.reset(ResetKind::Block, cx);
        self.usb.reset(ResetKind::Block, cx);
        self.camera_port.reset(ResetKind::Block, cx);
        self.mmc.reset(ResetKind::Block, cx);
        self.mpuio.reset(ResetKind::Block, cx);
        self.timer32k.reset(ResetKind::Block, cx);
        self.mcbsps[1].reset(ResetKind::Block, cx);
    }
}

impl Default for Devs {
    fn default() -> Self {
        Devs::new()
    }
}

/// The two interrupt handlers and what goes to the fabric.
pub(crate) struct Nets<'a> {
    level1: &'a mut Intc,
    level2: &'a mut Intc,
    side: &'a mut Side,
    asked: &'a mut Asked,
}

impl Nets<'_> {
    fn set(&mut self, net: NetId, high: bool) {
        match wiring::net(net) {
            Net::Level1(n) => self.level1.drive(n, high),
            Net::Level2(n) => {
                self.level2.drive(n, high);
                self.cascade();
                if let Some(n) = dsp::second(n) {
                    self.side.level2.drive(n, high);
                }
            }
            Net::Dma(n) if high => {
                self.asked.requests.push(n);
                if dsp::event(n) {
                    self.side.ask(n);
                }
            }
            Net::Bite if high => self.asked.bite = true,
            Net::DspBite if high => self.asked.dsp_bite = true,
            Net::Vector(n) if high => self.side.pulse(n),
            Net::Second(n) => self.side.level2.drive(n, high),
            Net::Event(n) if high => self.side.ask(n),
            _ => {}
        }
    }

    /// Level 2's outputs at level 1's source.
    pub(crate) fn cascade(&mut self) {
        let high = self.level2.out(IRQ) || self.level2.out(FIQ);
        self.level1.drive(u32::from(l1::LEVEL2), high);
    }
}

/// Where a drain outside an access applies the models' effects.
pub(crate) struct Sink<'a> {
    pub(crate) view: &'a mut View<Le>,
    pub(crate) nets: Nets<'a>,
}

impl EffectSink for Sink<'_> {
    fn raise(&mut self, net: NetId) {
        self.nets.set(net, true);
    }

    fn lower(&mut self, net: NetId) {
        self.nets.set(net, false);
    }

    fn bus_change(&mut self, change: BusChange) {
        self.view.apply(&change);
    }
}

/// The block row `dev` names, and what answers it.
pub(crate) fn answer(dev: DevId) -> (usize, Answer) {
    let row = usize::from(dev.0);
    (row, BLOCKS.get(row).map_or(Answer::CatchAll, |b| b.answer))
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        let (row, what) = answer(dev);
        let rest = self.rest(what, a.off, false, fx);
        let v = on!(self, [&mut], what, m => Device::read(m, a, fx), else self.catch.access(row, a, 0, fx));
        self.reached(what, rest.is_some() && rest == self.rest(what, a.off, false, fx));
        v
    }

    fn write(&mut self, dev: DevId, a: &Access, value: u32, _: &mut Stores, fx: &mut Effects) {
        let (row, what) = answer(dev);
        let rest = self.rest(what, a.off, true, fx);
        on!(self, [&mut], what, m => Device::write(m, a, value, fx), else {
            self.catch.access(row, a, value, fx);
        });
        self.reached(what, rest.is_some() && rest == self.rest(what, a.off, true, fx));
        if self.rested && what == Answer::Clkm {
            // the register as it stood: the clocks it orders are the tree's
            let _ = self.clkm.take_orders();
        }
        if what == Answer::Level2 {
            self.nets().cascade();
        }
    }

    fn raise(&mut self, net: NetId) {
        self.nets().set(net, true);
    }

    fn lower(&mut self, net: NetId) {
        self.nets().set(net, false);
    }

    /// A fetch nothing executable backs aborts; any other fault is counted, not refused (known limitations,
    /// `ngfxe-node-omap1::bus-abort`).
    fn bus_fault(&mut self, kind: BusFaultKind, _: &AccessCtx, _: u32, _: u8, _: bool) -> Option<BusFault> {
        (kind == BusFaultKind::Fetch).then_some(BusFault {
            abort: true,
            source: "a fetch nothing executable decodes",
        })
    }

    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        on!(self, [&], answer(dev).1, m => Device::peek(m, off, width), else None)
    }
}
