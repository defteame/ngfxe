// SPDX-License-Identifier: MPL-2.0

//! A Symbian phone's agenda service behind port 3000, played over entries in memory: the messages that the 6600's
//! software reads and writes \[C:fw\].

const NOT_FOUND: i8 = -1;
const NOT_SUPPORTED: i8 = -5;
const NOT_READY: i8 = -18;
const FULL: i8 = -26;
/// The most octets of an entry in one answer.
const BLOCK: usize = 100;

/// The service.
#[derive(Default)]
pub(crate) struct Agnda {
    /// Each entry's running number and what the PC gave for it.
    pub(crate) all: Vec<(u32, Vec<u8>)>,
    /// How many entries there have been.
    last: u32,
    /// The numbers of the to-do lists.
    lists: Vec<u32>,
    /// The entries there is room for.
    room: usize,
    /// The number the calendar's opening ends with.
    pub(crate) start: i8,
    named: bool,
    open: bool,
    ready: bool,
    /// The blocks of the entry on its way in, and what of the one on its way out was sent.
    coming: Vec<u8>,
    going: usize,
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("four octets"))
}

impl Agnda {
    /// An empty calendar with these to-do lists, and room for so many entries.
    pub(crate) fn new(lists: &[u32], room: usize) -> Agnda {
        Agnda {
            lists: lists.to_vec(),
            room,
            ..Agnda::default()
        }
    }

    /// Takes what has come and answers what is whole.
    pub(crate) fn hears(&mut self, come: &mut Vec<u8>, out: &mut Vec<u8>) {
        if !self.named {
            if come.len() < 40 {
                return;
            }
            let hello: Vec<u8> = come.drain(..40).collect();
            assert!(hello[4..36].starts_with(b"AGNDASVR\0"), "the library's name");
            out.extend_from_slice(&[0; 4]);
            self.named = true;
        }
        while come.len() >= 4 && come.len() >= 4 + word(come, 0) as usize {
            let n = word(come, 0) as usize;
            assert!(n <= 0x800, "the phone's buffer");
            let m: Vec<u8> = come.drain(..4 + n).skip(4).collect();
            let (error, body) = match self.does(m[0], &m[1..]) {
                Ok(b) => (0, b),
                Err(e) => (e, Vec::new()),
            };
            out.extend_from_slice(&(body.len() as u32 + 1).to_le_bytes());
            out.push(error.cast_unsigned());
            out.extend(body);
        }
    }

    /// Where the entry with `running` is.
    fn at(&self, running: u32) -> Result<usize, i8> {
        self.all.iter().position(|e| e.0 == running).ok_or(NOT_FOUND)
    }

    /// The entry that the last block, `b`, makes whole; `None` before it.
    fn whole(&mut self, b: &[u8]) -> Option<Vec<u8>> {
        let (more, block) = b.split_last().expect("a block");
        self.coming.extend_from_slice(block);
        (*more == 0).then(|| core::mem::take(&mut self.coming))
    }

    fn does(&mut self, command: u8, b: &[u8]) -> Result<Vec<u8>, i8> {
        if command != 1 && !self.open || matches!(command, 2 | 11..=13) && !self.ready {
            return Err(NOT_READY);
        }
        match command {
            1 => {
                assert_eq!(b, b"\x5CC:\\System\\Data\\Calendar", "a count and a text");
                if self.start != 0 {
                    return Err(self.start);
                }
                self.open = true;
                Ok(Vec::new())
            }
            2 => {
                let entry = &self.all[self.at(word(b, 0))?].1;
                let rest = &entry[self.going..];
                let mut some = rest[..rest.len().min(BLOCK)].to_vec();
                let more = rest.len() > BLOCK;
                self.going = if more { self.going + BLOCK } else { 0 };
                some.push(u8::from(more));
                Ok(some)
            }
            11 => {
                let Some(entry) = self.whole(b) else {
                    return Ok(b.to_vec());
                };
                if self.all.len() == self.room {
                    return Err(FULL);
                }
                self.last += 1;
                self.all.push((self.last, numbered(entry, self.last)));
                Ok([self.last.to_le_bytes(), place(self.last).to_le_bytes()].concat())
            }
            12 => {
                self.all.remove(self.at(word(b, 0))?);
                Ok(Vec::new())
            }
            13 => {
                let Some(entry) = self.whole(b) else {
                    return Ok(b.to_vec());
                };
                let running = word(&entry, 11);
                let at = self.at(running)?;
                assert_eq!(word(&entry, 5), place(running), "the entry's own numbers");
                self.all[at].1 = entry;
                Ok(place(running).to_le_bytes().to_vec())
            }
            25 => {
                assert_eq!(b.len(), 40, "five days");
                self.ready = true;
                Ok(Vec::new())
            }
            27 => {
                let mut out = vec![(self.lists.len() as u8) << 1];
                for l in &self.lists {
                    out.extend_from_slice(&l.to_le_bytes());
                    out.extend_from_slice(&[0; 4]);
                    out.extend_from_slice(b"\x08List");
                }
                Ok(out)
            }
            29 => {
                self.open = false;
                Ok(Vec::new())
            }
            _ => Err(NOT_SUPPORTED),
        }
    }
}

/// Where in the file the entry with `running` is, as the phone says it.
fn place(running: u32) -> u32 {
    0x1000_0000 + running
}

/// `entry`, with the numbers the phone gives it.
fn numbered(mut entry: Vec<u8>, running: u32) -> Vec<u8> {
    assert_eq!(
        (word(&entry, 0), word(&entry, 5), word(&entry, 11)),
        (4, 0, 0),
        "a new entry"
    );
    entry[5..9].copy_from_slice(&place(running).to_le_bytes());
    entry[11..15].copy_from_slice(&running.to_le_bytes());
    entry
}
