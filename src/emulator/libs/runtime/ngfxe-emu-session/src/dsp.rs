// SPDX-License-Identifier: MPL-2.0

//! The DSP implementation, resolved at the edge (`docs/architecture/processors-and-dsp.md#which-runs-by-default`).
//! What a frontend was told about the DSP (nothing, one implementation, or one per DSP slot path) becomes the
//! session's single [`DspChoice`] here, before the session opens. This keeps the saved options' shape (options
//! formats 6 and 7 carry one choice for the whole board), so a stored phone's options, identity and output do not
//! change.
//!
//! - Told nothing ([`DspRequest::Default`]): each slot runs its default (`ngfxe_catalogue::dsp::default_of`). Where
//!   this build of ngfxe does not offer it (a build without LLE mode, such as the web's machine module, cannot run the
//!   DSP's own code), the slot runs the first thing this build offers instead (`DspSlotInfo::runs_when_told_nothing`:
//!   the stand-in, where it has admitted the program), and the note says so. Where it offers nothing, the request is
//!   refused (`NOTHING_RUNS`).
//! - Told one implementation ([`DspRequest::All`], `--dsp lle`): every slot runs it.
//! - Told per slot ([`DspRequest::PerSlot`], `--dsp cmt.dsp=lle,ape.dsp=null`): each named slot runs what it was
//!   given, the others their defaults. A slot is named by its path, or by its bare agent id where only one slot of the
//!   board carries it.
//! - The stand-in by name (`--dsp hle`, or `hle` for a slot) runs only a program the slot's offer admits, and is
//!   refused anywhere else ([`NOT_ADMITTED`]). An image no registered build names, or a build whose program the
//!   stand-in was never measured on, runs the DSP's own code.
//!
//! A board whose step node's slots would run different implementations is refused. The DSP of a node beside the step node
//! runs its own code alone, and the session's choice is not its: a request that gives it another is refused.
//!
//! A frontend that builds its options itself (a replay from the log's options, a kept phone, a test) does not come
//! through here: its `MachineOptions::dsp` is explicit.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::{DspSlotInfo, dsp_slots_on};
use ngfxe_catalogue::Resolved;
use ngfxe_catalogue::dsp::NOT_ADMITTED;
use ngfxe_desc::{Board, Build, DspImpl, FirmwarePairing, Product};
use ngfxe_emu_proto::options::{DspChoice, SessionOptions};

use crate::inputs::SessionInputs;

pub use ngfxe_assembly::DspSlotInfo as SlotInfo;
/// What a frontend was told about the DSP (`--dsp`), parsed by `ngfxe-emu-spec` and resolved here.
pub use ngfxe_emu_spec::dsp::DspRequest;

/// Every DSP slot of the resolved machine `r`, in board order, each with its default and what this build of ngfxe can
/// run there, from the image alone (no medium supplied beside it). `ngfxe identify --json` reports it.
#[must_use]
pub fn slots(r: &Resolved) -> Vec<SlotInfo> {
    ngfxe_assembly::dsp_slots(r, &[])
}

/// A default as the session's choice. `None` for an instrument (replay, shadow), which is never a default
/// (`ngfxe_catalogue::dsp::check`).
#[must_use]
pub fn choice_of(i: DspImpl) -> Option<DspChoice> {
    match i {
        DspImpl::Lle => Some(DspChoice::Lle),
        DspImpl::Hle => Some(DspChoice::Hle),
        DspImpl::Null => Some(DspChoice::Null),
        DspImpl::Replay | DspImpl::Shadow => None,
    }
}

/// The DSP of a session, resolved: its single choice, and what it was made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DspEdge {
    /// The session's choice (`MachineOptions::dsp`).
    pub choice: DspChoice,
    /// Every DSP slot of the board with what it runs, in the board's order.
    pub slots: Vec<(String, DspChoice)>,
    /// Each slot's default and offer.
    pub info: Vec<DspSlotInfo>,
    /// Set when a session told nothing runs something other than `DspChoice::default` (the stand-in), or other than
    /// a slot's default: which slot runs what, and why.
    pub note: Option<String>,
}

/// The machine a DSP request is resolved against: the board, and the build and pairing that say its slots' defaults.
#[derive(Clone, Copy, Debug)]
pub struct DspMachine<'a> {
    /// The board.
    pub board: &'a Board,
    /// The product whose pairing matched the image, if any.
    pub product: Option<&'a Product>,
    /// Its pairing: the rule for every build of its designator.
    pub pairing: Option<&'a FirmwarePairing>,
    /// The image's registered build, if any: its override of the rule.
    pub build: Option<&'a Build>,
    /// Keys (`<node>.<slot>`) of the media supplied beside the image, which the offer reads where a DSP's program is a
    /// ROM on the die.
    pub media: &'a [&'a str],
}

/// The resolved machine, with no medium supplied beside its image.
impl<'a> From<&'a Resolved> for DspMachine<'a> {
    fn from(r: &'a Resolved) -> Self {
        DspMachine {
            board: r.board,
            product: r.product,
            pairing: r.pairing,
            build: r.build,
            media: &[],
        }
    }
}

/// Where a slot's default comes from, for [`DspEdge::note`].
fn by_whose_word(m: &DspMachine<'_>, path: &str) -> String {
    let overridden = m.build.and_then(|b| b.dsp).and_then(|d| d.slot(path)).is_some();
    match (m.build, m.product, m.pairing) {
        (Some(b), _, _) if overridden => format!("build {}'s default", b.id),
        (_, Some(p), Some(_)) => format!(
            "the rule for every {} build that states no default of its own",
            p.designator
        ),
        _ => String::from("an image nothing pairs runs the DSP's own code"),
    }
}

/// `request` against the resolved machine `r` ([`resolve_on`]).
///
/// # Errors
///
/// [`resolve_on`]'s.
pub fn resolve(request: &DspRequest, r: &Resolved) -> Result<DspEdge, String> {
    resolve_on(request, &DspMachine::from(r))
}

/// The refusal when a slot's default is not offered in this build and nothing else is
/// ([`DspSlotInfo::runs_when_told_nothing`]).
const NOTHING_RUNS: &str = "this build of ngfxe runs nothing this DSP can run: its own code needs LLE mode, which \
                                this build leaves out, and the stand-in has not admitted its program";

/// The refusal of anything but its own code for a DSP that no session's choice reaches ([`DspSlotInfo::step`]).
const OWN_CODE_ALONE: &str = "this DSP runs its own code alone; name the others by their slots (--dsp SLOT=IMPL)";

/// A slot's refusal `words` ([`NOTHING_RUNS`], [`NOT_ADMITTED`]), naming slot `i` when the board has more than one
/// DSP slot (`n`).
fn slot_words(i: &DspSlotInfo, n: usize, words: &str) -> String {
    if n > 1 {
        format!("slot {}: {words}", i.path)
    } else {
        String::from(words)
    }
}

/// The implementation every slot in `chosen` (the step node's: its path, what it would run) agrees on, which becomes the
/// session's: the saved options carry one (options formats 6 and 7). `Ok(None)` for a board with no DSP slot; `Err`
/// naming two slots that differ.
fn agree(chosen: &[(String, DspChoice)]) -> Result<Option<&DspChoice>, String> {
    let Some(((first_path, first), rest)) = chosen.split_first() else {
        return Ok(None);
    };
    match rest.iter().find(|(_, v)| v != first) {
        None => Ok(Some(first)),
        Some((path, other)) => Err(format!(
            "{first_path} would run {} and {path} {}: a session runs one DSP implementation for the whole board",
            first.name(),
            other.name()
        )),
    }
}

/// `request` against the machine `m`: each slot runs what the request gives it, else its default, and the slots fold
/// into the session's single choice. The stand-in given by name runs only where the slot's offer admits the program the
/// build records for the slot (an image no registered build names records none).
///
/// # Errors
///
/// For the frontend to print after `--dsp`: a slot the board lacks, a bare agent id two slots carry, the stand-in given
/// for a program it has not admitted ([`NOT_ADMITTED`]), anything but its own code given for the DSP of a node beside the
/// step node, a slot told nothing on which this build can run nothing (`NOTHING_RUNS`), or slots that would run
/// different implementations.
pub fn resolve_on(request: &DspRequest, m: &DspMachine<'_>) -> Result<DspEdge, String> {
    let info = dsp_slots_on(m.board, m.build, m.pairing, m.media);
    let slots = ngfxe_catalogue::dsp::slots_run(m.board, m.pairing);
    let given: Vec<Option<DspChoice>> = match request {
        DspRequest::Default => alloc::vec![None; slots.len()],
        DspRequest::All(c) => alloc::vec![Some(c.clone()); slots.len()],
        DspRequest::PerSlot(named) => ngfxe_catalogue::dsp::assign(m.board, &slots, named)?,
    };
    let mut out: Vec<(String, DspChoice)> = Vec::new();
    // slots told nothing that run something other than their default, for the note
    let mut instead: Vec<String> = Vec::new();
    for (i, given) in info.iter().zip(given) {
        let c = match given {
            Some(DspChoice::Hle) if !i.offered.contains(&DspImpl::Hle) => {
                return Err(slot_words(i, info.len(), NOT_ADMITTED));
            }
            Some(c) if !i.step && c != DspChoice::Lle => return Err(slot_words(i, info.len(), OWN_CODE_ALONE)),
            Some(c) => c,
            None => {
                let runs = i
                    .runs_when_told_nothing()
                    .ok_or_else(|| slot_words(i, info.len(), NOTHING_RUNS))?;
                if runs != i.default {
                    instead.push(format!(
                        "{}'s default, {}, is not offered by this build of ngfxe",
                        i.path,
                        i.default.name()
                    ));
                }
                choice_of(runs).ok_or_else(|| {
                    format!(
                        "slot {}'s default is {:?}, an instrument: no build may state it",
                        i.path, runs
                    )
                })?
            }
        };
        out.push((i.path.clone(), c));
    }
    // one choice (options formats 6 and 7): every slot of the step node must agree
    let step: Vec<_> = info
        .iter()
        .zip(&out)
        .filter(|(i, _)| i.step)
        .map(|(_, c)| c.clone())
        .collect();
    let choice = match agree(&step)? {
        Some(c) => c.clone(),
        // a board with no DSP has nothing to choose; an explicit choice stands as given
        None => match request {
            DspRequest::All(c) => c.clone(),
            _ => DspChoice::default(),
        },
    };
    let note = if instead.is_empty() {
        (*request == DspRequest::Default && choice != DspChoice::default()).then(|| {
            let what: Vec<String> = out
                .iter()
                .map(|(p, c)| format!("{p} runs {} ({})", c.name(), by_whose_word(m, p)))
                .collect();
            format!("--dsp not given: {}", what.join("; "))
        })
    } else {
        let what: Vec<String> = out.iter().map(|(p, c)| format!("{p} runs {}", c.name())).collect();
        Some(format!("--dsp not given: {} ({})", what.join("; "), instead.join("; ")))
    };
    Ok(DspEdge {
        choice,
        slots: out,
        info,
        note,
    })
}

/// The DSP the session `o` would open with `inputs`, for `request`. The image is read and resolved to its board as
/// [`Session::open`](crate::Session::open) does first, with nothing built or printed. `Ok(None)` when no machine
/// resolves (no image, or a refused one): the session refuses it later. A frontend need not call this for one
/// implementation other than the stand-in, which stands as given.
///
/// # Errors
///
/// [`resolve`]'s.
pub fn at_the_edge(
    o: &SessionOptions,
    inputs: &SessionInputs,
    request: &DspRequest,
) -> Result<Option<DspEdge>, String> {
    let Some(src) = o.media.image.as_ref() else {
        return Ok(None);
    };
    let Ok(res) = crate::open::resolve(&crate::open::image_spec(src, o, inputs), o.board.id.as_deref()) else {
        return Ok(None);
    };
    let media: Vec<&str> = inputs
        .media
        .iter()
        .map(|(slot, _)| slot.0.as_str())
        .filter(|s| *s != crate::open::media::SIM)
        .collect();
    let m = DspMachine {
        media: &media,
        ..DspMachine::from(&res.resolved)
    };
    resolve_on(request, &m).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_proto::common::HostPath;

    /// The protocol's `--dsp` names are the framework's, in order (copies by the copy rule: the protocol reaches no
    /// framework crate).
    #[test]
    fn the_protocols_dsp_names_are_the_frameworks() {
        assert_eq!(DspChoice::NAMES, DspImpl::ALL.map(DspImpl::name));
    }

    #[test]
    fn dsp_takes_one_implementation_for_every_slot_or_a_choice_per_slot() {
        // one implementation for every slot
        for (s, c) in [
            ("hle", DspChoice::Hle),
            ("null", DspChoice::Null),
            ("lle", DspChoice::Lle),
            ("shadow", DspChoice::Shadow),
            ("replay:a.mdit", DspChoice::Replay(HostPath(String::from("a.mdit")))),
            // a file name may contain the per-slot form's `=` and `,`
            (
                "replay:a=b,c.mdit",
                DspChoice::Replay(HostPath(String::from("a=b,c.mdit"))),
            ),
        ] {
            let r = DspRequest::parse(s);
            assert_eq!(r, Some(DspRequest::All(c)), "{s}");
            assert_eq!(r.and_then(|r| r.spelling()).as_deref(), Some(s));
        }
        // per slot: a path or a bare agent id, in the order given
        let per = |v: &[(&str, DspChoice)]| {
            Some(DspRequest::PerSlot(
                v.iter().map(|(n, c)| (String::from(*n), c.clone())).collect(),
            ))
        };
        assert_eq!(DspRequest::parse("cmt.dsp=lle"), per(&[("cmt.dsp", DspChoice::Lle)]));
        assert_eq!(
            DspRequest::parse("cmt.dsp=lle,ape.dsp=null"),
            per(&[("cmt.dsp", DspChoice::Lle), ("ape.dsp", DspChoice::Null)])
        );
        assert_eq!(
            DspRequest::parse("cdsp=hle,adsp=replay:t.mdit"),
            per(&[
                ("cdsp", DspChoice::Hle),
                ("adsp", DspChoice::Replay(HostPath(String::from("t.mdit"))))
            ])
        );
        assert_eq!(
            DspRequest::parse("cmt.dsp=lle,ape.dsp=null")
                .and_then(|r| r.spelling())
                .as_deref(),
            Some("cmt.dsp=lle,ape.dsp=null")
        );
        // refused: no implementation, no slot, a slot twice, a name that is no slot's
        for bad in [
            "",
            "fast",
            "cmt.dsp",
            "cmt.dsp=",
            "=lle",
            "cmt.dsp=fast",
            "cmt.dsp=lle,",
            "cmt.dsp=lle,cmt.dsp=hle",
            "Cmt.dsp=lle",
            "cmt dsp=lle",
            "replay:",
        ] {
            assert_eq!(DspRequest::parse(bad), None, "{bad:?}");
        }
        assert_eq!(DspRequest::Default.spelling(), None);
    }

    #[test]
    fn one_session_carries_one_implementation_until_format_8() {
        let chosen = |v: &[(&str, DspChoice)]| -> Vec<(String, DspChoice)> {
            v.iter().map(|(n, c)| (String::from(*n), c.clone())).collect()
        };
        // a board's slots agree: that implementation is the session's
        assert_eq!(
            agree(&chosen(&[("cmt.dsp", DspChoice::Hle)])),
            Ok(Some(&DspChoice::Hle))
        );
        assert_eq!(
            agree(&chosen(&[("ape.cdsp", DspChoice::Lle), ("ape.adsp", DspChoice::Lle)])),
            Ok(Some(&DspChoice::Lle))
        );
        // they differ: refused, both named
        assert_eq!(
            agree(&chosen(&[("cmt.dsp", DspChoice::Lle), ("ape.dsp", DspChoice::Null)])),
            Err(String::from(
                "cmt.dsp would run lle and ape.dsp null: a session runs one DSP implementation for the whole board"
            ))
        );
        // a board with no DSP slot has nothing to choose
        assert_eq!(agree(&chosen(&[])), Ok(None));
    }

    #[test]
    fn a_default_is_never_an_instrument() {
        assert_eq!(choice_of(DspImpl::Lle), Some(DspChoice::Lle));
        assert_eq!(choice_of(DspImpl::Hle), Some(DspChoice::Hle));
        assert_eq!(choice_of(DspImpl::Null), Some(DspChoice::Null));
        assert_eq!(choice_of(DspImpl::Replay), None);
        assert_eq!(choice_of(DspImpl::Shadow), None);
    }
}
