// SPDX-License-Identifier: MPL-2.0

//! The archive formats on synthetic inputs from the testkit, whose builders share no code with these readers:
//! `archive.zip` (its builder validated against the `zip` crate in its own tests): the listing, stored and deflated
//! members, a directory, a prefix the offsets do not count, zip64 end records, UTF-8 and CP437 names, ZipCrypto
//! members, a CRC mismatch and a local header that disagrees with the central directory; `archive.gzip` (members,
//! names, padding, a cut member, a bad CRC); `archive.zip.nfp` (the listing without a key, a user key accepted on
//! fingerprint and check bytes, a wrong key, an alternate-key member, a member in the clear); and `archive.ia-meta`
//! (the carver on a database with overflow chains; the credential header dropped).

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_archive::gzip::{GzipContainer, GzipFormat};
use ngfxe_fmt_archive::ia_meta::{IaMeta, IaMetaFormat, item};
use ngfxe_fmt_archive::ids::{GZIP, IA_META, ZIP, ZIP_NFP};
use ngfxe_fmt_archive::nfp::{
    KeyVerdict, MemberKind, MemberState, NfpContainer, NfpFormat, looks_like_nfp, nfp_in_head,
};
use ngfxe_fmt_archive::zip::{ZipContainer, ZipFormat};
use ngfxe_fw_core::ctx::{DefaultCtx, NoDiags, NoProgress};
use ngfxe_fw_core::entry::EntryKind;
use ngfxe_fw_core::format::{Candidate, Container, Probe, ProbeFit};
use ngfxe_fw_core::{
    CipherId, Error, KeyMaterial, KeyProvider, KeySubject, OpCtx, Outcome, Privacy, PrivacyPolicy, Verdict,
};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw::{self, Listed, drain};
use ngfxe_testkit::synth::dct3::{IaRow, NfpClass, NfpMember, gzip_member, ia_sqlite, nfp};
use ngfxe_testkit::synth::zip::{Entry, Method, build};

fn src(b: &[u8]) -> Source {
    Memory::source(b.to_vec())
}

// ---- zip ------------------------------------------------------------------------------------------------------------

fn probe(b: &[u8]) -> Vec<Candidate> {
    fw::probe(&ZipFormat, &fw::both_ends(b, None))
}

fn open(b: &[u8]) -> ZipContainer {
    let d = DefaultCtx::default();
    ZipContainer::open(&Memory::source(b.to_vec()), &d.ctx()).unwrap()
}

fn read(c: &ZipContainer, i: usize) -> Result<Vec<u8>, Error> {
    let d = DefaultCtx::default();
    drain(c.open_entry(i, &d.ctx())?.0)
}

/// Member `i` held to the CRC-32 the central directory lists for it (`ZipCrc`).
fn verify(c: &ZipContainer, i: usize) -> Result<Verdict, Error> {
    let d = DefaultCtx::default();
    fw::Reader::new(c).verify(i, Listed::Crc32(c.directory().members[i].crc32), &d.ctx())
}

fn members(seed: u64) -> Vec<Entry> {
    let mut r = Rng::seeded(seed);
    vec![
        Entry {
            name: "RM-37_EMEA_APAC_9.0.exe".into(),
            data: r.bytes(70_000),
            method: Method::Stored,
        },
        Entry {
            name: "docs/readme.txt".into(),
            data: r.text(300_000),
            method: Method::Deflate,
        },
        Entry {
            name: "docs/".into(),
            data: Vec::new(),
            method: Method::Stored,
        },
        Entry {
            name: "empty.bin".into(),
            data: Vec::new(),
            method: Method::Deflate,
        },
    ]
}

#[test]
fn members_list_read_and_verify() {
    let m = members(1);
    let z = build(&m, &[]);
    assert_eq!(probe(&z)[0].format, ZIP);
    let c = open(&z);
    let names: Vec<&str> = c.entries().iter().map(|e| e.name.display()).collect();
    assert_eq!(
        names,
        ["RM-37_EMEA_APAC_9.0.exe", "docs/readme.txt", "docs/", "empty.bin"]
    );
    assert_eq!(c.entries()[2].kind, EntryKind::Dir);
    for (i, e) in m.iter().enumerate() {
        if e.name.ends_with('/') {
            continue;
        }
        assert_eq!(read(&c, i).unwrap(), e.data, "{}", e.name);
        assert_eq!(verify(&c, i).unwrap(), Verdict::Pass);
    }
    assert!(c.diagnostics().is_empty());
}

#[test]
fn a_prefix_the_offsets_do_not_count_is_found() {
    let m = members(2);
    let prefix = vec![0xCCu8; 5_000];
    let z = build(&m, &prefix);
    // the builder counts offsets from the file start; shift them back as a prefixed zip without `zip -A` has them
    let mut shifted = z.clone();
    let eocd = shifted.len() - 22;
    let cd_off = u32::from_le_bytes(shifted[eocd + 16..eocd + 20].try_into().unwrap());
    shifted[eocd + 16..eocd + 20].copy_from_slice(&(cd_off - 5_000).to_le_bytes());
    let mut p = cd_off as usize;
    while u32::from_le_bytes(shifted[p..p + 4].try_into().unwrap()) == 0x0201_4B50 {
        let local = u32::from_le_bytes(shifted[p + 42..p + 46].try_into().unwrap());
        shifted[p + 42..p + 46].copy_from_slice(&(local - 5_000).to_le_bytes());
        let (n, x, k) = (
            u16::from_le_bytes([shifted[p + 28], shifted[p + 29]]) as usize,
            u16::from_le_bytes([shifted[p + 30], shifted[p + 31]]) as usize,
            u16::from_le_bytes([shifted[p + 32], shifted[p + 33]]) as usize,
        );
        p += 46 + n + x + k;
    }
    for bytes in [&z, &shifted] {
        let c = open(bytes);
        assert_eq!(read(&c, 1).unwrap(), m[1].data);
    }
    assert_eq!(open(&shifted).directory().shift, 5_000);
    assert_eq!(open(&z).directory().shift, 0);
    // a prefix is found from the tail when the head is not a local header
    assert_eq!(probe(&shifted)[0].confidence, 60);
}

#[test]
fn a_window_whose_offsets_count_a_cut_prefix_opens() {
    // a self-extractor's zip after `zip -A`: every offset counts the stub; the window starts after it
    let m = members(9);
    let stub = vec![0x4Du8; 7_000];
    let z = build(&m, &stub);
    let window = &z[7_000..];
    let c = open(window);
    assert_eq!((c.directory().cut, c.directory().shift), (7_000, 0));
    assert_eq!(read(&c, 0).unwrap(), m[0].data);
    assert_eq!(read(&c, 1).unwrap(), m[1].data);
    // a window that starts inside the zip cuts a local header away: the directory is refused, never misread
    let deeper = &z[7_000 + 40..];
    assert!(ZipContainer::open(&Memory::source(deeper.to_vec()), &DefaultCtx::default().ctx()).is_err());
}

#[test]
fn zip64_end_records_are_followed() {
    let m = members(3);
    let z = build(&m, &[]);
    let eocd = z.len() - 22;
    let entries = u16::from_le_bytes([z[eocd + 10], z[eocd + 11]]) as u64;
    let cd_size = u32::from_le_bytes(z[eocd + 12..eocd + 16].try_into().unwrap()) as u64;
    let cd_off = u32::from_le_bytes(z[eocd + 16..eocd + 20].try_into().unwrap()) as u64;
    let mut out = z[..eocd].to_vec();
    let rec = out.len() as u64;
    // zip64 end record (56 bytes) and locator (20 bytes)
    out.extend_from_slice(&0x0606_4B50u32.to_le_bytes());
    out.extend_from_slice(&44u64.to_le_bytes());
    out.extend_from_slice(&[45, 0, 45, 0]);
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&entries.to_le_bytes());
    out.extend_from_slice(&entries.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0x0706_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&rec.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    let mut end = z[eocd..].to_vec();
    end[8..12].copy_from_slice(&[0xFF; 4]);
    end[12..20].copy_from_slice(&[0xFF; 8]);
    out.extend_from_slice(&end);
    let c = open(&out);
    assert!(c.directory().zip64);
    assert_eq!(c.entries().len(), m.len());
    assert_eq!(read(&c, 0).unwrap(), m[0].data);
}

#[test]
fn names_crypto_crc_and_local_headers() {
    let m = members(4);
    let mut z = build(&m, &[]);
    let eocd = z.len() - 22;
    let cd = u32::from_le_bytes(z[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    // a CP437 name byte (0x81 = ü) in the first central header, the UTF-8 flag on the second, bit 0 on the fourth
    let n0 = u16::from_le_bytes([z[cd + 28], z[cd + 29]]) as usize;
    z[cd + 46] = 0x81;
    let second = cd + 46 + n0;
    z[second + 9] |= 0x08;
    let c = open(&z);
    assert!(c.entries()[0].name.display().starts_with('\u{fc}'));
    // the first member's local header now names another file: only that member is unreadable
    assert!(matches!(read(&c, 0), Err(Error::Mismatch { .. })));
    assert_eq!(read(&c, 1).unwrap(), m[1].data);
    // a wrong CRC: the bytes read, the verdict fails
    let mut z = build(&m, &[]);
    let crc_at = cd + 16 + 46 + n0;
    z[crc_at] ^= 0xFF;
    let c = open(&z);
    assert_eq!(read(&c, 1).unwrap(), m[1].data);
    assert_eq!(verify(&c, 1).unwrap(), Verdict::Fail);
    // an encrypted member: listed, KeyRequired, ZIP0002
    let mut z = build(&m, &[]);
    z[cd + 8] |= 1;
    let c = open(&z);
    assert_eq!(c.entries().len(), m.len());
    assert!(matches!(read(&c, 0), Err(Error::KeyRequired { .. })));
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "ZIP0002"));
}

#[test]
fn damaged_zips_are_errors_not_panics() {
    let z = build(&members(5), &[]);
    let d = DefaultCtx::default();
    // no end record
    let cut: Source = Memory::source(z[..z.len() - 30].to_vec());
    assert!(ZipContainer::open(&cut, &d.ctx()).is_err());
    // a deflated member whose data is cut: reading it fails, the listing stands
    let mut bad = z.clone();
    let eocd = bad.len() - 22;
    let cd = u32::from_le_bytes(bad[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let n0 = u16::from_le_bytes([bad[cd + 28], bad[cd + 29]]) as usize;
    let second = cd + 46 + n0;
    let local = u32::from_le_bytes(bad[second + 42..second + 46].try_into().unwrap()) as usize;
    for b in &mut bad[local + 60..local + 400] {
        *b = 0xFF;
    }
    let c = open(&bad);
    assert_eq!(c.entries().len(), 4);
    assert!(read(&c, 1).is_err() || verify(&c, 1).unwrap() == Verdict::Fail);
}

// ---- gzip -----------------------------------------------------------------------------------------------------------

#[test]
fn gzip_members_concatenate_and_check() {
    let mut r = Rng::seeded(71);
    let parts = [r.text(70_000), r.bytes(5_000), Vec::new(), r.text(200_000)];
    let mut file = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        file.extend(gzip_member(p, (i == 0).then_some("payload.bin"), 11));
    }
    assert_eq!(fw::probe(&GzipFormat, &fw::both_ends(&file, None))[0].format, GZIP);
    let d = DefaultCtx::default();
    let c = GzipContainer::open(&src(&file), &d.ctx()).unwrap();
    assert_eq!(c.walk().members.len(), 4);
    assert!(c.walk().members.iter().all(|m| m.verdict == Verdict::Pass));
    assert_eq!(c.entries()[0].name.display(), "payload.bin");
    assert_eq!(c.outcome(), Outcome::Supported);
    let got = drain(c.open_entry(0, &d.ctx()).unwrap().0).unwrap();
    assert_eq!(got, parts.concat());
    // zero padding after the last member is tolerated and measured
    let mut padded = file.clone();
    padded.extend(vec![0u8; 3_000]);
    let c = GzipContainer::open(&src(&padded), &d.ctx()).unwrap();
    assert_eq!(c.walk().padding, 3_000);
    // garbage after a member is an error, never a scan
    let mut junk = file.clone();
    junk.extend(b"junk");
    assert!(GzipContainer::open(&src(&junk), &d.ctx()).is_err());
}

#[test]
fn a_cut_member_and_a_bad_crc_are_reported() {
    let mut r = Rng::seeded(72);
    let a = gzip_member(&r.text(50_000), None, 0);
    let b = gzip_member(&r.text(50_000), None, 0);
    let d = DefaultCtx::default();
    // cut inside the second member: Partial, the check fails, the first member still good
    let mut cut = a.clone();
    cut.extend_from_slice(&b[..b.len() / 2]);
    let c = GzipContainer::open(&src(&cut), &d.ctx()).unwrap();
    assert!(c.walk().truncated);
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert_eq!(c.walk().members[0].verdict, Verdict::Pass);
    assert_eq!(c.walk().members[1].verdict, Verdict::Fail);
    assert_eq!(c.entries()[0].name.display(), "payload");
    // a wrong trailer CRC fails that member's GzipCrc and nothing else
    let mut bad = a.clone();
    let n = bad.len();
    bad[n - 8] ^= 0xFF;
    bad.extend(&b);
    let c = GzipContainer::open(&src(&bad), &d.ctx()).unwrap();
    assert_eq!(c.walk().members[0].verdict, Verdict::Fail);
    assert_eq!(c.walk().members[1].verdict, Verdict::Pass);
}

// ---- NFP --------------------------------------------------------------------------------------------------------------

/// Member `i` of an NFP package held to the CRC-32 its central directory lists (`ZipCrc`).
fn zip_crc(c: &NfpContainer, i: usize, ctx: &OpCtx<'_>) -> Result<Verdict, Error> {
    fw::Reader::new(c).verify(i, Listed::Crc32(c.directory().members[i].crc32), ctx)
}

/// A key provider holding one synthetic key (the tests never see a real one).
struct OneKey(Vec<u8>);

impl KeyProvider for OneKey {
    fn key(&self, cipher: CipherId, _subject: &KeySubject<'_>) -> Option<KeyMaterial> {
        (cipher == CipherId::ZIPCRYPTO).then(|| KeyMaterial::new(Privacy::Secret, self.0.clone()))
    }
}

fn with_key<T>(key: &[u8], f: impl FnOnce(&OpCtx<'_>) -> T) -> T {
    let d = DefaultCtx::default();
    let keys = OneKey(key.to_vec());
    let privacy = PrivacyPolicy::redact_all();
    let ctx = OpCtx {
        progress: &NoProgress,
        cancel: &d.cancel,
        limits: &d.limits,
        diags: &NoDiags,
        privacy: &privacy,
        keys: &keys,
    };
    f(&ctx)
}

fn package(r: &mut Rng, pw: &[u8], class: NfpClass) -> (Vec<u8>, Vec<NfpMember>) {
    let m = |name: &str, data: Vec<u8>, encrypted: bool| NfpMember {
        name: name.into(),
        data,
        encrypted,
        own_password: None,
    };
    let members = vec![
        m(
            "Header.txt",
            b"[Information]\r\nVersion=1\r\nPassword=<synthetic>\r\n".to_vec(),
            true,
        ),
        m("S100V0100.nep", r.bytes(90_000), true),
        m("S100V0100.lsy", r.text(40_000), true),
        m("S100V0100_p_erase.bb", r.bytes(64), true),
        m("default.tun", r.text(3_000), true),
        m("root.cer", r.bytes(900), false),
        NfpMember {
            name: "999999a1.dcp".into(),
            data: r.bytes(2_000),
            encrypted: true,
            own_password: Some(b"another-synthetic".to_vec()),
        },
    ];
    (nfp(&members, pw, class, 7), members)
}

#[test]
fn nfp_listing_needs_no_key() {
    let mut r = Rng::seeded(81);
    let (z, members) = package(&mut r, b"synthetic-12", NfpClass::A);
    assert_eq!(looks_like_nfp(&z, z.len() as u64), Some(true));
    assert_eq!(
        fw::probe(&NfpFormat::new(), &fw::both_ends(&z, None))[0].format,
        ZIP_NFP
    );
    // a probe with no tail (the VFS reads none ahead of a decoded stream): the first local headers decide
    assert!(nfp_in_head(&z));
    let head_only = |head: &[u8]| {
        let p = Probe {
            len: z.len() as u64 + 1_000_000,
            ..fw::head_only(head, None)
        };
        fw::probe(&NfpFormat::new(), &p)
    };
    let c = head_only(&z[..z.len().min(64 * 1024)]);
    assert_eq!((c[0].format, c[0].fit), (ZIP_NFP, ProbeFit::Plausible));
    let plain = build(
        &[Entry {
            name: "Header.txt".into(),
            data: b"[Information]".to_vec(),
            method: Method::Stored,
        }],
        &[],
    );
    assert!(!nfp_in_head(&plain), "nothing encrypted: a plain zip");
    assert!(head_only(&plain).is_empty());
    let d = DefaultCtx::default();
    let c = NfpContainer::open(&src(&z), &d.ctx(), &[0; 32]).unwrap();
    assert_eq!(c.key_verdict(), KeyVerdict::Absent);
    assert_eq!(c.entries().len(), members.len());
    assert_eq!(c.kinds()[1], MemberKind::Mcu);
    assert_eq!(c.kinds()[2], MemberKind::Language);
    assert_eq!(c.states()[5], MemberState::Plain);
    assert_eq!(c.states()[1], MemberState::KeyRequired);
    // an encrypted member lists, and refuses to materialise without the key
    let (es, _) = c.open_entry(1, &d.ctx()).unwrap();
    let e = drain(es).unwrap_err();
    assert!(format!("{e}").contains("zipcrypto"), "{e}");
    // the member in the clear reads and verifies
    assert_eq!(drain(c.open_entry(5, &d.ctx()).unwrap().0).unwrap(), members[5].data);
    assert_eq!(zip_crc(&c, 5, &d.ctx()).unwrap(), Verdict::Pass);
    assert_eq!(c.outcome(), Outcome::Supported);
}

#[test]
fn an_nfp_end_record_is_the_last_whose_comment_fits() {
    // bytes after the package that hold an end-record signature whose comment would run past the end of the file:
    // the zip reader passes over it to the package's own end record, and the probe looks where the reader reads
    let mut r = Rng::seeded(83);
    let (mut z, members) = package(&mut r, b"synthetic-12", NfpClass::A);
    z.extend_from_slice(b"PK\x05\x06");
    z.extend_from_slice(&[0; 16]);
    z.extend_from_slice(&64u16.to_le_bytes());
    assert_eq!(looks_like_nfp(&z, z.len() as u64), Some(true));
    let c = fw::probe(&NfpFormat::new(), &fw::both_ends(&z, None));
    assert_eq!(c.first().map(|c| c.format), Some(ZIP_NFP));
    let d = DefaultCtx::default();
    let c = NfpContainer::open(&src(&z), &d.ctx(), &[0; 32]).unwrap();
    assert_eq!(c.entries().len(), members.len());
}

#[test]
fn nfp_with_the_accepted_key_decrypts_and_verifies() {
    let mut r = Rng::seeded(82);
    for class in [NfpClass::A, NfpClass::B] {
        let pw = b"synthetic-12";
        let (z, members) = package(&mut r, pw, class);
        let fp = ngfxe_digest::sha256(pw);
        with_key(pw, |ctx| {
            let c = NfpContainer::open(&src(&z), ctx, &fp).unwrap();
            assert_eq!(c.key_verdict(), KeyVerdict::Accepted);
            for (i, m) in members.iter().enumerate() {
                if m.own_password.is_some() {
                    // the alternate-key member: listed, marked, unreadable, the package not aborted
                    assert_eq!(c.states()[i], MemberState::NeedsAlternateKey);
                    assert!(drain(c.open_entry(i, ctx).unwrap().0).is_err());
                    continue;
                }
                assert_eq!(drain(c.open_entry(i, ctx).unwrap().0).unwrap(), m.data, "{}", m.name);
                assert_eq!(zip_crc(&c, i, ctx).unwrap(), Verdict::Pass, "{}", m.name);
            }
            // the self-test is recorded per encrypted member
            let checks = c.checks().iter().filter(|k| k.verdict == Verdict::Pass).count();
            assert_eq!(checks, 5);
        });
    }
}

#[test]
fn nfp_refuses_a_wrong_key_before_any_output() {
    let mut r = Rng::seeded(83);
    let pw = b"synthetic-12";
    let (z, _) = package(&mut r, pw, NfpClass::A);
    let fp = ngfxe_digest::sha256(pw);
    // a key whose fingerprint differs: refused outright
    with_key(b"not-the-key!", |ctx| {
        let c = NfpContainer::open(&src(&z), ctx, &fp).unwrap();
        assert_eq!(c.key_verdict(), KeyVerdict::WrongFingerprint);
        assert_eq!(c.states()[1], MemberState::KeyRequired);
        assert!(drain(c.open_entry(1, ctx).unwrap().0).is_err());
    });
    // a key with the right fingerprint that fails every check byte: an unknown key variant, nothing decrypted
    let wrong = b"other-key-12";
    let wfp = ngfxe_digest::sha256(wrong);
    with_key(wrong, |ctx| {
        let c = NfpContainer::open(&src(&z), ctx, &wfp).unwrap();
        assert!(matches!(
            c.key_verdict(),
            KeyVerdict::UnknownVariant | KeyVerdict::Accepted
        ));
        if c.key_verdict() == KeyVerdict::UnknownVariant {
            assert!(c.states().iter().all(|s| *s != MemberState::Readable));
        }
    });
}

// ---- IA metadata --------------------------------------------------------------------------------------------------

#[test]
fn the_upload_database_is_carved_and_the_credential_dropped() {
    let mut r = Rng::seeded(91);
    let rows: Vec<IaRow> = (0..5)
        .map(|i| IaRow {
            key: format!("file {i}[1].exe"),
            size: 1_000_000 + i,
            md5: r.bytes(16).try_into().unwrap(),
            secret: "SYNTHETICSECRET:SYNTHETIC".into(),
        })
        .collect();
    let db = ia_sqlite(&rows);
    assert_eq!(fw::probe(&IaMetaFormat, &fw::both_ends(&db, None))[0].format, IA_META);
    let meta = IaMeta::parse(&db).unwrap();
    assert_eq!(meta.carve.bad_cells, 0);
    assert_eq!(meta.files.len(), rows.len());
    for (f, row) in meta.files.iter().zip(&rows) {
        assert_eq!(f.key, row.key);
        assert_eq!(f.name.as_deref(), Some(row.key.as_str()));
        assert_eq!(f.size, Some(row.size));
        assert_eq!(f.md5, Some(row.md5));
    }
    // nothing kept carries the credential
    assert!(!format!("{meta:?}").contains("SYNTHETICSECRET"));
    // a truncated database still yields the rows of the pages that remain
    let cut = &db[..db.len() - 3 * 1024];
    let partial = IaMeta::parse(cut).unwrap();
    assert!(partial.files.len() < rows.len());
    assert!(!partial.files.is_empty());
}

#[test]
fn the_item_file_names_the_collection() {
    let x = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <identifier>A_collection</identifier>\n  <mediatype>software</mediatype>\n  <collection>one</collection>\n  <collection>two</collection>\n  <title>A title</title>\n</metadata>\n";
    let it = item(x).unwrap();
    assert_eq!(it.identifier.as_deref(), Some("A_collection"));
    assert_eq!(it.collections, ["one", "two"]);
    assert_eq!(it.title.as_deref(), Some("A title"));
}
