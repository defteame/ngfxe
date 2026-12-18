// SPDX-License-Identifier: MPL-2.0

//! The trials' build table: every registered build with its status, capability filters, measured facts, knobs and held
//! states.
//!
//! **The table** is every build the catalogue registers (`ngfxe_catalogue::CATALOGUE`), with its status, as the trials
//! see it — and the **capability filters** a trial says its needs with. A trial names no build: it says what it needs
//! (an LLE-capable DSP program, the 6220's menus, a camera, GPRS, a pin another trial measured) and runs on every build
//! that has it — of the builds the trials run on, the verified ones and the ones being brought up
//! ([`Builds::trialled`]).
//!
//! ```
//! // every build the trials run on whose DSP program runs on the emulated Lead3
//! let ids = ngfxe_trial_builds::builds().trialled().lle().ids();
//! assert!(ids.contains(&"rm37-0440"));
//! // the builds with the 6220's menus, as `NGFXE_BUILDS` narrows them
//! for b in ngfxe_trial_builds::builds().trialled().menus("rh20").selected() {
//!     assert_eq!(b.product.designator, "RH-20");
//! }
//! ```
//!
//! **What was measured on a build** — the addresses, counts and step pins a trial holds it to — is its row in its
//! family's file ([`upp`]: `src/upp.rs`; a family's file comes with the first pin measured on it), each fact beside its
//! build with where it was measured. A trial that needs such a pin takes the builds that have it ([`Builds::having`]):
//! a build nobody measured it on is not in its list, and the pinned table (`tests/tests/build_table.rs`) shows which.
//!
//! **Adding a build**: its `Build` in its product's file (the catalogue) — identity, pins, status; once the trials
//! run on it, its table in `tests/scenarios/builds.toml` (its `menus`: which menu set the scenarios walk on it), its
//! row in its family's file here, its goldens. No trial is edited.
//!
//! **`builds.toml` is the scenarios' half alone**: `menus` and `signatures`. A build's recipe is the catalogue's
//! `BuildPins`, typed, and the files it names are found where the library index keeps them (`ngfxe library index`,
//! beside the data roots; the trials' `ngfxe_tests::library`). The file is frozen: it gains no field
//! ([`FROZEN_FIELDS`], held by a test here); a new per-build fact is the catalogue's, or a row of the family's file.
//!
//! **Beside the table**, what the trials share with the tools that run builds as the trials do — the A/B (`ngfxe-parity`),
//! the bench (`ngfxe-bench`) and the radare2 comparator (`ngfxe-c55x-radare`), which take this crate and not the trials'
//! package: the DSP a build was recorded on ([`recorded_dsp`]), the knobs a trial or an instrument reads from the
//! environment ([`knob`]) and the bench's held states ([`held`]). The trials' package (`ngfxe-tests`) re-exports them
//! where its trials name them (`ngfxe_tests::builds`, `ngfxe_tests::knob`, `ngfxe_tests::held`).

pub mod held;
pub mod knob;
pub mod upp;

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::LazyLock;

use ngfxe_catalogue::{CATALOGUE, dsp};
use ngfxe_desc::{Board, Build, BuildStatus, DspImpl, PartRef, Product, RadioSystem};

/// `tests/scenarios/builds.toml`: which menu set the scenarios walk on each build (its `menus`).
const BUILDS_TOML: &str = include_str!("../../../../tests/scenarios/builds.toml");

/// The fields a build of `builds.toml` may have: the file is frozen at them (the module's words).
pub const FROZEN_FIELDS: [&str; 2] = ["menus", "signatures"];

/// A table of `builds.toml`: its build and its fields as written, in its order.
type Table = (&'static str, Vec<(&'static str, &'static str)>);

/// Each build of `builds.toml` (a flat `[build]` + `key = "value"` file) with its fields as written, in its order: the
/// file read once, by the reader here (the scenarios' runner reads it with `toml`; a test holds the two equal).
fn builds_toml() -> &'static [Table] {
    static TABLES: LazyLock<Vec<Table>> = LazyLock::new(|| tables_of(BUILDS_TOML));
    &TABLES
}

/// Each table of a `builds.toml` text with its fields as written, in its order.
fn tables_of(text: &'static str) -> Vec<Table> {
    let mut out: Vec<Table> = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('#') {
            continue;
        }
        if let Some(name) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            out.push((name.trim(), Vec::new()));
        } else if let Some((k, v)) = l.split_once('=')
            && let Some(last) = out.last_mut()
        {
            last.1.push((k.trim(), v.trim().trim_matches('"')));
        }
    }
    out
}

/// The menu set of each build of `builds.toml` (its `menus`), in its order.
fn menu_sets() -> impl Iterator<Item = (&'static str, &'static str)> {
    builds_toml()
        .iter()
        .map(|(b, fields)| (*b, fields.iter().find(|(k, _)| *k == "menus").map_or("", |(_, v)| *v)))
}

/// A registered build as the trials see it.
#[derive(Clone, Copy, Debug)]
pub struct TestBuild {
    /// Its id (`"rh20-0408"`): the die cache's directory, the goldens' key.
    pub id: &'static str,
    /// Its family, as the build feature spells it (`"upp"`).
    pub family: &'static str,
    /// Its product.
    pub product: &'static Product,
    /// The catalogue's descriptor: its identity, its pins, its status.
    pub build: &'static Build,
    /// Its **menu set**: which menus a scripted user walks on it (`tests/scenarios/builds.toml`'s `menus`: `"rh20"`,
    /// `"rm37"`); empty when the scenarios do not name the build. Not its UI platform: the two sets here are two
    /// products of one platform's edition.
    pub menus: &'static str,
}

impl TestBuild {
    /// The board its reference die is laid on, else the first its product's pairing lists.
    #[must_use]
    pub fn board(&self) -> Option<&'static Board> {
        self.build
            .pins
            .map(|p| p.board)
            .or_else(|| self.product.pairings.iter().find_map(|f| f.boards.first().copied()))
    }

    /// Whether the catalogue offers `what` for a DSP slot of its board from its image alone
    /// (`ngfxe_catalogue::dsp::offered`, no medium supplied beside it): the DSP's own code where a core crate runs the
    /// slot's kind, `Null` where the build declares it. A stand-in
    /// (`DspImpl::Hle`) is the node's to answer for, through the assembly, and is never offered here: a trial
    /// that needs one takes the builds whose row has its pins ([`Builds::having`]).
    #[must_use]
    pub fn offers(&self, what: DspImpl) -> bool {
        let Some(board) = self.board() else { return false };
        let pairing = self
            .product
            .pairings
            .iter()
            .find(|f| f.boards.iter().any(|x| x.id == board.id));
        let caps = CATALOGUE.capabilities();
        dsp::slots(board)
            .iter()
            .any(|s| dsp::offered(caps, s, Some(self.build), pairing, &dsp::no_hle, &[]).contains(&what))
    }

    /// Whether its goldens were recorded on the DSP's own code: every DSP slot of its board's record is `DspImpl::Lle`
    /// (`ngfxe_catalogue::dsp::recorded_of`), as on a program the stand-in has not admitted. A trial whose options are
    /// explicit asks here.
    #[must_use]
    pub fn recorded_on_own_code(&self) -> bool {
        let Some(board) = self.board() else { return false };
        let pairing = self.product.pairing_of(self.build);
        let slots = dsp::slots(board);
        !slots.is_empty()
            && slots
                .iter()
                .all(|s| dsp::recorded_of(s, Some(self.build), pairing) == DspImpl::Lle)
    }

    /// Whether its board's DSP die keeps the fast return for the Lead3's vector bits `10` (the die's
    /// `dsp_fast_return`, which the node's bus answers to the core): what the bare harness's bus and the reference are
    /// told for its DSP code.
    #[must_use]
    pub fn dsp_fast_return(&self) -> bool {
        self.board().is_some_and(|b| {
            b.nodes.iter().any(|n| {
                n.silicon
                    .upp()
                    .and_then(|u| u.dsp_fast_return.as_ref())
                    .and_then(ngfxe_desc::Fact::value)
                    == Some(true)
            })
        })
    }

    /// Its die: the newest revision's in `ngfxe factory`'s cache (`ngfxe_testkit::corpus::die`, the kit's resolver).
    #[must_use]
    pub fn die(&self) -> Option<PathBuf> {
        ngfxe_testkit::corpus::die(self.id)
    }

    /// Whether its DSP programs are the first DSP generation's — every one it records lays the MDI out in the first
    /// layout (`ngfxe_mdi::Layout::RINGS_250_250`), the six's and the 7250i's; the later generation's, the 3220's, a
    /// d2m ring of 500 and a section copied into the top bank. Two kinds of trial take these builds alone: those that
    /// run the stand-in, alone (`--dsp hle`) or beside the Lead3 (`shadow`) — it knows the first layout only, and the
    /// node refuses it under another —, and those that hold a fact read on the first generation's code (its census,
    /// its main loop's timing). A build that records no DSP program is none of the later generation's.
    #[must_use]
    pub fn first_dsp_generation(&self) -> bool {
        use ngfxe_mdi::Layout;
        self.build.dsp_programs.iter().all(|p| {
            p.mailbox.value().is_none_or(|m| {
                Layout::of(m.m2d_slots, m.d2m_slots, m.cursors, m.frame_counter, m.window) == Ok(Layout::RINGS_250_250)
            })
        })
    }

    /// Whether it is verified: its goldens bind (`CONTRIBUTING.md#golden-moves`).
    #[must_use]
    pub fn verified(&self) -> bool {
        matches!(self.build.status, BuildStatus::Verified { .. })
    }

    /// The UPP family's row of it, when it is a `upp` build somebody measured ([`upp::row`]).
    #[must_use]
    pub fn upp(&self) -> Option<&'static upp::Facts> {
        upp::row(self.id)
    }

    /// Whether its board carries an IrDA transceiver: a run's `--ir-tcp` is refused on one without.
    #[must_use]
    pub fn infrared(&self) -> bool {
        self.fits(|p| matches!(p, PartRef::Ir(_)))
    }

    /// Whether a part of `kind` is fitted on its board.
    fn fits(&self, kind: impl Fn(&PartRef) -> bool) -> bool {
        self.board().is_some_and(|b| {
            b.nodes
                .iter()
                .any(|n| n.parts.iter().any(|p| p.fit.parts().iter().any(&kind)))
        })
    }
}

/// A selection of the table: the builds a trial runs on, in the catalogue's order.
#[derive(Clone, Debug)]
pub struct Builds(Vec<TestBuild>);

/// Every registered build with its status, in the catalogue's order: the families in feature order, each family's
/// products by module name, each product's builds in its own order.
#[must_use]
pub fn builds() -> Builds {
    let mut out = Vec::new();
    for family in CATALOGUE.families {
        for product in family.products {
            for build in product.builds {
                out.push(TestBuild {
                    id: build.id,
                    family: family.name,
                    product,
                    build,
                    menus: menu_sets().find(|(b, _)| *b == build.id).map_or("", |(_, set)| set),
                });
            }
        }
    }
    Builds(out)
}

impl Builds {
    fn keep(mut self, f: impl Fn(&TestBuild) -> bool) -> Self {
        self.0.retain(f);
        self
    }

    /// The builds of a family (`"upp"`).
    #[must_use]
    pub fn family(self, name: &str) -> Self {
        self.keep(|b| b.family == name)
    }

    /// The builds of a menu set: whose menus a scripted user walks as `set`'s (`"rh20"`: the 6220's; `"rm37"`: the
    /// 6610i's).
    #[must_use]
    pub fn menus(self, set: &str) -> Self {
        self.keep(|b| b.menus == set)
    }

    /// The verified builds: the ones whose goldens bind.
    #[must_use]
    pub fn verified(self) -> Self {
        self.keep(TestBuild::verified)
    }

    /// The builds the trials run on: the verified ones and the ones being brought up. An unverified build — resolvable
    /// and laid by the factory from a person's own package, never verified — has no reference die and no goldens, so no
    /// trial runs on it.
    #[must_use]
    pub fn trialled(self) -> Self {
        self.keep(|b| b.build.status != BuildStatus::Unverified)
    }

    /// The builds whose DSP program runs on the emulated core (LLE mode): the catalogue offers the DSP's own code
    /// (`DspImpl::Lle`) for a DSP slot of their board — a core crate of this build of ngfxe runs the slot's kind
    /// (`ngfxe_catalogue::dsp::offered`).
    #[must_use]
    pub fn lle(self) -> Self {
        self.keep(|b| b.offers(DspImpl::Lle))
    }

    /// The builds whose DSP programs are the first DSP generation's ([`TestBuild::first_dsp_generation`]).
    #[must_use]
    pub fn first_dsp_generation(self) -> Self {
        self.keep(TestBuild::first_dsp_generation)
    }

    /// The builds whose board carries a camera module.
    #[must_use]
    pub fn camera(self) -> Self {
        self.keep(|b| b.fits(|p| matches!(p, PartRef::CameraModule(_))))
    }

    /// The builds whose board carries an FM receiver.
    #[must_use]
    pub fn fm(self) -> Self {
        self.keep(|b| b.fits(|p| matches!(p, PartRef::Fm(_))))
    }

    /// The builds whose product has a file system, which a computer lists and reads (`Abilities::files`): the trials on
    /// a phone's files. One that isn't known counts as having it.
    #[must_use]
    pub fn files(self) -> Self {
        self.keep(|b| b.product.abilities.files.value().unwrap_or(true))
    }

    /// The builds whose product speaks `system` (GPRS, EGPRS …).
    #[must_use]
    pub fn radio(self, system: RadioSystem) -> Self {
        self.keep(|b| b.product.radio.value().is_some_and(|r| r.contains(&system)))
    }

    /// The first build of each value of `key`, in the table's order: one build a kind, where a trial samples (the
    /// first of each DSP program: `.first_per(|b| b.upp().map(|f| f.program))`).
    fn first_per<K: PartialEq>(mut self, key: impl Fn(&TestBuild) -> K) -> Self {
        let mut seen: Vec<K> = Vec::new();
        self.0.retain(|b| {
            let k = key(b);
            let new = !seen.contains(&k);
            if new {
                seen.push(k);
            }
            new
        });
        self
    }

    /// The first build of each DSP program of the `upp` family, in the table's order: one build a program family,
    /// where a trial samples ([`upp::Facts::program`]); a build whose program is of no family a trial models is none
    /// of them.
    #[must_use]
    pub fn first_per_program(self) -> Self {
        self.keep(|b| b.upp().is_none_or(|f| f.program.is_some()))
            .first_per(|b| b.upp().map(|f| f.program))
    }

    /// The builds `var` names (a comma-separated list of ids, read by [`knob::list`]), or all of them when it is
    /// unset or empty.
    #[must_use]
    pub fn named_by(self, var: &str) -> Self {
        match knob::list(var) {
            Some(ids) => self.keep(|b| ids.iter().any(|x| x == b.id)),
            None => self,
        }
    }

    /// The builds to run: narrowed by `NGFXE_BUILDS` (comma-separated ids) when it is set.
    #[must_use]
    pub fn selected(self) -> Self {
        self.named_by("NGFXE_BUILDS")
    }

    /// The `upp` builds whose row satisfies `f`: a capability only the family's measured facts say (the DSP
    /// program's family, say).
    #[must_use]
    pub fn upp_where(self, f: impl Fn(&'static upp::Facts) -> bool) -> Self {
        self.keep(|b| b.upp().is_some_and(&f))
    }

    /// Each `upp` build with its row of measured facts ([`upp::FACTS`]); a build without a row is left out.
    #[must_use]
    pub fn upp(self) -> Vec<With<upp::Facts>> {
        self.having(Some)
    }

    /// Each `upp` build that has the pin `get` picks from its row, with it: the builds a trial that needs the pin
    /// runs on.
    #[must_use]
    pub fn having<T: 'static>(self, get: impl Fn(&'static upp::Facts) -> Option<&'static T>) -> Vec<With<T>> {
        self.0
            .into_iter()
            .filter_map(|b| {
                b.upp().and_then(&get).map(|pins| With {
                    name: b.id,
                    build: b,
                    pins,
                })
            })
            .collect()
    }

    /// Their ids, in order.
    #[must_use]
    pub fn ids(&self) -> Vec<&'static str> {
        self.0.iter().map(|b| b.id).collect()
    }

    /// Whether `id` is among them.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.0.iter().any(|b| b.id == id)
    }

    /// The build `id`, when it is among them.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<TestBuild> {
        self.0.iter().copied().find(|b| b.id == id)
    }

    /// The builds, in order.
    pub fn iter(&self) -> std::slice::Iter<'_, TestBuild> {
        self.0.iter()
    }

    /// How many.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl IntoIterator for Builds {
    type Item = TestBuild;
    type IntoIter = std::vec::IntoIter<TestBuild>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Builds {
    type Item = &'a TestBuild;
    type IntoIter = std::slice::Iter<'a, TestBuild>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// A build with a pin of its family's row ([`Builds::having`]): it reads as the pin (`b.fork`), and `name` is the
/// build's id.
#[derive(Debug)]
pub struct With<T: 'static> {
    /// The build's id (`"rh20-0408"`).
    pub name: &'static str,
    /// The build.
    pub build: TestBuild,
    /// The pin.
    pub pins: &'static T,
}

impl<T> Clone for With<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for With<T> {}

impl<T> Deref for With<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.pins
    }
}

/// `--dsp` and what the registered build the die id `die` names was recorded on, where a run told nothing would run
/// another (`ngfxe_catalogue::dsp::recorded_request_of`: `--dsp hle` on the six first builds, whose default is
/// their own DSP code); empty where the build's default is its record. A trial or a tool that runs a build as its
/// goldens were recorded — through `ngfxe run`, or the options it reads — adds it to the command line.
#[must_use]
pub fn recorded_dsp(die: &str) -> Vec<String> {
    dsp::recorded_request_of(die).map_or_else(Vec::new, |d| vec![String::from("--dsp"), d])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scenarios_name_the_registered_builds() {
        // builds.toml's tables are the catalogue's builds the trials run on, in its order: a build added to one and
        // not the other is reported here
        let toml: Vec<&str> = menu_sets().map(|(b, _)| b).collect();
        assert_eq!(
            toml,
            builds().trialled().ids(),
            "tests/scenarios/builds.toml against the catalogue"
        );
        for b in builds().trialled() {
            assert!(!b.menus.is_empty(), "{}: builds.toml names no menus", b.id);
        }
    }

    #[test]
    fn the_scenarios_build_file_gains_no_field() {
        // builds.toml is frozen: a per-build fact new to it is the catalogue's (`BuildPins`) or a row of the
        // family's file, never one more text field with a parser per reader
        for (build, fields) in builds_toml() {
            for (k, _) in fields {
                assert!(
                    FROZEN_FIELDS.contains(k),
                    "{build}: `{k}` is a field new to tests/scenarios/builds.toml, which is frozen"
                );
            }
        }
    }

    #[test]
    fn the_scenarios_runner_reads_the_build_file_as_the_table_does() {
        // two readers of one file, the runner's (`toml`) and the table's: each build in the file's order with its
        // fields, the same in both -- a value one of them reads otherwise (an inline comment, a quote) is reported here
        let runner = ngfxe_scenarios::defs::load_builds(BUILDS_TOML).expect("the runner reads builds.toml");
        let theirs: Vec<(&str, Vec<(&str, &str)>)> = runner
            .iter()
            .map(|b| {
                let fields = b.fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                (b.name.as_str(), fields)
            })
            .collect();
        let ours: Vec<(&str, Vec<(&str, &str)>)> = builds_toml()
            .iter()
            .map(|(b, fields)| {
                let mut fields = fields.clone();
                fields.sort_unstable();
                (*b, fields)
            })
            .collect();
        assert_eq!(
            ours, theirs,
            "tests/scenarios/builds.toml as the table and the runner read it"
        );
        for (b, (_, menus)) in runner.iter().zip(menu_sets()) {
            assert_eq!(b.menus, menus, "{}: its menu set", b.name);
        }
    }

    #[test]
    fn the_rows_dsp_region_ends_where_the_catalogues_dsp_program_does() {
        // the DSP image's record (`dsp_image`) and the catalogue's `Build.dsp_programs` both say where a build's DSP
        // program ends in the MCU's flash: the row's end is the program's first byte plus its length, from the flash
        // window's base (0x0100_0000)
        for g in builds().family("upp").trialled().having(|f| f.dsp_image.as_ref()) {
            let programs = g.build.build.dsp_programs;
            assert_eq!(programs.len(), 1, "{}: one DSP program", g.name);
            let place = programs[0].place.value().expect("its place");
            let bytes = place.bytes.expect("its length");
            assert_eq!(
                0x0100_0000 + place.flash + bytes,
                g.region_end,
                "{}: the row's DSP region end against the catalogue's DSP program",
                g.name
            );
        }
    }

    /// A build added is a table of `builds.toml` with the fields every build has (its recipe is the catalogue's
    /// `BuildPins`): its menu set reads back, and the tables are then the catalogue's builds the trials run on, the
    /// added one among them.
    #[test]
    fn a_build_added_is_a_table_and_no_field() {
        let text: &'static str = Box::leak(
            format!(
                "{BUILDS_TOML}
[xx4jx-v0541]
menus = \"rm37\"
signatures = \"dct4\"
"
            )
            .into_boxed_str(),
        );
        let tables = tables_of(text);
        let (name, fields) = tables.last().expect("the added table");
        assert_eq!(*name, "xx4jx-v0541");
        assert_eq!(
            fields.iter().find(|(k, _)| *k == "menus").map(|(_, v)| *v),
            Some("rm37")
        );
        let mut want = builds().trialled().ids();
        want.push("xx4jx-v0541");
        assert_eq!(tables.iter().map(|(b, _)| *b).collect::<Vec<_>>(), want);
    }

    /// A build added has its row before anything is measured on it — its die's two ids, no program family a trial
    /// models, no kernels, no record —, and the trials that need a pin pass it over: those that branch on family A or B
    /// read the row's family ([`upp::family_of`]), never the product, and those that call the kernels or read the
    /// record select the rows that have them.
    #[test]
    fn a_row_with_nothing_measured_is_a_row() {
        static ADDED: upp::Facts = upp::Facts::unmeasured("xx4jx-v0541", 0x1120, 0x18FC);
        assert!(ADDED.program.is_none() && ADDED.kernels.is_none() && ADDED.dsp_image.is_none());
        assert_eq!(upp::family_of(ADDED.id), None, "no row of the family's: no family");
        assert_eq!(upp::family_of("rh20-0408"), Some(upp::ProgramFamily::A));
        assert_eq!(upp::family_of("rm37-0310"), Some(upp::ProgramFamily::B));
        // every reference build's row keeps its pins; a row added has what was read on it
        let reference: Vec<&str> = CATALOGUE.reference().builds().map(|(_, b)| b.id).collect();
        for f in upp::FACTS.iter().filter(|f| reference.contains(&f.id)) {
            assert!(
                f.program.is_some() && f.kernels.is_some() && f.dsp_image.is_some(),
                "{}",
                f.id
            );
        }
    }

    #[test]
    fn every_upp_build_has_its_row_and_every_row_its_build() {
        let trialled = builds().family("upp").trialled().ids();
        let rows: Vec<&str> = upp::FACTS.iter().map(|f| f.id).collect();
        assert_eq!(
            rows, trialled,
            "ngfxe-trial-builds' src/upp.rs against the catalogue's upp builds the trials run on"
        );
    }
}
