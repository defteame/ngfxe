// SPDX-License-Identifier: MPL-2.0

//! A SyncML message: its header and its commands, read from the tree ([`crate::wbxml`]).

use alloc::string::String;
use alloc::vec::Vec;

use crate::tag::{self, Tag};
use crate::wbxml::{self, Element};

/// The octets of a name, an address, a number or an anchor, at most \[S\]: a longer one is cut.
pub const WORD_MAX: usize = 255;

/// The text at `path` in `e`, cut to [`WORD_MAX`].
fn word(e: &Element, path: &[Tag]) -> String {
    let mut s = e.text_at(path);
    if s.len() > WORD_MAX {
        s.truncate((0..=WORD_MAX).rev().find(|n| s.is_char_boundary(*n)).unwrap_or(0));
    }
    s
}

/// A message's header (`SyncHdr`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Header {
    /// The session's id, which the sender chose.
    pub session: String,
    /// The message's number in it.
    pub id: String,
    /// Whom it is for: the service's address.
    pub target: String,
    /// Whom it is from: the phone's id.
    pub source: String,
    /// It carries a user name and password, or their digest.
    pub credentials: bool,
    /// The longest message the sender takes, octets.
    pub largest: Option<usize>,
}

/// What a command or an item says of its content (`Meta`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Meta {
    /// Its media type.
    pub kind: String,
    /// The anchor of the last synchronisation.
    pub last: String,
    /// The anchor of this one.
    pub next: String,
    /// How many more entries the sender's store has room for.
    pub free: Option<u32>,
}

/// An item: an entry, or what an alert is about.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Item {
    /// Its id, or the store, at the receiver.
    pub target: String,
    /// Its id, or the store, at the sender.
    pub source: String,
    /// What it says of itself.
    pub meta: Meta,
    /// Its content.
    pub data: Vec<u8>,
    /// More of it follows in the next message (`MoreData`).
    pub more: bool,
}

/// A command, and in `Sync`, `Atomic` and `Sequence` the commands in it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Command {
    /// Which it is.
    pub tag: Tag,
    /// Its number in the message.
    pub id: String,
    /// No status is wanted for it.
    pub quiet: bool,
    /// The store at the receiver (`Sync`, `Map`).
    pub target: String,
    /// The store at the sender.
    pub source: String,
    /// What it says of its items.
    pub meta: Meta,
    /// Its own text: an alert's code, a status.
    pub data: String,
    /// The message a status is about.
    pub message: String,
    /// The command in it that the status is about.
    pub about: String,
    /// Its items; a map's pairs.
    pub items: Vec<Item>,
    /// The commands in it.
    pub commands: Vec<Command>,
}

/// A message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    /// The public identifier in words, where the sender wrote it so.
    pub words: String,
    /// The header.
    pub header: Header,
    /// The commands, in order.
    pub commands: Vec<Command>,
    /// The sender's package ends with it (`Final`).
    pub last: bool,
}

/// The place `tag` names in `e`: its address.
fn place(e: &Element, tag: Tag) -> String {
    word(e, &[tag, tag::LOC_URI])
}

fn meta(e: &Element) -> Meta {
    Meta {
        kind: word(e, &[tag::META, tag::TYPE]),
        last: word(e, &[tag::META, tag::ANCHOR, tag::LAST]),
        next: word(e, &[tag::META, tag::ANCHOR, tag::NEXT]),
        free: word(e, &[tag::META, tag::MEM, tag::FREE_ID]).parse().ok(),
    }
}

fn item(e: &Element) -> Item {
    Item {
        target: place(e, tag::TARGET),
        source: place(e, tag::SOURCE),
        meta: meta(e),
        data: e.child(tag::DATA).map(|d| d.text.clone()).unwrap_or_default(),
        more: e.child(tag::MORE_DATA).is_some(),
    }
}

/// The commands a phone sends; what else a body holds is no command.
const COMMANDS: [Tag; 14] = [
    tag::ADD,
    tag::ALERT,
    tag::ATOMIC,
    tag::COPY,
    tag::DELETE,
    tag::GET,
    tag::MAP,
    tag::PUT,
    tag::REPLACE,
    tag::RESULTS,
    tag::SEQUENCE,
    tag::STATUS,
    tag::SYNC,
    // `Exec` and `Search`, which the service answers as not taken, are read by their numbers
    Tag(0, 0x11),
];

/// The commands in `e`, `depth` more levels taken.
fn commands(e: &Element, depth: usize) -> Vec<Command> {
    e.children
        .iter()
        .filter(|c| COMMANDS.contains(&c.tag))
        .map(|c| Command {
            tag: c.tag,
            id: word(c, &[tag::CMD_ID]),
            quiet: c.child(tag::NO_RESP).is_some(),
            target: place(c, tag::TARGET),
            source: place(c, tag::SOURCE),
            meta: meta(c),
            data: word(c, &[tag::DATA]),
            message: word(c, &[tag::MSG_REF]),
            about: word(c, &[tag::CMD_REF]),
            items: c.all(tag::ITEM).chain(c.all(tag::MAP_ITEM)).map(item).collect(),
            commands: match depth.checked_sub(1) {
                Some(d) => commands(c, d),
                None => Vec::new(),
            },
        })
        .collect()
}

/// The message `raw` holds; none where it is no SyncML message.
#[must_use]
pub fn read(raw: &[u8]) -> Option<Message> {
    let d = wbxml::read(raw)?;
    let known = d.public == tag::SYNCML_11 || d.words == tag::SYNCML_11_WORDS;
    if !known || d.root.tag != tag::SYNC_ML {
        return None;
    }
    let h = d.root.child(tag::SYNC_HDR)?;
    let body = d.root.child(tag::SYNC_BODY)?;
    Some(Message {
        words: d.words,
        header: Header {
            session: word(h, &[tag::SESSION_ID]),
            id: word(h, &[tag::MSG_ID]),
            target: place(h, tag::TARGET),
            source: place(h, tag::SOURCE),
            credentials: h.child(tag::CRED).is_some(),
            largest: word(h, &[tag::META, tag::MAX_MSG_SIZE]).parse().ok(),
        },
        // a command in a sequence in a synchronisation
        commands: commands(body, 3),
        last: body.child(tag::FINAL).is_some(),
    })
}
