// SPDX-License-Identifier: MPL-2.0

//! `ngfxe library index|check`: this computer's firmware library index (`ngfxe_host::library`), a data file beside the
//! data roots, never in a git work tree (it names your files).
//!
//! - index: the roots resolve as `ngfxe factory` resolves them. A file whose path, size and modification time already
//!   have a row keeps its digest, unless `--fresh`. An absent root is left out and reported; with neither, nothing is
//!   written (exit 77).
//! - check: which of the registered builds' pinned files (each package, product file and decrypted MCU image) the index
//!   locates, under which root and path. Exit 0 when it locates every package and product file (the factory makes a
//!   decrypted image from the package where the library has none), 4 when it lacks one, 77 when there is no index.
//!
//! The factory's side ([`ComputerLibrary`], [`this_computer`]): the index is read once per process. Without it, a
//! registered build's files are looked up by name, which the roots do not hold, so the build is skipped for want of an
//! input with a message naming the index. The tests derive the factory's recipes through it too.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use ngfxe_emu_factory::{Library, Root};
use ngfxe_host::console::{Console, To};
use ngfxe_host::library::{self as index, Index, LibraryRoot};
use serde_json::json;

use crate::exit;

/// `ngfxe library`'s commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Hash the firmwares and corpus folders' files into the library index (default: NGFXE_LIBRARY, else
    /// ngfxe-library.tsv beside the corpus folder); a file unchanged since the last index keeps its digest
    Index {
        /// Hash every file again, ignoring the last index
        #[arg(long)]
        fresh: bool,
        /// Write the index here
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// The data package installers' folder (default: NGFXE_FIRMWARES, else ../_firmware/Nokia_DCT4_firmwares)
        #[arg(long, value_name = "DIR")]
        firmwares: Option<PathBuf>,
        /// The corpus folder (default: NGFXE_CORPUS, else ../ngfxe-corpus)
        #[arg(long, value_name = "DIR")]
        corpus: Option<PathBuf>,
        /// One JSON document on stdout instead of text
        #[arg(long)]
        json: bool,
    },
    /// Where the library index is, and which of the registered builds' pinned files it locates
    Check {
        /// One JSON document on stdout instead of text
        #[arg(long)]
        json: bool,
    },
}

/// This computer's library as the factory asks it (the library's paths are the host's, never the catalogue's): the
/// index ([`ngfxe_host::library`]), when there is one, and else why there is none.
pub struct ComputerLibrary {
    index: Option<Index>,
    /// Why there is no index (absent, or broken).
    pub absent: Option<String>,
    /// Whether the index could not be read (a broken file, or `NGFXE_LIBRARY` naming none): a refusal, not a skip.
    pub broken: bool,
}

impl ComputerLibrary {
    /// The index, when there is one.
    #[must_use]
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref()
    }
}

impl Library for ComputerLibrary {
    fn locate(&self, sha256: &str) -> Option<(Root, &str)> {
        let e = self.index.as_ref()?.locate(sha256)?;
        let root = match e.root {
            LibraryRoot::Firmwares => Root::Firmwares,
            LibraryRoot::Corpus => Root::Corpus,
        };
        Some((root, e.path.as_str()))
    }
}

/// This computer's library, read once a process.
pub fn this_computer() -> &'static ComputerLibrary {
    static ONE: OnceLock<ComputerLibrary> = OnceLock::new();
    ONE.get_or_init(|| match index::load() {
        Ok(Some((index, _))) => ComputerLibrary {
            index: Some(index),
            absent: None,
            broken: false,
        },
        Ok(None) => ComputerLibrary {
            index: None,
            absent: Some(match index::location() {
                Ok((p, _)) => format!(
                    "no library index at {} (`ngfxe library index` writes it; {} names another)",
                    p.display(),
                    index::VAR
                ),
                Err(e) => e.to_string(),
            }),
            broken: false,
        },
        Err(e) => ComputerLibrary {
            index: None,
            absent: Some(e.to_string()),
            broken: true,
        },
    })
}

fn index_cmd(fresh: bool, out: Option<&PathBuf>, flags: [Option<&PathBuf>; 2], as_json: bool, con: &mut Console) -> u8 {
    let mut roots = Vec::new();
    for (root, flag) in LibraryRoot::ALL.into_iter().zip(flags) {
        // a data root for the index: the flag, else the host's rule (as `ngfxe factory`'s)
        match ngfxe_host::roots::flag_or_resolve(flag.map(PathBuf::as_path), root.root()) {
            Ok(Some(dir)) => roots.push((root, dir)),
            Ok(None) => {
                if !as_json {
                    con.line(To::Out, &format!("{:<9} (absent: left out)", root.name()));
                }
            }
            Err(e) => {
                con.line(To::Err, &format!("ngfxe library: {e}"));
                return exit::REJECTED;
            }
        }
    }
    if roots.is_empty() {
        con.line(
            To::Err,
            "ngfxe library: no data root to index (NGFXE_FIRMWARES, NGFXE_CORPUS)",
        );
        return exit::SKIPPED;
    }
    let path = match out {
        Some(p) => p.clone(),
        None => match index::location() {
            Ok((p, _)) => p,
            Err(e) => {
                con.line(To::Err, &format!("ngfxe library: {e}"));
                return exit::REJECTED;
            }
        },
    };
    if ngfxe_host::files::inside_git_tree(&path) {
        con.line(
            To::Err,
            &format!(
                "ngfxe library: refusing to write {}: it is inside a git work tree (the index names your files)",
                path.display()
            ),
        );
        return exit::REJECTED;
    }
    let previous = if fresh {
        None
    } else {
        std::fs::read_to_string(&path).ok().and_then(|t| Index::parse(&t).ok())
    };
    if !as_json {
        for (root, dir) in &roots {
            con.line(To::Out, &format!("{:<9} {}", root.name(), dir.display()));
        }
        con.line(To::Out, &format!("index     {}", path.display()));
        con.flush();
    }
    let t0 = Instant::now();
    let mut told = |root: LibraryRoot, p: &str, size: u64| {
        if !as_json && size >= 1 << 24 {
            con.line(To::Out, &format!("  hash   {}/{p} ({} MiB)", root.name(), size >> 20));
            con.flush();
        }
    };
    let (ix, done) = match index::scan(&roots, previous.as_ref(), &mut told) {
        Ok(x) => x,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe library: {e}"));
            return exit::FAILURE;
        }
    };
    if let Err(e) = index::write(&path, &ix) {
        con.line(To::Err, &format!("ngfxe library: {e}"));
        return exit::FAILURE;
    }
    let secs = t0.elapsed().as_secs_f64();
    if as_json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.library/1", "command": "index", "index": path.display().to_string(),
                    "files": done.files, "hashed": done.hashed, "bytes_hashed": done.bytes_hashed,
                    "skipped": done.skipped, "millis": t0.elapsed().as_millis()}),
        );
    } else {
        for s in &done.skipped {
            con.line(To::Out, &format!("  left out {s}"));
        }
        con.line(
            To::Out,
            &format!(
                "library: {} file(s) indexed, {} hashed ({} MiB) in {secs:.1} s, {} left out",
                done.files,
                done.hashed,
                done.bytes_hashed >> 20,
                done.skipped.len()
            ),
        );
    }
    exit::OK
}

fn check(as_json: bool, con: &mut Console) -> u8 {
    let (ix, path) = match index::load() {
        Ok(Some(x)) => x,
        Ok(None) => {
            con.line(
                To::Err,
                &format!("ngfxe library: {}", this_computer().absent.clone().unwrap_or_default()),
            );
            return exit::SKIPPED;
        }
        Err(e) => {
            con.line(To::Err, &format!("ngfxe library: {e}"));
            return exit::REJECTED;
        }
    };
    let mut rows = Vec::new();
    let mut missing = 0usize;
    for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
        let Some(pins) = b.pins else { continue };
        // another phone's package with the flash loader: any of those known to hold it serves
        let apart = p.package_of(b).and_then(|(_, rule)| rule.loader_apart(pins));
        let loader = apart.and_then(|l| {
            let held = l.packages.iter().find(|f| ix.locate(f.digest.sha256).is_some());
            held.or(l.packages.first())
        });
        let files = [
            ("package", pins.package.name, Some(pins.package.digest)),
            (
                "second package",
                pins.variant_package.map_or("(none)", |f| f.name),
                pins.variant_package.map(|f| f.digest),
            ),
            (
                "flash loader",
                loader.map_or("(none)", |f| f.name),
                loader.map(|f| f.digest),
            ),
            (
                "product file",
                pins.product_file.map_or("(none)", |f| f.name),
                pins.product_file.map(|f| f.digest),
            ),
            ("MCU image", "(decrypted)", pins.mcu),
        ];
        for (what, name, digest) in files {
            let Some(d) = digest else { continue };
            let at = ix.locate(d.sha256);
            // the decrypted MCU image is the library's to hold or not: the factory decrypts it from the package
            if at.is_none() && what != "MCU image" {
                missing += 1;
            }
            if !as_json {
                con.line(
                    To::Out,
                    &format!(
                        "  {:<12} {:<14} {:<28} {}",
                        b.id,
                        what,
                        name,
                        at.map_or_else(
                            || String::from(if what == "MCU image" {
                                "not held (the factory decrypts it from the package)"
                            } else {
                                "NOT HELD"
                            }),
                            |e| format!("{}/{}", e.root.name(), e.path)
                        )
                    ),
                );
            }
            rows.push(json!({"build": b.id, "file": what, "name": name, "sha256": d.sha256,
                             "root": at.map(|e| e.root.name()), "path": at.map(|e| e.path.as_str())}));
        }
    }
    let code = if missing == 0 { exit::OK } else { exit::PARTIAL };
    if as_json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.library/1", "command": "check", "index": path.display().to_string(),
                    "files": ix.entries().len(), "pinned": rows, "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "library: {} ({} file(s)): {} pinned file(s) located, {missing} package(s) or product file(s) not held",
                path.display(),
                ix.entries().len(),
                rows.iter().filter(|r| !r["path"].is_null()).count()
            ),
        );
    }
    code
}

/// `ngfxe library`.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    match cmd {
        Cmd::Index {
            fresh,
            out,
            firmwares,
            corpus,
            json,
        } => index_cmd(*fresh, out.as_ref(), [firmwares.as_ref(), corpus.as_ref()], *json, con),
        Cmd::Check { json } => check(*json, con),
    }
}
