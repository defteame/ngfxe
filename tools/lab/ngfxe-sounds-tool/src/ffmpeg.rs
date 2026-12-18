// SPDX-License-Identifier: MPL-2.0

//! ffmpeg, run as a program: the sources' decoding, the resampling, and the two speech encoders whose frames the far
//! end sends. Raw 16-bit little-endian samples through pipes; nothing written to disk.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use ngfxe_sounds::Codec;

/// The program, found.
pub(crate) struct Ffmpeg {
    exe: PathBuf,
    /// Its version line's words (`ffmpeg 8.1.1`).
    pub(crate) version: String,
}

impl Ffmpeg {
    /// NGFXE_FFMPEG, else `ffmpeg` on PATH; refused with how to get one.
    pub(crate) fn find() -> Result<Ffmpeg> {
        let exe = std::env::var_os("NGFXE_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
        let out = Command::new(&exe)
            .args(["-hide_banner", "-version"])
            .output()
            .with_context(|| {
                format!(
                    "cannot run {} (NGFXE_FFMPEG, else PATH): the tool needs ffmpeg with libgsm and OpenCORE AMR-NB",
                    exe.display()
                )
            })?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text.lines().next().unwrap_or_default();
        let v = first.split_whitespace().nth(2).unwrap_or("?");
        let v = v.split('-').next().unwrap_or(v);
        Ok(Ffmpeg {
            exe,
            version: format!("ffmpeg {v}"),
        })
    }

    /// The encoder behind a codec's frames, as text.
    pub(crate) fn codec_version(&self, codec: Codec) -> String {
        match codec {
            Codec::Fr => format!("{} libgsm", self.version),
            Codec::Amr12_2 | Codec::Amr10_2 | Codec::Amr7_95 | Codec::Amr4_75 => {
                format!("{} libopencore_amrnb", self.version)
            }
        }
    }

    /// Runs ffmpeg with `args`, `input` on its standard input: its standard output.
    fn pipe(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
        let mut c = Command::new(&self.exe);
        c.args(["-nostdin", "-hide_banner", "-v", "error"]).args(args);
        c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().context("cannot start ffmpeg")?;
        let writer = input.map(|bytes| {
            let mut stdin = child.stdin.take();
            let data = bytes.to_vec();
            std::thread::spawn(move || {
                if let Some(s) = stdin.as_mut() {
                    let _ = s.write_all(&data);
                }
            })
        });
        let out = child.wait_with_output().context("ffmpeg did not finish")?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        if !out.status.success() {
            bail!("ffmpeg {:?}: {}", args, String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(out.stdout)
    }

    /// A source's samples as ffmpeg decodes it, at its own rate and channels.
    pub(crate) fn decode_native(&self, file: &Path) -> Result<(Vec<i16>, u32, u8)> {
        let f = file.to_str().ok_or_else(|| anyhow!("a source's path is not UTF-8"))?;
        let probe = Command::new(self.exe.with_file_name(probe_name(&self.exe)))
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=sample_rate,channels",
                "-of",
                "csv=p=0",
                f,
            ])
            .output()
            .context("cannot run ffprobe beside ffmpeg")?;
        let text = String::from_utf8_lossy(&probe.stdout);
        let mut it = text.trim().split(',');
        let rate: u32 = it.next().unwrap_or_default().trim().parse().context("ffprobe's rate")?;
        let channels: u8 = it
            .next()
            .unwrap_or_default()
            .trim()
            .parse()
            .context("ffprobe's channels")?;
        let raw = self.pipe(&["-i", f, "-f", "s16le", "-acodec", "pcm_s16le", "-"], None)?;
        Ok((samples(&raw), rate, channels))
    }

    /// A source resampled to `rate` with `channels` (ffmpeg's resampler, its defaults; two channels to one: its
    /// down-mix).
    pub(crate) fn resample(&self, file: &Path, rate: u32, channels: u8) -> Result<Vec<i16>> {
        let f = file.to_str().ok_or_else(|| anyhow!("a source's path is not UTF-8"))?;
        let (r, c) = (rate.to_string(), channels.to_string());
        let raw = self.pipe(
            &[
                "-i",
                f,
                "-ar",
                &r,
                "-ac",
                &c,
                "-f",
                "s16le",
                "-acodec",
                "pcm_s16le",
                "-",
            ],
            None,
        )?;
        Ok(samples(&raw))
    }

    /// 8 kHz mono samples through an encoder: its output's bytes (`-c:a codec -f format`, with `extra` arguments).
    pub(crate) fn encode8k(&self, pcm: &[i16], codec_args: &[&str]) -> Result<Vec<u8>> {
        let mut args = vec!["-f", "s16le", "-ar", "8000", "-ac", "1", "-i", "-"];
        args.extend_from_slice(codec_args);
        args.push("-");
        self.pipe(&args, Some(&ngfxe_sounds::pcm_bytes(pcm)))
    }

    /// An `.amr` file decoded by OpenCORE (8 kHz mono, raw).
    pub(crate) fn decode_amr(&self, amr: &[u8]) -> Result<Vec<u8>> {
        self.pipe(
            &[
                "-c:a",
                "libopencore_amrnb",
                "-f",
                "amr",
                "-i",
                "-",
                "-f",
                "s16le",
                "-acodec",
                "pcm_s16le",
                "-",
            ],
            Some(amr),
        )
    }
}

/// ffprobe's name beside ffmpeg's.
fn probe_name(exe: &Path) -> String {
    let ext = exe
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    format!("ffprobe{ext}")
}

/// 16-bit little-endian samples.
pub(crate) fn samples(raw: &[u8]) -> Vec<i16> {
    raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}
