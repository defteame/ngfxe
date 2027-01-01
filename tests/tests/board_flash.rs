// SPDX-License-Identifier: MPL-2.0

//! Every registered image runs on its own board's flash chip. A session gives a phone another chip only where the
//! image's table of parts doesn't know the board's (`ngfxe-emu-session`'s `listed_flash`), which is for versions nobody
//! registered: a registered image is laid, started and recorded on the chip of [`CHIPS`].
//!
//! - Without an image: each registered build has its row in [`CHIPS`], the row is the part of its board, and the reader
//!   of the tables would know a row of that part (`ngfxe_fw_mcu::flash::can_be_listed`). A part that it wouldn't know is
//!   always missing, and its phone could get another chip.
//! - On each one's die: the machine the session opens answers as that chip. Nothing runs. An absent die is a loud skip
//!   (`NGFXE_CACHE/dies`).
//!
//! The chip is the one the phone's main image lies on; of a phone with two processors, its modem's. The workspace's run
//! has the families of the default build, the gate's `features-board-flash` has them all.

use ngfxe_desc::{Fact, PartRef};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_fw_mcu::flash::can_be_listed;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::{TestBuild, fail, session};

/// A chip's maker, device and extended id.
type Id = (u16, u16, u16);

/// Each registered build and the chip its image runs on \[C:run\].
const CHIPS: &[(&str, Id)] = &[
    ("rh20-0408", (0x00EC, 0x22F0, 0x00E4)),
    ("rh20-0634", (0x00EC, 0x22F0, 0x00E4)),
    ("rm37-0310", (0x00EC, 0x22F0, 0x00E4)),
    ("rm37-0410", (0x00EC, 0x22F0, 0x00E4)),
    ("rm37-0420", (0x00EC, 0x22F0, 0x00E4)),
    ("rm37-0440", (0x00EC, 0x22F0, 0x00E4)),
    ("rh19-v0310", (0x00EC, 0x22FA, 0x0002)),
    ("rh19-v0631", (0x00EC, 0x22FA, 0x0002)),
    ("nhl10-v5.53.0", (0x0001, 0x277E, 0x0000)),
    ("nhl4jx-v0541", (0x00EC, 0x22F0, 0x00E4)),
    ("nhm7-v0620", (0x0001, 0x227E, 0x0010)),
    ("npl5-v0317", (0x00EC, 0x22F8, 0x701D)),
    ("ra2-v4.55.01", (0x0001, 0x2A7E, 0x0111)),
    ("rh12-v0550", (0x00EC, 0x22F8, 0x001D)),
    ("rh18-v0811", (0x0020, 0x8823, 0x0000)),
    ("rh37-v0622", (0x00EC, 0x22F8, 0x701D)),
    ("rh51-v4.0421.4", (0x00EC, 0x22F8, 0x0000)),
    ("rh64-v0702", (0x0020, 0x8828, 0x0000)),
    ("rm12-v02300", (0x0001, 0x2A7E, 0x0111)),
    ("rm30-v0352", (0x00EC, 0x22F8, 0x701D)),
    ("rm30-v0522", (0x00EC, 0x22F8, 0x701D)),
    ("rm4-v0811", (0x0020, 0x8823, 0x0000)),
];

/// The row of `b`.
fn chip(b: &TestBuild) -> Result<Id, Failed> {
    CHIPS
        .iter()
        .find(|(id, _)| *id == b.id)
        .map(|(_, c)| *c)
        .ok_or_else(|| fail(format!("{}: no row in CHIPS: add this build's chip", b.id)))
}

/// The id of the part the descriptor of `b`'s board has for the main image's flash.
fn part(b: &TestBuild) -> Option<Id> {
    let node = b.board()?.step_node;
    let id = node.parts.iter().find_map(|p| match p.fit.default_part()? {
        PartRef::Mem(package) => match package.nor?.jedec {
            Fact::Known(id, _) => Some(id),
            Fact::Candidates { values, chosen } => values.get(chosen).map(|v| v.0),
            Fact::Unknown(_) => None,
        },
        _ => None,
    })?;
    Some((id.mfr, id.dev, id.ext))
}

/// The trial without an image, over `all`.
fn rows(c: &mut Checks, all: &[TestBuild]) -> Result<(), Failed> {
    for b in all {
        let want = chip(b)?;
        c.eq(&format!("{}: its board's part", b.id), part(b), Some(want))?;
        c.ok(
            &format!("{}: a row of its part is seen as one", b.id),
            can_be_listed(want.0, want.1),
        )?;
    }
    Ok(())
}

/// The trial on the die of `b`.
fn runs_on_it(c: &mut Checks, b: &TestBuild) -> Result<(), Failed> {
    let die = ngfxe_testkit::corpus::die_or_why(b.id).map_err(fail)?;
    // the DSP's own code, which every one of them runs
    let s = session::open(&die, |o, _| o.machine.dsp = DspChoice::Lle)?;
    let id = s.assembled().facts.nor_jedec;
    c.eq("the chip the machine answers as", (id.mfr, id.dev, id.ext), chip(b)?)
}

fn main() {
    let all = ngfxe_tests::builds().trialled();
    let all: Vec<TestBuild> = all
        .iter()
        .filter(|b| b.build.reference_die().is_some())
        .copied()
        .collect();
    let mut trials: Vec<Trial> = all
        .iter()
        .map(|b| {
            let b = *b;
            let name = format!("{}: the {} runs on its own board's flash chip", b.family, b.id);
            trial::on_die(&name, b.id, false, move |c| runs_on_it(c, &b))
        })
        .collect();
    let name = "every registered build's board has the chip of its row, which a table of parts can name";
    trials.push(Trial::test(name, move || {
        let mut c = Checks::new(name);
        rows(&mut c, &all)?;
        c.finish()
    }));
    trial::run(trials);
}
