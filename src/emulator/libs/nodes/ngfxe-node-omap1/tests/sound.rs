// SPDX-License-Identifier: MPL-2.0

//! What a serial port sends the board's codec is the node's sound: at the codec's own frames, by its volumes, for as
//! long as it was sent, and the same after a save.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{Effects, FaultPolicy, Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::{clocks, latches, mcbsp};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, REFERENCE_TICKS, SDRAM_BASE};
use ngfxe_part_audio::aic23b::{self, reg};
use support::bytes;

const CODE: u32 = SDRAM_BASE + 0x8000;
/// McBSP1, which has the codec's data, and McBSP3, whose generator is its master clock.
const DATA: u32 = mcbsp::DSP_BASES[0];
const CLOCK: u32 = mcbsp::DSP_BASES[1];
/// Ticks of a frame at 8 kHz.
const FRAME: u64 = 1500 * REFERENCE_TICKS;

/// `value` at the register `pa`, as the MPU writes it, at the node's time.
fn poke(n: &mut Omap1Node, pa: u32, value: u16) {
    let at = n.now();
    let bus = n.fab_mut();
    bus.instruction_ends(|| at);
    let _ = bus.write16(pa, value, &Origin::default());
}

/// Runs `n` to `h`.
fn run(n: &mut Omap1Node, h: u64) {
    while n.now() < Time(h) {
        let exit = n.run_to(Time(h));
        assert!(
            matches!(exit, RunExit::Limit | RunExit::Yield),
            "{exit:?}: {:?}",
            n.take_halt()
        );
    }
}

/// A control word of the codec's.
fn tell(n: &mut Omap1Node, number: usize, bits: u16) {
    let codec = n.fab_mut().d.codec.as_mut().unwrap();
    let mut fx = Effects::new(FaultPolicy::Zero);
    assert!(codec.addressed(aic23b::ADDRESS, false, &mut fx));
    for byte in ((number as u16) << 9 | bits).to_be_bytes() {
        assert!(codec.written(byte, &mut fx));
    }
}

/// B to itself.
fn still() -> Start {
    Start {
        pieces: vec![(CODE, bytes(&[0xEAFF_FFFE]))],
        entry: CODE,
        ..Start::default()
    }
}

/// A node whose codec plays 8 kHz as the master of McBSP1, in one word of 32 bits a frame, its left output 6 dB down.
/// The DSP's peripherals have their clock where `clocked` says so.
fn node(clocked: bool) -> Omap1Node {
    playing(support::codec_node_of(still()), clocked)
}

/// `n` set to play so.
fn playing(mut n: Omap1Node, clocked: bool) -> Omap1Node {
    for (number, bits) in [
        (reg::POWER_DOWN, 0x007),
        (reg::ANALOG, 0x012),
        (reg::DIGITAL, 0),
        (reg::PHONE_LEFT, 0x073),
        (reg::PHONE_RIGHT, 0x079),
        (reg::FORMAT, 0x053),
        (reg::RATE, 0x00D),
        (reg::ACTIVE, 1),
    ] {
        tell(&mut n, number, bits);
    }
    if clocked {
        poke(&mut n, latches::DSP_CLKM.base + 0x08, 1 << 1);
    }
    poke(&mut n, CLOCK + mcbsp::PCR, mcbsp::CLKXM);
    poke(&mut n, CLOCK + mcbsp::SRGR1, 0);
    poke(&mut n, CLOCK + mcbsp::SPCR2, mcbsp::GRST);
    poke(&mut n, DATA + mcbsp::PCR, 3);
    poke(&mut n, DATA + mcbsp::XCR1, 0x00A0);
    poke(&mut n, DATA + mcbsp::XCR2, 0x0041);
    poke(&mut n, DATA + mcbsp::SPCR2, mcbsp::RST);
    n
}

/// Sends `frames`, one a frame from the frame after `from` on.
fn send(n: &mut Omap1Node, from: u64, frames: &[[i16; 2]]) {
    for (k, [left, right]) in (from..).zip(frames) {
        poke(n, DATA + mcbsp::DXR2, left.cast_unsigned());
        poke(n, DATA + mcbsp::DXR1, right.cast_unsigned());
        // past the frame's sync, which takes the word
        run(n, (k + 1) * FRAME + FRAME / 2);
    }
}

/// What the host hears since it last did.
fn heard(n: &mut Omap1Node) -> Vec<[i16; 2]> {
    let mut out = Vec::new();
    n.render_sound(0, &mut |b| out.extend(b.chunks_exact(2).map(|p| [p[0], p[1]])));
    out
}

/// 100 ms of a level that stands is 100 ms of it at the host, left and right apart, 10 ms later.
#[test]
fn the_host_hears_what_the_port_sends() {
    let mut n = node(true);
    assert_eq!(n.sound(0).map(|s| (s.rate, s.channels)), Some((16_000, 2)));
    run(&mut n, FRAME / 2);
    send(&mut n, 0, &[[16_000, -3_000]; 800]);
    run(&mut n, 1_000 * FRAME);
    let codec = n.fab().d.codec.as_ref().unwrap();
    assert_eq!((codec.n_frames, n.fab().d.mcbsps[0].n_tx), (800, 800));
    let got = heard(&mut n);
    assert_eq!((got.len(), n.sound_samples(0)), (2_000, 2_000));
    let loud: Vec<usize> = (0..got.len()).filter(|k| got[*k][1] < -1_500).collect();
    // the first frame is at 125 us, half a frame before which it comes up
    assert!((160..=164).contains(&loud[0]), "from sample {}", loud[0]);
    assert!((1_598..=1_602).contains(&loud.len()), "{} samples", loud.len());
    for [left, right] in &got[600..1_400] {
        assert!((7_990..=8_045).contains(left), "{left}");
        assert!((-3_010..=-2_990).contains(right), "{right}");
    }
}

/// The amplifier's word from McBSP2, its lowest bit first on the line: `mode` its paths, `step` its volume.
fn amplifier(n: &mut Omap1Node, mode: u8, step: u8) {
    const PORT: u32 = mcbsp::BASE;
    let clocks = clocks::enable::XORPCK | clocks::enable::PERCK;
    poke(n, clocks::CLKM_BASE + clocks::IDLECT2, clocks);
    // the port has its clock with the node's next device phase, as after the software's own write
    let next = n.now().0 + 1;
    run(n, next);
    poke(n, PORT + mcbsp::PCR, mcbsp::CLKXM);
    poke(n, PORT + mcbsp::XCR1, 0);
    poke(n, PORT + mcbsp::SRGR1, 0);
    poke(n, PORT + mcbsp::SPCR2, mcbsp::GRST | mcbsp::RST);
    poke(n, PORT + mcbsp::DXR1, (step << 3 | mode).reverse_bits().into());
}

/// The amplifier's word says what is heard: nothing before the first; the left headphone output on the loudspeaker; the
/// line outputs, which the codec's volumes leave alone, on the headset by the amplifier's step.
#[test]
fn the_amplifier_chooses_what_is_heard() {
    for (word, want) in [
        (None, [0, 0]),
        (Some((1, 0)), [8_019, 8_019]),
        (Some((4, 23)), [16_000, -3_000]),
        (Some((4, 19)), [8_019, -1_504]),
        (Some((2, 27)), [8_019, 8_019]),
        (Some((5, 19)), [8_019, 8_019]),
        (Some((0, 31)), [0, 0]),
    ] {
        let mut n = playing(support::amplified_node_of(still()), true);
        if let Some((mode, step)) = word {
            amplifier(&mut n, mode, step);
        }
        run(&mut n, FRAME / 2);
        send(&mut n, 0, &[[16_000, -3_000]; 80]);
        run(&mut n, 200 * FRAME);
        let got = heard(&mut n);
        let [left, right] = got[240];
        for (at, want) in [(left, want[0]), (right, want[1])] {
            assert!((at - want).abs() <= 40, "{word:?}: {left} and {right}");
        }
    }
}

/// Without a clock on the DSP's peripherals nothing moves; it does as soon as there is one.
#[test]
fn no_clock_is_no_sound() {
    let mut n = node(false);
    run(&mut n, FRAME / 2);
    send(&mut n, 0, &[[9_000, 9_000]; 20]);
    assert_eq!(n.fab().d.mcbsps[0].n_tx, 0);
    assert!(heard(&mut n).iter().all(|p| *p == [0, 0]));
    poke(&mut n, latches::DSP_CLKM.base + 0x08, 1 << 1);
    run(&mut n, 22 * FRAME);
    assert_eq!(n.fab().d.mcbsps[0].n_tx, 1, "the word that waited");
}

/// Every section's bytes.
fn saved(n: &mut Omap1Node) -> Vec<Vec<u8>> {
    (0..n.sections().len())
        .map(|i| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            w.finish().unwrap()
        })
        .collect()
}

/// A node saved while it sounds goes on as the one it was saved from.
#[test]
fn a_saved_node_goes_on_sounding() {
    let frames: Vec<[i16; 2]> = (0..400i32)
        .map(|k| [(k * 7_919 % 20_011) as i16, (k * 6_007 % 9_973) as i16])
        .collect();
    let mut a = node(true);
    run(&mut a, FRAME / 2);
    send(&mut a, 0, &frames[..200]);
    let _ = heard(&mut a);
    let mut b = node(true);
    for (i, s) in saved(&mut a).iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    b.loaded();
    for n in [&mut a, &mut b] {
        send(n, 200, &frames[200..]);
        run(n, 500 * FRAME);
    }
    let (a, b) = (heard(&mut a), heard(&mut b));
    assert!(a.iter().any(|p| p[0] != p[1]));
    assert_eq!(a, b);
}
