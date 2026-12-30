// SPDX-License-Identifier: MPL-2.0
// The WebSocket client under both browser drivers, CDP (cdp.mjs's `Cdp`, on Node 22's built-in WebSocket) and WebDriver
// BiDi (bidi.mjs's `Bidi`, on `./ws-socket.mjs`: Firefox refuses the built-in one's frames after some time). A call is a numbered request and its answer; it fails on the browser's error, a closed
// connection or its deadline. A message with no number is an event, sent to every listener. Each protocol supplies its
// names, its error shape (`failure`) and its own `send`.

/// How many calls a client keeps in `recent` when the hang watcher asks for them (`./hangwatch.mjs`).
export const RECENT = 50;

/// Appends `rec` to `list`, dropping the oldest past `RECENT`; returns `rec`.
function noted(list, rec) {
  list.push(rec);
  if (list.length > RECENT) list.splice(0, list.length - RECENT);
  return rec;
}

export class WsRpc {
  /// `url`: the browser's socket; `words`: the protocol's name in connection failures (`DevTools`: "the browser's
  /// DevTools connection closed"); `socket`: its name in socket errors (`CDP`: "CDP socket: …"); `Socket`: what opens
  /// the connection.
  constructor(url, { words, socket, Socket = WebSocket }) {
    this.url = url;
    this.words = words;
    this.socket = socket;
    this.Socket = Socket;
    this.next = 0;
    this.pending = new Map();
    this.listeners = new Set();
    /// The hang watcher's hooks (`./hangwatch.mjs`, under `NGFXE_HANG_WATCH`): `recent`, the last `RECENT` calls and how
    /// each ended; `onDeadline`, called when a call reaches its deadline, before it fails.
    this.recent = null;
    this.onDeadline = null;
  }

  open() {
    this.ws = new this.Socket(this.url);
    this.ws.onmessage = (m) => this.dispatch(JSON.parse(m.data));
    this.ws.onclose = () => this.lost();
    return new Promise((ok, fail) => {
      this.ws.onopen = () => ok(this);
      this.ws.onerror = (e) => fail(new Error(`${this.socket} socket: ${e.message ?? e}`));
    });
  }

  /// The connection is gone (a crash, a kill): every waiting request fails now, and every later one at once.
  lost() {
    this.closed = true;
    for (const [, p] of this.pending) {
      p.fail(new Error(`${p.method}: the browser's ${this.words} connection closed`));
    }
    this.pending.clear();
  }

  /// An answer's error as text, or null for a result; each protocol supplies its own.
  failure() {
    return null;
  }

  dispatch(msg) {
    if (msg.id !== undefined && msg.id !== null) {
      const p = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      if (p) {
        const error = this.failure(msg);
        error === null ? p.ok(msg.result) : p.fail(new Error(`${p.method}: ${error}`));
      }
      return;
    }
    for (const l of this.listeners) {
      l(msg);
    }
  }

  /// A call: `frame` is the request without its number (`{ method, params, … }`, sent in that order after it), `ms` its
  /// deadline (0: none), `about` what the hang watcher records beside its method (`{ sessionId }`). It fails on the
  /// browser's error, a closed connection or its deadline; an answer after the deadline is dropped.
  call(method, frame, ms, about = {}) {
    if (this.closed) {
      return Promise.reject(new Error(`${method}: the browser's ${this.words} connection closed`));
    }
    const id = ++this.next;
    const rec = this.recent ? noted(this.recent, { id, method, ...about, at: Date.now(), how: "waiting" }) : null;
    const ended = (how) => {
      if (rec) Object.assign(rec, { how, ms: Date.now() - rec.at });
    };
    return new Promise((ok, fail) => {
      let timer = null;
      const settle = (f, how) => (v) => {
        if (timer !== null) clearTimeout(timer);
        ended(how);
        f(v);
      };
      this.pending.set(id, { ok: settle(ok, "answered"), fail: settle(fail, "failed"), method });
      if (ms > 0 && Number.isFinite(ms)) {
        timer = setTimeout(() => {
          if (this.pending.delete(id)) {
            ended("no answer");
            this.onDeadline?.({ method, ...about, ms });
            fail(new Error(`${method}: no answer in ${ms / 1000} s`));
          }
        }, ms);
        // a call still waiting holds no program open past its end
        timer.unref?.();
      }
      try {
        this.ws.send(JSON.stringify({ id, ...frame }));
      } catch (e) {
        this.pending.delete(id);
        settle(fail, "failed")(new Error(`${method}: ${e.message ?? e}`));
      }
    });
  }

  on(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  close() {
    this.ws.close();
  }
}
