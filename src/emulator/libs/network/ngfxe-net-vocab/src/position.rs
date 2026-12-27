// SPDX-License-Identifier: MPL-2.0

//! A position request's notice: what the phone does with its user when somebody asks the network where it is
//! (3GPP TS 29.002 NotificationToMSUser, 24.030 s4.1).

/// What the phone is to do with a position request.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Notice {
    /// It tells its user; the place is given anyway.
    Tell = 0,
    /// It asks its user; no answer allows it.
    AskElseYes = 1,
    /// It asks its user; no answer refuses it.
    AskElseNo = 2,
}

impl Notice {
    /// Every notice, in the order of its values.
    pub const ALL: [Notice; 3] = [Notice::Tell, Notice::AskElseYes, Notice::AskElseNo];

    /// Its name in `--position-in`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Notice::Tell => "tell",
            Notice::AskElseYes => "ask-else-yes",
            Notice::AskElseNo => "ask",
        }
    }

    /// The notice of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Notice> {
        Notice::ALL.into_iter().find(|n| n.name() == name)
    }

    /// The notice of this value; one not known asks, and refuses without an answer.
    #[must_use]
    pub const fn of(v: u8) -> Notice {
        match v {
            0 => Notice::Tell,
            1 => Notice::AskElseYes,
            _ => Notice::AskElseNo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_is_found_by_its_name_and_its_value() {
        for (v, n) in (0u8..).zip(Notice::ALL) {
            assert_eq!((Notice::from_name(n.name()), Notice::of(v)), (Some(n), n));
        }
        assert_eq!((Notice::from_name("yes"), Notice::of(9)), (None, Notice::AskElseNo));
    }
}
