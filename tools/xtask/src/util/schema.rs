// SPDX-License-Identifier: MPL-2.0

//! The repository's JSON Schemas (`schemas/`) applied to the assets' YAML records: a record read by `ngfxe-yaml`, taken
//! as JSON ([`json_of`]) and held to its schema ([`validate`]).
//!
//! The validator knows the keywords those schemas use and refuses any other, so a schema never says more than is
//! checked: `$ref` (to the schema's own `#/$defs/<name>`), `type` (one or a list; `integer` a whole number), `const`,
//! `enum`, `properties`, `required`, `additionalProperties` (`false` alone), `items`, `minItems`, `minimum`,
//! `minLength`, `pattern` and `anyOf`; `$schema`, `$id`, `$defs`, `title` and `description` are words, not rules.

use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_yaml::Value as Yaml;
use serde_json::Value;

/// The schemas' folder, from the repository's root.
pub(crate) const DIR: &str = "schemas";

/// The keywords that carry no rule.
const WORDS: [&str; 5] = ["$schema", "$id", "$defs", "title", "description"];

/// A value of the YAML as JSON: a paragraph is a string.
pub(crate) fn json_of(v: &Yaml) -> Value {
    match v {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(*b),
        Yaml::Int(n) => Value::from(*n),
        Yaml::Str(s) | Yaml::Text(s) => Value::String(s.clone()),
        Yaml::Seq(items) => Value::Array(items.iter().map(json_of).collect()),
        Yaml::Map(entries) => Value::Object(entries.iter().map(|(k, v)| (k.clone(), json_of(v))).collect()),
    }
}

/// The schema `name` of [`DIR`], read.
///
/// # Errors
/// It cannot be read, or it is not JSON.
pub(crate) fn load(root: &Path, name: &str) -> Result<Value> {
    let path = root.join(DIR).join(name);
    let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {DIR}/{name}"))?;
    serde_json::from_str(&text).with_context(|| format!("{DIR}/{name} is not JSON"))
}

/// What in `doc` the schema refuses, each as `<where>: <why>` (`<where>` a JSON pointer, `/` the whole); none when it
/// is valid. A keyword the validator does not know, or a `$ref` to nothing, is a finding too.
pub(crate) fn validate(schema: &Value, doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    check(schema, schema, doc, "", &mut out);
    out
}

/// The type names of `v`, as a schema's `type` gives them (a whole number is an `integer` and a `number`).
fn is_type(v: &Value, ty: &str) -> bool {
    match ty {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "string" => v.is_string(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => false,
    }
}

fn at(path: &str) -> &str {
    if path.is_empty() { "/" } else { path }
}

/// `doc` (at `path`) against `s`, a schema or one of its `$defs`, the whole schema being `root`.
fn check(root: &Value, s: &Value, doc: &Value, path: &str, out: &mut Vec<String>) {
    let Some(s) = s.as_object() else {
        out.push(format!("{}: the schema here is not an object", at(path)));
        return;
    };
    for (k, rule) in s {
        match k.as_str() {
            k if WORDS.contains(&k) => {}
            "$ref" => {
                let target = rule
                    .as_str()
                    .and_then(|r| r.strip_prefix("#/$defs/"))
                    .and_then(|name| root.get("$defs")?.get(name));
                match target {
                    Some(t) => check(root, t, doc, path, out),
                    None => out.push(format!("{}: `$ref` {rule} names no definition", at(path))),
                }
            }
            "type" => {
                let types: Vec<&str> = match rule {
                    Value::String(t) => vec![t.as_str()],
                    Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
                    _ => Vec::new(),
                };
                if !types.iter().any(|t| is_type(doc, t)) {
                    out.push(format!("{}: not {}", at(path), types.join(" or ")));
                }
            }
            "const" => {
                if doc != rule {
                    out.push(format!("{}: not {rule}", at(path)));
                }
            }
            "enum" => {
                if !rule.as_array().is_some_and(|a| a.contains(doc)) {
                    out.push(format!("{}: {doc} is not one of {rule}", at(path)));
                }
            }
            "properties" => {
                if let (Some(props), Some(o)) = (rule.as_object(), doc.as_object()) {
                    for (name, value) in o {
                        if let Some(p) = props.get(name) {
                            check(root, p, value, &format!("{path}/{name}"), out);
                        }
                    }
                }
            }
            "additionalProperties" => {
                if rule != &Value::Bool(false) {
                    out.push(format!("{}: `additionalProperties` other than false", at(path)));
                } else if let Some(o) = doc.as_object() {
                    let props = s.get("properties").and_then(Value::as_object);
                    for name in o.keys() {
                        if !props.is_some_and(|p| p.contains_key(name)) {
                            out.push(format!("{}: the field `{name}` is not the schema's", at(path)));
                        }
                    }
                }
            }
            "required" => {
                if let Some(o) = doc.as_object() {
                    for name in rule.as_array().into_iter().flatten().filter_map(Value::as_str) {
                        if !o.contains_key(name) {
                            out.push(format!("{}: the field `{name}` is missing", at(path)));
                        }
                    }
                }
            }
            "items" => {
                if let Some(a) = doc.as_array() {
                    for (i, item) in a.iter().enumerate() {
                        check(root, rule, item, &format!("{path}/{i}"), out);
                    }
                }
            }
            "minItems" => {
                if let (Some(n), Some(a)) = (rule.as_u64(), doc.as_array())
                    && (a.len() as u64) < n
                {
                    out.push(format!("{}: fewer than {n} items", at(path)));
                }
            }
            "minimum" => {
                if let (Some(n), Some(v)) = (rule.as_i64(), doc.as_i64())
                    && v < n
                {
                    out.push(format!("{}: {v} is under {n}", at(path)));
                }
            }
            "minLength" => {
                if let (Some(n), Some(v)) = (rule.as_u64(), doc.as_str())
                    && (v.chars().count() as u64) < n
                {
                    out.push(format!("{}: shorter than {n} characters", at(path)));
                }
            }
            "pattern" => match (rule.as_str().map(regex::Regex::new), doc.as_str()) {
                (Some(Ok(re)), Some(v)) => {
                    if !re.is_match(v) {
                        out.push(format!("{}: `{v}` does not match {re}", at(path)));
                    }
                }
                (Some(Ok(_)), None) => {}
                _ => out.push(format!("{}: the pattern {rule} is not one", at(path))),
            },
            "anyOf" => {
                let options = rule.as_array().map(Vec::as_slice).unwrap_or_default();
                let fits = options.iter().any(|o| {
                    let mut why = Vec::new();
                    check(root, o, doc, path, &mut why);
                    why.is_empty()
                });
                if !fits {
                    out.push(format!("{}: none of `anyOf` takes it", at(path)));
                }
            }
            other => out.push(format!(
                "{}: the schema's keyword `{other}` is not one the check knows",
                at(path)
            )),
        }
    }
}

/// A record's YAML `text` (`rel` from the root) held to the schema `name`: what it refuses, each finding named by the
/// record and its place. A text that is not the subset is one finding.
///
/// # Errors
/// The schema cannot be read.
pub(crate) fn findings(root: &Path, name: &str, rel: &str, text: &str) -> Result<Vec<String>> {
    let schema = load(root, name)?;
    Ok(match ngfxe_yaml::parse(text) {
        Ok(v) => validate(&schema, &json_of(&v))
            .into_iter()
            .map(|why| format!("{rel}: {why} ({DIR}/{name})"))
            .collect(),
        Err(e) => vec![format!("{rel}: {e}")],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://ngfxe.com/schemas/test.schema.json",
            "$ref": "#/$defs/doc",
            "$defs": {
                "doc": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["n", "list"],
                    "properties": {
                        "n": { "type": "integer", "minimum": 0 },
                        "s": { "type": "string", "pattern": "^[a-f]+$", "minLength": 2 },
                        "list": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/item" } },
                        "kind": { "enum": ["a", "b"] },
                        "one": { "const": 1 },
                        "maybe": { "anyOf": [{ "type": "null" }, { "type": "string" }] }
                    }
                },
                "item": { "type": ["string", "null"] }
            }
        })
    }

    #[test]
    fn a_valid_document_passes_and_each_rule_refuses_its_case() {
        let s = schema();
        assert_eq!(
            validate(
                &s,
                &json!({"n": 1, "list": ["x", null], "s": "ab", "kind": "a", "one": 1, "maybe": null})
            ),
            Vec::<String>::new()
        );
        for (doc, why) in [
            (json!({"n": 1}), "/: the field `list` is missing"),
            (
                json!({"n": 1, "list": ["x"], "z": 0}),
                "/: the field `z` is not the schema's",
            ),
            (json!({"n": -1, "list": ["x"]}), "/n: -1 is under 0"),
            (json!({"n": "1", "list": ["x"]}), "/n: not integer"),
            (json!({"n": 1, "list": []}), "/list: fewer than 1 items"),
            (json!({"n": 1, "list": [3]}), "/list/0: not string or null"),
            (json!({"n": 1, "list": ["x"], "s": "xy"}), "/s: `xy` does not match"),
            (
                json!({"n": 1, "list": ["x"], "s": "a"}),
                "/s: shorter than 2 characters",
            ),
            (
                json!({"n": 1, "list": ["x"], "kind": "c"}),
                "/kind: \"c\" is not one of",
            ),
            (json!({"n": 1, "list": ["x"], "one": 2}), "/one: not 1"),
            (
                json!({"n": 1, "list": ["x"], "maybe": 3}),
                "/maybe: none of `anyOf` takes it",
            ),
        ] {
            let got = validate(&s, &doc);
            assert!(got.iter().any(|g| g.starts_with(why)), "{doc}: {got:?}");
        }
    }

    #[test]
    fn a_keyword_the_check_does_not_know_and_a_dangling_ref_are_findings() {
        let s = json!({"type": "object", "maxProperties": 3});
        assert!(validate(&s, &json!({}))[0].contains("`maxProperties` is not one the check knows"));
        let s = json!({"$ref": "#/$defs/none"});
        assert!(validate(&s, &json!({}))[0].contains("names no definition"));
    }

    #[test]
    fn the_yaml_is_read_as_json() {
        let v = ngfxe_yaml::parse("a: 1\nb: >-\n  x y\nc:\n  - null\n  - true\nd: []\n").unwrap();
        assert_eq!(json_of(&v), json!({"a": 1, "b": "x y", "c": [null, true], "d": []}));
    }
}
