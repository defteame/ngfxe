// SPDX-License-Identifier: MPL-2.0

//! A phone's personal data as records: what its contacts, text messages, calendar, to-do list, notes and call lists hold,
//! whichever phone and by whichever way they were read, and the open formats they are exported in.
//!
//! - [`vcard`]: contacts as vCard 3.0, and read from it and from 2.1, whose lines are [`versit`]'s;
//! - [`ical`]: the calendar and the to-do list as iCalendar 2.0; [`vcal`]: both read from it and from vCalendar 1.0;
//! - [`single`]: a file's contacts and entries apart, each as a phone takes it;
//! - [`csv`]: each list as a table; [`html`]: the messages as a page to read;
//! - [`package`]: all of them as the files *Export all content* holds.
//!
//! The text in these records comes from strangers: a message's sender chooses its words, and a caller its number. Each
//! writer escapes what its format gives a meaning to, and none writes a character of control.
//!
//! The phones have no time zone: a [`When`] is the phone's own clock, and the calendar is exported in floating time.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub mod csv;
pub mod html;
pub mod ical;
mod package;
pub mod single;
pub mod vcal;
pub mod vcard;
pub mod versit;

pub use package::{ExportFile, notes, package};

/// A date and time on the phone's own clock, which has no zone. Written as `2026-12-07T10:30:00`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(as = "String"))]
pub struct When {
    /// The year.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 59.
    pub second: u8,
}

impl When {
    /// The date and time, or `None` for one no calendar has (a phone whose clock was never set writes some).
    #[must_use]
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<When> {
        let ok = (1970..=9999).contains(&year)
            && (1..=days_in(year, month)).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        ok.then_some(When {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// The day after, at the same time of day.
    #[must_use]
    pub fn next_day(self) -> When {
        let mut w = self;
        if w.day < days_in(w.year, w.month) {
            w.day = w.day.saturating_add(1);
        } else if w.month < 12 {
            (w.day, w.month) = (1, w.month.saturating_add(1));
        } else {
            (w.day, w.month, w.year) = (1, 1, w.year.saturating_add(1));
        }
        w
    }

    /// `2026-12-07 10:30:00`, as a person or a spreadsheet reads it.
    #[must_use]
    pub fn spaced(self) -> String {
        format!("{self}").replace('T', " ")
    }

    /// The date and time from its own text ([`fmt::Display`]).
    #[must_use]
    pub fn parse(s: &str) -> Option<When> {
        let (date, time) = s.split_once('T')?;
        let mut d = date.splitn(3, '-');
        let mut t = time.splitn(3, ':');
        let w = When::new(
            d.next()?.parse().ok()?,
            d.next()?.parse().ok()?,
            d.next()?.parse().ok()?,
            t.next()?.parse().ok()?,
            t.next()?.parse().ok()?,
            t.next()?.parse().ok()?,
        )?;
        (format!("{w}") == s).then_some(w)
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for When {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for When {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<When, D::Error> {
        let s = <alloc::borrow::Cow<'de, str>>::deserialize(d)?;
        When::parse(&s).ok_or_else(|| serde::de::Error::custom("not a date and time"))
    }
}

/// Bytes as Base64 in the records' JSON.
#[cfg(feature = "serde")]
mod in_base64 {
    use alloc::string::String;
    use alloc::vec::Vec;

    pub(super) fn serialize<S: serde::Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&ngfxe_bytes::base64::base64(bytes))
    }

    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(d)?;
        ngfxe_bytes::base64::unbase64(&text).ok_or_else(|| serde::de::Error::custom("not Base64"))
    }
}

/// How many days `month` of `year` has; 0 for no month.
fn days_in(year: u16, month: u8) -> u8 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Why a read of a phone lacks what its SIM card keeps.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum NoSim {
    /// There is no card in the phone.
    Out,
    /// The phone asks for its PIN.
    Pin,
    /// The phone gives it to no computer.
    NotGiven,
    /// The phone could not read it.
    Unread,
}

/// Where a contact or a message is kept.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Keeper {
    /// The phone's own memory.
    #[default]
    Phone,
    /// The SIM card.
    Sim,
}

impl Keeper {
    /// Its name for a person.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Keeper::Phone => "Phone",
            Keeper::Sim => "SIM card",
        }
    }
}

/// What a contact's number is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ContactNumberKind"))]
pub enum NumberKind {
    /// A number of no said kind.
    #[default]
    General,
    /// A mobile phone's.
    Mobile,
    /// At home.
    Home,
    /// At work.
    Work,
    /// A fax machine's.
    Fax,
}

impl NumberKind {
    /// Every kind, in the order a table has them.
    pub const ALL: [NumberKind; 5] = [
        NumberKind::General,
        NumberKind::Mobile,
        NumberKind::Home,
        NumberKind::Work,
        NumberKind::Fax,
    ];
}

/// One of a contact's numbers.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ContactNumber"))]
pub struct Number {
    /// What it is.
    pub kind: NumberKind,
    /// As the phone keeps it.
    pub number: String,
}

/// A contact.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Contact {
    /// Where it is kept.
    pub keeper: Keeper,
    /// Its place there.
    pub location: u16,
    /// The name; may be empty.
    pub name: String,
    /// The numbers, the phone's default one first.
    pub numbers: Vec<Number>,
    /// E-mail addresses.
    pub emails: Vec<String>,
    /// Postal addresses, each as one text.
    pub addresses: Vec<String>,
    /// Web addresses.
    pub urls: Vec<String>,
    /// Chat and push-to-talk addresses.
    pub chats: Vec<String>,
    /// Notes.
    pub notes: Vec<String>,
    /// The caller group's name; empty with none.
    pub group: String,
    /// The picture shown when they call, as the phone's file holds it (Base64 in JSON); empty with none.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty", with = "in_base64")
    )]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub picture: Vec<u8>,
}

/// What a text message is to the phone.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum MessageKind {
    /// It came to the phone.
    #[default]
    Received,
    /// The phone sent it.
    Sent,
    /// Written on the phone and not sent.
    Draft,
    /// A report that a sent one arrived.
    Report,
}

impl MessageKind {
    /// Its name for a person.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            MessageKind::Received => "Received",
            MessageKind::Sent => "Sent",
            MessageKind::Draft => "Not sent",
            MessageKind::Report => "Delivery report",
        }
    }
}

/// A text's place in a longer one sent in parts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "MessagePart"))]
pub struct Part {
    /// The number the parts share.
    pub reference: u16,
    /// Which part, from 1.
    pub number: u8,
    /// How many there are.
    pub of: u8,
}

/// A picture of two colours in a message (a picture message's): rows of bits from the top, each row's first bit the
/// highest, a set bit dark.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "MessagePicture"))]
pub struct Bitmap {
    /// Pixels across.
    pub width: u8,
    /// Pixels down.
    pub height: u8,
    /// The rows, each of whole bytes (Base64 in JSON).
    #[cfg_attr(feature = "serde", serde(with = "in_base64"))]
    #[cfg_attr(feature = "ts", ts(as = "String"))]
    pub rows: Vec<u8>,
}

/// A text message.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TextMessage {
    /// Where it is kept.
    pub keeper: Keeper,
    /// The phone's folder, by the phone's own name.
    pub folder: String,
    /// Its place there.
    pub location: u16,
    /// What it is.
    pub kind: MessageKind,
    /// Received and not opened on the phone yet.
    pub unread: bool,
    /// When the network took it, or when the phone saved it; none for one that came with the phone.
    pub time: Option<When>,
    /// Who it is from, or to; empty for a draft without one.
    pub number: String,
    /// The text; empty for one that holds data.
    pub text: String,
    /// It holds data, not text: a tone, a logo or a card sent as a message.
    pub data: bool,
    /// Its picture, in a picture message.
    pub picture: Option<Bitmap>,
    /// Its place in a longer text; none in a whole one.
    pub part: Option<Part>,
    /// It is in the phone's folder of templates, whatever that is called in the phone's language: a text or a picture to
    /// begin a message with, and no message itself.
    pub template: bool,
    /// It came with the phone (a template nobody changed).
    pub prebuilt: bool,
}

/// What a calendar entry is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CalendarEventKind"))]
pub enum EventKind {
    /// A meeting: a time and a place.
    Meeting,
    /// Somebody to call.
    Call,
    /// A birthday, every year.
    Birthday,
    /// Another day kept every year.
    Anniversary,
    /// A note for a day or several.
    #[default]
    Memo,
    /// Something to be reminded of.
    Reminder,
}

impl EventKind {
    /// Its name for a person.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            EventKind::Meeting => "Meeting",
            EventKind::Call => "Call",
            EventKind::Birthday => "Birthday",
            EventKind::Anniversary => "Anniversary",
            EventKind::Memo => "Memo",
            EventKind::Reminder => "Reminder",
        }
    }

    /// Whether it is for whole days, its hours meaning nothing.
    #[must_use]
    pub const fn whole_days(self) -> bool {
        matches!(self, EventKind::Birthday | EventKind::Anniversary | EventKind::Memo)
    }
}

/// How often an entry comes again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CalendarRepeat"))]
pub enum Repeat {
    /// Every so many hours (the phones' menus offer days and weeks).
    Hours(u16),
    /// On the same day each month.
    Monthly,
    /// On the same day each year.
    Yearly,
}

/// A calendar entry.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CalendarEvent"))]
pub struct Event {
    /// Its number in the phone.
    pub location: u32,
    /// What it is.
    pub kind: EventKind,
    /// What it says.
    pub text: String,
    /// Where, for a meeting; the number, for a call.
    pub detail: String,
    /// When it begins.
    pub start: Option<When>,
    /// When it ends.
    pub end: Option<When>,
    /// How many minutes before it the phone calls, fewer than none for after it began, as at eight in the morning of a whole
    /// day; none without an alarm.
    pub alarm: Option<i32>,
    /// How often it comes again.
    pub repeat: Option<Repeat>,
    /// How many times it comes again; 0 without an end, or where the phone says it by a day.
    pub times: u16,
    /// The last day it may come again.
    pub until: Option<When>,
    /// The days it would come and was taken from, each at its beginning.
    pub without: Vec<When>,
    /// The year of birth.
    pub born: Option<u16>,
}

/// How much a to-do matters.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "TodoPriority"))]
pub enum Priority {
    /// High.
    High,
    /// Medium.
    #[default]
    Medium,
    /// Low.
    Low,
}

/// A to-do.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CalendarTodo"))]
pub struct Todo {
    /// Its number in the phone.
    pub location: u32,
    /// What is to be done.
    pub text: String,
    /// When it is due.
    pub due: Option<When>,
    /// How much it matters.
    pub priority: Priority,
    /// Done.
    pub done: bool,
    /// How many minutes before it is due the phone calls; none without an alarm.
    pub alarm: Option<u32>,
}

/// A note.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CalendarNote"))]
pub struct Note {
    /// Its number in the phone.
    pub location: u32,
    /// What it says.
    pub text: String,
}

/// Which list a call is in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CallList {
    /// Nobody answered it.
    Missed,
    /// Answered.
    Received,
    /// Made on the phone.
    Dialled,
}

impl CallList {
    /// Its name for a person.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            CallList::Missed => "Missed",
            CallList::Received => "Received",
            CallList::Dialled => "Dialled",
        }
    }
}

/// A call in one of the phone's lists, the newest first in each. The lists do not say how long a call was.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Call {
    /// Its list.
    pub list: CallList,
    /// Its place there, from 1.
    pub location: u16,
    /// The number; empty for one that was withheld.
    pub number: String,
    /// The name the phone shows for it; may be empty.
    pub name: String,
    /// When; none from before the phone's clock was set.
    pub time: Option<When>,
}

/// What was read of a phone's personal data. A part that was not asked for is `None`; one that was and holds nothing is
/// empty.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Personal {
    /// The contacts, the phone's and the SIM card's.
    pub contacts: Option<Vec<Contact>>,
    /// The text messages, by folder.
    pub messages: Option<Vec<TextMessage>>,
    /// The calendar, the to-do list and the notes.
    pub calendar: Option<Calendar>,
    /// The calls, by list.
    pub calls: Option<Vec<Call>>,
}

/// The calendar, the to-do list and the notes, which the phone keeps as one.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Calendar {
    /// The calendar's entries.
    pub events: Vec<Event>,
    /// The to-do list.
    pub todos: Vec<Todo>,
    /// The notes; a phone without any has none.
    pub notes: Vec<Note>,
}

impl Personal {
    /// Takes what `other` holds over what this one has.
    pub fn take(&mut self, other: Personal) {
        let Personal {
            contacts,
            messages,
            calendar,
            calls,
        } = other;
        self.contacts = contacts.or(self.contacts.take());
        self.messages = messages.or(self.messages.take());
        self.calendar = calendar.or(self.calendar.take());
        self.calls = calls.or(self.calls.take());
    }
}

/// A number as two spellings of it compare: its digits, without what an international one starts with. Numbers of seven
/// digits or more are the same when the shorter one ends the longer.
fn digits(number: &str) -> String {
    let d: String = number.chars().filter(char::is_ascii_digit).collect();
    let bare = d.trim_start_matches('0');
    if bare.is_empty() { d } else { bare.to_owned() }
}

/// Whether two numbers are one person's: the same digits, or, from seven digits on, the one written without its country
/// or area.
fn same_number(a: &str, b: &str) -> bool {
    a == b || a.len().min(b.len()) >= 7 && (a.ends_with(b) || b.ends_with(a))
}

/// The contacts' names by number, for lists that hold numbers alone.
#[derive(Clone, Debug, Default)]
pub struct Names {
    known: Vec<(String, String)>,
}

impl Names {
    /// The names in `contacts`.
    #[must_use]
    pub fn of(contacts: &[Contact]) -> Names {
        let mut known = Vec::new();
        for c in contacts.iter().filter(|c| !c.name.is_empty()) {
            for n in &c.numbers {
                let d = digits(&n.number);
                if !d.is_empty() {
                    known.push((d, c.name.clone()));
                }
            }
        }
        Names { known }
    }

    /// The name for `number`; empty where no contact has it. A number written whole is taken before one that only ends
    /// like it.
    #[must_use]
    pub fn name(&self, number: &str) -> &str {
        let d = digits(number);
        if d.is_empty() {
            return "";
        }
        let exact = self.known.iter().find(|(k, _)| *k == d);
        exact
            .or_else(|| self.known.iter().find(|(k, _)| same_number(k, &d)))
            .map_or("", |(_, n)| n.as_str())
    }
}

/// `messages` with the parts of each longer text put together, in the first part's place: a text sent in three messages
/// is one here. A part the phone does not hold is marked with `[…]`.
#[must_use]
pub fn joined(messages: &[TextMessage]) -> Vec<TextMessage> {
    let key = |m: &TextMessage, p: Part| (m.keeper, m.folder.clone(), m.kind, m.number.clone(), p.reference, p.of);
    let mut parts: BTreeMap<_, BTreeMap<u8, &TextMessage>> = BTreeMap::new();
    for m in messages {
        if let Some(p) = whole_part(m) {
            parts.entry(key(m, p)).or_default().entry(p.number).or_insert(m);
        }
    }
    let mut out = Vec::new();
    for m in messages {
        let Some(p) = whole_part(m) else {
            out.push(m.clone());
            continue;
        };
        let Some(all) = parts.remove(&key(m, p)) else { continue };
        let mut whole = m.clone();
        whole.text = (1..=p.of)
            .map(|n| all.get(&n).map_or("[…]", |m| m.text.as_str()))
            .collect();
        whole.unread = all.values().any(|m| m.unread);
        whole.time = all.values().filter_map(|m| m.time).min();
        whole.part = None;
        out.push(whole);
    }
    out
}

/// The part `m` is of a longer text, where its numbers make one.
fn whole_part(m: &TextMessage) -> Option<Part> {
    m.part.filter(|p| !m.data && p.of > 1 && (1..=p.of).contains(&p.number))
}

/// `text` without the characters of control a format would take for its own, its line ends as `\n`.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            '\u{2028}' | '\u{2029}' => out.push('\n'),
            c if c.is_control() || matches!(c, '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

/// `line` and its end, folded as vCard and iCalendar ask: no line longer than 75 octets, a longer one carried on after a
/// line break and a space, never inside a character.
fn fold(out: &mut String, line: &str) {
    const MAX: usize = 75;
    let mut used = 0usize;
    for c in line.chars() {
        let n = c.len_utf8();
        if used.saturating_add(n) > MAX {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used = used.saturating_add(n);
    }
    out.push_str("\r\n");
}

/// A text value of a vCard or an iCalendar property: its backslashes, semicolons and commas escaped, its line ends as
/// `\n`, no character of control.
fn value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in plain(text).trim_end().chars() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
