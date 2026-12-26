// SPDX-License-Identifier: MPL-2.0

//! The DSP's serial port with its frames ([`PcmPort`]), driven as the UPP_WD2's DSP program drives it, and TIKU's.

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{AccessAttrs, MasterId, ResetKind};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_lead3::dspsio::{DRR, DXR, SPC};
use ngfxe_ip_lead3::pcm::{CLIP, PcmPort, RATE_HZ, SECTION};

/// The DSP agent's bus master.
const DSP: MasterId = MasterId(2);
/// The node's ticks a second in these tests, and a frame.
const HZ: u64 = 26_000_000;
const FRAME: u64 = HZ / RATE_HZ as u64;
/// Master ticks a node's tick.
const PER_TICK: u64 = 90;

/// The port and the bench the DSP reaches it by.
struct Rig {
    b: Bench,
    p: PcmPort,
}

impl Rig {
    fn new() -> Rig {
        let mut b = Bench::new("lead3-pcm").origin(0x0001_9F0F, 0, 0).ticks(PER_TICK);
        b.attrs = AccessAttrs::NONE;
        Rig {
            b,
            p: PcmPort::new(DSP, HZ, PER_TICK),
        }
    }

    fn wr(&mut self, off: u32, v: u32) {
        self.b.as_dsp(DSP).wr16(&mut self.p, off, v);
    }

    fn rd(&mut self, off: u32) -> u32 {
        self.b.as_dsp(DSP).rd16(&mut self.p, off)
    }

    /// The program's start at `now`: `0x82DCF8`, then `0x82E1EE`.
    fn start(&mut self, now: u64) {
        self.b.cx.now = now;
        self.wr(SPC, 0x0029);
        let v = self.rd(SPC) | 0x00C0;
        self.wr(SPC, v);
        assert_eq!(self.p.due(), u64::MAX, "bit 0 still holds it");
        let v = self.rd(SPC) & 0xFFFE;
        self.wr(SPC, v);
        self.wr(DXR, 0);
    }
}

/// A frame every 125 µs from the start on: each takes the DSP's word out and brings the chip's in. The words out come in
/// clips of sixteen, each behind the word before it. The stop ends the frames.
#[test]
fn a_word_each_way_a_frame_while_it_runs() {
    let mut r = Rig::new();
    assert_eq!((r.p.due(), r.p.on()), (u64::MAX, false));
    r.start(1_000);
    assert_eq!(r.p.due(), 1_000 + FRAME);
    let mut clips = Vec::new();
    for n in 1..=2 * CLIP as i16 {
        clips.extend(r.p.end_frame(-n));
        assert_eq!(r.p.due(), 1_000 + (n as u64 + 1) * FRAME);
        assert_eq!(r.rd(DRR), u32::from((-n).cast_unsigned()));
        r.wr(DXR, u32::from((100 + n).cast_unsigned()));
    }
    // the start's own 0, then each frame's word in the frame after it
    assert_eq!((clips[0][0], clips[1][0]), (0, clips[0][CLIP]));
    let said: Vec<i16> = clips.iter().flat_map(|c| c[1..].to_vec()).collect();
    let want: Vec<i16> = core::iter::once(0).chain(101..100 + 2 * CLIP as i16).collect();
    assert_eq!((clips.len(), said), (2, want));
    // a handler that only writes, as while the phone plays a ring
    r.p.end_frame(0);
    r.wr(DXR, 7);
    r.p.end_frame(0);
    // the program's stop, 0x82E22E
    let v = r.rd(SPC) & 0xFF3F;
    r.wr(SPC, v);
    r.wr(SPC, v | 1);
    assert_eq!(r.p.due(), u64::MAX);
    assert_eq!((r.p.frames, r.p.n_starts), (2 * CLIP as u64 + 2, 1));
}

/// A port started again carries nothing over from its last sound.
#[test]
fn a_new_start_joins_on_to_silence() {
    let mut r = Rig::new();
    for at in [0, 1_000_000] {
        r.start(at);
        r.wr(DXR, 5);
        let clips: Vec<_> = (0..CLIP).filter_map(|_| r.p.end_frame(0)).collect();
        let mut want = [5; CLIP + 1];
        want[0] = 0;
        assert_eq!(clips, [want]);
        let v = r.rd(SPC) & 0xFF3F;
        r.wr(SPC, v);
    }
}

/// A reset stops the frames.
#[test]
fn a_reset_stops_it() {
    let mut r = Rig::new();
    r.start(0);
    r.p.end_frame(1);
    Device::reset(&mut r.p, ResetKind::Purx, &mut r.b.cx);
    assert_eq!((r.p.due(), r.p.on(), r.p.frames), (u64::MAX, false, 0));
}

/// TIKU's start leaves the frame sync to the chip: the port waits for it, runs as long as the chip makes it, and begins
/// anew with it. A port whose DSP makes the sync takes no notice.
#[test]
fn the_chip_s_sync_runs_a_port_that_makes_none() {
    let mut r = Rig::new();
    r.wr(SPC, 0x0008);
    r.wr(SPC, 0x00C8);
    assert_eq!((r.p.on(), r.p.due()), (true, u64::MAX));
    r.p.sync(700, true);
    assert_eq!((r.p.synced(), r.p.due()), (true, 700 + FRAME));
    r.wr(DXR, 9);
    r.p.end_frame(1);
    r.p.sync(700 + FRAME + 5, false);
    assert_eq!(r.p.due(), u64::MAX);
    r.p.sync(9_000, true);
    assert_eq!((r.p.due(), r.p.frames, r.p.n_starts), (9_000 + FRAME, 0, 2));
    // the machine's reset stops the port, not the chip
    Device::reset(&mut r.p, ResetKind::Purx, &mut r.b.cx);
    assert_eq!((r.p.synced(), r.p.due()), (true, u64::MAX));

    let mut own = Rig::new();
    own.start(1_000);
    for made in [true, false] {
        own.p.sync(1_500, made);
        assert_eq!((own.p.due(), own.p.n_starts), (1_000 + FRAME, 1));
    }
}

/// The section holds a running port whole.
#[test]
fn its_section_resumes_in_a_frame() {
    let mut r = Rig::new();
    r.p.sync(20, true);
    r.start(50);
    r.p.end_frame(3);
    r.wr(SPC, 0x00E8);
    let saved = save(SECTION.name, &mut r.p).unwrap();
    let mut q = PcmPort::new(DSP, HZ, PER_TICK);
    load(SECTION.name, &mut q, &saved).unwrap();
    assert_eq!(q, r.p);
}
