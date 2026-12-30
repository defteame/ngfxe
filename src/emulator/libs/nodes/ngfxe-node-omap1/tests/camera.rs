// SPDX-License-Identifier: MPL-2.0

//! The camera module on the node, worked as the 9500's driver works it \[C:fw: 05.22's `CamPdd.pdd`\], and the 7710's
//! module as its driver does \[C:fw: 4.10.0's `campdd.pdd`\]: the module read and set over I²C, a picture through the
//! camera interface and a DMA channel into memory, its start or its end an interrupt. The test writes the registers in
//! the MPU's place, which reads one of its own.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_desc::CameraModulePart;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
use ngfxe_emu_core::surface::{CameraScene, PhoneIo as _};
use ngfxe_emu_core::{Effects, IrqInputs, Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::camera::{
    BASE, CAMDATA, CTRLCLOCK, DMA, EN_FIFO_FULL, EN_V_DOWN, EN_V_UP, FIFO_FULL, GPIO, IT_STATUS, LCLK_EN, MODE,
    MODE_RESET, PEAK_COUNTER, RAZ_FIFO, STATUS, THRESHOLD, V_DOWN, V_UP,
};
use ngfxe_ip_omap::omap1::dma::{self, ccr, reg};
use ngfxe_ip_omap::omap1::{clocks, gpio, i2c, intc};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use ngfxe_part_audio::aic23b;
use ngfxe_part_camera::tcm8100::{self, Module};
use ngfxe_part_camera::{Scene, Tcm8100, TsbMx, tsb_mx};
use ngfxe_parts::camera::{MX_4858045, TCM8100MD_4858041};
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
    node_with(scene, &TCM8100MD_4858041, supplies)
}

fn node_with(scene: Option<Scene>, module: &'static CameraModulePart, supplies: Option<[u8; 2]>) -> Omap1Node {
    let start = Start {
        pieces: vec![(CODE, bytes(&[0xE590_1000, 0xEAFF_FFFD]))], // LDR r1, [r0]; B to it
        entry: CODE,
        regs: vec![(0, BASE + STATUS)],
        ..Start::default()
    };
    let mut n = support::camera_node_of(start, scene, module, supplies);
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

/// Runs to the interface's interrupt and answers it: the interface's status as it stood.
fn interrupt(n: &mut Omap1Node) -> u32 {
    let mut waited = 0;
    while !asks(n) {
        wait(n, 100);
        waited += 1;
        assert!(waited < 2_000, "no picture in 200 ms");
    }
    let status = get(n, BASE + IT_STATUS);
    put(n, intc::L1_BASE + intc::CONTROL, 1);
    assert!(!asks(n), "the status's read ends the interrupt");
    status
}

/// Runs to the interrupt of a picture's end and answers it.
fn ended(n: &mut Omap1Node) -> u32 {
    let status = interrupt(n);
    assert_ne!(status & V_DOWN, 0);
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
    laid(&s.frame())
}

/// A picture's bytes as the DMA lays them, the first of a word its top one.
fn laid(picture: &[u8]) -> Vec<u8> {
    picture.chunks_exact(4).flat_map(|w| [w[3], w[2], w[1], w[0]]).collect()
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

/// The 7710's board: its module, whose supplies are on two GPIO lines, switched on, and waiting for a picture's start
/// (`0x502DF57C`).
fn waiting() -> Omap1Node {
    let mut n = node_with(Some(Scene::Pattern), &MX_4858045, Some([6, 12]));
    put16(&mut n, gpio::BASE + gpio::PIN_CONTROL, !0);
    put16(&mut n, gpio::BASE + gpio::DIRECTION, !(1 << 6 | 1 << 12));
    put16(&mut n, gpio::BASE + gpio::DATA_OUTPUT, 1 << 6 | 1 << 12);
    power_on(&mut n);
    put(&mut n, BASE + MODE, EN_FIFO_FULL | DMA | EN_V_DOWN | EN_V_UP);
    n
}

/// The 7710's way: the DMA armed between a picture's start and its first bytes, four words a request, and the words
/// left at the picture's end, always three, read from the FIFO (`0x502DBF54` to `0x502DC1F4`).
fn taken_from_its_start(n: &mut Omap1Node) -> Vec<u8> {
    let before = n.fab().d.camera_port.n_words;
    arm_from_its_start(n);
    assert_eq!(ended(n) & FIFO_FULL, 0);
    let words = (n.fab().d.camera_port.n_words - before) as u32;
    let moved = words / 4 * 16;
    let last = get16(n, CHANNEL + reg::CPC);
    assert_eq!(last, (PICTURE + moved - 4) as u16, "the last word laid");
    put16(n, CHANNEL + reg::CCR, 0x4060);
    let mut picture = n.fab().peek(PICTURE, moved).unwrap().to_vec();
    for _ in 0..words % 4 {
        picture.extend(get(n, BASE + CAMDATA).to_le_bytes());
    }
    picture
}

/// The DMA armed that way at the picture's start.
fn arm_from_its_start(n: &mut Omap1Node) {
    let status = interrupt(n);
    assert_eq!(status & (V_UP | V_DOWN | FIFO_FULL), V_UP);
    put(
        n,
        BASE + MODE,
        EN_FIFO_FULL | 4 << THRESHOLD | DMA | EN_V_DOWN | EN_V_UP,
    );
    let from = BASE + CAMDATA;
    // synchronised by the frame, on the camera's line
    let ccr = 0x4060 | u16::from(ngfxe_node_omap1::wiring::dma::CAMERA);
    for (off, v) in [
        (reg::CCR, ccr),
        (reg::CSDP, 0x0002),
        (reg::CICR, 0),
        (reg::CSSA_L, from as u16),
        (reg::CSSA_L + 2, (from >> 16) as u16),
        (reg::CSSA_L + 4, PICTURE as u16),
        (reg::CSSA_L + 6, (PICTURE >> 16) as u16),
        (reg::CSSA_L + 8, 4),
        (reg::CSSA_L + 10, 0xC802),
        (reg::CCR, ccr | ccr::EN),
    ] {
        put16(n, CHANNEL + off, v);
    }
    assert_eq!(get(n, BASE + IT_STATUS) & FIFO_FULL, 0, "armed before the first bytes");
}

/// The 7710's module, its registers set so: its first picture, with the module after it.
fn expected_of_mx(registers: &[(usize, u8)]) -> (Vec<u8>, TsbMx) {
    let mut s = TsbMx::new(Scene::Pattern);
    let fx = &mut Effects::default();
    s.enable(true);
    for (at, v) in registers {
        assert!(s.addressed(tsb_mx::ADDRESS, false, fx) && s.written(*at as u8, fx) && s.written(*v, fx));
    }
    let picture = laid(&s.frame());
    (picture, s)
}

/// The 7710's viewfinder, as its driver names it \[C:fw: `0x502E0104`\]: the header of 44 bytes, then the pixels.
#[test]
fn a_picture_armed_at_its_start_comes_whole() {
    let mut n = waiting();
    let finder = [(tsb_mx::reg::PICTURE, 3)];
    assert!(set(&mut n, finder[0].0, finder[0].1));
    let picture = taken_from_its_start(&mut n);
    assert_eq!(picture.len(), tsb_mx::HEADER + 38_400);
    assert!(picture == expected_of_mx(&finder).0, "the finder's picture");
    let c = n.camera(0).unwrap();
    assert_eq!((c.width, c.height, n.camera_large(0)), (1280, 960, false));
}

/// A picture let pass leaves the FIFO full and a request nobody served. With the FIFO emptied, as the driver does at each
/// picture's end (`0x502DF57C`), the next one begins with its own first word.
#[test]
fn a_picture_after_one_let_pass_begins_with_its_own_first_word() {
    let mut n = waiting();
    let finder = [(tsb_mx::reg::PICTURE, 3)];
    // the channel's line, set for an earlier picture
    let ccr = 0x4060 | u16::from(ngfxe_node_omap1::wiring::dma::CAMERA);
    put16(&mut n, CHANNEL + reg::CCR, ccr);
    let waits = EN_FIFO_FULL | 4 << THRESHOLD | DMA | EN_V_DOWN | EN_V_UP;
    put(&mut n, BASE + MODE, waits);
    assert!(set(&mut n, finder[0].0, finder[0].1));
    while interrupt(&mut n) & V_DOWN == 0 {}
    assert!(n.fab().d.camera_port.full());
    put(&mut n, BASE + CTRLCLOCK, CLOCKS & !LCLK_EN);
    put(&mut n, BASE + MODE, waits | RAZ_FIFO);
    put(&mut n, BASE + MODE, waits);
    put(&mut n, BASE + CTRLCLOCK, CLOCKS);
    let picture = taken_from_its_start(&mut n);
    assert_eq!(picture.len(), tsb_mx::HEADER + 38_400);
    let (_, mut module) = expected_of_mx(&finder);
    module.pass_frame();
    assert!(picture == laid(&module.frame()), "the second picture");
}

/// The 7710's photo: the module's own JPEG stream, whose length its registers tell afterwards.
#[test]
fn a_photo_comes_as_the_module_s_jpeg() {
    let mut n = waiting();
    let photo = [(tsb_mx::reg::PICTURE, 0x40)];
    assert!(set(&mut n, photo[0].0, photo[0].1));
    while !n.fab().d.camera_port.in_picture() {
        wait(&mut n, 10);
    }
    let state = told(&mut n, tsb_mx::reg::STATE);
    assert_eq!(state, Some(0), "nothing of this one before its end");
    let picture = taken_from_its_start(&mut n);
    let (whole, module) = expected_of_mx(&photo);
    assert!(picture == whole, "the photo");
    assert!(n.camera_large(0));
    for at in [0, 1, 2, 4].map(|k| tsb_mx::reg::LENGTH + k) {
        assert_eq!(told(&mut n, at), Some(module.register(at as u8)), "register {at:#X}");
    }
}

/// A picture nobody arms for fills the FIFO, and the interrupt says so.
#[test]
fn a_picture_nobody_takes_fills_the_fifo() {
    let mut n = waiting();
    assert!(set(&mut n, tsb_mx::reg::PICTURE, 3));
    assert_eq!(interrupt(&mut n) & (V_UP | V_DOWN | FIFO_FULL), V_UP);
    assert_eq!(interrupt(&mut n) & (V_UP | V_DOWN | FIFO_FULL), FIFO_FULL);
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

/// The phases that look at the camera and the DMA alone leave what whole ones do.
#[test]
fn near_phases_leave_what_whole_ones_do() {
    let seven = || {
        let mut n = waiting();
        assert!(set(&mut n, tsb_mx::reg::PICTURE, 3));
        arm_from_its_start(&mut n);
        n
    };
    for make in [under_way as fn() -> Omap1Node, seven] {
        let (mut near, mut whole) = (make(), make());
        whole.fab_mut().quiet = false;
        let (from, mut t) = (near.fab().d.dma.n_elements, near.now().0);
        for k in 0..60 {
            t += 1 + (k * 7_919_011) % (ms(1).0 / 4);
            run(&mut near, Time(t));
            run(&mut whole, Time(t));
            same(&mut near, &mut whole);
        }
        assert!(near.fab().d.dma.n_elements > from + 100, "the DMA stands");
    }
}

/// The words of a piece go to memory together. Between two pieces the machine is as if each request had been served by
/// itself, as a trace that sees each access has it, but for the time the DMA's last transfer ended and the count of the
/// requests made inside a device's callback.
#[test]
fn a_piece_s_words_move_as_one_by_one() {
    let nine = || {
        let mut n = under_way();
        while n.fab().d.camera_port.in_line() {
            wait(&mut n, 10);
        }
        n
    };
    let seven = || {
        let mut n = waiting();
        assert!(set(&mut n, tsb_mx::reg::PICTURE, 3));
        arm_from_its_start(&mut n);
        n
    };
    for (what, make) in [("the 9500's way", nine as fn() -> Omap1Node), ("the 7710's", seven)] {
        let (mut all, mut each) = (make(), make());
        each.fab_mut().cx.fx.set_tracing(true);
        let from = all.fab().d.dma.n_elements;
        for step in 0..40 {
            for n in [&mut all, &mut each] {
                while n.fab().d.camera_port.in_line() {
                    wait(n, 5);
                }
                while !n.fab().d.camera_port.in_line() {
                    wait(n, 5);
                }
                // the last line's words have gone by now
                wait(n, 60);
            }
            assert_eq!(all.now(), each.now());
            assert!(all.fab().d.camera_port.in_line(), "{what}: before the line's piece");
            // a request served by itself makes the next one in a device's callback, which the context counts
            let count = |n: &Omap1Node| {
                let c = n.fab().cx.fx.counters();
                (c.n_defer_posted, c.n_defer_drained)
            };
            let (few, many) = (count(&all), count(&each));
            assert!(
                few.0 <= many.0 && many.0 - few.0 == many.1 - few.1,
                "{what}: {few:?}, {many:?}"
            );
            let c = all.fab_mut().cx.fx.counters_mut();
            (c.n_defer_posted, c.n_defer_drained) = many;
            let other: Vec<String> = saved(&mut all)
                .into_iter()
                .zip(saved(&mut each))
                .filter(|((name, a), (_, b))| name != "dma" && a != b)
                .map(|((name, _), _)| name)
                .collect();
            assert_eq!(other, [""; 0], "{what}: the sections that differ at line {step}");
            let registers =
                |n: &Omap1Node| -> Vec<u16> { (0..dma::SIZE).step_by(2).map(|off| n.fab().d.dma.value(off)).collect() };
            assert_eq!(registers(&all), registers(&each), "{what}, line {step}");
            assert_eq!(all.fab().d.dma.n_elements, each.fab().d.dma.n_elements);
        }
        assert!(all.fab().d.dma.n_elements > from + 2_000, "{what}: the DMA stands");
    }
}

/// The camera's section as version 1 saved it: the lines' number for the picture's size and its header, and only the
/// bytes of the line under way, `before` a line those of the last one.
fn of_version_1(now: &[u8], before: Option<u32>) -> Vec<u8> {
    let at = |k: usize| u32::from_le_bytes(now[k..k + 4].try_into().unwrap());
    let [size, header, line, came, sent] = [16, 20, 24, 28, 32].map(at);
    assert_eq!((header, &now[36..40]), (0, &[0; 4][..]));
    let sent = before.unwrap_or_else(|| sent - came * line);
    let lines: Vec<u8> = [line, size / line, came, sent]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    [&now[..16], &lines, &now[40..]].concat()
}

/// A node that version 1 of the camera's section saved in mid-picture takes the rest of it: in a line, between two, and
/// before the first, after a larger picture and a smaller one.
#[test]
fn a_picture_that_version_1_saved_goes_on() {
    for (came, before) in [(5, None), (5, Some(320)), (0, Some(1280)), (0, Some(176))] {
        let mut a = node(Some(Scene::Pattern), None);
        power_on(&mut a);
        arm(&mut a, 38_400);
        assert!(set(&mut a, tcm8100::reg::PICTURE, 3 << 2));
        while !a.fab().d.camera_port.in_picture() {
            wait(&mut a, 10);
        }
        for _ in 0..came {
            for on in [true, false] {
                while a.fab().d.camera_port.in_line() != on {
                    wait(&mut a, 1);
                }
            }
        }
        while before.is_none() && !a.fab().d.camera_port.in_line() {
            wait(&mut a, 1);
        }
        let mut b = node(Some(Scene::Pattern), None);
        for (i, (name, mut data)) in saved(&mut a).into_iter().enumerate() {
            let version = b.sections()[i].version;
            let camera = name.ends_with("camera");
            if camera {
                data = of_version_1(&data, before);
            }
            let mut r = Loader::new(&name, &data).of_version(if camera { 1 } else { version });
            b.visit_section(i, &mut r);
            assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
        }
        b.loaded();
        let picture = taken(&mut b);
        assert_eq!(picture.len(), 38_400);
        assert!(picture == taken(&mut a), "after {came} lines, {before:?}");
        same(&mut a, &mut b);
    }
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
