// SPDX-License-Identifier: MPL-2.0

//! The 7610 that has started for the first time, as an app starts it, and stands at its idle screen: a USB cable for its
//! Pop-Port, and ngfxe's own PC at the cable's other end.

use std::path::Path;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_testkit::trial::Failed;

use super::ASKED_SHA256;
use crate::fail;
use crate::session::Linked;
use crate::soak::{SECOND, secs};

/// The steps between two looks at the display.
const LOOK: u64 = SECOND / 20;
/// The longest the phone is waited for.
pub const LONGEST: u64 = 60 * SECOND;
/// The rows of the display between S60's status pane and its soft keys.
pub const PANE: core::ops::Range<usize> = 60..188;

/// How the phone is opened: its key held as it starts, its SIM card in, the apps' switches on and those of `more`, and a
/// processor core for each part that asks for one.
pub fn configured(o: &mut SessionOptions, i: &mut SessionInputs, more: &[&str]) {
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    for s in ngfxe_node_wd2::levers::ALL.iter().chain(more) {
        i.speed.push(((*s).to_owned(), true));
    }
    i.core = Some(Spawner::new(|job| {
        std::thread::spawn(job);
    }));
}

/// The phone and the PC.
pub struct Cabled {
    /// The session with its links.
    pub l: Linked,
}

impl Cabled {
    /// The phone of `die` started for the first time, at its idle screen.
    ///
    /// # Errors
    ///
    /// It does not ask what it asks then.
    pub fn start(test: &str, die: &Path) -> Result<Cabled, Failed> {
        let l = Linked::open(test, die, |o, i| configured(o, i, &[]));
        let mut w = Cabled { l };
        for asked in ASKED_SHA256[0] {
            w.until("the first start's question", |w| w.rows(0..208) == asked)?;
            w.on(SECOND / 2);
            w.l.press("lsk");
        }
        w.on(12 * SECOND);
        Ok(w)
    }

    /// Runs `steps`.
    pub fn on(&mut self, steps: u64) {
        let to = self.l.s.steps() + steps;
        self.l.run_to(to);
    }

    /// The SHA-256 of the display's `rows`.
    #[must_use]
    pub fn rows(&self, rows: core::ops::Range<usize>) -> String {
        self.l.s.frames().first().map_or_else(String::new, |f| {
            let row = f.rgb.len() / usize::from(f.height);
            sha256_hex(&f.rgb[rows.start * row..rows.end * row]).to_string()
        })
    }

    /// Runs until `is`, a look every 50 ms, [`LONGEST`] at most.
    ///
    /// # Errors
    ///
    /// It never is.
    pub fn until(&mut self, what: &str, mut is: impl FnMut(&mut Cabled) -> bool) -> Result<(), Failed> {
        let by = self.l.s.steps() + LONGEST;
        while !is(self) {
            if self.l.s.steps() >= by {
                return Err(fail(format!(
                    "{what} is not there after {}: the display's middle is {}",
                    secs(LONGEST),
                    self.rows(PANE)
                )));
            }
            self.on(LOOK);
        }
        Ok(())
    }

    /// The USB cable put into the Pop-Port, or taken out.
    pub fn cable(&mut self, action: PlugAction) {
        self.l.command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action,
        });
    }
}
