// SPDX-License-Identifier: MPL-2.0

//! The TCM8100MD as the 6230's 05.50 drives it: its identity over the bus, the picture register's sizes and formats,
//! the test picture the interface's self-test reads, the bytes' order in a picture, and the section's round trip. Its
//! successor as the 6600's 5.53.0 does, and the module of the 9500 as its 05.22 does.

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_state::{load, save};
use ngfxe_part_camera::exposure::Exposure;
use ngfxe_part_camera::tcm8100::{ADDRESS, DARK, EXPOSURE, FULL, Format, GAIN, Module, NIGHT, cell, reg};
use ngfxe_part_camera::{ImageScene, Scene, Tcm8100};

/// The driver's register write (`0x2546C`): the part's address, the register, the value.
fn write(s: &mut Tcm8100, r: usize, v: u8) -> bool {
    let fx = &mut Effects::default();
    s.addressed(ADDRESS, false, fx) && s.written(r as u8, fx) && s.written(v, fx)
}

/// The driver's register read (`0x25482`): the register named by a write, then a read of one byte.
fn read(s: &mut Tcm8100, r: usize) -> Option<u8> {
    let fx = &mut Effects::default();
    (s.addressed(ADDRESS, false, fx) && s.written(r as u8, fx) && s.addressed(ADDRESS, true, fx)).then(|| s.read())
}

fn on(scene: Scene) -> Tcm8100 {
    let mut s = Tcm8100::new(Module::M4858009, scene);
    s.shutdown(true);
    s
}

/// A picture of one colour.
fn plain(rgb: [u8; 3]) -> Scene {
    let px: Vec<u8> = rgb.iter().copied().cycle().take(4 * 3 * 3).collect();
    Scene::Image(ImageScene::new("plain", 4, 3, px.into()).expect("its pixels fill it"))
}

#[test]
fn it_answers_its_identity_out_of_shutdown() {
    let mut s = Tcm8100::new(Module::M4858009, Scene::Pattern);
    assert_eq!(read(&mut s, reg::ID), None, "in shutdown it answers nothing");
    s.shutdown(true);
    assert_eq!(
        read(&mut s, reg::ID).map(|v| v & 0x0F),
        Some(2),
        "what the driver wants (0x254AA)"
    );
    // the identity is the part's; another register reads back what was written
    assert!(write(&mut s, reg::ID, 0xFF) && write(&mut s, 0x52, 0xA7));
    assert_eq!((read(&mut s, reg::ID), read(&mut s, 0x52)), (Some(2), Some(0xA7)));
    // another part's address is not its own
    assert!(!s.addressed(0x50, false, &mut Effects::default()));
    // a shutdown forgets
    s.shutdown(false);
    s.shutdown(true);
    assert_eq!(read(&mut s, 0x52), Some(0));
}

/// The driver's sizes and formats, each with the code it writes to register 3 (the size's table OR the format's).
#[test]
fn the_picture_register_names_the_drivers_pictures() {
    let mut s = on(Scene::Pattern);
    assert_eq!(s.picture(), None, "off until a picture is named");
    for (code, size) in [
        (0x00u8, (640, 480)),
        (0x1C, (352, 288)),
        (0x04, (320, 240)),
        (0x18, (176, 144)),
        (0x0C, (160, 120)),
        (0x20, (128, 96)),
    ] {
        for (bit, format) in [(0u8, Format::Yuv422), (2, Format::Rgb565)] {
            assert!(write(&mut s, reg::PICTURE, code | bit));
            assert_eq!(s.picture(), Some((size, format)));
            let (w, h) = size;
            assert_eq!(
                s.frame().len() as u32,
                w * (h + 1) * 2,
                "one line more than the size (0x25506)"
            );
        }
    }
    assert!(write(&mut s, reg::PICTURE, 0x3C));
    assert_eq!(s.picture(), Some((FULL, Format::Raw)));
    assert!(write(&mut s, reg::PICTURE, 0x80));
    assert_eq!((s.picture(), s.frame().len()), (None, 0));
}

/// The 6600's module as its driver starts it (5.53.0's `campdd.pdd`: `0x503E0BD8`, `0x503E0E24`): every register read,
/// the fields laid over the copy, the registers that differ written. The 9500's does the same (`0x50108FD4`,
/// `0x50108620`).
fn as_the_6600(s: &mut Tcm8100, fields: &[(usize, u8)]) {
    for &(r, v) in fields {
        if read(s, r) != Some(v) {
            assert!(write(s, r, v));
        }
    }
}

/// The 6600 sets register 3's bit 7 with every picture and gets it, the full size's too, whose code and format are 0;
/// at the rate register 2 asks for.
#[test]
fn the_successor_gives_pictures_with_bit_7_set() {
    for (code, size) in [
        (0x80u8, (640, 480)),
        (0x9C, (352, 288)),
        (0x84, (320, 240)),
        (0x98, (176, 144)),
        (0x8C, (160, 120)),
        (0xA0, (128, 96)),
    ] {
        let mut s = Tcm8100::new(Module::M4858025, Scene::Pattern);
        s.shutdown(true);
        assert_eq!(s.picture(), None, "none is named yet");
        as_the_6600(&mut s, &[(reg::PICTURE, code)]);
        assert_eq!(s.picture(), Some((size, Format::Yuv422)));
        assert_eq!(s.frames_per_second(), if size == FULL { 15 } else { 30 });
        as_the_6600(&mut s, &[(reg::RATE, 0x8D)]);
        assert_eq!(s.frames_per_second(), 15);
        // the 6230's holds its output off with the same bit
        let mut s = on(Scene::Pattern);
        assert!(write(&mut s, reg::PICTURE, code) && s.picture().is_none());
    }
}

/// The 9500's module on its parallel lines: off from its reset on, each picture named with register 3's bit 7 clear, a
/// picture its size and nothing after it, 15 a second where register 2 asks for them. The self-test asks for bit 1 of
/// the identity (`0x50109D48`) and for a VGA picture of one byte.
#[test]
fn the_parallel_module_gives_the_size_s_lines_alone() {
    let mut s = Tcm8100::new(Module::M4858041, Scene::Pattern);
    s.shutdown(true);
    assert!(write(&mut s, 0x1F, 0x40), "as the driver begins (0x50109A34)");
    assert_eq!(read(&mut s, reg::ID), Some(0x02));
    assert_eq!((s.picture(), read(&mut s, reg::PICTURE)), (None, Some(0x80)));
    // a board that knows its module's whole identity: from the reset on, and after every other
    let mut known = Tcm8100::new(Module::M4858041, Scene::Pattern).identified(0x52);
    for _ in 0..2 {
        known.shutdown(true);
        assert!(write(&mut known, reg::ID, 0));
        assert_eq!(read(&mut known, reg::ID), Some(0x52));
        known.shutdown(false);
    }
    for (code, (w, h)) in [
        (0x00u8, (640, 480)),
        (0x04, (320, 240)),
        (0x08, (320, 240)),
        (0x0C, (160, 120)),
        (0x18, (176, 144)),
        (0x1C, (352, 288)),
        (0x20, (128, 96)),
    ] {
        as_the_6600(&mut s, &[(reg::PICTURE, code), (reg::RATE, 0x8D)]);
        assert_eq!(s.picture(), Some(((w, h), Format::Yuv422)));
        assert_eq!((s.frame().len() as u32, s.frames_per_second()), (w * h * 2, 15));
        as_the_6600(&mut s, &[(reg::RATE, 0x0D)]);
        assert_eq!(s.frames_per_second(), if (w, h) == FULL { 15 } else { 30 });
    }
    as_the_6600(&mut s, &[(reg::PICTURE, 0), (0x1D, 0xA5), (0x1E, 0xA5), (reg::TEST, 7)]);
    let f = s.frame();
    assert!(f.len() == 614_400 && f.iter().all(|b| *b == 0xA5));
    as_the_6600(&mut s, &[(reg::PICTURE, 0x80)]);
    assert_eq!((s.picture(), s.frame().len()), (None, 0));
}

/// The sizes' second codes show the picture's middle at twice the scale: a scene lit in its middle half fills it.
#[test]
fn the_second_codes_show_the_middle() {
    let (w, h) = FULL;
    let lit = |x: u32, y: u32| (w / 4..w * 3 / 4).contains(&x) && (h / 4..h * 3 / 4).contains(&y);
    let px: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).flat_map(move |x| [if lit(x, y) { 0xFF } else { 0 }; 3]))
        .collect();
    let scene = ImageScene::new("middle", w, h, px.into()).expect("its pixels fill it");
    let mut s = Tcm8100::new(Module::M4858025, Scene::Image(scene));
    s.shutdown(true);
    for (plain, zoom, (w, h)) in [(1u8, 2u8, (320, 240)), (3, 4, (160, 120)), (8, 9, (128, 96))] {
        // a pixel's Y is its pair's second or fourth byte
        let mut ys = |code: u8| {
            assert!(write(&mut s, reg::PICTURE, 0x80 | code << 2));
            assert_eq!(s.picture(), Some(((w, h), Format::Yuv422)));
            let f = s.frame();
            let y = |x: u32, y: u32| f[((y * w + x) * 2 + 1) as usize];
            [y(0, 0), y(w / 2, h / 2), y(w - 1, h - 1)]
        };
        assert_eq!(ys(plain), [0, 0xFF, 0]);
        assert_eq!(ys(zoom), [0xFF; 3]);
    }
}

/// The interface's self-test (`0x24EC2`, `0x2557A`): every byte of the test picture is the one it asked for.
#[test]
fn the_test_picture_is_the_byte_asked_for() {
    let mut s = on(Scene::Pattern);
    for (r, v) in [
        (0x1D, 0xA5),
        (0x1E, 0xA5),
        (0x1C, 0x04),
        (0x1C, 0x07),
        (reg::PICTURE, 0x20),
    ] {
        assert!(write(&mut s, r, v));
    }
    let f = s.frame();
    assert!(f.len() == 128 * 97 * 2 && f.iter().all(|b| *b == 0xA5));
    assert_eq!(s.scene_reads(), 0, "no picture of the scene");
}

/// The bytes of two pixels as sent: U, Y, V, Y, so that the driver's JPEG input (bytes 2, 3, 0, 1 of the port's word in
/// memory: `0x417B4`) is Y, U, Y, V; RGB with its high byte first.
#[test]
fn the_bytes_come_in_the_drivers_order() {
    for (rgb, yuv) in [
        ([255, 255, 255], [128u8, 255, 128, 255]),
        ([0, 0, 0], [128, 0, 128, 0]),
        ([255, 0, 0], [85, 76, 255, 76]),
        ([0, 0, 255], [255, 29, 107, 29]),
    ] {
        let mut s = on(plain(rgb));
        assert!(write(&mut s, reg::PICTURE, 0x20));
        let f = s.frame();
        assert_eq!(f[..4], yuv, "{rgb:?}");
        let memory = u32::from_be_bytes([f[0], f[1], f[2], f[3]]).to_le_bytes();
        assert_eq!(
            [memory[2], memory[3], memory[0], memory[1]],
            [yuv[1], yuv[0], yuv[3], yuv[2]]
        );
        // the line after the picture is black
        assert_eq!(f[128 * 96 * 2..][..4], [128, 0, 128, 0]);
    }
    let mut s = on(plain([255, 0, 0]));
    assert!(write(&mut s, reg::PICTURE, 0x22));
    assert_eq!(s.frame()[..2], [0xF8, 0x00]);
    assert_eq!(s.scene_reads(), 1);
}

/// The driver's unpacking of a raw cell (`0x42A8A`).
fn unpack(b: [u8; 2]) -> u16 {
    let [a, b] = b.map(u16::from);
    ((a & 0x1F) >> 1) + ((a & 0x80) >> 3) + ((b & 7) << 5) + ((b & 0x30) << 4)
}

/// The raw format: every ten-bit value survives the driver's unpacking, and a red, a green and a blue scene light the
/// cells the driver sorts as that colour, the others dark; the line after the picture tells the exposure and the gain.
#[test]
fn a_raw_cell_is_what_the_driver_unpacks() {
    for v in 0..0x400 {
        assert_eq!(unpack(cell(v)), v);
    }
    // the cells of an even line's two columns and an odd line's at the middle, where the lens takes nothing
    for (rgb, lit, full) in [
        ([255, 0, 0], [false, true, false, false], 684),
        ([0, 255, 0], [true, false, false, true], 958),
        ([0, 0, 255], [false, false, true, false], 532),
    ] {
        let mut s = on(plain(rgb));
        assert!(write(&mut s, reg::PICTURE, 0x3C));
        let f = s.frame();
        let line = FULL.0 as usize * 2;
        let at = |x: usize, y: usize| unpack([f[y * line + 2 * x], f[y * line + 2 * x + 1]]) - DARK;
        let four = |x: usize, y: usize| [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
        assert_eq!(four(318, 238), lit.map(|l| if l { full } else { 0 }), "{rgb:?}");
        // in a corner less than half of that, the dark as dark
        for (v, l) in four(0, 0).into_iter().zip(lit) {
            assert!(
                if l { (full / 3..full / 2).contains(&v) } else { v == 0 },
                "{rgb:?}: {v} of {full}"
            );
        }
        // the line after it, as the driver reads the exposure and the gain there (`0x7D962`)
        let told = f[480 * line + 4..][..4]
            .iter()
            .map(|b| u16::from(*b))
            .collect::<Vec<_>>();
        assert_eq!((told[0] & 0x7F) + ((told[1] & 0x1F) << 7), EXPOSURE);
        assert_eq!(((told[2] & 0x7F) + ((told[3] & 7) << 7)) >> 2, u16::from(GAIN));
    }
}

/// The night setting's bits 5–4 of register 4 at 1: a dark picture has four times the light, twice the value; a raw one
/// says so in the exposure it tells.
#[test]
fn the_long_exposure_brightens_a_dark_picture() {
    let mut s = on(plain([40, 40, 40]));
    assert!(write(&mut s, reg::PICTURE, 0x20));
    assert_eq!((s.exposure(), s.frame()[1]), (Exposure::Usual, 40));
    assert!(write(&mut s, reg::EXPOSURE, 0x10));
    assert_eq!((s.exposure(), s.frame()[1]), (NIGHT, 80));
    assert!(write(&mut s, reg::PICTURE, 0x3C));
    let f = s.frame();
    let told = &f[480 * FULL.0 as usize * 2 + 4..];
    let exposure = u16::from(told[0] & 0x7F) + (u16::from(told[1] & 0x1F) << 7);
    assert_eq!(exposure, 4 * EXPOSURE);
}

#[test]
fn the_section_round_trips() {
    let mut s = on(Scene::Pattern);
    assert!(write(&mut s, reg::PICTURE, 0x18));
    s.pass_frame();
    let bytes = save("tcm8100", &mut s).expect("saved");
    let mut back = Tcm8100::new(Module::M4858009, Scene::Pattern);
    load("tcm8100", &mut back, &bytes).expect("loaded");
    assert_eq!((back.picture(), back.on()), (s.picture(), true));
    assert_eq!(save("tcm8100", &mut back).expect("saved"), bytes);
}
