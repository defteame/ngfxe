// SPDX-License-Identifier: MPL-2.0

//! `gen ts`, the support table: the firmware this ngfxe runs and builds ([`ngfxe_catalogue::support::table`]) as the
//! browser's page reads it, held to `src/emulator/libs/app/ngfxe-core/src/generated/firmware.json` by this crate's own
//! tests, never by a program that links the catalogue; and beside it, for each family being brought up, its models in
//! `firmware-<family>.json`: the rows the table would list were the family offered (whatever the build's features),
//! which a page adds to the table where it offers the family; and in `lays.json` what such a family's pre-built images are
//! judged by, its lay procedures with a revision of their own ([`lays`]). `the_support_table_is_current` runs with the crate's
//! tests and writes nothing; `write_the_support_table`, ignored, writes the files. `cargo xtask gen ts [--check]` runs
//! the pair with the rest of `gen ts`. The protocol crate's test checks that each file reads as the protocol's
//! `Support`.

use ngfxe_catalogue::Catalogue;
use ngfxe_catalogue::support::{Support, table, table_of};
use ngfxe_desc::{Family, FamilyStatus, Product, SocKind};
use ngfxe_testkit::generated::Generator;

/// Where the tables are written.
const DIR: &str = "src/emulator/libs/app/ngfxe-core/src/generated";

/// Every family this repository holds, those a build leaves out by its features too: a family's file is the same
/// whichever features the test is built with.
const EVERY_FAMILY: [&Family; 4] = [
    &ngfxe_products_upp::FAMILY,
    &ngfxe_products_tiku::FAMILY,
    &ngfxe_products_wd2::FAMILY,
    &ngfxe_products_upp_omap1::FAMILY,
];

/// A table as its file's text: JSON, pretty-printed, a line feed at its end.
fn json(t: &impl serde::Serialize) -> String {
    let mut text = serde_json::to_string_pretty(t).expect("the table serialises");
    text.push('\n');
    text
}

/// The families being brought up, each with its table: its models as the table over every family lists them with
/// that family offered, and the table's forms.
fn brought_up() -> Vec<(&'static str, Support)> {
    let offered: Vec<&'static Family> = EVERY_FAMILY
        .iter()
        .map(|f| match f.status {
            FamilyStatus::Bringup => &*Box::leak(Box::new(Family {
                status: FamilyStatus::Supported,
                ..**f
            })),
            _ => *f,
        })
        .collect();
    let all = table_of(&Catalogue {
        families: Box::leak(offered.into_boxed_slice()),
    });
    EVERY_FAMILY
        .iter()
        .filter(|f| f.status == FamilyStatus::Bringup)
        .map(|f| {
            let models = all
                .models
                .iter()
                .filter(|m| f.products.iter().any(|p| p.designator == m.product))
                .cloned()
                .collect();
            (
                f.name,
                Support {
                    models,
                    forms: all.forms.clone(),
                },
            )
        })
        .collect()
}

/// The number after `before` in the source `file` of the repository, read as text: the catalogue links no factory and no
/// machine.
fn number(file: &str, before: &str) -> u32 {
    let bytes = ngfxe_testkit::files::read(&ngfxe_testkit::corpus::repo_root().join(file)).expect("a source here");
    let text = String::from_utf8(bytes).expect("a source is UTF-8");
    let mut found = text.split(before).skip(1);
    let rest = found.next().unwrap_or_else(|| panic!("{file}: no `{before}`"));
    assert!(found.next().is_none(), "{file}: `{before}` twice");
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("{file}: no number after `{before}`"))
}

/// The machine-behaviour number of `p`'s machines, as the assembly says it (`ngfxe_assembly::board_behaviour`): the
/// number of its board's silicon line, and of a phone of two lines (a modem beside an application engine) both added.
fn behaviour(p: &Product) -> u32 {
    let mut lines: Vec<SocKind> = Vec::new();
    for n in p.boards.iter().flat_map(|b| b.nodes) {
        if !lines.contains(&n.silicon.soc) {
            lines.push(n.silicon.soc);
        }
    }
    let of = |line: &SocKind| {
        number(
            &format!(
                "src/emulator/libs/nodes/ngfxe-node-{}/src/lib.rs",
                line.name().to_lowercase()
            ),
            "pub const BEHAVIOUR: u32 = ",
        )
    };
    lines.iter().map(of).sum()
}

/// The lay procedures with a revision of their own of the families being brought up, each with its family: what this
/// ngfxe makes its dies with, its revision and its machines' behaviour (`ngfxe_emu_factory::own_pairs`, which the command
/// line's tests hold this file to). A page judges a family's pre-built images by it with today's families' module loaded,
/// which does not know them.
fn lays() -> serde_json::Value {
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for f in EVERY_FAMILY.iter().filter(|f| f.status == FamilyStatus::Bringup) {
        for p in f.products {
            for (_, rule) in p.builds.iter().filter_map(|b| p.package_of(b)) {
                let id = rule.procedure.0;
                let row = serde_json::json!({
                    "family": f.name,
                    "procedure": id,
                    "factory": number(
                        "src/emulator/libs/runtime/ngfxe-emu-proto/src/factory.rs",
                        &format!("(\"{id}\", "),
                    ),
                    "machine_behaviour": behaviour(p),
                });
                if !rows.contains(&row) {
                    rows.push(row);
                }
            }
        }
    }
    rows.into()
}

/// One run of the pair: each file held to what the catalogue makes.
fn run(mut g: Generator) {
    g.keep(&format!("{DIR}/firmware.json"), &json(&table()), "the Rust types make");
    for (name, t) in brought_up() {
        g.keep(&format!("{DIR}/firmware-{name}.json"), &json(&t), "the Rust types make");
    }
    g.keep(&format!("{DIR}/lays.json"), &json(&lays()), "the sources say");
    g.finish();
}

#[test]
fn the_support_table_is_current() {
    run(Generator::check("ts"));
}

#[test]
#[ignore = "writes src/emulator/libs/app/ngfxe-core/src/generated/firmware.json, each family's in bring-up and lays.json"]
fn write_the_support_table() {
    run(Generator::write("ts"));
}

/// A family's rows are the models the table leaves out: each family in bring-up has some, none is in the table, and
/// each runs on a board.
#[test]
fn a_family_s_rows_are_the_models_the_table_leaves_out() {
    let all = brought_up();
    assert!(!all.is_empty(), "a family is being brought up");
    for (name, t) in all {
        assert!(!t.models.is_empty(), "{name}");
        for m in &t.models {
            assert!(!table().models.iter().any(|x| x.product == m.product), "{}", m.product);
            assert!(m.revisions.iter().any(|r| r.runs), "{}", m.product);
        }
    }
}
