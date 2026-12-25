// SPDX-License-Identifier: MPL-2.0

//! The kb's digest: SHA-256 over a canonical serialisation of every fact table, so a changed row moves the digest and
//! nothing else does. It is the tables' identity: a tripwire in review (a test pins it) and a line of the engine's
//! status. Nothing caches by it.
//!
//! The serialisation: the tag `ngfxe.kb/1`, then each table in a fixed order (its name, its row count, its rows in
//! table order) and each row's fields in declaration order: a string or byte string is its length (`u64`,
//! little-endian) and its bytes; an integer is little-endian at its own width; an `Option` is a byte `0`, or `1` and
//! the value; a list is its length and its items; an enum value is its name (an image platform's id; the other enums'
//! names as the functions below spell them; a generation, a family and a scope by the catalog's slugs). No `usize` and
//! no host byte order enter it, so every target computes the same digest. The tables, in order: the designator grammars
//! (each its name, digit and suffix limits and prefixes: the general one, then DCT-3's), the products, the container
//! types, the wide tokens (each with its LEN field), C2, C3, E7 and E8 (each value with its corpus), the cipher
//! profiles, BB5's device types and ASICs, the NFP key's fingerprint and length, the library census's shards (each by
//! its own digest, below), then the language packs' names. The model-name vocabulary is not a fact source and is not in
//! it.
//!
//! The census's tables enter as one table of their pinned digests ([`census::TABLES_SHA256`]): one row per shard,
//! its library's slug and digest, in the kb's shard order. [`census_tables`] computes a shard's digest: the tag
//! `ngfxe.kb.census/1`, then the records' counts and digests, the block tables, the DSP programs, the silicon sets, the
//! builds, the images and the product rows, by the rules above (the library is not in it). `tests/census.rs` holds each
//! pin to it, so a changed row still moves the kb's digest. The pins are constants so a program that asks only for the
//! kb's digest (a browser module that reports it) does not carry some 150 KB of census rows.
//!
//! Computed at run time, not in a `const fn`: hashing 48 KB in const evaluation took ten seconds of every build and
//! trips the deny-by-default `long_running_const_eval` lint; at run time it takes microseconds, once per session.
//! `tests/tables.rs` pins the value.

use ngfxe_digest::Sha256;
use ngfxe_fw_core::ImagePlatform;
use ngfxe_fw_core::vocab::Endian;

use crate::bb5::{ASICS, DEVICE_TYPES};
use crate::census;
use crate::ciphers::{CIPHER_PROFILES, KeySource, Oracle, ProfileStatus, RegionRole};
use crate::designator::GRAMMARS;
use crate::languages::{PACK_LANGUAGES, S30_PACK_LANGUAGES, SYMBIAN_LANGUAGES};
use crate::nfp::{KEY_LEN, KEY_SHA256};
use crate::products::{OutOfScope, PRODUCTS, Scope};
use crate::tokens::{C2, C3, CONTAINERS, E7, E8, Payload, WIDE_TOKENS};

/// The serialisation's first bytes; a change of the rules above changes it.
const TAG: &str = "ngfxe.kb/1";

/// A writer of the serialisation into the hash.
struct Canon(Sha256);

impl Canon {
    fn raw(&mut self, b: &[u8]) {
        self.0.update(b);
    }

    fn len(&mut self, n: usize) {
        self.raw(&u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes());
    }

    fn bytes(&mut self, b: &[u8]) {
        self.len(b.len());
        self.raw(b);
    }

    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }

    fn u8(&mut self, v: u8) {
        self.raw(&[v]);
    }

    fn u16(&mut self, v: u16) {
        self.raw(&v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.raw(&v.to_le_bytes());
    }

    fn opt<T>(&mut self, v: Option<T>, f: impl FnOnce(&mut Canon, T)) {
        match v {
            None => self.u8(0),
            Some(x) => {
                self.u8(1);
                f(self, x);
            }
        }
    }

    fn list<T>(&mut self, items: &[T], mut f: impl FnMut(&mut Canon, &T)) {
        self.len(items.len());
        for i in items {
            f(self, i);
        }
    }

    fn table<T>(&mut self, name: &str, rows: &[T], f: impl FnMut(&mut Canon, &T)) {
        self.str(name);
        self.list(rows, f);
    }

    fn platform(&mut self, p: Option<ImagePlatform>) {
        self.opt(p, |c, p| c.str(p.id()));
    }

    fn key_source(&mut self, k: &KeySource) {
        match k {
            KeySource::Anchor { off, redundancy } => {
                self.str("anchor");
                self.u32(*off);
                self.u8(*redundancy);
            }
            KeySource::Statistical => self.str("statistical"),
            KeySource::WindowSum => self.str("window-sum"),
            KeySource::User => self.str("user"),
        }
    }

    fn strs(&mut self, v: &[&str]) {
        self.list(v, |c, s| c.str(s));
    }
}

fn payload(p: Payload) -> &'static str {
    match p {
        Payload::Records => "records",
        Payload::DataBin => "data-bin",
        Payload::None => "none",
    }
}

fn role(r: RegionRole) -> &'static str {
    match r {
        RegionRole::Mcu => "mcu",
        RegionRole::IsaWindow => "isa-window",
        RegionRole::Loader => "loader",
    }
}

fn endian(e: Endian) -> &'static str {
    match e {
        Endian::Big => "big",
        Endian::Little => "little",
    }
}

fn status(s: ProfileStatus) -> &'static str {
    match s {
        ProfileStatus::Verified => "verified",
    }
}

fn oracle(c: &mut Canon, o: Oracle) {
    let name = match o {
        Oracle::Anchor4 => "anchor4",
        Oracle::EndPointer => "end-pointer",
        Oracle::McuChecksum => "mcu-checksum",
        Oracle::BannerGrammar => "banner-grammar",
        Oracle::NetmonTable => "netmon-table",
        Oracle::RoundTrip => "round-trip",
        Oracle::WindowSum => "window-sum",
        Oracle::EntryArm => "entry-arm",
        Oracle::RomDigest => "rom-digest",
    };
    c.str(name);
}

/// A product's scope: `in`, or `out` and the catalog's reason (`out:cdma`).
fn scope(s: Scope) -> &'static str {
    match s {
        Scope::In => "in",
        Scope::Out(OutOfScope::Cdma) => "out:cdma",
        Scope::Out(OutOfScope::Tdma) => "out:tdma",
        Scope::Out(OutOfScope::Terminal) => "out:terminal",
        Scope::Out(OutOfScope::Car) => "out:car",
        Scope::Out(OutOfScope::Juno) => "out:juno",
    }
}

/// The digest ([`crate::digest`]).
pub(crate) fn digest() -> [u8; 32] {
    let mut c = Canon(Sha256::new());
    c.str(TAG);
    c.table("designator_grammars", GRAMMARS, |c, g| {
        c.str(g.name);
        c.len(g.max_digits);
        c.len(g.max_suffix);
        c.list(g.prefixes, |c, p| {
            c.str(p.id);
            c.str(p.src);
        });
    });
    c.table("products", PRODUCTS, |c, p| {
        c.str(p.designator);
        c.strs(p.aliases);
        c.strs(p.names);
        c.str(p.generation.slug());
        c.opt(p.family, |c, f| c.str(f.slug()));
        c.str(p.platform.id());
        c.strs(p.main_asic);
        c.str(scope(p.scope));
        c.str(p.src);
    });
    c.table("containers", CONTAINERS, |c, t| {
        c.u8(t.code);
        c.str(t.what);
        c.str(payload(t.payload));
        c.str(t.src);
    });
    c.table("wide_tokens", WIDE_TOKENS, |c, w| {
        c.u8(w.id);
        c.bytes(w.containers);
        c.str(w.len.name());
        c.str(w.src);
    });
    for (name, list) in [("c2", C2), ("c3", C3), ("e7", E7), ("e8", E8)] {
        c.table(name, list, |c, t| {
            c.str(t.value);
            c.platform(t.platform);
            c.str(t.corpus.name());
            c.u32(t.count);
            c.str(t.products);
            c.str(t.src);
        });
    }
    c.table("cipher_profiles", CIPHER_PROFILES, |c, r| {
        let p = &r.profile;
        c.str(p.id.0);
        c.strs(p.c2);
        c.strs(p.c3);
        c.list(p.roles, |c, r| c.str(role(*r)));
        c.str(endian(p.halfword));
        c.u32(p.flash_base);
        c.u32(p.crypt_start);
        c.list(p.key_sources, Canon::key_source);
        c.list(p.oracles, |c, o| oracle(c, *o));
        c.str(status(p.status));
        c.opt(r.anchor_value, Canon::u16);
        c.str(r.src);
    });
    for (name, list) in [("bb5_device_types", DEVICE_TYPES), ("bb5_asics", ASICS)] {
        c.table(name, list, |c, d| {
            c.u8(d.code);
            c.str(d.name);
            c.str(d.src);
        });
    }
    // The NFP key's fingerprint (which key opens the packages whose manifests yield facts); the DCT-3 designator
    // prefixes, which the Freeman title's and the WinZip folder's facts normalise by, are the second grammar above
    c.str("nfp_key");
    c.bytes(&KEY_SHA256);
    c.len(KEY_LEN);
    // the library census's generated tables, by library: a shard by its own digest
    c.table("census_shards", census::TABLES_SHA256, |c, (library, digest)| {
        c.str(library.slug());
        c.bytes(digest);
    });
    // The language packs' names for their languages, which `identify` and a package's variants name them by
    c.table("pack_languages", PACK_LANGUAGES, |c, l| {
        c.str(l.name);
        c.u32(l.id);
        c.str(l.tag);
        c.str(l.english);
        c.str(l.own);
        c.str(l.src);
    });
    // the Series 30 packs' own numbers
    c.table("s30_pack_languages", S30_PACK_LANGUAGES, |c, l| {
        c.str(l.name);
        c.u32(l.id);
        c.str(l.tag);
        c.str(l.english);
        c.str(l.own);
        c.str(l.src);
    });
    // the Symbian packs' numbers
    c.table("symbian_languages", SYMBIAN_LANGUAGES, |c, l| {
        c.str(l.name);
        c.u32(l.id);
        c.str(l.tag);
        c.str(l.english);
        c.str(l.own);
        c.str(l.src);
    });
    c.0.finalize()
}

/// The census tables' first bytes; a change of their serialisation changes it.
const CENSUS_TAG: &str = "ngfxe.kb.census/1";

/// The digest of one shard's generated tables; its row of [`census::TABLES_SHA256`] is its pinned value.
pub(crate) fn census_tables(shard: &census::Shard) -> [u8; 32] {
    let mut c = Canon(Sha256::new());
    c.raw(CENSUS_TAG.as_bytes());
    c.str("census_records");
    c.u32(shard.records.packages);
    c.u32(shard.records.images);
    c.bytes(&shard.records.packages_sha256);
    c.bytes(&shard.records.images_sha256);
    c.table("census_blocks", shard.block_tables, |c, t| c.list(t, |c, a| c.u32(*a)));
    c.table("census_programs", shard.programs, |c, p| {
        c.str(p.slot.name());
        c.bytes(p.code_id.bytes());
        c.u32(p.len);
    });
    c.table("census_silicon", shard.silicon, |c, s| {
        c.platform(s.platform);
        c.list(s.asic_ids, |c, a| c.u16(*a));
        c.opt(s.core, |c, x| c.str(x.name()));
        c.opt(s.level, |c, x| c.str(x.name()));
        c.list(s.control_values, |c, v| c.u32(*v));
        c.list(s.midr_parts, |c, v| c.u16(*v));
        c.opt(s.blocks, Canon::u16);
        c.list(s.ram_marks, |c, v| c.u32(*v));
        c.list(s.ram_mib, |c, v| c.u16(*v));
        c.list(s.flash, |c, (m, d)| {
            c.u16(*m);
            c.u16(*d);
        });
        c.opt(s.pll, |c, (m, d)| {
            c.u8(m);
            c.u8(d);
        });
    });
    c.table("census_builds", shard.builds, |c, b| {
        c.bytes(&b.digest);
        c.str(b.kind.name());
        c.str(b.version);
        c.str(b.date);
        c.u8(u8::from(b.version_from_variants));
        c.str(b.plain.name());
        c.opt(b.silicon, Canon::u16);
        c.list(b.programs, |c, i| c.u16(*i));
    });
    c.table("census_images", shard.images, |c, i| {
        c.bytes(&i.digest);
        c.u16(i.build);
    });
    c.table("census_products", shard.products, |c, p| {
        c.str(p.designator);
        c.u16(p.packages);
        c.u16(p.shelf_packages);
        c.list(p.builds, |c, i| c.u16(*i));
    });
    c.0.finalize()
}
