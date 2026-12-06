// SPDX-License-Identifier: MPL-2.0

//! The host's atomic write (`ngfxe_host::files::write_atomic`) on the file system: the whole file through either
//! temporary and no temporary left; a failure says its step and where, keeps what was there and removes the
//! temporary. Also a `/`-separated path under a folder (`files::under`) and a file's SHA-256 read in pieces
//! (`files::sha256_file`).

use std::path::{Path, PathBuf};

use ngfxe_host::files::{AtomicStep, process_tmp, sha256_file, sibling, under, write_atomic};

fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ngfxe_host_files_{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch folder");
    d
}

#[test]
fn an_atomic_write_leaves_the_whole_file_and_no_temporary() {
    let d = scratch("atomic");
    let p = d.join("a").join("b.bin");
    let tmp = sibling(&p, ".tmp");
    assert_eq!(tmp, d.join("a").join("b.bin.tmp"));
    write_atomic(&p, &tmp, b"one").expect("the folder is made");
    write_atomic(&p, &tmp, b"two!").expect("the file is replaced");
    assert_eq!(std::fs::read(&p).expect("the file"), b"two!");
    assert!(!tmp.exists());
    let mine = process_tmp(&p);
    assert_eq!(mine, sibling(&p, &format!(".tmp-{}", std::process::id())));
    write_atomic(&p, &mine, b"three").expect("through the process's temporary");
    assert_eq!(std::fs::read(&p).expect("the file"), b"three");
    assert!(!mine.exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_failed_atomic_write_says_its_step_and_keeps_what_was_there() {
    let d = scratch("refused");
    // a folder where the file should go: the temporary is written, the rename refused, the temporary removed
    let p = d.join("taken");
    std::fs::create_dir_all(p.join("inside")).expect("a folder in the way");
    let tmp = sibling(&p, ".tmp");
    let e = write_atomic(&p, &tmp, b"new").expect_err("a folder is not replaced by a file");
    assert_eq!((e.step, e.at.as_path()), (AtomicStep::Rename, p.as_path()));
    assert!(e.to_string().starts_with(&format!("{}: ", p.display())));
    assert!(p.join("inside").is_dir() && !tmp.exists());
    // a file where the folder should be: nothing is written
    let f = d.join("file");
    std::fs::write(&f, b"kept").expect("a file");
    let under = f.join("x.bin");
    let e = write_atomic(&under, &sibling(&under, ".tmp"), b"new").expect_err("a file is no folder");
    assert_eq!((e.step, e.at.as_path()), (AtomicStep::Dir, f.as_path()));
    assert_eq!(std::fs::read(&f).expect("the file"), b"kept");
    // the temporary cannot be made: the write's step, said of the file
    let q = d.join("q.bin");
    let e = write_atomic(&q, &p.join("inside"), b"new").expect_err("the temporary is a folder");
    assert_eq!((e.step, e.at.as_path()), (AtomicStep::Write, q.as_path()));
    assert!(!q.exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_slashed_path_is_joined_segment_by_segment() {
    let d = Path::new("dies");
    assert_eq!(under(d, "a/b/die.bin"), d.join("a").join("b").join("die.bin"));
    assert_eq!(under(d, "die.bin"), d.join("die.bin"));
    // as Path::join takes each segment: an empty one adds a separator, none is dropped
    assert_eq!(under(d, "a//b"), d.join("a").join("").join("b"));
    assert_eq!(under(d, ""), d.join(""));
}

#[test]
fn a_files_sha256_is_its_bytes_whatever_the_pieces() {
    let d = scratch("sha256");
    // past one piece, so the last one is short
    let bytes: Vec<u8> = (0..(1u32 << 20) + 3).map(|i| (i % 251) as u8).collect();
    for (name, b) in [("empty.bin", &[][..]), ("long.bin", &bytes[..])] {
        let p = d.join(name);
        std::fs::write(&p, b).expect("a file");
        assert_eq!(sha256_file(&p).expect("read"), ngfxe_digest::sha256(b), "{name}");
    }
    assert!(sha256_file(&d.join("absent.bin")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}
