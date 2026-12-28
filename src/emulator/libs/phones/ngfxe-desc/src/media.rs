// SPDX-License-Identifier: MPL-2.0

//! Media: the stores a node's contents live in, and where each one's contents come from.
//!
//! **A node's media** ([`of`], [`NodeMedium`]) are read off its parts' roles ([`Role::medium`]), so no node literal
//! writes them and no digest moves: a flash interface's NOR (`nor`), a NAND (`nand`), a card socket (`mmc`), each once,
//! in part order. With the node's id, a slot is a media-set key (`upp.nor`; the 6230's `tiku.nor`, `tiku.nand`,
//! `tiku.mmc`). Every UPP board has one medium, the NOR at chip select 0; further media are laid by the factory or
//! given by the person, never taken from the image a run is given.
//!
//! **The sketches' slots** ([`MediaSlot`]) are frozen vocabulary no machine reads: a Communicator's modem NOR and
//! application-engine DiskOnChip, each laid from another image of the build set; a DCT-3 phone's EEPROM records in a
//! flash window and its DSP's mask ROM, which no build carries. A BB5 phone's partitions sit behind a table of
//! contents, a layout on a store, never a slot. A media set (the session's map from `node.slot` to a source) must
//! supply each slot. [`Node`] and [`Board`](crate::board::Board) have no field for them, so a sketch board's slots are
//! statics beside it.

use crate::digest::{DigestRecord, DigestWriter, Key, digest_record};
use crate::fact::{Ev, Fact};
use crate::node::Node;
use crate::part::{Attach, Part, Role};
use crate::product::ImageRole;

/// The slot names of a node's media ([`Role::medium`]).
pub mod slot {
    /// A flash interface's NOR, where a build's image is laid.
    pub const NOR: &str = "nor";
    /// A NAND behind its interface or an adapter, whose first boot formats and fills it; a DiskOnChip.
    pub const NAND: &str = "nand";
    /// A memory card socket: the person's card.
    pub const MMC: &str = "mmc";
}

/// One of a node's media ([`of`]).
#[derive(Clone, Copy, Debug)]
pub struct NodeMedium {
    /// Its slot name ([`slot`]); with the node's id, its media-set key (`tiku.nand`).
    pub name: &'static str,
    /// The part holding it.
    pub part: &'static Part,
    /// Where its contents come from.
    pub source: MediaSource,
}

impl Role {
    /// The medium a point of this role holds (its [`slot`] and source), or `None`: a flash interface's NOR, laid from
    /// the build's MCU image; a NAND interface's NAND ([`MediaSource::Laid`]); a card socket's card
    /// ([`MediaSource::Handset`]).
    #[must_use]
    pub const fn medium(&self) -> Option<(&'static str, MediaSource)> {
        match self {
            Role::Flash => Some((slot::NOR, MediaSource::Build(ImageRole::Mcu))),
            Role::Nand => Some((slot::NAND, MediaSource::Laid)),
            Role::Card => Some((slot::MMC, MediaSource::Handset)),
            _ => None,
        }
    }
}

/// A node's media in part order, from its parts' roles ([`Role::medium`]); each slot once, from its first part. A UPP
/// node has its NOR alone.
pub fn of(node: &'static Node) -> impl Iterator<Item = NodeMedium> {
    let roles = move || node.parts.iter().copied().flat_map(|p| p.roles().map(move |r| (p, r)));
    roles().enumerate().filter_map(move |(i, (part, role))| {
        let (slot, source) = role.medium()?;
        let first = !roles().take(i).any(|(_, r)| r.medium().is_some_and(|(s, _)| s == slot));
        first.then_some(NodeMedium {
            name: slot,
            part,
            source,
        })
    })
}

/// The slots the factory lays beside the board's main image, in node and part order. A person's removable
/// card never travels with the factory's image.
pub fn laid_on(board: &crate::Board) -> impl Iterator<Item = &'static str> {
    board
        .nodes
        .iter()
        .copied()
        .flat_map(of)
        .filter(|m| m.source == MediaSource::Laid)
        .map(|m| m.name)
}

/// The slots of [`laid_on`] that a node of the board starts from, each with its node's id: the node's only medium, with no
/// image of the build beside it (a DiskOnChip). A board whose slot of these is erased starts nothing there; one that a first
/// boot formats is not among them.
pub fn started_from(board: &crate::Board) -> impl Iterator<Item = (&'static str, &'static str)> {
    let starts = |n: &&'static Node| !of(n).any(|m| matches!(m.source, MediaSource::Build(_)));
    board
        .nodes
        .iter()
        .copied()
        .filter(starts)
        .flat_map(|n| of(n).map(move |m| (n, m)))
        .filter(|(_, m)| m.source == MediaSource::Laid)
        .map(|(n, m)| (n.id, m.name))
}

/// What a media slot is made of.
#[derive(Clone, Copy, Debug)]
pub enum MediaKind {
    /// Board parts' storage, in address order: one NOR, four NOR dies laid in flash order, a DiskOnChip. For a
    /// multi-die package, its non-volatile die.
    Parts(&'static [&'static Part]),
    /// A window of another slot, `bytes` from byte `offset` (the DCT-3 EEPROM records in the flash).
    Region {
        /// The slot it is a window of.
        of: &'static MediaSlot,
        /// Byte offset in that slot.
        offset: Fact<u32>,
        /// Size in bytes.
        bytes: Fact<u32>,
    },
    /// Memory on the die (the DCT-3 DSP's mask ROM).
    OnDie {
        /// Size in bytes.
        bytes: Fact<u32>,
    },
    /// A removable card in a socket (MMC, microSD).
    Card {
        /// Where the socket attaches on the node.
        at: Attach,
    },
}

/// Where a medium's contents come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaSource {
    /// Laid from this image of the build set, then kept per handset as the phone writes it.
    Build(ImageRole),
    /// Laid by the factory's procedure, not from one image (the NAND the first boot formats and fills), then kept per
    /// handset; erased until laid.
    Laid,
    /// Per handset from the start (L10), kept in the phone folder: a unit's EEPROM records, a memory card.
    Handset,
    /// Supplied by the person, never written by the phone: bytes no build carries (a DSP mask-ROM dump).
    User,
}

/// A media slot of a node.
#[derive(Clone, Copy, Debug)]
pub struct MediaSlot {
    /// Its name on its node (`"nor"`, `"nand"`, `"eeprom"`, `"dsp.rom"`, `"card"`); with the node's id, its media-set
    /// key (`"cmt.nor"`; a DSP's ROM is `"<slot path>.rom"`, e.g. `mad.dsp.rom`, by the catalogue's `dsp::rom_medium`).
    pub name: &'static str,
    /// The node whose contents it holds.
    pub node: &'static Node,
    /// What it is made of.
    pub kind: MediaKind,
    /// Where its contents come from.
    pub source: MediaSource,
    /// How the slot is known.
    pub ev: Ev,
}

// The machine digest's entries (`crate::digest`). A board without media writes none, so one that carries media moves
// no other board.

/// Another slot by reference: its node's id and name.
fn slot_ref(w: &mut DigestWriter<'_>, slot: &MediaSlot) {
    w.record(Key::Name("of"), |w| {
        w.text(Key::Name("node"), slot.node.id);
        w.text(Key::Name("slot"), slot.name);
    });
}

impl DigestRecord for MediaKind {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            MediaKind::Parts(parts) => {
                w.variant("parts");
                w.field("parts", parts);
            }
            MediaKind::Region { of, offset, bytes } => {
                w.variant("region");
                slot_ref(w, of);
                w.field("offset", offset);
                w.field("bytes", bytes);
            }
            MediaKind::OnDie { bytes } => {
                w.variant("on-die");
                w.field("bytes", bytes);
            }
            MediaKind::Card { at } => {
                w.variant("card");
                w.field("at", at);
            }
        }
    }
}

impl DigestRecord for MediaSource {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            MediaSource::Build(role) => {
                w.variant("build");
                role.entries(w);
            }
            MediaSource::Laid => w.variant("laid"),
            MediaSource::Handset => w.variant("handset"),
            MediaSource::User => w.variant("user"),
        }
    }
}

/// A slot: its name, its node's id, its kind and its source.
impl DigestRecord for MediaSlot {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let MediaSlot {
            name,
            node,
            kind,
            source,
            ev: _,
        } = self;
        w.field("name", name);
        w.text(Key::Name("node"), node.id);
        w.field("kind", kind);
        w.field("source", source);
    }
}

digest_record!(MediaKind, MediaSource, MediaSlot);
