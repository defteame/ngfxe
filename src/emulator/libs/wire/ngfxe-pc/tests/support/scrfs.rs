// SPDX-License-Identifier: MPL-2.0

//! A Symbian phone's file service behind port 3000, played over a small tree of files in memory: the messages and
//! error numbers that the 6600's software reads and writes \[C:fw\].

use std::collections::BTreeMap;

const NOT_FOUND: i32 = -1;
const NOT_SUPPORTED: i32 = -5;
const BAD_HANDLE: i32 = -8;
const EXISTS: i32 = -11;
const NO_PATH: i32 = -12;
const IN_USE: i32 = -14;
const DENIED: i32 = -21;
const END: i32 = -25;
const FULL: i32 = -26;

enum Open {
    /// The entries not read yet.
    Folder(Vec<Vec<u8>>),
    /// A file, and where reading is.
    File(String, usize),
}

/// The service.
#[derive(Default)]
pub(crate) struct Scrfs {
    /// Each file and folder by its path in lower case: its path as written, and its bytes or `None`.
    pub(crate) tree: BTreeMap<String, (String, Option<Vec<u8>>)>,
    /// Files that an application of the phone's holds.
    pub(crate) held: Vec<String>,
    /// The bytes free on each drive.
    pub(crate) room: usize,
    /// The number the service's start ends with.
    pub(crate) start: i32,
    named: bool,
    open: Vec<Option<Open>>,
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("four octets"))
}

/// The text at `at`, its length in octets before it, and where it ends.
fn text(b: &[u8], at: usize) -> (String, usize) {
    let n = usize::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let units: Vec<u16> = b[at + 2..at + 2 + n]
        .chunks(2)
        .map(|u| u16::from_le_bytes([u[0], u[1]]))
        .collect();
    (String::from_utf16(&units).expect("a text"), at + 2 + n)
}

fn utf16(t: &str) -> Vec<u8> {
    t.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// The folder a path without a separator at its end is in, with one.
fn parent(path: &str) -> &str {
    &path[..=path.rfind('\\').expect("a full path")]
}

impl Scrfs {
    /// A phone with its drives and `files`, in the folders they name.
    pub(crate) fn new(files: &[(&str, &[u8])]) -> Scrfs {
        let mut s = Scrfs {
            room: 1_000_000,
            ..Scrfs::default()
        };
        for (path, data) in files {
            s.folders(parent(path));
            s.tree
                .insert(path.to_lowercase(), ((*path).into(), Some(data.to_vec())));
        }
        s
    }

    fn folders(&mut self, folder: &str) {
        let ends = folder.match_indices('\\').skip(1).map(|(k, _)| k);
        for path in ends.map(|k| &folder[..k]) {
            self.tree
                .entry(path.to_lowercase())
                .or_insert_with(|| (path.into(), None));
        }
    }

    fn has_folder(&self, folder: &str) -> bool {
        let f = folder.trim_end_matches('\\').to_lowercase();
        f.len() == 2 && "ce".contains(&f[..1]) || matches!(self.tree.get(&f), Some((_, None)))
    }

    fn opened(&mut self, o: Open) -> Vec<u8> {
        self.open.push(Some(o));
        (self.open.len() as u32 + 0x40).to_le_bytes().to_vec()
    }

    fn at(&mut self, handle: u32) -> Result<&mut Option<Open>, i32> {
        let k = (handle as usize).checked_sub(0x41).ok_or(BAD_HANDLE)?;
        self.open.get_mut(k).filter(|o| o.is_some()).ok_or(BAD_HANDLE)
    }

    /// Takes what has come and answers what is whole.
    pub(crate) fn hears(&mut self, come: &mut Vec<u8>, out: &mut Vec<u8>) {
        if !self.named {
            if come.len() < 40 {
                return;
            }
            let hello: Vec<u8> = come.drain(..40).collect();
            assert_eq!(word(&hello, 0), 0);
            assert!(hello[4..36].starts_with(b"SCRFS\0"), "the library's name");
            let start = if (6..=31).contains(&hello[36]) {
                self.start
            } else {
                NOT_SUPPORTED
            };
            out.extend_from_slice(&start.to_le_bytes());
            self.named = true;
        }
        while come.len() >= 4 && come.len() >= 4 + word(come, 0) as usize {
            let n = word(come, 0) as usize;
            let m: Vec<u8> = come.drain(..4 + n).skip(4).collect();
            assert!(m.len() < 0x5000 + 64, "the phone's buffer");
            let (error, body) = match self.does(u16::from_le_bytes([m[0], m[1]]), &m) {
                Ok(b) => (0, b),
                Err(e) => (e, Vec::new()),
            };
            out.extend_from_slice(&(body.len() as u32 + 8).to_le_bytes());
            out.extend_from_slice(&[0x11, 0, m[2], m[3]]);
            out.extend_from_slice(&error.to_le_bytes());
            out.extend(body);
        }
    }

    fn does(&mut self, command: u16, m: &[u8]) -> Result<Vec<u8>, i32> {
        match command {
            0x01 => {
                *self.at(word(m, 4))? = None;
                Ok(Vec::new())
            }
            0x10 => {
                let (folder, _) = text(m, 8);
                assert_eq!(word(m, 4), 0x16, "folders, hidden and system files too");
                assert!(folder.ends_with('\\'));
                if !self.has_folder(&folder) {
                    return Err(NO_PATH);
                }
                let all = self.tree.iter().filter(|(k, _)| parent(k) == folder.to_lowercase());
                let entries = all.map(|(_, (path, data))| entry(path, data.as_deref())).collect();
                Ok(self.opened(Open::Folder(entries)))
            }
            0x12 => {
                let Some(Open::Folder(entries)) = self.at(word(m, 4))? else {
                    return Err(BAD_HANDLE);
                };
                if entries.is_empty() {
                    return Err(END);
                }
                // three an answer, for a second one to be needed
                Ok(entries.drain(..entries.len().min(3)).flatten().collect())
            }
            0x13 => {
                let mut kinds = [0; 26];
                (kinds[2], kinds[3], kinds[4], kinds[25]) = (6, 5, 6, 7);
                Ok(kinds.to_vec())
            }
            0x14 => {
                let (name, size) = match word(m, 4) {
                    2 => ("", 7u64 << 20),
                    4 => ("My card", 32 << 20),
                    25 => ("", 16 << 20),
                    _ => return Err(-18),
                };
                let mut b = vec![0; 20];
                b.extend_from_slice(&size.to_le_bytes());
                b.extend_from_slice(&(self.room as u64).to_le_bytes());
                b.extend_from_slice(&(name.len() as u32).to_le_bytes());
                b.extend(utf16(name));
                b.resize(36 + 4 + 256 + 40, 0);
                Ok(b)
            }
            0x16 => {
                let key = text(m, 8).0.to_lowercase();
                self.free(&key)?;
                Ok(self.opened(Open::File(key, 0)))
            }
            0x18 => {
                let most = usize::from(u16::from_le_bytes([m[8], m[9]]));
                let Some(Open::File(key, at)) = self.at(word(m, 4))? else {
                    return Err(BAD_HANDLE);
                };
                let (key, from) = (key.clone(), *at);
                let data = self.tree[&key].1.as_ref().expect("a file");
                let some = data[from..].iter().copied().take(most).collect::<Vec<_>>();
                if let Some(Open::File(_, at)) = self.at(word(m, 4))? {
                    *at += some.len();
                }
                Ok(some)
            }
            0x19 => {
                let Some(Open::File(key, _)) = self.at(word(m, 4))? else {
                    return Err(BAD_HANDLE);
                };
                let key = key.clone();
                self.room = self.room.checked_sub(m.len() - 8).ok_or(FULL)?;
                let data = self.tree.get_mut(&key).and_then(|f| f.1.as_mut()).expect("a file");
                data.extend_from_slice(&m[8..]);
                Ok(Vec::new())
            }
            0x1B => {
                let key = text(m, 4).0.to_lowercase();
                self.free(&key)?;
                self.tree.remove(&key);
                Ok(Vec::new())
            }
            0x1C => {
                let key = text(m, 4).0.to_lowercase();
                let (path, data) = self.tree.get(&key).ok_or(NOT_FOUND)?;
                Ok(entry(path, data.as_deref()))
            }
            0x1F => {
                let (from, end) = text(m, 4);
                let (to, _) = text(m, end);
                let from = from.to_lowercase();
                if self.tree.contains_key(&to.to_lowercase()) {
                    return Err(EXISTS);
                }
                let (_, data) = self.tree.remove(&from).ok_or(NOT_FOUND)?;
                self.tree.insert(to.to_lowercase(), (to, data));
                Ok(Vec::new())
            }
            0x20 => {
                let (folder, _) = text(m, 4);
                assert!(folder.ends_with('\\'));
                if self.has_folder(&folder) {
                    return Err(EXISTS);
                }
                self.folders(&folder);
                Ok(Vec::new())
            }
            0x21 => {
                let folder = text(m, 4).0.to_lowercase();
                assert!(folder.ends_with('\\'));
                if self.tree.keys().any(|k| k.starts_with(&folder)) {
                    return Err(IN_USE);
                }
                let key = folder.trim_end_matches('\\');
                self.tree.remove(key).map(|_| Vec::new()).ok_or(NO_PATH)
            }
            0x29 | 0x2A => {
                assert_eq!(word(m, 4), 0x200, "to write, alone");
                let (path, _) = text(m, 8);
                let key = path.to_lowercase();
                if path.starts_with("Z:") {
                    return Err(DENIED);
                }
                if !self.has_folder(parent(&path)) {
                    return Err(NO_PATH);
                }
                if self.tree.contains_key(&key) {
                    if command == 0x29 {
                        return Err(EXISTS);
                    }
                    self.free(&key)?;
                }
                self.tree.insert(key.clone(), (path, Some(Vec::new())));
                Ok(self.opened(Open::File(key, 0)))
            }
            _ => Err(NOT_SUPPORTED),
        }
    }

    /// A file that is there and that nobody holds.
    fn free(&self, key: &str) -> Result<(), i32> {
        if self.held.iter().any(|h| h == key) {
            return Err(IN_USE);
        }
        self.tree.get(key).map(|_| ()).ok_or(NOT_FOUND)
    }
}

/// An entry as the service writes one: a file of 21 September 2004, 12:00:00.
fn entry(path: &str, data: Option<&[u8]>) -> Vec<u8> {
    let name = &path[parent(path).len()..];
    let kind: &[u8] = if data.is_some() { b"text/plain" } else { b"" };
    let short = if name.len() > 12 { "LONGNA~1" } else { "" };
    let mut b = Vec::new();
    for w in [
        short.len() as u32,
        kind.len() as u32,
        if data.is_some() { 0x20 } else { 0x10 },
        data.map_or(0, <[u8]>::len) as u32,
    ] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    // days from the phone's year 0 to 1970, and from there
    let day = 719_540 + 12_682;
    b.extend_from_slice(&((day * 86_400 + 43_200) * 1_000_000u64).to_le_bytes());
    b.extend_from_slice(&[0; 12]);
    b.extend_from_slice(&(name.encode_utf16().count() as u32).to_le_bytes());
    b.extend(utf16(name));
    b.resize(b.len().next_multiple_of(4), 0xEE);
    b.extend(utf16(short));
    b.extend_from_slice(kind);
    b.resize(b.len().next_multiple_of(4), 0xEE);
    b
}
