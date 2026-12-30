// SPDX-License-Identifier: MPL-2.0

//! Whose signature the app's file carries: the certificates in its signing block (Android's *APK signature scheme* v2
//! and v3, <https://source.android.com/docs/security/features/apksigning/v3>). Android installs a newer version over an
//! older one only where both carry the same, so a release's file carries [`CERTIFICATE`]'s and no other. That a
//! signature fits the file is what `apksigner verify` says when it is made, and Android before it installs it.

use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_bytes::base64::unbase64;
use ngfxe_bytes::endian::{Cursor, le_u32, le_u64};

/// The certificate of the project's own key.
pub(crate) const CERTIFICATE: &str = "deploy/android/release.pem";

/// Where people are told its fingerprint.
#[cfg(test)]
const TOLD: &str = "docs/guide/running-ngfxe.md";

const V2: u32 = 0x7109_871A;
const V3: u32 = 0xF053_68C0;
const MAGIC: &[u8] = b"APK Sig Block 42";

/// What is wrong with the signatures of `apk`, a release's file.
pub(super) fn findings(root: &Path, apk: &[u8]) -> Result<Vec<String>> {
    let pem = std::fs::read_to_string(root.join(CERTIFICATE)).with_context(|| format!("cannot read {CERTIFICATE}"))?;
    let ours = certificate(&pem).with_context(|| format!("{CERTIFICATE} holds no certificate"))?;
    Ok(held(apk, &ours))
}

fn held(apk: &[u8], ours: &[u8]) -> Vec<String> {
    let Some(block) = block(apk) else {
        return vec!["the app's file is not signed".into()];
    };
    let mut out = Vec::new();
    for (id, name) in [(V2, "v2"), (V3, "v3")] {
        match value(block, id).map(signers) {
            None => out.push(format!("no signature of the scheme {name}")),
            Some(Some(s)) if s.len() == 1 && s[0].len() == 1 && s[0][0] == ours => {}
            Some(Some(s)) => out.push(format!(
                "the signature of the scheme {name} is not {CERTIFICATE}'s: it is of {}",
                s.iter()
                    .flatten()
                    .map(|c| fingerprint(c))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            Some(None) => out.push(format!("the signature of the scheme {name} does not read")),
        }
    }
    out
}

/// A certificate's DER bytes out of its PEM text.
fn certificate(pem: &str) -> Option<Vec<u8>> {
    let (_, rest) = pem.split_once("-----BEGIN CERTIFICATE-----")?;
    let (body, _) = rest.split_once("-----END CERTIFICATE-----")?;
    unbase64(body).filter(|der| !der.is_empty())
}

/// A certificate's SHA-256 as the tools print it: pairs of capital hexadecimal digits with colons.
fn fingerprint(der: &[u8]) -> String {
    let hex = ngfxe_digest::sha256_hex(der).to_string().to_uppercase();
    let pairs: Vec<&str> = (0..hex.len()).step_by(2).filter_map(|i| hex.get(i..i + 2)).collect();
    pairs.join(":")
}

/// The signing block's pairs of an identity and a value: they stand before the zip's central directory, between the
/// block's length, which is there twice, and its magic word.
fn block(apk: &[u8]) -> Option<&[u8]> {
    let end = apk.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let directory = usize::try_from(le_u32(apk, end + 16)?).ok()?;
    let before = apk.get(..directory)?.strip_suffix(MAGIC)?;
    let length = le_u64(before, before.len().checked_sub(8)?)?;
    let start = directory.checked_sub(usize::try_from(length).ok()?)?;
    (le_u64(apk, start.checked_sub(8)?)? == length).then(|| before.get(start..before.len() - 8))?
}

/// The value of the pair `id`.
fn value(block: &[u8], id: u32) -> Option<&[u8]> {
    let mut c = Cursor::new(block);
    while let Some(n) = c.le_u64() {
        let pair = c.take(usize::try_from(n).ok()?)?;
        if le_u32(pair, 0)? == id {
            return pair.get(4..);
        }
    }
    None
}

/// The certificates of each signer of a scheme's value.
fn signers(value: &[u8]) -> Option<Vec<Vec<&[u8]>>> {
    parts(counted(&mut Cursor::new(value))?)?
        .into_iter()
        .map(|signer| {
            let mut data = Cursor::new(counted(&mut Cursor::new(signer))?);
            counted(&mut data)?; // the digests of the file
            parts(counted(&mut data)?)
        })
        .collect()
}

/// The bytes behind a length of 32 bits.
fn counted<'a>(c: &mut Cursor<'a>) -> Option<&'a [u8]> {
    let n = c.le_u32()?;
    c.take(usize::try_from(n).ok()?)
}

/// What a sequence of such parts holds.
fn parts(bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let mut c = Cursor::new(bytes);
    let mut out = Vec::new();
    while c.remaining() > 0 {
        out.push(counted(&mut c)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len(bytes: &[u8]) -> Vec<u8> {
        let mut v = u32::try_from(bytes.len()).unwrap().to_le_bytes().to_vec();
        v.extend_from_slice(bytes);
        v
    }

    /// A scheme's value: a signer for each list of certificates.
    fn scheme(signers: &[&[&[u8]]]) -> Vec<u8> {
        let each: Vec<u8> = signers
            .iter()
            .flat_map(|certificates| {
                let list: Vec<u8> = certificates.iter().flat_map(|c| len(c)).collect();
                let data = [len(b"digests"), len(&list), len(b"")].concat();
                len(&[len(&data), len(b"signature")].concat())
            })
            .collect();
        len(&each)
    }

    /// A file with a signing block of `pairs`.
    fn signed(pairs: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (id, v) in pairs {
            body.extend(u64::try_from(v.len() + 4).unwrap().to_le_bytes());
            body.extend(id.to_le_bytes());
            body.extend(v);
        }
        let length = u64::try_from(body.len() + 8 + MAGIC.len()).unwrap().to_le_bytes();
        let mut apk = [b"entries".as_slice(), &length, &body, &length, MAGIC].concat();
        let directory = u32::try_from(apk.len()).unwrap().to_le_bytes();
        apk.extend([b"directory".as_slice(), b"PK\x05\x06", &[0; 12], &directory, &[0; 2]].concat());
        apk
    }

    #[test]
    fn a_release_carries_the_projects_certificate_and_no_other() {
        let ours: &[u8] = b"ours";
        let one = scheme(&[&[ours]]);
        let padding = (0x4272_6577, vec![0; 9]);
        assert_eq!(
            held(&signed(&[(V2, one.clone()), (V3, one.clone()), padding]), ours),
            Vec::<String>::new()
        );
        type Case<'a> = (&'a [(u32, Vec<u8>)], &'a str);
        let cases: [Case<'_>; 5] = [
            (&[(V2, one.clone())], "no signature of the scheme v3"),
            (&[(V3, one.clone())], "no signature of the scheme v2"),
            (
                &[(V2, one.clone()), (V3, scheme(&[&[b"theirs"]]))],
                "the scheme v3 is not deploy/android/release.pem's",
            ),
            (
                &[(V2, scheme(&[&[ours], &[b"theirs"]])), (V3, one.clone())],
                "the scheme v2 is not deploy/android/release.pem's",
            ),
            (
                &[(V2, vec![9, 0, 0, 0, 1]), (V3, one.clone())],
                "the scheme v2 does not read",
            ),
        ];
        for (pairs, words) in cases {
            let found = held(&signed(pairs), ours);
            assert_eq!(found.len(), 1, "{words}: {found:?}");
            assert!(found[0].contains(words), "{words}: {found:?}");
        }
        let mut w = ngfxe_zip::Writer::new(true);
        w.add("a", b"b", ngfxe_zip::DosTime::EARLIEST).unwrap();
        assert_eq!(held(&w.finish().unwrap(), ours), ["the app's file is not signed"]);
    }

    #[test]
    fn people_are_told_the_fingerprint_of_the_certificate() {
        let root = crate::util::tree::repo_root();
        let ours = certificate(&std::fs::read_to_string(root.join(CERTIFICATE)).unwrap()).unwrap();
        let told = std::fs::read_to_string(root.join(TOLD)).unwrap();
        assert!(
            told.contains(&fingerprint(&ours)),
            "{TOLD} lacks {}",
            fingerprint(&ours)
        );
    }
}
