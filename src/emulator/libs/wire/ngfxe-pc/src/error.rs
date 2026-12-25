// SPDX-License-Identifier: MPL-2.0

//! Why an exchange with the phone stopped, over any link but the FBUS cable.

use alloc::format;
use alloc::string::String;
use core::fmt;

/// Why a flow stopped.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    /// The phone did not do what the flow waited for; the message says what.
    Timeout(String),
    /// The far end closed the air.
    Closed,
    /// The phone sent something the peer cannot continue from.
    Protocol(String),
    /// The caller's `keep` refused a received object (its message, such as a host file error).
    Keep(String),
    /// The phone's OBEX server refused a request (IrOBEX 1.2 §3.2.1); [`crate::obex::response_words`] describes the code.
    Refused {
        /// The request: `SETPATH 'predefgames'`, `PUT 'Game.jar'`.
        what: String,
        /// The phone's response code (`0xC3` Forbidden, `0xC4` Not Found …).
        code: u8,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(s) | Error::Protocol(s) | Error::Keep(s) => f.write_str(s),
            Error::Closed => f.write_str("the emulator closed the air"),
            Error::Refused { what, code } => write!(f, "OBEX {what}: the phone answered {code:#04x}"),
        }
    }
}

impl core::error::Error for Error {}

/// [`Error::Timeout`] with the message `s`.
pub(crate) fn timed_out(s: &str) -> Error {
    Error::Timeout(String::from(s))
}

/// A string quoted for the log: in single quotes (double ones when it holds a single quote and no double), the quote,
/// `\`, `\n`, `\r`, `\t` and control characters escaped.
pub(crate) fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(q);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7F..0xA0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}
