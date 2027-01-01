// SPDX-License-Identifier: MPL-2.0

//! The dispatch on the SoC line: one exhaustive `match` on `SocKind` sends a resolved node to its line's node crate. A
//! line this build has no node crate for is refused ([`AssemblyError::NoNodeCrate`]). Every crate's builder has one
//! signature:
//!
//! `build(&ResolvedNode, &NodeBuildOptions, &<its knobs>, [<its world's ports>,] LaidMedia, &Accel)`
//!
//! The world's ports: each node takes the network its radio camps on ([`crate::world::upp_network`],
//! `tiku_network` with the feature `node-tiku`). Each arm also runs the flash check at reset through the node's space.
//!
//! Each arm needs its node crate's feature (`node-<slug>`). Without it the line is refused, so a family's boards fail
//! at `boards_assemble` rather than at compile time ([`node_crate_builds`]). The WD2 node crate (`node-wd2`) builds the
//! MCU side's machine as far as the boot code's MMU start, where its node stops the run in words; it takes no network.

use alloc::boxed::Box;
use alloc::format;

use ngfxe_desc::{Board, ResolvedNode, SocKind};
use ngfxe_emu_core::TimeBase;
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions};
#[cfg(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2"))]
use ngfxe_emu_instruments::flash_check;
use ngfxe_emu_instruments::flash_check::FlashCheck;
#[cfg(feature = "node-upp")]
use ngfxe_emu_instruments::landmarks::Landmarks;
#[cfg(feature = "node-omap1")]
use ngfxe_node_omap1::{Omap1Builder, Omap1Options};
#[cfg(feature = "node-tiku")]
use ngfxe_node_tiku::{TikuBuilder, TikuOptions};
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::UppBuilder;
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::config::{DspSetup, UppOptions};
#[cfg(feature = "node-wd2")]
use ngfxe_node_wd2::Wd2Builder;
#[cfg(feature = "node-wd2")]
use ngfxe_node_wd2::Wd2Options;

use crate::any::AnyNode;
use crate::assemble::AssemblyError;
use crate::facts::MachineFacts;
use crate::world::WorldOptions;

/// Each node crate's knobs, one variant per crate; the dispatch hands them to that crate's builder.
#[derive(Clone, Debug)]
// On 32-bit targets (wasm32) the two arms are close enough in size that the lint stays quiet, so the expectation
// stands only where pointers are 64 bits wide.
#[cfg_attr(
    any(
        all(feature = "node-upp", feature = "node-tiku", target_pointer_width = "64"),
        all(feature = "node-upp", feature = "node-wd2", target_pointer_width = "64"),
        all(feature = "node-omap1", target_pointer_width = "64")
    ),
    expect(
        clippy::large_enum_variant,
        reason = "one request's knobs, moved once: the UPP's arm stays the value every caller already builds"
    )
)]
pub enum NodeKnobs {
    /// The UPP node's options (`node-upp`).
    #[cfg(feature = "node-upp")]
    Upp(UppOptions),
    /// The TIKU node's options (`node-tiku`).
    #[cfg(feature = "node-tiku")]
    Tiku(TikuOptions),
    /// The WD2 node's options (`node-wd2`).
    #[cfg(feature = "node-wd2")]
    Wd2(Wd2Options),
    /// The OMAP1 node's options (`node-omap1`).
    #[cfg(feature = "node-omap1")]
    Omap1(Omap1Options),
    /// A build with no node crate holds no knobs (uninhabited).
    #[cfg(not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")))]
    None(core::convert::Infallible),
}

#[cfg(feature = "node-upp")]
impl Default for NodeKnobs {
    /// The UPP node's options at their defaults.
    fn default() -> Self {
        NodeKnobs::Upp(UppOptions::default())
    }
}

#[cfg(feature = "node-upp")]
impl From<UppOptions> for NodeKnobs {
    fn from(o: UppOptions) -> Self {
        NodeKnobs::Upp(o)
    }
}

/// What the camera of a node of another line than the UPP's sees by the run's choice; `None`: no module.
#[cfg(all(
    feature = "node-upp",
    any(feature = "node-tiku", feature = "node-wd2", feature = "node-omap1")
))]
fn scene(choice: ngfxe_node_upp::config::CameraChoice) -> Option<ngfxe_part_camera::Scene> {
    use ngfxe_node_upp::config::CameraChoice;
    match choice {
        CameraChoice::Pattern => Some(ngfxe_part_camera::Scene::Pattern),
        CameraChoice::Scene(s, _) => Some(s),
        CameraChoice::None => None,
    }
}

/// Access to the UPP node's options.
#[cfg(feature = "node-upp")]
impl NodeKnobs {
    /// The run's options for line `soc`'s node crate: the UPP node takes them all, the TIKU node its `RunKnobs`, SIM
    /// holder, camera scene, the Pop-Port's accessory, the burst front end's settings, the microphone, the battery's
    /// charge, its DSPs' translators' profile and the kept clock, the WD2 node its `RunKnobs`, SIM holder, whether its
    /// processors' messages are printed and its trace window is mapped, its DSP program's mailbox layout, the
    /// microphone, the camera's scene, the battery's charge, its translators' profile and the kept clock.
    #[must_use]
    pub fn of_line(soc: SocKind, o: UppOptions) -> NodeKnobs {
        match soc {
            #[cfg(feature = "node-tiku")]
            SocKind::Tiku => NodeKnobs::Tiku(TikuOptions {
                run: o.run,
                sim: o.sim,
                camera: scene(o.camera),
                accessory: o.accessory,
                air: o.air,
                mic: o.mic,
                mic_sample: o.mic_sample,
                battery_permille: o.battery_permille,
                dsp_xlat_profile: o.dsp_xlat_profile,
                rtc: o.rtc,
            }),
            #[cfg(feature = "node-wd2")]
            SocKind::Wd2 => NodeKnobs::Wd2(Wd2Options {
                run: o.run,
                sim: o.sim,
                air: o.air,
                dsp_log: o.dsp_log,
                osmo: o.osmo,
                landmarks: None,
                mailbox: o.mailbox,
                mic: o.mic,
                mic_sample: o.mic_sample,
                camera: scene(o.camera),
                battery_permille: o.battery_permille,
                xlat_profile: o.dsp_xlat_profile,
                rtc: o.rtc,
                flash_id: o.flash_id,
            }),
            _ => NodeKnobs::Upp(o),
        }
    }

    /// The options of a node of line `soc` that stands beside the step node, with the run's `run` and what its camera
    /// sees; `None` for a line this build runs beside none ([`runs_beside`]). `ready`: the start in the place of its boot
    /// block is ready to receive from its start (`ngfxe_node_omap1::config::Omap1Options::ready`).
    #[must_use]
    pub fn beside(
        soc: SocKind,
        run: &ngfxe_emu_instruments::knobs::RunKnobs,
        camera: &ngfxe_node_upp::config::CameraChoice,
        ready: bool,
    ) -> Option<NodeKnobs> {
        match soc {
            #[cfg(feature = "node-omap1")]
            SocKind::Omap1 if runs_beside(soc) => Some(NodeKnobs::Omap1(Omap1Options {
                run: run.clone(),
                camera: scene(camera.clone()),
                ready,
                ..Omap1Options::default()
            })),
            _ => {
                let _ = (run, camera, ready);
                None
            }
        }
    }

    /// The UPP node's options, if these are.
    #[must_use]
    pub fn upp(&self) -> Option<&UppOptions> {
        match self {
            NodeKnobs::Upp(o) => Some(o),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => None,
            #[cfg(feature = "node-wd2")]
            NodeKnobs::Wd2(_) => None,
            #[cfg(feature = "node-omap1")]
            NodeKnobs::Omap1(_) => None,
        }
    }

    /// The UPP node's options, mutably, if these are.
    pub fn upp_mut(&mut self) -> Option<&mut UppOptions> {
        match self {
            NodeKnobs::Upp(o) => Some(o),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => None,
            #[cfg(feature = "node-wd2")]
            NodeKnobs::Wd2(_) => None,
            #[cfg(feature = "node-omap1")]
            NodeKnobs::Omap1(_) => None,
        }
    }

    /// Sets the landmarks for the UPP node's panic interception.
    pub(crate) fn set_landmarks(&mut self, landmarks: Option<Landmarks>) {
        match self {
            NodeKnobs::Upp(o) => o.landmarks = landmarks,
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => {}
            #[cfg(feature = "node-wd2")]
            NodeKnobs::Wd2(o) => o.landmarks = landmarks,
            #[cfg(feature = "node-omap1")]
            NodeKnobs::Omap1(_) => {}
        }
    }

    /// Whether the machine saves D4SN version 3, whose identity list holds its behaviour number: every machine but one
    /// with the DSP's stand-in, which only a UPP node has.
    pub(crate) fn v3(&self) -> bool {
        match self {
            NodeKnobs::Upp(o) => !matches!(o.dsp, DspSetup::Hle),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => true,
            #[cfg(feature = "node-wd2")]
            NodeKnobs::Wd2(_) => true,
            #[cfg(feature = "node-omap1")]
            NodeKnobs::Omap1(_) => true,
        }
    }
}

/// A built node and what its arm read off it.
pub(crate) struct Built {
    /// The node.
    pub(crate) node: AnyNode,
    /// The machine's step clock.
    pub(crate) time: TimeBase,
    /// The flash check at reset.
    #[cfg_attr(not(feature = "node-upp"), allow(dead_code, reason = "read by the image's flow"))]
    pub(crate) flash_check: FlashCheck,
    /// The two landmarks the node bound, by name, with their addresses (0: unbound): the panic interception's
    /// (`assert_fail`, `hw_reset_generate`) on the UPP's and TIKU's, the ISA tap's on WD2's.
    #[cfg_attr(
        not(feature = "node-upp"),
        allow(dead_code, reason = "read by the image's flow, the UPP's")
    )]
    pub(crate) bound: [(&'static str, u32); 2],
    /// Its entry, by its die's boot contract.
    #[cfg_attr(
        not(feature = "node-upp"),
        allow(dead_code, reason = "read by the image's flow, the UPP's")
    )]
    pub(crate) boot: BootState,
    /// The board facts the node read (boxed: they move by value).
    #[cfg_attr(
        not(feature = "node-upp"),
        allow(dead_code, reason = "read by the image's flow, the UPP's")
    )]
    pub(crate) facts: Box<MachineFacts>,
}

/// Whether this build has a node crate for SoC line `soc`. `tests/capabilities.rs` holds it to the enabled families'
/// `Capabilities::socs`.
#[must_use]
pub const fn node_crate_builds(soc: SocKind) -> bool {
    match soc {
        SocKind::Upp => cfg!(feature = "node-upp"),
        SocKind::Tiku => cfg!(feature = "node-tiku"),
        SocKind::Wd2 => cfg!(feature = "node-wd2"),
        SocKind::Omap1 => cfg!(feature = "node-omap1"),
        SocKind::Mad | SocKind::Rap => false,
    }
}

/// SoC line `soc`'s machine-behaviour number: its node crate's `BEHAVIOUR`, bumped with every golden move of its
/// machines, so a change moves only that line's dies, snapshots and images. `None` without its node crate.
#[must_use]
pub const fn behaviour(soc: SocKind) -> Option<u32> {
    match soc {
        SocKind::Upp => UPP_BEHAVIOUR,
        SocKind::Tiku => TIKU_BEHAVIOUR,
        SocKind::Wd2 => WD2_BEHAVIOUR,
        SocKind::Omap1 => OMAP1_BEHAVIOUR,
        SocKind::Mad | SocKind::Rap => None,
    }
}

/// The UPP node crate's number, if linked.
#[cfg(feature = "node-upp")]
const UPP_BEHAVIOUR: Option<u32> = Some(ngfxe_node_upp::BEHAVIOUR);
#[cfg(not(feature = "node-upp"))]
const UPP_BEHAVIOUR: Option<u32> = None;

/// The TIKU node crate's number, if linked.
#[cfg(feature = "node-tiku")]
const TIKU_BEHAVIOUR: Option<u32> = Some(ngfxe_node_tiku::BEHAVIOUR);
#[cfg(not(feature = "node-tiku"))]
const TIKU_BEHAVIOUR: Option<u32> = None;

/// The WD2 node crate's number, if linked.
#[cfg(feature = "node-wd2")]
const WD2_BEHAVIOUR: Option<u32> = Some(ngfxe_node_wd2::BEHAVIOUR);
#[cfg(not(feature = "node-wd2"))]
const WD2_BEHAVIOUR: Option<u32> = None;

/// The OMAP1 node crate's number, if linked.
#[cfg(feature = "node-omap1")]
const OMAP1_BEHAVIOUR: Option<u32> = Some(ngfxe_node_omap1::BEHAVIOUR);
#[cfg(not(feature = "node-omap1"))]
const OMAP1_BEHAVIOUR: Option<u32> = None;

/// The UPP line's machine-behaviour number: the line of every published image, golden and saved phone, and the number
/// used where no board is known.
#[cfg(feature = "node-upp")]
pub const BEHAVIOUR_OF_RECORD: u32 = ngfxe_node_upp::BEHAVIOUR;

/// A board's machine-behaviour number, which keys its dies and names its published images: its nodes' line's
/// ([`behaviour`]), or the sum of its lines' where it has two. A line's number only grows, so a change to either moves
/// the sum. `None` without a line's node crate.
#[must_use]
pub fn board_behaviour(board: &Board) -> Option<u32> {
    let mut sum = None;
    for (i, n) in board.nodes.iter().enumerate() {
        let soc = n.silicon.soc;
        if board.nodes[..i].iter().all(|m| m.silicon.soc != soc) {
            sum = Some(sum.unwrap_or(0) + behaviour(soc)?);
        }
    }
    sum
}

/// Whether a phone of `board` kept under the machine-behaviour number `saved`, or a snapshot of it, goes on under the
/// board's of today ([`board_behaviour`]): that number itself, and on a board with an OMAP1 node those since the oldest
/// its node crate names (`ngfxe_node_omap1::GOES_ON_FROM`), while the UPP node beside it has the number it had then.
#[must_use]
pub fn board_goes_on(board: &Board, saved: u32) -> bool {
    let Some(ours) = board_behaviour(board) else {
        return false;
    };
    #[cfg(all(feature = "node-omap1", feature = "node-upp"))]
    if board.nodes.iter().any(|n| n.silicon.soc == SocKind::Omap1) {
        let (oldest, beside) = ngfxe_node_omap1::GOES_ON_FROM;
        return saved == ours || (ngfxe_node_upp::BEHAVIOUR == beside && (beside + oldest..=ours).contains(&saved));
    }
    saved == ours
}

/// The translators' `profile` of a phone of `board` in the form a flash image brings one: what it says of the firmware
/// in the image's `media` (the main one, then the others in the board's order) and nothing of the run that left it, so
/// the same from every run that met the same code. `None` for bytes that are no profile of that firmware, and for a
/// board whose images bring none or whose node crates aren't linked.
#[must_use]
pub fn plain_profile(board: &Board, media: &[&[u8]], profile: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    let mut lines = board.nodes.iter().map(|n| n.silicon.soc);
    match (lines.next()?, lines.next(), media) {
        #[cfg(feature = "node-wd2")]
        (SocKind::Wd2, None, [nor, ..]) => ngfxe_node_wd2::plain_profile(nor, profile),
        #[cfg(feature = "node-omap1")]
        (_, Some(SocKind::Omap1), [flash, disk]) => ngfxe_node_omap1::plain_profile(flash, disk, profile),
        _ => {
            let _ = profile;
            None
        }
    }
}

/// Builds `node` with its line's crate and world ports, then runs the flash check at reset over the MCU span, given as
/// (base, length, expected digest).
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line without a node crate; [`AssemblyError::Node`]: the builder's refusal.
#[cfg_attr(
    not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")),
    allow(
        unused_variables,
        reason = "a build with no node crate that builds a machine builds no node: every line is refused"
    )
)]
pub(crate) fn node(
    node: &ResolvedNode,
    machine: &NodeBuildOptions,
    knobs: &NodeKnobs,
    world: &WorldOptions,
    media: LaidMedia,
    accel: &Accel,
    (base, len, expect): (u32, u32, Option<&str>),
) -> Result<Box<Built>, AssemblyError> {
    let silicon = node.silicon();
    match (silicon.soc, knobs) {
        #[cfg(feature = "node-upp")]
        (SocKind::Upp, NodeKnobs::Upp(k)) => {
            let time = ngfxe_node_upp::TIME_BASE;
            // at the board's reference clock; the builder refuses an unknown one (0)
            let hz = node.board.clocks.reference().and_then(|r| r.hz.value()).unwrap_or(0);
            let net = crate::world::upp_network(world, k, hz).map_err(AssemblyError::Node)?;
            let flash_id = k.flash_id;
            let mut n = UppBuilder::build(node, machine, k, net, media, accel)
                .map(Box::new)
                .map_err(AssemblyError::Node)?;
            let checked = n.mcu_space(|sp| flash_check::check(sp, base, len, expect));
            let (assert_va, reset_va) = n.panic_at();
            let boot = n.boot();
            let facts = crate::facts::upp_facts(n.facts(), flash_id);
            Ok(Box::new(Built {
                node: AnyNode::Upp(n),
                time,
                flash_check: checked,
                bound: [("assert_fail", assert_va), ("hw_reset_generate", reset_va)],
                boot,
                facts,
            }))
        }
        #[cfg(feature = "node-tiku")]
        (SocKind::Tiku, NodeKnobs::Tiku(k)) => {
            let time = ngfxe_node_tiku::TIME_BASE;
            let net = crate::world::tiku_network(world, k, time.step_hz()).map_err(AssemblyError::Node)?;
            let mut n = TikuBuilder::build(node, machine, k, net, media, accel)
                .map(Box::new)
                .map_err(AssemblyError::Node)?;
            let checked = n.fab_mut().space(|sp| flash_check::check(sp, base, len, expect));
            let boot = BootState {
                entry: ngfxe_node_tiku::ENTRY,
                word: n.fab().entry_word(),
            };
            let facts = ngfxe_node_tiku::board_facts(node)
                .map(|f| crate::facts::tiku_facts(&f, time.step_hz()))
                .map_err(AssemblyError::Node)?;
            Ok(Box::new(Built {
                node: AnyNode::Tiku(n),
                time,
                flash_check: checked,
                bound: [("assert_fail", 0), ("hw_reset_generate", 0)],
                boot,
                facts,
            }))
        }
        #[cfg(feature = "node-wd2")]
        (SocKind::Wd2, NodeKnobs::Wd2(k)) => {
            let time = ngfxe_node_wd2::TIME_BASE;
            let net = crate::world::wd2_network(world, k, time.step_hz()).map_err(AssemblyError::Node)?;
            let mut n = Wd2Builder::build(node, machine, k, net, media, accel)
                .map(Box::new)
                .map_err(AssemblyError::Node)?;
            let checked = n.fab_mut().space(|sp| flash_check::check(sp, base, len, expect));
            let boot = BootState {
                entry: ngfxe_node_wd2::ENTRY,
                word: n.fab().entry_word(),
            };
            let facts = ngfxe_node_wd2::board_facts(node)
                .map(|f| crate::facts::wd2_facts(&f, n.nor_jedec(), time.step_hz()))
                .map_err(AssemblyError::Node)?;
            let bound = n.isa_bound();
            Ok(Box::new(Built {
                node: AnyNode::Wd2(n),
                time,
                flash_check: checked,
                bound,
                boot,
                facts,
            }))
        }
        #[cfg(not(feature = "node-upp"))]
        (soc @ SocKind::Upp, _) => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        (soc @ SocKind::Tiku, _) => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-wd2"))]
        (soc @ SocKind::Wd2, _) => Err(refused(silicon.id, soc)),
        (soc @ (SocKind::Omap1 | SocKind::Mad | SocKind::Rap), _) => Err(refused(silicon.id, soc)),
        // a request whose knobs are another line's
        #[cfg(any(
            all(feature = "node-upp", feature = "node-tiku"),
            all(feature = "node-upp", feature = "node-wd2"),
            all(feature = "node-tiku", feature = "node-wd2"),
            feature = "node-omap1"
        ))]
        (soc, _) => Err(refused(silicon.id, soc)),
    }
}

/// Whether this build runs a node of line `soc` beside a step node.
#[must_use]
pub const fn runs_beside(soc: SocKind) -> bool {
    matches!(soc, SocKind::Omap1) && cfg!(all(feature = "joined", feature = "node-omap1"))
}

/// Builds `node`, which stands beside the step node, from its knobs and its media.
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line this build runs beside no step node, or knobs of another line;
/// [`AssemblyError::Node`]: the builder's refusal.
#[cfg(feature = "joined")]
#[cfg_attr(
    not(feature = "node-omap1"),
    allow(unused_variables, reason = "a build with no such node crate refuses every line")
)]
pub(crate) fn beside_node(
    node: &ResolvedNode,
    machine: &NodeBuildOptions,
    (knobs, media): (NodeKnobs, LaidMedia),
    accel: &Accel,
) -> Result<AnyNode, AssemblyError> {
    let silicon = node.silicon();
    match (silicon.soc, knobs) {
        #[cfg(feature = "node-omap1")]
        (SocKind::Omap1, NodeKnobs::Omap1(k)) => Omap1Builder::build(node, machine, &k, media, accel)
            .map(|n| AnyNode::Omap1(Box::new(n)))
            .map_err(AssemblyError::Node),
        (soc, _) => Err(refused(silicon.id, soc)),
    }
}

/// The port a node of line `soc` has at a board link of `kind`, the one it drives (`out`) or the one the far end does.
/// `None`: its node crate joins no such link, as its model has no such block yet.
#[cfg(feature = "joined")]
pub(crate) fn port_of(
    soc: SocKind,
    kind: ngfxe_desc::LinkKind,
    out: bool,
    pin: &str,
) -> Option<ngfxe_emu_core::PortId> {
    match soc {
        SocKind::Upp => {
            ngfxe_node_upp::xbus::port_of(kind, out).or_else(|| ngfxe_node_upp::line::port_of(kind, out, pin))
        }
        #[cfg(feature = "node-omap1")]
        SocKind::Omap1 => ngfxe_node_omap1::links::port_of(kind, out, pin),
        _ => None,
    }
}

/// The default knobs, blank (all-`0xFF`) media and flash-check base of `node`, for `blank_machine`.
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line without a node crate; [`AssemblyError::Facts`] for an unknown fact.
pub(crate) fn blank(node: &ResolvedNode) -> Result<(NodeKnobs, LaidMedia, u32), AssemblyError> {
    let silicon = node.silicon();
    match silicon.soc {
        #[cfg(feature = "node-upp")]
        SocKind::Upp => {
            let companion = node.node.companion().ok_or_else(|| {
                AssemblyError::Facts(ngfxe_node_upp::board::Missing {
                    what: "the node's companion",
                    why: format!("node '{}' of board {} names none", node.node.id, node.board.id),
                })
            })?;
            let facts = ngfxe_node_upp::board::board_facts(node.board, node.node, silicon, companion)
                .map_err(AssemblyError::Facts)?;
            let die = alloc::vec![0xFFu8; facts.flash_bytes as usize].into_boxed_slice();
            let media = LaidMedia::one(ngfxe_node_upp::surface::NOR, die);
            Ok((NodeKnobs::default(), media, facts.flash_base))
        }
        #[cfg(feature = "node-tiku")]
        SocKind::Tiku => {
            let facts = ngfxe_node_tiku::board_facts(node).map_err(AssemblyError::Node)?;
            let die = alloc::vec![0xFFu8; facts.nor_bytes].into_boxed_slice();
            let media = LaidMedia::one(ngfxe_node_tiku::NOR_SLOT, die);
            Ok((NodeKnobs::Tiku(TikuOptions::default()), media, facts.flash_base))
        }
        #[cfg(feature = "node-wd2")]
        SocKind::Wd2 => {
            let facts = ngfxe_node_wd2::board_facts(node).map_err(AssemblyError::Node)?;
            let die = alloc::vec![0xFFu8; facts.nor_bytes()].into_boxed_slice();
            let media = LaidMedia::one(ngfxe_node_wd2::NOR_SLOT, die);
            Ok((NodeKnobs::Wd2(Wd2Options::default()), media, facts.flash_base))
        }
        // it starts with nothing laid: its media are its board's to come
        #[cfg(feature = "node-omap1")]
        SocKind::Omap1 => Ok((NodeKnobs::Omap1(Omap1Options::default()), LaidMedia::default(), 0)),
        #[cfg(not(feature = "node-upp"))]
        soc @ SocKind::Upp => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        soc @ SocKind::Tiku => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-wd2"))]
        soc @ SocKind::Wd2 => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-omap1"))]
        soc @ SocKind::Omap1 => Err(refused(silicon.id, soc)),
        soc @ (SocKind::Mad | SocKind::Rap) => Err(refused(silicon.id, soc)),
    }
}

/// The slot an image is laid in for `node`: the one its node crate boots from (each line's NOR, `nor`).
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line without a node crate.
pub fn boot_medium(node: &ResolvedNode) -> Result<&'static str, AssemblyError> {
    let silicon = node.silicon();
    match silicon.soc {
        #[cfg(feature = "node-upp")]
        SocKind::Upp => Ok(ngfxe_node_upp::surface::NOR),
        #[cfg(feature = "node-tiku")]
        SocKind::Tiku => Ok(ngfxe_node_tiku::NOR_SLOT),
        #[cfg(feature = "node-wd2")]
        SocKind::Wd2 => Ok(ngfxe_node_wd2::NOR_SLOT),
        #[cfg(not(feature = "node-upp"))]
        soc @ SocKind::Upp => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        soc @ SocKind::Tiku => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-wd2"))]
        soc @ SocKind::Wd2 => Err(refused(silicon.id, soc)),
        soc @ (SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => Err(refused(silicon.id, soc)),
    }
}

/// The slot a memory card is laid in on `node`, where its node crate has a card's model: a card is the person's, so no part of
/// the board's, and nothing is laid where none is in.
#[must_use]
pub fn card_medium(node: &ResolvedNode) -> Option<&'static str> {
    match node.silicon().soc {
        #[cfg(feature = "node-tiku")]
        SocKind::Tiku => Some(ngfxe_node_tiku::MMC_SLOT),
        #[cfg(feature = "node-wd2")]
        SocKind::Wd2 => Some(ngfxe_node_wd2::MMC_SLOT),
        #[cfg(feature = "node-omap1")]
        SocKind::Omap1 => Some(ngfxe_node_omap1::MMC_SLOT),
        _ => None,
    }
}

/// The refusal for a die whose line has no node crate in this build.
pub(crate) const fn refused(silicon: &'static str, soc: SocKind) -> AssemblyError {
    AssemblyError::NoNodeCrate {
        silicon,
        line: soc.name(),
    }
}

/// The text of `AssemblyError::NoNodeCrate`.
pub(crate) fn no_node_crate(silicon: &str, line: &str) -> alloc::string::String {
    format!("silicon {silicon} is of the {line} line, which no node crate of this build builds")
}

#[cfg(all(test, feature = "upp"))]
mod tests {
    use super::*;
    use ngfxe_desc::{Board, Node, SiliconRev};

    /// A die whose line has no node crate is refused before anything is built, with the silicon and line named.
    #[test]
    fn a_line_no_node_crate_builds_is_refused_in_words() {
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let one = b.step_node;
        let other: &'static SiliconRev = Box::leak(Box::new(SiliconRev {
            soc: SocKind::Mad,
            ..*one.silicon
        }));
        let node: &'static Node = Box::leak(Box::new(Node { silicon: other, ..*one }));
        let board: &'static Board = Box::leak(Box::new(Board {
            nodes: Box::leak(Box::new([node])),
            step_node: node,
            ui_node: node,
            ..*b
        }));
        let r = ResolvedNode::of(board, node.id).expect("the node");
        let words = alloc::format!(
            "silicon {} is of the MAD line, which no node crate of this build builds",
            other.id
        );
        let refused = node_of(&r).err().expect("refused");
        assert_eq!(alloc::format!("{refused}"), words);
        let blank = blank(&r).expect_err("refused");
        assert_eq!(alloc::format!("{blank}"), words);
        // boot_medium: the same refusal
        assert_eq!(boot_medium(&r).err(), Some(refused));
        assert_eq!(boot_medium(&ResolvedNode::of(b, one.id).expect("the node")), Ok("nor"));
        assert_eq!(NodeKnobs::default().upp().map(|o| o.irq_deliver), Some(true));
        assert!(!NodeKnobs::default().v3());
        assert!(node_crate_builds(SocKind::Upp) && !node_crate_builds(SocKind::Mad));
        assert_eq!(board_behaviour(board), None);
        assert_eq!(board_behaviour(b), Some(ngfxe_node_upp::BEHAVIOUR));
    }

    /// On every board a snapshot may lack the sections of the subscriber's services, of cell broadcast, of the position
    /// requests and of the mail and Sync services, so one saved before the network had them restores, and those of the
    /// internet through the host, of push-to-talk and of the relay, which a person turns on and off: a network without
    /// these three names them for a snapshot that has them. The network's others it may not lack.
    #[test]
    fn a_snapshot_may_lack_the_services_the_network_got_later() {
        use ngfxe_emu_core::Node;
        let world = WorldOptions {
            cell: Some(ngfxe_vnet::VnetCell {
                services: true,
                broadcast: true,
                gprs: true,
                internet: ngfxe_emu_core::net_options::Internet::Operator,
                mail: true,
                sync: true,
                ..ngfxe_vnet::VnetCell::default()
            }),
            ..WorldOptions::default()
        };
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let r = ResolvedNode::of(b, b.step_node.id).expect("the node");
            let (knobs, media, base) = blank(&r).expect("its blank media");
            let (options, accel) = (NodeBuildOptions::default(), Accel::default());
            let built = node(&r, &options, &knobs, &world, media, &accel, (base, 0, None))
                .unwrap_or_else(|e| panic!("board {}: {e}", b.id));
            // by the leaf: a line writes the network's sections under its group or flat
            let lacks = |leaf: &str| {
                built
                    .node
                    .sections()
                    .iter()
                    .find(|d| d.parts.leaf == leaf)
                    .map(|d| d.optional)
            };
            for leaf in ["net.position", "net.mail", "net.sync"] {
                assert_eq!(lacks(leaf), Some(true), "board {}: {leaf}", b.id);
            }
            assert_eq!(lacks("net.ip"), Some(false), "board {}", b.id);
            assert_eq!(
                (lacks("net.services"), lacks("net.broadcast"), lacks("net")),
                (Some(true), Some(true), Some(false)),
                "board {}",
                b.id
            );
            let options = ["net.inet", "net.poc", "net.relay"];
            let gone: alloc::vec::Vec<_> = built.node.gone_sections().iter().map(|(_, l)| l.name).collect();
            assert_eq!(gone, options, "board {}", b.id);
            assert!(options.iter().all(|&o| lacks(o).is_none()), "board {}", b.id);
            let mut on = world.clone();
            if let Some(c) = &mut on.cell {
                (c.internet, c.poc, c.relay) = (ngfxe_emu_core::net_options::Internet::Host, true, true);
            }
            let (knobs, media, base) = blank(&r).expect("its blank media");
            let built = node(
                &r,
                &NodeBuildOptions::default(),
                &knobs,
                &on,
                media,
                &accel,
                (base, 0, None),
            )
            .unwrap_or_else(|e| panic!("board {}: {e}", b.id));
            assert!(built.node.gone_sections().is_empty(), "board {}", b.id);
            for leaf in options {
                let d = built.node.sections().iter().find(|d| d.parts.leaf == leaf);
                assert_eq!(d.map(|d| d.optional), Some(true), "board {}: {leaf}", b.id);
            }
        }
    }

    /// Each line's machine-behaviour number is its node crate's; none without one, or for a board of two lines.
    #[test]
    fn a_lines_machine_behaviour_is_its_node_crates() {
        assert_eq!(behaviour(SocKind::Upp), Some(ngfxe_node_upp::BEHAVIOUR));
        assert_eq!(BEHAVIOUR_OF_RECORD, ngfxe_node_upp::BEHAVIOUR);
        for line in [SocKind::Mad, SocKind::Rap] {
            assert_eq!(behaviour(line), None, "{line:?}");
        }
        #[cfg(feature = "node-omap1")]
        assert_eq!(behaviour(SocKind::Omap1), Some(ngfxe_node_omap1::BEHAVIOUR));
        #[cfg(not(feature = "node-omap1"))]
        assert_eq!(behaviour(SocKind::Omap1), None);
        #[cfg(feature = "node-tiku")]
        assert_eq!(behaviour(SocKind::Tiku), Some(ngfxe_node_tiku::BEHAVIOUR));
        #[cfg(not(feature = "node-tiku"))]
        assert_eq!(behaviour(SocKind::Tiku), None);
        #[cfg(feature = "node-wd2")]
        assert_eq!(behaviour(SocKind::Wd2), Some(ngfxe_node_wd2::BEHAVIOUR));
        #[cfg(not(feature = "node-wd2"))]
        assert_eq!(behaviour(SocKind::Wd2), None);
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            if b.nodes.iter().all(|n| n.silicon.soc == SocKind::Upp) {
                assert_eq!(board_behaviour(b), Some(BEHAVIOUR_OF_RECORD), "{}", b.id);
                assert!(board_goes_on(b, BEHAVIOUR_OF_RECORD) && !board_goes_on(b, BEHAVIOUR_OF_RECORD - 1));
            }
        }
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let one = b.step_node;
        let other: &'static SiliconRev = Box::leak(Box::new(SiliconRev {
            soc: SocKind::Rap,
            ..*one.silicon
        }));
        let second: &'static Node = Box::leak(Box::new(Node {
            silicon: other,
            id: "second",
            ..*one
        }));
        let two: &'static Board = Box::leak(Box::new(Board {
            nodes: Box::leak(Box::new([one, second])),
            ..*b
        }));
        assert_eq!(board_behaviour(two), None, "a second line that has no node crate");
    }

    /// A board of two lines has the sum of their numbers, so a change to either line's machines moves its dies; bytes
    /// that are no profile of its translators are none.
    #[cfg(feature = "upp-omap1")]
    #[test]
    fn a_board_of_two_lines_has_the_sum_of_their_numbers() {
        let two = |b: &&Board| b.nodes.iter().any(|n| n.silicon.soc == SocKind::Omap1);
        let b = ngfxe_catalogue::CATALOGUE
            .boards()
            .find(two)
            .expect("the family's board");
        assert_eq!(b.nodes.len(), 2, "{}", b.id);
        assert_eq!(
            board_behaviour(b),
            Some(ngfxe_node_upp::BEHAVIOUR + ngfxe_node_omap1::BEHAVIOUR)
        );
        for media in [&[][..], &[&[][..]], &[&[][..], &[]]] {
            assert_eq!(plain_profile(b, media, &[]), None);
        }
        // the oldest number that goes on was one of the node's, beside the UPP node's of today or of before
        let (oldest, beside) = ngfxe_node_omap1::GOES_ON_FROM;
        assert!(oldest <= ngfxe_node_omap1::BEHAVIOUR && beside <= ngfxe_node_upp::BEHAVIOUR);
        let ours = ngfxe_node_upp::BEHAVIOUR + ngfxe_node_omap1::BEHAVIOUR;
        let from = if beside == ngfxe_node_upp::BEHAVIOUR {
            beside + oldest
        } else {
            ours
        };
        for saved in 0..=ours + 2 {
            assert_eq!(board_goes_on(b, saved), (from..=ours).contains(&saved), "{saved}");
        }
    }

    /// With `tiku` beside `upp`, the 6230's 05.50 (`rh12-v0550`) resolves by id to its board; it boots from the NOR,
    /// its machine builds on blank media, and it is keyed by the TIKU node crate's number.
    #[cfg(feature = "tiku")]
    #[test]
    fn a_tiku_build_reaches_its_node_crate() {
        let family = ngfxe_catalogue::CATALOGUE
            .families
            .iter()
            .find(|f| f.name == "tiku")
            .expect("registered under the feature tiku");
        let id = family.products[0].builds[0].id;
        let (product, build) = ngfxe_catalogue::CATALOGUE.build(id).expect("the build, by its id");
        assert!(matches!(build.status, ngfxe_desc::BuildStatus::Bringup { .. }));
        let board = product.boards[0];
        let r = ResolvedNode::of(board, board.step_node.id).expect("its node");
        assert_eq!(boot_medium(&r), Ok(ngfxe_node_tiku::NOR_SLOT));
        assert!(node_crate_builds(SocKind::Tiku));
        assert_eq!(board_behaviour(board), Some(ngfxe_node_tiku::BEHAVIOUR));
        let (knobs, media, base) = blank(&r).expect("its blank media");
        assert_eq!((base, knobs.upp().is_some(), knobs.v3()), (0, false, true));
        let built = node(
            &r,
            &NodeBuildOptions::default(),
            &knobs,
            &WorldOptions::default(),
            media,
            &Accel::default(),
            (base, 0, None),
        );
        let built = built.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (built.boot.entry, built.boot.word),
            (0x200, 0xFFFF_FFFF),
            "a blank NOR's word"
        );
        assert_eq!(
            ngfxe_node_tiku::NOR_SLOT,
            ngfxe_node_upp::surface::NOR,
            "the slot `Assembled::image_slot` names"
        );
        assert_eq!(built.facts.machine_hz, 26_000_000);
        let (m, _) = crate::assemble::blank_machine(board.id).unwrap_or_else(|e| panic!("{e}"));
        let names: alloc::vec::Vec<&str> = m.registry().entries().iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.contains(&"tiku.nand") && names.contains(&"tiku.ctsi") && names.contains(&"tiku.medium.nand"),
            "{names:?}"
        );
        // two media: version 4, rows for the NOR and the NAND
        assert_eq!(m.d4sn_version(), ngfxe_emu_state::d4sn::VERSION_4);
        let rows: alloc::vec::Vec<(&str, u64)> = m.media_rows().map(|r| (r.slot.as_str(), r.len)).collect();
        assert_eq!(rows, [("tiku.nor", 16 << 20), ("tiku.nand", 8_650_752)]);
        assert!(
            m.media_rows()
                .all(|r| r.source == ngfxe_emu_machine::MediumSource::Laid && r.digest == 0)
        );
    }

    /// Select a released fixture by its version, independently of the catalogue's order.
    #[cfg(feature = "wd2")]
    fn wd2_build(version: &str) -> &'static ngfxe_desc::Build {
        let target = ngfxe_desc::SwVersion::parse_dotted(version).expect("a dotted release");
        ngfxe_catalogue::CATALOGUE
            .builds()
            .map(|(_, build)| build)
            .find(|b| {
                b.mcu_version() == Some(target) && b.pins.is_some_and(|p| p.board.step_node.silicon.soc == SocKind::Wd2)
            })
            .expect("a registered WD2 build")
    }

    /// With `wd2` beside `upp`, each WD2 build resolves by id to its board. It boots from the NOR, its
    /// blank medium is its banks end to end, all erased, and it is keyed by the WD2 node crate's number. Its machine is
    /// built, by the dispatch and by `blank_machine`: a WD2 node at the reset vector over the erased banks, the first
    /// die's id the board's, its one medium the banks end to end, its trace window mapped unless the knobs leave it
    /// out.
    #[cfg(feature = "wd2")]
    #[test]
    fn a_wd2_build_reaches_its_node_crate_which_builds_its_machine() {
        for (version, mfr, dev) in [("4.0421.4", 0x00EC, 0x22F8), ("5.53.0", 0x0001, 0x277E)] {
            check_wd2_build(wd2_build(version).id, mfr, dev);
        }
    }

    #[cfg(feature = "wd2")]
    fn check_wd2_build(id: &str, mfr: u16, dev: u16) {
        use ngfxe_emu_core::{Node, PhoneIo};

        let (product, build) = ngfxe_catalogue::CATALOGUE.build(id).expect("the build, by its id");
        assert!(matches!(build.status, ngfxe_desc::BuildStatus::Bringup { .. }));
        let board = product.boards[0];
        let r = ResolvedNode::of(board, board.step_node.id).expect("its node");
        assert_eq!(boot_medium(&r), Ok(ngfxe_node_wd2::NOR_SLOT));
        assert!(node_crate_builds(SocKind::Wd2));
        assert_eq!(board_behaviour(board), Some(ngfxe_node_wd2::BEHAVIOUR));
        let facts = ngfxe_node_wd2::board_facts(&r).unwrap_or_else(|e| panic!("{e}"));
        let (knobs, media, base) = blank(&r).expect("its blank media");
        assert_eq!(
            (base, knobs.upp().is_some(), knobs.v3()),
            (facts.flash_base, false, true)
        );
        assert!(matches!(knobs, NodeKnobs::Wd2(_)));
        let die = media.get(ngfxe_node_wd2::NOR_SLOT).expect("the NOR slot");
        assert_eq!(die.len(), facts.nor_bytes());
        assert!(die.iter().all(|&b| b == 0xFF), "an erased NOR");
        let built = node(
            &r,
            &NodeBuildOptions::default(),
            &knobs,
            &WorldOptions::default(),
            media,
            &Accel::default(),
            (base, 0, None),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let AnyNode::Wd2(n) = &built.node else {
            panic!("a WD2 node")
        };
        assert_eq!(n.kind(), "wd2");
        assert_eq!(
            (built.boot.entry, built.boot.word),
            (ngfxe_node_wd2::ENTRY, 0xFFFF_FFFF)
        );
        assert_eq!(
            (built.facts.board_id, built.facts.flash_base, built.facts.nor_jedec),
            (board.id, 0, ngfxe_part_mem::nor::NorJedec { mfr, dev, ext: 0 })
        );
        assert_eq!(n.agents().len(), 2);
        // the trace window mapped by default, its section registered; without it (`--no-osmo`) its row is a catch-all
        assert!(
            n.osmo_line().starts_with("osmo      0x0D000000 + 0x1000000, 256 ports"),
            "{}",
            n.osmo_line()
        );
        assert!(n.sections().iter().any(|d| d.name == "osmo"));
        let (_, blank_again, _) = blank(&r).expect("its blank media");
        let unmapped = NodeKnobs::Wd2(Wd2Options {
            osmo: false,
            ..Wd2Options::default()
        });
        let off = node(
            &r,
            &NodeBuildOptions::default(),
            &unmapped,
            &WorldOptions::default(),
            blank_again,
            &Accel::default(),
            (base, 0, None),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let AnyNode::Wd2(off) = &off.node else {
            panic!("a WD2 node")
        };
        assert!(off.osmo_line().contains("OFF (--no-osmo)"));
        assert!(!off.sections().iter().any(|d| d.name == "osmo"));
        let m = n.medium(0).expect("the NOR, end to end");
        assert_eq!((m.name, m.len()), (ngfxe_node_wd2::NOR_SLOT, facts.nor_bytes() as u64));
        let machine = crate::assemble::blank_machine(board.id).unwrap_or_else(|e| panic!("{e}"));
        drop(machine);
    }

    /// A short ARM program starts at reset and jumps through the chip selects in order. Each leaves a mark in
    /// SDRAM. The last sets Timer0 to the kernel's tick period and spins there. All instructions are synthetic.
    #[cfg(feature = "wd2")]
    #[test]
    fn a_wd2_reset_runs_across_all_flash_banks_and_starts_its_tick() {
        use ngfxe_emu_core::{AgentId, Node, Time, Timed};
        const CS: u32 = 0x0200_0000;
        const SDRAM: u32 = 0x0A00_0000;
        const TIMER0: u32 = 0x0C12_0A00;
        for (version, banks, rate, timer_rate, period) in [
            ("4.0421.4", 3u32, (360, 19), (1_440, 19), 482_421u32),
            ("5.53.0", 4, (45, 2), (90, 1), 406_250),
        ] {
            let board = wd2_build(version).pins.unwrap().board;
            let id = board.id;
            let r = ResolvedNode::of(board, board.step_node.id).unwrap();
            let f = ngfxe_node_wd2::board_facts(&r).unwrap();
            let (knobs, mut media, base) = blank(&r).unwrap();
            let bytes = &mut media.media[0].bytes;
            let mut put = |pa, words: &[u32]| {
                let start = f.slot_offset(pa).unwrap();
                for (i, word) in words.iter().enumerate() {
                    let at = start + i * 4;
                    bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
                }
            };
            let timer_code = CS * (banks - 1) + 0x40;
            for k in 0..banks {
                put(
                    k * CS,
                    &[
                        0xE3A0_840A,           // MOV R8, #0x0A000000
                        0xE3A0_0000 | (k + 1), // MOV R0, #mark
                        0xE588_0000 | (4 * k), // STR R0, [R8, #offset]
                        0xE51F_F004,           // LDR PC, [PC, #-4]
                        if k + 1 < banks { CS * (k + 1) } else { timer_code },
                    ],
                );
            }
            put(
                timer_code,
                &[
                    0xE59F_1018, // LDR R1, =TIMER0
                    0xE3A0_0002, // MOV R0, #2
                    0xE581_0004, // STR R0, [R1, #MODE]
                    0xE59F_0010, // LDR R0, =period
                    0xE581_0018, // STR R0, [R1, #PERIOD]
                    0xE581_0010, // STR R0, [R1, #COUNT]
                    0xEAFF_FFFE, // B .
                    0,
                    TIMER0,
                    period,
                ],
            );
            let world = WorldOptions {
                cell: None,
                ..WorldOptions::default()
            };
            let mut built = node(
                &r,
                &NodeBuildOptions::default(),
                &knobs,
                &world,
                media,
                &Accel::default(),
                (base, 0, None),
            )
            .unwrap_or_else(|e| panic!("{id}: {e}"));
            let AnyNode::Wd2(n) = &mut built.node else {
                panic!("a WD2 node")
            };
            assert_eq!(n.agents()[0].domain.ratio(), rate);
            let _ = n.run_agent(AgentId(0), Time(22_500));
            for k in 0..banks {
                assert_eq!(n.fab().word(SDRAM + 4 * k), Some(k + 1), "{id}: mark from CS{k}");
            }
            assert_eq!(n.core().pc(), timer_code + 24);
            let timers = &n.fab().devs().timers;
            let t0 = &timers.t[0];
            assert_eq!(t0.clock.ratio(), timer_rate);
            assert_eq!((t0.mode, t0.period, t0.at_epoch), (2, period, period));
            let interval = timers.next_due().0 - t0.epoch;
            assert!(
                interval.abs_diff(built.time.master_hz() / 64) < 90,
                "{id}: one 64 Hz tick"
            );
        }
    }

    /// The WD2 node's ISA tap takes a frame at each of its two entries through the core's breakpoints, and the run goes
    /// on through them: on blank media the core walks the erased NOR, which runs nothing, so entries armed at `0x100` and
    /// `0x200` are reached once each; each capture is counted, its line printed under `--dsp-log` alone, and the
    /// landmarks line names them.
    #[cfg(feature = "wd2")]
    #[test]
    fn a_wd2_node_s_isa_tap_takes_a_frame_at_each_breakpoint() {
        use ngfxe_emu_core::{AgentId, Diag, Node, Time};
        use ngfxe_emu_instruments::isa;
        use ngfxe_emu_instruments::landmarks::{Landmark, Landmarks};

        // The run length below is based on this board's 360/19 clock.
        let board = wd2_build("4.0421.4").pins.unwrap().board;
        let r = ResolvedNode::of(board, board.step_node.id).expect("its node");
        let at = |name: &str, va: u32| Landmark {
            name: name.into(),
            value: Some(va),
        };
        // the frames counted either way, printed only when asked for
        for dsp_log in [true, false] {
            let (_, media, base) = blank(&r).expect("its blank media");
            let knobs = NodeKnobs::Wd2(Wd2Options {
                dsp_log,
                landmarks: Some(Landmarks {
                    entries: alloc::vec![at(isa::DOWN, 0x100), at(isa::UP, 0x200)],
                }),
                ..Wd2Options::default()
            });
            let mut built = node(
                &r,
                &NodeBuildOptions::default(),
                &knobs,
                &WorldOptions::default(),
                media,
                &Accel::default(),
                (base, 0, None),
            )
            .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(built.bound, [(isa::DOWN, 0x100), (isa::UP, 0x200)]);
            let AnyNode::Wd2(n) = &mut built.node else {
                panic!("a WD2 node")
            };
            assert!(
                n.isa_line().ends_with("down 0x00000100, up 0x00000200"),
                "{}",
                n.isa_line()
            );
            // 1,000 instructions of 360/19 master ticks each
            let _ = n.run_agent(AgentId(0), Time(19_000));
            let t = n.fab().isa.as_ref().expect("armed");
            assert_eq!(t.frames, [1, 1]);
            let mut lines = alloc::vec::Vec::new();
            n.take_diags(&mut lines);
            let frames: alloc::vec::Vec<alloc::string::String> = lines
                .into_iter()
                .filter_map(|e| match e.diag {
                    Diag::Line { text, .. } if text.starts_with("ISA  ") => Some(text),
                    _ => None,
                })
                .collect();
            if dsp_log {
                assert_eq!(frames.len(), 2, "{frames:?}");
                assert!(
                    frames[0].starts_with("ISA  down @") && frames[1].starts_with("ISA  up   @"),
                    "{frames:?}"
                );
            } else {
                assert!(frames.is_empty(), "printed unasked: {frames:?}");
            }
            assert!(n.core().pc() > 0x200, "the run went on past both entries");
        }
    }

    /// The dispatch with default knobs and no media.
    fn node_of(r: &ResolvedNode) -> Result<Box<Built>, AssemblyError> {
        node(
            r,
            &NodeBuildOptions::default(),
            &NodeKnobs::default(),
            &WorldOptions::default(),
            LaidMedia::default(),
            &Accel::default(),
            (0, 0, None),
        )
    }
}
