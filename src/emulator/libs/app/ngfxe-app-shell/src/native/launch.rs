// SPDX-License-Identifier: MPL-2.0

//! A launch over the desktop's folders: the plan both hosts make ([`crate::launch`]: the session's options, what the
//! session starts from, what is kept) with this host's paths, and the phone folder's replay folders on disk.

use std::path::{Path, PathBuf};

use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_proto::options::SessionOptions;

use crate::launch::{Place, needed, prunable, replay_numbers, replays};
use crate::native::folders::{PhoneDir, copy_atomic, write_atomic};
use crate::native::images::PhoneImage;
use crate::startdie::{self, PackedImage};
use ngfxe_app_model::folder;
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_host::files;

/// What a launch starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The session's options.
    pub options: SessionOptions,
    /// The file the session starts from: the image, or the phone's kept die.
    pub from: PathBuf,
    /// Where the die is kept (written incrementally and at the end), if it is.
    pub keep_die: Option<PathBuf>,
    /// Where the backup domain is kept, if it is.
    pub keep_rtc: Option<PathBuf>,
    /// It starts from the kept die.
    pub from_kept_die: bool,
    /// What the options asked for that the board cannot honour (`PhoneOptions::fitted`), reported by the host as
    /// notices.
    pub notes: Vec<String>,
    /// The plugs the phone was left with, put back at its first step ([`crate::launch::Plan::plugs`]).
    pub plugs: Vec<(PlugAt, PlugAction)>,
    /// The settings of its world it was left with, given at its first step ([`crate::launch::Plan::sensors`]).
    pub sensors: Vec<(u16, i32)>,
}

impl Launch {
    /// Whether anything is kept.
    #[must_use]
    pub fn keeps(&self) -> bool {
        self.keep_die.is_some() || self.keep_rtc.is_some()
    }
}

/// The session options for `img` run with `o` as the phone in `dir` ([`crate::launch::plan`], with `dir`'s paths).
///
/// # Errors
/// In the launcher's words: the image cannot run, or the options do not check.
pub fn plan(img: &PhoneImage, o: &PhoneOptions, dir: &PhoneDir) -> Result<Launch, String> {
    let (die, rtc) = (dir.die(), dir.rtc());
    let p = crate::launch::plan(
        img,
        o,
        &Place {
            image: &img.path.display().to_string(),
            slug: &dir.slug(),
            die: &die.display().to_string(),
            rtc: &rtc.display().to_string(),
            has_die: dir.has_die(),
            empty_die: dir.die_is_empty(),
            settings_due: crate::kept::settings_due(
                std::fs::read_to_string(dir.path.join(crate::kept::FILE))
                    .ok()
                    .as_deref(),
            ),
        },
        |p| Path::new(p).is_file(),
    )?;
    Ok(Launch {
        options: p.options,
        from: if p.from_kept_die { die.clone() } else { img.path.clone() },
        keep_die: p.keep.then_some(die),
        keep_rtc: p.keep.then_some(rtc),
        from_kept_die: p.from_kept_die,
        notes: p.notes,
        plugs: p.plugs,
        sensors: p.sensors,
    })
}

/// The replay folders' numbers of a phone folder: its `replays/` entries whose names are numbers
/// ([`crate::launch::replay_numbers`]).
#[must_use]
pub fn replay_numbers_in(root: &Path) -> Vec<u64> {
    replay_numbers(
        std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()),
    )
}

/// The start die whose hash is `die`, as a snapshot's head names it ([`startdie`]), and its bytes: among the replay
/// folders in `replays`, newest first, then the image kept there by that hash ([`kept_image`]), then `image`. `fits`:
/// whether what lies beside it is the snapshot's too. A replay's copy is read only where the hash kept beside it is the
/// snapshot's ([`start_hash`]). The bytes are the die's as laid; an image that is a firmware file is still opened as
/// one.
#[must_use]
pub fn start_die(replays: &Path, image: &Path, die: u64, fits: impl Fn(&Path) -> bool) -> Option<(PathBuf, Vec<u8>)> {
    let start = |n: u64| replays.join(n.to_string()).join(folder::START_DIE);
    let kept = kept_image(replays, die);
    let all = startdie::candidates(replay_numbers_in(replays), start, kept.clone(), image.to_path_buf());
    let read = |c: &PathBuf| {
        let b = if c.as_path() == image {
            // a firmware file as a session lays it
            startdie::image_as(&c.display().to_string(), std::fs::read(c).ok()?, die)
        } else if *c == kept || c.parent().and_then(start_hash) == Some(die) {
            read_from(c).ok()?
        } else {
            return None;
        };
        (startdie::die_hash(&b) == die && fits(c)).then_some(b)
    };
    startdie::find(all, die, read)
}

/// The next free replay folder, pruning the oldest beyond [`ngfxe_app_model::folder::REPLAYS_KEPT`] (counting the new
/// one) but for those a kept snapshot needs: `wanted`, the starts the folder's snapshots were taken on (each its die and
/// its card, read by the caller, which links the machine: [`startdie::Start`]) ([`crate::launch::replays`]' and
/// [`crate::launch::needed`]'s rule).
pub fn next_replay(dir: &PhoneDir, wanted: &[startdie::Start]) -> PathBuf {
    let root = dir.replays();
    let numbers = replay_numbers_in(&root);
    // a folder's start looked at only where a snapshot may need it
    let keys: Vec<(u64, startdie::Start)> = if wanted.is_empty() || prunable(&numbers).is_empty() {
        Vec::new()
    } else {
        numbers
            .iter()
            .filter_map(|&n| Some((n, start_key(&root.join(n.to_string()))?)))
            .collect()
    };
    let r = replays(numbers.clone(), &needed(&numbers, &keys, wanted));
    for old in r.pruned {
        let _ = std::fs::remove_dir_all(root.join(old.to_string()));
    }
    root.join(r.next.to_string())
}

/// The start die the newest replay folder keeps (a session from the kept die copies it there), if any, by the name its
/// log gives (`start.nor`, kept packed beside that name or, by an earlier version, as it is: [`read_from`]); the newest
/// is [`crate::launch::replays`]'s `last`.
#[must_use]
pub fn last_replay_start(dir: &PhoneDir) -> Option<PathBuf> {
    let root = dir.replays();
    let last = replays(replay_numbers_in(&root), &[]).last?;
    let p = root.join(last.to_string()).join(folder::START_DIE);
    (p.is_file() || packed(&p).is_file()).then_some(p)
}

/// `path` with the ending of a copy kept packed beside it ([`folder::GZ`]).
#[must_use]
pub fn packed(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(folder::GZ);
    PathBuf::from(p)
}

/// The bytes of a file a session starts from (an image, a kept die, a replay folder's copy of its start media): the
/// file itself, else its copy kept packed beside its name ([`packed`]), inflated (at most a stage's worth,
/// [`crate::image::STAGE_MAX`]).
///
/// # Errors
/// The file's read, in the host's words (neither there: not found); a packed copy that does not inflate, in words.
pub fn read_from(path: &Path) -> std::io::Result<Vec<u8>> {
    read_upto(path, crate::image::STAGE_MAX)
}

/// [`read_from`], a packed copy inflated to at most `most` bytes: a DiskOnChip's is longer than an image.
///
/// # Errors
/// As [`read_from`]'s.
pub fn read_upto(path: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Ok(gz) = std::fs::read(packed(path)) {
                return ngfxe_host::gzip::unpack(&gz, usize::try_from(most).unwrap_or(usize::MAX))
                    .map_err(|why| std::io::Error::other(format!("{}: {why}", packed(path).display())));
            }
            // a replay's card, kept once for every start that had it where its folder could not link to it
            let copy_name = card_copy_name();
            if path.file_name().is_some_and(|n| n == copy_name.as_str())
                && let Some(folder) = path.parent()
                && let (Some(card), Some(replays)) = (card_named(folder), folder.parent())
            {
                return std::fs::read(shared_card(replays, card));
            }
            Err(e)
        }
        r => r,
    }
}

/// A replay folder's copy of the memory card its start had: `start.mmc`, beside its die.
fn card_copy_name() -> String {
    Path::new(folder::START_DIE)
        .with_extension(ngfxe_desc::media::slot::MMC)
        .display()
        .to_string()
}

/// The file of the card `card` among a phone's replays' shared cards ([`startdie::SHARED_CARDS`]), `replays` their
/// folder.
#[must_use]
pub fn shared_card(replays: &Path, card: (u32, u64)) -> PathBuf {
    replays
        .join(startdie::SHARED_CARDS)
        .join(startdie::shared_card_name(card))
}

/// The card a replay folder's start had, as its `start.hash` says ([`startdie::card_of_text`]); `None` where it says
/// none, or nothing yet.
fn card_named(folder: &Path) -> Option<(u32, u64)> {
    std::fs::read(folder.join(folder::START_HASH))
        .ok()
        .and_then(|t| startdie::card_of_text(&t))
        .flatten()
}

/// Sets the card line of a replay folder's `start.hash` ([`startdie::with_card_line`]), its die's line kept.
fn name_card(folder: &Path, card: Option<(u32, u64)>) -> Result<(), String> {
    let at = folder.join(folder::START_HASH);
    let text = std::fs::read(&at).map_err(|e| format!("{}: {e}", at.display()))?;
    let t = startdie::with_card_line(&text, card).ok_or_else(|| format!("{}: no die's hash on it", at.display()))?;
    write_atomic(&at, t.as_bytes())
}

/// The note beside a phone's own card `own` ([`startdie::CARD_NOTE`]).
fn note_of(own: &Path) -> PathBuf {
    let mut p = own.as_os_str().to_owned();
    p.push(startdie::CARD_NOTE);
    PathBuf::from(p)
}

/// The card the phone's own card file holds, `bytes` that file as a start read it, as the note beside it says
/// ([`startdie::card_noted`]): known without hashing it. `None` where the note is of another state of the file, or
/// there is none.
#[must_use]
pub fn own_card_noted(own: &Path, bytes: &[u8]) -> Option<(u32, u64)> {
    let stamp = startdie::card_stamp(bytes)?;
    std::fs::read(note_of(own))
        .ok()
        .and_then(|n| startdie::card_noted(&n, stamp))
}

/// The card a replay folder's copy at `src` (its `start.mmc`) is, as its `start.hash` names it: what a start from a
/// snapshot taken there lays, known without reading it.
#[must_use]
pub fn replay_card(src: &Path) -> Option<(u32, u64)> {
    src.parent().and_then(card_named)
}

/// A replay folder's card where its state is known (`card`) and kept already: its `start.hash` names it, and `at` (the
/// folder's `start.mmc`) is a hard link to the shared file where the system makes one (else the name alone points to
/// it: [`read_from`]). Nothing is written but the name. Whether the shared file is there: where it is not, the card is
/// kept by [`keep_card`].
#[must_use]
pub fn link_card(at: &Path, card: (u32, u64)) -> bool {
    let (Some(folder), Some(replays)) = (at.parent(), at.parent().and_then(Path::parent)) else {
        return false;
    };
    let shared = shared_card(replays, card);
    if !shared.is_file() || name_card(folder, Some(card)).is_err() {
        return false;
    }
    let _ = std::fs::remove_file(at);
    let _ = std::fs::hard_link(&shared, at);
    true
}

/// Keeps a start's memory card for its replay folder, off the start path (a thread of its own, once the session runs):
/// `src`, the card the start laid, read again and taken as it was at the start, by its `stamp` (what the phone has
/// written to its card since is behind it: [`startdie::card_at`]); its state worked out and named on the folder's
/// `start.hash` first, then kept as the shared file where it is new, and linked at `at` (the folder's `start.mmc`); and
/// for the phone's own card (`own`) noted beside it, so the next start with it writes nothing. The card's sectors and
/// digest.
///
/// # Errors
/// Why the card is not kept, in words: it was written whole since, does not read, or does not write.
pub fn keep_card(at: &Path, src: &Path, stamp: (u64, u64), own: Option<&Path>) -> Result<(u32, u64), String> {
    let file = read_from(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let bytes = startdie::card_at(&file, stamp).ok_or_else(|| format!("{} changed since the start", src.display()))?;
    let image = ngfxe_card::Image::open(bytes).map_err(|e| format!("{}: {e}", src.display()))?;
    let card = (image.sectors(), image.digest());
    let folder = at.parent().ok_or("a card copy in no folder")?;
    let replays = folder.parent().ok_or("a replay folder in no folder")?;
    // named before it is written: a start's sweep keeps what a folder names
    name_card(folder, Some(card))?;
    let shared = shared_card(replays, card);
    if !shared.is_file() {
        write_atomic(&shared, bytes)?;
    }
    let _ = std::fs::remove_file(at);
    let _ = std::fs::hard_link(&shared, at);
    if let Some(own) = own {
        let _ = write_atomic(&note_of(own), startdie::card_note_text(stamp, card).as_bytes());
    }
    Ok(card)
}

/// Removes the phone's shared cards that no replay folder names any more ([`startdie::SHARED_CARDS`]), and what a write
/// cut short left there: a start's last step, once its own folder names its card.
pub fn sweep_cards(dir: &PhoneDir) {
    let root = dir.replays();
    let named: Vec<String> = replay_numbers_in(&root)
        .into_iter()
        .filter_map(|n| card_named(&root.join(n.to_string())))
        .map(startdie::shared_card_name)
        .collect();
    for e in std::fs::read_dir(root.join(startdie::SHARED_CARDS))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !named.iter().any(|n| e.file_name() == n.as_str()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Where the flash image of hash `die` is kept for a phone's snapshots ([`startdie::KEPT_IMAGES`]), by the name it is
/// read by ([`read_from`]); `replays`: the phone's replay folders' folder.
#[must_use]
pub fn kept_image(replays: &Path, die: u64) -> PathBuf {
    replays.join(startdie::KEPT_IMAGES).join(startdie::kept_image_name(die))
}

/// The flash image `image`, whose die is `die`, with the media beside it (`MEDIA_BESIDE_IMAGE`), as it is kept.
///
/// # Errors
/// A medium that is there and does not read, in the host's words.
pub fn pack_image(image: &Path, die: &[u8]) -> Result<PackedImage, String> {
    let hash = startdie::die_hash(die);
    let mut files = Vec::new();
    for slot in ngfxe_app_model::store::layout::MEDIA_BESIDE_IMAGE {
        let at = image.with_extension(slot);
        match std::fs::read(&at) {
            Ok(b) => files.push((startdie::kept_file(hash, slot), ngfxe_host::gzip::pack(&b))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", at.display())),
        }
    }
    files.push((startdie::kept_file(hash, "nor"), ngfxe_host::gzip::pack(die)));
    Ok(PackedImage { die: hash, files })
}

/// Keeps `image` for the phone whose replay folders are in `replays` ([`kept_image`]), its die last, so an image that
/// is there is whole: `false` where it was kept already. One that cannot be kept leaves nothing.
///
/// # Errors
/// The write, in a person's words.
pub fn keep_image(replays: &Path, image: &PackedImage) -> Result<bool, String> {
    let at = kept_image(replays, image.die);
    if packed(&at).is_file() {
        return Ok(false);
    }
    for (name, bytes) in &image.files {
        let p = at.with_file_name(name);
        if let Err(e) = files::write_atomic(&p, &files::sibling(&p, ".tmp"), bytes) {
            let _ = std::fs::remove_file(files::sibling(&p, ".tmp"));
            drop_image(replays, image);
            return Err(files::refusal(&e.error).to_owned());
        }
    }
    Ok(true)
}

/// Takes back what [`keep_image`] kept.
pub fn drop_image(replays: &Path, image: &PackedImage) {
    let root = replays.join(startdie::KEPT_IMAGES);
    for (name, _) in &image.files {
        let _ = std::fs::remove_file(root.join(name));
    }
    // gone with its last file
    let _ = std::fs::remove_dir(&root);
}

/// Removes the flash images kept for a phone that no snapshot of it names any more ([`startdie::kept_stays`]; `named`:
/// the dies its snapshots name), and what a write cut short left there.
pub fn sweep_images(dir: &PhoneDir, named: &[u64]) {
    let root = dir.replays().join(startdie::KEPT_IMAGES);
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if !startdie::kept_stays(&e.file_name().to_string_lossy(), named) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    // gone with its last file
    let _ = std::fs::remove_dir(&root);
}

/// Keeps `bytes`, a medium a session starts from, as its replay folder's copy by the name its log gives (`copy`: the
/// folder's `start.nor`, or a medium's beside it): packed beside that name ([`packed`]), so a folder holds about half
/// of a die or less for each session it keeps.
///
/// # Errors
/// The write, in the host's words.
pub fn keep_copy(copy: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic(&packed(copy), &ngfxe_host::gzip::pack(bytes))
}

/// Keeps `die`, the die a session starts from, as its replay folder's copy ([`keep_copy`]; `copy` the folder's
/// `start.nor`) with its hash beside it (`start.hash`, [`startdie::hash_text`]), which [`start_hash`] reads.
///
/// # Errors
/// The copy's write, in the host's words (the hash's is no matter: it is written again at its first need).
pub fn keep_start(copy: &Path, die: &[u8]) -> Result<(), String> {
    keep_copy(copy, die)?;
    let _ = write_atomic(
        &copy.with_file_name(folder::START_HASH),
        startdie::hash_text(startdie::die_hash(die)).as_bytes(),
    );
    Ok(())
}

/// [`keep_start`] for the die read `from` a file: where that is another replay's copy, kept packed already, its packed
/// file is copied as it is, and nothing is packed again.
///
/// # Errors
/// As [`keep_start`].
pub fn keep_start_from(copy: &Path, from: &Path, die: &[u8]) -> Result<(), String> {
    let (gz, hash) = (packed(from), |f: &Path| f.with_file_name(folder::START_HASH));
    if from.is_file() || !gz.is_file() || copy_atomic(&gz, &packed(copy)).is_err() {
        return keep_start(copy, die);
    }
    let _ = write_atomic(&hash(copy), startdie::hash_text(startdie::die_hash(die)).as_bytes());
    Ok(())
}

/// A replay folder's start as a snapshot restores onto it ([`startdie::Start`]): its die's hash ([`start_hash`]) and the
/// memory card copied beside its die, as `start.hash` says it on its second line ([`startdie::start_text`]), else read
/// from the copy (packed or not) and written there; no card where it keeps none. `None` where it keeps no die.
#[must_use]
pub fn start_key(folder: &Path) -> Option<startdie::Start> {
    let die = start_hash(folder)?;
    let at = folder.join(folder::START_HASH);
    if let Some(card) = std::fs::read(&at).ok().and_then(|t| startdie::card_of_text(&t)) {
        return Some(startdie::Start { die, card });
    }
    let copy = folder
        .join(folder::START_DIE)
        .with_extension(ngfxe_desc::media::slot::MMC);
    let card = read_from(&copy)
        .ok()
        .and_then(|b| ngfxe_card::Image::open(&b).ok())
        .map(|c| (c.sectors(), c.digest()));
    let start = startdie::Start { die, card };
    let _ = write_atomic(&at, startdie::start_text(&start).as_bytes());
    Some(start)
}

/// A replay folder's start die's hash ([`startdie::die_hash`]): the one kept beside its copy (`start.hash`), else, in a
/// folder an earlier version wrote, its copy read and hashed, and the hash written beside it; `None` where it keeps no
/// copy.
#[must_use]
pub fn start_hash(folder: &Path) -> Option<u64> {
    let at = folder.join(folder::START_HASH);
    if let Some(h) = std::fs::read(&at).ok().and_then(|b| startdie::hash_of_text(&b)) {
        return Some(h);
    }
    let die = read_from(&folder.join(folder::START_DIE)).ok()?;
    let h = startdie::die_hash(&die);
    let _ = write_atomic(&at, startdie::hash_text(h).as_bytes());
    Some(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startdie::die_hash;
    use ngfxe_app_model::folder::{GZ, REPLAY_LOG, REPLAYS_KEPT, START_DIE, START_HASH};
    use ngfxe_testkit::scratch::TempDir;

    /// A die-like run of 256 KiB for session `n`: erased stretches, code-like noise, and the session's own mark.
    fn die(n: u8) -> Vec<u8> {
        let mut x = 0x9E37_79B9u32 ^ u32::from(n);
        let mut d: Vec<u8> = (0..256 * 1024)
            .map(|i| {
                if (i / 4096) % 3 == 0 {
                    0xFF
                } else {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    (x % 53) as u8
                }
            })
            .collect();
        d[0] = n;
        d
    }

    /// One start of the phone in `dir` from `die`, as the desktop's core makes it: the next replay folder (the oldest
    /// pruned but for those the snapshots' `dies` need, none with a card), its log, and its copy of the die.
    fn start(dir: &PhoneDir, die: &[u8], dies: &[u64]) -> PathBuf {
        let wanted: Vec<startdie::Start> = dies.iter().map(|&die| startdie::Start { die, card: None }).collect();
        let r = next_replay(dir, &wanted);
        std::fs::create_dir_all(&r).unwrap();
        write_atomic(&r.join(REPLAY_LOG), b"NGRL a session's log").unwrap();
        keep_start(&r.join(START_DIE), die).unwrap();
        r
    }

    /// The replay folders by number, in order.
    fn numbers(dir: &PhoneDir) -> Vec<u64> {
        let mut n = replay_numbers_in(&dir.replays());
        n.sort_unstable();
        n
    }

    /// Every file's bytes under `p`.
    fn bytes_under(p: &Path) -> u64 {
        std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| {
                let p = e.path();
                if p.is_dir() {
                    bytes_under(&p)
                } else {
                    e.metadata().map_or(0, |m| m.len())
                }
            })
            .sum()
    }

    /// What one kept session may hold at most: its packed copy, its hash and its log.
    fn one_session(most: u64) -> u64 {
        most + 64
    }

    /// The sessions a folder keeps besides those its snapshots need: three, whatever else changes.
    const KEPT: u64 = 3;

    #[test]
    fn a_folders_replays_stay_within_three_copies_however_many_starts() {
        let t = TempDir::new("replays-bound").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let mut most = 0u64;
        for n in 1..=12u8 {
            let d = die(n);
            most = most.max(ngfxe_host::gzip::pack(&d).len() as u64);
            start(&dir, &d, &[]);
            let (held, bound) = (bytes_under(&dir.replays()), KEPT * one_session(most));
            assert!(
                held <= bound,
                "after {n} starts the replays hold {held} bytes, over {bound}"
            );
        }
        assert_eq!((numbers(&dir), REPLAYS_KEPT as u64), (vec![10, 11, 12], KEPT));
        // each kept packed beside the name its log gives, with its hash
        for n in [10u8, 11, 12] {
            let f = dir.replays().join(n.to_string());
            assert!(!f.join(START_DIE).exists() && f.join(format!("{START_DIE}{GZ}")).is_file());
            assert_eq!(start_hash(&f), Some(die_hash(&die(n))));
            assert_eq!(read_from(&f.join(START_DIE)).unwrap(), die(n));
        }
        assert_eq!(last_replay_start(&dir), Some(dir.replays().join("12").join(START_DIE)));
    }

    /// The library's image kept for a snapshot, with the medium beside it, once whatever is asked: found by its hash
    /// after another took its place, taken back whole, and swept once no snapshot names it, with what a cut write left.
    #[test]
    fn an_image_kept_for_a_snapshot_is_found_until_no_snapshot_names_it() {
        let t = TempDir::new("replays-images").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let image = t.path().join("final.nor");
        write_atomic(&image, &die(1)).unwrap();
        write_atomic(&image.with_extension("nand"), b"the other medium").unwrap();
        let hash = die_hash(&die(1));
        let packed_image = pack_image(&image, &die(1)).unwrap();
        let root = dir.replays().join(startdie::KEPT_IMAGES);
        let here = || {
            let mut v: Vec<String> = std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(keep_image(&dir.replays(), &packed_image), Ok(true));
        assert_eq!(keep_image(&dir.replays(), &packed_image), Ok(false), "kept already");
        let whole = [format!("{hash:016x}.nand{GZ}"), format!("{hash:016x}.nor{GZ}")];
        assert_eq!(here(), whole);
        // another in the library's place: the snapshot's is found, the medium beside it by its name
        write_atomic(&image, &die(2)).unwrap();
        let (at, found) = start_die(&dir.replays(), &image, hash, |_| true).expect("the kept image");
        assert_eq!((at.clone(), found), (kept_image(&dir.replays(), hash), die(1)));
        assert_eq!(read_from(&at.with_extension("nand")).unwrap(), b"the other medium");
        // it is no session's folder
        assert_eq!(numbers(&dir), Vec::<u64>::new());
        write_atomic(&root.join(format!("{hash:016x}.nor{GZ}.tmp")), b"cut").unwrap();
        sweep_images(&dir, &[hash, 7]);
        assert_eq!(here(), whole);
        sweep_images(&dir, &[7]);
        assert!(!root.exists());
        // taken back; and one that cannot be written leaves nothing (a file where its folder goes)
        assert_eq!(keep_image(&dir.replays(), &packed_image), Ok(true));
        drop_image(&dir.replays(), &packed_image);
        assert!(!root.exists());
        write_atomic(&root, b"in the way").unwrap();
        assert!(keep_image(&dir.replays(), &packed_image).is_err());
        assert_eq!(std::fs::read(&root).unwrap(), b"in the way");
        assert_eq!(start_die(&dir.replays(), &image, hash, |_| true), None);
    }

    #[test]
    fn a_snapshot_keeps_the_start_die_it_was_taken_on_until_it_goes() {
        let t = TempDir::new("replays-snapshot").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let image = t.path().join("image.fls");
        write_atomic(&image, &die(0)).unwrap();
        // a snapshot taken in the second session, another in the fifth: each names its session's start die
        let (second, fifth) = (die_hash(&die(2)), die_hash(&die(5)));
        let mut dies: Vec<u64> = Vec::new();
        let mut most = 0u64;
        for n in 1..=9u8 {
            let d = die(n);
            most = most.max(ngfxe_host::gzip::pack(&d).len() as u64);
            start(&dir, &d, &dies);
            match n {
                2 => dies.push(second),
                5 => dies.push(fifth),
                _ => {}
            }
            // three copies, and one for each session a snapshot was taken in
            let (held, bound) = (
                bytes_under(&dir.replays()),
                (KEPT + dies.len() as u64) * one_session(most),
            );
            assert!(
                held <= bound,
                "after {n} starts the replays hold {held} bytes, over {bound}"
            );
        }
        assert_eq!(numbers(&dir), [2, 5, 7, 8, 9]);
        // the snapshot from seven starts back still finds the die it restores onto
        let found = start_die(&dir.replays(), &image, second, |_| true);
        assert_eq!(found, Some((dir.replays().join("2").join(START_DIE), die(2))));
        assert_eq!(
            start_die(&dir.replays(), &image, die_hash(&die(0)), |_| true).map(|(p, _)| p),
            Some(image.clone())
        );
        // its snapshot deleted: its folder goes at the next start, the other's stays
        dies.retain(|&d| d != second);
        start(&dir, &die(10), &dies);
        assert_eq!(numbers(&dir), [5, 8, 9, 10]);
        assert_eq!(start_die(&dir.replays(), &image, second, |_| true), None);
        assert_eq!(
            start_die(&dir.replays(), &image, fifth, |_| true).map(|(_, b)| b),
            Some(die(5))
        );
    }

    /// A memory card of `sectors` whose first sector is `fill`.
    fn card(fill: u8) -> ngfxe_card::Image {
        let mut c = ngfxe_card::Image::blank(ngfxe_card::SECTORS_MIN).unwrap();
        assert!(c.write(0, &[fill; ngfxe_card::SECTOR]));
        c
    }

    /// One start from `die` with `card` in the phone, as the desktop's core makes it: the die's copy; the card's state
    /// known from the note beside the phone's own card where the card is that state (linked, nothing written), else
    /// kept off the start path (here at once); then the sweep of the cards no folder names. Whether it wrote a card.
    fn start_with_card(dir: &PhoneDir, die: &[u8], card: &ngfxe_card::Image, wanted: &[startdie::Start]) -> bool {
        let r = next_replay(dir, wanted);
        std::fs::create_dir_all(&r).unwrap();
        write_atomic(&r.join(REPLAY_LOG), b"NGRL a session's log").unwrap();
        let copy = r.join(START_DIE);
        keep_start(&copy, die).unwrap();
        // the phone's own card as it is at this start: written again only where the person changed it
        let own = dir.card();
        let file = card.to_file();
        if std::fs::read(&own).ok().as_deref() != Some(file.as_slice()) {
            std::fs::create_dir_all(own.parent().unwrap()).unwrap();
            write_atomic(&own, &file).unwrap();
        }
        let bytes = std::fs::read(&own).unwrap();
        let at = copy.with_extension(ngfxe_desc::media::slot::MMC);
        let known = own_card_noted(&own, &bytes).is_some_and(|c| link_card(&at, c));
        if !known {
            let stamp = startdie::card_stamp(&bytes).unwrap();
            keep_card(&at, &own, stamp, Some(&own)).unwrap();
        }
        sweep_cards(dir);
        !known
    }

    /// The phone's shared cards' names, in order.
    fn shared_cards(dir: &PhoneDir) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir.replays().join(startdie::SHARED_CARDS))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// The card a replay folder's start had, as its copy reads.
    fn card_in(dir: &PhoneDir, n: u64) -> (u32, u64) {
        let at = dir
            .replays()
            .join(n.to_string())
            .join(START_DIE)
            .with_extension(ngfxe_desc::media::slot::MMC);
        let c = ngfxe_card::Image::open(&read_from(&at).unwrap()).unwrap();
        (c.sectors(), c.digest())
    }

    #[test]
    fn an_unchanged_card_writes_nothing() {
        let t = TempDir::new("replays-card-same").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let a = card(0xA5);
        assert!(
            start_with_card(&dir, &die(1), &a, &[]),
            "the first start keeps its card"
        );
        let shared = dir
            .replays()
            .join(startdie::SHARED_CARDS)
            .join(startdie::shared_card_name((a.sectors(), a.digest())));
        let written = std::fs::metadata(&shared).unwrap().modified().unwrap();
        for n in 2..=4u8 {
            assert!(!start_with_card(&dir, &die(n), &a, &[]), "start {n} writes no card");
        }
        assert_eq!(shared_cards(&dir).len(), 1);
        assert_eq!(std::fs::metadata(&shared).unwrap().modified().unwrap(), written);
        for n in [2, 3, 4] {
            assert_eq!(card_in(&dir, n), (a.sectors(), a.digest()));
            assert_eq!(
                start_key(&dir.replays().join(n.to_string())).map(|s| s.card),
                Some(Some((a.sectors(), a.digest())))
            );
        }
    }

    #[test]
    fn a_changed_card_writes_one_shared_copy() {
        let t = TempDir::new("replays-card-changed").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let (a, b) = (card(0xA5), card(0x5A));
        assert!(start_with_card(&dir, &die(1), &a, &[]));
        assert!(start_with_card(&dir, &die(2), &b, &[]), "a new card is kept once");
        assert!(!start_with_card(&dir, &die(3), &b, &[]), "and then is known");
        let names: Vec<String> = [&a, &b]
            .iter()
            .map(|c| startdie::shared_card_name((c.sectors(), c.digest())))
            .collect();
        let mut want = names.clone();
        want.sort();
        assert_eq!(shared_cards(&dir), want);
        assert_eq!(
            (card_in(&dir, 1), card_in(&dir, 2)),
            ((a.sectors(), a.digest()), (b.sectors(), b.digest()))
        );
        // the note beside the phone's own card says the card it holds now
        assert_eq!(
            own_card_noted(&dir.card(), &std::fs::read(dir.card()).unwrap()),
            Some((b.sectors(), b.digest()))
        );
    }

    /// The phone writes to its card before the start's copy of it is made: the copy is the card as the start laid it.
    #[test]
    fn a_card_written_to_since_the_start_is_kept_as_it_was() {
        let t = TempDir::new("replays-card-written").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let own = dir.card();
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        let (then, mut now) = (card(0xA5), card(0xA5));
        let (mut written, file) = ngfxe_card::Written::whole(&then);
        write_atomic(&own, &file).unwrap();
        let stamp = startdie::card_stamp(&file).unwrap();
        let copy = next_replay(&dir, &[]).join(START_DIE);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        keep_start(&copy, &die(1)).unwrap();
        // two writes of the phone's, each added to the file's end
        for (n, fill) in [(8, 1u8), (9, 2)] {
            assert!(now.write(n, &[fill; ngfxe_card::SECTOR]));
            let mut file = std::fs::read(&own).unwrap();
            let add = written.add(&now).unwrap();
            assert_eq!(add.at, file.len() as u64);
            file.extend_from_slice(&add.bytes);
            write_atomic(&own, &file).unwrap();
        }
        let laid = (then.sectors(), then.digest());
        let at = copy.with_extension(ngfxe_desc::media::slot::MMC);
        assert_eq!(keep_card(&at, &own, stamp, Some(&own)), Ok(laid));
        assert_eq!(card_in(&dir, 1), laid);
        // the phone's own card is as it wrote it, and the next start knows it for another one
        let bytes = std::fs::read(&own).unwrap();
        assert_eq!(ngfxe_card::Image::open(&bytes).unwrap().digest(), now.digest());
        assert_eq!(own_card_noted(&own, &bytes), None);
        // written whole since: nothing of the start is in it, and nothing is kept
        write_atomic(&own, &now.to_file()).unwrap();
        assert!(keep_card(&at, &own, stamp, Some(&own)).is_err());
    }

    #[test]
    fn pruning_removes_a_card_nothing_names() {
        let t = TempDir::new("replays-card-pruned").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let (a, b) = (card(0xA5), card(0x5A));
        start_with_card(&dir, &die(1), &a, &[]);
        for n in 2..=4u8 {
            start_with_card(&dir, &die(n), &b, &[]);
        }
        // the folder of the start with card A is gone, and its card with it
        assert_eq!(numbers(&dir), [2, 3, 4]);
        assert_eq!(
            shared_cards(&dir),
            [startdie::shared_card_name((b.sectors(), b.digest()))]
        );
    }

    #[test]
    fn a_snapshot_keeps_the_start_with_its_own_card() {
        let t = TempDir::new("replays-card").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let image = t.path().join("image.fls");
        write_atomic(&image, &die(0)).unwrap();
        // two starts from one die, with two cards; a snapshot taken in the older of them
        let (a, b) = (card(0xA5), card(0x5A));
        start_with_card(&dir, &die(1), &a, &[]);
        start_with_card(&dir, &die(1), &b, &[]);
        let snapped = startdie::Start {
            die: die_hash(&die(1)),
            card: Some((a.sectors(), a.digest())),
        };
        // three more starts, from other dies: the older of the two stays for its snapshot, the newer goes
        for n in 3..=5u8 {
            start_with_card(&dir, &die(n), &b, &[snapped]);
        }
        assert_eq!(numbers(&dir), [1, 3, 4, 5]);
        // each card kept once, shared by the starts that had it
        assert_eq!(shared_cards(&dir).len(), 2);
        let one = dir.replays().join("1");
        assert_eq!(start_key(&one), Some(snapped));
        assert!(std::fs::read_to_string(one.join(START_HASH)).unwrap().contains("mmc "));
        // the snapshot finds that start: its die, with its own card beside it
        let fits = |c: &Path| {
            let copy = c.with_extension(ngfxe_desc::media::slot::MMC);
            read_from(&copy)
                .ok()
                .and_then(|b| ngfxe_card::Image::open(&b).ok())
                .is_some_and(|c| (c.sectors(), c.digest()) == (a.sectors(), a.digest()))
        };
        let found = start_die(&dir.replays(), &image, snapped.die, fits).map(|(p, b)| (p, b == die(1)));
        assert_eq!(found, Some((one.join(START_DIE), true)));
        // by its die alone the newer card's would have stayed instead
        let die_keys = [(1, snapped.die), (2, snapped.die), (3, 3), (4, 4)];
        assert_eq!(needed(&[1, 2, 3, 4], &die_keys, &[snapped.die]), [2]);
    }

    #[test]
    fn an_earlier_versions_folders_read_and_prune_alongside_packed_ones() {
        let t = TempDir::new("replays-earlier").unwrap();
        let dir = PhoneDir::new(t.path().join("phone"));
        let image = t.path().join("image.fls");
        write_atomic(&image, &die(0)).unwrap();
        // as 0.4 left them: eight sessions, each copy as it is, no hash
        for n in 1..=8u8 {
            let f = dir.replays().join(n.to_string());
            std::fs::create_dir_all(&f).unwrap();
            write_atomic(&f.join(REPLAY_LOG), b"NGRL").unwrap();
            write_atomic(&f.join(START_DIE), &die(n)).unwrap();
        }
        // a snapshot taken in the first of them
        let first = die_hash(&die(1));
        start(&dir, &die(9), &[first]);
        // the newest two of them and the new one stay, and the first for its snapshot, its hash written at its need
        assert_eq!(numbers(&dir), [1, 7, 8, 9]);
        let one = dir.replays().join("1");
        // with what it says of its card: none here
        let none = startdie::Start { die: first, card: None };
        assert_eq!(
            std::fs::read(one.join(START_HASH)).unwrap(),
            startdie::start_text(&none).into_bytes()
        );
        // the earlier copies read as they are, the new one from its packed copy; the plain name first where both are
        for n in [1u8, 7, 8, 9] {
            assert_eq!(
                read_from(&dir.replays().join(n.to_string()).join(START_DIE)).unwrap(),
                die(n)
            );
        }
        assert!(!packed(&dir.replays().join("7").join(START_DIE)).exists());
        assert_eq!(
            start_die(&dir.replays(), &image, first, |_| true).map(|(_, b)| b),
            Some(die(1))
        );
        let both = dir.replays().join("9").join(START_DIE);
        write_atomic(&both, b"plain").unwrap();
        assert_eq!(read_from(&both).unwrap(), b"plain");
        std::fs::remove_file(&both).unwrap();
        // pruned alongside: the snapshot gone, the next start keeps the newest three whatever they hold
        start(&dir, &die(10), &[]);
        start(&dir, &die(11), &[]);
        assert_eq!(numbers(&dir), [9, 10, 11]);
        assert_eq!(last_replay_start(&dir), Some(dir.replays().join("11").join(START_DIE)));
        // a packed copy that does not inflate does not read
        write_atomic(&packed(&dir.replays().join("11").join(START_DIE)), b"not packed").unwrap();
        assert!(read_from(&dir.replays().join("11").join(START_DIE)).is_err());
    }

    /// A session that starts from another replay's copy keeps that copy as it is packed; from any other file its own.
    #[test]
    fn a_start_kept_packed_already_is_not_packed_again() {
        let scratch = TempDir::new("keep-start-from").unwrap();
        let dir = PhoneDir::new(scratch.path().join("phone"));
        let first = start(&dir, &die(1), &[]);
        // a packed copy of other bytes, to tell a copy from a new one
        let gz = packed(&first.join(START_DIE));
        let mut marked = std::fs::read(&gz).unwrap();
        marked.push(0);
        write_atomic(&gz, &marked).unwrap();
        let second = dir.replays().join("2").join(START_DIE);
        keep_start_from(&second, &first.join(START_DIE), &die(1)).unwrap();
        assert_eq!(std::fs::read(packed(&second)).unwrap(), marked);
        assert_eq!(start_hash(&dir.replays().join("2")), Some(die_hash(&die(1))));
        // the phone's own kept die, and a copy an earlier version kept as it was
        let own = scratch.path().join("own.nor");
        for (n, from) in [("3", own), ("4", first.join(START_DIE))] {
            write_atomic(&from, &die(1)).unwrap();
            let copy = dir.replays().join(n).join(START_DIE);
            keep_start_from(&copy, &from, &die(1)).unwrap();
            assert_ne!(std::fs::read(packed(&copy)).unwrap(), marked);
            assert_eq!(read_from(&copy).unwrap(), die(1));
        }
    }
}
