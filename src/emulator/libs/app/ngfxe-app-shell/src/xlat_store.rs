// SPDX-License-Identifier: MPL-2.0

//! The translators' stores a host keeps, one for each phone (`ngfxe_emu_session`'s `Session::xlat_store`): the blocks
//! a phone's translators made, written as its sessions go quiet and as they end, and taken by its next session
//! (`SessionInputs::xlat_store`), which compiles each as its code is met instead of making it again. A store holds no
//! firmware byte and is no state: every block is checked by content at its first entry, and a store another build
//! wrote, one of other firmware or a damaged one is refused whole, the session starting cold.
//!
//! **For now no session writes a store or takes one** ([`WRITTEN`], [`TAKEN`]): taken, a store bought a phone no time.
//! What follows is the stores' layout and rules as they stand for when it does; meanwhile a store an earlier build
//! wrote is a leftover ([`leftovers`]), counted where it lies and removed with the leftovers.
//!
//! | Path | What |
//! |---|---|
//! | `xlat/<phone>+<version>+<time>.store` | the store of the phone folder `phones/<phone>`, written by a build of the version of ngfxe whose tag is `<version>` ([`tag`]), at `<time>` (seconds since 1970) |
//!
//! **Builds and versions**: a store's key names the build that wrote it (its version and the SHA-256 of the file its
//! code lies in), and its name the version alone. A browser's page runs one of several modules of a version (the
//! machine module, LLE mode's, a family's), each its own build: a store one of them wrote is refused by another (the
//! session starts cold) and replaced as that session writes its own, never a leftover of another version.
//!
//! Both hosts keep it under their root (the browser's storage, the desktop's data folder), counted with the DSP
//! translator's profiles as the start-up cache (*Storage…*'s row), and never in a phone's folder: an exported or
//! duplicated phone takes none along, since another build could not use it.
//!
//! **The cap** ([`CAP`]): a host keeps at most 512 MB of stores (in powers of 1000, as *Storage…* shows sizes). As a
//! phone opens, the stores beyond it go, another version's first, then the oldest; the opening phone's own stay
//! ([`over_cap`]). A phone's store after its boot is about 10 to 40 MB (the most for a phone with two DSPs), so the cap
//! holds the stores of the dozen or more phones a person uses, and a browser's quota or a disk barely notices it.
//!
//! **A phone deleted** takes its stores with it, every version's ([`of_phone`]). **Leftovers** ([`leftovers`]):
//! *Remove leftovers* removes the stores of another version and those of a phone folder that is gone some other way or
//! is itself a leftover. **Cleared** (the row's *Clear*): every store and every DSP program's profile goes; a phone
//! running writes its own again.

use ngfxe_app_model::store::layout::PHONES;

use crate::storage_use::Listing;

/// Whether a phone's next session takes its store. Not for now: taken whole at the start, a store made a phone's first
/// seconds slower in every scene measured (natively its first guest second 20 to 40 % slower, the MCU's code run
/// translated from the start in short pieces; in a browser about a second, each block lowered on the machine's
/// worker). Taken a block at a time as its code turned hot instead, it bought nothing over no store: the whole run
/// the same within the measure's spread, the first guest second still slower (about a fifth, natively and in a
/// browser, over 18 and 8 scenes).
pub const TAKEN: bool = false;

/// Whether a phone's sessions write their store. Not for now, as none is taken ([`TAKEN`]): a session keeps no records
/// and writes no store, and one an earlier build wrote is a leftover ([`leftovers`]).
pub const WRITTEN: bool = false;

/// The stores' folder under a host's root.
pub const DIR: &str = "xlat";

/// A store's file name's end.
pub const EXT: &str = ".store";

/// The bytes of stores a host keeps at most ([`over_cap`]): 512 MB.
pub const CAP: u64 = 512_000_000;

/// The tag in the names of the stores the build `build` writes (its identity, `ngfxe <version>+<SHA-256 of its own
/// program>`): the first 16 hex digits of the SHA-256 of its version's part (before the `+`; the whole identity where
/// it has none), the same for every build of the version (module head).
#[must_use]
pub fn tag(build: &str) -> String {
    let version = build.split_once('+').map_or(build, |(v, _)| v);
    let mut t = ngfxe_digest::sha256_hex(version.as_bytes()).to_string();
    t.truncate(16);
    t
}

/// The name of the store of the phone folder `phones/<phone>` that the build `build` writes at `unix` (seconds since
/// 1970), in [`DIR`]: its version's [`tag`].
#[must_use]
pub fn name_of(phone: &str, build: &str, unix: i64) -> String {
    format!("{phone}+{}+{unix}{EXT}", tag(build))
}

/// A store a host holds: its path from the root, the phone folder's name, its build's tag, when it was written and its
/// size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// Its path from the root (`xlat/…`).
    pub path: String,
    /// The phone folder's name (`phones/<phone>`).
    pub phone: String,
    /// Its version's tag ([`tag`]).
    pub tag: String,
    /// When it was written, seconds since 1970.
    pub unix: i64,
    /// Its size, bytes.
    pub bytes: u64,
}

/// The store at `path` from the root (`xlat/<phone>+<tag>+<time>.store`) of size `bytes`; `None` for another file.
#[must_use]
pub fn kept_of(path: &str, bytes: u64) -> Option<Kept> {
    let name = path.strip_prefix(DIR)?.strip_prefix('/')?;
    let stem = name.strip_suffix(EXT)?;
    let (rest, unix) = stem.rsplit_once('+')?;
    let (phone, tag) = rest.rsplit_once('+')?;
    if phone.is_empty() || phone.contains('/') || tag.len() != 16 || !tag.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Kept {
        path: path.to_owned(),
        phone: phone.to_owned(),
        tag: tag.to_owned(),
        unix: unix.parse().ok()?,
        bytes,
    })
}

/// The stores among a listing's files ([`kept_of`]), oldest first.
#[must_use]
pub fn stores(l: &Listing) -> Vec<Kept> {
    let mut v: Vec<Kept> = l.files.iter().filter_map(|(p, n)| kept_of(p, n.unwrap_or(0))).collect();
    v.sort_by(|a, b| a.unix.cmp(&b.unix).then_with(|| a.path.cmp(&b.path)));
    v
}

/// The store a session of the phone folder `phones/<phone>` takes among `stores`: the newest a build of `build`'s
/// version wrote for it (another build's of the version is refused as it is taken).
#[must_use]
pub fn newest<'a>(stores: &'a [Kept], phone: &str, build: &str) -> Option<&'a Kept> {
    let t = tag(build);
    stores
        .iter()
        .filter(|k| k.phone == phone && k.tag == t)
        .max_by_key(|k| k.unix)
}

/// The phone folder `phones/<phone>`'s stores of `build`'s version, by path: removed once its session writes a newer
/// one.
#[must_use]
pub fn own(stores: &[Kept], phone: &str, build: &str) -> Vec<String> {
    let t = tag(build);
    stores
        .iter()
        .filter(|k| k.phone == phone && k.tag == t)
        .map(|k| k.path.clone())
        .collect()
}

/// Whether the file `name` in [`DIR`] is a store of the phone folder `phones/<phone>`, whichever version wrote it: what
/// goes with the phone when it is deleted.
#[must_use]
pub fn of_phone(name: &str, phone: &str) -> bool {
    kept_of(&format!("{DIR}/{name}"), 0).is_some_and(|k| k.phone == phone)
}

/// The stores to remove, by path, so those left add up to `cap` bytes at most: another version's first, then the
/// oldest; the stores of the phone folder `phones/<keep>` (the phone opening) stay.
#[must_use]
pub fn over_cap(stores: &[Kept], build: &str, cap: u64, keep: &str) -> Vec<String> {
    let mut total: u64 = stores.iter().map(|k| k.bytes).sum();
    let t = tag(build);
    let mut order: Vec<&Kept> = stores.iter().filter(|k| k.phone != keep).collect();
    // another version's before this version's; within each, the oldest first (`stores` is oldest first)
    order.sort_by_key(|k| k.tag == t);
    let mut out = Vec::new();
    for k in order {
        if total <= cap {
            break;
        }
        total = total.saturating_sub(k.bytes);
        out.push(k.path.clone());
    }
    out
}

/// The stores among `l` that no phone reads, by path: every one while stores are not written ([`WRITTEN`]: an earlier
/// build's, which no session takes); else another version's (where `build`, the running build's identity, is known),
/// and a phone folder's that is not in `l` or is one of `gone` (the folders the leftovers remove whole).
#[must_use]
pub fn leftovers(l: &Listing, build: Option<&str>, gone: &[String]) -> Vec<String> {
    leftovers_where(WRITTEN, l, build, gone)
}

/// [`leftovers`] where stores are written (`written`) or not.
fn leftovers_where(written: bool, l: &Listing, build: Option<&str>, gone: &[String]) -> Vec<String> {
    let t = build.map(tag);
    stores(l)
        .into_iter()
        .filter(|k| {
            let dir = format!("{PHONES}/{}", k.phone);
            !written || t.as_ref().is_some_and(|t| *t != k.tag) || !l.folders.contains(&dir) || gone.contains(&dir)
        })
        .map(|k| k.path)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(files: &[(&str, u64)], folders: &[&str]) -> Listing {
        Listing {
            files: files.iter().map(|(p, n)| ((*p).to_owned(), Some(*n))).collect(),
            folders: folders.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    /// Every build of a version names its stores alike, another version otherwise: a page's modules (each a build of
    /// its own) share their stores' names, never leftovers of one another.
    #[test]
    fn a_versions_builds_share_their_stores_names() {
        let a = "ngfxe 0.4.2+aaaa";
        let b = "ngfxe 0.4.2+bbbb";
        assert_eq!(tag(a), tag(b));
        assert_eq!(tag(a), tag("ngfxe 0.4.2"));
        assert_ne!(tag(a), tag("ngfxe 0.4.3+aaaa"));
        let mine = format!("{DIR}/{}", name_of("p", a, 1));
        let sibling = format!("{DIR}/{}", name_of("p", b, 2));
        let older = format!("{DIR}/{}", name_of("p", "ngfxe 0.4.1+aaaa", 3));
        let l = listing(&[(&mine, 1), (&sibling, 1), (&older, 1)], &["phones/p"]);
        assert_eq!(leftovers_where(true, &l, Some(a), &[]), [older]);
        let s = stores(&l);
        assert_eq!(newest(&s, "p", a).map(|k| k.path.as_str()), Some(sibling.as_str()));
        assert_eq!(own(&s, "p", a), [mine, sibling]);
    }

    /// A store's name reads back as its phone, build and time; other files are none.
    #[test]
    fn a_stores_name_reads_back() {
        let n = name_of("ab12-v0100-1a2b3c4d", "ngfxe 0.4.2+ab", 1_765_000_000);
        let k = kept_of(&format!("{DIR}/{n}"), 7).expect("a store");
        assert_eq!(k.phone, "ab12-v0100-1a2b3c4d");
        assert_eq!(k.tag, tag("ngfxe 0.4.2+ab"));
        assert_eq!(k.unix, 1_765_000_000);
        assert_eq!(k.bytes, 7);
        // a phone named with a plus keeps it: the last two fields are the build and the time
        let n = name_of("a+b", "x", 5);
        assert_eq!(
            kept_of(&format!("{DIR}/{n}"), 0).map(|k| k.phone),
            Some("a+b".to_owned())
        );
        for p in [
            "xlat/a+b.store",
            "xlat/a+0123456789abcdef+x.store",
            "xlat/a+0123+5.store",
            "dsp-xlat/a.xlp",
        ] {
            assert_eq!(kept_of(p, 0), None, "{p}");
        }
    }

    /// The newest store of a phone and build is taken; the phone's own of that build go once a new one is written.
    #[test]
    fn a_phone_takes_its_newest_store_of_its_build() {
        let a = format!("{DIR}/{}", name_of("p", "A", 10));
        let b = format!("{DIR}/{}", name_of("p", "A", 20));
        let c = format!("{DIR}/{}", name_of("p", "B", 30));
        let d = format!("{DIR}/{}", name_of("q", "A", 40));
        let l = listing(&[(&a, 1), (&b, 1), (&c, 1), (&d, 1)], &["phones/p", "phones/q"]);
        let s = stores(&l);
        assert_eq!(newest(&s, "p", "A").map(|k| k.path.as_str()), Some(b.as_str()));
        assert_eq!(newest(&s, "p", "C"), None);
        assert_eq!(own(&s, "p", "A"), [a, b]);
    }

    /// A phone's stores, every build's, are its own: another phone's, one whose name holds it, and other files are not.
    #[test]
    fn a_phones_stores_are_its_own_whatever_the_build() {
        assert!(of_phone(&name_of("p", "A", 1), "p"));
        assert!(of_phone(&name_of("p", "B", 2), "p"));
        assert!(!of_phone(&name_of("q", "A", 3), "p"));
        assert!(!of_phone(&name_of("p+q", "A", 4), "p"));
        assert!(!of_phone(&name_of("p", "A", 5), "p+q"));
        assert!(!of_phone("p.store", "p"));
        assert!(!of_phone("p+0123456789abcdef+x.store", "p"));
    }

    /// Over the cap, another version's stores go first, then the oldest; the opening phone's stay.
    #[test]
    fn over_the_cap_another_builds_go_first_then_the_oldest() {
        let old = format!("{DIR}/{}", name_of("p", "A", 10));
        let other = format!("{DIR}/{}", name_of("q", "B", 50));
        let newer = format!("{DIR}/{}", name_of("r", "A", 20));
        let mine = format!("{DIR}/{}", name_of("s", "A", 5));
        let l = listing(&[(&old, 40), (&other, 40), (&newer, 40), (&mine, 40)], &[]);
        let s = stores(&l);
        assert_eq!(over_cap(&s, "A", 160, "s"), Vec::<String>::new());
        assert_eq!(over_cap(&s, "A", 120, "s"), vec![other.clone()]);
        assert_eq!(over_cap(&s, "A", 80, "s"), [other.clone(), old.clone()]);
        assert_eq!(over_cap(&s, "A", 0, "s"), [other, old, newer]);
    }

    /// Where stores are written, another version's stores and a gone phone's are leftovers; the running version's of a
    /// phone that is there are not.
    #[test]
    fn another_builds_and_a_gone_phones_stores_are_leftovers() {
        let mine = format!("{DIR}/{}", name_of("p", "A", 1));
        let other = format!("{DIR}/{}", name_of("p", "B", 2));
        let gone = format!("{DIR}/{}", name_of("q", "A", 3));
        let left = format!("{DIR}/{}", name_of("r", "A", 4));
        let l = listing(
            &[(&mine, 1), (&other, 1), (&gone, 1), (&left, 1)],
            &["phones/p", "phones/r"],
        );
        assert_eq!(
            leftovers_where(true, &l, Some("A"), &["phones/r".to_owned()]),
            [other.clone(), gone.clone(), left]
        );
        // the build not known: only the gone phones'
        assert_eq!(leftovers_where(true, &l, None, &[]), [gone]);
    }

    /// While stores are not written, every store is a leftover, the running version's of a phone that is there too: no
    /// session takes one, so none is kept from the leftovers.
    #[test]
    fn while_stores_are_not_written_every_store_is_a_leftover() {
        let mine = format!("{DIR}/{}", name_of("p", "A", 1));
        let other = format!("{DIR}/{}", name_of("p", "B", 2));
        let gone = format!("{DIR}/{}", name_of("q", "A", 3));
        let l = listing(&[(&mine, 1), (&other, 1), (&gone, 1)], &["phones/p"]);
        let every = [mine, other, gone];
        assert_eq!(leftovers_where(false, &l, Some("A"), &[]), every);
        assert_eq!(leftovers_where(false, &l, None, &[]), every);
        assert_eq!(
            leftovers(&l, Some("A"), &[]),
            leftovers_where(WRITTEN, &l, Some("A"), &[])
        );
    }
}
