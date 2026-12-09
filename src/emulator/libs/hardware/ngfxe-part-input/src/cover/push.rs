// SPDX-License-Identifier: MPL-2.0

//! The cover's push: the suite in the cover's memory installed on the phone over the link, as the Fun Shell's guide
//! says its shell does with *Cover browser* on its first attach ("the shell automatically installs the Cover browser
//! application in the Collection submenu of the Applications menu" \[W: the guide\]).
//!
//! How the real shell installs is \[U\]. The push takes the one path the phone offers a Phonet device, its file system
//! (resource `0x6D`), with the messages a PC sends over the cable, built by `ngfxe_phonet::fs`; the cover is a Phonet
//! device on the phone's router \[C:run\]. The cover's processor does what `ngfxe_content`'s `Install` does for a suite
//! by id, one request at a time, each sent when the last is answered \[S\]:
//!
//! 1. the suite's folder made in the phone's Applications folder (`0x04`); a folder of that name there already (result
//!    `0x0A`) means the suite is installed, and the push is done;
//! 2. for the JAD, then the JAR: the file made empty (`0x02`, its type the phone's), its bytes written in pieces of
//!    [`CHUNK`] (`0x0C`), and its CRC asked (`0x42`) and checked against the bytes' ([`fs::fs_crc16`]).
//!
//! The phone's Java manager lists a new suite folder at once \[C\]; on the 3220's 06.22 a suite filed there shows in
//! Applications › Collection \[C:run\]. The suite and its destination are the cover's fitting ([`Suite`]); the push's
//! progress is the cover's state, so a snapshot taken mid-push restores to the same push.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_state::Visit;
use ngfxe_phonet::fs::{self, Answer};

use super::link::{Link, MEDIA_I2C, PHONE_DEVICE};

/// The largest piece of a file one write carries \[S\] (the PC's are larger; the cover's messages stay under the
/// link's [`super::link::MSG_MAX`]).
pub const CHUNK: usize = 128;

/// The suite in the cover's memory and where the phone keeps suites: the input the cover is fitted with.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Suite {
    /// The phone's Applications folder's id (the build's content caps).
    pub folder: u32,
    /// The type the phone gives a JAD (the build's content caps).
    pub jad_type: u32,
    /// The type the phone gives a JAR.
    pub jar_type: u32,
    /// The suite's folder's name.
    pub name: String,
    /// The JAD's file name.
    pub jad_name: String,
    /// The JAD's bytes.
    pub jad: Vec<u8>,
    /// The JAR's file name.
    pub jar_name: String,
    /// The JAR's bytes.
    pub jar: Vec<u8>,
}

/// The characters no file or folder name on the phone may hold (the file system's name check, the same on every build
/// measured \[C\]); the cover's firmware puts `_` for them \[S\].
const FORBIDDEN: &str = "\"*/:<>?\\|";

/// The longest suite name the cover gives a folder \[S\]: its files' names, `.jad` and `.jar` after it, stay
/// under the phone's 99 characters.
const NAME_MAX: usize = 95;

impl Suite {
    /// The suite of `jad` and `jar`, for the build whose Applications folder is `folder` and whose JAD and JAR types
    /// are `jad_type` and `jar_type`: its folder and its files named as the phone's own suites are, `<Name>/<Name>.jad`
    /// and `<Name>/<Name>.jar` \[C\], after the JAD's `MIDlet-Name` \[S\].
    ///
    /// # Errors
    ///
    /// A JAD without a `MIDlet-Name`.
    pub fn new(folder: u32, jad_type: u32, jar_type: u32, jad: &[u8], jar: &[u8]) -> Result<Suite, String> {
        let text = String::from_utf8_lossy(jad);
        let Some(raw) = jad_attr(&text, "MIDlet-Name") else {
            return Err(String::from("its JAD names no MIDlet-Name"));
        };
        let name: String = raw
            .chars()
            .map(|c| {
                if FORBIDDEN.contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .take(NAME_MAX)
            .collect();
        if name.trim().is_empty() {
            return Err(String::from("its JAD's MIDlet-Name is empty"));
        }
        Ok(Suite {
            folder,
            jad_type,
            jar_type,
            jad_name: alloc::format!("{name}.jad"),
            jar_name: alloc::format!("{name}.jar"),
            name,
            jad: jad.to_vec(),
            jar: jar.to_vec(),
        })
    }
}

/// The value of a JAD's attribute `key`: a leading byte-order mark skipped, lines split at CR, LF or CRLF, a repeated
/// key's first value, spaces and tabs trimmed. A copy of `ngfxe-content`'s reader, out of this layer's reach;
/// `tests/tests/copies.rs` holds the two alike.
#[doc(hidden)]
#[must_use]
pub fn jad_attr<'a>(jad: &'a str, key: &str) -> Option<&'a str> {
    let jad = jad.strip_prefix('\u{FEFF}').unwrap_or(jad);
    jad.split(['\r', '\n']).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim_matches([' ', '\t']) == key).then(|| v.trim_matches([' ', '\t']))
    })
}

/// The push's stages.
const IDLE: u8 = 0;
/// The suite's folder asked for.
const FOLDER: u8 = 1;
/// A file asked for.
const CREATE: u8 = 2;
/// A piece of the file written.
const WRITE: u8 = 3;
/// The file's CRC asked for.
const CRC: u8 = 4;
/// Done: the suite is on the phone.
const DONE: u8 = 5;
/// Stopped on the phone's refusal.
const FAILED: u8 = 6;

/// The push, and its state visit: part of the `cover` section.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
pub struct Push {
    /// The stage ([`IDLE`] … [`FAILED`]).
    #[state]
    stage: u8,
    /// The file under way: 0 the JAD, 1 the JAR.
    #[state]
    file: u8,
    /// Its bytes written so far.
    #[state]
    offset: u32,
    /// The suite's folder's id, as the phone answered.
    #[state]
    folder_id: u32,
    /// The file's id, as the phone answered.
    #[state]
    file_id: u32,
    /// A request was sent and its answer is awaited.
    #[state]
    #[wire(bool8)]
    waiting: bool,
    /// The result of the answer that stopped the push (or `0x0A`: the suite's folder was there).
    #[state]
    result: u8,
    /// Requests sent, a count.
    #[state]
    requests: u32,
}

impl Push {
    /// One turn of the cover's processor, after the link moved: the phone's answer taken, the next request sent.
    /// Without a suite, or past its end, a message from the phone is taken and left.
    pub fn serve(&mut self, link: &mut Link, suite: Option<&Suite>) {
        let Some(s) = suite else {
            link.consume();
            return;
        };
        if let Some(msg) = link.received() {
            let answer = (msg.len() > 6 && msg[3] == fs::PN_FILE)
                .then(|| fs::answer(&msg[6..]))
                .flatten();
            link.consume();
            if self.waiting
                && let Some(a) = answer
            {
                self.waiting = false;
                self.answered(&a, s);
            }
        }
        if self.stage == IDLE && link.can_send() {
            self.stage = FOLDER;
        }
        if !self.waiting && link.can_send() && (FOLDER..=CRC).contains(&self.stage) {
            let payload = self.request(s);
            let mut msg = Vec::with_capacity(payload.len() + 6);
            msg.extend_from_slice(&[MEDIA_I2C, PHONE_DEVICE, link.device(), fs::PN_FILE]);
            msg.extend_from_slice(&(payload.len() as u16).to_be_bytes());
            msg.extend_from_slice(&payload);
            if link.send(&msg) {
                self.waiting = true;
                self.requests = self.requests.wrapping_add(1);
            }
        }
    }

    /// The file under way: its name, type and bytes.
    fn current<'a>(&self, s: &'a Suite) -> (&'a str, u32, &'a [u8]) {
        if self.file == 0 {
            (&s.jad_name, s.jad_type, &s.jad)
        } else {
            (&s.jar_name, s.jar_type, &s.jar)
        }
    }

    /// The request of the stage.
    fn request(&self, s: &Suite) -> Vec<u8> {
        let (name, fs_type, bytes) = self.current(s);
        match self.stage {
            FOLDER => fs::make_folder(s.folder, &s.name),
            CREATE => fs::create(self.folder_id, name, fs_type, None),
            WRITE => {
                let at = self.offset as usize;
                let end = (at + CHUNK).min(bytes.len());
                fs::write(self.file_id, self.offset, &bytes[at..end])
            }
            _ => fs::crc(self.file_id),
        }
    }

    /// The phone's answer to the request of the stage.
    fn answered(&mut self, a: &Answer, s: &Suite) {
        let (_, _, bytes) = self.current(s);
        match (self.stage, a) {
            (FOLDER, Answer::Made { result: 1, id }) => {
                self.folder_id = *id;
                self.stage = CREATE;
            }
            // a folder of the suite's name is there: the suite was installed before
            (FOLDER, Answer::Made { result: 0x0A, .. }) => {
                self.result = 0x0A;
                self.stage = DONE;
            }
            (CREATE, Answer::Made { result: 1, id }) => {
                self.file_id = *id;
                self.offset = 0;
                self.stage = if bytes.is_empty() { CRC } else { WRITE };
            }
            (WRITE, Answer::Written { result: 1 }) => {
                self.offset = (self.offset as usize + CHUNK).min(bytes.len()) as u32;
                if self.offset as usize >= bytes.len() {
                    self.stage = CRC;
                }
            }
            (CRC, Answer::Crc { result: 1, crc }) if *crc == fs::fs_crc16(bytes) => {
                if self.file == 0 {
                    self.file = 1;
                    self.stage = CREATE;
                } else {
                    self.stage = DONE;
                }
            }
            (_, a) => {
                self.result = match a {
                    Answer::Made { result, .. }
                    | Answer::Written { result }
                    | Answer::Crc { result, .. }
                    | Answer::Free { result, .. }
                    | Answer::Details { result, .. }
                    | Answer::Listed { result, .. }
                    | Answer::Read { result, .. }
                    | Answer::Removed { result }
                    | Answer::Opened { result, .. }
                    | Answer::Path { result, .. } => *result,
                    Answer::Other(m) => *m,
                };
                self.stage = FAILED;
            }
        }
    }

    /// Whether the suite is on the phone (pushed, or found there).
    #[must_use]
    pub const fn done(&self) -> bool {
        self.stage == DONE
    }

    /// The report's line, when a suite is fitted: the push's stage and counts.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write, s: &Suite) -> core::fmt::Result {
        let (name, _, bytes) = self.current(s);
        let stage = match self.stage {
            IDLE => String::from("waiting for the link"),
            FOLDER => String::from("making its folder"),
            CREATE => alloc::format!("making {name}"),
            WRITE => alloc::format!("writing {name}, {} of {} bytes", self.offset, bytes.len()),
            CRC => alloc::format!("checking {name}"),
            DONE if self.result == 0x0A => String::from("done: its folder was there already"),
            DONE => alloc::format!(
                "done: {} ({} bytes) and {} ({} bytes)",
                s.jad_name,
                s.jad.len(),
                s.jar_name,
                s.jar.len()
            ),
            _ => alloc::format!(
                "stopped: the phone answered {:#04x} ({})",
                self.result,
                fs::fs_result_words(self.result)
            ),
        };
        writeln!(f, "cover     push {}: {stage}; {} requests", s.name, self.requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suite() -> Suite {
        Suite::new(
            0x0001_0007,
            0x0001_0005,
            0x0010_0001,
            b"MIDlet-Name: probe
",
            &[b'Z'; 300],
        )
        .unwrap()
    }

    /// A suite's names are its JAD's `MIDlet-Name`'s, the characters a name may not hold put as `_`; a JAD without
    /// one is refused.
    #[test]
    fn a_suite_is_named_after_its_jad() {
        let s = Suite::new(
            1,
            2,
            3,
            b"MIDlet-Version: 1.0
MIDlet-Name:  lcif probe 
",
            b"",
        )
        .unwrap();
        assert_eq!(
            (s.name.as_str(), s.jad_name.as_str(), s.jar_name.as_str()),
            ("lcif probe", "lcif probe.jad", "lcif probe.jar")
        );
        let s = Suite::new(
            1,
            2,
            3,
            b"MIDlet-Name: a/b:c
",
            b"",
        )
        .unwrap();
        assert_eq!(s.name, "a_b_c");
        let s = Suite::new(1, 2, 3, b"\xEF\xBB\xBFMIDlet-Name: GPS\rMIDlet-Version: 1.0\r", b"").unwrap();
        assert_eq!(s.name, "GPS", "a byte-order mark and CR line ends");
        assert_eq!(
            Suite::new(
                1,
                2,
                3,
                b"MIDlet-Version: 1.0
",
                b""
            )
            .unwrap_err(),
            "its JAD names no MIDlet-Name"
        );
    }

    /// The push, against a phone written here: the folder, the JAD (one write), the JAR (three), each CRC — the
    /// requests in order, each into what the phone answered.
    #[test]
    fn the_push_makes_the_folder_and_writes_both_files() {
        let s = suite();
        let mut p = Push {
            stage: FOLDER,
            ..Push::default()
        };
        let mut reqs: Vec<Vec<u8>> = Vec::new();
        for _ in 0..20 {
            if p.done() {
                break;
            }
            let req = p.request(&s);
            let ans: Vec<u8> = match req[3] {
                fs::MAKE_FOLDER => alloc::vec![0x01, 0x00, 0x00, 0x05, 1, 0, 0x00, 0x01, 0x00, 0x40],
                fs::CREATE => alloc::vec![0x01, 0x00, 0x00, 0x03, 1, 0, 0x00, 0x01, 0x00, 0x41 + p.file],
                fs::WRITE => alloc::vec![0x01, 0x00, 0x00, 0x0D, 1],
                _ => {
                    let c = fs::fs_crc16(p.current(&s).2).to_be_bytes();
                    alloc::vec![0x01, 0x00, 0x00, 0x43, 1, 0, c[0], c[1]]
                }
            };
            reqs.push(req);
            p.answered(&fs::answer(&ans).unwrap(), &s);
        }
        assert!(p.done(), "stage {}", p.stage);
        let ids: Vec<u8> = reqs.iter().map(|r| r[3]).collect();
        assert_eq!(
            ids,
            [
                fs::MAKE_FOLDER,
                fs::CREATE,
                fs::WRITE,
                fs::CRC,
                fs::CREATE,
                fs::WRITE,
                fs::WRITE,
                fs::WRITE,
                fs::CRC
            ]
        );
        // the files made in the folder the phone made; the JAR's writes into its file, 128, 128 and 44 bytes at 0,
        // 128 and 256
        assert_eq!(&reqs[1][6..10], &0x0001_0040u32.to_be_bytes());
        assert_eq!(&reqs[5][6..10], &0x0001_0042u32.to_be_bytes());
        let at_len = |r: &[u8]| {
            (
                u32::from_be_bytes(r[10..14].try_into().unwrap()),
                u32::from_be_bytes(r[18..22].try_into().unwrap()),
            )
        };
        assert_eq!(
            [at_len(&reqs[5]), at_len(&reqs[6]), at_len(&reqs[7])],
            [(0, 128), (128, 128), (256, 44)]
        );
        assert_eq!(&reqs[7][22..], &s.jar[256..]);
    }

    /// Every request the push sends fits one message of the link, with the router's header.
    #[test]
    fn every_request_fits_the_link() {
        let s = suite();
        for (stage, file) in [(FOLDER, 0), (CREATE, 0), (WRITE, 1), (CRC, 1)] {
            let p = Push {
                stage,
                file,
                ..Push::default()
            };
            assert!(p.request(&s).len() + 6 <= super::super::link::MSG_MAX, "stage {stage}");
        }
    }

    /// A folder of the suite's name there already: the push is done without writing.
    #[test]
    fn a_suite_installed_before_is_left() {
        let s = suite();
        let mut p = Push {
            stage: FOLDER,
            waiting: true,
            ..Push::default()
        };
        p.answered(&Answer::Made { result: 0x0A, id: 0 }, &s);
        assert!(p.done());
        let mut r = String::new();
        p.report(&mut r, &s).unwrap();
        assert!(r.contains("its folder was there already"), "{r}");
    }

    /// A CRC that is not the bytes' stops the push, in the phone's words.
    #[test]
    fn a_wrong_crc_stops_the_push() {
        let s = suite();
        let mut p = Push {
            stage: CRC,
            waiting: true,
            ..Push::default()
        };
        p.answered(&Answer::Crc { result: 1, crc: 0x1234 }, &s);
        assert_eq!(p.stage, FAILED);
    }
}
