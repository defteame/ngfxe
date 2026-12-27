// SPDX-License-Identifier: MPL-2.0

//! The UPP node's sections, composed (`ngfxe_node_upp::sections`). Every model declares a leaf, and the node composes
//! each section's local name from where the model sits, never with an id.
//!
//! The lists below are the names a one-node board keeps; no model holds these strings.

mod support;

use std::collections::BTreeSet;

use ngfxe_emu_core::{Node, SectionDecl};
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::lle::one_fabric::DspFabricConfig;
use ngfxe_node_upp::sections::{self, agents};
use support::net::{EVERY, Quiet};
use support::{facts, node_on};

/// A registered board with a camera, the self-test wiring and a battery pack: every optional part the node models.
const BOARD: &str = "rh20-0901";

/// Options with every optional section of the node on (a modelled cell in the pack). The network's sections come from
/// the world's options, so the node is handed a network that registers all of them, in order ([`EVERY`]).
fn everything(dsp: DspSetup) -> UppOptions {
    let lle = matches!(dsp, DspSetup::Lle);
    UppOptions {
        battery_permille: Some(500),
        memory: if lle {
            MemoryMap::OneFabric(DspFabricConfig::default())
        } else {
            MemoryMap::Hle
        },
        dsp,
        ..UppOptions::default()
    }
}

/// The node's sections on `bf`, with every optional part and network section on.
fn decls(bf: &BoardFacts, dsp: DspSetup) -> Vec<SectionDecl> {
    node_on(bf, &everything(dsp), Quiet::with(EVERY), 0x0100_0100)
        .sections()
        .to_vec()
}

/// The 3220's board whose node has the functional cover's contacts.
const COVER_BOARD: &str = "rh37-6253";

/// The 3220's node's sections, HLE mode, the Fun Shell fitted or not.
fn cover_decls(fitted: bool) -> Vec<SectionDecl> {
    let o = UppOptions {
        cover: fitted.then_some("fun-shell"),
        ..everything(DspSetup::Hle)
    };
    node_on(&facts(COVER_BOARD), &o, Quiet::with(EVERY), 0x0100_0100)
        .sections()
        .to_vec()
}

/// The 6220's node's sections, HLE mode, the car kit fitted at the Pop-Port or not.
fn accessory_decls(fitted: bool) -> Vec<SectionDecl> {
    let o = UppOptions {
        accessory: fitted.then_some(ngfxe_node_upp::accline::AccessoryFit {
            id: "car-kit",
            class: 2,
            ty: 1,
            version: 1,
        }),
        ..everything(DspSetup::Hle)
    };
    node_on(&facts(BOARD), &o, Quiet::with(EVERY), 0x0100_0100)
        .sections()
        .to_vec()
}

/// The 5140's board, whose node fits the compass.
const COMPASS_BOARD: &str = "npl5-r1";

/// The 5140's node's sections, HLE mode, with its compass.
fn compass_decls() -> Vec<SectionDecl> {
    node_on(
        &facts(COMPASS_BOARD),
        &everything(DspSetup::Hle),
        Quiet::with(EVERY),
        0x0100_0100,
    )
    .sections()
    .to_vec()
}

/// The reference board's node's sections, LLE mode, with another model's RF die fitted in place of its Helgo (the RF
/// die seam: the fitted die's model names its section).
fn rf_die_decls(model: &'static str) -> Vec<SectionDecl> {
    let mut bf = facts(BOARD);
    let rf = bf.rf.as_ref().unwrap().expect("the board fits an RF die");
    bf.rf = Ok(Some(ngfxe_node_upp::board::RfFacts { model, ..rf }));
    decls(&bf, DspSetup::Lle)
}

fn names(d: &[SectionDecl]) -> Vec<&str> {
    d.iter().map(|d| d.name.as_str()).collect()
}

/// The recorded names, HLE mode, with the optional parts fitted and the network's sections where the node registers
/// them. The network's own list is checked by its tests, and the machine's by `tests/tests/section_shapes.rs`.
const OF_RECORD_HLE: &[&str] = &[
    "ctx",
    "space",
    "upp",
    "upp.ctsi",
    "upp.pll.DSPPLL",
    "upp.pll.MCUPLL",
    "upp.pll.ACCPLL",
    "upp.bootrom",
    "upp.cbus",
    "upp.uem",
    "upp.uif",
    "upp.pup",
    "upp.stwire",
    "upp.simif",
    "upp.brain",
    "upp.resetpath",
    "upp.accif",
    "upp.ebusc",
    "upp.lead3mmi",
    "upp.dspmif",
    "upp.scratch",
    "nor",
    "lcd",
    "camera",
    "battery",
    "sim.card",
    "sim.minisim",
    "tea5767",
    "three_wire",
    "mdi",
    "dsp",
    "net",
    "net.ota",
    "net.ip",
    "net.inet",
    "net.poc",
    "net.mms",
    "net.relay",
    "net.stream",
    "net.services",
    "net.broadcast",
    "net.mail",
    "net.sync",
    "net.position",
    "osmo",
    "polldet",
    "panic",
    "audio",
    "outputs",
    "power",
    "cpu",
];

/// The recorded names, LLE mode: its own sections in their places, and no HLE behind the slot.
const OF_RECORD_LLE: &[&str] = &[
    "ctx",
    "space",
    "upp",
    "upp.ctsi",
    "upp.ctsi.dsp",
    "upp.pll.DSPPLL",
    "upp.pll.MCUPLL",
    "upp.pll.ACCPLL",
    "upp.pll.DSPPLL.lle",
    "upp.pll.MCUPLL.lle",
    "upp.pll.ACCPLL.lle",
    "upp.bootrom",
    "upp.cbus",
    "upp.uem",
    "upp.uif",
    "upp.pup",
    "upp.stwire",
    "upp.testif.lle",
    "upp.simif",
    "upp.brain",
    "upp.resetpath",
    "upp.sti.lle",
    "upp.accif",
    "upp.accif.lle",
    "upp.ebusc",
    "upp.lead3mmi",
    "upp.lead3mmi.lle",
    "upp.dspmif",
    "upp.dspmif.lle",
    "upp.scratch",
    "upp.rhea",
    "upp.coder.lle",
    "upp.rxm.lle",
    "upp.scu.lle",
    "upp.mfi.lle",
    "upp.cdma.lle",
    "lead3.rhea",
    "lead3.page.0800",
    "lead3.dma",
    "lead3.page.2800",
    "lead3.page.3800",
    "upp.coder.unit",
    "upp.mfi.rx",
    "mfi.air",
    "upp.mfi.fsm",
    "upp.mfi.tx",
    "mfi.cell",
    "rf.helgo",
    "upp.uem.dbus",
    "upp.rf.net",
    "upp.uif.codec",
    "nor",
    "lcd",
    "camera",
    "battery",
    "sim.card",
    "sim.minisim",
    "tea5767",
    "three_wire",
    "mdi",
    "mdi.sm",
    "mdi.irq",
    "lead3.space",
    "lead3.io",
    "lead3",
    "lead3.agent",
    "net",
    "net.ota",
    "net.ip",
    "net.inet",
    "net.poc",
    "net.mms",
    "net.relay",
    "net.stream",
    "net.services",
    "net.broadcast",
    "net.mail",
    "net.sync",
    "net.position",
    "net.air",
    "osmo",
    "polldet",
    "panic",
    "audio",
    "outputs",
    "power",
    "cpu",
];

/// The eighteen recorded names whose third segment is a sub-section (a part of the block, not a copy of it).
const THIRD_SEGMENT_IS_A_SUB: &[&str] = &[
    "upp.ctsi.dsp",
    "upp.testif.lle",
    "upp.sti.lle",
    "upp.accif.lle",
    "upp.lead3mmi.lle",
    "upp.dspmif.lle",
    "upp.coder.lle",
    "upp.rxm.lle",
    "upp.scu.lle",
    "upp.mfi.lle",
    "upp.cdma.lle",
    "upp.coder.unit",
    "upp.mfi.rx",
    "upp.mfi.fsm",
    "upp.mfi.tx",
    "upp.uem.dbus",
    "upp.rf.net",
    "upp.uif.codec",
];

/// A one-node board with every optional part fitted has the recorded sections in HLE and LLE mode, name by name and in
/// order.
#[test]
fn a_one_node_board_keeps_the_names_of_record() {
    let bf = facts(BOARD);
    assert!(bf.sole_node, "every registered board has one node");
    assert_eq!(bf.dsp_agent, agents::DSP, "the die's name for its DSP");
    assert_eq!(names(&decls(&bf, DspSetup::Hle)), OF_RECORD_HLE);
    assert_eq!(names(&decls(&bf, DspSetup::Lle)), OF_RECORD_LLE);
    // nothing behind the mailbox: only the HLE's section goes
    let null: Vec<&str> = OF_RECORD_HLE.iter().copied().filter(|n| *n != "dsp").collect();
    assert_eq!(names(&decls(&bf, DspSetup::Null)), null);
}

/// A UEMEK's section, `upp.uem.uemek` (the UEM's leaf with the sub `uemek`, versioned by the PMIC crate), follows the
/// UEM's; every other section stays as recorded, in order.
#[test]
fn a_uemek_adds_its_own_section_after_the_uems() {
    let bf = BoardFacts {
        uem_backend: ngfxe_pmic_uem::Backend::Uemek,
        ..facts(BOARD)
    };
    for (dsp, of_record) in [(DspSetup::Hle, OF_RECORD_HLE), (DspSetup::Lle, OF_RECORD_LLE)] {
        let d = decls(&bf, dsp);
        let mut want = of_record.to_vec();
        let at = want.iter().position(|n| *n == "upp.uem").expect("the UEM's") + 1;
        want.insert(at, "upp.uem.uemek");
        assert_eq!(names(&d), want);
        let ek = d.iter().find(|x| x.name == "upp.uem.uemek").expect("the UEMEK's");
        assert_eq!(
            (ek.parts.agent, ek.parts.leaf, ek.parts.instance, ek.parts.sub),
            ("", "uem", "", "uemek")
        );
        assert_eq!((ek.version, ek.owner), (1, "ngfxe_pmic_uem::uemek"));
    }
}

/// A die whose main processor sends sound has `upp.uif.wave` after the UIF's section, in both modes; every other
/// section stays as recorded, in order.
#[test]
fn a_die_that_sends_sound_adds_its_section_after_the_uifs() {
    let bf = BoardFacts {
        mcu_sound: true,
        ..facts(BOARD)
    };
    for (dsp, of_record) in [(DspSetup::Hle, OF_RECORD_HLE), (DspSetup::Lle, OF_RECORD_LLE)] {
        let d = decls(&bf, dsp);
        let mut want = of_record.to_vec();
        let at = want.iter().position(|n| *n == "upp.uif").expect("the UIF's") + 1;
        want.insert(at, "upp.uif.wave");
        assert_eq!(names(&d), want);
        let wave = d.iter().find(|x| x.name == "upp.uif.wave").expect("the sound's");
        assert_eq!(
            (wave.parts.agent, wave.parts.leaf, wave.parts.instance, wave.parts.sub),
            ("", "uif", "", "wave")
        );
        assert_eq!((wave.version, wave.owner), (1, "ngfxe_ip_upp::uif::wave"));
    }
}

/// As one of several nodes (the 9500's modem node `cmt` is this crate), the node composes local names: no group, and
/// the processors under their agents, named for their instruction sets. The machine's layout adds the node's id
/// (`tests/tests/section_shapes.rs`). Section for section, it is the same node.
#[test]
fn as_one_of_several_nodes_it_composes_local_names() {
    let sole = facts(BOARD);
    let one_of_two = BoardFacts {
        sole_node: false,
        ..sole.clone()
    };
    for (dsp, of_record) in [(DspSetup::Hle, OF_RECORD_HLE), (DspSetup::Lle, OF_RECORD_LLE)] {
        let (rec, loc) = (decls(&sole, dsp.clone()), decls(&one_of_two, dsp.clone()));
        // each recorded name under the rule: no group, the processors' sections under their agents
        let want: Vec<String> = of_record
            .iter()
            .map(|n| match *n {
                "cpu" => String::from("mcu.arm"),
                "lead3" => String::from("dsp.c55x"),
                "lead3.agent" => String::from("dsp.c55x.agent"),
                "dsp" => String::from("dsp.hle"),
                "upp" => String::from("upp"),
                n => n.strip_prefix("upp.").unwrap_or(n).to_owned(),
            })
            .collect();
        assert_eq!(names(&loc), want);
        // no name twice, none under the group: the node writes no id and no group
        let unique: BTreeSet<&str> = names(&loc).into_iter().collect();
        assert_eq!(unique.len(), loc.len());
        assert!(names(&loc).iter().all(|n| !n.starts_with("upp.")));
        // the die names the DSP's agent: under another name, the DSP agent's sections follow it
        let renamed = BoardFacts {
            dsp_agent: "cdsp",
            ..one_of_two.clone()
        };
        for (a, b) in loc.iter().zip(&decls(&renamed, dsp.clone())) {
            let want = match a.name.strip_prefix("dsp.") {
                Some(rest) => format!("cdsp.{rest}"),
                None => a.name.to_string(),
            };
            assert_eq!(b.name, want.as_str());
        }
        // section for section the same node: parts, version, owner and optionality
        assert_eq!(rec.len(), loc.len());
        for (r, l) in rec.iter().zip(&loc) {
            assert_eq!(
                (r.parts, r.version, r.owner, r.optional),
                (l.parts, l.version, l.owner, l.optional),
                "{} / {}",
                r.name,
                l.name
            );
        }
    }
}

/// What a name was composed from is kept beside it, since the dots do not say which segment is an instance and which
/// a sub-section.
#[test]
fn the_parts_are_fields_never_read_out_of_a_name() {
    let d = decls(&facts(BOARD), DspSetup::Lle);
    let parts = |name: &str| {
        let p = d
            .iter()
            .find(|x| x.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .parts;
        (p.agent, p.leaf, p.instance, p.sub)
    };
    // an instance in the third segment; a sub there; both
    assert_eq!(parts("upp.pll.DSPPLL"), ("", "pll", "DSPPLL", ""));
    assert_eq!(parts("upp.mfi.tx"), ("", "mfi", "", "tx"));
    assert_eq!(parts("upp.pll.DSPPLL.lle"), ("", "pll", "DSPPLL", "lle"));
    // a leaf with a dot in it; an instance of such a leaf
    assert_eq!(parts("sim.card"), ("", "sim.card", "", ""));
    assert_eq!(parts("lead3.page.2800"), ("", "lead3.page", "2800", ""));
    // the processors: the agent and the instruction set, under the names the format recorded
    assert_eq!(parts("cpu"), (agents::MCU, "arm", "", ""));
    assert_eq!(parts("lead3"), (agents::DSP, "c55x", "", ""));
    assert_eq!(parts("lead3.agent"), (agents::DSP, "c55x", "", "agent"));
    assert_eq!(parts("upp"), ("", "upp", "", ""));
    let hle = decls(&facts(BOARD), DspSetup::Hle);
    let slot = hle.iter().find(|x| x.name == "dsp").expect("the HLE's section").parts;
    assert_eq!((slot.agent, slot.leaf), (agents::DSP, "hle"));
    // third segments: eighteen subs, three instances
    let third = |want_sub: bool| -> Vec<&str> {
        d.iter()
            .filter(|x| x.name.matches('.').count() == 2 && x.name.starts_with("upp."))
            .filter(|x| (!x.parts.sub.is_empty() && x.parts.instance.is_empty()) == want_sub)
            .map(|x| x.name.as_str())
            .collect()
    };
    assert_eq!(third(true), THIRD_SEGMENT_IS_A_SUB);
    assert_eq!(third(false), ["upp.pll.DSPPLL", "upp.pll.MCUPLL", "upp.pll.ACCPLL"]);
    assert_eq!(THIRD_SEGMENT_IS_A_SUB.len(), 18);
}

/// The 3220's Fun Shell, fitted when the phone is made, adds the flat section `cover` after the SIM card's; every
/// other section is the same either way.
#[test]
fn the_fun_shell_adds_its_section_only_when_fitted() {
    let (with, without) = (cover_decls(true), cover_decls(false));
    let (w, wo) = (names(&with), names(&without));
    assert!(!wo.contains(&"cover"), "{wo:?}");
    let at = w.iter().position(|n| *n == "cover").expect("the cover's section");
    assert_eq!(w[at - 1], "sim.minisim");
    let mut back = w.clone();
    back.remove(at);
    assert_eq!(back, wo, "every other section as it was");
    assert_eq!(with[at].version, ngfxe_part_input::cover::STATE_VERSION);
}

/// An identified accessory at the Pop-Port adds the flat section `accline` (the line's engine and the accessory) after
/// the SIM card's, in the cover's place (the 6220 has no cover), and what plays its radio in stereo two more: `lm4855`
/// after it and `audio.side` after the mixer's. A snapshot may lack all three; every other section is the same either
/// way.
#[test]
fn an_identified_accessory_adds_its_sections_only_when_fitted() {
    let (with, without) = (accessory_decls(true), accessory_decls(false));
    let (w, wo) = (names(&with), names(&without));
    let added = [
        ("accline", "sim.minisim", ngfxe_node_upp::accline::STATE_VERSION),
        ("lm4855", "accline", ngfxe_part_audio::lm4855::STATE_VERSION),
        ("audio.side", "audio", ngfxe_part_audio::mixer::STATE_VERSION),
    ];
    for (name, after, version) in added {
        assert!(!wo.contains(&name), "{wo:?}");
        let at = w.iter().position(|n| *n == name).expect(name);
        assert_eq!(w[at - 1], after, "{name}");
        assert_eq!((with[at].version, with[at].optional), (version, true), "{name}");
    }
    let back: Vec<&str> = w
        .into_iter()
        .filter(|n| added.iter().all(|(name, ..)| n != name))
        .collect();
    assert_eq!(back, wo, "every other section as it was");
}

/// The 5140's compass adds the section `magic` after the SIM card's, in the cover's place (the 5140 has no cover); the
/// 3220, with no compass, has none.
#[test]
fn the_compass_adds_its_section_where_the_board_fits_it() {
    let with = compass_decls();
    let w = names(&with);
    let at = w.iter().position(|n| *n == "magic").expect("the compass's section");
    assert_eq!(w[at - 1], "sim.minisim");
    assert_eq!(with[at].version, ngfxe_part_sensor::magic::STATE_VERSION);
    assert!(!names(&cover_decls(false)).contains(&"magic"));
}

/// The FM tuner adds two flat sections, the chip's `tea5767` and its bus decoder's `three_wire`, after the other parts
/// (on the 5140, the compass); the 3220, with no tuner, has neither.
#[test]
fn the_tuner_adds_its_two_sections_where_the_board_fits_it() {
    let with = compass_decls();
    let w = names(&with);
    let at = w.iter().position(|n| *n == "tea5767").expect("the tuner's section");
    assert_eq!((w[at - 1], w[at + 1], w[at + 2]), ("magic", "three_wire", "mdi"));
    assert_eq!(with[at].version, ngfxe_part_wireless::tea5767::STATE_VERSION);
    assert_eq!(with[at + 1].version, ngfxe_emu_core::pins::three_wire::STATE_VERSION);
    let none = cover_decls(false);
    let without = names(&none);
    assert!(
        !without.contains(&"tea5767") && !without.contains(&"three_wire"),
        "{without:?}"
    );
}

/// `sections::FLAT`, the one-node format's table: every row is a leaf the node declares, no leaf or recorded name
/// appears twice, and only the processors' and the DSP slot's rows differ from their leaves.
#[test]
fn the_table_of_record_is_exact() {
    let bf = facts(BOARD);
    let mut declared: BTreeSet<&str> = BTreeSet::new();
    for dsp in [DspSetup::Hle, DspSetup::Lle] {
        declared.extend(decls(&bf, dsp).iter().map(|d| d.parts.leaf));
    }
    // parts the reference board lacks: the 3220's functional cover, fitted, and the 5140's compass
    declared.extend(cover_decls(true).iter().map(|d| d.parts.leaf));
    declared.extend(compass_decls().iter().map(|d| d.parts.leaf));
    let nhm7 = facts("nhm7-0801");
    let hagar = decls(&nhm7, DspSetup::Lle);
    assert!(names(&hagar).contains(&"rf.hagar"));
    assert!(!names(&hagar).contains(&"rf.helgo"));
    declared.extend(hagar.iter().map(|d| d.parts.leaf));
    // an identified accessory at the Pop-Port, fitted
    declared.extend(accessory_decls(true).iter().map(|d| d.parts.leaf));
    // the RF die's other models
    for model in [ngfxe_part_rf::mjoelner::MODEL_KEY, ngfxe_part_rf::hugin::MODEL_KEY] {
        declared.extend(rf_die_decls(model).iter().map(|d| d.parts.leaf));
    }
    let leaves: BTreeSet<&str> = sections::FLAT.iter().map(|r| r.0).collect();
    let recorded: BTreeSet<&str> = sections::FLAT.iter().map(|r| r.1).collect();
    assert_eq!(leaves.len(), sections::FLAT.len(), "a leaf twice");
    assert_eq!(recorded.len(), sections::FLAT.len(), "a recorded name twice");
    let stale: Vec<&&str> = leaves.iter().filter(|l| !declared.contains(**l)).collect();
    assert!(stale.is_empty(), "rows no model declares: {stale:?}");
    let renamed: Vec<(&str, &str)> = sections::FLAT.iter().copied().filter(|r| r.0 != r.1).collect();
    assert_eq!(renamed, [("arm", "cpu"), ("c55x", "lead3"), ("hle", "dsp")]);
    // every leaf outside the table is recorded under the group
    let d = decls(&bf, DspSetup::Lle);
    for x in d.iter().filter(|x| !leaves.contains(x.parts.leaf)) {
        assert!(x.name.starts_with("upp."), "{}", x.name);
    }
    assert_eq!(sections::GROUP, "upp");
}
