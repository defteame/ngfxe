// SPDX-License-Identifier: MPL-2.0

//! A snapshot file for the frontends, without a machine: the D4SN format, its schema and the compare
//! (`ngfxe-emu-state`'s [`d4sn`], [`schema`] and [`diff`], re-exported), the die a snapshot restores onto, and the
//! phone's media as it holds them.
//! Frontends reach them here, not through the framework's state crate.

pub use ngfxe_assembly::media::Medium;
pub use ngfxe_emu_state::{d4sn, diff, schema};

/// The length of a snapshot's header, which names its die.
pub const HEAD: usize = d4sn::HEADER_BYTES;

/// The die a snapshot restores onto, as the hash its head names (`d4sn`'s `die`: FNV-1a 64 over the laid die, the
/// medium the image is laid in, in every version), if `head` is a snapshot head this build reads.
#[must_use]
pub fn die_of(head: &[u8]) -> Option<u64> {
    d4sn::read_header(head, "the snapshot").ok().map(|h| h.id.die)
}

/// The phone's media as the snapshot `file` holds them, the one the image is laid in first. A snapshot has only what
/// differs from the die its session started from, `laid` ([`die_of`] names it), and of a DiskOnChip what differs from the
/// one the phone was made with: `beside` gives the phone's file of it, asked for by its slot (`ape.nand`) where the
/// snapshot has one, and no other medium is asked for.
///
/// # Errors
/// In words: no snapshot this build reads, not taken on `laid`, or `beside` has not the phone's file.
pub fn media(file: &[u8], laid: &[u8], beside: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<Vec<Medium>, String> {
    let f = d4sn::File::parse(file, "the snapshot").map_err(|e| e.why)?;
    ngfxe_assembly::media::of(&f, laid, beside)
}

/// The phone's flash image alone ([`media`]'s first).
///
/// # Errors
/// In words: no snapshot this build reads, or not taken on `laid`.
pub fn flash(file: &[u8], laid: &[u8]) -> Result<Vec<u8>, String> {
    let f = d4sn::File::parse(file, "the snapshot").map_err(|e| e.why)?;
    ngfxe_assembly::media::flash(&f, laid).map(|m| m.bytes)
}

/// The slot whose file beside the die [`media`] asks for with the snapshot `file`: a DiskOnChip's; `None` where its phone
/// has none, or it does not read.
#[must_use]
pub fn read_over(file: &[u8]) -> Option<&'static str> {
    let f = d4sn::File::parse(file, "the snapshot").ok()?;
    ngfxe_assembly::media::disk_made(&f).map(|_| ngfxe_desc::media::slot::NAND)
}

/// Whether the snapshot `file` loads on a phone whose DiskOnChip's file is `beside`: it holds none, or one made as that
/// one was.
#[must_use]
pub fn disk_fits(file: &[u8], beside: Option<&[u8]>) -> bool {
    let made = beside
        .and_then(|b| ngfxe_card::disk::Disk::open(b).ok())
        .map(|d| d.made());
    d4sn::File::parse(file, "the snapshot")
        .is_ok_and(|f| ngfxe_assembly::media::disk_made(&f).is_none_or(|n| Some(n) == made))
}

/// The memory card the snapshot `file` was taken with, as its session laid it: its sectors and digest, what [`card_fits`]
/// checks a card against (`ngfxe_assembly::media::card_laid`); `None` where none was in, or it is no snapshot this build
/// reads. A host keeps the replay folder whose start has that card for it.
#[must_use]
pub fn card_of(file: &[u8]) -> Option<(u32, u64)> {
    d4sn::File::parse(file, "the snapshot")
        .ok()
        .and_then(|f| ngfxe_assembly::media::card_laid(&f))
}

/// Whether the snapshot `file` restores with the memory card in the file `beside` a start die (`None`: there is none): it was taken
/// with that one in, or with none where there is none.
#[must_use]
pub fn card_fits(file: &[u8], beside: Option<&[u8]>) -> bool {
    let laid = beside.and_then(|b| ngfxe_card::Image::open(b).ok());
    d4sn::File::parse(file, "the snapshot")
        .is_ok_and(|f| ngfxe_assembly::media::card_laid(&f) == laid.map(|c| (c.sectors(), c.digest())))
}

/// The memory card as the snapshot `file` holds it, as its file: what differs from the card in the file `beside` the start die,
/// over it; `None` where it was taken with none in, or not with that one.
#[must_use]
pub fn memory_card(file: &[u8], beside: Option<&[u8]>) -> Option<Vec<u8>> {
    let f = d4sn::File::parse(file, "the snapshot").ok()?;
    let laid = ngfxe_card::Image::open(beside?).ok()?;
    Some(ngfxe_assembly::media::card(&f, &laid)?.to_file())
}
