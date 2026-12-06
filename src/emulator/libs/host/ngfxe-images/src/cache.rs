// SPDX-License-Identifier: MPL-2.0

//! Where an image's files go in the die cache: its die and stamp exactly where the factory would put them (the layout
//! `ngfxe_emu_proto::factory` defines), and where a download waits until it is whole and checked. Paths are relative
//! to the `dies/` tree and `/`-separated: natively joined onto the folder, on the web the storage's own paths
//! (`dies/<build>/r<N>/final.nor` in OPFS).

use ngfxe_emu_proto::factory::{PARTIAL, die_path, stamp_path};

use crate::manifest::Image;

/// Where an image's die goes: exactly where the factory would put it.
#[must_use]
pub fn image_die(img: &Image) -> String {
    die_path(&img.build, img.factory)
}

/// Where an image's stamp goes.
#[must_use]
pub fn image_stamp(img: &Image) -> String {
    stamp_path(&img.build, img.factory)
}

/// Where an image's file waits while it comes down (a later fetch resumes it).
#[must_use]
pub fn partial(img: &Image) -> String {
    format!("{PARTIAL}/{}.part", crate::manifest::file_name(&img.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::image;

    #[test]
    fn the_factory_layout() {
        let img = image("ab12-0100");
        assert_eq!(image_die(&img), "ab12-0100/r3/final.nor");
        assert_eq!(image_stamp(&img), "ab12-0100/r3/stamp.json");
        assert_eq!(partial(&img), ".partial/ab12-0100-r3-m2.nor.gz.part");
        assert!(!crate::manifest::is_safe_name(PARTIAL), "never a build's name");
    }
}
