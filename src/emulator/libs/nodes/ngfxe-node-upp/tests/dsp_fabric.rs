// SPDX-License-Identifier: MPL-2.0

//! The one fabric (`MemoryMap::OneFabric`) on a registered board with a synthetic die.
//!
//! Every program is built with `ngfxe-isa-c55x`'s encoder and every die byte is synthetic; only the copy table's
//! addresses and lengths come from 04.08.

mod support;

use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, Lead3, Step, Stop, Unmapped};
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions};
use ngfxe_emu_core::{AddrSpace, Diag, Node, Origin, Processor};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspFabricConfig, IO_VIEW, Role};
use ngfxe_node_upp::surface::NOR;
use ngfxe_node_upp::{UppNode, masters};
use ngfxe_part_mem::nor::Cmdset;
use ngfxe_part_mem::nor::cmd::{
    AMD_AUTOSELECT, AMD_PROGRAM, AMD_RESET, AMD_UNLOCK_ADDR1, AMD_UNLOCK_ADDR2, AMD_UNLOCK1, AMD_UNLOCK2,
    INTEL_PROGRAM1, INTEL_READ_ARRAY, INTEL_READ_ID,
};
use support::net::Quiet;
use support::{carry, facts};

const BOARD: &str = "rh20-0901";
/// A DSP pc for the reports (04.08's `main`).
const DSP_PC: u32 = 0x0084_B7C0;
/// An MCU pc for the MCU's accesses.
const MCU_PC: u32 = 0x0100_0100;
/// `DSP_DMIfCtrlR2`, the banks' owners.
const R2: u32 = 0x0600_B004;
/// The start value of a v3 UPP: banks 2–7 the DSP's, bank 8 the MCU's.
const R2_START: u16 = 0x50FC;
/// The same with bank 8 the DSP's too.
const R2_ALL_DSP: u16 = 0x51FC;

/// The default options with the one fabric and nothing behind the mailbox.
fn one() -> UppOptions {
    UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig::default()),
        dsp: DspSetup::Null,
        nor_instant: true,
        ..UppOptions::default()
    }
}

/// A node on `bf` with `o`, its die blank (0xFF) but for `laid` (die offset, bytes).
fn node_on(bf: &BoardFacts, o: &UppOptions, laid: &[(usize, &[u8])]) -> UppNode {
    let mut die = vec![0xFFu8; bf.flash_bytes as usize];
    for (at, b) in laid {
        die[*at..*at + b.len()].copy_from_slice(b);
    }
    UppNode::build(
        bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        o,
        Quiet::on(),
        LaidMedia::one(NOR, die.into_boxed_slice()),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .expect("the node builds")
}

fn at() -> Origin {
    Origin {
        pc: DSP_PC,
        lr: 0,
        mode: 0,
    }
}

fn dsp_rd(n: &mut UppNode, word: u32) -> Result<u16, BusFault> {
    C55xBus::read(n.fab_mut(), word, at())
}

fn dsp_wr(n: &mut UppNode, word: u32, v: u16) -> Result<(), BusFault> {
    C55xBus::write(n.fab_mut(), word, v, at())
}

fn fetch(n: &mut UppNode, addr: u32, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    let k = C55xBus::fetch(n.fab_mut(), addr, &mut b);
    b.truncate(k);
    b
}

fn mcu_rd(n: &mut UppNode, width: u8, addr: u32) -> u32 {
    n.fab_mut().read(By::Cpu(MCU_PC), width, addr)
}

fn mcu_wr(n: &mut UppNode, width: u8, addr: u32, v: u32) {
    n.fab_mut().write(By::Cpu(MCU_PC), width, addr, v);
}

fn owners(n: &mut UppNode, v: u16) {
    n.fab_mut().write(By::Runner(0), 2, R2, u32::from(v));
}

/// A DSP program under construction (`ngfxe-isa-c55x`'s encoder).
#[derive(Default)]
struct Asm(Vec<u8>);

impl Asm {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) -> &mut Self {
        let enc = encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        self.0.extend_from_slice(enc.bytes());
        self
    }
}

const MOV_K4: &str = "0011110E kkkkDDDD";
const B_L7: &str = "0100101E 0LLLLLLL";
const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
/// The memory byte of `*(#k23)` (`ngfxe-cpu-c55x`'s address engine).
const ABS23: u32 = 0x31;

/// `loop: MOV #k, AR1; B loop`.
fn looping(k: u32) -> Vec<u8> {
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', k), (b'D', 9)], None);
    a.ins(B_L7, &[(b'L', 0x7C)], None);
    a.0
}

/// `MOV #k, AR1`'s first word.
fn mov_word(k: u32) -> u16 {
    let b = looping(k);
    u16::from_be_bytes([b[0], b[1]])
}

fn run(c: &mut Lead3<ngfxe_node_upp::fabric::Fab>, n: &mut UppNode, bundles: usize) {
    for i in 0..bundles {
        let s = c.step(n.fab_mut());
        assert_eq!(s, Step::Ran, "bundle {i}: {:?}", c.stopped().map(ToString::to_string));
    }
}

// --- the views are the facts' ---------------------------------------------------------------------------------------

/// Every window of the silicon's `DspFacts` decodes in the DSP's memory view to a region of its role (each bank a whole
/// aligned bank), with the boot window's alias at the reset page. The MCU's view puts its bank windows where the
/// default map has PDRAM and the DSP window.
#[test]
fn the_dsp_views_are_the_silicon_s_windows() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().expect("the UPP8M's DSP facts");
    let n = node_on(&bf, &one(), &[]);
    let d = n.fab().dsp_fabric().expect("the one fabric");
    for b in &m.banks {
        let i = d.mem().region_at(b.dsp).expect("the bank's window decodes");
        let r = d.mem().region(i).unwrap();
        assert_eq!(d.role(i), Some(Role::Bank(b.number)), "bank {}", b.number);
        assert!(
            b.dsp + b.bytes == r.base + r.size && r.size.is_power_of_two() && r.base.is_multiple_of(r.size),
            "bank {}: the table's window is the top of one whole, aligned bank ({r:?})",
            b.number
        );
    }
    let api = m.api_ram.iter().find(|w| w.dsp.is_some()).unwrap();
    let i = d.mem().region_at(api.dsp.unwrap()).unwrap();
    assert_eq!(
        (d.role(i), d.mem().region(i).unwrap().size),
        (Some(Role::Api), api.bytes)
    );
    let fdsp = m.flash.dsp.unwrap();
    let i = d.mem().region_at(fdsp).unwrap();
    assert_eq!(d.role(i), Some(Role::Flash));
    assert_eq!(d.mem().region(i).unwrap().base, fdsp);
    let i = d.mem().region_at(0).unwrap();
    assert_eq!(d.role(i), Some(Role::Iram));
    let i = d.mem().region_at(0x00FF_FF00).expect("the boot window's alias");
    assert_eq!(d.mem().region(i).unwrap().name, "boot-alias");
    assert_eq!(d.io_view().space(), AddrSpace::Io);
    assert!(
        d.io_view().regions().is_empty() && !d.io_attached(),
        "the RHEA dual view goes there when attached"
    );
    let names: Vec<&str> = n.fab().view().regions().iter().map(|r| r.name).collect();
    assert_eq!(
        &names[..6],
        ["pdram", "pdram.1", "pdram.banks", "dsp-banks", "sram", "mdi-win"]
    );
    assert!(!names.contains(&"dspwin"));
    // without the boot alias, the flash runs to its window's end and nothing sits at the reset page
    let o = UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig {
            boot_alias: false,
            ..DspFabricConfig::default()
        }),
        ..one()
    };
    let n = node_on(&bf, &o, &[]);
    let d = n.fab().dsp_fabric().unwrap();
    let i = d.mem().region_at(0x00FF_FF00).expect("the flash window");
    assert_eq!(d.role(i), Some(Role::Flash));
}

/// With `top_bank`, the whole small bank holding the boot window sits at the top of the program space, the flash window
/// ending below it; without it, only the 256-byte alias.
#[test]
fn the_top_bank_shows_the_boot_window_s_whole_bank() {
    let bf = facts(BOARD);
    let o = UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig {
            top_bank: true,
            ..DspFabricConfig::default()
        }),
        ..one()
    };
    let mut n = node_on(&bf, &o, &[]);
    owners(&mut n, 0);
    let d = n.fab().dsp_fabric().unwrap();
    let i = d.mem().region_at(0x00FF_E000).expect("the top bank");
    let r = d.mem().region(i).unwrap();
    assert_eq!(
        (r.name, r.base, r.size, d.role(i)),
        ("boot-alias", 0x00FF_E000, 0x2000, Some(Role::Bank(6)))
    );
    let i = d.mem().region_at(0x00FF_DFFE).unwrap();
    assert_eq!(d.role(i), Some(Role::Flash), "the flash window ends below it");
    assert_eq!(d.mem().region_at(0x00FF_E000), d.mem().region_at(0x00FF_FF00));
    // the program byte 0xFFE000, data word 0x7FF000, is bank 6's first MCU byte; the reset page is the boot window
    dsp_wr(&mut n, 0x007F_F000, 0x1234).unwrap();
    assert_eq!(mcu_rd(&mut n, 2, 0x007F_E000), 0x1234);
    mcu_wr(&mut n, 4, bf.dspwin.base, 0x6A82_FE86);
    assert_eq!(fetch(&mut n, 0x00FF_FF00, 4), [0x6A, 0x82, 0xFE, 0x86]);
    // the default alias: the reset vector's page alone, the flash below it
    let n = node_on(&bf, &one(), &[]);
    let d = n.fab().dsp_fabric().unwrap();
    let r = d.mem().region(d.mem().region_at(0x00FF_FF00).unwrap()).unwrap();
    assert_eq!((r.name, r.base, r.size), ("boot-alias", 0x00FF_FF00, 0x100));
    assert_eq!(d.role(d.mem().region_at(0x00FF_E000).unwrap()), Some(Role::Flash));
}

/// The program's MDI layout sizes the API RAM: `0x9E4` bytes on both sides for the later layout (d2m head at DSP word
/// `0x62F0`, the MCU's `+0x5E0`), `0x7F0` for the first. The stand-in, which knows only the first layout's frame
/// counter, is refused under the later one.
#[test]
fn the_program_s_mdi_layout_sizes_the_api_ram() {
    let bf = facts(BOARD);
    let later = ngfxe_desc::MailboxLayout {
        m2d_slots: 250,
        d2m_slots: 500,
        cursors: 0x5DC,
        frame_counter: 0x844,
        window: 0x9E4,
    };
    let o = UppOptions {
        mailbox: Some(later),
        ..one()
    };
    let mut n = node_on(&bf, &o, &[]);
    let size = |n: &UppNode, name: &str| n.fab().view().regions().iter().find(|r| r.name == name).map(|r| r.size);
    assert_eq!(size(&n, "mdi-win"), Some(0x9E4));
    let d = n.fab().dsp_fabric().unwrap();
    let r = d.mem().region(d.mem().region_at(0xC000).unwrap()).unwrap();
    assert_eq!((r.name, r.size), ("api", 0x9E4));
    assert_eq!(
        d.mem().region(d.mem().region_at(0xC9E4).unwrap()).unwrap().name,
        "iram.hi"
    );
    dsp_wr(&mut n, 0x62F0, 4).unwrap();
    assert_eq!(mcu_rd(&mut n, 2, 0x0500_05E0), 4, "the later d2m head");
    mcu_wr(&mut n, 2, 0x0500_0846, 0x0BAD);
    assert_eq!(dsp_rd(&mut n, 0x6423), Ok(0x0BAD), "the later frame counter's low half");
    let n = node_on(&bf, &one(), &[]);
    assert_eq!(size(&n, "mdi-win"), Some(0x7F0));
    let o = UppOptions {
        mailbox: Some(later),
        dsp: DspSetup::Hle,
        memory: MemoryMap::Hle,
        ..one()
    };
    let refused = UppNode::build(
        &bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &o,
        Quiet::on(),
        LaidMedia::one(NOR, vec![0xFFu8; bf.flash_bytes as usize].into_boxed_slice()),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .err()
    .expect("refused");
    assert!(refused.0.contains("--dsp lle"), "{}", refused.0);
}

/// A word the DSP writes is the MCU's big-endian halfword at the matching byte of the window, both ways, and an MCU
/// long word at `2w` holds words `w` and `w + 1`: over every bank, the API RAM, the boot window and its alias, and the
/// flash.
#[test]
fn every_window_maps_both_ways() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let laid: Vec<u8> = (0u8..=255).collect();
    let mut n = node_on(&bf, &one(), &[(0x1_0000, &laid)]);
    owners(&mut n, 0); // every bank the MCU's: the table's plain windows
    for b in &m.banks {
        for (k, off) in [0, b.bytes - 2].into_iter().enumerate() {
            let (w, mcu) = ((b.dsp + off) / 2, b.mcu + off);
            let v = 0x1100 * u16::from(b.number) + 0x0102 + k as u16;
            dsp_wr(&mut n, w, v).unwrap();
            assert_eq!(
                mcu_rd(&mut n, 2, mcu),
                u32::from(v),
                "bank {} +0x{off:X}: DSP to MCU",
                b.number
            );
            assert_eq!(
                mcu_rd(&mut n, 1, mcu),
                u32::from(v >> 8),
                "the most significant byte at 2w"
            );
            mcu_wr(&mut n, 2, mcu, u32::from(!v));
            assert_eq!(dsp_rd(&mut n, w), Ok(!v), "bank {} +0x{off:X}: MCU to DSP", b.number);
        }
        let w = b.dsp / 2;
        dsp_wr(&mut n, w, 0xCAFE).unwrap();
        dsp_wr(&mut n, w + 1, 0xBEEF).unwrap();
        assert_eq!(
            mcu_rd(&mut n, 4, b.mcu),
            0xCAFE_BEEF,
            "bank {}: the long-word order",
            b.number
        );
    }
    let api = m.api_ram.iter().find(|w| w.dsp.is_some()).copied().unwrap();
    let w0 = api.dsp.unwrap() / 2;
    dsp_wr(&mut n, w0 + 0x328, 0x1234).unwrap();
    dsp_wr(&mut n, w0 + 0x329, 0x5678).unwrap();
    assert_eq!(
        mcu_rd(&mut n, 4, api.mcu + 0x650),
        0x1234_5678,
        "the frame counter, +0x650"
    );
    mcu_wr(&mut n, 2, api.mcu + 0x3EA, 0x00F5);
    assert_eq!(dsp_rd(&mut n, w0 + 0x1F5), Ok(0x00F5), "the m2d tail cursor");
    // the boot window: where the MCU copies the vector table, at its DSP address in the small banks and at the alias
    let boot = bf.dspwin;
    mcu_wr(&mut n, 4, boot.base, 0x6A82_FE86);
    let small = m
        .banks
        .iter()
        .find(|b| boot.base >= b.mcu && boot.base < b.mcu + b.bytes)
        .unwrap();
    let dsp_boot = small.dsp + (boot.base - small.mcu);
    assert_eq!(fetch(&mut n, dsp_boot, 4), [0x6A, 0x82, 0xFE, 0x86]);
    assert_eq!(
        fetch(&mut n, 0x00FF_FF00, 4),
        [0x6A, 0x82, 0xFE, 0x86],
        "the reset page's alias"
    );
    // the flash: the die at its window's offset, both as data words and program bytes
    let fdsp = m.flash.dsp.unwrap();
    assert_eq!(dsp_rd(&mut n, (fdsp + 0x1_0000) / 2 + 1), Ok(0x0203));
    assert_eq!(fetch(&mut n, fdsp + 0x1_0004, 4), [4, 5, 6, 7]);
    assert_eq!(mcu_rd(&mut n, 2, m.flash.mcu + 0x1_0002), 0x0203);
    // the internal RAM is the DSP's alone: no MCU region shows it
    dsp_wr(&mut n, 0x80, 0xA55A).unwrap();
    let iram = n.fab().dsp_fabric().unwrap().iram;
    assert_eq!(&n.fab().stores().bytes(iram)[0x100..0x102], [0xA5, 0x5A]);
    assert!(
        n.fab()
            .view()
            .regions()
            .iter()
            .all(|r| r.backing.is_none_or(|b| b.store != iram)),
        "the MCU's view never reaches it"
    );
}

/// 04.08's copy table (source > destination + bytes), run as its routine runs it over synthetic source bytes, lands
/// every section at its destination, seen through the program view and the banks' MCU windows.
#[test]
fn the_copy_table_s_destinations_are_reached_through_the_views() {
    const SECTIONS: [(u32, u32, u32); 7] = [
        (0x80_0106, 0x42_0100, 254),
        (0x88_0104, 0x01_CCEC, 12_465),
        (0x88_31B6, 0x04_2000, 7_780),
        (0x80_0206, 0x42_0200, 128_472),
        (0x86_97C8, 0x04_6000, 7_935),
        (0x88_501C, 0x41_7914, 29_164),
        (0x88_0100, 0x00_BED6, 2),
    ];
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let fdsp = m.flash.dsp.unwrap();
    let pattern = |s: u32, i: u32| (s.wrapping_mul(31).wrapping_add(i.wrapping_mul(7)) ^ (i >> 8)) as u8;
    let mut die = vec![0xFFu8; bf.flash_bytes as usize];
    for (src, _, len) in SECTIONS {
        for i in 0..len {
            die[(src - fdsp + i) as usize] = pattern(src, i);
        }
    }
    let mut n = UppNode::build(
        &bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &one(),
        Quiet::on(),
        LaidMedia::one(NOR, die.into_boxed_slice()),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .unwrap();
    owners(&mut n, R2_START);
    for (src, dst, len) in SECTIONS {
        for k in 0..len.div_ceil(2) {
            let v = dsp_rd(&mut n, src / 2 + k).unwrap();
            dsp_wr(&mut n, dst / 2 + k, v).unwrap();
        }
    }
    let d = n.fab().dsp_fabric().unwrap();
    assert_eq!(d.mem().counters().n_unmapped, 0);
    assert!(
        d.foreign.iter().all(|f| f.reads + f.writes == 0),
        "every destination a bank the DSP held"
    );
    owners(&mut n, 0); // the MCU looks through the table's own windows
    for (src, dst, len) in SECTIONS {
        let got = fetch(&mut n, dst, len as usize);
        let want: Vec<u8> = (0..len).map(|i| pattern(src, i)).collect();
        assert_eq!(got, want, "0x{src:06X} > 0x{dst:06X} + {len}: the program view");
        if let Some(b) = m.banks.iter().find(|b| dst >= b.dsp && dst < b.dsp + b.bytes) {
            let mcu = b.mcu + (dst - b.dsp);
            let first = mcu_rd(&mut n, 2, mcu);
            assert_eq!(
                first,
                u32::from(u16::from_be_bytes([want[0], *want.get(1).unwrap_or(&0xFF)])),
                "MCU 0x{mcu:08X}"
            );
        }
    }
}

// --- code invalidation -----------------------------------------------------------------------------------------------

/// The DSP's own write into its program (a loop in bank 4 rewritten by `MOV K16, *(#k23)`) runs at once; the ARM does
/// not execute bank 4, so it is owed nothing.
#[test]
fn a_dsp_program_write_takes_effect() {
    let bf = facts(BOARD);
    let bank4 = bf
        .dsp
        .clone()
        .unwrap()
        .banks
        .into_iter()
        .find(|b| b.number == 4)
        .unwrap();
    let code = bank4.dsp;
    let mut prog = looping(1);
    Asm::default()
        .ins(
            MOV_K16_SMEM,
            &[(b'M', ABS23), (b'K', u32::from(mov_word(3)))],
            Some(code / 2),
        )
        .ins(B_L7, &[(b'L', 0x80 - 13)], None)
        .0
        .iter()
        .for_each(|&b| prog.push(b));
    let mut n = node_on(&bf, &one(), &[]);
    owners(&mut n, R2_START);
    for (k, w) in prog.chunks(2).enumerate() {
        let v = u16::from_be_bytes([w[0], *w.get(1).unwrap_or(&0x20)]);
        dsp_wr(&mut n, code / 2 + k as u32, v).unwrap();
    }
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(code);
    run(&mut c, &mut n, 10);
    assert_eq!(c.regs().ar[1], 1);
    c.force_pc(code + 4);
    run(&mut c, &mut n, 3); // the write, the branch back, the rewritten MOV
    assert_eq!(
        c.regs().ar[1],
        3,
        "the rewritten instruction ran, not the pre-decoded one"
    );
    let mut owed = Vec::new();
    n.dsp_code(|r| owed.push(r));
    assert!(owed.is_empty(), "the core's own write: nothing owed ({owed:?})");
    assert_eq!(
        n.fab().dsp_fabric().unwrap().code_handed().1,
        0,
        "bank 4 is no ARM code"
    );
}

/// An MCU write into the DSP's loop in bank 4 runs once the node hands the core the owed code (stale before); the write
/// to a bank the DSP held is reported.
#[test]
fn an_mcu_write_into_a_shared_program_window_invalidates_the_dsp_s_code() {
    let bf = facts(BOARD);
    let bank4 = bf
        .dsp
        .clone()
        .unwrap()
        .banks
        .into_iter()
        .find(|b| b.number == 4)
        .unwrap();
    let mut n = node_on(&bf, &one(), &[]);
    owners(&mut n, R2_START);
    let prog = looping(1);
    for (k, w) in prog.chunks(2).enumerate() {
        dsp_wr(&mut n, bank4.dsp / 2 + k as u32, u16::from_be_bytes([w[0], w[1]])).unwrap();
    }
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(bank4.dsp);
    run(&mut c, &mut n, 6);
    assert_eq!(c.regs().ar[1], 1);
    mcu_wr(&mut n, 2, bank4.mcu, u32::from(mov_word(5)));
    run(&mut c, &mut n, 4);
    assert_eq!(c.regs().ar[1], 1, "stale: nobody told the core yet");
    let mut owed = Vec::new();
    n.dsp_code(|r| {
        owed.push(r);
        c.invalidate_code(r);
    });
    assert_eq!(
        owed.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>(),
        [(u64::from(bank4.dsp), u64::from(bank4.dsp) + 2)],
        "only that word written"
    );
    run(&mut c, &mut n, 4);
    assert_eq!(c.regs().ar[1], 5, "the MCU's instruction ran");
    let b = n.fab().devs().banks().unwrap();
    assert_eq!(
        b.foreign[4].mcu_writes, 1,
        "the MCU wrote a bank the DSP held: reported, not refused"
    );
}

/// Programs the halfword `v` at die offset `off` through the MCU's flash window, in the die's command set, and leaves
/// the die answering its array again.
fn program(n: &mut UppNode, off: u32, v: u16) {
    let base = n.fab().devs().nor().cfg.base;
    match n.fab().devs().nor().nor.cfg.cmdset {
        Cmdset::Intel => {
            mcu_wr(n, 2, base + off, u32::from(INTEL_PROGRAM1));
            mcu_wr(n, 2, base + off, u32::from(v));
        }
        Cmdset::Amd => {
            mcu_wr(n, 2, base + (AMD_UNLOCK_ADDR1 << 1), u32::from(AMD_UNLOCK1));
            mcu_wr(n, 2, base + (AMD_UNLOCK_ADDR2 << 1), u32::from(AMD_UNLOCK2));
            mcu_wr(n, 2, base + (AMD_UNLOCK_ADDR1 << 1), u32::from(AMD_PROGRAM));
            mcu_wr(n, 2, base + off, u32::from(v));
        }
    }
}

/// A NOR program under code the DSP runs in place (the die's own write, which passes the store's watch) runs once the
/// node hands the core its code. While an Intel die answers its status, a DSP data read is refused.
#[test]
fn a_nor_program_invalidates_the_dsp_s_code() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    const AT: u32 = 0x1_0000;
    let prog = looping(1);
    let mut n = node_on(&bf, &one(), &[(AT as usize, &prog)]);
    let code = m.flash.dsp.unwrap() + AT;
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(code);
    run(&mut c, &mut n, 6);
    assert_eq!(c.regs().ar[1], 1);
    // MOV #1, AR1 -> MOV #0, AR1: a program clears bits only
    program(&mut n, AT, mov_word(0));
    let (intel, base) = (
        n.fab().devs().nor().nor.cfg.cmdset == Cmdset::Intel,
        n.fab().devs().nor().cfg.base,
    );
    if intel {
        assert_eq!(
            dsp_rd(&mut n, code / 2),
            Err(BusFault::Refused),
            "the die answers its status"
        );
        // only the access the cost model counts reports the busy die (`fetched`, `fill_wait`), not the fetch itself
        let _ = fetch(&mut n, code, 2);
        assert_eq!(n.fab().dsp_fabric().unwrap().n_flash_fetch_busy, 0);
        C55xBus::fetched(n.fab_mut(), code, 2);
        assert_eq!(n.fab().dsp_fabric().unwrap().n_flash_fetch_busy, 1);
        let _ = C55xBus::fill_wait(n.fab_mut(), code & !15, 16);
        assert_eq!(n.fab().dsp_fabric().unwrap().n_flash_fetch_busy, 2);
        mcu_wr(&mut n, 2, base + AT, u32::from(INTEL_READ_ARRAY));
    }
    let _ = mcu_rd(&mut n, 2, base + AT); // the die settles
    assert_eq!(dsp_rd(&mut n, code / 2), Ok(mov_word(0)), "programmed");
    run(&mut c, &mut n, 4);
    assert_eq!(c.regs().ar[1], 1, "stale until the node hands the code over");
    let mut owed = Vec::new();
    n.dsp_code(|r| {
        owed.push((r.start, r.end));
        c.invalidate_code(r);
    });
    assert!(
        owed.iter()
            .any(|&(s, e)| s <= u64::from(code) && u64::from(code) + 2 <= e),
        "the programmed word is owed: {owed:?}"
    );
    run(&mut c, &mut n, 4);
    assert_eq!(c.regs().ar[1], 0, "the programmed instruction ran");
    assert!(
        n.fab().dsp_fabric().unwrap().code_handed().1 > 0,
        "the flash is the ARM's code too (the one fabric only)"
    );
}

/// A flash-window fetch while the die is out of its array is reported where the cost model counts the access
/// (`C55xBus::fetched`, `C55xBus::fill_wait`), not at the fetch itself (a cache's miss); with the die in its array,
/// none.
#[test]
fn a_busy_die_s_fetch_is_reported_at_the_access_the_cost_model_counts() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let mut n = node_on(&bf, &one(), &[]);
    let code = m.flash.dsp.unwrap() + 0x1_0000;
    let (cmdset, base) = (n.fab().devs().nor().nor.cfg.cmdset, n.fab().devs().nor().cfg.base);
    let busy = |n: &UppNode| n.fab().dsp_fabric().unwrap().n_flash_fetch_busy;
    match cmdset {
        Cmdset::Intel => mcu_wr(&mut n, 2, base, u32::from(INTEL_READ_ID)),
        Cmdset::Amd => {
            mcu_wr(&mut n, 2, base + (AMD_UNLOCK_ADDR1 << 1), u32::from(AMD_UNLOCK1));
            mcu_wr(&mut n, 2, base + (AMD_UNLOCK_ADDR2 << 1), u32::from(AMD_UNLOCK2));
            mcu_wr(&mut n, 2, base + (AMD_UNLOCK_ADDR1 << 1), u32::from(AMD_AUTOSELECT));
        }
    }
    assert!(!n.fab().devs().nor().transparent(), "the die out of its array");
    assert_eq!(fetch(&mut n, code, 4).len(), 4, "the fetch reads the array");
    assert_eq!(busy(&n), 0, "the fetch itself reports nothing");
    C55xBus::fetched(n.fab_mut(), code, 4);
    assert_eq!(busy(&n), 1, "a fetch from the memory itself");
    let _ = C55xBus::fill_wait(n.fab_mut(), code & !15, 16);
    assert_eq!(busy(&n), 2, "a cache fill");
    match cmdset {
        Cmdset::Intel => mcu_wr(&mut n, 2, base, u32::from(INTEL_READ_ARRAY)),
        Cmdset::Amd => mcu_wr(&mut n, 2, base, u32::from(AMD_RESET)),
    }
    let _ = mcu_rd(&mut n, 2, base);
    assert!(n.fab().devs().nor().transparent(), "the die back in its array");
    C55xBus::fetched(n.fab_mut(), code, 4);
    let _ = C55xBus::fill_wait(n.fab_mut(), code & !15, 16);
    assert_eq!(busy(&n), 2, "nothing reported with the die in its array");
    let mut report = String::new();
    n.write_dsp_fabric_report(&mut report).unwrap();
    assert!(report.contains("flash busy: 2 fetch(es)"), "{report}");
}

// --- faults, ownership, the moving bank, the ports -------------------------------------------------------------------

/// The DSP's faults stay on its side (counted in its view, no abort for the MCU). The core stops and reports by
/// default; with the BERR knob it raises BERRINT and runs on.
#[test]
fn the_dsp_s_faults_are_its_own() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let mut n = node_on(&bf, &one(), &[]);
    let mcu_faults = n.fab().view().counters().n_unmapped;
    assert_eq!(dsp_rd(&mut n, 0x3_0000), Err(BusFault::Unmapped));
    assert_eq!(dsp_wr(&mut n, 0x3_0000, 1), Err(BusFault::Unmapped));
    assert_eq!(dsp_wr(&mut n, m.flash.dsp.unwrap() / 2, 1), Err(BusFault::Refused));
    let api = m.api_ram.iter().find_map(|w| w.dsp).unwrap();
    assert!(fetch(&mut n, api, 2).is_empty(), "the API RAM is not fetched");
    let d = n.fab().dsp_fabric().unwrap();
    assert_eq!(d.mem().counters().n_unmapped, 3);
    let (sites, _) = d.mem().unmapped_sites();
    assert_eq!((sites[0].window, sites[0].first_pc), (0x0006_0000, DSP_PC));
    assert_eq!(
        n.fab().view().counters().n_unmapped,
        mcu_faults,
        "the MCU's record untouched"
    );
    assert!(
        n.fab().ctx().fx.pending_abort().is_none(),
        "no abort for the MCU to take"
    );
    // through the core: MOV #1, *(#030100h), not 030000h: the Lead3's MMRs are words 00h-5Fh of every main data page,
    // so 030000h is IER0 to the core (US 6,658,578 §1.5.12 [R])
    let mut prog = Asm::default();
    prog.ins(MOV_K16_SMEM, &[(b'M', ABS23), (b'K', 1)], Some(0x3_0100));
    prog.ins(MOV_K4, &[(b'k', 2), (b'D', 9)], None);
    for (k, w) in prog.0.chunks(2).enumerate() {
        dsp_wr(
            &mut n,
            0x800 + k as u32,
            u16::from_be_bytes([w[0], *w.get(1).unwrap_or(&0x20)]),
        )
        .unwrap();
    }
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(0x1000);
    assert_eq!(c.step(n.fab_mut()), Step::Stopped);
    assert_eq!(
        c.stopped().unwrap().stop,
        Stop::Unmapped {
            space: AddrSpace::Data,
            addr: 0x3_0100,
            write: true,
            fault: BusFault::Unmapped,
        }
    );
    let mut c = Lead3::new(Config {
        unmapped: Unmapped::Berr,
        ..Config::lead3()
    });
    c.force_pc(0x1000);
    run(&mut c, &mut n, 2);
    assert_ne!(c.regs().ifr[1] & 1 << 8, 0, "BERRINTF");
    assert_eq!(c.regs().ar[1], 2, "and runs on");
}

/// Bank ownership is reported, not enforced: the DSP reading bank 8 while the MCU holds it, or the MCU writing bank 6
/// while the DSP does, is counted and made.
#[test]
fn bank_ownership_is_reported_not_enforced() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let bank = |k: u8| m.banks.iter().find(|b| b.number == k).copied().unwrap();
    let mut n = node_on(&bf, &one(), &[]);
    owners(&mut n, R2_START);
    let (b8, b6) = (bank(8), bank(6));
    mcu_wr(&mut n, 2, b6.mcu, 0x1234);
    assert_eq!(dsp_rd(&mut n, b6.dsp / 2), Ok(0x1234), "made");
    assert!(dsp_rd(&mut n, b8.dsp / 2).is_ok());
    // code fetched from it counts as a read too, at the access the cost model counts, not at the fetch itself
    let _ = fetch(&mut n, b8.dsp, 4);
    assert_eq!(
        n.fab().dsp_fabric().unwrap().foreign[8].reads,
        1,
        "the fetch reports nothing"
    );
    C55xBus::fetched(n.fab_mut(), b8.dsp, 4);
    let d = n.fab().dsp_fabric().unwrap();
    assert_eq!((d.foreign[8].reads, d.foreign[8].writes), (2, 0));
    assert_eq!(d.foreign[6], Default::default(), "bank 6 is the DSP's");
    let b = n.fab().devs().banks().unwrap();
    assert_eq!((b.foreign[6].mcu_writes, b.foreign[8].mcu_reads), (1, 0));
    owners(&mut n, R2_ALL_DSP);
    assert!(dsp_rd(&mut n, b8.dsp / 2).is_ok());
    assert_eq!(
        n.fab().dsp_fabric().unwrap().foreign[8].reads,
        2,
        "bank 8 the DSP's now"
    );
    let mut report = String::new();
    n.write_dsp_fabric_report(&mut report).unwrap();
    assert!(
        report.contains("dsp-banks the DSP in banks the MCU held: 8: r=2 w=0"),
        "{report}"
    );
    assert!(
        report.contains("in banks the DSP held: 6: mcu r=0 w=1 dma=0"),
        "{report}"
    );
}

/// Bank 8 moves: while banks 2 and 7 are the DSP's, the first 64 KiB of the MCU's bank-2 window show bank 8, bank 2's
/// own bytes untouched; with bank 2 the MCU's, the window shows bank 2 again.
#[test]
fn bank_8_moves_to_bank_2_s_window_while_the_dsp_holds_banks_2_and_7() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let bank = |k: u8| m.banks.iter().find(|b| b.number == k).copied().unwrap();
    let (b2, b8) = (bank(2), bank(8));
    // each bank's first byte: its table window taken to the whole bank (the table points 256 bytes into bank 8)
    let first = |b: ngfxe_node_upp::board::DspBankFacts| b.dsp & !(b.bytes.next_power_of_two() - 1);
    let (b2_base, b8_base) = (first(b2), first(b8));
    let mut n = node_on(&bf, &one(), &[]);
    dsp_wr(&mut n, (b2_base + 0x120) / 2, 0x6A82).unwrap(); // bank 2's own byte, as the DSP's vectors are
    owners(&mut n, R2_START);
    mcu_wr(&mut n, 2, b2.mcu + 0x120, 0x4D54); // "MT", a song's first bytes
    assert_eq!(dsp_rd(&mut n, (b8_base + 0x120) / 2), Ok(0x4D54), "bank 8's word 0x90");
    assert_eq!(dsp_rd(&mut n, (b2_base + 0x120) / 2), Ok(0x6A82), "bank 2 untouched");
    assert_eq!(mcu_rd(&mut n, 2, b2.mcu + 0x120), 0x4D54);
    owners(&mut n, 0);
    assert_eq!(mcu_rd(&mut n, 2, b2.mcu + 0x120), 0x6A82, "bank 2's own window again");
    assert_eq!(n.fab().devs().banks().unwrap().n_moved, 2);
}

/// The MCU's loads and stores in a bank it holds are of its own memory: the poll detector has no site there, and the
/// windows' count passes them over. In the same bank held by the DSP both have them, and the runner's count throughout.
#[test]
fn the_mcu_s_accesses_of_a_bank_it_holds_are_no_polls() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let at = m.banks.iter().find(|b| b.number == 7).unwrap().mcu + 0x120;
    let mut n = node_on(&bf, &one(), &[]);
    let seen = |n: &UppNode| {
        let polled = n.fab().observer().poll.site(MCU_PC, at).map_or(0, |s| s.reads);
        (polled, n.fab().devs().banks().unwrap().n_access)
    };
    owners(&mut n, R2_START & !(1 << 7));
    mcu_wr(&mut n, 2, at, 0x4D54);
    for _ in 0..3 {
        assert_eq!(mcu_rd(&mut n, 2, at), 0x4D54);
    }
    assert_eq!(seen(&n), (0, 0));
    assert_eq!(n.fab_mut().read(By::Runner(0), 2, at), 0x4D54);
    assert_eq!(seen(&n), (0, 1));
    owners(&mut n, R2_START | 1 << 7);
    for _ in 0..3 {
        assert_eq!(mcu_rd(&mut n, 2, at), 0x4D54);
    }
    assert_eq!(seen(&n), (3, 4));
}

/// The lines the node printed since the last call.
fn lines(n: &mut UppNode) -> Vec<String> {
    let mut out = Vec::new();
    n.fab_mut().ctx_mut().fx.drain_diags(|d| {
        if let Diag::Line { text, .. } = d {
            out.push(text);
        }
    });
    out
}

/// The DSP's I/O is the RHEA dual view the fabric holds. Before `attach_dsp_io` a port faults on the DSP's side alone.
/// After it (once only) the view is what `RheaBus::io_view` builds, a register is the same for both masters (`o = 2p`),
/// and an undeclared port goes to the RHEA latch, announced once.
#[test]
fn the_dsp_s_io_is_the_rhea_dual_view() {
    let bf = facts(BOARD);
    let mut n = node_on(&bf, &one(), &[]);
    let f = n.fab_mut();
    let mcu_faults = f.view().counters().n_unmapped;
    assert_eq!(
        C55xBus::io_read(f, 0x5802, at()),
        Err(BusFault::Unmapped),
        "no RHEA bus attached"
    );
    assert_eq!(C55xBus::io_write(f, 0x0801, 1, at()), Err(BusFault::Unmapped));
    assert_eq!(f.dsp_fabric().unwrap().io_view().counters().n_unmapped, 2);
    assert_eq!(f.view().counters().n_unmapped, mcu_faults, "the MCU's record untouched");
    assert!(f.ctx().fx.pending_abort().is_none(), "no abort for the MCU to take");
    n.attach_dsp_io(&[]).expect("the RHEA bus attaches");
    assert!(n.attach_dsp_io(&[]).is_err(), "once");
    let want = n.rhea().unwrap().io_view(IO_VIEW, n.fab().stores()).unwrap();
    let shape = |v: &ngfxe_emu_bus::View| {
        v.regions()
            .iter()
            .map(|r| (r.name, r.base, r.size, r.dev, r.kind))
            .collect::<Vec<_>>()
    };
    let d = n.fab().dsp_fabric().unwrap();
    assert!(d.io_attached());
    assert_eq!((d.io_view().id(), d.io_view().space()), (IO_VIEW, AddrSpace::Io));
    assert_eq!(shape(d.io_view()), shape(&want), "the view the RHEA bus builds");
    // o = 2p through the fabric's bus: one register, both masters; an undeclared port is the latch's
    owners(&mut n, R2_START);
    let _ = lines(&mut n);
    let f = n.fab_mut();
    assert_eq!(
        C55xBus::io_read(f, 0x5802, at()),
        Ok(R2_START),
        "DSPMIF's R2, the MCU's 0x0600B004"
    );
    C55xBus::io_write(f, 0x0801, 0x1234, at()).unwrap();
    assert_eq!(C55xBus::io_read(f, 0x0801, at()), Ok(0x1234));
    let text = lines(&mut n);
    assert_eq!(text.len(), 1, "announced once: {text:?}");
    assert!(
        text[0].starts_with("RHEA     port 0x0801 (MCU 0x06001002) written by cdsp at pc=0x0084B7C0"),
        "{}",
        text[0]
    );
    let c = n.rhea().unwrap().latch.cells[&0x0801];
    assert_eq!(
        (c.value, c.reads, c.writes, c.first_master, c.first_pc),
        (0x1234, 1, 1, masters::DSP.0, DSP_PC)
    );
    let io = n.fab().dsp_fabric().unwrap().io_view().counters();
    assert_eq!((io.n_reads, io.n_writes), (2, 1));
    let mut report = String::new();
    n.write_dsp_fabric_report(&mut report).unwrap();
    assert!(
        report.contains("; io 2 read(s) 1 write(s), 0 unmapped;"),
        "the attached view's counts, from the attach: {report}"
    );
}

const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";
/// `port(#k16)`: the absolute I/O operand (`ngfxe-cpu-c55x`'s address engine).
const PORT16: u32 = 0x51;
const T0: u32 = 4;

/// A Lead3 on the fabric reaches its ports: it reads DSPMIF's R2 as the MCU wrote it and writes into the RHEA latch.
/// Before the attach the same read stops the core at an unmapped I/O address.
#[test]
fn a_lead3_on_the_fabric_reaches_its_ports() {
    let bf = facts(BOARD);
    let mut n = node_on(&bf, &one(), &[]);
    let mut prog = Asm::default();
    prog.ins(MOV_SMEM_DST, &[(b'M', PORT16), (b'D', T0)], Some(0x5802));
    prog.ins(MOV_K16_SMEM, &[(b'M', PORT16), (b'K', 0x00A5)], Some(0x0801));
    for (k, w) in prog.0.chunks(2).enumerate() {
        let v = u16::from_be_bytes([w[0], *w.get(1).unwrap_or(&0x20)]);
        dsp_wr(&mut n, 0x800 + k as u32, v).unwrap();
    }
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(0x1000);
    assert_eq!(c.step(n.fab_mut()), Step::Stopped);
    assert_eq!(
        c.stopped().unwrap().stop,
        Stop::Unmapped {
            space: AddrSpace::Io,
            addr: 0x5802,
            write: false,
            fault: BusFault::Unmapped,
        },
        "no RHEA bus attached"
    );
    n.attach_dsp_io(&[]).unwrap();
    owners(&mut n, R2_START);
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(0x1000);
    run(&mut c, &mut n, 2);
    assert_eq!(c.regs().t[0], R2_START, "DSPMIF's R2 through port 5802h");
    let cell = n.rhea().unwrap().latch.cells[&0x0801];
    assert_eq!((cell.value, cell.first_master), (0x00A5, masters::DSP.0));
}

// --- the sections and the default map --------------------------------------------------------------------------------

/// The one fabric's state (the DSP's RAM and banks, the ownership and I/O counts) round-trips in sections only it
/// registers; the ports live in their models' sections and the RHEA latch's, which the attach registers.
#[test]
fn the_one_fabric_s_state_round_trips_in_its_own_sections() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let mut a = node_on(&bf, &one(), &[]);
    let mut b = node_on(&bf, &one(), &[]);
    let has = |s: &str| a.sections().iter().any(|d| d.name == s);
    assert!(has("lead3.space") && has("lead3.io"));
    for n in [&mut a, &mut b] {
        n.attach_dsp_io(&[]).unwrap();
    }
    owners(&mut a, R2_START);
    dsp_wr(&mut a, 0x1234, 0x5A5A).unwrap();
    let b8 = m.banks.iter().find(|x| x.number == 8).unwrap();
    dsp_wr(&mut a, b8.dsp / 2, 0x0808).unwrap();
    mcu_wr(&mut a, 2, m.banks.iter().find(|x| x.number == 3).unwrap().mcu, 0x0303);
    C55xBus::io_write(a.fab_mut(), 0x0801, 0x0001, at()).unwrap();
    carry(&mut a, &mut b);
    let (da, db) = (a.fab().dsp_fabric().unwrap(), b.fab().dsp_fabric().unwrap());
    assert_eq!(da.foreign, db.foreign);
    assert_eq!(da.foreign[8].writes, 1, "the DSP wrote bank 8, the MCU's");
    assert_eq!(
        (da.io_view().counters(), da.mem().counters()),
        (db.io_view().counters(), db.mem().counters())
    );
    let (ba, bb) = (a.fab().devs().banks().unwrap(), b.fab().devs().banks().unwrap());
    assert_eq!((ba.foreign, ba.n_access), (bb.foreign, bb.n_access));
    assert!(db.code_owed(), "a load owes the DSP everything");
    assert_eq!(dsp_rd(&mut b, 0x1234), Ok(0x5A5A));
    assert_eq!(dsp_rd(&mut b, b8.dsp / 2), Ok(0x0808));
    assert_eq!(
        dsp_rd(&mut b, m.banks.iter().find(|x| x.number == 3).unwrap().dsp / 2),
        Ok(0x0303)
    );
    assert_eq!(C55xBus::io_read(b.fab_mut(), 0x0801, at()), Ok(0x0001));
}

/// The default map (`MemoryMap::Hle`) is untouched: 32 MCU regions with PDRAM and the 256-byte DSP window, no DSP
/// view, no store watch (so no code owed the ARM), no one-fabric section, and attaching the DSP's I/O is refused.
#[test]
fn the_hle_map_is_untouched() {
    let bf = facts(BOARD);
    let mut n = node_on(&bf, &UppOptions::default(), &[]);
    assert!(n.attach_dsp_io(&[]).is_err());
    assert!(n.rhea().is_none() && n.fab().devs().ctsi().dsp_half().is_none());
    let f = n.fab();
    let names: Vec<&str> = f.view().regions().iter().map(|r| r.name).collect();
    assert_eq!(names.len(), 32, "the default map's 32 regions");
    assert_eq!(
        &names[..6],
        ["pdram", "dspwin", "sram", "mdi-win", "w-05100000", "w-07000000"]
    );
    assert!(f.dsp_fabric().is_none());
    assert!(!f.stores().any_watched(), "no watch, so no ARM invalidation");
    let has = |s: &str| n.sections().iter().any(|d| d.name == s);
    assert!(!has("lead3.space") && !has("lead3.io"));
    program(&mut n, 0x1_0000, 0x0000);
    mcu_wr(&mut n, 4, 0x000C_0000, 0x1234_5678);
    assert!(!n.fab().stores().has_hits());
    let mut owed = 0;
    n.dsp_code(|_| owed += 1);
    assert_eq!(owed, 0);
    assert_eq!(dsp_rd(&mut n, 0x80), Err(BusFault::Unmapped));
    let mut report = String::new();
    n.write_dsp_fabric_report(&mut report).unwrap();
    assert!(report.is_empty());
}

/// In the one fabric, a DSP write into a big bank (memory the ARM executes through its window) owes the ARM that code,
/// handed over after the next step's bookkeeping; a write into the DSP's internal RAM owes nothing.
#[test]
fn the_arm_is_owed_code_only_in_the_one_fabric() {
    let bf = facts(BOARD);
    let m = bf.dsp.clone().unwrap();
    let b2 = m.banks.iter().find(|b| b.number == 2).copied().unwrap();
    let mut n = node_on(&bf, &one(), &[]);
    let before = n.fab().dsp_fabric().unwrap().code_handed().1;
    dsp_wr(&mut n, 0x80, 1).unwrap();
    n.dsp_code(|_| {});
    assert_eq!(
        n.fab().dsp_fabric().unwrap().code_handed().1,
        before,
        "its own RAM: nothing"
    );
    dsp_wr(&mut n, b2.dsp / 2, 1).unwrap();
    n.dsp_code(|_| {});
    assert_eq!(
        n.fab().dsp_fabric().unwrap().code_handed().1,
        before + 1,
        "bank 2: the ARM's code"
    );
}
