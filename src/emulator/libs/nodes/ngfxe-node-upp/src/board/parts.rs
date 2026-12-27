// SPDX-License-Identifier: MPL-2.0

//! The parts' facts: memory on the external bus, battery pack, lights, panels, camera, infrared, compass, current
//! gauge, radio and FM tuner.

use super::*;

use ngfxe_ip_upp::pup::BANK_PINS;
use ngfxe_part_audio::lm4855;

use crate::headset::{HeadsetAmpFacts, HeadsetAmpPins};

/// The NOR die on chip select 0 and, when fitted, the RAM die on the RAM chip select, from the package fitted at each
/// (on the first boards one combo package sits at both). Some UPP boards, including NHM-7, have no external RAM: the
/// returned window and die facts are zero in that case, and the build leaves the chip-select window unmapped.
pub(super) fn memory(node: &Node) -> Result<Memory, Missing> {
    const NOR: &str = "the NOR die on chip select 0";
    const RAM: &str = "the RAM die on the RAM chip select";

    let (nor_part, ()) = at(node, NOR, |p| matches!(p, UppPoint::FlashCs0).then_some(()))?
        .ok_or_else(|| missing(NOR, "no part attaches at chip select 0"))?;
    let (nor, nor_package): (&'static NorDie, &'static MemPackage) = match fitted(nor_part, NOR)? {
        Some(PartRef::Mem(pkg)) => (
            pkg.nor
                .ok_or_else(|| missing(NOR, "the package fitted there carries no NOR die"))?,
            pkg,
        ),
        Some(_) => return Err(missing(NOR, "the part fitted there is not a memory package")),
        None => return Err(missing(NOR, "nothing is fitted at chip select 0")),
    };
    let g = nor.geometry;
    let regions = need(&g.regions, "the NOR die's sector map")?;
    if regions.len() > NOR_MAX_REGIONS {
        return Err(missing(
            "the NOR die's sector map",
            format!("{} regions, and the NOR model holds {NOR_MAX_REGIONS}", regions.len()),
        ));
    }
    let mut table = [NorRegion::default(); NOR_MAX_REGIONS];
    for (slot, r) in table.iter_mut().zip(regions) {
        *slot = NorRegion {
            first_off: r.first_off,
            sector_bytes: r.sector_bytes,
            count: r.count,
        };
    }
    let flash_bytes = need(&g.total_bytes, "the NOR die's size")?;
    let bank_bytes = need(&g.bank_bytes, "the NOR die's bank size")?;
    let nor_geometry = NorGeometry::new(g.title, &table[..regions.len()], flash_bytes, bank_bytes);
    let jedec = need(&nor.jedec, "the NOR die's JEDEC id")?;
    let t = nor.timing;
    let nor_timing = NorTiming {
        basis: nor.title,
        program_ns: need(&t.program_ns, "the NOR die's word program time")?,
        erase_us: need(&t.erase_us, "the NOR die's sector erase time")?,
        erase_small_us: need(&t.erase_small_us, "the NOR die's parameter-sector erase time")?,
        suspend_ns: need(&t.suspend_ns, "the NOR die's erase-suspend latency")?,
    };

    let ram = at(node, RAM, |p| match p {
        UppPoint::ExtRam { base, window } => Some((*base, *window)),
        _ => None,
    })?;
    let (sram, sram_device_bytes, sram_kind, ram_part) = match ram {
        Some((part, (base, window))) => {
            let ram = match fitted(part, RAM)? {
                Some(PartRef::Mem(pkg)) => pkg
                    .ram
                    .ok_or_else(|| missing(RAM, "the package fitted there carries no RAM die"))?,
                Some(_) => return Err(missing(RAM, "the part fitted there is not a memory package")),
                None => return Err(missing(RAM, "nothing is fitted at the RAM chip select")),
            };
            let sram = MemWin {
                base: need(&base, "the RAM chip select's base")?,
                bytes: need(&window, "the RAM window the machine backs")?,
            };
            let sram_device_bytes = need(&ram.bytes, "the RAM die's size")?;
            let sram_kind = match need(&ram.kind, "the RAM die's kind")? {
                RamKind::Sram => RAM_SRAM,
                RamKind::UtRam => RAM_UTRAM,
                RamKind::Sdram | RamKind::Ddr => {
                    return Err(missing(
                        "the RAM die's kind",
                        "SDRAM and DDR sit behind a controller the UPP node does not model (the board model knows SRAM and \
                         UtRAM)",
                    ));
                }
            };
            (sram, sram_device_bytes, sram_kind, Some(part))
        }
        None => (MemWin { base: 0, bytes: 0 }, 0, RAM_SRAM, None),
    };

    Ok(Memory {
        sram,
        sram_device_bytes,
        sram_kind,
        flash_bytes,
        nor_geometry,
        nor_jedec: NorJedec {
            mfr: jedec.mfr,
            dev: jedec.dev,
            ext: jedec.ext,
        },
        nor_timing,
        // one part at both chip selects: the package the `memory` line names (as the catalogue's `--board list` does)
        package: ram_part
            .filter(|&part| core::ptr::eq(nor_part, part))
            .map(|_| MemoryPackage {
                refdes: nor_part.refdes.value().unwrap_or(""),
                code: nor_package.nokia_code.value().unwrap_or(0),
                desc: nor_package.desc.value().unwrap_or(""),
                die: nor_package.vendor_die.value(),
            }),
    })
}

/// The battery pack's facts.
pub(super) fn pack(b: &BatteryPack) -> Result<PackFacts, Missing> {
    Ok(PackFacts {
        name: b.name,
        capacity_mah: need(&b.capacity_mah, "the battery's capacity")?,
        r_int_mohm: need(&b.r_int_mohm, "the battery's internal resistance")?,
    })
}

/// The number of a light output: 0 DLIGHT (how its level reads is [`BoardFacts::light_by_level`]), 1 KLIGHT (likewise
/// [`BoardFacts::klight_by_level`]), 2 CALLED2.
/// CALLED1 has none, as no board of the family lights an LED by it, and is refused.
fn light(output: LightOutput) -> Result<u8, Missing> {
    match output {
        LightOutput::Dlight | LightOutput::DlightLevel => Ok(LIGHT_DLIGHT),
        LightOutput::Klight | LightOutput::KlightLevel => Ok(LIGHT_KLIGHT),
        LightOutput::Called1 => Err(missing(
            "the lights",
            "an LED is on CALLED1, which the UPP node does not follow",
        )),
        LightOutput::Called2 => Ok(LIGHT_CALLED2),
    }
}

/// The numbers of the display's light output and of the keypad's ([`light`]).
pub(super) fn outputs(routing: &LightRouting) -> Result<(u8, u8), Missing> {
    Ok((light(routing.display)?, light(routing.keypad)?))
}

/// The node's list of lights for the outputs binding: each light's GenIO pin number and output number ([`light`]);
/// `None` for a node with no list. A pin past the PUP's GenIO pins, CALLED2 (the UEMEK's third output) on a power chip
/// without it, and a light its output's low side lights are refused. Never inlined: the node's build is one deep frame
/// already (`clippy::large_stack_frames`).
#[inline(never)]
pub(super) fn lights(node: &Node, backend: Backend) -> Result<Option<Box<[LightRow]>>, Missing> {
    if node.lights.is_empty() {
        return Ok(None);
    }
    let mut rows = Vec::with_capacity(node.lights.len());
    for l in node.lights {
        let pin = match l.source.pin() {
            Some(p) => match u8::try_from(u32::from(p.bank) * BANK_PINS + u32::from(p.line)) {
                Ok(n) if u32::from(p.line) < BANK_PINS && usize::from(n) < ngfxe_ip_upp::pup::PINS => Some(n),
                _ => {
                    return Err(missing(
                        "the lights",
                        format!(
                            "light '{}' is on a pin of the die (bank {}, line {}) past the PUP's {} GenIO pins",
                            l.id,
                            p.bank,
                            p.line,
                            ngfxe_ip_upp::pup::PINS
                        ),
                    ));
                }
            },
            None => None,
        };
        let output = match l.source.output() {
            Some(PmicLight::Uem(LightOutput::Called2)) if backend.second_device().is_none() => {
                return Err(missing(
                    "the lights",
                    format!("light '{}' is on CALLED2, which the board's power chip lacks", l.id),
                ));
            }
            Some(PmicLight::Uem(_)) if matches!(l.source, LightSource::OutputLow(_)) => {
                return Err(missing(
                    "the lights",
                    format!(
                        "light '{}' is lit by its output's low side, which the UPP node does not read",
                        l.id
                    ),
                ));
            }
            Some(PmicLight::Uem(o)) => Some(light(o)?),
            None => None,
        };
        rows.push(LightRow {
            id: l.id,
            kind: l.kind,
            rgb: l.rgb,
            pin,
            output,
        });
    }
    Ok(Some(rows.into_boxed_slice()))
}

/// The panels at the UIF LCD link, the default first and the rest in listed order, and the link's reset line and view;
/// no panel and no link where no part attaches there.
pub(super) fn panels(node: &Node) -> Result<(Vec<&'static str>, Option<LcdLink>), Missing> {
    const LCD: &str = "the panels on the UIF LCD link";
    let Some((part, (reset, view))) = at(node, LCD, |p| match p {
        UppPoint::Lcd { reset_genio, view } => Some((*reset_genio, *view)),
        _ => None,
    })?
    else {
        return Ok((Vec::new(), None));
    };
    let id = |r: &PartRef| match r {
        PartRef::Panel(p) => Ok(p.id),
        _ => Err(missing(LCD, "a part fitted there is not a display module")),
    };
    let mut ids = Vec::new();
    match part.fit {
        Fitment::One(r) => ids.push(id(&r)?),
        Fitment::Alternatives { parts, default, .. } => {
            let first = parts
                .get(default)
                .ok_or_else(|| missing(LCD, "the fitment's default names none of its alternatives"))?;
            ids.push(id(first)?);
            for (i, r) in parts.iter().enumerate() {
                if i != default {
                    ids.push(id(r)?);
                }
            }
        }
        Fitment::NotFitted => {}
    }
    let v = need(&view, "the controller cells the glass shows")?;
    Ok((
        ids,
        Some(LcdLink {
            reset_genio: need(&reset, "the GenIO line on the panel's reset")?,
            view: LcdView {
                org_row: v.org_row,
                org_col: v.org_col,
                rows: v.rows,
                cols: v.cols,
            },
        }),
    ))
}

/// The accelerator on the UIF camera port and the module behind it; `None` when none is fitted.
pub(super) fn camera(node: &Node) -> Result<Option<CameraFacts>, Missing> {
    const HWA: &str = "the camera accelerator";
    const MODULE: &str = "the camera module";
    let Some((part, ce)) = at(node, HWA, |p| match p {
        UppPoint::Camera { ce_genio } => Some(*ce_genio),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    let h = match fitted(part, HWA)? {
        None => return Ok(None),
        Some(PartRef::CameraHwa(h)) => h,
        Some(_) => {
            return Err(missing(
                HWA,
                "the part at the UIF camera port is not a camera accelerator",
            ));
        }
    };
    let (sensor, ()) = at(node, MODULE, |p| matches!(p, UppPoint::CameraSensor).then_some(()))?.ok_or_else(|| {
        missing(
            MODULE,
            "an accelerator is fitted and no part attaches at its sensor port",
        )
    })?;
    let m = match fitted(sensor, MODULE)? {
        Some(PartRef::CameraModule(m)) => m,
        Some(_) => return Err(missing(MODULE, "the part at the sensor port is not a camera module")),
        None => return Err(missing(MODULE, "an accelerator is fitted and its sensor port is empty")),
    };
    let size = need(&m.size, "the camera sensor's size")?;
    Ok(Some(CameraFacts {
        hwa: need(&h.model, "the camera accelerator's model")?.0,
        sensor_w: size.w,
        sensor_h: size.h,
        ce_genio: need(&ce, "the GenIO line on the camera's CE")?,
    }))
}

/// The IrDA transceiver; `None` when none is fitted.
pub(super) fn ir(node: &Node) -> Result<Option<IrFacts>, Missing> {
    const IR: &str = "the IrDA transceiver";
    let Some((part, (sd, high))) = at(node, IR, |p| match p {
        UppPoint::Ir {
            sd_genio,
            sd_active_high,
        } => Some((*sd_genio, *sd_active_high)),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, IR)? {
        None => Ok(None),
        Some(PartRef::Ir(i)) => Ok(Some(IrFacts {
            part: i.name,
            sd_genio: need(&sd, "the GenIO line on the IrDA transceiver's SD")?,
            sd_active_high: need(&high, "the IrDA transceiver's SD polarity")?,
        })),
        Some(_) => Err(missing(IR, "the part on the IR lines is not an IrDA transceiver")),
    }
}

/// The loudspeaker amplifier on a GenIO line; `None` when none is fitted or its level in the mix is not known (its
/// path then plays as it comes).
pub(super) fn speaker_amp(node: &Node) -> Result<Option<SpeakerAmp>, Missing> {
    const AMP: &str = "the loudspeaker amplifier";
    let Some((part, genio)) = at(node, AMP, |p| match p {
        UppPoint::Amplifier { shutdown_genio } => Some(*shutdown_genio),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, AMP)? {
        None => Ok(None),
        Some(PartRef::Amplifier(a)) => {
            let Some(level_q16) = a.level_q16.value() else {
                return Ok(None);
            };
            Ok(Some(SpeakerAmp {
                shutdown_genio: need(&genio, "the GenIO line on the amplifier's shutdown")?,
                level_q16,
            }))
        }
        Some(_) => Err(missing(AMP, "the part on the amplifier's line is not an amplifier")),
    }
}

/// The headset's amplifier, the LM4855: its lines, and the radio at the volume it starts with; `None` when none is
/// fitted.
pub(super) fn headset_amp(node: &Node) -> Result<Option<HeadsetAmpFacts>, Missing> {
    const AMP: &str = "the headset's amplifier";
    let Some((part, ([enable, clk, data], radio_step, radio_below_db))) = at(node, AMP, |p| match p {
        UppPoint::HeadsetAmp {
            enable,
            clk,
            data,
            radio_step,
            radio_below_db,
        } => Some(([*enable, *clk, *data], *radio_step, *radio_below_db)),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, AMP)? {
        None => Ok(None),
        Some(PartRef::Amplifier(a)) if need(&a.model, "the headset's amplifier's model")?.0 == lm4855::MODEL_KEY => {
            Ok(Some(HeadsetAmpFacts {
                pins: HeadsetAmpPins {
                    enable: need(&enable, "the GenIO line on the headset's amplifier's enable")?,
                    clk: need(&clk, "the GenIO line on the headset's amplifier's clock")?,
                    data: need(&data, "the GenIO line on the headset's amplifier's data")?,
                },
                radio_step: need(&radio_step, "the headset's amplifier's step when the radio starts")?,
                radio_below_db: need(&radio_below_db, "how loud the radio plays when it starts")?,
            }))
        }
        Some(_) => Err(missing(AMP, "no model takes the part on the amplifier's three lines")),
    }
}

/// The compass's converter on the CBUS; `None` when none is fitted.
pub(super) fn compass(node: &Node) -> Result<Option<CompassFacts>, Missing> {
    const COMPASS: &str = "the compass";
    let Some((part, device)) = at(node, COMPASS, |p| match p {
        UppPoint::Cbus { device } => Some(*device),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, COMPASS)? {
        None => Ok(None),
        Some(PartRef::Compass(c)) => Ok(Some(CompassFacts {
            part: c.name,
            model: need(&c.model, "the compass's model")?.0,
            device: need(&device, "the compass's CBUS device")?,
            id: need(&c.id, "the compass's identity register")?,
            counts_per_mgauss: need(&c.counts_per_mgauss, "the compass's counts per milligauss")?,
        })),
        Some(_) => Err(missing(COMPASS, "the part on the CBUS is not a compass")),
    }
}

/// The current gauge on the CBUS; `None` when none is fitted.
pub(super) fn gauge(node: &Node) -> Result<Option<GaugeFacts>, Missing> {
    const GAUGE: &str = "the current gauge";
    let Some((part, (device, id))) = at(node, GAUGE, |p| match p {
        UppPoint::Gauge { device, id } => Some((*device, *id)),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, GAUGE)? {
        None => Ok(None),
        Some(PartRef::CurrentGauge(g)) => Ok(Some(GaugeFacts {
            part: g.name,
            model: need(&g.model, "the current gauge's model")?.0,
            device: need(&device, "the current gauge's CBUS device")?,
            id: need(&id, "the current gauge's identity register")?,
        })),
        Some(_) => Err(missing(GAUGE, "the part at its point is not a current gauge")),
    }
}

/// The RF die on the SCU's bus; `None` when none is fitted.
pub(super) fn rf(node: &Node) -> Result<Option<RfFacts>, Missing> {
    const RF: &str = "the RF die";
    let Some((part, reset)) = at(node, RF, |p| match p {
        UppPoint::RfBus {
            reset_genio,
            reset_active_high,
        } => Some(Some((*reset_genio, *reset_active_high))),
        UppPoint::RfBusNoReset => Some(None),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, RF)? {
        None => Ok(None),
        Some(PartRef::Rf(r)) => Ok(Some(RfFacts {
            part: r.name,
            model: need(&r.model, "the RF die's model")?.0,
            version: need(&r.version, "the RF die's version field")?,
            reset: reset
                .map(|(line, high)| {
                    Ok((
                        need(&line, "the GenIO line on the RF die's reset")?,
                        need(&high, "the RF die's reset polarity")?,
                    ))
                })
                .transpose()?,
            tx_lead: r
                .tx_lead
                .map(|lead| need(&lead, "the RF die's transmit lead"))
                .transpose()?,
            rx_delay: r
                .rx_delay
                .map(|delay| need(&delay, "the RF die's receive delay"))
                .transpose()?,
        })),
        Some(_) => Err(missing(RF, "the part on the RF bus is not an RF die")),
    }
}

/// The FM tuner on three GenIO lines; `None` when none is fitted.
pub(super) fn fm(node: &Node) -> Result<Option<FmFacts>, Missing> {
    const FM: &str = "the FM receiver";
    let Some((part, (wr, clk, data, status))) = at(node, FM, |p| match p {
        UppPoint::Genio3Wire { wr, clk, data } => Some((*wr, *clk, *data, None)),
        UppPoint::FmWithStatus {
            wr,
            clk,
            data,
            status,
            reference_hz,
            ..
        } => Some((*wr, *clk, *data, Some((*status, *reference_hz)))),
        _ => None,
    })?
    else {
        return Ok(None);
    };
    match fitted(part, FM)? {
        None => Ok(None),
        Some(PartRef::Fm(f)) => {
            let model = match (f.name, status) {
                ("TEA5757", Some((pin, reference_hz))) => FmModel::Tea5757 {
                    status_pin: need(&pin, "the FM receiver's tune/stereo output")?,
                    reference_hz: core::num::NonZeroU32::new(need(&reference_hz, "the FM receiver's reference rate")?)
                        .ok_or_else(|| missing(FM, "the reference clock has a rate of zero"))?,
                },
                ("TEA5767HN", None) => FmModel::Tea5767 {
                    write_level: need(&f.write_level, "the FM receiver's write level")? != 0,
                    status: need(&f.status, "the FM receiver's read-frame status bytes")?,
                },
                _ => return Err(missing(FM, "the FM receiver and its attachment are incompatible")),
            };
            Ok(Some(FmFacts {
                wr: need(&wr, "the FM receiver's W/R line")?,
                clk: need(&clk, "the FM receiver's clock line")?,
                data: need(&data, "the FM receiver's data line")?,
                model,
            }))
        }
        Some(_) => Err(missing(FM, "the part on the three GenIO lines is not an FM receiver")),
    }
}
