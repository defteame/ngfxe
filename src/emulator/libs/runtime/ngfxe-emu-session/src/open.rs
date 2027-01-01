// SPDX-License-Identifier: MPL-2.0

//! [`Session::open`] runs the stages below in order, each late option judged at its point. A run with a bad option
//! prints what comes before its refusal, then the refusal's line (`OpenError::printed`, then `OpenError::lines`).
//!
//! Each image platform has an opener ([`dct4`], [`tiku`]) that reads an image as the person gave it, chosen by reading
//! the image ([`platform`]): `--firmware` and `--flash` name the flag, never the platform. A family in bring-up
//! registers its opener as a row of data ([`OPENERS`], `wd2`'s with its feature), tried first. The DCT-4 opener takes
//! every image that is not another's, with its refusals.
//!
//! | Stage | Where |
//! |---|---|
//! | the image, which machine | the opener's `resolve` ([`dct4::resolve`], [`tiku::resolve`]) |
//! | `--keys` | [`crate::spec::keys`] against the board's keypad |
//! | the die, the image's format, the landmarks | the opener's `lay` ([`dct4::lay`], [`tiku::lay`]) |
//! | the board's other media | each given beside the `--flash` image, or erased with its line ([`media`]) |
//! | the models, the boot state, the NOR, the flash check | `ngfxe_assembly::assemble`, each late option to be refused replaced by a harmless one |
//! | the PMM on the attached NOR | [`Opened::pmm_on_die`] |
//! | the header lines and the late refusals | `Header`, in the run's order |
//! | the host links' `listening` lines, `--audio-out` | `Header`, from what the frontend's endpoints and files did ([`SessionInputs::listening`], [`SessionInputs::audio_out_refused`]) |
//! | `--snapshot-in` | the machine's two-phase restore, the `restored` lines, the cables re-plugged |
//! | `--rewind` | the ring and its first capture |
//!
//! The submodules: `late` judges the late options, reads what the build's DSP program asks ([`program_asks`]) and
//! makes the node's knobs (`upp_options`); `build` assembles the machine; `header` prints the header lines with each
//! late refusal at its point; `start` holds [`Session::open`] and `Session::start` (the scripts armed, the drivers
//! built, `--snapshot-in` restored, the replay log's header).

mod build;
pub mod dct4;
mod header;
mod late;
pub mod media;
mod start;
pub mod tiku;
#[cfg(feature = "wd2")]
pub mod wd2;

use build::build;
use header::{header, refused};
pub use late::handset;
pub use late::program_asks;
use late::{clock_left, cover_suite, dsp_setup, fit, late, listed_flash, session_asks, upp_options, world_options};
pub(crate) use start::{apply_speed, at_home};

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::config::{
    AccessoryFit, AirConfig, CameraChoice, CoverSuite, DspSetup, Handset, Holder, ImageScene, PanelChoice,
    Scene as CamScene, Takes, UppOptions, VnetCell,
};
use ngfxe_assembly::{
    Assembled, AssemblyError, BesideNode, CellFields, LaidImage, NodeKnobs, Request, WorldOptions, air_config,
    assemble, nor_jedec, panel_catalogue, rtc_state, vnet_cell,
};
use ngfxe_catalogue::Resolved;
use ngfxe_catalogue::card::BoardCard;
use ngfxe_desc::{Board, ConnectorKind};
use ngfxe_emu_core::SectionDecl;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium};
use ngfxe_emu_core::inspect::{Inspect, TraceStart, names};
use ngfxe_emu_core::surface::{CameraScene, PhoneIo, ReportAsk, Switch};
use ngfxe_emu_instruments::knobs::RunKnobs;
use ngfxe_emu_instruments::landmarks::LandmarkSource;
use ngfxe_emu_machine::Cadences;
use ngfxe_emu_proto::api::{BlobKind, Event, ReplayHeader, Report};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::common::{LinkId, MediaSlot, RtcState};
use ngfxe_emu_proto::options::{
    AirOptions, CellOptions, DspChoice, FbusScript, Fitted, ImageSource, JedecId, MicOptions, SessionOptions, Watchdog,
};
use ngfxe_emu_proto::payload::{ExitKind, Line, OpenStage};
use ngfxe_emu_script::fbus::FbusDriver;
use ngfxe_emu_script::scenario::{self, Scenario};
use ngfxe_emu_state::rewind::Rewind;
use ngfxe_fw_core::ImagePlatform;
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_mcu::sig::SetDef;
use ngfxe_fw_write::lay::{Content as LayContent, ImageFlag, Input as LayInput, Laid, Refused, Spec};

use crate::api::OpenError;
use crate::command::Keys;
use crate::drivers::{Drivers, Links, ScriptPc, SoundKeep, net_event};
use crate::identity::{IdentityFacts, identity_list, mode_refusal, options_identity};
use crate::inputs::{Input, InputError, InputWhy, SessionInputs};
use crate::live::Live;
use crate::replay::sha256;
use crate::session::{ScnSection, Session, node_lines, sound_samples, trace_records};
use crate::spec::{self, AdcLimits, CameraScene as SceneSpec, PanelChoice as PanelSpec};

// The rewind ring's cap is written twice, like the probes' caps (`crate::probes`): the protocol's, which `--rewind` is
// judged against, and the ring's, past which `Rewind::new` refuses. Held equal here, where the ring is made.
const _: () = assert!(ngfxe_emu_proto::options::REWIND_SLOTS_MAX == ngfxe_emu_state::rewind::MAX_SLOTS);

/// What the run has printed so far, in order, and where it flushed.
struct Header {
    quiet: bool,
    lines: Vec<Line>,
    /// A flush of stdout after these many lines.
    flushes: Vec<usize>,
}

impl Header {
    /// A flush of stdout here.
    fn flush(&mut self) {
        self.flushes.push(self.lines.len());
    }

    /// A line printed unless `--quiet`.
    fn say(&mut self, text: impl Into<String>) {
        if !self.quiet {
            self.lines.push(Line::out(text));
        }
    }

    /// A line printed under `--quiet` too.
    fn always(&mut self, text: impl Into<String>) {
        self.lines.push(Line::out(text));
    }

    /// A stderr line printed without refusing.
    fn note(&mut self, text: impl Into<String>) {
        self.lines.push(Line::err(text));
    }

    /// The refusal at this point, with what was printed before it.
    fn refuse(self, stage: OpenStage, exit: ExitKind, line: impl Into<String>) -> OpenError {
        OpenError {
            stage,
            exit,
            lines: alloc::vec![line.into()],
            printed: self.lines,
            taken_by: None,
        }
    }

    /// A spec refusal at this point.
    fn refuse_with(self, mut e: OpenError) -> OpenError {
        e.printed = self.lines;
        e
    }

    /// An opener's refusal at this point: what the header printed so far, then the lines the opener printed before it
    /// (its stdout lines unless `--quiet`, its notes always), then its line.
    fn refuse_after(mut self, mut e: OpenError) -> OpenError {
        for l in core::mem::take(&mut e.printed) {
            match l.stream {
                Stream::Stdout => self.say(l.text),
                Stream::Stderr => self.note(l.text),
            }
        }
        self.refuse_with(e)
    }
}

/// The laying's view of a file the frontend read (or could not).
fn content(i: Option<&Input<Vec<u8>>>) -> LayContent<'_> {
    match i {
        Some(Ok(b)) => LayContent::Bytes(b),
        Some(Err(InputError {
            why: InputWhy::Unread(len),
            ..
        })) => LayContent::Unread(*len),
        Some(Err(_)) | None => LayContent::CannotOpen,
    }
}

/// An assembly refusal as the run makes it: the stage, the exit, the words (an image's refusals are its opener's).
pub(crate) fn assembly_error(e: &AssemblyError) -> OpenError {
    let stage = match e {
        AssemblyError::Resolve { .. } | AssemblyError::Nodes { .. } => OpenStage::Board,
        AssemblyError::Facts(_) => OpenStage::Silicon,
        AssemblyError::Node(_)
        | AssemblyError::NoNodeCrate { .. }
        | AssemblyError::Machine(_)
        | AssemblyError::Surface(_) => OpenStage::Build,
    };
    OpenError::new(stage, ExitKind::Refused, format!("{e}"))
}

/// The late options, judged before the machine is built, their refusals kept for their points.
struct Late {
    panel: Result<PanelChoice, OpenError>,
    camera: Result<CameraChoice, OpenError>,
    /// The scene the camera is built with (the live sources' opening scene); `None`: no camera, or one refused.
    scene: Option<CameraScene>,
    scene_name: String,
    adc: Result<Vec<(u8, u16)>, OpenError>,
    battery: Result<Option<u32>, OpenError>,
    sim: Result<Holder, OpenError>,
    fold_at: Result<Vec<u64>, OpenError>,
    /// The functional cover's accessory `--fit` fits, by its id (judged against the board's connectors before the late
    /// options, [`late::fit`]).
    cover: Option<&'static str>,
    /// `--cover-suite`, judged against the build's content caps ([`late::cover_suite`]).
    cover_suite: Option<CoverSuite>,
    /// The identified accessory `--fit` fits at the Pop-Port, judged against the build's own table of identities
    /// ([`late::fit`]).
    accessory: Option<AccessoryFit>,
    /// What an app's new phone has in its power chip's clock ([`late::clock_left`]).
    clock: Option<RtcState>,
}

/// What the build's DSP program asks of the machine's memories ([`program_asks`]): its mailbox layout, as the build
/// records it or the image's own MCU names it, and whether its reset handler copies a section into the top bank, as the
/// boot walker reads the die.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgramAsks {
    /// The layout; `None`: no build records one and the image names none (the node's first layout).
    pub mailbox: Option<ngfxe_desc::MailboxLayout>,
    /// The node fabric's alias over the whole top bank.
    pub top_bank: bool,
}

/// Whether the start in the place of an application engine's boot block says from its start that it is ready to receive
/// (`ngfxe_assembly::NodeKnobs::beside`), as the boot block must: for a version that no build registers. A registered
/// build's image was made by a start that said so only once its first status was out, and keeps it until it is made anew.
pub(crate) fn ready_from_start(r: &Resolved) -> bool {
    r.build.is_none()
}

/// What the options identity reads from the assembled board.
pub(crate) fn identity_facts(a: &Assembled) -> IdentityFacts<'_> {
    IdentityFacts {
        first_panel: a.facts.panels.first().copied(),
        jedec: JedecId {
            mfr: u32::from(a.facts.nor_jedec.mfr),
            dev: u32::from(a.facts.nor_jedec.dev),
            ext: u32::from(a.facts.nor_jedec.ext),
        },
    }
}

/// The refusal of a snapshot taken in the `--dsp` mode `mode` ([`crate::made_before::taken`]'s; `None`: its options are
/// another machine's) by a session of another; `None` for any other snapshot, whose other refusals, if any, stand.
///
/// A load into `Shadow` is refused whatever the file: the predictor depends on the MDI dialogue since power-on and
/// cannot be rebuilt from the LLE machine a snapshot holds, and its private state stays out of D4SN v3. A `shadow`
/// run's snapshot is LLE mode's machine in every section but the identity; a `shadow` run starts from power-on or from
/// its replay log.
pub(crate) fn dsp_mode_refusal(dsp: &DspChoice, mode: Option<&str>, label: &str) -> Option<String> {
    if *dsp == DspChoice::Shadow {
        return Some(format!(
            "{label}: --dsp shadow cannot restore a snapshot: the HLE predicting beside the Lead3 cannot be rebuilt \
             from the LLE machine a snapshot holds; load an LLE snapshot with --dsp lle"
        ));
    }
    mode_refusal(mode?, dsp.name(), label)
}

/// The refusal of a snapshot `file` taken with a memory card in where none is in now, or the other way round; `None` for any
/// other, whose other refusals, if any, stand.
pub(crate) fn card_refusal(a: &Assembled, file: &[u8], label: &str) -> Option<String> {
    use ngfxe_emu_state::d4sn;
    if d4sn::version_of(file) != Some(d4sn::VERSION_4) {
        return None;
    }
    let is_in = a.machine.nodes().iter().any(|n| n.memory_card_changes().is_some());
    let was_in = ngfxe_assembly::media::card_laid(&d4sn::File::parse(file, label).ok()?).is_some();
    let said = |was: &str, is: &str| format!("{label} was taken with {was} in the phone, and {is} in now");
    match (was_in, is_in) {
        (true, false) => Some(said("a memory card", "none is")),
        (false, true) => Some(said("no memory card", "one is")),
        _ => None,
    }
}

/// The parsed `--keys` queued on the machine: each edge as the key driver's inputs, one for each node the key is wired
/// to (the board's surface routes it).
fn queue_script_keys(a: &mut Assembled, pad: &ngfxe_desc::Keypad, keys: &[spec::ScriptKey]) {
    for k in keys {
        for e in ngfxe_emu_script::keys::inputs_of(pad, a.surface.nodes(), k.key, k.at, k.down) {
            a.machine.push_input(e);
        }
    }
}

/// The `--steps` of an interactive or host-link run with none given: `i64::MAX`, until stopped.
const RUN_FOREVER: u64 = 0x7FFF_FFFF_FFFF_FFFF;

/// The scenario's optional section (a snapshot without it restores).
const SCENARIO_SECTION: SectionDecl = ngfxe_emu_core::section!("scenario", scenario::STATE_VERSION).or_absent();

/// What the build made, before the header is printed. Boxed through the stages of [`Session::open`], each in its own
/// frame: the library policy denies frames of 16 KiB or more.
struct Built<'o> {
    assembled: Box<Assembled>,
    h: Header,
    /// The opener's header lines before the `entry` line: the laying's, `firmware`, `machine` (unless `--quiet`).
    opened: Vec<String>,
    /// The media given and laid beside the image's, which the replay log's header pins.
    laid: Vec<media::LaidSum>,
    /// With `--pmm`, the line once the PMM is found on the attached NOR.
    pmm_line: Option<String>,
    /// The image's identity block, as the opener read it, when it carries one.
    ident: Option<FwIdent>,
    /// The phone as the network's operator knows it.
    handset: Handset,
    l: Box<Late>,
    pad: Option<&'static ngfxe_desc::Keypad>,
    script_keys: Vec<spec::ScriptKey>,
    fbus_script: Option<&'o FbusScript>,
}

/// Which machine an image resolves to, before anything is laid (steps 1 and 2).
#[derive(Clone, Debug)]
pub struct Resolution {
    /// What the catalogue resolved.
    pub resolved: Resolved,
    /// The board's card: its ids, its die's base and size, what is fitted (the descriptors by role).
    pub card: BoardCard,
    /// The image's identity, when it carries one.
    pub ident: Result<FwIdent, IdentError>,
    /// Lines the run prints to stderr while resolving without refusing (with their `ngfxe: ` prefix): two products
    /// named, with `--board` given.
    pub notes: Vec<String>,
}

impl Resolution {
    /// The board's keypad (its keys by name, in the catalogue's order: what `--keys` names), when one is fitted.
    #[must_use]
    pub fn keypad(&self) -> Option<&'static ngfxe_desc::Keypad> {
        ngfxe_catalogue::face::keypad(self.resolved.board)
    }

    /// `firmware`, `machine` and a line for each node declared absent: what the image says it is, the machine it
    /// resolved to and how, and what that machine lacks. `--quiet` suppresses them.
    #[must_use]
    pub(crate) fn machine_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let r = &self.resolved;
        match &self.ident {
            Ok(id) => out.push(format!(
                "firmware  {}  V {}  {}  (identity block 0x{:08X}){}",
                id.product,
                id.version,
                id.date,
                id.va,
                if r.pairing.is_some() {
                    ""
                } else {
                    "  -- no pairing registered"
                }
            )),
            Err(IdentError::TwoProducts { .. }) => {
                out.push(String::from("firmware  identity blocks naming two products"));
            }
            Err(IdentError::NotFound) => out.push(String::from("firmware  no identity block in the MCU span")),
        }
        let how = if !r.board_given {
            "  (the firmware's pairing)"
        } else if r.paired {
            "  (--board; a legal pair)"
        } else if self.ident.is_ok() {
            "  (--board; legality NOT judged: no board is registered for this product)"
        } else {
            "  (--board; legality NOT judged: the image does not identify itself)"
        };
        out.push(format!(
            "machine   board {} + silicon {} + companion {}{how}",
            self.card.board_id, self.card.silicon_id, self.card.companion_id
        ));
        for id in r.pairing.map_or(&[][..], |p| p.absent) {
            let die = r.board.node(id).map_or("", |n| n.silicon.id);
            out.push(format!(
                "absent    node {id} ({die}): this machine runs without it, and nothing answers in its place"
            ));
        }
        out
    }
}

/// An image opened by its opener's `lay` ([`dct4::lay`], [`tiku::lay`]): laid on its board's media, with what the
/// machine's identities and its check at reset take of it, and its landmarks.
pub struct Opened {
    /// Which machine.
    pub resolution: Resolution,
    /// The media laid for the board's step node, by slot: what the machine is built from ([`Opened::request`] hands
    /// them on).
    pub media: LaidMedia,
    /// The media laid for the board's other nodes, each with its node's id; handed on as [`Opened::media`] are.
    pub beside: Vec<(&'static str, LaidMedium)>,
    /// What the identities and the flash check take of the image: the firmware hash over the MCU span, and the span.
    pub image: LaidImage,
    /// Where the landmarks came from, and what resolved.
    pub landmarks: LandmarkSource,
    /// The laying's lines, printed unless `--quiet`.
    pub lines: Vec<String>,
    /// With `--pmm`, the DCT-4 laying (the die as laid), kept for the PMM's check after the attach
    /// ([`Opened::pmm_on_die`]); `None` without one, and for an opener that lays no PMM.
    pub kept: Option<Laid>,
}

impl Opened {
    /// The assembly's request for the machine on the media laid, everything else at its default: every node of the board
    /// its pairing does not declare absent, and the media, which move into it (a second request has none).
    #[must_use]
    pub fn request<'a>(&mut self) -> Request<'a> {
        let mut req = Request::new(self.resolution.resolved, core::mem::take(&mut self.media), self.image);
        req.landmarks = self.landmarks.clone();
        req.absent = self.resolution.resolved.pairing.map_or(&[], |p| p.absent);
        let ready = ready_from_start(&self.resolution.resolved);
        let mut laid = core::mem::take(&mut self.beside);
        for n in media::nodes_beside(&self.resolution.resolved) {
            let (own, others) = laid.into_iter().partition(|(id, _)| *id == n.id);
            laid = others;
            if let Some(knobs) = NodeKnobs::beside(n.silicon.soc, &RunKnobs::default(), &CameraChoice::default(), ready)
            {
                req.beside.push(BesideNode {
                    id: String::from(n.id),
                    knobs,
                    media: LaidMedia {
                        media: own.into_iter().map(|(_, m)| m).collect(),
                    },
                });
            }
        }
        req
    }

    /// The check after the NOR is attached: the machine's NOR holds the PMM exactly where the laying put it (a read of
    /// the die that moves nothing). `Ok(None)` without `--pmm`, else the line the run prints.
    ///
    /// # Errors
    ///
    /// The PMM did not reach the die (exit status 4), with the laying's lines printed before it.
    pub fn pmm_on_die(&self, a: &Assembled) -> Result<Option<String>, OpenError> {
        let Some(laid) = self.kept.as_ref().filter(|l| l.pmm.is_some()) else {
            return Ok(None);
        };
        // the die held whole is read through its slice; a medium not in memory would be read whole
        let nor = a
            .surface
            .medium(&a.image_slot())
            .and_then(|(n, i)| a.machine.nodes().get(n)?.medium(i))
            .and_then(|m| m.whole().ok())
            .unwrap_or_default();
        laid.pmm_on_die(&nor).map_err(|refusal| {
            dct4::laying(Refused {
                refusal,
                printed: self.lines.clone(),
            })
        })
    }
}

/// An image platform's opener as a family registers it, a row of data ([`OPENERS`]): the platform it reads, how it
/// tells an image of it, and its steps, each its module's.
#[derive(Debug)]
pub struct Opener {
    /// The tools' image platform it opens.
    pub platform: ImagePlatform,
    /// Whether an image's bytes are of its platform.
    pub reads_as: fn(&[u8]) -> bool,
    /// `ngfxe identify`'s answer, with no machine ([`entry_only`]).
    pub entry_only: fn(&str, &Input<Vec<u8>>, bool) -> dct4::EntryOnly,
    /// Step 1: the image staged and resolved to a board.
    pub resolve: fn(&Spec<'_>, Option<&str>) -> Result<Resolution, OpenError>,
    /// Step 2: the image laid on the board resolved.
    pub lay: fn(Resolution, &Spec<'_>, dct4::Signatures<'_>) -> Result<Opened, OpenError>,
}

/// The openers families in bring-up register, each with its family's feature alone, tried before TIKU's and DCT-4's.
pub static OPENERS: &[&Opener] = &[
    #[cfg(feature = "wd2")]
    &wd2::ROW,
];

/// The row of the image platform `p`, where a family registers one.
fn opener(p: ImagePlatform) -> Option<&'static Opener> {
    OPENERS.iter().copied().find(|o| o.platform == p)
}

/// The image platform an image is opened as: its opener, chosen by reading the image ([`platform`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    /// The DCT-4 opener's ([`dct4`]): every image that is no other's, with that opener's refusals.
    Dct4,
    /// TIKU's ([`tiku`]).
    Tiku,
    /// A platform whose opener a family registers as a row ([`OPENERS`]).
    Registered(ImagePlatform),
}

impl Platform {
    /// The tools' image platform it opens (`ngfxe-fw-core`'s vocabulary).
    #[must_use]
    pub const fn image_platform(self) -> ImagePlatform {
        match self {
            Platform::Dct4 => ImagePlatform::Dct4,
            Platform::Tiku => ImagePlatform::Dct4Tiku,
            Platform::Registered(p) => p,
        }
    }

    /// Its id in the tools' vocabulary: `dct4`, `dct4-tiku`, a registered platform's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.image_platform().id()
    }

    /// The platform of an image's bytes: a registered opener's where its row reads them ([`OPENERS`], in order),
    /// TIKU's where they read as a TIKU image ([`tiku::reads_as`]), else DCT-4's. An image the frontend could not read
    /// (`None`) is the DCT-4 opener's to refuse. The only place the platform is probed.
    #[must_use]
    pub fn of(image: Option<&[u8]>) -> Platform {
        let Some(b) = image else {
            return Platform::Dct4;
        };
        match OPENERS.iter().find(|o| (o.reads_as)(b)) {
            Some(o) => Platform::Registered(o.platform),
            None if tiku::reads_as(b) => Platform::Tiku,
            None => Platform::Dct4,
        }
    }
}

/// `ngfxe identify`'s answer for the image `name` the frontend read (`image`), with no machine: its platform opener's
/// ([`dct4::entry_only`], [`tiku::entry_only`], a registered row's), chosen by reading the image ([`Platform::of`]).
#[must_use]
pub fn entry_only(name: &str, image: &Input<Vec<u8>>, quiet: bool) -> dct4::EntryOnly {
    match Platform::of(image.as_deref().ok()) {
        Platform::Tiku => tiku::entry_only(name, image, quiet),
        Platform::Registered(p) if let Some(o) = opener(p) => (o.entry_only)(name, image, quiet),
        Platform::Dct4 | Platform::Registered(_) => dct4::entry_only(name, image, quiet),
    }
}

/// The platform of the image `spec` names, read from its bytes ([`Platform::of`]).
#[must_use]
pub fn platform(spec: &Spec<'_>) -> Platform {
    match spec.image.content {
        LayContent::Bytes(b) => Platform::of(Some(b)),
        LayContent::CannotOpen | LayContent::Unread(_) => Platform::of(None),
    }
}

/// The image `spec` names resolved to a board by its platform's opener ([`dct4::resolve`], [`tiku::resolve`], a
/// registered row's): one resolution for [`Session::open`] and for the edge that resolves the board before it
/// ([`crate::dsp::at_the_edge`]).
pub(crate) fn resolve(spec: &Spec<'_>, board: Option<&str>) -> Result<Resolution, OpenError> {
    match platform(spec) {
        Platform::Tiku => tiku::resolve(spec, board),
        Platform::Registered(p) if let Some(o) = opener(p) => (o.resolve)(spec, board),
        Platform::Dct4 | Platform::Registered(_) => dct4::resolve(spec, board),
    }
}

/// The image `spec` names laid on the board `res` resolved by its platform's opener ([`dct4::lay`], [`tiku::lay`], a
/// registered row's).
fn lay(
    platform: Platform,
    res: Resolution,
    spec: &Spec<'_>,
    signatures: dct4::Signatures<'_>,
) -> Result<Opened, OpenError> {
    match platform {
        Platform::Tiku => tiku::lay(res, spec, signatures),
        Platform::Registered(p) if let Some(o) = opener(p) => (o.lay)(res, spec, signatures),
        Platform::Dct4 | Platform::Registered(_) => dct4::lay(res, spec, signatures),
    }
}

/// What the session lays and resolves: the image `src` names, with the options' permanent memory and language pack,
/// each as the frontend read it. `src` names the flag that gave the image, never its platform ([`platform`] reads the
/// image). One reading for [`Session::open`] and for the edge that resolves the board before it
/// ([`crate::dsp::at_the_edge`]).
pub(crate) fn image_spec<'a>(src: &'a ImageSource, o: &'a SessionOptions, inputs: &'a SessionInputs) -> Spec<'a> {
    let (flag, name) = match src {
        ImageSource::Firmware(p) => (ImageFlag::Firmware, p.as_str()),
        ImageSource::Flash(p) => (ImageFlag::Flash, p.as_str()),
    };
    Spec {
        flag,
        image: LayInput {
            name,
            content: content(inputs.image.as_ref()),
        },
        pmm: o.media.pmm.as_ref().map(|p| LayInput {
            name: p.as_str(),
            content: content(inputs.pmm.as_ref()),
        }),
        pmm_base: o.media.pmm_base,
        ppm: o.media.ppm.as_ref().map(|p| LayInput {
            name: p.as_str(),
            content: content(inputs.ppm.as_ref()),
        }),
        // a run lays no content image, and its window is where the image's header puts it (`DieLayout::of_image`)
        content: None,
        layout: None,
    }
}

#[cfg(test)]
mod tests {
    use super::late::{air_of, cell_of};
    use super::*;

    /// The protocol's default cell and air are the network model's own defaults.
    #[test]
    fn the_protocols_default_cell_is_the_models() {
        assert_eq!(cell_of(&CellOptions::default()), VnetCell::default());
        assert_eq!(air_of(&AirOptions::default()), AirConfig::default());
    }

    /// A registered build whose own table of accessories is read and whose board `with` accepts, and that board; the
    /// first in the catalogue's order.
    fn read_build(with: impl Fn(&Board) -> bool) -> (&'static ngfxe_desc::Build, &'static Board) {
        ngfxe_catalogue::CATALOGUE
            .builds()
            .filter_map(|(_, b)| Some((b, b.pins?.board)))
            .find(|(b, board)| b.accessory_ids.is_some() && with(board))
            .expect("a build whose table is read")
    }

    /// `--fit pop-port=…`: an identified accessory is fitted where the build's own table holds its identity, with the
    /// cover beside it; refused where the image is of no registered build, where the build's table is not read, and
    /// where it holds no such row.
    #[test]
    fn an_identified_accessory_is_fitted_only_where_the_build_knows_it() {
        use ngfxe_emu_proto::options::Fitted;
        let (b, board) = read_build(|_| true);
        let fits = fit(&[Fitted::new("pop-port", "car-kit")], board, Some(b)).expect("the car kit fits");
        assert_eq!(
            fits.accessory,
            Some(AccessoryFit {
                id: "car-kit",
                class: 2,
                ty: 1,
                version: 1
            })
        );
        assert_eq!(fits.cover, None);
        let (bc, covered) = read_build(|bd| bd.connectors.iter().any(|c| c.kind == ConnectorKind::FunctionalCover));
        let shell = covered
            .connectors
            .iter()
            .find(|c| c.kind == ConnectorKind::FunctionalCover)
            .and_then(|c| c.options.first())
            .expect("a shell")
            .id;
        let both = [Fitted::new("cover", shell), Fitted::new("pop-port", "loopset")];
        let fits = fit(&both, covered, Some(bc)).expect("the shell and the loopset fit");
        assert_eq!(
            (fits.cover, fits.accessory.map(|a| a.id)),
            (Some(shell), Some("loopset"))
        );
        let car = [Fitted::new("pop-port", "car-kit")];
        let why = fit(&car, board, None).expect_err("not a known build");
        assert!(why.contains("is not a known build"), "{why}");
        let unread = ngfxe_desc::Build {
            accessory_ids: None,
            ..*b
        };
        let why = fit(&car, board, Some(&unread)).expect_err("its table not read");
        assert!(
            why.contains(&format!(
                "the table of accessories {} identifies is not decoded",
                b.title
            )),
            "{why}"
        );
        static HEADSETS: ngfxe_desc::AccessoryTable = ngfxe_desc::AccessoryTable {
            ids: &[ngfxe_desc::AccessoryIdentity {
                class: 1,
                ty: 1,
                version: 1,
            }],
            ev: ngfxe_desc::Ev::s("a test's table"),
        };
        let headsets = ngfxe_desc::Build {
            accessory_ids: Some(&HEADSETS),
            ..*b
        };
        let why = fit(&car, board, Some(&headsets)).expect_err("no such row");
        assert_eq!(
            why,
            format!(
                "--fit pop-port=car-kit: {} does not identify a car kit (2.1 version 1): its own table of accessories \
                 has no such row",
                b.title
            )
        );
    }
}
