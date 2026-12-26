// SPDX-License-Identifier: MPL-2.0

//! The TIKU EDGE die's wiring: what each block's outputs drive, the scheduler's callback ids, and the blocks'
//! configurations. No block names its own line.
//!
//! Interrupt lines: the image names every line by (bank, bit) over 21 banks, nine of the 2G body's CTSI then six for
//! each interrupt controller \[C:fw: the 05.50 image's bank and id tables\]; [`Net`] names the controllers' bits the
//! same way. The 2G body's blocks raise CTSI sources by their own table's ids, as on the UPP \[S: CTSI banks 1–7 match
//! the UPP's in the register tool, and the image's ids count as the UPP's from an offset of six\].
//!
//! Cascades: the two controllers drive the core's two lines, and the CTSI's two outputs enter them as levels at bank 0
//! bit 26 of the IRQ controller and bit 27 of the FIQ controller \[C:fw: the start enables exactly those bits of bank 0
//! on each, and the dispatcher reads the CTSI's banks while the IRQ line is up\]. Which bit carries which output is
//! \[D\]: the only enabled bit in each controller's bank 0 whose interrupt id has no block handler.

use ngfxe_emu_core::{CallbackId, NetId};
use ngfxe_ip_upp::accif::{AccifConfig, AccifNets};
use ngfxe_ip_upp::pll::PllConfig;
use ngfxe_ip_upp::simif::SimifConfig;
use ngfxe_ip_upp::uif::UifConfig;
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig};
use ngfxe_ip_wd2::icv::IcvConfig;

/// What a net names.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Net {
    /// A CTSI source, by its id in the block's table.
    Source(u32),
    /// A bit of the IRQ controller's banks: (bank, bit).
    Icv(u32, u32),
    /// A bit of the FIQ controller's banks: (bank, bit).
    Ficv(u32, u32),
}

const ICV_NETS: u16 = 0x2000;
const FICV_NETS: u16 = 0x3000;

/// The net of bit `bit` of the IRQ controller's bank `bank`.
#[must_use]
pub const fn icv(bank: u16, bit: u16) -> NetId {
    NetId(ICV_NETS + bank * 32 + bit)
}

/// The net of bit `bit` of the FIQ controller's bank `bank`.
#[must_use]
pub const fn ficv(bank: u16, bit: u16) -> NetId {
    NetId(FICV_NETS + bank * 32 + bit)
}

/// What `net` names.
#[must_use]
pub const fn net(net: NetId) -> Net {
    let n = net.0;
    if n >= FICV_NETS {
        Net::Ficv(((n - FICV_NETS) / 32) as u32, ((n - FICV_NETS) % 32) as u32)
    } else if n >= ICV_NETS {
        Net::Icv(((n - ICV_NETS) / 32) as u32, ((n - ICV_NETS) % 32) as u32)
    } else {
        Net::Source(n as u32)
    }
}

/// Where the CTSI's IRQ output enters the IRQ controller: (bank, bit).
pub const CASCADE_IRQ: (u32, u32) = (0, 26);
/// Where the CTSI's FIQ output enters the FIQ controller: (bank, bit).
pub const CASCADE_FIQ: (u32, u32) = (0, 27);

/// The scheduler's callback ids: one per scheduled instance.
pub mod cb {
    use super::CallbackId;

    /// The CBUS master's completion barrier.
    pub const CBUS: CallbackId = CallbackId(0x10);
    /// The power chip's watchdog.
    pub const UEM_WDOG: CallbackId = CallbackId(0x11);
    /// SIMIF's character and kick events.
    pub const SIMIF: CallbackId = CallbackId(0x12);
}

// --- the nets -----------------------------------------------------------------------------------------------------

/// The power chip's interrupt (bank 2 bit 15), as on the UPP \[S\].
pub const UEM_INT: NetId = NetId(0x400);
/// SIMIF's line, as on the UPP \[S\].
pub const SIMIF_FIQ: NetId = NetId(9);
/// The accessory line's engine in PUP (`crate::accline`), as on the UPP \[S; C:run: 05.50 identifies an accessory
/// through it\].
pub const ACCLINE_FIQ: NetId = NetId(11);
/// UIF's keypad line, as on the UPP \[S\].
pub const UIF_KBD: NetId = NetId(0x40D);
/// UIF's codec interface, `HW_AudioInt` (`CTSIIIDR5` bit 5), as on the UPP \[S; C:fw: the A-DSP's handler
/// acknowledges that bit\].
pub const UIF_CODEC: NetId = NetId(0x423);
/// The A-DSP's transfer block's end (`crate::xfer`): `CTSIIIDR5` bit 15 \[C:fw: the transfer task unmasks that bit for
/// the A-DSP (`CTSIADSPIMCR5` ← `0x8000`, port `0x40BB`) and the end handler acknowledges it (`CTSIIIDR5` ← `0x8000`, port
/// `0x4082`)\].
pub const ADSP_XFER_END: NetId = NetId(0x419);
/// UIF's camera port, as on the UPP \[S\]; never raised, as TIKU's camera is on CCP.
pub const UIF_CAM: NetId = NetId(0x40B);
/// ACCIF's five lines, as on the UPP \[S\].
pub const ACCIF_NETS: AccifNets = AccifNets {
    wake: NetId(0x15),
    tx: NetId(0x16),
    rx: NetId(0x17),
    ir_frame_end: NetId(0x0F),
    ir_rx: NetId(0x14),
};
/// MFI's RX FSM's event: `HW_MFIRxFSMInt`, CTSI source `0x433` (`CTSIIIDR6` bit 3), as on the UPP \[S; C:fw: the C-DSP's
/// vector 7 handler (`0x022C0B`) reads `CTSIIIDR6` bits 2–4, as the UPP's does\].
pub const MFI_RX_FSM: NetId = NetId(0x433);
/// MFI's TX FSM's event: `HW_MFITxFSMInt`, source `0x434` (`CTSIIIDR6` bit 2), as on the UPP \[S; C:fw: as above\].
pub const MFI_TX_FSM: NetId = NetId(0x434);
/// MFI's receive request: its own line to the C-DSP's vector 2, as on the UPP \[D: 05.50's C-DSP vector 2 (`0x020BEA`)
/// reads no `IIDR` and writes no mask, as the UPP's MFI handler does\].
pub const MFI_RX_VECTOR: u8 = 2;
/// MFI's transmit request: its own line to the C-DSP's vector 3 \[D: vector 3 (`0x02192C`) likewise\].
pub const MFI_TX_VECTOR: u8 = 3;
/// Where Timer4, the deadline queue, enters the IRQ controller: (bank, bit). The image enables interrupt id `0x47E`
/// with its first deadline and disables it with its last, through the id table \[C:fw\]; the 58 paired with it is a
/// dispatcher priority slot. A level: the counter holds it high from a zero until the count is set again, and the
/// handler never acknowledges it (`ngfxe_ip_wd2::timer`).
pub const TIMER4_LINE: (u32, u32) = (0, 7);
/// Timer4's net, its line ([`TIMER4_LINE`]).
pub const TIMER4: NetId = icv(TIMER4_LINE.0 as u16, TIMER4_LINE.1 as u16);
/// Where Timer0–3 enter the IRQ controller: bank 0 bits 3 to 6, interrupt ids `0x482` down to `0x47F` \[C:fw: the timer
/// table's ids, through the id table; C:run: 05.50's accessory driver goes on at Timer0's\]. Levels, as Timer4's is
/// \[D: a call from the handler may stop the counter, which leaves the request unacknowledged, and the next start enables
/// the source without an acknowledge; a latched request would then come at once\].
pub const TIMER_LINES: [(u32, u32); 4] = [(0, 3), (0, 4), (0, 5), (0, 6)];

/// Timer `k`'s net, 0 to 4.
#[must_use]
pub const fn timer(k: usize) -> Option<NetId> {
    match k {
        0..=3 => Some(icv(TIMER_LINES[k].0 as u16, TIMER_LINES[k].1 as u16)),
        4 => Some(TIMER4),
        _ => None,
    }
}
/// The card port's response end: interrupt id `0x4DD` \[C:fw: the driver's handlers, through the id table\].
pub const MMC_RESPONSE: NetId = icv(3, 8);
/// The card port's data-phase end: id `0x4DF` \[C:fw\].
pub const MMC_DATA: NetId = icv(3, 6);
/// A word of a card's response: id `0x4DC` \[C:fw\].
pub const MMC_WORD: NetId = icv(3, 9);
/// The card's supply enable: GPIO bank 0 line 23 \[C:fw: the driver's pin id `0x45`, through the per-pin table\].
pub const MMC_SUPPLY_LINE: u32 = 23;
/// The DMA request BRAIN's `DRSR` routes for the card port's `DATA`, both ways \[C:fw: row 1 of the SDMA driver's
/// per-request table\].
pub const SDMA_MMC_REQUEST: u32 = 2;
/// The DMA request BRAIN's `DRSR` routes for the display port's FIFO \[C:fw: row 7 of the SDMA driver's per-request
/// table names that FIFO; C:run: 05.50's display driver writes 7 into channel 1's nibble\].
pub const SDMA_DIF_REQUEST: u32 = 7;
/// The accessory block's rings' request, both ways \[C:fw: row 3 of the same table, RBRXR and RBTXR on request 4; C:run: 4 in
/// channel 1's nibble whether infrared sends or receives\].
pub const SDMA_RING_REQUEST: u32 = 4;
/// The third port's receive ring's request \[C:fw: row 10 of the same table, LRBRXR on request 3; C:run: the Bluetooth
/// port's driver writes 3 into channel 0's nibble\].
pub const SDMA_LPORT_REQUEST: u32 = 3;
/// The third port's transmit interrupt: CTSI source `0x0D` (group 1 bit 10) \[C:fw: the firmware's id 0x14 through its
/// table; the Bluetooth port's driver enables and acknowledges it around each chunk\].
pub const LPORT_TX: NetId = NetId(0x0D);
/// Its receive interrupt: source `0x0E` (group 1 bit 9) \[C:fw: id 0x15\].
pub const LPORT_RX: NetId = NetId(0x0E);

/// The USB controller's requests on `DRSR`: its channels to the host from this one up, those from the host from the next one
/// \[C:fw: rows 7 to 9 of the same table, `DATA_DMA` both ways, on requests 0x08 to 0x0A and 0x0B to 0x0D; the USB driver
/// takes row 7 + *n* for its channel *n*\].
pub const SDMA_USB_TO_HOST: u32 = 0x08;
/// See [`SDMA_USB_TO_HOST`].
pub const SDMA_USB_FROM_HOST: u32 = 0x0B;
/// Where the USB controller's line enters the IRQ controller, (bank, bit): id `0x467` \[C:fw: its driver's handler, through
/// the id table\]. A level: the handler clears the block's sources only.
pub const USB_LINE: (u32, u32) = (0, 30);
/// A cable at the connector: id `0x486` \[C:fw: the handler that turns this one off and [`USB_OUT_LINE`] on, then tells the
/// block of the cable\].
pub const USB_IN_LINE: (u32, u32) = (1, 31);
/// No cable there: id `0x487` \[C:fw: the handler that does the reverse\].
pub const USB_OUT_LINE: (u32, u32) = (1, 30);

/// Where the panel's tearing line enters the IRQ controller, (bank, bit): id `0x4BA` \[C:fw: the display driver's
/// handler for it, through the id table\]. A latched edge: its handler acknowledges it.
pub const TEARING_LINE: (u32, u32) = (2, 11);
/// The DMA request for the camera port's FIFO \[C:fw: row 5 of the same table names that FIFO, its request 6; the
/// camera driver starts that row\].
pub const SDMA_CCP_REQUEST: u32 = 6;
/// Where the camera port's line enters the FIQ controller, (bank, bit): id `0x2A` \[C:fw: the camera driver's handler
/// is registered for that id (`0x24EA8`); C:run: the id table in RAM pairs it with that bit\]. A level
/// (`ngfxe_ip_wd2::ccp::Ccp::asserted`): its handler writes the controller no acknowledge.
pub const CCP_LINE: (u32, u32) = (0, 20);

/// SDMA channel `ch`'s line: interrupt id `0x47D` − `ch`, IRQ bank 0 bit 8 + `ch` \[C:fw: the driver's channel id
/// table at `0x73286C`, `0x47D` … `0x476`; ids count down from bank 0's `0x485`, as Timer4's `0x47E` (bit 7) does\].
#[must_use]
pub const fn sdma_line(ch: usize) -> NetId {
    icv(0, 8 + (ch as u16 & 7))
}

/// SDMA channel `ch`'s line as a fast interrupt: id `0x36` − `ch`, the FIQ controller's bank 0 bit 8 + `ch` \[C:fw: the second
/// half of that table, `0x36` … `0x2F`, which the driver takes for a channel started as infrared's are\]. Whether a channel's end
/// reaches both controllers is \[U\]: the driver clears a line only as it stops a channel, so one that had latched the other's
/// would end the next transfer at once.
#[must_use]
pub const fn sdma_fast_line(ch: usize) -> NetId {
    ficv(0, 8 + (ch as u16 & 7))
}

/// PUP's GenIO interrupt lines: line *n* is source `0x418` − *n* (bank 3 bit *n*), as on the UPP \[S\].
pub const GENIO_LINES: [NetId; 8] = [
    NetId(0x418),
    NetId(0x417),
    NetId(0x416),
    NetId(0x415),
    NetId(0x414),
    NetId(0x413),
    NetId(0x412),
    NetId(0x411),
];

// --- the blocks' configurations -----------------------------------------------------------------------------------

/// The IRQ controller: every line latches its rising edge except the levels: the CTSI cascade \[D\], which follows the
/// CTSI's output and falls when its sources are served, the timers' ([`TIMER_LINES`], [`TIMER4_LINE`]) and USB's three
/// ([`USB_LINE`]).
#[must_use]
pub const fn icv_config() -> IcvConfig {
    let mut c = IcvConfig::tiku();
    c.edge[CASCADE_IRQ.0 as usize] &= !(1 << CASCADE_IRQ.1);
    c.edge[TIMER4_LINE.0 as usize] &= !(1 << TIMER4_LINE.1);
    let mut k = 0;
    while k < TIMER_LINES.len() {
        c.edge[TIMER_LINES[k].0 as usize] &= !(1 << TIMER_LINES[k].1);
        k += 1;
    }
    c.edge[USB_LINE.0 as usize] &= !(1 << USB_LINE.1);
    c.edge[USB_IN_LINE.0 as usize] &= !(1 << USB_IN_LINE.1);
    c.edge[USB_OUT_LINE.0 as usize] &= !(1 << USB_OUT_LINE.1);
    c
}

/// The FIQ controller: the same, with the camera port's line a level too ([`CCP_LINE`]).
#[must_use]
pub const fn ficv_config() -> IcvConfig {
    let mut c = IcvConfig::tiku();
    c.edge[CASCADE_FIQ.0 as usize] &= !(1 << CASCADE_FIQ.1);
    c.edge[CCP_LINE.0 as usize] &= !(1 << CCP_LINE.1);
    c
}

/// ACCIF on a board at `machine_hz`.
#[must_use]
pub const fn accif(machine_hz: u64) -> AccifConfig {
    AccifConfig {
        machine_hz,
        uart_hz: machine_hz as u32,
        nets: ACCIF_NETS,
    }
}

/// SIMIF on a board at `machine_hz`, with no card fitted at this rung.
#[must_use]
pub const fn simif(machine_hz: u64) -> SimifConfig {
    SimifConfig {
        machine_hz,
        instant: false,
        card_fitted: false,
        fiq: SIMIF_FIQ,
        cb: cb::SIMIF,
    }
}

/// UIF's CBUS master on a board at `machine_hz`.
#[must_use]
pub const fn cbus(machine_hz: u64, cbus_hz: u32) -> CbusConfig {
    CbusConfig {
        cb: cb::CBUS,
        inst_id: 0,
        bit_ticks: cbus::bit_ticks(machine_hz, cbus_hz),
        form: cbus::CbusForm::Upp,
    }
}

/// UIF on a board at `machine_hz`.
#[must_use]
pub const fn uif(machine_hz: u64, cbus_hz: u32) -> UifConfig {
    UifConfig {
        cbus: cbus(machine_hz, cbus_hz),
        kbd_irq: UIF_KBD,
        cam_irq: UIF_CAM,
    }
}

/// The three PLLs at TIKU's bases, in the UPP's order, with the board's settle time; ACCPLL starts locked, as on the
/// UPP.
#[must_use]
pub const fn plls(settle_ticks: u32) -> [PllConfig; 3] {
    const fn one(name: &'static str, base: u32, settle_ticks: u32, locked_at_reset: bool) -> PllConfig {
        PllConfig {
            name,
            base,
            settle_ticks,
            locked_at_reset,
        }
    }
    [
        one("DSPPLL", 0x0C30_5000, settle_ticks, false),
        one("MCUPLL", 0x0C30_5100, settle_ticks, false),
        one("ACCPLL", 0x0C30_5200, settle_ticks, true),
    ]
}
