// SPDX-License-Identifier: MPL-2.0

//! The node's wiring: the scheduler's callbacks, the models' lines, the clocks the models count by. Each timer's line
//! enters both interrupt controllers at its source's bit; the 2G body's blocks raise the CTSI's sources by the UPP's
//! ids, which this die keeps at the same offsets \[D\]; the CTSI's two outputs enter both controllers as levels at the
//! sources the kernel names for them ([`CASCADE_IRQ`], [`CASCADE_FIQ`]) ([`Net`], [`crate::devs`]).

use ngfxe_emu_core::{CallbackId, NetId};
use ngfxe_ip_upp::accif::{AccifConfig, AccifNets, IrServed};
use ngfxe_ip_upp::ctsi::{self, CtsiConfig};
use ngfxe_ip_upp::pll::PllConfig;
use ngfxe_ip_upp::pup::MbusNets;
use ngfxe_ip_upp::simif::SimifConfig;
use ngfxe_ip_upp::uif::UifConfig;
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig, CbusForm};
use ngfxe_ip_wd2::sysicv;
use ngfxe_ip_wd2::systimer::{self, SysTimerConfig, TIMERS};
use ngfxe_part_trace::OsmoConfig;
use ngfxe_part_trace::osmo::TextForm;

/// What a net names.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Net {
    /// A source of the interrupt controllers, by its bank and bit: the same on both sides
    /// ([`ngfxe_ip_wd2::sysicv`]).
    Source(u32, u32),
    /// A source of the 2G body's CTSI, by its id in the block's table (`ngfxe_ip_upp::ctsi`).
    Ctsi(u32),
    /// Nothing the node models: the line goes nowhere.
    Unmodelled,
}

/// The first of the controllers' nets: source 0.
const SOURCE_NETS: u16 = 0x2000;

/// The net of source `n` of the interrupt controllers: bank `n / 32`, bit `n mod 32` \[C:fw: the kernel's dispatchers
/// number a bank's sources from `32 · bank`\].
#[must_use]
pub const fn source(n: u16) -> NetId {
    NetId(SOURCE_NETS + n)
}

/// What `net` names: a controller's source, or a CTSI source by its id (its FIQ ids from 0, its IRQ ids from
/// `0x400`, the nets the 2G body's blocks raise as on the UPP).
#[must_use]
pub const fn net(net: NetId) -> Net {
    let n = net.0;
    if n >= SOURCE_NETS && n < SOURCE_NETS + sysicv::SOURCES as u16 {
        Net::Source(((n - SOURCE_NETS) / 32) as u32, ((n - SOURCE_NETS) % 32) as u32)
    } else if (n as u32) < ctsi::SOURCES_LO || (n as u32 >= ctsi::IRQ_ID_OFFSET && (n as u32) < ctsi::IRQ_AMOUNT) {
        Net::Ctsi(n as u32)
    } else {
        Net::Unmodelled
    }
}

/// The interrupt controllers' source the CTSI's IRQ output drives, a level \[C:fw: the kernel's name table at
/// `0x5031AF88`, its vectors' handler slots falling by 8 a source from `IrqTimer0`'s `0x80000864`: `IrqCTSI_IRQ`'s
/// `0x8000079C` is source 25, `IrqCTSI_FIQ`'s `0x80000794` 26; `cbus.dll`, `ekeyb.dll`, `eusbcc.dll` and the Bluetooth
/// driver bind `IrqCTSI_IRQ`, the Bluetooth driver `FiqCTSI_FIQ`\]. It enters both controllers; each side's enables
/// decide.
pub const CASCADE_IRQ: u16 = 25;
/// The source the CTSI's FIQ output drives.
pub const CASCADE_FIQ: u16 = 26;

/// Timer `n`'s line: source `n`, bank 0 bit `n` \[C:fw: the kernel's names `IrqTimer0` to `IrqTimer5` and `FiqTimer0` to
/// `FiqTimer5` first; the boot's Timer0 at the IRQ controller's bank 0 bit 0 (`0x3A38`), the kernel's Timer4 at bit 4
/// (its dispatcher's special case for `SOURCE` 5), the media driver's Timer3 at the FIQ controller's bit 3\]. A level,
/// its request following the timer's `STATE` \[D: `ngfxe-ip-wd2`'s `systimer`\].
#[must_use]
pub const fn timer_net(n: usize) -> NetId {
    source(n as u16)
}

/// The DMA request select's value ([`ngfxe_ip_wd2::sysctl::SysCtl::dma_request`]) of a channel whose transfer feeds
/// the display port's FIFO \[C:fw: the kernel's tables by request on 4.0421.4: its destinations (`0x50340158`) give
/// request 4 the FIFO, `0x10121208` in the DMA's view, and its select values for a transfer from memory (`0x5034017C`)
/// give request 4 the value 7; C:run: `lcd.ldd`'s channel object (`0x8030F404`) holds channel 1 and request 4\]. The
/// same value as TIKU's, in another register (TIKU's `DRSR`).
pub const SDMA_DIF_REQUEST: u32 = 7;

/// The DMA request select's value of a channel that moves a block of the memory card's, either way \[C:fw: the card
/// driver opens its channel for the kernel's request 5 (`0x503FBD60`), whose select values are 2 both ways
/// (`0x5034017C`, `0x503401A0`) and whose port is the card port's `DATA`, `0x10120624` in the DMA's view (`0x50340134`,
/// `0x50340158`)\]. The same value as TIKU's.
pub const SDMA_MMC_REQUEST: u32 = 2;

/// The card port's source while no command runs, `IrqMMCCmdIdle` \[C:fw: the card driver binds it by name; the kernel's
/// table of names (`0x50341B30`) gives it source 23\].
pub const MMC_COMMAND_IDLE: u16 = 23;
/// Its source while no data runs, `IrqMMCDataIdle` \[C:fw: the same, source 21\].
pub const MMC_DATA_IDLE: u16 = 21;
/// Its source while a word of a response waits to be read, `IrqMMCCmdRdy` \[C:fw: the same, source 24\].
pub const MMC_WORD: u16 = 24;
/// The memory card's supply: GPIO 1 \[C:fw: the card driver's power on writes 2 to the GPIO bank's set register
/// (`0x0C120C0C`) and its power off 6 to its clear register (`0x503FBE5C`)\].
pub const MMC_SUPPLY_LINE: u32 = 1;

/// The DMA request select's value of a channel that takes the camera port's pictures \[C:fw: the camera driver opens
/// its channel for the kernel's request 3 (`camxpdd.pdd`), whose select value for a transfer to memory is 6
/// (`0x503401A0`) and whose port is the camera port's `FIFODATAR`, `0x1012102C` in the DMA's view\]. The same value as
/// TIKU's.
pub const SDMA_CCP_REQUEST: u32 = 6;

/// The camera port's source, `IrqCCPStatus` \[C:fw: the camera driver binds it by name, the only line it binds; the
/// kernel's table of names (`0x50341B30`) gives it source 86\]. A level (`ngfxe_ip_wd2::ccp::Ccp::asserted`): the
/// driver's handler writes the controller no acknowledge.
pub const CCP_STATUS: u16 = 86;

/// DMA channel `ch`'s completion: source 6 + `ch` of the interrupt controllers, `IrqDmaChannel0` to `7` (and the FIQ
/// side's `FiqDmaChannel0` to `7`) \[C:fw: the kernel's channel open (`0x50323778`) binds the channel's name pair (its
/// table at `0x80000510`, eight bytes a channel, naming `IrqDmaChannel<n>`); its IRQ name table (`0x5031AF88`) gives
/// those names the vectors' slots `0x80000834` down to `0x800007FC`, sources 6 to 13 by the fall of 8 a source from
/// `IrqTimer0`'s; C:run: `lcd.ldd`'s channel 1 holds interrupt id 100, IRQ source 7 (`93 + 7`), which the kernel's
/// enable writes to bank 0's `ENABLE` as bit 7\]. A level, as every line of the controllers is: it rises as the
/// transfer ends and falls at the channel's next `COMMAND` store \[S: the kernel's handler (`0x503236BC`) acknowledges
/// nothing in the controller, and its first store to the channel is `COMMAND` ← 0\].
#[must_use]
pub const fn sdma_line(ch: usize) -> NetId {
    source(6 + (ch as u16 & 7))
}

/// The timers on a master base of `master_hz`: their clocks, Timer0 to Timer4 driven from the MCU rate, each one's line.
#[must_use]
pub const fn timers(master_hz: u64, mcu_hz: u64) -> Option<SysTimerConfig> {
    let (Some(clock), Some(sleep)) = (
        systimer::clock_on(master_hz, mcu_hz),
        systimer::sleep_clock_on(master_hz),
    ) else {
        return None;
    };
    let mut irq = [None; TIMERS];
    let mut n = 0;
    while n < TIMERS {
        irq[n] = Some(timer_net(n));
        n += 1;
    }
    Some(SysTimerConfig { clock, sleep, irq })
}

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

/// The power chip's interrupt line: CTSI source `0x400` on the UPP's 2G body.
pub const UEM_INT: NetId = NetId(0x400);
/// PUP lines 0–7 to the CTSI's group 3 bits 0–7 \[D: the UPP's order, as in `ngfxe_ip_upp::pup`. The 5.53.0
/// keyboard driver uses the group's mask and pending registers at +0x14 and +0x16 \[C:fw\]\].
pub const GENIO_LINES: [NetId; ngfxe_ip_upp::pup::LINES] = [
    NetId(0x418),
    NetId(0x417),
    NetId(0x416),
    NetId(0x415),
    NetId(0x414),
    NetId(0x413),
    NetId(0x412),
    NetId(0x411),
];
/// UIF's keyboard line: CTSI source `0x40D`.
pub const UIF_KBD: NetId = NetId(0x40D);
/// UIF's camera line: CTSI source `0x40B`.
pub const UIF_CAM: NetId = NetId(0x40B);
/// UIF's codec interface's frame: the UPP's `HW_AudioInt`, CTSI source `0x423` (group 4 bit 5), the DSP's vector 4
/// \[C:fw: the handler (`0x019EAC` on 4.0421.4) acknowledges the bit\] ([`crate::codec`]).
pub const UIF_CODEC: NetId = NetId(0x423);
/// MFI's RX FSM's event: the UPP's `HW_MFIRxFSMInt`, CTSI source `0x433` (group 5 bit 3) \[C:fw: the DSP program's
/// vector 7 handler (`0x01A2C0` on 4.0421.4) serves the bit, reading the event's id in `MFIFSMIIDR` bits 7–4
/// (`0x01A45A`)\]. The ids are the UPP's; the 7610's software numbers these two sources one lower, `0x432` and `0x433`
/// \[C:fw: its table of sources\] (known-limitations row `ngfxe-node-wd2::ctsi`).
pub const MFI_RX_FSM: NetId = NetId(0x433);
/// MFI's TX FSM's event: the UPP's `HW_MFITxFSMInt`, source `0x434` (group 5 bit 2) \[C:fw: the same handler, the id in
/// `MFIFSMIIDR` bits 3–0 (`0x01A503`)\].
pub const MFI_TX_FSM: NetId = NetId(0x434);
/// The end of a transfer of the DSP's own DMA: the UPP's `HW_DSPDMAInt`, source `0x424` (group 4 bit 4), the DSP's
/// vector 6 \[C:fw: the handler (`0x01AB3C` on 4.0421.4, `0x01B068` on 5.53.0) reads the DMA's done bits\]
/// ([`crate::devs::DspSide::dma`]).
pub const LEAD3_DMA: NetId = NetId(0x424);
/// SIMIF's line: the CTSI's FIQ source 9 (group 0 bit 2), as on the UPP and TIKU \[C:fw: the cellular software's SIM
/// driver masks and unmasks its source 8, which its table holds at that bit; the table begins at the UPP's source 1,
/// so its numbers are one lower\].
pub const SIMIF_FIQ: NetId = NetId(9);

/// PUP's MBUS USART (`ngfxe_ip_upp::pup::mbus`), at the UPP's sources: its interrupt is the CTSI's source 11 (group 0
/// bit 0), its bus-idle interrupt `0x40A` (group 2 bit 5) \[C:fw: 4.0421.4's driver lets the first through as it turns
/// the USART on (`0x529987DC`); it acknowledges and lets through the second where a frame waits (`0x5299888C`) and masks
/// it once the frame is out (`0x529988B0`)\]. While a frame waits for the idle bus the cellular software allows no sleep
/// (`0x528B0C70`) \[C:fw\].
///
/// The bus with no cable on it: the die's two lines end at the UEM, whose one pad for both goes to the flash interface's
/// test pads and a protection diode, and to nothing else, on the 7610 and on the 6600 \[C: the 7610's level 3/4 service
/// manual ("a two-wire RX and TX interface between UPP_WD2 and UEME", one wire beyond it) and its schematics 5.0; the
/// 6600's schematics 4.0\]. So the phone hears its own bytes and nothing answers them.
pub const MBUS: MbusNets = MbusNets {
    usart: NetId(11),
    idle: NetId(0x40A),
};

/// The CTSI on a board at `machine_hz`: the 32,768 Hz timer input and the UPP's defaults (MTPLR's reset value, the call
/// timer's 13 MHz) \[S: the UPP node's and TIKU's; this die's are unread\].
#[must_use]
pub const fn ctsi(machine_hz: u64) -> CtsiConfig {
    CtsiConfig::machine(machine_hz)
}

/// ACCIF's five lines: the CTSI's FIQ sources the UPP's and TIKU's wire. The cellular software's transmit and receive
/// handlers are on its sources `0x15` and `0x16`, one lower as at [`SIMIF_FIQ`] \[C:fw\]; the other three are the
/// UPP's, as this die keeps the 2G body's blocks at the UPP's offsets \[S\].
pub const ACCIF_NETS: AccifNets = AccifNets {
    wake: NetId(0x15),
    tx: NetId(0x16),
    rx: NetId(0x17),
    ir_frame_end: NetId(0x0F),
    ir_rx: NetId(0x14),
};

/// The infrared ring's further lines, on a board with infrared (`crate::infrared`) \[C:fw: the NHL-10's `euart1.pdd`,
/// 5.53.0, whose FIQ handler (`0x503E61C4`) reads the CTSI's group 1 and serves five bits of it: 3 and 8 (`0x14` and
/// `0x0F`, [`ACCIF_NETS`]'s) empty the receive ring, 5 (`0x12`) starts its 20 ms timer, 4 (`0x13`) refills the
/// transmit ring\].
pub const IR_SERVED: IrServed = IrServed {
    tx: NetId(0x13),
    heard: NetId(0x12),
};

/// The accessory block's third port's transmit interrupt, the Bluetooth chip's: CTSI source `0x0D` (group 1 bit 10), as
/// on TIKU \[C:fw: 7.0642.0's `BC02_UART1.pdd` acknowledges `0x400` in the group's pending register before it writes the
/// next bytes (`0x503EBF64`)\].
pub const LPORT_TX: NetId = NetId(0x0D);
/// Its receive interrupt, of its rings and of its words alike: source `0x0E` (group 1 bit 9) \[C:fw: the same driver,
/// `0x200` (`0x503EBD04`); the 6600's DSP program, `0x01A83F`\].
pub const LPORT_RX: NetId = NetId(0x0E);

/// ACCIF on a board at `machine_hz`: its UART clocked by the machine clock, as on the UPP \[S\].
#[must_use]
pub const fn accif(machine_hz: u64) -> AccifConfig {
    AccifConfig {
        machine_hz,
        uart_hz: machine_hz as u32,
        nets: ACCIF_NETS,
    }
}

/// The CBUS clock \[S: the UPP node's and TIKU's\].
pub const CBUS_HZ: u32 = 1_000_000;

/// The PLL's settle time, node ticks \[S: the UPP node's and TIKU's\].
pub const PLL_SETTLE_TICKS: u32 = 64;

/// MCUPLL at this die's base \[C:fw\], not locked at reset (the boot code waits for its lock).
pub const MCUPLL: PllConfig = PllConfig {
    name: "MCUPLL",
    base: 0x0C14_9000,
    settle_ticks: PLL_SETTLE_TICKS,
    locked_at_reset: false,
};

/// DSPPLL at this die's base, not locked at reset: the cellular software's PLL routine programs it and waits for its
/// lock \[C:fw: 4.0421.4's routine at `0x52996ED0` takes MCUPLL's, DSPPLL's or ACCPLL's base (`0x58149000`,
/// `0x58148000`, `0x5814A000`) and through `0x52A5ED44` writes `PLLCR` `0x2000`, then the value, and polls bit 0; it is
/// called for MCUPLL (`0x528AFE66`) and DSPPLL (`0x528AFF58`)\].
pub const DSPPLL: PllConfig = PllConfig {
    name: "DSPPLL",
    base: 0x0C14_8000,
    settle_ticks: PLL_SETTLE_TICKS,
    locked_at_reset: false,
};

/// ACCPLL at this die's base, locked from reset as on the UPP and TIKU \[D: the PLL routine accepts its base, and no
/// code of the build programs it, the register census's negative\].
pub const ACCPLL: PllConfig = PllConfig {
    name: "ACCPLL",
    base: 0x0C14_A000,
    settle_ticks: PLL_SETTLE_TICKS,
    locked_at_reset: true,
};

/// The trace window (the SoC table's `TRACE` row): the UPP boards' OSMO window at this die's base, 256 ports of 64 KiB
/// at `0x0D000000`, the port in address bits \[23:16\], a message closed by a store of its port's number to OSMOCMD
/// (port `0xFD`), its messages stamped in node ticks \[C:fw: the kernel's character sink at `0x5031BD00` and the
/// cellular software's writers from `0x528ADD30` on 4.0421.4, each storing `[type][payload]` to its port and its port's
/// number to `0x0DFD0000`\] (`ngfxe-part-trace`'s `Osmo`, its geometry from here). Beside the kernel's text (type
/// `0xC0`, every window's), it declares the cellular software's two text types: `0xC3`, a C string, which its task text
/// writer stores with its NUL, and `0xC7`, a format string with its NUL and then its arguments, which its formatted
/// print stores \[C:fw: `0x528ADDD4` and `0x528ADE58` on 4.0421.4\].
pub const TRACE: OsmoConfig = match OsmoConfig::new(0x0D00_0000, 0x0001_0000, 256, crate::TIME_BASE.ticks_per_step()) {
    Some(c) => match c.with_text(TEXT_CSTRING, TextForm::CString) {
        Some(c) => match c.with_text(TEXT_FORMAT, TextForm::Format) {
            Some(c) => c,
            None => panic!("a second text type"),
        },
        None => panic!("a first text type"),
    },
    None => panic!("the trace window's geometry is a window's"),
};

/// The cellular software's text type of a C string: its task text writer's \[C:fw: `0x528ADDD4` on 4.0421.4\].
pub const TEXT_CSTRING: u8 = 0xC3;
/// The cellular software's text type of a format string and its arguments: its formatted print's \[C:fw: `0x528ADE58`
/// on 4.0421.4\].
pub const TEXT_FORMAT: u8 = 0xC7;

/// SIMIF on a board at `machine_hz`: its clock the CTSI's, as on the UPP; whether a card is in its holder is the run's
/// ([`crate::Wd2Options::sim`]).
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

/// UIF's CBUS master on a board at `machine_hz`, in WD2's form \[C:fw: the boot's and the kernel's transfers\].
#[must_use]
pub const fn cbus(machine_hz: u64) -> CbusConfig {
    CbusConfig {
        cb: cb::CBUS,
        inst_id: 0,
        bit_ticks: cbus::bit_ticks(machine_hz, CBUS_HZ),
        form: CbusForm::Wd2,
    }
}

/// UIF on a board at `machine_hz`.
#[must_use]
pub const fn uif(machine_hz: u64) -> UifConfig {
    UifConfig {
        cbus: cbus(machine_hz),
        kbd_irq: UIF_KBD,
        cam_irq: UIF_CAM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each timer's line is its source's bit of bank 0, decoded back to its bank and bit; source 92 is the last; the
    /// CTSI's sources decode to its ids, the cascades to bank 0's bits 25 and 26, the DMA's channels to bits 6 to 13.
    #[test]
    fn the_timers_are_the_first_sources() {
        for n in 0..TIMERS {
            assert_eq!(net(timer_net(n)), Net::Source(0, n as u32));
        }
        assert_eq!(net(source(32)), Net::Source(1, 0));
        assert_eq!(net(source(92)), Net::Source(2, 28));
        assert_eq!(net(source(93)), Net::Unmodelled, "93 sources a side");
        assert_eq!(net(UEM_INT), Net::Ctsi(0x400));
        assert_eq!(net(NetId(0x408)), Net::Ctsi(0x408), "the CTSI's MCU timer");
        assert_eq!(net(NetId(0x17)), Net::Ctsi(0x17), "its last FIQ source");
        assert_eq!(net(NetId(0x18)), Net::Unmodelled);
        assert_eq!(net(NetId(0x444)), Net::Unmodelled);
        assert_eq!(net(source(CASCADE_IRQ)), Net::Source(0, 25));
        assert_eq!(net(source(CASCADE_FIQ)), Net::Source(0, 26));
        assert_eq!(net(sdma_line(0)), Net::Source(0, 6));
        assert_eq!(net(sdma_line(1)), Net::Source(0, 7), "the display driver's channel");
        assert_eq!(net(sdma_line(7)), Net::Source(0, 13));
        assert_eq!(
            [MMC_DATA_IDLE, MMC_COMMAND_IDLE, MMC_WORD].map(|n| net(source(n))),
            [Net::Source(0, 21), Net::Source(0, 23), Net::Source(0, 24)],
            "the card port's"
        );
        assert_eq!(cbus(26_000_000).form, CbusForm::Wd2);
    }

    /// The two FSMs' events are the bits of the CTSI's group 5 that the DSP's vector 7 handler tests, the codec
    /// interface's frame the bit of group 4 its vector 4 handler acknowledges, its DMA's end the bit of its vector 6.
    #[test]
    fn the_dsp_s_events_are_its_handlers_bits() {
        let at = |net: NetId| ctsi::src_lookup(u32::from(net.0));
        assert_eq!((at(MFI_RX_FSM), at(MFI_TX_FSM)), (Some((5, 3)), Some((5, 2))));
        assert_eq!(net(MFI_RX_FSM), Net::Ctsi(0x433));
        assert_eq!(at(UIF_CODEC), Some((4, 5)));
        assert_eq!(at(LEAD3_DMA), Some((4, 4)));
        for (bit, vector) in [(5, 4), (4, 6)] {
            assert!(
                crate::dsp::DSP_ROUTES
                    .iter()
                    .any(|r| (r.group, r.bits, r.vector) == (4, 1 << bit, vector)),
                "vector {vector}"
            );
        }
        assert_eq!((at(LPORT_TX), at(LPORT_RX)), (Some((1, 10)), Some((1, 9))));
        let words = crate::dsp::DSP_ROUTES.iter().find(|r| r.vector == 11);
        assert!(words.is_some_and(|r| r.group == 1 && r.bits & (1 << 9) != 0));
    }

    /// The trace window is the SoC table's `TRACE` row, byte for byte: OSMOCMD at `0x0DFD0000`, the kernel's text port
    /// `0xE0` at `0x0DE00000`, a message stamped in node ticks; the cellular software's two text types declared.
    #[test]
    fn the_trace_window_is_the_table_s_row() {
        let row = crate::map::BLOCKS
            .iter()
            .find(|b| b.name == "TRACE")
            .and_then(|b| b.span())
            .expect("the trace window's row");
        assert_eq!((TRACE.base(), TRACE.window_size()), (row.base, row.size));
        assert_eq!((TRACE.cmd_addr(), TRACE.port_addr(0xE0)), (0x0DFD_0000, 0x0DE0_0000));
        assert_eq!(TRACE.master_per_tick(), crate::TIME_BASE.ticks_per_step());
        assert_eq!(
            (
                TRACE.text_form(TEXT_CSTRING),
                TRACE.text_form(TEXT_FORMAT),
                TRACE.text_form(0xC0)
            ),
            (Some(TextForm::CString), Some(TextForm::Format), None)
        );
    }
}
