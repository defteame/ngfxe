// SPDX-License-Identifier: MPL-2.0

//! The library as both hosts list it: which images and kept phones its panels and options are listed by, a machine
//! panel's rows, the face a phone is drawn with, a die cache's current die; one implementation over the facts each host
//! read of its storage ([`crate::cards`]' shape: facts in, the page's values out). A host only reads: the web core the
//! browser's storage, awaited; the desktop's core its folders.
//!
//! Where the hosts' words differ, the words are a fact the host gives: where a kept phone's state is
//! ([`PanelFacts::place`]), whether a row is a kept phone's own ([`PanelFacts::source`]).

use ngfxe_app_model::folder::ImageStamp;
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::library::Panel;
use ngfxe_emu_proto::factory::rev_number;

use crate::image::PhoneImage;

/// The keys the library's panels and options are listed by for its images, in the order found: every image by its path,
/// as its card is (`ngfxe_app_proto::library::ImageCard::key`). A die in two places is two cards of one phone folder,
/// and a page asks what each of them is by that card's own key.
#[must_use]
pub fn listed(images: &[PhoneImage]) -> Vec<(String, &PhoneImage)> {
    images.iter().map(|img| (img.path.display().to_string(), img)).collect()
}

/// The kept phones listed after the images: each one whose folder is no image's (imported, or its image rebuilt since),
/// by folder; `slug` is a kept phone's folder name.
#[must_use]
pub fn unlisted<'a, P>(images: &[PhoneImage], phones: &'a [P], slug: impl Fn(&P) -> String) -> Vec<&'a P> {
    let listed: Vec<String> = images.iter().map(PhoneImage::slug).collect();
    phones.iter().filter(|p| !listed.contains(&slug(p))).collect()
}

/// The face of an image's machine, with the imported skins that fit its board listed too; the default face for an image
/// that resolves to no machine. (A board's own face, from its card, is `face::face_of`.)
#[must_use]
pub fn face_with_installed(img: &PhoneImage, installed: &[crate::skin::Listed]) -> Face {
    let Some(m) = &img.machine else {
        return Face::default();
    };
    let mut face = m.face.clone();
    if !installed.is_empty() {
        crate::skin::with_installed(&mut face, &m.board_id, installed);
    }
    face
}

/// What a host read for a machine panel ([`panel`]).
#[derive(Clone, Debug)]
pub struct PanelFacts<'a> {
    /// The image the row runs, identified.
    pub img: &'a PhoneImage,
    /// Its phone folder holds a die: the phone's state is kept.
    pub kept: bool,
    /// Where the kept state is, in the host's words (the desktop's folder; `this browser's phones/<slug>`).
    pub place: &'a str,
    /// A kept phone's own row: what its folder records of where its die came from (the `Source` row). `None`: an
    /// image's row (`File`, and `Factory` for a die the factory stamped).
    pub source: Option<&'a ImageStamp>,
    /// The phone folder is there (Reset to factory state…, Open folder).
    pub has_folder: bool,
    /// The installed skin packages the host uses (those that fit the board join its face).
    pub installed: &'a [crate::skin::Listed],
    /// Something to know, when the host found something (the image rebuilt since a phone was kept from it).
    pub note: Option<String>,
}

/// A row's machine panel, its rows in fixed order: Firmware, Image, Board, Silicon, Companion, Fitted, Machine, Entry,
/// State, then Source or File (and Factory). An image that cannot run says why and names its file.
#[must_use]
pub fn panel(f: &PanelFacts<'_>) -> Panel {
    let img = f.img;
    let mut p = Panel::default();
    if !img.ok {
        p.why = Some(img.why.clone());
        p.row("File", img.path.display().to_string());
        return p;
    }
    p.row(
        "Firmware",
        format!("{} V {}, built {}", img.product, img.version, img.date),
    );
    p.row(
        "Flash image",
        if img.whole_die {
            "a whole die: MCU, language pack, content"
        } else {
            "an MCU image only: no language pack or content"
        },
    );
    if let Some(m) = &img.machine {
        p.row("Board", format!("{} -- {}", m.board_id, m.board_title));
        p.row("Silicon", m.silicon.clone());
        p.row("Companion", m.companion.clone());
        p.row("Fitted", m.fitted.clone());
        p.row("Machine", m.config.clone());
    }
    if let Some(e) = img.entry {
        p.row("Entry", format!("0x{e:08X}"));
    }
    p.row(
        "State",
        if f.kept {
            format!("kept from an earlier session ({})", f.place)
        } else {
            "new: as the image has it".to_owned()
        },
    );
    match f.source {
        Some(st) => p.row(
            "Source",
            if st.source_unknown() {
                format!("unknown (imported from {})", st.imported_from)
            } else {
                format!("{} (SHA-256 {}…)", st.source, st.sha256.get(..16).unwrap_or(""))
            },
        ),
        None => {
            p.row(
                "File",
                format!(
                    "{} (SHA-256 {}…)",
                    img.path.display(),
                    img.sha256_hex().get(..16).unwrap_or("")
                ),
            );
            if let Some((b, r, _)) = &img.factory {
                p.row("Factory", format!("{b}, revision {r}"));
            }
        }
    }
    p.note.clone_from(&f.note);
    p.face = img.machine.as_ref().map(|_| face_with_installed(img, f.installed));
    p.has_folder = f.has_folder;
    p.kept = f.kept;
    p
}

/// A build folder's revision folders (`r<N>`) among `names`, newest first: the order a host looks in for the build's
/// current die, the first that holds a `final.nor` (a die of an older factory revision is not the build's); of two
/// folders that spell one revision, the first listed.
#[must_use]
pub fn revisions<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut revs: Vec<(u32, &str)> = names.into_iter().filter_map(|n| Some((rev_number(n)?, n))).collect();
    revs.sort_by_key(|(n, _)| core::cmp::Reverse(*n));
    revs.into_iter().map(|(_, n)| n).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::image::MachineInfo;

    fn image(path: &str, version: &str, sha: u8) -> PhoneImage {
        PhoneImage {
            path: PathBuf::from(path),
            name: path.to_owned(),
            ok: true,
            whole_die: true,
            product: "AB-12".to_owned(),
            version: version.to_owned(),
            date: "31-01-05".to_owned(),
            entry: Some(0x0100_0084),
            sha256: [sha; 32],
            size: 4,
            ..PhoneImage::default()
        }
    }

    #[test]
    fn a_die_two_places_hold_is_listed_at_each_and_a_kept_phone_of_no_image_after() {
        let broken = PhoneImage {
            path: PathBuf::from("images/junk.bin"),
            why: "not a flash image".to_owned(),
            ..PhoneImage::default()
        };
        let images = [
            image("recent/a.fls", "06.34", 1),
            broken.clone(),
            image("dies/ab12-0100/r3/final.nor", "06.34", 1),
            image("dies/ab12-0200/r3/final.nor", "04.08", 2),
            broken,
        ];
        let listed: Vec<String> = listed(&images).into_iter().map(|(key, _)| key).collect();
        assert_eq!(
            listed,
            [
                "recent/a.fls",
                "images/junk.bin",
                "dies/ab12-0100/r3/final.nor",
                "dies/ab12-0200/r3/final.nor",
                "images/junk.bin"
            ],
            "the cache's copy of the recent image's die has a card of its own: its panel is asked by that card's key"
        );
        let phones = [images[0].slug(), "imported".to_owned(), images[3].slug()];
        let after: Vec<&String> = unlisted(&images, &phones, Clone::clone);
        assert_eq!(after, [&"imported".to_owned()]);
    }

    #[test]
    fn a_panels_rows_are_in_the_order_of_record_and_the_hosts_words_are_facts() {
        let mut img = image("dies/ab12-0100/r3/final.nor", "06.34", 1);
        img.machine = Some(MachineInfo {
            board_id: "ab12-0100".to_owned(),
            board_title: "a board".to_owned(),
            silicon: "s".to_owned(),
            companion: "c".to_owned(),
            fitted: "f".to_owned(),
            config: "m".to_owned(),
            ..MachineInfo::default()
        });
        img.factory = Some(("ab12-0100".to_owned(), 3, "ab".to_owned()));
        let facts = PanelFacts {
            img: &img,
            kept: true,
            place: "this browser's phones/x",
            source: None,
            has_folder: true,
            installed: &[],
            note: None,
        };
        let p = panel(&facts);
        let labels: Vec<&str> = p.rows.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Firmware",
                "Flash image",
                "Board",
                "Silicon",
                "Companion",
                "Fitted",
                "Machine",
                "Entry",
                "State",
                "File",
                "Factory"
            ]
        );
        assert_eq!(p.rows[0].1, "AB-12 V 06.34, built 31-01-05");
        assert_eq!(p.rows[7].1, "0x01000084");
        assert_eq!(p.rows[8].1, "kept from an earlier session (this browser's phones/x)");
        assert_eq!(p.rows[9].1, "dies/ab12-0100/r3/final.nor (SHA-256 0101010101010101…)");
        assert_eq!(p.rows[10].1, "ab12-0100, revision 3");
        assert!(p.kept && p.has_folder && p.face.is_some() && p.why.is_none());
        // a kept phone's own row: where its die came from, in place of the file's rows
        let stamp = ImageStamp {
            source: "D:/fw/a.fls".to_owned(),
            sha256: "ff".repeat(32),
            ..ImageStamp::default()
        };
        let own = panel(&PanelFacts {
            kept: false,
            source: Some(&stamp),
            note: Some("rebuilt".to_owned()),
            ..facts.clone()
        });
        assert_eq!(own.rows[8], ("State".to_owned(), "new: as the image has it".to_owned()));
        assert_eq!(
            own.rows[9],
            (
                "Source".to_owned(),
                "D:/fw/a.fls (SHA-256 ffffffffffffffff…)".to_owned()
            )
        );
        assert_eq!((own.rows.len(), own.note.as_deref()), (10, Some("rebuilt")));
        let imported = ImageStamp {
            imported_from: "a zip".to_owned(),
            ..ImageStamp::default()
        };
        let p = panel(&PanelFacts {
            source: Some(&imported),
            ..facts.clone()
        });
        assert!(imported.source_unknown());
        assert_eq!(p.rows[9].1, "unknown (imported from a zip)");
        // an image that cannot run: why, and its file
        let broken = PhoneImage {
            path: PathBuf::from("junk.bin"),
            why: "not a flash image".to_owned(),
            ..PhoneImage::default()
        };
        let p = panel(&PanelFacts { img: &broken, ..facts });
        assert_eq!(p.why.as_deref(), Some("not a flash image"));
        assert_eq!(p.rows, [("File".to_owned(), "junk.bin".to_owned())]);
        assert!(
            !p.kept && !p.has_folder && p.face.is_none(),
            "nothing kept is said of it"
        );
    }

    #[test]
    fn a_builds_current_die_is_looked_for_newest_revision_first() {
        assert_eq!(
            revisions(["r2", "final.nor", "r10", "notes", "r3", "R3", "rx"]),
            ["r10", "r3", "R3", "r2"],
            "by number, not by name; of two spellings of one revision the one listed first; the rest is no revision"
        );
        assert!(revisions(["final.nor", "stamp.json"]).is_empty());
    }
}
