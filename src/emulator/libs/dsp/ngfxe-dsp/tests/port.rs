// SPDX-License-Identifier: MPL-2.0

//! The DSP boundary's port over a codec window ([`WindowPort`]): its interrupt edges. The window's rings and records are
//! `ngfxe-mdi`'s, tested there.

use ngfxe_device_bench::Recorder;
use ngfxe_dsp::{MdiPort, WindowPort};
use ngfxe_emu_core::Effects;
use ngfxe_mdi::{MdiResult, Window, isi};

const MASK: u32 = 0x3FF;

/// A record from the DSP's device with no payload, its objects, tid and id counting up from `seed`.
fn rec(seed: u8) -> Vec<u8> {
    let h = isi::Header {
        rdev: 0x00,
        sdev: isi::DEV_DSP,
        res: 0x00,
        robj: seed,
        sobj: seed + 1,
        tid: seed + 2,
        id: seed + 3,
    };
    isi::record(&h, &[])
}

/// The edges: one `0x406` per record drained, one `0x405` per record posted, only with interrupts on; none on an
/// empty poll or a refused post.
#[test]
fn the_port_raises_one_edge_per_record() {
    let mut ram = [0u8; 0x400];
    let mut w = Window::new(MASK);
    w.reset_cursors(&mut ram);
    w.raise_irqs = true;
    let mut fx = Effects::default();
    let msg = rec(1);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    let mut port = WindowPort {
        win: &mut w,
        ram: &mut ram,
    };
    let mut got = [0u8; 64];
    for _ in 0..3 {
        let _ = port.m2d_take(&mut fx, &mut got);
    }
    for _ in 0..2 {
        assert_eq!(port.d2m_post(&mut fx, &msg), MdiResult::Sent);
    }
    assert_eq!(port.d2m_post(&mut fx, &msg[..3]), MdiResult::Oversize);
    let mut cx = ngfxe_emu_core::Ctx::new("mdi");
    cx.fx = fx;
    let mut fab = Recorder::default();
    cx.drain(&mut fab);
    assert_eq!(fab.raised(), [0x406, 0x406, 0x405, 0x405]);
    assert_eq!(
        cx.fx.counters().n_defer_posted,
        0,
        "raised outside a callback: not deferred"
    );
}

/// Interrupts off: the rings move, nothing is raised.
#[test]
fn the_port_raises_nothing_with_interrupts_off() {
    let mut ram = [0u8; 0x400];
    let mut w = Window::new(MASK);
    w.reset_cursors(&mut ram);
    let mut fx = Effects::default();
    let msg = rec(2);
    assert_eq!(w.m2d_send(&mut ram, &msg), MdiResult::Sent);
    let mut port = WindowPort {
        win: &mut w,
        ram: &mut ram,
    };
    let mut got = [0u8; 64];
    assert_eq!(port.m2d_take(&mut fx, &mut got), (MdiResult::Sent, msg.len()));
    assert_eq!(port.d2m_post(&mut fx, &msg), MdiResult::Sent);
    let mut cx = ngfxe_emu_core::Ctx::new("mdi");
    cx.fx = fx;
    let mut fab = Recorder::default();
    cx.drain(&mut fab);
    assert!(fab.raised().is_empty());
}
