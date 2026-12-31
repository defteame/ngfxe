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
use ngfxe_emu_proto::payload::InputSupply;
use ngfxe_emu_session::replay::{HASH, supply_parts, supply_sha256};
use ngfxe_hostlink::web::WsEndpoint;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{Clamped, JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{ImageData, MessagePort, OffscreenCanvas, OffscreenCanvasRenderingContext2d, Performance};

use super::live::LiveMic;
use super::makers::{compile_us, makings, makings_done};
use super::run::{kick_keeper, media_type, post_download};
use super::sink::Sink;
use super::{Port, Shared, console_error, internet, post_on, relay};
use crate::answers::Answers;
use crate::display::Screen;
use crate::driver::{FilesFeed, FrameHeader, Given, Host, Job, PcIn, PcOut, Persist, Phone, RingCarry, supply_record};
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
    /// When each state not answered yet was given, seconds since 1970: IndexedDB's, and the one that waits for its
    /// DiskOnChip's file.
    pub(super) given: VecDeque<i64>,
    /// The state given since that one, which is committed once the file is there ([`disk_written`]).
    pub(super) held: Option<Held>,
    /// What became of those two.
    pub(super) late: VecDeque<Result<i64, String>>,
}

/// A state the phone gave while the one before it waits for its DiskOnChip's file, with all that changed since that one.
pub(super) struct Held {
    /// The die whole.
    die: Vec<u8>,
    /// Its blocks that changed, rising.
    changed: Vec<usize>,
    /// The files kept with it.
    with: Vec<With>,
    /// What it adds to the files that are added to.
    added: Vec<Added>,
    /// The DiskOnChip's file, where it is to be written whole again.
    disk: Option<(String, Vec<u8>)>,
    /// When it was given, seconds since 1970.
    unix: i64,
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

    /// The state `s` committed with the DiskOnChip's file `disk`, by its path in the phone's folder, which is written
    /// whole next: it holds once that is there ([`Kept::arrived`]).
    fn commit_with(&mut self, (rel, disk): (&str, &[u8]), s: &State<'_>) -> Result<(), String> {
        let Some([j0, j1]) = &self.journal else {
            return Err("it has no journal".to_owned());
        };
        let needs = Added::needed(rel.to_owned(), disk);
        self.state.commit_with(needs, [j0, j1], s)?;
        // it is written over whole, as no open file is
        self.ends.retain(|(path, f)| {
            let its = path == rel;
            if its {
                f.close();
            }
            !its
        });
        Ok(())
    }

    /// The file the last state needs is written, and open among the ends: that state is the folder's.
    ///
    /// # Errors
    /// It is not there, or not known to be: nothing more can be kept with these files.
    pub(super) fn arrived(&mut self) -> Result<(), String> {
        let Some([j0, j1]) = &self.journal else {
            return Err("it has no journal".to_owned());
        };
        let media = Media {
            die: &self.die,
            nand: self.nand.as_ref(),
            ends: &self.ends,
        };
        self.state.arrived(media, [j0, j1]).map(|_| ())
    }

    /// The state `s` held back until the one before it has its file, over any held back already; `disk`: the
    /// DiskOnChip's file, where that is to be written whole again.
    fn hold(&mut self, s: &State<'_>, disk: Option<(&str, &[u8])>, unix: i64) {
        let mut h = self.held.take().unwrap_or_else(|| Held {
            die: Vec::new(),
            changed: Vec::new(),
            with: Vec::new(),
            added: Vec::new(),
            disk: None,
            unix,
        });
        h.die = s.image.to_vec();
        h.changed.extend_from_slice(s.changed);
        h.changed.sort_unstable();
        h.changed.dedup();
        h.with = s.with.to_vec();
        if let Some((rel, file)) = disk {
            // it has all that was to be added to the one before it
            h.added.retain(|a| a.path != rel);
            h.disk = Some((rel.to_owned(), file.to_vec()));
        }
        h.added.extend_from_slice(s.added);
        h.unix = unix;
        self.held = Some(h);
    }

    /// The state held back, committed now; gives the DiskOnChip's file where that is to be written whole for it.
    pub(super) fn commit_held(&mut self) -> Result<Option<Vec<u8>>, String> {
        let Some(h) = self.held.take() else {
            return Ok(None);
        };
        let s = State {
            image: &h.die,
            nand: &[],
            block: crate::driver::BLOCK,
            changed: &h.changed,
            with: &h.with,
            added: &h.added,
        };
        if let Some((rel, file)) = h.disk {
            self.commit_with((&rel, &file), &s)?;
            self.given.push_back(h.unix);
            return Ok(Some(file));
        }
        let Some([j0, j1]) = &self.journal else {
            return Err("it has no journal".to_owned());
        };
        let media = Media {
            die: &self.die,
            nand: self.nand.as_ref(),
            ends: &self.ends,
        };
        match self.state.commit(media, [j0, j1], &s) {
            Commit::Kept | Commit::KeptBehind(_) => {
                self.late.push_back(Ok(h.unix));
                Ok(None)
            }
            Commit::NotKept(e) => Err(e),
        }
    }

    /// What became of a state answered later, once it is known: when it was given, or why it was not kept (the storage's
    /// words, for the console too).
    pub(super) fn answered(&mut self) -> Option<Result<i64, String>> {
        if let Some(r) = self.late.pop_front() {
            return Some(r);
        }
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
    /// The audio worklet, whose port the page transferred here.
    pub(super) audio: Option<Sink>,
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
    /// The hashes of the camera's pictures the browser reckons, by the numbers of their records in the queue.
    hashes: BTreeMap<u64, js_sys::Promise>,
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

#[wasm_bindgen]
extern "C" {
    /// The browser's own hash of `data`, which it reckons on a thread of its own; refused where there is none (a page
    /// served without TLS).
    #[wasm_bindgen(catch, js_namespace = ["crypto", "subtle"], js_name = digest)]
    fn digest(name: &str, data: &Uint8Array) -> Result<js_sys::Promise, JsValue>;
}

/// The hash a log names `input` by ([`supply_sha256`]), begun by the browser over a copy of its bytes, away from the
/// phone; `None` where the browser takes it not.
fn sha256_begun(input: &InputSupply) -> Option<js_sys::Promise> {
    let (head, points) = supply_parts(input);
    let part = |n: usize| u32::try_from(n).ok();
    let (from, len) = (part(head.len())?, part(head.len().checked_add(points.len())?)?);
    let all = Uint8Array::new_with_length(len);
    all.subarray(0, from).copy_from(&head);
    all.subarray(from, len).copy_from(points);
    digest("SHA-256", &all).ok()
}

/// `bytes`, records from the keeper's queue, with the hashes that were still to come in their places; the reason where
/// the browser gave one not.
pub(super) async fn hashed(mut bytes: Vec<u8>, hashes: Vec<(usize, js_sys::Promise)>) -> Result<Vec<u8>, String> {
    for (at, hash) in hashes {
        let got = JsFuture::from(hash).await.map_err(|e| js_err(&e))?;
        let got = Uint8Array::new(&got).to_vec();
        let place = bytes.get_mut(at..).and_then(|b| b.get_mut(..HASH));
        let place = place.filter(|p| p.len() == got.len());
        place.ok_or("a hash of another length")?.copy_from_slice(&got);
    }
    Ok(bytes)
}

impl Services {
    /// The hashes still to come of the job taken last, each with its place in the job's bytes.
    pub(super) fn hashes_due(&mut self) -> Vec<(usize, js_sys::Promise)> {
        let due = self.jobs.due();
        due.into_iter()
            .filter_map(|(at, n)| Some((at, self.hashes.remove(&n)?)))
            .collect()
    }

    /// The files waiting for the keeper dropped, never written (a phone taken over in another tab).
    pub(super) fn drop_jobs(&mut self) {
        self.jobs.clear();
        self.hashes.clear();
    }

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
            hashes: BTreeMap::new(),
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
    /// The sound given to the worklet: `samples`, the first of them sample `first` of the phone's stream, and half the
    /// two channels' difference in `side`, empty where they are the same.
    fn post_sound(&self, first: u64, samples: &[i16], side: &[i16]) {
        let Some(sink) = &self.audio else { return };
        let header = |channels| PcmHeader {
            channels,
            rate: ngfxe_emu_session::AUDIO_RATE,
            first,
        };
        sink.sound(&if side.is_empty() {
            header(1).message(samples)
        } else {
            let pairs = samples.iter().zip(side);
            let both: Vec<i16> = pairs
                .flat_map(|(m, s)| [m.saturating_add(*s), m.saturating_sub(*s)])
                .collect();
            header(2).message(&both)
        });
    }

    /// The worklet put in place of another goes on from that one's ring: how it stands
    /// (`ngfxe_app_proto::protocol::sound_ring::carry`), then the sound still to play.
    pub(super) fn carry_on(&self, c: &RingCarry) {
        let Some(sink) = &self.audio else { return };
        let mut v = [0.0; carry::LEN];
        v[carry::GOAL] = c.goal as f64;
        v[carry::SINCE_LOUD] = c.since_loud as f64;
        v[carry::CALM] = f64::from(u8::from(c.calm));
        v[carry::ADAPTIVE] = f64::from(u8::from(c.adaptive));
        v[carry::RESTED] = f64::from(u8::from(c.rested));
        sink.say(&Float64Array::from(v.as_slice()));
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
    #[cfg(feature = "second-core")]
    fn threads_lent(&self, _parts: ngfxe_app_model::threads::Parts, _lost: u8) -> ngfxe_app_model::threads::Lent {
        // the page counts those that ended itself
        super::second::lent()
    }

    fn wall_us(&self) -> u64 {
        (self.perf.now() * 1_000.0).max(0.0) as u64
    }

    fn unix(&self) -> i64 {
        super::library::now_unix()
    }

    fn zone(&self) -> (i32, i32) {
        super::library::zone()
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
        if let Some(sink) = &self.audio {
            sink.say(&JsValue::from_str("key"));
        }
    }

    fn audio_sink(&self) -> u32 {
        if self.audio.is_some() { self.audio_sink } else { 0 }
    }

    fn audio_vibra(&mut self, on: Option<bool>) {
        if let Some(sink) = &self.audio {
            // `@ngfxe/core`'s `src/motor.ts`: VIBRA_ON, VIBRA_OFF, VIBRA_NONE
            let said = match on {
                Some(true) => "vibra-on",
                Some(false) => "vibra-off",
                None => "vibra-none",
            };
            sink.say(&JsValue::from_str(said));
        }
    }

    fn audio_talk(&mut self, on: bool) {
        if let Some(sink) = &self.audio {
            sink.say(&JsValue::from_str(if on { "talk-on" } else { "talk-off" }));
        }
    }

    fn audio_flush(&mut self) {
        if let Some(sink) = &self.audio {
            sink.say(&JsValue::from_str("flush"));
        }
    }

    fn audio_queue_next(&mut self) {
        if let Some(sink) = &self.audio {
            sink.say(&JsValue::from_str("queue"));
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
        // the DiskOnChip's file, where it is written whole
        let disk = p.media.iter().find(|(_, b)| ngfxe_card::disk::is_file(b));
        let disk = disk.map(|(path, b)| (p.within(path), b.as_slice()));
        let is_disk = |path: &str| path == super::library::nand_of(p.die_path);
        let waits = k.state.waits_for().is_some();
        // what is added to a file goes in the record too, where that file is open
        let (now, later): (Vec<_>, Vec<_>) = p
            .added
            .iter()
            .partition(|(path, _)| k.adds_to(p.within(path)) || (waits && is_disk(path)));
        if later.iter().any(|(path, _)| is_disk(path)) {
            return refused("the phone's DiskOnChip is not open");
        }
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
        let given = if waits {
            // the one before it is not the folder's yet: held back until then, a second or so
            k.hold(&state, disk, p.unix);
            Ok(Given::Later)
        } else if let Some(disk) = disk {
            // too large for a record: the state holds once the keeper has written it (`disk_written`)
            let r = k.commit_with(disk, &state);
            r.map(|()| {
                k.given.push_back(p.unix);
                Given::Later
            })
        } else {
            let media = Media {
                die: &k.die,
                nand: k.nand.as_ref(),
                ends: &k.ends,
            };
            match k.state.commit(media, [&journal[0], &journal[1]], &state) {
                Commit::Kept | Commit::KeptBehind(_) => Ok(Given::Kept),
                Commit::NotKept(e) => Err(e),
            }
        };
        match given {
            Ok(given) => {
                // a memory card's file that is to be written whole is too large for a record: through the keeper, after
                // it, and what is added until that is done after it (`end_open`)
                let anew = |rel: &str| p.media.iter().any(|(path, _)| p.within(path) == rel);
                if let Some(h) = &mut k.held {
                    h.added
                        .retain(|a| h.disk.as_ref().is_some_and(|(rel, _)| *rel == a.path) || !anew(&a.path));
                }
                let (state, lost) = (&mut k.state, &mut self.beside_lost);
                k.ends.retain(|(rel, f)| {
                    // what waits with its state is not behind
                    let (anew, behind) = (anew(rel), given == Given::Kept && state.end_behind(rel));
                    if anew || behind {
                        f.close();
                        *lost |= !anew;
                        state.end_anew(rel);
                    }
                    !anew && !behind
                });
                // a DiskOnChip's that is held back goes with its state
                for (path, bytes) in p.media.iter().filter(|(path, _)| !(waits && is_disk(path))) {
                    self.jobs.push(Job::Write {
                        path: path.clone(),
                        bytes: bytes.clone(),
                    });
                }
                for (path, add) in later {
                    self.jobs.push(Job::Add {
                        path: path.clone(),
                        add: add.clone(),
                    });
                }
                Ok(given)
            }
            Err(e) => refused(&e),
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
        let Job::Supplied { epoch, step, input } = job else {
            self.jobs.push(job);
            return;
        };
        let record = |sha256| supply_record((epoch, step), input.kind(), sha256);
        // begun at once, so the picture itself waits for no one
        if let Some(hash) = sha256_begun(&input) {
            let n = self.jobs.push_blank(record([0; HASH]));
            self.hashes.insert(n, hash);
        } else {
            self.jobs.push(Job::Replay(record(supply_sha256(&input))));
        }
    }

    fn hashes_apart(&self) -> bool {
        true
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

/// The keeper is through with the file `path`, `refused` or not: where the running phone's last state waits for it
/// ([`Kept::commit_with`]), that state is the folder's now, and the one held back meanwhile is committed. A file that did
/// not come ends the keeping, which begins again from what the folder holds (`library::keep_again`). Whether a state
/// waited for it.
pub(super) async fn disk_written(w: &Shared, store: &Store, path: &str, refused: Option<&str>) -> bool {
    let waits = || -> Option<String> {
        let wb = w.borrow();
        let rel = path.strip_prefix(wb.phone.as_ref()?.dir())?.trim_start_matches('/');
        let its = wb.services.keep.as_ref()?.state.waits_for() == Some(rel);
        its.then(|| rel.to_owned())
    };
    if waits().is_none() {
        return false;
    }
    let f = store.open_existing_waiting(path, super::owner::WAIT_MS).await;
    // the phone may have been closed meanwhile
    let Some(rel) = waits() else {
        if let Some(f) = f {
            f.close();
        }
        return true;
    };
    let mut wb = w.borrow_mut();
    let services = &mut wb.services;
    let Some(k) = services.keep.as_mut() else { return true };
    k.ends.extend(f.map(|f| (rel, f)));
    if let Err(e) = k.arrived() {
        drop(wb);
        super::library::keep_again(w, refused.unwrap_or(&e));
        return true;
    }
    k.late.extend(k.given.pop_front().map(Ok));
    match k.commit_held() {
        Ok(None) => {}
        Ok(Some(bytes)) => services.jobs.push(Job::Write {
            path: path.to_owned(),
            bytes,
        }),
        Err(e) => k.late.push_back(Err(plain("the kept state", &e))),
    }
    true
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
