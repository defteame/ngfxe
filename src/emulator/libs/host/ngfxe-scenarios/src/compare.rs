// SPDX-License-Identifier: MPL-2.0

//! `ngfxe scenario compare A B`: two recordings, or goldens, checkpoint by checkpoint ([`compare`]).

use std::collections::BTreeMap;
use std::path::Path;

use ngfxe_host::console::Console;
use ngfxe_host::exit;

use crate::golden::Golden;
use crate::{complain, say, shards};

/// `compare A B`, for example of two `record --once --net off` recordings under `--dsp hle` and `--dsp lle`: a line
/// for each (scenario, build, checkpoint) that differs or is in one only, then the summary. Exit 0 when every
/// checkpoint is the same in both, 1 otherwise, 2 when a recording cannot be read.
pub(crate) fn compare(a: &Path, b: &Path, con: &mut Console) -> u8 {
    let load = |p: &Path| -> Result<Golden, String> {
        // a recording's directory, a tree of shards, or a golden file in either form
        if p.is_dir() && !p.join("proposal.json").is_file() {
            return shards::load_tree(p);
        }
        let f = if p.is_dir() {
            p.join("proposal.json")
        } else {
            p.to_path_buf()
        };
        let t = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        shards::parse(&t).map_err(|e| format!("{}: {e}", f.display()))
    };
    let (ga, gb) = match (load(a), load(b)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) => return complain(con, &e, exit::USAGE),
    };
    let c = compare_goldens(&ga, &gb);
    for l in &c.lines {
        say(con, l);
    }
    say(
        con,
        &format!(
            "ngfxe scenario compare: {} checkpoint(s): {} the same, {} differ, {} only in A, {} only in B",
            c.total, c.same, c.differ, c.only_a, c.only_b
        ),
    );
    if c.differ + c.only_a + c.only_b == 0 {
        exit::OK
    } else {
        exit::FAILURE
    }
}

/// What [`compare`] found: a line for each checkpoint that is not the same in both, and the counts.
#[derive(Debug, Default, PartialEq, Eq)]
struct Comparison {
    lines: Vec<String>,
    total: usize,
    same: usize,
    differ: usize,
    only_a: usize,
    only_b: usize,
}

/// Every (scenario, build, checkpoint) of either golden, compared.
fn compare_goldens(ga: &Golden, gb: &Golden) -> Comparison {
    let flat = |g: &Golden| -> BTreeMap<(String, String, String), Vec<String>> {
        let mut m = BTreeMap::new();
        for (s, builds) in &g.hashes {
            for (bld, cps) in builds {
                for (cp, h) in cps {
                    m.insert((s.clone(), bld.clone(), cp.clone()), h.clone());
                }
            }
        }
        m
    };
    let (fa, fb) = (flat(ga), flat(gb));
    let mut keys: Vec<&(String, String, String)> = fa.keys().chain(fb.keys()).collect();
    keys.sort_unstable();
    keys.dedup();
    let mut c = Comparison {
        total: keys.len(),
        ..Comparison::default()
    };
    for k in keys {
        let (s, bld, cp) = k;
        match (fa.get(k), fb.get(k)) {
            (Some(x), Some(y)) if x == y => c.same += 1,
            (Some(x), Some(y)) => {
                c.differ += 1;
                c.lines
                    .push(format!("differs  {s}/{bld} {cp}: A {} B {}", x.join(","), y.join(",")));
            }
            (Some(x), None) => {
                c.only_a += 1;
                c.lines.push(format!("only A   {s}/{bld} {cp}: {}", x.join(",")));
            }
            (None, Some(y)) => {
                c.only_b += 1;
                c.lines.push(format!("only B   {s}/{bld} {cp}: {}", y.join(",")));
            }
            (None, None) => {}
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(v: &[(&str, &str, &str, &str)]) -> Golden {
        let mut g = Golden::default();
        for (s, b, c, h) in v {
            g.hashes
                .entry((*s).to_owned())
                .or_default()
                .entry((*b).to_owned())
                .or_default()
                .insert((*c).to_owned(), vec![(*h).to_owned()]);
        }
        g
    }

    /// A checkpoint that differs or that one side met alone gets a line; the same ones are only counted.
    #[test]
    fn compare_names_what_differs_and_what_one_recording_met_alone() {
        let a = golden(&[("idle", "build-a", "idle", "aa"), ("menu", "build-a", "m1", "bb")]);
        let b = golden(&[("idle", "build-a", "idle", "aa"), ("menu", "build-a", "m1", "cc")]);
        let c = compare_goldens(&a, &b);
        assert_eq!((c.total, c.same, c.differ, c.only_a, c.only_b), (2, 1, 1, 0, 0));
        assert_eq!(c.lines, ["differs  menu/build-a m1: A bb B cc"]);
        let only = compare_goldens(&a, &golden(&[("idle", "build-a", "idle", "aa")]));
        assert_eq!((only.same, only.only_a, only.only_b), (1, 1, 0));
        assert_eq!(only.lines, ["only A   menu/build-a m1: bb"]);
        assert_eq!(compare_goldens(&a, &a).lines.len(), 0);
    }
}
