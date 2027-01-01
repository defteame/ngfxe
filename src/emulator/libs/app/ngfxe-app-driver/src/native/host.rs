// SPDX-License-Identifier: MPL-2.0

//! The driver's host natively (`docs/architecture/apps.md#the-desktop-app`): the core's [`Services`], answering
//! [`crate::driver::Host`] over the desktop's clocks, sound, keeper and the page's outlet; plus the host's microphone
//! (its sound queued for the session, `crate::native::mic`), the host camera's asks (a frame wanted, fed before the
//! next slice), and the virtual PC module lent the phone's cable once a slice (`ngfxe_app_model::content::module`, as
//! the worker's content layer does), its queue reported to the page when it changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use crate::native::audio::AudioSink;
use crate::native::mic::Microphone;
use crate::native::output::Output;
use ngfxe_app_model::command::Notice;
use ngfxe_app_model::content::Via;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::threads::{Lent, Parts};
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_shell::native::dialogs::Dialogs;
use ngfxe_emu_session::Spawner;
use ngfxe_host::sounds::{BESIDE, MANIFEST, Sounds};
use ngfxe_hostlink::TcpEndpoint;

use super::core_thread::{HostDevices, files_asked_of};
use super::files_helper::Way;
use super::keeper::{Keeper, Work};
use super::resume::Moments;
use super::{Outlet, blob_message, frame_message};
use crate::display::{Drawing, Screen};
use crate::driver::{
    FilesFeed, FrameHeader, Given, Host, Job, Launch, MomentFile, NotOpened, PageEvent, PcOut, Persist, Phone,
};

/// One of the phone's displays as the page's canvas shows it: the LCD's picture, a colour display's at 1 ×, which the
/// page's transport draws at the canvas's scale, a monochrome one's drawn whole here ([`Screen::enlarged_after`]); and the
/// canvas size last reported.
pub(super) struct Display {
    /// The picture, and the canvas pixels per LCD pixel the page last asked.
    pub(super) screen: Screen,
    /// The canvas's size and scale last told the page.
    told: Option<(u32, u32, u32)>,
}

impl Display {
    /// A display whose canvas the page just gave, drawn as it asks.
    #[must_use]
    pub(super) fn new(how: Drawing) -> Display {
        Display {
            screen: Screen::enlarged_after(how),
            told: None,
        }
    }

    /// Sends the picture of display `n` when it changed, and the canvas size when that changed (the web's
    /// `Display::redraw`).
    fn redraw(&mut self, n: u8, outlet: &dyn Outlet) {
        let whole = self.screen.drawn_whole();
        if let Some(p) = self.screen.draw() {
            outlet.frame(frame_message(n, (p.width, p.height), whole, &p.rgba));
            self.tell(n, outlet);
        }
    }

    /// Tells the page the canvas's size and scale of display `n`, unless it knows them.
    pub(super) fn tell(&mut self, n: u8, outlet: &dyn Outlet) {
        let (width, height) = self.screen.size();
        let scale = self.screen.scale();
        if self.told != Some((width, height, scale)) {
            self.told = Some((width, height, scale));
            let e = Event::Display {
                display: n,
                width,
                height,
                scale,
            };
            outlet.event(event_json(&e, None));
        }
    }
}

/// The host services a phone uses, owned by the core ([`Host`]): lent to the running phone, and to a phone starting
/// (`Services::open`).
pub(super) struct Services {
    /// The core's clock's origin.
    pub(super) t0: Instant,
    /// The machine this is, for people ([`super::HostKind::device`]).
    device: &'static str,
    /// The page.
    pub(super) outlet: Arc<dyn Outlet>,
    /// The shell, where it puts screenshots among the device's pictures too ([`super::HostKind::pictures`]).
    pub(super) pictures: Option<Arc<dyn Dialogs>>,
    /// The displays the page has a canvas for, by their index in the face's.
    pub(super) displays: BTreeMap<u8, Display>,
    /// The phone's power and display light, as its last status said: a canvas attached anew is dimmed as it was.
    pub(super) light: (bool, u8),
    /// The sound's ring and the output it feeds, once a phone with sound started them (none: the host plays none).
    pub(super) audio: Option<(AudioSink, Output)>,
    /// A call is connected, for an output opened during one.
    pub(super) talk: bool,
    /// The keeper.
    pub(super) keeper: Keeper,
    /// The writer of the running phone's moment, where this core keeps one ([`super::Options::resume`]).
    pub(super) moments: Option<Moments>,
    /// The host's camera and microphone (`core_thread::capture`): the camera the phone sees, its frame wanted when the
    /// phone's camera asks for the next (`need_frame`, which the host answers, not the page), and the microphone the
    /// phone hears, each while live.
    pub(super) live: HostDevices,
    /// The files helpers the running phone's flash goes to, each by the key its files were opened with.
    pub(super) files: Vec<(String, Way)>,
    /// The virtual PC's own module of the running phone, once something was installed on it, or from the start for a phone
    /// that sends files (boxed: the core thread's frame holds this).
    pub(super) pc: Option<Box<PcModule>>,
    /// The way the running phone's install queue sends new items (its kept *Send by*, or the page's change of it),
    /// given to its module before each add (`QueueCmd::Prefer`).
    pub(super) send_by: Option<Via>,
    /// A phone is opening: the host's camera, microphone and virtual PC are not its until it runs (`live_open`).
    opening: bool,
    /// The internet through this computer: the fetcher's port, opened at the first request of each run of a phone, whose
    /// answers alone come out of it.
    internet: Option<ngfxe_host_fetch::Port>,
    /// Whose certificates it trusts HTTPS by ([`super::Options::trust`]).
    pub(super) trust: ngfxe_host_fetch::Trust,
    /// The built-in sounds: their folder ([`sounds_folder`]), and answers waiting for the next slice.
    sounds: SoundsHere,
    /// The threads this computer lent the running phone's parts, as it opened (`native::threads`).
    lent: Lent,
    /// The relay: this computer's sockets, opened at the first ask of each run of a phone and closed with it.
    relay: Option<ngfxe_host_fetch::relay::Relay>,
}

impl Services {
    /// The services of a core whose clock starts now: no sound, no live source, no PC, no internet or relay yet.
    pub(super) fn new(outlet: Arc<dyn Outlet>, keeper: Keeper, sounds: Sounds, device: &'static str) -> Services {
        Services {
            t0: Instant::now(),
            device,
            outlet,
            pictures: None,
            displays: BTreeMap::new(),
            light: (false, 0),
            audio: None,
            talk: false,
            keeper,
            moments: None,
            live: HostDevices::default(),
            files: Vec::new(),
            pc: None,
            send_by: None,
            opening: false,
            internet: None,
            trust: ngfxe_host_fetch::Trust::System,
            sounds: SoundsHere {
                folder: sounds,
                ready: Vec::new(),
            },
            lent: Lent::NONE,
            relay: None,
        }
    }

    /// A phone opened over these services (the driver's [`Phone::open`]): the host's camera, microphone and virtual PC
    /// become the phone's once it runs (`live_open`), not while it opens.
    ///
    /// # Errors
    /// Why the session would not open (the driver's lines).
    pub(super) fn open(&mut self, launch: Box<Launch>) -> Result<Phone<TcpEndpoint>, NotOpened> {
        self.opening = true;
        let opened = Phone::open_boxed(launch, self);
        self.opening = false;
        opened
    }

    /// Each display's picture sent when it changed, its size told when that changed ([`Display::redraw`]).
    pub(super) fn redraw(&mut self) {
        for (n, d) in &mut self.displays {
            d.redraw(*n, self.outlet.as_ref());
        }
    }

    /// The sound's ring, when the host plays sound.
    fn sink(&mut self) -> Option<&mut AudioSink> {
        self.audio.as_mut().map(|(s, _)| s)
    }

    /// The host's camera's frame wanted and its microphone, while one is live and the phone runs.
    fn devices(&mut self) -> (Option<&mut bool>, Option<&mut Microphone>) {
        if self.opening {
            return (None, None);
        }
        self.live.parts()
    }
}

/// The built-in sounds on this computer (`ngfxe_host::sounds`): their folder, and the answers made, waiting for the
/// next slice (natively at once: the files are here).
#[derive(Debug)]
struct SoundsHere {
    folder: Sounds,
    ready: Vec<ngfxe_emu_proto::payload::SoundAnswer>,
}

/// The built-in sounds' folder of a core starting (`Sounds::find`): `given` ([`super::Options::sounds`]), else the one
/// beside the program or the repository's.
///
/// # Errors
/// There is none, in a person's words (the page shows them).
pub(super) fn sounds_folder(given: Option<&Path>) -> Result<Sounds, String> {
    Sounds::find(given).ok_or_else(|| {
        let missing = match given {
            Some(dir) => format!("{} holds no {MANIFEST}", dir.display()),
            None => format!("there is no {BESIDE} folder beside the program"),
        };
        format!("The built-in sounds are missing: {missing}. Get ngfxe again, with its {BESIDE} folder.")
    })
}

impl Host for Services {
    fn internet_through(&self) -> &'static str {
        self.device
    }

    fn threads_most(&mut self, parts: Parts, core: Option<&Spawner>) -> u8 {
        self.lent = super::threads::lent(parts, core);
        self.lent.beside
    }

    fn threads_lent(&self, _parts: Parts, lost: u8) -> Lent {
        self.lent.less(lost)
    }

    fn wall_us(&self) -> u64 {
        u64::try_from(self.t0.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    fn unix(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }

    fn zone(&self) -> (i32, i32) {
        ngfxe_host::local::zone()
    }

    fn post(&mut self, e: PageEvent) {
        // the host's camera answers the phone's ask itself (a frame fed before the next slice)
        if let (PageEvent::NeedFrame { .. }, (Some(w), _)) = (&e, self.devices()) {
            *w = true;
            return;
        }
        if let PageEvent::Status(s) = &e {
            self.light = (s.powered, s.display_light);
            for d in self.displays.values_mut() {
                d.screen.light(s.powered, s.display_light);
            }
            self.redraw();
            // a pause and full speed are silence, not starvation
            if let Some(k) = self.sink() {
                k.shared().paused.store(s.paused || s.fast, Relaxed);
            }
        }
        self.outlet.event(event_json(&e, None));
    }

    fn frame(&mut self, header: &FrameHeader, rgb: &[u8]) {
        if let Some(d) = self.displays.get_mut(&header.display) {
            d.screen.frame(header.width, header.height, header.generation, rgb);
            d.redraw(header.display, self.outlet.as_ref());
        }
    }

    fn pcm(&mut self, _first: u64, samples: &[i16], side: &[i16]) {
        if let Some(k) = self.sink() {
            k.push(samples, side);
        }
    }

    fn audio_key(&mut self) {
        if let Some((sink, out)) = self.audio.as_mut() {
            let now = u64::try_from(sink.shared().origin.elapsed().as_micros()).unwrap_or(u64::MAX);
            sink.key(now);
            out.key();
        }
    }

    fn audio_talk(&mut self, on: bool) {
        self.talk = on;
        if let Some(k) = self.sink() {
            k.talk(on);
        }
    }

    fn audio_flush(&mut self) {
        if let Some(k) = self.sink() {
            k.flush();
        }
    }

    fn audio_queue_next(&mut self) {
        if let Some(k) = self.sink() {
            k.queue_next();
        }
    }

    fn persist(&mut self, p: &Persist<'_>) -> Result<Given, String> {
        // the die whole, when a block of it changed; the card and the clock always; a memory card's pieces at its file's
        // end; all of them together
        let die = (p.whole || !p.blocks.is_empty()).then(|| (p.within(p.die_path).to_owned(), p.die.to_vec()));
        let rest = p.with.iter().chain(p.media);
        self.keeper.send(Work::Persist {
            dir: PathBuf::from(p.dir),
            files: die
                .into_iter()
                .chain(rest.map(|(path, b)| (p.within(path).to_owned(), b.clone())))
                .collect(),
            adds: p
                .added
                .iter()
                .map(|(path, a)| (p.within(path).to_owned(), a.clone()))
                .collect(),
            all: p.whole,
            unix: p.unix,
        });
        Ok(Given::Later)
    }

    fn adds(&self) -> bool {
        true
    }

    fn beside_lost(&mut self) -> bool {
        self.keeper.beside_lost()
    }

    fn kept_late(&mut self) -> Option<Result<i64, String>> {
        self.keeper.kept_late()
    }

    fn refusal(&mut self) -> Option<String> {
        self.keeper.refusal()
    }

    fn files(&mut self, f: &FilesFeed<'_>) {
        let now = u64::try_from(self.unix()).unwrap_or(0).saturating_mul(1_000);
        for (_, to) in &self.files {
            let _ = to.send(files_asked_of(f, now));
        }
    }

    fn job(&mut self, job: Job) {
        self.keeper.send(Work::Job(job));
    }

    fn hashes_apart(&self) -> bool {
        true
    }

    fn moment(&mut self, m: MomentFile) {
        if let Some(w) = &self.moments {
            w.take(m);
        }
    }

    fn moment_refused(&mut self) -> Option<String> {
        self.moments.as_ref()?.refused()
    }

    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        // the file is in the phone's folder (`host_files`), a snapshot or screenshot named by its notice; a sound kept
        // whole goes to the page as well, with its bytes beside, since its Captured sounds list it from downloads alone
        if crate::driver::takes::is_take(name) {
            let e = Event::Download { name: name.to_owned() };
            self.outlet.frame(blob_message(&event_json(&e, None), &bytes));
        }
    }

    fn screenshot(&mut self, path: &str, png: Vec<u8>) -> bool {
        let Some(shell) = self.pictures.clone() else {
            return false;
        };
        let name = ngfxe_app_model::store::layout::name_of(path).to_owned();
        let outlet = Arc::clone(&self.outlet);
        // the device takes its time over a picture, and the phone does not wait for it
        std::thread::Builder::new()
            .name("ngfxe-picture".to_owned())
            .spawn(move || {
                let n = match shell.picture(&name, &png) {
                    Ok(at) => Notice::info(format!("Screenshot: {at}")),
                    Err(e) => Notice::error(format!("Screenshot: in the phone's folder alone ({e})")),
                };
                outlet.event(event_json(&Event::Notice(n), None));
            })
            .is_ok()
    }

    fn storage_waits(&self) -> bool {
        false
    }

    fn mic(&mut self, out: &mut Vec<i16>) -> Option<(u32, u8)> {
        let m = self.devices().1?;
        m.take(out);
        Some((m.rate(), m.channels()))
    }

    fn mic_flush(&mut self) {
        if let (_, Some(m)) = self.devices() {
            m.flush();
        }
    }

    fn pc(&mut self, x: &crate::driver::PcIn) -> Option<PcOut> {
        // the module is the phone's once it runs, never while it opens
        if self.opening {
            return None;
        }
        let pc = self.pc.as_mut()?;
        if let Some(s) = &x.service {
            pc.lent(s);
        }
        if let Some(memory) = &x.memory {
            pc.memory(memory);
        }
        for u in &x.uploads {
            pc.uploaded(u.clone());
        }
        let exchanged = pc.exchange(Duration::from_nanos(x.guest_ns), x.steps, &x.links, x.card);
        if let Some(v) = pc.view_changed() {
            self.outlet.event(event_json(&Event::Content(Box::new(v)), None));
        }
        // a list before the row that says it is ready
        for f in pc.personal_found() {
            self.outlet.event(event_json(&Event::PersonalFound(Box::new(f)), None));
        }
        if let Some(v) = pc.personal_changed() {
            self.outlet.event(event_json(&Event::Personal(Box::new(v)), None));
        }
        for e in deletes(pc) {
            self.outlet.event(event_json(&e, None));
        }
        if let Some(v) = pc.synchronised() {
            self.outlet.event(event_json(&Event::PcSync(Box::new(v)), None));
        }
        if let Some(v) = pc.received_changed() {
            self.outlet.event(event_json(&Event::Received(Box::new(v)), None));
        }
        if let Some(v) = pc.headset_changed() {
            self.outlet.event(event_json(&Event::Headset(v), None));
        }
        Some(PcOut {
            exchanged,
            busy: pc.busy(),
            late: false,
        })
    }

    fn internet(&mut self, r: ngfxe_emu_proto::payload::NetRequest) -> Result<(), String> {
        self.internet
            .get_or_insert_with(|| ngfxe_host_fetch::Port::network(&self.trust))
            .ask(r);
        Ok(())
    }

    fn internet_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::NetAnswer>) {
        if let Some(p) = self.internet.as_mut() {
            out.extend(p.take());
        }
    }

    fn sounds_given(&self) -> bool {
        true
    }

    fn sound(&mut self, sha256: [u8; 32]) -> Result<(), String> {
        let data = self.sounds.folder.answer(&sha256)?;
        self.sounds
            .ready
            .push(ngfxe_hostlink::frontend::inputs::sound_answer(sha256, data));
        Ok(())
    }

    fn sound_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::SoundAnswer>) {
        out.append(&mut self.sounds.ready);
    }

    fn relay(&mut self, a: ngfxe_emu_proto::payload::RelayAsk) -> Result<(), String> {
        self.relay
            .get_or_insert_with(ngfxe_host_fetch::relay::Relay::network)
            .ask(a);
        Ok(())
    }

    fn relay_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::RelayAnswer>) {
        if let Some(r) = self.relay.as_mut() {
            out.extend(r.take());
        }
    }

    // the port and the relay with all they hold: an answer still on its way has nowhere to go, the links' sockets close
    fn network_flush(&mut self) {
        self.internet = None;
        self.relay = None;
    }
}

/// What `pc` has to say of the deletes since it was last asked.
pub(super) fn deletes(pc: &mut PcModule) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    out.extend(pc.files_deleting().map(|d| Event::FilesDeleting(Box::new(d))));
    out.extend(pc.files_deleted().into_iter().map(|d| Event::FilesDeleted(Box::new(d))));
    out.extend(pc.folders_made().into_iter().map(|m| Event::FolderMade(Box::new(m))));
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;
    use crate::native::blob_parts;
    use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetFailure, NetRequest, RelayAnswer, RelayAsk};
    use ngfxe_host_fetch::{Internet, Port, failed, relay};
    use serde_json::{Value, json};

    /// The page, as the core's messages reach it.
    #[derive(Default)]
    struct Page {
        events: Mutex<Vec<String>>,
        blobs: Mutex<Vec<Vec<u8>>>,
    }

    impl Outlet for Page {
        fn event(&self, envelope: String) {
            self.events.lock().unwrap().push(envelope);
        }
        fn frame(&self, message: Vec<u8>) {
            self.blobs.lock().unwrap().push(message);
        }
    }

    #[test]
    fn a_sound_kept_whole_reaches_the_page_and_a_screenshot_or_snapshot_does_not() {
        let page = Arc::new(Page::default());
        let keeper = Keeper::start(page.clone(), || {}).unwrap();
        let mut s = Services::new(page.clone(), keeper, sounds_folder(None).unwrap(), "this computer");
        // the page's Captured sounds are fed by downloads alone: the take goes, with its bytes; the others are named by
        // their notices, their files in the phone's folder
        s.download("screen-20261209-120000.png", vec![9; 8]);
        s.download("snap-lle-20261209-120001.snap", vec![9; 8]);
        s.download("sound-lle-20261209-120002.wav", vec![1, 2, 3, 4]);
        let blobs = page.blobs.lock().unwrap().clone();
        assert_eq!(blobs.len(), 1, "the sound alone goes to the page");
        let (envelope, bytes) = blob_parts(&blobs[0]).expect("a blob message");
        let v: Value = serde_json::from_str(envelope).unwrap();
        assert_eq!(
            v["event"],
            json!({ "type": "download", "name": "sound-lle-20261209-120002.wav" })
        );
        assert_eq!(bytes, [1, 2, 3, 4]);
        assert!(page.events.lock().unwrap().is_empty(), "no other word to the page");
    }

    /// The device's pictures: what they were given, and whether they take it.
    struct Album(Mutex<Vec<(String, Vec<u8>)>>, Result<&'static str, &'static str>);

    impl Dialogs for Album {
        fn ask(&self, _: &ngfxe_app_shell::native::dialogs::Ask) -> Vec<PathBuf> {
            panic!("a screenshot asks nobody")
        }
        fn picture(&self, name: &str, png: &[u8]) -> Result<String, String> {
            self.0.lock().unwrap().push((name.to_owned(), png.to_vec()));
            self.1.map(|at| format!("{at}/{name}")).map_err(str::to_owned)
        }
    }

    #[test]
    fn a_screenshot_goes_among_the_devices_pictures_where_the_host_has_them_and_says_where() {
        const PATH: &str = "screenshots/screen-20270101-120000.png";
        let page = Arc::new(Page::default());
        let keeper = Keeper::start(page.clone(), || {}).unwrap();
        let mut s = Services::new(page.clone(), keeper, sounds_folder(None).unwrap(), "this device");
        assert!(
            !s.screenshot(PATH, vec![9; 8]),
            "a computer's: the driver names its path"
        );
        for (takes, said) in [
            (
                Ok("Pictures/ngfxe"),
                json!({ "text": "Screenshot: Pictures/ngfxe/screen-20270101-120000.png", "error": false }),
            ),
            (
                Err("no room"),
                json!({ "text": "Screenshot: in the phone's folder alone (no room)", "error": true }),
            ),
        ] {
            let album = Arc::new(Album(Mutex::default(), takes));
            s.pictures = Some(album.clone());
            assert!(s.screenshot(PATH, vec![9; 8]));
            let t0 = Instant::now();
            let told = loop {
                if let Some(e) = page.events.lock().unwrap().pop() {
                    break serde_json::from_str::<Value>(&e).unwrap();
                }
                assert!(t0.elapsed().as_secs() < 60, "nothing said");
                std::thread::yield_now();
            };
            for (k, v) in said.as_object().unwrap() {
                assert_eq!(&told["event"][k], v, "{told}");
            }
            assert_eq!(
                *album.0.lock().unwrap(),
                [("screen-20270101-120000.png".to_owned(), vec![9; 8])]
            );
        }
        assert!(page.blobs.lock().unwrap().is_empty());
    }

    /// A slow internet: it says which request it has begun with, and answers it when told to.
    struct Slow {
        begun: Mutex<Sender<u32>>,
        go: Mutex<Receiver<()>>,
    }

    impl Internet for Slow {
        fn answer(&self, r: &NetRequest) -> NetAnswer {
            let _ = self.begun.lock().unwrap().send(r.id);
            let _ = self.go.lock().unwrap().recv();
            failed(r.id, NetFailure::NoSuchName, "")
        }
    }

    #[test]
    fn what_one_run_of_a_phone_asked_for_is_not_answered_to_the_next() {
        let page = Arc::new(Page::default());
        let keeper = Keeper::start(page.clone(), || {}).unwrap();
        let mut s = Services::new(page, keeper, sounds_folder(None).unwrap(), "this computer");
        let answers = |s: &mut Services| {
            let (mut pages, mut links) = (Vec::new(), Vec::new());
            s.internet_answers(&mut pages);
            s.relay_answers(&mut links);
            (pages.iter().map(|a| a.id).collect::<Vec<_>>(), links)
        };
        // an internet with one thread: it begins with a request once the answer to the one before is given
        let (begun, begins) = channel();
        let (go, told) = channel();
        let slow = Slow {
            begun: Mutex::new(begun),
            go: Mutex::new(told),
        };
        s.internet = Some(Port::new(Arc::new(slow), 1));
        s.relay = Some(relay::Relay::echo());
        for id in 1..=3 {
            let name = String::from("wap.test");
            s.internet(NetRequest {
                id,
                ask: NetAsk::Resolve { name },
            })
            .unwrap();
        }
        let open = RelayAsk::Open {
            id: 1,
            addr: [1, 2, 3, 4],
            port: 7,
        };
        s.relay(open).unwrap();
        assert_eq!(begins.recv(), Ok(1));
        go.send(()).unwrap();
        assert_eq!(begins.recv(), Ok(2), "the first is answered, the second under way");
        assert_eq!(
            answers(&mut s),
            (vec![1], vec![RelayAnswer::Opened { id: 1 }]),
            "the run that asked"
        );

        // the phone stops: the second's answer comes after it, and data for its link
        let data = vec![1, 2];
        s.relay(RelayAsk::Send { id: 1, data }).unwrap();
        s.network_flush();
        go.send(()).unwrap();
        assert!(
            begins.recv().is_err(),
            "the second is answered, and nobody waits for the third"
        );
        assert_eq!(answers(&mut s), (Vec::new(), Vec::new()), "another run");
    }
}
