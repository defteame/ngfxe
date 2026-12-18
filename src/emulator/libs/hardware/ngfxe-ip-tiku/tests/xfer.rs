// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's transfer block's device tests: its ports as the transfer task writes them, a start taken by the node,
//! the end in `DONE` and `DONE` cleared by its read.

use ngfxe_device_bench::Bench;
use ngfxe_emu_state::{load, save};
use ngfxe_ip_tiku::xfer::{
    self, CHANNELS, FIRST_PORT, PORTS, START, TO_EXTERNAL, Transfer, Xfer, internal_word, port, reg,
};

/// Port `p`'s byte in the window.
fn off(p: u16) -> u32 {
    u32::from(p - FIRST_PORT) * 2
}

/// Channel `ch`'s port `r`'s byte.
fn ch_off(ch: usize, r: u16) -> u32 {
    off(Xfer::channel_port(ch, r))
}

/// Channel `ch` set up as the task sets it, then started: `count` words, `control`'s direction, `coded` internal,
/// `external` (`0x1810` + `0x10` a channel).
fn start(b: &mut Bench, d: &mut Xfer, ch: usize, count: u16, control: u16, coded: u16, external: u32) {
    for (p, v) in [(port::ENABLE_A, 1u32 << ch), (port::ENABLE_B, 1 << ch)] {
        let was = b.rd16(d, off(p));
        b.wr16(d, off(p), was | v);
    }
    b.wr16(d, ch_off(ch, reg::COUNT), u32::from(count));
    b.wr16(d, ch_off(ch, reg::CONTROL), u32::from(control));
    b.wr16(d, ch_off(ch, reg::INTERNAL), u32::from(coded));
    b.wr16(d, ch_off(ch, reg::EXTERNAL_HI), external >> 16);
    b.wr16(d, ch_off(ch, reg::EXTERNAL_LO), external & 0xFFFF);
    b.wr16(d, ch_off(ch, reg::CONTROL), u32::from(control | START));
}

/// The window is the A-DSP's ports `0x1800`–`0x184F`, a 16-bit cell each that keeps what is written; the channels'
/// ports are `0x1810` + `0x10` a channel, as the task's table of first ports has them.
#[test]
fn a_cell_a_port_and_four_channels_from_0x1810() {
    let mut b = Bench::new("xfer-ports").strict();
    let mut d = Xfer::new();
    assert_eq!((FIRST_PORT, PORTS, xfer::SIZE, CHANNELS), (0x1800, 0x50, 0xA0, 4));
    assert_eq!(
        (0..CHANNELS)
            .map(|ch| Xfer::channel_port(ch, reg::CONTROL))
            .collect::<Vec<_>>(),
        [0x1810, 0x1820, 0x1830, 0x1840]
    );
    b.wr16(&mut d, off(port::GLOBAL), 3);
    b.wr16(&mut d, off(0x1846), 0xE780);
    assert_eq!(
        (b.rd16(&mut d, off(port::GLOBAL)), b.rd16(&mut d, off(0x1846))),
        (3, 0xE780)
    );
    assert_eq!(d.port(0x1846), 0xE780);
    // past the window: 0, nothing kept
    b.wr16(&mut d, xfer::SIZE, 1);
    assert_eq!(b.rd16(&mut d, xfer::SIZE), 0);
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
}

/// `INTERNAL` codes words `0x8000`–`0xFFFF` as `0x0000`–`0x7FFF` and words `0x4000`–`0x7FFF` as `0x8000`–`0xBFFF`, as the
/// task's conversion does (`0x8000` less, `0xC000` added below 0).
#[test]
fn the_internal_word_is_coded_as_the_task_codes_it() {
    for (word, coded) in [
        (0xB49C_u32, 0x349C_u16),
        (0x8000, 0x0000),
        (0xFFFF, 0x7FFF),
        (0x4000, 0x8000),
        (0x7286, 0xB286),
    ] {
        // the task's own conversion: less 0x8000, and 0xC000 added to a result from -0x4000 to -1
        let task = {
            let a = i64::from(word) - 0x8000;
            if (-0x4000..0).contains(&a) { a + 0xC000 } else { a }
        };
        assert_eq!(task, i64::from(coded), "word 0x{word:04X}");
        assert_eq!(internal_word(coded), word, "coded 0x{coded:04X}");
    }
}

/// A recording's first request, as the task writes it: 866 words from the flash window's `0x74E780` into internal word
/// `0xB49C`. The start is taken once, the transfer reads as written, and the end leaves the start bit clear and the
/// channel's bit in `DONE`.
#[test]
fn a_start_is_taken_once_and_its_end_sets_its_done_bit() {
    let mut b = Bench::new("xfer-start").strict();
    let mut d = Xfer::new();
    start(&mut b, &mut d, 0, 866, 0, 0x349C, 0x0074_E780);
    let t = d.transfer(0);
    assert_eq!(
        t,
        Transfer {
            count: 866,
            internal: 0xB49C,
            external: 0x0074_E780,
            to_external: false
        }
    );
    assert_eq!(t.from_to(), (0x0074_E780, 0xB49C));
    assert_eq!((d.take_started(), d.take_started()), (Some(0), None));
    assert_eq!(d.port(Xfer::channel_port(0, reg::CONTROL)) & START, START);
    d.finished(0, 866);
    assert_eq!(d.port(Xfer::channel_port(0, reg::CONTROL)) & START, 0);
    assert_eq!(d.port(port::DONE), 1);
    assert_eq!((d.n_starts, d.n_ends, d.n_words), (1, 1, 866));
    // out of the internal RAM: the internal word is read first
    start(&mut b, &mut d, 2, 4, TO_EXTERNAL, 0x0010, 0x0060_0000);
    assert_eq!(d.transfer(2).from_to(), (0x8010, 0x0060_0000));
    // a write of CONTROL without the start bit starts nothing
    b.wr16(&mut d, ch_off(1, reg::CONTROL), u32::from(TO_EXTERNAL));
    assert_eq!((d.take_started(), d.take_started()), (Some(2), None));
}

/// `DONE` clears on its read: two channels that end in turn are each read once, so the end handler posts each channel's
/// end once.
#[test]
fn two_channels_ending_in_turn_are_each_read_from_done_once() {
    let mut b = Bench::new("xfer-done").strict();
    let mut d = Xfer::new();
    start(&mut b, &mut d, 0, 8, 0, 0x0000, 0x0069_0008);
    start(&mut b, &mut d, 1, 8, 0, 0x0100, 0x0069_0808);
    assert_eq!(
        (d.take_started(), d.take_started(), d.take_started()),
        (Some(0), Some(1), None)
    );
    // channel 0 ends; the handler reads DONE: channel 0's bit, then nothing
    d.finished(0, 8);
    assert_eq!(b.rd16(&mut d, off(port::DONE)), 0b01);
    assert_eq!(b.rd16(&mut d, off(port::DONE)), 0);
    // channel 1 ends: its bit alone, channel 0's not posted again
    d.finished(1, 8);
    assert_eq!(b.rd16(&mut d, off(port::DONE)), 0b10);
    assert_eq!(b.rd16(&mut d, off(port::DONE)), 0);
    // a peek leaves it
    d.finished(3, 1);
    assert_eq!(
        ngfxe_emu_bus::Device::peek(&d, off(port::DONE), ngfxe_emu_core::Width::W16),
        Some(0b1000)
    );
    assert_eq!(d.port(port::DONE), 0b1000);
}

/// The section round-trips (`xfer`: 80 cells and three counts, the start in hand not state); the reset clears the
/// cells and keeps the counts.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("xfer-section").strict();
    let mut d = Xfer::new();
    start(&mut b, &mut d, 0, 866, 0, 0x349C, 0x0074_E780);
    let bytes = save(xfer::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), usize::from(PORTS) * 2 + 3 * 8);
    let mut back = Xfer::new();
    load(xfer::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back.cell, d.cell);
    assert_eq!(back.n_starts, d.n_starts);
    assert_eq!(back.take_started(), None, "a start in hand is not state");
    back.reset_state();
    assert_eq!((back.port(Xfer::channel_port(0, reg::COUNT)), back.n_starts), (0, 1));
}
