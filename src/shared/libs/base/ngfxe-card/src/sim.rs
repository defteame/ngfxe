// SPDX-License-Identifier: MPL-2.0

//! A SIM card as the file beside a phone's memory has it (`upp.sim`): what a person and the phone put on the built-in card.
//!
//! A head, then each of the card's files: its folder's id, its own and its length (big-endian `u16`s), its record length
//! (`u8`, 0 for one without records), and its bytes. The built-in card writes it and lays it back
//! (`ngfxe-part-sim`'s `minisim`).

/// The first bytes: its mark and its format.
pub const HEAD: [u8; 5] = *b"NGSC\x01";

/// The folder with a person's files (DF_TELECOM), and of them the contacts (EF_ADN) and the messages (EF_SMS).
pub const TELECOM: u16 = 0x7F10;
/// The contacts.
pub const CONTACTS: (u16, u16) = (TELECOM, 0x6F3A);
/// The messages.
pub const MESSAGES: (u16, u16) = (TELECOM, 0x6F3C);
/// The numbers that fixed dialling allows.
pub const FIXED: (u16, u16) = (TELECOM, 0x6F3B);
/// Not one of the card's files, whose folders have other ids: its holder's codes, whether they are asked for and how many
/// tries are left, and whether fixed dialling is on. Only a card that has them writes it, and any other leaves it out.
pub const CODES: (u16, u16) = (0, 1);

/// One of the card's files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct File<'k> {
    /// Its folder's id and its own.
    pub id: (u16, u16),
    /// Its records' length; 0 for one without.
    pub record: u8,
    /// Its bytes.
    pub bytes: &'k [u8],
}

/// The files of `kept`, in order; one more item where it ends before its last file does.
///
/// # Errors
/// It is not a card's: another file, or one of a later ngfxe's.
pub fn files(kept: &[u8]) -> Result<impl Iterator<Item = Result<File<'_>, &'static str>>, &'static str> {
    const CUT: &str = "a kept SIM card cut short";
    let mut rest = kept.strip_prefix(&HEAD).ok_or("not a kept SIM card")?;
    Ok(core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let whole = rest.split_first_chunk::<7>().and_then(|(head, tail)| {
            let [p0, p1, f0, f1, n0, n1, record] = *head;
            let (bytes, tail) = tail.split_at_checked(usize::from(u16::from_be_bytes([n0, n1])))?;
            rest = tail;
            let id = (u16::from_be_bytes([p0, p1]), u16::from_be_bytes([f0, f1]));
            Some(File { id, record, bytes })
        });
        if whole.is_none() {
            rest = &[];
        }
        Some(whole.ok_or(CUT))
    }))
}
