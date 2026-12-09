// SPDX-License-Identifier: MPL-2.0

//! Made volumes of both widths read, and hostile ones bounded.

use ngfxe_fmt_fat::{FatError, File, Limits, Volume};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::fat::{FatFile, FatSpec, SECTOR, entry, volume};

const LIMITS: Limits = Limits {
    entries: 1000,
    depth: 8,
};

/// Bytes told apart from a neighbour's: `n` of them from `seed`.
fn bytes(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8 ^ seed).collect()
}

fn files() -> Vec<FatFile> {
    vec![
        FatFile::new("predefgallery/predefphotos/Image001.jpg", &bytes(4251, 1)),
        FatFile::new(
            "predefgallery/predeftones/A tone with quite a long name.amr",
            &bytes(700, 2),
        ),
        FatFile::new("predefgallery/predefphotos/\u{416}\u{E9}.gif", &bytes(1, 3)),
        FatFile {
            attrs: 0x60,
            ..FatFile::new("FIM_perm_id", &bytes(1024, 4))
        },
        FatFile::new("empty", b""),
        FatFile {
            deleted: true,
            ..FatFile::new("predefgallery/predefphotos/Gone.jpg", &bytes(900, 5))
        },
        FatFile {
            data: None,
            ..FatFile::new("predeftemp", b"")
        },
    ]
}

fn path(f: &File) -> String {
    f.folder.iter().chain([&f.name]).fold(String::new(), |p, n| p + "/" + n)
}

#[test]
fn both_widths_give_the_live_files_with_their_bytes() {
    for (sectors, per_cluster) in [(5248, 1), (4200, 1), (14_912, 4), (3000, 2)] {
        for scattered in [false, true] {
            let spec = FatSpec {
                sectors,
                per_cluster,
                files: files(),
                scattered,
            };
            let image = volume(&spec);
            let v = Volume::open(&image).unwrap();
            assert_eq!(v.label(), "VOLUMELABEL");
            let found = v.files(&LIMITS);
            let by = |p: &str| found.iter().find(|f| path(f) == p).unwrap_or_else(|| panic!("{p}"));
            for f in spec.files.iter().filter(|f| !f.deleted) {
                let got = by(&format!("/{}", f.path));
                assert!(!got.short);
                assert_eq!(got.is_folder(), f.data.is_none());
                if let Some(d) = &f.data {
                    assert_eq!((&v.read(got), got.size as usize), (d, d.len()), "{}", f.path);
                    assert_eq!(got.attrs, f.attrs);
                    assert_eq!(got.runs.len() > 1, scattered && d.len() > per_cluster * SECTOR);
                }
            }
            let photo = by("/predefgallery/predefphotos/Image001.jpg");
            let t = photo.time.unwrap();
            assert_eq!((t.year, t.mdhms), (2004, [12, 7, 10, 42, 30]));
            assert_eq!(
                found.len(),
                9,
                "five files and four folders: no label, no link, nothing deleted"
            );
        }
    }
}

#[test]
fn a_walk_keeps_to_its_limits() {
    let image = volume(&FatSpec::phone(files()));
    let v = Volume::open(&image).unwrap();
    let top = v.files(&Limits {
        entries: 1000,
        depth: 0,
    });
    assert!(top.iter().all(|f| f.folder.is_empty()));
    assert_eq!(v.files(&Limits { entries: 3, depth: 8 }).len(), 3);
}

/// Where the top folder of the phone's shape starts, and its first table.
const ROOT: usize = SECTOR * (1 + 2 * 21);
const TABLE: usize = SECTOR;

/// A volume of the phone's shape whose top holds `entries` alone.
fn with_top(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut image = volume(&FatSpec::phone(files()));
    let all = entries.concat();
    image[ROOT..ROOT + 0x4000].fill(0);
    image[ROOT..ROOT + all.len()].copy_from_slice(&all);
    image
}

/// A long name stands only whole, in order and beside its own short name.
#[test]
fn a_broken_long_name_gives_the_short_one() {
    let long = "A name of two parts.jpg";
    let good = entry(long, *b"ANAMEO~1JPG", 0x20, 0, 0);
    assert_eq!(good.len(), 96);
    let part = |n: usize| good[32 * n..32 * n + 32].to_vec();
    let mut other = good.clone();
    other[64..72].copy_from_slice(b"OTHER   ");
    let mut dot = good.clone();
    dot[0] = 0xE5;
    let image = with_top(&[
        good.clone(),
        other,
        // the second part alone, the parts in the wrong order, the first alone, the last missing its mark
        [part(0), part(2)].concat(),
        [part(1), part(0), part(2)].concat(),
        [part(1), part(2)].concat(),
        dot,
    ]);
    let names: Vec<String> = Volume::open(&image)
        .unwrap()
        .files(&LIMITS)
        .into_iter()
        .map(|f| f.name)
        .collect();
    let short = "ANAMEO~1.JPG";
    assert_eq!(names, [long, "OTHER.JPG", short, short, short, short]);
}

/// Chains that loop, leave the volume or meet a free cluster; a folder inside itself; a cluster no table can name.
#[test]
fn hostile_chains_end() {
    let bare = |name: &[u8; 11], attrs, cluster, size| {
        let e = entry("x", *name, attrs, cluster, size);
        e[e.len() - 32..].to_vec()
    };
    let mut image = with_top(&[
        bare(b"LOOP    BIN", 0x20, 100, 5000),
        bare(b"FREE    BIN", 0x20, 300, 5000),
        bare(b"OUT     BIN", 0x20, 0xFFF0, 5000),
        bare(b"NONE    BIN", 0x20, 0, 5000),
        bare(b"HUGE    BIN", 0x20, 100, u32::MAX),
        bare(b"SELF       ", 0x10, 200, 0),
        bare(b"AGAIN      ", 0x10, 200, 0),
    ]);
    let set = |image: &mut Vec<u8>, n: usize, v: u16| {
        image[TABLE + 2 * n..TABLE + 2 * n + 2].copy_from_slice(&v.to_le_bytes())
    };
    set(&mut image, 100, 101);
    set(&mut image, 101, 100);
    set(&mut image, 300, 0);
    set(&mut image, 200, 0xFFFF);
    // folder 200 holds itself
    let at = ROOT + 0x4000 + (200 - 2) * SECTOR;
    image[at..at + SECTOR].fill(0);
    image[at..at + 32].copy_from_slice(&bare(b"INNER      ", 0x10, 200, 0));
    let v = Volume::open(&image).unwrap();
    let found = v.files(&LIMITS);
    let held: Vec<(String, usize, bool)> = found.iter().map(|f| (path(f), v.read(f).len(), f.short)).collect();
    let is = |p: &str, n, short| assert!(held.contains(&(p.to_owned(), n, short)), "{p}: {held:?}");
    is("/LOOP.BIN", 2 * SECTOR, true);
    is("/FREE.BIN", SECTOR, true);
    is("/OUT.BIN", 0, true);
    is("/NONE.BIN", 0, true);
    is("/HUGE.BIN", 2 * SECTOR, true);
    is("/SELF", SECTOR, false);
    assert_eq!(found.len(), 8, "the folder is read once, whatever names it");
}

/// A crowd of entries that share a chain is followed no further than the volume has clusters, so its places take no more
/// memory than the volume: folders of one chain, folders that each start further down it, files of it, and files of a chain
/// with no two neighbours.
#[test]
fn a_shared_chain_is_followed_once() {
    use ngfxe_testkit::synth::fat::crowd;
    const ENTRIES: usize = 400;
    let limits = Limits {
        entries: 100_000,
        depth: 16,
    };
    for (folders, apart, scattered) in [
        (true, false, false),
        (true, true, true),
        (false, false, false),
        (false, false, true),
        (false, true, true),
    ] {
        let what = format!("folders {folders}, apart {apart}, scattered {scattered}");
        let image = crowd(ENTRIES, 5000, folders, apart, scattered);
        let found = Volume::open(&image).unwrap().files(&limits);
        assert_eq!(found.len(), ENTRIES, "{what}: each is listed");
        let runs: usize = found.iter().map(|f| f.runs.len()).sum();
        let held: usize = found.iter().flat_map(|f| &f.runs).map(ExactSizeIterator::len).sum();
        assert!(
            runs <= 5000 && held <= 5000 * SECTOR,
            "{what}: {runs} runs, {held} bytes"
        );
        assert!(held > 0, "{what}: the first has its own");
    }
}

/// Every file has its folders' names: a path of names as long as they may be is followed only so far.
#[test]
fn a_long_path_ends() {
    let name = "n".repeat(250);
    let path = [name.as_str(); 8].join("/");
    let image = volume(&FatSpec::phone(vec![FatFile::new(&format!("{path}/x"), b"x")]));
    let found = Volume::open(&image).unwrap().files(&Limits {
        entries: 100,
        depth: 16,
    });
    assert_eq!(
        found.len(),
        5,
        "four folders of 250 letters are read, the fifth only named"
    );
    assert!(
        found
            .iter()
            .all(|f| f.folder.iter().map(String::len).sum::<usize>() <= 1024)
    );
}

#[test]
fn a_boot_sector_out_of_range_is_refused_in_words() {
    let good = volume(&FatSpec::phone(Vec::new()));
    let with = |at: usize, b: &[u8]| {
        let mut v = good.clone();
        v[at..at + b.len()].copy_from_slice(b);
        Volume::open(&v).err()
    };
    assert_eq!(with(11, &[0, 0]), Some(FatError::Field("sector size")));
    assert_eq!(with(13, &[0]), Some(FatError::Field("count of sectors to a cluster")));
    assert_eq!(with(13, &[3]), Some(FatError::Field("count of sectors to a cluster")));
    assert_eq!(with(14, &[0, 0]), Some(FatError::Field("count of reserved sectors")));
    assert_eq!(with(16, &[0]), Some(FatError::Field("count of tables")));
    assert_eq!(with(19, &[9, 0]), Some(FatError::Field("count of sectors")));
    assert_eq!(with(22, &[1, 0]), Some(FatError::Field("table size")));
    assert_eq!(with(22, &[0, 0]), Some(FatError::Fat32));
    assert_eq!(
        with(19, &[0, 0, 0xF8, 21, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0]),
        Some(FatError::Fat32)
    );
    assert_eq!(with(0, &[]), None);
    for n in 0..24 {
        assert_eq!(Volume::open(&good[..n]).err(), Some(FatError::Short), "{n}");
    }
}

/// A volume cut short, or with bytes of it changed, never panics, and a file never gives more than its size.
#[test]
fn damage_is_read_in_bounds() {
    let good = volume(&FatSpec::phone(files()));
    let mut rng = Rng::from_env(0x0F47);
    for _ in 0..300 {
        let mut image = good[..rng.below(good.len() as u64 / 8) as usize + 64].to_vec();
        for _ in 0..rng.below(20) {
            let at = rng.below(image.len() as u64) as usize;
            image[at] = rng.u8();
        }
        if let Ok(v) = Volume::open(&image) {
            for f in v.files(&LIMITS) {
                let n = v.read(&f).len();
                assert!(f.is_folder() || n <= f.size as usize && (f.short || n == f.size as usize));
            }
        }
    }
}
