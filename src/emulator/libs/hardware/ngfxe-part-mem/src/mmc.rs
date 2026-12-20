// SPDX-License-Identifier: MPL-2.0

//! A MultiMediaCard on one data line: its states, registers and commands, as the MultiMediaCard system specification 3.1
//! has them, over its sectors ([`ngfxe_card::Image`]). What the bus carries, and when, is the host's
//! (`ngfxe_ip_wd2::mmc` on TIKU's die).
//!
//! The commands answered are the basic ones (0 to 3, 7, 9, 10, 12, 13, 15), the block reads (16 to 18, 23), the block
//! writes (24, 25), the erase (35, 36, 38) and the lock (42). Any other is illegal: no answer, and the next one says so.
//! The 6230's driver (05.50) starts a card with 0, 1, 2, 3, 9, 7 and 13, wants sectors of 512 bytes and the classes for
//! writes and for erases, counts its blocks with 23 from specification 3 on, and locks with 42 \[C:fw\].
//!
//! Command 7 to an address not the card's own, 0 among them, goes unanswered, and a selected card goes back to stand-by:
//! the specification's command 7 is answered "only from the selected card", and "address 0 deselects all". The 7610's
//! driver deselects so after a read that failed, asking for a status word \[C:run\]: its port's time-out is the phone's
//! too.
//!
//! Chosen \[S\]: the registers' identity (no maker's: [`CID`]), 2.7 to 3.6 V, ready at the first 1, no write
//! protection, an erase to zeros. A card with a password is locked from its power-up on.
//!
//! The sectors as the session laid them are kept beside the sectors as they are ([`MmcCard::laid`]); the two share what did
//! not change. The `mmc.medium` section ([`Medium`]) has the pieces that differ, as the NOR's has its chunks, and the laid
//! card's digest as a fact, so a load onto another card is refused.

use alloc::format;
use alloc::vec::Vec;

use ngfxe_card::{Image, PASSWORD_MAX, PIECE, SECTOR, geometry};
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Visit, Visitor};

/// The `mmc.card` section's version.
pub const CARD_STATE_VERSION: u32 = 1;
/// The card's registers and state.
pub const CARD_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", "card", CARD_STATE_VERSION);
/// The `mmc.medium` section's version.
pub const MEDIUM_STATE_VERSION: u32 = 1;
/// The card's sectors and password ([`Medium`]).
pub const MEDIUM_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", "medium", MEDIUM_STATE_VERSION);

/// The card's states (the status's `CURRENT_STATE`).
pub mod state {
    /// Idle: after power-up and command 0.
    pub const IDLE: u8 = 0;
    /// Ready: its voltage agreed.
    pub const READY: u8 = 1;
    /// Identification: its identity sent.
    pub const IDENT: u8 = 2;
    /// Stand-by: it has an address.
    pub const STBY: u8 = 3;
    /// Transfer: selected.
    pub const TRAN: u8 = 4;
    /// Sending data.
    pub const DATA: u8 = 5;
    /// Receiving data.
    pub const RCV: u8 = 6;
    /// Inactive until its power goes.
    pub const INACTIVE: u8 = 15;
}

/// The status word's bits.
pub mod status {
    /// An address past the card's end.
    pub const OUT_OF_RANGE: u32 = 1 << 31;
    /// An address that is no block's start.
    pub const ADDRESS_ERROR: u32 = 1 << 30;
    /// A block length it does not take.
    pub const BLOCK_LEN_ERROR: u32 = 1 << 29;
    /// An erase's commands out of order.
    pub const ERASE_SEQ_ERROR: u32 = 1 << 28;
    /// An erase's last group before its first.
    pub const ERASE_PARAM: u32 = 1 << 27;
    /// Locked by its password.
    pub const LOCKED: u32 = 1 << 25;
    /// A lock or unlock that failed.
    pub const LOCK_FAILED: u32 = 1 << 24;
    /// A command not legal in its state.
    pub const ILLEGAL_COMMAND: u32 = 1 << 22;
    /// Ready for data.
    pub const READY_FOR_DATA: u32 = 1 << 8;
}

/// The voltages it runs at, 2.7 to 3.6 V, and that it is ready: command 1's answer.
pub const OCR: u32 = 0x80FF_8000;

/// Its identity, without the checksum: maker 0, application `ng`, product `NGFXE `, revision 1.0, serial number 1,
/// made 1/2004 \[S\].
pub const CID: [u32; 4] = [0x006E_674E, 0x4746_5845, 0x2010_0000, 0x0001_1700];

/// The sectors an erase takes at once: the register's group of 32 \[S\].
const ERASE_GROUP: u32 = 32;

/// What a card answers a command with.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// The status word (R1).
    Status(u32),
    /// The operating conditions (R3).
    Conditions(u32),
    /// A register of 128 bits, its top word first, its checksum and end bit in place (R2).
    Register([u32; 4]),
}

/// What the lock command's first byte asks for.
mod lock {
    pub(super) const SET: u8 = 1 << 0;
    pub(super) const CLEAR: u8 = 1 << 1;
    pub(super) const LOCK: u8 = 1 << 2;
    pub(super) const ERASE: u8 = 1 << 3;
}

/// What the next data blocks are.
mod transfer {
    pub(super) const NONE: u8 = 0;
    pub(super) const ONE: u8 = 1;
    /// Blocks until the stop command.
    pub(super) const OPEN: u8 = 2;
    /// As many as command 23 said.
    pub(super) const COUNTED: u8 = 3;
    /// The lock command's.
    pub(super) const LOCK: u8 = 4;
}

/// A card.
#[derive(Visit, Clone, Debug)]
pub struct MmcCard {
    /// The sectors and the password, as they are: the `mmc.medium` section's.
    #[skip(wiring)]
    now: Image,
    /// As the session laid them.
    #[skip(wiring)]
    laid: Image,
    /// [`MmcCard::laid`]'s digest.
    #[skip(derived)]
    laid_digest: u64,
    /// The card-specific data register, from its size.
    #[skip(derived)]
    csd: [u32; 4],
    /// How often the sectors or the password changed since the card was built, a load once.
    #[skip(transient)]
    changes: u64,
    /// Whether its supply is on.
    #[state]
    powered: bool,
    /// Its state ([`state`]).
    #[state]
    state: u8,
    /// Its address, 0 before it has one.
    #[state]
    rca: u16,
    /// The error bits its next status carries.
    #[state]
    errors: u32,
    /// Whether its password locks it.
    #[state]
    locked: bool,
    /// The block length (command 16).
    #[state]
    block_len: u32,
    /// What the next blocks are ([`transfer`]).
    #[state]
    transfer: u8,
    /// The blocks command 23 said, for the next transfer or left of this one.
    #[state]
    blocks: u32,
    /// The transfer's next sector.
    #[state]
    next: u32,
    /// The erase's first and last sector; [`u32::MAX`] where not given.
    #[state]
    erase: [u32; 2],
    /// Commands it was given.
    #[state]
    pub n_commands: u64,
    /// Commands it did not answer.
    #[state]
    pub n_unanswered: u64,
    /// Sectors read.
    #[state]
    pub n_read: u64,
    /// Sectors written.
    #[state]
    pub n_written: u64,
}

/// The register of `words` with its checksum (CRC-7 over the first 15 bytes) and end bit.
#[must_use]
pub fn with_crc(mut words: [u32; 4]) -> [u32; 4] {
    let mut crc = 0u8;
    for k in 0..120 {
        let bit = (words[k / 32] >> (31 - k % 32)) & 1;
        let top = (crc >> 6) & 1;
        crc = (crc << 1) & 0x7F;
        if u32::from(top) != bit {
            crc ^= 0x09;
        }
    }
    words[3] = (words[3] & 0xFFFF_FF00) | u32::from(crc) << 1 | 1;
    words
}

/// The card-specific data register of a card of `sectors` \[S: the timings and currents of a card of its day\].
#[must_use]
pub fn csd(sectors: u32) -> [u32; 4] {
    let (c, mult) = geometry(sectors).map_or((0, 0), |g| (u32::from(g.c_size), u32::from(g.mult)));
    // structure 1.2, specification 3, 1 ms access, 20 MHz
    let top = 2 << 30 | 3 << 26 | 0x0E << 16 | 0x2A;
    // the classes 0, 2, 4, 5 and 7, blocks of 512 bytes
    let second = 0x0B5 << 20 | 9 << 16 | c >> 2;
    // the size, 35 to 45 mA, the multiplier, erase groups of 32 blocks
    let third = (c & 3) << 30 | 0b101_101_101_101 << 18 | mult << 15 | 31 << 10;
    // a write four times a read, blocks of 512 bytes
    let last = 2 << 26 | 9 << 22;
    with_crc([top, second, third, last])
}

impl MmcCard {
    /// The card with the sectors `laid`, its supply off.
    #[must_use]
    pub fn new(laid: Image) -> MmcCard {
        MmcCard {
            laid_digest: laid.digest(),
            csd: csd(laid.sectors()),
            now: laid.clone(),
            laid,
            changes: 0,
            powered: false,
            state: state::IDLE,
            rca: 0,
            errors: 0,
            locked: false,
            block_len: SECTOR as u32,
            transfer: transfer::NONE,
            blocks: 0,
            next: 0,
            erase: [u32::MAX; 2],
            n_commands: 0,
            n_unanswered: 0,
            n_read: 0,
            n_written: 0,
        }
    }

    /// The card's sectors and password as they are.
    #[must_use]
    pub fn image(&self) -> &Image {
        &self.now
    }

    /// The card as the session laid it.
    #[must_use]
    pub fn laid(&self) -> &Image {
        &self.laid
    }

    /// A number that is another after each change of [`MmcCard::image`].
    #[must_use]
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Its supply as it is now: off, it forgets all but its sectors and password.
    pub fn supply(&mut self, on: bool) {
        if self.powered != on {
            self.powered = on;
            self.restart();
        }
    }

    /// The state after power-up.
    fn restart(&mut self) {
        self.state = state::IDLE;
        self.rca = 0;
        self.errors = 0;
        self.locked = !self.now.password().is_empty();
        self.block_len = SECTOR as u32;
        self.end_transfer();
        self.erase = [u32::MAX; 2];
    }

    fn end_transfer(&mut self) {
        self.transfer = transfer::NONE;
        self.blocks = 0;
    }

    /// The status for the command being answered, in the state it came in; the errors are told once.
    fn status(&mut self, state: u8) -> Answer {
        let errors = core::mem::take(&mut self.errors);
        let locked = if self.locked { status::LOCKED } else { 0 };
        Answer::Status(errors | locked | u32::from(state) << 9 | status::READY_FOR_DATA)
    }

    /// The sector at the byte address `at`, with the error noted where it is none of the card's.
    fn sector_at(&mut self, at: u32) -> Option<u32> {
        let n = at / SECTOR as u32;
        if !at.is_multiple_of(SECTOR as u32) {
            self.errors |= status::ADDRESS_ERROR;
        } else if n >= self.now.sectors() {
            self.errors |= status::OUT_OF_RANGE;
        } else if self.block_len != SECTOR as u32 {
            self.errors |= status::BLOCK_LEN_ERROR;
        } else {
            return Some(n);
        }
        None
    }

    /// Command `index` with `arg`: its answer, or `None` where the card keeps silent.
    pub fn command(&mut self, index: u8, arg: u32) -> Option<Answer> {
        self.n_commands += 1;
        let answer = if self.powered && self.state != state::INACTIVE {
            self.answer(index, arg)
        } else {
            None
        };
        if answer.is_none() && index != 0 {
            self.n_unanswered += 1;
        }
        answer
    }

    fn answer(&mut self, index: u8, arg: u32) -> Option<Answer> {
        use state::{DATA, IDENT, IDLE, RCV, READY, STBY, TRAN};
        let was = self.state;
        let mine = self.rca != 0 && arg >> 16 == u32::from(self.rca);
        // locked, only the basic commands, the block length and the lock's own
        if self.locked && matches!(index, 17 | 18 | 23..=25 | 35 | 36 | 38) {
            self.errors |= status::ILLEGAL_COMMAND;
            return None;
        }
        if !matches!(index, 17 | 18 | 24 | 25) && matches!(was, TRAN) {
            // a count holds for the command that follows it alone
            self.end_transfer();
        }
        match (index, was) {
            (0, _) => {
                self.restart();
                return None;
            }
            (1, IDLE) => {
                self.state = READY;
                return Some(Answer::Conditions(OCR));
            }
            (2, READY) => {
                self.state = IDENT;
                return Some(Answer::Register(with_crc(CID)));
            }
            (3, IDENT) => {
                self.rca = (arg >> 16) as u16;
                self.state = STBY;
            }
            (7, STBY) if mine => self.state = TRAN,
            (7, TRAN | DATA) if !mine => {
                self.end_transfer();
                self.state = STBY;
                return None;
            }
            // another card's, or none's: not this one's to answer
            (7 | 9 | 10 | 13 | 15, STBY..=RCV) if !mine => return None,
            (9, STBY) => return Some(Answer::Register(self.csd)),
            (10, STBY) => return Some(Answer::Register(with_crc(CID))),
            (12, DATA | RCV) => {
                self.end_transfer();
                self.state = TRAN;
            }
            (13, STBY..=RCV) => {}
            (15, STBY..=RCV) => {
                self.state = state::INACTIVE;
                return None;
            }
            (16, TRAN) => {
                if (1..=SECTOR as u32).contains(&arg) {
                    self.block_len = arg;
                } else {
                    self.errors |= status::BLOCK_LEN_ERROR;
                }
            }
            (23, TRAN) => self.blocks = arg & 0xFFFF,
            (17 | 18 | 24 | 25, TRAN) => {
                let counted = core::mem::take(&mut self.blocks);
                if let Some(n) = self.sector_at(arg) {
                    self.next = n;
                    (self.transfer, self.blocks) = match (index, counted) {
                        (17 | 24, _) => (transfer::ONE, 1),
                        (_, 0) => (transfer::OPEN, 0),
                        (_, c) => (transfer::COUNTED, c),
                    };
                    self.state = if index < 24 { DATA } else { RCV };
                }
            }
            (35 | 36, TRAN) => {
                if let Some(n) = self.sector_at(arg) {
                    self.erase[usize::from(index - 35)] = n;
                }
            }
            (38, TRAN) => self.erase_groups(),
            (42, TRAN) => {
                self.transfer = transfer::LOCK;
                self.blocks = 1;
                self.state = RCV;
            }
            _ => {
                self.errors |= status::ILLEGAL_COMMAND;
                return None;
            }
        }
        Some(self.status(was))
    }

    /// The erase's groups, to zeros.
    fn erase_groups(&mut self) {
        let [first, last] = core::mem::replace(&mut self.erase, [u32::MAX; 2]);
        if first == u32::MAX || last == u32::MAX {
            self.errors |= status::ERASE_SEQ_ERROR;
        } else if first > last {
            self.errors |= status::ERASE_PARAM;
        } else {
            let end = (last / ERASE_GROUP + 1) * ERASE_GROUP;
            for n in first / ERASE_GROUP * ERASE_GROUP..end.min(self.now.sectors()) {
                self.now.write(n, &[0; SECTOR]);
            }
            self.changes += 1;
        }
    }

    /// The block length its data has now, bytes.
    #[must_use]
    pub fn block_len(&self) -> u32 {
        self.block_len
    }

    /// After a block: the transfer's next, or its end.
    fn block_done(&mut self) {
        self.next += 1;
        if self.transfer != transfer::OPEN {
            self.blocks -= 1;
            if self.blocks == 0 {
                self.end_transfer();
                self.state = state::TRAN;
            }
        }
    }

    /// The next block of the read under way; `None` where none is, or it is past the card's end (the next status says so).
    pub fn read_block(&mut self) -> Option<[u8; SECTOR]> {
        if !self.powered || self.state != state::DATA {
            return None;
        }
        let Some(b) = self.now.sector(self.next).copied() else {
            self.errors |= status::OUT_OF_RANGE;
            return None;
        };
        self.n_read += 1;
        self.block_done();
        Some(b)
    }

    /// The next block of the write under way, or the lock command's; `false` where the card takes none.
    pub fn write_block(&mut self, block: &[u8]) -> bool {
        if !self.powered || self.state != state::RCV || block.len() != self.block_len as usize {
            return false;
        }
        if self.transfer == transfer::LOCK {
            self.end_transfer();
            self.state = state::TRAN;
            if !self.lock(block) {
                self.errors |= status::LOCK_FAILED;
            }
            return true;
        }
        let Ok(sector) = <&[u8; SECTOR]>::try_from(block) else {
            return false;
        };
        if !self.now.write(self.next, sector) {
            self.errors |= status::OUT_OF_RANGE;
            return false;
        }
        self.n_written += 1;
        self.changes += 1;
        self.block_done();
        true
    }

    /// The lock command's block: what to do, the password's length, the password (the old one first, where a new one
    /// replaces it). Whether it was done.
    fn lock(&mut self, block: &[u8]) -> bool {
        let Some((&what, rest)) = block.split_first() else {
            return false;
        };
        if what & lock::ERASE != 0 {
            // the card emptied, for a password forgotten: only of a locked card, alone
            if what != lock::ERASE || !self.locked {
                return false;
            }
            if let Ok(blank) = Image::blank(self.now.sectors()) {
                self.now = blank;
            }
            self.changes += 1;
            self.locked = false;
            return true;
        }
        let Some((&len, given)) = rest.split_first() else {
            return false;
        };
        let Some(given) = given.get(..usize::from(len)) else {
            return false;
        };
        let has = self.now.password();
        if what & lock::SET != 0 {
            let Some(new) = given
                .strip_prefix(has)
                .filter(|n| (1..=PASSWORD_MAX).contains(&n.len()))
            else {
                return false;
            };
            if !self.now.set_password(new) {
                return false;
            }
            self.changes += 1;
            self.locked |= what & lock::LOCK != 0;
            return true;
        }
        if has.is_empty() || given != has {
            return false;
        }
        if what & lock::CLEAR != 0 {
            self.now.set_password(&[]);
            self.changes += 1;
            self.locked = false;
        } else {
            self.locked = what & lock::LOCK != 0;
        }
        true
    }

    /// The `mmc.medium` section.
    pub fn medium(&mut self) -> Medium<'_> {
        Medium(self)
    }
}

/// A card's sectors and password as the `mmc.medium` section: the laid card as facts (its sectors, its digest), the
/// password, then the pieces that differ from it, each by its number and bytes. A load lays the laid card back, then the
/// pieces.
#[derive(Debug)]
pub struct Medium<'a>(&'a mut MmcCard);

impl Visit for Medium<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let c = &mut *self.0;
        v.field("card.sectors");
        v.same_u32(c.laid.sectors(), "the memory card's size");
        v.field("card.laid");
        v.same_u64(c.laid_digest, "the memory card as laid");
        if !v.ok() {
            return;
        }
        let mut len = c.now.password().len() as u8;
        let mut password = [0; PASSWORD_MAX];
        password[..usize::from(len)].copy_from_slice(c.now.password());
        v.field("card.password_len");
        v.u8(&mut len);
        v.field("card.password");
        v.bytes(&mut password);
        let pieces: Vec<u32> = c.now.changed(&c.laid).collect();
        let mut count = pieces.len() as u32;
        v.field("card.pieces");
        v.u32(&mut count);
        if !v.loading() {
            for n in pieces {
                save_piece(&c.now, n, v);
            }
            return;
        }
        if !v.ok() {
            return;
        }
        let mut now = c.laid.clone();
        let mut fits = password.get(..usize::from(len)).is_some_and(|p| now.set_password(p));
        for _ in 0..count {
            fits &= load_piece(&mut now, v);
            if !v.ok() {
                return;
            }
            if !fits {
                break;
            }
        }
        if !fits {
            let why = format!("{}: a piece or a password no memory card of this size has", v.section());
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        c.now = now;
        c.changes += 1;
    }
}

/// A piece of `now` by its number and bytes. Apart from the visit, whose frame would hold every piece's copy.
#[inline(never)]
fn save_piece(now: &Image, mut n: u32, v: &mut dyn Visitor) {
    v.field("card.piece");
    v.u32(&mut n);
    v.field("card.bytes");
    v.bytes(&mut now.piece(n));
}

/// The next piece laid in `now`; false where the card has none of that number. Apart for the same reason.
#[inline(never)]
fn load_piece(now: &mut Image, v: &mut dyn Visitor) -> bool {
    let (mut n, mut piece) = (0, [0; PIECE]);
    v.u32(&mut n);
    v.bytes(&mut piece);
    v.ok() && now.lay(n, &piece)
}

/// The card a `mmc.medium` section was saved over, read without a machine: its sectors and its digest. The section is a file's:
/// any bytes are taken.
#[must_use]
pub fn laid_in(section: &[u8]) -> Option<(u32, u64)> {
    let (sectors, rest) = section.split_first_chunk()?;
    Some((u32::from_le_bytes(*sectors), u64::from_le_bytes(*rest.first_chunk()?)))
}

/// The card a `mmc.medium` section holds, read without a machine: `laid` with the section's password and pieces over it; `None`
/// where the section is cut short or was saved over another card. The section is a file's: any bytes are taken.
#[must_use]
pub fn card_in(section: &[u8], laid: &Image) -> Option<Image> {
    if laid_in(section)? != (laid.sectors(), laid.digest()) {
        return None;
    }
    let (len, rest) = section.get(12..)?.split_first()?;
    let (password, rest) = rest.split_first_chunk::<PASSWORD_MAX>()?;
    let (count, mut rest) = rest.split_first_chunk()?;
    let mut now = laid.clone();
    if !now.set_password(password.get(..usize::from(*len))?) {
        return None;
    }
    for _ in 0..u32::from_le_bytes(*count) {
        let (n, after) = rest.split_first_chunk()?;
        let (piece, after) = after.split_first_chunk::<PIECE>()?;
        if !now.lay(u32::from_le_bytes(*n), piece) {
            return None;
        }
        rest = after;
    }
    Some(now)
}
