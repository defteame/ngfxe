// SPDX-License-Identifier: MPL-2.0

//! The scenario definitions and the script conveniences the runner expands ([`expand`]).
//!
//! The definitions are `tests/scenarios/scenarios.toml` (the scripts, their regions and macros, the statuses), each
//! menu set's scripts (`tests/scenarios/menus/<set>.toml`) and `tests/scenarios/builds.toml` (each build's menu set
//! and whether it names a landmark set). A family in no default bundle has its own in `tests/scenarios/<family>/`, which
//! may stand on the first ([`load_dir`]). A definition error is a usage error, never a failing phone.

use std::collections::BTreeMap;

use regex::Regex;

/// A phase's step budget when it names none: a safety net, not a timing.
pub const DEFAULT_STEPS: u64 = 10_000_000_000;

/// A scenario's status on a build.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Must pass.
    Passing,
    /// A known regression, with why: its failure is tolerated (XFAIL), its passing is an error (XPASS).
    Failing,
    /// The feature is not built: run only when asked for.
    Pending,
}

impl Status {
    /// Its spelling in `scenarios.toml`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Status::Passing => "passing",
            Status::Failing => "failing",
            Status::Pending => "pending",
        }
    }

    fn parse(s: &str) -> Option<Status> {
        match s {
            "passing" => Some(Status::Passing),
            "failing" => Some(Status::Failing),
            "pending" => Some(Status::Pending),
            _ => None,
        }
    }
}

/// A build of `builds.toml`, as the scenarios see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// Its name (`rh20-0408`, …): the die cache's directory and the goldens' key.
    pub name: String,
    /// The menu set a scripted user walks here (`menus`): it picks the script variant (`script-<menus>`, macros
    /// `NAME-<menus>`). Menus differ by product, not by build or UI platform.
    pub menus: String,
    /// It names a landmark set (`signatures`): its runs, except `plain` ones, intercept an ASSERT or a RESET with the
    /// built-in set the firmware's pairing chooses.
    pub landmarks: bool,
    /// Every field as written (strings only), for the definitions' checks.
    pub fields: BTreeMap<String, String>,
}

/// One run of a scenario: its script(s), options, the die it runs on, its budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phase {
    /// The scripts by variant: `""` (`script`), a build's or a menu set's name (`script-<variant>`).
    pub scripts: BTreeMap<String, String>,
    /// Its `ngfxe run` options; `{work}`, `{die}`, `{defs}`, `{scene}`, `{dusk}`, `{grain}`, `{word}`,
    /// `{word-twice}`, `{device-content}`, `{midlets}` and `{internet}` are filled in (`job::plan_phase`).
    pub args: Vec<String>,
    /// Its options for a build or a menu set (`args-<variant>`), in place of [`Phase::args`] there (`args_for`).
    pub args_by: BTreeMap<String, Vec<String>>,
    /// The die it runs on (`{die}`, or a file an earlier phase wrote).
    pub flash: String,
    /// Its step budget.
    pub steps: u64,
    /// Before the phase, the `--rtc` file's `saved_unix` moved this many seconds into the past.
    pub rtc_offset: Option<i64>,
    /// Patterns its output must match (multi-line).
    pub log: Vec<String>,
    /// The patterns for a build or a menu set (`log-<variant>`), in place of [`Phase::log`] there (`log_for`).
    pub log_by: BTreeMap<String, Vec<String>>,
}

/// A scenario of `scenarios.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    /// Its name.
    pub name: String,
    /// What it shows.
    pub title: String,
    /// The builds it runs on.
    pub builds: Vec<String>,
    /// Its status where no per-build exception applies.
    pub status: Status,
    /// Why, for a failing or pending status.
    pub why: String,
    /// Per-build `failing` exceptions and why.
    pub failing: BTreeMap<String, String>,
    /// Per-build `pending` exceptions and why.
    pub pending: BTreeMap<String, String>,
    /// Its phases, in order.
    pub phases: Vec<Phase>,
    /// The long tier: only with `--long` (or named).
    pub long: bool,
    /// Its runs have no flag but `--flash`: they intercept no ASSERT or RESET, and always boot.
    pub plain: bool,
    /// Take the checkpoints it has no golden for from this scenario's.
    pub goldens_from: Option<String>,
    /// Its boot is the point: never from a snapshot.
    pub boot: bool,
    /// The gate row that runs it (`internet`), on the builds and DSP cores the row picks: the tiers leave it out
    /// unless it is named.
    pub row: Option<String>,
}

impl Scenario {
    /// Its status on `build`, and why.
    #[must_use]
    pub fn status_for(&self, build: &str) -> (Status, &str) {
        if let Some(w) = self.pending.get(build) {
            return (Status::Pending, w);
        }
        if let Some(w) = self.failing.get(build) {
            return (Status::Failing, w);
        }
        (self.status, &self.why)
    }
}

/// The definitions: the regions (with the macros as `@NAME`), the scenarios and the builds, in their files' order.
#[derive(Clone, Debug, Default)]
pub struct Defs {
    /// `[regions]` by name, and `[macros]` by `@NAME`.
    pub regions: BTreeMap<String, String>,
    /// The scenarios, in `scenarios.toml`'s order.
    pub scenarios: Vec<Scenario>,
    /// The builds, in `builds.toml`'s order.
    pub builds: Vec<Build>,
    /// The directory they were read from: a phase's `{defs}` (its canned internet's folder).
    pub dir: std::path::PathBuf,
}

impl Defs {
    /// The scenario `name`.
    #[must_use]
    pub fn scenario(&self, name: &str) -> Option<&Scenario> {
        self.scenarios.iter().find(|s| s.name == name)
    }

    /// Each scenario that takes goldens from another (`goldens-from`), with the scenario it takes them from.
    #[must_use]
    pub fn golden_sources(&self) -> BTreeMap<String, String> {
        self.scenarios
            .iter()
            .filter_map(|s| s.goldens_from.as_ref().map(|from| (s.name.clone(), from.clone())))
            .collect()
    }

    /// The build `name`.
    #[must_use]
    pub fn build(&self, name: &str) -> Option<&Build> {
        self.builds.iter().find(|b| b.name == name)
    }
}

/// The names of a TOML file's tables under `prefix` (`scenario.` for `[scenario.X]`, empty for `[X]`), in the order
/// their headers first appear: the parser's maps are sorted.
fn header_order(text: &str, prefix: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        let Some(inner) = l
            .strip_prefix("[[")
            .and_then(|x| x.split("]]").next())
            .or_else(|| l.strip_prefix('[').and_then(|x| x.split(']').next()))
        else {
            continue;
        };
        let Some(rest) = inner.trim().strip_prefix(prefix) else {
            continue;
        };
        let name = rest
            .split('.')
            .next()
            .unwrap_or(rest)
            .trim()
            .trim_matches('"')
            .to_owned();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// A table's entries in `order` first, then any others in their sorted order.
fn in_order<'a>(t: &'a toml::Table, order: &[String]) -> Vec<(&'a String, &'a toml::Value)> {
    let mut out: Vec<(&String, &toml::Value)> = Vec::new();
    for n in order {
        if let Some((k, v)) = t.get_key_value(n.as_str()) {
            out.push((k, v));
        }
    }
    for (k, v) in t {
        if !order.contains(k) {
            out.push((k, v));
        }
    }
    out
}

fn string_map(v: Option<&toml::Value>, what: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let Some(v) = v else { return Ok(out) };
    let t = v.as_table().ok_or_else(|| format!("{what}: not a table"))?;
    for (k, v) in t {
        let s = v.as_str().ok_or_else(|| format!("{what}.{k}: not a string"))?;
        out.insert(k.clone(), s.to_owned());
    }
    Ok(out)
}

fn string_list(v: &toml::Value, what: &str) -> Result<Vec<String>, String> {
    v.as_array()
        .ok_or_else(|| format!("{what}: not a list"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{what}: not a list of strings"))
        })
        .collect()
}

fn flag(d: &toml::Table, k: &str, what: &str) -> Result<Option<bool>, String> {
    d.get(k)
        .map(|v| v.as_bool().ok_or_else(|| format!("{what}: `{k}` is not true or false")))
        .transpose()
}

/// Reads `builds.toml`. A build's menu set is its `menus`.
///
/// # Errors
/// A TOML error, or a build that is not a table.
pub fn load_builds(text: &str) -> Result<Vec<Build>, String> {
    let doc: toml::Table = toml::from_str(text).map_err(|e| format!("builds.toml: {e}"))?;
    let order = header_order(text, "");
    let mut out = Vec::new();
    for (name, v) in in_order(&doc, &order) {
        let t = v
            .as_table()
            .ok_or_else(|| format!("builds.toml: {name} is not a table"))?;
        let mut fields = BTreeMap::new();
        for (k, v) in t {
            if let Some(s) = v.as_str() {
                fields.insert(k.clone(), s.to_owned());
            }
        }
        let menus = fields.get("menus").cloned().unwrap_or_default();
        out.push(Build {
            name: name.clone(),
            menus,
            landmarks: fields.contains_key("signatures"),
            fields,
        });
    }
    Ok(out)
}

/// The directory, under the definitions', of the scripts per menu set: `menus/<set>.toml`.
const MENUS_DIR: &str = "menus";

/// The key of a family's `scenarios.toml` that names the definitions it stands on, relative to its folder
/// (`stand_on`).
const SHARED: &str = "shared";

/// Reads the definitions in `dir`: `builds.toml`, `scenarios.toml` and the scripts per menu set, `menus/<set>.toml`.
/// A `scenarios.toml` that names others (`shared = "../scenarios.toml"`) stands on them (`stand_on`), and a phase's
/// `{defs}` is then their folder, where the canned internet lies.
///
/// # Errors
/// A file that does not read, or the first definition error.
pub fn load_dir(dir: &std::path::Path) -> Result<Defs, String> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    let mut sets: Vec<(String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir.join(MENUS_DIR)) {
        let mut files: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for f in files {
            let set = f
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            sets.push((set, read(f)?));
        }
    }
    let set_texts: Vec<(&str, &str)> = sets.iter().map(|(u, t)| (u.as_str(), t.as_str())).collect();
    let own = read(dir.join("scenarios.toml"))?;
    let shared = shared_of(&own)?.map(|p| dir.join(p));
    let base = shared.as_ref().map(|p| read(p.clone())).transpose()?;
    let mut d = load_dir_texts(&read(dir.join("builds.toml"))?, &own, base.as_deref(), &set_texts)?;
    d.dir = shared.as_ref().and_then(|p| p.parent()).unwrap_or(dir).to_path_buf();
    Ok(d)
}

/// The definitions a `scenarios.toml` names to stand on (`shared`), if any.
///
/// # Errors
/// A TOML error, or a `shared` that is not a string.
fn shared_of(scenarios: &str) -> Result<Option<String>, String> {
    let doc: toml::Table = toml::from_str(scenarios).map_err(|e| format!("scenarios.toml: {e}"))?;
    doc.get(SHARED)
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("scenarios.toml: `{SHARED}` is not a string"))
        })
        .transpose()
}

/// A field of a shared scenario or phase that says which builds run it, or how it stands on them: not its family's.
fn of_builds(k: &str) -> bool {
    matches!(
        k,
        "builds" | "without" | "failing" | "pending" | "status" | "why" | "row"
    ) || ["script-", "args-", "log-"].iter().any(|p| k.starts_with(p))
}

/// The fields of `from` that `into` does not give itself, but those of its builds ([`of_builds`]). Phases are taken one
/// by one, where both have as many.
fn take_fields(into: &mut toml::Table, from: &toml::Table) {
    for (k, v) in from {
        if of_builds(k) {
            continue;
        }
        match (into.get_mut(k).and_then(toml::Value::as_array_mut), v.as_array()) {
            (Some(mine), Some(theirs)) if k == "phase" && mine.len() == theirs.len() => {
                for (m, t) in mine.iter_mut().zip(theirs) {
                    if let (Some(m), Some(t)) = (m.as_table_mut(), t.as_table()) {
                        take_fields(m, t);
                    }
                }
            }
            _ => {
                if !into.contains_key(k) {
                    into.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

/// `doc`, a family's definitions, standing on the shared ones in `base`: a scenario of the same name is the same
/// scenario on the family's phones, so it takes the title, the script, the options, the patterns and the budget it does
/// not give itself ([`take_fields`]), and `doc` has the shared regions and macros but those it gives itself. A shared
/// scenario `doc` does not name is none of the family's.
///
/// # Errors
/// A TOML error.
fn stand_on(doc: &mut toml::Table, base: &str) -> Result<(), String> {
    let base: toml::Table = toml::from_str(base).map_err(|e| format!("the shared scenarios.toml: {e}"))?;
    for top in ["regions", "macros"] {
        let Some(from) = base.get(top).and_then(toml::Value::as_table) else {
            continue;
        };
        let into = doc
            .entry(top)
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| format!("{top}: not a table"))?;
        for (k, v) in from {
            if !into.contains_key(k) {
                into.insert(k.clone(), v.clone());
            }
        }
    }
    let shared = base.get("scenario").and_then(toml::Value::as_table);
    let mine = doc.get_mut("scenario").and_then(toml::Value::as_table_mut);
    if let (Some(shared), Some(mine)) = (shared, mine) {
        for (name, v) in mine {
            if let (Some(into), Some(from)) = (v.as_table_mut(), shared.get(name).and_then(toml::Value::as_table)) {
                take_fields(into, from);
            }
        }
    }
    Ok(())
}

/// Reads the definitions from their texts: `builds.toml`, `scenarios.toml` and, per menu set, `(set, its text)`. A
/// variant for a menu set or a build (`script-`, `args-` and `log-<menus|build>`, the macro or region
/// `NAME-<menus|build>`) may be in `scenarios.toml` or in the set's file, under the same `[scenario.X]`, `[macros]` and
/// `[regions]` names. `shared` is the text of the definitions these stand on (`stand_on`). A set's file holds only
/// variants for that set and its builds, of scenarios `scenarios.toml` defines; a key both files hold is refused.
/// A phase of several (`[[scenario.X.phase]]`) keeps its scripts in `scenarios.toml`.
///
/// # Errors
/// A TOML error, a set's file's key that is not its set's, a key both hold, or the first definition error.
fn load_dir_texts(builds: &str, scenarios: &str, shared: Option<&str>, sets: &[(&str, &str)]) -> Result<Defs, String> {
    let builds = load_builds(builds)?;
    let mut doc: toml::Table = toml::from_str(scenarios).map_err(|e| format!("scenarios.toml: {e}"))?;
    for (set, text) in sets {
        let what = format!("{MENUS_DIR}/{set}.toml");
        let mine: Vec<&str> = builds
            .iter()
            .filter(|b| b.menus == *set)
            .map(|b| b.name.as_str())
            .chain(std::iter::once(*set))
            .collect();
        if mine.len() < 2 {
            return Err(format!("{what}: no build of builds.toml has the menus '{set}'"));
        }
        let variant_of = |k: &str| mine.iter().any(|v| k.ends_with(&format!("-{v}")));
        let t: toml::Table = toml::from_str(text).map_err(|e| format!("{what}: {e}"))?;
        for (top, v) in t {
            let v = v.as_table().ok_or_else(|| format!("{what}: {top} is not a table"))?;
            match top.as_str() {
                "macros" | "regions" => {
                    let one = top.trim_end_matches('s');
                    let into = doc
                        .entry(top.as_str())
                        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
                        .as_table_mut()
                        .ok_or_else(|| format!("{top}: not a table"))?;
                    for (k, m) in v {
                        if !variant_of(k) {
                            return Err(format!(
                                "{what}: the {one} {k} is not a variant of '{set}' or its builds"
                            ));
                        }
                        if into.insert(k.clone(), m.clone()).is_some() {
                            return Err(format!("{what}: the {one} {k} is in scenarios.toml too"));
                        }
                    }
                }
                "scenario" => {
                    let into = doc
                        .get_mut("scenario")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| format!("{what}: scenarios.toml defines no scenario"))?;
                    for (name, keys) in v {
                        let keys = keys
                            .as_table()
                            .ok_or_else(|| format!("{what}: scenario {name} is not a table"))?;
                        let sc = into
                            .get_mut(name)
                            .and_then(toml::Value::as_table_mut)
                            .ok_or_else(|| format!("{what}: scenario {name} is not one of scenarios.toml's"))?;
                        for (k, script) in keys {
                            let ok = k
                                .strip_prefix("script-")
                                .or_else(|| k.strip_prefix("args-"))
                                .or_else(|| k.strip_prefix("log-"))
                                .is_some_and(|x| mine.contains(&x));
                            if !ok {
                                return Err(format!(
                                    "{what}: scenario {name}: {k} is not a script, options or log of '{set}' or of \
                                     its builds"
                                ));
                            }
                            if sc.insert(k.clone(), script.clone()).is_some() {
                                return Err(format!("{what}: scenario {name}: {k} is in scenarios.toml too"));
                            }
                        }
                    }
                }
                other => {
                    return Err(format!(
                        "{what}: [{other}] is none of [macros], [regions] and [scenario.X]"
                    ));
                }
            }
        }
    }
    if let Some(base) = shared {
        stand_on(&mut doc, base)?;
    }
    load_scenarios_table(scenarios, doc, builds)
}

/// Reads `scenarios.toml` against `builds`.
///
/// # Errors
/// The first definition error.
pub fn load_scenarios(text: &str, builds: Vec<Build>) -> Result<Defs, String> {
    let doc: toml::Table = toml::from_str(text).map_err(|e| format!("scenarios.toml: {e}"))?;
    load_scenarios_table(text, doc, builds)
}

/// [`load_scenarios`] over a table already read; `text` gives the scenarios' order.
fn load_scenarios_table(text: &str, doc: toml::Table, builds: Vec<Build>) -> Result<Defs, String> {
    let mut regions = string_map(doc.get("regions"), "regions")?;
    for (k, v) in string_map(doc.get("macros"), "macros")? {
        regions.insert(format!("@{k}"), v);
    }
    let known: Vec<&str> = builds.iter().map(|b| b.name.as_str()).collect();
    let mut scenarios = Vec::new();
    let empty = toml::Table::new();
    let table = match doc.get("scenario") {
        Some(v) => v.as_table().ok_or("scenario: not a table")?,
        None => &empty,
    };
    let order = header_order(text, "scenario.");
    for (name, v) in in_order(table, &order) {
        let d = v.as_table().ok_or_else(|| format!("scenario {name}: not a table"))?;
        let need = |k: &str| -> Result<String, String> {
            d.get(k)
                .ok_or_else(|| format!("scenario {name}: no `{k}`"))?
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("scenario {name}: `{k}` is not a string"))
        };
        let status_s = match d.get("status") {
            Some(s) => s
                .as_str()
                .ok_or_else(|| format!("scenario {name}: `status` is not a string"))?,
            None => "passing",
        };
        let status = Status::parse(status_s).ok_or_else(|| {
            format!("scenario {name}: status '{status_s}' is not one of ('passing', 'failing', 'pending')")
        })?;
        let bl = match d.get("builds") {
            Some(v) => string_list(v, &format!("scenario {name}: builds"))?,
            None => known.iter().map(|s| (*s).to_owned()).collect(),
        };
        let without = match d.get("without") {
            Some(_) if d.contains_key("builds") => {
                return Err(format!("scenario {name}: `builds` and `without` together"));
            }
            Some(v) => string_list(v, &format!("scenario {name}: without"))?,
            None => Vec::new(),
        };
        if let Some(b) = without.iter().find(|b| !known.contains(&b.as_str())) {
            return Err(format!("scenario {name}: unknown build '{b}'"));
        }
        let bl: Vec<String> = bl.into_iter().filter(|b| !without.contains(b)).collect();
        let failing = string_map(d.get("failing"), &format!("scenario {name}: failing"))?;
        let pending = string_map(d.get("pending"), &format!("scenario {name}: pending"))?;
        for b in bl.iter().chain(failing.keys()).chain(pending.keys()) {
            if !known.contains(&b.as_str()) {
                return Err(format!("scenario {name}: unknown build '{b}'"));
            }
        }
        let why = d.get("why").and_then(toml::Value::as_str).unwrap_or("").to_owned();
        if status != Status::Passing && why.is_empty() {
            return Err(format!("scenario {name}: a {} scenario says why", status.as_str()));
        }
        // one phase: its fields sit on the scenario itself
        let raw: Vec<toml::Table> = match d.get("phase") {
            Some(v) if v.as_array().is_some_and(|a| !a.is_empty()) => v
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    p.as_table()
                        .cloned()
                        .ok_or_else(|| format!("scenario {name}: a phase is not a table"))
                })
                .collect::<Result<_, _>>()?,
            _ => {
                let mut one = toml::Table::new();
                for (k, v) in d {
                    if k.starts_with("script")
                        || k.starts_with("args-")
                        || k.starts_with("log-")
                        || ["args", "flash", "steps", "rtc-offset", "log"].contains(&k.as_str())
                    {
                        one.insert(k.clone(), v.clone());
                    }
                }
                vec![one]
            }
        };
        let mut phases = Vec::new();
        for (i, p) in raw.iter().enumerate() {
            let what = format!("scenario {name}: phase {}", i + 1);
            let mut scripts = BTreeMap::new();
            for (k, v) in p {
                if let Some(variant) = k.strip_prefix("script-") {
                    let s = v.as_str().ok_or_else(|| format!("{what}: `{k}` is not a string"))?;
                    scripts.insert(variant.to_owned(), s.to_owned());
                }
            }
            if let Some(v) = p.get("script") {
                let s = v.as_str().ok_or_else(|| format!("{what}: `script` is not a string"))?;
                scripts.insert(String::new(), s.to_owned());
            }
            if scripts.is_empty() {
                return Err(format!("{what} has no script"));
            }
            let log = match p.get("log") {
                Some(v) => string_list(v, &format!("{what}: log"))?,
                None => Vec::new(),
            };
            let log_by = variant_lists(p, "log-", &what)?;
            for rx in log.iter().chain(log_by.values().flatten()) {
                if let Err(e) = log_regex(rx) {
                    return Err(format!("{what}: bad log regex '{rx}': {e}"));
                }
            }
            let args = match p.get("args") {
                Some(v) => string_list(v, &format!("{what}: args"))?,
                None => Vec::new(),
            };
            let args_by = variant_lists(p, "args-", &what)?;
            let flash = match p.get("flash") {
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| format!("{what}: `flash` is not a string"))?
                    .to_owned(),
                None => String::from("{die}"),
            };
            let steps = match p.get("steps") {
                Some(v) => v
                    .as_integer()
                    .and_then(|n| u64::try_from(n).ok())
                    .ok_or_else(|| format!("{what}: `steps` is not a step count"))?,
                None => DEFAULT_STEPS,
            };
            let rtc_offset = p
                .get("rtc-offset")
                .map(|v| {
                    v.as_integer()
                        .ok_or_else(|| format!("{what}: `rtc-offset` is not a number"))
                })
                .transpose()?;
            phases.push(Phase {
                scripts,
                args,
                args_by,
                flash,
                steps,
                rtc_offset,
                log,
                log_by,
            });
        }
        let what = format!("scenario {name}");
        let long = flag(d, "long", &what)?.unwrap_or(false);
        scenarios.push(Scenario {
            name: name.clone(),
            title: need("title")?,
            builds: bl,
            status,
            why,
            failing,
            pending,
            phases,
            long,
            plain: flag(d, "plain", &what)?.unwrap_or(false),
            goldens_from: d.get("goldens-from").and_then(toml::Value::as_str).map(str::to_owned),
            boot: flag(d, "boot", &what)?.unwrap_or(false),
            row: d.get("row").and_then(toml::Value::as_str).map(str::to_owned),
        });
    }
    for s in &scenarios {
        if let Some(g) = &s.goldens_from
            && !scenarios.iter().any(|x| &x.name == g)
        {
            return Err(format!("scenario {}: goldens-from '{g}' is unknown", s.name));
        }
    }
    Ok(Defs {
        regions,
        scenarios,
        builds,
        dir: std::path::PathBuf::new(),
    })
}

/// A phase's lists by variant: each `<prefix><variant>` key's strings, by its variant (`args-`, `log-`).
///
/// # Errors
/// A value that is not a list of strings.
#[inline(never)]
fn variant_lists(p: &toml::Table, prefix: &str, what: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut by = BTreeMap::new();
    for (k, v) in p {
        if let Some(variant) = k.strip_prefix(prefix) {
            by.insert(variant.to_owned(), string_list(v, &format!("{what}: {k}"))?);
        }
    }
    Ok(by)
}

/// A `log` pattern, searched for anywhere in the output, with `^` and `$` matching at each line's ends.
///
/// # Errors
/// The pattern does not compile.
pub fn log_regex(rx: &str) -> Result<Regex, regex::Error> {
    Regex::new(&format!("(?m){rx}"))
}

/// The phase's script for the menu set `menus` on `build`: `script-<build>`, else `script-<menus>`, else `script`.
///
/// # Errors
/// No script serves the build: the refusal names the scripts the phase has.
pub fn script_for<'a>(phase: &'a Phase, menus: &str, build: &str) -> Result<&'a str, String> {
    for k in [build, menus, ""] {
        if let Some(s) = phase.scripts.get(k) {
            return Ok(s);
        }
    }
    let has: Vec<String> = phase
        .scripts
        .keys()
        .map(|k| {
            if k.is_empty() {
                String::from("script")
            } else {
                format!("script-{k}")
            }
        })
        .collect();
    let who = if build.is_empty() { menus } else { build };
    Err(format!("\"no script for '{who}' (has: {})\"", has.join(", ")))
}

/// The phase's options, picked as [`script_for`] picks the script: `args-<build>`, else `args-<menus>`, else `args`.
#[must_use]
pub(crate) fn args_for<'a>(phase: &'a Phase, menus: &str, build: &str) -> &'a [String] {
    [build, menus]
        .into_iter()
        .filter(|k| !k.is_empty())
        .find_map(|k| phase.args_by.get(k))
        .unwrap_or(&phase.args)
}

/// The phase's `log` patterns, picked as [`script_for`] picks the script: `log-<build>`, else `log-<menus>`, else
/// `log`.
#[must_use]
pub fn log_for<'a>(phase: &'a Phase, menus: &str, build: &str) -> &'a [String] {
    [build, menus]
        .into_iter()
        .filter(|k| !k.is_empty())
        .find_map(|k| phase.log_by.get(k))
        .unwrap_or(&phase.log)
}

/// `{name}` replaced by its rectangle: `name-<build>`'s, else `name-<menus>`'s, else `name`'s, as a macro's variant is
/// found. A name is a letter, then letters, digits, `_` and `-`.
fn sub_regions(line: &str, regions: &BTreeMap<String, String>, menus: &str, build: &str) -> Result<String, String> {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_len = after
            .char_indices()
            .take_while(|&(i, c)| {
                if i == 0 {
                    c.is_ascii_alphabetic()
                } else {
                    c.is_ascii_alphanumeric() || c == '_' || c == '-'
                }
            })
            .map(|(i, c)| i + c.len_utf8())
            .last()
            .unwrap_or(0);
        if name_len > 0 && after[name_len..].starts_with('}') {
            let name = &after[..name_len];
            let r = [format!("{name}-{build}"), format!("{name}-{menus}"), name.to_owned()]
                .iter()
                .find_map(|k| regions.get(k))
                .ok_or_else(|| format!("unknown region {{{name}}}"))?;
            out.push_str(r);
            rest = &after[name_len + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// The runner's conveniences, expanded before the engine reads the script: `{name}` (a rectangle from `[regions]`:
/// `name-<build>`, else `name-<menus>`, else `name`), `key NAME*N`, `type DIGITS`, `repeat N` … `endrepeat` (not
/// nested), and `use NAME` (the lines of the macro `NAME-<build>`, else `NAME-<menus>`, else `NAME`). Comments (`#` …)
/// and blank lines are dropped.
///
/// # Errors
/// An unknown region or macro, a `use` without one name or nested too deep, a `repeat` without a count, nested or left
/// open, an `endrepeat` alone, or a `type` without digits; the refusal names the line.
pub fn expand(text: &str, regions: &BTreeMap<String, String>, menus: &str, build: &str) -> Result<Vec<String>, String> {
    expand_at(text, regions, menus, build, 0)
}

fn expand_at(
    text: &str,
    regions: &BTreeMap<String, String>,
    menus: &str,
    build: &str,
    depth: u32,
) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for ln in split_lines(text) {
        let code = ln.split('#').next().unwrap_or("");
        lines.push(sub_regions(code, regions, menus, build)?.trim().to_owned());
    }
    let mut out: Vec<String> = Vec::new();
    let mut block: Option<Vec<String>> = None;
    let mut times = 0usize;
    for ln in &lines {
        if ln.is_empty() {
            continue;
        }
        let tok: Vec<&str> = ln.split_whitespace().collect();
        let Some(&op) = tok.first() else { continue };
        if op == "use" {
            if tok.len() != 2 || depth > 4 {
                return Err(format!("bad use: {ln}"));
            }
            let name = tok[1];
            let body = [
                format!("@{name}-{build}"),
                format!("@{name}-{menus}"),
                format!("@{name}"),
            ]
            .iter()
            .find_map(|k| regions.get(k))
            .ok_or_else(|| format!("unknown macro '{name}'"))?;
            let more = expand_at(body, regions, menus, build, depth + 1)?;
            block.as_mut().unwrap_or(&mut out).extend(more);
            continue;
        }
        if op == "repeat" {
            let n = tok
                .get(1)
                .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
            match (block.is_some(), tok.len(), n) {
                (false, 2, Some(n)) => {
                    times = n.parse().map_err(|_| format!("bad repeat: {ln}"))?;
                    block = Some(Vec::new());
                }
                _ => return Err(format!("bad repeat: {ln}")),
            }
            continue;
        }
        if op == "endrepeat" {
            let Some(b) = block.take() else {
                return Err(String::from("endrepeat without repeat"));
            };
            for _ in 0..times {
                out.extend(b.iter().cloned());
            }
            continue;
        }
        let mut exp: Vec<String> = Vec::new();
        let rep = if op == "key" && tok.len() >= 2 {
            key_times(tok[1])
        } else {
            None
        };
        if let Some((key, n)) = rep {
            let mut one = vec!["key", key];
            one.extend(&tok[2..]);
            let line = one.join(" ");
            exp.extend(std::iter::repeat_n(line, n));
        } else if op == "type" {
            let digits = tok.get(1).copied().unwrap_or("");
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'*') {
                return Err(format!("type wants digits: {ln}"));
            }
            for ch in digits.chars() {
                let name = if ch == '*' {
                    String::from("star")
                } else {
                    ch.to_string()
                };
                let mut one = vec!["key", name.as_str()];
                one.extend(&tok[2..]);
                exp.push(one.join(" "));
            }
        } else {
            exp.push(tok.join(" "));
        }
        block.as_mut().unwrap_or(&mut out).extend(exp);
    }
    if block.is_some() {
        return Err(String::from("repeat without endrepeat"));
    }
    Ok(out)
}

/// `NAME*N`: the key and the count, or `None` (`key *` is the `*` key itself).
fn key_times(t: &str) -> Option<(&str, usize)> {
    let star = t.rfind('*')?;
    let (key, n) = (&t[..star], &t[star + 1..]);
    if key.is_empty() || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((key, n.parse().ok()?))
}

/// A script's lines, split at `\n`, `\r\n` or `\r`.
fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find(['\n', '\r']) {
            Some(i) => {
                out.push(&rest[..i]);
                let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[i + skip..];
            }
            None => {
                out.push(rest);
                break;
            }
        }
    }
    out
}

/// The checkpoints a script waits for: every `screen NAME`.
#[must_use]
pub fn checkpoint_names(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| {
            let mut t = l.split_whitespace();
            (t.next() == Some("screen")).then(|| t.next().unwrap_or("").to_owned())
        })
        .collect()
}

/// `screen _NAME`: waited for but pinned to no hash.
#[must_use]
pub fn unpinned(name: &str) -> bool {
    name.starts_with('_')
}

/// Each `screen NAME` given `expect=` from the golden; the lines, and the checkpoints with no golden.
#[must_use]
pub fn with_expect(lines: &[String], golden: &BTreeMap<String, Vec<String>>) -> (Vec<String>, Vec<String>) {
    let mut out = Vec::with_capacity(lines.len());
    let mut missing: Vec<String> = Vec::new();
    for ln in lines {
        let mut line = ln.clone();
        let mut t = ln.split_whitespace();
        if t.next() == Some("screen") {
            let name = t.next().unwrap_or("");
            if !unpinned(name) {
                match golden.get(name).filter(|h| !h.is_empty()) {
                    Some(hs) => {
                        line.push_str(" expect=");
                        line.push_str(&hs.join(","));
                    }
                    None => {
                        if !missing.iter().any(|m| m == name) {
                            missing.push(name.to_owned());
                        }
                    }
                }
            }
        }
        out.push(line);
    }
    (out, missing)
}

/// `{name: hash}` over one run's checkpoints, and the names that saw two different screens; unpinned `_NAME` screens
/// are in neither.
#[must_use]
pub fn consistent(cps: &[(usize, String, String)]) -> (BTreeMap<String, String>, Vec<String>) {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut bad: Vec<String> = Vec::new();
    for (_, n, h) in cps {
        if unpinned(n) {
            continue;
        }
        if let Some(prev) = seen.get(n)
            && prev != h
            && !bad.contains(n)
        {
            bad.push(n.clone());
        }
        seen.entry(n.clone()).or_insert_with(|| h.clone());
    }
    (seen, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> BTreeMap<String, String> {
        BTreeMap::from([(String::from("softkeys"), String::from("0,112,128,16"))])
    }

    #[test]
    fn the_conveniences_expand_in_order() {
        let got = expand(
            "\n screen idle region={softkeys}   # a comment\n key down*3 hold=3M\n type 2309\n repeat 2\n key lsk\n \
             screen m new\n endrepeat\n end\n",
            &r(),
            "",
            "",
        )
        .unwrap();
        assert_eq!(
            got,
            [
                "screen idle region=0,112,128,16",
                "key down hold=3M",
                "key down hold=3M",
                "key down hold=3M",
                "key 2",
                "key 3",
                "key 0",
                "key 9",
                "key lsk",
                "screen m new",
                "key lsk",
                "screen m new",
                "end"
            ]
        );
        assert_eq!(
            expand("key star\nkey star*2\ntype 1*2\nkey hash", &r(), "", "").unwrap(),
            [
                "key star", "key star", "key star", "key 1", "key star", "key 2", "key hash"
            ]
        );
        for bad in [
            "screen x region={nope}",
            "repeat 2\nrepeat 3\nendrepeat",
            "endrepeat",
            "repeat 2\nkey lsk",
            "type 12a",
            "repeat x",
            "use nothing",
            "use",
        ] {
            assert!(expand(bad, &r(), "", "").is_err(), "{bad}");
        }
    }

    #[test]
    fn a_region_has_variants_as_a_macro_has() {
        let r: BTreeMap<String, String> = [("box", "0,0,9,9"), ("box-u", "0,0,5,5"), ("box-b2", "0,0,2,2")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        let at = |menus: &str, build: &str| expand("screen s region={box}", &r, menus, build).unwrap();
        assert_eq!(at("", ""), ["screen s region=0,0,9,9"]);
        assert_eq!(at("v", "b3"), ["screen s region=0,0,9,9"]);
        assert_eq!(at("u", "b1"), ["screen s region=0,0,5,5"]);
        assert_eq!(at("u", "b2"), ["screen s region=0,0,2,2"]);
        // a variant in the set's file reads as one written inline; another set's is refused, and one both files hold
        let builds = "[b1]\nmenus = \"u\"\n[b3]\nmenus = \"v\"\n";
        let main = "[regions]\nbox = \"0,0,9,9\"\n[scenario.s]\ntitle = \"t\"\nscript = \"end\"\n";
        let set = "[regions]\nbox-u = \"0,0,5,5\"\n";
        let inline = main.replace("[scenario.s]", "box-u = \"0,0,5,5\"\n[scenario.s]");
        let one = load_dir_texts(builds, &inline, None, &[]).unwrap();
        let two = load_dir_texts(builds, main, None, &[("u", set)]).unwrap();
        assert_eq!(one.regions, two.regions);
        let e = load_dir_texts(builds, main, None, &[("u", "[regions]\nbox-v = \"0,0,5,5\"\n")]).unwrap_err();
        assert!(e.contains("the region box-v is not a variant of 'u'"), "{e}");
        let e = load_dir_texts(builds, &inline, None, &[("u", set)]).unwrap_err();
        assert!(e.contains("the region box-u is in scenarios.toml too"), "{e}");
    }

    /// `without` takes builds out of the default, every build; beside `builds` it is refused.
    #[test]
    fn a_scenario_leaves_out_the_phones_without_its_feature() {
        let builds = "[b1]\nmenus = \"u\"\n[b2]\nmenus = \"v\"\n";
        let with = |field: &str| {
            load_scenarios(
                &format!("[scenario.s]\ntitle = \"t\"\n{field}script = \"end\"\n"),
                load_builds(builds).unwrap(),
            )
        };
        assert_eq!(with("").unwrap().scenarios[0].builds, ["b1", "b2"]);
        assert_eq!(with("without = [\"b1\"]\n").unwrap().scenarios[0].builds, ["b2"]);
        let e = with("without = [\"b9\"]\n").unwrap_err();
        assert!(e.contains("unknown build 'b9'"), "{e}");
        let e = with("builds = [\"b2\"]\nwithout = [\"b1\"]\n").unwrap_err();
        assert!(e.contains("`builds` and `without` together"), "{e}");
    }

    #[test]
    fn the_header_order_is_the_files() {
        let t = "[regions]\na = \"1\"\n[scenario.z]\ntitle = \"t\"\n[[scenario.z.phase]]\n[scenario.a]\n";
        assert_eq!(header_order(t, "scenario."), ["z", "a"]);
        assert_eq!(header_order("[b2]\nx=1\n[b1]\n", ""), ["b2", "b1"]);
    }

    #[test]
    fn a_menu_sets_scripts_read_the_same_from_its_file_as_inline() {
        let builds = "[b1]\nmenus = \"u\"\n[b2]\nmenus = \"u\"\n[b3]\nmenus = \"v\"\n";
        let inline = "[macros]\nm-u = \"key 1\"\n[scenario.s]\ntitle = \"t\"\nscript = \"end\"\nscript-u = \"key 2\\nend\"\n\
                      script-b2 = \"key 3\\nend\"\n";
        let main = "[macros]\n[scenario.s]\ntitle = \"t\"\nscript = \"end\"\n";
        let set = "[macros]\nm-u = \"key 1\"\n[scenario.s]\nscript-u = \"key 2\\nend\"\nscript-b2 = \"key 3\\nend\"\n";
        let one = load_dir_texts(builds, inline, None, &[]).unwrap();
        let two = load_dir_texts(builds, main, None, &[("u", set)]).unwrap();
        assert_eq!(one.scenarios, two.scenarios);
        assert_eq!(one.regions, two.regions);
        assert_eq!(
            script_for(&two.scenarios[0].phases[0], "u", "b2").unwrap(),
            "key 3\nend"
        );
        assert_eq!(script_for(&two.scenarios[0].phases[0], "v", "b3").unwrap(), "end");
        // the options: a build's, else its menu set's, else the phase's own -- inline or in the set's file alike
        let inline_args = "[scenario.s]\ntitle = \"t\"\nscript = \"end\"\nargs = [\"--net\", \"gprs=1\"]\n\
                      args-u = [\"--net\", \"gprs=1\", \"--sim\", \"none\"]\nargs-b2 = [\"--sim\", \"pin:1234\"]\n";
        let main_args = "[scenario.s]\ntitle = \"t\"\nscript = \"end\"\nargs = [\"--net\", \"gprs=1\"]\n";
        let set_args = "[scenario.s]\nargs-u = [\"--net\", \"gprs=1\", \"--sim\", \"none\"]\nargs-b2 = [\"--sim\", \"pin:1234\"]\n";
        let one = load_dir_texts(builds, inline_args, None, &[]).unwrap();
        let two = load_dir_texts(builds, main_args, None, &[("u", set_args)]).unwrap();
        assert_eq!(one.scenarios, two.scenarios);
        let ph = &two.scenarios[0].phases[0];
        assert_eq!(args_for(ph, "u", "b2"), ["--sim", "pin:1234"]);
        assert_eq!(args_for(ph, "u", "b1"), ["--net", "gprs=1", "--sim", "none"]);
        assert_eq!(args_for(ph, "v", "b3"), ["--net", "gprs=1"]);
        assert_eq!(args_for(ph, "", ""), ["--net", "gprs=1"]);
        let other = "[scenario.s]\nargs-v = [\"--sim\", \"none\"]\n";
        let e = load_dir_texts(builds, main_args, None, &[("u", other)]).unwrap_err();
        assert!(e.contains("args-v is not a script, options or log of 'u'"), "{e}");
        // the patterns: a build's, else its menu set's, else the phase's own -- inline or in the set's file alike; each
        // compiled as the phase's are
        let inline_log = "[scenario.s]\ntitle = \"t\"\nscript = \"end\"\nlog = ['^dsp-l1: ']\n\
                      log-u = ['^camera ']\nlog-b2 = []\n";
        let main_log = "[scenario.s]\ntitle = \"t\"\nscript = \"end\"\nlog = ['^dsp-l1: ']\n";
        let set_log = "[scenario.s]\nlog-u = ['^camera ']\nlog-b2 = []\n";
        let one = load_dir_texts(builds, inline_log, None, &[]).unwrap();
        let two = load_dir_texts(builds, main_log, None, &[("u", set_log)]).unwrap();
        assert_eq!(one.scenarios, two.scenarios);
        let ph = &two.scenarios[0].phases[0];
        assert!(log_for(ph, "u", "b2").is_empty());
        assert_eq!(log_for(ph, "u", "b1"), ["^camera "]);
        assert_eq!(log_for(ph, "v", "b3"), ["^dsp-l1: "]);
        assert_eq!(log_for(ph, "", ""), ["^dsp-l1: "]);
        let other = "[scenario.s]\nlog-v = ['^x']\n";
        let e = load_dir_texts(builds, main_log, None, &[("u", other)]).unwrap_err();
        assert!(e.contains("log-v is not a script, options or log of 'u'"), "{e}");
        let bad = "[scenario.s]\nlog-u = ['(']\n";
        let e = load_dir_texts(builds, main_log, None, &[("u", bad)]).unwrap_err();
        assert!(e.contains("bad log regex '('"), "{e}");
        // a key both hold, the shared script, another set's, a scenario scenarios.toml does not define, a set no
        // build has: refused
        for (top, u, text, says) in [
            (
                inline,
                "u",
                "[scenario.s]
script-u = \"end\"
",
                "is in scenarios.toml too",
            ),
            (
                main,
                "u",
                "[scenario.s]
script = \"end\"
",
                "is not a script, options or log of 'u'",
            ),
            (
                main,
                "u",
                "[scenario.s]
script-b3 = \"end\"
",
                "is not a script, options or log of 'u'",
            ),
            (
                main,
                "u",
                "[scenario.x]
script-u = \"end\"
",
                "not one of scenarios.toml's",
            ),
            (
                main,
                "u",
                "[macros]
m-v = \"key 1\"
",
                "not a variant of 'u'",
            ),
            (
                main,
                "w",
                "[scenario.s]
script-w = \"end\"
",
                "no build of builds.toml has the menus 'w'",
            ),
        ] {
            let e = load_dir_texts(builds, top, None, &[(u, text)]).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
    }

    #[test]
    fn the_scenarios_of_a_family_stand_on_the_shared_ones() {
        let shared = "[regions]\nkeys = \"0,0,1,1\"\nbar = \"0,0,2,2\"\n[macros]\nm = \"key 1\"\n\
                      [scenario.s]\ntitle = \"t\"\nbuilds = [\"other\"]\nstatus = \"failing\"\nwhy = \"w\"\nlong = true\n\
                      steps = 7\nargs = [\"--sim\", \"none\"]\nargs-x = []\nlog = ['^a']\nscript = \"end\"\nscript-x = \"key 9\\nend\"\n\
                      [scenario.p]\ntitle = \"p\"\n[[scenario.p.phase]]\nargs = [\"--nor-out\", \"a\"]\nscript = \"off\"\n\
                      [[scenario.p.phase]]\nflash = \"a\"\nscript = \"end\"\n\
                      [scenario.unnamed]\ntitle = \"u\"\nscript = \"end\"\n";
        let own = "shared = \"../scenarios.toml\"\n[regions]\nkeys = \"0,0,3,3\"\n\
                   [scenario.s]\nlog = ['^b']\nscript-f = \"use m\\nend\"\n\
                   [scenario.p]\n[[scenario.p.phase]]\nscript = \"key 2\\noff\"\n[[scenario.p.phase]]\n\
                   [scenario.own]\ntitle = \"o\"\nscript = \"end\"\n";
        assert_eq!(shared_of(own).unwrap().as_deref(), Some("../scenarios.toml"));
        assert_eq!(shared_of(shared).unwrap(), None);
        assert!(shared_of("shared = 1\n").is_err());
        let d = load_dir_texts("[f1]\nmenus = \"f\"\n", own, Some(shared), &[]).unwrap();
        let names: Vec<&str> = d.scenarios.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["s", "p", "own"],
            "only the scenarios the family names, in its order"
        );
        let s = d.scenario("s").unwrap();
        // what the shared one is, on the family's own builds and with their own standing
        assert_eq!((s.title.as_str(), s.long, s.phases[0].steps), ("t", true, 7));
        assert_eq!(
            (s.builds.as_slice(), s.status),
            ([String::from("f1")].as_slice(), Status::Passing)
        );
        assert_eq!(s.phases[0].args, ["--sim", "none"]);
        assert_eq!(s.phases[0].log, ["^b"], "the family's own field wins");
        assert!(s.phases[0].args_by.is_empty(), "no other phone's options");
        assert_eq!(s.phases[0].scripts.keys().collect::<Vec<_>>(), ["", "f"]);
        assert_eq!(script_for(&s.phases[0], "f", "f1").unwrap(), "use m\nend");
        // several phases, each standing on its own
        let p = &d.scenario("p").unwrap().phases;
        assert_eq!((p[0].args.len(), p[1].flash.as_str()), (2, "a"));
        assert_eq!(script_for(&p[0], "f", "f1").unwrap(), "key 2\noff");
        assert_eq!(script_for(&p[1], "f", "f1").unwrap(), "end");
        // the regions and macros, the family's own first
        assert_eq!(
            expand("use m\nscreen a region={keys} still={bar}", &d.regions, "f", "f1").unwrap(),
            ["key 1", "screen a region=0,0,3,3 still=0,0,2,2"]
        );
    }
}
