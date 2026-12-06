// SPDX-License-Identifier: MPL-2.0

//! The format's refused packages (`tests/fixtures/v5/refused.json`) held to the reader from the Rust side: the base read
//! and each case refused in the words it names. That the schema (`schemas/ngfxe.skin-5.schema.json`) refuses each case
//! with the error it names is held by a JSON Schema validator over the same file (the web core's
//! `test/skin-5.test.ts`); that its objects name the reader's own fields, by the reader's unit test.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The crate's fixtures.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A file of the repository, as text.
#[allow(
    clippy::disallowed_methods,
    reason = "a test reads the crate's fixtures (the crate itself reads no file)"
)]
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `refused.json`'s base with a case's change: each `set` field given its value (a JSON pointer; a key the base has
/// not, added), each `remove` field taken away.
fn changed(base: &Value, case: &Value) -> Value {
    let mut doc = base.clone();
    let parent = |pointer: &str| -> (String, String) {
        let (up, last) = pointer
            .rsplit_once('/')
            .unwrap_or_else(|| panic!("`{pointer}` is no JSON pointer"));
        (up.to_owned(), last.replace("~1", "/").replace("~0", "~"))
    };
    for (pointer, value) in case["set"].as_object().into_iter().flatten() {
        let (up, last) = parent(pointer);
        match doc
            .pointer_mut(&up)
            .unwrap_or_else(|| panic!("`{up}` is not in the base"))
        {
            Value::Object(o) => {
                o.insert(last, value.clone());
            }
            Value::Array(a) => {
                let i: usize = last.parse().unwrap();
                *a.get_mut(i).unwrap_or_else(|| panic!("`{pointer}` is not in the base")) = value.clone();
            }
            _ => panic!("`{up}` holds no field"),
        }
    }
    for pointer in case["remove"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let (up, last) = parent(pointer);
        let o = doc
            .pointer_mut(&up)
            .and_then(Value::as_object_mut)
            .unwrap_or_else(|| panic!("`{up}`"));
        assert!(o.remove(&last).is_some(), "`{pointer}` is not in the base");
    }
    doc
}

#[test]
fn every_refused_case_is_refused_by_the_reader_for_its_reason() {
    let refused: Value = serde_json::from_str(&read(&fixtures().join("v5/refused.json"))).unwrap();
    let base = &refused["base"];
    ngfxe_skin::v5::Package::parse(&base.to_string()).unwrap_or_else(|e| panic!("the base: {e}"));
    let cases = refused["cases"].as_array().unwrap();
    assert!(cases.len() >= 30, "{} cases", cases.len());
    let mut wrong = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let words = case["reader"].as_str().unwrap();
        match ngfxe_skin::v5::Package::parse(&changed(base, case).to_string()) {
            Ok(_) => wrong.push(format!("{name}: read")),
            Err(e) if !e.contains(words) => wrong.push(format!("{name}: the reader says `{e}`, not `{words}`")),
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
