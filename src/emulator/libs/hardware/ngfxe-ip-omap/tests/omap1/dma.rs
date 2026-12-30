// SPDX-License-Identifier: MPL-2.0

//! The system DMA.

use ngfxe_device_bench::{Bench, NoDevices, round_trip};
use ngfxe_digest::mix::SplitMix64;
use ngfxe_emu_bus::{Backing, Bus, DecodeGeometry, Le, NoObserver, Region, Stores, View, kind};
use ngfxe_emu_core::{
    AccessAttrs, AccessCtx, AddrSpace, ClockDomain, Ctx, MasterId, NetId, Origin, Time, Timed, ViewId, Width,
};
use ngfxe_ip_omap::omap1::dma::{Burst, Dma, ELEMENT_CLOCKS, GCR, LCD, LINES, STRIDE, ccr, event, lcd, reg};

/// The nets of the interrupt lines: 1 to 7.
fn dma(b: &mut Bench) -> Dma {
    let mut d = Dma::new(core::array::from_fn::<_, LINES, _>(|n| Some(NetId(n as u16 + 1))));
    d.clock = ClockDomain::new(1, 1);
    b.drain();
    d
}

/// Channel `n` set to copy `frames` frames of `elements` elements of `2^kind` bytes, with every interrupt on.
#[derive(Clone, Copy)]
struct Copy {
    n: u32,
    kind: u32,
    src: u32,
    dst: u32,
    elements: u32,
    frames: u32,
}

/// `CCR`'s addressing modes: both ends post-incremented.
const INCREMENT: u32 = 1 << 12 | 1 << 14;

impl Copy {
    fn set(self, b: &mut Bench, d: &mut Dma, ccr: u32) {
        let base = self.n * STRIDE;
        for (r, v) in [
            (reg::CSDP, self.kind),
            (reg::CICR, 0x3F),
            (reg::CSSA_L, self.src & 0xFFFF),
            (reg::CSSA_L + 2, self.src >> 16),
            (reg::CSSA_L + 4, self.dst & 0xFFFF),
            (reg::CSSA_L + 6, self.dst >> 16),
            (reg::CSSA_L + 8, self.elements),
            (reg::CSSA_L + 10, self.frames),
        ] {
            b.wr16(d, base + r, v);
        }
        b.wr16(d, base + reg::CCR, ccr);
    }
}

/// A burst's elements, as addresses.
fn elements(mut burst: Burst) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    while burst.count != 0 {
        let (s, d, _) = burst.element();
        out.push((s, d));
        burst.step();
    }
    out
}

/// The next piece moved at `t` without a bus.
fn work(b: &mut Bench, d: &mut Dma) -> Vec<(u32, u32)> {
    let mut burst = d.next_burst().expect("work");
    let all = elements(burst);
    while burst.count != 0 {
        burst.step();
    }
    d.done(&burst, false, Time(b.t), &mut b.cx.fx);
    b.drain();
    all
}

const ONE: Copy = Copy {
    n: 3,
    kind: 1,
    src: 0x1000_0100,
    dst: 0x1000_0800,
    elements: 4,
    frames: 2,
};

#[test]
fn a_channel_without_a_request_runs_through_its_frames() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    ONE.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN));
    assert!(d.has_work());
    assert_eq!(
        work(&mut b, &mut d),
        [(0x100, 0x800), (0x102, 0x802), (0x104, 0x804), (0x106, 0x806)]
            .map(|(s, t)| (0x1000_0000 + s, 0x1000_0000 + t))
    );
    assert!(!d.has_work(), "the piece takes its time");
    assert_eq!(d.next_due(), Time(4 * ELEMENT_CLOCKS));
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert_eq!(
        b.rd16(&mut d, 3 * STRIDE + reg::CSR),
        u32::from(event::HALF | event::FRAME)
    );
    assert_eq!(work(&mut b, &mut d)[0], (0x1000_0108, 0x1000_0808));
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert!(b.fab.is_pending(4), "channel 3's line");
    assert_eq!(
        b.rd16(&mut d, 3 * STRIDE + reg::CSR),
        u32::from(event::HALF | event::FRAME | event::LAST | event::BLOCK)
    );
    assert!(!b.fab.is_pending(4), "a read of the status clears it");
    assert_eq!(
        b.rd16(&mut d, 3 * STRIDE + reg::CCR) & u32::from(ccr::EN),
        0,
        "done, it turns itself off"
    );
    assert!(!d.has_work());
    let mut twin = dma(&mut b);
    round_trip("dma", &mut d, &mut twin);
}

#[test]
fn a_request_moves_an_element_or_with_fs_a_frame() {
    let mut b = Bench::new("omap1");
    for (fs, moved) in [(0, 1), (u32::from(ccr::FS), 4)] {
        let mut d = dma(&mut b);
        ONE.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN) | fs | 17);
        assert!(!d.has_work(), "it waits for its line");
        d.request(16, Time(b.t), &mut b.cx.fx);
        assert!(!d.has_work(), "another line's request");
        d.request(17, Time(b.t), &mut b.cx.fx);
        assert_eq!(b.rd16(&mut d, 3 * STRIDE + reg::CSR), u32::from(event::SYNC));
        assert_eq!(work(&mut b, &mut d).len(), moved);
        // what the piece fed asks before the piece's end: kept; one more is lost
        d.request(17, Time(b.t), &mut b.cx.fx);
        assert_eq!(b.rd16(&mut d, 3 * STRIDE + reg::CSR) & u32::from(event::DROP), 0);
        d.request(17, Time(b.t), &mut b.cx.fx);
        assert_ne!(b.rd16(&mut d, 3 * STRIDE + reg::CSR) & u32::from(event::DROP), 0);
        assert!(!d.has_work(), "the piece takes its time");
        let due = d.next_due().0;
        b.advance(&mut d, due);
        assert_eq!(work(&mut b, &mut d)[0].0, 0x1000_0100 + 2 * moved as u32);
        let due = d.next_due().0;
        b.advance(&mut d, due);
        assert!(!d.has_work(), "one request, one piece");
    }
}

#[test]
fn a_channel_that_is_off_keeps_its_lines_last_request() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    let one = Copy {
        elements: 1,
        frames: 1,
        ..ONE
    };
    // never set to a line, it hears none
    d.request(7, Time(b.t), &mut b.cx.fx);
    one.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN) | 7);
    assert!(!d.has_work());
    d.request(7, Time(b.t), &mut b.cx.fx);
    work(&mut b, &mut d);
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert_eq!(
        b.rd16(&mut d, 3 * STRIDE + reg::CCR) & u32::from(ccr::EN),
        0,
        "the block ended"
    );
    // the port asks for the word after the last
    d.request(7, Time(b.t), &mut b.cx.fx);
    assert!(!d.has_work());
    let mut twin = dma(&mut b);
    round_trip("dma", &mut d, &mut twin);
    // set again without its enable, then enabled: the request is still there, once
    one.set(&mut b, &mut d, INCREMENT | 7);
    one.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN) | 7);
    assert_eq!(work(&mut b, &mut d).len(), 1);
    let due = d.next_due().0;
    b.advance(&mut d, due);
    d.request(7, Time(b.t), &mut b.cx.fx);
    one.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN) | 8);
    assert!(!d.has_work(), "another line, another request");
    // a request that fell with nobody serving it
    d.request(8, Time(b.t), &mut b.cx.fx);
    d.withdraw(7);
    assert!(d.has_work(), "another line's");
    d.withdraw(8);
    assert!(!d.has_work());
}

#[test]
fn an_index_counts_from_the_elements_last_byte_and_the_frames_from_its_last() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    // two frames of two words: an element index of 1 is the next word, a frame index of 5 leaves one out
    let c = Copy {
        n: 1,
        kind: 2,
        src: 0,
        dst: 0x4000,
        elements: 2,
        frames: 2,
    };
    b.wr16(&mut d, STRIDE + reg::CSSA_L + 12, 5);
    b.wr16(&mut d, STRIDE + reg::CEI, 1);
    c.set(&mut b, &mut d, 3 << 12 | 1 << 14 | u32::from(ccr::EN));
    assert_eq!(work(&mut b, &mut d), [(0, 0x4000), (4, 0x4004)]);
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert_eq!(work(&mut b, &mut d), [(12, 0x4008), (16, 0x400C)]);
}

#[test]
fn auto_init_starts_again_at_once_with_repeat_or_waits_for_end_prog() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    let one = Copy { frames: 1, ..ONE };
    let auto = INCREMENT | u32::from(ccr::EN | ccr::AUTO_INIT);
    one.set(&mut b, &mut d, auto);
    work(&mut b, &mut d);
    // the next block's source, taken when the software says so
    b.wr16(&mut d, 3 * STRIDE + reg::CSSA_L, 0x0200);
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert!(!d.has_work());
    b.wr16(&mut d, 3 * STRIDE + reg::CCR, auto | u32::from(ccr::END_PROG));
    assert_eq!(work(&mut b, &mut d)[0].0, 0x1000_0200);
    b.wr16(&mut d, 3 * STRIDE + reg::CCR, auto | u32::from(ccr::REPEAT));
    let due = d.next_due().0;
    b.advance(&mut d, due);
    assert_eq!(work(&mut b, &mut d)[0].0, 0x1000_0200);
}

#[test]
fn channels_that_share_a_line_have_one_status_word_at_either_ones_address() {
    let block = u32::from(event::BLOCK);
    // the channel that ends, the one at whose address the status is read, and how far up its half lies
    for (n, at, up) in [(6, 0, 7), (6, 6, 7), (1, 1, 0), (1, 7, 0), (7, 7, 7), (2, 8, 0)] {
        let mut b = Bench::new("omap1");
        let mut d = dma(&mut b);
        let c = Copy {
            n,
            frames: 1,
            elements: 1,
            ..ONE
        };
        c.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN));
        work(&mut b, &mut d);
        let due = d.next_due().0;
        b.advance(&mut d, due);
        let line = n as u16 % 6 + 1;
        assert!(b.fab.is_pending(line), "{n}");
        let ended = b.rd16(&mut d, at * STRIDE + reg::CSR) & (block | block << 7);
        assert_eq!(ended, block << up, "{n} at {at}");
        assert!(!b.fab.is_pending(line), "{n}");
        let other = if at < 6 { at + 6 } else { at - 6 };
        for at in [at, other] {
            assert_eq!(
                b.rd16(&mut d, at * STRIDE + reg::CSR),
                0,
                "a read of either clears both"
            );
        }
    }
}

/// Pieces that follow each other at once leave the channel as they do one by one, the last still under way.
#[test]
fn pieces_together_move_as_one_by_one() {
    const LINE: u32 = 20;
    /// The source stands, the destination goes up.
    const INTO_MEMORY: u32 = 1 << 14 | LINE;
    let fs = u32::from(ccr::FS);
    let start = |c: Copy, ccr_: u32, told: u16| {
        let mut b = Bench::new("omap1");
        let mut d = dma(&mut b);
        c.set(&mut b, &mut d, ccr_);
        b.wr16(&mut d, c.n * STRIDE + reg::CICR, u32::from(told));
        b.wr16(&mut d, c.n * STRIDE + reg::CCR, ccr_ | u32::from(ccr::EN));
        (b, d)
    };
    let ask = |b: &mut Bench, d: &mut Dma| {
        d.request(LINE as u16, Time(b.t), &mut b.cx.fx);
        b.drain();
        d.next_burst().expect("work")
    };
    let words = Copy {
        kind: 2,
        frames: 9,
        ..ONE
    };
    // one word a request, across the frames' ends; a frame a request; both to the block's end
    for (ccr_, before, requests, pieces) in [
        (INTO_MEMORY, 1, 7, 7),
        (INTO_MEMORY, 3, 128, 33),
        (INTO_MEMORY | fs, 0, 5, 5),
        (INTO_MEMORY | fs, 2, 24, 7),
    ] {
        let ((mut b, mut each), (mut b2, mut all)) =
            (start(words, ccr_, event::BLOCK), start(words, ccr_, event::BLOCK));
        for (b, d) in [(&mut b, &mut each), (&mut b2, &mut all)] {
            for _ in 0..before {
                ask(b, d);
                work(b, d);
                let due = d.next_due().0;
                b.advance(d, due);
            }
        }
        for k in 0..pieces {
            ask(&mut b, &mut each);
            work(&mut b, &mut each);
            if k + 1 < pieces {
                let due = each.next_due().0;
                b.advance(&mut each, due);
            }
        }
        // the last of them moves at the same time
        b2.t = b.t;
        let mut burst = ask(&mut b2, &mut all);
        assert_eq!(all.pieces(&burst, requests), pieces);
        all.moved(&mut burst, pieces - 1);
        while burst.count != 0 {
            burst.step();
        }
        all.done(&burst, false, Time(b2.t), &mut b2.cx.fx);
        b2.drain();
        assert_eq!(each, all, "{ccr_:#x}, {pieces} pieces");
        let due = each.next_due().0;
        b.advance(&mut each, due);
        b2.advance(&mut all, due);
        assert_eq!(each, all, "{ccr_:#x}, {pieces} pieces ended");
        assert_eq!(b.fab.is_pending(4), b2.fab.is_pending(4));
    }
    // each of these moves its pieces one by one
    for (ccr_, told) in [
        (INTO_MEMORY, event::HALF),
        (INTO_MEMORY, event::FRAME),
        (INTO_MEMORY, event::LAST),
        (INCREMENT | LINE, 0),
        (LINE, 0),
    ] {
        let (mut b, mut d) = start(words, ccr_, told);
        let burst = ask(&mut b, &mut d);
        assert_eq!(d.pieces(&burst, 7), 1, "{ccr_:#x}, {told:#x}");
    }
    let (mut b, mut d) = start(words, INTO_MEMORY, 0);
    b.wr16(&mut d, 5 * STRIDE + reg::CCR, INTO_MEMORY);
    let burst = ask(&mut b, &mut d);
    assert_eq!(d.pieces(&burst, 7), 1, "another channel keeps the request too");
}

#[test]
fn channels_take_turns() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    for n in [2, 5] {
        Copy { n, ..ONE }.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN));
    }
    let mut order = Vec::new();
    while d.has_work() || d.next_due() != Time::NEVER {
        while let Some(burst) = d.next_burst() {
            order.push(burst.channel);
            work(&mut b, &mut d);
        }
        let due = d.next_due().0;
        b.advance(&mut d, due);
    }
    assert_eq!(order, [2, 5, 2, 5]);
}

#[test]
fn the_lcds_channel_holds_the_frames_and_interrupts_at_their_ends() {
    let mut b = Bench::new("omap1");
    let mut d = dma(&mut b);
    for (k, v) in [0x0000, 0x1000, 0x3E7E, 0x1002, 0x0000, 0x1004, 0x3E7E, 0x1006]
        .into_iter()
        .enumerate()
    {
        b.wr16(&mut d, LCD + 2 + 2 * k as u32, v);
    }
    assert_eq!(d.lcd_frame(0), (0x1000_0000, 0x1002_3E7E));
    assert_eq!(d.lcd_frame(1), (0x1004_0000, 0x1006_3E7E));
    assert!(!d.lcd_dual());
    b.wr16(&mut d, LCD, u32::from(lcd::FRAME_MODE | lcd::FRAME_IT_IE));
    assert!(d.lcd_dual());
    d.lcd_frame_end(1, &mut b.cx.fx);
    b.drain();
    assert!(b.fab.is_pending(7));
    assert_ne!(b.rd16(&mut d, LCD) & u32::from(lcd::FRAME_2), 0);
    assert!(!b.fab.is_pending(7));
    assert_eq!(b.rd16(&mut d, GCR), 1 << 3);
}

/// Where the test's memory is.
const RAM: u32 = 0x1000_0000;

#[test]
fn a_burst_moves_its_elements_through_the_bus() {
    let mut stores = Stores::new();
    let store = stores.add("ram", vec![0u8; 0x1000].into_boxed_slice());
    let mut view = [View::<Le>::with_geometry(
        ViewId(0),
        AddrSpace::Data,
        DecodeGeometry::new(1, 0x2000_0000).expect("a geometry"),
    )];
    let ram = Region {
        backing: Some(Backing { store, offset: 0 }),
        ..Region::new("ram", RAM, 0x1000, kind::RAM)
    };
    view[0].add(ram, &stores).expect("a region");
    let mut ctx = Ctx::new("omap1-dma");
    let mut bus = Bus {
        views: &mut view,
        view: 0,
        stores: &mut stores,
        devs: &mut NoDevices,
        ctx: &mut ctx,
        obs: &mut NoObserver,
    };
    let ac = AccessCtx {
        master: MasterId(1),
        origin: Origin { pc: 0, lr: 0, mode: 0 },
        attrs: AccessAttrs::DMA,
        time: Time::ZERO,
    };
    for (kind, width) in [(0, Width::W8), (1, Width::W16), (2, Width::W32)] {
        for k in 0..16 {
            bus.write8(&ac, RAM + 0x100 + k, 0x40 + k as u8);
            bus.write8(&ac, RAM + 0x800 + k, 0);
        }
        let mut b = Bench::new("omap1");
        let mut d = dma(&mut b);
        Copy { kind, frames: 1, ..ONE }.set(&mut b, &mut d, INCREMENT | u32::from(ccr::EN));
        let mut burst = d.next_burst().expect("work");
        assert_eq!(burst.element().2, width);
        burst.run(&mut bus, &ac);
        d.done(&burst, false, Time::ZERO, &mut b.cx.fx);
        let bytes = 4 * u32::from(width.bytes());
        for k in 0..16 {
            let want = if k < bytes { 0x40 + k as u8 } else { 0 };
            assert_eq!(bus.read8(&ac, RAM + 0x800 + k), want, "{width:?}, byte {k}");
        }
        assert_eq!(d.n_elements, 4);
    }
}

/// What a program, the blocks and time do to the controller.
#[derive(Clone, Copy, Debug)]
enum Does {
    Writes(u32, u32),
    Reads(u32),
    Asks(u16),
    Withdraws(u16),
    /// The next piece moves, or its second element fails.
    Moves(bool),
    /// Until the next piece's end, or so many ticks.
    Waits(Option<u64>),
    LcdFrameEnds(usize),
}

impl Does {
    /// One of them by chance: transfers of a few elements on the first requests' lines, stopped, changed and started
    /// again whatever they are at.
    fn by(g: &mut SplitMix64) -> Does {
        let mut below = |n: u64| g.next_u64() % n;
        let channel = STRIDE * below(9) as u32;
        let bits = below(1 << 16) as u32;
        match below(16) {
            0..=2 => {
                let on = [u32::from(ccr::EN), u32::from(ccr::EN), 0][below(3) as usize];
                let line = [0, 0, 1, 2][below(4) as usize];
                let how = u32::from(ccr::FS | ccr::AUTO_INIT | ccr::REPEAT | ccr::END_PROG);
                Does::Writes(channel + reg::CCR, INCREMENT | bits & how | line | on)
            }
            3 => Does::Writes(channel + reg::CICR, bits & 0x3F),
            4 => Does::Writes(channel + reg::CSSA_L + 8, bits & 3),
            5 => Does::Writes(channel + reg::CSSA_L + 10, bits & 3),
            6 => Does::Reads(channel + reg::CSR),
            7 => Does::Asks(1 + (bits & 1) as u16),
            8 => Does::Withdraws(1 + (bits & 1) as u16),
            9..=11 => Does::Moves(bits & 0xF == 0),
            12 | 13 => Does::Waits(None),
            14 => Does::Waits(Some(below(20))),
            _ if bits & 3 == 0 => Does::LcdFrameEnds(below(2) as usize),
            _ if bits & 3 == 1 => Does::Reads(LCD),
            _ => Does::Writes(LCD, bits & 0x47),
        }
    }

    fn to(self, b: &mut Bench, d: &mut Dma) -> Option<usize> {
        match self {
            Does::Writes(off, v) => b.wr16(d, off, v),
            Does::Reads(off) => {
                let _ = b.rd16(d, off);
            }
            Does::Asks(line) => d.request(line, Time(b.t), &mut b.cx.fx),
            Does::Withdraws(line) => d.withdraw(line),
            Does::Moves(fails) => {
                let mut burst = d.next_burst()?;
                while burst.count > u16::from(fails) {
                    burst.step();
                }
                d.done(&burst, fails, Time(b.t), &mut b.cx.fx);
                b.drain();
                return Some(burst.channel);
            }
            Does::Waits(ticks) => {
                let until = ticks.map_or(d.next_due(), |n| Time(b.t + n));
                if until != Time::NEVER {
                    b.advance(d, until.0);
                }
            }
            Does::LcdFrameEnds(n) => d.lcd_frame_end(n, &mut b.cx.fx),
        }
        b.drain();
        None
    }
}

/// The controller keeps in mind which channels are on and under way, and looks at those alone. One that a load leaves
/// nothing in mind before each step does the same, and the interrupts are the ones the channels' status asks for.
#[test]
fn what_it_keeps_in_mind_of_its_channels_is_what_they_are() {
    let mut g = SplitMix64(7);
    let (mut b, mut b2) = (Bench::new("omap1"), Bench::new("omap1"));
    let (mut d, mut anew) = (dma(&mut b), dma(&mut b2));
    let mut moved = [0; 9];
    for step in 0..40_000 {
        round_trip("dma", &mut d, &mut anew);
        let does = Does::by(&mut g);
        let went = does.to(&mut b, &mut d);
        assert_eq!(went, does.to(&mut b2, &mut anew), "step {step}: {does:?}");
        assert_eq!(d, anew, "step {step}: {does:?}");
        assert_eq!(
            (d.next_due(), d.has_work()),
            (anew.next_due(), anew.has_work()),
            "step {step}: {does:?}"
        );
        for line in 0..LINES {
            let asks = if line == 6 {
                d.lcd_ctrl & lcd::FRAME_IT_IE != 0 && d.lcd_ctrl & (lcd::FRAME_1 | lcd::FRAME_2) != 0
            } else {
                (line..9).step_by(6).any(|n| d.ch[n].csr & !event::SYNC != 0)
            };
            assert_eq!(
                b.fab.is_pending(line as u16 + 1),
                asks,
                "step {step}: {does:?}, line {line}"
            );
        }
        assert_eq!(b.fab.pending, b2.fab.pending);
        if let Some(n) = went {
            moved[n] += 1;
        }
    }
    assert!(moved.iter().all(|n| *n > 100), "{moved:?}");
}
