// SPDX-License-Identifier: MPL-2.0

//! A SIM card as the file beside a phone's memory has it (`ngfxe_card::sim`), with contacts and messages on it as the phones
//! write them \[C:run: the 7610's and the 6600's\]. The names and numbers are made up.

/// A record's length, of a contact and of a message.
const CONTACT: usize = 28;
const MESSAGE: usize = 176;

/// A number's type and its digits, two a byte.
fn number(digits: &str) -> Vec<u8> {
    let mut b = vec![0x81];
    for pair in digits.as_bytes().chunks(2) {
        let digit = |at: usize| pair.get(at).map_or(0x0F, |d| d & 0x0F);
        b.push(digit(0) | digit(1) << 4);
    }
    b
}

/// The record of the contact `name`, in letters every phone has.
#[must_use]
pub fn contact(name: &str, digits: &str) -> Vec<u8> {
    let number = number(digits);
    let mut b = name.as_bytes().to_vec();
    b.resize(CONTACT - 14, 0xFF);
    b.push(number.len() as u8);
    b.extend(number);
    b.resize(CONTACT, 0xFF);
    b
}

/// The record of a text from `digits`, which came on 1 January 2004 at 9:00.
#[must_use]
pub fn came(digits: &str, words: &str, unread: bool) -> Vec<u8> {
    let mut b = vec![if unread { 3 } else { 1 }, 5, 0x91, 0x51, 0x55, 0x10, 0x00];
    b.extend([0x04, digits.len() as u8]);
    b.extend(number(digits));
    b.extend([0, 8, 0x40, 0x10, 0x10, 0x90, 0, 0, 0, 2 * words.len() as u8]);
    b.extend(words.encode_utf16().flat_map(u16::to_be_bytes));
    b.resize(MESSAGE, 0xFF);
    b
}

/// The card's file with these records, each kind's first places, and as many free ones after them.
#[must_use]
pub fn card(contacts: &[Vec<u8>], messages: &[Vec<u8>]) -> Vec<u8> {
    let mut b = b"NGSC\x01".to_vec();
    for (id, len, free, used) in [(0x6F3A_u16, CONTACT, 0xFF, contacts), (0x6F3C, MESSAGE, 0, messages)] {
        let mut file = used.concat();
        file.resize(2 * used.len().max(1) * len, free);
        for n in [0x7F10, id, file.len() as u16] {
            b.extend(n.to_be_bytes());
        }
        b.push(len as u8);
        b.extend(file);
    }
    b
}
