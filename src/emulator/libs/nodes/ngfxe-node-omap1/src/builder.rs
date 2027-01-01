// SPDX-License-Identifier: MPL-2.0

//! [`Omap1Builder`]: the node from its board's descriptors, its options and a loader's start.

use alloc::boxed::Box;
use alloc::format;

use ngfxe_cpu_arm::Arm;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_bus::{Backing, DecodeGeometry, DevId, Le, Region, Stores, View, kind};
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::{AddrSpace, AgentId, AgentInfo, Ctx, FaultPolicy, GateReasons, StoreId, Time, ViewId};
use ngfxe_part_audio::{Aic23b, Lm4855};
use ngfxe_part_input::TouchController;
use ngfxe_part_input::cop8::{self, KeyController};
use ngfxe_part_mem::docg3::{DocG3, DocG3Config};

use crate::bluetooth::Bluetooth;
use crate::board::{board_facts, err};
use crate::boot::Boot;
use crate::camera::CameraPins;
use crate::config::{Omap1Options, Start};
use crate::devs::{Devs, Touch};
use crate::fabric::Fab;
use crate::infrared::Infrared;
use crate::keys::{KeyLine, Matrix, keys};
use crate::links::Links;
use crate::map::{BLOCKS, MEMORIES};
use crate::node::{Mpu, Omap1Node, enter};
use crate::screens::Screens;
use crate::sound::Sound;
use crate::usb::Socket;
use crate::wlan::Wlan;

/// The view's geometry: the MPU's whole 4 GiB, a region for each block and each memory.
pub(crate) const GEOMETRY: DecodeGeometry = match DecodeGeometry::new(BLOCKS.len() + MEMORIES.len() + 1, 1 << 32) {
    Some(g) => g,
    None => panic!("the map fits a view"),
};

/// The OMAP1 node's builder, in the shape every node crate's builder has ([`ngfxe_emu_core::build`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Omap1Builder;

impl Omap1Builder {
    /// The OMAP1 node of `node`, its DiskOnChip holding the medium laid at [`crate::DOC_SLOT`], or erased, the card
    /// laid at [`crate::MMC_SLOT`] in its slot, or none. It starts as `knobs` say, or else with the loader the
    /// DiskOnChip holds ([`crate::boot`]).
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: a fact the machine needs is unknown, a piece of the start lies in no memory, or the medium
    /// is of another size than the board's DiskOnChip, or a card is laid that is none, or on a board with no slot.
    pub fn build(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &Omap1Options,
        mut media: LaidMedia,
        accel: &Accel,
    ) -> Result<Omap1Node, NodeRefusal> {
        let _ = machine;
        let facts = board_facts(node)?;
        let mut cx = Ctx::new(crate::NODE);
        cx.fx.set_fault_policy(FaultPolicy::Zero);
        let mut stores = Stores::new();
        let mut view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, GEOMETRY);
        map(&mut view, &mut stores, facts.sdram_bytes)?;
        let mut devs = Box::<Devs>::default();
        if let Some(f) = facts.doc {
            let mut doc = DocG3::new(DocG3Config {
                name: f.part,
                floors: f.floors,
                ticks_per_us: crate::TIME_BASE.master_hz() / 1_000_000,
            });
            if let Some(medium) = media.take(crate::DOC_SLOT) {
                let laid = doc.array.lay(&medium);
                laid.map_err(|e| err(format!("the medium of {}: {e}", f.part)))?;
            }
            devs.doc = Some(doc);
            devs.doc_line = f.irq_gpio.map(u32::from);
            // Its output idles high.
            if let Some(line) = devs.doc_line {
                devs.gpio.drive(line, true, &mut cx.fx);
            }
        }
        devs.slot.supply = facts.card_supply;
        if let Some(b) = media.take(crate::MMC_SLOT) {
            if facts.card_supply.is_none() {
                return Err(err("a memory card for a board with no slot"));
            }
            let image = ngfxe_card::Image::open(&b).map_err(|e| err(format!("the memory card: {e}")))?;
            devs.slot.lay(image);
        }
        devs.screens = Screens::new(facts.scanned, facts.serial)?;
        devs.touch = facts.touch.map(|t| Touch {
            chip: TouchController::new(t.config),
            cs: t.cs,
            pen_line: u32::from(t.pen_mpuio),
        });
        devs.codec = facts.codec.map(Aic23b::new);
        devs.sound = facts.codec.and_then(|_| Sound::new()).map(Box::new);
        devs.amplifier = facts.amplifier.map(|port| (port, Lm4855::default()));
        let keys = keys(node, &facts)?;
        let matrix = keys.iter().any(|(_, k)| matches!(k, KeyLine::Matrix { .. }));
        devs.matrix = matrix.then(Matrix::default);
        devs.keyboard = facts.keyboard.map(|k| {
            let config = cop8::Config {
                address: k.address,
                ticks_per_us: crate::TIME_BASE.master_hz() / 1_000_000,
            };
            KeyController::new(config, true)
        });
        devs.keyboard_lines = facts.keyboard;
        devs.bluetooth = facts.bluetooth.map(Bluetooth::boxed);
        devs.infrared = facts.infrared.then(Infrared::boxed);
        devs.socket = facts.usb_supply.map(Socket::boxed);
        devs.wlan = facts.wlan.map(|lines| Box::new(Wlan::new(lines)));
        devs.door = facts.door.map(u32::from);
        // closed
        if let Some(pin) = devs.door {
            devs.mpuio.stands(pin, true);
        }
        devs.pulled_up = facts.pulled_up;
        devs.camera = facts
            .camera
            .zip(knobs.camera.clone())
            .map(|(f, scene)| Box::new(CameraPins::new(scene, f)));
        let links = facts.links.filter(|_| !knobs.alone);
        devs.line = links.filter(|l| l.line).map(|_| Box::default());
        devs.links = links.map(|pins| Box::new(Links::new(pins)));
        let boot = match &knobs.start {
            Some(s) if s.at_reset => Boot::Known(s.clone()),
            Some(_) => Boot::Unknown,
            None if devs.doc.is_some() => Boot::Chip { ready: knobs.ready },
            // a boot device whose own code runs needs nothing laid
            None => Boot::Known(Start {
                entry: crate::ENTRY,
                at_reset: true,
                ..Start::default()
            }),
        };
        let mut fab = Fab::boxed(view, stores, cx, devs, boot, !knobs.run.quiet);
        let cpu = started(&mut fab, knobs)?;

        let mpu = AgentInfo {
            id: AgentId(0),
            master: crate::masters::MPU,
            domain: fab.tree.mpu,
            local: Time::ZERO,
        };
        let mut dsp = AgentInfo {
            id: AgentId(1),
            master: crate::masters::DSP,
            ..mpu
        };
        dsp.domain.gate.hold(GateReasons::HOLD);
        Omap1Node::of(cpu, fab, [mpu, dsp], keys, accel.clone())
    }
}

/// The MPU at the start `knobs` or the chip gives, its pieces laid in `fab`'s memories.
fn started(fab: &mut Fab, knobs: &Omap1Options) -> Result<Box<Mpu>, NodeRefusal> {
    let start = match (&fab.boot, &knobs.start) {
        (_, Some(s)) | (Boot::Known(s), None) => s.clone(),
        (Boot::Chip { .. } | Boot::Unknown, None) => fab.chip_start(knobs.ready),
    };
    let mut cpu: Box<Mpu> = Box::new(Arm::new());
    cpu.set_clock(fab.tree.mpu);
    cpu.set_reset_entry(start.entry);
    cpu.reset(start.entry);
    for (at, bytes) in &start.pieces {
        if !fab.lay(*at, bytes) {
            return Err(err(format!(
                "no memory of the chip holds the {} bytes at 0x{at:08X} the start lays",
                bytes.len()
            )));
        }
    }
    enter(&mut cpu, &start).map_err(|n| err(format!("the start gives r{n}, which is no register of its own")))?;
    Ok(cpu)
}

/// The view's regions: the SDRAM, the chip's memories and its blocks.
pub(crate) fn map(view: &mut View<Le>, stores: &mut Stores, sdram: u32) -> Result<(), NodeRefusal> {
    let mut add = |r: Region, stores: &Stores| {
        view.add(r, stores)
            .map(|_| ())
            .map_err(|e| err(format!("the view refused {}: {e:?}", r.name)))
    };
    let ram = |name, base, size, code, store: StoreId, offset| Region {
        exec_ok: code,
        backing: Some(Backing { store, offset }),
        ..Region::new(name, base, size, kind::RAM)
    };
    let store = stores.add_zeroed("sdram", sdram as usize);
    let others = MEMORIES.each_ref().map(|m| stores.add_zeroed(m.name, m.size as usize));
    add(ram("SDRAM", crate::SDRAM_BASE, sdram, true, store, 0), stores)?;
    for (m, id) in MEMORIES.iter().zip(others) {
        add(ram(m.name, m.base, m.size, m.code, id, 0), stores)?;
    }
    for (row, b) in BLOCKS.iter().enumerate() {
        let r = Region {
            dev: Some(DevId(row as u16)),
            ..Region::new(b.name, b.base, b.size, kind::MMIO)
        };
        add(r, stores)?;
    }
    Ok(())
}
