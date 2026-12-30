// SPDX-License-Identifier: MPL-2.0

//! The DSP's DMA.

use std::ops::Range;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_digest::mix::SplitMix64;
use ngfxe_emu_core::{ClockDomain, Ctx, NetId, ResetKind, Time, Timed, Width};
use ngfxe_ip_omap::omap1::dma::{ccr, event};
use ngfxe_ip_omap::omap1::dsp::dma::{
    CHANNELS, DINDXMD, DspDma, DspDmaNets, GCR, GCR_RESET, GSCR, PRIO, Port, STRIDE, reg,
};

/// The bus error's net; the channels' are 1 to 6.
const BUS_ERROR: u16 = 7;
/// Both ends post-incremented.
const INCREMENT: u16 = 1 << 12 | 1 << 14;
/// The channel most tests use, and its net.
const N: usize = 2;
const NET: u16 = 3;

fn dma() -> DspDma {
    DspDma::new(DspDmaNets {
        channels: core::array::from_fn::<_, CHANNELS, _>(|n| Some(NetId(n as u16 + 1))),
        bus_error: Some(NetId(BUS_ERROR)),
    })
}

/// The offset of register `r` of channel `n`: two bytes a word.
const fn at(n: usize, r: usize) -> u32 {
    2 * (n as u32 * STRIDE + r as u32)
}

/// A copy of `frames` frames of `elements` elements, from the single-access RAM to the dual-access one.
#[derive(Clone, Copy)]
struct Copy {
    n: usize,
    kind: u16,
    src: u32,
    dst: u32,
    elements: u16,
    frames: u16,
}

impl Copy {
    fn set(self, b: &mut Bench, d: &mut DspDma, ccr: u16) {
        for (r, v) in [
            (reg::CSDP, 1 << 9 | self.kind),
            (reg::CICR, 0x3F),
            (reg::CSSA, self.src as u16),
            (reg::CSSA + 1, (self.src >> 16) as u16),
            (reg::CDSA, self.dst as u16),
            (reg::CDSA + 1, (self.dst >> 16) as u16),
            (reg::CEN, self.elements),
            (reg::CFN, self.frames),
            (reg::CCR, ccr),
        ] {
            b.wr16(d, at(self.n, r), u32::from(v));
        }
    }
}

const ONE: Copy = Copy {
    n: N,
    kind: 1,
    src: 0x1_2000,
    dst: 0x0800,
    elements: 4,
    frames: 2,
};

/// The next piece moved at the bench's time without a bus: its channel and its elements' addresses.
fn work(b: &mut Bench, d: &mut DspDma) -> (usize, Vec<(u32, u32)>) {
    let mut burst = d.next_burst(false).expect("work");
    let mut out = Vec::new();
    while burst.count != 0 {
        let e = burst.element();
        out.push((e.from.at, e.to.at));
        burst.step();
    }
    let clock = ClockDomain::new(1, 1).expect("a clock");
    d.done(&burst, false, Time(b.t), clock, &mut b.cx.fx);
    b.drain();
    (burst.channel, out)
}

/// The piece under way ended.
fn end(b: &mut Bench, d: &mut DspDma) {
    let due = d.next_due();
    assert_ne!(due, Time::NEVER, "a piece ends");
    b.advance(d, due.0);
}

fn ask(b: &mut Bench, d: &mut DspDma, line: u16) {
    d.request(line, Time(b.t), &mut b.cx.fx);
    b.drain();
}

fn status(b: &mut Bench, d: &mut DspDma) -> u16 {
    b.rd16(d, at(N, reg::CSR)) as u16
}

fn control(b: &mut Bench, d: &mut DspDma) -> u16 {
    b.rd16(d, at(N, reg::CCR)) as u16
}

#[test]
fn a_channel_without_an_event_runs_through_its_frames() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN);
    let e = d.next_burst(false).expect("work").element();
    assert_eq!(
        (e.from.port, e.to.port, e.width),
        (Port::Saram, Port::Daram, Width::W16)
    );
    assert_eq!(
        work(&mut b, &mut d),
        (
            N,
            vec![
                (0x1_2000, 0x800),
                (0x1_2002, 0x802),
                (0x1_2004, 0x804),
                (0x1_2006, 0x806)
            ]
        )
    );
    assert!(d.next_burst(false).is_none(), "the piece takes its time");
    // a clock at each of the two memories
    assert_eq!(d.next_due(), Time(4 * 2));
    end(&mut b, &mut d);
    assert_eq!(b.fab.raises(NET), 1, "the frame and its half, one edge");
    assert_eq!(status(&mut b, &mut d), event::HALF | event::FRAME);
    assert_eq!(status(&mut b, &mut d), 0, "a read clears it");
    assert_eq!(work(&mut b, &mut d).1[0], (0x1_2008, 0x808));
    assert_eq!(b.fab.raises(NET), 2, "the last frame starts");
    end(&mut b, &mut d);
    assert_eq!(b.fab.raises(NET), 3);
    assert_eq!(
        status(&mut b, &mut d),
        event::HALF | event::FRAME | event::LAST | event::BLOCK
    );
    assert_eq!(control(&mut b, &mut d) & ccr::EN, 0, "done, it turns itself off");
    assert!(d.next_burst(false).is_none());
    assert_eq!(d.next_due(), Time::NEVER);
    assert_eq!((d.n_elements, d.n_blocks), (8, 1));
    round_trip("dsp-dma", &mut d, &mut dma());
}

/// Elements one behind the other at both ends pass together as they do one by one, however many of them go.
#[test]
fn elements_in_a_row_pass_as_they_do_one_by_one() {
    let mut rows = 0;
    // each end's way of stepping, with an index that leads to the next element, stays, skips one or goes back
    for ways in 0..16 {
        for (from, to) in [(1, 1), (1, 3), (3, 1), (0xFFFF, 1), (1, 0xFFFE)] {
            for kind in 0..3 {
                let (mut b, mut d) = (Bench::new("dsp"), dma());
                b.wr16(&mut d, 2 * GSCR, u32::from(DINDXMD));
                for (r, v) in [(reg::CSEI, from), (reg::CSFI, 9), (reg::CDEI, to), (reg::CDFI, 5)] {
                    b.wr16(&mut d, at(N, r), v);
                }
                for elements in [1, 2, 3, 8] {
                    let mut d = d.clone();
                    Copy { kind, elements, ..ONE }.set(&mut b, &mut d, ways << 12 | ccr::EN);
                    let whole = d.next_burst(false).expect("work");
                    let (row, first) = (whole.row(), whole.element());
                    rows += u32::from(row > 1);
                    assert!(row == 1 || row == elements, "{row} of {elements}");
                    let mut one = whole;
                    for n in 1..=row {
                        let (e, by) = (one.element(), u32::from(n - 1) * u32::from(first.width.bytes()));
                        assert_eq!((e.from.at, e.to.at), (first.from.at + by, first.to.at + by));
                        one.step();
                        let mut together = whole;
                        together.pass(n);
                        assert_eq!(together, one, "{n} of {row}");
                    }
                }
            }
        }
    }
    assert!(rows > 100, "{rows}");
}

#[test]
fn an_event_moves_an_element_or_with_fs_a_frame() {
    for (fs, moved) in [(0, 1), (ccr::FS, 4)] {
        let (mut b, mut d) = (Bench::new("dsp"), dma());
        ONE.set(&mut b, &mut d, INCREMENT | ccr::EN | fs | 8);
        assert!(d.next_burst(false).is_none(), "it waits for its event");
        ask(&mut b, &mut d, 9);
        assert!(d.next_burst(false).is_none(), "another line's");
        ask(&mut b, &mut d, 8);
        assert_eq!(status(&mut b, &mut d), event::SYNC);
        assert_eq!(work(&mut b, &mut d).1.len(), moved);
        assert_eq!(status(&mut b, &mut d), 0);
        // the next event may come while the piece takes its time
        ask(&mut b, &mut d, 8);
        assert!(d.next_burst(false).is_none());
        end(&mut b, &mut d);
        let next = 0x1_2000 + 2 * moved as u32;
        assert_eq!(work(&mut b, &mut d).1[0].0, next);
        assert_eq!(control(&mut b, &mut d) & ccr::EN, ccr::EN);
    }
}

#[test]
fn an_event_ends_no_other_channels_piece() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN);
    let asked = Copy {
        n: 4,
        src: 0x1_3000,
        dst: 0x1000,
        ..ONE
    };
    asked.set(&mut b, &mut d, INCREMENT | 2 | ccr::EN);
    assert_eq!(work(&mut b, &mut d).0, N);
    let ends = d.next_due();
    // a peripheral is ahead of the DSP, whose DMA it asks
    d.request(2, Time(ends.0 + 5), &mut b.cx.fx);
    b.drain();
    assert_eq!(work(&mut b, &mut d).0, 4);
    assert!(d.next_burst(false).is_none(), "the first piece takes its time");
    b.advance(&mut d, ends.0);
    assert_eq!(work(&mut b, &mut d).0, N);
}

#[test]
fn an_event_before_the_last_one_was_served_turns_the_channel_off() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN | 8);
    ask(&mut b, &mut d, 8);
    ask(&mut b, &mut d, 8);
    assert_eq!(control(&mut b, &mut d) & ccr::EN, 0);
    assert!(d.next_burst(false).is_none());
    assert_eq!(b.fab.raises(NET), 1);
    assert_eq!(status(&mut b, &mut d), event::DROP);
    assert_eq!(d.n_drops, 1);
}

#[test]
fn a_channel_that_is_off_keeps_its_event() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    ONE.set(&mut b, &mut d, INCREMENT | 8);
    ask(&mut b, &mut d, 8);
    ask(&mut b, &mut d, 8);
    assert!(d.next_burst(false).is_none());
    round_trip("dsp-dma", &mut d, &mut dma());
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN | 8);
    assert_eq!(work(&mut b, &mut d).1.len(), 1, "served at once, and once");
    assert_eq!(d.next_due(), Time::NEVER, "nothing shows at the element's end");
    b.advance(&mut d, 100);
    assert!(d.next_burst(false).is_none());
}

#[test]
fn an_element_whose_end_tells_nothing_is_no_due() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    let one = Copy { frames: 1, ..ONE };
    one.set(&mut b, &mut d, INCREMENT | ccr::EN | 8);
    // the software wants the block's end alone
    b.wr16(&mut d, at(N, reg::CICR), u32::from(event::BLOCK));
    for n in 1..=4 {
        ask(&mut b, &mut d, 8);
        work(&mut b, &mut d);
        assert_eq!(d.next_due() != Time::NEVER, n == 4, "element {n}");
        let t = b.t + 100;
        b.advance(&mut d, t);
    }
    assert_eq!(b.fab.raises(NET), 1);
    assert_eq!(status(&mut b, &mut d), event::BLOCK);
}

#[test]
fn the_destination_has_indexes_of_its_own_where_the_software_says_so() {
    for (apart, second, third) in [(0, 0x804, 0x80C), (DINDXMD, 0x806, 0x806)] {
        let (mut b, mut d) = (Bench::new("dsp"), dma());
        b.wr16(&mut d, 2 * GSCR, u32::from(apart));
        // two frames of two: an index counts from the element's last byte
        for (r, v) in [(reg::CSEI, 3), (reg::CSFI, 7), (reg::CDEI, 5), (reg::CDFI, 0xFFFF)] {
            b.wr16(&mut d, at(N, r), v);
        }
        let c = Copy { elements: 2, ..ONE };
        c.set(&mut b, &mut d, 3 << 12 | 3 << 14 | ccr::EN);
        assert_eq!(work(&mut b, &mut d).1, [(0x1_2000, 0x800), (0x1_2004, second)]);
        end(&mut b, &mut d);
        assert_eq!(work(&mut b, &mut d).1[0], (0x1_200C, third));
    }
}

/// The channel as the phone's sound program sets it, by the registers' places: left and right lie one after the other
/// in the RAM, and each frame goes to the serial port's two transmit registers.
#[test]
fn a_frame_of_left_and_right_goes_to_the_ports_two_registers() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    b.wr16(&mut d, 2 * GSCR, u32::from(DINDXMD));
    let set = [
        (0x2, 0x0023),
        (0x0, 0x0601),
        (0x4, 0x2740),
        (0x5, 0x0002),
        (0x6, 0x1804),
        (0x7, 0x0001),
        (0x8, 0x0002),
        (0x9, 0x0348),
        (0xA, 0xF971),
        (0xB, 0x068F),
        (0xF, 0xFFFD),
        (0xE, 0x0001),
        (0x1, 0xF3E8),
    ];
    for (r, v) in set {
        b.wr16(&mut d, at(N, r), v);
    }
    for n in 0..3 {
        ask(&mut b, &mut d, 8);
        let left = 0x2_2740 + 2 * n;
        let frame = [(left, 0x1_1804), (left + 2 * 840, 0x1_1806)];
        assert_eq!(work(&mut b, &mut d).1, frame, "frame {n}");
        let t = b.t + 100;
        b.advance(&mut d, t);
    }
}

/// What [`DspDma::untold`] says of the events to come: so many bring nothing, the one after them does, and what they
/// read lies where it says.
#[test]
fn the_events_before_one_that_tells_are_known() {
    const FS: u16 = INCREMENT | ccr::FS;
    const APART: u16 = 3 << 12 | 1 << 14 | ccr::FS;
    for (control, told, elements, frames, events) in [
        (FS, event::BLOCK, 2, 5, 4),
        (FS, event::LAST | event::BLOCK, 2, 5, 4),
        (FS, event::FRAME, 2, 5, 0),
        (APART, event::BLOCK, 2, 5, 4),
        (INCREMENT, event::BLOCK, 4, 3, 11),
        (INCREMENT, event::HALF, 4, 3, 1),
        (INCREMENT, event::FRAME, 4, 3, 3),
        (INCREMENT, event::LAST, 4, 3, 8),
    ] {
        let (mut b, mut d) = (Bench::new("dsp"), dma());
        assert_eq!(d.untold(8, u64::MAX), None, "nobody waits");
        // ten words from an element to the next, and back but for one from a frame to the next
        b.wr16(&mut d, at(N, reg::CSEI), 19);
        b.wr16(&mut d, at(N, reg::CSFI), u32::from(19u16.wrapping_neg()));
        let to_a_port = Copy {
            kind: 1 | 2 << 9,
            elements,
            frames,
            ..ONE
        };
        to_a_port.set(&mut b, &mut d, control | ccr::EN | 8);
        b.wr16(&mut d, at(N, reg::CICR), u32::from(told));
        let first = d.untold(8, u64::MAX).expect("at rest");
        assert_eq!((first.port, first.events), (Port::Saram, events));
        let fewer = d.untold(8, 2).expect("at rest");
        assert_eq!(fewer.events, events.min(2));
        let holds = |all: &[Range<u32>; 2], at: &u32| all.iter().any(|r| r.contains(at));
        for n in 1..=events + 1 {
            let known = d.untold(8, u64::MAX).expect("at rest");
            assert_eq!(known.events, events + 1 - n);
            ask(&mut b, &mut d, 8);
            assert_eq!(d.untold(8, u64::MAX), None, "one is asked for");
            let (_, moved) = work(&mut b, &mut d);
            let t = b.t + 100;
            b.advance(&mut d, t);
            assert_eq!(b.fab.raises(NET) != 0, n > events, "event {n} of {events}");
            if n <= events {
                assert!(
                    moved
                        .iter()
                        .all(|(from, _)| holds(&first.bytes, from) && holds(&known.bytes, from))
                );
                assert!(n > 2 || moved.iter().all(|(from, _)| holds(&fewer.bytes, from)));
            }
        }
    }
}

#[test]
fn auto_init_starts_again_with_repeat_or_waits_for_end_prog() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    let one = Copy { frames: 1, ..ONE };
    let auto = INCREMENT | ccr::EN | ccr::AUTO_INIT;
    one.set(&mut b, &mut d, auto);
    work(&mut b, &mut d);
    // the next block's place, taken when the software says so
    b.wr16(&mut d, at(N, reg::CSSA), 0x3000);
    end(&mut b, &mut d);
    assert!(d.next_burst(false).is_none());
    b.wr16(&mut d, at(N, reg::CCR), u32::from(auto | ccr::END_PROG));
    assert_eq!(control(&mut b, &mut d) & ccr::END_PROG, 0, "the copy clears it");
    assert_eq!(work(&mut b, &mut d).1[0].0, 0x1_3000);
    // said before the end, it goes on at the end
    b.wr16(&mut d, at(N, reg::CSSA), 0x3800);
    b.wr16(&mut d, at(N, reg::CCR), u32::from(auto | ccr::END_PROG));
    end(&mut b, &mut d);
    assert_eq!(work(&mut b, &mut d).1[0].0, 0x1_3800);
    b.wr16(&mut d, at(N, reg::CCR), u32::from(auto | ccr::REPEAT));
    end(&mut b, &mut d);
    assert_eq!(work(&mut b, &mut d).1[0].0, 0x1_3800);
}

#[test]
fn a_block_that_waits_for_end_prog_keeps_an_event() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    let one = Copy {
        frames: 1,
        elements: 1,
        ..ONE
    };
    let auto = INCREMENT | ccr::EN | ccr::AUTO_INIT | 8;
    one.set(&mut b, &mut d, auto);
    ask(&mut b, &mut d, 8);
    work(&mut b, &mut d);
    end(&mut b, &mut d);
    ask(&mut b, &mut d, 8);
    ask(&mut b, &mut d, 8);
    assert!(d.next_burst(false).is_none());
    assert_eq!(control(&mut b, &mut d) & ccr::EN, ccr::EN, "none was dropped");
    b.wr16(&mut d, at(N, reg::CCR), u32::from(auto | ccr::END_PROG));
    assert_eq!(work(&mut b, &mut d).1.len(), 1);
}

#[test]
fn channels_take_turns_and_the_high_ones_go_first() {
    let order = |high: Option<usize>| {
        let (mut b, mut d) = (Bench::new("dsp"), dma());
        for n in [1, 3, 5] {
            let prio = if high == Some(n) { PRIO } else { 0 };
            Copy { n, ..ONE }.set(&mut b, &mut d, INCREMENT | ccr::EN | prio);
        }
        let mut order = Vec::new();
        while d.next_burst(false).is_some() || d.next_due() != Time::NEVER {
            while d.next_burst(false).is_some() {
                order.push(work(&mut b, &mut d).0);
            }
            end(&mut b, &mut d);
        }
        order
    };
    assert_eq!(order(None), [1, 3, 5, 1, 3, 5]);
    assert_eq!(order(Some(5)), [5, 1, 3, 5, 1, 3]);
}

#[test]
fn a_controller_that_rests_wakes_for_the_buffered_serial_ports() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN);
    assert!(d.next_burst(true).is_none());
    assert!(d.next_burst(false).is_some());
    for (line, wakes) in [(1, false), (8, true), (11, true), (12, false)] {
        let mut d = dma();
        ONE.set(&mut b, &mut d, INCREMENT | ccr::EN | line);
        ask(&mut b, &mut d, line);
        assert_eq!(d.next_burst(true).is_some(), wakes, "{line}");
    }
}

#[test]
fn a_time_out_is_the_dsps_bus_error() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    // the interrupt masks are as the reset leaves them: the time-out's and the dropped event's
    ONE.set(&mut b, &mut d, INCREMENT);
    b.wr16(&mut d, at(N, reg::CICR), 3);
    b.wr16(&mut d, at(N, reg::CCR), u32::from(INCREMENT | ccr::EN));
    let mut burst = d.next_burst(false).expect("work");
    burst.step();
    let clock = ClockDomain::new(1, 1).expect("a clock");
    d.done(&burst, true, Time(b.t), clock, &mut b.cx.fx);
    b.drain();
    assert_eq!((b.fab.raises(BUS_ERROR), b.fab.raises(NET)), (1, 0));
    assert_eq!(status(&mut b, &mut d), event::TOUT);
    assert_eq!(control(&mut b, &mut d) & ccr::EN, 0);
    assert_eq!((d.n_elements, d.n_refused), (1, 1));
}

#[test]
fn the_registers_read_as_written_and_a_reset_ends_everything() {
    let (mut b, mut d) = (Bench::new("dsp"), dma());
    assert_eq!(b.rd16(&mut d, 2 * GCR), u32::from(GCR_RESET));
    assert_eq!(
        b.rd16(&mut d, at(5, reg::CICR)),
        u32::from(event::TOUT | event::DROP),
        "the masks out of a reset"
    );
    ONE.set(&mut b, &mut d, INCREMENT | ccr::EN);
    work(&mut b, &mut d);
    assert_eq!(b.rd16(&mut d, at(N, reg::CSAC)), 0x2008, "where it is");
    assert_eq!(b.rd16(&mut d, at(N, reg::CDAC)), 0x0808);
    assert_eq!(b.rd16(&mut d, at(N, reg::CEN)), 4);
    let mut cx = Ctx::new("dsp");
    ngfxe_emu_bus::Device::reset(&mut d, ResetKind::Block, &mut cx);
    assert_eq!(d.next_due(), Time::NEVER);
    assert!(d.next_burst(false).is_none());
    assert_eq!((b.rd16(&mut d, at(N, reg::CEN)), d.n_elements), (0, 4));
}

/// What a program, the peripherals and time do to the controller.
#[derive(Clone, Copy, Debug)]
enum Does {
    Writes(u32, u16),
    Reads(u32),
    Asks(u16),
    /// The next piece moves, while the controller rests or not, or its second element fails.
    Moves {
        rests: bool,
        fails: bool,
    },
    /// Until the next piece's end that shows, or so many ticks.
    Waits(Option<u64>),
}

impl Does {
    /// One of them by chance: transfers of a few elements on two events, one of a serial port, stopped, changed and
    /// started again whatever they are at.
    fn by(g: &mut SplitMix64) -> Does {
        let mut below = |n: u64| g.next_u64() % n;
        let (n, bits) = (below(6) as usize, below(1 << 16) as u16);
        match below(14) {
            0..=2 => {
                let on = [ccr::EN, ccr::EN, 0][below(3) as usize];
                let line = [0, 0, 8, 2][below(4) as usize];
                let how = ccr::FS | ccr::AUTO_INIT | ccr::REPEAT | ccr::END_PROG | PRIO;
                Does::Writes(at(n, reg::CCR), INCREMENT | bits & how | line | on)
            }
            3 => Does::Writes(at(n, reg::CICR), bits & 0x3F),
            4 => Does::Writes(at(n, reg::CEN), bits & 3),
            5 => Does::Writes(at(n, reg::CFN), bits & 3),
            6 => Does::Reads(at(n, reg::CSR)),
            7 => Does::Asks([8, 2][usize::from(bits & 1)]),
            8..=10 => Does::Moves {
                rests: bits & 0x30 == 0,
                fails: bits & 0xF == 0,
            },
            11 | 12 => Does::Waits(None),
            _ => Does::Waits(Some(below(20))),
        }
    }

    fn to(self, b: &mut Bench, d: &mut DspDma) -> Option<usize> {
        match self {
            Does::Writes(off, v) => b.wr16(d, off, u32::from(v)),
            Does::Reads(off) => {
                let _ = b.rd16(d, off);
            }
            Does::Asks(line) => ask(b, d, line),
            Does::Moves { rests, fails } => {
                let mut burst = d.next_burst(rests)?;
                while burst.count > u16::from(fails) {
                    burst.step();
                }
                let clock = ClockDomain::new(1, 1).expect("a clock");
                d.done(&burst, fails, Time(b.t), clock, &mut b.cx.fx);
                b.drain();
                return Some(burst.channel);
            }
            Does::Waits(ticks) => {
                let until = ticks.map_or(d.next_due(), |n| Time(b.t + n));
                if until != Time::NEVER {
                    b.advance(d, until.0);
                }
            }
        }
        None
    }
}

/// The controller keeps in mind which channels are on and under way, and looks at those alone. One that a load leaves
/// nothing in mind before each step does the same.
#[test]
fn what_it_keeps_in_mind_of_its_channels_is_what_they_are() {
    let mut g = SplitMix64(11);
    let (mut b, mut b2) = (Bench::new("dsp"), Bench::new("dsp"));
    let (mut d, mut anew) = (dma(), dma());
    let mut moved = [0; CHANNELS];
    for step in 0..40_000 {
        round_trip("dsp-dma", &mut d, &mut anew);
        let does = Does::by(&mut g);
        let went = does.to(&mut b, &mut d);
        assert_eq!(went, does.to(&mut b2, &mut anew), "step {step}: {does:?}");
        assert_eq!(d, anew, "step {step}: {does:?}");
        assert_eq!(d.next_due(), anew.next_due(), "step {step}: {does:?}");
        for line in [8, 2] {
            assert_eq!(d.untold(line, 9), anew.untold(line, 9), "step {step}: {does:?}");
        }
        if let Some(n) = went {
            moved[n] += 1;
        }
    }
    assert_eq!(b.fab.log.len(), b2.fab.log.len());
    assert!(moved.iter().all(|n| *n > 100), "{moved:?}");
}
