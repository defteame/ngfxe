// SPDX-License-Identifier: MPL-2.0

//! The block and certificate headers read: a named block's name; a certificate's content by its
//! payload's first word ([`CertContent`]: the common header's fields, the security partitions' magics,
//! a PASUBTOC's names); and the TOC found by structure, the table whose entries land on the certificates.

use super::*;

impl BlockHeader {
    /// The name a named block carries (`0x2E`), read from `data` (the whole file).
    #[must_use]
    pub fn name(&self, data: &[u8]) -> Option<String> {
        let m = data.get(usize::try_from(self.middle.start).ok()?..usize::try_from(self.middle.end).ok()?)?;
        (m.len() == 12).then(|| asciiz(m))
    }
}

impl CertContent {
    /// A short name of the kind.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            CertContent::Common(_) => "common",
            CertContent::Keys => "keys",
            CertContent::PrimApp => "primapp",
            CertContent::PaPubKeys => "papubkeys",
            CertContent::PaSubToc(_) => "pasubtoc",
            CertContent::Other(_) => "other",
        }
    }
}

impl Common {
    fn of(p: &[u8]) -> Option<Common> {
        Some(Common {
            version: le_u32(p, 4)?,
            key_id: le_u32(p, 8)?,
            time: le_u32(p, 0x0C)?,
            start: le_u32(p, 0x1C)?,
            last: le_u32(p, 0x20)?,
            sha1: bytes_at(p, 0x24)?,
        })
    }
}

pub(super) fn cert_content(p: &[u8]) -> CertContent {
    match le_u32(p, 0) {
        Some(COMMON_MAGIC) => Common::of(p).map_or(CertContent::Other(COMMON_MAGIC), CertContent::Common),
        Some(KEYS_MAGIC) => CertContent::Keys,
        Some(PRIMAPP_MAGIC) => CertContent::PrimApp,
        Some(PAPUBKEYS_MAGIC) => CertContent::PaPubKeys,
        Some(w) => match toc_entries(p, 0, 256) {
            Some(e) if !e.is_empty() && e.iter().all(|x| x.name.starts_with("PA_")) => {
                CertContent::PaSubToc(e.into_iter().map(|x| x.name).collect())
            }
            _ => CertContent::Other(w),
        },
        None => CertContent::Other(0),
    }
}

/// Finds the TOC: a table of 32-byte entries at a record start whose entries land on the file's certificates
/// (flash `0x400` first).
pub(super) fn find_toc(p: &Phoenix, data: &[u8], certs: &[Cert]) -> Option<Toc> {
    let mut best: Option<Toc> = None;
    for (asic, v) in bb5_views(p) {
        let mut starts: Vec<u64> = alloc::vec![0x400];
        starts.extend(
            v.runs
                .iter()
                .map(|r| r.range.start.saturating_add(v.base))
                .filter(|a| a % 0x200 == 0),
        );
        starts.sort_unstable();
        starts.dedup();
        for a in starts {
            let b = v.read(data, a, 0x800);
            let Some(entries) = toc_entries(&b, a, 64) else {
                continue;
            };
            if entries.len() < 2 {
                continue;
            }
            let on_certs = entries
                .iter()
                .filter(|e| {
                    certs
                        .iter()
                        .any(|c| c.dev.asic == asic && u64::from(c.address) == e.address && c.name == e.name)
                })
                .count();
            if on_certs == 0 {
                continue;
            }
            if best.as_ref().is_none_or(|t| on_certs > t.on_certs) {
                let dev = certs
                    .iter()
                    .find(|c| c.dev.asic == asic)
                    .map_or_else(Dev::default, |c| c.dev);
                best = Some(Toc {
                    address: a,
                    dev,
                    entries,
                    on_certs,
                });
            }
        }
    }
    best
}
