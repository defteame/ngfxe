// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's transfer block with music's request (`ngfxe_ip_tiku::xfer`, the node's moves in `crate::xfer`). Before a
//! track plays, 05.50's output task loads its sampling rate's table, and the service task copies up to 120 words itself
//! and hands a longer copy to the block: at 44.1 kHz, 390 words from the A-DSP's flash window into its internal RAM
//! \[C:fw: the rate's module names its table's length; the service task's bound at `0x021764`; C:run: the transfer
//! task's channel 0 with count `0x0186`, control 0, internal `0xB82C`, external `0x0072:E1F7`, for a 44.1 kHz MP3\].
//! Here that request, on a die whose flash holds a known pattern.

mod support;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_core::Origin;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_ip_tiku::xfer::{START, Xfer, internal_word, port, reg};
use ngfxe_node_tiku::dsp_views::{ADSP, FLASH_BASE};
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_products_tiku::products::rh12::RH12_0660;

/// The request's count, as the transfer task wrote it \[C:run\].
const COUNT: u16 = 0x0186;
/// Its internal word, as coded \[C:run\].
const INTERNAL_CODED: u16 = 0xB82C;
/// The internal word that names: where the service task was asked to put the table \[C:run: its destination
/// `0x782C`\].
const INTERNAL: u32 = 0x782C;
/// Its external word: in the flash window \[C:run\].
const EXTERNAL: u32 = 0x0072_E1F7;
/// The flash window's first data word (program byte [`FLASH_BASE`]); a node that has run no code shows the NOR from its
/// start there.
const WINDOW: u32 = FLASH_BASE / 2;
/// `CTSIADSPIMCR5`, the A-DSP's mask clear of bank 5, as its port.
const ADSP_IMCR5: u16 = 0x40BB;

const AT: Origin = Origin { pc: 0, lr: 0, mode: 0 };

/// The table's word `i` in the pattern: its two bytes differ, so a swapped byte order shows.
fn pattern(i: u32) -> u16 {
    (0x1100 + i * 0x0101) as u16 ^ 0x00A5
}

/// A node on a die of 0xFF bytes, the MCU held at its entry, the table's words in the NOR where the window shows
/// [`EXTERNAL`] on, as halfwords in the MCU's byte order.
fn node() -> TikuNode {
    let b = ngfxe_desc::ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&b).unwrap().nor_bytes];
    // the MCU's first instruction: a branch to itself
    die[ENTRY as usize..][..4].copy_from_slice(&0xEAFF_FFFE_u32.to_le_bytes());
    let at = 2 * (EXTERNAL - WINDOW) as usize;
    for i in 0..u32::from(COUNT) {
        die[at + 2 * i as usize..][..2].copy_from_slice(&pattern(i).to_le_bytes());
    }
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

/// The A-DSP as the running master, for `f`.
fn as_adsp<T>(n: &mut TikuNode, f: impl FnOnce(&mut ngfxe_node_tiku::fabric::Fab) -> T) -> T {
    let fab = n.fab_mut();
    fab.running = 1 + ADSP as u8;
    fab.d.running = fab.running;
    let r = f(fab);
    fab.running = 0;
    fab.d.running = 0;
    r
}

/// The A-DSP writes `v` to its port `p`.
fn out(n: &mut TikuNode, p: u16, v: u16) {
    assert!(as_adsp(n, |f| C55xBus::io_write(f, p, v, AT)).is_ok(), "port 0x{p:04X}");
}

/// The A-DSP reads its port `p`.
fn inp(n: &mut TikuNode, p: u16) -> u16 {
    as_adsp(n, |f| C55xBus::io_read(f, p, AT)).unwrap()
}

/// The A-DSP's data word `w`.
fn word(n: &mut TikuNode, w: u32) -> u16 {
    as_adsp(n, |f| C55xBus::read(f, w, AT)).unwrap()
}

/// The A-DSP writes its data word `w`.
fn put(n: &mut TikuNode, w: u32, v: u16) {
    assert!(as_adsp(n, |f| C55xBus::write(f, w, v, AT)).is_ok(), "word 0x{w:06X}");
}

/// Whether the A-DSP's vector 6 is asserted.
fn vector6(n: &TikuNode) -> bool {
    ngfxe_node_tiku::dsp::lines(&n.fab().d, ADSP).any(ngfxe_cpu_c55x::int_line(6).unwrap())
}

/// The transfer task's request for the 44.1 kHz table, port by port as it wrote them on channel 0: the enables, the
/// count, the control (0: into the internal RAM), the internal and external words, then the start. The 390 words land
/// at internal word `0x782C` as the flash holds them, the word after them is left alone, and the end is in `DONE` and
/// at the A-DSP's vector 6, unmasked as the task unmasks it.
#[test]
fn the_44_1_khz_table_comes_in_from_the_flash_window_390_words_and_no_more() {
    assert_eq!(internal_word(INTERNAL_CODED), INTERNAL);
    let mut n = node();
    out(&mut n, ADSP_IMCR5, 0x8000);
    let past = INTERNAL + u32::from(COUNT);
    put(&mut n, past, 0x1234);
    for p in [port::ENABLE_A, port::ENABLE_B] {
        let was = inp(&mut n, p);
        out(&mut n, p, was | 1);
    }
    out(&mut n, Xfer::channel_port(0, reg::COUNT), COUNT);
    out(&mut n, Xfer::channel_port(0, reg::CONTROL), 0);
    out(&mut n, Xfer::channel_port(0, reg::INTERNAL), INTERNAL_CODED);
    out(&mut n, Xfer::channel_port(0, reg::EXTERNAL_HI), (EXTERNAL >> 16) as u16);
    out(&mut n, Xfer::channel_port(0, reg::EXTERNAL_LO), EXTERNAL as u16);
    assert!(!vector6(&n), "nothing ended before the start");
    out(&mut n, Xfer::channel_port(0, reg::CONTROL), START);
    let moved: Vec<u16> = (0..u32::from(COUNT)).map(|i| word(&mut n, INTERNAL + i)).collect();
    let want: Vec<u16> = (0..u32::from(COUNT)).map(pattern).collect();
    assert_eq!(moved, want);
    assert_eq!(word(&mut n, past), 0x1234, "the word after the table");
    let x = &n.fab().d.xfer;
    assert_eq!((x.n_starts, x.n_ends, x.n_words), (1, 1, u64::from(COUNT)));
    assert!(vector6(&n), "the end at vector 6");
    assert_eq!((inp(&mut n, port::DONE), inp(&mut n, port::DONE)), (1, 0));
}
