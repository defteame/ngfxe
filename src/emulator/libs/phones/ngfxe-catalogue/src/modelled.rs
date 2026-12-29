// SPDX-License-Identifier: MPL-2.0

//! What this build can model. A board resolves only when a crate of an enabled family covers every kind it fits (each
//! node's SoC line and die, its cores, its DSPs' megacells and cores, its companions' lineages and their setup, the
//! models its parts name, a band it transmits in) and the machine holds as many nodes as it has (one on every
//! registered board). **A DSP is judged by its megacell and its core** ([`crate::dsp::dsp_core_runs`]): does a crate
//! build the megacell, and does a core crate run the core? Never "is there an HLE for it?". A DSP slot the build
//! declares `Null` is the exception ([`modelled_with`]): its core is held in reset, so nothing runs it (its megacell is
//! still built). A node its pairing declares absent is another: nothing has to cover it, and it still counts among the
//! machine's nodes. The later families' kinds are `ngfxe-desc` vocabulary no crate covers, so a board that fits one is
//! refused with the reason, never resolved with a part ignored.
//!
//! **Capabilities are data**: each family declares its [`Capabilities`] beside its products, and a board is judged
//! against the [`Union`] of a catalogue's families, so a kind two families share (the ARM7TDMI of the UPP and MAD lines)
//! is covered by either; nothing here names a family, its crates or its feature. **Enabled** means in the catalogue:
//! [`crate::CATALOGUE`] holds the families whose features are on, a test's catalogue the ones it is built with. A die of
//! a modelled line with no revision row in a node crate is refused ([`Capabilities::silicon`]), never built as another
//! die of its line.

use alloc::format;
use alloc::string::String;

use alloc::vec::Vec;

use ngfxe_desc::{
    Band, Board, Capabilities, CompanionLineage, CompanionSetup, CoreKind, DspInterface, DspKind, Endian, Fact, Family,
    MegacellKind, ModelKey, Node, PartRef, ProcedureId, Product, RadioSystem, SocKind,
};

use crate::dsp::dsp_core_runs;

/// **The union of the enabled families' capabilities**: a kind is covered when any family of the catalogue covers it.
/// [`crate::Catalogue::capabilities`] makes it; a catalogue with no family covers nothing.
#[derive(Clone, Copy, Debug)]
pub struct Union<'r> {
    families: &'r [&'static Family],
}

impl<'r> Union<'r> {
    /// The union over `families`.
    #[must_use]
    pub const fn of(families: &'r [&'static Family]) -> Union<'r> {
        Union { families }
    }

    /// Whether any family's capabilities satisfy `f`.
    fn any(&self, f: impl Fn(&Capabilities) -> bool) -> bool {
        self.families.iter().any(|fam| f(&fam.capabilities))
    }

    /// Whether a node crate builds the SoC line.
    #[must_use]
    pub fn soc(&self, s: SocKind) -> bool {
        self.any(|c| c.socs.contains(&s))
    }

    /// Whether a node crate has a revision row for the die `id` ([`Capabilities::silicon`]).
    #[must_use]
    pub fn silicon(&self, id: &str) -> bool {
        self.any(|c| c.silicon.contains(&id))
    }

    /// Whether a core crate runs the core in the byte order.
    #[must_use]
    pub fn core(&self, k: CoreKind, e: Endian) -> bool {
        self.any(|c| c.cores.contains(&(k, e)))
    }

    /// Whether a crate builds the DSP megacell.
    #[must_use]
    pub fn megacell(&self, k: MegacellKind) -> bool {
        self.any(|c| c.megacells.contains(&k))
    }

    /// Whether a core crate runs the DSP core type.
    #[must_use]
    pub fn dsp(&self, k: DspKind) -> bool {
        self.any(|c| c.dsps.contains(&k))
    }

    /// Whether a stand-in is compiled into the DSP slots of the line's nodes whose DSPs have `interface`.
    #[must_use]
    pub fn stand_in(&self, soc: SocKind, interface: DspInterface) -> bool {
        self.any(|c| c.stand_ins.contains(&(soc, interface)))
    }

    /// Whether a PMIC model covers the companion lineage.
    #[must_use]
    pub fn companion(&self, l: CompanionLineage) -> bool {
        self.any(|c| c.companions.contains(&l))
    }

    /// Whether a node crate runs the line's battery pack as a cell that starts at a given charge
    /// ([`Capabilities::battery_charge`]).
    #[must_use]
    pub fn battery_charge(&self, s: SocKind) -> bool {
        self.any(|c| c.battery_charge.contains(&s))
    }

    /// Whether this build has a model for the model key.
    #[must_use]
    pub fn model(&self, key: ModelKey) -> bool {
        self.any(|c| c.models.contains(&key))
    }

    /// Whether a radio model tunes the band.
    #[must_use]
    pub fn band(&self, b: Band) -> bool {
        self.any(|c| c.bands.contains(&b))
    }

    /// Whether a factory step lays the procedure.
    #[must_use]
    pub fn procedure(&self, p: ProcedureId) -> bool {
        self.any(|c| c.procedures.contains(&p))
    }

    /// The most nodes a machine holds: the most any family's crates build.
    #[must_use]
    pub fn max_nodes(&self) -> usize {
        self.families
            .iter()
            .map(|f| usize::from(f.capabilities.max_nodes))
            .max()
            .unwrap_or(0)
    }
}

/// A count of nodes in words: "none", "one", "two", else its digits.
fn nodes_in_words(n: usize) -> String {
    match n {
        0 => String::from("none"),
        1 => String::from("one"),
        2 => String::from("two"),
        n => format!("{n}"),
    }
}

/// Each part of `node` that names a model, as (what it is, its name, its model key). The part kind decides whether it
/// names one; a companion's register model is judged with its lineage.
pub(crate) fn part_models(node: &Node) -> Vec<(&'static str, &'static str, &'static Fact<ModelKey>)> {
    let mut out = Vec::new();
    for part in node.parts {
        for p in part.fit.parts() {
            match p {
                PartRef::Panel(x) => out.push(("display", x.id, &x.model)),
                PartRef::CameraHwa(x) => out.push(("camera accelerator", x.id, &x.model)),
                PartRef::Nand(x) => out.push(("NAND part", x.title, &x.model)),
                PartRef::Rf(x) => out.push(("RF die", x.name, &x.model)),
                PartRef::Eeprom(x) => out.push(("EEPROM", x.title, &x.model)),
                PartRef::Codec(x) => out.push(("codec", x.name, &x.model)),
                PartRef::Charger(x) => out.push(("charging switch", x.name, &x.model)),
                PartRef::Compass(x) => out.push(("compass", x.name, &x.model)),
                PartRef::Bluetooth(x) => out.push(("Bluetooth chip", x.name, &x.model)),
                PartRef::Wlan(x) => out.push(("wireless network's controller", x.name, &x.model)),
                PartRef::CurrentGauge(x) => out.push(("current gauge", x.name, &x.model)),
                PartRef::UsbTransceiver(x) => out.push(("USB transceiver", x.name, &x.model)),
                PartRef::UsbController(x) => out.push(("USB controller", x.name, &x.model)),
                PartRef::Amplifier(x) => out.push(("loudspeaker amplifier", x.name, &x.model)),
                PartRef::KeyController(x) => out.push(("keyboard controller", x.name, &x.model)),
                PartRef::TouchController(x) => out.push(("touch controller", x.name, &x.model)),
                PartRef::Mem(_)
                | PartRef::CameraModule(_)
                | PartRef::Ir(_)
                | PartRef::Fm(_)
                | PartRef::MmcInterface(_)
                | PartRef::UsbSupply(_)
                | PartRef::HallSwitch(_)
                | PartRef::Resistor(_) => {}
            }
        }
    }
    out
}

/// Why one node cannot run in this build, if it cannot; `without` lists the DSP slot paths the build declares `Null`.
fn node_modelled(caps: Union<'_>, node: &Node, without: &[String]) -> Result<(), String> {
    let s = node.silicon;
    if !caps.soc(s.soc) {
        return Err(format!(
            "its node '{}' is {} silicon ({}), and no node crate models that SoC line",
            node.id,
            s.soc.name(),
            s.id
        ));
    }
    if !caps.silicon(s.id) {
        return Err(format!(
            "its node '{}' is {} silicon, and its die {} has no block revision in this build",
            node.id,
            s.soc.name(),
            s.id
        ));
    }
    for c in s.cores {
        let Some(kind) = c.kind.value() else {
            return Err(format!(
                "silicon {} carries a core of unknown kind, which no core crate can run",
                s.id
            ));
        };
        let (article, name) = (kind.article(), kind.name());
        let Some(endian) = c.endian.value() else {
            return Err(format!(
                "silicon {} carries {article} {name} core of unknown byte order, which no core crate can run",
                s.id
            ));
        };
        if !caps.core(kind, endian) {
            return Err(format!(
                "silicon {} carries {article} {name} ({}) core, and no core crate runs it",
                s.id,
                endian.name()
            ));
        }
    }
    for d in s.dsps {
        let unbuilt = match d.body.megacell() {
            None => Some("its megacell is not read, so no crate can build it"),
            Some(m) if !caps.megacell(m) => Some("no crate builds that megacell"),
            Some(_) => None,
        };
        if let Some(why) = unbuilt {
            return Err(format!("silicon {} carries a DSP '{}', and {why}", s.id, d.id));
        }
        // a slot the build declares `Null` holds its core in reset: no core crate has to run it
        let path = format!("{}.{}", node.id, d.id);
        if without.contains(&path) {
            continue;
        }
        let Some(kind) = d.kind.value() else {
            return Err(format!(
                "silicon {} carries a DSP of unknown kind, which no core crate can run",
                s.id
            ));
        };
        if let Err(why) = dsp_core_runs(caps, kind) {
            return Err(format!("silicon {} carries a {} DSP, and {why}", s.id, kind.name()));
        }
    }
    for c in node.companions {
        let lineage = c.part.facts.lineage();
        if !caps.companion(lineage) {
            return Err(format!(
                "its node '{}' fits companion {} of the {} family, and this build has no PMIC model for that family",
                node.id,
                c.part.id,
                lineage.name()
            ));
        }
        if let Some(key) = c.part.model.value().filter(|k| !caps.model(*k)) {
            return Err(format!(
                "its node '{}' fits companion {}, whose register model '{}' this build lacks",
                node.id, c.part.id, key.0
            ));
        }
        match c.setup {
            CompanionSetup::Uem(_) => {}
            CompanionSetup::Unrecorded(_) => {
                return Err(format!(
                    "its setup of companion {} is not recorded, so no model can be configured",
                    c.part.id
                ));
            }
        }
    }
    for (what, name, model) in part_models(node) {
        if let Some(key) = model.value().filter(|k| !caps.model(*k)) {
            return Err(format!(
                "its node '{}' fits the {what} {name}, whose model '{}' this build lacks",
                node.id, key.0
            ));
        }
    }
    Ok(())
}

/// Whether this build can model `board`, against the enabled families' capabilities ([`crate::CATALOGUE`]'s); `Err`
/// carries the reason in the resolver's words (`"board rm86 (…) cannot run in this build: its node 'rap' is RAP silicon
/// (rapgsm-v1.1), and no node crate models that SoC line"`). Nodes are judged in board order and the first reason
/// given; then the board's bands, one of which a radio model must tune when they are recorded; a board with more nodes
/// than the machine holds is refused even if each node could run. [`crate::Catalogue::modelled`] judges against another
/// catalogue's families.
pub fn modelled(board: &Board) -> Result<(), String> {
    crate::CATALOGUE.modelled(board)
}

/// [`modelled`] for a build that runs `without` what it lists ([`crate::dsp::declared_without`]): a DSP slot (its path,
/// `<node id>.<agent>`) declared `Null`, whose core is held in reset, so that no core crate has to run its kind; a node
/// (its id) declared absent, of which nothing has to be covered. An absent node counts among the machine's all the
/// same.
pub fn modelled_with(board: &Board, without: &[String]) -> Result<(), String> {
    crate::CATALOGUE.modelled_with(board, without)
}

/// [`modelled_with`] against `caps`; [`crate::Catalogue::modelled_with`] passes its own families'.
pub(crate) fn judge(caps: Union<'_>, board: &Board, without: &[String]) -> Result<(), String> {
    let refuse = |why: String| format!("board {} ({}) cannot run in this build: {why}", board.id, board.title);
    for node in board.nodes.iter().filter(|n| !without.iter().any(|w| w == n.id)) {
        node_modelled(caps, node, without).map_err(refuse)?;
    }
    let untuned = board
        .bands
        .value()
        .filter(|b| !b.is_empty() && !b.iter().any(|b| caps.band(*b)));
    if let Some(bands) = untuned {
        let mut names = String::new();
        for (i, b) in bands.iter().enumerate() {
            if i > 0 {
                names.push_str(", ");
            }
            names.push_str(b.name());
        }
        return Err(refuse(format!(
            "it transmits in {names}, and this build has no radio model for any of them"
        )));
    }
    if board.nodes.len() > caps.max_nodes() {
        let mut ids = String::new();
        for (i, n) in board.nodes.iter().enumerate() {
            if i > 0 {
                ids.push_str(", ");
            }
            ids.push_str(n.id);
        }
        return Err(refuse(format!(
            "it has {} nodes ({ids}), and this build runs at most {}",
            board.nodes.len(),
            nodes_in_words(caps.max_nodes())
        )));
    }
    Ok(())
}

/// What the emulated network serves a radio system as (`ngfxe-vnet`: a GSM cell with GPRS data; no EGPRS coding, UTRAN,
/// CDMA or TDMA): `Some(itself)`, `Some(another)` when served only in part, `None` when not at all.
pub const fn world_serves(s: RadioSystem) -> Option<RadioSystem> {
    match s {
        RadioSystem::Gsm | RadioSystem::Gprs => Some(s),
        RadioSystem::Egprs => Some(RadioSystem::Gprs),
        RadioSystem::Wcdma => Some(RadioSystem::Gsm),
        RadioSystem::CdmaIs95 | RadioSystem::TdmaIs136 | RadioSystem::Amps => None,
    }
}

/// Whether the emulated network can serve `product`: `Ok` with the systems it serves only in part, each with what it
/// serves it as (RH-20's EGPRS as GPRS), when it serves at least one of the product's radio systems; `Err` in the
/// resolver's words when it serves none (a CDMA or TDMA phone is never booted into GSM). A product whose systems are
/// not recorded is not refused.
pub fn radio(product: &Product) -> Result<Vec<(RadioSystem, RadioSystem)>, String> {
    let systems: &[RadioSystem] = match product.radio {
        Fact::Unknown(_) => return Ok(Vec::new()),
        _ => product.radio.value().unwrap_or(&[]),
    };
    let mut degraded = Vec::new();
    let mut any = systems.is_empty();
    for s in systems {
        match world_serves(*s) {
            Some(t) if t == *s => any = true,
            Some(t) => {
                // served in part: it counts only when the system it falls back to is the product's own
                any |= systems.contains(&t);
                degraded.push((*s, t));
            }
            None => {}
        }
    }
    if any {
        Ok(degraded)
    } else {
        let mut names = String::new();
        for (i, s) in systems.iter().enumerate() {
            if i > 0 {
                names.push_str(", ");
            }
            names.push_str(s.name());
        }
        Err(format!(
            "product {} cannot run in this build: it uses {names}, and the emulated network is GSM with GPRS only",
            product.designator
        ))
    }
}
