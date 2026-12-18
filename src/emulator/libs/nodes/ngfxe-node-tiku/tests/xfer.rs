// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's transfer block on the TIKU node (`ngfxe_ip_tiku::xfer`, the node's moves in `crate::xfer`): on the
//! A-DSP's I/O view alone, a started channel's words moved through the A-DSP's own view at its start, its end in `DONE`
//! and at the CTSI's bank 5 bit 15, which reaches the A-DSP's vector 6 once unmasked; and its section, which a snapshot
//! may lack.

mod support;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AccessCtx, Node, Origin, Time, Visitor};
use ngfxe_emu_state::{Registry, SectionSource};
use ngfxe_ip_tiku::xfer::{self, START, TO_EXTERNAL, Xfer, port, reg};
use ngfxe_node_tiku::dsp_views::{ADSP, CDSP};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_products_tiku::products::rh12::RH12_0660;
use ngfxe_subsys_lead3::instance::IO;

/// `CTSIADSPIMCR5`, the A-DSP's mask clear of bank 5, as its port.
const ADSP_IMCR5: u16 = 0x40BB;
/// `CTSIIIDR5`, bank 5's pending word, as a DSP's port (write 1 to clear).
const IIDR5: u16 = 0x4082;
/// Bank 5, counted from 0.
const BANK5: usize = 4;

fn node() -> TikuNode {
    let b = ngfxe_desc::ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&b).unwrap().nor_bytes];
    // the MCU's first instruction: a branch to itself
    die[ENTRY as usize..][..4].copy_from_slice(&0xEAFF_FFFE_u32.to_le_bytes());
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &b,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// DSP `k` as the running master, for `f`.
fn as_dsp<T>(n: &mut TikuNode, k: usize, f: impl FnOnce(&mut ngfxe_node_tiku::fabric::Fab) -> T) -> T {
    let fab = n.fab_mut();
    fab.running = 1 + k as u8;
    fab.d.running = fab.running;
    let r = f(fab);
    fab.running = 0;
    fab.d.running = 0;
    r
}

const AT: Origin = Origin { pc: 0, lr: 0, mode: 0 };

/// The A-DSP writes `v` to its port `p`.
fn out(n: &mut TikuNode, p: u16, v: u16) {
    assert!(
        as_dsp(n, ADSP, |f| C55xBus::io_write(f, p, v, AT)).is_ok(),
        "port 0x{p:04X}"
    );
}

/// The A-DSP reads its port `p`.
fn inp(n: &mut TikuNode, p: u16) -> u16 {
    as_dsp(n, ADSP, |f| C55xBus::io_read(f, p, AT)).unwrap()
}

/// The A-DSP's data word `w`.
fn word(n: &mut TikuNode, w: u32) -> u16 {
    as_dsp(n, ADSP, |f| C55xBus::read(f, w, AT)).unwrap()
}

/// The A-DSP writes its data word `w`.
fn put(n: &mut TikuNode, w: u32, v: u16) {
    assert!(
        as_dsp(n, ADSP, |f| C55xBus::write(f, w, v, AT)).is_ok(),
        "word 0x{w:06X}"
    );
}

/// The MCU's 32-bit word at `a`, through its bus; `Some(v)` writes `v` first.
fn mcu(n: &mut TikuNode, a: u32, v: Option<u32>) -> u32 {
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
    if let Some(v) = v {
        bus.write32(&ac, a, v);
    }
    bus.read32(&ac, a)
}

/// Channel `ch` set up and started as the transfer task does it.
fn start(n: &mut TikuNode, ch: usize, count: u16, control: u16, coded: u16, external: u32) {
    for p in [port::ENABLE_A, port::ENABLE_B] {
        let was = inp(n, p);
        out(n, p, was | 1 << ch);
    }
    out(n, Xfer::channel_port(ch, reg::COUNT), count);
    out(n, Xfer::channel_port(ch, reg::CONTROL), control);
    out(n, Xfer::channel_port(ch, reg::INTERNAL), coded);
    out(n, Xfer::channel_port(ch, reg::EXTERNAL_HI), (external >> 16) as u16);
    out(n, Xfer::channel_port(ch, reg::EXTERNAL_LO), external as u16);
    out(n, Xfer::channel_port(ch, reg::CONTROL), control | START);
}

/// Whether the A-DSP's vector 6 is asserted.
fn vector6(n: &TikuNode) -> bool {
    ngfxe_node_tiku::dsp::lines(&n.fab().d, ADSP).any(ngfxe_cpu_c55x::int_line(6).unwrap())
}

/// The block is the A-DSP's, at port `0x1800` of its I/O view; the C-DSP's view has no such region.
#[test]
fn the_block_is_on_the_a_dsp_s_io_view_alone() {
    let n = node();
    let region = |k: usize| {
        n.fab().dsps[k].views[IO]
            .regions()
            .iter()
            .find(|r| r.name == "XFER.ADSP")
            .map(|r| (r.base, r.size))
    };
    assert_eq!(region(ADSP), Some((0x3000, xfer::SIZE)));
    assert_eq!(region(CDSP), None);
}

/// A recording's request, in small: words from the MCU's SDRAM (the A-DSP's data word `0x600000` on, the MCU's halfword
/// at byte `2w`) into the internal RAM at word `0xB49C`, at the start. The end: `DONE`'s bit, read once; the CTSI's
/// bank 5 bit 15, which reaches the A-DSP's vector 6 once the A-DSP unmasks it, as the task does, and which its
/// acknowledge clears, as the end handler does.
#[test]
fn a_channel_moves_its_words_in_at_its_start_and_its_end_reaches_vector_6() {
    let mut n = node();
    // two halfwords a word: the camera's buffer at MCU 0x0A520010 is the A-DSP's word 0x690008
    mcu(&mut n, 0x0A52_0010, Some(0x2222_1111));
    mcu(&mut n, 0x0A52_0014, Some(0x4444_3333));
    out(&mut n, ADSP_IMCR5, 0x8000);
    assert!(!vector6(&n), "nothing ended yet");
    start(&mut n, 0, 4, 0, 0x349C, 0x0069_0008);
    let moved: Vec<u16> = (0..4).map(|i| word(&mut n, 0xB49C + i)).collect();
    assert_eq!(moved, [0x1111, 0x2222, 0x3333, 0x4444]);
    assert_eq!(n.fab().d.xfer.port(Xfer::channel_port(0, reg::CONTROL)) & START, 0);
    assert_ne!(n.fab().d.ctsi.pending_word(BANK5) & 0x8000, 0, "bank 5 bit 15 raised");
    assert!(vector6(&n), "the end at vector 6");
    // the end handler: DONE once, then the acknowledge
    assert_eq!((inp(&mut n, port::DONE), inp(&mut n, port::DONE)), (1, 0));
    out(&mut n, IIDR5, 0x8000);
    assert_eq!(n.fab().d.ctsi.pending_word(BANK5) & 0x8000, 0);
    assert!(!vector6(&n), "acknowledged");
}

/// Out of the internal RAM ([`TO_EXTERNAL`]): words `0x8010` on to the MCU's SDRAM, which the MCU reads as written.
/// Masked for the A-DSP, the end is pending at the CTSI and reaches no vector.
#[test]
fn a_channel_moves_its_words_out_and_a_masked_end_reaches_no_vector() {
    let mut n = node();
    for (i, v) in [0xAAAA_u16, 0xBBBB].into_iter().enumerate() {
        put(&mut n, 0x8010 + i as u32, v);
    }
    start(&mut n, 1, 2, TO_EXTERNAL, 0x0010, 0x0069_0100);
    assert_eq!(mcu(&mut n, 0x0A52_0200, None), 0xBBBB_AAAA);
    assert_eq!(inp(&mut n, port::DONE), 0b10);
    assert_ne!(n.fab().d.ctsi.pending_word(BANK5) & 0x8000, 0);
    assert!(!vector6(&n), "masked");
}

// --- the section ---------------------------------------------------------------------------------------------------

/// The node's sections as a state registry's source, `keep` choosing which of the node's are in it.
struct Source<'a> {
    node: &'a mut TikuNode,
    map: Vec<usize>,
}

impl SectionSource for Source<'_> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        self.node.visit_section(self.map[index], v);
    }
}

/// A registry of `n`'s sections that `keep` takes, and the node's indexes of them.
fn registry(n: &TikuNode, keep: impl Fn(&str) -> bool) -> (Registry, Vec<usize>) {
    let mut r = Registry::new();
    let mut map = Vec::new();
    for (i, d) in n.sections().iter().enumerate() {
        let name = format!("{}", d.name);
        if !keep(&name) {
            continue;
        }
        if d.optional {
            r.register_optional(&name, d.version).unwrap();
        } else {
            r.register(&name, d.version).unwrap();
        }
        map.push(i);
    }
    (r, map)
}

/// The block's section, `adsp.xfer`, is optional: a snapshot without it (one taken before the block was there)
/// restores with the block at its reset and everything else as saved. The other way, a snapshot with the section
/// refuses to load where the machine has no model for it, saying so.
#[test]
fn its_section_may_be_absent_and_a_machine_without_it_refuses_one_that_has_it_plainly() {
    let is_xfer = |s: &str| s == "adsp.xfer";
    let mut a = node();
    let d = a
        .sections()
        .iter()
        .find(|d| format!("{}", d.name) == "adsp.xfer")
        .copied();
    assert!(d.is_some_and(|d| d.optional), "{d:?}");
    // the source: a block in use, and a bank-5 bit up at the CTSI
    start(&mut a, 2, 0, 0, 0x0000, 0x0069_0000);
    assert_eq!(a.fab().d.xfer.port(port::DONE), 0b100);
    // saved without the block's section: restores with the block at its reset, the CTSI as saved
    let (without, map) = registry(&a, |s| !is_xfer(s));
    let bytes = without.save(&mut Source { node: &mut a, map }).unwrap();
    let mut b = node();
    let (full, map) = registry(&b, |_| true);
    full.load(&mut Source { node: &mut b, map }, &bytes).unwrap();
    assert_eq!(b.fab().d.xfer.cell, Xfer::new().cell);
    assert_eq!(b.fab().d.ctsi.pending_word(BANK5), a.fab().d.ctsi.pending_word(BANK5));
    // saved with it, loaded where the machine has no model for it: refused, by name
    let (full_a, map) = registry(&a, |_| true);
    let bytes = full_a.save(&mut Source { node: &mut a, map }).unwrap();
    let mut c = node();
    let (older, map) = registry(&c, |s| !is_xfer(s));
    let e = older.load(&mut Source { node: &mut c, map }, &bytes).unwrap_err();
    assert!(
        e.why
            .contains("the snapshot has a section 'adsp.xfer' this machine has no model for"),
        "{}",
        e.why
    );
}
