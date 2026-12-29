// SPDX-License-Identifier: MPL-2.0

//! The page's audio worklet, live camera and live microphone.

use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Float64Array, Function, SharedArrayBuffer, Uint8Array};
use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::protocol::sound_ring::report;
use ngfxe_emu_proto::PcmHeader;
use ngfxe_emu_proto::payload::FrameFormat;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{MessageEvent, MessagePort};

use super::host::with_phone;
use super::sink::Sink;
use super::{Shared, console_error, notice};
use crate::driver::{Live, OwnScene, OwnSceneChoice, picture_unread};

/// A live microphone the page attached: its worklet's port, its name, and its sound queued until the phone's next slice
/// takes it ([`crate::driver::Host::mic`]).
pub(super) struct LiveMic {
    pub(super) port: MessagePort,
    pub(super) name: String,
    /// The rate and the channels of the sound queued (the newest message's).
    pub(super) format: Option<(u32, u8)>,
    pub(super) queue: VecDeque<i16>,
}

impl LiveMic {
    /// A second of sound at most is queued (no phone takes it, a paused one): the oldest goes.
    pub(super) fn push(&mut self, rate: u32, channels: u8, samples: impl Iterator<Item = i16>) {
        if self.format != Some((rate, channels)) {
            self.queue.clear();
            self.format = Some((rate, channels));
        }
        self.queue.extend(samples);
        let ch = usize::from(channels.max(1));
        let cap = usize::try_from(rate).unwrap_or(usize::MAX).saturating_mul(ch);
        if self.queue.len() > cap {
            let excess = (self.queue.len() - cap).next_multiple_of(ch).min(self.queue.len());
            self.queue.drain(..excess);
        }
    }
}

/// The audio worklet's reports from its port (`@ngfxe/core`'s worklet): its counters, each at its place, or the gaps a
/// listener heard (`ngfxe_app_proto::protocol::sound_ring::report`).
fn on_worklet(w: &Shared, data: &JsValue) {
    let Some(arr) = data.dyn_ref::<Float64Array>() else {
        return;
    };
    let v = arr.to_vec();
    // the gaps a listener heard (the census): `[GAPS, (start ms, length us, kind)...]` on Date.now()'s clock, placed on
    // the driver's own
    if v.first() == Some(&f64::from(report::GAPS)) {
        let now_ms = js_sys::Date::now();
        let mut wb = w.borrow_mut();
        let wall_now = (wb.services.perf.now() * 1_000.0).max(0.0) as u64;
        if let Some(p) = wb.phone.as_mut() {
            for g in v[1..].chunks_exact(3) {
                let back = ((now_ms - g[0]) * 1_000.0).max(0.0) as u64;
                p.audio_gap(crate::driver::AudioGap {
                    t: wall_now.saturating_sub(back),
                    len: g[1].max(0.0) as u32,
                    kind: g[2] as u8,
                });
            }
        }
        return;
    }
    if v.first() != Some(&f64::from(report::COUNTERS)) || v.len() < report::LEN {
        return;
    }
    let mut wb = w.borrow_mut();
    let a = &mut wb.worklet;
    a.device_rate = v[report::RATE] as u32;
    a.underrun_events = v[report::UNDERRUN_EVENTS] as u32;
    a.underrun_samples = v[report::UNDERRUN_SAMPLES] as u64;
    a.fill = v[report::FILL] as u32;
    a.target = v[report::TARGET] as u32;
    a.steer_ppm = v[report::STEER_PPM] as i32;
    a.overflow = v[report::OVERFLOW] as u64;
    a.flushed = v[report::FLUSHED] as u64;
    let snapshot = *a;
    let trims = (v[report::TRIMS] as u64, v[report::TRIMMED] as u64);
    if let Some(p) = wb.phone.as_mut() {
        let produced = p.stats.driver.audio.produced;
        p.stats.driver.audio = snapshot;
        p.stats.driver.audio.produced = produced;
        p.stats.audio_trims = trims;
    }
}

/// Takes the worklet's port (the typed protocol's `audio`, or its `hello`). One that comes in place of another (the
/// page made its context again: the old one stood still, or its device went) goes on from that one's ring where the
/// machine keeps up ([`Phone::sound_carry`](crate::driver::Phone::sound_carry)), so the sound is heard at once, no
/// further behind the picture than before; otherwise it queues the sound as after a silence. `memory`: what the page
/// shared with the worklet for the sound (`ngfxe_app_proto::protocol::sound_ring::share`).
pub(super) fn take_audio_port(w: &Shared, port: MessagePort, memory: Option<SharedArrayBuffer>) {
    let w2 = Rc::clone(w);
    let on_stats: Function =
        Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| on_worklet(&w2, &ev.data()))
            .into_js_value()
            .unchecked_into();
    port.set_onmessage(Some(&on_stats));
    let mut wb = w.borrow_mut();
    let core = &mut *wb;
    let services = &mut core.services;
    let carry = match core.phone.as_mut() {
        Some(p) if services.audio.is_some() => p.sound_carry(services, core.worklet.fill),
        _ => None,
    };
    // the new one's own, until it says
    core.worklet.fill = carry.map_or(0, |c| c.queued as u32);
    services.audio = Some(Sink::new(port, memory));
    // a sink of its own: the motor's state said to it afresh (the driver's `vibra`)
    services.audio_sink = services.audio_sink.wrapping_add(1).max(1);
    if let Some(c) = carry {
        services.carry_on(&c);
    }
}

/// The live camera the page attached or detached (the protocol's `live_camera`): kept for later phones and given to the
/// running one (a starting one gets it when it opens: `library::power_on`).
pub(super) fn live_camera(w: &Shared, name: Option<String>) {
    w.borrow_mut().live_camera.clone_from(&name);
    to_phone(w, Live::Camera(name));
}

/// The camera's own source chosen while the phone runs (the protocol's `camera_source`): the test card at once, or the
/// picture at `path` in storage, read and decoded as a start reads the options' (`ngfxe_hostlink`'s
/// `frontend::inputs::scene`), then given to the running phone; one that does not read is reported and the scene stays.
pub(super) fn camera_source(w: &Shared, scene: &str, path: String) {
    match OwnSceneChoice::parse(scene) {
        Ok(OwnSceneChoice::Pattern) => to_phone(w, Live::Own(OwnScene::Pattern)),
        Ok(OwnSceneChoice::File) => {
            let Some(store) = w.borrow().store.clone() else {
                return;
            };
            let w2 = Rc::clone(w);
            wasm_bindgen_futures::spawn_local(async move {
                let picture = match store.read(&path).await {
                    Ok(Some(b)) => ngfxe_hostlink::frontend::inputs::scene(&path, ngfxe_host::image::decode(&b)).ok(),
                    _ => None,
                };
                match picture {
                    Some(s) => to_phone(&w2, Live::Own(OwnScene::picture(s))),
                    // the camera keeps what it saw
                    None => notice(&w2, picture_unread(&path)),
                }
            });
        }
        Err(why) => notice(w, why),
    }
}

/// A live source's change or a frame, given to the running phone, not to one that is opening, which takes the sources
/// when it opens (one path into the phone, for the module's size).
#[inline(never)]
pub(super) fn to_phone(w: &Shared, op: Live) {
    if w.borrow().opening.is_none() {
        let _ = with_phone(w, |p, host| p.live(op, host));
    }
}

/// A frame of the live camera (`camera_frame`): its RGBA pixels travelled beside the command.
pub(super) fn camera_frame(w: &Shared, width: u32, height: u32, pixels: Option<ArrayBuffer>) {
    let Some(buf) = pixels else {
        notice(w, Notice::error("`camera_frame` came without its pixels"));
        return;
    };
    if w.borrow().live_camera.is_none() {
        return;
    }
    let data = Uint8Array::new(&buf).to_vec();
    to_phone(
        w,
        Live::Frame {
            width,
            height,
            format: FrameFormat::Rgba8888,
            data,
        },
    );
}

/// The live microphone the page attached (its worklet's port beside) or detached (`live_mic`): the port's sound queued
/// for later phones, and the running one told.
pub(super) fn live_mic(w: &Shared, name: Option<String>, port: Option<MessagePort>) {
    if let Some(old) = w.borrow_mut().services.mic.take() {
        old.port.set_onmessage(None);
        old.port.close();
    }
    let name = match (name, port) {
        (Some(name), Some(port)) => {
            let w2 = Rc::clone(w);
            let on_sound: Function =
                Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| on_mic(&w2, &ev.data()))
                    .into_js_value()
                    .unchecked_into();
            port.set_onmessage(Some(&on_sound));
            w.borrow_mut().services.mic = Some(LiveMic {
                port,
                name: name.clone(),
                format: None,
                queue: VecDeque::new(),
            });
            Some(name)
        }
        (Some(_), None) => {
            notice(w, Notice::error("`live_mic` came without its worklet's port"));
            None
        }
        (None, _) => None,
    };
    to_phone(w, Live::Mic(name));
}

/// A live microphone's sound from its worklet: a PCM message (`ngfxe-emu-proto`'s, [`PcmHeader`]), queued.
fn on_mic(w: &Shared, data: &JsValue) {
    let Some(buf) = data.dyn_ref::<ArrayBuffer>() else {
        return;
    };
    let bytes = Uint8Array::new(buf).to_vec();
    let Ok((h, samples)) = PcmHeader::parse(&bytes) else {
        console_error("ngfxe core: the microphone's worklet sent what is not PCM");
        return;
    };
    if let Some(m) = w.borrow_mut().services.mic.as_mut() {
        m.push(h.rate, h.channels, samples.iter());
    }
}
