// SPDX-License-Identifier: MPL-2.0

//! The pictures the phone uploads to the operator's picture server, from the command line: `--pictures-out DIR` saves
//! each that is here whole (`Event::Upload`) in DIR under the name the phone gave it.

use std::path::Path;

use ngfxe_emu_proto::payload::Upload;

use super::bluetooth::{place, write};

/// What came of a picture, saved in `dir`: its line, or why it was not saved. None while it comes.
pub(super) fn told(dir: &str, u: &Upload) -> Option<String> {
    Some(match u {
        Upload::Coming { .. } => return None,
        Upload::Broken => String::from("ngfxe run: picture: the phone broke off its upload"),
        Upload::Here { name, data } => {
            let at = place(Path::new(dir), name);
            match write(&at, data) {
                Ok(()) => format!("ngfxe run: picture: {} bytes saved in {}", data.len(), at.display()),
                Err(e) => format!("ngfxe run: picture: cannot write {}: {e}", at.display()),
            }
        }
    })
}

#[test]
fn a_picture_is_saved_under_its_name_and_a_second_beside_it() {
    let d = ngfxe_testkit::scratch::TempDir::new("cli-pictures").unwrap();
    let dir = d.path().join("new").display().to_string();
    let here = |data: &[u8]| Upload::Here {
        name: String::from("Lake.jpg"),
        data: data.to_vec(),
    };
    let coming = Upload::Coming {
        name: String::from("Lake.jpg"),
        done: 1,
        total: 2,
    };
    assert_eq!(told(&dir, &coming), None);
    assert!(told(&dir, &here(b"one")).unwrap().contains("3 bytes saved in "));
    assert!(told(&dir, &here(b"four")).unwrap().contains("Lake (2).jpg"));
    let read = |n: &str| std::fs::read(Path::new(&dir).join(n)).unwrap();
    assert_eq!(
        (read("Lake.jpg"), read("Lake (2).jpg")),
        (b"one".to_vec(), b"four".to_vec())
    );
    assert!(told(&dir, &Upload::Broken).unwrap().contains("broke off"));
}
