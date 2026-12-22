// SPDX-License-Identifier: MPL-2.0

//! What a host keeps, by kind, and what no phone uses (*Storage…*'s rows, [`StorageUse`]): both hosts' rules, over a
//! [`Listing`] of every file and folder under the layout's root ([`ngfxe_app_model::store::layout`]). The web core
//! lists its storage ([`listing`], through [`Storage`]); the desktop lists its folders and names each file as the
//! layout does.
//!
//! The leftovers ([`leftovers`]), each a file or a folder to remove whole:
//! - a download's part (`dies/.partial/`) and a temporary a whole-file write left (`.writing/`): the host skips the
//!   ones in use now (a download under way, a write);
//! - a die cache's folder that holds no die: in the browser, a build or a revision whose die is gone (the browser's
//!   cache holds only installed dies and their stamps); on the desktop, an empty one only (`ngfxe factory` keeps its
//!   work there while it builds);
//! - a phone folder that is no phone (neither a memory of its own nor a record) and no flash image's: what a phone
//!   deleted or an image removed left;
//! - a translators' store no session reads: while stores are not written every one, else one of another version of
//!   ngfxe or of a phone folder that is gone or one of these ([`crate::xlat_store::leftovers`]).
//!
//! Nothing a phone reads is a leftover: a phone's folder with its memory or its record, a flash image's own folder
//! (its options, its snapshots), an image, a die and its revision.

use std::collections::BTreeSet;

use ngfxe_app_model::folder::{MEDIA_DIR, NOR_FILE, RECORD_FILE};
use ngfxe_app_model::store::layout::{CONFIG, DIES, IMAGES, PHONES, SKIN_DRAFTS, SKINS, name_of};
use ngfxe_app_proto::protocol::{StorageKind, StoragePart, StorageUse};
use ngfxe_emu_proto::factory::{self, PARTIAL};

use crate::storage::Storage;

/// The temporaries' folder of the web core's whole-file writes (`web::store`'s `WRITING`).
pub const WRITING: &str = ".writing";

/// Every file and folder under a root: each file by its path with its size (`None`: it could not be read now, a file
/// another tab holds), each folder by its path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The files.
    pub files: Vec<(String, Option<u64>)>,
    /// The folders.
    pub folders: Vec<String>,
}

/// How a host's die caches are judged ([`leftovers`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dies {
    /// The browser's: a folder that holds no die is a leftover.
    Installed,
    /// The desktop's (`ngfxe factory`'s too): only an empty folder is.
    Shared,
}

/// The kind of a file by its path under the root.
#[must_use]
pub fn kind_of(path: &str) -> StorageKind {
    let mut parts = path.split('/');
    match (parts.next().unwrap_or(""), parts.next()) {
        (PHONES, _) => StorageKind::Phones,
        (DIES, Some(PARTIAL)) => StorageKind::Downloads,
        (IMAGES | DIES, _) => StorageKind::Images,
        (crate::dsp::PROGRAMS | crate::xlat_store::DIR, _) => StorageKind::Dsp,
        (SKINS | SKIN_DRAFTS, _) => StorageKind::Skins,
        (CONFIG, _) => StorageKind::Settings,
        _ => StorageKind::Other,
    }
}

/// Whether `path` is `dir` or under it.
fn under(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// The files of `l` at or under `dir`.
fn files_under<'a>(l: &'a Listing, dir: &'a str) -> impl Iterator<Item = &'a (String, Option<u64>)> + 'a {
    l.files.iter().filter(move |(p, _)| under(p, dir))
}

/// The leftovers in `l` (module head), each a path to remove whole, folders before files under none of them;
/// `images`: the folders the flash images' own phones keep (`phones/<slug>`, the image's slug); `build`: the running
/// build's identity, where stores are written and a store another version wrote is one (`None`: only a gone phone's
/// store is; every store while stores are not written).
#[must_use]
pub fn leftovers(l: &Listing, images: &BTreeSet<String>, dies: Dies, build: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // the die caches' folders: a build's, then its revisions'
    let partial = format!("{DIES}/{PARTIAL}");
    for dir in &l.folders {
        let Some(rest) = dir.strip_prefix(&format!("{DIES}/")) else {
            continue;
        };
        if under(dir, &partial) || rest.split('/').count() > 2 {
            continue;
        }
        let gone = match dies {
            Dies::Installed => !files_under(l, dir).any(|(p, _)| factory::is_die(name_of(p))),
            Dies::Shared => files_under(l, dir).next().is_none(),
        };
        if gone && !out.iter().any(|o| under(dir, o)) {
            out.push(dir.clone());
        }
    }
    // the phone folders that are no phone and no image's
    let die = format!("{MEDIA_DIR}/{NOR_FILE}");
    for dir in &l.folders {
        let Some(slug) = dir.strip_prefix(&format!("{PHONES}/")) else {
            continue;
        };
        if slug.contains('/') || images.contains(slug) {
            continue;
        }
        let phone = files_under(l, dir).any(|(p, n)| {
            let rel = &p[dir.len() + 1..];
            rel == RECORD_FILE || (rel == die && *n != Some(0))
        });
        if !phone {
            out.push(dir.clone());
        }
    }
    // the translators' stores no session reads (every one while stores are not written)
    let stores = crate::xlat_store::leftovers(l, build, &out);
    out.extend(stores);
    // the parts and the temporaries, file by file (the host skips those in use)
    for (p, _) in &l.files {
        if (under(p, &partial) || under(p, WRITING)) && !out.iter().any(|o| under(p, o)) {
            out.push(p.clone());
        }
    }
    out
}

/// What `l` holds, by kind, with `left` (its leftovers: [`leftovers`]) counted apart.
#[must_use]
pub fn use_of(l: &Listing, left: &[String]) -> StorageUse {
    let mut parts: Vec<StoragePart> = Vec::new();
    for (p, n) in &l.files {
        let kind = kind_of(p);
        let bytes = n.unwrap_or(0);
        match parts.iter_mut().find(|x| x.kind == kind) {
            Some(x) => {
                x.bytes += bytes;
                x.files += 1;
            }
            None => parts.push(StoragePart { kind, bytes, files: 1 }),
        }
    }
    parts.sort_by_key(|p| p.kind);
    let mut u = StorageUse {
        parts,
        ..StorageUse::default()
    };
    for o in left {
        let mut files = l.files.iter().filter(|(p, _)| under(p, o)).peekable();
        if files.peek().is_none() {
            // an empty folder
            u.leftover_files += 1;
        }
        for (_, n) in files {
            u.leftovers += n.unwrap_or(0);
            u.leftover_files += 1;
        }
    }
    u
}

/// Every file and folder under `dir` of `store` (`""`: its root), by their paths from the root, each file with its size
/// (`None` where it cannot be read now).
///
/// # Errors
/// The storage's (a folder that does not list).
pub async fn listing(store: &impl Storage, dir: &str) -> Result<Listing, String> {
    let mut l = Listing::default();
    let mut todo = vec![dir.to_owned()];
    while let Some(dir) = todo.pop() {
        for (name, is_dir) in store.list(&dir).await? {
            let p = if dir.is_empty() { name } else { format!("{dir}/{name}") };
            if is_dir {
                l.folders.push(p.clone());
                todo.push(p);
            } else {
                let n = store.size(&p).await.ok().flatten();
                l.files.push((p, n));
            }
        }
    }
    l.files.sort();
    l.folders.sort();
    Ok(l)
}

/// Why *Clear all data* deletes nothing while other tabs have the phones named `open` open.
#[must_use]
pub fn open_elsewhere(open: &[String]) -> String {
    match open {
        [one] => format!("Nothing was deleted: {one} is open in another tab. Close it there, then try again."),
        many => format!(
            "Nothing was deleted: {} are open in other tabs. Close them there, then try again.",
            many.join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemoryStorage;

    #[test]
    fn clear_all_data_refused_names_every_phone_open_in_another_tab() {
        let named = |names: &[&str]| open_elsewhere(&names.iter().map(|&n| n.to_owned()).collect::<Vec<_>>());
        assert_eq!(
            named(&["Kitchen"]),
            "Nothing was deleted: Kitchen is open in another tab. Close it there, then try again."
        );
        assert_eq!(
            named(&["Kitchen", "Office"]),
            "Nothing was deleted: Kitchen, Office are open in other tabs. Close them there, then try again."
        );
    }

    /// A future that never waits (a [`MemoryStorage`]'s), run to its end.
    fn now<F: Future>(f: F) -> F::Output {
        let mut f = core::pin::pin!(f);
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        match f.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(v) => v,
            core::task::Poll::Pending => panic!("a memory storage's future waited"),
        }
    }

    /// A phone folder's memory, named as the layout names it.
    fn memory(phone: &str) -> String {
        format!("{PHONES}/{phone}/{MEDIA_DIR}/{NOR_FILE}")
    }

    fn listed(files: &[(&str, u64)]) -> Listing {
        let s = MemoryStorage::new();
        for (p, n) in files {
            now(s.write(p, &vec![1u8; usize::try_from(*n).unwrap()])).unwrap();
        }
        now(listing(&s, "")).unwrap()
    }

    #[test]
    fn kinds_follow_the_layout() {
        assert_eq!(kind_of(&memory("a")), StorageKind::Phones);
        assert_eq!(kind_of("images/x.nor"), StorageKind::Images);
        assert_eq!(kind_of("dies/ab12-0100/r3/final.nor"), StorageKind::Images);
        assert_eq!(kind_of("dies/.partial/x.nor.gz.part"), StorageKind::Downloads);
        assert_eq!(kind_of("dsp-xlat/ab.xlp"), StorageKind::Dsp);
        assert_eq!(kind_of("skin-drafts/a/draft.json"), StorageKind::Skins);
        assert_eq!(kind_of("skins/a/skin.json"), StorageKind::Skins);
        assert_eq!(kind_of("config/gui.toml"), StorageKind::Settings);
        assert_eq!(kind_of("media/a.jpg"), StorageKind::Other);
        assert_eq!(kind_of(".writing/x-1"), StorageKind::Other);
    }

    #[test]
    fn what_no_phone_uses_is_left_over() {
        let l = listed(&[
            // a phone: its memory; another: its record alone; a third left with neither
            (memory("mine").as_str(), 100),
            ("phones/mine/replays/1/session.ngrl", 5),
            ("phones/named/phone.toml", 3),
            ("phones/gone/options.toml", 7),
            ("phones/gone/replays/1/start.nor", 100),
            // an image's own folder: its options, no memory kept
            ("phones/ab-12-v01.00-01020304/options.toml", 7),
            (memory("empty-die").as_str(), 0),
            // a die, a revision whose die went, a build with no die left
            ("dies/ab12-0100/r3/final.nor", 100),
            ("dies/ab12-0100/r2/stamp.json", 2),
            ("dies/ab12-0200/r1/origin", 1),
            ("dies/.partial/x.nor.gz.part", 60),
            (".writing/abc-1", 4),
            ("images/own.nor", 100),
        ]);
        let images = BTreeSet::from(["ab-12-v01.00-01020304".to_owned()]);
        let left = leftovers(&l, &images, Dies::Installed, None);
        assert_eq!(
            left,
            [
                "dies/ab12-0100/r2",
                "dies/ab12-0200",
                "phones/empty-die",
                "phones/gone",
                ".writing/abc-1",
                "dies/.partial/x.nor.gz.part",
            ]
        );
        let u = use_of(&l, &left);
        assert_eq!(u.leftovers, 2 + 1 + 107 + 60 + 4);
        assert_eq!(u.leftover_files, 7);
        let bytes = |k| u.parts.iter().find(|p| p.kind == k).map_or(0, |p| p.bytes);
        assert_eq!(bytes(StorageKind::Phones), 100 + 5 + 3 + 7 + 100 + 7);
        assert_eq!(bytes(StorageKind::Images), 100 + 2 + 1 + 100);
        assert_eq!(bytes(StorageKind::Downloads), 60);
        assert_eq!(bytes(StorageKind::Other), 4);
        assert_eq!(u.total(), 489);
    }

    #[test]
    fn the_desktop_keeps_a_die_folder_that_holds_anything() {
        let l = Listing {
            files: vec![
                ("dies/ab12-0100/r3/work/laid.nor".into(), Some(10)),
                ("dies/ab12-0200/r1/stamp.json".into(), Some(2)),
            ],
            folders: vec![
                "dies".into(),
                "dies/aa34-v0300".into(),
                "dies/ab12-0100".into(),
                "dies/ab12-0100/r3".into(),
                "dies/ab12-0100/r3/work".into(),
                "dies/ab12-0200".into(),
                "dies/ab12-0200/r1".into(),
            ],
        };
        assert_eq!(leftovers(&l, &BTreeSet::new(), Dies::Shared, None), ["dies/aa34-v0300"]);
        assert_eq!(
            leftovers(&l, &BTreeSet::new(), Dies::Installed, None),
            ["dies/aa34-v0300", "dies/ab12-0100", "dies/ab12-0200"]
        );
    }

    #[test]
    fn a_phone_another_tab_holds_is_never_left_over() {
        let l = Listing {
            files: vec![(memory("busy"), None)],
            folders: vec!["phones".into(), "phones/busy".into(), "phones/busy/media".into()],
        };
        assert!(leftovers(&l, &BTreeSet::new(), Dies::Installed, None).is_empty());
    }
}
