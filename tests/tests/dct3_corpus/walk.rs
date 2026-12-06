// SPDX-License-Identifier: MPL-2.0

//! The walk of one file through the facade, with a verifier per container (zip, Freeman, NFP, FIASCO, raw image,
//! InstallShield set).

use super::*;

impl Image {
    pub(super) fn kind(&self) -> &'static str {
        match &self.id {
            Some(Identity::Mcu(_)) => "mcu",
            Some(Identity::Ppm { .. }) => "ppm",
            None => "-",
        }
    }

    /// `(version, date, product)` as written.
    pub(super) fn vdp(&self) -> Option<(String, String, String)> {
        match &self.id {
            Some(Identity::Mcu(v)) => Some((v.normalised(), v.date.clone(), v.product.clone())),
            Some(Identity::Ppm { header, .. }) => {
                Some((normalised(&header.version), header.date.clone(), header.product.clone()))
            }
            None => None,
        }
    }
}

fn normalised(v: &str) -> String {
    if v.len() == 4 { format!("0{v}") } else { v.to_owned() }
}

impl Walk {
    fn failure(&mut self, path: &str, reason: &str) {
        *self.failures.entry(reason.to_owned()).or_default() += 1;
        if self.notes.len() < 20 {
            self.notes.push(format!("{path}: {reason}"));
        }
    }

    fn check(&mut self, path: &str, kind: CheckKind, v: Verdict) {
        let e = self.checks.entry(format!("{kind:?}")).or_default();
        match v {
            Verdict::Pass => e.0 += 1,
            Verdict::Fail => {
                e.1 += 1;
                if self.notes.len() < 20 {
                    self.notes.push(format!("{path}: {kind:?} fails"));
                }
            }
            _ => {}
        }
    }
}

fn variant(debug: &str) -> String {
    debug.split([' ', '{', '(']).next().unwrap_or(debug).to_owned()
}

fn io_reason(e: &IoError) -> String {
    match e {
        IoError::Decode { codec, .. } => format!("decode: {codec}"),
        IoError::KeyRequired { cipher } => format!("key required: {cipher}"),
        other => variant(&format!("{other:?}")),
    }
}

fn reason(e: &Error) -> String {
    match e {
        Error::Format { format, kind, .. } => format!("{format}: {}", variant(&format!("{kind:?}"))),
        Error::Io(io) => io_reason(io),
        Error::Unsupported { what, .. } => format!("unsupported: {what}"),
        Error::KeyRequired { cipher, .. } => format!("key required: {}", cipher.0),
        Error::Limit { what, .. } => format!("limit: {what}"),
        other => variant(&format!("{other:?}")),
    }
}

fn outcome_name(o: &Outcome) -> &'static str {
    match o {
        Outcome::Supported => "Supported",
        Outcome::Partial { .. } => "Partial",
        Outcome::Encrypted { .. } => "Encrypted",
        Outcome::Unsupported { .. } => "Unsupported",
        Outcome::Unknown { .. } => "Unknown",
        _ => "Other",
    }
}

/// A node's path inside the file `file` (the golden's first column names the file).
pub(super) fn within(file: &str, path: &str) -> String {
    path.strip_prefix(file)
        .and_then(|p| p.strip_prefix("!/"))
        .unwrap_or(path)
        .to_owned()
}

pub(super) fn leaf(path: &str) -> &str {
    path.rsplit(['/', '!']).find(|s| !s.is_empty()).unwrap_or(path)
}

/// Reads a node's bytes whole: the read, a key the gate wants (counted), or a failure (counted by reason).
fn read_node(w: &mut Walk, path: &str, src: &Source) -> Option<Vec<u8>> {
    let len = src.len();
    if len > READ_MAX {
        w.failure(path, "larger than the walk reads");
        return None;
    }
    let mut v = vec![0u8; usize::try_from(len).ok()?];
    match src.read_exact_at(0, &mut v) {
        Ok(()) => {
            w.read += 1;
            Some(v)
        }
        Err(IoError::KeyRequired { .. }) => {
            w.key_required += 1;
            None
        }
        Err(e) => {
            w.failure(path, &format!("read: {}", io_reason(&e)));
            None
        }
    }
}

fn verify_zip(w: &mut Walk, path: &str, b: &[u8], ctx: &OpCtx<'_>) {
    let src = Memory::source(b.to_vec());
    match ZipContainer::open(&src, ctx) {
        Ok(c) => {
            let r = Reader::new(&c);
            for (i, m) in c.directory().members.iter().enumerate() {
                if m.is_dir() {
                    continue;
                }
                let at = format!("{path}!/{}", m.name.display());
                match r.verify(i, Listed::Crc32(m.crc32), ctx) {
                    Ok(v) => w.check(&at, CheckKind::ZipCrc, v),
                    Err(e) => w.failure(&at, &format!("ZipCrc: {}", reason(&e))),
                }
            }
        }
        Err(e) => w.failure(path, &format!("zip: {}", reason(&e))),
    }
}

fn verify_freeman(w: &mut Walk, path: &str, b: &[u8], ctx: &OpCtx<'_>) {
    let head = &b[..b.len().min(64 << 10)];
    let len = b.len() as u64;
    let stub = match ngfxe_fmt_installer::ne::parse(head, len) {
        Ok(ne) => detect(head, len, ne.image_end, Flavour::Ne16),
        Err(_) => ngfxe_fmt_installer::pe::parse(head, len)
            .ok()
            .and_then(|pe| detect(head, len, pe.image_end, Flavour::Pe32)),
    };
    let Some(stub) = stub else {
        w.failure(path, "freeman: no stub layout");
        return;
    };
    let src = Memory::source(b.to_vec());
    match FreemanContainer::open(&src, stub, ctx) {
        Ok(c) => {
            use ngfxe_fw_core::format::Container as _;
            let r = Reader::new(&c);
            for i in 0..c.entries().len() {
                let e = &c.entries()[i];
                let at = format!("{path}!/{}", e.name.display());
                if e.checks
                    .iter()
                    .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
                {
                    // lost to a download cut short: its failure is the node's, counted once by the walk
                    continue;
                }
                let v = c.member(i).and_then(|m| {
                    let want = Listed::Gzip {
                        crc32: m.crc32,
                        isize: m.isize,
                    };
                    r.verify(i, want, ctx)
                });
                match v {
                    Ok(v) => w.check(&at, CheckKind::GzipCrc, v),
                    // a member whose stream disagrees with its size fails its check (it does not fail the walk)
                    Err(Error::Io(IoError::Decode { .. })) => w.check(&at, CheckKind::GzipCrc, Verdict::Fail),
                    Err(e) => w.failure(&at, &format!("GzipCrc: {}", reason(&e))),
                }
            }
        }
        Err(e) => w.failure(path, &format!("freeman: {}", reason(&e))),
    }
}

fn kind_name(k: MemberKind) -> &'static str {
    match k {
        MemberKind::Header => "header",
        MemberKind::Index => "index",
        MemberKind::Mcu => "mcu",
        MemberKind::Language => "language",
        MemberKind::Content => "content",
        MemberKind::Erase => "erase",
        MemberKind::Tuning => "tuning",
        MemberKind::Provisioning => "provisioning",
        MemberKind::Certificate => "certificate",
        MemberKind::Settings => "settings",
        MemberKind::Manifest => "manifest",
        MemberKind::Nested => "nested",
        MemberKind::Image => "image",
        _ => "other",
    }
}

fn list_nfp(w: &mut Walk, path: &str, b: &[u8], ctx: &OpCtx<'_>) {
    let src = Memory::source(b.to_vec());
    match NfpContainer::open(&src, ctx, &ngfxe_fw_kb::nfp::KEY_SHA256) {
        Ok(c) => {
            let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
            let mut names = Vec::new();
            let mut encrypted = 0;
            let r = Reader::new(&c);
            for (i, m) in c.directory().members.iter().enumerate() {
                if m.is_dir() {
                    continue;
                }
                *kinds.entry(kind_name(c.kinds()[i])).or_default() += 1;
                names.push(format!("{}:{}", m.name.display(), m.size));
                match c.states()[i] {
                    MemberState::Plain => match r.verify(i, Listed::Crc32(m.crc32), ctx) {
                        Ok(v) => w.check(&format!("{path}!/{}", m.name.display()), CheckKind::ZipCrc, v),
                        Err(e) => w.failure(path, &format!("nfp ZipCrc: {}", reason(&e))),
                    },
                    MemberState::KeyRequired | MemberState::NeedsAlternateKey | MemberState::Readable => {
                        encrypted += 1;
                    }
                    MemberState::Directory => {}
                }
            }
            names.sort();
            w.nfp.push(NfpRow {
                path: path.to_owned(),
                members: names.len(),
                encrypted,
                kinds,
                names: sha16(names.join("\n").as_bytes()),
            });
        }
        Err(e) => w.failure(path, &format!("nfp: {}", reason(&e))),
    }
}

fn fiasco_image(w: &mut Walk, path: &str, b: &[u8]) {
    let f = match Fiasco::parse(b) {
        Ok(f) => f,
        Err(e) => {
            w.failure(path, &format!("fiasco: {}", reason(&e)));
            return;
        }
    };
    let Some(extent) = f.flash_extent() else {
        w.failure(path, "fiasco: a block below the flash base");
        return;
    };
    let src = Memory::source(b.to_vec());
    let flash = match f.flash(&src) {
        Ok(s) => {
            let mut v = vec![0u8; s.len() as usize];
            if let Err(e) = s.read_exact_at(0, &mut v) {
                w.failure(path, &format!("fiasco flash: {}", io_reason(&e)));
                return;
            }
            v
        }
        Err(e) => {
            w.failure(path, &format!("fiasco flash: {}", reason(&e)));
            return;
        }
    };
    let id = identify(&flash, usize::try_from(extent.start).unwrap_or(0));
    w.images.push(Image {
        path: path.to_owned(),
        source: "fiasco",
        name_role: role_text(leaf(path)),
        blocks: f.blocks.len(),
        streams: f.streams.len(),
        extent: (extent.start, extent.end),
        sha: sha16(&flash),
        id,
    });
}

fn role_text(name: &str) -> String {
    match file_role(name) {
        Some(FileRole::Mcu) => "mcu".to_owned(),
        Some(FileRole::Ppm(c)) => format!("ppm:{c}"),
        None => "-".to_owned(),
    }
}

/// A member no format claims, looked at as a raw DCT-3 image (a language pack at 0, else a version block).
fn raw_image(w: &mut Walk, path: &str, b: &[u8]) {
    if b.len() < 0x1000 {
        return;
    }
    if let Some(id) = identify(b, 0) {
        w.images.push(Image {
            path: path.to_owned(),
            source: "raw",
            name_role: role_text(leaf(path)),
            blocks: 0,
            streams: 0,
            extent: (0, b.len() as u64),
            sha: sha16(b),
            id: Some(id),
        });
    }
}

/// An InstallShield set at an `@is` node: its header and volumes from the directory `dir`, every file's MD5.
fn verify_is_set(s: &Session, w: &mut Walk, path: &str, dir: NodeId, ctx: &OpCtx<'_>) {
    let Ok(kids) = s.children(dir, ctx) else {
        return;
    };
    let files_of = |kids: &[NodeId]| -> Vec<(String, Source)> {
        kids.iter()
            .filter_map(|k| s.node(*k).ok())
            .filter_map(|n| n.source.clone().map(|src| (n.name.display().to_ascii_lowercase(), src)))
            .collect()
    };
    let mut named = files_of(&kids);
    // a multi-disk set's later volumes sit in sibling directories (`Disk1/data1.cab`, `disk2/data2.cab`), where the
    // set view finds them too
    if let Some(up) = s.node(dir).ok().and_then(|d| d.parent)
        && let Ok(siblings) = s.children(up, ctx)
    {
        for d in siblings.iter().filter(|d| **d != dir) {
            if s.node(*d).is_ok_and(|n| n.source.is_none())
                && let Ok(inner) = s.children(*d, ctx)
            {
                named.extend(files_of(&inner).into_iter().filter(|(n, _)| n.ends_with(".cab")));
            }
        }
    }
    // the header volume `data1.hdr` (as the set view binds it; InstallShield 5 media also hold the engine's own
    // `_sys1.hdr` and `_user1.hdr` sets), the data volumes `data<n>.cab`
    let Some((hdr_name, hdr)) = named
        .iter()
        .find(|(n, _)| n == "data1.hdr")
        .or_else(|| named.iter().find(|(n, _)| n.ends_with("1.hdr")))
    else {
        w.failure(path, "is: no header volume");
        return;
    };
    let stem = hdr_name.trim_end_matches("1.hdr").to_owned();
    let mut header = vec![0u8; hdr.len() as usize];
    if let Err(e) = hdr.read_exact_at(0, &mut header) {
        w.failure(path, &format!("is header: {}", io_reason(&e)));
        return;
    }
    let vols: Vec<(u32, Source, Option<ngfxe_fw_core::MemberId>)> = named
        .iter()
        .filter_map(|(n, src)| {
            let num = n
                .strip_prefix(stem.as_str())?
                .strip_suffix(".cab")?
                .parse::<u32>()
                .ok()?;
            Some((num, src.clone(), None))
        })
        .collect();
    match IsCabinet::open(&header, vols, ctx) {
        Ok(cab) => {
            for i in 0..cab.entries().len() {
                if cab.entry_descriptor(i).is_none_or(|f| f.expanded > READ_MAX) {
                    continue;
                }
                let at = format!("{path}/{}", cab.entries()[i].name.display());
                match md5_verdict(&cab, i) {
                    Ok(v) => w.check(&at, CheckKind::IsMd5, v),
                    Err(e) => w.failure(&at, &format!("IsMd5: {}", reason(&e))),
                }
            }
        }
        Err(e) => w.failure(path, &format!("is: {}", reason(&e))),
    }
}

/// A chunked set file's stream (from InstallShield 6) inflated whole by the codecs' chunk inflater, each chunk but the
/// last to 32 KiB, as the VFS holds one.
fn inflate_chunks(input: &[u8]) -> Result<Vec<u8>, Error> {
    let refused = |e: CodecError| e.into_format_error(ngfxe_fmt_installer::ids::ISC, 0);
    let ranges = is_chunk::split_chunks(input).map_err(refused)?;
    let last = ranges.len().saturating_sub(1);
    let mut out = Vec::new();
    for (k, r) in ranges.into_iter().enumerate() {
        let rep = is_chunk::inflate_chunk(&input[r], &mut out).map_err(refused)?;
        if k < last && rep.produced != is_chunk::CHUNK_OUT {
            return Err(refused(CodecError::LengthMismatch {
                codec: CodecId::IS_CHUNK,
                expected: is_chunk::CHUNK_OUT as u64,
                actual: rep.produced as u64,
            }));
        }
    }
    Ok(out)
}

/// Set file `i` held to the MD5 its listed descriptor carries (`IsMd5`; an alias's own field): `NotApplicable`, nothing
/// read, for none (all zeros).
fn md5_verdict(cab: &IsCabinet, i: usize) -> Result<Verdict, Error> {
    let listed = cab.listed_descriptor(i).ok_or(Error::NotFound)?;
    let Some(md5) = listed.md5.filter(|m| m.iter().any(|&b| b != 0)) else {
        return Ok(Verdict::NotApplicable);
    };
    let bytes = ngfxe_testkit::fw::drain_with(cab.entry_source(i)?.0, &inflate_chunks)?;
    Ok(Listed::Md5(md5).verdict(&bytes))
}

/// Walks one file of the collection through the facade.
pub(super) fn walk(name: &str, bytes: Vec<u8>, ctx: &OpCtx<'_>) -> Result<Walk, Failed> {
    let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
    let root = s.open_source(Memory::source(bytes), name, ctx).map_err(fail)?;
    let mut w = Walk::default();
    let mut q = VecDeque::from([root]);
    let mut seen_checks: BTreeMap<NodeId, Vec<Check>> = BTreeMap::new();
    while let Some(n) = q.pop_front() {
        w.nodes += 1;
        if w.nodes > NODES_MAX {
            w.failure(name, "the node budget");
            break;
        }
        let node = s.node(n).map_err(fail)?;
        let path = node.path.as_str().to_owned();
        let format = match s.interpretation(n, ctx) {
            Ok(c) => c.map(|c| c.format.as_str().to_owned()),
            Err(Error::KeyRequired { .. } | Error::Io(IoError::KeyRequired { .. })) => {
                // an NFP member without the user's key: listed, gated, counted
                w.key_required += 1;
                continue;
            }
            Err(e) => {
                // unprobeable bytes (lost to a cut download): one failure
                w.failure(&path, &format!("unreadable: {}", reason(&e)));
                continue;
            }
        };
        if let Some(f) = &format {
            *w.formats.entry(f.clone()).or_default() += 1;
        }
        if n == root {
            w.root.clone_from(&format);
        }
        match s.outcome(n, ctx) {
            Ok(o) => *w.outcomes.entry(outcome_name(&o)).or_default() += 1,
            Err(e) => w.failure(&path, &format!("outcome: {}", reason(&e))),
        }
        // the node's checks, without those its container already reported (an entry repeating its stream's check)
        match s.integrity(n, ctx) {
            Ok(i) => {
                let parent = node.parent.and_then(|p| seen_checks.get(&p));
                let own: Vec<Check> = i
                    .checks
                    .iter()
                    .filter(|c| !parent.is_some_and(|p| p.contains(c)))
                    .cloned()
                    .collect();
                for c in &own {
                    w.check(&path, c.kind, c.verdict);
                }
                seen_checks.insert(n, i.checks);
            }
            Err(e) => w.failure(&path, &format!("integrity: {}", reason(&e))),
        }
        let data = node.source.as_ref().and_then(|src| read_node(&mut w, &path, src));
        let view = leaf(&path).starts_with('@');
        if let Some(b) = data.as_deref() {
            match format.as_deref() {
                Some("archive.zip") => verify_zip(&mut w, &path, b, ctx),
                Some("archive.zip.nfp") => list_nfp(&mut w, &path, b, ctx),
                Some("installer.freeman") => verify_freeman(&mut w, &path, b, ctx),
                Some("phoenix.fiasco") => fiasco_image(&mut w, &path, b),
                Some("dp.dct3-market-ini") => {
                    if let Some(m) = MarketIni::from_ini(&Ini::parse(b)) {
                        w.markets.push((path.clone(), m));
                    }
                }
                None | Some("ppm.window") if !view => raw_image(&mut w, &path, b),
                _ => {}
            }
        }
        if format.as_deref() == Some("installer.isc")
            && let Some(dir) = node.parent
        {
            verify_is_set(&s, &mut w, &path, dir, ctx);
        }
        match s.children(n, ctx) {
            Ok(k) => q.extend(k.iter().copied()),
            Err(e) => w.failure(&path, &format!("list: {}", reason(&e))),
        }
    }
    Ok(w)
}
