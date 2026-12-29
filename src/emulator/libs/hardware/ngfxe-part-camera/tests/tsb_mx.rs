// SPDX-License-Identifier: MPL-2.0

//! The 7610's camera module as its driver (4.0421.4's `camxpdd.pdd`) drives it: its identity and registers over the
//! bus, the picture register's sizes, the header's count, the JPEG stream as the driver's scan takes it back, the test
//! picture, and the section's round trip.

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_state::{load, save};
use ngfxe_part_camera::exposure::Exposure;
use ngfxe_part_camera::tsb_mx::{
    ADDRESS, FILL, FULL, Format, HEADER, IDENTITY, TsbMx, WHOLE, escape, magnified, reg, stuffed,
};
use ngfxe_part_camera::{ImageScene, Scene};

/// The driver's register write (`0x503E3D48`): the part's address, the register, the values.
fn write(s: &mut TsbMx, r: usize, v: &[u8]) -> bool {
    let fx = &mut Effects::default();
    s.addressed(ADDRESS, false, fx) && s.written(r as u8, fx) && v.iter().all(|b| s.written(*b, fx))
}

/// The driver's register read (`0x503E3DE4`): the register named in a write a stop ends, then a read of `n` bytes.
fn read(s: &mut TsbMx, r: usize, n: usize) -> Option<Vec<u8>> {
    let fx = &mut Effects::default();
    (s.addressed(ADDRESS, false, fx) && s.written(r as u8, fx) && s.addressed(ADDRESS, true, fx))
        .then(|| (0..n).map(|_| s.read()).collect())
}

fn on(scene: Scene) -> TsbMx {
    let mut s = TsbMx::new(scene);
    s.enable(true);
    s
}

/// A picture of one colour.
fn plain(rgb: [u8; 3]) -> Scene {
    let px: Vec<u8> = rgb.iter().copied().cycle().take(4 * 3 * 3).collect();
    Scene::Image(ImageScene::new("plain", 4, 3, px.into()).expect("its pixels fill it"))
}

/// The driver's scan of a JPEG picture's payload (`0x503E3BB8`): up to three fills off the end and its own `FF 00 00`
/// written there, then the bytes copied but for each fill after an escape's end, until an escape's end with `00` after
/// it; the length is the bytes copied less one.
fn unstuffed(payload: &[u8]) -> Vec<u8> {
    let mut p = payload.to_vec();
    let mut end = p.len();
    for _ in 0..3 {
        if end > 0 && p[end - 1] == FILL {
            end -= 1;
        }
    }
    p.truncate(end);
    p.extend([0xFF, 0, 0]);
    let mut out = Vec::new();
    let (mut p2, mut p1) = (0u8, 0u8);
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        i += 1;
        if c == 0 && escape(p2, p1) {
            match p[i] {
                FILL => {
                    out.push(c);
                    (p2, p1) = (c, FILL);
                    i += 1;
                    continue;
                }
                0 => break,
                _ => {}
            }
        }
        out.push(c);
        (p2, p1) = (p1, c);
    }
    out.pop();
    out
}

#[test]
fn it_answers_its_identity_while_on() {
    let mut s = TsbMx::new(Scene::Pattern);
    assert_eq!(read(&mut s, reg::ID, 1), None, "off, it answers nothing");
    s.enable(true);
    // the driver's power-up: register 2 written, then the identity read
    assert!(write(&mut s, 0x02, &[0]));
    assert_eq!(read(&mut s, reg::ID, 1), Some(vec![IDENTITY]));
    const { assert!(IDENTITY <= 0x52, "the driver's first tables") };
    // its identity and the stream's registers are its own; another register reads back what was written
    assert!(write(&mut s, reg::ID, &[0xFF]) && write(&mut s, reg::STATE, &[0xFF]) && write(&mut s, 0x10, &[0x5A]));
    assert_eq!(read(&mut s, reg::ID, 1), Some(vec![IDENTITY]));
    assert_eq!(read(&mut s, reg::STATE, 1), Some(vec![0]));
    // the self-test's complement (`0x503E1368`)
    assert!(write(&mut s, 0x10, &[!0x5A]));
    assert_eq!(read(&mut s, 0x10, 1), Some(vec![0xA5]));
    assert!(!s.addressed(0x50, false, &mut Effects::default()));
    // switched off and on, it starts again
    s.enable(false);
    s.enable(true);
    assert_eq!(read(&mut s, 0x10, 1), Some(vec![0]));
}

/// The driver's bank read after power-up (`0x503E0BAC`): `0xEA` registers from register 1 in one read, each what was
/// written, a write's run filling the registers after its first.
#[test]
fn a_run_fills_and_a_read_takes_the_registers_in_turn() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, 0x22, &[0x81, 0x36, 0x54, 0xC0, 0x00]));
    let bank = read(&mut s, 0x01, 0xEA).expect("it answers");
    assert_eq!(bank[0], IDENTITY);
    assert_eq!(bank[0x21..0x26], [0x81, 0x36, 0x54, 0xC0, 0x00]);
    assert_eq!(bank.len(), 0xEA);
}

/// The driver's formats, each with the value it writes to register 4 and the length it wants (`0x503E5574`).
#[test]
fn the_picture_register_names_the_drivers_pictures() {
    let mut s = on(Scene::Pattern);
    assert_eq!(s.picture(), None, "no picture until one is named");
    for (code, size, len) in [
        (0x23u8, (160, 120), 0x962C),
        (0x2B, (160, 120), 0x962C),
        (0x22, (320, 240), 0x2582C),
        (0x21, (640, 480), 0x9602C),
        (0x24, (128, 96), 0x602C),
        (0x26, (176, 144), 0xC62C),
        (0x25, (352, 288), 0x3182C),
    ] {
        assert!(write(&mut s, reg::PICTURE, &[code]));
        assert_eq!(s.picture(), Some((size, Format::Yuv422)));
        assert_eq!(s.frame().len(), len, "{code:#04X}");
    }
    assert!(write(&mut s, reg::PICTURE, &[0x60]));
    assert_eq!(s.picture(), Some((FULL, Format::Jpeg)));
    assert_eq!(s.full(), FULL);
    // the 7710's driver has bits 5 and 4 at 0 (its `0x502E0104` and `0x502E1154`)
    assert!(write(&mut s, reg::PICTURE, &[0x03]));
    assert_eq!(
        (s.picture(), s.frame().len()),
        (Some(((160, 120), Format::Yuv422)), 0x962C)
    );
    assert!(write(&mut s, reg::PICTURE, &[0x40]));
    assert_eq!((s.picture(), s.full()), (Some((WHOLE, Format::Jpeg)), WHOLE));
    s.enable(false);
    s.enable(true);
    assert_eq!((s.picture(), s.frame().len()), (None, 0), "none named after a start");
}

/// The header's count as the driver reads it (`0x503E375C`): bytes 3, 2 and 1, seven bits each.
#[test]
fn the_header_counts_the_pictures() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, reg::PICTURE, &[0x24]));
    for k in 0..300u32 {
        let f = s.frame();
        let n = u32::from(f[3] & 0x7F) << 14 | u32::from(f[2] & 0x7F) << 7 | u32::from(f[1] & 0x7F);
        assert_eq!(n, k);
        assert!(f[0] == 0 && f[4..HEADER].iter().all(|b| *b == 0));
        s.pass_frame();
    }
}

/// The fills the driver's scan takes out: after `FF 00`, after the scan's other escapes, nowhere else, and to the end
/// of the word.
#[test]
fn the_stream_is_filled_where_the_scan_looks() {
    let cases: [(&[u8], &[u8]); 4] = [
        (
            &[0xFF, 0x00, 0x00, 0x12],
            &[0xFF, 0x00, FILL, 0x00, 0x12, FILL, FILL, FILL],
        ),
        (
            &[0xFE, 0x01, 0x00, 0x12],
            &[0xFE, 0x01, 0x00, FILL, 0x12, FILL, FILL, FILL],
        ),
        (&[0xFF, 0xDB, 0x00, 0x43], &[0xFF, 0xDB, 0x00, 0x43]),
        (&[0x00, 0x00, 0xFF, 0xD9], &[0x00, 0x00, 0xFF, 0xD9]),
    ];
    for (jpeg, sent) in cases {
        let mut out = Vec::new();
        stuffed(jpeg, &mut out);
        assert_eq!(out, sent, "{jpeg:02X?}");
    }
    // any stream that ends as a JPEG stream does comes back whole
    let mut x = 0x1234_5678u32;
    for len in [2usize, 3, 4, 5, 100, 4097] {
        let mut jpeg: Vec<u8> = (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                // a stream rich in FF and 00
                [0x00, 0xFF, x as u8, 0x01][(x >> 8) as usize % 4]
            })
            .collect();
        jpeg.extend([0xFF, 0xD9]);
        let mut out = Vec::new();
        stuffed(&jpeg, &mut out);
        assert_eq!(out.len() % 4, 0);
        assert_eq!(unstuffed(&out), jpeg, "{len}");
    }
}

/// A JPEG picture: the header, the stream as the driver takes it back, a whole JPEG of the full size, its length and
/// state in the registers the driver reads after it (`0x503E3780`).
#[test]
fn a_jpeg_picture_tells_its_length() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, reg::PICTURE, &[0x60]));
    let f = s.frame();
    assert_eq!(f.len() % 4, 0);
    let jpeg = unstuffed(&f[HEADER..]);
    assert_eq!(
        (&jpeg[..2], &jpeg[jpeg.len() - 2..]),
        (&[0xFF, 0xD8][..], &[0xFF, 0xD9][..])
    );
    let told = read(&mut s, reg::LENGTH, 5).expect("it answers");
    assert_eq!(
        usize::from(told[0]) << 16 | usize::from(told[1]) << 8 | usize::from(told[2]),
        jpeg.len()
    );
    assert_eq!(told[4] & 0xC0, 0xC0, "both bits the driver wants");
    assert_eq!(told_size(&jpeg), FULL);
    // a coarser step makes a shorter stream
    assert!(write(&mut s, reg::QUALITY, &[4]));
    let coarse = unstuffed(&s.frame()[HEADER..]);
    assert!(coarse.len() < jpeg.len());
    assert_eq!(s.scene_reads(), 2);
    // the 7710's, of all the sensor
    assert!(write(&mut s, reg::PICTURE, &[0x40]));
    assert_eq!(told_size(&unstuffed(&s.frame()[HEADER..])), WHOLE);
}

/// The width and height in a JPEG stream's start-of-frame segment.
fn told_size(jpeg: &[u8]) -> (u32, u32) {
    let sof = jpeg
        .windows(2)
        .position(|w| w == [0xFF, 0xC0])
        .expect("a baseline frame");
    let hw = |i: usize| u32::from(jpeg[sof + i]) << 8 | u32::from(jpeg[sof + i + 1]);
    (hw(7), hw(5))
}

/// The bytes of two pixels as sent: U, Y, V, Y.
#[test]
fn the_pixels_come_as_u_y_v_y() {
    for (rgb, yuv) in [
        ([255, 255, 255], [128u8, 255, 128, 255]),
        ([0, 0, 0], [128, 0, 128, 0]),
        ([255, 0, 0], [85, 76, 255, 76]),
        ([0, 0, 255], [255, 29, 107, 29]),
    ] {
        let mut s = on(plain(rgb));
        assert!(write(&mut s, reg::PICTURE, &[0x24]));
        assert_eq!(s.frame()[HEADER..][..4], yuv, "{rgb:?}");
    }
}

/// The zoom's step shows the scene's middle larger: the driver's percentages (its lists from `0x503E5C78`: the places
/// of 200, 300, 400 and the last), to the size at which a pixel is one of the sensor's.
#[test]
fn the_zooms_step_shows_the_middle_larger() {
    for (h, step, most, percent) in [
        (120, 0, 864, 100),
        (120, 20, 864, 200),
        (120, 57, 864, 720),
        (240, 37, 864, 360),
        (480, 17, 864, 180),
        (96, 63, 864, 900),
        (144, 40, 864, 398),
        (144, 52, 864, 600),
        (288, 32, 864, 300),
        (864, 40, 864, 100),
        // the last steps of the 7710's lists
        (120, 60, 960, 800),
        (240, 40, 960, 400),
        (480, 20, 960, 200),
        (144, 55, 960, 667),
        (288, 35, 960, 333),
    ] {
        let (w, lines) = magnified(h, step, most);
        assert_eq!(w, lines * 4 / 3);
        assert!(
            (100 * lines).abs_diff(h * percent) <= h * percent / 50,
            "{h} lines at {step}: {lines}"
        );
    }
    // a scene white in its middle quarter and black around it: at twice the size nothing but white
    let px = (0..80 * 60).flat_map(|i| {
        let (x, y) = (i % 80, i / 80);
        [if (20..60).contains(&x) && (15..45).contains(&y) {
            255u8
        } else {
            0
        }; 3]
    });
    let scene = ImageScene::new("middle", 80, 60, px.collect()).expect("its pixels fill it");
    let mut s = on(Scene::Image(scene));
    assert!(write(&mut s, reg::PICTURE, &[0x23]));
    let white = |f: &[u8]| f[HEADER..].iter().skip(1).step_by(2).filter(|y| **y == 255).count();
    assert_eq!(white(&s.frame()), 80 * 60);
    assert!(write(&mut s, reg::ZOOM, &[20]));
    assert_eq!(white(&s.frame()), 160 * 120);
}

/// The night setting's `0x1D`: 3 for the large sizes, 2 for the small ones, 0 back again. A dark picture is brighter by
/// the exposure's length, four times the light being twice the value.
#[test]
fn the_longer_exposure_brightens_a_dark_picture() {
    let mut s = on(plain([40, 40, 40]));
    assert!(write(&mut s, reg::PICTURE, &[0x24]));
    for (v, exposure, y) in [
        (0u8, Exposure::Usual, 40),
        (3, Exposure::Long(4), 80),
        (2, Exposure::Long(3), 69),
        (0, Exposure::Usual, 40),
    ] {
        assert!(write(&mut s, reg::EXPOSURE, &[v]));
        assert_eq!((s.exposure(), s.frame()[HEADER + 1]), (exposure, y));
        assert_eq!(s.periods(), exposure.periods());
    }
}

/// The 7710's driver writes the 3 for any viewfinder, with bit 6 of `0x48`: a scene with light enough keeps the usual
/// 15 pictures a second, and so does the test card, at every size. Without the bit, as the 7610's has it, every
/// picture takes the four times.
#[test]
fn a_bright_scene_takes_no_longer() {
    for (scene, periods) in [
        (plain([40, 40, 40]), 4),
        (plain([200, 200, 200]), 1),
        (Scene::Pattern, 1),
    ] {
        let mut s = on(scene);
        assert!(write(&mut s, reg::LIGHT, &[0xC8]));
        assert_eq!(s.periods(), 1);
        assert!(write(&mut s, reg::EXPOSURE, &[3]));
        for size in 0..7 {
            // bit 5 has no part in it: it names the full size, whose code is 0
            assert!(write(&mut s, reg::PICTURE, &[0x20 | size]));
            assert!(write(&mut s, reg::LIGHT, &[0xC8]));
            assert_eq!(s.periods(), periods, "size {size}");
            assert!(write(&mut s, reg::LIGHT, &[0x88]));
            assert_eq!(s.periods(), 4, "size {size}");
        }
    }
}

/// The driver's test format (`42200200`): its two bytes in every pixel, no picture of the scene.
#[test]
fn the_test_picture_is_its_two_bytes() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, reg::TEST_FIRST, &[0xA5, 0xA5, 0x80]));
    assert!(write(&mut s, reg::PICTURE, &[0x21]));
    let f = s.frame();
    assert!(f.len() == 0x9602C && f[HEADER..].iter().all(|b| *b == 0xA5));
    assert_eq!(s.scene_reads(), 0);
}

#[test]
fn the_section_round_trips() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, reg::PICTURE, &[0x23]));
    s.pass_frame();
    let bytes = save("tsb_mx", &mut s).expect("saved");
    let mut back = TsbMx::new(Scene::Pattern);
    load("tsb_mx", &mut back, &bytes).expect("loaded");
    assert_eq!((back.picture(), back.on()), (s.picture(), true));
    assert_eq!(save("tsb_mx", &mut back).expect("saved"), bytes);
}
