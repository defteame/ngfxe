// SPDX-License-Identifier: MPL-2.0

//! The resolver: image identity → the products its build serves → the pairing it runs under → the first legal board,
//! or `--board` → the board's step node, its silicon and companion. Its legality rule, version order and refusal texts
//! are pinned byte for byte.
//!
//! **A build is resolved by its product, never by the first match.** One build may serve several products
//! ([`Catalogue::pairings_of`]): the chosen board's product decides, else a product-type hint
//! ([`FirmwareIdentity::product_type`]), else the resolution is refused ([`RefusalKind::Ambiguous`]). The registered
//! build is then the product's (a twin shares its parent's, [`Product::shared_builds`]), **keyed by its step node's
//! main image as plaintext** where the caller has it ([`FirmwareIdentity::key`], [`Build::key`]), else by a version
//! that names one build.
//!
//! **No default board.** An image that does not identify itself, or a product with no registered board, runs only when
//! `--board` names the machine.
//!
//! **Legality** ([`legal`]): the product's pairing lists the board, and the build meets every firmware rule of the
//! board and the product ([`Legality`]). Composition rules are checked by the tests, never against a build. Without
//! `--board` the machine is the first board of the pairing the build is legal on; `--board` chooses among the legal
//! boards and does not waive the rule, which is judged whenever the product is known.
//!
//! **A legal board must also be one this build can model** ([`Catalogue::modelled_with`]): a sketch's board is refused
//! with the kind no crate covers, however it was chosen. Every registered board passes. A DSP slot the build declares
//! `Null` needs no core crate, a node declared absent no crate at all ([`crate::dsp::declared_without`]).

use alloc::format;
use alloc::string::{String, ToString};
use core::cmp::Ordering;
use core::fmt;

use ngfxe_desc::{Board, Build, Companion, FirmwarePairing, ImageRole, Legality, Node, Product, SiliconRev, SwVersion};
use ngfxe_digest::fnv::fnv1a64_of;

use crate::catalogue::Catalogue;
use crate::cstr;

/// The identity an image carries, as `ngfxe-fw-mcu` reads it, and what the caller knows beside it: the product type its
/// package or product file names, and the image's plaintext digest. `None` where the image carries no identity, or
/// identity blocks naming two products.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FirmwareIdentity<'a> {
    /// The type designator, verbatim (`"RH-20"`).
    pub product: Option<&'a str>,
    /// The MCU SW version, as the identity block spells it (`"a4.08"`, `"6.34"`).
    pub version: Option<&'a str>,
    /// **A product-type hint**: the product type something beside the image names: the package's product-type file
    /// (`rh_20.ini` is `RH-20`'s), or the product its product file's code belongs to (the code's INI names its type).
    /// It chooses among the products a build serves ([`Catalogue::pairings_of`]) when no board does, and never refuses
    /// a build that serves one product. `None`: nothing names one (an image alone, a die).
    pub product_type: Option<&'a str>,
    /// The SHA-256 (lower-case hex) of the step node's main image **as plaintext**, where the caller has it (a factory
    /// that decrypted it): the build's key ([`Build::key`]), which names the registered build where a version may name
    /// two. `None`: the build is named by a version that names one (a die's flash is no image's plaintext).
    pub key: Option<&'a str>,
}

/// A resolved machine: its descriptors, as typed references.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    /// The product whose pairing judged the pair; `None` when there was none.
    pub product: Option<&'static Product>,
    /// Its pairing; `None`: the product has no pairing.
    pub pairing: Option<&'static FirmwarePairing>,
    /// The product's registered build the identity names, if any (L9), among the builds it shares
    /// ([`Product::shared_builds`]): by key where the identity carries one, else by an MCU SW version that names one
    /// build. Its rules override the pairing's. `None` for a build no product lists, which runs under the pairing's.
    pub build: Option<&'static Build>,
    /// The board.
    pub board: &'static Board,
    /// The board's step node ([`Board::step_node`]), which names the silicon and companion.
    pub node: &'static Node,
    /// The node's silicon revision.
    pub silicon: &'static SiliconRev,
    /// The node's PMIC, with the board's setup of it.
    pub companion: &'static Companion,
    /// `--board` chose the board.
    pub board_given: bool,
    /// The pair was judged legal (the pairing lists the board and the build meets its rules); false only with nothing
    /// to judge by: no identity, or a product with no pairing.
    pub paired: bool,
    /// The catalogue it was resolved against, whose pins its configuration id reads ([`Catalogue::machine_config_id`]).
    pub catalogue: Catalogue,
}

impl Resolved {
    /// The string the machine configuration hash covers (`"rh20-0901+upp8m-v3.01b2+uemk-edge"`), with its board's pin
    /// from the catalogue it was resolved against.
    pub fn machine_config_id(&self) -> String {
        self.catalogue.machine_config_id(self.board)
    }

    /// The machine configuration hash (FNV-1a-64 of [`Resolved::machine_config_id`]).
    pub fn machine_config_hash(&self) -> u64 {
        fnv1a64_of(self.machine_config_id().as_bytes())
    }

    /// How a package of the build is read: its own rule, or its pairing's for a build nobody registered.
    #[must_use]
    pub fn package(&self) -> Option<&'static ngfxe_desc::PackageRule> {
        match (self.product, self.build) {
            (Some(p), Some(b)) => p.package_of(b).map(|(_, rule)| rule),
            _ => self.pairing?.package,
        }
    }

    /// Why the phone's own Sync program is not used over the network: its build's fact
    /// ([`ngfxe_desc::content::ContentCaps::sync_off`]). A build nobody measured counts as the one of its product's that
    /// has such a fact: what it does after a session cut off isn't known.
    #[must_use]
    pub fn sync_off(&self) -> Option<&'static ngfxe_desc::content::SyncOff> {
        match self.build.and_then(|b| b.content) {
            Some(c) => c.sync_off.as_ref(),
            None => {
                let builds = self.product.map_or(&[][..], |p| p.builds);
                builds.iter().find_map(|b| b.content?.sync_off.as_ref())
            }
        }
    }
}

/// Why a resolution was refused, with its result code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefusalKind {
    /// `ERR_INVAL`: `--board` names no registered board.
    NoSuchBoard,
    /// `ERR_MISMATCH`: an illegal (board, firmware) pair: `--board` names a board this build may not run on, or no
    /// board of the pairing admits it.
    Illegal,
    /// `ERR_FORMAT`: no identity and no `--board`, so nothing says which board.
    NoIdentity,
    /// `ERR_UNSUPPORTED`: a product with no registered pairing, and no `--board`.
    NoPairing,
    /// `ERR_STATE`: the catalogue is inconsistent (this crate's tests keep this from shipping).
    Inconsistent,
    /// `ERR_UNSUPPORTED`: the board fits a kind no crate of this build covers (a later family's SoC, core, DSP not
    /// declared `Null`, or companion; an unrecorded setup) or more nodes than the machine builds ([`crate::modelled()`]),
    /// or the emulated network serves none of the product's radio systems ([`crate::modelled::radio`]).
    Unmodelled,
    /// `ERR_INVAL`: the build serves several products ([`Catalogue::pairings_of`]) and nothing (a `--board` of one of
    /// them, a product-type hint) says which; the refusal names every board of every product.
    Ambiguous,
}

impl RefusalKind {
    /// The refusal's result-code name (`ResultCode`'s, as `ngfxe identify --json` reports it).
    pub const fn code(self) -> &'static str {
        match self {
            RefusalKind::NoSuchBoard => "ERR_INVAL",
            RefusalKind::Illegal => "ERR_MISMATCH",
            RefusalKind::NoIdentity => "ERR_FORMAT",
            RefusalKind::NoPairing => "ERR_UNSUPPORTED",
            RefusalKind::Inconsistent => "ERR_STATE",
            RefusalKind::Unmodelled => "ERR_UNSUPPORTED",
            RefusalKind::Ambiguous => "ERR_INVAL",
        }
    }
}

/// A refused resolution: the kind, and the reason fit to show, at most 255 bytes (a 256-byte buffer).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    /// The kind.
    pub kind: RefusalKind,
    /// The reason.
    pub why: String,
}

impl Refusal {
    fn new(kind: RefusalKind, why: String) -> Self {
        Refusal {
            kind,
            why: cstr::fit(why, cstr::WHY),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl core::error::Error for Refusal {}

/// Orders two MCU SW versions as the identity block and the service bulletins spell them (`"a4.08"`, `"6.34"`,
/// `"03.10"`, `"G4.63"`): letters dropped, `MAJOR.MINOR` compared as integers, so `5.02 < 5.15 < 5.20`. `None` when
/// either does not read as a version.
pub fn mcusw_cmp(a: Option<&str>, b: Option<&str>) -> Option<Ordering> {
    let a = SwVersion::parse_major_minor(a?)?;
    let b = SwVersion::parse_major_minor(b?)?;
    a.compare(&b)
}

/// The designator a pairing's MCU image carries.
fn designator(pairing: &FirmwarePairing) -> &'static str {
    pairing.designator(ImageRole::Mcu).unwrap_or("(no MCU image)")
}

/// `"its bulletin"` where a rule names no source.
fn source(src: &'static str) -> &'static str {
    if src.is_empty() { "its bulletin" } else { src }
}

/// The board's HWID for a refusal: one HWID, or a range (as [`ngfxe_desc::HwidRange`] displays it).
fn hwid_text(board: &Board) -> Option<String> {
    board.hwid.value().map(|r| r.to_string())
}

/// The version a firmware rule about `image` judges: the identity's MCU SW version for the MCU image. A new image role
/// must say here which version it is judged by. A DCT-4 identity has no APE version, so a rule about the APE is never
/// met and refuses, naming the version it lacks; a variant's packs (PPM, UCP) carry the build's version in a DCT-4
/// package, and no bulletin puts a rule on one (nor on a content image).
fn version_of(image: ImageRole, mcu_version: Option<&str>) -> Option<&str> {
    match image {
        ImageRole::Mcu => mcu_version,
        ImageRole::Ape | ImageRole::Ppm | ImageRole::Ucp | ImageRole::ContentImage | ImageRole::Nai => None,
    }
}

/// What a firmware rule about `image` calls its version: "MCU SW" for the MCU image.
const fn sw_name(image: ImageRole) -> &'static str {
    match image {
        ImageRole::Mcu => "MCU SW",
        ImageRole::Ape => "APE SW",
        ImageRole::Ppm => "PPM",
        ImageRole::Ucp => "UCP",
        ImageRole::ContentImage => "content image",
        ImageRole::Nai => "NAI",
    }
}

/// The pairing rule: a board is one product's PCB, and firmware for another product is refused, `--board` or not.
fn pairing_rule(pairing: &FirmwarePairing, board: &Board) -> Result<(), String> {
    if pairing.runs_on(board.id) {
        return Ok(());
    }
    Err(not_on(designator(pairing), board, pairing.boards.iter().copied()))
}

/// The pairing rule's refusal: `designator`'s firmware does not run on `board`, followed by the boards it does run on.
fn not_on(designator: &str, board: &Board, boards: impl Iterator<Item = &'static Board>) -> String {
    let mut list = String::new();
    for (i, b) in boards.enumerate() {
        if i > 0 {
            list.push_str(", ");
        }
        list.push_str(b.id);
    }
    let list = cstr::fit(list, cstr::LIST);
    format!(
        "{designator} firmware does not run on board {} ({}): its boards are {}",
        board.id,
        board.title,
        if list.is_empty() { "none" } else { list.as_str() }
    )
}

/// The products in words: `"XX-7 and XX-8"`, `"XX-7, XX-8 and XX-9"`.
fn products_text(candidates: &[(&'static Product, &'static FirmwarePairing)]) -> String {
    let mut out = String::new();
    let n = candidates.len();
    for (i, (p, _)) in candidates.iter().enumerate() {
        if i > 0 {
            out.push_str(if i + 1 == n { " and " } else { ", " });
        }
        out.push_str(p.designator);
    }
    out
}

/// The refusal of a build several products serve with nothing to say which ([`RefusalKind::Ambiguous`]): every board of
/// every product's pairing, each product after its boards (`"syn-a, syn-b (XX-7); syn-c (XX-8)"`).
fn ambiguous(designator: &str, candidates: &[(&'static Product, &'static FirmwarePairing)]) -> String {
    let mut list = String::new();
    for (p, f) in candidates.iter().filter(|(_, f)| !f.boards.is_empty()) {
        if !list.is_empty() {
            list.push_str("; ");
        }
        for (i, b) in f.boards.iter().enumerate() {
            if i > 0 {
                list.push_str(", ");
            }
            list.push_str(b.id);
        }
        list.push_str(&format!(" ({})", p.designator));
    }
    let list = cstr::fit(list, cstr::LIST);
    format!(
        "{designator} firmware is a build of products {}, and nothing says which it runs as; name its board with \
         --board: {list}",
        products_text(candidates)
    )
}

/// The pairing an identity is judged by, among the products its build serves (`candidates`,
/// [`Catalogue::pairings_of`]), never the first: the only product's, where the build serves one; else, with `--board`,
/// the pairing of the product that owns the board, else the only pairing that lists it; else the one the product-type
/// hint names ([`FirmwareIdentity::product_type`]). Without `--board`, a product with no board is passed over.
/// `Ok(None)` where the build serves none.
///
/// # Errors
///
/// Where several remain: `--board` names a board none of their pairings lists, or nothing says which
/// ([`RefusalKind::Ambiguous`], naming every board); without `--board`, none of their products has a board.
fn choose(
    designator: &str,
    candidates: &[(&'static Product, &'static FirmwarePairing)],
    board: Option<&Board>,
    hint: Option<&str>,
) -> Result<Option<(&'static Product, &'static FirmwarePairing)>, Refusal> {
    let only = |keep: &dyn Fn(&Product, &FirmwarePairing) -> bool| {
        let mut kept = candidates.iter().filter(|(p, f)| keep(p, f));
        match (kept.next(), kept.next()) {
            (Some(one), None) => Some(*one),
            _ => None,
        }
    };
    if candidates.len() <= 1 {
        return Ok(candidates.first().copied());
    }
    if let Some(b) = board
        && let Some(c) = only(&|p, _| p.boards.iter().any(|x| x.id == b.id)).or_else(|| only(&|_, f| f.runs_on(b.id)))
    {
        return Ok(Some(c));
    }
    if let Some(c) = hint.and_then(|h| only(&|p, _| p.answers_to(h))) {
        return Ok(Some(c));
    }
    match board {
        Some(b) if !candidates.iter().any(|(_, f)| f.runs_on(b.id)) => Err(Refusal::new(
            RefusalKind::Illegal,
            not_on(
                designator,
                b,
                candidates.iter().flat_map(|(_, f)| f.boards.iter().copied()),
            ),
        )),
        Some(_) => Err(Refusal::new(RefusalKind::Ambiguous, ambiguous(designator, candidates))),
        None => match only(&|_, f| !f.boards.is_empty()) {
            Some(c) => Ok(Some(c)),
            None if candidates.iter().all(|(_, f)| f.boards.is_empty()) => Err(Refusal::new(
                RefusalKind::NoPairing,
                format!("no board is registered for product {designator}; name one with --board (--board list)"),
            )),
            None => Err(Refusal::new(RefusalKind::Ambiguous, ambiguous(designator, candidates))),
        },
    }
}

/// The board's firmware rules: each minimum software version, in order. Composition rules (`Pairing`, `Strap`) are
/// never judged against a build.
fn board_rules(version: Option<&str>, board: &Board) -> Result<(), String> {
    for rule in board.legality {
        match rule {
            Legality::MinSw {
                image,
                part: _,
                version: min,
                spelled,
                ev,
            } => {
                let judged = version_of(*image, version);
                match judged.and_then(SwVersion::parse_major_minor) {
                    None => {
                        return Err(format!(
                            "board {} needs {} {} or later ({}), and this build's version '{}' does not read as one",
                            board.id,
                            sw_name(*image),
                            spelled,
                            source(ev.src()),
                            judged.unwrap_or("(none)")
                        ));
                    }
                    Some(v) if v.compare(min) == Some(Ordering::Less) => {
                        let hwid = hwid_text(board);
                        return Err(format!(
                            "board {}{}{} needs {} {} or later ({}); this build is V {}",
                            board.id,
                            if hwid.is_some() { ", HWID " } else { "" },
                            hwid.as_deref().unwrap_or(""),
                            sw_name(*image),
                            spelled,
                            source(ev.src()),
                            judged.unwrap_or("")
                        ));
                    }
                    Some(_) => {}
                }
            }
            Legality::Pairing { .. } | Legality::Strap { .. } => {}
            // Product rules are judged from the product ([`product_rules`]); on a board they are a descriptor error the
            // tests refuse.
            Legality::HwidRange { .. } | Legality::SoftwareUnsupportedDie { .. } => {}
        }
    }
    Ok(())
}

/// The product's firmware rules: the HWIDs its software runs on, the dies it does not support. No registered product
/// carries one; the texts are this crate's.
fn product_rules(product: &Product, pairing: &FirmwarePairing, board: &Board) -> Result<(), String> {
    for rule in product.legality {
        match rule {
            Legality::HwidRange { image: _, range, ev } => match board.hwid.value() {
                Some(h) if range.contains(h.first) && range.contains(h.last) => {}
                Some(_) => {
                    return Err(format!(
                        "board {}, HWID {}, is outside the HWIDs {}..{} that {} software runs on ({})",
                        board.id,
                        hwid_text(board).unwrap_or_default(),
                        range.first,
                        range.last,
                        designator(pairing),
                        source(ev.src())
                    ));
                }
                None => {
                    return Err(format!(
                        "board {} documents no HWID, and {} software runs only on HWIDs {}..{} ({})",
                        board.id,
                        designator(pairing),
                        range.first,
                        range.last,
                        source(ev.src())
                    ));
                }
            },
            Legality::SoftwareUnsupportedDie { image: _, die, ev } => {
                if board.nodes.iter().any(|n| n.silicon.id == die.id) {
                    return Err(format!(
                        "{} software does not support silicon {}, which board {} fits ({})",
                        designator(pairing),
                        die.id,
                        board.id,
                        source(ev.src())
                    ));
                }
            }
            // A board's rules are judged from the board ([`board_rules`]); composition rules against no build.
            Legality::MinSw { .. } | Legality::Pairing { .. } | Legality::Strap { .. } => {}
        }
    }
    Ok(())
}

/// Whether a build of `pairing` (of `product`) with MCU SW version `version` may run on `board`: the pairing, then the
/// board's minimum, then the product's firmware rules. `Err` carries the first reason, fit to show, at most 255 bytes
/// (a 256-byte buffer).
pub fn legal(product: &Product, pairing: &FirmwarePairing, version: Option<&str>, board: &Board) -> Result<(), String> {
    pairing_rule(pairing, board)
        .and_then(|()| board_rules(version, board))
        .and_then(|()| product_rules(product, pairing, board))
        .map_err(|why| cstr::fit(why, cstr::WHY))
}

/// Resolves an identity and an optional `--board` against a catalogue.
pub(crate) fn resolve(
    catalogue: &Catalogue,
    identity: &FirmwareIdentity<'_>,
    board_override: Option<&str>,
) -> Result<Resolved, Refusal> {
    let given = match board_override {
        Some(id) => match catalogue.board(id) {
            Some(board) => Some(board),
            None => {
                return Err(Refusal::new(
                    RefusalKind::NoSuchBoard,
                    format!("no board '{id}' is registered (--board list)"),
                ));
            }
        },
        None => None,
    };
    // The product the build runs as, never just the first it serves.
    let found = match identity.product {
        Some(designator) => choose(
            designator,
            &catalogue.pairings_of(designator),
            given,
            identity.product_type,
        )?,
        None => None,
    };
    let (board, board_given) = match (given, identity.product, found) {
        (Some(board), _, _) => {
            if let Some((product, pairing)) = found {
                legal(product, pairing, identity.version, board)
                    .map_err(|why| Refusal::new(RefusalKind::Illegal, why))?;
            }
            (board, true)
        }
        (None, None, _) => {
            return Err(Refusal::new(
                RefusalKind::NoIdentity,
                String::from(
                    "the image has no identity block, so its board is unknown; name it with --board (--board list)",
                ),
            ));
        }
        // no pairing, or one that lists no board
        (None, Some(product), None | Some((_, FirmwarePairing { boards: [], .. }))) => {
            return Err(Refusal::new(
                RefusalKind::NoPairing,
                format!("no board is registered for product {product}; name one with --board (--board list)"),
            ));
        }
        (None, Some(product_name), Some((product, pairing))) => {
            // The first board of the pairing this build is legal on.
            let mut chosen = None;
            for listed in pairing.boards {
                let Some(b) = catalogue.board(listed.id) else {
                    return Err(Refusal::new(
                        RefusalKind::Inconsistent,
                        format!(
                            "catalogue: product {product_name} pairs with board '{}', which does not exist",
                            listed.id
                        ),
                    ));
                };
                if legal(product, pairing, identity.version, b).is_ok() {
                    chosen = Some(b);
                    break;
                }
            }
            let Some(board) = chosen else {
                // Every board refuses this build: say why the default does.
                let first = pairing.boards.first().and_then(|b| catalogue.board(b.id)).map_or_else(
                    || String::from("no firmware or no board to judge"),
                    |b| legal(product, pairing, identity.version, b).err().unwrap_or_default(),
                );
                return Err(Refusal::new(
                    RefusalKind::Illegal,
                    format!(
                        "no board of product {product_name} admits V {} -- {}",
                        identity.version.unwrap_or("(none)"),
                        cstr::fit(first, cstr::FIRST)
                    ),
                ));
            };
            (board, false)
        }
    };
    // The registered build the identity names, by key or by a version that names one; its rules override the pairing's.
    let build = found.and_then(|(product, _)| crate::catalogue::build_named(product, identity.key, identity.version));
    // A legal pair still needs a machine: every kind the board fits covered by an enabled family (but a DSP slot
    // declared `Null` and a node declared absent), and a product radio system the emulated network serves.
    let without = crate::dsp::declared_without(board, build, found.map(|(_, f)| f));
    catalogue
        .modelled_with(board, &without)
        .map_err(|why| Refusal::new(RefusalKind::Unmodelled, why))?;
    if let Some((product, _)) = found {
        crate::modelled::radio(product).map_err(|why| Refusal::new(RefusalKind::Unmodelled, why))?;
    }
    let paired = found.is_some();
    let node = board.step_node;
    let silicon = node.silicon;
    let Some(companion) = node.companion() else {
        return Err(Refusal::new(
            RefusalKind::Inconsistent,
            format!("catalogue: board {} names no companion", board.id),
        ));
    };
    Ok(Resolved {
        product: found.map(|(p, _)| p),
        pairing: found.map(|(_, f)| f),
        build,
        board,
        node,
        silicon,
        companion,
        board_given,
        paired,
        catalogue: *catalogue,
    })
}
