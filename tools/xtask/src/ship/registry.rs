// SPDX-License-Identifier: MPL-2.0

//! `cargo xtask registry …`: a registry's signing keys, made once, and the format's published files held to the
//! reader.
//!
//! - **`registry check`** (the fast tier's step `check-registry`): the JSON Schema
//!   (`schemas/ngfxe.registry-1.schema.json`) and the example index (`schemas/examples/registry.json`) held to
//!   `ngfxe-registry`: the schema a 2020-12 schema naming the reader's schema ids and limits (each changed in a copy a
//!   test finds), a `$defs` entry for every kind read (`flash-image/1`, `flash-image/2`), and the example read whole, every entry a
//!   flash image the reader takes, written back byte for byte. That the reader and the schema agree on every document
//!   is held by a JSON Schema validator in the web core's tests (`test/registry-schema.test.ts`).
//! - **`registry keys --repo ACCOUNT/NAME [--secret NAME] [--replace]`**: the one-time setup of a fork's or a
//!   self-hosted registry's signing keys: two Ed25519 key pairs (the current key and a backup) made in memory from the
//!   system's random source; the current private key handed to the repository's Actions secret [`SECRET`] (`gh secret
//!   set`, the value on its standard input, never on a command line, in a file or on the screen); both public keys
//!   written into `ngfxe-signing`'s `src/keys.rs`, which every program built from the tree compiles in; the backup's
//!   private key printed once, for a password manager. No private key is ever written to a file. Keys already set are
//!   kept unless `--replace` (a program built before trusts only the old ones, so a replacement waits for a release
//!   that carries both: the backup is for that). **ngfxe's own keys are not made here**: its hosting makes and keeps
//!   them, and writes the public keys into the same `src/keys.rs`.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use ngfxe_host::files;
use ngfxe_signing::{PublicKey, Seed};

use crate::util::args::{has, value};
use crate::util::report::Print as _;

const USAGE: &str =
    "usage: cargo xtask registry check | registry keys --repo ACCOUNT/NAME [--secret NAME] [--gh GH] [--replace]";

/// The schema, from the workspace's root.
pub(crate) const SCHEMA_FILE: &str = "schemas/ngfxe.registry-1.schema.json";

/// The schema's `$id`, its identity: the address ngfxe's site serves its schemas at (`/schemas/`, where the landing
/// site's build copies them), the skin schema's form.
pub(crate) const SCHEMA_ID: &str = "https://ngfxe.com/schemas/ngfxe.registry-1.schema.json";

/// The example index, from the workspace's root.
pub(crate) const EXAMPLE: &str = "schemas/examples/registry.json";

/// The keys' source file, from the workspace's root.
pub(crate) const KEYS_RS: &str = "src/shared/libs/base/ngfxe-signing/src/keys.rs";

/// The secret the publishing workflows sign with.
pub(crate) const SECRET: &str = crate::util::env::REGISTRY_KEY;

/// `cargo xtask registry …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, rest)) if c == "keys" => keys(root, rest),
        Some((c, _)) if c == "check" => Ok(check(root)?.print()),
        _ => bail!("{USAGE}"),
    }
}

/// The repository `registry keys` hands the current private key to: `--repo ACCOUNT/NAME`, never a default — the
/// workspace's own is ngfxe's, whose keys its hosting makes.
fn repo_named(args: &[String]) -> Result<String> {
    let Some(repo) = value(args, "--repo") else {
        bail!(
            "registry keys: --repo ACCOUNT/NAME names the repository whose Actions secret {SECRET} your registry's \
             current key goes to (a fork's, a self-hosted registry's). ngfxe's own signing keys are not made here: \
             its hosting makes them and files the current one in its environments\n{USAGE}"
        );
    };
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
        bail!("registry keys: --repo {repo}: a repository is ACCOUNT/NAME");
    }
    Ok(repo.to_owned())
}

/// The two keys a keys file holds (`CURRENT`, `BACKUP`), as text; empty where unset.
pub(crate) fn keys_of(text: &str) -> (String, String) {
    let of = |name: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(&format!("pub const {name}: &str = \"")))
            .and_then(|r| r.strip_suffix("\";"))
            .unwrap_or_default()
            .to_owned()
    };
    (of("CURRENT"), of("BACKUP"))
}

/// The keys file's text for two keys (or none: empty strings).
pub(crate) fn keys_file(current: &str, backup: &str) -> String {
    format!(
        "// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own public keys: what its programs trust for ngfxe's registry and for the desktop programs' updates. Two,
//! the current one and a backup, so a key can be retired by a release that already trusts the next. ngfxe's are made
//! by its hosting, which keeps both private keys in its secret store, hands the current one to the publishing
//! workflows and writes the public keys here; a registry of one's own (a fork, a self-hosted one) writes its keys here
//! with `cargo xtask registry keys`. A tree where neither has run holds both empty: then nothing of ngfxe's verifies,
//! and the programs say so.

/// The current key: lower-case hexadecimal of its 32 bytes; empty when none is set.
pub const CURRENT: &str = \"{current}\";

/// The backup key: the same; empty when none is set.
pub const BACKUP: &str = \"{backup}\";
"
    )
}

/// The current private key into the repository's Actions secret: `gh secret set`, the value on its standard input.
fn set_secret(gh: &str, repo: &str, name: &str, seed: &Seed) -> Result<()> {
    let mut child = Command::new(gh)
        .args(["secret", "set", name, "--repo", repo])
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("`{gh}` did not start (GitHub's command line, logged in to {repo})"))?;
    {
        let mut stdin = child.stdin.take().context("gh's standard input")?;
        stdin.write_all(seed.hex().as_bytes()).context("gh's standard input")?;
    }
    let status = child.wait().context("gh")?;
    if !status.success() {
        bail!("`gh secret set {name} --repo {repo}` failed ({status}): nothing was written");
    }
    Ok(())
}

fn keys(root: &Path, args: &[String]) -> Result<bool> {
    let repo = repo_named(args)?;
    let secret = value(args, "--secret").unwrap_or(SECRET);
    let gh = value(args, "--gh").unwrap_or("gh");
    let path = root.join(KEYS_RS);
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let (cur, bak) = keys_of(&text);
    if (!cur.is_empty() || !bak.is_empty()) && !has(args, "--replace") {
        bail!(
            "{KEYS_RS} holds keys already (current {}): they are kept. A registry of your own puts its keys in their \
             place with --replace: the programs built from your tree then trust yours, and a program built before \
             trusts only the old ones until a release carries the new",
            PublicKey::parse(&cur).map_or_else(|_| cur.clone(), |k| k.fingerprint())
        );
    }
    let current = Seed::generate()?;
    let backup = Seed::generate()?;
    let (cur_pub, bak_pub) = (current.public(), backup.public());
    // the secret first: if GitHub refuses it, nothing here changes
    set_secret(gh, &repo, secret, &current)?;
    drop(current);
    files::write_atomic(
        &path,
        &files::sibling(&path, ".tmp"),
        keys_file(&cur_pub.hex(), &bak_pub.hex()).as_bytes(),
    )?;
    println!(
        "registry keys: the current key ({}) is the Actions secret {secret} of {repo}",
        cur_pub.fingerprint()
    );
    println!("registry keys: both public keys are in {KEYS_RS}: commit it");
    println!(
        "registry keys: the backup key ({}): its private key follows, once. Keep it in a password manager; it is \
         stored nowhere else, and this line is the only time it is shown:",
        bak_pub.fingerprint()
    );
    println!("{}", backup.hex());
    drop(backup);
    println!("registry keys: no private key was written to a file; nothing is left to delete");
    Ok(true)
}

/// A JSON value at a pointer, as text, when it is a string.
fn text_at<'a>(v: &'a serde_json::Value, pointer: &str) -> Option<&'a str> {
    v.pointer(pointer).and_then(serde_json::Value::as_str)
}

/// The readers' limits where the schema states them: the place in the schema and the value the reader holds.
fn limits() -> Vec<(&'static str, serde_json::Value)> {
    use ngfxe_images::manifest as images;
    use ngfxe_registry as reg;
    let safe_name = format!("^[A-Za-z0-9][A-Za-z0-9._-]{{0,{}}}$", reg::SHORT_MAX - 1);
    vec![
        ("/$defs/index/properties/sequence/maximum", reg::SEQUENCE_MAX.into()),
        (
            "/$defs/index/properties/description/maxLength",
            reg::INDEX_DESCRIPTION_MAX.into(),
        ),
        ("/$defs/index/properties/parts/maxItems", reg::PARTS_MAX.into()),
        ("/$defs/index/properties/entries/maxItems", reg::ENTRIES_MAX.into()),
        ("/$defs/part/properties/entries/maxItems", reg::ENTRIES_MAX.into()),
        ("/$defs/partRef/properties/size/maximum", reg::DOC_MAX.into()),
        ("/$defs/partRef/properties/kinds/maxItems", reg::KINDS_MAX.into()),
        ("/$defs/partRef/properties/products/maxItems", reg::PRODUCTS_MAX.into()),
        (
            "/$defs/entry/properties/description/maxLength",
            reg::DESCRIPTION_MAX.into(),
        ),
        ("/$defs/entry/properties/files/maxItems", reg::FILES_MAX.into()),
        ("/$defs/entry/properties/previews/maxItems", reg::PREVIEWS_MAX.into()),
        (
            "/$defs/entry/properties/previews/items/allOf/1/properties/size/maximum",
            reg::PREVIEW_MAX.into(),
        ),
        ("/$defs/entry/properties/notice/maxLength", reg::NOTICE_MAX.into()),
        ("/$defs/entry/properties/tags/maxItems", reg::TAGS_MAX.into()),
        (
            "/$defs/entry/properties/categories/maxItems",
            reg::CATEGORIES_MAX.into(),
        ),
        (
            "/$defs/entry/properties/requires/properties/products/maxItems",
            reg::PRODUCTS_MAX.into(),
        ),
        ("/$defs/entry/properties/links/maxItems", reg::LINKS_MAX.into()),
        ("/$defs/file/properties/urls/maxItems", reg::URLS_MAX.into()),
        ("/$defs/file/properties/size/maximum", reg::FILE_MAX.into()),
        (
            "/$defs/file/properties/unpacked/properties/size/maximum",
            reg::FILE_MAX.into(),
        ),
        (
            "/$defs/flashImage1/properties/files/prefixItems/0/properties/size/maximum",
            images::FILE_MAX.into(),
        ),
        (
            "/$defs/flashImage1/properties/files/prefixItems/0/properties/unpacked/properties/size/maximum",
            images::IMAGE_MAX.into(),
        ),
        (
            "/$defs/flashImage1/properties/files/items/then/properties/size/maximum",
            images::STAMP_MAX.into(),
        ),
        ("/$defs/safeName/pattern", safe_name.into()),
        ("/$defs/shortText/maxLength", reg::SHORT_MAX.into()),
        ("/$defs/relative/maxLength", reg::REF_MAX.into()),
        ("/$defs/absolute/maxLength", reg::REF_MAX.into()),
        ("/$defs/https/maxLength", reg::REF_MAX.into()),
        ("/$defs/mailto/maxLength", reg::MAILTO_MAX.into()),
    ]
}

/// The schema's findings.
fn schema_findings(schema: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut want = |pointer: &str, value: serde_json::Value| {
        if schema.pointer(pointer) != Some(&value) {
            out.push(format!("{SCHEMA_FILE}: {pointer} is not {value}, as the reader has it"));
        }
    };
    want("/$schema", "https://json-schema.org/draft/2020-12/schema".into());
    want("/$id", SCHEMA_ID.into());
    want("/$defs/index/properties/schema/const", ngfxe_registry::SCHEMA.into());
    want(
        "/$defs/part/properties/schema/const",
        ngfxe_registry::PART_SCHEMA.into(),
    );
    want("/$defs/signature/properties/schema/const", ngfxe_signing::SCHEMA.into());
    for (pointer, value) in limits() {
        want(pointer, value);
    }
    if text_at(schema, "/$defs/index/properties/signing/properties/scheme/const") != Some("ed25519") {
        out.push(format!("{SCHEMA_FILE}: an index's signing scheme is not ed25519"));
    }
    let kinds = schema
        .pointer("/$defs/entry/allOf")
        .and_then(serde_json::Value::as_array);
    let defines = |kind: &str| {
        kinds.is_some_and(|k| {
            k.iter()
                .any(|c| text_at(c, "/if/properties/kind/const") == Some(kind) && c.pointer("/then/$ref").is_some())
        })
    };
    for kind in [ngfxe_images::listing::KIND, ngfxe_images::listing::KIND_MEDIA] {
        if !defines(kind) {
            out.push(format!(
                "{SCHEMA_FILE}: no sub-schema for the kind `{kind}`, which the programs read"
            ));
        }
    }
    out
}

/// The example's findings.
fn example_findings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    match ngfxe_registry::Index::read(text.as_bytes()) {
        Err(e) => out.push(format!("{EXAMPLE}: {e}")),
        Ok(r) => {
            out.extend(r.skipped.iter().map(|s| format!("{EXAMPLE}: skipped: {s}")));
            if r.index.to_json() != text {
                out.push(format!(
                    "{EXAMPLE}: not as the writer writes it (fields in order, entries by id)"
                ));
            }
        }
    }
    match ngfxe_images::listing::read(text.as_bytes(), ngfxe_images::listing::Reads::ONE) {
        Err(e) => out.push(format!("{EXAMPLE}: {e}")),
        Ok(l) => out.extend(l.skipped.iter().map(|s| format!("{EXAMPLE}: not a flash image: {s}"))),
    }
    out
}

/// `registry check`.
pub(crate) fn check(root: &Path) -> Result<crate::util::report::Report> {
    let mut r = crate::util::report::Report::new("registry check");
    let schema_text = std::fs::read_to_string(root.join(SCHEMA_FILE)).with_context(|| SCHEMA_FILE.to_owned())?;
    match serde_json::from_str::<serde_json::Value>(&schema_text) {
        Err(e) => r.fail(format!("{SCHEMA_FILE}: not JSON: {e}")),
        Ok(schema) => {
            for f in schema_findings(&schema) {
                r.fail(f);
            }
        }
    }
    let example = std::fs::read_to_string(root.join(EXAMPLE)).with_context(|| EXAMPLE.to_owned())?;
    for f in example_findings(&example) {
        r.fail(f);
    }
    r.note(format!("{SCHEMA_FILE} and {EXAMPLE} held to the reader"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_file_round_trips_and_is_the_crates_own() {
        let (a, b) = ("1".repeat(64), "2".repeat(64));
        let t = keys_file(&a, &b);
        assert_eq!(keys_of(&t), (a, b));
        assert_eq!(keys_of(&keys_file("", "")), (String::new(), String::new()));
        let root = crate::util::tree::repo_root();
        let now = std::fs::read_to_string(root.join(KEYS_RS)).unwrap();
        let (cur, bak) = keys_of(&now);
        assert_eq!(now, keys_file(&cur, &bak), "{KEYS_RS} is the setup's own text");
    }

    #[test]
    fn the_schema_and_the_example_hold_and_a_drift_is_found() {
        let root = crate::util::tree::repo_root();
        assert!(check(&root).unwrap().ok());
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(SCHEMA_FILE)).unwrap()).unwrap();
        let mut drifted = schema.clone();
        drifted["$defs"]["entry"]["properties"]["files"]["maxItems"] = 65.into();
        assert_eq!(schema_findings(&drifted).len(), 1);
        let mut no_kind = schema;
        no_kind["$defs"]["entry"]["allOf"] = serde_json::json!([]);
        assert!(schema_findings(&no_kind)[0].contains("flash-image/1"));
        let example = std::fs::read_to_string(root.join(EXAMPLE)).unwrap();
        assert!(!example_findings(&example.replacen("\"flash-image/1\"", "\"ringtone/1\"", 1)).is_empty());
        assert!(
            !example_findings(&example.replacen("  ", "    ", 1)).is_empty(),
            "not the writer's"
        );
    }

    /// Every limit of the readers' that the schema states, by its place in the schema.
    const LIMITS: &[&str] = &[
        "/$defs/index/properties/sequence/maximum",
        "/$defs/index/properties/description/maxLength",
        "/$defs/index/properties/parts/maxItems",
        "/$defs/index/properties/entries/maxItems",
        "/$defs/part/properties/entries/maxItems",
        "/$defs/partRef/properties/size/maximum",
        "/$defs/partRef/properties/kinds/maxItems",
        "/$defs/partRef/properties/products/maxItems",
        "/$defs/entry/properties/description/maxLength",
        "/$defs/entry/properties/files/maxItems",
        "/$defs/entry/properties/previews/maxItems",
        "/$defs/entry/properties/previews/items/allOf/1/properties/size/maximum",
        "/$defs/entry/properties/notice/maxLength",
        "/$defs/entry/properties/tags/maxItems",
        "/$defs/entry/properties/categories/maxItems",
        "/$defs/entry/properties/requires/properties/products/maxItems",
        "/$defs/entry/properties/links/maxItems",
        "/$defs/file/properties/urls/maxItems",
        "/$defs/file/properties/size/maximum",
        "/$defs/file/properties/unpacked/properties/size/maximum",
        "/$defs/flashImage1/properties/files/prefixItems/0/properties/size/maximum",
        "/$defs/flashImage1/properties/files/prefixItems/0/properties/unpacked/properties/size/maximum",
        "/$defs/flashImage1/properties/files/items/then/properties/size/maximum",
        "/$defs/safeName/pattern",
        "/$defs/shortText/maxLength",
        "/$defs/relative/maxLength",
        "/$defs/absolute/maxLength",
        "/$defs/https/maxLength",
        "/$defs/mailto/maxLength",
    ];

    /// Each limit changed in a copy of the schema (a number one more, a pattern with a character added) is found.
    #[test]
    fn every_limit_the_schema_states_is_held_to_the_readers() {
        let root = crate::util::tree::repo_root();
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(SCHEMA_FILE)).unwrap()).unwrap();
        assert_eq!(schema_findings(&schema), Vec::<String>::new());
        let mut missed = Vec::new();
        for &at in LIMITS {
            let (parent, key) = at.rsplit_once('/').unwrap();
            let mut drifted = schema.clone();
            let Some(o) = drifted.pointer_mut(parent).and_then(serde_json::Value::as_object_mut) else {
                missed.push(format!("{at} (not in the schema)"));
                continue;
            };
            let changed = match o.get(key) {
                Some(serde_json::Value::String(s)) => format!("{s}?").into(),
                Some(v) => (v.as_u64().unwrap_or(0) + 1).into(),
                None => 1.into(),
            };
            o.insert(key.to_owned(), changed);
            if !schema_findings(&drifted).iter().any(|f| f.contains(at)) {
                missed.push(at.to_owned());
            }
        }
        assert!(missed.is_empty(), "not held to the readers: {missed:#?}");
    }

    /// The repository is always named: without `--repo` the command says where ngfxe's own keys are made, and makes
    /// nothing.
    #[test]
    fn the_repository_is_named_never_ngfxes_by_default() {
        let a = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let e = repo_named(&a(&["--replace"])).unwrap_err().to_string();
        assert!(
            e.contains("--repo ACCOUNT/NAME") && e.contains("its hosting makes them"),
            "{e}"
        );
        assert_eq!(
            repo_named(&a(&["--repo", "someone/registry"])).unwrap(),
            "someone/registry"
        );
        for bad in ["registry", "someone/", "a/b/c"] {
            assert!(repo_named(&a(&["--repo", bad])).is_err(), "{bad}");
        }
        let root = crate::util::tree::repo_root();
        let before = std::fs::read_to_string(root.join(KEYS_RS)).unwrap();
        assert!(command(&root, &a(&["keys"])).is_err());
        assert_eq!(std::fs::read_to_string(root.join(KEYS_RS)).unwrap(), before);
    }
}
