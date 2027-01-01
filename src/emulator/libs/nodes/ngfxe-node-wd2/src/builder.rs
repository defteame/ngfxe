// SPDX-License-Identifier: MPL-2.0

//! [`Wd2Builder`], the WD2 node's builder: the MCU side's machine from the board's facts and the laid boot slot.
//!
//! The core is the die's TI915T (`Arm<Ti915tLe>`: its main id and cache type, a two-instruction regime lag) at the
//! reset vector; each NOR bank is a die of `ngfxe-part-mem`'s model over its part of the boot slot; the SDRAM and the
//! on-chip RAM are memories; the SoC table's rows are answered as [`crate::answer`] says. In LLE mode the DSP's views are
//! built over the stores ([`crate::dsp_views`]) and its agent beside them ([`crate::dsp`]); without it the DSP is held.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_cpu_arm::{Arm, Ti915tLe};
use ngfxe_desc::companion::uem::{SoundOutput, StatusBits, UemSetup, VolumeRef};
use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Bank, Wd2Point};
use ngfxe_desc::{
    Attach, ClockGraph, ClockRole, CompanionFacts, CompanionSetup, DmaLocalMap, DspBody, DspWindow, Endpoint, Fact,
    FactValue, Fitment, KeyWire, LinkKind, NetRole, NorDie, PartRef, PllFormula, PmicInput, ResolvedNode, SocFacts,
};
use ngfxe_emu_bus::{Backing, Bus, DecodeGeometry, Le, Order, Region, View, kind, widths};
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::lle;
use ngfxe_emu_core::{AddrSpace, AgentId, AgentInfo, ClockDomain, Ctx, FaultPolicy, GateReasons, ResetKind, ViewId};
use ngfxe_emu_instruments::isa::IsaTap;
use ngfxe_ip_lead3::dma::LocalMap;
use ngfxe_ip_tiku::tc::Tc;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::ctsi::{self, Ctsi};
use ngfxe_ip_upp::dspmif::{DspMif, DspMifConfig, DspMifLleConfig, R1Rule};
use ngfxe_ip_upp::lead3mmi::Lead3Mmi;
use ngfxe_ip_upp::mfi;
use ngfxe_ip_upp::pll::{Pll, PllLleConfig};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::simif::Simif;
use ngfxe_ip_upp::sti::Sti;
use ngfxe_ip_upp::stwire::{PinWiring, PwCond, PwLine, PwLoop, PwNet, StWire};
use ngfxe_ip_upp::testif::wd2::TestIfWd2;
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::cbus::Cbus;
use ngfxe_ip_wd2::ccp::Ccp;
use ngfxe_ip_wd2::dif::Dif;
use ngfxe_ip_wd2::gpio::Gpio;
use ngfxe_ip_wd2::mmc::Mmc;
use ngfxe_ip_wd2::sysctl::SysCtl;
use ngfxe_ip_wd2::sysicv::SysIcv;
use ngfxe_ip_wd2::systimer::{SysTimerConfig, SysTimers};
use ngfxe_part_camera::Sensor;
use ngfxe_part_mem::nor::geometry::NOR_MAX_REGIONS;
use ngfxe_part_mem::nor::{
    CellOrder, NorAttach, NorAttachConfig, NorConfig, NorGeometry, NorJedec, NorRegion, NorTiming,
};
use ngfxe_part_mem::sdram::Sdram;
use ngfxe_part_power::{Zocus, ZocusConfig};
use ngfxe_part_trace::Osmo;
use ngfxe_parts::nor::fitted_before;
use ngfxe_pmic_uem::Backend;
use ngfxe_pmic_uem::level::{Output, SoundOut, Volume};
use ngfxe_pmic_uem::{BoardLevels, Uem};
use ngfxe_subsys_radio::RxDelay;

use crate::answer::{Answer, answer};
use crate::bluetooth::uart::{Pins, UartBluetooth};
use crate::board::{BoardFacts, RamWindow, board_facts, package};
use crate::catchall::CatchAll;
use crate::codec::Sound;
use crate::config::Wd2Options;
use crate::devs::{ChipReset, Devs, nor_id};
use crate::fabric::{Fab, Memory, TPS};
use crate::gauge::GaugeIrq;
use crate::map::BLOCKS;
use crate::node::Wd2Node;
use crate::outputs::Lights;
use crate::panel::PanelOnDif;
use crate::{TIME_BASE, wiring};

/// The view's capacities: the table's rows, the NOR dies and the memories, over the first 256 MiB.
const VIEW_GEOMETRY: DecodeGeometry = match DecodeGeometry::new(BLOCKS.len() + 8, 0x1000_0000) {
    Some(g) => g,
    None => panic!("the view's capacities are within the bus's ceilings"),
};

pub(crate) fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// A fact the machine needs, or a refusal with its reason ([`Fact::require`]).
pub(crate) fn need<T: FactValue>(f: &Fact<T>, what: &'static str) -> Result<T, NodeRefusal> {
    f.require(what).map_err(|m| err(m.to_string()))
}

/// One board rate drives both the MCU and the system timers. An omitted clock keeps the original rate and board
/// digest. An explicit unknown rate must be resolved before the node can run.
fn clocks(graph: &ClockGraph) -> Result<(ClockDomain, SysTimerConfig), NodeRefusal> {
    let hz = match graph.clock(ClockRole::Mcu) {
        Some(c) => need(&c.hz, "the MCU's clock rate")?,
        None => crate::MCU_HZ,
    };
    let clock = ClockDomain::from_hz(TIME_BASE.master_hz(), hz).ok_or_else(|| err("the MCU's clock is no ratio"))?;
    let timers = wiring::timers(TIME_BASE.master_hz(), hz).ok_or_else(|| err("the timers' clock is no ratio"))?;
    Ok((clock, timers))
}

/// The NOR die at each flash bank, by base, with the id it answers. With `id` ([`Wd2Options::flash_id`]) the die that
/// has it among a position's alternatives and the part of the phone's earlier boards ([`fitted_before`]), else the
/// default with that id.
fn nor_dies(n: &ResolvedNode, id: Option<NorJedec>) -> Result<Vec<(u32, &'static NorDie, NorJedec)>, NodeRefusal> {
    let mut dies = Vec::new();
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            if let Attach::Wd2(Wd2Point::FlashBank { base }) = a {
                let base = need(base, "a flash bank's base")?;
                let at = format!("the flash bank at 0x{base:08X}");
                let asked = id.and_then(|id| {
                    let packages = part.fit.parts().iter().filter_map(|p| match p {
                        PartRef::Mem(package) => Some(*package),
                        _ => None,
                    });
                    packages
                        .flat_map(|p| [Some(p), fitted_before(p)])
                        .filter_map(|p| p?.nor)
                        .find(|d| nor_id_of(d).is_ok_and(|own| own == id))
                });
                let die = match asked {
                    Some(die) => die,
                    None => package(part, &at)?
                        .nor
                        .ok_or_else(|| err(format!("{at}: the package there carries no NOR die")))?,
                };
                dies.push((base, die, id.map_or_else(|| nor_id_of(die), Ok)?));
            }
        }
    }
    Ok(dies)
}

/// The id `die` answers.
fn nor_id_of(die: &NorDie) -> Result<NorJedec, NodeRefusal> {
    let j = need(&die.jedec, "a NOR die's id")?;
    Ok(NorJedec {
        mfr: j.mfr,
        dev: j.dev,
        ext: j.ext,
    })
}

/// The NOR model's configuration of `die` at `base` answering `jedec`, its cells laid little-endian (the core's bus).
fn nor_config(base: u32, die: &NorDie, jedec: NorJedec) -> Result<NorAttachConfig, NodeRefusal> {
    let g = die.geometry;
    let regions = need(&g.regions, "a NOR die's sector map")?;
    if regions.len() > NOR_MAX_REGIONS {
        return Err(err(format!(
            "a NOR die's sector map: {} regions, and the NOR model holds {NOR_MAX_REGIONS}",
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
    let total = need(&g.total_bytes, "a NOR die's size")?;
    let bank = need(&g.bank_bytes, "a NOR die's bank size")?;
    let t = die.timing;
    let timing = NorTiming {
        basis: die.title,
        program_ns: need(&t.program_ns, "a NOR die's word program time")?,
        erase_us: need(&t.erase_us, "a NOR die's sector erase time")?,
        erase_small_us: need(&t.erase_small_us, "a NOR die's parameter-sector erase time")?,
        suspend_ns: need(&t.suspend_ns, "a NOR die's erase-suspend latency")?,
    };
    let mut nor = NorConfig {
        name: "nor",
        geom: NorGeometry::new(g.title, &table[..regions.len()], total, bank),
        jedec,
        // The AMD identification rows continue at words 14 and 15 [C:doc: Am29BDS643G, publication 25692 p. 22,
        // S29NS064J, S29NS-J revision A11 table 8.11; C:fw: the 257E and 267E rows of the 6600's parts list]. Word 3
        // above is a separate register.
        device_words: match (jedec.mfr, jedec.dev) {
            (0x0001, 0x227E) => Some([0x2202, 0x2200]),
            (0x0001, 0x257E) => Some([0x2502, 0x2500]),
            (0x0001, 0x267E) => Some([0x2602, 0x2600]),
            (0x0001, 0x277E) => Some([0x2702, 0x2700]),
            _ => None,
        },
        // the sheets of the boards' dies let a word be programmed while an erase is suspended [D:doc: Samsung
        // K8S6415ET(B)B, Rev 1.1, p. 16; S29NS064J, S29NS-J revision A11]
        suspended_program: true,
        master_per_tick: TPS,
        order: CellOrder::Le,
        ..NorConfig::default()
    };
    nor.set_ticks(NorTiming::ticks(Some(&timing), TIME_BASE.step_hz()));
    Ok(NorAttachConfig {
        nor,
        cmdset_explicit: false,
        base,
        size: total,
        alias_base: 0,
        exec_ok: true,
        widths: 0,
        region_name: Some("flash"),
        alias_name: None,
        // no fold in either of its modes (`crate::FOLD_WS`)
        ws_async: crate::FOLD_WS,
        ws_burst: crate::FOLD_WS,
        burst_at_reset: false,
        image_bytes: total as usize,
    })
}

/// The die's one DSP's API RAM as the descriptor gives it: its MCU and DSP addresses and its bytes, which must be the
/// SoC table's `API` row.
pub(crate) fn api_ram(n: &ResolvedNode) -> Result<DspWindow, NodeRefusal> {
    let d = n
        .silicon()
        .dsps
        .first()
        .ok_or_else(|| err("the die names no DSP (the WD2 node runs one)"))?;
    let DspBody::Lead3Megacell(m) = &d.body else {
        return Err(err(format!("DSP {}'s megacell is not read", d.id)));
    };
    let w = need(&m.api_ram, "the DSP's API RAM")?
        .first()
        .copied()
        .ok_or_else(|| err("the DSP's API RAM: no window"))?;
    let row = BLOCKS
        .iter()
        .find(|b| answer(b) == Answer::Api)
        .and_then(|b| b.span())
        .ok_or_else(|| err("the table has no API RAM"))?;
    if (w.mcu, w.bytes) != (row.base, row.size) {
        return Err(err(format!(
            "the DSP's API RAM: the descriptor's 0x{:08X} + 0x{:X}, the table's 0x{:08X} + 0x{:X}",
            w.mcu, w.bytes, row.base, row.size
        )));
    }
    Ok(w)
}

/// DSPPLL's reference as the DSP's clock formula gives it (LLE mode's DSP side of the PLL).
fn dsp_pll_ref(n: &ResolvedNode) -> Result<u32, NodeRefusal> {
    let d = n
        .silicon()
        .dsps
        .first()
        .ok_or_else(|| err("the die names no DSP (the WD2 node runs one)"))?;
    let PllFormula::RefTimesMultOverDivPlusOne { ref_hz } = need(&d.pll, "the DSP's clock formula")?;
    Ok(ref_hz)
}

/// The board's RF die on the RF control bus, where it fits one, and its chain's times. The part names the register model
/// and version. A Helgo's transmit lead is the first radio chain's: the 7610's bursts are heard with it \[C:run\], and
/// its part's figure was fitted on a later DSP generation. Another die's lead and receive delay are its part's.
fn rf_chain(n: &ResolvedNode) -> Result<crate::devs::RfChain, NodeRefusal> {
    let none = crate::devs::RfChain {
        die: None,
        tx_lead: mfi::tx::FIRST_SAMPLE,
        rx_delay: None,
    };
    let Some(part) = n.node.parts.iter().copied().find(|p| {
        p.attach
            .iter()
            .any(|a| matches!(a, Attach::Wd2(Wd2Point::RfBus { .. })))
    }) else {
        return Ok(none);
    };
    let fitted = match part.fit {
        Fitment::NotFitted => return Ok(none),
        fit => fit
            .default_part()
            .ok_or_else(|| err("the RF die: the fitment's default names none of its alternatives"))?,
    };
    let PartRef::Rf(rf) = fitted else {
        return Err(err("the part on the RF control bus is not an RF die"));
    };
    let model = need(&rf.model, "the RF die's model")?;
    let version = need(&rf.version, "the RF die's version field")?;
    let die = ngfxe_part_rf::RfDie::of(model.0, version)
        .filter(|d| crate::capabilities::RF_MODELS.contains(&d.model_key()))
        .ok_or_else(|| err(format!("no RF die model {:?} in this build", model.0)))?;
    if die.model_key() == ngfxe_part_rf::helgo::MODEL_KEY {
        return Ok(crate::devs::RfChain { die: Some(die), ..none });
    }
    let quarter_bits = |f: &Option<Fact<u16>>, what: &'static str| f.as_ref().map(|f| need(f, what)).transpose();
    let tx_lead = quarter_bits(&rf.tx_lead, "the radio chain's transmit lead")?.map_or(none.tx_lead, u64::from);
    let rx_delay = match quarter_bits(&rf.rx_delay, "the radio chain's receive delay")? {
        None => None,
        Some(qb) => {
            let period = |clocks| mfi::sample_period(TIME_BASE.step_hz(), u64::from(ctsi::SYS_HZ_DEFAULT), clocks);
            let ticks = period(QUARTER_BIT_CLOCKS) * u64::from(qb);
            if !RxDelay::fits(ticks, period(mfi::SAMPLE_SYS_CLOCKS) * mfi::BLOCK_SAMPLES as u64) {
                return Err(err(format!(
                    "the RF die's receive delay of {qb} quarter bits is longer than the receive delay line holds"
                )));
            }
            Some(ticks)
        }
    };
    Ok(crate::devs::RfChain {
        die: Some(die),
        tx_lead,
        rx_delay,
    })
}

/// A quarter bit in clocks of the CTSI's system clock.
const QUARTER_BIT_CLOCKS: u64 = 12;

/// The die's id as DSPMIF answers it (the descriptor's chosen value).
fn asic_id(n: &ResolvedNode) -> Result<u16, NodeRefusal> {
    let SocFacts::Wd2(f) = n.silicon().facts else {
        return Err(err("the die's facts are not a WD2 die's"));
    };
    need(&f.asic_id, "the die's id")
}

/// The power chip's setup on the board.
pub(crate) fn companion_setup(n: &ResolvedNode) -> Result<&'static UemSetup, NodeRefusal> {
    let c = n.node.companion().ok_or_else(|| err("the node names no companion"))?;
    let CompanionSetup::Uem(setup) = c.setup else {
        return Err(err("the board records no setup of its companion"));
    };
    Ok(setup)
}

/// The companion's model and the board's A/D readings (as TIKU's node reads them).
fn companion(n: &ResolvedNode) -> Result<(Backend, Vec<(u8, u16)>), NodeRefusal> {
    let c = n.node.companion().ok_or_else(|| err("the node names no companion"))?;
    let CompanionFacts::Uem(_) = c.part.facts else {
        return Err(err("the node's companion is no UEM"));
    };
    let model = need(&c.part.model, "the companion's model")?;
    let backend = Backend::from_model_key(model.0)
        .ok_or_else(|| err(format!("no power chip model {:?} in this build", model.0)))?;
    let setup = companion_setup(n)?;
    Ok((backend, setup.adc.iter().map(|r| (r.channel, r.value)).collect()))
}

/// The board's sounds at their defaults: the code each one's way out has with its setting there
/// (`ngfxe_desc::companion::uem::VolumeRef`, as TIKU's node reads them), and how loud the earpiece is heard.
fn volume(n: &ResolvedNode) -> Result<Volume, NodeRefusal> {
    let of = |r: &VolumeRef| {
        Ok(SoundOut {
            output: match r.output {
                SoundOutput::Ear => Output::Ear,
                SoundOutput::Hf => Output::Hf,
                SoundOutput::Xear => Output::Xear,
                SoundOutput::Pa => Output::Pa,
                SoundOutput::Loudspeaker => Output::Loudspeaker,
            },
            mic: need(&r.mic, "whether a sound's microphone converter is on")?,
            code: need(&r.code, "a sound's amplifier code at its default")?,
        })
    };
    let setup = companion_setup(n)?;
    Ok(Volume {
        defaults: setup.volume.iter().map(of).collect::<Result<_, NodeRefusal>>()?,
        earpiece_below_db: setup
            .earpiece_below_db
            .as_ref()
            .map_or(Ok(0), |f| need(f, "how loud the earpiece is heard"))?,
    })
}

/// The GenIO line that has the loudspeaker's amplifier on while it is high, where the board fits one behind the power
/// chip's HF output; `None` where it fits none on a pin.
fn loudspeaker_line(n: &ResolvedNode) -> Result<Option<u32>, NodeRefusal> {
    let mut line = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::Pins {
                carries: PinUse::Amplifier,
                pins,
            }) = a
            else {
                continue;
            };
            let Some(PartRef::Amplifier(amp)) = part.fit.default_part() else {
                return Err(err("the part on the amplifier's pin is not a fitted amplifier"));
            };
            if need(&amp.model, "the loudspeaker amplifier's model")?.0 != crate::capabilities::AMPLIFIER_MODEL {
                return Err(err(format!(
                    "no model of the loudspeaker amplifier {:?} in this build",
                    amp.name
                )));
            }
            let &[pin] = need(pins, "the pin on the loudspeaker amplifier's shutdown")? else {
                return Err(err("a loudspeaker amplifier has one pin, its shutdown"));
            };
            if pin.bank != Wd2Bank::Genio || usize::from(pin.line) >= ngfxe_ip_upp::pup::PINS {
                return Err(err("the loudspeaker amplifier's shutdown needs a GenIO pin"));
            }
            if line.replace(u32::from(pin.line)).is_some() {
                return Err(err("two loudspeaker amplifiers on pins, and the WD2 node models one"));
            }
        }
    }
    Ok(line)
}

/// What the board puts on the power chip's A/D inputs: `adc`, its readings with nothing plugged in, and the levels of a
/// charger where one of its keys holds the charger, of a headset where one holds the headset or its button. The levels
/// of a plug no key holds stay 0, the model's word for not given: its readings stay as `adc` or the model has them.
fn board_levels<'a>(n: &ResolvedNode, adc: &'a [(u8, u16)]) -> Result<BoardLevels<'a>, NodeRefusal> {
    let mut levels = BoardLevels {
        adc,
        ..BoardLevels::default()
    };
    let holds = |input: PmicInput| n.key_wires().any(|(_, w)| w == KeyWire::Pmic(input));
    if holds(PmicInput::Charger) {
        let c = &companion_setup(n)?.charger;
        levels.vchar_in = need(&c.vchar_in, "VCHAR with a charger in")?;
        levels.vchar_out = need(&c.vchar_out, "VCHAR with no charger")?;
        levels.ichar_on = need(&c.ichar_on, "ICHAR with the charge switch closed")?;
        levels.ichar_off = need(&c.ichar_off, "ICHAR with the charge switch open")?;
    }
    if holds(PmicInput::Headset) || holds(PmicInput::Hook) {
        let h = &companion_setup(n)?.headset;
        levels.detect_in = need(&h.detect_in, "the accessory line with a headset in")?;
        levels.detect_out = need(&h.detect_out, "the accessory line with nothing plugged in")?;
        levels.hook_open = need(&h.hook_open, "the button's line with nothing plugged in")?;
        levels.hook_up = need(&h.hook_up, "the button's line with the button up")?;
        levels.hook_down = need(&h.hook_down, "the button's line with the button down")?;
    }
    Ok(levels)
}

/// The camera module on its pins, where the board fits one and the run one (`--camera none` fits none), with the run's
/// scene in front of it.
fn camera(n: &ResolvedNode, scene: Option<&ngfxe_part_camera::Scene>) -> Result<crate::camera::Fitted, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            if let Attach::Wd2(Wd2Point::Ccp { i2c, enable, .. }) = a {
                if found.is_some() {
                    return Err(err("two parts attach at the camera port, and the WD2 node models one"));
                }
                found = Some((part, i2c, enable));
            }
        }
    }
    let Some((part, i2c, enable)) = found else {
        return Ok(None);
    };
    let fitted = match part.fit {
        Fitment::NotFitted => return Ok(None),
        fit => fit
            .default_part()
            .ok_or_else(|| err("the camera port: the fitment's default names none of its alternatives"))?,
    };
    let PartRef::CameraModule(module) = fitted else {
        return Err(err("the part on the camera port is not a camera module"));
    };
    let sensor = need(&module.sensor, "the camera module's sensor")?;
    let module = match sensor {
        ngfxe_part_camera::tsb_mx::NAME => scene.map(|s| Sensor::Mx(ngfxe_part_camera::TsbMx::new(s.clone()))),
        ngfxe_part_camera::tcm8100::NAME => scene.map(|s| {
            let module = ngfxe_part_camera::tcm8100::Module::M4858025;
            Sensor::Vga(ngfxe_part_camera::Tcm8100::new(module, s.clone()))
        }),
        _ => return Err(err(format!("no camera sensor {sensor:?} in this build"))),
    };
    let [scl, sda] = need(i2c, "the camera's bus")?;
    let enable = need(enable, "the camera module's enable")?;
    if scl.bank != Wd2Bank::Genio || sda.bank != Wd2Bank::Genio || enable.bank != Wd2Bank::Gpio {
        return Err(err(
            "the camera's bus or enable is on a bank this node does not wire it from",
        ));
    }
    let pins = [u32::from(scl.line), u32::from(sda.line)];
    Ok(module.map(|s| Box::new(crate::camera::CameraPins::new(pins, u32::from(enable.line), s))))
}

/// The current gauge at its CBUS device, where the board fits one: ZOCUS's register file, its identity as the board
/// gives it; and its interrupt where the board wires the pin ([`crate::gauge`]), on a GPIO line with interrupt sources.
pub(crate) fn zocus(n: &ResolvedNode) -> Result<Option<(Zocus, Option<GaugeIrq>)>, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            if let Attach::Wd2(Wd2Point::Cbus { device, id, interrupt }) = a {
                if found.is_some() {
                    return Err(err(
                        "two parts attach at the CBUS's target point, and the WD2 node models one",
                    ));
                }
                found = Some((part, device, id, interrupt));
            }
        }
    }
    let Some((part, device, id, interrupt)) = found else {
        return Ok(None);
    };
    let fitted = match part.fit {
        Fitment::NotFitted => return Ok(None),
        fit => fit
            .default_part()
            .ok_or_else(|| err("the current gauge: the fitment's default names none of its alternatives"))?,
    };
    let PartRef::CurrentGauge(g) = fitted else {
        return Err(err("the part on the CBUS is not a current gauge"));
    };
    let model = need(&g.model, "the current gauge's model")?;
    if model.0 != ngfxe_part_power::zocus::MODEL_KEY {
        return Err(err(format!("no current gauge model {:?} in this build", model.0)));
    }
    let line = match interrupt {
        None => None,
        Some(pin) => {
            let pin = need(pin, "the current gauge's interrupt pin")?;
            if pin.bank != Wd2Bank::Gpio || pin.line >= crate::keys::GPIO_IRQ_LINES {
                return Err(err(
                    "the current gauge's interrupt is on a pin without interrupt sources on the node",
                ));
            }
            Some(pin.line)
        }
    };
    let gauge = Zocus::build(&ZocusConfig {
        device: need(device, "the current gauge's CBUS device")?,
        id: need(id, "what the current gauge's identity reads on the board")?,
        interrupt: line.is_some(),
    });
    Ok(Some((gauge, line.map(GaugeIrq::new))))
}

/// The Bluetooth module's CBUS device and its interrupt's GenIO pin, where the board fits one there
/// ([`crate::bluetooth`]). A module on pins alone has no point here.
pub(crate) fn bluetooth_place(
    n: &ResolvedNode,
    uem: &Uem,
    gauge: Option<&Zocus>,
) -> Result<Option<(u8, u32)>, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::CbusBluetooth { device, interrupt }) = a else {
                continue;
            };
            if matches!(part.fit, Fitment::NotFitted) {
                continue;
            }
            let Some(PartRef::Bluetooth(module)) = part.fit.default_part() else {
                return Err(err("the Bluetooth CBUS connection needs a fitted Bluetooth module"));
            };
            let model = need(&module.model, "the Bluetooth module's model")?;
            if model.0 != crate::capabilities::BLUETOOTH_MODEL {
                return Err(err(format!("no Bluetooth module model {:?} in this build", model.0)));
            }
            let device = need(device, "the Bluetooth module's CBUS device")?;
            if device >= 8 {
                return Err(err("the Bluetooth module's CBUS device exceeds the three-bit field"));
            }
            if uem.answers(device) || gauge.is_some_and(|g| g.device() == device) {
                return Err(err(
                    "the Bluetooth module shares a CBUS device with the power chip or current gauge",
                ));
            }
            let pin = need(interrupt, "the Bluetooth module's interrupt pin")?;
            if pin.bank != Wd2Bank::Genio || u32::from(pin.line) >= ngfxe_ip_upp::pup::LINE_PINS {
                return Err(err(
                    "the Bluetooth module's interrupt is on a pin without a GenIO interrupt line",
                ));
            }
            if found.replace((device, u32::from(pin.line))).is_some() {
                return Err(err("two Bluetooth modules attach to the CBUS"));
            }
        }
    }
    Ok(found)
}

/// The module at `place` (in a frame of its own: the model is large).
#[inline(never)]
fn bluetooth((device, pin): (u8, u32)) -> Box<crate::bluetooth::Bluetooth> {
    Box::new(crate::bluetooth::Bluetooth::new(device, pin))
}

/// The pins of the Bluetooth chip on GenIO with its UART on the accessory interface's third port, where the board fits one of
/// that model ([`crate::bluetooth::uart`]). The pins' order is [`PinUse::Bluetooth`]'s: the chip's host wake-up line,
/// the host's to it, the reset, the chip's CTS, then the UART's own and the host's RTS.
fn bluetooth_pins(n: &ResolvedNode) -> Result<Option<Pins>, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::Pins {
                carries: PinUse::Bluetooth,
                pins,
            }) = a
            else {
                continue;
            };
            if matches!(part.fit, Fitment::NotFitted) {
                continue;
            }
            let Some(PartRef::Bluetooth(chip)) = part.fit.default_part() else {
                return Err(err("the Bluetooth pins need a fitted Bluetooth chip"));
            };
            if need(&chip.model, "the Bluetooth chip's model")?.0 != crate::capabilities::BLUETOOTH_UART_MODEL {
                continue;
            }
            let pins = need(pins, "the Bluetooth chip's pins")?;
            let at = |k: usize| match pins.get(k) {
                Some(p) if p.bank == Wd2Bank::Genio && u32::from(p.line) < ngfxe_ip_upp::pup::LINE_PINS => {
                    Ok(u32::from(p.line))
                }
                _ => Err(err("a line of the Bluetooth chip's is on no GenIO pin")),
            };
            let pins = Pins {
                host_wake: at(0)?,
                wake: at(1)?,
                reset: at(2)?,
                cts: at(3)?,
                rts: at(6)?,
            };
            if found.replace(pins).is_some() {
                return Err(err("two Bluetooth chips attach to the third port"));
            }
        }
    }
    Ok(found)
}

/// The chip on `pins` (in a frame of its own: the model is large).
#[inline(never)]
fn bluetooth_uart(pins: Pins) -> Box<UartBluetooth> {
    Box::new(UartBluetooth::new(pins, ngfxe_part_wireless::bluecore2::VERSION_TJA4))
}

/// The USB controller on the flash bus with its pins, where the board fits one ([`crate::usb`]).
fn usb(n: &ResolvedNode) -> Result<Option<Box<crate::usb::Usb>>, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::FlashUsb {
                base,
                interrupt,
                reset,
                suspend,
                wakeup,
                vbus,
            }) = a
            else {
                continue;
            };
            if matches!(part.fit, Fitment::NotFitted) {
                continue;
            }
            let Some(PartRef::UsbController(chip)) = part.fit.default_part() else {
                return Err(err("the USB connection on the flash bus needs a fitted USB controller"));
            };
            let model = need(&chip.model, "the USB controller's model")?;
            if model.0 != crate::capabilities::USB_MODEL {
                return Err(err(format!("no USB controller model {:?} in this build", model.0)));
            }
            let base = need(base, "the USB controller's base")?;
            let row = BLOCKS.iter().find(|b| answer(b) == Answer::Usb).and_then(|b| b.span());
            if row.is_none_or(|r| r.base != base) {
                return Err(err(format!(
                    "the USB controller at 0x{base:08X}, where the node's table has no place for one"
                )));
            }
            let pins = crate::usb::Pins::of([interrupt, reset, suspend, wakeup, vbus])?;
            if found.replace(Box::new(crate::usb::Usb::new(pins))).is_some() {
                return Err(err("two USB controllers attach to the flash bus"));
            }
        }
    }
    Ok(found)
}

/// An LP3928 with separate GenIO enables where the board fits one. Otherwise the socket's supply stays on GPIO 1.
pub(crate) fn card_interface(n: &ResolvedNode) -> Result<Option<crate::card::Lp3928>, NodeRefusal> {
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::MmcLp3928 { en1, en2 }) = a else {
                continue;
            };
            if found.is_some() {
                return Err(err("two interfaces attach to the MMC port"));
            }
            if !matches!(part.fit.default_part(), Some(PartRef::MmcInterface(_))) {
                return Err(err("the card's enable lines need a fitted MMC interface"));
            }
            let en1 = need(en1, "the MMC interface's EN1 pin")?;
            let en2 = need(en2, "the MMC interface's EN2 pin")?;
            if en1 == en2
                || [en1, en2]
                    .iter()
                    .any(|p| p.bank != Wd2Bank::Genio || usize::from(p.line) >= ngfxe_ip_upp::pup::PINS)
            {
                return Err(err("the MMC interface's enables need two distinct GenIO pins"));
            }
            found = Some(crate::card::Lp3928 {
                en1: u32::from(en1.line),
                en2: u32::from(en2.line),
            });
        }
    }
    Ok(found)
}

/// The power-up loop tests' wiring (the UPP's `ngfxe_ip_upp::stwire`) from the die's connection-test lines, the node's
/// nets to its UEME, the UEME's loops and the backup cell's status bits, as TIKU's node makes it. `None` where the board
/// has no net; refused where two nets carry one MBUS line.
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
    let SocFacts::Wd2(f) = n.silicon().facts else {
        return Err(err("the die's facts are not a WD2 die's"));
    };
    let lines = need(&f.testif_lines, "the die's connection-test lines")?;
    let float = need(&f.genio_float_level, "the level an undriven GenIO pad reads")?;
    let c = n.node.companion().ok_or_else(|| err("the node names no companion"))?;
    let CompanionFacts::Uem(u) = c.part.facts else {
        return Err(err("the node's companion is no UEM"));
    };
    let uloops = need(&u.loops, "the companion's self-test loops")?;
    let CompanionSetup::Uem(setup) = c.setup else {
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

/// The NOR dies' stores and sizes, in base order.
type Banks = Vec<(ngfxe_emu_core::StoreId, u32)>;

/// The power chip the board's companion names, its watchdog on the scheduler (in a frame of its own: the model is
/// large).
fn power_chip(n: &ResolvedNode, cx: &mut Ctx, o: &Wd2Options) -> Result<Box<Uem>, NodeRefusal> {
    let (backend, _) = companion(n)?;
    let mut uem = Box::new(Uem::new(backend, TIME_BASE.step_hz()).map_err(|e| err(format!("the power chip: {e:?}")))?);
    cx.sched
        .register(wiring::cb::UEM_WDOG, "uem-wdog")
        .map_err(|e| err(format!("scheduler: {e:?}")))?;
    uem.bind_timer(wiring::cb::UEM_WDOG, 0);
    uem.set_destructive(o.run.wdt_strict);
    uem.connect_int(wiring::UEM_INT);
    // the microphones as the phone selects them, where the board records its own one's gain
    if let Some(own) = &companion_setup(n)?.mic_gain {
        uem.set_mic_gain(Some(need(&own.call, "the gain of the phone's own microphone")?));
        let clip = own.clip.as_ref();
        uem.set_clip_gain(
            clip.map(|g| need(g, "the microphone's gain in a video clip"))
                .transpose()?,
        );
    }
    Ok(uem)
}

/// UIF with its CBUS master on the scheduler, its keypad's six rows and their latches the acknowledge clears
/// ([`crate::keys`]) (in a frame of its own: the model is large).
fn uif(cx: &mut Ctx) -> Result<Box<Uif>, NodeRefusal> {
    Cbus::register(&mut cx.sched, wiring::cb::CBUS).map_err(|e| err(format!("scheduler: {e:?}")))?;
    let mut uif = Box::new(Uif::new(&wiring::uif(TIME_BASE.step_hz())).map_err(|e| err(format!("the UIF: {e:?}")))?);
    uif.set_kbd_rows(crate::keys::KBD_ROWS);
    uif.set_ack_lines(crate::keys::KBD_ACK_LINES);
    Ok(uif)
}

/// The accessory interface (in a frame of its own: the model is large), its infrared ring served from interrupts on a
/// board with a transceiver ([`crate::infrared`]). `empty`: no chip is on its third port, so nothing waits to be sent
/// there (`Accif::set_lport_idle`).
#[inline(never)]
fn accif(infrared: bool, empty: bool) -> Box<Accif> {
    let mut a = Box::new(Accif::new(&wiring::accif(TIME_BASE.step_hz())));
    a.set_lport_idle(empty);
    if infrared {
        a.serve_ir(wiring::IR_SERVED);
    }
    a
}

/// PUP, its MBUS USART's two interrupt lines wired.
fn pup() -> Box<Pup> {
    let mut p = Box::<Pup>::default();
    p.wire_mbus(wiring::MBUS);
    p
}

/// The NOR dies, one a bank in base order, each laid from its part of the boot slot, or its cells left 0 with no image
/// kept where there is no slot ([`Wd2Builder::second`]). In a frame of its own: a die's configuration is large.
#[inline(never)]
fn nor_banks(
    n: &ResolvedNode,
    stores: &mut ngfxe_emu_bus::Stores,
    facts: &BoardFacts,
    slot: Option<&[u8]>,
    id: Option<NorJedec>,
) -> Result<(Vec<NorAttach>, Banks), NodeRefusal> {
    let dies = nor_dies(n, id)?;
    let mut nor = Vec::new();
    let mut banks = Vec::new();
    let mut at = 0usize;
    for (k, b) in facts.banks.iter().enumerate() {
        let &(_, die, jedec) = dies
            .iter()
            .find(|d| d.0 == b.base)
            .ok_or_else(|| err(format!("no NOR die at 0x{:08X}", b.base)))?;
        let cfg = nor_config(b.base, die, jedec)?;
        let n_bytes = b.bytes as usize;
        let image = match slot {
            Some(slot) => {
                let image = slot.get(at..at + n_bytes);
                Some(image.ok_or_else(|| err("the boot slot is shorter than the banks"))?)
            }
            None => None,
        };
        at += n_bytes;
        let store = stores.add_zeroed("nor", n_bytes);
        let att = NorAttach::new(cfg, image.map(Box::from), stores, store, nor_id(k))
            .map_err(|e| err(format!("the NOR die at 0x{:08X}: {e:?}", b.base)))?;
        nor.push(att);
        banks.push((store, b.bytes));
    }
    Ok((nor, banks))
}

/// The blocks only the DSP reaches ([`crate::devs::DspSide`]): the UPP's MFI with the power chip's DBUS target and the
/// noise floor, the UPP's SCU with the board's RF die, the UPP's CODER, the megacell's RHEA bridge and DMA, the MDI's
/// logic over the API RAM's bytes `ram` (in a frame of its own: the blocks are large).
#[inline(never)]
fn dsp_side(
    n: &ResolvedNode,
    o: &Wd2Options,
    ram: &[u8],
    net: &dyn ngfxe_bts::Network,
) -> Result<Option<Box<crate::devs::DspSide>>, NodeRefusal> {
    let layout = crate::mdi::layout(o.mailbox.as_ref(), api_ram(n)?.bytes)
        .map_err(|why| err(format!("the DSP program's MDI layout: {why}")))?;
    let sm = lle::DSP_LLE.then(|| crate::mdi::sm(layout, ram));
    // the cell's air, with a cell on the air and a DSP to hear it
    let cell = (lle::DSP_LLE && net.on_air()).then(|| {
        let layout = ngfxe_bts::Engine::layout(net);
        Box::new(ngfxe_subsys_radio::CellAir::new(&layout, &o.air))
    });
    Ok(Some(Box::new(crate::devs::DspSide::new(
        rf_chain(n)?,
        cell,
        layout,
        sm,
        dma_map(n)?,
    ))))
}

/// The CTSI, with its DSP half (its DSP-side masks and requests) in LLE mode (in a frame of its own: the model is large).
#[inline(never)]
fn ctsi(now: u64) -> Result<Box<Ctsi>, NodeRefusal> {
    let mut c =
        Box::new(Ctsi::build(&wiring::ctsi(TIME_BASE.step_hz()), now).map_err(|_| err("the CTSI's clock is refused"))?);
    if lle::DSP_LLE {
        c.attach_dsp_half(crate::masters::DSP);
    }
    Ok(c)
}

/// The local port's map of the DMA of the die's one DSP, as the descriptor gives it.
fn dma_map(n: &ResolvedNode) -> Result<LocalMap, NodeRefusal> {
    let d = n
        .silicon()
        .dsps
        .first()
        .ok_or_else(|| err("the die names no DSP (the WD2 node runs one)"))?;
    let DspBody::Lead3Megacell(m) = &d.body else {
        return Err(err(format!("DSP {}'s megacell is not read", d.id)));
    };
    Ok(match need(&m.local_map, "the map of the DSP's own DMA")? {
        DmaLocalMap::AroundApi => LocalMap::AroundApi,
        DmaLocalMap::High => LocalMap::High,
    })
}

/// The models, their dies laid from the boot slot.
#[cfg_attr(
    target_pointer_width = "64",
    expect(
        clippy::large_stack_frames,
        reason = "each model by value on its way into the one box, once a build, none of them large alone (under the \
                  limit where a pointer is 32 bits)"
    )
)]
fn devs(
    n: &ResolvedNode,
    cx: &mut Ctx,
    stores: &mut ngfxe_emu_bus::Stores,
    facts: &BoardFacts,
    slot: Option<&[u8]>,
    timers: SysTimerConfig,
    (o, net): (&Wd2Options, Box<dyn ngfxe_bts::Network>),
) -> Result<(Box<Devs>, Banks), NodeRefusal> {
    let (nor, banks) = nor_banks(n, stores, facts, slot, o.flash_id)?;
    // the API RAM, in the DSP's order (crate::api)
    let api_ram = stores.add_zeroed("api-ram", api_ram(n)?.bytes as usize);
    let pll = |cfg| Pll::new(cfg).map_err(|_| err("a PLL settles in zero ticks"));
    let accpll = pll(&wiring::ACCPLL)?;
    // LLE mode: DSPPLL's DSP side, its rate the DSP's clock; DSPMIF's DSP side, its accesses the DSP's own
    let dsppll = if lle::DSP_LLE {
        let cfg = PllLleConfig {
            dsp: crate::masters::DSP,
            ref_hz: dsp_pll_ref(n)?,
        };
        Pll::with_lle(&wiring::DSPPLL, &cfg).map_err(|_| err("a PLL settles in zero ticks"))?
    } else {
        pll(&wiring::DSPPLL)?
    };
    let pll = pll(&wiring::MCUPLL)?;
    let uif = uif(cx)?;
    let uem = power_chip(n, cx, o)?;
    let simif = Simif::new(&wiring::simif(TIME_BASE.step_hz())).map_err(|_| err("the SIM UART's clock is zero"))?;
    Simif::register(&mut cx.sched, wiring::cb::SIMIF).map_err(|e| err(format!("scheduler: {e:?}")))?;
    let mif = DspMifConfig { asic_id: asic_id(n)? };
    let dspmif = if lle::DSP_LLE {
        DspMif::with_lle(
            &mif,
            &DspMifLleConfig {
                dsp: crate::masters::DSP,
                r1_rule: R1Rule::Plain,
            },
        )
    } else {
        DspMif::new(&mif)
    };
    let ctsi = ctsi(cx.now)?;
    // the microphone: a `--mic` file, else the built-in sample or silence (`crate::codec`)
    let mut mic = ngfxe_part_audio::Mic::default();
    if let Some((pcm, rate)) = &o.mic {
        mic.load(pcm, *rate).map_err(|_| err("--mic: not a mono 16-bit PCM"))?;
    }
    let pack = crate::battery::pack(n, board_levels(n, &[])?.ichar_on, o.battery_permille)?;
    let (zocus, gauge_irq) = zocus(n)?.map_or((None, None), |(z, g)| (Some(z), g));
    let bluetooth = bluetooth_place(n, &uem, zocus.as_ref())?.map(bluetooth);
    let mut pup = pup();
    if bluetooth.is_some() {
        pup.wire_lines(wiring::GENIO_LINES);
        pup.wire_rise();
    }
    let ir = crate::infrared::fitted(n)?.map(|(_, pins)| pins);
    let mut bluetooth_uart = bluetooth_pins(n)?.map(bluetooth_uart);
    if let Some(b) = bluetooth_uart.as_deref_mut() {
        pup.wire_lines(wiring::GENIO_LINES);
        pup.wire_low_edges();
        b.power_on(&mut pup);
    }
    let usb = usb(n)?;
    if let Some(u) = usb.as_deref() {
        pup.wire_lines(wiring::GENIO_LINES);
        u.rest(&mut pup);
    }
    let mut d = Box::new(Devs {
        nor,
        tc: Tc::new(),
        sysctl: SysCtl::new(),
        icv: SysIcv::new(),
        ficv: SysIcv::new(),
        timers: SysTimers::new(&timers),
        ctsi,
        chip_reset: ChipReset::default(),
        accif: accif(ir.is_some(), bluetooth_uart.is_none()),
        simif,
        card: o.sim.card().map_err(err)?,
        pup,
        testif: TestIfWd2::new(),
        stwire: None,
        sti: Sti::new(),
        pll,
        dsppll,
        accpll,
        dspmif,
        dsp_hold: ngfxe_ip_upp::dspmif::wd2::McuCtrl2::AT_RESET,
        lead3mmi: Lead3Mmi::new(),
        uif,
        sound: Sound::new(TIME_BASE.step_hz(), volume(n)?).map_err(|e| err(format!("the mixer: {e:?}")))?,
        mic,
        mic_default: o.mic_sample,
        sounds: ngfxe_emu_core::surface::SoundStore::default(),
        loudspeaker: loudspeaker_line(n)?,
        uem,
        pack,
        zocus,
        gauge_irq,
        bluetooth,
        bluetooth_uart,
        usb,
        lights: Lights::of(n)?,
        sdma: Box::default(),
        dif: Dif::new(),
        gpio: Box::new(Gpio::new(0)),
        mmc: Mmc::new(),
        slot: crate::card::CardSlot::new(TIME_BASE.step_hz(), card_interface(n)?),
        ccp: Ccp::new(),
        camera: camera(n, o.camera.as_ref())?,
        ir,
        cols: crate::keys::PinColumns::default(),
        pins: Vec::new(),
        panel: PanelOnDif::new(n)?,
        // its lines printed unless the run is quiet, as on the UPP's boards
        osmo: o.osmo.then(|| Osmo::new(wiring::TRACE, !o.run.quiet)),
        api_ram,
        lle: dsp_side(n, o, stores.bytes(api_ram), &*net)?,
        net,
        catch: CatchAll::new(),
    });
    // the card in the holder, and the power chip's card-detect input, which follows it
    let fitted = d.card.is_some();
    d.simif.attach_card(fitted);
    d.uem.sim_card_det = fitted;
    // the power-up loop tests' wiring where the board has its nets, and the backup cell's bits the power chip shows
    if let Some((mut w, backup)) = wiring(n)? {
        d.testif.mirror(&mut w.testif);
        d.stwire = Some(w);
        d.uem.status_set = backup.set;
        d.uem.status_clear = backup.clear;
    }
    Ok((d, banks))
}

/// The self-test wiring where the board has its nets ([`stwire`]), with the backup cell's bits (in a frame of its own:
/// the wiring is large).
#[inline(never)]
fn wiring(n: &ResolvedNode) -> Result<Option<(Box<StWire>, StatusBits)>, NodeRefusal> {
    Ok(stwire(n)?.map(|(w, backup)| (Box::new(StWire::new(w)), backup)))
}

/// The view: the SDRAM, the on-chip RAM, each row of the table at its place, then the NOR dies' windows.
fn map_view(
    f: &mut Fab,
    board: &BoardFacts,
    sdram_store: ngfxe_emu_core::StoreId,
    sram: ngfxe_emu_core::StoreId,
) -> Result<(), NodeRefusal> {
    let dsp_ram = f.dsp_ram;
    let space = |e| err(format!("the view refused a region: {e:?}"));
    let sd = Sdram::new("sdram", board.sdram.bytes);
    // no fold (`crate::FOLD_WS`)
    let region = Region {
        ws: crate::FOLD_WS,
        ..sd.region(board.sdram.base, sdram_store, true)
    };
    f.view.add(region, &f.mem.stores).map_err(space)?;
    for (k, b) in crate::map::blocks_for(board).enumerate() {
        let Some(s) = b.span() else { continue };
        match answer(&b) {
            Answer::Board => {}
            Answer::Sram => {
                let r = Region {
                    exec_ok: true,
                    backing: Some(Backing { store: sram, offset: 0 }),
                    ..Region::new(b.name, s.base, s.size, kind::RAM)
                };
                f.view.add(r, &f.mem.stores).map_err(space)?;
            }
            Answer::DspMem => {
                // the large RAM's top, the DSP's words in big-endian 32-bit cells (crate::dsp_views); not executable
                if s.size != crate::dsp_views::LARGE_RAM_BYTES - crate::dsp_views::MCU_WINDOW_AT {
                    return Err(err("the DSP memory window is not the large RAM's top"));
                }
                let r = Region {
                    layout: Some(Order::Be32),
                    backing: Some(Backing {
                        store: dsp_ram,
                        offset: crate::dsp_views::MCU_WINDOW_AT,
                    }),
                    ..Region::new(b.name, s.base, s.size, kind::RAM)
                };
                f.view.add(r, &f.mem.stores).map_err(space)?;
            }
            Answer::Rom => {
                // read as a unit reads it; not executable: the fabric fetches a declared entry's code from its own store,
                // and any other fetch stops the run (crate::rom)
                let store = f
                    .mem
                    .stores
                    .add("rom", alloc::vec![crate::rom::FILL; s.size as usize].into_boxed_slice());
                let r = Region {
                    writable: false,
                    backing: Some(Backing { store, offset: 0 }),
                    ..Region::new(b.name, s.base, s.size, kind::ROM)
                };
                f.view.add(r, &f.mem.stores).map_err(space)?;
            }
            a => {
                // a model takes the widths its row records; a catch-all and the API RAM take every width, so each access
                // is logged or kept
                let w = if matches!(a, Answer::CatchAll | Answer::Api) || b.widths == 0 {
                    widths::ALL
                } else {
                    b.widths
                };
                let r = Region {
                    widths: w,
                    dev: Some(ngfxe_emu_bus::DevId(k as u16)),
                    ..Region::new(b.name, s.base, s.size, kind::MMIO)
                };
                f.view.add(r, &f.mem.stores).map_err(space)?;
            }
        }
    }
    let mut bus = Bus {
        views: core::slice::from_mut(&mut f.view),
        view: 0,
        stores: &mut f.mem.stores,
        devs: &mut *f.d,
        ctx: &mut f.cx,
        obs: &mut f.obs,
    };
    let attaches: [fn(&mut Devs) -> &mut NorAttach; 4] = [
        |d| &mut d.nor[0],
        |d| &mut d.nor[1],
        |d| &mut d.nor[2],
        |d| &mut d.nor[3],
    ];
    let n = bus.devs.nor.len();
    if n > attaches.len() {
        return Err(err(format!("{n} NOR dies, and the node attaches {}", attaches.len())));
    }
    for get in attaches.iter().take(n) {
        NorAttach::attach(&mut bus, *get).map_err(|e| err(format!("a NOR die's attach: {e:?}")))?;
    }
    Ok(())
}

/// The DSP's views over the fabric's stores ([`crate::dsp_views`]), the SDRAM's `sdram` with its window `at`, its rings'
/// gate reading (a) ([`crate::dsp`]) (in a frame of its own: the views are large).
#[inline(never)]
fn dsp_views(
    node: &ResolvedNode,
    f: &mut Fab,
    sdram: ngfxe_emu_core::StoreId,
    at: RamWindow,
) -> Result<(), NodeRefusal> {
    let df = crate::dsp_views::facts(node)?;
    if at.bytes < crate::dsp_views::SDRAM_WINDOW_AT + crate::dsp_views::SDRAM_WINDOW_BYTES {
        return Err(err(format!(
            "board {}'s SDRAM ({} bytes) ends before the DSP's window onto it",
            node.board.id, at.bytes
        )));
    }
    let s = crate::dsp_views::DspStores {
        iram: f.mem.stores.add_zeroed("dsp-iram", df.iram_bytes as usize),
        ram40: f
            .mem
            .stores
            .add_zeroed("dsp-ram40", crate::dsp_views::RAM40_BYTES as usize),
        ram: f.dsp_ram,
        api: f.d.api_ram,
        sdram: (sdram, at.base),
        nor: f
            .mem
            .banks
            .first()
            .map(|b| b.0)
            .ok_or_else(|| err("no NOR die at flash 0 for the DSP's flash window"))?,
    };
    let mut d = Box::new(crate::dsp_views::instance(&df, s, &f.mem.stores)?);
    d.rings = ngfxe_subsys_lead3::instance::RingsGate::Run;
    f.dsp = Some(d);
    Ok(())
}

/// The fabric over its memories, boxed (in a frame of its own: it is large).
#[inline(never)]
fn fabric(
    mem: Memory,
    cx: Ctx,
    d: Box<Devs>,
    rom_code: ngfxe_emu_core::StoreId,
    dsp_ram: ngfxe_emu_core::StoreId,
) -> Box<Fab> {
    let view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, VIEW_GEOMETRY);
    Box::new(Fab::new(view, mem, cx, d, rom_code, dsp_ram))
}

/// The WD2 node's builder, in the shape every node crate's builder has ([`ngfxe_emu_core::build`]): the resolved node,
/// the machine's options, the node's knobs ([`Wd2Options`]) and the laid media (the boot slot at [`crate::NOR_SLOT`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Wd2Builder;

impl Wd2Builder {
    /// The WD2 node of `node`.
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: a fact the machine needs is unknown, or the boot slot is not laid or not the banks' size.
    pub fn build(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &Wd2Options,
        net: Box<dyn ngfxe_bts::Network>,
        mut media: LaidMedia,
        accel: &Accel,
    ) -> Result<Wd2Node, NodeRefusal> {
        let nor_bytes = board_facts(node)?.nor_bytes();
        let slot = media
            .take(crate::NOR_SLOT)
            .ok_or_else(|| err(format!("no boot slot is laid at {}", crate::NOR_SLOT)))?;
        if slot.len() != nor_bytes {
            return Err(err(format!(
                "the boot slot is {} bytes, and the board's NOR banks {nor_bytes}",
                slot.len()
            )));
        }
        Self::laid(node, machine, knobs, net, (Some(slot), media), accel)
    }

    /// The second node of a WD2 node (`crate::beside`): the same, its flash with nothing laid on it. Its DSP reads none
    /// of it, and an image is as large as the die.
    pub(crate) fn second(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &Wd2Options,
        net: Box<dyn ngfxe_bts::Network>,
    ) -> Result<Wd2Node, NodeRefusal> {
        Self::laid(
            node,
            machine,
            knobs,
            net,
            (None, LaidMedia::default()),
            &Accel::default(),
        )
    }

    /// The node of a boot slot of the banks' size, or of none.
    fn laid(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &Wd2Options,
        net: Box<dyn ngfxe_bts::Network>,
        (slot, mut media): (Option<Box<[u8]>>, LaidMedia),
        accel: &Accel,
    ) -> Result<Wd2Node, NodeRefusal> {
        let facts = board_facts(node)?;
        let mut stores = ngfxe_emu_bus::Stores::new();
        let mut cx = Ctx::new("wd2");
        let (clock, timers) = clocks(node.board.clocks)?;
        let (mut d, banks) = devs(
            node,
            &mut cx,
            &mut stores,
            &facts,
            slot.as_deref(),
            timers,
            (knobs, net),
        )?;
        drop(slot);
        // a memory card, where the session lays one (crate::card)
        if let Some(b) = media.take(crate::MMC_SLOT) {
            let image = ngfxe_card::Image::open(&b).map_err(|e| err(format!("the memory card: {e}")))?;
            d.slot.lay(image);
        }
        let sdram_store = stores.add_zeroed("sdram", facts.sdram.bytes as usize);
        let sram_span = BLOCKS
            .iter()
            .find(|b| answer(b) == Answer::Sram)
            .and_then(|b| b.span())
            .ok_or_else(|| err("the table has no on-chip RAM"))?;
        let sram_store = stores.add_zeroed("sram", sram_span.size as usize);
        // the MCU's memories in one arena, as a translator's soft TLB reaches them: the first NOR die its owner
        if let Some((&(owner, _), rest)) = banks.split_first() {
            let mut members: Vec<_> = rest.iter().map(|b| b.0).collect();
            members.extend([sdram_store, sram_store]);
            stores
                .make_arena(owner, &members)
                .map_err(|e| err(format!("the MCU's arena: {e:?}")))?;
        }
        let rom_bytes = crate::rom::span()
            .ok_or_else(|| err("the table has no on-chip ROM"))?
            .size as usize;
        let rom_code = stores.add_zeroed("rom-code", rom_bytes);
        crate::rom::lay(stores.bytes_mut(rom_code));
        // the DSP's large RAM, in its order (crate::dsp_views)
        let dsp_ram = stores.add_zeroed("dsp-ram", crate::dsp_views::LARGE_RAM_BYTES as usize);
        let mem = Memory {
            stores,
            banks,
            rams: [sdram_store, sram_store],
        };
        let mut fab = fabric(mem, cx, d, rom_code, dsp_ram);
        map_view(&mut fab, &facts, sdram_store, sram_store)?;
        // the DSP's views over the stores (crate::dsp_views), in every build; LLE mode runs them
        dsp_views(node, &mut fab, sdram_store, facts.sdram)?;
        // the phone on from the first step, past its power-up sequence (as TIKU's node starts it): the board's A/D
        // readings with nothing plugged in, the power chip at power-on, UIF at its reset
        {
            let (_, adc) = companion(node)?;
            let levels = board_levels(node, &adc)?;
            let f = &mut *fab;
            f.d.uem.apply_board(&mut f.cx, &levels);
            f.drain();
            if machine.power_key_held {
                f.d.uem.power_key_level(true);
            }
            f.d.uem.reset(ResetKind::PowerOn, &mut f.cx);
            f.drain();
            // a kept phone's clock goes on
            if let Some(kept) = &knobs.rtc {
                f.d.uem.rtc_restore(f.cx.now, kept);
            }
            f.d.uif.reset_with(&mut f.cx);
            f.drain();
            // the card port's sources as its STATUS stands, nothing running, and the card's supply as its line leaves it
            crate::card::lines(&f.d.mmc, &mut f.cx.fx);
            f.d.card_supply();
            f.d.infrared_power();
            // the camera's bus at rest on its pull-ups, and its port's line (crate::camera)
            let d = &mut *f.d;
            if let Some(c) = d.camera.as_deref_mut() {
                c.follow(&mut d.pup, &mut f.cx.fx);
            }
            d.camera_line(&mut f.cx.fx);
            f.drain();
        }
        fab.cx.fx.set_fault_policy(FaultPolicy::Zero);
        let mut cpu: Box<Arm<Ti915tLe, Fab>> = Box::new(Arm::new());
        cpu.set_clock(clock);
        cpu.set_reset_entry(crate::ENTRY);
        cpu.reset(crate::ENTRY);
        let mcu = AgentInfo {
            id: AgentId(0),
            master: crate::masters::MCU,
            domain: clock,
            local: ngfxe_emu_core::Time(0),
        };
        let mut dsp = AgentInfo {
            id: AgentId(1),
            master: crate::masters::DSP,
            ..mcu
        };
        dsp.domain.gate.hold(GateReasons::HOLD);
        let agent = crate::dsp::DspAgent::new();
        // the part of the large RAM the MCU reaches, watched for the code it writes there (crate::dsp_views). The rest of
        // the memory the DSP runs code from no one else writes, but for the die's cells behind the flash window
        if agent.lead3().is_some() {
            use crate::dsp_views::{LARGE_RAM_BYTES, MCU_WINDOW_AT};
            let len = LARGE_RAM_BYTES - MCU_WINDOW_AT;
            fab.mem.stores.watch(fab.dsp_ram, MCU_WINDOW_AT, len);
        }
        // the MDI's tap, where the DSP runs its own code (crate::mdi)
        if agent.lead3().is_some()
            && let Some(l) = fab.d.lle.as_deref()
        {
            let ram = fab.mem.stores.bytes(fab.d.api_ram);
            fab.tap = Some(crate::mdi::TapState::new(&l.layout, ram, knobs.dsp_log));
        }
        let mut n = Wd2Node::of(cpu, fab, [mcu, dsp], agent);
        // the ISA tap, armed by two of the core's breakpoints at the entries the image's tables name
        if let Some(tap) = knobs.landmarks.as_ref().and_then(IsaTap::of) {
            for entry in [tap.down, tap.up] {
                if !n.break_at(entry) {
                    return Err(err("the ISA tap: the core has no breakpoint free"));
                }
            }
            n.fab.isa = Some(tap);
            n.fab.isa_print = knobs.dsp_log;
        }
        // the board's keys on the node (crate::keys), every one released
        let crate::keys::BoardKeys { keys, cols } = crate::keys::keys(node)?;
        if n.fab.d.usb.is_none() && keys.iter().any(|&(_, l)| l == crate::keys::KeyLine::UsbCable) {
            return Err(err("a key holds the USB cable, and the board has no USB controller"));
        }
        n.fab.d.pins = keys
            .iter()
            .filter_map(|&(_, l)| match l {
                crate::keys::KeyLine::Pin { line } => Some(line),
                _ => None,
            })
            .collect();
        // the current gauge's interrupt line beside them, driven low until the gauge raises it (crate::gauge)
        if let Some(line) = n.fab.d.gauge_irq.as_ref().map(|g| g.line) {
            if n.fab.d.pins.contains(&line) {
                return Err(err(format!(
                    "the current gauge's interrupt shares GPIO {line} with a key"
                )));
            }
            n.fab.d.pins.push(line);
            n.fab.d.gpio.drive(u32::from(line), Some(false));
        }
        n.spawn.clone_from(&accel.spawn);
        n.fab.beside = Some(crate::beside::boxed((node, machine, knobs), accel));
        // an earlier session's profile: its blocks made at first meeting once a switch turns their translator on; one not
        // this firmware's leaves the start cold
        if let Some(p) = &knobs.xlat_profile {
            let _ = n.warm_xlat(p);
        }
        n.fab.d.cols.keys = cols;
        n.keys = keys;
        n.release_keys();
        n.register_sections()?;
        n.refresh_agents();
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use ngfxe_desc::companion::uem::{ChargerLevels, HeadsetLevels};
    use ngfxe_desc::{Board, Clock, ClockSource, Companion, Ev, Key, Keypad, Link, Node};
    use ngfxe_parts::{uem, wd2};

    use super::*;

    /// What a test's board leaves unread.
    const UNREAD: &str = "a test's board";

    #[test]
    fn the_board_clocks_both_the_mcu_and_the_timers() {
        let graph = |clocks| ClockGraph {
            master_hz: Fact::c(TIME_BASE.master_hz(), "ngfxe:a test's board"),
            clocks,
        };
        let rates = |g| clocks(&g).map(|(mcu, timers)| (mcu.ratio(), timers.clock.ratio()));
        assert_eq!(rates(graph(&[])).unwrap(), ((360, 19), (1_440, 19)));
        let fixed = |hz| {
            let mcu = Box::leak(Box::new(Clock {
                id: "mcu",
                role: ClockRole::Mcu,
                hz,
                source: ClockSource::Crystal,
            }));
            graph(Box::leak(Box::new([&*mcu])))
        };
        let hz = |n| Fact::c(n, "ngfxe:a test's board");
        assert_eq!(rates(fixed(hz(104_000_000))).unwrap(), ((45, 2), (90, 1)));
        assert_eq!(rates(fixed(hz(123_500_000))).unwrap(), rates(graph(&[])).unwrap());
        assert!(rates(fixed(hz(0))).is_err());
        assert!(rates(fixed(Fact::Unknown(UNREAD))).is_err());
    }

    /// A charged cell's bits, as the UEM family's boards give them.
    const CHARGED: StatusBits = StatusBits {
        set: 0x0800,
        clear: 0x0020,
    };

    /// The configuration of `die` with its own id.
    fn own_config(base: u32, die: &NorDie) -> Result<NorAttachConfig, NodeRefusal> {
        nor_config(base, die, nor_id_of(die)?)
    }

    #[test]
    fn the_amd_die_has_three_device_words_and_four_small_sectors_at_the_top() {
        use ngfxe_part_mem::nor::geometry::sector_of;
        use ngfxe_parts::nor;

        let cfg = own_config(0x0600_0000, nor::NOR_4347287.nor.unwrap()).unwrap();
        assert_eq!((cfg.base, cfg.size), (0x0600_0000, 0x0080_0000));
        assert_eq!((cfg.nor.jedec.mfr, cfg.nor.jedec.dev), (1, 0x277E));
        assert_eq!(cfg.nor.device_words, Some([0x2702, 0x2700]));
        assert_eq!(cfg.nor.geom.bank_bytes, 0x0020_0000);
        for i in 0..127 {
            let base = i * 0x1_0000;
            assert_eq!(sector_of(&cfg.nor.geom, base + 0xFFFF), Some((base, 0x1_0000)));
        }
        for i in 0..4 {
            let base = 0x7F_0000 + i * 0x4000;
            assert_eq!(sector_of(&cfg.nor.geom, base + 0x3FFF), Some((base, 0x4000)));
        }
        assert_eq!(
            (
                cfg.nor.t_program,
                cfg.nor.t_erase,
                cfg.nor.t_erase_small,
                cfg.nor.t_suspend
            ),
            (234, 10_400_000, 5_200_000, 910)
        );
        assert_eq!(sector_of(&cfg.nor.geom, 0x80_0000), None);
        let samsung = own_config(0, &nor::NOR_WD2_128M).unwrap();
        assert_eq!(samsung.nor.device_words, None);
    }

    /// The dies the media drivers keep the user's drive on, by the commands those drivers give \[C:fw: medint.pdd of both
    /// phones\]: while a sector is erased, a read in another bank answers the array and one in the same bank the status;
    /// the erase is suspended for a read there, and resumed; a word goes in after it.
    #[test]
    fn a_drive_is_read_while_a_sector_of_another_bank_is_erased() {
        use ngfxe_emu_bus::Stores;
        use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Time, Width};
        use ngfxe_part_mem::nor::Nor;
        use ngfxe_part_mem::nor::cmd::{DQ3, DQ7};
        use ngfxe_parts::nor;

        /// The erased sector: the drive's second block.
        const SECTOR: u32 = 0x0001_0000;
        /// The unlock cycles' addresses, in the sector's bank.
        const UNLOCK: (u32, u32) = (0x0AAA, 0x0554);

        // the 7610's C: die, and the 6600's four: their banks, and how far the driver takes a bank to reach
        for (die, bank, reach) in [
            (&nor::NOR_WD2_64M, 0x0008_0000, 0x0010_0000),
            (nor::NOR_4347287.nor.unwrap(), 0x0020_0000, 0x0020_0000),
        ] {
            let cfg = own_config(0, die).unwrap().nor;
            assert_eq!(cfg.geom.bank_bytes, bank, "{}", die.title);
            let (erase, latency, word) = (cfg.t_erase, cfg.t_suspend, cfg.t_program);
            let mut stores = Stores::new();
            let store = stores.add_zeroed("nor", cfg.geom.total_bytes as usize);
            let mut n = Nor::new(cfg, &mut stores, store).unwrap();
            for at in [bank - 2, bank, reach, reach + 0x1234] {
                stores.bytes_mut(store)[at as usize..at as usize + 2].copy_from_slice(&0x5AA5u16.to_le_bytes());
            }
            let mut cx = Ctx::new("a drive's die");
            let mut now = 0u64;
            let mut cycle = |n: &mut Nor, stores: &mut Stores, now: u64, off: u32, v: Option<u16>| {
                let kind = if v.is_some() {
                    AccessKind::Write
                } else {
                    AccessKind::Read
                };
                let ac = AccessCtx::harness(Time(now * TPS));
                let a = Access::new(&ac, AddrSpace::Data, off, Width::W16, kind);
                match v {
                    Some(v) => {
                        n.write(&a, u32::from(v), stores, &mut cx.fx);
                        0
                    }
                    None => n.read(&a, stores, &mut cx.fx) as u16,
                }
            };
            for (off, v) in [
                (UNLOCK.0, 0xAA),
                (UNLOCK.1, 0x55),
                (UNLOCK.0, 0x80),
                (UNLOCK.0, 0xAA),
                (UNLOCK.1, 0x55),
                (SECTOR, 0x30),
            ] {
                cycle(&mut n, &mut stores, now, off, Some(v));
            }
            let s = cycle(&mut n, &mut stores, now, SECTOR, None);
            assert_eq!(s & (DQ7 | DQ3), DQ3, "the erase has begun");
            // read on, the erase running
            for at in [bank, reach, reach + 0x1234] {
                assert_eq!(
                    cycle(&mut n, &mut stores, now, at, None),
                    0x5AA5,
                    "{}: 0x{at:X}",
                    die.title
                );
            }
            assert_eq!(
                cycle(&mut n, &mut stores, now, bank - 2, None) & DQ7,
                0,
                "its own bank: the status"
            );
            // suspended for a read in the bank
            now += erase / 2;
            cycle(&mut n, &mut stores, now, SECTOR, Some(0xB0));
            assert_eq!(
                cycle(&mut n, &mut stores, now, SECTOR, None) & DQ7,
                0,
                "within the latency"
            );
            now += latency;
            assert_eq!(cycle(&mut n, &mut stores, now, SECTOR, None) & DQ7, DQ7, "suspended");
            assert_eq!(cycle(&mut n, &mut stores, now, bank - 2, None), 0x5AA5);
            now += erase;
            cycle(&mut n, &mut stores, now, SECTOR, Some(0x30));
            now += erase / 2 - latency - 1;
            assert_eq!(
                cycle(&mut n, &mut stores, now, SECTOR, None) & DQ7,
                0,
                "the rest of its time"
            );
            now += 1;
            assert_eq!(cycle(&mut n, &mut stores, now, SECTOR, None), 0xFFFF, "erased");
            for (off, v) in [
                (UNLOCK.0, 0xAA),
                (UNLOCK.1, 0x55),
                (UNLOCK.0, 0xA0),
                (SECTOR + 0x20, 0x1234),
            ] {
                cycle(&mut n, &mut stores, now, off, Some(v));
            }
            assert_eq!(
                cycle(&mut n, &mut stores, now, SECTOR + 0x20, None) & DQ7,
                DQ7,
                "the word's complement"
            );
            now += word;
            assert_eq!(cycle(&mut n, &mut stores, now, SECTOR + 0x20, None), 0x1234);
        }
        // the stack's dies: sixteen banks each
        assert_eq!(
            own_config(0, &nor::NOR_WD2_128M).unwrap().nor.geom.bank_bytes,
            0x0010_0000
        );
    }

    static SETUP: UemSetup = UemSetup {
        adc: &[],
        charger: ChargerLevels {
            vchar_in: Fact::Unknown(UNREAD),
            vchar_out: Fact::Unknown(UNREAD),
            ichar_on: Fact::Unknown(UNREAD),
            ichar_off: Fact::Unknown(UNREAD),
        },
        headset: HeadsetLevels {
            detect_in: Fact::Unknown(UNREAD),
            detect_out: Fact::Unknown(UNREAD),
            hook_open: Fact::Unknown(UNREAD),
            hook_up: Fact::Unknown(UNREAD),
            hook_down: Fact::Unknown(UNREAD),
        },
        backup: Fact::s(CHARGED, "ngfxe:a test's cell"),
        lights: Fact::Unknown(UNREAD),
        thermometer: None,
        buzzer: None,
        fm_input: None,
        mic_gain: None,
        earpiece_below_db: None,
        volume: &[],
        scale: None,
        radio: &[],
    };

    /// A net of `role` from the die's `die` to the companion's `uem`.
    const fn net(role: NetRole, die: &'static str, uem: &'static str) -> Link {
        Link {
            kind: LinkKind::Net(role),
            a: Endpoint::Soc(die),
            b: Endpoint::Companion(0, uem),
            ev: Ev::c("ngfxe:a test's net"),
        }
    }

    /// The die and the 7610's UEME on one node with `links`.
    fn node(links: &'static [Link]) -> ResolvedNode {
        board(links, Vec::new(), &SETUP)
    }

    /// The same node, its power chip set up as `setup`, its board's keys one for each of `inputs`.
    fn board(links: &'static [Link], inputs: Vec<PmicInput>, setup: &'static UemSetup) -> ResolvedNode {
        let keys: Vec<Key> = inputs
            .into_iter()
            .map(|input| Key {
                name: "plug",
                functions: &[],
                wires: Box::leak(Box::new([(crate::NODE, KeyWire::Pmic(input))])),
                ev: Ev::c("ngfxe:a test's key"),
            })
            .collect();
        let node: &'static Node = Box::leak(Box::new(Node {
            id: crate::NODE,
            silicon: &wd2::UPP_WD2_V3_2E,
            companions: Box::leak(Box::new([Companion {
                part: &uem::UEME_4376347,
                setup: CompanionSetup::Uem(setup),
            }])),
            parts: &[],
            links,
            lights: &[],
        }));
        static CLOCKS: ClockGraph = ClockGraph {
            master_hz: Fact::Unknown(UNREAD),
            clocks: &[],
        };
        let board: &'static Board = Box::leak(Box::new(Board {
            id: "a-test-board",
            title: "a test's board",
            hwid: Fact::Unknown(UNREAD),
            nodes: Box::leak(Box::new([node])),
            links: &[],
            clocks: &CLOCKS,
            bands: Fact::Unknown(UNREAD),
            step_node: node,
            ui_node: node,
            keys: Box::leak(Box::new(Keypad {
                keys: Box::leak(keys.into_boxed_slice()),
                ..Keypad::NONE
            })),
            battery: None,
            draw_ma: Fact::Unknown(UNREAD),
            legality: &[],
            bulletins: &[],
            connectors: &[],
            poses: &[],
        }));
        ResolvedNode::of(board, crate::NODE).expect("its node")
    }

    /// The wiring of the die's lines, the board's nets and the UEME's loops, with the cell's bits; none without a net;
    /// refused in words where a net leaves the companion or two carry one MBUS line.
    #[test]
    fn the_wiring_is_the_board_s() {
        assert!(stwire(&node(&[])).expect("no net").is_none());
        static NETS: [Link; 4] = [
            net(NetRole::Signal, "EarData", "EARDATA"),
            net(NetRole::Signal, "MicData", "MICDATA"),
            net(NetRole::MbusTx, "MBusTx", "MBUSTX"),
            net(NetRole::MbusRx, "MBusRx", "MBUSRX"),
        ];
        let (w, backup) = stwire(&node(&NETS)).expect("built").expect("the board's nets");
        assert_eq!((w.line.len(), w.net.len(), w.loops.len()), (13, 4, 7));
        assert_eq!((w.mbus_tx, w.mbus_rx), (Some("MBusTx"), Some("MBusRx")));
        assert_eq!(
            (backup, w.uem_status_set, w.uem_status_clear, w.genio_float_level),
            (CHARGED, 0x0800, 0x0020, 1)
        );
        assert_eq!(w.line[0].pin, "EarData", "the die's lines, by its pins' names");
        static ASTRAY: [Link; 1] = [Link {
            kind: LinkKind::Net(NetRole::Signal),
            a: Endpoint::Soc("EarData"),
            b: Endpoint::Soc("MicData"),
            ev: Ev::c("ngfxe:a test's net"),
        }];
        let e = stwire(&node(&ASTRAY)).expect_err("a net off the companion");
        assert!(
            e.0.contains("does not join a pin of the die to its companion's"),
            "{}",
            e.0
        );
        static TWICE: [Link; 2] = [
            net(NetRole::MbusTx, "MBusTx", "MBUSTX"),
            net(NetRole::MbusTx, "MBusRx", "MBUSRX"),
        ];
        let e = stwire(&node(&TWICE)).expect_err("two TX nets");
        assert!(e.0.contains("two nets carry one MBUS line"), "{}", e.0);
    }

    /// A plug's levels are asked of the board whose key holds it: read, they go to the power chip beside the readings;
    /// unread, the board is refused in words. Without such a key they stay 0.
    #[test]
    fn a_plug_s_levels_are_the_board_s() {
        let adc = [(12, 0x0300)];
        let bare = BoardLevels {
            adc: &adc,
            ..BoardLevels::default()
        };
        assert_eq!(board_levels(&node(&[]), &adc), Ok(bare));
        let power = board(&[], alloc::vec![PmicInput::Pwronx, PmicInput::SimOut], &SETUP);
        assert_eq!(board_levels(&power, &adc), Ok(bare), "neither a charger nor a headset");
        let ev = "ngfxe:a test's level";
        let read: &'static UemSetup = Box::leak(Box::new(UemSetup {
            charger: ChargerLevels {
                vchar_in: Fact::s(0x0174, ev),
                vchar_out: Fact::s(0x0002, ev),
                ichar_on: Fact::s(0x0180, ev),
                ichar_off: Fact::s(0x0004, ev),
            },
            headset: HeadsetLevels {
                detect_in: Fact::s(0x0000, ev),
                detect_out: Fact::s(0x03FF, ev),
                hook_open: Fact::s(0x0000, ev),
                hook_up: Fact::s(0x0296, ev),
                hook_down: Fact::s(0x0195, ev),
            },
            ..SETUP
        }));
        let charger = BoardLevels {
            vchar_in: 0x0174,
            vchar_out: 0x0002,
            ichar_on: 0x0180,
            ichar_off: 0x0004,
            ..bare
        };
        assert_eq!(
            board_levels(&board(&[], alloc::vec![PmicInput::Charger], read), &adc),
            Ok(charger)
        );
        let headset = BoardLevels {
            detect_out: 0x03FF,
            hook_up: 0x0296,
            hook_down: 0x0195,
            ..bare
        };
        for input in [PmicInput::Headset, PmicInput::Hook] {
            assert_eq!(board_levels(&board(&[], alloc::vec![input], read), &adc), Ok(headset));
        }
        for (input, what) in [
            (PmicInput::Charger, "VCHAR with a charger in"),
            (PmicInput::Headset, "the accessory line with a headset in"),
        ] {
            let e = board_levels(&board(&[], alloc::vec![input], &SETUP), &adc).expect_err("unread");
            assert!(e.0.contains(what), "{}", e.0);
        }
    }

    /// The loudspeaker's amplifier is on the GenIO line the board gives it, and a board may have none. A part that is no
    /// amplifier, a pin of the other bank and a second amplifier are refused in words.
    #[test]
    fn the_loudspeaker_s_amplifier_is_on_its_pin() {
        use ngfxe_desc::Part;
        use ngfxe_desc::soc::wd2::Wd2Pin;
        use ngfxe_parts::{audio, nor};

        const EV: &str = "ngfxe:a test's part";
        const AMP: PartRef = PartRef::Amplifier(&audio::LM4890_HF);
        const fn on(fit: PartRef, attach: &'static [Attach]) -> Part {
            Part {
                refdes: Fact::c("N330", EV),
                fit: Fitment::One(fit),
                attach,
                ev: Ev::c(EV),
            }
        }
        const fn at(pins: &'static [Wd2Pin]) -> Attach {
            Attach::Wd2(Wd2Point::Pins {
                carries: PinUse::Amplifier,
                pins: Fact::c(pins, EV),
            })
        }
        static FITTED: Part = on(AMP, &[at(&[Wd2Pin::genio(8)])]);
        static SECOND: Part = on(AMP, &[at(&[Wd2Pin::genio(9)])]);
        static ASTRAY: Part = on(AMP, &[at(&[Wd2Pin::gpio(8)])]);
        static OTHER: Part = on(PartRef::Mem(&nor::NOR_4347113), &[at(&[Wd2Pin::genio(8)])]);
        let line = |parts: Vec<&'static Part>| {
            let n = node(&[]);
            loudspeaker_line(&ResolvedNode {
                node: Box::leak(Box::new(Node {
                    parts: parts.leak(),
                    ..*n.node
                })),
                ..n
            })
        };
        assert_eq!(line(Vec::new()), Ok(None));
        assert_eq!(line(alloc::vec![&FITTED]), Ok(Some(8)));
        for (parts, why) in [
            (alloc::vec![&OTHER], "not a fitted amplifier"),
            (alloc::vec![&ASTRAY], "needs a GenIO pin"),
            (alloc::vec![&FITTED, &SECOND], "two loudspeaker amplifiers"),
        ] {
            let e = line(parts).expect_err(why);
            assert!(e.0.contains(why), "{}", e.0);
        }
    }
}
