// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 S40 procedure (factory revision 3): each stage's command line as session options, its checks as code.
//! `tests/tests/factory.rs` holds each stage's options equal to what `ngfxe run` parses from the command line below.
//!
//! | Stage | Command line | Here |
//! |---|---|---|
//! | the inputs | — | the facade: [`crate::inputs`] |
//! | A — the phone's first boot extracts its content | `--firmware MCU --ppm ucp.win --pmm pmm.flat --irq-deliver --steps 2000000000 --fbus-send <delay>:6D:00010044 --fbus-until 6D:45:20M --nor-out stageA.nor`; a store that is not a product file's goes where its writer puts it (`--pmm pmm.flat --pmm-base <base>`), and with no store there is no `--pmm` | [`stage_a`] |
//! | the check | — | `ngfxe_fw_facade::fm::compare` |
//! | FINAL — the window erased, the language pack laid | `--flash stageA.nor --ppm ppm.win --steps 0 --nor-out laid.nor` | [`final_lay`] |
//! | C — the factory set, the switch-off | `--flash laid.nor --net off --steps 1500000000 --fbus-send 900000000:43:00010001000000000002 --fbus-send 1100000000:15:000100050000 --nor-out final.nor` | [`stage_c`] |
//! | ngfxe's own settings | — on the die stage C left, each record written as the phone writes it (Auto-update of date and time On; the 8310's record of its voice tags' SIM card) | `crate::make::settings` |
//!
//! Pinned machine options: no landmark set (panic interception off), IRQ delivery on, the built-in SIM, and no network
//! in stage C (a phone in a factory fixture camps on no cell, so the die does not depend on the virtual cell). Each
//! stage's options name the HLE behind the MDI, whatever `--dsp`'s default; `crate::make::with_dsp` sets the recipe's
//! DSP (the HLE for the six builds), so work on the LLE never moves their dies. The stage runs live in `crate::make`,
//! which the procedures share.

use ngfxe_desc::{ImageRole, ProcedureId};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, FbusScript, FbusSend, FbusUntil, ImageSource, MediaOptions, SessionOptions};

use crate::error::{FactoryError, Stage};
use crate::host::Host;
use crate::inputs::{Files, Inputs};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::BuildRecipe;
use crate::stamp::{Final, Key, Stamp};

/// The procedure's id (a package rule's `procedure`), which the six builds' recipes carry.
pub const PROCEDURE: ProcedureId = ProcedureId("dct4");

/// The procedure's revision: the factory's (`ngfxe_emu_proto::FACTORY_REV`), its row of
/// `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub use ngfxe_emu_proto::FACTORY_REV as REVISION;

/// Its row of [`super::PROCEDURES`]: the phone booted, its first boot extracting the content pack; the recipe the
/// registered build's.
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: crate::FACTORY_REV,
    boots: true,
    content: Some(ImageRole::Ucp),
    product_file: true,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: None,
};

/// Phoenix's wait, in ms, between restarting a flashed phone and sending the content extraction, for a package that
/// states none: every S40 package that states `BeforeExtractDelay` says 5000 (RH-20 DP 14.0's `rh_20.ini`, RM-37's
/// `rm_37.ini`) \[C\]; 04.08's older package states none \[D\] (`docs/reference/known-limitations.md#the-table`).
pub const BEFORE_EXTRACT_MS: u32 = 5000;

/// Machine ticks per second on every board the dies are built for (the 26 MHz system clock); the session's clock is
/// checked against it.
pub const MACHINE_HZ: u64 = 26_000_000;

/// Where a product file's store is laid: the start of the permanent memory's area, `--pmm`'s default base.
pub const PMM_BASE: u32 = ngfxe_emu_proto::options::PMM_BASE_DEFAULT;

/// PN_FILE, the FileManager's PhoNet resource.
pub const PN_FILE: u8 = 0x6D;
/// The content extraction request, framed as gnokii frames it: robj `00`, sobj `01`, utid `00`, message `0x44`.
pub const EXTRACT: [u8; 4] = [0x00, 0x01, 0x00, 0x44];
/// The extraction's answer (message id, payload byte 3); its result byte (4) is `1` when the extraction succeeded.
pub const EXTRACT_DONE: u8 = 0x45;
/// Steps stage A runs on after the phone's `0x45` (20 M).
pub const EXTRACT_GRACE: u64 = 20_000_000;
/// Stage A's budget.
pub const STAGE_A_STEPS: u64 = 2_000_000_000;

/// PN_NVD.
pub const PN_NVD: u8 = 0x43;
/// `NVD_SET_DEFAULT_REQ` (`01`) with the 32-bit level *User Data* (`0x02`, the last byte): the message of Phoenix's
/// Factory Set dialog, as Nokia's R&D help spells its example \[C:fw: Phoenix's R&D help, its Factory Set example\].
pub const NVD_USER_DATA: [u8; 10] = [0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02];
/// `NVD_SET_DEFAULT_REQ` (as [`NVD_USER_DATA`] frames it) with the 32-bit level mask *Full* (`0x01`): the TIKU and
/// Series 30 packages state `FactorySetLevel=0`, which Nokia's flashing template calls the full factory set \[C:fw:
/// `RH_12.ini`, `RM_4.INI`; the mask's bits are PN_NVD's levels, `COMM_NVD_FS_FULL` 1, `USER_DATA` 2\]. A mask of 0
/// sets nothing: the phone answers it with status 1 \[C:run: 05.50\].
pub const NVD_FACTORY_SET: [u8; 10] = [0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01];
/// Stage C's answer to the full factory set, as the stamp names it.
pub const FACTORY_SET_ANSWER: &str = "factory set Full: NVD_SET_DEFAULT_RESP, status 0";
/// PN_MTC, the phone's modes.
pub const PN_MTC: u8 = 0x15;
/// MTC power off: `05 00 00`.
pub const MTC_POWER_OFF: [u8; 6] = [0x00, 0x01, 0x00, 0x05, 0x00, 0x00];
/// When stage C sends the factory set: the idle is up by ~450 M steps, the set is answered within ~1 M.
pub const FACTORY_SET_AT: u64 = 900_000_000;
/// When stage C sends the power-off: the phone is off ~11 M steps after it.
pub const POWER_OFF_AT: u64 = 1_100_000_000;
/// Stage C's budget.
pub const STAGE_C_STEPS: u64 = 1_500_000_000;

/// The stages' media names, the factory's `work/` files (the session prints them; the die does not depend on them).
pub mod names {
    /// The decrypted MCU image.
    pub const MCU: &str = "mcu.bin";
    /// The UCP window.
    pub const UCP: &str = "ucp.win";
    /// The PPM window.
    pub const PPM: &str = "ppm.win";
    /// The NAI file, deciphered (a Series 30 package's, `dct4-ppm`'s lay).
    pub const NAI: &str = "nai.bin";
    /// The flat PMM.
    pub const PMM: &str = "pmm.flat";
    /// Stage A's die.
    pub const STAGE_A: &str = "stageA.nor";
    /// FINAL's die.
    pub const LAID: &str = "laid.nor";
    /// The die: the cache's name for it (`ngfxe_emu_proto::factory::DIE`).
    pub const FINAL: &str = ngfxe_emu_proto::factory::DIE;
}

/// The step the extraction is sent at: the package's delay in ms × 26,000 ticks a millisecond (`MACHINE_HZ / 1000`).
#[must_use]
pub const fn send_at(delay_ms: u32) -> u64 {
    delay_ms as u64 * (MACHINE_HZ / 1000)
}

fn path(s: &str) -> HostPath {
    HostPath::from(s)
}

/// Stage A's options, with the flat PMM at the base `store` when there is a store ([`PMM_BASE`] for a product file's);
/// with none, the permanent memory's area stays erased.
#[must_use]
pub fn stage_a(send_at: u64, store: Option<u32>) -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Firmware(path(names::MCU))),
            ppm: Some(path(names::UCP)),
            pmm: store.map(|_| path(names::PMM)),
            pmm_base: store.unwrap_or(PMM_BASE),
            nor_out: Some(path(names::STAGE_A)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.machine.irq_deliver = true;
    o.machine.dsp = DspChoice::Hle;
    o.run.steps = STAGE_A_STEPS;
    o.links.fbus_script = Some(FbusScript {
        sends: vec![FbusSend {
            at: send_at,
            msg_type: PN_FILE,
            payload: EXTRACT.to_vec(),
        }],
        until: Some(FbusUntil {
            msg_type: PN_FILE,
            msg_id: EXTRACT_DONE,
            grace: EXTRACT_GRACE,
        }),
        walk: None,
    });
    o
}

/// FINAL's options: stage A's die with the PPM window erased and the language pack laid, no step run.
#[must_use]
pub fn final_lay() -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(path(names::STAGE_A))),
            ppm: Some(path(names::PPM)),
            nor_out: Some(path(names::LAID)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.machine.dsp = DspChoice::Hle;
    o
}

/// Stage C's options; the run ends when the phone switches itself off.
#[must_use]
pub fn stage_c() -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(path(names::LAID))),
            nor_out: Some(path(names::FINAL)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.net.cell.on = false;
    o.machine.dsp = DspChoice::Hle;
    o.run.steps = STAGE_C_STEPS;
    o.links.fbus_script = Some(FbusScript {
        sends: vec![
            FbusSend {
                at: FACTORY_SET_AT,
                msg_type: PN_NVD,
                payload: NVD_USER_DATA.to_vec(),
            },
            FbusSend {
                at: POWER_OFF_AT,
                msg_type: PN_MTC,
                payload: MTC_POWER_OFF.to_vec(),
            },
        ],
        until: None,
        walk: None,
    });
    o
}

/// Stage C's options with `board` named (`--board`): a die laid by its layout boots on the recipe's board, which a
/// build no product lists does not resolve to by its identity. The S40 lay itself runs [`stage_c`].
#[must_use]
pub fn stage_c_on(board: &str) -> SessionOptions {
    let mut o = stage_c();
    o.board.id = Some(String::from(board));
    o
}

/// Makes the die of `r` and writes it, its work files and its stamp to the cache.
#[inline(never)]
pub(crate) fn build(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: Files,
    key: Key,
) -> Result<Box<Stamp>, FactoryError> {
    let t0 = host.now_ms();
    let b = r.build.as_str();
    let mut say = Say::new(host, b);
    make::check_cancel(host, Stage::Inputs)?;
    let inp = make::inputs(r, files, &mut say)?;
    check_pmm_base(r, &inp)?;
    make::check_cancel(host, Stage::StageA)?;
    let a = make::stage_a(r, host, opts, &inp, &mut say)?;
    make::check_cancel(host, Stage::Final)?;
    let laid = make::final_lay(r, host, opts, &a.die, &inp.ppm)?;
    make::check_cancel(host, Stage::StageC)?;
    let c = make::stage_c(
        r,
        host,
        opts,
        stage_c(),
        (&laid, make::Store::Pmm),
        a.profile.clone(),
        &mut say,
    )?;
    if opts.keep_work {
        make::keep_inputs(host, b, &inp, names::UCP)?;
        make::write(host, &make::work(b, names::STAGE_A), &a.die)?;
        make::write(host, &make::work(b, names::LAID), &laid)?;
    }
    let die_sha = sha256_hex(&c.die).to_string();
    let golden = make::say_die(r, &die_sha, &[], &mut say);
    let stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: None,
            stage_a: Some(a.stamp(&inp)),
            final_lay: Some(Final {
                sha256: sha256_hex(&laid).to_string(),
            }),
            bringup: None,
        },
        Some(&c),
        &c.die,
        golden,
        host,
        t0,
    );
    make::finish(host, b, &say, &c.die, &[], c.profile.as_deref(), stamp)
}

/// A product file's store fills the permanent memory's area from its start, so for a recipe with one, `inp`'s store
/// must start at [`PMM_BASE`], where this lay puts the area (a lay by its layout checks against the layout's area:
/// `crate::make::check_store_base`).
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, naming the base.
fn check_pmm_base(r: &BuildRecipe, inp: &Inputs) -> Result<(), FactoryError> {
    if r.pm.is_some()
        && let Some(pmm) = &inp.pmm
        && pmm.base != PMM_BASE
    {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!(
                "the PMM's base is 0x{:08X}; the factory lays --pmm at 0x01A00000",
                pmm.base
            ),
        ));
    }
    Ok(())
}

/// The package's `BeforeExtractDelay`, read as the recorded dies read it: the first of the package's top-level `*.ini`
/// files (sorted by name case-insensitively, as Windows sorts paths) with a line `BeforeExtractDelay\s*=\s*(\d+)`
/// (Python's `re.M`: `^` at the start or after a `\n`; `\s` any of ` \t\n\r\x0b\x0c`); `None` when none states it.
#[must_use]
pub fn before_extract_delay<'a>(inis: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Option<(u32, String)> {
    let mut v: Vec<(&str, &[u8])> = inis.into_iter().filter(|(n, _)| crate::inputs::is_ini(n)).collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then(a.0.cmp(b.0)));
    v.into_iter()
        .find_map(|(n, b)| delay_in(b).map(|ms| (ms, n.to_owned())))
}

/// `re.search(rb"^BeforeExtractDelay\s*=\s*(\d+)", b, re.M)`: the first match's number (Python's `int()` of the
/// digits; `None` when it does not fit 32 bits, which no package has).
fn delay_in(b: &[u8]) -> Option<u32> {
    const KEY: &[u8] = b"BeforeExtractDelay";
    let ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C);
    let mut at = 0usize;
    while at < b.len() {
        let line_start = at == 0 || b.get(at - 1) == Some(&b'\n');
        if line_start && b.get(at..).is_some_and(|r| r.starts_with(KEY)) {
            let mut i = at + KEY.len();
            while b.get(i).is_some_and(|c| ws(*c)) {
                i += 1;
            }
            if b.get(i) == Some(&b'=') {
                i += 1;
                while b.get(i).is_some_and(|c| ws(*c)) {
                    i += 1;
                }
                let d0 = i;
                while b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                if i > d0 {
                    let digits = core::str::from_utf8(b.get(d0..i)?).ok()?;
                    return digits.parse().ok();
                }
            }
        }
        at += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_is_read_as_build_images_reads_it() {
        let a: &[u8] = b"[Flashing]\r\nBeforeExtractDelay=1234\r\n";
        let b: &[u8] = b"x BeforeExtractDelay=1\nBeforeExtractDelay \t=\t 250\n";
        let c: &[u8] = b"BeforeExtractDelay\n=\n7\n";
        let none: &[u8] = b"[Flashing]\r\nAfterFlashDelay=1\r\n";
        assert_eq!(delay_in(a), Some(1234));
        assert_eq!(delay_in(b), Some(250), "only at a line's start");
        assert_eq!(delay_in(c), Some(7), "\\s spans newlines");
        assert_eq!(delay_in(none), None);
        assert_eq!(delay_in(b"BeforeExtractDelay="), None);
        // the first INI by name, case-insensitively, that states one
        let got = before_extract_delay([
            ("type.INI", a),
            ("0510940.ini", none),
            ("Corecomp.ini", b),
            ("x.txt", c),
        ]);
        assert_eq!(got, Some((250, "Corecomp.ini".to_owned())));
        assert_eq!(before_extract_delay([("0510940.ini", none)]), None);
        assert_eq!(send_at(5000), 130_000_000);
    }

    #[test]
    fn the_stages_are_the_factory_lines() {
        let a = stage_a(send_at(BEFORE_EXTRACT_MS), Some(PMM_BASE));
        let f = a.links.fbus_script.as_ref().unwrap();
        assert_eq!(f.sends[0].at, 130_000_000);
        assert_eq!(f.until.unwrap().grace, 20_000_000);
        assert!(a.net.cell.on && a.machine.irq_deliver && a.instruments.signatures.is_none());
        // the store: a product file's at the default base, another at its writer's base, none not laid
        assert_eq!((a.media.pmm.is_some(), a.media.pmm_base), (true, PMM_BASE));
        let other = stage_a(send_at(BEFORE_EXTRACT_MS), Some(0x01FF_0000));
        assert_eq!((other.media.pmm.is_some(), other.media.pmm_base), (true, 0x01FF_0000));
        let none = stage_a(send_at(BEFORE_EXTRACT_MS), None);
        assert_eq!(none.media.pmm, None);
        assert_eq!(
            SessionOptions {
                media: MediaOptions {
                    pmm: a.media.pmm.clone(),
                    ..none.media.clone()
                },
                ..none
            },
            a,
            "nothing else differs"
        );
        let c = stage_c();
        assert!(!c.net.cell.on);
        assert_eq!(c.links.fbus_script.as_ref().unwrap().sends.len(), 2);
        assert_eq!(final_lay().run.steps, 0);
        // stage C on a board named: the board, and nothing else
        let on = stage_c_on("b-1");
        assert_eq!((c.board.id.as_deref(), on.board.id.as_deref()), (None, Some("b-1")));
        assert_eq!(
            SessionOptions {
                board: c.board.clone(),
                ..on
            },
            c,
            "nothing else differs"
        );
    }

    /// Every stage's own options name the HLE, whatever `--dsp`'s default; `make::with_dsp` replaces it with the
    /// recipe's DSP (`recipe::factory_dsp`).
    #[test]
    fn the_factory_pins_the_hle() {
        for o in [
            stage_a(send_at(BEFORE_EXTRACT_MS), Some(PMM_BASE)),
            stage_a(send_at(BEFORE_EXTRACT_MS), None),
            final_lay(),
            stage_c(),
        ] {
            assert_eq!(o.machine.dsp, DspChoice::Hle);
        }
    }
}
