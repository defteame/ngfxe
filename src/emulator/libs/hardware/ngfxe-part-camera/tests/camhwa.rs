// SPDX-License-Identifier: MPL-2.0

//! The camera accelerator at its link seam, driven as the camera drivers of 04.08, 06.34 and 03.10 drive it, with no
//! UIF, no CPU and no firmware.

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_of};
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{load, save};
use ngfxe_part_camera::{
    CAMHWA_FRAME_MAX, CAMHWA_JPEG_MAX, CAMHWA_OPEN_MAX, CAMHWA_QUALITY, CamConfig, CamHwa, CamProbe, ImageScene,
    PATTERN_BARS, Scene, cam_part,
    jpeg::{self, Layout},
};

/// The RH-20 machine clock.
const HZ: u32 = 26_000_000;
/// A 16-bpp 128×96 frame.
const VIDEO_BYTES: usize = 128 * 96 * 2;

fn camera() -> CamHwa {
    camera_with(352, 288).expect("the camera builds")
}

/// The camera with a `w × h` sensor.
fn camera_with(w: u16, h: u16) -> Result<CamHwa, ResultCode> {
    let cfg = CamConfig {
        part: *cam_part("stv0900-3").expect("the part"),
        sensor_w: w,
        sensor_h: h,
        machine_hz: HZ,
    };
    CamHwa::new(&cfg, Scene::Pattern)
}

/// The device under test and the machine time.
struct Rig {
    cam: CamHwa,
    now: u64,
}

impl Rig {
    fn setup() -> Rig {
        Rig {
            cam: camera(),
            now: 1000,
        }
    }

    fn send(&mut self, b: &[u8]) {
        for &x in b {
            self.cam.command(self.now, x);
        }
    }

    /// Reads the transfer the host just started, one word per 36 ticks as the UIF paces it, waiting up to `patience`
    /// ticks for the first word. Returns the word count; `ends` counts TxEnd words.
    fn drain(&mut self, buf: &mut [u8], ends: &mut u32, patience: u64) -> usize {
        let mut n = 0;
        let give_up = self.now + patience;
        *ends = 0;
        loop {
            if let Some((b, end)) = self.cam.tx(self.now) {
                if n < buf.len() {
                    buf[n] = b;
                }
                n += 1;
                if end {
                    *ends += 1;
                }
                self.now += 36;
                continue;
            }
            if n != 0 || self.now >= give_up {
                break;
            }
            self.now += 36;
        }
        n
    }
}

/// Up to `max` bytes, one per 36 ticks, stopping at TxEnd.
fn pull(cam: &mut CamHwa, now: &mut u64, buf: &mut [u8], max: usize) -> usize {
    let mut n = 0;
    while n < max {
        let Some((b, end)) = cam.tx(*now) else { break };
        buf[n] = b;
        n += 1;
        *now += 36;
        if end {
            break;
        }
    }
    n
}

/// The viewfinder's set-up as one value.
fn viewfinder(cam: &CamHwa) -> (bool, u16, u16, u8, u32) {
    let p = cam.probe();
    (p.vf_on, p.vf_w, p.vf_h, p.vf_fmt, p.vf_bytes)
}

/// The still's set-up as one value.
fn still(cam: &CamHwa) -> (bool, u16, u16, u8) {
    let p = cam.probe();
    (p.st_set, p.st_w, p.st_h, p.st_fmt)
}

/// The still's image (waiting, length, bytes sent) as one value.
fn still_data(cam: &CamHwa) -> (bool, u32, u32) {
    let p = cam.probe();
    (p.st_have, p.st_len, p.st_pos)
}

/// The preview is the scene as the next picture shows it, and moves nothing.
#[test]
fn the_preview_is_the_scene_as_the_next_picture_shows_it_and_moves_nothing() {
    let mut cam = camera();
    let (w, h) = (88u32, 72u32);
    let mut a = vec![0u8; (w * h * 3) as usize];
    let mut b = a.clone();
    cam.preview(w, h, &mut a);
    // the test card at its first frame, as the scene renders it
    Scene::Pattern.render(0, w, h, &mut b);
    assert_eq!(a, b);
    assert!(a.iter().any(|&x| x != 0), "the test card is drawn");
    // a preview takes no picture: the reads stand
    let reads = cam.scene_reads();
    cam.preview(w, h, &mut a);
    assert_eq!(cam.scene_reads(), reads);
    // another scene in front of the lens: its picture
    let im = ImageScene::new("grey", 1, 1, vec![128, 128, 128].into_boxed_slice()).expect("a picture");
    cam.set_scene(Scene::Image(im));
    cam.preview(w, h, &mut a);
    assert!(a.iter().all(|&x| x == 128));
}

/// Nothing is heard while CE is low; `D0 AH AL VV` writes a register; CE low forgets every upload.
#[test]
fn test_power_and_registers() {
    let mut g = Rig::setup();
    g.send(&[0xD0, 0x12, 0x34, 0x56]); // CE low: not heard
    assert_eq!(g.cam.reg(0x1234), 0);
    assert_eq!(g.cam.probe().counters.n_ignored_unpowered, 4);
    g.cam.ce(true);
    g.send(&[0xD0, 0x12, 0x34, 0x56, 0xD0, 0x82, 0x0F, 0x02]);
    assert_eq!(g.cam.reg(0x1234), 0x56);
    assert_eq!(g.cam.reg(0x820F), 0x02);
    assert_eq!(g.cam.probe().counters.n_regw, 2);
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0);
    g.cam.ce(false); // the RC reset
    assert_eq!(g.cam.reg(0x1234), 0);
}

/// `1B` answers one status byte, bit 3 clear on the v3.x part.
#[test]
fn test_status() {
    let mut buf = [0u8; 4];
    let mut ends = 0;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0x1B]);
    assert_eq!(g.drain(&mut buf, &mut ends, 1000), 1);
    assert_eq!(buf[0] & 0x08, 0); // the v3.x patch unit
    assert_eq!(g.drain(&mut buf, &mut ends, 1000), 0); // one byte only
}

/// A 128×96 12-bpp viewfinder: a status byte and 18,432 bytes per transfer, TxEnd on the last, no frame before the
/// sensor has one, one frame per `17`, an abandoned transfer abandoned, no interrupt.
#[test]
fn test_viewfinder() {
    let mut buf = vec![0u8; 20000];
    let mut ends = 0;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0x40, 0x6E, 0x11, 0xA0, 0xB5, 0x2E, 0x39, 0x17]);
    let p = g.cam.probe();
    assert!(p.vf_on);
    assert_eq!((p.vf_w, p.vf_h, p.vf_bytes), (128, 96, 18432));
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0);

    // the sensor has no frame yet: a transfer started now waits for it
    let due = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert!(g.cam.tx(due - 1).is_none());
    g.now = due;
    assert_eq!(g.drain(&mut buf, &mut ends, 0), 1 + 18432);
    assert_eq!(ends, 1); // TxEnd on the frame's last byte
    assert_eq!(buf[0], g.cam.part().status);
    // row 0 starts in the white bar (235 -> nibble 0xE): R1G1 B1R2 G2B2
    for (i, &b) in buf.iter().enumerate().take(25).skip(1) {
        assert_eq!(b, 0xEE, "byte {i}");
    }
    assert_eq!(g.cam.probe().counters.n_frames_sent, 1);

    // the next frame: a bare 17, then the next transfer, one frame period on
    g.send(&[0x17]);
    assert_eq!(g.cam.probe().counters.n_vf_next, 1);
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, u64::from(HZ)), 1 + 18432);
    let frame_ticks = u64::from(g.cam.probe().frame_ticks);
    assert!(g.now >= due + frame_ticks);
    // a transfer with no frame asked for carries nothing
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, 2 * frame_ticks), 0);
    // an abandoned transfer is abandoned: nothing more comes
    g.send(&[0x17]);
    g.cam.xfer_start(g.now);
    g.now += frame_ticks;
    let mut got = 0;
    for _ in 0..100 {
        got += u32::from(g.cam.tx(g.now).is_some());
        g.now += 36;
    }
    assert_eq!(got, 100);
    g.cam.xfer_abort(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, 1000), 0);
    // the viewfinder never interrupts
    assert!(!g.cam.attention(g.now + u64::from(HZ)));
}

/// Night mode's rate (`C100 = 0B`): the viewfinder's pictures are four periods apart and twice as bright for a dark
/// scene, and a still is ready three periods later than the usual one. The usual rate, or none written, leaves both.
#[test]
fn night_mode_exposes_four_times_as_long() {
    for (rate, periods, light) in [(None, 1, 40u8), (Some(0x03), 1, 40), (Some(0x0B), 4, 80)] {
        let mut g = Rig::setup();
        let dark = ImageScene::new("dark", 1, 1, vec![40; 3].into_boxed_slice()).expect("a picture");
        g.cam.set_scene(Scene::Image(dark));
        g.cam.ce(true);
        if let Some(r) = rate {
            g.send(&[0xD0, 0xC1, 0x00, r]);
        }
        let p = g.cam.probe();
        let (frame, still) = (u64::from(p.frame_ticks), u64::from(p.still_ticks));
        let mut buf = vec![0u8; 128 * 96 * 3 + 1];
        let mut ends = 0;
        // the viewfinder in 24 bits: its first picture and the next
        for ask in [&[0xA0, 0xB5, 0x2E, 0x35, 0x17][..], &[0x17]] {
            let from = g.now;
            g.send(ask);
            g.cam.xfer_start(g.now);
            let due = g.cam.next_frame_at();
            assert!(g.cam.tx(due - 1).is_none());
            if ask.len() > 1 {
                assert_eq!(due - from, periods * frame, "rate {rate:?}");
            }
            g.now = due;
            assert_eq!(g.drain(&mut buf, &mut ends, 0), buf.len());
            assert!(buf[1..].iter().all(|&v| v == light), "rate {rate:?}");
            assert_eq!(g.cam.next_frame_at(), due + periods * frame, "rate {rate:?}");
        }
        // a raw still
        g.send(&[0xA0, 0xB4, 0x35, 0x2E, 0x14, 0x1A]);
        g.cam.xfer_start(g.now);
        let ready = g.now + still + (periods - 1) * frame;
        assert_eq!(g.cam.tx_due(), ready, "rate {rate:?}");
        assert!(g.cam.tx(ready - 1).is_none());
        g.now = ready;
        assert_eq!(g.drain(&mut buf, &mut ends, 0), buf.len());
        assert!(buf[1..].iter().all(|&v| v == light), "rate {rate:?}");
    }
}

/// A parameter block reads its size and format codes in either order.
#[test]
fn test_parameter_order() {
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB4, 0x36, 0x27, 0x14]); // 04.08
    let p = g.cam.probe();
    assert!(p.st_set);
    assert_eq!((p.st_w, p.st_fmt), (352, 0x36));
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB4, 0x27, 0x36, 0x14]); // 06.34
    let p = g.cam.probe();
    assert!(p.st_set);
    assert_eq!((p.st_h, p.st_fmt), (288, 0x36));
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0);
    // a block without a size is not a set-up
    g.send(&[0xA0, 0xB4, 0x36, 0x14]);
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 1);
}

/// The markers of a baseline JPEG; returns the SOF0 size.
fn jpeg_walk(j: &[u8]) -> Option<(u32, u32)> {
    let n = j.len();
    if n < 4 || j[0] != 0xFF || j[1] != 0xD8 || j[n - 2] != 0xFF || j[n - 1] != 0xD9 {
        return None;
    }
    let mut p = 2;
    let (mut sof, mut sos, mut dht, mut dqt) = (0, 0, 0, 0);
    let (mut w, mut h) = (0, 0);
    while p + 4 <= n {
        if j[p] != 0xFF {
            return None;
        }
        let m = j[p + 1];
        let len = (usize::from(j[p + 2]) << 8) | usize::from(j[p + 3]);
        if m == 0xC0 && p + 9 <= n {
            h = (u32::from(j[p + 5]) << 8) | u32::from(j[p + 6]);
            w = (u32::from(j[p + 7]) << 8) | u32::from(j[p + 8]);
            sof += 1;
        }
        if m == 0xC4 {
            dht += 1;
        }
        if m == 0xDB {
            dqt += 1;
        }
        if m == 0xDA {
            sos += 1;
            p += 2 + len;
            break;
        }
        p += 2 + len;
    }
    // the scan: every 0xFF is stuffed (00) or the final EOI (fill bytes too)
    let mut q = p;
    while q + 1 < n - 2 {
        if j[q] == 0xFF && j[q + 1] != 0x00 && j[q + 1] != 0xFF && j[q + 1] != 0xD9 {
            return None;
        }
        q += 1;
    }
    (sof == 1 && sos == 1 && matches!((dqt, dht), (1, 1) | (2, 4))).then_some((w, h))
}

/// `1A` takes a still and interrupts when it is ready; every `1C` + transfer is a status byte and at most 4,096 bytes;
/// the blocks make a baseline JPEG 352×288 whose last block is never 0 or 1 byte; the end interrupts once.
#[test]
fn test_still() {
    let mut jpg = vec![0u8; CAMHWA_JPEG_MAX];
    let mut buf = vec![0u8; 8192];
    let (mut ends, mut ends_total) = (0, 0);
    let mut len = 0usize;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB5, 0x2E, 0x38, 0x17]); // a viewfinder first
    g.send(&[0xA0, 0xB4, 0x36, 0x27, 0x14]);
    g.send(&[0xD0, 0x80, 0x00, 0x20, 0x1A]);
    assert!(!g.cam.probe().vf_on); // the still stops it
    let CamProbe {
        still_ticks,
        attn_ticks,
        ..
    } = g.cam.probe();
    assert!(!g.cam.attention(g.now));
    assert!(!g.cam.attention(g.now + u64::from(still_ticks) - 1));
    g.now += u64::from(still_ticks);
    assert!(g.cam.attention(g.now)); // ready
    assert!(!g.cam.attention(g.now)); // one edge, one answer
    for _ in 0..64 {
        g.send(&[0x1C]);
        g.cam.xfer_start(g.now);
        let n = g.drain(&mut buf, &mut ends, 1000);
        assert!((2..=1 + 4096).contains(&n), "a block of {n} bytes");
        if n < 2 {
            break;
        }
        assert_eq!(buf[0], g.cam.part().status);
        jpg[len..len + n - 1].copy_from_slice(&buf[1..n]);
        len += n - 1;
        ends_total += ends;
        if ends != 0 {
            break;
        }
    }
    assert_eq!(ends_total, 1);
    assert!(len % 4096 >= 2, "a last block holds FF D9");
    assert_eq!(jpeg_walk(&jpg[..len]), Some((352, 288)));
    // the end of the image: an interrupt, once, a millisecond on
    assert!(!g.cam.attention(g.now));
    g.now += u64::from(attn_ticks);
    assert!(g.cam.attention(g.now));
    assert!(!g.cam.attention(g.now + u64::from(HZ)));
    // status after the still: one byte
    g.send(&[0x1B]);
    assert_eq!(g.drain(&mut buf, &mut ends, 1000), 1);
    assert!(!g.cam.probe().st_have);
}

/// A still in the quality the host wrote to `C20D`: the phone's High, Normal and Basic (`88`, `90`, `A0`) are qualities
/// 75, 50 and 25, whose first table entry is Annex K's 16 at 1/2, 1 and 2. None written, or bit 7 clear (the `24` of
/// the 5140's image sequence), is [`CAMHWA_QUALITY`].
#[test]
fn a_still_has_the_quality_the_host_wrote() {
    let mut last = usize::MAX;
    for (scale, quality, first) in [
        (None, CAMHWA_QUALITY, 8u8),
        (Some(0x24), CAMHWA_QUALITY, 8),
        (Some(0x80), 100, 1),
        (Some(0x88), 75, 8),
        (Some(0x90), 50, 16),
        (Some(0xA0), 25, 32),
    ] {
        let mut g = Rig::setup();
        g.cam.ce(true);
        if let Some(v) = scale {
            g.send(&[0xD0, 0xC2, 0x0D, v]);
        }
        assert_eq!(g.cam.quality(), quality, "{scale:02X?}");
        g.send(&[0xA0, 0xB4, 0x27, 0x36, 0x14, 0x1A]);
        g.now += u64::from(g.cam.probe().still_ticks);
        assert!(g.cam.attention(g.now));
        g.send(&[0x1C]);
        g.cam.xfer_start(g.now);
        let mut head = [0u8; 9];
        assert_eq!(pull(&mut g.cam, &mut g.now, &mut head, 9), 9);
        // the status byte, SOI, the tables' marker and length, the first one's number and first entry
        assert_eq!(head, [0, 0xFF, 0xD8, 0xFF, 0xDB, 0, 132, 0, first], "{scale:02X?}");
        let len = g.cam.probe().st_len as usize;
        if quality < 75 {
            assert!(len < last, "a lower quality is a shorter photo");
        }
        last = len;
    }
    // every value the host can send is a quality the encoder takes
    let mut g = Rig::setup();
    g.cam.ce(true);
    for v in 0x80..=0xFF {
        g.send(&[0xD0, 0xC2, 0x0D, v]);
        assert!((1..=100).contains(&g.cam.quality()), "{v:02X}");
    }
}

/// A photo's segments are those of photos of a real 5140: both quantisation tables in one, the size with colour at half
/// width and full height, the four code tables in another (luma's DC and AC, then chroma's), the scan's head.
#[test]
fn a_photo_is_laid_out_as_a_real_phones_is() {
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB4, 0x27, 0x36, 0x14, 0x1A]);
    g.now += u64::from(g.cam.probe().still_ticks);
    assert!(g.cam.attention(g.now));
    g.send(&[0x1C]);
    g.cam.xfer_start(g.now);
    let mut head = [0u8; 1 + 2 + 134 + 19 + 420 + 14];
    let n = head.len();
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut head, n), n);
    let (tables, rest) = head[3..].split_at(134);
    assert_eq!((&tables[..5], tables[5 + 64]), (&[0xFF, 0xDB, 0, 132, 0][..], 1));
    let (size, rest) = rest.split_at(19);
    let (h, w) = (288u16.to_be_bytes(), 352u16.to_be_bytes());
    assert_eq!(size[..10], [0xFF, 0xC0, 0, 17, 8, h[0], h[1], w[0], w[1], 3]);
    assert_eq!(size[10..], [1, 0x21, 0, 2, 0x11, 1, 3, 0x11, 1]);
    let (codes, scan) = rest.split_at(420);
    assert_eq!(codes[..4], [0xFF, 0xC4, 1, 162]);
    let at = [0, 29, 29 + 179, 29 + 179 + 29].map(|k| codes[4 + k]);
    assert_eq!(at, [0x00, 0x10, 0x01, 0x11]);
    assert_eq!(scan, [0xFF, 0xDA, 0, 12, 3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
}

/// The encoder is deterministic and refuses a buffer it cannot fill and arguments out of range.
#[test]
fn test_encoder() {
    let mut rgb = [0u8; 17 * 9 * 3];
    for y in 0..9u32 {
        for x in 0..17u32 {
            let p = ((y * 17 + x) * 3) as usize;
            rgb[p] = (x * 15) as u8;
            rgb[p + 1] = (y * 28) as u8;
            rgb[p + 2] = ((x ^ y) * 9) as u8;
        }
    }
    let mut out = [0u8; 4096];
    let mut out2 = [0u8; 4096];
    let n = jpeg::encode(&rgb, 17, 9, 75, Layout::Half, &mut out);
    assert!(n > 600);
    assert_eq!(jpeg_walk(&out[..n]), Some((17, 9)));
    // deterministic, byte for byte
    assert_eq!(jpeg::encode(&rgb, 17, 9, 75, Layout::Half, &mut out2), n);
    assert_eq!(out[..n], out2[..n]);
    assert_eq!(fnv1a64_of(&out[..n]), fnv1a64_of(&out2[..n]));
    // a buffer it cannot fill, and nonsense arguments, are refused
    assert_eq!(jpeg::encode(&rgb, 17, 9, 75, Layout::Half, &mut out[..100]), 0);
    assert_eq!(jpeg::encode(&rgb, 0, 9, 75, Layout::Half, &mut out), 0);
    assert_eq!(jpeg::encode(&rgb, 17, 9, 0, Layout::Half, &mut out), 0);
    // quality moves the tables
    assert!(jpeg::encode(&rgb, 17, 9, 95, Layout::Half, &mut out2) > n);
}

/// A picture that reaches every path of the encoder: a gradient in its left third, noise in the middle (long codes, `FF`
/// bytes stuffed), black with sparse white points on the right (long runs of zeros, large DC steps).
fn busy_picture(w: u32, h: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let n = fnv1a64_of(&[x as u8, (x >> 8) as u8, y as u8, (y >> 8) as u8]);
            let px = if x < w / 3 {
                [(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8]
            } else if x < 2 * w / 3 {
                [n as u8, (n >> 8) as u8, (n >> 16) as u8]
            } else if (x + 3 * y) % 23 == 0 {
                [255, 255, 255]
            } else {
                [0, 0, 0]
            };
            rgb.extend_from_slice(&px);
        }
    }
    rgb
}

/// The encoder's bytes, pinned: three sizes (a picture smaller than one MCU, one whose edges cut an MCU both ways, the
/// CIF still) at qualities 1, 50, the camera's and 100, in each layout: each stream's length and FNV-1a.
#[test]
fn the_encoders_bytes_are_pinned() {
    let mut out = vec![0u8; CAMHWA_JPEG_MAX];
    let mut pins = |layout| {
        let mut got = Vec::new();
        for (w, h) in [(17u32, 9u32), (33, 47), (352, 288)] {
            let rgb = busy_picture(w, h);
            for q in [1, 50, CAMHWA_QUALITY, 100] {
                let n = jpeg::encode(&rgb, w, h, q, layout, &mut out);
                got.push((n, fnv1a64_of(&out[..n])));
            }
        }
        got
    };
    assert_eq!(
        pins(Layout::Half),
        [
            (612, 0xFF14_83F7_52D1_5CEB),
            (686, 0x91D0_53EF_F725_EFE8),
            (733, 0xD550_B2F7_6142_2100),
            (995, 0x7C5F_F692_C868_A3C6),
            (700, 0xB6F0_3CE8_D205_8E78),
            (1234, 0x51D3_5B80_C79B_5B72),
            (1558, 0x844E_1725_88CE_2E38),
            (4113, 0x2CCB_A0D7_069F_2ABB),
            (5528, 0x5A8A_DA7E_F374_ED93),
            (36_025, 0x4110_5659_0261_D3C5),
            (51_803, 0xA6F5_D29C_E875_DBBC),
            (169_810, 0x5E55_9204_FC53_3468),
        ],
        "the encoder's bytes moved"
    );
    assert_eq!(
        pins(Layout::Quarter),
        [
            (625, 0x2ABC_FEA8_F418_301E),
            (693, 0xD4AF_CCCD_87F2_B9F7),
            (730, 0x4B0B_1F23_D8D6_154E),
            (967, 0x62FA_5E85_3894_0ECD),
            (705, 0x6FE0_16EC_2EBC_030D),
            (1163, 0xECD7_55D4_6857_F5D7),
            (1407, 0xFED5_70A3_0239_C0B9),
            (3282, 0x7D70_18AE_8B9E_E82D),
            (4799, 0xD884_ABA0_0086_88E7),
            (31_642, 0xD10C_AB2D_D6EB_07DD),
            (44_452, 0xBB90_C719_B1C6_F70E),
            (140_956, 0xB084_F748_C68D_D0D4),
        ],
        "the encoder's bytes moved"
    );
}

/// A camera restored in the middle of a transfer (a viewfinder frame, then a block of a still) sends the rest of it,
/// and everything after, byte for byte as the original does.
#[test]
fn test_state_roundtrip() {
    let mut xa = vec![0u8; 20000];
    let mut xb = vec![0u8; 20000];
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0x40, 0x6E, 0x11, 0xA0, 0xB5, 0x2E, 0x39, 0x17]); // the viewfinder
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut xa, 5000), 5000); // a frame, part-read
    let mut twin = camera();
    round_trip_bytes("camera", &mut g.cam, &mut twin);
    let (mut ta, mut tb) = (g.now, g.now);
    let na = pull(&mut g.cam, &mut ta, &mut xa, 20000);
    let nb = pull(&mut twin, &mut tb, &mut xb, 20000);
    assert_eq!(na, 18432 + 1 - 5000);
    assert_eq!(nb, na);
    assert_eq!(xa[..na], xb[..na]);

    // a still, and a block of it half-read
    g.now = ta;
    g.send(&[0xA0, 0xB4, 0x36, 0x27, 0x14]);
    g.send(&[0xD0, 0x80, 0x00, 0x20, 0x1A]);
    g.now += u64::from(g.cam.probe().still_ticks);
    assert!(g.cam.attention(g.now));
    g.send(&[0x1C]);
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut xa, 700), 700);
    round_trip_bytes("camera", &mut g.cam, &mut twin);
    let (mut ta, mut tb) = (g.now, g.now);
    let (mut total_a, mut total_b) = (0, 0);
    let (mut ha, mut hb) = (FNV1A64_OFFSET, FNV1A64_OFFSET);
    for _ in 0..64 {
        let ka = pull(&mut g.cam, &mut ta, &mut xa, 20000);
        let kb = pull(&mut twin, &mut tb, &mut xb, 20000);
        assert_eq!(ka, kb);
        ha = fnv1a64(ha, &xa[..ka]);
        hb = fnv1a64(hb, &xb[..kb]);
        total_a += ka;
        total_b += kb;
        if !g.cam.probe().st_have || ka == 0 {
            break;
        }
        g.cam.command(ta, 0x1C);
        g.cam.xfer_start(ta);
        twin.command(tb, 0x1C);
        twin.xfer_start(tb);
    }
    assert!(total_a > 700);
    assert_eq!(total_a, total_b);
    assert_eq!(ha, hb);
    assert_eq!(twin.probe().st_pos, g.cam.probe().st_pos);
}

/// The phone's own YCbCr → RGB (04.08 `0x0143B4EC`, 06.34 `0x010C46A8`), ×1024.
fn phone_rgb(y: i32, cb: i32, cr: i32) -> (i32, i32, i32) {
    let (u, v) = (cb - 128, cr - 128);
    (
        y + (1648 * v) / 1024,
        y - (400 * u + 816 * v) / 1024,
        y + (2064 * u) / 1024,
    )
}

fn near(a: i32, b: i32) -> bool {
    a - b <= 5 && b - a <= 5
}

/// The video viewfinder (`C105 = 4` in place of a format code) is 16-bpp YCbCr 4:2:2 that the phone's converter turns
/// back into the scene's colours; a format code in the block wins over the register.
#[test]
fn test_video() {
    let mut buf = vec![0u8; VIDEO_BYTES + 16];
    let mut ends = 0;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0x6E, 0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x17]);
    let p = g.cam.probe();
    assert!(p.vf_on);
    assert_eq!(g.cam.reg(0xC105), 0x04);
    assert_eq!(
        (p.vf_fmt, p.vf_w, p.vf_h, p.vf_bytes as usize),
        (0x34, 128, 96, VIDEO_BYTES)
    );
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, 0), 1 + VIDEO_BYTES); // 24,577
    assert_eq!(ends, 1);
    assert_eq!(buf[0], g.cam.part().status);
    // row 0 crosses the bars, 16 pixels each: a pair inside each, one colour (Y0 = Y1), is the bar's colour again
    // through the phone's converter
    for (k, bar) in PATTERN_BARS.iter().enumerate() {
        let q = &buf[1 + (k * 16 + 6) * 2..];
        assert_eq!(q[0], q[2]);
        let (r, g2, b) = phone_rgb(i32::from(q[0]), i32::from(q[1]), i32::from(q[3]));
        assert!(
            near(r, i32::from(bar[0])) && near(g2, i32::from(bar[1])) && near(b, i32::from(bar[2])),
            "bar {k}: {r} {g2} {b}"
        );
    }
    // row 70 is the grey ramp: no colour, and brighter to the right
    let row = &buf[1 + 70 * 128 * 2..];
    for x in (0..128).step_by(2) {
        assert_eq!(row[x * 2 + 1], 128);
        assert_eq!(row[x * 2 + 3], 128);
    }
    assert!(row[0] < 8 && row[127 * 2] > 247);

    // C105 written before the block is not the block's format ...
    g.send(&[0xD0, 0xC1, 0x05, 0x04, 0xA0, 0xB5, 0x2E, 0x17]);
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 1);
    // ... and a format code in the block wins over it
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x38, 0x17]);
    let p = g.cam.probe();
    assert_eq!((p.vf_fmt, p.vf_bytes), (0x38, 18432));
    // only 4 there is a format the model knows
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x03, 0x17]);
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 2);
}

/// The video viewfinder's frames as its host asks for them.
#[test]
fn test_video_sequence() {
    let mut a = vec![0u8; VIDEO_BYTES + 16];
    let mut b = vec![0u8; VIDEO_BYTES + 16];
    let mut ends = 0;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x17]);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut a, &mut ends, 0), 1 + VIDEO_BYTES);
    for _ in 0..3 {
        g.cam.xfer_start(g.now); // the task's UICR <- 2
        g.send(&[0x17]);
        g.now += u64::from(HZ / 20);
        assert!(g.cam.tx(g.now).is_none()); // the DMA: nothing
        g.now += 72;
        g.cam.xfer_start(g.now); // cam_arm_xfer's UICR <- 2
        assert_eq!(g.drain(&mut b, &mut ends, u64::from(HZ)), 1 + VIDEO_BYTES);
        assert_eq!(ends, 1);
        assert_eq!(b[0], g.cam.part().status);
        // the white bar, in place: Y 235, Cb 128, Y 235, Cr 128
        assert_eq!(&b[1..5], &[235, 128, 235, 128]);
    }
    let c = g.cam.probe().counters;
    assert_eq!((c.n_vf_frames, c.n_frames_sent, c.n_vf_restart), (4, 4, 0));

    // a transfer started again part-way through a frame (a retry after a timeout re-arms with no `17`, cam_next_block
    // 0x01393D94) sends that frame again from its status byte, at once
    g.send(&[0x17]);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut a, 1000), 1000);
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut b, &mut ends, 0), 1 + VIDEO_BYTES);
    assert_eq!(a[..1000], b[..1000]);
    assert_eq!(g.cam.probe().counters.n_vf_frames, 5); // not captured again
    assert_eq!(g.cam.probe().counters.n_vf_restart, 1);
    // ... and a frame read whole is spent
    g.cam.xfer_start(g.now);
    let frame_ticks = u64::from(g.cam.probe().frame_ticks);
    assert_eq!(g.drain(&mut b, &mut ends, 2 * frame_ticks), 0);

    // 06.34 (0x01224409): a transfer started again part-way through a frame, then the video block again. Its `17` ends
    // the transfer in flight, so the DMA started before the next start takes nothing, and the new frame comes whole and
    // in place.
    g.send(&[0x17]);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut a, 500), 500);
    g.cam.xfer_start(g.now);
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x17]);
    assert!(g.cam.tx(g.now + u64::from(HZ)).is_none());
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut b, &mut ends, u64::from(HZ)), 1 + VIDEO_BYTES);
    assert!(b[0] == g.cam.part().status && b[1] == 235 && b[2] == 128);
    assert_eq!(ends, 1);
}

/// A frame held for a restart (its first bytes taken, the transfer then abandoned) is saved whole, and the restored
/// camera sends it again as the original does.
#[test]
fn test_video_state() {
    let mut xa = vec![0u8; VIDEO_BYTES + 16];
    let mut xb = vec![0u8; VIDEO_BYTES + 16];
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x17]);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut xa, 100), 100);
    g.cam.xfer_abort(g.now);
    assert!(g.cam.vf_ready());
    let mut twin = camera();
    round_trip_bytes("camera", &mut g.cam, &mut twin);
    assert!(twin.vf_ready());
    let (mut ta, mut tb) = (g.now, g.now);
    g.cam.xfer_start(ta);
    twin.xfer_start(tb);
    let na = pull(&mut g.cam, &mut ta, &mut xa, VIDEO_BYTES + 16);
    let nb = pull(&mut twin, &mut tb, &mut xb, VIDEO_BYTES + 16);
    assert_eq!(na, 1 + VIDEO_BYTES);
    assert_eq!(nb, na);
    assert_eq!(xa[..na], xb[..na]);
    assert_eq!(twin.probe().counters.n_vf_frames, 1);
}

/// The camera builds with a 640 × 480 sensor and none larger: a pixel wider or taller is refused.
#[test]
fn test_vga_sensor() {
    let cam = camera_with(640, 480).expect("a VGA sensor builds");
    assert_eq!(cam.sensor(), (640, 480));
    assert_eq!(CAMHWA_FRAME_MAX, 640 * 480 * 3);
    for (w, h) in [(641, 480), (640, 481), (800, 600), (1280, 1024)] {
        assert_eq!(camera_with(w, h).err(), Some(ResultCode::ErrInval), "{w}x{h}");
    }
    // the sizes between CIF and VGA build too (the buffers are the sensor's)
    assert!(camera_with(480, 360).is_ok());
    assert!(camera_with(352, 288).is_ok());
}

/// Takes a still of format `fmt` at size code `size` and reads it whole, block by block; returns its bytes.
fn take_still(g: &mut Rig, size: u8, fmt: u8) -> Vec<u8> {
    let mut buf = vec![0u8; 4097];
    let mut ends = 0;
    let mut out = Vec::new();
    g.send(&[0xA0, 0xB4, size, fmt, 0x14, 0x1A]);
    g.now += u64::from(g.cam.probe().still_ticks);
    assert!(g.cam.attention(g.now), "the still of code {size:02X} is ready");
    for _ in 0..64 {
        g.send(&[0x1C]);
        g.cam.xfer_start(g.now);
        let n = g.drain(&mut buf, &mut ends, 1000);
        assert!((2..=1 + 4096).contains(&n), "a block of {n} bytes");
        out.extend_from_slice(&buf[1..n]);
        if ends != 0 {
            break;
        }
    }
    g.now += u64::from(g.cam.probe().attn_ticks);
    assert!(g.cam.attention(g.now), "the end of the still of code {size:02X}");
    out
}

/// A VGA camera answers the size codes as the 3220's size table names them (03.30 `0x017AB960`, 04.94
/// `0x017D15F8`): the 128 × 96 12-bpp viewfinder is a status byte and 18,432 bytes with the test card's white bar
/// first, `2C` the 320 × 240 one of 115,200 bytes, `2D` the 160 × 120 one of 28,800, the 16-bpp video frame 24,576
/// bytes in the white bar's YCbCr. Every picture is cut and scaled from the sensor's 640 × 480.
#[test]
fn test_vga_sizes() {
    let mut buf = vec![0u8; 120_000];
    let mut ends = 0;
    let mut g = Rig {
        cam: camera_with(640, 480).expect("a VGA sensor"),
        now: 1000,
    };
    g.cam.ce(true);
    g.send(&[0x40, 0x6E, 0x11, 0xA0, 0xB5, 0x2E, 0x39, 0x17]);
    assert_eq!(viewfinder(&g.cam), (true, 128, 96, 0x39, 18432));
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, 0), 1 + 18432);
    assert_eq!(ends, 1);
    for (i, &b) in buf.iter().enumerate().take(25).skip(1) {
        assert_eq!(b, 0xEE, "byte {i}");
    }
    for (code, w, h) in [(0x2C, 320, 240), (0x2D, 160, 120)] {
        g.send(&[0xA0, 0xB5, code, 0x38, 0x17]);
        let bytes = w * h * 3 / 2;
        assert_eq!(viewfinder(&g.cam), (true, w as u16, h as u16, 0x38, bytes as u32));
        g.now = g.cam.next_frame_at();
        g.cam.xfer_start(g.now);
        assert_eq!(g.drain(&mut buf, &mut ends, u64::from(HZ)), 1 + bytes, "{w}x{h}");
        assert_eq!(ends, 1);
        assert_eq!(&buf[1..4], &[0xEE, 0xEE, 0xEE], "{w}x{h}: the white bar first");
    }
    g.send(&[0xA0, 0xB5, 0x2E, 0xD0, 0xC1, 0x05, 0x04, 0x17]);
    assert_eq!(viewfinder(&g.cam), (true, 128, 96, 0x34, 24576));
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, u64::from(HZ)), 1 + 24576);
    assert_eq!(&buf[1..5], &[235, 128, 235, 128]);
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0); // no code unknown
}

/// A VGA camera's stills at every size the 3220 asks for (`A0 B4 <size> 36 14`): `27` a baseline JPEG 640 × 480, `24`
/// 320 × 240, `25` 160 × 120, `26` 128 × 96, each in 4,096-byte blocks, its last never 0 or 1 byte, the end interrupt
/// once.
#[test]
fn test_vga_stills() {
    let mut g = Rig {
        cam: camera_with(640, 480).expect("a VGA sensor"),
        now: 1000,
    };
    g.cam.ce(true);
    for (code, w, h) in [(0x27, 640, 480), (0x24, 320, 240), (0x25, 160, 120), (0x26, 128, 96)] {
        let jpg = take_still(&mut g, code, 0x36);
        assert!(jpg.len() % 4096 >= 2, "{w}x{h}: a last block holds FF D9");
        assert_eq!(jpeg_walk(&jpg), Some((w, h)), "code {code:02X}");
        assert_eq!(still(&g.cam), (true, w as u16, h as u16, 0x36));
        assert!(!g.cam.attention(g.now + u64::from(HZ)));
    }
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0); // no code unknown
    assert_eq!(g.cam.probe().counters.n_stills, 4); // four stills
}

/// With the scale left open (`24`, the 5140's image sequence) a photo stays within [`CAMHWA_OPEN_MAX`] bytes: one just
/// below it is the photo made with no scale written, byte for byte, and a larger one comes out coarser. A named scale
/// keeps its quality, however large the photo.
#[test]
fn a_photo_with_its_scale_left_open_stays_within_its_room() {
    // noise in the upper rows, grey below
    let photo = |rows: usize, scale: Option<u8>| {
        let noisy = rows * 640 * 3;
        let rgb: Vec<u8> = (0..640 * 480 * 3u32)
            .map(|k| {
                if (k as usize) < noisy {
                    fnv1a64_of(&k.to_le_bytes()) as u8
                } else {
                    128
                }
            })
            .collect();
        let mut g = Rig {
            cam: camera_with(640, 480).expect("a VGA sensor"),
            now: 1000,
        };
        let grain = ImageScene::new("grain", 640, 480, rgb.into_boxed_slice()).expect("a picture");
        g.cam.set_scene(Scene::Image(grain));
        g.cam.ce(true);
        if let Some(v) = scale {
            g.send(&[0xD0, 0xC2, 0x0D, v]);
        }
        take_still(&mut g, 0x27, 0x36)
    };
    // the first entry of the first table: Annex K's 16 at the photo's scale
    let scale = |jpg: &[u8]| jpg[7];
    let (below, above) = (224, 232);
    let usual = photo(below, None);
    assert!(
        (CAMHWA_OPEN_MAX - 4096..=CAMHWA_OPEN_MAX).contains(&usual.len()),
        "{}",
        usual.len()
    );
    assert!(photo(below, Some(0x24)) == usual, "just below: the same photo");
    let (large, held) = (photo(above, Some(0x88)), photo(above, Some(0x24)));
    assert!(large.len() > CAMHWA_OPEN_MAX, "{}", large.len());
    assert_eq!(scale(&large), 8);
    assert!(held.len() <= CAMHWA_OPEN_MAX, "{}", held.len());
    assert!(scale(&held) > 8);
    assert_eq!(jpeg_walk(&held), Some((640, 480)));
    // noise all over
    assert!(photo(480, Some(0x24)).len() <= CAMHWA_OPEN_MAX);
}

/// A CIF camera answers `27` with 352 × 288, `24`/`2C` with 176 × 144, `26`/`2E` with 128 × 96, and the quarter codes
/// `25`/`2D`, which no CIF build sends, with 88 × 72.
#[test]
fn test_cif_quarter() {
    let mut buf = vec![0u8; 20_000];
    let mut ends = 0;
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB5, 0x2D, 0x39, 0x17]);
    assert_eq!(viewfinder(&g.cam), (true, 88, 72, 0x39, 9504));
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(g.drain(&mut buf, &mut ends, 0), 1 + 9504);
    assert_eq!(ends, 1);
    for (code, w, h) in [(0x27, 352, 288), (0x24, 176, 144), (0x25, 88, 72), (0x26, 128, 96)] {
        let jpg = take_still(&mut g, code, 0x36);
        assert_eq!(jpeg_walk(&jpg), Some((w, h)), "code {code:02X}");
    }
    assert_eq!(g.cam.probe().counters.n_unknown_cmd, 0); // no code unknown
}

/// A raw still the host takes in one transfer (the 3220's portrait photo, `A0 B4 26 34 14 1A`): the transfer started
/// right after `1A` waits for the exposure, then carries a status byte and all 24,576 bytes of the 128 × 96 16-bpp
/// picture, TxEnd on the last, and no interrupt is raised for it, ready or ended; `1B` then answers its one byte. A raw
/// still no transfer waits for (one too large for the host's buffer) interrupts when ready and goes by `1C` blocks.
#[test]
fn test_raw_still_one_transfer() {
    let mut buf = vec![0u8; 30_000];
    let mut ends = 0;
    let mut g = Rig {
        cam: camera_with(640, 480).expect("a VGA sensor"),
        now: 1000,
    };
    g.cam.ce(true);
    g.send(&[0xA0, 0xB4, 0x26, 0x34, 0x14, 0x1A]);
    assert_eq!(still(&g.cam), (true, 128, 96, 0x34));
    g.cam.xfer_start(g.now);
    let ready = g.now + u64::from(g.cam.probe().still_ticks);
    assert_eq!(g.cam.tx_due(), ready);
    assert_eq!(g.cam.tx(g.now), None, "nothing before the exposure ends");
    assert_eq!(g.cam.attention_due(), ready);
    g.now = ready;
    assert_eq!(g.drain(&mut buf, &mut ends, 0), 1 + VIDEO_BYTES);
    assert_eq!(ends, 1);
    assert_eq!(buf[0], g.cam.part().status);
    assert_eq!(&buf[1..5], &[235, 128, 235, 128], "the white bar's YCbCr first");
    assert_eq!(still_data(&g.cam), (true, VIDEO_BYTES as u32, VIDEO_BYTES as u32));
    assert!(!g.cam.attention(g.now + u64::from(HZ)), "no interrupt, ready or ended");
    assert_eq!(g.cam.attention_due(), u64::MAX);
    g.send(&[0x1B]);
    assert_eq!(g.drain(&mut buf, &mut ends, 1000), 1);
    assert!(!g.cam.probe().st_have);
    assert_eq!(g.cam.probe().counters.n_attn, 0); // interrupts

    // the same still with no transfer waiting: ready interrupts, then `1C` blocks
    g.send(&[0xA0, 0xB4, 0x26, 0x34, 0x14, 0x1A]);
    g.now += u64::from(g.cam.probe().still_ticks);
    assert!(g.cam.attention(g.now));
    let mut got = 0;
    for _ in 0..8 {
        g.send(&[0x1C]);
        g.cam.xfer_start(g.now);
        let n = g.drain(&mut buf, &mut ends, 1000);
        assert!((2..=1 + 4096).contains(&n), "a block of {n} bytes");
        got += n - 1;
        if ends != 0 {
            break;
        }
    }
    assert_eq!(got, VIDEO_BYTES);
    assert!(
        !g.cam.attention(g.now + u64::from(HZ)),
        "a raw still's end raises nothing"
    );
}

/// A VGA camera's `camera` section has the CIF camera's length and differs in the sensor's two facts: the buffers are
/// not state. Restored mid-still, it sends the rest as the original does; loaded onto a CIF camera, it is refused by
/// the sensor's facts.
#[test]
fn test_vga_state() {
    let (mut vga, mut cif) = (camera_with(640, 480).expect("VGA"), camera());
    let (sv, sc) = (
        save("camera", &mut vga).expect("save"),
        save("camera", &mut cif).expect("save"),
    );
    assert_eq!(sv.len(), sc.len());
    assert_ne!(sv, sc);
    assert!(
        load("camera", &mut cif, &sv).is_err(),
        "a VGA camera's state on a CIF camera"
    );

    let mut xa = vec![0u8; 20000];
    let mut xb = vec![0u8; 20000];
    let mut g = Rig { cam: vga, now: 1000 };
    g.cam.ce(true);
    g.send(&[0xA0, 0xB4, 0x36, 0x27, 0x14, 0x1A]);
    g.now += u64::from(g.cam.probe().still_ticks);
    assert!(g.cam.attention(g.now));
    g.send(&[0x1C]);
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut xa, 700), 700);
    let mut twin = camera_with(640, 480).expect("VGA");
    round_trip_bytes("camera", &mut g.cam, &mut twin);
    let block = g.cam.probe().st_len.min(4096) as usize; // the first block's data bytes
    let (mut ta, mut tb) = (g.now, g.now);
    let na = pull(&mut g.cam, &mut ta, &mut xa, 20000);
    let nb = pull(&mut twin, &mut tb, &mut xb, 20000);
    assert_eq!(na, 1 + block - 700);
    assert_eq!(nb, na);
    assert_eq!(xa[..na], xb[..na]);
    assert_eq!(still_data(&twin), still_data(&g.cam));
}

/// The report's lines.
#[test]
fn the_report_is_the_recorded_one() {
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0xA0, 0xB5, 0x2E, 0x39, 0x17, 0x99]);
    let mut s = String::new();
    g.cam.report(&mut s).unwrap();
    assert_eq!(
        s,
        "camera    stv0900-3, sensor 352x288, scene pattern: powered; commands=6 (register writes 0, unknown 1 -- see \
         last_unknown, unpowered 0)\n\
         camera    viewfinder starts=1 next=0 frames=0 (read whole 0, restarted 0; 128x96 fmt 0x39)  stills=0 blocks=0  \
         status=0  interrupts=0  transfers=0 aborted=0  bytes=0\n\
         camera    last unknown command 0x99\n"
    );
}

/// A transfer restarted on a frame not yet read whole sends the held frame at once, and `tx_due` says it is due now.
#[test]
fn a_restart_on_a_held_frame_is_due_at_once() {
    let mut buf = vec![0u8; 200];
    let mut g = Rig::setup();
    g.cam.ce(true);
    g.send(&[0x40, 0x6E, 0x11, 0xA0, 0xB5, 0x2E, 0x39, 0x17]);
    g.now = g.cam.next_frame_at();
    g.cam.xfer_start(g.now);
    assert_eq!(pull(&mut g.cam, &mut g.now, &mut buf, 100), 100);
    let next = g.cam.next_frame_at();
    assert!(next > g.now + 1000);
    g.cam.xfer_abort(g.now);
    g.cam.xfer_start(g.now);
    assert_eq!(g.cam.probe().counters.n_vf_restart, 1);
    let due = g.cam.tx_due();
    assert_eq!(
        g.cam.tx(g.now).map(|(b, _)| b),
        Some(g.cam.part().status),
        "tx answers at once"
    );
    assert!(
        due <= g.now,
        "tx_due {due} at {} (the sensor's next frame at {next})",
        g.now
    );
}
