// SPDX-License-Identifier: MPL-2.0

//! The phone's backup domain kept on the host between runs (`--rtc FILE`). A real phone's RTC keeps counting while
//! the phone is off; the emulator's "off" is "not running", so the RTC is saved when a run ends and, at the next
//! start, restored advanced by the host time that passed in between. Never backwards: a host clock set back cannot run
//! the phone's clock back.
//!
//! The file is text, one `key=value` per line, `#` starting a comment:
//!
//! ```text
//! # ngfxe: the UEM backup domain -- the RTC and its registers
//! seconds=N
//! rtcmar=0xMM
//! rtchar=0xHH
//! rtccalr=0xCC
//! saved_unix=T
//! ```
//!
//! Read as a text-mode `fgets` reads it under the MSVC runtime: CR LF is LF, a Ctrl-Z ends the file, a line is at most
//! 255 bytes (a longer one is read as several), a NUL ends a line's text. Each value is read as `strtoull(…, 0)` reads
//! it (`ngfxe_bytes::cnum`: leading blanks, a sign, `0x` hex, a leading `0` octal; trailing bytes ignored; overflow
//! refused), except that a `0x` with no hex digit after it is the `0` before the `x`, as an ISO C `strtoull` reads it
//! (the UCRT reads no number), so a file an earlier run accepted still loads. Written with the newline a text-mode
//! stream writes (CR LF on Windows). The caller gives the host time ([`crate::clock::HostTime`]) and the file
//! ([`Store`]): this module reads no clock and opens no file itself.

use ngfxe_bytes::cnum;

use crate::files::{ReadError, Store};

/// The backup cell: the RTC counter and its registers.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct BackupCell {
    /// The RTC counter: days × 86,400 + the time of day.
    pub seconds: u64,
    /// The alarm minute register (RTCMAR).
    pub mar: u8,
    /// The alarm hour register (RTCHAR).
    pub har: u8,
    /// The calibration register (RTCCALR).
    pub cal: u8,
}

/// The registers' first-power-up values, which a file that does not name them keeps; not 0, which would arm an alarm
/// at 00:00.
pub const RESET: BackupCell = BackupCell {
    seconds: 0,
    mar: 0x00,
    har: 0x1F,
    cal: 0xC0,
};

/// Why the file could not be read (the result code the run prints: `--rtc FILE: ERR_IO`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RtcError {
    /// It exists and did not open (printed `ERR_IO`).
    Io,
    /// It does not parse, or lacks `seconds` or `saved_unix` (printed `ERR_FORMAT`).
    Format,
}

impl RtcError {
    /// The result code's printed name: `ERR_IO` or `ERR_FORMAT`.
    #[must_use]
    pub const fn code_name(self) -> &'static str {
        match self {
            RtcError::Io => "ERR_IO",
            RtcError::Format => "ERR_FORMAT",
        }
    }
}

impl core::fmt::Display for RtcError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.code_name())
    }
}

impl std::error::Error for RtcError {}

/// The file's text as a text-mode stream reads it under the MSVC runtime: CR LF as LF and a Ctrl-Z ending the file.
fn text_mode(bytes: &[u8]) -> Vec<u8> {
    if !cfg!(windows) {
        return bytes.to_vec();
    }
    let end = bytes.iter().position(|&b| b == 0x1A).unwrap_or(bytes.len());
    let mut out = Vec::with_capacity(end);
    let mut i = 0;
    while i < end {
        if bytes[i] == b'\r' && i + 1 < end && bytes[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// `fgets(line, 256, f)` over the text: pieces of at most 255 bytes, each ending after a newline or when full.
fn fgets_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let max = rest.len().min(255);
        let end = rest[..max].iter().position(|&b| b == b'\n').map_or(max, |k| k + 1);
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out
}

/// A value as `strtoull(s, &end, 0)` reads it (`cnum`'s, the UCRT's), but for a `0x` with no hex digit after it, which
/// is the `0` before the `x`; `None` when no digit was read or on overflow (`ERANGE`).
fn value(s: &[u8]) -> Option<u64> {
    let (v, n, overflow) = match cnum::strtoull_checked(s, 0) {
        // no number: a `0x` with no hex digit after it is read in base 8, the `0` and no more (a sign, white space, no
        // digit at all: no number in base 8 either)
        (_, 0, _) => cnum::strtoull_checked(s, 8),
        read => read,
    };
    (n > 0 && !overflow).then_some(v)
}

/// What the file holds: the cell and the host time it was written at (`saved_unix`, a signed 64-bit count).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The cell as the run that wrote it left it.
    pub cell: BackupCell,
    /// The host's Unix time when it was written.
    pub saved_unix: i64,
}

/// Parses a file's bytes.
///
/// # Errors
///
/// [`RtcError::Format`]: a line with no `=`, a value that is not a number or overflows, an unknown key, a register
/// past `0xFF`, no `seconds` or no `saved_unix`.
pub fn parse(bytes: &[u8]) -> Result<Saved, RtcError> {
    let text = text_mode(bytes);
    let mut st = RESET;
    let (mut have_seconds, mut have_saved) = (false, false);
    let mut saved = 0i64;
    for piece in fgets_lines(&text) {
        // a NUL ends the line's text, as it ends a C string
        let line = piece.iter().position(|&b| b == 0).map_or(piece, |k| &piece[..k]);
        let mut p = line;
        while let [b' ' | b'\t', rest @ ..] = p {
            p = rest;
        }
        if matches!(p.first(), None | Some(b'#' | b'\n' | b'\r')) {
            continue;
        }
        let Some(eq) = p.iter().position(|&b| b == b'=') else {
            return Err(RtcError::Format);
        };
        let (key, val) = (&p[..eq], &p[eq + 1..]);
        let Some(v) = value(val) else {
            return Err(RtcError::Format);
        };
        match key {
            b"seconds" => {
                st.seconds = v;
                have_seconds = true;
            }
            b"saved_unix" => {
                saved = v as i64;
                have_saved = true;
            }
            b"rtcmar" if v <= 0xFF => st.mar = v as u8,
            b"rtchar" if v <= 0xFF => st.har = v as u8,
            b"rtccalr" if v <= 0xFF => st.cal = v as u8,
            _ => return Err(RtcError::Format),
        }
    }
    if !have_seconds || !have_saved {
        return Err(RtcError::Format);
    }
    Ok(Saved {
        cell: st,
        saved_unix: saved,
    })
}

/// The cell advanced by the host time since it was written, never backwards (only when `now > saved`: `seconds +=
/// now - saved`, wrapping at 2^64).
#[must_use]
pub fn advanced(s: &Saved, now_unix: i64) -> BackupCell {
    let mut c = s.cell;
    if now_unix > s.saved_unix {
        c.seconds = c.seconds.wrapping_add(now_unix.wrapping_sub(s.saved_unix) as u64);
    }
    c
}

/// How far the cell is ahead of the host's time, seconds: a run that ran its phone faster than the host's time writes the
/// cell as of the time the phone's clock has reached, later than the host's; the next start's clock then stands
/// ([`advanced`]) until the host's time is there.
#[must_use]
pub const fn ahead(s: &Saved, now_unix: i64) -> u64 {
    if s.saved_unix > now_unix {
        s.saved_unix.wrapping_sub(now_unix) as u64
    } else {
        0
    }
}

/// The file's text for `cell` written at `now_unix`, with `\n` newlines (a native writer makes them text-mode ones:
/// [`to_native_text`]).
#[must_use]
pub fn format(cell: &BackupCell, now_unix: i64) -> String {
    format!(
        "# ngfxe: the UEM backup domain -- the RTC and its registers\nseconds={}\nrtcmar=0x{:02X}\nrtchar=0x{:02X}\n\
         rtccalr=0x{:02X}\nsaved_unix={}\n",
        cell.seconds, cell.mar, cell.har, cell.cal, now_unix
    )
}

/// `text` as a text-mode stream writes it: each `\n` as CR LF on Windows.
#[must_use]
pub fn to_native_text(text: &str) -> Vec<u8> {
    crate::console::line_bytes(text, false)
}

/// Loads `--rtc FILE` at `now_unix`: `Ok(None)` when the file does not exist (a new, empty backup cell), the cell
/// advanced by the host time since it was written otherwise.
///
/// # Errors
///
/// [`RtcError::Io`] when it exists and cannot be read; [`RtcError::Format`] when it does not parse.
pub fn load<S: Store + ?Sized>(store: &S, path: &str, now_unix: i64) -> Result<Option<BackupCell>, RtcError> {
    match store.read(path, None) {
        Ok(bytes) => parse(&bytes).map(|s| Some(advanced(&s, now_unix))),
        Err(ReadError::Missing) => Ok(None),
        Err(_) => Err(RtcError::Io),
    }
}

/// Saves `cell` to `path` at `now_unix`.
///
/// # Errors
///
/// The host's, when the file cannot be written.
pub fn save<S: Store + ?Sized>(store: &S, path: &str, cell: &BackupCell, now_unix: i64) -> std::io::Result<()> {
    store.write(path, &to_native_text(&format(cell, now_unix)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_cell_reads_back_advanced_and_never_backwards() {
        let cell = BackupCell {
            seconds: 86_400 * 3 + 3_723,
            mar: 0x2A,
            har: 0x07,
            cal: 0xC1,
        };
        let text = format(&cell, 1_000_000);
        let s = parse(text.as_bytes()).unwrap();
        assert_eq!(s.cell, cell);
        assert_eq!(s.saved_unix, 1_000_000);
        assert_eq!(advanced(&s, 1_000_060).seconds, cell.seconds + 60);
        assert_eq!(
            advanced(&s, 999_000).seconds,
            cell.seconds,
            "a clock set back does not run the phone back"
        );
        assert_eq!([999_000, 1_000_000, 1_000_060].map(|now| ahead(&s, now)), [1_000, 0, 0]);
        assert!(text.contains("rtcmar=0x2A\nrtchar=0x07\nrtccalr=0xC1\n"));
        // the text-mode file reads back the same
        assert_eq!(parse(&to_native_text(&text)).unwrap(), s);
    }

    #[test]
    fn what_the_parser_accepts_and_refuses() {
        let s = parse(b"# c\n  seconds=0x10\n\n\tsaved_unix=5 trailing\n").unwrap();
        assert_eq!(s.cell.seconds, 16);
        assert_eq!(
            (s.cell.mar, s.cell.har, s.cell.cal),
            (0x00, 0x1F, 0xC0),
            "unnamed registers keep reset"
        );
        assert_eq!(parse(b"seconds=010\nsaved_unix=0\n").unwrap().cell.seconds, 8, "octal");
        assert_eq!(parse(b"seconds=1\n"), Err(RtcError::Format), "no saved_unix");
        assert_eq!(parse(b"seconds=1\nsaved_unix=1\nbogus=1\n"), Err(RtcError::Format));
        assert_eq!(parse(b"seconds=1\nsaved_unix=1\nrtcmar=0x100\n"), Err(RtcError::Format));
        assert_eq!(parse(b"seconds=x\nsaved_unix=1\n"), Err(RtcError::Format));
        assert_eq!(parse(b"seconds 1\nsaved_unix=1\n"), Err(RtcError::Format), "no =");
        assert_eq!(
            parse(b"seconds =1\nsaved_unix=1\n"),
            Err(RtcError::Format),
            "the key is exact"
        );
        assert_eq!(
            parse(b"seconds=99999999999999999999\nsaved_unix=1\n"),
            Err(RtcError::Format),
            "overflow"
        );
        assert_eq!(
            parse(b"seconds=-99999999999999999999\nsaved_unix=1\n"),
            Err(RtcError::Format),
            "overflow, signed"
        );
        // strtoull's sign: -1 reads as the largest value
        assert_eq!(parse(b"seconds=-1\nsaved_unix=1\n").unwrap().cell.seconds, u64::MAX);
        // a `0x` with no hex digit after it: the 0 before the x, as an ISO C `strtoull` reads it (the UCRT reads no number)
        for v in [&b"0x"[..], b"0xZ", b" -0X\t", b"+0xg1"] {
            let mut text = b"seconds=7\nsaved_unix=1\nrtcmar=".to_vec();
            text.extend_from_slice(v);
            text.push(b'\n');
            assert_eq!(
                parse(&text).map(|s| s.cell.mar),
                Ok(0),
                "{}",
                String::from_utf8_lossy(v)
            );
        }
        assert_eq!(parse(b"seconds=7\nsaved_unix=1\nrtcmar=x0\n"), Err(RtcError::Format));
        assert_eq!(parse(b"seconds=7\nsaved_unix=1\nrtcmar=-\n"), Err(RtcError::Format));
        // a line of more than 255 bytes is two lines to fgets: the rest has no '='
        let mut long = b"seconds=1".to_vec();
        long.extend(std::iter::repeat_n(b' ', 300));
        long.extend_from_slice(b"x\nsaved_unix=1\n");
        assert_eq!(parse(&long), Err(RtcError::Format));
    }

    #[test]
    fn a_missing_file_is_a_new_cell() {
        assert_eq!(load(&crate::files::Native, "this/file/does/not/exist.txt", 0), Ok(None));
    }
}
