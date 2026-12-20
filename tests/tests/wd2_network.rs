// SPDX-License-Identifier: MPL-2.0

//! The 7610 (WD2, `RH-51`) on the built-in network. Needs `--features wd2` and the first build's die in the die cache
//! (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4` makes it): a loud skip without it.
//!
//! The die its build pins, started again as a session runs it with the built-in SIM card in and the default cell on the
//! air, the DSP's own code running (LLE mode), the power key pressed as the factory's procedure presses it. The cellular
//! software finds the cell in its first scan and camps on it; with a card in it asks for a location update about 16 s
//! after power-on \[C:run\]. The run goes on until the network has accepted it and two seconds more have passed, at
//! most 40 s of phone time, and holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the network has the phone registered: one location update accepted, from the built-in card's subscriber;
//! - the phone's access bursts reached the network's random access channel, and every block of its own the network
//!   took passed its check: the uplink's coding, its fire code the burst coder's (`ngfxe_ip_upp::coder`), and its bursts
//!   at the network's frames;
//! - the burst coder checked the blocks the DSP received, every one good, and encoded the ones it sent.
//!
//! It prints the counts and the step of the network's acceptance, never a block's bytes. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::BUILD;
use ngfxe_tests::{fail, read_image};

/// The run's bound: 40 s of phone time, past the location update's 16 s with room \[C:run\].
const LONGEST: u64 = 40 * SECOND;
/// How far it goes on past the network's acceptance: the phone's release of its link and the channel's.
const AFTER: u64 = 2 * SECOND;
/// The steps a chunk of the run.
const CHUNK: u64 = SECOND;

/// What the session's node holds of the radio: the network's uplink counts (access bursts to the RACH, blocks taken,
/// blocks failing their check) and the burst coder's (blocks checked, of them good, blocks encoded).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Radio {
    rach: u32,
    taken: u32,
    bad: u32,
    checked: u64,
    good: u64,
    encoded: u64,
}

/// The radio's counts as the session's node holds them now; `None` without a WD2 node, its DSP side or a cell.
fn radio_of(s: &Session) -> Option<Radio> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return None;
    };
    let l = n.fab().d.lle.as_deref()?;
    let c = l.cell.as_deref()?;
    let st = c.bts.stats();
    let u = &l.coder.unit;
    Some(Radio {
        rach: st.rach,
        taken: st.ul_blocks,
        bad: st.ul_bad,
        checked: u.n_checks,
        good: u.n_good,
        encoded: u.n_encodes,
    })
}

/// The die started again with the built-in card in and the default cell, run to its registration and on (the module's
/// text).
fn registers(c: &mut Checks) -> Result<(), Failed> {
    let die = read_image(BUILD)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail("the first build is not registered"))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    let t0 = std::time::Instant::now();
    let mut registered_at = None;
    let (stop, steps) = loop {
        let stop = s.run(GuestDuration::Steps(CHUNK));
        let steps = s.steps();
        if registered_at.is_none() && s.status().network.registered {
            registered_at = Some(steps);
        }
        let over = !matches!(stop, RunStop::Budget);
        if over || steps >= LONGEST || registered_at.is_some_and(|at| steps >= at + AFTER) {
            break (stop, steps);
        }
    };
    let net = s.status().network;
    let r = radio_of(&s).unwrap_or_default();
    say(&format!(
        "wd2_network {BUILD}: the run ended at step {steps} ({stop:?}) after {:.0} s of host time; the network's \
         acceptance at step {registered_at:?}; cell {}, registered {}; {} access burst(s) on the RACH, {} block(s) \
         taken, {} failing their check; the coder: {} block(s) checked, {} good, {} encoded",
        t0.elapsed().as_secs_f64(),
        net.cell,
        net.registered,
        r.rach,
        r.taken,
        r.bad,
        r.checked,
        r.good,
        r.encoded
    ));
    c.ok(
        &format!("no stop: the run went its way to step {steps} ({stop:?})"),
        matches!(stop, RunStop::Budget),
    )?;
    c.ok(
        "the cell on the air and the phone registered: the network accepted its location update",
        net.cell && net.registered && registered_at.is_some(),
    )?;
    c.ok(
        &format!(
            "the phone's access bursts on the random access channel ({}) and every block of its own the network took \
             passing its check ({} taken, {} failing)",
            r.rach, r.taken, r.bad
        ),
        r.rach >= 1 && r.taken >= 2 && r.bad == 0,
    )?;
    c.ok(
        &format!(
            "the burst coder: the blocks the DSP received checked, every one good ({} of {}), and the ones it sent \
             encoded ({})",
            r.good, r.checked, r.encoded
        ),
        r.checked > 0 && r.good == r.checked && r.encoded >= u64::from(r.taken),
    )
}

fn main() {
    let name = "wd2: the 7610 registers on the built-in network with the built-in SIM card in: its location update \
                accepted, its access bursts heard, every block of its own taken good, the burst coder's fire code both \
                ways";
    trial::run(vec![trial::on_die(name, BUILD, false, registers)]);
}
