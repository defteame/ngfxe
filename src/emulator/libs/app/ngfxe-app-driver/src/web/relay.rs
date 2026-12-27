// SPDX-License-Identifier: MPL-2.0

//! A phone's own connections in the browser: the relay's asks (a Java app's `socket://` links and `datagram://` flows,
//! the session's `RelayAsk`s) carried by the site's gateway over its WebSocket (`wss://gw.ngfxe.com/api/relay/v1`,
//! subprotocol `ngfxe-relay.1`; a local gateway's `ws://`), and its `RelayAnswer`s given back at the slices' tops, like
//! the internet's.
//!
//! Offered when the page's environment names a gateway, the page holds its access code, and the gateway's status names
//! the relay (`"relay": [1]`, asked at `hello`); otherwise the capability is unavailable, with the reason
//! ([`Relay::off`]). One socket per run of a phone: opened at its first ask, its asks held until it is open, closed when
//! the phone is released or goes back to a snapshot. The worker's own WebSocket carries the access code's cookie to
//! `gw.` (same-site); the page's CSP names the gateway's `wss://` origin beside its `https://` one
//! (`ngfxe_app_model::env::EnvFile::connect_origins`). A socket that closes under open links fails them (*past a limit* when the gateway closed it with `1013`, its words;
//! else *gone*); a new one opens at the next link's ask after a wait that doubles with each consecutive close (1, 2, 4
//! … 30 s, jittered; longer if a `1013`'s words name more), and a link asked before then fails at once, as it does
//! while the way to the gateway fails ([`super::internet::Gateway`]). For a socket the gateway would not open (the
//! browser hides why), the gateway is asked why ([`super::internet::ask_why`]).

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;

use js_sys::{ArrayBuffer, Uint8Array};
use ngfxe_app_model::gateway::health::{reopen_delay, seconds_in};
use ngfxe_app_model::gateway::relay_reopens;
use ngfxe_emu_proto::payload::{RelayAnswer, RelayAsk, RelayFailure};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

/// What the socket's handlers found.
#[derive(Default)]
struct Heard {
    open: bool,
    /// Its close: the code and the reason.
    closed: Option<(u16, String)>,
    answers: VecDeque<RelayAnswer>,
}

/// An open (or opening) socket.
struct Socket {
    ws: WebSocket,
    heard: Rc<RefCell<Heard>>,
    /// The asks made before it opened, in order.
    waiting: Vec<Vec<u8>>,
    _handlers: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close_with_code(1000);
    }
}

/// The relay as the worker has it.
pub(super) struct Relay {
    /// Why there is none; none: it is offered.
    off: Option<String>,
    /// The socket's URL.
    url: String,
    socket: Option<Socket>,
    /// The links asked for and not yet ended (failed by the gateway, or closed by the phone).
    live: BTreeSet<u32>,
    /// Failures for the links of a socket that closed, for the next slice.
    due: Vec<RelayAnswer>,
    /// The way to the gateway: whether it is there, and its clock.
    gateway: super::internet::Shared,
    /// The sockets that closed in a row, none opening since …
    closes: u32,
    /// … and when the next may open (`performance.now`, ms).
    reopen_at: u64,
}

impl Relay {
    /// A relay at `url`, or none and why; its gateway's way.
    pub(super) fn new(off: Option<String>, url: String, gateway: super::internet::Shared) -> Relay {
        Relay {
            off,
            url,
            socket: None,
            live: BTreeSet::new(),
            due: Vec::new(),
            gateway,
            closes: 0,
            reopen_at: 0,
        }
    }

    /// Why the worker carries no connection of the phone's own, if it carries none: the page's environment, or the
    /// gateway's answer.
    pub(super) fn off(&self) -> Option<String> {
        self.off
            .clone()
            .or_else(|| self.gateway.borrow().relay_off().map(str::to_owned))
    }

    /// The phone was let go, or went back to a snapshot: its socket closed, its links forgotten.
    pub(super) fn close(&mut self) {
        self.socket = None;
        self.live.clear();
        self.due.clear();
        self.closes = 0;
        self.reopen_at = 0;
    }

    /// Opens the socket.
    fn open(&self) -> Result<Socket, String> {
        let ws = WebSocket::new_with_str(&self.url, ngfxe_emu_proto::gateway::RELAY_PROTOCOL)
            .map_err(|e| format!("the browser would not open the relay's socket: {}", super::js_err(&e)))?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let heard = Rc::new(RefCell::new(Heard::default()));
        let mut handlers = Vec::new();
        let h = Rc::clone(&heard);
        let on_open = Closure::<dyn FnMut(JsValue)>::new(move |_| h.borrow_mut().open = true);
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        handlers.push(on_open);
        let h = Rc::clone(&heard);
        let on_message = Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
            let Some(ev) = ev.dyn_ref::<MessageEvent>() else { return };
            if let Some(buf) = ev.data().dyn_ref::<ArrayBuffer>()
                && let Ok(a) = ngfxe_emu_proto::decode_value::<RelayAnswer>(&Uint8Array::new(buf).to_vec())
            {
                h.borrow_mut().answers.push_back(a);
            }
        });
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        handlers.push(on_message);
        let h = Rc::clone(&heard);
        let on_close = Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
            let (code, reason) = ev
                .dyn_ref::<CloseEvent>()
                .map_or((1006, String::new()), |c| (c.code(), c.reason()));
            h.borrow_mut().closed = Some((code, reason));
        });
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        handlers.push(on_close);
        Ok(Socket {
            ws,
            heard,
            waiting: Vec::new(),
            _handlers: handlers,
        })
    }

    /// The phone's ask, to the gateway (the socket opened at the first).
    ///
    /// # Errors
    ///
    /// The worker has no relay, or the socket did not open.
    pub(super) fn ask(&mut self, a: &RelayAsk) -> Result<(), String> {
        if let Some(why) = self.off() {
            return Err(why);
        }
        let bytes = ngfxe_emu_proto::encode_value(a).map_err(|_| String::from("the relay's ask did not encode"))?;
        if self.socket.as_ref().is_some_and(|s| s.heard.borrow().closed.is_some()) {
            // a socket that closed: its links' failures for the next slice
            let mut due = Vec::new();
            self.take(&mut due);
            self.due.extend(due);
        }
        if self.socket.is_none() {
            if !matches!(a, RelayAsk::Open { .. } | RelayAsk::Datagram { .. }) {
                // a link of a socket that closed: its failure is on its way
                return Ok(());
            }
            // a new socket: not while the way fails, nor before its wait after a close is over
            let (refused, now) = {
                let g = self.gateway.borrow();
                (g.refused_now(), g.now())
            };
            if let Some(why) = refused {
                return Err(why);
            }
            if now < self.reopen_at {
                return Err(relay_reopens((self.reopen_at - now).div_ceil(1_000)));
            }
            self.socket = Some(self.open()?);
        }
        match a {
            RelayAsk::Open { id, .. } | RelayAsk::Datagram { id, .. } => {
                self.live.insert(*id);
            }
            RelayAsk::Close { id } => {
                self.live.remove(id);
            }
            RelayAsk::Send { .. } => {}
        }
        let Some(s) = self.socket.as_mut() else {
            return Err(ngfxe_app_model::gateway::RELAY_GONE.to_owned());
        };
        if s.heard.borrow().open {
            for w in core::mem::take(&mut s.waiting) {
                let _ = s.ws.send_with_u8_array(&w);
            }
            s.ws.send_with_u8_array(&bytes)
                .map_err(|e| format!("the relay's socket: {}", super::js_err(&e)))?;
        } else {
            s.waiting.push(bytes);
        }
        Ok(())
    }

    /// Appends the gateway's answers that have come to `out`, and once its socket closed, a failure for each link still
    /// open.
    pub(super) fn take(&mut self, out: &mut Vec<RelayAnswer>) {
        out.append(&mut self.due);
        let Some(s) = self.socket.as_mut() else { return };
        let (answers, closed, open) = {
            let mut h = s.heard.borrow_mut();
            (core::mem::take(&mut h.answers), h.closed.clone(), h.open)
        };
        // the asks held while it opened
        if open && closed.is_none() {
            for w in core::mem::take(&mut s.waiting) {
                let _ = s.ws.send_with_u8_array(&w);
            }
        }
        if !answers.is_empty() {
            // the gateway answers: a close after this one is the first in a row
            self.closes = 0;
        }
        for a in answers {
            if matches!(a, RelayAnswer::Failed { .. }) {
                self.live.remove(&a.id());
            }
            out.push(a);
        }
        if let Some((code, reason)) = closed {
            // the next socket waits, longer after each close in a row, and at least what a limit's words name
            let now = self.gateway.borrow().now();
            let mut wait = reopen_delay(self.closes, js_sys::Math::random());
            if code == 1013 {
                wait = wait.max(seconds_in(&reason).unwrap_or(0) * 1_000);
            }
            self.closes += 1;
            self.reopen_at = now + wait;
            if !open {
                // the gateway would not open it: the gateway asked why
                super::internet::ask_why(&self.gateway);
            }
            let (why, detail) = if code == 1013 && !reason.is_empty() {
                (RelayFailure::Limit, reason)
            } else {
                (RelayFailure::Gone, ngfxe_app_model::gateway::RELAY_GONE.to_owned())
            };
            for id in core::mem::take(&mut self.live) {
                out.push(RelayAnswer::Failed {
                    id,
                    why,
                    detail: detail.clone(),
                });
            }
            self.socket = None;
        }
    }
}
