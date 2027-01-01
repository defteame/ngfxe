// SPDX-License-Identifier: MPL-2.0

//! One build's die: from the cache when its key matches, else made by its recipe's procedure (`Procedure::make`) and
//! kept in the cache with its stamp ([`ensure`]). The procedures share the stage runs, work files and stamp written
//! here.
//!
//! The cache (`NGFXE_CACHE/dies/`), per build and factory revision ([`FACTORY_REV`]):
//!
//! ```text
//! <die id>/r<N>/final.nor     THE DIE
//! <die id>/r<N>/stamp.json    what it was built from (crate::stamp)
//! <die id>/r<N>/factory.log   the stages' summary lines
//! <die id>/r<N>/dsp-xlat.xlp  the DSP translator's profile, where a stage booted the DSP's own code translated (the
//!                             warm start of the phones made from the die; not the die's, never in its key or stamp);
//!                             a WD2 die's is made for its image, by a session of the finished die (crate::profile)
//! <die id>/r<N>/work/         the stages' media and logs: mcu.bin (when decrypted), ucp.win, ppm.win, pmm.flat (when
//!                             a store is laid), stageA.nor, laid.nor, stageA.log, final.log, stageC.log — for the
//!                             image lay content.img in place of ucp.win, and no stage A; for the lay without a
//!                             content neither; for the areas' lay laidA.nor beside them; for the lay of a phone
//!                             with an application engine mcu.bin, laid.nor, laid.nand and firstStart.log
//! ```
//!
//! The directory is the recipe's die id (`BuildRecipe::build`): a build's reference die under its build id, its die
//! laid without a product file under `<build id>-bare`, so two dies of one build never share a place.
//!
//! Each revision has its own directory, so trees at different revisions keep their dies; a die in `r<N>` stands for
//! revision N, whichever implementation of the procedure made it. The directory names the factory's revision
//! ([`rev_dir`]), not a procedure's own: a bring-up procedure's new revision makes its die again in the same place, and
//! [`ensure`] removes the earlier revision's die once its key no longer matches (`cached`; row
//! `ngfxe-emu-factory::die-cache`).
//!
//! Each stage is its own function (a machine's options and a session are large; the library's frames stay small).

use ngfxe_bytes::hex::HexSpaced;
use ngfxe_desc::Endian;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::factory;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::SessionInputs;
use ngfxe_fw_facade::die::{Area, Nor, Spec};
use ngfxe_fw_facade::pm::Order;

use ngfxe_emu_core::{Fidelity, Rung};

use crate::FACTORY_REV;
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{Files, Inputs, McuHow, Pmm, gather};
use crate::procedure::dct4::{self, names};
use crate::recipe::BuildRecipe;
use crate::stages::{self, Answer, extraction_answer, factory_set_check};
use crate::stamp::{
    AnswerStamp, BoardKey, BringupStamp, DieStamp, Final, HostStamp, Key, Laid, LayStamp, McuStamp, MediumStamp,
    Producer, SCHEMA, StageA, StageC, Stamp, fingerprint,
};

/// The cache's shortcut, a known-limitations row (`cargo xtask check-debt` reads it).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // one directory per build, named by the factory's revision: a procedure's new revision makes its die again there,
    // and `cached` removes the earlier revision's die once its key no longer matches
    Fidelity {
        device: "die-cache",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The directory of `build` at [`FACTORY_REV`], relative to the cache's `dies/` (the layout `ngfxe_emu_proto::factory`
/// defines).
#[must_use]
pub fn rev_dir(build: &str) -> String {
    factory::rev_dir(build, FACTORY_REV)
}

/// The die's path.
#[must_use]
pub fn die_path(build: &str) -> String {
    factory::die_path(build, FACTORY_REV)
}

/// The path of the die's medium in the board's slot `slot` (`tiku.nand`, or its own name `nand`), beside the die: a
/// die is a set of files sharing a stem (`final.nor`, `final.nand`), as a run reads one
/// (`ngfxe_emu_session::open::media::beside`).
#[must_use]
pub fn medium_path(build: &str, slot: &str) -> String {
    let own = slot.rsplit_once('.').map_or(slot, |(_, s)| s);
    format!(
        "{}/{}",
        rev_dir(build),
        ngfxe_emu_session::open::media::beside(names::FINAL, own)
    )
}

/// The stamp's path.
#[must_use]
pub fn stamp_path(build: &str) -> String {
    factory::stamp_path(build, FACTORY_REV)
}

/// The path of the DSP translator's profile beside the die (`ngfxe_emu_proto::factory::PROFILE`, the name the app looks
/// for).
#[must_use]
pub fn profile_path(build: &str) -> String {
    format!("{}/{}", rev_dir(build), factory::PROFILE)
}

/// A work file's path.
pub(crate) fn work(build: &str, name: &str) -> String {
    format!("{}/work/{name}", rev_dir(build))
}

/// The stamp of `build`'s die in the cache, when there is one of this schema.
#[must_use]
pub fn read_stamp(host: &dyn Host, build: &str) -> Option<Stamp> {
    Stamp::from_json(&host.read(&stamp_path(build))?)
}

/// How a build is made.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Ignore the cache: make the die even when its key matches.
    pub rebuild: bool,
    /// Keep the stages' media and logs in `work/`.
    pub keep_work: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            rebuild: false,
            keep_work: true,
        }
    }
}

/// Whether the die came from the cache.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The cached die's key matched and its bytes are the stamp's.
    Cached,
    /// Made now.
    Built,
}

/// A ready die.
#[derive(Clone, Debug)]
pub struct Ready {
    /// Cached or built.
    pub status: Status,
    /// Its stamp.
    pub stamp: Box<Stamp>,
}

/// The cache key of `r` over its files; its pair ([`crate::pair_of`]) gives the key's `factory` and `machine`.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs for a procedure this factory does not lay, or a board whose line no node
/// crate of this build is linked for (no machine-behaviour number to key its die by).
pub fn key(r: &BuildRecipe, files: &Files) -> Result<Key, FactoryError> {
    let factory = crate::revision_of_record(r.procedure).ok_or_else(|| {
        FactoryError::failed(
            Stage::Inputs,
            format!("{}: this factory has no lay procedure {}", r.build, r.procedure.0),
        )
    })?;
    let machine = crate::behaviour_of(r).ok_or_else(|| {
        FactoryError::failed(
            Stage::Inputs,
            format!(
                "{}: its board {} is of a SoC line no node crate of this build is linked for: its die has no \
                 machine-behaviour number to be keyed by",
                r.build, r.board.id
            ),
        )
    })?;
    Ok(Key {
        recipe: r.key_fields(),
        inputs: files.fingerprints().into_iter().collect(),
        factory,
        machine,
        board: (!ngfxe_catalogue::is_reference(r.board.id)).then(|| BoardKey {
            id: String::from(r.board.id),
            machine_digest: ngfxe_catalogue::pinned_digest(r.board.id)
                .map_or_else(|| String::from("unpinned"), |d| format!("{d:016x}")),
        }),
        // what ran the DSP, where something ran: a lay that boots nothing names none
        dsp: (crate::boots(r.procedure) && r.dsp != DspChoice::Hle).then(|| String::from(r.dsp.name())),
    })
}

pub(crate) fn write(host: &dyn Host, rel: &str, bytes: &[u8]) -> Result<(), FactoryError> {
    host.write(rel, bytes)
        .map_err(|e| FactoryError::failed(Stage::Cache, format!("cannot write {rel}: {e}")))
}

/// Keeps the MCU image among `b`'s work files where it was decrypted here (the corpus keeps its own copy).
pub(crate) fn keep_mcu(host: &dyn Host, b: &str, inp: &Inputs) -> Result<(), FactoryError> {
    if let McuHow::Decrypted { .. } | McuHow::Proven { .. } = inp.mcu_how {
        write(host, &work(b, names::MCU), &inp.mcu)?;
    }
    Ok(())
}

/// Keeps what a lay laid of `inp` among `b`'s work files: the content under the name `content`, and what
/// [`keep_packs`] keeps.
pub(crate) fn keep_inputs(host: &dyn Host, b: &str, inp: &Inputs, content: &str) -> Result<(), FactoryError> {
    write(host, &work(b, content), &inp.ucp)?;
    keep_packs(host, b, inp)
}

/// Keeps what a lay without a content laid of `inp` among `b`'s work files: the MCU image ([`keep_mcu`]), the language
/// pack, and the store where one is laid.
pub(crate) fn keep_packs(host: &dyn Host, b: &str, inp: &Inputs) -> Result<(), FactoryError> {
    keep_mcu(host, b, inp)?;
    write(host, &work(b, names::PPM), &inp.ppm)?;
    if let Some(pmm) = &inp.pmm {
        write(host, &work(b, names::PMM), &pmm.flat)?;
    }
    Ok(())
}

/// A product file's store fills the permanent memory's area from its start: for a recipe with one, `inp`'s store must
/// start where the layout's area does, `base`.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, naming both bases.
pub(crate) fn check_store_base(r: &BuildRecipe, inp: &Inputs, base: u32) -> Result<(), FactoryError> {
    if r.pm.is_some()
        && let Some(pmm) = &inp.pmm
        && pmm.base != base
    {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!(
                "the PMM's base is 0x{:08X}; the layout's permanent memory starts at 0x{:08X}",
                pmm.base, base
            ),
        ));
    }
    Ok(())
}

/// An area as a lay's stamp writes it: `0x01820000 + 2228224`.
pub(crate) fn area_text(a: Area) -> String {
    format!("0x{:08X} + {}", a.base, a.bytes)
}

/// A layout's part as a lay's stamp writes it, its area and where it was read: `0x01820000 + 2228224 (containers)`.
pub(crate) fn placed_text(a: Area, read: ngfxe_fw_facade::die::LayoutBasis) -> String {
    let basis = match read {
        ngfxe_fw_facade::die::LayoutBasis::Record => "record",
        ngfxe_fw_facade::die::LayoutBasis::Header => "header",
        ngfxe_fw_facade::die::LayoutBasis::Containers => "containers",
    };
    format!("{} ({basis})", area_text(a))
}

/// A lay's procedure as its stamp names it: its id and revision (`dct4-image r1`).
pub(crate) fn lay_label(procedure: ngfxe_desc::ProcedureId, revision: u32) -> String {
    format!("{} r{}", procedure.0, revision)
}

/// A build's summary lines, sent to the host as they come and kept for `factory.log`, and the stages it reaches
/// ([`Say::progress`]).
pub(crate) struct Say<'h> {
    host: &'h dyn Host,
    build: &'h str,
    lines: Vec<String>,
}

impl<'h> Say<'h> {
    /// The lines of `build`'s build, none yet.
    pub(crate) fn new(host: &'h dyn Host, build: &'h str) -> Say<'h> {
        Say {
            host,
            build,
            lines: Vec::new(),
        }
    }

    pub(crate) fn line(&mut self, line: String) {
        self.host.say(&format!("[{}] {line}", self.build));
        self.lines.push(line);
    }

    /// A stage the build reached, passed to the host right after its line ([`Host::progress`]).
    pub(crate) fn progress(&self, reached: Progress) {
        self.host.progress(reached);
    }
}

/// The cached die of `r` when its stamp's key is `key` and its bytes are the stamp's.
#[inline(never)]
fn cached(r: &BuildRecipe, host: &dyn Host, key: &Key) -> Option<Box<Stamp>> {
    let old = read_stamp(host, &r.build)?;
    if old.key != *key {
        return None;
    }
    let die = host.read(&die_path(&r.build))?;
    if sha256_hex(&die).to_string() != old.die.image.sha256 {
        return None;
    }
    media_kept(host, &r.build, &old).then(|| Box::new(old))
}

/// Whether each of the die's other media lies beside it with the bytes its stamp `stamp` gives.
fn media_kept(host: &dyn Host, build: &str, stamp: &Stamp) -> bool {
    stamp.die.media.iter().all(|m| {
        host.read(&medium_path(build, &m.slot))
            .is_some_and(|b| sha256_hex(&b).to_string() == m.image.sha256)
    })
}

/// Whether the cache holds `r`'s reference die whole: its NOR by the digest its build pins, and beside it the other
/// media its stamp names. Of a die written by a flash loader the stamp has to be there, since the NOR alone says
/// nothing of the medium that loader wrote.
pub(crate) fn holds_reference(r: &BuildRecipe, host: &dyn Host) -> bool {
    let nor = |reference: &str| {
        host.read(&die_path(&r.build))
            .is_some_and(|b| sha256_hex(&b) == *reference)
    };
    r.die().is_some_and(nor)
        && read_stamp(host, &r.build).map_or(r.loader.is_none(), |stamp| media_kept(host, &r.build, &stamp))
}

/// The die of `r`: from the cache when its key matches and its bytes are the stamp's, else made and cached. A recipe
/// this build of ngfxe cannot boot ([`crate::runs_here`]: the DSP's own code in the web's factory module) is served
/// from the cache but never made: it is refused at the inputs, before any stage asks a session for the mode.
///
/// # Errors
/// [`FactoryError::Absent`] when an input is not there (a skip); [`FactoryError::Failed`] naming the stage that
/// failed, and nothing is left under the die's name.
pub fn ensure(r: &BuildRecipe, host: &dyn Host, opts: &Options) -> Result<Ready, FactoryError> {
    let files = Files::read(r, host)?;
    let key = key(r, &files)?;
    if !opts.rebuild
        && let Some(stamp) = cached(r, host, &key)
    {
        return Ok(Ready {
            status: Status::Cached,
            stamp,
        });
    }
    crate::runs_here(r).map_err(|why| FactoryError::failed(Stage::Inputs, why))?;
    // the other media the cached stamp names go with the die
    if let Some(old) = read_stamp(host, &r.build) {
        for m in &old.die.media {
            host.remove(&medium_path(&r.build, &m.slot));
        }
    }
    host.remove(&die_path(&r.build));
    host.remove(&stamp_path(&r.build));
    host.remove(&profile_path(&r.build));
    let Some(procedure) = crate::procedure::procedure(r.procedure) else {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!("{}: this factory has no lay procedure {}", r.build, r.procedure.0),
        ));
    };
    let stamp = (procedure.make)(r, host, opts, files, key)?;
    Ok(Ready {
        status: Status::Built,
        stamp,
    })
}

/// The NOR the build's die is laid on: its board's flash die, at its bus base. A board with several flash dies is
/// refused.
pub(crate) fn nor(r: &BuildRecipe) -> Result<Nor, FactoryError> {
    let dies = ngfxe_catalogue::media::flash_dies(r.board).map_err(|why| FactoryError::failed(Stage::StageA, why))?;
    match dies.as_slice() {
        [d] => Ok(Nor {
            base: d.base,
            size: d.bytes,
        }),
        _ => Err(FactoryError::failed(
            Stage::StageA,
            format!(
                "board {} fits {} flash dies; this procedure lays one",
                r.board.id,
                dies.len()
            ),
        )),
    }
}

/// A stage's options with the recipe's DSP implementation (the HLE for the six builds).
pub(crate) fn with_dsp(
    mut o: ngfxe_emu_proto::options::SessionOptions,
    r: &BuildRecipe,
) -> ngfxe_emu_proto::options::SessionOptions {
    o.machine.dsp = r.dsp.clone();
    o
}

/// What stage A left.
pub(crate) struct A {
    /// The DSP translator's profile, where the stage booted the DSP's own code translated.
    pub(crate) profile: Option<Vec<u8>>,
    send_at: u64,
    laid_sha256: String,
    /// The die it left.
    pub(crate) die: Vec<u8>,
    steps: u64,
    at45: u64,
    result: u8,
    answer: Vec<u8>,
    files: usize,
    bytes: u64,
    folders: usize,
}

impl A {
    /// The stamp's record of this stage A, run on `inp`.
    pub(crate) fn stamp(&self, inp: &Inputs) -> StageA {
        StageA {
            send_at: self.send_at,
            before_extract_ms: inp.before_extract_ms,
            before_extract_from: inp.before_extract_from.clone(),
            laid_sha256: self.laid_sha256.clone(),
            step_0x45: self.at45,
            result: self.result,
            answer: HexSpaced(&self.answer).to_string(),
            steps: self.steps,
            sha256: sha256_hex(&self.die).to_string(),
            files: self.files,
            bytes: self.bytes,
            folders: self.folders,
        }
    }
}

/// Stage A and the FileManager check.
#[inline(never)]
pub(crate) fn stage_a(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    inp: &Inputs,
    say: &mut Say<'_>,
) -> Result<A, FactoryError> {
    let send_at = dct4::send_at(inp.before_extract_ms);
    // a store is laid only when there is one, at the base its writer gave
    let spec = Spec::firmware(names::MCU, &inp.mcu).with_ppm(names::UCP, &inp.ucp);
    let spec = match &inp.pmm {
        Some(Pmm { flat, base }) => spec.with_pmm(names::PMM, flat).with_pmm_base(*base),
        None => spec,
    };
    let laid = ngfxe_fw_facade::die::lay("factory", nor(r)?, &spec)
        .map_err(|e| FactoryError::failed(Stage::StageA, format!("the laying refused: {e}")))?;
    let laid_sha256 = sha256_hex(&laid.die).to_string();
    drop(laid);
    stage_a_run(
        r,
        host,
        opts,
        inp,
        (send_at, laid_sha256),
        with_dsp(dct4::stage_a(send_at, inp.pmm.as_ref().map(|p| p.base)), r),
        SessionInputs {
            image: Some(Ok(inp.mcu.clone())),
            ppm: Some(Ok(inp.ucp.clone())),
            pmm: inp.pmm.as_ref().map(|p| Ok(p.flat.clone())),
            // no landmark set: the factory's runs take no --signatures
            builtin_signatures: false,
            ..SessionInputs::default()
        },
        say,
    )
}

/// Stage A run with `o` on `inputs` (`laid`: the extraction's step and the laid die's SHA-256), its answer read and
/// the FileManager checked against the UCP.
#[allow(
    clippy::too_many_arguments,
    reason = "one stage: the recipe, the host, the build's options, its inputs, the laid die, the run and the lines"
)]
pub(crate) fn stage_a_run(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    inp: &Inputs,
    (send_at, laid_sha256): (u64, String),
    o: ngfxe_emu_proto::options::SessionOptions,
    inputs: SessionInputs,
    say: &mut Say<'_>,
) -> Result<A, FactoryError> {
    say.line(format!(
        "stage A: the extraction at step {send_at} (BeforeExtractDelay {} ms, {})",
        inp.before_extract_ms, inp.before_extract_from
    ));
    say.progress(Progress::Extracting);
    let a = stages::run(Stage::StageA, o, inputs)?;
    if opts.keep_work {
        write(host, &work(&r.build, "stageA.log"), a.log().as_bytes())?;
    }
    let (at45, result, answer) = extraction_answer(&a.rx)
        .ok_or_else(|| FactoryError::failed(Stage::StageA, "no 0x45 reply within the budget"))?;
    let answer = answer.to_vec();
    say.line(format!(
        "stage A: 0x45 at step {at45}, result {result}  ({})",
        HexSpaced(&answer)
    ));
    say.progress(Progress::Checked);
    if result != 1 {
        return Err(FactoryError::failed(
            Stage::StageA,
            "the phone reports the extraction FAILED",
        ));
    }
    let cmp = ngfxe_fw_facade::fm::compare(&a.die, &inp.ucp)
        .map_err(|e| FactoryError::failed(Stage::Verify, format!("{e}")))?;
    say.line(cmp.summary());
    if !cmp.ok() {
        return Err(FactoryError::failed(
            Stage::Verify,
            format!(
                "the FileManager does not match the UCP: {}",
                cmp.problems.first().map_or("no file", String::as_str)
            ),
        ));
    }
    Ok(A {
        profile: a.profile,
        send_at,
        laid_sha256,
        steps: a.steps,
        die: a.die,
        at45,
        result,
        answer,
        files: cmp.identical,
        bytes: cmp.bytes,
        folders: cmp.folders,
    })
}

/// FINAL: stage A's die with the window erased and the language pack laid.
#[inline(never)]
pub(crate) fn final_lay(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    stage_a_die: &[u8],
    ppm: &[u8],
) -> Result<Vec<u8>, FactoryError> {
    let f = stages::run(
        Stage::Final,
        with_dsp(dct4::final_lay(), r),
        SessionInputs {
            image: Some(Ok(stage_a_die.to_vec())),
            ppm: Some(Ok(ppm.to_vec())),
            builtin_signatures: false,
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        write(host, &work(&r.build, "final.log"), f.log().as_bytes())?;
    }
    Ok(f.die)
}

/// What stage C left.
pub(crate) struct C {
    /// The DSP translator's profile at its end, which includes stage A's (its warm start).
    pub(crate) profile: Option<Vec<u8>>,
    /// The die it left.
    pub(crate) die: Vec<u8>,
    /// The other media it left, by slot (the 6230's NAND); none on a board of one medium.
    pub(crate) others: Vec<(String, Vec<u8>)>,
    answers: Vec<Answer>,
    off_at: u64,
    off_reason: String,
}

/// Stage C run with the procedure's options `o` ([`dct4::stage_c`], or [`dct4::stage_c_on`] on the recipe's board)
/// and the recipe's DSP on the die `laid`: the factory set, the switch-off, the answers checked, then ngfxe's own
/// settings written into the die's `store`. `warm` is the previous stage's translator profile, a run-time choice that
/// leaves the die the same.
#[inline(never)]
pub(crate) fn stage_c(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    o: ngfxe_emu_proto::options::SessionOptions,
    (laid, store): (&[u8], Store),
    warm: Option<Vec<u8>>,
    say: &mut Say<'_>,
) -> Result<C, FactoryError> {
    say.line(String::from("stage C: the factory set (User Data), then power off"));
    say.progress(Progress::FactorySet);
    let c = stages::run(
        Stage::StageC,
        with_dsp(o, r),
        SessionInputs {
            image: Some(Ok(laid.to_vec())),
            builtin_signatures: false,
            dsp_xlat_profile: warm,
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        write(host, &work(&r.build, "stageC.log"), c.log().as_bytes())?;
    }
    let (answers, off_at, off_reason) = factory_set_check(&c)?;
    let mut c = answered(c, answers, (off_at, off_reason), say);
    settings(r, &mut c.die, store, say)?;
    Ok(c)
}

/// The store a die keeps, where ngfxe's own settings are written after stage C.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Store {
    /// The PMM its MCU's type directory lays out (`ngfxe_fw_facade::pm::write_again`).
    Pmm,
    /// The older store, whose pages open with `PMMCAT` (the early packages' phones: the 2300, the 1600, the 8310), in
    /// the permanent memory's area the flashing erases: written there and nowhere else, never in what lies above it
    /// (`ngfxe_fw_facade::pm::write_again_pmmcat`).
    Pmmcat(Area),
}

/// ngfxe's own settings (`BuildRecipe::settings`) written on the die stage C left into its `store`, each over the
/// record of its id and sub-index, as the phone writes a record again: after the factory set, which writes the user's
/// settings back to the firmware's own (Auto-update of date and time Off), so the die keeps them. The records are in the
/// byte order of the phone's main core, as its board describes it.
///
/// # Errors
/// [`FactoryError::Failed`] at stage C, naming the record, when the store refuses it, or when the board doesn't say its
/// core's byte order.
pub(crate) fn settings(r: &BuildRecipe, die: &mut [u8], store: Store, say: &mut Say<'_>) -> Result<(), FactoryError> {
    if r.settings.is_empty() {
        return Ok(());
    }
    let endian = byte_order(r)?;
    let order = match endian {
        Endian::Be32 => Order::Big,
        Endian::Le => Order::Little,
    };
    for m in r.settings {
        let payload: Vec<u8> = m.bytes_in(endian).collect();
        let what = format!("{}/{}", m.id, m.sub);
        let got = match store {
            Store::Pmm => ngfxe_fw_facade::pm::write_again(die, order, (m.id, m.sub), &payload),
            Store::Pmmcat(a) => {
                let last = u32::try_from(a.end().saturating_sub(1)).unwrap_or(u32::MAX);
                ngfxe_fw_facade::pm::write_again_pmmcat(die, (a.base, last), (m.id, m.sub), &payload)
            }
        }
        .map_err(|e| {
            FactoryError::failed(
                Stage::StageC,
                format!("ngfxe's own setting {what}: the store refused it: {e}"),
            )
        })?;
        say.line(match got {
            ngfxe_fw_facade::pm::Again::Same { addr } => {
                format!("permanent memory: ngfxe's own setting {what} already so at 0x{addr:08X}")
            }
            ngfxe_fw_facade::pm::Again::Written {
                page, addr, old: Some(o), ..
            } => format!(
                "permanent memory: ngfxe's own setting {what} written again at 0x{addr:08X} (page {page}), the factory set's copy at 0x{o:08X} retired"
            ),
            ngfxe_fw_facade::pm::Again::Written { page, addr, old: None, .. } => {
                format!("permanent memory: ngfxe's own setting {what} written at 0x{addr:08X} (page {page})")
            }
        });
    }
    Ok(())
}

/// The byte order of the recipe's phone: its main core's, the first of its board's step node.
fn byte_order(r: &BuildRecipe) -> Result<Endian, FactoryError> {
    let core = r.board.step_node.silicon.cores.first();
    core.and_then(|c| c.endian.value()).ok_or_else(|| {
        FactoryError::failed(
            Stage::StageC,
            format!("board {}: its main core's byte order is not known", r.board.id),
        )
    })
}

/// Stage C's run's lines once its answers were found, and what it left.
pub(crate) fn answered(
    c: stages::Run,
    answers: Vec<Answer>,
    (off_at, off_reason): (u64, String),
    say: &mut Say<'_>,
) -> C {
    say.line(String::from("stage C: the factory set, answered"));
    say.progress(Progress::FactorySet);
    for x in &answers {
        say.line(format!("  {:<54} at step {}  ({})", x.what, x.at, HexSpaced(&x.bytes)));
    }
    say.line(format!("  {:<54} at step {off_at}  ({off_reason})", "the phone off"));
    C {
        profile: c.profile,
        die: c.die,
        others: c.others,
        answers,
        off_at,
        off_reason,
    }
}

/// Stage C on a board of several media: the procedure's options `o` with its factory set at `set_at` and its power-off
/// at `off_at` (answered as `set`), what it asks between them (`asked`), the NOR `laid` and the other media `media` by slot, the recipe's DSP; the
/// factory set, the switch-off, the answers checked, then ngfxe's own settings written into the die's `store`. `warm`
/// as [`stage_c`]'s.
#[allow(
    clippy::too_many_arguments,
    reason = "one stage: the recipe, the host, the build's options, the stage's options and times, its die and store, \
              its other media, and lines"
)]
#[inline(never)]
pub(crate) fn stage_c_media(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    (o, times, set, asked): (
        ngfxe_emu_proto::options::SessionOptions,
        (u64, u64),
        &'static str,
        &[stages::Asked],
    ),
    (laid, store): (&[u8], Store),
    media: Vec<(ngfxe_emu_proto::common::MediaSlot, ngfxe_emu_session::Input<Vec<u8>>)>,
    warm: Option<Vec<u8>>,
    say: &mut Say<'_>,
) -> Result<C, FactoryError> {
    say.line(String::from("stage C: the factory set, then power off"));
    say.progress(Progress::FactorySet);
    let c = stages::run(
        Stage::StageC,
        with_dsp(o, r),
        SessionInputs {
            image: Some(Ok(laid.to_vec())),
            media,
            builtin_signatures: false,
            dsp_xlat_profile: warm,
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        write(host, &work(&r.build, "stageC.log"), c.log().as_bytes())?;
    }
    let (answers, at, why) = stages::factory_set_check_at(&c, times, set, asked)?;
    let mut c = answered(c, answers, (at, why), say);
    settings(r, &mut c.die, store, say)?;
    Ok(c)
}

/// The stamp's record of a die's other media ([`DieStamp::media`]).
pub(crate) fn media_stamps(others: &[(String, Vec<u8>)]) -> Vec<MediumStamp> {
    others
        .iter()
        .map(|(slot, b)| MediumStamp {
            slot: slot.clone(),
            image: fingerprint(b),
        })
        .collect()
}

/// The reason a cancelled build fails with, at the stage it would have run next ([`Host::cancelled`]).
pub const CANCELLED: &str = "cancelled";

/// Stops a build before `next` when the host cancelled it.
pub(crate) fn check_cancel(host: &dyn Host, next: Stage) -> Result<(), FactoryError> {
    if host.cancelled() {
        Err(FactoryError::failed(next, CANCELLED))
    } else {
        Ok(())
    }
}

/// The inputs line, the inputs, and for a recipe without a product file the store's line. The files go: a package is a
/// hundred megabytes and more, and the phone's runs need none of it.
pub(crate) fn inputs(r: &BuildRecipe, files: Files, say: &mut Say<'_>) -> Result<Inputs, FactoryError> {
    say.line(match &r.pm {
        Some(pm) => format!("inputs: {} (+ {pm})", r.installers_text()),
        None if r.made.is_empty() => format!(
            "inputs: {} (no product file: the permanent memory starts empty)",
            r.installers_text()
        ),
        None => format!(
            "inputs: {} (no product file: the permanent memory starts with what the factory makes)",
            r.installers_text()
        ),
    });
    say.progress(Progress::Inputs);
    let inp = gather(r, &files)?;
    drop(files);
    if r.pm.is_none() {
        // the records the factory makes and what the package rule derives from the image, at their writer's base; or
        // nothing
        say.line(match &inp.pmm {
            Some(pmm) if !r.made.is_empty() => format!(
                "permanent memory: the records the factory makes ({}){}, {} bytes laid at 0x{:08X}",
                r.made
                    .iter()
                    .map(|m| format!("{}/{}", m.id, m.sub))
                    .collect::<Vec<_>>()
                    .join(" "),
                if r.sw_type.is_some() {
                    " and the package rule's record from the image"
                } else {
                    ""
                },
                pmm.flat.len(),
                pmm.base
            ),
            Some(pmm) => format!(
                "permanent memory: the package rule's record from the image, {} bytes laid at 0x{:08X}",
                pmm.flat.len(),
                pmm.base
            ),
            None => String::from("permanent memory: nothing laid, the area left erased"),
        });
    }
    Ok(inp)
}

/// The die's line, comparing it with the recipe's reference die (an unverified build has none), and the stamp's word. Of
/// `others`, the board's other memories, each one the build pins ([`ngfxe_desc::Build::reference_media`]) has a line of
/// its own before it, and the word is `equal` only where all are.
pub(crate) fn say_die(r: &BuildRecipe, die_sha: &str, others: &[(String, Vec<u8>)], say: &mut Say<'_>) -> &'static str {
    let pinned = crate::recipe::registered(r)
        .filter(|_| r.die().is_some())
        .map_or(&[][..], |(_, b)| b.reference_media());
    let word = |same: bool| if same { "equal" } else { "differs" };
    let mut beside = true;
    for (slot, sha) in pinned {
        let is = others
            .iter()
            .find(|(s, _)| s == slot)
            .map(|(_, b)| fingerprint(b).sha256);
        let same = is.as_deref() == Some(*sha);
        say.line(format!(
            "{slot}: {} ({})",
            is.as_deref().unwrap_or("none made"),
            if same {
                "equal to its pinned digest"
            } else {
                "not its pinned digest"
            }
        ));
        beside &= same;
    }
    let golden = r.die().map_or("unverified", |d| word(d == die_sha));
    say.line(match &r.pm {
        Some(_) => format!("die: {die_sha} ({golden} to the goldens' die)"),
        None if !crate::boots(r.procedure) => {
            format!("die: {die_sha} (a bring-up die, never published: {golden} to its pinned digest)")
        }
        None => format!("die: {die_sha} (the image built without a product file: {golden} to its pinned digest)"),
    });
    say.progress(Progress::DieChecked);
    if beside { golden } else { word(false) }
}

/// The stages a procedure ran before stage C, as the stamp keeps them.
pub(crate) struct Stages {
    /// A lay's record, where one laid the die by its layout.
    pub(crate) lay: Option<LayStamp>,
    /// Stage A's record, where it ran.
    pub(crate) stage_a: Option<StageA>,
    /// FINAL's, where it ran.
    pub(crate) final_lay: Option<Final>,
    /// A bring-up die's mark.
    pub(crate) bringup: Option<BringupStamp>,
}

/// The stamp of the die `die` made from `inp` by `r`'s procedure: its stage C's `c`, where one ran.
#[allow(
    clippy::too_many_arguments,
    reason = "one stamp: the recipe, its key, its inputs, every stage's record and the die"
)]
pub(crate) fn stamp(
    r: &BuildRecipe,
    key: &Key,
    inp: &Inputs,
    stages: Stages,
    c: Option<&C>,
    die: &[u8],
    golden: &str,
    host: &dyn Host,
    t0: u64,
) -> Box<Stamp> {
    Box::new(Stamp {
        schema: String::from(SCHEMA),
        build: r.build.clone(),
        title: r.title.clone(),
        recipe_digest: key.digest(),
        key: key.clone(),
        producer: Producer::this(),
        mcu: McuStamp {
            how: match &inp.mcu_how {
                McuHow::Corpus => String::from("corpus"),
                McuHow::Decrypted { method } => format!("decrypted, key {method}, checksum = stored"),
                McuHow::Proven { method } => format!("decrypted, key {method}, Nokia's ROM digests match"),
            },
            image: fingerprint(&inp.mcu),
        },
        laid: Laid {
            ucp: fingerprint(&inp.ucp),
            ppm: fingerprint(&inp.ppm),
            pmm: inp.pmm.as_ref().map(|p| fingerprint(&p.flat)),
            pmm_base: inp.pmm.as_ref().map(|p| format!("0x{:08X}", p.base)),
            nai: inp.nai.as_ref().map(|(bytes, _)| fingerprint(bytes)),
        },
        lay: stages.lay,
        stage_a: stages.stage_a,
        final_lay: stages.final_lay,
        stage_c: c.map(|c| StageC {
            answered: true,
            answers: c
                .answers
                .iter()
                .map(|x| AnswerStamp {
                    what: String::from(x.what),
                    at: x.at,
                    bytes: HexSpaced(&x.bytes).to_string(),
                })
                .collect(),
            off_at: c.off_at,
            off_reason: c.off_reason.clone(),
            sha256: sha256_hex(&c.die).to_string(),
        }),
        first_boot: None,
        first_start: None,
        bringup: stages.bringup,
        die: DieStamp {
            image: fingerprint(die),
            golden: String::from(golden),
            media: Vec::new(),
        },
        variant: r
            .variant
            .as_ref()
            .map(|v| Box::new(v.stamp(inp.pack_files.0.clone(), inp.pack_files.1.clone()))),
        host: HostStamp {
            built: host.timestamp(),
            millis: host.now_ms().saturating_sub(t0),
        },
    })
}

/// Writes the build's log, its die, its other media (`others`, by slot, each [`medium_path`]; the stamp's
/// [`DieStamp::media`] names them) and its stamp to the cache, and beside them the DSP translator's profile its stages
/// left (`profile`), where they booted the DSP's own code translated. A die of one medium has no others.
pub(crate) fn finish(
    host: &dyn Host,
    b: &str,
    say: &Say<'_>,
    die: &[u8],
    others: &[(String, Vec<u8>)],
    profile: Option<&[u8]>,
    stamp: Box<Stamp>,
) -> Result<Box<Stamp>, FactoryError> {
    write(
        host,
        &format!("{}/factory.log", rev_dir(b)),
        (say.lines.join("\n") + "\n").as_bytes(),
    )?;
    if let Some(p) = profile {
        write(host, &profile_path(b), p)?;
    }
    let json = stamp.to_json();
    let media = others
        .iter()
        .map(|(slot, bytes)| (medium_path(b, slot), bytes.as_slice()));
    let image: Vec<_> = media
        .chain([(die_path(b), die), (stamp_path(b), json.as_bytes())])
        .collect();
    lay(host, &image)?;
    Ok(stamp)
}

/// Writes an image's files, all of them or none: a host with no room for the last one is not left with the first, which
/// are of no use without it.
fn lay(host: &dyn Host, files: &[(String, &[u8])]) -> Result<(), FactoryError> {
    for (i, (rel, bytes)) in files.iter().enumerate() {
        if let Err(e) = write(host, rel, bytes) {
            if i > 0 {
                files.iter().for_each(|(rel, _)| host.remove(rel));
            }
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;
    use crate::FileError;

    /// A die cache with room for so many bytes.
    struct Small {
        room: usize,
        files: Mutex<BTreeMap<String, Vec<u8>>>,
    }

    impl Host for Small {
        fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
            Err(FileError::Absent(rel.to_owned()))
        }

        fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
            Err(FileError::Absent(rel.to_owned()))
        }

        fn read(&self, rel: &str) -> Option<Vec<u8>> {
            self.files.lock().unwrap().get(rel).cloned()
        }

        fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
            let mut files = self.files.lock().unwrap();
            if files.values().map(Vec::len).sum::<usize>() + bytes.len() > self.room {
                return Err("the disk is full".to_owned());
            }
            files.insert(rel.to_owned(), bytes.to_vec());
            Ok(())
        }

        fn remove(&self, rel: &str) {
            self.files.lock().unwrap().remove(rel);
        }
    }

    #[test]
    fn an_image_that_does_not_fit_leaves_none_of_its_files() {
        let image = [
            ("final.nand".to_owned(), [1; 40].as_slice()),
            ("final.nor".to_owned(), [2; 20].as_slice()),
            ("stamp.json".to_owned(), [3; 2].as_slice()),
        ];
        for (room, left) in [(62, 3), (61, 0), (50, 0), (30, 0)] {
            let host = Small {
                room,
                files: Mutex::default(),
            };
            assert_eq!(lay(&host, &image).is_ok(), left == 3, "room for {room}");
            assert_eq!(host.files.lock().unwrap().len(), left, "room for {room}");
        }
    }

    /// A die is `equal` only with the other memories its build pins: another file, or none, is said on a line of its own and
    /// tells the image apart. A version with no pin stays `unverified`. Over every registered build that pins one.
    #[test]
    fn a_die_is_equal_only_with_its_other_memories() {
        let host = Small {
            room: 0,
            files: Mutex::default(),
        };
        let builds = ngfxe_catalogue::CATALOGUE.families.iter().flat_map(|f| f.products);
        for b in builds.flat_map(|p| p.builds) {
            let pinned = b.reference_media();
            if pinned.is_empty() {
                continue;
            }
            let mut r = crate::recipe::find(b.id).expect("its recipe");
            let die = r.die().expect("its pin").to_owned();
            let another = pinned
                .iter()
                .map(|(slot, _)| ((*slot).to_owned(), vec![0u8; 4]))
                .collect();
            for others in [another, Vec::new()] {
                let mut say = Say::new(&host, b.id);
                assert_eq!(say_die(&r, &die, &others, &mut say), "differs", "{}", b.id);
                let (last, beside) = say.lines.split_last().expect("its lines");
                assert_eq!(beside.len(), pinned.len(), "{beside:?}");
                for (line, (slot, _)) in beside.iter().zip(pinned) {
                    assert!(line.starts_with(&format!("{slot}: ")), "{line}");
                    assert!(line.ends_with("(not its pinned digest)"), "{line}");
                }
                assert!(last.contains("equal to its pinned digest"), "{last}");
            }
            r.trust = crate::recipe::Trust::Unverified;
            let mut say = Say::new(&host, b.id);
            assert_eq!(say_die(&r, &die, &[], &mut say), "unverified");
            assert_eq!(say.lines.len(), 1, "{:?}", say.lines);
        }
    }
}
