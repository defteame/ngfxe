// SPDX-License-Identifier: MPL-2.0

//! The tap and the replay on a window alone: what the DSP side takes and posts is decoded from the API RAM whatever
//! moved the cursors; the MCU's wipe is a wipe, not records; a cursor moved by less than a record is a desync; a
//! transcript replays into a fresh window as the same DSP-side traffic, with the same edges.

use mdi::transcript::{Dir, Item};
use ngfxe_device_bench::Recorder;
use ngfxe_dsp::WindowPort;
use ngfxe_dsp::{DspPorts, DynWiring, MailboxModel, NullDsp, ReplayDsp};
use ngfxe_emu_core::Effects;
use ngfxe_mdi::{self as mdi, D2M_HEAD, M2D_TAIL, MdiResult, Window, isi};
use ngfxe_mdi::{MdiTap, Transcript};

const MASK: u32 = 0x7FF;

/// An MCU's record to the DSP.
fn msg(res: u8, id: u8, payload: &[u8]) -> Vec<u8> {
    let h = isi::Header {
        rdev: isi::DEV_DSP,
        sdev: 0x00,
        res,
        robj: 0x01,
        sobj: 0x03,
        tid: 0x00,
        id,
    };
    isi::record(&h, payload)
}

#[test]
fn the_tap_decodes_what_the_dsp_takes_and_posts() {
    let mut ram = vec![0u8; 0x800];
    let mut w = Window::new(MASK);
    let mut tap = MdiTap::new(&ram, MASK, &w.m2d, &w.d2m);
    let mut t = Transcript::new();

    // the MCU writes two records; the tap sees nothing of the MCU's side
    let a = msg(0xF0, 0x55, &[0x03, 0x05]);
    let b = msg(0xDA, 0x00, &[]);
    assert_eq!(w.m2d_send(&mut ram, &a), MdiResult::Sent);
    assert_eq!(w.m2d_send(&mut ram, &b), MdiResult::Sent);
    tap.before_dsp(&ram, MASK, &w.m2d, &w.d2m, 100, &mut t);
    assert!(t.items.is_empty());

    // the DSP takes both and posts one answer, in one run
    let mut got = [0u8; 500];
    assert_eq!(w.m2d_take(&mut ram, &mut got).0, MdiResult::Sent);
    assert_eq!(w.m2d_take(&mut ram, &mut got).0, MdiResult::Sent);
    let ans = msg(0xDA, 0x01, &[]);
    assert_eq!(w.d2m_post(&mut ram, &ans), MdiResult::Sent);
    tap.after_dsp(&ram, MASK, &w.m2d, &w.d2m, 101, &mut t);
    let recs: Vec<_> = t.records().cloned().collect();
    assert_eq!(recs.len(), 3);
    assert_eq!((recs[0].dir, recs[0].at, &recs[0].bytes), (Dir::M2d, 101, &a));
    assert_eq!((recs[1].dir, &recs[1].bytes), (Dir::M2d, &b));
    assert_eq!((recs[2].dir, &recs[2].bytes), (Dir::D2m, &ans));
    assert_eq!(
        recs[0].as_entry().to_string(),
        "DSP m2d @101 F0/55 len=6 obj=01<-03: 03 05"
    );
    assert_eq!(tap.records, [2, 1]);

    // hw_mdi_reset: the MCU zeroes all four cursors -- a wipe of both rings, never decoded as records
    w.reset_cursors(&mut ram);
    tap.before_dsp(&ram, MASK, &w.m2d, &w.d2m, 200, &mut t);
    assert_eq!(tap.wipes, 2);
    assert!(matches!(t.items[3], Item::Wipe { dir: Dir::M2d, at: 200 }));
    tap.after_dsp(&ram, MASK, &w.m2d, &w.d2m, 201, &mut t);
    assert_eq!(t.items.len(), 5, "nothing more after the wipe");

    // a DSP cursor moved by less than a record: a desync, resynchronised
    mdi::wr16(&mut ram, MASK, D2M_HEAD, 2);
    tap.after_dsp(&ram, MASK, &w.m2d, &w.d2m, 300, &mut t);
    assert_eq!(tap.desyncs, 1);
    assert!(matches!(
        t.items.last(),
        Some(Item::Desync {
            dir: Dir::D2m,
            from: 0,
            to: 2,
            ..
        })
    ));
    // a straddling record decodes across the wrap
    mdi::wr16(&mut ram, MASK, mdi::M2D_HEAD, 248);
    mdi::wr16(&mut ram, MASK, M2D_TAIL, 248);
    tap.before_dsp(&ram, MASK, &w.m2d, &w.d2m, 400, &mut t);
    let long = msg(0xF0, 0x56, &[7; 11]); // 21 bytes: 11 elements from 248
    assert_eq!(isi::words(isi::len(&long)), 11);
    assert_eq!(w.m2d_send(&mut ram, &long), MdiResult::Sent);
    assert_eq!(w.m2d_take(&mut ram, &mut got).0, MdiResult::Sent);
    tap.after_dsp(&ram, MASK, &w.m2d, &w.d2m, 401, &mut t);
    let last = t.records().last().unwrap();
    assert_eq!((last.at, &last.bytes), (401, &long));
}

/// A replay takes and compares what the MCU wrote and posts what the DSP posted, each at its tick with the same edges;
/// a record not yet written holds it, and a tap over it writes the same transcript.
#[test]
fn a_transcript_replays_through_the_same_port() {
    let a = msg(0xF0, 0x55, &[3, 5]);
    let ans = msg(0xF0, 0x8B, &[0; 4]);
    let script = Transcript {
        items: vec![
            Item::Record(mdi::transcript::Record {
                dir: Dir::M2d,
                at: 10,
                bytes: a.clone(),
            }),
            Item::Wipe { dir: Dir::D2m, at: 11 },
            Item::Record(mdi::transcript::Record {
                dir: Dir::D2m,
                at: 20,
                bytes: ans.clone(),
            }),
        ],
    };
    let mut rp = ReplayDsp::new(&script);
    assert_eq!(rp.remaining(), 2);
    let mut ram = vec![0u8; 0x800];
    let mut w = Window::new(MASK);
    w.raise_irqs = true;
    let mut fx = Effects::default();
    let mut tap = MdiTap::new(&ram, MASK, &w.m2d, &w.d2m);
    let mut seen = Transcript::new();

    let mut run = |now: u64, rp: &mut ReplayDsp, ram: &mut Vec<u8>, w: &mut Window, fx: &mut Effects| {
        let mut port = WindowPort { win: w, ram };
        let mut p = DspPorts::<DynWiring<'_>>::bare(&mut port, fx);
        tap.before_dsp(p.mdi.ram(), MASK, &p.mdi.m2d(), &p.mdi.d2m(), now, &mut seen);
        rp.tick(now, &mut p);
        tap.after_dsp(p.mdi.ram(), MASK, &p.mdi.m2d(), &p.mdi.d2m(), now, &mut seen);
    };
    // due at 10, but the MCU has written nothing yet: it waits
    run(10, &mut rp, &mut ram, &mut w, &mut fx);
    assert_eq!((rp.stats.taken, rp.stats.waits), (0, 1));
    assert_eq!(
        rp.tick_due(
            &WindowPort {
                win: &mut w,
                ram: &mut ram
            },
            None
        ),
        10
    );
    assert_eq!(w.m2d_send(&mut ram, &a), MdiResult::Sent);
    run(12, &mut rp, &mut ram, &mut w, &mut fx);
    assert_eq!((rp.stats.taken, rp.stats.mismatched), (1, 0));
    assert_eq!(
        rp.tick_due(
            &WindowPort {
                win: &mut w,
                ram: &mut ram
            },
            None
        ),
        20
    );
    run(20, &mut rp, &mut ram, &mut w, &mut fx);
    assert_eq!((rp.stats.posted, rp.remaining()), (1, 0));
    assert_eq!(
        rp.tick_due(
            &WindowPort {
                win: &mut w,
                ram: &mut ram
            },
            None
        ),
        u64::MAX
    );

    let got: Vec<_> = seen.records().map(|r| (r.dir, r.at, r.bytes.clone())).collect();
    assert_eq!(got, [(Dir::M2d, 12, a), (Dir::D2m, 20, ans)]);
    let mut cx = ngfxe_emu_core::Ctx::new("replay");
    cx.fx = fx;
    let mut fab = Recorder::default();
    cx.drain(&mut fab);
    assert_eq!(
        fab.raised(),
        [0x406, 0x405],
        "the replay raises the edges through the window"
    );
}

/// Nothing behind the mailbox: no record is ever taken, nothing due, no section.
#[test]
fn null_takes_nothing() {
    let mut ram = vec![0u8; 0x800];
    let mut w = Window::new(MASK);
    assert_eq!(w.m2d_send(&mut ram, &msg(0xDA, 0, &[])), MdiResult::Sent);
    let mut fx = Effects::default();
    let mut n = NullDsp;
    {
        let mut port = WindowPort {
            win: &mut w,
            ram: &mut ram,
        };
        let mut p = DspPorts::<DynWiring<'_>>::bare(&mut port, &mut fx);
        assert!(!n.dspmif_write(2, 0x0AA9, 0, &mut p));
        n.tick(1000, &mut p);
        assert_eq!(n.tick_due(&*p.mdi, Some(1)), u64::MAX);
    }
    assert_eq!(w.m2d.avail(&ram, MASK), 5);
    assert!(n.section().is_none());
    assert_eq!(n.kind(), ngfxe_emu_core::DspImpl::Null);
}
