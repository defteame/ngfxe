// SPDX-License-Identifier: MPL-2.0

//! `ngfxe files` over a phone the test makes: the listing from a flash image, a phone instance's folder and its zip, the
//! JSON held to its schema, files saved and everything exported, never over a file and never into a git work tree.

use std::path::Path;

use ngfxe_app_files::Reader;
use ngfxe_app_files::reader::MadeFrom;
use ngfxe_app_shell::zip::Zip;
use ngfxe_cli::exit;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
use ngfxe_testkit::synth::wd2;
use serde_json::Value;

mod support;
use support::{ngfxe, s};

const SCHEMA: &str = include_str!("../../../../../schemas/ngfxe.files.entry-1.schema.json");

fn gif(n: u8) -> Vec<u8> {
    let mut b = b"GIF89a\x01\0\x01\0\x80\0\0\0\0".to_vec();
    b.extend([n, 0xFF, 0xFF, 0xFF]);
    b.extend(b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B");
    b
}

/// A phone's flash with two pictures of the factory's, one changed where `mine`, and a message, which is no file.
fn die(mine: bool) -> Vec<u8> {
    let mut files = vec![
        FileSpec::new("Gallery/Graphics/Sky.gif", 0x20005, &gif(1)),
        FileSpec::new("Messages/INBOX/6F19+15551234", 1, b"\x8C\x84\x98x"),
        FileSpec::new(
            "Gallery/Tones/Bell.mid",
            0x40002,
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xFF\x2F\0",
        ),
    ];
    if mine {
        files.push(FileSpec::new("Gallery/Received files/CON", 0x20005, &gif(2)));
    }
    phone(&PhoneSpec {
        files,
        ..PhoneSpec::default()
    })
    .die
}

/// A phone instance's folder under `dir`: its flash, its list of pre-built files, its record.
fn instance(dir: &Path) {
    std::fs::create_dir_all(dir.join("media")).expect("its folder");
    std::fs::write(dir.join("media/upp.nor"), die(true)).expect("its flash");
    let tsv = Reader::new("")
        .prebuilt_of(&die(false), MadeFrom::Factory)
        .expect("its image's files");
    std::fs::write(dir.join("prebuilt.tsv"), tsv).expect("its list");
    std::fs::write(dir.join("phone.toml"), "name = \"Anna's\"\n").expect("its record");
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("a folder")
        .map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn a_phones_files_are_listed_from_its_image_its_folder_and_its_zip() {
    let scratch = TempDir::new("cli-files-list").expect("a scratch directory");
    let d = scratch.path();
    let image = d.join("phone.nor");
    std::fs::write(&image, die(true)).expect("an image");
    let (code, out, err) = ngfxe(&["files", "list", &s(&image)]);
    assert_eq!(code, exit::OK, "{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    assert!(lines[0].ends_with("Gallery/Graphics/Sky.gif"), "{out}");
    assert!(lines[3].starts_with("3 files, "), "{out}");
    assert!(
        !out.contains("15551234"),
        "the message store's names hold the senders' numbers"
    );
    // what came with the phone: not known of a bare image, named by the image it was made from
    let (code, _, err) = ngfxe(&["files", "list", &s(&image), "--no-prebuilt"]);
    assert_eq!(code, exit::REJECTED);
    assert!(err.contains("--made-from"), "{err}");
    let made_from = d.join("factory.nor");
    std::fs::write(&made_from, die(false)).expect("an image");
    let (code, out, _) = ngfxe(&[
        "files",
        "list",
        &s(&image),
        "--no-prebuilt",
        "--made-from",
        &s(&made_from),
    ]);
    assert_eq!((code, out.lines().count()), (exit::OK, 2), "{out}");
    // its folder keeps the list; so does its zip
    let folder = d.join("anna");
    instance(&folder);
    let mut zip = Zip::default();
    for rel in ["media/upp.nor", "prebuilt.tsv", "phone.toml"] {
        let bytes = std::fs::read(folder.join(rel)).expect("a file");
        zip.add(&format!("anna/{rel}"), &bytes, 0).expect("a member");
    }
    let archive = d.join("anna.zip");
    std::fs::write(&archive, zip.finish().expect("an archive")).expect("a zip");
    for source in [&folder, &archive] {
        let (code, out, err) = ngfxe(&["files", "list", &s(source)]);
        assert_eq!(code, exit::OK, "{err}");
        assert_eq!(out.matches("(prebuilt)").count(), 2, "{out}");
        let (_, out, _) = ngfxe(&["files", "list", &s(source), "--no-prebuilt"]);
        assert!(out.contains("Received files/CON"), "{out}");
        assert_eq!(out.lines().count(), 2, "{out}");
    }
}

#[test]
fn the_json_is_the_schemas() {
    let scratch = TempDir::new("cli-files-json").expect("a scratch directory");
    let image = scratch.path().join("phone.nor");
    std::fs::write(&image, die(true)).expect("an image");
    let schema: Value = serde_json::from_str(SCHEMA).expect("the schema");
    let props = schema["properties"].as_object().expect("its properties");
    let mut required: Vec<&str> = schema["required"]
        .as_array()
        .expect("required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    required.sort_unstable();
    let (code, out, err) = ngfxe(&["files", "list", &s(&image), "--json"]);
    assert_eq!((code, out.lines().count()), (exit::OK, 3), "{err}");
    for l in out.lines() {
        let v: Value = serde_json::from_str(l).expect("an object a line");
        let mut keys: Vec<&str> = v.as_object().expect("an object").keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, required, "every field, each described");
        assert!(keys.iter().all(|k| props.contains_key(*k)));
        assert_eq!(v["schema"], props["schema"]["const"]);
    }
}

#[test]
fn files_are_saved_under_safe_names_and_never_over_another() {
    let scratch = TempDir::new("cli-files-save").expect("a scratch directory");
    let d = scratch.path();
    let folder = d.join("anna");
    instance(&folder);
    let out = d.join("out");
    let save = |files: &[&str]| {
        let (source, to) = (s(&folder), s(&out));
        let mut args = vec!["files", "save", source.as_str()];
        args.extend(files);
        args.extend(["--out", to.as_str()]);
        ngfxe(&args)
    };
    let (code, _, err) = save(&["Sky.gif"]);
    assert_eq!(code, exit::OK, "{err}");
    let (code, _, err) = save(&["gallery/graphics"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(names(&out), ["Sky (2).gif", "Sky.gif"]);
    assert_eq!(std::fs::read(out.join("Sky (2).gif")).expect("the file"), gif(1));
    // a name Windows keeps for itself, and one that names no file
    let (code, _, err) = save(&["Received files/nosuch", "/Gallery/Received files/CON"]);
    assert_eq!(code, exit::PARTIAL);
    assert!(err.contains("nosuch: no such file on the phone"), "{err}");
    let new = names(&out)
        .into_iter()
        .find(|n| !n.starts_with("Sky"))
        .expect("a third file");
    assert_ne!(new.split('.').next(), Some("CON"), "{new}");
    assert_eq!(save(&["nosuch"]).0, exit::REJECTED);
}

#[test]
fn everything_is_exported_with_a_readme_as_a_folder_or_a_zip() {
    let scratch = TempDir::new("cli-files-export").expect("a scratch directory");
    let d = scratch.path();
    let folder = d.join("anna");
    instance(&folder);
    let out = d.join("out");
    let (source, to) = (s(&folder), s(&out));
    let (code, said, err) = ngfxe(&["files", "export", &source, "--out", &to]);
    assert_eq!(code, exit::OK, "{err}");
    // the message as its own folder: its facts, and the file it lies in, which does not read as one
    assert!(said.starts_with("5 files, "), "{said}");
    let made = out.join(&names(&out)[0]);
    assert_eq!(names(&made), ["Gallery", "Messages", "README.txt"]);
    let readme = std::fs::read_to_string(made.join("README.txt")).expect("the README");
    assert!(!readme.contains(&s(d)), "no path of this computer: {readme}");
    let (code, said, _) = ngfxe(&[
        "files",
        "export",
        &source,
        "--out",
        &to,
        "--zip",
        "--kinds",
        "pictures",
        "--no-prebuilt",
    ]);
    assert_eq!(code, exit::OK);
    assert!(
        said.starts_with("1 file, ") && said.trim_end().ends_with(".zip"),
        "{said}"
    );
    assert_eq!(names(&out).len(), 2);
}

/// A phone with drives: an export has them whole where no kinds are named, and by their own name among those that are.
#[test]
fn an_export_has_the_drives_of_a_phone_that_has_them() {
    let scratch = TempDir::new("cli-files-drives").expect("a scratch directory");
    let d = scratch.path();
    let mut c = Drive::new(8);
    c.file_at("Nokia/Images/Photo.gif", &gif(1));
    c.file_at("System/Data/Contacts.cdb", b"the phone's own");
    c.list();
    let rom: [(&str, &[u8]); 1] = [("System/Libs/Tool.dll", b"a program")];
    let image = d.join("phone.nor");
    std::fs::write(&image, wd2::phone(&wd2::core(7), &rom, &c.bytes)).expect("an image");
    let export = |to: &str, kinds: &[&str]| {
        let out = d.join(to);
        let (image, out_dir) = (s(&image), s(&out));
        let args = ["files", "export", image.as_str(), "--out", out_dir.as_str()];
        let (code, _, err) = ngfxe(&[&args[..], kinds].concat());
        assert_eq!(code, exit::OK, "{err}");
        let made = out.join(&names(&out)[0]);
        let readme = std::fs::read_to_string(made.join("README.txt")).expect("the README");
        (names(&made), made, readme)
    };
    let (tops, made, _) = export("all", &[]);
    assert_eq!(tops, ["File system", "Phone memory", "README.txt"]);
    let system = made.join("File system");
    assert_eq!(names(&system), ["C", "Z"]);
    let own = std::fs::read(system.join("C/System/Data/Contacts.cdb")).expect("the phone's own file");
    assert_eq!(own, b"the phone's own");
    let (tops, _, _) = export("drives", &["--kinds", "file-system"]);
    assert_eq!(tops, ["File system", "README.txt"]);
    let (tops, _, readme) = export("some", &["--kinds", "pictures"]);
    assert_eq!(tops, ["Phone memory", "README.txt"]);
    assert!(readme.contains("  File system: 3 files, not chosen."), "{readme}");
}

#[test]
fn what_is_no_phone_is_refused_and_nothing_goes_into_a_git_work_tree() {
    let scratch = TempDir::new("cli-files-refused").expect("a scratch directory");
    let d = scratch.path();
    let (a, b, c) = (d.join("a.nor"), d.join("b.zip"), d.join("empty"));
    std::fs::write(&a, vec![0x5A; 1 << 20]).expect("a file");
    std::fs::write(&b, b"PK\x03\x04 no more").expect("a file");
    std::fs::create_dir_all(&c).expect("a folder");
    for source in [&a, &b, &c, &d.join("nosuch")] {
        let (code, _, err) = ngfxe(&["files", "list", &s(source)]);
        assert_eq!(code, exit::REJECTED, "{}", source.display());
        assert!(err.starts_with("ngfxe files: "), "{err}");
    }
    let tree = d.join("tree");
    std::fs::create_dir_all(tree.join(".git")).expect("a work tree");
    let image = d.join("phone.nor");
    std::fs::write(&image, die(true)).expect("an image");
    for cmd in ["save", "export"] {
        let (code, _, err) = ngfxe(&["files", cmd, &s(&image), "--out", &s(&tree.join("out"))]);
        assert_eq!(code, exit::REJECTED);
        assert!(err.contains("git work tree"), "{err}");
    }
    assert_eq!(names(&tree), [".git"]);
}
