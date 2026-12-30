// SPDX-License-Identifier: MPL-2.0

//! The translators' profile an image brings where its lay procedure's do (`ngfxe_emu_proto::factory::brings_profile`),
//! made by [`make`]: the finished die started once as a phone's first session opens it, through what a person does in
//! it: what the phone's rule writes down (`ngfxe_desc::FirstStartRule::first_use`), else its registration, a text, a
//! call and the menu. What the translators made blocks of meanwhile is the profile
//! (`ngfxe_emu_proto::factory::PROFILE`, beside the die), and the first session of a phone just downloaded makes those
//! blocks at their first meeting.
//!
//! It is no stage of the die: the die is finished and only read, its stamp and key know nothing of the profile, and a
//! machine runs the same with one and without. So a session that goes another way than expected costs the image its
//! profile and never the image.
//!
//! What is kept is the plain form (`ngfxe_emu_session::plain_profile`): addresses, sizes, flags, hashes of code, and
//! register values where a block depends on one. [`check`] holds a profile to that form and to holding no run of the
//! die's bytes.

use std::collections::BTreeSet;

use ngfxe_desc::{Board, FirstUse, MediaSource, UseOf};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{DisplayId, HostPath, KeyId, MediaSlot, PoseId};
use ngfxe_emu_proto::factory::brings_profile;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs, plain_profile};

use crate::host::Host;
use crate::make::{die_path, medium_path, profile_path};
use crate::procedure::dct4;
use crate::recipe::BuildRecipe;

/// A second of the phone, in steps.
const SECOND: u64 = dct4::MACHINE_HZ;
/// The longest the phone may take to register, from its power-on: some 20 s \[C:run\].
const REGISTERS: u64 = 60 * SECOND;
/// The longest a text may take to be delivered, a call to ring, to be answered and to be cleared.
const ANSWERS: u64 = 20 * SECOND;
/// Who sends the text and calls: a number of the range kept for fiction.
const PEER: &str = "+15555550123";

/// Makes the profile of `r`'s die in the cache and puts it beside the die, in place of an earlier one.
///
/// # Errors
/// Why there is none: a procedure whose images bring none, no die, a session that went another way, a profile that does
/// not [`check`], or the cache's reason. The file is then gone, and the image is published without it.
pub fn make(r: &BuildRecipe, host: &dyn Host) -> Result<Vec<u8>, String> {
    let at = profile_path(&r.build);
    host.remove(&at);
    if !brings_profile(r.procedure.0) {
        return Err(format!("{}: its images bring none", r.procedure.0));
    }
    let image = image(r, host).ok_or("no die in the cache")?;
    let met = session(r, &image)?;
    let media: Vec<&[u8]> = image.iter().map(Vec::as_slice).collect();
    let profile = plain_profile(r.board, &media, &met).ok_or("the session's profile does not read")?;
    check(r.board, &media, &profile)?;
    host.write(&at, &profile)
        .map_err(|e| format!("cannot write {at}: {e}"))?;
    Ok(profile)
}

/// The slots of `board`'s media the factory lays beside the main one, as a session takes them (`ape.nand`), in the
/// board's order.
fn beside(board: &'static Board) -> impl Iterator<Item = String> {
    board.nodes.iter().copied().flat_map(|n| {
        let laid = ngfxe_desc::media::of(n).filter(|m| m.source == MediaSource::Laid);
        laid.map(|m| format!("{}.{}", n.id, m.name))
    })
}

/// The finished die of `r` in the cache with its other media, in the board's order; `None` where one is missing.
#[must_use]
pub fn image(r: &BuildRecipe, host: &dyn Host) -> Option<Vec<Vec<u8>>> {
    let others = beside(r.board).map(|slot| medium_path(&r.build, &slot));
    std::iter::once(die_path(&r.build))
        .chain(others)
        .map(|p| host.read(&p))
        .collect()
}

/// Whether `profile` is one an image of `board` with these `media` may bring (the die, then the others in the board's
/// order): whole, of this firmware, in the plain form byte for byte, and without a run of the media's bytes.
///
/// # Errors
/// What it is not.
pub fn check(board: &Board, media: &[&[u8]], profile: &[u8]) -> Result<(), String> {
    let plain = plain_profile(board, media, profile).ok_or("not a whole profile of this firmware")?;
    if plain != profile {
        return Err("the profile is not in the plain form".to_owned());
    }
    match media.iter().find_map(|m| shared_run(profile, m)) {
        None => Ok(()),
        Some((at, _)) => Err(format!("the profile's {RUN} bytes at {at} are the die's too")),
    }
}

/// The length of a run of bytes that would be the firmware's own, and the different values it must have to count: the
/// entries' zeros with a small number or two between them are in every image too. The two phones' profiles share no run
/// with their dies that has more than three \[C:run\].
const RUN: usize = 16;
/// See [`RUN`].
const VALUES: usize = 4;

/// The first run of [`RUN`] bytes with [`VALUES`] different values that `die` has and `profile` too: where it stands in
/// each.
fn shared_run(profile: &[u8], die: &[u8]) -> Option<(usize, usize)> {
    let runs = |bytes: &'_ [u8]| -> Vec<u128> {
        let mut at = 0u128;
        let all = bytes.iter().enumerate().map(|(i, &b)| {
            at = at << 8 | u128::from(b);
            (i + 1 >= RUN).then_some(at)
        });
        all.flatten().collect()
    };
    let values = |run: u128| run.to_be_bytes().into_iter().collect::<BTreeSet<u8>>().len();
    let of_profile = runs(profile);
    let told: BTreeSet<u128> = of_profile.iter().copied().filter(|&r| values(r) >= VALUES).collect();
    // most of the die's runs are told apart by their last two bytes
    let mut ends = vec![false; 1 << 16];
    for &r in &told {
        ends[usize::from(r as u16)] = true;
    }
    let mut now = 0u128;
    for (i, &b) in die.iter().enumerate() {
        now = now << 8 | u128::from(b);
        if ends[usize::from(now as u16)] && i + 1 >= RUN && told.contains(&now) {
            return Some((of_profile.iter().position(|&r| r == now)?, i + 1 - RUN));
        }
    }
    None
}

/// The profile of the session on `image` ([`image`]) that does what `r`'s rule writes down, or that [`runs`] is.
fn session(r: &BuildRecipe, image: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath::from(dct4::names::FINAL)));
    // a new phone's options in the apps: their card (the default), the cell with its GPRS, the DSP's own code
    o.net.cell.gprs = true;
    o.machine.dsp = DspChoice::Lle;
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: image.first().cloned().map(Ok),
        media: beside(r.board)
            .map(MediaSlot)
            .zip(image.iter().skip(1).cloned().map(Ok))
            .collect(),
        builtin_signatures: false,
        ..SessionInputs::default()
    };
    let mut s = Session::open_app(o, inputs).map_err(|e| format!("the session refused: {e}"))?;
    if s.machine_hz() != dct4::MACHINE_HZ {
        return Err(format!("the board's clock is {} Hz, not 26 MHz", s.machine_hz()));
    }
    if r.first_use.is_empty() {
        runs(&mut s)?;
    } else {
        uses(&mut s, r)?;
    }
    s.xlat_profile()
        .filter(|b| !b.is_empty())
        .ok_or_else(|| "no translator ran".to_owned())
}

/// The session: the start, a text, a call taken and ended, the menu.
fn runs(s: &mut Session) -> Result<(), String> {
    while !s.status().network.registered {
        if s.steps() >= REGISTERS {
            return Err("the phone did not register".to_owned());
        }
        on(s, SECOND / 2)?;
    }
    on(s, 27 * SECOND)?;
    s.command(Command::SmsIn {
        from: PEER.to_owned(),
        text: "Hello".to_owned(),
    });
    heard(s, "NET  sms delivered to the phone")?;
    on(s, 5 * SECOND)?;
    s.command(Command::CallIn { from: PEER.to_owned() });
    heard(s, "NET  the phone rings")?;
    on(s, 8 * SECOND)?;
    press(s, "send", 0)?;
    heard(s, "NET  the phone answers")?;
    on(s, 5 * SECOND)?;
    press(s, "end", 0)?;
    heard(s, "NET  call cleared by the phone")?;
    on(s, 5 * SECOND)?;
    press(s, "rsk", 2 * SECOND)?;
    press(s, "menu", 3 * SECOND)?;
    for key in ["right", "down", "left", "up"] {
        press(s, key, SECOND)?;
    }
    press(s, "rsk", 2 * SECOND)
}

/// The phone's milliseconds, in steps.
const MS: u64 = SECOND / 1_000;
/// How long a touch stays down.
const TOUCHED: u64 = 120 * MS;
/// The places of a pen drawn within a second, and how far apart they are.
const DRAWN: u16 = 62;
const PLACE: u64 = 16 * MS;
/// How long the session goes on after the last thing done.
const AFTER: u64 = 15 * SECOND;

/// The session of a phone whose rule writes down what a person does ([`BuildRecipe::first_use`]).
fn uses(s: &mut Session, r: &BuildRecipe) -> Result<(), String> {
    for (at, c) in done(r.board, s.keypad(), r.first_use)? {
        let wait = at.saturating_sub(s.steps());
        if wait > 0 {
            on(s, wait)?;
        }
        s.command(c);
    }
    on(s, AFTER)
}

/// What `list` does to a phone of `board` with these keys, each part at its step.
fn done(board: &Board, pad: Option<&ngfxe_desc::Keypad>, list: &[FirstUse]) -> Result<Vec<(u64, Command)>, String> {
    let mut out = Vec::new();
    for u in list {
        let at = u64::from(u.at_ms) * MS;
        let touch = |x, y, down| {
            let display = DisplayId(board.touch_display().ok_or("no touch screen")?);
            Ok::<_, String>(Command::Pointer { display, x, y, down })
        };
        match u.what {
            UseOf::Key(name, ms) => {
                let key = pad.and_then(|p| p.keys.iter().position(|k| k.name == name));
                let key = KeyId(key.ok_or_else(|| format!("no key {name}"))? as u16);
                out.push((at, Command::Key { key, down: true }));
                out.push((at + u64::from(ms) * MS, Command::Key { key, down: false }));
            }
            UseOf::Touch(x, y) => {
                out.push((at, touch(x, y, true)?));
                out.push((at + TOUCHED, touch(x, y, false)?));
            }
            UseOf::Draw { x, y, to } => {
                let row =
                    |i: u16| (i32::from(y) + (i32::from(to) - i32::from(y)) * i32::from(i) / i32::from(DRAWN)) as u16;
                for i in 0..=DRAWN {
                    out.push((at + u64::from(i) * PLACE, touch(x, row(i), true)?));
                }
                out.push((at + u64::from(DRAWN + 1) * PLACE, touch(x, to, false)?));
            }
            UseOf::Pose(id) => {
                let (_, p) = ngfxe_desc::pose::find(board.poses, id).ok_or_else(|| format!("no position {id}"))?;
                out.push((at, Command::Pose(PoseId(p.id.to_owned()))));
            }
        }
    }
    out.sort_by_key(|(at, _)| *at);
    Ok(out)
}

/// Runs `s` for `steps`, which nothing may stop.
fn on(s: &mut Session, steps: u64) -> Result<(), String> {
    match s.run(GuestDuration::Steps(steps)) {
        RunStop::Budget => Ok(()),
        stop => Err(format!("the run stopped at step {}: {stop:?}", s.steps())),
    }
}

/// Presses the key `name` for a tenth of a second, then runs `after` steps.
fn press(s: &mut Session, name: &str, after: u64) -> Result<(), String> {
    let keys = s.keypad().ok_or("no keypad")?.keys;
    let key = keys.iter().position(|k| k.name == name);
    let key = KeyId(key.ok_or_else(|| format!("no key {name}"))? as u16);
    s.command(Command::Key { key, down: true });
    on(s, SECOND / 10)?;
    s.command(Command::Key { key, down: false });
    on(s, after)
}

/// Runs `s` until the network says a line that begins with `line`.
fn heard(s: &mut Session, line: &str) -> Result<(), String> {
    let by = s.steps() + ANSWERS;
    let mut events = Vec::new();
    loop {
        events.clear();
        s.drain_events(&mut events);
        let said = |e: &Event| matches!(e, Event::Net(n) if n.line.text.starts_with(line));
        if events.iter().any(said) {
            return Ok(());
        }
        if s.steps() >= by {
            return Err(format!("the network did not say \"{line}\""));
        }
        on(s, SECOND / 10)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of the die's bytes is found where it stands; small numbers and zeros, which any image has, are none.
    #[test]
    fn a_run_of_the_die_s_bytes_is_found() {
        let die: Vec<u8> = (0..4096u32)
            .map(|i| (i.wrapping_mul(0x9E37_79B9) >> 24) as u8)
            .collect();
        let mut profile = vec![0u8; 256];
        assert_eq!(shared_run(&profile, &die), None);
        profile[100..100 + RUN].copy_from_slice(&die[1000..1000 + RUN]);
        assert_eq!(shared_run(&profile, &die), Some((100, 1000)));
        profile[100] ^= 1;
        assert_eq!(shared_run(&profile, &die), None, "a byte short");
        // the die has the entries' own small numbers as well: three different values are none, four are a run
        for (last, found) in [(8, None), (9, Some((0, die.len())))] {
            let small = [0u8, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 7, 0, 0, 0, last];
            let with = [&die[..], &small[..]].concat();
            assert_eq!(shared_run(&small, &with), found, "the last number {last}");
        }
    }

    /// Bytes that are no profile of the firmware are refused, whatever else they are and whatever the board.
    #[test]
    fn what_is_no_profile_is_refused() {
        let die = vec![0x5Au8; 0x2_0000];
        for board in ngfxe_catalogue::CATALOGUE.boards() {
            for media in [&[&die[..]][..], &[&die, &die]] {
                assert!(check(board, media, b"").is_err(), "{}", board.id);
                assert!(check(board, media, &die[..64]).is_err(), "{}", board.id);
            }
        }
    }

    /// What a rule writes down is done to its phone: every key, place and position it names is the board's, each thing
    /// is over before the next, and nothing comes twice at a step but a pen's.
    #[test]
    fn what_a_person_does_first_is_the_board_s() {
        for (product, build) in ngfxe_catalogue::CATALOGUE.builds() {
            let Some((pins, (_, rule))) = build.pins.zip(product.package_of(build)) else {
                continue;
            };
            let list = rule.first_use();
            let all = done(pins.board, ngfxe_catalogue::face::keypad(pins.board), list).expect(build.id);
            assert_eq!(all.is_empty(), list.is_empty(), "{}", build.id);
            let ends: Vec<u64> = list
                .iter()
                .map(|u| {
                    let one = std::slice::from_ref(u);
                    let one = done(pins.board, ngfxe_catalogue::face::keypad(pins.board), one).expect(build.id);
                    one.last().expect("something").0
                })
                .collect();
            for (u, end) in list.iter().skip(1).zip(ends) {
                assert!(end < u64::from(u.at_ms) * MS, "{}: {u:?}", build.id);
            }
        }
    }
}
