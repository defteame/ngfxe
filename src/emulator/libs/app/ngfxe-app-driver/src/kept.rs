// SPDX-License-Identifier: MPL-2.0

//! What a running phone keeps: the medium its folder saves, and the machine behaviour a kept phone is judged by (which
//! machine behaviour wrote a kept state is the shell's, `ngfxe_app_shell::kept`).

use std::borrow::Cow;

use ngfxe_app_model::folder::PhoneRecord;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::inputs::InputWhy;
use ngfxe_emu_session::open::media::{MMC, SIM};

/// The medium a kept phone saves (its die): the running phone's first, as the session reads it (through `PhoneIo`'s
/// read side, never a node); a phone's folder keeps one medium (`upp.nor` on the UPP boards). Whole, since the kept
/// state compares it block by block with what it wrote last: the view's slice where the medium is in memory (the NOR's
/// die), else a copy read through the view; empty when the phone has no medium or it cannot be read.
#[must_use]
pub fn medium(s: &ngfxe_emu_session::Session) -> Cow<'_, [u8]> {
    s.media()
        .into_iter()
        .next()
        .and_then(|(_, m)| m.whole().ok())
        .unwrap_or_default()
}

/// The slot's own name of a NAND, and the last part of the name of the file it is kept in beside the die (`upp.nand`).
pub(crate) const NAND: &str = "nand";

/// What a medium's slot (`tiku.nand`) is called on its node.
fn own(slot: &str) -> &str {
    slot.rsplit_once('.').map_or(slot, |(_, own)| own)
}

/// The phone's NAND, whole, beside the die [`medium`] gives (the 6230's, which has its Gallery in it); empty for a phone
/// that has none, and for one with a DiskOnChip, whose file is added to (`Beside`).
#[must_use]
pub fn nand(s: &ngfxe_emu_session::Session) -> Cow<'_, [u8]> {
    s.media()
        .into_iter()
        .skip(1)
        .find(|(slot, m)| own(&slot.0) == NAND && !by_its_file(m))
        .and_then(|(_, m)| m.whole().ok())
        .unwrap_or_default()
}

/// Takes a file, by its path in storage.
#[cfg(target_arch = "wasm32")]
pub(crate) type Give<'a> = dyn FnMut(&str, &[u8]) -> Result<(), String> + 'a;

/// Each memory a phone's folder keeps, whole, as the session `s` holds it now, given to `give` by its file beside the kept
/// die `die_path`: the die first, then what lies beside it (the 6230's NAND, the 9500's DiskOnChip), the memory card that
/// is in and the SIM card.
///
/// # Errors
/// The memory that does not read, by its slot (the rest without it would be another phone), or `give`'s words.
#[cfg(target_arch = "wasm32")]
pub(crate) fn whole(s: &ngfxe_emu_session::Session, die_path: &str, give: &mut Give<'_>) -> Result<(), String> {
    use ngfxe_emu_session::open::media::{MMC, beside};
    let mut die = true;
    for (slot, m) in s.media() {
        // its file is made from what the machine holds, below
        if by_its_file(&m) {
            continue;
        }
        let bytes = m
            .whole()
            .map_err(|e| format!("its memory ({}) did not read: {e}", own(&slot.0)))?;
        if core::mem::take(&mut die) {
            give(die_path, &bytes)?;
        } else {
            give(&beside(die_path, own(&slot.0)), &bytes)?;
        }
    }
    if die {
        return Err("it has no memory that reads".to_owned());
    }
    if let Some(disk) = s.disk() {
        give(&beside(die_path, NAND), &disk.to_file())?;
    }
    if let Some(card) = s.memory_card() {
        give(&beside(die_path, MMC), &card.to_file())?;
    }
    card(s, die_path).map_or(Ok(()), |(path, b)| give(&path, &b))
}

/// The machine-behaviour number a kept phone is judged by: its board's node kind's
/// (`ngfxe_emu_session::behaviour_of_board`), read off its image's facts; the reference boards'
/// (`ngfxe_emu_session::MACHINE_BEHAVIOUR`) where the image names no board this build registers (an unidentified image
/// cannot run here either way).
#[must_use]
pub fn behaviour_of(img: Option<&ngfxe_app_shell::image::PhoneImage>) -> u32 {
    img.and_then(|i| i.machine.as_ref())
        .and_then(|m| ngfxe_emu_session::behaviour_of_board(&m.board_id))
        .unwrap_or(ngfxe_emu_session::MACHINE_BEHAVIOUR)
}

/// Whether a phone of `img` kept under a machine-behaviour number goes on unasked: under its board's of today
/// ([`behaviour_of`]), or an earlier one the board's phones go on from (`ngfxe_emu_session::goes_on_board`).
pub(crate) fn goes_on(img: Option<&ngfxe_app_shell::image::PhoneImage>) -> impl Fn(u32) -> bool {
    let ours = behaviour_of(img);
    let board = img.and_then(|i| i.machine.as_ref()).map(|m| &*m.board_id);
    move |saved| saved == ours || board.is_some_and(|b| ngfxe_emu_session::goes_on_board(b, saved))
}

/// The SIM card's contents, with the file they are kept in beside the kept die `die_path` by the session's rule for what
/// lies beside a die (`ngfxe_emu_session::open::media::beside`: `upp.sim` beside `upp.nor`); `None` with no card. They are
/// small, and go into each write of the kept state whole, with the clock.
#[must_use]
pub(crate) fn card(s: &ngfxe_emu_session::Session, die_path: &str) -> Option<(String, Vec<u8>)> {
    use ngfxe_emu_session::open::media::beside;
    s.sim_card().map(|c| (beside(die_path, SIM), c))
}

/// What a phone that keeps its state is refused for when nothing says whether it has a memory of its own: it would start
/// from its image and write that over it.
pub(crate) const MEMORY_UNREAD: &str = "This phone's memory can't be read now, so it wasn't started and nothing was \
                                        changed. Start it again in a moment.";

/// What a phone that keeps its state is refused for when its card's file is there and cannot be read: its first kept state
/// would write a new card over it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const CARD_UNREAD: &str = "This phone's SIM card can't be read now, so it wasn't started and nothing was \
                                      changed. Another program may have its file open. Start it again in a moment.";
#[cfg(target_arch = "wasm32")]
pub(crate) const CARD_UNREAD: &str = "This phone's SIM card can't be read now, so it wasn't started and nothing was \
                                      changed. Start it again in a moment.";

/// What a phone is refused for when its memory card's file is there and cannot be read: it would start with no card in, and the
/// person would think the card lost.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MEMORY_CARD_UNREAD: &str = "This phone's memory card can't be read now, so it wasn't started and nothing \
                                             was changed. Another program may have its file open. Start it again in a \
                                             moment.";
#[cfg(target_arch = "wasm32")]
pub(crate) const MEMORY_CARD_UNREAD: &str = "This phone's memory card can't be read now, so it wasn't started and nothing \
                                             was changed. Start it again in a moment.";

/// What a start takes its die from, for the media beside it that are not there ([`lay_missing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DieFrom<'a> {
    /// The phone's own memory: it was kept with all its media. `image`: the flash image it was made of is here, which a
    /// reset needs.
    Kept { image: bool },
    /// A flash image. `without`: what it came without as the phone was made of it, which the page said
    /// (`PhoneRecord::without`); `None` where the image is started itself, its row saying what it holds.
    Image { without: Option<&'a [String]> },
    /// The one a snapshot was taken on. The snapshot has every medium of the phone whole, but for the die's, a memory
    /// card's and one a part of the phone starts from.
    Snapshot,
}

/// Names each medium of the die that is not there (the 6230's NAND beside its NOR; a SIM card or a memory card is none)
/// as one the session lays erased ([`SessionInputs::erased`]), where the phone never had it or its snapshot brings it;
/// never one of `starts`, which a part of the phone starts from (`ngfxe_app_shell::phones::starts_from`).
///
/// # Errors
/// What the start is refused with: the phone, or the image it was made of, had that medium and lost it.
pub(crate) fn lay_missing(inputs: &mut SessionInputs, starts: &[&str], from: DieFrom<'_>) -> Result<(), String> {
    for (slot, read) in &inputs.media {
        let name = own(&slot.0);
        if name == SIM || name == MMC || !read.as_ref().is_err_and(|e| e.why == InputWhy::Missing) {
            continue;
        }
        let told = match from {
            DieFrom::Kept { .. } => false,
            DieFrom::Image { without } => without.is_none_or(|w| w.iter().any(|w| w == name)),
            DieFrom::Snapshot => true,
        };
        if starts.contains(&name) && from == DieFrom::Snapshot {
            return Err(ngfxe_app_shell::startdie::SNAPSHOT_WITHOUT_IMAGE.to_owned());
        }
        if !told || starts.contains(&name) {
            return Err(lost(name, from));
        }
        inputs.erased.push(slot.clone());
    }
    Ok(())
}

/// What the phone of `record`, which never ran, starts with in the slot `name` where its flash image has nothing there,
/// as a file: an erased medium where the phone was made without it; `None` for a board that has none there. `board`: the
/// slots its board has beside the image (`ngfxe_app_shell::phones::beside_image`).
///
/// # Errors
/// In a person's words: the image had it, and lost it.
pub(crate) fn first_medium(record: &PhoneRecord, board: &[&str], name: &str) -> Result<Option<Vec<u8>>, String> {
    if record.without.iter().any(|w| w == name) {
        return Ok(ngfxe_emu_session::open::media::erased(name));
    }
    if board.contains(&name) {
        return Err(format!(
            "it has never run and the {name} beside its flash image is not here"
        ));
    }
    Ok(None)
}

/// An export or a duplicate of a phone whose memory is kept has each medium of its `board` ([`first_medium`]) beside its
/// die: `there` says whether its folder does, by slot.
///
/// # Errors
/// In a person's words: which one is missing. The rest alone would be a phone that never starts.
pub(crate) fn whole_memory(board: &[&str], there: impl Fn(&str) -> bool) -> Result<(), String> {
    match board.iter().find(|slot| !there(slot)) {
        Some(slot) => Err(format!(
            "a part of the phone's memory is missing, its {}",
            slot.to_uppercase()
        )),
        None => Ok(()),
    }
}

/// What a start is refused with whose medium `name` was lost: the phone's own, or its flash image's. What is left of a
/// phone's memory stays until the person chooses.
pub(crate) fn lost(name: &str, from: DieFrom<'_>) -> String {
    let name = name.to_uppercase();
    let DieFrom::Kept { image } = from else {
        return format!(
            "A part of the flash image this phone was made from is missing, its {name}, so it wasn't started and nothing \
             was changed. Add both files of the image together, or make a new phone from it."
        );
    };
    let way_on = if image {
        "or reset it to its factory state"
    } else {
        "or add the flash image it was made from again and reset it to its factory state"
    };
    format!(
        "A part of this phone's memory is missing, its {name}, so it wasn't started and nothing was changed. Start it from \
         a snapshot, {way_on}."
    )
}

/// What lies beside a kept die that a person has put something on, each made sure of before a start: its slot, whether a file's
/// bytes hold one, what a start is refused with, and what is said of one that was moved aside.
pub(crate) struct Own {
    /// The last part of its file's name.
    pub(crate) slot: &'static str,
    /// Whether these bytes hold one.
    pub(crate) holds: fn(&[u8]) -> bool,
    /// A file that is there and cannot be read.
    pub(crate) unread: &'static str,
    /// One that held none, by the name it is kept under now.
    pub(crate) aside: fn(&str) -> ngfxe_app_model::command::Notice,
}

/// The SIM card's contents.
pub(crate) const SIM_CARD: Own = Own {
    slot: SIM,
    holds: |b| ngfxe_emu_session::open::media::card(b).is_ok(),
    unread: CARD_UNREAD,
    aside: card_is_new,
};

/// The memory card.
pub(crate) const MEMORY_CARD: Own = Own {
    slot: MMC,
    holds: |b| ngfxe_emu_session::open::media::memory_card(b).is_ok(),
    unread: MEMORY_CARD_UNREAD,
    aside: |name| {
        ngfxe_app_model::command::Notice::error(format!(
            "This phone's memory card could not be understood, so the phone starts with no card in; the old one is kept with \
             the phone as {name}."
        ))
    },
};

/// What a start from a snapshot does with the memory card in the phone's folder.
#[derive(Debug, Default)]
pub(crate) struct CardAtStart {
    /// The card that is in is taken out first, and kept as one that was.
    pub(crate) take_out: bool,
    /// The snapshot's card, as its file, which goes into the slot before the phone starts.
    pub(crate) put: Option<Vec<u8>>,
    /// What is said once the phone has started.
    pub(crate) said: Option<ngfxe_app_model::command::Notice>,
}

impl CardAtStart {
    /// Whether the folder's cards change.
    pub(crate) const fn moves(&self) -> bool {
        self.take_out || self.put.is_some()
    }
}

/// What a start from the snapshot in `inputs` does with the card `now` in the phone's slot, where another may be taken out
/// already (`is_out`): the phone goes back to the card it had then, and the one it has now is never written over.
///
/// # Errors
/// What the start is refused with: there is no place to keep the card that is in.
pub(crate) fn card_at_start(
    inputs: &SessionInputs,
    now: Option<&[u8]>,
    is_out: bool,
) -> Result<CardAtStart, &'static str> {
    let Some(Ok(snap)) = &inputs.restore else {
        return Ok(CardAtStart::default());
    };
    let laid = inputs
        .media
        .iter()
        .find(|(slot, _)| is_card(&slot.0))
        .and_then(|(_, m)| m.as_ref().ok());
    let then = ngfxe_emu_session::snapshot::memory_card(snap, laid.map(Vec::as_slice));
    at_start(now, then, is_out)
}

/// Whether the snapshot in `inputs` was taken with a memory card in the phone, and the start it was taken in has no copy
/// of that card: the session refuses it.
pub(crate) fn without_its_card(inputs: &SessionInputs) -> bool {
    let Some(Ok(snap)) = &inputs.restore else {
        return false;
    };
    let laid = inputs
        .media
        .iter()
        .find(|(slot, _)| is_card(&slot.0))
        .and_then(|(_, m)| m.as_ref().ok());
    ngfxe_emu_session::snapshot::card_of(snap).is_some()
        && !ngfxe_emu_session::snapshot::card_fits(snap, laid.map(Vec::as_slice))
}

/// Why a phone did not open, `e`, in one sentence where its snapshot came without its memory card (`cardless`,
/// [`without_its_card`]); a snapshot of another version of ngfxe's keeps what is said of that.
pub(crate) fn said_of_card(e: crate::driver::NotOpened, cardless: bool) -> crate::driver::NotOpened {
    if !cardless || e.taken_by.is_some() || e.camera {
        return e;
    }
    crate::driver::NotOpened {
        lines: vec![ngfxe_app_shell::startdie::SNAPSHOT_WITHOUT_CARD.to_owned()],
        ..e
    }
}

/// What a start from the snapshot `snap`, taken with the memory card in the file `laid`, is refused with where the card
/// `now` is in the phone and another lies taken out already ([`card_at_start`]); `None` where it goes on.
pub(crate) fn card_in_the_way(snap: &[u8], laid: Option<&[u8]>, now: &ngfxe_card::Image) -> Option<&'static str> {
    let then = ngfxe_emu_session::snapshot::memory_card(snap, laid);
    at_start(Some(&now.to_file()), then, true).err()
}

fn at_start(now: Option<&[u8]>, then: Option<Vec<u8>>, is_out: bool) -> Result<CardAtStart, &'static str> {
    use ngfxe_app_model::command::Notice;
    let digest = |b: &[u8]| ngfxe_card::Image::open(b).ok().map(|c| c.digest());
    let said = |what: &str| Some(Notice::info(what.to_owned()));
    let Some(now) = now else {
        return Ok(CardAtStart {
            put: then,
            ..CardAtStart::default()
        });
    };
    match then {
        None => Ok(CardAtStart {
            said: said(
                "The snapshot was taken with no memory card in the phone. The card that is in it now is there again the next \
                 time the phone is started without a snapshot.",
            ),
            ..CardAtStart::default()
        }),
        Some(then) if digest(&then) == digest(now) => Ok(CardAtStart::default()),
        Some(_) if is_out => Err(
            "The snapshot has the memory card as it was then, and the one that is in the phone now would be lost. Take it out \
             first, then start from the snapshot again.",
        ),
        Some(then) => Ok(CardAtStart {
            take_out: true,
            put: Some(then),
            said: said(
                "The phone has its memory card as it was in the snapshot. The card as it was until now is kept as the one \
                 taken out.",
            ),
        }),
    }
}

/// The name a card's file that holds no card is kept under, the `n`th of them from 1 (`upp.sim.bad`, `upp.sim.bad2`): the
/// phone starts with a new one, and no later one takes its place.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub(crate) fn card_aside(file: &str, n: u32) -> String {
    if n < 2 {
        format!("{file}.bad")
    } else {
        format!("{file}.bad{n}")
    }
}

/// What a person is told then (`aside`: that name).
#[must_use]
pub(crate) fn card_is_new(aside: &str) -> ngfxe_app_model::command::Notice {
    ngfxe_app_model::command::Notice::error(format!(
        "This phone's SIM card could not be understood, so it starts with a new one; the old one is kept with the phone as \
         {aside}."
    ))
}

/// The die's other media (the 6230's NAND beside its NOR, a memory card), each as last written: written whole into the file
/// beside the kept die (`upp.nand`, `upp.mmc`) with the kept state, whenever it changed since. A host that writes its
/// files in place is given the NAND's changed blocks instead, to keep with the die's
/// (`crate::driver::Host::nand_by_blocks`). A memory card and a DiskOnChip may be much longer, so what changed goes to
/// their files' ends where the host does that ([`Adding`]).
#[derive(Debug, Default)]
pub(crate) struct Beside {
    /// Each of the media but those that are added to, as it was last seen.
    last: Vec<Last>,
    /// The NAND's blocks that changed since the last state the host kept, rising: for one that keeps it by them.
    due: Vec<usize>,
    /// The memory card.
    card: Adding<ngfxe_card::Written>,
    /// The DiskOnChip.
    disk: Adding<ngfxe_card::disk::Written>,
}

/// A file that what changed is added to, as it was last written.
trait WrittenFile: Sized {
    /// What the file is of.
    type Now;
    /// `now` as its file, whole.
    fn whole(now: &Self::Now) -> (Self, Vec<u8>);
    /// What `now` adds to the file, which is taken as written; `None` where the file is better written whole.
    fn add(&mut self, now: &Self::Now) -> Option<ngfxe_card::Addition>;
}

impl WrittenFile for ngfxe_card::Written {
    type Now = ngfxe_card::Image;
    fn whole(now: &ngfxe_card::Image) -> (Self, Vec<u8>) {
        Self::whole(now)
    }
    fn add(&mut self, now: &ngfxe_card::Image) -> Option<ngfxe_card::Addition> {
        self.add(now)
    }
}

impl WrittenFile for ngfxe_card::disk::Written {
    type Now = ngfxe_card::disk::Disk;
    fn whole(now: &ngfxe_card::disk::Disk) -> (Self, Vec<u8>) {
        Self::whole(now)
    }
    fn add(&mut self, now: &ngfxe_card::disk::Disk) -> Option<ngfxe_card::Addition> {
        self.add(now)
    }
}

/// A medium whose file is added to: its pieces that changed go to the file's end, and no copy of it is held.
#[derive(Debug)]
struct Adding<W> {
    /// Its count of changes as last written: what is added is made only where that moved.
    count: Option<u64>,
    /// Its file, where it can be added to.
    written: Option<W>,
    /// That count as last seen, and the phone's own time, microseconds, it was seen to move.
    seen: Option<u64>,
    moved: Option<u64>,
}

impl<W> Default for Adding<W> {
    fn default() -> Self {
        Adding {
            count: None,
            written: None,
            seen: None,
            moved: None,
        }
    }
}

impl<W: WrittenFile> Adding<W> {
    /// One of a phone just opened, whose count of changes is `count`; `as_kept`: it is the one the folder has, in the file
    /// `written`.
    fn new(count: Option<u64>, as_kept: bool, written: Option<W>) -> Adding<W> {
        Adding {
            count: count.filter(|_| as_kept),
            written: written.filter(|_| as_kept),
            seen: count,
            moved: None,
        }
    }

    /// Looks whether its count of changes is `count` still, at the phone's own time `guest_us`.
    fn look(&mut self, count: Option<u64>, guest_us: u64) {
        if self.seen != count {
            self.seen = count;
            self.moved = Some(guest_us);
        }
    }

    /// What of it is to be written, its count of changes now `count` and the medium `now`: what is added to its file `path`
    /// where the host does that (`adds`), or the file whole. It is taken as written.
    fn changed(
        &mut self,
        count: Option<u64>,
        now: impl FnOnce() -> Option<W::Now>,
        (path, adds): (String, bool),
        out: &mut Changed,
    ) {
        if count != self.count
            && let Some(now) = now()
        {
            self.write(&now, path, adds, out);
        }
        self.count = count;
    }

    /// It as it is `now`, for its file `path`: what is added to it, or the file whole.
    fn write(&mut self, now: &W::Now, path: String, adds: bool, out: &mut Changed) {
        match self.written.as_mut().filter(|_| adds).and_then(|w| w.add(now)) {
            Some(a) if a.bytes.is_empty() => {}
            Some(add) => out.added.push((path, add)),
            None => {
                let (written, file) = W::whole(now);
                self.written = adds.then_some(written);
                out.files.push((path, file));
            }
        }
    }

    /// Nothing of it is written yet.
    fn forget(&mut self) {
        self.count = None;
        self.written = None;
    }
}

/// One of the media as it was last seen.
#[derive(Debug)]
struct Last {
    /// Its slot (`tiku.nand`).
    slot: String,
    bytes: Vec<u8>,
    /// Its file has these bytes.
    written: bool,
}

/// What of the other media is to be written ([`Beside::changed`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changed {
    /// Each medium that changed, whole, with the file it is kept in.
    pub files: Vec<(String, Vec<u8>)>,
    /// The NAND's blocks that changed since it was last looked at.
    pub nand: Vec<usize>,
    /// What goes to a file's end: a memory card's pieces and a DiskOnChip's blocks that changed, each with its file.
    pub added: Vec<(String, ngfxe_card::Addition)>,
}

/// Whether the medium a slot (`tiku.mmc`) or a node's medium (`mmc`) names is a memory card, which any board's card socket is
/// called (`ngfxe_desc::media::slot::MMC`): kept apart from the other media, its changed pieces at its file's end
/// ([`Beside::changed`]), as a card can be as large as its file allows and is never read whole at a start.
fn is_card(slot: &str) -> bool {
    own(slot) == MMC
}

/// Whether the medium `m` is kept in a file of its own form, which is added to: a memory card, and one that has beside it
/// what the phone was made with (a DiskOnChip: `ngfxe_card::disk`). Neither is ever read whole while the phone runs.
fn by_its_file(m: &ngfxe_emu_session::surface::MediaView<'_>) -> bool {
    is_card(m.name) || m.made().is_some()
}

/// The files beside the die that are added to, as they lie in the folder where a phone is kept.
#[derive(Debug, Default)]
pub(crate) struct Lying {
    /// The memory card's.
    card: Option<ngfxe_card::Written>,
    /// Where the DiskOnChip's ends.
    disk: Option<ngfxe_card::disk::End>,
}

impl Lying {
    /// Those among `inputs`.
    pub(crate) fn of(inputs: &SessionInputs) -> Lying {
        let file = |name: &str| {
            let (_, file) = inputs.media.iter().find(|(slot, _)| own(&slot.0) == name)?;
            file.as_ref().ok()
        };
        Lying {
            card: file(MMC).and_then(|f| ngfxe_card::Written::of(f)),
            disk: file(NAND).and_then(|f| ngfxe_card::disk::End::of(f)),
        }
    }
}

/// How long the phone's own time goes on with no write to its memory card until the card is taken for whole, microseconds: as for
/// the files in its flash (`ngfxe_app_files::reader::QUIET_US`).
const CARD_QUIET_US: u64 = 7_000_000;

impl Beside {
    /// What lies beside the die of the session `s`, just opened; `as_kept`: from the kept die, so the memory card it has in and
    /// its DiskOnChip are the ones the folder has, in the files `lying`.
    pub(crate) fn new(s: &ngfxe_emu_session::Session, as_kept: bool, lying: Lying) -> Beside {
        let end = lying.disk.filter(|_| as_kept);
        let disk = end.and_then(|end| ngfxe_card::disk::Written::opened(&s.disk()?, end));
        Beside {
            last: Vec::new(),
            due: Vec::new(),
            card: Adding::new(s.memory_card_changes(), as_kept, lying.card),
            disk: Adding::new(s.disk_changes(), as_kept, disk),
        }
    }

    /// The media as the phone opens with them: what changes from now on is known, and nothing is written yet. A memory card and
    /// a DiskOnChip are not read: their counts of changes stand for them.
    pub(crate) fn opened(&mut self, s: &ngfxe_emu_session::Session) {
        self.last.clear();
        for (slot, m) in s.media().into_iter().skip(1) {
            if by_its_file(&m) {
                continue;
            }
            let Ok(now) = m.whole() else { continue };
            self.last.push(Last {
                slot: slot.0,
                bytes: now.into_owned(),
                written: false,
            });
        }
    }

    /// The other media of `s` that changed since they were last written (all of them the first time), for the files beside
    /// the kept die `die_path`, taken as written; a memory card's pieces and a DiskOnChip's blocks where the host adds to a
    /// file's end (`adds`), and no file of the NAND's where it keeps that by its blocks (`by_blocks`: [`Beside::nand`]).
    pub(crate) fn changed(
        &mut self,
        s: &ngfxe_emu_session::Session,
        die_path: &str,
        (adds, by_blocks): (bool, bool),
    ) -> Changed {
        use ngfxe_emu_session::open::media::beside;
        let mut out = Changed::default();
        for (slot, m) in s.media().into_iter().skip(1) {
            if by_its_file(&m) {
                continue;
            }
            let Ok(now) = m.whole() else { continue };
            self.write(&slot.0, &now, (die_path, by_blocks), &mut out);
        }
        let to = (beside(die_path, NAND), adds);
        self.disk.changed(s.disk_changes(), || s.disk(), to, &mut out);
        let to = (beside(die_path, MMC), adds);
        self.card
            .changed(s.memory_card_changes(), || s.memory_card(), to, &mut out);
        out
    }

    /// Looks whether the counts of changes of the memory card and the DiskOnChip of `s` are what they were, at the phone's own
    /// time `guest_us`.
    pub(crate) fn look(&mut self, s: &ngfxe_emu_session::Session, guest_us: u64) {
        self.card.look(s.memory_card_changes(), guest_us);
        self.disk.look(s.disk_changes(), guest_us);
    }

    /// Whether the phone may be in the middle of a write to its memory card at its own time `guest_us`.
    pub(crate) fn card_busy(&self, guest_us: u64) -> bool {
        self.card
            .moved
            .is_some_and(|at| guest_us.saturating_sub(at) < CARD_QUIET_US)
    }

    /// The phone's own time, microseconds, its DiskOnChip was last seen to change at since the phone started; `None`: it did
    /// not, or has none.
    pub(crate) fn disk_moved(&self) -> Option<u64> {
        self.disk.moved
    }

    /// The folder has the DiskOnChip in the file `written`, whose count of changes was `count` then.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn disk_kept_as(&mut self, written: ngfxe_card::disk::Written, count: Option<u64>) {
        self.disk.count = count;
        self.disk.written = Some(written);
    }

    /// Whether the NAND changed since it was last looked at.
    pub(crate) fn nand_changed(&self, nand: &[u8]) -> bool {
        self.last
            .iter()
            .any(|l| own(&l.slot) == NAND && !crate::driver::same(&l.bytes, nand))
    }

    /// The NAND as last looked at, whole, and its blocks that changed since the last state the host kept
    /// ([`Beside::nand_kept`]); `None` for a phone that has none.
    pub(crate) fn nand(&self) -> Option<(&[u8], &[usize])> {
        let l = self.last.iter().find(|l| own(&l.slot) == NAND)?;
        Some((&l.bytes, &self.due))
    }

    /// The folder has the NAND as it was last looked at.
    pub(crate) fn nand_kept(&mut self) {
        self.due.clear();
        for l in self.last.iter_mut().filter(|l| own(&l.slot) == NAND) {
            l.written = true;
        }
    }

    /// The folder has the NAND as it is in `bytes`; the phone may have written to it since.
    pub(crate) fn nand_kept_as(&mut self, bytes: Vec<u8>) {
        if let Some(l) = self.last.iter_mut().find(|l| own(&l.slot) == NAND) {
            l.bytes = bytes;
        }
        self.nand_kept();
    }

    /// Takes `now` as what `slot` holds, and adds it to `out` with its file where that has something else (a NAND the
    /// host keeps `by_blocks` is given no file).
    fn write(&mut self, slot: &str, now: &[u8], (die_path, by_blocks): (&str, bool), out: &mut Changed) {
        let by_blocks = by_blocks && own(slot) == NAND;
        match self.last.iter_mut().find(|l| l.slot == slot) {
            Some(l) => {
                let same = crate::driver::same(&l.bytes, now);
                if same && l.written {
                    return;
                }
                if !same {
                    if own(slot) == NAND {
                        out.nand = crate::driver::differing(now, &l.bytes);
                    }
                    l.bytes = now.to_vec();
                }
                if by_blocks {
                    self.due.extend(&out.nand);
                    self.due.sort_unstable();
                    self.due.dedup();
                    return;
                }
                l.written = true;
            }
            None => self.last.push(Last {
                slot: slot.to_owned(),
                bytes: now.to_vec(),
                written: true,
            }),
        }
        if by_blocks {
            self.due = (0..now.len().div_ceil(crate::driver::BLOCK)).collect();
            return;
        }
        let file = ngfxe_emu_session::open::media::beside(die_path, own(slot));
        out.files.push((file, now.to_vec()));
    }

    /// Nothing written yet: each is written whole at the next [`Beside::changed`] (a keep opened late, a write refused), the
    /// memory card and the DiskOnChip too.
    pub(crate) fn forget(&mut self) {
        for l in &mut self.last {
            l.written = false;
        }
        self.card.forget();
        self.disk.forget();
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_app_model::folder::PhoneRecord;
    use ngfxe_emu_proto::api::BlobKind;
    use ngfxe_emu_proto::common::MediaSlot;
    use ngfxe_emu_session::SessionInputs;
    use ngfxe_emu_session::inputs::InputError;

    use super::{
        Adding, Beside, CARD_QUIET_US, Changed, DieFrom, Last, NAND, at_start, first_medium, lay_missing, said_of_card,
        whole_memory,
    };

    /// A start's inputs with the slot `name` as it was read.
    fn with(name: &str, read: Result<Vec<u8>, InputError>) -> SessionInputs {
        SessionInputs {
            media: vec![(MediaSlot(name.to_owned()), read)],
            ..SessionInputs::default()
        }
    }

    /// A die's medium that is not there is laid erased only where the phone never had it, or its snapshot brings it: the
    /// phone's own, and one its image had, were lost.
    #[test]
    fn only_a_medium_the_phone_never_had_is_laid_erased() {
        let missing = |name: &str| with(name, Err(InputError::missing(BlobKind::Image, "final.nand")));
        let (whole, half) = ([], ["nand".to_owned()]);
        let made_of = |without| DieFrom::Image { without };
        for from in [made_of(Some(&half[..])), made_of(None), DieFrom::Snapshot] {
            let mut i = missing("node.nand");
            assert_eq!(lay_missing(&mut i, &[], from), Ok(()), "{from:?}");
            assert_eq!(i.erased, [MediaSlot("node.nand".to_owned())], "{from:?}");
            // one that a part of the phone starts from never is
            let mut i = missing("node.nand");
            assert!(
                lay_missing(&mut i, &[NAND], from).is_err() && i.erased.is_empty(),
                "{from:?}"
            );
        }
        for (from, way_on) in [
            (
                DieFrom::Kept { image: true },
                "a snapshot, or reset it to its factory state.",
            ),
            (
                DieFrom::Kept { image: false },
                "a snapshot, or add the flash image it was made from again and reset it",
            ),
            (made_of(Some(&whole[..])), "Add both files of the image together"),
        ] {
            let mut i = missing("node.nand");
            let why = lay_missing(&mut i, &[], from).unwrap_err();
            assert!(
                why.contains("its NAND, so it wasn't started") && why.contains(way_on),
                "{why}"
            );
            assert!(i.erased.is_empty(), "{from:?}");
        }
        // one that is there is laid as it is, one that did not read is the session's to refuse, and a phone starts with
        // no memory card and a new SIM card
        let unread = Err(InputError::cannot_open(BlobKind::Image, "final.nand"));
        let there = [with("node.nand", Ok(vec![1])), with("node.nand", unread)];
        for mut i in there.into_iter().chain([missing("node.sim"), missing("node.mmc")]) {
            assert_eq!(lay_missing(&mut i, &[NAND], DieFrom::Kept { image: true }), Ok(()));
            assert!(i.erased.is_empty(), "{:?}", i.media);
        }
    }

    /// The export of a phone that never ran has the medium its image came without, erased; one its image lost is said.
    #[test]
    fn a_phone_that_never_ran_goes_out_with_the_medium_it_starts_with() {
        let whole = PhoneRecord::default();
        let half = PhoneRecord {
            without: vec![NAND.to_owned()],
            ..PhoneRecord::default()
        };
        let blank = first_medium(&half, &[NAND], NAND).unwrap().expect("a medium");
        assert!(!blank.is_empty() && blank.iter().all(|&b| b == 0xFF));
        assert!(first_medium(&whole, &[NAND], NAND).unwrap_err().contains(NAND));
        assert_eq!(first_medium(&whole, &[], NAND), Ok(None));
    }

    /// The export of a phone that ran has all of its memory, or there is none.
    #[test]
    fn a_phone_that_lost_a_part_of_its_memory_is_not_exported() {
        assert_eq!(whole_memory(&[NAND], |_| true), Ok(()));
        assert_eq!(whole_memory(&[], |_| false), Ok(()), "a board of one medium");
        assert_eq!(
            whole_memory(&[NAND], |_| false).unwrap_err(),
            "a part of the phone's memory is missing, its NAND"
        );
    }

    /// A card is taken for whole once the phone has not written to it for a while, and at once where it never did.
    #[test]
    fn a_card_is_busy_until_it_is_quiet() {
        let mut b = Beside {
            card: Adding::new(Some(3), true, None),
            ..Beside::default()
        };
        b.card.look(Some(3), 1_000);
        assert!(!b.card_busy(1_000));
        b.card.look(Some(4), 2_000);
        assert!(b.card_busy(2_000) && b.card_busy(1_999 + CARD_QUIET_US));
        b.card.look(Some(4), 2_000 + CARD_QUIET_US);
        assert!(!b.card_busy(2_000 + CARD_QUIET_US));
        assert_eq!(b.disk_moved(), None);
    }

    /// A start from a snapshot never writes over the memory card that is in: it is left, taken out first, or the start is refused.
    #[test]
    fn a_snapshot_s_memory_card_never_takes_another_s_place() {
        let mut card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
        let then = card.to_file();
        card.write(7, &[1; 512]);
        let now = card.to_file();
        for is_out in [false, true] {
            let same = at_start(Some(&now), Some(now.clone()), is_out).unwrap();
            assert!(!same.moves() && same.said.is_none());
            let none = at_start(Some(&now), None, is_out).unwrap();
            assert!(!none.moves() && none.said.is_some_and(|n| !n.error));
            let empty = at_start(None, Some(then.clone()), is_out).unwrap();
            assert!(!empty.take_out && empty.put.as_ref() == Some(&then));
            assert!(!at_start(None, None, is_out).unwrap().moves());
        }
        let other = at_start(Some(&now), Some(then.clone()), false).unwrap();
        assert!(other.take_out && other.put == Some(then.clone()) && other.said.is_some());
        assert!(
            at_start(Some(&now), Some(then), true)
                .unwrap_err()
                .contains("would be lost")
        );
    }

    /// A snapshot whose memory card was not kept with its start is refused in one sentence; one of another version of
    /// ngfxe's keeps what is said of that, and any other refusal the session's words.
    #[test]
    fn a_snapshot_without_its_card_is_refused_in_one_sentence() {
        use crate::driver::NotOpened;
        use ngfxe_emu_session::TakenBy;
        let session = NotOpened::from(vec![
            "firmware  1.0".to_owned(),
            "refusing snapshot: none is in now".to_owned(),
        ]);
        assert_eq!(said_of_card(session.clone(), false), session);
        assert_eq!(
            said_of_card(session.clone(), true).lines,
            [ngfxe_app_shell::startdie::SNAPSHOT_WITHOUT_CARD]
        );
        let older = NotOpened {
            taken_by: Some(TakenBy::Earlier),
            ..session
        };
        assert_eq!(said_of_card(older.clone(), true), older);
    }

    /// A card's file is written whole the first time and after a write was lost, and is added to in between where the host does that.
    #[test]
    fn what_changed_on_a_card_goes_to_its_file_s_end() {
        let mut now = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
        let mut b = Beside::default();
        let mut file = Vec::new();
        let mut keep = |b: &mut Beside, now: &ngfxe_card::Image, adds: bool| {
            let mut out = Changed::default();
            b.card.write(now, "p/media/die.mmc".to_owned(), adds, &mut out);
            if let Some((_, f)) = out.files.pop() {
                file = f;
                assert!(out.added.is_empty());
                assert_eq!(ngfxe_card::Image::open(&file).as_ref(), Ok(now));
                return "whole";
            }
            let Some((path, a)) = out.added.pop() else {
                return "nothing";
            };
            assert_eq!((path.as_str(), a.at), ("p/media/die.mmc", file.len() as u64));
            file.extend_from_slice(&a.bytes);
            assert_eq!(ngfxe_card::Image::open(&file).as_ref(), Ok(now));
            "added"
        };
        now.write(1, &[1; 512]);
        assert_eq!(keep(&mut b, &now, true), "whole");
        assert_eq!(keep(&mut b, &now, true), "nothing");
        now.write(2, &[2; 512]);
        assert_eq!(keep(&mut b, &now, true), "added");
        b.forget();
        now.write(3, &[3; 512]);
        assert_eq!(keep(&mut b, &now, true), "whole");
        now.write(4, &[4; 512]);
        assert_eq!(keep(&mut b, &now, false), "whole", "a host that does not add");
    }

    /// A DiskOnChip of the phone's own file is added to from the start on, and made only where its count of changes moved;
    /// one from elsewhere is written whole first, unless the host says the folder has it.
    #[test]
    fn what_changed_on_a_disk_goes_to_its_file_s_end() {
        use ngfxe_card::disk::{Disk, End, FLOOR, Written};
        let mut now = Disk::erased(FLOOR).unwrap();
        now.block_mut(1).unwrap()[0] = 1;
        let mut now = now.as_made();
        let mut file = now.to_file();
        let lying = |file: &[u8], now: &Disk| Written::opened(now, End::of(file).unwrap());
        let mut disk = Adding::new(Some(5), true, lying(&file, &now));
        let mut keep = |disk: &mut Adding<Written>, now: &Disk, count: u64| {
            let mut out = Changed::default();
            let to = ("p/media/die.nand".to_owned(), true);
            disk.changed(Some(count), || Some(now.clone()), to, &mut out);
            let (whole, added) = (out.files.pop(), out.added.pop());
            match (whole, added) {
                (Some((_, f)), None) => file = f,
                (None, Some((path, a))) => {
                    assert_eq!((path.as_str(), a.at), ("p/media/die.nand", file.len() as u64));
                    file.extend_from_slice(&a.bytes);
                }
                (None, None) => return 0,
                _ => panic!("both"),
            }
            assert!(Disk::open(&file).unwrap() == *now);
            file.len()
        };
        assert_eq!(keep(&mut disk, &now, 5), 0);
        now.block_mut(7).unwrap()[9] = 7;
        assert_eq!(keep(&mut disk, &now, 5), 0, "no change counted");
        let added = keep(&mut disk, &now, 6);
        assert!(added > 0);
        // from a snapshot: whole, or added to what the host wrote
        now.lay(1, None);
        let mut other = Adding::new(Some(6), false, None);
        assert!(keep(&mut other, &now, 6) > 0);
        let mut b = Beside::default();
        b.disk_kept_as(Written::whole(&now).0, Some(8));
        assert_eq!(keep(&mut b.disk, &now, 8), 0);
        b.forget();
        assert!(keep(&mut b.disk, &now, 8) > 0);
    }

    /// A card is no other medium: what names its slot, whatever the node, and nothing else.
    #[test]
    fn a_card_s_slot_is_known_by_its_own_name() {
        assert!(super::is_card("mmc") && super::is_card("x.mmc"));
        assert!(!super::is_card("x.nand") && !super::is_card("x.mmc2") && !super::is_card("nor"));
    }

    /// Each is written the first time, again only when it changed, and again after a keep opened late.
    #[test]
    fn what_lies_beside_the_die_is_written_when_it_changed() {
        let mut b = Beside::default();
        let mut put = |slot: &str, now: &[u8], forget: bool| {
            if forget {
                b.forget();
            }
            let mut out = Changed::default();
            b.write(slot, now, ("p/media/die.nor", false), &mut out);
            out.files
        };
        assert_eq!(
            put("nand", b"a", false),
            [("p/media/die.nand".to_owned(), b"a".to_vec())]
        );
        assert_eq!(put("tiku.nand2", b"a", false)[0].0, "p/media/die.nand2");
        assert!(put("nand", b"a", false).is_empty());
        assert_eq!(put("nand", b"b", false)[0].1, b"b");
        assert_eq!(put("nand", b"b", true).len(), 1);
    }

    /// The NAND as the phone opened with it is written the first time though nothing changed; the blocks that changed since
    /// are told, and once.
    #[test]
    fn the_nand_s_blocks_that_changed_are_told() {
        use crate::driver::BLOCK;
        let mut nand = vec![0xFF_u8; 3 * BLOCK];
        let mut b = Beside {
            last: vec![Last {
                slot: "node.nand".to_owned(),
                bytes: nand.clone(),
                written: false,
            }],
            ..Beside::default()
        };
        let mut look = |now: &[u8]| {
            let mut out = Changed::default();
            b.write("node.nand", now, ("die.nor", false), &mut out);
            (out.files.len(), out.nand)
        };
        assert_eq!(look(&nand), (1, vec![]));
        nand[2 * BLOCK + 5] = 0;
        assert_eq!(look(&nand), (1, vec![2]));
        assert_eq!(look(&nand), (0, vec![]));
    }

    /// A host that keeps the NAND by its blocks is given no file of it, and the blocks that changed until it says it
    /// has them, those of a state it refused with the next one's.
    #[test]
    fn a_nand_kept_by_its_blocks_owes_them_until_they_are_kept() {
        use crate::driver::BLOCK;
        let mut nand = vec![0xFF_u8; 3 * BLOCK];
        let mut b = Beside {
            last: vec![Last {
                slot: "node.nand".to_owned(),
                bytes: nand.clone(),
                written: false,
            }],
            ..Beside::default()
        };
        let look = |b: &mut Beside, now: &[u8]| {
            let mut out = Changed::default();
            b.write("node.nand", now, ("die.nor", true), &mut out);
            assert!(out.files.is_empty());
            let (whole, due) = b.nand().expect("its NAND");
            assert_eq!(whole, now);
            (out.nand, due.to_vec())
        };
        // the folder has it as the phone opened with it: nothing is due
        assert_eq!(look(&mut b, &nand), (vec![], vec![]));
        nand[2 * BLOCK + 5] = 0;
        assert_eq!(look(&mut b, &nand), (vec![2], vec![2]));
        // refused: still due, with what changed since
        b.forget();
        nand[1] = 0;
        assert_eq!(look(&mut b, &nand), (vec![0], vec![0, 2]));
        b.nand_kept();
        assert_eq!(look(&mut b, &nand), (vec![], vec![]));
        // written whole by the host as it was a while ago
        let then = nand.clone();
        nand[BLOCK] = 0;
        look(&mut b, &nand);
        b.nand_kept_as(then);
        assert_eq!(look(&mut b, &nand), (vec![1], vec![1]));
    }
}
