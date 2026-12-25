// SPDX-License-Identifier: MPL-2.0

//! Where an image's files go in the die cache: its die and stamp exactly where the factory would put them (the layout
//! `ngfxe_emu_proto::factory` defines), and where a download waits until it is whole and checked. Paths are relative
//! to the `dies/` tree and `/`-separated: natively joined onto the folder, on the web the storage's own paths
//! (`dies/<build>/r<N>/final.nor` in OPFS).
//!
//! An image judged by this ngfxe's one pair goes to its own revision's folder, so a die of another factory revision
//! keeps apart. The factory keeps every die it makes under its own revision (`ngfxe_emu_proto::FACTORY_REV`), whatever
//! the lay; for a lay with a revision of its own the two differ, and by its own number an image would land beside the
//! person's build of the same firmware, as a second image of it. An image of a lay of its own
//! ([`Image::of_own_lay`], every image of more than one medium among them) therefore goes to the factory's folder, where
//! another die of its build is found and kept ([`crate::offer::Local::Other`]).

use ngfxe_emu_proto::factory::{FACTORY_REV, PARTIAL, PROFILE, die_path, rev_dir, stamp_path};

use crate::manifest::{Image, Medium, medium_file_name};

/// The folder's revision an image goes to (module docs).
fn revision(img: &Image) -> u32 {
    if img.of_own_lay() { FACTORY_REV } else { img.factory }
}

/// Where an image's die goes: exactly where the factory would put it.
#[must_use]
pub fn image_die(img: &Image) -> String {
    die_path(&img.build, revision(img))
}

/// Where one of an image's other media goes: beside its die.
#[must_use]
pub fn image_medium(img: &Image, m: &Medium) -> String {
    format!("{}/{}", rev_dir(&img.build, revision(img)), m.name)
}

/// Where an image's stamp goes.
#[must_use]
pub fn image_stamp(img: &Image) -> String {
    stamp_path(&img.build, revision(img))
}

/// Where the translator's profile made for an image goes: beside its die, where its phones' sessions look for it.
#[must_use]
pub fn image_profile(img: &Image) -> String {
    format!("{}/{PROFILE}", rev_dir(&img.build, revision(img)))
}

/// Where an image's file waits while it comes down (a later fetch resumes it).
#[must_use]
pub fn partial(img: &Image) -> String {
    format!("{PARTIAL}/{}.part", crate::manifest::file_name(&img.id))
}

/// Where the file of one of an image's other media waits while it comes down.
#[must_use]
pub fn medium_partial(img: &Image, m: &Medium) -> String {
    format!("{PARTIAL}/{}.part", medium_file_name(&img.id, m.ext()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::{image, two_media};

    #[test]
    fn the_factory_layout() {
        let img = image("ab12-0100");
        assert_eq!(image_die(&img), "ab12-0100/r3/final.nor");
        assert_eq!(image_stamp(&img), "ab12-0100/r3/stamp.json");
        assert_eq!(partial(&img), ".partial/ab12-0100-r3-m2.nor.gz.part");
        assert!(!crate::manifest::is_safe_name(PARTIAL), "never a build's name");
    }

    /// A die of a lay of its own goes where the factory keeps its dies, its own revision aside, with its other media
    /// where it has any; one judged by the one pair to its own.
    #[test]
    fn a_die_of_two_media_goes_to_the_factory_s_folder() {
        let mut img = two_media("ab12-0200");
        img.factory = FACTORY_REV + 4;
        assert_eq!(image_die(&img), format!("ab12-0200/r{FACTORY_REV}/final.nor"));
        assert_eq!(image_stamp(&img), format!("ab12-0200/r{FACTORY_REV}/stamp.json"));
        assert_eq!(image_profile(&img), format!("ab12-0200/r{FACTORY_REV}/dsp-xlat.xlp"));
        let nand = img.media[0].clone();
        assert_eq!(
            image_medium(&img, &nand),
            format!("ab12-0200/r{FACTORY_REV}/final.nand")
        );
        assert_eq!(medium_partial(&img, &nand), ".partial/ab12-0200-r3-m2.nand.gz.part");
        // one medium of a lay of its own: the same folder; of the one pair, its own revision's
        img.media.clear();
        assert_eq!(image_die(&img), format!("ab12-0200/r{FACTORY_REV}/final.nor"));
        img.procedure.clear();
        assert_eq!(image_die(&img), format!("ab12-0200/r{}/final.nor", FACTORY_REV + 4));
    }
}
