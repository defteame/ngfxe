// SPDX-License-Identifier: MPL-2.0

//! Each family's capabilities against its node crate's tables. The catalogue judges every board against what the
//! enabled families declare (`Capabilities`); this test holds each declaration to the node crate's tables and this
//! build's dispatch, so a die, model or kind added on one side only fails here, not in a run.

#![cfg(feature = "upp")] // the family held to its node crate here

use std::collections::BTreeSet;

use ngfxe_catalogue::{CATALOGUE, Catalogue};
use ngfxe_desc::{Capabilities, Family, SocKind};
use ngfxe_node_upp::capabilities as upp;

/// The enabled family `name`.
fn family(name: &str) -> &'static Family {
    CATALOGUE
        .families
        .iter()
        .copied()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("the {name} family is enabled"))
}

/// A list as a set: order does not matter.
fn set<T: Ord + Copy>(v: impl IntoIterator<Item = T>) -> BTreeSet<T> {
    v.into_iter().collect()
}

/// The `upp` family's row is `ngfxe-node-upp`'s tables, kind by kind.
#[test]
fn the_upp_family_s_row_is_its_node_crate_s_tables() {
    let c: &Capabilities = &family("upp").capabilities;
    assert_eq!(c.socs, [upp::LINE], "the lines");
    assert_eq!(
        set(c.silicon.iter().copied()),
        set(upp::REVISIONS.iter().copied()),
        "the dies with a revision row"
    );
    assert_eq!(c.cores, upp::CORES, "the cores");
    assert_eq!(c.megacells, upp::MEGACELLS, "the megacells");
    assert_eq!(c.dsps, upp::DSPS, "the DSP cores");
    assert_eq!(c.stand_ins, upp::STAND_INS, "the stand-ins");
    assert_eq!(c.companions, upp::COMPANIONS, "the companion lineages");
    assert_eq!(
        c.battery_charge,
        upp::BATTERY_CHARGE,
        "the lines whose battery starts at a given charge"
    );
    assert_eq!(
        set(c.models.iter().map(|k| k.0)),
        set(upp::model_keys()),
        "the part models the builder answers"
    );
    assert_eq!(c.models.len(), upp::model_keys().len(), "each model key once");
    assert_eq!(set(c.bands.iter().copied()), set(upp::bands()), "the bands");
    assert_eq!(c.max_nodes, 1, "the machine builds one node");
}

/// The `tiku` family's row is `ngfxe-node-tiku`'s tables, kind by kind.
#[cfg(feature = "tiku")]
#[test]
fn the_tiku_family_s_row_is_its_node_crate_s_tables() {
    use ngfxe_node_tiku::capabilities as tiku;
    let c: &Capabilities = &family("tiku").capabilities;
    assert_eq!(c.socs, [tiku::LINE], "the lines");
    assert_eq!(
        set(c.silicon.iter().copied()),
        set(tiku::REVISIONS.iter().copied()),
        "the dies with a revision row"
    );
    assert_eq!(c.cores, tiku::CORES, "the cores");
    assert_eq!(c.megacells, tiku::MEGACELLS, "the megacells");
    assert_eq!(c.dsps, tiku::DSPS, "no DSP core: both are held");
    assert!(c.stand_ins.is_empty(), "no stand-in answers a TIKU DSP");
    assert_eq!(c.companions, tiku::COMPANIONS, "the companion lineages");
    assert_eq!(
        c.battery_charge,
        tiku::BATTERY_CHARGE,
        "the lines whose battery starts at a given charge"
    );
    assert_eq!(
        set(c.models.iter().map(|k| k.0)),
        set(tiku::model_keys()),
        "the part models the family's boards name"
    );
    assert_eq!(c.models.len(), tiku::model_keys().count(), "each model key once");
    assert_eq!(c.max_nodes, 1, "the machine builds one node");
}

/// The `wd2` family's row is `ngfxe-node-wd2`'s tables, kind by kind: what the machine is built around.
#[cfg(feature = "wd2")]
#[test]
fn the_wd2_family_s_row_is_its_node_crate_s_tables() {
    use ngfxe_node_wd2::capabilities as wd2;
    let c: &Capabilities = &family("wd2").capabilities;
    assert_eq!(c.socs, [wd2::LINE], "the lines");
    assert_eq!(
        set(c.silicon.iter().copied()),
        set(wd2::REVISIONS.iter().copied()),
        "the dies with a revision row"
    );
    assert_eq!(c.cores, wd2::CORES, "the cores");
    assert_eq!(c.megacells, wd2::MEGACELLS, "the megacells");
    assert_eq!(c.dsps, wd2::DSPS, "no DSP core: the DSP runs its own code");
    assert!(c.stand_ins.is_empty(), "no stand-in answers a WD2 DSP");
    assert_eq!(c.companions, wd2::COMPANIONS, "the companion lineages");
    assert_eq!(
        c.battery_charge,
        wd2::BATTERY_CHARGE,
        "the lines whose battery starts at a given charge"
    );
    assert_eq!(
        set(c.models.iter().map(|k| k.0)),
        set(wd2::model_keys()),
        "the part models the family's boards name"
    );
    assert_eq!(c.models.len(), wd2::model_keys().count(), "each model key once");
    assert_eq!(c.max_nodes, 1, "the machine builds one node");
}

/// The `upp-omap1` family's row is `ngfxe-node-omap1`'s tables beside what `ngfxe-node-upp`'s have of its modem, in a
/// machine of two nodes: the modem is a UPP node like any other.
#[cfg(feature = "upp-omap1")]
#[test]
fn the_upp_omap1_family_s_row_is_its_two_node_crates_tables() {
    use ngfxe_node_omap1::capabilities as omap1;
    let c: &Capabilities = &family("upp-omap1").capabilities;
    assert_eq!(c.socs, [upp::LINE, omap1::LINE], "the lines");
    for s in c.silicon {
        let known = upp::REVISIONS.contains(s) || omap1::REVISIONS.contains(s);
        assert!(known, "{s}: a die with a revision row");
    }
    for s in omap1::REVISIONS {
        assert!(c.silicon.contains(s), "{s}: the family's own line, whole");
    }
    assert_eq!(c.cores, [upp::CORES, omap1::CORES].concat(), "the cores");
    assert_eq!(
        c.megacells,
        [upp::MEGACELLS, omap1::MEGACELLS].concat(),
        "the megacells"
    );
    assert_eq!(
        c.dsps,
        upp::DSPS,
        "the DSP cores: the application engine's is not declared"
    );
    assert!(c.stand_ins.is_empty(), "no stand-in's layouts list its program");
    assert_eq!(c.companions, upp::COMPANIONS, "the companion lineages");
    assert_eq!(
        c.battery_charge,
        upp::BATTERY_CHARGE,
        "the lines whose battery starts at a given charge"
    );
    for k in c.models {
        let answered = upp::model_keys().contains(&k.0) || omap1::MODELS.contains(&k.0);
        assert!(answered, "{}: a part model a builder answers", k.0);
    }
    let bands = set(upp::bands());
    assert!(c.bands.iter().all(|b| bands.contains(b)), "the bands");
    assert_eq!(c.max_nodes, 2, "the joined machine");
}

/// This build's dispatch builds exactly the lines the enabled families declare.
#[test]
fn the_dispatch_builds_the_lines_the_enabled_families_declare() {
    let all = [
        SocKind::Upp,
        SocKind::Wd2,
        SocKind::Tiku,
        SocKind::Omap1,
        SocKind::Mad,
        SocKind::Rap,
    ];
    // every line once: a line added to `ngfxe-desc` fails to compile here until it is listed
    for soc in all {
        match soc {
            SocKind::Upp | SocKind::Wd2 | SocKind::Tiku | SocKind::Omap1 | SocKind::Mad | SocKind::Rap => {}
        }
        assert_eq!(
            ngfxe_assembly::node_crate_builds(soc),
            CATALOGUE.capabilities().soc(soc),
            "{soc:?}"
        );
    }
}

/// Every registered board names only what its family declares: dies, kinds, part and companion models, pairings' lay
/// procedures.
#[test]
fn every_registered_board_names_only_what_its_family_declares() {
    for f in CATALOGUE.families {
        let c = &f.capabilities;
        for p in f.products {
            for b in p.boards {
                // a node the pairings declare absent needs nothing of the family
                let absent = ngfxe_catalogue::dsp::absent_on(&CATALOGUE, b);
                for n in b.nodes.iter().filter(|n| !absent.contains(&n.id)) {
                    let s = n.silicon;
                    assert!(c.socs.contains(&s.soc), "{}: {:?}", b.id, s.soc);
                    assert!(c.silicon.contains(&s.id), "{}: {}", b.id, s.id);
                    for k in n.companions {
                        assert!(
                            c.companions.contains(&k.part.facts.lineage()),
                            "{}: {}",
                            b.id,
                            k.part.id
                        );
                        let key = k.part.model.value().expect("a registered companion's model is known");
                        assert!(c.models.contains(&key), "{}: {}", b.id, key.0);
                    }
                }
                let without: Vec<String> = absent.iter().map(ToString::to_string).collect();
                assert_eq!(CATALOGUE.modelled_with(b, &without), Ok(()), "{}", b.id);
            }
            for pairing in p.pairings {
                if let Some(rule) = pairing.package {
                    assert!(
                        c.procedures.contains(&rule.procedure),
                        "{}: {}",
                        p.designator,
                        rule.procedure.0
                    );
                }
            }
        }
        // each family's boards, against its own row
        let own = Catalogue {
            families: Box::leak(Box::new([*f])),
        };
        for key in own.model_keys() {
            assert!(c.models.contains(&key), "{}", key.0);
        }
    }
    for key in CATALOGUE.model_keys() {
        assert!(CATALOGUE.capabilities().model(key), "{}", key.0);
    }
}
