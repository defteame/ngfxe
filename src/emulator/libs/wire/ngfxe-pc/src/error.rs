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
    /// Nobody answered the search for the phone over infrared; the message says so. The phone has nothing from the PC.
    NotFound(String),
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
    /// Over Bluetooth it did not come to a session with the phone.
    Bluetooth(Trouble),
}

/// What stands between the PC and the phone over Bluetooth, as far as the PC can tell.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Trouble {
    /// No phone answered: its Bluetooth is off, or it does not show itself. The PC cannot tell which.
    NotFound,
    /// The phone was there and took no connection.
    NotTaken,
    /// The person did not let the PC connect, or nobody answered the phone's question.
    NotAccepted,
    /// The code entered on the phone is not the PC's.
    WrongCode,
    /// The two are not paired: the phone declined, or nobody entered the code.
    NotPaired,
    /// The phone does not have the service.
    NoService,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Trouble::NotFound => {
                "no phone answered over Bluetooth: it is off on the phone, or the phone does not show itself"
            }
            Trouble::NotTaken => "the phone did not take the connection",
            Trouble::NotAccepted => "the connection was not accepted on the phone",
            Trouble::WrongCode => "the code entered on the phone is not the PC's",
            Trouble::NotPaired => {
                "the phone and the PC were not paired: the phone declined, or nobody entered the code"
            }
            Trouble::NoService => "the phone does not have this service",
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(s) | Error::NotFound(s) | Error::Protocol(s) | Error::Keep(s) => f.write_str(s),
            Error::Closed => f.write_str("the emulator closed the air"),
            Error::Bluetooth(t) => write!(f, "{t}"),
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
