// SPDX-License-Identifier: MPL-2.0

//! The columns' negative controls, `gen crates --self-test`'s second half: planted crates' dependencies
//! kind by kind, and their lines cells of one figure or two, held loosely.

use super::*;

/// A crate of a planted workspace: its normal dependencies (`name?`: optional), its tests' and its build script's.
fn planted(name: &str, deps: &[&str], dev: &[&str], build: &[&str]) -> Krate {
    let set = |v: &[&str]| -> BTreeSet<String> { v.iter().map(|d| d.trim_end_matches('?').to_owned()).collect() };
    Krate {
        name: name.to_owned(),
        dir: format!("crates/x/{name}"),
        group: String::from("x"),
        layer: String::from("low"),
        class: String::from("ns"),
        description: String::from("A planted crate"),
        deps: set(deps),
        optional: deps
            .iter()
            .filter(|d| d.ends_with('?'))
            .map(|d| d.trim_end_matches('?').to_owned())
            .collect(),
        dev: set(dev),
        build: set(build),
        lines: 0,
        beside: 0,
        modules: Vec::new(),
        all_modules: BTreeSet::new(),
        features: BTreeMap::new(),
    }
}

/// The columns' negative controls (`gen crates --self-test`'s second half): a crate's dependencies kind by kind (normal,
/// an optional one marked, then its tests' and build script's) over a planted library, app, test kit, generator and
/// tests package; and a crate whose `src/` is under a tenth of its Rust shows its tests' lines too, both held loosely.
pub(super) fn columns_self_test(r: &mut Report) {
    let ks = [
        planted("ngfxe-x-lib", &[], &["ngfxe-x-kit"], &[]),
        planted(
            "ngfxe-x-app",
            &["ngfxe-x-lib", "ngfxe-x-extra?"],
            &["ngfxe-x-kit"],
            &["ngfxe-x-gen"],
        ),
        planted("ngfxe-x-extra", &["ngfxe-x-lib"], &[], &[]),
        planted("ngfxe-x-kit", &[], &[], &[]),
        planted("ngfxe-x-gen", &[], &[], &[]),
        planted(
            "ngfxe-x-trials",
            &[],
            &["ngfxe-x-app", "ngfxe-x-lib", "ngfxe-x-kit"],
            &[],
        ),
    ];
    for (name, want) in [
        ("ngfxe-x-lib", "(dev) x-kit"),
        ("ngfxe-x-app", "x-extra (opt.), x-lib; (dev) x-kit; (build) x-gen"),
        ("ngfxe-x-extra", "x-lib"),
        ("ngfxe-x-kit", "—"),
        ("ngfxe-x-gen", "—"),
        ("ngfxe-x-trials", "(dev) x-app, x-kit, x-lib"),
    ] {
        let Some(k) = ks.iter().find(|k| k.name == name) else {
            r.fail(format!("the columns: no planted crate `{name}`"));
            continue;
        };
        let got = dependencies(&k.deps, &k.optional, &k.dev, &k.build);
        if got != want {
            r.fail(format!("the columns of `{name}`: expected `{want}`, got `{got}`"));
        }
    }
    let mut held = |what: &str, ok: bool| {
        if !ok {
            r.fail(format!("the lines: {what}"));
        }
    };
    held(
        "the second figure is shown under a tenth, and not at it",
        two_figures(68, 59_533) && two_figures(100, 901) && !two_figures(100, 900) && !two_figures(4_000, 900),
    );
    held(
        "a cell of two figures, and of one",
        lines_cell(68, 59_533) == "68 + 59.5k tests" && lines_cell(4_217, 900) == "4.2k",
    );
    held(
        "a cell read back",
        unlines("68 + 59.5k tests") == Some((68, Some(59_500))) && unlines(" 4.2k ") == Some((4_200, None)),
    );
    held(
        "a cell that is no size is not read",
        unlines("68 + many tests").is_none() && unlines("68 + 59.5k lines").is_none(),
    );
    let mut k = planted("ngfxe-x-trials", &[], &[], &[]);
    (k.lines, k.beside) = (70, 61_000);
    held(
        "both figures within their tolerance",
        lines_still((68, Some(59_500)), &k),
    );
    held(
        "a cell without the second figure, for a crate that shows one",
        !lines_still((68, None), &k),
    );
    k.beside = 90_000;
    held("the tests grown past a quarter", !lines_still((68, Some(59_500)), &k));
    (k.lines, k.beside) = (4_000, 900);
    held(
        "one figure held, and a second the crate no longer shows",
        lines_still((4_200, None), &k) && !lines_still((4_200, Some(900)), &k),
    );
    let row = "| [`ngfxe-x-trials`](../../tests/) | `dev` · dev | 68 + 59.5k tests | Trials | — | — |";
    let was = recorded(row);
    held(
        "a recorded row's lines cell",
        was.get("ngfxe-x-trials").map(|(cell, _, n)| (cell.as_str(), *n))
            == Some(("68 + 59.5k tests", (68, Some(59_500)))),
    );
}
