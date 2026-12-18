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
//! at `boards_assemble` rather than at compile time ([`node_crate_builds`]).

use alloc::boxed::Box;
use alloc::format;

use ngfxe_desc::{Board, ResolvedNode, SocKind};
use ngfxe_emu_core::TimeBase;
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions};
#[cfg(any(feature = "node-upp", feature = "node-tiku"))]
use ngfxe_emu_instruments::flash_check;
use ngfxe_emu_instruments::flash_check::FlashCheck;
#[cfg(feature = "node-upp")]
use ngfxe_emu_instruments::landmarks::Landmarks;
#[cfg(feature = "node-tiku")]
use ngfxe_node_tiku::{TikuBuilder, TikuOptions};
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::UppBuilder;
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::config::{DspSetup, UppOptions};

use crate::any::AnyNode;
use crate::assemble::AssemblyError;
use crate::facts::MachineFacts;
use crate::world::WorldOptions;

/// Each node crate's knobs, one variant per crate; the dispatch hands them to that crate's builder.
#[derive(Clone, Debug)]
// On 32-bit targets (wasm32) the two arms are close enough in size that the lint stays quiet, so the expectation
// stands only where pointers are 64 bits wide.
#[cfg_attr(
    all(feature = "node-upp", feature = "node-tiku", target_pointer_width = "64"),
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
    /// A build with no node crate holds no knobs (uninhabited).
    #[cfg(not(any(feature = "node-upp", feature = "node-tiku")))]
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

/// Access to the UPP node's options.
#[cfg(feature = "node-upp")]
impl NodeKnobs {
    /// The run's options for line `soc`'s node crate: the UPP node takes them all, the TIKU node its `RunKnobs`, SIM
    /// holder, camera scene, the burst front end's settings and the microphone.
    #[must_use]
    pub fn of_line(soc: SocKind, o: UppOptions) -> NodeKnobs {
        match soc {
            #[cfg(feature = "node-tiku")]
            SocKind::Tiku => NodeKnobs::Tiku(TikuOptions {
                run: o.run,
                sim: o.sim,
                camera: match o.camera {
                    ngfxe_node_upp::config::CameraChoice::Pattern => Some(ngfxe_part_camera::Scene::Pattern),
                    ngfxe_node_upp::config::CameraChoice::Scene(s, _) => Some(s),
                    ngfxe_node_upp::config::CameraChoice::None => None,
                },
                air: o.air,
                mic: o.mic,
                mic_sample: o.mic_sample,
            }),
            _ => NodeKnobs::Upp(o),
        }
    }

    /// The UPP node's options, if these are.
    #[must_use]
    pub fn upp(&self) -> Option<&UppOptions> {
        match self {
            NodeKnobs::Upp(o) => Some(o),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => None,
        }
    }

    /// The UPP node's options, mutably, if these are.
    pub fn upp_mut(&mut self) -> Option<&mut UppOptions> {
        match self {
            NodeKnobs::Upp(o) => Some(o),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => None,
        }
    }

    /// Sets the landmarks for the UPP node's panic interception.
    pub(crate) fn set_landmarks(&mut self, landmarks: Option<Landmarks>) {
        match self {
            NodeKnobs::Upp(o) => o.landmarks = landmarks,
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => {}
        }
    }

    /// Whether the machine saves D4SN version 3, for a DSP other than the stand-in. A TIKU node's DSPs are held: its
    /// sections save nothing of theirs beyond the blocks'.
    pub(crate) fn v3(&self) -> bool {
        match self {
            NodeKnobs::Upp(o) => !matches!(o.dsp, DspSetup::Hle),
            #[cfg(feature = "node-tiku")]
            NodeKnobs::Tiku(_) => false,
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
    /// The addresses the panic interception bound (`assert_fail`, `hw_reset_generate`).
    #[cfg_attr(
        not(feature = "node-upp"),
        allow(dead_code, reason = "read by the image's flow, the UPP's")
    )]
    pub(crate) panic_at: (u32, u32),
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
        SocKind::Wd2 | SocKind::Omap1 | SocKind::Mad | SocKind::Rap => false,
    }
}

/// SoC line `soc`'s machine-behaviour number: its node crate's `BEHAVIOUR`, bumped with every golden move of its
/// machines, so a change moves only that line's dies, snapshots and images. `None` without its node crate.
#[must_use]
pub const fn behaviour(soc: SocKind) -> Option<u32> {
    match soc {
        SocKind::Upp => UPP_BEHAVIOUR,
        SocKind::Tiku => TIKU_BEHAVIOUR,
        SocKind::Wd2 | SocKind::Omap1 | SocKind::Mad | SocKind::Rap => None,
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

/// The UPP line's machine-behaviour number: the line of every published image, golden and saved phone, and the number
/// used where no board is known.
#[cfg(feature = "node-upp")]
pub const BEHAVIOUR_OF_RECORD: u32 = ngfxe_node_upp::BEHAVIOUR;

/// A board's machine-behaviour number ([`behaviour`] of its nodes' line), which keys its dies and names its published
/// images. `None` without that line's node crate, or for a board of two lines.
#[must_use]
pub fn board_behaviour(board: &Board) -> Option<u32> {
    let mut lines = board.nodes.iter().map(|n| n.silicon.soc);
    let first = lines.next()?;
    if lines.all(|s| s == first) {
        behaviour(first)
    } else {
        None
    }
}

/// Builds `node` with its line's crate and world ports, then runs the flash check at reset over the MCU span, given as
/// (base, length, expected digest).
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line without a node crate; [`AssemblyError::Node`]: the builder's refusal.
#[cfg_attr(
    not(any(feature = "node-upp", feature = "node-tiku")),
    allow(
        unused_variables,
        reason = "a build with no node crate builds no node: every line is refused"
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
            let mut n = UppBuilder::build(node, machine, k, net, media, accel)
                .map(Box::new)
                .map_err(AssemblyError::Node)?;
            let checked = n.mcu_space(|sp| flash_check::check(sp, base, len, expect));
            let panic_at = n.panic_at();
            let boot = n.boot();
            let facts = crate::facts::upp_facts(n.facts());
            Ok(Box::new(Built {
                node: AnyNode::Upp(n),
                time,
                flash_check: checked,
                panic_at,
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
                panic_at: (0, 0),
                boot,
                facts,
            }))
        }
        #[cfg(not(feature = "node-upp"))]
        (soc @ SocKind::Upp, _) => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        (soc @ SocKind::Tiku, _) => Err(refused(silicon.id, soc)),
        (soc @ (SocKind::Wd2 | SocKind::Omap1 | SocKind::Mad | SocKind::Rap), _) => Err(refused(silicon.id, soc)),
        // a request whose knobs are another line's
        #[cfg(all(feature = "node-upp", feature = "node-tiku"))]
        (soc, _) => Err(refused(silicon.id, soc)),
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
        #[cfg(not(feature = "node-upp"))]
        soc @ SocKind::Upp => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        soc @ (SocKind::Wd2 | SocKind::Tiku | SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => {
            Err(refused(silicon.id, soc))
        }
        #[cfg(feature = "node-tiku")]
        soc @ (SocKind::Wd2 | SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => Err(refused(silicon.id, soc)),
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
        #[cfg(not(feature = "node-upp"))]
        soc @ SocKind::Upp => Err(refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        soc @ (SocKind::Wd2 | SocKind::Tiku | SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => {
            Err(refused(silicon.id, soc))
        }
        #[cfg(feature = "node-tiku")]
        soc @ (SocKind::Wd2 | SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => Err(refused(silicon.id, soc)),
    }
}

/// The slot a memory card is laid in on `node`, where its node crate has a card's model: a card is the person's, so no part of
/// the board's, and nothing is laid where none is in.
#[must_use]
pub fn card_medium(node: &ResolvedNode) -> Option<&'static str> {
    match node.silicon().soc {
        #[cfg(feature = "node-tiku")]
        SocKind::Tiku => Some(ngfxe_node_tiku::MMC_SLOT),
        _ => None,
    }
}

/// The refusal for a die whose line has no node crate in this build.
const fn refused(silicon: &'static str, soc: SocKind) -> AssemblyError {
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
            soc: SocKind::Omap1,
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
            "silicon {} is of the OMAP1 line, which no node crate of this build builds",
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
        assert!(node_crate_builds(SocKind::Upp) && !node_crate_builds(SocKind::Omap1));
        assert_eq!(board_behaviour(board), None);
        assert_eq!(board_behaviour(b), Some(ngfxe_node_upp::BEHAVIOUR));
    }

    /// Each line's machine-behaviour number is its node crate's; none without one, or for a board of two lines.
    #[test]
    fn a_lines_machine_behaviour_is_its_node_crates() {
        assert_eq!(behaviour(SocKind::Upp), Some(ngfxe_node_upp::BEHAVIOUR));
        assert_eq!(BEHAVIOUR_OF_RECORD, ngfxe_node_upp::BEHAVIOUR);
        for line in [SocKind::Wd2, SocKind::Omap1, SocKind::Mad, SocKind::Rap] {
            assert_eq!(behaviour(line), None, "{line:?}");
        }
        #[cfg(feature = "node-tiku")]
        assert_eq!(behaviour(SocKind::Tiku), Some(ngfxe_node_tiku::BEHAVIOUR));
        #[cfg(not(feature = "node-tiku"))]
        assert_eq!(behaviour(SocKind::Tiku), None);
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            if b.nodes.iter().all(|n| n.silicon.soc == SocKind::Upp) {
                assert_eq!(board_behaviour(b), Some(BEHAVIOUR_OF_RECORD), "{}", b.id);
            }
        }
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let one = b.step_node;
        let other: &'static SiliconRev = Box::leak(Box::new(SiliconRev {
            soc: SocKind::Wd2,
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
        assert_eq!(board_behaviour(two), None, "a board of two lines");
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
        assert_eq!((base, knobs.upp().is_some(), knobs.v3()), (0, false, false));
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
