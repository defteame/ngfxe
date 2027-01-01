// SPDX-License-Identifier: MPL-2.0

//! A Lead3 instance ([`Lead3Instance`]): one DSP's side of a node's fabric, its views of the stores it shares with the
//! node's other masters and of its own. On the UPP node it is LLE mode's memory map, an LLE-mode part
//! (`ngfxe_emu_core::lle`) like the rest of [`crate::fabric`].
//!
//! | Store | What | The MCU | The DSP |
//! |---|---|---|---|
//! | `pdram` (1 MiB) | the MCU's RAM, the big banks 2, 7, 8 | its RAM; the banks through [`crate::fabric::banks`] | the banks at program bytes `0x400000–0x43FFFF` |
//! | `dsp-banks` (32 KiB) | the small banks 3–6, the boot window at the top | `0x007F8000–0x007FFFFF` through [`crate::fabric::banks`] | program bytes `0x040000–0x047FFF`; the boot window also at the reset vector's page |
//! | `mdi-win` | the API RAM | `0x05000000` | data words `0x6000–0x63F7` |
//! | `nor` | the die | its flash windows | in place at program byte `0x800000`, data word `0x400000` |
//! | `dsp-iram` | the internal RAM, 64 K words (DARAM/SARAM split \[U\]) | — | data words `0`–`0xFFFF` but the API RAM's; the core serves its MMRs (`0x00–0x5F`) itself |
//!
//! Each store is held once: a DSP window is backed by what backs the MCU's, so a byte has one home whoever reaches it.
//! The numbers come from the silicon's and the board's facts ([`crate::fabric`]), never from constants here.
//!
//! The memory view ([`MEM_VIEW`]) is in program bytes and serves both spaces: data word `w` is bytes `2w`, `2w + 1`,
//! most significant first (SPRU371F §3.1). The I/O view ([`IO_VIEW`]) has port `p` at byte `2p`; until the node
//! attaches the RHEA dual view ([`Lead3Instance::set_io_view`]) it is empty and every port faults.
//!
//! The first fetch \[S\]: a hardware reset loads IVPD with `0xFFFF` (SPRU371F §5.5), so the reset vector is fetched at
//! program byte `0xFFFF00`, and the MCU copies the vector table into the boot window. The memory view therefore maps
//! the boot window there too (as the bare harness does), ending the flash window below it; the silicon's mapping is
//! \[U\] ([`DspFabricConfig::boot_alias`]).
//!
//! The top bank: the megacell shows the whole small bank holding the boot window at program bytes `0xFFE000`–`0xFFFFFF`
//! on the UPP8M \[D, strong for the v3.5 die\]. The later DSP generation's programs copy a section there, so the view
//! maps it for them ([`DspFabricConfig::top_bank`]); other programs keep the 256-byte alias their goldens were recorded
//! with.
//!
//! Faults are the DSP's: an access the memory view does not decode, a write to the flash window or a data read of the
//! die while it answers anything but its array returns a `ngfxe_cpu_c55x::BusFault` to the core and is counted in the
//! DSP's view alone ([`ngfxe_emu_bus::View::note_fault`]), never through the MCU's bus-fault hook or abort latch.
//!
//! The DSP's timing ([`DspTiming`]) and the rings' gate ([`RingsGate`]) are build facts, recorded in `lead3.space`; a
//! node replaces them before a run.
//!
//! Every store the DSP executes from is watched ([`Lead3Instance::watch`]); the node turns other writers' hits into
//! code owed ([`crate::code`]). The DSP's own writes skip the watches: its core drops its own pre-decoded code.
//!
//! Bank ownership (`DSP_DMIfCtrlR2` bits 2–8 on the UPP) is reported, not enforced: a foreign access is counted and the
//! first few announced (the DSP's here, the MCU's in [`crate::fabric::banks`]).
//!
//! Submodules (private): `build` (the views), `access` (what the bus and the node ask), `report` (end-of-run lines),
//! `state` (`lead3.space`, `lead3.io`, `lead3.mem`).

mod access;
mod build;
mod report;
mod state;

use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_bus::{Be32, View};
use ngfxe_emu_core::{AddrRange, StoreId, ViewId};

pub use build::Layout;
pub use state::{
    DspIoSection, DspMemSection, DspSpaceSection, IO_SECTION, MEM_SECTION, MEM_VERSION, SPACE_SECTION, SPACE_VERSION,
    STATE_VERSION,
};

use crate::code::CodeWrites;
use crate::fabric::RheaFacts;

/// The memory view's index in [`Lead3Instance::views`].
pub const MEM: usize = 0;
/// The I/O view's index in [`Lead3Instance::views`].
pub const IO: usize = 1;
/// The memory view's id among the node's views (the MCU's is 0).
pub const MEM_VIEW: ViewId = ViewId(1);
/// The I/O view's id, which a node builds the RHEA dual view with ([`Lead3Instance::set_io_view`]).
pub const IO_VIEW: ViewId = ViewId(2);

/// How the fabric is built, beside the facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspFabricConfig {
    /// Whether the boot window is also mapped at the reset vector's page, program byte `0xFFFF00` \[S\].
    pub boot_alias: bool,
    /// Whether, with the alias, the whole small bank holding the boot window is mapped at the top of the program space
    /// (the flash window ending below it), for a program that copies a section there.
    pub top_bank: bool,
}

impl Default for DspFabricConfig {
    fn default() -> Self {
        DspFabricConfig {
            boot_alias: true,
            top_bank: false,
        }
    }
}

/// The DSP's timing in LLE mode, beside the core's cycles per instruction class (`ngfxe_cpu_c55x::CostModel`): its
/// clock while DSPPLL is not locked, its memory waits in master ticks, and the memory its instruction cache serves.
/// Every number is \[S\], from the facts below; every timing derived from it is \[D, cost-model-dependent\].
///
/// | Part | [`DspTiming::UPP8M`] | The facts |
/// |---|---|---|
/// | clock while DSPPLL has no rated lock (from reset, and while it settles after a write) | the PLL's reference, the 13 MHz system clock \[S\] | the PLLs multiply the system clock \[C\]; the MCU releases the DSP before it programs DSPPLL \[C: 04.08's MMIO log\] |
/// | a 16-bit NOR access (a data read, 16 bits of a fetch) | 6 memory clocks: 270 master ticks, 115 ns \[S\] | a 52 MHz memory clock \[C: three UPP8M-era manuals\]; random reads are asynchronous, the access "a fixed number of clock cycles programmed by the SW" \[C: NHM-8NX pp. 43, 48–49\]; RH-20's `K5U28818TM-TG90` \[C\] has a 90 ns access \[S: the speed suffix\]: 5 clocks, plus 1 for the address phase \[S\]; EBUSC `EBCFWR`'s fields are \[U\] |
/// | a shared RAM access (a bank, the API RAM) | 1 memory clock: 45 master ticks, 19 ns \[S\] | on-chip RAM behind the DSP's memory interface (LEAD3MMI's access control \[U\]) |
/// | the internal RAM, the I/O space | none \[S\] | the core's own RAM; the RHEA bus's waits \[U\] |
/// | cached memory ([`CacheRegions`]) | the NOR window and the banks \[R\] | the cache is "read only" over "the External memory", "the internal SARAM … not cacheable" (US 6,658,578 §14.8 \[R\]); the firmware enables it with 16-byte block fills (`ngfxe_cpu_c55x::icache` \[C, D\]); which regions LEAD3MMI marks cacheable is \[U\] (`MMI_ACR0..3`, one a 4 MB region, `ngfxe_ip_upp::lead3mmi`) |
/// | each further word of a NOR burst (a cache fill) | 1 memory clock: 45 master ticks \[S\] | "synchronous burst NOR with multiplexed address/data" \[C\], set to burst reads by the MCU's configuration command \[C\]; "the flash streams a word per CLK" after the first (NHM-8NX p.48 \[C\]), which costs a random access's 6 clocks \[S\] |
/// | each word of a fill from a shared RAM | 45 master ticks \[S\] | as any access |
///
/// An uncached fetch (CAEN clear, or memory the cache does not cover) is charged as random 16-bit reads: the model errs
/// slow there.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspTiming {
    /// Whether the DSP runs at the PLL's reference while DSPPLL has no rated lock (`false`: at the core's default until
    /// the first rated lock).
    pub bypass: bool,
    /// Master ticks one random 16-bit access to the NOR window waits (a data read, 16 bits of an uncached fetch, a
    /// burst's first word).
    pub nor: u32,
    /// Master ticks each further 16-bit word of a NOR burst read waits (a cache fill).
    pub nor_burst: u32,
    /// Master ticks one access to a shared RAM waits.
    pub shared: u32,
    /// The memory the Lead3's instruction cache serves.
    pub cache: CacheRegions,
}

/// Which of the DSP's memory the Lead3's instruction cache serves (`ngfxe_cpu_c55x::icache`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum CacheRegions {
    /// Nothing: every fetch waits as its memory does (the uncached model).
    None,
    /// The NOR window only.
    Nor,
    /// The external memory: the NOR window and the banks (the boot window's alias too), never the internal RAM or the
    /// API RAM.
    External,
}

impl CacheRegions {
    /// Its number in `lead3.space`.
    #[must_use]
    pub const fn code(self) -> u64 {
        match self {
            CacheRegions::None => 0,
            CacheRegions::Nor => 1,
            CacheRegions::External => 2,
        }
    }
}

impl DspTiming {
    /// The untimed machine: no wait states, nothing cached; the core's default clock until DSPPLL's first rated lock.
    pub const NONE: DspTiming = DspTiming {
        bypass: false,
        nor: 0,
        nor_burst: 0,
        shared: 0,
        cache: CacheRegions::None,
    };

    /// The UPP8M boards' timing, which LLE mode builds (the table above).
    pub const UPP8M: DspTiming = DspTiming {
        bypass: true,
        nor: 270,
        nor_burst: 45,
        shared: 45,
        cache: CacheRegions::External,
    };

    /// The uncached model, for comparison: [`DspTiming::UPP8M`]'s waits with nothing cached.
    pub const UPP8M_UNCACHED: DspTiming = DspTiming {
        nor_burst: 270,
        cache: CacheRegions::None,
        ..DspTiming::UPP8M
    };

    /// Whether the cache serves memory of role `r`.
    #[must_use]
    pub const fn caches(&self, r: Role) -> bool {
        match (self.cache, r) {
            (CacheRegions::None, _) | (_, Role::Iram | Role::Api) => false,
            (CacheRegions::Nor, Role::Flash) | (CacheRegions::External, Role::Flash | Role::Bank(_)) => true,
            (CacheRegions::Nor, Role::Bank(_)) => false,
        }
    }
}

/// SSSR bit 0, "the rings are ready". The MCU's `hw_conf_start_dsp` clears it (`CTSISSCR ← 1`) before it releases the
/// DSP, and `hw_mdi_reset` sets it (`CTSISSSR ← 1`) as its last write, once the cursors are zeroed and `0x405`
/// acknowledged and unmasked; nothing else writes it through boot, idle and sleep \[C: 04.08's MMIO log\].
pub const RINGS_READY: u16 = 0x0001;

/// The rings' gate \[S\]: what SSSR bit 0 ([`RINGS_READY`]) does to the DSP in LLE mode. The MCU clears it before
/// releasing the DSP and sets it once the rings are ready \[C\]; no reached DSP code reads `CTSISSSR`/`CTSISSCR` \[C\].
/// A DSP kept from the rings until the bit rises syncs on the six builds, and one that is not is wiped by
/// `hw_mdi_reset` \[C\]. Held whole, the six builds finish their power-on dialogue; with only API RAM accesses stalled,
/// 06.34's stops after 7 of 18 `23/05` answers \[C\]. The silicon's behaviour is \[U\].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum RingsGate {
    /// No gate: the DSP reaches the API RAM whatever the bit says (the fabric without LLE mode's agent, or a test's
    /// control).
    Off,
    /// Reading (b), behind the knob \[S\]: while the bit is clear, a DSP access to the API RAM (the MDI window only)
    /// stalls (`ngfxe_cpu_c55x::BusFault::Stall`); the core undoes its bundle and waits, gated by `agent::STALL`, until
    /// the MCU sets the bit.
    Access,
    /// Reading (a), LLE mode's default \[S\]: while the bit is clear the whole DSP is held, on top of DSPMIF's hold
    /// net; it boots from its reset vector once the MCU sets the bit.
    Run,
}

impl RingsGate {
    /// Its number in `lead3.space`.
    #[must_use]
    pub const fn code(self) -> u64 {
        match self {
            RingsGate::Off => 0,
            RingsGate::Access => 1,
            RingsGate::Run => 2,
        }
    }
}

/// What a region of the DSP's memory view is.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Role {
    /// Its internal RAM: its own, no other master's.
    Iram,
    /// The API RAM: the mailbox's memory, shared with the MCU.
    Api,
    /// A bank it shares with the MCU (its number, its ownership bit); the boot window's alias is its bank's.
    Bank(u8),
    /// The NOR, executed in place: read-only to the DSP.
    Flash,
}

impl Role {
    /// Whether the core may fetch here: everything but the API RAM, which holds the rings.
    #[must_use]
    pub const fn fetchable(self) -> bool {
        !matches!(self, Role::Api)
    }

    /// Whether another master reaches this memory, so a write there ends the quiet window (a write to the DSP's own RAM
    /// does not).
    #[must_use]
    pub const fn shared(self) -> bool {
        matches!(self, Role::Api | Role::Bank(_))
    }
}

/// Accesses by the DSP to a bank the MCU holds (reported, not enforced).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Foreign {
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
}

/// What a DSP access was, in a step observer's record ([`crate::run::DspObserver`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DspAccessKind {
    /// A data word read.
    DataRead,
    /// A data word written.
    DataWrite,
    /// A port read.
    IoRead,
    /// A port written.
    IoWrite,
}

/// One data or I/O access the DSP's bus completed, in a step observer's record (faults and stalls are not accesses).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DspAccess {
    /// Its kind.
    pub kind: DspAccessKind,
    /// The data word or the port.
    pub addr: u32,
    /// The value read or written.
    pub value: u16,
}

/// The poll wait's hint to the translator about `UIFCSTR`, the port the poll wait passes. Not state: it follows from
/// the machine's reads and restarts on a restore.
#[derive(Clone, Copy, Debug, Default)]
pub struct PollHint {
    /// The pc of the poll's head, where the machine last read the port, not yet handed to the translator.
    pub seen: Option<u32>,
    /// The translator has had the port.
    pub on: bool,
    /// The read in progress is a translated block's: a block made before the translator had the port, over a poll's
    /// head; the next hand-off drops it.
    pub translated: bool,
}

/// One DSP's side of the fabric: its two views, its internal RAM, its half of the ownership monitor, the code the node
/// owes it.
pub struct Lead3Instance {
    /// The memory view ([`MEM`]) and the I/O view ([`IO`]), side by side for the bus's split borrow.
    pub views: [View<Be32>; 2],
    /// Per region of the memory view: its role.
    pub roles: Vec<Role>,
    /// Per region of the memory view: the MCU address of its first byte where the ARM executes it.
    arm_at: Vec<Option<u32>>,
    /// Per region of the memory view: the MCU address of its first byte (what a DR4T record of a DSP write names).
    mcu_at: Vec<Option<u32>>,
    /// DSP writes to the registers the MCU sees (CTSI, DSPMIF) since the node last took them, as `(tick, MCU byte,
    /// value)`; kept only while a transcript is written (LLE mode). The tick is the write's own; a logged write makes
    /// its step impure (`Fab::step_pure`), so its run ends in that step. Not state.
    pub reg_log: Option<Vec<(u64, u32, u16)>>,
    /// The DSP's data and I/O accesses in its current step, kept only while a step observer is set. Not state.
    pub steps: Option<Vec<DspAccess>>,
    /// The internal RAM's store.
    pub iram: StoreId,
    /// The small banks' store (the boot window at its top).
    pub banks: StoreId,
    /// The die's RHEA bus, which the node builds the I/O view from.
    pub rhea: RheaFacts,
    /// The DSP's accesses to banks the MCU holds, by bank number.
    pub foreign: [Foreign; 16],
    /// Foreign accesses announced so far.
    pub announced: u32,
    /// Fetches from the flash window while the die answered anything but its array (the NOR tripwire): the fetch reads
    /// the array regardless, as the MCU's does.
    pub n_flash_fetch_busy: u64,
    /// Data reads of the die while it answered anything but its array: refused as faults.
    pub n_flash_read_busy: u64,
    /// The bus errors the core raised and went on from (`ngfxe_cpu_c55x::BusError`), by place: the packet's address and
    /// how many. Not state.
    pub bus_errors: Vec<(u32, u64)>,
    /// Whether the core goes on at an instruction a later core's manual has another for, in the reserved bits
    /// ([`Lead3Instance::later_form`]). Not state.
    pub reads_on: bool,
    /// Where it did: the addresses the log has. Not state.
    pub read_on: Vec<u32>,
    /// The code the node owes the DSP's core.
    pub dsp_code: CodeWrites,
    /// The code the node owes the ARM (handed over after every step).
    pub arm_code: CodeWrites,
    /// The flash window: its first program byte, the MCU byte it shows, and its size.
    pub flash: (u32, u32, u32),
    /// How it was built.
    pub cfg: DspFabricConfig,
    /// The DSP's timing ([`DspTiming`]).
    pub timing: DspTiming,
    /// Master ticks the DSP's data accesses waited since the core last took them
    /// (`ngfxe_cpu_c55x::C55xBus::take_wait`). Not state: 0 at every instruction boundary.
    pub wait: u64,
    /// Whether the die's core keeps a call's return address in RETA and CFCT, not on its stacks
    /// (`ngfxe_cpu_c55x::VectorReturn::Fast`): `false` until the node that builds it says so. Not state: the stack
    /// configuration each reset selects by it is the core's.
    pub fast_return: bool,
    /// The rings' gate ([`RingsGate`]): [`RingsGate::Off`] until a node attaches LLE mode's agent.
    pub rings: RingsGate,
    /// API RAM accesses the rings' gate stalled, each attempt of an undone bundle counted.
    pub n_stalled: u64,
    /// Events the DSP's bus met (`docs/architecture/machine.md#the-rule`): I/O accesses, shared-store writes, foreign
    /// bank accesses, faults, the core's bus errors and stalls. Not state.
    pub events: u64,
    /// The run-ahead run in progress, while the bus crosses the machine's steps for the core. Not state: set and
    /// cleared within one item 16b.
    pub ahead: Option<Ahead>,
    /// Which parts of the repeated-NOP wait (`ngfxe_cpu_c55x::nopwait`) are on: both as built; a test knob turns them
    /// off. Not state.
    pub nop_wait: NopKnob,
    /// The step at whose top agent 1, idled by the repeated-NOP wait's gate, falls due (`u64::MAX`: not idled); a due
    /// of the device phase. Not state.
    pub nop_park: u64,
    /// The poll wait's hint to the translator ([`PollHint`]; not state).
    pub poll: PollHint,
    /// Cache of the I/O view's regions for the ports last reached, keyed by the view's generation; not state.
    io_memo: [IoMemo; IO_MEMO],
    /// Cache of the memory view's region the last look-up found, keyed by the view's generation; not state.
    mem_memo: IoMemo,
}

/// Entries of [`Lead3Instance::io_memo`], a port's low bits choosing one.
const IO_MEMO: usize = 16;

/// A port's byte in the I/O view, the region holding it, and the view's generation it was found at (`u64::MAX`: empty).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct IoMemo {
    byte: u32,
    region: u8,
    generation: u64,
}

impl IoMemo {
    const EMPTY: IoMemo = IoMemo {
        byte: 0,
        region: 0,
        generation: u64::MAX,
    };
}

/// Which parts of the repeated-NOP wait are on ([`Lead3Instance::nop_wait`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NopKnob {
    /// A repeated NOP's iterations passed in agent 1's runs (`ngfxe_cpu_c55x::C55xBus::pass_nops`).
    pub pass: bool,
    /// The node idles agent 1 inside a repeated NOP.
    pub gate: bool,
}

/// A run-ahead run in progress (`docs/architecture/machine.md#where-it-lives`; [`Lead3Instance::ahead`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ahead {
    /// [`Lead3Instance::events`] when the run began: a step whose end finds it moved is not crossed.
    pub events: u64,
    /// The current step met an event: the core has yielded, and from here the run's limit is the step's end, so no
    /// bundle, translated or not, starts past it (`docs/architecture/machine.md#the-rule`).
    pub cut: bool,
    /// The wait-loop skip is allowed (`ngfxe_cpu_c55x::spin`).
    pub spin: bool,
}

impl fmt::Debug for Lead3Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lead3Instance")
            .field("mem", &self.views[MEM])
            .field("io", &self.views[IO])
            .field("roles", &self.roles)
            .finish_non_exhaustive()
    }
}

/// The regions' names of banks 0–8 (`hw_mdi`'s table numbers them so; 0 and 1 empty).
const BANK_NAMES: [&str; 9] = [
    "bank0", "bank1", "bank2", "bank3", "bank4", "bank5", "bank6", "bank7", "bank8",
];

/// The whole program space (the core's 24 bits): what a flush of all pre-decoded code covers.
pub const PROGRAM_SPACE: AddrRange = AddrRange { start: 0, end: 1 << 24 };

/// The MCU's whole space: what a flush of the ARM's covers.
pub const MCU_SPACE: AddrRange = AddrRange { start: 0, end: 1 << 32 };
