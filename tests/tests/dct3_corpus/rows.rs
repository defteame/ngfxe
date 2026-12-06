// SPDX-License-Identifier: MPL-2.0

//! The goldens' rows: each file's walk, its images (identity, and agreement with the name, the package's MCU release
//! and its market INI) and its NFP packages.

use super::*;

/// The designators a flash file's name may start with (`nsm3_5.310` → `NSM-3`; `nsm3d_…` → `NSM-3D` or `NSM-3`;
/// `NHM6NX04.160` → `NHM-6N` or `NHM-6`): the prefix, one to three digits, with and without one letter after them.
fn name_designators(name: &str) -> Vec<String> {
    let b = name.as_bytes();
    let letters = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    if letters == 0 {
        return Vec::new();
    }
    let sep = usize::from(matches!(b.get(letters), Some(b'-' | b'_')));
    let digits = b[letters + sep..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut out = Vec::new();
    for d in (1..=digits.min(3)).rev() {
        let end = letters + sep + d;
        let suffix = usize::from(b.get(end).is_some_and(u8::is_ascii_alphabetic));
        for n in [end + suffix, end] {
            if let Some(x) = normalise(&name[..n]).map(String::from)
                && !out.contains(&x)
            {
                out.push(x);
            }
        }
    }
    out
}

fn agree(a: Option<&str>, b: &[&str]) -> &'static str {
    match a {
        Some(x) if b.iter().any(|y| x.eq_ignore_ascii_case(y)) => "=",
        Some(_) if !b.is_empty() => "≠",
        _ => "-",
    }
}

/// The image rows of one file: identity, and agreement with the name, the package's MCU release and its market INI.
pub(super) fn image_rows(file: &str, w: &Walk) -> Vec<String> {
    let mcus: Vec<(String, String, String)> = w
        .images
        .iter()
        .filter(|i| i.kind() == "mcu")
        .filter_map(Image::vdp)
        .collect();
    w.images
        .iter()
        .map(|i| {
            let vdp = i.vdp();
            let product = vdp.as_ref().map(|v| v.2.clone());
            let named = name_designators(leaf(&i.path));
            let named: Vec<&str> = named.iter().map(String::as_str).collect();
            let name = agree(product.as_deref(), &named);
            // a language pack's banner names its MCU release; an MCU image is its own
            let pkg = match (&vdp, i.kind()) {
                (Some(v), "ppm") if !mcus.is_empty() => {
                    if mcus.iter().any(|m| m.0 == v.0 && m.2 == v.2) {
                        "="
                    } else {
                        "≠"
                    }
                }
                _ => "-",
            };
            // the market INIs of the package: one naming this file, else any, by product
            let ini_named = w.markets.iter().find(|(_, m)| {
                m.image_file
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case(leaf(&i.path)))
                    || m.ppm_files().iter().any(|f| f.eq_ignore_ascii_case(leaf(&i.path)))
            });
            let ini_product: Vec<&str> = ini_named.map(|(_, m)| m.product.as_str()).into_iter().collect();
            let ini = agree(product.as_deref(), &ini_product);
            let (found, letter, fwid) = match &i.id {
                Some(Identity::Mcu(v)) => (
                    match v.found {
                        Found::Fixed => format!("{:#x}", v.offset),
                        Found::Searched => format!("search:{:#x}", v.offset),
                    },
                    "-".to_owned(),
                    format!("{:08x}", v.fw_id()),
                ),
                Some(Identity::Ppm { offset, header }) => {
                    (format!("ppm:{offset:#x}"), header.letter.clone(), "-".to_owned())
                }
                None => ("-".to_owned(), "-".to_owned(), "-".to_owned()),
            };
            let (v, d, p) = vdp.unwrap_or_else(|| ("-".into(), "-".into(), "-".into()));
            [
                file.to_owned(),
                within(file, &i.path),
                i.source.to_owned(),
                i.name_role.clone(),
                i.blocks.to_string(),
                i.streams.to_string(),
                format!("{:#x}..{:#x}", i.extent.0, i.extent.1),
                i.sha.clone(),
                i.kind().to_owned(),
                found,
                v,
                d,
                p,
                letter,
                fwid,
                name.to_owned(),
                pkg.to_owned(),
                ini.to_owned(),
            ]
            .join("\t")
        })
        .collect()
}

pub(super) fn map_text<K: std::fmt::Display, V: std::fmt::Display>(m: impl IntoIterator<Item = (K, V)>) -> String {
    let v: Vec<String> = m.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
    if v.is_empty() { "-".to_owned() } else { v.join(",") }
}

pub(super) fn file_row(file: &str, size: u64, md5: &[u8; 16], w: &Walk) -> String {
    let checks = map_text(w.checks.iter().map(|(k, (p, f))| (k, format!("{p}/{f}"))));
    [
        file.to_owned(),
        size.to_string(),
        Hex(md5).to_string(),
        w.root.clone().unwrap_or_else(|| "-".to_owned()),
        w.nodes.to_string(),
        w.read.to_string(),
        w.key_required.to_string(),
        checks,
        map_text(w.formats.iter()),
        map_text(w.outcomes.iter()),
        map_text(w.failures.iter()),
        map_text(w.diags.iter()),
    ]
    .join("\t")
}

pub(super) fn nfp_rows(file: &str, w: &Walk) -> Vec<String> {
    w.nfp
        .iter()
        .map(|n| {
            [
                file.to_owned(),
                within(file, &n.path),
                n.members.to_string(),
                n.encrypted.to_string(),
                map_text(n.kinds.iter()),
                n.names.clone(),
            ]
            .join("\t")
        })
        .collect()
}
