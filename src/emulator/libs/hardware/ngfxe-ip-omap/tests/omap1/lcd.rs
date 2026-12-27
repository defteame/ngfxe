// SPDX-License-Identifier: MPL-2.0

//! The LCD controller.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::lcd::{
    CONTROL, DONE, DONE_MASK, Frames, LCDEN, LCDTFT, LOAD_MASK, Lcd, Line, PL, STATUS, SUBPANEL, TIMING0, TIMING1,
    TIMING2,
};

const IRQ: u16 = 1;
/// `PLM`: data only.
const DATA_ONLY: u32 = 2 << 20;

/// A controller on a clock a tick, set for 640 by 200 pixels at a pixel every 6 clocks, with porches and pulses of 10,
/// 20 and 30 pixels and of 2, 3 and 4 lines.
fn lcd(b: &mut Bench) -> Lcd {
    let mut l = Lcd::new(Some(NetId(IRQ)));
    l.set_clock(ClockDomain::new(1, 1), Time::ZERO, &mut b.cx.fx);
    b.wr32(&mut l, TIMING0, 9 << 24 | 19 << 16 | 29 << 10 | 639);
    b.wr32(&mut l, TIMING1, 2 << 24 | 3 << 16 | 3 << 10 | 199);
    b.wr32(&mut l, TIMING2, 6);
    l
}

/// The frame's clocks: the pixels and the pauses across, the lines and the pauses down.
const FRAME: u64 = (640 + 10 + 20 + 30) * (200 + 2 + 3 + 4) * 6;

#[test]
fn frames_run_from_the_enable_until_the_one_that_ends_after_the_disable() {
    let mut b = Bench::new("omap1");
    let mut l = lcd(&mut b);
    assert_eq!(l.next_due(), Time::NEVER);
    let on = LCDTFT | DONE_MASK | DATA_ONLY | LCDEN;
    b.wr32(&mut l, CONTROL, on);
    let layout = l.layout();
    assert_eq!(
        (layout.width, layout.height, layout.active, layout.palette),
        (640, 200, true, false)
    );
    assert_eq!(l.next_due(), Time(FRAME));
    b.advance(&mut l, FRAME);
    b.advance(&mut l, 2 * FRAME);
    assert_eq!(
        l.take_frames(),
        Frames {
            ended: 2,
            stopped: false
        }
    );
    b.wr32(&mut l, CONTROL, on & !LCDEN);
    assert_eq!(b.rd32(&mut l, STATUS) & DONE, 0, "the frame under way runs on");
    b.advance(&mut l, 3 * FRAME);
    assert_eq!(
        l.take_frames(),
        Frames {
            ended: 1,
            stopped: true
        }
    );
    assert_eq!((b.rd32(&mut l, STATUS) & DONE, l.next_due()), (DONE, Time::NEVER));
    assert!(b.fab.is_pending(IRQ));
    b.wr32(&mut l, CONTROL, on);
    assert!(!b.fab.is_pending(IRQ), "a new enable clears it");
}

#[test]
fn a_palettes_load_sets_pl_until_it_is_cleared() {
    let mut b = Bench::new("omap1");
    let mut l = lcd(&mut b);
    b.wr32(&mut l, CONTROL, LCDTFT | LOAD_MASK | LCDEN);
    assert!(l.layout().palette);
    assert_eq!(b.rd32(&mut l, STATUS), PL);
    assert!(b.fab.is_pending(IRQ));
    b.wr32(&mut l, STATUS, PL);
    assert_eq!(b.rd32(&mut l, STATUS), 0);
    assert!(!b.fab.is_pending(IRQ));
    let mut twin = lcd(&mut b);
    round_trip("lcd", &mut l, &mut twin);
}

#[test]
fn a_subpanel_fills_the_lines_outside_it() {
    let mut b = Bench::new("omap1");
    let mut l = lcd(&mut b);
    assert_eq!(l.shows(150), Line::Memory);
    b.wr32(&mut l, SUBPANEL, 1 << 31 | 99 << 16 | 0x7BEF);
    assert_eq!((l.shows(99), l.shows(100)), (Line::Memory, Line::Fixed(0x7BEF)));
    b.wr32(&mut l, SUBPANEL, 1 << 31 | 1 << 29 | 99 << 16 | 0x7BEF);
    assert_eq!((l.shows(99), l.shows(100)), (Line::Fixed(0x7BEF), Line::Memory));
}
