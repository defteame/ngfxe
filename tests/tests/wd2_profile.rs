// SPDX-License-Identifier: MPL-2.0

//! The translator's profile the images of the WD2 phones ([`PHONES`]) bring (`ngfxe_emu_factory::profile`). Needs
//! `--features wd2` and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The factory runs its session of the finished die and writes the profile, in its plain form and without a run of the
//! die's bytes; beside a die that has sixteen of its bytes with four different values it is refused. Then a phone just
//! made from the die starts twice as the apps open one, without the profile and with it, other than the factory's
//! session did: its questions answered at other times, no text, another caller, who calls sooner. It holds:
//!
//! - both end in the same state, byte for byte: a profile says when a block is made, never what the phone does;
//! - what the call brings that no translator had met is, with the profile, at most a quarter of what it is without.
//!
//! It prints counts, never an entry or a block's bytes. No firmware byte is kept.

use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_factory::recipe::NoLibrary;
use ngfxe_emu_factory::{Host as _, die_path, profile, profile_path};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, KeyId};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::surface::{Inspection, names};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::{fail, read_image};

/// The longest the phone may take to register, and a call to ring.
const LONGEST: u64 = 60 * SECOND;
/// Who calls: another number than the factory's session has, of another length.
const CALLER: &str = "5550188";
/// How much of the ringing is counted, from the page to it.
const RINGS: u64 = 4 * SECOND;

/// Runs `s` for `steps`, which nothing may stop.
fn on(s: &mut Session, steps: u64) -> Result<(), Failed> {
    match s.run(GuestDuration::Steps(steps)) {
        RunStop::Budget => Ok(()),
        stop => Err(fail(format!("step {}: the run stopped: {stop:?}", s.steps()))),
    }
}

/// Runs `s` until `is`, looked at ten times a second with what the session said meanwhile.
fn until(s: &mut Session, what: &str, is: impl Fn(&Session, &[Event]) -> bool) -> Result<(), Failed> {
    let by = s.steps() + LONGEST;
    let mut events = Vec::new();
    while s.steps() < by {
        events.clear();
        on(s, SECOND / 10)?;
        s.drain_events(&mut events);
        if is(s, &events) {
            return Ok(());
        }
    }
    Err(fail(format!("{what}: not within {} s", LONGEST / SECOND)))
}

/// Presses the key `name` for a tenth of a second, then runs `after` steps.
fn press(s: &mut Session, name: &str, after: u64) -> Result<(), Failed> {
    let keys = s.keypad().ok_or_else(|| fail("no keypad"))?.keys;
    let key = keys.iter().position(|k| k.name == name);
    let key = KeyId(key.ok_or_else(|| fail("no key of that name"))? as u16);
    s.command(Command::Key { key, down: true });
    on(s, SECOND / 10)?;
    s.command(Command::Key { key, down: false });
    on(s, after)
}

/// The entries of the profile `s` would leave now: the blocks its translators know of, made or named to them.
fn known(s: &Session) -> Result<u32, Failed> {
    s.inspect_first(names::XLAT_PROFILE, |i| match i {
        Inspection::Bytes(b) => ngfxe_app_shell::dsp::profile_entries(&b),
        _ => None,
    })
    .ok_or_else(|| fail("no translator is on"))
}

/// The first session of a phone made from `die`, with `profile` or none, through its start and into its first call: the
/// blocks the call brought that its translators did not know of, and the end's state (a snapshot's SHA-256).
fn first_call(die: &[u8], profile: Option<Vec<u8>>) -> Result<(u32, String), Failed> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath::from("final.nor")));
    o.sim.spec = String::from(dct4_wd2::SIM);
    o.net.cell.gprs = true;
    o.machine.dsp = DspChoice::Lle;
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(die.to_vec())),
        dsp_xlat_profile: profile,
        ..SessionInputs::default()
    };
    let mut s = Session::open_app(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    until(&mut s, "registered", |s, _| s.status().network.registered)?;
    on(&mut s, 9 * SECOND)?;
    press(&mut s, "lsk", 4 * SECOND)?;
    press(&mut s, "lsk", 5 * SECOND)?;
    let before = known(&s)?;
    s.command(Command::CallIn {
        from: String::from(CALLER),
    });
    let rings = |e: &Event| matches!(e, Event::Net(n) if n.line.text.starts_with("NET  the phone rings"));
    until(&mut s, "ringing", |_, events| events.iter().any(rings))?;
    on(&mut s, RINGS)?;
    let new = known(&s)? - before;
    s.command(Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let saved = events.into_iter().find_map(|e| match e {
        Event::Snapshot(t) => Some(sha256_hex(&t.bytes).to_string()),
        _ => None,
    });
    Ok((new, saved.ok_or_else(|| fail("no snapshot"))?))
}

/// `die` with sixteen bytes of `profile` that have four different values at its end, far above what the firmware is known
/// by.
fn sharing(die: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    let values = |run: &[u8]| run.iter().collect::<std::collections::BTreeSet<_>>().len();
    let run = profile.windows(16).find(|run| values(run) == 4)?;
    Some([die.get(..die.len() - 16)?, run].concat())
}

/// The profile of `build`'s image made, and a new phone's first call with it (the module's text).
fn brings(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let die = read_image(build)?;
    let r = ngfxe_emu_factory::recipe(build, &NoLibrary).ok_or_else(|| fail(format!("{build}: no recipe")))?;
    let host = MemHost::default();
    host.write(&die_path(build), &die).map_err(fail)?;
    let t0 = std::time::Instant::now();
    let made = profile::make(&r, &host).map_err(fail)?;
    say(&format!(
        "wd2_profile {build}: {} entries, {} bytes, in {:.0} s of host time",
        ngfxe_app_shell::dsp::profile_entries(&made).unwrap_or_default(),
        made.len(),
        t0.elapsed().as_secs_f64()
    ));
    c.ok(
        "the profile lies beside the die, in its plain form and without a run of the die's bytes",
        host.read(&profile_path(build)).as_deref() == Some(&made[..]) && profile::check(r.board, &die, &made).is_ok(),
    )?;
    let shares = sharing(&die, &made).ok_or_else(|| fail("no sixteen bytes with four different values"))?;
    c.ok(
        "a profile with sixteen bytes of the die's, four of them different, is refused",
        profile::check(r.board, &shares, &made).is_err_and(|e| e.ends_with("are the die's too")),
    )?;
    let (without, state) = first_call(&die, None)?;
    let (with, same) = first_call(&die, Some(made))?;
    c.eq(
        "the first session's state at its end, with the profile and without",
        same,
        state,
    )?;
    c.ok(
        &format!(
            "the first call brings {with} block(s) the translators did not know of, {without} without the profile"
        ),
        without > 0 && 4 * with <= without,
    )
}

fn main() {
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: the {phone}'s image brings a translator's profile made by a session of its die, in its plain form; a \
             new phone's first call finds most of its blocks named, and ends in the same state as without"
        );
        trial::on_die(&name, build, false, move |c| brings(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
