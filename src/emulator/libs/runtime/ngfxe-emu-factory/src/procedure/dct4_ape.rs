// SPDX-License-Identifier: MPL-2.0

//! The lay of a phone with an application engine (`dct4-ape`, the 9500's): a DCT-4 modem whose NOR holds its image
//! alone, beside an engine that starts from a DiskOnChip. Both are laid from the phone's package; what writes the
//! DiskOnChip is not in it.
//!
//! The package's flashing steps \[C:fw: the product's flashing file, `RA_2.ini`, and the product codes' files\], and
//! where each is done:
//!
//! | Step | The package | Here |
//! |---|---|---|
//! | 1 | the full factory set, ordered before the flashing (`FactorySetLevel=0`, `FactorySetEnabledBeforeFlash`) | not done (row `ngfxe-emu-factory::engine-factory-set`) |
//! | 2 | the modem's image (the product code's `[Flashing] ImageFile`) | deciphered, its checksum closed, and laid at its own address, the start of the board's NOR; behind it, in the modem's permanent memory, the records the package rule makes (`PackageRule::made`); the rest of the NOR is erased |
//! | 3 | the engine's core, its variant and its user disk (`[ProductInfo] AdspSwId`, `AdspCpId`, `AdspCp2Id`), written by the chip maker's flash loader, which the flashing tool brings | written by that loader itself, run by the emulated engine alone with its chip erased (`ngfxe_emu_session::chip`): the 9300's packages hold the 9500's too, and the package rule names one (`PackageRule::loader`) |
//! | 4 | the product code's restore: its product profile | laid with the image, one of the records the package rule makes |
//! | 5 | the phone's first start: the engine lays its files on the user disk, asks for the city, the date and an own contact card, and shows its desk; a 7710 has its touch screen calibrated first | the die started with both processors, the built-in SIM and no network, the assistant answered with a person's keys and touches, each on the page it is meant for ([`first_start`], `PackageRule::first_start`), the 7710 then switched off at its desk, and the run ended when the phone is at rest ([`AT_REST`]) |
//!
//! **The DiskOnChip is the loader's own work.** Its translation layer, its spare areas and its block tables are written
//! by no code of ngfxe's, and two lays of the same files give the same chip. A command of the loader's that the chip's
//! model does not carry fails the lay.
//!
//! The die is the modem's NOR (`final.nor`) and the engine's DiskOnChip beside it (`final.nand`, the chip's file,
//! `docs/formats/diskonchip.md`), both as the first start left them. The clock it set is no part of the die: the phone
//! made from it has a new clock chip and opens at its desk, with the network's time. The 9500 would ask for the time
//! and the date first, so an app gives its chip what this start left there (`FirstStartRule::clock`). The 9500 has no
//! off: it starts when its battery is put in, and its power key only chooses the operating mode and switches the radio
//! \[C:doc: the service manual's baseband chapter p. 30\]. The 7710's "Switch off!" is a standby, its modem's power
//! chip left on \[C:doc: its service manual's system chapter p. 11\]; the rule's last presses choose it, and its
//! display is dark at the end. So either run ends as a battery taken out of a phone at rest: nothing written on the
//! DiskOnChip for [`AT_REST`]. Where the rule names no presses, or the phone went another way than they mean, the die
//! is the laid one and its first start its person's: each press is held to its page (`FirstKey::on`), the end to the
//! phone's desk (`FirstStartRule::desk`) or to a dark display. That only looks: it is no part of what is made. The pages
//! are those of the build's own variant; another one's, and another version's, are in its languages, and its presses
//! (`FirstStartRule::others`) are held to an answer alone, another picture before the next, or to a field of one colour
//! they look for (`FirstPress::TouchField`).

use ngfxe_desc::{Build, FirstKey, FirstPress, ImageRole, ProcedureId, Product, Shown};
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_proto::common::{DisplayId, HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, MediaOptions, SessionOptions};
use ngfxe_emu_session::chip::{ChipFiles, LaidChip, division, lay_chip};
use ngfxe_emu_session::open::media::beside;
use ngfxe_emu_session::{Frame, Session, SessionInputs};
use ngfxe_fw_core::Limits;
use ngfxe_fw_facade::die::Nor;
use ngfxe_fw_facade::phoenix::FlashFile;

use super::dct4::{BEFORE_EXTRACT_MS, MACHINE_HZ, names};
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{self, Files, Inputs, Members, Pmm};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::{self, BuildRecipe, Library, Trust, installers};
use crate::stages;
use crate::stamp::{BringupStamp, Fingerprint, FirstStart, Key, LayStamp, Stamp, fingerprint};
use crate::variant::Variant;

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-ape");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted for its first start, no content and no product file laid; its dies
/// keyed by its own revision and made by name only ([`recipe`]).
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: REVISION,
    boots: true,
    content: None,
    product_file: false,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: Some(recipe),
};

/// What a die of this procedure leaves out, as its stamp names it.
pub const LACKS: &str = "no factory set";

/// The package's steps the procedure leaves out, a known-limitations row (`cargo xtask check-debt` reads it).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "engine-factory-set",
    rung: Rung::L0,
    target: Rung::L1,
}];

/// The recipe of the registered `build` of `product`: its package's modem image and engine files, by its pins, and the
/// package its flash loader is taken from. `None` for a build of another procedure, one without pins, or a rule that
/// names no loader.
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
        firmware: ngfxe_catalogue::support::firmware_text(build)?,
        installer,
        variant_installer,
        loader: Some(recipe::loader(rule, pins, lib)?),
        dpc: pins.container.map(String::from),
        // the modem's image, decrypted from the package
        mcu: String::from(pins.member(ImageRole::Mcu)?),
        corpus_mcu: None,
        // the modem has neither: the language and the content are the engine's
        ucp: String::new(),
        ppm: String::new(),
        nai: None,
        pm: None,
        sw_type: None,
        // laid in the modem's permanent memory with its image
        made: rule.made.value().unwrap_or_default(),
        // nothing is written through the phone's services
        settings: &[],
        first_start: rule.first_keys(),
        first_desk: rule.first_desk(),
        switches_off: rule.first_start_switches_off(),
        first_use: rule.first_use(),
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        dsp: DspChoice::Lle,
        procedure: PROCEDURE,
        variant: None,
    })
}

/// The engine's part of a package: the flash loader's file, and the files it writes, in their order.
struct Engine {
    loader: Vec<u8>,
    area: (u32, u32),
    files: Vec<(String, Vec<u8>)>,
}

impl Engine {
    /// Its files, each with its size and SHA-256.
    fn words(&self) -> String {
        let one = |(name, bytes): &(String, Vec<u8>)| {
            let f = fingerprint(bytes);
            format!("{name} ({} bytes, SHA-256 {})", f.size, f.sha256)
        };
        self.files.iter().map(one).collect::<Vec<_>>().join(", ")
    }

    /// The files of the variant `v` for its stamp, its language's and its user disk's: each one's size and SHA-256, of no
    /// bytes for one it has not.
    fn of_variant(&self, v: Option<&Variant>) -> (Fingerprint, Fingerprint) {
        let of = |name: Option<&String>| {
            let file = name.and_then(|n| self.files.iter().find(|(m, _)| m == n));
            fingerprint(file.map_or(&[], |(_, b)| b))
        };
        (of(v.map(|v| &v.ppm)), of(v.map(|v| &v.content)))
    }
}

/// `r`'s inputs: the modem's image, linked at the flash address `base`, the store of the records its rule makes, for
/// the board's own flash, and the engine's part.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, naming the file: one that is not in the package, an image whose checksum
/// does not close, that is linked elsewhere or that does not take the records on the board's flash, a loader that is
/// not the pinned one.
fn gather(r: &BuildRecipe, files: &Files, base: u32) -> Result<(Inputs, Engine), FactoryError> {
    let members = Members::open(r, files, false)?;
    let limits = Limits::default();
    let file = members.member(&r.mcu)?;
    let areas = FlashFile::parse(file.clone(), &limits)
        .map_err(|e| FactoryError::failed(Stage::Inputs, format!("{}: {e}", r.mcu)))?
        .erase_areas();
    let main = inputs::main_image(r, None, || Ok(file), &limits, Some(base))?;
    let Some(l) = &r.loader else {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!("{}: its recipe names no flash loader", r.build),
        ));
    };
    let written = l
        .files
        .iter()
        .map(|m| members.member(m).map(|b| (m.clone(), b)))
        .collect::<Result<Vec<_>, _>>()?;
    let engine = Engine {
        loader: inputs::loader(r, files)?,
        // as the files themselves divide the chip; the pin's division for those that do not say
        area: written
            .iter()
            .find_map(|(_, b)| division(b))
            .unwrap_or((l.pin.area.image, l.pin.area.raw)),
        files: written,
    };
    let sectors =
        ngfxe_catalogue::media::flash_sectors(r.board).map_err(|why| FactoryError::failed(Stage::Inputs, why))?;
    let pmm = inputs::store(r, &main.plain, None, sectors)?;
    let inp = Inputs {
        mcu: main.plain,
        mcu_how: main.how,
        mcu_areas: areas,
        ucp: Vec::new(),
        content_image: None,
        ppm: Vec::new(),
        pack_files: engine.of_variant(r.variant.as_ref()),
        ppm_at: None,
        ucp_at: None,
        nai: None,
        pmm,
        before_extract_ms: BEFORE_EXTRACT_MS,
        before_extract_from: String::from("default"),
    };
    Ok((inp, engine))
}

/// The engine's DiskOnChip, written by its loader; the host's word to stop ends it after the loader's current block.
fn lay_engine(r: &BuildRecipe, host: &dyn Host, e: &Engine) -> Result<LaidChip, FactoryError> {
    let files: Vec<&[u8]> = e.files.iter().map(|(_, b)| b.as_slice()).collect();
    let what = ChipFiles {
        loader: &e.loader,
        area: e.area,
        files: &files,
    };
    // the bytes of the files gone, which a person's build is told by
    let chip = lay_chip(r.board, &what, &mut |n, gone| {
        let before: usize = files.iter().take(n).map(|f| f.len()).sum();
        crate::watch::reached((before + gone) as u64) && !host.cancelled()
    })
    .map_err(|why| FactoryError::failed(Stage::Lay, why))?
    .ok_or_else(|| FactoryError::failed(Stage::Lay, make::CANCELLED))?;
    if chip.unmodelled != 0 {
        return Err(FactoryError::failed(
            Stage::Lay,
            format!(
                "the flash loader gave the DiskOnChip {} command(s) its model does not carry",
                chip.unmodelled
            ),
        ));
    }
    Ok(chip)
}

/// How long nothing is written on the DiskOnChip for the phone to be at rest: 15 s. After its last question the engine
/// lays the files of its programs for some 47 s without such a gap \[C:run\].
pub const AT_REST: u64 = 15 * MACHINE_HZ;
/// The first start's budget after its last key, within which the phone has to come to rest.
pub const RESTS_WITHIN: u64 = 240 * MACHINE_HZ;

/// The first start's options: the laid die, the built-in SIM and no network, the DSPs' own code, `keys` pressed.
#[must_use]
pub fn first_start(keys: &[FirstKey]) -> SessionOptions {
    let (keys, last) = stages::pressed(keys);
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(HostPath::from(names::LAID))),
            nor_out: Some(HostPath::from(names::FINAL)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.net.cell.on = false;
    o.machine.dsp = DspChoice::Lle;
    o.run.steps = last + RESTS_WITHIN;
    o.scripts.keys = Some(keys);
    o
}

/// Whether `page` stands on the display `f`.
fn stands(page: &Shown, f: &Frame<'_>) -> bool {
    let (from, to) = (usize::from(page.columns.0) * 3, usize::from(page.columns.1) * 3);
    let part: Option<Vec<&[u8]>> = (page.rows.0..page.rows.1)
        .map(|y| {
            f.rgb
                .chunks_exact(usize::from(f.width) * 3)
                .nth(usize::from(y))?
                .get(from..to)
        })
        .collect();
    part.is_some_and(|rows| sha256_hex(&rows.concat()) == *page.sha256)
}

/// How long before a press the display is first looked at for its page: two of a run's slices.
const LOOKED_AT: u64 = 2 * stages::SLICE;

/// The presses of a first start, each held to the page it is meant for: the one that stood at the last look before it.
struct Pages<'a> {
    keys: &'a [FirstKey],
    steps: &'a [u64],
    /// Whether the phone shows the pages the rule names: a build's own variant does, another one has other languages.
    known: bool,
    /// Whether the page of the first of `keys` stood at the last look.
    stood: bool,
}

impl Pages<'_> {
    /// The display `f` at `now`: how many presses are left from the first that came to another page than its own;
    /// `None` while all did well.
    fn astray(&mut self, now: u64, f: Option<&Frame<'_>>) -> Option<usize> {
        while let (Some((key, keys)), Some((at, steps))) = (self.keys.split_first(), self.steps.split_first()) {
            if now <= *at {
                if at - now <= LOOKED_AT {
                    self.stood = key
                        .on
                        .is_none_or(|page| !self.known || f.is_some_and(|f| stands(&page, f)));
                }
                return None;
            }
            // the press has come
            if !std::mem::take(&mut self.stood) {
                return Some(self.keys.len());
            }
            (self.keys, self.steps) = (keys, steps);
        }
        None
    }
}

/// What is seen of the phone at its first start, slice by slice.
#[derive(Default)]
struct Seen {
    /// The pictures of the main display, each with the step it was first seen at: its generation, and its bytes' FNV-1a-64.
    pictures: Vec<(u64, u64, u64)>,
    /// Whether the last of them is black: the display off.
    dark: bool,
    /// The DiskOnChip's count of changes, and the step it was first seen at.
    disk: Option<(u64, u64)>,
}

impl Seen {
    /// The picture and the DiskOnChip of `s` now.
    fn look(&mut self, s: &Session) {
        let now = s.steps();
        if let Some(f) = s.frames().first()
            && self.pictures.last().is_none_or(|p| p.1 != f.generation)
        {
            self.pictures.push((now, f.generation, fnv1a64_of(f.rgb)));
            self.dark = f.rgb.iter().all(|b| *b == 0);
        }
        let changes = s.disk_changes();
        if self.disk.map(|d| d.1) != changes {
            self.disk = changes.map(|c| (now, c));
        }
    }

    /// Whether nothing was written on the DiskOnChip for [`AT_REST`] before `now`.
    fn at_rest(&self, now: u64) -> bool {
        self.disk.is_some_and(|(at, _)| now.saturating_sub(at) >= AT_REST)
    }

    /// The picture that stood at `step`.
    fn picture_at(&self, step: u64) -> Option<u64> {
        self.pictures.iter().take_while(|p| p.0 <= step).last().map(|p| p.2)
    }

    /// The first of `presses`, each its number and its step, that left the picture as it was until the next of them, or
    /// until `end`, by its number.
    fn unanswered(&self, presses: &[(usize, u64)], end: u64) -> Option<usize> {
        let after = presses.iter().skip(1).map(|p| p.1).chain([end]);
        presses
            .iter()
            .zip(after)
            .find(|((_, at), next)| self.picture_at(*at) == self.picture_at(*next))
            .map(|((n, _), _)| *n)
    }
}

/// Both media as a first start left them, and its record; or why the phone went another way than the keys mean.
type Started = Result<(FirstStart, Vec<u8>, Vec<u8>), String>;

/// The first start's run on the laid modem `die` and the DiskOnChip `chip` ([`first_start`]), ended when the phone is at
/// rest after its last key.
///
/// # Errors
/// [`FactoryError::Failed`] at the first boot where the session refuses to open or breaks, or the build was cancelled.
fn run_first_start(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    die: &[u8],
    chip: &LaidChip,
) -> Result<Started, FactoryError> {
    let steps = stages::steps_of(r.first_start);
    let last = steps.last().copied().unwrap_or_default();
    let display = r.board.touch_display().map(DisplayId);
    let mut hand = stages::Hand::new(r.first_start, display);
    let mut seen = Seen::default();
    let mut pages = Pages {
        keys: r.first_start,
        steps: &steps,
        known: r.variant.is_none(),
        stood: false,
    };
    let desk = r.first_desk.filter(|_| pages.known);
    // the first press on another page, by those left from it; whether the desk stands at the end
    let (mut astray, mut home) = (None, false);
    // the chip as the phone left it is what a phone is made with
    let mut file = None;
    let run = stages::run_seen(
        Stage::FirstBoot,
        make::with_dsp(first_start(r.first_start), r),
        SessionInputs {
            image: Some(Ok(die.to_vec())),
            media: vec![(MediaSlot(chip.slot.clone()), Ok(chip.file.clone()))],
            builtin_signatures: false,
            ..SessionInputs::default()
        },
        &mut hand,
        &mut |s| {
            seen.look(s);
            let (now, frames) = (s.steps(), s.frames());
            astray = pages.astray(now, frames.first());
            let rests = now >= last + AT_REST && seen.at_rest(now);
            if rests {
                file = s.disk().map(|d| d.as_made().to_file());
                home = desk.is_none_or(|desk| frames.first().is_some_and(|f| stands(&desk, f)));
            }
            !rests && astray.is_none() && !host.cancelled()
        },
    )?;
    make::check_cancel(host, Stage::FirstBoot)?;
    if opts.keep_work {
        make::write(host, &make::work(&r.build, "firstStart.log"), run.log().as_bytes())?;
    }
    if let Some((at, why)) = &run.power_off {
        return Ok(Err(format!("the phone switched itself off at step {at}: {why}")));
    }
    if let Some((_, line)) = run.started_again.first() {
        return Ok(Err(format!("the phone started again: {line}")));
    }
    if let Some(left) = astray {
        return Ok(Err(format!(
            "the new phone didn't reach its home screen: another page stood at press {} of {}",
            steps.len() + 1 - left,
            steps.len()
        )));
    }
    if let Some(n) = hand.missed() {
        return Ok(Err(format!(
            "the field that press {n} of {} touches was not there",
            steps.len()
        )));
    }
    // a touch that only lights the display has no other picture to wait for
    let asks = |k: &FirstKey| !matches!(k.press, FirstPress::Light { .. });
    let presses: Vec<(usize, u64)> = (1..)
        .zip(r.first_start)
        .zip(&steps)
        .filter(|((_, k), _)| asks(k))
        .map(|((n, _), at)| (n, *at))
        .collect();
    if let Some(n) = seen.unanswered(&presses, run.steps) {
        return Ok(Err(format!(
            "press {n} of {} changed nothing on the display",
            steps.len()
        )));
    }
    if r.switches_off && !seen.dark {
        return Ok(Err(String::from("the phone is not switched off at the end")));
    }
    if !r.switches_off && !home {
        return Ok(Err(String::from("the new phone didn't reach its home screen")));
    }
    let Some(file) = file else {
        return Ok(Err(String::from("the phone still wrote on its DiskOnChip at the end")));
    };
    let record = FirstStart {
        keys: u32::try_from(steps.len()).unwrap_or(u32::MAX),
        restart_at: None,
        answers: Vec::new(),
        off_at: run.steps,
        off_reason: format!(
            "at rest: nothing written on the DiskOnChip for {} s",
            AT_REST / MACHINE_HZ
        ),
        sha256: sha256_hex(&run.die).to_string(),
    };
    Ok(Ok((record, run.die, file)))
}

/// A die's record of its first start, where it had one; its NOR; its DiskOnChip's slot and file.
type Die = (Option<Box<FirstStart>>, Vec<u8>, (String, Vec<u8>));

/// The laid `die` and `chip` after the phone's first start ([`run_first_start`]), its lines said. As they were laid,
/// with no record, where the recipe names no keys or the phone went another way than they mean: its phone asks its
/// person.
fn started(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    die: Vec<u8>,
    chip: LaidChip,
    say: &mut Say<'_>,
) -> Result<Die, FactoryError> {
    if r.first_start.is_empty() {
        return Ok((None, die, (chip.slot, chip.file)));
    }
    say.line(format!(
        "first start: the start-up assistant answered to the desk, {} presses, then the phone left to come to rest",
        r.first_start.len()
    ));
    crate::watch::parts(&told::first_start(r.first_start));
    Ok(match run_first_start(r, host, opts, &die, &chip)? {
        Ok((record, die, file)) => {
            say.line(format!(
                "first start: ended at step {} ({})",
                record.off_at, record.off_reason
            ));
            (Some(Box::new(record)), die, (chip.slot, file))
        }
        Err(why) => {
            say.line(format!(
                "first start: left out, the phone asks its person's questions at its first start: {why}"
            ));
            (None, die, (chip.slot, chip.file))
        }
    })
}

/// The modem's NOR, `nor`, erased but for its image from the start and the store behind it.
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: an image larger than the NOR, a store outside it or over the image.
fn lay_modem(r: &BuildRecipe, inp: &Inputs, nor: Nor) -> Result<Vec<u8>, FactoryError> {
    let failed = |why: String| FactoryError::failed(Stage::Lay, why);
    let mut die = vec![0xFF; nor.size as usize];
    let Some((image, rest)) = die.split_at_mut_checked(inp.mcu.len()) else {
        return Err(failed(format!(
            "{}: {} bytes on a NOR of {}",
            r.mcu,
            inp.mcu.len(),
            nor.size
        )));
    };
    image.copy_from_slice(&inp.mcu);
    if let Some(p) = &inp.pmm {
        let at = (p.base as usize)
            .checked_sub(nor.base as usize)
            .and_then(|off| off.checked_sub(inp.mcu.len()))
            .and_then(|from| rest.get_mut(from..from.checked_add(p.flat.len())?))
            .ok_or_else(|| {
                failed(format!(
                    "the permanent memory's {} is not behind the image on the NOR",
                    store_text(p)
                ))
            })?;
        at.copy_from_slice(&p.flat);
    }
    Ok(die)
}

/// Where a store lies, as the lay's stamp and its log line say it.
fn store_text(p: &Pmm) -> String {
    format!("0x{:08X} + {}", p.base, p.flat.len())
}

/// How the procedure makes a die ([`crate::ensure`]'s): the modem's image and its records on its NOR, the engine's
/// files on its DiskOnChip, then the phone's first start.
///
/// # Errors
/// As [`gather`]'s, [`lay_modem`]'s and [`lay_engine`]'s; a cancelled build, at its next step.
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
    // a person's build told by what the loader has written and by the phone's steps while it lasts (`crate::watch`)
    let _watched = crate::watch::watch(host, told::LOADING);
    make::check_cancel(host, Stage::Inputs)?;
    let nor = make::nor(r)?;
    say.line(format!("inputs: {} (no product file)", r.installers_text()));
    say.progress(Progress::Inputs);
    let (inp, engine) = gather(r, &files, nor.base)?;
    drop(files);
    if opts.keep_work {
        make::keep_mcu(host, b, &inp)?;
    }
    make::check_cancel(host, Stage::Lay)?;
    let die = lay_modem(r, &inp, nor)?;
    let pmm_area = inp.pmm.as_ref().map(store_text).unwrap_or_default();
    say.line(format!(
        "lay: the modem's image, 0x{:08X} + {}, on its NOR; {} made record(s) in its permanent memory, {}; the \
         engine's {} on its DiskOnChip, by the chip's own loader",
        nor.base,
        inp.mcu.len(),
        r.made.len(),
        if pmm_area.is_empty() { "none laid" } else { &pmm_area },
        engine
            .files
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    ));
    crate::watch::parts(&[told::writing(engine.files.iter().map(|(_, f)| f.len()).sum())]);
    let chip = lay_engine(r, host, &engine)?;
    say.line(format!(
        "lay: {}: {} (SHA-256), {} pages programmed and {} blocks erased in {} ms of the phone's",
        chip.slot,
        fingerprint(&chip.file).sha256,
        chip.programs,
        chip.erases,
        chip.ms
    ));
    say.progress(Progress::Laid);
    if opts.keep_work {
        make::write(host, &make::work(b, names::LAID), &die)?;
        let own = chip.slot.rsplit_once('.').map_or(chip.slot.as_str(), |(_, own)| own);
        make::write(host, &make::work(b, &beside(names::LAID, own)), &chip.file)?;
    }
    let laid = sha256_hex(&die).to_string();
    make::check_cancel(host, Stage::FirstBoot)?;
    let (start, die, other) = started(r, host, opts, die, chip, &mut say)?;
    let die_sha = sha256_hex(&die).to_string();
    let others = [other];
    let golden = make::say_die(r, &die_sha, &others, &mut say);
    let mut stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(LayStamp {
                procedure: make::lay_label(PROCEDURE, REVISION),
                window: String::from("none"),
                content: engine.words(),
                pmm_area,
                sha256: laid,
            }),
            stage_a: None,
            final_lay: None,
            bringup: Some(BringupStamp {
                lacks: String::from(LACKS),
                nand: String::from("the engine's files, as the chip's own loader writes them"),
            }),
        },
        None,
        &die,
        golden,
        host,
        t0,
    );
    stamp.die.media = make::media_stamps(&others);
    stamp.first_start = start;
    make::finish(host, b, &say, &die, &others, None, stamp)
}

/// The build's parts as a person is told them (`crate::watch`): its words for each, and its share of the build by the
/// time it takes. In a browser the package is read in one to four seconds, the DiskOnChip is written in 36 to 45, and the
/// first start runs for some 240 to 275 \[C:run: both phones' builds in Chrome\].
mod told {
    use ngfxe_desc::FirstKey;

    use super::AT_REST;
    use crate::stages;
    use crate::watch::{MILLE, Part};

    /// The thousandths reading takes.
    const LOADED: u32 = 10;
    /// The thousandths done when the DiskOnChip is written, by the time measured on both phones' makings, natively and
    /// in a browser: about 170, and a little more for the phone's first seconds, which cost most.
    const WRITTEN: u32 = 200;
    /// The thousandths done when the phone asks its first question. Until then it starts its programs without a pause;
    /// after that it waits for its person most of the time, and as many of its steps take about half the time.
    const ASKS: u32 = 640;

    /// The package read, the modem's image deciphered.
    pub(super) const LOADING: Part = Part {
        words: "loading your package",
        from: 0,
        to: LOADED,
        start: 0,
        end: 0,
    };

    /// The engine's files, `bytes` in all, written on its DiskOnChip.
    pub(super) const fn writing(bytes: usize) -> Part {
        Part {
            words: "writing the phone's memory",
            from: LOADED,
            to: WRITTEN,
            start: 0,
            end: bytes as u64,
        }
    }

    /// The phone's first start: the phone started until the first of `keys` is pressed, then all of them pressed and
    /// the phone left until it is at rest. One word for both: a person sees one start.
    pub(super) fn first_start(keys: &[FirstKey]) -> [Part; 2] {
        let steps = stages::steps_of(keys);
        let [asks, last] = [steps.first(), steps.last()].map(|s| s.copied().unwrap_or_default());
        let part = |(from, to), (start, end)| Part {
            words: "first start",
            from,
            to,
            start,
            end,
        };
        [
            part((WRITTEN, ASKS), (0, asks)),
            part((ASKS, MILLE), (asks, last + AT_REST)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_catalogue::CATALOGUE;

    use super::*;
    use crate::recipe::NoLibrary;

    /// The procedure's answers: a die of two media made by name, the phone booted for its first start.
    #[test]
    fn the_procedure_s_answers() {
        let p = crate::procedure::procedure(PROCEDURE).expect("its row");
        assert_eq!(
            (p.boots, p.content, p.product_file, p.by_name.is_some()),
            (true, None, false, true)
        );
        assert_eq!(p.of_record, REVISION);
    }

    /// Every registered build of the procedure has a recipe that names its engine's files in the order they are written
    /// and the loader's package, no pack and no product file; a build of another procedure has none here.
    #[test]
    fn a_registered_build_s_recipe_names_the_engine_s_files_and_the_loader_s_package() {
        let mut found = 0;
        for (p, b) in CATALOGUE.builds() {
            let own = p.package_of(b).is_some_and(|(_, rule)| rule.procedure == PROCEDURE);
            let r = recipe(p, b, &NoLibrary);
            assert_eq!(r.is_some(), own, "{}", b.id);
            let Some(r) = r else { continue };
            found += 1;
            let l = r.loader.as_ref().expect("its loader");
            let pinned = b.pins.expect("its pins").members_of(ImageRole::Ape);
            assert!(pinned.eq(l.files.iter().map(String::as_str)), "{}: {:?}", b.id, l.files);
            assert!(!l.installer.is_empty() && !l.files.is_empty(), "{}", b.id);
            assert_eq!((r.ucp.as_str(), r.ppm.as_str(), &r.pm), ("", "", &None), "{}", b.id);
            assert!(r.key_fields().loader.is_some(), "{}", b.id);
            // the records its rule makes, which its key names
            let made = p
                .package_of(b)
                .and_then(|(_, rule)| rule.made.value())
                .unwrap_or_default();
            assert_eq!(
                (r.made.len(), r.key_fields().made.is_some()),
                (made.len(), !made.is_empty()),
                "{}",
                b.id
            );
            assert_eq!(make::nor(&r).map(|n| n.size), Ok(4 << 20), "{}", b.id);
        }
        assert!(found > 0, "a build of the procedure");
    }

    /// The modem's NOR holds its image from the start and the store at its own address, erased between and behind; a
    /// store that does not lie behind the image on the NOR is refused, and so is an image larger than the NOR.
    #[test]
    fn the_store_lies_behind_the_modem_s_image() {
        let (p, b) = CATALOGUE
            .builds()
            .find(|(p, b)| p.package_of(b).is_some_and(|(_, rule)| rule.procedure == PROCEDURE))
            .expect("a build of the procedure");
        let r = recipe(p, b, &NoLibrary).expect("its recipe");
        let nor = Nor {
            base: 0x0100_0000,
            size: 0x100,
        };
        let inp = |mcu: usize, pmm: Option<(u32, usize)>| Inputs {
            mcu: vec![0x11; mcu],
            mcu_how: inputs::McuHow::Corpus,
            mcu_areas: Vec::new(),
            ucp: Vec::new(),
            content_image: None,
            ppm: Vec::new(),
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: None,
            ucp_at: None,
            nai: None,
            pmm: pmm.map(|(base, len)| Pmm {
                flat: vec![0x22; len],
                base,
            }),
            before_extract_ms: 0,
            before_extract_from: String::new(),
        };
        let die = lay_modem(&r, &inp(0x40, Some((0x0100_00C0, 0x20))), nor).expect("the lay");
        let want = [vec![0x11; 0x40], vec![0xFF; 0x80], vec![0x22; 0x20], vec![0xFF; 0x20]].concat();
        assert_eq!(die, want);
        assert_eq!(lay_modem(&r, &inp(0x100, None), nor), Ok(vec![0x11; 0x100]));
        for (mcu, pmm) in [
            (0x101, None),
            (0x40, Some((0x0100_003F, 1))),
            (0x40, Some((0x0100_00F0, 0x11))),
            (0x40, Some((0x00FF_FFFF, 1))),
        ] {
            assert!(lay_modem(&r, &inp(mcu, pmm), nor).is_err(), "{mcu:x} {pmm:x?}");
        }
    }

    /// A first start of three keys, for the tests.
    const KEYS: [FirstKey; 3] = [key(100_000, "kb-down"), key(5_000, "cba1"), key(10_000, "cba1")];

    const fn key(after_ms: u32, key: &'static str) -> FirstKey {
        FirstKey::key(after_ms, key)
    }

    /// The first start presses its keys at the times its rule names, with no network, and has its budget after the last;
    /// every registered rule's keys are the board's own.
    #[test]
    fn the_first_start_presses_the_rule_s_keys() {
        let o = first_start(&KEYS);
        assert_eq!(
            o.scripts.keys.as_deref(),
            Some("2600000000:kb-down:3120000,2730000000:cba1:3120000,2990000000:cba1:3120000")
        );
        assert_eq!(stages::steps_of(&KEYS), [2_600_000_000, 2_730_000_000, 2_990_000_000]);
        assert_eq!((o.net.cell.on, o.run.steps), (false, 2_990_000_000 + RESTS_WITHIN));
        for (p, b) in CATALOGUE.builds() {
            let Some(r) = recipe(p, b, &NoLibrary) else { continue };
            let (_, rule) = p.package_of(b).expect("its rule");
            for k in r.first_start.iter().chain(rule.first_keys_of_others()) {
                let known = match k.press {
                    FirstPress::Key(name) => r.board.keys.key(name).is_some(),
                    FirstPress::Touch { .. } | FirstPress::Light { .. } | FirstPress::TouchField(_) => {
                        r.board.touch_display().is_some()
                    }
                };
                assert!(known, "{}: {:?}", b.id, k.press);
            }
        }
    }

    /// A person's build is told its parts in order, each beginning where the last ends, from its package read to the
    /// phone at rest, short of the build's end; the first start, the longest, climbs with the phone's steps.
    #[test]
    fn a_build_s_parts_climb_to_the_phone_at_rest() {
        let (loading, writing) = (told::LOADING, told::writing(1_000));
        let [starting, asked] = told::first_start(&KEYS);
        assert_eq!(
            [loading, writing, starting, asked].map(|p| p.words),
            [
                "loading your package",
                "writing the phone's memory",
                "first start",
                "first start"
            ]
        );
        assert_eq!((loading.from, loading.to, writing.to), (0, writing.from, starting.from));
        assert_eq!((starting.to, starting.end), (asked.from, asked.start));
        assert_eq!((asked.to, asked.end), (crate::watch::MILLE, 2_990_000_000 + AT_REST));
        assert!(
            asked.to - starting.from > 4 * (writing.to - writing.from),
            "{writing:?} {starting:?} {asked:?}"
        );
        for p in [starting, asked] {
            let told = [p.start, p.start.midpoint(p.end), p.end, u64::MAX].map(|s| p.at(s));
            assert!(told.is_sorted() && told[1] > told[0] && told[2] > told[1], "{told:?}");
            assert!(told[3] < p.to, "a part's end is the next one's, or the host's, to tell");
        }
    }

    /// A page is known by the part of the display its rule names, wherever the rest changes; a part that is not on the
    /// display never stands.
    #[test]
    fn a_page_is_known_by_its_part_of_the_display() {
        // four columns, two rows; the part is the two columns in the middle of the second row
        let mut rgb: Vec<u8> = (0..24).collect();
        let sum: &'static str = Box::leak(sha256_hex(&rgb[15..21]).to_string().into_boxed_str());
        let part = Shown {
            columns: (1, 3),
            rows: (1, 2),
            sha256: sum,
        };
        let on = |page: &Shown, rgb: &[u8]| stands(page, &frame(rgb));
        assert!(on(&part, &rgb));
        rgb[14] = 0xFF;
        rgb[21] = 0xFF;
        assert!(on(&part, &rgb), "beside the part");
        rgb[15] = 0xFF;
        assert!(!on(&part, &rgb), "in the part");
        for (columns, rows) in [((1, 5), (1, 2)), ((1, 3), (1, 3))] {
            let outside = Shown { columns, rows, ..part };
            assert!(!on(&outside, &rgb), "{outside:?}");
        }
    }

    /// A display of four columns and two rows.
    fn frame(rgb: &[u8]) -> Frame<'_> {
        Frame {
            display: DisplayId(0),
            width: 4,
            height: 2,
            generation: 0,
            rgb,
        }
    }

    /// A press is held to the page that stood just before it: what it opens itself, and what came and went earlier, is
    /// not asked. The first press on another page ends the start, and so does one before which nobody looked.
    #[test]
    fn a_press_is_held_to_the_page_it_is_meant_for() {
        let (first, second) = ([1; 24], [2; 24]);
        let page = |rgb: &[u8]| Shown {
            columns: (0, 4),
            rows: (0, 2),
            sha256: Box::leak(sha256_hex(rgb).to_string().into_boxed_str()),
        };
        let second_ms = MACHINE_HZ / 1_000;
        let keys = [
            FirstKey::key(1_000, "cba1").on(page(&first)),
            FirstKey::light(1_000, 1, 1),
            FirstKey::key(1_000, "cba1").on(page(&second)),
        ];
        let steps = stages::steps_of(&keys);
        assert_eq!(steps, [1_000, 2_000, 3_000].map(|ms| ms * second_ms));
        // the display from each of the times on, looked at every 100 ms
        let of = |known: bool, shown: &[(u64, &[u8])], every: u64| {
            let mut pages = Pages {
                keys: &keys,
                steps: &steps,
                known,
                stood: false,
            };
            (1..=40).map(|n| n * every).find_map(|ms| {
                let rgb = shown.iter().rfind(|(from, _)| *from <= ms).map(|(_, rgb)| *rgb)?;
                pages.astray(ms * second_ms, Some(&frame(rgb)))
            })
        };
        let run = |shown: &[(u64, &[u8])], every: u64| of(true, shown, every);
        assert_eq!(run(&[(0, &first), (1_100, &second)], 100), None);
        assert_eq!(of(false, &[(0, &second)], 100), None, "another variant's pages");
        assert_eq!(
            run(&[(0, &second), (900, &first), (1_100, &second)], 100),
            None,
            "the page came in time"
        );
        assert_eq!(run(&[(0, &second)], 100), Some(3), "the first press");
        assert_eq!(
            run(&[(0, &first), (3_100, &second)], 100),
            Some(1),
            "the page came after its press"
        );
        assert_eq!(
            run(&[(0, &first), (1_100, &second)], 700),
            Some(2),
            "nobody looked just before the second"
        );
    }

    /// Every registered first start says each press's page, the last of them its phone's desk where it is switched off
    /// there, and the digests are SHA-256.
    #[test]
    fn every_press_has_its_page() {
        for (p, b) in CATALOGUE.builds() {
            let Some(r) = recipe(p, b, &NoLibrary) else { continue };
            let desk = r.first_desk.expect("its desk");
            let pages: Vec<Shown> = r.first_start.iter().filter_map(|k| k.on).collect();
            assert_eq!(pages.len(), r.first_start.len(), "{}: a press without its page", b.id);
            assert!(
                !r.switches_off || pages.contains(&desk),
                "{}: switched off elsewhere",
                b.id
            );
            for s in pages.iter().chain([&desk]) {
                assert!(
                    s.columns.0 < s.columns.1 && s.rows.0 < s.rows.1 && s.sha256.len() == 64,
                    "{}: {s:?}",
                    b.id
                );
            }
        }
    }

    /// A key is answered by another picture before the next one, the last by one before the end; the phone is at rest
    /// once its DiskOnChip has stood long enough.
    #[test]
    fn a_first_start_is_held_to_what_the_phone_shows() {
        let steps = [(1, 100), (2, 200), (3, 300)];
        let seen = |pictures: &[(u64, u64)]| Seen {
            pictures: pictures.iter().zip(1..).map(|((at, p), g)| (*at, g, *p)).collect(),
            disk: Some((350, 7)),
            ..Seen::default()
        };
        let whole = seen(&[(10, 1), (110, 2), (290, 3), (310, 4)]);
        assert_eq!(whole.unanswered(&steps, 400), None);
        assert_eq!(
            whole.unanswered(&steps, 305),
            Some(3),
            "the last key's answer is looked for to the end"
        );
        // the second page never came: the third key went to the first page's successor
        assert_eq!(seen(&[(10, 1), (110, 2), (310, 4)]).unanswered(&steps, 400), Some(2));
        // a second press that only lights the display is not asked for a picture, and the first has until the third
        let lit = seen(&[(10, 1), (210, 2), (310, 3)]);
        assert_eq!(lit.unanswered(&steps, 400), Some(1));
        assert_eq!(lit.unanswered(&[(1, 100), (3, 300)], 400), None);
        assert!(!whole.at_rest(350 + AT_REST - 1) && whole.at_rest(350 + AT_REST));
        assert!(
            !Seen::default().at_rest(u64::MAX),
            "a phone without the chip never rests by it"
        );
    }
}
