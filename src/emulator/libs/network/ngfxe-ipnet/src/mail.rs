// SPDX-License-Identifier: MPL-2.0

//! **Mail** (`--net mail=on`): the operator's mail service at [`HOST`] on the gateway, a deterministic store and
//! forward as the MMSC is ([`crate::mms`]). It sends and fetches nothing outside the machine: a mail for the phone
//! comes from the host ([`Service::deliver`]) or from the phone itself, and what the phone sends the host takes
//! ([`Service::take_sent`]).
//!
//! | The phone | The service |
//! |---|---|
//! | sends by SMTP on TCP [`PORT_SMTP`] (RFC 5321, a login by RFC 4954) | keeps the message for the host; puts it into the mailbox too where a recipient is at `operator` |
//! | reads by POP3 on [`PORT_POP3`] (RFC 1939) | the mailbox as it was at the login; what it deletes goes at `QUIT` |
//! | reads by IMAP4rev1 on [`PORT_IMAP`] (RFC 3501) | the one folder, `INBOX`, with its flags |
//!
//! **One mailbox** \[S\], [`MAILBOX`], for whoever asks: any user name and password open it, by any login the phone's
//! program chooses, since nobody else is on this network. It is empty as the network starts; a host that keeps the
//! phone puts it back as it was ([`Service::put_back`], [`Service::take_box`]).
//!
//! **A full mailbox** ([`BOX_MAX`], [`BOX_OCTETS`]) takes a new mail all the same: the oldest the phone has fetched
//! goes, one it hasn't only where no other is left.
//!
//! **A mail's number** ([`Held::uid`]) is never given twice, not after another start of the phone either: a phone keeps
//! the numbers of what it fetched, and takes a mail with one of them for the mail it has (RFC 3501 §2.3.1.1, RFC 1939
//! §7). So the numbers begin at the network's clock ([`Service::at`]), after those of a mailbox put back. Notes, and
//! the answer to the host, count the mails of this start from 1.
//!
//! **No TLS**: the service offers no `STARTTLS` and refuses it. The phones' own is TLS 1.0 at most \[C:fw\].
//!
//! **State** is the section `net.mail` ([`SECTION`]), registered only with `--net mail=on`: the mailbox, what the phone
//! sent, and a [`Session`] for each of TCP's connections. A command's answer is written whole and goes to the
//! connection as it has room ([`FEED`]). No host access, no randomness; time is the network's clock.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::mailbox::{KeptMail, Mailbox};
use ngfxe_media::mail::{self, Mail};

use crate::Text;
use crate::tcp::{CONNS, Conn, State};

mod imap;
mod pop3;
mod smtp;
mod state;
#[cfg(test)]
mod tests;

pub use state::{SECTION, STATE_VERSION};

/// The service's name (in [`crate::dns::ZONE`]).
pub const HOST: &str = "mail.operator";
/// The mailbox's address.
pub const MAILBOX: &str = "phone@operator";
/// What a recipient's address ends in where the message is for the mailbox.
pub const DOMAIN: &str = "operator";
/// The name and the password the operator's settings give (any other opens the mailbox too) \[S\].
pub const LOGIN: &str = "phone";
/// SMTP's port.
pub const PORT_SMTP: u16 = 25;
/// POP3's port.
pub const PORT_POP3: u16 = 110;
/// IMAP4's port.
pub const PORT_IMAP: u16 = 143;

/// Seconds from 1970-01-01 to 2000-01-01, both 00:00 UTC.
const YEAR_2000: u64 = 946_684_800;
/// Messages the mailbox holds, at most \[S\].
pub const BOX_MAX: usize = 32;
/// Their octets together, at most \[S\].
pub const BOX_OCTETS: usize = 2 * 1024 * 1024;
/// A message's octets, at most \[S\]: past what the phones attach (their messages are a few hundred kilobytes).
pub const MESSAGE_MAX: usize = 512 * 1024;
/// Messages the phone sent, kept until the host takes them, at most \[S\].
pub const SENT_MAX: usize = 8;
/// A message's recipients, at most \[S\].
pub const TO_MAX: usize = 32;
/// An address's or a name's octets, at most.
pub const TEXT_MAX: usize = 256;
/// A command line's octets, at most \[S\]: IMAP's longest, a fetch naming its header fields.
pub const LINE_MAX: usize = 8 * 1024;
/// The octets put into a connection's send buffer at a time \[S\].
pub const FEED: usize = 8 * 1024;
/// Octets of what the phone sent that a session holds: a command with a message in it. What comes past them waits in
/// the connection.
const INPUT_MAX: usize = MESSAGE_MAX + LINE_MAX;
/// Octets a message coming takes: one line past [`MESSAGE_MAX`] says that it is too large.
const DATA_MAX: usize = 2 * MESSAGE_MAX + 2;
/// Octets of answers waiting past which a session reads no further command \[S\].
const OUT_HIGH: usize = 64 * 1024;
/// Octets of answers past which a fetch gives up \[S\]: the whole mailbox and as much again.
const OUT_FETCH: usize = 2 * BOX_OCTETS;
/// Octets of answers a session can hold: a fetch's, and one item more, at most a few times its message.
const OUT_MAX: usize = OUT_FETCH + 8 * MESSAGE_MAX;

/// A message's flags (RFC 3501 §2.3.2), and the service's own, as bits.
pub mod flag {
    /// `\Seen`.
    pub const SEEN: u8 = 1;
    /// `\Answered`.
    pub const ANSWERED: u8 = 2;
    /// `\Flagged`.
    pub const FLAGGED: u8 = 4;
    /// `\Deleted`.
    pub const DELETED: u8 = 8;
    /// `\Draft`.
    pub const DRAFT: u8 = 16;
    /// `\Recent`: no session has had it in its folder yet.
    pub const RECENT: u8 = 32;
    /// The phone has fetched its text: no flag of the protocol, and not told.
    pub const FETCHED: u8 = 64;
}

/// A message in the mailbox.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Held {
    /// Its number, never given twice: IMAP's unique identifier and POP3's.
    pub uid: u32,
    /// Its flags ([`flag`]).
    pub flags: u8,
    /// When it came, by the network's clock ([`Service::clock`]).
    pub date: u64,
    /// The message (RFC 5322).
    pub raw: Vec<u8>,
}

/// A message the phone sent.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Sent {
    /// Its number, from 1.
    pub id: u32,
    /// The sender the phone named to the service.
    pub from: String,
    /// The recipients it named, hidden copies among them.
    pub to: Vec<String>,
    /// When it came, by the network's clock.
    pub date: u64,
    /// The message (RFC 5322).
    pub raw: Vec<u8>,
}

/// What a session speaks.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Proto {
    /// None: no session.
    #[default]
    None = 0,
    /// SMTP.
    Smtp = 1,
    /// POP3.
    Pop3 = 2,
    /// IMAP4.
    Imap = 3,
}

impl Proto {
    /// The protocol on `port`.
    #[must_use]
    pub const fn on(port: u16) -> Proto {
        match port {
            PORT_SMTP => Proto::Smtp,
            PORT_POP3 => Proto::Pop3,
            PORT_IMAP => Proto::Imap,
            _ => Proto::None,
        }
    }

    /// The protocol numbered `n`.
    const fn from_u8(n: u8) -> Option<Proto> {
        Some(match n {
            0 => Proto::None,
            1 => Proto::Smtp,
            2 => Proto::Pop3,
            3 => Proto::Imap,
            _ => return None,
        })
    }

    const fn name(self) -> &'static str {
        match self {
            Proto::None => "none",
            Proto::Smtp => "SMTP",
            Proto::Pop3 => "POP3",
            Proto::Imap => "IMAP",
        }
    }
}

/// How far a session is.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Step {
    /// Its greeting is to be sent.
    #[default]
    Greet = 0,
    /// Commands are read; not logged in (SMTP needs no login).
    Start = 1,
    /// Logged in.
    In = 2,
    /// SMTP: the login's user name is awaited.
    User = 3,
    /// SMTP: its last answer is awaited.
    Answer = 4,
    /// SMTP: the message is coming.
    Data = 5,
}

impl Step {
    /// The step numbered `n`.
    const fn from_u8(n: u8) -> Option<Step> {
        Some(match n {
            0 => Step::Greet,
            1 => Step::Start,
            2 => Step::In,
            3 => Step::User,
            4 => Step::Answer,
            5 => Step::Data,
            _ => return None,
        })
    }
}

/// A connection's session.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Session {
    /// What it speaks.
    pub proto: Proto,
    /// How far it is.
    pub step: Step,
    /// Read from the phone and not yet a whole command.
    pub input: Vec<u8>,
    /// Answers the connection had no room for yet.
    pub out: Vec<u8>,
    /// Closed once `out` has gone.
    pub closing: bool,
    /// IMAP: the literals of the command in `input` the phone was asked to send.
    pub asked: u32,
    /// SMTP: the sender named; `None` before `MAIL`.
    pub from: Option<String>,
    /// SMTP: the recipients named.
    pub to: Vec<String>,
    /// SMTP: the message as far as it has come.
    pub data: Vec<u8>,
    /// POP3 and IMAP: the messages by their numbers in the session, as it was last told ([`Held::uid`]).
    pub view: Vec<u32>,
    /// POP3: the messages marked to be deleted.
    pub gone: Vec<u32>,
    /// IMAP: the folder is open.
    pub selected: bool,
    /// IMAP: it was opened to look only (`EXAMINE`).
    pub read_only: bool,
}

impl Session {
    fn say(&mut self, line: core::fmt::Arguments<'_>) {
        self.out.extend_from_slice(alloc::format!("{line}\r\n").as_bytes());
    }

    /// The first line of `input` without its end, and the octets it takes with it; `None` until a whole one is there.
    fn line(&self) -> Option<(Vec<u8>, usize)> {
        let n = self.input.iter().position(|&b| b == b'\n')?;
        let line = &self.input[..n];
        Some((line.strip_suffix(b"\r").unwrap_or(line).to_vec(), n + 1))
    }
}

/// The operator's mail service.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Service {
    /// The next message's number; 1 until the clock is first set ([`Service::at`]).
    pub next_uid: u32,
    /// The next number of a message the phone sent.
    pub next_id: u32,
    /// The mailbox, oldest first.
    pub inbox: Vec<Held>,
    /// Messages the phone sent, oldest first, until the host takes them.
    pub sent: Vec<Sent>,
    /// The sessions, by their connections' slots.
    pub sessions: [Session; CONNS],
    /// Messages put into the mailbox.
    pub n_in: u32,
    /// Messages the phone sent.
    pub n_sent: u32,
    /// Messages the phone fetched (a POP3 `RETR`, an IMAP fetch of a body).
    pub n_fetched: u32,
    /// Messages the phone deleted.
    pub n_deleted: u32,
    /// Sessions opened.
    pub n_sessions: u32,
    /// The network's clock, seconds since 1970-01-01 (wiring, not state: [`Service::at`] sets it before each call).
    pub clock: u64,
    /// What the host was last told of the mailbox: the next number, and each message's with its flags (not state:
    /// after a load it is told all of it).
    pub told: Option<(u32, Vec<(u32, u8)>)>,
    /// Log lines for the host, taken by the network (not state).
    pub notes: Vec<String>,
    /// Trace lines, taken by the network (not state).
    pub lines: Vec<String>,
}

impl Default for Service {
    fn default() -> Service {
        Service {
            next_uid: 1,
            next_id: 1,
            inbox: Vec::new(),
            sent: Vec::new(),
            sessions: Default::default(),
            n_in: 0,
            n_sent: 0,
            n_fetched: 0,
            n_deleted: 0,
            n_sessions: 0,
            clock: 0,
            told: None,
            notes: Vec::new(),
            lines: Vec::new(),
        }
    }
}

/// Whether `addr` is at the operator's own domain.
fn is_ours(addr: &str) -> bool {
    addr.rsplit_once('@')
        .is_some_and(|(_, d)| d.eq_ignore_ascii_case(DOMAIN) || d.eq_ignore_ascii_case(HOST))
}

/// `s` cut to [`TEXT_MAX`] octets.
fn cut(s: &str) -> String {
    let mut n = s.len().min(TEXT_MAX);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    String::from(&s[..n])
}

/// A message's parts in words, for a note: `2 part(s) (text/plain, image/jpeg), 3402 octets`.
fn described(raw: &[u8]) -> String {
    let m = mail::read(raw);
    let types: Vec<String> = m.parts.iter().map(mail::Part::media).collect();
    alloc::format!("{} part(s) ({}), {} octets", m.parts.len(), types.join(", "), raw.len())
}

impl Service {
    fn note(&mut self, f: core::fmt::Arguments<'_>) {
        self.notes.push(alloc::format!("{f}"));
    }

    /// The notes since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// The trace lines since the last call.
    pub fn take_lines(&mut self) -> Vec<String> {
        core::mem::take(&mut self.lines)
    }

    /// The messages the phone sent since the last call, oldest first.
    pub fn take_sent(&mut self) -> Vec<Sent> {
        core::mem::take(&mut self.sent)
    }

    /// Sets the network's clock, `seconds` since 1970-01-01. The first setting gives the numbers their beginning, the
    /// seconds since 2000: past all those of an earlier start, which counted on by one a mail from an earlier second.
    pub fn at(&mut self, seconds: u64) {
        self.clock = seconds;
        if self.next_uid == 1 {
            self.next_uid = u32::try_from(seconds.saturating_sub(YEAR_2000)).unwrap_or(1).max(1);
        }
    }

    /// Which mail of this start the one numbered `uid` is, from 1; 0 for one of an earlier start.
    fn order(&self, uid: u32) -> u32 {
        // the numbers of a start follow one another, and the next is `next_uid`
        let n = uid.wrapping_sub(self.next_uid.wrapping_sub(self.n_in));
        if n < self.n_in { n + 1 } else { 0 }
    }

    /// The message numbered `uid` in a note's words.
    fn called(&self, uid: u32) -> String {
        match self.order(uid) {
            0 => String::from("a message of an earlier start"),
            n => alloc::format!("message {n}"),
        }
    }

    /// Puts the mailbox back as a host kept it from an earlier start, all of it or none, before a mail comes; the
    /// numbers go on after its own.
    ///
    /// # Errors
    ///
    /// Why it was not taken: the mailbox is in use, or this is none the service could have held.
    pub fn put_back(&mut self, kept: &Mailbox) -> Result<(), String> {
        if !self.inbox.is_empty() || self.n_in > 0 {
            return Err(String::from("the mailbox is in use"));
        }
        let mut inbox: Vec<Held> = Vec::new();
        let (mut last, mut octets) = (0, 0);
        for m in &kept.mails {
            let raw = m.message.clone().unwrap_or_default();
            octets += raw.len();
            if m.number <= last || raw.is_empty() || raw.len() > MESSAGE_MAX {
                return Err(alloc::format!("its message {} is none of a mailbox", m.number));
            }
            last = m.number;
            inbox.push(Held {
                uid: m.number,
                flags: m.flags,
                date: m.date,
                raw,
            });
        }
        if inbox.len() > BOX_MAX || octets > BOX_OCTETS {
            return Err(alloc::format!(
                "it is more than the mailbox holds ({} messages, {octets} octets)",
                inbox.len()
            ));
        }
        if !inbox.is_empty() {
            self.note(format_args!(
                "the operator's mail service: {} message(s) of earlier starts are back in the mailbox",
                inbox.len()
            ));
        }
        self.next_uid = self.next_uid.max(kept.next).max(last.saturating_add(1));
        self.inbox = inbox;
        // the host has the messages: it is told the rest
        self.told = Some((0, self.each()));
        Ok(())
    }

    /// Each message's number with its flags.
    fn each(&self) -> Vec<(u32, u8)> {
        self.inbox.iter().map(|h| (h.uid, h.flags)).collect()
    }

    /// The mailbox for a host that keeps it, where it is not as last told; a message only the first time.
    pub fn take_box(&mut self) -> Option<Mailbox> {
        let now = self.inbox.iter().map(|h| (h.uid, h.flags));
        if self
            .told
            .as_ref()
            .is_some_and(|(next, each)| *next == self.next_uid && now.eq(each.iter().copied()))
        {
            return None;
        }
        let (_, before) = self.told.take().unwrap_or_default();
        self.told = Some((self.next_uid, self.each()));
        Some(Mailbox {
            next: self.next_uid,
            mails: self
                .inbox
                .iter()
                .map(|h| KeptMail {
                    number: h.uid,
                    flags: h.flags,
                    date: h.date,
                    message: before.iter().all(|(uid, _)| *uid != h.uid).then(|| h.raw.clone()),
                })
                .collect(),
        })
    }

    /// Puts a message from the host into the mailbox and returns which of this start's it is, from 1.
    ///
    /// # Errors
    ///
    /// Why it was refused: a sender that is no address, a text too long, too many parts, or no room.
    pub fn deliver(&mut self, m: &Mail) -> Result<u32, String> {
        let from = mail::addresses(&m.from).into_iter().next().unwrap_or_default();
        if from.mailbox.is_empty() || from.host.is_empty() {
            return Err(alloc::format!("{:?} is no mail address", m.from));
        }
        if m.parts.is_empty() {
            return Err(String::from("a message needs a part"));
        }
        if m.parts.len() >= mail::PARTS_MAX {
            return Err(alloc::format!("a message takes {} parts at most", mail::PARTS_MAX - 1));
        }
        let long = |s: &str| s.len() > TEXT_MAX;
        if long(&m.from) || long(&m.subject) || m.parts.iter().any(|p| long(&p.content_type) || long(&p.name)) {
            return Err(alloc::format!("an address, subject or name past {TEXT_MAX} octets"));
        }
        let mut m = m.clone();
        if m.to.is_empty() {
            m.to.push(String::from(MAILBOX));
        }
        let raw = mail::write(&m, &alloc::format!("{}.in@{HOST}", self.next_uid), self.clock);
        self.keep(&from.addr(), raw).map(|uid| self.order(uid))
    }

    /// Keeps `raw` in the mailbox as a message from `from` and returns its number.
    fn keep(&mut self, from: &str, raw: Vec<u8>) -> Result<u32, String> {
        if raw.len() > MESSAGE_MAX {
            return Err(alloc::format!(
                "a message of {} octets: the mail service takes {MESSAGE_MAX} at most",
                raw.len()
            ));
        }
        self.make_room(raw.len());
        let uid = self.next_uid;
        self.next_uid = uid.wrapping_add(1).max(1);
        self.n_in = self.n_in.wrapping_add(1);
        self.note(format_args!(
            "the operator's mail service: {} for the phone from {}: {}",
            self.called(uid),
            Text(cut(from).as_bytes()),
            described(&raw)
        ));
        self.inbox.push(Held {
            uid,
            flags: flag::RECENT,
            date: self.clock,
            raw,
        });
        Ok(uid)
    }

    /// Lets messages go until one of `octets`, at most [`MESSAGE_MAX`], has room: the oldest the phone has fetched, and
    /// one it hasn't only where no other is left.
    fn make_room(&mut self, octets: usize) {
        loop {
            let held: usize = self.inbox.iter().map(|h| h.raw.len()).sum();
            if self.inbox.is_empty() || self.inbox.len() < BOX_MAX && held + octets <= BOX_OCTETS {
                return;
            }
            let fetched = self.inbox.iter().position(|h| h.flags & flag::FETCHED != 0);
            let old = self.inbox.remove(fetched.unwrap_or(0));
            let why = if fetched.is_some() { "fetched" } else { "never fetched" };
            self.note(format_args!(
                "the operator's mail service: the mailbox is full: {}, {why}, makes room",
                self.called(old.uid)
            ));
        }
    }

    /// Takes a message the phone sent.
    fn accept(&mut self, from: String, to: Vec<String>, raw: Vec<u8>) -> Result<u32, String> {
        if to.iter().any(|t| is_ours(t)) {
            self.keep(&from, raw.clone())?;
        }
        let id = self.next_id;
        self.next_id = id.wrapping_add(1).max(1);
        self.n_sent = self.n_sent.wrapping_add(1);
        self.note(format_args!(
            "the operator's mail service: the phone sent message {id} to {}: {}",
            Text(to.join(", ").as_bytes()),
            described(&raw)
        ));
        if self.sent.len() >= SENT_MAX {
            let old = self.sent.remove(0);
            self.note(format_args!(
                "the operator's mail service: message {} the phone sent dropped, never taken by the host",
                old.id
            ));
        }
        self.sent.push(Sent {
            id,
            from,
            to,
            date: self.clock,
            raw,
        });
        Ok(id)
    }

    /// The message numbered `uid`.
    fn held(&self, uid: u32) -> Option<&Held> {
        self.inbox.iter().find(|h| h.uid == uid)
    }

    /// Deletes the messages of `uids` and says so.
    fn delete(&mut self, uids: &[u32]) {
        let before = self.inbox.len();
        self.inbox.retain(|h| !uids.contains(&h.uid));
        let n = before - self.inbox.len();
        if n > 0 {
            self.n_deleted = self.n_deleted.wrapping_add(n as u32);
            self.note(format_args!(
                "the operator's mail service: the phone deleted {n} message(s)"
            ));
        }
    }

    /// Notes that the phone fetched message `uid`.
    fn fetched(&mut self, uid: u32) {
        self.n_fetched = self.n_fetched.wrapping_add(1);
        if let Some(h) = self.inbox.iter_mut().find(|h| h.uid == uid) {
            h.flags |= flag::FETCHED;
        }
        self.note(format_args!(
            "the operator's mail service: the phone fetched {}",
            self.called(uid)
        ));
    }

    /// Starts slot `i`'s session on a connection the phone opens to `port`; any older one there ends.
    pub fn open(&mut self, i: usize, port: u16) {
        self.end(i);
        let proto = Proto::on(port);
        if proto == Proto::None {
            return;
        }
        self.sessions[i].proto = proto;
        self.n_sessions = self.n_sessions.wrapping_add(1);
        self.note(format_args!(
            "the operator's mail service: a connection by {}",
            proto.name()
        ));
    }

    /// Ends slot `i`'s session as it is: a message half sent is dropped, and nothing marked is deleted.
    pub fn end(&mut self, i: usize) {
        let s = core::mem::take(&mut self.sessions[i]);
        if s.selected && !s.read_only {
            self.unselect(&s.view);
        }
    }

    /// What a session that ends or closes its folder had in it is recent no longer.
    fn unselect(&mut self, view: &[u32]) {
        for h in self.inbox.iter_mut().filter(|h| view.contains(&h.uid)) {
            h.flags &= !flag::RECENT;
        }
    }

    /// Ends the sessions whose connections are gone.
    pub fn settle(&mut self, conns: &[Conn; CONNS]) {
        for (i, c) in conns.iter().enumerate() {
            if self.sessions[i].proto != Proto::None && c.state == State::Closed {
                self.end(i);
            }
        }
    }

    /// Serves slot `i`'s connection: reads what has come, answers every whole command, and gives the connection what it
    /// has room for.
    pub fn serve(&mut self, i: usize, c: &mut Conn) {
        if self.sessions[i].proto == Proto::None {
            c.recv.clear();
            return;
        }
        if c.state == State::SynRcvd {
            return;
        }
        // the session is out of the service while a command works on both
        let mut s = core::mem::take(&mut self.sessions[i]);
        loop {
            let room = INPUT_MAX.saturating_sub(s.input.len()).min(c.recv.len());
            s.input.extend(c.recv.drain(..room));
            let before = s.input.len();
            while !s.closing && s.out.len() <= OUT_HIGH && self.step(&mut s) {}
            if c.recv.is_empty() || s.input.len() == before {
                break;
            }
        }
        if s.closing || c.peer_fin && s.out.is_empty() {
            s.input.clear();
            s.closing = true;
        }
        if c.writable() {
            let room = FEED.saturating_sub(c.send.len()).min(s.out.len());
            c.send.extend(s.out.drain(..room));
        } else {
            s.out.clear();
        }
        let done = s.closing && s.out.is_empty();
        self.sessions[i] = s;
        if done {
            c.close();
            self.end(i);
        }
    }

    /// Answers session `s`'s next command; false where none is whole yet.
    fn step(&mut self, s: &mut Session) -> bool {
        match s.proto {
            Proto::None => false,
            Proto::Smtp => smtp::step(self, s),
            Proto::Pop3 => pop3::step(self, s),
            Proto::Imap => imap::step(self, s),
        }
    }

    /// A command's trace line; what a login holds is left out.
    fn trace(&mut self, proto: Proto, command: &[u8]) {
        let secret = [&b"PASS "[..], b"APOP ", b"AUTH "]
            .iter()
            .find(|p| command.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))
            .map(|p| p.len());
        let login = command
            .windows(7)
            .position(|w| w.eq_ignore_ascii_case(b" LOGIN "))
            .map(|k| k + 7);
        let shown = &command[..secret.or(login).unwrap_or(command.len()).min(200)];
        self.lines.push(alloc::format!("{} {}", proto.name(), Text(shown)));
    }
}

/// Takes the next line of a session whose lines are its commands. A line past [`LINE_MAX`] ends the session with
/// `refusal`.
fn command(svc: &mut Service, s: &mut Session, refusal: &str) -> Option<Vec<u8>> {
    match s.line() {
        Some((line, n)) if n <= LINE_MAX => {
            s.input.drain(..n);
            svc.trace(s.proto, &line);
            Some(line)
        }
        None if s.input.len() <= LINE_MAX => None,
        _ => {
            s.say(format_args!("{refusal}"));
            s.closing = true;
            None
        }
    }
}

/// A line's first word in capitals, and the rest without the space before it.
fn verb(line: &str) -> (String, &str) {
    let (v, rest) = line.split_once(' ').unwrap_or((line, ""));
    (v.to_ascii_uppercase(), rest.trim())
}

/// Appends `text` line by line, each line that starts with a dot with another before it (RFC 1939 §3), then the line of
/// one dot.
fn put_stuffed(out: &mut Vec<u8>, text: &[u8]) {
    let mut fresh = true;
    for &b in text {
        if fresh && b == b'.' {
            out.push(b'.');
        }
        out.push(b);
        fresh = b == b'\n';
    }
    if !fresh {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
}
