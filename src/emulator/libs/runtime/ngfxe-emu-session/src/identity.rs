// SPDX-License-Identifier: MPL-2.0

//! The options identity: which machine-shaping options a snapshot was taken under, so a restore under other options is
//! refused (the D4SN header's `+24`, `ngfxe-emu-state`'s `SnapId::options`). It is exactly FNV-1a-64 of
//! `identity_text`, cut as a 1,024-byte buffer cuts it, over the spellings the user gave for `--lcd`, `--sim`,
//! `--camera`, `--battery` and `--adc`, so a snapshot taken under the same identity elsewhere restores here. The text
//! has one formatter, the assembly's (`ngfxe_assembly::options_text`), which a machine built without a session hashes
//! too; this module chooses which session options it prints. The cell's settings and the landmarks are checked by
//! their models' sections instead; keys, scripts and observers are inputs of a run, not what it runs on.
//!
//! The DSP mode: HLE mode's identity is the text's hash. Any other `--dsp` mode folds its name into that hash with a
//! second FNV-1a-64 step, outside the text's 1,023 bytes, so the cut cannot drop it. [`mode_identities`] gives the
//! identity under each mode, so a restore across modes is refused with a reason that names `--dsp`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::{OptionsText, options_text};
use ngfxe_digest::fnv::{fnv1a64, fnv1a64_of};
use ngfxe_emu_core::{ResultCode, VisitError};
use ngfxe_emu_proto::options::{DspChoice, JedecId, SessionOptions, Watchdog};
use ngfxe_emu_spec::{Apart, TakenBy};
use ngfxe_emu_state::Registry;
use ngfxe_emu_state::d4sn::{self, SnapId};

use crate::spec::panel_name;

/// What the identity reads from the resolved board rather than from the options.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct IdentityFacts<'a> {
    /// The board's first panel (`None`: it lists none, and the run has none unless `--lcd` names one).
    pub first_panel: Option<&'a str>,
    /// The JEDEC triple its NOR answers (`--flash-id` replaces it).
    pub jedec: JedecId,
}

/// The identity's text: the assembly's [`options_text`] (cut at `OPTIONS_TEXT_MAX` bytes) over the session's options,
/// with the spellings as given, the JEDEC triple as typed and `--fit` when something is fitted. The boot-ROM discovery
/// record is not printed: nothing reads it.
#[must_use]
pub(crate) fn identity_text(o: &SessionOptions, board: &IdentityFacts<'_>) -> Vec<u8> {
    let jedec = o.board.flash_id.unwrap_or(board.jedec);
    let fit = fit_spelling(&o.board.fitted);
    options_text(&OptionsText {
        lcd: panel_name(o.board.lcd.as_deref(), board.first_panel),
        sim: &o.sim.spec,
        camera: o.camera.spelling(),
        battery: o.battery.cell.as_deref().unwrap_or("-"),
        net: o.net.cell.on,
        nor_instant: o.machine.nor_instant,
        irq_deliver: o.machine.irq_deliver,
        wdt_strict: o.machine.watchdog == Watchdog::Strict,
        brom_legacy: o.machine.bootrom_legacy,
        osmo: o.machine.osmo,
        adc: o.battery.adc.as_deref().unwrap_or("-"),
        poll_k: o.instruments.poll_k,
        flash_id: [jedec.mfr, jedec.dev, jedec.ext],
        fit: &fit,
    })
}

/// `--fit` as the options text spells it: each `CONNECTOR=ACCESSORY` in the order given, joined by commas; empty when
/// nothing is fitted.
#[must_use]
fn fit_spelling(fitted: &[ngfxe_emu_proto::options::Fitted]) -> String {
    fitted
        .iter()
        .map(ngfxe_emu_proto::options::Fitted::spelling)
        .collect::<Vec<_>>()
        .join(",")
}

/// The options identity: FNV-1a-64 of [`identity_text`] in HLE mode; in any other `--dsp` mode that hash folded with
/// the mode's name ([`fold_mode`]).
#[must_use]
pub(crate) fn options_identity(o: &SessionOptions, board: &IdentityFacts<'_>) -> u64 {
    fold_mode(fnv1a64_of(&identity_text(o, board)), o.machine.dsp.name())
}

/// The HLE mode's options identity `c` under the `--dsp` mode named `mode`: `c` itself for `hle`, else the FNV-1a-64 of
/// the mode's name continued from `c`.
#[must_use]
pub fn fold_mode(c: u64, mode: &str) -> u64 {
    if mode == DspChoice::Hle.name() {
        c
    } else {
        fnv1a64(c, mode.as_bytes())
    }
}

/// The options identity of `o` under each `--dsp` mode ([`DspChoice::NAMES`]'s order): what a restore compares a
/// snapshot's identity with to tell a mode mismatch from the other option mismatches.
#[must_use]
pub fn mode_identities(o: &SessionOptions, board: &IdentityFacts<'_>) -> [(&'static str, u64); 5] {
    let c = fnv1a64_of(&identity_text(o, board));
    DspChoice::NAMES.map(|m| (m, fold_mode(c, m)))
}

/// The identity list of a version-3 snapshot's `machine` section: the header's four identities (the options' with the
/// DSP mode folded in), the DSP mode, and the machine's behaviour number (`Assembled::behaviour`), each named as a
/// refusal names it. Public for a machine assembled beside the session that restores the session's snapshots.
#[must_use]
pub fn identity_list(id: &SnapId, dsp: &DspChoice, behaviour: u32) -> Vec<(&'static str, u64)> {
    alloc::vec![
        ("the machine configuration", id.machine_config),
        ("the firmware", id.firmware),
        ("the machine options (the DSP mode folded in)", id.options),
        ("the die", id.die),
        ("the DSP mode (--dsp)", fnv1a64_of(dsp.name().as_bytes())),
        ("the machine's behaviour (MACHINE_BEHAVIOUR)", u64::from(behaviour)),
    ]
}

/// The behaviour number the snapshot `file` was taken under: the last of its identity list ([`identity_list`]), which
/// holds the header's four identities as the header does and the DSP mode before it. `None` for HLE mode's, which has
/// no list, and for bytes that are no snapshot.
#[must_use]
pub(crate) fn behaviour_in(file: &[u8]) -> Option<u32> {
    /// The header's four identities.
    const IDS: core::ops::Range<usize> = 8..40;
    let f = d4sn::File::parse(file, "").ok()?;
    let list = f.payload(f.section("machine")?);
    let ids = file.get(IDS)?;
    let at = list.windows(ids.len()).position(|w| w == ids)? + ids.len();
    let number = list.get(at + 8..)?.first_chunk::<8>()?;
    u32::try_from(u64::from_le_bytes(*number)).ok()
}

/// Which other version of ngfxe wrote the snapshot `file`, by its container and the behaviour number it was taken under
/// (`behaviour` is the machine's) alone. `None` where neither says so, and for bytes that are no snapshot.
#[must_use]
pub(crate) fn numbered_by(file: &[u8], behaviour: u32) -> Option<TakenBy> {
    if d4sn::version_of(file).is_some_and(|v| v > d4sn::VERSION_4) {
        return Some(TakenBy::Later);
    }
    match behaviour_in(file)? {
        n if n > behaviour => Some(TakenBy::Later),
        n if n < behaviour => Some(TakenBy::Earlier),
        _ => None,
    }
}

/// Which other version of ngfxe wrote the snapshot `file`, by what it holds alone: its numbers ([`numbered_by`]), or the
/// form of a section, whichever it is, that the machine (`registry`) has too and does not read so. `None` where nothing
/// in it says so, and for bytes that are no snapshot.
#[must_use]
pub(crate) fn written_by(file: &[u8], behaviour: u32, registry: &Registry) -> Option<TakenBy> {
    if let Some(by) = numbered_by(file, behaviour) {
        return Some(by);
    }
    d4sn::File::parse(file, "").ok()?.sections.iter().find_map(|s| {
        let ours = registry.entries().iter().find(|e| e.name == s.name)?;
        if s.version > ours.version {
            Some(TakenBy::Later)
        } else {
            (s.version < ours.reads_from).then_some(TakenBy::Earlier)
        }
    })
}

/// Which other version of ngfxe took the snapshot `file` of this phone, where that is why `refused` was said of it under
/// the identity `id`: it was written by another ([`written_by`]), its board is described otherwise here, or a section is
/// missing in it or one too many. `None` where it is the phone that is another now (its options, its flash image), or
/// the file is damaged. Another phone's reads as another version's too: whose it is, the host knows ([`Apart::Phone`]).
#[must_use]
pub(crate) fn taken_by(
    file: &[u8],
    id: &SnapId,
    behaviour: u32,
    registry: &Registry,
    refused: &VisitError,
) -> Option<TakenBy> {
    if refused.code != ResultCode::ErrMismatch {
        return None;
    }
    if let Some(by) = written_by(file, behaviour, registry) {
        return Some(by);
    }
    let its = d4sn::read_header(file, "").ok()?.id;
    let same_phone = (its.firmware, its.options, its.die) == (id.firmware, id.options, id.die);
    (its.machine_config != id.machine_config || same_phone).then_some(TakenBy::Earlier)
}

/// What the identities of the snapshot `file` say of a session under `id` that refused it. `None` where they are the
/// session's, or the file is no snapshot this build reads.
#[must_use]
pub(crate) fn apart(file: &[u8], id: &SnapId) -> Option<Apart> {
    let its = d4sn::read_header(file, "").ok()?.id;
    if its.firmware != id.firmware {
        Some(Apart::Phone)
    } else if its.die != id.die {
        Some(Apart::Die)
    } else {
        (its.options != id.options).then_some(Apart::Options)
    }
}

/// This phone's own snapshot `file` of the `--dsp` mode `mode`, where the session under `id` runs `mine`; `None` for one
/// of the same mode, and of another firmware.
#[must_use]
pub(crate) fn of_another_mode(file: &[u8], id: &SnapId, mode: &'static str, mine: &str) -> Option<TakenBy> {
    let firmware = d4sn::read_header(file, "").ok()?.id.firmware;
    (mode != mine && firmware == id.firmware).then_some(TakenBy::Mode(mode))
}

/// The mode of `modes` ([`mode_identities`]) under which the options identity is `got`.
#[must_use]
pub(crate) fn mode_of(modes: &[(&'static str, u64); 5], got: u64) -> Option<&'static str> {
    modes.iter().find(|(_, id)| *id == got).map(|(m, _)| *m)
}

/// The refusal of a snapshot taken in the `--dsp` mode `its` by a session that runs `mine`; `None` for the same mode.
#[must_use]
pub(crate) fn mode_refusal(its: &str, mine: &str, label: &str) -> Option<String> {
    (its != mine).then(|| format!("{label} was taken with --dsp {its}; this session runs --dsp {mine}"))
}

#[cfg(test)]
mod tests {
    use ngfxe_assembly::OPTIONS_TEXT_MAX;
    use ngfxe_emu_proto::options::BootromDiscovery;

    use super::*;

    /// Whose a refused snapshot is, by its header's identities alone, the firmware's first, and which version took it,
    /// told of another phone's too.
    #[test]
    fn a_refused_snapshot_is_told_apart_by_its_identities() {
        let mine = SnapId {
            machine_config: 1,
            firmware: 2,
            options: 3,
            die: 4,
        };
        let file = |id: SnapId| {
            let info = d4sn::SnapInfo {
                id,
                tick: 0,
                steps: 0,
                payload_len: 0,
            };
            d4sn::write_v(d4sn::VERSION_3, &info, &[])
        };
        let no = VisitError {
            code: ResultCode::ErrMismatch,
            why: String::new(),
        };
        for (its, whose, by) in [
            (mine, None, Some(TakenBy::Earlier)),
            (SnapId { options: 9, ..mine }, Some(Apart::Options), None),
            (SnapId { die: 9, ..mine }, Some(Apart::Die), None),
            (
                SnapId {
                    machine_config: 9,
                    die: 9,
                    ..mine
                },
                Some(Apart::Die),
                Some(TakenBy::Earlier),
            ),
            (
                SnapId {
                    machine_config: 9,
                    firmware: 9,
                    options: 9,
                    die: 9,
                },
                Some(Apart::Phone),
                Some(TakenBy::Earlier),
            ),
        ] {
            let f = file(its);
            assert_eq!(apart(&f, &mine), whose);
            assert_eq!(taken_by(&f, &mine, 1, &Registry::default(), &no), by);
        }
        assert_eq!(apart(b"no snapshot", &mine), None);
    }

    /// The identity's default camera spelling is the assembly's default (a copy by the copy rule: the assembly
    /// reaches no protocol crate), so a machine made with the defaults restores under either.
    #[test]
    fn the_cameras_default_spelling_is_the_assembly_default() {
        assert_eq!(
            ngfxe_assembly::Spellings::default().camera,
            ngfxe_emu_proto::options::PATTERN
        );
    }

    const BOARD: IdentityFacts<'static> = IdentityFacts {
        first_panel: Some("lds172"),
        jedec: JedecId {
            mfr: 0xEC,
            dev: 0x22F0,
            ext: 0xE4,
        },
    };

    #[test]
    fn the_default_text_is_the_recorded_one() {
        let o = SessionOptions::default();
        assert_eq!(
            core::str::from_utf8(&identity_text(&o, &BOARD)).unwrap(),
            "lcd=lds172;sim=mini;camera=pattern;battery=-;net=1;nor-instant=0;irq=1;wdt=1;brom=0;osmo=1;adc=-;\
             poll-k=1000;flash-id=00EC:22F0:00E4"
        );
    }

    #[test]
    fn spellings_are_hashed_raw_and_long_text_is_cut() {
        let mut o = SessionOptions::default();
        o.battery.cell = Some(String::from("50"));
        let a = options_identity(&o, &BOARD);
        o.battery.cell = Some(String::from("50.0"));
        assert_ne!(a, options_identity(&o, &BOARD), "a spelling is part of the identity");
        o.battery.adc = Some("1=1,".repeat(400));
        assert_eq!(identity_text(&o, &BOARD).len(), OPTIONS_TEXT_MAX);
    }

    /// A JEDEC triple is printed as typed (32 bits each, where the NOR answers 16); the boot-ROM discovery record,
    /// which no flag sets and nothing reads, is not.
    #[test]
    fn the_typed_triple_is_printed_and_a_discovery_record_is_not() {
        let mut o = SessionOptions::default();
        o.board.flash_id = Some(JedecId {
            mfr: 0x1_0089,
            dev: 0x8872,
            ext: 0,
        });
        let without = identity_text(&o, &BOARD);
        o.machine.bootrom_discovery = Some(BootromDiscovery { memcpy: true, r0: 0x2A });
        let text = identity_text(&o, &BOARD);
        assert_eq!(text, without);
        let text = core::str::from_utf8(&text).unwrap();
        assert!(text.contains(";wdt=1;brom=0;"), "{text}");
        assert!(text.ends_with(";poll-k=1000;flash-id=10089:8872:0000"), "{text}");
    }

    /// HLE mode's identity is the text's hash; every other mode's differs from it and from each other, even where the
    /// text is cut at 1,023 bytes; a snapshot of another mode is refused by its mode's name.
    #[test]
    fn the_dsp_mode_folds_outside_the_text() {
        let mut o = SessionOptions::default();
        let c = fnv1a64_of(&identity_text(&o, &BOARD));
        assert_eq!(options_identity(&o, &BOARD), c, "HLE mode: the text's hash");
        let modes = mode_identities(&o, &BOARD);
        assert_eq!(modes[0], ("hle", c));
        for (i, (m, id)) in modes.iter().enumerate() {
            assert!(modes[..i].iter().all(|(_, other)| other != id), "{m}");
        }
        o.machine.dsp = DspChoice::Null;
        assert_eq!(options_identity(&o, &BOARD), modes[1].1);
        assert_ne!(options_identity(&o, &BOARD), c);
        // past the cut: the text is the same 1,023 bytes in both modes, the identities still differ
        o.battery.adc = Some("1=1,".repeat(400));
        let cut = identity_text(&o, &BOARD);
        assert_eq!(cut.len(), OPTIONS_TEXT_MAX);
        let null = options_identity(&o, &BOARD);
        o.machine.dsp = DspChoice::Hle;
        assert_eq!(identity_text(&o, &BOARD), cut);
        assert_ne!(options_identity(&o, &BOARD), null);
        // a restore across modes names --dsp; one of the other mismatches keeps the general words
        let modes = mode_identities(&o, &BOARD);
        let its = mode_of(&modes, null).unwrap();
        assert_eq!(
            mode_refusal(its, "hle", "s.snap").as_deref(),
            Some("s.snap was taken with --dsp null; this session runs --dsp hle")
        );
        assert_eq!(mode_of(&modes, 42), None);
        assert_eq!(mode_refusal(its, "null", "s.snap"), None, "the same mode");
    }
}
