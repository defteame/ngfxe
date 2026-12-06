// SPDX-License-Identifier: MPL-2.0

//! The machine's MDI window (`MdiWin`): its interrupt logic with a context, its report, the `mdi` section's round trip
//! and the two layouts. The rings and the record layer it wraps are the codec's, tested in `ngfxe-mdi`. Level 2: no
//! CPU, no machine.

mod support;

use ngfxe_device_bench::{Cmd, round_trip};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::mdi::{self, MdiConfig, MdiWin};
use ngfxe_mdi::MdiResult;
use ngfxe_mdi::isi;
use support::bench;

const WIN_MASK: u32 = 0x0000_03FF;

fn fresh() -> ([u8; 0x400], MdiWin) {
    let mut win = [0u8; 0x400];
    let w = MdiWin::new(&MdiConfig {
        mask: WIN_MASK,
        ..fixture::wiring::mdi(false)
    });
    w.reset_cursors(&mut win);
    (win, w)
}

/// An ISI record with `len` counted bytes; the payload a byte ramp keyed on `seed`.
fn mk_msg(m: &mut [u8], len: u16, seed: u8) -> usize {
    let total = isi::HDR_BYTES + usize::from(len);
    m[..total].fill(0);
    m[isi::OFF_MEDIA] = isi::MEDIA_DSP;
    m[isi::OFF_SEND_DEV] = isi::DEV_DSP;
    m[isi::OFF_LEN_HI] = (len >> 8) as u8;
    m[isi::OFF_LEN_LO] = len as u8;
    for i in 0..usize::from(len) {
        m[isi::HDR_BYTES + i] = seed.wrapping_add(i as u8);
    }
    total
}

/// `m2d_take`/`d2m_post` with a context and interrupts on: 0x406 per record drained, 0x405 per record posted, nothing
/// on an empty poll or with interrupts off; raised at once (the DSP's tick is outside any callback).
#[test]
fn the_interrupt_logic() {
    let mut f = bench("mdi_win");
    let mut win = [0u8; ngfxe_mdi::STORE_BYTES];
    let mut w = MdiWin::new(&fixture::wiring::mdi(true));
    w.reset_cursors(&mut win);
    let (mut msg, mut got) = ([0u8; 64], [0u8; 64]);
    let n = mk_msg(&mut msg, 4, 0x30);
    assert_eq!(w.m2d_send(&mut win, &msg[..n]), MdiResult::Sent);
    assert_eq!(w.m2d_send(&mut win, &msg[..n]), MdiResult::Sent);
    for _ in 0..3 {
        let _ = w.m2d_take(&mut win, &mut got, Some(&mut f.cx.fx));
    }
    assert_eq!(w.d2m_post(&mut win, &msg[..n], Some(&mut f.cx.fx)), MdiResult::Sent);
    f.cx.drain(&mut f.fab);
    assert_eq!(f.fab.log, [Cmd::Raise(0x406), Cmd::Raise(0x406), Cmd::Raise(0x405)]);
    assert_eq!(f.cx.fx.counters().n_defer_posted, 0, "at once, not deferred");
    // Interrupts off (--no-irq-deliver): the rings move, nothing is raised.
    w.window.raise_irqs = false;
    assert_eq!(w.d2m_post(&mut win, &msg[..n], Some(&mut f.cx.fx)), MdiResult::Sent);
    assert_eq!(w.m2d_send(&mut win, &msg[..n]), MdiResult::Sent);
    assert_eq!(w.m2d_take(&mut win, &mut got, Some(&mut f.cx.fx)).0, MdiResult::Sent);
    f.cx.drain(&mut f.fab);
    assert_eq!(f.fab.log.len(), 3);
    // The report's two lines.
    let mut s = String::new();
    w.report(&win, &mut s).unwrap();
    assert_eq!(
        s,
        "MDI  m2d head=15 tail=15 avail=0 space=249  d2m head=10 tail=0 avail=10\n\
         MDI  sent=3 drained=3 posted=2 taken=0 full-rejects=0 oversize=0\n"
    );
}

/// The `mdi` section: the facts, the switch and the counters, restored into a twin built the same way.
#[test]
fn test_state_roundtrip() {
    let (mut win, mut w) = fresh();
    let (mut msg, mut got) = ([0u8; 64], [0u8; 64]);
    let n = mk_msg(&mut msg, 3, 0x10);
    assert_eq!(w.m2d_send(&mut win, &msg[..n]), MdiResult::Sent);
    assert_eq!(w.d2m_post(&mut win, &msg[..n], None), MdiResult::Sent);
    let _ = w.m2d_take(&mut win, &mut got, None);
    msg[isi::OFF_LEN_HI] = 0x7F;
    assert_eq!(w.m2d_send(&mut win, &msg[..16]), MdiResult::Oversize);
    let (_, mut t) = fresh();
    let bytes = round_trip("mdi", &mut w, &mut t);
    // ten build facts saved as 8-byte facts (the mask, four per ring, the switch), then six u32 counters
    assert_eq!(bytes.len(), 10 * 8 + 6 * 4);
    assert_eq!(
        (
            t.window.counters.m2d_sent,
            t.window.counters.m2d_drained,
            t.window.counters.d2m_posted,
            t.window.counters.oversize_rejects
        ),
        (1, 1, 1, 1)
    );
    // A window with interrupts on refuses a state saved with them off: a build fact.
    let mut on = MdiWin::new(&MdiConfig {
        mask: WIN_MASK,
        ..fixture::wiring::mdi(true)
    });
    assert!(ngfxe_emu_state::load("mdi", &mut on, &bytes).is_err());
}

/// The two layouts' cells: the first is the module's constants, its store and mask the machine's; the later one's
/// rings, cursors, frame counter, window and store as the firmware reads them; a layout that does not close is refused.
#[test]
fn the_layouts_close_where_the_programs_put_their_cells() {
    let first = ngfxe_mdi::Layout::RINGS_250_250;
    let (m, d) = (first.m2d(), first.d2m());
    assert_eq!(
        (m.base, d.base, m.head_addr, d.tail_addr),
        (
            ngfxe_mdi::M2D_BASE,
            ngfxe_mdi::D2M_BASE,
            ngfxe_mdi::M2D_HEAD,
            ngfxe_mdi::D2M_TAIL
        )
    );
    assert_eq!(
        (first.frame, first.api_bytes),
        (ngfxe_mdi::DSP_FN_HI, ngfxe_mdi::API_SIZE)
    );
    assert_eq!(
        (first.store_bytes(), first.mask()),
        (ngfxe_mdi::STORE_BYTES, ngfxe_mdi::MACHINE_MASK)
    );
    assert_eq!(
        MdiWin::new(&fixture::wiring::mdi(false)),
        MdiWin::new(&fixture::wiring::mdi(false).with_layout(first))
    );
    let later = ngfxe_mdi::Layout::RINGS_250_500;
    let (m, d) = (later.m2d(), later.d2m());
    assert_eq!((m.base, m.slots, d.base, d.slots), (0x0500_0000, 250, 0x0500_01F4, 500));
    assert_eq!(
        [m.head_addr, m.tail_addr, d.head_addr, d.tail_addr],
        [0x0500_05DC, 0x0500_05DE, 0x0500_05E0, 0x0500_05E2]
    );
    assert_eq!((later.frame, later.api_bytes), (0x0500_0844, 0x9E4));
    assert_eq!((later.store_bytes(), later.mask()), (0x1000, 0xFFF));
    assert_eq!(mdi::region_of(&later, ngfxe_emu_core::StoreId(0)).size, 0x9E4);
    assert_eq!(ngfxe_mdi::Layout::of(250, 500, 0x5DC, 0x844, 0x9E4), Ok(later));
    assert_eq!(ngfxe_mdi::Layout::of(250, 250, 0x3E8, 0x650, 0x7F0), Ok(first));
    assert!(
        ngfxe_mdi::Layout::of(250, 500, 0x3E8, 0x650, 0x7F0).is_err(),
        "the cursors inside the d2m ring"
    );
    assert!(
        ngfxe_mdi::Layout::of(250, 500, 0x5DC, 0x844, 0x846).is_err(),
        "the frame counter past the window"
    );
    assert!(
        ngfxe_mdi::Layout::of(250, 501, 0x5DE, 0x846, 0x9E6).is_err(),
        "a ring longer than any read"
    );
    assert!(
        ngfxe_mdi::Layout::of(250, 500, 0x5DC, 0x844, 0x1002).is_err(),
        "a window larger than any"
    );
}

/// The later layout's d2m ring: a record posted where 250 would wrap does not (its 500 slots), a record straddling its
/// own wrap round-trips, its head is the cell at `+0x5E0`, and the first layout's d2m head lies inside it.
#[test]
fn the_later_layout_s_d2m_ring_holds_500() {
    let later = ngfxe_mdi::Layout::RINGS_250_500;
    let mut win = vec![0u8; later.store_bytes()];
    let mut w = MdiWin::new(&fixture::wiring::mdi(false).with_layout(later));
    assert_eq!(w.window.mask, 0xFFF);
    w.reset_cursors(&mut win);
    let (mut msg, mut got) = ([0u8; 512], [0u8; 512]);
    let n = mk_msg(&mut msg, 400, 0x41);
    for k in 0..2u16 {
        // twice 203 words: the second ends past 250, inside the ring
        assert_eq!(w.d2m_post(&mut win, &msg[..n], None), MdiResult::Sent);
        assert_eq!(ngfxe_mdi::rd16(&win, w.window.mask, 0x0500_05E0), 203 * (k + 1));
        let (rc, out) = w.d2m_take(&mut win, &mut got);
        assert_eq!((rc, out), (MdiResult::Sent, n));
        assert_eq!(msg[..n], got[..n]);
    }
    // the third straddles the wrap at 500: 406 + 203 = 609
    assert_eq!(w.d2m_post(&mut win, &msg[..n], None), MdiResult::Sent);
    assert_eq!(ngfxe_mdi::rd16(&win, w.window.mask, 0x0500_05E0), 609 - 500);
    let (rc, out) = w.d2m_take(&mut win, &mut got);
    assert_eq!((rc, out), (MdiResult::Sent, n));
    assert_eq!(msg[..n], got[..n], "the record straddling the wrap");
    // the first layout's d2m head is this ring's element 252: record data, never a cursor
    assert_eq!(w.window.d2m.elem_addr(252), ngfxe_mdi::D2M_HEAD);
    assert_eq!(w.dsp_cursors(&win), (0, 109));
}

/// A state saved in one layout does not load into a window of the other: the rings are its facts.
#[test]
fn a_state_does_not_cross_layouts() {
    let mut first = MdiWin::new(&fixture::wiring::mdi(false));
    let mut later = MdiWin::new(&fixture::wiring::mdi(false).with_layout(ngfxe_mdi::Layout::RINGS_250_500));
    let mut twin = MdiWin::new(&fixture::wiring::mdi(false).with_layout(ngfxe_mdi::Layout::RINGS_250_500));
    let bytes = round_trip("mdi", &mut later, &mut twin);
    assert_eq!(bytes.len(), 10 * 8 + 6 * 4, "the same section, other facts");
    assert!(ngfxe_emu_state::load("mdi", &mut first, &bytes).is_err());
}
