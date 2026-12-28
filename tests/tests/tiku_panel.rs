// SPDX-License-Identifier: MPL-2.0

//! The 6230's front panel and lights as its node answers them (`ngfxe_node_tiku`'s `PhoneIo::panel` and `lights`): the
//! bring-up die laid from its package (`ngfxe_emu_factory::procedure::dct4_tiku::lay`) and run from the power key to
//! its idle screen. The node answers every part of the panel; the rails follow the power, the SIM is in its holder,
//! the battery reads its charged level; the display's and the keypad's lights, both on the UEME's DLIGHT, are lit.
//! Firmware trials, skipped without `NGFXE_FIRMWARES`. Needs `--features tiku`. No firmware byte is kept.

use ngfxe_emu_core::surface::{Light, PhoneIo, SimHolder, SurfaceParts};
use ngfxe_emu_factory::inputs::{Files, Package, gather};
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_session::open::tiku::Nor;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{ZIP, installer};

/// The build.
const BUILD: &str = "rh12-v0550";
/// The NOR: 16 MiB at 0.
const NOR: usize = 0x0100_0000;
/// The power key's release: one second of machine time (26 M steps), `ngfxe run`'s default.
const RELEASE_AT: u64 = 26_000_000;
/// When the run looks at its idle screen: past the first one, at about step 395 M \[C:run\]. The lights stay full
/// until about 15 s after the last key, then fade out together \[C:run\].
const IDLE_AT: u64 = 405_000_000;

/// The bring-up die of 05.50 from its installer, and its board.
fn die_of(fw: &Corpus) -> Result<(Vec<u8>, &'static ngfxe_desc::Board), Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let package = installer(fw, pins.package.name)?;
    let r = dct4_tiku::recipe(product, build, &ngfxe_emu_factory::NoLibrary).ok_or_else(|| fail("no recipe"))?;
    let files = Files {
        package: Package::One(package),
        variant_package: None,
        loader_package: None,
        pm: None,
        corpus_mcu: None,
    };
    let inp = gather(&r, &files).map_err(fail)?;
    let nor = Nor {
        base: 0,
        size: NOR as u32,
    };
    let die = dct4_tiku::lay(&inp, nor, r.board.id).map_err(fail)?.die;
    Ok((die, pins.board))
}

/// A light's level by its name.
fn level(lights: &[Light], id: &str) -> Option<u8> {
    lights.iter().find(|l| l.id == id).map(|l| l.level)
}

fn panel(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
    use ngfxe_emu_core::surface::Input;
    use ngfxe_emu_machine::{Machine, MachineConfig};
    use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuOptions};

    let (die, board) = die_of(fw)?;
    let r = ngfxe_desc::ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    let (power, _) = board
        .keys
        .with(ngfxe_desc::KeyFunction::Power)
        .ok_or_else(|| fail("the board has no power key"))?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    let mut k = TikuOptions::default();
    k.run.quiet = true;
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, &k, TIME_BASE.step_hz()).map_err(fail)?;
    let n = TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &k,
        net,
        media,
        &Accel::default(),
    )
    .map_err(fail)?;
    c.eq(
        "the node answers every part of the panel and the network",
        n.answers(),
        SurfaceParts::ALL,
    )?;
    c.eq(
        "what it answers is what its panel gives",
        SurfaceParts::of(&n),
        n.answers(),
    )?;
    let mut m = Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| fail(format!("{e:?}")))?;
    let mut quiet = ngfxe_emu_machine::NoRunner;
    let mut run_to = |m: &mut Machine<ngfxe_node_tiku::TikuNode>, at: u64| -> Result<(), Failed> {
        match m.run(&mut quiet, at) {
            ngfxe_emu_machine::RunStop::Reached => {}
            other => return Err(fail(format!("the run stopped at step {}: {other:?}", m.steps()))),
        }
        match m.nodes()[0].fab().stop.clone() {
            Some(s) => Err(fail(format!("the node stopped at step {}: {s}", m.steps()))),
            None => Ok(()),
        }
    };
    let lights_of = |m: &Machine<ngfxe_node_tiku::TikuNode>| {
        let mut l = Vec::new();
        m.nodes()[0].lights(&mut l);
        l
    };
    let names: Vec<&str> = lights_of(&m).iter().map(|l| l.id).collect();
    c.eq("the board's lights", names, vec!["display", "keypad"])?;
    run_to(&mut m, RELEASE_AT)?;
    let _ = m.node_mut(0).input(&Input::Key {
        id: u16::try_from(power).map_err(fail)?,
        down: false,
    });
    run_to(&mut m, IDLE_AT)?;
    let p = m.nodes()[0].panel();
    c.eq("powered at the idle screen", p.powered, Some(true))?;
    c.eq("the SIM in its holder", p.sim, Some(SimHolder::In))?;
    let s = p.supply.ok_or_else(|| fail("no supply"))?;
    c.ok(
        &format!("the rails up, no charger, the battery charged: {} mV", s.battery_mv),
        s.rails && !s.charger && !s.charging && s.battery_mv > 3_500,
    )?;
    c.eq(
        "no headset",
        p.headset.map(|h| (h.present, h.hook)),
        Some((false, false)),
    )?;
    c.eq("the vibra still", p.vibra.map(|v| v.on), Some(false))?;
    let idle = lights_of(&m);
    c.eq(
        "the display and keypad lights full at the idle screen (DLIGHT on, device 2's 0x09 at 0)",
        (level(&idle, "display"), level(&idle, "keypad")),
        (Some(100), Some(100)),
    )?;
    Ok(())
}

fn main() {
    trial::run(vec![trial::root_trial(
        "tiku: the 6230's front panel and lights -- powered, the SIM in, the battery charged, the display's and the \
         keypad's lights lit at the idle screen",
        Root::Firmwares,
        &[ZIP],
        panel,
    )]);
}
