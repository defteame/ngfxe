// SPDX-License-Identifier: MPL-2.0

//! **The pre-built images' listings** (`deploy/images/listings.toml`, `ngfxe.listings/1`): what each hosted
//! environment's offer lists, and each image's notes — a reviewed file in git, its history the listings' audit log.
//! One entry a build (a die id, as the factory names the die: `rh20-0408`): whether dev's offer lists its image,
//! whether prod's does, and the notes the app shows beside it (one line, at most [`NOTES_MAX`] characters). A build the
//! file does not name is listed nowhere.
//!
//! The offer itself is made by the deploy from the images' index (never by a publish), which reads this file
//! through [`Listings::parse`] and keeps each environment's builds ([`Listings::listed`]);
//! `cargo xtask check-listings` holds the file to [`Listings::check`] and to the hosted factory's builds
//! ([`check`]: every build it names a die the factory makes -- a registered build with pins, its reference variant, a
//! variant of its, or laid without its product file, `ngfxe_catalogue::ids::read_die_id`; the fast tier's step).
//! Nothing in it is secret.
//!
//! **Prod lists only what dev lists** ([`Listings::check`]): an image reaches prod's offer after dev's has shown it
//! (the promotion of what was checked).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use ngfxe_images::manifest::{NOTES_MAX, is_notes};

use crate::util::report::{Check, Report};

/// `check-listings`: the command's check, and validate's row of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-listings", check);

/// The schema this build reads.
pub(crate) const SCHEMA: &str = "ngfxe.listings/1";

/// The hosted environments a listing names.
pub(crate) const ENVIRONMENTS: [&str; 2] = ["dev", "prod"];

/// One build's listing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Listing {
    /// Dev's offer lists its image.
    #[serde(default)]
    pub(crate) dev: bool,
    /// Prod's offer lists its image (only where dev's does).
    #[serde(default)]
    pub(crate) prod: bool,
    /// The notes shown beside it: one line, at most [`NOTES_MAX`] characters; empty: none.
    #[serde(default)]
    pub(crate) notes: String,
}

impl Listing {
    /// Whether `env`'s offer lists it (`dev`, `prod`; another lists nothing).
    #[must_use]
    pub(crate) fn in_env(&self, env: &str) -> bool {
        match env {
            "dev" => self.dev,
            "prod" => self.prod,
            _ => false,
        }
    }
}

/// The file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Listings {
    /// [`SCHEMA`].
    pub(crate) schema: String,
    /// The builds, by die id.
    #[serde(default)]
    pub(crate) builds: BTreeMap<String, Listing>,
}

/// Whether `id` has a die id's form: lower-case letters, digits, hyphens and the dots of a version (`ab10-v4.0421.4`),
/// a letter first, neither a hyphen nor a dot last, no two together.
fn die_id_form(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'.')
        && !id.ends_with(['-', '.'])
        && !id.contains("--")
        && !id.contains("..")
        && !id.contains("-.")
        && !id.contains(".-")
}

impl Listings {
    /// The file `text` holds (TOML), checked ([`Listings::check`]).
    ///
    /// # Errors
    ///
    /// Not TOML of this shape (an unknown key included), or what [`Listings::check`] finds, in words.
    pub(crate) fn parse(text: &str) -> Result<Listings, String> {
        let l: Listings = toml::from_str(text).map_err(|e| format!("not an {SCHEMA} file: {e}"))?;
        l.check().map_err(|e| e.join("; "))?;
        Ok(l)
    }

    /// What is wrong with the file, each in words: its schema, a build's id, its notes, a build prod lists that dev
    /// does not.
    ///
    /// # Errors
    ///
    /// Every finding.
    pub(crate) fn check(&self) -> Result<(), Vec<String>> {
        let mut out = Vec::new();
        if self.schema != SCHEMA {
            out.push(format!("schema {:?}: this build reads {SCHEMA}", self.schema));
        }
        for (id, l) in &self.builds {
            if !die_id_form(id) {
                out.push(format!(
                    "builds.{id}: not a die id (lower-case letters, digits, hyphens and a version's dots)"
                ));
            }
            if !is_notes(&l.notes) {
                out.push(format!(
                    "builds.{id}.notes: one line of at most {NOTES_MAX} characters, no control character"
                ));
            }
            if l.prod && !l.dev {
                out.push(format!(
                    "builds.{id}: prod lists it and dev does not (prod lists what dev has shown)"
                ));
            }
        }
        if out.is_empty() { Ok(()) } else { Err(out) }
    }

    /// The builds `env`'s offer lists, by die id, with their listings.
    pub(crate) fn listed<'a>(&'a self, env: &'a str) -> impl Iterator<Item = (&'a str, &'a Listing)> + 'a {
        self.builds
            .iter()
            .filter(move |(_, l)| l.in_env(env))
            .map(|(id, l)| (id.as_str(), l))
    }
}

/// The listings' file, from the repository's root.
pub(crate) const LISTINGS: &str = "deploy/images/listings.toml";

/// Whether the factory makes the die `id`.
fn a_die_the_factory_makes(id: &str) -> bool {
    let die = ngfxe_catalogue::ids::read_die_id(id);
    ngfxe_catalogue::catalogue::IMAGE_CATALOGUE
        .build(die.build)
        .is_some_and(|(_, b)| b.pins.is_some())
}

/// The findings of `text` (the file's), and the builds each environment lists.
fn findings(text: &str) -> (Vec<String>, Option<Listings>) {
    let listings: Listings = match toml::from_str(text) {
        Ok(l) => l,
        Err(e) => {
            return (vec![format!("{LISTINGS}: not an {} file: {e}", SCHEMA)], None);
        }
    };
    let mut out: Vec<String> = match listings.check() {
        Ok(()) => Vec::new(),
        Err(e) => e.into_iter().map(|f| format!("{LISTINGS}: {f}")).collect(),
    };
    for id in listings.builds.keys() {
        if !a_die_the_factory_makes(id) {
            out.push(format!(
                "{LISTINGS}: builds.{id}: no die the factory makes (a registered build with pins, a variant of one, or \
                 one laid bare)"
            ));
        }
    }
    (out, Some(listings))
}

/// The check.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-listings");
    let text = std::fs::read_to_string(root.join(LISTINGS)).with_context(|| format!("cannot read {LISTINGS}"))?;
    let (found, listings) = findings(&text);
    for f in found {
        r.fail(f);
    }
    if let Some(l) = listings {
        let counts: Vec<String> = ENVIRONMENTS
            .iter()
            .map(|env| format!("{} in {env}", l.listed(env).count()))
            .collect();
        r.note(format!(
            "{} builds named, {}; each a die the factory makes",
            l.builds.len(),
            counts.join(", ")
        ));
    }
    Ok(r)
}

#[cfg(test)]
mod the_check {
    use super::*;

    #[test]
    fn the_file_holds_and_the_catalogue_is_asked() {
        let root = crate::util::tree::repo_root();
        let (found, l) = findings(&std::fs::read_to_string(root.join(LISTINGS)).unwrap());
        assert!(found.is_empty(), "{found:?}");
        assert!(l.unwrap().listed("dev").count() > 0);
        // a registered build with pins, whichever `CATALOGUE` lists first (this code names no product)
        let made = ngfxe_catalogue::CATALOGUE
            .builds()
            .find(|(_, b)| b.pins.is_some())
            .map(|(_, b)| b.id)
            .expect("a build the factory makes");
        let (found, _) = findings(&format!(
            "schema = \"ngfxe.listings/1\"\n[builds.{made}]\ndev = true\n[builds.zz99-0101]\ndev = true\nprod = true\n"
        ));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("builds.zz99-0101: no die the factory makes"),
            "{found:?}"
        );
        assert!(a_die_the_factory_makes(made) && a_die_the_factory_makes(&format!("{made}-bare")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
schema = "ngfxe.listings/1"

[builds.ab10-0101]
dev = true
prod = true
notes = "As it shipped"

[builds.cd20-0202]
dev = true
"#;

    #[test]
    fn each_environment_lists_its_builds() {
        let l = Listings::parse(FILE).unwrap();
        assert_eq!(
            l.listed("dev").map(|(id, _)| id).collect::<Vec<_>>(),
            ["ab10-0101", "cd20-0202"]
        );
        assert_eq!(l.listed("prod").map(|(id, _)| id).collect::<Vec<_>>(), ["ab10-0101"]);
        assert_eq!(l.listed("local").count(), 0, "a hosted environment's alone");
        assert_eq!(l.builds["ab10-0101"].notes, "As it shipped");
        assert!(l.builds["cd20-0202"].notes.is_empty());
    }

    #[test]
    fn a_malformed_file_is_refused_in_words() {
        for (text, words) in [
            ("schema = \"ngfxe.listings/2\"", "this build reads"),
            (
                "schema = \"ngfxe.listings/1\"\n[builds.ab10-0101]\nprod = true",
                "dev does not",
            ),
            (
                "schema = \"ngfxe.listings/1\"\n[builds.AB10]\ndev = true",
                "not a die id",
            ),
            (
                "schema = \"ngfxe.listings/1\"\n[builds.\"ab10-v1..2\"]\ndev = true",
                "not a die id",
            ),
            (
                "schema = \"ngfxe.listings/1\"\n[builds.ab10-0101]\nnotes = \"a\\nb\"",
                "one line",
            ),
            (
                "schema = \"ngfxe.listings/1\"\n[builds.ab10-0101]\nlisted = true",
                "not an ngfxe.listings/1",
            ),
            (
                "schema = \"ngfxe.listings/1\"\nadmin = \"x\"",
                "not an ngfxe.listings/1",
            ),
        ] {
            let e = Listings::parse(text).unwrap_err();
            assert!(e.contains(words), "{text}: {e}");
        }
    }
}
