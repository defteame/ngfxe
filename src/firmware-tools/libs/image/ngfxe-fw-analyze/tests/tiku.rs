// SPDX-License-Identifier: MPL-2.0

//! TIKU's DSP programs analysed, on synthetic inputs built here in code (never cut from firmware): the fixed-point
//! measures (`log2`, the entropy, the chi-square) against values worked by hand; the compressed audio framing on
//! synthetic MPEG audio and ADTS frames, and its negative controls (too few frames, a broken chain); and the whole
//! analysis on a synthetic image (an A-DSP whose boot block copies one section out of the window, beside a run of
//! seeded noise that nothing claims and a run of ADTS frames): every byte classed, the noise a dense, uniform,
//! untouched run between the loaded pieces, the frames a stream.

use ngfxe_fw_analyze::audio::{StreamKind, streams};
use ngfxe_fw_analyze::c55x::View;
use ngfxe_fw_analyze::c55x::tiku::{ByteClass, TikuView, analyse_image};
use ngfxe_fw_analyze::stats::{chi_square, entropy, entropy_q32, log2_q32};
use ngfxe_fw_mcu::tiku::dsp::load::Limits;
use ngfxe_fw_mcu::tiku::dsp::{self, PAGE, WINDOW_DATA, WINDOW_FLASH, Window};
use ngfxe_isa_c55x::encode::encode_bits;

const ONE: u64 = 1 << 32;

#[test]
fn log2_is_exact_on_powers_of_two_and_close_elsewhere() {
    assert_eq!(log2_q32(1), 0);
    assert_eq!(log2_q32(2), ONE);
    assert_eq!(log2_q32(256), 8 * ONE);
    assert_eq!(log2_q32(1 << 40), 40 * ONE);
    // log2 3 = 1.584962500721156…: within 2^-28
    let x = log2_q32(3) as f64 / ONE as f64;
    assert!((x - 1.584_962_500_721_156).abs() < 4e-9, "{x}");
    assert!((1..2000u64).all(|v| log2_q32(v) < log2_q32(v + 1)));
}

#[test]
fn the_entropy_and_chi_square_are_worked_values() {
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(entropy_q32(&all), 8 * ONE);
    assert_eq!(entropy(&[7u8; 300]), 0.0);
    assert_eq!(entropy_q32(&[0, 1, 0, 1, 0, 1, 0, 1]), ONE);
    assert_eq!(chi_square(&all), 0.0);
    // one value 256 times: [(256·256 − 256)² + 255 · 256²] / (256 · 256)
    assert_eq!(chi_square(&[9u8; 256]), 65_280.0);
    assert_eq!(entropy(&[]), 0.0);
}

/// `n` MPEG-1 layer III frames at 96 kbit/s and 44.1 kHz without padding (313 bytes each), zero payloads.
fn mp3(n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..n {
        let mut f = vec![0u8; 313];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0x70, 0x44]);
        out.extend(f);
    }
    out
}

/// `n` ADTS frames of 200 bytes at 32 kHz.
fn adts(n: usize) -> Vec<u8> {
    let len: u32 = 200;
    let mut out = Vec::new();
    for _ in 0..n {
        let mut f = vec![0x5Au8; len as usize];
        f[..6].copy_from_slice(&[
            0xFF,
            0xF1,
            0x54,
            0x40 | ((len >> 11) & 3) as u8,
            ((len >> 3) & 0xFF) as u8,
            (((len & 7) << 5) | 0x1F) as u8,
        ]);
        out.extend(f);
    }
    out
}

#[test]
fn audio_streams_are_found_by_their_framing() {
    let mut b = vec![0x11u8; 100];
    b.extend(mp3(10));
    b.extend([0x22u8; 33]);
    b.extend(adts(9));
    let s = streams(&b, 0x1000);
    assert_eq!(s.len(), 2);
    assert_eq!(
        (s[0].kind, s[0].start, s[0].end, s[0].frames, s[0].rate, s[0].kbps),
        (
            StreamKind::Mpeg { version: 1, layer: 3 },
            0x1000 + 100,
            0x1000 + 100 + 3130,
            10,
            44_100,
            96
        )
    );
    assert_eq!((s[1].kind, s[1].frames, s[1].rate), (StreamKind::Adts, 9, 32_000));
    // too few frames; a chain broken in its middle is two short chains
    assert!(streams(&mp3(7), 0).is_empty());
    let mut broken = mp3(6);
    broken.extend([0u8; 5]);
    broken.extend(mp3(6));
    assert!(streams(&broken, 0).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// The whole analysis on a synthetic image

/// Writes DSP-order bytes at flash `at` of a little-endian image.
fn put(img: &mut [u8], at: u32, bytes: &[u8]) {
    for (k, b) in bytes.iter().enumerate() {
        img[(at as usize + k) ^ 1] = *b;
    }
}

fn ins(bits: &str, f: &[(u8, u32)]) -> Vec<u8> {
    encode_bits(bits, f, false, None, &[]).unwrap().bytes().to_vec()
}

const ADSP: u32 = 0x0080_0000;
const SECTION: u32 = 0x4000;
const SECTION_WORDS: u32 = 0x400;
const NOISE: (u32, u32) = (0x8000, 0xC000);
const FRAMES: u32 = 0xD000;

/// An A-DSP whose boot block (at `0x800100`) copies `SECTION_WORDS` words from `SECTION` to data word `0x10080` and
/// ends in `B $`; seeded noise at `NOISE`; ADTS frames at `FRAMES`; a C-DSP head two pages up.
fn image() -> Vec<u8> {
    let mut img = vec![0xFFu8; 0x0086_0000];
    put(&mut img, ADSP + 0x100, &[0x12, 0x34, 0x00, 0x00, 0x00, 0x08]);
    put(
        &mut img,
        ADSP + 0x106,
        &[0x6A, 0x80, 0x01, 0x00, 0x20, 0x20, 0x20, 0x20],
    );
    let src = WINDOW_DATA + (ADSP - WINDOW_FLASH + SECTION) / 2;
    let mut boot = Vec::new();
    boot.extend(ins("01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x0D7E)]));
    boot.extend(ins("0001011E xxxxxkkk kkkk0010", &[(b'k', src >> 16)]));
    boot.extend(ins(
        "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
        &[(b'K', src & 0xFFFF), (b'D', 14)],
    ));
    boot.extend(ins("0001011E xxxxxkkk kkkk0001", &[(b'k', 1)]));
    boot.extend(ins("01110110 KKKKKKKK KKKKKKKK DDDD10xx", &[(b'K', 0x0080), (b'D', 9)]));
    boot.extend(ins(
        "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
        &[(b'K', SECTION_WORDS - 1), (b'D', 11)],
    ));
    boot.extend(ins("0101001E SSSS1100", &[(b'S', 11)]));
    boot.extend(ins("0100100E xxxxx000", &[]));
    boot.extend(ins(
        "10000000 mmmmmmnn nnnn01xx",
        &[(b'm', (6 << 3) | 1), (b'n', (1 << 3) | 1)],
    ));
    // B $: a 16-bit relative branch to itself
    boot.extend(ins("0000011E LLLLLLLL LLLLLLLL", &[(b'L', 0xFFFD)]));
    let mut block = vec![0x20u8; 0x500];
    block[..boot.len()].copy_from_slice(&boot);
    put(&mut img, ADSP + 0x206, &block);
    // the section: something the loader copies (NOP_16s)
    let sec: Vec<u8> = (0..SECTION_WORDS).flat_map(|_| [0x5E, 0x80]).collect();
    put(&mut img, ADSP + SECTION, &sec);
    // seeded noise (a 64-bit LCG's high bytes)
    let mut x: u64 = 0x0123_4567_89AB_CDEF;
    let noise: Vec<u8> = (NOISE.0..NOISE.1)
        .map(|_| {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (x >> 56) as u8
        })
        .collect();
    put(&mut img, ADSP + NOISE.0, &noise);
    put(&mut img, ADSP + FRAMES, &adts(12));
    // a C-DSP head, so that the A-DSP's program ends at its start
    let pat: Vec<u8> = (0..48).map(|k| if k % 3 == 0 { 0x00 } else { 0xFF }).collect();
    put(&mut img, ADSP + 2 * PAGE, &pat);
    img
}

#[test]
fn the_view_maps_loads_and_the_window() {
    let img = image();
    let w = Window::of(&img);
    let p = dsp::programs(&img)[0];
    let h = dsp::handover(&w, &p).unwrap();
    let walk = dsp::walk(&w, &h, &Limits::DEFAULT).unwrap();
    let v = TikuView::new(&w, &h, &walk);
    // the boot block at its destination, the section at its own, the window in place
    assert_eq!(v.to_flash(0x0080_0100), Some(ADSP + 0x206));
    assert_eq!(v.to_flash(0x0002_0100 + 6), Some(ADSP + SECTION + 6));
    assert_eq!(v.to_flash(0x00E0_1234), Some(WINDOW_FLASH + 0x1234));
    assert_eq!(v.code(0x0002_0100).map(|c| c.len()), Some((SECTION_WORDS * 2) as usize));
    assert_eq!(v.to_flash(0x0003_0000), None);
}

#[test]
fn the_analysis_classes_every_byte_and_places_the_fill() {
    let img = image();
    let all = analyse_image(&img, &Limits::DEFAULT);
    assert_eq!(all.len(), 2);
    let r = all[0].1.as_ref().unwrap();
    assert_eq!(r.walk.loads.len(), 1);
    assert_eq!(r.bytes(ByteClass::Handover), 8 + 0x500);
    assert_eq!(r.bytes(ByteClass::Loaded), SECTION_WORDS * 2);
    let total: u32 = r.classes.iter().map(|(_, n)| n).sum();
    assert_eq!(total, r.program.len());
    // the noise: one dense run, nothing claims or reaches it, uniform, placed between the section and the frames
    let d: Vec<_> = r.dense.iter().filter(|d| d.windows >= 8).collect();
    assert_eq!(d.len(), 1, "{:?}", r.dense);
    assert_eq!((d[0].start, d[0].end), (ADSP + NOISE.0, ADSP + NOISE.1));
    assert!(d[0].untouched());
    assert_eq!(d[0].uniform(), Some(true));
    assert_eq!(d[0].after, ADSP + SECTION + SECTION_WORDS * 2);
    assert!(d[0].entropy > 7.9);
    // the frames: a stream
    assert_eq!(r.streams.len(), 1);
    assert_eq!(
        (r.streams[0].kind, r.streams[0].start, r.streams[0].frames),
        (StreamKind::Adts, ADSP + FRAMES, 12)
    );
    // the descent reached the boot block's code, and stopped nowhere
    assert!(r.reach.instructions() >= 9);
    assert!(r.stops().iter().all(|(_, n)| *n == 0));
}
