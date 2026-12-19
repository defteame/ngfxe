// SPDX-License-Identifier: MPL-2.0

//! *Export flash image…*'s files, both hosts' rule. The image's own file (its NOR) goes out under the name the page
//! proposed (or the person chose). Each medium kept beside it (the 6230's NAND) goes out as a file of its own beside
//! that one: the same name with the medium's own extension (`RH-12 V 05.50.nor`, `RH-12 V 05.50.nand`). Picked or
//! dropped together, an import takes them back as one image (`ngfxe_app_model::store::layout::classify`'s
//! `Place::Beside`), and the session reads them the same way (`ngfxe_emu_session::open::media::beside`). An image of
//! one flash memory goes out as its one file.

use ngfxe_app_model::store::layout::MEDIA_BESIDE_IMAGE;
use ngfxe_emu_session::open::media::beside;
use ngfxe_emu_session::snapshot::Medium;

/// The media an image may have beside it, which go out with it: for each, where it is kept beside `image` (a key in
/// storage, or a path) and the name it goes out under beside `name`.
pub(crate) fn beside_files<'a>(image: &'a str, name: &'a str) -> impl Iterator<Item = (String, String)> + 'a {
    MEDIA_BESIDE_IMAGE
        .iter()
        .map(move |ext| (beside(image, ext), beside(name, ext)))
}

/// A snapshot's media as the export's files: the first (the NOR) under `name`, then each medium that goes out with an
/// image ([`beside_files`]) under its name beside that one. A medium of any other slot is not a file an import takes
/// beside an image, and stays out.
pub(crate) fn of_media(name: &str, media: Vec<Medium>) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::with_capacity(media.len());
    for (i, m) in media.into_iter().enumerate() {
        if i == 0 {
            files.push((name.to_owned(), m.bytes));
            continue;
        }
        let own = m.slot.rsplit_once('.').map_or(m.slot.as_str(), |(_, own)| own);
        if MEDIA_BESIDE_IMAGE.contains(&own) {
            files.push((beside(name, own), m.bytes));
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::store::layout::{Place, classify};

    fn medium(slot: &str, bytes: &[u8]) -> Medium {
        Medium {
            slot: slot.to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    /// A NAND kept beside an image, in storage or on a disk, goes out under the image's name with its own extension, a
    /// name with no extension gaining one.
    #[test]
    fn the_nand_goes_out_under_the_image_s_name() {
        let files: Vec<_> = beside_files("dies/ab12-0100/r3/final.nor", "Phone V 01.00.nor").collect();
        assert_eq!(
            files,
            [(
                "dies/ab12-0100/r3/final.nand".to_owned(),
                "Phone V 01.00.nand".to_owned()
            )]
        );
        let files: Vec<_> = beside_files(
            r"C:\ngfxe\images\mine.bin",
            "My phone Snapshot of 2026-12-19 10-00 UTC.nor",
        )
        .collect();
        assert_eq!(
            files,
            [(
                r"C:\ngfxe\images\mine.nand".to_owned(),
                "My phone Snapshot of 2026-12-19 10-00 UTC.nand".to_owned()
            )]
        );
        assert_eq!(
            beside_files("images/a.nor", "image").next().map(|f| f.1),
            Some("image.nand".to_owned())
        );
    }

    /// A snapshot's NOR goes out under the name, its NAND beside it; a medium no import takes beside an image stays out,
    /// and a phone of one flash memory gets its one file.
    #[test]
    fn a_snapshot_s_media_go_out_as_the_image_s_files() {
        let media = vec![
            medium("main.nor", b"nor"),
            medium("main.nand", b"nand"),
            medium("main.other", b"x"),
        ];
        assert_eq!(
            of_media("Mine Snapshot.nor", media),
            [
                ("Mine Snapshot.nor".to_owned(), b"nor".to_vec()),
                ("Mine Snapshot.nand".to_owned(), b"nand".to_vec())
            ]
        );
        assert_eq!(
            of_media("Mine.nor", vec![medium("main.nor", b"nor")]),
            [("Mine.nor".to_owned(), b"nor".to_vec())]
        );
        assert!(of_media("Mine.nor", Vec::new()).is_empty());
    }

    /// The files exported, picked together, are taken in as one image: the NAND beside the NOR, in either order.
    #[test]
    fn the_files_exported_import_as_one_image() {
        let name = "Phone V 01.00 Euro A.nor";
        let nand = beside_files("images/final.nor", name).next().expect("a NAND's name").1;
        assert_eq!(
            classify(&[name.to_owned(), nand.clone()]),
            [Place::Image(format!("images/{name}")), Place::Beside(0)]
        );
        assert_eq!(
            classify(&[nand, name.to_owned()]),
            [Place::Beside(1), Place::Image(format!("images/{name}"))]
        );
    }
}
