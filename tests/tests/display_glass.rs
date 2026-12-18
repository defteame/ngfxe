// SPDX-License-Identifier: MPL-2.0

//! The glass each colour phone shows: the whole 130 x 130 (`LcdView::GLASS`, controller cells 1..130 on both axes),
//! since the firmware writes the glass's edge, rows and columns 1 and 130, apart from its 128 x 128 frame on cells
//! 2..129. Each tested build of a board in [`ON_GLASS`] boots on its die (`ngfxe run --no-landmarks`, on the DSP its
//! goldens were recorded on) and is read at three screens: a start-up screen (step [`START_UP`]), the idle screen and
//! the main menu, opened with the key its `menu-scroll` script opens it with. At each the controller's whole RAM is
//! read: the edge is one colour all round, the one [`edges`] names for the build, and every cell of the glass the
//! firmware wrote is in the board's view. Dies from `ngfxe factory`; a build without one is skipped loudly.

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_emu_script::scenario::ScnStatus;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_display::{Lcd, LcdView};
use ngfxe_scenarios::defs;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::rig::{Rig, runner, upp_of};
use ngfxe_tests::{fail, read_image};

/// The products whose boards show the whole glass.
const ON_GLASS: &[&str] = &["RH-20", "RM-37", "RH-37", "RM-30", "NPL-5", "NHL-4JX", "RH-19"];

/// The start-up screen read: on the 3220 the screens between about 125 M and 225 M are cleared white \[C:run\].
const START_UP: u64 = 150_000_000;

/// The most steps a walk to a screen may take.
const BUDGET: u64 = 2_000_000_000;

/// The glass's first and last cells on both axes.
const FIRST: u16 = 1;
const LAST: u16 = 130;

/// What the glass's edge shows at the start-up screen, the idle screen and the main menu \[C:run\]. The 12-bit panels'
/// power-on clear writes every cell white and none of these screens paints the edge; the 3220's 06.22 and the 6020's
/// 05.22 clear all 132 x 132 cells in each screen's background colour: white on the start-up screens and in the menus,
/// black under the idle screen's wallpaper.
fn edges(build: &str) -> [u16; 3] {
    match build {
        "rh37-v0622" | "rm30-v0522" | "rm30-v0352" => [0xFFFF, 0x0000, 0xFFFF],
        _ => [0x0FFF; 3],
    }
}

/// The glass's edge, its cells in order round it: the top row, the bottom row, then the two columns between them.
fn edge(lcd: &Lcd) -> Vec<u16> {
    let rows = [FIRST, LAST]
        .into_iter()
        .flat_map(|r| (FIRST..=LAST).map(move |c| (r, c)));
    let cols = [FIRST, LAST]
        .into_iter()
        .flat_map(|c| (FIRST + 1..LAST).map(move |r| (r, c)));
    rows.chain(cols).map(|(r, c)| lcd.ram_cell(r, c)).collect()
}

/// Whether controller cell (`row`, `col`) is in `v`.
fn in_view(v: &LcdView, row: u16, col: u16) -> bool {
    (v.org_row..v.org_row + v.rows).contains(&row) && (v.org_col..v.org_col + v.cols).contains(&col)
}

/// The panel at `screen`: its edge `want` all round, and no cell of the glass written (anything but the power-on 0)
/// outside the view.
fn holds(c: &mut Checks, a: &Assembled, screen: &str, want: u16) -> Result<(), Failed> {
    let lcd = upp_of(a).fab().devs().lcd().ok_or_else(|| fail("no panel"))?;
    let e = edge(lcd);
    let off: Vec<(usize, u16)> = e
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, p)| p != want)
        .take(4)
        .collect();
    c.ok(
        &format!("{screen}: the edge is 0x{want:04X} all round (the first cells that are not: {off:?})"),
        off.is_empty(),
    )?;
    let v = *lcd.view();
    let outside = (FIRST..=LAST)
        .flat_map(|r| (FIRST..=LAST).map(move |col| (r, col)))
        .filter(|&(r, col)| lcd.ram_cell(r, col) != 0 && !in_view(&v, r, col))
        .count();
    c.eq(
        &format!("{screen}: cells of the glass written outside the view"),
        outside,
        0,
    )
}

/// The key line `build`'s `menu-scroll` script opens the main menu with.
fn menu_key(build: &str) -> Result<String, Failed> {
    let d = ngfxe_tests::scn::definitions().map_err(fail)?;
    let s = d
        .scenario("menu-scroll")
        .ok_or_else(|| fail("no scenario menu-scroll"))?;
    let b = d.build(build).ok_or_else(|| fail(format!("no build {build}")))?;
    let phase = s.phases.first().ok_or_else(|| fail("menu-scroll has no phase"))?;
    let script = defs::script_for(phase, &b.menus, build).map_err(fail)?;
    let key = script
        .lines()
        .find(|l| l.starts_with("key "))
        .ok_or_else(|| fail("no key in menu-scroll"))?;
    Ok(key.to_owned())
}

/// A walk to a screen on `a`, passing.
fn walk(c: &mut Checks, a: &mut Assembled, build: &str, screen: &str, script: &str) -> Result<(), Failed> {
    let (status, lines) = ngfxe_tests::scn::walk(a, build, script, BUDGET)?;
    c.ok(
        &format!("the walk to {screen}: {status:?} ({lines:?})"),
        status == ScnStatus::Pass,
    )
}

/// The machine `ngfxe run --no-landmarks --scenario` builds on `build`'s die, on the DSP its goldens were recorded on.
fn machine(build: &str) -> Result<Box<Assembled>, Failed> {
    let own_code = ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.recorded_on_own_code());
    let dsp = if own_code { DspSetup::Lle } else { DspSetup::Hle };
    let rig = Rig {
        dsp,
        scenario: true,
        ..Rig::plain()
    };
    Ok(rig.machine(&read_image(build)?)?)
}

fn glass(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let [start_up, idle, menu] = edges(build);
    const TO_IDLE: &str = "screen idle region={softkeys} settle=100M timeout=1500M\n";

    let mut a = machine(build)?;
    let mut r = runner();
    let stop = a.machine.run(&mut r, START_UP);
    c.eq("the run to a start-up screen", stop, RunStop::Reached)?;
    holds(c, &a, "a start-up screen", start_up)?;

    walk(c, &mut a, build, "the idle screen", &format!("{TO_IDLE}end\n"))?;
    holds(c, &a, "the idle screen", idle)?;

    // the main menu, on a machine of its own: a walk's end ends its machine's run
    let mut a = machine(build)?;
    let to_menu = format!(
        "{TO_IDLE}{}\nscreen menu settle=50M timeout=600M\nend\n",
        menu_key(build)?
    );
    walk(c, &mut a, build, "the main menu", &to_menu)?;
    holds(c, &a, "the main menu", menu)?;

    // and so the board's view is the glass
    let view = *upp_of(&a).fab().devs().lcd().ok_or_else(|| fail("no panel"))?.view();
    c.eq("the board's view", view, LcdView::GLASS)
}

fn main() {
    let builds = ngfxe_tests::builds().trialled().family("upp").selected();
    let mut trials = Vec::new();
    for b in builds.iter() {
        if !ON_GLASS.contains(&b.product.designator) {
            continue;
        }
        let build = b.id;
        trials.push(trial::on_die(&format!("the glass {build}"), build, false, move |c| {
            glass(build, c)
        }));
    }
    trial::run_within_jobs(trials);
}
