// SPDX-License-Identifier: MPL-2.0

//! The air between two Bluetooth controllers, as a stream of frames each way in one format.
//!
//! A frame carries what two link managers settle or the data of one packet, not the radio's own packets: there is no
//! hopping, no packet type and no retransmission here, and a pairing crosses as its outcome (the code entered at one side
//! is compared with the other's, and the key both keep is a number), without any of the radio's key mathematics.
//!
//! A frame: [`MARK`], its length (two bytes, low first: of what follows), its kind, the station it is for and the one it
//! is from (addresses as the host interface has them, the LAP's low byte first), and its [`Body`]. [`EVERYONE`] is for
//! every station in range. A frame of a kind not known here is skipped by its length. What stands between frames and is
//! no mark is passed over ([`hear`]), so a station whose stream may have been cut in the middle of a frame says
//! [`QUIET`] first and is understood from there.
//!
//! Every station sends and answers the same kinds, so a phone, a PC and another phone are alike:
//!
//! - it may say [`Body::Hello`] when it comes on the air: who holds a link with it has lost that link. One that keeps
//!   silent is found out by its answer to [`Body::Data`] or [`Body::Poll`] on a link it does not have, [`Body::Detach`];
//! - it answers [`Body::Inquiry`] while it may be found, [`Body::NameAsk`] and [`Body::Page`] while it may be connected
//!   to. Silence is the other answer: the asker's own timeout ends the question;
//! - a link nothing was heard on for [`POLL_US`] is asked after ([`Body::Poll`]); one silent for its supervision timeout
//!   ([`SUPERVISION_US`]) is lost.

use crate::hci::NAME_LEN;

/// A device's address, the LAP's low byte first.
pub type Address = [u8; 6];
/// The address of a frame for every station in range.
pub const EVERYONE: Address = [0xFF; 6];

/// The most data of one frame: a DH5 packet's \[C:doc: Core Specification 1.1, part B, 4.4.3\].
pub const DATA_MAX: usize = 339;
/// The byte a frame begins with.
pub const MARK: u8 = 0xB7;
/// A frame before its body: the mark, the length, the kind, the two addresses.
pub const HEAD: usize = 16;
/// The longest body: a flag and the data.
pub const BODY_MAX: usize = 1 + DATA_MAX;
/// The longest frame.
pub const FRAME_MAX: usize = HEAD + BODY_MAX;
/// Nothing, for as long as the longest frame lasts: whatever was begun before it is over after it.
pub const QUIET: [u8; FRAME_MAX] = [0; FRAME_MAX];

/// The silence on a link after which its other side is asked for a sign, in microseconds \[S\].
pub const POLL_US: u64 = 5_000_000;
/// The silence after which a link is lost: the supervision timeout's default \[C:doc: part H:1, 6.12\].
pub const SUPERVISION_US: u64 = 20_000_000;
/// How often an inquiry asks again while it lasts \[S\].
pub const INQUIRY_AGAIN_US: u64 = crate::hci::INQUIRY_UNIT_US;

const _: () = assert!(BODY_MAX > NAME_LEN);

/// A link manager's version: its version, its maker and its revision, the last two low byte first.
pub type Version = [u8; 5];

/// What a frame says.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Body<'a> {
    /// The sender has just come on the air and knows no links.
    Hello,
    /// Who is there? With the access code asked for (a LAP).
    Inquiry([u8; 3]),
    /// The sender is: its class of device.
    Found([u8; 3]),
    /// What is your name?
    NameAsk,
    /// The sender's name, UTF-8.
    Name(&'a [u8]),
    /// The sender asks for a link.
    Page {
        /// Its class of device.
        class: [u8; 3],
        /// Its link manager's version.
        version: Version,
        /// Its features.
        features: [u8; 8],
    },
    /// The link is up.
    Accept {
        /// The answering side's version.
        version: Version,
        /// Its features.
        features: [u8; 8],
        /// It has become the link's master.
        master: bool,
    },
    /// No link, with the reason ([`crate::hci::error`]).
    Refuse(u8),
    /// The link is down, with the reason.
    Detach(u8),
    /// Data: whether it begins an L2CAP packet, and up to [`DATA_MAX`] bytes.
    Data {
        /// The first part of an L2CAP packet, else a later one.
        first: bool,
        /// The bytes.
        bytes: &'a [u8],
    },
    /// Are you there?
    Poll,
    /// The sender is.
    Alive,
    /// The sender's code for a pairing, 1 to 16 bytes.
    Pair(&'a [u8]),
    /// The codes are equal: the key both keep.
    Paired([u8; 16]),
    /// The key the sender kept from an earlier pairing.
    Key([u8; 16]),
    /// It is the one kept here too.
    KeyOk,
    /// The pairing or the key failed, with the reason.
    No(u8),
    /// Encryption on or off, please.
    Encrypt(bool),
    /// It is on or off now.
    EncryptIs(bool),
    /// Let us change master and slave.
    Role,
    /// The answer's status: 0, they have changed.
    RoleIs(u8),
    /// The sender's person is asked for the code of a pairing. No radio says so: it lets the other side's app tell the
    /// person what to enter, at the moment they have to.
    CodeAsked,
    /// The sender asks for a voice link beside the link's data. Its sound never crosses here: each side has it where
    /// its person hears and speaks.
    Voice,
    /// The answer's status ([`crate::hci::error`]): 0, the voice link is up.
    VoiceIs(u8),
    /// The voice link is down, with the reason; the link stays.
    VoiceEnd(u8),
}

/// The kinds' numbers.
mod kind {
    pub(super) const HELLO: u8 = 1;
    pub(super) const INQUIRY: u8 = 2;
    pub(super) const FOUND: u8 = 3;
    pub(super) const NAME_ASK: u8 = 4;
    pub(super) const NAME: u8 = 5;
    pub(super) const PAGE: u8 = 6;
    pub(super) const ACCEPT: u8 = 7;
    pub(super) const REFUSE: u8 = 8;
    pub(super) const DETACH: u8 = 9;
    pub(super) const DATA: u8 = 10;
    pub(super) const POLL: u8 = 11;
    pub(super) const ALIVE: u8 = 12;
    pub(super) const PAIR: u8 = 13;
    pub(super) const PAIRED: u8 = 14;
    pub(super) const KEY: u8 = 15;
    pub(super) const KEY_OK: u8 = 16;
    pub(super) const NO: u8 = 17;
    pub(super) const ENCRYPT: u8 = 18;
    pub(super) const ENCRYPT_IS: u8 = 19;
    pub(super) const ROLE: u8 = 20;
    pub(super) const ROLE_IS: u8 = 21;
    pub(super) const CODE_ASKED: u8 = 22;
    pub(super) const VOICE: u8 = 32;
    pub(super) const VOICE_IS: u8 = 33;
    pub(super) const VOICE_END: u8 = 34;
}

/// A frame.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Frame<'a> {
    /// The station it is for, or [`EVERYONE`].
    pub to: Address,
    /// The station it is from.
    pub from: Address,
    /// What it says.
    pub body: Body<'a>,
}

/// The bytes of a frame that is written.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Bytes {
    b: [u8; FRAME_MAX],
    n: usize,
}

impl Bytes {
    fn put(&mut self, bytes: &[u8]) {
        for &x in bytes {
            if let Some(at) = self.b.get_mut(self.n) {
                *at = x;
                self.n += 1;
            }
        }
    }
}

impl core::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.b.get(..self.n).unwrap_or(&[])
    }
}

impl Frame<'_> {
    /// The frame's bytes. Data, a name or a code longer than its kind may be is cut there.
    #[must_use]
    pub fn write(&self) -> Bytes {
        let mut o = Bytes {
            b: [0; FRAME_MAX],
            n: 0,
        };
        o.put(&[MARK, 0, 0, 0]);
        o.put(&self.to);
        o.put(&self.from);
        let kind = match self.body {
            Body::Hello => kind::HELLO,
            Body::Inquiry(lap) => {
                o.put(&lap);
                kind::INQUIRY
            }
            Body::Found(class) => {
                o.put(&class);
                kind::FOUND
            }
            Body::NameAsk => kind::NAME_ASK,
            Body::Name(name) => {
                o.put(name.get(..NAME_LEN).unwrap_or(name));
                kind::NAME
            }
            Body::Page {
                class,
                version,
                features,
            } => {
                o.put(&class);
                o.put(&version);
                o.put(&features);
                kind::PAGE
            }
            Body::Accept {
                version,
                features,
                master,
            } => {
                o.put(&version);
                o.put(&features);
                o.put(&[u8::from(master)]);
                kind::ACCEPT
            }
            Body::Refuse(reason) => {
                o.put(&[reason]);
                kind::REFUSE
            }
            Body::Detach(reason) => {
                o.put(&[reason]);
                kind::DETACH
            }
            Body::Data { first, bytes } => {
                o.put(&[if first { crate::hci::FIRST } else { crate::hci::LATER }]);
                o.put(bytes);
                kind::DATA
            }
            Body::Poll => kind::POLL,
            Body::Alive => kind::ALIVE,
            Body::Pair(code) => {
                o.put(code.get(..16).unwrap_or(code));
                kind::PAIR
            }
            Body::Paired(key) => {
                o.put(&key);
                kind::PAIRED
            }
            Body::Key(key) => {
                o.put(&key);
                kind::KEY
            }
            Body::KeyOk => kind::KEY_OK,
            Body::No(reason) => {
                o.put(&[reason]);
                kind::NO
            }
            Body::Encrypt(on) => {
                o.put(&[u8::from(on)]);
                kind::ENCRYPT
            }
            Body::EncryptIs(on) => {
                o.put(&[u8::from(on)]);
                kind::ENCRYPT_IS
            }
            Body::Role => kind::ROLE,
            Body::RoleIs(status) => {
                o.put(&[status]);
                kind::ROLE_IS
            }
            Body::CodeAsked => kind::CODE_ASKED,
            Body::Voice => kind::VOICE,
            Body::VoiceIs(status) => {
                o.put(&[status]);
                kind::VOICE_IS
            }
            Body::VoiceEnd(reason) => {
                o.put(&[reason]);
                kind::VOICE_END
            }
        };
        let [l, h] = ((o.n - 3) as u16).to_le_bytes();
        if let Some(head) = o.b.first_chunk_mut::<4>() {
            *head = [MARK, l, h, kind];
        }
        o
    }
}

/// The whole length of the frame that begins with `bytes`, once its length bytes are there; `None` too where no frame
/// begins.
#[must_use]
pub fn length(bytes: &[u8]) -> Option<usize> {
    let &[mark, l, h] = bytes.first_chunk::<3>()?;
    let n = 3 + usize::from(u16::from_le_bytes([l, h]));
    (mark == MARK && (HEAD..=FRAME_MAX).contains(&n)).then_some(n)
}

/// The stream's next byte `x` behind the `n` bytes of a frame already in `b`. Returns how many there are now: the frame
/// is whole when that is its [`length`], and the next begins with an `n` of 0. What cannot be a frame's beginning is
/// passed over.
#[must_use]
pub fn hear(b: &mut [u8; FRAME_MAX], n: usize, x: u8) -> usize {
    let mut n = n.min(FRAME_MAX - 1);
    if let Some(at) = b.get_mut(n) {
        *at = x;
    }
    n += 1;
    loop {
        let got = b.get(..n).unwrap_or(&[]);
        // a wrong beginning shows at its first byte or its third: the next mark behind it may begin the frame
        let wrong = match got {
            [] => false,
            [first, _, _] => *first != MARK || length(got).is_none(),
            [first, ..] => *first != MARK,
        };
        if !wrong {
            return n;
        }
        let next = got.iter().skip(1).position(|&x| x == MARK).map_or(n, |at| 1 + at);
        b.copy_within(next..n, 0);
        n -= next;
    }
}

/// The frame `bytes` are, all of one frame with its length; `None` for one of a kind not known here or cut short.
#[must_use]
pub fn read(bytes: &[u8]) -> Option<Frame<'_>> {
    if length(bytes)? != bytes.len() {
        return None;
    }
    let (kind, rest) = bytes.get(3..)?.split_first()?;
    let (to, rest) = rest.split_first_chunk::<6>()?;
    let (from, b) = rest.split_first_chunk::<6>()?;
    let one = || b.first().copied();
    let key = || b.first_chunk::<16>().copied();
    let lap = || b.first_chunk::<3>().copied();
    let version = |at: usize| b.get(at..)?.first_chunk::<5>().copied();
    let features = |at: usize| b.get(at..)?.first_chunk::<8>().copied();
    let body = match *kind {
        kind::HELLO => Body::Hello,
        kind::INQUIRY => Body::Inquiry(lap()?),
        kind::FOUND => Body::Found(lap()?),
        kind::NAME_ASK => Body::NameAsk,
        kind::NAME => Body::Name(b.get(..NAME_LEN).unwrap_or(b)),
        kind::PAGE => Body::Page {
            class: lap()?,
            version: version(3)?,
            features: features(8)?,
        },
        kind::ACCEPT => Body::Accept {
            version: version(0)?,
            features: features(5)?,
            master: *b.get(13)? != 0,
        },
        kind::REFUSE => Body::Refuse(one()?),
        kind::DETACH => Body::Detach(one()?),
        kind::DATA => Body::Data {
            first: one()? == crate::hci::FIRST,
            bytes: b.get(1..).filter(|d| d.len() <= DATA_MAX)?,
        },
        kind::POLL => Body::Poll,
        kind::ALIVE => Body::Alive,
        kind::PAIR => Body::Pair(Some(b).filter(|c| (1..=16).contains(&c.len()))?),
        kind::PAIRED => Body::Paired(key()?),
        kind::KEY => Body::Key(key()?),
        kind::KEY_OK => Body::KeyOk,
        kind::NO => Body::No(one()?),
        kind::ENCRYPT => Body::Encrypt(one()? != 0),
        kind::ENCRYPT_IS => Body::EncryptIs(one()? != 0),
        kind::ROLE => Body::Role,
        kind::ROLE_IS => Body::RoleIs(one()?),
        kind::CODE_ASKED => Body::CodeAsked,
        kind::VOICE => Body::Voice,
        kind::VOICE_IS => Body::VoiceIs(one()?),
        kind::VOICE_END => Body::VoiceEnd(one()?),
        _ => return None,
    };
    Some(Frame {
        to: *to,
        from: *from,
        body,
    })
}

/// The time `bytes` bytes of data take on the air with the answer's slot, in microseconds: in DH1, DH3 or DH5, the
/// smallest that holds them \[C:doc: part B, 4.4.3: 27, 183 and 339 bytes in 1, 3 and 5 slots\].
#[must_use]
pub const fn air_us(bytes: usize) -> u64 {
    let slots = match bytes {
        0..=27 => 2,
        28..=183 => 4,
        _ => 6,
    };
    slots * crate::hci::SLOT_US
}
