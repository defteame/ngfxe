// SPDX-License-Identifier: MPL-2.0

//! A Symbian phone's contact service behind port 3002, played over cards in memory: the messages that the 6600's
//! software reads and writes \[C:fw\].

use miniz_oxide::deflate::compress_to_vec_zlib;

/// The service.
#[derive(Default)]
pub(crate) struct Contpro {
    /// Each contact's number and the lines of its card between the first two and the last.
    pub(crate) all: Vec<(u32, String)>,
    /// The number that every request ends with, if not 0.
    pub(crate) error: i32,
    /// How many contacts there have been.
    pub(crate) last: u32,
    pub(crate) open: bool,
}

/// The lines `has`, changed by `told`: a field is set by its name and kind, or goes when it is told empty; what is not
/// named stays \[C:run\].
fn changed(has: &str, told: &str) -> String {
    let mut lines: Vec<&str> = has.split_inclusive("\r\n").collect();
    for l in told.split_inclusive("\r\n") {
        let (field, value) = l.split_once(':').expect("a field");
        let at = lines.iter().position(|h| h.split(':').next() == Some(field));
        match (at, value.trim_matches([';', '\r', '\n']).is_empty()) {
            (Some(at), true) => {
                lines.remove(at);
            }
            (Some(at), false) => lines[at] = l,
            (None, true) => {}
            (None, false) => lines.push(l),
        }
    }
    lines.concat()
}

fn uid(id: u32) -> String {
    format!("0011-2233-{id}")
}

impl Contpro {
    fn card(&self, id: u32) -> String {
        let (_, lines) = self.all.iter().find(|(k, _)| *k == id).expect("the contact");
        format!("BEGIN:VCARD\r\nVERSION:2.1\r\nUID:{}\r\n{lines}END:VCARD\r\n", uid(id))
    }

    /// The contact that `card` names, and its other lines.
    fn told(&self, card: &str) -> (Option<u32>, String) {
        let mut lines = card.split_inclusive("\r\n");
        assert_eq!(
            (lines.next(), lines.next()),
            (Some("BEGIN:VCARD\r\n"), Some("VERSION:2.1\r\n"))
        );
        let (mut id, mut rest) = (None, String::new());
        for l in lines.take_while(|l| *l != "END:VCARD\r\n") {
            match l.strip_prefix("UID:") {
                Some(u) => id = self.all.iter().map(|c| c.0).find(|k| uid(*k) == u.trim_end()),
                None => rest.push_str(l),
            }
        }
        (id, rest)
    }

    fn does(&mut self, body: &[u8]) -> Result<Vec<u8>, i32> {
        if self.error != 0 {
            return Err(self.error);
        }
        if !self.open {
            let name: Vec<u8> = "C:\\System\\Data\\Contacts.cdb"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            assert_eq!(body, name);
            self.open = true;
            return Ok(b"0\x001\x00".to_vec());
        }
        let card = String::from_utf8_lossy(&body[1..]).into_owned();
        match body[0] {
            0 => {
                assert_eq!(body[1..], 0x7FFF_FFFFu32.to_le_bytes());
                let mut out = Vec::new();
                for some in self.all.chunks(40) {
                    let cards: String = some.iter().map(|c| self.card(c.0)).collect();
                    let packed = compress_to_vec_zlib(cards.as_bytes(), 6);
                    out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
                    out.extend_from_slice(&packed);
                }
                if self.all.is_empty() {
                    let packed = compress_to_vec_zlib(b"BEGIN:VCARD\r\nEND:VCARD\r\n", 6);
                    out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
                    out.extend_from_slice(&packed);
                }
                Ok(out)
            }
            1 => {
                let (id, lines) = self.told(&card);
                let id = id.unwrap_or_else(|| {
                    self.last += 1;
                    self.all.push((self.last, String::new()));
                    self.last
                });
                if lines.is_empty() {
                    self.all.retain(|c| c.0 != id); // as the 6600 does \[C:run\]
                    return Ok(Vec::new());
                }
                let has = self.all.iter_mut().find(|c| c.0 == id).expect("the contact");
                has.1 = changed(&has.1, &lines);
                Ok(self.card(id).into_bytes())
            }
            3 => {
                let (id, lines) = self.told(&card);
                assert_eq!(lines, "", "nothing but the contact's name");
                self.all.retain(|c| Some(c.0) != id);
                Ok(Vec::new())
            }
            7 => Ok(self
                .all
                .iter()
                .flat_map(|c| format!("BEGIN:VCARD\r\nVERSION:2.1\r\nUID:{}\r\nEND:VCARD\r\n", uid(c.0)).into_bytes())
                .collect()),
            _ => Err(-5),
        }
    }

    /// Takes what has come and answers what is whole.
    pub(crate) fn hears(&mut self, come: &mut Vec<u8>, out: &mut Vec<u8>) {
        while let Some(n) = come.first_chunk::<4>().map(|n| u32::from_le_bytes(*n) as usize) {
            if come.len() < 4 + n {
                return;
            }
            let body: Vec<u8> = come.drain(..4 + n).skip(4).collect();
            let (e, with) = match self.does(&body) {
                Ok(b) => (0i32, b),
                Err(e) => (e, Vec::new()),
            };
            out.extend_from_slice(&(with.len() as u32 + 4).to_le_bytes());
            out.extend_from_slice(&e.to_le_bytes());
            out.extend_from_slice(&with);
        }
    }
}
