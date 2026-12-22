// SPDX-License-Identifier: MPL-2.0

//! The DSP implementation as firmware data, per DSP slot path (`docs/architecture/processors-and-dsp.md#the-dsp-slot`).
//!
//! - **Slots** ([`slots`]) are named `<node id>.<agent>` (`upp.dsp`, `tiku.cdsp`, `tiku.adsp`, `cmt.dsp`, `ape.dsp`);
//!   [`find`] also takes a bare agent id that is unique on the board.
//! - **The default** ([`default_of`]) is the build's override, else its pairing's rule, else the DSP's own code (LLE is
//!   the truth; a build nothing pairs is unverified). No registered build overrides it.
//! - **The record** ([`recorded_of`]) is what a verified build's goldens and dies were recorded on: the HLE for the six
//!   tested builds, the DSP's own code for every later one. The stand-in is offered only where a build was recorded on
//!   it, and never runs a program it has not admitted ([`NOT_ADMITTED`]).
//! - **The offer** ([`offered`]) comes from the enabled families' capabilities, never a family's feature. `Replay` and
//!   `Shadow` are instruments a session is told to run, never offered and never a default.
//! - **A declared `Null`** ([`declared_null`]) holds the DSP's core in reset with the megacell's peripherals live. The
//!   board resolves though no core crate runs the DSP's kind; the known-limitations row `dsp-null` covers the loss
//!   (held by `cargo xtask check-debt`).
//!
//! The session resolves the slots into its one `DspChoice` at the edge (`ngfxe_emu_session::dsp`); saved options carry
//! no choice per slot.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{
    Board, Build, CodeId, DspDefaults, DspFacts, DspImpl, DspKind, DspProgramHome, DspRom, FirmwarePairing, Node,
    PmSource, Product,
};

use crate::catalogue::Catalogue;
use crate::modelled::Union;

/// One DSP slot of a board.
#[derive(Clone, Debug)]
pub struct Slot {
    /// Its path, `<node id>.<agent>`.
    pub path: String,
    /// The node it is in.
    pub node: &'static Node,
    /// The DSP's facts on the node's die.
    pub dsp: &'static DspFacts,
}

impl Slot {
    /// Its agent id (the DSP's id on its die).
    pub fn agent(&self) -> &'static str {
        self.dsp.id
    }
}

/// The DSPs a node carries: its die's.
fn dsps_of(node: &'static Node) -> &'static [DspFacts] {
    node.silicon.dsps
}

/// Every DSP slot of `board`, in its nodes' order and each node's DSP order.
pub fn slots(board: &Board) -> Vec<Slot> {
    let mut out = Vec::new();
    for node in board.nodes.iter().copied() {
        for dsp in dsps_of(node) {
            out.push(Slot {
                path: format!("{}.{}", node.id, dsp.id),
                node,
                dsp,
            });
        }
    }
    out
}

/// The slots of the nodes a build under `pairing` runs: `board`'s ([`slots`]), without those of the nodes the pairing
/// declares absent ([`FirmwarePairing::absent`]).
pub fn slots_run(board: &Board, pairing: Option<&FirmwarePairing>) -> Vec<Slot> {
    let absent = pairing.map_or(&[][..], |p| p.absent);
    let mut out = slots(board);
    out.retain(|s| !absent.contains(&s.node.id));
    out
}

/// The slot `name` names among `slots`: by its whole path, or by its bare agent id where one slot alone carries it.
/// `Err` fit to show (`"board ra2-r1 has 2 DSP slots named 'dsp' (cmt.dsp, ape.dsp): say which by its path"`).
pub fn find<'s>(board: &Board, slots: &'s [Slot], name: &str) -> Result<&'s Slot, String> {
    if let Some(s) = slots.iter().find(|s| s.path == name) {
        return Ok(s);
    }
    let list = |v: &[&Slot]| v.iter().map(|s| s.path.as_str()).collect::<Vec<_>>().join(", ");
    let bare: Vec<&Slot> = slots.iter().filter(|s| s.agent() == name).collect();
    match bare.as_slice() {
        [one] => Ok(one),
        [] => {
            let all: Vec<&Slot> = slots.iter().collect();
            Err(if all.is_empty() {
                format!("board {} has no DSP slot, so none is named '{name}'", board.id)
            } else {
                format!(
                    "board {} has no DSP slot '{name}': its DSP slots are {}",
                    board.id,
                    list(&all)
                )
            })
        }
        many => Err(format!(
            "board {} has {} DSP slots named '{name}' ({}): say which by its path",
            board.id,
            many.len(),
            list(many)
        )),
    }
}

/// The values `named` gives the slots of `board` (`--dsp cmt.dsp=lle,ape.dsp=null`), each by a slot name ([`find`]),
/// as one value per slot of `slots` in order; `None` for a slot not named (it runs its default). Generic over the
/// value; the session's is its `DspChoice`. `Err` fit to show after `--dsp`: a name no slot has, a bare id two slots
/// carry, a slot given twice.
pub fn assign<T: Clone>(board: &Board, slots: &[Slot], named: &[(String, T)]) -> Result<Vec<Option<T>>, String> {
    let mut out: Vec<Option<T>> = alloc::vec![None; slots.len()];
    for (name, value) in named {
        let slot = find(board, slots, name)?;
        let at = slots.iter().position(|s| s.path == slot.path);
        match at.and_then(|k| out.get_mut(k)) {
            Some(x) if x.is_some() => {
                return Err(format!("slot {} is given twice ('{name}' names it too)", slot.path));
            }
            Some(x) => *x = Some(value.clone()),
            None => return Err(format!("slot {} is not one of board {}'s", slot.path, board.id)),
        }
    }
    Ok(out)
}

/// What `slot` runs when a session is told nothing: the build's override, else its pairing's rule, else the DSP's own
/// code.
pub fn default_of(slot: &Slot, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> DspImpl {
    build
        .and_then(|b| b.dsp)
        .and_then(|d| d.slot(&slot.path))
        .or_else(|| pairing.and_then(|p| p.dsp.slot(&slot.path)))
        .unwrap_or(DspImpl::Lle)
}

/// Every slot `board` runs under `pairing` ([`slots_run`]) with its default ([`default_of`]).
pub fn defaults(board: &Board, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> Vec<(Slot, DspImpl)> {
    slots_run(board, pairing)
        .into_iter()
        .map(|s| {
            let d = default_of(&s, build, pairing);
            (s, d)
        })
        .collect()
}

/// What `slot` runs where `build`'s goldens and dies are made (the factory, the scenario runner, the A/B, the tests):
/// what its verification recorded them on ([`Build::recorded_dsp`]), else its default ([`default_of`]; an unverified
/// build has no recorded golden).
pub fn recorded_of(slot: &Slot, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> DspImpl {
    build
        .and_then(Build::recorded_dsp)
        .and_then(|d| d.slot(&slot.path))
        .unwrap_or_else(|| default_of(slot, build, pairing))
}

/// What a run passes after `--dsp` to run `build` on `board` as its goldens were recorded ([`recorded_of`]): `hle`
/// where every slot was recorded on the stand-in, else `SLOT=IMPL[,…]` for the slots whose record is not their
/// default. `None` where every slot's default is its record.
pub fn recorded_request(board: &Board, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> Option<String> {
    let all = slots(board);
    let differ: Vec<(&Slot, DspImpl)> = all
        .iter()
        .map(|s| (s, recorded_of(s, build, pairing)))
        .filter(|(s, r)| *r != default_of(s, build, pairing))
        .collect();
    let (first, rest) = differ.split_first()?;
    if differ.len() == all.len() && rest.iter().all(|(_, r)| *r == first.1) {
        return Some(first.1.name().to_owned());
    }
    Some(
        differ
            .iter()
            .map(|(s, r)| format!("{}={}", s.path, r.name()))
            .collect::<Vec<_>>()
            .join(","),
    )
}

/// [`recorded_request`] for the registered build a die id names (`rh20-0408`, `rh20-0408-bare`, a variant's), on its
/// reference die's board under its own pairing; `None` for an id the catalogue does not hold, a build without pins, or
/// one that needs no `--dsp`.
pub fn recorded_request_of(die: &str) -> Option<String> {
    let (id, _) = crate::ids::parse_die_id(die);
    let (product, build) = crate::CATALOGUE.build(id)?;
    let pins = build.pins?;
    recorded_request(pins.board, Some(build), product.pairing_of(build))
}

/// The refusal of the stand-in, asked for by name, on a program it has not admitted
/// (`docs/architecture/processors-and-dsp.md#which-runs-by-default`): it never runs on a program no conformance run
/// measured it on, and is never silently replaced by the DSP's own code. The session refuses with this text (naming
/// the slot where the board has more than one), and a die's note ([`limit_note`]) includes it.
pub const NOT_ADMITTED: &str = "this DSP program has not been admitted for the stand-in; it runs emulated";

/// The DSP implementations the die `die` (a registered build's `<build>` or `<build>-bare`) runs fully with (it reaches
/// the network and meets the scenario goldens), as its package rule states for the source it is laid from
/// (`PackageRule::pm_sources`); `None` where nothing is stated.
#[must_use]
pub fn runs_fully_with(die: &str) -> Option<&'static [DspImpl]> {
    let (p, b, source) = die_of(die)?;
    stated_for(p, b, source)
}

/// The registered build the die id `die` names, with its product, and the source the id spells.
fn die_of(die: &str) -> Option<(&'static Product, &'static Build, PmSource)> {
    let (build, source) = crate::ids::parse_die_id(die);
    let (p, b) = crate::CATALOGUE.build(build)?;
    Some((p, b, source))
}

/// [`runs_fully_with`] for the die of `p`'s build `b` that a die id of `source` names.
fn stated_for(p: &Product, b: &Build, source: PmSource) -> Option<&'static [DspImpl]> {
    let (_, rule) = p.package_of(b)?;
    rule.runs_fully_with(laid_from(b, source))
}

/// What the die of `build` that a die id of `source` names is laid from: that source, except that a build whose pins
/// name no product file has one die, laid without one ([`PmSource::Bare`]), under either id.
fn laid_from(build: &Build, source: PmSource) -> PmSource {
    if build.laid_without_product_file() {
        PmSource::Bare
    } else {
        source
    }
}

/// The note a host shows once for die `die` run with `dsp` where its package rule says it does not run fully so
/// ([`runs_fully_with`]): what works and what does not; `None` where it runs fully or nothing is stated. The
/// stand-in on a program it has not admitted ([`crate::support::dsp_offer`]) is refused, not run, and the note says so
/// ([`NOT_ADMITTED`]).
#[must_use]
pub fn limit_note(die: &str, dsp: DspImpl) -> Option<String> {
    let (p, b, source) = die_of(die)?;
    let ok = stated_for(p, b, source)?;
    if ok.contains(&dsp) {
        return None;
    }
    let laid = match laid_from(b, source) {
        PmSource::Bare => "laid without a product file",
        PmSource::ProductFile => "laid from its product file",
    };
    let with: Vec<String> = ok.iter().map(|d| format!("--dsp {}", d.name())).collect();
    let offered = b
        .pins
        .map(|pins| crate::support::dsp_offer(&crate::CATALOGUE, Some(b), p.pairing_of(b), pins.board));
    if dsp == DspImpl::Hle && offered.is_some_and(|o| !o.iter().any(|d| d == dsp.name())) {
        return Some(format!(
            "{die}: {laid}, it runs fully with {}; --dsp hle is refused: {NOT_ADMITTED}",
            with.join(" or ")
        ));
    }
    Some(format!(
        "{die}: {laid}, it runs fully with {}; with --dsp {} it starts and runs but does not reach the network",
        with.join(" or "),
        dsp.name()
    ))
}

/// The paths of the slots a build declares `Null`, by its own override or, where that names no slot, its pairing's
/// rule: the DSPs whose cores it holds in reset. The pairing is the one the build runs under: the resolver's (chosen by
/// board or hint, never the first a designator finds), or for a product's build its own pairing of the build's image
/// ([`Product::pairing_of`]).
pub fn declared_null(board: &Board, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> Vec<String> {
    defaults(board, build, pairing)
        .into_iter()
        .filter(|(_, d)| *d == DspImpl::Null)
        .map(|(s, _)| s.path)
        .collect()
}

/// What a build under `pairing` declares it runs without on `board`: the slots declared `Null` ([`declared_null`]), and
/// the nodes declared absent ([`FirmwarePairing::absent`]). The judge asks no crate to cover them
/// ([`Catalogue::modelled_with`]).
pub fn declared_without(board: &Board, build: Option<&Build>, pairing: Option<&FirmwarePairing>) -> Vec<String> {
    let mut out = declared_null(board, build, pairing);
    out.extend(pairing.into_iter().flat_map(|p| p.absent).map(|id| String::from(*id)));
    out
}

/// The nodes of `board` a pairing of `catalogue` declares absent, by their ids: none on a board every node of which a
/// build runs.
pub fn absent_on(catalogue: &Catalogue, board: &Board) -> Vec<&'static str> {
    absent_nodes(catalogue)
        .into_iter()
        .filter_map(|(b, node)| (b == board.id).then_some(node))
        .collect()
}

/// Every node a pairing of `catalogue` declares absent, as `(board id, node id)`: what the known-limitations row
/// `node-absent` covers (`cargo xtask check-debt`).
pub fn absent_nodes(catalogue: &Catalogue) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for (_, p) in catalogue.pairings() {
        for row in p.boards.iter().flat_map(|b| p.absent.iter().map(|id| (b.id, *id))) {
            if !out.contains(&row) {
                out.push(row);
            }
        }
    }
    out
}

/// Whether a core crate of the families `caps` unions runs a DSP core type: the question the catalogue asks of a DSP,
/// never whether an HLE covers it. A family's [`Capabilities::dsps`](ngfxe_desc::Capabilities) declares it (`upp`'s:
/// `ngfxe-cpu-c55x`'s Lead3 phase 2+).
///
/// # Errors
///
/// The refusal's text when none runs it.
pub fn dsp_core_runs(caps: Union<'_>, kind: DspKind) -> Result<(), &'static str> {
    if caps.dsp(kind) {
        Ok(())
    } else {
        Err("no core crate runs it")
    }
}

/// Whether a stand-in is compiled in for `slot`: an enabled family of `caps` declares one for its node's line at its
/// DSP's interface ([`Capabilities::stand_ins`](ngfxe_desc::Capabilities)). Only `upp` does: the UPP line's
/// `ngfxe-dsp-hle-mdi` in `ngfxe-node-upp`'s slot, the one exception to `docs/decisions.md#lle-is-the-truth`.
fn stand_in(caps: Union<'_>, slot: &Slot) -> bool {
    slot.dsp
        .interface
        .value()
        .is_some_and(|i| caps.stand_in(slot.node.silicon.soc, i))
}

/// Whether the stand-in compiled into a build was measured on a DSP program. The node crate's HLE answers through the
/// assembly (the catalogue sees no model); a build without one answers `false`.
pub type HleKnows<'a> = &'a dyn Fn(&Slot, &CodeId) -> bool;

/// A stand-in that knows no program: for a build without one, and for a reader that asks only what the descriptors
/// say.
pub fn no_hle(_: &Slot, _: &CodeId) -> bool {
    false
}

/// The program a build's image holds for `slot`, where it is recorded.
pub fn program_of(slot: &Slot, build: Option<&Build>) -> Option<CodeId> {
    build?
        .dsp_programs
        .iter()
        .find(|p| p.slot.0 == slot.path)
        .and_then(|p| p.code.value())
}

/// The key a person supplies `slot`'s ROM under (`<slot path>.rom`, `mad.dsp.rom`; an on-die medium no package
/// carries), where the slot's program lives in a ROM on the die: the ROM is its program ([`DspRom::Program`]), or its
/// program is uploaded beside one ([`DspProgramHome::UploadedBesideRom`]). `None` where a build carries the program
/// (every UPP board) or the die's facts say neither.
pub fn rom_medium(slot: &Slot) -> Option<String> {
    let in_rom = matches!(slot.dsp.rom.value(), Some(DspRom::Program { .. }))
        || slot.dsp.program.value() == Some(DspProgramHome::UploadedBesideRom);
    in_rom.then(|| format!("{}.rom", slot.path))
}

/// What `slot` can run in the build whose families `caps` unions (this build's: `CATALOGUE.capabilities()`), for
/// `build` and the media the person supplied (`media`, keyed `<node>.<slot>`), in launcher order: the DSP's own code
/// when a core crate runs the slot's kind and, where its program lives in an on-die ROM, that ROM is among `media`
/// ([`rom_medium`]; a mask ROM runs only from the person's own dump); the stand-in when one is compiled in for the slot
/// and knows the build's program there; `Null` where the build declares it. An image no registered build names has no
/// recorded program, so it is offered no stand-in.
pub fn offered(
    caps: Union<'_>,
    slot: &Slot,
    build: Option<&Build>,
    pairing: Option<&FirmwarePairing>,
    knows: HleKnows<'_>,
    media: &[&str],
) -> Vec<DspImpl> {
    let mut out = Vec::new();
    let runs = slot.dsp.kind.value().is_some_and(|k| dsp_core_runs(caps, k).is_ok());
    let rom_supplied = rom_medium(slot).is_none_or(|rom| media.contains(&rom.as_str()));
    if runs && rom_supplied {
        out.push(DspImpl::Lle);
    }
    if stand_in(caps, slot) && program_of(slot, build).is_some_and(|c| knows(slot, &c)) {
        out.push(DspImpl::Hle);
    }
    if default_of(slot, build, pairing) == DspImpl::Null {
        out.push(DspImpl::Null);
    }
    out
}

/// Checks one [`DspDefaults`] against a board: every path names a slot of it, and every value is a default (the DSP's
/// own code, a stand-in or a declared `Null`), never an instrument.
fn check_defaults(what: &str, d: &DspDefaults, board: &Board, slots: &[Slot]) -> Result<(), String> {
    let value = |i: DspImpl, at: &str| match i {
        DspImpl::Lle | DspImpl::Hle | DspImpl::Null => Ok(()),
        DspImpl::Replay | DspImpl::Shadow => Err(format!(
            "{what}: {at} is {i:?}, an instrument a session is told to run, never a default"
        )),
    };
    match d {
        DspDefaults::All(i) => value(*i, "every slot"),
        DspDefaults::PerSlot(v) => {
            for (k, (path, i)) in v.iter().enumerate() {
                if !slots.iter().any(|s| s.path == path.0) {
                    return Err(format!(
                        "{what}: '{}' is no DSP slot of board {} (its slots: {})",
                        path.0,
                        board.id,
                        slots.iter().map(|s| s.path.as_str()).collect::<Vec<_>>().join(", ")
                    ));
                }
                if v.iter().take(k).any(|(p, _)| p.0 == path.0) {
                    return Err(format!("{what}: slot '{}' is named twice", path.0));
                }
                value(*i, path.0)?;
            }
            Ok(())
        }
    }
}

/// The boards a build of `product` may run on: its reference die's where that is the product's own, else its pairing's
/// ([`Product::pairing_of`]), else the product's (a twin runs its parent's builds on its own boards).
fn boards_of(product: &Product, build: &Build) -> Vec<&'static Board> {
    if let Some(p) = build.pins
        && product.boards.iter().any(|b| core::ptr::eq(*b, p.board))
    {
        return alloc::vec![p.board];
    }
    match product.pairing_of(build) {
        Some(f) if !f.boards.is_empty() => f.boards.to_vec(),
        _ => product.boards.to_vec(),
    }
}

/// The DSP data's rules over every product of `catalogue` (the tests run it over [`crate::CATALOGUE`] and the
/// sketches): a die's DSP ids are its own (none empty, none twice, none with a dot), so a board's slot paths are
/// unique; a pairing's rule, a build's override and a verified build's recorded DSP name slots of their boards and
/// state defaults, never instruments; a build's DSP programs name slots of its boards, each once (a shared build's on
/// every product sharing it, [`Product::shared_builds`]). `Err` names the first broken.
pub fn check(catalogue: &Catalogue) -> Result<(), String> {
    for board in catalogue.boards() {
        let s = slots(board);
        for (k, slot) in s.iter().enumerate() {
            let id = slot.dsp.id;
            if id.is_empty() || id.contains('.') {
                return Err(format!(
                    "board {}: node '{}' carries a DSP whose id '{id}' is empty or holds a dot",
                    board.id, slot.node.id
                ));
            }
            if s.iter().take(k).any(|o| o.path == slot.path) {
                return Err(format!("board {}: two DSP slots are named '{}'", board.id, slot.path));
            }
        }
    }
    for product in catalogue.products() {
        for pairing in product.pairings {
            for board in pairing.boards {
                check_defaults(
                    &format!("product {}'s pairing rule", product.designator),
                    &pairing.dsp,
                    board,
                    &slots(board),
                )?;
            }
        }
        for build in product.shared_builds() {
            for board in boards_of(product, build) {
                let s = slots(board);
                if let Some(d) = &build.dsp {
                    check_defaults(&format!("build {}'s DSP override", build.id), d, board, &s)?;
                }
                if let Some(d) = &build.recorded_dsp() {
                    check_defaults(&format!("build {}'s DSP of record", build.id), d, board, &s)?;
                }
                for (k, p) in build.dsp_programs.iter().enumerate() {
                    if !s.iter().any(|slot| slot.path == p.slot.0) {
                        return Err(format!(
                            "build {}: its DSP program's slot '{}' is no DSP slot of board {}",
                            build.id, p.slot.0, board.id
                        ));
                    }
                    if build.dsp_programs.iter().take(k).any(|o| o.slot.0 == p.slot.0) {
                        return Err(format!(
                            "build {}: two DSP programs are given for slot '{}'",
                            build.id, p.slot.0
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Every slot a registered build of `catalogue` declares `Null`, as `(build id, slot path)`, on each product that
/// shares the build, under that product's own pairing ([`Product::pairing_of`]): the slots the known-limitations row
/// `dsp-null` covers (`cargo xtask check-debt`).
pub fn null_slots(catalogue: &Catalogue) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for product in catalogue.products() {
        for build in product.shared_builds() {
            let pairing = product.pairing_of(build);
            for board in boards_of(product, build) {
                for path in declared_null(board, Some(build), pairing) {
                    if !out.iter().any(|(b, p)| *b == build.id && *p == path) {
                        out.push((build.id, path));
                    }
                }
            }
        }
    }
    out
}
