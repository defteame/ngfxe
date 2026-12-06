// SPDX-License-Identifier: MPL-2.0

//! What a frontend was told about the DSP ([`DspRequest`], `--dsp`): nothing, one implementation, or one per DSP slot,
//! as written and read. The session resolves it against the image's board (`ngfxe_emu_session::dsp`, which re-exports
//! the type).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_proto::options::DspChoice;

/// What a frontend was told about the DSP (`--dsp`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum DspRequest {
    /// Nothing: every slot runs its default.
    #[default]
    Default,
    /// One implementation for every slot (`--dsp lle`).
    All(DspChoice),
    /// An implementation per named slot (`--dsp cmt.dsp=lle,ape.dsp=null`), in the order given; a slot not named runs
    /// its default.
    PerSlot(Vec<(String, DspChoice)>),
}

impl DspRequest {
    /// What `--dsp` wants, for a refusal.
    pub const WANT: &'static str = "want hle, null, replay:FILE, lle or shadow -- for every DSP slot, or per slot as \
                                    SLOT=IMPL[,SLOT=IMPL...] (a slot is NODE.AGENT: `ngfxe identify --json` lists a board's)";

    /// `--dsp`'s value: one implementation ([`DspChoice::parse`]: `hle`, `null`, `replay:FILE`, `lle`, `shadow`), or
    /// `SLOT=IMPL[,SLOT=IMPL…]` with a slot `<node>.<agent>` or a bare agent id. `None` for anything else, a slot named
    /// twice included.
    #[must_use]
    pub fn parse(s: &str) -> Option<DspRequest> {
        if let Some(c) = DspChoice::parse(s) {
            return Some(DspRequest::All(c));
        }
        let mut slots: Vec<(String, DspChoice)> = Vec::new();
        for part in s.split(',') {
            let (slot, value) = part.split_once('=')?;
            let named = !slot.is_empty()
                && slot
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_'));
            if !named || slots.iter().any(|(n, _)| n == slot) {
                return None;
            }
            slots.push((String::from(slot), DspChoice::parse(value)?));
        }
        Some(DspRequest::PerSlot(slots))
    }

    /// The request as `--dsp` spells it; `None` for [`DspRequest::Default`] (the flag left out).
    #[must_use]
    pub fn spelling(&self) -> Option<String> {
        let one = |c: &DspChoice| match c {
            DspChoice::Replay(f) => format!("replay:{}", f.as_str()),
            other => String::from(other.name()),
        };
        match self {
            DspRequest::Default => None,
            DspRequest::All(c) => Some(one(c)),
            DspRequest::PerSlot(v) => Some(
                v.iter()
                    .map(|(n, c)| format!("{n}={}", one(c)))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        }
    }
}
