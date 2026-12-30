// SPDX-License-Identifier: MPL-2.0

//! A phone started over the desktop's folders: the plan both hosts make (`ngfxe_app_shell::launch`, through the shell's
//! `native::launch`), the snapshot a restart takes and the die it restores onto, the folder's files, the session's
//! inputs (`native::inputs`), and the session opened on the core's thread.

use std::path::{Path, PathBuf};

use crate::native::inputs;
use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::content::Via;
use ngfxe_app_model::folder;
use ngfxe_app_model::options::{KEEP_SOUNDS_DESKTOP, PhoneOptions, SimChoice, computer_time};
use ngfxe_app_proto::library::{PhoneLeft, RestartFrom};
use ngfxe_app_proto::protocol::{DspMode, Event};
use ngfxe_app_shell::cards::{self, RowKey};
use ngfxe_app_shell::native::folders::{PhoneDir, write_atomic};
use ngfxe_app_shell::native::library;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::ImageSource;
use ngfxe_hostlink::frontend::inputs::refused;

use super::kept_images::{self, FromImage};
use super::{Core, KEEPER_WAIT, Pace, slash};
use super::{left, phones};
use crate::driver;
use crate::dsp;
use crate::kept::DieFrom;
use ngfxe_app_shell::kept;
use ngfxe_app_shell::launch as plan;
use ngfxe_app_shell::native::launch;
use ngfxe_app_shell::resume::{self, Unusable};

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

/// The phone's mailbox its folder keeps (`folder::MAILBOX_DIR`).
fn kept_mailbox(dir: &PhoneDir) -> Option<ngfxe_emu_proto::payload::Mailbox> {
    let at = dir.path.join(folder::MAILBOX_DIR);
    ngfxe_app_model::mailbox::read(|name| std::fs::read(at.join(name)).ok())
}

/// The file of `own` (the SIM card's contents, the memory card) beside the kept die `die` made sure of before a start: nothing to
/// say, or that it held none and was moved aside.
///
/// # Errors
/// What the start is refused with: it is there and does not read, or does not move.
fn card_ready(die: &Path, own: &crate::kept::Own) -> Result<Option<Notice>, String> {
    use ngfxe_emu_session::open::media::beside;
    use ngfxe_host::files::{ReadError, read_again, set_aside};
    let at = beside(&die.display().to_string(), own.slot);
    match read_again(&at, None) {
        Err(ReadError::Missing) => return Ok(None),
        Ok(b) if (own.holds)(&b) => return Ok(None),
        Ok(_) => {}
        Err(_) => return Err(own.unread.to_owned()),
    }
    let aside = set_aside(Path::new(&at)).map_err(|_| own.unread.to_owned())?;
    let name = aside.file_name().unwrap_or_default().to_string_lossy();
    Ok(Some((own.aside)(&name)))
}

/// The cards in `dir` as they were before a start from a snapshot changed them (`card`), where the phone did not start.
fn card_back(dir: &PhoneDir, card: &crate::kept::CardAtStart) {
    if card.put.is_some() {
        let _ = std::fs::remove_file(dir.card());
    }
    if card.take_out {
        let _ = dir.move_cards(&[folder::CardStep::PutBack], None);
    }
}

impl Core {
    /// Starts a row's phone (the web core's `library::power_on` over the desktop's folders, by the shell's rules:
    /// `ngfxe_app_shell::native::launch`).
    pub(super) fn open(
        &mut self,
        key: &str,
        options: PhoneOptions,
        from: RestartFrom,
        web_dsp: DspMode,
        start: (Option<bool>, Option<PhoneLeft>),
    ) {
        self.open_from(key, options, from, web_dsp, start, None);
    }

    /// [`Core::open`]; `again`: it was to go on from the moment it was left in, which its session refused.
    #[allow(
        clippy::large_stack_frames,
        reason = "the frame as an unoptimised build lays it out (the options and the inputs are boxed), on the core \
                  thread's own 8 MiB stack"
    )]
    fn open_from(
        &mut self,
        key: &str,
        options: PhoneOptions,
        from: RestartFrom,
        web_dsp: DspMode,
        (fast, left): (Option<bool>, Option<PhoneLeft>),
        again: Option<Unusable>,
    ) {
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
        let sim = (o.sim != SimChoice::None).then_some(&crate::kept::SIM_CARD);
        for own in sim
            .into_iter()
            .chain([&crate::kept::MEMORY_CARD])
            .filter(|_| o.keep_state)
        {
            match card_ready(&dir.die(), own) {
                Ok(None) => {}
                Ok(Some(n)) => self.notice(n),
                Err(why) => return self.refuse(vec![why]),
            }
        }
        let mut l = match launch::plan(&img, &o, &dir) {
            Ok(l) => l,
            Err(why) => return self.refuse(vec![why]),
        };
        // the network's time: the computer's clock and zone as the phone starts, in the session's options (so its
        // replay log holds them)
        let (offset, dst) = ngfxe_host::local::zone();
        let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap_or(0);
        l.options.net.cell.time = computer_time(now, offset, dst);
        // what the phone was made as, where today's defaults differ, and what its image came without
        let mut without = None;
        if is_phone && let Some(r) = phones::record_of(&dir) {
            let resolved = img.machine.as_ref().map_or("", |m| m.board_id.as_str());
            ngfxe_app_shell::pins::apply(&r, &mut l.options, resolved);
            without = Some(r.without);
        }
        // the page's DSP (the launcher's choice): the session's machine option, never the phone's `options.toml`
        l.options.machine.dsp = dsp_choice.clone();
        let wanted = left::Wanted {
            dir: &dir,
            img: &img,
            options: resume::options_of(&l.options),
            keeps: o.keep_state,
            sim: sim.is_some(),
        };
        // the moment the phone was left in, where it is asked for and nothing was saved since (`ngfxe_app_shell::resume`)
        let mut resumed = None;
        let mut why_not = again;
        let snap = match from {
            RestartFrom::Kept => None,
            RestartFrom::Resume => match self.left(&wanted) {
                Ok(l) => {
                    resumed = Some(l);
                    Some(dir.left())
                }
                Err(why) => {
                    self.starts_again(&why);
                    why_not = Some(why);
                    None
                }
            },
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
        if resumed.is_none() {
            self.left_gone(&dir);
        }
        // what the options asked for that this phone's board cannot honour: left out, and said
        for note in core::mem::take(&mut l.notes) {
            self.notice(Notice::info(note));
        }
        // no image of the library gives way from here until the phone runs (`super::kept_images`)
        let keeps = std::sync::Arc::clone(&self.images.kept);
        let mut from_image = keeps.running_from();
        *from_image = None;
        // a session that restores a snapshot onto a whole die opens from a copy of it, as one from the kept die does
        let mut whole_start = false;
        if let Some(s) = &snap {
            // a snapshot restores only onto the die its session started from: the start die whose hash it names (any of
            // the phone's snapshots, `ngfxe_app_shell::startdie`), else the last session's copy of its kept die, else
            // the image
            let image = img.path.display().to_string();
            let named = match &resumed {
                Some(l) => Some(l.from.clone()),
                None => phones::snapshot_named(&dir, s, &img.path),
            }
            .map(|p| p.display().to_string());
            // none here is that die: said now, before anything of the phone changes
            if named.is_none() && img.whole_die && phones::start_of(s).is_some() {
                return self.refuse(vec![ngfxe_app_shell::startdie::SNAPSHOT_WITHOUT_IMAGE.to_owned()]);
            }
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
        // a replay's copy is read from its packed copy beside the name (`launch::read_from`)
        let bytes = match resumed.as_mut().and_then(|l| l.die.take()) {
            Some(b) => b,
            None => match launch::read_from(&l.from) {
                Ok(b) => b,
                Err(e) => return self.refuse(vec![format!("cannot read {}: {e}", l.from.display())]),
            },
        };
        // a phone that starts with its folder's memory has its first moment without a save before it
        let held = (self.moments_every.is_some() && l.from_kept_die && snap.is_none())
            .then(|| left::held_with(&dir, &bytes, wanted.sim))
            .flatten();
        let moment = self.moments(&wanted, held, resumed.as_ref(), why_not.as_ref());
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
        // the newest replays kept, and any older one whose start (its die, and its card) a kept snapshot was taken on
        let mut starts: Vec<_> = snapshots_of(&dir).iter().filter_map(|s| phones::start_of(s)).collect();
        starts.extend(resumed.as_ref().map(|l| l.start));
        let replay_dir = launch::next_replay(&dir, &starts);
        // the images kept for snapshots deleted since
        kept_images::sweep_now(&dir);
        // a session from the kept die opens from the replay's copy of it, so its log names a file that stays; so does
        // one from a snapshot, so the snapshots taken in it find their die (`ngfxe_app_shell::startdie`). The copy is
        // kept packed beside the name the log gives, with its hash (`launch::keep_start`)
        let card = img.whole_die && dir.card().is_file();
        if plan::copies_start(l.from_kept_die, snap.is_some(), whole_start, card) {
            let copy = replay_dir.join(folder::START_DIE);
            if launch::keep_start_from(&copy, &l.from, &bytes).is_ok() {
                options.media.image = Some(ImageSource::Flash(HostPath(copy.display().to_string())));
            }
        }
        // a session that opens from the library's image itself: an image that goes while it runs is kept for its
        // snapshots
        let from_library =
            matches!(&options.media.image, Some(ImageSource::Flash(p)) if Path::new(p.as_str()) == img.path).then(
                || FromImage {
                    dir: dir.path.clone(),
                    image: img.path.clone(),
                    gone: false,
                },
            );
        // LLE mode's DSP translator warm start (as the web core keeps it, for every phone): the profiles kept for the
        // phone (its folder's, its DSP program's, its factory's beside its image) go to the session, and the
        // translator's is kept again in the first two
        let xlat = inputs::xlat_profiles(&options, &dir, &self.roots, &img.path, &bytes);
        let mut inputs = Box::new(inputs::host_inputs(&options, bytes));
        // the SIM card and a die's other media from beside the die it starts from, where it opens from a copy of it
        inputs::media_from(
            &mut inputs,
            &options,
            &l.from,
            snap.is_none().then(|| dir.card()).as_deref(),
            l.from_kept_die,
            &self.me,
        );
        // a medium that is not there is laid erased where the phone never had it; lost, the start is refused
        let from = match (&snap, l.from_kept_die) {
            (Some(_), _) => DieFrom::Snapshot,
            (None, true) => DieFrom::Kept {
                image: Path::new(&img.path) != dir.die(),
            },
            (None, false) => DieFrom::Image {
                without: without.as_deref(),
            },
        };
        let starts = ngfxe_app_shell::phones::starts_from(&cards::board_of(&o, Some(&img)));
        if let Err(why) = crate::kept::lay_missing(&mut inputs, &starts, from) {
            return self.refuse(vec![why]);
        }
        // the replays' cards no folder names any more, now that this start's names its own
        launch::sweep_cards(&dir);
        let mut cardless = false;
        if let Some(s) = &snap {
            options.snapshots.restore = Some(HostPath(s.display().to_string()));
            inputs.restore = Some(match resumed.as_mut() {
                Some(l) => Ok(std::mem::take(&mut l.snapshot)),
                None => {
                    std::fs::read(s).map_err(|e| refused(BlobKind::Restore, &s.display().to_string(), &e.to_string()))
                }
            });
            cardless = crate::kept::without_its_card(&inputs);
        }
        // the card in the phone's folder, where the snapshot has another
        let mut card = crate::kept::CardAtStart::default();
        if o.keep_state && snap.is_some() {
            let now = std::fs::read(dir.card()).ok();
            card = match crate::kept::card_at_start(&inputs, now.as_deref(), dir.card_out().exists()) {
                Ok(c) => c,
                Err(why) => return self.refuse(vec![why.to_owned()]),
            };
            // the card that is in kept first; nothing goes over it
            let said =
                |why: String| format!("The phone's memory card can't be moved now ({why}): try again in a moment");
            if card.take_out
                && let Err(why) = dir.move_cards(&[folder::CardStep::TakeOut], None)
            {
                return self.refuse(vec![said(why)]);
            }
            if let Some(b) = &card.put
                && let Err(why) = write_atomic(&dir.card(), b)
            {
                card_back(&dir, &card);
                return self.refuse(vec![said(why)]);
            }
        }
        let xlat_profiles: Vec<(String, u32)> = xlat.kept.iter().map(|(p, n)| (slash(p), *n)).collect();
        inputs.dsp_xlat_profile = xlat.warm;
        // the translators' store kept for this phone and build: taken, and written again as it grows
        let xlat_store = inputs::xlat_store(&self.roots, &dir, &mut inputs, self.build());
        // the PC tools' links open once the phone runs
        let ports = driver::Ports::take(&mut options, Vec::new());
        // the face, with the installed skin packages that fit its board listed too (both hosts' rule)
        let face = ngfxe_app_shell::library::face_with_installed(&img, &self.skins.packages);
        // its board: its skins fitted again when the library changes while it runs
        self.running_board = img.machine.as_ref().map(|m| m.board_id.clone());
        // the key map as stored, checked against this phone's keys
        let text = self.keys.text();
        self.use_keymap(text, Some(&face.targets()));
        let map = self.keys.map();
        let snapshots: Vec<String> = snapshots_of(&dir).iter().map(|p| slash(p)).collect();
        let launch = Box::new(driver::Launch {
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
            xlat_store,
            moment,
            plugs: l.plugs,
            sensors: l.sensors,
            left,
            takes,
            sounds_kept: o.sounds_kept_at(KEEP_SOUNDS_DESKTOP),
            buzzer: o.buzzer,
            ota: kept_suites(&dir),
            mailbox: kept_mailbox(&dir),
            fast_start: face.abilities.starts_fast(fast).then(|| {
                let now = i64::try_from(ngfxe_app_shell::native::folders::unix_now()).unwrap_or(0);
                let kept = std::fs::read(dir.rtc()).ok().filter(|_| o.keep_state);
                kept.and_then(|b| ngfxe_host::rtc::parse(&b).ok())
                    .map_or(0, |s| ngfxe_host::rtc::ahead(&s, now))
            }),
            ports,
        });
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
                    let _ = write_atomic(&dir.path.join(kept::FILE), p.kept_record().as_bytes());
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
                p.audio_adaptive(ngfxe_app_shell::native::audiofile::read_adaptive(&self.roots.config));
                p.audio_floor(self.floor_ms);
                // this computer's camera and microphone asked for on demand: the phone's use of them watched
                p.watch_uses(o.asks());
                self.phone = Some(Box::new(p));
                *from_image = from_library;
                self.services.pc = None;
                self.pc_there();
                // the way its install queue sends new items: its kept Send by
                self.services.send_by = Via::named(&o.send_by);
                // the host's camera and microphone chosen before start: the phone sees and hears them from the
                // beginning
                self.live_open();
                self.files_reopened();
                self.pace = Pace::Run;
                if let Some(n) = card.said.take() {
                    self.notice(n);
                }
                if card.moves() {
                    self.cards_again(&dir);
                }
            }
            Err(e) => {
                self.running.store(false, std::sync::atomic::Ordering::Relaxed);
                let _ = self.services.keeper.flush(KEEPER_WAIT);
                card_back(&dir, &card);
                if resumed.is_some() {
                    // it starts from its kept memory then, as it would without the moment
                    let why = Unusable::Refused(e.lines.join("; "));
                    self.starts_again(&why);
                    drop(from_image);
                    return self.open_from(key, o, RestartFrom::Kept, web_dsp, (fast, left), Some(why));
                }
                // another version's snapshot: the memory in it is offered as a phone of its own
                let file = snap.as_deref().filter(|_| e.taken_by.is_some());
                let memory = file.and_then(|s| phones::memory_in(&dir, s, &img.path, o.sim).ok());
                let file = file.map(slash).unwrap_or_default();
                let key = cards::phone_key(&dir.slug());
                let e = crate::kept::said_of_card(e, cardless);
                self.not_opened(crate::snapshot_memory::refused(e, &key, &file, memory));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A card's file before a start: none is a new card, or none in; one that holds a card is left; one that does not is moved
    /// aside, over none moved before, and said; one that is there and does not read refuses the start and stays as it is.
    #[test]
    fn a_card_s_file_is_never_taken_for_none() {
        let memory = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap().to_file();
        let mut cut = memory.clone();
        cut.pop();
        for (own, good, bad) in [
            (
                &crate::kept::SIM_CARD,
                b"NGSC".to_vec(),
                [b"NGSCabc".to_vec(), Vec::new()],
            ),
            (&crate::kept::MEMORY_CARD, memory, [cut, Vec::new()]),
        ] {
            let scratch = TempDir::new("native-card").unwrap();
            let die = scratch.path().join("die.nor");
            let at = scratch.path().join(format!("die.{}", own.slot));
            assert!(card_ready(&die, own).unwrap().is_none());
            ngfxe_host::files::write(&at.display().to_string(), &good).unwrap();
            assert!(card_ready(&die, own).unwrap().is_none() && at.exists());
            // of a later ngfxe or damaged, then empty
            for (bytes, name) in bad.iter().zip(["bad", "bad2"]) {
                let name = format!("die.{}.{name}", own.slot);
                ngfxe_host::files::write(&at.display().to_string(), bytes).unwrap();
                let said = card_ready(&die, own).unwrap().expect("said");
                assert!(
                    said.error && said.text.ends_with(&format!("as {name}.")),
                    "{}",
                    said.text
                );
                assert!(!at.exists());
                assert_eq!(&std::fs::read(scratch.path().join(name)).unwrap(), bytes);
            }
            // a folder there stands for a file no program opens
            std::fs::create_dir(&at).unwrap();
            assert_eq!(card_ready(&die, own).unwrap_err(), own.unread);
            assert!(at.is_dir());
        }
    }
}
