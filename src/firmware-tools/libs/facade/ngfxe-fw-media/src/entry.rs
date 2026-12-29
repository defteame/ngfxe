// SPDX-License-Identifier: MPL-2.0

//! A file of a phone, as a list shows it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_media::{Kind, Sniffed};

/// A file's or a folder's id, stable as long as the phone does not write: in the FileManager the number the phone's own
/// file service gives it (`0x0001006C`), in a FAT volume where its directory entry is, the top bit set, and the one below it on
/// a memory card; on a Symbian OS phone's C: the drive's number of it, the top bit set, and on its Z: where it is in
/// the ROM's tree, the bit below set alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub u32);

/// What tells a volume's ids from the FileManager's.
const IN_VOLUME: u32 = 0x8000_0000;
/// What tells a memory card's from the phone's own volume's.
const ON_CARD: u32 = 0xC000_0000;

/// What tells the ids of a Series 60 phone's Z:, by the two highest bits.
const IN_ROM: u32 = 0x4000_0000;

/// A FAT directory entry's bytes.
pub(crate) const DIRECTORY_ENTRY: usize = 32;

impl EntryId {
    /// The id of the file whose directory entry is at `at` of its FAT volume.
    #[must_use]
    pub fn in_volume(at: usize) -> EntryId {
        // a volume is smaller than the 64 GiB its entries could be numbered in
        EntryId(IN_VOLUME | u32::try_from(at / DIRECTORY_ENTRY).unwrap_or(u32::MAX))
    }

    /// The id of the file whose directory entry is at `at` of a memory card's volume.
    #[must_use]
    pub fn on_card(at: usize) -> EntryId {
        EntryId(ON_CARD | u32::try_from(at / DIRECTORY_ENTRY).unwrap_or(u32::MAX))
    }

    /// The id of the file `number` of a Symbian OS phone's C: drive.
    #[must_use]
    pub(crate) fn in_drive(number: u32) -> EntryId {
        // a log's numbers have 16 bits, and a volume has no more entries than `in_volume` counts
        EntryId(IN_VOLUME | number)
    }

    /// The drive's number of the file, for one of a Symbian OS phone's C:.
    pub(crate) fn number(self) -> Option<u32> {
        self.is_in_volume().then_some(self.0 & !IN_VOLUME)
    }

    /// The id of the entry `at` of the tree of a Series 60 phone's ROM.
    #[must_use]
    pub(crate) fn in_rom(at: usize) -> EntryId {
        // a tree of so many entries is not walked
        EntryId(IN_ROM | u32::try_from(at).unwrap_or(!ON_CARD))
    }

    /// Which entry of the ROM's tree it is, for one of a Series 60 phone's Z:.
    pub(crate) fn in_tree(self) -> Option<usize> {
        (self.0 & ON_CARD == IN_ROM).then_some((self.0 & !ON_CARD) as usize)
    }

    /// Whether it is a memory card's.
    #[must_use]
    pub const fn is_on_card(self) -> bool {
        self.0 & ON_CARD == ON_CARD
    }

    /// Whether it is a volume's.
    #[must_use]
    pub const fn is_in_volume(self) -> bool {
        self.0 & IN_VOLUME != 0
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:X}", self.0)
    }
}

/// What keeps a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Store {
    /// The FileManager, in the permanent memory's records.
    FileManager,
    /// A FAT volume in a sector store (the 3220's Gallery).
    Fat,
    /// A memory card.
    Card,
    /// The C: drive of a Series 60 phone.
    Drive,
    /// The ROM drive of a Series 60 phone.
    Rom,
}

impl Store {
    /// Its name on the command lines.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Store::FileManager => "file-manager",
            Store::Fat => "fat",
            Store::Card => "card",
            Store::Drive => "drive",
            Store::Rom => "rom",
        }
    }
}

/// A time of the phone's clock, which knows no time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhoneTime {
    /// The year.
    pub year: u16,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day, 1 to 31.
    pub day: u8,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
}

/// The days from the year 0 to 1980, as Symbian OS counts them.
const TO_1980: u64 = 723_192;

impl PhoneTime {
    /// The time, when each field is within a calendar's bounds.
    #[must_use]
    pub fn new(year: u16, [month, day, hour, minute, second]: [u8; 5]) -> Option<PhoneTime> {
        let ok = (1980..=2099).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        ok.then_some(PhoneTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// The time `micros` microseconds after the year 0 began, as Symbian OS counts it: in the years [`PhoneTime::new`] takes.
    /// Its calendar has a leap day in every fourth year before 1600, twelve more than ours \[C:run: a 7610 and a 6600 that show
    /// 1 January 2004\].
    #[must_use]
    pub fn of_symbian(micros: u64) -> Option<PhoneTime> {
        let seconds = micros.checked_div(1_000_000)?;
        let (mut day, of_day) = (seconds.checked_div(86_400)?, seconds.checked_rem(86_400)?);
        day = day.checked_sub(TO_1980)?;
        let leap = |y: u16| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let mut year = 1980u16;
        while let Some(rest) = day.checked_sub(if leap(year) { 366 } else { 365 }) {
            day = rest;
            year = year.checked_add(1).filter(|y| *y <= 2099)?;
        }
        let february = if leap(year) { 29 } else { 28 };
        let mut month = 1u8;
        for len in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
            let Some(rest) = day.checked_sub(len) else { break };
            day = rest;
            month = month.saturating_add(1);
        }
        let small = |n: Option<u64>| u8::try_from(n?).ok();
        let (hour, of_hour) = (of_day.checked_div(3600), of_day.checked_rem(3600)?);
        let fields = [
            month,
            small(day.checked_add(1))?,
            small(hour)?,
            small(of_hour.checked_div(60))?,
            small(of_hour.checked_rem(60))?,
        ];
        PhoneTime::new(year, fields)
    }

    /// The microseconds after the year 0 at this time, as Symbian OS counts them: what [`PhoneTime::of_symbian`] takes.
    #[must_use]
    pub fn symbian(self) -> u64 {
        let leap = |y: u16| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let years = (1980..self.year).map(|y| if leap(y) { 366 } else { 365 });
        let february = if leap(self.year) { 29 } else { 28 };
        let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let before = usize::from(self.month.saturating_sub(1));
        let days: u64 = years.chain(months.into_iter().take(before)).sum();
        let days = days
            .saturating_add(TO_1980)
            .saturating_add(u64::from(self.day).saturating_sub(1));
        let of_day = [(self.hour, 3600), (self.minute, 60), (self.second, 1)];
        let seconds = of_day.map(|(n, each)| u64::from(n).saturating_mul(each));
        let seconds = days.saturating_mul(86_400).saturating_add(seconds.into_iter().sum());
        seconds.saturating_mul(1_000_000)
    }
}

impl fmt::Display for PhoneTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let PhoneTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self;
        write!(f, "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }
}

/// A file's attributes as its store keeps them: facts for a person to read, never a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Attrs {
    /// The FileManager's four bytes \[C:run\]: the first 1 on a forward-locked file, the second 1 on what the phone made
    /// for itself, the fourth 1 on what its own menus hide.
    FileManager([u8; 4]),
    /// A FAT directory entry's byte: `0x02` hidden, `0x04` system, and the phone's own `0x40`, forward-locked
    /// \[C:run\].
    Fat(u8),
    /// A Symbian OS file's lowest byte, whose bits are FAT's: `0x01` read-only, `0x02` hidden, `0x04` system.
    Symbian(u8),
}

impl Attrs {
    /// Whether the phone keeps the file from being sent on.
    #[must_use]
    pub const fn forward_locked(self) -> bool {
        match self {
            Attrs::FileManager([lock, ..]) => lock == 1,
            Attrs::Fat(b) => b & 0x40 != 0,
            Attrs::Symbian(_) => false,
        }
    }

    /// Whether the phone's menus hide it.
    #[must_use]
    pub const fn hidden(self) -> bool {
        match self {
            Attrs::FileManager([.., hidden]) => hidden == 1,
            Attrs::Fat(b) | Attrs::Symbian(b) => b & 0x02 != 0,
        }
    }

    /// Whether the phone made it for itself.
    #[must_use]
    pub const fn system(self) -> bool {
        match self {
            Attrs::FileManager([_, system, ..]) => system == 1,
            Attrs::Fat(b) | Attrs::Symbian(b) => b & 0x04 != 0,
        }
    }
}

impl fmt::Display for Attrs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Attrs::FileManager([a, b, c, d]) => write!(f, "{a:02X} {b:02X} {c:02X} {d:02X}"),
            Attrs::Fat(b) | Attrs::Symbian(b) => write!(f, "{b:02X}"),
        }
    }
}

/// A fact about a file beside its name, size and time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    /// The phone came with it ([`crate::Media::mark`]).
    Prebuilt,
    /// The phone keeps it from being sent on.
    ForwardLocked,
    /// The phone is writing it: for a caller that follows a running phone.
    BeingWritten,
    /// It stops before its end: its size is not the one recorded, or its format goes on.
    CutShort,
    /// Two live copies of one of its records: the image was taken while the phone moved it.
    TwoCopies,
    /// Its bytes are not in the image.
    NoData,
    /// The phone deleted it.
    Deleted,
    /// An earlier copy of a file, left in flash.
    OlderCopy,
}

impl Mark {
    /// Every mark.
    pub const ALL: [Mark; 8] = [
        Mark::Prebuilt,
        Mark::ForwardLocked,
        Mark::BeingWritten,
        Mark::CutShort,
        Mark::TwoCopies,
        Mark::NoData,
        Mark::Deleted,
        Mark::OlderCopy,
    ];

    /// Its name in the protocols and the command lines.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Mark::Prebuilt => "prebuilt",
            Mark::ForwardLocked => "forward-locked",
            Mark::BeingWritten => "being-written",
            Mark::CutShort => "cut-short",
            Mark::TwoCopies => "two-copies",
            Mark::NoData => "no-data",
            Mark::Deleted => "deleted",
            Mark::OlderCopy => "older-copy",
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A file's marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Marks(u8);

impl Marks {
    /// Whether `mark` is among them.
    #[must_use]
    pub const fn has(self, mark: Mark) -> bool {
        self.0 & mark.bit() != 0
    }

    /// Adds `mark`.
    pub const fn add(&mut self, mark: Mark) {
        self.0 |= mark.bit();
    }

    /// Takes `mark` off.
    pub const fn remove(&mut self, mark: Mark) {
        self.0 &= !mark.bit();
    }

    /// Marks a file the phone came with: the factory wrote it whole, whatever its format's end says.
    pub(crate) const fn came_with_the_phone(&mut self) {
        self.remove(Mark::CutShort);
        self.add(Mark::Prebuilt);
    }

    /// The marks, in [`Mark::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Mark> {
        Mark::ALL.into_iter().filter(move |m| self.has(*m))
    }
}

/// A live file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its id.
    pub id: EntryId,
    /// What keeps it.
    pub store: Store,
    /// The names of the folders it is in, from the top, as the phone has them.
    pub folder: Vec<String>,
    /// Its name as the phone has it: shown through `ngfxe_media::names::display_name`.
    pub name: String,
    /// Its size: its data's length.
    pub size: u64,
    /// The size the phone recorded (a camera's photo has none).
    pub recorded_size: Option<u32>,
    /// Its time.
    pub time: Option<PhoneTime>,
    /// What it is, from its bytes.
    pub kind: Sniffed,
    /// The type id its store gives it: a hint only.
    pub store_type: Option<u32>,
    /// Its attributes.
    pub attrs: Attrs,
    /// Its marks.
    pub marks: Marks,
    /// The checksum of its bytes, as the phone's own file service computes it.
    pub crc16: u16,
}

impl Entry {
    /// Its path, `/`-separated, as the phone has it (`/Gallery/Images/Image001.jpg`).
    #[must_use]
    pub fn path(&self) -> String {
        path(&self.folder, &self.name)
    }

    /// The kind it is saved by (`ngfxe_media::names::host_file_name`): a JAR from outside the phone's Java folders is an
    /// archive, so what a person saves is never one a computer runs by accident.
    #[must_use]
    pub fn saved_as(&self) -> Kind {
        let is = |f: &String, names: &[&str]| names.iter().any(|j| f.eq_ignore_ascii_case(j));
        let java = match self.folder.as_slice() {
            // where a Series 60 phone installs them
            [top, apps, ..] if self.store == Store::Drive && is(top, &["System"]) => is(apps, &["MIDlets"]),
            [top, ..] => is(top, &["java", "predefjava"]),
            [] => false,
        };
        match self.kind.kind {
            Kind::Jar if !java => Kind::Zip,
            k => k,
        }
    }

    /// What a log line calls it: its id, the top folder where that is one of the phone's own, and its kind; never its
    /// name, which is the person's (a message's holds its sender's number).
    #[must_use]
    pub fn log_label(&self) -> String {
        /// The folders at the top of the phones' stores.
        const TOPS: [&str; 17] = [
            "Gallery",
            "java",
            "Messages",
            "Hidden",
            "HTTP",
            "Nokia",
            "System",
            "predefcalendar",
            "predeffiledownload",
            "predefgallery",
            "predefhiddenfolder",
            "predefinfofolder",
            "predefmessages",
            "predefomadm",
            "predefsyncml",
            "predeftemp",
            "serviceapplication",
        ];
        let top = TOPS
            .into_iter()
            .find(|t| self.folder.first().is_some_and(|f| f.eq_ignore_ascii_case(t)));
        let kind = self.kind.kind.words();
        match top {
            Some(top) => format!("object {}, {top}, {kind}", self.id),
            None => format!("object {}, {kind}", self.id),
        }
    }
}

/// A live folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Its id.
    pub id: EntryId,
    /// What keeps it.
    pub store: Store,
    /// The names of the folders it is in, from the top.
    pub folder: Vec<String>,
    /// Its name; empty for a store's own root.
    pub name: String,
    /// Its time.
    pub time: Option<PhoneTime>,
    /// Its attributes.
    pub attrs: Attrs,
}

impl Folder {
    /// Its path, `/`-separated.
    #[must_use]
    pub fn path(&self) -> String {
        path(&self.folder, &self.name)
    }
}

/// `/` and the names, `/` between them.
pub(crate) fn path(folder: &[String], name: &str) -> String {
    let mut out = String::new();
    for f in folder {
        out.push('/');
        out.push_str(f);
    }
    out.push('/');
    out.push_str(name);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn marks_are_a_set() {
        let mut m = Marks::default();
        m.add(Mark::CutShort);
        m.add(Mark::Prebuilt);
        m.add(Mark::CutShort);
        assert_eq!(m.iter().map(Mark::name).collect::<Vec<_>>(), ["prebuilt", "cut-short"]);
        m.remove(Mark::CutShort);
        assert!(!m.has(Mark::CutShort) && m.has(Mark::Prebuilt));
    }

    #[test]
    fn a_time_is_a_calendar_s() {
        let t = PhoneTime::new(2004, [12, 7, 10, 42, 31]).unwrap();
        assert_eq!(t.to_string(), "2004-12-07 10:42:31");
        assert_eq!(PhoneTime::new(2004, [13, 7, 10, 42, 31]), None);
        assert_eq!(PhoneTime::new(0xFFFF, [1, 1, 0, 0, 0]), None);
        assert_eq!(PhoneTime::new(0, [0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn a_symbian_time_counts_from_the_year_0() {
        let at = |micros| PhoneTime::of_symbian(micros).map(|t| t.to_string());
        let day = 86_400_000_000;
        // 9:00:28.3125 on the day a 7610 shows as Thursday, 1 January 2004
        assert_eq!(at(63_241_203_628_312_500).unwrap(), "2004-01-01 09:00:28");
        let of_1980 = 723_192 * day;
        assert_eq!(at(of_1980).unwrap(), "1980-01-01 00:00:00");
        assert_eq!(at(of_1980 - 1), None);
        assert_eq!(at(of_1980 + 59 * day).unwrap(), "1980-02-29 00:00:00");
        assert_eq!(at(of_1980 + 366 * day - 1).unwrap(), "1980-12-31 23:59:59");
        assert_eq!(at(of_1980 + 43_830 * day - 1).unwrap(), "2099-12-31 23:59:59");
        assert_eq!(at(of_1980 + 43_830 * day), None);
        assert_eq!((at(0), at(u64::MAX)), (None, None));
        // and back: every day of ours, at a time of its own
        for n in 0..43_830 {
            let micros = of_1980 + n * day + n * 86_399 / 43_829 * 1_000_000;
            assert_eq!(PhoneTime::of_symbian(micros).unwrap().symbian(), micros, "{n}");
        }
    }

    #[test]
    fn attributes_say_what_the_phone_does() {
        let a = Attrs::FileManager([1, 0, 1, 0]);
        assert!(a.forward_locked() && !a.hidden() && !a.system());
        assert_eq!(a.to_string(), "01 00 01 00");
        let hidden = Attrs::FileManager([0, 1, 0, 1]);
        assert!(hidden.hidden() && hidden.system() && !hidden.forward_locked());
        assert!(Attrs::Fat(0x46).forward_locked() && Attrs::Fat(0x46).hidden() && Attrs::Fat(0x46).system());
        assert!(!Attrs::Fat(0x20).forward_locked());
    }
}
