// SPDX-License-Identifier: MPL-2.0

//! A snapshot's bytes into the session's machine: one rule for a start from a snapshot (`--snapshot-in`) and for a load
//! into the running phone. The snapshot is compared by the options it was taken under, this phone's as it is made now
//! or as it was made before ([`crate::made_before`]), and under the behaviour number it was taken under, where that is
//! one this phone goes on from (`Assembled::goes_on`); one of another `--dsp` mode, or with a memory card in or out, is
//! refused before the machine is touched. A refusal says what took the snapshot where that is why ([`TakenBy`]).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::Assembled;
use ngfxe_emu_core::{ResultCode, VisitError};
use ngfxe_emu_machine::LoadError;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_spec::TakenBy;
use ngfxe_emu_state::SectionSource;

use crate::identity::{behaviour_in, identity_list, numbered_by, of_another_mode, taken_by, written_by};
use crate::made_before::{MadeBefore, taken};
use crate::open::{card_refusal, dsp_mode_refusal};

/// Why a snapshot was not restored.
pub(crate) struct NotRestored {
    pub(crate) error: LoadError,
    /// What took it, where that is why.
    pub(crate) by: Option<TakenBy>,
}

/// Restores the snapshot `file` (`label` names it in a refusal) into the session's machine `a`, made by the options `o`,
/// with the caller's extra sections `x`: what the phone has now that it had not when the snapshot was taken, in words.
///
/// # Errors
///
/// [`NotRestored`]: the machine is as it was, or broken ([`LoadError::Broken`]).
pub(crate) fn restore(
    o: &SessionOptions,
    a: &mut Assembled,
    file: &[u8],
    label: &str,
    x: &mut dyn SectionSource,
) -> Result<Vec<String>, NotRestored> {
    let (dsp, ours) = (&o.machine.dsp, a.behaviour());
    let behaviour = behaviour_in(file).filter(|n| a.goes_on(*n)).unwrap_or(ours);
    let taken = taken(o, a, file);
    let mode = taken.as_ref().map(|t| t.mode);
    let other_mode = dsp_mode_refusal(dsp, mode, label);
    let over_card = other_mode.is_none();
    if let Some(why) = other_mode.or_else(|| card_refusal(a, file, label)) {
        let error = LoadError::Refused(VisitError {
            code: ResultCode::ErrMismatch,
            why,
        });
        // a machine without its memory card has sections of another form than with it, which says nothing of a version
        let by = if over_card {
            numbered_by(file, behaviour)
        } else {
            written_by(file, behaviour, a.machine.registry())
        };
        let by = by.or_else(|| of_another_mode(file, &a.id, mode?, dsp.name()));
        return Err(NotRestored { error, by });
    }
    // a snapshot of this phone made before: restored under the identity it was taken under, then the machine's set back
    let before = taken.and_then(|t| t.before);
    let id = before.as_ref().map_or(a.id, |b| b.id);
    let other = before.is_some() || behaviour != ours;
    if other {
        a.machine.set_identity(identity_list(&id, dsp, behaviour));
    }
    // one taken when the die answered the UPP8M v3 pair's other id: tried once more with that id
    let r = crate::die_ids::restore_either(a, (dsp, behaviour), &id, file, label, x);
    if other {
        a.machine.set_identity(identity_list(&a.id, dsp, ours));
    }
    match r {
        Ok((_, other)) => {
            let made = before.iter().flat_map(MadeBefore::words);
            Ok(made.chain(other.iter().map(crate::die_ids::OtherId::words)).collect())
        }
        Err(error) => {
            let (LoadError::Refused(v) | LoadError::NoUndo(v) | LoadError::Broken { refused: v, .. }) = &error;
            let by = taken_by(file, &id, behaviour, a.machine.registry(), v);
            Err(NotRestored { error, by })
        }
    }
}
