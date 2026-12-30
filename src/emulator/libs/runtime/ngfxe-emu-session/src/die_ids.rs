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
//! the 8310's HAGAR 5 named its receive delay (`ngfxe_catalogue::corrections::RX_DELAYS`) or the 9500's board gained
//! facts (`ngfxe_catalogue::corrections::KEPT`): on the boards outside the reference set the header names the
//! configuration hash from before. Where no die-id try applies, such a snapshot is tried once more under the identity
//! its header names, the die as it is ([`named_before`]). A board may have several hashes from before, one for each time
//! its digest moved; the header names the one the snapshot was saved with.

use alloc::format;
use alloc::string::String;

use ngfxe_assembly::Assembled;
use ngfxe_catalogue::corrections::{DigestBefore, digests_before};
use ngfxe_desc::Board;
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
/// that try, with the behaviour number `behaviour`, and set back to `first`'s after it. The second try's refusal leaves the die as it was and returns the
/// first refusal, or the second's where it was tried under the header's configuration from before (whose refusal then
/// names what is wrong); a broken machine (its undo failed) is never tried again. Where no die-id try applies, a
/// snapshot under a configuration the board had before ([`named_before`]) is tried under that one. That try's refusal
/// is the one that names what is wrong (another die, not another machine); a snapshot whose header names any other
/// configuration keeps the first refusal.
///
/// # Errors
///
/// [`LoadError`]: a try's refusal, or a broken machine.
pub(crate) fn restore_either(
    a: &mut Assembled,
    (dsp, behaviour): (&DspChoice, u32),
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
        let board = a.resolved.board;
        let Some(id) = named_before(board, digests_before(board.id), first, file) else {
            return Err(refused);
        };
        return restore_as(a, (dsp, behaviour), first, &id, file, label, x).map(|info| (info, None));
    };
    a.answer_die_id(t.die_id);
    match restore_as(a, (dsp, behaviour), first, &t.id, file, label, x) {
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

/// The identity to try the snapshot `file` under when its header names a configuration hash `board` had before one of
/// `entries` moved it: `first` with that hash. `None` for a header that names any other configuration.
fn named_before<'a>(
    board: &Board,
    mut entries: impl Iterator<Item = &'a DigestBefore>,
    first: &SnapId,
    file: &[u8],
) -> Option<SnapId> {
    let machine_config = read_header(file, "").ok()?.id.machine_config;
    entries
        .any(|v| v.config_hash_before(board) == machine_config)
        .then_some(SnapId {
            machine_config,
            ..*first
        })
}

/// Restores `file` under `id`, the identity list set for the try and set back to `first`'s after it.
fn restore_as(
    a: &mut Assembled,
    (dsp, behaviour): (&DspChoice, u32),
    first: &SnapId,
    id: &SnapId,
    file: &[u8],
    label: &str,
    x: &mut dyn SectionSource,
) -> Result<SnapInfo, LoadError> {
    a.machine.set_identity(identity_list(id, dsp, behaviour));
    let info = a.machine.restore_with(file, id, label, x);
    a.machine.set_identity(identity_list(first, dsp, behaviour));
    info
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_catalogue::corrections::RX_DELAYS;
    use ngfxe_emu_proto::common::HostPath;
    use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
    use ngfxe_emu_testkit::synthetic;

    use super::*;
    use crate::session::ScnSection;
    use crate::{GuestDuration, Session, SessionInputs};

    /// A board outside the reference set, one whose digest has moved, and three more it might have had.
    const BOARD: &str = RX_DELAYS[0].board;
    const HAD: [DigestBefore; 3] = [had(0x1111), had(0x2222), had(0x3333)];

    const fn had(digest_before: u64) -> DigestBefore {
        DigestBefore {
            board: BOARD,
            digest_before,
        }
    }

    fn open() -> Session {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from(BOARD));
        o.outputs.quiet = true;
        o.run.interactive = true;
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        Session::open(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines))
    }

    /// Today's snapshot of `s` with the configuration hash `config` in its header and its identity list.
    fn saved_under(s: &mut Session, config: u64) -> Vec<u8> {
        let (mut bytes, schema) = s.schema().expect("the snapshot and its schema");
        let listed = schema
            .rows()
            .iter()
            .filter(|r| r.kind == "fact" && r.note == "the machine configuration")
            .map(|r| usize::try_from(r.at).unwrap());
        for at in listed.chain([8]) {
            bytes[at..at + 8].copy_from_slice(&config.to_le_bytes());
        }
        bytes
    }

    /// A phone kept before any of the times its board's digest moved: each of the digests finds its snapshot, which
    /// restores at the step it was saved at. A digest that is not among them is another machine's.
    #[test]
    fn a_snapshot_from_before_any_of_a_boards_moves_restores() {
        let mut today = open();
        let _ = today.run(GuestDuration::Steps(2_000));
        let mut s = open();
        let (board, dsp) = (s.assembled.resolved.board, s.options.machine.dsp.clone());
        let (first, behaviour) = (s.assembled.id, s.assembled.behaviour());
        for v in HAD {
            let _ = s.run(GuestDuration::Steps(500));
            let old = saved_under(&mut today, v.config_hash_before(board));
            let id = named_before(board, HAD.iter(), &first, &old).expect("one of the three");
            assert_eq!(id.machine_config, v.config_hash_before(board));
            assert_eq!(named_before(board, HAD[..0].iter(), &first, &old), None, "no entry");
            let mut x = ScnSection(s.drivers.scenario.as_deref_mut());
            // as the machine is, it refuses it; under its own identity it takes it
            assert!(restore_either(&mut s.assembled, (&dsp, behaviour), &first, &old, "old", &mut x).is_err());
            assert!(restore_as(&mut s.assembled, (&dsp, behaviour), &first, &id, &old, "old", &mut x).is_ok());
            assert_eq!(s.steps(), today.steps());
        }
        let other = saved_under(&mut today, had(0x4444).config_hash_before(board));
        assert_eq!(named_before(board, HAD.iter(), &first, &other), None);
        // the identity list is today's again: a snapshot of today restores as it is
        let (now, _) = today.schema().unwrap();
        let mut x = ScnSection(s.drivers.scenario.as_deref_mut());
        assert!(restore_either(&mut s.assembled, (&dsp, behaviour), &first, &now, "now", &mut x).is_ok());
    }
}
