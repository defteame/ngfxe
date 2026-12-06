// SPDX-License-Identifier: MPL-2.0

//! The WAV file: mono 16-bit PCM, written as the sound is rendered (`--audio-out`) and read back (`--mic`, the tests
//! that assert on sound).
//!
//! The writer streams: the 44-byte header goes out first with no samples counted, the samples follow as they come,
//! and the RIFF and data sizes are patched when the file is closed, so a run that ends early still leaves a valid
//! file up to the last block written. Little-endian whatever the host, as RIFF requires. The bytes are pinned exactly:
//! the canonical header, the clamp of a data size past 4 GiB (`0xFFFFFFD3`), the samples a failed write still adds to
//! the count (they are counted before the write is checked).
//!
//! The reader walks the chunks as a stdio reader does over a `FILE`: `fmt ` must say PCM, mono, 16 bits; `data`
//! must come after it; a chunk is skipped by seeking past it, pad byte included. The seeks are the MSVC runtime's: a
//! relative seek by a 32-bit `long` offset, so a chunk of 2 GiB or more seeks backwards and fails, and a seek past
//! the end succeeds and the next read fails. Only an adversarial file sees the difference from a 64-bit `long`.

use std::io::{Seek, SeekFrom, Write};

use ngfxe_bytes::endian::{le_u16, le_u32};

use crate::files::Store;

/// The header's length.
pub const HEADER_LEN: usize = 44;

/// Why a WAV could not be written or read (the result codes, as printed).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WavError {
    /// A rate of 0 (`ERR_INVAL`).
    Inval,
    /// A write, the seek back to the header or the close failed (`ERR_IO`).
    Io,
    /// Not a mono 16-bit PCM WAV (`ERR_FORMAT`).
    Format,
}

impl core::fmt::Display for WavError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            WavError::Inval => "ERR_INVAL",
            WavError::Io => "ERR_IO",
            WavError::Format => "ERR_FORMAT",
        })
    }
}

impl std::error::Error for WavError {}

fn le16(p: &mut [u8], v: u32) {
    p[0] = v as u8;
    p[1] = (v >> 8) as u8;
}

fn le32(p: &mut [u8], v: u32) {
    p[..4].copy_from_slice(&v.to_le_bytes());
}

/// The canonical 44-byte header for `frames` mono 16-bit samples at `rate` Hz: the data size clamped at `0xFFFFFFD3`
/// (so the RIFF size fits), the byte rate `rate × 2` wrapping at 2^32.
#[must_use]
pub fn header(rate: u32, frames: u64) -> [u8; HEADER_LEN] {
    let data = frames.wrapping_mul(2);
    let d32 = if data > 0xFFFF_FFD3 { 0xFFFF_FFD3 } else { data as u32 };
    let mut h = [0u8; HEADER_LEN];
    h[0..4].copy_from_slice(b"RIFF");
    le32(&mut h[4..], 36 + d32);
    h[8..16].copy_from_slice(b"WAVEfmt ");
    le32(&mut h[16..], 16); // the fmt chunk's size
    le16(&mut h[20..], 1); // PCM
    le16(&mut h[22..], 1); // mono
    le32(&mut h[24..], rate);
    le32(&mut h[28..], rate.wrapping_mul(2)); // bytes per second
    le16(&mut h[32..], 2); // block align
    le16(&mut h[34..], 16); // bits per sample
    h[36..40].copy_from_slice(b"data");
    le32(&mut h[40..], d32);
    h
}

/// A WAV being written into any seekable sink: a native file, or the web's OPFS handle.
#[derive(Debug)]
pub struct WavWriter<W: Write + Seek> {
    f: W,
    rate: u32,
    frames: u64,
    failed: bool,
}

impl<W: Write + Seek> WavWriter<W> {
    /// Starts a WAV at `rate` Hz in `f`: the header, no samples yet.
    ///
    /// # Errors
    ///
    /// [`WavError::Inval`] for a rate of 0; [`WavError::Io`] when the header could not be written (the writer is then
    /// dropped).
    pub fn new(mut f: W, rate: u32) -> Result<WavWriter<W>, WavError> {
        if rate == 0 {
            return Err(WavError::Inval);
        }
        if f.write_all(&header(rate, 0)).is_err() {
            return Err(WavError::Io);
        }
        Ok(WavWriter {
            f,
            rate,
            frames: 0,
            failed: false,
        })
    }

    /// Appends samples (512 at a time, as a 1 KiB buffer holds them): a write that fails marks the file failed and
    /// the samples still count.
    pub fn write(&mut self, pcm: &[i16]) {
        let mut buf = [0u8; 1024];
        for chunk in pcm.chunks(buf.len() / 2) {
            for (k, s) in chunk.iter().enumerate() {
                buf[2 * k..2 * k + 2].copy_from_slice(&s.to_le_bytes());
            }
            if self.f.write_all(&buf[..2 * chunk.len()]).is_err() {
                self.failed = true;
            }
            self.frames += chunk.len() as u64;
        }
    }

    /// The samples written so far.
    #[must_use]
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// The rate.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    /// Patches the sizes into the header and flushes; the samples written.
    ///
    /// # Errors
    ///
    /// [`WavError::Io`] when a write failed, now or before (the header is patched all the same).
    pub fn close(self) -> Result<u64, WavError> {
        self.finish().1
    }

    /// [`WavWriter::close`], handing the sink back (a test reads what was written; the web keeps its handle).
    pub fn finish(mut self) -> (W, Result<u64, WavError>) {
        let h = header(self.rate, self.frames);
        if self.f.seek(SeekFrom::Start(0)).is_err() || self.f.write_all(&h).is_err() {
            self.failed = true;
        }
        if self.f.flush().is_err() {
            self.failed = true;
        }
        let r = if self.failed {
            Err(WavError::Io)
        } else {
            Ok(self.frames)
        };
        (self.f, r)
    }
}

/// Creates `path` in `store` for a WAV at `rate` Hz (the file created or truncated, then the header).
///
/// # Errors
///
/// [`WavError::Inval`] for a rate of 0; [`WavError::Io`] when the file cannot be created or its header written.
pub fn create<S: Store + ?Sized>(store: &S, path: &str, rate: u32) -> Result<WavWriter<S::File>, WavError> {
    if rate == 0 {
        return Err(WavError::Inval);
    }
    WavWriter::new(store.create(path).map_err(|_| WavError::Io)?, rate)
}

/// A WAV's sound: its rate and its samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wav {
    /// Samples per second, as the file says (0 is read: the reader takes any rate).
    pub rate: u32,
    /// The samples.
    pub samples: Vec<i16>,
}

/// A read cursor with a stdio `FILE`'s semantics under the MSVC runtime: reads short at the end, a relative seek by a
/// 32-bit `long` that fails before the start and succeeds past the end.
struct Cursor<'a> {
    d: &'a [u8],
    pos: u64,
}

impl<'a> Cursor<'a> {
    /// `n` bytes, or `None` when fewer remain (a short `fread`).
    fn read(&mut self, n: usize) -> Option<&'a [u8]> {
        let start = usize::try_from(self.pos).ok()?;
        let end = start.checked_add(n)?;
        let b = self.d.get(start..end)?;
        self.pos += n as u64;
        Some(b)
    }

    /// A relative seek by a 32-bit offset, as `fseek` with a 32-bit `long`: refused below zero, where it would read a
    /// chunk again forever.
    fn seek_u32(&mut self, off: u32) -> bool {
        let rel = i64::from(off as i32);
        if rel < 0 {
            return false;
        }
        match self.pos.checked_add_signed(rel) {
            Some(p) => {
                self.pos = p;
                true
            }
            None => false,
        }
    }
}

/// A file's bytes read as a WAV: the rate and the samples of a mono 16-bit PCM WAV.
///
/// # Errors
///
/// [`WavError::Format`] for anything else: not RIFF/WAVE, a `fmt ` that is not PCM mono 16-bit, `data` before
/// `fmt `, a chunk that runs past the end.
pub fn read(bytes: &[u8]) -> Result<Wav, WavError> {
    let mut c = Cursor { d: bytes, pos: 0 };
    let h = c.read(12).ok_or(WavError::Format)?;
    if &h[0..4] != b"RIFF" || &h[8..12] != b"WAVE" {
        return Err(WavError::Format);
    }
    let mut rate = 0u32;
    let mut fmt_ok = false;
    while let Some(ch) = c.read(8) {
        let Some(len) = le_u32(ch, 4) else { break };
        match &ch[0..4] {
            b"fmt " => {
                if len < 16 {
                    break;
                }
                let Some(fm) = c.read(16) else { break };
                if le_u16(fm, 0) != Some(1) || le_u16(fm, 2) != Some(1) || le_u16(fm, 14) != Some(16) {
                    break;
                }
                let Some(r) = le_u32(fm, 4) else { break };
                rate = r;
                fmt_ok = true;
                if len > 16 && !c.seek_u32(len.wrapping_sub(16).wrapping_add(len & 1)) {
                    break;
                }
            }
            b"data" => {
                if !fmt_ok {
                    break;
                }
                let Some(raw) = c.read(len as usize) else { break };
                let samples = raw.chunks_exact(2).map(|p| i16::from_le_bytes([p[0], p[1]])).collect();
                return Ok(Wav { rate, samples });
            }
            _ => {
                if !c.seek_u32(len.wrapping_add(len & 1)) {
                    break;
                }
            }
        }
    }
    Err(WavError::Format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor as IoCursor};

    /// 3,000 samples in two writes, read back equal; the header's fields.
    #[test]
    fn written_and_read_back_equal() {
        let x: Vec<i16> = (0..3000i32).map(|i| (((i * 97) & 0xFFFF) - 32768) as i16).collect();
        let mut w = WavWriter::new(IoCursor::new(Vec::new()), 16_000).unwrap();
        w.write(&x[..1000]);
        w.write(&x[1000..]);
        assert_eq!(w.frames(), 3000);
        let (sink, r) = w.finish();
        assert_eq!(r, Ok(3000));
        let bytes = sink.into_inner();
        assert_eq!(bytes.len(), HEADER_LEN + 6000);
        let back = read(&bytes).unwrap();
        assert_eq!(back.rate, 16_000);
        assert_eq!(back.samples, x);
        let h = &bytes[..HEADER_LEN];
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(&h[8..16], b"WAVEfmt ");
        assert_eq!(&h[36..40], b"data");
        assert_eq!(le_u32(h, 4), Some(36 + 6000));
        assert_eq!(le_u32(h, 40), Some(6000));
        assert_eq!(le_u16(h, 20), Some(1), "PCM");
        assert_eq!(le_u16(h, 22), Some(1), "mono");
        assert_eq!(le_u16(h, 34), Some(16), "bits");
    }

    /// A file closed with no sample is the header alone, sizes 36 and 0 (what `--audio-out` leaves of a run that
    /// renders nothing, and of one refused after the file is opened: the header written at the open).
    #[test]
    fn an_empty_wav_is_its_header() {
        let (sink, r) = WavWriter::new(IoCursor::new(Vec::new()), 16_000).unwrap().finish();
        assert_eq!(r, Ok(0));
        assert_eq!(sink.into_inner(), header(16_000, 0));
        assert_eq!(le_u32(&header(16_000, 0), 4), Some(36));
    }

    /// A sink that refuses every write after the header: the samples still count and the close says so.
    #[test]
    fn a_failed_write_counts_its_samples_and_fails_the_close() {
        struct Full(IoCursor<Vec<u8>>);
        impl Write for Full {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if self.0.position() >= HEADER_LEN as u64 && b.len() != HEADER_LEN {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                self.0.write(b)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        impl Seek for Full {
            fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
                self.0.seek(p)
            }
        }
        let mut w = WavWriter::new(Full(IoCursor::new(Vec::new())), 8000).unwrap();
        w.write(&[5; 700]);
        assert_eq!(w.frames(), 700);
        let (sink, r) = w.finish();
        assert_eq!(r, Err(WavError::Io));
        assert_eq!(
            le_u32(&sink.0.into_inner(), 40),
            Some(1400),
            "the header is patched all the same"
        );
    }

    #[test]
    fn a_rate_of_zero_is_refused_and_junk_is_not_a_wav() {
        assert_eq!(
            WavWriter::new(IoCursor::new(Vec::new()), 0).map(|_| ()),
            Err(WavError::Inval)
        );
        assert_eq!(read(b"not a wave file at all"), Err(WavError::Format));
        assert_eq!(read(&header(8000, 0)[..40]), Err(WavError::Format), "no data chunk");
        // data before fmt
        let mut v = b"RIFF\0\0\0\0WAVEdata\x02\0\0\0\x01\x02".to_vec();
        assert_eq!(read(&v), Err(WavError::Format));
        // stereo
        v = header(8000, 1).to_vec();
        v[22] = 2;
        v.extend_from_slice(&[0, 0]);
        assert_eq!(read(&v), Err(WavError::Format));
    }

    #[test]
    fn chunks_are_skipped_with_their_pad_byte_and_a_long_fmt_is_read() {
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend_from_slice(b"LIST\x03\0\0\0abc\0"); // 3 bytes and the pad
        v.extend_from_slice(b"fmt \x12\0\0\0");
        v.extend_from_slice(&[1, 0, 1, 0, 0x40, 0x1F, 0, 0, 0x80, 0x3E, 0, 0, 2, 0, 16, 0, 0xAA, 0xBB]);
        v.extend_from_slice(b"data\x05\0\0\0\x01\x00\x02\x00\x03");
        let r = read(&v).unwrap();
        assert_eq!(r.rate, 8000);
        assert_eq!(r.samples, [1, 2], "an odd byte at the end is not a sample");
        // a chunk of 2 GiB seeks backwards under a 32-bit long: refused, also where the seek would land on its own
        // header (a skipped chunk's, a long `fmt `'s), which would be read again forever
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend_from_slice(b"junk\xF0\xFF\xFF\xFF");
        assert_eq!(read(&v), Err(WavError::Format));
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend_from_slice(b"junk\xF8\xFF\xFF\xFF");
        assert_eq!(read(&v), Err(WavError::Format));
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend_from_slice(b"fmt \xF8\xFF\xFF\xFF");
        v.extend_from_slice(&[1, 0, 1, 0, 0x40, 0x1F, 0, 0, 0x80, 0x3E, 0, 0, 2, 0, 16, 0]);
        assert_eq!(read(&v), Err(WavError::Format));
    }

    #[test]
    fn the_header_clamps_a_data_size_past_four_gib() {
        let h = header(16_000, 1 << 40);
        assert_eq!(le_u32(&h, 40), Some(0xFFFF_FFD3));
        assert_eq!(le_u32(&h, 4), Some(0xFFFF_FFF7));
        assert_eq!(le_u32(&h, 28), Some(32_000));
    }
}
