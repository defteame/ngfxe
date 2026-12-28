// SPDX-License-Identifier: MPL-2.0

//! What an import takes in, both hosts' rule: a file that is to be an image (one picked or dropped on its own, a
//! folder's image-named file, a die cache's die: `ngfxe_app_model::store::layout::classify`) is identified from its
//! bytes before anything is written or remembered, as a listing identifies one ([`identify_file`]). Only an image of a
//! phone ngfxe runs is kept (the browser's storage) or listed (the desktop's recent list): one that runs, of a model
//! the support table lists ([`Models::runs`]). Any other is left out, and the import's report says why ([`judge`]): not
//! a flash image; the firmware of a phone ngfxe does not run, named as Home names it; the flash image of a model this
//! version leaves out, one being brought up ([`held_back_words`]: its family's images are read by their own rule here,
//! whatever the build); or where the file belongs instead (a skin on the Skins page, phone content by *Install
//! content…*, firmware files on their model's page).
//!
//! Never judged: the rest of a firmware set taken in beside an image, which fails identification on its own and is used
//! with it. That is a die cache's stamp, origin and DSP translator profile beside a die (a listing reads them there),
//! an ngfxe phone folder's files (options, clock, snapshots beside its die) and an exported phone's zip. A language
//! pack or a content image on its own is not among them: the app runs a whole die (`--flash`) or an MCU image alone
//! (`--firmware`), never an image beside a language pack, and a package's parts make a die only through a build, which
//! has its own picker. One picked as an image is left out, with the way to the build where its name says it is a
//! package's.
//!
//! What a storage already held (kept before imports were judged) meets the same rule at a listing
//! ([`Models::unusable`]): the browser's copies removed, the desktop's recent list rid of the entry, the file itself
//! never touched, said once in a notice ([`removed_words`]). Only a file whose bytes or size were judged is removed,
//! never one that could not be read.

use std::path::Path;

use ngfxe_app_model::content::{self, PACKAGE_EXTS};
use ngfxe_app_proto::protocol::LeftOut;
use ngfxe_catalogue::held::{HeldBack, held_back, held_back_of_family};
use ngfxe_fw_mcu::ident::IdentError;

use crate::image::{PhoneImage, STAGE_MAX, identify_file, identity_of, model_name};

/// The models ngfxe runs, by their type designators: the support table's (`ngfxe_catalogue::support::table`, the
/// models Home's *Start new* lists) — read once by whoever judges, for all the files of its import or its listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Models(Vec<String>);

impl Models {
    /// The support table's models, read now.
    #[cfg(not(any(feature = "tiku", feature = "wd2", feature = "upp-omap1")))]
    #[must_use]
    pub fn read() -> Models {
        Models(
            ngfxe_catalogue::support::table()
                .models
                .into_iter()
                .map(|m| m.product)
                .collect(),
        )
    }

    /// Whether ngfxe runs the model `product` (a type designator): one of the table's models.
    #[must_use]
    pub fn runs(&self, product: &str) -> bool {
        !product.is_empty() && self.0.iter().any(|m| m == product)
    }

    /// Whether no phone ngfxe runs can take the image `img`, judged from the file itself ([`PhoneImage::judged`]): one
    /// that does not run, or one of a model ngfxe does not run. Never a file that could not be read.
    #[must_use]
    pub fn unusable(&self, img: &PhoneImage) -> bool {
        img.judged && !(img.ok && self.runs(&img.product))
    }
}

/// What an import makes of a file that is to be an image, its bytes `bytes`, named `name` (the person's name for it),
/// to be kept at `path`: the image identified, to be kept; else the file left out, and why. `models`: the models ngfxe
/// runs ([`Models::read`]).
///
/// # Errors
/// The file left out, for a file no phone ngfxe runs can take.
pub fn judge(models: &Models, path: &Path, name: &str, bytes: &[u8]) -> Result<PhoneImage, LeftOut> {
    let mut img = PhoneImage::at(path);
    identify_file(&mut img, bytes);
    if models.unusable(&img) {
        let family = img.held.map(|h| h.family.to_owned());
        return Err(LeftOut {
            family,
            ..LeftOut::new(name, why(models, &img, name, bytes))
        });
    }
    Ok(img)
}

/// A file larger than any image a phone takes ([`STAGE_MAX`], the staging's bound), left out by its size alone,
/// nothing of it read; `None` for one an import reads to judge ([`judge`]).
#[must_use]
pub fn too_large(name: &str, size: u64) -> Option<LeftOut> {
    (size > STAGE_MAX).then(|| LeftOut::new(name, elsewhere(name).unwrap_or_else(|| NOT_AN_IMAGE.to_owned())))
}

/// Why an import leaves out the image `img` (identified from `bytes`), as the page shows it: the firmware it is, where
/// its identity block names one; else, for an image of a family this build leaves out by its marks
/// ([`family_built_without`]), its family's model with an image as long; else where its name says it belongs; else what
/// it is not.
fn why(models: &Models, img: &PhoneImage, name: &str, bytes: &[u8]) -> String {
    match identity_of(name, bytes) {
        Some(Ok(id)) if models.runs(&id.product) => return format!("{}: {}", firmware_of(&id.product), img.why),
        Some(Ok(id)) => {
            // a model of a family this build leaves out (being brought up): ngfxe runs it where the family is offered
            return match held_back(&id.product) {
                Some(h) => held_back_words(h),
                None => format!("{}: ngfxe does not run this phone", firmware_of(&id.product)),
            };
        }
        Some(Err(IdentError::TwoProducts { first, second })) => {
            return format!("a flash image naming two phones ({first} and {second}): no phone can run it");
        }
        _ => {}
    }
    // an image of a family whose identity only the family's own reading finds (a WD2 die's): where this build leaves
    // the family out, its model; where it has it, what that reading says
    match family_of_head(bytes) {
        Some(f) if !BUILT.contains(&f) => {
            return match held_back_of_family(f, bytes.len() as u64) {
                Some(h) => held_back_words(h),
                None => HELD_BACK_UNNAMED.to_owned(),
            };
        }
        Some(_) if !img.why.is_empty() => return img.why.clone(),
        _ => {}
    }
    if let Some(w) = elsewhere(name) {
        return w;
    }
    if img.size == 0 { "an empty file" } else { NOT_AN_IMAGE }.to_owned()
}

/// A model's firmware, named as Home names the model: `the <name>'s firmware (<designator>)`, or by its designator alone
/// where the catalogue names it nothing else.
fn firmware_of(product: &str) -> String {
    let name = model_name(product);
    if name == product {
        format!("the {product}'s firmware")
    } else {
        format!("the {name}'s firmware ({product})")
    }
}

/// Why an import leaves out an image of a model this build leaves out (`ngfxe_catalogue::held`): what the image is, and
/// that the model is not in this version. True wherever the family is not offered: in a version that holds it back,
/// and on a page where its Release flag is off.
#[must_use]
pub fn held_back_words(h: HeldBack) -> String {
    format!(
        "This is the {}'s flash image ({}). {}",
        h.model,
        h.product,
        not_here_words(h)
    )
}

/// What a phone of a model this build leaves out says in place of Start.
#[must_use]
pub fn not_here_words(h: HeldBack) -> String {
    let short = h.model.strip_prefix("Nokia ").unwrap_or(h.model);
    format!("The {short} isn't available in this version of ngfxe yet.")
}

/// Why an import leaves out an image of a family this build leaves out where no model's image is as long: a dump or a
/// cut copy, say.
pub const HELD_BACK_UNNAMED: &str =
    "This is firmware of a Nokia phone that isn't available in this version of ngfxe yet.";

/// Why an import leaves out a file that is none of the others.
pub const NOT_AN_IMAGE: &str = "not a flash image";

/// Where a file an import leaves out belongs, by its name's extension, when the app takes it elsewhere: a skin package,
/// a phone's content (the kinds *Install content…* offers, `ngfxe_app_model::content::KINDS`), a firmware package's
/// installer or product file.
#[must_use]
pub fn elsewhere(name: &str) -> Option<String> {
    let ext = content::ext_of(name);
    if ext == ngfxe_skin::v5::EXTENSION {
        return Some("a skin: import it in the Skin editor (Import…)".to_owned());
    }
    if let Some(kind) = content::offered_words(&ext) {
        return Some(format!(
            "{kind}: install it on a running phone (Phone › Install content…)"
        ));
    }
    PACKAGE_EXTS
        .contains(&ext.as_str())
        .then(|| "a firmware file: make a flash image of it on its model's page (New from firmware files)".to_owned())
}

/// Where a host keeps what an import took in, for [`removed_words`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// A copy in the browser's storage.
    Copy,
    /// An entry of the desktop's recent list (the file where it is).
    Listed,
}

/// The notice for the files `names` a listing found that no phone ngfxe runs can take, kept from before imports were
/// judged: the browser's copies removed, the desktop's entries taken off its list, the files the person picked
/// untouched either way. The first three named, then how many more.
#[must_use]
pub fn removed_words(names: &[String], kept: Kept) -> String {
    let n = names.len();
    let files = if n == 1 {
        "1 file".to_owned()
    } else {
        format!("{n} files")
    };
    let mut shown = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if n > 3 {
        shown.push_str(&format!(" and {} more", n - 3));
    }
    match (kept, n == 1) {
        (Kept::Copy, true) => format!("Removed {files} no phone can run: {shown}. The file you picked is untouched."),
        (Kept::Copy, false) => {
            format!("Removed {files} no phone can run: {shown}. The files you picked are untouched.")
        }
        (Kept::Listed, true) => {
            format!("Took {files} no phone can run off the list: {shown}. The file itself is untouched.")
        }
        (Kept::Listed, false) => {
            format!("Took {files} no phone can run off the list: {shown}. The files themselves are untouched.")
        }
    }
}

// a family being brought up built in (the shell's `tiku`, `wd2`, `upp-omap1`): its models among those an import keeps
#[cfg(any(feature = "tiku", feature = "wd2", feature = "upp-omap1"))]
impl Models {
    /// The support table's models and the models of the families the table leaves out ([`bringup_models`]), read now:
    /// the app offers both.
    #[must_use]
    pub fn read() -> Models {
        let table = ngfxe_catalogue::support::table().models.into_iter();
        Models(table.chain(bringup_models()).map(|m| m.product).collect())
    }
}

/// The models of the families being brought up that this build holds, each as the support table would list it were
/// its family offered (the table leaves such a family out: `ngfxe_catalogue::support::table_of`), in the table's
/// order: what the app offers beside the table. `@ngfxe/core`'s `generated/firmware-<family>.json` is the same
/// rows, which the catalogue's pair writes.
#[cfg(any(feature = "tiku", feature = "wd2", feature = "upp-omap1"))]
#[must_use]
pub fn bringup_models() -> Vec<ngfxe_catalogue::support::ModelSupport> {
    use ngfxe_catalogue::{CATALOGUE, Catalogue};
    use ngfxe_desc::{Family, FamilyStatus};
    static OFFERED: std::sync::OnceLock<Catalogue> = std::sync::OnceLock::new();
    let bringup = |f: &Family| f.status == FamilyStatus::Bringup;
    let offered = OFFERED.get_or_init(|| {
        let families: Vec<&'static Family> = CATALOGUE
            .families
            .iter()
            .map(|f| -> &'static Family {
                if bringup(f) {
                    Box::leak(Box::new(Family {
                        status: FamilyStatus::Supported,
                        ..**f
                    }))
                } else {
                    f
                }
            })
            .collect();
        Catalogue {
            families: Box::leak(families.into_boxed_slice()),
        }
    });
    let ours = |product: &str| {
        CATALOGUE
            .families
            .iter()
            .filter(|f| bringup(f))
            .any(|f| f.products.iter().any(|p| p.designator == product))
    };
    ngfxe_catalogue::support::table_of(offered)
        .models
        .into_iter()
        .filter(|m| ours(&m.product))
        .collect()
}

/// The first address of a WD2 core's digest entry 1, the core ROM's: `0x50009000` on every core read \[C:run: 18 of 18
/// 7610 cores; `ngfxe_fw_mcu::wd2::CORE_ENTRY`\].
const WD2_CORE_FROM: u32 = 0x5000_9000;

/// A family's two marks at an image's head: each its offset and its four bytes.
pub type Marks = [(usize, [u8; 4]); 2];

/// The families being brought up whose web modules a page loads apart, each with the bytes its images carry at their
/// head, each at its offset. The TIKU family's images carry their header's two marks, plaintext whether the image is
/// enciphered or not (`ngfxe_fw_mcu::LITTLE_ENDIAN_MARKS`, the rule the shell and the session's opener read such an
/// image by). The WD2 family's dies carry, in their plaintext boot block below the window, their ROM header's base
/// (`ngfxe_fw_mcu::wd2::ROM_BASE` at `+0x8C`) and their digest table's core entry's first address (one entry up from
/// `ngfxe_fw_mcu::wd2::DIGESTS_AT`), both of which the shell's reading of a WD2 die requires; a variant re-stamps
/// neither. `@ngfxe/core`'s `generated/family-marks.json` is this table, which the pair in `tests/intake.rs` writes.
pub const FAMILY_MARKS: [(&str, Marks); 2] = [
    ("tiku", ngfxe_fw_mcu::LITTLE_ENDIAN_MARKS),
    (
        "wd2",
        [
            (0x8C, ngfxe_fw_mcu::wd2::ROM_BASE.to_le_bytes()),
            (
                ngfxe_fw_mcu::wd2::DIGESTS_AT + ngfxe_fw_mcu::wd2::ENTRY_LEN,
                WD2_CORE_FROM.to_le_bytes(),
            ),
        ],
    ),
];

/// The families in bring-up this build is built with.
const BUILT: &[&str] = &[
    #[cfg(feature = "tiku")]
    "tiku",
    #[cfg(feature = "wd2")]
    "wd2",
    #[cfg(feature = "upp-omap1")]
    "upp-omap1",
];

/// The family an image is of by the marks at its head (`head`, its first bytes: [`FAMILY_MARKS`]); `None` for an image
/// of today's families or no image.
#[must_use]
pub fn family_of_head(head: &[u8]) -> Option<&'static str> {
    FAMILY_MARKS
        .iter()
        .find(|(_, marks)| {
            marks
                .iter()
                .all(|(at, bytes)| head.get(*at..at.saturating_add(4)) == Some(bytes.as_slice()))
        })
        .map(|(family, _)| *family)
}

/// The family an image is of by the marks at its head ([`family_of_head`]), where this build is built without it: its
/// family's module judges it, never this build. A page's module of one family keeps the images of another in its
/// storage for that module (`ngfxe-app-driver`'s web library), where a judgement of its own would remove them.
#[must_use]
pub fn family_built_without(head: &[u8]) -> Option<&'static str> {
    family_of_head(head).filter(|family| !BUILT.contains(family))
}

/// The model the image `bytes` (named `name`) is of, where this build is built without its family: by its identity block
/// where every build reads it (a TIKU image's; a two-node phone's, whose modem's image is a UPP phone's and has no marks
/// of a family at its head), else by its family's marks ([`family_built_without`]) and its length (a WD2 die's). `None`
/// for any other image, and for no image.
#[must_use]
pub fn held_image(name: &str, bytes: &[u8]) -> Option<HeldBack> {
    match identity_of(name, bytes) {
        Some(Ok(id)) => held_back(&id.product).filter(|h| !BUILT.contains(&h.family)),
        _ => held_back_of_family(family_built_without(bytes)?, bytes.len() as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The family being brought up offers its models with their builds, as the page's generated table has them
    /// (`@ngfxe/core`'s `firmware-<family>.json`), so a model is offered to build from a person's package. One no build
    /// is registered of yet is listed without any, so its die is still taken.
    #[cfg(any(feature = "tiku", feature = "wd2", feature = "upp-omap1"))]
    #[test]
    fn the_families_in_bring_up_offer_their_builds() {
        let rows = bringup_models();
        assert!(!rows.is_empty());
        for m in &rows {
            let mut products = ngfxe_catalogue::CATALOGUE.products();
            let product = products.find(|p| p.designator == m.product).expect("registered");
            assert_eq!(m.builds.is_empty(), product.builds.is_empty(), "{}", m.product);
        }
    }

    /// Every kind *Install content…* offers is sent there, and no other.
    #[test]
    fn every_offered_content_kind_is_named() {
        for ext in content::offered() {
            assert!(elsewhere(&format!("x.{ext}")).is_some(), "{ext}");
        }
        assert_eq!(
            elsewhere("x.amr").as_deref(),
            Some("a recording: install it on a running phone (Phone › Install content…)")
        );
        assert_eq!(elsewhere("x.nor"), None);
        assert_eq!(elsewhere("noname"), None);
        assert!(elsewhere("X.NGFXE-SKIN").is_some_and(|w| w.starts_with("a skin:")));
        assert!(elsewhere("setup.EXE").is_some_and(|w| w.contains("New from firmware files")));
    }

    /// A file larger than any image is judged by its size, unread: its line says where it goes, or what it is not.
    #[test]
    fn a_file_larger_than_any_image_is_left_out_unread() {
        assert_eq!(too_large("a.nor", STAGE_MAX), None);
        assert_eq!(
            too_large("film.bin", STAGE_MAX + 1),
            Some(LeftOut::new("film.bin", "not a flash image"))
        );
        assert!(too_large("big.jar", STAGE_MAX + 1).is_some_and(|l| l.why.starts_with("a Java app")));
    }

    #[test]
    fn the_notice_names_the_files_and_what_was_left() {
        let one = ["Poly3D.jar".to_owned()];
        assert_eq!(
            removed_words(&one, Kept::Copy),
            "Removed 1 file no phone can run: Poly3D.jar. The file you picked is untouched."
        );
        assert_eq!(
            removed_words(&one, Kept::Listed),
            "Took 1 file no phone can run off the list: Poly3D.jar. The file itself is untouched."
        );
        let five: Vec<String> = ["a", "b", "c", "d", "e"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(
            removed_words(&five, Kept::Copy),
            "Removed 5 files no phone can run: a, b, c and 2 more. The files you picked are untouched."
        );
    }

    /// A file that could not be read is never judged unusable: its verdict is not its content's.
    #[test]
    fn a_file_not_read_is_never_unusable() {
        let models = Models::read();
        let gone = PhoneImage {
            why: "cannot be read".to_owned(),
            ..PhoneImage::default()
        };
        assert!(!models.unusable(&gone));
        let read = PhoneImage { judged: true, ..gone };
        assert!(models.unusable(&read));
    }

    /// An image headed by a family's marks is of that family; it is another module's to judge only where this build is
    /// built without the family. A file with no marks, or short of them, is of none.
    #[test]
    fn an_image_of_a_family_this_build_lacks_is_another_module_s() {
        for (family, marks) in FAMILY_MARKS {
            let mut head = vec![0xFF_u8; 0x9000];
            for (at, bytes) in marks {
                head[at..at + 4].copy_from_slice(&bytes);
            }
            let built = BUILT.contains(&family);
            assert_eq!(family_of_head(&head), Some(family));
            assert_eq!(family_built_without(&head), (!built).then_some(family), "{family}");
            assert_eq!(
                family_built_without(&head[..marks[1].0]),
                None,
                "{family}: its marks cut"
            );
        }
        assert_eq!(family_built_without(&vec![0xFF_u8; 0x9000]), None);
        assert_eq!(family_built_without(&[]), None);
    }
}
