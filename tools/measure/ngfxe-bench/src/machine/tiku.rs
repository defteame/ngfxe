// SPDX-License-Identifier: MPL-2.0

//! The TIKU machine a class runs (the feature `tiku`): a TIKU die opened as `ngfxe run --flash DIE` opens it (the TIKU
//! opener's raw lay, the board's other media from the files beside the die, the node's run options quiet), with the
//! options identity and the identity list the session gives that machine, so the held states `ngfxe run` makes restore
//! here. The TIKU node runs both DSPs on their own code natively, whatever `--dsp` says (its classes name `--dsp lle`,
//! so they are reported with LLE mode's); it camps on the default cell, and the UPP's machine options (`--net`,
//! `--camera`) and speed switches name nothing on it.

use std::path::Path;

use ngfxe_assembly::config::UppOptions;
use ngfxe_assembly::{AnyNode, Assembled, NodeKnobs, assemble};
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::LaidMedium;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_proto::options::{DspChoice, JedecId, SessionOptions};
use ngfxe_emu_session::open::dct4::{Signatures, Spec};
use ngfxe_emu_session::open::{media, tiku};
use ngfxe_emu_session::{IdentityFacts, identity_list, mode_identities};

use super::Opts;

/// Whether `die` is a TIKU image (the TIKU opener's reading).
#[must_use]
pub(crate) fn reads_as(die: &[u8]) -> bool {
    tiku::reads_as(die)
}

/// The board's other media of the die at `die` (its boot medium left out), each read from the file beside it named
/// by its slot (`final.nand` beside `final.nor`), as the session lays them; a missing file is left to the node, which
/// lays the medium erased, as the session does.
///
/// # Errors
///
/// A file beside the die that is there and cannot be read.
fn beside(die: &Path, node: &ResolvedNode) -> Result<Vec<LaidMedium>, String> {
    let boot = ngfxe_assembly::boot_medium(node).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for m in ngfxe_desc::media::of(node.node).filter(|m| m.name != boot) {
        let path = media::beside(&die.display().to_string(), m.name);
        if Path::new(&path).is_file() {
            let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
            out.push(LaidMedium {
                slot: m.name,
                bytes: bytes.into_boxed_slice(),
            });
        }
    }
    Ok(out)
}

/// The TIKU machine `o` asks for on `die`, before a snapshot is restored (`restoring`: the die hashed, as the session
/// does when a snapshot is read or written).
///
/// # Errors
///
/// An option the TIKU node does not take, the opener's or the assembly's refusal.
pub(crate) fn assemble_tiku(die: &[u8], o: &Opts, restoring: bool) -> Result<Box<Assembled>, String> {
    if o.net.is_some() || o.camera.is_some() {
        return Err(String::from(
            "--net and --camera: a TIKU machine here camps on the default cell and has no camera",
        ));
    }
    let spec = Spec::flash("final.nor", die);
    let res = tiku::resolve(&spec, None).map_err(|e| e.to_string())?;
    let mut opened = tiku::lay(res, &spec, Signatures::default()).map_err(|e| e.to_string())?;
    let r = &opened.resolution.resolved;
    let node = ResolvedNode {
        board: r.board,
        node: r.node,
    };
    let soc = r.node.silicon.soc;
    // the die's file, as `run` resolved the build (a file, or the build's die in the cache)
    if let Some(p) = o
        .build
        .as_deref()
        .and_then(|b| ngfxe_testkit::corpus::die_or_file(b).ok())
    {
        opened.media.media.extend(beside(&p, &node)?);
    }
    let mut req = opened.request();
    req.die_hash = restoring || o.snap_out.is_some();
    let mut knobs = UppOptions::default();
    knobs.run.quiet = true;
    req.knobs = NodeKnobs::of_line(soc, knobs);
    let mut a = assemble(req).map(Box::new).map_err(|e| e.to_string())?;
    // the node's own speed switches
    let _ = a
        .machine
        .step_node_mut()
        .set_speed(ngfxe_node_tiku::levers::DSP_SAMPLE, !o.no_dsp_sample);
    // the options identity `ngfxe run --dsp lle` gives this machine, its defaults' spellings over the board's facts (a
    // TIKU machine has no hash of its own), and the identity list a snapshot carries
    let facts = IdentityFacts {
        first_panel: a.facts.panels.first().copied(),
        jedec: JedecId {
            mfr: u32::from(a.facts.nor_jedec.mfr),
            dev: u32::from(a.facts.nor_jedec.dev),
            ext: u32::from(a.facts.nor_jedec.ext),
        },
    };
    let lle = DspChoice::Lle;
    a.id.options = mode_identities(&SessionOptions::default(), &facts)
        .iter()
        .find(|(m, _)| *m == lle.name())
        .map(|(_, c)| *c)
        .ok_or("the options identity in LLE mode")?;
    let list = identity_list(&a.id, &lle, a.behaviour());
    a.machine.set_identity(list);
    Ok(a)
}

/// A TIKU machine's own counts as they stand (the core's and the cores' since power-on): the MCU's instructions, each
/// DSP's instructions retired, and the bus accesses of the MCU's space (read, written, faulting) — `None` for any other
/// node.
#[must_use]
pub(crate) fn counts(a: &Assembled) -> Option<([u64; 3], [u64; 3])> {
    let AnyNode::Tiku(n) = a.machine.nodes().first()? else {
        return None;
    };
    let mcu = n.core().counts().steps;
    let dsp = n
        .dsp_agents()
        .map_or([0, 0], |g| [g[0].agent.core().instret(), g[1].agent.core().instret()]);
    let v = n.fab().view.counters();
    Some(([mcu, dsp[0], dsp[1]], [v.n_reads, v.n_writes, v.n_unmapped]))
}
