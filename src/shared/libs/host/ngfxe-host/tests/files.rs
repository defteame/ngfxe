// SPDX-License-Identifier: MPL-2.0

//! The host's atomic write (`ngfxe_host::files::write_atomic`) on the file system: the whole file through either
//! temporary and no temporary left; a failure says its step and where, keeps what was there and removes the
//! temporary. Files written together (`files::write_together`): all of them or none, wherever it stops. Also a
//! `/`-separated path under a folder (`files::under`), a file's SHA-256 read in pieces (`files::sha256_file`), and a
//! file read from its packed copy beside its own name (`files::read_or_packed`).

use std::path::{Path, PathBuf};

use ngfxe_host::files::{self, AtomicStep, process_tmp, sha256_file, sibling, under, write_atomic};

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

/// Files written together: all new, or all as they were, and one that could not take its place waits for the next
/// reader or writer.
#[test]
fn files_written_together_change_at_one_moment() {
    const MARKER: &str = "kept.commit";
    let d = scratch("together");
    let d = d.as_path();
    let set = |n: u8| {
        ["media/a.nor", "media/a.sim", "rtc.txt"]
            .map(|f| (f.to_owned(), vec![n; 5]))
            .to_vec()
    };
    let now = |d: &Path| {
        set(0)
            .iter()
            .map(|(f, _)| std::fs::read(under(d, f)).ok())
            .collect::<Vec<_>>()
    };
    let all = |n: u8| vec![Some(vec![n; 5]); 3];
    files::write_together(d, MARKER, &set(1)).unwrap();
    assert_eq!(now(d), all(1));
    assert!(!d.join(MARKER).exists() && std::fs::read_dir(d.join("media")).unwrap().count() == 2);

    // one of them refused: a folder where its temporary goes
    let taken = d.join("media/a.sim.next.tmp");
    std::fs::create_dir(&taken).unwrap();
    assert!(files::write_together(d, MARKER, &set(2)).is_err());
    assert_eq!(now(d), all(1), "every one as it was");
    files::finish_together(d, MARKER).unwrap();
    assert_eq!(now(d), all(1));
    std::fs::remove_dir(&taken).unwrap();

    // one that cannot take its place yet: a folder there
    let card = d.join("media/a.sim");
    std::fs::remove_file(&card).unwrap();
    std::fs::create_dir(&card).unwrap();
    std::fs::write(card.join("x"), "x").unwrap();
    files::write_together(d, MARKER, &set(3)).unwrap();
    assert!(d.join(MARKER).exists());
    // a reader is told to wait, and so is the next write, which would mix two moments
    assert!(files::finish_together(d, MARKER).is_err());
    assert!(files::write_together(d, MARKER, &set(4)).is_err());
    std::fs::remove_dir_all(&card).unwrap();
    files::finish_together(d, MARKER).unwrap();
    assert_eq!(now(d), all(3));
    assert!(!d.join(MARKER).exists());

    // a marker that names a file outside the folder moves none there
    let sub = d.join("media");
    std::fs::write(d.join("out.txt.next.tmp"), "x").unwrap();
    std::fs::write(sub.join(MARKER), "../out.txt\n/out.txt\n\n").unwrap();
    files::finish_together(&sub, MARKER).unwrap();
    assert!(!d.join("out.txt").exists() && !sub.join(MARKER).exists());
}

#[test]
fn a_refused_write_is_said_in_plain_words() {
    use std::io::{Error, ErrorKind};
    for (kind, words) in [
        (ErrorKind::StorageFull, "the disk is full"),
        (ErrorKind::ReadOnlyFilesystem, "the disk can't be written to"),
        (ErrorKind::PermissionDenied, "its folder can't be written to"),
        (ErrorKind::NotFound, "its folder is gone"),
        (ErrorKind::Other, "the disk refused it"),
    ] {
        assert_eq!(files::refusal(&Error::from(kind)), words);
    }
    // of a file somebody asked for its name and the host's words are said too, but for want of room: that says all
    let said = |kind| files::refused(&Error::from(kind), || "C:/a.zip: held by another program".to_owned());
    assert_eq!(said(ErrorKind::StorageFull), "the disk is full");
    assert_eq!(said(ErrorKind::Other), "C:/a.zip: held by another program");
}

#[test]
fn a_file_set_aside_replaces_none_set_aside_before() {
    let d = scratch("aside");
    let p = d.join("upp.sim");
    for (n, name) in ["upp.sim.bad", "upp.sim.bad2", "upp.sim.bad3"].into_iter().enumerate() {
        std::fs::write(&p, [n as u8]).unwrap();
        assert_eq!(files::set_aside(&p).unwrap(), d.join(name));
        assert!(!p.exists());
    }
    for (n, name) in ["upp.sim.bad", "upp.sim.bad2", "upp.sim.bad3"].into_iter().enumerate() {
        assert_eq!(std::fs::read(d.join(name)).unwrap(), [n as u8]);
    }
    assert!(files::set_aside(&p).is_err(), "none there");
}

#[test]
fn a_file_kept_packed_beside_its_name_reads_as_itself() {
    use files::ReadError;
    let d = scratch("packed");
    let die: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let plain = d.join("start.nor");
    let at = plain.to_str().expect("a path");
    // a packed copy alone reads as the file, and so does the file itself where it is there (the plain name first)
    std::fs::write(d.join("start.nor.gz"), ngfxe_host::gzip::pack(&die)).unwrap();
    assert_eq!(files::read_or_packed(at, None).as_deref(), Ok(&die[..]));
    assert_eq!(files::read_again_or_packed(at, Some(300_000)).as_deref(), Ok(&die[..]));
    std::fs::write(&plain, b"the plain one").unwrap();
    assert_eq!(files::read_or_packed(at, None).as_deref(), Ok(&b"the plain one"[..]));
    std::fs::remove_file(&plain).unwrap();
    // its limit holds for what it inflates to; a packed copy that does not inflate does not open
    assert_eq!(files::read_or_packed(at, Some(299_999)), Err(ReadError::CannotOpen));
    std::fs::write(d.join("start.nor.gz"), b"not packed").unwrap();
    assert_eq!(files::read_or_packed(at, None), Err(ReadError::CannotOpen));
    // neither there: missing, as the plain read says
    std::fs::remove_file(d.join("start.nor.gz")).unwrap();
    assert_eq!(files::read_or_packed(at, None), Err(ReadError::Missing));
    assert_eq!(files::read(at, None), Err(ReadError::Missing));
    let _ = std::fs::remove_dir_all(&d);
}
