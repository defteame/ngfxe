// SPDX-License-Identifier: MPL-2.0

//! SIMIF at `0x06010800`: the phone's SIM UART. State section `upp.simif`. Register names are Nokia's (ESIM block map).
//!
//! The registers \[C, driver use\]:
//! - `+00 SIMIFGISR`: status, write-1-to-clear (b2 TX refill wanted, b3 TX complete, b4 RX count reached; b0/b1/b5
//!   errors). Its line to the CTSI is a level (GISR ≠ 0) on its FIQ net.
//! - `+02 SIMIFSER`: b1:0 etu = {372, 64, 32, 16} SIM clocks.
//! - `+04 SIMIFDMAICVR`: storage.
//! - `+06 SIMIFRAMCR`: b0 TX, b1 RX; b3..b5 are FIFO-reset strobes that self-clear.
//! - `+08 SIMIFICVR`: a count less one. In RX it arms a one-shot "unread ≥ ICVR + 1" interrupt; in TX it announces the
//!   first chunk's characters.
//! - `+0A SIMIFRAMPAR`, `+0C SIMIFRAMPBR`: port A and port B data (on B a write pushes a TX byte, a read pops an RX
//!   byte); `+0E/+10` the two port addresses.
//! - `+12 SIMIFCOSR / +14 SIMIFCOCR`: a control set/clear pair; b11 is "the last TX chunk is queued".
//!
//! The RX interrupt is a one-shot count armed by an ICVR write, or a 16-of-32 half-full watermark \[C by failure and
//! fix\]. A character takes 12 etu \[D, validated\]. The SIM clock comes from CTSISFSSR (8 → 3.25 MHz, 2 → 1.083 MHz
//! on the 13 MHz CTSI clock) and runs only while CTSIMCUCC1 bit 9 is set. The card may answer ≥ 16 etu after the
//! phone's last character began (ISO 7816-3). VCC is the UEM's (SUGR bit 3).
//!
//! In TX the driver writes ICVR as well, its first chunk's characters less one, and only then the characters \[C:fw\].
//! That the block waits for so many before it raises a TX interrupt is read from the driver, not measured \[D: the
//! write has no other use there, and the driver takes TX complete as the whole command sent\]: work that interrupts the
//! driver between two characters lets the FIFO run empty with the command half written.
//!
//! Its time is scheduler events, handled by [`Simif::event`] when due. Its other inputs are the CTSI's clock
//! ([`Simif::clock`]) and the UEM's supply ([`Simif::supply`]). The card is a port, [`SimContacts`], matching
//! `ngfxe-part-sim`'s card contacts call for call; an empty slot means no card.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, CallbackId, Ctx, Effects, EventQueue, NetId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

/// The block's base \[C\].
pub const BASE: u32 = 0x0601_0800;
/// The block's window \[C\].
pub const SPAN: u32 = 0x16;
/// The FIFO RAM's bytes \[S\] (inferred from the watermarks).
pub const RAM: usize = 32;
const RAM_MASK: u16 = (RAM - 1) as u16;
/// The name its callback is registered under; the id is [`SimifConfig::cb`].
pub const CB_SIMIF_NAME: &str = "simif";

/// Event kind: a TX character finished.
pub const EV_TX: u16 = 1;
/// Event kind: an RX character arrives.
pub const EV_RX: u16 = 2;
/// Event kind: look for work.
pub const EV_KICK: u16 = 3;

const GISR_TX_REFILL: u16 = 0x0004;
const GISR_TX_DONE: u16 = 0x0008;
const GISR_RX_COUNT: u16 = 0x0010;
const COS_LAST_CHUNK: u16 = 0x0800;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.simif` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("simif", STATE_VERSION);

/// The card as the UART sees it.
pub trait SimContacts {
    /// VCC: a rising edge is a cold reset and queues the ATR.
    fn power(&mut self, on: bool);
    /// One character from the phone.
    fn rx(&mut self, b: u8);
    /// Characters the card has queued for the phone.
    fn out_pending(&self) -> u32;
    /// The next of them.
    fn out_pop(&mut self) -> u8;
}

/// Where the card is. Whether one is fitted is a build fact; in or out of the holder is state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CardSlot {
    /// No card fitted.
    #[default]
    Empty,
    /// The card in the holder.
    In,
    /// The card out of the holder: it answers nothing and has no VCC.
    Out,
}

/// The context SIMIF works in. Inside a device callback its posts are deferred (and counted) and its line changes
/// queued; outside one it posts to the scheduler at once.
#[derive(Debug)]
pub struct SimifCx<'a> {
    /// The effects of the access or the tick.
    pub fx: &'a mut Effects,
    /// The event queue, for posts outside a callback (`None` in a register access, where only a callback can run).
    pub sched: Option<&'a mut EventQueue>,
    /// The node's `now`.
    pub now: u64,
}

impl<'a> SimifCx<'a> {
    /// The whole context: an event, a reset, or a bracket another model opened, such as the UEM's.
    pub fn of(cx: &'a mut Ctx) -> SimifCx<'a> {
        SimifCx {
            fx: &mut cx.fx,
            sched: Some(&mut cx.sched),
            now: cx.now,
        }
    }

    /// Posts under the block's callback `cb`. A deferred post is dropped when the ring is full (the refusal is
    /// ignored). Outside a callback with no queue at hand (a register handler driven without its bracket), the post
    /// waits for the next drain.
    fn post(&mut self, cb: CallbackId, delta: u64, kind: u16) {
        if self.fx.in_callback() {
            let _ = self.fx.defer_schedule(delta, cb, kind);
        } else if let Some(q) = self.sched.as_deref_mut() {
            let _ = q.post(self.now, delta, cb, kind, 0);
        } else {
            self.fx.post_direct(delta, cb, kind, 0);
        }
    }
}

/// How the node builds the block. Its line and callback id are the node's wiring (`ngfxe_node_upp::wiring::simif` on
/// the UPP8M).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SimifConfig {
    /// The machine clock (never 0).
    pub machine_hz: u64,
    /// Test and diagnostic mode: 1-tick characters (a build fact).
    pub instant: bool,
    /// A card is fitted (in the holder at build).
    pub card_fitted: bool,
    /// The FIQ line (the UPP8M's `hw_fiq` id 9 = CTSI group 0 bit 2 \[C\]).
    pub fiq: NetId,
    /// The scheduler callback its character and kick events are posted under (`0x12` on the UPP8M).
    pub cb: CallbackId,
}

/// Why [`Simif::new`] refused: a zero machine clock.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ZeroMachineClock;

/// SIMIF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Simif {
    /// GISR.
    pub gisr: u16,
    /// SER.
    pub ser: u16,
    /// DMAICVR.
    pub dmaicvr: u16,
    /// RAMCR.
    pub ramcr: u16,
    /// ICVR.
    pub icvr: u16,
    /// RAMPAR.
    pub rampar: u16,
    /// RAMPBR.
    pub rampbr: u16,
    /// COSR/COCR's control word.
    pub cos: u16,
    /// The FIFO RAM.
    pub ram: [u8; RAM],
    /// Port A's free-running address (the UART side).
    pub paa: u16,
    /// Port B's (the MCU side).
    pub pba: u16,
    /// 0 idle, 1 TX, 2 RX.
    pub dir: u8,
    /// CTSISFSSR as last fed.
    pub sfssr: u16,
    /// CTSIMCUCC1 bit 9 as last fed.
    pub clk_on: bool,
    /// The UEM's SUGR as last fed.
    pub sugr: u16,
    /// The UEM's CBCRegR as last fed.
    pub cbcreg: u16,
    /// SUGR bit 3: VSIM on.
    pub vsim: bool,
    /// The machine clock (a build fact).
    pub machine_hz: u64,
    /// A character is on the TX wire.
    pub tx_busy: bool,
    /// One is arriving.
    pub rx_busy: bool,
    /// TX complete owed at the drain.
    pub turn_pending: bool,
    /// The one-shot RX count is armed; in TX, a count has been written since the FIFO's reset.
    pub icvr_armed: bool,
    /// The TX half-empty watermark fired since the last push.
    pub tx_wm_fired: bool,
    /// The card may start no sooner.
    pub next_rx_earliest: u64,
    /// The FIQ line as last driven.
    pub line_hi: bool,
    /// 1-tick characters (a build fact).
    pub instant: bool,
    /// Where the card is.
    pub card: CardSlot,
    /// The card has VCC.
    pub card_powered: bool,
    /// Characters sent.
    pub n_tx: u64,
    /// Characters received.
    pub n_rx: u64,
    /// FIQ raises.
    pub n_irq: u64,
    /// RX overruns.
    pub n_overrun: u64,
    /// Cold resets of the card.
    pub n_card_power: u64,
    fiq: NetId,
    cb: CallbackId,
}

/// The section `upp.simif`. The card's slot is saved as "out of the holder", with "fitted" a derived fact; a load
/// moves the slot to match ([`Simif::card_out`]).
impl Visit for Simif {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("m->gisr");
        v.u16(&mut self.gisr);
        v.field("m->ser");
        v.u16(&mut self.ser);
        v.field("m->dmaicvr");
        v.u16(&mut self.dmaicvr);
        v.field("m->ramcr");
        v.u16(&mut self.ramcr);
        v.field("m->icvr");
        v.u16(&mut self.icvr);
        v.field("m->rampar");
        v.u16(&mut self.rampar);
        v.field("m->rampbr");
        v.u16(&mut self.rampbr);
        v.field("m->cos");
        v.u16(&mut self.cos);
        v.field("m->ram");
        v.bytes(&mut self.ram);
        v.field("m->paa");
        v.u16(&mut self.paa);
        v.field("m->pba");
        v.u16(&mut self.pba);
        v.field("m->dir");
        v.u8(&mut self.dir);
        v.field("m->sfssr");
        v.u16(&mut self.sfssr);
        v.field("m->clk_on");
        v.bool(&mut self.clk_on);
        v.field("m->sugr");
        v.u16(&mut self.sugr);
        v.field("m->cbcreg");
        v.u16(&mut self.cbcreg);
        v.field("m->vsim");
        v.bool(&mut self.vsim);
        v.field("m->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("m->tx_busy");
        v.bool(&mut self.tx_busy);
        v.field("m->rx_busy");
        v.bool(&mut self.rx_busy);
        v.field("m->turn_pending");
        v.bool(&mut self.turn_pending);
        v.field("m->icvr_armed");
        v.bool(&mut self.icvr_armed);
        v.field("m->tx_wm_fired");
        v.bool(&mut self.tx_wm_fired);
        v.field("m->next_rx_earliest");
        v.u64(&mut self.next_rx_earliest);
        v.field("m->line_hi");
        v.bool(&mut self.line_hi);
        v.field("m->instant");
        v.fact(u64::from(self.instant), "the SIM UART's instant mode");
        let fitted = self.card != CardSlot::Empty;
        v.field("fitted ? 1u : 0u");
        v.same_u32(u32::from(fitted), "whether a SIM card is fitted");
        let mut out = self.card == CardSlot::Out;
        v.field("out");
        v.bool(&mut out);
        if v.loading() && v.ok() && fitted && out != (self.card == CardSlot::Out) {
            self.card_out(out);
        }
        v.field("m->card_powered");
        v.bool(&mut self.card_powered);
        v.field("m->n_tx");
        v.u64(&mut self.n_tx);
        v.field("m->n_rx");
        v.u64(&mut self.n_rx);
        v.field("m->n_irq");
        v.u64(&mut self.n_irq);
        v.field("m->n_overrun");
        v.u64(&mut self.n_overrun);
        v.field("m->n_card_power");
        v.u64(&mut self.n_card_power);
    }
}

impl Simif {
    /// A fresh UART after a power-on reset without a context (no line lowered, no event cancelled); the card per
    /// `card_fitted`.
    ///
    /// # Errors
    ///
    /// [`ZeroMachineClock`] for a zero machine clock.
    pub const fn new(cfg: &SimifConfig) -> Result<Simif, ZeroMachineClock> {
        if cfg.machine_hz == 0 {
            return Err(ZeroMachineClock);
        }
        let mut s = Simif {
            gisr: 0,
            ser: 0,
            dmaicvr: 0,
            ramcr: 0,
            icvr: 0,
            rampar: 0,
            rampbr: 0,
            cos: 0,
            ram: [0; RAM],
            paa: 0,
            pba: 0,
            dir: 0,
            sfssr: 8,
            clk_on: false,
            sugr: 0,
            cbcreg: 0,
            vsim: false,
            machine_hz: cfg.machine_hz,
            tx_busy: false,
            rx_busy: false,
            turn_pending: false,
            icvr_armed: false,
            tx_wm_fired: false,
            next_rx_earliest: 0,
            line_hi: false,
            instant: cfg.instant,
            card: if cfg.card_fitted { CardSlot::In } else { CardSlot::Empty },
            card_powered: false,
            n_tx: 0,
            n_rx: 0,
            n_irq: 0,
            n_overrun: 0,
            n_card_power: 0,
            fiq: cfg.fiq,
            cb: cfg.cb,
        };
        s.reset_regs();
        Ok(s)
    }

    /// Registers the block's callback `cb` ([`SimifConfig::cb`]) in the node's event queue.
    ///
    /// # Errors
    ///
    /// The queue's: another handler under the id.
    pub fn register(q: &mut EventQueue, cb: CallbackId) -> Result<(), ngfxe_emu_core::SchedError> {
        q.register(cb, CB_SIMIF_NAME)
    }

    // --- the line --------------------------------------------------------------------------------------------------

    /// The FIQ is a level, GISR ≠ 0; a change is raised or lowered.
    fn line_update(&mut self, fx: &mut Effects) {
        let hi = self.gisr != 0;
        if hi == self.line_hi {
            return;
        }
        self.line_hi = hi;
        if hi {
            self.n_irq += 1;
            fx.raise(self.fiq);
        } else {
            fx.lower(self.fiq);
        }
    }

    fn gisr_set(&mut self, fx: &mut Effects, bits: u16) {
        self.gisr |= bits;
        self.line_update(fx);
    }

    // --- timing ----------------------------------------------------------------------------------------------------

    /// Machine ticks per SIM clock. The CTSI clock is 13 MHz on this board, so the divider enum is unhalved.
    const fn ticks_per_clk(&self) -> u32 {
        let f: u64 = if self.sfssr & 0x000C != 0 {
            3_250_000
        } else if self.sfssr & 0x0003 != 0 {
            1_083_333
        } else {
            3_250_000
        };
        let t = self.machine_hz / f;
        if t != 0 { t as u32 } else { 1 }
    }

    const fn etu_clk(&self) -> u32 {
        const K: [u32; 4] = [372, 64, 32, 16];
        K[(self.ser & 3) as usize]
    }

    const fn char_ticks(&self) -> u64 {
        if self.instant {
            1
        } else {
            12 * self.etu_clk() as u64 * self.ticks_per_clk() as u64
        }
    }

    const fn card_live(&self) -> bool {
        matches!(self.card, CardSlot::In) && self.vsim && self.clk_on
    }

    const fn fifo_level(&self) -> u16 {
        self.pba.wrapping_sub(self.paa)
    }

    const fn rx_unread(&self) -> u16 {
        self.paa.wrapping_sub(self.pba)
    }

    /// In TX: the phone hasn't written all the characters it announced (ICVR + 1). Without a count of this turn's there
    /// is nothing to wait for.
    const fn tx_awaits_more(&self) -> bool {
        self.icvr_armed && self.pba <= self.icvr
    }

    // --- the engines -----------------------------------------------------------------------------------------------

    /// In RX, the count interrupt: when the unread bytes reach ICVR + 1 (armed, once), or half the FIFO (unarmed).
    fn rx_check(&mut self, fx: &mut Effects) {
        if self.dir != 2 {
            return;
        }
        let u = self.rx_unread();
        if self.icvr_armed {
            if u >= self.icvr.wrapping_add(1) {
                self.icvr_armed = false;
                self.gisr_set(fx, GISR_RX_COUNT);
            }
        } else if u >= (RAM / 2) as u16 {
            self.gisr_set(fx, GISR_RX_COUNT);
        }
    }

    /// Starts the next TX character when the transmitter is idle, in TX and clocked; with the FIFO empty, a last chunk
    /// written whole raises TX complete (once a turn).
    fn tx_kick(&mut self, cx: &mut SimifCx<'_>) {
        if self.tx_busy || self.dir != 1 || !self.clk_on {
            return;
        }
        if self.fifo_level() == 0 {
            if self.cos & COS_LAST_CHUNK != 0 && self.turn_pending && !self.tx_awaits_more() {
                self.turn_pending = false;
                self.gisr_set(cx.fx, GISR_TX_DONE);
            }
            return;
        }
        self.tx_busy = true;
        cx.post(self.cb, self.char_ticks(), EV_TX);
    }

    /// Starts the next RX character when the card is live and has one queued, no earlier than `next_rx_earliest`.
    fn rx_kick<K: SimContacts + ?Sized>(&mut self, cx: &mut SimifCx<'_>, card: Option<&mut K>) {
        if self.rx_busy || !self.card_live() {
            return;
        }
        let Some(card) = card else { return };
        if card.out_pending() == 0 {
            return;
        }
        let mut d = self.char_ticks();
        if cx.now.wrapping_add(d) < self.next_rx_earliest {
            d = self.next_rx_earliest.wrapping_sub(cx.now);
        }
        self.rx_busy = true;
        cx.post(self.cb, d, EV_RX);
    }

    /// Handles a due event, outside any callback; `kind` is its `ctx_id`.
    pub fn event<K: SimContacts + ?Sized>(&mut self, cx: &mut Ctx, kind: u16, card: Option<&mut K>) {
        self.event_in(&mut SimifCx::of(cx), kind, card);
    }

    /// [`Simif::event`] on a [`SimifCx`].
    fn event_in<K: SimContacts + ?Sized>(&mut self, cx: &mut SimifCx<'_>, kind: u16, mut card: Option<&mut K>) {
        match kind {
            EV_TX => {
                self.tx_busy = false;
                if self.dir != 1 || self.fifo_level() == 0 {
                    return;
                }
                let b = self.ram[(self.paa & RAM_MASK) as usize];
                self.paa = self.paa.wrapping_add(1);
                self.n_tx += 1;
                if self.card_live()
                    && let Some(c) = card.as_deref_mut()
                {
                    c.rx(b);
                }
                let lvl = self.fifo_level();
                let whole = !self.tx_awaits_more();
                // TX half-empty watermark: the RAM refill handler pushes exactly 16 bytes per refill.
                if whole && lvl <= (RAM / 2) as u16 && lvl > 0 && self.cos & COS_LAST_CHUNK == 0 && !self.tx_wm_fired {
                    self.tx_wm_fired = true;
                    self.gisr_set(cx.fx, GISR_TX_REFILL);
                }
                if lvl == 0 {
                    // Not written whole: the driver was interrupted between two characters, and the turn goes on with
                    // its next one.
                    if whole && self.cos & COS_LAST_CHUNK != 0 {
                        self.turn_pending = false;
                        self.gisr_set(cx.fx, GISR_TX_DONE);
                    } else if whole {
                        self.turn_pending = true;
                        self.gisr_set(cx.fx, GISR_TX_REFILL);
                    }
                    // ISO 7816-3: >= 16 etu between leading edges in opposite directions; this character took 12.
                    self.next_rx_earliest = cx.now.wrapping_add(if self.instant {
                        0
                    } else {
                        (4 + 12) * u64::from(self.etu_clk()) * u64::from(self.ticks_per_clk())
                    });
                } else {
                    self.tx_kick(cx);
                }
                self.rx_kick(cx, card);
            }
            EV_RX => {
                self.rx_busy = false;
                if !self.card_live() {
                    return;
                }
                let Some(c) = card else { return };
                if c.out_pending() == 0 {
                    return;
                }
                if self.dir != 2 {
                    // not listening yet: wait
                    self.rx_busy = true;
                    cx.post(
                        self.cb,
                        u64::from(self.etu_clk()) * u64::from(self.ticks_per_clk()),
                        EV_RX,
                    );
                    return;
                }
                self.ram[(self.paa & RAM_MASK) as usize] = c.out_pop();
                self.paa = self.paa.wrapping_add(1);
                self.n_rx += 1;
                if self.rx_unread() as usize > RAM {
                    self.n_overrun += 1;
                }
                self.rx_check(cx.fx);
                self.rx_kick(cx, Some(c));
            }
            EV_KICK => {
                self.tx_kick(cx);
                self.rx_kick(cx, card);
            }
            _ => {}
        }
    }

    // --- card power ------------------------------------------------------------------------------------------------

    /// VCC to the card follows SUGR, and a cold reset starts the ATR's clock. It posts a KICK at the reset and another
    /// when the card becomes live, so possibly two; both are kept.
    fn power_eval<K: SimContacts + ?Sized>(&mut self, cx: &mut SimifCx<'_>, was_live: bool, card: Option<&mut K>) {
        let vcc = matches!(self.card, CardSlot::In) && self.vsim;
        if vcc && !self.card_powered {
            if let Some(c) = card {
                c.power(true);
            }
            self.card_powered = true;
            self.n_card_power += 1;
            self.next_rx_earliest = cx.now.wrapping_add(if self.instant {
                0
            } else {
                2000 * u64::from(self.ticks_per_clk())
            });
            cx.post(self.cb, 1, EV_KICK);
        } else if !vcc && self.card_powered {
            if matches!(self.card, CardSlot::In)
                && let Some(c) = card
            {
                c.power(false);
            }
            self.card_powered = false;
        }
        if self.card_live() && !was_live {
            cx.post(self.cb, 1, EV_KICK);
        }
    }

    /// The clock input from the CTSI: SFSSR (0 keeps the last) and CC1 bit 9. A CTSI register write calls it with the
    /// access's [`Effects`] and no queue; the UPP reset with the whole context.
    pub fn clock<K: SimContacts + ?Sized>(
        &mut self,
        cx: &mut SimifCx<'_>,
        sfssr: u16,
        clk_on: bool,
        card: Option<&mut K>,
    ) {
        let was = self.card_live();
        if sfssr != 0 {
            self.sfssr = sfssr;
        }
        self.clk_on = clk_on;
        self.power_eval(cx, was, card);
    }

    /// The supply input from the UEM: SUGR and CBCRegR; SUGR bit 3 is VSIM \[C\]. The UEM's
    /// `ngfxe_pmic_uem::UemPorts::sim_supply(cx, sugr, cbcreg)` calls it inside its bracket of a CBUS retirement
    /// (posts deferred), and at the watchdog's power-off, the PURX release and the UPP reset (posts at once).
    pub fn supply<K: SimContacts + ?Sized>(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16, card: Option<&mut K>) {
        let was = self.card_live();
        self.sugr = sugr;
        self.cbcreg = cbcreg;
        self.vsim = sugr & 0x0008 != 0;
        self.power_eval(&mut SimifCx::of(cx), was, card);
    }

    /// Takes the card out of the holder or puts it back. Out, it answers nothing and loses VCC; back, it powers up cold
    /// at the next VCC rise. Does nothing with no card to move.
    pub const fn card_out(&mut self, out: bool) {
        match (out, self.card) {
            (true, CardSlot::In) => {
                self.card = CardSlot::Out;
                self.card_powered = false;
            }
            (false, CardSlot::Out) => {
                self.card = CardSlot::In;
                self.card_powered = false;
            }
            _ => {}
        }
    }

    /// Inserts a card, or removes it with `false`: not powered either way.
    pub const fn attach_card(&mut self, fitted: bool) {
        self.card = if fitted { CardSlot::In } else { CardSlot::Empty };
        self.card_powered = false;
    }

    // --- the registers ---------------------------------------------------------------------------------------------

    fn now(&self, a: &Access) -> u64 {
        crate::clock::ticks(a.time)
    }

    fn rd_gisr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.gisr)
    }
    fn wr_gisr(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.gisr &= !(v as u16);
        self.line_update(fx);
    }
    fn rd_ser(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.ser)
    }
    fn wr_ser(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.ser = v as u16;
    }
    fn rd_dmaicvr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.dmaicvr)
    }
    fn wr_dmaicvr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.dmaicvr = v as u16;
    }
    fn rd_ramcr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.ramcr)
    }
    fn wr_ramcr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if v & 0x0038 != 0 {
            self.paa = 0;
            self.pba = 0;
            self.turn_pending = false;
            // a count left over from receiving says nothing about this turn
            if v & 3 == 1 {
                self.icvr_armed = false;
            }
        }
        self.ramcr = (v & !0x0038) as u16;
        self.dir = if v & 2 != 0 {
            2
        } else if v & 1 != 0 {
            1
        } else {
            0
        };
        if self.dir == 2 {
            self.rx_check(fx);
            let now = self.now(a);
            SimifCx { fx, sched: None, now }.post(self.cb, 1, EV_KICK);
        }
    }
    fn rd_icvr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.icvr)
    }
    fn wr_icvr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.icvr = v as u16;
        self.icvr_armed = true;
        self.rx_check(fx);
        self.tx_over(a, fx);
    }
    fn rd_rampar(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.rampar)
    }
    fn wr_rampar(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.rampar = v as u16;
        self.ram[(self.paa & RAM_MASK) as usize] = v as u8;
        self.paa = self.paa.wrapping_add(1);
    }
    fn rd_rampbr(&mut self, _: &Access, fx: &mut Effects) -> u32 {
        let b = self.ram[(self.pba & RAM_MASK) as usize];
        if self.rx_unread() != 0 {
            self.pba = self.pba.wrapping_add(1);
        }
        self.rx_check(fx);
        u32::from(b)
    }
    fn wr_rampbr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.rampbr = v as u16;
        self.ram[(self.pba & RAM_MASK) as usize] = v as u8;
        self.pba = self.pba.wrapping_add(1);
        self.tx_wm_fired = false;
        if self.dir == 1 {
            self.turn_pending = true;
            let now = self.now(a);
            SimifCx { fx, sched: None, now }.post(self.cb, 0, EV_KICK);
        }
    }
    fn rd_rampaa(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.paa & RAM_MASK)
    }
    fn rd_rampba(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.pba & RAM_MASK)
    }
    fn rd_cosr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cos)
    }
    fn wr_cosr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.cos |= v as u16;
        if v & u32::from(COS_LAST_CHUNK) != 0 {
            self.tx_over(a, fx);
        }
    }
    /// Completes a turn whose FIFO drained before the phone had said that nothing follows ("last chunk queued", or a
    /// new count that is reached).
    fn tx_over(&mut self, a: &Access, fx: &mut Effects) {
        if self.cos & COS_LAST_CHUNK != 0
            && self.dir == 1
            && self.fifo_level() == 0
            && !self.tx_busy
            && self.turn_pending
            && !self.tx_awaits_more()
        {
            self.turn_pending = false;
            self.gisr_set(fx, GISR_TX_DONE);
            let now = self.now(a);
            self.next_rx_earliest = now.wrapping_add(if self.instant {
                0
            } else {
                4 * u64::from(self.etu_clk()) * u64::from(self.ticks_per_clk())
            });
        }
    }
    fn rd_cocr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(!self.cos)
    }
    fn wr_cocr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cos &= !(v as u16);
    }

    /// The reset's registers: DMAICVR/RAMCR/ICVR/COS take ESIM's reset values \[S\].
    const fn reset_regs(&mut self) {
        self.gisr = 0;
        self.ser = 0;
        self.dmaicvr = 0x000F;
        self.ramcr = 0x0036;
        self.icvr = 0x000F;
        self.cos = 0xF9E8;
        self.paa = 0;
        self.pba = 0;
        self.dir = 0;
        self.tx_busy = false;
        self.rx_busy = false;
        self.turn_pending = false;
        self.icvr_armed = false;
    }

    /// The block's report: one line (`simif …`).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "simif     card={} powered={}  tx={} rx={} fiq={} overrun={} gisr={:02X} dir={} ser={} sfssr={} clk={} \
             vsim={} vsel={}",
            if matches!(self.card, CardSlot::In) {
                "present"
            } else {
                "ABSENT"
            },
            i32::from(self.card_powered),
            self.n_tx,
            self.n_rx,
            self.n_irq,
            self.n_overrun,
            self.gisr,
            self.dir,
            self.ser,
            self.sfssr,
            i32::from(self.clk_on),
            i32::from(self.vsim),
            if self.cbcreg & 0x08 != 0 { "3V" } else { "1.8V" }
        )
    }
}

regs! {
    /// The table: every slot L2, no contract.
    pub const REGS: RegTable<Simif> = "SIMIF" {
        0x00 SIMIFGISR    L2 off rw(Simif::rd_gisr, Simif::wr_gisr);
        0x02 SIMIFSER     L2 off rw(Simif::rd_ser, Simif::wr_ser);
        0x04 SIMIFDMAICVR L2 off rw(Simif::rd_dmaicvr, Simif::wr_dmaicvr);
        0x06 SIMIFRAMCR   L2 off rw(Simif::rd_ramcr, Simif::wr_ramcr);
        0x08 SIMIFICVR    L2 off rw(Simif::rd_icvr, Simif::wr_icvr);
        0x0A SIMIFRAMPAR  L2 off rw(Simif::rd_rampar, Simif::wr_rampar);
        0x0C SIMIFRAMPBR  L2 off rw(Simif::rd_rampbr, Simif::wr_rampbr);
        0x0E SIMIFRAMPAA  L2 off r(Simif::rd_rampaa);
        0x10 SIMIFRAMPBA  L2 off r(Simif::rd_rampba);
        0x12 SIMIFCOSR    L2 off rw(Simif::rd_cosr, Simif::wr_cosr);
        0x14 SIMIFCOCR    L2 off rw(Simif::rd_cocr, Simif::wr_cocr);
    }
}

impl Device for Simif {
    const FIDELITY: Fidelity = Fidelity {
        device: "SIMIF",
        rung: Rung::L2,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    /// Side-effect free: RAMPBR (a pop) and anything past the table read 0.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(match off {
            0x00 => u32::from(self.gisr),
            0x02 => u32::from(self.ser),
            0x04 => u32::from(self.dmaicvr),
            0x06 => u32::from(self.ramcr),
            0x08 => u32::from(self.icvr),
            0x0A => u32::from(self.rampar),
            0x0E => u32::from(self.paa & RAM_MASK),
            0x10 => u32::from(self.pba & RAM_MASK),
            0x12 => u32::from(self.cos),
            0x14 => u32::from(!self.cos),
            _ => 0,
        })
    }

    /// Resets the registers and lowers the line if it was up. Between instructions (never inside a callback) it also
    /// cancels the character events in flight.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.reset_regs();
        if self.line_hi {
            cx.fx.lower(self.fiq);
        }
        self.line_hi = false;
        if !cx.fx.in_callback() {
            for k in EV_TX..=EV_KICK {
                let _ = cx.sched.cancel(self.cb, k);
            }
        }
    }
}
