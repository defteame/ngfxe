// SPDX-License-Identifier: MPL-2.0

use serde_json::{Value, json};

use super::*;

/// The repository's example index (`schemas/examples/registry.json`).
fn example() -> String {
    include_str!("../../../../../../schemas/examples/registry.json").to_owned()
}

fn file(role: &str, sha: char) -> Value {
    json!({ "role": role, "path": format!("files/{role}.bin"), "size": 10, "sha256": sha.to_string().repeat(64), "type": "application/octet-stream" })
}

fn entry(id: &str) -> Value {
    json!({
        "id": id, "kind": "ringtone/1", "title": "A tune", "files": [file("tune", 'a')],
        "licence": "CC0-1.0", "added": "2026-11-10T09:00:00Z", "data": {}
    })
}

fn index_of(entries: Vec<Value>) -> Value {
    json!({ "schema": SCHEMA, "name": "Tunes", "updated": "2026-11-10T09:00:00Z", "sequence": 5, "entries": entries })
}

fn read(v: &Value) -> Result<IndexRead, RegistryError> {
    Index::read(serde_json::to_string(v).unwrap().as_bytes())
}

fn refused(v: &Value) -> String {
    read(v).unwrap_err().to_string()
}

#[test]
fn the_example_reads_whole_and_writes_back_byte_for_byte() {
    let text = example();
    let r = Index::read(text.as_bytes()).unwrap();
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(r.index.entries.len(), 9);
    assert_eq!(r.index.name, "ngfxe");
    assert!(r.index.signing.is_some());
    assert!(r.index.entries.iter().all(|e| e.kind == "flash-image/1"));
    assert_eq!(r.index.to_json(), text, "the writer is the example's");
}

#[test]
fn a_document_that_is_no_index_is_refused_whole() {
    assert!(
        Index::read(b"{")
            .unwrap_err()
            .to_string()
            .starts_with("the registry's index is not JSON: ")
    );
    assert_eq!(
        Index::read(b"[1]").unwrap_err().to_string(),
        "not a registry's index (ngfxe.registry/1): it is not an object"
    );
    assert_eq!(
        refused(&json!({"name": "x"})),
        "not a registry's index (ngfxe.registry/1): it has no `schema`"
    );
    assert_eq!(
        refused(&json!({"schema": "ngfxe.images/1"})),
        "not a registry's index (ngfxe.registry/1): its schema is `ngfxe.images/1`"
    );
    assert_eq!(
        refused(&json!({"schema": "ngfxe.registry/two"})),
        "not a registry's index (ngfxe.registry/1): its schema `ngfxe.registry/two` has no major version"
    );
    assert_eq!(
        refused(&json!({"schema": "ngfxe.registry/2", "name": 7})),
        "the registry's index is `ngfxe.registry/2`; this ngfxe reads `ngfxe.registry/1` (a newer ngfxe reads it)"
    );
    let mut v = index_of(vec![]);
    v["name"] = json!("   ");
    assert_eq!(refused(&v), "the registry's index: the field `name` is not short text");
    let mut v = index_of(vec![]);
    v.as_object_mut().unwrap().remove("sequence");
    assert_eq!(refused(&v), "the registry's index: missing field `sequence`");
    v["sequence"] = json!(0);
    assert_eq!(
        refused(&v),
        "the registry's index: the field `sequence` is not a whole number from 1 to 9007199254740991"
    );
    let mut v = index_of(vec![]);
    v["entries"] = json!({});
    assert_eq!(refused(&v), "the registry's index: the field `entries` is not a list");
    let mut v = index_of(vec![]);
    v["parts"] = json!(vec![json!({}); PARTS_MAX + 1]);
    assert_eq!(refused(&v), "the registry's index: more than 256 parts");
    let big = vec![b' '; (DOC_MAX + 1) as usize];
    assert!(matches!(Index::read(&big), Err(RegistryError::TooLarge(_))));
}

#[test]
fn an_entry_that_breaks_a_rule_is_skipped_and_the_rest_are_read() {
    let mut bad_kind = entry("b");
    bad_kind["kind"] = json!("ringtone");
    let mut bad_file = entry("c");
    bad_file["files"][0]["sha256"] = json!("ABC");
    let mut gz = entry("d");
    gz["files"][0]["encoding"] = json!("gzip");
    let mut no_place = entry("e");
    no_place["files"][0].as_object_mut().unwrap().remove("path");
    let mut no_data = entry("f");
    no_data.as_object_mut().unwrap().remove("data");
    let r = read(&index_of(vec![
        entry("a"),
        bad_kind,
        bad_file,
        gz,
        no_place,
        no_data,
        json!({"id": "../x"}),
        json!(3),
        entry("a"),
    ]))
    .unwrap();
    assert_eq!(r.index.entries.len(), 1);
    let said: Vec<String> = r.skipped.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "b: the field `kind` is not a kind (`name/1`)",
            "c: files[0]: the field `sha256` is not 64 lower-case hexadecimal digits",
            "d: files[0]: `encoding` without `unpacked`",
            "e: files[0]: neither `path` nor `urls`",
            "f: missing field `data`",
            "entries[6]: the field `id` is not a safe name",
            "entries[7]: not an object",
            "a: its id is listed twice",
        ]
    );
}

#[test]
fn optional_fields_that_are_wrong_are_dropped() {
    let mut e = entry("a");
    e["version"] = json!("");
    e["notice"] = json!("two\nlines");
    e["tags"] = json!(["ok", "Not OK", "fine-too"]);
    e["categories"] = json!(["ringtones/classic", "a/b/c/d"]);
    e["requires"] = json!({"ngfxe": "0.04.0", "products": ["AB-12", "ab-12"]});
    e["links"] = json!([{"rel": "replaces", "id": "old"}, {"rel": "x"}]);
    e["previews"] = json!([file("preview", 'b'), {"role": "preview", "path": "p.png", "size": 9, "sha256": "c".repeat(64), "type": "image/png"}]);
    let mut v = index_of(vec![e]);
    v["homepage"] = json!("http://not-https.example");
    v["takedown"] = json!("mailto:takedown@example.org");
    v["publisher"] = json!({"name": ""});
    v["signing"] = json!({"scheme": "minisign", "key": "RW"});
    let r = read(&v).unwrap();
    assert!(r.skipped.is_empty());
    let i = &r.index;
    assert_eq!(
        (i.homepage.as_str(), i.takedown.as_str()),
        ("", "mailto:takedown@example.org")
    );
    assert!(i.publisher.is_none() && i.signing.is_none());
    let e = &i.entries[0];
    assert_eq!(e.version, "");
    assert_eq!(e.notice, "");
    assert_eq!(e.tags, ["ok", "fine-too"]);
    assert_eq!(e.categories, ["ringtones/classic"]);
    assert_eq!(e.requires.ngfxe, "");
    assert_eq!(e.requires.products, ["AB-12"]);
    assert_eq!(e.links.len(), 1);
    assert_eq!(e.previews.len(), 1, "a preview of a picture type alone");
}

#[test]
fn parts_are_checked_by_their_size_and_sha256() {
    let part = serde_json::to_string(&json!({"schema": PART_SCHEMA, "entries": [entry("p1"), entry("a")]})).unwrap();
    let pref = |size: usize, sha: String| PartRef {
        url: "parts/one.json".to_owned(),
        size: size as u64,
        sha256: sha,
        ..PartRef::default()
    };
    let sha = ngfxe_digest::sha256_hex(part.as_bytes()).to_string();
    let mut v = index_of(vec![entry("a")]);
    v["parts"] = json!([
        { "url": "parts/one.json", "size": part.len(), "sha256": sha, "kinds": ["ringtone/1", "bad"] },
        { "url": "../out.json", "size": 1, "sha256": sha },
    ]);
    let mut r = read(&v).unwrap();
    assert_eq!(r.index.parts.len(), 1);
    assert_eq!(r.index.parts[0].kinds, ["ringtone/1"]);
    assert!(r.index.parts[0].may_hold(&["ringtone/1"]) && !r.index.parts[0].may_hold(&["flash-image/1"]));
    assert_eq!(r.skipped[0].to_string(), "parts[1]: the field `url` is not a URL");
    read_part(part.as_bytes(), &r.index.parts[0].clone(), &mut r).unwrap();
    assert_eq!(
        r.index.entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["a", "p1"]
    );
    assert_eq!(r.skipped[1].to_string(), "a: its id is listed twice");
    let e = read_part(part.as_bytes(), &pref(part.len() + 1, sha.clone()), &mut r).unwrap_err();
    assert_eq!(
        e.to_string(),
        format!(
            "the registry's part `parts/one.json`: it is {} bytes; the index says {}",
            part.len(),
            part.len() + 1
        )
    );
    let e = read_part(part.as_bytes(), &pref(part.len(), "0".repeat(64)), &mut r).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the registry's part `parts/one.json`: its SHA-256 is not the index's"
    );
    let other = r#"{"schema": "ngfxe.registry.part/2", "entries": []}"#;
    let e = read_part(
        other.as_bytes(),
        &pref(other.len(), ngfxe_digest::sha256_hex(other.as_bytes()).to_string()),
        &mut r,
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "the registry's part `parts/one.json`: it is `ngfxe.registry.part/2`; this ngfxe reads `ngfxe.registry.part/1`"
    );
}

#[test]
fn the_identity_of_an_entry_is_its_kind_and_its_contents_sha256() {
    let r = Index::read(example().as_bytes()).unwrap();
    let e = &r.index.entries[0];
    let (kind, sha) = e.identity().unwrap();
    assert_eq!(kind, "flash-image");
    assert_eq!(
        sha,
        e.files[0].unpacked.as_ref().unwrap().sha256,
        "the die's, not the member's"
    );
    assert_eq!(e.files[0].places(), [e.files[0].path.as_str()]);
}

#[test]
fn kinds_read() {
    assert_eq!(
        Kind::parse("flash-image/1"),
        Some(Kind {
            name: "flash-image",
            major: 1
        })
    );
    assert_eq!(Kind::parse("java-app/12").map(|k| k.major), Some(12));
    for bad in ["flash-image", "Flash/1", "x/0", "x/01", "x/1000", "-x/1", "/1", "x/"] {
        assert_eq!(Kind::parse(bad), None, "{bad}");
    }
}

#[test]
fn the_rules_hold_their_edges() {
    assert!(is_time("2026-11-03T12:00:00Z") && !is_time("2026-13-03T12:00:00Z") && !is_time("2026-11-03 12:00:00Z"));
    assert!(is_designator("ABC-4XY") && is_designator("AB-12") && !is_designator("ab-12") && !is_designator("AB12"));
    assert!(is_version("0.4.0") && is_version("10.0.12") && !is_version("0.4") && !is_version("01.0.0"));
    assert!(is_relative("files/a.gz") && !is_relative("/files") && !is_relative("a/../b") && !is_relative("a?b"));
    assert!(is_absolute("https://files.ngfxe.com/x") && !is_absolute("https:///x") && !is_absolute("ftp://x"));
    assert!(is_https("https://x.example") && !is_https("http://x.example"));
    // the schema's `absolute` and `https`: a scheme in any case, then printable ASCII not starting with `/`
    for taken in [
        "https://u:p@x.example/a",
        "http://x.example?q",
        "http://[::1]:8080/a",
        "HTTP://X.EXAMPLE",
    ] {
        assert!(is_absolute(taken), "{taken}");
    }
    assert!(
        is_https("hTtPs://x") && !is_absolute("https://") && !is_absolute("https://a b") && !is_absolute("https://é")
    );
    assert!(is_media_type("application/gzip") && is_media_type("image/svg+xml") && !is_media_type("Image/png"));
    assert!(is_licence("NOASSERTION") && is_licence("MIT OR Apache-2.0") && !is_licence("MIT; rm"));
}

#[test]
fn a_takedown_address_is_an_at_and_no_space_of_at_most_mailto_max_bytes() {
    let takedown = |t: &str| {
        let mut v = index_of(vec![]);
        v["takedown"] = json!(t);
        read(&v).unwrap().index.takedown
    };
    let most = format!("mailto:{}@", "a".repeat(MAILTO_MAX - 8));
    for taken in ["mailto:a@b@c", "mailto:@", "mailto:a\t@b", most.as_str()] {
        assert_eq!(takedown(taken), taken);
    }
    let over = format!("mailto:{}@", "a".repeat(MAILTO_MAX - 7));
    for dropped in ["mailto:a b@c", "mailto:abc", "MAILTO:a@b", over.as_str()] {
        assert_eq!(takedown(dropped), "", "{dropped}");
    }
}

#[test]
fn the_lists_are_cut_at_their_most() {
    let mut e = entry("a");
    e["tags"] = json!(vec!["t"; TAGS_MAX + 1]);
    e["categories"] = json!(vec!["c"; CATEGORIES_MAX + 1]);
    e["requires"] = json!({ "products": vec!["AB-12"; PRODUCTS_MAX + 1] });
    e["links"] = json!(vec![json!({"rel": "related", "id": "b"}); LINKS_MAX + 1]);
    let mut v = index_of(vec![e]);
    v["parts"] = json!([{
        "url": "p.json", "size": 1, "sha256": "a".repeat(64),
        "kinds": vec!["x/1"; KINDS_MAX + 1], "products": vec!["AB-12"; PRODUCTS_MAX + 1]
    }]);
    let r = read(&v).unwrap();
    assert!(r.skipped.is_empty());
    let e = &r.index.entries[0];
    assert_eq!(
        (
            e.tags.len(),
            e.categories.len(),
            e.requires.products.len(),
            e.links.len()
        ),
        (TAGS_MAX, CATEGORIES_MAX, PRODUCTS_MAX, LINKS_MAX)
    );
    let p = &r.index.parts[0];
    assert_eq!((p.kinds.len(), p.products.len()), (KINDS_MAX, PRODUCTS_MAX));
    let (mut most, mut over) = (entry("u"), entry("v"));
    most["files"][0]["urls"] = json!(vec!["https://x.example/a"; URLS_MAX]);
    over["files"][0]["urls"] = json!(vec!["https://x.example/a"; URLS_MAX + 1]);
    let r = read(&index_of(vec![most, over])).unwrap();
    assert_eq!(r.index.entries.len(), 1);
    assert_eq!(
        r.skipped[0].to_string(),
        "v: files[0]: the field `urls` is not a list of 1 to 8 URLs"
    );
}

#[test]
fn an_index_is_written_deterministically() {
    let mut i = Index::new("Mine", "2026-11-10T09:00:00Z", 7);
    let r = read(&index_of(vec![entry("b"), entry("a")])).unwrap();
    for e in r.index.entries {
        i.upsert(e);
    }
    let text = i.to_json();
    let back = Index::read(text.as_bytes()).unwrap();
    assert_eq!(back.index, i);
    assert_eq!(back.index.to_json(), text);
    assert!(text.find("\"a\"").unwrap() < text.find("\"b\"").unwrap());
    assert!(text.ends_with("}\n"));
}

mod signatures {
    use ngfxe_signing::Seed;

    use super::*;
    use crate::signed::{SignedError, Trust, Verdict, check, first_key};

    fn signed(seed: &Seed, sequence: u64) -> (Vec<u8>, Vec<u8>, Index) {
        let mut v = index_of(vec![entry("a")]);
        v["sequence"] = json!(sequence);
        v["signing"] = json!({"scheme": "ed25519", "key": seed.public().hex()});
        let bytes = serde_json::to_vec_pretty(&v).unwrap();
        let sig = seed.sign(&bytes).to_json().into_bytes();
        let index = Index::read(&bytes).unwrap().index;
        (bytes, sig, index)
    }

    #[test]
    fn a_signed_index_is_checked_against_the_keys_trusted() {
        let ours = Seed::from_bytes([3; 32]);
        let theirs = Seed::from_bytes([4; 32]);
        let (bytes, sig, index) = signed(&ours, 100);
        let keys = [ours.public()];
        let t = |last| Trust {
            keys: &keys,
            required: true,
            last,
        };
        assert_eq!(
            check(&bytes, &index, Some(&sig), t(None)),
            Ok(Verdict::Signed(ours.public()))
        );
        assert_eq!(
            check(&bytes, &index, Some(&sig), t(Some(100))),
            Ok(Verdict::Signed(ours.public()))
        );
        assert_eq!(
            check(&bytes, &index, Some(&sig), t(Some(101))),
            Err(SignedError::Older(100, 101))
        );
        assert_eq!(check(&bytes, &index, None, t(None)), Err(SignedError::Missing));
        let open = Trust {
            keys: &[],
            required: false,
            last: None,
        };
        assert_eq!(check(&bytes, &index, None, open), Ok(Verdict::Unsigned));
        let (b2, s2, i2) = signed(&theirs, 100);
        assert!(matches!(
            check(&b2, &i2, Some(&s2), t(None)),
            Err(SignedError::Signature(ngfxe_signing::SigError::Untrusted(_)))
        ));
        let mut changed = bytes.clone();
        changed.push(b' ');
        assert!(matches!(
            check(&changed, &index, Some(&sig), t(None)),
            Err(SignedError::Signature(ngfxe_signing::SigError::Mismatch(_)))
        ));
        assert_eq!(first_key(&i2), Some(theirs.public()));
        assert_eq!(
            SignedError::Older(1, 2).to_string(),
            "the index is older than the last one taken from this registry (sequence 1, then 2): kept the last"
        );
    }
}
