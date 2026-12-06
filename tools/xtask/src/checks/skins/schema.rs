// SPDX-License-Identifier: MPL-2.0

//! `skins schema` (the fast tier's step `check-skin-schema`): the skin format's JSON Schema
//! (`schemas/ngfxe.skin-5.schema.json`) held to `ngfxe-skin`'s reader, the one definition, from the Rust side — the
//! schema a 2020-12 schema of its own `$id`, its root the package, every `$ref` naming one of its `$defs` and every
//! `$defs` entry named, its package's `schema` the reader's; every built-in package's manifest
//! (`modules/ngfxe-assets/skins/<id>/skin.json`) and every `ngfxe.skin/5` manifest among the reader's fixtures read; the
//! fixtures' refused packages (`tests/fixtures/v5/refused.json`: a base and its cases, each the base with one change)
//! the base read and each case refused in the words it names. That the schema takes each of the same manifests and
//! refuses each case with the error it names is held by a JSON Schema validator in the web core's tests
//! (`src/emulator/libs/app/ngfxe-core/test/skin-5.test.ts`); that its objects name the reader's own fields, by the
//! reader's unit test. And the format's page (`docs/formats/skin.md`) held to the schema: each object of the schema a
//! table of the page, marked `<!-- schema: NAME … -->` before it, whose rows are exactly the fields of the objects it
//! names, and the page naming the schema's file and its identity (`$id`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ngfxe_skin::v5::{Folder, MANIFEST, Package, SCHEMA};
use serde_json::Value;

use crate::util::report::Report;

/// The schema, from the workspace's root.
pub(crate) const SCHEMA_FILE: &str = "schemas/ngfxe.skin-5.schema.json";

/// The schema's `$id`, its identity: the registry schema's form, the address ngfxe's site serves its schemas at
/// (`/schemas/`, where the landing site's build copies them).
pub(crate) const SCHEMA_ID: &str = "https://ngfxe.com/schemas/ngfxe.skin-5.schema.json";

/// The reader's fixtures, from the workspace's root.
pub(crate) const FIXTURES: &str = "src/emulator/libs/app/ngfxe-skin/tests/fixtures";

/// The refused packages, in [`FIXTURES`].
pub(crate) const REFUSED: &str = "v5/refused.json";

/// The format's page, from the workspace's root.
pub(crate) const PAGE: &str = "docs/formats/skin.md";

/// `cargo xtask skins schema`.
///
/// # Errors
/// The schema, a built-in package's manifest or a fixture cannot be read.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-skin-schema");
    let text = std::fs::read_to_string(root.join(SCHEMA_FILE)).with_context(|| SCHEMA_FILE.to_owned())?;
    let page = std::fs::read_to_string(root.join(PAGE)).with_context(|| PAGE.to_owned())?;
    match serde_json::from_str::<Value>(&text) {
        Err(e) => r.fail(format!("{SCHEMA_FILE}: not JSON: {e}")),
        Ok(schema) => {
            for f in schema_findings(&schema) {
                r.fail(format!("{SCHEMA_FILE}: {f}"));
            }
            for f in page_findings(&page, &schema) {
                r.fail(format!("{PAGE}: {f}"));
            }
        }
    }
    // the built-in packages' manifests, read by the skin crate's opener
    let mut built_in = 0;
    let dir = root.join(super::DIR);
    let mut ids: Vec<_> = std::fs::read_dir(&dir)
        .with_context(|| super::DIR.to_owned())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST).is_file())
        .collect();
    ids.sort();
    for p in ids {
        let at = p.join(MANIFEST);
        let bytes = std::fs::read(&at).with_context(|| at.display().to_string())?;
        if let Err(e) = Folder::from_files(vec![(MANIFEST.to_owned(), bytes)]) {
            r.fail(format!("{}: {e}", rel(root, &at)));
        }
        built_in += 1;
    }
    // the fixtures' manifests of this version
    let mut fixtures = 0;
    for at in json_files(&root.join(FIXTURES))? {
        let text = std::fs::read_to_string(&at).with_context(|| at.display().to_string())?;
        if serde_json::from_str::<Value>(&text).is_ok_and(|v| v["schema"] == SCHEMA) {
            if let Err(e) = Package::parse(&text) {
                r.fail(format!("{}: {e}", rel(root, &at)));
            }
            fixtures += 1;
        }
    }
    // the refused ones
    let at = root.join(FIXTURES).join(REFUSED);
    let text = std::fs::read_to_string(&at).with_context(|| at.display().to_string())?;
    let cases = match serde_json::from_str::<Value>(&text) {
        Err(e) => {
            r.fail(format!("{}: not JSON: {e}", rel(root, &at)));
            0
        }
        Ok(refused) => {
            for f in refused_findings(&refused) {
                r.fail(format!("{}: {f}", rel(root, &at)));
            }
            refused["cases"].as_array().map_or(0, Vec::len)
        }
    };
    r.note(format!(
        "{SCHEMA_FILE} held to the reader: {built_in} built-in packages' manifests and {fixtures} fixtures read, \
         {cases} refused cases refused in their words; {PAGE} held to the schema"
    ));
    Ok(r)
}

/// `path` from the workspace's root, with `/`.
fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

/// Every `.json` file under `dir`, in name order.
fn json_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| dir.display().to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();
    let mut out = Vec::new();
    for p in entries {
        if p.is_dir() {
            out.extend(json_files(&p)?);
        } else if p.extension().is_some_and(|x| x == "json") {
            out.push(p);
        }
    }
    Ok(out)
}

/// What is wrong with the schema's own form: its draft, its `$id`, its root, its `$ref`s and `$defs`, its package's
/// `schema`.
fn schema_findings(schema: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if schema["$schema"] != "https://json-schema.org/draft/2020-12/schema" {
        out.push(format!("`$schema` is {}, not JSON Schema 2020-12", schema["$schema"]));
    }
    if schema["$id"] != SCHEMA_ID {
        out.push(format!("`$id` is {}, not \"{SCHEMA_ID}\"", schema["$id"]));
    }
    if schema["$ref"] != "#/$defs/package" {
        out.push(format!(
            "its root is {}, not the package (`#/$defs/package`)",
            schema["$ref"]
        ));
    }
    let Some(defs) = schema["$defs"].as_object() else {
        out.push("no `$defs`".to_owned());
        return out;
    };
    let mut refs = Vec::new();
    refs_in(schema, &mut refs);
    for r in &refs {
        match r.strip_prefix("#/$defs/") {
            Some(name) if defs.contains_key(name) => {}
            _ => out.push(format!("`$ref` {r} names no entry of `$defs`")),
        }
    }
    for name in defs.keys() {
        if !refs.iter().any(|r| r.strip_prefix("#/$defs/") == Some(name.as_str())) {
            out.push(format!("`$defs.{name}` is named by no `$ref`"));
        }
    }
    if defs.get("package").map(|m| &m["properties"]["schema"]["const"]) != Some(&Value::from(SCHEMA)) {
        out.push(format!("the package's `schema` is not \"{SCHEMA}\", the reader's"));
    }
    out
}

/// What the page and the schema say differently: an object of the schema with no table, a table's row the schema
/// does not name there, a field of an object its table has no row for, a marker naming no object, no table after a
/// marker, the schema's file or its identity (`$id`, as a code span) not named.
fn page_findings(page: &str, schema: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if !page.contains(SCHEMA_FILE) {
        out.push(format!("names no `{SCHEMA_FILE}`"));
    }
    if !page.contains(&format!("`{SCHEMA_ID}`")) {
        out.push(format!("does not name the schema's identity, `{SCHEMA_ID}`"));
    }
    let Some(defs) = schema["$defs"].as_object() else {
        return out;
    };
    let lines: Vec<&str> = page.lines().map(str::trim).collect();
    let mut tabled = BTreeSet::new();
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        i += 1;
        let Some(names) = line.strip_prefix("<!-- schema:").and_then(|n| n.strip_suffix("-->")) else {
            continue;
        };
        let names: Vec<&str> = names.split_whitespace().collect();
        // the table after the marker: each row's first cell, a field in backticks
        while lines.get(i).is_some_and(|l| l.is_empty()) {
            i += 1;
        }
        let mut rows = Vec::new();
        while let Some(row) = lines.get(i).filter(|l| l.starts_with('|')) {
            let cell = row.trim_start_matches('|').split('|').next().unwrap_or("").trim();
            if let Some(field) = cell.strip_prefix('`').and_then(|c| c.strip_suffix('`')) {
                rows.push(field);
            }
            i += 1;
        }
        let at = names.join(" ");
        if rows.is_empty() {
            out.push(format!("the marker `schema: {at}` has no table of fields after it"));
        }
        let mut fields = BTreeSet::new();
        for name in &names {
            let Some(props) = defs.get(*name).and_then(|d| d["properties"].as_object()) else {
                out.push(format!(
                    "the table of `{name}`: the schema has no object `$defs.{name}`"
                ));
                continue;
            };
            tabled.insert(*name);
            for k in props.keys() {
                fields.insert(k.as_str());
                if !rows.contains(&k.as_str()) {
                    out.push(format!("the table of `{at}` has no row for `{name}.{k}`"));
                }
            }
        }
        for row in rows.iter().filter(|r| !fields.contains(*r)) {
            out.push(format!(
                "the table of `{at}` has a row `{row}` the schema does not name there"
            ));
        }
    }
    for (name, def) in defs {
        if def["type"] == "object" && !tabled.contains(name.as_str()) {
            out.push(format!("no table of the schema's object `{name}`"));
        }
    }
    out
}

/// Every `$ref` in `v`.
fn refs_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                match x {
                    Value::String(s) if k == "$ref" => out.push(s.clone()),
                    _ => refs_in(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| refs_in(x, out)),
        _ => {}
    }
}

/// What is wrong with the refused packages: their base not read, a case read, or refused in other words.
fn refused_findings(refused: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let base = &refused["base"];
    if let Err(e) = Package::parse(&base.to_string()) {
        out.push(format!("the base is not read: {e}"));
    }
    let Some(cases) = refused["cases"].as_array() else {
        out.push("no `cases`".to_owned());
        return out;
    };
    for case in cases {
        let name = case["name"].as_str().unwrap_or("a case");
        let words = case["reader"].as_str().unwrap_or("");
        let doc = match changed(base, case) {
            Ok(doc) => doc,
            Err(e) => {
                out.push(format!("{name}: {e}"));
                continue;
            }
        };
        match Package::parse(&doc.to_string()) {
            Ok(_) => out.push(format!("{name}: read, where the reader should refuse it")),
            Err(e) if words.is_empty() || !e.contains(words) => {
                out.push(format!("{name}: the reader says `{e}`, not `{words}`"));
            }
            Err(_) => {}
        }
    }
    out
}

/// The base with a case's change: each `set` field given its value (a JSON pointer; a key the base has not, added),
/// each `remove` field taken away.
fn changed(base: &Value, case: &Value) -> Result<Value, String> {
    let mut doc = base.clone();
    let parent = |pointer: &str| -> Result<(String, String), String> {
        let (up, last) = pointer
            .rsplit_once('/')
            .ok_or_else(|| format!("`{pointer}` is no JSON pointer"))?;
        Ok((up.to_owned(), last.replace("~1", "/").replace("~0", "~")))
    };
    for (pointer, value) in case["set"].as_object().into_iter().flatten() {
        let (up, last) = parent(pointer)?;
        match doc.pointer_mut(&up) {
            Some(Value::Object(o)) => {
                o.insert(last, value.clone());
            }
            Some(Value::Array(a)) => {
                let slot = last
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| a.get_mut(i))
                    .ok_or_else(|| format!("`{pointer}` is not in the base"))?;
                *slot = value.clone();
            }
            _ => return Err(format!("`{up}` holds no field of the base")),
        }
    }
    for pointer in case["remove"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let (up, last) = parent(pointer)?;
        let removed = doc
            .pointer_mut(&up)
            .and_then(Value::as_object_mut)
            .and_then(|o| o.remove(&last));
        if removed.is_none() {
            return Err(format!("`{pointer}` is not in the base"));
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_and_the_fixtures_hold_and_a_drift_is_found() {
        let root = crate::util::tree::repo_root();
        let r = check(&root).unwrap();
        assert!(r.ok(), "{:?}", r.failures);
        let schema: Value = serde_json::from_str(&std::fs::read_to_string(root.join(SCHEMA_FILE)).unwrap()).unwrap();
        assert!(schema_findings(&schema).is_empty());
        let mut drift = schema.clone();
        drift["$id"] = Value::from("https://example.org/skin.json");
        drift["$defs"]["view"]["properties"]["keys"] = serde_json::json!({ "$ref": "#/$defs/nothing" });
        let f = schema_findings(&drift);
        assert!(f.iter().any(|f| f.contains("`$id`")), "{f:?}");
        assert!(f.iter().any(|f| f.contains("#/$defs/nothing")), "{f:?}");
        assert!(
            f.iter().any(|f| f.contains("`$defs.key` is named by no `$ref`")),
            "{f:?}"
        );
        // a case the reader would read, or refuse in other words, is said
        let refused: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(FIXTURES).join(REFUSED)).unwrap()).unwrap();
        let mut wrong = refused.clone();
        wrong["cases"][0]["set"] = serde_json::json!({ "/description": "a field the reader knows" });
        wrong["cases"][1]["reader"] = Value::from("other words");
        let f = refused_findings(&wrong);
        assert_eq!(f.len(), 2, "{f:?}");
    }

    #[test]
    fn the_page_holds_to_the_schema_and_a_drift_is_found() {
        let root = crate::util::tree::repo_root();
        let schema: Value = serde_json::from_str(&std::fs::read_to_string(root.join(SCHEMA_FILE)).unwrap()).unwrap();
        let page = std::fs::read_to_string(root.join(PAGE)).unwrap();
        assert_eq!(page_findings(&page, &schema), Vec::<String>::new());
        // a row misnamed (its field gone, a field the schema has not), a table's marker gone, the identity gone
        let drift = page
            .replacen("| `rotate` |", "| `spin` |", 1)
            .replacen("<!-- schema: light -->", "", 1)
            .replacen(&format!("`{SCHEMA_ID}`"), "`elsewhere`", 1);
        let f = page_findings(&drift, &schema);
        assert!(f.iter().any(|f| f.contains("the schema's identity")), "{f:?}");
        assert!(f.iter().any(|f| f.contains("no row for `screen.rotate`")), "{f:?}");
        assert!(f.iter().any(|f| f.contains("a row `spin`")), "{f:?}");
        assert!(
            f.iter().any(|f| f.contains("no table of the schema's object `light`")),
            "{f:?}"
        );
    }
}
