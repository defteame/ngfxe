// SPDX-License-Identifier: MPL-2.0

//! A board's other media: what is laid beside the image's medium where a node holds more than one (the 6230's NAND
//! beside its NOR), or where the board has more than one node (the 9500's application engine starts from its own
//! DiskOnChip). Every UPP board of one node holds its NOR alone, and nothing here touches its run.
//!
//! A die is a set of files sharing a stem ([`beside`]): a `--flash` image's other media are the files beside it named
//! by their slots (`final.nor`'s NAND is `final.nand`, a phone folder's `tiku.nor`'s is `tiku.nand`). The frontend asks
//! which files those are ([`media_beside`]), reads each and hands the results over in
//! [`SessionInputs::media`](crate::SessionInputs::media), a missing file included. The open lays each medium given
//! (`lay_others`); one the die needs and the frontend could not find, or did not give, refuses the open by its name: a
//! die's other medium is part of the die and is never laid erased unasked. One given under a name the board does not
//! give a medium is refused too. A medium laid erased on purpose (the factory's first boot; the apps' phone made from an
//! image that came without it) is named in [`SessionInputs::erased`](crate::SessionInputs::erased), with a line that
//! says so. A `--firmware` image is an MCU image, not a die: its board's other media are laid erased, with a line too.
//! The replay log's header pins each medium given by its SHA-256 beside the image's (`start_media`), so a replay with
//! another file beside the image, or with none where one was, is refused.
//!
//! The SIM card is kept the same way, though it is no medium of the node's: what a person put on the built-in card
//! (`PhoneIo::sim_card`) is the file [`SIM`] beside the die (`final.sim`, a phone folder's `upp.sim`). [`media_beside`]
//! names it with the media, the open lays it on the card before the phone first reads it (`lay_sim`), and the header
//! pins it. With no file there the card is a new one, and nothing is printed.
//!
//! A memory card is the file [`MMC`] beside the die (`final.mmc`, a phone folder's `upp.mmc`), on a board whose node has the slot:
//! the card's file or a raw image of one (`ngfxe-card`). With no file there the slot is empty and nothing is printed, as on a
//! phone with no card in. One that opens and holds no card this reads leaves the slot empty too, with a line that says why; a
//! frontend that keeps a phone moves it aside first, as a SIM card's.
//!
//! A file that is there and does not open is neither a new card nor an erased medium: the session does not start, since a
//! frontend that keeps what the session leaves would write over it. A card's file that opens and holds no card ([`card`])
//! starts the phone with a new one, with a line that says so; a frontend that writes the card's file moves that one aside
//! first.

use ngfxe_desc::{MediaSource, Node, ResolvedNode};

use super::*;

pub use ngfxe_assembly::media::erased;

/// The slot the SIM card's contents are given under, and the last part of its file's name.
pub const SIM: &str = ngfxe_emu_proto::SIM_SLOT;

/// A memory card's slot on its node, and the last part of its file's name.
pub const MMC: &str = ngfxe_desc::media::slot::MMC;

/// Whether `bytes`, a memory card's file beside a die, hold a card a session can lay.
///
/// # Errors
/// What they are not.
pub fn memory_card(bytes: &[u8]) -> Result<(), ngfxe_card::CardError> {
    ngfxe_card::Image::open(bytes).map(|_| ())
}

/// The longest file of the slot `slot` (`tiku.mmc`) that is read: a memory card's is as long as the largest card, a
/// DiskOnChip's as the largest one (`starts_a_node`), and the others' at most `other`.
#[must_use]
pub fn longest(slot: &str, other: u64) -> u64 {
    let (node, own) = slot.rsplit_once('.').unwrap_or(("", slot));
    if own == MMC {
        ngfxe_card::FILE_MAX
    } else if starts_a_node((node, own)) {
        other.max(ngfxe_card::disk::FILE_MAX)
    } else {
        other
    }
}

/// Whether a node of a registered board starts from its slot `at`, the node's id and the slot's name: a DiskOnChip's. A NAND
/// beside a NOR is none.
fn starts_a_node(at: (&str, &str)) -> bool {
    let boards = ngfxe_catalogue::CATALOGUE.boards();
    boards.flat_map(ngfxe_desc::media::started_from).any(|s| s == at)
}

/// Whether `bytes`, a card's file, holds a card a session can lay.
///
/// # Errors
/// What it is not: another file, one of a later ngfxe's, or one cut short.
pub fn card(bytes: &[u8]) -> Result<(), &'static str> {
    ngfxe_assembly::config::kept_reads(bytes)
}

/// The file a medium of the slot `slot` is kept in beside the die `image`: `image`'s path with its last extension
/// replaced by the slot's name (`d/final.nor` → `d/final.nand`; `die.bin` → `die.nand`; a name with no extension gains
/// one). The path's separators are kept as given.
#[must_use]
pub fn beside(image: &str, slot: &str) -> String {
    let name_at = image.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let stem = match image[name_at..].rfind('.') {
        Some(dot) if dot > 0 => &image[..name_at + dot],
        _ => image,
    };
    format!("{stem}.{slot}")
}

/// A path's last component: what a line names a file by.
fn file_name(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or(path, |i| &path[i + 1..])
}

/// The nodes a machine of `r` runs beside its step node, in the board's order: those this build runs so and the pairing
/// does not declare absent.
pub(super) fn nodes_beside(r: &Resolved) -> impl Iterator<Item = &'static Node> + use<> {
    let (step, absent) = (r.node, r.pairing.map_or(&[][..], |p| p.absent));
    r.board
        .nodes
        .iter()
        .copied()
        .filter(move |n| n.id != step.id && !absent.contains(&n.id) && ngfxe_assembly::runs_beside(n.silicon.soc))
}

/// A slot of a board's node.
struct Slot {
    /// The node's id.
    node: &'static str,
    /// Its name on the node.
    name: &'static str,
    /// Its name on the board (`tiku.nand`).
    named: String,
}

impl Slot {
    fn of(node: &Node, name: &'static str) -> Slot {
        Slot {
            node: node.id,
            name,
            named: format!("{}.{name}", node.id),
        }
    }
}

/// The board's media past the image's (`ngfxe_desc::media::of` each node the machine runs, the step node's boot medium
/// left out), a memory card's, which is the person's, not among them; none where no node crate of this build builds the
/// step node (the assembly refuses that later).
fn others(r: &Resolved) -> Vec<Slot> {
    let (board, node) = (r.board, r.node);
    let Ok(boot) = ngfxe_assembly::boot_medium(&ResolvedNode { board, node }) else {
        return Vec::new();
    };
    core::iter::once(node)
        .chain(nodes_beside(r))
        .flat_map(|n| {
            ngfxe_desc::media::of(n)
                .filter(move |m| m.source != MediaSource::Handset && (n.id != node.id || m.name != boot))
                .map(move |m| Slot::of(n, m.name))
        })
        .collect()
}

/// The memory card's slot (`tiku.mmc`), on the first node of the machine that has one.
fn card_slot(r: &Resolved) -> Option<Slot> {
    let board = r.board;
    core::iter::once(r.node).chain(nodes_beside(r)).find_map(|node| {
        Some(Slot::of(
            node,
            ngfxe_assembly::card_medium(&ResolvedNode { board, node })?,
        ))
    })
}

/// A medium given and laid: its slot by the board's name, and its SHA-256.
pub(super) type LaidSum = (MediaSlot, [u8; 32]);

/// What the frontend gave for the board's medium `named`, taken out of `inputs`: the machine is laid with those bytes
/// themselves, since a second copy of a chip of tens of megabytes is one too many in a page's memory.
fn taken(inputs: &mut SessionInputs, named: &str) -> Option<Input<Vec<u8>>> {
    let i = inputs.media.iter().position(|(s, _)| s.0 == named)?;
    Some(inputs.media.remove(i).1)
}

/// Lays `bytes` in the slot `at` of `image`'s machine.
fn lay_in(image: &mut Opened, at: &Slot, bytes: Vec<u8>) -> LaidSum {
    let sum = (MediaSlot(at.named.clone()), sha256(&bytes));
    let medium = LaidMedium {
        slot: at.name,
        bytes: bytes.into(),
    };
    if at.node == image.resolution.resolved.node.id {
        image.media.media.push(medium);
    } else {
        image.beside.push((at.node, medium));
    }
    sum
}

/// The files the session `o` would read beside its image, with nothing built or printed: the SIM card's contents
/// ([`SIM`], unless the holder is empty), then, for the image `inputs` holds, resolved as
/// [`Session::open`](crate::Session::open) resolves it, each of the board's media past the image's and a memory card's, by
/// its slot as the board names it, [`beside`] the `--flash` image. Empty for a `--firmware` image (an MCU image, no die); the SIM card's
/// alone for a board of one medium (every UPP board) and an image no machine resolves (the open refuses it).
#[must_use]
pub fn media_beside(o: &SessionOptions, inputs: &SessionInputs) -> Vec<(MediaSlot, String)> {
    let Some(ImageSource::Flash(path)) = o.media.image.as_ref() else {
        return Vec::new();
    };
    let mut files = Vec::new();
    if !matches!(spec::sim(&o.sim.spec), Ok(spec::SimCard::None)) {
        files.push((MediaSlot(String::from(SIM)), beside(path.as_str(), SIM)));
    }
    // no board this build registers holds a second medium, a card slot or a second node (every UPP board of one node):
    // nothing to resolve
    let two = |b: &'static Board| {
        b.nodes.len() > 1
            || b.nodes.iter().any(|n| {
                ngfxe_desc::media::of(n).nth(1).is_some()
                    || ngfxe_assembly::card_medium(&ResolvedNode { board: b, node: n }).is_some()
            })
    };
    if !ngfxe_catalogue::CATALOGUE.boards().any(two) {
        return files;
    }
    let spec = image_spec(o.media.image.as_ref().expect("given"), o, inputs);
    if let Ok(res) = resolve(&spec, o.board.id.as_deref()) {
        let slots = others(&res.resolved).into_iter().chain(card_slot(&res.resolved));
        files.extend(slots.map(|s| (MediaSlot(s.named), beside(path.as_str(), s.name))));
    }
    files
}

/// Lays the kept SIM card the frontend gave ([`SIM`]) on the card in the holder, and returns the line that says so: the
/// file and its length, or why it holds no card (the card is then a new one). `None` with no file there, and with the
/// holder empty.
///
/// # Errors
///
/// A card's file the frontend found and could not read: a new card would take its place.
pub(super) fn lay_sim(
    inputs: &SessionInputs,
    o: &SessionOptions,
    a: &mut Assembled,
) -> Result<Option<String>, OpenError> {
    let given = inputs.media.iter().find(|(s, _)| s.0 == SIM);
    let (Some((_, given)), Some(image)) = (given, o.media.image.as_ref()) else {
        return Ok(None);
    };
    let path = beside(image.path().as_str(), SIM);
    let name = file_name(&path);
    let bytes = match given {
        Ok(b) => b,
        Err(e) if e.why == InputWhy::Missing => return Ok(None),
        Err(e) => {
            return Err(OpenError::new(
                OpenStage::Image,
                ExitKind::Refused,
                format!("the SIM card's file {}: {}", e.path, e.why),
            ));
        }
    };
    for n in a.machine.nodes_mut() {
        match n.lay_sim_card(bytes) {
            Ok(true) => return Ok(Some(format!("SIM card  laid from {name} ({} bytes)", bytes.len()))),
            Ok(false) => {}
            Err(why) => return Ok(Some(format!("SIM card  {name}: {why}; a new card"))),
        }
    }
    Ok(None)
}

/// What becomes of a die's other medium `named` beside the image `src`: `given` as the frontend read it, or `erased` on
/// purpose ([`SessionInputs::erased`](crate::SessionInputs::erased); a file given wins). `Ok(Ok(bytes))` laid from the
/// file; `Ok(Err(line))` laid erased, with the line that says so (an MCU image's, or one asked for); `Err` the
/// refusal's line: a medium the die needs and the frontend could not find, or did not give, is refused by its name.
fn judged(
    named: &str,
    given: Option<Input<Vec<u8>>>,
    erased: bool,
    src: &ImageSource,
) -> Result<Result<Vec<u8>, String>, String> {
    let image = file_name(src.path().as_str());
    match (given, src) {
        (Some(Ok(bytes)), _) => Ok(Ok(bytes)),
        (Some(Err(e)), _) if e.why != InputWhy::Missing => Err(format!("{named}: {}: {}", e.path, e.why)),
        // an MCU image is no die: nothing lies beside it
        (_, ImageSource::Firmware(_)) => Ok(Err(format!("{named}: laid erased (--firmware lays the NOR alone)"))),
        _ if erased => Ok(Err(format!("{named}: laid erased, as asked"))),
        (Some(Err(e)), _) => Err(format!(
            "{named}: no {} beside {image}; a die's other medium is never laid erased unasked",
            file_name(&e.path)
        )),
        (None, _) => Err(format!(
            "{named}: none given beside {image}; a die's other medium is never laid erased unasked"
        )),
    }
}

/// Whether the machine `o` opens runs nodes beside its step node, as an application engine beside its modem; `false` for
/// an image no machine resolves (the open refuses it).
#[must_use]
pub fn several_nodes(o: &SessionOptions, inputs: &SessionInputs) -> bool {
    let Some(image) = o.media.image.as_ref() else {
        return false;
    };
    // no board of several nodes in this build: nothing to resolve
    ngfxe_catalogue::CATALOGUE.boards().any(|b| b.nodes.len() > 1)
        && resolve(&image_spec(image, o, inputs), o.board.id.as_deref())
            .is_ok_and(|r| nodes_beside(&r.resolved).next().is_some())
}

/// Lays the board's other media into `image`'s media, after the image's, then a memory card where one is given: each as
/// the frontend read it ([`SessionInputs::media`](crate::SessionInputs::media), by its board name), or erased where the
/// image is an MCU image or the frontend asked for it ([`SessionInputs::erased`](crate::SessionInputs::erased); the
/// node lays an erased medium where none is laid), with a line that says so, printed unless `--quiet` like the laying's
/// lines. The media given and laid leave `inputs`: returns each by its board name with its SHA-256, for the replay
/// log's header.
///
/// # Errors
///
/// A die's medium the frontend could not find, did not give, or found and could not read; a medium given, or asked
/// erased, under a name the board does not give one.
pub(super) fn lay_others(
    o: &SessionOptions,
    inputs: &mut SessionInputs,
    image: &mut Opened,
) -> Result<Vec<LaidSum>, OpenError> {
    let refused = |line: String| OpenError::new(OpenStage::Image, ExitKind::Refused, line);
    let others = others(&image.resolution.resolved);
    let card = card_slot(&image.resolution.resolved);
    // a medium under a name the board does not give one (`nand` for `tiku.nand`) would lie unread while the board's own
    // is laid otherwise: refused by its name, as one asked erased under such a name
    let known = |s: &str| s == SIM || others.iter().chain(&card).any(|x| x.named == s);
    let unknown = inputs
        .media
        .iter()
        .map(|(s, _)| s)
        .chain(&inputs.erased)
        .find(|s| !known(&s.0));
    if let Some(s) = unknown {
        let names: Vec<&str> = others.iter().chain(&card).map(|x| x.named.as_str()).collect();
        return Err(refused(format!(
            "{}: this board keeps no medium of that name beside its image (its media: {})",
            s.0,
            if names.is_empty() {
                String::from("none")
            } else {
                names.join(", ")
            }
        )));
    }
    let mut laid = Vec::new();
    // no image named, nothing lies beside one (the open refuses such a session before this)
    let Some(src) = o.media.image.as_ref() else {
        return Ok(laid);
    };
    for slot in &others {
        let named = &slot.named;
        let given = taken(inputs, named);
        let erased = inputs.erased.iter().any(|s| s.0 == *named);
        let line = match judged(named, given, erased, src).map_err(refused)? {
            Ok(bytes) => {
                let at = beside(src.path().as_str(), slot.name);
                let line = format!("{named}: laid from {} ({} bytes)", file_name(&at), bytes.len());
                laid.push(lay_in(image, slot, bytes));
                line
            }
            Err(line) => line,
        };
        image.lines.push(line);
    }
    let Some((slot, given)) = card.and_then(|slot| {
        let given = taken(inputs, &slot.named)?;
        Some((slot, given))
    }) else {
        return Ok(laid);
    };
    let named = &slot.named;
    let at = beside(src.path().as_str(), MMC);
    let file = file_name(&at);
    match given {
        Ok(bytes) => match memory_card(&bytes) {
            Ok(()) => {
                image
                    .lines
                    .push(format!("{named}: laid from {file} ({} bytes)", bytes.len()));
                laid.push(lay_in(image, &slot, bytes));
            }
            Err(why) => {
                image.lines.push(format!("{named}: {file}: {why}; no card in"));
                // given all the same, and pinned as given
                inputs.media.push((MediaSlot(named.clone()), Ok(bytes)));
            }
        },
        // no card in
        Err(e) if e.why == InputWhy::Missing => {}
        Err(e) => {
            return Err(OpenError::new(
                OpenStage::Image,
                ExitKind::Refused,
                format!("{named}: {}: {}", e.path, e.why),
            ));
        }
    }
    Ok(laid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_medium_is_kept_beside_the_die_by_its_slot() {
        assert_eq!(beside("d/final.nor", "nand"), "d/final.nand");
        assert_eq!(beside(r"C:\dies\b\r3\final.nor", "nand"), r"C:\dies\b\r3\final.nand");
        assert_eq!(beside("phones/p/media/n.nor", "nand"), "phones/p/media/n.nand");
        assert_eq!(beside("die.bin", "nand"), "die.nand");
        assert_eq!(
            beside("a.b/die", "nand"),
            "a.b/die.nand",
            "a dot in a folder is no extension"
        );
        assert_eq!(
            beside(".nor", "nand"),
            ".nor.nand",
            "a name that is all extension keeps it"
        );
        assert_eq!(file_name(r"C:\x\final.nand"), "final.nand");
        assert_eq!(file_name("final.nand"), "final.nand");
    }

    /// The media laid beside an image are read up to the length given, on every board, but for a DiskOnChip, which a node
    /// starts from: its file is longer than an image.
    #[test]
    fn only_a_card_and_a_diskonchip_are_read_past_an_image_s_length() {
        const OTHER: u64 = 64 << 20;
        assert_eq!(longest("board.mmc", OTHER), ngfxe_card::FILE_MAX);
        assert_eq!([longest("board.nand", OTHER), longest(SIM, OTHER)], [OTHER; 2]);
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            for (n, m) in b
                .nodes
                .iter()
                .flat_map(|n| ngfxe_desc::media::of(n).map(move |m| (n, m)))
            {
                let slot = format!("{}.{}", n.id, m.name);
                let disk = matches!(m.part.fit.default_part(), Some(ngfxe_desc::PartRef::Nand(p))
                    if p.kind.value() == Some(ngfxe_desc::NandKind::DiskOnChipG3));
                let want = match m.name {
                    MMC => ngfxe_card::FILE_MAX,
                    _ if disk => ngfxe_card::disk::FILE_MAX,
                    _ => OTHER,
                };
                assert_eq!(longest(&slot, OTHER), want, "{}: {slot}", b.id);
            }
        }
    }

    /// A die's other medium is laid from its file; refused by its name where the frontend could not find it or gave
    /// none; laid erased only for an MCU image, or where the frontend asked for it.
    #[test]
    fn a_die_s_medium_missing_beside_it_is_refused_by_its_name() {
        use crate::{Input, InputError};
        use ngfxe_emu_proto::api::BlobKind;
        use ngfxe_emu_proto::common::HostPath;
        let flash = ImageSource::Flash(HostPath(String::from("d/final.nor")));
        let mcu = ImageSource::Firmware(HostPath(String::from("d/mcu.fls")));
        let file: Input<Vec<u8>> = Ok(vec![1, 2]);
        let missing: Input<Vec<u8>> = Err(InputError::missing(BlobKind::Image, "d/final.nand"));
        let broken: Input<Vec<u8>> = Err(InputError::cannot_open(BlobKind::Image, "d/final.nand"));
        let laid = vec![1u8, 2];
        assert_eq!(
            judged("board.nand", Some(file.clone()), false, &flash),
            Ok(Ok(laid.clone()))
        );
        assert_eq!(
            judged("board.nand", Some(missing.clone()), false, &flash),
            Err(String::from(
                "board.nand: no final.nand beside final.nor; a die's other medium is never laid erased unasked"
            ))
        );
        assert_eq!(
            judged("board.nand", None, false, &flash),
            Err(String::from(
                "board.nand: none given beside final.nor; a die's other medium is never laid erased unasked"
            )),
            "a frontend that did not look is refused too"
        );
        assert_eq!(
            judged("board.nand", Some(broken.clone()), false, &flash),
            Err(String::from("board.nand: d/final.nand: cannot open"))
        );
        // asked for erased: laid erased with its line, a file given winning; a file that would not read still refused
        let erased = Ok(Err(String::from("board.nand: laid erased, as asked")));
        assert_eq!(judged("board.nand", None, true, &flash), erased);
        assert_eq!(judged("board.nand", Some(missing), true, &flash), erased);
        assert_eq!(judged("board.nand", Some(file), true, &flash), Ok(Ok(laid)));
        assert!(judged("board.nand", Some(broken), true, &flash).is_err());
        // an MCU image is no die
        assert_eq!(
            judged("board.nand", None, false, &mcu),
            Ok(Err(String::from(
                "board.nand: laid erased (--firmware lays the NOR alone)"
            )))
        );
    }

    /// The SIM card's file is beside a die whatever its board, and not with the holder empty or an MCU image.
    #[test]
    fn the_sim_card_s_file_is_beside_the_die() {
        use ngfxe_emu_proto::common::HostPath;
        let i = SessionInputs::default();
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("p/media/die.nor"))));
        assert_eq!(
            media_beside(&o, &i).first(),
            Some(&(MediaSlot(String::from("sim")), String::from("p/media/die.sim")))
        );
        o.sim.spec = String::from("pin:1234");
        assert_eq!(media_beside(&o, &i).len(), 1);
        o.sim.spec = String::from("none");
        assert!(media_beside(&o, &i).is_empty());
        o.sim.spec = SessionOptions::default().sim.spec;
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("a.fls"))));
        assert!(media_beside(&o, &i).is_empty());
    }

    /// A phone of several nodes is one by its board, whatever image is given for it.
    #[test]
    fn a_phone_of_several_nodes_is_known_by_its_board() {
        use ngfxe_emu_proto::common::HostPath;
        let inputs = SessionInputs {
            image: Some(Ok(vec![0xFF; 4 << 20])),
            ..SessionInputs::default()
        };
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let mut o = SessionOptions::default();
            o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
            o.board.id = Some(String::from(b.id));
            assert_eq!(several_nodes(&o, &inputs), b.nodes.len() > 1, "{}", b.id);
        }
        assert!(!several_nodes(&SessionOptions::default(), &inputs), "no image");
    }
}
