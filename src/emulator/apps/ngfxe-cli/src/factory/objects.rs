// SPDX-License-Identifier: MPL-2.0

//! The flash images' object store (`ngfxe_images_publish::objects`): the public files bucket (through its S3 API, or a
//! local stand-in) and the private index beside it.
//!
//! - `publish --s3 URL --index URL` ([`publish`](super::publish)): the cache's images, built first where missing, each
//!   member and stamp written once under `files/` by its SHA-256 (`If-None-Match: *`, `x-amz-meta-sha256`; a key
//!   already there is checked by its bytes, so a squatted key fails by name), then its index entry, last. Never an
//!   offer: the deploy makes those.
//! - `--from DIR|URL`: a published folder instead of the cache (on disk, or a store's prefix read with the same key).
//!   Every file is checked as a client checks a download, each image against its build's recorded image, and its
//!   entry made again here from the image (the machine's own identification), which must equal the folder's: nothing
//!   a build server says is taken on its word. A translator's profile goes after its image, one that is missing or
//!   doesn't check left out with a note: the image is published without it.
//! - `presign`: presigned links (`ngfxe.links/1`) for a machine that holds no key (a build server): per build, its
//!   image's member and stamp of this ngfxe (and its profile, where its procedure's images bring one), and
//!   `manifest.json`. Written to a file, never printed: a link is a bearer
//!   credential while it lasts.
//! - `publish --out DIR --upload LINKS`: the folder made, then sent through the links, the manifest last.
//!
//! The key is read at run time from [`s3::KEY_ID_VAR`] and [`s3::SECRET_VAR`], or the secret from a file
//! ([`s3::SECRET_FILE_VAR`], a mounted secret); never a flag's value, never printed ([`Credentials::from_env`]). The
//! region: `--region`, else [`s3::REGION_VAR`], else `auto` ([`s3::region`]).

use std::path::{Path, PathBuf};
use std::time::Instant;

use ngfxe_emu_factory::Stamp;
use ngfxe_host::console::{Console, To};
use ngfxe_images::listing::Reads;
use ngfxe_images::manifest::{self, Image};
use ngfxe_images::offer::size_text;
use ngfxe_images_publish::objects::{self, Fate, Folder, Links, Published};
use ngfxe_images_publish::s3::{self, Bucket, Credentials};
use serde_json::{Value, json};

use super::publish::{describe, line_of};
use crate::exit;
use crate::factory;

/// Seconds since 1970, the buckets' signing clock (0 while the clock reads before 1970).
fn now() -> u64 {
    ngfxe_host::clock::unix_now().unwrap_or(0)
}

/// The bucket at `url`, signing with `creds` in `region`.
///
/// # Errors
/// Not a store's URL.
pub(crate) fn bucket(url: &str, region: &str, creds: &Credentials) -> Result<Bucket, String> {
    Bucket::new(url, region, creds.clone(), Box::new(now))
}

/// The two buckets of `--s3` and `--index`, or the exit code (the reason said).
pub(crate) fn open(
    files: &str,
    index: &str,
    region_flag: Option<&str>,
    con: &mut Console,
) -> Result<(Bucket, Bucket), u8> {
    let fail = |con: &mut Console, why: String| {
        con.line(To::Err, &format!("ngfxe factory publish: {why}"));
        exit::USAGE
    };
    let creds = Credentials::from_env().map_err(|e| fail(con, e))?;
    let region = s3::region(region_flag);
    let f = bucket(files, &region, &creds).map_err(|e| fail(con, format!("--s3 {e}")))?;
    let i = bucket(index, &region, &creds).map_err(|e| fail(con, format!("--index {e}")))?;
    Ok((f, i))
}

/// What a publish made of an image's objects in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    /// The store has these files: nothing written.
    Same,
    /// A dry run: some would be written.
    Would,
    /// Some written.
    Published,
}

impl Stored {
    /// Its word in a line (nine wide).
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Stored::Same => "SAME     ",
            Stored::Would => "WOULD PUT",
            Stored::Published => "PUBLISHED",
        }
    }

    /// Its status in the JSON document's row.
    pub(crate) const fn status(self) -> &'static str {
        match self {
            Stored::Same => "same",
            Stored::Would => "would-publish",
            Stored::Published => "published",
        }
    }
}

/// What became of an image's objects, and the note that names them.
pub(crate) fn fates(p: &Published, dry_run: bool) -> (Stored, String) {
    let all = [Some(&p.member), p.stamp.as_ref(), Some(&p.index)];
    let fates: Vec<Fate> = all
        .into_iter()
        .flatten()
        .chain(&p.media)
        .chain(&p.profile)
        .map(|(_, f)| *f)
        .collect();
    let named = |f: Fate| -> Vec<&str> {
        let mut v = Vec::new();
        if p.member.1 == f {
            v.push("the member");
        }
        for (name, _) in p.media.iter().filter(|(_, fate)| *fate == f) {
            v.push(name.as_str());
        }
        if p.stamp.as_ref().is_some_and(|s| s.1 == f) {
            v.push("the stamp");
        }
        if p.index.1 == f {
            v.push("the index entry");
        }
        if p.profile.iter().any(|(_, fate)| *fate == f) {
            v.push("the translator's profile");
        }
        v
    };
    if fates.iter().all(|f| *f == Fate::Same) {
        return (Stored::Same, String::from("the store has these files"));
    }
    if dry_run {
        return (Stored::Would, format!("would write {}", named(Fate::Wanted).join(", ")));
    }
    let same = named(Fate::Same);
    let note = if same.is_empty() {
        format!("wrote {}", named(Fate::Written).join(", "))
    } else {
        format!(
            "wrote {}; {} there already",
            named(Fate::Written).join(", "),
            same.join(", ")
        )
    };
    (Stored::Published, note)
}

/// `ngfxe factory presign` (module docs).
#[allow(clippy::too_many_arguments)]
pub(crate) fn presign_main(
    builds: &[String],
    at: &str,
    get: bool,
    expires: u32,
    names: &[String],
    region_flag: Option<&str>,
    out: &Path,
    con: &mut Console,
) -> u8 {
    let fail = |con: &mut Console, code: u8, why: &str| {
        con.line(To::Err, &format!("ngfxe factory presign: {why}"));
        code
    };
    let list = match factory::recipes(builds) {
        Ok(l) => l,
        Err(u) => return fail(con, exit::USAGE, &format!("unknown build(s) {}", u.join(", "))),
    };
    let creds = match Credentials::from_env() {
        Ok(c) => c,
        Err(e) => return fail(con, exit::USAGE, &e),
    };
    let b = match bucket(at, &s3::region(region_flag), &creds) {
        Ok(b) => b,
        Err(e) => return fail(con, exit::USAGE, &format!("--s3 {e}")),
    };
    let mut all: Vec<String> = Vec::new();
    if !builds.is_empty() || names.is_empty() {
        for r in &list {
            if ngfxe_catalogue::ids::parse_die_id(&r.build).1 == ngfxe_desc::PmSource::Bare {
                continue;
            }
            // the build's image of this ngfxe: its procedure's revision of record, its board's machine behaviour
            let Some((factory, machine)) = ngfxe_emu_factory::pair_of(r) else {
                return fail(
                    con,
                    exit::USAGE,
                    &format!(
                        "{}: this ngfxe makes no image of it (its procedure or its board's line)",
                        r.build
                    ),
                );
            };
            let id = manifest::image_id(&r.build, factory, machine);
            all.push(manifest::file_name(&id));
            all.extend(ngfxe_desc::media::laid_on(r.board).map(|slot| manifest::medium_file_name(&id, slot)));
            all.push(manifest::stamp_name(&id));
            if ngfxe_emu_proto::factory::brings_profile(r.procedure.0) {
                all.push(manifest::profile_name(&id));
            }
        }
        all.push(manifest::MANIFEST_NAME.to_owned());
    }
    all.extend(names.iter().cloned());
    all.sort();
    all.dedup();
    let links = match Links::new(&b, if get { "GET" } else { "PUT" }, &all, now(), expires) {
        Ok(l) => l,
        Err(e) => return fail(con, exit::USAGE, &e),
    };
    let text = serde_json::to_string_pretty(&links).unwrap_or_default();
    if let Err(e) = ngfxe_images::store::write_atomic(out, format!("{text}\n").as_bytes()) {
        return fail(con, exit::FAILURE, &e);
    }
    con.line(
        To::Out,
        &format!(
            "presign: {} {} link{} into {} until {}, in {} (bearer credentials: hand the file to the machine that uses \
             it, never to a log)",
            links.links.len(),
            links.method,
            if links.links.len() == 1 { "" } else { "s" },
            b.url(),
            links.until,
            out.display()
        ),
    );
    exit::OK
}

/// `--upload LINKS` after a folder is made: the folder sent through the links (module docs); the exit code on failure.
pub(crate) fn upload_after(dir: &Path, links: &Path, json_out: bool, con: &mut Console) -> Result<Vec<Value>, u8> {
    let fail = |con: &mut Console, why: String| {
        con.line(To::Err, &format!("ngfxe factory publish --upload: {why}"));
        exit::FAILURE
    };
    let bytes = std::fs::read(links).map_err(|e| fail(con, format!("{}: {e}", links.display())))?;
    let l = Links::read(&bytes).map_err(|e| fail(con, format!("{}: {e}", links.display())))?;
    let t0 = Instant::now();
    let ours = crate::images::ours();
    let reads = Reads {
        lays: &ours.lays,
        ..Reads::ONE
    };
    let sent = objects::upload_with(dir, &l, reads).map_err(|e| fail(con, e))?;
    let total: u64 = sent.iter().map(|(_, n)| n).sum();
    if !json_out {
        con.line(
            To::Out,
            &format!(
                "upload: {} file{} ({}) sent through the links in {:.1} s, {} last",
                sent.len(),
                if sent.len() == 1 { "" } else { "s" },
                size_text(total),
                t0.elapsed().as_secs_f64(),
                manifest::MANIFEST_NAME
            ),
        );
    }
    Ok(sent.into_iter().map(|(n, b)| json!({"name": n, "bytes": b})).collect())
}

/// A published folder's image, checked and made again here.
struct Checked {
    /// Its entry.
    img: Image,
    /// Its members in the order the entry names them.
    members: Vec<Vec<u8>>,
    /// Its stamp.
    stamp: Option<Vec<u8>>,
    /// Its translator's profile, packed, which its entry then names; or why the one the folder names is left out.
    profile: Option<Result<Vec<u8>, String>>,
}

/// One staged image checked and made again here (module docs), or why not.
fn checked(from: &Folder, img: &Image) -> Result<Checked, String> {
    let recipe = factory::recipes(std::slice::from_ref(&img.build))
        .ok()
        .and_then(|v| v.into_iter().next())
        .ok_or_else(|| format!("{}: no build of that name", img.build))?;
    // this ngfxe's pair for the build: its procedure's revision of record, its board's machine behaviour
    let (factory, machine) = ngfxe_emu_factory::pair_of(&recipe).ok_or_else(|| {
        format!(
            "{}: this ngfxe makes no image of it (its procedure or its board's line)",
            img.build
        )
    })?;
    if (img.factory, img.machine_behaviour) != (factory, machine) {
        return Err(format!(
            "made by factory revision {} and machine behaviour {}; this ngfxe's are {factory} and {machine}",
            img.factory, img.machine_behaviour
        ));
    }
    let record = recipe
        .die()
        .ok_or_else(|| format!("{}: no die of record to hold it to", img.build))?
        .to_owned();
    if !ngfxe_desc::media::laid_on(recipe.board).eq(img.media.iter().map(manifest::Medium::ext)) {
        return Err(format!("{}: its other media do not match the board", img.id));
    }
    let (die, stamp) = objects::load(from, img)?;
    if img.image.sha256 != record {
        return Err(format!(
            "its die is not {}'s die of record (SHA-256 {}, the record's {record})",
            img.build, img.image.sha256
        ));
    }
    let media = objects::load_media(from, img)?;
    let mut rebuilt = rebuild(img, recipe.procedure.0, &die, &media, stamp)?;
    // the profile is judged by itself: it is worth speed alone
    let bare = Image {
        profile: None,
        ..img.clone()
    };
    if rebuilt.img != bare {
        let a = serde_json::to_value(&rebuilt.img).unwrap_or(Value::Null);
        let b = serde_json::to_value(&bare).unwrap_or(Value::Null);
        let field = a
            .as_object()
            .and_then(|o| o.iter().find(|(k, v)| b.get(k.as_str()) != Some(*v)))
            .map_or("its fields", |(k, _)| k.as_str())
            .to_owned();
        return Err(format!(
            "its entry is not what this ngfxe makes of its die ({field} differs)"
        ));
    }
    if img.profile.is_some() {
        let named = objects::load_profile(from, img);
        rebuilt.profile = Some(named.and_then(|p| {
            if !ngfxe_emu_proto::factory::brings_profile(recipe.procedure.0) {
                return Err("its procedure's images bring none".to_owned());
            }
            let p = p.unwrap_or_default();
            ngfxe_emu_factory::profile::check(recipe.board, &super::publish::whole(&die, &media), &p)?;
            ngfxe_images_publish::publish::add_profile(&mut rebuilt.img, &p)
        }));
    }
    Ok(rebuilt)
}

/// Recreate the complete entry and gzip members from the verified die and the board's lay procedure: with its lay where
/// that procedure has a pair of its own or the die has other `media`, so an entry made without it is refused.
fn rebuild(
    img: &Image,
    procedure: &str,
    die: &[u8],
    media: &[(String, Vec<u8>)],
    stamp: Option<Vec<u8>>,
) -> Result<Checked, String> {
    let stamped = stamp.as_deref().and_then(Stamp::from_json);
    let own = super::publish::own_lay(procedure) || !img.media.is_empty();
    if own {
        let s = stamped
            .as_ref()
            .ok_or("a die of a lay of its own needs a factory stamp")?;
        if let Some(why) = super::publish::bringup_refusal(s) {
            return Err(why);
        }
    }
    let stamp_made = stamped.map(|s| s.host.built).filter(|b| !b.is_empty());
    let facts = describe(
        die,
        &format!("{} (a published folder's die)", img.build),
        &img.build,
        img.factory,
        img.machine_behaviour,
        stamp_made.unwrap_or_else(|| img.made.clone()),
    )?;
    let (fresh, members) = if !own {
        let (one, gz) = ngfxe_images_publish::publish::entry(&facts, die, stamp.as_deref())?;
        (one, vec![gz])
    } else {
        let others = ngfxe_images_publish::publish::Others {
            procedure,
            media,
            profile: None,
        };
        let raw = stamp.as_deref().ok_or("a die of a lay of its own needs a stamp")?;
        ngfxe_images_publish::publish::entry_media(&facts, die, others, raw)?
    };
    Ok(Checked {
        img: fresh,
        members,
        stamp,
        profile: None,
    })
}

/// `ngfxe factory publish --s3 … --from DIR|URL` (module docs).
pub(crate) fn from_main(
    from: &str,
    files: &str,
    index: &str,
    region_flag: Option<&str>,
    dry_run: bool,
    json_out: bool,
    con: &mut Console,
) -> u8 {
    let (fb, ib) = match open(files, index, region_flag, con) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let source = if manifest::is_http(from) {
        match Credentials::from_env().and_then(|c| bucket(from, &s3::region(region_flag), &c)) {
            Ok(b) => Folder::Store(Box::new(b)),
            Err(e) => {
                con.line(To::Err, &format!("ngfxe factory publish: --from {e}"));
                return exit::USAGE;
            }
        }
    } else {
        Folder::Dir(PathBuf::from(from))
    };
    let t0 = Instant::now();
    let ours = crate::images::ours();
    let reads = Reads {
        lays: &ours.lays,
        ..Reads::ONE
    };
    let m = match objects::staged_with(&source, reads) {
        Ok(m) => m,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe factory publish: {e}"));
            return exit::REJECTED;
        }
    };
    if !json_out {
        con.line(To::Out, &format!("from      {}", source.describe()));
        con.line(
            To::Out,
            &format!(
                "to        {}  (index {}){}",
                fb.url(),
                ib.url(),
                if dry_run {
                    "  (a dry run: nothing is written)"
                } else {
                    ""
                }
            ),
        );
        con.flush();
    }
    let (mut published, mut same, mut failed) = (0usize, 0usize, 0usize);
    let mut rows = Vec::new();
    for img in &m.images {
        let done = checked(&source, img).and_then(|c| {
            let members: Vec<_> = c.members.iter().map(Vec::as_slice).collect();
            let mut p = objects::publish_set(&fb, &ib, &c.img, &members, c.stamp.as_deref(), dry_run)?;
            let left_out = match c.profile {
                Some(Ok(gz)) => match objects::publish_profile(&fb, &ib, &c.img, &gz, dry_run) {
                    Ok(fates) => {
                        p.profile = fates;
                        None
                    }
                    Err(why) => Some(why),
                },
                Some(Err(why)) => Some(why),
                None => None,
            };
            Ok((c.img, p, left_out))
        });
        match done {
            Ok((fresh, p, left_out)) => {
                let (stored, note) = fates(&p, dry_run);
                if stored == Stored::Same {
                    same += 1;
                } else {
                    published += 1;
                }
                if !json_out {
                    con.line(To::Out, &format!("  {} {}  ({note})", stored.word(), line_of(&fresh)));
                    if let Some(why) = &left_out {
                        con.line(To::Out, &format!("            without its translator's profile: {why}"));
                    }
                }
                let mut v = serde_json::to_value(objects::indexed(&fresh)).unwrap_or(Value::Null);
                v["status"] = json!(stored.status());
                if let Some(why) = left_out {
                    v["profile_left_out"] = json!(why);
                } else if let Some(p) = &fresh.profile {
                    v["profile"] = json!(objects::indexed_profile(p));
                }
                rows.push(v);
            }
            Err(why) => {
                failed += 1;
                if !json_out {
                    con.line(To::Out, &format!("  FAIL      {:<10} {why}", img.id));
                }
                rows.push(json!({"id": img.id, "build": img.build, "status": "failed", "why": why}));
            }
        }
        con.flush();
    }
    let code = if failed > 0 { exit::FAILURE } else { exit::OK };
    let millis = t0.elapsed().as_millis();
    if json_out {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "publish", "from": source.describe(),
                "s3": fb.url(), "index": ib.url(), "dry_run": dry_run, "images": rows,
                "same": same, "millis": millis, "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "publish{}: {published} {}, {same} the same, {failed} failed in {:.1} s; files in {}, the index in {}",
                if dry_run { " (a dry run)" } else { "" },
                if dry_run { "would be written" } else { "published" },
                millis as f64 / 1000.0,
                fb.url(),
                ib.url(),
            ),
        );
    }
    code
}
