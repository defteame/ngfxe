// SPDX-License-Identifier: MPL-2.0

//! The four reference boards' record, typed in and reassembled from the descriptors: every fact survives at its level.
//!
//! The record holds one flat literal per board, one per die (three) and one per companion (two). ngfxe puts each fact
//! where it belongs: the TESTIF lines on the die, the UEM's loops on the companion part, the nets on the node, the ADC
//! scenario in the board's setup of its UEM, the panels as a fitment alternative, the memory dies inside their package.
//! Below, every field of the record is typed in and rebuilt from the descriptors the way a node crate rebuilds the
//! models' configuration; the two must be equal field for field. This is also the reference derivation for
//! `ngfxe-node-upp`.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::companion::uem::LightOutput;
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{Attach, Board, BusKind, Endpoint, KeyWire, Legality, LinkKind, NetRole, PartRef, PmicInput, RamKind};

// ---------------------------------------------------------------------------------------------------------------
// The record's shapes

#[derive(Debug, PartialEq)]
struct RefSilicon {
    id: &'static str,
    title: &'static str,
    chipset: &'static str,
    asic_id: u16,
    pdram: (u32, u32),
    dspwin: (u32, u32),
    flash_base: u32,
    flash_raw_alias: u32,
    entry: (u32, u32),
}

#[derive(Debug, PartialEq)]
struct RefMemPart {
    reference: &'static str,
    code: u32,
    desc: &'static str,
    die: Option<&'static str>,
}

#[derive(Debug, PartialEq)]
struct RefFlash {
    bytes: u32,
    regions: Vec<(u32, u32, u32)>,
    bank_bytes: u32,
    jedec: (u16, u16, u16),
    part: RefMemPart,
    timing: (u32, u32, u32, u32),
}

#[derive(Debug, PartialEq)]
struct RefRam {
    base: u32,
    device_bytes: u32,
    decode_bytes: u32,
    utram: bool,
    part: RefMemPart,
}

/// A self-test loop: (from, to, gate, gate_level, idle, conditions as (reg, mask, eq)).
type RefLoop = (
    &'static str,
    &'static str,
    Option<&'static str>,
    u8,
    u8,
    Vec<(u8, u16, u16)>,
);

/// The power-up self-test wiring.
#[derive(Debug, PartialEq)]
struct RefWiring {
    lines: Vec<(u8, u8, bool, &'static str)>,
    nets: Vec<(&'static str, &'static str)>,
    loops: Vec<RefLoop>,
    mbus: Option<(&'static str, &'static str)>,
    uem_status: (u16, u16),
    genio_float_level: u8,
    /// (present, wr, clk, data, write_level, rd2, rd3)
    fm: (bool, u8, u8, u8, u8, u8, u8),
}

#[derive(Debug, PartialEq)]
struct RefBoard {
    id: &'static str,
    title: &'static str,
    silicon: &'static str,
    companion: &'static str,
    /// The companion's `backend()`, by the model's catalogue name.
    backend: &'static str,
    hwid: Option<&'static str>,
    min_mcusw: Option<(&'static str, &'static str)>,
    sysclk_hz: u64,
    cbus_hz: u64,
    flash: RefFlash,
    sram: RefRam,
    one_package: bool,
    panels: Vec<&'static str>,
    lcd_reset_genio: u8,
    lcd_view: (u16, u16, u16, u16),
    /// (name, col, row, wire): wire 0 = the matrix, 1 PWRONX, 2 CHARGER, 3 HEADSET, 4 HOOK, 5 SIMOUT
    keys: Vec<(&'static str, u8, u8, u8)>,
    wiring: RefWiring,
    adc: Vec<(u8, u16)>,
    /// (hwa, sensor_w, sensor_h, ce_genio)
    camera: (Option<&'static str>, u16, u16, u8),
    charger: (u16, u16, u16, u16),
    /// (name, capacity_mah, r_int_mohm, load_ma)
    battery: (&'static str, u32, u32, u32),
    headset: (u16, u16, u16, u16, u16),
    /// DLIGHT = 0, KLIGHT = 1
    lights: (u8, u8),
    /// (part, sd_genio, sd_active_high)
    ir: (Option<&'static str>, u8, bool),
}

// ---------------------------------------------------------------------------------------------------------------
// The record, typed in

fn ref_silicon(id: &str) -> RefSilicon {
    let (title, asic_id) = match id {
        "upp8m-v3.01b2" => ("UPP8M v3.01B2 (F751542A, C035; 4375017)", 0x1131),
        "upp8m-v3.5" => ("UPP8M v3.5 (F751542I, C035; 4375019)", 0x1130),
        "upp8m-v2.2" => ("UPP8M v2.2 (F751986B, C035; 4370873)", 0x1120),
        other => panic!("no reference silicon {other}"),
    };
    RefSilicon {
        id: match id {
            "upp8m-v3.01b2" => "upp8m-v3.01b2",
            "upp8m-v3.5" => "upp8m-v3.5",
            _ => "upp8m-v2.2",
        },
        title,
        chipset: "upp8m",
        asic_id,
        pdram: (0x0000_0000, 0x0010_0000),
        dspwin: (0x007F_FF00, 0x0000_0100),
        flash_base: 0x0100_0000,
        flash_raw_alias: 0x0900_0000,
        entry: (0x0100_0100, 0x0100_0108),
    }
}

fn ref_wiring() -> RefWiring {
    RefWiring {
        lines: vec![
            (0, 0, false, "EARDATA"),
            (1, 1, true, "MICDATA"),
            (2, 2, false, "TXID"),
            (3, 3, true, "RXID"),
            (4, 4, false, "TXQD"),
            (5, 5, true, "RXQD"),
            (6, 6, false, "AUXDA"),
            (7, 7, true, "UEMINT"),
            (8, 8, false, "SLEEPX"),
            (9, 9, true, "SLEEPCLK"),
            (12, 16, false, "GENIO29"),
            (13, 17, true, "GENIO31"),
            (14, 18, false, "GENIO30"),
        ],
        nets: vec![
            ("EARDATA", "EARDATA"),
            ("MICDATA", "MICDATA"),
            ("TXID", "TXID"),
            ("RXID", "RXID"),
            ("TXQD", "TXQD"),
            ("RXQD", "RXQD"),
            ("AUXDA", "AUXD"),
            ("UEMINT", "UEMINT"),
            ("SLEEPX", "SLEEPX"),
            ("SLEEPCLK", "SLEEPCLK"),
            ("GENIO29", "SIMCLKI"),
            ("GENIO31", "SIMIODAI"),
            ("GENIO30", "SIMIOCTRL"),
            ("MBUSTX", "MBUSTX"),
            ("MBUSRX", "MBUSRX"),
        ],
        loops: vec![
            ("EARDATA", "MICDATA", None, 1, 0, vec![(0x0A, 0x0008, 0x0008)]),
            ("TXID", "RXID", None, 1, 0, vec![(0x1B, 0x0400, 0x0400)]),
            ("TXQD", "RXQD", None, 1, 0, vec![(0x1B, 0x0400, 0x0400)]),
            ("AUXD", "UEMINT", None, 1, 0, vec![(0x0C, 0x0020, 0x0020)]),
            ("SLEEPX", "SLEEPCLK", None, 1, 0, vec![(0x0C, 0x0020, 0x0020)]),
            (
                "SIMCLKI",
                "SIMIODAI",
                Some("SIMIOCTRL"),
                1,
                1,
                vec![(0x0C, 0x0020, 0x0020)],
            ),
            ("MBUSTX", "MBUSRX", None, 1, 1, vec![]),
        ],
        mbus: Some(("MBUSTX", "MBUSRX")),
        uem_status: (0x0800, 0x0020),
        genio_float_level: 1,
        fm: (true, 8, 11, 12, 1, 0x00, 0x00),
    }
}

fn ref_keys() -> Vec<(&'static str, u8, u8, u8)> {
    vec![
        ("volup", 0, 0, 0),
        ("voldown", 0, 1, 0),
        ("left", 1, 0, 0),
        ("lsk", 1, 1, 0),
        ("1", 1, 2, 0),
        ("2", 1, 3, 0),
        ("3", 1, 4, 0),
        ("send", 2, 0, 0),
        ("up", 2, 1, 0),
        ("4", 2, 2, 0),
        ("5", 2, 3, 0),
        ("6", 2, 4, 0),
        ("end", 3, 0, 0),
        ("down", 3, 1, 0),
        ("7", 3, 2, 0),
        ("8", 3, 3, 0),
        ("9", 3, 4, 0),
        ("right", 4, 0, 0),
        ("rsk", 4, 1, 0),
        ("*", 4, 2, 0),
        ("0", 4, 3, 0),
        ("#", 4, 4, 0),
        ("power", 0, 0, 1),
        ("charger", 0, 0, 2),
        ("headset", 0, 0, 3),
        ("hook", 0, 0, 4),
        ("simout", 0, 0, 5),
    ]
}

const GEOM: [(u32, u32, u32); 2] = [(0x00_0000, 0x1_0000, 255), (0xFF_0000, 0x2000, 8)];
const TIMING: (u32, u32, u32, u32) = (11_500, 700_000, 200_000, 20_000);

fn ref_rh20_chassis(
    id: &'static str,
    title: &'static str,
    silicon: &'static str,
    hwid: &'static str,
    a_die: bool,
) -> RefBoard {
    let part = || {
        if a_die {
            RefMemPart {
                reference: "D450",
                code: 4_347_029,
                desc: "COMBO 128M NOR + 16M UTRAM FBGA44",
                die: Some("K5N28168TA-FE90"),
            }
        } else {
            RefMemPart {
                reference: "D450",
                code: 4_341_501,
                desc: "COMBO 128M NOR + 8M SRAM TBGA48",
                die: Some("K5U28818TM-TG90"),
            }
        }
    };
    RefBoard {
        id,
        title,
        silicon,
        companion: "uemk-edge",
        backend: "uemk-edge",
        hwid: Some(hwid),
        min_mcusw: None,
        sysclk_hz: 26_000_000,
        cbus_hz: 1_000_000,
        flash: RefFlash {
            bytes: 0x0100_0000,
            regions: GEOM.to_vec(),
            bank_bytes: 0x0010_0000,
            jedec: if a_die {
                (0x00EC, 0x22F8, 0x701D)
            } else {
                (0x00EC, 0x22F0, 0x00E4)
            },
            part: part(),
            timing: TIMING,
        },
        sram: RefRam {
            base: 0x0300_0000,
            device_bytes: if a_die { 0x0020_0000 } else { 0x0010_0000 },
            decode_bytes: if a_die { 0x0020_0000 } else { 0x0010_0004 },
            utram: a_die,
            part: part(),
        },
        one_package: true,
        panels: vec!["lds172", "x4", "sed15g10ito"],
        lcd_reset_genio: 4,
        lcd_view: (1, 1, 130, 130),
        keys: ref_keys(),
        wiring: ref_wiring(),
        adc: vec![(12, 0x0300), (5, 0x03FF)],
        camera: (Some("stv0900-3"), 352, 288, 26),
        charger: (0x0174, 0x0002, 0x0180, 0x0004),
        battery: ("BLD-3", 780, 150, 15),
        headset: (0x0000, 0x03F0, 0x03F5, 0x0296, 0x0195),
        lights: (0, 0),
        ir: (Some("RPM960-H7E3A"), 10, true),
    }
}

fn ref_boards() -> Vec<RefBoard> {
    let rm37_part = || RefMemPart {
        reference: "D450",
        code: 4_341_445,
        desc: "COMBO NMP DCT4 128M NOR + 8M SRAM",
        die: None,
    };
    vec![
        ref_rh20_chassis(
            "rh20-0901",
            "Nokia 6220 (RH-20), HWID 0901",
            "upp8m-v3.01b2",
            "0901",
            false,
        ),
        ref_rh20_chassis(
            "rh20-0910",
            "Nokia 6220 (RH-20), HWID 0910",
            "upp8m-v3.5",
            "0910",
            false,
        ),
        ref_rh20_chassis(
            "rh20-0913",
            "Nokia 6220 (RH-20), HWID 0913 (the bench unit)",
            "upp8m-v3.5",
            "0913",
            true,
        ),
        RefBoard {
            id: "rm37",
            title: "Nokia 6610i (RM-37), TB3",
            silicon: "upp8m-v2.2",
            companion: "uemk-4.4",
            backend: "uemk-edge",
            hwid: None,
            min_mcusw: None,
            sysclk_hz: 26_000_000,
            cbus_hz: 1_000_000,
            flash: RefFlash {
                bytes: 0x0100_0000,
                regions: GEOM.to_vec(),
                bank_bytes: 0x0010_0000,
                jedec: (0x00EC, 0x22F0, 0x00E4),
                part: rm37_part(),
                timing: TIMING,
            },
            sram: RefRam {
                base: 0x0300_0000,
                device_bytes: 0x0010_0000,
                decode_bytes: 0x0010_0000,
                utram: false,
                part: rm37_part(),
            },
            one_package: true,
            panels: vec!["lds172", "x4", "sed15g10ito"],
            lcd_reset_genio: 4,
            lcd_view: (1, 1, 130, 130),
            keys: ref_keys(),
            wiring: ref_wiring(),
            adc: vec![(12, 0x0300), (5, 0x03FF)],
            camera: (Some("stv0900-3"), 352, 288, 26),
            charger: (0x0174, 0x0002, 0x0180, 0x0004),
            battery: ("BLD-3", 720, 150, 15),
            headset: (0x0000, 0x03F0, 0x03F5, 0x0296, 0x0195),
            lights: (0, 0),
            ir: (Some("IrDA transceiver (SD on GENIO10)"), 10, true),
        },
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// The reassembly: the reference board from the descriptors

fn v<T: ngfxe_desc::FactValue>(f: &ngfxe_desc::Fact<T>) -> T {
    f.value().expect("a known value")
}

fn silicon_of(board: &Board) -> RefSilicon {
    let s = board.step_node.silicon;
    let u = s.upp().expect("UPP");
    let (pdram, dspwin, entry) = (v(&u.pdram), v(&u.dsp_window), v(&u.entry));
    RefSilicon {
        id: s.id,
        title: s.title,
        chipset: match s.soc {
            ngfxe_desc::SocKind::Upp => "upp8m",
            ngfxe_desc::SocKind::Wd2
            | ngfxe_desc::SocKind::Tiku
            | ngfxe_desc::SocKind::Omap1
            | ngfxe_desc::SocKind::Mad
            | ngfxe_desc::SocKind::Rap => panic!("the reference boards have UPP8M dies only, not {:?}", s.soc),
        },
        asic_id: v(&u.asic_id),
        pdram: (pdram.base, pdram.bytes),
        dspwin: (dspwin.base, dspwin.bytes),
        flash_base: v(&u.flash_cs0),
        flash_raw_alias: v(&u.flash_raw_alias),
        entry: (entry.branch_at, entry.pc_at_branch),
    }
}

fn reassemble(board: &Board) -> RefBoard {
    let node = board.step_node;
    let silicon = node.silicon;
    let upp = silicon.upp().expect("UPP");
    let companion = node.companion().expect("a companion");
    let uem = companion.part.uem().expect("UEM");
    let setup = companion.uem_setup().expect("UEM setup");

    let mut flash = None;
    let mut sram = None;
    let mut panels = Vec::new();
    let mut lcd = None;
    // the board's key set, each key by its one wire (on the board's one node), as the record lists them
    let keys = board
        .keys
        .keys
        .iter()
        .map(|key| {
            let [(on, wire)] = key.wires else {
                panic!("{}: one wire", key.name)
            };
            assert_eq!(*on, node.id, "{}", key.name);
            match *wire {
                KeyWire::Matrix { col, row } => (key.name, col, row, 0),
                KeyWire::Pmic(input) => (
                    key.name,
                    0,
                    0,
                    match input {
                        PmicInput::Pwronx => 1,
                        PmicInput::Charger => 2,
                        PmicInput::Headset => 3,
                        PmicInput::Hook => 4,
                        PmicInput::SimOut => 5,
                    },
                ),
                KeyWire::Pin { .. }
                | KeyWire::PinMatrix { .. }
                | KeyWire::Line { .. }
                | KeyWire::UsbCable
                | KeyWire::Controller { .. } => {
                    panic!("{}: a wire no reference board has", key.name)
                }
            }
        })
        .collect();
    let mut camera = (None, 0, 0, 0);
    let mut ir = (None, 0, false);
    let mut fm = (false, 0, 0, 0, 0, 0, 0);
    for part in node.parts {
        for point in part.attach {
            let Attach::Upp(point) = point else {
                panic!("the reference boards are UPP boards: {point:?}")
            };
            match (point, part.fit.default_part()) {
                (UppPoint::FlashCs0, Some(PartRef::Mem(m))) => flash = Some((part, m)),
                (UppPoint::ExtRam { base, window }, Some(PartRef::Mem(m))) => {
                    sram = Some((part, m, v(base), v(window)))
                }
                (UppPoint::Lcd { reset_genio, view }, _) => {
                    for p in part.fit.parts() {
                        let PartRef::Panel(panel) = p else { panic!("a panel") };
                        panels.push(panel.id);
                    }
                    let view = v(view);
                    lcd = Some((v(reset_genio), (view.org_row, view.org_col, view.rows, view.cols)));
                }
                (UppPoint::Camera { ce_genio }, Some(PartRef::CameraHwa(h))) => {
                    camera.0 = Some(v(&h.model).0);
                    camera.3 = v(ce_genio);
                }
                (UppPoint::CameraSensor, Some(PartRef::CameraModule(m))) => {
                    let size = v(&m.size);
                    camera.1 = size.w;
                    camera.2 = size.h;
                }
                (
                    UppPoint::Ir {
                        sd_genio,
                        sd_active_high,
                    },
                    Some(PartRef::Ir(p)),
                ) => {
                    ir = (Some(p.name), v(sd_genio), v(sd_active_high));
                }
                (UppPoint::Genio3Wire { wr, clk, data }, Some(PartRef::Fm(p))) => {
                    let status = v(&p.status);
                    fm = (true, v(wr), v(clk), v(data), v(&p.write_level), status[0], status[1]);
                }
                // the RF die and the headset's amplifier: the record has none
                (UppPoint::RfBus { .. }, Some(PartRef::Rf(_)))
                | (UppPoint::HeadsetAmp { .. }, Some(PartRef::Amplifier(_))) => {}
                (point, part) => panic!("{}: unexpected {point:?} / {part:?}", board.id),
            }
        }
    }
    let (flash_part, flash_pkg) = flash.expect("flash");
    let (ram_part, ram_pkg, ram_base, ram_window) = sram.expect("sram");
    let mem_part = |p: &ngfxe_desc::Part, m: &ngfxe_desc::MemPackage| RefMemPart {
        reference: v(&p.refdes),
        code: v(&m.nokia_code),
        desc: v(&m.desc),
        die: m.vendor_die.value(),
    };
    let nor = flash_pkg.nor.expect("a NOR die");
    let jedec = v(&nor.jedec);
    let ram = ram_pkg.ram.expect("a RAM die");
    let (lcd_reset_genio, lcd_view) = lcd.expect("a display");

    // the self-test wiring, from its three owners and the board
    let nets: Vec<(&'static str, &'static str)> = node
        .links
        .iter()
        .map(|l| {
            let (Endpoint::Soc(a), Endpoint::Companion(0, b)) = (l.a, l.b) else {
                panic!("a SoC-to-PMIC net")
            };
            (a, b)
        })
        .collect();
    let mbus_pin = |role: NetRole| {
        node.links.iter().find_map(|l| match (l.kind, l.a) {
            (LinkKind::Net(r), Endpoint::Soc(p)) if r == role => Some(p),
            _ => None,
        })
    };
    let status = v(&setup.backup);
    let wiring = RefWiring {
        lines: v(&upp.testif_lines)
            .iter()
            .map(|l| (l.line, l.genio, l.upp_in, l.pin))
            .collect(),
        nets,
        loops: v(&uem.loops)
            .iter()
            .map(|l| {
                (
                    l.from,
                    l.to,
                    l.gate,
                    l.gate_level,
                    l.idle,
                    l.conds.iter().map(|c| (c.reg, c.mask, c.eq)).collect(),
                )
            })
            .collect(),
        mbus: mbus_pin(NetRole::MbusTx).zip(mbus_pin(NetRole::MbusRx)),
        uem_status: (status.set, status.clear),
        genio_float_level: v(&upp.genio_float_level),
        fm,
    };
    let lights = v(&setup.lights);
    let light = |o: LightOutput| match o {
        LightOutput::Dlight | LightOutput::DlightLevel => 0,
        LightOutput::Klight | LightOutput::KlightLevel => 1,
        LightOutput::Called1 => unreachable!("no reference board lights an LED by CALLED1"),
        LightOutput::Called2 => 2,
    };
    let battery = board.battery.expect("a pack");
    let min = board.legality.iter().find_map(|l| match l {
        Legality::MinSw { spelled, ev, .. } => Some((*spelled, ev.src())),
        _ => None,
    });
    RefBoard {
        id: board.id,
        title: board.title,
        silicon: silicon.id,
        companion: companion.part.id,
        backend: v(&companion.part.model).0,
        hwid: board.hwid.value().map(|h| h.first),
        min_mcusw: min,
        sysclk_hz: board.clocks.reference().map(|c| v(&c.hz)).expect("sysclk"),
        cbus_hz: board.clocks.bus(BusKind::Cbus).map(|c| v(&c.hz)).expect("cbus"),
        flash: RefFlash {
            bytes: v(&nor.geometry.total_bytes),
            regions: v(&nor.geometry.regions)
                .iter()
                .map(|r| (r.first_off, r.sector_bytes, r.count))
                .collect(),
            bank_bytes: v(&nor.geometry.bank_bytes),
            jedec: (jedec.mfr, jedec.dev, jedec.ext),
            part: mem_part(flash_part, flash_pkg),
            timing: (
                v(&nor.timing.program_ns),
                v(&nor.timing.erase_us),
                v(&nor.timing.erase_small_us),
                v(&nor.timing.suspend_ns),
            ),
        },
        sram: RefRam {
            base: ram_base,
            device_bytes: v(&ram.bytes),
            decode_bytes: ram_window,
            utram: v(&ram.kind) == RamKind::UtRam,
            part: mem_part(ram_part, ram_pkg),
        },
        one_package: std::ptr::eq(flash_part, ram_part),
        panels,
        lcd_reset_genio,
        lcd_view,
        keys,
        wiring,
        adc: setup.adc.iter().map(|a| (a.channel, a.value)).collect(),
        camera,
        charger: (
            v(&setup.charger.vchar_in),
            v(&setup.charger.vchar_out),
            v(&setup.charger.ichar_on),
            v(&setup.charger.ichar_off),
        ),
        battery: (
            battery.name,
            v(&battery.capacity_mah),
            v(&battery.r_int_mohm),
            v(&board.draw_ma),
        ),
        headset: (
            v(&setup.headset.detect_in),
            v(&setup.headset.detect_out),
            v(&setup.headset.hook_open),
            v(&setup.headset.hook_up),
            v(&setup.headset.hook_down),
        ),
        lights: (light(lights.display), light(lights.keypad)),
        ir,
    }
}

#[test]
fn every_reference_board_is_reassembled_field_for_field() {
    let got: Vec<RefBoard> = CATALOGUE.reference().boards().map(reassemble).collect();
    let want = ref_boards();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g, w, "board {}", w.id);
    }
}

#[test]
fn every_reference_die_is_reassembled_field_for_field() {
    for b in CATALOGUE.reference().boards() {
        let got = silicon_of(b);
        assert_eq!(got, ref_silicon(got.id), "{}", b.id);
    }
}

#[test]
fn the_reference_firmware_table_is_reassembled() {
    // the pinned firmware table: product, boards in order, landmarks; the reference boards' pairings, read from the
    // reference view, so a product added to the catalogue never edits it (add-a-phone case 4)
    let want = [
        (
            "RH-20",
            vec!["rh20-0901", "rh20-0910", "rh20-0913"],
            Some("data/signatures/rh20.toml"),
        ),
        ("RM-37", vec!["rm37"], Some("data/signatures/rh20.toml")),
    ];
    let got: Vec<(&str, Vec<&str>, Option<&str>)> = CATALOGUE
        .reference()
        .pairings()
        .map(|(_, f)| {
            (
                f.designator(ngfxe_desc::ImageRole::Mcu).expect("MCU"),
                f.boards.iter().map(|b| b.id).collect(),
                f.landmarks_path,
            )
        })
        .collect();
    assert_eq!(got, want);
    // and the boards' pinned order
    let order: Vec<&str> = CATALOGUE.reference().boards().map(|b| b.id).collect();
    assert_eq!(order, ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"]);
}
