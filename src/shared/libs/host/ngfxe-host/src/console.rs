// SPDX-License-Identifier: MPL-2.0

//! The console, byte for byte: what the run's lines on stdout and stderr put on the wire.
//!
//! - A character up to U+00FF is one byte: the run prints a firmware's text byte for byte, and the models carry a
//!   byte above `0x7E` as the Unicode scalar of the same value; it goes out as that byte, never re-encoded. Anything
//!   above U+00FF (an argument's UTF-8, which the MSVC runtime's `argv` would hold in the ANSI code page) goes out as
//!   UTF-8.
//! - Text mode: on Windows each `\n` goes out as `\r\n`, as the MSVC runtime writes a text-mode stream.
//! - Buffered stdout, unbuffered stderr, as stdio's are when redirected: [`Console::flush`] is an `fflush(stdout)`
//!   (the `listening` lines a host-link checker polls for).

use std::io::{self, BufWriter, Stderr, Stdout, Write};

/// A line's bytes as the console writes them: each character up to U+00FF as its byte, others as UTF-8, and the
/// newline text mode makes of `\n`.
#[must_use]
pub fn line_bytes(text: &str, newline: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 2);
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        match u8::try_from(u32::from(ch)) {
            Ok(b'\n') => push_newline(&mut out),
            Ok(b) => out.push(b),
            Err(_) => out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes()),
        }
    }
    if newline {
        push_newline(&mut out);
    }
    out
}

fn push_newline(out: &mut Vec<u8>) {
    if cfg!(windows) {
        out.push(b'\r');
    }
    out.push(b'\n');
}

/// Where a line goes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum To {
    /// stdout (buffered).
    Out,
    /// stderr (unbuffered).
    Err,
}

/// The process's stdout and stderr, or two writers standing in for them (a test's buffers).
pub struct Console {
    out: Box<dyn Write>,
    err: Box<dyn Write>,
}

impl Console {
    /// The process's own streams: stdout buffered, stderr as it comes.
    #[must_use]
    pub fn process() -> Console {
        let out: BufWriter<Stdout> = BufWriter::with_capacity(1 << 16, io::stdout());
        let err: Stderr = io::stderr();
        Console {
            out: Box::new(out),
            err: Box::new(err),
        }
    }

    /// Two writers standing in for stdout and stderr.
    #[must_use]
    pub fn with(out: Box<dyn Write>, err: Box<dyn Write>) -> Console {
        Console { out, err }
    }

    /// A line, as the console prints it. A write that fails is dropped, unchecked.
    pub fn line(&mut self, to: To, text: &str) {
        let b = line_bytes(text, true);
        let _ = match to {
            To::Out => self.out.write_all(&b),
            To::Err => self.err.write_all(&b),
        };
    }

    /// Text as `fputs` writes it: the newlines it holds made text mode's, nothing added (the usage text, the exits'
    /// messages).
    pub fn text(&mut self, to: To, text: &str) {
        let b = line_bytes(text, false);
        let _ = match to {
            To::Out => self.out.write_all(&b),
            To::Err => self.err.write_all(&b),
        };
    }

    /// Bytes as they are, nothing translated: UTF-8 a tool writes for tools (`ngfxe`'s JSON lines).
    pub fn raw(&mut self, to: To, bytes: &[u8]) {
        let _ = match to {
            To::Out => self.out.write_all(bytes),
            To::Err => self.err.write_all(bytes),
        };
    }

    /// Flushes stdout (an `fflush(stdout)`) and stderr.
    pub fn flush(&mut self) {
        let _ = self.out.flush();
        let _ = self.err.flush();
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_is_one_byte_and_newlines_are_text_mode() {
        let b = line_bytes("a\u{E9}\u{FF}\u{100}", true);
        let nl: &[u8] = if cfg!(windows) { b"\r\n" } else { b"\n" };
        let mut want = vec![b'a', 0xE9, 0xFF, 0xC4, 0x80];
        want.extend_from_slice(nl);
        assert_eq!(b, want);
        assert_eq!(line_bytes("x\ny", false).len(), if cfg!(windows) { 4 } else { 3 });
    }
}
