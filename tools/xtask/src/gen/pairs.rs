// SPDX-License-Identifier: MPL-2.0

//! The generators kept by their own crates' tests: `gen ts`, `gen signatures`, `gen census`, `gen flag-map` and `gen
//! sounds` here are runners: each runs its crates' pairs of tests through cargo, never their generating code in xtask.
//!
//! **The rule**: a generator that needs a crate's code to make its text lives in that crate as a pair of tests
//! (`ngfxe_testkit::generated`): `<name>_is_current` renders every file and fails on one that differs from the tree's,
//! and `write_<name>`, registered ignored, writes them. The check half runs with the crate's tests, so the fast tier's
//! test step holds the files; `cargo xtask gen <what> [--check]` runs the pairs of `<what>` ([`ALL`]) and prints their
//! report. A generator that reads only files (the tree, the catalog's YAML, cargo's metadata) is a module of xtask
//! (`gen crates`, `gen products`, `gen emulation`, `catalog gen`).
//!
//! **A pair's report.** The tests print `ngfxe_testkit::report`'s lines under the command's name (`gen ts --check:
//! note: …`) past the harness's capture; [`run`] reads them back ([`Report::read`]) and joins the pairs' reports in
//! [`ALL`]'s order. A pair that ended without its closing line — a test that did not build, a name this table spells
//! wrongly — is a finding with the end of what cargo printed.

use std::path::Path;

use anyhow::Result;

use crate::util::{process::cargo, process::hand_corpus, process::program_report, report::Report};

/// One pair of tests: where it is and its two halves.
pub(crate) struct Pair {
    /// The package whose tests they are: the crate whose code makes the text.
    pub(crate) package: &'static str,
    /// Their test target (`tests/<target>.rs`).
    pub(crate) target: &'static str,
    /// The check half, `<name>_is_current`.
    pub(crate) current: &'static str,
    /// The write half, `write_<name>`, registered ignored.
    pub(crate) write: &'static str,
}

/// What `gen <what>` writes, as the pairs that make it, in the order their lines are reported.
pub(crate) struct Generated {
    /// The command's word (`ts`).
    pub(crate) what: &'static str,
    pub(crate) pairs: &'static [Pair],
}

/// `gen ts`: the web core's generated folder, `src/emulator/libs/app/ngfxe-core/src/generated/` (the protocol with the
/// tap rule's and the options check's cases, the pre-built images' cases, the firmware this ngfxe runs and builds, what
/// its lays with their own revision are judged by, every phone's keys, the skins' tap cases per view with each built-in
/// picture view's mirror frame, a file a product in `skin-cases/`, the `ngfxe.skin/5` outlines as the skin crate's ring
/// draws them, the import's intake cases with the marks a family's images carry at their head, the sounds' credits, the
/// site's header policy, what the operator
/// network answers, the app's opt-in counts, a skin package's manifest as its schema describes it, `skin-5.ts`); the
/// firmware studio's protocol in `src/firmware-tools/libs/facade/ngfxe-fw-studio-client/src/generated/`; a desktop
/// program's updates in
/// `src/shared/libs/host/ngfxe-host-web/src/generated/`. Each file is made by the crate whose types or schema make it.
pub(crate) const TS: Generated = Generated {
    what: "ts",
    pairs: &[
        Pair {
            package: "ngfxe-app-proto",
            target: "typescript",
            current: "the_web_protocol_is_current",
            write: "write_the_web_protocol",
        },
        Pair {
            package: "ngfxe-images",
            target: "cases",
            current: "the_image_cases_are_current",
            write: "write_the_image_cases",
        },
        Pair {
            package: "ngfxe-catalogue",
            target: "support_table",
            current: "the_support_table_is_current",
            write: "write_the_support_table",
        },
        Pair {
            package: "ngfxe-catalogue",
            target: "key_faces",
            current: "the_key_faces_are_current",
            write: "write_the_key_faces",
        },
        Pair {
            package: "ngfxe-fw-proto",
            target: "typescript",
            current: "the_studio_protocol_is_current",
            write: "write_the_studio_protocol",
        },
        Pair {
            package: "ngfxe-app-shell",
            target: "skin_cases",
            current: "the_skin_cases_are_current",
            write: "write_the_skin_cases",
        },
        Pair {
            package: "ngfxe-app-shell",
            target: "intake",
            current: "the_intake_cases_are_current",
            write: "write_the_intake_cases",
        },
        Pair {
            package: "ngfxe-sounds",
            target: "web_credits",
            current: "the_web_credits_are_current",
            write: "write_the_web_credits",
        },
        Pair {
            package: "ngfxe-site-policy",
            target: "site_policy",
            current: "the_site_policy_is_current",
            write: "write_the_site_policy",
        },
        Pair {
            package: "ngfxe-vnet",
            target: "web_services",
            current: "the_operator_services_are_current",
            write: "write_the_operator_services",
        },
        Pair {
            package: "ngfxe-gateway",
            target: "web_counts",
            current: "the_counts_contract_is_current",
            write: "write_the_counts_contract",
        },
        Pair {
            package: "ngfxe-skin",
            target: "typescript",
            current: "the_skin_types_are_current",
            write: "write_the_skin_types",
        },
        Pair {
            package: "ngfxe-skin",
            target: "ring_cases",
            current: "the_ring_cases_are_current",
            write: "write_the_ring_cases",
        },
        Pair {
            package: "ngfxe-update",
            target: "typescript",
            current: "the_update_types_are_current",
            write: "write_the_update_types",
        },
    ],
};

/// `gen signatures`: the built-in landmark sets as Rust (`ngfxe-fw-mcu`'s `src/sig/sets/*.rs`) from their recipes and
/// the corpus's donors; without the corpus the check is a loud skip.
pub(crate) const SIGNATURES: Generated = Generated {
    what: "signatures",
    pairs: &[Pair {
        package: "ngfxe-fw-mcu",
        target: "signature_sets",
        current: "the_signature_sets_are_current",
        write: "write_the_signature_sets",
    }],
};

/// `gen census`: the library census's tables, a shard a library (`ngfxe-fw-kb`'s `src/census/`), from the census's
/// records — the census crate's pair, since the roll-up is its code; without a library's records the check is a loud
/// skip.
pub(crate) const CENSUS: Generated = Generated {
    what: "census",
    pairs: &[Pair {
        package: "ngfxe-fw-census",
        target: "kb_tables",
        current: "the_census_tables_are_current",
        write: "write_the_census_tables",
    }],
};

/// `gen flag-map`: `ngfxe run`'s flag reference, `docs/reference/cli-flag-map.md`, from ngfxe-args' clap derive (each
/// flag's spelling, value and help, by its help's group).
pub(crate) const FLAG_MAP: Generated = Generated {
    what: "flag-map",
    pairs: &[Pair {
        package: "ngfxe-args",
        target: "flags",
        current: "the_flag_map_is_current",
        write: "write_the_flag_map",
    }],
};

/// `gen sounds`: the built-in sounds' set as Rust (`ngfxe-sounds`' `src/set.rs`) from their manifest
/// (`modules/ngfxe-assets/sounds/sounds.yaml`): each file's bytes and SHA-256, the decodings the machine takes, the far
/// end's frames.
pub(crate) const SOUNDS: Generated = Generated {
    what: "sounds",
    pairs: &[Pair {
        package: "ngfxe-sounds",
        target: "sound_set",
        current: "the_sound_set_is_current",
        write: "write_the_sound_set",
    }],
};

/// Every generator that is its crates' pairs.
pub(crate) const ALL: [&Generated; 5] = [&TS, &SIGNATURES, &CENSUS, &FLAG_MAP, &SOUNDS];

/// The variable `gen census --library L` hands its pair: the one library the run is of.
pub(crate) const CENSUS_LIBRARY: &str = "NGFXE_CENSUS_LIBRARY";

/// Whether a pair of [`ALL`] is the test target `target` of `package`.
pub(crate) fn names(package: &str, target: &str) -> bool {
    ALL.iter()
        .flat_map(|g| g.pairs)
        .any(|p| p.package == package && p.target == target)
}

/// `gen <what> [--check]`: the pairs of `g` run one after the other — the check halves, or with `check` false the
/// write halves — with `envs` set for them, their reports joined under the command's name.
///
/// # Errors
/// Cargo cannot be started.
pub(crate) fn run(root: &Path, g: &Generated, check: bool, envs: &[(&str, &str)]) -> Result<Report> {
    let name = if check {
        format!("gen {} --check", g.what)
    } else {
        format!("gen {}", g.what)
    };
    let mut report = Report::new(&name);
    for pair in g.pairs {
        let mut c = cargo();
        c.args([
            "test",
            "--quiet",
            "--locked",
            "-p",
            pair.package,
            "--test",
            pair.target,
            "--",
        ])
        .arg("--exact")
        .arg(if check { pair.current } else { pair.write })
        .envs(envs.iter().copied())
        .current_dir(root);
        if !check {
            c.arg("--ignored");
        }
        hand_corpus(&mut c, root);
        report.absorb(program_report(&mut c, &name)?);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::ALL;

    /// The table against the tree: each pair's package is a member whose test target's source declares both halves,
    /// the write half ignored — a name spelled wrongly here would otherwise run no test and say so only when typed.
    #[test]
    fn every_pair_is_two_tests_of_its_crate() {
        let root = crate::util::tree::repo_root();
        let workspace = crate::util::workspace::load(&root).unwrap();
        for g in ALL {
            assert!(!g.pairs.is_empty(), "gen {}", g.what);
            for p in g.pairs {
                let member = workspace
                    .members
                    .iter()
                    .find(|m| m.name == p.package)
                    .unwrap_or_else(|| panic!("gen {}: {} is no workspace package", g.what, p.package));
                let target = member
                    .targets
                    .iter()
                    .find(|t| t.name == p.target && t.kinds.iter().any(|k| k == "test"))
                    .unwrap_or_else(|| panic!("gen {}: {} has no test target `{}`", g.what, p.package, p.target));
                let src = std::fs::read_to_string(&target.src_path).unwrap();
                let at = |name: &str| {
                    src.find(&format!("\nfn {name}() {{"))
                        .unwrap_or_else(|| panic!("{}: no test `{name}`", target.src_path))
                };
                let (current, write) = (at(p.current), at(p.write));
                assert!(p.current.ends_with("_current") && p.write.starts_with("write_"));
                // the attributes right above each: the check half runs with the crate's tests, the write half by hand
                let above = |end: usize| src[..end].rsplit("\n\n").next().unwrap_or("");
                assert!(above(current).contains("#[test]") && !above(current).contains("#[ignore"));
                assert!(above(write).contains("#[test]") && above(write).contains("#[ignore = \"writes "));
            }
        }
    }
}
