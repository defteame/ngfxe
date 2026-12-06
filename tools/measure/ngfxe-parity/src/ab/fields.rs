// SPDX-License-Identifier: MPL-2.0

//! A differing snapshot's first differing field (the first differing step and field named by the snapshot's schema):
//! the schema the machine that wrote the snapshot writes for it — `ngfxe snapshot schema
//! FILE -- RUN_ARGS`, the zero-step restore with the run's own command line — and the two files compared by it
//! (`ngfxe_emu_state::diff::files`). No schema file is needed: the side's own binary writes one, B's for B's file
//! (the candidate's layout), else A's for A's (a base built before the schema writer, or a B that refuses A's file).
//! Where neither can, the difference stays named by section and offset, as the tree comparison (`tree`) names it.
//!
//! The run's command line is the unit's `<run>.cmd` whose `--snapshot-out` names the snapshot (`s.snap` names its
//! points `s-<step>.snap` too); a path it names under the pass's run root is read under the tree the pass was moved
//! to. The schema command leaves out what the run wrote (its snapshots, traces, screenshots, sound, links).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::diff::{self, DiffOptions, Difference};
use ngfxe_emu_state::schema::Schema;

use crate::Error;
use crate::ab::Prog;

/// Whether `name` is a point file of the `--snapshot-out` base `base`: `base` itself or `<stem>-<digits>.snap`.
fn names(base: &str, name: &str) -> bool {
    if name == base {
        return true;
    }
    let (stem, ext) = base.rsplit_once('.').unwrap_or((base, ""));
    let Some(rest) = name.strip_prefix(stem).and_then(|r| r.strip_prefix('-')) else {
        return false;
    };
    let digits = if ext.is_empty() {
        rest
    } else {
        match rest.strip_suffix(&format!(".{ext}")) {
            Some(d) => d,
            None => return false,
        }
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The command line (less the program) of the run under `dir` that wrote `snap` (a file name), from its `.cmd`; each
/// argument under `run_root` moved to `tree`.
#[must_use]
pub fn run_args(dir: &Path, snap: &str, (run_root, tree): (&Path, &Path)) -> Option<Vec<String>> {
    let (from, to) = (run_root.display().to_string(), tree.display().to_string());
    let mut cmds: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "cmd"))
        .collect();
    cmds.sort();
    for c in cmds {
        let text = std::fs::read_to_string(&c).ok()?;
        let args: Vec<&str> = text.lines().skip(1).collect();
        let out = args
            .iter()
            .position(|a| *a == "--snapshot-out")
            .and_then(|k| args.get(k + 1));
        let Some(base) = out
            .and_then(|o| Path::new(o).file_name())
            .map(|n| n.to_string_lossy().into_owned())
        else {
            continue;
        };
        if names(&base, snap) {
            return Some(
                args.iter()
                    .map(|a| {
                        a.strip_prefix(&from)
                            .map_or_else(|| (*a).to_owned(), |r| format!("{to}{r}"))
                    })
                    .collect(),
            );
        }
    }
    None
}

/// The schema `prog` writes for `snap`, restored as `run` ran (`ngfxe snapshot schema SNAP --out TSV -- RUN`).
///
/// # Errors
///
/// The program cannot be started, refuses (its words), or writes no schema that reads.
pub fn schema_of(prog: Prog<'_>, snap: &Path, run: &[String], tsv: &Path) -> Result<Schema, Error> {
    let o = Command::new(prog.exe)
        .args(["snapshot", "schema"])
        .arg(snap)
        .arg("--out")
        .arg(tsv)
        .arg("--")
        .args(run)
        .envs(prog.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::Unavailable(format!("cannot run {}: {e}", prog.exe.display())))?;
    if !o.status.success() {
        let why = String::from_utf8_lossy(&o.stderr);
        return Err(Error::Run(format!(
            "{} writes no schema for {}: {}",
            prog.exe.display(),
            snap.display(),
            why.lines().last().unwrap_or("(no word)")
        )));
    }
    let text = std::fs::read_to_string(tsv).map_err(|e| Error::io("read", tsv, &e))?;
    Schema::parse(&text).map_err(|e| Error::Format(format!("{}: {e}", tsv.display())))
}

/// The first difference `schema` names in a section's payload of `a` against `b` (the header and a section's presence
/// or version are the tree comparison's): `section+offset: name (kind): A value, B value`.
#[must_use]
pub fn first_field(a: &[u8], b: &[u8], schema: &Schema) -> Option<String> {
    let (fa, fb) = (d4sn::File::parse(a, "A").ok()?, d4sn::File::parse(b, "B").ok()?);
    let opts = DiffOptions {
        fields: 1,
        header: false,
    };
    diff::files(&fa, &fb, Some(schema), &opts)
        .into_iter()
        .find(|d| matches!(d, Difference::Field { .. } | Difference::Bytes { row: Some(_), .. }))
        .map(|d| d.to_string())
}

/// One side's snapshot and how it was run: whose (`"A"`, `"B"`), its program, the file, the run's command line.
pub type Side<'a> = (&'static str, Prog<'a>, PathBuf, Option<Vec<String>>);

/// The first differing field of two snapshots, by the first of `sides` whose program writes a schema for its own file
/// (B's first, the candidate's layout): the field's text and whose schema named it; `None` when neither can.
#[must_use]
pub fn name_pair(sides: &[Side<'_>; 2], tsv: &Path) -> Option<(String, &'static str)> {
    let (bb, ba) = (std::fs::read(&sides[0].2).ok()?, std::fs::read(&sides[1].2).ok()?);
    let mut found = None;
    for (who, prog, file, run) in sides {
        let Some(run) = run else { continue };
        if let Ok(s) = schema_of(*prog, file, run, tsv)
            && let Some(f) = first_field(&ba, &bb, &s)
        {
            found = Some((f, *who));
            break;
        }
    }
    let _ = std::fs::remove_file(tsv);
    found
}

/// Where a unit's schemas are written, and the two sides' programs.
#[derive(Clone, Debug)]
pub struct Namer<'a> {
    /// A's program.
    pub a: Prog<'a>,
    /// B's.
    pub b: Prog<'a>,
    /// The pass's run root, where the `.cmd` files' paths point.
    pub run_root: PathBuf,
    /// A scratch directory for the schemas.
    pub dir: PathBuf,
}

impl Namer<'_> {
    /// The first differing field of the snapshot `rel` (under the unit's directory `unit`) of trees `ta` and `tb`
    /// ([`name_pair`]), each side's run found by its `.cmd` in the unit's directory.
    #[must_use]
    pub fn name(&self, unit: &Path, rel: &Path, (ta, tb): (&Path, &Path)) -> Option<(String, &'static str)> {
        let snap = rel.file_name()?.to_string_lossy().into_owned();
        std::fs::create_dir_all(&self.dir).ok()?;
        let tsv = self.dir.join(format!(
            "{}.schema.tsv",
            unit.display().to_string().replace(['/', '\\'], "_")
        ));
        let side = |who: &'static str, prog, tree: &Path| -> Side<'_> {
            let run = run_args(&tree.join(unit), &snap, (&self.run_root, tree));
            (who, prog, tree.join(unit).join(rel), run)
        };
        name_pair(&[side("B", self.b, tb), side("A", self.a, ta)], &tsv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_names_its_points() {
        assert!(names("s.snap", "s.snap"));
        assert!(names("s.snap", "s-25000000.snap"));
        assert!(!names("s.snap", "s-25M.snap"));
        assert!(!names("s.snap", "t-1.snap"));
        assert!(!names("s.snap", "s-.snap"));
        assert!(names("end", "end-7"));
        assert!(!names("end", "end-7.snap"));
    }

    #[test]
    fn the_run_behind_a_snapshot_is_its_cmd() {
        let root = std::env::temp_dir().join(format!("ngfxe-parity-fields-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (run_root, tree) = (root.join("run"), root.join("B"));
        let unit = tree.join("boot").join("b1");
        std::fs::create_dir_all(&unit).unwrap();
        let out = run_root.join("boot").join("b1").join("s.snap");
        std::fs::write(
            unit.join("boot.cmd"),
            format!(
                "ngfxe\nrun\n--flash\nC:/dies/b1.nor\n--steps\n401\n--snapshot-at\n25,50\n--snapshot-out\n{}\n",
                out.display()
            ),
        )
        .unwrap();
        std::fs::write(unit.join("dsp.cmd"), "ngfxe\nrun\n--flash\nC:/dies/b1.nor\n--dsp-log\n").unwrap();
        let got = run_args(&unit, "s-25.snap", (&run_root, &tree)).unwrap();
        assert_eq!(got[..4], ["run", "--flash", "C:/dies/b1.nor", "--steps"]);
        assert_eq!(
            got.last().unwrap(),
            &tree.join("boot").join("b1").join("s.snap").display().to_string(),
            "a path under the run root is read under the tree"
        );
        assert!(run_args(&unit, "t-25.snap", (&run_root, &tree)).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
