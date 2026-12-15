// SPDX-License-Identifier: MPL-2.0

//! A phone started over the desktop's folders: the plan both hosts make (`ngfxe_app_shell::launch`, through the shell's
//! `native::launch`), the snapshot a restart takes and the die it restores onto, the folder's files, the session's
//! inputs (`native::inputs`), and the session opened on the core's thread.

use std::path::{Path, PathBuf};

use crate::native::inputs;
use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::content::Via;
use ngfxe_app_model::folder;
use ngfxe_app_model::options::{KEEP_SOUNDS_DESKTOP, PhoneOptions, SimChoice};
use ngfxe_app_proto::library::RestartFrom;
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_app_shell::cards::RowKey;
use ngfxe_app_shell::native::folders::{PhoneDir, write_atomic};
use ngfxe_app_shell::native::library;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_hostlink::frontend::inputs::refused;

use super::phones;
use super::{Core, KEEPER_WAIT, Pace, slash};
use crate::driver;
use crate::dsp;
use crate::kept::CARD_UNREAD;
use ngfxe_app_shell::kept;
use ngfxe_app_shell::launch as plan;
use ngfxe_app_shell::native::launch;

/// Deletes the oldest of a phone folder's whole sounds, leaving the newest `kept` (both hosts' rule:
/// [`driver::takes::let_go`]); returns the paths left, oldest first.
fn prune_takes(dir: &PhoneDir, kept: usize) -> Vec<String> {
    let folder = dir.path.join(driver::takes::DIR);
    let files: Vec<String> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut takes = driver::takes::takes_of(files);
    for n in driver::takes::let_go(&mut takes, kept) {
        let _ = std::fs::remove_file(folder.join(n));
    }
    takes.iter().map(|n| slash(&folder.join(n))).collect()
}

/// A phone folder's snapshots (`*.snap` in its `snapshots/`), by name.
#[inline(never)]
fn snapshots_of(dir: &PhoneDir) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.snapshots())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "snap"))
        .collect();
    v.sort();
    v
}

/// The Java apps offered over the air the phone's folder keeps (`folder::OTA_DIR`), in name order: each descriptor
/// beside its archive, within the operator's server's bounds.
fn kept_suites(dir: &PhoneDir) -> Vec<driver::KeptSuite> {
    let at = dir.path.join(folder::OTA_DIR);
    let names: Vec<String> = std::fs::read_dir(&at)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    folder::ota_suites(names.iter().map(String::as_str))
        .into_iter()
        .filter_map(|name| {
            let read = |ext: &str| std::fs::read(at.join(format!("{name}.{ext}"))).ok();
            driver::KeptSuite::read(&name, read("jad"), read("jar"))
        })
        .collect()
}

/// The card's file beside the kept die `die` made sure of before a start: nothing to say, or that it held no card and was
/// moved aside.
///
/// # Errors
/// What the start is refused with: it is there and does not read, or does not move.
fn card_ready(die: &Path) -> Result<Option<Notice>, String> {
    use ngfxe_emu_session::open::media::{SIM, beside, card};
    use ngfxe_host::files::{ReadError, read_again, set_aside};
    let at = beside(&die.display().to_string(), SIM);
    match read_again(&at, None) {
        Err(ReadError::Missing) => return Ok(None),
        Ok(b) if card(&b).is_ok() => return Ok(None),
        Ok(_) => {}
        Err(_) => return Err(CARD_UNREAD.to_owned()),
    }
    let aside = set_aside(Path::new(&at)).map_err(|_| CARD_UNREAD.to_owned())?;
    let name = aside.file_name().unwrap_or_default().to_string_lossy();
    Ok(Some(crate::kept::card_is_new(&name)))
}

impl Core {
    /// Starts a row's phone (the web core's `library::power_on` over the desktop's folders, by the shell's rules:
    /// `ngfxe_app_shell::native::launch`).
    #[allow(
        clippy::large_stack_frames,
        reason = "the frame as an unoptimised build lays it out (the options and the inputs are boxed), on the core \
                  thread's own 8 MiB stack"
    )]
    pub(super) fn open(&mut self, key: &str, options: PhoneOptions, from: RestartFrom, web_dsp: DspMode) {
        if let Some(p) = &self.phone {
            if matches!(p.state(), PhoneState::Running) {
                self.failed("A phone runs already: stop it first");
                return;
            }
            // after a failure the page starts the phone again: the failed one is let go first
            self.close();
        }
        let dsp_choice = match dsp::choice(web_dsp) {
            Ok(d) => d,
            Err(why) => return self.refuse(vec![why.to_owned()]),
        };
        let is_phone = RowKey::parse(key).is_phone();
        let row = if is_phone {
            self.phone_row(key)
        } else {
            self.found.image(key, self.windows).map(|img| {
                let dir = library::dir_of(&self.roots, key, &img);
                (img, dir)
            })
        };
        let Some((img, dir)) = row else {
            return self.refuse(vec!["That flash image is no longer in the list".to_owned()]);
        };
        // a write of its kept state that was cut short finished first, so no phone starts from two moments
        if let Err(why) = dir.finish() {
            return self.refuse(vec![format!(
                "This phone's kept state cannot be read now ({why}): try again in a moment"
            )]);
        }
        let mut o = options;
        // a phone whose die is the only copy of its firmware keeps it (a phone made from an image keeps its memory as
        // its options say)
        if is_phone && img.path == dir.die() {
            o.keep_state = true;
        }
        // a kept clock that is an empty file holds nothing (from a write cut short): it is deleted so the session
        // starts the clock fresh rather than refuse the file, as an empty die is no memory (`PhoneDir::has_die`)
        if o.keep_state && std::fs::metadata(dir.rtc()).is_ok_and(|m| m.is_file() && m.len() == 0) {
            let _ = std::fs::remove_file(dir.rtc());
        }
        // no memory of its own only where the system says there is no such file: else the phone would start from its image,
        // over it
        let none = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        if o.keep_state && std::fs::metadata(dir.die()).is_err_and(|e| !none(e)) {
            return self.refuse(vec![crate::kept::MEMORY_UNREAD.to_owned()]);
        }
        // the card's file is written with each kept state: one that holds no card is moved aside first, and one that is
        // there and does not read is no new card (a phone with no card in it never writes the file)
        if o.keep_state && o.sim != SimChoice::None {
            match card_ready(&dir.die()) {
                Ok(None) => {}
                Ok(Some(n)) => self.notice(n),
                Err(why) => return self.refuse(vec![why]),
            }
        }
        let mut l = match launch::plan(&img, &o, &dir) {
            Ok(l) => l,
            Err(why) => return self.refuse(vec![why]),
        };
        // what the phone was made as, where today's defaults differ
        if is_phone && let Some(r) = phones::record_of(&dir) {
            let resolved = img.machine.as_ref().map_or("", |m| m.board_id.as_str());
            ngfxe_app_shell::pins::apply(&r, &mut l.options, resolved);
        }
        // the page's DSP (the launcher's choice): the session's machine option, never the phone's `options.toml`
        l.options.machine.dsp = dsp_choice.clone();
        let snap = match from {
            RestartFrom::Kept => None,
            RestartFrom::Snapshot(p) => Some(PathBuf::from(p)),
            RestartFrom::NewestSnapshot => {
                let names = snapshots_of(&dir)
                    .iter()
                    .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
                    .collect();
                // the newest of the phone's own mode where there is one (an LLE phone's `snap-lle-…`)
                match plan::newest_snapshot(names, |n| dsp::snapshot_of(&dsp_choice, n)) {
                    Some(n) => Some(dir.snapshots().join(n)),
                    None => {
                        return self.refuse(vec![String::from("No snapshot yet")]);
                    }
                }
            }
        };
        // what the options asked for that this phone's board cannot honour: left out, and said
        for note in core::mem::take(&mut l.notes) {
            self.notice(Notice::info(note));
        }
        // a session that restores a snapshot onto a whole die opens from a copy of it, as one from the kept die does
        let mut whole_start = false;
        if let Some(s) = &snap {
            // a snapshot restores only onto the die its session started from: the start die whose hash it names (any of
            // the phone's snapshots, `ngfxe_app_shell::startdie`), else the last session's copy of its kept die, else
            // the image
            let image = img.path.display().to_string();
            let named = phones::snapshot_named(&dir, s, &img.path).map(|p| p.display().to_string());
            let last = launch::last_replay_start(&dir).map(|p| p.display().to_string());
            let (start, whole) = plan::snapshot_from(named.as_deref(), last.as_deref(), &image, img.whole_die);
            l.options.media.image = Some(plan::source(&start, whole));
            l.from = PathBuf::from(start);
            whole_start = whole;
        }
        // LLE mode's whole sounds (from any earlier run): the folder keeps the newest the phone keeps, as the web core
        // does
        // the desktop keeps no captured sounds until a person turns it on: off, the folder's are let go
        let takes = prune_takes(&dir, o.sounds_kept_at(KEEP_SOUNDS_DESKTOP));
        let bytes = match std::fs::read(&l.from) {
            Ok(b) => b,
            Err(e) => return self.refuse(vec![format!("cannot read {}: {e}", l.from.display())]),
        };
        // the folder: its options, its record of the image, the launcher's memory
        if !is_phone {
            let _ = std::fs::create_dir_all(&dir.path);
        }
        // refused here is refused with the phone's state: said once, by the phone (`Phone::look_kept`)
        let mut unwritten = dir.save_options(&o).err();
        if !is_phone && o.keep_state {
            unwritten = unwritten.or(dir.save_stamp(&img.stamp()).err());
        }
        self.recent.defaults = o.clone();
        if !is_phone && !img.from_cache {
            self.recent.add(key, self.windows);
        }
        self.save_recent();
        let mut options = Box::new(l.options);
        let replay_dir = launch::next_replay(&dir);
        // a session from the kept die opens from the replay's copy of it, so its log names a file that stays; so does
        // one from a snapshot, so the snapshots taken in it find their die (`ngfxe_app_shell::startdie`)
        if plan::copies_start(l.from_kept_die, snap.is_some(), whole_start) {
            let copy = replay_dir.join(folder::START_DIE);
            if write_atomic(&copy, &bytes).is_ok() {
                options.media.image = Some(ImageSource::Flash(HostPath(copy.display().to_string())));
            }
        }
        // LLE mode's DSP translator warm start (as the web core keeps it, for every phone): the profiles kept for the
        // phone (its folder's, its DSP program's, its factory's beside its image) go to the session, and the
        // translator's is kept again in the first two
        let xlat = inputs::xlat_profiles(&options, &dir, &self.roots, &img.path, &bytes);
        let mut inputs = Box::new(inputs::host_inputs(&options, bytes));
        // the SIM card and a die's other media from beside the die it starts from, where it opens from a copy of it
        inputs::media_from(&mut inputs, &options, &l.from);
        if let Some(s) = &snap {
            options.snapshots.restore = Some(HostPath(s.display().to_string()));
            inputs.restore = Some(
                std::fs::read(s).map_err(|e| refused(BlobKind::Restore, &s.display().to_string(), &e.to_string())),
            );
        }
        let xlat_profiles: Vec<(String, u32)> = xlat.kept.iter().map(|(p, n)| (slash(p), *n)).collect();
        inputs.dsp_xlat_profile = xlat.warm;
        // the PC tools' links open once the phone runs
        let ports = driver::Ports::take(&mut options, Vec::new());
        // the face, with the installed skin packages that fit its board listed too (both hosts' rule)
        let face = ngfxe_app_shell::library::face_with_installed(&img, &self.skins.packages);
        // its board: its skins fitted again when the library changes while it runs
        self.running_board = img.machine.as_ref().map(|m| m.board_id.clone());
        // the key map as stored, checked against this phone's keys
        let text = self.keys.text();
        self.use_keymap(text, Some(&face.name_refs()));
        let map = self.keys.map();
        let snapshots: Vec<String> = snapshots_of(&dir).iter().map(|p| slash(p)).collect();
        let launch = driver::Launch {
            options: *options,
            inputs: *inputs,
            face: face.clone(),
            map,
            dir: slash(&dir.path),
            keep: o.keep_state.then(|| (slash(&dir.die()), slash(&dir.rtc()))),
            as_kept: l.from_kept_die && snap.is_none(),
            replay: Some(slash(&replay_dir.join(folder::REPLAY_LOG))),
            snapshots,
            sound: o.sound,
            // an app session never keeps the person's live media (personal data)
            keep_live: false,
            xlat_profiles,
            plugs: l.plugs,
            sensors: l.sensors,
            takes,
            sounds_kept: o.sounds_kept_at(KEEP_SOUNDS_DESKTOP),
            buzzer: o.buzzer,
            ota: kept_suites(&dir),
            ports,
        };
        self.services.keeper.session(unwritten);
        self.post(&Event::Opened {
            face: Box::new(face.clone()),
            folder: dir.path.display().to_string(),
        });
        self.display_blank(Some(&face));
        if o.sound {
            self.start_audio();
        }
        // a phone is starting: a close of the shell's window asks first from now on; the page learns the phone runs
        // before `open` returns, and the close is taken after it
        self.running.store(true, std::sync::atomic::Ordering::Relaxed);
        // the host's camera, microphone and virtual PC are the phone's once it runs (`live_open`)
        let opened = self.services.open(launch);
        match opened {
            Ok(p) => {
                // its kept state is written under its machine's behaviour from now on (the web core's rule)
                if o.keep_state {
                    let _ = write_atomic(&dir.path.join(kept::FILE), kept::text(p.behaviour()).as_bytes());
                    self.behaviours.remove(&dir.slug());
                }
                // when it was last started: its record, made without a name (named from its firmware) for a phone
                // without one
                if is_phone {
                    let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap_or(0);
                    let r = ngfxe_app_shell::phones::started(phones::record_of(&dir), &img, now);
                    let _ = phones::write_record(&dir, &r);
                    if let Some(f) = self.folders.iter_mut().find(|f| f.slug == dir.slug()) {
                        f.record = Some(r);
                    }
                }
                let mut p = p;
                p.audio_queue(ngfxe_app_shell::native::audiofile::read(&self.roots.config));
                // this computer's camera and microphone asked for on demand: the phone's use of them watched
                p.watch_uses(o.asks());
                self.phone = Some(Box::new(p));
                self.services.pc = None;
                // the way its install queue sends new items: its kept Send by
                self.services.send_by = Via::named(&o.send_by);
                // the host's camera and microphone chosen before start: the phone sees and hears them from the
                // beginning
                self.live_open();
                self.files_reopened();
                self.pace = Pace::Run;
            }
            Err(lines) => {
                self.running.store(false, std::sync::atomic::Ordering::Relaxed);
                let _ = self.services.keeper.flush(KEEPER_WAIT);
                self.refuse(lines);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A card's file before a start: none is a new card; one that holds a card is left; one that does not is moved aside,
    /// over none moved before, and said; one that is there and does not read refuses the start and stays as it is.
    #[test]
    fn a_card_s_file_is_never_taken_for_none() {
        let scratch = TempDir::new("native-card").unwrap();
        let die = scratch.path().join("die.nor");
        let at = scratch.path().join("die.sim");
        assert!(card_ready(&die).unwrap().is_none());
        ngfxe_host::files::write(&at.display().to_string(), b"NGSC\x01").unwrap();
        assert!(card_ready(&die).unwrap().is_none() && at.exists());
        // of a later ngfxe, then damaged
        for (n, (bytes, name)) in [(&b"NGSC\x02abc"[..], "die.sim.bad"), (b"", "die.sim.bad2")]
            .into_iter()
            .enumerate()
        {
            ngfxe_host::files::write(&at.display().to_string(), bytes).unwrap();
            let said = card_ready(&die).unwrap().expect("said");
            assert!(
                said.error && said.text.ends_with(&format!("as {name}.")),
                "{n}: {}",
                said.text
            );
            assert!(!at.exists());
            assert_eq!(std::fs::read(scratch.path().join(name)).unwrap(), bytes);
        }
        // a folder there stands for a file no program opens
        std::fs::create_dir(&at).unwrap();
        assert_eq!(card_ready(&die).unwrap_err(), CARD_UNREAD);
        assert!(at.is_dir());
    }
}
