// SPDX-License-Identifier: MPL-2.0

//! The moment a phone was left in, kept so that it goes on from there where the system ended the program without asking
//! (an Android app put away, a page the browser dropped). One file a phone, `resume/resume.d4r` in its folder ([`FILE`]):
//! a few lines that say whose moment it is ([`Record`]), an empty line, and the machine's snapshot. One file, so that one
//! rename makes it whole.
//!
//! **What a phone saved is never undone by it.** A snapshot holds the phone's memory too, so one taken before a contact
//! was saved would take the contact away. The record therefore names what the folder held of the phone's memory when the
//! moment was taken, by its bytes: the flash and the SIM card's contents ([`Held`]). It is used only where the folder holds
//! exactly those bytes still ([`usable`]). Whatever changed them since, the phone itself, an import, an edit of its files,
//! a reset, a copy put back, the moment is of the past and the phone starts from power-on with everything it saved. No
//! writer of the folder has to know of this file.
//!
//! In doubt it is power-on: another phone's file, another ngfxe's or another machine behaviour's, one of a phone whose
//! options are others now, one that is damaged, one whose start die is gone, one that was tried and did not run
//! ([`TRIED`]), and one the session refuses.
//!
//! It is the running phone's alone: gone once a person stops the phone or switches it off, in no export and in no
//! duplicate. The phones with a medium beside their flash (a NAND, a memory card) keep none yet.

use std::fmt::Write as _;

use ngfxe_digest::{Sha256, sha256, sha256_hex, unhex_lower};
use ngfxe_emu_proto::api::ReplayHeader;
use ngfxe_emu_proto::options::{NetTime, SessionOptions};

/// The file, in a phone's folder.
pub const FILE: &str = ngfxe_app_model::folder::RESUME_FILE;
/// Beside it while a phone that went on from it has not run for long yet: written before the snapshot is restored, gone
/// once the phone has run [`TRIED_US`] or was left in good order. There at a start, the moment ended the program and is
/// not tried again.
pub const TRIED: &str = ngfxe_app_model::folder::RESUME_TRIED;
/// How long a phone runs before the moment it went on from is held to be good, microseconds of the wall.
pub const TRIED_US: u64 = 20_000_000;

/// The first line; the number is the file's form.
const MARK: &str = "ngfxe resume 1";
/// The longest head read (a record is some 400 bytes).
const HEAD_MOST: usize = 4_096;
/// The flash is known in pieces of this size, the kept state's own blocks.
const BLOCK: usize = 64 * 1024;

/// What a phone's folder holds of its memory, by its bytes: each block of its flash, and its SIM card's contents. Kept up
/// to date block by block, so a write of two blocks costs two blocks' digests and not 16 MB.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    blocks: Vec<[u8; 32]>,
    len: usize,
    card: Option<[u8; 32]>,
}

impl Held {
    /// The flash `die` and the SIM card's contents `card` (`None`: no card).
    #[must_use]
    pub fn of(die: &[u8], card: Option<&[u8]>) -> Held {
        Held {
            blocks: die.chunks(BLOCK).map(sha256).collect(),
            len: die.len(),
            card: card.map(sha256),
        }
    }

    /// The flash is `die` now, which differs in `blocks` (each 64 KB, by its number), and the card holds `card`.
    pub fn lay(&mut self, die: &[u8], blocks: &[usize], card: Option<&[u8]>) {
        if die.len() != self.len {
            *self = Held::of(die, card);
            return;
        }
        for &b in blocks {
            if let (Some(sum), Some(bytes)) = (self.blocks.get_mut(b), die.chunks(BLOCK).nth(b)) {
                *sum = sha256(bytes);
            }
        }
        self.card = card.map(sha256);
    }

    /// One digest of it all.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(&(self.len as u64).to_le_bytes());
        for b in &self.blocks {
            h.update(b);
        }
        // a card that is out is not one that is empty
        h.update(&[u8::from(self.card.is_some())]);
        h.update(&self.card.unwrap_or_default());
        h.finalize()
    }
}

/// Whose moment a file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The phone's folder's name.
    pub phone: String,
    /// The ngfxe that wrote it: no other goes on from it.
    pub version: String,
    /// The machine behaviour that made it (`crate::kept`).
    pub behaviour: u32,
    /// The options its session was opened with ([`options_of`]).
    pub options: [u8; 32],
    /// What the folder held of the phone's memory ([`Held::digest`]).
    pub held: [u8; 32],
    /// When it was taken, seconds since 1970.
    pub left_unix: i64,
}

/// One digest of the options a session is opened with, for [`Record::options`]: what a person chose for the phone, its DSP
/// among them, and not where this start's files lie or what time it is, which are others at each start.
#[must_use]
pub fn options_of(o: &SessionOptions) -> [u8; 32] {
    let mut o = o.clone();
    o.media.image = None;
    o.rtc.file = None;
    o.keep = None;
    o.snapshots.restore = None;
    o.net.cell.time = NetTime {
        on: o.net.cell.time.on,
        ..NetTime::BEFORE
    };
    // sent once, at a phone's first start: whether they are still due is the phone's own state, and not a choice
    o.net.cell.settings = false;
    let header = ReplayHeader {
        headset_jack: false,
        options: o,
        start_media: Vec::new(),
        rtc: None,
        blobs: Vec::new(),
        machine_behaviour: None,
    };
    // options that do not encode are equal to none, so nothing goes on from them
    sha256(&ngfxe_emu_proto::encode_replay_header(&header).unwrap_or_default())
}

/// Why a moment is not used: the phone starts from its kept memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unusable {
    /// There is none.
    None,
    /// The file is not whole, or not one of these.
    Damaged,
    /// It is another phone's.
    OtherPhone,
    /// It was made by another ngfxe or another machine behaviour.
    OtherMachine,
    /// The phone's options are others now.
    OtherOptions,
    /// The phone's memory in the folder is another than it was then: something was saved, put back or taken out since.
    SavedSince,
    /// It was gone on from before, and the program ended soon after.
    Tried,
    /// The flash image its session started from is no longer in the folder.
    NoStart,
    /// The phone keeps no state, or has a medium beside its flash.
    NotKept,
    /// The session would not take it, in its words.
    Refused(String),
}

impl Unusable {
    /// For the phone's log.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Unusable::None => "there is none",
            Unusable::Damaged => "its file is damaged",
            Unusable::OtherPhone => "it is another phone's",
            Unusable::OtherMachine => "another version of ngfxe made it",
            Unusable::OtherOptions => "the phone's options were changed after it",
            Unusable::SavedSince => "the phone's memory was changed after it",
            Unusable::Tried => "ngfxe ended soon after it was last tried",
            Unusable::NoStart => "the flash image it was taken on is no longer here",
            Unusable::NotKept => "this phone keeps none",
            Unusable::Refused(why) => why,
        }
    }

    /// For the person; `None` where there is nothing to say (there was no moment to go back to).
    #[must_use]
    pub fn words(&self) -> Option<&'static str> {
        match self {
            Unusable::None | Unusable::NotKept => None,
            Unusable::OtherMachine => Some(
                "The phone started again: this version of ngfxe cannot open the moment it was left. What it saved is \
                 kept.",
            ),
            _ => Some("The phone started again from its saved memory."),
        }
    }
}

/// The file's head for `snapshot`, which follows it.
#[must_use]
pub fn head(r: &Record, snapshot: &[u8]) -> Vec<u8> {
    let mut t = String::new();
    let _ = write!(
        t,
        "{MARK}\nphone = {}\nversion = {}\nbehaviour = {}\noptions = {}\nheld = {}\nleft_unix = {}\nlength = {}\nsha256 \
         = {}\n\n",
        r.phone,
        r.version,
        r.behaviour,
        ngfxe_digest::Hex(&r.options),
        ngfxe_digest::Hex(&r.held),
        r.left_unix,
        snapshot.len(),
        sha256_hex(snapshot),
    );
    t.into_bytes()
}

/// What `head` ends with: its length, and the lines before the empty one.
fn split(file: &[u8]) -> Option<(&str, usize)> {
    let most = &file[..file.len().min(HEAD_MOST)];
    let end = most.windows(2).position(|w| w == b"\n\n")?;
    Some((core::str::from_utf8(&most[..end]).ok()?, end + 2))
}

/// The record at the head of `file`, which may be cut after it (a look at whose moment a folder holds), with the length
/// and the digest its snapshot has; `None` where it does not read.
fn read_head(file: &[u8]) -> Option<(Record, usize, usize, [u8; 32])> {
    let (text, at) = split(file)?;
    let mut lines = text.lines();
    if lines.next()? != MARK {
        return None;
    }
    let mut values = std::collections::BTreeMap::new();
    for l in lines {
        let (k, v) = l.split_once(" = ")?;
        // a name twice is no file of ours
        if values.insert(k, v).is_some() {
            return None;
        }
    }
    let digest = |name: &str| values.get(name).and_then(|v| unhex_lower::<32>(v));
    let r = Record {
        phone: (*values.get("phone")?).to_owned(),
        version: (*values.get("version")?).to_owned(),
        behaviour: values.get("behaviour")?.parse().ok()?,
        options: digest("options")?,
        held: digest("held")?,
        left_unix: values.get("left_unix")?.parse().ok()?,
    };
    Some((r, at, values.get("length")?.parse().ok()?, digest("sha256")?))
}

/// Whose moment the file holds whose first bytes are `head` ([`WHOSE`] of them are enough), its snapshot unread.
#[must_use]
pub fn whose(head: &[u8]) -> Option<Record> {
    read_head(head).map(|(r, ..)| r)
}

/// How many of a file's first bytes [`whose`] needs.
pub const WHOSE: usize = HEAD_MOST;

/// The record and the snapshot of a whole `file`.
///
/// # Errors
/// It is cut short, longer than it says, or its snapshot is another than was written ([`Unusable::Damaged`]).
pub fn read(file: &[u8]) -> Result<(Record, &[u8]), Unusable> {
    let (r, at, len, sum) = read_head(file).ok_or(Unusable::Damaged)?;
    let snapshot = file.get(at..).filter(|s| s.len() == len).ok_or(Unusable::Damaged)?;
    if sha256(snapshot) != sum {
        return Err(Unusable::Damaged);
    }
    Ok((r, snapshot))
}

/// The phone a file is asked for.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// Its folder's name.
    pub phone: &'a str,
    /// This ngfxe's version.
    pub version: &'a str,
    /// Its board's machine behaviour in this build.
    pub behaviour: u32,
    /// The options it is started with ([`options_of`]).
    pub options: [u8; 32],
    /// The moment was gone on from before, and nothing said since that the phone ran ([`TRIED`] is there).
    pub tried: bool,
}

/// Whether the phone `asked` goes on from the moment `r`, where its folder holds `held` of its memory now: the rule both
/// hosts keep (module docs).
///
/// # Errors
/// Why it does not.
pub fn usable(r: &Record, asked: &Asked<'_>, held: impl FnOnce() -> Option<[u8; 32]>) -> Result<(), Unusable> {
    if r.phone != asked.phone {
        return Err(Unusable::OtherPhone);
    }
    if r.version != asked.version || r.behaviour != asked.behaviour {
        return Err(Unusable::OtherMachine);
    }
    if asked.tried {
        return Err(Unusable::Tried);
    }
    if r.options != asked.options {
        return Err(Unusable::OtherOptions);
    }
    // the memory read last: it is the long look
    if held() != Some(r.held) {
        return Err(Unusable::SavedSince);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn die() -> Vec<u8> {
        (0..3 * BLOCK + 100).map(|i| (i % 251) as u8).collect()
    }

    fn record(held: &Held) -> Record {
        Record {
            phone: "AB-12-04.08-01234567".into(),
            version: "0.4.7".into(),
            behaviour: 7,
            options: [3; 32],
            held: held.digest(),
            left_unix: 1_790_000_000,
        }
    }

    const ASKED: Asked<'_> = Asked {
        phone: "AB-12-04.08-01234567",
        version: "0.4.7",
        behaviour: 7,
        options: [3; 32],
        tried: false,
    };

    #[test]
    fn what_a_folder_holds_is_known_by_every_byte_and_block_by_block() {
        let die = die();
        let was = Held::of(&die, Some(b"card"));
        // each block, the last short one too, and the card
        for at in [0, BLOCK - 1, BLOCK, 3 * BLOCK + 99] {
            let mut now = die.clone();
            now[at] ^= 1;
            let whole = Held::of(&now, Some(b"card"));
            assert_ne!(whole.digest(), was.digest(), "byte {at}");
            let mut laid = was.clone();
            laid.lay(&now, &[at / BLOCK], Some(b"card"));
            assert_eq!(laid.digest(), whole.digest(), "block by block as whole, byte {at}");
        }
        let mut card = was.clone();
        card.lay(&die, &[], Some(b"carD"));
        assert_ne!(card.digest(), was.digest(), "a contact on the SIM card alone");
        // no card, an empty one and a longer flash are three others
        let all = [
            was.digest(),
            card.digest(),
            Held::of(&die, None).digest(),
            Held::of(&die, Some(b"")).digest(),
            Held::of(&die[..3 * BLOCK], Some(b"card")).digest(),
            Held::of(&[], None).digest(),
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(a), "{i}");
        }
        // back as it was is what it was
        card.lay(&die, &[], Some(b"card"));
        assert_eq!(card, was);
    }

    #[test]
    fn a_file_reads_as_it_was_written_and_a_damaged_one_does_not() {
        let r = record(&Held::of(&die(), None));
        let snapshot = b"D4SN and so on\n\nwith an empty line in it".as_slice();
        let mut file = head(&r, snapshot);
        let at = file.len();
        file.extend_from_slice(snapshot);
        assert_eq!(read(&file), Ok((r.clone(), snapshot)));
        assert_eq!(whose(&file[..at]), Some(r.clone()), "from its head alone");
        // cut anywhere, longer, a byte of the snapshot or the digest changed
        for cut in [0, 1, MARK.len(), at - 1, at, file.len() - 1] {
            assert_eq!(read(&file[..cut]), Err(Unusable::Damaged), "cut at {cut}");
        }
        let longer: Vec<u8> = file.iter().copied().chain([0]).collect();
        assert_eq!(read(&longer), Err(Unusable::Damaged));
        for flip in [at, file.len() - 1, at - 3] {
            let mut bad = file.clone();
            bad[flip] ^= 1;
            assert_eq!(read(&bad), Err(Unusable::Damaged), "byte {flip}");
        }
        // a later form, and a file with a line twice
        let later = String::from_utf8_lossy(&file).replace(MARK, "ngfxe resume 2");
        assert_eq!(read(later.as_bytes()), Err(Unusable::Damaged));
        let twice = String::from_utf8_lossy(&file).replacen("behaviour = 7\n", "behaviour = 7\nbehaviour = 8\n", 1);
        assert_eq!(read(twice.as_bytes()), Err(Unusable::Damaged));
        assert_eq!(read(b""), Err(Unusable::Damaged));
    }

    /// The rule: anything that is not this phone, this machine and exactly this memory is power-on.
    #[test]
    fn a_moment_is_used_only_over_the_memory_it_was_taken_over() {
        let held = Held::of(&die(), Some(b"card"));
        let r = record(&held);
        let now = || Some(held.digest());
        assert_eq!(usable(&r, &ASKED, now), Ok(()));
        let mut saved = held.clone();
        saved.lay(&die(), &[], Some(b"a contact more"));
        assert_eq!(usable(&r, &ASKED, || Some(saved.digest())), Err(Unusable::SavedSince));
        assert_eq!(
            usable(&r, &ASKED, || None),
            Err(Unusable::SavedSince),
            "no memory there"
        );
        for (asked, why) in [
            (
                Asked {
                    phone: "CD-34-04.40-01234567",
                    ..ASKED
                },
                Unusable::OtherPhone,
            ),
            (Asked { behaviour: 8, ..ASKED }, Unusable::OtherMachine),
            (Asked { behaviour: 6, ..ASKED }, Unusable::OtherMachine),
            (
                Asked {
                    version: "0.4.8",
                    ..ASKED
                },
                Unusable::OtherMachine,
            ),
            (
                Asked {
                    options: [4; 32],
                    ..ASKED
                },
                Unusable::OtherOptions,
            ),
            (Asked { tried: true, ..ASKED }, Unusable::Tried),
        ] {
            assert_eq!(usable(&r, &asked, now), Err(why));
        }
    }

    /// What each start has of its own is no other choice of the person's; the rest is.
    #[test]
    fn options_are_the_same_wherever_the_phone_starts_from_and_whenever() {
        use ngfxe_emu_proto::common::HostPath;
        use ngfxe_emu_proto::options::{DspChoice, ImageSource, PhoneFolderRef};
        let mut a = SessionOptions::default();
        a.net.cell.on = true;
        let was = options_of(&a);
        a.media.image = Some(ImageSource::Flash(HostPath("phones/p/media/image.nor".into())));
        a.rtc.file = Some(HostPath("phones/p/rtc.txt".into()));
        a.keep = Some(PhoneFolderRef { folder: "p".into() });
        a.snapshots.restore = Some(HostPath("phones/p/resume/resume.d4r".into()));
        a.net.cell.time.clock = Some(1_790_000_000);
        a.net.cell.time.zone_q = 8;
        // the operator's settings, due at the phone's first start alone
        a.net.cell.settings = !a.net.cell.settings;
        assert_eq!(options_of(&a), was);
        let mut lle = a.clone();
        lle.machine.dsp = DspChoice::Lle;
        let mut name = a.clone();
        name.net.cell.name = "Another operator".into();
        let mut alone = a.clone();
        alone.net.cell.on = false;
        for other in [lle, name, alone] {
            assert_ne!(options_of(&other), was);
        }
    }

    #[test]
    fn a_person_is_told_only_where_there_was_a_moment() {
        assert_eq!(Unusable::None.words(), None);
        assert_eq!(Unusable::NotKept.words(), None);
        for u in [
            Unusable::Damaged,
            Unusable::OtherPhone,
            Unusable::OtherMachine,
            Unusable::OtherOptions,
            Unusable::SavedSince,
            Unusable::Tried,
            Unusable::NoStart,
            Unusable::Refused("why".into()),
        ] {
            let w = u.words().expect("said");
            assert!(w.starts_with("The phone started again") && w.contains("saved") && w.ends_with('.'));
            assert!(!u.reason().is_empty());
        }
    }
}
