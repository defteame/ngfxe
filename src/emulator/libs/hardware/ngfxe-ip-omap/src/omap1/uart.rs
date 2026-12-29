// SPDX-License-Identifier: MPL-2.0

//! The three UARTs at [`BASES`]: 16C750-like, with 64-byte FIFOs, settable trigger levels, hardware flow control and
//! DMA requests \[C:doc: SPRU676\].
//!
//! - **Rate.** A bit takes 16 times the divisor of the UART's clock, 12 MHz or 48 MHz by the configuration module's
//!   choice, a quarter of it with `MCR`'s `CLKSEL`; `OSC_12M_SEL` divides by 6.5 more \[C:doc: tables 33 and 40\]. A
//!   divisor of 0 stops the UART.
//! - **Sending.** A character leaves the FIFO as it starts and is the node's to hand to its link ([`Uart::take_out`]);
//!   it lasts its start, data, parity and stop bits. With automatic CTS none starts while CTS is high.
//! - **Receiving.** The link delivers a character as it ends. One that finds the FIFO full is lost and sets
//!   `LSR`'s overrun bit \[C:doc: §3.1\].
//! - **RTS.** `MCR`'s bit, or with automatic RTS high from `TCR`'s halt level until the FIFO is down to its start
//!   level \[C:doc: §5.9\].
//! - **Trigger levels** \[C:doc: tables 36 and 37\]: the receiver's counts characters waiting, the transmitter's
//!   free places.
//! - **Interrupts** by table 42's priorities; the transmitter's stands while enough places are free. The time-out comes
//!   when characters wait and the line stays quiet for four words and 12 bits \[C:doc: §5.7\].
//! - **DMA.** A request stands until as many bytes as the trigger level have been moved, then stands again if the FIFO
//!   still asks \[C:doc: §5.5.2\].
//!
//! `FCR`'s low bits act whenever they are written, where TI allows it only with the divisor 0 \[S\]. UART3 has the
//! infrared's SIR mode too ([`sir`]). The software flow control and the autobauding are not here: their registers keep
//! what software writes; a mode other than the two sends and receives nothing.

pub mod sir;

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, LinkItem, NetId, ResetKind, Time, Timed, Width};

use self::sir::Sir;

/// UART1's, UART2's and UART3's bases \[C:doc: SPRU676 §3.1 and §7\].
pub const BASES: [u32; 3] = [0xFFFB_0000, 0xFFFB_0800, 0xFFFB_9800];
/// A UART's window.
pub const SIZE: u32 = 0x100;
/// Each FIFO's places.
pub const FIFO: usize = 64;

/// `RHR`, `THR`; `DLL` with `LCR`'s `DIV_EN`.
pub const RHR: u32 = 0x00;
/// `IER`; `DLH` with `DIV_EN`.
pub const IER: u32 = 0x04;
/// `IIR`, `FCR`; `EFR` with `LCR` [`LCR_EFR`].
pub const IIR: u32 = 0x08;
/// `LCR`.
pub const LCR: u32 = 0x0C;
/// `MCR`; `XON1` with `LCR` [`LCR_EFR`].
pub const MCR: u32 = 0x10;
/// `LSR`; `XON2` with `LCR` [`LCR_EFR`].
pub const LSR: u32 = 0x14;
/// `MSR`, `TCR`; `XOFF1` with `LCR` [`LCR_EFR`].
pub const MSR: u32 = 0x18;
/// `SPR`, `TLR`; `XOFF2` with `LCR` [`LCR_EFR`].
pub const SPR: u32 = 0x1C;
/// `MDR1`.
pub const MDR1: u32 = 0x20;
/// `UASR`, read-only.
pub const UASR: u32 = 0x38;
/// `SCR`.
pub const SCR: u32 = 0x40;
/// `SSR`, read-only.
pub const SSR: u32 = 0x44;
/// `OSC_12M_SEL`, write-only.
pub const OSC_12M_SEL: u32 = 0x4C;
/// `MVR`, read-only; 0 here \[U\].
pub const MVR: u32 = 0x50;

/// `LCR`'s value that opens `EFR` and the software flow control's characters.
pub const LCR_EFR: u8 = 0xBF;
/// `LCR`'s `DIV_EN`.
pub const DIV_EN: u8 = 1 << 7;
/// `EFR`'s `ENHANCED_EN`.
pub const ENHANCED_EN: u8 = 1 << 4;
/// `EFR`'s `AUTO_RTS_EN`.
pub const AUTO_RTS_EN: u8 = 1 << 6;
/// `EFR`'s `AUTO_CTS_EN`.
pub const AUTO_CTS_EN: u8 = 1 << 7;
/// `MCR`'s `RTS`.
pub const MCR_RTS: u8 = 1 << 1;
/// `MCR`'s `DTR`.
pub const MCR_DTR: u8 = 1 << 0;
/// `MCR`'s `LOOPBACK_EN`.
pub const LOOPBACK_EN: u8 = 1 << 4;
/// `MCR`'s `TCR_TLR`.
pub const TCR_TLR: u8 = 1 << 6;
/// `MCR`'s `CLKSEL`.
pub const CLKSEL: u8 = 1 << 7;
/// `FCR`'s `FIFO_EN`.
pub const FIFO_EN: u8 = 1 << 0;
/// `FCR`'s `RX_FIFO_CLEAR`.
pub const RX_FIFO_CLEAR: u8 = 1 << 1;
/// `FCR`'s `TX_FIFO_CLEAR`.
pub const TX_FIFO_CLEAR: u8 = 1 << 2;
/// `FCR`'s `DMA_MODE`.
pub const DMA_MODE: u8 = 1 << 3;

/// `LSR`'s bits.
pub mod line {
    /// A character waits.
    pub const RX_FIFO_E: u8 = 1 << 0;
    /// One was lost.
    pub const RX_OE: u8 = 1 << 1;
    /// The next one's parity is wrong.
    pub const RX_PE: u8 = 1 << 2;
    /// Its stop bit is.
    pub const RX_FE: u8 = 1 << 3;
    /// It is a break.
    pub const RX_BI: u8 = 1 << 4;
    /// The transmit FIFO is empty.
    pub const TX_FIFO_E: u8 = 1 << 5;
    /// So is the shift register.
    pub const TX_SR_E: u8 = 1 << 6;
    /// An erroneous character waits.
    pub const RX_FIFO_STS: u8 = 1 << 7;
}

/// `IER`'s bits.
pub mod enable {
    /// `RHR_IT`, the time-out's too.
    pub const RHR: u8 = 1 << 0;
    /// `THR_IT`.
    pub const THR: u8 = 1 << 1;
    /// `LINE_STS_IT`.
    pub const LINE: u8 = 1 << 2;
    /// `MODEM_STS_IT`.
    pub const MODEM: u8 = 1 << 3;
    /// `RTS_IT`.
    pub const RTS: u8 = 1 << 6;
    /// `CTS_IT`.
    pub const CTS: u8 = 1 << 7;
}

/// `IIR`'s bits 5:0 a source.
pub mod source {
    /// None.
    pub const NONE: u8 = 0b00_0001;
    /// A received character's fault.
    pub const LINE: u8 = 0b00_0110;
    /// Characters wait below the receive trigger and none has come for a while.
    pub const TIMEOUT: u8 = 0b00_1100;
    /// Received characters wait.
    pub const RHR: u8 = 0b00_0100;
    /// There is room to send.
    pub const THR: u8 = 0b00_0010;
    /// A modem line changed.
    pub const MODEM: u8 = 0b00_0000;
    /// `RTS` or `CTS` went high.
    pub const FLOW: u8 = 0b10_0000;
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy a UART.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uart", STATE_VERSION);

/// The nets a UART drives (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UartNets {
    /// Its interrupt.
    pub irq: Option<NetId>,
    /// Its transmitter's DMA request.
    pub tx_dma: Option<NetId>,
    /// Its receiver's.
    pub rx_dma: Option<NetId>,
}

/// One UART.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "u->")]
pub struct Uart {
    /// The nets it drives.
    #[skip(wiring)]
    pub nets: UartNets,
    /// Whether it has the infrared's mode (wiring).
    #[skip(wiring)]
    infrared: bool,
    /// Its functional clock, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// `DLH` and `DLL`.
    #[state]
    pub divisor: u16,
    /// `IER`.
    #[state]
    pub ier: u8,
    /// `FCR` but its two clears.
    #[state]
    pub fcr: u8,
    /// `EFR`.
    #[state]
    pub efr: u8,
    /// `LCR`.
    #[state]
    pub lcr: u8,
    /// `MCR`.
    #[state]
    pub mcr: u8,
    /// `XON1`, `XON2`, `XOFF1`, `XOFF2`.
    #[state]
    pub flow_chars: [u8; 4],
    /// `TCR`.
    #[state]
    pub tcr: u8,
    /// `TLR`.
    #[state]
    pub tlr: u8,
    /// `SPR`.
    #[state]
    pub spr: u8,
    /// `MDR1`.
    #[state]
    pub mdr1: u8,
    /// `SCR`.
    #[state]
    pub scr: u8,
    /// `OSC_12M_SEL`.
    #[state]
    pub osc_12m: bool,
    /// The infrared's mode, a section of its own ([`sir::SECTION`]).
    #[skip(wiring)]
    pub sir: Sir,
    /// The receive FIFO's characters.
    #[state]
    rx: [u8; FIFO],
    /// Their errors, in [`line`]'s bits.
    #[state]
    rx_err: [u8; FIFO],
    /// Its oldest one's place.
    #[state]
    rx_at: u8,
    /// Characters in it.
    #[state]
    pub rx_n: u8,
    /// `LSR`'s `RX_OE`.
    #[state]
    pub overrun: bool,
    /// The transmit FIFO's characters.
    #[state]
    tx: [u8; FIFO],
    /// Its oldest one's place.
    #[state]
    tx_at: u8,
    /// Characters in it.
    #[state]
    pub tx_n: u8,
    /// A character is in the shift register ...
    #[state]
    pub sending: bool,
    /// ... until this time ...
    #[state]
    end: u64,
    /// ... and is this one, for the loop back.
    #[state]
    shift: u8,
    /// The character that started and the node has not taken.
    #[skip(transient)]
    out: Option<u8>,
    /// When the receiver times out, [`Time::NEVER`]'s value for never.
    #[state]
    stale: u64,
    /// The receiver timed out and its characters still wait.
    #[state]
    timed_out: bool,
    /// The level of the RTS pin: high is not ready.
    #[state]
    pub rts: bool,
    /// The level of the CTS pin.
    #[state]
    pub cts: bool,
    /// The level of the DSR pin.
    #[state]
    pub dsr: bool,
    /// `MSR`'s two change bits.
    #[state]
    changed: u8,
    /// A CTS or RTS pin went high with its interrupt on, `IIR` not yet read.
    #[state]
    went_high: bool,
    /// `SSR`'s `RX_CTS_DSR_WAKE_UP_STS`.
    #[state]
    woken: bool,
    /// Bytes to move before the transmitter's DMA request falls, 0 while none stands.
    #[state]
    tx_ask: u8,
    /// Bytes to move before the receiver's does.
    #[state]
    rx_ask: u8,
    /// Whether the interrupt stands.
    #[state]
    irq: bool,
    /// Characters sent.
    #[state]
    pub n_tx: u64,
    /// Characters received.
    #[state]
    pub n_rx: u64,
    /// Characters lost: written to a full FIFO, received with it full or with the UART off.
    #[state]
    pub n_lost: u64,
    /// Whether the character's time may have changed since the node last asked.
    #[skip(transient)]
    frame_moved: bool,
    /// Whether the RTS pin changed since the node last asked.
    #[skip(transient)]
    rts_moved: bool,
}

impl Uart {
    /// A UART at its reset \[C:doc: tables 14 to 41\], its pins high.
    #[must_use]
    pub const fn new(nets: UartNets) -> Uart {
        Uart {
            nets,
            infrared: false,
            clock: None,
            divisor: 0,
            ier: 0,
            fcr: 0,
            efr: 0,
            lcr: 0,
            mcr: 0,
            flow_chars: [0; 4],
            tcr: 0x0F,
            tlr: 0,
            spr: 0,
            mdr1: 7,
            scr: 0,
            osc_12m: false,
            sir: Sir::new(),
            rx: [0; FIFO],
            rx_err: [0; FIFO],
            rx_at: 0,
            rx_n: 0,
            overrun: false,
            tx: [0; FIFO],
            tx_at: 0,
            tx_n: 0,
            sending: false,
            end: 0,
            shift: 0,
            out: None,
            stale: Time::NEVER.0,
            timed_out: false,
            rts: true,
            cts: true,
            dsr: true,
            changed: 0,
            went_high: false,
            woken: false,
            tx_ask: 0,
            rx_ask: 0,
            irq: false,
            n_tx: 0,
            n_rx: 0,
            n_lost: 0,
            frame_moved: false,
            rts_moved: false,
        }
    }

    /// The same UART with the infrared's mode, as UART3 has it.
    #[must_use]
    pub const fn with_infrared(self) -> Uart {
        Uart { infrared: true, ..self }
    }

    // --- the frame -----------------------------------------------------------------------------------------------

    /// Whether it sends and receives: a mode, a divisor and a clock.
    #[must_use]
    pub const fn runs(&self) -> bool {
        self.moded() && self.half_bit() != 0 && self.clock.is_some()
    }

    /// Whether it is in the UART mode or in the infrared's.
    const fn moded(&self) -> bool {
        self.mdr1 & 7 == 0 || self.in_sir()
    }

    /// Whether it is in the infrared's SIR mode: its characters are the light's.
    #[must_use]
    pub const fn in_sir(&self) -> bool {
        self.infrared && self.mdr1 & 7 == sir::MODE
    }

    /// Its clocks half a bit.
    const fn half_bit(&self) -> u64 {
        let d = self.divisor as u64 * if self.osc_12m { 13 * 4 } else { 8 };
        if self.mcr & CLKSEL != 0 { d * 4 } else { d }
    }

    /// A character's half bits: start, data, parity and stop \[C:doc: table 18\]; the light's are always eight data
    /// bits and one stop bit.
    const fn halves(&self) -> u64 {
        if self.in_sir() {
            return 2 * (1 + 8 + 1);
        }
        let data = 5 + (self.lcr & 3) as u64;
        let parity = (self.lcr >> 3 & 1) as u64;
        let stop = match (self.lcr >> 2 & 1, data) {
            (0, _) => 2,
            (_, 5) => 3,
            _ => 4,
        };
        2 * (1 + data + parity) + stop
    }

    /// `n` half bits in ticks; 0 with no clock.
    fn ticks(&self, n: u64) -> u64 {
        self.clock.map_or(0, |c| c.edge_time(Time::ZERO, n * self.half_bit()).0)
    }

    /// How long a character lasts in ticks, 0 while the UART is off: what the link checks a sender's against.
    #[must_use]
    pub fn char_ticks(&self) -> u32 {
        if self.runs() {
            u32::try_from(self.ticks(self.halves())).unwrap_or(u32::MAX)
        } else {
            0
        }
    }

    /// Whether the character's time may have changed, once: the node then tells the link ([`LinkItem::CharTime`]).
    pub const fn take_frame_moved(&mut self) -> bool {
        let m = self.frame_moved;
        self.frame_moved = false;
        m
    }

    /// Whether the RTS pin changed, once: its level is [`Uart::rts`].
    pub const fn take_rts_moved(&mut self) -> bool {
        let m = self.rts_moved;
        self.rts_moved = false;
        m
    }

    /// Whether a character started that [`Uart::take_out`] has not handed over.
    #[must_use]
    pub const fn started(&self) -> bool {
        self.out.is_some()
    }

    /// The character that started since the last call, for the link; a looped-back UART's stays inside.
    pub fn take_out(&mut self) -> Option<LinkItem> {
        let b = self.out.take()?;
        Some(LinkItem::char(u16::from(b), self.char_ticks()))
    }

    /// The node gives the UART's clock (`None` while it stands) at `t`. A character under way keeps its end.
    pub fn set_clock(&mut self, clock: Option<ClockDomain>, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        if self.clock != clock {
            self.clock = clock;
            self.frame_moved = true;
        }
        self.start(t);
        self.settle(fx);
    }

    // --- the levels ----------------------------------------------------------------------------------------------

    const fn fifos(&self) -> bool {
        self.fcr & FIFO_EN != 0
    }

    /// The places a FIFO has.
    const fn depth(&self) -> u8 {
        if self.fifos() { FIFO as u8 } else { 1 }
    }

    /// Characters waiting for the receiver to ask \[C:doc: table 37\].
    const fn rx_level(&self) -> u8 {
        if !self.fifos() {
            return 1;
        }
        let tlr = self.tlr >> 4;
        let level = match (self.scr >> 7, tlr) {
            (0, 0) => [8, 16, 56, 60][(self.fcr >> 6) as usize],
            (0, _) => tlr * 4,
            _ => tlr * 4 + (self.fcr >> 6),
        };
        if level == 0 { 1 } else { level }
    }

    /// Free places for the transmitter to ask \[C:doc: table 36; the four fixed levels by table 16\].
    const fn tx_level(&self) -> u8 {
        if !self.fifos() {
            return 1;
        }
        let tlr = self.tlr & 15;
        let level = match (self.scr >> 6 & 1, tlr) {
            (0, 0) => [8, 16, 56, 60][(self.fcr >> 4 & 3) as usize],
            (0, _) => tlr * 4,
            _ => tlr * 4 + (self.fcr >> 4 & 3),
        };
        if level == 0 { 1 } else { level }
    }

    /// The DMA requests the mode has: the transmitter's, the receiver's \[C:doc: table 17\].
    const fn dma(&self) -> (bool, bool) {
        let mode = if self.scr & 1 != 0 {
            self.scr >> 1 & 3
        } else {
            self.fcr >> 3 & 1
        };
        (mode == 1 || mode == 3, mode == 1 || mode == 2)
    }

    const fn thr_asks(&self) -> bool {
        if self.scr & 1 << 3 != 0 {
            self.tx_n == 0 && !self.sending
        } else {
            self.depth() - self.tx_n >= self.tx_level()
        }
    }

    /// `LSR` but its overrun's clearing read.
    #[must_use]
    pub fn lsr(&self) -> u8 {
        if self.in_sir() {
            let rx = if self.rx_n == 0 { sir::line::RX_FIFO_E } else { 0 };
            let tx = if self.tx_n == 0 { sir::line::THR_EMPTY } else { 0 };
            return self.sir.line() | rx | tx;
        }
        let mut v = 0;
        if self.rx_n != 0 {
            v |= line::RX_FIFO_E | self.rx_err[usize::from(self.rx_at)];
        }
        if self.rx_bad() {
            v |= line::RX_FIFO_STS;
        }
        if self.overrun {
            v |= line::RX_OE;
        }
        if self.tx_n == 0 {
            v |= line::TX_FIFO_E;
            if !self.sending {
                v |= line::TX_SR_E;
            }
        }
        v
    }

    /// Whether an erroneous character waits.
    fn rx_bad(&self) -> bool {
        (0..usize::from(self.rx_n)).any(|n| self.rx_err[(usize::from(self.rx_at) + n) % FIFO] != 0)
    }

    /// The infrared's events `IER` has on, as `IIR` shows them.
    fn events(&self) -> u8 {
        let mut v = self.sir.events();
        if self.rx_n >= self.rx_level() {
            v |= sir::event::RHR;
        }
        if self.thr_asks() {
            v |= sir::event::THR;
        }
        v & self.ier
    }

    /// `IIR`'s source, the highest priority's \[C:doc: table 24\].
    fn source(&self) -> u8 {
        if self.ier & enable::LINE != 0 && (self.overrun || self.rx_bad()) {
            source::LINE
        } else if self.ier & enable::RHR != 0 && self.timed_out {
            source::TIMEOUT
        } else if self.ier & enable::RHR != 0 && self.rx_n >= self.rx_level() {
            source::RHR
        } else if self.ier & enable::THR != 0 && self.mdr1 & 7 == 0 && self.thr_asks() {
            source::THR
        } else if self.ier & enable::MODEM != 0 && self.changed != 0 {
            source::MODEM
        } else if self.went_high {
            source::FLOW
        } else {
            source::NONE
        }
    }

    /// RTS, the interrupt and the DMA requests follow the state.
    fn settle(&mut self, fx: &mut Effects) {
        self.settle_rts();
        let asks = if self.in_sir() {
            self.events() != 0
        } else {
            self.source() != source::NONE
        };
        let irq = asks || self.woken;
        if irq != self.irq {
            self.irq = irq;
            if let Some(net) = self.nets.irq {
                if irq {
                    fx.raise(net);
                } else {
                    fx.lower(net);
                }
            }
        }
        let (tx, rx) = self.dma();
        let on = self.moded();
        let tx = if on && tx && self.depth() - self.tx_n >= self.tx_level() {
            self.tx_level()
        } else {
            0
        };
        let rx = if on && rx && self.rx_n >= self.rx_level() {
            self.rx_level()
        } else {
            0
        };
        Self::ask(&mut self.tx_ask, tx, self.nets.tx_dma, fx);
        Self::ask(&mut self.rx_ask, rx, self.nets.rx_dma, fx);
    }

    /// A request that does not stand rises with `level` bytes to move, if the FIFO asks (`level` not 0).
    fn ask(left: &mut u8, level: u8, net: Option<NetId>, fx: &mut Effects) {
        if *left == 0 && level != 0 {
            *left = level;
            if let Some(net) = net {
                fx.raise(net);
            }
        }
    }

    /// A byte moved: the request that stands falls with its last.
    fn moved(left: &mut u8, net: Option<NetId>, fx: &mut Effects) {
        if *left != 0 {
            *left -= 1;
            if *left == 0
                && let Some(net) = net
            {
                fx.lower(net);
            }
        }
    }

    /// A request that stands falls: its FIFO was emptied or its mode went.
    fn withdraw(&mut self, fx: &mut Effects) {
        for (left, net) in [
            (&mut self.tx_ask, self.nets.tx_dma),
            (&mut self.rx_ask, self.nets.rx_dma),
        ] {
            if *left != 0 {
                *left = 0;
                if let Some(net) = net {
                    fx.lower(net);
                }
            }
        }
    }

    fn settle_rts(&mut self) {
        let level = if self.efr & AUTO_RTS_EN == 0 {
            self.mcr & MCR_RTS == 0
        } else if self.rx_n >= (self.tcr & 15) * 4 {
            true
        } else {
            self.rts && self.rx_n > (self.tcr >> 4) * 4
        };
        if level != self.rts {
            self.rts = level;
            self.rts_moved = true;
            self.went_high |= level && self.ier & enable::RTS != 0;
        }
    }

    // --- the transmitter -----------------------------------------------------------------------------------------

    /// Starts the next character at `t` if one waits and may go.
    fn start(&mut self, t: Time) {
        let held = self.efr & AUTO_CTS_EN != 0 && self.cts && self.mcr & LOOPBACK_EN == 0;
        if self.sending || !self.runs() {
            return;
        }
        let b = if self.in_sir() {
            self.sir.begin(self.tx_n != 0, self.mdr1);
            let (tx, at, n) = (&self.tx, &mut self.tx_at, &mut self.tx_n);
            self.sir.next(|| Self::pop(tx, at, n))
        } else if held {
            None
        } else {
            Self::pop(&self.tx, &mut self.tx_at, &mut self.tx_n).map(|b| b & self.data_mask())
        };
        let Some(b) = b else {
            return;
        };
        self.sending = true;
        self.shift = b;
        self.end = t.0.saturating_add(self.ticks(self.halves()));
        self.n_tx += 1;
        if self.mcr & LOOPBACK_EN == 0 {
            self.out = Some(b);
        }
    }

    /// The oldest of the `n` characters in `fifo` from `at` on, taken off it.
    fn pop(fifo: &[u8; FIFO], at: &mut u8, n: &mut u8) -> Option<u8> {
        *n = n.checked_sub(1)?;
        let b = fifo[usize::from(*at) % FIFO];
        *at = (*at + 1) % FIFO as u8;
        Some(b)
    }

    const fn data_mask(&self) -> u8 {
        0xFF >> (3 - (self.lcr & 3))
    }

    /// Everything due by `t`: characters that end, the next ones that start, the receiver's time-out.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let mut any = false;
        while self.sending && self.end <= t.0 {
            any = true;
            let end = Time(self.end);
            self.sending = false;
            if self.in_sir() {
                self.sir.character_out();
            } else if self.mcr & LOOPBACK_EN != 0 {
                self.take(self.shift, 0, end);
            }
            self.start(end);
        }
        if self.stale <= t.0 {
            any = true;
            self.stale = Time::NEVER.0;
            self.timed_out = self.rx_n != 0;
        }
        if any {
            self.settle(fx);
        }
    }

    // --- the receiver --------------------------------------------------------------------------------------------

    /// A character off the line, ended at `t`; `flags` are the link's.
    pub fn receive(&mut self, data: u16, flags: u8, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        self.wake_up();
        if self.runs() && self.in_sir() {
            let b = self.sir.hear(data as u8, self.rx_n < self.depth());
            if let Some(b) = b {
                self.take(b, 0, t);
            }
        } else if self.runs() && self.mcr & LOOPBACK_EN == 0 {
            let err = match flags {
                f if f & LinkItem::BREAK != 0 => line::RX_BI,
                f if f & LinkItem::FRAMING != 0 => line::RX_FE,
                _ => 0,
            };
            self.take(data as u8 & self.data_mask(), err, t);
        } else {
            self.n_lost += 1;
        }
        self.settle(fx);
    }

    /// A character into the receive FIFO.
    fn take(&mut self, b: u8, err: u8, t: Time) {
        if self.rx_n >= self.depth() {
            self.overrun = true;
            self.n_lost += 1;
        } else {
            let at = (usize::from(self.rx_at) + usize::from(self.rx_n)) % FIFO;
            self.rx[at] = b;
            self.rx_err[at] = err;
            self.rx_n += 1;
            self.n_rx += 1;
        }
        self.quiet_from(t);
    }

    /// The time-out counts from `t` again, while characters wait in the FIFO.
    fn quiet_from(&mut self, t: Time) {
        let word = 5 + u64::from(self.lcr & 3);
        self.timed_out = false;
        self.stale = if self.rx_n != 0 && self.fifos() && self.runs() && !self.in_sir() {
            t.0.saturating_add(self.ticks(2 * (4 * word + 12)))
        } else {
            Time::NEVER.0
        };
    }

    /// The board drives CTS to `level` at `t`: high is not ready.
    pub fn drive_cts(&mut self, level: bool, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        if level != self.cts {
            self.cts = level;
            self.changed |= 1;
            self.went_high |= level && self.ier & enable::CTS != 0;
            if !level {
                self.wake_up();
            }
            self.start(t);
            self.settle(fx);
        }
    }

    /// The board drives DSR to `level` at `t`.
    pub fn drive_dsr(&mut self, level: bool, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        if level != self.dsr {
            self.dsr = level;
            self.changed |= 2;
            self.went_high |= level && self.scr & 1 << 5 != 0;
            if !level {
                self.wake_up();
            }
            self.settle(fx);
        }
    }

    /// RX, CTS or DSR fell: the wake-up interrupt, where `SCR` has it on.
    const fn wake_up(&mut self) {
        self.woken |= self.scr & 1 << 4 != 0;
    }

    // --- the registers -------------------------------------------------------------------------------------------

    /// Whether `TCR` and `TLR` stand at their offsets.
    const fn levels_open(&self) -> bool {
        self.efr & ENHANCED_EN != 0 && self.mcr & TCR_TLR != 0
    }

    /// The register at `off` as `LCR` maps it, with no read's effect.
    #[must_use]
    pub fn value(&self, off: u32) -> u8 {
        let div = self.lcr & DIV_EN != 0;
        let efr = self.lcr == LCR_EFR;
        match off & !3 {
            RHR if div => self.divisor as u8,
            RHR if self.rx_n != 0 => self.rx[usize::from(self.rx_at)],
            IER if div => (self.divisor >> 8) as u8,
            IER => self.ier,
            IIR if efr => self.efr,
            IIR if self.in_sir() => self.events(),
            IIR => self.source() | if self.fifos() { 0xC0 } else { 0 },
            LCR => self.lcr,
            MCR if efr => self.flow_chars[0],
            MCR => self.mcr,
            LSR if efr => self.flow_chars[1],
            LSR => self.lsr(),
            MSR if self.levels_open() => self.tcr,
            MSR if efr => self.flow_chars[2],
            MSR => self.msr(),
            SPR if self.levels_open() => self.tlr,
            SPR if efr => self.flow_chars[3],
            SPR => self.spr,
            MDR1 => self.mdr1,
            SCR => self.scr,
            SSR => u8::from(self.woken) << 1 | u8::from(self.tx_n >= self.depth()),
            off if self.infrared => self.sir.value(off, div),
            _ => 0,
        }
    }

    const fn msr(&self) -> u8 {
        let (cts, dsr) = if self.mcr & LOOPBACK_EN != 0 {
            (self.mcr & MCR_RTS != 0, self.mcr & MCR_DTR != 0)
        } else {
            (!self.cts, !self.dsr)
        };
        (cts as u8) << 4 | (dsr as u8) << 5 | self.changed
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let off = a.off & !3;
        let v = self.value(off);
        match off {
            RHR if self.lcr & DIV_EN == 0 => {
                if self.rx_n != 0 {
                    self.rx_at = (self.rx_at + 1) % FIFO as u8;
                    self.rx_n -= 1;
                    self.sir.byte_read(self.rx_n);
                    Self::moved(&mut self.rx_ask, self.nets.rx_dma, fx);
                }
                self.quiet_from(a.time);
            }
            IIR if self.lcr != LCR_EFR && self.in_sir() => self.sir.told(v),
            IIR if self.lcr != LCR_EFR && v & 0x3F == source::FLOW => self.went_high = false,
            LSR if self.lcr != LCR_EFR => {
                self.overrun = false;
                self.sir.line_read();
            }
            MSR if self.lcr != LCR_EFR && !self.levels_open() => self.changed = 0,
            sir::SFLSR | sir::RESUME if self.infrared => {
                self.sir.was_read(off);
                self.start(a.time);
            }
            _ => return lanes::read(u32::from(v), a),
        }
        self.settle(fx);
        lanes::read(u32::from(v), a)
    }

    /// What a write leaves of `old` in the bits only `EFR`'s `ENHANCED_EN` opens.
    const fn guarded(&self, old: u8, v: u8, bits: u8) -> u8 {
        if self.efr & ENHANCED_EN != 0 {
            v
        } else {
            old & bits | v & !bits
        }
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        if a.off & 3 != 0 {
            return;
        }
        let v = v as u8;
        let div = self.lcr & DIV_EN != 0;
        let efr = self.lcr == LCR_EFR;
        let frame = self.char_ticks();
        match a.off {
            RHR if div => self.divisor = self.divisor & 0xFF00 | u16::from(v),
            RHR => self.send(v, fx),
            IER if div => self.divisor = self.divisor & 0x00FF | u16::from(v) << 8,
            // the infrared's eight bits are open \[C:fw: its driver sets the last ones with no `EFR` before\]
            IER if self.in_sir() => self.ier = v,
            IER => self.ier = self.guarded(self.ier, v, 0xF0),
            IIR if efr => self.efr = v,
            IIR => self.fifo_wr(v, fx),
            LCR => self.lcr = v,
            MCR if efr => self.flow_chars[0] = v,
            MCR => self.mcr = self.guarded(self.mcr, v, 0xE0),
            LSR if efr => self.flow_chars[1] = v,
            MSR if self.levels_open() => self.tcr = v,
            MSR if efr => self.flow_chars[2] = v,
            SPR if self.levels_open() => self.tlr = v,
            SPR if efr => self.flow_chars[3] = v,
            SPR => self.spr = v,
            MDR1 => self.mode_wr(v, fx),
            SCR => {
                self.scr = v;
                self.woken &= v & 1 << 4 != 0;
            }
            OSC_12M_SEL if !div => self.osc_12m = v & 1 != 0,
            off if self.infrared && self.sir.write(off, v, div, self.mdr1) => {}
            _ => fx.count_ro_write(),
        }
        if self.dma() == (false, false) {
            self.withdraw(fx);
        }
        self.frame_moved |= self.char_ticks() != frame;
        self.start(a.time);
        self.settle(fx);
    }

    /// A character to send, lost where the FIFO is full.
    fn send(&mut self, v: u8, fx: &mut Effects) {
        if self.tx_n >= self.depth() || !self.moded() {
            self.n_lost += 1;
            return;
        }
        let at = (usize::from(self.tx_at) + usize::from(self.tx_n)) % FIFO;
        self.tx[at] = v;
        self.tx_n += 1;
        Self::moved(&mut self.tx_ask, self.nets.tx_dma, fx);
    }

    /// `FCR` written: the FIFOs on or off (which empties them), or emptied.
    fn fifo_wr(&mut self, v: u8, fx: &mut Effects) {
        let new = self.guarded(self.fcr, v, 0x30) & !(RX_FIFO_CLEAR | TX_FIFO_CLEAR);
        let switched = (new ^ self.fcr) & FIFO_EN != 0;
        self.fcr = new;
        self.empty(
            switched || v & RX_FIFO_CLEAR != 0,
            switched || v & TX_FIFO_CLEAR != 0,
            fx,
        );
    }

    /// `MDR1` written: another mode empties the FIFOs and stops the shift registers.
    fn mode_wr(&mut self, v: u8, fx: &mut Effects) {
        let old = self.mdr1;
        self.mdr1 = if self.infrared { v & !0x50 } else { v & 7 };
        if (self.mdr1 ^ old) & 7 != 0 {
            self.empty(true, true, fx);
            self.sending = false;
            self.sir.restart();
        }
    }

    fn empty(&mut self, rx: bool, tx: bool, fx: &mut Effects) {
        if rx {
            self.rx_n = 0;
            self.timed_out = false;
            self.stale = Time::NEVER.0;
        }
        if tx {
            self.tx_n = 0;
        }
        if rx || tx {
            self.withdraw(fx);
        }
    }
}

regs! {
    /// The registers, each named for its uses in the order `LCR` gives them.
    pub const REGS: RegTable<Uart> = "OMAP1 UART" {
        0x00 RHR_THR_DLL   L1 off rw(Uart::rd, Uart::wr);
        0x04 IER_DLH       L1 off rw(Uart::rd, Uart::wr);
        0x08 IIR_FCR_EFR   L1 off rw(Uart::rd, Uart::wr);
        0x0C LCR           L1 off rw(Uart::rd, Uart::wr);
        0x10 MCR_XON1      L1 off rw(Uart::rd, Uart::wr);
        0x14 LSR_XON2      L1 off rw(Uart::rd, Uart::wr);
        0x18 MSR_TCR_XOFF1 L1 off rw(Uart::rd, Uart::wr);
        0x1C SPR_TLR_XOFF2 L1 off rw(Uart::rd, Uart::wr);
        0x20 MDR1          L1 off rw(Uart::rd, Uart::wr);
        0x24 MDR2          L1 off rw(Uart::rd, Uart::wr);
        0x28 SFLSR_TXFLL   L1 off rw(Uart::rd, Uart::wr);
        0x2C RESUME_TXFLH  L1 off rw(Uart::rd, Uart::wr);
        0x30 SFREGL_RXFLL  L1 off rw(Uart::rd, Uart::wr);
        0x34 SFREGH_RXFLH  L1 off rw(Uart::rd, Uart::wr);
        0x38 BLR_UASR      L1 off rw(Uart::rd, Uart::wr);
        0x3C ACREG_DIV16   L1 off rw(Uart::rd, Uart::wr);
        0x40 SCR           L1 off rw(Uart::rd, Uart::wr);
        0x44 SSR           L1 off r(Uart::rd);
        0x48 EBLR          L1 off rw(Uart::rd, Uart::wr);
        0x4C OSC_12M_SEL   L1 off w(Uart::wr);
        0x50 MVR           L0 off r(Uart::rd);
    }
}

impl Device for Uart {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.uart`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.uart",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(u32::from(self.value(off)), off, w))
    }

    /// The registers' reset; the pins the board drives keep their levels, the counts go on.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.withdraw(&mut cx.fx);
        *self = Uart {
            infrared: self.infrared,
            clock: self.clock,
            cts: self.cts,
            dsr: self.dsr,
            rts: self.rts,
            irq: self.irq,
            n_tx: self.n_tx,
            n_rx: self.n_rx,
            n_lost: self.n_lost,
            frame_moved: true,
            ..Uart::new(self.nets)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Uart {
    fn next_due(&self) -> Time {
        let end = if self.sending { self.end } else { Time::NEVER.0 };
        Time(end.min(self.stale))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
