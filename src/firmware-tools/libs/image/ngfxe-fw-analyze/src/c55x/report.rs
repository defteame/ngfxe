// SPDX-License-Identifier: MPL-2.0

//! A DCT-4 DSP image analysed as one record ([`report`]): the Lead3 descent from the vectors, the region's 1 KiB blocks
//! classed, the port, MMR and unresolved-access census of the reached code and of the linear sweep's code blocks, what
//! each live vector's handler touches in the CTSI, the status-register census, and the MDI with the call graph its
//! chains are read from. The command line's `mcu dsp --census` and the DSP image's trial each render theirs from it,
//! so both measure the same pipeline.

use std::collections::BTreeSet;

use ngfxe_fw_mcu::dsp::{DspImage, Flash, Program, flash_of_program};

use super::calls::{CallGraph, Mdi, mdi};
use super::census::{Census, IsrCtsi, StatusCensus, census, isr_ctsi, status_census};
use super::coverage::{Block, BlockClass, coverage, linear};
use super::descent::{Options, Reach, descend};

/// The two RET ports in the CTSI: the chains to the first RET write end at a reached write of either.
const RET_PORTS: [u16; 2] = [0x8020, 0x8021];

/// One DCT-4 DSP image's analysis (module docs).
#[derive(Clone, Debug)]
pub struct DspReport {
    /// The Lead3 descent from every vector's target.
    pub reach: Reach,
    /// The region's 1 KiB blocks, each classed (`coverage`).
    pub blocks: Vec<Block>,
    /// The census of the reached instructions, in flash order.
    pub reached: Census,
    /// The census of the linear sweep's instructions that lie in a code block.
    pub linear: Census,
    /// What each live vector's handler touches in the CTSI (no callees followed).
    pub isr_ctsi: Vec<IsrCtsi>,
    /// The status-register census of the reached instructions.
    pub status: StatusCensus,
    /// The MDI, where the reached code sets one up.
    pub mdi: Option<MdiReport>,
}

/// The MDI as the code sets it up, and what the chains to its first traffic are read from.
#[derive(Clone, Debug)]
pub struct MdiReport {
    /// The rings and the cursors' sites.
    pub mdi: Mdi,
    /// The call graph from the live and reset vectors and the reset handler's `init` and `main`.
    pub calls: CallGraph,
    /// The reached instructions that write a RET port, by run-time program address, ascending.
    pub ret_writes: Vec<u32>,
}

/// The analysis of `d`, the DSP image of the MCU image or die `img` (module docs); `None` when `img` holds no DSP
/// region to read.
#[must_use]
pub fn report(img: &[u8], d: &DspImage) -> Option<DspReport> {
    let flash = Flash::of(img).ok()?;
    let program = Program::new(flash, &d.boot.sections);
    let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
    let reach = descend(&program, &seeds, &Options::LEAD3);
    let lin = linear(&flash);
    let blocks = coverage(&flash, &reach, &lin);
    let code: BTreeSet<u32> = blocks
        .iter()
        .filter(|b| b.class == BlockClass::Code)
        .map(|b| b.start)
        .collect();
    let lin_code: Vec<_> = lin
        .iter()
        .filter(|(a, _)| code.contains(&(flash_of_program(*a) & !0x3FF)))
        .copied()
        .collect();
    let reached = census(&reach.in_flash_order());
    let linear = census(&lin_code);
    let isr_ctsi = isr_ctsi(&program, &d.vectors, 0);
    let status = status_census(&reach);
    let mdi = mdi(&reach).map(|m| {
        let calls = CallGraph::build(&program, &d.vectors, d.boot.init, d.boot.main);
        let ret_flash: BTreeSet<u32> = RET_PORTS
            .iter()
            .filter_map(|p| reached.ports.get(p))
            .flat_map(|u| u.sites.iter().copied())
            .collect();
        let ret_writes = reach
            .sites
            .iter()
            .filter(|(_, s)| ret_flash.contains(&s.flash))
            .map(|(a, _)| *a)
            .collect();
        MdiReport {
            mdi: m,
            calls,
            ret_writes,
        }
    });
    Some(DspReport {
        reach,
        blocks,
        reached,
        linear,
        isr_ctsi,
        status,
        mdi,
    })
}
