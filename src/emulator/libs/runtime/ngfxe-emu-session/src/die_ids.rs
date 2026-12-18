// SPDX-License-Identifier: MPL-2.0

//! Snapshots saved before the UPP8M v3 pair's correction (`ngfxe_catalogue::corrections`): on the 6220's, the 3220's
//! and the 5140's boards, an earlier version's die answered the pair's other id, and a snapshot carries the id it
//! answered. A restore or a load that this machine refuses is tried once more ([`restore_either`]), on those five boards
//! alone: the die answering the pair's other id, under the identity the header names where that is the board's
//! configuration hash from before. The second try checks everything the first did; refused, the die answers as before
//! and the first refusal stands. Taken, the die keeps the snapshot's id for the rest of the session, and a snapshot
//! taken then carries it; a fresh start answers the board's own.
//!
//! Snapshots saved before the colour phones showed the whole glass (`ngfxe_catalogue::corrections::VIEWS`), and before
//! the 8310's HAGAR 5 named its receive delay (`ngfxe_catalogue::corrections::RX_DELAYS`): on the boards outside the
//! reference set the header names the configuration hash from before. Where no die-id try applies, such a snapshot is
//! tried once more under the identity its header names, the die as it is ([`glass_try`]).

use alloc::format;
use alloc::string::String;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::LoadError;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_state::SectionSource;
use ngfxe_emu_state::d4sn::{SnapId, SnapInfo, read_header};

use crate::identity::identity_list;

/// The second try for a snapshot this machine refused ([`other_try`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OtherId {
    /// The id the die answers for it: the pair's other.
    pub(crate) die_id: u16,
    /// The id the die answered before it.
    pub(crate) had: u16,
    /// Whether `die_id` is the id from before the correction (else the board's own, back).
    pub(crate) before: bool,
    /// The identity it restores under: the first try's, with the header's configuration hash.
    pub(crate) id: SnapId,
}

impl OtherId {
    /// The `restored` line's words.
    #[must_use]
    pub(crate) fn words(&self) -> String {
        if self.before {
            format!(
                "taken when this phone's chip answered id 0x{:04X}, before ngfxe corrected it to 0x{:04X}: restored \
                 with 0x{:04X}, which it keeps until it is next started afresh",
                self.die_id, self.had, self.die_id
            )
        } else {
            format!(
                "taken with this phone's chip answering its own id 0x{:04X}: restored with it",
                self.die_id
            )
        }
    }
}

/// The second try for the snapshot `file` that this machine refused under `first`: on one of the five boards
/// (`ngfxe_catalogue::corrections::DIE_IDS`), its die answering an id of the pair, the header naming the board's
/// configuration hash now, or the one from before together with the id from before. `None` for any other snapshot or
/// machine (the refusal stands).
#[must_use]
pub(crate) fn other_try(a: &Assembled, first: &SnapId, file: &[u8]) -> Option<OtherId> {
    let board = a.resolved.board;
    let pair = ngfxe_catalogue::corrections::die_id_before(board.id)?;
    let had = a.die_id()?;
    let die_id = pair.other(had)?;
    let before = die_id == pair.before;
    let header = read_header(file, "").ok()?.id.machine_config;
    let ours = header == a.id.machine_config || (before && header == pair.config_hash_before(board));
    ours.then_some(OtherId {
        die_id,
        had,
        before,
        id: SnapId {
            machine_config: header,
            ..*first
        },
    })
}

/// Restores `file` (`label` names it in a refusal) under `first`, with the caller's extra sections `x`; when the
/// machine refuses it, once more with the die answering the pair's other id ([`other_try`]), the identity list set for
/// that try and set back to `first`'s after it. The second try's refusal leaves the die as it was and returns the
/// first refusal, or the second's where it was tried under the header's configuration from before (whose refusal then
/// names what is wrong); a broken machine (its undo failed) is never tried again. Where no die-id try applies, a
/// snapshot under the board's configuration from before the glass or the receive delay takes [`glass_try`].
///
/// # Errors
///
/// [`LoadError`]: a try's refusal, or a broken machine.
pub(crate) fn restore_either(
    a: &mut Assembled,
    dsp: &DspChoice,
    first: &SnapId,
    file: &[u8],
    label: &str,
    x: &mut dyn SectionSource,
) -> Result<(SnapInfo, Option<OtherId>), LoadError> {
    let refused = match a.machine.restore_with(file, first, label, x) {
        Ok(info) => return Ok((info, None)),
        Err(e @ LoadError::Broken { .. }) => return Err(e),
        Err(e) => e,
    };
    let Some(t) = other_try(a, first, file) else {
        return glass_try(a, dsp, first, file, label, x, refused).map(|info| (info, None));
    };
    let behaviour = a.behaviour();
    a.answer_die_id(t.die_id);
    a.machine.set_identity(identity_list(&t.id, dsp, behaviour));
    let second = a.machine.restore_with(file, &t.id, label, x);
    a.machine.set_identity(identity_list(first, dsp, behaviour));
    match second {
        Ok(info) => Ok((info, Some(t))),
        Err(e @ LoadError::Broken { .. }) => Err(e),
        Err(again) => {
            a.answer_die_id(t.had);
            // under the configuration from before, the second try's refusal is the one that names what is wrong (a
            // snapshot of another die says so, not "another machine"); else the first's
            Err(if t.id.machine_config == first.machine_config {
                refused
            } else {
                again
            })
        }
    }
}

/// The try for a snapshot this machine refused under `first` whose header names the configuration hash its board had
/// before its view became the whole glass or its RF part named its receive delay
/// (`ngfxe_catalogue::corrections::digest_before`): restored under that identity, the identity list set for the try
/// and set back after it. Its refusal is the one that names what is wrong (another die, not another machine); a
/// snapshot whose header names any other configuration keeps the first refusal.
fn glass_try(
    a: &mut Assembled,
    dsp: &DspChoice,
    first: &SnapId,
    file: &[u8],
    label: &str,
    x: &mut dyn SectionSource,
    refused: LoadError,
) -> Result<SnapInfo, LoadError> {
    let board = a.resolved.board;
    let Some(v) = ngfxe_catalogue::corrections::digest_before(board.id) else {
        return Err(refused);
    };
    let header = match read_header(file, "") {
        Ok(h) => h.id.machine_config,
        Err(_) => return Err(refused),
    };
    if header != v.config_hash_before(board) {
        return Err(refused);
    }
    let id = SnapId {
        machine_config: header,
        ..*first
    };
    let behaviour = a.behaviour();
    a.machine.set_identity(identity_list(&id, dsp, behaviour));
    let second = a.machine.restore_with(file, &id, label, x);
    a.machine.set_identity(identity_list(first, dsp, behaviour));
    second
}
