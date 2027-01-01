// SPDX-License-Identifier: MPL-2.0

//! A board's DiskOnChip laid by its maker's own flash loader, as a phone's flashing lays it
//! ([`ngfxe_node_omap1::flash_host`]). The node that has the chip is built by itself, the chip erased, and the medium is
//! what the loader leaves: no byte of it is ngfxe's.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_card::disk::Disk;
use ngfxe_desc::media::{self, slot};
use ngfxe_desc::{Board, ResolvedNode, SocKind};
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{NodeRun as _, Time};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::flash_host::{self, LoaderFault};
use ngfxe_node_omap1::{Omap1Builder, Omap1Options, TIME_BASE};

/// What an erased chip is laid with ([`lay_chip`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChipFiles<'a> {
    /// The flash loader's file, as a package holds it.
    pub loader: &'a [u8],
    /// The image area's size, and what it takes of the chip.
    pub area: (u32, u32),
    /// The package's files as they are, in the order they are written.
    pub files: &'a [&'a [u8]],
}

/// The longest one call of the loader may take, in the phone's seconds. The longest seen, the format's erases, takes 6
/// \[C:run: the 9500's chip\].
const WITHIN_S: u64 = 60;

/// A DiskOnChip a loader has laid.
#[derive(Clone, PartialEq, Eq)]
pub struct LaidChip {
    /// Its media-set key (`ape.nand`).
    pub slot: String,
    /// Its file (`docs/formats/diskonchip.md`): the chip as a phone is made with it.
    pub file: Vec<u8>,
    /// How long the loader worked, in the phone's milliseconds.
    pub ms: u64,
    /// The pages it programmed.
    pub programs: u64,
    /// The blocks it erased.
    pub erases: u64,
    /// The commands it gave the chip that the model does not carry: 0, or the medium is not to be trusted.
    pub unmodelled: u64,
}

impl core::fmt::Debug for LaidChip {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LaidChip")
            .field("slot", &self.slot)
            .field("file", &format_args!("[{} bytes]", self.file.len()))
            .field("ms", &self.ms)
            .field("programs", &self.programs)
            .field("erases", &self.erases)
            .field("unmodelled", &self.unmodelled)
            .finish()
    }
}

/// The division of the chip that an engine's flash `file` states itself ([`ChipFiles::area`]); `None` for one that
/// states none.
#[must_use]
pub fn division(file: &[u8]) -> Option<(u32, u32)> {
    flash_host::division(file)
}

/// Lays the erased DiskOnChip of `board` with `what`. `each` hears a file's number and the bytes of it gone, after each
/// block; its `false` ends the lay, and there is no chip then.
///
/// # Errors
/// In words: a board with no such chip, a node its builder refuses, a loader that fails.
pub fn lay_chip(
    board: &'static Board,
    what: &ChipFiles<'_>,
    each: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Option<LaidChip>, String> {
    let of =
        |n: &&&'static ngfxe_desc::Node| n.silicon.soc == SocKind::Omap1 && media::of(n).any(|m| m.name == slot::NAND);
    let node = board.nodes.iter().find(of).and_then(|n| ResolvedNode::of(board, n.id));
    let node = node.ok_or_else(|| format!("board {} has no DiskOnChip a loader lays", board.id))?;
    let knobs = Omap1Options {
        start: Some(Start::default()),
        alone: true,
        ..Omap1Options::default()
    };
    let mut n = Omap1Builder::build(
        &node,
        &NodeBuildOptions::default(),
        &knobs,
        LaidMedia::default(),
        &Accel::default(),
    )
    .map(Box::new)
    .map_err(|e| format!("{e}"))?;
    let second = TIME_BASE.master_hz();
    let what = flash_host::ChipFiles {
        loader: what.loader,
        area: what.area,
        files: what.files,
    };
    match flash_host::lay_chip(&mut n, &what, Time(WITHIN_S * second), each) {
        Ok(()) => {}
        Err(LoaderFault::Ended) => return Ok(None),
        Err(e) => return Err(format!("the DiskOnChip's flash loader: {e:?}")),
    }
    let ms = n.now().0 / (second / 1000);
    let mut bytes = Vec::new();
    let chip = n.medium(0).ok_or("the node has lost its DiskOnChip")?;
    bytes.resize(usize::try_from(chip.len()).unwrap_or(0), 0);
    chip.read_at(0, &mut bytes)
        .map_err(|e| format!("the DiskOnChip: {e}"))?;
    let file = Disk::open(&bytes).map_err(|e| format!("{e}"))?.to_file();
    let doc = n.fab().d.doc.as_ref();
    let figures = doc.map_or((0, 0, 0), |d| (d.n_programs, d.n_erases, d.n_unmodelled));
    Ok(Some(LaidChip {
        slot: format!("{}.{}", node.node.id, slot::NAND),
        file,
        ms,
        programs: figures.0,
        erases: figures.1,
        unmodelled: figures.2,
    }))
}
