// SPDX-License-Identifier: MPL-2.0

//! The DSP layer-1 model's cases that need no virtual network (the arming and the announcement, the probe, the radio's
//! absence, the wake-ups, the other servers, the tones, the traffic channel and the packet configurations), with
//! expected values recorded on the reference implementation
//! (`docs/architecture/overview.md#the-reference-implementation`) or on the DSP's own code in LLE mode; each ends with
//! the `dsp` section's round trip. The MIDI player's cases are `midi.rs`, the speech server's `speech.rs`, on the same
//! bench (`support/`).
//!
//! The mixer is `ngfxe-part-audio`'s, so here a recording mixer says which voice the DSP left sounding and with what —
//! the tone's components in mHz.

mod support;

use std::sync::{Arc, Mutex};

use ngfxe_dsp::ports::{AirL2, wave};
use ngfxe_dsp_hle_mdi::Mode;
use ngfxe_dsp_hle_mdi::hle::SS_MDI_READY;
use ngfxe_emu_core::Effects;
use ngfxe_gsm::tdma;
use ngfxe_mdi::dspmif;
use ngfxe_um::{AirClock, L2Block, NOISE_DBM, UmBlock, UmChan};
use support::{Bench, SC_TICKS, Sound, TPF};

/// Only 0x0AA9 at DSPMIF +0x02 (`dspmif::START` at `dspmif::CTRL1`) releases the DSP; the announcement waits for boot
/// AND for the MCU's "rings ready" (CTSI system-select bit 0), and follows a ring wipe, not a consumed record.
#[test]
fn dsp_arming_and_hello() {
    let mut b = Bench::fresh(None);
    assert!(!b.dspmif(dspmif::CTRL1, 0x0AA8));
    assert!(!b.dspmif(dspmif::UPPID, u32::from(dspmif::START)));
    assert!(b.dspmif(dspmif::CTRL2, 0x51FC));
    assert!(b.dsp.bank_written && b.dsp.bank == 0x51FC);
    assert!(b.dspmif(dspmif::CTRL1, u32::from(dspmif::START)));
    // booted, but the MCU has not said the rings are ready: nothing
    b.run_to(300 * 26_000);
    assert!(b.mcu_read().is_none());
    assert_eq!(b.dsp.hellos, 0);
    // hw_mdi_reset's CTSI+0x02 = 1: the announcement, from device 0x7C on a resource other than 0xD0
    b.ss = SS_MDI_READY;
    b.run_to(b.now + 10);
    let m = b.mcu_read().unwrap();
    assert_eq!(m.len(), 10);
    assert!(m[0] == 0x12 && m[2] == 0x7C && m[3] == 0xDA && m[3] != 0xD0 && m[9] == 0x01);
    assert_eq!(b.n405(), 1);
    // consumed, it is not repeated; wiped, it is
    b.run_to(b.now + 50 * 26_000);
    assert_eq!(b.dsp.hellos, 1);
    b.reset_cursors();
    b.run_to(b.now + 10);
    assert_eq!(b.dsp.hellos, 2);
    assert_eq!(b.mcu_read().map(|m| m.len()), Some(10));
    b.roundtrip();
}

/// A PN_ALIVE probe is answered, objects swapped.
#[test]
fn dsp_probe() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.mcu_send(0xDA, 0x00, 0x23, &[]);
    let m = b.mcu_wait(0xDA, 0x01, 10).unwrap();
    assert_eq!(m.len(), 10);
    assert!(m[6] == 0x23 && m[7] == 0x01, "objects swapped");
    assert_eq!(b.n406(), b.dsp.drained as usize);
    b.roundtrip();
}

/// Without a radio: a scan hears the noise floor, a search finds nothing.
#[test]
fn dsp_no_radio() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.mcu_send(0xF0, 0x55, 0x03, &[0x03, 0x05]);
    let m = b.mcu_wait(0xF0, 0x8B, 400).unwrap();
    assert_eq!(m.len(), 172);
    assert_eq!(m[6], 0x03, "back to PH's object");
    for r in 0..40 {
        assert_eq!(i32::from(m[10 + 2 + 4 * r + 3] as i8), NOISE_DBM);
    }
    b.mcu_send(0xF0, 0x56, 0x03, &[0x01, 0x00, 0x00, 0x05, 0xFF, 0xFF]);
    let m = b.mcu_wait(0xF0, 0x8A, 20).unwrap();
    assert!(m[10] == 0x00 && m[11] == 0x05);
    assert_eq!(b.dsp.mode, Mode::Idle);
    b.roundtrip();
}

/// Nothing asked of the L1: the longest paging cycle, nine multiframes; RET is the sleep clocks to it, and the event
/// comes at most two sleep clocks early, never late.
#[test]
fn dsp_wakeups_idle() {
    let mut b = Bench::fresh(None);
    b.attach_sleep();
    assert!(b.dspmif(dspmif::CTRL1, u32::from(dspmif::START)));
    b.run_to(50 * 26_000); // not booted: nothing
    assert_eq!(b.sleep.unwrap().writes, 0);
    b.ss = SS_MDI_READY;
    b.run_to(b.now + 200 * 26_000);
    assert!(b.sleep.unwrap().writes >= 1);
    // released in frame 0, so its count is the frame index
    assert_eq!(b.dsp.ev_at % TPF, 0);
    assert_eq!((b.dsp.ev_at / TPF) % (9 * 51), 0);
    let first = b.dsp.ev_at;
    b.run_to(first + 2 * TPF);
    assert_eq!(b.dsp.n_ev_arrived, 1);
    assert_eq!(b.dsp.ev_at, first + 9 * 51 * TPF);
    let sl = b.sleep.unwrap();
    assert!(sl.arrive_at <= b.dsp.ev_at && sl.arrive_at + 2 * SC_TICKS > b.dsp.ev_at);
    b.roundtrip();
}

/// The other servers: the time server's calibration answered after 2^16 sleep clocks with that count (on this bench's
/// 793-tick sleep clock at 26 MHz, 2^16 x 396.5 cycles of 13 MHz; on the phones' exact ratio 26,000,000); without a
/// sleep clock the count never ends. The audio set-ups are taken and not answered; the MIDI open is answered with its
/// id.
#[test]
fn dsp_servers() {
    let mut b = Bench::fresh(None);
    b.boot();
    let z = [0u8, 0];
    b.mcu_send(0xF2, 0x03, 0x31, &z);
    b.run_to(b.now + 65_536 * SC_TICKS + TPF);
    assert!(b.mcu_read().is_none());
    assert_eq!(b.dsp.cals_stalled, 1);

    b.attach_sleep();
    let t0 = b.now;
    b.mcu_send(0xF2, 0x03, 0x31, &z);
    b.run_to(t0 + 65_536 * SC_TICKS - 1);
    assert!(b.mcu_read().is_none(), "still counting");
    b.run_to(t0 + 65_536 * SC_TICKS);
    let m = b.mcu_read().unwrap();
    assert_eq!(m.len(), 15);
    assert!(m[3] == 0xF2 && m[9] == 0x04 && m[6] == 0x31 && m[7] == 0x01);
    let v = u32::from_be_bytes([m[11], m[12], m[13], m[14]]);
    assert_eq!(m[10], 0x00);
    assert_eq!(v, 25_985_024, "65536 x 793 / 2");
    assert_eq!(b.dsp.cals, 1);
    // the phones' own ratio: the CTSI counts 32,768 Hz exactly out of 26 MHz
    b.dsp.attach_sleep(Some((26_000_000, 32_768)));
    let t1 = b.now;
    b.mcu_send(0xF2, 0x03, 0x32, &z);
    b.run_to(t1 + 52_000_000 - 1);
    assert!(b.mcu_read().is_none(), "2^16 clocks = 2 s");
    b.run_to(t1 + 52_000_000);
    let m = b.mcu_read().unwrap();
    assert_eq!(m.len(), 15);
    let v2 = u32::from_be_bytes([m[11], m[12], m[13], m[14]]);
    assert_eq!(v2, 26_000_000);
    assert!((25_996_100..=26_003_900).contains(&v2));
    b.attach_sleep();

    b.mcu_send(0xF3, 0x13, 0x47, &[0x00, 0x04]);
    b.run_frames(10);
    assert!(b.mcu_read().is_none());
    assert_eq!(b.dsp.audio_setups, 1);
    assert_eq!(b.dsp.unhandled, 0);

    b.mcu_send(0xE9, 0x00, 0x41, &[0x00, 0x03, 0x00, 0x10, 0x00, 0x0A]);
    let m = b.mcu_wait(0xE9, 0x01, 10).unwrap();
    assert_eq!(m.len(), 12);
    assert!(m[6] == 0x41 && m[7] == 0x01 && m[10] == 0x00 && m[11] == 0x00);
    b.roundtrip();
}

/// An audio set-up (`F3/01`, 04.08's start-up tune's: the mode 0x19) is answered as the DSP's code answers it: one
/// `F3/02` at once, the header alone — its length 4, the request's objects swapped, its transaction, the id 2 — and
/// nothing else; the profile (`F3/13`) is not answered.
#[test]
fn audio_setup_is_answered_as_the_dsps_code() {
    let mut b = Bench::fresh(None);
    b.boot();
    let setup: [u8; 22] = [
        0x05, 0x0C, 0x05, 0x08, 0x00, 0x22, 0x00, 0x00, 0x01, 0x19, 0x00, 0x00, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    b.mcu_send(0xF3, 0x01, 0x47, &setup);
    let m = b.mcu_read().expect("F3/02 at once");
    assert_eq!(m.len(), 10, "the header alone");
    assert_eq!((m[3], m[4], m[5], m[9]), (0xF3, 0x00, 0x04, 0x02), "F3/02, length 4");
    assert_eq!((m[6], m[7]), (0x47, 0x01), "the request's objects swapped");
    assert!(b.mcu_read().is_none(), "one answer");
    b.run_frames(10);
    assert!(b.mcu_read().is_none(), "nothing later");
    b.mcu_send(0xF3, 0x13, 0x47, &[0x00, 0x04]);
    b.run_frames(10);
    assert!(b.mcu_read().is_none(), "the profile unanswered");
    assert_eq!(b.dsp.audio_setups, 2);
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// Key 5 on 06.34 (E1 0x2000, 0x14E0 0x0C08: 1336 + 770 Hz) sounds from the DSP's taking of the record until the
/// next; nothing is answered; a second tone replaces the first; a DSP that stops falls silent.
#[test]
fn dsp_tones() {
    let mut b = Bench::fresh(None);
    b.boot();
    let on5: [u8; 20] = [
        0x00, 0xE1, 0x20, 0x00, 0x14, 0xE0, 0x0C, 0x08, 0, 0, 0, 0, 0x00, 0x00, 0xFF, 0x0A, 0xFF, 0x00, 0x00, 0x0A,
    ];
    let off: [u8; 20] = [
        0x00, 0xE0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x00, 0xFF, 0x0A, 0xFF, 0x00, 0x00, 0x0A,
    ];
    // without a mixer the record is taken and counted, and nothing sounds
    b.mcu_send(0xF3, 0x00, 0x46, &on5);
    b.run_frames(2);
    assert_eq!(b.dsp.tones, 1);
    assert!(b.mcu_read().is_none(), "no answer");
    b.mcu_send(0xF3, 0x00, 0x46, &off);
    b.run_frames(2);
    assert_eq!(b.dsp.tone_offs, 1);

    b.attach_mixer();
    b.mcu_send(0xF3, 0x00, 0x46, &on5);
    b.run_frames(4);
    let s = b.mixer.as_ref().unwrap().sounding_at(b.now);
    assert_eq!(
        s,
        [(0, 0, Sound::Tone([1_336_000, 770_000], 0x2000))],
        "voice 0: 1336 + 770 Hz, level 0x2000"
    );
    assert!(b.mcu_read().is_none());

    // a second tone replaces the first: key 1, 1209 + 697 Hz
    let mut on1 = on5;
    on1[4] = 0x12;
    on1[5] = 0xE4;
    on1[6] = 0x0A;
    on1[7] = 0xE4;
    b.mcu_send(0xF3, 0x00, 0x46, &on1);
    b.run_frames(4);
    let s = b.mixer.as_ref().unwrap().sounding_at(b.now);
    assert_eq!(s, [(0, 0, Sound::Tone([1_209_000, 697_000], 0x2000))]);

    b.mcu_send(0xF3, 0x00, 0x46, &off);
    b.run_frames(4);
    assert!(b.mixer.as_ref().unwrap().sounding_at(b.now).is_empty());
    assert_eq!(b.dsp.tones, 3);
    assert_eq!(b.dsp.tone_offs, 2);

    // sounding when the DSP stops (its reset, the power): silence
    b.mcu_send(0xF3, 0x00, 0x46, &on5);
    b.run_frames(4);
    assert!(!b.mixer.as_ref().unwrap().sounding_at(b.now).is_empty());
    let now = b.now;
    b.with(|d, p| d.silence(now, p));
    b.run_frames(4);
    assert!(b.mixer.as_ref().unwrap().sounding_at(b.now).is_empty());
    // every tone and off was for the DSP's tone source, at a tick the machine had reached (none late)
    let mut last = 0;
    for e in &b.mixer.as_ref().unwrap().events {
        let (src, at) = match *e {
            support::VoiceEv::Tone { src, at, t, .. } => {
                assert_eq!(t.wave, wave::SINE);
                (src, at)
            }
            support::VoiceEv::Off { src, at, .. } => (src, at),
            support::VoiceEv::Silence { .. } => panic!("a silence from a tone"),
            support::VoiceEv::Pcm { .. } => panic!("a block from a tone"),
        };
        assert_eq!(src, 0);
        assert!(at >= last, "an event before its predecessor");
        last = at;
    }
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// What the recording radio saw.
#[derive(Default)]
struct AirSeen {
    dl_facch: u32,
    dl_sacch: u32,
    ul_facch: u32,
    ul_sacch: u32,
    /// Return a FACCH block starting here.
    facch_at: u32,
    sacch_first: u32,
    ul_facch_blk: L2Block,
    ul_sacch_blk: L2Block,
    /// A FACCH block asked off the grid.
    bad_first: u32,
}

/// The TCH/F against a recording radio: the test keeps a handle on what it saw.
struct FakeAir(Arc<Mutex<AirSeen>>);

impl AirL2 for FakeAir {
    fn rxlev(&self, a: u16) -> i32 {
        if a == 62 { -62 } else { NOISE_DBM }
    }
    fn sync(&self, a: u16) -> Option<u8> {
        (a == 62).then_some(13)
    }
    fn clock(&mut self, now: u64) -> AirClock {
        AirClock {
            frame: ((now / TPF) % u64::from(tdma::HYPERFRAME)) as u32,
            start: now / TPF * TPF,
        }
    }
    fn dl(&mut self, _: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        let mut g = self.0.lock().unwrap();
        l2.fill(0x2B);
        if b.chan == UmChan::Facch {
            g.dl_facch += 1;
            if !tdma::tchf_block_start(b.frame) {
                g.bad_first += 1;
            }
            if b.frame != g.facch_at {
                return false; // speech
            }
            l2[..3].copy_from_slice(&[0x03, 0x73, 0x01]); // a UA
            return true;
        }
        if b.chan == UmChan::Sacch {
            g.dl_sacch += 1;
            g.sacch_first = b.frame;
            l2[..5].copy_from_slice(&[0x05, 0x00, 0x03, 0x03, 0x01]);
            return true;
        }
        false
    }
    fn ul(&mut self, _: &mut Effects, b: &UmBlock, l2: &L2Block) {
        let mut g = self.0.lock().unwrap();
        if b.chan == UmChan::Facch {
            g.ul_facch += 1;
            g.ul_facch_blk = *l2;
        }
        if b.chan == UmChan::Sacch {
            g.ul_sacch += 1;
            g.ul_sacch_blk = *l2;
        }
    }
    fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
}

/// On a TCH/F (CHANNEL_CONFIGURE byte 7 0x2F): six traffic blocks a multiframe asked of the air, a FACCH block
/// reported with 0xB0 when the network steals one; the SACCH/TF of TN 2 every 104 frames, reported with 0xA0 and a
/// measurement; no block requests -- the FACCH frames PH sends unasked (0xB0) go out in the next traffic blocks, its
/// fill frames do not, and the SACCH uplink is an idle block when PH has handed nothing.
#[test]
fn dsp_tch() {
    let seen = Arc::new(Mutex::new(AirSeen::default()));
    let mut b = Bench::fresh(Some(Box::new(FakeAir(seen.clone()))));
    b.boot();
    b.configure(0x2F, 0xC1, 0, 2, 1250, 0, 0, true);
    while b.mcu_read().is_some() {}
    b.run_frames(208);
    {
        let g = seen.lock().unwrap();
        assert!((46..=50).contains(&g.dl_facch), "6 / 26: {}", g.dl_facch);
        assert_eq!(g.bad_first, 0);
        assert_eq!(g.dl_sacch, 2);
        assert_eq!(g.sacch_first % 104, 38, "12 + 13 x 2");
        assert_eq!(g.ul_sacch, 2);
        let u = g.ul_sacch_blk;
        assert!(u[0] == 0x05 && u[2] == 0x01 && u[3] == 0x03 && u[4] == 0x01);
    }
    let (mut sacch, mut meas, mut reqs) = (0, 0, 0);
    while let Some(m) = b.mcu_read() {
        if m[9] == 0x80 && m[10] == 0xA0 {
            sacch += 1;
        }
        if m[9] == 0x83 {
            meas += 1;
        }
        if m[9] == 0x86 {
            reqs += 1;
        }
    }
    assert_eq!((sacch, meas, reqs), (2, 2, 0));

    // a FACCH block downlink, stolen at the next traffic block
    let now_fn = (b.now / TPF) as u32;
    let mut at = now_fn + 1;
    while !tdma::tchf_block_start(at) {
        at += 1;
    }
    seen.lock().unwrap().facch_at = at;
    let m = b.mcu_wait(0xF0, 0x80, 12).unwrap();
    assert_eq!(m.len(), 43);
    assert!(m[10] == 0xB0 && m[20] == 0x03 && m[21] == 0x73);
    assert_eq!(b.dsp.facch_down, 1);

    // PH's frames: a SABM goes out in the next traffic block; a fill does not
    let mut sb = [0x2Bu8; 28];
    sb[..7].copy_from_slice(&[0x00, 0xB0, 0x00, 0x00, 0x01, 0x3F, 0x01]);
    b.mcu_send(0xF0, 0x1B, 0x03, &sb);
    sb[5] = 0x03; // the fill frame
    b.mcu_send(0xF0, 0x1B, 0x03, &sb);
    b.run_frames(26);
    {
        let g = seen.lock().unwrap();
        assert_eq!(g.ul_facch, 1);
        assert!(g.ul_facch_blk[0] == 0x01 && g.ul_facch_blk[1] == 0x3F);
    }
    assert_eq!(b.dsp.facch_up, 1);
    b.roundtrip();
}

/// `PD_CANCEL_CONFIG_REQ` (0xF0/0x26): the configurations waiting for their starting time are dropped and
/// `PD_CANCEL_CONFIG_CONF` (0xA3) answers at once (RH-20 04.08's MAC sends it after a TBF's T3192 with an SI 13 read
/// pending, and waits for the answer). Without the cancel the read applies at its time.
#[test]
fn a_cancel_drops_the_configurations_waiting() {
    for cancel in [false, true] {
        let mut b = Bench::fresh(None);
        b.boot();
        while b.mcu_read().is_some() {}
        // a BCCH read (block type 0x50) with a starting time 40 frames on: byte 12 bit 2, bytes 14..15 FN mod 42432
        let at = ((b.now / TPF) as u32 + 40) % 42_432;
        let mut c = [0u8; 44];
        c[..8].copy_from_slice(&[0x04, 0x0D, 0x05, 0x02, 0x00, 0x00, 0x00, 0x50]);
        c[8] = 0x50;
        c[10] = 0x00;
        c[11] = 0x3E;
        c[12] = 0x44;
        c[14] = (at >> 8) as u8;
        c[15] = at as u8;
        b.mcu_send(0xF0, 0x02, 0x03, &c);
        b.run_frames(2);
        assert_eq!(b.dsp.cfg_pend_n, 1, "the read waits for its starting time");
        assert!(b.mcu_wait(0xF0, 0x89, 1).is_none(), "no confirmation yet");
        if cancel {
            b.mcu_send(0xF0, 0x26, 0x03, &[]);
            let m = b.mcu_wait(0xF0, 0xA3, 1).expect("PD_CANCEL_CONFIG_CONF");
            assert_eq!(m.len(), 10, "no payload");
            assert_eq!(b.dsp.cfg_pend_n, 0);
        }
        b.run_frames(60);
        let applied = b.mcu_wait(0xF0, 0x89, 1).is_some();
        assert_eq!(applied, !cancel, "the read applies unless cancelled");
        b.roundtrip();
    }
}

/// A configuration applied at once drops the configurations waiting for their starting time, as the DSP's code does in
/// LLE mode: the packet idle SI 13 read, issued with a starting time, then the paging block's configuration at once;
/// the read never applies, no confirmation at its time, and layer 1 stays on the CCCH (a kept read would apply after
/// the paging block and leave the phone reading the BCCH alone).
#[test]
fn a_configuration_at_once_drops_those_waiting() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.configure(0x1A, 0x60, 2, 0, 0, 0, 0, false); // camped, every CCCH block
    while b.mcu_read().is_some() {}
    // the read: a BCCH read (block type 0x50) with a starting time 40 frames on
    let at = ((b.now / TPF) as u32 + 40) % 42_432;
    let mut c = [0u8; 44];
    c[..9].copy_from_slice(&[0x04, 0x0D, 0x05, 0x02, 0x00, 0x00, 0x00, 0x50, 0x50]);
    c[11] = 0x3E;
    c[12] = 0x44;
    c[14] = (at >> 8) as u8;
    c[15] = at as u8;
    b.mcu_send(0xF0, 0x02, 0x03, &c);
    b.run_frames(2);
    assert_eq!(b.dsp.cfg_pend_n, 1, "the read waits for its starting time");
    // the paging block, at once
    b.configure(0x16, 0x60, 2, 0, 0, 0, 0, true);
    assert_eq!(b.dsp.cfg_pend_n, 0, "the read went with it");
    b.run_frames(60);
    assert!(
        b.mcu_wait(0xF0, 0x89, 1).is_none(),
        "no confirmation at the read's starting time"
    );
    assert!(
        !b.dsp.rx_bcch && b.dsp.mode == Mode::Camp,
        "layer 1 stays on the paging block"
    );
    b.roundtrip();
}

/// `PD_QUAL_MEAS_REQ` (0xF0/0x24) is answered at once with 0x82 `[0x70][0][level][0 x 9]`, as the DSP's own code
/// answers it (RM-37's MAC builds a downlink TBF's final PACKET DOWNLINK ACK/NACK only on it).
#[test]
fn a_quality_request_is_answered() {
    let mut b = Bench::fresh(None);
    b.boot();
    while b.mcu_read().is_some() {}
    b.mcu_send(0xF0, 0x24, 0x03, &[0x00, 0x00]);
    let m = b.mcu_wait(0xF0, 0x82, 1).expect("the quality measurements");
    assert_eq!(m.len(), 10 + 12);
    assert_eq!(&m[10..12], &[0x70, 0x00]);
    assert!(m[13..].iter().all(|&x| x == 0));
    b.roundtrip();
}

/// A PDCH that records the uplink blocks and sends dummy control blocks with no USF.
struct PdchAir(Arc<Mutex<Vec<(u32, L2Block)>>>);

impl AirL2 for PdchAir {
    fn rxlev(&self, a: u16) -> i32 {
        if a == 62 { -62 } else { NOISE_DBM }
    }
    fn sync(&self, a: u16) -> Option<u8> {
        (a == 62).then_some(13)
    }
    fn clock(&mut self, now: u64) -> AirClock {
        AirClock {
            frame: ((now / TPF) % u64::from(tdma::HYPERFRAME)) as u32,
            start: now / TPF * TPF,
        }
    }
    fn dl(&mut self, _: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        if b.chan != UmChan::Pdch {
            return false;
        }
        l2.fill(0x2B);
        l2[..2].copy_from_slice(&[0x47, 0x94]); // PACKET DOWNLINK DUMMY CONTROL BLOCK, USF 7
        true
    }
    fn ul(&mut self, _: &mut Effects, b: &UmBlock, l2: &L2Block) {
        if b.chan == UmChan::Pdch {
            self.0.lock().unwrap().push((b.frame, *l2));
        }
    }
    fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
}

/// Two-phase access's single block, as RM-37 03.10's DSP code does it in LLE mode: the access's retry ends with the
/// assignment's configuration; when the single block's configuration applies at its starting time, one
/// `PD_BLOCK_REQUEST` (0xA1) whose frame number is three before the starting time's comes before the confirmation; PH's
/// control block goes up on the PDCH and `PD_CTRL_SENT_STATUS` (0x90) says so, with the frame number and the block's
/// first two octets.
#[test]
fn a_single_block_is_asked_for_and_its_block_reported_sent() {
    let ul = Arc::new(Mutex::new(Vec::new()));
    let mut b = Bench::fresh(Some(Box::new(PdchAir(ul.clone()))));
    b.boot();
    b.configure(0x1A, 0x60, 2, 0, 1250, 0, 0, false); // camped, the CCCH
    while b.mcu_read().is_some() {}
    let now_fn = (b.now / TPF) as u32;
    // a packet access's retry for later, then the single block's configuration before it
    let retry = (now_fn + 30) % 65_536;
    b.mcu_send(
        0xF0,
        0x0C,
        0x03,
        &[0x00, 0x01, 0x76, 0x03, (retry >> 8) as u8, retry as u8],
    );
    let at = (now_fn + 20) % 42_432;
    let mut c = [0u8; 44];
    c[..9].copy_from_slice(&[0x04, 0x0D, 0x05, 0x02, 0x07, 0x53, 0x03, 0x23, 0x91]);
    c[11] = 0x3E;
    c[12] = 0x04; // a starting time
    c[14] = (at >> 8) as u8;
    c[15] = at as u8;
    c[20] = 0x80; // received on the base timeslot, nothing sent (no uplink TBF)
    c[22] = 0x01;
    c[23] = 0x08;
    c[28] = 0x40;
    c[30] = 0x80; // the single block
    b.mcu_send(0xF0, 0x02, 0x03, &c);
    b.run_frames(40);
    let mut seen = Vec::new();
    while let Some(m) = b.mcu_read() {
        if m[3] == 0xF0 && matches!(m[9], 0xA1 | 0x89 | 0x84) {
            seen.push(m);
        }
    }
    assert_eq!(
        seen.len(),
        2,
        "the request and the confirmation, no access burst: {seen:02X?}"
    );
    assert_eq!(seen[0][9], 0xA1, "the request first");
    let f = u32::from(seen[0][11]) << 16 | u32::from(seen[0][12]) << 8 | u32::from(seen[0][13]);
    assert_eq!(
        f % 42_432,
        (at + 42_432 - 3) % 42_432,
        "three frames before the starting time"
    );
    assert_eq!(seen[1][9], 0x89);
    // PH hands its PACKET RESOURCE REQUEST, stamped the request's frame number + 5
    let stamp = (f + 5) & 0xFFFF;
    let mut blk = [0x2Bu8; 28];
    blk[..4].copy_from_slice(&[0x08, 0x91, (stamp >> 8) as u8, stamp as u8]);
    blk[4..8].copy_from_slice(&[0x40, 0x16, 0x70, 0x00]);
    b.mcu_send(0xF0, 0x1B, 0x03, &blk);
    let m = b.mcu_wait(0xF0, 0x90, 20).expect("PD_CTRL_SENT_STATUS");
    assert_eq!(m.len(), 16);
    assert_eq!((m[10], m[11], m[14], m[15]), (0x01, 0x00, 0x40, 0x16));
    let sent = ul.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(&sent[0].1[..4], &[0x40, 0x16, 0x70, 0x00]);
    assert_eq!(
        u32::from(m[12]) << 8 | u32::from(m[13]),
        sent[0].0 & 0xFFFF,
        "the frame number it went in"
    );
    b.roundtrip();
}

/// A cell whose BCCH norm block carries its TC (the first octet after the L2 header) and which records the access
/// bursts' frames.
struct TcAir(Arc<Mutex<Vec<u32>>>);

impl AirL2 for TcAir {
    fn rxlev(&self, a: u16) -> i32 {
        if a == 62 { -62 } else { NOISE_DBM }
    }
    fn sync(&self, a: u16) -> Option<u8> {
        (a == 62).then_some(13)
    }
    fn clock(&mut self, now: u64) -> AirClock {
        AirClock {
            frame: ((now / TPF) % u64::from(tdma::HYPERFRAME)) as u32,
            start: now / TPF * TPF,
        }
    }
    fn dl(&mut self, _: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        if b.chan != UmChan::Bcch {
            return false;
        }
        l2.fill(0x2B);
        l2[..3].copy_from_slice(&[0x01, 0x06, ((b.frame / 51) % 8) as u8]);
        true
    }
    fn ul(&mut self, _: &mut Effects, _: &UmBlock, _: &L2Block) {}
    fn rach(&mut self, _: &mut Effects, _: u16, f: u32, _: u8) {
        self.0.lock().unwrap().push(f);
    }
}

/// The TCs of the BCCH blocks posted to the MCU (`RECEIVED_BLOCK` of logical channel 0x50) since the last call.
fn bcch_tcs(b: &mut Bench) -> Vec<u8> {
    let mut tcs = Vec::new();
    while let Some(m) = b.mcu_read() {
        if m[3] == 0xF0 && m[9] == 0x80 && m[10] == 0x50 {
            tcs.push(m[22]);
        }
    }
    tcs
}

/// `NMEAS_INSTRUCTIONS` (0xF0/0x11) naming the serving cell asks for its SYSTEM INFORMATION 13: the next BCCH norm
/// block of TC 4 is posted, once (RH-20 04.08's MCU sends it on a GPRS cell when the BCCH it read held no SI 13, and
/// the DSP's code posts the TC 4 block). One naming another carrier reads nothing.
#[test]
fn nmeas_for_the_serving_cell_reads_si13() {
    for (arfcn, want) in [(62u16, vec![4u8]), (63, vec![])] {
        let mut b = Bench::fresh(Some(Box::new(TcAir(Arc::new(Mutex::new(Vec::new()))))));
        b.boot();
        b.configure(0x16, 0x60, 2, 0, 0, 0, 0, false); // camped, its paging block
        while b.mcu_read().is_some() {}
        let pl = [
            0x03,
            0x0D,
            0x00,
            0x00,
            0x80,
            0xCE,
            (arfcn >> 8) as u8,
            arfcn as u8,
            0x00,
            0x00,
            0x01,
            0x00,
        ];
        b.mcu_send(0xF0, 0x11, 0x03, &pl);
        b.run_frames(51 * 17);
        assert_eq!(bcch_tcs(&mut b), want, "ARFCN {arfcn}");
        b.roundtrip();
    }
}

/// A configuration held for its starting time whose timeslot move was made meanwhile (the packet idle SI 13 read issued
/// on the PDCH, applied once back on TS 0) does not move layer 1 again: the access burst's `RA_INFO` still names the
/// frame the network heard it in (a relative shift would put it a frame off). The move made at once also drops the held
/// read (`a_configuration_at_once_drops_those_waiting`): the burst's frame is right either way.
#[test]
fn a_late_configurations_move_is_not_made_again() {
    for late in [false, true] {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let mut b = Bench::fresh(Some(Box::new(TcAir(heard.clone()))));
        b.boot();
        b.configure(0x1A, 0x60, 2, 0, 0, 0, 0, false); // camped on TS 0
        b.configure(0x16, 0x60, 2, 3, 0x0753, 0, 0, true); // TS 0 -> 3
        if late {
            // the read back on TS 0 (3 -> 0, the frame offset 1), held 60 frames
            let at = ((b.now / TPF) as u32 + 60) % 42_432;
            let mut c = [0u8; 44];
            c[..9].copy_from_slice(&[0x04, 0x0D, 0x05, 0x02, 0x0C, 0x35, 0x00, 0x50, 0x50]);
            c[11] = 0x3E;
            c[12] = 0x44;
            c[14] = (at >> 8) as u8;
            c[15] = at as u8;
            c[19] = 0x01;
            b.mcu_send(0xF0, 0x02, 0x03, &c);
            b.run_frames(2);
        }
        b.configure(0x16, 0x60, 2, 0, 0x0C35, 0, 1, false); // 3 -> 0 now
        b.run_frames(80); // the held read, if any, applies
        while b.mcu_read().is_some() {}
        let rq = (b.now / TPF) as u32 % 65_536 + 5;
        b.mcu_send(0xF0, 0x0C, 0x03, &[0x00, 0x00, 0x78, 0x6A, 0x00, 0x00]);
        let m = b.mcu_wait(0xF0, 0x84, 300).expect("RA_INFO");
        let f = u32::from(m[11]) << 16 | u32::from(m[12]) << 8 | u32::from(m[13]);
        let got = *heard.lock().unwrap().last().expect("the burst heard");
        assert_eq!(f, got, "late {late}: RA_INFO names the burst's frame (asked at {rq})");
        b.roundtrip();
    }
}
