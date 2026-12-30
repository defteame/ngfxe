// SPDX-License-Identifier: MPL-2.0

//! What a serial port sends the board's codec is the node's sound: at the codec's own frames, by its volumes, for as
//! long as it was sent, and the same after a save. Words the DSP's DMA sends while the MPU sleeps may be late beside the
//! DSP's run, and nobody can tell.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
use ngfxe_emu_core::surface::{PhoneIo as _, SoundContent, SurfaceParts, Tone};
use ngfxe_emu_core::{Effects, FaultPolicy, LinkItem, Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::{clocks, latches, mcbsp};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::links::port;
use ngfxe_node_omap1::{Omap1Node, REFERENCE_TICKS, SDRAM_BASE};
use ngfxe_part_audio::aic23b::{self, reg};
use ngfxe_part_wireless::outputs::{self, Channel, Output};
use support::{bytes, later_parts, load_from_before, ms};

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
        // on a board of two nodes it goes on once the links have what it sent
        n.take_sends(&mut Vec::new());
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

/// The node answers the tone for its own sound: on while the host hears something of the frames, off while they are
/// silence.
#[test]
fn the_tone_is_on_while_the_codec_sounds() {
    let mut n = node(true);
    assert_eq!(
        (n.answers(), SurfaceParts::of(&n)),
        (SurfaceParts::TONE, SurfaceParts::TONE)
    );
    run(&mut n, FRAME / 2);
    for (from, level, on) in [(0, 0, false), (160, 9_000, true), (320, 0, false)] {
        send(&mut n, from, &[[level, -level]; 160]);
        let _ = heard(&mut n);
        assert_eq!(n.panel().tone, Some(Tone { on }), "from frame {from}");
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

/// A snapshot from before the board had its amplifier loads with it as its port last told it, whatever it was told until
/// then: the node goes on as the one it was saved from. Nothing is heard where it was told nothing.
#[test]
fn a_snapshot_from_before_the_amplifier_has_it_as_its_port_last_told_it() {
    for (word, want) in [
        (None, [0, 0]),
        (Some((1, 0)), [8_019, 8_019]),
        (Some((4, 23)), [16_000, -3_000]),
        (Some((0, 31)), [0, 0]),
    ] {
        let of = |word: Option<(u8, u8)>| {
            let mut n = playing(support::amplified_node_of(still()), true);
            if let Some((mode, step)) = word {
                amplifier(&mut n, mode, step);
            }
            run(&mut n, FRAME / 2);
            n
        };
        let (mut old, mut n) = (of(word), of(Some((2, 9))));
        assert_ne!(later_parts(&mut n), later_parts(&mut old), "{word:?}");
        load_from_before(&mut n, &mut old);
        assert_eq!(later_parts(&mut n), later_parts(&mut old), "{word:?}");
        let both = [&mut old, &mut n].map(|n| {
            send(n, 0, &[[16_000, -3_000]; 80]);
            run(n, 200 * FRAME);
            heard(n)
        });
        assert_eq!(both[0], both[1], "{word:?}");
        let [left, right] = both[1][240];
        for (at, want) in [(left, want[0]), (right, want[1])] {
            assert!((at - want).abs() <= 40, "{word:?}: {left} and {right}");
        }
    }
}

/// The first station's two channels, as the other node names them, and their decoding: 8,480 on the left, -4,240 on
/// the right.
fn station() -> ([Output; 2], [u8; 32], SoundContent) {
    let of = |channel| Output { station: 0, channel };
    let form = outputs::stretch(of(Channel::Left), 0).unwrap().form;
    let pcm: Vec<i16> = [8_480, -4_240].into_iter().cycle().take(2 * 32_000).collect();
    (
        [of(Channel::Left), of(Channel::Right)],
        form.sha256,
        SoundContent::Pcm(pcm.into()),
    )
}

/// A node whose codec has its line inputs on its outputs as the phones set it for a radio, at 0 dB, its converters off.
fn radio() -> Omap1Node {
    let mut n = support::lined_node_of(still(), true).unwrap();
    n.deliver(port::PURX, LinkItem::Level(true));
    for (number, bits) in [
        (reg::PHONE_LEFT, 0x130),
        (reg::LINE_LEFT, 0x117),
        (reg::ANALOG, 0x10A),
        (reg::POWER_DOWN, 0x06E),
    ] {
        tell(&mut n, number, bits);
    }
    amplifier(&mut n, 4, 23);
    let next = n.now().0 + FRAME;
    run(&mut n, next);
    n
}

/// The other node says what its outputs carry.
fn say(n: &mut Omap1Node, words: [u16; 2]) {
    for (port, word) in [port::LINE_LEFT, port::LINE_RIGHT].into_iter().zip(words) {
        n.deliver(port, LinkItem::Word(word.into()));
    }
}

/// What the host hears of the next `frames` frames, past what it hears late.
fn next(n: &mut Omap1Node, frames: u64) -> Vec<[i16; 2]> {
    let from = n.now().0;
    run(n, from + 88 * FRAME);
    let _ = heard(n);
    run(n, from + (88 + frames) * FRAME);
    heard(n)
}

/// The sound at the codec's line inputs is heard through its bypass, left and right apart, once the host has given it:
/// at the inputs' volume and the amplifier's, on the headset's pair, and on the loudspeaker by the left headphone
/// output. The converters, whose port stands still, have no part in it.
#[test]
fn the_line_inputs_are_heard_through_the_bypass() {
    let ([left, right], sha256, content) = station();
    let mut n = radio();
    assert!(next(&mut n, 80).iter().all(|p| *p == [0, 0]), "nothing at the inputs");
    assert_eq!(n.panel().tone, Some(Tone { on: false }));
    say(&mut n, [left.word(), right.word()]);
    assert!(next(&mut n, 80).iter().all(|p| *p == [0, 0]), "not given yet");
    let mut wants = Vec::new();
    n.sound_wants(&mut wants);
    assert_eq!(wants, [sha256]);
    assert!(n.sound_supply(sha256, &content) && !n.sound_supply(sha256, &content));

    let hears = |n: &mut Omap1Node, want: [i16; 2], what: &str| {
        let got = next(n, 80);
        assert_eq!(got.len(), 160);
        assert!(got.iter().all(|p| *p == want), "{what}: {:?}", got[0]);
        let on = want != [0, 0];
        assert_eq!(n.panel().tone, Some(Tone { on }), "{what}");
    };
    hears(&mut n, [2_500, -1_250], "0 dB");
    // a word from the other node has the node look at the codec's settings, as the software's own word does
    let set = |n: &mut Omap1Node, number, bits| {
        tell(n, number, bits);
        say(n, [left.word(), right.word()]);
    };
    set(&mut n, reg::LINE_LEFT, 0x110);
    hears(&mut n, [746, -373], "10.5 dB down");
    set(&mut n, reg::LINE_LEFT, 0x197);
    hears(&mut n, [0, 0], "muted");
    set(&mut n, reg::LINE_LEFT, 0x117);
    amplifier(&mut n, 5, 23);
    set(&mut n, reg::PHONE_LEFT, 0x079);
    hears(&mut n, [2_500, 2_500], "the loudspeaker");
    set(&mut n, reg::ANALOG, 0x012);
    hears(&mut n, [0, 0], "the bypass off");
    set(&mut n, reg::ANALOG, 0x01A);
    hears(&mut n, [2_500, 2_500], "beside the converter");
    say(&mut n, [outputs::SILENT; 2]);
    hears(&mut n, [0, 0], "the other node says nothing plays");

    let why = support::lined_node_of(still(), false).err().unwrap().to_string();
    assert!(why.contains("line inputs of a codec"), "{why}");
}

/// A node saved while the line inputs play goes on as the one it was saved from, once the host has given the sound
/// again. A snapshot from before the board had the amplifier or its lines joined loads with both lines silent, and the
/// other node's next words bring them: the amplifier stands as it was told.
#[test]
fn a_saved_node_goes_on_with_its_line_inputs() {
    let ([left, right], sha256, content) = station();
    let mut a = radio();
    say(&mut a, [left.word(), right.word()]);
    let _ = next(&mut a, 80);
    assert!(a.sound_supply(sha256, &content));
    let _ = next(&mut a, 80);
    let mut b = support::lined_node_of(still(), true).unwrap();
    for (i, s) in saved(&mut a).iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    b.loaded();
    let mut waiting = Vec::new();
    b.sounds_waiting(&mut waiting);
    assert_eq!(waiting, [sha256]);
    assert!(b.sound_supply(sha256, &content));
    let goes_on = [&mut a, &mut b].map(|n| next(n, 160));
    assert!(goes_on[0].iter().all(|p| *p == [2_500, -1_250]));
    assert_eq!(goes_on[0], goes_on[1]);

    let mut old = radio();
    say(&mut old, [left.word(), right.word()]);
    let names: Vec<String> = later_parts(&mut old).into_iter().map(|(name, _)| name).collect();
    assert!(
        ["lm4855", "line-in"]
            .iter()
            .all(|l| names.iter().any(|n| n.contains(l))),
        "{names:?}"
    );
    load_from_before(&mut old, &mut a);
    assert!(next(&mut old, 80).iter().all(|p| *p == [0, 0]));
    say(&mut old, [left.word(), right.word()]);
    let _ = next(&mut old, 80);
    assert!(old.sound_supply(sha256, &content));
    assert!(next(&mut old, 80).iter().all(|p| *p == [2_500, -1_250]));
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

/// The DSP's RAM as the MPU sees it, and what its program counts in there.
const RAM: u32 = 0xE000_0000;
/// The frames of the DMA's block, and where they lie: the byte address `0x12000`.
const BLOCK: u16 = 40;
const FRAMES: u32 = RAM + 0x1_2000;

/// `MOV #v, port(#p)`.
fn port(p: u16, v: u16) -> [u8; 6] {
    let ([ph, pl], [vh, vl]) = (p.to_be_bytes(), v.to_be_bytes());
    [0xFB, 0x51, vh, vl, ph, pl]
}

/// A node whose MPU sleeps and whose DSP plays [`BLOCK`] frames again and again: its DMA's channel 1 sends each as two
/// words to `DXR2` and `DXR1` at the port's event and interrupts the DSP where `cicr` says so. Left and right lie as the
/// phone's sound program lays them, one after the other, or in turn. Beside that the DSP runs
/// `body` round and round. The port interrupts by `xintm`.
fn dsp_plays(body: &[u8], apart: bool, cicr: u16, xintm: u16) -> Omap1Node {
    dsp_plays_beside(&SLEEPING, body, apart, cicr, xintm)
}

/// An MPU that sleeps.
const SLEEPING: [u32; 6] = [
    0xE59F_5008, // LDR r5, =ARM_CKCTL
    0xE59F_6008, // LDR r6, =SETARM_IDLE
    0xE585_6004, // STR r6, [r5, #4]
    0xEAFF_FFFD, // B to the STR
    0xFFFE_CE00,
    0x0800,
];
/// One that asks for the flag of the DSP's first mailbox again and again, which brings the DSP to each question.
const ASKING: [u32; 4] = [
    0xE59F_0004, // LDR r0, =the mailboxes
    0xE1D0_21BC, // LDRH r2, [r0, #0x1C]
    0xEAFF_FFFD, // B to the LDRH
    0xFFFC_F000,
];

/// The same beside an MPU that runs `mpu`.
fn dsp_plays_beside(mpu: &[u32], body: &[u8], apart: bool, cicr: u16, xintm: u16) -> Omap1Node {
    let mut code = vec![
        0x46, 0x52, // BCLR C54CM
        0xFB, 0x92, 0x01, 0x08, 0x98, // MOV #0108h, mmap(@IVPD): the vectors at 0x10800
        0xFB, 0x00, 0x02, 0x00, 0x98, // MOV #0200h, mmap(@IER0): the DMA's channel 1
    ];
    for (p, v) in [
        (0x0001, 1),
        (0x0E02, 1),
        (0x0C20, 0x0601),
        (0x0C22, cicr),
        (0x0C24, 0x2000),
        (0x0C25, 0x0001),
        (0x0C26, 0x1804),
        (0x0C27, 0x0001),
        (0x0C28, 2),
        (0x0C29, BLOCK),
        (0x0C2A, 0u16.wrapping_sub(2 * BLOCK - 1)),
        (0x0C2B, 2 * BLOCK - 1),
        (0x0C2E, 1),
        (0x0C2F, 3u16.wrapping_neg()),
        (0x0C21, if apart { 0xF3A8 } else { 0xD3A8 }),
    ] {
        code.extend(port(p, v));
    }
    code.extend([0x46, 0xB2]); // BCLR INTM
    code.extend(body);
    let [bh, bl] = (-(body.len() as i16) - 3).to_be_bytes();
    code.extend([0x06, bh, bl]); // B to the body
    let counts = [
        0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00, // ADD #1, *(#000200h)
        0x48, 0x05, // RETI
    ];
    let vector = [0, 1, 0x04, 0x00, 0xE6, 0x6E, 9, 0x98];
    let ramp = (0..2 * BLOCK).flat_map(|k| (k.wrapping_mul(823)).to_be_bytes());
    let start = Start {
        pieces: vec![
            (CODE, bytes(mpu)),
            (RAM + 0x1_0000, code.into()),
            (RAM + 0x1_0400, counts.into()),
            (RAM + 0x1_0800 + 8 * 9, vector.into()),
            (FRAMES, ramp.collect()),
        ],
        entry: CODE,
        ..Start::default()
    };
    let mut n = playing(support::codec_node_of(start), true);
    poke(&mut n, DATA + mcbsp::SPCR2, 0);
    // boot mode 5 for the DSP, and its reset ends
    poke(&mut n, 0xFFFE_C918, 5);
    poke(&mut n, 0xFFFE_CE10, 6);
    // the port asks once the DMA waits for it
    run(&mut n, 2 * FRAME);
    poke(&mut n, DATA + mcbsp::SPCR2, mcbsp::RST | xintm << 4);
    n
}

/// The words of the codec's port go late or each in its phase: the machine is the same at every end of a run, and so is
/// the sound, while the DSP sleeps, works on its own memory, writes to what the DMA is about to send or looks at the
/// DMA; and none is late where the port tells the processors of each.
#[test]
fn a_word_taken_late_changes_nothing() {
    const SLEEPS: &[u8] = &[
        0x7A, 0x00, 0x00, 0x0C, // IDLE
    ];
    const WORKS: &[u8] = &[
        0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x01, // ADD #1, *(#000201h)
    ];
    const WRITES: &[u8] = &[
        0x0C, 0x07, 0xFF, // RPT #2047
        0x20, // NOP
        0xF7, 0x31, 0x00, 0x33, 0x00, 0x90, 0x11, // ADD #33h, *(#009011h)
        0xF7, 0x31, 0x00, 0x35, 0x00, 0x90, 0x4D, // ADD #35h, *(#00904Dh)
    ];
    const LOOKS: &[u8] = &[
        0x0C, 0x07, 0xFF, // RPT #2047
        0x20, // NOP
        0xA9, 0x51, 0x0C, 0x2C, // MOV port(#0C2Ch), AR1
        0xC9, 0x31, 0x00, 0x02, 0x02, // MOV AR1, *(#000202h)
    ];
    const HEARS: &[u8] = &[
        0xFB, 0x51, 0xFF, 0xFB, 0x48, 0x02, // MOV #0FFFBh, port(#04802h): the port's words at the DSP's handler
        0x0C, 0x07, 0xFF, // RPT #2047
        0x20, // NOP
        0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x01, // ADD #1, *(#000201h)
    ];
    for (body, apart, cicr, xintm, some) in [
        (SLEEPS, true, 0x23, 3, true),
        (WORKS, true, 0x23, 3, true),
        (WRITES, true, 0x23, 3, true),
        (WRITES, false, 0x20, 3, true),
        (LOOKS, true, 0x23, 3, true),
        (LOOKS, false, 0x10, 3, true),
        (WORKS, true, 0x08, 3, false),
        (WORKS, true, 0x23, 0, true),
        (HEARS, true, 0x23, 0, false),
        (HEARS, true, 0x23, 3, true),
    ] {
        for blocks in [false, true] {
            let start = || dsp_plays(body, apart, cicr, xintm);
            let (mut each, mut late) = (start(), start());
            assert!(each.set_speed("late-words", false));
            each.set_dsp_xlat(blocks).unwrap();
            late.set_dsp_xlat(blocks).unwrap();
            let mut t = 0;
            for step in (0u64..14).map(|k| 1 + (k * 7_919_777) % 6_000_011) {
                t += step;
                run(&mut each, t);
                run(&mut late, t);
                assert!(saved(&mut each) == saved(&mut late), "at {t} beside {body:02X?}");
            }
            let sound = heard(&mut each);
            assert!(sound.iter().any(|s| s[0] != 0), "no sound beside {body:02X?}");
            assert!(sound == heard(&mut late));
            assert!(each.fab().d.side.dma.n_blocks > 2, "the DMA stands beside {body:02X?}");
            assert_eq!(each.fab().words_were_late(), 0);
            let went = late.fab().words_were_late();
            assert_eq!(
                went != 0,
                some,
                "{went} words late beside {body:02X?}, {cicr:#x}, {xintm}"
            );
        }
    }
}

/// The DSP's program itself stops the clock of its serial ports and lets it go on (`DSP_IDLECT2`'s `EN_XORPCK`): what
/// the codec takes its clock from stands, and with it the port that sends to the codec, as when the MPU does it. A node
/// saved on the way goes on as the one it was, also in the microsecond in which the DSP did it.
#[test]
fn the_dsp_stops_its_ports_clock_and_lets_it_go_on() {
    // `RPT #32767` and a NOP, three times: some 8 frames
    let pause = [0x0C, 0x7F, 0xFF, 0x20].repeat(3);
    let body = [&port(0x4004, 0)[..], &pause, &port(0x4004, 1 << 1), &pause].concat();
    let beat = ms(1).0 / 1_000;
    let clocked = |n: &Omap1Node| n.fab().d.mcbsps[2].clock.is_some();
    let words = |n: &Omap1Node| n.fab().d.mcbsps[0].n_tx;
    for mpu in [&SLEEPING[..], &ASKING] {
        let start = || {
            let mut n = dsp_plays_beside(mpu, &body, true, 0x23, 3);
            // what its last write asks for is taken in
            let t = n.now().0 + beat;
            run(&mut n, t);
            n
        };
        let (mut a, mut b) = (start(), start());
        let (mut stood, mut went) = (0, 0);
        for turn in 0..8 {
            let was = clocked(&a);
            let mut steps = 0;
            while clocked(&a) == was {
                let t = a.now().0 + beat / 8 + 1;
                run(&mut a, t);
                steps += 1;
                assert!(steps < 200_000, "turn {turn}: the clock stays {was}");
            }
            for (i, s) in saved(&mut a).iter().enumerate() {
                let mut r = Loader::new("a node's section", s);
                b.visit_section(i, &mut r);
                assert_eq!((r.remaining(), r.into_error()), (0, None));
            }
            b.loaded();
            // past the word that is on its way
            let t = a.now().0 + FRAME;
            run(&mut a, t);
            run(&mut b, t);
            let from = words(&a);
            run(&mut a, t + 3 * FRAME);
            run(&mut b, t + 3 * FRAME);
            let sent = words(&a) - from;
            let names = a.sections().iter().map(|s| s.name.to_string()).collect::<Vec<String>>();
            let other = saved(&mut a).into_iter().zip(saved(&mut b)).zip(names);
            let differ: Vec<String> = other.filter(|((a, b), _)| a != b).map(|(_, name)| name).collect();
            assert!(differ.is_empty(), "turn {turn}, beside {:#x}: {differ:?}", mpu[0]);
            assert_ne!(clocked(&a), was, "turn {turn}: the pause is over");
            if clocked(&a) {
                went += sent;
            } else {
                stood += sent;
            }
        }
        assert_eq!(stood, 0, "words sent without a clock");
        assert!(went >= 8, "{went} words sent with it");
    }
}
