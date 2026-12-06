// SPDX-License-Identifier: MPL-2.0

//! The DSP a phone runs with, the same in the browser and the desktop's core: the page's choice ([`DspMode`], kept per
//! browser, never in a phone's options), the phone's own DSP code unless a person chooses the stand-in; its words; how
//! its files are marked.
//!
//! LLE mode (the phone's own DSP code on the emulated Lead3) is only in the LLE module (`ngfxe_web_core_lle`, feature
//! `dsp-lle`): the worker loads it instead of the machine module by default; choosing the stand-in loads the machine
//! module. [`AVAILABLE`] says which module this is; the machine module refuses LLE mode before anything is read.
//!
//! An LLE phone gets the cell and the microphone its options name, as the stand-in does: its own DSP code registers, is
//! paged, takes and sends text messages and connects calls, its speech server hears the microphone, and a call's voice
//! goes through the DSP's own codec bit for bit (full rate, or enhanced full rate or AMR when the options name it:
//! `--net codec=`, the configuration's *Call speech codec*; AMR on family A, whose bearer offers it). The phone
//! attaches to GPRS through its own DSP code and has opened the operator's home page through it (`[C]` RH-20 04.08:
//! GPRS data, not yet a test). The page states what its network does
//! (`src/emulator/apps/ngfxe-app-ui/src/model/options/dsp.ts`).
//!
//! An LLE phone's snapshots are `snap-lle-…` and its rewind captures `rewind-lle-<step>.snap`: a snapshot restores in
//! the mode it was taken in ([`snapshot_of`]). Saved phones of both DSPs follow `MACHINE_BEHAVIOUR` alike: a saved
//! phone loads only on the machine behaviour it was saved on. As LLE mode runs below real time while the DSP is busy,
//! each sound is also kept whole in machine time (`crate::driver::takes`).

use ngfxe_app_proto::protocol::DspMode;
use ngfxe_emu_proto::options::DspChoice;

/// Whether this build has LLE mode: the LLE module (`dsp-lle`) and every native build (`ngfxe-emu-session` turns LLE
/// mode on natively: `ngfxe_emu_core::lle::DSP_LLE`).
pub const AVAILABLE: bool = cfg!(any(feature = "dsp-lle", not(target_arch = "wasm32")));

/// Why this module refuses the phone's own DSP code (the machine module): what the page is told.
pub const NOT_HERE: &str = "This module runs the stand-in only: the phone's own DSP code (LLE mode) is the LLE \
                            module's -- the page loads it when the launcher's DSP is the phone's own";

/// Whether the Lead3 runs the phone's own DSP code: LLE mode, shadowed or not; never in a build without LLE mode
/// ([`AVAILABLE`]), so the machine module's compiler drops what only LLE mode does (whole sounds, its artefacts' names,
/// its words) and the module every visitor loads stays small.
#[must_use]
pub fn lle(d: &DspChoice) -> bool {
    AVAILABLE && d.runs_own_code()
}

/// The mark a file name carries in LLE mode (`snap-lle-…`, `rewind-lle-…`, `sound-lle-…`); `""` for the stand-in.
#[must_use]
pub fn mark(d: &DspChoice) -> &'static str {
    if lle(d) { "-lle" } else { "" }
}

/// How the log and the notices name the DSP that runs, or `None` for the stand-in.
#[must_use]
pub fn running(d: &DspChoice) -> Option<&'static str> {
    match d {
        DspChoice::Hle => DspMode::Hle.running(),
        DspChoice::Lle => DspMode::Lle.running(),
        DspChoice::Shadow => Some("the phone's own DSP code, the stand-in predicting beside it (shadow)"),
        DspChoice::Null => Some("none behind the mailbox (null)"),
        DspChoice::Replay(_) => Some("a recorded transcript behind the mailbox (replay)"),
    }
}

/// The session's DSP for the page's choice in this module: the choice, or why this module cannot run it.
///
/// # Errors
/// [`NOT_HERE`], for the phone's own DSP code in the machine module.
pub fn choice(d: DspMode) -> Result<DspChoice, &'static str> {
    match d {
        DspMode::Lle if !AVAILABLE => Err(NOT_HERE),
        d => Ok(d.choice()),
    }
}

/// Whether a snapshot file of a phone's folder belongs to a session of `d`'s kind (`snap-lle-…` to LLE mode, any other
/// `snap-…` to the stand-in), so *Load the last snapshot* and a start from the newest snapshot take the newest of the
/// phone's own mode (the session refuses one of the other mode, naming `--dsp`).
#[must_use]
pub fn snapshot_of(d: &DspChoice, name: &str) -> bool {
    let lle_snap = name.starts_with("snap-lle-");
    name.starts_with("snap-") && name.ends_with(".snap") && lle_snap == lle(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_is_as_ever_and_lle_mode_is_named() {
        let (hle, lle_mode) = (DspMode::Hle.choice(), DspMode::Lle.choice());
        assert_eq!(DspMode::default(), DspMode::Hle);
        assert!(mark(&hle).is_empty() && running(&hle).is_none());
        assert_eq!(mark(&lle_mode), "-lle");
        assert_eq!(running(&lle_mode), Some("the phone's own DSP code"));
        assert_eq!(choice(DspMode::Hle), Ok(DspChoice::Hle));
        assert_eq!(choice(DspMode::Lle).is_ok(), AVAILABLE);
        // each mode's own snapshots
        assert!(snapshot_of(&hle, "snap-20260928-120000.snap"));
        assert!(!snapshot_of(&hle, "snap-lle-20260928-120000.snap"));
        assert!(snapshot_of(&lle_mode, "snap-lle-20260928-120000.snap"));
        assert!(!snapshot_of(&lle_mode, "snap-20260928-120000.snap"));
        assert!(!snapshot_of(&hle, "rewind-100000000.snap") && !snapshot_of(&lle_mode, "rewind-lle-1.snap"));
    }
}
