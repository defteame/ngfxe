// SPDX-License-Identifier: MPL-2.0

//! `sounds check|credits|build`: the built-in sounds held to their manifest and to their rules
//! (`docs/decisions.md#sound-set`, `#sound-licences`, `#music-set`).
//!
//! - **check** (the fast tier's step `sounds`): the manifest (`modules/ngfxe-assets/sounds/sounds.yaml`) parses and is
//!   in its canonical form (`ngfxe-yaml`'s subset) and its schema's (`schemas/ngfxe.sounds-1.schema.json`); every piece's licence is one the rules allow (`CC0-1.0`, `CC-BY-4.0`, `CC-BY-3.0`, the two
//!   public-domain references; never share-alike, non-commercial or no-derivatives) and holds `worldwide`; **a CC BY
//!   piece without its author, title, page, licence's address, the credit its author asks for, an alternate, or an
//!   item without what was changed, fails**; every file of the folder is recorded with its bytes and SHA-256 (the
//!   manifest, credits and readme apart, and each earlier manifest the set extends, kept in `history/` by its SHA-256
//!   and holding no file the set changed or dropped), every frames file holds whole frames; the credits
//!   (`modules/ngfxe-assets/sounds/CREDITS.md`) and the set's Rust (`src/emulator/libs/sound/ngfxe-sounds/src/set.rs`)
//!   are current, so a sound without its credit on the page cannot pass. Files only: the decodings' digests are the
//!   test `sounds_decoders`'.
//! - **credits** writes the manifest in its canonical form and the credits file from it; the set's Rust is its crate's
//!   pair's (`gen sounds`, `ngfxe-sounds`' `tests/sound_set.rs`), its identity the SHA-256 of the records as JSON
//!   (`Manifest::identity`).
//! - **build** runs `tools/lab/ngfxe-sounds-tool`: every file made again from its source and the manifest's results
//!   written; then, unless `--check`, the credits and the set's Rust made here from that manifest.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_sounds::manifest::{self, Manifest};
use ngfxe_sounds::{DIR, MANIFEST};

use crate::util::generated::{FileState, write_or_check};
use crate::util::report::Print as _;
use crate::util::{process::program, report::Report};

/// The credits, in the folder ([`DIR`], beside the manifest).
pub(crate) const CREDITS: &str = "CREDITS.md";
/// The readme, in the folder.
const README: &str = "README.md";
/// The set's Rust.
const SET_RS: &str = "src/emulator/libs/sound/ngfxe-sounds/src/set.rs";
/// The rules' file: every rule the manifest names is one of its headings ([`crate::util::policy::RULES`]).
const RULES_PAGE: &str = crate::util::policy::RULES;
/// The tool's package.
const TOOL: &str = "ngfxe-sounds-tool";
/// The manifest's JSON Schema, in the repository's `schemas/`.
pub(crate) const SCHEMA_FILE: &str = "ngfxe.sounds-1.schema.json";
/// The licences the rules allow: public domain, CC0, CC BY.
const ALLOWED: [&str; 5] = [
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-3.0",
    "LicenseRef-PD-dedication",
    "LicenseRef-PD-expired",
];

/// `cargo xtask sounds …`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.first().map(String::as_str) {
        Some("check") => Ok(check(root)?.print()),
        Some("credits") => {
            credits(root)?;
            Ok(true)
        }
        Some("build") => {
            let st = program(root, TOOL).arg("build").args(&rest[1..]).status()?;
            if !st.success() || crate::util::args::has(rest, "--check") {
                return Ok(st.success());
            }
            // the tool wrote the files and the manifest; what is made of the manifest is made here: the credits, and
            // the set's Rust by its crate's pair (`gen sounds`)
            credits(root)?;
            Ok(crate::r#gen::pairs::run(root, &crate::r#gen::pairs::SOUNDS, false, &[])?.print())
        }
        _ => anyhow::bail!(
            "usage: cargo xtask sounds check | credits | build --sources DIR [--only ID,...] [--check] [--extends EARLIER]"
        ),
    }
}

/// `sounds credits`: the manifest written in its canonical form, and the credits file from it.
fn credits(root: &Path) -> Result<()> {
    let m = read(root)?;
    for (file, text) in [(MANIFEST, m.text()), (CREDITS, manifest::credits(&m))] {
        let state = write_or_check(&root.join(DIR).join(file), &text, false)?;
        println!(
            "sounds credits: {DIR}/{file} {}",
            if state == FileState::Current {
                "current"
            } else {
                "written"
            }
        );
    }
    Ok(())
}

fn read(root: &Path) -> Result<Manifest> {
    let text = std::fs::read_to_string(root.join(DIR).join(MANIFEST))
        .with_context(|| format!("cannot read {DIR}/{MANIFEST}"))?;
    Manifest::parse(&text).map_err(|e| anyhow::anyhow!("{DIR}/{MANIFEST}: {e}"))
}

/// What the manifest records a rule as, by the rules' page: under a rule's heading, a line that says it "records this
/// rule as `<name>`" (the manifest is pinned: its records are the sound set's identity, which replay logs name, so its
/// words stay as they were written). (the recorded name, the rule)
fn recorded_as(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rule = None;
    for l in text.lines() {
        if let Some(t) = crate::util::policy::rule_tag(l) {
            rule = Some(t);
        } else if let (Some(r), Some((_, rest))) = (rule, l.split_once("records this rule as `"))
            && let Some((name, _)) = rest.split_once('`')
        {
            out.push((name, r));
        }
    }
    out
}

/// Every file under `dir`, as paths from the repository's root.
fn files(root: &Path, dir: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))? {
            let p = e?.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The rules over the manifest alone (the module docs).
pub(crate) fn rules(m: &Manifest, tags: &[&str], r: &mut Report) {
    if m.schema != manifest::SCHEMA {
        r.fail(format!(
            "{DIR}/{MANIFEST}: schema `{}`, not `{}`",
            m.schema,
            manifest::SCHEMA
        ));
    }
    for t in &m.rules {
        if !tags.contains(&t.as_str()) {
            r.fail(format!(
                "{DIR}/{MANIFEST}: the rule `{t}` is not a heading of {RULES_PAGE}"
            ));
        }
    }
    for p in &m.pieces {
        let at = format!("{DIR}/{MANIFEST}: piece `{}`", p.id);
        let spdx = p.licence.spdx.as_str();
        if ["-SA", "-NC", "-ND"].iter().any(|x| spdx.contains(x)) {
            r.fail(format!(
                "{at}: `{spdx}`: share-alike, non-commercial and no-derivatives licences are refused"
            ));
        } else if !ALLOWED.contains(&spdx) {
            r.fail(format!(
                "{at}: `{spdx}` is not a licence the rules allow ({})",
                ALLOWED.join(", ")
            ));
        }
        if p.licence.where_ != "worldwide" {
            r.fail(format!(
                "{at}: `where` is `{}`: only what is free worldwide is carried",
                p.licence.where_
            ));
        }
        if p.licence.read.is_empty() || p.licence.url.is_empty() || p.licence.words.is_empty() {
            r.fail(format!(
                "{at}: its licence's address, words and day read are each required"
            ));
        }
        if spdx.starts_with("CC-BY") {
            for (field, empty) in [
                ("author", p.author.is_empty()),
                ("title", p.title.is_empty()),
                ("page", p.page.is_empty()),
                ("credit", p.credit.is_empty()),
                ("alternate", p.alternate.is_empty()),
            ] {
                if empty {
                    r.fail(format!("{at}: a CC BY piece without its {field}"));
                }
            }
        }
        match (&p.source, p.made.is_empty()) {
            (Some(_), false) | (None, true) => {
                r.fail(format!(
                    "{at}: either a source fetched or the words of how the project made it, not both"
                ));
            }
            _ => {}
        }
        if let Some(s) = &p.source
            && (s.url.is_empty() || s.fetched.is_empty() || s.sha256.len() != 64 || s.decoded.sha256.len() != 64)
        {
            r.fail(format!(
                "{at}: its source's address, day, SHA-256 and decoding are each required"
            ));
        }
        if !m.items.iter().any(|i| i.piece == p.id) {
            r.fail(format!("{at}: no file is made of it"));
        }
        // what a page or a credits file shows of it names nothing of the project's own records
        let shown = [
            ("title", &p.title),
            ("author", &p.author),
            ("work", &p.work),
            ("page", &p.page),
            ("licence's words", &p.licence.words),
            ("alternate", &p.alternate),
            ("made", &p.made),
        ];
        for (field, text) in shown.into_iter().chain(p.credit.iter().map(|l| ("credit", l))) {
            if let Some(what) = manifest::internal_citation(text) {
                r.fail(format!(
                    "{at}: its {field} cites {what}, which nothing a person reads may name"
                ));
            }
        }
    }
    if let Some(what) = manifest::internal_citation(&m.about) {
        r.fail(format!("{DIR}/{MANIFEST}: its `about` cites {what}"));
    }
    let mut ids = BTreeSet::new();
    for i in &m.items {
        let at = format!("{DIR}/{MANIFEST}: item `{}`", i.id);
        if !ids.insert(i.id.as_str()) {
            r.fail(format!("{at}: twice"));
        }
        let Some(p) = m.piece(&i.piece) else {
            r.fail(format!("{at}: no piece `{}`", i.piece));
            continue;
        };
        if i.changes != manifest::changes(i, p.source.is_none()) {
            r.fail(format!(
                "{at}: `changes` is not its recipe's words: run the sounds' tool"
            ));
        }
        for (field, text) in [("use", &i.use_), ("changes", &i.changes)] {
            if let Some(what) = manifest::internal_citation(text) {
                r.fail(format!(
                    "{at}: its {field} cites {what}, which nothing a person reads may name"
                ));
            }
        }
        if i.file != format!("{}.opus", i.id) {
            r.fail(format!("{at}: its file is `{}`, not `{}.opus`", i.file, i.id));
        }
        if i.forms.is_empty() {
            r.fail(format!("{at}: no decoding the machine takes"));
        }
        for f in &i.frames {
            let octets = f.codec.octets() as u64;
            if f.bytes != f.count * octets {
                r.fail(format!(
                    "{at}: {} is not {} whole frames of {octets} octets",
                    f.file, f.count
                ));
            }
        }
    }
}

/// `sounds check`.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("sounds check");
    let text = std::fs::read_to_string(root.join(DIR).join(MANIFEST))
        .with_context(|| format!("cannot read {DIR}/{MANIFEST}"))?;
    let m = match Manifest::parse(&text) {
        Ok(m) => m,
        Err(e) => {
            r.fail(format!("{DIR}/{MANIFEST}: {e}"));
            return Ok(r);
        }
    };
    for why in crate::util::schema::findings(root, SCHEMA_FILE, &format!("{DIR}/{MANIFEST}"), &text)? {
        r.fail(why);
    }
    if text != m.text() {
        r.fail(format!(
            "{DIR}/{MANIFEST} is not in its canonical form (ngfxe-yaml's subset, as the sounds' tool writes it): run \
             `cargo xtask sounds credits`"
        ));
    }
    let headings = std::fs::read_to_string(root.join(RULES_PAGE)).unwrap_or_default();
    let mut tags = crate::util::policy::rule_tags(&headings);
    let recorded: Vec<&str> = recorded_as(&headings)
        .into_iter()
        .filter(|(_, rule)| tags.contains(rule))
        .map(|(name, _)| name)
        .collect();
    tags.extend(recorded);
    rules(&m, &tags, &mut r);
    // every file recorded with its bytes and digest, every record's file there
    let mut recorded: Vec<(String, u64, String)> = Vec::new();
    for i in &m.items {
        recorded.push((i.file.clone(), i.bytes, i.sha256.clone()));
        for f in &i.frames {
            recorded.push((f.file.clone(), f.bytes, f.sha256.clone()));
        }
    }
    let mut bytes_total = 0u64;
    for (file, bytes, sha) in &recorded {
        let path = root.join(DIR).join(file);
        match std::fs::read(&path) {
            Ok(d) => {
                bytes_total += d.len() as u64;
                let got = ngfxe_digest::sha256_hex(&d).to_string();
                if d.len() as u64 != *bytes || got != *sha {
                    r.fail(format!(
                        "{DIR}/{file}: {} bytes, SHA-256 {got}; the manifest records {bytes} bytes, {sha}",
                        d.len()
                    ));
                }
            }
            Err(_) => r.fail(format!("{DIR}/{file}: the manifest records it and it is not there")),
        }
    }
    // each earlier set it extends: kept by its SHA-256, every file of it still here unchanged
    let mut kept: Vec<String> = Vec::new();
    for sha in &m.extends {
        let name = format!("{}/{sha}.json", manifest::HISTORY);
        kept.push(name.clone());
        let Ok(bytes) = std::fs::read(root.join(DIR).join(&name)) else {
            r.fail(format!(
                "{DIR}/{name}: the set extends {sha} and its manifest is not kept"
            ));
            continue;
        };
        if ngfxe_digest::sha256_hex(&bytes).to_string() != *sha {
            r.fail(format!("{DIR}/{name}: its SHA-256 is not its name"));
            continue;
        }
        match std::str::from_utf8(&bytes)
            .map_err(|e| e.to_string())
            .and_then(Manifest::from_identity)
        {
            Ok(earlier) => {
                if let Err(why) = manifest::additions_only(&earlier, &m) {
                    r.fail(format!(
                        "{DIR}/{MANIFEST} extends {sha} but does not only add to it: {why}"
                    ));
                }
            }
            Err(e) => r.fail(format!("{DIR}/{name}: {e}")),
        }
    }
    for f in files(root, DIR)? {
        let name = f.strip_prefix(DIR).and_then(|n| n.strip_prefix('/')).unwrap_or(&f);
        if [MANIFEST, CREDITS, README].contains(&name) || kept.iter().any(|k| k == name) {
            continue;
        }
        if !recorded.iter().any(|(file, ..)| file == name) {
            r.fail(format!(
                "{f}: a file the manifest does not record (every sound is recorded with its credit)"
            ));
        }
    }
    if std::fs::read_to_string(root.join(DIR).join(CREDITS)).unwrap_or_default() != manifest::credits(&m) {
        r.fail(format!(
            "{DIR}/{CREDITS} is not the manifest's: run `cargo xtask sounds credits`"
        ));
    }
    let set = ngfxe_digest::sha256_hex(m.identity().as_bytes()).to_string();
    if std::fs::read_to_string(root.join(SET_RS)).unwrap_or_default() != manifest::set_rs(&m, &set) {
        r.fail(format!("{SET_RS} is not the manifest's: run `cargo xtask gen sounds`"));
    }
    if !root.join(DIR).join(README).is_file() {
        r.fail(format!(
            "{DIR}/{README}: the folder's readme is required (the licence beside the code's)"
        ));
    }
    let cc_by = m.pieces.iter().filter(|p| p.licence.spdx.starts_with("CC-BY")).count();
    r.note(format!(
        "sounds: {} pieces ({cc_by} under CC BY, each credited), {} files, {bytes_total} bytes",
        m.pieces.len(),
        recorded.len()
    ));
    Ok(r)
}

/// The set as a build ships it (the web build's `sounds/`, the desktop's folder beside the program): the manifest,
/// credits, readme and every stored file held to the manifest (length and SHA-256), by path under the folder, with
/// their bytes. Refuses a file that is not the manifest's, or credits that are not current.
///
/// # Errors
/// A file missing, unreadable or not the manifest's.
pub(crate) fn shipped(root: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let m = read(root)?;
    let mut out = Vec::new();
    for f in [MANIFEST, CREDITS, README] {
        let b = std::fs::read(root.join(DIR).join(f)).with_context(|| format!("cannot read {DIR}/{f}"))?;
        out.push((f.to_owned(), b));
    }
    if out[1].1 != manifest::credits(&m).as_bytes() {
        anyhow::bail!("{DIR}/{CREDITS} is not the manifest's: run `cargo xtask sounds credits`");
    }
    for (file, bytes, sha) in m.items.iter().flat_map(|i| {
        core::iter::once((&i.file, i.bytes, &i.sha256)).chain(i.frames.iter().map(|f| (&f.file, f.bytes, &f.sha256)))
    }) {
        let path = root.join(DIR).join(file);
        let b = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        if b.len() as u64 != bytes || ngfxe_digest::sha256_hex(&b).to_string() != *sha {
            anyhow::bail!(
                "{DIR}/{file} is not the manifest's (its length or its SHA-256): run `cargo xtask sounds check`"
            );
        }
        out.push((file.clone(), b));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest of today's tree.
    fn today() -> Manifest {
        read(&crate::util::tree::repo_root()).unwrap()
    }

    #[test]
    fn todays_manifest_passes_the_rules() {
        let mut r = Report::new("t");
        let m = today();
        rules(&m, &m.rules.iter().map(String::as_str).collect::<Vec<_>>(), &mut r);
        assert!(r.failures.is_empty(), "{:?}", r.failures);
    }

    /// The credits -- the file (`CREDITS.md`, the desktop builds' `SOUNDS-CREDITS.txt`) and the pages' data -- list the
    /// works fetched from their authors alone, close with the line for the rest, and cite nothing of the project's own
    /// records; a sound the project made keeps its record in the manifest and is not listed.
    #[test]
    fn the_credits_name_the_works_of_others_alone_and_cite_nothing_internal() {
        let m = today();
        assert!(
            m.pieces.iter().any(|p| p.source.is_none()),
            "the set holds sounds the project made"
        );
        for text in [manifest::credits(&m), manifest::web_credits(&m)] {
            assert!(!text.contains("ngfxe:N") && !text.contains('\u{a7}'), "{text}");
            assert_eq!(manifest::internal_citation(&text), None, "{text}");
            assert!(text.contains(manifest::OTHERS), "{text}");
            for p in &m.pieces {
                assert_eq!(
                    text.contains(&p.title),
                    p.source.is_some(),
                    "{}: credited exactly when fetched from its author",
                    p.title
                );
            }
        }
    }

    #[test]
    fn a_shown_text_that_cites_an_internal_note_fails() {
        let mut m = today();
        let tags: Vec<String> = m.rules.clone();
        let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
        let made = m.pieces.iter_mut().find(|p| p.source.is_none()).unwrap();
        made.made.push_str(" (ngfxe:N0152 \u{a7}3.7)"); // not-a-citation: a planted citation
        m.items[0].use_.push_str(" (plan 9999 WP ZZ.9)"); // not-a-citation: a planted citation
        let mut r = Report::new("t");
        rules(&m, &tags, &mut r);
        assert!(
            r.failures.iter().any(|f| f.contains("its made cites a note")),
            "{:?}",
            r.failures
        );
        assert!(
            r.failures.iter().any(|f| f.contains("its use cites a plan")),
            "{:?}",
            r.failures
        );
        // the words around a citation are not one
        for clean in [
            "the plan of the stations",
            "WP",
            "a 1 kHz tone, 750 ms each",
            "ITU-T Q.23",
        ] {
            assert_eq!(manifest::internal_citation(clean), None, "{clean}");
        }
        let planted = "WP WS.2"; // not-a-citation: a planted citation
        assert_eq!(manifest::internal_citation(planted), Some("a work package (`WP X.Y`)"));
    }

    #[test]
    fn a_cc_by_piece_without_its_credit_fails() {
        let mut m = today();
        let tags: Vec<String> = m.rules.clone();
        let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
        let p = m.pieces.iter_mut().find(|p| p.licence.spdx == "CC-BY-4.0").unwrap();
        p.credit.clear();
        let mut r = Report::new("t");
        rules(&m, &tags, &mut r);
        assert!(
            r.failures.iter().any(|f| f.contains("without its credit")),
            "{:?}",
            r.failures
        );
        // and one under a share-alike licence, or free in one country only
        let mut m = today();
        m.pieces[0].licence.spdx = "CC-BY-SA-4.0".to_owned();
        m.pieces[1].licence.where_ = "us-only".to_owned();
        let mut r = Report::new("t");
        rules(&m, &tags, &mut r);
        assert!(r.failures.iter().any(|f| f.contains("share-alike")), "{:?}", r.failures);
        assert!(r.failures.iter().any(|f| f.contains("worldwide")), "{:?}", r.failures);
    }
}
