// SPDX-License-Identifier: MPL-2.0

//! The speed classes and the held states they start from (`tools/measure/ngfxe-bench/classes.toml`, whose header is the format's
//! description). A held state is the trials' library's `Held`, whose maker makes it (`crate::prep`).

use std::collections::BTreeMap;

use ngfxe_emu_spec::count::parse_count_all;
use ngfxe_trial_builds::held::Held;

/// A key pressed again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repeat {
    /// The key's name.
    pub(crate) key: String,
    /// The first press, relative to the stretch's start.
    pub(crate) first: u64,
    /// Steps between presses.
    pub(crate) every: u64,
    /// How many.
    pub(crate) times: u64,
}

/// A speed class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Class {
    /// Its name.
    pub(crate) name: String,
    /// What it is.
    pub(crate) title: String,
    /// The die.
    pub(crate) build: String,
    /// The held state it starts from (`None`: power-on).
    pub(crate) held: Option<String>,
    /// Machine options (the held state's are added).
    pub(crate) args: Vec<String>,
    /// The stretch.
    pub(crate) steps: u64,
    /// `--keys` during the stretch: `(relative step, key, hold)`, held `hold` steps, else the default hold.
    pub(crate) keys: Vec<(u64, String, Option<u64>)>,
    /// Repeated presses.
    pub(crate) repeat: Option<Repeat>,
    /// The sleep skip dominates it.
    pub(crate) sleeping: bool,
    /// It runs LLE mode (`--dsp lle` in its options or its held state's): LLE mode's floors, not the HLE classes' (the
    /// wasm bench's module has LLE mode, as the web core's LLE module does).
    pub(crate) lle: bool,
}

/// Whether `args` choose LLE mode (`--dsp lle`).
fn lle_mode(args: &[String]) -> bool {
    args.windows(2).any(|w| w[0] == "--dsp" && w[1] == "lle")
}

impl Class {
    /// The class's `--keys` for a stretch starting at step `s0`, in `ngfxe run`'s spelling (`STEP:KEY`, the default 3 M
    /// hold, or `STEP:KEY:HOLD`), in time order; empty for none.
    #[must_use]
    pub(crate) fn keys_spec(&self, s0: u64) -> String {
        let mut ev: Vec<(u64, &str, Option<u64>)> = self
            .keys
            .iter()
            .map(|(at, k, hold)| (s0 + at, k.as_str(), *hold))
            .collect();
        if let Some(r) = &self.repeat {
            for i in 0..r.times {
                ev.push((s0 + r.first + i * r.every, r.key.as_str(), None));
            }
        }
        ev.sort_by_key(|e| e.0);
        ev.iter()
            .map(|(at, k, hold)| match hold {
                Some(h) => format!("{at}:{k}:{h}"),
                None => format!("{at}:{k}"),
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// Every held state and class of a file, by name.
#[derive(Clone, Debug, Default)]
pub(crate) struct Classes {
    /// The held states.
    pub(crate) held: BTreeMap<String, Held>,
    /// The classes, in the file's order.
    pub(crate) classes: Vec<Class>,
}

fn count(v: &toml::Value, what: &str) -> Result<u64, String> {
    match v {
        toml::Value::Integer(i) => u64::try_from(*i).map_err(|_| format!("{what}: a negative count")),
        toml::Value::String(s) => {
            parse_count_all(s.trim_start_matches('+')).ok_or_else(|| format!("{what}: `{s}` is not a count"))
        }
        _ => Err(format!("{what}: not a count")),
    }
}

fn strings(t: &toml::Table, k: &str, what: &str) -> Result<Vec<String>, String> {
    match t.get(k) {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{what}.{k}: strings"))
            })
            .collect(),
        Some(_) => Err(format!("{what}.{k}: a list of strings")),
    }
}

fn string(t: &toml::Table, k: &str, what: &str) -> Result<String, String> {
    t.get(k)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{what}: `{k}` is missing"))
}

impl Classes {
    /// Parses a classes file (the header of `tools/measure/ngfxe-bench/classes.toml` is the format).
    ///
    /// # Errors
    ///
    /// A field missing or of the wrong type, a class naming a held state the file lacks.
    pub(crate) fn parse(text: &str) -> Result<Classes, String> {
        let doc: toml::Table = toml::from_str(text).map_err(|e| format!("the classes file: {e}"))?;
        let mut out = Classes::default();
        if let Some(h) = doc.get("held").and_then(toml::Value::as_table) {
            for (name, v) in h {
                let what = format!("held.{name}");
                let t = v.as_table().ok_or_else(|| format!("{what}: a table"))?;
                let script = string(t, "script", &what)?;
                if !script.contains("mark hold") {
                    return Err(format!("{what}: the script has no `mark hold`"));
                }
                out.held.insert(
                    name.clone(),
                    Held {
                        name: name.clone(),
                        build: string(t, "build", &what)?,
                        args: strings(t, "args", &what)?,
                        prep: strings(t, "prep", &what)?,
                        script,
                    },
                );
            }
        }
        // the classes in the file's order: toml's table is ordered by key, so read the order from the text
        let order: Vec<String> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("[class.")?.strip_suffix(']').map(str::to_owned))
            .collect();
        let c = doc.get("class").and_then(toml::Value::as_table);
        for name in order {
            let what = format!("class.{name}");
            let t = c
                .and_then(|c| c.get(&name))
                .and_then(toml::Value::as_table)
                .ok_or_else(|| format!("{what}: a table"))?;
            let held = t.get("held").and_then(toml::Value::as_str).map(str::to_owned);
            if let Some(h) = &held
                && !out.held.contains_key(h)
            {
                return Err(format!("{what}: no [held.{h}]"));
            }
            let keys = strings(t, "keys", &what)?
                .iter()
                .map(|s| {
                    let mut f = s.split(':');
                    let (Some(at), Some(k), hold, None) = (f.next(), f.next(), f.next(), f.next()) else {
                        return Err(format!("{what}.keys: `{s}` is not +STEP:KEY[:HOLD]"));
                    };
                    let hold = hold
                        .map(|h| count(&toml::Value::String(h.to_owned()), &what))
                        .transpose()?;
                    Ok((count(&toml::Value::String(at.to_owned()), &what)?, k.to_owned(), hold))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let repeat = match t.get("repeat").and_then(toml::Value::as_table) {
                None => None,
                Some(r) => {
                    let w = format!("{what}.repeat");
                    let get = |k: &str| r.get(k).ok_or_else(|| format!("{w}: `{k}` is missing"));
                    Some(Repeat {
                        key: string(r, "key", &w)?,
                        first: count(get("first")?, &w)?,
                        every: count(get("every")?, &w)?,
                        times: count(get("times")?, &w)?,
                    })
                }
            };
            let args = strings(t, "args", &what)?;
            let lle = lle_mode(&args) || held.as_ref().is_some_and(|h| lle_mode(&out.held[h].args));
            out.classes.push(Class {
                title: string(t, "title", &what)?,
                build: string(t, "build", &what)?,
                held,
                args,
                steps: count(
                    t.get("steps").ok_or_else(|| format!("{what}: `steps` is missing"))?,
                    &what,
                )?,
                keys,
                repeat,
                sleeping: t.get("sleeping").and_then(toml::Value::as_bool).unwrap_or(false),
                lle,
                name,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_s_classes_parse() {
        let text = include_str!("../classes.toml");
        let c = Classes::parse(text).unwrap();
        let names: Vec<&str> = c.classes.iter().map(|c| c.name.as_str()).collect();
        for want in ["boot", "idle", "menu", "call", "gprs", "java", "camera"] {
            assert!(names.contains(&want), "the class {want}");
        }
        let menu = c.classes.iter().find(|c| c.name == "menu").unwrap();
        let spec = menu.keys_spec(400_000_000);
        assert!(
            spec.starts_with("410000000:lsk,440000000:down,470000000:down"),
            "{spec}"
        );
        assert_eq!(spec.split(',').count(), 41);
        assert_eq!(c.classes[0].name, "boot", "the file's order");
        // LLE mode's classes: by their own options or their held state's, and no other
        let lle: Vec<&str> = c.classes.iter().filter(|c| c.lle).map(|c| c.name.as_str()).collect();
        assert_eq!(lle.len(), 34, "{lle:?}");
        assert_eq!(&lle[..1], ["lle-boot"]);
        assert_eq!(&lle[2..5], ["lle-search", "lle-tune", "lle-idle"]);
        assert_eq!(&lle[6..9], ["lle-call", "lle-call-efr", "lle-call-amr"]);
        // both families' boots and calls: family B's beside family A's; and the later DSP
        // generation's boot, idle and three calls, the five after the first ten, on a build of their own (a class
        // appended after them moves the counts alone)
        let (boots, calls) = (
            lle.iter().filter(|n| n.starts_with("lle-boot")).count(),
            lle.iter().filter(|n| n.starts_with("lle-call")).count(),
        );
        assert_eq!((boots, calls), (4, 10), "{lle:?}");
        let builds: Vec<&str> = c.classes.iter().filter(|c| c.lle).map(|c| c.build.as_str()).collect();
        assert!(builds[10..15].iter().all(|b| *b == builds[10]), "{builds:?}");
        assert!(!builds[..10].contains(&builds[10]), "{builds:?}");
        // the 3220's Java games: the five held in play and the cold path into the first, after the first five, on the
        // same build
        assert!(lle[15..21].iter().all(|n| n.starts_with("lle-java")), "{lle:?}");
        assert!(builds[15..21].iter().all(|b| *b == builds[10]), "{builds:?}");
        // every other release build's Java games: two a build, after the 3220's, on four builds of their own
        assert!(lle[21..29].iter().all(|n| n.starts_with("lle-java")), "{lle:?}");
        let others: std::collections::BTreeSet<&str> = builds[21..29].iter().copied().collect();
        assert_eq!(others.len(), 4, "{builds:?}");
        assert!(!others.contains(builds[10]), "{builds:?}");
        // the next build of the later generation's boot, idle and three calls, after the Java games, on a build of its
        // own
        assert!(builds[29..34].iter().all(|b| *b == builds[29]), "{builds:?}");
        assert!(!builds[..29].contains(&builds[29]), "{builds:?}");
        assert!(
            lle[29].starts_with("lle-boot") && lle[30].starts_with("lle-idle"),
            "{lle:?}"
        );
        assert!(
            c.classes.iter().all(|c| c.lle == c.name.starts_with("lle-")),
            "LLE mode's classes are the lle- ones"
        );
    }

    /// A key held longer than the default (a pinball's plunger) is `--keys`' `STEP:KEY:HOLD`; a
    /// malformed one is refused at the parse.
    #[test]
    fn a_class_key_may_carry_its_hold() {
        let c = Classes::parse(
            "[class.x]\ntitle = \"x\"\nbuild = \"b\"\nsteps = 10\nkeys = [\"+2M:5:39M\", \"+1M:select\"]\n",
        )
        .unwrap();
        assert_eq!(c.classes[0].keys_spec(100), "1000100:select,2000100:5:39000000");
        for bad in ["+1M", "+1M:5:x", "+1M:5:3M:4M"] {
            let t = format!("[class.x]\ntitle = \"x\"\nbuild = \"b\"\nsteps = 10\nkeys = [\"{bad}\"]\n");
            assert!(Classes::parse(&t).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_class_naming_a_missing_state_is_refused() {
        let e = Classes::parse("[class.x]\ntitle = \"x\"\nbuild = \"b\"\nheld = \"nope\"\nsteps = 10\n").unwrap_err();
        assert!(e.contains("no [held.nope]"), "{e}");
    }
}
