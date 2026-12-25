// SPDX-License-Identifier: MPL-2.0

//! The test apps (`tests/midlets`, built by `cargo xtask midlets`) for the scenarios that fetch one over the air. They
//! are in no repository, so a scenario names them by a placeholder and is skipped, with a line saying so, where they are
//! not built: [`MIDLETS`], their folder (`--ota-offer {midlets}/hello/hello.jad`), and [`INTERNET`], a copy of the
//! canned internet with each of [`SITES`]' apps on its site (`--internet-from {internet}`).

use std::io;
use std::path::{Path, PathBuf};

use crate::defs::Defs;
use crate::job::{Job, phase_args};

/// A phase's placeholder for the folder of the built test apps, `<name>/<name>.jad` and `.jar` in it.
pub const MIDLETS: &str = "{midlets}";

/// A phase's placeholder for a copy of the definitions' `internet/`, made for the job, with the apps of [`SITES`].
pub const INTERNET: &str = "{internet}";

/// The apps the canned internet offers, each with its site: Hello, and Net test, which opens each kind of connection.
pub const SITES: [(&str, &str); 2] = [("hello", "ota.test"), ("jnet", "jnet.test")];

/// The folder of the built test apps, when it is there: `given` (`--midlets`), else `midlets/` in the target folder the
/// program `exe` was built into (`<target>/<profile>/ngfxe`), where `cargo xtask midlets` puts them.
#[must_use]
pub fn folder(given: Option<&Path>, exe: &Path) -> Option<PathBuf> {
    let d = match given {
        Some(d) => d.to_path_buf(),
        None => exe.parent()?.parent()?.join("midlets"),
    };
    d.is_dir().then_some(d)
}

/// The descriptor of the app `name` in `midlets`.
#[must_use]
pub fn descriptor(midlets: &Path, name: &str) -> PathBuf {
    midlets.join(name).join(format!("{name}.jad"))
}

/// The first file `job` needs of the built test apps that is not in `here`, their folder when it is there; such a job is
/// skipped. `None` when every one is there, or the job needs none.
#[must_use]
pub fn absent(defs: &Defs, job: &Job, here: Option<&Path>) -> Option<String> {
    let named = |rel: &str| {
        here.is_none_or(|h| !h.join(rel).is_file())
            .then(|| format!("{MIDLETS}/{rel}"))
    };
    let mut args = defs.scenarios[job.scenario]
        .phases
        .iter()
        .flat_map(|ph| phase_args(defs, job, ph));
    args.find_map(|a| {
        if let Some(rel) = a.strip_prefix(MIDLETS) {
            named(rel.trim_start_matches('/'))
        } else if a == INTERNET {
            SITES
                .iter()
                .flat_map(|(n, _)| ["jad", "jar"].map(|e| format!("{n}/{n}.{e}")))
                .find_map(|rel| named(&rel))
        } else {
            None
        }
    })
}

/// A copy of the canned internet `src` in `dst`, with each app of `suites` (its descriptor, the archive beside it) on
/// its site.
///
/// # Errors
/// When a file of either does not read or write.
pub fn internet_with(src: &Path, dst: &Path, suites: &[(PathBuf, &str)]) -> io::Result<()> {
    copy(src, dst)?;
    for (jad, site) in suites {
        let site = dst.join(site);
        for f in [jad.clone(), jad.with_extension("jar")] {
            std::fs::copy(&f, site.join(f.file_name().unwrap_or_default()))?;
        }
    }
    Ok(())
}

/// Copies the folder `src` to `dst`, over what is there.
fn copy(src: &Path, dst: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::defs::{self, Status};

    /// Two scenarios, one offering an app itself, one from the canned internet, and one that needs none.
    const SCENARIOS: &str = r#"
[regions]
softkeys = "0,112,128,16"

[scenario.offered]
title = "offered"
args = ["--ota-offer", "{midlets}/hello/hello.jad"]
steps = 1
script = "end"

[scenario.fetched]
title = "fetched"
args = ["--internet-from", "{internet}"]
steps = 1
script = "end"

[scenario.neither]
title = "neither"
steps = 1
script = "end"
"#;

    /// Writes `text` to `path`, its folder made.
    fn put(path: &Path, text: &str) {
        ngfxe_host::files::write_atomic(path, &path.with_extension("tmp"), text.as_bytes()).unwrap();
    }

    /// What is missing is named, with and without the folder; once all is there nothing is, and the copy of the canned
    /// internet holds its own pages and the apps on their sites.
    #[test]
    fn a_job_names_the_app_it_misses() {
        let builds = "[b1]\ntitle = \"one\"\nmenus = \"u\"\n";
        let d = defs::load_scenarios(SCENARIOS, defs::load_builds(builds).unwrap()).unwrap();
        let job = |name: &str| Job {
            scenario: d.scenarios.iter().position(|s| s.name == name).unwrap(),
            build: String::from("b1"),
            status: Status::Passing,
            why: String::new(),
            work: PathBuf::from("W"),
            record: true,
            golden: BTreeMap::new(),
            boot: false,
            end_state: false,
        };
        let root = std::env::temp_dir().join(format!("ngfxe-midlets-{}", std::process::id()));
        let here = root.join("midlets");
        let need = |name: &str, here: Option<&Path>| absent(&d, &job(name), here);
        assert_eq!(need("offered", None).as_deref(), Some("{midlets}/hello/hello.jad"));
        assert_eq!(need("fetched", None).as_deref(), Some("{midlets}/hello/hello.jad"));
        assert_eq!(need("neither", None), None);
        for (n, _) in SITES {
            put(&descriptor(&here, n), n);
        }
        assert_eq!(need("offered", Some(&here)), None);
        assert_eq!(
            need("fetched", Some(&here)).as_deref(),
            Some("{midlets}/hello/hello.jar")
        );
        for (n, _) in SITES {
            put(&descriptor(&here, n).with_extension("jar"), n);
        }
        assert_eq!(need("fetched", Some(&here)), None);

        let src = root.join("src");
        for (_, site) in SITES {
            put(&src.join(site).join("index.wml"), site);
        }
        let dst = root.join("dst");
        internet_with(&src, &dst, &SITES.map(|(n, site)| (descriptor(&here, n), site))).unwrap();
        for (n, site) in SITES {
            for (f, want) in [
                ("index.wml", site),
                (&*format!("{n}.jad"), n),
                (&*format!("{n}.jar"), n),
            ] {
                assert_eq!(std::fs::read_to_string(dst.join(site).join(f)).unwrap(), want);
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The folder given, or the one beside the program's profile folder; none where there is no such folder.
    #[test]
    fn the_folder_is_beside_the_programs() {
        let root = std::env::temp_dir().join(format!("ngfxe-midlets-at-{}", std::process::id()));
        let exe = root.join("gate").join("ngfxe");
        assert_eq!(folder(None, &exe), None);
        std::fs::create_dir_all(root.join("midlets")).unwrap();
        assert_eq!(folder(None, &exe), Some(root.join("midlets")));
        assert_eq!(folder(Some(&root.join("no")), &exe), None);
        assert_eq!(folder(Some(&root), &exe), Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
