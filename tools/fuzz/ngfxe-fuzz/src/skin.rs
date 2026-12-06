// SPDX-License-Identifier: MPL-2.0

//! A person's skin package (`ngfxe-skin`, the `ngfxe.skin/5` format), as the apps read it from a dropped folder or a
//! `.ngfxe-skin`: the archive and the folder it holds, the manifest (`skin.json`), the SVG profile a picture is held
//! to, outlines brought in from a drawing, SVG path data, and the pictures' headers and decoders.

use ngfxe_skin::convert::{self, Options, Shape};
use ngfxe_skin::device::Device;
use ngfxe_skin::image::Format;
use ngfxe_skin::picture;
use ngfxe_skin::v5::{Folder, Package, svg};

use crate::{pick, text};

/// The view the seeds' drawings are imported into, and its picture's size.
pub const VIEW: &str = "plain/front@open";
/// The size of [`VIEW`]'s picture.
pub const SIZE: [u16; 2] = [40, 80];

/// The phone the seeds' package fits: twelve keys and a few more, one display.
#[must_use]
pub fn face() -> Device {
    let keys = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#", "up", "down", "select", "send", "end",
    ];
    Device::board("xy1-0100", "XY-1", keys.iter().map(|k| (*k, Vec::new())), [24, 20])
}

/// The package the drawings are imported into ([`crate::seeds::skin_manifest`]).
fn package() -> Option<Package> {
    Package::parse(&crate::seeds::skin_manifest()).ok()
}

/// Every reader of a skin package, by selector: the archive, the manifest, an SVG profile, a drawing's outlines, SVG
/// path data, a picture.
pub fn skin(data: &[u8]) {
    let (sel, rest) = pick(data);
    let face = face();
    match sel % 6 {
        0 => {
            let Ok((folder, _)) = Folder::from_zip(rest) else {
                return;
            };
            let _ = folder.check_to_ship();
            let _ = folder.check_to_export(&[]);
            let _ = folder.package.fit(&face);
            let again = folder.to_stored_zip().expect("a folder that read writes as an archive");
            let (back, _) = Folder::from_zip(&again).expect("an archive written of a folder that read reads");
            assert!(
                back.package == folder.package && back.contents() == folder.contents(),
                "a folder written as an archive did not read back to itself"
            );
        }
        1 => {
            let Ok(p) = Package::parse(&text(rest)) else { return };
            let _ = p.check();
            let _ = p.check_to_ship();
            let _ = p.fit(&face);
            let canonical = p.to_json();
            let back = Package::parse(&canonical).expect("a package's canonical text reads");
            assert!(back == p, "a package's canonical text read back to another package");
            assert_eq!(back.to_json(), canonical, "the canonical text is not its own");
        }
        2 => {
            let _ = svg::profile(rest);
        }
        3 => {
            let Some(p) = package() else { return };
            let Ok(i) = svg::import(&p, VIEW, rest, SIZE, &face) else {
                return;
            };
            let _ = i.lines();
            assert!(
                Package::parse(&i.package.to_json()).is_ok_and(|back| back == i.package),
                "a package an import gave did not write and read back as it is"
            );
            let _ = svg::export(&i.package, VIEW, SIZE);
        }
        4 => {
            let Ok(paths) = convert::parse_path(&text(rest)) else {
                return;
            };
            for segs in paths.into_iter().take(64) {
                if let Ok((ring, _)) = convert::ring_of(&Shape::Path(segs), &Options::IMPORT) {
                    let _ = ring.fault();
                    let _ = convert::draw(&ring);
                    let _ = svg::path_data(&ring);
                }
            }
        }
        _ => {
            let Some(format) = Format::sniff(rest) else { return };
            let _ = format.size_of(rest);
            let _ = ngfxe_skin::image::webp_lossless(rest);
            let _ = picture::decode(rest, format);
        }
    }
}
