// SPDX-License-Identifier: MPL-2.0

//! `catalog withdraw <picture>… [--with-variants]`: a picture taken down. Each picture is a display copy by its path in
//! the pictures' folder, `<generation>/<folder>/<file>.webp`; the file and its record go.
//!
//! - A lead withdrawn: the folder's next picture becomes the lead (renamed `<generation>/<folder>/lead.webp`, its bytes
//!   kept: at most 800 px, so within the lead's cap) and its entry moves first.
//! - A folder left with no picture of its own while variants show its pictures (`same_as`): refused, naming them, or
//!   with `--with-variants` their `same_as` entries go too.
//!
//! The generated files are then written again (`gen`) and the data checked.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ngfxe_host::files;

use crate::photos;
use crate::report::Report;
use crate::schema;
use crate::yaml::{self, Value};

/// A product folder's facts as read: its path from the root and its document.
struct Facts {
    rel: String,
    doc: Value,
}

fn read(root: &Path, rel: &str) -> Result<Facts> {
    let text = std::fs::read_to_string(root.join(rel)).with_context(|| format!("cannot read {rel}"))?;
    let doc = yaml::parse(&text).map_err(|e| anyhow::anyhow!("{rel}: {e}"))?;
    Ok(Facts {
        rel: rel.to_owned(),
        doc,
    })
}

fn photos_mut(doc: &mut Value) -> Option<&mut Vec<Value>> {
    let Value::Map(m) = doc else { return None };
    match m.iter_mut().find(|(k, _)| k == "photos").map(|(_, v)| v) {
        Some(Value::Seq(list)) => Some(list),
        _ => None,
    }
}

fn set(entry: &mut Value, key: &str, x: Value) {
    if let Value::Map(m) = entry
        && let Some(slot) = m.iter_mut().find(|(k, _)| k == key)
    {
        slot.1 = x;
    }
}

/// Every product folder's `facts.yaml`, from the root.
fn all_facts(root: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for g in crate::GENERATIONS {
        let dir = root.join(crate::ROOT).join(g);
        let mut v: Vec<String> = std::fs::read_dir(&dir)
            .with_context(|| format!("cannot list {}", dir.display()))?
            .filter_map(Result::ok)
            .filter(|e| e.path().join("facts.yaml").is_file())
            .map(|e| format!("{}/{g}/{}/facts.yaml", crate::ROOT, e.file_name().to_string_lossy()))
            .collect();
        v.sort();
        out.extend(v);
    }
    Ok(out)
}

/// `catalog withdraw`: the pictures taken down from `images`, the pictures' folder, and their records from the facts
/// under `root`, the generated files written again; the report of what was done and the facts' check after it.
///
/// # Errors
/// A path is not a recorded picture, variants show a folder's last picture without `--with-variants`, or a file cannot
/// be read or written.
pub fn withdraw(root: &Path, images: &Path, paths: &[String], with_variants: bool) -> Result<Vec<Report>> {
    let mut r = Report::new("withdraw");
    let mut changed: BTreeMap<String, Facts> = BTreeMap::new();
    let mut deletes = Vec::new();
    let mut renames = Vec::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
            bail!("{path}: not a picture (`<generation>/<folder>/<file>.webp`, its path in the pictures' folder)");
        }
        let folder = parts[..2].join("/");
        let rel = format!("{}/{folder}/facts.yaml", crate::ROOT);
        if !changed.contains_key(&rel) {
            changed.insert(rel.clone(), read(root, &rel)?);
        }
        let facts = changed.get_mut(&rel).expect("read");
        let list = photos_mut(&mut facts.doc).with_context(|| format!("{rel}: no `photos`"))?;
        let i = list
            .iter()
            .position(|e| e.text("file") == path)
            .with_context(|| format!("{path}: no entry of {rel} names it"))?;
        list.remove(i);
        deletes.push(path.clone());
        r.note(format!("{path}: withdrawn"));
        if i == 0
            && let Some(next) = list.iter().position(|e| e.get("file").is_some())
        {
            let mut entry = list.remove(next);
            let from = entry.text("file").to_owned();
            let lead = format!("{folder}/{}.{}", photos::LEAD, photos::SHOWN);
            set(&mut entry, "file", Value::Str(lead.clone()));
            list.insert(0, entry);
            renames.push((from.clone(), lead.clone()));
            r.note(format!("{from}: the lead now, as {lead}"));
        }
    }
    // a folder left with no picture of its own, which variants show
    let mut taken_out = Vec::new();
    for (rel, facts) in &changed {
        let own = facts
            .doc
            .get("photos")
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .any(|e| e.get("file").is_some());
        if own {
            continue;
        }
        let designator = facts
            .doc
            .at(&["summary", "designator"])
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut variants = Vec::new();
        for other in all_facts(root)? {
            if changed.contains_key(&other) {
                continue;
            }
            let o = read(root, &other)?;
            if o.doc
                .get("photos")
                .map(Value::items)
                .unwrap_or_default()
                .iter()
                .any(|e| e.text("same_as") == designator)
            {
                variants.push(o);
            }
        }
        if variants.is_empty() {
            continue;
        }
        let names: Vec<&str> = variants
            .iter()
            .map(|v| {
                v.doc
                    .at(&["summary", "designator"])
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            })
            .collect();
        if !with_variants {
            bail!(
                "{rel}: no picture of its own is left, and {} show its pictures (`same_as`): withdraw with \
                 --with-variants to take their entries out too",
                names.join(", ")
            );
        }
        for mut v in variants {
            if let Some(list) = photos_mut(&mut v.doc) {
                list.retain(|e| e.text("same_as") != designator);
            }
            r.note(format!("{}: its `same_as: {designator}` entry taken out", v.rel));
            taken_out.push(v);
        }
    }
    for v in taken_out {
        changed.insert(v.rel.clone(), v);
    }
    for f in changed.values() {
        let doc = schema::canonical(&f.doc, schema::FACTS);
        let path = root.join(&f.rel);
        files::write_atomic(&path, &files::sibling(&path, ".tmp"), yaml::emit(&doc).as_bytes())?;
    }
    for path in &deletes {
        std::fs::remove_file(images.join(path)).with_context(|| format!("cannot delete {path}"))?;
    }
    for (from, to) in &renames {
        std::fs::rename(images.join(from), images.join(to)).with_context(|| format!("cannot rename {from}"))?;
    }
    Ok(vec![
        r,
        crate::run(root, images, false)?,
        crate::run(root, images, true)?,
    ])
}
