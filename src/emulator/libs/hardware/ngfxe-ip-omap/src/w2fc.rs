// SPDX-License-Identifier: MPL-2.0

//! W2FC, TI's USB function controller: a full-speed device with a control endpoint and fifteen others each way, their
//! FIFOs in a memory of its own, three DMA channels each way and its interrupts.
//!
//! On TIKU's die it is at `0x0C3CC000` (`0x100` bytes), on the OMAP1510 at `0xFFFB4000`, its registers four bytes
//! apart, sixteen bits wide. The names and what the registers do are those of TI's guide to the block, SPRU677
//! \[C:doc\]; the offsets are the 6230's driver's \[C:fw: 05.50\], which reaches the same registers in the same order,
//! and the 9500's \[C:fw: 05.22's `EUsbcc.dll`\].
//!
//! It has three interrupt lines: one of the start of frame, one of the other endpoints' packets
//! ([`W2fc::packets_irq`]), one of all the rest ([`W2fc::general_irq`]) \[C:doc: SPRU677 §11.2\].
//! TIKU has the last two on one line ([`W2fc::irq`]).
//!
//! What the driver does \[C:fw\]. At its start it clears the interrupts and enables the one of a changed state. To
//! connect it writes the endpoints' configurations, locks them and turns on the pull-up. Its interrupt routine reads
//! `IRQ_SRC` once and handles each source: a changed state (it reads `DEVSTAT`, then clears), the control endpoint's
//! packets, a SETUP packet (eight bytes through `DATA` with `SETUP_SEL`), the other endpoints' packets and the DMA
//! channels' ends. It fills or reads a FIFO through `DATA` with the endpoint selected in `EP_NUM`, then hands it to
//! the bus with `SET_FIFO_EN`.
//!
//! The core answers some standard requests itself (`control`): the software sees neither the request nor an address.
//!
//! Not modelled: isochronous endpoints and double buffers (an endpoint configured so has one buffer), the start of
//! frame with its interrupt and register, waking the host, the NAK interrupt, the errors of a wire. The use of one
//! is counted ([`W2fc::n_unmodelled`]). The moves of the system DMA take no time of their own.

mod bus;
mod control;
mod dma;
mod endpoint;

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;
use ngfxe_usb::bus::SETUP_LEN;

use control::Control;
pub use dma::CHANNELS;
use dma::{FromHost, ToHost};
use endpoint::{ENDPOINTS, Endpoint, Waiting};

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C3C_C000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0x100;

/// `REV`.
pub const REV: u32 = 0x00;
/// `EP_NUM`: the endpoint whose FIFO and status the software has.
pub const EP_NUM: u32 = 0x04;
/// `DATA`: its FIFO.
pub const DATA: u32 = 0x08;
/// `CTRL`: its orders.
pub const CTRL: u32 = 0x0C;
/// `STAT_FLG`: its status.
pub const STAT_FLG: u32 = 0x10;
/// `RXFSTAT`: the bytes in its FIFO.
pub const RXFSTAT: u32 = 0x14;
/// `SYSCON1`.
pub const SYSCON1: u32 = 0x18;
/// `SYSCON2`: the device's orders.
pub const SYSCON2: u32 = 0x1C;
/// `DEVSTAT`: the device's state.
pub const DEVSTAT: u32 = 0x20;
/// `SOF`.
pub const SOF: u32 = 0x24;
/// `IRQ_EN`.
pub const IRQ_EN: u32 = 0x28;
/// `DMA_IRQ_EN`.
pub const DMA_IRQ_EN: u32 = 0x2C;
/// `IRQ_SRC`: the interrupts; a 1 written clears one.
pub const IRQ_SRC: u32 = 0x30;
/// `EPN_STAT`: the endpoints of the two endpoint interrupts.
pub const EPN_STAT: u32 = 0x34;
/// `DMAN_STAT`: those of the DMA's.
pub const DMAN_STAT: u32 = 0x38;
/// `RXDMA_CFG`: the endpoints of the channels from the host.
pub const RXDMA_CFG: u32 = 0x40;
/// `TXDMA_CFG`: those of the channels to it.
pub const TXDMA_CFG: u32 = 0x44;
/// `DATA_DMA`: the FIFO of the channel whose request is up.
pub const DATA_DMA: u32 = 0x48;
/// `TXDMA0`; the others follow.
pub const TXDMA0: u32 = 0x50;
/// `RXDMA0`; the others follow.
pub const RXDMA0: u32 = 0x60;
/// `EP0`, the control endpoint's configuration; those of the endpoints from the host follow.
pub const EP0: u32 = 0x80;
/// Where those of the endpoints to the host are counted from.
pub const EP_TX: u32 = 0xC0;

/// `EP_NUM`'s bits.
pub mod select {
    /// The endpoint.
    pub const NUMBER: u16 = 0x0F;
    /// It is the one to the host.
    pub const TO_HOST: u16 = 0x10;
    /// The software has its FIFO.
    pub const FIFO: u16 = 0x20;
    /// The software has the SETUP packet.
    pub const SETUP: u16 = 0x40;
}

/// `CTRL`'s bits.
pub mod order {
    /// `RESET_EP`.
    pub const RESET: u16 = 0x01;
    /// `CLR_EP`.
    pub const CLEAR: u16 = 0x02;
    /// `SET_FIFO_EN`: the FIFO is the bus's.
    pub const ENABLE: u16 = 0x04;
    /// `CLR_DATA_TOGGLE`.
    pub const DATA0: u16 = 0x08;
    /// `SET_HALT`.
    pub const HALT: u16 = 0x40;
    /// `CLR_HALT`.
    pub const RELEASE: u16 = 0x80;
}

/// `STAT_FLG`'s bits.
pub mod status {
    /// The FIFO is full.
    pub const FULL: u16 = 0x01;
    /// It is empty.
    pub const EMPTY: u16 = 0x02;
    /// It is the bus's.
    pub const ENABLED: u16 = 0x04;
    /// The last transaction was acknowledged.
    pub const ACK: u16 = 0x08;
    /// It was refused.
    pub const STALL: u16 = 0x20;
    /// The endpoint is halted.
    pub const HALTED: u16 = 0x40;
}

/// `SYSCON1`'s bits.
pub mod system {
    /// The pull-up on D+.
    pub const PULL_UP: u16 = 0x0001;
    /// The device has its own power.
    pub const SELF_POWERED: u16 = 0x0004;
    /// A transaction told NAK is one too.
    pub const NAK: u16 = 0x0010;
    /// The endpoints' configurations stand: the device is ready.
    pub const LOCK: u16 = 0x0100;
    /// All of them.
    pub(super) const ALL: u16 = 0x011F;
    /// Those a reset of the bus leaves.
    pub(super) const STAY: u16 = LOCK | SELF_POWERED | 0x0002;
}

/// `SYSCON2`'s bits.
pub mod device {
    /// `CLR_CFG`: the device is no longer configured.
    pub const UNCONFIGURED: u16 = 0x04;
    /// `DEV_CFG`: it is configured.
    pub const CONFIGURED: u16 = 0x08;
    /// `STALL_CMD`: the control transfer under way is refused.
    pub const STALL: u16 = 0x20;
    /// `RMT_WKP`: the host is to be woken.
    pub const WAKE: u16 = 0x40;
}

/// `DEVSTAT`'s bits.
pub mod state {
    /// The cable's voltage is there.
    pub const ATTACHED: u16 = 0x01;
    /// The bus was reset.
    pub const DEFAULT: u16 = 0x02;
    /// The device has an address.
    pub const ADDRESSED: u16 = 0x04;
    /// It is configured.
    pub const CONFIGURED: u16 = 0x08;
    /// The bus is idle.
    pub const SUSPENDED: u16 = 0x10;
    /// The bus is being reset.
    pub const RESET: u16 = 0x20;
    /// The device may wake the host.
    pub const WAKEUP: u16 = 0x40;
}

/// `IRQ_SRC`'s and `IRQ_EN`'s bits.
pub mod interrupt {
    /// A packet of the control endpoint's to the host has gone. The enable is for all three of the control endpoint.
    pub const EP0_TX: u16 = 0x0001;
    /// One from the host has come.
    pub const EP0_RX: u16 = 0x0002;
    /// A SETUP packet has come.
    pub const SETUP: u16 = 0x0004;
    /// `DEVSTAT` changed.
    pub const STATE: u16 = 0x0008;
    /// A packet of another endpoint's to the host has gone.
    pub const EPN_TX: u16 = 0x0010;
    /// One from the host has come.
    pub const EPN_RX: u16 = 0x0020;
    /// A DMA transfer from the host has ended.
    pub const RX_END: u16 = 0x0100;
    /// Its packets are counted.
    pub const RX_COUNT: u16 = 0x0200;
    /// One to the host has ended.
    pub const TX_DONE: u16 = 0x0400;
}

/// `RXDMAn`'s bits.
pub mod rxdma {
    /// The transfer ends with the count.
    pub const STOP: u16 = 0x8000;
    /// The packets, less one.
    pub const COUNT: u16 = 0x00FF;
}

/// `TXDMAn`'s bits.
pub mod txdma {
    /// The size is in bytes, and the transfer ends with a short packet.
    pub const BYTES: u16 = 0x8000;
    /// The transfer begins.
    pub const START: u16 = 0x4000;
    /// The size.
    pub const SIZE: u16 = 0x03FF;
}

/// The endpoints' configurations.
pub mod config {
    /// The endpoint exists. The control one always does.
    pub const VALID: u16 = 0x8000;
    /// It has two buffers.
    pub const DOUBLE: u16 = 0x4000;
    /// Its size: 8 bytes, twice, four times or eight times that.
    pub const SIZE_SHIFT: u32 = 12;
    /// It is an isochronous one.
    pub const ISOCHRONOUS: u16 = 0x0800;
}

/// What `REV` reads: the guide names 0.1, 0.2 and 2.1 as examples; no driver read looks at it \[S\].
pub const REVISION: u32 = 0x21;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`tiku.w2fc` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("w2fc", STATE_VERSION);

/// The controller. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct W2fc {
    /// The cable's voltage is at the connector. The die shows it to the block, or something else in its place
    /// ([`W2fc::set_attached`]).
    #[state]
    pub cable: bool,
    /// The board lets the pull-up reach D+.
    #[state]
    line: bool,
    /// The device's address.
    #[state]
    address: u8,
    /// `EP_NUM`.
    #[state]
    selected: u16,
    /// `SYSCON1`.
    #[state]
    system: u16,
    /// `IRQ_EN`.
    #[state]
    enable: u16,
    /// `DMA_IRQ_EN`.
    #[state]
    dma_enable: u16,
    /// `IRQ_SRC`'s bits of the control endpoint and the state.
    #[state]
    events: u16,
    /// `DEVSTAT` as the software reads it.
    #[state]
    shown: u16,
    /// The device's state: `DEVSTAT` shows it once the software has cleared the interrupt of the change before.
    #[state]
    state: u16,
    /// The endpoints whose packets have come.
    #[state]
    came: Waiting,
    /// Those whose packets have gone.
    #[state]
    went: Waiting,
    /// Those whose DMA transfers from the host have ended.
    #[state]
    ended: Waiting,
    /// Those whose DMA packets are counted.
    #[state]
    counted: Waiting,
    /// Those whose DMA transfers to the host have ended.
    #[state]
    done: Waiting,
    /// The endpoints whose last DMA packet had an odd number of bytes, a bit each.
    #[state]
    odd: u16,
    /// The DMA channels from the host.
    #[state]
    rxdma: [FromHost; CHANNELS],
    /// Those to it.
    #[state]
    txdma: [ToHost; CHANNELS],
    /// The control transfer.
    #[state]
    control: Control,
    /// The SETUP packet for the software.
    #[state]
    setup: [u8; SETUP_LEN],
    /// The bytes of it the software has read.
    #[state]
    setup_at: u8,
    /// The endpoints from the host.
    #[state]
    out: [Endpoint; ENDPOINTS],
    /// Those to it.
    #[state]
    inn: [Endpoint; ENDPOINTS],
    /// Packets taken from the host.
    #[state]
    pub n_in: u64,
    /// Packets sent to it.
    #[state]
    pub n_out: u64,
    /// Uses of what has no model.
    #[state]
    pub n_unmodelled: u64,
}

impl Default for W2fc {
    fn default() -> Self {
        W2fc::new()
    }
}

impl W2fc {
    /// The block at its reset, with no cable.
    #[must_use]
    pub const fn new() -> W2fc {
        W2fc {
            cable: false,
            line: true,
            address: 0,
            selected: 0,
            system: 0,
            enable: 0,
            dma_enable: 0,
            events: 0,
            shown: 0,
            state: 0,
            came: Waiting::NONE,
            went: Waiting::NONE,
            ended: Waiting::NONE,
            counted: Waiting::NONE,
            done: Waiting::NONE,
            odd: 0,
            rxdma: [FromHost::NEW; CHANNELS],
            txdma: [ToHost::NEW; CHANNELS],
            control: Control::NONE,
            setup: [0; SETUP_LEN],
            setup_at: 0,
            out: [Endpoint::NEW; ENDPOINTS],
            inn: [Endpoint::NEW; ENDPOINTS],
            n_in: 0,
            n_out: 0,
            n_unmodelled: 0,
        }
    }

    /// The die's reset: the registers, but neither the board's line, nor the cable, nor the counts.
    pub const fn reset_state(&mut self) {
        let was = W2fc::new();
        let attached = self.state & state::ATTACHED;
        let (cable, line) = (self.cable, self.line);
        let (n_in, n_out, n_unmodelled) = (self.n_in, self.n_out, self.n_unmodelled);
        *self = was;
        self.cable = cable;
        self.line = line;
        self.state = attached;
        self.shown = attached;
        self.n_in = n_in;
        self.n_out = n_out;
        self.n_unmodelled = n_unmodelled;
    }

    /// The cable's voltage, as the die is told of it.
    pub const fn set_attached(&mut self, attached: bool) {
        if attached == (self.state & state::ATTACHED != 0) {
            return;
        }
        if attached {
            self.become_state(self.state | state::ATTACHED);
        } else {
            self.address = 0;
            self.control = Control::NONE;
            self.become_state(0);
        }
    }

    /// Whether the board lets the pull-up reach D+.
    pub const fn set_line(&mut self, on: bool) {
        self.line = on;
    }

    /// The two interrupt lines as one, where a die has them so.
    #[must_use]
    pub fn irq(&self) -> bool {
        self.general_irq() || self.packets_irq()
    }

    /// The interrupt line of the endpoints other than the control one, a level: an enabled interrupt waits.
    #[must_use]
    pub const fn packets_irq(&self) -> bool {
        self.sources() & self.enable & (interrupt::EPN_TX | interrupt::EPN_RX) != 0
    }

    /// The general interrupt line, a level: the device's state, the control endpoint and the DMA.
    #[must_use]
    pub fn general_irq(&self) -> bool {
        const EP0: u16 = interrupt::EP0_TX | interrupt::EP0_RX | interrupt::SETUP;
        let mask = self.enable & interrupt::STATE | if self.enable & interrupt::EP0_TX != 0 { EP0 } else { 0 };
        self.sources() & mask != 0
            || self.dma_line(self.ended, self.channel_from(self.ended.shown), 0)
            || self.dma_line(self.counted, self.channel_from(self.counted.shown), 1)
            || self.dma_line(self.done, self.channel_to(self.done.shown), 2)
    }

    /// Whether the interrupt of `kind` (its bit of a channel's four) that the software is shown is enabled. One of an
    /// endpoint that has lost its channel is not.
    const fn dma_line(&self, w: Waiting, ch: Option<usize>, kind: usize) -> bool {
        match ch {
            Some(ch) if w.shown != 0 => self.dma_enable & (1 << (4 * ch + kind)) != 0,
            _ => false,
        }
    }

    /// `IRQ_SRC`.
    const fn sources(&self) -> u16 {
        const fn bit(w: Waiting, b: u16) -> u16 {
            if w.shown == 0 { 0 } else { b }
        }
        self.events
            | bit(self.went, interrupt::EPN_TX)
            | bit(self.came, interrupt::EPN_RX)
            | bit(self.ended, interrupt::RX_END)
            | bit(self.counted, interrupt::RX_COUNT)
            | bit(self.done, interrupt::TX_DONE)
    }

    /// The device's state is `v`: the interrupt of a change, and `DEVSTAT` with it unless the software has one of
    /// those to clear.
    const fn become_state(&mut self, v: u16) {
        if v == self.state {
            return;
        }
        self.state = v;
        if self.enable & self.events & interrupt::STATE == 0 {
            self.shown = v;
        }
        self.events |= interrupt::STATE;
    }

    /// `IRQ_SRC` written.
    const fn clear(&mut self, v: u16) {
        // the SETUP packet's goes when the software has the packet
        self.events &= !(v & (interrupt::EP0_TX | interrupt::EP0_RX | interrupt::STATE));
        if v & interrupt::STATE != 0 && self.shown != self.state {
            // the change kept back shows now, and has its own interrupt [D]
            self.shown = self.state;
            self.events |= interrupt::STATE;
        }
        if v & interrupt::EPN_TX != 0 {
            self.went.clear();
        }
        if v & interrupt::EPN_RX != 0 {
            self.came.clear();
        }
        if v & interrupt::RX_END != 0 {
            self.ended.clear();
        }
        if v & interrupt::RX_COUNT != 0 {
            self.counted.clear();
        }
        if v & interrupt::TX_DONE != 0 {
            self.done.clear();
        }
    }

    /// The endpoint `EP_NUM` names.
    fn endpoint(&mut self) -> &mut Endpoint {
        let n = usize::from(self.selected & select::NUMBER);
        if self.selected & select::TO_HOST != 0 {
            &mut self.inn[n]
        } else {
            &mut self.out[n]
        }
    }

    /// The endpoint whose FIFO the software has, if it has one.
    fn held(&self) -> Option<&Endpoint> {
        let n = usize::from(self.selected & select::NUMBER);
        match self.selected & (select::FIFO | select::TO_HOST) {
            select::FIFO => Some(&self.out[n]),
            0 | select::TO_HOST => None,
            _ => Some(&self.inn[n]),
        }
    }

    /// `EP_NUM` written: an endpoint the software lets go forgets its last transaction, the SETUP packet's interrupt
    /// goes when the software takes the packet \[C:doc: 12.2, 16.1\].
    fn select(&mut self, v: u16) {
        if self.selected & select::FIFO != 0 && self.selected != v {
            self.endpoint().went = 0;
        }
        self.selected = v & (select::NUMBER | select::TO_HOST | select::FIFO | select::SETUP);
        if v & select::SETUP != 0 {
            self.events &= !interrupt::SETUP;
            self.setup_at = 0;
        }
    }

    /// The byte `ahead` bytes on that a read of `DATA` gives.
    fn next(&self, ahead: usize) -> u8 {
        if self.selected & select::SETUP != 0 {
            return self.setup.get(usize::from(self.setup_at) + ahead).copied().unwrap_or(0);
        }
        match self.held() {
            Some(e) if self.selected & select::TO_HOST == 0 && ahead < e.held() => e.fifo[usize::from(e.at) + ahead],
            _ => 0,
        }
    }

    /// `CTRL` written.
    fn order(&mut self, v: u16) {
        let control = self.selected & select::NUMBER == 0;
        let from_host = self.selected & select::TO_HOST == 0;
        let e = self.endpoint();
        if v & order::RESET != 0 && !control {
            e.reset();
        }
        if v & order::CLEAR != 0 {
            e.clear();
        }
        if v & order::DATA0 != 0 {
            e.data1 = false;
        }
        if v & order::HALT != 0 {
            e.halted = true;
        }
        if v & order::RELEASE != 0 {
            e.halted = false;
        }
        if v & order::ENABLE != 0 {
            if from_host {
                // what the software left unread is gone
                e.empty();
            }
            e.enabled = true;
        }
        self.let_go();
    }

    /// `SYSCON2` written.
    const fn device(&mut self, v: u16) {
        if v & device::CONFIGURED != 0 && self.state & state::ADDRESSED != 0 {
            self.become_state(self.state | state::CONFIGURED);
        }
        if v & device::UNCONFIGURED != 0 {
            self.become_state(self.state & !state::CONFIGURED);
        }
        if v & device::STALL != 0 && self.control.under_way {
            self.control.refused = true;
        }
        if v & device::WAKE != 0 {
            self.n_unmodelled += 1;
        }
    }

    /// An endpoint's configuration written, as the software may until it locks them.
    fn configure(&mut self, off: u32, v: u16) {
        if self.system & system::LOCK != 0 {
            return;
        }
        let n = ((off >> 2) & 0xF) as usize;
        if n != 0 && v & config::VALID != 0 && v & (config::DOUBLE | config::ISOCHRONOUS) != 0 {
            self.n_unmodelled += 1;
        }
        if n == 0 || off < EP_TX {
            self.out[n].config = v;
        }
        if n == 0 || off >= EP_TX {
            self.inn[n].config = v;
        }
    }

    /// Register `off` as it reads, with nothing moved.
    fn value(&self, off: u32, width: Width) -> u16 {
        let ch = ((off >> 2) & 3) as usize;
        match off & !3 {
            REV => REVISION as u16,
            EP_NUM => self.selected,
            DATA if width == Width::W8 => u16::from(self.next(0)),
            DATA => u16::from_le_bytes([self.next(0), self.next(1)]),
            STAT_FLG => self.held().map_or(0, Endpoint::status),
            RXFSTAT => match self.held() {
                Some(e) if self.selected & select::TO_HOST == 0 => e.held() as u16,
                _ => 0,
            },
            SYSCON1 => self.system,
            DEVSTAT => self.shown,
            IRQ_EN => self.enable,
            DMA_IRQ_EN => self.dma_enable,
            IRQ_SRC => self.sources(),
            EPN_STAT => u16::from(self.came.shown) << 8 | u16::from(self.went.shown),
            DMAN_STAT => {
                let n = self.ended.shown;
                let odd = n != 0 && self.odd & (1 << n) != 0;
                let from = if n == 0 { self.counted.shown } else { n };
                u16::from(odd) << 12 | u16::from(from) << 8 | u16::from(self.done.shown)
            }
            RXDMA_CFG => self.rxdma.iter().rev().fold(0, |v, c| v << 4 | u16::from(c.endpoint)),
            TXDMA_CFG => self.txdma.iter().rev().fold(0, |v, c| v << 4 | u16::from(c.endpoint)),
            TXDMA0..RXDMA0 => self.txdma.get(ch).map_or(0, ToHost::read),
            RXDMA0..EP0 => self.rxdma.get(ch).map_or(0, FromHost::read),
            EP0..EP_TX => self.out[((off >> 2) & 0xF) as usize].config,
            EP_TX..SIZE => self.inn[((off >> 2) & 0xF) as usize].config,
            _ => 0,
        }
    }

    fn reg_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let v = self.value(a.off, a.width);
        match a.off & !3 {
            DATA => {
                let n = if a.width == Width::W8 { 1 } else { 2 };
                if self.selected & select::SETUP != 0 {
                    self.setup_at = (self.setup_at + n).min(SETUP_LEN as u8);
                } else if self.selected & (select::FIFO | select::TO_HOST) == select::FIFO {
                    let e = self.endpoint();
                    e.at = (e.at + n).min(e.len);
                }
            }
            // the system DMA has the channels' FIFOs by their requests
            DATA_DMA | SOF => self.n_unmodelled += 1,
            _ => {}
        }
        u32::from(v)
    }

    fn reg_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let (off, bytes, v) = (a.off & !3, v.to_le_bytes(), v as u16);
        let ch = ((off >> 2) & 3) as usize;
        match off {
            EP_NUM => self.select(v),
            DATA => {
                if self.selected & (select::FIFO | select::TO_HOST) == select::FIFO | select::TO_HOST {
                    let n = if a.width == Width::W8 { 1 } else { 2 };
                    for b in &bytes[..n] {
                        self.endpoint().push(*b);
                    }
                }
            }
            CTRL => self.order(v),
            SYSCON1 => {
                self.n_unmodelled += u64::from(v & system::NAK != 0);
                self.system = v & system::ALL;
            }
            SYSCON2 => self.device(v),
            IRQ_EN => self.enable = v,
            DMA_IRQ_EN => self.dma_enable = v,
            IRQ_SRC => self.clear(v),
            RXDMA_CFG => self.assign_from(v),
            TXDMA_CFG => self.assign_to(v),
            TXDMA0..RXDMA0 => self.begin(ch, v),
            RXDMA0..EP0 => self.rxdma[ch].write(v),
            EP0..SIZE => self.configure(off, v),
            _ => self.n_unmodelled += 1,
        }
    }
}

regs! {
    /// W2FC's table, in the guide's names.
    pub const REGS: RegTable<W2fc> = "W2FC" {
        0x00 REV        L1 off r(W2fc::reg_rd);
        0x04 EP_NUM     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x08 DATA       L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x0C CTRL       L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x10 STAT_FLG   L1 off r(W2fc::reg_rd);
        0x14 RXFSTAT    L1 off r(W2fc::reg_rd);
        0x18 SYSCON1    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x1C SYSCON2    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x20 DEVSTAT    L1 off r(W2fc::reg_rd);
        0x24 SOF        L0 off r(W2fc::reg_rd);
        0x28 IRQ_EN     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x2C DMA_IRQ_EN L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x30 IRQ_SRC    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x34 EPN_STAT   L1 off r(W2fc::reg_rd);
        0x38 DMAN_STAT  L1 off r(W2fc::reg_rd);
        0x40 RXDMA_CFG  L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x44 TXDMA_CFG  L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x48 DATA_DMA   L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x50 TXDMA0     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x54 TXDMA1     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x58 TXDMA2     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x60 RXDMA0     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x64 RXDMA1     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x68 RXDMA2     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x80 EP0        L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x84 EP1_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x88 EP2_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x8C EP3_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x90 EP4_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x94 EP5_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x98 EP6_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0x9C EP7_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xA0 EP8_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xA4 EP9_RX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xA8 EP10_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xAC EP11_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xB0 EP12_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xB4 EP13_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xB8 EP14_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xBC EP15_RX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xC4 EP1_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xC8 EP2_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xCC EP3_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xD0 EP4_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xD4 EP5_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xD8 EP6_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xDC EP7_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xE0 EP8_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xE4 EP9_TX     L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xE8 EP10_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xEC EP11_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xF0 EP12_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xF4 EP13_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xF8 EP14_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
        0xFC EP15_TX    L1 off rw(W2fc::reg_rd, W2fc::reg_wr);
    }
}

impl Device for W2fc {
    const FIDELITY: Fidelity = Fidelity {
        device: "w2fc",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, width: Width) -> Option<u32> {
        Some(u32::from(self.value(off, width)))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
