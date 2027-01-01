// SPDX-License-Identifier: MPL-2.0

//! The WD2 procedure (`dct4-wd2`): the die of a WD2 build (the 7610's) laid from its package's core and variant, then
//! booted for its factory state, its first boot and its first start.
//!
//! The package's flashing steps \[C:fw: the product's flashing file, `RH_51.ini`, and the product codes' files\], and
//! where each is done:
//!
//! | Step | The package | Here |
//! |---|---|---|
//! | 1 | the core (the product code's `[Flashing] ImageFile`), its erase areas | its records laid, its window deciphered (`ngfxe_fw_facade::wd2::lay`): the die holds plaintext, as the boot's digest check reads it |
//! | 2 | the variant (the product code's `PpmId`), its erase areas | its areas cleared and its records laid over the core's, those in the core's window deciphered with the core's key |
//! | 3 | after the flash: the variant's version read (`AfterFlashDelay` 5 s), a change to mode 5 (35 s), the factory set at level 0 (`FactorySetTimeOut` 120 s) | stage C, the factory state ([`factory_state`]): the laid die booted on the DSP's own code, the factory set (Full, `43 01`) once S60's start is done, the start-up reason and the receive tuning written by the PERM server and read back, then the power-off at the PC's request, the run ending as the phone switches itself off; the version read and the mode change left out (row `ngfxe-emu-factory::mode-change`) |
//! | 4 | the product code's restore: its product profile (`default.pp`) | not done (row `ngfxe-emu-factory::product-profile`) |
//! | 5 | the phone's first start: it formats its C: drive and runs S60's start, whose questions (the time, then the date \[C:fw: `Startup.app`\]) a person answers, then is switched off | the first boot ([`first_boot`]): the factory state's die started, the C: drive formatted by the phone's own code on the start-up reason, its own write of the reason once it has restored its factory settings read back, S60's start run on until the drive has settled, then the power-off at the PC's request; then the first start ([`first_start`]): the questions answered with a person's keys as they stand, the network's time switched on in the phone's menu, ngfxe's own choice, on which the phone restarts itself, the power-off again |
//!
//! The die is the board's boot slot: its NOR dies, as the board's description gives them
//! (`ngfxe_catalogue::media::flash_dies`), end to end in base order, as the line's node crate lays them \[C:
//! `ngfxe-node-wd2`'s boot slot\]; the flash the package leaves alone, the C: drive's, is laid erased (a die of its own,
//! or the end of the one that holds the variant's extension ROM). The pair's lay and the slot are the session's WD2 opener's (`ngfxe_emu_session::open::wd2`), which lays a
//! core, an installer's pair or a die for a run by the same code. The lay's own test is the boot's: Nokia's two ROM
//! digests, the variant's extension ROM's and the core ROM's, read over the die at the addresses the CPU reads them
//! (`ngfxe_fw_facade::wd2::check`); a digest that does not match fails the build, as it stops the phone in its boot
//! \[C:fw: the boot's check hangs on a mismatch\]. The lay alone ([`lay`]) is what the WD2 trials run the node on from
//! reset.
//!
//! The start-up reason is the permanent memory's record that decides the C: drive's first start: on 105 the phone
//! formats it, on any other answer it takes a RAM drive and shows that its start failed ([`START_UP_REASON`]). The
//! factory's 105 is a stand-in (row `ngfxe-emu-factory::start-up-reason`): the line's own value and writer are
//! unread. It is written after the factory set, which leaves an earlier one obsolete ([`F1_REASON_AT`]). The phone's
//! own code replaces it: once its first start has restored its factory settings it writes 100 ([`REASON_KEPT`]), so
//! each later start mounts the drive and keeps it ([`F2_OFF_AT`]). Every step is checked by the phone's own answer on
//! the FBUS cable ([`factory_state_check`]); the first boot by the phone's own signals, the question of the reason
//! answered in the trace, the C: drive written, and the phone's own write of the reason, read back
//! ([`first_boot_check`]).
//!
//! The keys of the first start are the phone's package rule's (`PackageRule::first_start`). The phone restarts itself
//! on the last of them and on nothing else it is asked there, so the restart in its time proves the whole way
//! ([`first_start_check`]). A phone that went another way (a variant or a version whose menu differs) keeps the first
//! boot's die, and asks its person as before.
//!
//! The receive tuning is each phone's own, measured when it is made or repaired; a package holds none. At each start
//! the DSP's own code asks the PERM server for it, the permanent memory's record 1, and without it keeps the gain of
//! every step of its receiver zero \[C:run\], so each level it works out is off by that gain \[C:fw\]. The records the
//! package rule makes (`PackageRule::made`: the emulated board's tuning in its three bands) are written by the phone's
//! own server in the factory state, each read back ([`F1_MADE_AT`]).
//!
//! Each start presses the power key for two seconds ([`POWER_PRESS`]): the boot reads the key once, after its first
//! second, and switches the phone off where it has been let go.
//!
//! Pinned machine options: the built-in SIM ([`SIM`]) and no network in every stage (a phone in a factory fixture camps
//! on no cell, so the die does not depend on the virtual cell), each named in the stage's options, so a change of the
//! session's defaults does not move the dies.
//!
//! Its recipe ([`recipe`]) is a registered build's whose package rule names this procedure, made by name only (`ngfxe
//! factory build <build>`), never among the reference recipes ([`crate::recipes`]): its key names the procedure and
//! its revision ([`REVISION`]) and the DSP's own code. Its stamp carries `bringup`, what the lay leaves out ([`LACKS`]),
//! and `ngfxe factory publish` publishes the die with it: it was booted for its factory state, its first boot and its
//! first start.

use ngfxe_bytes::hex::HexSpaced;
use ngfxe_bytes::{Extent, IoError, ReadAt};
use ngfxe_catalogue::media::FlashDie;
use ngfxe_desc::{Build, FirstKey, ImageRole, MadeRecord, ProcedureId, Product};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{
    DspChoice, FBUS_SEND_MAX, FbusScript, FbusSend, ImageSource, MediaOptions, SessionOptions,
};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::open::wd2 as opener;
use ngfxe_fw_core::{KeyState, Limits};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::wd2::{CORE_ENTRY, EXTENSION_ENTRY, Laid, Reading, check as digests, extension};

/// A boot slot read at flash addresses, and the slot laid from a flash: the session's WD2 opener's.
pub use opener::{FlashView, slot};

use super::dct4::{self, BEFORE_EXTRACT_MS, names};
use super::dct4_tiku::{FACTORY_SET_ANSWER, NVD_FACTORY_SET};
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{At, Files, Inputs, McuHow, Members};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::{BuildRecipe, Library, Trust, installers};
use crate::stages::{self, Answer, Run};
use crate::stamp::{AnswerStamp, BringupStamp, FirstBoot, FirstStart, Key, LayStamp, Stamp, fingerprint};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-wd2");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted for its factory state, no content laid; its dies keyed by its
/// own revision and made by name only ([`recipe`]).
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: REVISION,
    boots: true,
    content: None,
    product_file: false,
    // a WD2 package with no product-type file (the 7610's EA 5.03) read by the WD2 packages' rules
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Wd2Rules,
    make: build,
    by_name: Some(recipe),
};

/// What a die of this procedure leaves out, as its stamp names it, then in `the NAND` what the stamp says of the board's
/// other media.
pub const LACKS: &str = "no product profile restored, no mode change before the factory set, the start-up reason a \
                         stand-in";

/// The procedure's stand-ins and the package's steps it leaves out, each a known-limitations row (`cargo xtask
/// check-debt` reads them).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the start-up reason 105 written by PERM for the first start, where the line's own value and writer are unread;
    // the phone's own code writes 100 once that start has restored its factory settings
    Fidelity {
        device: "start-up-reason",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // the mode change to 5 the package orders before the factory set, left out
    Fidelity {
        device: "mode-change",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // the product code's product profile (default.pp), which Phoenix restores after the factory set, not restored
    Fidelity {
        device: "product-profile",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // the power key pressed for two seconds at each start, a length chosen past the boot's check of the key, the
    // board's own press too (`start_hold_ms` of its key set), which a session takes where it is told none
    Fidelity {
        device: "power-press",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// How long each of the procedure's starts presses the power key: two seconds of the 26 MHz board. The boot reads the
/// key once, 1.055 s after power-on (27.43 M steps): it reads the power chip's `UEMStatusR` (`0x389C`) and keeps the
/// phone on while bit 1, the key held, is set (`0x38F8`); let go before, with no other cause to start (`0x36EC`: a
/// reset the chip records, an alarm or a charger), the phone switches itself off (`0x3780`, `WDR` 0) \[C:fw +
/// C:run\]. The press is held past that check \[D\]; its length, the check and a margin, is chosen \[S\], the board's
/// own press the same (row `ngfxe-emu-factory::power-press`): a session told no press holds the key as long.
pub const POWER_PRESS: u64 = 2 * dct4::MACHINE_HZ;

/// The SIM card in the holder in every stage, as `--sim` spells it: the built-in test card, no PIN asked, the one the
/// other procedures' phones start with. Its subscriber is the same for every die.
pub const SIM: &str = "mini";

/// The PERM server's PhoNet resource, the FBUS message type it answers \[C:fw: its dispatch at `0x5297BB4C` on
/// 4.0421.4 takes messages `0x2300` to `0x23F0`\].
pub const PN_PERM: u8 = 0x23;
/// PERM's record write and its answer \[C:fw: the write at `0x5297C2CC`, its answer the request's id plus one\].
pub const PERM_WRITE: (u8, u8) = (0x02, 0x03);
/// PERM's record read and its answer \[C:fw: the read at `0x5297C3A0`\].
pub const PERM_READ: (u8, u8) = (0x04, 0x05);
/// The start-up reason's record in the permanent memory: record `0xD4`, sub-record 3, two bytes, little-endian
/// \[C:fw: EKIF's read and write at `0x52A42054` and `0x52A42000`, which the kernel asks through `helper.ldd`\].
pub const REASON_RECORD: (u16, u16) = (0xD4, 3);
/// The start-up reason the factory state holds: 105, the one answer on which the C: drive's start (`EStart.exe`'s
/// routine at `0x503DCE80`) formats the drive after its mount fails, where any other takes a RAM drive \[C:fw\]; a
/// factory-fresh phone's first start formats its C: drive \[D\]. Which value and writer the line used is unread: a
/// stand-in (row `ngfxe-emu-factory::start-up-reason`).
pub const START_UP_REASON: u16 = 105;

/// PERM's write of `value` to the record `(id, sub)` as an FBUS message's payload: the PC's header (`00 01 00`), the
/// write, the record and sub-record big-endian, two bytes the server does not read, the length big-endian, then the
/// value \[C:fw: the write at `0x5297C2CC` takes them at the message's bytes 2, 4, 8 and 12\].
fn perm_write((id, sub): (u16, u16), value: &[u8]) -> Vec<u8> {
    let mut b = vec![0x00, 0x01, 0x00, PERM_WRITE.0];
    b.extend(id.to_be_bytes());
    b.extend(sub.to_be_bytes());
    b.extend([0x00; 2]);
    b.extend((value.len() as u32).to_be_bytes());
    b.extend(value);
    b
}

/// PERM's read of the first `len` bytes of the record `(id, sub)` as an FBUS message's payload: the PC's header, the
/// read, the record and sub-record, two bytes the server does not read, the offset 0 and the length, big-endian
/// \[C:fw: the read at `0x5297C3A0` takes them at the message's bytes 2, 4, 8 and 12\].
fn perm_read((id, sub): (u16, u16), len: usize) -> Vec<u8> {
    let mut b = vec![0x00, 0x01, 0x00, PERM_READ.0];
    b.extend(id.to_be_bytes());
    b.extend(sub.to_be_bytes());
    b.extend([0x00; 2 + 4]);
    b.extend((len as u32).to_be_bytes());
    b
}

/// Whether an answer's payload is the answer a message asks for.
type Answered = Box<dyn Fn(&[u8]) -> bool + Send>;

/// A message the PC sends on the FBUS cable at a step of a stage, with the phone's answer it is held to.
struct Message {
    /// The step it is sent at.
    at: u64,
    /// Its PhoNet resource, its answer's too.
    ty: u8,
    /// Its payload.
    payload: Vec<u8>,
    /// The answer asked for, as the stamp names it.
    what: &'static str,
    /// Whether an answer's payload is that answer.
    answered: Answered,
}

impl Message {
    /// The factory set (Full), answered `NVD_SET_DEFAULT_RESP` with status 0.
    fn factory_set(at: u64) -> Message {
        Message {
            at,
            ty: dct4::PN_NVD,
            payload: NVD_FACTORY_SET.to_vec(),
            what: FACTORY_SET_ANSWER,
            answered: Box::new(|b| b.len() > 7 && b.get(3) == Some(&0x02) && b.get(4..8) == Some(&[0u8; 4][..])),
        }
    }

    /// PERM's write of `value` to `record`, answered with status 0.
    fn write(at: u64, record: (u16, u16), value: &[u8], what: &'static str) -> Message {
        Message {
            at,
            ty: PN_PERM,
            payload: perm_write(record, value),
            what,
            answered: Box::new(|b| b.len() > 4 && b.get(3) == Some(&PERM_WRITE.1) && b.get(4) == Some(&0)),
        }
    }

    /// PERM's read of `record`, answered with status 0 and `value`, which its answer holds from its byte 18 \[C:fw: the
    /// read at `0x5297C3A0`\].
    fn read(at: u64, record: (u16, u16), value: &[u8], what: &'static str) -> Message {
        let held = value.to_vec();
        Message {
            at,
            ty: PN_PERM,
            payload: perm_read(record, value.len()),
            what,
            answered: Box::new(move |b| {
                b.get(3) == Some(&PERM_READ.1) && b.get(4) == Some(&0) && b.get(18..) == Some(&held[..])
            }),
        }
    }

    /// The power-off at the PC's request, answered `68 00`.
    fn power_off(at: u64) -> Message {
        Message {
            at,
            ty: dct4::PN_MTC,
            payload: dct4::MTC_POWER_OFF.to_vec(),
            what: "power off: 68 00",
            answered: Box::new(|b| b.len() > 4 && b.get(3) == Some(&0x68) && b.get(4) == Some(&0)),
        }
    }
}

/// Holds that the phone of `run` went through its stage in one start: none asks it to start again, and one that does so
/// leaves another state than the stage's.
///
/// # Errors
/// [`FactoryError::Failed`] at `stage`, with the machine's line of the first reset or further start.
fn in_one_start(run: &Run, stage: Stage) -> Result<(), FactoryError> {
    run.started_again.first().map_or(Ok(()), |(_, line)| {
        Err(FactoryError::failed(
            stage,
            format!("the phone started again by itself: {line}"),
        ))
    })
}

/// The phone's answer to each of `messages` (in step order): its first message of the same resource, from the step the
/// message was sent at to the next one's, that is the answer asked for.
///
/// # Errors
/// [`FactoryError::Failed`] at `stage`, naming the first answer missing or wrong.
fn answers(run: &Run, messages: &[Message], stage: Stage) -> Result<Vec<Answer>, FactoryError> {
    let mut out = Vec::new();
    for (i, m) in messages.iter().enumerate() {
        let before = messages.get(i + 1).map_or(u64::MAX, |next| next.at);
        let hit = run
            .rx
            .iter()
            .find(|r| m.at <= r.at && r.at < before && r.ty == m.ty && (m.answered)(&r.bytes))
            .ok_or_else(|| FactoryError::failed(stage, format!("no \"{}\" from the phone", m.what)))?;
        out.push(Answer {
            what: m.what,
            at: hit.at,
            bytes: hit.bytes.clone(),
        });
    }
    Ok(out)
}

/// A stage's options: the die `image` (the session's NOR, its die left `--nor-out`), the built-in SIM ([`SIM`]) and no
/// network, the DSP's own code, the power key's press ([`POWER_PRESS`]), `messages` on the cable, `steps` at most; the
/// run ends when the phone switches itself off.
fn stage_options(image: &str, steps: u64, messages: Vec<Message>) -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(HostPath::from(image))),
            nor_out: Some(HostPath::from(names::FINAL)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.sim.spec = String::from(SIM);
    o.net.cell.on = false;
    o.machine.dsp = DspChoice::Lle;
    o.machine.power_hold = Some(POWER_PRESS);
    o.run.steps = steps;
    o.links.fbus_script = Some(FbusScript {
        sends: messages
            .into_iter()
            .map(|m| FbusSend {
                at: m.at,
                msg_type: m.ty,
                payload: m.payload,
            })
            .collect(),
        until: None,
        walk: None,
    });
    o
}

/// When F1 sends the factory set: S60's start is done by about 226 M steps, its note drawn \[C:run:
/// `tests/tests/wd2_boot.rs`\]; the set is answered within 7.3 M \[C:run\].
pub const F1_SET_AT: u64 = 250_000_000;
/// When F1 writes the start-up reason: past the factory set's answer. The Full set's client of record `0xD4` writes its
/// sub-records 0 to 2 and leaves an earlier sub-record 3 obsolete on flash: a reason written before the set reads "not
/// found" at the next start, one written after it is found \[C:run: 4.0421.4\].
pub const F1_REASON_AT: u64 = 300_000_000;
/// When F1 reads the reason back.
pub const F1_READ_AT: u64 = 310_000_000;
/// When F1 writes the first of the records the factory makes ([`BuildRecipe::made`]: the receive tuning). Each is
/// written, then read back [`F1_MADE_STEP`] later; the next one is written as long after that. The DSP's own code asks
/// the PERM server for them at its start \[C:run\], so they tell from the next one on.
pub const F1_MADE_AT: u64 = 315_000_000;
/// The steps between two of those messages: PERM answers the reason's write within 0.2 M \[C:run\], and the longest
/// record's two frames take the cable some 0.4 M more \[D: 115,200 baud\].
pub const F1_MADE_STEP: u64 = 5_000_000;
/// When F1 asks the phone to power off.
pub const F1_OFF_AT: u64 = 360_000_000;
/// The most records F1 has time for before its power-off.
pub const F1_MADE_MAX: usize = ((F1_OFF_AT - F1_MADE_AT) / (2 * F1_MADE_STEP)) as usize;
/// F1's budget: the phone is off well before. With no word from Symbian the cellular software's shutdown timer powers
/// it off about 254 M steps after the request, at about 614 M \[C:run\].
pub const F1_STEPS: u64 = 900_000_000;

// the factory state's steps in their order, inside its budget; its messages inside the cable script's cap
const _: () = assert!(
    F1_SET_AT < F1_REASON_AT
        && F1_REASON_AT < F1_READ_AT
        && F1_READ_AT < F1_MADE_AT
        && F1_MADE_AT < F1_OFF_AT
        && F1_OFF_AT < F1_STEPS
        && 4 + 2 * F1_MADE_MAX <= FBUS_SEND_MAX
);

/// F1's messages in their order: the factory set (Full); the start-up reason written and read back; each of the records
/// `made` written and read back; the power-off.
fn factory_state_messages(made: &[MadeRecord]) -> Vec<Message> {
    let reason = START_UP_REASON.to_le_bytes();
    let mut out = vec![
        Message::factory_set(F1_SET_AT),
        Message::write(
            F1_REASON_AT,
            REASON_RECORD,
            &reason,
            "the start-up reason written: PERM's answer, status 0",
        ),
        Message::read(
            F1_READ_AT,
            REASON_RECORD,
            &reason,
            "the start-up reason read back: status 0, the value written",
        ),
    ];
    let mut at = F1_MADE_AT;
    for r in made {
        let value: Vec<u8> = r.bytes().collect();
        out.push(Message::write(
            at,
            (r.id, r.sub),
            &value,
            "a record the factory makes written: PERM's answer, status 0",
        ));
        out.push(Message::read(
            at + F1_MADE_STEP,
            (r.id, r.sub),
            &value,
            "the record read back: status 0, the bytes written",
        ));
        at += 2 * F1_MADE_STEP;
    }
    out.push(Message::power_off(F1_OFF_AT));
    out
}

/// F1's options: the laid die, the built-in SIM ([`SIM`]) and no network, the DSP's own code, the power key's press
/// ([`POWER_PRESS`]), the factory set (Full), the start-up reason and the records `made` written and read back, then
/// the power-off; the run ends when the phone switches itself off.
#[must_use]
pub fn factory_state(made: &[MadeRecord]) -> SessionOptions {
    stage_options(names::LAID, F1_STEPS, factory_state_messages(made))
}

/// F1's answers in order, each as the phone sent it to the PC: the factory set answered `NVD_SET_DEFAULT_RESP` with
/// status 0; the start-up reason's write answered with status 0 and its read-back with the value written; each of the
/// records `made` the same; the power-off answered `68 00`; then the phone switched itself off after the request: its
/// step and the power chip's reason. All in one start (`in_one_start`).
///
/// # Errors
/// [`FactoryError::Failed`] at stage C, naming the first answer missing or wrong, a further start, or the phone still
/// on.
pub fn factory_state_check(run: &Run, made: &[MadeRecord]) -> Result<(Vec<Answer>, u64, String), FactoryError> {
    in_one_start(run, Stage::StageC)?;
    let out = answers(run, &factory_state_messages(made), Stage::StageC)?;
    match &run.power_off {
        Some((at, why)) if *at >= F1_OFF_AT => Ok((out, *at, why.clone())),
        _ => Err(FactoryError::failed(
            Stage::StageC,
            "the phone did not switch itself off",
        )),
    }
}

/// F1's die, which the first boot starts from: a work file's name.
pub const FACTORY: &str = "factory.nor";

/// When the first boot reads the start-up reason back: once the phone has written its own, past its restore of factory
/// settings \[C:run: 4.0421.4, from the factory state's die: the reason asked at about 91 M steps and the C: drive
/// formatted to about 2.47 G; the start's later read at about 2.5 G, on whose 105 the phone restores its factory
/// settings, the drive's blocks erased again in turn to about 5 G; EKIF's write of the reason at about 5.04 G, then
/// the start's own reads of it\]. S60's start then stands at its first question, the time \[D: as each later start of
/// the die does\].
pub const F2_READ_AT: u64 = 5_600_000_000;
/// When the first boot asks the phone to power off: once its C: drive has settled, unchanged from about 5.4 G
/// \[C:run: 4.0421.4\]. A die cut before the drive has settled holds blocks without the file system's header: its next
/// mount fails and the phone formats the drive again \[C:run: dies cut at 3 G, 3.26 G and 4.5 G\].
pub const F2_OFF_AT: u64 = 5_700_000_000;
/// The first boot's budget: the phone is off well before, S60's shutdown switching it off about 16 M steps after the
/// request, the cellular software's timer about 254 M after it where Symbian sends no word \[C:run\].
pub const F2_STEPS: u64 = 6_200_000_000;
// the power-off inside the budget
const _: () = assert!(F2_READ_AT < F2_OFF_AT && F2_OFF_AT < F2_STEPS);

/// The trace's line of EKIF's read of the start-up reason, which the kernel side asks through `helper.ldd`, and the line
/// that follows it where the record is not there \[C:fw: EKIF's message switch at `0x5298189C` and its read at
/// `0x52A42054` print them\].
pub const REASON_READ: &str = "EKIFTask_RecvMessage: EKIF_READ_AUX_STARTUP_REASON";
/// See [`REASON_READ`].
pub const REASON_NOT_FOUND: &str = "EKIF: AUX startup reason not found from PMM";
/// The trace's line of EKIF's write of the start-up reason, message `0x0B` \[C:fw: EKIF's message switch at
/// `0x5298189C` prints it; the write, `0x52A42000`, is the cellular software's one direct write of the record\].
pub const REASON_WRITE: &str = "EKIFTask_RecvMessage: EKIF_WRITE_AUX_STARTUP_REASON";
/// The start-up reason the phone's own code writes once its first start has restored its factory settings: 100, on
/// which later starts mount the C: drive and keep it \[C:run: PERM's answer read back; the next start\]. The writer is
/// `RFS.DLL`, the one image of the ROM that imports the DOS client's request `0xC9` (`DSClient.dll`'s export 35), which
/// `Nokia.dsy` carries out by `helper.ldd`'s control 7 (`0x5080661C`) \[C:fw\]; the DOS server's dispatch between them
/// is unread \[D\].
pub const REASON_KEPT: u16 = 100;

/// The first boot's messages in their order: the start-up reason read back, the phone's own; the power-off.
fn first_boot_messages() -> Vec<Message> {
    vec![
        Message::read(
            F2_READ_AT,
            REASON_RECORD,
            &REASON_KEPT.to_le_bytes(),
            "the start-up reason read back: status 0, the phone's 100",
        ),
        Message::power_off(F2_OFF_AT),
    ]
}

/// The first boot's options: F1's die, the built-in SIM ([`SIM`]) and no network, the DSP's own code, the power key's
/// press ([`POWER_PRESS`]), the phone left to start, its C: drive formatted by its own code, the start-up reason read
/// back once the phone has written its own, then the power-off at the PC's request; the run ends when the phone
/// switches itself off.
#[must_use]
pub fn first_boot() -> SessionOptions {
    stage_options(FACTORY, F2_STEPS, first_boot_messages())
}

/// The first boot's die, which the first start begins from: a work file's name.
pub const BOOTED: &str = "booted.nor";
/// How long after its last key, the Yes to "Phone will restart. Continue?", the phone may take to restart itself: it
/// does within a second \[C:run\].
pub const F3_RESTARTS: u64 = 5 * dct4::MACHINE_HZ;
/// When the first start asks the phone to power off, after its last key: S60's start is done and its idle screen drawn
/// some 16 s after the restart, its C: drive settled \[C:run\].
pub const F3_OFF_AFTER: u64 = 40 * dct4::MACHINE_HZ;
/// The first start's budget after that request: S60's shutdown switches the phone off within 2 s, the cellular
/// software's timer after 10 s where Symbian sends no word ([`F2_STEPS`]).
pub const F3_OFF_WITHIN: u64 = 20 * dct4::MACHINE_HZ;

/// The first start's messages: the power-off, once the phone has restarted itself after `last` and stands idle.
fn first_start_messages(last: u64) -> Vec<Message> {
    vec![Message::power_off(last + F3_OFF_AFTER)]
}

/// The first start's options: the first boot's die, the built-in SIM ([`SIM`]) and no network, the DSP's own code, the
/// power key's press ([`POWER_PRESS`]), `keys` pressed, then the power-off at the PC's request; the run ends when the
/// phone switches itself off.
#[must_use]
pub fn first_start(keys: &[FirstKey]) -> SessionOptions {
    let (keys, last) = stages::pressed(keys);
    let mut o = stage_options(BOOTED, last + F3_OFF_AFTER + F3_OFF_WITHIN, first_start_messages(last));
    o.scripts.keys = Some(keys);
    o
}

/// The first start held to the phone's own signals: it restarted itself once, on the last of `keys`
/// ([`F3_RESTARTS`]); no "not found" of the start-up reason, so its C: drive was mounted; the power-off answered
/// `68 00`, then the phone off after the request. Returns the restart's step, the answers, and the phone's off step and
/// reason.
///
/// # Errors
/// [`FactoryError::Failed`] at the first boot, naming the first signal missing or wrong.
pub fn first_start_check(run: &Run, keys: &[FirstKey]) -> Result<(u64, Vec<Answer>, u64, String), FactoryError> {
    let failed = |why: String| FactoryError::failed(Stage::FirstBoot, why);
    let (_, last) = stages::pressed(keys);
    let restart_at = match run.started_again.as_slice() {
        [(at, _)] if (last..=last + F3_RESTARTS).contains(at) => *at,
        [] => return Err(failed(String::from("the phone did not restart itself on the last key"))),
        [(_, line), ..] => return Err(failed(format!("the phone started again at another time: {line}"))),
    };
    if run.lines.iter().any(|l| l.text.contains(REASON_NOT_FOUND)) {
        return Err(failed(String::from(
            "the start-up reason was not found: the phone took a RAM drive for its C: drive",
        )));
    }
    let answers = answers(run, &first_start_messages(last), Stage::FirstBoot)?;
    match &run.power_off {
        Some((at, why)) if *at >= last + F3_OFF_AFTER => Ok((restart_at, answers, *at, why.clone())),
        _ => Err(failed(String::from("the phone did not switch itself off"))),
    }
}

/// The step of a trace line, as the trace window stamps it (`OSMO ts=<step> …`).
fn trace_step(line: &str) -> Option<u64> {
    let ts = line.split_whitespace().find_map(|w| w.strip_prefix("ts="))?;
    ts.parse().ok()
}

/// The first boot held to the phone's own signals: the kernel side's question of the start-up reason in the trace,
/// with no "not found" anywhere; the flash the package leaves alone (`unwritten`, its ranges in the die) written by the
/// phone; its own write of the reason in the trace after the question, and PERM's read-back of it, 100
/// ([`REASON_KEPT`]); the power-off answered `68 00`, then the phone off after the request; all in one start
/// (`in_one_start`). Returns the question's step, the bytes written there, the read-back's and the power-off's
/// answers, and the phone's off step and reason.
///
/// # Errors
/// [`FactoryError::Failed`] at the first boot, naming the first signal missing or wrong.
#[allow(
    clippy::type_complexity,
    reason = "one stage's record, its parts as the stamp keeps them"
)]
pub fn first_boot_check(
    run: &Run,
    unwritten: &[core::ops::Range<usize>],
) -> Result<(u64, u64, Vec<Answer>, u64, String), FactoryError> {
    let failed = |why: &str| FactoryError::failed(Stage::FirstBoot, why);
    in_one_start(run, Stage::FirstBoot)?;
    if run.lines.iter().any(|l| l.text.contains(REASON_NOT_FOUND)) {
        return Err(failed(
            "the start-up reason was not found: the phone took a RAM drive for its C: drive",
        ));
    }
    let reason_at = run
        .lines
        .iter()
        .find(|l| l.text.contains(REASON_READ))
        .and_then(|l| trace_step(&l.text))
        .ok_or_else(|| failed("no question of the start-up reason in the trace: the C: drive's mount was not tried"))?;
    let written: u64 = unwritten
        .iter()
        .filter_map(|r| run.die.get(r.clone()))
        .map(|b| b.iter().filter(|x| **x != 0xFF).count() as u64)
        .sum();
    if written == 0 {
        return Err(failed("the C: drive is still erased: the phone did not format it"));
    }
    if !run
        .lines
        .iter()
        .filter(|l| l.text.contains(REASON_WRITE))
        .filter_map(|l| trace_step(&l.text))
        .any(|at| reason_at < at && at < F2_READ_AT)
    {
        return Err(failed(
            "no write of the start-up reason in the trace: the phone did not set its own after its first start",
        ));
    }
    let answers = answers(run, &first_boot_messages(), Stage::FirstBoot)?;
    match &run.power_off {
        Some((at, why)) if *at >= F2_OFF_AT => Ok((reason_at, written, answers, *at, why.clone())),
        _ => Err(failed("the phone did not switch itself off")),
    }
}

/// The first boot's run on F1's die `factory` ([`first_boot`]), held to the phone's signals ([`first_boot_check`]) over
/// the flash the package leaves alone (`unwritten`), its lines said; its record and the die it left.
fn run_first_boot(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    factory: &[u8],
    unwritten: &[core::ops::Range<usize>],
    say: &mut Say<'_>,
) -> Result<(FirstBoot, Vec<u8>), FactoryError> {
    say.line(format!(
        "first boot: the phone started from its factory state, its C: drive left to its own code, the power-off at step \
         {F2_OFF_AT}"
    ));
    crate::watch::parts(&told::FIRST_BOOT);
    let run = stages::run_at_speed(
        Stage::FirstBoot,
        make::with_dsp(first_boot(), r),
        SessionInputs {
            image: Some(Ok(factory.to_vec())),
            builtin_signatures: false,
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        make::write(host, &make::work(&r.build, "firstBoot.log"), run.log().as_bytes())?;
    }
    let (reason_at, written, answers, off_at, off_reason) = first_boot_check(&run, unwritten)?;
    say.line(format!(
        "first boot: the start-up reason asked at step {reason_at} and found; {written} bytes written on the C: drive's \
         die"
    ));
    for x in &answers {
        say.line(format!("  {:<54} at step {}  ({})", x.what, x.at, HexSpaced(&x.bytes)));
    }
    say.line(format!("  {:<54} at step {off_at}  ({off_reason})", "the phone off"));
    let record = FirstBoot {
        reason_at,
        written,
        answers: stamped(&answers),
        off_at,
        off_reason,
        sha256: sha256_hex(&run.die).to_string(),
    };
    Ok((record, run.die))
}

/// `answers` as a stamp keeps them.
fn stamped(answers: &[Answer]) -> Vec<AnswerStamp> {
    answers
        .iter()
        .map(|x| AnswerStamp {
            what: String::from(x.what),
            at: x.at,
            bytes: HexSpaced(&x.bytes).to_string(),
        })
        .collect()
}

/// The first start's run on the first boot's die `booted` ([`first_start`]), held to the phone's signals
/// ([`first_start_check`]), its lines said; its record and the die it left. Where the recipe names no keys, or the
/// phone went another way than they mean, no record and `booted` as it is: its phone asks its person.
fn run_first_start(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    booted: Vec<u8>,
    say: &mut Say<'_>,
) -> Result<(Option<Box<FirstStart>>, Vec<u8>), FactoryError> {
    if r.first_start.is_empty() {
        return Ok((None, booted));
    }
    say.line(format!(
        "first start: S60's questions answered as they stand and the network's time switched on in the phone's menu, \
         {} keys",
        r.first_start.len()
    ));
    crate::watch::parts(&told::first_start(r.first_start));
    let run = stages::run_at_speed(
        Stage::FirstBoot,
        make::with_dsp(first_start(r.first_start), r),
        SessionInputs {
            image: Some(Ok(booted.clone())),
            builtin_signatures: false,
            ..SessionInputs::default()
        },
    )?;
    // a run cut short by a cancel is no first start left out: no die
    make::check_cancel(host, Stage::FirstBoot)?;
    if opts.keep_work {
        make::write(host, &make::work(&r.build, "firstStart.log"), run.log().as_bytes())?;
    }
    let (restart_at, answers, off_at, off_reason) = match first_start_check(&run, r.first_start) {
        Ok(seen) => seen,
        Err(why) => {
            say.line(format!(
                "first start: left out, the phone asks for its time at its next start: {why}"
            ));
            return Ok((None, booted));
        }
    };
    say.line(format!(
        "first start: the phone restarted itself on the last key, at step {restart_at}"
    ));
    for x in &answers {
        say.line(format!("  {:<54} at step {}  ({})", x.what, x.at, HexSpaced(&x.bytes)));
    }
    say.line(format!("  {:<54} at step {off_at}  ({off_reason})", "the phone off"));
    let record = FirstStart {
        keys: u32::try_from(r.first_start.len()).unwrap_or(u32::MAX),
        restart_at: Some(restart_at),
        answers: stamped(&answers),
        off_at,
        off_reason,
        sha256: sha256_hex(&run.die).to_string(),
    };
    Ok((Some(Box::new(record)), run.die))
}

/// The recipe of `product`'s `build`, its files where `lib` keeps them; `None` for a build without pins, an MCU version
/// or a variant member, a product whose pairing reads no package, or a package rule that names another procedure.
#[must_use]
pub fn recipe(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let pins = build.pins?;
    let designator = build.mcu_designator()?;
    let (_, rule) = product.package_of(build)?;
    if rule.procedure != PROCEDURE {
        return None;
    }
    let (installer, variant_installer) = installers(pins, lib);
    Some(BuildRecipe {
        build: String::from(build.id),
        title: String::from(build.title),
        product: String::from(designator),
        firmware: ngfxe_catalogue::support::version_text(build.mcu_version()?),
        installer,
        variant_installer,
        loader: None,
        dpc: pins.container.map(String::from),
        // the core, decrypted from the package: the installer alone makes the die
        mcu: String::from(pins.member(ImageRole::Mcu)?),
        corpus_mcu: None,
        // no content: the variant is the language and operator pack
        ucp: String::new(),
        ppm: String::from(pins.member(ImageRole::Ppm)?),
        nai: None,
        pm: None,
        sw_type: None,
        // the receive tuning, written through the phone in its factory state
        made: rule.made.value().unwrap_or_default(),
        // ngfxe writes no setting of its own on this die: the phone sets it itself, at its first start
        settings: &[],
        first_start: rule.first_keys(),
        first_desk: rule.first_desk(),
        switches_off: rule.first_start_switches_off(),
        first_use: rule.first_use(),
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        // the DSP's own code, as every WD2 run takes it: the key names it
        dsp: DspChoice::Lle,
        procedure: PROCEDURE,
        variant: None,
    })
}

/// The recipe's board's NOR dies in base order: the boot slot's banks, end to end in that order
/// (`ngfxe_emu_session::open::wd2::banks`).
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: a die whose base or size the descriptors do not give, or none.
pub fn banks(r: &BuildRecipe) -> Result<Vec<FlashDie>, FactoryError> {
    opener::banks(r.board).map_err(|why| FactoryError::failed(Stage::Lay, why))
}

fn io(stage: Stage, e: &IoError) -> FactoryError {
    FactoryError::failed(stage, format!("the laid flash: {e}"))
}

/// What a digest entry covers, in a line.
fn entry_words(entry: u8) -> &'static str {
    match entry {
        EXTENSION_ENTRY => "the variant's extension ROM",
        CORE_ENTRY => "the core ROM",
        _ => "a ROM the boot checks",
    }
}

/// The lay's own test: Nokia's two ROM digests over the die `die` laid from `banks`, read as the boot reads them.
///
/// # Errors
/// [`FactoryError::Failed`] at the check: a digest that differs or that no boot memory map places within the die, or a
/// die that does not hold both the core's and the extension's (a core with no table, a variant with no entry).
fn check(die: &[u8], banks: &[FlashDie], say: &mut Say<'_>) -> Result<(), FactoryError> {
    let view = FlashView::over(die, banks);
    let checked = digests(&view).map_err(|e| io(Stage::Verify, &e))?;
    for c in &checked {
        let what = entry_words(c.digest.entry);
        let range = format!("0x{:08X}..=0x{:08X}", c.digest.first, c.digest.last);
        match &c.reading {
            Reading::Matches(_) => {
                say.line(format!("check: {what}, {range}: its MD5 matches, as the boot reads it"));
            }
            Reading::Differs => {
                return Err(FactoryError::failed(
                    Stage::Verify,
                    format!("{what}'s digest ({range}) differs over the die: the boot would stop on it"),
                ));
            }
            Reading::Unplaced => {
                return Err(FactoryError::failed(
                    Stage::Verify,
                    format!("{what}'s digest ({range}) is placed within the die by no boot memory map"),
                ));
            }
        }
    }
    for entry in [EXTENSION_ENTRY, CORE_ENTRY] {
        if !checked.iter().any(|c| c.digest.entry == entry) {
            return Err(FactoryError::failed(
                Stage::Verify,
                format!(
                    "the die holds no digest of {}: a core laid with its variant holds both",
                    entry_words(entry)
                ),
            ));
        }
    }
    Ok(())
}

/// What the stamp says of the board's other media: none beside its NOR dies, which are the die; the flash the package
/// leaves alone (`left`: [`untouched`]) laid erased.
fn other_media(left: &[Untouched]) -> String {
    let erased: Vec<String> = left
        .iter()
        .map(|u| format!("0x{:08X} + {}", u.base, u.slot.len()))
        .collect();
    if erased.is_empty() {
        String::from("absent: the die is the board's NOR dies")
    } else {
        format!(
            "absent: the die is the board's NOR dies, {} laid erased (the package writes nothing there)",
            erased.join(", ")
        )
    }
}

/// An input that did not read, at the inputs.
fn failed(what: &str, e: &ngfxe_fw_core::Error) -> FactoryError {
    FactoryError::failed(Stage::Inputs, format!("{what}: {e}"))
}

/// The inputs: the recipe's core (its MCU member) and its variant (its language-pack member, Phoenix's `PpmId`) read
/// whole and laid together as Phoenix flashes them ([`lay`]): the core decrypted and its key proven by Nokia's ROM
/// digest, as a decrypted image's stored checksum proves another's; the variant's records in the core's window
/// deciphered with the core's key. The MCU image is the core's plaintext (to its window's end: the image the build
/// pins), the language pack the variant's extension ROM, at the place its container lays it; there is no content and
/// no store. The laid flash comes beside them; the package's delay is read as [`crate::inputs::gather`] reads it.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs: a member not in the package, a member that is no Phoenix flash file, a core
/// whose decryption does not verify or whose key the digest does not prove, a variant of another window, a variant with
/// no extension ROM where its digest entry places one.
fn gather(r: &BuildRecipe, files: &Files) -> Result<(Inputs, Laid), FactoryError> {
    let members = Members::open(r, files, false)?;
    let (before_extract_ms, before_extract_from) =
        dct4::before_extract_delay(members.inis.iter().map(|(n, b)| (n.as_str(), b.as_slice())))
            .unwrap_or((BEFORE_EXTRACT_MS, String::from("default")));
    let limits = Limits::default();
    let core_file = members.member(&r.mcu)?;
    let variant_file = members.member(&r.ppm)?;
    let pack_files = (fingerprint(&variant_file), fingerprint(&[]));
    let core = FlashFile::parse(core_file, &limits).map_err(|e| failed(&r.mcu, &e))?;
    let variant = FlashFile::parse(variant_file, &limits).map_err(|e| failed(&r.ppm, &e))?;
    let laid = opener::lay_pair(&core, Some(&variant)).map_err(|e| match e {
        opener::PairRefusal::Lay(e) => failed(&format!("laying {} with {}", r.mcu, r.ppm), &e),
        opener::PairRefusal::KeyNotProven => FactoryError::failed(
            Stage::Inputs,
            format!("decrypted {}: Nokia's ROM digest does not prove its key", r.mcu),
        ),
    })?;
    let ext = extension(&variant).map_err(|e| failed(&r.ppm, &e))?.ok_or_else(|| {
        FactoryError::failed(
            Stage::Inputs,
            format!("{}: no extension ROM where its digest entry places one", r.ppm),
        )
    })?;
    let base = u32::try_from(ext.flash)
        .map_err(|_| FactoryError::failed(Stage::Inputs, format!("{}: its extension ROM lies past 4 GiB", r.ppm)))?;
    let method = match &laid.report.key {
        KeyState::Recovered(m) => format!("{m:?}"),
        _ => String::from("unknown"),
    };
    let inputs = Inputs {
        mcu: laid.plain.to_vec(),
        mcu_how: McuHow::Proven { method },
        mcu_areas: core.erase_areas(),
        ucp: Vec::new(),
        content_image: None,
        ppm: ext.bytes,
        pack_files,
        ppm_at: Some(At {
            base,
            areas: variant.erase_areas(),
        }),
        ucp_at: None,
        nai: None,
        pmm: None,
        before_extract_ms,
        before_extract_from,
    };
    Ok((inputs, laid))
}

/// What the lay leaves: the inputs, the die laid (the boot slot) and its record, and what the stamp says of the board's
/// other media.
struct Lay {
    inp: Inputs,
    die: Vec<u8>,
    record: LayStamp,
    others: String,
    /// The flash the package leaves alone, as ranges of the die: the C: drive's.
    unwritten: Vec<core::ops::Range<usize>>,
}

/// A span of the flash the package neither writes nor erases.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Untouched {
    /// Its flash address.
    base: u64,
    /// Its range of the boot slot.
    slot: core::ops::Range<usize>,
}

/// The flash of the dies `banks` the package leaves alone, where the phone keeps its C: drive: the dies at or past the
/// end of what it writes or erases (`flash`'s length: a board that gives the drive a die of its own); where it reaches
/// into every die, the longest span of one die that no record writes (a hole of `flash`) and no area of `erased` clears
/// (a board whose drive shares a die with the variant's extension ROM).
fn untouched(banks: &[FlashDie], flash: &dyn ReadAt, erased: &[core::ops::Range<u64>]) -> Vec<Untouched> {
    let mut at = 0usize;
    let mut whole = Vec::new();
    let mut longest: Option<Untouched> = None;
    for d in banks {
        let (base, n) = (u64::from(d.base), d.bytes as usize);
        if base >= flash.len() {
            whole.push(Untouched { base, slot: at..at + n });
        }
        for free in free_spans(base..base + u64::from(d.bytes), flash, erased) {
            let from = at + (free.start - base) as usize;
            let span = Untouched {
                base: free.start,
                slot: from..from + (free.end - free.start) as usize,
            };
            if longest.as_ref().is_none_or(|l| l.slot.len() < span.slot.len()) {
                longest = Some(span);
            }
        }
        at += n;
    }
    if whole.is_empty() {
        longest.into_iter().collect()
    } else {
        whole
    }
}

/// The spans of the flash range `die` that no record of `flash` writes and no area of `erased` clears, in order.
fn free_spans(
    die: core::ops::Range<u64>,
    flash: &dyn ReadAt,
    erased: &[core::ops::Range<u64>],
) -> Vec<core::ops::Range<u64>> {
    let mut out = Vec::new();
    let mut at = die.start;
    while at < die.end {
        // an area that clears `at` is passed over whole
        if let Some(area) = erased.iter().find(|a| a.contains(&at)) {
            at = area.end;
            continue;
        }
        let (end, hole) = if at >= flash.len() {
            (die.end, true)
        } else {
            match flash.extent_at(at) {
                Extent::Hole { end, .. } if end < flash.len() => (end, true),
                Extent::Hole { .. } => (die.end, true),
                Extent::Data { end } => (end, false),
            }
        };
        // no further than the next area, nor the die
        let next = erased.iter().map(|a| a.start).filter(|a| *a > at).min();
        let end = end.min(next.unwrap_or(die.end)).min(die.end).max(at + 1);
        if hole {
            match out.last_mut() {
                Some(core::ops::Range { end: last, .. }) if *last == at => *last = end,
                _ => out.push(at..end),
            }
        }
        at = end;
    }
    out
}

/// Lays the die of `r` from its core and variant into the boot slot and checks it as the boot does.
fn lay_slot(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: Files,
    say: &mut Say<'_>,
) -> Result<Lay, FactoryError> {
    let b = r.build.as_str();
    make::check_cancel(host, Stage::Inputs)?;
    say.line(format!(
        "inputs: {} (its core {} and its variant {}; no product file)",
        r.installers_text(),
        r.mcu,
        r.ppm
    ));
    say.progress(Progress::Inputs);
    let (inp, laid) = gather(r, &files)?;
    drop(files);
    make::check_cancel(host, Stage::Lay)?;
    let slot_banks = banks(r)?;
    let die = slot(&*laid.flash, &slot_banks).map_err(|why| FactoryError::failed(Stage::Lay, why))?;
    let window = format!(
        "0x{:08X}..0x{:08X} deciphered (the core's header)",
        laid.window.start, laid.window.end
    );
    let content = inp.ppm_at.as_ref().map_or_else(String::new, |at| {
        format!("the variant's extension ROM, 0x{:08X} + {}", at.base, inp.ppm.len())
    });
    let dies: Vec<String> = slot_banks
        .iter()
        .map(|d| format!("0x{:08X} + {}", d.base, d.bytes))
        .collect();
    say.line(format!(
        "lay: the core with its window {window}, then the variant: {content}; the boot slot {} ({} bytes)",
        dies.join(", "),
        die.len()
    ));
    if opts.keep_work {
        make::keep_mcu(host, b, &inp)?;
        make::write(host, &make::work(b, names::PPM), &inp.ppm)?;
    }
    check(&die, &slot_banks, say)?;
    let record = LayStamp {
        procedure: make::lay_label(PROCEDURE, REVISION),
        window,
        content,
        pmm_area: String::new(),
        sha256: sha256_hex(&die).to_string(),
    };
    say.line(format!("lay: the boot slot {}", record.sha256));
    let left = untouched(&slot_banks, &*laid.flash, &laid.erased);
    let others = other_media(&left);
    let unwritten = left.into_iter().map(|u| u.slot).collect();
    Ok(Lay {
        inp,
        die,
        record,
        others,
        unwritten,
    })
}

/// The procedure's lay alone: the core and the variant laid into the boot slot and held to both of Nokia's ROM
/// digests, nothing booted. Not this procedure's die, which the phone's own runs make from it (`build`): what the WD2
/// trials run the node on from reset.
///
/// # Errors
/// As the lay's: an input that does not read or prove its key (`gather`), a board whose banks the descriptors do not
/// give, a digest that does not match over the die.
pub fn lay(r: &BuildRecipe, host: &dyn Host, files: &Files) -> Result<Vec<u8>, FactoryError> {
    let mut say = Say::new(host, &r.build);
    Ok(lay_slot(r, host, &Options::default(), files.clone(), &mut say)?.die)
}

/// The records `made` in the factory state's line, the record and sub-record of each; nothing where there are none.
fn made_words(made: &[MadeRecord]) -> String {
    if made.is_empty() {
        return String::new();
    }
    let ids: Vec<String> = made.iter().map(|m| format!("{}/{}", m.id, m.sub)).collect();
    format!(
        "the records the factory makes ({}) written by PERM from step {F1_MADE_AT}, each read back, ",
        ids.join(" ")
    )
}

/// F1's run on the laid die `laid` ([`factory_state`]), its answers checked ([`factory_state_check`]), its lines said.
fn run_factory_state(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    laid: &[u8],
    say: &mut Say<'_>,
) -> Result<make::C, FactoryError> {
    if r.made.len() > F1_MADE_MAX {
        return Err(FactoryError::failed(
            Stage::StageC,
            format!(
                "the recipe makes {} records: the factory state has time for {F1_MADE_MAX} before its power-off",
                r.made.len()
            ),
        ));
    }
    say.line(format!(
        "stage C: the factory state: the factory set (Full) at step {F1_SET_AT}, the start-up reason ({START_UP_REASON}) \
         written by PERM at step {F1_REASON_AT} and read back at step {F1_READ_AT}, {}the power-off at step {F1_OFF_AT}",
        made_words(r.made)
    ));
    say.progress(Progress::FactorySet);
    crate::watch::parts(&[told::FACTORY_STATE]);
    let run = stages::run_at_speed(
        Stage::StageC,
        make::with_dsp(factory_state(r.made), r),
        SessionInputs {
            image: Some(Ok(laid.to_vec())),
            builtin_signatures: false,
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        make::write(host, &make::work(&r.build, "stageC.log"), run.log().as_bytes())?;
    }
    let (answers, off_at, off_reason) = factory_state_check(&run, r.made)?;
    Ok(make::answered(run, answers, (off_at, off_reason), say))
}

/// Lays the die of `r` from its core and variant, checks it as the boot does, boots it for its factory state (F1), its
/// first boot (F2) and its first start (F3), and writes the die the phone left, the work files and the stamp to the
/// cache.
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
    // a person's build told by the phone's steps while it lasts (`crate::watch`)
    let _watched = crate::watch::watch(host, told::LOADING);
    let lay = lay_slot(r, host, opts, files, &mut say)?;
    if opts.keep_work {
        make::write(host, &make::work(b, names::LAID), &lay.die)?;
    }
    make::check_cancel(host, Stage::StageC)?;
    let c = run_factory_state(r, host, opts, &lay.die, &mut say)?;
    if opts.keep_work {
        make::write(host, &make::work(b, FACTORY), &c.die)?;
    }
    make::check_cancel(host, Stage::FirstBoot)?;
    let (first, booted) = run_first_boot(r, host, opts, &c.die, &lay.unwritten, &mut say)?;
    if opts.keep_work {
        make::write(host, &make::work(b, BOOTED), &booted)?;
    }
    make::check_cancel(host, Stage::FirstBoot)?;
    let (start, die) = run_first_start(r, host, opts, booted, &mut say)?;
    let die_sha = sha256_hex(&die).to_string();
    let golden = make::say_die(r, &die_sha, &[], &mut say);
    let mut stamp = make::stamp(
        r,
        &key,
        &lay.inp,
        Stages {
            lay: Some(lay.record),
            stage_a: None,
            final_lay: None,
            bringup: Some(BringupStamp {
                lacks: String::from(LACKS),
                nand: lay.others,
            }),
        },
        Some(&c),
        &die,
        golden,
        host,
        t0,
    );
    stamp.first_boot = Some(Box::new(first));
    stamp.first_start = start;
    make::finish(host, b, &say, &die, &[], None, stamp)
}

/// The build's parts as a person is told them (`crate::watch`): its words for each, and its share of the build by the
/// time it takes, between the 7610's and the 6600's (178 and 157 s on a server, one processor \[C:run\]). Inside a part it
/// goes by the phone's steps.
mod told {
    use ngfxe_desc::FirstKey;

    use super::{F1_OFF_AT, F2_OFF_AT, F3_OFF_AFTER};
    use crate::stages;
    use crate::watch::{MILLE, Part};

    /// Where F1 ends: the phone is off 254 M steps after its power-off is asked.
    const F1_END: u64 = F1_OFF_AT + 254_000_000;
    /// Where the C: drive is formatted in the first boot, about ([`super::F2_READ_AT`]).
    const FORMATTED: u64 = 2_470_000_000;

    /// The build's thousandths done when the package is read and laid.
    const LOADED: u32 = 12;
    /// The thousandths done when the factory settings are set and the phone is off.
    const SET: u32 = 117;
    /// The thousandths done when the phone has formatted its C: drive.
    const DRIVE: u32 = 320;
    /// The thousandths done when its first boot has ended.
    const BOOTED: u32 = 630;
    /// The thousandths done when S60 asks its first question.
    const ASKS: u32 = 785;
    /// The thousandths done when the last key is pressed.
    const ANSWERED: u32 = 893;

    /// A part: its words, its span of the build's thousandths and its steps in its run.
    const fn part(words: &'static str, (from, to): (u32, u32), (start, end): (u64, u64)) -> Part {
        Part {
            words,
            from,
            to,
            start,
            end,
        }
    }

    /// The package read, its core deciphered and its variant laid over it.
    pub(super) const LOADING: Part = part("loading your package", (0, LOADED), (0, 0));

    /// F1: the phone started for its factory settings and switched off.
    pub(super) const FACTORY_STATE: Part = part("factory settings", (LOADED, SET), (0, F1_END));

    /// F2: the phone started, its C: drive formatted, then filled by its own programs.
    pub(super) const FIRST_BOOT: [Part; 2] = [
        part("formatting the phone's memory", (SET, DRIVE), (0, FORMATTED)),
        part("setting up the phone", (DRIVE, BOOTED), (FORMATTED, F2_OFF_AT)),
    ];

    /// F3: the phone started, its questions answered with `keys`, then left until it is switched off. One word for all
    /// three: a person sees one start.
    pub(super) fn first_start(keys: &[FirstKey]) -> [Part; 3] {
        let steps = stages::steps_of(keys);
        let [asks, last] = [steps.first(), steps.last()].map(|s| s.copied().unwrap_or_default());
        [
            part("first start", (BOOTED, ASKS), (0, asks)),
            part("first start", (ASKS, ANSWERED), (asks, last)),
            part("first start", (ANSWERED, MILLE), (last, last + F3_OFF_AFTER)),
        ]
    }

    // the format comes inside the first boot
    const _: () = assert!(FORMATTED < F2_OFF_AT);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ngfxe_bytes::{Memory, Sparse, SparseExtent};
    use ngfxe_desc::MadePayload;

    use super::*;

    fn leak<T>(v: T) -> &'static T {
        Box::leak(Box::new(v))
    }

    fn die(base: u32, bytes: u32) -> FlashDie {
        FlashDie {
            node: "a-node",
            refdes: None,
            base,
            bytes,
        }
    }

    /// Three dies as a WD2 board fits them, in small: two at 0 and `0x2000` (the chip selects the core and its variant
    /// are laid in), one at `0x4000` that nothing writes.
    fn small_banks() -> Vec<FlashDie> {
        vec![die(0, 0x1000), die(0x2000, 0x1000), die(0x4000, 0x800)]
    }

    /// Its row: in the table (the family's), at the protocol's revision; it boots the phone, lays no content, and its
    /// dies are keyed by its own revision and made by name only.
    #[test]
    fn its_row_boots_the_phone_lays_no_content_and_is_made_by_name() {
        let row = crate::procedure::procedure(PROCEDURE).expect("its row");
        assert_eq!(
            ngfxe_emu_proto::factory::procedure_revision(PROCEDURE.0),
            Some(REVISION)
        );
        assert_eq!(
            (
                row.revision,
                row.of_record,
                row.boots,
                row.content,
                row.by_name.is_some()
            ),
            (REVISION, REVISION, true, None, true)
        );
    }

    /// Its family's builds state dotted versions, which the tests of such versions ([`crate::unlisted`]) read.
    #[test]
    fn its_builds_versions_are_dotted() {
        assert!(
            ngfxe_catalogue::CATALOGUE
                .builds()
                .any(|(_, b)| matches!(b.mcu_version(), Some(ngfxe_desc::SwVersion::Dotted { .. })))
        );
    }

    /// Two records to make, in small: one of words, one of bytes.
    static MADE: [MadeRecord; 2] = [
        MadeRecord {
            id: 1,
            sub: 0,
            payload: MadePayload::Words(&[0x0123, 0x4567]),
        },
        MadeRecord {
            id: 1,
            sub: 4,
            payload: MadePayload::Bytes(&[0xAB, 0xCD]),
        },
    ];

    /// A record's messages are PERM's, their fields where the server reads them: the write of the start-up reason, 105,
    /// to record `0xD4` sub-record 3, two bytes little-endian, and the read of its two bytes; a longer value's length.
    #[test]
    fn a_record_s_messages_are_perm_s() {
        assert_eq!(
            perm_write(REASON_RECORD, &START_UP_REASON.to_le_bytes()),
            [
                0x00, 0x01, 0x00, 0x02, 0x00, 0xD4, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x69, 0x00
            ]
        );
        assert_eq!(
            perm_read(REASON_RECORD, 2),
            [
                0x00, 0x01, 0x00, 0x04, 0x00, 0xD4, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x02
            ]
        );
        let long = perm_write((1, 8), &[0x5A; 0x16E]);
        assert_eq!(
            long[..14],
            [
                0x00, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x08, 0x00, 0x00, 0x00, 0x00, 0x01, 0x6E
            ]
        );
        assert_eq!(long[14..], [0x5A; 0x16E]);
        // the answer the tests below make, as the phone's own came for the reason \[C:run\]
        assert_eq!(
            read_back(&[0x69, 0x00]),
            [
                0x01, 0x1C, 0x00, 0x05, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00,
                0x02, 0x69, 0x00
            ]
        );
    }

    /// The factory state's run: the laid die, the DSP's own code, then on the FBUS cable the factory set (Full), the
    /// start-up reason written after the set's answer and read back, each record to make written and read back, and the
    /// power-off; no end but the phone's. With no record to make, the rest alone.
    #[test]
    fn the_factory_state_sends_the_package_s_steps_in_order() {
        let o = factory_state(&MADE);
        assert_eq!(o.machine.dsp, DspChoice::Lle);
        assert_eq!(
            (o.sim.spec.as_str(), o.net.cell.on),
            ("mini", false),
            "the built-in SIM, no network"
        );
        assert_eq!(
            o.machine.power_hold,
            Some(POWER_PRESS),
            "the power key pressed past the boot's check"
        );
        assert_eq!(o.media.image, Some(ImageSource::Flash(HostPath::from(names::LAID))));
        assert_eq!(o.run.steps, F1_STEPS);
        let f = o.links.fbus_script.as_ref().expect("its script");
        assert_eq!(
            f.sends
                .iter()
                .map(|s| (s.at, s.msg_type, s.payload.clone()))
                .collect::<Vec<_>>(),
            [
                (F1_SET_AT, dct4::PN_NVD, NVD_FACTORY_SET.to_vec()),
                (F1_REASON_AT, PN_PERM, perm_write(REASON_RECORD, &[0x69, 0x00])),
                (F1_READ_AT, PN_PERM, perm_read(REASON_RECORD, 2)),
                (315_000_000, PN_PERM, perm_write((1, 0), &[0x01, 0x23, 0x45, 0x67])),
                (320_000_000, PN_PERM, perm_read((1, 0), 4)),
                (325_000_000, PN_PERM, perm_write((1, 4), &[0xAB, 0xCD])),
                (330_000_000, PN_PERM, perm_read((1, 4), 2)),
                (F1_OFF_AT, dct4::PN_MTC, dct4::MTC_POWER_OFF.to_vec()),
            ]
        );
        let bare = factory_state(&[]).links.fbus_script.expect("its script");
        assert_eq!(bare.sends.len(), 4, "no record to make");
        assert_eq!(f.sends[0].payload[6..], [0, 0, 0, 1], "the full factory set");
        assert!(f.until.is_none() && f.walk.is_none());
    }

    fn rx(at: u64, ty: u8, bytes: &[u8]) -> ngfxe_emu_session::FbusReceived {
        ngfxe_emu_session::FbusReceived {
            at,
            ty,
            src: 0,
            bytes: bytes.to_vec(),
            broadcast: false,
        }
    }

    /// PERM's answer to a write, status 0, as the PC receives it.
    const WROTE: [u8; 10] = [0x01, 0x1C, 0x00, 0x03, 0x00, 0x01, 0x05, 0x04, 0x09, 0x00];

    /// PERM's answer to a read, status 0, as the PC receives it: the block's length (with its 12 bytes), the value's,
    /// the value.
    fn read_back(value: &[u8]) -> Vec<u8> {
        let n = value.len() as u32;
        let mut b = vec![0x01, 0x1C, 0x00, 0x05, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00];
        b.extend((n + 12).to_be_bytes());
        b.extend(n.to_be_bytes());
        b.extend(value);
        b
    }

    /// A reset of the chip as a run keeps it.
    fn reset_line() -> (u64, String) {
        (7, String::from("reset     step 7: CTSIARR=4 at pc 0x00000100"))
    }

    /// A run with the phone's answers: the set's, the reason's write and read, each made record's ([`MADE`]), the
    /// power-off's, then the phone off.
    fn answered_run() -> Run {
        Run {
            die: Vec::new(),
            others: Vec::new(),
            lines: Vec::new(),
            rx: vec![
                rx(1, 0xD0, &[0x01]),
                rx(
                    F1_SET_AT + 7,
                    dct4::PN_NVD,
                    &[0x01, 0x1B, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00],
                ),
                rx(F1_REASON_AT + 1, PN_PERM, &WROTE),
                rx(F1_READ_AT + 1, PN_PERM, &read_back(&[0x69, 0x00])),
                rx(315_000_001, PN_PERM, &WROTE),
                rx(320_000_001, PN_PERM, &read_back(&[0x01, 0x23, 0x45, 0x67])),
                rx(325_000_001, PN_PERM, &WROTE),
                rx(330_000_001, PN_PERM, &read_back(&[0xAB, 0xCD])),
                rx(F1_OFF_AT + 1, dct4::PN_MTC, &[0x01, 0x24, 0x00, 0x68, 0x00, 0x00]),
            ],
            power_off: Some((F1_OFF_AT + 9, String::from("the firmware wrote WDR = 0"))),
            started_again: Vec::new(),
            steps: F1_OFF_AT + 9,
            profile: None,
        }
    }

    /// The factory state is held to the phone's own answers, in order: each found once, the phone off after the
    /// power-off; an answer missing, a read-back of another value or cut short, a write refused, the phone still on or a
    /// further start fails it in words.
    #[test]
    fn the_factory_state_is_held_to_the_phone_s_answers() {
        let run = answered_run();
        let (answers, at, why) = factory_state_check(&run, &MADE).expect("answered");
        let (written, read) = (
            "a record the factory makes written: PERM's answer, status 0",
            "the record read back: status 0, the bytes written",
        );
        assert_eq!(
            answers.iter().map(|a| (a.what, a.at)).collect::<Vec<_>>(),
            [
                (FACTORY_SET_ANSWER, F1_SET_AT + 7),
                ("the start-up reason written: PERM's answer, status 0", F1_REASON_AT + 1),
                (
                    "the start-up reason read back: status 0, the value written",
                    F1_READ_AT + 1
                ),
                (written, 315_000_001),
                (read, 320_000_001),
                (written, 325_000_001),
                (read, 330_000_001),
                ("power off: 68 00", F1_OFF_AT + 1),
            ]
        );
        assert_eq!((at, why.as_str()), (F1_OFF_AT + 9, "the firmware wrote WDR = 0"));
        let refusal = |change: &dyn Fn(&mut Run)| {
            let mut run = answered_run();
            change(&mut run);
            factory_state_check(&run, &MADE)
                .expect_err("an answer wrong")
                .to_string()
        };
        let e = refusal(&|run| run.rx[3].bytes[18] = 0x64);
        assert!(e.contains("the start-up reason read back"), "100 read back: {e}");
        let e = refusal(&|run| run.rx[2].at = F1_SET_AT + 1);
        assert!(e.contains("the start-up reason written"), "written before the set: {e}");
        let e = refusal(&|run| run.rx[4].bytes[4] = 8);
        assert!(e.contains(written), "a write refused: {e}");
        let e = refusal(&|run| run.rx[7].bytes.truncate(19));
        assert!(e.contains(read), "a byte short: {e}");
        let e = refusal(&|run| run.power_off = None);
        assert!(e.contains("did not switch itself off"), "still on: {e}");
        let e = refusal(&|run| run.started_again.push(reset_line()));
        assert!(e.contains("started again by itself: reset "), "reset: {e}");
    }

    /// The flash a package leaves: records at `runs`, its end at `len`.
    fn laid(runs: &[core::ops::Range<u64>], len: u64) -> Sparse {
        let extents = runs
            .iter()
            .enumerate()
            .map(|(seg, r)| SparseExtent {
                range: r.clone(),
                src: Arc::new(Memory::new(vec![0u8; (r.end - r.start) as usize])),
                src_off: 0,
                seg: seg as u32,
            })
            .collect();
        Sparse::new(extents, 0xFF, len).expect("a sparse flash")
    }

    /// The board's other media as the stamp says them: the flash the package leaves alone, by the board's bases.
    #[test]
    fn the_flash_the_package_leaves_alone_is_said_erased() {
        let left = untouched(&small_banks(), &laid(&[0..0x1000, 0x2000..0x2800], 0x2800), &[]);
        assert_eq!(
            other_media(&left),
            "absent: the die is the board's NOR dies, 0x00004000 + 2048 laid erased (the package writes nothing there)"
        );
        assert_eq!(other_media(&[]), "absent: the die is the board's NOR dies");
    }

    /// A board whose package reaches into every die: the drive's flash is the longest span of one die that no record
    /// writes and no erase area clears, past the variant's records in its die; a shorter one elsewhere is not it.
    #[test]
    fn a_drive_that_shares_a_die_is_the_longest_span_left_alone() {
        let banks = [die(0, 0x1000), die(0x2000, 0x1000), die(0x4000, 0x1000)];
        // the variant's records at the second die's start, an area cleared past them; the third die's end left alone
        let flash = laid(&[0..0x1000, 0x2000..0x2200, 0x4000..0x4E00], 0x4E00);
        let left = untouched(&banks, &flash, &[0x2100..0x2400, 0x4000..0x4E00]);
        assert_eq!(
            left,
            [Untouched {
                base: 0x2400,
                slot: 0x1400..0x2000
            }]
        );
        // the whole of the flash written or cleared leaves none
        assert!(untouched(&banks, &flash, &[0x2000..0x3000, 0x4000..0x4000 + 0x1000]).is_empty());
    }

    /// The first boot's run: the factory state's die, the DSP's own code, nothing sent but the power-off past the C:
    /// drive's format; no end but the phone's.
    #[test]
    fn the_first_boot_leaves_the_phone_to_itself_then_powers_it_off() {
        let o = first_boot();
        assert_eq!(o.machine.dsp, DspChoice::Lle);
        assert_eq!(
            (o.sim.spec.as_str(), o.net.cell.on),
            ("mini", false),
            "the built-in SIM, no network"
        );
        assert_eq!(
            o.machine.power_hold,
            Some(POWER_PRESS),
            "the power key pressed past the boot's check"
        );
        assert_eq!(o.media.image, Some(ImageSource::Flash(HostPath::from(FACTORY))));
        assert_eq!(o.run.steps, F2_STEPS);
        let f = o.links.fbus_script.as_ref().expect("its script");
        assert_eq!(
            f.sends
                .iter()
                .map(|s| (s.at, s.msg_type, s.payload.clone()))
                .collect::<Vec<_>>(),
            [
                (F2_READ_AT, PN_PERM, perm_read(REASON_RECORD, 2)),
                (F2_OFF_AT, dct4::PN_MTC, dct4::MTC_POWER_OFF.to_vec())
            ]
        );
        assert!(f.until.is_none() && f.walk.is_none());
    }

    /// The dies the package writes nothing on, as the die's ranges: the board's last, past what it writes, whatever else
    /// it leaves alone.
    #[test]
    fn the_unwritten_dies_are_the_slot_s_ranges() {
        let left = untouched(&small_banks(), &laid(&[0..0x10, 0x2000..0x2800], 0x2800), &[]);
        assert_eq!(left.iter().map(|u| u.slot.clone()).collect::<Vec<_>>(), [C_DIE]);
        assert_eq!(trace_step(&traced(91_217_782, "x")), Some(91_217_782));
        assert_eq!(trace_step("a line"), None);
    }

    /// The small slot's third die, which the lay leaves erased: the C: drive's place.
    const C_DIE: core::ops::Range<usize> = 0x2000..0x2800;

    fn line(text: &str) -> ngfxe_emu_proto::payload::Line {
        ngfxe_emu_proto::payload::Line::out(text)
    }

    /// A trace line as the trace window's report prints it, its name left out: the step, the port and the text.
    fn traced(step: u64, text: &str) -> String {
        format!("ts={step} port=0x60 ch=(unbound)(0) text \"{text}\"")
    }

    /// A first boot's run: the question of the reason in the trace, the C: drive written, the power-off answered, the
    /// phone off.
    fn booted_run() -> Run {
        let mut die = vec![0xFF; 0x2800];
        die[0x2010] = 0x00;
        Run {
            die,
            others: Vec::new(),
            lines: vec![
                line(&traced(91_217_779, REASON_READ)),
                line("panel ..."),
                line(&traced(F2_READ_AT - 7, REASON_WRITE)),
            ],
            rx: vec![
                rx(F2_READ_AT + 1, PN_PERM, &read_back(&[0x64, 0x00])),
                rx(F2_OFF_AT + 1, dct4::PN_MTC, &[0x01, 0x24, 0x00, 0x68, 0x00, 0x00]),
            ],
            power_off: Some((F2_OFF_AT + 9, String::from("the firmware wrote WDR = 0"))),
            started_again: Vec::new(),
            steps: F2_OFF_AT + 9,
            profile: None,
        }
    }

    /// The first boot is held to the phone's own signals: the question of the reason found, the C: drive written, the
    /// phone's own write of the reason and its read-back, the power-off answered and the phone off; a "not found", an
    /// erased C: drive, no question, no write, a read-back of another value, a further start or the phone still on fails
    /// it in words.
    #[test]
    fn the_first_boot_is_held_to_the_phone_s_signals() {
        let c = [C_DIE];
        let (at, written, answers, off, why) = first_boot_check(&booted_run(), &c).expect("booted");
        assert_eq!(
            (at, written, off, why.as_str()),
            (91_217_779, 1, F2_OFF_AT + 9, "the firmware wrote WDR = 0")
        );
        assert_eq!(
            answers.iter().map(|a| a.what).collect::<Vec<_>>(),
            [
                "the start-up reason read back: status 0, the phone's 100",
                "power off: 68 00"
            ]
        );
        let mut missing = booted_run();
        missing.lines.push(line(&traced(91_217_887, REASON_NOT_FOUND)));
        let e = first_boot_check(&missing, &c).expect_err("not found").to_string();
        assert!(e.contains("took a RAM drive"), "{e}");
        let mut erased = booted_run();
        erased.die[0x2010] = 0xFF;
        let e = first_boot_check(&erased, &c).expect_err("erased").to_string();
        assert!(e.contains("still erased"), "{e}");
        let mut unasked = booted_run();
        unasked.lines.remove(0);
        let e = first_boot_check(&unasked, &c).expect_err("unasked").to_string();
        assert!(e.contains("no question of the start-up reason"), "{e}");
        let mut unwritten = booted_run();
        unwritten.lines.remove(2);
        let e = first_boot_check(&unwritten, &c).expect_err("unwritten").to_string();
        assert!(e.contains("no write of the start-up reason"), "{e}");
        let mut stale = booted_run();
        stale.rx[0].bytes[18] = 0x69;
        let e = first_boot_check(&stale, &c).expect_err("stale").to_string();
        assert!(e.contains("the phone's 100"), "{e}");
        let mut reset = booted_run();
        reset.started_again.push(reset_line());
        let e = first_boot_check(&reset, &c).expect_err("reset").to_string();
        assert!(e.contains("started again by itself: reset "), "{e}");
        let mut on = booted_run();
        on.power_off = None;
        let e = first_boot_check(&on, &c).expect_err("on").to_string();
        assert!(e.contains("did not switch itself off"), "{e}");
    }

    /// Three keys of a first start, the last at 34 s.
    const KEYS: [FirstKey; 3] = [
        FirstKey::key(30_000, "lsk"),
        FirstKey::key(400, "down"),
        FirstKey::key(3_600, "lsk"),
    ];
    /// The step of the last of [`KEYS`].
    const LAST: u64 = 34 * dct4::MACHINE_HZ;

    /// The first start's run: the first boot's die, the DSP's own code, the built-in SIM and no network, each key at
    /// the sum of the waits before it, the power-off asked once after the last; no end but the phone's.
    #[test]
    fn the_first_start_presses_its_keys_then_powers_the_phone_off() {
        let o = first_start(&KEYS);
        assert_eq!(
            o.scripts.keys.as_deref(),
            Some("780000000:lsk:3120000,790400000:down:3120000,884000000:lsk:3120000")
        );
        assert_eq!(o.machine.dsp, DspChoice::Lle);
        assert_eq!((o.sim.spec.as_str(), o.net.cell.on), ("mini", false));
        assert_eq!(o.machine.power_hold, Some(POWER_PRESS));
        assert_eq!(o.media.image, Some(ImageSource::Flash(HostPath::from(BOOTED))));
        assert_eq!(o.run.steps, LAST + F3_OFF_AFTER + F3_OFF_WITHIN);
        let f = o.links.fbus_script.as_ref().expect("its script");
        assert_eq!(
            f.sends
                .iter()
                .map(|s| (s.at, s.msg_type, s.payload.clone()))
                .collect::<Vec<_>>(),
            [(LAST + F3_OFF_AFTER, dct4::PN_MTC, dct4::MTC_POWER_OFF.to_vec())]
        );
        assert!(f.until.is_none() && f.walk.is_none());
    }

    /// A person's build is told its parts in order, each beginning where the last ends, from its package read to the
    /// phone switched off, short of the build's end; each climbs with the phone's steps, and the phone's three starts
    /// are nearly all of it.
    #[test]
    fn a_build_s_parts_climb_through_the_phone_s_three_starts() {
        let [drive, filled] = told::FIRST_BOOT;
        let [starting, asked, resting] = told::first_start(&KEYS);
        let all = [
            told::LOADING,
            told::FACTORY_STATE,
            drive,
            filled,
            starting,
            asked,
            resting,
        ];
        assert_eq!(
            all.map(|p| p.words),
            [
                "loading your package",
                "factory settings",
                "formatting the phone's memory",
                "setting up the phone",
                "first start",
                "first start",
                "first start"
            ]
        );
        assert!(all.windows(2).all(|w| w[0].to == w[1].from), "{all:?}");
        assert_eq!((all[0].from, all[6].to), (0, crate::watch::MILLE));
        assert_eq!((drive.end, asked.start, asked.end), (filled.start, 780_000_000, LAST));
        assert_eq!(resting.end, LAST + F3_OFF_AFTER);
        for p in &all[1..] {
            let told = [p.start, p.start.midpoint(p.end), p.end, u64::MAX].map(|s| p.at(s));
            assert!(told.is_sorted() && told[1] > told[0] && told[2] > told[1], "{told:?}");
            assert!(told[3] < p.to, "a part's end is the next one's, or the host's, to tell");
        }
    }

    /// A first start's run: restarted on its last key, the power-off answered, the phone off.
    fn started_run() -> Run {
        let off = LAST + F3_OFF_AFTER;
        Run {
            lines: vec![line("panel ...")],
            rx: vec![rx(off + 1, dct4::PN_MTC, &[0x01, 0x24, 0x00, 0x68, 0x00, 0x00])],
            power_off: Some((off + 9, String::from("the firmware wrote WDR = 0"))),
            started_again: vec![(LAST + 26_000, reset_line().1)],
            steps: off + 9,
            ..booted_run()
        }
    }

    /// The first start is held to the phone's own signals: one restart, on the last key, its C: drive mounted, the
    /// power-off answered and the phone off after it; no restart, one at another time, a second one, a "not found" of
    /// the start-up reason, no answer or the phone still on fails it in words.
    #[test]
    fn the_first_start_is_held_to_the_phone_s_signals() {
        let (restart, answers, off, why) = first_start_check(&started_run(), &KEYS).expect("started");
        assert_eq!(
            (restart, off, why.as_str()),
            (LAST + 26_000, LAST + F3_OFF_AFTER + 9, "the firmware wrote WDR = 0")
        );
        assert_eq!(answers.iter().map(|a| a.what).collect::<Vec<_>>(), ["power off: 68 00"]);
        let fails = |change: fn(&mut Run), says: &str| {
            let mut r = started_run();
            change(&mut r);
            let e = first_start_check(&r, &KEYS).expect_err(says).to_string();
            assert!(e.contains(says), "{e}");
        };
        fails(|r| r.started_again.clear(), "did not restart itself");
        fails(|r| r.started_again[0].0 = LAST - 1, "started again at another time");
        fails(
            |r| r.started_again[0].0 = LAST + F3_RESTARTS + 1,
            "started again at another time",
        );
        fails(|r| r.started_again.push(reset_line()), "started again at another time");
        fails(
            |r| r.lines.push(line(&traced(91_217_887, REASON_NOT_FOUND))),
            "took a RAM drive",
        );
        fails(|r| r.rx.clear(), "power off");
        fails(|r| r.power_off = None, "did not switch itself off");
        fails(
            |r| r.power_off = Some((LAST + 1, String::from("off"))),
            "did not switch itself off",
        );
    }

    /// A registered build whose package rule names this procedure has a recipe: its pins' package, core and variant,
    /// no content, no product file or store, the records its rule makes, its key naming the procedure and those
    /// records, the phone booted on the DSP's own code. A build of another procedure or without pins has none. The
    /// registered builds of the procedure make no more records than the factory state has time for.
    #[test]
    fn a_build_of_the_procedure_has_a_recipe() {
        use ngfxe_desc::{FirmwarePairing, PackageRule};
        let (p, b) = ngfxe_catalogue::CATALOGUE.builds().next().expect("a registered build");
        let other = p.package_of(b).is_some_and(|(_, rule)| rule.procedure != PROCEDURE);
        assert!(!other || recipe(p, b, &crate::NoLibrary).is_none(), "another procedure");
        let (pairing, rule) = p.package_of(b).expect("its package rule");
        let rule: &'static PackageRule = leak(PackageRule {
            procedure: PROCEDURE,
            ..*rule
        });
        let pairing: &'static FirmwarePairing = leak(FirmwarePairing {
            package: Some(rule),
            ..*pairing
        });
        let product: &'static Product = leak(Product {
            pairings: core::slice::from_ref(pairing),
            ..*p
        });
        let pins = b.pins.expect("its pins");
        let r = recipe(product, b, &crate::NoLibrary).expect("its recipe");
        assert_eq!(
            (
                r.build.as_str(),
                r.installer.as_str(),
                Some(r.mcu.as_str()),
                Some(r.ppm.as_str()),
                r.ucp.as_str()
            ),
            (
                b.id,
                pins.package.name,
                pins.member(ImageRole::Mcu),
                pins.member(ImageRole::Ppm),
                ""
            )
        );
        let made = rule.made.value().unwrap_or_default();
        assert_eq!(
            (&r.pm, &r.corpus_mcu, r.made, r.procedure, r.board.id),
            (&None, &None, made, PROCEDURE, pins.board.id)
        );
        let k = r.key_fields();
        assert_eq!(
            (k.procedure.map(|p| (p.id, p.revision)), k.pm, k.ucp.as_str()),
            (Some((String::from(PROCEDURE.0), REVISION)), None, "")
        );
        assert_eq!(k.made.is_some(), !made.is_empty(), "its key names the records it makes");
        assert!(crate::boots(PROCEDURE), "the phone boots");
        assert_eq!(r.dsp, DspChoice::Lle, "its DSP's own code");
        let pinless: &'static Build = leak(Build { pins: None, ..*b });
        assert!(recipe(product, pinless, &crate::NoLibrary).is_none(), "no pins");
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            if let Some(r) = recipe(p, b, &crate::NoLibrary) {
                assert!(r.made.len() <= F1_MADE_MAX, "{}: {} records", r.build, r.made.len());
            }
        }
    }

    /// A stage run at speed has every switch on that the phone's nodes name for the apps, and any other has none, on a
    /// synthetic core and its variant.
    #[test]
    fn a_stage_run_at_speed_has_the_apps_switches_on_and_any_other_none() {
        use ngfxe_emu_session::Session;
        use ngfxe_testkit::synth::wd2 as syn;

        let file = |b: &[u8]| FlashFile::parse(b.to_vec(), &Limits::default()).expect("a flash file");
        let core = syn::core(0x7D16);
        let variant = syn::variant(&core, 0x7D17, "26", &[1, 2]);
        let laid = opener::lay_pair(&file(&core.file), Some(&file(&variant.file))).expect("laid");
        let (_, build) = ngfxe_catalogue::CATALOGUE
            .builds()
            .find(|(p, b)| p.package_of(b).is_some_and(|(_, rule)| rule.procedure == PROCEDURE))
            .expect("a build of the procedure");
        let board = build.pins.expect("its pins").board;
        let die = slot(&*laid.flash, &opener::banks(board).expect("its dies")).expect("the boot slot");
        let run = |begin: fn(&mut Session)| {
            let mut o = SessionOptions::default();
            o.media.image = Some(ImageSource::Flash(HostPath::from("laid.nor")));
            o.board.id = Some(String::from(board.id));
            o.run.steps = 1_000;
            let inputs = SessionInputs {
                image: Some(Ok(die.to_vec())),
                ..SessionInputs::default()
            };
            let mut seen = None;
            stages::run_from(
                Stage::StageC,
                o,
                inputs,
                begin,
                &mut stages::Hand::default(),
                &mut |s| {
                    seen = Some((s.app_speed(), s.speed().to_vec()));
                    true
                },
            )
            .expect("a run");
            seen.expect("a slice")
        };
        assert_eq!(run(|_| {}).1, [], "no switch of its own");
        let (named, set) = run(stages::at_speed);
        assert!(!named.is_empty(), "a phone of this family has some");
        assert!(
            named.iter().all(|n| set.contains(&(String::from(*n), true))),
            "{named:?}: {set:?}"
        );
        assert_eq!(named.len(), set.len());
    }
}
