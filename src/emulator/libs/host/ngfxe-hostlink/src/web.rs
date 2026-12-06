// SPDX-License-Identifier: MPL-2.0

//! The web's [`Endpoint`]: a WebSocket from the machine worker to `ngfxe bridge`, which listens on TCP for the PC tool
//! and relays its bytes ([`crate::bridge`] has the protocol). The server reports the tool's coming and going as text
//! (`new`, `gone`); the bytes are binary messages, untouched.
//!
//! The socket's event handlers fill a buffer that this endpoint reads when the frontend polls, the same shape as the
//! native non-blocking socket, so [`crate::Links`] drives both alike.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{BinaryType, MessageEvent, WebSocket};

use crate::bridge::news;
pub use crate::bridge::url;
use crate::endpoint::{Counts, Endpoint, Polled};

/// News from the server, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum News {
    New(String),
    Gone,
}

#[derive(Default)]
struct State {
    /// The first answer: the address listened on, or why not.
    answer: Option<Result<String, String>>,
    news: VecDeque<News>,
    inbox: VecDeque<u8>,
    n: Counts,
    closed: bool,
}

/// A WebSocket endpoint.
pub struct WsEndpoint {
    ws: WebSocket,
    st: Rc<RefCell<State>>,
    addr: String,
    peer: String,
    connected: bool,
    unreported: bool,
    _handlers: Vec<Closure<dyn FnMut(JsValue)>>,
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
    /// Opens the socket to `url` ([`url`]); its answer comes later ([`WsEndpoint::answer`]).
    ///
    /// # Errors
    /// The browser's refusal to open it (a bad URL, a CSP that forbids it).
    pub fn open(url: &str) -> Result<WsEndpoint, String> {
        let ws = WebSocket::new(url).map_err(|e| format!("{e:?}"))?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let st = Rc::new(RefCell::new(State::default()));
        let mut handlers = Vec::new();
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
                    st.answer = Some(Ok(a.to_owned()));
                } else if let Some(why) = news::rest(&t, news::REFUSED) {
                    st.answer = Some(Err(why.to_owned()));
                } else if t == news::BUSY {
                    st.answer = Some(Err(String::from(
                        "another page has this link (one page per link: close the other tab)",
                    )));
                } else if let Some(p) = news::rest(&t, news::NEW) {
                    st.news.push_back(News::New(p.to_owned()));
                } else if t == news::GONE {
                    st.news.push_back(News::Gone);
                } else if t == news::REFUSED_CLIENT {
                    st.n.refused += 1;
                }
            }
        });
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        handlers.push(on_message);
        let s = Rc::clone(&st);
        let on_close = Closure::<dyn FnMut(JsValue)>::new(move |_| {
            let mut st = s.borrow_mut();
            st.closed = true;
            if st.answer.is_none() {
                st.answer = Some(Err(String::from(
                    "the link's server did not answer (is `ngfxe bridge` running, and does it allow this page's origin?)",
                )));
            }
            st.news.push_back(News::Gone);
        });
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        handlers.push(on_close);
        Ok(WsEndpoint {
            ws,
            st,
            addr: String::new(),
            peer: String::new(),
            connected: false,
            unreported: false,
            _handlers: handlers,
        })
    }

    /// The server's answer once it came: the address listened on (kept as [`Endpoint::addr`]), or why not.
    pub fn answer(&mut self) -> Option<Result<String, String>> {
        let a = self.st.borrow().answer.clone();
        if let Some(Ok(addr)) = &a {
            addr.clone_into(&mut self.addr);
        }
        a
    }

    /// Closes the socket (the server closes the port).
    pub fn close(&self) {
        let _ = self.ws.close();
    }

    fn take_news(&mut self, ev: &mut Polled, until_new: bool) {
        loop {
            let next = self.st.borrow_mut().news.pop_front();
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
                        self.st.borrow_mut().news.push_front(News::New(p));
                        return;
                    }
                    self.connected = true;
                    self.peer = p;
                    self.st.borrow_mut().n.clients += 1;
                    ev.new = true;
                }
                None => return,
            }
        }
    }
}

impl Drop for WsEndpoint {
    fn drop(&mut self) {
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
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
        let mut st = self.st.borrow_mut();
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
        let mut st = self.st.borrow_mut();
        if !self.connected || st.closed || self.ws.send_with_u8_array(bytes).is_err() {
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
        self.st.borrow().n
    }
}
