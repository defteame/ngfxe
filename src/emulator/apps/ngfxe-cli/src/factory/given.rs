// SPDX-License-Identifier: MPL-2.0

//! `ngfxe factory build --installer …`: flash images from a person's own files, as the apps make them
//! (`ngfxe_emu_factory::personal`): installers, archives of them, and a package's files themselves, in a folder or given
//! one by one. Each path is identified; of the builds the files hold, each is made in the variant named, else in its
//! tested variant where the files hold that one, else in the first they hold whole.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use ngfxe_emu_factory::personal::{self, Built, Identified, MemberKind, Offer, SetMember};
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::{FactoryError, NoLibrary, Stage, variant};
use ngfxe_host::console::{Console, To};
use ngfxe_host::files::under;
use serde_json::json;

use super::variants::{self, Installer, Wanted};
use super::{
    FsHost, Msg, Resolved, Roots, die_of_record, limit_notes, mark_words, ready_line, resolve, short, stamp_json,
};
use crate::exit;

/// The most files of a folder that are read, as the apps read one.
const FOLDER_MAX: usize = 5_000;

/// The files under the folder `dir`, each by its path after `top`, sorted; at most [`FOLDER_MAX`]. A linked folder is not
/// followed; a folder that does not read holds none.
fn files_under(dir: &Path, top: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut todo = vec![(String::from(top), dir.to_path_buf())];
    while let Some((rel, d)) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = format!("{rel}/{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push((name, e.path())),
                Ok(_) if out.len() < FOLDER_MAX => out.push((name, e.path())),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// What a person gives: each path identified, and every file with its name (a folder's by their paths under it).
pub(super) struct Given {
    /// The paths, each with what it is.
    pub(super) what: Vec<(PathBuf, Identified)>,
    /// The files.
    pub(super) files: Vec<Installer>,
}

impl Given {
    /// Reads and identifies `paths`.
    ///
    /// # Errors
    /// A path that does not read, and why.
    pub(super) fn read(paths: &[PathBuf]) -> Result<Given, String> {
        let (mut what, mut files) = (Vec::new(), Vec::new());
        for p in paths {
            if p.is_dir() {
                let top = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut of = Vec::new();
                for (name, at) in files_under(p, &top) {
                    of.push((name, variants::read(&at)?.1));
                }
                what.push((p.clone(), personal::identify_files(&top, of.clone())));
                files.extend(of);
            } else {
                let one = variants::read(p)?;
                what.push((p.clone(), personal::identify(&one.0, &one.1)));
                files.push(one);
            }
        }
        Ok(Given { what, files })
    }

    /// The builds the files hold: the installers', and those whose main image is among the files given themselves.
    ///
    /// # Errors
    /// A file that is none of a package's, in the words that say what it is; or no build's main image among them.
    pub(super) fn builds(&self) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = Vec::new();
        for (path, i) in &self.what {
            let of: Vec<String> = match i.role {
                Some(FileRole::Installer | FileRole::VariantInstaller) => i.builds.clone(),
                // another phone's package goes beside the phone's own, which names the build
                Some(FileRole::LoaderPackage) => continue,
                Some(FileRole::FlashFile) => {
                    // of a phone with an application engine, its core: the modem's image does not say its version
                    let names = |m: &&SetMember| matches!(m.kind, MemberKind::MainImage | MemberKind::EngineCore);
                    let main = i.members.iter().filter(names);
                    main.flat_map(|m| m.builds.clone()).collect()
                }
                _ => return Err(format!("{}: {}", path.display(), i.what)),
            };
            for b in of {
                if !out.contains(&b) {
                    out.push(b);
                }
            }
        }
        if out.is_empty() {
            return Err(self.lines().join("; "));
        }
        Ok(out)
    }

    /// A line for each path: what it is.
    pub(super) fn lines(&self) -> Vec<String> {
        let line = |(p, i): &(PathBuf, Identified)| format!("given {} -- {}", p.display(), i.what);
        self.what.iter().map(line).collect()
    }

    /// The paths, as one value.
    fn paths(&self) -> String {
        let all: Vec<String> = self.what.iter().map(|(p, _)| p.display().to_string()).collect();
        all.join("; ")
    }

    /// The id of the image the files make of `build`, as the variant `wanted`; where none is named, as its tested
    /// variant, else as the first the files hold whole.
    ///
    /// # Errors
    /// The files hold no variant so named, or several.
    fn die(&self, build: &str, wanted: Option<Wanted<'_>>) -> Result<String, String> {
        let offers = personal::offers(build, &self.files);
        let chosen = match (wanted, offers) {
            (Some(w), offers) => {
                let offers = offers?;
                let i = match w {
                    Wanted::Named(w) => variant::pick(&offers, w)?,
                    Wanted::Language(l) => variant::by_language(&offers, l)?,
                };
                offers.into_iter().nth(i)
            }
            // what the files lack is said by the build itself
            (None, offers) => first_offered(offers.unwrap_or_default()),
        };
        Ok(chosen.map_or_else(|| String::from(build), |o| o.die))
    }
}

/// The variant of `offers` made where none is named: the tested one, else the first the files hold whole.
fn first_offered(offers: Vec<Offer>) -> Option<Offer> {
    let whole = |o: &Offer| o.complete;
    let at = offers
        .iter()
        .position(|o| o.reference && whole(o))
        .or_else(|| offers.iter().position(whole))?;
    offers.into_iter().nth(at)
}

/// The image `die` from `files` into the images' tree, the stages' lines to `say` as they come.
fn make(die: &str, files: &[Installer], r: &Resolved, say: &mut dyn FnMut(&str)) -> Result<Built, FactoryError> {
    let (tx, rx) = mpsc::channel::<Msg>();
    std::thread::scope(|s| {
        let job = s.spawn(move || {
            // the host lives as long as the build: its end closes the lines
            let host = FsHost {
                roots: r,
                t0: Instant::now(),
                tx: Some(tx),
            };
            personal::build_given(die, files.to_vec(), &host)
        });
        for m in rx {
            if let Msg::Line(l) = m {
                say(&l);
            }
        }
        job.join()
            .unwrap_or_else(|_| Err(FactoryError::failed(Stage::Cache, "the build stopped")))
    })
}

/// `build --installer PATH… [--pm FILE] [--variant V | --language L]`: each build the files at `paths` hold, with the
/// product file `pm` where one is given, as the variant `wanted` where one is named.
pub(super) fn build(
    paths: &[PathBuf],
    pm: Option<&Path>,
    wanted: Option<Wanted<'_>>,
    roots: &Roots,
    con: &mut Console,
) -> u8 {
    let fail = |con: &mut Console, why: &str, code: u8| {
        con.line(To::Err, &format!("ngfxe factory: {why}"));
        code
    };
    let r = match resolve(&roots.given(), true) {
        Ok(r) => r,
        Err(e) => return fail(con, &e, exit::REJECTED),
    };
    let t0 = Instant::now();
    let read = Given::read(paths).and_then(|g| Ok((g, pm.map(variants::read).transpose()?)));
    let (mut given, pm) = match read {
        Ok(x) => x,
        Err(e) => return fail(con, &e, exit::REJECTED),
    };
    let builds = match given.builds() {
        Ok(b) => b,
        Err(e) => return fail(con, &e, exit::USAGE),
    };
    if !roots.json {
        for l in given.lines() {
            con.line(To::Out, &l);
        }
        con.line(To::Out, &format!("dies      {}", r.dies.display()));
        con.flush();
    }
    let names = variants::names(&given.files);
    given.files.extend(pm);
    let (mut failed, mut rows) = (0usize, Vec::new());
    for build in &builds {
        let built = given
            .die(build, wanted)
            .map_err(|e| FactoryError::failed(Stage::Inputs, e))
            .and_then(|die| {
                make(&die, &given.files, &r, &mut |l| {
                    if !roots.json {
                        con.line(To::Out, l);
                        con.flush();
                    }
                })
            });
        match built {
            Ok(b) => {
                let (row, of_record) = told(&b, &r, roots, con);
                failed += usize::from(!of_record);
                rows.push(row);
            }
            Err(e) => {
                failed += 1;
                if !roots.json {
                    con.line(To::Out, &format!("  FAIL   {build:<10} {e}"));
                }
                rows.push(json!({"build": build, "status": "failed", "why": e.to_string()}));
            }
        }
    }
    let code = if failed > 0 { exit::FAILURE } else { exit::OK };
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "build", "installer": given.paths(),
                    "millis": t0.elapsed().as_millis(), "builds": rows, "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "factory: {} ready, {failed} failed in {:.1} s (from {names})",
                builds.len().saturating_sub(failed),
                t0.elapsed().as_secs_f64(),
            ),
        );
    }
    code
}

/// The image `b`: its lines (unless `--json`), its row, and whether it is what its id says: the tested image byte for
/// byte where the id is a tested one's.
fn told(b: &Built, r: &Resolved, roots: &Roots, con: &mut Console) -> (serde_json::Value, bool) {
    let die = b.die.split('/').next().unwrap_or_default();
    let path = under(&r.dies, &b.die);
    let status = if b.cached { "cached" } else { "built" };
    let reader = FsHost {
        roots: r,
        t0: Instant::now(),
        tx: None,
    };
    let stamp = ngfxe_emu_factory::read_stamp(&reader, die);
    // a registered build's own recipe and the image it makes; none for an untested variant's or version's id
    let tested = ngfxe_emu_factory::recipe(die, &NoLibrary);
    let record = tested.as_ref().and_then(|t| t.die());
    if !roots.json {
        con.line(
            To::Out,
            &match &stamp {
                Some(s) => ready_line(status, die, &path, s),
                None => format!(
                    "  {:<6} {die:<10} {}  (die {})",
                    status.to_uppercase(),
                    path.display(),
                    short(&b.sha256)
                ),
            },
        );
        con.line(
            To::Out,
            &match (tested.as_ref().zip(record), b.reference, mark_words(die)) {
                (Some((t, _)), true, _) => format!("         byte for byte {}", die_of_record(t)),
                (Some((t, d)), false, _) => format!("         NOT {} ({})", die_of_record(t), short(d)),
                // how far it is known: an untested variant or version
                (None, _, Some(words)) => format!("         {words}"),
                (None, _, None) => String::from("         a build nobody verified: no digest of record to hold it to"),
            },
        );
        for n in limit_notes(die) {
            con.line(To::Out, &n);
        }
    }
    let mut v = stamp.as_ref().map_or_else(|| json!({}), |s| stamp_json(s, &path));
    v["build"] = json!(die);
    v["status"] = json!(status);
    v["sha256"] = json!(b.sha256);
    v["of_record"] = json!(b.reference);
    if let Some(m) = variant::mark(die) {
        v["trial"] = json!(m);
    }
    (v, record.is_none() || b.reference)
}
