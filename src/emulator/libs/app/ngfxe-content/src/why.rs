// SPDX-License-Identifier: MPL-2.0

//! Why an install stopped, for a frontend that says it in its own words with what helps: told from the phone's answer
//! or the link's failure, whatever carried it. The words of [`crate::Next::Stopped`] say the rest.

use ngfxe_pc::error::{Error, Trouble};
use ngfxe_pc::fbus;
use ngfxe_pc::job::JobError;

/// Why an install stopped.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Why {
    /// The phone did not answer.
    NoAnswer,
    /// No room for it.
    NoRoom,
    /// The phone does not take a file of this kind.
    NotTaken,
    /// The phone's installer is open with something else.
    InstallerOpen,
    /// It was not accepted on the phone.
    Declined,
    /// The code entered on the phone is not the PC's.
    WrongCode,
    /// It stopped on the way: the link ended, the phone went back to a snapshot.
    Stopped,
    /// Another reason, in the words.
    #[default]
    Other,
}

impl Why {
    /// Why the job failed.
    #[must_use]
    pub const fn of(e: &JobError) -> Why {
        match e {
            JobError::Fbus(fbus::Error::NoAnswer(_)) => Why::NoAnswer,
            JobError::Fbus(fbus::Error::Malformed(_) | fbus::Error::NotServed(_)) => Why::Other,
            JobError::Irda(e) | JobError::Link(e) => match e {
                Error::Timeout(_) | Error::NotFound(_) | Error::Bluetooth(Trouble::NotFound | Trouble::NotTaken) => {
                    Why::NoAnswer
                }
                Error::Closed => Why::Stopped,
                Error::Refused { code, .. } => Why::of_code(*code),
                Error::Bluetooth(Trouble::NotAccepted | Trouble::NotPaired) => Why::Declined,
                Error::Bluetooth(Trouble::WrongCode) => Why::WrongCode,
                Error::Bluetooth(Trouble::NoService) | Error::Protocol(_) | Error::Keep(_) => Why::Other,
            },
            JobError::Stopped(_) => Why::Stopped,
        }
    }

    /// Why an OBEX server refused, by its response code (IrOBEX 1.2 §3.2.1), the final bit aside. A phone answers
    /// Forbidden for a folder too, so that its person said no is told only where one was asked.
    #[must_use]
    pub const fn of_code(code: u8) -> Why {
        match code & 0x7F {
            // Request Entity Too Large, Database Full, and what the 7610's service says once its drive is full (0x86) \[C:run\]
            0x4D | 0x60 | 0x06 => Why::NoRoom,
            // Unsupported Media Type
            0x4F => Why::NotTaken,
            _ => Why::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;

    #[test]
    fn a_failure_says_why() {
        let refused = |code| {
            Why::of(&JobError::Irda(Error::Refused {
                what: String::from("PUT 'a.jar'"),
                code,
            }))
        };
        assert_eq!(refused(0xC3), Why::Other);
        assert_eq!(refused(0xCD), Why::NoRoom);
        assert_eq!(refused(0xE0), Why::NoRoom);
        assert_eq!(refused(0x86), Why::NoRoom);
        assert_eq!(refused(0xCF), Why::NotTaken);
        assert_eq!(refused(0xD0), Why::Other);
        let link = |e| Why::of(&JobError::Link(e));
        assert_eq!(link(Error::Timeout(String::new())), Why::NoAnswer);
        assert_eq!(link(Error::NotFound(String::new())), Why::NoAnswer);
        assert_eq!(link(Error::Bluetooth(Trouble::NotFound)), Why::NoAnswer);
        assert_eq!(link(Error::Bluetooth(Trouble::NotAccepted)), Why::Declined);
        assert_eq!(link(Error::Bluetooth(Trouble::WrongCode)), Why::WrongCode);
        assert_eq!(link(Error::Closed), Why::Stopped);
        assert_eq!(Why::of(&JobError::Stopped(String::new())), Why::Stopped);
        assert_eq!(
            Why::of(&JobError::Fbus(fbus::Error::NoAnswer(String::new()))),
            Why::NoAnswer
        );
    }
}
