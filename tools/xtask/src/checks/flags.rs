// SPDX-License-Identifier: MPL-2.0

//! `check-flags`: the app's feature flags held to their one registry (`ngfxe_app_model::flags`), in the fast tier, with
//! `--self-test`.
//!
//! | # | Finding | Severity |
//! |---|---|---|
//! | F1 | the registry's own rules: keys, duplicates and clashing names (a key's `flag.<key>`, an alias, a parameter), a Release flag's stage and expiry (at most 180 days), an Ops flag's review, a Host flag's carrier and determinism trial, a switch's name, a default among the values | error |
//! | F2 | a registered flag the app's code uses nowhere (its key named, or its carrier one the core's switches read for it; the families' two may wait for one, [`FAMILY_FLAGS`]) — a key used but not registered is TypeScript's own error (`FlagKey`); a determinism trial named that no test has | error |
//! | F3 | a Release flag expired by the commit's own date (`git log -1 --format=%cs`: a commit's verdict never changes with the calendar); a warning 14 days before | error, warning |
//! | F4 | `deploy/env/*.json`: the file read as the app reads it, its name its file's, its flags registered and typed, no Diagnostic flag set, no Experimental one outside `local`, prod's overrides `listed` | error |
//! | F5 | a Preview flag off in `dev.json`, or on in `prod.json` | warning |
//! | F7 | the flags' register is the registry's (`cargo xtask gen ts` writes it) | error |
//! | F8 | every name the app's code reads from its address (`URLSearchParams`' `get`, `has`) is a flag's alias or a parameter of the registry's | error |
//!
//! The registry's and the environments' rules (F1, F3, F4, F5: `check_registry`, `check_env`) are the repository's and
//! live here; `ngfxe_app_model::flags` keeps the registry, its resolution and the register it writes. `cargo xtask app
//! render` holds a deployment's own file to `check_env` too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use ngfxe_app_model::env::EnvFile;
use ngfxe_app_model::flags::{
    self, ADDRESS_PREFIX, CANONICAL_TRIAL, Carrier, FLAGS, Flag, Given, Kind, Overrides, PARAMS, Param, REGISTER,
    RELEASE_DAYS, Reach, Stage, Value,
};

use crate::util::report::Report;

use crate::util::report::Check;

/// `check-flags`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-flags", check, self_test);

/// The environments' sources.
const ENV_DIR: &str = "deploy/env";

/// The app's sources the code checks read (F2, F8): the web app's and the core client's, tests left out.
const SOURCES: &[&str] = &[
    "src/emulator/apps/ngfxe-app-ui/src",
    "src/emulator/libs/app/ngfxe-core/src",
];

/// The flags that offer the families of phones with web modules of their own. The page's table of the families
/// (`families.ts`) names for each the one that offers it, so once every such family has a phone in a release, no code
/// names `models.next`, and it waits for the next family. F2 lets these two stand; their expiry (F3) still ends them.
const FAMILY_FLAGS: [&str; 2] = ["models.early", "models.next"];

/// Where the determinism trials are looked for (F2): the tests' crates and every crate's tests.
const TRIALS: &[&str] = &["tests", "src"];

/// A finding in a report.
fn said(r: &mut Report, f: &Finding) {
    let line = format!("{}: {}", f.rule, f.what);
    if f.error {
        r.fail(line);
    } else {
        r.note(format!("warning {line}"));
    }
}

/// The source files under `dir` with one of `exts`, tests and generated files left out.
fn files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        if p.is_dir() {
            if !matches!(name.as_str(), "node_modules" | "dist" | "generated" | "test" | "target") {
                files(&p, exts, out);
            }
        } else if exts.iter().any(|e| name.ends_with(e)) && !name.contains(".test.") {
            out.push(p);
        }
    }
}

/// The names `text` reads from an address: `new URLSearchParams(…).get("x")` / `.has("x")`, and `q.get("x")` where
/// `q` was made `new URLSearchParams(…)` in the same file.
fn address_reads(text: &str) -> BTreeSet<String> {
    let mut vars: BTreeSet<String> = BTreeSet::new();
    for (at, _) in text.match_indices("= new URLSearchParams(") {
        let before = text.get(..at).unwrap_or_default().trim_end();
        let var: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !var.is_empty() {
            vars.insert(var);
        }
    }
    let mut out = BTreeSet::new();
    for method in [".get(\"", ".has(\""] {
        for (at, _) in text.match_indices(method) {
            let before = text.get(..at).unwrap_or_default();
            let receiver: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let inline = before.trim_end().ends_with(')') && {
                // `new URLSearchParams(…)` just before: its opening on the same line
                let line = before.rsplit('\n').next().unwrap_or_default();
                line.contains("new URLSearchParams(")
            };
            if !(inline || vars.contains(&receiver)) {
                continue;
            }
            let rest = text.get(at + method.len()..).unwrap_or_default();
            if let Some(end) = rest.find('"') {
                out.insert(rest.get(..end).unwrap_or_default().to_owned());
            }
        }
    }
    out
}

/// F8 over `reads`: each name a flag's alias, `flag.<key>` or a parameter.
fn unregistered(reads: &BTreeSet<String>, flags: &[Flag], params: &[Param]) -> Vec<String> {
    reads
        .iter()
        .filter(|n| {
            !flags.iter().any(|f| f.alias == Some(n.as_str()))
                && !params.iter().any(|p| p.name == n.as_str())
                && !n.starts_with(ADDRESS_PREFIX)
        })
        .cloned()
        .collect()
}

/// F2: the flags of `flags` that `code` (the sources' text) never names and whose carrier the core's switches do not
/// read for them, those of the families ([`FAMILY_FLAGS`]) left out.
fn dead<'a>(flags: &'a [Flag], code: &str) -> Vec<&'a str> {
    flags
        .iter()
        .filter(|f| {
            let generic = matches!(f.carrier, Carrier::Xlat | Carrier::Speed | Carrier::Log);
            let family = FAMILY_FLAGS.contains(&f.key);
            !generic && !family && !code.contains(&format!("\"{}\"", f.key))
        })
        .map(|f| f.key)
        .collect()
}

/// A finding of the registry's or an environment's rules: an error fails the tree, a warning is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    /// Its rule, `F1` …
    pub(crate) rule: &'static str,
    /// An error (else a warning).
    pub(crate) error: bool,
    /// What, in words.
    pub(crate) what: String,
}

fn err(rule: &'static str, what: String) -> Finding {
    Finding {
        rule,
        error: true,
        what,
    }
}

fn warn(rule: &'static str, what: String) -> Finding {
    Finding {
        rule,
        error: false,
        what,
    }
}

/// The day number of a `YYYY-MM-DD` date (days since 1970-01-01), or `None` for a date that is no day.
#[must_use]
fn day_of(date: &str) -> Option<i64> {
    ngfxe_host::clock::day_of_text(date)
}

/// Whether `key` is `area.name`: lower-case words of letters, digits and `_`, two of them.
fn is_key(key: &str) -> bool {
    let word = |w: &str| {
        !w.is_empty()
            && w.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
            && w.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    matches!(key.split_once('.'), Some((a, n)) if word(a) && word(n))
}

/// The registry's own rules (F1) and the expiries against `today` (`YYYY-MM-DD`, the commit's own date: F3, a warning
/// 14 days before).
#[must_use]
fn check_registry(flags: &[Flag], params: &[Param], today: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let today = day_of(today);
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut claim = |name: String, by: String, out: &mut Vec<Finding>| {
        if let Some(other) = names.insert(name.clone(), by.clone()) {
            out.push(err("F1", format!("`{name}` is both {other}'s and {by}'s")));
        }
    };
    for p in params {
        claim(p.name.to_owned(), format!("the parameter {}", p.name), &mut out);
    }
    for f in flags {
        let k = f.key;
        if !is_key(k) {
            out.push(err("F1", format!("{k}: a key is `area.name`, lower case")));
        }
        claim(format!("{ADDRESS_PREFIX}{k}"), format!("the flag {k}"), &mut out);
        if let Some(a) = f.alias {
            claim(a.to_owned(), format!("the flag {k}'s alias"), &mut out);
        }
        match (f.kind, f.stage) {
            (Kind::Release, None) => out.push(err("F1", format!("{k}: a Release flag has a stage"))),
            (Kind::Ops | Kind::Diagnostic, Some(_)) => {
                out.push(err("F1", format!("{k}: only a Release flag has a stage")));
            }
            _ => {}
        }
        if f.kind == Kind::Ops && f.review.is_none_or(|r| day_of(r).is_none()) {
            out.push(err("F1", format!("{k}: an Ops flag names its review (YYYY-MM-DD)")));
        }
        let added = day_of(f.added);
        if added.is_none() {
            out.push(err("F1", format!("{k}: added {:?} is not YYYY-MM-DD", f.added)));
        }
        if f.kind == Kind::Release {
            match (added, f.expires.and_then(day_of)) {
                (Some(a), Some(e)) if e > a + RELEASE_DAYS => out.push(err(
                    "F1",
                    format!("{k}: expires more than {RELEASE_DAYS} days after it was added"),
                )),
                (_, None) => out.push(err("F1", format!("{k}: a Release flag expires (YYYY-MM-DD)"))),
                (Some(_), Some(e)) => match today {
                    Some(t) if t > e => out.push(err("F3", format!("{k}: expired on {}", f.expires.unwrap_or("")))),
                    Some(t) if t + 14 > e => {
                        out.push(warn("F3", format!("{k}: expires on {}", f.expires.unwrap_or(""))));
                    }
                    _ => {}
                },
                _ => {}
            }
        } else if f.expires.is_some() {
            out.push(err("F1", format!("{k}: only a Release flag expires")));
        }
        if f.reach == Reach::Host {
            if f.determinism.is_none_or(str::is_empty) {
                out.push(err("F1", format!("{k}: a Host flag names its determinism trial")));
            }
            if f.carrier == Carrier::Page {
                out.push(err("F1", format!("{k}: a Host flag is carried to the core")));
            }
        }
        if matches!(f.carrier, Carrier::Speed | Carrier::Log) != f.switch.is_some() {
            out.push(err(
                "F1",
                format!("{k}: a speed switch's flag names the switch, and only it"),
            ));
        }
        if f.carrier == Carrier::Xlat && !matches!(f.value, Value::Bool { .. }) {
            out.push(err("F1", format!("{k}: the translator's flag is on or off")));
        }
        if f.hosts.is_empty() {
            out.push(err("F1", format!("{k}: a flag means something on a host")));
        }
        if f.description.is_empty() || f.owner.is_empty() {
            out.push(err(
                "F1",
                format!("{k}: a flag says what it does and who answers for it"),
            ));
        }
        let fine = match f.value {
            Value::Choice { choices, default } => choices.len() >= 2 && choices.contains(&default),
            Value::Int { min, max, default } => min <= default && default <= max,
            _ => true,
        };
        if !fine {
            out.push(err("F1", format!("{k}: its default is not one of its values")));
        }
    }
    out
}

/// An environment's file against the registry (F4 and F5): the keys registered, the values typed, no Diagnostic flag
/// set, no Experimental flag outside `local`, prod not allowing every override; a Preview flag off in dev or on in prod
/// is a warning (prod offers everything at first).
#[must_use]
pub(crate) fn check_env(env: &EnvFile) -> Vec<Finding> {
    let mut out = Vec::new();
    let name = env.env.as_str();
    if name == "prod" && env.overrides == Overrides::Any {
        out.push(err("F4", String::from("prod: `overrides` is `listed`, never `any`")));
    }
    for (k, v) in &env.flags {
        let Some(f) = flags::find(k) else {
            out.push(err("F4", format!("{name}: `{k}` is no flag")));
            continue;
        };
        if !f.accepts(v) {
            out.push(err("F4", format!("{name}: `{k}` = {v}: not one of its values")));
        }
        if f.kind == Kind::Diagnostic {
            out.push(err(
                "F4",
                format!("{name}: `{k}` is a Diagnostic flag: never set by an environment"),
            ));
        }
        if f.stage == Some(Stage::Experimental) && name != "local" {
            out.push(err("F4", format!("{name}: `{k}` is Experimental: local alone")));
        }
    }
    for f in FLAGS.iter().filter(|f| f.stage == Some(Stage::Preview)) {
        let on = env.flags.get(f.key) == Some(&Given::Bool(true));
        if name == "dev" && !on {
            out.push(warn("F5", format!("dev: the Preview flag `{}` is off", f.key)));
        }
        if name == "prod" && on {
            out.push(warn(
                "F5",
                format!("prod: the Preview flag `{}` is on (released in all but name)", f.key),
            ));
        }
    }
    out
}

/// The commit's own date, `YYYY-MM-DD` (today's when git cannot say).
fn commit_date(root: &Path) -> String {
    Command::new("git")
        .args(["log", "-1", "--format=%cs"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|d| day_of(d).is_some())
        .unwrap_or_else(|| String::from("1970-01-01"))
}

/// The check.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-flags");
    let date = commit_date(root);
    // F1, F3
    for f in check_registry(FLAGS, PARAMS, &date) {
        said(&mut r, &f);
    }
    // F4, F5: the environments' sources
    let mut envs = 0;
    let dir = root.join(ENV_DIR);
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    names.sort();
    for p in names {
        envs += 1;
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        let text = std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?;
        match EnvFile::parse(&text) {
            Err(e) => r.fail(format!("F4: {ENV_DIR}/{stem}.json: {e}")),
            Ok(env) => {
                if env.env != stem {
                    r.fail(format!("F4: {ENV_DIR}/{stem}.json names the environment {:?}", env.env));
                }
                for f in check_env(&env) {
                    said(&mut r, &f);
                }
            }
        }
    }
    // F2, F8: the app's code
    let mut sources = Vec::new();
    for d in SOURCES {
        files(&root.join(d), &[".ts", ".tsx"], &mut sources);
    }
    let mut code = String::new();
    let mut reads = BTreeSet::new();
    for p in &sources {
        let text = std::fs::read_to_string(p).with_context(|| format!("cannot read {}", p.display()))?;
        for n in address_reads(&text) {
            reads.insert(n);
        }
        code.push_str(&text);
    }
    for k in dead(FLAGS, &code) {
        r.fail(format!("F2: the flag {k} is used nowhere in the app's code"));
    }
    for n in unregistered(&reads, FLAGS, PARAMS) {
        r.fail(format!(
            "F8: the app reads `?{n}=` from its address: no flag's alias and no parameter of the registry's"
        ));
    }
    // F2: the determinism trials exist
    let mut rust = Vec::new();
    for d in TRIALS {
        files(&root.join(d), &[".rs"], &mut rust);
    }
    let mut trials: BTreeSet<String> = BTreeSet::new();
    for p in &rust {
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            trials.insert(stem.to_owned());
        }
        let text = std::fs::read_to_string(p).unwrap_or_default();
        for (at, _) in text.match_indices("fn ") {
            let name: String = text
                .get(at + 3..)
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                trials.insert(name);
            }
        }
    }
    for f in FLAGS {
        if let Some(t) = f.determinism
            && !trials.contains(t)
        {
            r.fail(format!("F2: {}'s determinism trial `{t}` is no test here", f.key));
        }
    }
    // F7: the register
    let reg = root.join(REGISTER);
    let have = std::fs::read_to_string(&reg).unwrap_or_default();
    if have.replace("\r\n", "\n") != flags::register_markdown() {
        r.fail(format!(
            "F7: {REGISTER} is not the registry's: run `cargo xtask gen ts`"
        ));
    }
    r.note(format!(
        "{} flags, {} parameters; {envs} environments' files; {} sources read, {} names read from the address; the \
         commit's date {date}; the canonical-options trial `{CANONICAL_TRIAL}`",
        FLAGS.len(),
        PARAMS.len(),
        sources.len(),
        reads.len()
    ));
    Ok(r)
}

/// Negative controls: a read of an unregistered name is found (inline and through a variable), a registered one is
/// not; a flag no code names is dead, one named, carried or a family's is not; the registry's and the environments'
/// rules find what they must (`check_registry`, `check_env`).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-flags --self-test");
    let text = "const q = new URLSearchParams(search);\nq.get(\"xlat\");\nq.has(\"nope\");\n\
                const x = new URLSearchParams(location.search).get(\"power\");\nmap.get(\"other\");\n";
    let reads = address_reads(text);
    let want: BTreeSet<String> = ["xlat", "nope", "power"].iter().map(|s| (*s).to_owned()).collect();
    if reads != want {
        r.fail(format!("F8: the reads found are {reads:?}, not {want:?}"));
    }
    if unregistered(&reads, FLAGS, PARAMS) != ["nope"] {
        r.fail("F8: `nope` alone is unregistered");
    }
    let code = "flagOn(flags, \"images.premade\")";
    let d = dead(FLAGS, code);
    if d.contains(&"images.premade") || d.contains(&"dsp.xlat") || !d.contains(&"debug.measure") {
        r.fail(format!("F2: the dead flags found are {d:?}"));
    }
    for k in FAMILY_FLAGS {
        if d.contains(&k) || !FLAGS.iter().any(|f| f.key == k) {
            r.fail(format!(
                "F2: the families' flag {k} is registered, and no family has to name it"
            ));
        }
    }
    let bad = [Flag {
        alias: Some("power"),
        determinism: None,
        ..FLAGS.iter().find(|f| f.key == "dsp.xlat").copied().unwrap_or(FLAGS[0])
    }];
    let found = check_registry(&bad, PARAMS, "2026-10-25");
    if !found.iter().any(|f| f.what.contains("`power` is both"))
        || !found.iter().any(|f| f.what.contains("determinism"))
    {
        r.fail(format!("F1: {found:?}"));
    }
    match EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "prod", "flags": {"debug.core": "mock"}}"#) {
        Ok(env) => {
            let f = check_env(&env);
            if f.len() < 2 {
                r.fail(format!("F4: prod's `any` and a Diagnostic flag set: {f:?}"));
            }
        }
        Err(e) => r.fail(format!("F4: the sample does not read: {e}")),
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::flags::{Host, Overridable};

    /// A flag as the registry's own builder makes one: a Page flag of the web, overridable by anyone.
    const fn flag(key: &'static str, kind: Kind, value: Value, reach: Reach, carrier: Carrier) -> Flag {
        Flag {
            key,
            kind,
            stage: None,
            value,
            reach,
            hosts: &[Host::Web],
            carrier,
            switch: None,
            overridable: Overridable::Anyone,
            alias: None,
            determinism: None,
            description: "",
            owner: "the maintainers",
            added: "2026-10-25",
            expires: None,
            review: None,
        }
    }

    #[test]
    fn the_registry_keeps_its_own_rules() {
        let found = check_registry(FLAGS, PARAMS, "2026-10-25");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_broken_registry_is_found_out() {
        let bad = [
            Flag {
                stage: Some(Stage::Preview),
                expires: Some("2027-06-01"),
                ..flag(
                    "x.new",
                    Kind::Release,
                    Value::Bool { default: false },
                    Reach::Page,
                    Carrier::Page,
                )
            },
            Flag {
                alias: Some("power"),
                ..flag(
                    "BadKey",
                    Kind::Diagnostic,
                    Value::Bool { default: false },
                    Reach::Host,
                    Carrier::Page,
                )
            },
            Flag {
                stage: Some(Stage::Preview),
                expires: Some("2026-11-01"),
                ..flag(
                    "x.soon",
                    Kind::Release,
                    Value::Bool { default: false },
                    Reach::Page,
                    Carrier::Page,
                )
            },
        ];
        let found = check_registry(&bad, PARAMS, "2026-10-25");
        let has = |rule: &str, words: &str| found.iter().any(|f| f.rule == rule && f.what.contains(words));
        assert!(has("F1", "more than 180 days"), "{found:?}");
        assert!(has("F1", "`area.name`"), "{found:?}");
        assert!(has("F1", "`power` is both"), "{found:?}");
        assert!(has("F1", "names its determinism trial"), "{found:?}");
        assert!(has("F1", "carried to the core"), "{found:?}");
        assert!(
            found.iter().any(|f| f.rule == "F3" && !f.error),
            "a warning 14 days before: {found:?}"
        );
        let expired = check_registry(&bad[2..], PARAMS, "2026-12-01");
        assert!(expired.iter().any(|f| f.rule == "F3" && f.error), "{expired:?}");
    }

    #[test]
    fn an_environment_is_held_to_the_registry() {
        let mut env = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "prod"}"#).unwrap();
        env.flags
            .insert(String::from("debug.core"), Given::String("mock".into()));
        env.flags.insert(String::from("no.such"), Given::Bool(true));
        env.flags
            .insert(String::from("images.premade"), Given::String("yes".into()));
        let found = check_env(&env);
        let has = |words: &str| {
            found
                .iter()
                .any(|f| f.rule == "F4" && f.error && f.what.contains(words))
        };
        assert!(has("`listed`, never `any`"), "{found:?}");
        assert!(has("Diagnostic"), "{found:?}");
        assert!(has("is no flag"), "{found:?}");
        assert!(has("not one of its values"), "{found:?}");
        env.overrides = Overrides::Listed;
        env.flags.clear();
        env.flags.insert(String::from("images.premade"), Given::Bool(true));
        assert!(check_env(&env).is_empty());
    }

    #[test]
    fn dates_count_days() {
        assert_eq!(day_of("1970-01-01"), Some(0));
        assert_eq!(day_of("2000-03-01"), Some(11_017));
        assert_eq!(
            day_of("2026-10-25").zip(day_of("2027-04-23")).map(|(a, b)| b - a),
            Some(180)
        );
        assert_eq!(day_of("2026-13-01"), None);
        assert_eq!(day_of("2026-02-31"), None);
        assert_eq!(day_of("26-10-25"), None);
    }
}
