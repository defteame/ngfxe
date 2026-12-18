// SPDX-License-Identifier: MPL-2.0

//! The UPP node's board facts (`ngfxe_node_upp::board`, `docs/architecture/overview.md#descriptor-rule`) for the four
//! reference boards: every value a run reads of a board, its silicon and its companion, against literals from the
//! reference implementation's board registry. No die.

use std::borrow::Cow;

use ngfxe_catalogue::CATALOGUE;
use ngfxe_ip_upp::stwire::{PinWiring, PwCond, PwLine, PwLoop, PwNet};
use ngfxe_node_upp::board::{
    BoardFacts, CameraFacts, FmFacts, FmModel, IrFacts, KeyLine, MemWin, PackFacts, board_facts,
};
use ngfxe_part_display::LcdView;
use ngfxe_part_mem::nor::{NorGeometry, NorJedec, NorRegion};
use ngfxe_pmic_uem::Backend;

// --- the self-test wiring all four fit: a copy of `ngfxe-ip-upp`'s `tests/stwire.rs` literal (no source compiles
// another package's file: `[layers.includes]`) ---------------------------------------------------------------------

const LINES: [PwLine; 13] = [
    PwLine {
        line: 0,
        genio: 0,
        upp_in: false,
        pin: "EARDATA",
    },
    PwLine {
        line: 1,
        genio: 1,
        upp_in: true,
        pin: "MICDATA",
    },
    PwLine {
        line: 2,
        genio: 2,
        upp_in: false,
        pin: "TXID",
    },
    PwLine {
        line: 3,
        genio: 3,
        upp_in: true,
        pin: "RXID",
    },
    PwLine {
        line: 4,
        genio: 4,
        upp_in: false,
        pin: "TXQD",
    },
    PwLine {
        line: 5,
        genio: 5,
        upp_in: true,
        pin: "RXQD",
    },
    PwLine {
        line: 6,
        genio: 6,
        upp_in: false,
        pin: "AUXDA",
    },
    PwLine {
        line: 7,
        genio: 7,
        upp_in: true,
        pin: "UEMINT",
    },
    PwLine {
        line: 8,
        genio: 8,
        upp_in: false,
        pin: "SLEEPX",
    },
    PwLine {
        line: 9,
        genio: 9,
        upp_in: true,
        pin: "SLEEPCLK",
    },
    PwLine {
        line: 12,
        genio: 16,
        upp_in: false,
        pin: "GENIO29",
    },
    PwLine {
        line: 13,
        genio: 17,
        upp_in: true,
        pin: "GENIO31",
    },
    PwLine {
        line: 14,
        genio: 18,
        upp_in: false,
        pin: "GENIO30",
    },
];

const NETS: [PwNet; 15] = [
    PwNet {
        upp_pin: "EARDATA",
        peer_pin: "EARDATA",
    },
    PwNet {
        upp_pin: "MICDATA",
        peer_pin: "MICDATA",
    },
    PwNet {
        upp_pin: "TXID",
        peer_pin: "TXID",
    },
    PwNet {
        upp_pin: "RXID",
        peer_pin: "RXID",
    },
    PwNet {
        upp_pin: "TXQD",
        peer_pin: "TXQD",
    },
    PwNet {
        upp_pin: "RXQD",
        peer_pin: "RXQD",
    },
    PwNet {
        upp_pin: "AUXDA",
        peer_pin: "AUXD",
    },
    PwNet {
        upp_pin: "UEMINT",
        peer_pin: "UEMINT",
    },
    PwNet {
        upp_pin: "SLEEPX",
        peer_pin: "SLEEPX",
    },
    PwNet {
        upp_pin: "SLEEPCLK",
        peer_pin: "SLEEPCLK",
    },
    PwNet {
        upp_pin: "GENIO29",
        peer_pin: "SIMCLKI",
    },
    PwNet {
        upp_pin: "GENIO31",
        peer_pin: "SIMIODAI",
    },
    PwNet {
        upp_pin: "GENIO30",
        peer_pin: "SIMIOCTRL",
    },
    PwNet {
        upp_pin: "MBUSTX",
        peer_pin: "MBUSTX",
    },
    PwNet {
        upp_pin: "MBUSRX",
        peer_pin: "MBUSRX",
    },
];

const AUDIO_BIAS_3: [PwCond; 1] = [PwCond {
    reg: 0x0A,
    mask: 0x0008,
    eq: 0x0008,
    device: None,
}];
const CBCTRL3_10: [PwCond; 1] = [PwCond {
    reg: 0x1B,
    mask: 0x0400,
    eq: 0x0400,
    device: None,
}];
const CBCTRL2_5: [PwCond; 1] = [PwCond {
    reg: 0x0C,
    mask: 0x0020,
    eq: 0x0020,
    device: None,
}];

static LOOPS: [PwLoop; 7] = [
    PwLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&AUDIO_BIAS_3),
    },
    PwLoop {
        from: "TXID",
        to: "RXID",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL3_10),
    },
    PwLoop {
        from: "TXQD",
        to: "RXQD",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL3_10),
    },
    PwLoop {
        from: "AUXD",
        to: "UEMINT",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "SLEEPX",
        to: "SLEEPCLK",
        gate: None,
        gate_level: 1,
        idle: 0,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "SIMCLKI",
        to: "SIMIODAI",
        gate: Some("SIMIOCTRL"),
        gate_level: 1,
        idle: 1,
        cond: Cow::Borrowed(&CBCTRL2_5),
    },
    PwLoop {
        from: "MBUSTX",
        to: "MBUSRX",
        gate: None,
        gate_level: 1,
        idle: 1,
        cond: Cow::Borrowed(&[]),
    },
];

static WIRING: PinWiring = PinWiring {
    line: Cow::Borrowed(&LINES),
    net: Cow::Borrowed(&NETS),
    loops: Cow::Borrowed(&LOOPS),
    mbus_tx: Some("MBUSTX"),
    mbus_rx: Some("MBUSRX"),
    uem_status_set: 0x0800,
    uem_status_clear: 0x0020,
    genio_float_level: 1,
};

/// The FM tuner the four boards fit: the TEA5767 on GenIO 8, 11 and 12 (W/R, CLOCK, DATA), written at W/R high, its
/// read frame's status bytes off the air both zero.
const FM: FmFacts = FmFacts {
    wr: 8,
    clk: 11,
    data: 12,
    model: FmModel::Tea5767 {
        write_level: true,
        status: [0x00, 0x00],
    },
};

// --- the rest of the board's facts -----------------------------------------------------------------------------------

/// The keypad and the UEM inputs named as keys, which both products fit: (name, column, row, wire), wire 0 the matrix,
/// wires 1–5 the five UEM inputs.
const KEYS: [(&str, u8, u8, u8); 27] = [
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
];

/// Where the four reference boards differ.
struct Want {
    /// The board's id and title.
    board: (&'static str, &'static str),
    /// The silicon's id, title and ASIC id.
    silicon: (&'static str, &'static str, u16),
    /// The companion's id and title.
    companion: (&'static str, &'static str),
    /// The external RAM's decoded bytes, device bytes and kind.
    sram: (u32, u32, u8),
    /// The NOR's JEDEC identity.
    jedec: NorJedec,
    /// The battery pack's capacity, mAh.
    battery_mah: u32,
    /// The IrDA transceiver's part name.
    ir: &'static str,
}

/// A registered board's facts, resolved as the catalogue resolves it.
fn facts(id: &str) -> BoardFacts {
    let b = CATALOGUE
        .board(id)
        .unwrap_or_else(|| panic!("board {id} is not registered"));
    let n = b.step_node;
    let f =
        board_facts(b, n, n.silicon, n.companion().expect("a companion")).unwrap_or_else(|e| panic!("board {id}: {e}"));
    // the machine configuration id (the hash's input): the facts' three ids, and for a board outside the reference set
    // its pinned machine digest (`ngfxe_catalogue::machine_config_id`)
    let ids = format!("{}+{}+{}", f.board_id, f.silicon_id, f.companion_id);
    let want = if ngfxe_catalogue::is_reference(b.id) {
        ids
    } else {
        let pin = ngfxe_catalogue::pinned_digest(b.id).unwrap_or_else(|| panic!("board {id}: no pinned digest"));
        format!("{ids}#{pin:016x}")
    };
    assert_eq!(ngfxe_catalogue::machine_config_id(b), want);
    f
}

/// Every value a run reads of a board, against the board's recorded literal.
fn check(w: &Want) {
    let f = facts(w.board.0);
    assert_eq!((f.board_id, f.board_title), w.board);
    assert_eq!((f.silicon_id, f.silicon_title, f.asic_id), w.silicon);
    assert_eq!((f.companion_id, f.companion_title), w.companion);

    // the clocks
    assert_eq!((f.machine_hz, f.cbus_hz), (26_000_000, 1_000_000));
    // the silicon and the entry rule
    assert_eq!(
        f.pdram,
        MemWin {
            base: 0,
            bytes: 0x0010_0000
        }
    );
    assert_eq!(
        f.dspwin,
        MemWin {
            base: 0x007F_FF00,
            bytes: 0x100
        }
    );
    assert_eq!((f.flash_base, f.flash_raw_alias), (0x0100_0000, 0x0900_0000));
    assert_eq!((f.entry_branch_at, f.entry_pc_at_branch), (0x0100_0100, 0x0100_0108));
    // the memory (the NOR's geometry, times and identity)
    assert_eq!(
        f.sram,
        MemWin {
            base: 0x0300_0000,
            bytes: w.sram.0
        }
    );
    assert_eq!((f.sram_device_bytes, f.sram_kind), (w.sram.1, w.sram.2));
    assert_eq!(f.flash_bytes, 0x0100_0000);
    let regions = [
        NorRegion {
            first_off: 0,
            sector_bytes: 0x1_0000,
            count: 255,
        },
        NorRegion {
            first_off: 0xFF_0000,
            sector_bytes: 0x2000,
            count: 8,
        },
    ];
    assert_eq!(
        f.nor_geometry,
        NorGeometry::new(
            "128 Mbit x16 boot-block NOR (top parameter block)",
            &regions,
            0x0100_0000,
            0x0010_0000
        )
    );
    assert_eq!(f.nor_jedec, w.jedec);
    let t = f.nor_timing;
    assert_eq!(
        (t.program_ns, t.erase_us, t.erase_small_us, t.suspend_ns),
        (11_500, 700_000, 200_000, 20_000)
    );
    // the companion and its setup, the pack with them
    assert_eq!(f.uem_backend, Backend::UemkEdge);
    assert_eq!(f.adc, [(12, 0x0300), (5, 0x03FF)]);
    assert_eq!(
        (f.vchar_in, f.vchar_out, f.ichar_on, f.ichar_off),
        (0x0174, 0x0002, 0x0180, 0x0004)
    );
    assert_eq!(
        (f.detect_in, f.detect_out, f.hook_open, f.hook_up, f.hook_down),
        (0x0000, 0x03F0, 0x03F5, 0x0296, 0x0195)
    );
    assert_eq!(f.backup_status, (0x0800, 0x0020));
    assert_eq!(
        f.battery,
        Some(PackFacts {
            name: "BLD-3",
            capacity_mah: w.battery_mah,
            r_int_mohm: 150,
        })
    );
    assert_eq!(f.draw_ma, 15);
    // the display (the view)
    assert_eq!(f.panels, ["lds172", "x4", "sed15g10ito"]);
    assert_eq!(f.lcd_reset_genio, 4);
    assert_eq!(
        f.lcd_view,
        LcdView {
            org_row: 1,
            org_col: 1,
            rows: 130,
            cols: 130
        }
    );
    assert_eq!(f.lcd_view, LcdView::GLASS);
    // the camera and the IrDA port (the sensor)
    assert_eq!(
        f.camera,
        Some(CameraFacts {
            hwa: "stv0900-3",
            sensor_w: 352,
            sensor_h: 288,
            ce_genio: 26,
        })
    );
    assert_eq!(
        f.ir,
        Some(IrFacts {
            part: w.ir,
            sd_genio: 10,
            sd_active_high: true,
        })
    );
    // the keys (`BoardFacts::keys`): every key of the board's set wired once, under its index in the set
    let pad = ngfxe_catalogue::face::keypad(CATALOGUE.board(w.board.0).expect("registered")).expect("a keypad");
    assert_eq!(f.keys.len(), pad.keys.len());
    let keys: Vec<(&str, u8, u8, u8)> = f
        .keys
        .iter()
        .enumerate()
        .map(|(i, (key, line))| {
            assert_eq!(usize::from(*key), i, "every key once, in the set's order");
            let (wire, col, row) = match *line {
                KeyLine::Matrix { col, row } => (0, col, row),
                KeyLine::Power => (1, 0, 0),
                KeyLine::Charger => (2, 0, 0),
                KeyLine::Headset => (3, 0, 0),
                KeyLine::Hook => (4, 0, 0),
                KeyLine::SimOut => (5, 0, 0),
                KeyLine::Pin { pin } => (6, pin, 0),
                KeyLine::Line { port, bit } => (7, port, bit),
            };
            (pad.keys[i].name, col, row, wire)
        })
        .collect();
    assert_eq!(keys, KEYS);
    // the lights: DLIGHT on both
    assert_eq!((f.lights_display, f.lights_keypad), (0, 0));
    // the self-test wiring, field for field, and the FM tuner
    assert_eq!(f.wiring.as_ref(), Some(&WIRING));
    assert_eq!(f.fm, Some(FM));
}

/// The catalogue's reference boards are the four tested below, in this order. Any other board is checked by the
/// catalogue's rules, never added to this list.
#[test]
fn the_catalogue_holds_the_four_boards() {
    let ids: Vec<&str> = CATALOGUE.reference().boards().map(|b| b.id).collect();
    assert_eq!(ids, ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"]);
}

/// HWID 0901: UPP8M v3.01B2, the M-die combo with its `0x00100004` decode.
#[test]
fn rh20_0901() {
    check(&Want {
        board: ("rh20-0901", "Nokia 6220 (RH-20), HWID 0901"),
        silicon: ("upp8m-v3.01b2", "UPP8M v3.01B2 (F751542A, C035; 4375017)", 0x1131),
        companion: ("uemk-edge", "UEMK_EDGE (4370959)"),
        sram: (0x0010_0004, 0x0010_0000, 0),
        jedec: NorJedec {
            mfr: 0x00EC,
            dev: 0x22F0,
            ext: 0x00E4,
        },
        battery_mah: 780,
        ir: "RPM960-H7E3A",
    });
}

/// HWID 0910: UPP8M v3.5 (SB-012), the M-die combo.
#[test]
fn rh20_0910() {
    check(&Want {
        board: ("rh20-0910", "Nokia 6220 (RH-20), HWID 0910"),
        silicon: ("upp8m-v3.5", "UPP8M v3.5 (F751542I, C035; 4375019)", 0x1130),
        companion: ("uemk-edge", "UEMK_EDGE (4370959)"),
        sram: (0x0010_0004, 0x0010_0000, 0),
        jedec: NorJedec {
            mfr: 0x00EC,
            dev: 0x22F0,
            ext: 0x00E4,
        },
        battery_mah: 780,
        ir: "RPM960-H7E3A",
    });
}

/// HWID 0913: UPP8M v3.5, the A-die combo (SB-017) whose UtRAM is the whole 2 MiB window and whose JEDEC id is the
/// chosen of five candidates.
#[test]
fn rh20_0913() {
    check(&Want {
        board: ("rh20-0913", "Nokia 6220 (RH-20), HWID 0913 (the bench unit)"),
        silicon: ("upp8m-v3.5", "UPP8M v3.5 (F751542I, C035; 4375019)", 0x1130),
        companion: ("uemk-edge", "UEMK_EDGE (4370959)"),
        sram: (0x0020_0000, 0x0020_0000, 1),
        jedec: NorJedec {
            mfr: 0x00EC,
            dev: 0x22F8,
            ext: 0x701D,
        },
        battery_mah: 780,
        ir: "RPM960-H7E3A",
    });
}

/// The TB3 board: UPP8M v2.2 and UEMK 4.4, combo 4341445, the 720 mAh pack, the transceiver named for what the firmware
/// drives.
#[test]
fn rm37() {
    check(&Want {
        board: ("rm37", "Nokia 6610i (RM-37), TB3"),
        silicon: ("upp8m-v2.2", "UPP8M v2.2 (F751986B, C035; 4370873)", 0x1120),
        companion: ("uemk-4.4", "UEMK 4.4 (4370825)"),
        sram: (0x0010_0000, 0x0010_0000, 0),
        jedec: NorJedec {
            mfr: 0x00EC,
            dev: 0x22F0,
            ext: 0x00E4,
        },
        battery_mah: 720,
        ir: "IrDA transceiver (SD on GENIO10)",
    });
}

/// The UPP2M's rows with their boards' flash (`docs/architecture/families/upp.md#the-upp2m`), on a registered board that
/// has one NOR and no external RAM: the node takes the die, its ASIC id, its API RAM of 4 KiB and the DSP's flash window
/// of 2 MiB, and the sector map covers the part and ends in eight sectors of 8 KiB.
#[test]
fn a_upp2m_builds_with_its_flash_and_no_external_ram() {
    use ngfxe_desc::soc::upp::UppPoint;
    use ngfxe_desc::{Attach, Fitment, Node, Part, PartRef};
    use ngfxe_parts::{nor, upp};

    let b = CATALOGUE.board("nhm7-0801").expect("registered");
    let n = b.step_node;
    for (die, flash, asic_id, jedec_dev, bytes) in [
        (&upp::UPP2M_V1_0, &nor::NOR_4341373, 0x1201, 0x8823, 0x0020_0000),
        (&upp::UPP2M_V2, &nor::NOR_2MX16_VFBGA44, 0x2201, 0x8828, 0x0040_0000),
    ] {
        let parts: Vec<&'static Part> = n
            .parts
            .iter()
            .map(|p| -> &'static Part {
                if p.attaches(|a| matches!(a, Attach::Upp(UppPoint::FlashCs0))) {
                    Box::leak(Box::new(Part {
                        fit: Fitment::One(PartRef::Mem(flash)),
                        ..**p
                    }))
                } else {
                    p
                }
            })
            .collect();
        let n: &'static Node = Box::leak(Box::new(Node {
            parts: Box::leak(parts.into_boxed_slice()),
            ..*n
        }));
        let f =
            board_facts(b, n, die, n.companion().expect("a companion")).unwrap_or_else(|e| panic!("{}: {e}", die.id));
        assert_eq!((f.silicon_id, f.asic_id), (die.id, asic_id));
        assert_eq!(f.sram, MemWin { base: 0, bytes: 0 });
        assert_eq!(f.api_ram_bytes, Some(0x1000));
        assert_eq!(
            (f.nor_jedec.mfr, f.nor_jedec.dev, f.flash_bytes),
            (0x20, jedec_dev, bytes)
        );
        let sectors = f.nor_geometry.regions();
        assert_eq!(sectors.iter().map(|r| r.sector_bytes * r.count).sum::<u32>(), bytes);
        let top = sectors.last().expect("a sector map");
        assert_eq!(
            (top.first_off, top.sector_bytes, top.count),
            (bytes - 0x1_0000, 0x2000, 8)
        );
        let dsp = f.dsp.expect("the DSP's map");
        assert_eq!(
            (dsp.flash.dsp, dsp.flash.mcu, dsp.flash.bytes),
            (Some(0x0080_0000), 0x0100_0000, 0x0020_0000)
        );
    }
}

/// The node (`ngfxe_node_upp::boot_state`) and the tools (`ngfxe_fw_mcu::entry::entry_decode`) read the same reset
/// branch and take the same entry (both through `ngfxe_isa_arm::b_always_target`), over branches backwards, forwards,
/// to themselves and at the immediate's extremes; each registered board's rule and flash base are the DCT-4 image
/// format's. A word that is not an always-condition `B` (a blank die's, an encrypted image's, a `BL`) is decoded by
/// neither, and the node starts at the reset branch itself.
#[test]
fn the_nodes_boot_state_is_the_reset_branch_the_tools_decode() {
    use ngfxe_emu_core::build::{BootState, LaidMedia};
    use ngfxe_fw_mcu::entry::{EntryRule, entry_decode};
    use ngfxe_node_upp::boot_state;

    let words: [u32; 11] = [
        0xEA00_03BE,
        0xEA00_0000,
        0xEAFF_FFFE,
        0xEA7F_FFFF,
        0xEA80_0000,
        0xEAFF_FFFF,
        0xEA03_FFC0,
        0xFFFF_FFFF,
        0x1234_5678,
        0xEB00_0010,
        0x0A00_0010,
    ];
    let mut n = 0;
    for b in CATALOGUE.boards() {
        let f = facts(b.id);
        let rule = EntryRule {
            branch_at: f.entry_branch_at,
            pc_at_branch: f.entry_pc_at_branch,
        };
        // the opener checks an image against this rule too (`ngfxe_emu_session::open::dct4`): a die of another rule
        // changes one of them
        assert_eq!(
            (rule, f.flash_base),
            (EntryRule::DCT4, ngfxe_fw_mcu::DCT4_LINK_BASE),
            "{}",
            b.id
        );
        let off = (f.entry_branch_at - f.flash_base) as usize;
        for w in words {
            let mut die = vec![0xFFu8; f.flash_bytes as usize];
            die[off..off + 4].copy_from_slice(&w.to_be_bytes());
            let tools = entry_decode(&die, f.flash_base, rule);
            let boot = boot_state(
                &f,
                &LaidMedia::one(ngfxe_node_upp::surface::NOR, die.into_boxed_slice()),
            );
            assert_eq!(boot.word, w, "{}: {w:#010X}", b.id);
            match tools {
                Ok(entry) => assert_eq!(boot.entry, entry, "{}: {w:#010X}", b.id),
                Err(_) => assert_eq!(boot.entry, f.entry_branch_at, "{}: {w:#010X}", b.id),
            }
        }
        // no NOR laid: no word read, the reset branch (the node refuses the build itself)
        assert_eq!(
            boot_state(&f, &LaidMedia::default()),
            BootState::at(f.entry_branch_at),
            "{}",
            b.id
        );
        n += 1;
    }
    assert!(n >= 4, "the registered boards: {n}");
}
