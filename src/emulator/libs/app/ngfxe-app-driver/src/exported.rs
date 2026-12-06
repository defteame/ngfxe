// SPDX-License-Identifier: MPL-2.0

//! *Export phone instance*'s zip as both hosts' imports recognise it (the web's library import, the desktop's): the
//! phone's folder under its name (`ngfxe_app_shell::zip`), known by its name (a `.zip`) or by its content whatever its
//! name (a zip archive holding one phone folder, `ngfxe_app_shell::zip::instance`, like a renamed download). A `.zip`
//! that holds no phone is refused; any other file, including one that only starts like a zip, goes where the import's
//! own rules put it (the web's `layout::classify`, the desktop's list by path).
//!
//! An image or die that starts with a zip's signature by chance is no phone's zip: it must read as a whole archive (end
//! record, directory, each member's CRC-32) holding a phone's folder (its `media/upp.nor`) to be one.

use ngfxe_app_shell::zip::{Instance, instance};

/// A zip archive's first bytes: a local file header's signature (PKWARE's APPNOTE 6.3.10, §4.3.7).
const SIGNATURE: &[u8] = b"PK\x03\x04";

/// What an import makes of a file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Taken {
    /// An exported phone: its folder's name and files, to be taken in.
    Phone(Instance),
    /// A `.zip` that holds no phone, or several, or does not read: refused, in these words.
    Refused(String),
    /// Any other file: the import's own rules say where it goes.
    Other,
}

/// Whether a file's name says it is a zip: a `.zip`, in any case.
fn named_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// Whether an import reads the file `name` whole for [`take`], given its first bytes `head` (as many as [`SIGNATURE`]
/// has, where the file has them): a `.zip` by its name, a zip archive by its signature whatever its name.
pub(crate) fn worth_reading(name: &str, head: &[u8]) -> bool {
    named_zip(name) || head.starts_with(SIGNATURE)
}

/// What an import makes of the file `name` whose bytes are `bytes`.
pub(crate) fn take(name: &str, bytes: &[u8]) -> Taken {
    if !worth_reading(name, bytes) {
        return Taken::Other;
    }
    match instance(bytes) {
        Ok(i) => Taken::Phone(i),
        Err(e) if named_zip(name) => Taken::Refused(e),
        Err(_) => Taken::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::folder::{MEDIA_DIR, NOR_FILE};
    use ngfxe_app_model::store::layout::{self, IMAGES, Place};
    use ngfxe_app_shell::zip::Zip;

    /// A phone folder's flash file, by its path in the folder, as the folder's layout names it.
    fn medium() -> String {
        format!("{MEDIA_DIR}/{NOR_FILE}")
    }

    /// A zip of `files` (each its path in the archive and its bytes), as *Export phone instance* writes one.
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = Zip::new();
        for (name, bytes) in files {
            z.add(name, bytes, 1_790_000_000).unwrap();
        }
        z.finish().unwrap()
    }

    /// A browser's name for a download it was not told the name of.
    const MADE_UP: &str = "3f2a9c1e-5b7d-4e08-9a61-0c4d2e8f7b13";

    #[test]
    fn a_phone_s_zip_is_known_by_what_it_holds_whatever_its_name() {
        let memory = vec![0xA5_u8; 4096];
        let m = medium();
        let zip = zip_of(&[
            (format!("desk-phone/{m}").as_str(), &memory),
            ("desk-phone/rtc.txt", b"seconds=5\n"),
        ]);
        // its place by the import's own rules: a file on its own is a flash image
        assert_eq!(
            layout::classify(&[MADE_UP.to_owned()]),
            [Place::Image(format!("{IMAGES}/{MADE_UP}"))]
        );
        for name in [MADE_UP, "desk-phone (1).bin", "desk-phone.zip", "DESK-PHONE.ZIP"] {
            // its first bytes enough to read it whole
            assert!(worth_reading(name, &zip[..SIGNATURE.len()]), "{name}");
            match take(name, &zip) {
                Taken::Phone(i) => {
                    assert_eq!(i.folder, "desk-phone", "{name}");
                    assert_eq!(i.files[0], (m.clone(), memory.clone()), "{name}");
                }
                other => panic!("{name}: {other:?}, not the phone"),
            }
        }
    }

    #[test]
    fn a_zip_of_no_phone_and_any_other_file_go_as_before() {
        let pictures = zip_of(&[("pictures/a.png", b"png")]);
        let m = medium();
        let two = zip_of(&[(format!("a/{m}").as_str(), &[1]), (format!("b/{m}").as_str(), &[2])]);
        // by its name, a zip of no phone or of several: refused in words
        assert!(
            matches!(take("pictures.zip", &pictures), Taken::Refused(e) if e.starts_with("no phone instance in it"))
        );
        assert!(matches!(take("two.zip", &two), Taken::Refused(e) if e.starts_with("2 phone instances in one zip")));
        // under another name: the import's own rules (a file on its own a flash image)
        assert_eq!(take("pictures", &pictures), Taken::Other);
        assert_eq!(take("two", &two), Taken::Other);
        // a file that only starts as a zip does, an image, a die: never taken as one
        let mut like = SIGNATURE.to_vec();
        like.extend_from_slice(&[0xFF; 4096]);
        assert_eq!(take("final.nor", &like), Taken::Other);
        assert_eq!(take("final.nor", &[0xFF; 4096]), Taken::Other);
        assert_eq!(take("short", b"PK"), Taken::Other);
    }
}
