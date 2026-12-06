// SPDX-License-Identifier: MPL-2.0

//! The view transform: a word-addressed master (the Lead3) reaching the MCU's byte fabric by `words`' rule, on a
//! synthetic two-master fabric shaped as the UPP8M's: the API RAM (MCU `0x05000000`, DSP words `0x6000`), the DSP's
//! private RAM, and a register block the MCU reaches at `0x06010000` and the DSP at port `0x8000` (the RHEA dual view,
//! `o = 2p`).

use ngfxe_emu_bus::{
    Backing, Bus, DevId, DeviceSet, NoObserver, Region, Stores, View, WordWindow, kind, widths, words,
};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AddrSpace, Ctx, Effects, MasterId, NetId, Origin, Time, ViewId};

const MCU: MasterId = MasterId(0);
const DSP: MasterId = MasterId(2);
const API_MCU: u32 = 0x0500_0000;
const API_WORD: u32 = 0x6000;
const API_BYTES: u32 = 0x800;
const RAM_WORD: u32 = 0x0060;
const RAM_WORDS: u32 = 0x5FA0; // up to the API RAM
const BLOCK_MCU: u32 = 0x0601_0000;
const BLOCK_PORT: u32 = 0x8000;
const BLOCK_BYTES: u32 = 0x130;

/// A register block that records who reached it, where, in which space.
#[derive(Default)]
struct Block {
    reg: Vec<u16>,
    seen: Vec<(MasterId, AddrSpace, u32, bool, u32)>,
}

impl DeviceSet for Block {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        let v = u32::from(self.reg[(a.off >> 1) as usize]);
        self.seen.push((a.master, a.space, a.off, false, v));
        v
    }
    fn write(&mut self, _: DevId, a: &Access, v: u32, _: &mut Stores, _: &mut Effects) {
        self.reg[(a.off >> 1) as usize] = v as u16;
        self.seen.push((a.master, a.space, a.off, true, v));
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// The fabric: the MCU's view (0), the DSP's program/data view (1) and its I/O view (2), over one set of stores.
struct Fabric {
    views: [View; 3],
    stores: Stores,
    block: Block,
    ctx: Ctx,
    obs: NoObserver,
}

const VIEW_MCU: usize = 0;
const VIEW_DSP: usize = 1;
const VIEW_IO: usize = 2;

fn fabric() -> Fabric {
    let mut stores = Stores::new();
    let api = stores.add_zeroed("api", API_BYTES as usize);
    let ram = stores.add_zeroed("dsp-ram", words::byte_of(RAM_WORDS) as usize);
    let mut views = [
        View::new(ViewId(0)),
        View::new(ViewId(1)),
        View::with_space(ViewId(2), AddrSpace::Io),
    ];
    let shared = |base| Region {
        notify: true, // memory another master shares: a write ends the quiet window (the MDI region, both sides)
        backing: Some(Backing { store: api, offset: 0 }),
        ..Region::new("api", base, API_BYTES, kind::RAM)
    };
    views[VIEW_MCU].add(shared(API_MCU), &stores).unwrap();
    views[VIEW_DSP].add(shared(words::byte_of(API_WORD)), &stores).unwrap();
    views[VIEW_DSP]
        .add(
            Region {
                backing: Some(Backing { store: ram, offset: 0 }),
                ..Region::new("iram", words::byte_of(RAM_WORD), words::byte_of(RAM_WORDS), kind::RAM)
            },
            &stores,
        )
        .unwrap();
    let block = |base| Region {
        widths: widths::W16,
        dev: Some(DevId(0)),
        ..Region::new("block", base, BLOCK_BYTES, kind::MMIO)
    };
    views[VIEW_MCU].add(block(BLOCK_MCU), &stores).unwrap();
    views[VIEW_IO].add(block(words::byte_of(BLOCK_PORT)), &stores).unwrap();
    Fabric {
        views,
        stores,
        block: Block {
            reg: vec![0; (BLOCK_BYTES / 2) as usize],
            seen: Vec::new(),
        },
        ctx: Ctx::new("word-view"),
        obs: NoObserver,
    }
}

impl Fabric {
    fn bus(&mut self, view: usize) -> Bus<'_, Block, NoObserver> {
        Bus {
            views: &mut self.views,
            view,
            stores: &mut self.stores,
            devs: &mut self.block,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
}

fn ac(master: MasterId) -> AccessCtx {
    AccessCtx {
        master,
        origin: Origin {
            pc: 0x0084_B7C0,
            lr: 0,
            mode: 0,
        },
        attrs: AccessAttrs::CPU,
        time: Time(90),
    }
}

#[test]
fn a_dsp_word_is_two_mcu_bytes_most_significant_first() {
    let mut f = fabric();
    let (m, d) = (ac(MCU), ac(DSP));
    // the DSP writes its frame counter's halves at words 0x6328/0x6329
    f.bus(VIEW_DSP).write_word(&d, 0x6328, 0x1234);
    f.bus(VIEW_DSP).write_word(&d, 0x6329, 0x5678);
    let mut b = f.bus(VIEW_MCU);
    assert_eq!(
        b.read16(&m, API_MCU + 0x650),
        0x1234,
        "the MCU's +0x650 is the high half"
    );
    assert_eq!(b.read16(&m, API_MCU + 0x652), 0x5678);
    assert_eq!(
        b.read8(&m, API_MCU + 0x650),
        0x12,
        "the most significant byte at the even address"
    );
    assert_eq!(
        b.read32(&m, API_MCU + 0x650),
        0x1234_5678,
        "an MCU word at 2w: word w high, word w + 1 low (the C55x long-word order)"
    );
    // and back: the MCU's halfword is the DSP's word
    b.write16(&m, API_MCU + 2 * 0x1F4, 0xBEEF);
    assert_eq!(f.bus(VIEW_DSP).read_word(&d, API_WORD + 0x1F4), 0xBEEF);
    let w = WordWindow {
        word: API_WORD,
        mcu: API_MCU,
        words: API_BYTES / 2,
    };
    assert_eq!(w.mcu_of(0x6328), Some(API_MCU + 0x650));
}

#[test]
fn the_dual_view_bus_is_one_device_at_o_equal_2p() {
    let mut f = fabric();
    let (m, d) = (ac(MCU), ac(DSP));
    // the MCU writes offset 0x40 of the block; the DSP reads port 0x8020 of it: the same register
    f.bus(VIEW_MCU).write16(&m, BLOCK_MCU + 0x40, 0x0AA9);
    assert_eq!(f.bus(VIEW_IO).read_word(&d, BLOCK_PORT + 0x20), 0x0AA9);
    // the DSP writes port 0x807F (+0xFE, CTSIDSPGPTR's place); the MCU reads it at +0xFE
    f.bus(VIEW_IO).write_word(&d, BLOCK_PORT + 0x7F, 0xFFFF);
    assert_eq!(f.bus(VIEW_MCU).read16(&m, BLOCK_MCU + 0xFE), 0xFFFF);
    assert_eq!(
        f.block.seen,
        [
            (MCU, AddrSpace::Data, 0x40, true, 0x0AA9),
            (DSP, AddrSpace::Io, 0x40, false, 0x0AA9),
            (DSP, AddrSpace::Io, 0xFE, true, 0xFFFF),
            (MCU, AddrSpace::Data, 0xFE, false, 0xFFFF),
        ],
        "one instance: the same offsets, each master's id and its view's space"
    );
    // the views' own counters: each master's accesses counted in its own view
    assert_eq!(f.views[VIEW_IO].counters().n_reads, 1);
    assert_eq!(f.views[VIEW_MCU].counters().n_writes, 1);
}

#[test]
fn a_dsp_store_the_mcu_shares_ends_the_quiet_window_its_private_ram_does_not() {
    let mut f = fabric();
    let d = ac(DSP);
    f.bus(VIEW_DSP).write_word(&d, RAM_WORD + 7, 0x1111);
    assert!(!f.ctx.fx.touched(), "its private RAM is no one else's news");
    f.bus(VIEW_DSP).write_word(&d, API_WORD + 0x1F5, 0x0002); // the m2d tail cursor
    assert!(f.ctx.fx.take_touched(), "a shared store's write is");
    let _ = f.bus(VIEW_DSP).read_word(&d, API_WORD);
    assert!(!f.ctx.fx.touched(), "a load is not");
    let _ = f.bus(VIEW_IO).read_word(&d, BLOCK_PORT);
    assert!(f.ctx.fx.take_touched(), "a device access is, by the bracket");
}

#[test]
fn a_dsp_access_nothing_decodes_is_counted_in_its_own_view() {
    let mut f = fabric();
    let d = ac(DSP);
    assert_eq!(f.bus(VIEW_DSP).read_word(&d, 0x7_0000), 0, "the fault policy's value");
    assert_eq!(f.views[VIEW_DSP].counters().n_unmapped, 1);
    assert_eq!(f.views[VIEW_MCU].counters().n_unmapped, 0);
    let (sites, dropped) = f.views[VIEW_DSP].unmapped_sites();
    assert_eq!(
        (sites[0].window, sites[0].first_pc, dropped),
        (0x000E_0000, 0x0084_B7C0, 0)
    );
    // under the context's default policy the access stops the run and says where (stop and report)
    let a = f.ctx.fx.take_abort().expect("a model's stop");
    assert!(a.unmodelled && !a.is_write && a.addr == 0x000E_0000 && a.pc == 0x0084_B7C0);
}

/// A master whose bus reaches its stores without [`Bus`] (the node's DSP bus) records its faults in its own view:
/// counted as the bus counts one, the window remembered with its first pc, the report in its usual form. No other view
/// and no abort latch is touched.
#[test]
fn a_word_master_s_own_bus_records_its_faults_in_its_view() {
    let mut f = fabric();
    f.views[VIEW_DSP].note_fault(0x0084_B7C0, words::byte_of(0x7_0000), false);
    f.views[VIEW_DSP].note_fault(0x0084_B7C2, words::byte_of(0x7_0001), true);
    assert_eq!(f.views[VIEW_DSP].counters().n_unmapped, 2);
    assert_eq!(f.views[VIEW_MCU].counters().n_unmapped, 0);
    let (sites, dropped) = f.views[VIEW_DSP].unmapped_sites();
    assert_eq!(sites.len(), 1, "one 64 KiB window");
    assert_eq!(
        (
            sites[0].window,
            sites[0].first_pc,
            sites[0].n_read,
            sites[0].n_write,
            dropped
        ),
        (0x000E_0000, 0x0084_B7C0, 1, 1, 0)
    );
    assert!(
        f.ctx.fx.pending_abort().is_none(),
        "the bus's abort latch is not touched"
    );
    let report = f.views[VIEW_DSP].unmapped_report().to_string();
    assert!(
        report.starts_with("unmapped  2 access(es) over 1 window(s)"),
        "{report}"
    );
}
