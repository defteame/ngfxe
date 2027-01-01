// SPDX-License-Identifier: MPL-2.0

//! `ngfxe images list|fetch`: a registry's pre-built flash images, fetched into the cache exactly where the factory
//! would put them (`<build>/r<N>/final.nor` and `stamp.json`), so `ngfxe run`, the scenario runner and the launcher
//! find them unchanged. `ngfxe factory publish` makes a registry's folder; any static server serves one.
//!
//! - The registry is configuration only: `--server URL|DIR|ngfxe`, else `NGFXE_IMAGE_SERVER`. An `http(s)://` URL of a
//!   registry's index or a manifest (or of their folder: `registry.json`, else `manifest.json`), or a folder; `ngfxe`
//!   names ngfxe's public registry, whose signature is checked against the built-in keys (an unsigned one is refused).
//!   Nothing is asked unless a registry is named.
//! - fetch: each file downloaded (a partial one resumed), its SHA-256 checked, inflated, the image's SHA-256 and stamp
//!   checked, and only then stored; a progress line on a terminal. An image the cache holds is left; another image of
//!   its build is kept unless `--force` (judged by the image's hash, whatever its stamp says).
//!
//! Exit 0 when everything asked for is in the cache, 1 when a fetch failed, 3 when the registry or the manifest is
//! refused (or an id is not in it), 4 when another image was kept.

use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR};
use ngfxe_host::console::{Console, To};
use ngfxe_images::listing::Reads;
use ngfxe_images::manifest::{Image, Manifest};
use ngfxe_images::net::{Client, Progress};
use ngfxe_images::offer::{self, Lay, Local, Ours, This, progress_text, size_text};
use ngfxe_images::source::Source;
use ngfxe_images::store::{self, DieCache, FetchError, Fetched};
use serde_json::{Value, json};

use crate::exit;
use crate::factory;

/// This ngfxe's factory revision and machine behaviour for the UPP node's boards: what the offer's rows are judged by,
/// as in the apps.
pub(crate) const THIS: This = This {
    factory: FACTORY_REV,
    machine_behaviour: MACHINE_BEHAVIOUR,
};

/// [`THIS`], and the pairs of the lays with their own in this build: their images are read and judged by them. A build
/// without such a lay's machine reads none of its images.
pub(crate) fn ours() -> Ours {
    Ours {
        this: THIS,
        lays: ngfxe_emu_factory::own_pairs()
            .into_iter()
            .map(|(procedure, (factory, machine_behaviour))| Lay {
                procedure: procedure.to_owned(),
                by: This {
                    factory,
                    machine_behaviour,
                },
            })
            .collect(),
    }
}

/// Where the images come from and go.
#[derive(clap::Args, Debug, Clone, Default)]
pub(crate) struct Where {
    /// The registry: an http(s) URL (its folder, its registry.json or manifest.json), a folder, or `ngfxe` (ngfxe's
    /// public registry, its signature checked; default: NGFXE_IMAGE_SERVER, else none)
    #[arg(long, value_name = "URL|DIR|ngfxe")]
    server: Option<String>,
    /// The cache folder; flash images go in its dies/ (default: NGFXE_CACHE, else the user's cache folder)
    #[arg(long, value_name = "DIR")]
    cache: Option<PathBuf>,
    /// The flash images' folder itself, holding <build>/r<N>/final.nor (default: the cache's dies/)
    #[arg(long, value_name = "DIR")]
    dies: Option<PathBuf>,
    /// One JSON document on stdout instead of text
    #[arg(long)]
    json: bool,
}

/// `ngfxe images`' commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// The registry's images per model and hardware revision, and which of them the cache holds
    List {
        #[command(flatten)]
        at: Where,
    },
    /// Fetch images into the cache, each checked (SHA-256) before it is stored (default: every image made by this
    /// ngfxe's factory revision and machine behaviour)
    Fetch {
        /// Image ids (`ngfxe images list` shows them), or builds (the image of the build this ngfxe fits best)
        #[arg(value_name = "ID|BUILD")]
        ids: Vec<String>,
        /// Every image the registry offers, whatever factory revision and machine behaviour made it
        #[arg(long, conflicts_with = "ids")]
        all: bool,
        /// Fetch even an image the cache holds, and replace another image of its build
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        at: Where,
    },
}

/// What names ngfxe's public registry on the command line.
const NGFXE: &str = "ngfxe";

/// The server's text: `--server`, else `NGFXE_IMAGE_SERVER`; `ngfxe` as ngfxe's public registry's URL.
fn server_text(at: &Where) -> Result<String, String> {
    if let Some(s) = &at.server {
        return Ok(if s.trim() == NGFXE {
            ngfxe_signing::REGISTRY.to_owned()
        } else {
            s.clone()
        });
    }
    match ngfxe_images::source::from_env() {
        Some(v) => Ok(v),
        None => Err(
            "no registry: give --server URL|DIR|ngfxe (`ngfxe`: ngfxe's public registry, its signature checked) \
             or set NGFXE_IMAGE_SERVER to a URL or a folder (there is no default: pre-built flash images are Nokia's \
             firmware and come only from a registry you name)"
                .to_owned(),
        ),
    }
}

/// The server, the die cache, the images and how the index is signed; or the refusal's words. ngfxe's own registry is
/// held to the keys built in (its signature required).
fn open(
    at: &Where,
    ours: &Ours,
    writing: bool,
    con: &mut Console,
) -> Result<(Source, DieCache, Manifest, Client, String), String> {
    let text = server_text(at)?;
    let source = Source::parse(&text)?;
    let dies = factory::dies_root(at.cache.as_ref(), at.dies.as_ref(), writing)?;
    let client = Client::new();
    let reads = Reads {
        lays: &ours.lays,
        ..Reads::ONE
    };
    let got = store::fetch_listing(&client, &source, reads).map_err(|e| match e {
        FetchError::Net(n) => n.to_string(), // it names the URL
        other => format!("{source}: {other}"),
    })?;
    let ngfxe = text.trim() == ngfxe_signing::REGISTRY;
    let keys = ngfxe_signing::built_in();
    let signed = store::check_signature(&client, &got, ngfxe.then_some(keys.as_slice()), None)
        .map_err(|e| format!("{source}: {e}"))?;
    let said = match signed {
        store::Signed::Trusted(k) => format!("signed by ngfxe's key {}", k.fingerprint()),
        store::Signed::Named(k) => format!("signed by its key {}, not pinned", k.fingerprint()),
        store::Signed::Unsigned => "unsigned".to_owned(),
    };
    for s in &got.listing.skipped {
        con.line(To::Err, &format!("ngfxe images: {source}: skipped {s}"));
    }
    Ok((source, DieCache::new(dies), got.listing.manifest, client, said))
}

fn refused(con: &mut Console, why: &str) -> u8 {
    con.line(To::Err, &format!("ngfxe images: {why}"));
    exit::REJECTED
}

fn list(at: &Where, con: &mut Console) -> u8 {
    let ours = ours();
    let (source, cache, m, _, signed) = match open(at, &ours, false, con) {
        Ok(x) => x,
        Err(why) => return refused(con, &why),
    };
    let groups = offer::offer(&m, &ours, &|img| cache.local(img));
    if at.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.images.cli/1", "command": "list", "server": source.to_string(),
                    "signed": signed, "dies": cache.root().display().to_string(), "made": m.made,
                    "producer": m.producer, "this": ours, "groups": groups}),
        );
        return exit::OK;
    }
    con.line(
        To::Out,
        &format!(
            "server    {source}  (made {} by {} {}; {signed})",
            m.made, m.producer.name, m.producer.version
        ),
    );
    con.line(To::Out, &format!("dies      {}", cache.root().display()));
    for g in &groups {
        con.line(To::Out, &g.title());
        for r in &g.rows {
            con.line(
                To::Out,
                &format!(
                    "  {:<20} {:<22} {:<26} {:>9}  {}",
                    r.id,
                    r.firmware_text(),
                    r.revision(),
                    size_text(r.download),
                    r.state()
                ),
            );
            if let Some(n) = r.note() {
                con.line(To::Out, &format!("  {:<20} note: {n}", ""));
            }
        }
    }
    con.line(To::Out, &format!("images: {}", offer::summary(&groups)));
    exit::OK
}

/// The images `ids` names (an id, or a build: its best fit), or every fitting one (`all`: every one); the names
/// that are neither.
fn select<'m>(m: &'m Manifest, ours: &Ours, ids: &[String], all: bool) -> Result<Vec<&'m Image>, Vec<String>> {
    if ids.is_empty() {
        return Ok(m.images.iter().filter(|i| all || ours.made(i)).collect());
    }
    let mut out: Vec<&Image> = Vec::new();
    let mut unknown = Vec::new();
    for id in ids {
        // a build's images are of one lay: its first one says which pair they are judged by
        let best = || {
            let by = ours.of(m.images.iter().find(|i| i.build == *id)?);
            m.of_build(id, by.factory, by.machine_behaviour).first().copied()
        };
        let found = m.find(id).or_else(best);
        match found {
            Some(i) if !out.iter().any(|o| o.id == i.id) => out.push(i),
            Some(_) => {}
            None => unknown.push(id.clone()),
        }
    }
    if unknown.is_empty() { Ok(out) } else { Err(unknown) }
}

/// The progress line on a terminal: redrawn at most ten times a second.
struct Line {
    live: bool,
    id: String,
    t0: Instant,
    last: Option<Instant>,
}

impl Line {
    #[allow(clippy::print_stderr, reason = "the progress line, redrawn in place on the terminal")]
    fn show(&mut self, p: Progress, done: bool) {
        if !self.live {
            return;
        }
        let now = Instant::now();
        if !done
            && self
                .last
                .is_some_and(|l| now.duration_since(l) < Duration::from_millis(100))
        {
            return;
        }
        self.last = Some(now);
        let secs = now.duration_since(self.t0).as_secs_f64().max(0.001);
        let rate = (p.done - p.resumed) as f64 / secs;
        eprint!(
            "\r  {}  {}  {}/s{}   {}",
            self.id,
            progress_text(p.done, p.total),
            size_text(rate as u64),
            if p.resumed > 0 {
                format!(", resumed at {}", size_text(p.resumed))
            } else {
                String::new()
            },
            if done { "\n" } else { "" },
        );
    }
}

fn fetch(ids: &[String], all: bool, force: bool, at: &Where, con: &mut Console) -> u8 {
    let ours = ours();
    let (source, cache, m, client, _) = match open(at, &ours, true, con) {
        Ok(x) => x,
        Err(why) => return refused(con, &why),
    };
    let chosen = match select(&m, &ours, ids, all) {
        Ok(c) => c,
        Err(unknown) => {
            return refused(
                con,
                &format!(
                    "{source} offers no image {} (`ngfxe images list` shows its ids)",
                    unknown.join(", ")
                ),
            );
        }
    };
    if chosen.is_empty() {
        return refused(
            con,
            &format!(
                "{source} offers no image made by this ngfxe's factory revision {} and machine behaviour {} \
                 (`ngfxe images list` shows what it offers; --all fetches every image)",
                THIS.factory, THIS.machine_behaviour
            ),
        );
    }
    if !at.json {
        con.line(To::Out, &format!("server    {source}"));
        con.line(To::Out, &format!("dies      {}", cache.root().display()));
        con.flush();
    }
    let live = !at.json && std::io::stderr().is_terminal();
    let cancel = AtomicBool::new(false);
    let t0 = Instant::now();
    let (mut fetched, mut here, mut kept, mut failed, mut rows) = (0usize, 0usize, 0usize, 0usize, Vec::new());
    for img in chosen {
        let mut line = Line {
            live,
            id: img.id.clone(),
            t0: Instant::now(),
            last: None,
        };
        let mut last = Progress::default();
        let r = store::fetch(
            &client,
            &source,
            &cache,
            img,
            force,
            &mut |p| {
                last = p;
                line.show(p, false);
            },
            &cancel,
        );
        if last.total > 0 {
            line.show(last, true);
        }
        let v: Value = match r {
            Ok(Fetched::AlreadyHere(path)) => {
                here += 1;
                if !at.json {
                    con.line(To::Out, &format!("  HERE      {}  {}", img.id, path.display()));
                }
                json!({"id": img.id, "status": "here", "path": path.display().to_string()})
            }
            Ok(Fetched::Installed {
                path,
                bytes,
                resumed,
                was,
            }) => {
                fetched += 1;
                if !at.json {
                    con.line(
                        To::Out,
                        &format!(
                            "  FETCHED   {}  {}  ({} came down{}{}; SHA-256 checked)",
                            img.id,
                            path.display(),
                            size_text(bytes),
                            if resumed > 0 {
                                format!(", resumed at {}", size_text(resumed))
                            } else {
                                String::new()
                            },
                            if matches!(was, Local::Other { .. }) {
                                "; another flash image of its build replaced"
                            } else {
                                ""
                            },
                        ),
                    );
                }
                json!({"id": img.id, "status": "fetched", "path": path.display().to_string(), "bytes": bytes,
                       "resumed": resumed, "replaced": matches!(was, Local::Other { .. })})
            }
            // another flash image of its build, by its hash: kept unless asked
            Err(FetchError::AnotherDie { sha256, .. }) => {
                kept += 1;
                if !at.json {
                    con.line(
                        To::Out,
                        &format!(
                            "  KEPT      {}  the cache holds another flash image of {} ({}…): --force replaces it",
                            img.id,
                            img.build,
                            sha256.get(..16).unwrap_or(&sha256)
                        ),
                    );
                }
                json!({"id": img.id, "status": "kept", "other": sha256})
            }
            Err(e) => {
                failed += 1;
                if !at.json {
                    con.line(To::Out, &format!("  FAILED    {}  {e}", img.id));
                }
                json!({"id": img.id, "status": "failed", "why": e.to_string()})
            }
        };
        rows.push(v);
        con.flush();
    }
    let code = if failed > 0 {
        exit::FAILURE
    } else if kept > 0 {
        exit::PARTIAL
    } else {
        exit::OK
    };
    if at.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.images.cli/1", "command": "fetch", "server": source.to_string(),
                    "dies": cache.root().display().to_string(), "images": rows,
                    "millis": t0.elapsed().as_millis(), "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "images: {fetched} fetched, {here} already here, {kept} kept, {failed} failed in {:.1} s",
                t0.elapsed().as_secs_f64()
            ),
        );
    }
    code
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    match cmd {
        Cmd::List { at } => list(at, con),
        Cmd::Fetch { ids, all, force, at } => fetch(ids, *all, *force, at, con),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_layout_is_the_factory_layout() {
        // the pre-built images' idea of the cache is the factory's own (ngfxe-images keeps it without the machine)
        let mut img = Image {
            id: String::new(),
            build: "zz-build".to_owned(),
            product: String::new(),
            model: String::new(),
            firmware: String::new(),
            firmware_date: String::new(),
            board: String::new(),
            board_title: String::new(),
            hwid: None,
            factory: FACTORY_REV,
            machine_behaviour: MACHINE_BEHAVIOUR,
            made: String::new(),
            image: ngfxe_images::manifest::Blob {
                size: 1,
                sha256: String::new(),
            },
            file: ngfxe_images::manifest::Remote {
                url: String::new(),
                encoding: None,
                size: 1,
                sha256: String::new(),
                mirrors: Vec::new(),
            },
            stamp: None,
            notes: String::new(),
            media: Vec::new(),
            procedure: String::new(),
            profile: None,
        };
        assert_eq!(
            ngfxe_images::cache::image_die(&img),
            ngfxe_emu_factory::die_path("zz-build")
        );
        assert_eq!(
            ngfxe_images::cache::image_stamp(&img),
            ngfxe_emu_factory::stamp_path("zz-build")
        );
        assert_eq!(ngfxe_images::verify::STAMP_SCHEMA, ngfxe_emu_factory::stamp::SCHEMA);
        img.factory += 1;
        assert_ne!(
            ngfxe_images::cache::image_die(&img),
            ngfxe_emu_factory::die_path("zz-build")
        );
        // a die of a lay of its own: where the factory keeps it, whatever its lay's own revision, with its NAND where
        // it has one
        "zz-lay".clone_into(&mut img.procedure);
        assert_eq!(
            ngfxe_images::cache::image_die(&img),
            ngfxe_emu_factory::die_path("zz-build")
        );
        let nand = ngfxe_images::manifest::Medium {
            name: "final.nand".to_owned(),
            image: img.image.clone(),
            file: img.file.clone(),
        };
        img.media.push(nand.clone());
        assert_eq!(
            ngfxe_images::cache::image_die(&img),
            ngfxe_emu_factory::die_path("zz-build")
        );
        assert_eq!(
            ngfxe_images::cache::image_medium(&img, &nand),
            ngfxe_emu_factory::medium_path("zz-build", "soc.nand")
        );
    }

    /// The lays with a pair of their own are those of the families this build runs, each judged by what the factory
    /// stamps its dies with, never by the one pair of the others; and a page that does not run them judges their images
    /// by the same (`lays.json`, made from the sources).
    #[test]
    fn a_lay_s_own_pair_is_the_factory_s() {
        let ours = ours();
        assert_eq!(ours.this, THIS);
        let at = "src/emulator/libs/app/ngfxe-core/src/generated/lays.json";
        let text = std::fs::read(ngfxe_testkit::corpus::repo_root().join(at)).unwrap();
        let page: Vec<Lay> = serde_json::from_slice(&text).unwrap();
        assert!(!page.is_empty() && page.iter().all(|l| l.by != THIS), "{page:?}");
        // of the page's, in its order, those of the families in this build: all of them, some or none
        let here = [
            (cfg!(feature = "tiku"), "dct4-tiku"),
            (cfg!(feature = "wd2"), "dct4-wd2"),
            (cfg!(feature = "upp-omap1"), "dct4-ape"),
        ];
        assert!(
            page.iter().all(|l| here.iter().any(|(_, p)| *p == l.procedure)),
            "{page:?}"
        );
        let built = |l: &Lay| here.iter().any(|(built, p)| *built && *p == l.procedure);
        let due: Vec<Lay> = page.into_iter().filter(built).collect();
        assert_eq!(ours.lays, due);
    }
}
