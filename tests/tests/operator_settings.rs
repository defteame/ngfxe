// SPDX-License-Identifier: MPL-2.0

//! The operator's settings reach a phone by themselves once, however its first start ends, and then when they are asked
//! for (*Send all settings*): each kind of phone started as the apps start one, from a folder that keeps its memory and
//! what the phone was left with (`ngfxe_app_shell::kept`), with the start the apps plan
//! (`ngfxe_app_shell::native::launch::plan`), the DSP's own code running.
//!
//! - **A new phone switched off before they reached it.** It has registered, and the operator holds them for it.
//! - **Its next start**: they come by themselves, and the phone takes them.
//! - **The start after that**: none by themselves; asked for, they come again.
//! - **A snapshot from before they reached it**, loaded on the phone that has had them: the phone in it has not, so they
//!   come once more, and not a second time in that start.
//! - **The phone reset**: new again. **A phone kept by an older ngfxe**, whose folder doesn't say: it gets none by itself.
//!
//! The kinds come from the catalogue: of each family the first phone of each form the settings go in (the OTA settings
//! format, client provisioning, and the network's own for a phone whose form nobody measured). A phone without a browser
//! is sent none, so it has no trial. Nothing is pressed: the
//! note stands on the screen, or waits behind the questions of a first start, and the settings count as taken when the
//! phone has answered for the last of their messages. Needs each one's die in the die cache; a loud skip without it.
//! The trials of the family in the default bundle are ignored here (the row `operator-settings` runs them); the other
//! families' run with their features (the row `features-operator-settings`).

use std::path::Path;

use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_app_shell::kept;
use ngfxe_app_shell::native::folders::PhoneDir;
use ngfxe_app_shell::native::launch;
use ngfxe_desc::content::SettingsOta;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, SettingsFormat};
use ngfxe_emu_session::open::media::beside;
use ngfxe_emu_session::surface::read_whole;
use ngfxe_emu_session::{GuestDuration, RunStop};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::session::Frontend;
use ngfxe_tests::{TestBuild, fail};

/// The family whose trials the default tier's own row runs.
const DEFAULT: &str = "upp";
/// What the network says of each of the settings' messages the phone took.
const DELIVERED: &str = "NET  settings delivered to the phone";
/// The steps between two looks.
const LOOK: u64 = 1 << 20;
/// A second of the phone's time, µs.
const S: u64 = 1_000_000;
/// By when a phone has registered.
const REGISTERED_BY: u64 = 90 * S;
/// How long the settings may take from the registration: the operator waits 15 s, and 30 s more for a phone that is not
/// ready.
const TAKEN_BY: u64 = 90 * S;
/// How long nothing comes to a phone that has had them: past the operator's wait and its first retry.
const NONE_FOR: u64 = 50 * S;
/// How long the phone runs on after what it took, its memory written.
const WRITTEN: u64 = 5 * S;

/// A start of the phone in its folder.
struct Start {
    f: Frontend,
    /// The network's lines so far.
    lines: Vec<String>,
}

impl Start {
    /// The next start of the phone in `dir`, made from the image `img`, as the apps plan it; from `snapshot` where given,
    /// taken in a session that started from `on`.
    fn open(test: &str, dir: &PhoneDir, img: &PhoneImage, snapshot: Option<(&[u8], &Path)>) -> Result<Start, Failed> {
        let l = launch::plan(img, &PhoneOptions::default(), dir).map_err(fail)?;
        let from = snapshot.map_or(l.from.as_path(), |(_, on)| on);
        let mut f = Frontend::open(test, from, |o, i| {
            let image = o.media.image.take();
            *o = l.options;
            o.media.image = image;
            o.machine.dsp = DspChoice::Lle;
            o.run.interactive = true;
            // the folder's clock is not this trial's
            o.rtc.file = None;
            if let Some((s, _)) = snapshot {
                o.snapshots.restore = Some(HostPath(String::from("before.snap")));
                i.restore = Some(Ok(s.to_vec()));
            }
        });
        let mut lines = Vec::new();
        f.drain_with(|e| lines.extend(line(e)));
        Ok(Start { f, lines })
    }

    /// The phone's time, µs.
    fn now(&self) -> u64 {
        self.f.s.status().guest_us
    }

    /// Runs until `there`, for at most `within`; `what` names what is awaited. The time it took.
    fn until(&mut self, what: &str, within: u64, there: impl Fn(&Start) -> bool) -> Result<u64, Failed> {
        let from = self.now();
        while !there(self) {
            if self.now() - from >= within {
                return Err(fail(format!(
                    "{}: after {} s {what}; the network's last lines: {:#?}",
                    self.f.test,
                    within / S,
                    &self.lines[self.lines.len().saturating_sub(12)..]
                )));
            }
            self.look()?;
        }
        Ok(self.now() - from)
    }

    /// Runs for `us`.
    fn on(&mut self, us: u64) -> Result<(), Failed> {
        let to = self.now() + us;
        while self.now() < to {
            self.look()?;
        }
        Ok(())
    }

    fn look(&mut self) -> Result<(), Failed> {
        let stop = self.f.s.run(GuestDuration::Steps(LOOK));
        let Start { f, lines } = self;
        f.drain_with(|e| lines.extend(line(e)));
        match stop {
            RunStop::Budget => Ok(()),
            stop => Err(fail(format!("{}: the session stopped: {stop:?}", self.f.test))),
        }
    }

    fn registers(&mut self) -> Result<(), Failed> {
        self.until("it has not registered", REGISTERED_BY, |p| {
            p.f.s.status().network.registered
        })?;
        Ok(())
    }

    /// Runs until the phone has taken the settings the operator holds for it: the time from here.
    fn takes_them(&mut self) -> Result<u64, Failed> {
        self.until("it has not taken the operator's settings", TAKEN_BY, |p| {
            p.taken() != 0 && !p.f.s.settings_due()
        })
    }

    /// The settings' messages the phone took whole: the last part of each.
    fn taken(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.contains(DELIVERED) && last_part(l))
            .count()
    }

    /// The phone switched off: its folder keeps its memory and what is said of it, as the apps keep them together.
    fn keep(self, dir: &PhoneDir) -> Result<(), Failed> {
        let record = kept::text(self.f.s.behaviour(), self.f.s.settings_due());
        let end = self.f.s.finish();
        let die = dir.die();
        std::fs::create_dir_all(die.parent().ok_or_else(|| fail("no media folder"))?).map_err(fail)?;
        for (n, (slot, m)) in end.media.iter().enumerate() {
            let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, own)| own);
            let to = match n {
                0 => die.display().to_string(),
                _ => beside(&die.display().to_string(), own),
            };
            std::fs::write(to, read_whole(&**m).map_err(fail)?).map_err(fail)?;
        }
        std::fs::write(dir.path.join(kept::FILE), record).map_err(fail)
    }
}

/// The network's line `e` is, if it is one.
fn line(e: &Event) -> Option<String> {
    match e {
        Event::Net(n) => Some(n.line.text.clone()),
        _ => None,
    }
}

/// Whether `line` is of the last part of its message: "(message 3 of 3)".
fn last_part(line: &str) -> bool {
    line.rsplit_once("(message ")
        .and_then(|(_, n)| n.strip_suffix(')'))
        .and_then(|n| n.split_once(" of "))
        .is_some_and(|(n, of)| n == of)
}

/// A phone in its folder.
struct Phone {
    test: String,
    img: PhoneImage,
    dir: PhoneDir,
}

impl Phone {
    /// Its next start ([`Start::open`]).
    fn start(&self, snapshot: Option<(&[u8], &Path)>) -> Result<Start, Failed> {
        Start::open(&self.test, &self.dir, &self.img, snapshot)
    }

    /// New, and switched off with the settings still on their way.
    fn off_before_they_came(&self, c: &mut Checks) -> Result<(), Failed> {
        let mut p = self.start(None)?;
        p.registers()?;
        p.on(S)?;
        c.eq("taken before the operator sent them", p.taken(), 0)?;
        p.keep(&self.dir)
    }

    /// The next start: they come. What the phone took, how long after its registration, and a snapshot from just before,
    /// of the memory now copied to `memory`.
    fn they_come(&self, c: &mut Checks, memory: &Path) -> Result<(usize, u64, Vec<u8>), Failed> {
        let mut p = self.start(None)?;
        copy_memory(&self.dir, memory)?;
        p.registers()?;
        p.f.s.command(Command::SaveSnapshot);
        p.on(S)?;
        let before =
            p.f.saves
                .last()
                .map(|(_, s)| s.clone())
                .ok_or_else(|| fail("no snapshot"))?;
        c.eq("taken before the snapshot", p.taken(), 0)?;
        let came = p.takes_them()?;
        p.on(WRITTEN)?;
        let messages = p.taken();
        p.keep(&self.dir)?;
        Ok((messages, came, before))
    }

    /// The start after it has had them: none by themselves, and `all` the messages when asked for.
    fn only_when_asked_for(&self, c: &mut Checks, all: usize) -> Result<(), Failed> {
        let mut p = self.start(None)?;
        p.registers()?;
        p.on(NONE_FOR)?;
        c.eq("sent by themselves to a phone that has had them", p.taken(), 0)?;
        p.f.s.command(Command::SettingsIn {
            format: SettingsFormat::All,
        });
        p.takes_them()?;
        c.eq("taken when asked for", p.taken(), all)
    }

    /// The snapshot `before` they came, taken over the memory at `memory`, on the phone that has had them.
    fn back_to(&self, c: &mut Checks, before: &[u8], memory: &Path, messages: usize) -> Result<(), Failed> {
        let mut p = self.start(Some((before, memory)))?;
        c.ok("the start goes on from the snapshot", p.now() != 0)?;
        c.eq(
            "the phone in the snapshot has yet to get them",
            p.f.s.settings_due(),
            true,
        )?;
        p.takes_them()?;
        p.on(NONE_FOR)?;
        c.eq("taken once in a start from that snapshot", p.taken(), messages)
    }

    /// Kept by an ngfxe that didn't say whether it has had them, then reset.
    fn older_and_reset(&self, c: &mut Checks) -> Result<(), Failed> {
        std::fs::remove_file(self.dir.path.join(kept::FILE)).map_err(fail)?;
        c.eq("sent by themselves to a phone an older ngfxe kept", self.sent()?, false)?;
        self.dir.reset().map_err(fail)?;
        c.eq("sent by themselves to a phone that was reset", self.sent()?, true)
    }

    /// Whether its next start has the settings sent by themselves.
    fn sent(&self) -> Result<bool, Failed> {
        let l = launch::plan(&self.img, &PhoneOptions::default(), &self.dir).map_err(fail)?;
        Ok(l.options.net.cell.settings)
    }
}

/// The trial of the build `b` (the module's text).
fn once(c: &mut Checks, b: &TestBuild) -> Result<(), Failed> {
    let test = format!("operator_settings {}", b.id);
    let t0 = std::time::Instant::now();
    let die = ngfxe_testkit::corpus::die_or_why(b.id).map_err(fail)?;
    let mut img = PhoneImage {
        path: die.clone(),
        ..PhoneImage::default()
    };
    identify_file(&mut img, &std::fs::read(&die).map_err(fail)?);
    let scratch = TempDir::new("operator-settings").map_err(fail)?;
    let memory = scratch.path().join("start.nor");
    let phone = Phone {
        test,
        img,
        dir: PhoneDir::new(scratch.path().join("phone")),
    };
    phone.off_before_they_came(c)?;
    let (messages, came, before) = phone.they_come(c, &memory)?;
    // by itself the network sends a phone of no known form its internet settings; asked for all, the multimedia ones too
    phone.only_when_asked_for(c, messages + usize::from(form(b).is_none()))?;
    phone.back_to(c, &before, &memory, messages)?;
    phone.older_and_reset(c)?;
    say(&format!(
        "{}: {messages} message(s), {:.1} s after the registration, once by themselves, and when asked for; {:.0} s of \
         host time",
        phone.test,
        came as f64 / S as f64,
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// The memory in `dir`, the die and what lies beside it, copied to `to`.
fn copy_memory(dir: &PhoneDir, to: &Path) -> Result<(), Failed> {
    std::fs::copy(dir.die(), to).map_err(fail)?;
    for at in dir.media_beside() {
        let own = at
            .extension()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_default();
        std::fs::copy(&at, beside(&to.display().to_string(), &own)).map_err(fail)?;
    }
    Ok(())
}

/// The form the settings go to `b` in, where it is known.
fn form(b: &TestBuild) -> Option<SettingsOta> {
    b.build.content.and_then(|c| c.settings_ota.value())
}

/// The first phone of each family and form of settings, in the catalogue's order: of those with a browser, one of no
/// known form only where its product has none of a known one.
fn kinds() -> Vec<TestBuild> {
    let all: Vec<TestBuild> = ngfxe_tests::builds()
        .trialled()
        .lle()
        .iter()
        .filter(|b| b.product.abilities.browser.value() != Some(false))
        .copied()
        .collect();
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for b in &all {
        let kind = (b.family, form(b));
        let known = |x: &TestBuild| x.product.designator == b.product.designator && form(x).is_some();
        if !seen.contains(&kind) && (kind.1.is_some() || !all.iter().any(known)) {
            seen.push(kind);
            out.push(*b);
        }
    }
    out
}

fn main() {
    let trials: Vec<Trial> = kinds()
        .into_iter()
        .map(|b| {
            let name = format!(
                "{}: the operator's settings reach the {} once by themselves, and then when they are asked for",
                b.family, b.id
            );
            trial::on_die(&name, b.id, b.family == DEFAULT, move |c| once(c, &b))
        })
        .collect();
    trial::run(trials);
}
