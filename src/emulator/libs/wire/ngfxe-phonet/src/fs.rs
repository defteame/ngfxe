// SPDX-License-Identifier: MPL-2.0

//! The Phonet file-system messages (resource `0x6D`) a PC writes, reads and deletes files with: request payloads, answer
//! fields, and result codes as text. They live with the wire codecs because any Phonet device on the phone's router sends the same
//! messages, not only a PC on the cable.
//!
//! A message is `[receiver object 0x00, sender object 0x01, transaction 0x00, message id, …]`, the body header
//! [`isi::PC_HEADER`]. The answer's message id is the request's plus one, its result at byte 4 (1 is success). Numbers
//! are big-endian. An object id is 32 bits: the drive in the high half (1, the phone's permanent memory), the object's
//! index in the low.
//!
//! The object a PC sends to make a folder or a file is 0xE8 bytes: the name in UCS-2 (big-endian, NUL-terminated, 0xC8
//! bytes at most), the time, the size, the data record (the phone's), the type, the parent, the attributes.
//!
//! By path (S40 second edition; measured on the 3220's 06.22 \[C:run\]; message ids and fields as gnokii 0.6.31's file
//! functions name them \[R\]): the same resource also takes messages that name a file by path, such as
//! `A:\predefgallery\predeftones\Tone.mid` ([`PATH_DRIVE`], then the phone's aliases). They reach that build's
//! Gallery, a separate FAT volume the messages by id do not reach. A path is big-endian UCS-2 after a one-byte byte
//! count, so at most [`PATH_MAX`] characters. The result is at byte 4, 0 for done.

use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u32;
use ngfxe_media::personal::When;

use crate::{isi, pbk, text};

/// The file system's resource (the FBUS frame's type).
pub const PN_FILE: u8 = 0x6D;
/// An object's size in bytes.
pub const OBJECT: usize = 0xE8;
/// The drive of the phone's permanent memory, in an object id's high half.
pub const DRIVE: u32 = 1;
/// The root folder of drive 1: no file may be made there (result 3).
pub const ROOT: u32 = 0x0001_0001;

/// Details of an object and its children (answer `0x15`).
pub const DETAILS: u8 = 0x14;
/// A file made with its data in one message (answer `0x01`).
pub const CREATE_WITH_DATA: u8 = 0x00;
/// A file made empty (answer `0x03`).
pub const CREATE: u8 = 0x02;
/// A folder made (answer `0x05`).
pub const MAKE_FOLDER: u8 = 0x04;
/// Bytes of a file from an offset (answer `0x0F`).
pub const READ: u8 = 0x0E;
/// A file, or an empty folder, deleted (answer `0x1F`).
pub const REMOVE: u8 = 0x1E;
/// [`READ`]'s result past the file's end.
pub const PAST_END: u8 = 0x16;
/// [`PATH_READ`]'s result past the file's end (measured on 06.22).
pub const PATH_PAST_END: u8 = 0x10;
/// [`DETAILS`]' result for an object there is none of.
pub const NO_OBJECT: u8 = 0x04;
/// The most bytes [`read()`] and [`path_read`] ask for: a cable's message carries some 30,000, and the phones move as many
/// a second whatever the size, so a file comes in pieces that a person's Stop need not wait long for \[C:run\].
pub const PIECE: u16 = 4_000;
/// Bytes written into a file at an offset (answer `0x0D`).
pub const WRITE: u8 = 0x0C;
/// The free bytes of a drive (answer `0x23`).
pub const FREE: u8 = 0x22;
/// A file's CRC (answer `0x43`; [`fs_crc16`]).
pub const CRC: u8 = 0x42;
/// The resource's answer to a message it does not serve (`COMMON_MESSAGE`: `F0 01 <the message>`).
pub const REFUSED: u8 = 0xF0;
/// A folder's type in its object.
pub const FOLDER: u32 = 2;

/// By path: list a folder's entries or one entry (answer `0x69`, one per entry).
pub const LIST: u8 = 0x68;
/// By path: open a file, making it (answer `0x73`, with the handle for the writes and the close).
pub const OPEN: u8 = 0x72;
/// By path: bytes written into the open file at its end (answer `0x59`).
pub const PATH_WRITE: u8 = 0x58;
/// By path: bytes of the open file from an offset (answer `0x5F`).
pub const PATH_READ: u8 = 0x5E;
/// By path: the open file's CRC (answer `0x67`; [`fs_crc16`]).
pub const PATH_CRC: u8 = 0x66;
/// By path: a file deleted (answer `0x63`).
pub const PATH_REMOVE: u8 = 0x62;
/// By path: a folder made (answer `0x65`).
pub const PATH_MAKE_FOLDER: u8 = 0x64;
/// By path: an empty folder deleted (answer `0x6B`).
pub const PATH_REMOVE_FOLDER: u8 = 0x6A;
/// By path: the open file closed (answer `0x75`).
pub const CLOSE: u8 = 0x74;
/// [`OPEN`]'s mode that makes the file, replacing one of that name (measured on 06.22).
pub const OPEN_MAKE: u8 = 0x11;
/// [`OPEN`]'s mode that reads a file there is (measured on 06.22).
pub const OPEN_READ: u8 = 0x00;
/// The drive that names the phone's memory in a path (gnokii's manual: `A:` the phone, `B:` a memory card \[R\]; 06.22,
/// which has no card, lists `A:` and answers `B:` "no such path" \[C:run\]).
pub const PATH_DRIVE: &str = "A:";
/// The drive that names the memory card in a path (the 6230's 05.50 lists and writes its card's files under `B:`, and its
/// own Gallery's under `A:` \[C:run\]).
pub const CARD_DRIVE: &str = "B:";
/// The longest path in characters, since its byte count is one byte (06.22 took a 98-character name in a 29-character
/// folder path \[C:run\]).
pub const PATH_MAX: usize = 127;
/// The byte of an object that is 1 where the phone made it for itself \[C:run\].
const OWN: usize = 0xE1;
/// An entry's attributes by path, byte 29: FAT's bits for a folder, and for what the system keeps \[C:run\].
const PATH_FOLDER: u8 = 0x10;
/// The system keeps it.
const PATH_OWN: u8 = 0x04;
/// A listing's result while more entries follow.
pub const MORE: u8 = 0x0D;
/// A listing's result for no entry: an empty folder, or no file of that path.
pub const NONE: u8 = 0x0E;

/// A time as the object holds it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FsTime {
    /// The year.
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
    /// 0–23.
    pub hour: u8,
    /// 0–59.
    pub minute: u8,
    /// 0–59.
    pub second: u8,
}

/// The eight bytes of "no time" (what the phone's own folders hold).
pub const NO_TIME: [u8; 8] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// The object for a folder or file under `parent`. A name is cut at 99 characters.
pub fn object(name: &str, size: u32, fs_type: u32, parent: u32, time: Option<FsTime>) -> [u8; OBJECT] {
    let mut o = [0u8; OBJECT];
    let mut at = 0;
    for u in name.encode_utf16().take(99) {
        o[at..at + 2].copy_from_slice(&u.to_be_bytes());
        at += 2;
    }
    let t = match time {
        Some(t) => {
            let y = t.year.to_be_bytes();
            [y[0], y[1], t.month, t.day, t.hour, t.minute, t.second, 0]
        }
        None => NO_TIME,
    };
    o[0xC8..0xD0].copy_from_slice(&t);
    o[0xD0..0xD4].copy_from_slice(&size.to_be_bytes());
    o[0xD8..0xDC].copy_from_slice(&fs_type.to_be_bytes());
    o[0xDC..0xE0].copy_from_slice(&parent.to_be_bytes());
    o
}

fn head(msg: u8) -> Vec<u8> {
    let [receiver, sender, transaction] = isi::PC_HEADER;
    alloc::vec![receiver, sender, transaction, msg]
}

/// `0x14`: the details of `id`, with its children's ids.
pub fn details(id: u32) -> Vec<u8> {
    let mut v = head(DETAILS);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&id.to_be_bytes());
    v
}

/// `0x04`: a folder named `name` under `parent`.
pub fn make_folder(parent: u32, name: &str) -> Vec<u8> {
    let mut v = head(MAKE_FOLDER);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&parent.to_be_bytes());
    v.extend_from_slice(&(OBJECT as u32).to_be_bytes());
    v.extend_from_slice(&object(name, 0, FOLDER, parent, None));
    v
}

/// `0x02`: an empty file under `parent`; its bytes follow in [`write()`]s.
pub fn create(parent: u32, name: &str, fs_type: u32, time: Option<FsTime>) -> Vec<u8> {
    let mut v = head(CREATE);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&parent.to_be_bytes());
    v.extend_from_slice(&(OBJECT as u32).to_be_bytes());
    v.extend_from_slice(&object(name, 0, fs_type, parent, time));
    v
}

/// `0x0C`: `data` written into file `id` at `offset` (replacing no byte: the file grows).
pub fn write(id: u32, offset: u32, data: &[u8]) -> Vec<u8> {
    let mut v = head(WRITE);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(&offset.to_be_bytes());
    v.extend_from_slice(&0u32.to_be_bytes());
    v.extend_from_slice(&(data.len() as u32).to_be_bytes());
    v.extend_from_slice(data);
    v
}

/// `0x0E`: `len` bytes of file `id` from `offset` ([`PIECE`] at most asked for here); fewer at its end.
#[must_use]
pub fn read(id: u32, offset: u32, len: u16) -> Vec<u8> {
    let mut v = head(READ);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(&offset.to_be_bytes());
    v.extend_from_slice(&u32::from(len).to_be_bytes());
    v
}

/// `0x1E`: the file `id` deleted. The phone asks nobody and refuses none, a file it came with or one its programs need
/// included \[C:run\], and gives the number to the next file made: the caller checks what `id` is first, in the same
/// session.
#[must_use]
pub fn remove(id: u32) -> Vec<u8> {
    let mut v = head(REMOVE);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&id.to_be_bytes());
    v
}

/// `0x42`: file `id`'s CRC.
pub fn crc(id: u32) -> Vec<u8> {
    let mut v = head(CRC);
    v.extend_from_slice(&[0, 0]);
    v.extend_from_slice(&id.to_be_bytes());
    v
}

/// `0x22`: the free bytes of drive 1.
pub fn free() -> Vec<u8> {
    let mut v = head(FREE);
    v.extend_from_slice(&[DRIVE as u8, 0]);
    v
}

/// `msg`, `after`, the path's byte count and the path, then `tail` zero bytes.
fn path_request(msg: u8, after: &[u8], path: &str, tail: usize) -> Vec<u8> {
    let mut v = head(msg);
    v.extend_from_slice(after);
    let units: Vec<u16> = path.encode_utf16().take(PATH_MAX).collect();
    v.push((units.len() * 2) as u8);
    for u in units {
        v.extend_from_slice(&u.to_be_bytes());
    }
    v.resize(v.len() + tail, 0);
    v
}

/// The path of `name` under the folder `aliases` (`A:\predefgallery\predeftones\name`); the folder's own path when
/// `name` is empty.
#[must_use]
pub fn path(aliases: &[&str], name: &str) -> alloc::string::String {
    path_on(PATH_DRIVE, aliases, name)
}

/// The path of `name` under the folder `folders` on `drive` ([`PATH_DRIVE`], [`CARD_DRIVE`]); the folder's own path when
/// `name` is empty.
#[must_use]
pub fn path_on(drive: &str, folders: &[&str], name: &str) -> alloc::string::String {
    let mut p = alloc::string::String::from(drive);
    for a in folders.iter().copied().chain((!name.is_empty()).then_some(name)) {
        p.push('\\');
        p.push_str(a);
    }
    p
}

/// `0x68`: the entry at `path`, a folder's or a file's (a trailing `\*` would list a folder's entries, an answer each).
#[must_use]
pub fn list(path: &str) -> Vec<u8> {
    path_request(LIST, &[0], path, 3)
}

/// `0x68`: the entries of the folder at `path`, an answer each: all but the last with the result [`MORE`], and [`NONE`]
/// alone for a folder with nothing in it.
#[must_use]
pub fn list_in(path: &str) -> Vec<u8> {
    let mut all = alloc::string::String::from(path);
    all.push_str("\\*");
    list(&all)
}

/// `0x64`: a folder made at `path`.
#[must_use]
pub fn path_make_folder(path: &str) -> Vec<u8> {
    path_request(PATH_MAKE_FOLDER, &[0], path, 2)
}

/// `0x6A`: the folder at `path` deleted.
#[must_use]
pub fn path_remove_folder(path: &str) -> Vec<u8> {
    path_request(PATH_REMOVE_FOLDER, &[0], path, 2)
}

/// `0x72`: the file at `path` opened, made ([`OPEN_MAKE`]).
#[must_use]
pub fn open_new(path: &str) -> Vec<u8> {
    path_request(OPEN, &[OPEN_MAKE, 0, 0], path, 4)
}

/// `0x72`: the file at `path` opened to be read ([`OPEN_READ`]).
#[must_use]
pub fn open_read(path: &str) -> Vec<u8> {
    path_request(OPEN, &[OPEN_READ, 0, 0], path, 4)
}

/// `0x5E`: `len` bytes of the open file from `offset`; fewer at its end.
#[must_use]
pub fn path_read(handle: [u8; 6], offset: u32, len: u16) -> Vec<u8> {
    let mut v = head(PATH_READ);
    v.extend_from_slice(&handle);
    for n in [offset, u32::from(len), u32::from(len)] {
        v.extend_from_slice(&n.to_be_bytes());
    }
    v
}

/// `0x66`: the open file's CRC.
#[must_use]
pub fn path_crc(handle: [u8; 6]) -> Vec<u8> {
    let mut v = head(PATH_CRC);
    v.extend_from_slice(&handle);
    v
}

/// `0x62`: the file at `path` deleted; the phone asks nobody and refuses none.
#[must_use]
pub fn path_remove(path: &str) -> Vec<u8> {
    path_request(PATH_REMOVE, &[0], path, 2)
}

/// `0x58`: `data` written at the open file's end; `handle` as [`Answer::Opened`] gave it.
#[must_use]
pub fn path_write(handle: [u8; 6], data: &[u8]) -> Vec<u8> {
    let mut v = head(PATH_WRITE);
    v.extend_from_slice(&handle);
    v.extend_from_slice(&(data.len() as u32).to_be_bytes());
    v.extend_from_slice(data);
    v
}

/// `0x74`: the open file closed.
#[must_use]
pub fn close(handle: [u8; 6]) -> Vec<u8> {
    let mut v = head(CLOSE);
    v.extend_from_slice(&handle);
    v
}

/// A parsed answer, by its message id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// `0x01`, `0x03`, `0x05`: an object made.
    Made {
        /// The result (1 is success).
        result: u8,
        /// The new object's id.
        id: u32,
    },
    /// `0x0D`: a write's result.
    Written {
        /// The result.
        result: u8,
    },
    /// `0x23`: the drive's free bytes.
    Free {
        /// The result.
        result: u8,
        /// Free bytes.
        bytes: u32,
    },
    /// `0x43`: the file's CRC.
    Crc {
        /// The result.
        result: u8,
        /// The CRC.
        crc: u16,
    },
    /// `0x15`: an object's details.
    Details {
        /// The result.
        result: u8,
        /// The name.
        name: alloc::string::String,
        /// The type (2 a folder).
        fs_type: u32,
        /// The size; 0 for a camera's photo, whose data has one all the same.
        size: u32,
        /// When it was made; none for the phone's own folders.
        time: Option<When>,
        /// The folder it is in.
        parent: u32,
        /// The children's ids (drive 1).
        children: Vec<u32>,
        /// The phone made it for itself, as the folders it came with: it deletes none of those.
        own: bool,
    },
    /// `0x69`: one entry by path.
    Listed {
        /// The result: [`MORE`] while more follow, [`NONE`] for none.
        result: u8,
        /// The size in bytes (for a folder, the bytes it holds). Only a query of one entry has it, and its time: in a
        /// folder's listing the phone leaves both as they are for every entry \[C:run\].
        size: u32,
        /// When it was made.
        time: Option<When>,
        /// The name.
        name: alloc::string::String,
        /// It is a folder.
        folder: bool,
        /// The phone made it for itself, as the folders it came with.
        own: bool,
    },
    /// `0x0F`, `0x5F`: bytes of a file.
    Read {
        /// The result: 1 by id and 0 by path; [`PAST_END`] and [`PATH_PAST_END`] past the end.
        result: u8,
        /// The bytes.
        data: Vec<u8>,
    },
    /// `0x1F`: a file deleted, or why not.
    Removed {
        /// The result.
        result: u8,
    },
    /// `0x73`: an opened file.
    Opened {
        /// The result.
        result: u8,
        /// The handle: the six bytes after the message id as they came, the result first.
        handle: [u8; 6],
    },
    /// `0x59`, `0x63`, `0x65`, `0x6B`, `0x75`: a write's, a delete's, a made or a deleted folder's or the close's result,
    /// by its message id.
    Path {
        /// The answer's message id.
        msg: u8,
        /// The result.
        result: u8,
    },
    /// Any other message id, such as a `COMMON_MESSAGE` refusal.
    Other(u8),
}

/// Reads an answer's payload (the FBUS message of type `0x6D`), `None` when it is cut short.
pub fn answer(p: &[u8]) -> Option<Answer> {
    let msg = *p.get(isi::BODY_MSG_ID)?;
    let result = *p.get(4)?;
    Some(match msg {
        0x01 | 0x03 | 0x05 => Answer::Made {
            result,
            id: be_u32(p, 6)?,
        },
        0x0D => Answer::Written { result },
        0x23 => Answer::Free {
            result,
            bytes: be_u32(p, 6)?,
        },
        0x43 => Answer::Crc {
            result,
            crc: u16::from_be_bytes([*p.get(6)?, *p.get(7)?]),
        },
        // by path the result is 0 for done: as the answer by id has it
        0x67 => Answer::Crc {
            result: if result == 0 { 1 } else { result },
            crc: u16::from_be_bytes([*p.get(6)?, *p.get(7)?]),
        },
        0x0F | 0x5F => {
            let n = be_u32(p, 6).unwrap_or(0) as usize;
            let data = p.get(10..).unwrap_or_default();
            Answer::Read {
                result,
                data: data.get(..n)?.to_vec(),
            }
        }
        0x1F => Answer::Removed { result },
        0x15 => {
            if result != 1 {
                return Some(Answer::Details {
                    result,
                    name: alloc::string::String::new(),
                    fs_type: 0,
                    size: 0,
                    time: None,
                    parent: 0,
                    children: Vec::new(),
                    own: false,
                });
            }
            let o = p.get(10..10 + OBJECT)?;
            let name = text::ucs2_to_nul(&o[..0xC8]);
            let mut children = Vec::new();
            let at = 10 + OBJECT;
            if be_u32(p, at + 4) == Some(3) {
                let end = (at as u64 + u64::from(be_u32(p, at)?)).min(p.len() as u64) as usize;
                let mut i = at + 8;
                while i + 2 <= end {
                    let words = usize::from(u16::from_be_bytes([p[i], p[i + 1]]));
                    if words == 0 || i + 2 + 2 * words > end {
                        break;
                    }
                    let last = i + 2 * words;
                    children.push((DRIVE << 16) | u32::from(u16::from_be_bytes([p[last], p[last + 1]])));
                    i += 2 + 2 * words;
                }
            }
            Answer::Details {
                result,
                name,
                fs_type: be_u32(o, 0xD8)?,
                size: be_u32(o, 0xD0)?,
                time: pbk::time(o.get(0xC8..)?),
                parent: be_u32(o, 0xDC)?,
                children,
                own: o[OWN] == 1,
            }
        }
        0x69 => {
            if result == NONE || p.len() < 32 {
                return Some(Answer::Listed {
                    result,
                    size: 0,
                    time: None,
                    name: alloc::string::String::new(),
                    folder: false,
                    own: false,
                });
            }
            let n = usize::from(p[31]);
            Answer::Listed {
                result,
                size: be_u32(p, 10)?,
                time: pbk::time(p.get(14..)?),
                name: text::ucs2_to_nul(p.get(32..32 + 2 * n).unwrap_or(&[])),
                folder: p[29] & PATH_FOLDER != 0,
                own: p[29] & PATH_OWN != 0,
            }
        }
        0x73 => Answer::Opened {
            result,
            handle: p.get(4..10)?.try_into().ok()?,
        },
        0x59 | 0x63 | 0x65 | 0x6B | 0x75 => Answer::Path { msg, result },
        m => Answer::Other(m),
    })
}

/// The text for a by-path result code (each measured on 06.22 \[C:run\]).
pub const fn path_result_words(result: u8) -> &'static str {
    match result {
        0 => "done",
        0x06 => "no such folder on the phone (or a name holding \\ or /)",
        0x08 => "the phone's memory is full",
        0x0C => "the name holds a character the phone does not allow",
        NONE => "no such file",
        _ => "the phone's file system refused it",
    }
}

/// The text for a file-system result code (each measured or read in the file system's code).
pub const fn fs_result_words(result: u8) -> &'static str {
    match result {
        1 => "done",
        2 => "the file does not exist",
        3 => "the place is not a folder, or is the root, where no file may be",
        4 => "the phone has no such file or folder",
        0x0A => "the name is empty, too long, or already taken in that folder",
        0x11 => "the folder is not empty, or is one the phone keeps",
        0x14 => "no such drive",
        0x15 => "the phone's memory is full",
        0x16 => "there is nothing past the file's end",
        0x18 => "the file is larger than the phone's file system takes",
        0x19 => "the name holds a character the phone does not allow",
        _ => "the phone's file system refused it",
    }
}

/// The phone's file CRC, as the file system answers message `0x42`: the FileManager CRC
/// (`ngfxe_digest::crc::fman16`), not CRC-16/CCITT-FALSE. It equals 04.08's and 03.10's answers for every file
/// written in the measured runs.
#[must_use]
pub fn fs_crc16(data: &[u8]) -> u16 {
    ngfxe_digest::crc::fman16(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fs_crc_is_the_phone_s_answer() {
        // what 04.08 and 03.10 answered to 0x42 for files of these bytes, written over FBUS
        assert_eq!(fs_crc16(b"123456789"), 0xBB28);
        let ramp: [u8; 1000] = core::array::from_fn(|i| (i * 7) as u8);
        assert_eq!(fs_crc16(&ramp), 0x49C2);
        assert_eq!(fs_crc16(&[0x01]), 0xEF21);
        assert_eq!(fs_crc16(b""), 0xFFFF);
        // not CRC-16/CCITT-FALSE (0x29B1 for "123456789"): the accumulator's top byte lags the data by two bytes
        assert_ne!(fs_crc16(b"123456789"), 0x29B1);
    }

    /// Decoding a name and cutting it at the first NUL equals decoding its units before the first zero unit, for every
    /// run of up to four units (letters, NULs, paired and unpaired surrogates).
    #[test]
    fn a_name_ends_at_its_first_zero_unit() {
        const UNITS: [u16; 7] = [0x0041, 0x00E9, 0x0000, 0xD83D, 0xDE00, 0xDC00, 0xD800];
        for len in 0..=4u32 {
            for k in 0..UNITS.len().pow(len) {
                let units: Vec<u16> = (0..len).map(|i| UNITS[k / UNITS.len().pow(i) % UNITS.len()]).collect();
                let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_be_bytes()).collect();
                let before: alloc::string::String = char::decode_utf16(units.iter().copied().take_while(|&u| u != 0))
                    .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                assert_eq!(text::ucs2_to_nul(&bytes), before, "{units:04X?}");
            }
        }
    }

    #[test]
    fn requests_are_the_measured_bytes() {
        // what the measured runs sent: a folder "NgTest" under 04.08's games (0x0001000D)
        let m = make_folder(0x0001_000D, "NgTest");
        assert_eq!(&m[..14], &[0, 1, 0, 4, 0, 0, 0, 1, 0, 0x0D, 0, 0, 0, 0xE8]);
        assert_eq!(&m[14..20], &[0, b'N', 0, b'g', 0, b'T']);
        assert_eq!(m.len(), 14 + OBJECT);
        assert_eq!(&m[14 + 0xD8..14 + 0xE0], &[0, 0, 0, 2, 0, 1, 0, 0x0D]);
        let w = write(0x0001_0072, 400, &[9; 3]);
        assert_eq!(
            w,
            [
                0, 1, 0, 0x0C, 0, 0, 0, 1, 0, 0x72, 0, 0, 1, 0x90, 0, 0, 0, 0, 0, 0, 0, 3, 9, 9, 9
            ]
        );
        assert_eq!(free(), [0, 1, 0, 0x22, 1, 0]);
        assert_eq!(crc(0x0001_0072), [0, 1, 0, 0x42, 0, 0, 0, 1, 0, 0x72]);
    }

    #[test]
    fn reads_and_deletes_are_the_measured_bytes() {
        assert_eq!(
            read(0x0001_0038, 4_000, PIECE),
            [0, 1, 0, 0x0E, 0, 0, 0, 1, 0, 0x38, 0, 0, 0x0F, 0xA0, 0, 0, 0x0F, 0xA0]
        );
        assert_eq!(remove(0x0001_006C), [0, 1, 0, 0x1E, 0, 0, 0, 1, 0, 0x6C]);
        let h = [0, 0, 0, 0, 0, 0x23];
        assert_eq!(
            path_read(h, 8, 2),
            [0, 1, 0, 0x5E, 0, 0, 0, 0, 0, 0x23, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0, 2]
        );
        assert_eq!(path_crc(h), [0, 1, 0, 0x66, 0, 0, 0, 0, 0, 0x23]);
        assert_eq!(open_read("A:")[..8], [0, 1, 0, 0x72, 0, 0, 0, 4]);
        assert_eq!(path_remove("A:"), [0, 1, 0, 0x62, 0, 4, 0, b'A', 0, b':', 0, 0]);
        // a piece, what is past the end, and a piece shorter than it says
        assert_eq!(
            answer(&[1, 0x40, 0, 0x0F, 1, 0, 0, 0, 0, 2, 7, 8, 0]),
            Some(Answer::Read {
                result: 1,
                data: alloc::vec![7, 8]
            })
        );
        assert_eq!(
            answer(&[1, 0x40, 0, 0x0F, PAST_END, 0]),
            Some(Answer::Read {
                result: PAST_END,
                data: Vec::new()
            })
        );
        assert_eq!(answer(&[1, 0x40, 0, 0x0F, 1, 0, 0, 0, 0, 9, 7, 8]), None);
        assert_eq!(answer(&[1, 0x40, 0, 0x1F, 1, 4]), Some(Answer::Removed { result: 1 }));
        assert_eq!(
            answer(&[1, 0x3F, 0, 0x67, 0, 0, 0x92, 0x19]),
            Some(Answer::Crc { result: 1, crc: 0x9219 })
        );
    }

    #[test]
    fn requests_by_path_are_the_measured_bytes() {
        // what the 3220's 06.22 took: a tone made in Gallery > Tones
        let p = path(&["predefgallery", "predeftones"], "Ng.mid");
        assert_eq!(p, "A:\\predefgallery\\predeftones\\Ng.mid");
        let o = open_new(&p);
        assert_eq!(&o[..8], &[0, 1, 0, 0x72, 0x11, 0, 0, 2 * 35]);
        assert_eq!(&o[8..12], &[0, b'A', 0, b':']);
        assert_eq!(o.len(), 8 + 2 * 35 + 4);
        let l = list(&path(&["predefgallery", "predeftones"], ""));
        assert_eq!(&l[..6], &[0, 1, 0, 0x68, 0, 2 * 28]);
        assert_eq!(l.len(), 6 + 2 * 28 + 3);
        let h = [0, 0, 0, 0, 0, 0x23];
        assert_eq!(
            path_write(h, &[7, 8]),
            [0, 1, 0, 0x58, 0, 0, 0, 0, 0, 0x23, 0, 0, 0, 2, 7, 8]
        );
        assert_eq!(close(h), [0, 1, 0, 0x74, 0, 0, 0, 0, 0, 0x23]);
        // folders: listed, made and deleted
        assert_eq!(list_in("A:\\x"), list("A:\\x\\*"));
        let folder = [0, b'A', 0, b':', 0, b'\\', 0, b'x'];
        assert_eq!(
            path_make_folder("A:\\x"),
            [&[0, 1, 0, 0x64, 0, 8][..], &folder, &[0, 0]].concat()
        );
        assert_eq!(
            path_remove_folder("A:\\x"),
            [&[0, 1, 0, 0x6A, 0, 8][..], &folder, &[0, 0]].concat()
        );
        // a path past PATH_MAX characters is cut there
        assert_eq!(list(&"x".repeat(200))[5], 254);
    }

    #[test]
    fn answers_by_path_read_as_measured() {
        assert_eq!(
            answer(&[0x01, 0x3F, 0x00, 0x73, 0x00, 0x00, 0x00, 0x00, 0x00, 0x23]),
            Some(Answer::Opened {
                result: 0,
                handle: [0, 0, 0, 0, 0, 0x23]
            })
        );
        assert_eq!(
            answer(&[0x01, 0x3F, 0x00, 0x73, 0x0C, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]).map(|a| match a {
                Answer::Opened { result, .. } => result,
                _ => 0xFF,
            }),
            Some(0x0C)
        );
        assert_eq!(
            answer(&[0x01, 0x3F, 0x00, 0x59, 0x00, 0x00]),
            Some(Answer::Path { msg: 0x59, result: 0 })
        );
        // an entry: the result, its size (bytes 10..14), its time, its name's count at 31 and the name after it
        let mut e = alloc::vec![0x01, 0x3F, 0x00, 0x69, 0x00, 0, 0, 0, 0x81, 0x80, 0, 0, 0, 72];
        e.extend([0x07, 0xD7, 1, 1, 12, 30, 5]);
        e.resize(31, 0);
        e.push(2);
        e.extend_from_slice(&[0, b'N', 0, b'g', 0]);
        assert_eq!(
            answer(&e),
            Some(Answer::Listed {
                result: 0,
                size: 72,
                time: When::new(2007, 1, 1, 12, 30, 5),
                name: alloc::string::String::from("Ng"),
                folder: false,
                own: false,
            })
        );
        assert_eq!(
            answer(&[0x01, 0x3F, 0x00, 0x69, NONE, 0x00, 0x00]),
            Some(Answer::Listed {
                result: NONE,
                size: 0,
                time: None,
                name: alloc::string::String::new(),
                folder: false,
                own: false,
            })
        );
        assert_eq!(
            path_result_words(0x0C),
            "the name holds a character the phone does not allow"
        );
        // a write past the volume's free space (06.22: at 860,160 bytes of one file)
        assert_eq!(path_result_words(0x08), "the phone's memory is full");
    }

    #[test]
    fn answers_read_as_measured() {
        // 04.08's answers in the measured runs (FBUS payloads, the objects' header first)
        assert_eq!(
            answer(&[0x01, 0x40, 0x00, 0x05, 0x01, 0x00, 0x00, 0x01, 0x00, 0x70]),
            Some(Answer::Made {
                result: 1,
                id: 0x0001_0070
            })
        );
        assert_eq!(
            answer(&[0x01, 0x40, 0x00, 0x43, 0x01, 0x00, 0x53, 0x04]),
            Some(Answer::Crc { result: 1, crc: 0x5304 })
        );
        assert_eq!(
            answer(&[0x01, 0x40, 0x00, 0x23, 0x01, 0x00, 0x00, 0x2F, 0x38, 0x1E]),
            Some(Answer::Free {
                result: 1,
                bytes: 3_094_558
            })
        );
        assert_eq!(answer(&[0x01, 0x40, 0x00, 0x03, 0x18]), None);
        assert_eq!(
            fs_result_words(0x18),
            "the file is larger than the phone's file system takes"
        );
        for known in [4, 0x11, 0x16] {
            assert_ne!(fs_result_words(known), fs_result_words(0xFF), "{known:#x}");
        }
    }
}
