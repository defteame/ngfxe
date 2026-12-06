// SPDX-License-Identifier: MPL-2.0

//! A board's other media: what is laid beside the image's medium where a node holds more than one (the 6230's NAND
//! beside its NOR). Every UPP board holds its NOR alone, and nothing here touches its run.
//!
//! A die is a set of files sharing a stem ([`beside`]): a `--flash` image's other media are the files beside it named
//! by their slots (`final.nor`'s NAND is `final.nand`, a phone folder's `tiku.nor`'s is `tiku.nand`). The frontend asks
//! which files those are ([`media_beside`]), reads each and hands the results over in
//! [`SessionInputs::media`](crate::SessionInputs::media), a missing file included. The open lays each medium given and
//! prints a line for each one it lays erased (`lay_others`), so the convention is never silent. A `--firmware` image is
//! an MCU image, not a die: its board's other media are laid erased, with a line too. The replay log's header pins each
//! medium given by its SHA-256 beside the image's (`start_media`), so a replay with another file beside the image, or
//! with none where one was, is refused.

use super::*;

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

/// The node's media past the image's (`ngfxe_desc::media::of`, the boot medium left out), each with its slot as the
/// board names it (`tiku.nand`); none where no node crate of this build builds the node (the assembly refuses that
/// later).
fn others(r: &Resolved) -> Vec<(&'static str, String)> {
    let (board, node) = (r.board, r.node);
    let Ok(boot) = ngfxe_assembly::boot_medium(&ngfxe_desc::ResolvedNode { board, node }) else {
        return Vec::new();
    };
    ngfxe_desc::media::of(node)
        .filter(|m| m.name != boot)
        .map(|m| (m.name, format!("{}.{}", node.id, m.name)))
        .collect()
}

/// The files the session `o` would read its other media from, with nothing built or printed: for the image `inputs`
/// holds, resolved as [`Session::open`](crate::Session::open) resolves it, each of the board's media past the image's,
/// by its slot as the board names it, [`beside`] the `--flash` image. Empty for a `--firmware` image (an MCU image, no
/// die), a board of one medium (every UPP board) and an image no machine resolves (the open refuses it).
#[must_use]
pub fn media_beside(o: &SessionOptions, inputs: &SessionInputs) -> Vec<(MediaSlot, String)> {
    let Some(ImageSource::Flash(path)) = o.media.image.as_ref() else {
        return Vec::new();
    };
    // no board this build registers holds a second medium (every UPP board): nothing to resolve
    let two = |b: &'static Board| b.nodes.iter().any(|n| ngfxe_desc::media::of(n).nth(1).is_some());
    if !ngfxe_catalogue::CATALOGUE.boards().any(two) {
        return Vec::new();
    }
    let spec = image_spec(o.media.image.as_ref().expect("given"), o, inputs);
    let Ok(res) = resolve(&spec, o.board.id.as_deref()) else {
        return Vec::new();
    };
    others(&res.resolved)
        .into_iter()
        .map(|(slot, named)| (MediaSlot(named), beside(path.as_str(), slot)))
        .collect()
}

/// Lays the board's other media into `image`'s media, after the image's: each as the frontend read it
/// ([`SessionInputs::media`](crate::SessionInputs::media), by its board name), or erased (the node lays an erased
/// medium where none is laid) with a line that says so, printed unless `--quiet` like the laying's lines. Returns the
/// media given and laid, by board name, for the replay log's header.
///
/// # Errors
///
/// A medium the frontend found and could not read.
pub(super) fn lay_others(
    o: &SessionOptions,
    inputs: &SessionInputs,
    image: &mut Opened,
) -> Result<Vec<MediaSlot>, OpenError> {
    let others = others(&image.resolution.resolved);
    let mut laid = Vec::new();
    for (slot, named) in others {
        let given = inputs.media.iter().find(|(s, _)| s.0 == named).map(|(_, i)| i);
        let line = match (given, o.media.image.as_ref()) {
            (Some(Ok(bytes)), Some(src)) => {
                image.media.media.push(ngfxe_emu_core::build::LaidMedium {
                    slot,
                    bytes: bytes.clone().into_boxed_slice(),
                });
                laid.push(MediaSlot(named.clone()));
                let at = beside(src.path().as_str(), slot);
                format!("{named}: laid from {} ({} bytes)", file_name(&at), bytes.len())
            }
            (Some(Err(e)), Some(src)) if e.why == InputWhy::CannotOpen => format!(
                "{named}: no {} beside {}; laid erased",
                file_name(&e.path),
                file_name(src.path().as_str())
            ),
            (Some(Err(e)), _) => {
                return Err(OpenError::new(
                    OpenStage::Image,
                    ExitKind::Refused,
                    format!("{named}: {}: {}", e.path, e.why),
                ));
            }
            (_, Some(ImageSource::Firmware(_))) => format!("{named}: laid erased (--firmware lays the NOR alone)"),
            _ => format!("{named}: laid erased (no medium given beside the image)"),
        };
        image.lines.push(line);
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
}
