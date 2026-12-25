// SPDX-License-Identifier: MPL-2.0

//! A phone's contacts with its contact service, behind port 3002 (`CONTPRO`, Series 60 1.x) \[C:fw: the 6600's
//! 5.53.0\].
//!
//! **The port.** Every message is its length in four octets and its body. The first one names the database, in UTF-16;
//! from the second on the body is a command and what goes with it. An answer begins with the phone's error number
//! (Symbian's, negative, 0 for none), which its length counts.
//!
//! | Command | With | The answer |
//! |---|---|---|
//! | 0 | how many minutes back, 0x7FFFFFFF for ever | what changed since: forty cards at a time, a length and zlib |
//! | 1 | a card | the card as the phone now holds it |
//! | 3 | a card with the contact's `UID` alone | nothing |
//! | 7 | nothing | a card for each contact, with its `UID` alone |
//!
//! A card whose `UID` the phone knows changes that contact, any other makes a new one. A change leaves what the card
//! does not name, a field told empty goes, and a card with the `UID` alone deletes the contact, as command 3 does
//! \[C:run\]. The phone's own `UID` ends in the contact's number in its database, which is its place ([`place`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use ngfxe_bytes::endian::le_u32;
use ngfxe_media::personal::vcard::{self, Card};
use ngfxe_media::personal::versit::Property;
use serde::Serialize;

use super::{Options, Session, Socket, visit};
use crate::error::Error;
use crate::io::Line;

/// The service's name in a phone's details, and its port where they do not say it.
const PORT: (&str, u16) = ("CONTPRO", 3002);
/// The phone's own contacts.
const DATABASE: &str = "C:\\System\\Data\\Contacts.cdb";
/// All of them, instead of a number of minutes.
const EVER: u32 = 0x7FFF_FFFF;
/// The most octets of an answer, and of forty contacts unpacked \[S\]: a contact's picture is a few kilobytes.
const ANSWER_MAX: usize = 16 << 20;
const CHUNK_MAX: usize = 4 << 20;
/// How long the phone may say nothing while it packs its contacts, which it does before its answer begins \[S\].
const PACKING: Duration = Duration::from_secs(300);

/// The service's commands.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Command {
    Changed = 0,
    Put = 1,
    Delete = 3,
    Identities = 7,
}

/// Work on a phone's contacts, in one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContactStep {
    /// Reads every contact of the phone's own memory.
    List,
    /// Adds the contact of a card, whatever its `UID`.
    Add {
        /// The card, vCard 2.1 or 3.0.
        card: Vec<u8>,
    },
    /// Changes the contact at a place to what a card says.
    Change {
        /// Its [`Contact::location`](ngfxe_media::personal::Contact::location).
        location: u16,
        /// The card, vCard 2.1 or 3.0; its `UID` does not matter.
        card: Vec<u8>,
    },
    /// Deletes the contact at a place.
    Delete {
        /// Its [`Contact::location`](ngfxe_media::personal::Contact::location).
        location: u16,
    },
}

/// What came of a [`ContactStep`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum ContactAnswer {
    /// The contacts read; or the one added or changed, as the phone now holds it.
    Contacts(Vec<Card>),
    /// It is deleted.
    Done,
    /// There is no contact at that place.
    NotFound,
    /// The phone's memory is full.
    Full,
    /// The phone did not do it.
    Refused {
        /// Its error number, as [`FileAnswer::Refused`](crate::files::FileAnswer::Refused) has it.
        code: u32,
    },
}

/// The place in the phone a contact's `UID` says: the number behind its last hyphen.
#[must_use]
pub fn place(uid: &str) -> Option<u16> {
    uid.rsplit_once('-')?.1.parse().ok()
}

/// What `card` says of its contact, without a `UID`; `None` where it is no card.
fn fields(card: &[u8]) -> Option<Vec<Property>> {
    let mut lines = vcard::older(card);
    let end = lines.iter().position(|p| p.name == "END")?;
    if lines[0].name != "BEGIN" {
        return None;
    }
    lines.truncate(end);
    lines.retain(|p| !matches!(p.name.as_str(), "BEGIN" | "VERSION" | "UID" | "REV"));
    // of two fields of one kind the phone keeps the last alone, but where they are numbered as it numbers them itself
    let kinds: Vec<_> = lines.iter().map(kind).collect();
    for (k, p) in lines.iter_mut().enumerate() {
        let same = |some: &[_]| some.iter().filter(|o| **o == kinds[k]).count();
        if same(&kinds) > 1 {
            p.params.push(format!("{}", same(&kinds[..=k])));
        }
    }
    Some(lines)
}

/// What tells a field from the others in the phone: its name, and the parameters that say what it is for.
fn kind(p: &Property) -> (String, Vec<String>) {
    let more = |t: &&String| !t.contains('=') && !matches!(t.as_str(), "PREF" | "VOICE" | "INTERNET");
    let mut of: Vec<String> = p.params.iter().map(|t| t.to_ascii_uppercase()).collect();
    of.retain(|t| more(&t));
    of.sort_unstable();
    (p.name.clone(), of)
}

/// A card of the contact `uid`, or of a new one, that says `fields`.
fn card(uid: Option<&str>, fields: &[Property]) -> Vec<u8> {
    let mut out = String::from("BEGIN:VCARD\r\nVERSION:2.1\r\n");
    if let Some(uid) = uid {
        out.push_str(&format!("UID:{uid}\r\n"));
    }
    for p in fields {
        p.put(&mut out);
    }
    out.push_str("END:VCARD\r\n");
    out.into_bytes()
}

/// Why a step did not come to its end: the phone's error number, or the line's.
enum Stop {
    Number(i32),
    Line(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Stop {
        Stop::Line(e)
    }
}

/// `steps` one after the other with the contact service of the phone logged in at `s`. Returns an answer for each; a
/// refusal is one, and the steps behind it are still done.
///
/// # Errors
/// The line's, and a phone without the service: the steps behind are not done.
pub async fn run<L: Line>(s: &mut Session<L>, steps: &[ContactStep]) -> Result<Vec<ContactAnswer>, Error> {
    let mut c = Contacts::open(s).await?;
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        out.push(match c.step(step).await {
            Ok(a) => a,
            // Symbian's KErrNotFound and KErrDiskFull
            Err(Stop::Number(-1)) => ContactAnswer::NotFound,
            Err(Stop::Number(-26)) => ContactAnswer::Full,
            Err(Stop::Number(e)) => ContactAnswer::Refused {
                code: e.cast_unsigned(),
            },
            Err(Stop::Line(e)) => return Err(e),
        });
        c.s.io().counted(k as u64 + 1, steps.len() as u64);
    }
    c.s.end(c.socket);
    Ok(out)
}

/// `steps` in a session of their own with the phone that calls on `line`, as [`super::files::on`].
///
/// # Errors
/// As [`Session::login`]'s and [`run`]'s.
pub async fn on<L: Line>(
    line: L,
    seed: u32,
    steps: &[ContactStep],
    timeout: Duration,
) -> Result<Vec<ContactAnswer>, Error> {
    visit(line, Options { log: None, seed }, timeout, async |s| {
        run(s, steps).await
    })
    .await
}

fn odd() -> Error {
    Error::Protocol(String::from("the phone's contact service answered something else"))
}

fn no_card() -> Error {
    Error::Protocol(String::from("the contact is no vCard, or one that says nothing"))
}

/// The contact service, open.
struct Contacts<'a, L> {
    s: &'a mut Session<L>,
    socket: Socket,
}

impl<'a, L: Line> Contacts<'a, L> {
    async fn open(s: &'a mut Session<L>) -> Result<Contacts<'a, L>, Error> {
        let socket = s.connect(s.port(PORT)).await?;
        let mut c = Contacts { s, socket };
        let name: Vec<u8> = DATABASE.encode_utf16().flat_map(u16::to_le_bytes).collect();
        match c.exchange(&name).await {
            Ok(_) => Ok(c),
            Err(Stop::Line(e)) => Err(e),
            Err(Stop::Number(e)) => Err(Error::Protocol(format!(
                "the phone did not open its contacts: its error number is {e}"
            ))),
        }
    }

    /// One message, and what the phone answered behind its error number.
    async fn exchange(&mut self, body: &[u8]) -> Result<Vec<u8>, Stop> {
        self.s.write(self.socket, &(body.len() as u32).to_le_bytes())?;
        self.s.write(self.socket, body)?;
        let patience = core::mem::replace(&mut self.s.patience, PACKING);
        let len = self.s.read(self.socket, 4).await;
        self.s.patience = patience;
        let len = le_u32(&len?, 0).ok_or_else(odd)? as usize;
        if !(4..=ANSWER_MAX).contains(&len) {
            return Err(Stop::Line(odd()));
        }
        let mut answer = self.s.read(self.socket, len).await?;
        match le_u32(&answer, 0).ok_or_else(odd)?.cast_signed() {
            0 => Ok(answer.split_off(4)),
            e => Err(Stop::Number(e)),
        }
    }

    async fn ask(&mut self, c: Command, with: &[u8]) -> Result<Vec<u8>, Stop> {
        let mut b = Vec::from([c as u8]);
        b.extend_from_slice(with);
        self.exchange(&b).await
    }

    async fn step(&mut self, step: &ContactStep) -> Result<ContactAnswer, Stop> {
        Ok(match step {
            ContactStep::List => {
                let packed = self.ask(Command::Changed, &EVER.to_le_bytes()).await?;
                ContactAnswer::Contacts(cards(&unpacked(&packed)?))
            }
            ContactStep::Add { card: new } => {
                let new = fields(new).ok_or_else(no_card)?;
                ContactAnswer::Contacts(cards(&self.ask(Command::Put, &card(None, &new)).await?))
            }
            ContactStep::Change { location, card: new } => {
                let new = fields(new).ok_or_else(no_card)?;
                let first = new
                    .iter()
                    .find(|p| p.value.contains(|c| c != ';'))
                    .ok_or_else(no_card)?;
                let uid = self.uid(*location).await?;
                // the phone only takes in what a card says. The first field alone brings the whole contact as an answer
                // (a card without any would delete it); then what the contact has goes, each field told empty
                let has = self
                    .ask(Command::Put, &card(Some(&uid), core::slice::from_ref(first)))
                    .await?;
                let mut all = fields(&has).ok_or_else(odd)?;
                for p in &mut all {
                    p.params.retain(|t| !t.contains('='));
                    p.value = String::new();
                }
                all.extend(new);
                ContactAnswer::Contacts(cards(&self.ask(Command::Put, &card(Some(&uid), &all)).await?))
            }
            ContactStep::Delete { location } => {
                let uid = self.uid(*location).await?;
                self.ask(Command::Delete, &card(Some(&uid), &[])).await?;
                ContactAnswer::Done
            }
        })
    }

    /// The phone's `UID` of the contact at `location`.
    async fn uid(&mut self, location: u16) -> Result<String, Stop> {
        let all = self.ask(Command::Identities, &[]).await?;
        vcard::read(&all)
            .into_iter()
            .map(|c| c.uid)
            .find(|u| place(u) == Some(location))
            .ok_or(Stop::Number(-1))
    }
}

/// The cards in `b`, each contact with its place.
fn cards(b: &[u8]) -> Vec<Card> {
    let mut cards = vcard::read(b);
    for c in &mut cards {
        c.contact.location = place(&c.uid).unwrap_or_default();
    }
    cards
}

/// The cards the phone packed.
fn unpacked(mut b: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let (len, rest) = b.split_at_checked(4).ok_or_else(odd)?;
        let len = le_u32(len, 0).ok_or_else(odd)? as usize;
        let (packed, rest) = rest.split_at_checked(len).ok_or_else(odd)?;
        let cards = decompress_to_vec_zlib_with_limit(packed, CHUNK_MAX)
            .map_err(|e| Error::Protocol(format!("the phone's contacts do not unpack: {:?}", e.status)))?;
        out.extend_from_slice(&cards);
        b = rest;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uid_ends_in_the_contact_s_place() {
        assert_eq!(place("0123456789abcdef-00e0123456789abc-17"), Some(17));
        assert_eq!(place("17"), None);
        assert_eq!(place("a-70000"), None);
    }

    #[test]
    fn a_card_is_told_as_the_phone_takes_it() {
        let told = |b: &[u8]| fields(b).map(|f| String::from_utf8(card(Some("1-2-3"), &f)).expect("a text"));
        let new = "BEGIN:VCARD\r\nVERSION:2.1\r\nUID:old\r\nREV:1\r\nN:Example;Ada\r\nTEL;PREF;CELL:1\r\nTEL;CELL:2\r\n\
                   TEL;HOME:3\r\nEND:VCARD\r\n";
        assert_eq!(
            told(new.as_bytes()).as_deref(),
            Some(
                "BEGIN:VCARD\r\nVERSION:2.1\r\nUID:1-2-3\r\nN:Example;Ada\r\nTEL;PREF;CELL;1:1\r\nTEL;CELL;2:2\r\n\
                 TEL;HOME:3\r\nEND:VCARD\r\n"
            )
        );
        assert_eq!(told(b"N:Example\r\n"), None);
        assert_eq!(told(b"N:Example\r\nEND:VCARD\r\n"), None);
        assert_eq!(told(b"BEGIN:VCARD\r\n"), None);
    }
}
