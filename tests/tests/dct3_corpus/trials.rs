// SPDX-License-Identifier: MPL-2.0

//! The trials: one file's walk, the NFP packages with the user's key, and the walk table.

use super::*;

/// One file: its size and MD5 held to the collection's metadata, then its walk, images and NFP packages held to the
/// goldens.
pub(super) fn file_trial(k: &mut Checks, c: &Corpus, name: &str, g: &Goldens) -> Result<(), Failed> {
    let bytes = c.read(name).map_err(fail)?;
    let size = bytes.len() as u64;
    let digest = md5(&bytes);
    if name != META_DB && name != META_XML {
        let m = meta(c).map_err(fail)?;
        let (want_size, want_md5) = *m.0.get(name).ok_or_else(|| fail(format!("{name}: no metadata row")))?;
        k.eq(&format!("{name}: size = the collection's"), size, want_size)?;
        k.eq(
            &format!("{name}: MD5 = the collection's"),
            Hex(&digest).to_string(),
            Hex(&want_md5).to_string(),
        )?;
    }
    let counted = DiagCount::default();
    let mut w = with_ctx(None, &counted, |ctx| walk(name, bytes, ctx))?;
    w.diags = counted.take();
    if ngfxe_host::roots::flag("NGFXE_DCT3_NOTES") {
        for n in &w.notes {
            eprintln!("{name}: {n}");
        }
    }
    let row = file_row(name, size, &digest, &w);
    hold(k, &format!("{name}: the walk"), RECORD, &[row], g.files.get(name))?;
    hold(
        k,
        &format!("{name}: the images"),
        RECORD_IMAGES,
        &image_rows(name, &w),
        g.images.get(name),
    )?;
    hold(
        k,
        &format!("{name}: the NFP packages"),
        RECORD_NFP,
        &nfp_rows(name, &w),
        g.nfp.get(name),
    )?;
    Ok(())
}

/// With the user's key: every NFP package of a file decrypted, each member's CRC-32 verified, the manifests read.
pub(super) fn nfp_keyed(k: &mut Checks, c: &Corpus, name: &str, key: &UserKey) -> Result<(), Failed> {
    let bytes = c.read(name).map_err(fail)?;
    with_ctx(Some(key), &DiagCount::default(), |ctx| -> Result<(), Failed> {
        let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
        let root = s.open_source(Memory::source(bytes), name, ctx).map_err(fail)?;
        let mut q = VecDeque::from([root]);
        let mut packages = 0;
        while let Some(n) = q.pop_front() {
            let is_nfp = s
                .interpretation(n, ctx)
                .ok()
                .flatten()
                .is_some_and(|c| c.format.as_str() == "archive.zip.nfp");
            if is_nfp {
                packages += 1;
                let node = s.node(n).map_err(fail)?;
                let src = node.source.clone().ok_or_else(|| fail("an NFP node without bytes"))?;
                let path = node.path.as_str().to_owned();
                let p = NfpContainer::open(&src, ctx, &ngfxe_fw_kb::nfp::KEY_SHA256).map_err(fail)?;
                k.eq(&format!("{path}: the key"), p.key_verdict(), KeyVerdict::Accepted)?;
                let r = Reader::new(&p);
                let mut header = None;
                let mut idx = None;
                for (i, m) in p.directory().members.iter().enumerate() {
                    match p.states()[i] {
                        MemberState::Readable | MemberState::Plain => {
                            k.eq(
                                &format!("{path}!/{}: ZipCrc", m.name.display()),
                                r.verify(i, Listed::Crc32(m.crc32), ctx).map_err(fail)?,
                                Verdict::Pass,
                            )?;
                            let kind = p.kinds()[i];
                            if matches!(kind, MemberKind::Header | MemberKind::Index) {
                                use ngfxe_fw_core::format::Container as _;
                                let (es, _) = p.open_entry(i, ctx).map_err(fail)?;
                                let text = ngfxe_testkit::fw::drain(es).map_err(fail)?;
                                if kind == MemberKind::Header {
                                    header = NfpHeader::from_ini(&Ini::parse(&text));
                                } else {
                                    idx = index(&text);
                                }
                            }
                        }
                        MemberState::NeedsAlternateKey => {
                            k.ok(&format!("{path}!/{}: another key (counted)", m.name.display()), true)?;
                        }
                        MemberState::KeyRequired => {
                            return Err(fail(format!("{path}!/{}: still key-gated", m.name.display())));
                        }
                        MemberState::Directory => {}
                    }
                }
                if let Some(h) = header {
                    let names: Vec<String> = p
                        .directory()
                        .members
                        .iter()
                        .map(|m| m.name.display().to_ascii_lowercase())
                        .collect();
                    if let Some(f) = &h.flash_file {
                        k.ok(
                            &format!("{path}: Header.txt's FlashFile is a member"),
                            names.iter().any(|n| n.ends_with(&f.to_ascii_lowercase())),
                        )?;
                    }
                }
                if let Some(i) = idx {
                    k.ok(&format!("{path}: index.txt names a TYPE"), i.get("TYPE").is_some())?;
                }
            }
            if let Ok(kids) = s.children(n, ctx) {
                q.extend(kids.iter().copied());
            }
        }
        k.ok(&format!("{name}: holds an NFP package"), packages > 0)
    })
}

/// The walk table, printed: per root class, the files, nodes, reads, key-gated reads, checks and failures by reason,
/// summed over the golden's rows.
pub(super) fn table(k: &mut Checks) -> Result<(), Failed> {
    let rows: Vec<Vec<&str>> = rows_of(GOLDEN).map(|l| l.split('\t').collect()).collect();
    if rows.is_empty() && golden::recording() {
        return k.ok("the golden is being recorded", true);
    }
    k.eq("the golden's files", rows.len(), 316)?;
    #[derive(Default)]
    struct Class {
        files: usize,
        bytes: u64,
        nodes: usize,
        read: usize,
        key: usize,
        pass: usize,
        fail: usize,
        failures: BTreeMap<String, usize>,
    }
    let mut classes: BTreeMap<&str, Class> = BTreeMap::new();
    for r in &rows {
        k.eq("columns", r.len(), 12)?;
        let c = classes.entry(r[3]).or_default();
        c.files += 1;
        c.bytes += r[1].parse::<u64>().map_err(fail)?;
        c.nodes += r[4].parse::<usize>().map_err(fail)?;
        c.read += r[5].parse::<usize>().map_err(fail)?;
        c.key += r[6].parse::<usize>().map_err(fail)?;
        for item in r[7].split(',').filter(|s| *s != "-") {
            let (_, pf) = item.split_once('=').ok_or_else(|| fail("a check column"))?;
            let (p, f) = pf.split_once('/').ok_or_else(|| fail("a check column"))?;
            c.pass += p.parse::<usize>().map_err(fail)?;
            c.fail += f.parse::<usize>().map_err(fail)?;
        }
        for item in r[10].split(',').filter(|s| *s != "-") {
            let (reason, n) = item.rsplit_once('=').ok_or_else(|| fail("a failure column"))?;
            *c.failures.entry(reason.to_owned()).or_default() += n.parse::<usize>().map_err(fail)?;
        }
    }
    println!("\nDCT-3 collection walk (from tests/golden/dct3-corpus.tsv)");
    println!(
        "{:<24} {:>5} {:>11} {:>7} {:>7} {:>5} {:>7} {:>5}  failures by reason",
        "root class", "files", "bytes", "nodes", "reads", "key", "pass", "fail"
    );
    for (name, c) in &classes {
        println!(
            "{:<24} {:>5} {:>11} {:>7} {:>7} {:>5} {:>7} {:>5}  {}",
            name,
            c.files,
            c.bytes,
            c.nodes,
            c.read,
            c.key,
            c.pass,
            c.fail,
            map_text(c.failures.iter())
        );
    }
    k.ok("every class holds a file", classes.values().all(|c| c.files > 0))
}
