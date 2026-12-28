// SPDX-License-Identifier: MPL-2.0

//! The host services the core owns ([`Services`], the driver's `Host`): the clock, the page, the canvas ([`Display`]),
//! the sound, the kept state's files, the keeper's queue, the microphone, the internet, the relay, the built-in sounds,
//! the PC's module.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use js_sys::{Array, Float64Array, Function, Reflect, Uint8Array};
use ngfxe_app_model::content::cable::{Exchanged, Seen, SyncTurn, Upload};
use ngfxe_app_proto::protocol::sound_ring::carry;
use ngfxe_app_proto::protocol::{Event, SoundAsk};
use ngfxe_emu_proto::PcmHeader;
use ngfxe_hostlink::web::WsEndpoint;
use wasm_bindgen::{Clamped, JsCast as _, JsValue};
use web_sys::{ImageData, MessagePort, OffscreenCanvas, OffscreenCanvasRenderingContext2d, Performance};

use super::live::LiveMic;
use super::makers::{compile_us, makings, makings_done};
use super::run::{kick_keeper, media_type, post_download};
use super::{Port, Shared, console_error, internet, post_on, relay};
use crate::answers::Answers;
use crate::display::Screen;
use crate::driver::{FilesFeed, FrameHeader, Given, Host, Job, PcIn, PcOut, Persist, Phone, RingCarry};
use crate::posted::Posted;
use crate::refusals::{self, Refusals};
use ngfxe_app_shell::journal::{Added, Commit, Journal, Media, State, With};
use ngfxe_app_shell::web::store::{Store, SyncFile, js_err};

/// The running phone's kept files (`library::power`'s `open_kept`): its die and in OPFS the NAND beside it, open for
/// their changing blocks, and the journal they are committed through first, with the SIM card's contents, the clock and
/// what the memory card and a DiskOnChip got new (`ngfxe_app_shell::journal`: the folder then holds the last state kept
/// or the new one, never a mix).
pub(super) struct Kept {
    /// The kept die.
    pub(super) die: SyncFile,
    /// The NAND beside it, where the phone has one and a journal.
    pub(super) nand: Option<SyncFile>,
    /// The files that are added to at their ends, each by its path in the phone's folder, where there is a journal and it
    /// can be added to ([`end_open`]): the memory card in its slot, a DiskOnChip.
    pub(super) ends: Vec<(String, SyncFile)>,
    /// The journal's two files; none in IndexedDB, whose die is put whole, with its card and its clock, in one
    /// transaction.
    pub(super) journal: Option<[SyncFile; 2]>,
    /// What this session committed.
    pub(super) state: Journal,
    /// IndexedDB: when each state not answered yet was given, seconds since 1970.
    pub(super) given: VecDeque<i64>,
}

impl Kept {
    /// Its files closed: another context may open them.
    pub(super) fn close(&self) {
        self.die.close();
        let ends = self.ends.iter().map(|(_, f)| f);
        for f in self.nand.iter().chain(ends).chain(self.journal.iter().flatten()) {
            f.close();
        }
    }

    /// Whether the file `rel` of the phone's folder is open to be added to.
    fn adds_to(&self, rel: &str) -> bool {
        self.ends.iter().any(|(path, _)| path == rel)
    }

    /// What became of a state IndexedDB was given, once the browser has answered: when it was given, or why it was not
    /// kept (the storage's words, for the console too).
    pub(super) fn answered(&mut self) -> Option<Result<i64, String>> {
        let r = self.die.answered()?;
        let unix = self.given.pop_front().unwrap_or_default();
        Some(match r {
            Ok(()) => Ok(unix),
            Err(raw) => Err(plain("the kept state", &raw)),
        })
    }
}

/// The browser refused `what` for `raw`: its words to the console, a person's given back.
pub(super) fn plain(what: &str, raw: &str) -> String {
    noted(what, raw);
    refusals::browser(raw).to_owned()
}

/// The browser's words for a refusal of `what`, to the console: a full storage is no error of the page's.
pub(super) fn noted(what: &str, raw: &str) {
    web_sys::console::info_1(&JsValue::from_str(&format!("{what} not written: {raw}")));
}

/// One of the phone's displays: the page's canvas of it and what it shows.
pub(super) struct Display {
    pub(super) canvas: OffscreenCanvas,
    pub(super) ctx: OffscreenCanvasRenderingContext2d,
    pub(super) screen: Screen,
    /// The size last told the page.
    pub(super) told: Option<(u32, u32, u32)>,
}

/// The host services a phone uses, owned by the core ([`Host`]): lent to the running phone ([`with_phone`]) and to a
/// phone starting (`library::power`).
pub(super) struct Services {
    /// Where the core's events go: the page's port.
    pub(super) port: Port,
    /// The worker's clock.
    pub(super) perf: Performance,
    /// The audio worklet's port, which the page transferred here.
    pub(super) audio: Option<MessagePort>,
    /// The sink's number: one more at each port the page attaches (the driver's `Host::audio_sink`; 0 before any).
    pub(super) audio_sink: u32,
    /// The sound posted to it last.
    posted: Posted,
    /// The running phone's kept die and its journal, open (`library::power`'s `open_kept`).
    pub(super) keep: Option<Kept>,
    /// What the storage refuses of the running phone's other files (its log, a sound): the phone says it.
    pub(super) refusals: Refusals,
    /// A file beside the running phone's die was not written.
    pub(super) beside_lost: bool,
    /// The running phone's files workers' ports, while its own files are open (`super::phone_files`).
    pub(super) files: Vec<MessagePort>,
    /// The folder's files waiting for the keeper, in order, numbered as given.
    pub(super) jobs: crate::keeper::Queue,
    /// The displays the page transferred a canvas for, by their index in the face's, and what each shows.
    pub(super) displays: BTreeMap<u8, Display>,
    /// The page's live microphone: kept across phones.
    pub(super) mic: Option<LiveMic>,
    /// A request is in hand (`run::serve_requests`): its storage work waits on the loop.
    pub(super) busy: bool,
    /// The browser's PC module hook (`@ngfxe/core`'s content layer, through [`super::CoreHandle::set_pc_hook`]): the
    /// running phone's driver calls it once a slice while the PC has work ([`Host::pc`]).
    pub(super) pc_hook: Option<Function>,
    /// The built-in sounds' hook (`@ngfxe/core`'s sounds layer, through [`super::CoreHandle::set_sound_hook`]): the
    /// running phone's driver calls it when the machine asks for a sound; the layer fetches, checks, keeps and decodes
    /// it and gives it back with [`super::CoreHandle::supply_sound`]. None: no layer, no built-in sound.
    pub(super) sound_hook: Option<Function>,
    /// The sounds the layer gave, for the next slice ([`Host::sound_answers`]).
    pub(super) sounds_ready: Rc<RefCell<VecDeque<ngfxe_emu_proto::payload::SoundAnswer>>>,
    /// The internet through this computer: the relay's answers that have come to what this run of the phone asked, for
    /// the driver ([`Host::internet_answers`]) …
    internet: Answers,
    /// … and why the page has none, when it has none (no relay, or no access code for it; found at `hello`) …
    pub(super) internet_off: Option<String>,
    /// … and the way to the gateway its requests go to (the page's `hello`, from its `env.json`), kept graceful.
    pub(super) gateway: internet::Shared,
    /// A phone's own connections through the gateway's WebSocket, or why there are none (found at `hello`).
    pub(super) relay: relay::Relay,
}

impl Services {
    /// The services of a core on `port`: no sound, kept die, display, microphone or hook yet; no internet or relay
    /// until the page's `hello` finds the site's.
    pub(super) fn new(port: Port, perf: Performance, gateway: internet::Shared) -> Services {
        Services {
            port,
            perf,
            audio: None,
            audio_sink: 0,
            posted: Posted::default(),
            keep: None,
            refusals: Refusals::default(),
            beside_lost: false,
            files: Vec::new(),
            jobs: crate::keeper::Queue::default(),
            displays: BTreeMap::new(),
            mic: None,
            busy: false,
            pc_hook: None,
            sound_hook: None,
            sounds_ready: Rc::default(),
            internet: Answers::default(),
            internet_off: Some(ngfxe_app_model::internet::NO_SITE_RELAY.to_owned()),
            gateway: Rc::clone(&gateway),
            relay: relay::Relay::new(
                Some(ngfxe_app_model::internet::NO_SITE_RELAY.to_owned()),
                String::new(),
                gateway,
            ),
        }
    }
}

impl Services {
    /// The sound posted to the worklet: `samples`, the first of them sample `first` of the phone's stream, and half the
    /// two channels' difference in `side`, empty where they are the same.
    fn post_sound(&self, first: u64, samples: &[i16], side: &[i16]) {
        let Some(port) = &self.audio else { return };
        let header = |channels| PcmHeader {
            channels,
            rate: ngfxe_emu_session::AUDIO_RATE,
            first,
        };
        let msg = if side.is_empty() {
            header(1).message(samples)
        } else {
            let pairs = samples.iter().zip(side);
            let both: Vec<i16> = pairs
                .flat_map(|(m, s)| [m.saturating_add(*s), m.saturating_sub(*s)])
                .collect();
            header(2).message(&both)
        };
        let buf = Uint8Array::from(msg.as_slice()).buffer();
        let _ = port.post_message_with_transferable(&buf, &Array::of1(&buf));
    }

    /// The worklet put in place of another goes on from that one's ring: how it stands
    /// (`ngfxe_app_proto::protocol::sound_ring::carry`), then the sound still to play.
    pub(super) fn carry_on(&self, c: &RingCarry) {
        let Some(port) = &self.audio else { return };
        let mut v = [0.0; carry::LEN];
        v[carry::GOAL] = c.goal as f64;
        v[carry::SINCE_LOUD] = c.since_loud as f64;
        v[carry::CALM] = f64::from(u8::from(c.calm));
        v[carry::ADAPTIVE] = f64::from(u8::from(c.adaptive));
        v[carry::RESTED] = f64::from(u8::from(c.rested));
        let _ = port.post_message(&Float64Array::from(v.as_slice()));
        let (first, samples, side) = self.posted.last(c.queued);
        self.post_sound(first, &samples, &side);
    }
}

impl Display {
    /// Draws what changed on display `n`, and tells the page the canvas's size when it changed.
    pub(super) fn redraw(&mut self, n: u8, port: &Port) {
        let Display {
            canvas,
            ctx,
            screen,
            told,
        } = self;
        let scale = screen.scale();
        if let Some(p) = screen.draw() {
            if canvas.width() != p.width || canvas.height() != p.height {
                canvas.set_width(p.width);
                canvas.set_height(p.height);
            }
            match ImageData::new_with_u8_clamped_array_and_sh(Clamped(&p.rgba), p.width, p.height) {
                Ok(img) => {
                    if let Err(e) = ctx.put_image_data(&img, 0.0, 0.0) {
                        console_error(&format!("ngfxe core: the canvas refused a frame: {}", js_err(&e)));
                    }
                }
                Err(e) => console_error(&format!("ngfxe core: a frame's pixels: {}", js_err(&e))),
            }
            let now = (p.width, p.height, scale);
            if *told != Some(now) {
                *told = Some(now);
                post_on(
                    port,
                    &Event::Display {
                        display: n,
                        width: now.0,
                        height: now.1,
                        scale,
                    },
                    None,
                );
            }
        }
    }
}

impl Host for Services {
    fn wall_us(&self) -> u64 {
        (self.perf.now() * 1_000.0).max(0.0) as u64
    }

    fn unix(&self) -> i64 {
        super::library::now_unix()
    }

    fn post(&mut self, mut e: Event) {
        // the timeline's clock in a trace: a mark at every report, its time the report's own, cleared off the page's
        // buffer at once (the trace keeps its event)
        if matches!(e, Event::Stats(_)) {
            let _ = self.perf.mark("ngfxe-stats");
            self.perf.clear_marks_with_mark_name("ngfxe-stats");
        }
        // the block makers' time so far beside the worker's own counters, and what the core holds: its linear memory,
        // its function table (the translators' blocks among its entries) and the engine's compiles
        if let Event::Stats(st) = &mut e {
            let ms = super::makers::maker_busy_ms();
            st.maker_us = (ms > 0.0).then_some((ms * 1_000.0) as u64);
            st.wasm_bytes = Some(core::arch::wasm32::memory_size(0) as u64 * 65_536);
            st.wasm_table = wasm_bindgen::function_table()
                .dyn_into::<js_sys::WebAssembly::Table>()
                .ok()
                .map(|t| u64::from(t.length()));
            let us = compile_us();
            st.xlat_compile_us = (us > 0).then_some(us);
        }
        if let Event::Status(s) = &e {
            for (n, d) in &mut self.displays {
                d.screen.light(s.powered, s.display_light);
                d.redraw(*n, &self.port);
            }
        }
        post_on(&self.port, &e, None);
    }

    fn frame(&mut self, header: &FrameHeader, rgb: &[u8]) {
        if let Some(d) = self.displays.get_mut(&header.display) {
            d.screen.frame(header.width, header.height, header.generation, rgb);
            d.redraw(header.display, &self.port);
        }
    }

    fn pcm(&mut self, first: u64, samples: &[i16], side: &[i16]) {
        if self.audio.is_some() {
            self.post_sound(first, samples, side);
            self.posted.push(first, samples, side);
        }
    }

    fn audio_key(&mut self) {
        if let Some(port) = &self.audio {
            let _ = port.post_message(&JsValue::from_str("key"));
        }
    }

    fn audio_sink(&self) -> u32 {
        if self.audio.is_some() { self.audio_sink } else { 0 }
    }

    fn audio_vibra(&mut self, on: Option<bool>) {
        if let Some(port) = &self.audio {
            // `@ngfxe/core`'s `src/motor.ts`: VIBRA_ON, VIBRA_OFF, VIBRA_NONE
            let said = match on {
                Some(true) => "vibra-on",
                Some(false) => "vibra-off",
                None => "vibra-none",
            };
            let _ = port.post_message(&JsValue::from_str(said));
        }
    }

    fn audio_flush(&mut self) {
        if let Some(port) = &self.audio {
            let _ = port.post_message(&JsValue::from_str("flush"));
        }
    }

    fn audio_queue_next(&mut self) {
        if let Some(port) = &self.audio {
            let _ = port.post_message(&JsValue::from_str("queue"));
        }
    }

    fn persist(&mut self, p: &Persist<'_>) -> Result<Given, String> {
        // a log whose lines were refused is tried again, at the state's pace
        for path in self.refusals.again() {
            self.jobs.push(Job::Log {
                path,
                lines: Vec::new(),
            });
        }
        let whole = |jobs: &mut crate::keeper::Queue, files: &[With]| {
            for (path, bytes) in files {
                jobs.push(Job::Write {
                    path: path.clone(),
                    bytes: bytes.clone(),
                });
            }
        };
        // a phone with no medium the session can read keeps no die (`library::power`'s `open_kept`)
        if p.die.is_empty() {
            whole(&mut self.jobs, p.with);
            return Ok(Given::Kept);
        }
        let refused = |raw: &str| Err(plain("the kept state", raw));
        let Some(k) = self.keep.as_mut() else {
            return refused("the kept die is not open");
        };
        match k.die.size() {
            Ok(n) if n == p.die.len() as u64 => {}
            Ok(_) => return refused("the kept die is not the size of the phone's memory"),
            Err(e) => return refused(&e),
        }
        let Some(journal) = &k.journal else {
            // IndexedDB: the die's record, its changed blocks laid in, put whole with the rest: all of it, or none
            for &b in p.blocks {
                let at = b * crate::driver::BLOCK;
                let end = (at + crate::driver::BLOCK).min(p.die.len());
                if let Err(e) = k.die.write_at(at as u64, &p.die[at..end]) {
                    return refused(&e);
                }
            }
            let rest: Vec<(&str, &[u8])> = p
                .with
                .iter()
                .chain(p.media)
                .map(|(path, b)| (path.as_str(), b.as_slice()))
                .collect();
            if let Err(e) = k.die.put_with(&rest) {
                return refused(&e);
            }
            k.given.push_back(p.unix);
            return Ok(Given::Later);
        };
        // OPFS: the changed blocks, the card and the clock committed through the journal, then the blocks written into
        // the die and its NAND in place (files behind their committed state are brought up to it by the next commit or
        // opening)
        let (nand, changed) = match p.nand {
            Some((nand, blocks)) => {
                let of_die = p.die.len().div_ceil(crate::driver::BLOCK);
                let after = blocks.iter().map(|b| of_die + b);
                (nand, p.blocks.iter().copied().chain(after).collect())
            }
            None => (&[][..], p.blocks.to_vec()),
        };
        let with: Vec<With> = p
            .with
            .iter()
            .map(|(path, b)| (p.within(path).to_owned(), b.clone()))
            .collect();
        // what is added to a file goes in the record too, where that file is open
        let (now, later): (Vec<_>, Vec<_>) = p.added.iter().partition(|(path, _)| k.adds_to(p.within(path)));
        let added: Vec<Added> = now
            .into_iter()
            .map(|(path, a)| Added {
                path: p.within(path).to_owned(),
                at: a.at,
                after: a.after,
                bytes: a.bytes.clone(),
            })
            .collect();
        let state = State {
            image: p.die,
            nand,
            block: crate::driver::BLOCK,
            changed: &changed,
            with: &with,
            added: &added,
        };
        let media = Media {
            die: &k.die,
            nand: k.nand.as_ref(),
            ends: &k.ends,
        };
        match k.state.commit(media, [&journal[0], &journal[1]], &state) {
            Commit::Kept | Commit::KeptBehind(_) => {
                // a file that is added to and is to be written whole is too large for a record: through the keeper, after
                // it, and what is added until that is done after it (`end_open`)
                let anew = |rel: &str| p.media.iter().any(|(path, _)| p.within(path) == rel);
                let (state, lost) = (&mut k.state, &mut self.beside_lost);
                k.ends.retain(|(rel, f)| {
                    let (anew, behind) = (anew(rel), state.end_behind(rel));
                    if anew || behind {
                        f.close();
                        *lost |= !anew;
                        state.end_anew(rel);
                    }
                    !anew && !behind
                });
                whole(&mut self.jobs, p.media);
                for (path, add) in later {
                    self.jobs.push(Job::Add {
                        path: path.clone(),
                        add: add.clone(),
                    });
                }
                Ok(Given::Kept)
            }
            Commit::NotKept(e) => refused(&e),
        }
    }

    fn adds(&self) -> bool {
        // IndexedDB puts a file whole, with the state it belongs to
        self.keep.as_ref().is_some_and(|k| k.journal.is_some())
    }

    fn nand_by_blocks(&self) -> bool {
        self.keep.as_ref().is_some_and(|k| k.nand.is_some())
    }

    fn beside_lost(&mut self) -> bool {
        core::mem::take(&mut self.beside_lost)
    }

    fn kept_late(&mut self) -> Option<Result<i64, String>> {
        self.keep.as_mut()?.answered()
    }

    fn refusal(&mut self) -> Option<String> {
        self.refusals.look()
    }

    fn files(&mut self, f: &FilesFeed<'_>) {
        for port in &self.files {
            super::phone_files::feed(port, f);
        }
    }

    fn job(&mut self, job: Job) {
        self.jobs.push(job);
    }

    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        post_download(&self.port, name, &bytes, media_type(name));
    }

    fn storage_waits(&self) -> bool {
        self.busy
    }

    fn makings(&self) -> crate::driver::Makings {
        makings()
    }

    fn makings_done(&self) -> u64 {
        makings_done()
    }

    fn compile_us(&self) -> u64 {
        compile_us()
    }

    fn mic(&mut self, out: &mut Vec<i16>) -> Option<(u32, u8)> {
        let m = self.mic.as_mut()?;
        out.extend(m.queue.drain(..));
        m.format
    }

    fn mic_flush(&mut self) {
        if let Some(m) = self.mic.as_mut() {
            m.queue.clear();
        }
    }

    /// The relay through the site's gateway, or why there is none.
    fn relay(&mut self, a: ngfxe_emu_proto::payload::RelayAsk) -> Result<(), String> {
        self.relay.ask(&a)
    }

    fn relay_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::RelayAnswer>) {
        self.relay.take(out);
    }

    fn internet(&mut self, r: ngfxe_emu_proto::payload::NetRequest) -> Result<(), String> {
        if let Some(why) = &self.internet_off {
            return Err(why.to_owned());
        }
        // a name's address is the relay's: asked of the gateway where it carries the relay
        if matches!(r.ask, ngfxe_emu_proto::payload::NetAsk::Lookup { .. })
            && let Some(why) = self.relay.off()
        {
            return Err(why);
        }
        let asked = self.internet.asked();
        let g = Rc::clone(&self.gateway);
        wasm_bindgen_futures::spawn_local(async move { asked.came(internet::fetch(&g, &r).await) });
        Ok(())
    }

    fn internet_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::NetAnswer>) {
        self.internet.take(out);
    }

    fn network_flush(&mut self) {
        self.internet.flush();
        self.relay.close();
    }

    fn internet_through(&self) -> &'static str {
        // the browser's one way: a page fetched came through a relay
        ngfxe_app_model::internet::THROUGH_RELAY
    }

    fn sounds_given(&self) -> bool {
        self.sound_hook.is_some()
    }

    fn sound(&mut self, sha256: [u8; 32]) -> Result<(), String> {
        let hook = self
            .sound_hook
            .as_ref()
            .ok_or_else(|| String::from("no sounds layer in this worker"))?;
        let want = ngfxe_sounds::find(&sha256).ok_or_else(|| String::from("a sound this build's set does not name"))?;
        let (file, bytes, file_sha256) = want.file();
        let (rate, channels) = match want {
            ngfxe_sounds::Want::Pcm { form, .. } => (form.rate, u32::from(form.channels)),
            ngfxe_sounds::Want::Frames { .. } => (0, 0),
        };
        let ask = SoundAsk {
            sha256: ngfxe_digest::HexDigits::<64>::of(&sha256).as_str().to_owned(),
            file: file.to_owned(),
            file_sha256: ngfxe_digest::HexDigits::<64>::of(&file_sha256).as_str().to_owned(),
            bytes,
            rate,
            channels,
        };
        let ask = super::to_js(serde_json::to_string(&ask))
            .ok_or_else(|| String::from("the sounds layer: a sound's ask did not encode"))?;
        hook.call1(&JsValue::NULL, &ask)
            .map(|_| ())
            .map_err(|e| format!("the sounds layer: {}", js_err(&e)))
    }

    fn sound_answers(&mut self, out: &mut Vec<ngfxe_emu_proto::payload::SoundAnswer>) {
        out.extend(self.sounds_ready.borrow_mut().drain(..));
    }

    /// The PC module's hook, called with the slice's news: the guest time and step (`BigInt`s), the links the phone can be
    /// met on and those the PC holds (bits: 1 FBUS, 2 IrDA, 4 Bluetooth, 8 USB), the phone's bytes on each (an array of
    /// `Uint8Array`s in that order), the notes on each (an array of arrays of strings), the links a restore re-plugged
    /// (bits), whether there is a SIM card in the phone, the operator's Sync service where the last answer asked for it (a
    /// `Uint8Array`, empty without one), the part of the phone's flash that has its contacts where the last answer asked for
    /// it (else undefined), the pictures the phone uploads (an array of each's name, octets here and octets in all while it
    /// comes, its name and its bytes once it is here, nothing where it broke off; else undefined), and whether a link the
    /// PC is there on is opened now ([`PcIn::opens`], which the PC module has no use for); it answers `{ out, want, there,
    /// cable_in, cable_again, cable_free, sync_asks, sync_out, sync_back, memory, lines, busy }` (the PC module's
    /// `VirtualPc.exchange`), or `late: true` beside them while that module is still loading ([`PcOut::late`]). The hook
    /// calls nothing of this module: the core is borrowed while it runs.
    fn pc(&mut self, x: &PcIn) -> Option<PcOut> {
        let hook = self.pc_hook.as_ref()?;
        let bits = |f: fn(&Seen) -> bool| x.links.iter().rev().fold(0, |b, l| (b << 1) | u8::from(f(l)));
        let bytes: Array = x.links.iter().map(|l| Uint8Array::from(l.bytes.as_slice())).collect();
        let notes = |l: &Seen| -> Array { l.notes.iter().map(|n| JsValue::from_str(n)).collect() };
        let notes: Array = x.links.iter().map(notes).collect();
        let args = Array::new();
        args.push(&js_sys::BigInt::from(x.guest_ns).into());
        args.push(&js_sys::BigInt::from(x.steps).into());
        args.push(&JsValue::from(bits(|l| l.live)));
        args.push(&JsValue::from(bits(|l| l.held)));
        args.push(&bytes);
        args.push(&notes);
        args.push(&JsValue::from(bits(|l| l.replugged)));
        args.push(&JsValue::from_bool(x.card));
        let service = x.service.as_deref();
        args.push(&service.map_or(JsValue::UNDEFINED, |s| Uint8Array::from(s).into()));
        let memory = x.memory.as_deref();
        args.push(&memory.map_or(JsValue::UNDEFINED, |m| Uint8Array::from(m).into()));
        let uploads: Array = x.uploads.iter().map(upload).collect();
        args.push(&if x.uploads.is_empty() {
            JsValue::UNDEFINED
        } else {
            uploads.into()
        });
        args.push(&JsValue::from_bool(x.opens));
        let r = match hook.apply(&JsValue::NULL, &args) {
            Ok(r) if r.is_object() => r,
            Ok(_) => return Some(PcOut::default()),
            Err(e) => {
                console_error(&format!("ngfxe core: the PC module's hook failed: {}", js_err(&e)));
                return Some(PcOut::default());
            }
        };
        let field = |name: &str| Reflect::get(&r, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED);
        let out = field("out").dyn_into::<Array>().unwrap_or_default();
        let bytes = |k: usize| {
            let v = out.get(k as u32).dyn_into::<Uint8Array>();
            v.map(|a| a.to_vec()).unwrap_or_default()
        };
        let links = |name: &str| {
            let bits = field(name).as_f64().unwrap_or(0.0) as u8;
            core::array::from_fn(|k| bits & (1 << k) != 0)
        };
        let lines = field("lines");
        let lines = if Array::is_array(&lines) {
            Array::from(&lines).iter().filter_map(|v| v.as_string()).collect()
        } else {
            Vec::new()
        };
        Some(PcOut {
            exchanged: Exchanged {
                out: core::array::from_fn(bytes),
                want: links("want"),
                there: links("there"),
                cable_in: field("cable_in").as_bool().unwrap_or(false),
                cable_again: field("cable_again").as_bool().unwrap_or(false),
                cable_free: field("cable_free").as_bool().unwrap_or(false),
                sync: SyncTurn {
                    asks: field("sync_asks").as_bool().unwrap_or(false),
                    out: field("sync_out").as_bool().unwrap_or(false),
                    back: field("sync_back").dyn_into::<Uint8Array>().ok().map(|a| a.to_vec()),
                },
                memory: field("memory").as_bool().unwrap_or(false),
                lines,
            },
            busy: field("busy").as_bool().unwrap_or(false),
            late: field("late").as_bool().unwrap_or(false),
        })
    }
}

/// A picture the phone uploads, as the PC module's hook is given it ([`Host::pc`]).
fn upload(u: &Upload) -> Array {
    let of = |all: &[JsValue]| all.iter().collect();
    match u {
        Upload::Coming { name, done, total } => of(&[name.into(), (*done).into(), (*total).into()]),
        Upload::Here { name, data } => of(&[name.into(), Uint8Array::from(data.as_slice()).into()]),
        Upload::Broken => Array::new(),
    }
}

/// The file `path` was written by the keeper: where it is one of the running phone's that are added to (its memory card, its
/// DiskOnChip) and nothing more waits for it, it is opened, so what is added to it goes with the state it belongs to from
/// now on ([`Host::persist`]).
pub(super) async fn end_open(w: &Shared, store: &Store, path: &str) {
    let due = || -> Option<String> {
        let wb = w.borrow();
        let phone = wb.phone.as_ref().filter(|p| p.adds_to(path))?;
        let rel = path.strip_prefix(phone.dir())?.trim_start_matches('/');
        let keep = wb.services.keep.as_ref()?;
        let waits = wb.services.beside_lost || wb.services.jobs.iter().any(|j| j.path() == Some(path));
        (keep.journal.is_some() && !keep.adds_to(rel) && !waits).then(|| rel.to_owned())
    };
    if due().is_none() {
        return;
    }
    let Some(f) = store.open_existing(path).await else {
        return;
    };
    // the phone went on meanwhile
    let Some(rel) = due() else {
        f.close();
        return;
    };
    if let Some(k) = w.borrow_mut().services.keep.as_mut() {
        k.ends.push((rel, f));
    }
}

/// Runs `f` with the running phone and the host's services it uses; the keeper is kicked after.
pub(super) fn with_phone<R>(w: &Shared, f: impl FnOnce(&mut Phone<WsEndpoint>, &mut Services) -> R) -> Option<R> {
    let r = {
        let mut wb = w.borrow_mut();
        let core = &mut *wb;
        let p = core.phone.as_mut()?;
        Some(f(p, &mut core.services))
    };
    kick_keeper(w);
    r
}
