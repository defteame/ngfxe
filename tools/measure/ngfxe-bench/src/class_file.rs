// SPDX-License-Identifier: MPL-2.0

//! The speed classes and the held states they start from (`tools/measure/ngfxe-bench/classes.toml`, whose header is the format's
//! description). A held state is the trials' library's `Held`, whose maker makes it (`crate::prep`); a state reached
//! with no scenario, by presses to a step, is a [`Fixed`] one (`classes-tiku.toml`: a family whose run takes no
//! scripted user yet).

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

/// A held state reached with no scenario: from power-on by its presses to its step, in one `ngfxe run` (`crate::prep`'s
/// `fixed_snapshot`), for a family whose run takes no scripted user yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fixed {
    /// Its name.
    pub(crate) name: String,
    /// The die: a build's name in the dies' cache.
    pub(crate) build: String,
    /// Machine options every run from it takes.
    pub(crate) args: Vec<String>,
    /// Options only the runs that reach it take (`--call-in`: the call is in the snapshot after).
    pub(crate) prep: Vec<String>,
    /// The step it is held at.
    pub(crate) step: u64,
    /// The presses on the way, as `--keys` spells them (`STEP:KEY[:HOLD]`, steps from power-on), or empty.
    pub(crate) keys: String,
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
    /// The held states reached with no scenario.
    pub(crate) fixed: BTreeMap<String, Fixed>,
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
                // a state with a step and no script: reached by its presses alone
                if !t.contains_key("script")
                    && let Some(step) = t.get("steps")
                {
                    // each press as `--keys` spells it, its counts in digits
                    let keys = strings(t, "keys", &what)?
                        .iter()
                        .map(|k| {
                            let mut f = k.split(':');
                            let bad = || format!("{what}.keys: `{k}` is not STEP:KEY[:HOLD]");
                            let (Some(at), Some(key), hold, None) = (f.next(), f.next(), f.next(), f.next()) else {
                                return Err(bad());
                            };
                            let at = parse_count_all(at).ok_or_else(bad)?;
                            match hold {
                                None => Ok(format!("{at}:{key}")),
                                Some(h) => Ok(format!("{at}:{key}:{}", parse_count_all(h).ok_or_else(bad)?)),
                            }
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    out.fixed.insert(
                        name.clone(),
                        Fixed {
                            name: name.clone(),
                            build: string(t, "build", &what)?,
                            args: strings(t, "args", &what)?,
                            prep: strings(t, "prep", &what)?,
                            step: count(step, &what)?,
                            keys: keys.join(","),
                        },
                    );
                    continue;
                }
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
                && !out.fixed.contains_key(h)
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
            let lle = lle_mode(&args)
                || held.as_ref().is_some_and(|h| {
                    out.held
                        .get(h)
                        .map_or_else(|| lle_mode(&out.fixed[h].args), |s| lle_mode(&s.args))
                });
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

    #[test]
    fn the_tiku_family_s_classes_parse() {
        let c = Classes::parse(include_str!("../classes-tiku.toml")).unwrap();
        let names: Vec<&str> = c.classes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["tiku-boot", "tiku-idle", "tiku-menu", "tiku-call"]);
        // its held states are reached by steps and presses, no scenario, on the one build every class runs: the idle
        // screen by a step alone, the call by the network's call and Send
        assert!(c.held.is_empty());
        let f = &c.fixed["tiku-idle"];
        assert_eq!((f.step, f.keys.as_str(), f.prep.len()), (420_000_000, "", 0));
        let call = &c.fixed["tiku-call"];
        assert_eq!((call.step, call.keys.as_str()), (540_000_000, "500000000:send"));
        assert_eq!(call.prep, ["--call-in", "420M:+15551234"]);
        assert!(c.classes.iter().all(|k| k.build == f.build), "{c:?}");
        // every class LLE mode's and busy, the menu's walk the main menu's round
        assert!(c.classes.iter().all(|c| c.lle && !c.sleeping), "{c:?}");
        let menu = &c.classes[2];
        let spec = menu.keys_spec(420_000_000);
        assert!(
            spec.starts_with("430000000:select,450000000:down,470000000:down"),
            "{spec}"
        );
        assert!(spec.ends_with("650000000:down"), "{spec}");
        assert_eq!(spec.split(',').count(), 12);
    }

    /// The 6230's scenes: held states reached by presses alone, each class 10 guest seconds of LLE mode with its keys.
    #[test]
    fn the_tiku_family_s_scenes_parse() {
        let c = Classes::parse(include_str!("../classes-tiku-scenes.toml")).unwrap();
        let names: Vec<&str> = c.classes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "tiku-menus",
                "tiku-settings",
                "tiku-gallery",
                "tiku-tones",
                "tiku-recorder",
                "tiku-camera",
                "tiku-arec",
                "tiku-vrec",
                "tiku-vplay",
                "tiku-race",
                "tiku-chess-played",
                "tiku-golf-played",
                "tiku-web"
            ]
        );
        assert!(c.held.is_empty());
        assert!(c.fixed.values().all(|f| f.prep.is_empty()), "{c:?}");
        assert_eq!(c.fixed["tiku-recorder"].step, 940_000_000);
        assert!(c.fixed["tiku-tones"].keys.ends_with("620000000:select"), "{c:?}");
        // ten guest seconds each, the clip's playback to its end, the two pages fetched
        let ten = |k: &&Class| {
            k.steps
                == match k.name.as_str() {
                    "tiku-vplay" => 300_000_000,
                    "tiku-web" => 390_000_000,
                    _ => 260_000_000,
                }
        };
        assert!(c.classes.iter().all(|k| k.lle && ten(&k)), "{c:?}");
        assert_eq!(c.fixed["tiku-vclip"].step, 1_020_000_000);
        assert!(
            c.fixed["tiku-vclip"].keys.ends_with("710000000:right,740000000:select"),
            "{c:?}"
        );
        // the pages come from the operator's own network, over GPRS
        assert_eq!(c.fixed["tiku-web"].args, ["--net", "gprs=1,internet=operator,time=off"]);
        let class = |name: &str| c.classes.iter().find(|k| k.name == name).unwrap();
        // the race: up held from the countdown's end, steered left and right
        let race = class("tiku-race").keys_spec(1_500_000_000);
        assert!(
            race.starts_with("1630000000:up:120000000,1640000000:left:8000000"),
            "{race}"
        );
        // the gallery: 25 rows, one every 10 M steps
        let rows = class("tiku-gallery").keys_spec(620_000_000);
        assert_eq!(rows.matches(":down").count(), 25, "{rows}");
        assert!(rows.starts_with("630000000:down,640000000:down"), "{rows}");
    }

    /// A state reached by presses to a step: its keys as `--keys` spells them, in digits; a malformed one refused.
    #[test]
    fn a_fixed_held_state_parses_its_step_and_presses() {
        let c = Classes::parse(
            "[held.s]\nbuild = \"b\"\nsteps = \"300M\"\nkeys = [\"280M:select\", \"290M:down:1M\"]\n\
             prep = [\"--call-in\", \"250M:+1\"]\n[class.x]\ntitle = \"x\"\nbuild = \"b\"\nheld = \"s\"\nsteps = 10\n",
        )
        .unwrap();
        let f = &c.fixed["s"];
        assert_eq!(
            (f.step, f.keys.as_str()),
            (300_000_000, "280000000:select,290000000:down:1000000")
        );
        assert_eq!(f.prep, ["--call-in", "250M:+1"]);
        assert_eq!(c.classes[0].held.as_deref(), Some("s"));
        for bad in ["280M", "x:select", "1M:down:x", "1M:a:2M:3M"] {
            let t = format!("[held.s]\nbuild = \"b\"\nsteps = 9\nkeys = [\"{bad}\"]\n");
            assert!(Classes::parse(&t).is_err(), "{bad}");
        }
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
