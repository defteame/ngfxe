// SPDX-License-Identifier: MPL-2.0

//! The MFI's receive side in LLE mode (`ngfxe_ip_upp::mfi`): the window the CTSI opens and closes, a block every 16
//! samples at 2 samples a symbol, the request to the Lead3's vector 2 and its acknowledgement by the DSP's `MFIRXSR`
//! read, the words in the order the DSP's code takes them (I then Q), a late DSP, an empty FIFO, the MCU's side, the
//! UPP's reset, the first sample's lead and the section.

mod support;

use ngfxe_device_bench::round_trip;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ResetKind, Width};
use ngfxe_ip_upp::fixture::wiring::DSP;
use ngfxe_ip_upp::mfi::{self, BLOCK_SAMPLES, BLOCK_WORDS, FIFO_WORDS, Mfi, MfiRx};
use support::bench;

/// The UPP's clocks: the 26 MHz machine tick, the CTSI's 13 MHz system clock.
const MACHINE_HZ: u64 = 26_000_000;
const SYS_HZ: u64 = 13_000_000;

/// A block whose sample `k` is `(base + 2k, base + 2k + 1)`: every word distinct.
fn block(base: i16) -> [(i16, i16); BLOCK_SAMPLES] {
    core::array::from_fn(|k| (base + 2 * k as i16, base + 2 * k as i16 + 1))
}

fn rx() -> MfiRx {
    MfiRx::new(MACHINE_HZ, SYS_HZ)
}

#[test]
fn a_sample_is_24_system_clocks_and_a_block_16_samples() {
    let r = rx();
    // 2 samples a symbol: 13 MHz / 24 = 541.667 kHz, 48 ticks of the 26 MHz step clock; a block 768 ticks (29.5 µs)
    assert_eq!((r.period, r.block_ticks()), (48, 768));
    assert_eq!(
        MfiRx::new(SYS_HZ, SYS_HZ).period,
        24,
        "a machine ticking at the system clock"
    );
    assert_eq!((BLOCK_WORDS, FIFO_WORDS), (32, 64));
    assert_eq!(Mfi::new(DSP).rx.period, 48, "the UPP's clocks by default");
}

#[test]
fn the_window_opens_at_a_strobe_while_enabled_and_closes_with_the_bit() {
    let mut r = rx();
    // a lead of one period: the first sample one period after the strobe
    r.lead = 1;
    // a strobe while the bit is clear opens nothing
    r.follow(100, false, 1);
    assert!(!r.open);
    assert_eq!(r.due(), u64::MAX);
    // the bit set: nothing until the next strobe
    r.follow(200, true, 1);
    assert!(!r.open);
    assert_eq!(r.blocks_due(10_000), 0);
    // the strobe while enabled opens the window at its tick; the first block completes 16 samples on
    r.follow(1_000, true, 2);
    assert!(r.open);
    assert_eq!((r.start, r.windows, r.due()), (1_000, 1, 1_768));
    assert_eq!(r.blocks_due(1_767), 0);
    assert_eq!(r.blocks_due(1_768), 1);
    assert_eq!(r.blocks_due(1_000 + 3 * 768 + 5), 3);
    // a strobe while it runs changes nothing (the FCCH search's window spans frames)
    r.push(&block(0));
    r.follow(1_900, true, 3);
    assert_eq!((r.start, r.windows, r.blocks), (1_000, 1, 1));
    assert_eq!(r.due(), 1_000 + 2 * 768);
    // the bit's fall closes it: no block, no due
    r.follow(2_000, false, 3);
    assert!(!r.open);
    assert_eq!((r.due(), r.blocks_due(1_000_000)), (u64::MAX, 0));
    // a new window starts afresh: the FIFO emptied, its blocks counted from its own start
    r.follow(3_000, true, 3);
    assert!(!r.open, "no strobe since the bit rose");
    r.follow(3_100, true, 4);
    assert_eq!(
        (r.open, r.start, r.blocks, r.ring.count(), r.windows),
        (true, 3_100, 0, 0, 2)
    );
}

#[test]
fn a_block_raises_the_request_and_the_dsps_first_read_takes_it() {
    let mut r = rx();
    r.follow(0, true, 1);
    r.push(&block(100));
    assert!(r.req);
    assert_eq!((r.ring.count(), r.n_requests), (32, 1));
    // I then Q, in the samples' order
    let first = r.read();
    assert!(!r.req, "the first read acknowledges the block");
    let mut words = vec![first];
    for _ in 1..BLOCK_WORDS {
        words.push(r.read());
    }
    let want: Vec<u16> = (0..32).map(|k| (100 + k) as u16).collect();
    assert_eq!(words, want);
    assert_eq!((r.ring.count(), r.n_read, r.n_underrun), (0, 32, 0));
}

#[test]
fn a_late_dsp_merges_requests_and_the_fifo_keeps_the_newest() {
    let mut r = rx();
    r.follow(0, true, 1);
    r.push(&block(0));
    r.push(&block(1_000));
    assert_eq!(
        (r.ring.count(), r.n_requests, r.n_merged),
        (64, 1, 1),
        "one request for both blocks"
    );
    // a third block into a full FIFO pushes out the oldest 32 words
    r.push(&block(2_000));
    assert_eq!((r.ring.count(), r.n_overrun), (64, 32));
    assert_eq!(r.read(), 1_000, "the oldest block left is the second");
}

#[test]
fn an_empty_fifo_reads_zero() {
    let mut r = rx();
    assert_eq!(r.read(), 0);
    assert_eq!((r.n_underrun, r.n_read), (1, 0));
}

#[test]
fn the_dsp_reads_the_fifo_through_mfirxsr_and_the_mcu_does_not() {
    let mut f = bench("lle");
    let mut m = Mfi::new(DSP);
    m.rx.follow(0, true, 1);
    m.rx.push(&block(7));
    assert!(m.rx_request());
    // the peek shows the oldest word and takes nothing
    assert_eq!(Device::peek(&m, mfi::RXSR, Width::W16), Some(7));
    // the MCU never reaches the block: its read is the latch's, the FIFO untouched
    f.as_mcu();
    assert_eq!(f.rd16(&mut m, mfi::RXSR), 0);
    assert!(m.rx_request() && m.rx.ring.count() == 32);
    // the DSP's reads take the words in order and the first acknowledges the request
    f.as_dsp(DSP);
    assert_eq!(f.rd16(&mut m, mfi::RXSR), 7);
    assert!(!m.rx_request());
    assert_eq!(f.rd16(&mut m, mfi::RXSR), 8);
    assert_eq!(
        m.latches.counts("MFIRXSR"),
        Some([1, 2, 0, 0]),
        "the latch counts both sides' reads"
    );
}

#[test]
fn the_upp_reset_closes_the_window_and_empties_the_fifo() {
    let mut f = bench("lle");
    let mut m = Mfi::new(DSP);
    m.rx.follow(0, true, 1);
    m.rx.push(&block(0));
    Device::reset(&mut m, ResetKind::PowerOn, &mut f.cx);
    assert!(!m.rx.open && !m.rx_request());
    assert_eq!((m.rx.ring.count(), m.rx.n_blocks), (0, 1), "the counts stay");
}

#[test]
fn the_receive_side_round_trips_and_refuses_another_rate() {
    let (mut a, mut b) = (rx(), rx());
    a.follow(500, true, 3);
    a.push(&block(-5));
    let _ = a.read();
    let bytes = round_trip(mfi::RX_SECTION.name, &mut a, &mut b);
    // the sample period is a build fact: a receive side on other clocks refuses the section
    let mut c = MfiRx::new(SYS_HZ, SYS_HZ);
    assert!(ngfxe_emu_state::load(mfi::RX_SECTION.name, &mut c, &bytes).is_err());
}

/// The first sample's lead (`MfiRx::lead`): sample `n` at `start + (n + lead)` sample periods, a block complete at its
/// last sample. With the lead of eight periods ([`mfi::FIRST_SAMPLE`]) the first block completes at 23 periods, the
/// next at 39; with one, at 16.
#[test]
fn the_first_samples_lead_moves_every_sample_and_block() {
    let mut r = rx();
    assert_eq!((r.lead, mfi::FIRST_SAMPLE), (8, 8));
    r.follow(1_000, true, 1);
    assert_eq!((r.sample_at(0), r.sample_at(15), r.due()), (1_384, 2_104, 2_104));
    assert_eq!(r.blocks_due(2_103), 0);
    assert_eq!(r.blocks_due(2_104), 1);
    assert_eq!(r.blocks_due(1_000 + 39 * 48), 2);
    r.push(&block(0));
    assert_eq!(r.due(), 1_000 + 39 * 48);
    let mut one = rx();
    one.lead = 1;
    one.follow(1_000, true, 1);
    assert_eq!((one.sample_at(0), one.sample_at(15), one.due()), (1_048, 1_768, 1_768));
    assert_eq!(one.blocks_due(1_767), 0);
    assert_eq!(one.blocks_due(1_768), 1);
}
