// SPDX-License-Identifier: MPL-2.0

//! The camera interface: a camera's signals on one side, software and a DMA on the other.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{NetId, ResetKind};
use ngfxe_ip_omap::omap1::camera::{
    CAMDATA, CAMEXCLK_EN, CTRLCLOCK, Camera, CameraNets, DATA_TRANSFER, DMA, DPLL_EN, EN_FIFO_FULL, EN_H_DOWN, EN_H_UP,
    EN_NIRQ, EN_V_DOWN, EN_V_UP, FIFO, FIFO_FULL, GPIO, H_DOWN, H_UP, IT_STATUS, LCLK_EN, MCLK_EN, MODE, MODE_RESET,
    ORDERCAMD, PEAK_COUNTER, RAZ_FIFO, STATUS, THRESHOLD, V_DOWN, V_UP,
};

const IRQ: u16 = 1;
/// The DMA's request.
const REQUEST: u16 = 2;
/// The clocks as the 9500's driver sets them (05.22, `0x501099A4`).
const CLOCKS: u32 = LCLK_EN | DPLL_EN | MCLK_EN | CAMEXCLK_EN;
/// The lowest mode bits the driver writes with every picture, reserved ones (`0x50109150`).
const RESERVED: u32 = 2;

/// The interface with its clocks on and `mode` written.
fn camera(b: &mut Bench, mode: u32) -> Camera {
    let mut c = Camera::new(CameraNets {
        irq: Some(NetId(IRQ)),
        dma: Some(NetId(REQUEST)),
    });
    b.wr32(&mut c, CTRLCLOCK, CLOCKS);
    b.wr32(&mut c, MODE, mode);
    c
}

/// The picture's signal, then the line's, or the line's alone.
fn vertical(b: &mut Bench, c: &mut Camera, high: bool) {
    c.vertical(high, &mut b.cx.fx);
    b.drain();
}

fn horizontal(b: &mut Bench, c: &mut Camera, high: bool) {
    c.horizontal(high, &mut b.cx.fx);
    b.drain();
}

fn bytes(b: &mut Bench, c: &mut Camera, data: &[u8]) {
    c.bytes(data, &mut b.cx.fx);
    b.drain();
}

/// A line of `data` in a picture.
fn line(b: &mut Bench, c: &mut Camera, data: &[u8]) {
    horizontal(b, c, true);
    bytes(b, c, data);
    horizontal(b, c, false);
}

#[test]
fn it_starts_as_ti_s_tables_say() {
    let mut b = Bench::new("omap1");
    let mut c = Camera::new(CameraNets::default());
    for (off, v) in [
        (CTRLCLOCK, 0),
        (IT_STATUS, 0),
        (MODE, 0x200),
        (STATUS, 0),
        (CAMDATA, 0),
        (GPIO, 0),
        (PEAK_COUNTER, 0),
    ] {
        assert_eq!(b.rd32(&mut c, off), v, "{off:#X}");
    }
    assert_eq!((c.clock_out(), c.reset_out(), c.taking()), (None, false, false));
    b.wr32(&mut c, MODE, !RAZ_FIFO);
    b.wr32(&mut c, GPIO, !0);
    b.wr32(&mut c, PEAK_COUNTER, !0);
    assert_eq!(b.rd32(&mut c, MODE), 0x7_FFFF & !RAZ_FIFO);
    assert_eq!((b.rd32(&mut c, GPIO), b.rd32(&mut c, PEAK_COUNTER)), (1, 0x7F));
    assert!(c.reset_out());
}

/// Table 4's five rates, each from its own source and only with it.
#[test]
fn the_module_s_clock_is_the_register_s() {
    let mut b = Bench::new("omap1");
    let mut c = Camera::new(CameraNets::default());
    for (code, source, hz) in [
        (0, MCLK_EN, 12_000_000),
        (2, MCLK_EN, 6_000_000),
        (4, DPLL_EN, 9_600_000),
        (5, DPLL_EN, 24_000_000),
        (6, DPLL_EN, 8_000_000),
    ] {
        b.wr32(&mut c, CTRLCLOCK, CAMEXCLK_EN | source | code);
        assert_eq!(c.clock_out(), Some(hz));
        b.wr32(&mut c, CTRLCLOCK, source | code);
        assert_eq!(c.clock_out(), None, "not let out");
        b.wr32(&mut c, CTRLCLOCK, CAMEXCLK_EN | (MCLK_EN ^ DPLL_EN ^ source) | code);
        assert_eq!(c.clock_out(), None, "{code} without its source");
    }
    b.wr32(&mut c, CTRLCLOCK, CLOCKS | 1);
    assert_eq!(c.clock_out(), None, "a rate TI does not name");
}

/// Figures 4 and 5.
#[test]
fn four_bytes_make_a_word_in_either_order() {
    for (order, word) in [(0, 0x1122_3344), (ORDERCAMD, 0x2211_4433)] {
        let mut b = Bench::new("omap1");
        let mut c = camera(&mut b, MODE_RESET | order);
        vertical(&mut b, &mut c, true);
        // a line's bytes in two pieces, and one byte more than its words have
        horizontal(&mut b, &mut c, true);
        bytes(&mut b, &mut c, &[0x11, 0x22, 0x33]);
        assert_eq!(b.rd32(&mut c, STATUS), 3);
        bytes(&mut b, &mut c, &[0x44, 0x55]);
        horizontal(&mut b, &mut c, false);
        assert_eq!(b.rd32(&mut c, STATUS), 1);
        // the next line begins a word of its own
        line(&mut b, &mut c, &[0x11, 0x22, 0x33, 0x44]);
        vertical(&mut b, &mut c, false);
        assert_eq!((c.n_words, b.rd32(&mut c, PEAK_COUNTER)), (2, 2));
        assert_eq!((b.rd32(&mut c, CAMDATA), b.rd32(&mut c, CAMDATA)), (word, word));
        assert_eq!(b.rd32(&mut c, CAMDATA), word, "an empty FIFO gives the last word");
        assert_eq!(b.rd32(&mut c, STATUS), 0);
    }
}

/// A byte counts between both signals' rises and with the line clock on, in a picture whose start was seen.
#[test]
fn a_picture_is_taken_from_its_start_or_not_at_all() {
    let word = [1, 2, 3, 4];
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET);
    line(&mut b, &mut c, &word);
    assert_eq!(c.n_words, 0, "no picture");
    vertical(&mut b, &mut c, true);
    bytes(&mut b, &mut c, &word);
    assert_eq!(c.n_words, 0, "no line");
    b.wr32(&mut c, CTRLCLOCK, CLOCKS & !LCLK_EN);
    line(&mut b, &mut c, &word);
    b.wr32(&mut c, CTRLCLOCK, CLOCKS);
    assert_eq!(c.n_words, 0, "no line clock");
    line(&mut b, &mut c, &word);
    assert_eq!((c.n_words, c.n_pictures), (1, 1));

    // the FIFO emptied in mid-picture: the rest of it is not taken, the next one is
    b.wr32(&mut c, MODE, MODE_RESET | RAZ_FIFO);
    assert!(!c.taking());
    b.wr32(&mut c, MODE, MODE_RESET);
    assert_eq!((b.rd32(&mut c, PEAK_COUNTER), b.rd32(&mut c, IT_STATUS)), (0, 0));
    line(&mut b, &mut c, &word);
    vertical(&mut b, &mut c, false);
    assert_eq!(c.n_words, 1);
    vertical(&mut b, &mut c, true);
    line(&mut b, &mut c, &word);
    assert_eq!((c.n_words, c.n_pictures), (2, 2));

    // a picture that starts while the FIFO is held empty, or without the block's clock
    for (ctrl, mode) in [(CLOCKS, MODE_RESET | RAZ_FIFO), (CLOCKS & !MCLK_EN, MODE_RESET)] {
        vertical(&mut b, &mut c, false);
        b.rd32(&mut c, IT_STATUS);
        b.wr32(&mut c, CTRLCLOCK, ctrl);
        b.wr32(&mut c, MODE, mode);
        vertical(&mut b, &mut c, true);
        assert_eq!(b.rd32(&mut c, IT_STATUS), 0);
        b.wr32(&mut c, CTRLCLOCK, CLOCKS);
        b.wr32(&mut c, MODE, MODE_RESET);
        line(&mut b, &mut c, &word);
        assert_eq!((c.n_words, c.n_pictures), (2, 2));
    }
}

#[test]
fn each_edge_has_its_flag_and_its_enable_and_a_read_clears_both() {
    type Edge = fn(&mut Bench, &mut Camera);
    let edges: [(u32, u32, Edge); 4] = [
        (EN_V_UP, V_UP, |b, c| vertical(b, c, true)),
        (EN_H_UP, H_UP, |b, c| horizontal(b, c, true)),
        (EN_H_DOWN, H_DOWN, |b, c| horizontal(b, c, false)),
        (EN_V_DOWN, V_DOWN, |b, c| vertical(b, c, false)),
    ];
    for (enable, _, _) in edges {
        let mut b = Bench::new("omap1");
        let mut c = camera(&mut b, MODE_RESET | enable);
        for (own, flag, edge) in edges {
            edge(&mut b, &mut c);
            assert_eq!(b.fab.is_pending(IRQ), own == enable, "{enable:#X}, {flag}");
            let told = if own == enable { flag } else { 0 };
            assert_eq!(b.rd32(&mut c, IT_STATUS), told, "{enable:#X}, {flag}");
            assert_eq!((b.fab.is_pending(IRQ), b.rd32(&mut c, IT_STATUS)), (false, 0));
        }
    }
    // a flag that stands asks no more once it is disabled, and again once it is enabled
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET | EN_V_UP);
    vertical(&mut b, &mut c, true);
    assert!(b.fab.is_pending(IRQ));
    b.wr32(&mut c, MODE, MODE_RESET);
    assert!(!b.fab.is_pending(IRQ));
    b.wr32(&mut c, MODE, MODE_RESET | EN_V_UP);
    assert!(b.fab.is_pending(IRQ));
}

/// A picture's end that nobody waited for is not told to one who begins to wait after it: the next end is.
#[test]
fn an_end_before_its_interrupt_is_enabled_is_not_told() {
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET);
    vertical(&mut b, &mut c, true);
    vertical(&mut b, &mut c, false);
    b.wr32(&mut c, MODE, MODE_RESET | EN_V_DOWN);
    assert!(!b.fab.is_pending(IRQ));
    vertical(&mut b, &mut c, true);
    assert!(!b.fab.is_pending(IRQ));
    vertical(&mut b, &mut c, false);
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.rd32(&mut c, IT_STATUS), V_DOWN);
}

#[test]
fn a_full_fifo_says_so_and_loses_what_comes() {
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET | EN_FIFO_FULL);
    vertical(&mut b, &mut c, true);
    horizontal(&mut b, &mut c, true);
    let data: Vec<u8> = (0..4 * (FIFO as u32 + 2)).map(|n| (n / 4) as u8).collect();
    bytes(&mut b, &mut c, &data[..4 * (FIFO - 1)]);
    assert!(!b.fab.is_pending(IRQ));
    bytes(&mut b, &mut c, &data[4 * (FIFO - 1)..]);
    assert!(b.fab.is_pending(IRQ));
    assert_ne!(b.rd32(&mut c, IT_STATUS) & FIFO_FULL, 0);
    assert_eq!((c.n_lost, b.rd32(&mut c, PEAK_COUNTER)), (2, 0x7F));
    for n in 0..FIFO as u32 {
        assert_eq!(b.rd32(&mut c, CAMDATA), n * 0x0101_0101);
    }
    // round the ring's end
    bytes(&mut b, &mut c, &[9; 8]);
    assert_eq!((b.rd32(&mut c, CAMDATA), c.n_words), (0x0909_0909, FIFO as u64 + 4));
}

/// The interrupt of the threshold, and the pieces a board may give then.
#[test]
fn the_threshold_asks_software() {
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, 4 << THRESHOLD | EN_NIRQ);
    assert_eq!(c.at_once(), 4);
    vertical(&mut b, &mut c, true);
    horizontal(&mut b, &mut c, true);
    bytes(&mut b, &mut c, &[0; 12]);
    assert!(!b.fab.is_pending(IRQ));
    bytes(&mut b, &mut c, &[0; 4]);
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.rd32(&mut c, IT_STATUS), DATA_TRANSFER);
    assert_eq!(b.fab.raises(REQUEST), 0, "not the DMA");
    b.wr32(&mut c, MODE, EN_NIRQ);
    assert_eq!(c.at_once(), 1, "a threshold of 0 is 1");
    b.wr32(&mut c, MODE, 4 << THRESHOLD | DMA);
    assert!(c.at_once() > 4 && c.at_once() < FIFO);
}

/// One request a threshold's words: the next comes with the last one's read where as many wait, else with the word that
/// makes them so many.
#[test]
fn the_dma_is_asked_a_threshold_at_a_time() {
    for n in [1u32, 4] {
        let mut b = Bench::new("omap1");
        let mut c = camera(&mut b, n << THRESHOLD | DMA | RESERVED);
        vertical(&mut b, &mut c, true);
        horizontal(&mut b, &mut c, true);
        bytes(&mut b, &mut c, &vec![0; 4 * (3 * n as usize - 1)]);
        assert_eq!(b.fab.raises(REQUEST), 1);
        assert!(!b.fab.is_pending(REQUEST), "a pulse");
        for k in 1..=2 * n {
            b.rd32(&mut c, CAMDATA);
            // the first n are read and as many are there; after the second n there are too few
            assert_eq!(
                b.fab.raises(REQUEST),
                1 + usize::from(k >= n),
                "threshold {n}, word {k}"
            );
        }
        // fewer words than the threshold's are left
        let before = b.fab.raises(REQUEST);
        bytes(&mut b, &mut c, &[0; 4]);
        assert_eq!(b.fab.raises(REQUEST), before + 1);
        // emptied, it forgets the words it asked for
        assert!(!c.fell());
        b.wr32(&mut c, MODE, n << THRESHOLD | DMA | RAZ_FIFO);
        assert!(c.fell() && !c.fell(), "told once");
        b.wr32(&mut c, MODE, n << THRESHOLD | DMA);
        horizontal(&mut b, &mut c, false);
        vertical(&mut b, &mut c, false);
        vertical(&mut b, &mut c, true);
        line(&mut b, &mut c, &vec![0; 4 * n as usize]);
        assert_eq!(b.fab.raises(REQUEST), before + 2);
    }
}

/// The words of several requests read together leave the interface as reads one by one do.
#[test]
fn requests_read_together_are_reads_one_by_one() {
    for n in [1, 4, 30] {
        let mode = MODE_RESET & !(0x7F << THRESHOLD) | n << THRESHOLD | DMA;
        let start = || {
            let mut b = Bench::new("omap1");
            let mut c = camera(&mut b, mode);
            vertical(&mut b, &mut c, true);
            let data: Vec<u8> = (0..4 * 96).map(|k| k as u8).collect();
            line(&mut b, &mut c, &data);
            (b, c)
        };
        let ((mut b, mut each), (mut b2, mut all)) = (start(), start());
        assert_eq!(all.requests(n as u16 + 1), 0, "served with another number of words");
        let requests = all.requests(n as u16);
        assert_eq!(u32::from(requests), 96 / n);
        for served in [requests - 1, 1] {
            let mut words = vec![0; usize::from(served) * n as usize];
            all.read_out(&mut words, &mut b2.cx.fx);
            b2.drain();
            for v in words {
                assert_eq!(b.rd32(&mut each, CAMDATA), v);
            }
            assert_eq!(each, all, "threshold {n}");
        }
        assert_eq!(all.requests(n as u16), 0, "none is left");
        // part of a request's words read by software
        let (mut b, mut c) = start();
        b.rd32(&mut c, CAMDATA);
        assert_eq!(c.requests(n as u16) == 0, n != 1);
    }
}

/// Words that wait when the DMA's mode is turned on ask at once.
#[test]
fn words_that_wait_ask_a_dma_turned_on() {
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET);
    vertical(&mut b, &mut c, true);
    line(&mut b, &mut c, &[0; 8]);
    assert_eq!(b.fab.raises(REQUEST), 0);
    b.wr32(&mut c, MODE, MODE_RESET | DMA);
    assert_eq!(b.fab.raises(REQUEST), 1);
    b.wr32(&mut c, MODE, MODE_RESET);
    b.wr32(&mut c, MODE, MODE_RESET | DMA);
    assert_eq!(b.fab.raises(REQUEST), 2, "the request had fallen");
}

#[test]
fn a_reset_and_a_snapshot_in_a_picture() {
    let mut b = Bench::new("omap1");
    let mut c = camera(&mut b, MODE_RESET | DMA | EN_H_UP);
    b.wr32(&mut c, GPIO, 1);
    vertical(&mut b, &mut c, true);
    horizontal(&mut b, &mut c, true);
    bytes(&mut b, &mut c, &[1, 2, 3, 4, 5, 6]);
    let mut twin = Camera::new(c.nets);
    round_trip("camif", &mut c, &mut twin);
    bytes(&mut b, &mut twin, &[7, 8]);
    assert_eq!(
        (b.rd32(&mut twin, CAMDATA), b.rd32(&mut twin, CAMDATA)),
        (0x0102_0304, 0x0506_0708)
    );
    assert!(b.fab.is_pending(IRQ));
    c.reset(ResetKind::Block, &mut b.cx);
    b.drain();
    assert!(!b.fab.is_pending(IRQ) && !c.reset_out());
    assert_eq!((b.rd32(&mut c, MODE), b.rd32(&mut c, STATUS)), (MODE_RESET, 3));
    // the picture under way is not taken any more
    b.wr32(&mut c, CTRLCLOCK, CLOCKS);
    assert!(c.in_picture() && c.in_line() && !c.taking());
}
