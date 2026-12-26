// SPDX-License-Identifier: MPL-2.0

//! The TIKU node built from its descriptors on a test die.

mod support;

use ngfxe_cpu_arm::ArmBus;
use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::soc::tiku::{PinUse, TikuPoint};
use ngfxe_desc::{Attach, Fact, Fitment, MemPackage, NorDie, NorGeometry, Part, PartRef, ResolvedNode};
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::Origin;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, RtcBackup};
use ngfxe_emu_core::{AccessCtx, AgentId, Node, StepNode, Time};
use ngfxe_ip_wd2::brain::Row;
use ngfxe_node_tiku::bootrom::{self, F9A, STATUS, STATUS_VALUE};
use ngfxe_node_tiku::dsp_views::{
    ADSP, API_RAM, CDSP, FLASH_BASE, FLASH_BYTES, RESET_PAGE, SDRAM_WINDOW, SDRAM_WINDOW_BYTES, SHARED_RAM,
};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_pmic_uem::RtcState;
use ngfxe_products_tiku::products::rh12::{RH12_0660, RH12_0700, RH12_0720};
use ngfxe_subsys_lead3::bus::Lead3Side;
use ngfxe_subsys_lead3::instance::IO;

/// The first board's node.
fn board() -> ResolvedNode {
    ResolvedNode::of(&RH12_0660, NODE).unwrap()
}

/// `die` laid in the NOR slot, or nothing laid.
fn media(die: Option<&[u8]>) -> LaidMedia {
    let mut media = LaidMedia::default();
    if let Some(bytes) = die {
        media.media.push(LaidMedium {
            slot: NOR_SLOT,
            bytes: bytes.to_vec().into_boxed_slice(),
        });
    }
    media
}

fn build(die: Option<&[u8]>) -> Result<TikuNode, NodeRefusal> {
    TikuBuilder::build(
        &board(),
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media(die),
        &Accel::default(),
    )
}

/// An erased die with `code`, ARM words, at the entry.
fn die(code: &[u32]) -> Vec<u8> {
    let mut d = vec![0xFF; board_facts(&board()).unwrap().nor_bytes];
    for (k, w) in code.iter().enumerate() {
        d[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    d
}

/// Steps until the node stops, at most `n`.
fn run(node: &mut TikuNode, n: u64) -> Option<String> {
    let tps = TIME_BASE.master_hz() / TIME_BASE.step_hz();
    for s in 1..=n {
        let _ = node.run_agent(AgentId(0), Time(s * tps));
        node.device_phase(Time(s * tps));
        if let Some(stop) = node.take_stop() {
            return Some(stop);
        }
    }
    None
}

fn refusal(r: Result<TikuNode, NodeRefusal>) -> String {
    match r {
        Ok(_) => panic!("built"),
        Err(e) => format!("{e}"),
    }
}

#[test]
fn a_node_needs_its_die() {
    assert!(refusal(build(None)).contains("no die is laid"));
    assert!(refusal(build(Some(&[0xFF; 16]))).contains("rh12-0660"));
}

/// A second net on an MBUS line is refused, as on the UPP node, not wired to the last.
#[test]
fn two_nets_on_one_mbus_line_refuse_the_board() {
    use ngfxe_desc::{LinkKind, NetRole};
    let b = board();
    let tx = b
        .node
        .links
        .iter()
        .find(|l| matches!(l.kind, LinkKind::Net(NetRole::MbusTx)))
        .copied()
        .unwrap();
    let links: Vec<_> = b.node.links.iter().copied().chain([tx]).collect();
    let node = Box::leak(Box::new(ngfxe_desc::Node {
        links: Box::leak(links.into_boxed_slice()),
        ..*b.node
    }));
    let twice = ResolvedNode { node, ..b };
    let die = die(&[]);
    let r = TikuBuilder::build(
        &twice,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media(Some(&die)),
        &Accel::default(),
    );
    assert!(refusal(r).contains("two nets carry one MBUS line"));
    assert!(build(Some(&die)).is_ok(), "the board as registered builds");
}

#[test]
fn the_board_s_facts_are_its_nor_s() {
    let f = board_facts(&board()).unwrap();
    assert_eq!(
        (
            f.board_id,
            f.nor_bytes,
            f.flash_base,
            (f.nor_jedec.mfr, f.nor_jedec.dev, f.nor_jedec.ext)
        ),
        ("rh12-0660", 0x0100_0000, 0, (0x00EC, 0x22F8, 0x001D))
    );
}

#[test]
fn the_core_starts_at_the_entry_in_supervisor_mode_with_interrupts_masked() {
    let n = build(Some(&die(&[]))).unwrap();
    assert_eq!((n.core().pc(), n.core().cpsr()), (ENTRY, 0xD3));
    assert_eq!(n.kind(), "tiku");
    assert_eq!(n.agents().len(), 3);
    assert_eq!(n.fab().entry_word(), 0xFFFF_FFFF, "an erased header");
    assert!(!n.may_sleep(), "no gate is built");
    let mut names: Vec<String> = n.sections().iter().map(|s| format!("{}", s.name)).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all, "each section's name once");
    assert!(
        names.iter().any(|s| s == "nand"),
        "the second flash in a section of its own: {names:?}"
    );
}

/// A declared ROM entry returns its body's value; an undeclared ROM address stops the run, naming the address.
#[test]
fn the_boot_rom_runs_its_declared_entries_and_stops_at_any_other() {
    let code = [
        0xE59F_0010, // ldr r0, =status entry | thumb
        0xE1A0_E00F, // mov lr, pc
        0xE12F_FF10, // bx r0
        0xE1A0_4000, // mov r4, r0
        0xE59F_F004, // ldr pc, =an address nobody declared
        0xEAFF_FFFE, // b .
        0x0C00_0000 + u32::from(STATUS.off) + 1,
        0x0C00_0F80,
    ];
    let mut n = build(Some(&die(&code))).unwrap();
    let stop = run(&mut n, 100).expect("the run stops");
    assert!(stop.contains("0x0C000F80"), "{stop}");
    assert_eq!(n.core().gpr(4), u32::from(STATUS_VALUE));
    let k = bootrom::ENTRIES.iter().position(|e| *e == STATUS).unwrap();
    assert_eq!(n.fab().rom_calls[k], 1);
}

/// The entry a protected file's opening calls returns at once, with the caller's registers as they were, and the code
/// after the call runs.
#[test]
fn the_boot_rom_entry_of_a_protected_file_returns_and_the_code_goes_on() {
    let code = [
        0xE3A0_0055, // mov r0, #0x55
        0xE59F_4010, // ldr r4, =the entry | thumb
        0xE1A0_E00F, // mov lr, pc
        0xE12F_FF14, // bx r4
        0xE3A0_5001, // mov r5, #1
        0xEAFF_FFFE, // b .
        0xE1A0_0000, // nop
        0x0C00_0000 + u32::from(F9A.off) + 1,
    ];
    let mut n = build(Some(&die(&code))).unwrap();
    assert_eq!(run(&mut n, 100), None);
    assert_eq!((n.core().gpr(0), n.core().gpr(5)), (0x55, 1));
    let k = bootrom::ENTRIES.iter().position(|e| *e == F9A).unwrap();
    assert_eq!(n.fab().rom_calls[k], 1);
}

/// Reads DSP `k`'s data word at program byte `b` through its bus.
fn dsp_word(n: &mut TikuNode, k: usize, b: u32) -> Option<u32> {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    f.d.running = f.running;
    let v = C55xBus::read(f, b / 2, Origin { pc: 0, lr: 0, mode: 0 });
    f.running = 0;
    f.d.running = 0;
    v.ok().map(u32::from)
}

/// Each DSP's block is the MCU's window onto it, 32-bit cells big-endian (high half first). The A-DSP's two windows are
/// its block's first 128 KiB; the reset vector's page shows `0x80FF00`.
#[test]
fn each_dsp_reads_what_the_mcu_wrote_through_its_window() {
    let mut n = build(Some(&die(&[]))).unwrap();
    for (mcu, k, b) in [
        (0x0C0A_00C0, CDSP, 0x80_00C0),
        (0x0C0B_0400, CDSP, 0x81_0400),
        (0x0C0A_FF00, CDSP, 0x80_FF00),
        (0x0C09_0100, ADSP, 0x80_0100),
        (0x0C0E_FF00, ADSP, 0x81_FF00),
        (0x0C09_FF00, ADSP, 0x80_FF00),
    ] {
        let f = n.fab_mut();
        let mut bus = Bus {
            views: core::slice::from_mut(&mut f.view),
            view: 0,
            stores: &mut f.stores,
            devs: &mut *f.d,
            ctx: &mut f.cx,
            obs: &mut f.obs,
        };
        bus.write32(&AccessCtx::harness(Time::ZERO), mcu, 0x1234_5678);
        assert_eq!(dsp_word(&mut n, k, b), Some(0x1234), "DSP {k} at 0x{b:06X}");
        assert_eq!(dsp_word(&mut n, k, b + 2), Some(0x5678), "DSP {k} at 0x{:06X}", b + 2);
    }
    for k in [CDSP, ADSP] {
        assert_eq!(dsp_word(&mut n, k, RESET_PAGE), Some(0x1234), "DSP {k}'s reset page");
    }
    // past the windows: the rest of the A-DSP's block, and each DSP's internal RAM
    assert_eq!(dsp_word(&mut n, ADSP, 0x83_00C0), Some(0));
    assert_eq!(dsp_word(&mut n, CDSP, 0x2_7FFE), Some(0));
    assert_eq!(dsp_word(&mut n, CDSP, 0x2_8000), None, "past the 80 K words");
}

/// Each DSP's flash window follows its `SCR` nibble: the NOR from nibble × 2 MiB, 16-bit words least significant byte
/// first.
#[test]
fn each_dsp_s_flash_window_follows_its_nibble() {
    let mut d = die(&[]);
    d[0x80_0000..0x80_0004].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    d[0..2].copy_from_slice(&[0xAB, 0xCD]);
    let mut n = build(Some(&d)).unwrap();
    assert_eq!(
        dsp_word(&mut n, CDSP, FLASH_BASE),
        Some(0xCDAB),
        "nibble 0: the NOR's start"
    );
    n.fab_mut().d.brain.out[Row::Scr as usize] = 0x4400_0000;
    n.loaded();
    for k in [CDSP, ADSP] {
        assert_eq!(dsp_word(&mut n, k, FLASH_BASE), Some(0x2211), "DSP {k}, nibble 4");
        assert_eq!(dsp_word(&mut n, k, FLASH_BASE + 2), Some(0x4433));
        assert_eq!(n.fab().dsps[k].flash, (FLASH_BASE, 0x80_0000, FLASH_BYTES));
        // a fetch swaps each halfword's bytes: the same two words in the DSP's order
        let f = n.fab_mut();
        f.running = 1 + k as u8;
        let mut code = [0u8; 4];
        assert_eq!(C55xBus::fetch(f, FLASH_BASE, &mut code), 4);
        f.running = 0;
        assert_eq!(code, [0x22, 0x11, 0x44, 0x33], "DSP {k}'s fetch");
    }
}

/// Each DSP's SDRAM window (`dsp_views::SDRAM_WINDOW`) shows MCU `0x0A400000` up, MCU halfword `2w` as DSP word `w`
/// (as the 6230's music server lays a tune for the A-DSP). The MCU reads a DSP's write, a fetch swaps each halfword's
/// bytes, and the window ends at the flash window.
#[test]
fn each_dsp_reads_the_mcus_sdram_in_its_byte_order() {
    let mut n = build(Some(&die(&[]))).unwrap();
    assert_eq!(SDRAM_WINDOW + SDRAM_WINDOW_BYTES, FLASH_BASE);
    let mcu = |n: &mut TikuNode, a: u32, w: Option<u32>| -> u32 {
        let f = n.fab_mut();
        let mut bus = Bus {
            views: core::slice::from_mut(&mut f.view),
            view: 0,
            stores: &mut f.stores,
            devs: &mut *f.d,
            ctx: &mut f.cx,
            obs: &mut f.obs,
        };
        let ac = AccessCtx::harness(Time::ZERO);
        match w {
            Some(v) => {
                bus.write32(&ac, a, v);
                v
            }
            None => bus.read32(&ac, a),
        }
    };
    for (k, off) in [(CDSP, 0x10u32), (ADSP, 0xA_0FD4)] {
        // the start-up tune's header as the MCU lays it: "MThd" read as the DSP's words 0x4D54 0x6864
        mcu(&mut n, 0x0A40_0000 + off, Some(0x6864_4D54));
        assert_eq!(dsp_word(&mut n, k, SDRAM_WINDOW + off), Some(0x4D54), "DSP {k}");
        assert_eq!(dsp_word(&mut n, k, SDRAM_WINDOW + off + 2), Some(0x6864), "DSP {k}");
        // a DSP's write the MCU reads
        let f = n.fab_mut();
        f.running = 1 + k as u8;
        f.d.running = f.running;
        let wrote = C55xBus::write(
            f,
            (SDRAM_WINDOW + off + 4) / 2,
            0xBEEF,
            Origin { pc: 0, lr: 0, mode: 0 },
        );
        let mut code = [0u8; 4];
        let fetched = C55xBus::fetch(f, SDRAM_WINDOW + off, &mut code);
        f.running = 0;
        f.d.running = 0;
        assert!(wrote.is_ok(), "DSP {k}'s write");
        assert_eq!(
            mcu(&mut n, 0x0A40_0000 + off + 4, None) & 0xFFFF,
            0xBEEF,
            "the MCU reads DSP {k}'s word"
        );
        assert_eq!((fetched, code), (4, [0x4D, 0x54, 0x68, 0x64]), "DSP {k}'s fetch");
    }
}

/// Each DSP's API RAM, at data word `0x16000`, is the MCU's: a word the MCU stores is two DSP data words, low half
/// first (`devs::ApiWindow`).
#[test]
fn each_dsp_reads_its_api_ram_as_the_mcu_wrote_it() {
    let mut n = build(Some(&die(&[]))).unwrap();
    for (mcu, k) in [(0x0C20_0010, CDSP), (0x0C21_0010, ADSP)] {
        let f = n.fab_mut();
        let mut bus = Bus {
            views: core::slice::from_mut(&mut f.view),
            view: 0,
            stores: &mut f.stores,
            devs: &mut *f.d,
            ctx: &mut f.cx,
            obs: &mut f.obs,
        };
        bus.write32(&AccessCtx::harness(Time::ZERO), mcu, 0xCAFE_F00D);
        let b = API_RAM + 0x10;
        assert_eq!(dsp_word(&mut n, k, b), Some(0xF00D), "DSP {k}");
        assert_eq!(dsp_word(&mut n, k, b + 2), Some(0xCAFE), "DSP {k}");
    }
}

/// Each DSP's I/O view is the RHEA dual view: its own pages' blocks at `o = 2p` from its window, and the 2G body from
/// port `0x4000` in both.
#[test]
fn each_dsp_reaches_its_pages_and_the_body_on_its_rhea_view() {
    let n = build(Some(&die(&[]))).unwrap();
    let names = |k: usize| -> Vec<(u32, &'static str)> {
        n.fab().dsps[k].views[IO]
            .regions()
            .iter()
            .map(|r| (r.base, r.name))
            .collect()
    };
    let (c, a) = (names(CDSP), names(ADSP));
    for (o, name) in [
        (0x5500, "DSPMIF.CDSP"),
        (0x2000, "LEAD3MMI.CDSP"),
        (0x5000, "DSPPLL"),
        (0x8000, "CTSI"),
    ] {
        assert!(c.contains(&(o, name)), "C-DSP: {name} at 0x{o:04X}: {c:?}");
    }
    for (o, name) in [
        (0x5500, "DSPMIF.ADSP"),
        (0x2000, "LEAD3MMI.ADSP"),
        (0x8000, "CTSI"),
        (0x8900, "MFI"),
    ] {
        assert!(a.contains(&(o, name)), "A-DSP: {name} at 0x{o:04X}: {a:?}");
    }
    assert!(c.contains(&(0x8900, "MFI")) && !c.iter().any(|r| r.1 == "CTSI.CDSP"));
    assert!(!a.iter().any(|r| r.1 == "DSPMIF.CDSP" || r.1 == "BRAIN"));
}

/// Each DSP's memory and I/O views are sections.
#[test]
fn each_dsp_s_views_are_its_own_sections() {
    let n = build(Some(&die(&[]))).unwrap();
    let names: Vec<String> = n.sections().iter().map(|s| format!("{}", s.name)).collect();
    for want in ["cdsp.lead3.mem", "cdsp.lead3.io", "adsp.lead3.mem", "adsp.lead3.io"] {
        assert!(names.iter().any(|s| s.ends_with(want)), "{want}: {names:?}");
    }
}

/// The direct keys ground their UIF keypad port lines while pressed (held in the `uif.lines` section), and the input's
/// report line names the line.
#[test]
fn the_direct_keys_ground_their_uif_port_lines() {
    let mut n = build(Some(&die(&[]))).unwrap();
    let names: Vec<String> = n.sections().iter().map(|s| format!("{}", s.name)).collect();
    assert!(names.iter().any(|s| s.ends_with("uif.lines")), "{names:?}");
    let keys = RH12_0660.keys.keys;
    for (name, port, bit) in [("up", 0usize, 4u8), ("down", 0, 5), ("select", 1, 5)] {
        let id = u16::try_from(keys.iter().position(|k| k.name == name).unwrap()).unwrap();
        let held = |n: &mut TikuNode| n.fab_mut().d.uif.lines().unwrap().held[port];
        assert_eq!(held(&mut n), 0, "{name}: released at the build");
        match n.input(&Input::Key { id, down: true }) {
            Applied::Done { line: Some(l) } => {
                assert!(l.contains(&format!("UIF port {port} line {bit} down")), "{name}: {l}");
            }
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(held(&mut n), 1 << bit, "{name}: its line held");
        let _ = n.input(&Input::Key { id, down: false });
        assert_eq!(held(&mut n), 0, "{name}: released");
    }
}

/// A word one DSP writes in their shared RAM (data word `0x200000` up) the other reads; no MCU window shows it.
#[test]
fn a_word_one_dsp_writes_in_their_shared_ram_the_other_reads() {
    let mut n = build(Some(&die(&[]))).unwrap();
    for (from, to, w) in [(CDSP, ADSP, 0x1234), (ADSP, CDSP, 0xBEEF)] {
        let b = SHARED_RAM + 0x8DC;
        let f = n.fab_mut();
        f.running = 1 + from as u8;
        f.d.running = f.running;
        let at = Origin { pc: 0, lr: 0, mode: 0 };
        assert!(C55xBus::write(f, b / 2, w, at).is_ok(), "DSP {from}'s write");
        f.running = 0;
        f.d.running = 0;
        assert_eq!(
            dsp_word(&mut n, to, b),
            Some(u32::from(w)),
            "DSP {to} reads DSP {from}'s word"
        );
    }
    for k in [CDSP, ADSP] {
        let d = &n.fab().dsps[k];
        let i = d.mem_region_peek(SHARED_RAM).unwrap();
        assert_eq!(d.mcu_of(i, SHARED_RAM), None, "DSP {k}: no MCU window");
    }
}

/// DSP `k` writes `v` to its port `p`.
fn dsp_out(n: &mut TikuNode, k: usize, p: u16, v: u16) {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    f.d.running = f.running;
    let at = Origin { pc: 0, lr: 0, mode: 0 };
    assert!(C55xBus::io_write(f, p, v, at).is_ok(), "DSP {k}'s port 0x{p:04X}");
    f.running = 0;
    f.d.running = 0;
}

/// A DSP's acknowledge of the doorbell its peer rang answers the peer, once: the A-DSP's of `CTSIIIDR9` bit 0 the
/// C-DSP's bit 6, the C-DSP's of bit 7 the A-DSP's bit 1. One of a line that is not up, of an answer or by the other DSP
/// answers nothing.
#[test]
fn a_dsp_s_acknowledge_of_its_doorbell_answers_the_peer() {
    const IIDR9: u16 = 0x4094;
    let d = ngfxe_node_tiku::mail::DSPS;
    let pending = |n: &TikuNode| n.fab().d.ctsi.pending_word(8);
    for (k, rung, answer) in [(ADSP, d.a_in.1, d.c_took.1), (CDSP, d.c_in.1, d.a_took.1)] {
        let mut n = build(Some(&die(&[]))).unwrap();
        dsp_out(&mut n, k, IIDR9, 1 << rung);
        assert_eq!(pending(&n), 0, "DSP {k}: nothing was up");
        assert!(n.fab_mut().d.ctsi.raise_at(8, rung).is_ok());
        dsp_out(&mut n, k, IIDR9, 1 << rung);
        assert_eq!(
            pending(&n),
            1 << answer,
            "DSP {k}: the doorbell taken, its peer answered"
        );
        dsp_out(&mut n, 1 - k, IIDR9, 1 << answer);
        assert_eq!(pending(&n), 0, "DSP {k}: the answer taken, nothing rung");
        assert!(n.fab_mut().d.ctsi.raise_at(8, rung).is_ok());
        dsp_out(&mut n, 1 - k, IIDR9, 1 << rung);
        assert_eq!(pending(&n), 0, "DSP {k}: its peer's acknowledge answers nothing");
    }
}

/// On TIKU every bank a DSP reaches is its own (no register hands it to another master), so the subsystem's
/// foreign-bank line never prints.
#[test]
fn every_bank_a_tiku_dsp_reaches_is_its_own() {
    let n = build(Some(&die(&[]))).unwrap();
    let d = &*n.fab().d;
    assert!((0..16u8).all(|b| <ngfxe_node_tiku::devs::Devs as Lead3Side>::dsp_owns(d, b)));
}

/// The MCU's fetch reads its store's bytes, past the store's end byte by byte, 0 beyond.
#[test]
fn the_mcu_s_fetch_reads_its_store_and_0_past_its_end() {
    let mut d = die(&[]);
    let len = d.len();
    d[0x200..0x204].copy_from_slice(&[1, 2, 3, 4]);
    d[len - 2..].copy_from_slice(&[5, 6]);
    let mut n = build(Some(&d)).unwrap();
    let f = n.fab_mut();
    let r = ArmBus::fetch_region(f, 0x200).expect("the flash decodes");
    assert_eq!(r.mask as usize + 1, len, "the flash region is the die");
    assert_eq!(ArmBus::fetch32(f, r.id, 0x200), [1, 2, 3, 4]);
    assert_eq!(ArmBus::fetch16(f, r.id, 0x202), [3, 4]);
    let end = u32::try_from(len).unwrap();
    assert_eq!(ArmBus::fetch32(f, r.id, end - 2), [5, 6, 0, 0]);
    assert_eq!(ArmBus::fetch16(f, r.id, end - 1), [6, 0]);
    assert_eq!(ArmBus::fetch32(f, r.id, end), [0; 4]);
    assert_eq!(ArmBus::fetch16(f, r.id, end), [0; 2]);
}

// --- a malformed board ---------------------------------------------------------------------------------------------

/// A value for the life of the test binary.
fn leak<T>(t: T) -> &'static T {
    Box::leak(Box::new(t))
}

/// Whether part `p` attaches at a TIKU point `pred` accepts.
fn attaches(p: &Part, pred: impl Fn(&TikuPoint) -> bool) -> bool {
    p.attach.iter().any(|a| matches!(a, Attach::Tiku(t) if pred(t)))
}

fn is_fm(t: &TikuPoint) -> bool {
    matches!(
        t,
        TikuPoint::Pins {
            carries: PinUse::Fm,
            ..
        }
    )
}

fn is_ir(t: &TikuPoint) -> bool {
    matches!(
        t,
        TikuPoint::Pins {
            carries: PinUse::Ir,
            ..
        }
    )
}

/// The first board's part at a point `pred` accepts.
fn part_at(pred: impl Fn(&TikuPoint) -> bool) -> &'static Part {
    board()
        .node
        .parts
        .iter()
        .copied()
        .find(|p| attaches(p, &pred))
        .expect("a part at the point")
}

/// The first board with its node's parts replaced by `parts`.
fn with_parts(parts: Vec<&'static Part>) -> ResolvedNode {
    let b = board();
    let node = leak(ngfxe_desc::Node {
        parts: Box::leak(parts.into_boxed_slice()),
        ..*b.node
    });
    ResolvedNode { node, ..b }
}

/// The first board with `f` applied to each part at a point `pred` accepts.
fn with_part(pred: impl Fn(&TikuPoint) -> bool, f: impl Fn(&'static Part) -> Part) -> ResolvedNode {
    let parts = board().node.parts.iter().copied();
    with_parts(parts.map(|p| if attaches(p, &pred) { leak(f(p)) } else { p }).collect())
}

/// The first board with `f` applied to its NOR die's geometry.
fn with_nor_geometry(f: impl Fn(&NorGeometry) -> NorGeometry) -> ResolvedNode {
    with_part(
        |t| matches!(t, TikuPoint::Nor { .. }),
        |p| {
            let Fitment::One(PartRef::Mem(pkg)) = p.fit else {
                panic!("one memory package at the NOR interface");
            };
            let nor = pkg.nor.expect("a NOR die");
            let nor = leak(NorDie {
                geometry: leak(f(nor.geometry)),
                ..*nor
            });
            let pkg = leak(MemPackage { nor: Some(nor), ..*pkg });
            Part {
                fit: Fitment::One(PartRef::Mem(pkg)),
                ..*p
            }
        },
    )
}

/// `r` built on an erased die.
fn build_on(r: &ResolvedNode) -> Result<TikuNode, NodeRefusal> {
    let d = vec![0xFF; board_facts(r).map_or(16, |f| f.nor_bytes)];
    TikuBuilder::build(
        r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media(Some(&d)),
        &Accel::default(),
    )
}

/// A key on a matrix position whose column is a pin is refused in words: the node's keypad scans no such column.
#[test]
fn a_matrix_column_on_a_pin_is_refused() {
    let b = board();
    let mut keys: Vec<ngfxe_desc::Key> = b.board.keys.keys.to_vec();
    keys.push(ngfxe_desc::Key {
        name: "clear",
        functions: &[],
        wires: leak([(
            NODE,
            ngfxe_desc::KeyWire::PinMatrix {
                bank: 0,
                line: 18,
                row: 2,
            },
        )]),
        ev: ngfxe_desc::Ev::s("a test"),
    });
    let board = leak(ngfxe_desc::Board {
        keys: leak(ngfxe_desc::Keypad {
            keys: Box::leak(keys.into_boxed_slice()),
            ..ngfxe_desc::Keypad::NONE
        }),
        ..*b.board
    });
    let e = refusal(build_on(&ResolvedNode { board, ..b }));
    assert!(
        e.contains("key 'clear' joins a pin (bank 0, line 18) to keypad row 2: a matrix column on a pin"),
        "{e}"
    );
}

/// Every registered TIKU board builds: none meets the refusals below.
#[test]
fn every_registered_board_builds() {
    for b in [&RH12_0660, &RH12_0700, &RH12_0720] {
        let built = build_on(&ResolvedNode::of(b, NODE).unwrap());
        assert!(built.is_ok(), "{}: {:?}", b.id, built.err());
    }
}

/// A kept phone's clock goes on from what the run is given of it, days and alarm included, and is what the next one is
/// given; a phone with none starts at 0.
#[test]
fn a_kept_phone_s_clock_goes_on() {
    let kept = RtcState {
        seconds: 3 * 86_400 + 9 * 3_600 + 59,
        mar: 30,
        har: 7,
        cal: 5,
    };
    for (rtc, was) in [(Some(kept), RtcBackup::from(kept)), (None, RtcBackup::default())] {
        let opts = TikuOptions {
            rtc,
            ..TikuOptions::default()
        };
        // a branch to itself
        let laid = media(Some(&die(&[0xEAFF_FFFE])));
        let run_opts = NodeBuildOptions::default();
        let mut node = TikuBuilder::build(
            &board(),
            &run_opts,
            &opts,
            support::Quiet::off(),
            laid,
            &Accel::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let clock = |n: &TikuNode| n.rtc().expect("a clock");
        assert_eq!(clock(&node).seconds, was.seconds, "at the start");
        if rtc.is_some() {
            assert_eq!(clock(&node), was);
        }
        assert_eq!(run(&mut node, TIME_BASE.step_hz() / 4), None);
        node.device_phase(Time(TIME_BASE.master_hz() * 5 / 2));
        assert_eq!(clock(&node).seconds, was.seconds + 2, "two seconds and a half on");
    }
}

/// A restart the phone's software asks for keeps its cause: the start after it reads the command back in `CTSIARR`
/// bits 3:2, as on the UPP and WD2 nodes. A start that reads 0 there takes itself for a power-on.
#[test]
fn a_software_reset_s_cause_is_there_at_the_next_start() {
    for cause in [4u32, 8] {
        let code = [
            0xE59F_0014,         // ldr r0, =CTSIARR
            0xE1D0_10B0,         // ldrh r1, [r0]
            0xE211_200C,         // ands r2, r1, #0xC
            0x1A00_0001,         // bne the last branch
            0xE3A0_2000 | cause, // mov r2, #cause
            0xE1C0_20B0,         // strh r2, [r0]
            0xEAFF_FFFE,         // b .
            0x0C34_8000,
        ];
        let mut n = build(Some(&die(&code))).unwrap();
        assert_eq!(run(&mut n, 100), None);
        assert_eq!(n.core().gpr(1) & 0xC, 0, "a power-on has no cause");
        assert!(n.sw_reset().is_some(), "the store asks for a reset");
        assert_eq!(n.core().pc(), ENTRY);
        let tps = TIME_BASE.master_hz() / TIME_BASE.step_hz();
        for s in 101..=200 {
            let _ = n.run_agent(AgentId(0), Time(s * tps));
            n.device_phase(Time(s * tps));
        }
        assert_eq!(n.core().gpr(1) & 0xC, cause, "the next start's cause");
        assert!(n.sw_reset().is_none(), "one reset");
    }
}

/// A sector map the NOR model cannot hold is refused, never cut short.
#[test]
fn a_sector_map_past_the_model_is_refused() {
    const REGION: ngfxe_desc::NorRegion = ngfxe_desc::NorRegion {
        first_off: 0,
        sector_bytes: 0x1000,
        count: 1,
    };
    const NINE: &[ngfxe_desc::NorRegion] = &[REGION; 9];
    let r = with_nor_geometry(|g| NorGeometry {
        regions: Fact::d(NINE, "a test"),
        ..*g
    });
    assert_eq!(
        board_facts(&r).unwrap_err().0,
        "the NOR die's sector map: 9 regions, and the NOR model holds 8"
    );
}

/// An unknown fact is refused with its recorded reason.
#[test]
fn an_unknown_fact_is_refused_with_its_reason() {
    let r = with_nor_geometry(|g| NorGeometry {
        total_bytes: Fact::Unknown("not read in a test"),
        ..*g
    });
    assert_eq!(
        board_facts(&r).unwrap_err().0,
        "the NOR die's size is unknown: not read in a test"
    );
}

/// Two parts at one point are refused: the node models one there.
#[test]
fn two_parts_at_one_point_are_refused() {
    let parts = board().node.parts.iter().copied().chain([part_at(is_ir)]);
    assert_eq!(
        refusal(build_on(&with_parts(parts.collect()))),
        "the IrDA transceiver: two parts attach there, and the TIKU node models one"
    );
}

/// A default that names none of the alternatives is refused, never built as nothing fitted.
#[test]
fn a_default_past_the_alternatives_is_refused() {
    let r = with_part(
        |t| matches!(t, TikuPoint::Dif { .. }),
        |p| {
            let Fitment::Alternatives { parts, ev, .. } = p.fit else {
                panic!("the display module's makers are alternatives");
            };
            Part {
                fit: Fitment::Alternatives {
                    parts,
                    default: parts.len(),
                    ev,
                },
                ..*p
            }
        },
    );
    assert_eq!(
        refusal(build_on(&r)),
        "the display port: the fitment's default names none of its alternatives"
    );
}

/// The wrong kind of part on the FM or IrDA pins is refused, never built as nothing fitted.
#[test]
fn a_part_of_another_kind_on_the_fm_or_ir_pins_is_refused() {
    let (fm, ir) = (part_at(is_fm).fit, part_at(is_ir).fit);
    let r = with_part(is_fm, |p| Part { fit: ir, ..*p });
    assert_eq!(
        refusal(build_on(&r)),
        "the part on the FM tuner's pins is not an FM tuner"
    );
    let r = with_part(is_ir, |p| Part { fit: fm, ..*p });
    assert_eq!(
        refusal(build_on(&r)),
        "the part on the IrDA transceiver's pins is not an IrDA transceiver"
    );
}

/// A node with a memory card in its slot: `card` as its file, or an empty slot.
fn with_card(card: Option<&ngfxe_card::Image>) -> Result<TikuNode, NodeRefusal> {
    let mut media = media(Some(&die(&[])));
    if let Some(c) = card {
        media.media.push(LaidMedium {
            slot: ngfxe_node_tiku::MMC_SLOT,
            bytes: c.to_file().into_boxed_slice(),
        });
    }
    TikuBuilder::build(
        &board(),
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
}

/// The names of the node's sections.
fn sections(n: &TikuNode) -> Vec<String> {
    n.sections().iter().map(|d| d.name.as_str().to_owned()).collect()
}

/// With the slot empty the node is the one without a card: its media and its sections. A card adds its own, after the others.
#[test]
fn an_empty_slot_adds_nothing_and_a_card_its_own() {
    let (bare, laid) = (with_card(None).unwrap(), build(Some(&die(&[]))).unwrap());
    assert_eq!(sections(&bare), sections(&laid));
    assert_eq!(
        (bare.media(), bare.memory_card_changes(), bare.memory_card()),
        (2, None, None)
    );
    let blank = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
    let n = with_card(Some(&blank)).unwrap();
    let more: Vec<String> = sections(&n)
        .into_iter()
        .filter(|s| !sections(&bare).contains(s))
        .collect();
    assert_eq!(more, ["mmc.run", "mmc.card", "mmc.medium"]);
    assert_eq!((n.media(), n.memory_card()), (3, Some(blank)));
    let m = n.medium(2).unwrap();
    assert_eq!((m.name, m.len()), ("mmc", 32_112_640));
    // no card's bytes in the slot
    let mut bad = media(Some(&die(&[])));
    bad.media.push(LaidMedium {
        slot: ngfxe_node_tiku::MMC_SLOT,
        bytes: Box::new(*b"a photo"),
    });
    let r = TikuBuilder::build(
        &board(),
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        bad,
        &Accel::default(),
    );
    assert!(refusal(r).contains("the memory card: "));
}

/// The 6230's card driver (05.50) against the node's own bus, reconstructed from its accesses: the port's registers, the supply's
/// pin, the copy engine's channel and BRAIN's routing.
struct Driver {
    n: TikuNode,
    steps: u64,
}

impl Driver {
    const PORT: u32 = 0x0C3C_8000;
    const SDMA: u32 = 0x0C3A_3000;

    fn wr(&mut self, at: u32, v: u32) {
        let _ = self.n.fab_mut().write32(at, v, &Origin::default());
    }

    fn rd(&mut self, at: u32) -> u32 {
        self.n.fab_mut().read32(at, &Origin::default()).value
    }

    /// Whether interrupt `id` (counted down from bank 3's `0x4E5`) is latched; acknowledged.
    fn raised(&mut self, id: u32) -> bool {
        let (request, attn) = (0x0C3A_1000 + 3 * 0x40 + 0x14, 0x0C3A_1000 + 3 * 0x40 + 0x10);
        let bit = 1 << (0x4E5 - id);
        let up = self.rd(request) & bit != 0;
        if up {
            self.wr(attn, bit);
        }
        up
    }

    /// Time passes until `id` is raised; a second of it at most.
    fn wait(&mut self, id: u32) {
        let tps = TIME_BASE.ticks_per_step();
        for _ in 0..26_000_000 / 64 {
            if self.raised(id) {
                return;
            }
            self.steps += 64;
            self.n.device_phase(Time(self.steps * tps));
        }
        panic!("interrupt 0x{id:X} never came");
    }

    /// A command of `kind`; its response's words, read as the driver's handler does.
    fn command(&mut self, index: u32, arg: u32, kind: u32, words: usize) -> Vec<u32> {
        self.wr(Self::PORT + 0x1C, index);
        self.wr(Self::PORT + 0x20, arg);
        self.wr(Self::PORT + 4, kind << 2 | 1);
        assert_eq!(self.rd(Self::PORT + 4) & 1, 0, "the start bit falls");
        let mut out = Vec::new();
        for _ in 0..words {
            self.wait(0x4DC);
            out.push(self.rd(Self::PORT + 0x20));
        }
        if words > 0 {
            self.wait(0x4DD);
            assert_eq!(self.rd(Self::PORT + 0x18) & 0x6E3, 0, "no error");
        }
        out
    }

    /// Channel 2 armed for a block between the port and the SDRAM at `at`, as the driver's routine arms one.
    fn arm(&mut self, at: u32, to_card: bool) {
        let (ch, port) = (Self::SDMA + 2 * 0x40, 0x103C_8024);
        let (from, to) = if to_card {
            ((at, 4, 32), (port, 0, 8))
        } else {
            ((port, 0, 8), (at, 4, 32))
        };
        for (off, v) in [
            (0x14, from.0),
            (0x18, from.1),
            (0x1C, from.2),
            (0x20, to.0),
            (0x24, to.1),
            (0x28, to.2),
        ] {
            self.wr(ch + off, v);
        }
        self.wr(ch + 0x2C, 511);
        // BRAIN's DRSR: channel 2's nibble, request 2
        self.wr(0x0C3A_0098, 0xF << 8);
        self.wr(0x0C3A_0094, 2 << 8);
        self.wr(ch + 8, 2);
    }
}

#[test]
fn the_driver_s_commands_and_blocks_go_through_the_node() {
    const BUFFER: u32 = 0x0A10_0000;
    let mut card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
    let pattern: [u8; 512] = std::array::from_fn(|i| (i * 7 + i / 256) as u8);
    card.write(5, &pattern);
    let mut d = Driver {
        n: with_card(Some(&card)).unwrap(),
        steps: 0,
    };
    // the supply on: line 23 of bank 0 an output, then high
    d.wr(0x0C3C_7014, !(1 << 23));
    d.wr(0x0C3C_700C, 1 << 23);
    d.wr(0x0C3A_0018, 0x7C0);
    d.wr(0x0C3A_0014, 0x4C0);
    d.command(0, 0, 0, 0);
    d.wait(0x4DD);
    assert_eq!(d.command(1, 0x8001_8000, 2, 1), [0x80FF_8000]);
    assert_eq!(d.rd(Driver::PORT + 0x1C), 0x3F, "no index");
    assert_eq!(d.command(2, 0, 3, 4).len(), 4);
    d.command(3, 0x10000, 1, 1);
    let csd = d.command(9, 0x10000, 3, 4);
    assert_eq!((csd[1] >> 16) & 0xF, 9);
    d.command(7, 0x10000, 1, 1);
    assert_eq!(d.command(13, 0x10000, 1, 1), [0x900]);
    d.wr(Driver::PORT + 8, 512);
    d.wr(Driver::PORT + 0x10, 51_458);
    // a read: the block in the SDRAM byte for byte, the channel's line up and the channel at rest
    d.arm(BUFFER, false);
    d.command(17, 5 * 512, 8, 1);
    d.wait(0x4DF);
    let word = |d: &mut Driver, k: u32| d.rd(BUFFER + 4 * k).to_le_bytes();
    let got: Vec<u8> = (0..128).flat_map(|k| word(&mut d, k)).collect();
    assert_eq!(got, pattern);
    assert_eq!(d.rd(Driver::SDMA + 2 * 0x40 + 8), 0);
    assert_ne!(d.rd(0x0C3A_1014) & 1 << 10, 0, "channel 2's line");
    assert_eq!(d.n.memory_card_changes(), Some(0), "a read changes nothing");
    // the same block written to the next sector; armed after the command, as late as it may be
    d.command(24, 6 * 512, 5, 1);
    d.arm(BUFFER, true);
    d.wait(0x4DF);
    let now = d.n.memory_card().unwrap();
    assert_eq!((now.sector(6), now.sector(5)), (Some(&pattern), Some(&pattern)));
    assert_eq!(d.n.memory_card_changes(), Some(1));
    // the supply off: no one answers
    d.wr(0x0C3C_7010, 1 << 23);
    d.wr(Driver::PORT + 0x1C, 13);
    d.wr(Driver::PORT + 0x20, 0x10000);
    d.wr(Driver::PORT + 4, 1 << 2 | 1);
    d.wait(0x4DD);
    assert_ne!(d.rd(Driver::PORT + 0x18) & 0x6E3, 0);
}
