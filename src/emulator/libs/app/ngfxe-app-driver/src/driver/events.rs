// SPDX-License-Identifier: MPL-2.0

//! The session's events as the driver answers them: replay log records, snapshots and screenshots into the folder, the
//! rewind ring's capture, the links' bytes, a restore, the live inputs, the internet's requests, and light changes
//! (into the envelope the page's report is made of, `super::lights`).

use ngfxe_app_model::command::Notice;
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::payload::{HostPoint, InputKind, PowerKind, ShotCause, SnapshotCause, SyncReport};
use ngfxe_hostlink::Opens;
use ngfxe_hostlink::frontend::{self};

use super::host::{Host, Job, JobStore};
use super::{PageEvent, Phone, STARTING_US};
use crate::{display, dsp};

/// What the page says when the phone's software stopped itself and the phone restarted.
const RESTARTED: &str = "The phone restarted after a reset.";

/// Whether `e` is the firmware trace transport's message-port traffic ([`super::TRACE_PORTS`]) and the host leaves it
/// out of the log (`keep_ports` false: the browser's default).
fn trace_left_out(e: &Event, keep_ports: bool) -> bool {
    !keep_ports && e.trace_port().is_some_and(|p| super::TRACE_PORTS.contains(&p))
}

impl<E: Opens> Phone<E> {
    /// A multimedia message the phone sent: its parts kept in the phone's folder (`mms/<time>-<number>/`), the message
    /// shown to the page (texts; pictures, sounds and videos as `data:` URLs), and the answer naming where it went.
    fn mms_sent<H: Host>(
        &mut self,
        h: &mut H,
        id: u32,
        to: Vec<String>,
        subject: String,
        parts: Vec<ngfxe_emu_proto::payload::MmsPart>,
    ) {
        use ngfxe_app_model::mms;
        let folder = self.stamped(h, mms::SENT_DIR, "sent", &format!("-{id}"));
        let names = mms::part_names(&parts);
        let mut views = Vec::new();
        for (p, name) in parts.into_iter().zip(names) {
            let media = p
                .content_type
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            views.push(ngfxe_app_proto::protocol::MmsPartView {
                content_type: p.content_type.clone(),
                name: name.clone(),
                size: p.data.len() as u32,
                text: media
                    .starts_with("text/")
                    .then(|| String::from_utf8_lossy(&p.data).into_owned()),
                data_url: ["image/", "audio/", "video/"]
                    .iter()
                    .any(|kind| media.starts_with(kind))
                    .then(|| ngfxe_app_model::data_url::encode(&media, &p.data)),
            });
            h.job(Job::Write {
                path: format!("{folder}/{name}"),
                bytes: p.data,
            });
        }
        h.post(PageEvent::MmsSent {
            id,
            to: to.clone(),
            subject,
            folder,
            parts: views,
        });
        Self::notice(h, mms::sent_notice(id, &to));
    }

    /// A mail the phone sent: its text and its attached files kept in the phone's folder (`mail/<time>-<number>/`) and
    /// shown to the page, and the answer naming where it went.
    fn mail_sent<H: Host>(
        &mut self,
        h: &mut H,
        id: u32,
        to: Vec<String>,
        subject: String,
        parts: Vec<ngfxe_emu_proto::payload::MmsPart>,
    ) {
        use ngfxe_app_model::{data_url, mail, mms};
        let folder = self.stamped(h, mail::SENT_DIR, "sent", &format!("-{id}"));
        let (text, parts) = mail::split(parts);
        if !text.is_empty() {
            h.job(Job::Write {
                path: format!("{folder}/{}", mail::TEXT_FILE),
                bytes: text.clone().into_bytes(),
            });
        }
        let names = mms::part_names(&parts);
        let mut files = Vec::new();
        for (p, mut name) in parts.into_iter().zip(names) {
            // the text's own file is not written over
            if name == mail::TEXT_FILE && !text.is_empty() {
                name = format!("attached-{name}");
            }
            files.push(ngfxe_app_proto::protocol::MailFile {
                name: name.clone(),
                data_url: data_url::encode(&mail::sent_type(&p), &p.data),
            });
            h.job(Job::Write {
                path: format!("{folder}/{name}"),
                bytes: p.data,
            });
        }
        let notice = mail::sent_notice(id, &to);
        h.post(PageEvent::MailSent(Box::new(ngfxe_app_proto::protocol::MailSentView {
            id,
            to,
            subject,
            text,
            folder,
            files,
        })));
        Self::notice(h, notice);
    }

    /// What the operator's Sync service tells, for the page: the entries it keeps as records, and as files to save.
    fn sync_told<H: Host>(h: &mut H, r: SyncReport) {
        use ngfxe_app_model::{data_url, sync};
        use ngfxe_app_proto::protocol::{MailFile, SyncCounts, SyncKept, SyncStage, SyncStore, SyncView};
        use ngfxe_emu_proto::payload;
        let unix = u64::try_from(h.unix()).unwrap_or(0);
        let (refused, deleted) = sync::deletions(r.entries.as_deref().unwrap_or(&r.refused), &r.refused);
        let deletions = |store| deleted.iter().map(|e| u32::from(sync::store(e) == store)).sum::<u32>();
        let names = |all: &[&payload::SyncEntry]| all.iter().map(|e| sync::name(e)).collect();
        let kept = r.entries.as_ref().map(|entries| {
            let k = sync::kept(entries);
            let at = |i: &u32| usize::try_from(*i).ok().and_then(|i| entries.get(i));
            let unsure = r.unsure.iter().filter_map(at).map(sync::name).collect();
            let files = sync::files(&k, unix);
            SyncKept {
                files: files
                    .into_iter()
                    .map(|(name, media, text)| MailFile {
                        name,
                        data_url: data_url::encode(media, text.as_bytes()),
                    })
                    .collect(),
                contacts: k.contacts,
                calendar: k.calendar,
                unsure,
                refused: names(&refused),
                deletions: names(&deleted),
                short: r.short,
            }
        });
        h.post(PageEvent::Sync(Box::new(SyncView {
            stage: match r.stage {
                payload::SyncStage::None => SyncStage::None,
                payload::SyncStage::Running => SyncStage::Running,
                payload::SyncStage::Done => SyncStage::Done,
                payload::SyncStage::Ended => SyncStage::Ended,
                payload::SyncStage::Silent => SyncStage::Silent,
            },
            counts: r
                .counts
                .iter()
                .map(|c| (c, deletions(c.store)))
                .map(|(c, deletions)| SyncCounts {
                    store: match c.store {
                        payload::SyncStore::Contacts => SyncStore::Contacts,
                        payload::SyncStore::Calendar => SyncStore::Calendar,
                        payload::SyncStore::Notes => SyncStore::Notes,
                    },
                    added: c.added,
                    changed: c.changed,
                    deleted: c.deleted,
                    sent: c.sent,
                    refused: c.refused.saturating_sub(deletions),
                    deletions,
                })
                .collect(),
            kept,
        })));
    }

    pub(super) fn drain<H: Host>(&mut self, h: &mut H) {
        let mut events = core::mem::take(&mut self.events);
        events.clear();
        self.s.drain_events(&mut events);
        self.handle_events(h, core::mem::take(&mut events));
        self.events = events;
    }

    pub(super) fn handle_events<H: Host>(&mut self, h: &mut H, events: Vec<Event>) {
        let mut lines = Vec::new();
        for e in events {
            // the trace transport's message-port traffic is left out where the host asks (the browser's log,
            // `Phone::trace_ports_logged`)
            if !trace_left_out(&e, self.trace_ports) {
                for l in e.lines() {
                    lines.push(l.text.clone());
                }
            }
            match e {
                Event::Replay(r) => {
                    if let Ok(b) = ngfxe_emu_proto::encode_replay_record(&r) {
                        h.job(Job::Replay(b));
                    }
                }
                Event::Snapshot(t) => match t.cause {
                    SnapshotCause::Command => {
                        // LLE mode's are marked with their mode: each restores in its own
                        let prefix = if dsp::lle(&self.dsp) { "snap-lle" } else { "snap" };
                        let path = self.stamped(h, ngfxe_app_model::folder::SNAPSHOTS_DIR, prefix, ".snap");
                        // its name, when the person gave one, written after it; "Snapshot saved" is the keeper's to
                        // say, once the file is written (`Job::Snapshot`)
                        let name = self.book.saved(path.clone());
                        h.job(Job::Snapshot {
                            path: path.clone(),
                            bytes: t.bytes.clone(),
                            name,
                        });
                        // the person cannot reach the browser's storage: the file also goes to the page at once, as a
                        // screenshot does
                        h.download(ngfxe_app_model::store::layout::name_of(&path), t.bytes);
                        lines.push(format!("snapshot  step {} -> {path} (the window)", t.step));
                    }
                    SnapshotCause::Point(_) | SnapshotCause::End => {
                        if let Some(path) = frontend::snapshot_file(self.s.options(), &t.cause, t.step) {
                            h.job(Job::Write { path, bytes: t.bytes });
                        }
                    }
                    SnapshotCause::Rewind => {}
                },
                Event::Screenshot(shot) if shot.cause == ShotCause::Command => {
                    let (w, hh) = (u32::from(shot.width), u32::from(shot.height));
                    let scale = self.shot_scale.clamp(1, ngfxe_host::png::MAX_SCALE);
                    // a monochrome display's is its glass, fully lit, as a colour one's is undimmed, its cells whole
                    let glass = self.face.glass();
                    let cells = glass.map_or(scale, |g| g.saved_scale(scale, display::MAX_SCALE));
                    let png = match display::lit(&self.face, &shot.rgb, shot.width, shot.height, cells) {
                        Some((rgb, w, hh)) => ngfxe_host::png::encode_rgb(&rgb, w, hh, 1),
                        None => ngfxe_host::png::encode_rgb(&shot.rgb, w, hh, scale),
                    };
                    match png {
                        Some(png) => {
                            let path = self.stamped(h, ngfxe_app_model::folder::SCREENSHOTS_DIR, "screen", ".png");
                            h.job(Job::Write {
                                path: path.clone(),
                                bytes: png.clone(),
                            });
                            h.download(ngfxe_app_model::store::layout::name_of(&path), png);
                            Self::notice(h, Notice::info(format!("Screenshot: {path}")));
                        }
                        None => Self::notice(h, Notice::error("Screenshot not saved")),
                    }
                }
                // the phone restarts (`Phone::restart_after_reset`): no failure to go back before
                Event::Rewind(r) if r.reset => self.reset = true,
                // it restarts by its own reset, not for the first time: that time's capture is kept, no further one
                Event::Rewind(r) if r.restarts && self.rewind_written.n_written > 0 => {
                    Self::notice(h, Notice::info(RESTARTED));
                }
                Event::Rewind(r) => {
                    // the lines are every frontend's; the file is this phone's to name, and the keeper writes it
                    let file = r.capture.as_ref().map(|c| self.capture_file(h, c));
                    let jobs = JobStore::default();
                    let said = frontend::rewind_failure_to(&mut self.rewind_written, &jobs, file, &r);
                    self.book.captured |= said.written.is_some();
                    lines.extend(said.lines);
                    for j in jobs.take() {
                        h.job(j);
                    }
                    if r.restarts && self.s.status().guest_us < STARTING_US {
                        // nothing of the person's is lost with a start: the phone goes on, and the page has only this to say
                        Self::notice(h, Notice::info(RESTARTED));
                    } else if let (Some(c), Some(p)) = (&r.capture, said.written) {
                        // the page says it, and how to go back to it
                        h.post(PageEvent::Rewind {
                            step: c.step,
                            path: p,
                            failed: r.step,
                            before_ms: r.step.saturating_sub(c.step).saturating_mul(1000) / self.s.machine_hz().max(1),
                            what: r.what,
                        });
                    }
                }
                Event::Host(HostPoint::LinksEnd) => {
                    lines.extend(self.links.end(self.s.options().outputs.quiet));
                }
                Event::LinkBytes { to_phone, .. } => {
                    if to_phone {
                        self.told_at = Some(self.s.tick());
                    }
                    let _ = self.links.event(&e, &mut lines);
                }
                Event::Restored { .. } => {
                    let _ = self.links.event(&e, &mut lines);
                    // what a PC still being made could not take yet is of a time the phone left
                    self.pc_late = None;
                    self.upload_left();
                    // the lights as the restore left them: the next report says them
                    self.lights.restart(&self.s.lights(), self.s.steps());
                    self.input.forget();
                    self.switch_on = None;
                    self.pen.forget(self.face.touch_screen());
                    self.start_input_clock();
                    h.audio_flush();
                    // the pages and connections asked for before are not this phone's: its own requests come after this
                    self.net.flush(h);
                    self.net.links_gone(&self.s);
                    self.anchor(h);
                    // a sound kept whole ends where the machine went back
                    self.close_take(h);
                    // the phone's use of its camera and microphone seen afresh: the machine's time moved
                    if let Some(u) = self.uses.as_mut() {
                        u.restart();
                    }
                }
                Event::Power(p) => {
                    // a phone that goes off or begins anew need not tell the network
                    self.upload_left();
                    match p.kind {
                        PowerKind::Off => {
                            self.persist(h, "power-off");
                            self.moment_over(h, true);
                        }
                        // a reset the machine performs itself: one a PC's request brought is the firmware's refusal of it
                        PowerKind::Reset if self.told_lately() => self.reset = true,
                        _ => {}
                    }
                }
                // the phone's camera took the live frame it had: the page's next, please
                Event::Need(InputKind::CameraScene) => self.live.need_frame(h),
                // the phone starts listening: it hears the microphone from now on
                Event::Need(InputKind::Mic) => h.mic_flush(),
                Event::LiveInput { sha256, input } => self.live.keep(h, &sha256, &input),
                Event::Supplied { epoch, step, input } => self.supplied(h, (epoch, step), input),
                Event::Lights(changes) => {
                    for c in &changes {
                        self.lights.change(c);
                    }
                }
                Event::InternetRequest(r) => self.net.internet_ask(h, *r),
                Event::RelayAsk(a) => self.net.relay_ask(h, *a),
                Event::MmsSent { id, to, subject, parts } => self.mms_sent(h, id, to, subject, parts),
                Event::MailSent {
                    id, to, subject, parts, ..
                } => self.mail_sent(h, id, to, subject, parts),
                Event::Mailbox(now) => self.mailbox_told(h, &now),
                Event::Sync(r) => Self::sync_told(h, r),
                Event::Upload(u) => self.uploaded(u),
                Event::MmsRefused { octets, unknown, .. } => {
                    Self::notice(h, ngfxe_app_model::mms::refused_notice(octets, unknown));
                }
                Event::SoundRequest { sha256 } => self.sound_ask(h, sha256),
                // what the network made of a suite offered over the air: said, and kept where the person's was taken
                Event::OtaOffered(a) => self.ota_answered(h, &a),
                _ => {}
            }
        }
        self.log(h, lines);
    }
}
