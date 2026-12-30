// SPDX-License-Identifier: MPL-2.0

//! A machine from a resolved board, the media laid for it and the knobs, in this order:
//!
//! 1. The identities: the machine config hash over `board+silicon+companion`, the firmware hash over the image's code
//!    span ([`LaidImage`]), the options hash over [`options_text`] (a session replaces it with its own identity), and,
//!    when a snapshot is in play, the die hash over the image's medium as laid.
//! 2. The node, built by its line's node crate (`crate::build`): its models configured, its boot state read off the
//!    media, the panic interception bound to the landmarks, the DR4T trace opened (`--trace`).
//! 3. The flash check at reset over the code span (`ngfxe_emu_instruments::flash_check::check`).
//! 4. The board's surface, read off the built node, and the machine.
//!
//! A node with more than one medium (the 6230's NOR and NAND) makes a D4SN version-4 machine: the header's die stays the
//! image's medium, and each medium is an identity row (`media_rows`). A node with one medium makes version 3 or 2. A
//! board of several nodes (the feature `joined`) makes version 4, its rows every node's media.
//!
//! The image's opener (`ngfxe-emu-session::open::<platform>`) stages and identifies the image, resolves the board, lays
//! the media and resolves the landmarks; this crate reads no image. The lines a run prints come back as data
//! ([`Assembled::entry_line`], [`Assembled::nor_line`], [`Assembled::landmarks_line`], [`Assembled::flash_check`]).
//!
//! [`assemble()`](fn@assemble), [`Request`] and [`Assembled`] need `node-upp`; the rest is in every build.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, ResolvedNode};
use ngfxe_emu_core::build::{Accel, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_machine::{BuildError, InputEvent, Machine, MachineConfig};
use ngfxe_emu_state::d4sn::D4snVersion;

use crate::any::AnyNode;
use crate::surface::{BoardSurface, Declared, TwoAnswers};
use crate::world::WorldOptions;

// For the `node-upp` items.
#[cfg(feature = "node-upp")]
use {
    crate::build::NodeKnobs,
    crate::facts::MachineFacts,
    alloc::boxed::Box,
    ngfxe_catalogue::Resolved,
    ngfxe_desc::KeyFunction,
    ngfxe_digest::fnv::fnv1a64_of,
    ngfxe_emu_core::build::{LaidMedia, TraceIds},
    ngfxe_emu_core::surface::Input,
    ngfxe_emu_core::{NodeId, SectionDecl},
    ngfxe_emu_instruments::flash_check::FlashCheck,
    ngfxe_emu_instruments::landmarks::LandmarkSource,
    ngfxe_emu_machine::{Cadences, InputFrom},
    ngfxe_emu_state::d4sn::SnapId,
    ngfxe_node_upp::board::Missing,
};

/// The options as typed, for the options hash of a machine built without a session (a test, the bench). A session's
/// own identity replaces that hash.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Spellings {
    /// `--lcd` as given, or the board's first panel.
    pub lcd: Option<String>,
    /// `--sim` (`mini` by default).
    pub sim: String,
    /// `--camera` (`pattern` when not given).
    pub camera: String,
    /// `--battery` (`-` when not given).
    pub battery: String,
    /// `--adc` (`-` when not given).
    pub adc: String,
    /// `--fit`: each `CONNECTOR=ACCESSORY` in the order given, joined by commas; empty when nothing is fitted.
    pub fit: String,
}

impl Default for Spellings {
    fn default() -> Self {
        Spellings {
            lcd: None,
            sim: String::from("mini"),
            camera: String::from("pattern"),
            battery: String::from("-"),
            adc: String::from("-"),
            fit: String::new(),
        }
    }
}

/// The laid image's firmware identity and code span, as plain values.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct LaidImage {
    /// FNV-1a-64 over the code span (the DCT-4 MCU span).
    pub firmware: u64,
    /// The code span on the step node's bus (base, length in bytes); the flash check hashes it at reset.
    pub code: (u32, u32),
}

/// What to build: a resolved board, its laid media, the knobs and the run's machine options.
#[cfg(feature = "node-upp")]
#[derive(Clone, Debug)]
pub struct Request<'a> {
    /// The resolved board.
    pub resolved: Resolved,
    /// The media laid for its node, by slot.
    pub media: LaidMedia,
    /// The laid image's identity and code span.
    pub image: LaidImage,
    /// The landmarks resolved over the code span, for the panic interception; `NotGiven` (no interception) by default.
    pub landmarks: LandmarkSource,
    /// The node crate's options.
    pub knobs: NodeKnobs,
    /// The cell (or none) and the host's script, built into the network the radio camps on
    /// ([`crate::world::upp_network`]).
    pub world: WorldOptions,
    /// The host's thread executors. Never state: the machine is the same without them.
    pub accel: Accel,
    /// The raw spellings for the options hash.
    pub spellings: Spellings,
    /// `--power-hold` in steps (`None`: as long as the board's key set says, [`start_hold`]; `Some(0)`: not held).
    pub power_hold: Option<u64>,
    /// The runner's cadences.
    pub cadences: Cadences,
    /// Compute the die hash (for `--snapshot-in`, `--snapshot-out`, `--rewind`); else it is 0.
    pub die_hash: bool,
    /// `--trace`: a DR4T trace from power-on carrying the machine's two identities, opened after the NOR's probe write
    /// and before the flash check; the host reads it through the node's tracer.
    pub trace: bool,
    /// `--expect-flash-sha256`: the code span's expected digest at reset (empty: none).
    pub expect_flash_sha256: Option<&'a str>,
    /// The caller's own sections (the optional `scenario`), registered after `runner` and before `cpu`.
    pub extras: Vec<SectionDecl>,
    /// The ids of the board's nodes the machine runs without, each declared absent: it holds its place, sends nothing
    /// and drops what reaches it. Only a build with the feature `joined` takes any, and never the step node.
    pub absent: &'a [&'a str],
    /// What the board's other nodes are built from, each node this machine runs beside its step node once.
    pub beside: Vec<BesideNode>,
}

/// A node beside the step node, as a request lays it.
#[cfg(feature = "node-upp")]
#[derive(Clone, Debug)]
pub struct BesideNode {
    /// Its id on the board.
    pub id: String,
    /// Its node crate's options.
    pub knobs: NodeKnobs,
    /// Its media, by slot.
    pub media: LaidMedia,
}

#[cfg(feature = "node-upp")]
impl<'a> Request<'a> {
    /// A request with defaults for the rest: no landmarks, the power key held one second, no die hash, no trace, no
    /// flash digest.
    #[must_use]
    pub fn new(resolved: Resolved, media: LaidMedia, image: LaidImage) -> Request<'a> {
        Request {
            resolved,
            media,
            image,
            landmarks: LandmarkSource::NotGiven { firmware_set: None },
            knobs: NodeKnobs::of_line(resolved.node.silicon.soc, ngfxe_node_upp::config::UppOptions::default()),
            world: WorldOptions::default(),
            accel: Accel::default(),
            spellings: Spellings::default(),
            power_hold: None,
            cadences: Cadences::default(),
            die_hash: false,
            trace: false,
            expect_flash_sha256: None,
            extras: Vec::new(),
            absent: &[],
            beside: Vec::new(),
        }
    }
}

/// Why a machine was not built (`Display` without the `ngfxe: ` prefix). Image refusals come from the opener.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AssemblyError {
    /// The catalogue refused a blank machine's board.
    Resolve {
        /// The board id as given.
        name: String,
        /// The catalogue's refusal.
        refusal: ngfxe_catalogue::Refusal,
    },
    /// A board fact the machine needs is unknown.
    #[cfg(feature = "node-upp")]
    Facts(Missing),
    /// The node's builder refused.
    Node(NodeRefusal),
    /// This build has no node crate for the die's SoC line.
    NoNodeCrate {
        /// The silicon id.
        silicon: &'static str,
        /// The line's name.
        line: &'static str,
    },
    /// The machine refused its sections.
    Machine(BuildError),
    /// The board's nodes, or the links between them, make no machine of this build.
    Nodes {
        /// The board id.
        board: &'static str,
        /// Why.
        why: String,
    },
    /// Two of the board's nodes declare the same surface part.
    Surface(TwoAnswers),
}

impl core::fmt::Display for AssemblyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            AssemblyError::Resolve { name, refusal } => write!(f, "{name}: {}", refusal.why),
            #[cfg(feature = "node-upp")]
            AssemblyError::Facts(m) => write!(f, "{m}"),
            AssemblyError::Node(e) => write!(f, "{e}"),
            AssemblyError::NoNodeCrate { silicon, line } => f.write_str(&crate::build::no_node_crate(silicon, line)),
            AssemblyError::Machine(e) => write!(f, "{e}"),
            AssemblyError::Nodes { board, why } => write!(f, "board {board}: {why}"),
            AssemblyError::Surface(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for AssemblyError {}

/// A built machine, with the facts for its header lines and identities.
#[cfg(feature = "node-upp")]
pub struct Assembled {
    /// The machine.
    pub machine: Machine<AnyNode>,
    /// The board's surface. Boxed for the stack-size lint.
    pub surface: Box<BoardSurface>,
    /// The four identities (the D4SN header; the DR4T header carries two).
    pub id: SnapId,
    /// What the catalogue resolved.
    pub resolved: Resolved,
    /// The board facts the node was built from.
    pub facts: MachineFacts,
    /// The flash check at reset; a run exits with status 6 when [`FlashCheck::fails_run`].
    pub flash_check: FlashCheck,
    /// Where the landmarks came from.
    pub landmarks: LandmarkSource,
    /// The step node's entry address, by its die's boot contract.
    pub entry: u32,
    /// The word the entry was decoded from.
    pub entry_word: u32,
    /// The power key's release step, when held.
    pub power_hold: u64,
    /// The two landmarks the node bound, by name, with their addresses (0: unbound): the panic interception's
    /// (`assert_fail`, `hw_reset_generate`), or the ISA tap's on a WD2 node.
    pub bound: [(&'static str, u32); 2],
}

#[cfg(feature = "node-upp")]
impl Assembled {
    /// The machine's behaviour number, carried by its version-3 snapshots and replay logs and written beside a kept
    /// phone: its board's ([`crate::board_behaviour`]), by which the same phone is judged where only its board is
    /// known. Where a node declared absent is of a line without a node crate, the step node's ([`crate::behaviour`]).
    ///
    /// # Panics
    /// Never: the node crate that built the machine is linked.
    #[must_use]
    pub fn behaviour(&self) -> u32 {
        crate::board_behaviour(self.resolved.board)
            .or_else(|| crate::behaviour(self.resolved.node.silicon.soc))
            .expect("the node crate that built the machine is linked")
    }

    /// Whether a snapshot taken under the behaviour number `saved` goes on on this machine: under its own number, or an
    /// earlier one its board's phones go on from ([`crate::board_goes_on`]).
    #[must_use]
    pub fn goes_on(&self, saved: u32) -> bool {
        saved == self.behaviour() || crate::board_goes_on(self.resolved.board, saved)
    }

    /// The id the UPP node's die answers (`ngfxe_node_upp::UppNode::die_id`); `None` on a machine without one.
    #[must_use]
    pub fn die_id(&self) -> Option<u16> {
        self.machine
            .nodes()
            .iter()
            .find_map(AnyNode::upp)
            .map(ngfxe_node_upp::UppNode::die_id)
    }

    /// The UPP node's die answers `id` for the rest of the session (`ngfxe_node_upp::UppNode::answer_die_id`): a
    /// snapshot saved before the UPP8M v3 pair's correction restores with the id it was saved with
    /// (`ngfxe_catalogue::corrections`). False on a machine without a UPP node.
    pub fn answer_die_id(&mut self, id: u16) -> bool {
        let node = self.machine.nodes_mut().iter_mut().find_map(AnyNode::upp_mut);
        node.map(|n| n.answer_die_id(id)).is_some()
    }

    /// The board's name for the slot the image was laid in (`upp.nor`).
    #[must_use]
    pub fn image_slot(&self) -> String {
        self.surface.qualify(0, ngfxe_node_upp::surface::NOR)
    }

    /// The `landmarks` header line: what resolved and the two addresses the node bound, by name.
    #[must_use]
    pub fn landmarks_line(&self) -> String {
        self.landmarks.line_bound(&self.bound)
    }
}

/// Builds the machine.
///
/// # Errors
///
/// [`AssemblyError`].
#[cfg(feature = "node-upp")]
pub fn assemble(mut req: Request<'_>) -> Result<Assembled, AssemblyError> {
    let mut knobs = req.knobs.clone();
    knobs.set_landmarks(req.landmarks.landmarks().cloned());
    // --- the identities (the options hash needs the node's facts) ------------------------------------
    let die = if req.die_hash {
        // the die hash covers the image's medium, laid first; the other media are the version-4 rows
        req.media
            .media
            .first()
            .map_or(ngfxe_digest::fnv::FNV1A64_OFFSET, |m| fnv1a64_of(&m.bytes))
    } else {
        0
    };
    let mut id = SnapId {
        machine_config: req.resolved.machine_config_hash(),
        firmware: req.image.firmware,
        options: 0,
        die,
    };
    // --- the node: the media move into it ---------------------------------------------------------------------------
    let media = core::mem::take(&mut req.media);
    let laid = core::mem::take(&mut req.beside);
    let (built, beside, surface) = nodes_on_board(&req, &id, &knobs, (media, laid))?;
    let crate::build::Built {
        node,
        time,
        flash_check,
        bound,
        boot,
        facts,
    } = *built;
    let power_hold = req
        .power_hold
        .unwrap_or_else(|| start_hold(req.resolved.board, facts.machine_hz));
    id.options = request_text(&req, &facts).map_or(0, |t| fnv1a64_of(&options_text(&t)));
    // D4SN v4 for more than one medium or node (rows taken before the nodes move); v3 without the stand-in; else v2
    let rows = rows_of(&surface, (req.resolved.node, &node), &beside, req.die_hash);
    let snapshot = if rows.is_some() {
        D4snVersion::V4
    } else if knobs.v3() {
        D4snVersion::V3
    } else {
        D4snVersion::V2
    };
    let release = power_release(req.resolved.board, &surface, power_hold);
    let cfg = MachineConfig {
        cadences: req.cadences,
        extras: req.extras.clone(),
        snapshot,
        ..MachineConfig::stepped(time)
    };
    let mut machine = machine(req.resolved.board, (node, beside), &surface, cfg, &release)?;
    if let Some(rows) = rows {
        machine.set_media_rows(rows);
    }
    Ok(Assembled {
        machine,
        surface,
        id,
        resolved: req.resolved,
        facts: *facts,
        flash_check,
        landmarks: req.landmarks,
        entry: boot.entry,
        entry_word: boot.word,
        power_hold,
        bound,
    })
}

/// The identity rows of a machine that saves D4SN version 4 ([`media_rows`]), node by node: one whose step node has
/// more than one medium, or with nodes `beside` it. `None` for any other.
fn rows_of(
    surface: &BoardSurface,
    step: (&'static ngfxe_desc::Node, &AnyNode),
    beside: &[(&'static ngfxe_desc::Node, AnyNode)],
    digest: bool,
) -> Option<Vec<ngfxe_emu_machine::MediumRow>> {
    if beside.is_empty() && step.1.media() <= 1 {
        return None;
    }
    let nodes = core::iter::once(step).chain(beside.iter().map(|(d, n)| (*d, n)));
    Some(
        nodes
            .enumerate()
            .flat_map(|(i, (desc, node))| media_rows(surface, (i, node), desc, digest))
            .collect(),
    )
}

/// Node `i`'s identity rows: per medium in order, its slot as the board names it (`tiku.nand`), its source, its length,
/// and with `digest` the FNV-1a-64 of its bytes at the start (`docs/formats/hash-folds.md#fnv-1a-64-over-bytes`), else 0. A
/// medium that has beside its bytes those the phone was made with is known by them (`MediaView::made`): the phone's
/// snapshots hold what differs from them, and load after any of its starts.
fn media_rows(
    surface: &BoardSurface,
    (i, node): (usize, &AnyNode),
    desc: &'static ngfxe_desc::Node,
    digest: bool,
) -> Vec<ngfxe_emu_machine::MediumRow> {
    use ngfxe_desc::MediaSource;
    use ngfxe_emu_machine::{MediumRow, MediumSource};
    (0..node.media())
        .filter_map(|k| node.medium(k))
        .map(|m| {
            let source = match ngfxe_desc::media::of(desc).find(|d| d.name == m.name).map(|d| d.source) {
                Some(MediaSource::Handset) => MediumSource::Handset,
                Some(MediaSource::User) => MediumSource::User,
                // the memory card is no part of the board's
                None if m.name == ngfxe_desc::media::slot::MMC => MediumSource::Handset,
                Some(MediaSource::Build(_) | MediaSource::Laid) | None => MediumSource::Laid,
            };
            let digest = if !digest {
                0
            } else if let Some(made) = m.made() {
                made
            } else {
                let mut h = ngfxe_digest::fnv::FNV1A64_OFFSET;
                // a medium that cannot be read whole hashes what was read, so the row matches no machine's
                let _ = m.pages(1 << 16, |_, p| h = ngfxe_digest::fnv::fnv1a64(h, p));
                h
            };
            MediumRow {
                slot: surface.qualify(i, m.name),
                source,
                len: m.len(),
                digest,
            }
        })
        .collect()
}

/// The nodes beside a board's step node, each with its descriptor.
type Beside = Vec<(&'static ngfxe_desc::Node, AnyNode)>;

/// The board's surface, read off its built nodes, the step node first.
fn surface_of(
    board: &'static Board,
    step: (&'static ngfxe_desc::Node, &AnyNode),
    beside: &Beside,
) -> Result<BoardSurface, AssemblyError> {
    let mut built = alloc::vec![(step.0, Declared::of(step.1))];
    built.extend(beside.iter().map(|(d, n)| (*d, Declared::of(n))));
    BoardSurface::of(board, &built).map_err(AssemblyError::Surface)
}

/// Builds the step node (trace opened, flash check at reset) and those beside it, and reads the board's surface off
/// them. Kept apart so that [`assemble()`](fn@assemble)'s frame stays under the stack-size lint's 16 KiB.
#[cfg(feature = "node-upp")]
#[inline(never)]
fn nodes_on_board(
    req: &Request<'_>,
    id: &SnapId,
    knobs: &NodeKnobs,
    (media, laid): (LaidMedia, Vec<BesideNode>),
) -> Result<(Box<crate::build::Built>, Beside, Box<BoardSurface>), AssemblyError> {
    let laid = laid.into_iter().map(|b| (b.id, (b.knobs, b.media))).collect();
    let beside = crate::joined::beside(req.resolved.board, req.resolved.node, req.absent, laid, &req.accel)?;
    let options = NodeBuildOptions {
        // held unless `--power-hold 0`
        power_key_held: req.power_hold != Some(0),
        trace: req.trace.then_some(TraceIds {
            firmware: id.firmware,
            machine_config: id.machine_config,
        }),
    };
    let rn = ResolvedNode {
        board: req.resolved.board,
        node: req.resolved.node,
    };
    let (base, len) = req.image.code;
    let built = crate::build::node(
        &rn,
        &options,
        knobs,
        &req.world,
        media,
        &req.accel,
        (base, len, req.expect_flash_sha256),
    )?;
    let surface = surface_of(req.resolved.board, (req.resolved.node, &built.node), &beside).map(Box::new)?;
    Ok((built, beside, surface))
}

/// A registered board's machine on blank media, nothing stepped (`boards_assemble`, the idea of MAME's `-validate`).
/// The node gets its crate's default knobs and all-`0xFF` media; its CPU starts where its die's boot contract enters (on
/// a blank NOR, the reset branch's address). A node its phone's pairing declares absent holds its place.
///
/// # Errors
///
/// [`AssemblyError`]: the catalogue refused the board, no node crate builds its line, a fact is unknown, or the node (a
/// model key with no model, a refused SoC block, an unknown part) or the surface refused.
pub fn blank_machine(board: &str) -> Result<(Machine<AnyNode>, BoardSurface), AssemblyError> {
    let r = ngfxe_catalogue::CATALOGUE
        .resolve_board(board)
        .map_err(|refusal| AssemblyError::Resolve {
            name: String::from(board),
            refusal,
        })?;
    let absent = r.pairing.map_or(&[][..], |p| p.absent);
    let rn = ResolvedNode {
        board: r.board,
        node: r.node,
    };
    let laid = crate::joined::blank(r.board, r.node, absent)?;
    let beside = crate::joined::beside(r.board, r.node, absent, laid, &Accel::default())?;
    let (knobs, media, flash_base) = crate::build::blank(&rn)?;
    let built = crate::build::node(
        &rn,
        &NodeBuildOptions::default(),
        &knobs,
        &WorldOptions::default(),
        media,
        &Accel::default(),
        (flash_base, 0, None),
    )?;
    let surface = surface_of(r.board, (r.node, &built.node), &beside)?;
    let crate::build::Built { node, time, .. } = *built;
    // version 4 for more than one medium or node; no digests (a blank machine takes no snapshot)
    let rows = rows_of(&surface, (r.node, &node), &beside, false);
    let snapshot = if rows.is_some() {
        D4snVersion::V4
    } else {
        D4snVersion::V2
    };
    let cfg = MachineConfig {
        snapshot,
        ..MachineConfig::stepped(time)
    };
    let mut machine = machine(r.board, (node, beside), &surface, cfg, &[])?;
    if let Some(rows) = rows {
        machine.set_media_rows(rows);
    }
    Ok((machine, surface))
}

/// How long a person holds the power key to switch `board`'s phone on ([`ngfxe_desc::Keypad::start_hold_ms`]), in steps
/// of `machine_hz`: a second where the board doesn't say.
#[must_use]
pub fn start_hold(board: &Board, machine_hz: u64) -> u64 {
    let ms = board.keys.start_hold_ms.value().unwrap_or(1_000);
    machine_hz.saturating_mul(u64::from(ms)) / 1_000
}

/// The power key's release at step `power_hold` (0: not held), on each node the board's [`KeyFunction::Power`] key is
/// wired to. None for a board without that key.
#[cfg(feature = "node-upp")]
fn power_release(board: &Board, surface: &BoardSurface, power_hold: u64) -> Vec<InputEvent> {
    if power_hold == 0 {
        return Vec::new();
    }
    let Some((id, key)) = board.keys.with(KeyFunction::Power) else {
        return Vec::new();
    };
    let Ok(id) = u16::try_from(id) else {
        return Vec::new();
    };
    key.nodes_among(surface.nodes())
        .filter_map(|n| u8::try_from(n).ok())
        .map(|n| InputEvent {
            at: power_hold,
            node: NodeId(n),
            input: Input::Key { id, down: false },
            wake: None,
            from: InputFrom::Script,
        })
        .collect()
}

/// `board`'s machine stepping `node`, with the nodes `beside` it, configured by `cfg`, with `release` queued.
fn machine(
    board: &'static Board,
    (node, beside): (AnyNode, Beside),
    surface: &BoardSurface,
    cfg: MachineConfig,
    release: &[InputEvent],
) -> Result<Machine<AnyNode>, AssemblyError> {
    let beside: Vec<AnyNode> = beside.into_iter().map(|(_, n)| n).collect();
    // the screenshot cadence follows the machine's first display
    let first = core::iter::once(&node).chain(&beside).find_map(|n| n.display(0));
    let shot_gen = first.map_or(0, |d| d.generation());
    #[cfg(any(feature = "node-tiku", feature = "node-wd2"))]
    let cfg = MachineConfig {
        layout: crate::any::layout(&node),
        ..cfg
    };
    let mut machine = crate::joined::machine_of(board, (node, beside), surface.nodes(), cfg)?;
    machine.set_shot_gen(shot_gen);
    for e in release {
        machine.push_input(*e);
    }
    Ok(machine)
}

/// The board's key set, if it has keys ([`ngfxe_catalogue::face::keypad`]).
#[must_use]
pub fn keypad_of(board: &Board) -> Option<&'static ngfxe_desc::Keypad> {
    ngfxe_catalogue::face::keypad(board)
}

/// The options text's values, in its order. `fit` prints only when an accessory is fitted, so a phone with nothing
/// fitted keeps its identity.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct OptionsText<'a> {
    /// `lcd=`: `--lcd` as given, else the board's first panel, else `none`.
    pub lcd: &'a str,
    /// `sim=`: `--sim` as given (`mini` when not).
    pub sim: &'a str,
    /// `camera=`: `--camera` as given (`pattern` when not).
    pub camera: &'a str,
    /// `battery=`: `--battery` as given (`-` when not).
    pub battery: &'a str,
    /// `net=`: a cell is on the air (`--net off`: none).
    pub net: bool,
    /// `nor-instant=`: `--nor-instant`.
    pub nor_instant: bool,
    /// `irq=`: interrupts are delivered.
    pub irq_deliver: bool,
    /// `wdt=`: the strict watchdog.
    pub wdt_strict: bool,
    /// `brom=`: `--bootrom-legacy`.
    pub brom_legacy: bool,
    /// `osmo=`: the OSMO sink is mapped.
    pub osmo: bool,
    /// `adc=`: `--adc` as given (`-` when not).
    pub adc: &'a str,
    /// `poll-k=`: the poll detector's threshold.
    pub poll_k: u32,
    /// `flash-id=`: the NOR's JEDEC triple or `--flash-id` as typed; 32 bits each, printed `%04X` (the NOR answers the
    /// low 16).
    pub flash_id: [u32; 3],
    /// `;fit=`, last and only when not empty: [`Spellings::fit`].
    pub fit: &'a str,
}

/// The options text's length cap: a 1,024-byte buffer less its terminator.
pub const OPTIONS_TEXT_MAX: usize = 1023;

/// The options text, cut at [`OPTIONS_TEXT_MAX`] bytes; its FNV-1a-64 is the options identity (the D4SN header's
/// `+24`).
#[must_use]
pub fn options_text(t: &OptionsText<'_>) -> Vec<u8> {
    let text = format!(
        "lcd={};sim={};camera={};battery={};net={};nor-instant={};irq={};wdt={};brom={};osmo={};adc={};poll-k={};\
         flash-id={:04X}:{:04X}:{:04X}",
        t.lcd,
        t.sim,
        t.camera,
        t.battery,
        i32::from(t.net),
        i32::from(t.nor_instant),
        i32::from(t.irq_deliver),
        i32::from(t.wdt_strict),
        i32::from(t.brom_legacy),
        i32::from(t.osmo),
        t.adc,
        t.poll_k,
        t.flash_id[0],
        t.flash_id[1],
        t.flash_id[2],
    );
    let text = if t.fit.is_empty() {
        text
    } else {
        format!("{text};fit={}", t.fit)
    };
    let mut bytes = text.into_bytes();
    bytes.truncate(OPTIONS_TEXT_MAX);
    bytes
}

/// The options text of a request on its board. `None` for a TIKU machine, whose hash stays 0: only a session, with its
/// own identity, builds one.
#[cfg(feature = "node-upp")]
fn request_text<'a>(req: &'a Request<'_>, bf: &MachineFacts) -> Option<OptionsText<'a>> {
    let o = req.knobs.upp()?;
    let jedec = o.flash_id.unwrap_or(bf.nor_jedec);
    let sp = &req.spellings;
    Some(OptionsText {
        lcd: sp.lcd.as_deref().or(bf.panels.first().copied()).unwrap_or("none"),
        sim: &sp.sim,
        camera: &sp.camera,
        battery: &sp.battery,
        net: req.world.cell.is_some(),
        nor_instant: o.nor_instant,
        irq_deliver: o.irq_deliver,
        wdt_strict: o.run.wdt_strict,
        brom_legacy: o.bootrom_legacy,
        osmo: o.osmo,
        adc: &sp.adc,
        poll_k: o.run.poll_k,
        flash_id: [u32::from(jedec.mfr), u32::from(jedec.dev), u32::from(jedec.ext)],
        fit: &sp.fit,
    })
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::String;

    use super::{OPTIONS_TEXT_MAX, OptionsText, options_text};

    /// The default options on a board with panel `lds172` and NOR `EC:22F0:E4`.
    const DEFAULT: OptionsText<'static> = OptionsText {
        lcd: "lds172",
        sim: "mini",
        camera: "pattern",
        battery: "-",
        net: true,
        nor_instant: false,
        irq_deliver: true,
        wdt_strict: true,
        brom_legacy: false,
        osmo: true,
        adc: "-",
        poll_k: 1000,
        flash_id: [0xEC, 0x22F0, 0xE4],
        fit: "",
    };

    /// The text's values in order; `brom=` is the legacy stubs' switch; a triple prints as typed, past 16 bits too.
    #[test]
    fn the_options_text_is_the_recorded_one() {
        let text = |t: &OptionsText<'_>| String::from_utf8(options_text(t)).unwrap();
        assert_eq!(
            text(&DEFAULT),
            "lcd=lds172;sim=mini;camera=pattern;battery=-;net=1;nor-instant=0;irq=1;wdt=1;brom=0;osmo=1;adc=-;\
             poll-k=1000;flash-id=00EC:22F0:00E4"
        );
        let other = OptionsText {
            lcd: "none",
            sim: "pin:1234",
            camera: "scene.ppm",
            battery: "50.0",
            net: false,
            nor_instant: true,
            irq_deliver: false,
            wdt_strict: false,
            brom_legacy: true,
            osmo: false,
            adc: "1=512",
            poll_k: 7,
            flash_id: [0x1_0001, 0x89, 0],
            fit: "",
        };
        assert_eq!(
            text(&other),
            "lcd=none;sim=pin:1234;camera=scene.ppm;battery=50.0;net=0;nor-instant=1;irq=0;wdt=0;brom=1;osmo=0;\
             adc=1=512;poll-k=7;flash-id=10001:0089:0000"
        );
        // `--fit` last, only when something is fitted
        let fitted = OptionsText {
            fit: "cover=fun-shell",
            ..DEFAULT
        };
        assert_eq!(text(&fitted), format!("{};fit=cover=fun-shell", text(&DEFAULT)));
        assert!(!text(&DEFAULT).contains("fit="));
    }

    /// A long text is cut at `OPTIONS_TEXT_MAX` bytes.
    #[test]
    fn a_long_options_text_is_cut() {
        let adc = "1=1,".repeat(400);
        let long = OptionsText { adc: &adc, ..DEFAULT };
        let bytes = options_text(&long);
        assert_eq!(bytes.len(), OPTIONS_TEXT_MAX);
        assert!(bytes.starts_with(b"lcd=lds172;sim=mini;"));
    }

    /// A medium is known in a snapshot's rows by every byte it held as the run started, on every board, and only a
    /// DiskOnChip by the chip its phone was made with.
    #[cfg(feature = "node-upp")]
    #[test]
    fn a_medium_is_known_by_its_bytes_and_a_diskonchip_by_the_chip_as_made() {
        use ngfxe_desc::{SocKind, media::slot};
        use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
        use ngfxe_emu_core::surface::PhoneIo as _;

        let mut seen = 0;
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let (m, s) = super::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
            for (i, n) in m.nodes().iter().enumerate() {
                let desc = b.nodes.iter().find(|d| d.id == s.nodes()[i]).expect("its node");
                let rows = super::media_rows(&s, (i, n), desc, true);
                assert_eq!(rows.len(), n.media(), "board {}", b.id);
                for (k, row) in rows.iter().enumerate() {
                    let medium = n.medium(k).expect("its medium");
                    assert_eq!(row.len, medium.len(), "board {}: {}", b.id, row.slot);
                    let mut bytes = FNV1A64_OFFSET;
                    medium
                        .pages(1 << 16, |_, p| bytes = fnv1a64(bytes, p))
                        .unwrap_or_else(|e| panic!("board {}: {e}", b.id));
                    let chip = desc.silicon.soc == SocKind::Omap1 && medium.name == slot::NAND;
                    let blocks = u32::try_from(medium.len() / ngfxe_card::disk::BLOCK as u64).expect("its blocks");
                    let want = if chip {
                        ngfxe_card::disk::Disk::erased(blocks)
                            .expect("a chip of its size")
                            .made()
                    } else {
                        bytes
                    };
                    assert_eq!(row.digest, want, "board {}: {}", b.id, row.slot);
                    seen += 1;
                }
            }
        }
        assert!(seen >= 4, "the media of the catalogue's reference boards: {seen}");
    }

    /// Without its node crate, each registered board is refused at `blank_machine` with its die and line named.
    /// `cargo xtask check-features` runs it (`--no-default-features --features ngfxe-catalogue/upp`).
    #[cfg(not(feature = "node-upp"))]
    #[test]
    fn without_its_node_crate_every_registered_board_is_refused_in_words() {
        use super::{AssemblyError, blank_machine};
        let mut n = 0;
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let die = b.step_node.silicon.id;
            let Err(e) = blank_machine(b.id) else {
                panic!("{}: built with no node crate", b.id)
            };
            assert!(
                matches!(e, AssemblyError::NoNodeCrate { silicon, .. } if silicon == die),
                "{}: {e}",
                b.id
            );
            assert!(
                alloc::format!("{e}").ends_with("line, which no node crate of this build builds"),
                "{}: {e}",
                b.id
            );
            n += 1;
        }
        assert!(
            n > 0 || ngfxe_catalogue::CATALOGUE.families.is_empty(),
            "every enabled family's boards"
        );
    }
}
