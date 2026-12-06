// SPDX-License-Identifier: MPL-2.0

//! The BB5 walk's records under `NGFXE_TRIAL_RECORD`, one JSON line per installer, file, `B2` container and
//! identification (the corpus's tables are counted from them), and each installer's golden row (`golden_row`).
//!
//! A `B2` container's partitions and images are read through `@part:` and `@image:`: each view's bytes against its
//! certificate's SHA-1, each OS image's Symbian listing, and the identity blocks (the cellular image's `V …` block, the
//! ROFS's `sw.txt`).

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_digest::Hex;
use ngfxe_fmt_dp::care::{ProductConfig, Signatures, VariantConfig, Vpl};
use ngfxe_fmt_phoenix::bb5::{Bb5, CertContent, Image, Stored};
use ngfxe_fmt_phoenix::{Phoenix, Record};
use ngfxe_fmt_symbian::rofs::RofsHeader;
use ngfxe_fmt_symbian::rom::RomHeader;
use ngfxe_fw_core::{Limits, NodeId};
use ngfxe_fw_mcu::ident::{FwIdent, Rule, identify_with};
use serde_json::{Value, json};

use super::walk::{FileView, Leaf, Walk, leaf_name, read_all};

/// The largest view read for a listing or a hash (the largest measured partition is about 60 MB).
const VIEW_MAX: u64 = 512 << 20;

fn dev(d: ngfxe_fmt_phoenix::bb5::Dev) -> Value {
    json!([d.asic, d.device, d.index])
}

fn image(i: Image) -> String {
    format!("{i:?}")
}

/// An identity block an image carries.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    /// The file's path below the installer.
    pub(crate) file: String,
    /// The view it was read from.
    pub(crate) view: String,
    /// `mcu` (the cellular image's block) or `sw.txt` (the ROFS's version file).
    pub(crate) source: &'static str,
    /// What it says.
    pub(crate) id: FwIdent,
}

/// What an installer's files say about its product, software and variant, collected during the walk.
#[derive(Clone, Debug, Default)]
pub(crate) struct Evidence {
    /// The images' identity blocks.
    pub(crate) blocks: Vec<Block>,
    /// The VariantPackingLists, by path.
    pub(crate) vpls: Vec<(String, Vpl)>,
    /// The DCPs' product configurations, by path.
    pub(crate) products: Vec<(String, ProductConfig)>,
    /// The DCPs' variant configurations, by path.
    pub(crate) variants: Vec<(String, VariantConfig)>,
    /// The signature files, by path.
    pub(crate) signatures: Vec<(String, Signatures)>,
    /// `B2` containers seen.
    pub(crate) b2: usize,
}

impl Evidence {
    /// Takes in a manifest leaf the registry recognised.
    pub(crate) fn manifest(&mut self, f: &FileView<'_>) {
        let path = f.leaf.path.clone();
        match f.leaf.format {
            Some("dp.vpl") => {
                if let Ok(v) = Vpl::parse(f.bytes) {
                    self.vpls.push((path, v));
                }
            }
            Some("dp.dcp-config") => {
                if let Ok(v) = ProductConfig::parse(f.bytes) {
                    self.products.push((path, v));
                }
            }
            Some("dp.variant-config") => {
                if let Ok(v) = VariantConfig::parse(f.bytes) {
                    self.variants.push((path, v));
                }
            }
            Some("dp.signature") => {
                if let Ok(v) = Signatures::parse(f.bytes) {
                    self.signatures.push((path, v));
                }
            }
            _ => {}
        }
    }
}

/// A view of a leaf, by its display name (`@part:NAME`), with its node.
fn views_of(f: &FileView<'_>) -> BTreeMap<String, NodeId> {
    let mut out = BTreeMap::new();
    if let Ok(kids) = f.session.children(f.leaf.node, f.ctx) {
        for k in kids.iter() {
            if let Ok(n) = f.session.node(*k) {
                out.insert(n.name.display().to_owned(), *k);
            }
        }
    }
    out
}

fn view_bytes(f: &FileView<'_>, n: NodeId) -> Result<Vec<u8>, String> {
    let node = f.session.node(n).map_err(|e| e.to_string())?;
    let src = node.source.clone().ok_or("the view has no bytes")?;
    read_all(&src, VIEW_MAX)
}

/// An OS image's listing and header, as census JSON; the `sw.txt` identity, when the listing has one.
fn listing(bytes: &[u8]) -> (Value, Option<FwIdent>) {
    let Some(s) = ngfxe_fmt_symbian::summarise(bytes) else {
        return (json!({"error": "no listing"}), None);
    };
    let header = if let Some(h) = RofsHeader::parse(bytes) {
        json!({"rofs": {"extension": h.extension, "format_version": h.format_version, "dir_tree_offset": h.dir_tree_offset,
            "image_size": h.image_size, "max_image_size": h.max_image_size, "time": h.time,
            "image_version": format!("{}.{}.{}", h.image_version.major, h.image_version.minor, h.image_version.build),
            "origin": ngfxe_fmt_symbian::rofs::origin(&h)}})
    } else if let Some(h) = RomHeader::parse(bytes) {
        json!({"rom": {"kernel": format!("{:?}", h.kernel), "base": h.base, "size": h.size, "time": h.time,
            "paged": h.paged(), "compression": h.compression, "header_size": h.header_size,
            "version": h.version.map(|v| format!("{}.{}.{}", v.major, v.minor, v.build))}})
    } else {
        Value::Null
    };
    let sw = s
        .versions
        .iter()
        .find(|(n, _)| n == "sw.txt")
        .and_then(|(_, t)| identify_with(t.as_bytes(), 0, Rule::Bb5).ok());
    let v = json!({"kind": format!("{:?}", s.kind), "files": s.files, "dirs": s.dirs, "readable": s.readable,
        "stop": s.stop, "versions": s.versions, "header": header});
    (v, sw)
}

/// The census line of one `B2` (or loader) container; its identity blocks go to `ev`.
#[must_use]
pub(crate) fn phoenix_line(zip: &str, member: &str, f: &FileView<'_>, ev: &mut Evidence) -> Value {
    let (leaf, bytes) = (f.leaf, f.bytes);
    let p = match Phoenix::parse(bytes, &Limits::desktop()) {
        Ok(p) => p,
        Err(e) => {
            return json!({"zip": zip, "member": member, "path": leaf.path, "sha256": Hex(&leaf.sha256).to_string(),
                          "size": leaf.size, "error": e.to_string()});
        }
    };
    let checks: Vec<Value> = p
        .checks
        .iter()
        .map(|c| json!([format!("{:?}", c.kind), format!("{:?}", c.verdict)]))
        .collect();
    let diags: Vec<String> = p.diagnostics.iter().map(|d| d.code.to_string()).collect();
    let mut v = json!({
        "zip": zip, "member": member, "path": leaf.path, "sha256": Hex(&leaf.sha256).to_string(), "size": leaf.size,
        "kind": format!("{:?}", p.kind), "role": format!("{:?}", p.role), "outcome": p.outcome().name(),
        "n": p.header.n, "l": p.header.l, "count_ok": p.tokens.count_ok, "lands": p.tokens.lands,
        "overrun": p.tokens.overrun, "checks": checks, "diags": diags,
        "records": p.records().len(),
    });
    let Some(b) = ngfxe_fmt_phoenix::bb5::analyse(&p, bytes) else {
        return v;
    };
    ev.b2 += 1;
    let t = &b.tokens;
    v["tokens"] = json!({
        "order": t.order.iter().map(|(id, n)| format!("{id:02X}:{n}")).collect::<Vec<_>>(),
        "platform": t.platform, "algorithm": t.algorithm, "time": t.time, "tool": t.tool,
        "asic": t.asic.iter().map(|e| Hex(e).to_string()).collect::<Vec<_>>(),
        "erase": t.erase.iter().map(|e| json!({"kind": e.kind, "dev": dev(e.dev),
            "areas": e.areas.iter().map(|(a, z)| format!("{a:08x}-{z:08x}")).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "erase_raw": t.erase_raw, "f7": t.records, "names": t.names,
        "ape_type": t.ape_type, "ape_algorithm": t.ape_algorithm,
        "ape_hw": t.ape_hw.iter().map(|e| Hex(e).to_string()).collect::<Vec<_>>(),
    });
    v["loader"] = json!(
        b.loader
            .as_ref()
            .map(|e| json!({"kind": format!("{:?}", e.kind), "walks": e.walks,
        "name": e.name, "data_len": e.data_len}))
    );
    v["algorithm_file"] = json!(
        b.algorithm_file
            .as_ref()
            .map(|e| json!({"kind": format!("{:?}", e.kind),
        "walks": e.walks, "name": e.name, "data_len": e.data_len}))
    );
    v["blocks"] = json!(
        b.blocks
            .iter()
            .map(|((ct, bt, d), n, bytes)| json!({"ctype": ct, "block": bt,
        "dev": dev(*d), "n": n, "bytes": bytes}))
            .collect::<Vec<_>>()
    );
    v["odd_headers"] = json!(b.odd_headers);
    v["record_count"] = json!(b.record_count());
    v["f7_verdict"] = json!(format!("{:?}", b.f7()));
    v["certs"] = json!(b.certs.iter().map(|c| {
        let mut x = json!({"name": c.name, "block": c.block, "dev": dev(c.dev), "address": c.address,
            "len": c.len, "key": Hex(&c.key[..4]).to_string(), "content": c.content.kind()});
        match &c.content {
            CertContent::Common(h) => {
                x["common"] = json!({"version": h.version, "key_id": format!("{:08x}", h.key_id), "time": h.time,
                    "start": h.start, "last": h.last});
            }
            CertContent::PaSubToc(names) => x["pasubtoc"] = json!(names),
            CertContent::Other(w) => x["word"] = json!(format!("{w:08x}")),
            _ => {}
        }
        x
    }).collect::<Vec<_>>());
    v["toc"] = json!(b.toc.as_ref().map(
        |t| json!({"address": t.address, "dev": dev(t.dev), "on_certs": t.on_certs,
        "entries": t.entries.iter().map(|e| json!({"name": e.name, "address": e.address, "size": e.size,
            "w8": e.words.0, "wc": e.words.1, "load": e.load})).collect::<Vec<_>>()})
    ));
    let views = views_of(f);
    v["partitions"] = json!(partitions(f, &b, &views, ev));
    v["images"] = json!(
        b.images
            .iter()
            .map(|i| {
                let name = format!("@image:bb5-{}.{:x}", i.dev.asic, i.address);
                let mut x = json!({"dev": dev(i.dev), "address": i.address, "len": i.len, "image": image(i.image),
            "view": views.contains_key(&name)});
                if let Some(n) = views.get(&name) {
                    match view_bytes(f, *n) {
                        Ok(vb) => {
                            let (l, sw) = listing(&vb);
                            x["listing"] = l;
                            if let Some(id) = sw {
                                ev.blocks.push(Block {
                                    file: leaf.path.clone(),
                                    view: name.clone(),
                                    source: "sw.txt",
                                    id,
                                });
                            }
                        }
                        Err(e) => x["error"] = json!(e),
                    }
                }
                x
            })
            .collect::<Vec<_>>()
    );
    v["first_image"] = json!(
        b.first_image
            .iter()
            .map(|(d, base, i)| json!({"dev": dev(*d), "base": base,
        "image": image(*i)}))
            .collect::<Vec<_>>()
    );
    v["block_headers"] = json!(odd_block_samples(&p, bytes));
    v
}

/// The partitions' census: geometry, verdicts, and through their views the bytes against the certificate, the
/// listings and the identity blocks.
fn partitions(f: &FileView<'_>, b: &Bb5, views: &BTreeMap<String, NodeId>, ev: &mut Evidence) -> Vec<Value> {
    let mut out = Vec::new();
    for q in &b.partitions {
        let shared = b.partitions.iter().filter(|o| o.name == q.name).count() > 1;
        let name = if shared {
            format!("@part:{}.bb5-{}", q.name, q.dev.asic)
        } else {
            format!("@part:{}", q.name)
        };
        let mut x = json!({"name": q.name, "dev": dev(q.dev),
            "address": q.address, "size": q.size, "certs": q.certs, "written": q.written, "image": image(q.image),
            "image_1000": image(q.image_1000), "deflated": q.deflated, "stored": format!("{:?}", q.stored),
            "os": q.os.map(|(o, k)| json!([o, image(k)])),
            "sha1": q.sha1.iter().map(|x| format!("{:x}-{:x}:{:?}{}", x.range.start, x.range.end, x.verdict,
                if x.marked { ":marked" } else { "" })).collect::<Vec<_>>(),
            "view": q.view.as_ref().map(|w| json!({"prefix": w.prefix.as_ref().map(|r| r.end - r.start), "at": w.at,
                "len": w.len, "inflated": w.inflated, "skip": w.skip}))});
        if let (Some(_), Some(n)) = (&q.view, views.get(&name)) {
            match view_bytes(f, *n) {
                Ok(vb) => {
                    x["view_len"] = json!(vb.len());
                    // the view from the data's start hashes to the certificate's digest
                    if q.os.is_none()
                        && q.stored != Stored::Other
                        && let (Some(h), Some(common)) = (q.sha1.first(), common_of(b, q))
                    {
                        let len = (h.range.end as usize + 1).saturating_sub(h.range.start as usize);
                        if common.last != 0 && len <= vb.len() {
                            let mut d = ngfxe_digest::sha1(&vb[..len]);
                            if h.marked {
                                d[0] ^= 0x80;
                            }
                            x["view_sha1"] = json!(d == common.sha1);
                        }
                    }
                    if q.os.is_some() {
                        let (l, sw) = listing(&vb);
                        x["listing"] = l;
                        if let Some(id) = sw {
                            ev.blocks.push(Block {
                                file: f.leaf.path.clone(),
                                view: name.clone(),
                                source: "sw.txt",
                                id,
                            });
                        }
                    }
                    if q.name.contains("MCUSW")
                        && let Ok(id) = identify_with(&vb, 0, Rule::Bb5)
                    {
                        x["ident"] = json!([id.version, id.date, id.product]);
                        ev.blocks.push(Block {
                            file: f.leaf.path.clone(),
                            view: name.clone(),
                            source: "mcu",
                            id,
                        });
                    }
                }
                Err(e) => x["view_error"] = json!(e),
            }
        } else if q.view.is_some() {
            x["view_error"] = json!(format!("{name}: no such view"));
        }
        out.push(x);
    }
    out
}

/// The common header of a partition's first certificate.
fn common_of<'a>(b: &'a Bb5, q: &ngfxe_fmt_phoenix::bb5::Partition) -> Option<&'a ngfxe_fmt_phoenix::bb5::Common> {
    b.certs
        .iter()
        .filter(|c| c.dev == q.dev && u64::from(c.address) == q.address)
        .find_map(|c| match &c.content {
            CertContent::Common(h) => Some(h),
            _ => None,
        })
}

/// The distinct header shapes of the records, one sample each: `(type, hl, hex of the header)`.
fn odd_block_samples(p: &Phoenix, bytes: &[u8]) -> Vec<Value> {
    let mut seen: Vec<(u8, u8, u32)> = Vec::new();
    let mut out = Vec::new();
    for r in p.records() {
        let Record { ty, at, header, .. } = r;
        let at = *at as usize;
        let block = bytes.get(at + 2).copied().unwrap_or(0);
        let key = (*ty, block, *header);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let h = bytes.get(at..at + *header as usize).unwrap_or_default();
        // certificates: the key digests stay out of the record
        let shown = if *ty == 0x5D {
            let mut x = h.to_vec();
            for b in x.iter_mut().skip(4).take(20) {
                *b = 0;
            }
            if x.len() >= 72 {
                for b in x.iter_mut().skip(49).take(20) {
                    *b = 0;
                }
            }
            x
        } else {
            h.to_vec()
        };
        out.push(json!({"type": ty, "block": block, "hl": header, "hex": Hex(&shown).to_string()}));
    }
    out
}

/// The VPLs' CRC-32s against the package's files: `(pass, fail, not found)`, and the names that failed or were not
/// found. A file is looked for beside the VPL first (same container), then anywhere in the installer.
#[must_use]
pub(crate) fn vpl_crcs(w: &Walk, ev: &Evidence) -> ((usize, usize, usize), Vec<String>) {
    let mut n = (0, 0, 0);
    let mut odd = Vec::new();
    for (path, vpl) in &ev.vpls {
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        for file in &vpl.files {
            let Some(want) = file.crc else { continue };
            let beside = format!("{dir}/{}", file.name);
            // a file, or a container the walk descended (a `.dcp`)
            let files = w.leaves.iter().map(|l| (l.path.as_str(), Some(l.crc32)));
            let opened = w.opened.iter().map(|o| (o.path.as_str(), o.crc32));
            let all: Vec<(&str, Option<u32>)> = files.chain(opened).collect();
            let found = all
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(&beside))
                .or_else(|| all.iter().find(|(p, _)| leaf_name(p).eq_ignore_ascii_case(&file.name)))
                .map(|(_, c)| *c);
            match found {
                Some(Some(c)) if c == want => n.0 += 1,
                Some(None) => {
                    n.2 += 1;
                    odd.push(format!("unhashed:{}", file.name));
                }
                Some(_) => {
                    n.1 += 1;
                    odd.push(format!("crc:{}", file.name));
                }
                None => {
                    n.2 += 1;
                    odd.push(format!("absent:{}", file.name));
                }
            }
        }
    }
    (n, odd)
}

/// What an installer's name says: the type designator, the software version, the variant group (the corpus's
/// spellings: `RM-356_EMEA_10.0.010_v1.07.exe`, `RM-84_dp_v13.03_SW_5.0737.3.0.1_EURO.exe`,
/// `rm443_CareDP_8.6_OperatorDP.exe`).
#[must_use]
pub(crate) fn name_facts(member: &str) -> (Option<String>, Option<String>, Option<String>) {
    let name = leaf_name(member).to_ascii_uppercase();
    let name = name.strip_suffix(".EXE").unwrap_or(&name).to_owned();
    // the designator: RM-nnn, RMnnn or RM_nnn at the start
    let ty = {
        let b = name.as_bytes();
        let mut i = 0;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        let pre = &name[..i];
        let mut j = i;
        if j < b.len() && (b[j] == b'-' || b[j] == b'_') {
            j += 1;
        }
        let k0 = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        (i >= 2 && j > k0 && pre.len() <= 4).then(|| format!("{pre}-{}", &name[k0..j]))
    };
    // the software version: after `SW` (`SW_5.0737.3.0.1`, `SW5.0638.3.0.1`), else the first dotted run of three or
    // more parts (`10.0.010`)
    let parts: Vec<&str> = name.split(['_', ' ']).collect();
    let sw = parts
        .iter()
        .position(|p| *p == "SW")
        .and_then(|i| parts.get(i + 1).map(|s| (*s).to_owned()))
        .or_else(|| {
            parts.iter().find_map(|p| {
                p.strip_prefix("SW")
                    .map(|s| s.trim_start_matches(['-', '_']))
                    .filter(|s| s.contains('.'))
                    .map(str::to_owned)
            })
        })
        .or_else(|| {
            parts
                .iter()
                .find(|p| {
                    p.split('.').count() >= 3
                        && p.split('.')
                            .all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()))
                })
                .map(|s| (*s).to_owned())
        });
    let groups = ["EMEA", "APAC", "EURO", "AMERICAS", "LTA", "CHINA", "MEA", "LATAM"];
    let group = parts.iter().find(|p| groups.contains(p)).map(|s| (*s).to_owned());
    (ty, sw, group)
}

/// A type designator in one spelling: capitals, a dash before the digits.
#[must_use]
pub(crate) fn norm_type(t: &str) -> String {
    let u: String = t.trim().to_ascii_uppercase().chars().filter(|c| *c != '_').collect();
    let i = u.find(|c: char| c.is_ascii_digit()).unwrap_or(u.len());
    let (a, b) = u.split_at(i);
    let a = a.trim_end_matches('-');
    if b.is_empty() { a.to_owned() } else { format!("{a}-{b}") }
}

/// The installer's identification: each source's answer and whether they agree.
#[derive(Clone, Debug, Default)]
pub(crate) struct Identification {
    /// Type designators by source.
    pub(crate) types: BTreeMap<&'static str, BTreeSet<String>>,
    /// Product codes (VPLs and variant configurations).
    pub(crate) codes: BTreeSet<String>,
    /// Software versions by source.
    pub(crate) versions: BTreeMap<&'static str, BTreeSet<String>>,
    /// Variant groups by source.
    pub(crate) groups: BTreeMap<&'static str, BTreeSet<String>>,
    /// Platforms: the DCPs' `<Init>` values, and `B2` when the package's flash files are BB5 containers.
    pub(crate) platforms: BTreeSet<String>,
}

impl Identification {
    /// Whether every source names the same type designator (and at least one does).
    #[must_use]
    pub(crate) fn one_type(&self) -> Option<String> {
        let all: BTreeSet<&String> = self.types.values().flatten().collect();
        (all.len() == 1).then(|| (*all.iter().next().unwrap_or(&&String::new())).clone())
    }

    /// The package's software versions and what disagrees with them. The package's are the VPLs' and the ROFS's
    /// `sw.txt`; without either, the cellular images' (S40's own software), else the name's. `vpl≠image`: the images'
    /// versions (`sw.txt`, else the cellular images') are not the VPLs'; `name∉package`: the name's is none of the
    /// package's. With `sw.txt` read, the cellular image (an S60 product's own software, `05wk07v48.6`) is not
    /// compared.
    #[must_use]
    pub(crate) fn consistency(&self) -> (BTreeSet<String>, Vec<&'static str>) {
        let get = |k: &str| self.versions.get(k).cloned().unwrap_or_default();
        let (vpl, sw, mcu, name) = (get("vpl"), get("sw.txt"), get("mcu"), get("name"));
        let mut package: BTreeSet<String> = vpl.union(&sw).cloned().collect();
        if package.is_empty() {
            package = if mcu.is_empty() { name.clone() } else { mcu.clone() };
        }
        let norm = |s: &BTreeSet<String>| s.iter().map(|v| norm_version(v)).collect::<BTreeSet<String>>();
        let mut odd = Vec::new();
        let images = if sw.is_empty() { &mcu } else { &sw };
        if !vpl.is_empty() && !images.is_empty() && norm(&vpl) != norm(images) {
            odd.push("vpl≠image");
        }
        if !name.is_empty() && !package.is_empty() && norm(&name).is_disjoint(&norm(&package)) {
            odd.push("name∉package");
        }
        (package, odd)
    }
}

/// A version compared without the leading zeros of its parts (`06.21` is `6.21`).
#[must_use]
pub(crate) fn norm_version(v: &str) -> String {
    v.split('.')
        .map(|p| {
            let t = p.trim_start_matches('0');
            if t.is_empty() && !p.is_empty() { "0" } else { t }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The identification of an installer from its name and its files' evidence.
#[must_use]
pub(crate) fn identify(member: &str, ev: &Evidence) -> Identification {
    let mut id = Identification::default();
    let (ty, sw, group) = name_facts(member);
    if let Some(t) = ty {
        id.types.entry("name").or_default().insert(norm_type(&t));
    }
    if let Some(s) = sw {
        id.versions.entry("name").or_default().insert(s);
    }
    if let Some(g) = group {
        id.groups.entry("name").or_default().insert(g);
    }
    for (_, v) in &ev.vpls {
        let i = &v.identity;
        if let Some(t) = &i.type_designator {
            id.types.entry("vpl").or_default().insert(norm_type(t));
        }
        if let Some(c) = &i.product_code {
            id.codes.insert(c.clone());
        }
        if let Some(s) = &i.sw_version {
            id.versions.entry("vpl").or_default().insert(s.clone());
        }
        if let Some(g) = &i.variant_group {
            id.groups.entry("vpl").or_default().insert(g.to_ascii_uppercase());
        }
    }
    for (_, p) in &ev.products {
        if let Some(t) = &p.type_designator {
            id.types.entry("dcp").or_default().insert(norm_type(t));
        }
        for pl in p.platforms() {
            id.platforms.insert(pl.to_ascii_uppercase());
        }
    }
    for (_, v) in &ev.variants {
        if let Some(t) = &v.identity.type_designator {
            id.types.entry("dcp").or_default().insert(norm_type(t));
        }
        if let Some(c) = &v.identity.product_code {
            id.codes.insert(c.clone());
        }
    }
    for b in &ev.blocks {
        id.types
            .entry(if b.source == "mcu" { "mcu" } else { "sw.txt" })
            .or_default()
            .insert(norm_type(&b.id.product));
        id.versions.entry(b.source).or_default().insert(b.id.version.clone());
    }
    if ev.b2 > 0 {
        id.platforms.insert(String::from("B2"));
    }
    id
}

fn join(s: &BTreeSet<String>) -> String {
    if s.is_empty() {
        String::from("-")
    } else {
        s.iter().cloned().collect::<Vec<_>>().join(",")
    }
}

#[must_use]
pub(crate) fn identity_line(
    zip: &str,
    member: &str,
    id: &Identification,
    ev: &Evidence,
    crcs: (usize, usize, usize),
    odd: &[String],
) -> Value {
    let sig: BTreeMap<&str, usize> = ev
        .signatures
        .iter()
        .flat_map(|(_, s)| s.entries.iter().map(|e| e.encoding))
        .fold(BTreeMap::new(), |mut m, e| {
            *m.entry(e).or_insert(0) += 1;
            m
        });
    json!({"zip": zip, "member": member,
        "types": id.types.iter().map(|(k, v)| (k.to_string(), join(v))).collect::<BTreeMap<_, _>>(),
        "codes": id.codes.len(),
        "versions": id.versions.iter().map(|(k, v)| (k.to_string(), join(v))).collect::<BTreeMap<_, _>>(),
        "groups": id.groups.iter().map(|(k, v)| (k.to_string(), join(v))).collect::<BTreeMap<_, _>>(),
        "platforms": join(&id.platforms), "one_type": id.one_type(), "package_versions": join(&id.consistency().0),
        "disagreements": id.consistency().1,
        "blocks": ev.blocks.iter().map(|b| json!([b.file, b.view, b.source, b.id.version, b.id.date, b.id.product])).collect::<Vec<_>>(),
        "vpls": ev.vpls.len(), "vpl_crc": [crcs.0, crcs.1, crcs.2], "vpl_odd": odd,
        "dcp_products": ev.products.len(), "dcp_variants": ev.variants.len(),
        "signatures": ev.signatures.len(), "signature_encodings": sig})
}

#[must_use]
pub(crate) fn installer_line(zip: &str, member: &str, w: &Walk, secs: f64) -> Value {
    let mut formats: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for l in &w.leaves {
        let e = formats.entry(l.format.unwrap_or("-").to_owned()).or_default();
        e.0 += 1;
        e.1 += l.size;
    }
    let mut opened: BTreeMap<String, usize> = BTreeMap::new();
    for o in &w.opened {
        *opened.entry(o.format.to_owned()).or_default() += 1;
    }
    let md5 = w.declared(ngfxe_fw_core::CheckKind::IsMd5);
    let zc = w.declared(ngfxe_fw_core::CheckKind::ZipCrc);
    let sz = w.declared(ngfxe_fw_core::CheckKind::SevenZCrc);
    json!({
        "zip": zip, "member": member, "size": w.size, "sha256": Hex(&w.sha256).to_string(),
        "zip_crc": w.zip_crc.map(|v| format!("{v:?}")), "format": w.format, "outcome": w.outcome,
        "files": w.leaves.len(), "bytes": w.bytes(), "formats": formats, "opened": opened,
        "is_md5": md5, "zip_members_crc": zc, "sevenz_crc": sz,
        "failures": w.failures.iter().map(|f| json!([f.class, f.path, f.detail])).collect::<Vec<_>>(),
        "secs": secs,
    })
}

/// The census line of one file (name, size, digest, format; the first bytes of a file no format recognised).
#[must_use]
pub(crate) fn file_line(zip: &str, member: &str, l: &Leaf, head: Option<&[u8]>) -> Value {
    json!({"zip": zip, "member": member, "path": l.path, "size": l.size, "sha256": Hex(&l.sha256).to_string(),
           "format": l.format, "outcome": l.outcome,
           "declared": l.declared.map(|(k, v)| format!("{k:?}:{v:?}")),
           "head": head.map(|h| Hex(h).to_string())})
}

/// What the trial counted of an installer's package files.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counts {
    /// The VPLs' CRC-32s: pass, fail, absent.
    pub(crate) crcs: (usize, usize, usize),
    /// The `B2` data hashes: pass, fail, unverifiable.
    pub(crate) sha: (usize, usize, usize),
    pub(crate) b2: usize,
    /// Symbian images listed, and their files.
    pub(crate) listed: (usize, usize),
}

/// The golden row of an installer: hashes, counts, verdicts and the identification, tab-separated.
#[must_use]
pub(crate) fn golden_row(zip: &str, member: &str, w: &Walk, id: &Identification, n: &Counts) -> String {
    let Counts { crcs, sha, b2, listed } = *n;
    let mut classes: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &w.failures {
        *classes.entry(f.class).or_default() += 1;
    }
    let failures = if classes.is_empty() {
        String::from("-")
    } else {
        classes
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let md5 = w.declared(ngfxe_fw_core::CheckKind::IsMd5);
    let zc = w.declared(ngfxe_fw_core::CheckKind::ZipCrc);
    let sz = w.declared(ngfxe_fw_core::CheckKind::SevenZCrc);
    let types = id.one_type().unwrap_or_else(|| {
        let all: BTreeSet<String> = id.types.values().flatten().cloned().collect();
        if all.is_empty() {
            String::from("-")
        } else {
            format!("MIXED:{}", join(&all))
        }
    });
    let (package, odd) = id.consistency();
    let consistency = if odd.is_empty() {
        String::from("ok")
    } else {
        odd.join(",")
    };
    let groups: BTreeSet<String> = id.groups.values().flatten().cloned().collect();
    [
        zip.to_owned(),
        member.to_owned(),
        w.size.to_string(),
        Hex(&w.sha256).to_string(),
        w.leaves.len().to_string(),
        w.bytes().to_string(),
        failures,
        format!("{}/{}", md5.0, md5.1),
        format!("{}/{}", zc.0, zc.1),
        format!("{}/{}", sz.0, sz.1),
        format!("{}/{}/{}", crcs.0, crcs.1, crcs.2),
        b2.to_string(),
        format!("{}/{}/{}", sha.0, sha.1, sha.2),
        format!("{}/{}", listed.0, listed.1),
        types,
        id.codes.len().to_string(),
        join(&package),
        consistency,
        join(&groups),
        join(&id.platforms),
    ]
    .join("\t")
}
