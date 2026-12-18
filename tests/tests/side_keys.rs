// SPDX-License-Identifier: MPL-2.0

//! The 3220's Left and Right keys, each on one port line off the keypad matrix: Left grounds UIF port 1's line 5,
//! Right port 0's line 0. 06.22's keypad handler sets such a key's edge bit on the press and clears it on the
//! release, so the release must interrupt too and the acknowledge must clear the key's latch (the UPP node's build).
//!
//! Firmware trials (the default tier) on the RH-37's die, skipped without it.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::{GuestDuration, RunStop, Session};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::SideKeys;
use ngfxe_tests::{With, die, fail, session};

/// A build with its measured key walks (its row in `ngfxe_tests::builds::upp`).
type Build = With<SideKeys>;

/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// How long after the last release the keypad's interrupt must stay quiet.
const QUIET: u64 = 300_000_000;

/// A session on the build's die as an app opens one, on LLE (the RH-37's only choice), with the network sending no
/// time: the walks were measured on a clock never set, where Right's first press shows "Set time and date first".
fn open(b: Build) -> Result<Session, Failed> {
    let path = die(b.name).ok_or_else(|| fail("the die vanished"))?;
    session::open(&path, |o, _| {
        o.machine.dsp = DspChoice::Lle;
        o.run.interactive = true;
        o.net.cell.time.on = false;
    })
}

/// Runs the session to step `to`.
fn run_to(s: &mut Session, to: u64) -> Result<(), Failed> {
    while s.steps() < to {
        match s.run(GuestDuration::Steps(to - s.steps())) {
            RunStop::Budget => {}
            other => return Err(fail(format!("the session stopped at step {}: {other:?}", s.steps()))),
        }
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
    }
    Ok(())
}

/// The main display's picture, hashed: whole, or its bottom 16 rows (the soft keys').
fn screen(s: &Session, softkeys: bool) -> u64 {
    s.frames().first().map_or(0, |f| {
        let from = if softkeys {
            usize::from(f.height).saturating_sub(16) * usize::from(f.width) * 3
        } else {
            0
        };
        fnv1a64_of(f.rgb.get(from..).unwrap_or(&[]))
    })
}

/// Key `name` of the board's set.
fn key(s: &Session, name: &str) -> Result<KeyId, Failed> {
    let pad = s.keypad().ok_or_else(|| fail("the board has no keypad"))?;
    ngfxe_emu_script::keys::id_of(pad, name).ok_or_else(|| fail(format!("the keypad has no {name}")))
}

/// `name` pressed at step `at` and released [`HOLD`] steps later.
fn press(s: &mut Session, name: &str, at: u64) -> Result<(), Failed> {
    run_to(s, at)?;
    let k = key(s, name)?;
    s.command(Command::Key { key: k, down: true });
    run_to(s, at + HOLD)?;
    s.command(Command::Key { key: k, down: false });
    Ok(())
}

/// The keypad's interrupts the UIF raised in the whole run, from the report's `uif keypad` line.
fn keypad_irqs(build: &str, s: Session) -> Result<u64, Failed> {
    let f = s.finish();
    let line = f
        .report
        .sections
        .iter()
        .flat_map(|sec| sec.lines.iter())
        .map(|l| l.text.as_str())
        .find(|t| t.starts_with("uif") && t.contains(" keypad "))
        .ok_or_else(|| fail("the report has no `uif keypad` line"))?;
    let n = line
        .split_whitespace()
        .find_map(|w| w.strip_prefix("irq-0x40D="))
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| fail(format!("no interrupt count in {line:?}")))?;
    say(&format!("{build}: {line}"));
    Ok(n)
}

/// Checks the idle screen as recorded; returns its soft keys' hash.
fn idle(b: Build, s: &mut Session, c: &mut Checks) -> Result<u64, Failed> {
    run_to(s, b.idle_at)?;
    let got = screen(s, false);
    say(&format!(
        "{}: the idle screen's FNV-1a 64 at step {}: {got:016X}",
        b.name, b.idle_at
    ));
    c.eq("the idle screen as recorded", got, b.idle_fnv)?;
    Ok(screen(s, true))
}

/// Right three times at the idle screen, each press acting (the clock's "Set time and date first" note, the time with
/// the hours selected, the minutes), each screen as recorded; the keypad's interrupt is raised exactly twice a press
/// (fall and rise) and not again for [`QUIET`] steps after.
fn right(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let mut s = open(b)?;
    idle(b, &mut s, c)?;
    for (k, &at) in b.right.iter().enumerate() {
        press(&mut s, "right", at)?;
        if let Some(&(look, want)) = k.checked_sub(1).and_then(|i| b.right_looks.get(i)) {
            run_to(&mut s, look)?;
            let got = screen(&s, false);
            say(&format!(
                "{}: Right's press {} at step {at}: the screen {got:016X} at {look}",
                b.name,
                k + 1
            ));
            c.eq(
                &format!("Right's press {} acted: the screen at step {look} as recorded", k + 1),
                got,
                want,
            )?;
        }
    }
    run_to(&mut s, b.right[2] + HOLD + QUIET)?;
    c.eq(
        "the keypad's interrupts: each press's fall and its release's rise, nothing more",
        keypad_irqs(b.name, s)?,
        2 * b.right.len() as u64,
    )
}

/// Left, End, Left: Left opens a message's editor, End goes back to the idle screen, Left opens the editor again; the
/// keypad's interrupt is raised twice a Left and once for End (a matrix key's fall), and not again for [`QUIET`] steps
/// after.
fn left(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let mut s = open(b)?;
    let idle_keys = idle(b, &mut s, c)?;
    let mut editor = Vec::new();
    for (at, name) in b.left_end_left {
        press(&mut s, name, at)?;
        let look = if name == "end" {
            b.back_at
        } else {
            b.editor_at[editor.len()]
        };
        run_to(&mut s, look)?;
        if name == "end" {
            c.eq("End: back to the idle screen", screen(&s, false), b.idle_fnv)?;
        } else {
            editor.push(screen(&s, true));
        }
    }
    say(&format!(
        "{}: the editor's soft keys after each Left: {:016X}, {:016X}",
        b.name, editor[0], editor[1]
    ));
    c.ok(
        "the first Left opened the editor: its soft keys, not the idle screen's",
        editor[0] != idle_keys,
    )?;
    c.eq("the second Left opened it as the first did", editor[1], editor[0])?;
    run_to(&mut s, b.left_end_left[2].0 + HOLD + QUIET)?;
    c.eq(
        "the keypad's interrupts: each Left's fall and rise, End's fall, nothing more",
        keypad_irqs(b.name, s)?,
        5,
    )
}

/// A leg of the trial.
type Leg = fn(Build, &mut Checks) -> Result<(), Failed>;

fn main() {
    let cases: [(&str, Leg); 2] = [
        (
            "Right three times at the idle screen, each press acting, the keypad quiet after",
            right,
        ),
        ("Left, End and Left, each acting, the keypad quiet after", left),
    ];
    let builds = ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .having(|f| f.side_keys.as_ref());
    let mut trials = Vec::new();
    for b in builds {
        for (what, f) in cases {
            let name = format!("side keys {}: {what}", b.name);
            trials.push(trial::on_die(&name, b.name, false, move |c| f(b, c)));
        }
    }
    trial::run_within_jobs(trials);
}
