// SPDX-License-Identifier: MPL-2.0

//! The camera module on the node, worked as the 9500's driver works it \[C:fw: 05.22's `CamPdd.pdd`\]: the module read
//! and set over I²C, a picture through the camera interface and a DMA channel into memory, its end an interrupt. The
//! test writes the registers in the MPU's place, which reads one of its own.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
use ngfxe_emu_core::surface::{CameraScene, PhoneIo as _};
use ngfxe_emu_core::{Effects, IrqInputs, Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::camera::{
    BASE, CAMDATA, CTRLCLOCK, DMA, EN_V_DOWN, FIFO_FULL, GPIO, IT_STATUS, MODE, MODE_RESET, PEAK_COUNTER, RAZ_FIFO,
    STATUS, V_DOWN,
};
use ngfxe_ip_omap::omap1::dma::{self, ccr, reg};
use ngfxe_ip_omap::omap1::{clocks, gpio, i2c, intc};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use ngfxe_part_audio::aic23b;
use ngfxe_part_camera::tcm8100::{self, Module};
use ngfxe_part_camera::{Scene, Tcm8100};
use support::{CAMERA_IDENTITY, bytes, ms};

/// Where the MPU's program lies.
const CODE: u32 = SDRAM_BASE + 0x8000;
/// Where the pictures go.
const PICTURE: u32 = SDRAM_BASE + 0x10_0000;
/// What lies there before.
const MARK: u32 = 0xFF00_FF00;
/// The DMA channel, channel 1.
const CHANNEL: u32 = dma::BASE + dma::STRIDE;
/// The driver's clocks: `CAM.EXCLK` of 12 MHz, everything on (`0x501099A4`).
const CLOCKS: u32 = 0xF0;
/// The line clock off.
const LINE_CLOCK_OFF: u32 = 0x70;
/// The driver's mode for a YUV picture: a threshold of 1, the DMA, the interrupt at the end (`0x5010A900`).
const TAKES: u32 = MODE_RESET | DMA | EN_V_DOWN | 2;

/// The board's node, `scene` in front of its camera. The MPU reads the interface's `STATUS` over and over: a register's
/// access has the time of the MPU's last one, the test's too.
fn node(scene: Option<Scene>, supplies: Option<[u8; 2]>) -> Omap1Node {
    let start = Start {
        pieces: vec![(CODE, bytes(&[0xE590_1000, 0xEAFF_FFFD]))], // LDR r1, [r0]; B to it
        entry: CODE,
        regs: vec![(0, BASE + STATUS)],
        ..Start::default()
    };
    let mut n = support::camera_node_of(start, scene, supplies);
    let on = clocks::enable::XORPCK | clocks::enable::PERCK;
    put16(&mut n, clocks::CLKM_BASE + clocks::IDLECT2, on);
    // source 1 of the first handler, a level, let through
    put(&mut n, intc::L1_BASE + intc::ILR0 + 4, 2);
    put(&mut n, intc::L1_BASE + intc::MIR, !2);
    n
}

/// Runs `n` to `h`.
fn run(n: &mut Omap1Node, h: Time) {
    while n.now() < h {
        let exit = n.run_to(h);
        assert!(matches!(exit, RunExit::Limit | RunExit::Yield), "{exit:?}");
    }
}

/// Runs `n` for `us` microseconds.
fn wait(n: &mut Omap1Node, us: u64) {
    let h = n.now().0 + ms(1).0 * us / 1000;
    run(n, Time(h));
}

/// The MPU's write of a word and of a half-word, and its reads, each a moment after the last.
fn put(n: &mut Omap1Node, pa: u32, v: u32) {
    let _ = n.fab_mut().write32(pa, v, &Origin::default());
    wait(n, 1);
}

fn put16(n: &mut Omap1Node, pa: u32, v: u16) {
    let _ = n.fab_mut().write16(pa, v, &Origin::default());
    wait(n, 1);
}

fn get(n: &mut Omap1Node, pa: u32) -> u32 {
    let v = n.fab_mut().read32(pa, &Origin::default()).value;
    wait(n, 1);
    v
}

fn get16(n: &mut Omap1Node, pa: u32) -> u16 {
    let v = n.fab_mut().read16(pa, &Origin::default()).value as u16;
    wait(n, 1);
    v
}

/// Whether the camera's interrupt is at the MPU.
fn asks(n: &Omap1Node) -> bool {
    n.fab().lines() != IrqInputs(0)
}

/// A transfer with `address` on the I²C: `count` bytes, `out` sent or, with none, read. The byte read, `None` where
/// nobody answers.
fn transfer(n: &mut Omap1Node, address: u8, out: Option<[u8; 2]>, count: u16) -> Option<u8> {
    let r = |off| i2c::BASE + off;
    put16(n, r(i2c::CON), 0);
    put16(n, r(i2c::CON), i2c::con::EN);
    put16(n, r(i2c::SCLL), 9);
    put16(n, r(i2c::SCLH), 9);
    put16(n, r(i2c::SA), u16::from(address));
    put16(n, r(i2c::CNT), count);
    let go = i2c::con::EN | i2c::con::MST | i2c::con::STP | i2c::con::STT;
    let sends = if out.is_some() { i2c::con::TRX } else { 0 };
    put16(n, r(i2c::CON), go | sends);
    if let Some(out) = out {
        put16(n, r(i2c::DATA), u16::from_le_bytes(out));
    }
    wait(n, 200);
    let status = get16(n, r(i2c::STAT));
    if status & i2c::flag::NACK != 0 {
        return None;
    }
    Some(if out.is_some() {
        assert_ne!(status & i2c::flag::ARDY, 0, "sent");
        0
    } else {
        get16(n, r(i2c::DATA)) as u8
    })
}

/// The module's register `at` set, and read.
fn set(n: &mut Omap1Node, at: usize, v: u8) -> bool {
    transfer(n, tcm8100::ADDRESS, Some([at as u8, v]), 2).is_some()
}

fn told(n: &mut Omap1Node, at: usize) -> Option<u8> {
    transfer(n, tcm8100::ADDRESS, Some([at as u8, 0]), 1)?;
    transfer(n, tcm8100::ADDRESS, None, 1)
}

/// The camera switched on as the driver does it (`0x501099A4`).
fn power_on(n: &mut Omap1Node) {
    put(n, BASE + CTRLCLOCK, CLOCKS);
    put(n, BASE + GPIO, 1);
    wait(n, 1_000);
    assert!(set(n, 0x1F, 0x40), "the module answers");
}

/// The memory marked and the next picture armed for `size` bytes at most, as the driver does it at the last one's end
/// (`0x5010A84C` to `0x5010AA44`).
fn arm(n: &mut Omap1Node, size: u32) {
    let marks: Vec<u8> = MARK.to_le_bytes().repeat(size as usize / 4 + 16);
    assert!(n.fab_mut().lay(PICTURE, &marks));
    put(n, BASE + CTRLCLOCK, LINE_CLOCK_OFF);
    put(n, BASE + MODE, RAZ_FIFO);
    put(n, BASE + MODE, 0);
    put(n, BASE + CTRLCLOCK, CLOCKS);
    put(n, BASE + MODE, TAKES);
    let from = BASE + CAMDATA;
    let line = u16::from(ngfxe_node_omap1::wiring::dma::CAMERA);
    for (off, v) in [
        (reg::CCR, 0x4040),
        (reg::CSDP, 0x0002),
        (reg::CICR, 0),
        (reg::CSSA_L, from as u16),
        (reg::CSSA_L + 2, (from >> 16) as u16),
        (reg::CSSA_L + 4, PICTURE as u16),
        (reg::CSSA_L + 6, (PICTURE >> 16) as u16),
        // frames of four words, more than a picture has: it never ends by itself
        (reg::CSSA_L + 8, 4),
        (reg::CSSA_L + 10, (size / 16 + 4) as u16),
        (reg::CCR, 0x4040 | line),
        (reg::CCR, 0x4040 | line | ccr::EN),
    ] {
        put16(n, CHANNEL + off, v);
    }
}

/// Runs to the interrupt of a picture's end and answers it: the interface's status as it stood.
fn ended(n: &mut Omap1Node) -> u32 {
    let mut waited = 0;
    while !asks(n) {
        wait(n, 100);
        waited += 1;
        assert!(waited < 2_000, "no picture in 200 ms");
    }
    let status = get(n, BASE + IT_STATUS);
    assert_ne!(status & V_DOWN, 0);
    put(n, intc::L1_BASE + intc::CONTROL, 1);
    assert!(!asks(n), "the status's read ends the interrupt");
    status
}

/// The next picture armed at the end of the one under way, whose interrupt the driver waits for (`0x5010B0FC`).
fn arm_the_next(n: &mut Omap1Node, size: u32) {
    get(n, BASE + IT_STATUS);
    put(n, BASE + MODE, MODE_RESET | EN_V_DOWN);
    ended(n);
    arm(n, size);
}

/// Runs to the picture's end and gives what the DMA laid, by the place it came to.
fn taken(n: &mut Omap1Node) -> Vec<u8> {
    assert_eq!(ended(n) & FIFO_FULL, 0);
    // the place of the last word laid
    let last = get16(n, CHANNEL + reg::CPC);
    let size = u32::from(last.wrapping_sub(PICTURE as u16)) + 4;
    put16(n, CHANNEL + reg::CCR, 0x4040);
    put(n, BASE + MODE, 0);
    let more = (0..16)
        .map(|k| size + k * 0x1_0000)
        .find(|at| n.fab().peek(PICTURE + at, 4).unwrap() == MARK.to_le_bytes())
        .unwrap();
    n.fab().peek(PICTURE, more).unwrap().to_vec()
}

/// What the module gives with its registers set so, as the DMA lays it: the first byte the word's top one.
fn expected(registers: &[(usize, u8)], pictures: u32, scene: Scene) -> Vec<u8> {
    let mut s = Tcm8100::new(Module::M4858041, scene);
    let fx = &mut Effects::default();
    s.shutdown(true);
    for (at, v) in registers {
        assert!(s.addressed(tcm8100::ADDRESS, false, fx) && s.written(*at as u8, fx) && s.written(*v, fx));
    }
    for _ in 0..pictures {
        s.pass_frame();
    }
    s.frame()
        .chunks_exact(4)
        .flat_map(|w| [w[3], w[2], w[1], w[0]])
        .collect()
}

#[test]
fn the_module_answers_between_its_reset_s_rise_and_fall() {
    let mut n = node(Some(Scene::Pattern), None);
    assert_eq!(told(&mut n, tcm8100::reg::ID), None, "in reset");
    power_on(&mut n);
    assert_eq!(told(&mut n, tcm8100::reg::ID), Some(CAMERA_IDENTITY));
    assert!(set(&mut n, 0x1D, 0x5A));
    assert_eq!(told(&mut n, 0x1D), Some(0x5A));
    put(&mut n, BASE + GPIO, 0);
    assert_eq!(told(&mut n, 0x1D), None, "in reset again");
    put(&mut n, BASE + GPIO, 1);
    assert_eq!(told(&mut n, 0x1D), Some(0), "its registers start again");
    // a run without a camera
    let mut n = node(None, None);
    put(&mut n, BASE + CTRLCLOCK, CLOCKS);
    put(&mut n, BASE + GPIO, 1);
    assert_eq!(told(&mut n, tcm8100::reg::ID), None);
    assert_eq!(n.cameras(), 0);
}

/// A board that switches the module's supplies: it answers with both on.
#[test]
fn a_switched_supply_holds_the_module_in_reset() {
    let mut n = node(Some(Scene::Pattern), Some([6, 12]));
    put(&mut n, BASE + CTRLCLOCK, CLOCKS);
    put(&mut n, BASE + GPIO, 1);
    put16(&mut n, gpio::BASE + gpio::PIN_CONTROL, !0);
    put16(&mut n, gpio::BASE + gpio::DIRECTION, !(1 << 6 | 1 << 12));
    for (out, answers) in [
        (0, None),
        (1 << 6, None),
        (1 << 6 | 1 << 12, Some(CAMERA_IDENTITY)),
        (1 << 12, None),
    ] {
        put16(&mut n, gpio::BASE + gpio::DATA_OUTPUT, out);
        assert_eq!(told(&mut n, tcm8100::reg::ID), answers, "{out:#X}");
    }
}

/// The codec's and the camera's bytes go to their own part.
#[test]
fn the_codec_and_the_camera_share_the_i2c() {
    let mut n = node(Some(Scene::Pattern), None);
    power_on(&mut n);
    let rate = |n: &Omap1Node| n.fab().d.codec.as_ref().unwrap().register(aic23b::reg::RATE).unwrap();
    let was = rate(&n);
    // the codec's word: its register in the top seven bits
    let word = ((aic23b::reg::RATE as u16) << 9 | 0x023).to_be_bytes();
    assert!(set(&mut n, usize::from(word[0]), word[1]));
    assert_eq!(rate(&n), was, "the camera's");
    assert!(transfer(&mut n, aic23b::ADDRESS, Some(word), 2).is_some());
    assert_eq!(rate(&n), 0x023);
    assert_eq!(told(&mut n, usize::from(word[0])), Some(word[1]));
}

/// A finder's picture and a photo: exactly width × height × 2 bytes, the module's own, and the interrupt at the end.
#[test]
fn a_picture_comes_into_memory() {
    use tcm8100::reg::{PICTURE as SIZE, RATE};
    let mut n = node(Some(Scene::Pattern), None);
    power_on(&mut n);
    let finder = [(RATE, 0x80), (SIZE, 3 << 2)];
    arm(&mut n, 38_400);
    for (at, v) in finder {
        assert!(set(&mut n, at, v));
    }
    let first = taken(&mut n);
    assert_eq!(first.len(), 38_400);
    assert!(first == expected(&finder, 0, Scene::Pattern), "the finder's picture");
    let port = &n.fab().d.camera_port;
    assert_eq!((port.n_words, port.n_lost, port.n_pictures), (9_600, 0, 1));
    assert!(get(&mut n, BASE + PEAK_COUNTER) != 0);

    // the module goes on; the next one taken is whole again, at another size
    let photo = [(RATE, 0x80), (SIZE, 0)];
    assert!(set(&mut n, SIZE, 0));
    arm_the_next(&mut n, 614_400);
    let second = taken(&mut n);
    assert_eq!(second.len(), 614_400);
    assert!(
        (1..4).any(|k| second == expected(&photo, k, Scene::Pattern)),
        "the photo"
    );
}

/// The driver's self-test: the test picture at the full size, every byte `A5` (`0x50109D48`).
#[test]
fn the_self_test_s_picture_is_all_one_byte() {
    let mut n = node(Some(Scene::Pattern), None);
    power_on(&mut n);
    arm(&mut n, 614_400);
    for (at, v) in [(0x1D, 0xA5), (0x1E, 0xA5), (0x1C, 0x07), (tcm8100::reg::PICTURE, 0)] {
        assert!(set(&mut n, at, v));
    }
    let picture = taken(&mut n);
    assert_eq!(picture.len(), 614_400);
    assert!(picture.iter().all(|b| *b == 0xA5));
}

/// Without `CAM.EXCLK`, or with the module's output off, no picture comes; one under way ends at once.
#[test]
fn pictures_need_the_clock_and_the_output() {
    let mut n = node(Some(Scene::Pattern), None);
    power_on(&mut n);
    wait(&mut n, 100_000);
    let count = |n: &Omap1Node| n.fab().d.camera_port.n_pictures;
    assert_eq!(count(&n), 0, "the output starts off");
    assert!(set(&mut n, tcm8100::reg::PICTURE, 3 << 2));
    while !n.fab().d.camera_port.in_line() {
        wait(&mut n, 10);
    }
    put(&mut n, BASE + CTRLCLOCK, CLOCKS & !0x10);
    let port = &n.fab().d.camera_port;
    assert!(!port.in_picture() && !port.in_line());
    let had = count(&n);
    assert_eq!(had, 1);
    wait(&mut n, 100_000);
    assert_eq!(count(&n), had, "no clock");
    put(&mut n, BASE + CTRLCLOCK, CLOCKS);
    wait(&mut n, 100_000);
    assert_eq!(count(&n), had + 3, "30 a second");
}

/// Every section's name and bytes.
fn saved(n: &mut Omap1Node) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
    let one = |(i, name)| {
        let mut w = Saver::new("a node's section");
        n.visit_section(i, &mut w);
        (name, w.finish().unwrap())
    };
    names.into_iter().enumerate().map(one).collect()
}

fn same(a: &mut Omap1Node, b: &mut Omap1Node) {
    for ((name, a), (_, b)) in saved(a).into_iter().zip(saved(b)) {
        assert!(a == b, "{name} differs");
    }
}

/// A picture under way, the DMA taking it.
fn under_way() -> Omap1Node {
    let mut n = node(Some(Scene::Pattern), None);
    power_on(&mut n);
    arm(&mut n, 38_400);
    assert!(set(&mut n, tcm8100::reg::PICTURE, 3 << 2));
    while !n.fab().d.camera_port.in_line() {
        wait(&mut n, 10);
    }
    n
}

/// A node saved in mid-picture goes on as the one it was saved from, however its run is cut.
#[test]
fn a_picture_under_way_is_saved_and_no_cut_changes_it() {
    let mut a = under_way();
    let mut b = node(Some(Scene::Pattern), None);
    for (i, (name, data)) in saved(&mut a).into_iter().enumerate() {
        let mut r = Loader::new(&name, &data);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
    }
    b.loaded();
    same(&mut a, &mut b);
    let end = Time(a.now().0 + ms(10).0);
    run(&mut a, end);
    assert!(a.fab().d.camera_port.in_picture(), "still the same picture");
    let mut t = b.now().0;
    while b.now() < end {
        t += 1_234_567;
        run(&mut b, Time(t.min(end.0)));
    }
    same(&mut a, &mut b);
    assert_eq!(taken(&mut a), taken(&mut b));
}

/// The frontend's side: the camera, the picture in front of it, which the next one is of, and a preview.
#[test]
fn a_frontend_puts_a_picture_in_front_of_the_camera() {
    let mut n = under_way();
    assert_eq!(n.cameras(), 1);
    let c = n.camera(0).unwrap();
    assert_eq!((c.name, c.width, c.height), ("camera", 640, 480));
    assert!(n.camera(1).is_none());
    let reads = n.camera_reads(0);
    assert_eq!((reads, n.camera_large(0)), (1, false));
    let grey = CameraScene::Picture {
        name: "grey".into(),
        width: 4,
        height: 3,
        rgb: vec![0x80; 36],
    };
    assert!(!n.set_camera_scene(1, grey.clone()) && n.set_camera_scene(0, grey));
    let mut rgb = [0; 12];
    assert!(n.camera_preview(0, 2, 2, &mut rgb) && rgb == [0x80; 12]);
    assert!(!n.camera_preview(0, 2, 3, &mut rgb));
    taken(&mut n);
    arm(&mut n, 38_400);
    let picture = taken(&mut n);
    assert_eq!(picture.len(), 38_400);
    assert!(
        picture.iter().all(|b| *b == 0x80),
        "grey: chroma and light in the middle"
    );
    assert_eq!(n.camera_reads(0), 2);
    assert!(set(&mut n, tcm8100::reg::PICTURE, 0));
    assert!(n.camera_large(0));
}
