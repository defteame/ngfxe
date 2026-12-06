// SPDX-License-Identifier: MPL-2.0

//! The far end's frames (the full rate and AMR 12.2 alone): an item's 8 kHz samples through ffmpeg's encoders, each
//! frame's bits put in the order the far end hands the channel coder, and packed bit k as bit `k mod 8` of octet
//! `k div 8` (`ngfxe_gsm::coding::octets_of_bits`).
//!
//! - **The full rate**: libgsm's frames (33 octets: the signature `0xD`, then 46.010 Table 1.1's 76 parameters,
//!   most significant bit first) read as parameters and put in 45.003 Table 2's order, d(0..259)
//!   (`ngfxe_gsm::coding::tch_fs::fr::d_of_params`).
//! - **AMR 12.2 kbit/s**: OpenCORE's frames as RFC 4867's storage format carries them (a table-of-contents octet, then
//!   the bits in their order of importance, most significant first) read back to 26.090's order s(1..244) through
//!   45.003 §3.9.4.2's sorting (`ngfxe_gsm::coding::tch_afs::s_of_d`). The enhanced full rate's frames are these bits
//!   (the far end's preliminary coding, 45.003 §3.1.1).

use std::path::Path;

use anyhow::{Context, Result, bail};
use ngfxe_gsm::coding::octets_of_bits;
use ngfxe_gsm::coding::tch_afs::{Mode, s_of_d};
use ngfxe_gsm::coding::tch_fs::fr;

use crate::ffmpeg::{Ffmpeg, samples};

/// The bits of `bytes` from bit `at`, most significant first, `n` of them.
fn take_msb(bytes: &[u8], at: &mut usize, n: u8) -> u16 {
    let mut v = 0u16;
    for _ in 0..n {
        let bit = (bytes[*at / 8] >> (7 - *at % 8)) & 1;
        v = (v << 1) | u16::from(bit);
        *at += 1;
    }
    v
}

/// A libgsm frame's 76 parameters.
fn gsm_params(frame: &[u8]) -> Result<[u16; fr::PARAMS]> {
    if frame.len() != 33 || frame[0] >> 4 != 0xD {
        bail!("not a libgsm frame (33 octets, the signature 0xD)");
    }
    let mut at = 4usize;
    let mut p = [0u16; fr::PARAMS];
    for (v, &w) in p.iter_mut().zip(&fr::WIDTHS) {
        *v = take_msb(frame, &mut at, w);
    }
    Ok(p)
}

/// The full rate's frames of `pcm` (8 kHz mono): the file's bytes and the frames' count.
pub(crate) fn fr(ff: &Ffmpeg, pcm: &[i16]) -> Result<(Vec<u8>, u64)> {
    let raw = ff.encode8k(pcm, &["-c:a", "libgsm", "-f", "gsm"])?;
    if raw.len() % 33 != 0 {
        bail!("libgsm's output is not whole 33-octet frames");
    }
    let mut out = Vec::with_capacity(raw.len());
    for f in raw.chunks_exact(33) {
        let d = fr::d_of_params(&gsm_params(f)?);
        let mut o = [0u8; 33];
        octets_of_bits(&d, &mut o);
        out.extend_from_slice(&o);
    }
    Ok((out, (raw.len() / 33) as u64))
}

/// OpenCORE's 12.2 kbit/s frames (an `.amr` file): each frame's bits s(1..244) in 26.090's order.
fn amr_frames(raw: &[u8]) -> Result<Vec<[u8; 244]>> {
    let body = raw
        .strip_prefix(b"#!AMR\n")
        .context("not an AMR storage file (#!AMR)")?;
    let mut out = Vec::new();
    for f in body.chunks(32) {
        if f.len() != 32 || (f[0] >> 3) & 15 != 7 {
            bail!(
                "a frame that is not a 12.2 kbit/s speech frame (its table of contents {:#04x})",
                f[0]
            );
        }
        let mut d = [0u8; 244];
        let mut at = 0usize;
        for b in &mut d {
            *b = take_msb(&f[1..], &mut at, 1) as u8;
        }
        let mut s = [0u8; 244];
        s_of_d(Mode::Afs12_2, &d, &mut s);
        out.push(s);
    }
    Ok(out)
}

/// AMR 12.2's frames of `pcm` (8 kHz mono): the file's bytes and the frames' count.
pub(crate) fn amr122(ff: &Ffmpeg, pcm: &[i16]) -> Result<(Vec<u8>, u64)> {
    let raw = ff.encode8k(pcm, &["-c:a", "libopencore_amrnb", "-b:a", "12.2k", "-f", "amr"])?;
    let frames = amr_frames(&raw)?;
    let mut out = Vec::with_capacity(frames.len() * 31);
    for s in &frames {
        let mut o = [0u8; 31];
        octets_of_bits(s, &mut o);
        out.extend_from_slice(&o);
    }
    Ok((out, frames.len() as u64))
}

/// 16-bit words of a 3GPP sequence file (little-endian).
fn words(path: &Path) -> Result<Vec<u16>> {
    let b = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// `codecs`: the encoders' frames against the 3GPP material.
pub(crate) fn oracle(fr_dir: &Path, amr_dir: &Path, amr_decoder: &Path) -> Result<bool> {
    let ff = Ffmpeg::find()?;
    // 46.010: Seq01.inp (13-bit samples in 16-bit words, left-justified) against Seq01.cod's 76 parameters a frame
    let inp: Vec<i16> = words(&fr_dir.join("Seq01.inp"))?.iter().map(|&w| w as i16).collect();
    let cod = words(&fr_dir.join("Seq01.cod"))?;
    let raw = ff.encode8k(&inp, &["-c:a", "libgsm", "-f", "gsm"])?;
    let mut fr_same = 0usize;
    let mut fr_n = 0usize;
    for (f, want) in raw.chunks_exact(33).zip(cod.chunks_exact(fr::PARAMS)) {
        fr_n += 1;
        if gsm_params(f)?.iter().zip(want).all(|(a, b)| a == b) {
            fr_same += 1;
        }
    }
    println!("codecs: the full rate, libgsm over 46.010's Seq01: {fr_same} of {fr_n} frames' parameters Seq01.cod's");
    // 26.074's T00.INP through OpenCORE, its bits read back to 26.090's order and written as 26.073's serial file
    // (250 words a frame: the frame type, the 244 bits, the mode, four zeros), decoded by the reference decoder: the
    // same samples as OpenCORE's own decoding of its frames when the order is right (OpenCORE keeps no homing frame,
    // so the first two frames, the input's homing frame and the one after it, are left out)
    let inp = samples(&std::fs::read(amr_dir.join("T_INP").join("T00.INP")).context("T_INP/T00.INP")?);
    let raw = ff.encode8k(&inp, &["-c:a", "libopencore_amrnb", "-b:a", "12.2k", "-f", "amr"])?;
    let got = amr_frames(&raw)?;
    let mut serial: Vec<u8> = Vec::with_capacity(got.len() * 500);
    for s in &got {
        let mut w = vec![0u16; 250];
        for (k, &b) in s.iter().enumerate() {
            w[1 + k] = u16::from(b);
        }
        w[245] = 7;
        for x in w {
            serial.extend_from_slice(&x.to_le_bytes());
        }
    }
    let tmp = ngfxe_testkit::scratch::TempDir::new("sounds-codecs").map_err(anyhow::Error::msg)?;
    let (cod_path, out_path) = (tmp.path().join("t00.cod"), tmp.path().join("t00.out"));
    std::fs::write(&cod_path, &serial)?;
    let st = std::process::Command::new(amr_decoder)
        .arg(&cod_path)
        .arg(&out_path)
        .output()
        .with_context(|| format!("cannot run the reference decoder {}", amr_decoder.display()))?;
    if !st.status.success() {
        bail!("the reference decoder failed");
    }
    let reference = samples(&std::fs::read(&out_path)?);
    let own = samples(&ff.decode_amr(&raw)?);
    let skip = 2 * 160;
    let n = reference.len().min(own.len());
    let equal = (skip..n).filter(|&i| reference[i] == own[i]).count();
    println!(
        "codecs: AMR 12.2, OpenCORE's frames of 26.074's T00 in 26.090's order through the reference decoder: {equal} of \
         {} samples OpenCORE's own decoding's",
        n - skip
    );
    Ok(fr_same == fr_n && fr_n > 0 && n > skip && equal * 1000 >= (n - skip) * 999)
}
