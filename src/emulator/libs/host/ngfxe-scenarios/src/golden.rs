// SPDX-License-Identifier: MPL-2.0

//! The golden in its flat form ([`Golden`]): scenario → build → checkpoint → hashes, with each build's die and
//! machine-behaviour number, and what a run on a build is held to ([`Golden::for_run`]).
//!
//! The flat form is one file: the one `--golden` names, or a recording's `proposal.json`. The repository keeps the
//! golden as shards ([`super::shards`]), written with the JSON writers here. [`Golden::render`] is canonical, so an
//! accept of unchanged hashes leaves a file byte-identical.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::defs::Scenario;

/// The golden: scenario → build → checkpoint → hashes, with `_dies` and `_behaviour`, as one file holds it and as the
/// shards read back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Golden {
    /// `_comment`'s lines, as read (the writer writes its own).
    pub comment: Vec<String>,
    /// `_dies`: build → the SHA-256 of the die its hashes were recorded on.
    pub dies: BTreeMap<String, String>,
    /// `_behaviour`: build → the machine-behaviour number its hashes were accepted at (`dies::DieSource::behaviour`),
    /// written by `accept`; a build may have none. Provenance, like `_dies`: no run is held to it.
    pub behaviour: BTreeMap<String, u32>,
    /// The hashes.
    pub hashes: BTreeMap<String, BTreeMap<String, BTreeMap<String, Vec<String>>>>,
}

impl Golden {
    /// Reads a golden file's text; `_` keys other than `_comment`, `_dies` and `_behaviour` are ignored.
    ///
    /// # Errors
    /// Not JSON, or not the golden's shape.
    pub fn parse(text: &str) -> Result<Golden, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("the golden: {e}"))?;
        Golden::from_map(v.as_object().ok_or("the golden is not an object")?)
    }

    /// Reads a golden file's object once it is parsed ([`Golden::parse`]'s keys and shapes).
    ///
    /// # Errors
    /// Not the golden's shape.
    pub(crate) fn from_map(top: &serde_json::Map<String, serde_json::Value>) -> Result<Golden, String> {
        let mut g = Golden::default();
        for (k, v) in top {
            if k == "_comment" {
                g.comment = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect();
                continue;
            }
            if k == "_dies" {
                for (b, s) in v.as_object().ok_or("the golden's _dies is not an object")? {
                    g.dies.insert(b.clone(), s.as_str().unwrap_or_default().to_owned());
                }
                continue;
            }
            if k == "_behaviour" {
                for (b, n) in v.as_object().ok_or("the golden's _behaviour is not an object")? {
                    let n = n
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| format!("the golden's _behaviour.{b} is not a machine-behaviour number"))?;
                    g.behaviour.insert(b.clone(), n);
                }
                continue;
            }
            if k.starts_with('_') {
                continue;
            }
            let mut per = BTreeMap::new();
            for (b, cps) in v
                .as_object()
                .ok_or_else(|| format!("the golden's {k} is not an object"))?
            {
                let mut m = BTreeMap::new();
                for (c, hs) in cps
                    .as_object()
                    .ok_or_else(|| format!("the golden's {k}.{b} is not an object"))?
                {
                    let hs: Vec<String> = hs
                        .as_array()
                        .ok_or_else(|| format!("the golden's {k}.{b}.{c} is not a list"))?
                        .iter()
                        .map(|h| h.as_str().unwrap_or_default().to_owned())
                        .collect();
                    m.insert(c.clone(), hs);
                }
                per.insert(b.clone(), m);
            }
            g.hashes.insert(k.clone(), per);
        }
        Ok(g)
    }

    /// The hashes the scenario `s` pins on `build`: its own, then its `goldens-from` source's for the checkpoints it
    /// has none for.
    #[must_use]
    pub fn for_run(&self, s: &Scenario, build: &str) -> BTreeMap<String, Vec<String>> {
        let mut own = self
            .hashes
            .get(&s.name)
            .and_then(|p| p.get(build))
            .cloned()
            .unwrap_or_default();
        if let Some(from) = &s.goldens_from
            && let Some(other) = self.hashes.get(from).and_then(|p| p.get(build))
        {
            for (k, v) in other {
                own.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        own
    }

    /// The file: JSON indented one space a level, every character above U+007E escaped, the keys in order
    /// (`_comment`, `_dies`, `_behaviour`, then the scenarios, builds and checkpoints sorted), each checkpoint's hashes
    /// sorted and unique, and a final newline.
    #[must_use]
    pub fn render(&self) -> String {
        const COMMENT: [&str; 6] = [
            "Expected screen hashes of tests/scenarios/scenarios.toml's checkpoints:",
            "scenario -> build -> checkpoint -> [FNV-1a 64 of the region's RGB888 pixels].",
            "Written by `ngfxe scenario accept` after a person looked at the frames of",
            "`ngfxe scenario record`; never by hand, and never an image.  _dies: the SHA-256",
            "of the die each build's hashes were recorded on (`ngfxe factory build`) --",
            "provenance: a die built by another emulator differs in its flash bytes, not its content.",
        ];
        let mut o = String::from("{\n");
        let mut first = true;
        let mut key = |o: &mut String, depth: usize, k: &str| {
            if !first {
                o.push_str(",\n");
            }
            first = false;
            indent(o, depth);
            json_str(o, k);
            o.push_str(": ");
        };
        key(&mut o, 1, "_comment");
        json_list(&mut o, 1, COMMENT.iter().copied());
        if !self.dies.is_empty() {
            key(&mut o, 1, "_dies");
            o.push_str("{\n");
            for (n, (b, s)) in self.dies.iter().enumerate() {
                if n > 0 {
                    o.push_str(",\n");
                }
                indent(&mut o, 2);
                json_str(&mut o, b);
                o.push_str(": ");
                json_str(&mut o, s);
            }
            o.push('\n');
            indent(&mut o, 1);
            o.push('}');
        }
        if !self.behaviour.is_empty() {
            key(&mut o, 1, "_behaviour");
            behaviour_map(&mut o, &self.behaviour);
        }
        for (sc, per) in &self.hashes {
            key(&mut o, 1, sc);
            if per.is_empty() {
                o.push_str("{}");
                continue;
            }
            o.push_str("{\n");
            for (nb, (b, cps)) in per.iter().enumerate() {
                if nb > 0 {
                    o.push_str(",\n");
                }
                indent(&mut o, 2);
                json_str(&mut o, b);
                o.push_str(": ");
                if cps.is_empty() {
                    o.push_str("{}");
                    continue;
                }
                o.push_str("{\n");
                for (nc, (c, hs)) in cps.iter().enumerate() {
                    if nc > 0 {
                        o.push_str(",\n");
                    }
                    indent(&mut o, 3);
                    json_str(&mut o, c);
                    o.push_str(": ");
                    let mut set: Vec<&str> = hs.iter().map(String::as_str).collect();
                    set.sort_unstable();
                    set.dedup();
                    json_list(&mut o, 3, set.into_iter());
                }
                o.push('\n');
                indent(&mut o, 2);
                o.push('}');
            }
            o.push('\n');
            indent(&mut o, 1);
            o.push('}');
        }
        o.push_str("\n}\n");
        o
    }
}

/// `_behaviour`'s object at depth 1: `{`, each build's number on its own line at depth 2, `}`.
pub(crate) fn behaviour_map(o: &mut String, m: &BTreeMap<String, u32>) {
    o.push_str("{\n");
    for (n, (b, v)) in m.iter().enumerate() {
        if n > 0 {
            o.push_str(",\n");
        }
        indent(o, 2);
        json_str(o, b);
        o.push_str(": ");
        o.push_str(&v.to_string());
    }
    o.push('\n');
    indent(o, 1);
    o.push('}');
}

/// `depth` spaces: one a level.
pub(crate) fn indent(o: &mut String, depth: usize) {
    for _ in 0..depth {
        o.push(' ');
    }
}

/// A JSON list of strings at `depth` (`[]` when empty).
pub(crate) fn json_list<'a>(o: &mut String, depth: usize, items: impl Iterator<Item = &'a str>) {
    let items: Vec<&str> = items.collect();
    if items.is_empty() {
        o.push_str("[]");
        return;
    }
    o.push_str("[\n");
    for (i, s) in items.iter().enumerate() {
        if i > 0 {
            o.push_str(",\n");
        }
        indent(o, depth + 1);
        json_str(o, s);
    }
    o.push('\n');
    indent(o, depth);
    o.push(']');
}

/// A JSON string, with control characters and every character above U+007E escaped.
pub(crate) fn json_str(o: &mut String, s: &str) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7E => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    let _ = write!(o, "\\u{u:04x}");
                }
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_golden_writer_layout() {
        let mut g = Golden::default();
        g.hashes.insert(
            String::from("s"),
            BTreeMap::from([(
                String::from("b"),
                BTreeMap::from([(
                    String::from("c"),
                    vec![String::from("B"), String::from("A"), String::from("A")],
                )]),
            )]),
        );
        let text = g.render();
        let back = Golden::parse(&text).unwrap();
        assert_eq!(back.hashes["s"]["b"]["c"], ["A", "B"]);
        assert!(text.starts_with("{\n \"_comment\": [\n  \"Expected screen hashes"));
        assert!(text.ends_with("\n  }\n }\n}\n"), "{text}");
    }

    #[test]
    fn the_golden_file_is_written_byte_for_byte() {
        let mut g = Golden::default();
        g.dies.insert(String::from("b1"), String::from("aa"));
        g.behaviour.insert(String::from("b1"), 3);
        g.hashes.insert(
            String::from("s"),
            BTreeMap::from([
                (
                    String::from("b1"),
                    BTreeMap::from([
                        (String::from("c"), vec![String::from("B"), String::from("A")]),
                        (String::from("\u{e9}"), Vec::new()),
                    ]),
                ),
                (String::from("b2"), BTreeMap::new()),
            ]),
        );
        g.hashes.insert(String::from("t"), BTreeMap::new());
        let want = "{\n \"_comment\": [\n  \
                    \"Expected screen hashes of tests/scenarios/scenarios.toml's checkpoints:\",\n  \
                    \"scenario -> build -> checkpoint -> [FNV-1a 64 of the region's RGB888 pixels].\",\n  \
                    \"Written by `ngfxe scenario accept` after a person looked at the frames of\",\n  \
                    \"`ngfxe scenario record`; never by hand, and never an image.  _dies: the SHA-256\",\n  \
                    \"of the die each build's hashes were recorded on (`ngfxe factory build`) --\",\n  \
                    \"provenance: a die built by another emulator differs in its flash bytes, not its content.\"\n ],\n \
                    \"_dies\": {\n  \"b1\": \"aa\"\n },\n \"_behaviour\": {\n  \"b1\": 3\n },\n \"s\": {\n  \
                    \"b1\": {\n   \"c\": [\n    \"A\",\n    \"B\"\n   ],\n   \"\\u00e9\": []\n  },\n  \
                    \"b2\": {}\n },\n \"t\": {}\n}\n";
        assert_eq!(g.render(), want);
        // read back, it writes the same text
        assert_eq!(Golden::parse(want).unwrap().render(), want);
    }
}
