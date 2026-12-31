// SPDX-License-Identifier: MPL-2.0

//! A phone opened from a save goes on as the phone that was saved, which ran on: at its desk, in the midst of a film, a
//! ring or a call. The trials that bring a phone there hold it ([`go_on`]).

use ngfxe_testkit::trial::{Checks, Failed, say};

use super::{made, open};
use crate::fail;
use crate::phone::{Phone, Start};
use crate::session::sections_differing;
use crate::soak::SECOND;

/// How many saves are looked at, one after the other: each comes at another place of what the phone does.
const SAVES: u64 = 6;
/// How long both phones run on after each: a few frames of the network's, of the sound and of a film's pictures, and an
/// odd number of steps, so that the next save falls on no beat of theirs.
const ON: u64 = SECOND / 5 + 12_347;
/// How often the two may end a run at another step before they are given up: a run goes on to an instruction that ends
/// one, and which do is the translator's matter, not the phone's.
const TRIES: u32 = 200;

/// Holds that `p`, `build`'s phone, which is at `what`, goes on from each of six saves as it does itself; `start` is what
/// it was opened with. It has run on by all of them then.
///
/// # Errors
///
/// A save doesn't open, one of the phones stops, or they are not the same.
pub fn go_on(c: &mut Checks, p: &mut Phone, build: &str, what: &str, start: &Start) -> Result<(), Failed> {
    let (memory, mut same) = (made(build)?, 0);
    for n in 0..SAVES {
        let start = Start {
            snapshot: Some(p.save()?),
            ..start.clone()
        };
        let from = p.at();
        let mut q = open(&format!("{}: {what}, from its save", p.f.test), memory.clone(), start)?;
        meet(p, &mut q, from + ON)?;
        let (ran, loaded) = (p.save()?, q.save()?);
        if ran == loaded {
            same += 1;
        } else {
            say(&format!(
                "{}: {what}: save {n} at step {from}, {ON} steps on (A the phone that ran on):\n  {}",
                p.f.test,
                sections_differing(&ran, &loaded)
            ));
        }
    }
    c.eq(&format!("saves of a phone {what} that go on as it does"), same, SAVES)
}

/// Both phones run on to the first step from `to` on that both stop at.
fn meet(p: &mut Phone, q: &mut Phone, mut to: u64) -> Result<(), Failed> {
    for _ in 0..TRIES {
        p.run_to(to)?;
        q.run_to(to)?;
        if p.at() == q.at() {
            return Ok(());
        }
        to = p.at().max(q.at());
    }
    Err(fail(format!(
        "{}: at step {}, and from its save at {}: they never stop at one",
        p.f.test,
        p.at(),
        q.at()
    )))
}
