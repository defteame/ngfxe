// SPDX-License-Identifier: MPL-2.0

//! `repo-policy.toml`: the one data file behind the repository's own checks.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::util::tree::PerRoot;

#[derive(Deserialize)]
pub(crate) struct Policy {
    pub(crate) layers: Layers,
    pub(crate) crates: BTreeMap<String, Vec<String>>,
    pub(crate) size: Size,
    pub(crate) guard: Guard,
    /// The allow rows derived from records, under their rules (`crate::checks::derived_allow`).
    pub(crate) derived: Derived,
    pub(crate) clippy: Clippy,
    pub(crate) globals: Allow,
    #[serde(rename = "unsafe")]
    pub(crate) unsafe_code: Allow,
    pub(crate) spdx: Spdx,
    pub(crate) model_names: Box<ModelNames>,
    pub(crate) compositions: Compositions,
    /// The deliberate copies and the tests that hold them (`crate::checks::copies`).
    pub(crate) copies: Box<Copies>,
    /// The hand patterns counted outside their homes (`crate::checks::homes`).
    pub(crate) homes: Box<Homes>,
    /// The crates that read outside input, each held by the parser lint set or a fuzz harness
    /// (`crate::checks::fuzz_or_lint`).
    pub(crate) fuzz_or_lint: Box<FuzzOrLint>,
    /// The TypeScript twins of Rust rules and the cases that hold them (`crate::checks::twins`).
    pub(crate) twins: Box<Twins>,
    pub(crate) chip_names: ChipNames,
    /// The assembly's re-exports (the generic-machine rule; `crate::checks::reexports`).
    pub(crate) reexports: Reexports,
    /// The names that left the tree, and where they are still mentioned (`crate::checks::residue`).
    pub(crate) retired_names: RetiredNames,
    /// The living documents' listed dangling references (`crate::checks::docs`).
    pub(crate) docs: Docs,
    pub(crate) wasm: Wasm,
    /// The web workspace's npm packages.
    #[serde(default)]
    pub(crate) npm: Npm,
    /// The third-party notices' records (`crate::ship::notices`).
    #[serde(default)]
    pub(crate) notices: Notices,
}

/// `[notices]`: the shipped packages with no licence file, what the programs carry that no package declares, and the
/// crates with licence files below their root.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Notices {
    /// Crates (by name, any version).
    #[serde(default)]
    pub(crate) crates: Vec<NoticeRecord>,
    /// npm packages: the pages' builds read them (`@ngfxe/ui-kit`'s `build/notices.ts`), the desktop programs' notices
    /// too (`crate::ship::notices::npm_record`).
    #[serde(default)]
    pub(crate) npm: Vec<NoticeRecord>,
    #[serde(default)]
    pub(crate) extras: Vec<NoticeExtra>,
    /// Crates (by name, any version) that carry other projects' code under licence files deeper in their package.
    #[serde(default)]
    pub(crate) nested: Vec<NoticeNested>,
}

/// A shipped crate that carries other projects' code under licence files below its root: those files, by their paths
/// in the package (its notices list them after the root's), and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoticeNested {
    pub(crate) package: String,
    pub(crate) files: Vec<String>,
    pub(crate) why: String,
}

/// A shipped package with no licence file: the licence its notices give it and, where that licence names its copyright
/// holders, the line its repository's licence reads and where it was read.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoticeRecord {
    pub(crate) package: String,
    pub(crate) licence: String,
    #[serde(default)]
    pub(crate) copyright: Option<String>,
    #[serde(default)]
    pub(crate) read: Option<String>,
}

/// What a program carries that no package declares: its name, licence, the file of its licence's text
/// (`data/licences/`; none: the licence's standard text), when it is in a program and where its licence was read.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoticeExtra {
    pub(crate) name: String,
    pub(crate) licence: String,
    #[serde(default)]
    pub(crate) text: Option<String>,
    pub(crate) when: String,
    pub(crate) read: String,
}

/// `[npm]`: the licences npm packages may carry (`crate::ship::npm::licences`), and the exceptions by package.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Npm {
    pub(crate) licenses: Vec<String>,
    pub(crate) exceptions: Vec<NpmException>,
}

/// A package (a glob over its name) allowed one more licence id, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NpmException {
    pub(crate) package: String,
    pub(crate) license: String,
    /// Why (`npm licences` fails a row with none).
    pub(crate) reason: String,
    /// The exception holds for a shipped package (one that is not a dev package) too.
    #[serde(default)]
    pub(crate) shipped: bool,
}

#[derive(Deserialize)]
pub(crate) struct Wasm {
    pub(crate) native_only: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Layers {
    pub(crate) peers: Peers,
    pub(crate) tracks: Tracks,
    /// A crate's kind prefix and the group and default layer it fixes.
    pub(crate) kinds: Kinds,
    /// The edges the rules refuse, each until the change that removes it.
    pub(crate) exceptions: Exceptions,
    /// The crates a crate must never reach, through any chain of dependencies.
    pub(crate) forbidden: Forbidden,
    /// The crates whose direct users are named, narrower than the layers that may reach them.
    pub(crate) users: Users,
    /// The grants of the table held ahead of their first dependency.
    pub(crate) grants: Grants,
    /// The files a source compiles in from outside its own package.
    pub(crate) includes: Includes,
    #[serde(flatten)]
    pub(crate) defs: BTreeMap<String, LayerDef>,
    /// The layers in the order the file writes them ([`load`] fills it: the map's order, which the sorted table loses).
    #[serde(skip)]
    pub(crate) order: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LayerDef {
    pub(crate) may: Vec<String>,
    /// Only crates of these layers (the `dev` layer included) may depend on this layer's crates (`products`: the
    /// catalogue alone). Empty (`only_from = []`): the crates are leaves (`apps`). Absent: any layer whose `may` names
    /// this one.
    #[serde(default)]
    pub(crate) only_from: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct Peers {
    pub(crate) edges: Vec<String>,
}

/// The tools-track rule as an allow-list: a tools-track crate depends — dev-dependencies included, and transitively —
/// only on tools-track crates, the crates of `tools_may`'s layers and the dev crates `tools_dev` names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tracks {
    /// The tools track, as an `a|b*` crate-name pattern.
    pub(crate) tools: String,
    /// The layers a tools-track crate may reach besides the tools track.
    pub(crate) tools_may: Vec<String>,
    /// The dev crates its tests may use.
    pub(crate) tools_dev: Vec<String>,
}

/// `[layers.kinds]`: the kind prefixes (the first rule a crate's name matches applies) and the crates listed apart.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Kinds {
    pub(crate) rules: Vec<KindRule>,
    pub(crate) exceptions: Vec<KindException>,
}

/// One kind: its crates (an `a|b*` pattern over names), the group (the folder that holds them) and the default layer
/// they take.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KindRule {
    /// What the kind is, in words (the map's column).
    pub(crate) kind: String,
    pub(crate) crates: String,
    pub(crate) group: String,
    /// The default layer; a trailing `*` matches a family of layers (`fw-*`); none: the group alone is fixed.
    #[serde(default)]
    pub(crate) layer: Option<String>,
}

/// A crate whose group or layer differs from its kind's default: what it is instead, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KindException {
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    #[serde(default)]
    pub(crate) group: Option<String>,
    #[serde(default)]
    pub(crate) layer: Option<String>,
    pub(crate) why: String,
}

/// `[layers.exceptions]`: the dependencies the layer rules, the products rule, the leaves' rule or the tools-track rule
/// refuse, listed until a change removes them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exceptions {
    pub(crate) edges: Vec<EdgeException>,
}

/// One refused dependency `a -> b` (any kind), the change that removes it and why it is there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EdgeException {
    pub(crate) edge: String,
    pub(crate) until: String,
    pub(crate) why: String,
}

/// `[layers.forbidden]`: a crate that must never reach others, directly or through any chain (the `dev` layer may
/// reach `*`, but its Lead3 reference must reach none of the product's C55x crates).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Forbidden {
    pub(crate) rules: Vec<ForbiddenRule>,
}

/// A crate, the crates it must never reach (a trailing `*` names a family) and why, and the reaches excused until a
/// change (`except`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForbiddenRule {
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    pub(crate) never: Vec<String>,
    pub(crate) why: String,
    #[serde(default)]
    pub(crate) except: Vec<ForbiddenExcept>,
}

/// A dependency a forbidden reach is excused through, until the change that makes it clean: the walk does not look
/// behind `through`. `check-layers` fails on one the crate does not reach, or with nothing forbidden behind it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForbiddenExcept {
    pub(crate) through: String,
    pub(crate) until: String,
    pub(crate) why: String,
}

/// `[layers.users]`: a crate only the crates its row lists may name as a dependency of any kind (normal, dev or build):
/// narrower than a layer's `only_from`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Users {
    pub(crate) rules: Vec<UsersRule>,
}

/// A crate, why its users are named, and the only crates that may depend on it, each with why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UsersRule {
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    pub(crate) why: String,
    pub(crate) only_from: Vec<DirectUser>,
}

/// One crate a [`UsersRule`] lets depend on its crate, and what it takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectUser {
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    pub(crate) why: String,
}

/// `[layers.grants]`: a grant of the layer table with no dependency behind it fails `check-layers` (a dependency
/// pre-authorised that nobody reviewed), but for the ones listed here, each held for the change about to use it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grants {
    pub(crate) ahead: Vec<GrantAhead>,
}

/// A grant `layer -> layer` (`tools -> layer` for a layer of `[layers.tracks] tools_may`) kept before any crate uses
/// it: until which change, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GrantAhead {
    pub(crate) grant: String,
    pub(crate) until: String,
    pub(crate) why: String,
}

/// `[layers.includes]`: a file a source compiles in from outside its package (`#[path = …]`, `include_str!`,
/// `include_bytes!`, `include!`), a dependency no manifest names, listed with the sources that take it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Includes {
    pub(crate) files: Vec<IncludedFile>,
}

/// A file compiled in from outside the including source's package: the sources that take it (`by`), why, and — for
/// a module shared by `#[path]`, which is never a standing row — the change that gives it a home (`until`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IncludedFile {
    pub(crate) file: String,
    pub(crate) by: Vec<String>,
    pub(crate) why: String,
}

/// `[compositions]`: where the two-composition idiom may appear.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Compositions {
    /// The sources scanned (globs over the tree's paths).
    pub(crate) scope: Vec<String>,
    /// The crates the idiom belongs to (globs): the UPP's own.
    pub(crate) allow: Vec<String>,
    /// The other sites, each with its count of hits, until the change that removes them.
    pub(crate) sites: Vec<CompositionSite>,
}

/// A file outside [`Compositions::allow`] holding the idiom: how many hits, until when, why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompositionSite {
    pub(crate) path: String,
    pub(crate) hits: usize,
    pub(crate) until: String,
    pub(crate) why: String,
}

/// `[copies]`: the copy register.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Copies {
    /// Each deliberate copy, its places and its test.
    pub(crate) rows: Vec<CopyRow>,
    /// Files whose comments call something a copy that no test holds: a list that only shrinks.
    pub(crate) untested: Vec<CopyUntested>,
    /// Where a word of the check means something else (globs over the tree's paths).
    pub(crate) senses: Vec<CopySense>,
}

/// A deliberate copy: what is copied, the files that keep it, the test that holds them equal (`path::name`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyRow {
    pub(crate) what: String,
    pub(crate) places: Vec<String>,
    pub(crate) test: String,
}

/// A file whose copy has no test, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyUntested {
    pub(crate) path: String,
    #[expect(
        dead_code,
        reason = "read by serde alone: the policy's reader holds every row to a reason"
    )]
    pub(crate) why: String,
}

/// Paths where the check's words (by their names) mean something else, and what.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopySense {
    pub(crate) globs: Vec<String>,
    pub(crate) words: Vec<String>,
    #[expect(
        dead_code,
        reason = "read by serde alone: the policy's reader holds every row to a reason"
    )]
    pub(crate) why: String,
}

/// `[homes]`: the hand patterns of a helper that has a home.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Homes {
    pub(crate) patterns: Vec<HomePattern>,
}

/// A hand pattern: its name, what it matches (comments left out), the files it is looked for in, its homes (globs) and
/// the helper to take instead.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HomePattern {
    pub(crate) name: String,
    pub(crate) pattern: String,
    pub(crate) files: Vec<String>,
    pub(crate) homes: Vec<String>,
    pub(crate) why: String,
}

/// `[fuzz_or_lint]`: the crates that read outside input.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FuzzOrLint {
    pub(crate) readers: Vec<Reader>,
}

/// A crate that reads outside input: what it reads, and why it has neither the parser set nor a harness, if so.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reader {
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    pub(crate) reads: String,
    #[serde(default)]
    pub(crate) uncovered: Option<String>,
}

/// `[twins]`: the TypeScript twins of Rust rules.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Twins {
    pub(crate) rows: Vec<Twin>,
    /// Heads that name another file's twin.
    pub(crate) mentions: Vec<TwinMention>,
}

/// A twin: its file, the Rust it follows (a file or folder), its cases and their test, or why it has none.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Twin {
    pub(crate) twin: String,
    pub(crate) rust: String,
    #[serde(default)]
    pub(crate) cases: Option<String>,
    #[serde(default)]
    pub(crate) test: Option<String>,
    #[serde(default)]
    pub(crate) uncased: Option<String>,
}

/// A source whose head names another file's twin, and whose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TwinMention {
    pub(crate) path: String,
    #[expect(
        dead_code,
        reason = "read by serde alone: the policy's reader holds every row to a reason"
    )]
    pub(crate) why: String,
}

/// `[chip_names]`: where shared code may not name a chip, and the listed hits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChipNames {
    /// The sources read (globs over the tree's paths): the framework, the runtime, the apps, the web sources.
    pub(crate) scope: Vec<String>,
    /// Paths of the scope left alone (globs): generated files, the tools track's pages.
    pub(crate) exempt: Vec<String>,
    /// Names no descriptor module or IP module carries: a die, the trace transport.
    pub(crate) names: Vec<String>,
    /// Modules of the IP crates that are no chip's name, each with why.
    pub(crate) not_names: Vec<NotChipName>,
    /// The hits by file, each until the change that removes them: the list only shrinks.
    pub(crate) allow: Vec<ChipNameAllow>,
}

/// `[reexports]` (the generic-machine rule): the crate whose public API may re-export no node or model item, the crates
/// that are, and the modules that still do.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reexports {
    /// The crate's directory (`src/emulator/libs/nodes/ngfxe-assembly`).
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    /// The crates no item of which may be re-exported, by the prefix of their names in paths (`ngfxe_node_`).
    pub(crate) forbidden: Vec<String>,
    /// The modules that re-export such items, each until the change that empties it: the list only shrinks.
    pub(crate) allow: Vec<ReexportAllow>,
}

/// A module of the crate re-exporting forbidden items: until which change, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReexportAllow {
    pub(crate) module: String,
    pub(crate) until: String,
    /// Why (`check-reexports` fails a row with none).
    pub(crate) why: String,
}

/// A generated word that names no chip, and why.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NotChipName {
    pub(crate) word: String,
    /// Why (`check-no-chip-names` fails a row with none).
    pub(crate) why: String,
}

/// A file of the scope naming chips: how many names, until which change, and how many of them are names of record,
/// which no change removes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChipNameAllow {
    pub(crate) path: String,
    pub(crate) hits: usize,
    pub(crate) until: String,
    /// Of `hits`, the names of record (a saved name, a section's, a format's): `until`'s change leaves them. A row
    /// whose `until` is `kept: …` is all of record, and says no count.
    #[serde(default)]
    pub(crate) kept: Option<usize>,
}

impl ChipNameAllow {
    /// The row's names of record: all of them for a `kept: …` row, else its `kept` count (none when absent).
    pub(crate) fn of_record(&self) -> usize {
        if self.until.starts_with("kept:") {
            self.hits
        } else {
            self.kept.unwrap_or(0)
        }
    }
}

/// `[retired_names]`: `check-residue`'s second vocabulary — the names that left the
/// tree — and where they are still written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetiredNames {
    /// The names: a crate's (also matched in its library spelling), a path, a script's stem, a phrase.
    pub(crate) names: Vec<RetiredName>,
    /// The mentions by file, each until the change that rewrites them: the list only shrinks.
    pub(crate) allow: Vec<RetiredAllow>,
}

/// A name that left, and since when: what retired it and what is there now.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetiredName {
    pub(crate) name: String,
    pub(crate) since: String,
}

/// A file that still writes retired names: how many mentions, until which change.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetiredAllow {
    pub(crate) path: String,
    pub(crate) hits: usize,
    /// Until when the row stands: said, or the policy is refused when it is read (`unsaid_reasons`).
    #[expect(
        dead_code,
        reason = "held when the policy is read, by its key: no check reads it after"
    )]
    pub(crate) until: String,
}

/// `[docs]`: what `check-docs`' `fragment`, `path` and `name` rules find, by document.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Docs {
    /// The dangling references by document, each until the change that corrects it: the list only shrinks.
    pub(crate) allow: Vec<DocAllow>,
}

/// A living document with dangling references: how many, until which change.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DocAllow {
    pub(crate) path: String,
    pub(crate) hits: usize,
    /// Until when the row stands: said, or the policy is refused when it is read (`unsaid_reasons`).
    #[expect(
        dead_code,
        reason = "held when the policy is read, by its key: no check reads it after"
    )]
    pub(crate) until: String,
}

#[derive(Deserialize)]
pub(crate) struct Size {
    pub(crate) object_store_max_mib: u64,
    pub(crate) object_store_warn_mib: u64,
    /// Each submodule's own object store, measured where it is checked out, against its repository's budget.
    #[serde(default)]
    pub(crate) satellites: Vec<SatelliteStore>,
    pub(crate) zones: Vec<Zone>,
    pub(crate) allow: Vec<SizeAllow>,
}

/// A submodule's repository's object-store budget: its mount, its cap and its warning line.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SatelliteStore {
    pub(crate) path: String,
    pub(crate) max_mib: u64,
    pub(crate) warn_mib: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Zone {
    pub(crate) path: String,
    pub(crate) max_kib: u64,
    /// The zone binds a file its record names too: a record (`[derived]`) does not lift its cap, so a display copy over
    /// its budget fails whatever its record says; only a hand row of `[size].allow` does.
    #[serde(default)]
    pub(crate) binding: bool,
}

#[derive(Deserialize)]
pub(crate) struct SizeAllow {
    pub(crate) path: String,
    pub(crate) bytes: u64,
    /// Why (`check-size` fails a row with none).
    pub(crate) reason: String,
}

#[derive(Deserialize)]
pub(crate) struct Guard {
    pub(crate) allow: Vec<GuardAllow>,
}

#[derive(Deserialize)]
pub(crate) struct GuardAllow {
    pub(crate) path: String,
    pub(crate) sha256: String,
    /// Why (`guard` fails a row with none).
    pub(crate) reason: String,
}

/// The file whose headings name the rules the guard's `[derived]` records and the built-in sounds' manifest cite (the
/// public decisions page): the one place both read it from.
pub(crate) const RULES: &str = "docs/decisions.md";

/// The rule a line of a rules page heads, if it is a rule's heading: a level-two heading holding the rule's tag in
/// backticks, `` ## `tag` `` ([`RULES`]'s form).
pub(crate) fn rule_tag(line: &str) -> Option<&str> {
    line.strip_prefix("## `")?.strip_suffix('`')
}

/// Every rule a rules page heads ([`rule_tag`]), in its order.
pub(crate) fn rule_tags(text: &str) -> Vec<&str> {
    text.lines().filter_map(rule_tag).collect()
}

/// `[derived]`: the rules under which a record's files pass the guard and the size check.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Derived {
    /// A built-in skin package's files by their class, by its manifest.
    pub(crate) skins: DerivedSkins,
    /// A product's photo, by its `facts.yaml`.
    pub(crate) photos: DerivedPhotos,
    /// A built-in sound's file, by the sounds' manifest.
    pub(crate) sounds: DerivedSounds,
    /// An archived file of the device content, of any kind, by the record of its folder.
    #[serde(rename = "device-content")]
    pub(crate) device_content: DerivedDeviceContent,
    /// A file of the test media, by their `test-media.yaml`.
    #[serde(rename = "test-media")]
    pub(crate) test_media: DerivedTestMedia,
}

/// The rule of the test media (`modules/ngfxe-assets/test-media/`): a file its `test-media.yaml` records with its size
/// and SHA-256 passes; any other file of the folder is refused (`test-media-record`).
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedTestMedia {
    /// The rule, a heading of the rules' page.
    pub(crate) rule: String,
}

/// The rule of the archived device content (`modules/ngfxe-assets/device-content/`): a file the record of its folder
/// (an application's `app.yaml`, a cover's `cover.yaml`) names with its size and SHA-256 passes; any other is refused
/// (`content-record`).
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedDeviceContent {
    /// The rule, a heading of the rules' page.
    pub(crate) rule: String,
}

/// The rule of the built-in sounds' files: a file the manifest (`modules/ngfxe-assets/sounds/sounds.yaml`) records with
/// its bytes and SHA-256 passes, and the record of an earlier set it extends; any other file of the folder is refused
/// (`sound-record`).
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedSounds {
    /// The rule, a heading of the rules' page.
    pub(crate) rule: String,
}

/// The rules of a skin package's files, one per class of what its manifest names. **A skin package holds no
/// original** but those committed before the rule (`originals`); a class no rule allows (a 3D model) is left to the
/// hand rules.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedSkins {
    /// The originals committed before the skins' originals left the repository, which history holds.
    pub(crate) originals: DerivedSkinOriginals,
    /// The picture the frontends draw (a view's cutout, a lossless WebP; history's PNGs and light masks
    /// under it too).
    pub(crate) picture: String,
}

/// The skin originals history holds, by SHA-256: two press photographs committed before the skins' originals left the
/// repository, each held to its record under `rule` in a commit of their day. No other original is allowed.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedSkinOriginals {
    /// The rule of a phone's press photograph, the original as fetched.
    pub(crate) rule: String,
    /// Their SHA-256, lower-case hex.
    pub(crate) before: Vec<String>,
}

/// The rule of the product catalog's photos.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedPhotos {
    /// The rule, a heading of the rules' page.
    pub(crate) rule: String,
    /// The originals the repository may hold: none but those committed before the rule that keeps them out.
    pub(crate) originals: DerivedOriginals,
}

/// The catalog's originals stay outside the repository: those committed before the rule stay (their Git LFS objects,
/// read from the tree of `until`) and no other is committed (`photo-original`).
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DerivedOriginals {
    /// The rule, a heading of the rules' page.
    pub(crate) rule: String,
    /// The commit whose tree holds the last originals committed: the base of the change that made the rule. A
    /// rewritten history names its own.
    pub(crate) until: String,
}

#[derive(Deserialize)]
pub(crate) struct Clippy {
    pub(crate) lift: BTreeMap<String, Vec<String>>,
    /// The crates also linted alone (`validate`'s `clippy-alone` row): each allows or expects a clippy lint under a
    /// feature that the workspace's `--all-targets` run turns on through some crate's tests, so that run never lints it
    /// without; each with the feature sets the workspace builds it with (`crate/feature` for a dependency's; `[]` its
    /// defaults).
    #[serde(default)]
    pub(crate) alone: Vec<Alone>,
}

/// A row of `[clippy].alone`: a crate and the feature sets it is linted alone under.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Alone {
    /// The crate's name.
    #[serde(rename = "crate")]
    pub(crate) krate: String,
    /// Each set its own run, `--features` of the set's names joined (none: the crate's defaults).
    pub(crate) features: Vec<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct Allow {
    pub(crate) allow: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Spdx {
    pub(crate) exempt: Vec<String>,
}

/// `[model_names]`: which sources name no product, and which may.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelNames {
    /// The sources scanned (globs over the tree's paths; the Rust and TypeScript among them).
    pub(crate) scope: Vec<String>,
    /// The crates and files left out (globs).
    pub(crate) exempt: Vec<String>,
    /// The sources whose `#[cfg(test)]` items may name a product (globs).
    pub(crate) unit_tests: Vec<String>,
    /// The files in scope whose work is naming products.
    pub(crate) files: Vec<ModelNamesFile>,
}

/// A row of [`ModelNames::files`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelNamesFile {
    pub(crate) path: String,
    /// Why it names a product.
    pub(crate) why: String,
}

/// The policy of the repository at `root`, read and parsed once a process.
pub(crate) fn load(root: &Path) -> Result<Arc<Policy>> {
    static READ: PerRoot<Policy> = PerRoot::new();
    READ.get(root, || {
        let text = std::fs::read_to_string(root.join("repo-policy.toml")).context("cannot read repo-policy.toml")?;
        parse(&text)
    })
}

/// A policy from its text, the layers' order with it.
///
/// # Errors
/// The text does not parse, or a layer has no place in the order (one written another way than [`layer_order`] reads
/// would silently miss the map's layer table).
fn parse(text: &str) -> Result<Policy> {
    let mut pol: Policy = toml::from_str(text).context("repo-policy.toml does not parse")?;
    let value: toml::Value = toml::from_str(text).context("repo-policy.toml does not parse")?;
    let mut silent = Vec::new();
    unsaid_reasons(&value, "", &mut silent);
    anyhow::ensure!(
        silent.is_empty(),
        "repo-policy.toml: a row's reason says nothing (each listed row says why or until when): {}",
        silent.join("; ")
    );
    pol.layers.order = layer_order(text, &pol.layers.defs);
    let lost: Vec<&str> = pol
        .layers
        .defs
        .keys()
        .filter(|l| !pol.layers.order.contains(l))
        .map(String::as_str)
        .collect();
    anyhow::ensure!(
        lost.is_empty(),
        "repo-policy.toml: [layers]: `{}` has no place in the table's order: a layer is written on a line of its own \
         in the [layers] table, `name = {{ may = [..] }}`",
        lost.join("`, `")
    );
    Ok(pol)
}

/// The keys a row says its reason by: why it is listed, until when, since when.
const REASONS: [&str; 4] = ["until", "why", "reason", "since"];

/// Every row of `v` whose reason ([`REASONS`]) is empty or blank, as `[table] row`: the row named by its `path`, `name`
/// or `crate` (else its place), `table` the path of tables down to it.
fn unsaid_reasons(v: &toml::Value, table: &str, out: &mut Vec<String>) {
    match v {
        toml::Value::Table(t) => {
            for key in REASONS {
                if t.get(key)
                    .and_then(toml::Value::as_str)
                    .is_some_and(|s| s.trim().is_empty())
                {
                    let row = ["path", "name", "crate", "grant"]
                        .iter()
                        .find_map(|k| t.get(*k).and_then(toml::Value::as_str))
                        .unwrap_or("a row");
                    out.push(format!("[{table}] `{row}`: its `{key}`"));
                }
            }
            for (k, x) in t {
                let below = if table.is_empty() {
                    k.clone()
                } else {
                    format!("{table}.{k}")
                };
                unsaid_reasons(x, &below, out);
            }
        }
        toml::Value::Array(a) => {
            for x in a {
                unsaid_reasons(x, table, out);
            }
        }
        _ => {}
    }
}

/// The layers in the order the text writes them: its `[layers]` table's `name = { … }` lines, whichever key the
/// inline table begins with.
fn layer_order(text: &str, defs: &BTreeMap<String, LayerDef>) -> Vec<String> {
    let mut order = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[layers]";
            continue;
        }
        if inside && let Some((name, rest)) = t.split_once('=') {
            let name = name.trim();
            if rest.trim_start().starts_with('{') && defs.contains_key(name) {
                order.push(name.to_owned());
            }
        }
    }
    order
}

/// Whether a layer name matches a layer pattern (`fw-*`: a family of layers; `*`: any).
pub(crate) fn layer_matches(pattern: &str, layer: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => layer.starts_with(prefix),
        None => pattern == layer,
    }
}

/// `a|b*|c-*` style alternatives with trailing-`*` prefixes.
pub(crate) fn name_matches(spec: &str, name: &str) -> bool {
    spec.split('|').any(|alt| match alt.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => alt == name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row whose required reason (`until`, `why`, `reason` or `since`) is empty is refused when the policy is read,
    /// naming the table and the row, in every table. Each table's first row with a reason is blanked; an emptied list
    /// gets a row of the test's own, so the test never rests on the live file still listing a row.
    #[test]
    fn a_row_with_an_empty_reason_is_refused() {
        let text = std::fs::read_to_string(crate::util::tree::repo_root().join("repo-policy.toml")).unwrap();
        assert!(parse(&text).is_ok(), "the repository's policy reads");
        for table in ["[docs]", "[retired_names]", "[chip_names]"] {
            let at = text.find(&format!("\n{table}\n")).expect("the table") + 1;
            // the table's own lines, to the next table's header
            let end = text[at..].find("\n[").map_or(text.len(), |i| at + i + 1);
            // the table's first row with a reason (a comment's words apart)
            let row = text[at..end]
                .match_indices("until = \"")
                .map(|(i, _)| at + i)
                .find(|&i| {
                    !text[..i]
                        .rsplit('\n')
                        .next()
                        .unwrap_or_default()
                        .trim_start()
                        .starts_with('#')
                });
            let blank = match row {
                Some(row) => {
                    let from = row + "until = \"".len();
                    let to = from + text[from..].find('"').expect("its end");
                    format!("{}{}", &text[..from], &text[to..])
                }
                // none listed: a row of the test's own, first in the table's list, its reason blank
                None => {
                    let list = "\nallow = [";
                    let into = at + text[at..end].find(list).expect("the table's list") + list.len();
                    let own = "{ path = \"src/a.rs\", hits = 1, until = \"\" },";
                    format!("{}{own}{}", &text[..into], &text[into..])
                }
            };
            let e = parse(&blank).err().map(|e| format!("{e:#}"));
            assert!(
                e.as_deref()
                    .is_some_and(|e| e.contains("says nothing") && e.contains(&table[1..table.len() - 1])),
                "{table}: {e:?}"
            );
        }
    }

    #[test]
    fn the_layers_keep_the_order_the_file_writes_them_in() {
        let text = "[layers]
nodes = { may = [\"base\"] }
# a note
base = { may = [] }
products = { only_from = [\"nodes\"], may = [\"base\"] }
apps={may=[]}
words = \"no layer's line\"

[layers.peers]
edges = []
                    [other]
zeta = { may = [] }
";
        let defs: BTreeMap<String, LayerDef> = ["apps", "base", "nodes", "products", "words", "zeta"]
            .into_iter()
            .map(|l| {
                let def = LayerDef {
                    may: Vec::new(),
                    only_from: None,
                };
                (l.to_owned(), def)
            })
            .collect();
        assert_eq!(
            layer_order(text, &defs),
            ["nodes", "base", "products", "apps"],
            "as written, the `[layers]` table's alone, whichever key a layer's table begins with and however spaced"
        );
    }

    /// A layer the order's reader cannot see — one written as a table of its own — fails the read: it would be a
    /// layer of `check-layers` and no row of the map.
    #[test]
    fn a_layer_without_a_place_in_the_order_fails_the_read() {
        let text = std::fs::read_to_string(crate::util::tree::repo_root().join("repo-policy.toml")).unwrap();
        assert!(parse(&text).is_ok());
        let line = "\nbase = { may = [] }\n";
        assert_eq!(text.matches(line).count(), 1, "the base layer's line");
        let moved = format!("{}\n[layers.base]\nmay = []\n", text.replacen(line, "\n", 1));
        let e = parse(&moved).err().expect("no place for `base`");
        assert!(
            format!("{e:#}").contains("[layers]: `base` has no place in the table's order"),
            "{e:#}"
        );
    }

    #[test]
    fn the_policy_of_the_repository_reads_once_and_names_every_layer_in_order() {
        let root = crate::util::tree::repo_root();
        let (a, b) = (load(&root).unwrap(), load(&root).unwrap());
        assert!(Arc::ptr_eq(&a, &b), "the second reader gets the first's");
        assert_eq!(
            a.layers.order.len(),
            a.layers.defs.len(),
            "every layer of the table has its place"
        );
        assert_eq!(a.layers.order.first().map(String::as_str), Some("base"));
    }

    /// A rule is a level-two heading of its tag in backticks, whole: no other heading, no deeper one, no tag with
    /// words after it.
    #[test]
    fn a_rules_page_heads_each_rule_with_its_tag() {
        let page = "# Decisions\n\n## `g-p`\ntext\n### `deeper`\n## Not a rule\n## `tag` and words\n## `b-2`\n";
        assert_eq!(rule_tags(page), ["g-p", "b-2"]);
        assert_eq!(rule_tag("## `x`"), Some("x"));
        assert_eq!(rule_tag(" ## `x`"), None);
        let decisions = std::fs::read_to_string(crate::util::tree::repo_root().join(RULES)).unwrap();
        assert!(!rule_tags(&decisions).is_empty(), "{RULES} heads its rules so");
    }
}
