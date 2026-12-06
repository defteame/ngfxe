// SPDX-License-Identifier: MPL-2.0

//! The skin editor's saves (`tests/fixtures/saves/<scenario>/`, written by the editor's own test from its real
//! operations: `src/emulator/apps/ngfxe-app-ui/src/features/skin-editor/saveFixtures.test.ts`), taken by the shell's
//! save as both hosts take one (`skinedit::stored::save`): a look added from a file, a picture replaced, a look made
//! like another, a view duplicated, a look made like another with its own deleted. Each over the same package (the
//! first built-in package with pictures, copied as the person's own `my-copy` (`My copy`) and imported into a memory
//! storage), saved with the manifest the editor sends (`skin.json`) and what it brings (`brought.json`: files in base64
//! and copies), then read back: its version one up, its manifest byte for byte the expected canonical text
//! (`expected.json`), its files exactly those expected by SHA-256 (`expected-files.json`), and the whole package
//! passing the format's check.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};

use ngfxe_app_proto::protocol::{SkinFileBytes, SkinFileCopy};
use ngfxe_app_shell::skin;
use ngfxe_app_shell::skinedit::{self, Brought, stored};
use ngfxe_app_shell::storage::MemoryStorage;
use ngfxe_testkit::files;
use serde::Deserialize;

/// The fixtures' folder.
fn saves() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves")
}

/// A future of the memory storage, which never waits, run to its end.
fn now<F: Future>(f: F) -> F::Output {
    let mut f = core::pin::pin!(f);
    let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        core::task::Poll::Ready(v) => v,
        core::task::Poll::Pending => panic!("a memory storage's future waited"),
    }
}

/// What a save brings, as `brought.json` holds it.
#[derive(Deserialize)]
struct BroughtFile {
    files: Vec<SkinFileBytes>,
    copies: Vec<SkinFileCopy>,
}

/// The package every save is made over: the first built-in package with pictures, its files as the page has them (read
/// from the assets), copied as the person's own `my-copy`.
fn base() -> ngfxe_skin::v5::Folder {
    let b = skin::BUILTIN
        .iter()
        .find(|b| !b.pictures.is_empty())
        .expect("a built-in package with pictures");
    let l = skin::builtin_one(b.id).expect("its listing");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../modules/ngfxe-assets/skins")
        .join(b.id);
    let files = l
        .package
        .shipped()
        .into_iter()
        .map(|n| (n.to_owned(), files::read(&dir.join(n)).expect("a built-in picture")))
        .collect();
    let source = skinedit::built_in(b.id, files).expect("the built-in package");
    skinedit::copy(&source, "my-copy", "My copy")
}

/// One scenario's save over a fresh copy of the package, read back and held to what it expects.
fn take(scenario: &Path) {
    let name = scenario.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let read = |file: &str| {
        String::from_utf8(files::read(&scenario.join(file)).unwrap_or_else(|e| panic!("{name}: {file}: {e}")))
            .unwrap_or_else(|_| panic!("{name}: {file}: not text"))
    };
    let store = MemoryStorage::new();
    let base = base();
    now(stored::install(&store, &base)).unwrap_or_else(|e| panic!("{name}: installed: {e}"));
    let brought: BroughtFile = serde_json::from_str(&read("brought.json")).unwrap();
    let brought = Brought::of(&brought.files, &brought.copies).unwrap_or_else(|e| panic!("{name}: {e}"));
    let version = now(stored::save(&store, "my-copy", &read("skin.json"), &brought))
        .unwrap_or_else(|e| panic!("{name}: not saved: {e}"));
    assert_eq!(version, base.package.version + 1, "{name}: its version one up");
    let back = now(stored::read(&store, "my-copy")).unwrap_or_else(|e| panic!("{name}: not read back: {e}"));
    assert_eq!(
        back.text,
        read("expected.json"),
        "{name}: the manifest as expected, byte for byte"
    );
    let expected: BTreeMap<String, String> = serde_json::from_str(&read("expected-files.json")).unwrap();
    let held: BTreeMap<String, String> = back
        .files
        .iter()
        .map(|(n, b)| (n.clone(), ngfxe_digest::sha256_hex(b).to_string()))
        .collect();
    assert_eq!(held, expected, "{name}: its files exactly those expected");
    let r = back.check();
    assert!(r.is_ok(), "{name}: the package as saved checks: {}", r.why());
}

#[test]
fn the_editors_saves_are_taken_as_they_reopen() {
    let scenarios: Vec<PathBuf> = files::list_dir(&saves())
        .expect("the saves' fixtures")
        .into_iter()
        .filter(|(_, dir)| *dir)
        .map(|(n, _)| saves().join(n))
        .collect();
    assert!(scenarios.len() >= 5, "the five saves: {scenarios:?}");
    for s in &scenarios {
        take(s);
    }
}
