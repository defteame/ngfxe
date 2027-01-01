// SPDX-License-Identifier: MPL-2.0

//! [`TikuNode::build`]: the node from its resolved node, and [`board_facts`].

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_arm::{Arm, Ti925tLe};
use ngfxe_desc::companion::uem::{SoundOutput, StatusBits};
use ngfxe_desc::connector::sim_names;
use ngfxe_desc::soc::tiku::{PinUse, TikuBank, TikuPin, TikuPoint};
use ngfxe_desc::{Attach, CompanionFacts, Fact, FactValue, Fitment, IrPart, Part, PartRef, ResolvedNode, SocFacts};
use ngfxe_desc::{Endpoint, LinkKind, NetRole};
use ngfxe_emu_bus::{Backing, Bus, DecodeGeometry, Fidelity, Le, Order, Region, Rung, Stores, View, kind, widths};
use ngfxe_emu_core::StoreId;
use ngfxe_emu_core::build::{LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::{AddrSpace, AgentId, AgentInfo, Ctx, FaultPolicy, GateReasons, MasterId, ResetKind, Time, ViewId};
use ngfxe_emu_instruments::bootguard::BootGuard;
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::probe::{Probe, Probes};
use ngfxe_ip_lead3::api::Api;
use ngfxe_ip_lead3::dspsio::DspSio;
use ngfxe_ip_lead3::dsptimer::DspTimer;
use ngfxe_ip_lead3::pcm::PcmPort;
use ngfxe_ip_lead3::rhea::Rhea;
use ngfxe_ip_tiku::funcif::Funcif;
use ngfxe_ip_tiku::gprscip::Gprscip;
use ngfxe_ip_tiku::hwe::Hwe;
use ngfxe_ip_tiku::tc::Tc;
use ngfxe_ip_tiku::unnamed_c349::C349;
use ngfxe_ip_tiku::xfer::Xfer;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::ctsi::CtsiConfig;
use ngfxe_ip_upp::ctsi::tiku::TikuCtsi;
use ngfxe_ip_upp::dspmif::{DspMif, DspMifConfig};
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mfi::Mfi;
use ngfxe_ip_upp::pll::{Pll, PllLleConfig};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::reset_latch::ResetLatch;
use ngfxe_ip_upp::scu::Scu;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::sti::tiku::TikuSti;
use ngfxe_ip_upp::stwire::{PinWiring, PwCond, PwLine, PwLoop, PwNet, StWire};
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::cbus::Cbus;
use ngfxe_ip_wd2::brain::Brain;
use ngfxe_ip_wd2::ccp::Ccp;
use ngfxe_ip_wd2::dif::Dif;
use ngfxe_ip_wd2::gpio::Gpio;
use ngfxe_ip_wd2::icv::Icv;
use ngfxe_ip_wd2::mmc::{Mmc, MmcNets};
use ngfxe_ip_wd2::sdma::Sdma;
use ngfxe_ip_wd2::timer::Counter;
use ngfxe_ip_wd2::{rtc, timer};
use ngfxe_part_display::{Lcd, Parallel8080};
use ngfxe_part_mem::nand::{NandAdapter, NandAdapterConfig};
use ngfxe_part_mem::nor::geometry::NOR_MAX_REGIONS;
use ngfxe_part_mem::nor::{
    CellOrder, NorAttach, NorAttachConfig, NorConfig, NorGeometry, NorJedec, NorRegion, NorTiming,
};
use ngfxe_part_mem::sdram::Sdram;
use ngfxe_part_power::Zocus;
use ngfxe_part_sim::minisim;
use ngfxe_part_trace::osmo::{Osmo, OsmoConfig};
use ngfxe_part_wireless::{Cim50m5a, Tea5767, TunerConfig};
use ngfxe_pmic_uem::dbus::Dbus;
use ngfxe_pmic_uem::level::{Output, RadioOut, RadioRef, SoundOut, Volume};
use ngfxe_pmic_uem::{Backend, Uem};
use ngfxe_subsys_lead3::instance::{Lead3Instance, RingsGate};

use crate::config::TikuOptions;
use crate::devs::{COUNTERS, Devs, id};
use crate::dsp_views::{self, DspStores};
use crate::fabric::{Fab, StoreIds, TPS};
use crate::latches::Latches;
use crate::map::{self, Answer, BLOCKS};
use crate::ports::{IrPins, PanelOnDif, TunerPins};
use crate::runner::Runner;
use crate::{TIME_BASE, TikuNode, wiring};

/// The build's known-limitations row: the CTSI's DSP half (attached in `models`).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the CTSI's DSP half in LLE mode: timing engine live, mask set and requests unread
    Fidelity {
        device: "ctsi-dsp-half",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// The mapped boot ROM window. The firmware calls entries up through offset `0xFA8`
/// (see [`crate::bootrom`]). The physical ROM capacity remains uncertain in the die's facts.
pub(crate) const ROM_BYTES: u32 = 0x1000;
/// The on-chip RAM's size \[C:fw: the MMU's section 193\], the die's PDRAM fact where it has one.
const IRAM_BYTES: u32 = 0x0010_0000;
/// The capacities of the MCU's view: the blocks and the memories' regions.
const VIEW_GEOMETRY: DecodeGeometry = match DecodeGeometry::new(BLOCKS.len() + 14, 0x1000_0000) {
    Some(g) => g,
    None => panic!("the view's capacities are within the bus's ceilings"),
};
/// The DSP PLL's reference: the 26 MHz system clock \[C:fw: (19, 2) for 164.67 MHz, the descriptors' formula\].
const DSP_PLL_REF_HZ: u32 = 26_000_000;
/// The PLLs' settle time \[S: the UPP node's\].
const PLL_SETTLE_TICKS: u32 = 64;
/// The CBUS's clock \[S: the UPP boards' 1 MHz; the 6230's is unread\].
const CBUS_HZ: u32 = 1_000_000;

fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// The part at the point `want` picks, with what `want` read there; `None` when none attaches, refused when two do.
fn at<T>(
    n: &ResolvedNode,
    what: &str,
    mut want: impl FnMut(&TikuPoint) -> Option<T>,
) -> Result<Option<(&'static Part, T)>, NodeRefusal> {
    let mut found = None;
    for p in n.node.parts.iter().copied() {
        for a in p.attach {
            if let Attach::Tiku(t) = a
                && let Some(v) = want(t)
            {
                if found.is_some() {
                    return Err(err(format!(
                        "{what}: two parts attach there, and the TIKU node models one"
                    )));
                }
                found = Some((p, v));
            }
        }
    }
    Ok(found)
}

/// What is fitted at a part's position: its default part, `None` when the position is empty.
fn fitted(p: &Part, what: &str) -> Result<Option<PartRef>, NodeRefusal> {
    match p.fit {
        Fitment::NotFitted => Ok(None),
        fit => fit
            .default_part()
            .map(Some)
            .ok_or_else(|| err(format!("{what}: the fitment's default names none of its alternatives"))),
    }
}

/// A fact the machine needs, or a refusal with its reason ([`Fact::require`]).
fn need<T: FactValue>(f: &Fact<T>, what: &'static str) -> Result<T, NodeRefusal> {
    f.require(what).map_err(|m| err(m.to_string()))
}

/// What the assembly asks of a board without building its node.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BoardFacts {
    /// The board's id.
    pub board_id: &'static str,
    /// The NOR's size: a die's length in bytes.
    pub nor_bytes: usize,
    /// Where chip select 0 decodes it.
    pub flash_base: u32,
    /// Its ids from the identify sequence: manufacturer, device, extended.
    pub nor_jedec: NorJedec,
    /// The IrDA transceiver's part name; `None` where none is fitted.
    pub ir: Option<&'static str>,
}

/// The board facts of the resolved node `n`.
///
/// # Errors
///
/// [`NodeRefusal`]: a fact the machine needs is unknown.
pub fn board_facts(n: &ResolvedNode) -> Result<BoardFacts, NodeRefusal> {
    let c = nor_config(n)?;
    Ok(BoardFacts {
        board_id: n.board.id,
        nor_bytes: c.image_bytes,
        flash_base: c.base,
        nor_jedec: c.nor.jedec,
        // one wrongly fitted is refused where the node is built
        ir: ir_part(n).ok().flatten().map(|(part, _)| part.name),
    })
}

/// The NOR attach's configuration, from the die fitted at chip select 0.
fn nor_config(n: &ResolvedNode) -> Result<NorAttachConfig, NodeRefusal> {
    const NOR: &str = "the NOR interface";
    let (part, base) = at(n, NOR, |p| match p {
        TikuPoint::Nor { base } => Some(*base),
        _ => None,
    })?
    .ok_or_else(|| err("no part attaches at the NOR interface"))?;
    let pkg = match fitted(part, NOR)? {
        Some(PartRef::Mem(pkg)) => pkg,
        Some(_) => return Err(err("the part at the NOR interface is no memory package")),
        None => return Err(err("nothing is fitted at the NOR interface")),
    };
    let die = pkg
        .nor
        .ok_or_else(|| err("the package at the NOR interface carries no NOR die"))?;
    let g = die.geometry;
    let regions = need(&g.regions, "the NOR die's sector map")?;
    if regions.len() > NOR_MAX_REGIONS {
        return Err(err(format!(
            "the NOR die's sector map: {} regions, and the NOR model holds {NOR_MAX_REGIONS}",
            regions.len()
        )));
    }
    let mut table = [NorRegion::default(); NOR_MAX_REGIONS];
    for (slot, r) in table.iter_mut().zip(regions) {
        *slot = NorRegion {
            first_off: r.first_off,
            sector_bytes: r.sector_bytes,
            count: r.count,
        };
    }
    let total = need(&g.total_bytes, "the NOR die's size")?;
    let bank = need(&g.bank_bytes, "the NOR die's bank size")?;
    let geom = NorGeometry::new(g.title, &table[..regions.len()], total, bank);
    let j = need(&die.jedec, "the NOR die's id")?;
    let t = die.timing;
    let timing = NorTiming {
        basis: die.title,
        program_ns: need(&t.program_ns, "the NOR die's word program time")?,
        erase_us: need(&t.erase_us, "the NOR die's sector erase time")?,
        erase_small_us: need(&t.erase_small_us, "the NOR die's parameter-sector erase time")?,
        suspend_ns: need(&t.suspend_ns, "the NOR die's erase-suspend latency")?,
    };
    let mut nor = NorConfig {
        name: "nor",
        geom,
        jedec: NorJedec {
            mfr: j.mfr,
            dev: j.dev,
            ext: j.ext,
        },
        master_per_tick: TPS,
        order: CellOrder::Le,
        ..NorConfig::default()
    };
    nor.set_ticks(NorTiming::ticks(Some(&timing), TIME_BASE.step_hz()));
    Ok(NorAttachConfig {
        nor,
        cmdset_explicit: false,
        base: need(&base, "the NOR's base")?,
        size: total,
        alias_base: 0,
        exec_ok: true,
        widths: 0,
        region_name: Some("flash"),
        alias_name: None,
        // the memory's fold, in both of its modes (`crate::clock`)
        ws_async: crate::clock::FOLD_WS,
        ws_burst: crate::clock::FOLD_WS,
        burst_at_reset: false,
        image_bytes: total as usize,
    })
}

/// The SDRAM: its base and bytes, from the part fitted at the SDRAM interface.
fn sdram(n: &ResolvedNode) -> Result<(u32, u32), NodeRefusal> {
    const SDRAM: &str = "the SDRAM interface";
    let (part, base) = at(n, SDRAM, |p| match p {
        TikuPoint::Sdram { base } => Some(*base),
        _ => None,
    })?
    .ok_or_else(|| err("no part attaches at the SDRAM interface"))?;
    let pkg = match fitted(part, SDRAM)? {
        Some(PartRef::Mem(pkg)) => pkg,
        Some(_) => return Err(err("the part at the SDRAM interface is no memory package")),
        None => return Err(err("nothing is fitted at the SDRAM interface")),
    };
    let ram = pkg
        .ram
        .ok_or_else(|| err("the package at the SDRAM interface carries no RAM die"))?;
    let bytes = need(&ram.bytes, "the SDRAM's size")?;
    Ok((need(&base, "the SDRAM's base")?, bytes))
}

/// The companion's model and the board's A/D readings.
fn companion(n: &ResolvedNode) -> Result<(Backend, Vec<(u8, u16)>), NodeRefusal> {
    let c = n.node.companion().ok_or_else(|| err("the node names no companion"))?;
    let CompanionFacts::Uem(_) = c.part.facts else {
        return Err(err("the node's companion is no UEM"));
    };
    let model = need(&c.part.model, "the companion's model")?;
    let backend = Backend::from_model_key(model.0)
        .ok_or_else(|| err(format!("no power chip model {:?} in this build", model.0)))?;
    let ngfxe_desc::CompanionSetup::Uem(setup) = c.setup else {
        return Err(err("the board records no setup of its companion"));
    };
    Ok((backend, setup.adc.iter().map(|r| (r.channel, r.value)).collect()))
}

/// The power chip's setup, which the board records.
fn uem_setup(n: &ResolvedNode) -> Result<&'static ngfxe_desc::companion::uem::UemSetup, NodeRefusal> {
    match n
        .node
        .companion()
        .ok_or_else(|| err("the node names no companion"))?
        .setup
    {
        ngfxe_desc::CompanionSetup::Uem(setup) => Ok(setup),
        _ => Err(err("the board records no setup of its companion")),
    }
}

/// How loud the board's sounds play: the code each one's way out has with its setting at the default
/// (`ngfxe_desc::companion::uem::VolumeRef`), and how loud the earpiece is heard.
fn volume(n: &ResolvedNode) -> Result<Volume, NodeRefusal> {
    let of = |r: &ngfxe_desc::companion::uem::VolumeRef| {
        Ok(SoundOut {
            output: output(r.output),
            mic: need(&r.mic, "whether a sound's microphone converter is on")?,
            code: need(&r.code, "a sound's amplifier code at its default")?,
        })
    };
    let setup = uem_setup(n)?;
    Ok(Volume {
        defaults: setup.volume.iter().map(of).collect::<Result<_, NodeRefusal>>()?,
        earpiece_below_db: setup
            .earpiece_below_db
            .as_ref()
            .map_or(Ok(0), |f| need(f, "how loud the earpiece is heard"))?,
    })
}

/// A way out as the companion's model names it.
const fn output(o: SoundOutput) -> Output {
    match o {
        SoundOutput::Ear => Output::Ear,
        SoundOutput::Hf => Output::Hf,
        SoundOutput::Xear => Output::Xear,
        SoundOutput::Pa => Output::Pa,
        SoundOutput::Loudspeaker => Output::Loudspeaker,
    }
}

/// The FM radio at the volume it starts with, a row a way out (`ngfxe_desc::companion::uem::RadioRef`).
fn fm_starts(n: &ResolvedNode) -> Result<Box<[RadioRef]>, NodeRefusal> {
    let of = |r: &ngfxe_desc::companion::uem::RadioRef| {
        Ok(RadioRef {
            out: RadioOut {
                output: output(r.output),
                input: r
                    .input
                    .as_ref()
                    .map(|f| need(f, "the radio's input amplifier's code at its default"))
                    .transpose()?,
                code: need(&r.code, "the radio's output amplifier's code at its default")?,
            },
            below_db: need(&r.below_db, "how loud the radio plays at its default")?,
        })
    };
    uem_setup(n)?.radio.iter().map(of).collect()
}

/// The current gauge at its CBUS device, where the board fits one: ZOCUS's register file.
fn zocus(n: &ResolvedNode) -> Result<Option<Zocus>, NodeRefusal> {
    const GAUGE: &str = "the current gauge";
    let Some((part, device)) = at(n, GAUGE, |p| match p {
        TikuPoint::Cbus { device } => Some(*device),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, GAUGE)? {
        None => Ok(None),
        Some(PartRef::CurrentGauge(g)) => {
            let model = need(&g.model, "the current gauge's model")?;
            if model.0 != ngfxe_part_power::zocus::MODEL_KEY {
                return Err(err(format!("no current gauge model {:?} in this build", model.0)));
            }
            Ok(Some(Zocus::new(need(&device, "the current gauge's CBUS device")?)))
        }
        Some(_) => Err(err("the part on the CBUS is not a current gauge")),
    }
}

/// The part and pins of the point carrying `carries` (`what` names it in refusals); `None` where the board has none.
fn pins(
    n: &ResolvedNode,
    carries: PinUse,
    what: &'static str,
) -> Result<Option<(&'static Part, &'static [TikuPin])>, NodeRefusal> {
    let Some((part, pins)) = at(n, what, |p| match p {
        TikuPoint::Pins { carries: c, pins } if *c == carries => Some(*pins),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    Ok(Some((part, need(&pins, "a part's pin list")?)))
}

/// Pin `k`'s line on `bank` (numbered across its banks of 32), or a refusal naming `what`.
fn pin_of(pins: &[TikuPin], k: usize, bank: TikuBank, what: &str) -> Result<u32, NodeRefusal> {
    match pins.get(k) {
        Some(p) if p.bank == bank => Ok(u32::from(p.line)),
        Some(_) => Err(err(format!("{what} is on a bank this node does not wire it from"))),
        None => Err(err(format!("{what} is not among the part's pins"))),
    }
}

/// The FM tuner on GPIO pins 0-3 (write enable, clock, data, bus enable), where the board fits one; its off-air status
/// bytes are the part's, its stations `ngfxe_part_wireless::air`'s.
fn tuner(n: &ResolvedNode) -> Result<Option<TunerPins>, NodeRefusal> {
    const FM: &str = "the FM tuner";
    let Some((part, p)) = pins(n, PinUse::Fm, FM)? else {
        return Ok(None);
    };
    let fm = match fitted(part, FM)? {
        None => return Ok(None),
        Some(PartRef::Fm(fm)) => fm,
        Some(_) => return Err(err("the part on the FM tuner's pins is not an FM tuner")),
    };
    let gpio = TikuBank::Gpio;
    let wr = pin_of(p, 0, gpio, "the FM tuner's write enable")?;
    let clk = pin_of(p, 1, gpio, "the FM tuner's clock")?;
    let data = pin_of(p, 2, gpio, "the FM tuner's data")?;
    let enable = pin_of(p, 3, gpio, "the FM tuner's bus enable")?;
    let cfg = TunerConfig {
        write_level: need(&fm.write_level, "the FM tuner's write level")? != 0,
        // the bus on while its enable is high [C:fw: 05.50 raises it around every exchange, 0x71BF2]
        enable_level: true,
        status: need(&fm.status, "the FM tuner's read-frame status bytes")?,
        air: ngfxe_part_wireless::air::read_frame,
    };
    // every line starts low: GPIO latches cleared, lines undriven
    Ok(Some(TunerPins {
        tuner: Tea5767::new(&cfg, Default::default(), false),
        wr,
        clk,
        data,
        enable,
    }))
}

/// The IrDA transceiver and its pins, where the board fits one.
fn ir_part(n: &ResolvedNode) -> Result<Option<(&'static IrPart, &'static [TikuPin])>, NodeRefusal> {
    const IR: &str = "the IrDA transceiver";
    let Some((part, p)) = pins(n, PinUse::Ir, IR)? else {
        return Ok(None);
    };
    match fitted(part, IR)? {
        None => Ok(None),
        Some(PartRef::Ir(ir)) => Ok(Some((ir, p))),
        Some(_) => Err(err(
            "the part on the IrDA transceiver's pins is not an IrDA transceiver",
        )),
    }
}

/// The IrDA transceiver's shutdown on a GENIO pin, where the board fits one (receive and transmit are the
/// controller's pads).
fn ir(n: &ResolvedNode) -> Result<Option<IrPins>, NodeRefusal> {
    let Some((_, p)) = ir_part(n)? else {
        return Ok(None);
    };
    Ok(Some(IrPins {
        part: Cim50m5a::SD_HIGH,
        sd: pin_of(p, 2, TikuBank::Genio, "the IrDA transceiver's shutdown")?,
    }))
}

/// The GENIO pin that lets the USB pull-up reach D+ where the board fits a USB transceiver ([`crate::usb`]); `None`
/// where it has none.
fn usb(n: &ResolvedNode) -> Result<Option<u32>, NodeRefusal> {
    const USB: &str = "the USB transceiver";
    let Some((part, p)) = at(n, USB, |t| match t {
        TikuPoint::Usb { control } => Some(*control),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, USB)? {
        None => Ok(None),
        // full speed both ways, with nothing of its own to model
        Some(PartRef::UsbTransceiver(_)) => {
            let p = need(&p, "the USB transceiver's control pins")?;
            pin_of(p, 1, TikuBank::Genio, "the USB pull-up's enable").map(Some)
        }
        Some(_) => Err(err("the part on the USB block's pins is not a USB transceiver")),
    }
}

/// The Bluetooth module on its GENIO pins, where the board fits one: the list's order is the schematics' (host wake-up
/// GENIO12, wake-up 13, reset 15, CTS 16, the UART's receive and transmit 20 and 21, RTS 22; the PCM link's GPIOs
/// after), the UART itself the accessory block's third port.
fn bluetooth(n: &ResolvedNode) -> Result<Option<Box<crate::bluetooth::Bt>>, NodeRefusal> {
    const BT: &str = "the Bluetooth module";
    let Some((part, p)) = pins(n, PinUse::Bluetooth, BT)? else {
        return Ok(None);
    };
    let bt = match fitted(part, BT)? {
        None => return Ok(None),
        Some(PartRef::Bluetooth(bt)) => bt,
        Some(_) => return Err(err("the part on the Bluetooth pins is not a Bluetooth module")),
    };
    let model = need(&bt.model, "the Bluetooth module's model")?;
    if model.0 != ngfxe_part_wireless::bc213143a::MODEL_KEY {
        return Err(err(format!("no Bluetooth module model {:?} in this build", model.0)));
    }
    let genio = TikuBank::Genio;
    Ok(Some(Box::new(crate::bluetooth::Bt::new(crate::bluetooth::BtPins {
        host_wake: pin_of(p, 0, genio, "the Bluetooth module's host wake-up line")?,
        wake: pin_of(p, 1, genio, "the Bluetooth module's wake-up line")?,
        reset: pin_of(p, 2, genio, "the Bluetooth module's reset")?,
        cts: pin_of(p, 3, genio, "the Bluetooth module's CTS")?,
        rts: pin_of(p, 6, genio, "the Bluetooth module's RTS")?,
    }))))
}

/// The camera's sensor on its GENIO pins, where the board fits one and the run one (`--camera none` fits none), with
/// the run's scene in front of it.
fn camera(n: &ResolvedNode, scene: Option<&ngfxe_part_camera::Scene>) -> Result<crate::camera::Fitted, NodeRefusal> {
    const CAMERA: &str = "the camera port";
    let Some((part, (i2c, shutdown))) = at(n, CAMERA, |p| match p {
        TikuPoint::Ccp { i2c, shutdown, .. } => Some((*i2c, *shutdown)),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    let module = match fitted(part, CAMERA)? {
        None => return Ok(None),
        Some(PartRef::CameraModule(m)) => m,
        Some(_) => return Err(err("the part on the camera port is not a camera module")),
    };
    let sensor = need(&module.sensor, "the camera module's sensor")?;
    if sensor != ngfxe_part_camera::tcm8100::NAME {
        return Err(err(format!("no camera sensor {sensor:?} in this build")));
    }
    let [scl, sda] = need(&i2c, "the camera's bus")?;
    let pins = [scl, sda, need(&shutdown, "the camera's shutdown")?];
    if pins.iter().any(|p| p.bank != TikuBank::Genio) {
        return Err(err(
            "the camera's bus or shutdown is on a bank this node does not wire it from",
        ));
    }
    let lines = pins.map(|p| u32::from(p.line));
    Ok(scene.map(|s| Box::new(crate::camera::CameraPins::new(lines, s.clone()))))
}

/// The panel on the display port, where the board fits one: the maker's controller by display model key, the glass's
/// view, and the reset (GENIO) and tearing (GPIO) lines.
fn panel(n: &ResolvedNode) -> Result<Option<Box<PanelOnDif>>, NodeRefusal> {
    const DIF: &str = "the display port";
    let Some((part, (view, reset, tearing))) = at(n, DIF, |p| match p {
        TikuPoint::Dif { view, reset, tearing } => Some((*view, *reset, *tearing)),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    let p = match fitted(part, DIF)? {
        None => return Ok(None),
        Some(PartRef::Panel(p)) => p,
        Some(_) => return Err(err("the part on the display port is not a display module")),
    };
    let model = need(&p.model, "the panel's display model")?;
    let desc = ngfxe_part_display::panel::parallel_panel_by_name(model.0).ok_or_else(|| {
        err(format!(
            "no panel of the display port answers the display model {:?}",
            model.0
        ))
    })?;
    let v = need(&view, "the controller cells the glass shows")?;
    let view = ngfxe_part_display::LcdView {
        org_row: v.org_row,
        org_col: v.org_col,
        rows: v.rows,
        cols: v.cols,
    };
    let lcd = Lcd::new(desc, &view).map_err(|e| err(format!("the panel's view: {e:?}")))?;
    let pin = |f: &Fact<TikuPin>, bank: TikuBank, what: &'static str| -> Result<u32, NodeRefusal> {
        let p = need(f, what)?;
        if p.bank != bank {
            return Err(err(format!("{what} is on a bank this node does not wire it from")));
        }
        Ok(u32::from(p.line))
    };
    Ok(Some(Box::new(PanelOnDif {
        lcd,
        bus: Parallel8080::new(),
        reset: pin(&reset, TikuBank::Genio, "the panel's reset")?,
        tearing: pin(&tearing, TikuBank::Gpio, "the panel's tearing line")?,
    })))
}

/// The power-up loop tests' wiring (the UPP's `ngfxe_ip_upp::stwire`) from the die's connection-test lines
/// (`testif_lines`, the `FIFCTLR` lines), the node's nets to the UEME, the UEME's loops and the backup cell's status
/// bits. `None` where the board has no net; refused where two nets carry one MBUS line.
fn stwire(n: &ResolvedNode) -> Result<Option<(PinWiring, StatusBits)>, NodeRefusal> {
    let mut net = Vec::new();
    let (mut mbus_tx, mut mbus_rx) = (None, None);
    for l in n.node.links {
        let LinkKind::Net(role) = l.kind else { continue };
        let (Endpoint::Soc(upp_pin), Endpoint::Companion(0, peer_pin)) = (l.a, l.b) else {
            return Err(err(
                "a self-test net that does not join a pin of the die to its companion's",
            ));
        };
        net.push(PwNet { upp_pin, peer_pin });
        let slot = match role {
            NetRole::Signal => continue,
            NetRole::MbusTx => &mut mbus_tx,
            NetRole::MbusRx => &mut mbus_rx,
        };
        if slot.replace(upp_pin).is_some() {
            return Err(err("two nets carry one MBUS line, and the wiring has one of each"));
        }
    }
    if net.is_empty() {
        return Ok(None);
    }
    let SocFacts::Tiku(t) = n.silicon().facts else {
        return Err(err("the die has no TIKU facts"));
    };
    let lines = need(&t.testif_lines, "the pin functions' connection-test lines")?;
    let float = need(&t.genio_float_level, "the level an undriven GenIO pad reads")?;
    let c = n.node.companion().ok_or_else(|| err("the node names no companion"))?;
    let CompanionFacts::Uem(u) = c.part.facts else {
        return Err(err("the node's companion is no UEM"));
    };
    let uloops = need(&u.loops, "the companion's self-test loops")?;
    let ngfxe_desc::CompanionSetup::Uem(setup) = c.setup else {
        return Err(err("the board records no setup of its companion"));
    };
    let backup = need(&setup.backup, "the backup cell's status bits")?;
    let line: Vec<PwLine> = lines
        .iter()
        .map(|l| PwLine {
            line: l.line,
            genio: l.genio,
            upp_in: l.upp_in,
            pin: l.pin,
        })
        .collect();
    let loops: Vec<PwLoop> = uloops
        .iter()
        .map(|l| PwLoop {
            from: l.from,
            to: l.to,
            gate: l.gate,
            gate_level: l.gate_level,
            idle: l.idle,
            cond: l
                .conds
                .iter()
                .map(|c| PwCond {
                    reg: c.reg,
                    mask: c.mask,
                    eq: c.eq,
                    device: c.device,
                })
                .collect(),
        })
        .collect();
    let wiring = PinWiring {
        line: line.into(),
        net: net.into(),
        loops: loops.into(),
        mbus_tx,
        mbus_rx,
        uem_status_set: backup.set,
        uem_status_clear: backup.clear,
        genio_float_level: float,
    };
    Ok(Some((wiring, backup)))
}

/// The board's RF die, its two lines and its chain's times.
struct RfChain {
    /// The die; `None` where the board fits none.
    die: Option<ngfxe_part_rf::Helgo>,
    /// Its reset line (a GENIO pin).
    reset: Option<u32>,
    /// The power amplifier's mode line (a GENIO pin).
    pa_mode: Option<u32>,
    /// The transmit lead, quarter bits.
    tx_lead: u64,
    /// The receive delay, quarter bits; `None`: none, and no delay line.
    rx_delay: Option<u16>,
}

/// The RF die on the RF control bus, where the board fits one: its model by key, its version, its chain's transmit lead
/// and receive delay, its reset line and the power amplifier's mode line (GENIO pins). The transmit lead is the MFI's
/// first chain's where the part states none.
fn rf(n: &ResolvedNode) -> Result<RfChain, NodeRefusal> {
    const RF: &str = "the RF control bus";
    let none = RfChain {
        die: None,
        reset: None,
        pa_mode: None,
        tx_lead: ngfxe_ip_upp::mfi::tx::FIRST_SAMPLE,
        rx_delay: None,
    };
    let Some((part, (reset, pa_mode))) = at(n, RF, |p| match p {
        TikuPoint::RfBus { reset, pa_mode } => Some((*reset, *pa_mode)),
        _ => None,
    })?
    else {
        return Ok(none);
    };
    let rf = match fitted(part, RF)? {
        None => return Ok(none),
        Some(PartRef::Rf(rf)) => rf,
        Some(_) => return Err(err("the part on the RF control bus is not an RF die")),
    };
    let model = need(&rf.model, "the RF die's model")?;
    if model.0 != ngfxe_part_rf::helgo::MODEL_KEY {
        return Err(err(format!("no RF die model {:?} in this build", model.0)));
    }
    let version = need(&rf.version, "the RF die's version field")?;
    let quarter_bits = |f: &Option<Fact<u16>>, what: &'static str| f.as_ref().map(|f| need(f, what)).transpose();
    let tx_lead = quarter_bits(&rf.tx_lead, "the radio chain's transmit lead")?.map_or(none.tx_lead, u64::from);
    let rx_delay = quarter_bits(&rf.rx_delay, "the radio chain's receive delay")?;
    let genio = |f: &Fact<TikuPin>, what: &'static str| -> Result<u32, NodeRefusal> {
        let pin = need(f, what)?;
        if pin.bank != TikuBank::Genio {
            return Err(err(format!("{what} is on a bank this node does not wire it from")));
        }
        Ok(u32::from(pin.line))
    };
    let reset = genio(&reset, "the RF die's reset")?;
    let pa_mode = genio(&pa_mode, "the power amplifier's mode line")?;
    Ok(RfChain {
        die: Some(ngfxe_part_rf::Helgo::new(&ngfxe_part_rf::HelgoConfig { version })),
        reset: Some(reset),
        pa_mode: Some(pa_mode),
        tx_lead,
        rx_delay,
    })
}

/// The receive delay of `quarter_bits` (a quarter bit 12 clocks of the CTSI's system clock) in machine ticks on `ctsi`'s
/// clocks. A delay longer than the delay line holds is refused (`ngfxe_subsys_radio::RxDelay::fits`).
fn rx_delay_ticks(quarter_bits: u16, ctsi: &TikuCtsi) -> Result<u64, NodeRefusal> {
    use ngfxe_ip_upp::mfi::{BLOCK_SAMPLES, SAMPLE_SYS_CLOCKS, sample_period};
    let period = |clocks| sample_period(ctsi.ctsi.machine_hz, u64::from(ctsi.ctsi.sys_hz), clocks);
    let ticks = period(12) * u64::from(quarter_bits);
    if !ngfxe_subsys_radio::RxDelay::fits(ticks, period(SAMPLE_SYS_CLOCKS) * BLOCK_SAMPLES as u64) {
        return Err(err(format!(
            "the RF die's receive delay of {quarter_bits} quarter bits is longer than the receive delay line holds"
        )));
    }
    Ok(ticks)
}

/// The die's id at `DMIFIDR`.
fn asic_id(n: &ResolvedNode) -> Result<u16, NodeRefusal> {
    let SocFacts::Tiku(t) = n.silicon().facts else {
        return Err(err("the die has no TIKU facts"));
    };
    need(&t.asic_id, "the die's id")
}

/// The models.
#[expect(
    clippy::large_stack_frames,
    reason = "each model by value on its way into the one box, once a build, none of them large alone"
)]
fn models(
    n: &ResolvedNode,
    cx: &mut Ctx,
    nor: NorAttach,
    nand: StoreId,
    o: &TikuOptions,
    net: Box<dyn Network>,
) -> Result<Box<Devs>, NodeRefusal> {
    let hz = TIME_BASE.step_hz();
    let master = TIME_BASE.master_hz();
    let ctsi =
        TikuCtsi::build(&CtsiConfig::machine(hz), cx.now).map_err(|_| err("the CTSI's clock divider is zero"))?;
    let p = wiring::plls(PLL_SETTLE_TICKS);
    let one = |k: usize| Pll::new(&p[k]).map_err(|_| err("a PLL settles in zero ticks"));
    // with LLE mode, the DSP PLL's DSP side: its rate at a rated lock over the 26 MHz reference
    let dsp_pll = if ngfxe_emu_core::lle::DSP_LLE {
        let lle = PllLleConfig {
            dsp: crate::masters::CDSP,
            ref_hz: DSP_PLL_REF_HZ,
        };
        Pll::with_lle(&p[0], &lle).map_err(|_| err("a PLL settles in zero ticks"))?
    } else {
        one(0)?
    };
    let pll = [dsp_pll, one(1)?, one(2)?];
    Cbus::register(&mut cx.sched, wiring::cb::CBUS).map_err(|e| err(format!("scheduler: {e:?}")))?;
    let (backend, _) = companion(n)?;
    let mut uem = Uem::new(backend, hz).map_err(|e| err(format!("the power chip: {e:?}")))?;
    cx.sched
        .register(wiring::cb::UEM_WDOG, "uem-wdog")
        .map_err(|e| err(format!("scheduler: {e:?}")))?;
    uem.bind_timer(wiring::cb::UEM_WDOG, 0);
    uem.set_destructive(o.run.wdt_strict);
    uem.connect_int(wiring::UEM_INT);
    if let Some(own) = &uem_setup(n)?.mic_gain {
        uem.set_mic_gain(Some(need(&own.call, "the gain of the phone's own microphone")?));
        let clip = own.clip.as_ref();
        uem.set_clip_gain(
            clip.map(|g| need(g, "the microphone's gain in a video clip"))
                .transpose()?,
        );
    }
    let mut uif = Uif::new(&wiring::uif(hz, CBUS_HZ)).map_err(|e| err(format!("the UIF: {e:?}")))?;
    // on every line a set IER bit is a rising edge: 05.50's keypad handler sets a direct key's bit after the press and
    // clears it at the release; the acknowledge clears the ports' six lines (`crate::ports::KBD_ACK_LINES`)
    uif.latch_rises_on_ier([0xFF; 2]);
    uif.set_ack_lines(crate::ports::KBD_ACK_LINES);
    let mut pup = Pup::new();
    pup.wire_lines(wiring::GENIO_LINES);
    let simif = Simif::new(&wiring::simif(hz)).map_err(|_| err("the SIM UART's clock is zero"))?;
    Simif::register(&mut cx.sched, wiring::cb::SIMIF).map_err(|e| err(format!("scheduler: {e:?}")))?;
    let mif = DspMifConfig { asic_id: asic_id(n)? };
    let timers = |k: usize| {
        timer::config(master, wiring::timer(k))
            .map(Counter::new)
            .ok_or_else(|| err("the timers' clock is no domain of the master"))
    };
    let rtcs = || {
        rtc::config(master, None)
            .map(Counter::new)
            .ok_or_else(|| err("the RTCs' clock is no domain of the master"))
    };
    let counters: [Counter; COUNTERS] = [
        timers(0)?,
        timers(1)?,
        timers(2)?,
        timers(3)?,
        timers(4)?,
        rtcs()?,
        rtcs()?,
    ];
    let mut latches = Vec::new();
    for b in BLOCKS {
        if let Answer::Latches(k) = b.answer {
            let status = (k == map::STI_ADSP).then_some(crate::latches::STI_ADSP);
            latches.push(Latches::new(b.name, b.size, status));
        }
    }
    debug_assert_eq!(latches.len(), map::LATCHES);
    let cfg = OsmoConfig::new(map::TRACE_BASE, map::TRACE_STRIDE, map::TRACE_PORTS, TPS)
        .ok_or_else(|| err("the trace window's geometry"))?;
    let (kd, ka) = (crate::masters::CDSP, crate::masters::ADSP);
    // the radio: the board's RF die, and the cell's air when a cell is on the air (`crate::radio`)
    let chain = rf(n)?;
    let rx_delay = chain.rx_delay.map(|qb| rx_delay_ticks(qb, &ctsi)).transpose()?;
    let cell = net.on_air().then(|| {
        let layout = ngfxe_bts::Engine::layout(&*net);
        Box::new(crate::radio::CellAir::new(&layout, &o.air))
    });
    let mfi = Mfi::with_clocks(kd, ctsi.ctsi.machine_hz, u64::from(ctsi.ctsi.sys_hz), chain.tx_lead)
        .with_fsm_facts(crate::radio::MFI_FSM);
    // the two mixers of the phone's two channels (`crate::codec`), with the same sources
    let mixer = || {
        let mut m = Box::new(
            ngfxe_part_audio::Audio::new(u32::try_from(hz).unwrap_or(u32::MAX))
                .map_err(|e| err(format!("the mixer: {e:?}")))?,
        );
        if m.source(crate::codec::SOURCE_NAME) != Some(crate::codec::SOURCE) {
            return Err(err("the mixer's source for the codec interface"));
        }
        if m.source(crate::fm::SOURCE_NAME) != Some(crate::fm::SOURCE) {
            return Err(err("the mixer's source for the FM radio"));
        }
        Ok(m)
    };
    let (audio, side) = (mixer()?, mixer()?);
    // the microphone: a `--mic` file, else the built-in sample or silence (`crate::codec`)
    let mut mic = ngfxe_part_audio::Mic::default();
    if let Some((pcm, rate)) = &o.mic {
        mic.load(pcm, *rate).map_err(|_| err("--mic: not a mono 16-bit PCM"))?;
    }
    let mut d = Box::new(Devs {
        ctsi,
        latch: ResetLatch::new(),
        pll,
        uif,
        pup,
        simif,
        accif: Accif::new(&wiring::accif(hz)),
        sti: TikuSti::new(),
        dspmif: [DspMif::new(&mif), DspMif::new(&mif)],
        mmi: [Lead3Mmi::new(), Lead3Mmi::new()],
        api: [Api::new(kd, None), Api::new(ka, None)],
        rhea: [Rhea::new(kd), Rhea::new(ka)],
        xfer: Xfer::new(),
        hwe: Hwe::new(),
        dsptimer: DspTimer::new(kd),
        dspsio: DspSio::new(kd),
        pcm: PcmPort::new(ka, TIME_BASE.step_hz(), TPS),
        funcif: Funcif::new(),
        tc: Tc::new(),
        c349: Box::new(C349::new()),
        gprscip: Gprscip::new(),
        brain: Brain::new(),
        icv: Icv::new(&wiring::icv_config()),
        ficv: Icv::new(&wiring::ficv_config()),
        sdma: Sdma::new(),
        counters,
        gpio: [Gpio::new(0), Gpio::new(1)],
        mmc: Mmc {
            nets: MmcNets {
                response: Some(wiring::MMC_RESPONSE),
                data: Some(wiring::MMC_DATA),
                word: Some(wiring::MMC_WORD),
            },
            ..Mmc::new()
        },
        ccp: Ccp::new(),
        dif: Dif::new(),
        mfi: Box::new(mfi),
        dbus: Dbus::new(),
        scu: Scu::new(kd),
        coder: ngfxe_ip_upp::coder::Coder::new(kd),
        radio: Box::new(crate::radio::Radio::new(chain.die, chain.reset, chain.pa_mode, cell).with_delay(rx_delay)),
        net,
        sounds: ngfxe_emu_core::surface::SoundStore::default(),
        api_ram: [StoreId(0); 2],
        mail: Default::default(),
        dsps_mail: Default::default(),
        latches,
        uem,
        camera: camera(n, o.camera.as_ref())?,
        tearing: crate::tearing::Tearing::default(),
        pack: crate::battery::pack(n, crate::plugs::levels(n, &[])?.ichar_on, o.battery_permille)?,
        lights: crate::outputs::Lights::of(n)?,
        volume: volume(n)?,
        fm_starts: fm_starts(n)?,
        zocus: zocus(n)?,
        tuner: tuner(n)?,
        ir: ir(n)?,
        bt: bluetooth(n)?,
        vibra: crate::outputs::VibraLine::default(),
        accline: crate::accline::fitted(n, o.accessory, crate::plugs::levels(n, &[])?.detect_out)?,
        usb: Box::new(crate::usb::Usb::new(usb(n)?)),
        panel: panel(n)?,
        stwire: None,
        codec: ngfxe_ip_upp::uif::codec::UifCodec::new(hz),
        stereo: crate::codec::Stereo::default(),
        audio,
        side,
        mic,
        mic_default: o.mic_sample,
        card: o
            .sim
            .card_with_names(sim_names(n.board.connectors).unwrap_or(minisim::NAMES))
            .map_err(err)?,
        slot: None,
        nor,
        nand: NandAdapter::new(NandAdapterConfig::default(), nand),
        osmo: Some(Osmo::new(cfg, !o.run.quiet)),
        refused: None,
        lines: Vec::new(),
        running: 0,
        mcu_quiet: crate::mcu_quiet::ALL_ROWS,
        quiet_counts: (0, 0, 0),
        quiet_row: crate::mcu_quiet::Row::Nor,
        due_moved: 0,
    });
    // LLE mode: the UPP CTSI's DSP half, for its timing engine only, with the C-DSP its master; its mask set and
    // requests stay at reset, unread, since the two DSPs' masks are TIKU's own (known-limitations row
    // `ngfxe-node-tiku::ctsi-dsp-half`)
    if ngfxe_emu_core::lle::DSP_LLE {
        d.ctsi.ctsi.attach_timing_half(kd);
    }
    let dv = &mut *d;
    if let Some(ir) = dv.ir {
        ir.apply(&dv.pup, &mut dv.accif);
    }
    dv.radio.resample(&dv.pup);
    if let Some(c) = dv.camera.as_deref_mut() {
        c.follow(&mut dv.pup, &mut cx.fx);
    }
    dv.usb_follow();
    if let Some((w, backup)) = stwire(n)? {
        dv.stwire = Some(Box::new(StWire::new(w)));
        dv.uem.status_set = backup.set;
        dv.uem.status_clear = backup.clear;
    }
    let fitted = dv.card.is_some();
    dv.simif.attach_card(fitted);
    dv.uem.sim_card_det = fitted;
    if let Some(p) = dv.panel.as_deref_mut() {
        p.lcd.reset_pin(dv.pup.out(p.reset));
        p.drive_tearing(&mut dv.gpio);
    }
    Ok(d)
}

/// The MCU's view: the memories, the NOR's window through its attach, the blocks, the trace window.
fn map_view(f: &mut Fab, sdram_at: (u32, u32)) -> Result<(), NodeRefusal> {
    let ids = f.ids;
    let space = |e: ngfxe_emu_bus::AddError| err(format!("the map: {e:?}"));
    let ram = |name, base, size, store, exec| Region {
        exec_ok: exec,
        backing: Some(Backing { store, offset: 0 }),
        ..Region::new(name, base, size, kind::RAM)
    };
    let (sd_base, sd_bytes) = sdram_at;
    let sd = Sdram::new("sdram", sd_bytes);
    // the memory's fold (`crate::clock`)
    let sdram = Region {
        ws: crate::clock::FOLD_WS,
        ..sd.region(sd_base, ids.sdram, true)
    };
    f.view.add(sdram, &f.stores).map_err(space)?;
    // the boot ROM reads as data; the core runs only its declared entries (crate::bootrom)
    let rom = Region {
        writable: false,
        backing: Some(Backing {
            store: ids.rom,
            offset: 0,
        }),
        ..Region::new("rom", map::ROM_BASE, ROM_BYTES, kind::ROM)
    };
    f.view.add(rom, &f.stores).map_err(space)?;
    // the windows onto the DSPs' blocks: little-endian MCU words over big-endian 32-bit cells; the A-DSP's two pieces
    // are the first two 64 KiB of its block (crate::dsp_views)
    for (name, base, size, store, offset) in [
        ("adsp-lo", map::ADSP_LO, map::ADSP_PIECE, ids.adsp, 0),
        ("cdsp", map::CDSP_WINDOW, map::CDSP_WINDOW_BYTES, ids.cdsp, 0),
        ("adsp-hi", map::ADSP_HI, map::ADSP_PIECE, ids.adsp, map::ADSP_PIECE),
    ] {
        let r = Region {
            layout: Some(Order::Be32),
            backing: Some(Backing { store, offset }),
            ..ram(name, base, size, store, false)
        };
        f.view.add(r, &f.stores).map_err(space)?;
    }
    f.view
        .add(ram("iram", map::IRAM_BASE, IRAM_BYTES, ids.iram, true), &f.stores)
        .map_err(space)?;
    // the API RAMs: MCU halfwords are DSP words, through the node's window (crate::devs::ApiWindow)
    for (name, base, dev) in [
        ("api.c", map::API_CDSP, id::API_RAM[0]),
        ("api.a", map::API_ADSP, id::API_RAM[1]),
    ] {
        let r = Region {
            widths: widths::ALL,
            dev: Some(dev),
            ..Region::new(name, base, map::API_BYTES, kind::MMIO)
        };
        f.view.add(r, &f.stores).map_err(space)?;
    }
    // the NOR's window: its probe write goes through the bus
    {
        let mut bus = Bus {
            views: core::slice::from_mut(&mut f.view),
            view: 0,
            stores: &mut f.stores,
            devs: &mut *f.d,
            ctx: &mut f.cx,
            obs: &mut f.obs,
        };
        NorAttach::attach(&mut bus, |d: &mut Devs| &mut d.nor).map_err(|e| err(format!("the NOR's attach: {e:?}")))?;
    }
    let nand = Region {
        dev: Some(id::NAND),
        ..Region::new("nand", map::NAND_BASE, ngfxe_part_mem::nand::SPAN, kind::MMIO)
    };
    f.view.add(nand, &f.stores).map_err(space)?;
    for (k, b) in BLOCKS.iter().enumerate() {
        let r = Region {
            widths: b.widths,
            dev: Some(ngfxe_emu_bus::DevId(k as u16)),
            ..Region::new(b.name, b.base, b.size, kind::MMIO)
        };
        f.view.add(r, &f.stores).map_err(space)?;
    }
    if let Some(w) = f.d.osmo.as_ref().map(Osmo::config) {
        let r = Region {
            widths: widths::ALL,
            dev: Some(id::OSMO),
            ..Region::new("osmo", w.base(), w.window_size(), kind::MMIO)
        };
        f.view.add(r, &f.stores).map_err(space)?;
    }
    Ok(())
}

/// The NAND's array as a store: the medium laid in its slot, or erased. Another slot still laid once the NOR's is
/// taken, or a NAND of another length, is refused. Out of line for the stack-size lint.
#[inline(never)]
fn nand_store(media: &mut LaidMedia, stores: &mut Stores) -> Result<StoreId, NodeRefusal> {
    let nand = media.take(crate::NAND_SLOT);
    if let Some(m) = media.media.first() {
        return Err(err(format!(
            "a medium is laid in the slot `{}`, which this node lacks (its media: {})",
            m.slot,
            crate::MEDIA.join(", ")
        )));
    }
    NandAdapter::add_array(stores, nand).map_err(err)
}

/// Lays the memories (the NOR with `die`, the NAND's array, the boot ROM's bytes) and makes the models. Out of line,
/// so the NOR's attach stays off the builder's frame (the stack-size lint).
#[inline(never)]
fn memories_and_models(
    n: &ResolvedNode,
    (cx, stores): (&mut Ctx, &mut Stores),
    ids: StoreIds,
    (cfg, die): (NorAttachConfig, Box<[u8]>),
    media: &mut LaidMedia,
    o: &TikuOptions,
    net: Box<dyn Network>,
) -> Result<Box<Devs>, NodeRefusal> {
    let nor = NorAttach::new(cfg, Some(die), stores, ids.nor, id::NOR)
        .map_err(|e| err(format!("NOR attach failed: {e:?}")))?;
    let card = media.take(crate::MMC_SLOT);
    let nand = nand_store(media, stores)?;
    crate::bootrom::lay(stores.bytes_mut(ids.rom));
    let mut d = models(n, cx, nor, nand, o, net)?;
    d.api_ram = [ids.api_c, ids.api_a];
    if let Some(b) = card {
        let image = ngfxe_card::Image::open(&b).map_err(|e| err(format!("the memory card: {e}")))?;
        d.slot = Some(crate::card::CardSlot::new(image, TIME_BASE.step_hz()));
        d.card_supply();
    }
    Ok(d)
}

/// The two DSPs' sides of the fabric (`crate::dsp_views`), C-DSP first; out of the builder's frame.
#[inline(never)]
fn dsps(
    n: &ResolvedNode,
    ids: &StoreIds,
    stores: &Stores,
    sdram: (u32, u32),
) -> Result<Box<[Lead3Instance; 2]>, NodeRefusal> {
    // the DSPs' window onto the SDRAM lies inside it (`dsp_views::SDRAM_WINDOW`)
    if u64::from(sdram.1) < u64::from(dsp_views::SDRAM_WINDOW_AT) + u64::from(dsp_views::SDRAM_WINDOW_BYTES) {
        return Err(err(format!(
            "board {}'s SDRAM ({} bytes) ends before the DSPs' window onto it",
            n.board.id, sdram.1
        )));
    }
    let dsp = |k, iram, block, api| {
        let s = DspStores {
            iram,
            block,
            nor: ids.nor,
            api,
            shared: ids.dsp_shared,
            sdram: (ids.sdram, sdram.0),
        };
        dsp_views::instance(n, k, s, stores)
    };
    Ok(Box::new([
        dsp(dsp_views::CDSP, ids.cdsp_iram, ids.cdsp, ids.api_c)?,
        dsp(dsp_views::ADSP, ids.adsp_iram, ids.adsp, ids.api_a)?,
    ]))
}

/// The fabric of these parts, boxed; out of the builder's frame.
#[inline(never)]
fn fab(
    stores: Stores,
    cx: Ctx,
    d: Box<Devs>,
    obs: Observer<Probes>,
    ids: StoreIds,
    run: Runner,
    dsps: Box<[Lead3Instance; 2]>,
) -> Box<Fab> {
    let view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, VIEW_GEOMETRY);
    Box::new(Fab::new(view, stores, cx, d, obs, ids, run, dsps))
}

impl TikuNode {
    /// Builds the node of `n` on `media`: the board's facts, the stores, the models and the MCU's view, then the core
    /// at the entry as the on-chip boot stage leaves it (the crate docs' boot seam).
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: no die laid, a fact unknown, a block the map refuses.
    pub(crate) fn build(
        n: &ResolvedNode,
        machine: &NodeBuildOptions,
        o: &TikuOptions,
        net: Box<dyn Network>,
        mut media: LaidMedia,
    ) -> Result<TikuNode, NodeRefusal> {
        let die = media
            .take(crate::NOR_SLOT)
            .ok_or_else(|| err("no die is laid on the NOR (the media slot `nor`)"))?;
        let mut stores = Stores::new();
        let mut cx = Ctx::new("tiku");
        let (sd_base, sd_bytes) = sdram(n)?;
        let sd = Sdram::new("sdram", sd_bytes);
        let sdram_store = sd.add_store(&mut stores);
        let cfg = nor_config(n)?;
        if die.len() != cfg.image_bytes {
            return Err(err(format!(
                "the die is {} bytes; board {}'s NOR is {}",
                die.len(),
                n.board.id,
                cfg.image_bytes
            )));
        }
        let ids = StoreIds {
            sdram: sdram_store,
            iram: stores.add_zeroed("iram", IRAM_BYTES as usize),
            cdsp: stores.add_zeroed("cdsp", dsp_views::BLOCK_BYTES[dsp_views::CDSP] as usize),
            adsp: stores.add_zeroed("adsp", dsp_views::BLOCK_BYTES[dsp_views::ADSP] as usize),
            cdsp_iram: stores.add_zeroed("cdsp.iram", dsp_views::IRAM_STORE),
            adsp_iram: stores.add_zeroed("adsp.iram", dsp_views::IRAM_STORE),
            api_c: stores.add_zeroed("api.c", map::API_BYTES as usize),
            api_a: stores.add_zeroed("api.a", map::API_BYTES as usize),
            dsp_shared: stores.add_zeroed("dsp.shared", dsp_views::SHARED_BYTES as usize),
            nor: stores.add_zeroed("nor", cfg.image_bytes),
            rom: stores.add_zeroed("rom", ROM_BYTES as usize),
        };
        // the MCU's memories in one arena, as a translator's soft TLB reaches them: the NOR its owner
        stores
            .make_arena_zeroed(ids.nor, &[ids.sdram, ids.iram])
            .map_err(|e| err(format!("the MCU's arena: {e:?}")))?;
        let d = memories_and_models(n, (&mut cx, &mut stores), ids, (cfg, die), &mut media, o, net)?;
        let probes = Probes::arm(&o.run.probes).map_err(|e| err(format!("{e}")))?;
        let mut obs = Observer::with_probe(probes);
        // a threshold of 0 keeps the detector's default (`polldet::DEFAULT_K`, also the run knobs')
        if o.run.poll_k != 0 {
            obs.poll.k = o.run.poll_k;
        }
        let mut guard = BootGuard::new();
        for &f in &o.run.fold_at {
            guard
                .at(f)
                .map_err(|_| err("--fold-at: a step given twice, or more than 16 steps"))?;
        }
        let run = Runner::new(guard, o.run.watch_pc, o.run.swi_log, o.run.probes.per_step());
        let dsps = dsps(n, &ids, &stores, (sd_base, sd_bytes))?;
        let mut fab = fab(stores, cx, d, obs, ids, run, dsps);
        map_view(&mut fab, (sd_base, sd_bytes))?;
        if let Some(c) = fab.obs.probe.get_mut().and_then(Probe::coverage_mut) {
            c.set_blocks(crate::coverage::blocks());
        }
        // the phone is on from the first step, past its power-up sequence (no earlier state is modelled)
        let (_, adc) = companion(n)?;
        let levels = crate::plugs::levels(n, &adc)?;
        fab.d.uem.apply_board(&mut fab.cx, &levels);
        fab.drain();
        if machine.power_key_held {
            fab.d.uem.power_key_level(true);
        }
        fab.d.uem.reset(ResetKind::PowerOn, &mut fab.cx);
        fab.drain();
        // a kept phone's clock goes on
        if let Some(kept) = &o.rtc {
            fab.d.uem.rtc_restore(fab.cx.now, kept);
        }
        crate::fabric::boot_stage(&mut fab.d.brain);
        fab.cx.fx.set_fault_policy(FaultPolicy::Zero);
        let mut cpu: Box<Arm<Ti925tLe, Fab>> = Box::new(Arm::new());
        // the reset clock until the firmware selects the PLL (`crate::clock`)
        cpu.set_clock(crate::clock::reset());
        cpu.set_reset_entry(crate::ENTRY);
        cpu.reset(crate::ENTRY);
        let mcu = AgentInfo {
            id: AgentId(0),
            master: MasterId::MCU,
            domain: crate::clock::reset(),
            local: Time(0),
        };
        let mut cdsp = AgentInfo {
            id: AgentId(1),
            master: crate::masters::CDSP,
            domain: crate::clock::pll(),
            ..mcu
        };
        cdsp.domain.gate.hold(GateReasons::HOLD);
        let adsp = AgentInfo {
            id: AgentId(2),
            master: crate::masters::ADSP,
            ..cdsp
        };
        // with LLE mode, the two DSPs' agents, their rings' gate at the subsystem's reading (a)
        let agents = crate::dsp::agents();
        if agents.is_some() {
            for d in fab.dsps.iter_mut() {
                d.rings = RingsGate::Run;
            }
        }
        let mut node = TikuNode::of(cpu, fab, agents, [mcu, cdsp, adsp]);
        node.keys = crate::keys::keys(n)?;
        if node.dsps.is_some() {
            let knobs = TikuOptions {
                mic: None,
                mic_sample: false,
                ..o.clone()
            };
            node.fab.beside = Some(Box::new(crate::beside::Beside::new((
                *n,
                NodeBuildOptions {
                    trace: None,
                    ..*machine
                },
                knobs,
            ))));
        }
        node.release_pins();
        node.reset_dsps();
        node.register_sections()?;
        node.refresh_agents();
        Ok(node)
    }
}
