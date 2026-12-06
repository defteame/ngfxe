// SPDX-License-Identifier: MPL-2.0

//! The RHEA bus: the UPP's peripheral bus. The MCU reaches it at bytes from `0x06000000`, the DSP as 16-bit I/O ports:
//! port `p` at MCU byte `0x06000000 + 2p` (`o = 2p`, \[D, strong\]; `ngfxe_desc::Lead3MegacellFacts::rhea`).
//!
//! [`RheaBus::io_view`] places each block of the MCU's window in the DSP's I/O view at byte `2p`, so both masters reach
//! one device instance at one offset, told apart by `Access::master` and `Access::space`. BRAIN (`0x06100000`) lies
//! past the 16-bit space, out of the DSP's reach.
//!
//! The gaps between blocks are latch regions, one device id each ([`crate::devs::id::RHEA_GAP0`]): a port keeps what
//! either master wrote, counts accesses and announces the first. The megacell's private pages are gaps until
//! `ngfxe-ip-lead3` places them ([`RheaBus::add_block`]).
//!
//! The CTSI's DSP-side requests reach the Lead3's vectors through [`DSP_ROUTES`] ([`dsp_lines`]).
//!
//! LLE mode only (`UppNode::attach_rhea`), and untimed.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_desc::RheaMap;
use ngfxe_emu_bus::{
    Be32, Bus, DevId, Fidelity, NoObserver, Region, Rung, Stores, View, WordWindow, kind, widths, words,
};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrSpace, Effects, IrqInputs, Origin, ResultCode, Stream, Time, ViewId,
};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_upp::ctsi;
use ngfxe_subsys_lead3::routes::{self, Route};

use crate::devs::{CpuDevs, id};
use crate::fabric::Fab;
use crate::masters;
use crate::node::ticks;

/// The latch's section leaf (LLE mode only; `upp.rhea` on a one-node board).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rhea", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// The bytes a port spans in both views: the only scale at which both masters see a device at one offset.
const SCALE: u8 = words::WORD_BYTES as u8;

/// One block of the bus: where it lies and the device behind it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RheaBlock {
    /// Its name (the access-control table's).
    pub name: &'static str,
    /// Its first port.
    pub port: u16,
    /// Its size in bytes, in both views.
    pub bytes: u32,
    /// The device.
    pub dev: DevId,
    /// The widths it accepts.
    pub widths: u8,
    /// Whether the MCU's view places it (not the megacell's pages).
    pub mcu: bool,
}

/// A run of undeclared ports: one latch region of the DSP's I/O view.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Gap {
    /// Its first port.
    pub port: u16,
    /// Its ports.
    pub ports: u32,
}

/// A port the latch answers.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct LatchCell {
    /// What was last written (0 until then).
    pub value: u16,
    /// Reads.
    pub reads: u32,
    /// Writes.
    pub writes: u32,
    /// The first access's master.
    pub first_master: u8,
    /// Its pc.
    pub first_pc: u32,
    /// Whether it wrote.
    pub first_write: bool,
}

/// The undeclared ports, by port: the section [`SECTION`].
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RheaLatch {
    /// Every port reached.
    pub cells: BTreeMap<u16, LatchCell>,
}

impl RheaLatch {
    /// The UPP reset: values are forgotten, counts and first accesses kept (the scratch blocks' rule \[S\]).
    pub fn reset(&mut self) {
        for c in self.cells.values_mut() {
            c.value = 0;
        }
    }
}

impl Visit for RheaLatch {
    /// The count, then each port in order: port, value, reads, writes, the first access.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut n = u32::try_from(self.cells.len()).unwrap_or(u32::MAX);
        v.field("n");
        v.u32(&mut n);
        if !v.ok() {
            return;
        }
        if v.loading() {
            if n > 0x1_0000 {
                v.fail(
                    ResultCode::ErrInval,
                    format!("{}: {n} ports, past the I/O space", v.section()),
                );
                return;
            }
            self.cells.clear();
            let mut last: Option<u16> = None;
            for _ in 0..n {
                let (mut port, mut c) = (0u16, LatchCell::default());
                visit_cell(v, &mut port, &mut c);
                if !v.ok() {
                    return;
                }
                if last.is_some_and(|l| l >= port) {
                    v.fail(
                        ResultCode::ErrInval,
                        format!("{}: port {port:#06x} out of order", v.section()),
                    );
                    return;
                }
                last = Some(port);
                self.cells.insert(port, c);
            }
        } else {
            for (&p, c) in &mut self.cells {
                let mut port = p;
                visit_cell(v, &mut port, c);
            }
        }
    }
}

fn visit_cell(v: &mut dyn Visitor, port: &mut u16, c: &mut LatchCell) {
    v.field("port");
    v.u16(port);
    v.field("cell.value");
    v.u16(&mut c.value);
    v.field("cell.reads");
    v.u32(&mut c.reads);
    v.field("cell.writes");
    v.u32(&mut c.writes);
    v.field("cell.first_master");
    v.u8(&mut c.first_master);
    v.field("cell.first_pc");
    v.u32(&mut c.first_pc);
    v.field("cell.first_write");
    v.bool(&mut c.first_write);
}

/// The RHEA bus in LLE mode.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RheaBus {
    /// The space as the MCU sees it: port `p` at MCU byte `window.mcu + 2p`.
    pub window: WordWindow,
    /// The blocks, by port.
    pub blocks: Vec<RheaBlock>,
    /// The gaps, by port: gap `k` is device [`id::RHEA_GAP0`]` + k`.
    pub gaps: Vec<Gap>,
    /// The undeclared ports.
    pub latch: RheaLatch,
}

impl RheaBus {
    /// The latch's fidelity: store and return, loudly, to discover the DSP's ports (its known-limitations row,
    /// `ngfxe-node-upp::rhea latch`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "rhea latch",
        rung: Rung::L0,
        target: Rung::L1,
    };

    /// The bus from the MCU's view and the die's RHEA facts.
    ///
    /// # Errors
    ///
    /// A scale other than `o = 2p`, a block the window cuts, a block at an odd byte, more gaps than device ids.
    pub fn of(mcu: &View, map: &RheaMap) -> Result<RheaBus, NodeRefusal> {
        if map.scale != SCALE {
            return Err(NodeRefusal(format!(
                "the RHEA bus: scale {}; the dual view needs o = 2p (one device at one offset from both masters)",
                map.scale
            )));
        }
        let (lo, hi) = (
            u64::from(map.mcu_base),
            u64::from(map.mcu_base) + u64::from(map.ports) * u64::from(SCALE),
        );
        let mut blocks = Vec::new();
        for r in mcu.regions() {
            let (b, e) = (u64::from(r.base), u64::from(r.base) + u64::from(r.size));
            if e <= lo || b >= hi {
                continue;
            }
            let (Some(dev), true) = (r.dev, r.kind == kind::MMIO) else {
                return Err(NodeRefusal(format!("the RHEA bus: '{}' is not a device", r.name)));
            };
            if b < lo || e > hi || (b - lo) % u64::from(SCALE) != 0 {
                return Err(NodeRefusal(format!(
                    "the RHEA bus: block '{}' at 0x{:08X} is not whole in the window at an even byte",
                    r.name, r.base
                )));
            }
            blocks.push(RheaBlock {
                name: r.name,
                port: ((b - lo) / u64::from(SCALE)) as u16,
                bytes: r.size,
                dev,
                widths: r.widths,
                mcu: true,
            });
        }
        let mut bus = RheaBus {
            window: WordWindow {
                word: 0,
                mcu: map.mcu_base,
                words: map.ports,
            },
            blocks,
            gaps: Vec::new(),
            latch: RheaLatch::default(),
        };
        bus.find_gaps()?;
        Ok(bus)
    }

    /// A block only the DSP reaches (a megacell page), placed before the I/O view is built.
    ///
    /// # Errors
    ///
    /// Outside the space, or over another block.
    pub fn add_block(&mut self, name: &'static str, port: u16, bytes: u32, dev: DevId) -> Result<(), NodeRefusal> {
        let (b, e) = (u64::from(port) * 2, u64::from(port) * 2 + u64::from(bytes));
        if bytes == 0 || e > u64::from(self.window.words) * 2 {
            return Err(NodeRefusal(format!("the RHEA bus: '{name}' past the I/O space")));
        }
        if let Some(o) = self.blocks.iter().find(|x| {
            let (xb, xe) = (u64::from(x.port) * 2, u64::from(x.port) * 2 + u64::from(x.bytes));
            b < xe && xb < e
        }) {
            return Err(NodeRefusal(format!("the RHEA bus: '{name}' over '{}'", o.name)));
        }
        self.blocks.push(RheaBlock {
            name,
            port,
            bytes,
            dev,
            widths: widths::W16,
            mcu: false,
        });
        self.find_gaps()
    }

    /// The gaps between the blocks, in port order.
    fn find_gaps(&mut self) -> Result<(), NodeRefusal> {
        self.blocks.sort_by_key(|b| b.port);
        let end = u64::from(self.window.words) * 2;
        let mut gaps = Vec::new();
        let mut at = 0u64;
        for b in &self.blocks {
            let start = u64::from(b.port) * 2;
            if start > at {
                gaps.push((at, start));
            }
            at = at.max(start + u64::from(b.bytes).next_multiple_of(2));
        }
        if at < end {
            gaps.push((at, end));
        }
        if gaps.len() > usize::from(id::RHEA_GAPS) {
            return Err(NodeRefusal(format!(
                "the RHEA bus: {} gaps, {} device ids",
                gaps.len(),
                id::RHEA_GAPS
            )));
        }
        self.gaps = gaps
            .into_iter()
            .map(|(a, b)| Gap {
                port: (a / 2) as u16,
                ports: ((b - a) / 2) as u32,
            })
            .collect();
        Ok(())
    }

    /// The MCU byte of port `p`, when the space holds it.
    #[must_use]
    pub const fn mcu_of(&self, p: u16) -> Option<u32> {
        self.window.mcu_of(p as u32)
    }

    /// The port of MCU byte `a`, inside the window.
    #[must_use]
    pub const fn port_of(&self, a: u32) -> Option<u16> {
        match self.window.word_at(a) {
            Some(p) => Some(p as u16),
            None => None,
        }
    }

    /// The DSP's I/O view ([`AddrSpace::Io`]): every block at byte `2p`, every gap a latch region.
    ///
    /// # Errors
    ///
    /// A region the view refuses (its table full, an overlap).
    pub fn io_view(&self, view: ViewId, stores: &Stores) -> Result<View<Be32>, NodeRefusal> {
        let mut v = View::<Be32>::with_geometry(view, AddrSpace::Io, crate::fabric::VIEW_GEOMETRY);
        let mut regions: Vec<Region> = self
            .blocks
            .iter()
            .map(|b| Region {
                widths: b.widths,
                dev: Some(b.dev),
                ..Region::new(b.name, words::byte_of(u32::from(b.port)), b.bytes, kind::MMIO)
            })
            .chain(self.gaps.iter().enumerate().map(|(k, g)| Region {
                widths: widths::W16,
                dev: Some(DevId(id::RHEA_GAP0 + k as u16)),
                ..Region::new("rhea-latch", words::byte_of(u32::from(g.port)), g.ports * 2, kind::MMIO)
            }))
            .collect();
        regions.sort_by_key(|r| r.base);
        for r in regions {
            let name = r.name;
            v.add(r, stores)
                .map_err(|e| NodeRefusal(format!("the DSP's I/O view: '{name}' refused ({e:?})")))?;
        }
        Ok(v)
    }

    /// Gap `k`'s port at device offset `off`, and its MCU byte.
    fn port_in(&self, k: u16, off: u32) -> Option<(u16, u32)> {
        let g = self.gaps.get(usize::from(k))?;
        let p = u32::from(g.port) + words::word_of(off);
        if p >= u32::from(g.port) + g.ports {
            return None;
        }
        Some((p as u16, self.window.mcu_of(p)?))
    }

    /// A read of gap `k` at `a`: the port's latch.
    pub fn gap_read(&mut self, k: u16, a: &Access, fx: &mut Effects) -> u32 {
        let Some((p, mcu)) = self.port_in(k, a.off) else {
            return 0;
        };
        let c = cell(&mut self.latch, p, mcu, a, false, fx);
        c.reads = c.reads.wrapping_add(1);
        u32::from(c.value)
    }

    /// A write of gap `k` at `a`: latched.
    pub fn gap_write(&mut self, k: u16, a: &Access, value: u32, fx: &mut Effects) {
        let Some((p, mcu)) = self.port_in(k, a.off) else { return };
        let c = cell(&mut self.latch, p, mcu, a, true, fx);
        c.writes = c.writes.wrapping_add(1);
        c.value = value as u16;
    }

    /// A side-effect-free read of gap `k` at `off`.
    #[must_use]
    pub fn gap_peek(&self, k: u16, off: u32) -> Option<u32> {
        let (p, _) = self.port_in(k, off)?;
        Some(self.latch.cells.get(&p).map_or(0, |c| u32::from(c.value)))
    }

    /// The latch's report line: the ports it answered and each one's first access.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let c = &self.latch.cells;
        let (r, w) = c.values().fold((0u64, 0u64), |(r, w), x| {
            (r + u64::from(x.reads), w + u64::from(x.writes))
        });
        write!(
            f,
            "rhea: {} port(s) no model declares, {r} read(s) {w} write(s) latched",
            c.len()
        )?;
        for (p, x) in c {
            write!(
                f,
                "  0x{p:04X} first {} by {}",
                if x.first_write { "W" } else { "R" },
                masters::name(ngfxe_emu_core::MasterId(x.first_master))
            )?;
        }
        f.write_str("\n")
    }
}

/// Port `p`'s cell, made and announced on stderr at its first access (as the scratch blocks' `SCRATCH` line).
fn cell<'l>(l: &'l mut RheaLatch, p: u16, mcu: u32, a: &Access, write: bool, fx: &mut Effects) -> &'l mut LatchCell {
    l.cells.entry(p).or_insert_with(|| {
        fx.print(
            Stream::Stderr,
            format_args!(
                "RHEA     port 0x{p:04X} (MCU 0x{mcu:08X}) {} by {} at pc=0x{:08X}: a port no model declares (log and \
                 latch)",
                if write { "written" } else { "read" },
                masters::name(a.master),
                a.origin.pc
            ),
        );
        LatchCell {
            first_master: a.master.0,
            first_pc: a.origin.pc,
            first_write: write,
            ..LatchCell::default()
        }
    })
}

// --- the DSP's interrupt lines ------------------------------------------------------------------------------------

const fn bits(from: u8, to: u8) -> u16 {
    let mut m = 0u16;
    let mut b = from;
    while b <= to {
        m |= 1 << b;
        b += 1;
    }
    m
}

/// Which CTSI sources interrupt the DSP through which vector, bit by bit \[D\]. On all six builds each vector's handler
/// masks exactly these bits of its group at entry, dispatches on or acknowledges them, and restores its masks at exit
/// (read with `ngfxe-isa-c55x` over `ngfxe-fw-mcu::dsp`'s program view), and the source names fit the work: v4 reads
/// the codec's receive buffer, v6 the private page `0x1800`, v9 writes RET, v12 sets the FBUS UART's
/// sleep clock (`CTSIDSPCCSR1` bit 4), v15 writes STI, v10 reads the frame timing counter's limit. The 04.08 handlers:
/// v4 `0x01D44A`, v6 `0x043736`, v7 `0x01D734`, v9 `0x01E12C`, v10 `0x01DA42`, v12 `0x01E000`, v13 `0x01DC6E`, v14
/// `0x01E368`, v15 `0x01DE90`. IIDR6 bit 1, which the MCU's tables skip, is v13's: a DSP-only source \[D\].
///
/// The bare harness's runs agree group for group (each handler reads its IIDR and writes 1 to clear) \[C\]; v4's
/// stopped at a dual MAC before acknowledging IIDR5 bit 5 (04.08 `0x01D704`), which only the static reading reaches.
///
/// Not routed \[U\]: IIDR5 bits 2, 3 (`HW_MFIRxInt`, `HW_MFITxInt`: v2 and v3 read as the MFI's handlers \[S\] and
/// acknowledge nothing in the CTSI), 6, 7 (the RX modem's word flags, which v9 masks and does not handle) and 12–15;
/// IIDR6 bits 5, 6 (DSPSIO), 9, 10 (the DSP timers), 11; IIDR7 bit 11 (`HW_NonMaskableFTCInt`: v10 leaves it unmasked,
/// and the DSP's NMI vector is a stub on every build); groups 1, 3 and 4, which no live handler reads. v2, v3, v24 and
/// v27 read no IIDR: their sources are not the CTSI's \[D\].
pub const DSP_ROUTES: [Route; 9] = [
    Route {
        group: 1,
        bits: bits(0, 2),
        vector: 12,
        sources: "HW_AccFBusRxInt, HW_AccFBusTxInt, HW_AccFBusActivityInt (FIQ ids 0x17..0x15)",
    },
    Route {
        group: 4,
        bits: bits(0, 1),
        vector: 14,
        sources: "HW_M2DSMInt, HW_D2MSMInt (0x428, 0x427)",
    },
    Route {
        group: 4,
        bits: bits(4, 4),
        vector: 6,
        sources: "HW_DSPDMAInt (0x424)",
    },
    Route {
        group: 4,
        bits: bits(5, 5),
        vector: 4,
        sources: "HW_AudioInt (0x423)",
    },
    Route {
        group: 4,
        bits: bits(8, 11),
        vector: 9,
        sources: "HW_SleepInt, HW_DSPRegEventTimeInt, HW_LatchTimingInt, HW_LoadTimingInt (0x420..0x41D)",
    },
    Route {
        group: 5,
        bits: bits(2, 4),
        vector: 7,
        sources: "HW_MFITxFSMInt, HW_MFIRxFSMInt, HW_TxRampInt (0x434..0x432)",
    },
    Route {
        group: 5,
        bits: bits(0, 1) | bits(12, 13),
        vector: 13,
        sources: "HW_CoderInt (0x435), a DSP-only source (bit 1), HW_CDViterbiDecoderInt, HW_RFBusAccessCompleteInt \
                  (0x42A, 0x429)",
    },
    Route {
        group: 5,
        bits: bits(7, 8),
        vector: 15,
        sources: "HW_STIRxDInt, HW_STIBlockTInt (0x42F, 0x42E)",
    },
    Route {
        group: 6,
        bits: bits(0, 10) | bits(12, 13),
        vector: 10,
        sources: "HW_GenFTCInt0..8, HW_FrameCounterInt, HW_FTCInt, HW_CDMiscInt, HW_FC2Int (0x443..0x439, 0x437, 0x436)",
    },
];

/// The Lead3's interrupt lines from the CTSI's masked DSP-side requests through [`DSP_ROUTES`]: a route's vector is
/// asserted while any of its bits is requested. `line` maps a vector to the core's input line
/// (`ngfxe_cpu_c55x::int_line`).
#[must_use]
pub fn dsp_lines(requests: &[u16; ctsi::GROUPS], line: impl Fn(u8) -> Option<IrqInputs>) -> IrqInputs {
    routes::lines(&DSP_ROUTES, |g| requests.get(g).copied().unwrap_or(0), line)
}

// --- the DSP's side of the bus -------------------------------------------------------------------------------------

/// The DSP's processor access at pc `pc`, at the step's time (as all of an agent's device accesses).
#[must_use]
pub fn dsp_ac(fab: &Fab, pc: u32) -> AccessCtx {
    AccessCtx {
        master: masters::DSP,
        origin: Origin { pc, lr: 0, mode: 0 },
        attrs: AccessAttrs::CPU,
        time: Time(ticks(fab.cx.now)),
    }
}

/// Lends `f` (a test, a debugger) the RHEA bus as the DSP reaches it, over the I/O view `io`: device accesses
/// bracketed as the MCU's, no observer (the DSP's accesses reach DR4T through v2), then queued effects applied and
/// lines flushed, as in [`Fab::space`]. The bus holds only the I/O view; only the NOR changes another view, and it is
/// not on the RHEA bus.
pub fn with_io_bus<R>(fab: &mut Fab, io: &mut View, f: impl FnOnce(&mut Bus<'_, CpuDevs<'_>, NoObserver>) -> R) -> R {
    let r = {
        let mut devs = CpuDevs {
            d: &mut fab.d,
            brain: &mut fab.brain,
        };
        let mut obs = NoObserver;
        let mut bus = Bus {
            views: core::slice::from_mut(io),
            view: 0,
            stores: &mut fab.stores,
            devs: &mut devs,
            ctx: &mut fab.cx,
            obs: &mut obs,
        };
        f(&mut bus)
    };
    fab.drain();
    r
}

impl crate::UppNode {
    /// Attaches LLE mode's RHEA dual view: the CTSI's DSP half (both masters then use
    /// `ngfxe_ip_upp::ctsi::dsp::REGS_LLE`), the bus's latch, and their sections (`upp.ctsi.dsp` after `upp.ctsi`,
    /// [`SECTION`] after the scratch blocks). Returns the DSP's I/O view `io`, built from the MCU's view and the die's
    /// RHEA facts `map`, with the megacell pages `extra` ([`RheaBus::add_block`]) placed first.
    ///
    /// # Errors
    ///
    /// A refusal from [`RheaBus::of`], [`RheaBus::add_block`] or [`RheaBus::io_view`]; nothing is attached then.
    pub(crate) fn attach_rhea(
        &mut self,
        map: &RheaMap,
        io: ViewId,
        extra: &[(&'static str, u16, u32, DevId)],
    ) -> Result<View, NodeRefusal> {
        let f = &mut self.fab;
        let mut bus = RheaBus::of(&f.view, map)?;
        for &(name, port, bytes, dev) in extra {
            bus.add_block(name, port, bytes, dev)?;
        }
        let view = bus.io_view(io, &f.stores)?;
        f.d.ctsi.attach_dsp_half(masters::DSP);
        f.d.rhea = ngfxe_emu_core::lle::part(bus);
        self.register_sections()?;
        Ok(view)
    }

    /// LLE mode's RHEA bus, once attached.
    #[must_use]
    pub fn rhea(&self) -> Option<&RheaBus> {
        self.fab.d.rhea.as_deref()
    }
}
