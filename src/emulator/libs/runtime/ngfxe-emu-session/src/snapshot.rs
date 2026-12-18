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
/// differs from the die its session started from, `laid` ([`die_of`] names it).
///
/// # Errors
/// In words: no snapshot this build reads, or not taken on `laid`.
pub fn media(file: &[u8], laid: &[u8]) -> Result<Vec<Medium>, String> {
    let f = d4sn::File::parse(file, "the snapshot").map_err(|e| e.why)?;
    ngfxe_assembly::media::of(&f, laid)
}

/// The phone's flash image alone ([`media`]'s first).
///
/// # Errors
/// As [`media`].
pub fn flash(file: &[u8], laid: &[u8]) -> Result<Vec<u8>, String> {
    let first = media(file, laid)?.into_iter().next();
    Ok(first.map(|m| m.bytes).unwrap_or_default())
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
