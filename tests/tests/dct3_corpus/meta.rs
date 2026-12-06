// SPDX-License-Identifier: MPL-2.0

//! The collection's metadata: each data file's size and MD5, the listing, the metadata trial.

use super::*;

pub(super) fn meta(c: &Corpus) -> Result<Meta, String> {
    let db = c.read(META_DB).map_err(|e| format!("{META_DB}: {e}"))?;
    let m = IaMeta::parse(&db).map_err(|e| format!("{META_DB}: {e}"))?;
    let mut out = BTreeMap::new();
    for f in &m.files {
        if let (Some(n), Some(s), Some(h)) = (&f.name, f.size, f.md5) {
            out.insert(n.clone(), (s, h));
        }
    }
    Ok(Meta(out))
}

/// The root's files, sorted.
pub(super) fn listing(c: &Corpus) -> Result<Vec<String>, String> {
    let mut v: Vec<String> = std::fs::read_dir(c.path(""))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    v.sort();
    Ok(v)
}

pub(super) fn metadata(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let db = c.read(META_DB).map_err(fail)?;
    let m = IaMeta::parse(&db).map_err(fail)?;
    k.eq("the carver's damaged cells", m.carve.bad_cells, 0)?;
    let files = listing(c).map_err(fail)?;
    let data: Vec<&String> = files.iter().filter(|f| *f != META_DB && *f != META_XML).collect();
    k.eq("the root's files", files.len(), 316)?;
    k.eq("the database's file rows", m.files.len(), data.len())?;
    for f in &data {
        let row = m.file(f).ok_or_else(|| fail(format!("{f}: no metadata row")))?;
        let len = std::fs::metadata(c.path(f)).map_err(fail)?.len();
        k.eq(&format!("{f}: size"), row.size, Some(len))?;
        k.ok(&format!("{f}: an MD5"), row.md5.is_some())?;
    }
    // the rows keep only file names, sizes, digests and dates: the upload credentials are never read into them
    let shown = format!("{:?}", m.files);
    k.ok(
        "no credential in the rows",
        !shown.to_ascii_lowercase().contains("authorization"),
    )?;
    let it = item(&c.read(META_XML).map_err(fail)?).map_err(fail)?;
    k.ok(
        "the item has an identifier",
        it.identifier.as_deref().is_some_and(|s| !s.is_empty()),
    )?;
    k.eq("the item's media type", it.mediatype.as_deref(), Some("software"))?;
    Ok(())
}
