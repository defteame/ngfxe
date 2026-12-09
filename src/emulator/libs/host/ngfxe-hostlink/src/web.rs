// SPDX-License-Identifier: MPL-2.0

//! The web's [`Endpoint`]: a WebSocket from the machine worker to `ngfxe bridge`, which listens on TCP for the PC tool
//! and relays its bytes ([`crate::bridge`] has the protocol). The server reports the tool's coming and going as text
//! (`new`, `gone`); the bytes are binary messages, untouched.
//!
//! The socket's event handlers fill a buffer that this endpoint reads when the frontend polls, the same shape as the
//! native non-blocking socket, so [`crate::Links`] drives both alike.
//!
//! First the bridge has to be found ([`Search`]): `crate::search` says which port comes next, and why.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Date, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{BinaryType, MessageEvent, WebSocket};

use crate::bridge::{PROTOCOL, ask, news, url};
use crate::endpoint::{Counts, Endpoint, Opens, Polled};
use crate::search::{Leave, Turn, Waits, Walk};
use crate::state::LinkState;

/// News from the server, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum News {
    New(String),
    Gone,
}

/// What the server said to the page's request.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    Listening(String),
    Taken,
    Busy,
    Refused(String),
}

#[derive(Default)]
struct State {
    /// The server agreed to the protocol, and the request went out.
    asked: bool,
    answer: Option<Answer>,
    news: VecDeque<News>,
    inbox: VecDeque<u8>,
    n: Counts,
    /// When the socket ended, ms ([`Date::now`]).
    closed: Option<f64>,
}

/// One WebSocket and what its handlers have taken.
struct Socket {
    ws: WebSocket,
    /// When it was opened, ms ([`Date::now`]).
    opened: f64,
    st: Rc<RefCell<State>>,
    _handlers: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl Socket {
    /// Opens a socket to the bridge at `base`, which asks for `request` once the server has agreed to the protocol.
    fn open(base: &str, request: &str) -> Result<Socket, String> {
        let opened = Date::now();
        let ws = WebSocket::new_with_str(&url(base), PROTOCOL).map_err(|e| format!("{e:?}"))?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let st = Rc::new(RefCell::new(State::default()));
        let mut handlers = Vec::new();
        let (s, w, request) = (Rc::clone(&st), ws.clone(), request.to_owned());
        let on_open = Closure::<dyn FnMut(JsValue)>::new(move |_| {
            // another program may take any WebSocket: only the bridge agrees to its protocol, and hears the request
            if w.protocol() == PROTOCOL && w.send_with_str(&request).is_ok() {
                s.borrow_mut().asked = true;
            } else {
                let _ = w.close();
            }
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        handlers.push(on_open);
        let s = Rc::clone(&st);
        let on_message = Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
            let Some(ev) = ev.dyn_ref::<MessageEvent>() else { return };
            let data = ev.data();
            let mut st = s.borrow_mut();
            if let Some(buf) = data.dyn_ref::<ArrayBuffer>() {
                let b = Uint8Array::new(buf).to_vec();
                st.n.bytes_in += b.len() as u64;
                st.inbox.extend(b);
            } else if let Some(t) = data.as_string() {
                if let Some(a) = news::rest(&t, news::LISTENING) {
                    st.answer = Some(Answer::Listening(a.to_owned()));
                } else if news::rest(&t, news::TAKEN).is_some() {
                    st.answer = Some(Answer::Taken);
                } else if let Some(why) = news::rest(&t, news::REFUSED) {
                    st.answer = Some(Answer::Refused(why.to_owned()));
                } else if t == news::BUSY {
                    st.answer = Some(Answer::Busy);
                } else if let Some(p) = news::rest(&t, news::NEW) {
                    st.news.push_back(News::New(p.to_owned()));
                } else if t == news::GONE {
                    st.news.push_back(News::Gone);
                } else if t == news::REFUSED_CLIENT {
                    st.n.refused += 1;
                } else if t == news::STALLED {
                    st.n.stalled += 1;
                } else if t == news::NOT_A_TOOL {
                    st.n.not_tools += 1;
                }
            }
        });
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        handlers.push(on_message);
        let s = Rc::clone(&st);
        let on_close = Closure::<dyn FnMut(JsValue)>::new(move |_| {
            let mut st = s.borrow_mut();
            st.closed = Some(Date::now());
            st.news.push_back(News::Gone);
        });
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        handlers.push(on_close);
        Ok(Socket {
            ws,
            opened,
            st,
            _handlers: handlers,
        })
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

/// The browser's permission to reach this computer, read live; a browser that has no such permission asks nothing.
struct Permission {
    status: Rc<RefCell<Option<JsValue>>>,
    _handlers: [Closure<dyn FnMut(JsValue)>; 2],
}

impl Permission {
    fn read() -> Permission {
        let status = Rc::new(RefCell::new(None));
        let s = Rc::clone(&status);
        let then = Closure::<dyn FnMut(JsValue)>::new(move |v| *s.borrow_mut() = Some(v));
        let none = Closure::<dyn FnMut(JsValue)>::new(|_| {});
        let query = || -> Option<()> {
            let get = |o: &JsValue, k: &str| Reflect::get(o, &JsValue::from_str(k)).ok().filter(|v| v.is_object());
            let permissions = get(&get(&js_sys::global(), "navigator")?, "permissions")?;
            let query: Function = Reflect::get(&permissions, &JsValue::from_str("query"))
                .ok()?
                .dyn_into()
                .ok()?;
            let what = Object::new();
            Reflect::set(&what, &"name".into(), &"loopback-network".into()).ok()?;
            // an unknown name rejects: `status` stays empty, which reads as nothing to ask
            let p: Promise = query.call1(&permissions, &what).ok()?.dyn_into().ok()?;
            let _ = p.then2(&then, &none);
            Some(())
        };
        let _ = query();
        Permission {
            status,
            _handlers: [then, none],
        }
    }

    fn leave(&self) -> Leave {
        let state = |s: &JsValue| Reflect::get(s, &JsValue::from_str("state")).ok()?.as_string();
        match self.status.borrow().as_ref().and_then(state).as_deref() {
            Some("prompt") => Leave::Asks,
            Some("denied") => Leave::Denied,
            _ => Leave::Free,
        }
    }
}

/// The search for the bridge, and for a link through it.
pub struct Search {
    bases: Vec<String>,
    at: usize,
    request: String,
    port: u16,
    socket: Option<Socket>,
    walk: Walk,
    permission: Permission,
    state: LinkState,
}

impl core::fmt::Debug for Search {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Search")
            .field("at", &self.at)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Search {
    /// Looks for the bridge at `bases` in turn, for the link `name` listening at `listen`, from wall `now_us`. The first
    /// socket opens here: call it only when the person has turned the link on.
    #[must_use]
    pub fn new(bases: Vec<String>, name: &str, listen: &str, now_us: u64) -> Search {
        let chromium = Reflect::get(&js_sys::global(), &"navigator".into())
            .and_then(|n| Reflect::get(&n, &"userAgentData".into()))
            .is_ok_and(|d| d.is_object());
        let mut s = Search {
            bases,
            at: 0,
            request: ask(name, listen),
            port: ngfxe_emu_session::spec::parse_listen(listen).map_or(0, |a| a.port),
            socket: None,
            walk: Walk::new(chromium),
            permission: Permission::read(),
            state: LinkState::Looking,
        };
        s.try_port(now_us);
        s
    }

    /// Opens the socket to the port the search is at; past the last, the bridge is nowhere.
    fn try_port(&mut self, now_us: u64) {
        self.socket = None;
        self.walk.opens(now_us);
        let Some(base) = self.bases.get(self.at) else {
            self.state = LinkState::NoBridge;
            return;
        };
        match Socket::open(base, &self.request) {
            Ok(s) => self.socket = Some(s),
            // the browser will not even try (a policy that forbids it, an https page in a browser that blocks ws://)
            Err(why) => self.state = LinkState::Failed { why },
        }
    }

    /// What the search has come to at wall `now_us`: the link's endpoint once the bridge listens.
    ///
    /// # Errors
    /// The state to show while there is no endpoint: the search goes on ([`Search::over`] says when it does not).
    pub fn step(&mut self, now_us: u64) -> Result<WsEndpoint, LinkState> {
        if self.over() {
            return Err(self.state.clone());
        }
        let heard = self.socket.as_ref().map(|socket| {
            let st = socket.st.borrow();
            // how long it lived, by the browser's own clock: this may look late
            let us = |ms: f64| (ms * 1000.0) as u64;
            let ended = st.closed.map(|at| (us(at - socket.opened), us(Date::now() - at)));
            let waits = Waits {
                bridge: st.asked,
                ended,
            };
            (st.answer.clone(), waits)
        });
        let (answer, waits) = heard.unzip();
        if let Some(a) = answer.flatten() {
            let socket = self.socket.take();
            self.state = match a {
                Answer::Listening(addr) => {
                    if let Some(socket) = socket {
                        return Ok(WsEndpoint::over(socket, addr));
                    }
                    LinkState::BridgeGone
                }
                Answer::Taken => LinkState::PortTaken { port: self.port },
                Answer::Busy => LinkState::PortShared { port: self.port },
                Answer::Refused(why) => LinkState::Failed { why },
            };
            return Err(self.state.clone());
        }
        let (turn, shown) = self.walk.look(now_us, self.permission.leave(), waits);
        self.state = shown;
        match turn {
            Turn::Wait => {}
            Turn::Again => self.try_port(now_us),
            Turn::Next => {
                self.at += 1;
                self.try_port(now_us);
            }
            Turn::Park | Turn::End => self.socket = None,
        }
        Err(self.state.clone())
    }

    /// Whether the search has ended without a link; its last state says why. One whose question is unanswered still
    /// waits for the answer.
    #[must_use]
    pub const fn over(&self) -> bool {
        self.socket.is_none() && !matches!(self.state, LinkState::Unanswered)
    }
}

/// A WebSocket endpoint: a link the bridge listens for.
pub struct WsEndpoint {
    socket: Socket,
    addr: String,
    peer: String,
    connected: bool,
    unreported: bool,
}

impl core::fmt::Debug for WsEndpoint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WsEndpoint")
            .field("addr", &self.addr)
            .field("peer", &self.peer)
            .field("connected", &self.connected)
            .finish_non_exhaustive()
    }
}

impl WsEndpoint {
    fn over(socket: Socket, addr: String) -> WsEndpoint {
        WsEndpoint {
            socket,
            addr,
            peer: String::new(),
            connected: false,
            unreported: false,
        }
    }

    fn take_news(&mut self, ev: &mut Polled, until_new: bool) {
        loop {
            let next = self.socket.st.borrow_mut().news.pop_front();
            match next {
                Some(News::Gone) => {
                    if self.connected {
                        self.connected = false;
                        self.peer.clear();
                        ev.gone = true;
                    }
                }
                Some(News::New(p)) => {
                    if until_new {
                        self.socket.st.borrow_mut().news.push_front(News::New(p));
                        return;
                    }
                    self.connected = true;
                    self.peer = p;
                    self.socket.st.borrow_mut().n.clients += 1;
                    ev.new = true;
                }
                None => return,
            }
        }
    }
}

impl Endpoint for WsEndpoint {
    fn poll(&mut self) -> Polled {
        let mut ev = Polled {
            gone: core::mem::take(&mut self.unreported),
            new: false,
        };
        self.take_news(&mut ev, false);
        ev
    }

    fn check(&mut self) -> bool {
        let mut ev = Polled::default();
        self.take_news(&mut ev, true);
        ev.gone || core::mem::take(&mut self.unreported)
    }

    fn connected(&self) -> bool {
        self.connected
    }

    fn read(&mut self, buf: &mut [u8]) -> usize {
        let mut st = self.socket.st.borrow_mut();
        let k = st.inbox.len().min(buf.len());
        for (d, s) in buf.iter_mut().zip(st.inbox.drain(..k)) {
            *d = s;
        }
        k
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        if bytes.is_empty() {
            return 0;
        }
        let mut st = self.socket.st.borrow_mut();
        if !self.connected || st.closed.is_some() || self.socket.ws.send_with_u8_array(bytes).is_err() {
            st.n.dropped += bytes.len() as u64;
            return 0;
        }
        st.n.bytes_out += bytes.len() as u64;
        bytes.len()
    }

    fn addr(&self) -> &str {
        &self.addr
    }

    fn peer(&self) -> &str {
        &self.peer
    }

    fn counts(&self) -> Counts {
        self.socket.st.borrow().n
    }

    fn lost(&self) -> bool {
        self.socket.st.borrow().closed.is_some()
    }
}

impl Opens for WsEndpoint {
    type Opening = Search;

    fn begin(bridge: &[String], name: &str, listen: &str, now_us: u64) -> Search {
        Search::new(bridge.to_vec(), name, listen, now_us)
    }

    fn step(o: &mut Search, now_us: u64) -> Result<WsEndpoint, LinkState> {
        o.step(now_us)
    }

    fn over(o: &Search) -> bool {
        o.over()
    }
}
