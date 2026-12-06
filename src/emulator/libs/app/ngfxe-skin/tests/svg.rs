// SPDX-License-Identifier: MPL-2.0

//! SVG pictures against the static profile (`ngfxe_skin::v5::svg`): the drawn front passes, sized by its `viewBox`; each
//! file of `fixtures/svg/refused/` is refused in the words `fixtures/svg/refused.txt` gives it, and the list names
//! every file there and no other.

#![allow(
    clippy::disallowed_methods,
    reason = "a test reads the repository's fixtures (the crate itself reads no file)"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_skin::v5::svg;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg")
}

#[test]
fn the_drawn_front_passes_and_is_sized_by_its_view_box() {
    let bytes = std::fs::read(fixtures().join("drawn-front.svg")).unwrap();
    assert_eq!(svg::profile(&bytes), Ok([320, 640]));
}

#[test]
fn each_refused_picture_is_refused_in_its_words() {
    let listed: BTreeMap<String, String> = std::fs::read_to_string(fixtures().join("refused.txt"))
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (file, words) = l.split_once(": ").expect("`<file>: <words>`");
            (file.to_owned(), words.to_owned())
        })
        .collect();
    let mut found = BTreeMap::new();
    for e in std::fs::read_dir(fixtures().join("refused")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let words = svg::profile(&std::fs::read(&p).unwrap()).expect_err(&name);
        found.insert(name, words);
    }
    let mut wrong = Vec::new();
    for (file, words) in &found {
        match listed.get(file) {
            Some(want) if want == words => {}
            Some(want) => wrong.push(format!("{file}:\n  wanted {want}\n  got    {words}")),
            None => wrong.push(format!("{file}: not listed; it is refused as\n  {words}")),
        }
    }
    wrong.extend(
        listed
            .keys()
            .filter(|f| !found.contains_key(*f))
            .map(|f| format!("{f}: listed, no such file")),
    );
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
